"""Unit tests for what the converter derives and the replay recomputes or sets up from a record
(the d7 pair's fixes): a prune plan ($PLAN1, an --apply's and the dry run's before it, in the
helper's own path spelling on Windows), a real-clock lock age, a live pid record's stand-in, the
start-time aliases in a step's own zone and the POSIX fixed-offset zones they are read in. Each
shows the value derived and a planted wrong one refused.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import json, os, shutil, sys, tempfile, time, types, unittest

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import callrec  # noqa: E402
import normalize  # noqa: E402
import replay_os  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402

RULES = normalize.load(os.path.join(HERE, "..", "..", "tests", "golden", "NORMALIZE.json"))


def tmpdir(test):
    d = os.path.realpath(tempfile.mkdtemp(prefix="replay-derived-test-"))
    test.addCleanup(shutil.rmtree, d, True)
    return d


def write(path, data, mtime=None):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(data)
    if mtime is not None:
        os.utime(path, (mtime, mtime))


class PlanVars(unittest.TestCase):
    """callrec.plan_vars: $PLAN1 is prune.pm's plan id over the files as the replay restored them;
    on Windows the hash takes the paths as the helper spells them."""
    MT = 1790000000

    def setUp(self):
        self.d = tmpdir(self)
        write(os.path.join(self.d, "r", "a.md"), b"abc", self.MT + 0.75)
        write(os.path.join(self.d, "r", "b.md"), b"hello", self.MT - 10)
        self.rec = {"vars": {"PLAN1": {"plan_of": ["$TMP/r/a.md", "$TMP/r/b.md"]}}}
        self.values = {"TMP": self.d.encode()}

    def want(self, root):
        return callrec.plan_id([(root + b"/r/a.md", 3, self.MT), (root + b"/r/b.md", 5, self.MT - 10)]).encode()

    def test_the_restored_files_plan(self):
        self.assertEqual(callrec.plan_vars(self.rec, self.values), {"PLAN1": self.want(self.d.encode())})

    def test_a_planted_change_moves_the_plan(self):
        got = callrec.plan_vars(self.rec, self.values)["PLAN1"]
        os.utime(os.path.join(self.d, "r", "a.md"), (self.MT + 1, self.MT + 1))
        self.assertNotEqual(callrec.plan_vars(self.rec, self.values)["PLAN1"], got)

    def test_a_missing_file_gives_no_plan(self):
        os.unlink(os.path.join(self.d, "r", "b.md"))
        self.assertEqual(callrec.plan_vars(self.rec, self.values), {})

    def test_the_helpers_own_spelling(self):
        # an MSYS Perl helper builds its roots in /c/... form (prune.pm hashes those paths), a
        # native helper in W-PATH-1 form; the files are still read where the replay wrote them
        for spelled in (b"/c/Users/u/AppData/Local/Temp/rp-1", b"C:/Users/u/AppData/Local/Temp/rp-1"):
            got = callrec.plan_vars(self.rec, self.values, {"TMP": spelled})
            self.assertEqual(got, {"PLAN1": self.want(spelled)}, spelled)
            self.assertNotEqual(got, callrec.plan_vars(self.rec, self.values), spelled)

    def test_helper_spelling(self):
        written, state = {"ROOT": b"C:/T/r/h"}, {"ROOT": b"/c/T/r/h"}
        self.assertIs(replay_os.helper_spelling(written, state), state)
        self.assertIs(replay_os.helper_spelling(written, None), written)


class MsysSpell:
    """msys_paths stand-in: C:/x -> /c/x (what MsysPaths.spell gives without cygpath prefixes)."""
    def spell(self, paths, count=False):
        return {p: b"/" + p[0:1].lower() + p[2:] for p in paths if replay_os.DRIVE_PATH.match(p)}


class PlanSpelling(unittest.TestCase):
    """replay_os.plan_spelling through the replay's own path: msys_state_values, then the plan's
    spelling, then plan_vars. An MSYS Perl helper builds both its state roots ($ROOT, $DISP) and
    its cache state folder (`$HOME/.local/state/<plugin>/cache`, cachestate.pm base) from its
    HOME in /c/... form, so HT-PR-01's and HT-PR-03's plans both hash /c/... paths; a native
    helper hashes the W-PATH-1 form written."""
    MT = 1790000000
    EXPRS = {"HOME": "$TMP/home", "ROOT": "$HOME/.local/state/afk-compact/handoffs",
             "DISP": "$HOME/.local/state/afk-compact/disposable", "WATCH": "$ROOT/.watch"}
    CACHE = "$HOME/.local/state/afk-compact/cache/old-ended.v1.json"
    DISPF = "$DISP/2026-10-02/x-evidence/junk.txt"

    def setUp(self):
        self.d = tmpdir(self)
        home = os.path.join(self.d, "home")
        self.real = {"TMP": self.d.encode(), "HOME": home.encode(),
                     "ROOT": (home + "/.local/state/afk-compact/handoffs").encode(),
                     "DISP": (home + "/.local/state/afk-compact/disposable").encode(),
                     "WATCH": (home + "/.local/state/afk-compact/handoffs/.watch").encode()}
        # the W-PATH-1 values a PC replay writes, for the same folders
        self.written = {k: b"C:/T/rp-1" + v[len(self.d.encode()):] for k, v in self.real.items()}
        for t in (self.CACHE, self.DISPF):
            write(os.fsdecode(callrec.Placeholders(self.real).decode(t.encode())), b"x", self.MT)

    def plan(self, path_text, spelled):
        rec = {"vars": dict(self.EXPRS, PLAN1={"plan_of": [path_text]})}
        return callrec.plan_vars(rec, self.real, spelled)["PLAN1"]

    def want(self, path):
        return callrec.plan_id([(path, 1, self.MT)]).encode()

    def test_an_msys_helper_hashes_home_paths_in_msys_spelling(self):
        state = replay_os.msys_state_values(self.written, self.EXPRS, MsysSpell())
        spelled = replay_os.plan_spelling(self.written, state, MsysSpell())
        self.assertEqual(spelled["HOME"], b"/c/T/rp-1/home")
        self.assertEqual(self.plan(self.CACHE, spelled),
                         self.want(b"/c/T/rp-1/home/.local/state/afk-compact/cache/old-ended.v1.json"))
        self.assertEqual(self.plan(self.DISPF, spelled),
                         self.want(b"/c/T/rp-1/home/.local/state/afk-compact/disposable/2026-10-02/x-evidence/junk.txt"))

    def test_the_state_roots_alone_leave_the_cache_folder_wrong(self):
        # planted: the plan hashed over helper_spelling only (the roots msys_state_values covers)
        state = replay_os.msys_state_values(self.written, self.EXPRS, MsysSpell())
        roots_only = replay_os.helper_spelling(self.written, state)
        right = replay_os.plan_spelling(self.written, state, MsysSpell())
        self.assertNotEqual(self.plan(self.CACHE, roots_only), self.plan(self.CACHE, right))
        self.assertEqual(self.plan(self.DISPF, roots_only), self.plan(self.DISPF, right))

    def test_an_msys_helper_with_roots_set_elsewhere_still_spells_home(self):
        # a case whose handoff root is `$TMP/r` gives no state values; the cache folder still
        # comes from HOME
        exprs = dict(self.EXPRS, ROOT="$TMP/r", DISP="$TMP/r/.disp", WATCH="$TMP/r/.watch")
        state = replay_os.msys_state_values(self.written, exprs, MsysSpell())
        self.assertIsNone(state)
        spelled = replay_os.plan_spelling(self.written, state, MsysSpell())
        self.assertEqual(spelled["HOME"], b"/c/T/rp-1/home")
        self.assertEqual(spelled["ROOT"], self.written["ROOT"])

    def test_a_native_helper_hashes_the_w_path_1_form(self):
        spelled = replay_os.plan_spelling(self.written, None, None)
        self.assertIs(spelled, self.written)
        self.assertEqual(self.plan(self.CACHE, spelled),
                         self.want(b"C:/T/rp-1/home/.local/state/afk-compact/cache/old-ended.v1.json"))

    def test_a_posix_home_is_left_as_it_is(self):
        self.assertIs(replay_os.plan_spelling(self.real, None, MsysSpell()), self.real)


class DryRunPlan(unittest.TestCase):
    """Converter.plan_values: a prune dry run gets $PLAN1 when a later --apply of its case takes
    the plan it printed and deleted files the dry run's own pre-state holds as hashed."""
    MT = 1790000000

    def setUp(self):
        self.d = tmpdir(self)
        self.raw = os.path.join(self.d, "rawroot")
        os.makedirs(os.path.join(self.raw, "raw"))
        self.blobs = callrec.BlobStore(os.path.join(self.raw, "blobs"))
        self.conv = callrec.Converter(self.raw, os.path.join(self.d, "out"))
        self.root = os.path.join(self.d, "tmp", "h").encode()
        self.ph = self.conv.placeholders({"TMP": os.path.join(self.d, "tmp")})
        self.files = [(b"old/a.md", 3, self.MT), (b"old/b.md", 5, self.MT - 9), (b"keep.md", 2, self.MT)]

    def plan(self, files):
        return callrec.plan_id([(self.root + b"/" + p, s, mt) for p, s, mt in files])

    def raw_rec(self, tag, call, stdout=b"", gone=(), pre=None):
        pre = self.files if pre is None else pre
        ent = [{"p": callrec.bs_encode(p), "k": "f", "s": s, "mt": mt + 0.5} for p, s, mt in pre]
        return {"tag": tag, "call": [callrec.bs_encode(a) for a in call], "stdout": {"sha": self.blobs.put(stdout)},
                "roots": [{"path": callrec.bs_encode(self.root), "pre": ent,
                           "post": [e for e in ent if callrec.bs_decode(e["p"]) not in gone]}]}

    def later(self, name, raw):
        with open(os.path.join(self.raw, "raw", name), "w", encoding="utf-8") as f:
            f.write(json.dumps(raw))

    def dry(self, h):
        out = b"total: 1 folder\nplan: %s (apply: prune --apply --plan %s, with the same --days)\n" % (h, h)
        return self.raw_rec("7/9/1", ["prune", "--days", "30"], out)

    def test_the_dry_run_takes_the_plan_of_the_next_apply(self):
        h = self.plan(self.files[:2]).encode()
        self.later("0002.json", self.raw_rec("7/10/1", ["prune", "--apply", "--plan", h], gone=(b"old/a.md", b"old/b.md")))
        vals, exprs = self.conv.plan_values(self.ph, self.dry(h))
        self.assertEqual(vals, {"PLAN1": h})
        self.assertEqual(exprs["PLAN1"]["plan_of"], ["$TMP/h/old/a.md", "$TMP/h/old/b.md"])

    def test_no_apply_of_that_plan_no_derived_plan(self):
        h = self.plan(self.files[:2]).encode()
        self.assertEqual(self.conv.plan_values(self.ph, self.dry(h)), ({}, {}))
        self.later("0002.json", self.raw_rec("7/10/1", ["prune", "--apply", "--plan", b"0123456789ab"],
                                             gone=(b"old/a.md", b"old/b.md")))
        self.assertEqual(self.conv.plan_values(self.ph, self.dry(h)), ({}, {}))

    def test_an_earlier_apply_or_another_case_does_not_count(self):
        h = self.plan(self.files[:2]).encode()
        self.later("0001.json", self.raw_rec("7/8/1", ["prune", "--apply", "--plan", h], gone=(b"old/a.md", b"old/b.md")))
        self.later("0003.json", self.raw_rec("8/10/1", ["prune", "--apply", "--plan", h], gone=(b"old/a.md", b"old/b.md")))
        self.assertEqual(self.conv.plan_values(self.ph, self.dry(h)), ({}, {}))

    def test_a_dry_run_whose_files_hash_otherwise_gets_none(self):
        # planted: the dry run printed a plan its own entries of the deleted files do not hash to
        # (another mtime in its pre-state): no derived plan, the rule sets the text aside
        h = self.plan(self.files[:2]).encode()
        self.later("0002.json", self.raw_rec("7/10/1", ["prune", "--apply", "--plan", h], gone=(b"old/a.md", b"old/b.md")))
        moved = [(b"old/a.md", 3, self.MT + 5)] + self.files[1:]
        dry = self.raw_rec("7/9/1", ["prune"], b"plan: %s (apply: prune --apply --plan %s, x)\n" % (h, h), pre=moved)
        self.assertEqual(self.conv.plan_values(self.ph, dry), ({}, {}))

    def test_the_apply_itself(self):
        h = self.plan(self.files[:2]).encode()
        vals, exprs = self.conv.plan_values(self.ph, self.raw_rec("7/10/1", ["prune", "--apply", "--plan", h],
                                                                  gone=(b"old/a.md", b"old/b.md")))
        self.assertEqual(vals, {"PLAN1": h})
        # a refused apply (nothing deleted) keeps its plan
        self.assertEqual(self.conv.plan_values(self.ph, self.raw_rec("7/10/1", ["prune", "--apply", "--plan", h])), ({}, {}))


