"""Tests of tools/lib/stagegate.py (the shipped side of the native helper's test-stage gate) and of
tools/native-build's host plan. The binaries here are small Python scripts that follow the gate's
rule (native/src/seams.rs) or break one part of it, so each line is seen to catch its own fault."""
import importlib.machinery, importlib.util, os, shutil, stat, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import stagegate  # noqa: E402

REPO = os.path.dirname(os.path.dirname(HERE))

FAKE = r'''#!{python}
import os, stat, sys
FLAW = {flaw!r}
exe = os.path.realpath(sys.argv[0])
if FLAW == "follow-exe":
    exe = os.path.abspath(sys.argv[0])
root = os.path.dirname(os.path.dirname(os.path.dirname(exe)))
if FLAW == "env-root" and os.environ.get("STORE_PLUGIN_ROOT"):
    root = os.environ["STORE_PLUGIN_ROOT"]
m = os.path.join(root, ".store-test-stage")
try:
    st = os.stat(m) if FLAW == "follow-link" else os.lstat(m)
    marked = (stat.S_ISREG(st.st_mode) or (FLAW == "dir-ok" and stat.S_ISDIR(st.st_mode))) and (st.st_uid == os.getuid() or FLAW == "any-owner")
except OSError:
    marked = False
if FLAW == "dev-build":
    marked = True
mode = os.environ.get("STORE_TEST_MODE") == "1" or FLAW == "no-mode"
on = mode and marked
args = sys.argv[1:]
if args == ["__test", "ping"]:
    if on:
        print("ok")
        sys.exit(0)
    sys.stderr.write("usage: <subcommand> [args]\n")
    sys.exit(64)
if args == ["status"]:
    do = os.environ.get("STORE_TEST_NATIVE_DO", "")
    if (on or FLAW == "seam-always") and do.startswith("print="):
        print(do[6:])
    if os.environ.get("STORE_TEST_MODE") == "1" and not on and FLAW != "no-note":
        names = sorted(k for k in os.environ if k.startswith("STORE_TEST_"))
        sys.stderr.write("status: test switches ignored (not a test stage): " + ", ".join(names) + "\n")
    sys.stderr.write("status: not yet ported\n")
    sys.exit(70)
sys.exit(64)
'''


def fake(d, flaw=""):
    p = os.path.join(d, "store")
    with open(p, "w", encoding="utf-8") as f:
        f.write(FAKE.format(python=sys.executable, flaw=flaw))
    os.chmod(p, 0o755)
    return p


@unittest.skipIf(os.name == "nt", "the fake binaries are scripts with a #! line")
class StageGate(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="test-stagegate-")
        self.addCleanup(shutil.rmtree, self.d, True)

    def lines(self, flaw=""):
        b = os.path.join(self.d, "bin-" + (flaw or "good"))
        os.makedirs(b)
        work = os.path.join(self.d, "work-" + (flaw or "good"))
        os.makedirs(work)
        return {lid: ok for lid, ok, _ in stagegate.check(fake(b, flaw), work)}

    def test_a_binary_that_follows_the_rule_passes_every_line(self):
        got = self.lines()
        self.assertEqual(sorted(got), sorted(["marked", "marked-no-mode", "unmarked", "root-from-env", "folder-marker",
                                              "link-marker", "link-to-unmarked", "foreign-owner", "seam-unmarked",
                                              "seam-marked"]))
        # foreign-owner may skip (None) where no file another user owns links in; nothing fails
        self.assertTrue(all(ok is not False for ok in got.values()), got)
        self.assertTrue(all(got[k] for k in got if k != "foreign-owner"), got)

    def test_each_fault_fails_its_own_lines(self):
        # where foreign-owner cannot be set up (it skips), no flaw can fail it
        here = self.lines()["foreign-owner"] is not None
        for flaw, want in (
                ("dev-build", {"unmarked", "root-from-env", "folder-marker", "link-marker", "link-to-unmarked",
                               "foreign-owner", "seam-unmarked"}),
                ("any-owner", {"foreign-owner"}),
                ("no-mode", {"marked-no-mode"}),
                ("env-root", {"root-from-env"}),
                ("follow-link", {"link-marker"}),
                ("dir-ok", {"folder-marker"}),
                ("follow-exe", {"link-to-unmarked"}),
                ("seam-always", {"seam-unmarked"}),
                ("no-note", {"seam-unmarked"})):
            with self.subTest(flaw):
                if not here and want == {"foreign-owner"}:
                    continue
                got = self.lines(flaw)
                self.assertEqual({k for k, ok in got.items() if ok is False}, want if here else want - {"foreign-owner"})

    def test_main_prints_pass_and_exit_0(self):
        b = fake(self.d)
        import contextlib, io
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            rc = stagegate.main([b])
        self.assertEqual(rc, 0, buf.getvalue())
        self.assertRegex(buf.getvalue(), r"STAGE-GATE: PASS \(10 lines, 0 failed(, 1 skipped)?\)")

    @unittest.skipIf(os.name == "nt" or os.getuid() == 0, "unix, as a user other than root")
    def test_the_foreign_owner_marker_is_another_users_file(self):
        root = os.path.join(self.d, "r")
        os.makedirs(root)
        why = stagegate.foreign_marker(root)
        m = os.path.join(root, stagegate.MARK)
        if why:
            self.assertFalse(os.path.lexists(m))
            self.assertIn("no file another user owns links here", why)
            self.skipTest(why)
        st = os.lstat(m)
        self.assertTrue(stat.S_ISREG(st.st_mode))
        self.assertNotEqual(st.st_uid, os.getuid())


class NativeBuildHost(unittest.TestCase):
    def test_host_plans_are_plan_targets(self):
        path = os.path.join(REPO, "tools", "native-build")
        loader = importlib.machinery.SourceFileLoader("native_build_for_test", path)
        nb = importlib.util.module_from_spec(importlib.util.spec_from_loader(loader.name, loader))
        loader.exec_module(nb)
        plans = {t[0] for t in nb.TARGETS}
        self.assertTrue(set(nb.HOST_PLANS.values()) <= plans)
        self.assertEqual(set(nb.HOST_PLANS.values()), plans, "every plan target has a host that checks it")


if __name__ == "__main__":
    unittest.main()
