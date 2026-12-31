"""tests/helper/pc-part.sh and pc-contracts.py, which run the cases of run.pl --part pc and the contract tests on
another machine: what they count, their last line and their exit code.
Run: python3 -B tools/lib/test_pc_part.py"""
import json, os, shutil, subprocess, sys, tempfile, textwrap, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import isolate  # noqa: E402
import test_case_parts as parts  # noqa: E402

REPO = parts.REPO


class Commands(parts.Base):
    RUNNER_FILES = parts.Base.RUNNER_FILES + ("pc-part.sh",)

    def pc_part(self, repo, *args, **env):
        e = isolate.env(self.d)
        e["TMPDIR"] = os.path.join(self.d, "tmp")
        os.makedirs(e["TMPDIR"], exist_ok=True)
        e.update(env)
        r = subprocess.run(["/bin/sh", os.path.join(repo, "tests", "helper", "pc-part.sh")] + list(args), capture_output=True,
                           env=e, cwd="/", timeout=300)
        left = [n for n in os.listdir(os.path.join(self.d, "tmp")) if n.startswith("store-part.")]
        self.assertEqual(left, [], "its own folder stayed")
        return r.returncode, r.stdout.decode("utf-8", "replace"), r.stderr.decode("utf-8", "replace")

    @unittest.skipIf(os.path.isdir("/work"), "pc-part.sh takes /work here")
    def test_pc_part_cases(self):
        # 32 cases of the pc part, so two in each of the 16 shards; quarter 1 holds P00, P04, ...
        names = ["P%02d" % i for i in range(32)]
        r = self.small_repo(*(names + ["Z"]))
        self.write_list(r, "cases/Z  # why")

        def put(name, **case):
            with open(os.path.join(r, parts.CASES, name, "case.json"), "w", encoding="utf-8") as f:
                json.dump(dict({"id": name}, **case), f)

        def last(out):
            return out.rstrip("\n").split("\n")[-1]
        # nothing of the caller's environment reaches a case, and its home is a folder of the run's own
        put("P00", exec=["/usr/bin/env"], expect={"exit": 0, "stdout_lacks": ["LEAK", "^CLAUDE"], "stdout_has": [r"^HOME=.*/store-part\."]})
        code, out, err = self.pc_part(r, "cases", "1/4", LEAK="1", CLAUDE_CONFIG_DIR="/x")
        self.assertEqual((code, last(out)), (0, "pc-part cases 1/4: 8 of 33 cases, passed 8, failed 0, skipped 0, not run 0"), out + err)
        # from a short temp folder too, a run's own TMPDIR is as long as CI's (the page sizes of RP-148k)
        put("P00", exec=["/usr/bin/env"], expect={"exit": 0, "stdout_has": [r"^TMPDIR=(?=.{54}/store-h-).*/store-part\."]})
        short = tempfile.mkdtemp(prefix="p", dir="/tmp")
        self.addCleanup(shutil.rmtree, short, True)
        code, out, err = self.pc_part(r, "cases", "1/4", TMPDIR=short)
        self.assertEqual((code, os.listdir(short)), (0, []), out + err)
        put("P00", exec=[parts.TRUE], expect={"exit": 0})
        # a failed, a skipped and a not run case are named, with why; the other quarters do not see them
        put("P04", exec=[parts.TRUE], expect={"exit": 7})
        put("P08", needs=["msys-perl"], exec=[parts.TRUE], expect={"exit": 0})
        put("P12", needs=["cmd:no-such-program"], exec=[parts.TRUE], expect={"exit": 0})
        code, out, err = self.pc_part(r, "cases", "1/4")
        self.assertEqual((code, last(out)), (1, "pc-part cases 1/4: 8 of 33 cases, passed 5, failed 1, skipped 1, not run 1"), out + err)
        self.assertRegex(out, r"(?m)^not ok \d+ - P04\n#.*exit 0")
        self.assertRegex(out, r"(?m)^ok \d+ - P08 # SKIP needs msys-perl")
        self.assertRegex(out, r"(?m)^not ok \d+ - P12 # TODO not run: needs no-such-program")
        code, out, _ = self.pc_part(r, "cases", "2/4")
        self.assertEqual((code, last(out)), (0, "pc-part cases 2/4: 8 of 33 cases, passed 8, failed 0, skipped 0, not run 0"))
        # a run that ends before its summary fails the part, whatever the others say
        with open(os.path.join(r, "tests", "helper", "run.pl"), encoding="utf-8") as f:
            text = f.read()
        planted = text.replace("for my $cf (@CASES) {\n", "for my $cf (@CASES) {\n    exit 0 if $cf =~ /P06/;\n", 1)
        self.assertNotEqual(planted, text)
        with open(os.path.join(r, "tests", "helper", "run.pl"), "w", encoding="utf-8") as f:
            f.write(planted)
        code, out, _ = self.pc_part(r, "cases", "3/4")
        self.assertEqual(code, 1, out)
        self.assertIn("ended with no summary, exit 0", out)

    def test_pc_part_refuses_to_start(self):
        for args, env, want in ((("cases", "5/4"), {}, "usage: "), (("cases",), {}, "usage: "), ((), {}, "usage: ")):
            code, _, err = self.pc_part(REPO, *args, **env)
            self.assertEqual(code, 2)
            self.assertIn(want, err)

    def test_contract_tests_are_counted_once(self):
        with open(os.path.join(self.d, "planted_unit.py"), "w", encoding="utf-8") as f:
            f.write(textwrap.dedent("""
                import unittest
                class A(unittest.TestCase):
                    def test_ok(self): pass
                    def test_bad(self): self.fail("planted")
                    def test_subs(self):
                        for i in range(3):
                            with self.subTest(i): self.assertEqual(i, 1)
                    @unittest.skip("planted skip")
                    def test_skip(self): pass
                class B(unittest.TestCase):
                    @classmethod
                    def setUpClass(cls): raise RuntimeError("planted set-up")
                    def test_1(self): pass
                    def test_2(self): pass
            """))
        code = ("import importlib.util, sys; s = importlib.util.spec_from_file_location('c', sys.argv[1]); m = importlib.util.module_from_spec(s); "
                "s.loader.exec_module(m); m.LIB, m.MODULES = sys.argv[2], (sys.argv[3],); sys.exit(m.main(sys.argv[4:]))")
        script = os.path.join(REPO, "tests", "helper", "pc-contracts.py")

        def run(name, part):
            r = subprocess.run([sys.executable, "-B", "-c", code, script, self.d, name, part], capture_output=True, text=True,
                               env=isolate.env(self.d))
            return r.returncode, r.stdout
        rc, out = run("planted_unit.A", "1/1")
        self.assertEqual(rc, 1)
        self.assertEqual(out.splitlines()[0], "# shard 1/1: 4 of 4 tests")
        self.assertEqual(out.splitlines()[-1], "# passed 1, failed 2, skipped 1, not run 0")
        self.assertRegex(out, r"(?m)^not ok 1 - planted_unit\.A\.test_bad\n#   Traceback")
        self.assertRegex(out, r"(?m)^ok - planted_unit\.A\.test_skip # SKIP planted skip$")
        rc, out = run("planted_unit.B", "1/1")
        self.assertEqual((rc, out.splitlines()[-1]), (1, "# passed 0, failed 2, skipped 0, not run 0"))
        rc, out = run("no_such_module", "1/1")
        self.assertEqual((rc, out.splitlines()[-1]), (1, "# passed 0, failed 1, skipped 0, not run 0"))
        got = [ln for k in "123" for ln in run("planted_unit", k + "/3")[1].splitlines() if ln.startswith("# shard")]
        self.assertEqual(got, ["# shard %d/3: 2 of 6 tests" % k for k in (1, 2, 3)])


if __name__ == "__main__":
    unittest.main()
