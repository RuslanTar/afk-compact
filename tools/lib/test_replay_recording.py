"""Unit tests of a recording's pinned trees (the Windows replay rules;
ROOT 11 and 12): tools/golden-record writes DIR/recording.json (the commit, the plugin
tree stock Perl ran and the fixture tree, each file's bytes in DIR/blobs) and tools/helper-replay
- stages $FIX as the recording's own fixture tree, recorded mtimes and all, when this checkout's
  fixtures differ (AT-E-10 and AT-QA-02/03/05 key the queue caps cache by the stub's mtime), and says what an
  older recording without recording.json leaves (a NOTE);
- takes the recording's plugin as the stock reference: a replay of another plugin (a Perl fix in
  this checkout) is not the reference, and its stock oracle runs the pinned plugin tree, written
  from the recording's blobs; where the OS reports no exec bit (Windows) the pinned bits stand in,
  so a unix recording's plugin is still the reference;
- starts with no git on PATH (the hidden Git Bash leg), with recording.json and without.
- in a copy inside another repo's work tree (tools/check's BT-02 drill) names the plugin not checked.
golden-record refuses on stale GEN files, pins before the suite runs, and --convert carries
recording.json and its blobs.
Nothing here runs Perl, git (but `git status` in golden-record's meta) or a shell.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import contextlib, importlib.machinery, importlib.util, io, json, os, shutil, sys, tempfile, unittest
from unittest import mock

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import callrec  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402


def load_golden_record():
    path = os.path.join(HERE, "..", "golden-record")
    loader = importlib.machinery.SourceFileLoader("golden_record", path)
    spec = importlib.util.spec_from_loader("golden_record", loader)
    mod = importlib.util.module_from_spec(spec)
    loader.exec_module(mod)
    return mod


class Trees(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="replay-recording-test-")
        self.addCleanup(shutil.rmtree, self.d, True)
        self.src = os.path.join(self.d, "src")
        os.makedirs(os.path.join(self.src, "bin"))
        for rel, data, mode in (("bin/stub", b"#!/bin/sh\n", 0o755), ("a.txt", b"a\n", 0o644)):
            p = os.path.join(self.src, *rel.split("/"))
            with open(p, "wb") as f:
                f.write(data)
            os.chmod(p, mode)
        os.utime(os.path.join(self.src, "bin", "stub"), ns=(1_700_000_000_123_456_789,) * 2)
        with open(os.path.join(self.src, ".DS_Store"), "wb") as f:
            f.write(b"junk")
        self.blobs = callrec.BlobStore(os.path.join(self.d, "blobs"))

    def test_manifest_digest_differs_write(self):
        m = callrec.tree_manifest(self.src, self.blobs)
        self.assertEqual(sorted(m), ["a.txt", "bin/stub"], "Finder's .DS_Store is left out")
        self.assertTrue(m["bin/stub"]["exec"])
        self.assertFalse(m["a.txt"]["exec"])
        self.assertEqual(m["bin/stub"]["mtime_ns"], 1_700_000_000_123_456_789)
        self.assertEqual(callrec.tree_differs(m, self.src), [])
        dst = callrec.tree_write(m, self.blobs, os.path.join(self.d, "copy"))
        self.assertEqual(callrec.tree_differs(m, dst), [], "bytes, exec bits and mtimes come back")
        self.assertEqual(os.stat(os.path.join(dst, "bin", "stub")).st_mode & 0o777, 0o755)
        # the digest is of paths, bytes and exec bits, not mtimes
        moved = json.loads(json.dumps(m))
        moved["bin/stub"]["mtime_ns"] += 5_000_000_000
        self.assertEqual(callrec.tree_digest(moved), callrec.tree_digest(m))
        self.assertEqual(callrec.tree_differs(moved, self.src), ["bin/stub"])
        self.assertEqual(callrec.tree_differs(moved, self.src, mtimes=False), [])
        # a microsecond's rounding (a file system with coarser times) is not a difference
        near = json.loads(json.dumps(m))
        near["bin/stub"]["mtime_ns"] += 999
        self.assertEqual(callrec.tree_differs(near, self.src), [])
        os.chmod(os.path.join(self.src, "a.txt"), 0o755)
        self.assertEqual(callrec.tree_differs(m, self.src), ["a.txt"])
        with open(os.path.join(self.src, "new"), "wb") as f:
            f.write(b"n")
        self.assertEqual(callrec.tree_differs(m, self.src), ["a.txt", "new"])
        other = dict(m, **{"a.txt": dict(m["a.txt"], sha="0" * 64)})
        self.assertNotEqual(callrec.tree_digest(other), callrec.tree_digest(m))

    def test_windows_reports_no_exec_bit(self):
        # CPython on Windows sets S_IEXEC only for .exe/.bat/.cmd/.com names: a manifest made
        # there knows no exec bit, and takes the pinned one where path and bytes agree
        m = callrec.tree_manifest(self.src, self.blobs)
        with mock.patch.object(callrec, "EXEC_BITS", False):
            nt = callrec.tree_manifest(self.src)
            self.assertIsNone(nt["bin/stub"]["exec"])
            self.assertNotEqual(callrec.tree_digest(nt), callrec.tree_digest(m), "without the pin the bit is lost")
            self.assertEqual(callrec.tree_digest(nt, like=m), callrec.tree_digest(m))
            self.assertEqual(callrec.tree_differs(m, self.src), [], "an unknown exec bit is no difference")
            os.chmod(os.path.join(self.src, "a.txt"), 0o755)
            self.assertEqual(callrec.tree_differs(m, self.src), [])
            # other bytes keep their own (unknown) bit: the digest differs
            with open(os.path.join(self.src, "bin", "stub"), "wb") as f:
                f.write(b"#!/bin/sh\necho changed\n")
            self.assertNotEqual(callrec.tree_digest(callrec.tree_manifest(self.src), like=m), callrec.tree_digest(m))

    def test_write_refuses(self):
        m = callrec.tree_manifest(self.src, self.blobs)
        with self.assertRaises(callrec.RecordError):
            callrec.tree_write({"../x": m["a.txt"]}, self.blobs, os.path.join(self.d, "c1"))
        with self.assertRaises(callrec.RecordError):
            callrec.tree_write({"x": dict(m["a.txt"], sha="1" * 64)}, self.blobs, os.path.join(self.d, "c2"))

    def test_read_recording(self):
        self.assertIsNone(callrec.read_recording(self.d))
        with open(os.path.join(self.d, callrec.RECORDING), "w") as f:
            f.write(json.dumps({"format": "other"}))
        self.assertIsNone(callrec.read_recording(self.d))


class GoldenRecordMeta(unittest.TestCase):
    """recording.json as tools/golden-record writes it, and its move from the work folder into DIR."""

    def test_meta_and_convert(self):
        gr = load_golden_record()
        d = tempfile.mkdtemp(prefix="replay-recording-test-")
        self.addCleanup(shutil.rmtree, d, True)
        work, out = os.path.join(d, "work"), os.path.join(d, "out")
        os.makedirs(work)
        os.makedirs(os.path.join(out, "blobs"))
        meta = gr.write_meta(work)
        self.assertEqual(meta["format"], callrec.RECORDING_FORMAT)
        self.assertEqual(meta["plugin"]["digest"], callrec.tree_digest(callrec.tree_manifest(os.path.join(REPO, "plugin"))))
        self.assertIn("bin/queue-stub", meta["fixtures"]["files"])
        self.assertTrue(meta["fixtures"]["files"]["bin/queue-stub"]["exec"])
        self.assertRegex(meta.get("commit") or "", r"^[0-9a-f]{40}$")
        line = gr.put_meta(work, out)
        self.assertRegex(line, r"^recording: commit [0-9a-f]{12}.*, plugin [0-9a-f]{12} \(\d+ files\), fixtures \d+ files$")
        back = callrec.read_recording(out)
        self.assertEqual(back, meta)
        blobs = callrec.BlobStore(os.path.join(out, "blobs"))
        for tree in ("plugin", "fixtures"):
            for rel, e in back[tree]["files"].items():
                self.assertTrue(blobs.has(e["sha"]), (tree, rel))
        self.assertIsNone(gr.put_meta(os.path.join(d, "none"), out))

    def test_record_checks_gen_then_pins_before_the_suite(self):
        gr = load_golden_record()
        d = tempfile.mkdtemp(prefix="replay-recording-test-")
        self.addCleanup(shutil.rmtree, d, True)
        order = []

        class Stop(Exception):
            pass

        def meta(work):
            order.append(("meta", os.path.isdir(work)))
            raise Stop()
        gr.check_gen = lambda: order.append(("gen",))
        gr.write_meta = meta
        run = mock.Mock(side_effect=AssertionError("the build or the suite ran before the pin"))
        with mock.patch.object(gr.subprocess, "run", run), mock.patch.object(gr.subprocess, "Popen", run):
            with self.assertRaises(Stop):
                gr.record(os.path.join(d, "out"), os.path.join(d, "tmp"), False, [])
        self.assertEqual(order, [("gen",), ("meta", True)])
        self.assertEqual(os.listdir(os.path.join(d, "tmp")), [], "the work folder is removed")

    def test_record_refuses_stale_gen_files(self):
        gr = load_golden_record()
        failed = mock.Mock(returncode=1, stdout="BUILD CHECK: FAIL\nstale plugin/scripts/x-store\n", stderr="")
        err = io.StringIO()
        with mock.patch.object(gr.subprocess, "run", return_value=failed), contextlib.redirect_stderr(err), \
                self.assertRaises(SystemExit):
            gr.check_gen()
        self.assertIn("run tools/build first", err.getvalue())
        self.assertIn("stale plugin/scripts/x-store", err.getvalue())
        ok = mock.Mock(returncode=0, stdout="BUILD CHECK: PASS\n", stderr="")
        with mock.patch.object(gr.subprocess, "run", return_value=ok):
            self.assertIsNone(gr.check_gen())

    def test_convert_carries_recording_json(self):
        # a kept raw folder (--keep-raw) with recording.json and its blobs: --convert puts both
        # into DIR, and the summary names the pin
        gr = load_golden_record()
        d = tempfile.mkdtemp(prefix="replay-recording-test-")
        self.addCleanup(shutil.rmtree, d, True)
        work, out = os.path.join(d, "work"), os.path.join(d, "out")
        os.makedirs(os.path.join(work, "raw"))
        with open(os.path.join(work, "raw", "calls.tsv"), "w", encoding="utf-8") as f:
            f.write("tag\tstate\n")
        meta = gr.write_meta(work)
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            try:
                gr.convert(work, out)
            except SystemExit:
                pass
        self.assertEqual(callrec.read_recording(out), meta)
        self.assertRegex(buf.getvalue(), r"(?m)^recording: commit ")
        blobs = callrec.BlobStore(os.path.join(out, "blobs"))
        for rel, e in meta["plugin"]["files"].items():
            self.assertTrue(blobs.has(e["sha"]), rel)

    def test_convert_names_recorder_faults_and_calls_not_recorded(self):
        # AT-WF-01: a recorded call whose recorder failed (run.pl moved its
        # recorder-failed note into raw/) is MISSING with its cause and fails the recording; a
        # no-perl note and run.pl's own reasons (runner-self-test: AT-RN-01..05's hsa, hsb, hsc)
        # are calls not recorded, each listed with its reason
        gr = load_golden_record()
        d = tempfile.mkdtemp(prefix="replay-recording-test-")
        self.addCleanup(shutil.rmtree, d, True)

        def run(calls, notes):
            work, out = os.path.join(d, "work"), os.path.join(d, "out")
            shutil.rmtree(work, True)
            # run.pl's --record folder (work/raw): calls.tsv, and the notes it moved into raw/
            os.makedirs(os.path.join(work, "raw", "raw"))
            with open(os.path.join(work, "raw", "calls.tsv"), "w", encoding="utf-8") as f:
                f.write("tag\tstate\n" + "".join("{}\t{}\n".format(t, st) for t, st in calls))
            for n in notes:
                with open(os.path.join(work, "raw", "raw", "unrecorded-runner-{}.json".format(n["tag"].replace("/", "-"))),
                          "w", encoding="utf-8") as f:
                    f.write(json.dumps(dict(n, format=callrec.RAW_FORMAT)) + "\n")
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                rc = gr.convert(work, out)
            return rc, buf.getvalue()
        why = "the capture: write /x/raw/.1-2.json.ab.tmp: Operation not permitted"
        rc, text = run([("5/1/1", "recorded"), ("5/2/1", "recorded"), ("89/hsa/1", "not-recorded:runner-self-test")],
                       [{"unrecorded": "recorder-failed", "tag": "5/1/1", "why": why}, {"unrecorded": "no-perl", "tag": "5/2/1"}])
        self.assertEqual(rc, 1, text)
        self.assertIn("MISSING record for call 5/1/1 (the call's note: recorder-failed: {})".format(why), text)
        self.assertRegex(text, r"(?m)^helper calls the runner made: 3; recordable: 1; not recorded: 1 not-recorded:no-perl, "
                                     r"1 not-recorded:runner-self-test$")
        self.assertRegex(text, r"(?m)^not recorded: call 5/2/1 \(no-perl\)$")
        self.assertRegex(text, r"(?m)^not recorded: call 89/hsa/1 \(runner-self-test\)$")
        self.assertRegex(text, r"(?m)^GOLDEN RECORD: FAIL \(0 records\)$")
        # a reason this tool does not know is a fault too; a fault note of a call with no
        # calls.tsv line still fails
        rc, text = run([("6/1/1", "recorded")], [{"unrecorded": "who-knows", "tag": "6/1/1"},
                                                 {"unrecorded": "recorder-failed", "tag": "7/1/1", "why": "set-up: x"}])
        self.assertEqual(rc, 1, text)
        self.assertIn("MISSING record for call 6/1/1 (the call's note: who-knows)", text)
        self.assertIn("RECORDER FAULT for call 7/1/1: recorder-failed: set-up: x", text)
        # calls not recorded alone pass
        rc, text = run([("89/hsa/1", "not-recorded:runner-self-test"), ("5/2/1", "recorded")],
                       [{"unrecorded": "no-perl", "tag": "5/2/1"}])
        self.assertEqual(rc, 0, text)
        self.assertRegex(text, r"(?m)^GOLDEN RECORD: PASS \(0 records\)$")


@unittest.skipIf(os.name == "nt", "stands in from unix")
class ReplayPins(unittest.TestCase):
    """helper-replay against a record folder whose recording.json pins the trees."""

    @classmethod
    def setUpClass(cls):
        cls.d = tempfile.mkdtemp(prefix="replay-recording-test-")
        cls.blobs = callrec.BlobStore(os.path.join(cls.d, "blobs"))
        cls.plugin = callrec.tree_manifest(os.path.join(REPO, "plugin"), cls.blobs)
        cls.fixtures = callrec.tree_manifest(os.path.join(REPO, "tests", "fixtures"), cls.blobs)

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.d, True)

    def setUp(self):
        self.hr = load_replay()
        self.records = tempfile.mkdtemp(prefix="replay-recording-records-", dir=self.d)
        os.symlink(os.path.join(self.d, "blobs"), os.path.join(self.records, "blobs"))

    def pin(self, plugin=None, fixtures=None):
        plugin = plugin or self.plugin
        fixtures = fixtures or self.fixtures
        with open(os.path.join(self.records, callrec.RECORDING), "w", encoding="utf-8") as f:
            f.write(json.dumps({"format": callrec.RECORDING_FORMAT, "commit": None, "dirty": [],
                                "plugin": {"digest": callrec.tree_digest(plugin), "files": plugin},
                                "fixtures": {"digest": callrec.tree_digest(fixtures), "files": fixtures}}))

    def replayer(self, *argv):
        rp = self.hr.Replayer(self.hr.parse(["--no-match-length", "--records", self.records] + list(argv)))
        self.addCleanup(rp.close)
        return rp

    def test_legacy_recording_notes(self):
        rp = self.replayer()
        self.assertIsNone(rp.fix)
        self.assertTrue(rp.is_stock)
        self.assertTrue(any("pins no fixture tree" in n and "AT-E-10 and AT-QA-02/03/05" in n for n in rp.notes), rp.notes)
        self.assertTrue(any("pins no plugin" in n for n in rp.notes), rp.notes)

    def test_same_fixtures_use_the_checkout(self):
        self.pin()
        rp = self.replayer()
        self.assertIsNone(rp.fix)
        self.assertTrue(rp.is_stock)
        self.assertIsNone(rp.ref_plugin)
        self.assertEqual(rp.notes, [])

    def test_fixture_mtimes_differ(self):
        fx = json.loads(json.dumps(self.fixtures))
        fx["bin/queue-stub"]["mtime_ns"] -= 86400 * 10 ** 9
        self.pin(fixtures=fx)
        rp = self.replayer()
        self.assertIsNotNone(rp.fix)
        self.assertEqual(os.path.dirname(rp.fix), os.path.join(os.path.realpath(REPO), "tmp"))
        self.assertTrue(os.path.basename(rp.fix).startswith("f"), rp.fix)
        self.assertEqual(os.stat(os.path.join(rp.fix, "bin", "queue-stub")).st_mtime_ns, fx["bin/queue-stub"]["mtime_ns"])
        self.assertTrue(any("1 fixture file differ" in n and "bin/queue-stub" in n for n in rp.notes), rp.notes)
        rec = {"env": {}, "vars": {"FIX": "$REPO/tests/fixtures", "QS": "$FIX/bin/queue-stub", "TMP": None}}
        values = rp.values_for(rec, "/nonexistent/replay-x")
        self.assertEqual(values["FIX"], os.fsencode(rp.fix))
        self.assertEqual(values["QS"], os.fsencode(os.path.join(rp.fix, "bin", "queue-stub")))
        base = rp._fix_base
        rp.close()
        self.assertFalse(os.path.exists(base))
        # the staged path takes the recorded $FIX length when it can (byte totals over files
        # that name it), shorter or longer than the checkout's own
        under = len(os.fsencode(os.path.join(os.path.realpath(REPO), "tmp")))
        for want in (under + 1 + 8 + 12, under + 1 + 8 + 100):
            rp = self.hr.Replayer(self.hr.parse(["--no-match-length", "--records", self.records]), fix_len=want)
            self.addCleanup(rp.close)
            self.assertEqual(len(os.fsencode(rp.fix)), want, rp.fix)
            self.assertEqual(os.stat(os.path.join(rp.fix, "bin", "queue-stub")).st_mtime_ns, fx["bin/queue-stub"]["mtime_ns"])

    def test_fixtures_tmp_places_the_copy(self):
        # The Windows kit gives its w/rt as --fixtures-tmp, so the copy of the recording's
        # fixture tree is written there, not in the snapshot's tmp/; the stock reference's
        # replayer shares it (its parent's $FIX), and a tmp_in_repo
        # record's own temp folder stays under this repo's tmp/ (it must lie in a git work tree)
        fx = json.loads(json.dumps(self.fixtures))
        fx["bin/queue-stub"]["mtime_ns"] -= 86400 * 10 ** 9
        self.pin(fixtures=fx)
        out = tempfile.mkdtemp(prefix="fixtures-tmp-", dir=self.d)
        rp = self.replayer("--fixtures-tmp", out)
        self.assertEqual(os.path.dirname(rp.fix), os.path.realpath(out))
        self.assertEqual(os.stat(os.path.join(rp.fix, "bin", "queue-stub")).st_mtime_ns, fx["bin/queue-stub"]["mtime_ns"])
        self.assertTrue(any("written under --fixtures-tmp " + os.path.realpath(out) in n for n in rp.notes), rp.notes)
        before = set(os.listdir(os.path.join(REPO, "tmp")))
        base, tmp = rp.temp_for({"id": "T#1/1/1", "lens": {}, "flags": {"tmp_in_repo": True}})
        self.addCleanup(shutil.rmtree, base, True)
        self.assertEqual(os.path.dirname(base), os.path.realpath(os.path.join(REPO, "tmp")))
        self.assertNotIn(os.path.basename(base), before)
        fix_base = rp._fix_base
        rp.close()
        self.assertFalse(os.path.exists(fix_base))
        self.assertEqual(os.listdir(out), [])
        for argv in (["--scenarios"], ["--cases"], ["--selftest"]):
            with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                self.hr.parse(argv + ["--fixtures-tmp", out])
        # a --fixtures-tmp that would open the home rule (isolate.work_base_problems, run.pl
        # --repo-tmp's twin): a link, a file, a folder above every home; refused before anything
        os.symlink(out, os.path.join(self.d, "fixtures-link"))
        with open(os.path.join(self.d, "fixtures-file"), "w") as f:
            f.write("x")
        for bad in (os.path.join(self.d, "fixtures-link"), os.path.join(self.d, "fixtures-file"), "/"):
            with self.subTest(bad):
                err = io.StringIO()
                with contextlib.redirect_stderr(err), self.assertRaises(SystemExit):
                    self.hr.parse(["--records", self.records, "--fixtures-tmp", bad])
                self.assertIn("--fixtures-tmp refused", err.getvalue())

    def test_stock_needs_the_reference_command(self):
        # ROOT 12's parity hole (replay review): the recording's own
        # plugin is the reference only for the reference's command. A port replay of a recording
        # whose digest matches is not stock, so it asks the stock oracle rather than setting
        # aside each refresh call's replaced git index; nor is a --fake-hints replay
        self.pin()
        self.assertTrue(self.replayer().is_stock)
        self.assertFalse(self.replayer("--helper", "cmd=port").is_stock)
        self.assertTrue(self.replayer("--helper", "cmd=bash x-store", "--reference", "cmd=bash x-store").is_stock)
        self.assertFalse(self.replayer("--helper", "cmd=bash x-store").is_stock)
        # the whole command, not its interpreter word: a port run through a bash wrapper is not
        # the reference the kit runs as `cmd=<bash> <the sh launcher>`
        self.assertFalse(self.replayer("--helper", "cmd=bash port", "--reference", "cmd=bash x-store").is_stock)
        # nor its script word alone: another interpreter running the launcher is not the reference
        self.assertFalse(self.replayer("--helper", "cmd=sh x-store", "--reference", "cmd=bash x-store").is_stock)
        self.assertFalse(self.replayer("--fake-hints").is_stock)

    @unittest.skipIf(not shutil.which("ps"), "needs ps")
    def test_a_port_replay_builds_the_stock_oracle(self):
        # the review's second half of ROOT 12's hole: one refresh record replayed with run_call
        # stood in, on a recording pinned to this checkout's own trees. The port replay builds a
        # StockOracle, which runs the stock replay once the port replaced the kept index; the
        # stock replay builds none. A replay that kept is_stock right but stopped building the
        # oracle would set every replaced index aside unasked: no stock call here
        from test_normalize_rules import fentry, rec
        from test_replay_reference import INDEX, OLD, Disk, replace_index
        self.pin()
        disk = Disk(tempfile.mkdtemp(prefix="pins-oracle-", dir=self.d))
        dirs = [{"path": p, "kind": "dir", "mode": "0755", "mtime_rel": 0} for p in ("$TMP", "$TMP/repo", "$TMP/repo/.git")]
        r = rec(disk, call=("begin", "--sid"), pre=dirs + [fentry(disk, INDEX, OLD, "0644", ino=500)], tmp_len=0,
                env={"HOME": "$TMP/home"})
        r.update({"id": "T-PIN#1/1/1", "launcher": "$PLUGIN/scripts/x-store", "vars": {}, "flags": {}})
        blobs = callrec.BlobStore(disk.root)
        calls, built = [], []
        real = self.hr.StockOracle

        def fake_call(argv, stdin, env, cwd):
            calls.append(argv[0])
            replace_index(cwd)
            return 0, b"", b""

        class Seen(real):
            def __init__(self, rp, *rest):
                built.append(rp)
                super().__init__(rp, *rest)
        with mock.patch.object(self.hr, "run_call", fake_call), mock.patch.object(self.hr, "StockOracle", Seen):
            port = self.replayer("--helper", "cmd=port")
            state, diffs = port.replay("rec.json", r, blobs)
            self.assertEqual(state, "pass", diffs)
            self.assertEqual(built, [port], "the port replay asks the stock oracle")
            self.assertEqual(calls[0], "port")
            self.assertTrue(any(c.endswith("-store") for c in calls[1:]), calls)
            del built[:], calls[:]
            state, diffs = self.replayer().replay("rec.json", r, blobs)
            self.assertEqual(state, "pass", diffs)
            self.assertEqual(built, [], "the stock replay is its own reference")
            self.assertEqual(len(calls), 1, calls)

            # a case that recorded Perl by name: a native helper is never started with that word
            named, got = dict(r, env=dict(r["env"], STORE_HELPER="perl")), []

            def env_of(argv, stdin, env, cwd):
                got.append((argv[0] == "port", env.get("STORE_HELPER")))
                return fake_call(argv, stdin, env, cwd)
            with mock.patch.object(self.hr, "run_call", env_of):
                self.replayer("--helper", "cmd=port").replay("rec.json", named, blobs)
                self.replayer().replay("rec.json", named, blobs)
            self.assertEqual(got[0], (True, None))
            self.assertEqual({g for g in got[1:]}, {(False, "perl")})

            # a reference that stops elsewhere than the recorded call is no reference: on Windows its
            # refusal (exit 3) used to read as "Perl kept the index"
            def refused(argv, stdin, env, cwd):
                if argv[0] != "port":
                    return 3, b"REFUSED: no-stage\n", b""
                replace_index(cwd)
                return 0, b"", b""
            with mock.patch.object(self.hr, "run_call", refused):
                state, diffs = self.replayer("--helper", "cmd=port").replay("rec.json", r, blobs)
            self.assertEqual(state, "fail")
            self.assertTrue(any("exited 3 where the recorded call exited 0" in d for d in diffs), diffs)
            self.assertFalse(any("kept it" in d for d in diffs), diffs)

    def test_windows_exec_bits_keep_the_reference(self):
        # recorded on unix (exec bits pinned), replayed where os.stat reports none: the same
        # plugin is still the reference (no false NOTE, no pinned tree written, no second replay)
        self.pin()
        with mock.patch.object(callrec, "EXEC_BITS", False):
            rp = self.replayer()
            self.assertTrue(rp.is_stock)
            self.assertIsNone(rp.ref_plugin)
            self.assertIsNone(rp.fix, "the fixtures' exec bits are not a difference there either")
            self.assertEqual(rp.notes, [])

    def test_starts_with_no_git_on_path(self):
        # the hidden Git Bash leg: a kit recording has no recording.json (the legacy branch runs
        # `git status`), a CI recording has one
        for pinned in (False, True):
            if pinned:
                self.pin()
            with mock.patch.dict(os.environ, {"PATH": "/bin"}):
                rp = self.replayer()
            self.assertFalse(rp.git_here, pinned)
            if not pinned:
                self.assertTrue(any("not checked: no git" in n for n in rp.notes), rp.notes)

    def test_a_copy_inside_another_work_tree_is_not_checked(self):
        # tools/check's BT-02 drill copy (tmp/rename, no .git): git status there would answer for
        # the outer repo, so the legacy NOTE says the plugin was not checked (tools/lib/checkout.py)
        real = self.hr.subprocess.run

        def run(argv, *a, **kw):
            if argv[:1] == ["git"] and "status" in argv:
                raise AssertionError("git status ran in a copy that is not a checkout of its own")
            return real(argv, *a, **kw)
        with mock.patch.object(self.hr.checkout, "own_state", return_value="not own"), \
                mock.patch.object(self.hr.subprocess, "run", side_effect=run):
            rp = self.replayer()
        self.assertTrue(any("pins no plugin" in n and "(not checked: not a git checkout of its own)" in n
                            for n in rp.notes), rp.notes)
        rp = self.replayer()
        self.assertTrue(any("pins no plugin" in n and ("the same as HEAD" in n or "differ from HEAD" in n)
                            for n in rp.notes) or not self.hr.checkout.is_own(REPO), rp.notes)

    def test_a_changed_plugin_is_not_the_reference(self):
        # the recording ran a plugin whose README differs from this checkout's (a Perl fix since)
        pin = json.loads(json.dumps(self.plugin))
        rel = sorted(pin)[0]
        pin[rel] = dict(pin[rel], sha=self.blobs.put(b"the recording's own bytes\n"))
        self.pin(plugin=pin)
        rp = self.replayer()
        self.assertFalse(rp.is_stock, "this checkout's plugin is not the recording's")
        self.assertIs(rp.ref_plugin, False)
        self.assertTrue(any("is not the recording's" in n for n in rp.notes), rp.notes)
        st = rp.stock()
        self.assertTrue(st.is_stock)
        self.assertIsNone(st.fix, "the fixtures are the checkout's")
        with open(os.path.join(st.plugin, *rel.split("/")), "rb") as f:
            self.assertEqual(f.read(), b"the recording's own bytes\n", "the oracle runs the pinned tree")
        self.assertEqual(callrec.tree_differs(pin, rp.ref_plugin, mtimes=False), [])
        # a port replay asks the same pinned oracle
        port = self.replayer("--helper", "cmd=port")
        self.assertFalse(port.is_stock)
        self.assertIs(port.ref_plugin, False)
        # a --plugin copy that is the recording's tree is the reference again
        copy = callrec.tree_write(pin, self.blobs, os.path.join(self.records, "pinned-copy"), mtimes=False)
        again = self.replayer("--plugin", copy)
        self.assertTrue(again.is_stock)

    def changed_fixtures(self):
        fx = json.loads(json.dumps(self.fixtures))
        fx["bin/queue-stub"]["mtime_ns"] -= 86400 * 10 ** 9
        return fx

    def test_the_oracle_shares_the_staged_fixtures(self):
        # a changed plugin and changed fixtures: the pinned oracle reads the recording's fixture
        # tree that the parent staged, not this checkout's tests/fixtures
        pin = json.loads(json.dumps(self.plugin))
        rel = sorted(pin)[0]
        pin[rel] = dict(pin[rel], sha=self.blobs.put(b"the recording's own bytes\n"))
        self.pin(plugin=pin, fixtures=self.changed_fixtures())
        rp = self.replayer()
        self.assertIsNotNone(rp.fix)
        st = rp.stock()
        self.assertIsNot(st, rp)
        self.assertEqual(st.fix, rp.fix)
        rec = {"env": {}, "vars": {"FIX": "$REPO/tests/fixtures", "TMP": None}}
        self.assertEqual(st.values_for(rec, "/nonexistent/replay-x")["FIX"], os.fsencode(rp.fix))

    def test_run_records_pads_the_staged_fixtures(self):
        # run_records gives the Replayer the most common recorded $FIX length (lens FIX), which
        # the staged tree's path takes (a byte total over files that name it moves with it)
        self.pin(fixtures=self.changed_fixtures())
        under = len(os.fsencode(os.path.join(os.path.realpath(REPO), "tmp")))
        want = under + 1 + 8 + 30
        pairs = [("r{}.json".format(i), {"id": "T-FIX#{}/1/1".format(i), "call": ["status"], "env": {"TZ": "UTC"},
                                         "lens": {"FIX": n}})
                 for i, n in enumerate((want, want, want + 5))]
        seen = []
        hr = self.hr

        class Seen(hr.Replayer):
            def replay(self, path, rec, blobs, times=None):
                seen.append(len(os.fsencode(self.fix)) if self.fix else None)
                return "pass", []
        a = hr.parse(["--no-match-length", "--records", self.records])
        with mock.patch.object(hr, "Replayer", Seen), mock.patch.object(hr.callrec, "iter_records", lambda root: iter(pairs)), \
                contextlib.redirect_stdout(io.StringIO()) as out:
            code = hr.run_records(a)
        self.assertEqual(code, 0, out.getvalue())
        self.assertEqual(seen, [want] * 3, out.getvalue())


class ShortTemp(unittest.TestCase):
    """A record of a tmp_base "short" case (run.pl R6: its $TMP under /tmp, whatever TMPDIR was)
    replays under /tmp when the system temp folder cannot reach its recorded $TMP length."""

    def test_short_tmp_goes_under_tmp(self):
        if os.name == "nt" or not os.path.isdir("/tmp") or not os.access("/tmp", os.W_OK):
            self.skipTest("no writable /tmp")
        r = load_replay()
        s = os.path.realpath("/tmp")
        want = len(os.fsencode(os.path.join(s, "replay-" + "x" * 8))) + 8
        long_tmp = tempfile.mkdtemp(prefix="replay-short-test-" + "p" * 40)
        self.addCleanup(shutil.rmtree, long_tmp, True)
        with mock.patch.object(tempfile, "gettempdir", return_value=long_tmp):
            base, path = r.temp_root(want, "T#1/1/1", None, "c48")
        self.addCleanup(shutil.rmtree, base, True)
        self.assertTrue(base.startswith(s + os.sep), base)
        self.assertEqual(len(os.fsencode(path)), want)
        self.assertTrue(path.endswith(os.sep + "c48"), path)
        # a length the system temp folder reaches stays there
        with mock.patch.object(tempfile, "gettempdir", return_value=long_tmp):
            base2, path2 = r.temp_root(len(os.fsencode(os.path.realpath(long_tmp))) + 40, "T#1/1/1", None, "c48")
        self.addCleanup(shutil.rmtree, base2, True)
        self.assertTrue(base2.startswith(os.path.realpath(long_tmp) + os.sep), base2)


class CompareJobs(unittest.TestCase):
    """golden-record --compare --jobs N compares each record on its own in forked workers: the same
    lines as one process, a difference included."""

    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="compare-jobs-test-")
        self.addCleanup(shutil.rmtree, self.d, True)
        from test_callrec import sample
        for side in ("a", "b"):
            blobs = callrec.BlobStore(os.path.join(self.d, side, "blobs"))
            for n in range(1, 7):
                r = sample(blobs, stdout=b"out %d %s\n" % (n, b"B" if side == "b" and n == 4 else b"A"))
                r["id"], r["tag"], r["case"] = "case-%d#%d/1/1" % (n, n), "%d/1/1" % n, "case-%d" % n
                callrec.write_record(os.path.join(self.d, side, "records", callrec.record_dir(str(n), r["case"]),
                                                  "001-1.json"), r, blobs)

    def run_compare(self, jobs):
        gr = load_golden_record()
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = gr.compare(os.path.join(self.d, "a"), os.path.join(self.d, "b"), jobs)
        return code, out.getvalue()

    def test_jobs_give_the_same_lines(self):
        if os.name == "nt":
            self.skipTest("forked workers: unix")
        one, four = self.run_compare(1), self.run_compare(4)
        self.assertEqual(one, four)
        self.assertEqual(one[0], 1)
        self.assertIn("case-4", one[1])
        self.assertIn("DETERMINISM: FAIL (6 records compared, 1 differences", one[1])


if __name__ == "__main__":
    unittest.main()
