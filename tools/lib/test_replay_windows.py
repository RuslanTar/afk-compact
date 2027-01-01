"""Unit tests of the Windows replay tooling (the Windows replay rules;
ROOT 6-8): tools/lib/replay_os.py, the Windows mode rule of tools/lib/normalize.py,
and how tools/helper-replay and tools/lib/scenarios.py use them.

- ROOT 6: a cmd= helper gets STORE_PLUGIN_ROOT (the staged plugin, `C:/...` on Windows), the stock
  reference does not; on Windows TEMP and TMP are the call's TMPDIR and USERPROFILE its HOME;
  --subs keeps the records of the helper commands named.
- ROOT 7: on Windows only the read-only bit of a mode is compared; a pre-state with a link, a FIFO
  or a name Windows refuses (W-FS-5) and a PATH with no Windows form are N/A; the call gets this
  machine's PATH; a tree with read-only entries is removed without the chmod program.
- ROOT 8: when this machine's PATH has no git (the hidden Git Bash leg), a record whose call ran
  git (its test trace gained a `git` line, or it built the export identity list over a
  repository) is N/A on Windows; a record whose PATH hid git applies there.
- Also N/A on Windows: a pre-state folder without its owner's write bit or an entry without its
  read bit (Windows does not enforce them), and a call that ran a `#!` queue_cmd (CreateProcess
  cannot start one).
- Git Bash's path spellings: on Windows, under an MSYS helper only, a path value also encodes
  back from its backslash form, its MSYS spelling (cygpath's, `/tmp/...` under the /tmp mount;
  the cygdrive `/c/...`) and its JSON-escaped backslash form (`C:\\\\...`); a native helper's
  only alias is W-PATH-1's `C:/...`, so its other spellings stay differences.
- pid 1 (STORE_TEST_CLAUDE_PID=1:<start>, or pid 1 or $LSTART1 in the pre-state or stdin): on
  Windows, or with --pid1-stand-in, a live stand-in takes its place in the seam, in $LSTART1,
  the pre-state and the stdin, and its pid in the call's output, files, links and paths reads
  back as 1; a record that holds the stand-in's pid gets its own; with no stand-in the record is
  N/A and the run fails.
Windows is stood in for by setting helper-replay's WINDOWS: nothing here runs Perl or git; the
pid-1 stand-in tests start a Python child (and /bin/sh for the MSYS form's pid line), and a
Python script stands in for cygpath.
Run: python3 -B -m unittest discover -s tools/lib -p 'test_*.py'
"""
import builtins, contextlib, io, json, ntpath, os, shutil, stat, subprocess, sys, tempfile, time, unittest
from unittest import mock

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import callrec  # noqa: E402
import isolate  # noqa: E402
import normalize  # noqa: E402
import replay_os  # noqa: E402
import scenarios  # noqa: E402
from test_normalize_rules import Mem, fentry, rec  # noqa: E402
from test_replay_reference import Disk  # noqa: E402
from test_replay_tz import load_replay  # noqa: E402

RULES = normalize.load(os.path.join(HERE, "..", "..", "tests", "golden", "NORMALIZE.json"))
GOLDEN_ENV = {"HOME": "$HOME", "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "TMPDIR": "$TMP/tmpdir", "TZ": "UTC",
              "STORE_TEST_MODE": "1", "STORE_TEST_TRACE": "$TMP/trace-1.log"}


def dentry(path, mode="0700"):
    return {"path": path, "kind": "dir", "mode": mode, "mtime_rel": 0}


def fake_cygpath(d, body):
    """d/cygpath.exe: a Python script that runs body (sys imported, sys.argv[2:] the paths)."""
    cyg = os.path.join(d, "cygpath.exe")
    with open(cyg, "w") as f:
        f.write("#!{}\nimport sys\n{}".format(sys.executable, body))
    os.chmod(cyg, 0o755)
    return cyg


class PathForms(unittest.TestCase):
    def test_post_path(self):
        # on Windows the replay keys and encodes a path in one form, W-PATH-1's
        self.assertEqual(replay_os.post_path(rb"C:\T\replay-1/home\x", True), b"C:/T/replay-1/home/x")
        self.assertEqual(replay_os.post_path("c:\\T\\replay-1\\x", True), "C:/T/replay-1/x")
        self.assertEqual(replay_os.post_path(rb"C:\T\x", False), rb"C:\T\x")
        self.assertEqual(replay_os.post_path(b"/t/x", True), b"/t/x")
        got = replay_os.windows_values({"TMP": rb"C:\T\replay-1", "HOME": rb"C:\T\replay-1/home", "SID": rb"C:\x",
                                        "RUNNER_PID": b"42"}, callrec.TOKEN_NAMES)
        self.assertEqual(got, {"TMP": b"C:/T/replay-1", "HOME": b"C:/T/replay-1/home", "SID": rb"C:\x", "RUNNER_PID": b"42"})

    def test_w_path_1(self):
        f = replay_os.w_path_1
        self.assertEqual(f("C:\\Users\\a\\plugin"), "C:/Users/a/plugin")
        self.assertEqual(f("c:/Users/a/plugin"), "C:/Users/a/plugin")
        self.assertEqual(f("\\\\?\\C:\\Users\\a\\plugin"), "C:/Users/a/plugin")
        self.assertEqual(f("\\\\srv\\share\\x"), "//srv/share/x")
        self.assertEqual(f("\\\\?\\UNC\\srv\\share\\x"), "//srv/share/x")
        self.assertEqual(f("/private/var/folders/x/plugin"), "/private/var/folders/x/plugin")

    def test_win_native(self):
        self.assertEqual(replay_os.win_native("C:\\T\\replay-1/tmpdir"), "C:\\T\\replay-1\\tmpdir")
        self.assertEqual(replay_os.win_native("/tmp/x"), "/tmp/x")

    def test_windows_path_aliases(self):
        # Before a Windows run (runbook): Git Bash's runtime gives the Perl helper HOME, TMPDIR,
        # TMP, TEMP and its cwd in MSYS form; an argv path printed in JSON is C:\\...
        b = rb"C:\T\replay-1/home"
        al = replay_os.windows_path_aliases(b, msys=True, posix=[b"/tmp/replay-1/home"])
        for want in (rb"C:/T/replay-1/home", rb"c:/T/replay-1/home", rb"C:\T\replay-1\home", rb"c:\T\replay-1/home",
                     rb"/c/T/replay-1/home", b"/tmp/replay-1/home", rb"C:\\T\\replay-1/home", rb"C:\\T\\replay-1\\home",
                     rb"c:\\T\\replay-1\\home"):
            self.assertIn(want, al)
        self.assertNotIn(b, al)
        self.assertEqual(len(al), len(set(al)))
        self.assertNotIn(rb"/C/T/replay-1/home", al, "MSYS spells the drive in lower case")
        d = replay_os.windows_path_aliases(b"D:/x", msys=True)
        for want in (b"/d/x", rb"D:\x", rb"D:\\x", b"d:/x"):
            self.assertIn(want, d)
        for other in (b"/tmp/x", b"//srv/share/x", b"$TMP/x", b"11111111", b"C:"):
            self.assertEqual(replay_os.windows_path_aliases(other, msys=True), [], other)
            self.assertEqual(replay_os.windows_path_aliases(other), [], other)

    def test_a_native_helper_owes_w_path_1(self):
        # W-PATH-1 (tests/contract/platform.json) is the native helper's output contract: of a
        # path value only its own form and the W-PATH-1 one (forward slashes, upper-case drive)
        self.assertEqual(replay_os.windows_path_aliases(rb"C:\T\replay-1/home"), [b"C:/T/replay-1/home"])
        self.assertEqual(replay_os.windows_path_aliases(rb"c:\T\x", posix=[b"/tmp/x"]), [b"C:/T/x"])
        self.assertEqual(replay_os.windows_path_aliases(b"C:/T/x"), [])

    def test_msys_helper(self):
        # an MSYS program: bash.exe or sh.exe by name (Git's bin/ launcher has no DLL beside it),
        # or one beside msys-2.0.dll (Git's usr/bin/perl.exe run directly); never on unix, never a
        # native .exe, never the launcher kinds
        git = tempfile.mkdtemp(prefix="replay-msys-test-")
        self.addCleanup(shutil.rmtree, git, True)
        ub = os.path.join(git, "usr", "bin")
        os.makedirs(ub)
        os.makedirs(os.path.join(git, "bin"))
        os.makedirs(os.path.join(git, "kit"))
        for f in (os.path.join(ub, replay_os.MSYS_DLL), os.path.join(ub, "perl.exe"), os.path.join(git, "bin", "git.exe"),
                  os.path.join(git, "bin", "bash.exe"), os.path.join(git, "kit", "store.exe")):
            open(f, "w").close()
        perl = os.path.join(ub, "perl.exe")
        self.assertEqual(replay_os.msys_bin(perl), ub)
        # Git's bin/bash.exe and sh.exe are launchers of usr/bin's MSYS bash; its bin/git.exe runs
        # mingw64/bin/git.exe, a native program
        self.assertEqual(replay_os.msys_bin(os.path.join(git, "bin", "bash.exe")), ub)
        self.assertEqual(replay_os.msys_bin(os.path.join(git, "bin", "SH.EXE")), ub)
        self.assertIsNone(replay_os.msys_bin(os.path.join(git, "bin", "git.exe")))
        self.assertIsNone(replay_os.msys_bin(os.path.join(git, "kit", "store.exe")))
        self.assertTrue(replay_os.msys_helper("cmd={} $PLUGIN/helper/main.pl".format(perl), True))
        self.assertTrue(replay_os.msys_helper("cmd=C:/Git/bin/bash.exe $PLUGIN/scripts/x-store", True))
        self.assertTrue(replay_os.msys_helper(r"cmd=C:\Git\usr\bin\SH.EXE x-store", True))
        for helper in ("cmd={}".format(os.path.join(git, "kit", "store.exe")), "cmd=C:/kit/store-windows-amd64.exe",
                       "native", "perl", None):
            self.assertFalse(replay_os.msys_helper(helper, True), helper)
        self.assertFalse(replay_os.msys_helper("cmd=C:/Git/bin/bash.exe x-store", False))
        # the stand-in for MSYS Perl run directly is the bash beside it
        self.assertEqual(replay_os.stand_in_argv("cmd={} m.pl".format(perl), True),
                         ([os.path.join(ub, "bash.exe"), "-c", "echo $$; read -r _ || :"], True))

    @unittest.skipIf(os.name == "nt", "a #! script stands in for cygpath")
    def test_msys_paths_asks_cygpath(self):
        # once for the run (FX-27): cygpath spells the mount prefixes the values lie under (here
        # C:/T, /tmp's usertemp mount) and their drive roots; each value is then spelt in-process
        d = tempfile.mkdtemp(prefix="replay-msys-test-")
        self.addCleanup(shutil.rmtree, d, True)
        log = os.path.join(d, "calls")
        cyg = os.path.join(d, "cygpath.exe")
        with open(cyg, "w") as f:
            f.write("#!{}\nimport sys\nopen({!r}, 'a').write(' '.join(sys.argv[1:]) + '\\n')\n"
                    "for p in sys.argv[2:]:\n"
                    "    print('/tmp' + p[4:] if p.startswith('C:/T') else '/' + p[0].lower() + p[2:])\n"
                    .format(sys.executable, log))
        os.chmod(cyg, 0o755)
        open(os.path.join(d, replay_os.MSYS_DLL), "w").close()
        mp = replay_os.MsysPaths.for_helper("cmd={} x-store".format(os.path.join(d, "bash.exe")))
        self.assertIsNotNone(mp)
        self.assertEqual(mp.cygpath, cyg)
        mp.load(["C:\\T"])
        got = mp.spell([rb"C:\T\replay-1\c7", b"D:/x", b"$TMP", b"/tmp/x"])
        self.assertEqual(got, {rb"C:\T\replay-1\c7": b"/tmp/replay-1/c7", b"D:/x": b"/d/x"})
        self.assertEqual(mp.spell([rb"C:\T\replay-2"]), {rb"C:\T\replay-2": b"/tmp/replay-2"})
        with open(log) as f:
            self.assertEqual(len(f.read().splitlines()), 1, "asked once, then spelt in-process")
        self.assertIsNone(mp.why)
        self.assertIsNone(replay_os.MsysPaths.for_helper("cmd=C:/kit/store.exe"))
        bad = replay_os.MsysPaths(os.path.join(d, "missing"))
        self.assertEqual(bad.spell([b"C:/x"]), {b"C:/x": b"/c/x"}, "the cygdrive form when nothing answers")

    @unittest.skipIf(os.name == "nt", "a #! script stands in for cygpath")
    def test_msys_paths_in_the_kits_layout(self):
        # the kit's {bash} is <kit>/gb/bin/bash.exe; msys-2.0.dll and cygpath.exe are in
        # <kit>/gb/usr/bin, not beside it
        git = tempfile.mkdtemp(prefix="replay-msys-test-")
        self.addCleanup(shutil.rmtree, git, True)
        ub = os.path.join(git, "usr", "bin")
        os.makedirs(ub)
        os.makedirs(os.path.join(git, "bin"))
        open(os.path.join(git, "bin", "bash.exe"), "w").close()
        open(os.path.join(ub, replay_os.MSYS_DLL), "w").close()
        cyg = fake_cygpath(ub, "for p in sys.argv[2:]:\n    print('/tmp/x')\n")
        mp = replay_os.MsysPaths.for_helper("cmd={} $PLUGIN/scripts/x-store".format(os.path.join(git, "bin", "bash.exe")))
        self.assertIsNotNone(mp, "cygpath.exe in usr/bin beside Git's bin/")
        self.assertEqual(mp.cygpath, cyg)
        self.assertIsNone(replay_os.MsysPaths.for_helper("cmd={} x".format(os.path.join(git, "bin", "git.exe"))))

    @unittest.skipIf(os.name == "nt", "a #! script stands in for cygpath")
    def test_msys_paths_checks_the_answer(self):
        # an answer that is not one line per path, from a cygpath that ran well, loads no prefix
        # (every value then spelt by the cygdrive form, and why kept); a line that is not POSIX
        # is no prefix
        d = tempfile.mkdtemp(prefix="replay-msys-test-")
        self.addCleanup(shutil.rmtree, d, True)
        for body, why in (("print('/tmp/a')\n", "answered 1 lines for"), ("sys.exit(1)\n", "exited 1")):
            mp = replay_os.MsysPaths(os.path.dirname(fake_cygpath(tempfile.mkdtemp(dir=d), body)))
            mp.load(["C:/T/a", "C:/T/b"])
            self.assertEqual(mp.spell([rb"C:\T\a\x"]), {rb"C:\T\a\x": b"/c/T/a/x"}, body)
            self.assertIn(why, mp.why or "", body)
        mp = replay_os.MsysPaths(os.path.dirname(fake_cygpath(tempfile.mkdtemp(dir=d),
                                                              "[print('C:/T/a' if p == 'C:/T/a' else '/tmp/b' if p == 'C:/T/b' "
                                                              "else '/c/') for p in sys.argv[2:]]\n")))
        mp.load(["C:/T/a", "C:/T/b"])
        self.assertEqual(mp.spell([rb"C:\T\a\x", rb"C:\T\b\x"]), {rb"C:\T\a\x": b"/c/T/a/x", rb"C:\T\b\x": b"/tmp/b/x"},
                         "a line that is not POSIX spells nothing")


