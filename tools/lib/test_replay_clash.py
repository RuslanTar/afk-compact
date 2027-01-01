"""Unit tests of tools/helper-replay's replay fixes:

- a gate's one stock-replay failure, HT-LT-05 (CR-F9)#202/8/1 (`$[6].pid: <pid> vs
  '<runner-pid>'`, passed alone): the record's pre-state row holds a pid (the recording's
  helper of an earlier step), and that run's replay process had the same pid, so the runner rule
  read the restored row as <runner-pid> on the actual side only. --jobs 3 was not the cause: any
  run whose pid is a number the record holds meets it. runner_clash finds such a record before
  its call runs and run_records replays it in a fresh process (fresh_replay, child_record); a
  call whose own pid is a pid the record was given runs again (given_pid_clash).
- slow calls on Windows (HT-RE-01#213/4/1 202,804 ms, shown only on a failure, as a wall-clock
  total that held the process start): every replayed record prints a TIME line with its start
  (UTC), its call time and its process start time, on the monotonic clock.
- HT-WA-03#221/1/1 and #221/5/1 under MSYS Perl: a step whose `needs` holds
  ps-lstart is N/A when the MSYS helper's ps cannot read a start time (P-W7: Git for Windows'
  ps has no -o), as run.pl skips it.
- HT-JV-02 and AT-ST-06 under MSYS Perl read pid 1's live stand-in as ended, after passing in
  a run seconds earlier: the stand-in's start ($LSTART1) was the launcher's (GetProcessTimes),
  while the MSYS helper reads its runtime's /proc (btime + field 22 // CLK_TCK), a clock that
  may name the second before. An MSYS stand-in's start is now its /proc one
  (msys_proc_start), the launcher's only as a fallback, and the run prints one NOTE with both,
  of the stand-in in use (not one refused for a clash) and each spare, and the /proc start read
  again at stop (stand_in_note).
Nothing here runs Perl, git or a shell, but one child helper-replay (child_record) whose helper
is a Python stand-in, and Python scripts standing in for the MSYS runtime's cat and getconf.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import contextlib, io, json, os, re, shutil, subprocess, sys, tempfile, time, unittest
from unittest import mock

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import callrec  # noqa: E402
import normalize  # noqa: E402
import replay_os  # noqa: E402
from test_normalize_rules import Mem, act, fentry, rec, rdiff  # noqa: E402
from test_replay_reference import Disk  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402
from test_replay_windows import GOLDEN_ENV, dentry  # noqa: E402

CLASSIC = "$WATCH/$SID.classic.jsonl"
ROWS = "$TMP/tmpdir/rows.jsonl"
RUNNER = {"pid": 40123, "start": 1793520000}


def row(pid, ev="handoff_publish", sid="$SID"):
    return ('{"v":1,"ts":"2026-10-21T14:10:00.000+03:00","ev":"%s","sid":"%s","writer":"helper","pid":%d}\n'
            % (ev, sid, pid)).encode()


class Base(unittest.TestCase):
    def setUp(self):
        self.hr = load_replay()
        self.work = tempfile.mkdtemp(prefix="replay-clash-test-")
        self.addCleanup(shutil.rmtree, self.work, True)
        self.disk = Disk(self.work)
        self.blobs = callrec.BlobStore(self.disk.root)
        self.addCleanup(setattr, self.hr, "WINDOWS", False)

    def record(self, pre_rows=b"", rid="HT-LT-05 (CR-F9)#202/8/1", extra_pre=(), env=None, path=CLASSIC):
        pre = [dentry("$TMP"), dentry("$HOME"), dentry("$TMP/tmpdir")] + list(extra_pre)
        if pre_rows:
            pre.append(fentry(self.disk, path, pre_rows))
        r = rec(self.disk, call=("status", "--sid"), pre=pre, env=dict(GOLDEN_ENV, **(env or {})), tmp_len=0,
                runner=dict(RUNNER))
        r["post"]["changed"] = []
        r.update({"id": rid, "launcher": "$PLUGIN/scripts/x-store", "vars": {"HOME": "$TMP/home"}, "flags": {},
                  "format": "store-call-record/1"})
        return r

    def bare(self, pid):
        rp = object.__new__(self.hr.Replayer)
        rp.runner = {"pid": pid}
        rp._held = {}
        return rp


class TempDirs(Base):
    """A signal between a temp folder's making and its note in _TEMP left the folder behind (recorder_test's
    signal test, one run in three under load): the note comes first."""

    def test_noted_before_it_is_made(self):
        seen, real = [], os.mkdir

        def mkdir(path, *a):
            seen.append(path in self.hr._TEMP)
            return real(path, *a)
        with mock.patch.object(os, "mkdir", mkdir):
            d = self.hr.temp_dir("replay-stage-", self.work)
        self.assertEqual(seen, [True])
        self.assertRegex(d, re.escape(os.path.join(os.path.realpath(self.work), "replay-stage-")) + "[0-9a-f]{8}$")
        self.hr.remove_tree(d)
        self.assertFalse(os.path.exists(d) or d in self.hr._TEMP)

    def test_a_taken_name_is_not_noted(self):
        os.mkdir(os.path.join(self.work, "replay-61616161"))
        names = iter([b"aaaa", b"bbbb"])
        with mock.patch.object(self.hr.os, "urandom", lambda n: next(names)):
            d = self.hr.temp_dir("replay-", self.work)
        self.assertEqual(os.path.basename(d), "replay-62626262")
        self.assertEqual({os.path.basename(x) for x in self.hr._TEMP if x.startswith(os.path.realpath(self.work))}, {"replay-62626262"})
        self.hr.remove_tree(d)

    def test_every_temp_folder_is_made_there(self):
        with open(os.path.join(HERE, "..", "helper-replay"), encoding="utf-8") as f:
            code = [ln for ln in f if "mkdtemp(" in ln]
        self.assertEqual(code, [])


class RunnerClash(Base):
    def test_the_gate_failure_is_a_runner_pid_clash(self):
        # the comparison itself: the restored pre-state row keeps pid 51760 on both sides; on
        # the actual side 51760 is also the replay's runner, so the runner rule (an exact value,
        # before the pid rule) makes it <runner-pid>. With any other runner pid it passes
        sa, sb = Mem(), Mem()
        old = row(51760)
        a = rec(sa, pre=[fentry(sa, CLASSIC, old, ino=100001)], post=[fentry(sa, CLASSIC, old + row(51777), ino=100001)],
                runner=dict(RUNNER))

        def actual(runner_pid):
            e = fentry(sb, CLASSIC, old + row(70001), ino=700001)
            restored = [{"path": CLASSIC, "kind": "file", "dev": 1, "ino": 700001, "raw256": callrec.sha256(old)}]
            return act(sb, post=[e], restored=restored, runner={"pid": runner_pid, "start": RUNNER["start"] + 9 * 86400})
        d = rdiff(a, sa, actual(51760), sb)
        self.assertTrue(any("$[0].pid: 51760 vs '<runner-pid>'" in x for x in d), d)
        self.assertEqual([x for x in rdiff(a, sa, actual(51761), sb) if "pid" in x], [])

    def test_runner_clash_finds_the_number(self):
        r = self.record(row(51760))
        why = self.bare(51760).runner_clash(r, self.blobs)
        self.assertRegex(why or "", r"runner pid 51760 is a number the record holds \(pre \$WATCH/\$SID\.classic\.jsonl\), "
                                    r"not its runner's \(40123\)")
        # the recorded runner's own pid (the restore swaps nothing), another pid, a prefix of it
        for pid in (40123, 51761, 5176, 517600):
            self.assertIsNone(self.bare(pid).runner_clash(r, self.blobs), pid)
        # where a pid stands in what the call is given: an env value or argv word that is the
        # number, the STORE_TEST_CLAUDE_PID seam's <pid>:<start>, wait's pid:N@start
        for k, v in (("X", "51760"), ("STORE_TEST_CLAUDE_PID", "51760:Mon Nov 2 06:26:40 2026")):
            r2 = self.record()
            r2["env"][k] = v
            self.assertIn("env " + k, self.bare(51760).runner_clash(r2, self.blobs) or "", v)
        r2 = self.record()
        r2["call"] = ["wait", "--until", "pid-exit:51760@1793590000"]
        self.assertIn("its argv", self.bare(51760).runner_clash(r2, self.blobs) or "")
        # a number in a given text's free text names no process
        r2 = self.record()
        r2["env"]["X"] = "a 51760 b"
        self.assertIsNone(self.bare(51760).runner_clash(r2, self.blobs))
        # anywhere the runner rule reads it in what the replay compares: the stdout
        r3 = self.record()
        r3["stdout"] = {"sha": self.disk.put(b"pid 51760 done\n")}
        self.assertIn("its stdout", self.bare(51760).runner_clash(r3, self.blobs))

    def test_a_small_pid_clashes_only_where_a_pid_stands(self):
        # under 1000 (a container, an MSYS stand-in) the runner rule reads a pid only after
        # pid:, pid-exit:, pid= and as a JSON pid member, as here
        self.assertIsNotNone(self.bare(285).runner_clash(self.record(row(285)), self.blobs))
        r = self.record()
        r["env"]["X"] = "trace 285 b285"
        self.assertIsNone(self.bare(285).runner_clash(r, self.blobs))
        r["env"]["X"] = "wait: ended pid:285@1"
        self.assertIsNotNone(self.bare(285).runner_clash(r, self.blobs))

    def test_replay_says_clash_before_any_call(self):
        rp = self.bare(51760)
        self.hr.WINDOWS = False
        with mock.patch.object(self.hr, "run_call", side_effect=AssertionError("no call may run")):
            state, diffs = rp.replay("rec.json", self.record(row(51760)), self.blobs)
        self.assertEqual(state, "clash")
        self.assertIn("this replay's runner pid 51760 is a number the record holds", diffs[0])


FIXTURE = "$TMP/tmpdir/claude-tasks/tasks/x.output"
LINES = b"".join(b"line %d of fixture task output CANARY-TEXT-task-output\n" % n for n in range(1, 5001))


class FreeText(Base):
    """AT-ST-13 (BD-4 agent output always withheld, sweep)#105/2/1: its pre-state x.output holds
    `line N of fixture task output` for every N from 1 to 5000, which the call never copies
    out. With the whole-word rule on its inputs every runner pid of 5000 or less clashed, so
    on a host whose pids had wrapped into that range the replay and its three fresh processes
    clashed. Only where a pid stands, or where the runner rule reads one in a compared text, is
    a clash."""

    def fixture(self, more=()):
        return self.record(extra_pre=[fentry(self.disk, FIXTURE, LINES)] + list(more))

    def test_a_fixtures_free_numbers_are_no_clash(self):
        r = self.fixture()
        for pid in (2, 7, 285, 999, 1000, 2468, 2731, 3579, 4192, 4999, 5000):
            self.assertIsNone(self.bare(pid).runner_clash(r, self.blobs), pid)
            self.assertIsNone(self.bare(424242).given_pid_clash(r, self.blobs, pid), pid)

    def test_the_replay_runs_it_in_this_process(self):
        # a forced low runner pid: replay() goes on to the call instead of answering clash
        rp = self.bare(2468)
        self.hr.WINDOWS = False
        ran = []
        with mock.patch.object(rp, "_replay_once", lambda *a: (ran.append(1), ("pass", []))[1], create=True):
            rp.pid1, rp.msys = None, False
            state, diffs = rp.replay("rec.json", self.fixture(), self.blobs)
        self.assertEqual((state, diffs, ran), ("pass", [], [1]))

    def test_the_clash_the_rule_exists_for_is_still_caught(self):
        # beside the fixture: a pre-state row whose pid is the runner's (HT-LT-05's case), a
        # by-pid name, a pid file, a `claude_pid: N` line; and the number in a compared text
        for pid in (2468, 285):
            cases = [
                [fentry(self.disk, CLASSIC, row(pid))],
                [fentry(self.disk, "$ROOT/.sessions/by-pid/%d-1793590000.live-1a2b3c4d.json" % pid, b"{}")],
                [fentry(self.disk, "$TMP/tmpdir/job.pid", b"%d\n" % pid)],
                [fentry(self.disk, "$TMP/tmpdir/fm.md", b"---\nclaude_pid: %d\n---\n" % pid)],
            ]
            for more in cases:
                why = self.bare(pid).runner_clash(self.fixture(more), self.blobs)
                self.assertRegex(why or "", r"runner pid %d is a number the record holds \(pre " % pid, more[0]["path"])
                self.assertIsNotNone(self.bare(424242).given_pid_clash(self.fixture(more), self.blobs, pid))
        r = self.fixture()
        r["stdout"] = {"sha": self.disk.put(b"line 2468 of fixture task output\n")}
        self.assertIn("its stdout", self.bare(2468).runner_clash(r, self.blobs) or "")
        r = self.fixture()
        r["post"]["changed"] = [fentry(self.disk, "$WATCH/out.txt", LINES)]
        self.assertIn("post $WATCH/out.txt", self.bare(4192).runner_clash(r, self.blobs) or "")
        # under 1000 a compared text clashes only where the runner rule reads a pid
        self.assertIsNone(self.bare(285).runner_clash(r, self.blobs))

    def test_a_given_text_the_replay_compares_clashes_on_any_whole_word(self):
        # argv and cwd (diff_records' _norm_args: the paths rules, the runner rule's whole word
        # among them), stdin (compare_bytes) and a pre-state path or link target (the post
        # manifest holds the pre-state) are given and compared: beside the 1..5000 fixture, a
        # free number there that is the runner's pid reads <runner-pid> on the actual side only
        def with_(**kw):
            r = self.fixture(kw.pop("more", ()))
            r.update(kw)
            return r
        log = "$TMP/tmpdir/log-2468.txt"
        link = dict(fentry(self.disk, "$TMP/tmpdir/cur", b""), kind="link", target="$TMP/tmpdir/run-2468")
        cases = [("its argv", with_(call=["status", "--max=2468"])),
                 ("its argv", with_(call=["note", "line 2468 of x"])),
                 ("its cwd", with_(cwd="$TMP/w-2468")),
                 ("its stdin", with_(stdin={"sha": self.disk.put(b"line 2468 of fixture task output\n")})),
                 ("pre path " + log, with_(more=[fentry(self.disk, log, b"x\n")])),
                 ("pre link $TMP/tmpdir/cur", with_(more=[link]))]
        for where, r in cases:
            self.assertIn(where, self.bare(2468).runner_clash(r, self.blobs) or "", r.get("call"))
            self.assertIsNone(self.bare(2469).runner_clash(r, self.blobs), where)
            # the call's own pid: only the pid rule's given pins read it, and none stands there
            self.assertIsNone(self.bare(424242).given_pid_clash(r, self.blobs, 2468), where)
        # an env value is compared literally and an unchanged pre-state file is skipped by its
        # sha: a free number there stays no clash, under 1000 too
        self.assertIsNone(self.bare(2468).runner_clash(with_(env=dict(GOLDEN_ENV, X="a 2468 b")), self.blobs))
        self.assertIsNone(self.bare(285).runner_clash(with_(call=["status", "--max=285"]), self.blobs))

    def test_the_diff_agrees_with_the_split(self):
        # what the replay really compares: the argv, stdin and a pre-state path holding the
        # runner pid as a free word differ under the runner rule; the same in an env value or
        # an unchanged pre-state file's bytes does not
        sa, sb = Mem(), Mem()
        runner = {"pid": 2468, "start": RUNNER["start"] + 86400}

        def pair(call=("status",), env=None, pre=None, stdin=b""):
            a = rec(sa, call=call, env=env, pre=pre(sa) if pre else [], stdin=stdin, runner=dict(RUNNER))
            b = act(sb, call=call, env=env, post=pre(sb) if pre else [], stdin=stdin, runner=runner)
            return rdiff(a, sa, b, sb)
        self.assertNotEqual(pair(call=("status", "--max=2468")), [])
        self.assertNotEqual(pair(stdin=b"line 2468 of x\n"), [])
        self.assertNotEqual(pair(pre=lambda s: [fentry(s, "$TMP/tmpdir/log-2468.txt", b"x\n")]), [])
        self.assertEqual(pair(env={"X": "a 2468 b"}), [])
        self.assertEqual(pair(pre=lambda s: [fentry(s, FIXTURE, LINES)]), [])

    def test_an_offset_file_is_compared_even_unchanged(self):
        # a pre-state file the len-shift rule's `texts` name is compared though its sha is the
        # same (normalize.diff_records), so its free numbers are read as the runner rule does
        p = "$WATCH/s1/reconcile.json"
        r = self.fixture([fentry(self.disk, p, b'{"classic":{"off":2468}}')])
        self.assertIsNone(self.bare(2468).runner_clash(r, self.blobs))
        rp = self.bare(2468)
        rp.rules = [{"kind": "len-shift", "texts": [{"file": "$WATCH/*/reconcile.json", "at": "classic.off"}]}]
        self.assertIn("pre " + p, rp.runner_clash(r, self.blobs) or "")
        self.assertIsNone(rp.runner_clash(self.fixture(), self.blobs))
        # the repo's own rules name it
        rp.rules = normalize.load(os.path.join(HERE, "..", "..", "tests", "golden", "NORMALIZE.json"))
        self.assertIn("pre " + p, rp.runner_clash(r, self.blobs) or "")

    def test_a_leftover_line_is_a_given_pid(self):
        # inventory.pm reads `Leftover: <pid> · <port>` from a handoff's body and probes it
        body = "# h\n## In flight\nLeftover: 285 · 8080\n".encode()
        r = self.fixture([fentry(self.disk, "$ROOT/handoffs/h.md", body)])
        self.assertIn("pre $ROOT/handoffs/h.md", self.bare(285).runner_clash(r, self.blobs) or "")
        self.assertIsNotNone(self.bare(424242).given_pid_clash(r, self.blobs, 285))
        self.assertIsNone(self.bare(286).runner_clash(r, self.blobs))
        self.assertIsNone(self.bare(8080).runner_clash(r, self.blobs))

    def test_given_texts_forms(self):
        rx = self.hr.pid_given_rx(2468)
        for t in (b'{"pid":2468}', b'{"cc_pid": "2468"}', b"a\n  claude_pid: 2468\n", b"ended pid:2468@1",
                  b"pid-exit:2468", b"x pid=2468", b"$ROOT/.sessions/by-pid/2468-1793590000.live-x.json",
                  b"2468", b" 2468\n", b"2468:Mon Nov 2 06:26:40 2026"):
            self.assertIsNotNone(rx.search(t), t)
        for t in (b"line 2468 of", b'{"pid":24680}', b'{"pid":2468.5}', b"{ pid: 2468 }", b"ppid:2468x",
                  b"by-pid/24680-1", b"12468", b"2468 bytes", b"x 2468:1", b"apid=2468", b'{"pids":2468}'):
            self.assertIsNone(rx.search(t), t)


class Stand(Base):
    """A real Replayer (a cmd= helper on this OS) with run_call replaced: the call's pid comes
    from self.pids, its times from run_call's own _CALL_INFO."""

    def setUp(self):
        super().setUp()
        self.calls, self.pids = [], []
        hr = self.hr

        def call(argv, stdin, env, cwd):
            self.calls.append(list(argv))
            hr._CALL_INFO.info = {"pid": self.pids.pop(0) if self.pids else 55555, "spawn_ms": 1, "call_ms": 2}
            return 0, b"", b""
        real = hr.run_call
        hr.run_call = call
        self.addCleanup(setattr, hr, "run_call", real)

    def replayer(self):
        rp = self.hr.Replayer(self.hr.parse(["--no-match-length", "--helper", "cmd=/nonexistent/store"]))
        self.addCleanup(rp.close)
        return rp

    def test_a_call_whose_pid_was_given_runs_again(self):
        r = self.record(row(424242, sid="s1"), path=ROWS)
        self.pids = [424242, 55555]
        times = {}
        state, diffs = self.replayer().replay("rec.json", r, self.blobs, times)
        self.assertEqual(len(self.calls), 2, (state, diffs))
        self.assertEqual(times["reruns"], ["the call's pid 424242 is a pid the record was given (pre {})".format(ROWS)])
        self.assertEqual((times["call_ms"], times["spawn_ms"]), (2, 1))

    def test_reruns_are_bounded(self):
        self.pids = [424242] * 5
        times = {}
        self.replayer().replay("rec.json", self.record(row(424242, sid="s1"), path=ROWS), self.blobs, times)
        self.assertEqual(len(self.calls), self.hr.CLASH_TRIES)
        self.assertEqual(len(times["reruns"]), self.hr.CLASH_TRIES - 1)

    def records_dir(self, *recs):
        d = os.path.join(self.work, "set")
        os.makedirs(os.path.join(d, "records", "001-c"))
        shutil.copytree(self.disk.root, os.path.join(d, "blobs"))
        for i, r in enumerate(recs, 1):
            with open(os.path.join(d, "records", "001-c", "{:03d}-1.json".format(i)), "w") as f:
                json.dump(r, f)
        return d

    def test_every_replayed_record_prints_its_times(self):
        ok = self.record(rid="T-X#1/1/1")
        bad = self.record(rid="T-X#1/2/1")
        bad["exit"] = 3
        d = self.records_dir(ok, bad)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            rc = self.hr.run_records(self.hr.parse(["--records", d, "--no-match-length", "--helper", "cmd=/nonexistent/store"]))
        text = out.getvalue()
        self.assertEqual(rc, 1, text)
        # then the replay tool's own phases for the record, in their order
        stamp = (r"started \d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z; call 2 ms; spawn 1 ms"
                 r"; restore \d+ ms; walk \d+ ms; encode \d+ ms; define \d+ ms; prime \d+ ms; compare \d+ ms"
                 r"; clean \d+ ms; record \d+ ms")
        self.assertRegex(text, r"(?m)^TIME T-X#1/1/1: " + stamp + "; pass$")
        self.assertRegex(text, r"(?m)^TIME T-X#1/2/1: " + stamp + "; fail\nFAIL T-X#1/2/1: exit 3 vs 0$")


