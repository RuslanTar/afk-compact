"""Unit tests of the replay-tool fixes from the baseline Windows run (FX-03 to
FX-27; tests/windows/WINDOWS-PC-RUNBOOK.md) and the robustness item on the runner's pid:
tools/lib/replay_os.py, tools/lib/callrec.py, tools/lib/normalize.py and tools/helper-replay.

- FX-27: an MSYS helper's runtime is asked once per run: cygpath once for the mount prefixes
  (one retry, every failure counted), then each path is spelt in-process, by its longest prefix,
  else its drive's cygdrive root; a failed load spells /c/... and the NOTE says how many records
  that touched and how many had a value under the temp folder or the Git root.
- FX-03: an MSYS helper's device numbers (stat -c %d, once per volume) are what the restore's
  "dev:ino" rewrite, its info and the walk hold, so the helper's own dev:ino reads as the file's
  <ino:...> token and its stored one as unchanged; a native helper keeps Python's.
- FX-06, FX-07, FX-26 (the Windows rules): a queue_cmd without its exec bit is N/A for both
  helper kinds; a job whose program this machine's PATH lacks (V7 passed when recorded) is N/A;
  the W-PROC-4 `#!` rule and the stub and hidden-PATH rules are a native helper's only, and an
  MSYS helper's call gets the stub folders first or, hiding git, the runtime's usr/bin alone,
  set by the runtime's bash after Git's launcher put its own folders first (run for real here
  with a stand-in launcher that puts a folder holding a `git` first).
- FX-08: an argv or env value that is JSON text gets the W-PATH-1 values on Windows.
- FX-09: an MSYS helper's argv goes NUL-separated through a file its bash reads and execs (run
  for real here with /bin/bash and a Python stand-in for the program).
- FX-11: a call past the cap lists what still runs in its tree (grandchildren too), ends the
  tree and prints a TIMEOUT line, before any timing rule; under an MSYS helper on Windows it is
  replayed once more alone (the line says what that gave, which is what counts), elsewhere it is
  a FAIL.
- FX-12: $CCTMP is /tmp/claude-<MSYS uid> for an MSYS helper; with none (a native helper on
  Windows) a record that names it is N/A, not a replay error.
- FX-13: an MSYS helper's $RUNNER_PID is an MSYS stand-in's; a runner pid under 1000
  reads back as <runner-pid> where a pid stands (`pid:N@`, `pid-exit:N`), not as a whole word.
- FX-15: the plugin stage is padded so its MSYS spelling has the recorded length;
  padded() leaves no one-byte gap.
- FX-20 (its pre-state part): an MSYS helper's own state files name its HOME-derived roots in
  MSYS spelling; settings files and the stdin keep W-PATH-1.
Windows is stood in for by setting helper-replay's WINDOWS; nothing here runs Perl or git.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import contextlib, io, json, os, shutil, stat, subprocess, sys, tempfile, time, unittest
from unittest import mock

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import callrec  # noqa: E402
import normalize  # noqa: E402
import replay_os  # noqa: E402
from test_normalize_rules import Mem, act, fentry, rdiff, rec  # noqa: E402
from test_replay_reference import Disk  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402
from test_replay_windows import GOLDEN_ENV, dentry  # noqa: E402

RULES = normalize.load(os.path.join(HERE, "..", "..", "tests", "golden", "NORMALIZE.json"))
UNIX = os.name != "nt"


def fake_git(d, cygpath_body=None, stat_body=None, id_body=None, mount_body=None):
    """d/usr/bin with msys-2.0.dll and Python scripts standing in for cygpath.exe, stat.exe,
    id.exe and mount.exe (each logs its argv to <name>.log beside it); d/bin/bash.exe, Git's
    launcher. Returns usr/bin."""
    ub = os.path.join(d, "usr", "bin")
    os.makedirs(ub)
    os.makedirs(os.path.join(d, "bin"))
    open(os.path.join(ub, replay_os.MSYS_DLL), "w").close()
    open(os.path.join(d, "bin", "bash.exe"), "w").close()
    for name, body in (("cygpath.exe", cygpath_body), ("stat.exe", stat_body), ("id.exe", id_body),
                       ("mount.exe", mount_body)):
        if body is None:
            continue
        p = os.path.join(ub, name)
        with open(p, "w") as f:
            f.write("#!{}\nimport sys\nopen({!r}, 'a').write(repr(sys.argv[1:]) + '\\n')\n{}".format(
                sys.executable, p + ".log", body))
        os.chmod(p, 0o755)
    return ub


def calls(ub, name):
    try:
        with open(os.path.join(ub, name + ".log")) as f:
            return f.read().splitlines()
    except OSError:
        return []


# a cygpath with Git's mounts: C:/Git is /, C:/Users/o/Temp is /tmp (usertemp), drives cygdrive
CYGPATH = """
for p in sys.argv[2:]:
    l = p.lower()
    if l.startswith('c:/users/o/temp'):
        print('/tmp' + p[len('C:/Users/o/Temp'):])
    elif l.startswith('c:/git'):
        print(p[len('C:/Git'):] or '/')
    else:
        print('/' + p[0].lower() + p[2:])
