"""Unit tests of tools/lib/scenarios.py, the runner of tools/helper-replay --scenarios.
It covers the scenario shape check, placeholders, the stand-in lock holder, kills, the leftover
child check and the row checks, with a small python helper in place of the real one (fast, no
Perl). The Perl runs of tests/scenarios are X-port's (tools/check integration), and the planted
`lock::with` without flock is X-tools' (tools/check selftest).
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import calendar, contextlib, glob, io, json, os, re, shutil, subprocess, sys, tempfile, time, unittest
from unittest import mock

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import scenarios  # noqa: E402
import isolate  # noqa: E402

UNIX = os.name != "nt"

# A stand-in helper: `fake <mode> args...`
FAKE = r'''
import fcntl, json, os, signal, subprocess, sys, time
mode, args = sys.argv[1], sys.argv[2:]
if mode == "append":            # append one row under flock, as util::append does
    path, row = args
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "ab") as f:
        fcntl.flock(f, fcntl.LOCK_EX)
        f.write(row.encode() + b"\n")
elif mode == "torn":            # the same row in two writes with no lock
    path, row = args
    os.makedirs(os.path.dirname(path), exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_APPEND | os.O_CREAT, 0o600)
    b = row.encode() + b"\n"
    os.write(fd, b[:len(b) // 2]); time.sleep(0.3); os.write(fd, b[len(b) // 2:])
elif mode == "sleep":
    print("started", flush=True)
    time.sleep(float(args[0]))
    print("done")
elif mode == "child":           # run a slow child in its own group; TERM takes it along
    stub, = args
    c = subprocess.Popen([stub], start_new_session=True)
    def reap(*_):
        os.killpg(c.pid, signal.SIGTERM)
        os._exit(143)
    signal.signal(signal.SIGTERM, reap)
    c.wait()
elif mode == "hold":            # take the lock file, write a record naming this pid, linger
    path, = args
    fd = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
    fcntl.flock(fd, fcntl.LOCK_EX)
    os.write(fd, json.dumps({"pid": os.getpid()}).encode() + b"\n")
    time.sleep(3)
    os.ftruncate(fd, 0)
elif mode == "sleep-dfl":       # sleep with INT at its default action (python's own raises)
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    print("started", flush=True)
    time.sleep(float(args[0]))
elif mode == "child-here":      # run a slow child in this process group, no handler
    stub, = args
    subprocess.Popen([stub]).wait()
elif mode == "record":          # write a lock record with these JSON keys over {pid}, linger
    path, extra = args
    rec = {"pid": os.getpid()}
    rec.update(json.loads(extra))
    with open(path, "w") as f:
        f.write(json.dumps(rec) + "\n")
    time.sleep(1)
elif mode == "say":             # print args[0] on stdout and args[1] on stderr, exit int(args[2])
    sys.stdout.write(args[0] + "\n"); sys.stderr.write(args[1] + "\n")
    sys.exit(int(args[2]))
elif mode == "bytes":           # write hex args[0] on stdout and hex args[1] on stderr, exit int(args[2])
    sys.stdout.buffer.write(bytes.fromhex(args[0])); sys.stderr.buffer.write(bytes.fromhex(args[1]))
    sys.exit(int(args[2]))
elif mode == "unported":        # a native build's answer for a subcommand it does not port yet
    sys.stderr.write((args[1] if len(args) > 1 else mode) + ": not yet ported\n")
    sys.exit(int(args[0]) if args else 70)
elif mode == "save-copy":       # a native build that does not port save-copy (slice B) yet
    sys.stderr.write("save-copy: not yet ported\n")
    sys.exit(70)
elif mode == "home-append":     # append one row to a file under $HOME, as the helper's log rows go
    rel, row = args
    path = os.path.join(os.environ["HOME"], rel)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "ab") as f:
        f.write(row.encode() + b"\n")
elif mode == "rev-key":         # append a row whose one key is args[1] backwards (a field name no argv holds)
    os.makedirs(os.path.dirname(args[0]), exist_ok=True)
    with open(args[0], "a") as f:
        f.write(json.dumps({args[1][::-1]: "r"}) + "\n")
elif mode == "report":          # a stand-in report: a zip of args[3:] (name=text) at args[0]/r.zip, its REPORT line and
    import zipfile              # args[2] on stdout (args[0] "-": no zip, no REPORT line; "!<dir>": the line, no zip)
    if args[0] != "-":
        d = args[0].lstrip("!")
        if not args[0].startswith("!"):
            os.makedirs(d, exist_ok=True)
            with zipfile.ZipFile(os.path.join(d, "r.zip"), "w") as z:
                for m in args[3:]:
                    z.writestr(m.partition("=")[0], m.partition("=")[2])
        if not int(args[1]):
            sys.stdout.write("REPORT " + os.path.join(d, "r.zip") + " 1.0 KB\n")
    sys.stdout.write(args[2])
    if int(args[1]):
        sys.stderr.write("report: internal error (identity in the manifest)\n")
    sys.exit(int(args[1]))
elif mode == "cat":             # copy stdin to stdout
    sys.stdout.buffer.write(sys.stdin.buffer.read())
elif mode == "link":            # make a link at args[1..] to args[0]; print linked or denied per link
    for at in args[1:]:
        try:
            os.symlink(args[0], at)
            print("linked")
        except OSError:
            print("denied")
elif mode == "swap":            # empty the folder args[0], remove it and put a link to args[1] in its place
    import shutil
    t, to = args
    for n in os.listdir(t):
        p = os.path.join(t, n)
        if os.path.isdir(p) and not os.path.islink(p):
            shutil.rmtree(p)
        else:
            os.unlink(p)
    try:
        os.rmdir(t)
        os.symlink(to, t)
        print("swapped")
    except OSError:
        print("denied")
elif mode == "try-lock":        # does the lock file's flock stand free? print free or held
    path, = args
    fd = os.open(path, os.O_RDWR | os.O_CREAT, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        print("free")
    except BlockingIOError:
        print("held")
'''


def ctypes_error():
    import ctypes
    return ctypes.ArgumentError("argument 1: wrong type")


class Args:
    def __init__(self, files, helper, plugin, **kw):
        self.files, self.helper, self.plugin = files, helper, plugin
        self.helper_b, self.rounds, self.all_os, self.keep, self.verbose = None, None, False, False, True
        self.__dict__.update(kw)


class Base(unittest.TestCase):
    def setUp(self):
        self.d = os.path.realpath(tempfile.mkdtemp(prefix="test-scen-"))
        self.plugin = os.path.join(self.d, "plugin")
        os.makedirs(os.path.join(self.plugin, "scripts"))
        with open(os.path.join(self.plugin, "scripts", "fake-store"), "w") as f:
            f.write("#!/bin/sh\nexit 0\n")
        self.fake = os.path.join(self.d, "fake.py")
        with open(self.fake, "w") as f:
            f.write(FAKE)
        self.helper = "cmd={} -I -B {}".format(sys.executable, self.fake)

    def tearDown(self):
        shutil.rmtree(self.d, ignore_errors=True)

    def write(self, sc, name=None):
        p = os.path.join(self.d, (name or sc["id"]) + ".json")
        with open(p, "w") as f:
            json.dump(sc, f)
        return p

    def run_sc(self, sc, **kw):
        p = self.write(sc)
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = scenarios.main(Args([p], self.helper, self.plugin, **kw), REPO)
        return code, out.getvalue()


class Shape(Base):
    def malformed(self, sc, want, name="x"):
        p = self.write(sc, name)
        with self.assertRaises(scenarios.Malformed) as cm:
            scenarios.load([p])
        self.assertRegex(str(cm.exception), want)

    def base(self, **kw):
        sc = {"id": "x", "callers": [{"argv": ["sleep", "0"]}], "expect": {}}
        sc.update(kw)
        return sc

    def test_refused_forms(self):
        self.malformed(self.base(extra=1), r"unknown keys extra")
        self.malformed(dict(self.base(), id="y"), r"id 'y' is not the file name 'x'")
        self.malformed(self.base(callers=[{"argv": [], "hold": {"lock": "x"}}]), r"exactly one of argv, hold, open")
        self.malformed(self.base(callers=[{"hold": {"lock": "x"}, "count": 2}]), r"a stand-in has no count")
        self.malformed(self.base(callers=[{"argv": ["a"], "repeat": 2, "kill_after_ms": 5}]), r"repeating caller is not killed")
        self.malformed(self.base(callers=[{"hold": {"lock": "x"}, "kill_when": {"lock_holder": "x"}}]), r"kill_when is")
        self.malformed(self.base(callers=[{"argv": ["a"], "kill_when": {"pid": "x"}}]), r"kill_when is")
        self.malformed(self.base(callers=[{"argv": ["a"], "after": "nobody"}]), r"after names an unknown caller")
        self.malformed(self.base(callers=[{"argv": ["a"], "signal": "USR1"}]), r"signal is KILL, TERM, INT or HUP")
        self.malformed(self.base(callers=[{"argv": ["a"], "kill_when": {"lock_record": {"file": "x"}}}]), r"kill_when is")
        self.malformed(self.base(callers=[{"argv": ["a"], "share": "rwd"}]), r"share is rw or rwd")
        self.malformed(self.base(callers=[{"open": "x", "share": "d"}]), r"share is rw or rwd")
        self.malformed(self.base(callers=[{"open": "x", "kill_tree": True}]), r"kill_tree is for a helper call")
        self.malformed(self.base(callers=[{"argv": ["a"], "peek": "x"}]), r"exactly one of argv, hold, open, peek")
        self.malformed(self.base(callers=[{"name": "p", "peek": "x"}], expect={"callers": {"p": {"record_of": "p"}}}),
                       r"record_of names no hold stand-in")
        self.malformed(self.base(expect_on={"beos": {}}), r"expect_on is")
        self.malformed(self.base(expect={"callers": {"c1": {"stdout_line_count": {"^W": -1}}}}),
                       r"stdout_line_count is \{<regex>: n\} with n a count from 0")
        self.malformed(self.base(expect={"callers": {"c1": {"stdout_line_count": ["^W"]}}}), r"stdout_line_count is")
        self.malformed(self.base(expect={"callers": {"c1": {"stdout_line_count": {"(": 1}}}}),
                       r"stdout_line_count '\(': ")
        self.malformed(self.base(expect_on={"linux": {"exitt": 1}}), r"expect_on.linux is an object")
        self.malformed(self.base(golden=["AT-C-06"]), r"golden entry 'AT-C-06' is not")
        self.malformed(self.base(known_red={"linux": ""}), r"known_red is")
        self.malformed(self.base(known_red={"linux": "a reason with no expected failure"}), r"known_red is")
        self.malformed(self.base(known_red={"linux": {"why": "w", "fails": []}}), r"known_red is")
        self.malformed(self.base(known_red={"linux": {"why": "w", "fails": ["("]}}), r"known_red\.linux\.fails '\(' is not a regular")
        self.malformed(self.base(report_delay={"from_kill": "c1", "to_end": "nobody"}), r"report_delay is")
        self.malformed(self.base(expect={"callers": {"c1": {"exitt": 0}}}), r"expect.callers.c1 has keys")
        self.malformed(self.base(expect={"files": [{"path": "x", "size": 1}]}), r"expect.files entry")
        self.malformed(self.base(stage_overlay={"../x": "y"}), r"leaves plugin/")
        self.malformed(self.base(runs_on=["beos"]), r"runs_on names beos")
        self.malformed(self.base(setup=[{"copy": "x"}]), r"setup action")
        self.malformed(self.base(expect={"callers": {"c1": {"stdout_has_bytes": ["EFBFBD"]}}}), r"lower-case hex")
        self.malformed(self.base(expect={"callers": {"c1": {"stdout_has_bytes": "efbfbd"}}}), r"lower-case hex")
        self.malformed(self.base(expect={"callers": {"c1": {"stdout": 1}}}), r"c1.stdout is the whole text")
        self.malformed(self.base(expect={"callers": {"c1": {"stderr": "usage: x\n"}}}), r"set stderr_empty false")
        self.malformed(self.base(expect={"callers": {"c1": {"stderr_as": "c1"}}}), r"stderr_as names another")
        self.malformed(self.base(callers=[{"argv": ["a"]}, {"argv": ["b"]}],
                                 expect={"callers": {"c1": {"stderr_as": "c2"}}}), r"stderr_as names another")

    def test_malformed_exits_2(self):
        code, out = self.run_sc(self.base(extra=1))
        self.assertEqual(code, 2)
        self.assertIn("SCENARIO MALFORMED x.json: unknown keys extra", out)

    def test_repo_scenarios_load(self):
        """Every tests/scenarios file passes the shape check; the set is there."""
        files = sorted(glob.glob(os.path.join(REPO, "tests", "scenarios", "*.json")))
        ids = [sc["id"] for _, sc in scenarios.load(files)]
        for want in ("lock-contention-2", "lock-contention-8", "lock-holder-killed", "lock-helper-killed",
                     "append-interleave", "slow-child-term", "w-fs-2-replace-while-open"):
            self.assertIn(want, ids)
        self.assertGreaterEqual(len([i for i in ids if i.startswith("w-lock-4-")]), 2)
        with open(os.path.join(REPO, "tests", "scenarios", "README.md"), encoding="utf-8") as f:
            readme = f.read()
        for i in ids:
            self.assertIn("`{}`".format(i), readme, "README lists every scenario")

    @unittest.skipUnless(UNIX, "unix reasons")
    def test_not_run(self):
        self.assertEqual(scenarios.not_run_reason({"runs_on": ["windows"], "round": "RW"}, "perl"),
                         "runs on windows only (round RW)")
        self.assertRegex(scenarios.not_run_reason({"needs": ["native"]}, "perl"), "needs a native helper")
        self.assertRegex(scenarios.not_run_reason({"needs": ["msys-perl"]}, "native"), "needs an MSYS Perl")
        # a cmd= helper is native only when --helper-kind says so: the Windows kit's Perl leg is
        # `cmd=bash.exe <the sh shim>`, which must not run a scenario that needs native
        self.assertIsNone(scenarios.not_run_reason({"needs": ["native"]}, "cmd=/x/store", kind="native"))
        self.assertIsNone(scenarios.not_run_reason({"needs": ["native"]}, "native"))
        for kind in (None, "perl"):
            self.assertRegex(scenarios.not_run_reason({"needs": ["native"]}, "cmd=/x/store", kind=kind),
                             r"needs a native helper \(--helper native, or --helper cmd=\.\.\. with --helper-kind native\)")
        self.assertEqual([scenarios.helper_kind(h, k) for h, k in ((None, None), ("perl", None), ("native", None),
                                                                     ("cmd=x", None), ("cmd=x", "perl"), ("cmd=x", "native"))],
                         ["perl", "perl", "native", None, "perl", "native"])
        self.assertIsNone(scenarios.not_run_reason({"runs_on": ["unix"]}, "perl"))
        self.assertIsNone(scenarios.not_run_reason({"runs_on": ["windows"]}, "perl", all_os=True))
        self.assertIsNone(scenarios.not_run_reason({"needs": ["console-signals"], "callers": []}, "perl"))
        old = scenarios.WINDOWS
        try:
            scenarios.WINDOWS = True
            for sc in ({"needs": ["console-signals"], "callers": []}, {"callers": [{"argv": ["a"], "signal": "INT"}]}):
                self.assertRegex(scenarios.not_run_reason(sc, "cmd=x.exe"), r"needs a signal the helper can catch")
            self.assertIsNone(scenarios.not_run_reason({"callers": [{"argv": ["a"], "signal": "TERM"}]}, "cmd=x.exe"))
            # a scenario that needs a helper that sees the stand-in's hold is NOT
            # RUN under Git Bash's MSYS Perl, and runs under a native one
            hold = {"needs": ["stand-in-hold"], "callers": []}
            self.assertRegex(scenarios.not_run_reason(hold, "cmd=bash.exe x", kind="perl"),
                             r"^needs a helper that sees the stand-in's hold: .*P-W7.*S6")
            self.assertIsNone(scenarios.not_run_reason(hold, "cmd=x.exe", kind="native"))
        finally:
            scenarios.WINDOWS = old
        # elsewhere Perl sees the stand-in's flock and its pid
        self.assertIsNone(scenarios.not_run_reason({"needs": ["stand-in-hold"], "callers": []}, "perl"))

    def test_w_lock_4_r0b_row(self):
        """The decided rule (platform.json W-LOCK-4):
        w-lock-4-native-meets-perl-record runs from R2 (its contender, save-copy, is
        slice B; R0b ports no subcommand and checks rule (c) through the native lock test surface),
        run by the native helper alone, so the kit's scenarios-native step
        (cmd= with --helper-kind native) runs it and its scenarios-perl step (kind perl) does not;
        the other four W-LOCK-4 scenarios stay NOT RUN on Windows by their round (RW), and their
        needs say what each needs (platform.json W-LOCK-4 also), not the round."""
        sc = scenarios.load([os.path.join(REPO, "tests", "scenarios", "w-lock-4-native-meets-perl-record.json")])[0][1]
        self.assertEqual((sc["needs"], scenarios.ROUND.match(sc["round"]).group(1), sc["runs_on"]), (["native"], "R2", ["windows"]))
        self.assertIn("save-copy", [c["argv"][0] for c in sc["callers"] if "argv" in c])
        self.assertEqual([c.get("helper") for c in sc["callers"] if "argv" in c], ["native"])
        others = {}
        for p in sorted(glob.glob(os.path.join(REPO, "tests", "scenarios", "w-lock-4-*.json"))):
            o = scenarios.load([p])[0][1]
            if o["id"] != sc["id"]:
                others[o["id"]] = o
        self.assertEqual({i: (o["needs"], o["round"]) for i, o in others.items()}, {
            "w-lock-4-native-foreign-age": (["native"], "RW"),
            "w-lock-4-perl-meets-native-record": (["msys-perl"], "RW"),
            "w-lock-4-perl-killed-native-waits": (["msys-perl", "native"], "RW"),
            "w-lock-4-native-killed-perl-waits": (["msys-perl", "native"], "RW")})
        old = scenarios.WINDOWS
        try:
            scenarios.WINDOWS = True
            exe = "cmd=C:/kit/bin/store-windows-amd64.exe"
            perl = "cmd=C:/gitbash/bin/bash.exe $PLUGIN/scripts/x-store"
            self.assertIsNone(scenarios.not_run_reason(sc, exe, all_os=True, kind="native"))
            self.assertRegex(scenarios.not_run_reason(sc, perl, all_os=True, kind="perl"), "needs a native helper")
            for o in others.values():
                for h, k in ((exe, "native"), (perl, "perl")):
                    self.assertEqual(scenarios.not_run_reason(o, h, all_os=True, kind=k),
                                     "written ahead for round RW (the first round that runs it, its round field); --round RW runs it")
            # with --round RW each runs with the helper it needs, and the two killed-holder ones
            # wait on the runner's two-helper invocation
            nr = {i: [scenarios.not_run_reason(o, h, all_os=True, kind=k, upto="RW") for h, k in ((exe, "native"), (perl, "perl"))]
                  for i, o in others.items()}
            self.assertEqual(nr["w-lock-4-native-foreign-age"][0], None)
            self.assertRegex(nr["w-lock-4-native-foreign-age"][1], "needs a native helper")
            self.assertRegex(nr["w-lock-4-perl-meets-native-record"][0], r"needs an MSYS Perl helper")
            self.assertEqual(nr["w-lock-4-perl-meets-native-record"][1], None)
            for i in ("w-lock-4-perl-killed-native-waits", "w-lock-4-native-killed-perl-waits"):
                for why in nr[i]:
                    self.assertRegex(why, r"side by side; the runner has no two-helper invocation on Windows yet")
        finally:
            scenarios.WINDOWS = old

    def test_round_gate(self):
        """A scenario written ahead for a later round prints NOT RUN by its round, not by a false
        need: with no --round only RW waits; --round R runs every round up to R."""
        self.assertEqual([scenarios.round_key(r) for r in ("R0a", "R0b", "R1", "R12", "RW", "R0b, on the Windows route", "R0c", "x", None)],
                         [(0, 0), (0, 1), (1, 0), (12, 0), (10 ** 6,), (0, 1), None, None, None])
        rw, r1, r0b = {"round": "RW", "callers": []}, {"round": "R1", "callers": []}, {"round": "R0b, on the Windows route", "callers": []}
        self.assertRegex(scenarios.not_run_reason(rw, "perl"), r"^written ahead for round RW .*--round RW runs it$")
        self.assertIsNone(scenarios.not_run_reason(rw, "perl", upto="RW"))
        self.assertIsNone(scenarios.not_run_reason(r1, "perl"))
        self.assertRegex(scenarios.not_run_reason(r1, "perl", upto="R0b"), r"^written ahead for round R1 ")
        self.assertIsNone(scenarios.not_run_reason(r0b, "perl", upto="R0b"))
        self.assertRegex(scenarios.not_run_reason(r0b, "perl", upto="R0a"), r"^written ahead for round R0b ")
        # runs_on still comes first, as before
        self.assertEqual(scenarios.not_run_reason({"runs_on": ["windows"] if UNIX else ["darwin"], "round": "RW"}, "perl", upto="RW")[:8], "runs on ")

    def test_round_shape(self):
        p = self.write({"id": "rs", "round": "later", "callers": [{"argv": ["sleep", "0"]}], "expect": {}})
        with self.assertRaises(scenarios.Malformed) as cm:
            scenarios.load([p])
        self.assertRegex(str(cm.exception), r"round 'later' does not start with a round of the port")

    def test_needs_msys_perl_alone(self):
        old = scenarios.WINDOWS
        try:
            scenarios.WINDOWS = True
            sc = {"needs": ["msys-perl"], "callers": []}
            self.assertIsNone(scenarios.not_run_reason(sc, "cmd=C:/gitbash/bin/bash.exe x", kind="perl"))
            for k in ("native", None):
                self.assertRegex(scenarios.not_run_reason(sc, "cmd=C:/kit/store.exe", kind=k), r"needs an MSYS Perl helper")
        finally:
            scenarios.WINDOWS = old

    def test_golden_steps_covered(self):
        """Every golden case step the per-call replay cannot replay (a parallel step, or a call
        the runner kills, which leaves no record) is named by a scenario's golden list, and every
        golden entry names such a step."""
        steps = set()
        for p in glob.glob(os.path.join(REPO, "tests", "helper", "cases", "*", "*", "case.json")):
            with open(p, encoding="utf-8") as f:
                case = json.load(f)
            for i, st in enumerate(case.get("steps", []), 1):
                if any(k in st for k in ("parallel", "parallel_inputs", "kill_after_ms")):
                    steps.add((case["id"], i))
        cover = scenarios.golden_cover(REPO)
        self.assertGreaterEqual(len(steps), 8)
        self.assertEqual(sorted(steps - set(cover)), [], "steps no scenario covers")
        self.assertEqual(sorted(set(cover) - steps), [], "golden entries that name no such step")

    def test_needs_account_word(self):
        """account-word (w-fs-7-devices), before the run, by the runner's own rules and words alone
        (account_word_reason): NOT RUN unless the OS account name, lower-cased, is a word the export
        carries as itself (export.pm's word class, 4 to 32 characters: IDENTITY_MIN), is none of
        the export's vocabulary words (identity_list leaves them out: `root`, the account of a
        node:20 container), is not a short name of hex digits (HEX_MAX or fewer: a hash could hold
        it by chance; a longer one runs) and is part of no word the scenario's export writes
        whatever the OS names are (the scan is a case-folded substring search): each such reason
        names the word and says only what is true. A name that holds a word, or that a word holds
        only across a case or a dot, runs."""
        vocab = {w: "a word of the export's vocabulary" for w in ("root", "main", "mod", "darwin", "asks-user")}
        words = {w: "a word of this scenario's reference export" for w in ("main", "test_mode", "marker_line", "dispatch",
                                                                             "session", "zqxwvut", "jsonl", "chain")}
        for name in ("alice", "ab_c", "x" + "y" * 31, "dev-1", "node", "runner", "runneradmin", "patch-x",
                     "mainframe", "zorblat", "jordan", "user", "home", "work", "mary", "a1b2c3d4e", "a1b2c3d4e5f6"):
            self.assertIsNone(scenarios.account_word_reason(name, words, vocab), name)
        for name in ("abc", "x" * 33, "1abc", "jo smith", "jo.smith", "émile"):
            self.assertRegex(scenarios.account_word_reason(name, words, vocab),
                             r"^needs an account name the export carries as itself: .* is not a word of 4 to 32 ", name)
        for name in ("root", "main", "darwin"):
            self.assertEqual(scenarios.account_word_reason(name, words, vocab),
                             "needs an account name the export's identity scan keeps: {!r} is a word of the export's "
                             "vocabulary, which identity_list leaves out, so the report would withhold nothing".format(name))
        for name in ("cafe", "dead", "face", "beef12", "habcde", "c10000-1", "a1b2c3d4"):
            self.assertRegex(scenarios.account_word_reason(name, words, vocab),
                             r"^needs an account name no hash the export writes can hold by chance: '{}' is made of hex "
                             r"digits and 8 or fewer long, ".format(name), name)
        for name, word in (("mark", "marker_line"), ("test", "test_mode"), ("sess", "session"), ("zqxw", "zqxwvut"),
                           ("json", "jsonl"), ("chai", "chain")):
            self.assertEqual(scenarios.account_word_reason(name, words, vocab),
                             "needs an account name that is part of no word the export writes whatever the OS names are: "
                             "{!r} is part of {!r} (a word of this scenario's reference export), and the identity scan "
                             "is a case-folded substring search (identity_hits), so the report would withhold that file "
                             "too or refuse its manifest".format(name, word), name)
        # the first word in sorted order, so a run names the same one each time
        self.assertEqual(scenarios.part_of("ark", {"zmark": "a", "marker": "b", "bark": "c"}), ("bark", "c"))
        # a name with a character outside the word class is part of no word: never predicted
        self.assertIsNone(scenarios.part_of("dispatch.chain", words))
        # another name the OS gives: what it is and the word, never the name
        why = scenarios.other_name_reason("the short host name", "chai", words)
        self.assertEqual(why, "needs names the OS gives that are part of no word the export writes whatever they are: "
                              "the short host name is part of 'chain' (a word of this scenario's reference export), and "
                              "the identity scan is a case-folded substring search (identity_hits), so the report would "
                              "withhold that file too or refuse its manifest")
        self.assertRegex(scenarios.other_name_reason("the host name", "deadbeef", {}),
                         r"^needs names the OS gives that no hash the export writes can hold by chance: the host name is "
                         r"made of hex digits and 8 or fewer long")
        # a container's default host name, 12 hex digits: runs
        self.assertIsNone(scenarios.other_name_reason("the host name", "3f2a9c1b7d4e", words))
        self.assertIsNone(scenarios.other_name_reason("the host name", "jordans-macbook.local", words))
        self.assertEqual(scenarios.kept_names([("a", "abc"), ("b", "root"), ("c", "alice"), ("d", "/home/x")], vocab),
                         [("c", "alice"), ("d", "/home/x")])
        self.assertIsNone(scenarios.not_run_reason({"needs": ["account-word"], "callers": []}, "perl"))
        if UNIX:
            import pwd
            self.assertEqual(scenarios.account_name(), pwd.getpwuid(os.getuid()).pw_name.lower())

    @unittest.skipUnless(UNIX, "the user database and uname")
    def test_os_names(self):
        """os_names: the account name first, then the real-name words of the user database (the gecos
        split at spaces and commas, as identity_list splits it) and its home folder, USER and LOGNAME
        and HOME of the env given, the host name, its short form and `hostname -s`; lower-cased, each
        once."""
        import pwd
        real = pwd.getpwuid(os.getuid())
        fake = pwd.struct_passwd((real.pw_name, "x", real.pw_uid, real.pw_gid, "Ann Lee,Room 4", "/home/Ann", "/bin/sh"))
        with mock.patch.object(pwd, "getpwuid", lambda uid: fake), mock.patch.object(scenarios, "account_name", lambda: "ann"), \
                mock.patch.object(scenarios, "host", lambda: "Ann-PC.local"), \
                mock.patch.object(scenarios, "hostname_s", lambda: "Ann-PC"):
            names = scenarios.os_names({"USER": "Ann", "LOGNAME": "annl", "HOME": "/t/home"})
        self.assertEqual(names, [("the account name", "ann"), ("a real-name word of the user database", "lee"),
                                 ("a real-name word of the user database", "room"),
                                 ("a real-name word of the user database", "4"),
                                 ("the user database's home folder", "/home/ann"),
                                 ("the account name in LOGNAME", "annl"), ("the home folder", "/t/home"),
                                 ("the host name", "ann-pc.local"), ("the short host name", "ann-pc")])
        self.assertEqual(scenarios.os_words(), {os.uname().sysname.lower(), os.uname().machine.lower()})

    def test_text_runs(self):
        """text_runs, the words of an export file a name can be part of: each run of a-z, 0-9, _ and -
        of the case-folded text, cut to start at its first letter, of 4 characters or more, and not
        made of hex digits (a hash differs from run to run)."""
        text = ('{"Ev":"dispatch","dropped":{"dispatch.chain":4},"sid":"6265244538a8","ts":"2026-10-21T13:00:00",'
                '"sha256":"ab12","x":"12-beta1","n":"h1a2b3c","z":"deadbeef-2"}\nREADME.txt rows/abcdef012345.jsonl\n')
        self.assertEqual(scenarios.text_runs(text),
                         {"dispatch", "dropped", "chain", "sha256", "beta1", "readme", "rows", "jsonl"})
        # a timestamp's T and the digits after it are 3 characters: no name of 4 can sit there
        self.assertEqual(scenarios.text_runs("2026-11-08T06:50"), set())

    def test_report_zip_hits(self):
        """The runner's own scan of report zips after the round: each name found, case-folded, in a
        member's bytes or name, as (zip as shown, member, what), and in the zip's file name, its
        comment and each member's comment and extra fields; a zip it cannot read is a hit too, with
        no member and why."""
        import zipfile
        watch = os.path.join(self.d, "w")
        os.makedirs(os.path.join(watch, "reports"))
        z1 = os.path.join(watch, "reports", "r.zip")
        with zipfile.ZipFile(z1, "w", zipfile.ZIP_DEFLATED) as z:
            z.writestr("README.txt", "x report")
            z.writestr("config.json", '{"p":"C:/Users/Alice/x"}')
            z.writestr("rows/alice.jsonl", "{}")
        names = [("the account name", "alice"), ("the host name", "pc-9")]
        self.assertEqual(scenarios.report_zip_hits([(z1, "$TMP/r.zip")], names),
                         [("$TMP/r.zip", "config.json", "the account name"),
                          ("$TMP/r.zip", "rows/alice.jsonl", "the account name")])
        # what leaves the machine with the zip besides its members: its file name (the zip then shown
        # by its folder alone), its comment, a member's comment and extra fields (central and local)
        z3 = os.path.join(watch, "reports", "r-alice.zip")
        with zipfile.ZipFile(z3, "w") as z:
            z.comment = b"made by Alice"
            i = zipfile.ZipInfo("README.txt")
            i.comment = b"for alice"
            z.writestr(i, "x report")
            i = zipfile.ZipInfo("sizes.json")
            i.extra = b"\xfe\xca\x05\x00alice"
            z.writestr(i, "{}")
        self.assertEqual(scenarios.report_zip_hits([(z3, "$TMP/w/reports/r-alice.zip")], names),
                         [("$TMP/w/reports/(a zip whose file name holds the account name)", w, "the account name")
                          for w in ("its file name", "its comment", "README.txt's comment", "sizes.json's extra field")])
        z2 = os.path.join(watch, "reports", "s.zip")
        with open(z2, "w") as f:
            f.write("not a zip")
        self.assertEqual(scenarios.report_zip_hits([(z2, "s")], names), [("s", None, "File is not a zip file")])
        self.assertEqual(scenarios.report_zip_hits([(os.path.join(watch, "none.zip"), "n")], names),
                         [("n", None, "No such file or directory")])

    def test_report_line(self):
        """REPORT_LINE reads the zip a report call names (watch/export.pm cli), a dry run's apart;
        local_path keeps a unix path as it is."""
        out = ("REPORT /t/a b/x-report-2026-10-21_14-05-12-1a2b3c4d.zip 12.3 KB\nFILES 3: README.txt\n"
               "REPORT /t/y.zip 900 B (dry run: nothing written)\n")
        self.assertEqual([(m.group(1), bool(m.group(2))) for m in scenarios.REPORT_LINE.finditer(out)],
                         [("/t/a b/x-report-2026-10-21_14-05-12-1a2b3c4d.zip", False), ("/t/y.zip", True)])
        if UNIX:
            self.assertEqual(scenarios.local_path("/c/x/y.zip"), "/c/x/y.zip")

    def test_local_path_reads_the_mount_table(self):
        """(w-fs-7-devices: an MSYS Perl printed its zip as /tmp/scen-.../x.zip,
        which the /<drive>/ rule alone kept, so realpath put it at C:\\tmp, outside the round's
        folder): on Windows an MSYS helper's path is mapped by its runtime's mount table, faked here
        with a temp root and a Git root that are not the kit's; the run reads the table once per
        helper (Runner.msys_of), and a native helper or a run with no table keeps the cygdrive
        rule alone."""
        import replay_os
        table = ["E:/kt/w/t on /tmp type ntfs (binary,noacl,posix=0,usertemp)",
                 "E:/Prog/Git on / type ntfs (binary,noacl,auto)",
                 "C: on /c type ntfs (binary,noacl,posix=0,user,noumount,auto)"]
        d = tempfile.mkdtemp(prefix="scen-mounts-")
        self.addCleanup(shutil.rmtree, d, True)
        ub = os.path.join(d, "usr", "bin")
        os.makedirs(ub)
        for f in (replay_os.MSYS_DLL, "bash.exe", "cygpath.exe", "mount.exe"):
            open(os.path.join(ub, f), "w").close()
        helper = "cmd={}/bash.exe $PLUGIN/scripts/x-store".format(ub)
        asked = []

        def ask(mp, prog, args):
            asked.append((prog, args))
            return list(table)
        runner = type("R", (), {"_msys": {}})()
        with mock.patch.object(scenarios, "WINDOWS", True), mock.patch.object(replay_os.MsysPaths, "ask", ask):
            msys = scenarios.Runner.msys_of(runner, helper)
            self.assertIsInstance(msys, replay_os.MsysPaths)
            self.assertIs(scenarios.Runner.msys_of(runner, helper), msys)
            self.assertIsNone(scenarios.Runner.msys_of(runner, "cmd={}/x.exe".format(d)), "a native helper has none")
            self.assertEqual(scenarios.local_path("/tmp/scen-5wdm/t/home/r/w.zip", msys),
                             "E:/kt/w/t/scen-5wdm/t/home/r/w.zip")
            self.assertEqual(scenarios.local_path("/c/x/y.zip", msys), "C:/x/y.zip")
            self.assertEqual(scenarios.local_path("/usr/x", msys), "E:/Prog/Git/usr/x")
            self.assertEqual(scenarios.local_path("E:/kt/w/t/a.zip", msys), "E:/kt/w/t/a.zip")
            self.assertEqual(asked, [("mount.exe", [])], "the table is read once")
            self.assertEqual(scenarios.mount_note(msys), "; the mount table has 3 entries")
            # no MsysPaths (a native helper): the cygdrive rule alone, any other text kept
            self.assertEqual(scenarios.local_path("/c/x/y.zip"), "C:/x/y.zip")
            self.assertEqual(scenarios.local_path("/tmp/x.zip"), "/tmp/x.zip")
            self.assertEqual(scenarios.mount_note(None), "; no MSYS mount table read for this helper")
        # a mount.exe that does not answer: the line that maps nothing says why (the FAIL line)
        failing = replay_os.MsysPaths(ub, timeout=5, retries=0)
        with mock.patch.object(scenarios, "WINDOWS", True), \
                mock.patch.object(replay_os.subprocess, "run", side_effect=OSError(5, "Access is denied")):
            self.assertEqual(scenarios.local_path("/tmp/x.zip", failing), "/tmp/x.zip")
            self.assertEqual(scenarios.mount_note(failing),
                             "; mount.exe: {}: [Errno 5] Access is denied".format(os.path.join(ub, "mount.exe")))
        with mock.patch.object(scenarios, "WINDOWS", False):
            self.assertEqual(scenarios.mount_note(None), "")
            self.assertIsNone(scenarios.Runner.msys_of(type("R", (), {"_msys": {}})(), helper), "unix: no MSYS")

    def test_rule_host(self):
        """$HOSTNAME (w-proc-5-host): uname's node name on unix; on Windows the one ASCII word
        hostname.exe prints, and a runner error for anything else (no silent fallback)."""
        if UNIX:
            self.assertEqual(scenarios.rule_host(), os.uname().nodename)
        old_w, old_run = scenarios.WINDOWS, scenarios.subprocess.run
        seen = []

        def fake(out, code=0):
            def run(argv, **kw):
                seen.append(argv)
                return subprocess.CompletedProcess(argv, code, out, b"")
            return run
        try:
            scenarios.WINDOWS = True
            scenarios.subprocess.run = fake(b"DESKTOP-AB12CD\r\n")
            self.assertEqual(scenarios.rule_host(), "DESKTOP-AB12CD")
            self.assertRegex(seen[-1][0], r"System32.hostname\.exe$")
            for out, code in ((b"", 0), (b"two words\r\n", 0), (b"PC\xe9\r\n", 0), (b"PC\r\n", 1)):
                scenarios.subprocess.run = fake(out, code)
                with self.assertRaisesRegex(RuntimeError, r"not one ASCII word"):
                    scenarios.rule_host()
        finally:
            scenarios.WINDOWS, scenarios.subprocess.run = old_w, old_run

    def test_subst(self):
        v = {"SID": "11111111-2222", "SID8": "11111111", "K": 3}
        self.assertEqual(scenarios.subst("$SID8/$SID/${K:02}/$K/$NOPE", v), "11111111/11111111-2222/03/3/$NOPE")
        self.assertEqual(scenarios.subst_deep({"a": ["$K"], "$K": 1}, v), {"a": ["3"], "3": 1})


@unittest.skipUnless(shutil.which("perl") and shutil.which("git") and UNIX, "needs a unix Perl and git")
class ExportWords(unittest.TestCase):
    def test_list_is_the_repos_export(self):
        """tools/lib/export_words.txt is what tools/lib/export_words.py writes from the repo's own
        plugin/helper (byte for byte: rerun it after a change to the export, its vocabulary or an
        account-word scenario): a [vocabulary] section, the words the identity scan leaves out (root,
        main, mod, test_mode, marker_line, asks-user, the README's session among them; no brand and no
        operating system's name or architecture, which the runner adds at run time), and a section
        for w-fs-7-devices, the words of its reference export: the field names the hook's dispatch
        rows hold that the schema drops into the manifest (chain, tags), the README and manifest
        words, the rows' word values (zqxwvut), the brand as {brand}; never a word the OS gives, the
        account stand-in, the scenario's summary text or a $TMP path's words."""
        import export_words
        self.assertEqual(export_words.main(["--check"]), 0, "tools/lib/export_words.txt is stale: "
                                                            "python3 -B tools/lib/export_words.py --write")
        with mock.patch.object(scenarios, "_EXPORT_WORDS", None):
            w = scenarios.export_words()
        self.assertEqual(sorted(w), ["scenario w-fs-7-devices", "vocabulary"])
        v, ref = w["vocabulary"], w["scenario w-fs-7-devices"]
        for x in ("root", "main", "mod", "test_mode", "marker_line", "asks-user", "session", "repo_roots", "readme.txt"):
            self.assertIn(x, v)
        brand = [f[:-len("-store")] for f in os.listdir(os.path.join(REPO, "plugin", "scripts")) if f.endswith("-store")][0]
        for x in [brand, "zz-brand-zz", "alice", "chain", "tags"] + sorted(scenarios.os_words()):
            self.assertNotIn(x, v)
        for x in ("chain", "tags", "marker_line", "test_mode", "session", "zqxwvut", "stop_failure", "dropped",
                  "withheld", "identity", "{brand}", "{brand}-report", "readme", "jsonl", "perl"):
            self.assertIn(x, ref)
        for x in [brand, export_words.BRAND_STAND_IN, "user", "home", "work", "mary", "retry", "review",
                  "c1000001"] + sorted(scenarios.os_words()) + [n for _, n in export_words.stand_ins()]:
            self.assertNotIn(x, ref)
        self.assertFalse([x for x in ref if x.startswith(("scen-", "tmp"))])
        self.assertFalse([x for x in ref if scenarios.HEX_LIKE.match(x) or len(x) < scenarios.IDENTITY_MIN])
        # the committed list held to the generator's rules on this machine, without running the
        # helper: every word a word of the repo's text, no stand-in, no name this machine's OS gives
        # (but where the repo's text holds it too)
        self.assertEqual(export_words.list_problems(w), [])
        with mock.patch.object(scenarios, "os_names", lambda env: [("the account name", "zorblatq"),
                                                                   ("the host name", "zorblatq-pc.local")]):
            bad = dict(w, vocabulary=w["vocabulary"] | {"zorblatq"})
            bad["scenario w-fs-7-devices"] = w["scenario w-fs-7-devices"] | {"u_zorblatq", "zqaccountzq", "chainx",
                                                                             "{brand}-zorblatq-pc"}
            got = export_words.list_problems(bad)
        self.assertEqual(got, [
            "[scenario w-fs-7-devices]: the word 'chainx' in the list is no word of the repo's text (plugin/helper, the "
            "scenario's fixture): a value the OS or the round gave? fix it; the list is not written",
            "[scenario w-fs-7-devices]: a leak in the export: the account name of this machine in the list: fix it; the "
            "list is not written",
            "[scenario w-fs-7-devices]: a leak in the export: a stand-in for the account name in the list: fix it; the "
            "list is not written",
            "[scenario w-fs-7-devices]: a leak in the export: the account name of this machine in the list: fix it; the "
            "list is not written",
            "[vocabulary]: a leak in the export: the account name of this machine in the list: fix it; the list is not "
            "written"])
        self.assertFalse([x for x in got if "zorblatq" in x])

    def plant(self, edits):
        """A temp repo of the repo's plugin/ and the account-word scenario, with edits ({path under
        plugin/: (old, new)}) made: generate() on it."""
        import export_words
        d = tempfile.mkdtemp(prefix="ew-")
        self.addCleanup(shutil.rmtree, d, True)
        shutil.copytree(os.path.join(REPO, "plugin"), os.path.join(d, "plugin"), symlinks=True)
        os.makedirs(os.path.join(d, "tests", "scenarios"))
        shutil.copyfile(os.path.join(REPO, "tests", "scenarios", "w-fs-7-devices.json"),
                        os.path.join(d, "tests", "scenarios", "w-fs-7-devices.json"))
        for rel, (old, new) in edits.items():
            p = os.path.join(d, "plugin", rel)
            with open(p, encoding="utf-8") as f:
                text = f.read()
            self.assertEqual(text.count(old), 1, rel)
            with open(p, "w", encoding="utf-8") as f:
                f.write(text.replace(old, new))
        return export_words.generate(d)

    def test_a_leak_stops_the_generator(self):
        """A helper fault that writes a name the OS gives into the export stops the generator (fail
        closed: GenError, the list is not written), whatever this machine's names are: under the
        stand-ins, getpwuid's name in the manifest (an earlier plant) and as a field name of the
        hook's dispatch rows (an earlier call's leak), and `hostname -s` (the stub first on PATH)
        in the manifest; and the real account name read past the stand-ins (/usr/bin/id) in
        config.json, by the scan for this machine's names.
        The unplanted copy gives the committed list."""
        import export_words
        mt = "    my $mtext = _canon($manifest);\n"
        cfg = "        [ 'config.json', _canon(_config($ctx)) ],\n"
        exp = "helper/lib/watch/export.pm"
        hook = ("instructions_bytes => $bytes]);", "instructions_bytes => $bytes, ('u_' . lc((getpwuid($<))[0])) => 'r']);")
        with open(scenarios.EXPORT_WORDS, encoding="utf-8") as f:
            self.assertEqual(self.plant({}), f.read())
        for edits, want in (
                ({exp: (mt, "    $manifest->{leak_hint} = 'c:/users/' . lc((getpwuid($<))[0]);\n" + mt)},
                 r"w-fs-7-devices: a leak in the export: it refused its manifest under the stand-ins"),
                ({"helper/cmd/hook.pl": hook}, r"w-fs-7-devices: (a leak in the export|the reference export withheld)"),
                ({exp: (mt, "    $manifest->{made_on} = lc scalar qx(hostname -s);\n" + mt)},
                 r"w-fs-7-devices: a leak in the export: it refused its manifest under the stand-ins")):
            with self.assertRaisesRegex(export_words.GenError, want):
                self.plant(edits)
        lookup = dict.fromkeys(export_words.repo_words(REPO), "")
        if scenarios.part_of(scenarios.account_name(), lookup):
            self.skipTest("this account name is part of a word of the repo's text, so a leak of it past the stand-ins "
                          "cannot be told from that word (the stand-ins cover the helper's own lookups)")
        with self.assertRaisesRegex(export_words.GenError, r"w-fs-7-devices: a leak in the export: the account name of "
                                                           r"this machine in config\.json: fix it"):
            self.plant({exp: (cfg, "        [ 'config.json', _canon({ %{ _config($ctx) }, by => lc(scalar qx(/usr/bin/id "
                                   "-un)) }) ],\n")})


@unittest.skipUnless(UNIX, "the fake helper uses fcntl and process groups")
class Runs(Base):
    def test_append_passes_and_torn_rows_fail(self):
        row = '{"ev":"r","w":${K},"i":${I},"pad":"$PAD"}'
        sc = {"id": "app", "vars": {"PAD": {"repeat": "p", "times": 3000}},
              "callers": [{"name": "w", "count": 4, "repeat": 5, "argv": ["append", "$WATCH/x.jsonl", row]}],
              "expect": {"rows": [{"file": "$WATCH/x.jsonl", "ev": "r", "count": 20}]}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertIn("PASS app (1 round", out)
        # 4 writers started together, each writing half a row, waiting, then the rest
        sc["callers"] = [{"name": "w", "count": 4, "argv": ["torn", "$WATCH/x.jsonl", row]}]
        sc["expect"]["rows"][0]["count"] = 4
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"FAIL app round 1: .*\$WATCH/x\.jsonl: line \d+ is not JSON \(a torn or merged row\)")

    def test_distinct_and_counts(self):
        sc = {"id": "dup", "callers": [{"count": 2, "argv": ["append", "$WATCH/y.jsonl", '{"ev":"r","seq":1}']}],
              "expect": {"rows": [{"file": "$WATCH/y.jsonl", "ev": "r", "count": 2, "distinct": ["seq"]},
                                  {"file": "$WATCH/y.jsonl", "ev": "lock_stale", "count": 0}],
                         "files": [{"path": "$WATCH/*.jsonl", "count": 1, "lines": 3, "json_lines": True}]}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("field seq repeats 1", out)
        self.assertIn("files $WATCH/y.jsonl: 2 lines, want 3", out)
        self.assertNotIn("lock_stale", out)

    def test_account_word_in_a_run(self):
        """The account-word need in a run, decided before the run by the runner's own words alone
        (export_words: the vocabulary and the scenario's reference export words): an account name
        that is a vocabulary word (`root`), the brand, a short name of hex digits or part of a word
        the export writes (`mark` of marker_line) is NOT RUN, naming the word, and so is another name
        the OS gives that is part of one; `user` and a 12-hex name run. After the round only FAIL
        lines, naming the file, never a NOT RUN: every identity withholding but the one rows file, a
        manifest refused for identity, a name found in a report zip, the one the REPORT line names
        wherever it lies in the round's folder, so also a helper-written field name that holds the
        account name, in a round that failed for another reason too; a report that exits 0 with no
        zip the runner can read, or names one outside the round's folder. A uid with no
        user-database entry is NOT RUN; a word list that cannot be read, or that has no section for
        the scenario, is that scenario's runner error."""
        one = "WITHHELD rows/aaaaaaaaaaaa.jsonl (identity; please tell the developer)\n"
        readme = "WITHHELD README.txt (identity; please tell the developer)\n"
        lst = os.path.join(self.d, "words.txt")
        with open(lst, "w") as f:
            f.write("# test\n[vocabulary]\nroot\nmain\n[scenario acct]\nmarker_line\ncompact_soft_max_tokens\n"
                    "{brand}-report\n")

        def sc(code="0", out=one, members=("README.txt=fake report",), key="ve", at="$WATCH/reports"):
            return {"id": "acct", "needs": ["account-word"],
                    "callers": [{"name": "w", "argv": ["rev-key", "$WATCH/s.jsonl", key]},
                                {"name": "report", "after": "w", "argv": ["report", at, code, out] + list(members)}],
                    "expect": {"exit": [0, 70], "stderr_empty": False,
                               "callers": {"report": {"stdout_line_count": {"^WITHHELD ": 1}}}}}

        def run(name, s, others=(), words=lst):
            with mock.patch.object(scenarios, "os_names", lambda env: [("the account name", name)] + list(others)), \
                    mock.patch.object(scenarios, "account_name", lambda: name), \
                    mock.patch.object(scenarios, "EXPORT_WORDS", words), mock.patch.object(scenarios, "_EXPORT_WORDS", None):
                return self.run_sc(s)
        for name, want in (("root", "NOT RUN acct: needs an account name the export's identity scan keeps: 'root' is a "
                                    "word of the export's vocabulary (tools/lib/export_words.txt), which identity_list "
                                    "leaves out, so the report would withhold nothing\n"),
                           ("mark", "NOT RUN acct: needs an account name that is part of no word the export writes "
                                    "whatever the OS names are: 'mark' is part of 'marker_line' (a word of this "
                                    "scenario's reference export (tools/lib/export_words.txt)), "),
                           ("cafe", "NOT RUN acct: needs an account name no hash the export writes can hold by chance: "
                                    "'cafe' is made of hex digits and 8 or fewer long, "),
                           ("fake", "NOT RUN acct: needs an account name the export's identity scan keeps: 'fake' is "
                                    "the brand, "),
                           ("ake-rep", "NOT RUN acct: needs an account name that is part of no word the export writes "
                                       "whatever the OS names are: 'ake-rep' is part of 'fake-report' (a word of this "
                                       "scenario's reference export")):
            code, out = run(name, sc())
            self.assertEqual(code, 0, out)
            self.assertIn(want, out)
        code, out = run("alice", sc(), [("the short host name", "ompac")])
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN acct: needs names the OS gives that are part of no word the export writes whatever they "
                      "are: the short host name is part of 'compact_soft_max_tokens' (a word of this scenario's "
                      "reference export", out)
        self.assertNotIn("ompac'", out)
        for name in ("alice", "user", "a1b2c3d4e5f6"):
            code, out = run(name, sc())
            self.assertEqual(code, 0, out)
            self.assertIn("PASS acct (1 round", out)
        # after the round, by the runner's own reading of the report's output: FAIL lines naming the file
        code, out = run("alice", sc(out=readme + one))
        self.assertEqual(code, 1, out)
        self.assertIn("caller report: 2 stdout lines match '^WITHHELD ', want exactly 1; 'WITHHELD README.txt", out)
        self.assertIn("account check: caller report withheld README.txt for identity, which the runner did not predict "
                      "before the run", out)
        code, out = run("alice", sc(out=one + one.replace("a", "b", 12)))
        self.assertIn("account check: caller report withheld 2 rows files for identity (rows/aaaaaaaaaaaa.jsonl, "
                      "rows/bbbbbbbbbbbb.jsonl), want the account's own one", out)
        code, out = run("alice", sc(code="70", out=""))
        self.assertEqual(code, 1, out)
        self.assertIn("account check: caller report refused its manifest for identity (exit 70), which the runner did "
                      "not predict before the run", out)
        code, out = run("alice", sc(members=("README.txt=x", 'config.json={"p":"C:/Users/$ACCOUNT/x"}')), [("the host name", "pc-9")])
        self.assertEqual(code, 1, out)
        self.assertIn("FAIL acct round 1: account check: the report zip $TMP/home/.local/state/fake/handoffs/.watch/reports/r.zip "
                      "holds the account name in config.json, which the export's identity scan should have withheld", out)
        # a field name a helper call of the round wrote that holds the account name (a key the export
        # drops into its manifest or keeps in a rows file): a FAIL, also when the round fails otherwise
        for o in (one, readme + one):
            code, out = run("alice", sc(out=o, key="ecila_u", members=('rows/x.jsonl={"u_$ACCOUNT":"r"}',)))
            self.assertEqual(code, 1, out)
            self.assertIn("account check: the report zip $TMP/home/.local/state/fake/handoffs/.watch/reports/r.zip holds the "
                          "account name in rows/x.jsonl, which the export's identity scan should have withheld", out)
            self.assertNotIn("NOT RUN", out)
        # the zip where the REPORT line names it, not in $WATCH/reports: still scanned
        code, out = run("alice", sc(at="$TMP/elsewhere", members=('config.json={"p":"$ACCOUNT"}',)))
        self.assertEqual(code, 1, out)
        self.assertIn("account check: the report zip $TMP/elsewhere/r.zip holds the account name in config.json", out)
        code, out = run("alice", sc(at="-"))
        self.assertEqual(code, 1, out)
        self.assertIn("account check: caller report exited 0 but printed no REPORT line naming its zip, so the runner has "
                      "no zip to scan", out)
        code, out = run("alice", sc(at="!$WATCH/reports"))
        self.assertEqual(code, 1, out)
        self.assertIn("account check: caller report exited 0 but the zip its REPORT line names "
                      "($TMP/home/.local/state/fake/handoffs/.watch/reports/r.zip) is not there", out)
        # a zip outside the round's folder: the path printed and the path read (the triage line),
        # each name the OS gives in them by what it is; on unix no mount table is read
        out_dir = os.path.join(self.d, "alice-out")
        code, out = run("alice", sc(at="!" + out_dir))
        self.assertEqual(code, 1, out)
        hidden = os.path.join(self.d, "<the account name>-out", "r.zip")
        self.assertIn("account check: caller report names its zip at a path outside the round's folder, which the "
                      "runner does not read (printed {}, read as {})".format(
                          hidden, os.path.join(os.path.realpath(self.d), "<the account name>-out", "r.zip")), out)
        self.assertNotIn("alice", out.split("account check:")[1].split("\n")[0])

        def no_entry(env):
            raise KeyError("getpwuid(): uid not found: 4242")
        with mock.patch.object(scenarios, "os_names", no_entry):
            code, out = self.run_sc(sc())
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"NOT RUN acct: needs an account name: uid \d+ has no entry in the user database")
        code, out = run("alice", sc(), words=os.path.join(self.d, "none.txt"))
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"FAIL acct runner: \S*none\.txt: ")
        with open(os.path.join(self.d, "other.txt"), "w") as f:
            f.write("[vocabulary]\nroot\n[scenario other]\nx\n")
        code, out = run("alice", sc(), words=os.path.join(self.d, "other.txt"))
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"FAIL acct runner: \S*other\.txt: no \[scenario acct\] section \(python3 -B "
                              r"tools/lib/export_words\.py --write\)")

    def test_round_value_error_fails_one_scenario(self):
        """A round value the runner asks the OS for ($HOSTNAME: hostname.exe on Windows) that fails is
        that scenario's runner error: the run goes on to the next scenario and prints its SCENARIOS line."""
        bad = {"id": "bad-host", "callers": [{"argv": ["say", "$HOSTNAME", "", "0"]}], "expect": {"exit": 0}}
        good = {"id": "good", "callers": [{"argv": ["sleep", "0"]}], "expect": {"exit": 0}}
        files = [self.write(bad), self.write(good)]

        def no_host():
            raise RuntimeError("C:\\Windows\\System32\\hostname.exe: exit 0, stdout b'', stderr b'': not one ASCII word")
        for err in (no_host, mock.Mock(side_effect=subprocess.TimeoutExpired("hostname.exe", 30)),
                    mock.Mock(side_effect=OSError(2, "No such file"))):
            out = io.StringIO()
            with mock.patch.object(scenarios, "rule_host", err), contextlib.redirect_stdout(out):
                code = scenarios.main(Args(files, self.helper, self.plugin), REPO)
            out = out.getvalue()
            self.assertEqual(code, 1, out)
            self.assertRegex(out, r"FAIL bad-host round 1: runner: ")
            self.assertIn("PASS good (1 round", out)
            self.assertIn("SCENARIOS: FAIL (1 pass, 1 fail, 0 not run", out)

    def test_not_yet_ported_is_not_run(self):
        """A call a native build answers `<sub>: not yet ported` (exit 70, nothing on stdout) makes
        the scenario NOT RUN, from a caller or a setup run, so the kit's scenarios-native step
        counts only what the build ports (R0b ports no subcommand); a known_red mark does not turn
        it into KNOWN RED. Another exit, or another subcommand's name, is a failure."""
        sc = {"id": "np", "callers": [{"argv": ["sleep", "0"]}, {"argv": ["unported"]}], "expect": {"exit": 0},
              "known_red": {"unix": {"why": "a Perl flaw", "fails": ["."]}}}
        code, out = self.run_sc(sc, helper_kind="native")
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"NOT RUN np: the native helper does not port unported yet \(it answered "
                              r"`unported: not yet ported`, exit 70\); the scenario runs from the slice that ports it")
        self.assertIn("0 fail, 1 not run", out)
        sc = {"id": "nps", "setup": [{"run": ["unported"], "exit": 0}], "callers": [{"argv": ["sleep", "0"]}],
              "expect": {"exit": 0}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN nps: the native helper does not port unported yet", out)
        for argv in (["unported", "1"], ["unported", "70", "save-copy"]):
            sc = {"id": "npf", "callers": [{"argv": argv}], "expect": {"exit": 0}}
            code, out = self.run_sc(sc)
            self.assertEqual(code, 1, out)
            self.assertIn("FAIL npf round 1:", out)
        self.assertEqual(scenarios.not_ported(["save-copy"], 70, b"", b"save-copy: not yet ported\n"), "save-copy")
        self.assertIsNone(scenarios.not_ported(["save-copy"], 70, b"x", b"save-copy: not yet ported\n"))
        self.assertIsNone(scenarios.not_ported(["save-copy"], 70, b"", b"save-copy: not implemented\n"))
        # the answer is alone on stderr: other text before it, after it, or on its line is a failure
        for err in (b"warning: x\nsave-copy: not yet ported\n", b"save-copy: not yet ported\nwarning: x\n",
                    b"save-copy: not yet ported (soon)\n", b"x save-copy: not yet ported\n",
                    b"save-copy: not yet ported\n\n"):
            self.assertIsNone(scenarios.not_ported(["save-copy"], 70, b"", err), err)
        self.assertEqual(scenarios.not_ported(["save-copy"], 70, b"", b"save-copy: not yet ported\r\n"), "save-copy")
        self.assertEqual(scenarios.not_ported(["save-copy"], 70, b"", b"save-copy: not yet ported"), "save-copy")

    def test_not_yet_ported_fails_when_the_build_should_port_it(self):
        """Fail-closed half: a `not yet ported` answer for a subcommand that --ported names, or that a
        native run's --round holds (the port's slices), is a FAIL, from a caller or a setup run, so a
        slice build that lost a subcommand cannot pass with zero coverage. A subcommand outside the
        list stays NOT RUN, and under --helper-kind perl the answer is never NOT RUN."""
        sc = {"id": "npl", "callers": [{"argv": ["sleep", "0"]}, {"argv": ["unported"]}], "expect": {"exit": 0}}
        code, out = self.run_sc(sc, helper_kind="native", ported=["unported"])
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"FAIL npl round 1: caller c2: the native helper answered `unported: not yet "
                              r"ported` \(exit 70\), but --ported names it, so it must port unported")
        code, out = self.run_sc(sc, helper_kind="native", ported=["save-copy"])
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN npl: the native helper does not port unported yet", out)
        sc = {"id": "npls", "setup": [{"run": ["unported"], "exit": 0}], "callers": [{"argv": ["sleep", "0"]}],
              "expect": {"exit": 0}}
        code, out = self.run_sc(sc, helper_kind="native", ported=["unported"])
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"FAIL npls round 1: setup run \['unported'\]: the native helper answered "
                              r"`unported: not yet ported`")
        sc = {"id": "npk", "callers": [{"argv": ["unported"]}], "expect": {"exit": 0}}
        code, out = self.run_sc(sc, helper_kind="perl")
        self.assertEqual(code, 1, out)
        self.assertIn("FAIL npk round 1:", out)
        self.assertNotIn("NOT RUN", out)

    # The slice table (the Subcommands column, in its order) and the round of each
    # slice, copied by hand: the fail-closed check rests on it, so a subcommand moved to a later
    # slice in scenarios.SLICES (a lost subcommand would then print NOT RUN, not FAIL) fails here.
    # A change of the slices edits both.
    PLAN_SLICES = (
        ("R1", "A", ("ident", "dispatch", "handoff-turn", "handoff-state", "log", "notice", "claim", "prev-copy",
                     "queue-add", "smoke", "usage")),
        ("R2", "B", ("checkpoint", "save-copy", "sweep", "reconcile", "measure")),
        ("R3", "C", ("hook", "status")),
        ("R3", "D", ("begin", "stamp", "evidence", "publish", "locate", "inventory", "heal-check", "verify",
                     "restore-evidence", "stash", "lane", "pin", "receipt", "wait", "project")),
        ("R4", "E", ("watch", "report")),
        ("R4", "F", ("trial-measure", "trial-save", "restart", "settings", "migrate", "prune", "queue", "cache", "risk",
                     "rulings", "ledger", "handoff", "auto")),
    )

    def test_round_gives_the_ported_slices(self):
        """--round R with a native helper expects the slices of R and earlier rounds (the port's
        slices); --ported wins over it; a Perl run or a cmd= helper of no kind expects none. The
        slices are the table exactly, and hold every subcommand of tests/contract/cli.json
        and hook, each once."""
        self.assertEqual(scenarios.SLICES, self.PLAN_SLICES)
        self.assertEqual(
            {r: "".join(sorted(set(scenarios.ported_by(r).values()))) for r in ("R0a", "R0b", "R1", "R2", "R3", "R4", "RW")},
            {"R0a": "", "R0b": "", "R1": "A", "R2": "AB", "R3": "ABCD", "R4": "ABCDEF", "RW": "ABCDEF"})
        self.assertEqual(scenarios.round_slices("R0b"), set())
        self.assertEqual(scenarios.round_slices("R2"), {"A", "B"})
        self.assertEqual(scenarios.slice_of(["claim", "--sid", "x"]), "A")
        self.assertEqual(scenarios.slice_of(["measure", "--compact", "x"]), "B")
        self.assertEqual(scenarios.slice_of(["measure", "x.md"]), "D")
        self.assertEqual(scenarios.slice_of(["report", "verify"]), "E")
        self.assertIsNone(scenarios.slice_of(["no-such-subcommand"]))
        self.assertIsNone(scenarios.slice_of([]))
        subs = [s for _, _, ss in scenarios.SLICES for s in ss]
        self.assertEqual(len(subs), len(set(subs)))
        with open(os.path.join(REPO, "tests", "contract", "cli.json"), encoding="utf-8") as f:
            self.assertEqual(set(subs), set(json.load(f)["subcommands"]) | {"hook"})
        self.assertEqual(scenarios.ported_by("R0b"), {})
        self.assertEqual(scenarios.ported_by("R0a"), {})
        self.assertEqual(set(scenarios.ported_by("R1").values()), {"A"})
        self.assertEqual(scenarios.ported_by("R2")["save-copy"], "B")
        self.assertNotIn("hook", scenarios.ported_by("R2"))
        self.assertEqual(set(scenarios.ported_by("R3").values()), {"A", "B", "C", "D"})
        self.assertEqual(set(scenarios.ported_by("RW")), set(subs))
        self.assertEqual(set(scenarios.ported_by("R4")), set(subs))
        ep = scenarios.expected_ported
        self.assertEqual(set(ep(Args([], "native", None, round="R2"))), set(scenarios.ported_by("R2")))
        self.assertIn("--round R2 holds slice B", ep(Args([], "native", None, round="R2"))["save-copy"])
        self.assertEqual(ep(Args([], "native", None, round="R2", ported=["log"])), {"log": "--ported names it"})
        # a cmd= helper of no kind is held to the round as a native one is (Perl calls never take
        # the answer as NOT RUN, so the table does not touch them)
        self.assertEqual(set(ep(Args([], "cmd=x", None, round="R2"))), set(scenarios.ported_by("R2")))
        self.assertEqual(set(ep(Args([], "native", None))), scenarios.SUBCOMMANDS)
        self.assertEqual(set(ep(Args([], "cmd=x", None))), scenarios.SUBCOMMANDS)

    def test_no_round_is_fail_closed(self):
        """A run that gives neither --round nor --ported has not said what the build ports, so a
        `not yet ported` answer for a real subcommand FAILs (native or cmd= of no kind), as before
        the round gate existed; --round R0b (ports nothing) makes it NOT RUN, --round R2 (slice B
        holds save-copy) a FAIL again."""
        sc = {"id": "nr", "callers": [{"argv": ["save-copy"]}], "expect": {"exit": 0}}
        for kw in ({"helper_kind": "native"}, {}):
            code, out = self.run_sc(sc, **kw)
            self.assertEqual(code, 1, out)
            self.assertIn("FAIL nr round 1: caller c1: the native helper answered `save-copy: not yet ported` (exit 70), "
                          "but the run gives no --round or --ported", out)
        code, out = self.run_sc(sc, helper_kind="native", round="R0b")
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN nr: the native helper does not port save-copy yet", out)
        code, out = self.run_sc(sc, helper_kind="native", round="R2")
        self.assertEqual(code, 1, out)
        self.assertIn("--round R2 holds slice B", out)
        # a cmd= helper with no --helper-kind under a --round is held to the round too: a check
        # given a round gets no weaker than one given none
        code, out = self.run_sc(sc, round="R2")
        self.assertEqual(code, 1, out)
        self.assertIn("--round R2 holds slice B", out)
        code, out = self.run_sc(sc, round="R0b")
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN nr: the native helper does not port save-copy yet", out)

    def test_mixed_run_judges_each_call_by_its_helper(self):
        """In a mixed run (--helper-b) a `not yet ported` answer is judged by the helper that call
        ran: from --helper-b's native or cmd= build it is NOT RUN (or a FAIL when the round holds
        it), while the Perl --helper's calls never take it as NOT RUN. measure without --compact is
        slice D's."""
        b = "cmd={} -B -I {}".format(sys.executable, self.fake)    # another spelling: --helper-b's calls
        sc = {"id": "mx", "callers": [{"argv": ["sleep", "0"]}, {"argv": ["unported"]}], "expect": {"exit": 0}}
        code, out = self.run_sc(sc, helper_kind="perl", helper_b=b)
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN mx: the native helper does not port unported yet", out)
        sc = {"id": "mxp", "callers": [{"argv": ["unported"]}, {"argv": ["sleep", "0"]}], "expect": {"exit": 0}}
        code, out = self.run_sc(sc, helper_kind="perl", helper_b=b)
        self.assertEqual(code, 1, out)
        self.assertIn("FAIL mxp round 1:", out)
        self.assertNotIn("NOT RUN", out)
        r = scenarios.Runner(Args([], self.helper, self.plugin, helper_kind="perl", helper_b="native", round="R2"), REPO)
        self.assertEqual((r.kind_of(self.helper), r.kind_of("native"), r.kind_of("perl")), ("perl", "native", "perl"))
        self.assertIn("--round R2 holds slice B", r.must_port(["save-copy", "--sid", "x"]))
        self.assertIn("--round R2 holds slice B", r.must_port(["measure", "--compact", "x"]))
        self.assertIsNone(r.must_port(["measure", "x.md"]))
        self.assertIsNone(r.must_port(["begin"]))
        r = scenarios.Runner(Args([], self.helper, self.plugin, helper_kind="perl", helper_b=b, round="R2"), REPO)
        self.assertIsNone(r.kind_of(b))
        self.assertIn("--round R2 holds slice B", r.must_port(["save-copy", "--sid", "x"]))
        self.assertIsNone(r.unported(["save-copy"], 70, b"", b"save-copy: not yet ported\n", self.helper))

    def test_stderr_re_stdout_lacks_re_and_lacks(self):
        """stderr_re must match stderr, stdout_lacks_re must not match stdout, and a file's lacks texts
        must not be in it (the port-fix scenarios' refusal checks)"""
        sc = {"id": "say", "setup": [{"write": "$TMP/f.txt", "text": "GOL=0\nGOL=unset\n"}],
              "callers": [{"name": "s", "argv": ["say", "Saved copy: x", "usage: --from cannot be read", "64"]}],
              "expect": {"exit": 64, "stderr_empty": False,
                         "callers": {"s": {"stderr_re": "^usage: --from cannot be read$", "stdout_lacks_re": "Saved copy"}},
                         "files": [{"path": "$TMP/f.txt", "contains": ["GOL=0"], "lacks": ["GOL=unset"]}]}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("matches 'Saved copy', which it must not", out)
        self.assertIn("contains 'GOL=unset', which it must not", out)
        self.assertNotIn("does not match '^usage", out)
        sc["callers"][0]["argv"] = ["say", "VERDICT ok", "usage: other", "64"]
        sc["setup"][0]["text"] = "GOL=0\n"
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("stderr 'usage: other\\n' does not match '^usage: --from cannot be read$'", out.replace('b"', "'").replace("b'", "'"))
        sc["callers"][0]["argv"] = ["say", "VERDICT ok", "usage: --from cannot be read", "64"]
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertIn("PASS say", out)

    def test_stdout_line_count(self):
        """stdout_line_count counts the stdout lines each regex finds a match in, exactly (one
        WITHHELD line and no other: w-fs-7-devices); the FAIL line shows the lines it found."""
        sc = {"id": "lines", "callers": [{"name": "s", "argv": ["say", "WITHHELD a\nok\nWITHHELD b", "", "0"]}],
              "expect": {"stderr_empty": False, "callers": {"s": {"stdout_line_count": {"^WITHHELD ": 1, "^nope": 0}}}}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("caller s: 2 stdout lines match '^WITHHELD ', want exactly 1; 'WITHHELD a'; 'WITHHELD b'", out)
        self.assertNotIn("'^nope'", out)
        sc["callers"][0]["argv"] = ["say", "WITHHELD a\nok", "", "0"]
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertEqual(scenarios.stdout_lines(b"WITHHELD a\nx\nWITHHELD b", "^WITHHELD "), ["WITHHELD a", "WITHHELD b"])

    def test_exact_texts_bytes_and_stderr_as(self):
        """stdout and stderr are the whole output (a second line fails), stdout_has_bytes looks at the raw
        bytes (U+FFFD's EF BF BD passes, a lone FF or ED that a decoded regex reads as U+FFFD fails), and
        stderr_as compares with another caller's stderr byte for byte"""
        def hx(b):
            return b.hex()
        usage = b"usage: an argument ends with a newline\n"
        sc = {"id": "ex",
              "callers": [{"name": "a", "argv": ["bytes", hx(b'"path":"/x/a\xef\xbf\xbdb"\n'), hx(usage), "64"]},
                          {"name": "ref", "argv": ["bytes", "", hx(b"usage: x\n       y\n"), "64"]},
                          {"name": "same", "argv": ["bytes", "", hx(b"usage: x\n       y\n"), "64"]}],
              "expect": {"exit": 64, "stderr_empty": False,
                         "callers": {"a": {"stdout_has_bytes": [hx(b'"path":"/x/a\xef\xbf\xbdb"')],
                                           "stderr": usage.decode()},
                                     "same": {"stderr_as": "ref"}}}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        for bad_byte in (b"\xff", b"\xed"):
            sc["callers"][0]["argv"][1] = hx(b'"path":"/x/a' + bad_byte + b'b"\n')
            sc["expect"]["callers"]["a"]["stdout_re"] = '"path":"/x/a\ufffdb"'
            code, out = self.run_sc(sc)
            self.assertEqual(code, 1, out)
            self.assertIn("lacks the bytes", out)
            self.assertNotIn("does not match", out)    # the decoded regex alone would pass it
        sc["callers"][0]["argv"][1] = hx(b'"path":"/x/a\xef\xbf\xbdb"\n')
        sc["callers"][0]["argv"][2] = hx(usage + b"thread 'main' panicked\n")
        sc["callers"][2]["argv"][2] = hx(b"usage: x\n")
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("caller a: stderr", out)
        self.assertIn("is not ref's", out)
        sc["callers"][0]["argv"][2] = hx(usage)
        sc["callers"][2]["argv"][2] = hx(b"usage: x\n       y\n")
        sc["expect"]["callers"]["a"]["stdout"] = '"path":"/x/a\ufffdb"\n'
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        sc["expect"]["callers"]["a"]["stdout"] = '"path":"/x/a\ufffdb"'
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("caller a: stdout", out)

    def test_kill_after_ms_and_exit_after_kill(self):
        sc = {"id": "k", "callers": [{"name": "s", "argv": ["sleep", "5"], "kill_after_ms": 300, "signal": "TERM"}],
              "expect": {"callers": {"s": {"killed": True, "exit_after_kill": 143}}}}
        t0 = time.time()
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertLess(time.time() - t0, 4)
        sc["callers"][0]["kill_after_ms"] = 3000
        sc["callers"][0]["argv"] = ["sleep", "0.1"]
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1)
        self.assertIn("caller s: was not killed (it ended first)", out)

    def stand_in_home(self):
        """A stand-in for a real home, outside every round's folder (never a real home): its
        .claude/settings.json and the state of the whole tree, to compare after."""
        h = os.path.join(self.d, "standin-home")
        os.makedirs(os.path.join(h, ".claude"))
        with open(os.path.join(h, ".claude", "settings.json"), "w") as f:
            f.write('{"keep": 1}\n')
        return h, self.tree(h)

    def tree(self, d):
        out = []
        for top, dirs, files in os.walk(d):
            for n in sorted(dirs + files):
                p = os.path.join(top, n)
                st = os.lstat(p)
                out.append((os.path.relpath(p, d), st.st_size, st.st_mtime_ns))
        return sorted(out)

    def test_home_rule_refuses_a_stand_in_home(self):
        """A scenario whose env (or a caller's) sets HOME, CLAUDE_CONFIG_DIR or
        a handoff root to a stand-in home outside the round's folder, or whose setup writes or
        runs there, is refused before anything starts (`refused by the home rule`), and the
        stand-in is left as it was. The same scenario with the round's own home passes."""
        self.home_rule_plants()

    def test_home_rule_refuses_a_stand_in_home_outside_the_sandbox(self):
        """The same plants where the helper starts outside the OS write sandbox (Linux, Windows:
        isolate.helper_in_sandbox False, so the runner's checks are the only layer, the tree
        checks over $TMP included): each is refused, and the stand-in is left as it was."""
        with mock.patch.object(isolate, "helper_in_sandbox", return_value=False):
            self.home_rule_plants()

    def home_rule_plants(self):
        h, before = self.stand_in_home()
        settings = os.path.join(h, ".claude", "settings.json")
        up = "../" * 40
        # the fake helper appends under the HOME it is given, as the helper's log rows go
        call = {"name": "a", "argv": ["home-append", ".claude/handoffs/.watch/x.jsonl", "{}"]}
        ok = {"id": "home-ok", "callers": [dict(call)], "expect": {"exit": 0}}
        code, out = self.run_sc(ok)
        self.assertEqual(code, 0, out)
        plants = [
            ("scenario env HOME", {"env": {"HOME": h}}),
            ("caller env HOME", {"callers": [dict(call, env={"HOME": h})]}),
            ("caller env CLAUDE_CONFIG_DIR", {"callers": [dict(call, env={"CLAUDE_CONFIG_DIR": os.path.join(h, ".claude")})]}),
            ("a handoff root", {"env": {"CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT": os.path.join(h, ".claude", "handoffs")}}),
            ("an argv write root", {"callers": [dict(call, argv=["home-append", "x.jsonl", "{}", "--root", os.path.join(h, ".claude")])]}),
            ("a setup write", {"setup": [{"write": os.path.join(h, ".claude", "settings.json"), "text": "{}"}]}),
            ("a setup mkdir", {"setup": [{"mkdir": os.path.join(h, ".claude", "x")}]}),
            ("a stub's pidfile", {"setup": [{"stub": "$TMP/bin/slow", "kind": "sleeper", "seconds": 1,
                                             "pidfile": os.path.join(h, ".claude", "pids")}]}),
            ("a setup run with that HOME", {"env": {"HOME": h}, "setup": [{"run": ["home-append", ".claude/r.jsonl", "{}"]}]}),
            # a stand-in's lock, open file and peek file, and a lock
            # through a link a setup run left in $TMP, lie in $TMP too; the stand-in (the runner's
            # own code, outside any sandbox) would truncate the lock and write its record there
            ("a stand-in's hold lock", {"callers": [dict(call), {"name": "holder", "hold": {"lock": settings}}]}),
            ("a stand-in's hold lock through a link", {"setup": [{"run": ["link", settings, "$TMP/lk"]}],
                                                       "callers": [dict(call), {"name": "holder", "hold": {"lock": "$TMP/lk"}}]}),
            ("a stand-in's open file", {"callers": [dict(call), {"name": "opener", "open": settings}]}),
            ("a peek's file", {"callers": [dict(call), {"name": "peeker", "peek": settings}]}),
            # review: STORE_RECORD_NOTE, a file the launcher makes in test mode
            # (every runner sets STORE_TEST_MODE=1), named relative to the call's cwd and spelled
            # past a text check (`/./`, `x/../`); and the same form for a value that is no write root
            ("a relative STORE_RECORD_NOTE", {"callers": [dict(call, env={"STORE_RECORD_NOTE": up + h.lstrip("/") + "/.claude/planted-note"})]}),
            ("a relative STORE_RECORD_NOTE with /./", {"callers": [dict(call, env={"STORE_RECORD_NOTE": up + h.lstrip("/") + "/./.claude/planted-note"})]}),
            ("a relative STORE_RECORD_NOTE with x/../", {"env": {"STORE_RECORD_NOTE": up + h.lstrip("/") + "/x/../.claude/planted-note"}}),
            ("an absolute STORE_RECORD_NOTE", {"env": {"STORE_RECORD_NOTE": os.path.join(h, ".claude", "planted-note")}}),
        ]
        for what, extra in plants:
            sc = dict(ok, id="home-plant", **extra)
            sc.setdefault("callers", ok["callers"])
            code, out = self.run_sc(sc)
            self.assertEqual(code, 1, what + ": " + out)
            self.assertRegex(out, r"FAIL home-plant .*refused by the home rule \(tools/lib/isolate\.py\): ", what)
            self.assertEqual(self.tree(h), before, what + ": the stand-in home changed")

    def test_io_files_are_out_of_a_calls_reach(self):
        """A call leaves the next call's stdin, stdout and stderr
        files (the runner's own, written outside any sandbox) a link to a stand-in home's
        settings.json; the next call's stdin text must not land there. The io files lie beside
        $TMP (on macOS out of the sandbox's reach: the links are denied) and each is a fresh name
        opened with O_EXCL (elsewhere a link put there first refuses the call)."""
        h, before = self.stand_in_home()
        settings = os.path.join(h, ".claude", "settings.json")
        sc = {"id": "io-link",
              "callers": [{"name": "a", "argv": ["link", settings] + ["$TMP/../io/2-1." + x for x in ("in", "out", "err")]},
                          {"name": "b", "after": "a", "argv": ["cat"], "stdin_text": "PLANTED-BY-TEST"}],
              "expect": {"exit": 0}}
        code, out = self.run_sc(sc)
        self.assertEqual(self.tree(h), before, "the stand-in home changed: " + out)
        if code:    # no sandbox here: the link went in, and the call that would write through it was refused
            self.assertRegex(out, r"refused by the home rule .*a call's io file \S+/io/2-1\.in was there before", out)
        # where the helper starts outside the sandbox (Linux, Windows) the link goes in, and the
        # O_EXCL open of the next call's io file refuses that call
        with mock.patch.object(isolate, "helper_in_sandbox", return_value=False):
            code, out = self.run_sc(sc)
        self.assertEqual(self.tree(h), before, "outside the sandbox: the stand-in home changed: " + out)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"refused by the home rule .*a call's io file \S+/io/2-1\.in was there before", out)

    @unittest.skipUnless(UNIX, "a link in place of a folder")
    def test_a_tmp_swapped_for_a_link_is_refused(self):
        """A setup run (code a scenario controls: an executable it wrote
        on its own path_prepend, here the fake's `swap`) empties $TMP, removes it and puts a link to
        a stand-in home in its place; every later check that reads $TMP's path would follow it.
        Where the helper runs in the OS write sandbox (macOS), its profile denies a write to $TMP's
        own entry, so the swap is refused and the round runs as it would. Where it runs outside
        (Linux, Windows: helper_in_sandbox False), the swap goes through and $TMP's pin (its
        identity when the round made it) refuses what follows: a setup write, a stand-in's hold,
        a helper call. The stand-in home is left as it was either way."""
        h, before = self.stand_in_home()
        call = {"name": "a", "argv": ["home-append", ".claude/handoffs/.watch/x.jsonl", "{}"]}
        swap = {"run": ["swap", "$TMP", h]}
        plants = [
            ("a setup write", {"setup": [swap, {"write": "$TMP/planted-setup-write.txt", "text": "planted"}],
                               "callers": [dict(call)]}),
            ("a stand-in's hold", {"setup": [swap], "callers": [{"name": "holder", "hold": {"lock": "$TMP/held.lock"}}, dict(call)]}),
            ("a helper call", {"setup": [swap], "callers": [dict(call)]}),
        ]
        for what, extra in plants:
            with self.subTest(what):
                sc = dict({"id": "swap-plant", "expect": {"exit": 0}}, **extra)
                if isolate.helper_in_sandbox():
                    code, out = self.run_sc(sc)
                    self.assertEqual(self.tree(h), before, what + ": the stand-in home changed: " + out)
                    self.assertEqual(code, 0, what + ": the sandbox let the setup run swap $TMP (or the round failed): " + out)
                with mock.patch.object(isolate, "helper_in_sandbox", return_value=False):
                    code, out = self.run_sc(sc)
                now, was = self.tree(h), before
                if now != was:    # the next plant starts from a fresh stand-in
                    shutil.rmtree(h)
                    h, before = self.stand_in_home()
                self.assertEqual(now, was, what + ", outside the sandbox: the stand-in home changed: " + out)
                self.assertEqual(code, 1, what + ": " + out)
                self.assertRegex(out, r"FAIL swap-plant .*refused by the home rule \(tools/lib/isolate\.py\): .*the work folder \S+/t "
                                      r"this run made is now a link", what)

    @unittest.skipUnless(UNIX, "a sleeper child")
    def test_a_pid_only_a_pidfile_names_is_not_killed(self):
        """A pidfile can name any process; the runner kills a pid it
        reads there only when it carries this run's mark (macOS: the round's sandbox; Linux: the
        run's mark in its environment), so a process the run did not start is named, not killed."""
        other = subprocess.Popen(["sleep", "30"])
        try:
            sc = {"id": "kill-any", "setup": [{"write": "$TMP/pids", "text": "{}\n".format(other.pid)}],
                  "callers": [{"name": "a", "argv": ["cat"]}],
                  "expect": {"exit": 0, "children_left": {"pidfile": "$TMP/pids", "grace_ms": 100}}}
            code, out = self.run_sc(sc)
            self.assertEqual(code, 0, out)
            self.assertIsNone(other.poll(), "the runner killed a process it did not start: " + out)
            self.assertIn("# left running: pid {}, named by a scenario's pidfile, carries no mark of this run: "
                          "not killed".format(other.pid), out)
        finally:
            other.kill()
            other.wait()

    def test_leftover_child_is_caught(self):
        """KILL leaves the fake's child (in its own group) running: no_children fails; TERM,
        which the fake passes on to the group, leaves none."""
        sc = {"id": "ch", "setup": [{"stub": "$TMP/bin/slow", "kind": "sleeper", "seconds": 20, "pidfile": "$TMP/pids"}],
              "callers": [{"name": "h", "argv": ["child", "$TMP/bin/slow"], "kill_when": {"file_nonempty": "$TMP/pids"}, "signal": "TERM"}],
              "expect": {"callers": {"h": {"killed": True, "exit_after_kill": 143}}, "no_children": {"pidfile": "$TMP/pids", "grace_ms": 1000}}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        sc["callers"][0]["signal"] = "KILL"
        sc["expect"]["callers"]["h"]["exit_after_kill"] = 137
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"no_children: child pid \d+ still runs 1000 ms after the helper ended")

    @unittest.skipUnless(UNIX, "process groups")
    def test_children_left(self):
        """children_left pins a child that outlives the helper (skills-run-int: a run with no
        process group): it passes when the child runs on and fails when something reaped it;
        the runner ends the child afterwards either way."""
        # the pidfile lies in the round's folder (the home rule: a stub's pidfile outside it is
        # refused); its pids are read as the round closes, before its folder goes
        pidfile = "$TMP/pids"
        sc = {"id": "cl", "setup": [{"stub": "$TMP/bin/slow", "kind": "sleeper", "seconds": 20, "pidfile": pidfile}],
              "callers": [{"name": "h", "argv": ["child-here", "$TMP/bin/slow"], "kill_when": {"file_nonempty": pidfile}, "signal": "TERM"}],
              "expect": {"callers": {"h": {"killed": True, "exit_after_kill": 143}}, "children_left": {"pidfile": pidfile, "grace_ms": 500}}}
        pids = []
        close = scenarios.Round.close

        def read_then_close(rd, keep):
            p = os.path.join(rd.tmp, "pids")
            if os.path.exists(p):
                with open(p) as f:
                    pids.extend(int(x) for x in f.read().split())
            close(rd, keep)

        with mock.patch.object(scenarios.Round, "close", read_then_close):
            code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertTrue(pids)
        deadline = time.time() + 5
        while time.time() < deadline and any(scenarios.alive(p) for p in pids):
            time.sleep(0.05)
        self.assertFalse([p for p in pids if scenarios.alive(p)], "the runner ends a child that children_left saw")
        sc["callers"][0]["argv"][0] = "child"       # the fake passes TERM on to the child's group
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"children_left: child pid \d+ ended within 500 ms of the helper: something reaped it")

    def test_kill_when_lock_holder(self):
        sc = {"id": "lh", "callers": [{"name": "h", "argv": ["hold", "$WATCH/l.lock"], "kill_when": {"lock_holder": "$WATCH/l.lock"}},
                                      {"name": "t", "argv": ["try-lock", "$WATCH/l.lock"], "after": "h"}],
              "setup": [{"mkdir": "$WATCH"}],
              "expect": {"callers": {"h": {"killed": True, "exit_after_kill": 137}, "t": {"stdout_re": "^free$", "max_ms": 2500}},
                         "files": [{"path": "$WATCH/l.lock", "contains": ['"pid"']}]}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertIn("1 kill_when hits", out)

    def test_stand_in_holder(self):
        """The stand-in locks (another flock fails), writes its record (its pid, the host, the
        start time in the scenario's zone, the record keys over them) and, killed, frees the
        lock at once."""
        sc = {"id": "si", "tz": "Etc/GMT-3", "setup": [{"mkdir": "$WATCH"}],
              "callers": [{"name": "holder", "hold": {"lock": "$WATCH/s.lock", "record": {"sid": "$SID", "actor": "x"}}, "kill_after_ms": 600},
                          {"name": "during", "argv": ["try-lock", "$WATCH/s.lock"], "start_ms": 100},
                          {"name": "later", "argv": ["try-lock", "$WATCH/s.lock"], "after": "holder"}],
              "expect": {"callers": {"holder": {"killed": True}, "during": {"stdout_re": "^held$"}, "later": {"stdout_re": "^free$"}},
                         "files": [{"path": "$WATCH/s.lock", "contains": ['"sid":"$SID"', '"actor":"x"', '"host":"$HOST"']}]}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        sc["callers"][0]["hold"]["record"] = False
        sc["expect"]["files"] = [{"path": "$WATCH/s.lock", "empty": True}]
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        sc["callers"][0]["hold"]["primitive"] = "none"
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("caller during: stdout b'free\\n' does not match '^held$'", out)

    def test_stand_in_lstart_zone(self):
        """pid_lstart is local time in the scenario's TZ, as the helper's ps reads it."""
        if not shutil.which("ps"):
            self.skipTest("no ps")
        a = scenarios.lstart_of(os.getpid(), "Etc/GMT-3")
        b = scenarios.lstart_of(os.getpid(), "Etc/GMT+5")
        self.assertRegex(a, r"^\w{3} \w{3} \d+ \d\d:\d\d:\d\d \d{4}$")
        ta = calendar.timegm(time.strptime(a, "%a %b %d %H:%M:%S %Y"))
        tb = calendar.timegm(time.strptime(b, "%a %b %d %H:%M:%S %Y"))
        self.assertEqual(round((ta - tb) / 3600), 8)

    def test_signals(self):
        """INT and HUP reach the call; a death by a signal reads as 128 + its number."""
        for sig, mode, code in (("HUP", "sleep", 129), ("INT", "sleep-dfl", 130)):
            sc = {"id": "sg", "callers": [{"name": "s", "argv": [mode, "5"], "kill_after_ms": 400, "signal": sig}],
                  "expect": {"callers": {"s": {"killed": True, "exit_after_kill": code, "stdout_re": "^started$", "max_ms": 3000}}}}
            rc, out = self.run_sc(sc)
            self.assertEqual(rc, 0, out)
        # after a kill the caller's own stdout_re is checked
        sc["expect"]["callers"]["s"]["stdout_re"] = "^done$"
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 1, out)
        self.assertIn("after the INT signal does not match '^done$'", out)

    def test_kill_tree(self):
        """kill_tree sends the signal to the call's process group: a child in that group dies too."""
        sc = {"id": "kt", "setup": [{"stub": "$TMP/bin/slow", "kind": "sleeper", "seconds": 20, "pidfile": "$TMP/pids"}],
              "callers": [{"name": "h", "argv": ["child-here", "$TMP/bin/slow"], "kill_when": {"file_nonempty": "$TMP/pids"},
                           "kill_tree": True}],
              "expect": {"callers": {"h": {"killed": True, "exit_after_kill": 137}}, "no_children": {"pidfile": "$TMP/pids", "grace_ms": 1000}}}
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 0, out)
        del sc["callers"][0]["kill_tree"]
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"no_children: child pid \d+ still runs")

    def test_kill_when_lock_record(self):
        """lock_record fires on the record's form, not its pid: impl null is a record without impl."""
        sc = {"id": "lr", "setup": [{"mkdir": "$WATCH"}],
              "callers": [{"name": "h", "argv": ["record", "$WATCH/l.lock", "{}"],
                           "kill_when": {"lock_record": {"file": "$WATCH/l.lock", "impl": None}}}],
              "expect": {"callers": {"h": {"killed": True}}}}
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 0, out)
        self.assertIn("1 kill_when hits", out)
        sc["callers"][0]["argv"][2] = '{"impl": "native-win"}'
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 1, out)
        # the FAIL line says why each try missed
        self.assertIn("kill_when did not land while the call ran, 5 times in 5 tries (5 with no matching record "
                      "while the call ran, 0 where the call had left the lock when the kill landed)", out)
        sc["callers"][0]["kill_when"]["lock_record"]["impl"] = "native-win"
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 0, out)

    def test_miss_detail(self):
        """The kill_when FAIL line's detail: both miss kinds, the kills' time and, for a Windows
        tree kill, how many processes each ended (one process would mean the
        kill never reached Perl below bash.exe)."""
        self.assertEqual(scenarios.miss_detail({"unseen": 2, "late": 13}, [3.0, 1.0, 2.0], [4, 5, 4]),
                         "2 with no matching record while the call ran, 13 where the call had left the lock when the "
                         "kill landed; the kill took 1.0/2.0/3.0 ms (min/median/max); it ended 4-5 processes")
        self.assertEqual(scenarios.miss_detail({"unseen": 5, "late": 0}, []),
                         "5 with no matching record while the call ran, 0 where the call had left the lock when the "
                         "kill landed")
        self.assertEqual(scenarios.miss_detail({"unseen": 0, "late": 3}, [], [4, -1, -1]),
                         "0 with no matching record while the call ran, 3 where the call had left the lock when the "
                         "kill landed; it ended 4-4 processes; 2 kill(s) fell back to taskkill /F /T (the in-process "
                         "tree kill could not run)")

    @unittest.skipUnless(UNIX, "a POSIX child stands in for the call")
    def test_kill_when_keeps_a_tree_watch_on_windows(self):
        """kill_when on Windows with an MSYS entry starts a replay_os.TreeWatch on the call's pid
        before it polls, hands it to send() on the hit (so the kill is the watch's end(), not a
        new listing) and closes it after; the call is caught inside with the watch's count."""
        import replay_os
        lock = os.path.join(self.d, "seq.lock")
        p = subprocess.Popen([sys.executable, "-c", "import json, sys, time\n"
                              "open(sys.argv[1], 'w').write(json.dumps({'pid': 7}))\ntime.sleep(30)\n", lock])
        self.addCleanup(p.kill)
        seen = []

        class Watch:
            def __init__(self, pid, **kw):
                seen.append(("new", pid))

            def start(self):
                seen.append("start")
                return self

            def end(self):
                seen.append("end")
                p.kill()
                return 3

            def close(self):
                seen.append("close")
        rd = scenarios.Round.__new__(scenarios.Round)
        rd.r, rd.values = mock.Mock(msys_entry=lambda h: True), {}
        call = scenarios.Call({"kill_when": {"lock_holder": lock}}, "h", 1, 1)
        call.proc, call.helper = p, "cmd=bash.exe x"
        with mock.patch.object(scenarios, "WINDOWS", True), mock.patch.object(replay_os, "TreeWatch", Watch):
            rd.kill_when(call, "lock_holder", lock)
        self.assertEqual(seen, [("new", p.pid), "start", "end", "close"])
        self.assertEqual((call.kill_caught, call.kill_procs, call.kill_miss), (True, 3, None))

    def test_windows_tree_kill_falls_back_to_taskkill(self):
        """send() on Windows: an in-process tree kill that raises anything (its ctypes calls have
        run on no PC yet), cannot list the processes, or leaves the root running falls back to
        `taskkill /F /T` and returns -1, so kill_when's thread lives on and the FAIL line says
        which path ran; a watch kept while polling is what ends the tree when there is one."""
        import replay_os

        class Proc:
            pid, alive = 4242, True

            def poll(self):
                return None if self.alive else 1

            def kill(self):
                self.alive = False
        runs = []
        with mock.patch.object(scenarios, "WINDOWS", True), \
                mock.patch.object(scenarios.subprocess, "run", lambda argv, **kw: runs.append(argv)):
            for boom in (ctypes_error(), TypeError("argtypes"), AttributeError("WinDLL")):
                def raise_it(pid, boom=boom):
                    raise boom
                runs.clear()
                with mock.patch.object(replay_os, "terminate_tree", raise_it):
                    self.assertEqual(scenarios.send(Proc(), "KILL", tree=True), -1, boom)
                self.assertEqual(runs, [["taskkill", "/F", "/T", "/PID", "4242"]])
            for n in (None, 0):
                runs.clear()
                with mock.patch.object(replay_os, "terminate_tree", lambda pid, n=n: n):
                    self.assertEqual(scenarios.send(Proc(), "KILL", tree=True), -1, n)
                self.assertEqual(len(runs), 1)
            runs.clear()
            watch = mock.Mock(end=lambda: 4)
            with mock.patch.object(replay_os, "terminate_tree", lambda pid: self.fail("the watch ends the tree")):
                self.assertEqual(scenarios.send(Proc(), "KILL", tree=True, watch=watch), 4)
            self.assertEqual(runs, [])

    def test_kill_when_error_is_a_runner_error(self):
        """An exception inside kill_when's thread (a runner bug, such as an untested Windows
        path) is the caller's `runner error` line, not a FAIL about an unkilled call."""
        sc = {"id": "ke", "setup": [{"mkdir": "$WATCH"}],
              "callers": [{"name": "h", "argv": ["record", "$WATCH/l.lock", "{}"],
                           "kill_when": {"lock_record": {"file": "$WATCH/l.lock", "impl": None}}}],
              "expect": {"callers": {"h": {"killed": True}}}}

        def boom(rd, call, sig, tree=False, watch=None):
            raise TypeError("planted")
        with mock.patch.object(scenarios.Round, "kill", boom):
            rc, out = self.run_sc(sc)
        self.assertEqual(rc, 1, out)
        self.assertIn("caller h: runner error kill_when: TypeError('planted')", out)

    def test_kill_when_late_kill(self):
        """A kill that lands after the call has left the lock (its record gone: a kill slower
        than the hold) is a miss of its own kind, with the kill's time."""
        sc = {"id": "lk", "setup": [{"mkdir": "$WATCH"}],
              "callers": [{"name": "h", "argv": ["record", "$WATCH/l.lock", "{}"],
                           "kill_when": {"lock_record": {"file": "$WATCH/l.lock", "impl": None}}}],
              "expect": {"callers": {"h": {"killed": True}}}}
        real = scenarios.Round.kill

        def slow(rd, call, sig, tree=False, watch=None):
            open(os.path.join(rd.values["WATCH"], "l.lock"), "w").close()    # the call clears its record first
            real(rd, call, sig, tree, watch)
        with mock.patch.object(scenarios.Round, "kill", slow):
            rc, out = self.run_sc(sc)
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"kill_when did not land while the call ran, 5 times in 5 tries \(0 with no matching "
                              r"record while the call ran, 5 where the call had left the lock when the kill landed; "
                              r"the kill took [0-9.]+/[0-9.]+/[0-9.]+ ms \(min/median/max\)\)")

    def test_peek_reads_the_holders_record(self):
        """A peek is a second process that reads the lock file while the stand-in holds it; a
        record of another pid (here a dead one, $DEAD_PID) fails record_of."""
        sc = {"id": "pk", "setup": [{"mkdir": "$WATCH"}],
              "callers": [{"name": "holder", "hold": {"lock": "$WATCH/s.lock", "record": {"actor": "x"}}},
                          {"name": "peek", "peek": "$WATCH/s.lock", "start_ms": 100}],
              "expect": {"exit": 3, "callers": {"peek": {"record_of": "holder"}}}}
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 0, out)
        sc["callers"][0]["hold"]["record"]["pid"] = "$DEAD_PID"
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"caller peek: read b'\{.*\"pid\":\d+.*, want the record of holder")

    def test_dead_pid(self):
        p = scenarios.dead_pid()
        self.assertFalse(scenarios.alive(p))

    def test_expect_on_and_report_delay(self):
        """expect_on.<this os> replaces expect; report_delay prints the delay from a kill to an end."""
        sc = {"id": "eo", "setup": [{"mkdir": "$WATCH"}],
              "callers": [{"name": "holder", "hold": {"lock": "$WATCH/s.lock"}, "kill_after_ms": 300},
                          {"name": "later", "argv": ["try-lock", "$WATCH/s.lock"], "after": "holder"}],
              "expect": {"exit": 1}, "expect_on": {scenarios.this_os(): {"callers": {"later": {"stdout_re": "^free$"}}}},
              "report_delay": {"from_kill": "holder", "to_end": "later"}}
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"later ends \d+/\d+/\d+ ms after the kill of holder \(min/median/max\)")

    @unittest.skipUnless(sys.platform.startswith("linux"), "Linux /proc")
    def test_linux_start_time(self):
        """On Linux the stand-in's start time is /proc field 22 plus btime (W-PROC-1), which is
        also what ps prints and what Perl's identity.pm reads since bfaccb3."""
        if not shutil.which("ps"):
            self.skipTest("no ps")
        self.assertEqual(scenarios.start_time_of(os.getpid(), "Etc/GMT-3"), scenarios.lstart_of(os.getpid(), "Etc/GMT-3"))

    def test_known_red(self):
        """A known_red scenario that fails the way its mark says (every failure line matches one of
        its `fails` patterns) is counted apart (exit 0), with every failure line printed; one that
        fails in another way too fails (a runner's or an environment's failure cannot hide behind
        the mark), and one that passes fails."""
        here = scenarios.this_os()
        mk = lambda why, *fails: {"why": why, "fails": list(fails) or [r"^caller c1: exit 0, want 1; "]}
        sc = {"id": "kr", "known_red": {here: mk("a planted reason")}, "callers": [{"argv": ["sleep", "0"]}],
              "expect": {"exit": 1}}
        # the mark holds for a Perl run only (no --helper, perl, or cmd= with --helper-kind perl;
        # no --helper-b)
        for helper, kind, helper_b, want in ((None, None, None, True), ("perl", None, None, True),
                                             ("cmd=/x", "perl", None, True),
                                             ("native", None, None, False), ("cmd=/x", None, None, False),
                                             ("cmd=/x", "native", None, False), (None, None, "native", False)):
            r = scenarios.Runner(Args([], helper, None, helper_b=helper_b, helper_kind=kind), REPO)
            self.assertEqual(r.known_red(sc), sc["known_red"][here] if want else None, (helper, kind, helper_b))
        # unix is macOS and Linux, as in runs_on and expect_on: Windows' MSYS Perl needs its own
        # mark; an OS's own mark only that OS
        r = scenarios.Runner(Args([], "cmd=/x", None, helper_kind="perl"), REPO)
        u, w, l = mk("u"), mk("w"), mk("l")
        for os_name, marks, want in (("windows", {"unix": u}, None), ("linux", {"unix": u}, u),
                                     ("darwin", {"unix": u}, u), ("darwin", {"windows": w}, None),
                                     ("windows", {"linux": l}, None), ("windows", {"windows": w, "unix": u}, w)):
            with mock.patch.object(scenarios, "this_os", lambda: os_name):
                self.assertEqual(r.known_red({"known_red": marks}), want, (os_name, marks))
        # the fake helper stands in for Perl here
        patch = mock.patch.object(scenarios.Runner, "known_red", lambda self, s: s["known_red"].get(here))
        patch.start()
        self.addCleanup(patch.stop)
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 0, out)
        self.assertIn("KNOWN RED kr: a planted reason (it fails as expected: round 1: caller c1: exit 0, want 1", out)
        self.assertIn("SCENARIOS: PASS (0 pass, 0 fail, 0 not run, 1 known red; helper cmd=", out)
        # every failure line is printed, each one matched by a pattern
        two = dict(sc, callers=[{"argv": ["sleep", "0"]}, {"name": "c2", "argv": ["say", "x", "e", "0"]}],
                   expect={"exit": 1, "callers": {"c2": {"exit": 0, "stderr_empty": False}}},
                   known_red={here: mk("two", r"^caller c1: exit 0, want 1; ", r"^caller c2: stdout ")})
        two["expect"]["callers"]["c2"]["stdout"] = "y\n"
        rc, out = self.run_sc(two)
        self.assertEqual(rc, 0, out)
        self.assertRegex(out, r"(?m)^KNOWN RED kr: two \(it fails as expected: round 1: caller c1: exit 0, want 1; .*\n"
                              r"     caller c2: stdout b'x\\n' is not 'y\\n'$")
        # a failure the mark does not name: FAIL, naming that line first, then every failure line
        other = dict(two, known_red={here: mk("only c1", r"^caller c1: exit 0, want 1; ")})
        rc, out = self.run_sc(other)
        self.assertEqual(rc, 1, out)
        self.assertRegex(out, r"(?m)^FAIL kr is marked known red on {} \(only c1\), but fails for another reason too: "
                              r"caller c2: stdout b'x\\n' is not 'y\\n'$".format(here))
        self.assertIn("     (every failure line) round 1: caller c1: exit 0, want 1; ", out)
        self.assertIn("     (every failure line) caller c2: stdout b'x\\n' is not 'y\\n'", out)
        # ... every one, past the 6 lines a FAIL prints without -v (a Windows run goes without it)
        many = dict(other, callers=[{"argv": ["sleep", "0"]}] + [{"name": "c" + str(i), "argv": ["say", "x", "e", "0"]}
                                                                  for i in range(2, 9)],
                    expect={"exit": 1, "callers": {"c" + str(i): {"exit": 0, "stdout": "y\n"} for i in range(2, 9)}})
        rc, out = self.run_sc(many)
        self.assertEqual(rc, 1, out)
        self.assertIn("     (not in the mark) caller c8: stdout b'x\\n' is not 'y\\n'", out)
        self.assertIn("     (every failure line) caller c8: stdout b'x\\n' is not 'y\\n'", out)
        sc["expect"]["exit"] = 0
        rc, out = self.run_sc(sc)
        self.assertEqual(rc, 1, out)
        self.assertIn("FAIL kr is marked known red on {} (a planted reason) but passes: drop the mark".format(here), out)

    def test_json_text_gets_escaped_values(self):
        """FX-08 (S2): a placeholder inside JSON text a helper reads (a caller's or a
        setup run's stdin_text, a setup file's text or lines) goes in JSON-escaped, so a Windows
        path with backslashes keeps the payload valid JSON; text that is not JSON gets the value
        as it is. On unix a plain path reads the same either way."""
        self.assertTrue(scenarios.is_json_text('{"cwd":"$TMP"}'))
        self.assertTrue(scenarios.is_json_text('{"a":1}\n\n{"b":"$TMP"}\n'))
        self.assertFalse(scenarios.is_json_text('#!/bin/sh\necho "$TMP"\n'))
        self.assertFalse(scenarios.is_json_text(""))
        v = {"TMP": "C:\\w\\t", "Q": 'a"b'}
        self.assertEqual(scenarios.subst_text('{"cwd":"$TMP","q":"$Q"}', v), '{"cwd":"C:\\\\w\\\\t","q":"a\\"b"}')
        self.assertEqual(json.loads(scenarios.subst_text('{"cwd":"$TMP/x"}', v))["cwd"], "C:\\w\\t/x")
        self.assertEqual(scenarios.subst_text('cwd=$TMP', v), "cwd=C:\\w\\t")
        self.assertEqual(scenarios.subst_text('{"cwd":"$TMP"}', {"TMP": "/tmp/x"}), '{"cwd":"/tmp/x"}')
        sc = {"id": "js", "vars": {"P": "C:\\Users\\x y"},
              "setup": [{"write": "$TMP/a.json", "text": '{"p":"$P"}'}, {"write": "$TMP/b.jsonl", "lines": ['{"p":"$P"}', "p=$P"]}],
              "callers": [{"name": "c", "argv": ["cat"], "stdin_text": '{"cwd":"$P"}'}],
              "expect": {"callers": {"c": {"stdout": '{"cwd":"C:\\\\Users\\\\x y"}'}},
                         "files": [{"path": "$TMP/a.json", "contains": ['{"p":"C:\\\\Users\\\\x y"}']},
                                   {"path": "$TMP/b.jsonl", "contains": ['{"p":"C:\\\\Users\\\\x y"}\np=C:\\Users\\x y\n']}]}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)

    def test_unread_payload_fails_the_round(self):
        """A hook that could not read its payload logs watch_error error_class payload under the
        sid unknown and exits 0: any such row fails the round (the S2 symptom would have shown at
        once), unless the scenario's rows check that file itself."""
        row = '{"ev":"watch_error","stage":"hook.Stop","error_class":"payload"}'
        sc = {"id": "pl", "callers": [{"argv": ["append", "$WATCH/unknown.classic.jsonl", row]}], "expect": {"exit": 0}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("FAIL pl round 1: rows $WATCH/unknown.classic.jsonl: 1 watch_error row with error_class payload "
                      "(stage hook.Stop): a hook could not read the payload it was sent", out)
        sc["expect"]["rows"] = [{"file": "$WATCH/unknown.classic.jsonl", "ev": "watch_error", "count": 1}]
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        other = {"id": "pk", "callers": [{"argv": ["append", "$WATCH/unknown.classic.jsonl", '{"ev":"watch_error","error_class":"io"}']}],
                 "expect": {"exit": 0}}
        code, out = self.run_sc(other)
        self.assertEqual(code, 0, out)

    def test_windows_path_prepend_and_env(self):
        """On Windows a scenario that puts a stub on PATH is NOT RUN (env() keeps the system PATH
        there, so the stub would never run: pf-git-optional-locks, S7), and a call's env
        keeps the runner's PROCESSOR_ARCHITECTURE and PROCESSOR_ARCHITEW6432 (TGT-1)."""
        sc = {"id": "pp", "path_prepend": ["$TMP/bin"], "callers": [{"argv": ["x"]}]}
        with mock.patch.object(scenarios, "WINDOWS", True), mock.patch.object(scenarios, "this_os", lambda: "windows"):
            self.assertRegex(scenarios.not_run_reason(sc, "cmd=bash.exe x", kind="perl"), r"^path_prepend: on Windows")
            self.assertIsNone(scenarios.not_run_reason(dict(sc, path_prepend=[]), "cmd=bash.exe x", kind="perl"))
            rd = scenarios.Round.__new__(scenarios.Round)
            rd.sc, rd.plugin, rd.tmp, rd.r = {}, None, "C:/t", mock.Mock(token="t")
            environ = {"PATH": "C:/w", "PROCESSOR_ARCHITECTURE": "AMD64", "PROCESSOR_ARCHITEW6432": "ARM64", "OTHER": "x"}
            with mock.patch.dict(os.environ, environ, clear=True):
                e = rd.env({}, {"HOME": "C:/t/home"}, "cmd=x")
        self.assertEqual((e["PROCESSOR_ARCHITECTURE"], e["PROCESSOR_ARCHITEW6432"]), ("AMD64", "ARM64"))
        self.assertNotIn("OTHER", e)

    def test_lock_holder_of_an_msys_entry(self):
        """FX-13 (S4): an MSYS entry's lock record holds Perl's MSYS $$, never Popen's
        Windows pid, so there lock_holder takes the first record with a pid and no impl and kills
        the whole tree; elsewhere it matches the call's own pid. msys_entry is a cmd= helper of
        kind perl on Windows only."""
        r = scenarios.Runner(Args([], "cmd=bash.exe x", None, helper_kind="perl"), REPO)
        self.assertFalse(r.msys_entry("cmd=bash.exe x"))
        with mock.patch.object(scenarios, "WINDOWS", True):
            self.assertTrue(r.msys_entry("cmd=bash.exe x"))
            self.assertFalse(r.msys_entry("perl"))
            self.assertFalse(scenarios.Runner(Args([], "cmd=x.exe", None, helper_kind="native"), REPO).msys_entry("cmd=x.exe"))
        # a record whose pid is not the call's: the pid match never lands ...
        sc = {"id": "mh", "callers": [{"name": "h", "argv": ["record", "$TMP/l", '{"pid": 1}'],
                                       "kill_when": {"lock_holder": "$TMP/l"}}],
              "expect": {"callers": {"h": {"killed": True}}}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)
        self.assertIn("kill_when did not land", out)
        # ... while the MSYS rule takes it, and kills the tree
        trees = []
        real = scenarios.send

        def send(proc, sig, tree=False, watch=None):
            trees.append(tree)
            real(proc, sig)
        with mock.patch.object(scenarios.Runner, "msys_entry", lambda self, h: True), mock.patch.object(scenarios, "send", send):
            code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertIn("kill_when hits", out)
        self.assertEqual(set(trees), {True})
        # a record with an impl is not the MSYS helper's
        sc["callers"][0]["argv"][2] = '{"pid": 1, "impl": "native-win"}'
        with mock.patch.object(scenarios.Runner, "msys_entry", lambda self, h: True):
            code, out = self.run_sc(sc)
        self.assertEqual(code, 1, out)

    @unittest.skipUnless(UNIX, "the MSYS argv script runs under /bin/bash here")
    def test_msys_entry_argv_goes_through_a_file(self):
        """FX-09 in the scenarios runner (append-interleave's --json, pf-unset-values'
        ${foo}, pf-trailing-newline's newline): when the program a call starts is an MSYS one
        (replay_os.msys_helper, as helper-replay decides, whatever --helper-kind says), its words
        that the runtime would parse again go NUL-separated through a file that its bash reads back
        and execs, for a caller and a setup run alike; words that pass the command line as they are
        keep it. The stand-in Git's bin/bash.exe launcher mangles its words as the runtime does when
        a native parent starts it (it drops double quotes and braces) and runs them as given only
        when it starts the file's reader, so a call that bypasses the file fails here."""
        import replay_os
        git = os.path.join(self.d, "git")
        ub, b = os.path.join(git, "usr", "bin"), os.path.join(git, "bin")
        os.makedirs(ub)
        os.makedirs(b)
        open(os.path.join(ub, replay_os.MSYS_DLL), "w").close()
        os.symlink("/bin/bash", os.path.join(ub, "bash.exe"))
        launcher = os.path.join(b, "bash.exe")
        with open(launcher, "w") as f:
            f.write('#!/bin/bash\n'
                    'case "$1" in *msys-argv.sh) exec /bin/bash "$@" ;; esac\n'
                    'a=(); for x in "$@"; do x=${x//\\"/}; x=${x//\\{/}; x=${x//\\}/}; a+=("$x"); done\n'
                    'exec /bin/bash "${a[@]}"\n')
        os.chmod(launcher, 0o755)
        shim = os.path.join(self.d, "shim")
        with open(shim, "w") as f:
            f.write('exec {} -I -B {} "$@"\n'.format(sys.executable, self.fake))
        helper = "cmd={} {}".format(launcher, shim)
        word = 'q"uote\'s * ${x} {a,b} \\back'
        sc = {"id": "ma", "setup": [{"run": ["append", "$TMP/n", word + "\nline"]}],
              "callers": [{"name": "c", "argv": ["say", word, "", "0"]}],
              "expect": {"stderr_empty": False, "callers": {"c": {"stdout": word + "\n", "stderr": "\n"}},
                         "files": [{"path": "$TMP/n", "contains": [word + "\nline"]}]}}
        real = scenarios.Round.start_argv
        real_mh = replay_os.msys_helper

        def run(kind, bypass=False):
            starts = []

            def spy(rd, h, argv, own, killed=False):
                out = real(rd, h, argv, own, killed)
                starts.append(out)
                return (argv, out[1]) if bypass else out
            with mock.patch.object(replay_os, "msys_helper", lambda h, w: real_mh(h, True)), \
                    mock.patch.object(scenarios.Round, "start_argv", spy):
                p = self.write(sc)
                out = io.StringIO()
                with contextlib.redirect_stdout(out):
                    code = scenarios.main(Args([p], helper, self.plugin, helper_kind=kind), REPO)
            return code, out.getvalue(), starts
        for kind in ("perl", "native", None):    # by the program, not by --helper-kind
            code, out, starts = run(kind)
            self.assertEqual(code, 0, (kind, out))
            self.assertEqual(len(starts), 2, kind)
            for argv, path in starts:
                self.assertEqual(argv[0], launcher)
                self.assertTrue(argv[1].endswith("/msys-argv.sh") and argv[2] == path, argv)
                self.assertFalse(os.path.exists(path), "the argv file is gone after the call")
        code, out, _ = run("perl", bypass=True)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^FAIL ma\b")
        rd = mock.Mock(base=self.d)
        plain = [launcher, shim, "save-copy", "--from", "C:\\t\\a.md", "--sid", "1-2"]
        with mock.patch.object(replay_os, "msys_helper", lambda h, w: real_mh(h, True)):
            self.assertEqual(real(rd, helper, plain, plain[2:], killed=True), (plain, None), "plain words keep the command line")
            # the runner's own words (a staged $STORE under a temp root with a blank) are not checked
            blank = [launcher, os.path.join(self.d, "a b", "shim"), "status"]
            self.assertEqual(real(rd, helper, blank, blank[2:]), (blank, None))
            with self.assertRaisesRegex(RuntimeError, r"^a killed caller's words would need the MSYS argv file"):
                real(rd, helper, plain[:2] + [word], [word], killed=True)
            self.assertEqual(real(rd, "cmd=C:/h/x-store.exe", ["C:/h/x-store.exe", word], [word]),
                             (["C:/h/x-store.exe", word], None), "not an MSYS program")
        self.assertEqual(real(rd, helper, plain[:2] + [word], [word]), (plain[:2] + [word], None), "unix")

    def test_unexpected_failures(self):
        """The first line's `round <n>: ` is not part of what a pattern sees; later lines are
        taken as they are; a line no pattern matches is returned."""
        mark = {"why": "w", "fails": [r"^caller a: ", r"^files \$TMP/x: "]}
        self.assertEqual(scenarios.unexpected_failures(mark, ["round 2: caller a: exit 0, want 64", "files $TMP/x: no file"]), [])
        self.assertEqual(scenarios.unexpected_failures(mark, ["round 1: caller b: exit 64, want 0", "caller a: x",
                                                              "round 1: caller a: y"]),
                         ["caller b: exit 64, want 0", "round 1: caller a: y"])
        self.assertEqual(scenarios.unexpected_failures(mark, ["round 1: kill_when did not land while the call ran"]),
                         ["kill_when did not land while the call ran"])

    def test_repo_known_red_marks(self):
        """Every known_red mark of the repo's scenarios has its expected failure lines (fails), so a
        mark never takes a failure it does not name; the two native-stand-in pid scenarios are
        known red under MSYS Perl on Windows only (S5 and S6), never on unix."""
        marks = {}
        for p, sc in scenarios.load(sorted(glob.glob(os.path.join(REPO, "tests", "scenarios", "*.json")))):
            for o, m in (sc.get("known_red") or {}).items():
                self.assertTrue(m["fails"], (sc["id"], o))
                marks.setdefault(sc["id"], set()).add(o)
        self.assertEqual(marks["lock-stale-start-time"], {"windows"})
        self.assertEqual(marks["lock-holder-live"], {"windows"})
        # the P-W7 probe record: a FAIL for good under MSYS Perl, marked on Windows only
        self.assertEqual(marks["lock-held-no-record"], {"windows"})
        # Perl-on-Windows marks for the roots-guard log_dir pair (R1) and the
        # W-FS-2 pair, each with the failure lines the PC printed; lock-holder-killed gets
        # no mark (pass or fail was a race there) but needs a helper that sees the hold
        pc = {"pf-watch-roots-guard-logdir": [
                  "round 1: files $TMP/wl/11111111-2222-4333-8444-555555555555.classic.jsonl: 0 found, want 1"],
              "pf-watch-roots-guard-no-fallback": [
                  "round 1: caller status: stdout b'st hook row: none\\nWatcher: shadow; alerts are shown here only (Stop "
                  "delivery waits for probe P-W2)\\nAlerts this session: 0 (critical 0, warn 0, info 0)\\nAlerts, last 7 "
                  "days: none\\nLast watcher row: none\\n' does not match '^Watcher: writes nothing \\\\(log_dir: "
                  "root-in-git\\\\)$'",
                  "files $WATCH/11111111-2222-4333-8444-555555555555.classic.jsonl: 0 found, want 1",
                  # Python writes b"..." when the bytes hold an apostrophe and no double quote
                  # (a change at the end of status's text, such as the release's H-1 work)
                  "caller status: stdout {!r} does not match '^Watcher: writes nothing \\\\(log_dir: "
                  "root-in-git\\\\)$'".format(b"Watcher: it's shadow\n")],
              "w-fs-2-foreign-reader": ["round 1: caller stop: ended after 187 ms, want at least 450 (it did not wait)"],
              # the same lines on every Windows run
              "lock-held-no-record": [
                  "round 1: caller save: exit 0, want 3; stdout b'VERDICT stale marker_line=1 sentinel_from_end=1\\nSaved "
                  "copy: ~/.claude/handoffs/work/general/compact/2026-10-21_14-05-12_11111111_c1-c10000.md\\n'",
                  "caller save: stdout b'VERDICT stale marker_line=1 sentinel_from_end=1\\nSaved copy: ~/.claude/handoffs/"
                  "work/general/compact/2026-10-21_14-05-12_11111111_c1-c10000.md\\n' does not match '^REFUSED: "
                  "lock-timeout$'",
                  "caller save: ended after 236 ms, want at least 4900 (it did not wait)",
                  "files $ROOT/work/general/compact/*.md: 1 found, want 0",
                  "rows $WATCH/11111111-2222-4333-8444-555555555555.classic.jsonl ev=copy {\"result\": "
                  "\"failed:lock-timeout\"}: 0 found, want 1"],
              "w-fs-2-replace-while-open": [
                  "round 1: files $WATCH/11111111-2222-4333-8444-555555555555/last-stop: does not contain "
                  "'2026-10-21T14:05:12.000+03:00'"]}
        by_id = {sc["id"]: sc for _, sc in scenarios.load(sorted(glob.glob(os.path.join(REPO, "tests", "scenarios", "*.json"))))}
        for sid, lines in pc.items():
            self.assertEqual(marks[sid], {"windows"}, sid)
            self.assertEqual(scenarios.unexpected_failures(by_id[sid]["known_red"]["windows"], lines), [], sid)
            self.assertNotIn("PF-14", json.dumps(by_id[sid]["known_red"]), "PF-14 is in Perl (perl_has): no mark names it")
        self.assertNotIn("lock-holder-killed", marks)
        self.assertEqual(by_id["lock-holder-killed"]["needs"], ["stand-in-hold"])
        self.assertTrue(pc["pf-watch-roots-guard-no-fallback"][-1].startswith('caller status: stdout b"'))

    def test_stand_in_hold_need_goes_with_lock_holder_live_mark(self):
        """lock-holder-killed's stand-in-hold need and lock-holder-live's windows mark have one
        cause (MSYS Perl sees neither the stand-in's LockFileEx hold, P-W7, nor its Windows pid,
        S6) and one end (R1's W-LOCK-4 (b) rule): when that lands, lock-holder-live's mark FAILs
        with "drop the mark", while a need has no such check, so lock-holder-killed would stay
        NOT RUN with no signal. This ties them: drop both or neither."""
        by_id = {sc["id"]: sc for _, sc in scenarios.load(sorted(glob.glob(os.path.join(REPO, "tests", "scenarios", "*.json"))))}
        live = "windows" in (by_id["lock-holder-live"].get("known_red") or {})
        killed = "stand-in-hold" in (by_id["lock-holder-killed"].get("needs") or [])
        self.assertEqual(live, killed, "lock-holder-live's windows mark (S6/P-W7) and lock-holder-killed's stand-in-hold "
                                       "need go together: once W-LOCK-4 (b) lets MSYS Perl see the hold, drop both")
        self.assertEqual([sid for sid, sc in by_id.items() if "stand-in-hold" in (sc.get("needs") or [])],
                         ["lock-holder-killed"], "a new stand-in-hold need gets its own tie here")

    def test_stage_overlay(self):
        """A stage_overlay file replaces its plugin file in the staged copy only."""
        with open(os.path.join(self.d, "over.txt"), "w") as f:
            f.write("planted\n")
        with open(os.path.join(self.plugin, "scripts", "note.txt"), "w") as f:
            f.write("real\n")
        sc = {"id": "ov", "stage_overlay": {"scripts/note.txt": "over.txt"},
              "callers": [{"argv": ["sleep", "0"]}],
              "expect": {"files": [{"path": "$PLUGIN/scripts/note.txt", "contains": ["planted"]}]}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        with open(os.path.join(self.plugin, "scripts", "note.txt")) as f:
            self.assertEqual(f.read(), "real\n")

    def test_native_caller_runs_the_native_cmd_helper(self):
        """needs native with a caller pinned to "helper": "native" (w-lock-4-native-meets-perl-record's
        form): NOT RUN under a cmd= helper of kind perl or of no kind; with kind native the caller
        runs the cmd= helper (the fake prints `done`), not the staged launcher (which prints nothing)."""
        sc = {"id": "nat", "needs": ["native"],
              "callers": [{"name": "c", "argv": ["sleep", "0"], "helper": "native"}],
              "expect": {"exit": 0, "callers": {"c": {"stdout_re": "^done$"}}}}
        for kw in ({}, {"helper_kind": "perl"}):
            code, out = self.run_sc(sc, **kw)
            self.assertEqual(code, 0, out)
            self.assertRegex(out, r"NOT RUN nat: needs a native helper", kw)
        code, out = self.run_sc(sc, helper_kind="native")
        self.assertEqual(code, 0, out)
        self.assertIn("PASS nat (1 round", out)
        self.assertIn("(kind native)", out)
        # the same caller with no native run helper falls back to the launcher with STORE_HELPER=native
        r = scenarios.Runner(Args([], "perl", self.plugin), REPO)
        call = mock.Mock(caller={"helper": "native"}, n=1)
        self.assertEqual(scenarios.Round.helper_of(mock.Mock(r=r), call), "native")
        r = scenarios.Runner(Args([], self.helper, self.plugin, helper_kind="native"), REPO)
        self.assertEqual(scenarios.Round.helper_of(mock.Mock(r=r), call), self.helper)

    def test_not_run_counts(self):
        sc = {"id": "nr", "runs_on": ["windows"] if UNIX else ["darwin"], "callers": [{"argv": ["sleep", "0"]}], "expect": {}}
        code, out = self.run_sc(sc)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"NOT RUN nr: runs on \w+ only")
        self.assertIn("SCENARIOS: PASS (0 pass, 0 fail, 1 not run", out)

    def test_temp_folders_removed(self):
        before = set(glob.glob(os.path.join(tempfile.gettempdir(), "scen-*")))
        code, out = self.run_sc({"id": "tf", "callers": [{"argv": ["sleep", "0"]}], "expect": {"exit": 1}})
        self.assertEqual(code, 1)
        self.assertEqual(set(glob.glob(os.path.join(tempfile.gettempdir(), "scen-*"))) - before, set())
        # --keep keeps the failing round only, not the passing rounds before it
        sc = {"id": "kp", "rounds": 3, "callers": [{"argv": ["append", "$TMP/n", "x"]}],
              "setup": [{"write": "$TMP/n", "text": ""}],
              "expect": {"files": [{"path": "$TMP/n", "lines": 1}]}}
        code, out = self.run_sc(sc, keep=True)
        self.assertEqual(code, 0, out)
        self.assertNotIn("# kept", out)
        sc["expect"]["files"][0]["lines"] = 2
        code, out = self.run_sc(sc, keep=True)
        self.assertEqual(code, 1, out)
        kept = [ln[len("# kept "):] for ln in out.splitlines() if ln.startswith("# kept ")]
        self.assertEqual(len(kept), 1, out)
        shutil.rmtree(kept[0])


class Rows(unittest.TestCase):
    def test_jsonl(self):
        d = tempfile.mkdtemp(prefix="test-scen-rows-")
        try:
            p = os.path.join(d, "x.jsonl")
            with open(p, "wb") as f:
                f.write(b'{"a":1}\n{"a":\n2}\n[1]\n{"b":2}')
            rows, bad = scenarios._jsonl(p)
            self.assertEqual(rows, [{"a": 1}, {"b": 2}])
            self.assertEqual(len(bad), 4, bad)
            self.assertTrue(any("no newline" in b for b in bad))
            self.assertTrue(any("line 4 is not a JSON object" in b for b in bad))
        finally:
            shutil.rmtree(d)

    def test_count_ok(self):
        self.assertIsNone(scenarios._count_ok({"count": 2}, 2))
        self.assertEqual(scenarios._count_ok({"min": 1, "max": 2}, 3), "3 found, want at most 2")
        self.assertEqual(scenarios._count_ok({"min": 1}, 0), "0 found, want at least 1")



class Cli(Base):
    """tools/helper-replay's own wiring of --helper-kind and --round (the unit tests above build
    Args directly, so a parse() that dropped either would pass them)."""
    TOOL = os.path.join(REPO, "tools", "helper-replay")

    def parse(self, argv):
        import importlib.machinery, importlib.util
        loader = importlib.machinery.SourceFileLoader("helper_replay_cli", self.TOOL)
        spec = importlib.util.spec_from_loader(loader.name, loader)
        mod = importlib.util.module_from_spec(spec)
        loader.exec_module(mod)
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            try:
                return mod.parse(argv), err.getvalue()
            except SystemExit as e:
                return e.code, err.getvalue()

    def test_parse(self):
        a, _ = self.parse(["--scenarios", "--helper", "cmd=x.exe", "--helper-kind", "native", "--round", "RW"])
        self.assertEqual((a.scenarios, a.helper, a.helper_kind, a.round), (True, "cmd=x.exe", "native", "RW"))
        a, _ = self.parse(["--scenarios", "--helper", "cmd=x.exe"])
        self.assertEqual((a.helper_kind, a.round), (None, None))
        for argv, want in ((["--scenarios", "--helper-kind", "rust"], "--helper-kind is perl or native"),
                           (["--scenarios", "--helper", "perl", "--helper-kind", "native"], "--helper-kind says what a cmd= helper runs"),
                           (["--scenarios", "--round", "5"], "--round is a round of the port")):
            code, err = self.parse(argv)
            self.assertEqual(code, 2, argv)
            self.assertIn(want, err)

    def run_cli(self, sc, *extra):
        r = subprocess.run([sys.executable, "-B", self.TOOL, "--scenarios", self.write(sc), "--helper", self.helper,
                            "--plugin", self.plugin] + list(extra), capture_output=True, text=True, timeout=120)
        return r.returncode, r.stdout + r.stderr

    def test_helper_kind_end_to_end(self):
        sc = {"id": "nat", "needs": ["native"],
              "callers": [{"name": "c", "argv": ["sleep", "0"], "helper": "native"}],
              "expect": {"exit": 0, "callers": {"c": {"stdout_re": "^done$"}}}}
        code, out = self.run_cli(sc, "--helper-kind", "native")
        self.assertEqual(code, 0, out)
        self.assertIn("PASS nat (1 round", out)
        self.assertRegex(out, r"SCENARIOS: PASS \(1 pass, 0 fail, 0 not run; helper cmd=.* \(kind native\)\)")
        for extra in ((), ("--helper-kind", "perl")):
            code, out = self.run_cli(sc, *extra)
            self.assertEqual(code, 0, out)
            self.assertIn("NOT RUN nat: needs a native helper", out)

    def test_round_end_to_end(self):
        sc = {"id": "ahead", "round": "RW", "callers": [{"argv": ["sleep", "0"]}], "expect": {"exit": 0}}
        code, out = self.run_cli(sc)
        self.assertEqual(code, 0, out)
        self.assertIn("NOT RUN ahead: written ahead for round RW", out)
        code, out = self.run_cli(sc, "--round", "RW")
        self.assertEqual(code, 0, out)
        self.assertIn("PASS ahead (1 round", out)


if __name__ == "__main__":
    unittest.main()
