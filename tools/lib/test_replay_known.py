"""tools/helper-replay's --known (accepted differences by name) and --procs (several processes, and the failures
once more alone). Run: python3 -B -m unittest test_replay_known (in tools/lib)."""
import contextlib
import io
import json
import os
import tempfile
import types
import unittest
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from unittest import mock

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def tool():
    path = os.path.join(REPO, "tools", "helper-replay")
    spec = spec_from_loader("helper_replay_known", SourceFileLoader("helper_replay_known", path))
    m = module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


HR = tool()


def rec(rid, *call):
    return {"id": rid, "call": list(call), "lens": {}, "flags": {}, "env": {}}


class Known(unittest.TestCase):
    def setUp(self):
        d = tempfile.TemporaryDirectory(prefix="replay-known-")
        self.addCleanup(d.cleanup)
        self.list = os.path.join(d.name, "known.json")

    def write(self, *rows):
        with open(self.list, "w", encoding="utf-8") as f:
            json.dump({"known": list(rows)}, f)

    def run_records(self, answers, rows, native=True):
        """(exit code, output): a replay whose records (id: (call, state, differences)) answer so."""
        self.write(*rows)
        err = io.StringIO()
        recs = [("p", rec(i, *call)) for i, (call, _, _) in answers.items()]
        rp = types.SimpleNamespace(notes=[], git_here=True, native=native, msys=False, msys_paths=None, pid1=None, used={},
                                   is_stock=False, reference="none", runner_pid1=None, close=lambda: None,
                                   replay=lambda p, r, blobs, times: answers[r["id"]][1:])
        args = HR.parse(["--helper", "cmd=port", "--known", self.list])
        out = io.StringIO()
        with mock.patch.object(HR.callrec, "iter_records", lambda root: recs), mock.patch.object(HR, "Replayer", lambda *a, **k: rp), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            try:
                return HR.run_records(args), out.getvalue()
            except SystemExit as e:
                return e.code, err.getvalue()

    ROW = {"record": "AT-X (a case)/3/1", "command": "hook Stop", "reason": "the disk says so", "differs": ["stdout: a vs b"]}
    FAILS = {"AT-X (a case)#7/3/1": (("hook", "Stop"), "fail", ["stdout: a vs b"])}

    def test_a_named_difference_is_no_failure(self):
        code, out = self.run_records(self.FAILS, [self.ROW])
        self.assertEqual(code, 0, out)
        self.assertIn("KNOWN AT-X (a case)#7/3/1: stdout: a vs b (the disk says so)", out)

    def test_an_unnamed_difference_fails(self):
        both = dict(self.FAILS, **{"AT-X (a case)#7/4/1": (("hook", "Stop"), "fail", ["stdout: a vs b"])})
        code, out = self.run_records(both, [dict(self.ROW, record="AT-X (a case)/4/1")])
        self.assertEqual(code, 1)
        self.assertIn("FAIL AT-X (a case)#7/3/1: ", out)

    def test_another_difference_of_a_named_record_fails(self):
        two = {"AT-X (a case)#7/3/1": (("hook", "Stop"), "fail", ["stdout: a vs b", "exit 0 vs 3"])}
        code, out = self.run_records(two, [self.ROW])
        self.assertEqual(code, 1)
        self.assertIn("FAIL AT-X (a case)#7/3/1: --known does not name this difference: exit 0 vs 3", out)
        self.assertIn('DIFFERS AT-X (a case)#7/3/1 ["stdout: a vs b", "exit 0 vs 3"]', out)
        self.assertEqual(self.run_records(two, [dict(self.ROW, differs=["stdout: a vs b", "exit 0 vs 3"])])[0], 0)
        code, out = self.run_records(self.FAILS, [dict(self.ROW, differs=["stdout: a vs b", "exit 0 vs 3"])])
        self.assertEqual(code, 1)
        self.assertIn("--known names a difference that is not there: exit 0 vs 3", out)

    def test_what_a_difference_says(self):
        for text, line, same in (("logs <n> B in <n>", "logs 773 B in 2.5", True), ("logs <n> B", "logs x B", False),
                                 ("a <...> b", "a 1\n2 b", True), ("a.b", "axb", False), ("$.x[0]", "$.x[0]", True),
                                 ("$.x", "$.x: 1", False)):
            self.assertEqual(bool(HR.difference_rx(text).fullmatch(line)), same, (text, line))

    def test_hex_digits_that_a_recording_draws(self):
        row = {"differs": ["- <hex8:a>.patch 386 clone#<hex8:a>", "+ <hex8:a>.patch 396 clone#<hex8:a>", "- sha <hex64:d>"]}

        def lines(a="48e05305", b="48e05305", c="48e05305", size="396", d="ab" * 32):
            return ["- {}.patch 386 clone#{}".format(a, b), "+ {0}.patch {1} clone#{0}".format(c, size), "- sha " + d]
        for given in ({}, dict(a="0" * 8, b="0" * 8, c="0" * 8), dict(d="0" * 64)):
            self.assertEqual(HR.not_named(row, lines(**given)), [], given)
        # another size, an id that is not the one printed before (in the same line, in the next), one that is no id,
        # a digest cut short
        for given in (dict(size="397"), dict(b="48e05306"), dict(c="48e05306"), dict(a="48e0530", b="48e0530", c="48e0530"),
                      dict(a="48E05305", b="48E05305", c="48E05305"), dict(d="ab" * 31)):
            self.assertNotEqual(HR.not_named(row, lines(**given)), [], given)
        # a second line like the first, with another id
        self.assertNotEqual(HR.not_named(row, lines() + ["- 00000000.patch 386 clone#00000000"]), [])

    def test_a_call_that_hangs_is_never_known(self):
        for state in ("timeout", "n/a:windows", "skip:concurrent"):
            code, out = self.run_records({"AT-X (a case)#7/3/1": (("hook", "Stop"), state, ["stdout: a vs b"])}, [self.ROW])
            self.assertEqual(code, 1, state)
            self.assertNotIn("KNOWN ", out)

    def test_a_named_record_that_passes_fails(self):
        code, out = self.run_records({"AT-X (a case)#7/3/1": (("hook", "Stop"), "pass", [])}, [self.ROW])
        self.assertEqual(code, 1)
        self.assertIn("it passes, and --known still lists it", out)

    def test_the_name_goes_with_its_command(self):
        code, out = self.run_records(self.FAILS, [dict(self.ROW, command="hook Start")])
        self.assertEqual(code, 1)
        self.assertIn("names this record for `hook Start`, and its call is `hook Stop`", out)

    def test_the_list_is_a_native_helpers(self):
        self.assertEqual(self.run_records(self.FAILS, [self.ROW], native=False)[0], 1)

    def test_a_name_that_no_record_has_is_refused(self):
        code, err = self.run_records(self.FAILS, [self.ROW, dict(self.ROW, record="AT-Gone/1/1")])
        self.assertNotIn(code, (0, 1))
        self.assertIn("no record of this recording is AT-Gone/1/1", err)
        # a part of a recording says nothing of the rest
        self.write(dict(self.ROW, record="AT-Gone/1/1"))
        self.assertEqual(list(HR.read_known(self.list, ["AT-Y#1/1/1"])), ["AT-Gone/1/1"])

    def test_entries_that_are_refused(self):
        ids = ["AT-X (a case)#7/3/1", "AT-Y#1/1/1", "AT-Y#2/1/1"]
        for rows, why in (([dict(self.ROW, reason=" ")], "an entry is"), ([{"record": "AT-X"}], "an entry is"),
                          ([dict(self.ROW, differs=[])], "an entry is"), ([dict(self.ROW, differs="x")], "an entry is"),
                          ([{k: v for k, v in self.ROW.items() if k != "differs"}], "an entry is"),
                          ([dict(self.ROW, differs=["a", 1])], "an entry is"), ([dict(self.ROW, leg="both")], "an entry is"), ([dict(self.ROW, note="x")], "an entry is"),
                          ([self.ROW, self.ROW], "listed twice"), ([self.ROW, dict(self.ROW, leg="hidden")], "listed twice"),
                          ([dict(self.ROW, record="AT-Y/1/1")], "names 2 records")):
            self.write(*rows)
            err = io.StringIO()
            with self.subTest(rows), contextlib.redirect_stderr(err), self.assertRaises(SystemExit):
                HR.read_known(self.list, ids)
            self.assertIn(why, err.getvalue())

    def test_the_leg_is_told_by_sh(self):
        # GitHub's Windows machines keep System32's bash.exe when Git Bash is hidden
        self.write(dict(self.ROW, leg="hidden"), dict(self.ROW, record="AT-Z/1/1", leg="present"))
        for sh, want in ((None, ["AT-X (a case)/3/1"]), ("C:/Git/bin/sh.exe", ["AT-Z/1/1"])):
            which = {"bash": "C:/Windows/System32/bash.exe", "sh": sh}.get
            with self.subTest(sh), mock.patch.object(HR, "WINDOWS", True), mock.patch.object(HR.shutil, "which", which):
                self.assertEqual(list(HR.read_known(self.list, [])), want)

    def test_the_shipped_list_reads(self):
        path = os.path.join(REPO, "tests", "windows", "replay-known.json")
        with open(path, encoding="utf-8") as f:
            rows = json.load(f)["known"]
        self.assertTrue(rows)
        for leg, sh in (("present", "C:/Git/bin/sh.exe"), ("hidden", None)):
            with mock.patch.object(HR, "WINDOWS", True), mock.patch.object(HR.shutil, "which", {"sh": sh}.get):
                got = HR.read_known(path, [])
            self.assertEqual(sorted(got), sorted(r["record"] for r in rows if r.get("leg") in (None, leg)), leg)
            self.assertTrue(got, leg)
        # drawn digits stand in the patch records' entries alone, whose sizes are written out; no entry takes any text
        drawn = {r["record"]: r["differs"] for r in rows if "<hex" in json.dumps(r)}
        self.assertEqual(set(drawn), {"AT-ST-10/2/1", "AT-ST-10b (odd names)/2/1", "HT-EV-01/6/1", "HT-EV-02/2/1"})
        self.assertFalse([d for ds in drawn.values() for d in ds if "<n>" in d or "<...>" in d])


