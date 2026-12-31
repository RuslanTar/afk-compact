"""Tests of X-gen's Windows starts and reads, on any host, with os.name faked as 'nt', and, where
a tool builds paths, under an emulation of Windows' path functions (NtPaths: ntpath's `\\`
separators in what os.path and tempfile return, either separator accepted where a file is read):

- tools/lib/hostrun.py: a `#!` line read; tool_argv (this Python on a python tool, Git for
  Windows' bin/sh.exe or bin/bash.exe on an sh one, found by CLAUDE_CODE_GIT_BASH_PATH, PATH (a
  Git's cmd, bin, usr/bin or mingw64/bin) or %ProgramFiles%, never WSL's System32 bash.exe, an
  MSYS2 usr/bin or Cygwin's bin; NoShell without one); which and path_argv (an extension-less PATH stub before
  System32's program, as an MSYS shell finds it); git_path (the folder with git.exe and usr/bin,
  not bin); msys_path (run with the reader's env); system_env and child_env; host (no os.uname
  on Windows);
- tools/check: x_gen's four tool starts and canary_check's two go through tool_argv, and the
  xgen PASS line names what Windows does not compare;
- tools/build --check: no exec bit compared on Windows, which keeps none; its GEN keys spelled
  with `/` under Windows' path functions (the whole --check passes under NtPaths);
- tools/assemble --check and tools/canary-baseline --no-c8 pass, and render the same bytes, under
  NtPaths;
- tools/fixtures-gen: no ps start time and no os.kill pid test on Windows (st-05's pid states
  not compared, and a line says so), a symlink the account may not make reads NOT RUN, the
  stub git starts through path_argv, git and the stubs get the system variables in their env,
  and relative paths are keyed with `/`; the whole --check, its recipes and rename drill
  included, passes under a temp folder whose name holds `\\` (Windows' spelling, which a JSON
  file escapes), and the canary install's $HOME check still fails a recipe that plants none;
- tools/helper-replies-gen: the sh launcher starts through tool_argv with git_path as PATH and
  the Windows variables, USERPROFILE, TEMP and TMP in its env; cygpath spells the temp dir in that
  same env (a fake cygpath that mounts /tmp on the env's TMP, as Git's usertemp does); under
  NtPaths, the launcher's path is handed to sh with `/` separators, so its own `case $0 in */*)`
  finds its plugin folder; every path handed to the helper (argv, stdin, the files ht_setup
  writes) is in its MSYS spelling, and each spelling of the temp dir reads as $TMP in the record;
  no call word goes on the Windows command line, which the MSYS runtime would parse again (each
  start is Git's sh on replay_os.msys_argv's script and word file, every word after it passes
  msys_cmdline_safe, and the file holds the call's own words, the log calls' JSON and the empty
  --model word included), the steps of the walks and the argument forms of `auto` among them, and
  a real run of that route here (Git's sh launchers standing in as this host's bash, and the
  helper told that it runs under MSYS, where no pid 1 runs) records the committed replies byte
  for byte.

Off Windows each start is the one the tools made before (the Mac's X-gen proves the rest). What
no test here can show: how Git for Windows' sh, Perl and git answer, so fixtures-gen's recipes run
with Windows' temp path spelling only (not under os.name 'nt'), and the helper's replies are not
run under Windows by these tests."""
import builtins, contextlib, importlib.machinery, importlib.util, io, json, ntpath, os, posixpath, re, shutil, stat, subprocess, sys, tempfile, types, unittest
from unittest import mock

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.path.insert(0, os.path.join(REPO, "tools", "lib"))
import hostrun  # noqa: E402
import replay_os  # noqa: E402
from test_fixtures_drill import plant_no_home  # noqa: E402


def load(name, rel):
    loader = importlib.machinery.SourceFileLoader(name, os.path.join(REPO, *rel.split("/")))
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
    loader.exec_module(mod)
    return mod


CHK = load("tools_check_xgen", "tools/check")
FG = load("tools_fixtures_gen", "tools/fixtures-gen")
HR = load("tools_helper_replies_gen", "tools/helper-replies-gen")
BUILD = load("tools_build_xgen", "tools/build")

NT = lambda: mock.patch.object(os, "name", "nt")
GIT = "C:\\Program Files\\Git"
SH = GIT + "\\bin\\sh.exe"
GITS = (GIT + "\\bin\\bash.exe", SH, GIT + "\\usr\\bin\\cygpath.exe", GIT + "\\cmd\\git.exe")   # hostrun.is_git's

FS = lambda p: p.replace("\\", "/") if isinstance(p, str) else p      # what this host's file system reads
NTP = lambda p: p.replace("/", "\\") if isinstance(p, str) else p     # what Windows' path functions return


def _ins(f):
    """f with each str argument read with either separator, as Windows' file functions read it."""
    return lambda *a, **k: f(*[FS(x) for x in a], **{n: FS(v) for n, v in k.items()})


def _nt_open(file, mode="r", *a, **k):
    """builtins.open as Windows runs it: the path read with either separator, and a text-mode
    write given no newline writes each "\\n" as "\\r\\n" (os.linesep there)."""
    if "b" not in mode and any(c in mode for c in "wax+") and len(a) < 4 and k.get("newline") is None:
        k["newline"] = "\r\n"
    return builtins.open(FS(file), mode, *a, **k)


def _outs(f):
    """_ins(f), its str result (or each str in a tuple result) spelled as ntpath spells it."""
    g = _ins(f)

    def h(*a, **k):
        r = g(*a, **k)
        return tuple(NTP(x) for x in r) if isinstance(r, tuple) else NTP(r)
    return h


class NtPaths:
    """Windows' path spelling for a tool loaded on a POSIX host. The tool's own `os`, `shutil`
    and `tempfile` are stand-ins: os.path's path results use `\\` (relpath, join, abspath,
    dirname, ...), os.walk's folders and tempfile.mkdtemp too, os.sep is `\\` and os.name 'nt';
    every function that reads or writes a file takes either separator (Windows' own does), and
    open writes text with CRLF line ends where the tool gives no newline (Windows' text mode). So a
    tool that keys files by os.path.relpath sees `plugin\\x` there, as it would on Windows, and a
    tool that spells its keys with `/` passes. Modules the tool imports (hostrun, checkout) keep the
    real ones."""
    PATH_OUT = ("join", "relpath", "dirname", "basename", "abspath", "realpath", "normpath", "expanduser",
                "split", "splitext", "commonpath")
    PATH_IN = ("exists", "lexists", "isfile", "isdir", "islink", "isabs", "getsize", "getmtime", "samefile")
    OS_IN = ("stat", "lstat", "listdir", "makedirs", "mkdir", "remove", "unlink", "rmdir", "rename", "replace",
             "chmod", "access", "symlink", "utime", "scandir")
    SHUTIL = ("copytree", "copy2", "copyfile", "copy", "rmtree", "move")

    def __init__(self):
        path = types.ModuleType("ntpaths_path")
        for k in dir(posixpath):
            if not k.startswith("__"):
                setattr(path, k, getattr(posixpath, k))
        for k in self.PATH_OUT:
            setattr(path, k, _outs(getattr(posixpath, k)))
        for k in self.PATH_IN:
            setattr(path, k, _ins(getattr(posixpath, k)))
        path.normcase = lambda p: ntpath.normcase(p)
        path.sep, path.altsep, path.pathsep = "\\", "/", ";"
        self.os = types.SimpleNamespace(**{k: getattr(os, k) for k in dir(os) if not k.startswith("__")})
        self.os.path = path
        self.os.name, self.os.sep, self.os.altsep, self.os.pathsep = "nt", "\\", "/", ";"
        for k in self.OS_IN:
            setattr(self.os, k, _ins(getattr(os, k)))
        self.os.getcwd = _outs(os.getcwd)
        self.os.walk = lambda top, *a, **k: ((NTP(d), ds, fs) for d, ds, fs in os.walk(FS(top), *a, **k))
        self.shutil = types.SimpleNamespace(**{k: getattr(shutil, k) for k in dir(shutil) if not k.startswith("__")})
        for k in self.SHUTIL:
            setattr(self.shutil, k, _outs(getattr(shutil, k)))
        self.tempfile = types.SimpleNamespace(**{k: getattr(tempfile, k) for k in dir(tempfile) if not k.startswith("__")})
        self.tempfile.mkdtemp = _outs(tempfile.mkdtemp)
        self.open = _nt_open

    def load(self, name, rel):
        """The tool at rel, executed with this emulation's os, shutil, tempfile and open."""
        stand_in = {"os": self.os, "shutil": self.shutil, "tempfile": self.tempfile}
        real_import = builtins.__import__

        def imp(n, globals=None, locals=None, fromlist=(), level=0):
            return stand_in[n] if level == 0 and n in stand_in else real_import(n, globals, locals, fromlist, level)
        loader = importlib.machinery.SourceFileLoader(name, os.path.join(REPO, *rel.split("/")))
        mod = importlib.util.module_from_spec(importlib.util.spec_from_loader(name, loader))
        mod.__builtins__ = dict(vars(builtins), __import__=imp, open=self.open)
        saved = list(sys.path)
        try:
            loader.exec_module(mod)
        finally:
            sys.path[:] = saved      # a tool's sys.path.insert of its `\\` tools/lib
        return mod


