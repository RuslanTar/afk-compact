"""Tests of tools/lib/suite_modes.py: the logs of one run in each mode, whole and damaged."""
import contextlib, io, os, shutil, sys, tempfile, unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import suite_modes as S  # noqa: E402

PERL = """# mode perl
ok 1 - a
ok 2 - b
1..2
# passed 2, failed 0, skipped 0, not run 0
# mode perl: the run ended, exit 0
"""
MIXED = """# mode mixed: these subcommands
ok 1 - a
ok 2 - b
1..2
# passed 2, failed 0, skipped 0, not run 0
# mode mixed: 1 helper calls ran natively, 1 in Perl
# mode mixed: the run ended, exit 0
"""
NATIVE = """ok 1 - a
ok 2 - b # SKIP --mode native: calls status
1..2
# passed 1, failed 0, skipped 1, not run 0
# mode native: 1 helper calls ran natively, 0 in Perl
# mode native: the run ended, exit 0
"""
END = "# mode native: the run ended, exit 0\n"


def failed(text):
    """The run with case a failed."""
    for old, new in (("ok 1 - a", "not ok 1 - a\n#   why"), ("passed 2", "passed 1") if "passed 2" in text else ("passed 1", "passed 0"),
                     ("failed 0", "failed 1"), ("exit 0", "exit 1")):
        assert text.count(old) == 1, old
        text = text.replace(old, new)
    return text


class Compare(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="suite-modes-")
        self.addCleanup(shutil.rmtree, self.d, True)

    def main(self, **logs):
        for mode, text in dict({"perl": PERL, "mixed": MIXED, "native": NATIVE}, **logs).items():
            with open(os.path.join(self.d, mode + "-1of1.log"), "w", encoding="utf-8") as f:
                f.write(text)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = S.main([self.d])
        return code, out.getvalue()

    def test_the_same_answers(self):
        code, out = self.main()
        self.assertEqual(code, 0, out)
        self.assertIn("native: 2 cases: 1 passed, 0 failed, 1 skipped, 0 not run; 1 calls ran natively, 0 in Perl\n", out)

    def test_a_case_that_failed_in_every_mode(self):
        """The shards' jobs fail for it; the modes agree."""
        code, out = self.main(perl=failed(PERL), mixed=failed(MIXED), native=failed(NATIVE))
        self.assertEqual(code, 0, out)
        self.assertIn("failed in perl too: a\n", out)

    def test_a_case_that_differs(self):
        code, out = self.main(mixed=failed(MIXED))
        self.assertEqual(code, 1, out)
        self.assertIn("- mixed a: perl passed, mixed failed\n    why\n", out)
        self.assertNotIn("::error::", out)

    def test_known_red_and_not_run(self):
        text = PERL.replace("1..2", "not ok 3 - c # TODO known red on x: y\nok 4 - d # TODO needs z\n1..4").replace("not run 0", "not run 1, known red 1")
        code, out = self.main(perl=text, mixed=text.replace("# mode perl: the", "# mode mixed: 1 helper calls ran natively, 1 in Perl\n# mode mixed: the"))
        self.assertEqual(code, 0, out)

    def test_a_run_that_does_not_count(self):
        zero = (NATIVE.replace("ok 1 - a", "ok 1 - a # SKIP --mode native: no helper call").replace("1 helper calls", "0 helper calls")
                .replace("passed 1, failed 0, skipped 1", "passed 0, failed 0, skipped 2"))
        failed = "# mode native ran no call natively: failed\n"
        for name, log, want in (
                ("the runner failed it", zero.replace(END, failed + END.replace("0", "1")), "mode native ran no call natively: failed"),
                ("an empty shard", NATIVE.replace(END, "# shard 1/1 ran no step of any case: failed\n" + END), "ran no step of any case: failed"),
                ("no native call", zero, "no call ran natively"),
                ("no count", NATIVE.replace("# mode native: 1 helper calls ran natively, 0 in Perl\n", ""), "no count of the native calls"),
                ("cut after the summary", NATIVE.split("# mode native: 1")[0], "did not run to its end"),
                ("cut before the last line", NATIVE.replace(END, ""), "did not run to its end"),
                ("text after the last line", NATIVE + "Killed\n", "did not run to its end"),
                ("a case after the last line", NATIVE + "ok 1 - a\n", "did not run to its end"),
                ("a case's comment after the last line", NATIVE + "ok 1 - a\n#   x\n", "did not run to its end"),
                ("a failed case with no line", NATIVE.replace("failed 0", "failed 1").replace(END, END.replace("0", "1")),
                 r"its case lines \(passed, failed, skipped, not run: 1, 0, 1, 0\) are not its summary's 1, 1, 1, 0"),
                ("a case twice", NATIVE.replace("ok 1 - a\n", "not ok 1 - a\nok 1 - a\n"), "has the case a twice"),
                ("a case twice under two numbers", NATIVE.replace("ok 1 - a\n", "ok 1 - a\nok 3 - a\n"), "has the case a twice"),
                ("a case line lost", NATIVE.replace("ok 1 - a\n", ""), "are not its summary's 1, 0, 1, 0"),
                ("another mode's log", MIXED, "did not run to its end"),
                ("an exit no case explains", NATIVE.replace(END, END.replace("0", "1")), "exit 1 with 0 failed cases")):
            with self.subTest(name):
                code, out = self.main(native=log)
                self.assertEqual(code, 1, out)
                self.assertRegex(out, r"(?m)^::error::native-1of1\.log: .*" + want)
        code, out = self.main(perl=PERL.replace("# mode perl: the run ended, exit 0\n", ""))
        self.assertEqual(code, 1, out)
        self.assertIn("::error::perl-1of1.log: did not run to its end\n", out)

    def test_a_case_in_two_shards(self):
        """Two native shards that both ran case a, and neither b."""
        one = NATIVE.replace("ok 2 - b # SKIP --mode native: calls status\n", "").replace("1..2", "1..1").replace("skipped 1", "skipped 0")
        self.main()
        os.remove(os.path.join(self.d, "native-1of1.log"))
        for k, text in ((1, one), (2, one.replace("ok 1 - a", "ok 2 - a"))):
            with open(os.path.join(self.d, "native-{}of2.log".format(k)), "w", encoding="utf-8") as f:
                f.write(text)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = S.main([self.d])
        self.assertEqual(code, 1, out.getvalue())
        self.assertEqual([l for l in out.getvalue().splitlines() if l.startswith("::error::")],
                         ["::error::native-2of2.log: has the case a, which native-1of2.log has too"])


if __name__ == "__main__":
    unittest.main()