class Alone(unittest.TestCase):
    """--procs 2 with stand-ins for its processes: what each prints and exits with."""

    def go(self, shares, alone=None):
        seen = []

        class Kid:
            def __init__(self, argv, **kw):
                seen.append(argv)
                lines, self.code = alone if "--share" not in argv else shares[int(argv[argv.index("--share") + 1].split("/")[0]) - 1]
                self.stdout = io.BytesIO("".join(x + "\n" for x in lines).encode())

            def wait(self, *a):
                return self.code
        out = io.StringIO()
        args = types.SimpleNamespace(argv=["--helper", "cmd=x", "--procs", "2", "--jobs", "3"], procs=2)
        with mock.patch.object(HR.subprocess, "Popen", Kid), contextlib.redirect_stdout(out):
            code = HR.run_procs(args)
        return code, out.getvalue(), seen

    @staticmethod
    def total(n, ok, bad, known=0):
        return "REPLAY: {} ({} records: {} pass, {} fail, {} known (--known), {} skipped; helper x)".format(
            "FAIL" if bad else "PASS", n, ok, bad, known, n - ok - bad - known)

    LATE = "FAIL AT-A (b: c)#3/4/1: post trace: late"
    GOOD = ([total.__func__(5, 5, 0)], 0)

    def test_a_failure_of_a_busy_machine_counts_by_its_run_alone(self):
        code, out, seen = self.go([([self.LATE, self.total(5, 4, 1)], 1), self.GOOD], ([self.total(1, 1, 0)], 0))
        self.assertEqual(code, 0, out)
        self.assertIn(self.LATE, out)
        self.assertIn("PASSED ALONE AT-A (b: c)#3/4/1: ", out)
        self.assertIn("REPLAY of 2 processes: PASS (10 records: 10 pass, 0 fail", out)
        only = seen[2][seen[2].index("--only") + 1]
        self.assertRegex("AT-A (b: c)#3/4/1", only)
        self.assertNotRegex("AT-A (b: c)#3/4/11", only)
        self.assertEqual(seen[2][-2:], ["--jobs", "1"])
        self.assertEqual(seen[2].count("--jobs"), 1)

    def test_what_fails_alone_too_fails(self):
        code, out, _ = self.go([([self.LATE, self.total(5, 4, 1)], 1), self.GOOD], ([self.LATE, self.total(1, 0, 1)], 1))
        self.assertEqual(code, 1)
        self.assertNotIn("PASSED ALONE", out)

    def test_a_run_alone_that_ran_something_else_settles_nothing(self):
        for alone in (([], 0), ([self.total(0, 0, 0)], 0), ([self.total(1, 1, 0)], 1), ([self.total(1, 1, 0)], 2),
                      ([self.total(1, 0, 0)], 0)):       # (one that was skipped)
            with self.subTest(alone):
                self.assertEqual(self.go([([self.LATE, self.total(5, 4, 1)], 1), self.GOOD], alone)[0], 1)

    def test_a_named_difference_alone_counts_as_one(self):
        code, out, _ = self.go([([self.LATE, self.total(5, 4, 1)], 1), self.GOOD], ([self.total(1, 0, 0, 1)], 0))
        self.assertEqual(code, 0)
        self.assertIn("(10 records: 9 pass, 0 fail, 1 known", out)

    def test_no_run_alone(self):
        many = ["FAIL AT-A#3/{}/1: x".format(i) for i in range(HR.ALONE_MAX + 1)]
        for first in ((many + [self.total(50, 9, 41)], 1),           # a broad break
                      ([self.LATE], 1),                              # a process that died before its sum
                      ([self.total(5, 4, 1)], 1),                    # a failure with no line of its own
                      ([self.LATE, self.total(5, 4, 1)], 3)):        # another exit: a stand-in that did not start
            with self.subTest(first[1]):
                code, out, seen = self.go([first, self.GOOD])
                self.assertEqual((code, len(seen)), (1, 2), out)


if __name__ == "__main__":
    unittest.main()