class RealClockMtimes(unittest.TestCase):
    """helper-replay real_clock_mtimes: the loads-drop lock (NORMALIZE.json lock-age-real-clock)
    gets now + its recorded age, what else the restore wrote keeps the test clock's mtime."""

    def test_the_lock_is_as_old_as_recorded_from_now(self):
        hr = load_replay()
        d = tmpdir(self)
        lock, other = os.path.join(d, "h", ".sessions", "loads-drop", ".lock"), os.path.join(d, "h", "x.json")
        write(lock, b"", 1700000000)
        write(other, b"{}", 1700000000)
        rec = {"clock": {"now": "2026-10-21T14:05:12+03:00", "t0": 1700000000},
               "pre": [{"path": "$ROOT/.sessions/loads-drop/.lock", "kind": "file", "mtime_rel": -150},
                       {"path": "$ROOT/x.json", "kind": "file", "mtime_rel": -150}]}
        restored = {lock: {"mtime": 1700000000}}
        t = time.time()
        hr.Replayer.real_clock_mtimes(types.SimpleNamespace(rules=RULES), rec, {"ROOT": os.path.join(d, "h").encode()},
                                      restored)
        self.assertAlmostEqual(os.stat(lock).st_mtime, t - 150, delta=5)
        self.assertAlmostEqual(restored[lock]["mtime"], os.stat(lock).st_mtime)
        self.assertEqual(os.stat(other).st_mtime, 1700000000)

    def test_a_real_clock_call_is_left_alone(self):
        hr = load_replay()
        d = tmpdir(self)
        lock = os.path.join(d, "h", ".sessions", "loads-drop", ".lock")
        write(lock, b"", 1700000000)
        rec = {"clock": {"now": None, "t0": 1700000000},
               "pre": [{"path": "$ROOT/.sessions/loads-drop/.lock", "kind": "file", "mtime_rel": -150}]}
        hr.Replayer.real_clock_mtimes(types.SimpleNamespace(rules=RULES), rec, {"ROOT": os.path.join(d, "h").encode()}, {})
        self.assertEqual(os.stat(lock).st_mtime, 1700000000)