"""


# `mount` as Git for Windows' mount.exe prints it (the Windows facts had C:/winkit/w/t on /tmp and
# C:/Program Files/Git on /), with a temp root and a Git root of another PC
MOUNTS = ["D:/k t/w/t on /tmp type ntfs (binary,noacl,posix=0,usertemp)",
          "D:/Git Root on / type ntfs (binary,noacl,auto)",
          "D:/Git Root/usr/bin on /bin type ntfs (binary,noacl,auto)",
          "D:/Git Root/usr/bin on /usr/bin type ntfs (binary,noacl,auto)",
          "C: on /c type ntfs (binary,noacl,posix=0,user,noumount,auto)",
          "D: on /d type ntfs (binary,noacl,posix=0,user,noumount,auto)"]


@unittest.skipUnless(UNIX, "Python scripts stand in for Git's MSYS programs")
class MsysRuntime(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="replay-msys-rt-")
        self.addCleanup(shutil.rmtree, self.d, True)
        env = mock.patch.dict(os.environ, {"TEMP": "C:\\Users\\o\\Temp", "TMP": "C:\\Users\\o\\Temp"})
        env.start()
        self.addCleanup(env.stop)

    def test_the_references_argument_paths(self):
        # the Perl reference beside a native helper: every drive path as Git Bash would hand it over,
        # tokens and other values as they are
        class Paths:
            def spell(self, paths):
                return {p: b"/c" + p[2:] for p in paths if p[1:3] == b":/"}
        got = replay_os.msys_argv_values({"TMP": b"C:/t/replay-1", "SID": b"1111", "N": None}, Paths())
        self.assertEqual(got, {"TMP": b"/c/t/replay-1", "SID": b"1111", "N": None})
        self.assertIsNone(replay_os.msys_argv_values({"SID": b"1111"}, Paths()))
        self.assertIsNone(replay_os.msys_argv_values({"TMP": b"C:/t"}, None))

    def test_cygpath_once_then_in_process(self):
        # FX-27: one cygpath call for the prefixes and their drive roots; every later spelling,
        # of any value, in-process, by the longest prefix, in any letter case
        ub = fake_git(self.d, CYGPATH)
        mp = replay_os.MsysPaths(ub)
        mp.load(["C:/Git", "C:\\Users\\o\\Temp\\replay-stage-1", "D:/w/r"])
        got = mp.spell([b"C:\\Users\\o\\Temp\\replay-ab\\home", b"c:/users/o/temp/replay-cd", b"C:/Git/usr/bin/x",
                        b"C:\\other\\y", b"D:/w/r/tmp/z", b"E:/e", b"$TMP", b"/tmp/x"])
        self.assertEqual(got, {b"C:\\Users\\o\\Temp\\replay-ab\\home": b"/tmp/replay-ab/home",
                               b"c:/users/o/temp/replay-cd": b"/tmp/replay-cd", b"C:/Git/usr/bin/x": b"/usr/bin/x",
                               b"C:\\other\\y": b"/c/other/y", b"D:/w/r/tmp/z": b"/d/w/r/tmp/z", b"E:/e": b"/e/e"})
        self.assertEqual(mp.spell([b"C:\\Users\\o\\Temp"]), {b"C:\\Users\\o\\Temp": b"/tmp"})
        self.assertEqual(len(calls(ub, "cygpath.exe")), 1, "asked once for the run")
        self.assertIsNone(mp.note())
        # the cygdrive root is cygpath's answer, not a guess (a cygdrive prefix of /mnt)
        ub2 = fake_git(os.path.join(self.d, "g2"), "for p in sys.argv[2:]:\n    print('/mnt/' + p[0].lower() + p[2:])\n")
        mp2 = replay_os.MsysPaths(ub2)
        self.assertEqual(mp2.spell([b"C:\\x\\y"]), {b"C:\\x\\y": b"/mnt/c/x/y"})

    def test_a_failed_load_retries_then_falls_back_and_counts(self):
        # one retry: a cygpath that fails once and then answers loads; one that never answers
        # leaves the cygdrive form, and the NOTE counts the records and the risky ones
        once = os.path.join(self.d, "once")
        ub = fake_git(os.path.join(self.d, "g1"), "import os\nif not os.path.exists({!r}):\n    open({!r}, 'w').close()\n"
                      "    sys.exit(3)\n".format(once, once) + CYGPATH)
        mp = replay_os.MsysPaths(ub)
        self.assertEqual(mp.spell([b"C:/Users/o/Temp/r"]), {b"C:/Users/o/Temp/r": b"/tmp/r"})
        self.assertEqual((len(mp.failures), mp.lost), (1, 0))
        self.assertRegex(mp.note(), r"^NOTE: 1 attempt of an MSYS call failed, 0 calls after their retry too")
        bad = replay_os.MsysPaths(fake_git(os.path.join(self.d, "g2"), "sys.exit(1)\n"))
        self.assertEqual(bad.spell([b"C:\\Users\\o\\Temp\\r", b"C:\\elsewhere"], count=True),
                         {b"C:\\Users\\o\\Temp\\r": b"/c/Users/o/Temp/r", b"C:\\elsewhere": b"/c/elsewhere"})
        bad.spell([b"C:\\elsewhere\\2"], count=True)
        # a second ask for a record already counted (its state roots, the plugin stage) is not
        bad.spell([b"C:\\Users\\o\\Temp\\r"])
        self.assertEqual((bad.lost, len(bad.failures), bad.fallback, bad.risky), (1, 2, 2, 1))
        self.assertRegex(bad.note(), r"^NOTE: 2 attempts of an MSYS call failed, 1 call after their retry too \(last: "
                                     r".*exited 1\); cygpath gave no mount prefixes, so 2 records spelt their path values "
                                     r"in the /<drive>/ form only, 1 of them")
        # an answer of the wrong length is no answer
        short = replay_os.MsysPaths(fake_git(os.path.join(self.d, "g3"), "print('/tmp')\n"))
        short.load(["C:/a", "C:/b"])
        self.assertFalse(short.loaded)
        self.assertIn("answered 1 lines", short.why)

    def test_dev_of_once_per_volume(self):
        # FX-03: the runtime's device number of a volume, asked once per Python st_dev; Python's
        # own when stat cannot answer
        ub = fake_git(self.d, CYGPATH, stat_body="print(305419896)\n")
        mp = replay_os.MsysPaths(ub)
        self.assertEqual(mp.dev_of(16777232, "C:\\Users\\o\\Temp\\a"), 305419896)
        self.assertEqual(mp.dev_of(16777232, "C:\\Users\\o\\Temp\\b"), 305419896)
        self.assertEqual(calls(ub, "stat.exe"), ["['-c', '%d', 'C:/Users/o/Temp/a']"])
        bad = replay_os.MsysPaths(fake_git(os.path.join(self.d, "g2"), CYGPATH, stat_body="sys.exit(1)\n"))
        self.assertEqual(bad.dev_of(7, "C:/x"), 7)
        self.assertEqual(bad.dev_of(7, "C:/x/y"), 7)
        self.assertEqual(bad.lost, 1)
        # the NOTE names the failed lookup: that run's dev:ino rows are not evidence
        self.assertEqual(bad.dev_failed, ["C:/x"])
        self.assertIn("device number of 1 volume could not be read (stat -c %d on C:/x)", bad.note())
        self.assertIn("dev:ino rows are not evidence", bad.note())
        # a stat that answers no number fails the same way, though no attempt failed
        odd = replay_os.MsysPaths(fake_git(os.path.join(self.d, "g3"), CYGPATH, stat_body="print('?')\n"))
        self.assertEqual(odd.dev_of(9, "D:\\v"), 9)
        self.assertEqual(odd.failures, [])
        self.assertIn("stat -c %d on D:/v", odd.note() or "")

    def test_longest_prefix_first(self):
        # a mount inside another (C:/Users/o/Temp/m is /m, under the /tmp mount): the longer
        # one spells what lies below it, whatever order cygpath answered in
        body = "for p in sys.argv[2:]:\n    l = p.lower()\n    print('/m' + p[len('C:/Users/o/Temp/m'):] if " \
               "l.startswith('c:/users/o/temp/m') else '/tmp' + p[len('C:/Users/o/Temp'):] if " \
               "l.startswith('c:/users/o/temp') else '/' + p[0].lower() + p[2:])\n"
        mp = replay_os.MsysPaths(fake_git(self.d, body))
        mp.load(["C:/Users/o/Temp/m"])
        self.assertEqual(mp.spell([b"C:/Users/o/Temp/m/x", b"C:/Users/o/Temp/n"]),
                         {b"C:/Users/o/Temp/m/x": b"/m/x", b"C:/Users/o/Temp/n": b"/tmp/n"})

    def test_mount_table_once(self):
        # the runtime's mount table, read once from Git's own mount.exe (the lines the
        # kit's facts record; here a temp root and a Git root that are not the kit's C:/winkit),
        # maps an MSYS program's POSIX path back: the longest mount point first, a part at a time,
        # the cygdrive form before the root mount
        ub = fake_git(self.d, CYGPATH, mount_body="print('\\n'.join({!r}))\n".format(MOUNTS))
        mp = replay_os.MsysPaths(ub)
        got = {p: mp.windows_path(p) for p in ("/tmp/scen-1/t/w.zip", "/tmp", "/TMP/x", "/tmpx/a", "/c/x/y.zip",
                                                "/c", "/e/x", "/usr/bin/perl", "/bin/sh", "/", "C:/x", "//srv/s", "x")}
        self.assertEqual(got, {"/tmp/scen-1/t/w.zip": "D:/k t/w/t/scen-1/t/w.zip", "/tmp": "D:/k t/w/t",
                               "/TMP/x": "D:/k t/w/t/x", "/tmpx/a": "D:/Git Root/tmpx/a", "/c/x/y.zip": "C:/x/y.zip",
                               "/c": "C:/", "/e/x": "E:/x", "/usr/bin/perl": "D:/Git Root/usr/bin/perl",
                               "/bin/sh": "D:/Git Root/usr/bin/sh", "/": "D:/Git Root", "C:/x": None,
                               "//srv/s": None, "x": None})
        self.assertEqual(calls(ub, "mount.exe"), ["[]"], "asked once for the run")
        self.assertEqual(replay_os.parse_mounts(MOUNTS + ["not a mount line", "C:\\w on /w type ntfs (binary)"])[:2],
                         [("/usr/bin", "D:/Git Root/usr/bin"), ("/tmp", "D:/k t/w/t")])
        # a mount.exe that does not answer leaves no table: the cygdrive form alone, the failure kept
        bad = replay_os.MsysPaths(fake_git(os.path.join(self.d, "g2"), CYGPATH, mount_body="sys.exit(1)\n"))
        self.assertEqual((bad.windows_path("/tmp/x"), bad.windows_path("/c/x")), (None, "C:/x"))
        self.assertEqual((bad.mounts(), bad.lost), ([], 1))
        self.assertIn("exited 1", bad.why)

    def test_a_failed_uid_is_noted(self):
        mp = replay_os.MsysPaths(fake_git(self.d, CYGPATH, id_body="sys.exit(2)\n"))
        self.assertIsNone(mp.uid())
        self.assertIn("MSYS uid could not be read (id -u), so $CCTMP has no value", mp.note())

    def test_uid(self):
        # FX-12: /tmp/claude-<MSYS uid>, the Perl helper's layout path under msys
        ub = fake_git(self.d, CYGPATH, id_body="print(197609)\n")
        mp = replay_os.MsysPaths(ub)
        self.assertEqual((mp.uid(), mp.uid()), (197609, 197609))
        self.assertEqual(len(calls(ub, "id.exe")), 1)
        self.assertEqual(callrec.cc_tmp(197609), b"/tmp/claude-197609")
        self.assertIsNone(replay_os.MsysPaths(fake_git(os.path.join(self.d, "g2"), CYGPATH)).uid())
        with mock.patch.object(callrec.os, "name", "nt"):
            self.assertIsNone(callrec.cc_tmp())


class WindowsRules(unittest.TestCase):
    def setUp(self):
        self.disk = Mem()

    def record(self, pre=(), env=None, call=("status",), stdout=b"", post=()):
        r = rec(self.disk, call=call, pre=[dentry("$TMP"), dentry("$HOME")] + list(pre), stdout=stdout,
                env=dict(GOLDEN_ENV, **(env or {})), post=post)
        r["vars"] = {"HOME": "$TMP/home"}
        return r

    def queue(self, mode, where="$TMP/home/.claude/settings.json"):
        settings = json.dumps({"pluginConfigs": {"x@m": {"options": {"queue_cmd": "$TMP/bin/q"}}}}).encode()
        return [fentry(self.disk, where, settings), fentry(self.disk, "$TMP/bin/q", b"#!/bin/sh\nexit 0\n", mode),
                fentry(self.disk, "$TMP/trace-1.log", b"")]

    def test_noexec_queue_cmd(self):
        # FX-06: the configured queue_cmd is a stub without its exec bit: N/A under either helper
        for mode in ("0644", "0600"):
            for msys in (False, True):
                why = replay_os.windows_rules(self.record(self.queue(mode)), self.disk, True, msys=msys, path="")
                self.assertIn("without its owner's exec bit ({})".format(mode), why or "", (mode, msys))
        self.assertIsNone(replay_os.windows_rules(self.record(self.queue("0755")), self.disk, True, msys=True, path=""))
        # a stage record that copied an earlier queue_cmd is not where it is configured
        self.assertIsNone(replay_os.noexec_queue_cmd(self.record(self.queue("0644", "$ROOT/b/.staging/s/settings.json")),
                                                     self.disk))

    def test_the_hash_bang_rule_is_the_native_helpers(self):
        # FX-26: CreateProcess cannot start a #! queue_cmd, the MSYS runtime does
        r = self.record(self.queue("0755"))
        r["post"]["changed"] = [fentry(self.disk, "$TMP/trace-1.log", b"queue_cmd\n")]
        self.assertIn("W-PROC-4", replay_os.windows_rules(r, self.disk, True, msys=False, path=""))
        self.assertIsNone(replay_os.windows_rules(r, self.disk, True, msys=True, path=""))

    def test_path_rules_and_the_msys_call_path(self):
        # FX-26: the case's stub folder and a PATH that hides git have an MSYS form; another
        # folder has none for either kind
        stub, hidden, other = (self.record(env={"PATH": p}) for p in ("$TMP/bin:/usr/bin:/bin", "/bin:/sbin",
                                                                       "/opt/homebrew/bin:/usr/bin"))
        for r, native in ((stub, "own programs first"), (hidden, "leaves out /usr/bin"), (other, "names /opt/homebrew/bin")):
            self.assertIn(native, replay_os.windows_path_rule(r, True, msys=False))
        self.assertIsNone(replay_os.windows_path_rule(stub, True, msys=True))
        self.assertIsNone(replay_os.windows_path_rule(hidden, True, msys=True))
        self.assertIn("names /opt/homebrew/bin", replay_os.windows_path_rule(other, True, msys=True))
        dec = lambda t: t.replace("$TMP", "C:/T/replay-1")
        self.assertEqual(replay_os.msys_call_path(stub, dec, "C:\\Git\\cmd;C:\\Windows", "C:/Git/usr/bin"),
                         "C:\\T\\replay-1\\bin;C:\\Git\\cmd;C:\\Windows")
        self.assertEqual(replay_os.msys_call_path(hidden, dec, "C:\\Git\\cmd;C:\\Windows", "C:/Git/usr/bin"),
                         "C:\\Git\\usr\\bin", "no git: the runtime's own folder alone")
        self.assertEqual(replay_os.msys_call_path(self.record(), dec, "C:\\Git\\cmd", "C:/Git/usr/bin"), "C:\\Git\\cmd")
        r = self.record()
        del r["env"]["PATH"]
        self.assertEqual(replay_os.msys_call_path(r, dec, "here", "C:/Git/usr/bin"), "here")
        # the same PATH, as the runtime's bash sets it after Git's launcher (msys_argv's file)
        sp = lambda w: "/tmp" + w[len("C:/T"):] if w.startswith("C:/T") else replay_os.cygdrive_spelling(w)
        dec2 = lambda t: t.replace("$TMP", "C:\\T\\replay-1")
        two = self.record(env={"PATH": "$TMP/bin:$TMP/slowbin:/usr/bin:/bin"})
        self.assertEqual(replay_os.msys_path_word(stub, dec2, "C:/Git/usr/bin", sp), "+/tmp/replay-1/bin")
        self.assertEqual(replay_os.msys_path_word(two, dec2, "C:/Git/usr/bin", sp), "+/tmp/replay-1/bin:/tmp/replay-1/slowbin")
        self.assertEqual(replay_os.msys_path_word(hidden, dec2, "C:\\Git\\usr\\bin", sp), "=/c/Git/usr/bin")
        self.assertEqual(replay_os.msys_path_word(self.record(env={"PATH": "$TMP/bin:/bin"}), dec2, "C:/Git/usr/bin", sp),
                         "=/tmp/replay-1/bin:/c/Git/usr/bin")
        self.assertIsNone(replay_os.msys_path_word(hidden, dec2, None, sp), "no runtime folder to name")
        self.assertEqual(replay_os.msys_path_word(self.record(), dec2, None, sp), "", "the plain system PATH: as it is")
        self.assertEqual(replay_os.msys_path_word(r, dec2, None, sp), "")
        self.assertEqual(replay_os.cygdrive_spelling("d:\\x\\y"), "/d/x/y")

    def heal(self, item, command, v7="pass"):
        jobs = json.dumps({"ev": "job", "task_id": item, "command": command, "cwd": "$TMP/repo"}).encode() + b"\n"
        other = json.dumps({"ev": "job", "task_id": "zz", "command": "make all"}).encode() + b"\n"
        out = "signal: V6 no-effect pass (x)\nsignal: V7 runnable {} (cwd and command found)\n".format(v7).encode()
        return self.record([fentry(self.disk, "$TMP/home/.claude/handoffs/.watch/$SID/jobs.jsonl", other + jobs)],
                           call=("heal-check", "--origin", "$SID", "--item", item), stdout=out)

    def test_a_job_program_this_machine_lacks(self):
        # FX-07: AT-PR-RA-prod-cases' `make test` jobs: V7 passed on the recording host, and
        # this PC's PATH has no make
        here = tempfile.mkdtemp(prefix="replay-path-")
        self.addCleanup(shutil.rmtree, here, True)
        tool = os.path.join(here, "lsx")
        with open(tool, "w") as f:
            f.write("#!/bin/sh\n")
        os.chmod(tool, 0o755)
        why = replay_os.windows_rules(self.heal("k8", "make test; echo \"__exit $?\""), self.disk, True, path=here)
        self.assertEqual(why, "its job k8 runs make, which the recording host had (V7 runnable passed) and this "
                              "machine's PATH has none of")
        self.assertIn("runs make", replay_os.windows_rules(self.heal("k9", "FOO=1 'make' test"), self.disk, True,
                                                           msys=True, path=here))
        for r in (self.heal("k7", "lsx -la app", "pass"),         # found here
                  self.heal("k8", "make test", "fail"),            # not found on the recording host either
                  self.heal("k8", "cd x && make", "pass"),         # a builtin first
                  self.heal("k8", "$TMP/bin/make test", "pass"),   # a path: looked up by itself
                  self.heal("k1", "make test", "pass")):           # another job than the one verified
            if r["call"][-1] == "k1":
                r["call"][-1] = "nope"
            self.assertIsNone(replay_os.missing_job_program(r, self.disk, here), r["call"])
        self.assertEqual(replay_os.job_first_word("A=1 B=2 \"make\" x"), "make")
        # a program in the case's own program folder (a pre-state file there) is found there
        r = self.heal("k8", "make test")
        r["env"]["PATH"] = "$TMP/bin:/usr/bin:/bin"
        self.assertIn("runs make", replay_os.missing_job_program(r, self.disk, here))
        r["pre"].append(fentry(self.disk, "$TMP/bin/make", b"#!/bin/sh\n", "0755"))
        self.assertIsNone(replay_os.missing_job_program(r, self.disk, here))


class Padding(unittest.TestCase):
    def test_no_one_byte_gap(self):
        # the plugin path (and $TMP) moves one byte per digit of the recording
        # runner's pid (run.pl's store-h-<pid>-<hex>); a one-byte gap was left unpadded
        hr = load_replay()
        base = "/x/replay-stage-abcd/stage"
        for gap in range(0, 420):
            want = len(base) + len("/plugin") + gap
            got = hr.padded(base, want, "plugin", grow=True)
            self.assertEqual(len(got), want, gap)
            self.assertTrue(got.endswith("/plugin"))
        self.assertEqual(hr.padded(base, len(base) + 202), base + "/" + "p" * 199 + "/p")
        self.assertEqual(hr.padded(base, len(base) + 1), base, "without grow a one-byte gap is the caller's")

    def test_temp_root_takes_a_one_byte_gap(self):
        hr = load_replay()
        d = os.path.realpath(tempfile.mkdtemp(prefix="replay-pad-"))
        self.addCleanup(shutil.rmtree, d, True)
        for name in (None, "c7"):
            for extra in (0, 1, 2, 3):
                want = len(os.path.join(d, "replay-" + "x" * 8)) + (len("/" + name) if name else 0) + extra
                base, path = hr.temp_root(want, "t", under=d, name=name)
                self.assertEqual(len(path), want, (name, extra))
                if name:
                    self.assertTrue(path.endswith("/c7"), path)
                hr.remove_tree(base)

    def test_the_plugin_stage_takes_a_one_byte_gap(self):
        # the Replayer's own call of padded (grow=True): $PLUGIN gets the recorded length for a
        # gap of 0 to 3 bytes past the bare stage path
        hr = load_replay()
        stage_len = len(os.fsencode(os.path.realpath(tempfile.gettempdir()))) + len("/replay-stage-") + 8 + len("/stage/plugin")
        for gap in (0, 1, 2, 3):
            rp = hr.Replayer(hr.parse(["--helper", "cmd=/nonexistent/store"]), plugin_len=stage_len + gap)
            try:
                self.assertEqual(len(os.fsencode(rp.plugin)), stage_len + gap, gap)
            finally:
                rp.close()


class Normalize(unittest.TestCase):
    def test_a_small_runner_pid_reads_back_where_a_pid_stands(self):
        # FX-13: a recording whose runner had a short pid (517 here, a wrapped counter), or an MSYS
        # stand-in with a small pid: HT-WA-03's wait lines name it
        sa, sb = Mem(), Mem()
        a = rec(sa, runner={"pid": 517}, stdout=b"wait: ended pid:517@1 (reused)\nwait: done pid-exit:517 after 0s\n"
                                                b"trace-517.log B-517.md\n")
        self.assertEqual(rdiff(a, sa, act(sb, stdout=b"wait: ended pid:31@1 (reused)\nwait: done pid-exit:31 after 0s\n"
                                                b"trace-517.log B-517.md\n", runner={"pid": 31}), sb), [])
        # a small number elsewhere stays a number on both sides
        c = act(sb, stdout=b"wait: ended pid:31@1 (reused)\nwait: done pid-exit:31 after 0s\ntrace-31.log B-517.md\n",
                runner={"pid": 31})
        self.assertNotEqual(rdiff(a, sa, c, sb), [])
        self.assertNotEqual(rdiff(a, sa, act(sb, stdout=b"wait: ended pid:32@1 (reused)\nwait: done pid-exit:31 after 0s\n"
                                                 b"trace-517.log B-517.md\n", runner={"pid": 31}), sb), [])
        # `pid=` too (a key=value row)
        sa, sb = Mem(), Mem()
        a = rec(sa, runner={"pid": 517}, stdout=b"holder pid=517 alive\n")
        self.assertEqual(rdiff(a, sa, act(sb, stdout=b"holder pid=31 alive\n", runner={"pid": 31}), sb), [])
        # but not where `pid:` ends a longer word (ppid:, a_pid=): another number there
        for line in (b"ppid:{} x\n", b"a_pid={} x\n", b"my-pid:{} x\n"):
            sa, sb = Mem(), Mem()
            a = rec(sa, runner={"pid": 517}, stdout=line.replace(b"{}", b"517"))
            self.assertNotEqual(rdiff(a, sa, act(sb, stdout=line.replace(b"{}", b"31"), runner={"pid": 31}), sb), [], line)


class TreeKill(unittest.TestCase):
    def test_tree_leaves_first(self):
        # the in-process tree kill ends what lies below the entry, leaves first;
        # a process older than the pid its ppid now names is no child of it (a reused pid), and
        # one that has ended or cannot be opened is left out with what is below it
        rows = [(10, 1, "bash.exe"), (11, 10, "bash.exe"), (12, 10, "old.exe"), (13, 11, "perl.exe"),
                (14, 99, "other.exe"), (15, 10, "gone.exe"), (16, 15, "below-gone.exe"), (17, 17, "idle")]
        created = {10: 5, 11: 6, 12: 1, 13: 7, 14: 8, 16: 9, 17: 0}.get
        self.assertEqual(replay_os.tree_leaves_first(rows, 10, created), [13, 11, 10])
        self.assertEqual(replay_os.tree_leaves_first(rows, 15, created), [], "an ended root: nothing")
        self.assertEqual(replay_os.tree_leaves_first(rows, 17, created), [17], "a pid that names itself")

    def test_tree_watch(self):
        # the review's long-term form: while kill_when polls, the tree below the
        # entry stays listed with open handles, so the kill after a hit is TerminateProcess on
        # those handles, the deepest first, before any new listing; the sweep after it ends a
        # child started since the last listing; every handle is closed at the end
        class Api:
            def __init__(self):
                self.rows_now = [(10, 1, "bash.exe"), (11, 10, "bash.exe"), (13, 11, "perl.exe"), (14, 99, "x")]
                self.calls, self.closed = [], []

            def rows(self):
                self.calls.append("rows")
                return list(self.rows_now)

            def open(self, pid):
                return None if pid == 14 else "h{}".format(pid)

            def created(self, h):
                return int(h[1:])

            def terminate(self, h):
                self.calls.append("end " + h)

            def close(self, h):
                self.closed.append(h)
        api = Api()
        w = replay_os.TreeWatch(10, api=api)
        self.assertTrue(w.refresh())
        self.assertEqual(w.order, [13, 11, 10])
        api.rows_now.append((15, 13, "child.exe"))    # started after the last listing
        api.calls.clear()
        self.assertEqual(w.end(), 4)
        self.assertEqual(api.calls[:4], ["end h13", "end h11", "end h10", "rows"],
                         "the listed tree ends before anything is listed again")
        self.assertIn("end h15", api.calls)
        w.close()
        self.assertEqual(sorted(api.closed), ["h10", "h11", "h13", "h15"])
        # the thread keeps listing until end(); end() alone is terminate_tree
        api2 = Api()
        w2 = replay_os.TreeWatch(10, every_s=0.001, api=api2).start()
        deadline = time.time() + 5
        while w2.listed < 3 and time.time() < deadline:
            time.sleep(0.005)
        self.assertGreaterEqual(w2.listed, 3)
        self.assertEqual(w2.end(), 3)
        w2.close()
        self.assertEqual(replay_os.terminate_tree(10, api=Api()), 3)
        # no listing at all: None, so the caller falls back to taskkill
        api3 = Api()
        api3.rows_now = []
        self.assertIsNone(replay_os.terminate_tree(10, api=api3))

    def test_cmdline_safe(self):
        # FX-09 in the scenarios and cases runners: only words that pass the Windows command line
        # as they are keep it (a backslash path does; a quote, blank, glob, brace or newline does not,
        # nor an `@` that Cygwin's parse would read as a response file)
        self.assertTrue(replay_os.msys_cmdline_safe(["save-copy", "--from", "C:\\w\\t\\a.md", "--sid", "1-2", "x=y"]))
        for w in ('{"v":1}', "${foo}", "a b", "", "q\"x", "x\n", "*", "a?", "[a]", "{a,b}", "h\u00e9", "~", "a'b", "$x", "@x", "@C:\\w\\args"):
            self.assertFalse(replay_os.msys_cmdline_safe(["ok", w]), w)


@unittest.skipUnless(UNIX, "the MSYS argv script runs under /bin/bash here")
class MsysArgv(unittest.TestCase):
    def test_argv_round_trips_through_the_file(self):
        # FX-09: what list2cmdline and the MSYS runtime mangled (S3) arrives as given
        d = tempfile.mkdtemp(prefix="replay-argv-")
        self.addCleanup(shutil.rmtree, d, True)
        ub = fake_git(d)
        os.symlink("/bin/bash", os.path.join(ub, "bash.exe"))
        prog = os.path.join(ub, "show.exe")
        with open(prog, "w") as f:
            f.write("#!{}\nimport json, os, sys\nsys.stdout.write(json.dumps([os.fsdecode(a) for a in sys.argv[1:]]))\n"
                    .format(sys.executable))
        os.chmod(prog, 0o755)
        words = ['{"v":1,"path":"/tmp/x.log"}', "${user_config.handoff_root}", 'q"uote\'s * $x --sid=a;b \\back\\slash',
                 "", "a b", " x ", "\tlead", "trail \t", "r\u00e4ume", "x" * 5000, "line\nbreak", "C:\\winkit\\w\\t\\x"]
        argv, path = replay_os.msys_argv([prog] + words, d)
        self.assertEqual(argv[0], os.path.join(ub, "bash.exe"), "a program beside the runtime runs under its bash")
        self.assertEqual(argv[1:], [os.path.join(d, "msys-argv.sh"), path])
        with open(path, "rb") as f:
            self.assertEqual(f.read().split(b"\0")[:-1], [b""] + [os.fsencode(w) for w in [prog] + words])
        r = subprocess.run(argv, capture_output=True, timeout=30)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertEqual(json.loads(r.stdout.decode()), words)
        # Git's bin/bash.exe launcher still starts first; the words run usr/bin's bash
        argv2, path2 = replay_os.msys_argv([os.path.join(d, "bin", "bash.exe"), "$PLUGIN/scripts/x-store", "{}"], d)
        self.assertEqual(argv2[0], os.path.join(d, "bin", "bash.exe"))
        with open(path2, "rb") as f:
            self.assertEqual(f.read(), b"\0" + os.fsencode(os.path.join(ub, "bash.exe")) + b"\0$PLUGIN/scripts/x-store\0{}\0")
        # and Git's bin/sh.exe launcher (the kit's {sh}) runs usr/bin's sh, not the launcher again
        open(os.path.join(d, "bin", "sh.exe"), "w").close()
        self.assertTrue(replay_os.msys_helper("cmd={} $PLUGIN/scripts/x-store".format(os.path.join(d, "bin", "sh.exe")), True))
        argv3, path3 = replay_os.msys_argv([os.path.join(d, "bin", "sh.exe"), "$PLUGIN/scripts/x-store"], d)
        self.assertEqual(argv3[0], os.path.join(d, "bin", "sh.exe"))
        with open(path3, "rb") as f:
            self.assertEqual(f.read().split(b"\0")[1], os.fsencode(os.path.join(ub, "sh.exe")))
        self.assertIsNone(replay_os.msys_argv(["C:/kit/store.exe", "x"], d), "a native program keeps its command line")
        # the program the runtime execs is in W-PATH-1's form, whatever separators its folder has
        for prog, want in (("C:\\Git\\bin\\bash.exe", b"C:/Git/usr/bin/bash.exe"), ("c:\\Git\\usr\\bin\\perl.exe",
                                                                                    b"C:/Git/usr/bin/perl.exe")):
            with mock.patch.object(replay_os, "msys_bin", lambda p: "C:\\Git\\usr\\bin"):
                _argv, p3 = replay_os.msys_argv([prog, "x"], d)
            with open(p3, "rb") as f:
                self.assertEqual(f.read().split(b"\0")[1], want, prog)

    def test_the_case_path_survives_the_launcher(self):
        # FX-26: Git's bin/bash.exe puts <git>/mingw64/bin (git.exe) and usr/bin in front of the
        # PATH it gets [I]; here a stand-in launcher does that. The runtime's bash then sets the
        # case's PATH from the file: the stub folder first, or usr/bin alone (no git)
        d = os.path.realpath(tempfile.mkdtemp(prefix="replay-launch-"))
        self.addCleanup(shutil.rmtree, d, True)
        ub = fake_git(d)
        os.symlink("/bin/bash", os.path.join(ub, "bash.exe"))
        mingw, stub = os.path.join(d, "mingw64", "bin"), os.path.join(d, "stub")
        for folder in (mingw, stub):
            os.makedirs(folder)
            with open(os.path.join(folder, "git"), "w") as f:
                f.write("#!/bin/sh\n")
            os.chmod(os.path.join(folder, "git"), 0o755)
        launcher = os.path.join(d, "bin", "bash.exe")
        with open(launcher, "w") as f:
            f.write("#!/bin/bash\nPATH={}:{}:$PATH\nexport PATH\nexec /bin/bash \"$@\"\n".format(mingw, ub))
        os.chmod(launcher, 0o755)
        probe = os.path.join(d, "probe.sh")
        with open(probe, "w") as f:
            f.write("printf '%s\\n' \"$PATH\"\ncommand -v git || echo none\n")
        env = dict(os.environ, PATH="/usr/bin:/bin")
        seen = {}
        for word in ("", "+" + stub, "=" + ub):
            argv, _path = replay_os.msys_argv([launcher, probe], d, word)
            r = subprocess.run(argv, capture_output=True, timeout=30, env=env)
            self.assertEqual(r.returncode, 0, r.stderr)
            seen[word[:1]] = r.stdout.decode().splitlines()
        self.assertEqual(seen[""], ["{}:{}:/usr/bin:/bin".format(mingw, ub), os.path.join(mingw, "git")],
                         "the launcher's own git first: what a case's stub lost before")
        self.assertEqual(seen["+"], ["{}:{}:{}:/usr/bin:/bin".format(stub, mingw, ub), os.path.join(stub, "git")])
        self.assertEqual(seen["="], [ub, "none"], "a case that hides git sees none")


@unittest.skipUnless(UNIX, "sh and sleep stand in for the call's tree")
class CallCap(unittest.TestCase):
    def test_the_tree_is_listed_and_ended(self):
        # FX-11: at the cap, what still runs below the call is named and ended with it
        hr = load_replay()
        with mock.patch.object(hr, "TIMEOUT_S", 1):
            t0 = time.time()
            code, out, err = hr.run_call(["/bin/sh", "-c", "sleep 37 & sleep 38; :"], b"", dict(os.environ), "/")
        self.assertLess(time.time() - t0, 20)
        self.assertEqual(code, "timeout")
        self.assertIsInstance(code, hr.TimedOut)
        names = [os.path.basename(n) for _p, _pp, n in code.alive]
        self.assertIn("sleep", names, code.alive)
        self.assertRegex(hr.alive_text(code.alive), r"sh \(pid \d+\), sleep \(pid \d+\)")
        left = list(code.alive)
        for _ in range(50):
            left = [p for p, _pp, _n in code.alive if self.alive(p)]
            if not left:
                break
            time.sleep(0.1)
        self.assertEqual(left, [], "ended with the call")

    def test_a_grandchild_is_listed_and_ended(self):
        # FX-11's Windows chain is launcher -> bash -> perl: a process two levels down is in
        # the tree, and is ended with it
        hr = load_replay()
        with mock.patch.object(hr, "TIMEOUT_S", 1):
            code, _out, _err = hr.run_call(["/bin/sh", "-c", "/bin/sh -c 'sleep 39; :'; :"], b"", dict(os.environ), "/")
        self.assertIsInstance(code, hr.TimedOut)
        rows = {p: (pp, os.path.basename(n)) for p, pp, n in code.alive}
        sleeps = [p for p, (pp, n) in rows.items() if n == "sleep"]
        self.assertEqual(len(sleeps), 1, code.alive)
        parent = rows[sleeps[0]][0]
        self.assertIn(parent, rows, "the sleep's parent, the inner sh, is in the tree")
        self.assertIn(rows[parent][0], rows, "and so is the call itself above it")
        for _ in range(50):
            if not any(self.alive(p) for p in rows):
                break
            time.sleep(0.1)
        self.assertEqual([p for p in rows if self.alive(p)], [], "the grandchild ended too")

    @staticmethod
    def alive(pid):
        try:
            os.kill(pid, 0)
        except OSError:
            return False
        return True


class Replay(unittest.TestCase):
    """helper-replay with a stand-in helper (run_call replaced), on Windows unless a test says."""

    def setUp(self):
        self.hr = load_replay()
        self.work = tempfile.mkdtemp(prefix="replay-msys-test-")
        self.addCleanup(shutil.rmtree, self.work, True)
        # a fixed PATH for every test: the replay leaves out the PATH folders in a real .claude or
        # .config and those holding a claude that is not a stub, so the caller's own PATH (the
        # a user's shell has ~/.claude/<tool>/bin first) must not decide a result
        fixed = mock.patch.dict(os.environ, {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin"})
        fixed.start()
        self.addCleanup(fixed.stop)
        self.disk = Disk(self.work)
        self.blobs = callrec.BlobStore(self.disk.root)
        self.calls = []
        self.answer = lambda argv, stdin, env, cwd: (0, b"", b"")

        def call(argv, stdin, env, cwd):
            self.calls.append((list(argv), dict(env), stdin, cwd))
            return self.answer(argv, stdin, env, cwd)
        real = self.hr.run_call
        self.hr.run_call = call
        self.addCleanup(setattr, self.hr, "run_call", real)
        self.addCleanup(setattr, self.hr, "WINDOWS", False)

    def record(self, pre=(), env=None, call=("status", "--sid"), stdout=b""):
        r = rec(self.disk, call=call, pre=[dentry("$TMP"), dentry("$HOME"), dentry("$TMP/tmpdir")] + list(pre),
                env=dict(GOLDEN_ENV, **(env or {})), tmp_len=0, stdout=stdout)
        r["post"]["changed"] = []
        r.update({"id": "T-MSYS#1/1/1", "launcher": "$PLUGIN/scripts/x-store", "vars": {"HOME": "$TMP/home"}, "flags": {}})
        return r

    def replayer(self, helper, msys_paths=None, standin=None, extra=()):
        """A replayer on Windows; under an MSYS helper with msys_paths (a stand-in MsysPaths) and
        its stand-ins a Python child (standin None) or none (standin False); extra: more argv."""
        self.hr.WINDOWS = True
        argv = (["/nonexistent/x.exe"], False) if standin is False else ([sys.executable, "-c", "import sys; sys.stdin.read()"], False)
        with mock.patch.object(self.hr.replay_os, "stand_in_argv", lambda h, w: argv), \
                mock.patch.object(self.hr.replay_os, "msys_helper", lambda h, w: bool(w) and "bash" in (h or "")), \
                mock.patch.object(self.hr.replay_os.MsysPaths, "for_helper", lambda h: msys_paths):
            rp = self.hr.Replayer(self.hr.parse(["--no-match-length", "--helper", helper] + list(extra)))
        self.addCleanup(rp.close)
        return rp

    MSYS = "cmd=C:/Git/bin/bash.exe $PLUGIN/scripts/x-store"
    NATIVE = "cmd=C:/kit/store.exe"

    def fake_paths(self, devs=None, uid=197609, spell=None):
        mp = mock.Mock()
        mp.spell = spell or (lambda paths, count=False: {p: b"/msys" + p for p in paths})
        mp.dev_of = lambda d, p: (devs or {}).get(d, d)
        mp.uid = lambda: uid
        mp.bin = "/nonexistent/usr/bin"
        mp.note = lambda: None
        mp.why = None
        return mp

    def test_dev_ino_in_the_helpers_numbering(self):
        # FX-03: the restore writes the restored file's dev:ino in the MSYS numbering, the walk
        # keys it so, and the helper's own "dev:ino" reads back as the file's token; with
        # Python's numbers on the walk (a native helper's) the same output is a difference
        def answer(argv, stdin, env, cwd):
            st = os.lstat(os.path.join(cwd, "w", "s.jsonl"))
            with open(os.path.join(cwd, "w", "rec.json"), "rb") as f:
                self.stored.append(json.loads(f.read().decode())["classic"]["ino"])
            # what reconcile.pm writes: its own runtime's "dev:ino" of the log
            with open(os.path.join(cwd, "out.json"), "wb") as f:
                f.write(json.dumps({"classic": {"ino": "{}:{}".format(305419896, st.st_ino)}}, separators=(",", ":")).encode())
            os.chmod(os.path.join(cwd, "out.json"), 0o600)
            return 0, b"", b""
        self.answer, self.stored = answer, []

        def r():
            pre = [dentry("$TMP/w"), fentry(self.disk, "$TMP/w/s.jsonl", b"{}\n", ino=555555, dev=77),
                   fentry(self.disk, "$TMP/w/rec.json", b'{"classic":{"ino":"77:555555","off":3}}', ino=556556, dev=77)]
            x = self.record(pre=pre)
            x["post"]["changed"] = [fentry(self.disk, "$TMP/out.json", b'{"classic":{"ino":"77:555555"}}', ino=557557, dev=77)]
            return x
        real_dev = os.lstat(self.work).st_dev
        rp = self.replayer(self.MSYS, self.fake_paths({real_dev: 305419896}))
        state, diffs = rp.replay("rec.json", r(), self.blobs)
        self.assertTrue(self.stored[-1].startswith("305419896:"), self.stored)
        self.assertEqual(state, "pass", diffs)
        rp = self.replayer(self.MSYS, self.fake_paths({}))
        state, diffs = rp.replay("rec.json", r(), self.blobs)
        self.assertEqual(state, "fail", "Python's device numbers do not meet the helper's")
        self.assertTrue(self.stored[-1].startswith("{}:".format(real_dev)), self.stored)

    def test_json_argv_and_env_get_w_path_1(self):
        # FX-08: F2-6#139/6/1's `--json {"path": "$TMP/..."}` held `C:\winkit\w\t...`: no JSON
        r = self.record(call=("log", "--json", '{"v": 1, "path": "$WIN/f.log"}', "--root", "$WIN/r", "{x $WIN/n"),
                        env={"CLAUDE_PLUGIN_OPTION_X": '["$WIN/a"]', "OTHER": "$WIN/b"})
        r["vars"]["WIN"] = {"value": "c:\\T\\x"}
        for helper in (self.NATIVE, self.MSYS):
            del self.calls[:]
            rp = self.replayer(helper, self.fake_paths() if "bash" in helper else None)
            rp.replay("rec.json", r, self.blobs)
            argv, env, _, _ = self.calls[0]
            words = argv
            self.assertIn('{"v": 1, "path": "C:/T/x/f.log"}', words, helper)
            self.assertIn("c:\\T\\x/r", words, "plain argv keeps its value")
            self.assertIn("{x c:\\T\\x/n", words, "a value that only starts like JSON is no JSON text")
            self.assertEqual((env["CLAUDE_PLUGIN_OPTION_X"], env["OTHER"]), ('["C:/T/x/a"]', "c:\\T\\x/b"))

    def test_msys_argv_goes_through_a_file(self):
        # FX-09 through the replay: the command line names the script and the file; the file
        # holds the whole argv and is gone after the call
        self.files = {}

        def answer(argv, stdin, env, cwd):
            with open(argv[-1], "rb") as f:
                self.files[argv[-1]] = [os.fsdecode(w) for w in f.read().split(b"\0")[:-1]]
            return 0, b"", b""
        self.answer = answer
        rp = self.replayer(self.MSYS, self.fake_paths())
        with mock.patch.object(self.hr.replay_os, "msys_bin", lambda p: "/git/usr/bin"):
            rp.replay("rec.json", self.record(call=("log", "--json", '{"v":1}', "${x}")), self.blobs)
        argv = self.calls[0][0]
        self.assertEqual(argv[0], "C:/Git/bin/bash.exe")
        self.assertTrue(argv[1].endswith("/msys-argv.sh"), argv)
        self.assertEqual(self.files[argv[2]][-4:], ["log", "--json", '{"v":1}', "${x}"])
        self.assertEqual(self.files[argv[2]][:2], ["", "/git/usr/bin/bash.exe"])
        self.assertFalse(os.path.exists(argv[2]))
        # a native helper's argv stays on its command line
        del self.calls[:]
        self.replayer(self.NATIVE).replay("rec.json", self.record(call=("log", "{}")), self.blobs)
        self.assertEqual(self.calls[0][0], ["C:/kit/store.exe", "log", "{}"])

    def test_msys_call_path_reaches_the_call(self):
        # FX-26: an MSYS helper's call gets the case's stub folder first, and the runtime's own
        # folder alone for a case that hides git; a native helper's gets this machine's PATH (a
        # fixed one here: the replay leaves out a folder holding a claude that is not a stub, and
        # refuses a call whose first claude is one, so the caller's own PATH would decide)
        here = "/usr/bin:/bin:/usr/sbin:/sbin"
        fixed = mock.patch.dict(os.environ, {"PATH": here})
        fixed.start()
        self.addCleanup(fixed.stop)
        words = {}

        def answer(argv, stdin, env, cwd):
            with open(argv[-1], "rb") as f:
                words[cwd] = os.fsdecode(f.read().split(b"\0")[0])
            return 0, b"", b""
        self.answer = answer
        with mock.patch.object(self.hr.replay_os, "msys_bin", lambda p: "/git/usr/bin"):
            rp = self.replayer(self.MSYS, self.fake_paths())
            # the env PATH is what Git's launcher starts from; the file's PATH word is what the
            # runtime's bash sets after it (fake_paths spells a path /msys<path>)
            for path, want, word in (("$TMP/bin:/usr/bin:/bin", lambda tmp: replay_os.win_native(tmp + "/bin") + ";" + here,
                                      lambda tmp: "+/msys" + tmp + "/bin"),
                                     ("/bin:/sbin", lambda tmp: "/git/usr/bin", lambda tmp: "=/msys/git/usr/bin"),
                                     ("/usr/bin:/bin", lambda tmp: here, lambda tmp: "")):
                del self.calls[:]
                state, diffs = rp.replay("rec.json", self.record(env={"PATH": path}), self.blobs)
                self.assertEqual(state, "pass", diffs)
                _argv, env, _stdin, cwd = self.calls[0]
                self.assertEqual(env["PATH"], want(cwd), path)
                self.assertEqual(words[cwd], word(cwd), path)
        del self.calls[:]
        state, diffs = self.replayer(self.NATIVE).replay("rec.json", self.record(env={"PATH": "$TMP/bin:/usr/bin"}), self.blobs)
        self.assertEqual(state, "n/a:windows", diffs)
        self.assertEqual(self.calls, [])
        # with no runtime folder found the PATH cannot be set after the launcher: N/A, not a
        # call with the launcher's git first
        with mock.patch.object(self.hr.replay_os, "msys_bin", lambda p: None):
            rp = self.replayer(self.MSYS, self.fake_paths())
            for path in ("$TMP/bin:/usr/bin:/bin", "/bin:/sbin"):
                state, diffs = rp.replay("rec.json", self.record(env={"PATH": path}), self.blobs)
                self.assertEqual(state, "n/a:windows", diffs)
                self.assertIn("no MSYS runtime folder", diffs[0])
            self.assertEqual(self.calls, [])

    def test_a_job_program_under_the_hidden_git_path(self):
        # FX-07 through the replay: the job's program is looked up in the PATH the call gets
        # (an MSYS helper hiding git: the runtime's usr/bin alone), not this process's
        empty = tempfile.mkdtemp(prefix="replay-usrbin-")
        self.addCleanup(shutil.rmtree, empty, True)
        jobs = json.dumps({"ev": "job", "task_id": "k8", "command": "sh -c true", "cwd": "$TMP"}).encode() + b"\n"
        r = self.record(pre=[fentry(self.disk, "$TMP/jobs.jsonl", jobs)], env={"PATH": "/bin:/sbin"},
                        call=("heal-check", "--item", "k8"), stdout=b"signal: V7 runnable pass (found)\n")
        self.assertIsNotNone(shutil.which("sh"), "this machine's PATH has sh")
        with mock.patch.object(self.hr.replay_os, "msys_bin", lambda p: empty):
            state, diffs = self.replayer(self.MSYS, self.fake_paths()).replay("rec.json", r, self.blobs)
        self.assertEqual(state, "n/a:windows", diffs)
        self.assertIn("runs sh", diffs[0])
        self.assertEqual(self.calls, [])

    def test_cctmp(self):
        # FX-12: an MSYS helper's $CCTMP; with none (a native helper on Windows) N/A, not a
        # replay error (AT-P5-10-12 #76/4 names it in its stdin)
        r = self.record()
        r["stdin"]["sha"] = self.disk.put(b'{"cwd":"$CCTMP/x"}')
        r["vars"]["CCTMP"] = "external"
        rp = self.replayer(self.MSYS, self.fake_paths(uid=197609))
        self.assertEqual(rp.machine["CCTMP"], b"/tmp/claude-197609")
        self.assertEqual(rp.replay("rec.json", r, self.blobs)[0], "pass")
        self.assertEqual(self.calls[-1][2], b'{"cwd":"/tmp/claude-197609/x"}')
        rp = self.replayer(self.NATIVE)
        self.assertNotIn("CCTMP", rp.machine)
        state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "n/a:windows", diffs)
        self.assertIn("names $CCTMP", diffs[0])
        self.assertNotIn("CCTMP", self.replayer(self.MSYS, self.fake_paths(uid=None)).machine)

    def test_runner_stand_in(self):
        # FX-13: an MSYS helper's $RUNNER_PID is a live MSYS stand-in's (here a Python child),
        # the restore's runner and the actual side's too; a native helper keeps this process
        rp = self.replayer(self.MSYS, self.fake_paths())
        si = rp.runner_si
        self.assertIsNotNone(si)
        self.assertIs(rp.runner_pid1.get()[0], si, "kept for the run's stand-in NOTE")
        self.assertEqual(rp.machine["RUNNER_PID"], str(si.pid).encode())
        self.assertEqual(rp.runner["pid"], si.pid)
        self.assertEqual(rp.machine["RUNNER_LSTART"], si.text(None).encode())
        self.assertEqual(rp.lstarts("Etc/GMT-3")["RUNNER_LSTART"], si.text("Etc/GMT-3").encode())
        self.assertIsNot(si, rp.pid1.get()[0], "pid 1 has a stand-in of its own")
        self.assertNotEqual(si.pid, rp.pid1.get()[0].pid)
        os.kill(si.pid, 0)
        proc = si.proc
        rp.close()
        self.assertIsNotNone(proc.returncode, "the runner's stand-in ends with the replayer")
        native = self.replayer(self.NATIVE)
        self.assertIsNone(native.runner_si)
        self.assertEqual(native.machine["RUNNER_PID"], str(os.getpid()).encode())
        # without a stand-in a NOTE says the MSYS helper cannot see the runner
        rp = self.replayer(self.MSYS, self.fake_paths(), standin=False)
        self.assertIsNone(rp.runner_si)
        self.assertTrue(any("no MSYS stand-in for the test runner" in n for n in rp.notes), rp.notes)

    def test_plugin_padded_in_msys_spelling(self):
        # FX-15: the helper finds its root as /tmp/... (9 bytes shorter than C:\winkit\w\t on
        # the PC): that spelling gets the recorded PLUGIN_REAL length
        self.hr.WINDOWS = True
        cut = 9

        def spell(paths, count=False):
            return {p: b"/tmp" + p[len(b"/") + cut + 3:] for p in paths}
        mp = self.fake_paths(spell=spell)
        with mock.patch.object(self.hr.replay_os, "stand_in_argv", lambda h, w: ([sys.executable, "-c", "import sys; sys.stdin.read()"], False)), \
                mock.patch.object(self.hr.replay_os, "msys_helper", lambda h, w: "bash" in h), \
                mock.patch.object(self.hr.replay_os.MsysPaths, "for_helper", lambda h: mp):
            rp = self.hr.Replayer(self.hr.parse(["--helper", self.MSYS]), plugin_len=300)
            self.addCleanup(rp.close)
            native = self.hr.Replayer(self.hr.parse(["--helper", self.NATIVE]), plugin_len=300)
            self.addCleanup(native.close)
        p = os.fsencode(rp.plugin)
        self.assertEqual(len(spell([p])[p]), 300)
        self.assertEqual(len(p), 300 + len(os.fsencode(rp.work)) - len(spell([os.fsencode(rp.work)])[os.fsencode(rp.work)]))
        self.assertEqual(len(os.fsencode(native.plugin)), 300)

    def test_state_files_name_msys_roots(self):
        # FX-20 (pre-state part): begin.pm compares a holder pin's bucket_path with its own
        # root by string; the pin is the helper's file, so it names $ROOT in MSYS spelling.
        # The settings file and the stdin keep W-PATH-1, and $TMP stays W-PATH-1 everywhere
        got = {}

        def answer(argv, stdin, env, cwd):
            for rel in ("home/.claude/handoffs/.sessions/pin.json", "home/.claude/settings.json"):
                with open(os.path.join(cwd, *rel.split("/")), "rb") as f:
                    got[rel] = f.read()
            got["stdin"] = stdin
            return 0, b"", b""
        self.answer = answer
        pin = b'{"bucket_path":"$ROOT/repo/held","cwd":"$TMP/repo"}'
        settings = b'{"r":"$ROOT/x","t":"$TMP/y"}'
        r = self.record(pre=[dentry("$HOME/.claude"), dentry("$ROOT"), dentry("$ROOT/.sessions"),
                             fentry(self.disk, "$ROOT/.sessions/pin.json", pin),
                             fentry(self.disk, "$HOME/.claude/settings.json", settings)])
        r["vars"]["ROOT"] = "$HOME/.claude/handoffs"
        r["stdin"]["sha"] = self.disk.put(b'{"root":"$ROOT"}')
        rp = self.replayer(self.MSYS, self.fake_paths())
        real = replay_os.msys_state_values

        def state_values(written, exprs, mp):
            # the replay's $TMP is no drive path on this host: stand in for the spelling
            self.assertEqual(exprs.get("ROOT"), "$HOME/.claude/handoffs")
            return dict(written, ROOT=b"/msys" + written["ROOT"])
        with mock.patch.object(self.hr.replay_os, "msys_state_values", state_values):
            rp.replay("rec.json", r, self.blobs)
        root = json.loads(got["home/.claude/handoffs/.sessions/pin.json"].decode())
        self.assertTrue(root["bucket_path"].startswith("/msys/"), root)
        self.assertFalse(root["cwd"].startswith("/msys"), root)
        self.assertFalse(json.loads(got["home/.claude/settings.json"].decode())["r"].startswith("/msys"))
        self.assertFalse(json.loads(got["stdin"].decode())["root"].startswith("/msys"))
        # the real rule, with drive values
        w = {"TMP": b"C:/T/r", "HOME": b"C:/T/r/home", "ROOT": b"C:/T/r/home/.claude/handoffs",
             "WATCH": b"C:/T/r/home/.claude/handoffs/.watch", "DISP": b"C:/T/r/home/.claude/trash-staging", "SID": b"s"}
        exprs = {"HOME": "$TMP/home", "ROOT": "$HOME/.claude/handoffs", "WATCH": "$ROOT/.watch",
                 "DISP": "$HOME/.claude/trash-staging", "SID": {"value": "s"}}
        mp = mock.Mock(spell=lambda paths: {p: b"/tmp" + p[len(b"C:/T"):] for p in paths})
        out = real(w, exprs, mp)
        self.assertEqual({k: out[k] for k in ("ROOT", "WATCH", "DISP")},
                         {"ROOT": b"/tmp/r/home/.claude/handoffs", "WATCH": b"/tmp/r/home/.claude/handoffs/.watch",
                          "DISP": b"/tmp/r/home/.claude/trash-staging"})
        self.assertEqual((out["TMP"], out["HOME"], out["SID"]), (b"C:/T/r", b"C:/T/r/home", b"s"))
        # a root the case sets elsewhere (handoff_root `$TMP/r` in its settings) stays as written
        self.assertIsNone(real(w, dict(exprs, ROOT="$TMP/r", WATCH="$TMP/w1", DISP="$TMP/d"), mp))
        self.assertEqual(replay_os.helper_state_roots(dict(exprs, ROOT="$TMP/r")), ["DISP"])
        for pt, want in (("$ROOT/.sessions/pin.json", True), ("$WATCH/$SID/reconcile.json", True),
                         ("$ROOT/repo/LAB-7/.staging/x/settings.json", True), ("$HOME/.claude/settings.json", False),
                         ("$TMP/repo/.claude/settings.local.json", False), ("$TMP/repo/x", False), ("$ROOTX/y", False)):
            self.assertEqual(replay_os.helper_state_file(pt), want, pt)

    def test_the_runtime_is_asked_about_the_replays_folders(self):
        # FX-27: load() gets this repo, its tmp/ and the stage folder, the mount prefixes the
        # replay's values lie under
        mp = self.fake_paths()
        rp = self.replayer(self.MSYS, mp)
        mp.load.assert_called_once_with([self.hr.REPO, os.path.join(self.hr.REPO, "tmp"), rp.work])
        # with --fixtures-tmp (the kit's w/rt) that folder too: the fixture copy lies there
        mp = self.fake_paths()
        rp = self.replayer(self.MSYS, mp, extra=["--fixtures-tmp", self.work])
        mp.load.assert_called_once_with([self.hr.REPO, os.path.join(self.hr.REPO, "tmp"), os.path.realpath(self.work),
                                         rp.work])

    def run_stalls(self, helper, stall, mp=None, patches=()):
        """run_records over one record whose calls number stall (a set) time out: (output, calls);
        patches: more (object, name, value) to patch for the run (the stand-ins' argv: a Python
        child unless one names it)."""
        n = [0]

        def answer(argv, stdin, env, cwd):
            n[0] += 1
            if n[0] in stall:
                return self.hr.TimedOut([(41, 1, "bash.exe"), (42, 41, "perl.exe")]), b"", b""
            return 0, b"", b""
        self.answer = answer
        a = self.hr.parse(["--no-match-length", "--records", self.work, "--helper", helper, "--jobs", "1"])
        out = io.StringIO()
        with contextlib.ExitStack() as st:
            st.enter_context(mock.patch.object(self.hr.callrec, "iter_records",
                                               lambda root: iter([("a.json", self.record())])))
            st.enter_context(mock.patch.object(self.hr.replay_os, "stand_in_argv",
                                               lambda h, w: ([sys.executable, "-c", "import sys; sys.stdin.read()"],
                                                             False)))
            st.enter_context(mock.patch.object(self.hr.replay_os, "msys_helper",
                                               lambda h, w: bool(w) and "bash" in (h or "")))
            st.enter_context(mock.patch.object(self.hr.replay_os.MsysPaths, "for_helper", lambda h: mp))
            for obj, name, value in patches:
                st.enter_context(mock.patch.object(obj, name, value))
            st.enter_context(contextlib.redirect_stdout(out))
            rc = self.hr.run_records(a)
        return out.getvalue(), n[0], rc

    def test_a_timeout_is_reported_and_replayed_again_only_under_msys(self):
        # FX-11: 4 calls past the cap (an intermittent MSYS stall). Under an MSYS
        # helper on Windows the record is replayed once more after the others and that result
        # counts, but a TIMEOUT line names the first cap's tree and the retry's result whatever
        # it was, and the REPLAY line counts it
        tree = "still running at the 60 s cap: bash.exe (pid 41), perl.exe (pid 42)"
        self.hr.WINDOWS = True
        out, n, rc = self.run_stalls(self.MSYS, {1}, self.fake_paths())
        self.assertEqual((n, rc), (2, 0), out)
        self.assertIn("TIMEOUT T-MSYS#1/1/1: {}; replayed alone: pass\n".format(tree), out)
        self.assertRegex(out, r"REPLAY: PASS \(1 records: 1 pass, 0 fail, 0 skipped; 1 past the 60 s cap at first "
                              r"\(TIMEOUT lines\); helper")
        out, n, rc = self.run_stalls(self.MSYS, {1, 2}, self.fake_paths())
        self.assertEqual((n, rc), (2, 1), out)
        self.assertIn("TIMEOUT T-MSYS#1/1/1: {}; replayed alone: fail (timed out again)".format(tree), out)
        self.assertRegex(out, r"(?m)^FAIL T-MSYS#1/1/1: exit 0 vs timeout")
        self.assertRegex(out, r"REPLAY: FAIL \(1 records: 0 pass, 1 fail")
        # a native helper on Windows, and any helper on macOS: no retry, a FAIL with its tree
        for windows, helper in ((True, self.NATIVE), (False, "cmd=port")):
            self.hr.WINDOWS = windows
            out, n, rc = self.run_stalls(helper, {1})
            self.assertEqual((n, rc), (1, 1), out)
            self.assertIn("TIMEOUT T-MSYS#1/1/1: {}; not replayed again (only an MSYS helper on Windows gets one retry "
                          "alone): fail".format(tree), out)
            self.assertRegex(out, r"(?m)^FAIL T-MSYS#1/1/1: exit 0 vs timeout")
            self.assertRegex(out, r"REPLAY: FAIL \(1 records: 0 pass, 1 fail, 0 skipped; 1 past the 60 s cap at first")

    def test_the_runs_one_stand_in_note(self):
        # under an MSYS helper the run prints one NOTE on its MSYS stand-ins' starts, after
        # the replayer is closed: the test runner's and pid 1's stand-in in use, each with its
        # /proc start, the launcher's, and /proc read again at stop. pid 1's first stand-in starts
        # in the runner's second, so it is refused (the clash) and only counted; the NOTE names
        # the one the records use (its start one second later)
        btime, ticks, launcher = 1794000000, 12300999, 1794012301
        order = []

        def runtime(d, exe, args, timeout):
            if exe == "getconf":
                return "1000\n", None
            if args == ["/proc/stat"]:
                return "cpu 1\nbtime {}\n".format(btime), None
            pid = int(args[0].split("/")[2])
            if pid not in order:
                order.append(pid)
            return "{} (bash) S 1 {} {}\n".format(pid, " ".join(["0"] * 17),
                                                  ticks + 1000 * (order.index(pid) >= 2)), None
        prints_pid = [sys.executable, "-c", "import os, sys; print(os.getpid(), flush=True); sys.stdin.read()"]
        ro = self.hr.replay_os
        patches = ((ro, "stand_in_argv", lambda h, w: (prints_pid, True)), (ro, "_msys_out", runtime),
                   (ro, "msys_bin", lambda prog: "/git/usr/bin"), (ro, "process_start", lambda pid: launcher))
        self.hr.WINDOWS = True
        out, n, rc = self.run_stalls(self.MSYS, set(), self.fake_paths(), patches)
        self.assertEqual((n, rc), (1, 0), out)
        self.assertEqual(len(order), 3, order)
        lines = [ln for ln in out.splitlines() if ln.startswith("NOTE: stand-in start times")]
        self.assertEqual(len(lines), 1, out)
        self.assertIn("the test runner's: MSYS pid {}, /proc start 2026-11-07T00:45:00Z, launcher start "
                      "2026-11-07T00:45:01Z, +1 s, uses /proc, /proc at stop unchanged | pid 1's: MSYS pid {}, "
                      "/proc start 2026-11-07T00:45:01Z, launcher start 2026-11-07T00:45:01Z, +0 s, uses /proc, "
                      "/proc at stop unchanged; refused and stopped unused: 1 for a start text that was "
                      "$RUNNER_LSTART's".format(order[0], order[2]), lines[0])
        self.assertNotIn("MSYS pid {}".format(order[1]), lines[0])
        # a native helper on Windows: no MSYS stand-in, no NOTE
        out, n, rc = self.run_stalls(self.NATIVE, set(), None, patches[1:])
        self.assertEqual((n, rc), (1, 0), out)
        self.assertNotIn("NOTE: stand-in start times", out)

    def test_a_timeout_comes_before_the_timing_rule(self):
        # FX-11: AT-E-02's budget-timing rule (8000 ms) holds for any call that ran past it, a
        # call stopped at the 60 s cap too; that call is a timeout all the same
        clock = [1000.0]

        def tick():
            clock[0] += 61
            return clock[0]
        Clock = mock.Mock(time=tick, monotonic=tick, sleep=time.sleep)
        self.answer = lambda argv, stdin, env, cwd: (self.hr.TimedOut([(41, 1, "perl.exe")]), b"", b"")
        r = self.record()
        r["id"] = "AT-E-02#9/2/1"
        rp = self.replayer(self.NATIVE)
        with mock.patch.object(self.hr, "time", Clock):
            state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "timeout", diffs)
        self.assertEqual(diffs[-1], "(still running at the 60 s cap: perl.exe (pid 41))")
        self.assertTrue((rp.timing(r, 61000) or "").startswith("(timing-dependent"), "the timing rule holds for it")


if __name__ == "__main__":
    unittest.main()
