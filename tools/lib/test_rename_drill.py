"""Tests of tools/check's BT-02 rename drill and its community pass.

The drill copies the tree, renames brand.json there and runs the regenerate steps
(RENAME_STEPS), then the copy's own `tools/check PHASE --no-drill`. The hand-written community
files (COMMUNITY: CONTRIBUTING.md, SECURITY.md, CHANGELOG.md, .github/, bench/ ...) are not
written by those steps, so in the copy they still name the original brand's commands
(`/<brand>:status`, `<brand>-store`). The copy's run therefore gets --community-brand <original>:
its community stale-name pass checks those files against the brand they are written under, while
every generated target (plugin/, README.md, docs/, native/) is checked against the drill name.

Pinned here: the copy's argv carries the original brand; main() gives that brand to the community
stale-name pass only and refuses the flag outside the drill's own run; and, with the real
tools/gates over a planted renamed copy, a community file under the original brand passes, a
community file with any other name fails, and a generated file left with the old brand still
fails (X-name, and the drill's own old-name scan). The original brand here is a made-up name, so
the file passes under any brand.json, the drill's renamed copy included.
"""
import contextlib, importlib.machinery, importlib.util, io, json, os, shutil, subprocess, sys, tempfile, unittest
from unittest import mock

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
GATES = os.path.join(REPO, "tools", "gates")


def load(name, path):
    loader = importlib.machinery.SourceFileLoader(name, path)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
    loader.exec_module(mod)
    return mod


CHK = load("tools_check_rename_drill", os.path.join(REPO, "tools", "check"))
# A made-up original brand, not brand.json's name: these tests also run inside BT-02's renamed
# copy (integration's X-port runs tools/lib there), where brand.json's name is the drill name, so
# a pair read from brand.json would be the drill name twice. Same shape as a real brand (a hyphen).
OLD = "zq-oldbrand"
NEW = CHK.DRILL_NAME
assert OLD not in NEW and NEW not in OLD


def record(argv, brand_name=NEW):
    """main(argv) with every step recorded instead of run and brand.json's name brand_name (as
    in the renamed copy); the gates calls as (targets, brand, only), the exit code and the output."""
    calls = []

    def stub(name):
        def f(*a, **k):
            if name == "gates":
                calls.append((list(a[0]), a[2], k.get("only"), k.get("git_log", True)))
            return mock.Mock(stdout="")
        return f

    steps = ["native_gates", "gates", "x_native", "run", "x_validate", "x_gen", "x_launcher", "x_assemble",
             "x_variants", "x_h", "x_port", "x_tools", "bt02"]
    out = io.StringIO()
    with contextlib.ExitStack() as st:
        for n in steps:
            st.enter_context(mock.patch.object(CHK, n, stub(n)))
        st.enter_context(mock.patch.object(CHK, "brand", lambda root=CHK.REPO: {"name": brand_name}))
        st.enter_context(contextlib.redirect_stdout(out))
        rc = CHK.main(argv)
    return rc, calls, out.getvalue()


def stale_name_passes(calls):
    return [(t, b, g) for t, b, only, g in calls if only == "stale-name"]