@unittest.skipIf(os.name == "nt", "the stand-in leads its own process group (unix)")
class LiveStandIn(unittest.TestCase):
    """helper-replay live_stand_ins: a pre-state pid record the recorder marked live gets a
    running stand-in's pid and start; one not marked is left as restored."""

    def test_a_live_record_names_its_stand_in(self):
        hr = load_replay()
        d = tmpdir(self)
        live, dead = os.path.join(d, "w", "restart-respawn.pid"), os.path.join(d, "w", "old.pid")
        write(live, b'{"pid":4242,"lstart":"Wed Oct 21 14:05:12 2026"}\n', 1700000000)
        write(dead, b'{"pid":4343,"lstart":"Wed Oct 21 14:05:12 2026"}\n', 1700000000)
        rec = {"env": {"TZ": "UTC"},
               "pre": [{"path": "$TMP/w/restart-respawn.pid", "kind": "file", "live": True},
                       {"path": "$TMP/w/old.pid", "kind": "file"}]}
        restored = {live: {"raw256": "x"}}
        out = hr.Replayer.live_stand_ins(types.SimpleNamespace(), rec, {"TMP": d.encode()}, restored)
        self.assertIsInstance(out, list)
        self.assertEqual(len(out), 1)
        try:
            with open(live, "rb") as f:
                data = f.read()
            doc = json.loads(data)
            self.assertEqual(doc["pid"], out[0].pid)
            self.assertNotEqual(doc["pid"], 4242)
            self.assertEqual(doc["lstart"], out[0].text("UTC"))
            os.kill(doc["pid"], 0)      # it runs
            self.assertEqual(os.getpgid(doc["pid"]), doc["pid"])     # its own group's leader
            self.assertEqual(os.stat(live).st_mtime, 1700000000)
            self.assertEqual(restored[live]["raw256"], callrec.sha256(data))
            with open(dead, "rb") as f:
                self.assertEqual(json.loads(f.read())["pid"], 4343)
        finally:
            for s in out:
                s.stop()

    def test_a_record_the_call_left_as_written_is_its_recorded_file(self):
        # AT-RS-14#56 (`restart set` beside a running respawn): the call keeps the live record,
        # so the walk takes its recorded bytes, not the stand-in's pid and start; a record the
        # call rewrote (or removed) is compared as it is
        hr = load_replay()
        d = tmpdir(self)
        kept, rewritten, gone = (os.path.join(d, n) for n in ("k.pid", "r.pid", "g.pid"))
        orig, new = b'{"pid":36912,"lstart":"Tue Nov 10 09:00:00 2026"}\n', b'{"pid":4242,"lstart":"x"}\n'
        for fp in (kept, rewritten):
            write(fp, new)
        write(rewritten, b'{"pid":4242,"state":"cancelled"}\n')
        live = [types.SimpleNamespace(live_file=(fp, orig, new)) for fp in (kept, rewritten, gone)] + [types.SimpleNamespace()]
        restored = {kept: {"raw256": callrec.sha256(new)}, rewritten: {"raw256": callrec.sha256(new)}}
        got = hr.Replayer.live_untouched(live, restored)
        self.assertEqual(got, {os.path.realpath(kept): orig})
        self.assertEqual(restored[kept]["raw256"], callrec.sha256(orig))
        self.assertEqual(restored[rewritten]["raw256"], callrec.sha256(new))

    def test_a_live_record_that_is_no_json_object_refuses(self):
        hr = load_replay()
        d = tmpdir(self)
        write(os.path.join(d, "w", "x.pid"), b"4242\n")
        rec = {"pre": [{"path": "$TMP/w/x.pid", "kind": "file", "live": True}]}
        out = hr.Replayer.live_stand_ins(types.SimpleNamespace(), rec, {"TMP": d.encode()}, {})
        self.assertIsInstance(out, str)
        self.assertIn("live pid record", out)