class FreshProcess(Base):
    def fake_child(self, *results):
        seen = []
        results = list(results)

        class Child:
            def __init__(self, argv, **kw):
                seen.append(argv)
                self.returncode = 0
                self.args = argv

            def communicate(self):
                return ("# kept /x\nnoise\n" + self.hr_line(results.pop(0)) + "\n").encode(), b""

            @staticmethod
            def hr_line(res):
                return "CHILD-RESULT " + json.dumps(res)
        return Child, seen

    def args(self):
        a = self.hr.parse(["--records", "/r", "--helper", "cmd=/x/store.exe", "--reference", "none", "--pid1-stand-in"])
        return a

    def test_the_child_gets_the_runs_options_and_its_result_counts(self):
        rp = object.__new__(self.hr.Replayer)
        rp.plugin_len, rp.fix_len, rp.used, rp.every = 97, 69, {"pid": 1}, {}
        Child, seen = self.fake_child({"state": "pass", "diffs": [], "times": {"start": 1.5, "call_ms": 3},
                                       "used": {"pid": 2, "runner": 1}, "every": ["d"]})
        out = io.StringIO()
        with mock.patch.object(self.hr.subprocess, "Popen", Child), contextlib.redirect_stdout(out):
            state, diffs, times = self.hr.fresh_replay(self.args(), rp, "/r/records/x/008-1.json", "WHY", {"id": "T#8/1"})
        self.assertEqual((state, diffs), ("pass", []))
        self.assertEqual(times["fresh"], "replayed in a fresh process: WHY")
        self.assertEqual(rp.used, {"pid": 3, "runner": 1})
        self.assertEqual(rp.every, {"T#8/1": ["d"]})
        argv = seen[0]
        self.assertEqual(argv[argv.index("--child-record") + 1], "/r/records/x/008-1.json")
        self.assertEqual(argv[argv.index("--child-lens") + 1], "97,69")
        self.assertEqual(argv[argv.index("--helper") + 1], "cmd=/x/store.exe")
        self.assertEqual(argv[argv.index("--reference") + 1], "none")
        self.assertIn("--pid1-stand-in", argv)
        self.assertNotIn("--only", argv)
        self.assertEqual(out.getvalue(), "# kept /x\n")

    def test_a_child_that_clashes_too_is_tried_again(self):
        rp = object.__new__(self.hr.Replayer)
        rp.plugin_len, rp.fix_len, rp.used = None, None, {}
        clash = {"state": "clash", "diffs": ["C"], "times": {}, "used": {}}
        Child, seen = self.fake_child(clash, clash, clash)
        with mock.patch.object(self.hr.subprocess, "Popen", Child), contextlib.redirect_stdout(io.StringIO()):
            state, diffs, _ = self.hr.fresh_replay(self.args(), rp, "/p", "WHY", {"id": "T#8/1"})
        self.assertEqual(len(seen), self.hr.CLASH_TRIES)
        self.assertEqual(state, "fail")
        self.assertEqual(diffs, ["the runner pid clashed in this process and in 3 fresh ones: WHY; C; C; C"])

    def test_child_record_runs_one_record(self):
        # a real child process: the record replayed against a Python stand-in helper
        d = os.path.join(self.work, "set")
        os.makedirs(os.path.join(d, "records", "001-c"))
        shutil.copytree(self.disk.root, os.path.join(d, "blobs"))
        path = os.path.join(d, "records", "001-c", "001-1.json")
        r = self.record(rid="T-C#1/1/1")
        with open(path, "w") as f:
            json.dump(r, f)
        stub = os.path.join(self.work, "stub.py")
        with open(stub, "w") as f:
            f.write("import sys\nsys.exit(0)\n")
        me = os.path.join(HERE, "..", "helper-replay")
        # -B: the stand-in writes no bytecode; macOS's /usr/bin/python3 (the tools' shebang) would
        # otherwise cache its stdlib under the replay's $HOME/Library/Caches/com.apple.python,
        # which the post-state compare reads as files the call made
        p = subprocess.run([sys.executable, me, "--records", d, "--child-record", path, "--child-lens", ",",
                            "--no-match-length", "--helper", "cmd={} -B {}".format(sys.executable, stub)],
                           capture_output=True, timeout=120)
        lines = [ln for ln in p.stdout.decode().splitlines() if ln.startswith("CHILD-RESULT ")]
        self.assertEqual(len(lines), 1, p.stdout.decode() + p.stderr.decode())
        res = json.loads(lines[0][len("CHILD-RESULT "):])
        self.assertEqual(res["state"], "pass", res)
        self.assertIsInstance(res["times"]["call_ms"], int)
        self.assertEqual(p.returncode, 0)