def files(*paths):
    """An isfile that answers True for these paths alone."""
    s = set(paths)
    return lambda p: p in s


def git_files(*gits):
    """The files that make each folder a Git for Windows (hostrun.is_git): the bin launchers,
    usr\\bin\\cygpath.exe and cmd\\git.exe."""
    return [g + "\\" + x for g in gits for x in ("bin\\bash.exe", "bin\\sh.exe", "usr\\bin\\cygpath.exe", "cmd\\git.exe")]


def fake_cygpath(argv, env):
    """cygpath -u as Git's MSYS runtime answers for a child started with env: /tmp is the env's
    TMP (else TEMP; usertemp), any other drive path /x/...; None when env has neither."""
    tmp = next((env.get(k) for k in ("TMP", "TEMP") if env and env.get(k)), None)
    p = argv[-1]
    if tmp is None:
        return None
    if p == tmp or p.startswith((tmp + "\\", tmp + "/")):    # a POSIX test path has `/`
        return "/tmp" + p[len(tmp):].replace("\\", "/")
    return "/" + p[0].lower() + p[2:].replace("\\", "/")


class Scripts:
    def setUp(self):
        self.d = tempfile.mkdtemp(prefix="xgen-win-")
        self.addCleanup(shutil.rmtree, self.d, True)

    def script(self, name, first):
        p = os.path.join(self.d, name)
        with open(p, "w", encoding="utf-8") as f:
            f.write(first + "\necho hi\n")
        return p