class StartTimesInTheStepsZone(unittest.TestCase):
    """Converter.placeholders: $LSTART1 and $RUNNER_LSTART get their form in the call's own zone
    as aliases (run.pl fills them in a step's zone, FX-runner-zones), read without zone data for
    a POSIX fixed offset."""

    def test_posix_fixed_offsets(self):
        for tz, want in (("<+03>-3", 10800), ("<+0530>-5:30", 19800), ("UTC0", 0), ("GMT0", 0), ("<-03>3", -10800),
                         (":<+03>-3", 10800)):
            self.assertEqual(callrec.posix_fixed_offset(tz), want, tz)
        for tz in ("EST5EDT", "Etc/GMT-2", "", None, "<+03>-3<+04>"):
            self.assertIsNone(callrec.posix_fixed_offset(tz), tz)

    def test_lstart_text_in_a_fixed_zone(self):
        e = 1792580712      # 2026-10-21T11:05:12Z
        self.assertEqual(callrec.lstart_text(e, "<+0530>-5:30"), "Wed Oct 21 16:35:12 2026")
        self.assertEqual(callrec.lstart_text(e, "UTC"), "Wed Oct 21 11:05:12 2026")
        # a one-digit day: one space, as identity.pm keeps a ps time
        self.assertEqual(callrec.lstart_text(e - 17 * 86400, "UTC"), "Sun Oct 4 11:05:12 2026")

    def test_the_steps_zone_alias(self):
        d = tmpdir(self)
        conv = callrec.Converter(os.path.join(d, "raw"), os.path.join(d, "out"))
        m = {"LSTART1": "Wed Oct 21 11:05:12 2026", "RUNNER_LSTART": "Wed Oct 21 11:00:00 2026", "LSTART_TZ": "UTC"}
        ph = conv.placeholders(m, tz="<+0530>-5:30")
        self.assertEqual(ph.encode(b"x Wed Oct 21 16:35:12 2026 y"), b"x $LSTART1 y")
        self.assertEqual(ph.encode(b"Wed Oct 21 16:30:00 2026"), b"$RUNNER_LSTART")
        self.assertEqual(ph.encode(b"Wed Oct 21 11:05:12 2026"), b"$LSTART1")
        # planted: the same time in another zone is no alias
        self.assertEqual(ph.encode(b"Wed Oct 21 15:05:12 2026"), b"Wed Oct 21 15:05:12 2026")
        # the case's own zone: no alias added
        self.assertEqual(conv.placeholders(m, tz="UTC").encode(b"Wed Oct 21 16:35:12 2026"), b"Wed Oct 21 16:35:12 2026")


