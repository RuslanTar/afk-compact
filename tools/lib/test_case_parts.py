"""tests/helper/run.pl --part pc|mac: the two halves hold every helper case once, and a case that --part pc
may not run fails and says where it belongs; tools/fixtures-gen --check names such a case from its files alone.
Run: python3 -B tools/lib/test_case_parts.py"""
import collections, importlib.machinery, importlib.util, json, os, shutil, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import case_parts  # noqa: E402
import isolate  # noqa: E402

RUNNER = os.path.join("tests", "helper", "run.pl")
CASES = os.path.join("tests", "helper", "cases")
PERL = shutil.which("perl") or "/usr/bin/perl"
TRUE = next(p for p in ("/usr/bin/true", "/bin/true") if os.path.exists(p))


class Base(unittest.TestCase):
    """What test_pc_part.py uses too."""
    RUNNER_FILES = ("run.pl", "homeguard.pm", "Isolate.pm")

    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="case-parts-"))
        self.addCleanup(shutil.rmtree, self.d, True)

    def run_pl(self, *args, repo=REPO):
        e = isolate.env(self.d)
        e["TMPDIR"] = os.path.join(self.d, "tmp")
        os.makedirs(e["TMPDIR"], exist_ok=True)
        r = subprocess.run([PERL, os.path.join(repo, RUNNER), "--repo-tmp", os.path.join(self.d, "rt")] + list(args),
                           capture_output=True, env=e, cwd=self.d, timeout=300)
        return r.returncode, r.stdout.decode("utf-8", "replace"), r.stderr.decode("utf-8", "replace")

    def listed(self, *args, repo=REPO):
        code, out, err = self.run_pl(*args, "--list", os.path.join(repo, CASES), repo=repo)
        self.assertEqual(code, 0, err)
        return [ln for ln in out.splitlines() if ln.startswith("/")]

    def case(self, name, base=None, **case):
        d = os.path.join(base or os.path.join(self.d, "cases"), name)
        os.makedirs(d)
        with open(os.path.join(d, "case.json"), "w", encoding="utf-8") as f:
            json.dump(dict({"id": name}, **case), f)
        return d

    def small_repo(self, *names):
        """A tree with this runner and a few cases of its own, no .git and no list yet."""
        r = os.path.join(self.d, "repo")
        os.makedirs(os.path.join(r, "tests", "helper", "cases"))
        for n in self.RUNNER_FILES:
            shutil.copy2(os.path.join(REPO, "tests", "helper", n), os.path.join(r, "tests", "helper", n))
        shutil.copytree(os.path.join(REPO, "plugin"), os.path.join(r, "plugin"), ignore=shutil.ignore_patterns("node_modules"))
        os.makedirs(os.path.join(r, "tools", "lib"))
        shutil.copy2(os.path.join(HERE, "isolate.py"), os.path.join(r, "tools", "lib"))
        shutil.copy2(os.path.join(REPO, "brand.json"), r)
        for n in names:
            self.case(n, os.path.join(r, CASES), exec=[TRUE], expect={"exit": 0})
        return r

    def write_list(self, repo, *lines):
        with open(os.path.join(repo, "tests", "helper", "mac-cases.txt"), "w", encoding="utf-8") as f:
            f.write("# a note\n\n" + "".join(ln + "\n" for ln in lines))