class HostRun(Scripts, unittest.TestCase):
    def test_interpreter(self):
        self.assertEqual(hostrun.interpreter(self.script("a", "#!/usr/bin/python3")), "python3")
        self.assertEqual(hostrun.interpreter(self.script("b", "#!/usr/bin/env -S python3 -B")), "python3")
        self.assertEqual(hostrun.interpreter(self.script("c", "#!/bin/sh")), "sh")
        self.assertEqual(hostrun.interpreter(self.script("d", "#! /bin/bash -e")), "bash")
        self.assertIsNone(hostrun.interpreter(self.script("e", "echo no shebang")))
        self.assertIsNone(hostrun.interpreter(os.path.join(self.d, "missing")))

    def test_off_windows_paths_as_given(self):
        with mock.patch.object(os, "name", "posix"):
            self.assertEqual(hostrun.tool_argv(self.script("t", "#!/usr/bin/python3")), [os.path.join(self.d, "t")])
            self.assertEqual(hostrun.path_argv("hostname", "/nowhere"), ["hostname"])
            self.assertFalse(hostrun.windows())

    def test_python_tool_on_windows(self):
        t = self.script("build", "#!/usr/bin/python3")
        with NT(), mock.patch.object(hostrun.sys, "flags", mock.Mock(utf8_mode=1)):
            self.assertEqual(hostrun.tool_argv(t), [sys.executable, "-X", "utf8", "-B", t])
        with NT(), mock.patch.object(hostrun.sys, "flags", mock.Mock(utf8_mode=0)):
            self.assertEqual(hostrun.tool_argv(t), [sys.executable, "-B", t])

    def test_sh_tool_on_windows(self):
        sh, bash, exe = self.script("store", "#!/bin/sh"), self.script("b", "#!/bin/bash"), self.script("x.exe", "MZ")
        env = {"CLAUDE_CODE_GIT_BASH_PATH": GIT + "\\bin\\bash.exe"}
        with NT():
            # Git's bin launchers, as Claude Code (bin\\bash.exe) and the kit's {sh} start them
            self.assertEqual(hostrun.tool_argv(sh, env, files(*GITS)), [SH, sh])
            self.assertEqual(hostrun.tool_argv(bash, env, files(*GITS)), [GIT + "\\bin\\bash.exe", bash])
            self.assertEqual(hostrun.tool_argv(exe, env, files(*GITS)), [exe])
            # a Windows path (ntpath.join's `\\`) reaches sh with `/`: the launcher's `case $0 in */*)`
            win = "C:\\w\\t\\replies-ab\\plugin\\scripts\\afk-compact-store"
            with mock.patch("builtins.open", lambda q, *a, **k: io.BytesIO(b"#!/bin/sh\n")):
                self.assertEqual(hostrun.tool_argv(win, env, files(*GITS)),
                                 [SH, "C:/w/t/replies-ab/plugin/scripts/afk-compact-store"])
                self.assertEqual(hostrun.tool_argv(win.replace("store", "py"), env, files(*GITS))[-1],
                                 "C:/w/t/replies-ab/plugin/scripts/afk-compact-py")
            with mock.patch("builtins.open", lambda q, *a, **k: io.BytesIO(b"#!/usr/bin/python3\n")):
                self.assertEqual(hostrun.tool_argv(win, env, files(*GITS))[-1], win)    # Python reads either
            with self.assertRaises(hostrun.NoShell) as cm:
                hostrun.tool_argv(sh, {"PATH": "C:\\Windows\\System32"}, files("C:\\Windows\\System32\\bash.exe"))
            self.assertIsInstance(cm.exception, OSError)

    def test_git_dir_order(self):
        kit = "C:\\winkit\\gb"
        on_path = files(*git_files(kit, GIT))
        with NT():
            # PATH's Git when no CLAUDE_CODE_GIT_BASH_PATH: its usr/bin, bin, mingw64/bin, or the
            # cmd folder a default install puts on PATH (git.exe's); System32 (WSL's bash) never counts
            self.assertEqual(hostrun.git_dir({"PATH": "C:\\Windows\\System32;" + kit + "\\usr\\bin"}, on_path), kit)
            for sub_dir in ("bin", "cmd", "mingw64\\bin", "MINGW64\\BIN", "clangarm64\\bin"):
                self.assertEqual(hostrun.git_dir({"PATH": kit + "\\" + sub_dir}, on_path), kit, sub_dir)
            # an MSYS2 usr/bin (no bin\\bash.exe and bin\\sh.exe launchers) is no Git, even first on PATH
            msys2 = files("C:\\msys64\\usr\\bin\\sh.exe", "C:\\msys64\\usr\\bin\\bash.exe", *git_files(kit))
            self.assertEqual(hostrun.git_dir({"PATH": "C:\\msys64\\usr\\bin;" + kit + "\\cmd"}, msys2), kit)
            self.assertIsNone(hostrun.git_dir({"PATH": "C:\\msys64\\usr\\bin"}, msys2))
            self.assertIsNone(hostrun.git_dir({"PATH": "C:\\x\\tools"}, on_path))
            # a Git at a drive root keeps the root's backslash
            self.assertEqual(hostrun.git_dir({"PATH": "D:\\cmd"}, files(*git_files("D:"))), "D:\\")
            # Cygwin's bin (bash.exe and sh.exe, but no usr\\bin\\cygpath.exe and no git.exe) is no
            # Git either, even first on PATH
            cyg = ("C:\\cygwin64\\bin\\bash.exe", "C:\\cygwin64\\bin\\sh.exe", "C:\\cygwin64\\bin\\cygpath.exe",
                   "C:\\cygwin64\\bin\\git.exe")
            self.assertEqual(hostrun.git_dir({"PATH": "C:\\cygwin64\\bin;" + kit + "\\cmd"}, files(*cyg, *git_files(kit))),
                             kit)
            self.assertIsNone(hostrun.git_dir({"PATH": "C:\\cygwin64\\bin"}, files(*cyg)))
            self.assertIsNone(hostrun.git_dir({"CLAUDE_CODE_GIT_BASH_PATH": "C:\\cygwin64\\bin\\bash.exe"}, files(*cyg)))
            # each marker counts: no cygpath, or no git.exe in cmd or an MSYSTEM's bin, is no Git;
            # git.exe in mingw64\\bin alone (no cmd) is one
            launchers = (kit + "\\bin\\bash.exe", kit + "\\bin\\sh.exe")
            self.assertIsNone(hostrun.git_dir({"PATH": kit + "\\cmd"}, files(*launchers, kit + "\\cmd\\git.exe")))
            self.assertIsNone(hostrun.git_dir({"PATH": kit + "\\cmd"},
                                              files(*launchers, kit + "\\usr\\bin\\cygpath.exe", kit + "\\usr\\bin\\git.exe")))
            self.assertEqual(hostrun.git_dir({"PATH": kit + "\\usr\\bin"},
                                             files(*launchers, kit + "\\usr\\bin\\cygpath.exe",
                                                   kit + "\\mingw64\\bin\\git.exe")), kit)
            # the named Git first, then %ProgramFiles%\Git
            self.assertEqual(hostrun.git_dir({"CLAUDE_CODE_GIT_BASH_PATH": GIT + "\\bin\\bash.exe",
                                              "PATH": kit + "\\usr\\bin"}, on_path), GIT)
            self.assertEqual(hostrun.git_dir({"ProgramFiles": "C:\\Program Files", "PATH": "C:\\x"}, on_path), GIT)
            self.assertIsNone(hostrun.git_dir({"PATH": "C:\\Windows\\System32"}, files("C:\\Windows\\System32\\bash.exe")))

    def test_git_path(self):
        # the folder with git.exe (mingw64\\bin) and usr\\bin; never bin, which MSYS reads as /usr/bin
        self.assertEqual(hostrun.git_path(GIT, files(GIT + "\\mingw64\\bin\\git.exe", GIT + "\\cmd\\git.exe")),
                         GIT + "\\mingw64\\bin;" + GIT + "\\usr\\bin")
        self.assertEqual(hostrun.git_path(GIT, files(GIT + "\\clangarm64\\bin\\git.exe")),
                         GIT + "\\clangarm64\\bin;" + GIT + "\\usr\\bin")
        self.assertEqual(hostrun.git_path(GIT, files()), GIT + "\\usr\\bin")

    def test_system_env(self):
        e = {"SYSTEMROOT": "C:\\Windows", "WINDIR": "C:\\Windows", "COMSPEC": "C:\\Windows\\System32\\cmd.exe",
             "PATHEXT": ".COM;.EXE", "TEMP": "C:\\t", "HOME": "C:\\h"}
        with NT():
            self.assertEqual(hostrun.system_env(e), {k: e[k] for k in hostrun.SYSTEM_VARS})
        with mock.patch.object(os, "name", "posix"):
            self.assertEqual(hostrun.system_env(e), {})

    def test_child_env(self):
        e = {"SYSTEMROOT": "C:\\Windows", "WINDIR": "C:\\Windows", "COMSPEC": "C:\\Windows\\System32\\cmd.exe",
             "PATHEXT": ".COM;.EXE", "TEMP": "C:\\t", "HOME": "C:\\h"}
        given = {"PATH": "C:\\x", "HOME": "C:\\fake", "SystemRoot": "D:\\Win"}
        with NT():
            got = hostrun.child_env(given, e)
        # the system variables added; a name the env sets in any case kept as given; nothing else
        # of this process (its TEMP, HOME) leaks in; the env given is not changed
        self.assertEqual(got, dict(given, WINDIR="C:\\Windows", COMSPEC="C:\\Windows\\System32\\cmd.exe", PATHEXT=".COM;.EXE"))
        self.assertEqual(given, {"PATH": "C:\\x", "HOME": "C:\\fake", "SystemRoot": "D:\\Win"})
        with mock.patch.object(os, "name", "posix"):
            got = hostrun.child_env(given, e)
        self.assertEqual(got, given)
        self.assertIsNot(got, given)

    def test_which_and_path_argv_on_windows(self):
        stub = "C:\\t\\stubbin\\hostname"
        sys32 = "C:\\Windows\\System32\\hostname.exe"
        path = "C:\\t\\stubbin;C:\\Windows\\System32"
        env = {"CLAUDE_CODE_GIT_BASH_PATH": GIT + "\\bin\\bash.exe"}
        real_open = open

        def fake_open(p, *a, **k):     # the stub's #! line, read by tool_argv
            return io.BytesIO(b"#!/bin/sh\necho x\n") if p == stub else real_open(p, *a, **k)
        with NT(), mock.patch("builtins.open", fake_open):
            self.assertEqual(hostrun.which("hostname", path, files(stub, sys32)), stub)
            self.assertEqual(hostrun.which("hostname", "C:\\Windows\\System32", files(stub, sys32)), sys32)
            self.assertIsNone(hostrun.which("hostname", "C:\\none", files(stub, sys32)))
            self.assertEqual(hostrun.path_argv("hostname", path, env, files(stub, sys32, *GITS)), [SH, "C:/t/stubbin/hostname"])
            self.assertEqual(hostrun.path_argv("hostname", "C:\\none", env, files(*GITS)), ["hostname"])

    def test_msys_path(self):
        seen = []

        def run(argv, env=None, **kw):
            seen.append((argv, env))
            return subprocess.CompletedProcess(argv, 0, (fake_cygpath(argv, env) + "\n").encode(), b"")
        env = {"TMP": "C:\\w\\t", "PATH": "C:\\Git\\usr\\bin"}
        self.assertEqual(hostrun.msys_path("C:\\w\\t\\replies-ab", GIT, env, run), "/tmp/replies-ab")
        self.assertEqual(seen, [([ntpath.join(GIT, "usr", "bin", "cygpath.exe"), "-u", "C:\\w\\t\\replies-ab"], env)])
        # the spelling is the env's: another TMP, another /tmp
        self.assertEqual(hostrun.msys_path("C:\\w\\t\\replies-ab", GIT, {"TMP": "C:\\other"}, run), "/c/w/t/replies-ab")
        # subprocess.run read at the call, so a test may fake it there
        with mock.patch.object(hostrun.subprocess, "run", run):
            self.assertEqual(hostrun.msys_path("C:\\w\\t\\x", GIT, env), "/tmp/x")
        bad = lambda argv, **kw: subprocess.CompletedProcess(argv, 1, b"", b"")
        self.assertIsNone(hostrun.msys_path("C:\\x", GIT, None, bad))

        def gone(argv, **kw):
            raise FileNotFoundError(2, "no cygpath")
        self.assertIsNone(hostrun.msys_path("C:\\x", GIT, None, gone))

    def test_host_on_windows(self):
        with NT(), mock.patch.object(hostrun.socket, "gethostname", return_value="PC-01"), \
                mock.patch.object(hostrun.os, "uname", side_effect=AssertionError("os.uname on Windows")):
            self.assertEqual(hostrun.host(), "PC-01")