if __name__ == "__main__":
    unittest.main()


@unittest.skipUnless(os.name == "posix", "fork")
class AwayFromShortPid(unittest.TestCase):
    """helper-replay's away_from_short_pid: a replay whose pid is below the floor (4 digits: the
    runner rule's whole-word mask) goes on in a child at or above it, and the parent hands back
    the child's exit code."""

    def run_probe(self, code):
        import subprocess
        prog = ("import os, sys; sys.path.insert(0, {lib!r}); sys.dont_write_bytecode = True\n"
                "from test_replay_tz import load_replay\n"
                "hr = load_replay()\n"
                "floor = os.getpid() + 40\n"
                "r = hr.away_from_short_pid(floor)\n"
                "if r is not None:\n"
                "    sys.exit(r)\n"
                "print(os.getpid() >= floor, flush=True)\n"
                "sys.exit({code})\n").format(lib=HERE, code=code)
        return subprocess.run([sys.executable, "-B", "-c", prog], capture_output=True, timeout=120)

    def test_the_replay_goes_on_at_or_above_the_floor(self):
        p = self.run_probe(0)
        self.assertEqual((p.returncode, p.stdout.strip()), (0, b"True"), p.stderr[-800:])

    def test_the_childs_exit_code_comes_back(self):
        p = self.run_probe(3)
        self.assertEqual((p.returncode, p.stdout.strip()), (3, b"True"), p.stderr[-800:])

    def test_on_windows_the_same_run_starts_again(self):
        # no fork there: each short pid waits for the next process, which takes another number
        prog = ("import os, sys; sys.path.insert(0, {lib!r}); sys.dont_write_bytecode = True\n"
                "from test_replay_tz import load_replay\n"
                "hr = load_replay()\n"
                "hr.WINDOWS, hr.__file__ = True, {me!r}\n"
                "n = int(os.environ.get(hr.SHORT_PIDS) or 0)\n"
                "r = hr.away_from_short_pid(os.getpid() + (1 if n < 2 else 0), sys.argv[1:])\n"
                "if r is None:\n"
                "    print(n, sys.argv[1:], flush=True)\n"
                "sys.exit(3 if r is None else r)\n")
        import subprocess, tempfile
        with tempfile.TemporaryDirectory() as d:
            me = os.path.join(d, "x.py")
            with open(me, "w") as f:
                f.write(prog.format(lib=HERE, me=me))
            p = subprocess.run([sys.executable, "-B", me, "--a", "b c"], capture_output=True, timeout=120)
        self.assertEqual((p.returncode, p.stdout.strip()), (3, b"2 ['--a', 'b c']"), p.stderr[-800:])

    def test_at_or_above_the_floor_nothing_forks(self):
        hr = load_replay()
        self.assertIsNone(hr.away_from_short_pid(1))