class DrillArgv(unittest.TestCase):
    def test_the_copy_run_carries_the_original_brand(self):
        argv = CHK.drill_inner_argv("phase0", "/names.txt", OLD)
        self.assertEqual(argv[0], os.path.join(CHK.DRILL_DIR, "tools", "check"))
        self.assertEqual(argv[1:5], ["phase0", "--no-drill", "--no-native", "--community-brand"])
        self.assertEqual(argv[5], OLD)
        self.assertEqual(argv[6:], ["--names", "/names.txt"])
        self.assertNotIn("--names", CHK.drill_inner_argv("integration", None, OLD))

    def test_bt02_runs_the_copy_with_that_argv(self):
        """bt02() itself, its steps recorded: brand.json's original name renamed in the copy, the
        regenerate steps run there, then the copy's tools/check with --community-brand <original>."""
        class Stop(Exception):
            pass

        inner = os.path.join(CHK.DRILL_DIR, "tools", "check")
        for phase, names in (("phase0", "/names.txt"), ("integration", None)):
            with self.subTest(phase):
                runs, written = [], {}

                def run(argv, label, cwd=CHK.REPO, capture=False, env=None):
                    runs.append((list(argv), cwd, os.environ.get("STORE_CHECK_REPO_TMP")))
                    if argv[0] == inner:
                        raise Stop
                    return mock.Mock(stdout="", returncode=0)

                def brand(root=CHK.REPO):
                    return {"name": OLD, "marketplace": OLD, "repo": "someone/" + OLD}

                with mock.patch.object(CHK, "run", run), mock.patch.object(CHK, "brand", brand), \
                        mock.patch.object(CHK, "copy_tree", lambda dst: None), \
                        mock.patch.object(CHK, "tree_state", lambda: ""), \
                        mock.patch.object(CHK, "write_text", lambda p, t, mode="w": written.__setitem__(p, t)), \
                        contextlib.redirect_stdout(io.StringIO()):
                    with self.assertRaises(Stop):
                        CHK.bt02(phase, names)
                self.assertNotIn("STORE_CHECK_REPO_TMP", os.environ)
                renamed = json.loads(written[os.path.join(CHK.DRILL_DIR, "brand.json")])
                self.assertEqual((renamed["name"], renamed["marketplace"], renamed["repo"]),
                                 (NEW, NEW, "someone/" + NEW))
                self.assertEqual([r[0] for r in runs[:-1]],
                                 [[os.path.join(CHK.DRILL_DIR, *s[:2])] + s[2:] for s in CHK.RENAME_STEPS])
                argv, cwd, repo_tmp = runs[-1]
                want = [inner, phase, "--no-drill", "--no-native", "--community-brand", OLD] + \
                    (["--names", names] if names else [])
                self.assertEqual(argv, want)
                self.assertEqual(argv, CHK.drill_inner_argv(phase, names, OLD))
                self.assertEqual(cwd, CHK.DRILL_DIR)
                self.assertEqual(repo_tmp, os.path.join(CHK.REPO, "tmp"))


class CommunityBrand(unittest.TestCase):
    def test_drill_run_checks_community_files_against_the_original_brand(self):
        for phase in ("phase0", "integration"):
            rc, calls, out = record([phase, "--names", "F", "--no-drill", "--no-native", "--community-brand", OLD])
            self.assertEqual(rc, 0, out)
            community = [f for f in CHK.COMMUNITY if os.path.exists(os.path.join(CHK.REPO, f))]
            self.assertTrue(community)
            by_only = {only: b for t, b, only, g in calls if t == community}
            self.assertEqual(by_only["stale-name"], OLD, phase)
            for g in ("names", "user-path", "attribution", "changelog"):
                self.assertEqual(by_only[g], NEW, (phase, g))
            # every generated target keeps the drill name: X-gates and X-name
            for t, b, only, g in calls:
                if t != community:
                    self.assertEqual(b, NEW, (phase, t, only))
            self.assertIn((["plugin", "README.md", "docs", "native"], NEW, True), stale_name_passes(calls))

    def test_without_the_flag_everything_reads_the_brand(self):
        rc, calls, out = record(["phase0", "--names", "F", "--no-drill", "--no-native"], brand_name=OLD)
        self.assertEqual(rc, 0, out)
        self.assertEqual({b for t, b, only, g in calls}, {OLD})

    def test_the_flag_is_refused_outside_the_drill_run(self):
        for argv in (["phase0", "--names", "F", "--community-brand", OLD],          # the outer run
                     ["integration", "--names", "F", "--community-brand", OLD],
                     ["native", "--names", "F", "--no-drill", "--community-brand", OLD],
                     ["selftest", "--no-drill", "--community-brand", OLD],
                     ["xgen", "--no-drill", "--community-brand", OLD],
                     ["phase0", "--names", "F", "--no-drill", "--community-brand"],  # no value
                     ["phase0", "--no-drill", "--community-brand", "--names", "F"]):
            rc, calls, out = record(argv)
            self.assertEqual(rc, 2, argv)
            self.assertEqual(calls, [], argv)
            self.assertIn("--community-brand NAME is for BT-02's own run", out)