class Parts(Base):
    def test_the_parts_hold_every_case_once(self):
        whole, pc, mac = self.listed(), self.listed("--part", "pc"), self.listed("--part", "mac")
        self.assertGreater(len(whole), 1000)
        self.assertEqual(set(collections.Counter(whole).values()), {1})
        self.assertEqual(collections.Counter(pc + mac), collections.Counter(whole))
        self.assertGreater(len(pc), len(mac))
        self.assertGreater(len(mac), 0)
        shards = [c for k in range(1, 5) for c in self.listed("--part", "pc", "--shard", "%d/4" % k)]
        self.assertEqual(sorted(shards), sorted(pc))

    def test_a_missed_case_fails_and_says_where_it_belongs(self):
        ok = {"exit": 0}
        cases = {
            "env-name": (dict(argv=["settings", "show"], env={"CLAUDE_PID": "1"}, expect=ok), "its environment has CLAUDE_PID"),
            "other-name": (dict(exec=[TRUE], env={"TC_ACCT": "x"}, expect=ok), "its environment has TC_ACCT"),
            "argument": (dict(exec=["/bin/echo", "x/.Claude/y"], expect=ok), "an argument holds `Claude`"),
            "setup": (dict(steps=[{"setup": [{"git": ["init", "-q", "$TMP/.claude"], "cwd": "$TMP"}]}]), "an argument holds `claude`"),
        }
        dirs = {n: self.case(n, **c) for n, (c, _) in cases.items()}
        code, out, err = self.run_pl("--part", "pc", *dirs.values())
        self.assertEqual(code, 1, out + err)
        for n, (_, why) in cases.items():
            with self.subTest(n):
                self.assertRegex(out, r"(?m)^not ok \d+ - " + n + r"\n(?:#.*\n)*?#.*belongs in mac-cases\.txt: --part pc may not start \S+: " + why)
        # the same cases without --part run as before
        code, out, err = self.run_pl(*dirs.values())
        self.assertEqual(code, 0, out + err)

    def test_a_run_of_the_runner_is_refused(self):
        d = self.case("nested", steps=[{"lib": "runner_child", "args": {"tmp": "$TMP", "dir": "_in"}}])
        self.case("_in", d, exec=[TRUE], expect={"exit": 0})
        code, out, _ = self.run_pl("--part", "pc", d)
        self.assertEqual(code, 1)
        self.assertRegex(out, r"belongs in mac-cases\.txt: --part pc may not start perl: it is a run of this runner")

    def test_options_reach_the_helper_and_no_child_sees_their_names(self):
        env = {"CLAUDE_PLUGIN_OPTION_STALL_MIN": "71"}
        show = self.case("show", argv=["settings", "show", "--tier", "all"], env=env, expect={"exit": 0, "stdout_has": [r"stall_min = 71 \(env\)"]})
        real = self.case("real", exec=["/usr/bin/env"], env=env,
                         expect={"exit": 0, "stdout_has": ["^CLAUDE_PLUGIN_OPTION_STALL_MIN=71$"], "stdout_lacks": ["STORE_TEST_OPTION"]})
        neutral = self.case("neutral", exec=["/usr/bin/env"], env=env,
                            expect={"exit": 0, "stdout_has": ["^STORE_TEST_OPTION_STALL_MIN=71$"], "stdout_lacks": ["CLAUDE_PLUGIN"]})
        for args, cases in (((), (show, real)), (("--neutral-env",), (show, neutral)), (("--part", "pc"), (show, neutral))):
            code, out, err = self.run_pl(*args, *cases)
            self.assertEqual(code, 0, out + err)
        # the guards read a write root under its real name before it is renamed
        root = self.case("root", argv=["status"], env={"CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT": "/nonexistent-root"}, expect={"exit": 0})
        for args in ((), ("--part", "pc")):
            code, out, _ = self.run_pl(*args, root)
            self.assertEqual(code, 1)
            self.assertRegex(out, r"(?m)^#.*CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT /nonexistent-root ")

    def test_the_launcher_sees_rulings_pages_under_the_neutral_name(self):
        """the launcher ends the rulings hooks before Perl starts while the option is off or not given: with it on,
        Perl must run (it writes the file) in every kind of run, and with it off or missing in none"""
        for value, runs in (("true", True), ("false", False), (None, False)):
            env = {"STORE_TEST_PERL_INC_OUT": "$TMP/inc.txt"}
            if value is not None:
                env["CLAUDE_PLUGIN_OPTION_RULINGS_PAGES"] = value
            d = self.case("pages-%s" % value, steps=[
                {"argv": ["hook", "UserPromptSubmit"], "env": env, "expect": {"exit": 0},
                 "stdin_json": {"session_id": "$SID", "cwd": "$TMP", "hook_event_name": "UserPromptSubmit", "prompt": "go on"}},
                {"exec": ["/bin/sh", "-c", 'test -s "$1"', "sh", "$TMP/inc.txt"], "expect": {"exit": 0 if runs else 1}}])
            for args in ((), ("--neutral-env",), ("--part", "pc")):
                with self.subTest(value=value, args=args):
                    code, out, err = self.run_pl(*args, d)
                    self.assertEqual(code, 0, out + err)

    def test_what_does_not_go_with_neutral_names(self):
        for args in (["--helper", "native"], ["--helper", "cmd=" + TRUE], ["--native-subs", "log"], ["--record", os.path.join(self.d, "rec")]):
            for part in (["--part", "pc"], ["--neutral-env"]):
                code, _, err = self.run_pl(*part, *args, "--list")
                self.assertEqual(code, 2, args)
                self.assertIn("does not go with neutral option names", err)
        code, _, err = self.run_pl("--part", "both", "--list")
        self.assertEqual(code, 2)
        self.assertIn("--part is pc or mac", err)

    def test_the_list_is_held_to_the_tree(self):
        r = self.small_repo("A", "B")
        self.write_list(r, "cases/B  # why", "cases/gone  # why")
        # no .git: a copy that leaves a listed case out still runs the others
        self.assertEqual([c.split("/")[-2] for c in self.listed("--part", "pc", repo=r)], ["A"])

        def refused(part, want):
            code, _, err = self.run_pl("--part", part, "--list", os.path.join(r, CASES), repo=r)
            self.assertEqual(code, 2, err)
            self.assertIn(want, err)
        refused("mac", "no case cases/gone")
        self.write_list(r, "cases/B  # why", "cases/B  # again")
        refused("pc", "names cases/B twice")
        self.write_list(r, "cases/B")
        refused("pc", "not `cases/<folder>  # <why>`")
        self.write_list(r, "cases/B # why")
        self.assertEqual([c.split("/")[-2] for c in self.listed("--part", "mac", repo=r)], ["B"])
        if shutil.which("git"):
            subprocess.run(["git", "init", "-q", r], check=True, env=isolate.env(self.d))
            self.write_list(r, "cases/gone  # why")
            refused("pc", "no case cases/gone")


