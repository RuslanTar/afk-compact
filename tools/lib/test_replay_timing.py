"""Unit test of tools/helper-replay's `timing` rule (review of 762cf78): a record whose result
depends on a real-clock budget (AT-E-02 #13/2/1, sweep budget 8,000 ms) that differs after a replay
that ran at least the budget is reported as TIMING, apart from pass and fail; after a shorter
replay a difference is a plain failure. Review of ef1baef: TIMING only when every difference is
what the budget running out explains (budget_expected); a mode or a part before the run-out stays
a failure. An integration review's major finding: a record whose env sets the rule's seam
(STORE_TEST_SWEEP_BUDGET_MS, as sweep.pm reads it) is judged by that budget, so a d5 record (600000
ms) is never excused, and a slow helper that ignores the seam and runs out FAILs.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import os, sys, unittest

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import normalize  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402
from test_normalize_rules import Mem, act, fentry, rdiff, rec, RULES  # noqa: E402


class BudgetTiming(unittest.TestCase):
    def setUp(self):
        hr = load_replay()
        self.rp = object.__new__(hr.Replayer)
        self.rp.rules = normalize.load(os.path.join(HERE, "..", "..", "tests", "golden", "NORMALIZE.json"))

    def test_named_record_at_or_over_its_budget(self):
        rec = {"id": "AT-E-02#13/2/1", "clock": {"elapsed_ms": 6111}}
        note = self.rp.timing(rec, 8498)
        self.assertIsNotNone(note)
        self.assertIn("8000 ms budget", note)
        self.assertIsNotNone(self.rp.timing(rec, 8000))

    def test_under_the_budget_or_another_record_is_a_failure(self):
        self.assertIsNone(self.rp.timing({"id": "AT-E-02#13/2/1", "clock": {}}, 7999))
        self.assertIsNone(self.rp.timing({"id": "AT-E-02#13/1/1", "clock": {}}, 9000))
        self.assertIsNone(self.rp.timing({"id": "AT-E-02#13/2/10", "clock": {}}, 9000))

    def test_a_seam_record_is_judged_by_its_own_budget(self):
        # an integrator review's major: a record made with STORE_TEST_SWEEP_BUDGET_MS=600000 (the
        # d5 pair) ran with that budget, so a replay past 8 s is no reason to excuse it; the
        # replay's 60 s cap stops any call long before 600000 ms
        seam = {"id": "AT-E-02#13/2/1", "clock": {"elapsed_ms": 6380},
                "env": {"STORE_TEST_MODE": "1", "STORE_TEST_SWEEP_BUDGET_MS": "600000"}}
        for ms in (8000, 8216, 61000, 599999):
            self.assertIsNone(self.rp.timing(seam, ms), ms)
        note = self.rp.timing(seam, 600000)
        self.assertIn("600000 ms budget (the record's STORE_TEST_SWEEP_BUDGET_MS)", note)
        # a value sweep.pm does not read (no test mode, a leading 0, 8 digits) leaves budget_ms
        for env in ({"STORE_TEST_SWEEP_BUDGET_MS": "600000"},
                    {"STORE_TEST_MODE": "1", "STORE_TEST_SWEEP_BUDGET_MS": "0600000"},
                    {"STORE_TEST_MODE": "1", "STORE_TEST_SWEEP_BUDGET_MS": "60000000"}):
            note = self.rp.timing(dict(seam, env=env), 8216)
            self.assertIn("8000 ms budget (the rule's budget_ms)", note or "", env)


class Ph:
    def encode(self, b):
        return b


DEST = "$DISP/2026-10-21/2026-10-21_14-05-12_12222222-2b3c4d-evidence"
COPY = "~/store/trash-staging/2026-10-21/2026-10-21_14-05-12_12222222-2b3c4d-evidence"
OLD_INDEX = b"ad14\t$DISP/2026-10-21/old-evidence/small.txt\t$TMP/tmpdir/scratch/small.txt\t1024\t2026-10-21T14:05:12+03:00\n"
HEAD = b"copy_path\torigin\tbytes\tsha256\tmtime\tcopied_at\tmode\tscan\tregen_cmd\tmeaning\n"


def mrow(name, part, scan, meaning):
    return "{}/{}\t$TMP/tmpdir/cap/{}\t9\tsha{}\t2026-10-24T15:53:19+03:00\t2026-10-21T14:05:12+03:00\t0600\t{}\t-\t{}\n".format(
        DEST, name, part, part, scan, meaning).encode()


def irow(part):
    return "sha{}\t{}/{}\t$TMP/tmpdir/cap/{}\t9\t2026-10-21T14:05:12+03:00\n".format(part, DEST, part, part).encode()


def srow(status, part, copy, sha8):
    return "{}\t$TMP/tmpdir/cap/{}\t{}\t9\t{}\n".format(status, part, copy, sha8).encode()


def evrow(copied, ref_only, rb, nbytes):
    return ('{"v":1,"ts":"2026-10-21T14:05:12.000+03:00","ev":"sweep_evidence","nonce":"2b3c4d5e","copied":%d,"dup":0,'
            '"ref_only":%d,"redacted":0,"withheld":0,"missing":0,"referenced_budget":%d,"bytes":%d,"rules":[]}\n'
            % (copied, ref_only, rb, nbytes)).encode()


class BudgetRunOut(unittest.TestCase):
    """A sweep of three 9-byte parts: recorded with parts 1 and 2 copied and part 3 ref-only
    (over the cap); replayed with the budget run out from part 2 on."""

    def setUp(self):
        self.hr = load_replay()

    def recorded(self, sa):
        out = (srow("copied", "part-1.bin", COPY + "/part-1.bin", "aaaa1111") + srow("copied", "part-2.bin", COPY + "/part-2.bin", "bbbb2222")
               + srow("ref-only", "part-3.bin", COPY + "/part-3.bin.ref.txt", "cccc3333")
               + b"TOTAL copied=2 dup=0 ref_only=1 redacted=0 withheld=0 referenced_budget=0\n")
        post = [{"path": DEST, "kind": "dir", "mode": "0700", "mtime_rel": 0},
                fentry(sa, DEST + "/MANIFEST.tsv", HEAD + mrow("part-1.bin", "part-1.bin", "full", "automatic evidence copy")
                       + mrow("part-2.bin", "part-2.bin", "full", "automatic evidence copy")
                       + mrow("part-3.bin.ref.txt", "part-3.bin", "ref-only", "over the size cap")),
                fentry(sa, DEST + "/part-1.bin", b"one\0\0\0\0\0\0"), fentry(sa, DEST + "/part-2.bin", b"two\0\0\0\0\0\0"),
                fentry(sa, DEST + "/part-3.bin.ref.txt", b"origin: $TMP/tmpdir/cap/part-3.bin\n"),
                fentry(sa, "$WATCH/evidence-index.tsv", OLD_INDEX + irow("part-1.bin") + irow("part-2.bin"), ino=7),
                fentry(sa, "$WATCH/s.classic.jsonl", evrow(2, 1, 0, 18))]
        pre = [fentry(sa, "$WATCH/evidence-index.tsv", OLD_INDEX, ino=7)]
        return rec(sa, pre=pre, post=post, stdout=out)

    def replayed(self, sb, dest_mode="0700", part1=b"one\0\0\0\0\0\0"):
        out = (srow("copied", "part-1.bin", COPY + "/part-1.bin", "aaaa1111") + srow("referenced-budget", "part-2.bin", "-", "-")
               + srow("referenced-budget", "part-3.bin", "-", "-")
               + b"TOTAL copied=1 dup=0 ref_only=0 redacted=0 withheld=0 referenced_budget=2\n")
        post = [{"path": DEST, "kind": "dir", "mode": dest_mode, "mtime": 0},
                fentry(sb, DEST + "/MANIFEST.tsv", HEAD + mrow("part-1.bin", "part-1.bin", "full", "automatic evidence copy")),
                fentry(sb, DEST + "/part-1.bin", part1),
                fentry(sb, "$WATCH/evidence-index.tsv", OLD_INDEX + irow("part-1.bin"), ino=70),
                fentry(sb, "$WATCH/s.classic.jsonl", evrow(1, 0, 2, 9))]
        restored = [fentry(sb, "$WATCH/evidence-index.tsv", OLD_INDEX, ino=70)]
        return act(sb, post=post, restored=restored, stdout=out), out

    def rest(self, a, sa, b, sb, b_out):
        adj = self.hr.budget_expected(a, sa, b_out)
        self.assertIsNotNone(adj)
        rec2, extra, k, n = adj
        self.assertEqual((k, n), (1, 3))
        return normalize.diff_records(rec2, self.hr.Layered(extra, sa), b, sb, RULES, {}, pre=False, mode="replay")

    def test_a_budget_run_out_alone_is_explained(self):
        sa, sb = Mem(), Mem()
        a = self.recorded(sa)
        b, out = self.replayed(sb)
        self.assertNotEqual(rdiff(a, sa, b, sb), [])
        self.assertEqual(self.rest(a, sa, b, sb, out), [])

    def test_a_mode_beside_the_run_out_is_a_failure(self):
        # review of ef1baef: the evidence folder chmod 0755 instead of 0700 was swallowed
        sa, sb = Mem(), Mem()
        a = self.recorded(sa)
        b, out = self.replayed(sb, dest_mode="0755")
        self.assertTrue(any("kind/mode" in d for d in self.rest(a, sa, b, sb, out)))

    def test_a_part_before_the_run_out_is_compared(self):
        sa, sb = Mem(), Mem()
        a = self.recorded(sa)
        b, out = self.replayed(sb, part1=b"ONE\0\0\0\0\0\0")
        self.assertTrue(any("part-1.bin" in d for d in self.rest(a, sa, b, sb, out)))

    def judge(self, env, elapsed):
        # Replayer._judge on one run: the recorded sweep against a run-out replay that took
        # `elapsed` ms (a slow helper that ignores the seam: that review's probe mutant)
        sa, sb = Mem(), Mem()
        a = self.recorded(sa)
        a.update(id="AT-E-02#13/2/1", env=env)
        b, out = self.replayed(sb)
        b.update(unmarked=[], beside=[])
        rp = object.__new__(self.hr.Replayer)
        rp.rules = normalize.load(os.path.join(HERE, "..", "..", "tests", "golden", "NORMALIZE.json"))
        rp.used, rp.is_stock, rp.args, rp.native, rp.every = {}, True, self.hr.Args(), False, None
        return rp._judge("rec.json", a, sa, {"actual": b, "mem": sb, "out": out, "elapsed": elapsed, "ph": Ph()})

    def test_a_seam_record_that_runs_out_fails(self):
        # without the seam (records made before 27136655) a run-out past 8 s is TIMING; with the
        # seam the call had 600000 ms, so the same run-out is a helper that ignores it: FAIL
        state, diffs = self.judge({}, 8216)
        self.assertEqual(state, "timing", diffs)
        self.assertEqual(self.judge({}, 7000)[0], "fail")
        state, diffs = self.judge({"STORE_TEST_MODE": "1", "STORE_TEST_SWEEP_BUDGET_MS": "600000"}, 8216)
        self.assertEqual(state, "fail", diffs)
        self.assertFalse(any("timing-dependent" in d for d in diffs), diffs)

    def test_no_run_out_in_the_output_is_no_explanation(self):
        sa, sb = Mem(), Mem()
        a = self.recorded(sa)
        b, out = self.replayed(sb)
        self.assertIsNone(self.hr.budget_expected(a, sa, out.replace(b"referenced-budget", b"ref-only")))
        # a recorded TOTAL that does not count its own rows is not adjusted either
        sbad = Mem()
        bad = rec(sbad, stdout=srow("copied", "part-1.bin", COPY + "/part-1.bin", "a") + srow("copied", "part-2.bin", COPY + "/part-2.bin", "b")
                  + srow("ref-only", "part-3.bin", "-", "c") + b"TOTAL copied=3 dup=0 ref_only=0 redacted=0 withheld=0 referenced_budget=0\n")
        self.assertIsNone(self.hr.budget_expected(bad, sbad, out))


if __name__ == "__main__":
    unittest.main()
