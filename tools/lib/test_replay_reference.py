"""Unit test of tools/helper-replay's --reference (integration review of the golden merge): a
refresh call's git index that a replay replaced where the recording kept it is set aside only
where stock Perl replaces it too in a replay of the same record. Stock Perl is the launcher run
directly, which Windows cannot start (a sh script), so there a replay of a cmd= helper asked a
reference that raised OSError and failed every such record; --reference names how stock Perl
runs here (on Windows `cmd=<Git Bash's bash.exe> $PLUGIN/scripts/<name>-store`).
The helper calls are stand-ins (run_call replaced): nothing here runs Perl, git or a shell.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import contextlib, io, os, shutil, sys, tempfile, unittest

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import callrec  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402
from test_normalize_rules import fentry, index, rec  # noqa: E402

INDEX = "$TMP/repo/.git/index"
OID = "9659bc38a196d9c80bb2c3f7ea348b0afc6de83b"
OLD = index([(0o100644, OID, b"README.md")], stat=111)
NEW = index([(0o100644, OID, b"README.md")], stat=999)
REF = "cmd=/gitbash/bin/bash.exe $PLUGIN/scripts/{}-store"


class Disk:
    """A record set's blob folder, written as tools/golden-record writes it."""

    def __init__(self, root):
        self.root = os.path.join(root, "blobs")
        os.makedirs(self.root)

    def put(self, b):
        sha = callrec.sha256(b)
        with open(os.path.join(self.root, sha), "wb") as f:
            f.write(b)
        return sha


def replace_index(cwd):
    """What git does when it refreshes a stale stat cache: a new file renamed over the index."""
    p = os.path.join(cwd, "repo", ".git", "index")
    with open(p + ".lock", "wb") as f:
        f.write(NEW)
    os.chmod(p + ".lock", 0o600)
    os.replace(p + ".lock", p)