class FromTheFiles(Base):
    """case_parts, as tools/fixtures-gen --check runs it."""

    def tool(self, root):
        loader = importlib.machinery.SourceFileLoader("fixtures_gen", os.path.join(REPO, "tools", "fixtures-gen"))
        mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("fixtures_gen", loader))
        loader.exec_module(mod)
        mod.REPO = root
        return mod.check_case_parts()

    def test_the_checkout_passes(self):
        problems, n = self.tool(REPO)
        self.assertEqual(problems, [])
        self.assertEqual(n, len(self.listed()))

    def test_planted_cases_are_named(self):
        r = self.small_repo("fine")
        cases = os.path.join(r, CASES)
        for rel, text in (("sequences/s1/input.json", '{"steps": [{"argv": ["status"], "env": {"ANTHROPIC_X": "1"}}]}'),
                          ("setups/s.json", '[{"copy": "transcripts/T/main.jsonl", "to": "$TMP/x"}]'), ("transcripts/T/main.jsonl", "")):
            p = os.path.join(r, "tests", "fixtures", *rel.split("/"))
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "w", encoding="utf-8") as f:
                f.write(text)
        bad = {
            "below-claude": (dict(argv=["publish", "--transcript", "$HOME/.claude/projects/x.jsonl"]), "an argument holds `claude`"),
            "in-a-var": (dict(vars={"T": "$HOME/.Claude/x"}, steps=[{"exec": ["/bin/cat", "$T"]}]), "an argument holds `Claude`"),
            "legacy": (dict(steps=[{"argv": ["status", "--root", "$LEGACY"]}]), "an argument holds `claude`"),
            "root": (dict(env={"CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT": "$HOME/.claude/h"}, argv=["publish", "$ROOT/a.md"]), "an argument holds `claude`"),
            "plugin-at": (dict(plugin_at="$HOME/.claude/plugins/p", steps=[{"argv": ["status"]}]), "an argument holds `claude`"),
            "setup-git": (dict(steps=[{"setup": [{"git": ["status"], "cwd": "$TMP/.claude"}]}]), "an argument holds `claude`"),
            "env-name": (dict(steps=[{"argv": ["status"], "env": {"CLAUDE_PID": "1"}}]), "its environment has CLAUDE_PID"),
            "sequence": (dict(sequence="s1"), "its environment has ANTHROPIC_X"),
            "nested-run": (dict(steps=[{"lib": "runner_child", "args": {}}]), "its lib step runner_child starts runs of run.pl"),
            "left-out": (dict(steps=[{"setup": [{"fixture_setup": "s.json"}], "argv": ["status"]}]), "it reads tests/fixtures/transcripts/T/main.jsonl"),
        }
        good = {
            "options": dict(env={"CLAUDE_PLUGIN_OPTION_STALL_MIN": "1"}, argv=["status"]),
            "unset": dict(env={"CLAUDE_PID": None}, argv=["status"]),
            "in-stdin": dict(argv=["hook", "Stop"], stdin_json={"cwd": "$HOME/.claude", "model": "claude"}, expect={"stdout_has": ["claude"]}),
        }
        for n, c in list(bad.items()) + [(n, (c, None)) for n, c in good.items()]:
            self.case(n, cases, **c[0])
        self.write_list(r)
        problems, n = self.tool(r)
        self.assertEqual(n, 1 + len(bad) + len(good))
        self.assertEqual(len(problems), len(bad), problems)
        for name, (_, why) in bad.items():
            line = [p for p in problems if p.startswith("cases/" + name + " ")]
            self.assertEqual(len(line), 1, name)
            self.assertIn("belongs in tests/helper/mac-cases.txt (run.pl --part pc cannot run it): " + why, line[0])
        # listed, they are silent; a line that names no case is not
        self.write_list(r, "cases/gone  # why", *("cases/%s  # why" % n for n in bad))
        self.assertEqual(self.tool(r)[0], ["tests/helper/mac-cases.txt names cases/gone, which is no case"])


if __name__ == "__main__":
    unittest.main()