class Pid1(unittest.TestCase):
    """pid 1's stand-in (STORE_TEST_CLAUDE_PID=1:$LSTART1): what replay_os gives helper-replay."""

    def test_reads_pid1(self):
        self.assertTrue(replay_os.reads_pid1({"env": {"STORE_TEST_CLAUDE_PID": "1:$LSTART1"}}))
        self.assertTrue(replay_os.reads_pid1({"env": {}, "seams": {"STORE_TEST_CLAUDE_PID": "1:$LSTART1"}}))
        # a fixed start text too (5 of the d4 seam records)
        self.assertTrue(replay_os.reads_pid1({"env": {"STORE_TEST_CLAUDE_PID": "1:Fri Jan  5 00:00:00 2001"}}))
        for env in ({"STORE_TEST_CLAUDE_PID": "12:Wed Oct 28 15:20:00 2026"}, {"STORE_TEST_CLAUDE_PID": "$RUNNER_PID:x"}, {}):
            self.assertFalse(replay_os.reads_pid1({"env": env}), env)

    def test_reads_pid1_outside_the_seam(self):
        # 29 d4 records name pid 1 in their pre-state under another seam (a session or lock file
        # `"pid":1,"pid_lstart":"$LSTART1"`, a by-pid/1-<start> name): the helper checks it too
        disk = Mem()
        seam = {"STORE_TEST_CLAUDE_PID": "424242:Wed Oct 28 15:20:00 2026"}

        def r(pre=(), env=None, stdin=b"", call=("status",)):
            return rec(disk, pre=pre, env=dict(seam, **(env or {})), stdin=stdin, call=call)
        yes = (r(pre=[fentry(disk, "$ROOT/.sessions/x.json", b'{"pid":1,"pid_lstart":"Mon Jan  1 00:00:00 2001"}')]),
               r(pre=[fentry(disk, "$ROOT/.sessions/by-pid/1-1792580000.live-1.json", b"{}")]),
               r(pre=[fentry(disk, "$ROOT/lock", b"owner start $LSTART1\n")]),
               r(pre=[{"path": "$TMP/l", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": "by-pid/1-17925-x"}]),
               r(stdin=b'{"pid": 1}'), r(env={"X": "$LSTART1"}), r(call=("status", "$LSTART1")))
        for x in yes:
            self.assertTrue(replay_os.reads_pid1(x, disk), x)
            self.assertFalse(replay_os.reads_pid1(x), "without blobs only the seam counts")
        no = (r(pre=[fentry(disk, "$TMP/p/tests/unit/platform.test.ts", b"stdout: JSON.stringify({ pid: 1, x })")]),
              r(pre=[fentry(disk, "$ROOT/.sessions/x.json", b'{"pid":12,"count":1}')]),
              r(pre=[fentry(disk, "$ROOT/bin.dat", b'\0{"pid":1}')]), r(stdin=b"1\n"))
        for x in no:
            self.assertFalse(replay_os.reads_pid1(x, disk), x)

    def test_holds_pid(self):
        disk = Mem()
        r = rec(disk, pre=[fentry(disk, "$ROOT/a.json", b'{"pid": 58476}')], stdout=b"claude_pid: 60664\n",
                post=[fentry(disk, "$ROOT/by-pid/86904-1.live", b""), fentry(disk, "$ROOT/b", b"pid: 84804 session 1\n")])
        r["stderr"]["sha"] = disk.put(b'{"cc_pid": 4444}')
        for pid in (58476, 60664, 86904, 84804, 4444):
            self.assertTrue(replay_os.holds_pid(r, disk, pid), pid)
        for pid in (5847, 1, 8690):
            self.assertFalse(replay_os.holds_pid(r, disk, pid), pid)

    def test_swap_pid(self):
        src = (b'{"pid": 1, "pid_lstart": "Wed Oct 28 15:20:00 2026", "cc_pid":1, "count": 1, "pid2": 1, '
               b'"other_pid": 12, "by_resume":{"pid:1:Wed Oct 28":1}}\nclaude_pid: 1\npid: 1 session 11111111\n'
               b'pid: 12\nturn 1-2\n')
        out = replay_os.swap_pid(src, 1, 4321)
        self.assertEqual(out, (b'{"pid": 4321, "pid_lstart": "Wed Oct 28 15:20:00 2026", "cc_pid":4321, "count": 1, '
                               b'"pid2": 1, "other_pid": 12, "by_resume":{"pid:4321:Wed Oct 28":1}}\nclaude_pid: 4321\n'
                               b'pid: 4321 session 11111111\npid: 12\nturn 1-2\n'))
        self.assertEqual(replay_os.swap_pid(out, 4321, 1), src, "and back")
        for p, want in ((b"/t/c1/home/.claude/handoffs/.sessions/by-pid/1-1792580000.live-11111111.json",
                         b"/t/c1/home/.claude/handoffs/.sessions/by-pid/4321-1792580000.live-11111111.json"),
                        (rb"C:\t\.sessions\by-pid\1-0.live-1.json", rb"C:\t\.sessions\by-pid\4321-0.live-1.json"),
                        (b"/t/by-pid/12-1792580000.live", b"/t/by-pid/12-1792580000.live"),
                        (b"/t/c1/x/1-1792580000", b"/t/c1/x/1-1792580000")):
            self.assertEqual(replay_os.swap_pid(p, 1, 4321), want)
        self.assertEqual(replay_os.swap_pid(b'"pid": 4321', 432, 1), b'"pid": 4321', "a whole number only")
        # the guards that keep it narrow: a `pid:N:` key is pid N alone; a `pid: N` line only at
        # a line's start, after a lower-case name (not `Xpid`, not source text's `{ pid: 1`)
        for same in (b"pid:12:x", b"Xpid: 1", b"Apid: 1", b"x = { pid: 1, y }", b"leftover pid: 1 alive=no",
                     b'"pid": 1.5', b'"pids": 1', b'"ppid": 1', b"xpid:1:x", b"/t/by-pid/1-x.live"):
            self.assertEqual(replay_os.swap_pid(same, 1, 4321), same, same)
        self.assertEqual(replay_os.swap_pid(b"a\n  claude_pid: 1\n", 1, 4321), b"a\n  claude_pid: 4321\n")

    def test_lstart_text(self):
        # a runner started at 1793190000 reads `ps -o lstart` 15:20:00 under golden-record's TZ=Etc/GMT-3
        self.assertEqual(replay_os.lstart_text(1793190000, "Etc/GMT-3"), "Wed Oct 28 15:20:00 2026")
        self.assertEqual(replay_os.lstart_text(1793190000, "UTC"), "Wed Oct 28 12:20:00 2026")
        self.assertEqual(replay_os.lstart_text(0, "UTC"), "Thu Jan 1 00:00:00 1970", "one space before a 1-digit day")
        self.assertEqual(callrec.lstart_epoch(replay_os.lstart_text(1793190000, "UTC"), utc=True), 1793190000)

    def test_stand_in_argv(self):
        argv, reads = replay_os.stand_in_argv("cmd=C:/Git/bin/bash.exe $PLUGIN/scripts/x-store", True)
        self.assertEqual((argv, reads), (["C:/Git/bin/bash.exe", "-c", "echo $$; read -r _ || :"], True))
        self.assertTrue(replay_os.stand_in_argv(r"cmd=C:\Git\usr\bin\SH.EXE x-store", True)[1])
        for helper, windows in ((r"cmd=C:\kit\store.exe", True), ("cmd=bash x-store", False), ("perl", True), (None, True)):
            argv, reads = replay_os.stand_in_argv(helper, windows)
            self.assertEqual((argv[0], reads), (sys.executable, False), helper)

    @unittest.skipIf(os.name == "nt", "kill 0 and ps are unix here")
    def test_stand_in_lives_until_stopped(self):
        for argv, reads in (replay_os.stand_in_argv("cmd=port", False), (["/bin/sh", "-c", "echo $$; read -r _ || :"], True)):
            s = replay_os.PidStandIn(argv, reads)
            self.assertIsNone(s.begin())
            try:
                self.assertGreater(s.pid, 1)
                os.kill(s.pid, 0)
                if reads:
                    self.assertEqual(s.pid, s.proc.pid, "the pid line is the shell's own")
                self.assertRegex(s.text("UTC"), r"^[A-Z][a-z]{2} [A-Z][a-z]{2} [0-9]{1,2} [0-9]{2}:[0-9]{2}:[0-9]{2} [0-9]{4}$")
                t = callrec.lstart_epoch(s.text("UTC"), utc=True)
                self.assertLessEqual(abs(t - s.start), 2, (s.text("UTC"), s.start))
                # the text is in the zone asked for
                self.assertEqual(callrec.lstart_epoch(s.text("Etc/GMT-3"), utc=True) - t, 3 * 3600)
                if not reads:
                    # on unix from ps, as the recording took $LSTART1, not from the second it began
                    real, s.start = s.start, s.start - 3600
                    r = subprocess.run(["ps", "-o", "lstart=", "-p", str(s.pid)], capture_output=True, text=True,
                                       env=dict(os.environ, LC_ALL="C", TZ="UTC"))
                    self.assertEqual(s.text("UTC"), " ".join(r.stdout.split()))
                    s.start = real
            finally:
                proc = s.proc
                s.stop()
            self.assertIsNotNone(proc.returncode, "it ended when its stdin closed")
        s = replay_os.PidStandIn(["/nonexistent/bash.exe", "-c", "x"], True)
        self.assertIn("cannot start", s.begin())
        s = replay_os.PidStandIn([sys.executable, "-c", "print('x')"], True)
        self.assertIn("printed no pid", s.begin())
        s = replay_os.PidStandIn([sys.executable, "-c", "import sys; print(1, flush=True); sys.stdin.read()"], True)
        self.assertEqual(s.begin(), "the stand-in for pid 1 ended at once", "pid 1 itself is no stand-in")
        self.assertIsNone(s.proc)

    def test_msys_pid_is_the_printed_one(self):
        # under Git Bash the stand-in's pid is the MSYS one it prints, which MSYS Perl's kill
        # sees, not the Windows pid Popen knows: here a child prints its parent's pid
        s = replay_os.PidStandIn([sys.executable, "-c", "import os, sys; print(os.getppid(), flush=True); sys.stdin.read()"],
                                 True)
        self.assertIsNone(s.begin())
        try:
            self.assertEqual(s.pid, os.getpid())
            self.assertNotEqual(s.pid, s.proc.pid)
        finally:
            s.stop()

    def test_pid_line_has_a_deadline(self):
        # a bash that never prints its pid line (WSL's System32 bash.exe, a stuck runtime) gives
        # a reason within the deadline instead of holding every replay worker
        s = replay_os.PidStandIn([sys.executable, "-c", "import time; time.sleep(60)"], True, timeout=1)
        t0 = time.time()
        why = s.begin()
        self.assertIn("printed no pid within 1 s", why)
        self.assertLess(time.time() - t0, 15)
        self.assertIsNone(s.proc)

    def test_stop_closes_stdin(self):
        # the stand-in ends on its stdin closing, without the 5 s kill
        s = replay_os.PidStandIn(*replay_os.stand_in_argv("cmd=port", False))
        self.assertIsNone(s.begin())
        proc, t0 = s.proc, time.time()
        s.stop()
        self.assertLess(time.time() - t0, 4)
        self.assertEqual(proc.returncode, 0, "it ended on its own, not killed")

    def test_start_from_the_os(self):
        # on Windows the start is GetProcessTimes' (what a native helper's lstart reads), not the
        # second before Popen
        with mock.patch.object(replay_os, "process_start", lambda pid: 1793190000):
            s = replay_os.PidStandIn(*replay_os.stand_in_argv("cmd=port", False))
            self.assertIsNone(s.begin())
            s.stop()
        self.assertEqual(s.start, 1793190000)
        self.assertEqual(replay_os.lstart_text(s.start, "Etc/GMT-3"), "Wed Oct 28 15:20:00 2026")
        if os.name != "nt":
            self.assertIsNone(replay_os.process_start(os.getpid()))

    def test_pid1_picks_msys_bash_on_windows(self):
        # Pid1 asks stand_in_argv with the OS it was given
        got = []
        real = replay_os.stand_in_argv
        with mock.patch.object(replay_os, "stand_in_argv", lambda h, w: (got.append((h, w)), real(h, False))[1]):
            p = replay_os.Pid1("cmd=C:/Git/bin/bash.exe x-store", True)
            p.get()
            p.close()
        self.assertEqual(got, [("cmd=C:/Git/bin/bash.exe x-store", True)])

    def test_start_that_clashes_is_redone(self):
        # a stand-in that began in this process's second has $RUNNER_LSTART's text, which the
        # encoder cannot tell from $LSTART1 (Dev-1-jobs-stream #134/15/1 failed so once): one more,
        # a second later
        seen = []
        p = replay_os.Pid1("cmd=port", False, clash=lambda s: (seen.append(s), len(seen) == 1)[1])
        t0 = time.time()
        s, why = p.get()
        self.assertIsNone(why)
        try:
            self.assertEqual(len(seen), 2)
            self.assertIs(s, seen[1])
            self.assertIsNone(seen[0].proc, "the clashing one was stopped")
            self.assertGreaterEqual(time.time() - t0, 1)
        finally:
            p.close()

    def test_start_that_always_clashes(self):
        # three clashes in a row: no stand-in (and why), none left running
        seen = []
        p = replay_os.Pid1("cmd=port", False, clash=lambda s: (seen.append(s), True)[1])
        with mock.patch.object(replay_os.time, "sleep"):
            s, why = p.get()
        self.assertIsNone(s)
        self.assertIn("3 times in a row", why or "")
        self.assertEqual(len(seen), 3)
        for x in seen:
            self.assertIsNone(x.proc, "stopped")

    def test_spare(self):
        # a record that holds the shared stand-in's pid gets another; the refused ones live until
        # a fitting one started, then end
        p = replay_os.Pid1("cmd=port", False)
        first, alive = [], []

        def ok(pid):
            if first:
                try:
                    os.kill(first[0], 0)
                    alive.append(True)
                except OSError:
                    alive.append(False)
                return True
            first.append(pid)
            return False
        s, why = p.spare(ok)
        self.assertIsNone(why)
        try:
            self.assertNotEqual(s.pid, first[0])
            self.assertEqual(alive, [True], "the refused one still ran while the next started")
            os.kill(s.pid, 0)
        finally:
            s.stop()
        with self.assertRaises(OSError):
            os.kill(first[0], 0)
        s, why = p.spare(lambda pid: False, tries=2)
        self.assertIsNone(s)
        self.assertIn("2 stand-ins in a row", why)


class HelperEnv(unittest.TestCase):
    """ROOT 6: what a call's environment gets for the helper kind and the OS."""

    def test_cmd_helper_gets_the_plugin_root(self):
        env = {"HOME": "/t/home", "TMPDIR": "/t/tmpdir"}
        out = replay_os.helper_env(env, "cmd=/x/store", "/stage/plugin", False)
        self.assertEqual(out["STORE_PLUGIN_ROOT"], "/stage/plugin")
        self.assertNotIn("TEMP", out)
        self.assertNotIn("STORE_PLUGIN_ROOT", env, "the record's env is not changed")
        for helper in ("perl", "native", None):
            self.assertNotIn("STORE_PLUGIN_ROOT", replay_os.helper_env(env, helper, "/stage/plugin", False))
        # the stock reference runs the launcher, which sets it (native branch only)
        self.assertNotIn("STORE_PLUGIN_ROOT", replay_os.helper_env(env, "cmd=bash.exe x-store", "/p", False, stock=True))

    def test_windows_names(self):
        env = {"HOME": "C:\\T\\replay-1/home", "TMPDIR": "C:\\T\\replay-1/tmpdir"}
        out = replay_os.helper_env(env, "cmd=C:\\kit\\store.exe", "c:\\T\\stage\\plugin", True)
        self.assertEqual(out["STORE_PLUGIN_ROOT"], "C:/T/stage/plugin")
        self.assertEqual(out["TEMP"], "C:\\T\\replay-1\\tmpdir")
        self.assertEqual(out["TMP"], out["TEMP"])
        self.assertEqual(out["USERPROFILE"], "C:\\T\\replay-1\\home")
        # every helper on Windows reads its temp and home folders from these
        self.assertEqual(replay_os.helper_env(env, "perl", "C:\\p", True)["TEMP"], "C:\\T\\replay-1\\tmpdir")


class StateHome(unittest.TestCase):
    """XDG_STATE_HOME counts for a helper only with a `/` first: a native one on Windows gets the recorded
    folder as a user of Git Bash writes it."""

    def test_the_native_helpers_form(self):
        def of(v, helper="cmd=C:/p/store.exe", windows=True, stock=False):
            return replay_os.helper_env({"XDG_STATE_HOME": v}, helper, "C:/p", windows, stock=stock)["XDG_STATE_HOME"]
        self.assertEqual(of("C:\\t\\replay-1/xdg"), "/c/t/replay-1/xdg")
        self.assertEqual(of("C:/t/xdg"), "/c/t/xdg")
        self.assertEqual(of("relative/x"), "relative/x")
        self.assertEqual(of("/t/xdg", windows=False), "/t/xdg")
        # Perl's own replays keep the value as they had it
        self.assertEqual(of("C:/t/xdg", helper="cmd=C:/Git/bin/bash.exe $PLUGIN/scripts/x-store"), "C:/t/xdg")
        self.assertEqual(of("C:/t/xdg", stock=True), "C:/t/xdg")


class WindowsRules(unittest.TestCase):
    """ROOT 7 and 8: the records that do not apply on Windows, and why."""

    def setUp(self):
        self.s = Mem()

    def r(self, pre=(), post=(), env=None, call=("status", "--sid")):
        return rec(self.s, pre=[dentry("$TMP")] + list(pre), post=post, env=dict(GOLDEN_ENV, **(env or {})), call=call)

    def test_plain_record_applies(self):
        r = self.r(pre=[fentry(self.s, "$TMP/home/.claude/settings.json", b"{}")])
        self.assertIsNone(replay_os.windows_rules(r, self.s, True))

    def test_links_fifos_and_refused_names(self):
        link = {"path": "$TMP/l", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": "home"}
        fifo = {"path": "$TMP/pipe", "kind": "other", "other": "fifo", "mode": "0600", "mtime_rel": 0}
        self.assertIn("symbolic link ($TMP/l)", replay_os.windows_state_rule(self.r(pre=[link])))
        self.assertIn("a fifo ($TMP/pipe): Windows has none", replay_os.windows_state_rule(self.r(pre=[fifo])))
        for name, why in (("a:b.md", "':'"), ("CON", "reserved device name"), ("x.", "ends in '.'"),
                          ("q?", "'?'"), ("lpt1.txt", "reserved")):
            got = replay_os.windows_state_rule(self.r(pre=[fentry(self.s, "$TMP/d/" + name, b"x")]))
            self.assertIn("W-FS-5", got or "", name)
            self.assertIn(why, got, name)
        # the placeholder root itself is no name
        self.assertIsNone(replay_os.windows_state_rule(self.r(pre=[fentry(self.s, "$TMP/räume/ok name.md", b"x")])))

    def test_a_folder_of_the_drives_root(self):
        # a settings value `\\x`: a name on unix, the root's folder here
        opt = b'{"pluginConfigs":{"afk-compact@m":{"options":{"%s":%s}}}}'
        for k, v, hit in (("disposable_root", r'"\\tracked\\trash"', True), ("log_dir", r'"\\\\srv\\x"', True), ("log_dir", '"logs"', False),
                          ("handoff_root", r'"C:\\x"', False), ("handoff_root", '"$TMP/h"', False), ("ticket_pattern", r'"\\d+"', False)):
            r = self.r(pre=[fentry(self.s, "$HOME/.claude/settings.json", opt % (k.encode(), v.encode()))])
            got = replay_os.windows_rules(r, self.s, True)
            self.assertEqual(bool(got), hit, (k, v, got))
            if hit:
                self.assertIn("its settings name the folder {} {}".format(k, json.loads(v)), got)

    def test_a_repository_too_deep_for_git(self):
        pre, post = self.trace(b"", b"git\n")
        r, deep = self.r(pre=pre, post=post), "/t/" + "d" * 219
        obj = "/.git/objects/0d/" + "8" * 38
        far = deep + obj
        self.assertEqual(replay_os.git_too_deep(r, self.s, deep, [far, "/t/x", deep + "/.git/HEAD"]), far)
        self.assertEqual(replay_os.git_too_deep(r, self.s, deep + "/app", [far]), far)
        # all files in reach; another repository's file; no git run
        near = "/t/" + "d" * (259 - 3 - len(obj))
        self.assertIsNone(replay_os.git_too_deep(r, self.s, near, [near + obj]))
        self.assertEqual(len(near + obj), 259)
        self.assertIsNone(replay_os.git_too_deep(r, self.s, "/t/repo", [far, "/t/repo/.git/HEAD"]))
        pre, post = self.trace(b"git\n", b"git\n")
        self.assertIsNone(replay_os.git_too_deep(self.r(pre=pre, post=post), self.s, deep, [far]))

    def test_path_forms(self):
        self.assertIsNone(replay_os.windows_path_rule(self.r()))
        self.assertIn("$TMP/bin: sh scripts", replay_os.windows_path_rule(self.r(env={"PATH": "$TMP/bin:/usr/bin:/bin"})))
        self.assertIn("leaves out /usr/bin", replay_os.windows_path_rule(self.r(env={"PATH": "/bin"})))
        self.assertIn("/opt/x", replay_os.windows_path_rule(self.r(env={"PATH": "/opt/x:/usr/bin"})))

    def trace(self, before, after):
        pre = [fentry(self.s, "$TMP/trace-1.log", before)] if before is not None else []
        post = [fentry(self.s, "$TMP/trace-1.log", after)] if after is not None else []
        return pre, post

    def test_runs_git_from_the_trace(self):
        pre, post = self.trace(b"git\n", b"git\nlock\ngit\n")
        self.assertTrue(replay_os.runs_git(self.r(pre=pre, post=post), self.s))
        pre, post = self.trace(b"git\n", b"git\nlock\n")
        self.assertFalse(replay_os.runs_git(self.r(pre=pre, post=post), self.s))
        pre, post = self.trace(None, b"git\n")
        self.assertTrue(replay_os.runs_git(self.r(pre=pre, post=post), self.s))
        repo = [dentry("$TMP/repo"), dentry("$TMP/repo/.git")]
        self.assertFalse(replay_os.runs_git(self.r(pre=repo), self.s), "a repository alone: no trace line, no git run")
        # report's export runs `git remote -v` with no trace line
        self.assertTrue(replay_os.runs_git(self.r(pre=repo, call=("report", "--export")), self.s))
        self.assertFalse(replay_os.runs_git(self.r(pre=repo, call=("report",), env={"STORE_TEST_NO_GIT": "1"}), self.s))

    def test_hidden_git_bash_leg(self):
        pre, post = self.trace(b"", b"git\n")
        r = self.r(pre=pre, post=post)
        self.assertIsNone(replay_os.windows_rules(r, self.s, True))
        self.assertIn("runs git, and this machine's PATH has none", replay_os.windows_rules(r, self.s, False))

    def test_a_path_that_hides_git_applies_in_the_hidden_leg(self):
        # AT-RM-16's `git unavailable` step (PATH=/bin): the hidden leg's own PATH has no git
        # either, so it is the one record of the no-git branch that applies there
        r = self.r(env={"PATH": "/bin"})
        self.assertIn("leaves out /usr/bin", replay_os.windows_rules(r, self.s, True))
        self.assertIsNone(replay_os.windows_path_rule(r, git_here=False))
        self.assertIsNone(replay_os.windows_rules(r, self.s, False))
        # such a record cannot gain a git trace line (every git run checks that git is there
        # before it writes one: lib/git.pm, skills/gitfacts.pm, skills/evidence_cmd.pm), since it
        # ran without git when recorded; the hidden leg is its own form, so even a trace that
        # did gain one (belt and braces) leaves it applying
        pre, post = self.trace(b"", b"git\n")
        self.assertIsNone(replay_os.windows_rules(self.r(pre=pre, post=post, env={"PATH": "/bin"}), self.s, False))
        # a stub folder or another folder has no Windows form in either leg
        for path in ("$TMP/bin:/bin", "/opt/x:/bin"):
            self.assertIsNotNone(replay_os.windows_path_rule(self.r(env={"PATH": path}), git_here=False), path)

    def test_runs_git_through_the_export_identity_list(self):
        repo = [dentry("$TMP/repo"), dentry("$TMP/repo/.git")]
        for call in (("report",), ("watch", "report", "--since", "all", "--export")):
            self.assertTrue(replay_os.runs_git(self.r(pre=repo, call=call), self.s), call)
        self.assertFalse(replay_os.runs_git(self.r(pre=repo, call=("watch", "report", "--since", "all")), self.s))
        # a worktree's .git is a file
        wt = [dentry("$TMP/wt"), fentry(self.s, "$TMP/wt/.git", b"gitdir: /x/.git/worktrees/wt\n")]
        self.assertTrue(replay_os.runs_git(self.r(pre=wt, call=("watch", "report", "--export")), self.s))
        # only test mode and STORE_TEST_NO_GIT=1 together leave git out (watch/report.pm)
        self.assertFalse(replay_os.runs_git(self.r(pre=wt, call=("report",), env={"STORE_TEST_NO_GIT": "1"}), self.s))
        self.assertTrue(replay_os.runs_git(self.r(pre=wt, call=("report",), env={"STORE_TEST_NO_GIT": "1",
                                                                                  "STORE_TEST_MODE": "0"}), self.s))

    def test_modes_windows_does_not_enforce(self):
        # M1-fallback-unwritable, HT-LT-04: a folder made read-only to provoke a failed write
        got = replay_os.windows_rules(self.r(pre=[dentry("$TMP/r", "0500")]), self.s, True)
        self.assertIn("folder without its owner's write bit ($TMP/r 0500)", got or "")
        self.assertIn("Windows does not enforce", got)
        got = replay_os.windows_state_rule(self.r(pre=[fentry(self.s, "$TMP/f", b"x", "0200")]))
        self.assertIn("file without its owner's read bit ($TMP/f 0200)", got or "")
        self.assertIn("folder without its owner's read bit", replay_os.windows_state_rule(self.r(pre=[dentry("$TMP/d", "0300")])))
        # a read-only file, a writable folder: Windows has both (the read-only attribute)
        self.assertIsNone(replay_os.windows_state_rule(self.r(pre=[fentry(self.s, "$TMP/f", b"x", "0444"),
                                                                    dentry("$TMP/d", "0755")])))

    def queue(self, cmd, stub=b"#!/bin/sh\nexit 0\n", mode="0755", gained=True, settings=None):
        pre, post = self.trace(b"", b"queue_cmd\n" if gained else b"lock\n")
        conf = settings if settings is not None else [cmd]
        files = [fentry(self.s, "$TMP/home/.claude/settings{}.json".format(i),
                        json.dumps({"pluginConfigs": {"x@m": {"options": {"queue_cmd": c}}}}).encode())
                 for i, c in enumerate(conf)]
        if stub is not None and cmd.startswith("$TMP/"):
            files.append(fentry(self.s, cmd, stub, mode))
        return self.r(pre=pre + files, post=post)

    def test_a_script_queue_cmd(self):
        r = self.queue("$TMP/bin/q-ok")
        got = replay_os.windows_rules(r, self.s, True)
        self.assertIn("runs $TMP/bin/q-ok, a #! script", got or "")
        self.assertIn("CreateProcess", got)
        self.assertEqual(replay_os.runs_script(r, self.s), "$TMP/bin/q-ok")
        # the rule holds in the hidden Git Bash leg too (no git on this machine's PATH)
        self.assertIn("runs $TMP/bin/q-ok, a #! script", replay_os.windows_rules(r, self.s, False) or "")
        # the trace gained no queue_cmd line: the call ran none
        self.assertIsNone(replay_os.windows_rules(self.queue("$TMP/bin/q-ok", gained=False), self.s, True))
        # a program that is not a #! script (a Windows build of the stub) applies
        self.assertIsNone(replay_os.runs_script(self.queue("$TMP/bin/q.exe", stub=b"MZ\x90\x00"), self.s))
        # AT-QA-02-04-skills: several settings files, one naming a script that is not executable
        # (queue.pm does not run it) and one naming the executable script that ran
        r = self.queue("$TMP/bin/queue", settings=["", "$TMP/bin/notexec", "$TMP/bin/queue"])
        r["pre"].append(fentry(self.s, "$TMP/bin/notexec", b"#!/bin/sh\nexit 0\n", "0600"))
        self.assertEqual(replay_os.runs_script(r, self.s), "$TMP/bin/queue")
        only_notexec = self.queue("$TMP/bin/notexec", mode="0600")
        self.assertIsNone(replay_os.runs_script(only_notexec, self.s))

    def test_a_fixture_script_queue_cmd(self):
        fix = tempfile.mkdtemp(prefix="replay-os-fix-")
        self.addCleanup(shutil.rmtree, fix, True)
        os.makedirs(os.path.join(fix, "bin"))
        with open(os.path.join(fix, "bin", "queue-stub"), "wb") as f:
            f.write(b"#!/bin/sh\n")
        with open(os.path.join(fix, "bin", "queue.exe"), "wb") as f:
            f.write(b"MZ")
        r = self.queue("$FIX/bin/queue-stub")
        self.assertIn("$FIX/bin/queue-stub, a #! script", replay_os.windows_rules(r, self.s, True, fix) or "")
        self.assertIsNone(replay_os.windows_rules(self.queue("$FIX/bin/queue.exe"), self.s, True, fix))
        self.assertIsNone(replay_os.runs_script(self.queue("$FIX/../x"), self.s, fix), "no path out of the fixtures")


class Modes(unittest.TestCase):
    """ROOT 7: on Windows a mode is its read-only bit."""

    def test_read_only(self):
        self.assertTrue(replay_os.read_only("0444"))
        self.assertTrue(replay_os.read_only("0555"))
        self.assertFalse(replay_os.read_only("0600"))
        self.assertFalse(replay_os.read_only("0777"))

    def diff(self, want, got, windows):
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$TMP/f", b"x", want)])
        b = rec(sb, post=[fentry(sb, "$TMP/f", b"x", got)])
        return normalize.diff_records(a, sa, b, sb, RULES, {}, pre=False, windows=windows)

    def test_windows_compares_the_read_only_bit(self):
        self.assertEqual(self.diff("0600", "0666", True), [])
        self.assertEqual(self.diff("0644", "0666", True), [])
        self.assertEqual(self.diff("0444", "0444", True), [])
        d = self.diff("0444", "0666", True)
        self.assertEqual(len(d), 1, d)
        self.assertIn("kind/mode file 0444 vs file 0666 (Windows: the read-only bit)", d[0])
        self.assertTrue(self.diff("0600", "0666", False), "unix compares the whole mode")


class RemoveTree(unittest.TestCase):
    """ROOT 7: read-only files and folders go, without the chmod program; nothing outside does."""

    @unittest.skipIf(os.name == "nt" or os.geteuid() == 0, "unix modes as a non-root user")
    def test_read_only_tree(self):
        base = tempfile.mkdtemp(prefix="replay-os-test-")
        self.addCleanup(shutil.rmtree, base, True)
        top = os.path.join(base, "tree")
        os.makedirs(os.path.join(top, "ro", "deep"))
        os.makedirs(os.path.join(top, "closed"))
        for p in (os.path.join(top, "ro", "f"), os.path.join(top, "ro", "deep", "g"), os.path.join(top, "closed", "h")):
            with open(p, "w") as f:
                f.write("x")
            os.chmod(p, 0o444)
        os.chmod(os.path.join(top, "ro", "deep"), 0o500)
        os.chmod(os.path.join(top, "ro"), 0o500)
        os.chmod(os.path.join(top, "closed"), 0o000)
        beside = os.path.join(base, "beside")
        os.makedirs(beside)
        os.chmod(beside, 0o500)
        self.addCleanup(os.chmod, beside, 0o700)
        replay_os.remove_tree(top)
        self.assertFalse(os.path.lexists(top))
        self.assertEqual(stat.S_IMODE(os.stat(beside).st_mode), 0o500)
        self.assertEqual(stat.S_IMODE(os.stat(base).st_mode) & 0o700, 0o700)
        replay_os.remove_tree(top)    # gone already: nothing to do

    @unittest.skipIf(os.name == "nt" or os.geteuid() == 0, "unix modes as a non-root user")
    def test_a_read_only_parent_stays_read_only(self):
        # the tree cannot be unlinked from its read-only parent: the parent is outside the tree,
        # so it is not loosened (and the tree stays)
        base = tempfile.mkdtemp(prefix="replay-os-test-")
        parent = os.path.join(base, "parent")
        top = os.path.join(parent, "tree")
        os.makedirs(top)
        os.chmod(parent, 0o500)
        self.addCleanup(shutil.rmtree, base, True)
        self.addCleanup(os.chmod, parent, 0o700)
        replay_os.remove_tree(top)
        self.assertEqual(stat.S_IMODE(os.stat(parent).st_mode), 0o500)
        self.assertTrue(os.path.isdir(top))

    def test_extended_path(self):
        """On Windows remove_tree walks the tree by its \\\\?\\ form, so a scenario's tree past 260
        characters (w-path-6-long-path) goes with LongPathsEnabled 0 too; elsewhere the path is
        only made absolute."""
        ext = replay_os.extended_path
        self.assertEqual(ext("C:\\Users\\a\\AppData\\Local\\Temp\\scen-1", True), "\\\\?\\C:\\Users\\a\\AppData\\Local\\Temp\\scen-1")
        self.assertEqual(ext("C:/Users/a/scen-1/./t", True), "\\\\?\\C:\\Users\\a\\scen-1\\t")
        self.assertEqual(ext("\\\\?\\C:\\x\\scen-1", True), "\\\\?\\C:\\x\\scen-1")
        self.assertEqual(ext("\\\\server\\share\\scen-1", True), "\\\\?\\UNC\\server\\share\\scen-1")
        if os.name != "nt":
            self.assertEqual(ext("/tmp/x/../scen-1"), "/tmp/scen-1")
            self.assertEqual(ext("/tmp/scen-1", False), "/tmp/scen-1")

    def test_helper_replay_uses_it(self):
        hr = load_replay()
        with open(os.path.join(HERE, "..", "helper-replay"), encoding="utf-8") as f:
            src = f.read()
        self.assertNotIn('"chmod"', src)
        self.assertIs(hr.replay_os.remove_tree, replay_os.remove_tree)


@unittest.skipIf(os.name == "nt", "stands in for Windows from unix")
class Replay(unittest.TestCase):
    """helper-replay with a stand-in helper (run_call replaced)."""

    def setUp(self):
        self.hr = load_replay()
        self.work = tempfile.mkdtemp(prefix="replay-windows-test-")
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
        real = self.hr.run_call
        self.hr.run_call = lambda argv, stdin, env, cwd: (self.calls.append((list(argv), dict(env))) or (0, b"", b""))
        self.addCleanup(setattr, self.hr, "run_call", real)
        self.addCleanup(setattr, self.hr, "WINDOWS", False)

    def record(self, pre=(), env=None, call=("status", "--sid")):
        r = rec(self.disk, call=call, pre=[dentry("$TMP"), dentry("$HOME"), dentry("$TMP/tmpdir")] + list(pre),
                env=dict(GOLDEN_ENV, **(env or {})), tmp_len=0)
        # what the call would have written when it ran: nothing, so the post-state is the pre-state
        r["post"]["changed"] = []
        r.update({"id": "T-WIN#1/1/1", "launcher": "$PLUGIN/scripts/x-store", "vars": {"HOME": "$TMP/home"}, "flags": {}})
        return r

    def replayer(self, *argv):
        rp = self.hr.Replayer(self.hr.parse(["--no-match-length"] + list(argv)))
        self.addCleanup(rp.close)
        return rp

    def test_cmd_helper_env_unix(self):
        rp = self.replayer("--helper", "cmd=port")
        rp.replay("rec.json", self.record(), self.blobs)
        (argv, env), = self.calls
        self.assertEqual(argv[:1], ["port"])
        self.assertEqual(env["STORE_PLUGIN_ROOT"], rp.plugin)
        self.assertTrue(os.path.isfile(os.path.join(env["STORE_PLUGIN_ROOT"], "scripts", rp.brand + "-store")))
        self.assertNotIn("TEMP", env)
        self.assertEqual(env["PATH"], "/usr/bin:/bin:/usr/sbin:/sbin", "the recorded PATH on unix")
        self.assertEqual(rp.replay("rec.json", self.record(), self.blobs), ("pass", []))
        del self.calls[:]
        self.replayer().replay("rec.json", self.record(), self.blobs)
        self.assertNotIn("STORE_PLUGIN_ROOT", self.calls[0][1], "the launcher sets it itself")

    def test_a_launcher_kept_in_the_state_on_windows(self):
        # `$TMP/x` decodes to `C:\T\replay-1/x` there: the call still ran a plugin copy kept in
        # its own state (ntpath's case and separators stand in for Windows')
        rp = self.replayer("--helper", "cmd=port")
        r = self.record()
        r["launcher"] = "$TMP/plugin/scripts/x-store"
        with mock.patch.object(callrec.os, "sep", "\\"), mock.patch.object(callrec.os.path, "normcase", ntpath.normcase):
            got = rp.command(r, {"TMP": rb"C:\T\replay-1"}, "C:\\T\\replay-1")
            self.assertEqual(rp.command(self.record(), {"TMP": rb"C:\T\replay-1", "PLUGIN": b"C:/stage/plugin"},
                                        "C:\\T\\replay-1")[0], ["port"])
        self.assertEqual(got, (None, "the call ran a plugin copy kept in its own state"))

    def test_windows_env_and_path(self):
        # a fixed PATH: the replay leaves out a folder holding a claude that is not a stub, and
        # refuses a call whose first claude is one, so the caller's own PATH would decide
        fixed = mock.patch.dict(os.environ, {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin"})
        fixed.start()
        self.addCleanup(fixed.stop)
        rp = self.replayer("--helper", "cmd=port")
        self.hr.WINDOWS = True
        state, diffs = rp.replay("rec.json", self.record(), self.blobs)
        self.assertEqual(state, "pass", diffs)
        (argv, env), = self.calls
        self.assertEqual(env["PATH"], os.environ.get("PATH", ""), "this machine's PATH")
        self.assertEqual((env["TEMP"], env["TMP"]), (os.path.dirname(os.path.dirname(env["HOME"])),) * 2)
        self.assertNotIn("TMPDIR", env)
        self.assertTrue(env["USERPROFILE"].endswith("home"), env)
        self.assertEqual(env["STORE_PLUGIN_ROOT"], replay_os.w_path_1(rp.plugin))

    def test_windows_temp_folder(self):
        # the folder that holds $TMP, for a record whose $TMP lay below /tmp and had the runner's TMPDIR; what stays in it is seen
        self.hr.WINDOWS = True
        for env, flags, name, left, state in (({}, {}, "c7", False, "pass"), ({}, {}, "c7", True, "fail"),
                                              ({}, {"tmp_in_repo": True}, "c7", False, "pass"), ({"TMPDIR": "$TMP/t2"}, {}, "c7", False, "pass")):
            seen = []

            def call(argv, stdin, e, cwd, left=left):
                seen.append(e)
                if left:
                    open(os.path.join(e["TEMP"], "x.tmp"), "w").close()
                return 0, b"", b""
            self.hr.run_call = call
            r = self.record(env=env)
            r.update(tmp_name=name, flags=flags)
            got, diffs = self.replayer("--helper", "cmd=port").replay("rec.json", r, self.blobs)
            self.assertEqual(got, state, diffs)
            tmp = os.path.dirname(seen[0]["HOME"])
            self.assertEqual(os.path.basename(tmp), name)
            if env or flags:
                self.assertEqual(seen[0]["TEMP"], seen[0]["TMPDIR"])
                self.assertTrue(seen[0]["TEMP"].startswith(tmp + "/"))
            else:
                self.assertEqual((seen[0]["TEMP"], seen[0].get("TMPDIR")), (os.path.dirname(tmp), None))
            self.assertEqual(diffs, ["left in the temp folder beside $TMP: x.tmp"] if left else [])

    def test_a_call_handed_to_perl(self):
        # its paths may be spelt as Git Bash's Perl does, and its pid record has no mark; else both are differences
        self.hr.WINDOWS = True
        ro = self.hr.replay_os
        for said, state in ((b"native\nto perl\n", "pass"), (b"native\n", "fail"), (None, "fail")):
            def call(argv, stdin, env, cwd, said=said):
                if said:
                    with open(env["STORE_TEST_ANSWER_OUT"], "wb") as f:
                        f.write(said)
                with open(os.path.join(cwd, "x.lock"), "w") as f:
                    f.write('{"host":"h","pid":7}\n')
                os.chmod(os.path.join(cwd, "x.lock"), 0o600)
                return 0, b"at /c/t/home\n", b""
            self.hr.run_call = call
            r = self.record()
            r["stdout"] = {"sha": self.disk.put(b"at $TMP/home\n")}
            r["post"]["changed"] = [fentry(self.disk, "$TMP/x.lock", b'{"host":"h","pid":7}\n')]
            rp = self.replayer("--helper", "cmd=port")
            # this Mac's folder stands for C:/t
            with mock.patch.object(ro, "windows_path_aliases", lambda b, msys=False, posix=(): [b"/c/t"] if msys and b.endswith(b"/c7") else []):
                r["tmp_name"] = "c7"
                got, diffs = rp.replay("rec.json", r, self.blobs)
            self.assertEqual(got, state, diffs)
            self.assertEqual([x for x in os.listdir(rp.work) if x.startswith("answer")], [])
        f = ro.tmp_spellings
        self.assertEqual(f(rb"C:\t\r1\home", ["C:\\t\\r1", "C:\\t", None, "D:/x"]), [b"/tmp/home", b"/tmp/r1/home"])
        self.assertEqual(f(b"C:/t2/x", ["C:\\t"]), [])
        # the value as the call was given it, of both separators (an option's folder, which `status` prints)
        v, rp = rb"C:\t\r1/c48", self.replayer("--helper", "cmd=port")
        for by_perl, name in (({"TEMP": "C:\\t"}, True), (None, False)):
            ph = rp.placeholders({"TMP": v}, by_perl)
            for got in (v, rb"c:\t\r1\c48", b"/c/t/r1/c48", rb"C:\\t\\r1/c48"):
                self.assertEqual(ph.encode(got + b"/hr") == b"$TMP/hr", name, (by_perl, got))
            self.assertEqual(ph.encode(b"C:/t/r1/c48/hr"), b"$TMP/hr")

    def test_a_working_folder_too_long_for_windows(self):
        def call(argv, stdin, env, cwd):
            e = OSError(20, "The directory name is invalid")
            e.winerror = 267
            raise e
        self.hr.run_call = call
        self.hr.WINDOWS = True
        r = self.record(pre=[dentry("$TMP/" + "a" * 250)])
        self.assertEqual(self.replayer("--helper", "cmd=port").replay("rec.json", r, self.blobs)[0], "fail")
        r["cwd"] = "$TMP/" + "a" * 250
        state, diffs = self.replayer("--helper", "cmd=port").replay("rec.json", r, self.blobs)
        self.assertEqual(state, "n/a:windows", diffs)

    def test_windows_path_without_config_dirs(self):
        # a review: a shell may put ~/.claude/<tool>/bin first on PATH (a tool's installer does); the
        # replay leaves such a folder out of this machine's PATH (as isolate.env() does) instead
        # of refusing every call that gets it. The folder need not exist: its text names it.
        if not isolate.REAL_HOMES:
            self.skipTest("no real home known here")
        cfg = os.path.join(isolate.REAL_HOMES[0], ".claude", "gsd-core", "bin")
        with mock.patch.dict(os.environ, {"PATH": cfg + ":/usr/bin:/bin"}):
            rp = self.replayer("--helper", "cmd=port")
            self.hr.WINDOWS = True
            state, diffs = rp.replay("rec.json", self.record(), self.blobs)
        self.assertEqual(state, "pass", diffs)
        (argv, env), = self.calls
        self.assertEqual(env["PATH"], "/usr/bin:/bin", "this machine's PATH without the .claude folder")

    def test_windows_na(self):
        rp = self.replayer("--helper", "cmd=port")
        self.hr.WINDOWS = True
        link = {"path": "$TMP/l", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": "home"}
        state, diffs = rp.replay("rec.json", self.record(pre=[link]), self.blobs)
        self.assertEqual(state, "n/a:windows")
        self.assertIn("symbolic link", diffs[0])
        state, diffs = rp.replay("rec.json", self.record(env={"PATH": "$TMP/bin:/usr/bin:/bin"}), self.blobs)
        self.assertEqual(state, "n/a:windows", diffs)
        # AT-E-10, AT-QA-02/03: the settings name $FIX/bin/queue-stub (a #! script) and the
        # trace gained a queue_cmd line; replay gives the rule its $FIX tree (here this repo's
        # tests/fixtures: the recording pins none)
        settings = json.dumps({"pluginConfigs": {"x@m": {"options": {"queue_cmd": "$FIX/bin/queue-stub"}}}}).encode()
        r = self.record(pre=[fentry(self.disk, "$TMP/home/.claude/settings.json", settings),
                             fentry(self.disk, "$TMP/trace-1.log", b"")])
        r["post"]["changed"] = [fentry(self.disk, "$TMP/trace-1.log", b"queue_cmd\n")]
        r["vars"]["FIX"] = "$REPO/tests/fixtures"
        state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "n/a:windows", diffs)
        self.assertIn("runs $FIX/bin/queue-stub, a #! script", diffs[0])
        rp.git_here = False
        pre = [fentry(self.disk, "$TMP/trace-1.log", b"")]
        r = self.record(pre=pre)
        r["post"]["changed"] = [fentry(self.disk, "$TMP/trace-1.log", b"git\n")]
        state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "n/a:windows")
        self.assertIn("hidden Git Bash leg", diffs[0])
        self.assertEqual(self.calls, [], "no N/A record ran")
        # the same records apply on unix
        self.hr.WINDOWS = False
        self.assertNotEqual(rp.replay("rec.json", self.record(pre=[link]), self.blobs)[0], "n/a:windows")

    def test_what_a_native_helper_owes_on_windows(self):
        ro = self.hr.replay_os
        rp = self.replayer("--helper", "cmd=port")
        self.assertTrue(rp.native)
        for h in ("perl", "cmd=C:/gitbash/bin/bash.exe x-store", "cmd=/usr/bin/perl main.pl"):
            self.assertFalse(self.replayer("--helper", h).native, h)
        # the cases that stand in for Git Bash's Perl, a script as the queue program, another
        # system's view of a native Windows record: each applies to no native helper there
        self.hr.WINDOWS = True
        r = self.record()
        r["env"]["STORE_TEST_CYGDRIVE"] = "$TMP/cyg"
        r2 = self.record(pre=[fentry(self.disk, "$TMP/x.lock", b'{"impl":"native-win","pid":7}')])
        for rec, why in ((r, "stands in for Git Bash's Perl"), (r2, "another system's view")):
            state, diffs = rp.replay("rec.json", rec, self.blobs)
            self.assertEqual(state, "n/a:windows")
            self.assertIn(why, diffs[0])
        # the OS's own answers, and no more than these
        new = {}

        def put(b):
            sha = self.hr.callrec.sha256(b)
            new[sha] = b
            return sha
        r = self.record()
        r["stdout"] = {"sha": put(b"a\nrestart on update: off (default)\n  install: x\n  then start sessions with: y\nb\n")}
        load = "$ROOT/.sessions/loads/1_2-3_0.1.28_aa.json"
        text = b'{"host":"h","machine":"0a1b","pid":1}'
        r["post"]["changed"] = [dict(kind="file", path=load, mode="0600", sha=put(text)),
                                dict(kind="file", path="$TMP/other", mode="0400", sha=put(text))]

        class Blobs:
            has, get = staticmethod(lambda s: s in new), staticmethod(lambda s: new[s])
        e = ro.native_expected(r, Blobs, put, True)
        self.assertEqual(new[e["stdout"]["sha"]], b"a\nrestart on update: not available on Windows yet\nb\n")
        a, b = e["post"]["changed"]
        self.assertEqual((new[a["sha"]], a["mode"]), (b'{"host":"h","pid":1}', "0600"))
        self.assertEqual((new[b["sha"]], b["mode"]), (text, "0600"))
        self.assertIs(ro.native_expected(r, Blobs, put, False), r)
        # a pid record of the recording helper's is this helper's own in the replay, its time kept
        d = os.path.join(tempfile.mkdtemp(prefix="replay-native-"), ".sessions", "by-pid")
        self.addCleanup(self.hr.shutil.rmtree, os.path.dirname(os.path.dirname(d)))
        os.makedirs(d)
        p = os.path.join(d, "1-2.live-ab.json")
        with open(p, "wb") as f:
            f.write(b'{"host":"h","pid":1}')
        os.utime(p, (1000, 1000))
        info = {p: {"kind": "file", "raw256": "x"}}
        ro.native_state(info)
        with open(p, "rb") as f:
            got = f.read()
        self.assertEqual(got, b'{"host":"h","impl":"native-win","pid":1}')
        self.assertEqual((os.stat(p).st_mtime, info[p]["raw256"]), (1000, self.hr.callrec.sha256(got)))
        self.assertEqual(ro.drop_impl(got), b'{"host":"h","pid":1}')
        # an owner in a job's row, blanks or none
        j = os.path.join(os.path.dirname(os.path.dirname(d)), "jobs.jsonl")
        with open(j, "wb") as f:
            f.write(b'{"owner": {"pid": 1, "lstart": "x"}}\n{"owner":{"pid":2}}\n')
        ro.native_state({j: {"kind": "file"}})
        with open(j, "rb") as f:
            self.assertEqual(f.read(), b'{"owner": {"impl":"native-win","pid": 1, "lstart": "x"}}\n{"owner":{"impl":"native-win","pid":2}}\n')
        # the scanned transcript's device in gsd-scan.json, both ways; no other number
        b = b'{"dev":66305,"ino":7,"n":66305,"devs":66305,"x":{"dev": 663051}}'
        there = ro.swap_dev(b, 66305, 18)
        self.assertEqual(there, b'{"dev":18,"ino":7,"n":66305,"devs":66305,"x":{"dev": 663051}}')
        self.assertEqual(ro.swap_dev(there, 18, 66305), b)
        self.assertEqual(ro.recorded_dev({"pre": [{"dev": 5}, {"dev": 5}, {"dev": 6}, {}]}), 5)

    def test_a_cmd_reference_gets_no_plugin_root(self):
        # --helper cmd=X --reference cmd=X: this replay is the stock reference (the launcher run
        # through bash.exe on Windows), which sets STORE_PLUGIN_ROOT itself on its native branch
        rp = self.replayer("--helper", "cmd=bash x-store", "--reference", "cmd=bash x-store")
        self.assertTrue(rp.is_stock)
        rp.replay("rec.json", self.record(), self.blobs)
        self.assertNotIn("STORE_PLUGIN_ROOT", self.calls[0][1])

    def test_windows_compares_the_read_only_bit_through_replay(self):
        # the restored file is 0600; the recording's post-state says 0644: on Windows both are
        # writable (no difference), on unix the mode differs; 0444 differs on both, but for a native
        # helper on Windows, which makes no file read-only (platform.json W-FS-1)
        rp = self.replayer("--helper", "cmd=port")
        for want, windows, state in (("0644", True, "pass"), ("0644", False, "fail"), ("0444", True, "pass"),
                                     ("0444", False, "fail")):
            r = self.record(pre=[fentry(self.disk, "$TMP/f", b"x", "0600")])
            r["post"]["changed"] = [fentry(self.disk, "$TMP/f", b"x", want)]
            self.hr.WINDOWS = windows
            got, diffs = rp.replay("rec.json", r, self.blobs)
            self.assertEqual(got, state, (want, windows, diffs))
            if state == "fail":
                self.assertIn("kind/mode", diffs[0])

    def pid1_record(self):
        """A record whose call names pid 1 as Claude Code's (HT-JV-* and AT-PR-* hold such): a
        by-pid session file and a pid member in its pre-state, and the call prints pid 1 and
        writes it to a file."""
        env = {"STORE_TEST_CLAUDE_PID": "1:$LSTART1", "TZ": "Etc/GMT-3"}
        live = "$HOME/.sessions/by-pid/1-1792580000.live-11111111.json"
        sess = b'{"pid": 1, "pid_lstart": "$LSTART1", "session_id": "11111111"}\n'
        r = self.record(pre=[dentry("$HOME/.sessions"), dentry("$HOME/.sessions/by-pid"), fentry(self.disk, live, sess)], env=env)
        r["vars"]["LSTART1"] = "external"
        r["stdout"]["sha"] = self.disk.put(b"claude_pid: 1\nstart: $LSTART1\n")
        r["post"]["changed"] = [fentry(self.disk, "$TMP/out.json", b'{"by_resume":{"pid:1:$LSTART1":1},"cc_pid":1}\n')]
        return r

    def pid1_helper(self, seen):
        """A helper that reads the seam and the session file and answers with the pid and start
        it was given, as identity.pm does under STORE_TEST_CLAUDE_PID."""
        def call(argv, stdin, env, cwd):
            pid, start = env["STORE_TEST_CLAUDE_PID"].split(":", 1)
            d = os.path.join(env["HOME"], ".sessions", "by-pid")
            names = os.listdir(d)
            with open(os.path.join(d, names[0]), "rb") as f:
                seen.append((pid, start, names, json.loads(f.read().decode())))
            with open(os.path.join(cwd, "out.json"), "wb") as f:
                f.write('{{"by_resume":{{"pid:{}:{}":1}},"cc_pid":{}}}\n'.format(pid, start, pid).encode())
            os.chmod(os.path.join(cwd, "out.json"), 0o600)
            return 0, "claude_pid: {}\nstart: {}\n".format(pid, start).encode(), b""
        return call

    def test_pid1_stand_in(self):
        seen = []
        self.hr.run_call = self.pid1_helper(seen)
        for argv, windows in ((["--pid1-stand-in"], False), ([], True)):
            self.hr.WINDOWS = windows
            rp = self.replayer("--helper", "cmd=port", *argv)
            self.assertIsNotNone(rp.pid1)
            state, diffs = rp.replay("rec.json", self.pid1_record(), self.blobs)
            self.assertEqual(state, "pass", diffs)
            si = rp.pid1.get()[0]
            pid, start, names, sess = seen[-1]
            self.assertEqual(int(pid), si.pid)
            self.assertNotEqual(si.pid, 1)
            self.assertEqual(start, si.text("Etc/GMT-3"), "$LSTART1 is the stand-in's start in the record's zone")
            self.assertEqual(names, ["{}-1792580000.live-11111111.json".format(si.pid)])
            self.assertEqual((sess["pid"], sess["pid_lstart"]), (si.pid, start))
            os.kill(si.pid, 0)
            proc = si.proc
            rp.close()
            self.assertIsNotNone(proc.returncode, "the stand-in ends with the replayer")
        # the same replay with the stand-in's pid not read back fails: the back-swap is what passes it
        self.hr.WINDOWS = False
        rp = self.replayer("--helper", "cmd=port", "--pid1-stand-in")
        real = replay_os.swap_pid
        with mock.patch.object(self.hr.replay_os, "swap_pid", lambda b, old, new: b if new == 1 else real(b, old, new)):
            state, diffs = rp.replay("rec.json", self.pid1_record(), self.blobs)
        self.assertEqual(state, "fail", diffs)

    def test_pid1_unchanged_on_unix(self):
        seen = []
        self.hr.run_call = self.pid1_helper(seen)
        rp = self.replayer("--helper", "cmd=port")
        self.assertIsNone(rp.pid1)
        state, diffs = rp.replay("rec.json", self.pid1_record(), self.blobs)
        self.assertEqual(state, "pass", diffs)
        self.assertEqual(seen[-1][0], "1")
        self.assertEqual(seen[-1][2], ["1-1792580000.live-11111111.json"])

    def test_pid1_na_without_a_stand_in(self):
        self.hr.WINDOWS = True
        with mock.patch.object(self.hr.replay_os, "stand_in_argv", lambda h, w: (["/nonexistent/bash.exe", "-c", "x"], True)):
            rp = self.replayer("--helper", "cmd=C:/Git/bin/bash.exe $PLUGIN/scripts/x-store")
            self.assertEqual(rp.pid1.why[:len("cannot start")], "cannot start", "an MSYS stand-in starts at once")
            state, diffs = rp.replay("rec.json", self.pid1_record(), self.blobs)
        self.assertEqual(state, "n/a:pid1", diffs)
        self.assertIn("no process has on Windows", diffs[0])
        self.assertIn("cannot start /nonexistent/bash.exe", diffs[0])
        self.assertEqual(self.calls, [])
        # a record without the seam is not touched
        self.assertEqual(rp.replay("rec.json", self.record(), self.blobs)[0], "pass")
        # run_in, which the stock oracle calls directly, does not go on without a stand-in
        del self.calls[:]
        got = rp.run_in("rec.json", self.pid1_record(), self.blobs, self.work)
        self.assertEqual(got[0], "n/a:pid1", got)
        self.assertEqual(self.calls, [])

    def test_pid1_na_fails_the_run(self):
        # a stand-in that cannot start is the tool's failure: a WARN line, REPLAY: FAIL, exit 3 (which no
        # run alone of a failed record settles: test_replay_known test_no_run_alone)
        self.hr.WINDOWS = True
        pairs = [("a.json", self.pid1_record()), ("b.json", self.record())]
        pairs[1][1]["id"] = "T-WIN#2/1/1"
        a = self.hr.parse(["--no-match-length", "--records", self.work, "--helper", "cmd=port"])
        out = io.StringIO()
        with mock.patch.object(self.hr.replay_os, "stand_in_argv", lambda h, w: (["/nonexistent/x.exe"], False)), \
                mock.patch.object(self.hr.callrec, "iter_records", lambda root: iter(pairs)), contextlib.redirect_stdout(out):
            code = self.hr.run_records(a)
        self.assertEqual(code, 3, out.getvalue())
        self.assertRegex(out.getvalue(), r"(?m)^N/A T-WIN#1/1/1: its call reads pid 1")
        self.assertRegex(out.getvalue(), r"(?m)^WARN: 1 record that read pid 1 did not run: no stand-in for pid 1 "
                                         r"\(cannot start /nonexistent/x\.exe")
        self.assertRegex(out.getvalue(), r"(?m)^REPLAY: FAIL \(2 records: 1 pass, 0 fail, 1 not applicable")

    def known_run(self, rows, *more, helper="cmd=port"):
        """run_records over two records, the first of which differs: (exit, output)."""
        pairs = [("a.json", self.record()), ("b.json", self.record())]
        pairs[1][1]["id"] = "T-WIN#2/1/1"
        pairs[0][1]["exit"] = 9
        pairs[0][1]["id"] = "T-OTHER#1/2/1"
        p = os.path.join(self.work, "known.json")
        with open(p, "w", encoding="utf-8") as f:
            json.dump({"known": rows}, f)
        a = self.hr.parse(["--no-match-length", "--records", self.work, "--helper", helper, "--known", p] + list(more))
        out = io.StringIO()
        with mock.patch.object(self.hr.callrec, "iter_records", lambda root: iter(pairs)), contextlib.redirect_stdout(out):
            return self.hr.run_records(a), out.getvalue()

    def test_known_differences(self):
        row = {"record": "T-OTHER/2/1", "command": "status", "reason": "as the test wants", "differs": ["exit 9 vs 0"]}
        self.assertEqual(self.hr.known_key("U-06 (a #3)#377/34/1"), "U-06 (a #3)/34/1")
        self.assertEqual(self.hr.known_key("HOOK-LAZY-01#266/full-1/1"), "HOOK-LAZY-01/full-1/1")
        code, out = self.known_run([row])
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^KNOWN T-OTHER#1/2/1: exit 9 vs 0 \(as the test wants\)")
        self.assertRegex(out, r"(?m)^REPLAY: PASS \(2 records: 1 pass, 0 fail, 1 known")
        # a difference that no entry names; a named record that passes; another call; Perl's own replay
        other = dict(row, record="T-WIN/1/1")
        for rows, want in (([], r"^FAIL T-OTHER#1/2/1: exit 9"), ([row, other], r"^FAIL T-WIN#2/1/1: it passes, and --known"),
                           ([dict(row, differs=["exit 8 vs 0"])], r"^FAIL T-OTHER#1/2/1: --known does not name this difference: exit 9 vs 0"),
                           ([dict(row, command="status x")], r"^FAIL T-OTHER#1/2/1: --known names this record for `status x`")):
            code, out = self.known_run(rows)
            self.assertEqual(code, 1, out)
            self.assertRegex(out, "(?m)" + want)
        code, out = self.known_run([row], helper="perl")
        self.assertEqual(code, 1, out)
        # no pattern, no second naming, nothing left out
        for rows in ([dict(row, record="T-.*/2/1"), row], [row, row], [dict(row, reason=" ")], [dict(row, leg="both")],
                     [row, dict(row, leg="hidden")], [{"record": "x", "command": "y"}]):
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertRaises(SystemExit, self.known_run, rows)

    def writes(self, files, out=b"", code=0):
        """A helper that writes files ({name: bytes}) into its working folder, and answers out and code."""
        def call(argv, stdin, env, cwd):
            for name, b in files.items():
                p = os.path.join(cwd, *name.split("/"))
                os.makedirs(os.path.dirname(p), 0o700, True)
                with open(p, "wb") as f:
                    f.write(b)
                os.chmod(p, 0o600)
            return code, out, b""
        self.hr.run_call = call

    def test_how_often_a_native_helper_starts_git(self):
        # the `git` lines of the step trace alone are left out, for a native helper alone
        trace = b"sweep\ngit\ngit\nqueue_cmd\n"
        for got, helper, state in ((b"sweep\nqueue_cmd\n", "cmd=port", "pass"), (b"git\n" * 5 + b"sweep\ngit\nqueue_cmd\n", "cmd=port", "pass"),
                                   (trace, "cmd=port", "pass"), (b"sweep\ngit\n", "cmd=port", "fail"),
                                   (b"queue_cmd\ngit\nsweep\n", "cmd=port", "fail"), (b"sweep\nqueue_cmd\ngitx\n", "cmd=port", "fail"),
                                   (None, "cmd=port", "fail"), (b"sweep\nqueue_cmd\n", "perl", "fail")):
            rp = self.replayer("--helper", helper)
            self.writes({} if got is None else {"trace-1.log": got})
            r = self.record(env=dict(GOLDEN_ENV))
            r["post"]["changed"] = [fentry(self.disk, "$TMP/trace-1.log", trace)]
            self.assertEqual(rp.replay("rec.json", r, self.blobs)[0], state, (got, helper))
        # one that held nothing but `git` is no file then, on either side
        for want, got, out, state in ((b"git\ngit\n", None, b"", "pass"), (None, b"git\n", b"", "pass"), (b"git\n", None, b"x", "fail"),
                                      (None, b"git\nx\n", b"", "fail")):
            rp = self.replayer("--helper", "cmd=port")
            self.writes({} if got is None else {"trace-1.log": got}, out)
            r = self.record(env=dict(GOLDEN_ENV))
            r["post"]["changed"] = [] if want is None else [fentry(self.disk, "$TMP/trace-1.log", want)]
            state_, diffs = rp.replay("rec.json", r, self.blobs)
            self.assertEqual(state_, state, diffs)
            self.assertEqual(rp.used.get("native-git-starts"), 1)

    def test_a_repository_too_deep_does_not_apply(self):
        repo = "$TMP/" + "/".join("d" * 60 for _ in range(4))
        path = repo + "/.git/objects/0d/" + "8" * 38
        files = [dentry(path[:i]) for i, c in enumerate(path) if c == "/"] + [fentry(self.disk, path, b"x")]
        for windows, trace, state in ((True, b"git\n", "n/a:windows"), (True, b"sweep\n", "pass"), (False, b"git\n", "pass")):
            self.hr.WINDOWS = windows
            rp = self.replayer("--helper", "cmd=port")
            r = self.record(pre=files, env=dict(GOLDEN_ENV))
            r["cwd"] = repo
            r["post"]["changed"] = [fentry(self.disk, "$TMP/trace-1.log", trace)]
            self.writes({"../../../../trace-1.log": trace})
            got = rp.replay("rec.json", r, self.blobs)
            self.assertEqual(got[0], state, got)
            if windows and state != "pass":
                self.assertIn("files past 260 characters", got[1][0])

    def test_the_modules_that_perl_loads_late(self):
        # the recorded side's lines alone are left out, for a native helper alone
        load = b"hook-lazy-load rows::add\n"
        for want, got, helper, state in ((load, None, "cmd=port", "pass"), (b"sweep\n" + load, b"sweep\n", "cmd=port", "pass"),
                                         (load + b"git\n", b"git\ngit\n", "cmd=port", "pass"), (b"sweep\n" + load, None, "cmd=port", "fail"),
                                         (None, load, "cmd=port", "fail"), (load, load, "cmd=port", "fail"), (load, None, "perl", "fail")):
            rp = self.replayer("--helper", helper)
            self.writes({} if got is None else {"trace-1.log": got})
            r = self.record(env=dict(GOLDEN_ENV))
            r["post"]["changed"] = [] if want is None else [fentry(self.disk, "$TMP/trace-1.log", want)]
            state_, diffs = rp.replay("rec.json", r, self.blobs)
            self.assertEqual(state_, state, (want, got, helper, diffs))
            self.assertEqual(rp.used.get("native-no-perl-modules"), 1 if want and helper != "perl" else None)

    def test_the_plugins_own_queue_program(self):
        # `queue` on the plugin's example, a #! script: no native helper on Windows starts it
        ro = self.hr.replay_os
        r = self.record(call=["queue", "check", "$PLUGIN/assets/examples/queue-folder.sh"])
        plugin = os.path.join(HERE, "..", "..", "plugin")
        self.assertIn("(W-PROC-4)", ro.native_rules(r, self.blobs, None, plugin) or "")
        self.assertIsNone(ro.native_rules(r, self.blobs))
        r["call"][2] = "$PLUGIN/assets/examples/no-such"
        self.assertIsNone(ro.native_rules(r, self.blobs, None, plugin))

    def test_a_pid_record_without_its_mark(self):
        self.hr.WINDOWS = True
        lock = "$TMP/x.lock"
        for got, state in ((b'{"host":"h","impl":"native-win","pid":7}\n', "pass"), (b'{"host":"h","pid":7}\n', "fail")):
            rp = self.replayer("--helper", "cmd=port")
            self.writes({"x.lock": got})
            r = self.record()
            r["post"]["changed"] = [fentry(self.disk, lock, b'{"host":"h","pid":7}\n')]
            got_, diffs = rp.replay("rec.json", r, self.blobs)
            self.assertEqual(got_, state, diffs)
            if state == "fail":
                self.assertEqual(diffs, ['post "$TMP/x.lock": a pid record without "impl":"native-win" (W-LOCK-4)'])
        # one that lay elsewhere before the call, as the case wrote it, and was moved there
        rp = self.replayer("--helper", "cmd=port")
        self.writes({"x.lock": b'{"host":"h","pid":7}\n'})
        r = self.record(pre=[fentry(self.disk, "$TMP/live", b'{"host":"h","pid":7}\n')])
        r["post"]["changed"] = [fentry(self.disk, lock, b'{"host":"h","pid":7}\n')]
        self.assertEqual(rp.replay("rec.json", r, self.blobs), ("pass", []))
        # in no other text is the mark taken out
        for name, out in (("log.jsonl", b""), ("y", b'{"impl":"native-win","pid":7}')):
            rp = self.replayer("--helper", "cmd=port")
            self.writes({name: b'{"impl":"native-win","pid":7}\n'}, out)
            r = self.record()
            r["post"]["changed"] = [fentry(self.disk, "$TMP/" + name, b'{"pid":7}\n')]
            self.assertEqual(rp.replay("rec.json", r, self.blobs)[0], "fail", name)

    def test_prune_and_risk_on_windows(self):
        ro = self.hr.replay_os
        # the words are the helper's own
        lib = os.path.join(HERE, "..", "..", "plugin", "helper", "lib", "skills")
        for name, text in (("prune.pm", ro.PRUNE_REFUSED), ("risk.pm", ro.RISK_ASKS)):
            with open(os.path.join(lib, name), encoding="utf-8") as f:
                src = f.read()
            for ln in text.decode().splitlines()[1:]:
                self.assertIn("'{}'".format(ln[len("note: "):] if ln.startswith("note: ") else ln), src)
        gone = fentry(self.disk, "$TMP/old", b"x")
        listed = b"prune: deleting the files listed\n"

        def run(call, was, out, code=0, files=None, windows=True, recorded=0, left=None):
            self.hr.WINDOWS = windows
            rp = self.replayer("--helper", "cmd=port")
            self.writes(files or {}, out, code)
            r = self.record(pre=[gone])
            r.update(call=call, exit=recorded)
            r["stdout"] = {"sha": self.disk.put(was)}
            r["post"]["changed"] = left or []
            r["post"]["removed"] = ["$TMP/old"] if call == ["prune", "--apply"] else []
            return rp.replay("rec.json", r, self.blobs)
        self.assertEqual(run(["prune", "--apply"], listed, ro.PRUNE_REFUSED, 3)[0], "pass")
        self.assertEqual(run(["prune"], b"REFUSED: plan-changed\n", ro.PRUNE_REFUSED, 3, recorded=3)[0], "pass")
        self.assertEqual(run(["prune"], listed, ro.PRUNE_REFUSED, 3, files={"row": b"x"})[0], "fail")       # it wrote
        self.assertEqual(run(["prune"], listed, listed)[0], "fail")                                        # it listed
        self.assertEqual(run(["prune"], listed, ro.PRUNE_REFUSED, 3, windows=False)[0], "fail")
        said = b"REFUSED: protected-root\nx\n"
        self.assertEqual(run(["prune"], said, said, 3, recorded=3)[0], "pass")
        self.assertEqual(run(["prune"], said, ro.PRUNE_REFUSED, 3, recorded=3)[0], "fail")
        row = b'{"ev":"risk","source":"foreign","result":"%s","classes":[%s]}\n'
        before = row % (b"none", b"")
        log = lambda last: {"w.jsonl": before + last}                                                       # noqa: E731
        left = [fentry(self.disk, "$TMP/w.jsonl", before + before)]
        none = b"risk: none (read-only)\n"
        self.assertEqual(run(["risk"], none, ro.RISK_ASKS, files=log(row % (b"ask", b'"opaque"')), left=left)[0], "pass")
        self.assertEqual(run(["risk"], none, none, files=log(before), left=left)[0], "fail")
        self.assertEqual(run(["risk"], none, ro.RISK_ASKS, files=log(before), left=left)[0], "fail")
        self.assertEqual(run(["risk"], none, none, files=log(before), left=left, windows=False)[0], "pass")
        ask = b"risk: ask (gate)\n"
        self.assertEqual(run(["risk"], ask, ask)[0], "pass")
        self.assertEqual(run(["risk"], ask, ro.RISK_ASKS)[0], "fail")

    def test_each_difference_of_a_record(self):
        f = normalize.every_line_diff
        self.assertEqual(f(b"a\nb\nc\nd", b"a\nx\nc\nd\ne"), ["- b", "+ x", "+ e"])
        g = normalize.every_value_diff
        self.assertEqual(g({"a": 1, "b": [1, 2], "c": "x"}, {"a": 2, "b": [1, 3], "d": None}),
                         ["- $.a: 1", "+ $.a: 2", "- $.b[1]: 2", "+ $.b[1]: 3", '- $.c: "x"', "+ $.d: null"])
        self.assertEqual(g([1, {"k": 2}, 3], [{"k": 2}, 4]), ["- $[]: 1", "- $[2..][0]: 3", "+ $[2..][0]: 4"])
        self.assertEqual(g({"t": "a\nb\nc"}, {"t": "a\nx\nc"}), ["- $.t: b", "+ $.t: x"])
        # a second difference behind the first one of a file
        rp = self.replayer("--helper", "cmd=port")
        rp.every = {}
        self.writes({"t": b"A\nb\nC\n"}, b"y\n", 3)
        r = self.record()
        r["post"]["changed"] = [fentry(self.disk, "$TMP/t", b"a\nb\nc\n")]
        state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual((state, len(diffs)), ("fail", 3))
        self.assertEqual(rp.every[r["id"]], ["exit 0 vs 3", "stdout: + y"] + ['post "$TMP/t": content: ' + x for x in ("- a", "+ A", "- c", "+ C")])

    def test_a_call_that_did_nothing(self):
        # one difference, whatever the recorded call printed and wrote; any sign of work or another exit is named as ever
        for files, out, code, one in (({}, b"", 0, True), ({}, b"x", 0, False), ({}, b"", 3, False), ({"u": b"1"}, b"", 0, False),
                                      ({"kept": b"old\n"}, b"", 0, False), ({"d/u": b""}, b"", 0, False)):
            rp = self.replayer("--helper", "cmd=port")
            rp.every = {}
            self.writes(files, out, code)
            r = self.record()
            r["pre"] = [fentry(self.disk, "$TMP/kept", b"old\n")]
            r["post"]["changed"] = [fentry(self.disk, "$TMP/t", b"a\nb\n")]
            self.assertEqual(rp.replay("rec.json", r, self.blobs)[0], "fail")
            self.assertEqual(rp.every[r["id"]] == [self.hr.NOTHING_DONE], one, rp.every)

    def test_a_file_put_aside_and_written_anew(self):
        # the old file keeps its time under its new name, whatever second that is in; one written there in its stead fails
        for how, state in ((lambda p: os.rename(p, p + ".bad"), "pass"), (lambda p: open(p + ".bad", "w").close(), "fail")):
            def call(argv, stdin, env, cwd, how=how):
                p = os.path.join(cwd, "a.json")
                how(p)
                with open(p + ".new", "w") as f:
                    f.write("{}")
                os.chmod(p + ".new", 0o600)
                os.chmod(p + ".bad", 0o600)
                os.rename(p + ".new", p)
                return 0, b"", b""
            self.hr.run_call = call
            r = self.record()
            r["flags"]["mtime_exact"] = True
            old = dict(fentry(self.disk, "$TMP/a.json", b""), ino=5, dev=1, mtime_rel=-0.5, raw256=self.hr.callrec.sha256(b""))
            r["pre"].append(old)
            r["post"]["changed"] = [dict(fentry(self.disk, "$TMP/a.json", b"{}"), ino=6, dev=1, mtime_rel=0.01),
                                    dict(old, path="$TMP/a.json.bad")]
            got, diffs = self.replayer("--helper", "cmd=port").replay("rec.json", r, self.blobs)
            self.assertEqual(got, state, diffs)

    def test_shares_of_the_records(self):
        a = self.hr.parse(["--records", self.work, "--share", "2/3", "--procs", "1"])
        self.assertEqual((a.share, a.procs), ((2, 3), 1))
        for bad in (["--share", "4/3"], ["--share", "3"], ["--procs", "0"], ["--procs", "1/2"]):
            with contextlib.redirect_stderr(io.StringIO()):
                self.assertRaises(SystemExit, self.hr.parse, bad)
        code, out = self.known_run([], "--share", "2/2")
        self.assertRegex(out, r"(?m)^REPLAY: PASS \(1 records: 1 pass")
        self.assertEqual(code, 0)

    def test_the_log_folder_s_size(self):
        f = self.hr.replay_os.same_watch_mb
        t = b'{"session":{"watch_mb":{"at":1,"mb":%s},"x":1}}'
        self.assertEqual(f(t % b"0.0135459899902344", t % b"0.0136127471923828"), t % b"0.0135459899902344")
        self.assertEqual(f(t % b"0.0135", t % b"0.0145"), t % b"0.0145")
        self.assertEqual(f(b"{}", t % b"0.01"), t % b"0.01")

    def test_pid1_kept_by_pid_file_reads_back(self):
        # the by-pid session file the call leaves alone still counts as kept: its restored
        # entry's path is read back to pid 1 (all 100 d4 seam records hold one)
        seen = []
        self.hr.run_call = self.pid1_helper(seen)
        rp = self.replayer("--helper", "cmd=port", "--pid1-stand-in")
        r = self.pid1_record()
        r["flags"]["mtime_exact"] = True
        for e in r["pre"]:
            if "by-pid" in e["path"]:
                e["mtime_rel"] = -100.25
        state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "pass", diffs)

    def test_pid1_every_site(self):
        # the stand-in's pid goes forward into the stdin and a link's target, and comes back as
        # 1 from stderr, a written file, a link's target and a path
        def call(argv, stdin, env, cwd):
            pid, start = env["STORE_TEST_CLAUDE_PID"].split(":", 1)
            got = json.loads(stdin.decode())
            try:
                with open(os.path.join(env["HOME"], "cur"), "rb") as f:     # through the link
                    via = json.loads(f.read().decode())["pid"]
            except OSError:
                via = "missing"
            with open(os.path.join(cwd, "out.json"), "wb") as f:
                f.write('{{"cc_pid":{},"stdin_pid":{},"via_pid":{},"same":{}}}\n'.format(
                    pid, got["pid"], json.dumps(via), json.dumps(str(got["pid"]) == pid)).encode())
            os.chmod(os.path.join(cwd, "out.json"), 0o600)
            os.symlink(".sessions/by-pid/{}-1792580000.live-11111111.json".format(pid), os.path.join(env["HOME"], "new"))
            return 0, "claude_pid: {}\nstart: {}\n".format(pid, start).encode(), "claude_pid: {}\n".format(got["pid"]).encode()
        self.hr.run_call = call
        r = self.pid1_record()
        link = ".sessions/by-pid/1-1792580000.live-11111111.json"
        r["pre"].append({"path": "$HOME/cur", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": link})
        r["stdin"]["sha"] = self.disk.put(b'{"hook_event_name": "Stop", "pid": 1}')
        r["stderr"]["sha"] = self.disk.put(b"claude_pid: 1\n")
        r["post"]["changed"] = [fentry(self.disk, "$TMP/out.json", b'{"cc_pid":1,"stdin_pid":1,"via_pid":1,"same":true}\n'),
                                {"path": "$HOME/new", "kind": "link", "mode": "0755", "mtime_rel": 0, "target": link}]
        state, diffs = self.replayer("--helper", "cmd=port", "--pid1-stand-in").replay("rec.json", r, self.blobs)
        self.assertEqual(state, "pass", diffs)
        # each site checked: with no swap there, the same replay fails
        real = replay_os.swap_pid
        skip = {"stdin": lambda b, new: new != 1 and b.startswith(b'{"hook_event_name"'),
                "stderr": lambda b, new: new == 1 and b.startswith(b"claude_pid: ") and b.count(b"\n") == 1,
                "link forward": lambda b, new: new not in (0, 1) and b.startswith(b".sessions/by-pid/"),
                "link back": lambda b, new: new == 1 and b.startswith(b".sessions/by-pid/")}
        for site, off in skip.items():
            with mock.patch.object(self.hr.replay_os, "swap_pid",
                                   lambda b, old, new, off=off: b if off(b, new) else real(b, old, new)):
                state, diffs = self.replayer("--helper", "cmd=port", "--pid1-stand-in").replay("rec.json", r, self.blobs)
            self.assertEqual(state, "fail", (site, diffs))

    def test_pid1_outside_the_seam(self):
        # a record under another seam whose pre-state names pid 1 (a session file with
        # "pid":1 and $LSTART1): the helper checks pid 1 from the file, so it gets the stand-in
        def call(argv, stdin, env, cwd):
            with open(os.path.join(env["HOME"], "sess.json"), "rb") as f:
                s = json.loads(f.read().decode())
            try:
                os.kill(s["pid"], 0)
                live = "yes"
            except OSError:
                live = "no"
            return 0, "pid: {} live={} start={}\n".format(s["pid"], live, s["pid_lstart"]).encode(), b""
        self.hr.run_call = call
        r = self.record(pre=[fentry(self.disk, "$HOME/sess.json", b'{"pid":1,"pid_lstart":"$LSTART1"}')],
                        env={"STORE_TEST_CLAUDE_PID": "424242:Wed Oct 28 15:20:00 2026", "TZ": "Etc/GMT-3"})
        r["vars"]["LSTART1"] = "external"
        r["stdout"]["sha"] = self.disk.put(b"pid: 1 live=yes start=$LSTART1\n")
        rp = self.replayer("--helper", "cmd=port", "--pid1-stand-in")
        state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "pass", diffs)
        # pid 1 there as on Windows (not alive, the 1970 start): a difference
        dead = self.replayer("--helper", "cmd=port")
        dead.lstarts = lambda tz: {"LSTART1": b"Thu Jan  1 00:00:00 1970", "RUNNER_LSTART": b"x"}
        with mock.patch.object(self.hr.os, "kill", side_effect=OSError):
            self.assertEqual(dead.replay("rec.json", r, self.blobs)[0], "fail")

    def test_pid1_record_holding_the_stand_ins_pid(self):
        # a record that already holds the stand-in's pid (a recorded writer's) gets one of its own
        seen = []
        self.hr.run_call = self.pid1_helper(seen)
        rp = self.replayer("--helper", "cmd=port", "--pid1-stand-in")
        shared = rp.pid1.get()[0]
        r = self.pid1_record()
        r["pre"].append(fentry(self.disk, "$HOME/lock.json", '{{"pid": {}}}'.format(shared.pid).encode()))
        state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "pass", diffs)
        self.assertNotIn(int(seen[-1][0]), (1, shared.pid))
        os.kill(shared.pid, 0)
        with self.assertRaises(OSError, msg="the record's own stand-in ended with its replay"):
            os.kill(int(seen[-1][0]), 0)
        # and none at all: N/A, saying why
        with mock.patch.object(rp.pid1, "spare", lambda ok: (None, "4 stand-ins in a row ...")):
            state, diffs = rp.replay("rec.json", r, self.blobs)
        self.assertEqual(state, "n/a:pid1")
        self.assertIn("already holds pid {}".format(shared.pid), diffs[0])

    def test_pid1_start_must_differ_from_this_process(self):
        # the replayer's Pid1 redoes a stand-in whose start text is $RUNNER_LSTART's: both in
        # this process's zone (Dev-1-jobs-stream #134/15/1), which here is not UTC
        rp = self.replayer("--helper", "cmd=port", "--pid1-stand-in")
        start = 1793190000
        old = os.environ.get("TZ")
        os.environ["TZ"] = "Etc/GMT-3"
        time.tzset()
        try:
            rp.machine["RUNNER_LSTART"] = replay_os.lstart_text(start, None).encode()
            same = mock.Mock(text=lambda tz: replay_os.lstart_text(start, tz))
            later = mock.Mock(text=lambda tz: replay_os.lstart_text(start + 1, tz))
            self.assertTrue(rp.pid1.clash(same))
            self.assertFalse(rp.pid1.clash(later))
        finally:
            if old is None:
                del os.environ["TZ"]
            else:
                os.environ["TZ"] = old
            time.tzset()

    def test_runner_lstart_on_windows(self):
        # on Windows $RUNNER_LSTART is this process's start from the OS (as the stand-in's), so
        # it differs from $LSTART1's; pid 1 has none there
        self.hr.WINDOWS = True
        with mock.patch.object(self.hr.replay_os, "process_start", lambda pid: 1793190000):
            self.assertEqual(self.hr.lstart(os.getpid(), "Etc/GMT-3"), "Wed Oct 28 15:20:00 2026")
            self.assertIsNone(self.hr.lstart(1, "UTC"))
        with mock.patch.object(self.hr.replay_os, "process_start", lambda pid: None):
            self.assertIsNone(self.hr.lstart(os.getpid(), "UTC"))

    def test_pid1_stock_oracle_gets_the_stand_in(self):
        rp = self.replayer("--helper", "cmd=port", "--pid1-stand-in")
        self.assertTrue(rp.stock().args.pid1_stand_in)
        self.assertIsNotNone(rp.stock().pid1)
        self.assertIsNone(self.replayer("--helper", "cmd=port").stock().pid1)

    def msys_replayer(self, helper="cmd=C:/Git/bin/bash.exe $PLUGIN/scripts/x-store"):
        self.hr.WINDOWS = True
        with mock.patch.object(self.hr.replay_os, "stand_in_argv", lambda h, w: (["/nonexistent/x.exe"], False)):
            return self.replayer("--helper", helper)

    def test_git_bash_spellings_encode_back(self):
        # what the MSYS runtime and JSON make of the replay's Windows paths reads as the record's,
        # under an MSYS helper (Git Bash's bash.exe running the sh launcher)
        rp = self.msys_replayer()
        self.assertTrue(rp.msys)
        values = {"TMP": rb"C:\T\replay-1\c7", "HOME": rb"C:\T\replay-1\c7/home"}
        got = rp.placeholders(values).encode(
            rb'{"handoff":"C:\\T\\replay-1\\c7/x.md","cwd":"/c/T/replay-1/c7/repo",'
            rb'"home":"/c/T/replay-1/c7/home/.claude","w":"C:/T/replay-1/c7/home","l":"c:\T\replay-1\c7/l"}')
        self.assertEqual(got, b'{"handoff":"$TMP/x.md","cwd":"$TMP/repo","home":"$HOME/.claude","w":"$HOME","l":"$TMP/l"}')
        # with /tmp mounted on the temp folder, cygpath's spelling encodes back too
        rp.msys_paths = mock.Mock(spell=lambda paths, count=False: {p: b"/tmp/" + p[5:].replace(b"\\", b"/") for p in paths
                                                       if p.startswith(b"C:\\T\\")})
        self.assertEqual(rp.placeholders(values).encode(b"/tmp/replay-1/c7/home/x /tmp/replay-1/c7/tmpdir/y"),
                         b"$HOME/x $TMP/tmpdir/y")
        self.hr.WINDOWS = False
        self.assertEqual(rp.placeholders({"TMP": rb"C:\T\replay-1\c7"}).encode(b"/c/T/replay-1/c7"),
                         b"/c/T/replay-1/c7", "unix keeps its own spellings")

    def test_a_native_helpers_spellings_stay_differences(self):
        # W-PATH-1 is the native helper's contract: its /c/..., C:\\..., c:\... and /tmp/... stay
        # as printed; only C:/... encodes
        rp = self.msys_replayer("cmd=C:/winkit/kit/bin/store-windows-amd64.exe")
        self.assertFalse(rp.msys)
        self.assertIsNone(rp.msys_paths)
        ph = rp.placeholders({"TMP": rb"C:\T\replay-1\c7"})
        for out in (b"/c/T/replay-1/c7/repo", rb"C:\\T\\replay-1\\c7/repo", rb"c:\T\replay-1\c7/repo",
                    b"c:/T/replay-1/c7/repo", b"/tmp/replay-1/c7/repo", rb"C:\T\replay-1\c7/repo"):
            self.assertEqual(ph.encode(out), out, out)
        self.assertEqual(ph.encode(b"C:/T/replay-1/c7/repo"), b"$TMP/repo")
        # the call's HOME is `$TMP/home` on a backslash $TMP: echoed with a `/` tail it is no
        # W-PATH-1 path either
        ph = rp.placeholders({"TMP": rb"C:\T\replay-1\c7", "HOME": rb"C:\T\replay-1\c7/home"})
        self.assertEqual(ph.encode(rb"C:\T\replay-1\c7/home/.claude"), rb"C:\T\replay-1\c7/home/.claude")
        self.assertEqual(ph.encode(b"C:/T/replay-1/c7/home/.claude"), b"$HOME/.claude")

    def fake_tree(self, root, files):
        """os.lstat, os.listdir, os.path.join and open over a Windows tree (ntpath semantics):
        root and the folders and files (name parts: bytes) below it."""
        nodes = {root: None}
        for parts, data in files.items():
            for i in range(1, len(parts)):
                nodes.setdefault(ntpath.join(root, *parts[:i]), None)
            nodes[ntpath.join(root, *parts)] = data
        real_open = builtins.open

        def lstat(p):
            if p not in nodes:
                raise FileNotFoundError(p)
            data = nodes[p]
            mode = (stat.S_IFDIR | 0o777) if data is None else (stat.S_IFREG | 0o666)
            return os.stat_result((mode, abs(hash(p)) % 10 ** 6, 7, 1, 0, 0, len(data or b""), 0, 1793190000, 0))

        def listdir(p):
            return [ntpath.basename(k) for k in nodes if k != p and ntpath.dirname(k) == p]

        def fopen(p, mode="r", *a, **kw):
            if p in nodes and nodes[p] is not None:
                return io.BytesIO(nodes[p])
            return real_open(p, mode, *a, **kw)
        return contextlib.ExitStack(), [mock.patch.object(self.hr.os, "lstat", lstat),
                                        mock.patch.object(self.hr.os, "listdir", listdir),
                                        mock.patch.object(self.hr.os.path, "join", ntpath.join),
                                        mock.patch.object(self.hr.os, "sep", "\\"),
                                        mock.patch.object(builtins, "open", fopen)]

    def test_windows_walk_meets_the_record(self):
        # the replay's own walk joins with backslashes on Windows; every post entry below a root
        # must still read as the recorded `$TMP/x`, under either helper kind
        tmp = "C:\\Users\\o\\AppData\\Local\\Temp\\replay-ab12cd"
        stack, patches = self.fake_tree(tmp, {("trace-1.log",): b"git\n", ("home", ".claude", "settings.json"): b"{}"})
        self.hr.WINDOWS = True
        with stack:
            for p in patches:
                stack.enter_context(p)
            walked = self.hr.walk(tmp)
        keys = sorted(k for k, _ in walked)
        self.assertEqual(keys, [b"C:/Users/o/AppData/Local/Temp/replay-ab12cd" + x for x in
                                (b"", b"/home", b"/home/.claude", b"/home/.claude/settings.json", b"/trace-1.log")])
        values = callrec.resolve_vars({"HOME": "$TMP/home"}, {"TMP": os.fsencode(tmp)})
        # what the restore wrote, through the same form
        restored = os.fsencode(callrec.Placeholders(values).decode(b"$TMP/trace-1.log"))
        for helper in ("cmd=C:/winkit/kit/bin/store-windows-amd64.exe", "cmd=C:/winkit/gb/bin/bash.exe $PLUGIN/scripts/x-store"):
            ph = self.msys_replayer(helper).placeholders(values)
            got = {ph.encode(k) for k in keys}
            self.assertEqual(got, {b"$TMP", b"$HOME", b"$HOME/.claude", b"$HOME/.claude/settings.json", b"$TMP/trace-1.log"},
                             helper)
            self.assertEqual(ph.encode(replay_os.post_path(restored, True)), b"$TMP/trace-1.log", helper)
        sa, sb = Mem(), Mem()
        a = rec(sa, post=[fentry(sa, "$TMP/trace-1.log", b"git\n", "0600")])
        b = rec(sb, post=[fentry(sb, ph.encode(keys[-1]).decode(), b"git\n", "0666")])
        self.assertEqual(normalize.diff_records(a, sa, b, sb, RULES, {}, pre=False, windows=True), [])

    def test_windows_tmp_real_and_scope_take_the_walk_form(self):
        # tmp_real and a session record's scope roots go through post_path on Windows, as the walk's
        # keys do; post_path is stood in by a marker map (the real temp folder to a drive form), so a
        # site that skips it shows on macOS too
        r = self.record(pre=[dentry("$TMP/logs"), fentry(self.disk, "$TMP/logs/abc.json", b"{}"),
                             fentry(self.disk, "$TMP/logs/zzz.json", b"{}")], call=("status",))
        r["scope"] = [{"root": "$TMP/logs", "sid": "abc"}]
        rp = self.replayer("--helper", "cmd=port")
        self.hr.WINDOWS = True
        tmp = tempfile.mkdtemp(dir=self.work)
        tb = os.fsencode(tmp)
        mb = b"W:/mark" + tb

        def post_path(p, windows):
            if not windows:
                return p
            return p.replace(tb, mb) if isinstance(p, bytes) else p.replace(tmp, os.fsdecode(mb))

        def aliases(b, msys=False, posix=()):
            return [b.replace(tb, mb)] if tb in b else []
        with mock.patch.object(self.hr.replay_os, "post_path", post_path), \
                mock.patch.object(self.hr.replay_os, "windows_values", lambda v, t=(): dict(v)), \
                mock.patch.object(self.hr, "path_aliases", aliases):
            got = rp.run_in("rec.json", r, self.blobs, tmp)
        self.assertIsInstance(got, dict, got)
        actual = got["actual"]
        self.assertEqual(callrec.bs_decode(actual["tmp_real"]), mb, "tmp_real in the walk's form")
        paths = sorted(callrec.bs_decode(e["path"]) for e in actual["post"]["changed"])
        self.assertIn(b"$TMP/logs/abc.json", paths, "the scope root meets the walk's keys")
        self.assertNotIn(b"$TMP/logs/zzz.json", paths)

    def win_record(self, stdout):
        """A record whose path value `$WIN` is a drive path (a literal, so it is one on unix too):
        its pre-state file and stdin name it in JSON, and the call leaves the file as it was."""
        r = self.record(pre=[fentry(self.disk, "$TMP/conf.json", b'{"root":"$WIN/y"}')])
        r["vars"]["WIN"] = {"value": "c:\\T\\x"}
        r["stdin"]["sha"] = self.disk.put(b'{"cwd":"$WIN/y"}')
        r["stdout"]["sha"] = self.disk.put(stdout)
        return r

    def test_windows_writes_w_path_1(self):
        # on Windows what the replay writes into files and the stdin names a path in its
        # W-PATH-1 form (valid JSON), and a file the call left alone reads back as recorded under
        # a native helper, whose output encodes back from that form alone
        seen = []

        def call(argv, stdin, env, cwd):
            with open(os.path.join(cwd, "conf.json"), "rb") as f:
                seen.append((json.loads(stdin.decode()), json.loads(f.read().decode())))
            return 0, self.printed, b""
        self.hr.run_call = call
        for helper, printed, state in (("cmd=C:/kit/store.exe", b"C:/T/x/y\n", "pass"),
                                       ("cmd=C:/kit/store.exe", b"c:\\T\\x/y\n", "fail"),
                                       ("cmd=C:/Git/bin/bash.exe $PLUGIN/scripts/x-store", b"c:\\T\\x/y\n", "pass")):
            self.printed = printed
            rp = self.msys_replayer(helper)
            got, diffs = rp.replay("rec.json", self.win_record(b"$WIN/y\n"), self.blobs)
            self.assertEqual(got, state, (helper, printed, diffs))
            self.assertEqual(seen[-1], ({"cwd": "C:/T/x/y"}, {"root": "C:/T/x/y"}))
            if state == "fail":
                self.assertIn("stdout", diffs[0])

    def run_msys(self, mp):
        """run_records over one plain record with a drive path value ($WIN, which cygpath is asked
        to spell) under an MSYS helper on Windows, its MsysPaths mp."""
        self.hr.WINDOWS = True
        r = self.record()
        r["vars"]["WIN"] = {"value": "C:\\T\\x"}
        a = self.hr.parse(["--no-match-length", "--records", self.work, "--helper",
                           "cmd=C:/Git/bin/bash.exe $PLUGIN/scripts/x-store"])
        out = io.StringIO()
        with mock.patch.object(self.hr.replay_os, "stand_in_argv", lambda h, w: (["/nonexistent/x.exe"], False)), \
                mock.patch.object(self.hr.replay_os.MsysPaths, "for_helper", lambda h: mp), \
                mock.patch.object(self.hr.callrec, "iter_records", lambda root: iter([("a.json", r)])), \
                contextlib.redirect_stdout(out):
            code = self.hr.run_records(a)
        self.assertEqual(code, 0, out.getvalue())
        return out.getvalue()

    @unittest.skipIf(os.name == "nt", "a #! script stands in for cygpath")
    def test_run_records_says_when_cygpath_cannot_spell(self):
        out = self.run_msys(None)
        self.assertRegex(out, r"(?m)^NOTE: no cygpath\.exe beside the MSYS helper cmd=C:/Git/bin/bash\.exe ")
        self.assertNotIn("attempt", out)
        with mock.patch.dict(os.environ, {"TEMP": "C:\\Users\\o\\Temp"}):
            mp = replay_os.MsysPaths(os.path.dirname(fake_cygpath(self.work, "sys.exit(1)\n")))
            out = self.run_msys(mp)
        self.assertRegex(out, r"(?m)^NOTE: \d+ attempts of an MSYS call failed, \d+ calls after their retry too \(last: .*"
                              r"\); cygpath gave no mount prefixes, so 1 record spelt")
        self.assertTrue(any(w.endswith("cygpath.exe -u exited 1") for w in mp.failures), mp.failures)
        self.assertNotIn("no cygpath.exe", out)
        with mock.patch.dict(os.environ, {"TEMP": "C:\\Users\\o\\Temp"}):
            out = self.run_msys(replay_os.MsysPaths(os.path.dirname(fake_cygpath(self.work, "[print('/x') for _ in sys.argv[2:]]\n"))))
        self.assertNotIn("cygpath gave no", out)
        self.assertNotIn("no cygpath.exe", out)

    def test_run_records_keeps_the_subs(self):
        pairs = []
        for i, call in enumerate((("begin", "--sid"), ("status", "--sid"), ("hook", "Stop"))):
            r = self.record(call=call)
            r["id"] = "T-SUBS#{}/1/1".format(i + 1)
            pairs.append(("rec{}.json".format(i), r))
        a = self.hr.parse(["--no-match-length", "--records", self.work, "--helper", "cmd=port", "--subs", "status,hook"])
        out = io.StringIO()
        with mock.patch.object(self.hr.callrec, "iter_records", lambda root: iter(pairs)), contextlib.redirect_stdout(out):
            code = self.hr.run_records(a)
        self.assertEqual(code, 0, out.getvalue())
        self.assertEqual([argv[1] for argv, _ in self.calls], ["status", "hook"])
        self.assertRegex(out.getvalue(), r"REPLAY: PASS \(2 records: 2 pass")

    def test_unused_options_are_refused(self):
        for argv in (["--strict"], ["--records", "x", "--strict"], ["--scenarios", "--subs", "begin"],
                     ["--cases", "--subs", "begin"]):
            with self.assertRaises(SystemExit), open(os.devnull, "w") as dn:
                old, sys.stderr = sys.stderr, dn
                try:
                    self.hr.parse(argv)
                finally:
                    sys.stderr = old
        self.assertTrue(self.hr.parse(["--cases", "--strict"]).strict)
        self.assertEqual(self.hr.parse(["--session", "x", "--subs", "begin"]).subs, ["begin"])

    def test_ported(self):
        """--ported names the subcommands a native build must port (tools/lib/scenarios.py
        expected_ported): only with --scenarios and a helper that may be native, only known names."""
        a = self.hr.parse(["--scenarios", "--helper", "cmd=x", "--helper-kind", "native", "--ported", "save-copy,checkpoint hook"])
        self.assertEqual(a.ported, ["save-copy", "checkpoint", "hook"])
        self.assertEqual(self.hr.parse(["--scenarios", "--helper", "native", "--ported", "log"]).ported, ["log"])
        for argv in (["--scenarios", "--helper", "native", "--ported", "bogus"], ["--scenarios", "--helper", "native", "--ported", ""],
                     ["--scenarios", "--ported", "log"], ["--scenarios", "--helper", "cmd=x", "--helper-kind", "perl", "--ported", "log"],
                     ["--records", "x", "--helper", "native", "--ported", "log"]):
            with self.assertRaises(SystemExit), open(os.devnull, "w") as dn:
                old, sys.stderr = sys.stderr, dn
                try:
                    self.hr.parse(argv)
                finally:
                    sys.stderr = old

    def test_selftest_passes_the_subs(self):
        seen = []

        class Child:
            returncode = 0

            def __init__(self, argv, **kw):
                self.args = argv
                seen.append(argv)

            def communicate(self):
                return "REPLAY: PASS\n", ""
        out = io.StringIO()
        with mock.patch.object(self.hr.subprocess, "Popen", Child), contextlib.redirect_stdout(out):
            self.hr.selftest(self.hr.parse(["--selftest", "--records", self.work, "--subs", "begin,hook"]))
        self.assertEqual(len(seen), 3, out.getvalue())
        for argv in seen:
            self.assertEqual(argv[argv.index("--subs") + 1], "begin,hook")

    def test_subs(self):
        a = self.hr.parse(["--subs", "begin,hook status"])
        self.assertEqual(a.subs, ["begin", "hook", "status"])
        for bad in ("", "a/b", "--x"):
            with self.assertRaises(SystemExit), open(os.devnull, "w") as dn:
                old, sys.stderr = sys.stderr, dn
                try:
                    self.hr.parse(["--subs", bad])
                finally:
                    sys.stderr = old
        pairs = [("1", {"id": "A#1/1/1", "call": ["begin", "--sid"]}), ("2", {"id": "B#1/1/1", "call": ["hook", "Stop"]}),
                 ("3", {"id": "C#1/1/1", "call": ["status"]}), ("4", {"id": "D#1/1/1", "call": []})]
        self.assertEqual([p for p, _ in self.hr.select_records(pairs, None, {"hook", "status"})], ["2", "3"])
        self.assertEqual([p for p, _ in self.hr.select_records(pairs, "^[AB]", {"hook"})], ["2"])
        self.assertEqual(len(self.hr.select_records(pairs)), 4)

    def test_round_keeps_what_the_build_ports(self):
        """--round R in a record replay keeps the records whose call a build of round R ports (the port's
        slices of R and earlier rounds; measure without --compact is slice D's; a call naming
        no subcommand from R1 on): R0b keeps none, so the kit's replay-native passes with 0
        replayed at R0b instead of failing every record with `not yet ported`."""
        pairs = [(str(i), {"id": "X#{}/1/1".format(i), "call": c}) for i, c in enumerate(
            (["claim", "--sid", "x"], ["save-copy"], ["measure", "--compact", "x"], ["measure", "h.md"], ["hook", "Stop"],
             ["begin"], ["report", "verify"], ["no-such-subcommand"], []))]
        keep = lambda r: [p for p, _ in self.hr.select_round(pairs, r)[0]]
        self.assertEqual(keep(None), [str(i) for i in range(9)])
        self.assertEqual(self.hr.select_round(pairs, "R0b"), ([], {"claim": 1, "save-copy": 1, "measure": 1,
                                                                   "measure (slice D)": 1, "hook": 1, "begin": 1,
                                                                   "report": 1, "no-such-subcommand": 1, "(none)": 1}))
        self.assertEqual(keep("R1"), ["0", "7", "8"])
        self.assertEqual(keep("R2"), ["0", "1", "2", "7", "8"])
        self.assertEqual(keep("R3"), ["0", "1", "2", "3", "4", "5", "7", "8"])
        self.assertEqual(keep("RW"), [str(i) for i in range(9)])
        self.assertEqual(self.hr.parse(["--records", "x", "--round", "R1"]).round, "R1")
        for argv in (["--cases", "--round", "R1"], ["--selftest", "--round", "R1"], ["--records", "x", "--round", "R9x"]):
            with self.assertRaises(SystemExit), open(os.devnull, "w") as dn:
                old, sys.stderr = sys.stderr, dn
                try:
                    self.hr.parse(argv)
                finally:
                    sys.stderr = old


class ScenarioEnv(unittest.TestCase):
    """ROOT 6 in tools/lib/scenarios.py: the same environment for a scenario's helper calls."""

    def round(self):
        rd = object.__new__(scenarios.Round)
        rd.sc, rd.plugin, rd.tmp = {"tz": "UTC"}, "/stage/plugin", "/t"
        rd.r = mock.Mock(token="t")    # the runner: its RUN_MARK value
        return rd

    def test_cmd_helper(self):
        rd = self.round()
        v = {"HOME": "/t/home"}
        self.assertEqual(rd.env({}, v, "cmd=/x/store")["STORE_PLUGIN_ROOT"], "/stage/plugin")
        self.assertNotIn("STORE_PLUGIN_ROOT", rd.env({}, v, "perl"))
        self.assertNotIn("STORE_PLUGIN_ROOT", rd.env({}, v, None))

    def test_windows(self):
        rd = self.round()
        rd.tmp, rd.plugin = "C:\\t", "C:\\stage\\plugin"
        old = scenarios.WINDOWS
        scenarios.WINDOWS = True
        try:
            e = rd.env({}, {"HOME": "C:\\t\\home"}, "cmd=C:\\kit\\store.exe")
        finally:
            scenarios.WINDOWS = old
        self.assertEqual(e["USERPROFILE"], "C:\\t\\home")
        self.assertEqual(e["TEMP"], "C:\\t\\tmpdir")
        self.assertEqual(e["TMP"], e["TEMP"])
        self.assertEqual(e["STORE_PLUGIN_ROOT"], "C:/stage/plugin")


if __name__ == "__main__":
    unittest.main()