@unittest.skipIf(os.name == "nt" or not shutil.which("ps"), "needs ps (not on Windows)")
class Reference(unittest.TestCase):
    def setUp(self):
        self.hr = load_replay()
        self.work = tempfile.mkdtemp(prefix="replay-reference-test-")
        self.addCleanup(shutil.rmtree, self.work, True)
        disk = Disk(self.work)
        dirs = [{"path": p, "kind": "dir", "mode": "0755", "mtime_rel": 0} for p in ("$TMP", "$TMP/repo", "$TMP/repo/.git")]
        # a refresh call (begin) whose recording kept the index
        # a HOME in the temp folder, as every record run.pl makes has (helper-replay refuses a call with none)
        self.rec = rec(disk, call=("begin", "--sid"), pre=dirs + [fentry(disk, INDEX, OLD, "0644", ino=500)], tmp_len=0,
                       env={"HOME": "$TMP/home"})
        self.rec.update({"id": "T-REF#1/1/1", "launcher": "$PLUGIN/scripts/x-store", "vars": {}, "flags": {}})
        self.blobs = callrec.BlobStore(disk.root)
        self.calls = []
        self.run_call = self.hr.run_call
        self.hr.run_call = self.fake_call
        self.addCleanup(setattr, self.hr, "run_call", self.run_call)
        self.stock_replaces, self.stock_raises = True, False

    def fake_call(self, argv, stdin, env, cwd):
        """The port (a cmd= helper named port) replaces the index; the stock launcher, or the
        reference command, replaces it when stock_replaces; the launcher raises OSError when
        stock_raises, as CreateProcess does for a sh script."""
        self.calls.append((list(argv), dict(env)))
        stock = argv[0].endswith("-store") or argv[0].endswith("bash.exe")
        if stock and self.stock_raises:
            raise OSError(8, "Exec format error")
        if not stock or self.stock_replaces:
            replace_index(cwd)
        return 0, b"", b""

    def replayer(self, *argv):
        a = self.hr.parse(["--no-match-length"] + list(argv))
        rp = self.hr.Replayer(a)
        self.addCleanup(rp.close)
        return rp

    def replay(self, rp):
        return rp.replay("rec.json", self.rec, self.blobs)

    def test_parse(self):
        self.assertEqual(self.hr.parse(["--reference", "none"]).reference, "none")
        self.assertIsNone(self.hr.parse([]).reference)
        for bad in (["--reference", "bash"], ["--reference", "cmd="], ["--reference"]):
            with self.assertRaises(SystemExit), contextlib.redirect_stderr(io.StringIO()):
                self.hr.parse(bad)

    def test_who_is_the_reference(self):
        ref = REF.format("x")
        self.assertTrue(self.replayer().is_stock)
        self.assertFalse(self.replayer("--helper", "cmd=port").is_stock)
        self.assertTrue(self.replayer("--helper", ref, "--reference", ref).is_stock)
        self.assertFalse(self.replayer("--reference", ref).is_stock)
        self.assertFalse(self.replayer("--helper", ref, "--reference", ref, "--fake-hints").is_stock)
        copy = os.path.join(self.work, "plugin-copy")
        shutil.copytree(os.path.join(HERE, "..", "..", "plugin"), copy, symlinks=True)
        self.assertFalse(self.replayer("--plugin", copy).is_stock)

    def test_a_cmd_helper_while_the_stock_run_raises(self):
        # the Windows case before --reference: the oracle has no answer, so the record fails
        # and says why
        self.stock_raises = True
        state, diffs = self.replay(self.replayer("--helper", "cmd=port"))
        self.assertEqual(state, "fail", diffs)
        self.assertTrue(any("no stock Perl replay to check the refresh against: the stock replay did not run: "
                            "fail cannot run " in d and "Exec format error" in d for d in diffs), diffs)
        self.assertEqual([c[0][0] for c in self.calls][:1], ["port"])

    def test_on_windows_the_default_reference_says_what_to_give(self):
        rp = self.replayer("--helper", "cmd=port")
        self.hr.WINDOWS = True
        try:
            state, diffs = self.replay(rp)
        finally:
            self.hr.WINDOWS = False
        self.assertEqual(state, "fail", diffs)
        self.assertTrue(any("--reference 'cmd=<Git Bash's bash.exe> $PLUGIN/scripts/<name>-store'" in d for d in diffs), diffs)
        self.assertEqual(len(self.calls), 1, "no stock run was tried")

    def test_a_named_reference_answers(self):
        ref = REF.format("x")
        self.stock_raises = False
        state, diffs = self.replay(self.replayer("--helper", "cmd=port", "--reference", ref))
        self.assertEqual((state, diffs), ("pass", []))
        port, stock = self.calls
        self.assertEqual(port[0][0], "port")
        self.assertEqual(stock[0][:1], ["/gitbash/bin/bash.exe"])
        self.assertTrue(stock[0][1].endswith("/scripts/x-store"), stock[0])
        self.assertEqual(stock[0][2:], ["begin", "--sid"])
        self.assertEqual(stock[1].get("STORE_HELPER"), "perl")
        self.assertNotIn("STORE_HELPER", port[1])
        # where the reference keeps the index, the port's replacement is a difference
        del self.calls[:]
        self.stock_replaces = False
        state, diffs = self.replay(self.replayer("--helper", "cmd=port", "--reference", ref))
        self.assertEqual(state, "fail", diffs)
        self.assertTrue(any("(a stock Perl replay of this call kept it)" in d for d in diffs), diffs)

    def test_the_reference_itself_asks_no_one(self):
        ref = REF.format("x")
        state, diffs = self.replay(self.replayer("--helper", ref, "--reference", ref))
        self.assertEqual((state, diffs), ("pass", []))
        self.assertEqual(len(self.calls), 1)
        self.assertEqual(self.calls[0][1].get("STORE_HELPER"), "perl")

    def test_none(self):
        state, diffs = self.replay(self.replayer("--helper", "cmd=port", "--reference", "none"))
        self.assertEqual(state, "fail", diffs)
        self.assertTrue(any("(--reference none)" in d for d in diffs), diffs)
        self.assertEqual(len(self.calls), 1)


if __name__ == "__main__":
    unittest.main()