class PsLstart(Base):
    def test_a_steps_own_needs(self):
        # HT-WA-03's steps 1 and 5 ("reused", "guard pid reused") need ps-lstart; step 2 does not
        hr = self.hr
        no, yes = (lambda: False), (lambda: True)
        self.assertEqual(hr.unmet_needs({"case": "HT-WA-03", "tag": "221/1/1"}, no), ["ps-lstart"])
        self.assertEqual(hr.unmet_needs({"case": "HT-WA-03", "tag": "221/5/1"}, no), ["ps-lstart"])
        self.assertEqual(hr.unmet_needs({"case": "HT-WA-03", "tag": "221/2/1"}, no), [])
        self.assertEqual(hr.unmet_needs({"case": "HT-WA-03", "tag": "221/1/1"}, yes), [])
        self.assertEqual(hr.unmet_needs({"case": "HT-WA-03", "tag": "221/1/1"}), [])
        self.assertEqual(hr.step_needs({"case": "HT-WA-03", "tag": "221/99/1"}), [])

    def test_probed_only_for_an_msys_helper_on_windows(self):
        rp = self.bare(1534)
        rp._ps_lstart, rp.msys_dir = None, "/git/usr/bin"
        asked = []

        def probe(d, pid):
            asked.append((d, pid))
            return False
        with mock.patch.object(self.hr.replay_os, "msys_ps_lstart", probe):
            self.hr.WINDOWS, rp.msys = False, True
            self.assertTrue(rp.ps_lstart())
            self.hr.WINDOWS, rp.msys = True, False
            self.assertTrue(rp.ps_lstart())
            rp.msys = True
            self.assertFalse(rp.ps_lstart())
            self.assertFalse(rp.ps_lstart())
        self.assertEqual(asked, [("/git/usr/bin", 1534)])

    def test_the_record_is_na_under_such_a_helper(self):
        rp = self.bare(1534)
        rp._ps_lstart, rp.msys = False, True
        self.hr.WINDOWS = True
        r = self.record(rid="HT-WA-03#221/1/1")
        r.update(case="HT-WA-03", tag="221/1/1")
        state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "n/a:ps-lstart")
        self.assertIn("its case needs ps-lstart", diffs[0])

    def test_the_runtimes_ps(self):
        d = os.path.join(self.work, "usr", "bin")
        os.makedirs(d)
        ps = os.path.join(d, "ps.exe" if os.name == "nt" else "ps")

        def stub(body):
            with open(ps, "w") as f:
                f.write("#!{}\nimport sys\n{}\n".format(sys.executable, body))
            os.chmod(ps, 0o755)
        stub("print('Sun Nov  1 11:42:32 2026')")
        self.assertTrue(replay_os.msys_ps_lstart(d, 1534))
        # Git for Windows' ps (P-W7): exit 1, "unknown option -- o"
        stub("sys.stderr.write('ps: unknown option -- o\\n'); sys.exit(1)")
        self.assertFalse(replay_os.msys_ps_lstart(d, 1534))
        stub("print('  PID TTY')")
        self.assertFalse(replay_os.msys_ps_lstart(d, 1534))
        self.assertFalse(replay_os.msys_ps_lstart(os.path.join(self.work, "none"), 1534))
        self.assertFalse(replay_os.msys_ps_lstart(None, 1534))


