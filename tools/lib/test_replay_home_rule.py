"""Unit test of tools/helper-replay's home rule at its call site (the d8 replay, HT-PR-04):
helper-replay checks the words after the helper's command, whose first word is the subcommand
(isolate.argv_link_problems with sub_at 0), so a prune dry run's --root is read, not written,
as tests/helper/Isolate.pm reads it, and the same --root with --apply is still a write root the
rule refuses outside the replay's temp folder.
The helper calls are stand-ins (run_call replaced): nothing here runs Perl, git or a shell.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import os, shutil, sys, tempfile, unittest

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import callrec  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402
from test_normalize_rules import rec  # noqa: E402
from test_replay_reference import Disk  # noqa: E402

# a folder outside the replay's temp folder and outside any home (HT-PR-04 names the macOS join
# point /System/Volumes/Data)
ROOT = "/opt/afk-home-rule-test-root"


@unittest.skipIf(os.name == "nt", "the stand-in record names a unix root")
class PruneDryRunRoot(unittest.TestCase):
    def setUp(self):
        self.hr = load_replay()
        self.work = tempfile.mkdtemp(prefix="replay-home-rule-test-")
        self.addCleanup(shutil.rmtree, self.work, True)
        self.disk = Disk(self.work)
        self.blobs = callrec.BlobStore(self.disk.root)
        self.calls = []
        run_call = self.hr.run_call
        self.hr.run_call = self.fake_call
        self.addCleanup(setattr, self.hr, "run_call", run_call)

    def fake_call(self, argv, stdin, env, cwd):
        self.calls.append(list(argv))
        return 0, b"", b""

    def replay(self, *words):
        dirs = [{"path": "$TMP", "kind": "dir", "mode": "0755", "mtime_rel": 0}]
        r = rec(self.disk, call=words, pre=dirs, tmp_len=0, env={"HOME": "$TMP/home"})
        r.update({"id": "T-HR#1/1/1", "launcher": "$PLUGIN/scripts/x-store", "vars": {}, "flags": {}})
        rp = self.hr.Replayer(self.hr.parse(["--no-match-length"]))
        self.addCleanup(rp.close)
        return rp.replay("rec.json", r, self.blobs)

    def test_a_dry_run_root_is_read(self):
        state, diffs = self.replay("prune", "--root", ROOT)
        self.assertEqual((state, diffs), ("pass", []))
        self.assertEqual([c[-3:] for c in self.calls], [["prune", "--root", ROOT]])

    def test_an_applied_root_is_refused(self):
        state, diffs = self.replay("prune", "--apply", "--root", ROOT)
        self.assertEqual(state, "fail", diffs)
        self.assertTrue(any("refused by the home rule" in d and "--root " + ROOT in d for d in diffs), diffs)
        self.assertEqual(self.calls, [], "a refused call never starts")

    def test_a_dry_run_keeps_its_other_write_roots(self):
        state, diffs = self.replay("prune", "--root", ROOT, "--to", ROOT + "-to")
        self.assertEqual(state, "fail", diffs)
        self.assertTrue(any("refused by the home rule" in d and "--to " + ROOT + "-to" in d for d in diffs), diffs)
        self.assertFalse(any("the argv --root" in d for d in diffs), diffs)


if __name__ == "__main__":
    unittest.main()