class CheckStarts(unittest.TestCase):
    """tools/check: X-gen starts each tool through tool_argv."""

    def setUp(self):
        self.root = tempfile.mkdtemp(prefix="xgen-root-")
        self.addCleanup(shutil.rmtree, self.root, True)
        os.makedirs(os.path.join(self.root, "tools"))
        for t in ("build", "fixtures-gen", "helper-replies-gen", "assemble", "canary-baseline"):
            with open(os.path.join(self.root, "tools", t), "w", encoding="utf-8") as f:
                f.write("#!/usr/bin/python3\n")

    def test_x_gen_on_windows(self):
        seen = []
        with NT(), mock.patch.object(CHK, "run", side_effect=lambda argv, label, **kw: seen.append(argv)), \
                mock.patch.object(CHK, "canary_check", return_value=None):
            CHK.x_gen("phase0", root=self.root)
        tools = os.path.join(self.root, "tools")
        self.assertEqual([a[-2:] for a in seen], [[os.path.join(tools, t), "--check"]
                                                  for t in ("build", "fixtures-gen", "helper-replies-gen", "assemble")])
        for a in seen:
            self.assertEqual(a[0], sys.executable)
            self.assertIn("-B", a)

    def test_x_gen_off_windows_unchanged(self):
        seen = []
        with mock.patch.object(os, "name", "posix"), \
                mock.patch.object(CHK, "run", side_effect=lambda argv, label, **kw: seen.append(argv)), \
                mock.patch.object(CHK, "canary_check", return_value=None):
            CHK.x_gen("phase0", root=self.root)
        tools = os.path.join(self.root, "tools")
        self.assertEqual(seen, [[os.path.join(tools, t), "--check"]
                                for t in ("build", "fixtures-gen", "helper-replies-gen", "assemble")])

    def test_canary_check_on_windows(self):
        os.makedirs(os.path.join(self.root, "plugin", "assets"))
        shutil.copyfile(os.path.join(REPO, "plugin", "assets", "canary-baseline.json"),
                        os.path.join(self.root, "plugin", "assets", "canary-baseline.json"))
        pinned = os.path.join(self.root, "claude-bin")
        with open(pinned, "w") as f:
            f.write("x")
        seen = []
        with NT(), mock.patch.object(CHK, "run", side_effect=lambda argv, label, **kw: seen.append(argv)), \
                mock.patch.object(CHK, "claude_version_path", return_value=pinned):
            self.assertIsNone(CHK.canary_check(self.root))
        tool = os.path.join(self.root, "tools", "canary-baseline")
        self.assertEqual(seen, [hostrun.py_argv(tool) + ["--check", "--claude", pinned]])
        # the --no-c8 render (the pinned binary not installed) starts the same way
        seen.clear()
        with NT(), mock.patch.object(CHK, "run", side_effect=lambda argv, label, **kw: seen.append(argv)), \
                mock.patch.object(CHK, "claude_version_path", return_value=os.path.join(self.root, "absent")):
            with self.assertRaises(Exception):
                CHK.canary_check(self.root, no_c8=True)     # the fake run writes no render
        self.assertEqual(seen[0][:len(hostrun.py_argv(tool))], hostrun.py_argv(tool))
        self.assertEqual(seen[0][-3:-1], ["--no-c8", "--out"])

    def xgen_line(self, osname, skipped):
        out = io.StringIO()
        with mock.patch.object(os, "name", osname), mock.patch.object(CHK, "x_gen", return_value=skipped), \
                contextlib.redirect_stdout(out):
            self.assertEqual(CHK.main(["xgen"] + (["--no-c8"] if skipped else [])), 0)
        return out.getvalue().splitlines()[-1]

    def test_xgen_pass_line_names_windows_gaps(self):
        noc8 = "C8 counts were not compared: --no-c8, Claude Code 2.1.325 not installed"
        self.assertEqual(self.xgen_line("posix", None), "CHECK xgen: PASS (X-gen)")
        self.assertEqual(self.xgen_line("posix", "2.1.325"), "CHECK xgen: PASS (X-gen; " + noc8 + ")")
        self.assertEqual(self.xgen_line("nt", "2.1.325"),
                         "CHECK xgen: PASS (X-gen; " + noc8 + "; " + CHK.X_GEN_WINDOWS_GAPS + ")")
        self.assertEqual(self.xgen_line("nt", None), "CHECK xgen: PASS (X-gen; " + CHK.X_GEN_WINDOWS_GAPS + ")")
        for gap in ("exec bits", "st-05's pid states", "st-09's mode 0400", "NOT RUN"):
            self.assertIn(gap, CHK.X_GEN_WINDOWS_GAPS)


@unittest.skipIf(os.name == "nt", "the emulation stands in for Windows on a POSIX host")
class OnNtPaths(unittest.TestCase):
    """X-gen's pure-Python tools end to end under NtPaths (Windows' path spelling)."""

    def test_emulation_spells_as_ntpath(self):
        nt = NtPaths()
        B = nt.load("tools_build_ntemu", "tools/build")
        self.assertTrue(B.REPO.startswith("\\") and "/" not in B.REPO, B.REPO)
        self.assertEqual(B.os.path.relpath(B.os.path.join(B.REPO, "docs", "x.md"), B.REPO), "docs\\x.md")
        self.assertTrue(B.os.path.isfile(B.REPO + "\\brand.json"))
        self.assertTrue(all("/" not in d for d, _ds, _fs in B.os.walk(B.os.path.join(B.REPO, "src", "skills"))))
        self.assertEqual(B.os.name, "nt")

    def test_build_check_passes(self):
        B = NtPaths().load("tools_build_ntemu", "tools/build")
        # the settings table's perl is a real child of this host: it can open no emulated path
        B.settings_table = BUILD.settings_table
        B.export_schema = BUILD.export_schema
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = B.main(["--check"])
        self.assertEqual(code, 0, out.getvalue())
        self.assertTrue(out.getvalue().endswith("build: exec bits not compared (Windows keeps none)\nBUILD CHECK: PASS\n"),
                        out.getvalue())
        gen, _docs = B.plan(json.loads(B.read("brand.json")))
        self.assertEqual([k for k in gen if "\\" in k], [])
        self.assertTrue(B.gen_place_files() and all("\\" not in k for k in B.gen_place_files()))

    def test_build_tree_sha_matches(self):
        d = tempfile.mkdtemp(prefix="xgen-sha-")
        self.addCleanup(shutil.rmtree, d, True)
        os.makedirs(os.path.join(d, "a", "b"))
        for rel in ("x", "a/y", "a/b/z"):
            with open(os.path.join(d, rel), "w") as f:
                f.write(rel)
        B = NtPaths().load("tools_build_ntemu", "tools/build")
        self.assertEqual(B.tree_sha(NTP(d)), BUILD.tree_sha(d))

    def test_assemble_check_passes(self):
        def run(module_name, loader):
            out = io.StringIO()
            with mock.patch.object(sys, "argv", ["assemble", "--check"]), contextlib.redirect_stdout(out), \
                    self.assertRaises(SystemExit) as cm:
                loader(module_name, "tools/assemble")
            return cm.exception.code, out.getvalue()
        nt_code, nt_out = run("tools_assemble_ntemu", NtPaths().load)
        code, out = run("tools_assemble_posix", load)
        self.assertEqual((nt_code, code), (0, 0), nt_out)
        self.assertEqual(nt_out.replace("\\", "/"), out)     # only the printed folder names differ
        self.assertIn("GOLDENS CHECK: PASS", nt_out)

    @staticmethod
    def stand_in_types(events):
        """A small claude-code.d.ts with every declaration canary-baseline reads (the hook inputs
        of events, BaseHookInput and C9's), for a checkout without the real one (.types and
        CC_TYPES_DIR are not in the repo): the render's path handling is what is compared."""
        lines = ["// Written by Claude Code 0.0.0", "export type BaseHookInput = {", "  session_id: string;",
                 "  cwd?: string;", "};"]
        for ev in events:
            lines += ["export type {}HookInput = BaseHookInput & {{".format(ev), "  hook_event_name: '{}';".format(ev),
                      "  /** a comment */", "  detail?: string;", "};"]
        lines += ["export type SessionCompactInput = {", "  trigger: SessionCompactTrigger;", "  note?: string;", "};",
                  "export type SessionCompactResult = {", "  ok: boolean;", "};",
                  "export type SessionCompactTrigger = 'auto' | 'manual';", "export type SessionVersion = string;",
                  "export interface Session {", "  store: {", "    get(key: string): Promise<string>;", "  };",
                  "  version: () => Promise<SessionVersion>;", "}", ""]
        return "\n".join(lines)

    def test_canary_render_same_bytes(self):
        """canary-baseline --no-c8 renders the same bytes under NtPaths as on POSIX: with the real
        type declarations where this checkout has them, and always with a stand-in."""
        d = tempfile.mkdtemp(prefix="xgen-canary-")
        self.addCleanup(shutil.rmtree, d, True)
        given = os.path.join(os.environ["CC_TYPES_DIR"], "claude-code.d.ts") if os.environ.get("CC_TYPES_DIR") else \
            os.path.join(REPO, ".types", "claude-code.d.ts")
        stand_in = os.path.join(d, "stand-in.d.ts")
        with open(stand_in, "w", encoding="utf-8") as f:
            f.write(self.stand_in_types(load("tools_canary_events", "tools/canary-baseline").EVENTS))
        for types in [stand_in] + ([given] if os.path.isfile(given) else []):
            outs = []
            for module_name, loader, out in (("tools_canary_ntemu", NtPaths().load, NTP(os.path.join(d, "nt.json"))),
                                             ("tools_canary_posix", load, os.path.join(d, "posix.json"))):
                C = loader(module_name, "tools/canary-baseline")
                with contextlib.redirect_stdout(io.StringIO()):
                    C.main(["--no-c8", "--types", NTP(types) if "ntemu" in module_name else types, "--out", out])
                with open(FS(out), "rb") as f:
                    outs.append(f.read())
            self.assertEqual(outs[0], outs[1], types)
            self.assertIn(b'"keysets"', outs[0])