class PlantedCopy(unittest.TestCase):
    """The real tools/gates over a small renamed copy, with the stale-name passes main() makes
    in the drill's run (targets and brand as recorded)."""

    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="rename-drill-")
        self.addCleanup(shutil.rmtree, self.root, True)
        self.names = os.path.join(self.root, "names.txt")
        self.write("names.txt", "zqnotacompetitor\n")
        self.write("CONTRIBUTING.md", "Run `/{}:status` and attach its output.\n".format(OLD))
        self.write("SECURITY.md", "`{}-store` keeps its state on disk.\n".format(OLD))
        self.write("bench/METHOD.md", "Each run ends with `/{}:resume`.\n".format(OLD))
        self.write("plugin/README.md", "Type `/{}:status`.\n".format(NEW))
        self.write("README.md", "Install `{}`.\n".format(NEW))
        self.write("docs/usage.md", "Run `/{}:status`.\n".format(NEW))
        self.write("native/README.md", "The helper.\n")
        rc, calls, out = record(["phase0", "--names", "F", "--no-drill", "--no-native", "--community-brand", OLD])
        self.assertEqual(rc, 0, out)
        self.passes = stale_name_passes(calls)

    def write(self, rel, text):
        p = os.path.join(self.root, *rel.split("/"))
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w", encoding="utf-8") as f:
            f.write(text)

    def gates(self, targets, brand_name):
        argv = [sys.executable, "-B", GATES] + [t for t in targets if os.path.exists(os.path.join(self.root, t))] + \
            ["--names", self.names, "--brand", brand_name, "--only", "stale-name", "--no-git-log"]
        r = subprocess.run(argv, cwd=self.root, capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def run_passes(self):
        return [(t, b) + self.gates(t, b) for t, b, g in self.passes]

    def test_clean_copy_passes(self):
        for t, b, rc, out in self.run_passes():
            self.assertEqual(rc, 0, (t, b, out))

    def test_community_file_under_the_original_brand_failed_before(self):
        # the 17f fault: the community pass checked against the drill name
        rc, out = self.gates(["CONTRIBUTING.md", "SECURITY.md", "bench"], NEW)
        self.assertEqual(rc, 1, out)
        self.assertIn("GATE stale-name CONTRIBUTING.md:1: /{}:status".format(OLD), out)

    def test_a_third_name_in_a_community_file_still_fails(self):
        self.write("CONTRIBUTING.md", "Run `/zq-third:status`.\n")
        bad = [(t, out) for t, b, rc, out in self.run_passes() if rc != 0]
        self.assertEqual(len(bad), 1, bad)
        self.assertIn("GATE stale-name CONTRIBUTING.md:1: /zq-third:status", bad[0][1])

    def test_a_generated_file_left_with_the_old_brand_still_fails(self):
        self.write("docs/usage.md", "Run `/{}:status`.\n".format(OLD))
        self.write("plugin/README.md", "`{}-store` is the helper.\n".format(OLD))
        bad = [(t, out) for t, b, rc, out in self.run_passes() if rc != 0]
        self.assertEqual([t for t, out in bad], [["plugin", "README.md", "docs", "native"]], bad)
        self.assertIn("GATE stale-name docs/usage.md:1: /{}:status".format(OLD), bad[0][1])
        self.assertIn("GATE stale-name plugin/README.md:1: {}-store".format(OLD), bad[0][1])
        # and the drill's own scan after the copy's run names both lines; community files are not scanned
        self.assertEqual(CHK.old_name_left(self.root, OLD), ["plugin/README.md:1", "docs/usage.md:1"])


if __name__ == "__main__":
    unittest.main()