# made-up numbers of an MSYS runtime's shape: btime and the stand-in's field 22 give :00
# (12300.999 s after boot, CLK_TCK 1000), while the launcher's GetProcessTimes names :01
BTIME, TICKS, PROC_AT, LAUNCHER_AT = 1794000000, 12300999, 1794012300, 1794012301
# a child that prints its own pid and waits for its stdin, as the MSYS bash stand-in does
PRINTS_PID = [sys.executable, "-c", "import os, sys; print(os.getpid(), flush=True); sys.stdin.read()"]


def stat_line(pid, comm="bash", ticks=TICKS):
    # proc(5): pid (comm) state ppid, fields 5-21, 22 starttime, 23 vsize
    return "{} ({}) S 1 {} {}\n".format(pid, comm, " ".join(str(i) for i in range(5, 22)), ticks)


class MsysStart(unittest.TestCase):
    """An MSYS stand-in's start is the one the MSYS helper reads: its runtime's /proc."""

    def fake_runtime(self, stat=None, proc_stat=None, hz="1000\n", fail=None, ticks=None):
        """A stand-in for _msys_out: answers cat and getconf as the runtime would; fail names
        the call (its args joined) that fails; ticks(k, n): field 22 for the k-th pid asked
        about (0: the first), on its n-th read (0: the first). Records the calls."""
        calls, seen = [], {}

        def out(d, exe, args, timeout):
            calls.append((d, exe, args))
            what = " ".join([exe] + args)
            if fail and fail in what:
                return None, "{} exited 1".format(what)
            if exe == "getconf":
                return hz, None
            if args == ["/proc/stat"]:
                return (proc_stat if proc_stat is not None else
                        "cpu  1 2 3 4\nbtime {}\nprocesses 9\n".format(BTIME)), None
            pid = int(args[0].split("/")[2])
            k, n = seen.setdefault(pid, [len(seen), 0])
            seen[pid][1] += 1
            return (stat if stat is not None else
                    stat_line(pid, ticks=ticks(k, n) if ticks else TICKS)), None
        return out, calls

    def begin(self, out, reads=True, launcher=LAUNCHER_AT, msys_dir="/git/usr/bin"):
        with mock.patch.object(replay_os, "_msys_out", out), \
                mock.patch.object(replay_os, "msys_bin", lambda prog: msys_dir), \
                mock.patch.object(replay_os, "process_start", lambda pid: launcher):
            s = replay_os.PidStandIn(PRINTS_PID if reads else [sys.executable, "-c", "import sys; sys.stdin.read()"],
                                     reads)
            self.assertIsNone(s.begin())
            s.stop()
        return s

    def test_the_start_is_the_helpers_proc_clock(self):
        out, calls = self.fake_runtime()
        s = self.begin(out)
        self.assertEqual((s.start, s.start_from), (PROC_AT, "proc"))
        self.assertEqual(s.text("UTC"), "Sat Nov 7 00:45:00 2026", "the helper's second, not the launcher's :01")
        self.assertEqual(replay_os.lstart_text(s.launcher_start, "UTC"), "Sat Nov 7 00:45:01 2026")
        # read at begin, and once more at stop, while it still runs
        self.assertEqual(calls, [("/git/usr/bin", "cat", ["/proc/{}/stat".format(s.pid)]),
                                 ("/git/usr/bin", "cat", ["/proc/stat"]),
                                 ("/git/usr/bin", "getconf", ["CLK_TCK"])] * 2)
        d = s.diag()
        self.assertEqual(d, "MSYS pid {}, /proc start 2026-11-07T00:45:00Z, launcher start 2026-11-07T00:45:01Z, "
                            "+1 s, uses /proc, /proc at stop unchanged".format(s.pid))

    def test_the_start_read_again_at_stop(self):
        # a /proc start that moved between begin and stop (a btime that is not stable) shows
        # beside the one $LSTART1 carries; a read that fails at stop says why
        out, _ = self.fake_runtime(ticks=lambda k, n: TICKS + 2000 * n)
        s = self.begin(out)
        self.assertEqual((s.start, s.proc_again), (PROC_AT, PROC_AT + 2))
        self.assertIn("uses /proc, /proc at stop moved to 2026-11-07T00:45:02Z (+2 s)", s.diag())
        out, _ = self.fake_runtime(ticks=lambda k, n: None if n else TICKS)
        s = self.begin(out)
        self.assertEqual(s.start, PROC_AT)
        self.assertRegex(s.diag(), r"uses /proc, /proc at stop not read: /proc/\d+/stat has no field 22")
        # /proc not read at begin but at stop: the start it would have had
        out, _ = self.fake_runtime(fail="getconf")
        with mock.patch.object(replay_os, "_msys_out", out), \
                mock.patch.object(replay_os, "msys_bin", lambda prog: "/git/usr/bin"), \
                mock.patch.object(replay_os, "process_start", lambda pid: LAUNCHER_AT):
            s = replay_os.PidStandIn(PRINTS_PID, True)
            self.assertIsNone(s.begin())
            good, _ = self.fake_runtime()
            with mock.patch.object(replay_os, "_msys_out", good):
                s.stop()
        self.assertEqual(s.start_from, "launcher")
        self.assertTrue(s.diag().endswith("getconf CLK_TCK exited 1), /proc at stop 2026-11-07T00:45:00Z"), s.diag())
        # one that ended before the run stopped it, one stopped without a re-read, and a native one
        out, calls = self.fake_runtime()
        with mock.patch.object(replay_os, "_msys_out", out), \
                mock.patch.object(replay_os, "msys_bin", lambda prog: "/git/usr/bin"), \
                mock.patch.object(replay_os, "process_start", lambda pid: LAUNCHER_AT):
            s = replay_os.PidStandIn(PRINTS_PID, True)
            self.assertIsNone(s.begin())
            s.proc.kill()
            s.proc.wait()
            s.stop()
            self.assertTrue(s.diag().endswith("uses /proc, /proc at stop not read: it had ended before the run "
                                              "stopped it"), s.diag())
            s = replay_os.PidStandIn(PRINTS_PID, True)
            self.assertIsNone(s.begin())
            n = len(calls)
            s.stop(reread=False)
            self.assertEqual(len(calls), n)
            self.assertTrue(s.diag().endswith("uses /proc"), s.diag())
        self.assertEqual(len(calls), n)

    def test_a_comm_with_spaces_and_parentheses(self):
        out, _ = self.fake_runtime(stat=stat_line(4242, comm="my (odd) bash"))
        self.assertEqual(self.begin(out).start, PROC_AT)

    def test_fallback_to_the_launchers_start(self):
        cases = (
            ({"fail": "cat /proc/"}, "/stat exited 1"),
            ({"fail": "cat /proc/stat"}, "cat /proc/stat exited 1"),
            ({"fail": "getconf"}, "getconf CLK_TCK exited 1"),
            ({"stat": "garbage\n"}, "has no field 22"),
            ({"proc_stat": "cpu 1 2\n"}, "/proc/stat has no btime line"),
            ({"hz": "0\n"}, "getconf CLK_TCK gave '0'"),
            ({"hz": "\n"}, "getconf CLK_TCK gave ''"),
        )
        for kw, why in cases:
            out, _ = self.fake_runtime(**kw)
            s = self.begin(out)
            self.assertEqual((s.start, s.start_from, s.proc_start), (LAUNCHER_AT, "launcher", None), kw)
            self.assertIn(why, s.proc_why, kw)
            d = s.diag()
            self.assertIn("/proc start none", d, kw)
            self.assertIn("uses the launcher's (/proc not read: ", d, kw)
            self.assertIn(why, d, kw)

    def test_fallback_to_the_clock(self):
        # no runtime folder beside the stand-in's program, and no launcher start (off Windows)
        out, calls = self.fake_runtime()
        t0 = int(time.time())
        s = self.begin(out, launcher=None, msys_dir=None)
        self.assertEqual(calls, [])
        self.assertEqual(s.start_from, "clock")
        self.assertLessEqual(abs(s.start - t0), 2)
        self.assertEqual(s.proc_why, "no MSYS runtime folder")
        self.assertIn("uses the second it began (/proc not read: no MSYS runtime folder)", s.diag())

    def test_a_native_stand_in_reads_no_proc(self):
        # a Python child (a native helper's stand-in): its pid is the Windows one, its start
        # GetProcessTimes', as a native helper reads it
        out, calls = self.fake_runtime()
        s = self.begin(out, reads=False)
        self.assertEqual(calls, [])
        self.assertEqual((s.start, s.start_from), (LAUNCHER_AT, "launcher"))
        self.assertEqual(s.diag(), "pid {}, launcher start 2026-11-07T00:45:01Z, uses the launcher's".format(s.pid))

    def test_the_runtimes_own_programs(self):
        # msys_proc_start runs cat and getconf from the runtime's folder
        d = os.path.join(tempfile.mkdtemp(prefix="replay-msys-start-"), "usr", "bin")
        self.addCleanup(shutil.rmtree, os.path.dirname(os.path.dirname(d)), True)
        os.makedirs(d)

        def stub(name, body):
            p = os.path.join(d, name + ".exe" if os.name == "nt" else name)
            with open(p, "w") as f:
                f.write("#!{}\nimport sys\n{}\n".format(sys.executable, body))
            os.chmod(p, 0o755)
        stub("cat", "a = sys.argv[1]\nif a == '/proc/stat':\n    print('cpu 1\\nbtime {}')\n"
                    "elif a == '/proc/4242/stat':\n    sys.stdout.write({!r})\nelse:\n    sys.exit(1)".format(
                        BTIME, stat_line(4242)))
        stub("getconf", "print(1000 if sys.argv[1:] == ['CLK_TCK'] else '')")
        if os.name != "nt":
            self.assertEqual(replay_os.msys_proc_start(d, 4242), (PROC_AT, None))
            self.assertEqual(replay_os.msys_proc_start(d, 4243), (None, "cat /proc/4243/stat exited 1"))
        self.assertEqual(replay_os.msys_proc_start(None, 4242), (None, "no MSYS runtime folder"))
        start, why = replay_os.msys_proc_start(os.path.join(d, "none"), 4242)
        self.assertIsNone(start)
        self.assertIn("cannot start", why)

    def test_one_note_per_run(self):
        # the runner's stand-in and pid 1's start in one second (the clash): pid 1's first one is
        # refused and stopped, the next starts a second later. The NOTE describes the one in use
        # (whose start $LSTART1 carries), not the refused one, and each spare a record used
        out, calls = self.fake_runtime(ticks=lambda k, n: TICKS + 1000 * (k >= 2))
        note = lambda: replay_os.stand_in_note([("the test runner's", runner), ("pid 1's", pid1)])  # noqa: E731
        with mock.patch.object(replay_os, "_msys_out", out), \
                mock.patch.object(replay_os, "msys_bin", lambda prog: "/git/usr/bin"), \
                mock.patch.object(replay_os, "process_start", lambda pid: LAUNCHER_AT), \
                mock.patch.object(replay_os, "stand_in_argv", lambda h, w: (PRINTS_PID, True)):
            runner = replay_os.Pid1("cmd=bash x-store", True)
            pid1 = replay_os.Pid1("cmd=bash x-store", True, clash=lambda s: s.text("UTC") == r.text("UTC"))
            self.addCleanup(runner.close)
            self.addCleanup(pid1.close)
            self.assertIsNone(note(), "no stand-in started yet")
            r, _ = runner.get()
            p, why = pid1.get()
            self.assertIsNone(why)
            pids = []
            for _, exe, args in calls:
                if exe == "cat" and args[0] != "/proc/stat" and int(args[0].split("/")[2]) not in pids:
                    pids.append(int(args[0].split("/")[2]))
            self.assertEqual(len(pids), 3, calls)
            self.assertEqual((pids[0], pids[2]), (r.pid, p.pid))
            refused = pids[1]
            n = note()
            self.assertEqual(n.count("NOTE:"), 1)
            self.assertTrue(n.startswith("NOTE: stand-in start times"), n)
            self.assertIn("the test runner's: MSYS pid {}, /proc start 2026-11-07T00:45:00Z, launcher start "
                          "2026-11-07T00:45:01Z, +1 s, uses /proc | ".format(r.pid), n)
            self.assertIn("pid 1's: MSYS pid {}, /proc start 2026-11-07T00:45:01Z, launcher start 2026-11-07T00:45:01Z, "
                          "+0 s, uses /proc; refused and stopped unused: 1 for a start text that was "
                          "$RUNNER_LSTART's".format(p.pid), n)
            self.assertNotIn("MSYS pid {}".format(refused), n, "the refused one is only counted")
            self.assertNotIn("fell back", n)
            self.assertEqual(calls.count(("/git/usr/bin", "cat", ["/proc/{}/stat".format(refused)])), 1,
                             "a refused one is not read again when stopped (no record read it)")
            # a spare whose first candidate holds a pid the record holds (refused) and whose
            # /proc read fails (it falls back): listed with both starts
            bad, _ = self.fake_runtime(fail="getconf")
            with mock.patch.object(replay_os, "_msys_out", bad):
                first = []
                spare, why = pid1.spare(lambda pid: bool(first) or first.append(pid))
                self.assertIsNone(why)
                spare.stop()
            n = note()
            self.assertIn("pid 1's: MSYS pid {}, ".format(p.pid), n, "the one in use stays the one shown")
            self.assertIn("refused and stopped unused: 1 for a start text that was $RUNNER_LSTART's, 1 for a pid the "
                          "record held; 1 spare for records that hold its pid: [MSYS pid {}, /proc start none, launcher "
                          "start 2026-11-07T00:45:01Z, uses the launcher's (/proc not read: getconf CLK_TCK exited 1), "
                          "/proc at stop not read: getconf CLK_TCK exited 1]; 2 of 4 started fell back from "
                          "/proc".format(spare.pid), n)
            self.assertNotIn("(last: ", n, "the last fallback is the spare shown")
            self.assertNotIn("MSYS pid {}".format(first[0]), n)
            # a second spare that reads /proc, after a refused candidate that fell back (the
            # runtime fails getconf for that first start only): the last fallback is named, as it
            # is not shown
            first.clear()
            fails = [True]

            def once(d, exe, args, timeout):
                if exe == "getconf" and fails:
                    fails.pop()
                    return None, "getconf CLK_TCK exited 1"
                return out(d, exe, args, timeout)
            with mock.patch.object(replay_os, "_msys_out", once):
                spare2, why = pid1.spare(lambda pid: bool(first) or first.append(pid))
                self.assertIsNone(why)
                spare2.stop()
            n = note()
            self.assertIn("2 spares for records that hold its pid: [MSYS pid {}, ".format(spare.pid), n)
            self.assertIn("; [MSYS pid {}, /proc start 2026-11-07T00:45:01Z, launcher start 2026-11-07T00:45:01Z, +0 s, "
                          "uses /proc, /proc at stop unchanged]".format(spare2.pid), n)
            self.assertIn("2 for a pid the record held", n)
            self.assertIn("3 of 6 started fell back from /proc (last: MSYS pid {}, /proc start none".format(first[0]), n)
            # at the run's end each in use is stopped, its /proc read again: unchanged here
            runner.close()
            pid1.close()
        n = note()
        self.assertIn("pid 1's: MSYS pid {}, /proc start 2026-11-07T00:45:01Z, launcher start 2026-11-07T00:45:01Z, "
                      "+0 s, uses /proc, /proc at stop unchanged;".format(p.pid), n)
        self.assertIn("the test runner's: MSYS pid {}, /proc start 2026-11-07T00:45:00Z, launcher start "
                      "2026-11-07T00:45:01Z, +1 s, uses /proc, /proc at stop unchanged | ".format(r.pid), n)
        # no MSYS stand-in (a native helper's Python child, or none at all): no NOTE
        with mock.patch.object(replay_os, "process_start", lambda pid: LAUNCHER_AT):
            native = replay_os.Pid1("cmd=C:/kit/store.exe", True)
            self.addCleanup(native.close)
            self.assertIsNotNone(native.get()[0])
        self.assertIsNone(replay_os.stand_in_note([("pid 1's", native), ("the test runner's", None)]))
        # spares past SPARES_SHOWN are counted, not listed
        many = replay_os.Pid1("cmd=bash x-store", True)
        many.started, many.msys_started, many.standin = 12, True, p
        many.spares = [p] * 10
        self.assertIn("10 spares for records that hold its pid: " + "; ".join(["[" + p.diag() + "]"] * 8) +
                      " and 2 more", replay_os.stand_in_note([("pid 1's", many)]))

if __name__ == "__main__":
    unittest.main()