@unittest.skipIf(os.name == "nt", "a faked Windows stat on a POSIX checkout (a Windows checkout's bytes may differ)")
class BuildExecBits(unittest.TestCase):
    """tools/build --check: Windows keeps no exec bit, so none is compared there."""

    def check(self, name):
        real = os.stat

        def no_x(p, *a, **k):     # every file read as Windows' stat reads an extension-less one
            st = real(p, *a, **k)
            return os.stat_result((st.st_mode & ~0o111,) + tuple(st)[1:])
        out = io.StringIO()
        with mock.patch.object(os, "name", name), mock.patch.object(BUILD.os, "stat", no_x), \
                contextlib.redirect_stdout(out):
            code = BUILD.main(["--check"])
        return code, out.getvalue()

    def test_windows_compares_no_exec_bit(self):
        code, out = self.check("posix")
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^mode plugin/scripts/\S+-store$")
        code, out = self.check("nt")
        self.assertEqual(code, 0, out)
        self.assertIn("build: exec bits not compared (Windows keeps none)\nBUILD CHECK: PASS\n", out)


class FixturesGen(unittest.TestCase):
    SYS = {"SYSTEMROOT": "C:\\Windows", "WINDIR": "C:\\Windows", "COMSPEC": "C:\\Windows\\System32\\cmd.exe",
           "PATHEXT": ".COM;.EXE;.BAT;.CMD"}

    def test_scenario_env_carries_the_system_variables(self):
        """git.exe (Scenario.git, numstat_paths) and the stubs and hostname run under Git's sh
        (check_stubs, wb_identity) all get Scenario.env or an env built on it: on Windows it holds
        the system variables a Windows child needs; off Windows it is what it was."""
        plain = ["GIT_AUTHOR_DATE", "GIT_AUTHOR_EMAIL", "GIT_AUTHOR_NAME", "GIT_COMMITTER_DATE", "GIT_COMMITTER_EMAIL",
                 "GIT_COMMITTER_NAME", "GIT_CONFIG_GLOBAL", "GIT_CONFIG_NOSYSTEM", "HOME", "PATH"]
        with mock.patch.dict(os.environ, self.SYS):
            sc = FG.Scenario(FG.brand())
            self.addCleanup(sc.done)
            with mock.patch.object(os, "name", "posix"):
                self.assertEqual(sorted(sc.env()), plain)
            seen = []

            def run(argv, env=None, **kw):
                seen.append(env)
                return subprocess.CompletedProcess(argv, 0, "", None)
            with NT(), mock.patch.object(FG.subprocess, "run", run):
                e = sc.env()
                sc.git(sc.tmp, "status")
        self.assertEqual(sorted(e), sorted(plain + list(self.SYS)))
        for k, v in self.SYS.items():
            self.assertEqual((e[k], seen[0][k]), (v, v))
        self.assertEqual(e["HOME"], sc.v["HOME"])

    def test_no_ps_and_no_kill_on_windows(self):
        boom = mock.Mock(side_effect=AssertionError("started on Windows"))
        with NT(), mock.patch.object(FG.subprocess, "run", boom), mock.patch.object(FG.os, "kill", boom):
            self.assertEqual(FG.process_lstart(1), FG.NO_LSTART)
            self.assertIsNone(FG.pid_state(1, FG.NO_LSTART))
        self.assertFalse(boom.called)

    def test_st05_states_not_compared_on_windows(self):
        d = tempfile.mkdtemp(prefix="xgen-st05-")
        self.addCleanup(shutil.rmtree, d, True)
        byp = os.path.join(d, ".sessions", "by-pid")
        os.makedirs(byp)
        recs = {"1-1.live-aaaa0001.json": {"pid": 1, "pid_lstart": FG.NO_LSTART, "host": "PC-01"},
                "2147483646-1.live-aaaa0002.json": {"pid": 2147483646, "pid_lstart": "Wed Oct 21 09:00:00 2026", "host": "PC-01"},
                "2147483646-1.ended-aaaa0002.json": {"pid": 2147483646}}
        for f, r in recs.items():
            with open(os.path.join(byp, f), "w", encoding="utf-8") as fh:
                json.dump(r, fh)
        sc = mock.Mock(v={"ROOT": d, "HOST": "PC-01"})
        doc = {"id": "st-05-finish-records", "expect": {"records": {
            "aaaa0001": {"state": "live", "host": True, "eligible": False},
            "aaaa0002": {"state": "dead", "host": True, "ended": True, "eligible": True}}}}
        out = io.StringIO()
        with NT(), contextlib.redirect_stdout(out):
            self.assertEqual(FG.st_semantics(doc, sc), [])
        self.assertIn("st-05-finish-records: the pid states of aaaa0001, aaaa0002 not compared", out.getvalue())
        # the ended- twin still decides eligibility there: a recipe that says otherwise fails
        doc["expect"]["records"]["aaaa0002"]["eligible"] = False
        with NT(), contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(len(FG.st_semantics(doc, sc)), 1)

    def test_symlink_without_the_right_is_not_run(self):
        d = tempfile.mkdtemp(prefix="xgen-setups-")
        self.addCleanup(shutil.rmtree, d, True)
        with open(os.path.join(d, "zz-link.json"), "w", encoding="utf-8") as f:
            json.dump({"id": "zz-link", "ruling": "r", "tests": "t", "note": "n", "expect": {},
                       "setup": [{"mkdir": "$TMP/a"}, {"symlink": "$TMP/b/l", "to": "$TMP/a"}]}, f)

        def no_right(*a, **k):
            e = OSError(22, "A required privilege is not held by the client")
            e.winerror = hostrun.ERROR_PRIVILEGE_NOT_HELD
            raise e
        out = io.StringIO()
        with NT(), mock.patch.object(FG, "SETUPS", d), mock.patch.object(FG.os, "symlink", no_right), \
                contextlib.redirect_stdout(out):
            problems, n = FG.check_setups(FG.brand())
        self.assertEqual((problems, n), ([], 0))
        self.assertIn("setups: setups/zz-link.json NOT RUN here: step 2 needs symlinks", out.getvalue())
        # any other symlink error stays a problem of the recipe
        with NT(), mock.patch.object(FG, "SETUPS", d), \
                mock.patch.object(FG.os, "symlink", side_effect=OSError(17, "exists")):
            problems, n = FG.check_setups(FG.brand())
        self.assertEqual(n, 1)
        self.assertEqual(len(problems), 1)
        self.assertIn("step 2", problems[0])

    @unittest.skipIf(os.name == "nt", "the stand-in for Git's sh is /bin/sh")
    def test_stub_git_starts_through_path_argv_on_windows(self):
        if not shutil.which("git"):
            self.skipTest("no git")
        seen = []

        def path_argv(name, path):       # what Windows gives: Git's sh on the stub copy found on PATH
            seen.append((name, path))
            hit = os.path.join(path.split(os.pathsep)[0], name)
            return ["/bin/sh", hit]
        with NT(), mock.patch.object(FG.hostrun, "path_argv", path_argv), \
                mock.patch.object(FG.os, "symlink", side_effect=AssertionError("a symlink on Windows")):
            problems, n = FG.check_stubs(FG.brand())
        self.assertEqual((problems, n), ([], 1))
        self.assertEqual([x[0] for x in seen], ["git"])
        self.assertTrue(seen[0][1].split(os.pathsep)[0].endswith("stubbin"))

    def test_relative_keys_use_slashes(self):
        with mock.patch.object(FG.os, "sep", "\\"), \
                mock.patch.object(FG.os.path, "relpath", return_value="tests\\fixtures\\transcripts\\T-16\\main.jsonl"):
            self.assertIn(FG.rel_of("x"), FG.INTENDED_MALFORMED)
        with mock.patch.object(FG.os, "sep", "\\"), \
                mock.patch.object(FG.os.path, "relpath", return_value="tests\\fixtures\\watcher\\T-10\\expected.json"):
            self.assertIn(FG.rel_of("x"), FG.LEGACY_TIME_OK)

    def test_no_bare_posix_starts(self):
        with open(os.path.join(REPO, "tools", "fixtures-gen"), encoding="utf-8") as f:
            src = f.read()
        for bare in ('["hostname", "-s"]', "os.uname()", "[sys.executable, tool]"):
            self.assertNotIn(bare, src)


