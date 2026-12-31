"""Tests of tests/helper/run.pl's --mode (perl, mixed, native) and --native-bin: which helper each
call runs, which cases --mode native leaves out, and that a slice call that fell back to Perl never
passes for a native one. The native helper is tests/launcher/stub-helper, which prints the call it
got; with STORE_NATIVE_BIN=<a build of native/> the last test runs that build too.

The cases are made in a temp folder. run.pl isolates itself (a temp home, tests/helper/Isolate.pm);
it starts here under isolate.env as well."""
import json, os, re, shutil, subprocess, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
import isolate  # noqa: E402

RUN = os.path.join(REPO, "tests", "helper", "run.pl")
STUB = os.path.join(REPO, "tests", "launcher", "stub-helper")
SID = ["--sid", "$SID"]
# a routed call answered by the stub, and one Perl answers
STUB_IDENT = {"argv": ["ident"] + SID, "expect": {"exit": 0, "stdout_re": r"^stub ident --sid \S+ root=\S+/stage/plugin fallback=$"}}
PERL_IDENT = {"argv": ["ident"] + SID, "expect": {"exit": 0, "stdout_re": r'^\{.*"pid"'}}
# the case's own trace of the modules Perl loaded
TRACE = {"STORE_TEST_PERL_INC_OUT": "$TMP/modules.txt"}
# what a native helper says first (native/src/seams.rs): it answers the call
SAYS = 'a=$STORE_TEST_ANSWER_OUT\nunset STORE_TEST_ANSWER_OUT\necho native >"$a"\n'
# and one that leaves the call to Perl
HANDS_OVER = (SAYS + 'echo "to perl" >>"$a"\nSTORE_RECORD_NOTE=$a.launcher\nSTORE_HELPER=perl\n'
              'export STORE_HELPER STORE_RECORD_NOTE\nexec /bin/sh "$STORE_PLUGIN_ROOT"/scripts/*-store "$@"\n')
PERL_RULINGS = {"argv": ["rulings", "index"] + SID, "expect": {"exit": 0, "stdout_lacks": ["^stub "]}}