def backslash_temp(test):
    """A temp folder whose real path holds `\\`, as Windows' temp path does (C:\\...\\t): on a POSIX
    host one folder named with backslashes, on Windows nested folders. tempfile and realpath keep
    that spelling, and JSON escapes each `\\`, as on Windows."""
    top = os.path.realpath(tempfile.mkdtemp(prefix="xgen-bs-"))
    test.addCleanup(shutil.rmtree, top, True)
    t = os.path.join(top, "t-win\\winkit\\w\\t")
    os.makedirs(t)
    return t


class FixturesGenBackslashTemp(unittest.TestCase):
    """fixtures-gen under a temp folder spelled with `\\`. NtPaths cannot run a recipe (git
    would be handed `\\` paths a POSIX git cannot use), and the rename drill's child process
    would get the real path functions, so these use the folder's name instead: every Scenario's HOME, TMP and
    ROOT, and the drill's copy, hold backslashes, which a JSON file escapes. A check that reads a
    raw temp path in JSON text fails here as it failed on Windows; the Mac and Linux runs, whose
    temp paths JSON leaves as they are, cannot show it."""

    def test_check_passes(self):
        """The whole --check, the rename drill and its child runs included, as X-gen runs it."""
        t = backslash_temp(self)
        # getattr: a fixtures-gen from before the drill's problem list (which has no such name)
        # still runs here, and fails as the Windows run did
        env = {k: v for k, v in os.environ.items() if k not in (FG.NO_DRILL_ENV, getattr(FG, "DRILL_PROBLEMS_ENV", None))}
        env.update(TMPDIR=t, TEMP=t, TMP=t)
        r = subprocess.run(hostrun.py_argv(os.path.join(REPO, "tools", "fixtures-gen")) + ["--check"], cwd=REPO,
                           env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True,
                           timeout=600)
        self.assertEqual(r.returncode, 0, r.stdout[-4000:])
        self.assertIn("\nFIXTURES CHECK: PASS\n", r.stdout)
        self.assertIn("\nrename: regenerate + check in a copy renamed to ", r.stdout)

    def test_canary_install_home(self):
        """The canary install plants $HOME only in JSON lines: its HOME check reads the JSON
        form there, and a recipe that plants no $HOME still fails it."""
        t = backslash_temp(self)
        d = tempfile.mkdtemp(prefix="xgen-bs-setups-")
        self.addCleanup(shutil.rmtree, d, True)
        recipe = os.path.join(d, "wb-canary-install.json")
        shutil.copy2(os.path.join(FG.SETUPS, "wb-canary-install.json"), recipe)
        homes, real = [], FG.wb_semantics

        def wb(doc, sc):
            homes.append(sc.v["HOME"])
            return real(doc, sc)

        def setups():
            with mock.patch.object(tempfile, "tempdir", t), mock.patch.object(FG, "SETUPS", d), \
                    mock.patch.object(FG, "wb_semantics", wb), contextlib.redirect_stdout(io.StringIO()):
                return FG.check_setups(FG.brand())
        self.assertEqual(setups(), ([], 1))
        self.assertIn("\\", homes[0])                              # the spelling took
        self.assertNotEqual(json.dumps(homes[0])[1:-1], homes[0])
        # the mutant: each $HOME in what the recipe writes moved elsewhere
        self.assertGreater(plant_no_home(recipe), 0)
        problems, _n = setups()
        self.assertIn("setups/wb-canary-install.json: no $HOME path is planted", problems)


def committed_auto():
    """What the committed module says `auto` answers: {(sid, verb, --json): [(exit code, stdout), ...]}
    in the order of the calls, and how many calls that is. A walk's `transcript` and `cut` are no calls."""
    with open(HR.OUT, encoding="utf-8") as f:
        text = f.read()

    def rows(name):
        at = text.index("[\n", text.index("export const " + name))
        body = text[at:text.index("\n]\n", at) + 2]
        return json.loads(re.sub(r",\n( ?\])", r"\n\1", body))
    out, n = {}, 0
    for w, steps in enumerate(rows("AUTO_WALKS")):
        for verb, args, reply in steps:
            if verb not in ("transcript", "cut"):
                out.setdefault(("%s-%d" % (HR.SID[:-2], w), verb, args), []).append((0, reply + "\n"))
                n += 1
    for verb, args, code in rows("AUTO_ARGS"):
        out.setdefault((HR.SID[:-2] + "-90", verb, args), []).append((code, ""))
        n += 1
    return out, n


class HelperReplies(unittest.TestCase):
    TMP = "C:\\w\\t\\replies-ab"
    SYS = {"SYSTEMROOT": "C:\\Windows", "WINDIR": "C:\\Windows", "COMSPEC": "C:\\Windows\\System32\\cmd.exe",
           "PATHEXT": ".COM;.EXE;.BAT;.CMD"}

    def test_spelling(self):
        sp = HR.Spelling(self.TMP, "/tmp/replies-ab")
        self.assertEqual(sp.helper(self.TMP), "/tmp/replies-ab")
        self.assertEqual(sp.helper(self.TMP + "\\home\\.local"), "/tmp/replies-ab/home/.local")
        self.assertEqual(sp.helper(self.TMP + "/summary.txt"), "/tmp/replies-ab/summary.txt")
        self.assertEqual(sp.helper("C:\\w\\t\\replies-abc"), "C:\\w\\t\\replies-abc")
        self.assertEqual(sp.forms(self.TMP + "\\home"), [self.TMP + "\\home", "C:/w/t/replies-ab/home", "/tmp/replies-ab/home",
                                                         "/c/w/t/replies-ab/home"])
        self.assertEqual(HR.Spelling("/tmp/r").forms("/tmp/r/home"), ["/tmp/r/home"])     # POSIX: one form

    def test_portable_reads_every_spelling(self):
        sp = HR.Spelling(self.TMP, "/tmp/replies-ab")
        home, stage = self.TMP + "\\home", self.TMP + "\\plugin"
        s = ("'/tmp/replies-ab/plugin/scripts/afk-compact-store' begin; /tmp/replies-ab/home/.local/x;"
             " C:/w/t/replies-ab/out.log; C:\\w\\t\\replies-ab\\home\\y; /c/w/t/replies-ab/home/z; /c/w/t/replies-ab/o")
        self.assertEqual("".join(HR.portable(s, self.TMP, home, "afk-compact", stage, sp)),
                         "'$PLUGIN/scripts/-store' begin; ~/.local/x; $TMP/out.log; ~\\y; ~/z; $TMP/o")

    def test_helper_env(self):
        home = self.TMP + "\\home"
        with mock.patch.object(os, "name", "posix"):
            self.assertEqual(sorted(HR.helper_env(self.TMP, home, "/usr/bin:/bin")),
                             ["HOME", "PATH", "STORE_TEST_CLAUDE_PID", "STORE_TEST_MODE", "STORE_TEST_NOW", "TMPDIR", "TZ"])
        with NT(), mock.patch.object(HR.os, "path", ntpath), mock.patch.dict(os.environ, self.SYS):
            e = HR.helper_env(self.TMP, home, "C:\\Git\\usr\\bin")
        # what helper-replay's Windows run gives a helper too: the system variables, USERPROFILE,
        # TEMP and TMP (here the temp dir's folder, where Git mounts the helper's /tmp)
        for k, v in self.SYS.items():
            self.assertEqual(e[k], v)
        self.assertEqual((e["USERPROFILE"], e["TEMP"], e["TMP"], e["TMPDIR"]), (home, "C:\\w\\t", "C:\\w\\t", self.TMP))

    def test_windows_setup_asks_cygpath_in_the_helpers_env(self):
        home, seen = self.TMP + "\\home", []

        def run(argv, env=None, **kw):
            seen.append((argv, env))
            return subprocess.CompletedProcess(argv, 0, (fake_cygpath(argv, env) + "\n").encode(), b"")
        on, real_git_path = files(*git_files(GIT), GIT + "\\mingw64\\bin\\git.exe"), hostrun.git_path
        with NT(), mock.patch.object(HR.os, "path", ntpath), mock.patch.dict(os.environ, self.SYS), \
                mock.patch.object(HR.hostrun, "git_dir", return_value=GIT), \
                mock.patch.object(HR.hostrun, "git_path", lambda g: real_git_path(g, on)), \
                mock.patch.object(HR.hostrun.subprocess, "run", run):
            sp, env = HR.windows_setup(self.TMP, home)
        self.assertEqual(env["PATH"], GIT + "\\mingw64\\bin;" + GIT + "\\usr\\bin")
        self.assertEqual(len(seen), 1)
        self.assertEqual(seen[0][0], [GIT + "\\usr\\bin\\cygpath.exe", "-u", self.TMP])
        self.assertEqual(seen[0][1], env)                  # cygpath ran with the helper's own env
        self.assertEqual((sp.tmp, sp.msys), (self.TMP, "/tmp/replies-ab"))
        with mock.patch.object(HR.hostrun, "git_dir", return_value=None), self.assertRaises(SystemExit):
            HR.windows_setup(self.TMP, home)
        with NT(), mock.patch.object(HR.os, "path", ntpath), mock.patch.object(HR.hostrun, "git_dir", return_value=GIT), \
                mock.patch.object(HR.hostrun, "msys_path", return_value=None), self.assertRaises(SystemExit):
            HR.windows_setup(self.TMP, home)

    @staticmethod
    def msys_route(nt=None):
        """The patches that let replay_os.msys_argv run for a faked Windows here: Git's bin/sh.exe
        has its runtime in Git's usr/bin (no msys-2.0.dll is on this host), and, under NtPaths
        (nt), the script and word file are written at the `\\` paths the tool hands it."""
        real_bin = replay_os.msys_bin

        def msys_bin(prog):
            p = prog.replace("\\", "/")
            return p.rsplit("/bin/", 1)[0] + "/usr/bin" if p.endswith("/bin/sh.exe") else real_bin(prog)
        st = contextlib.ExitStack()
        st.enter_context(mock.patch.object(replay_os, "msys_bin", msys_bin))
        if nt is not None:
            def mkstemp(prefix=None, dir=None):
                fd, p = tempfile.mkstemp(prefix=prefix, dir=FS(dir))
                return fd, NTP(p)
            st.enter_context(mock.patch.object(replay_os, "open", nt.open, create=True))
            st.enter_context(mock.patch.object(replay_os, "tempfile", types.SimpleNamespace(mkstemp=mkstemp)))
        return st

    @staticmethod
    def fake_helper(brand, calls, cygpaths, files_seen=None, fs=lambda p: p, raw_seen=None, lines=None):
        """A subprocess.run for record(): cygpath answers as fake_cygpath; the launcher's calls are
        recorded, the folder handoff-turn open makes is made, and the files ht_setup wrote are read
        at the first handoff-state call (raw_seen: every file record() wrote by then, as bytes
        read: the staged plugin's test marker and each file outside the staged plugin). A start
        on replay_os.msys_argv's script reads its word file: the call is recorded as Git's sh on
        the file's words after the PATH word and the program, and lines gets (the command line,
        [the PATH word, the program], the word files then in its folder). `auto` answers what the
        committed module says for that very call, and makes the session's folder as the helper does."""
        auto = committed_auto()[0]

        def run(argv, cwd=None, env=None, **kw):
            if argv[0].endswith("cygpath.exe"):
                cygpaths.append((argv, env))
                return subprocess.CompletedProcess(argv, 0, (fake_cygpath(argv, env) + "\n").encode(), b"")
            if len(argv) == 3 and FS(argv[1]).endswith("/msys-argv.sh"):
                with open(fs(argv[2]), "rb") as f:
                    words = [os.fsdecode(w) for w in f.read().split(b"\0")]
                if lines is not None:
                    folder = os.path.dirname(fs(argv[2]))
                    lines.append((argv, words[:2], sorted(x for x in os.listdir(folder) if x.startswith("argv-"))))
                assert words[-1] == "", "a word file ends with NUL"
                argv = [argv[0]] + words[2:-1]
            calls.append((argv, env, kw.get("input")))
            if argv[2] == "auto":
                _sh, _launcher, _auto, verb, _s, sid, _d, folder, _j, args = argv
                assert folder.startswith("/") and folder.endswith("/walks"), folder
                os.makedirs(os.path.join(os.path.dirname(fs(env["HOME"])), "walks", sid), exist_ok=True)
                code, said = auto[(sid, verb, args)].pop(0)
                return subprocess.CompletedProcess(argv, code, said.encode("utf-8"), b"")
            if argv[2:4] == ["handoff-turn", "open"]:    # the folder the helper's open makes
                os.makedirs(os.path.join(fs(env["HOME"]), ".local", "state", brand, "handoffs", ".watch", HR.SID,
                                         "handoff-turn"), exist_ok=True)
            if raw_seen is not None and "handoff-state" in argv and not raw_seen:
                top = os.path.dirname(fs(env["HOME"]))
                for dp, ds, fl in os.walk(top):
                    if dp == top:
                        ds.remove("plugin")
                        fl = fl + [os.path.join("plugin", ".store-test-stage")]
                    for f in fl:
                        with open(os.path.join(dp, f), "rb") as fh:
                            raw_seen[os.path.relpath(os.path.join(dp, f), top)] = fh.read()
            if files_seen is not None and "handoff-state" in argv and not files_seen:
                for dp, _d, fl in os.walk(os.path.dirname(fs(env["HOME"]))):
                    for f in fl:
                        if f.endswith((".stage", ".published")) or f in ("settings.json", "published"):
                            with open(os.path.join(dp, f), encoding="utf-8") as fh:
                                files_seen[f] = fh.read()
            ht = argv[argv.index("--ht") + 1] if "--ht" in argv else None
            out = (b'{"checkpoint_ms":{}}\n' if "checkpoint" in argv else
                   b"published x\n" if ("handoff-state" in argv and ht == HR.HT_PUBLISHED) else
                   b"publish-failed x\n" if ("handoff-state" in argv and ht == HR.HT_FAILED) else b"ok\n")
            return subprocess.CompletedProcess(argv, 0, out, b"")
        return run

    def test_record_on_windows(self):
        """record() under a faked Windows: each call starts as tool_argv gives, with the helper's
        Windows env, and hands the helper only the MSYS spellings of its temp paths that cygpath
        gives in that env (/tmp on its TMP), files ht_setup writes included."""
        calls, cygpaths, files_seen, lines = [], [], {}, []
        with NT(), mock.patch.dict(os.environ, self.SYS), mock.patch.object(HR.hostrun, "git_dir", return_value="C:\\Git"), \
                mock.patch.object(HR.hostrun, "git_path", return_value="C:\\Git\\mingw64\\bin;C:\\Git\\usr\\bin"), \
                mock.patch.object(HR.hostrun, "tool_argv", lambda p: ["C:\\Git\\bin\\sh.exe", p]), self.msys_route(), \
                mock.patch.object(HR.subprocess, "run", self.fake_helper(HR.brand(), calls, cygpaths, files_seen,
                                                                         lines=lines)):
            HR.record()
        self.assertTrue(calls)
        self.assertEqual(len(cygpaths), 1)
        self.check_no_word_on_the_command_line(calls, lines, "C:\\Git\\bin\\sh.exe", "C:/Git/usr/bin/sh.exe")
        for argv, env, data in calls:
            self.assertEqual(argv[0], "C:\\Git\\bin\\sh.exe")
            self.assertTrue(argv[1].endswith(os.path.join("plugin", HR.LAUNCHER_DIR, HR.brand() + "-store")))
            # the env cygpath spelt the temp dir in; `auto` has its processes in it too
            top = "/tmp/" + os.path.basename(os.path.dirname(env["HOME"]))
            self.assertEqual(env, dict(cygpaths[0][1], STORE_TEST_CLAUDE_PID="1:there", STORE_TEST_PS_W=top + "/ps-w.txt")
                             if argv[2] == "auto" else cygpaths[0][1])
            self.assertEqual(env["PATH"], "C:\\Git\\mingw64\\bin;C:\\Git\\usr\\bin")
            tmp = os.path.dirname(env["HOME"])
            self.assertEqual((env["TMP"], env["TEMP"], env["USERPROFILE"]), (os.path.dirname(tmp),) * 2 + (env["HOME"],))
            for k, v in self.SYS.items():
                self.assertEqual(env[k], v)
            for a in argv[2:]:
                self.assertNotIn(tmp, a)
            if data is not None:
                self.assertNotIn(tmp.encode("utf-8"), data)
        msys = "/tmp/" + os.path.basename(os.path.dirname(calls[0][1]["HOME"]))
        froms = [a for argv, _e, _d in calls for a in argv if a.endswith("summary.txt")]
        self.assertTrue(froms)
        self.assertTrue(all(a.startswith(msys + "/") for a in froms), froms)
        self.assertTrue(files_seen)
        for f, text in files_seen.items():
            self.assertIn(msys + "/", text, f)

    def check_no_word_on_the_command_line(self, calls, lines, sh, first):
        """Each launcher start is Git's sh on msys_argv's script and one word file, and every
        word after sh passes the Windows command line as it is (msys_cmdline_safe; a JSON word
        would not); the file runs the runtime's sh with this run's PATH and holds the call's own
        words, the words the command line would change among them, each file removed after its
        call."""
        self.assertEqual(len(lines), len(calls))
        for (line, head, files_then), (argv, _e, _d) in zip(lines, calls):
            self.assertEqual(len(line), 3, line)
            self.assertEqual(line[0], sh)
            self.assertTrue(replay_os.msys_cmdline_safe(line[1:]), line)
            self.assertEqual(head, ["", first])
            self.assertEqual(files_then, [os.path.basename(FS(line[2]))])      # the earlier ones are gone
            self.assertFalse(set(argv[2:]) & set(line[1:]), line)
        words = [a for argv, _e, _d in calls for a in argv[2:]]
        unsafe = sorted({a for a in words if not replay_os.msys_cmdline_safe([a])})
        self.assertIn("", unsafe)                                            # restart gate --model ""
        self.assertTrue(any(a.startswith('{"v":1,"ev":"nudge",') for a in unsafe), unsafe)
        self.assertTrue(any(a.startswith('{"v":1,"ev":"temp_path",') for a in unsafe), unsafe)
        self.assertEqual(len(calls), self.starts_wanted())

    @staticmethod
    def starts_wanted():
        """How many helper calls record() makes: every one of calls() but ht_setup's step, the
        dispatch and the hook of each chain(), the walks' steps and the argument forms of `auto`."""
        return len(HR.calls("/tmp/x")) - 1 + 2 * len(HR.chain()) + committed_auto()[1]

    @unittest.skipUnless(os.path.exists("/bin/bash"), "Git's sh launchers stand in as /bin/bash")
    def test_record_through_the_word_file_matches_the_committed_replies(self):
        """record() with the Windows start (start_argv) run for real here: a Git folder whose
        bin/sh.exe and usr/bin/sh.exe are this host's bash and whose usr/bin holds the runtime's
        dll name, so the script reads the word file and execs the launcher. The replies are the
        committed module's, byte for byte: the route hands every word over as it is, the JSON
        words of the log calls and the empty --model word included. The helper is told that it runs
        under MSYS and that no Windows process has pid 1, as `ps -W` says on every Windows: a walk
        that counts on one must bring it."""
        git = tempfile.mkdtemp(prefix="xgen-git-")
        self.addCleanup(shutil.rmtree, git, True)
        for d in ("bin", os.path.join("usr", "bin")):
            os.makedirs(os.path.join(git, d))
            os.symlink("/bin/bash", os.path.join(git, d, "sh.exe"))
        open(os.path.join(git, "usr", "bin", replay_os.MSYS_DLL), "w").close()
        sh, starts, real_run = os.path.join(git, "bin", "sh.exe"), [], subprocess.run

        def posix_setup(tmp, home):
            with mock.patch.object(HR.hostrun, "windows", lambda: False):
                env = HR.helper_env(tmp, home, "/usr/bin:/bin:/usr/sbin:/sbin")
            listing = os.path.join(git, "ps-w.txt")
            with open(listing, "w") as f:
                f.write("      PID    PPID    PGID     WINPID   TTY         UID    STIME COMMAND\n"
                        "  4194308       0       0          4   ?             0 09:00:00 System\n")
            return HR.Spelling(tmp), dict(env, STORE_TEST_OS="msys", STORE_TEST_PS_W=listing)

        def run(argv, **kw):
            starts.append(list(argv))
            return real_run(argv, **kw)
        with mock.patch.object(HR.hostrun, "windows", lambda: True), mock.patch.object(HR, "windows_setup", posix_setup), \
                mock.patch.object(HR.hostrun, "tool_argv", lambda p: [sh, p]), \
                mock.patch.object(HR.subprocess, "run", run):
            text = HR.record()
        self.assertEqual(len(starts), self.starts_wanted())
        for argv in starts:
            self.assertEqual((argv[0], len(argv), os.path.basename(argv[1])), (sh, 3, "msys-argv.sh"), argv)
        with open(HR.OUT, encoding="utf-8", newline="") as f:
            self.assertEqual(text, f.read())

    @unittest.skipIf(os.name == "nt", "the emulation stands in for Windows on a POSIX host")
    def test_record_on_nt_paths(self):
        """record() with Windows' path spelling (NtPaths), the real tool_argv and windows_setup:
        sh gets the launcher's path with `/`, and the launcher's own `case $0` lines find the
        staged plugin folder from it (a `\\`-only $0 gives `.`, the work folder's parent as root);
        cygpath runs in the helper's env, whose TMP holds the temp dir."""
        nt = NtPaths()
        H = nt.load("tools_helper_replies_ntemu", "tools/helper-replies-gen")
        with open(os.path.join(REPO, "plugin", H.LAUNCHER_DIR, H.brand() + "-store"), encoding="utf-8") as f:
            m = re.search(r"(?ms)^self=\$0\n.*?^case \$self in\n.*?^esac\n", f.read())
        self.assertIsNotNone(m, "the launcher's $0 lines")
        here_of = lambda zero: subprocess.run(["/bin/sh", "-c", m.group(0) + 'printf %s "$here"', zero],
                                              stdout=subprocess.PIPE, universal_newlines=True, check=True).stdout
        self.assertEqual(here_of("C:\\w\\plugin\\scripts\\x-store"), ".")      # what a `\\` $0 gives
        calls, cygpaths, raw_seen, lines = [], [], {}, []
        with NT(), mock.patch.dict(os.environ, self.SYS), mock.patch.object(hostrun, "git_dir", return_value=GIT), \
                mock.patch.object(hostrun, "open", nt.open, create=True), self.msys_route(nt), \
                mock.patch.object(H.subprocess, "run", self.fake_helper(H.brand(), calls, cygpaths, fs=FS,
                                                                        raw_seen=raw_seen, lines=lines)):
            H.record()
        self.assertTrue(calls)
        self.check_no_word_on_the_command_line(calls, lines, SH, "C:/Program Files/Git/usr/bin/sh.exe")
        self.assertEqual([e for _a, e in cygpaths], [calls[0][1]])
        stage_dir = None
        for argv, env, data in calls:
            self.assertEqual(argv[0], SH)
            self.assertNotIn("\\", argv[1])
            self.assertTrue(argv[1].endswith("/plugin/" + H.LAUNCHER_DIR + "/" + H.brand() + "-store"), argv[1])
            stage_dir = argv[1].rsplit("/", 1)[0]
            tmp = ntpath.dirname(env["HOME"])
            self.assertIn("\\", tmp)                                       # the emulation took
            self.assertEqual(env["TMP"], ntpath.dirname(tmp))
            for a in argv[2:]:
                self.assertNotIn(tmp, a)
                self.assertNotIn(tmp.replace("\\", "/"), a)
            if data is not None:
                self.assertNotIn(tmp.encode("utf-8"), data)
        self.assertEqual(here_of(calls[0][0][1]), stage_dir)
        froms = [a for argv, _e, _d in calls for a in argv if a.endswith("summary.txt")]
        self.assertTrue(froms and all(a.startswith("/tmp/replies-") for a in froms), froms)
        # what the helper reads is LF only, as on the Mac (Windows' text mode would write CRLF)
        for f in ("summary.txt", "summary-trailer.txt", os.path.join("plugin", ".store-test-stage")):
            self.assertIn(f, raw_seen)
        self.assertGreaterEqual(sum(f.endswith((".stage", ".published", "body.md")) for f in raw_seen), 6)
        for f, data in sorted(raw_seen.items()):
            self.assertNotIn(b"\r", data, f)

    def test_off_windows_start_unchanged(self):
        with mock.patch.object(os, "name", "posix"):
            self.assertEqual(hostrun.tool_argv("/r/plugin/scripts/launcher"), ["/r/plugin/scripts/launcher"])


if __name__ == "__main__":
    unittest.main()