@unittest.skipIf(os.name == "nt", "run.pl is not the Windows test path")
class Modes(unittest.TestCase):
    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="runner-modes-"))
        self.addCleanup(shutil.rmtree, self.d, True)
        self.cases = os.path.join(self.d, "cases")
        os.makedirs(self.cases)

    def case(self, name, *steps, **more):
        os.makedirs(os.path.join(self.cases, name))
        with open(os.path.join(self.cases, name, "case.json"), "w", encoding="utf-8") as f:
            json.dump(dict({"id": name, "steps": list(steps)}, **more), f)

    def run_pl(self, *args):
        """(exit, output) of run.pl over the test's cases. Its repo tmp folder is the test's own: run.pl
        refuses <repo>/tmp in a checkout under a home's .cache."""
        env = isolate.env(self.d)
        r = subprocess.run(["perl", RUN, "--repo-tmp", os.path.join(self.d, "rt")] + list(args) + [self.cases], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                           text=True, env=env, cwd=REPO, timeout=80)
        return r.returncode, r.stdout

    def test_perl(self):
        self.case("a", PERL_IDENT, PERL_RULINGS)
        code, out = self.run_pl("--mode", "perl")
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^# mode perl$")
        self.assertTrue(out.endswith("\n# mode perl: the run ended, exit 0\n"), out)

    def test_mixed(self):
        self.case("a", STUB_IDENT, PERL_RULINGS)
        code, out = self.run_pl("--mode", "mixed", "--native-bin", STUB)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^# mode mixed: 1 helper calls ran natively, 1 in Perl$")

    def test_mixed_with_a_list(self):
        """--native-subs is the slice: ident is then Perl's, and `sub+--flag` counts with its flag."""
        self.case("a", PERL_IDENT, {"argv": ["status"] + SID, "expect": {"exit": 0, "stdout_has": ["^stub status "]}})
        code, out = self.run_pl("--mode", "mixed", "--native-bin", STUB, "--native-subs", "status+--sid")
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^# mode mixed: 1 helper calls ran natively, 1 in Perl$")

    def test_native_runs_the_slices_cases_alone(self):
        self.case("a-slice", STUB_IDENT, {"exec": ["/bin/sh", "-c", '"$STORE" claim --sid x']})
        self.case("b-other", STUB_IDENT, PERL_RULINGS)
        self.case("c-setup", dict(STUB_IDENT, setup=[{"run": ["ledger"]}]))
        self.case("d-shell", STUB_IDENT, {"exec": ["/bin/sh", "-c", "x=1; $STORE ledger"]})
        self.case("e-hidden", STUB_IDENT, {"exec": ["/bin/sh", "-c", "s=$STORE; $s ledger"]})
        self.case("f-none", {"exec": ["/bin/sh", "-c", "true"]})
        code, out = self.run_pl("--mode", "native", "--native-bin", STUB)
        self.assertEqual(code, 0, out)
        for line in ("ok 1 - a-slice", "ok 2 - b-other # SKIP --mode native: calls rulings",
                     "ok 3 - c-setup # SKIP --mode native: calls ledger", "ok 4 - d-shell # SKIP --mode native: calls ledger",
                     "ok 5 - e-hidden # SKIP --mode native: an exec step runs the launcher in a way not read here",
                     "ok 6 - f-none # SKIP --mode native: no helper call",
                     "# mode native: 1 helper calls ran natively, 0 in Perl"):
            self.assertRegex(out, "(?m)^" + re.escape(line) + "$")

    def test_one_helpers_checks(self):
        """A files or rows entry for one helper: checked when that helper ran the call, left out (and
        named) when the native one ran a call and the entry is Perl's; the other checks still count."""
        def step(call, **entry):
            f = dict({"path": "$TMP/none", "why": "Perl alone writes it"}, **entry)
            return dict(call, expect=dict(call["expect"], files=[f]))
        left_out = r"(?m)^#   not checked, the native helper ran the call: \S+/none: Perl alone writes it$"
        missing = r"(?m)^#   .*/none: missing$"
        for name, helper, mode, want, line in (("a", "perl", "mixed", 0, left_out), ("b", "perl", "perl", 1, missing),
                                               ("c", "native", "mixed", 1, missing), ("d", "native", "perl", 0, r"(?m)^ok 1 - d$")):
            with self.subTest(name):
                shutil.rmtree(self.cases)
                self.case(name, step(STUB_IDENT if mode == "mixed" else PERL_IDENT, helper=helper))
                code, out = self.run_pl("--mode", mode, *(["--native-bin", STUB] if mode == "mixed" else []))
                self.assertEqual(code, want, out)
                self.assertRegex(out, line)
        shutil.rmtree(self.cases)
        other = step(STUB_IDENT, helper="perl")
        other["expect"]["exit"] = 9
        self.case("e-other-check", other)
        self.case("f-no-why", step(STUB_IDENT, helper="perl", why=""))
        self.case("g-no-such-helper", step(STUB_IDENT, helper="rust"))
        code, out = self.run_pl("--mode", "mixed", "--native-bin", STUB)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^# passed 0, failed 3, ")
        self.assertRegex(out, r"(?m)^#   .*exit 0, want 9")
        self.assertEqual(len(re.findall(r'(?m)^#   .*wants "helper": "perl" or "native" and a "why"$', out)), 2, out)

    def test_one_helpers_checks_in_a_parallel_step(self):
        """A step whose calls ran in both helpers: a file is no one call's, so an entry for one helper
        is an error. Where one helper ran them all, it holds or is left out as for one call."""
        calls = lambda *l: {"argv": l[0]["argv"], "parallel_inputs": [{"argv": c["argv"]} for c in l]}
        for helper in ("native", "perl"):
            entry = {"exit": 0, "files": [{"path": "$TMP/none", "helper": helper, "why": "its own"}]}
            for step, code, line in (
                    (calls(STUB_IDENT, PERL_RULINGS), 1, r"both helpers ran calls of this parallel step, so the check for the " + helper
                     + r" helper alone cannot be tied to one call: \S+/none; "),
                    (calls(STUB_IDENT, STUB_IDENT), *((1, "/none: missing$") if helper == "native" else (0, "not checked, the native helper ran")))):
                with self.subTest(helper=helper, code=code):
                    shutil.rmtree(self.cases)
                    self.case("a", dict(step, expect=entry), STUB_IDENT)
                    got, out = self.run_pl("--mode", "mixed", "--native-bin", STUB)
                    self.assertEqual(got, code, out)
                    self.assertRegex(out, "(?m)^#   .*" + line)

    def test_bin_mirror_replaces_nothing(self):
        """An entry the folder has already, a stub the case made, fails the set-up, whether the mirror
        makes links or (no OS sandbox round the helper) starting scripts."""
        tools = os.path.join(self.d, "tools")
        os.makedirs(tools)
        shutil.copy(STUB, os.path.join(tools, "sh"))
        os.chmod(os.path.join(tools, "sh"), 0o755)
        mirror = {"bin_mirror": tools, "dir": "$TMP/bin"}
        self.case("a", {"setup": [mirror], "exec": ["/bin/sh", "-c", "exit 0"], "expect": {"exit": 0}})
        self.case("b", {"setup": [{"stub": "sh"}, mirror], "exec": ["/bin/sh", "-c", "exit 0"], "expect": {"exit": 0}})
        code, out = self.run_pl()
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^ok 1 - a$")
        self.assertRegex(out, r"(?m)^not ok 2 - b$")
        self.assertRegex(out, r"(?m)^#   .*/bin/sh: File exists")

    def test_a_fallback_to_perl_fails(self):
        """Perl answers as expected, yet the case fails: the launcher found no native helper here."""
        self.case("a", dict(PERL_IDENT, env={"STORE_TEST_UNAME": "SunOS 5.11 sparc"}))
        code, out = self.run_pl("--mode", "mixed", "--native-bin", STUB)
        self.assertEqual(code, 1, out)
        self.assertIn("--mode mixed: `ident` did not run natively (helper=perl reason=platform)", out)
        self.assertRegex(out, r"(?m)^# mode mixed ran no call natively: failed$")
        self.assertTrue(out.endswith("\n# mode mixed: the run ended, exit 1\n"), out)

    def native(self, name, text):
        """A native helper of this test: an sh program."""
        path = os.path.join(self.d, name)
        with open(path, "w", encoding="utf-8") as f:
            f.write("#!/bin/sh\n" + text)
        os.chmod(path, 0o755)
        return path

    def test_a_hand_over_to_perl_fails(self):
        """The native helper hands the call to Perl (native/src/corelib/handover.rs) and says so, as that
        one does; Perl answers as expected. The launcher's note still says native, and the case fails
        all the same, one that has a trace of Perl's modules of its own too."""
        hand = self.native("hand-over", HANDS_OVER)
        for mode, more in (("mixed", {}), ("native", {}), ("mixed", {"env": TRACE})):
            with self.subTest(mode, **more):
                shutil.rmtree(self.cases)
                self.case("a", dict(PERL_IDENT, **more))
                code, out = self.run_pl("--mode", mode, "--native-bin", hand)
                self.assertEqual(code, 1, out)
                self.assertRegex(out, r"(?m)^#   --mode {}: `ident` did not run natively \(helper=native target=\S+, handed to Perl\)$".format(mode))
                self.assertRegex(out, r"(?m)^# mode {}: 0 helper calls ran natively, 1 in Perl$".format(mode))

    def test_a_step_that_says_it_is_handed_over(self):
        """"hands_over": the call must have gone to Perl, whose checks then hold; one the native helper
        answered fails. In Perl mode, and for a call outside the slice, the field says nothing."""
        hand = self.native("hand-over", HANDS_OVER)
        ident = lambda want, **more: dict({"argv": ["ident"] + SID, "hands_over": "a reason", "expect": want}, **more)
        good = PERL_IDENT["expect"]
        gone = dict(good, files=[{"path": "$TMP/none", "helper": "perl", "why": "Perl alone writes it"}])
        mixed = lambda binary, *more: ["--mode", "mixed", "--native-bin", binary] + list(more)
        for name, step, args, code, line in (
                ("handed", ident(good), mixed(hand), 1, r"^# mode mixed: 0 helper calls ran natively, 1 in Perl$"),
                ("Perl's checks hold", ident(gone), mixed(hand), 1, r"^#   .*/none: missing$"),
                ("answered", ident({"exit": 0}), mixed(STUB), 1,
                 r"^#   --mode mixed: `ident` ran natively, but the step says it is handed to Perl: a reason$"),
                ("another helper picked", ident(good, env={"STORE_TEST_UNAME": "SunOS 5.11 sparc"}), mixed(hand), 1,
                 r"^#   --mode mixed: `ident` did not run natively \(helper=perl reason=platform\)$"),
                ("Perl mode", ident(good), ["--mode", "perl"], 0, r"^# passed 1, failed 0, "),
                ("no mode", ident(good), [], 0, r"^# passed 1, failed 0, "),
                ("no reason", ident(good, hands_over=" "), [], 1, r'"hands_over" wants a text that says why$')):
            with self.subTest(name):
                shutil.rmtree(self.cases)
                self.case("a", step)
                got, out = self.run_pl(*args)
                self.assertEqual(got, code, out)
                self.assertRegex(out, "(?m)" + line)
                if name == "handed":    # the case passes; the run fails for want of any native call
                    self.assertRegex(out, r"(?m)^ok 1 - a$")
        # outside the slice, beside a native call
        shutil.rmtree(self.cases)
        self.case("a", dict(PERL_RULINGS, hands_over="a reason"), STUB_IDENT)
        code, out = self.run_pl(*mixed(STUB))
        self.assertEqual(code, 0, out)

    def test_a_call_with_no_word_of_who_answered_fails(self):
        """The launcher's note says native: a build that knows no STORE_TEST_ANSWER_OUT and hands over, one
        that answers, one that says something else, and a hand-over after which Perl never ran. None
        counts, for either helper."""
        again = 'STORE_HELPER=perl exec /bin/sh "$STORE_PLUGIN_ROOT"/scripts/*-store "$@"\n'
        silent = r"the helper did not say who answered \(STORE_TEST_ANSWER_OUT\): .*"
        for name, text, want in (("old-hands-over", again, silent), ("old-answers", "echo x\n", silent),
                                 ("other-words", SAYS + 'echo more >>"$a"\necho x\n', silent),
                                 ("no-perl", SAYS + 'echo "to perl" >>"$a"\necho x\nexit 3\n', "handed to Perl, which did not run")):
            with self.subTest(name):
                shutil.rmtree(self.cases)
                self.case("a", {"argv": ["ident"] + SID, "expect": {}})
                code, out = self.run_pl("--mode", "mixed", "--native-bin", self.native(name, text))
                self.assertEqual(code, 1, out)
                self.assertRegex(out, r"(?m)^#   --mode mixed: `ident` did not run natively \(helper=native target=\S+, " + want + r"\)$")
                self.assertRegex(out, r"(?m)^# mode mixed: 0 helper calls ran natively, 0 in Perl$")

    def test_outside_the_slice_only_a_native_call_needs_its_evidence(self):
        """The launcher gives the native helper no call outside the slice, so no case makes one:
        native_note itself, over the notes such a call would leave."""
        probe = r'''require "util.pm"; my ($run, $d) = @ARGV; my $t = util::read_file($run);
            for my $n (qw(in_slice native_note)) { $t =~ /^(sub $n \{.*?^\}\n)/ms or die $n; eval "$1; 1" or die $@ }
            our ($MODE, @NATIVE_SLICE) = ("mixed", "ident"); our ($RAN_NATIVE, $RAN_PERL, @NOT_NATIVE) = (0, 0);
            for my $c (["helper=native target=x"], ["helper=native target=x", "native\n"], ["helper=perl reason="]) {
                for my $k (0 .. $#$c) { open(my $f, ">", $d . ("/n", "/n.answer")[$k]) or die; print $f $c->[$k]; close $f }
                @NOT_NATIVE = (); native_note("$d/n", "$d/n.answer", ["rulings"]);
                print scalar(@NOT_NATIVE), " $RAN_NATIVE $RAN_PERL\n";
            }'''
        r = subprocess.run(["perl", "-I", os.path.join(REPO, "plugin", "helper", "lib"), "-e", probe, RUN, self.d],
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, env=isolate.env(self.d))
        self.assertEqual(r.stdout, "1 0 0\n0 1 0\n0 1 1\n")

    def test_a_case_cannot_name_the_evidence(self):
        for name in ("STORE_RECORD_NOTE", "STORE_TEST_ANSWER_OUT"):
            with self.subTest(name):
                shutil.rmtree(self.cases)
                self.case("a", STUB_IDENT, dict(STUB_IDENT, env={name: "$TMP/mine"}))
                code, out = self.run_pl("--mode", "mixed", "--native-bin", STUB)
                self.assertEqual(code, 1, out)
                self.assertIn("step 2 names {} itself: --mode mixed tells by it which helper answered the call".format(name), out)

    def test_a_perl_child_is_no_hand_over(self):
        """A native call that starts the Perl helper stays native, whether or not the case traces that one."""
        parent = self.native("parent", SAYS + 'STORE_HELPER=perl /bin/sh "$STORE_PLUGIN_ROOT"/scripts/*-store '
                             'status --sid x >/dev/null 2>&1\necho mine\n')
        self.case("a", dict(PERL_IDENT, expect={"exit": 0, "stdout": "mine\n"}))
        self.case("b", dict(PERL_IDENT, env=TRACE, expect={"exit": 0, "stdout": "mine\n", "files": [{"path": "$TMP/modules.txt"}]}))
        code, out = self.run_pl("--mode", "mixed", "--native-bin", parent)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^# mode mixed: 2 helper calls ran natively, 0 in Perl$")

    def test_the_routing_cases(self):
        """A case that names the routing switches itself passes in Perl and mixed mode as without a mode."""
        core = os.path.join(REPO, "tests", "helper", "cases", "core")
        for name in ("NF-01-no-binary", "NF-01-platform"):
            shutil.copytree(os.path.join(core, name), os.path.join(self.cases, name))
        self.case("z", PERL_IDENT)
        for args, ident in ((["--mode", "perl"], PERL_IDENT), (["--mode", "mixed", "--native-bin", STUB], STUB_IDENT)):
            with self.subTest(args[1]):
                shutil.rmtree(os.path.join(self.cases, "z"))
                self.case("z", ident)
                code, out = self.run_pl(*args)
                self.assertEqual(code, 0, out)
                self.assertRegex(out, r"(?m)^# passed 3, failed 0, ")

    def test_no_native_call_fails(self):
        self.case("a", PERL_RULINGS)
        code, out = self.run_pl("--mode", "mixed", "--native-bin", STUB)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^ok 1 - a$")

    def test_refused_arguments(self):
        self.case("a", PERL_IDENT)
        for args, want in ((["--mode", "both"], "--mode is perl, mixed or native"),
                           (["--mode", "mixed"], "--mode mixed needs --native-bin FILE"),
                           (["--mode", "native", "--helper", "perl", "--native-bin", STUB], "drop --helper"),
                           (["--mode", "perl", "--native-bin", STUB], "--mode perl runs no native helper"),
                           (["--mode", "mixed", "--native-bin", STUB, "--native-subs", " "], "needs a subcommand"),
                           (["--mode", "mixed", "--native-bin", RUN + ".none"], "is no program"),
                           (["--mode", "mixed", "--native-bin", STUB, "--record", os.path.join(self.d, "rec")], "drop --record"),
                           (["--mode", "native", "--native-bin", STUB, "--record", os.path.join(self.d, "rec")], "drop --record"),
                           (["--helper", "perl", "--native-bin", STUB], "--native-bin is no use with --helper perl")):
            code, out = self.run_pl(*args)
            self.assertEqual(code, 2, out)
            self.assertIn(want, out)

    @unittest.skipUnless(os.environ.get("STORE_NATIVE_BIN"), "no STORE_NATIVE_BIN (a build of native/)")
    def test_a_real_build(self):
        """The real helper through the launcher: it answers ident, Perl answers rulings."""
        self.case("a", PERL_IDENT, PERL_RULINGS)
        code, out = self.run_pl("--mode", "mixed", "--native-bin", os.environ["STORE_NATIVE_BIN"])
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^# mode mixed: 1 helper calls ran natively, 1 in Perl$")

    @unittest.skipUnless(os.environ.get("STORE_NATIVE_BIN"), "no STORE_NATIVE_BIN (a build of native/)")
    def test_a_real_hand_over(self):
        """A ticket_pattern only Perl takes: the real helper hands `ident` over, and it counts as Perl's."""
        for more in ({}, {"env": TRACE}):
            with self.subTest(**more):
                shutil.rmtree(self.cases)
                self.case("a", dict(PERL_IDENT, options={"ticket_pattern": "x\\K[A-Z]+"}, **more))
                code, out = self.run_pl("--mode", "mixed", "--native-bin", os.environ["STORE_NATIVE_BIN"])
                self.assertEqual(code, 1, out)
                self.assertRegex(out, r"(?m)^#   --mode mixed: `ident` did not run natively \(helper=native target=\S+, handed to Perl\)$")
                self.assertRegex(out, r"(?m)^# mode mixed: 0 helper calls ran natively, 1 in Perl$")
        shutil.rmtree(self.cases)
        self.case("a", dict(PERL_IDENT, options={"ticket_pattern": "x\\K[A-Z]+"}, hands_over="\\K is Perl's"))
        self.case("b", dict(PERL_IDENT, hands_over="it is not"))
        code, out = self.run_pl("--mode", "mixed", "--native-bin", os.environ["STORE_NATIVE_BIN"])
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^ok 1 - a$")
        self.assertRegex(out, r"(?m)^not ok 2 - b\n#   --mode mixed: `ident` ran natively, but the step says it is handed to Perl: it is not$")


if __name__ == "__main__":
    unittest.main()
