"""tools/lib/hostrun.py: how a repo tool starts a `#!` script or a PATH program on this host.
Python 3.9+, standard library only.

A POSIX host runs a `#!` file by its path and finds a program by its name on PATH. Windows'
CreateProcess does neither for a script: it runs no `#!` line (a script named by its path gives
[WinError 193], "not a valid Win32 application"), and for a bare name it looks in the system
folders before PATH (System32's hostname.exe before a PATH stub named hostname) and never finds an
extension-less stub at all. So on Windows (os.name 'nt', read at each call):

- tool_argv(path): a python `#!` script runs under this Python (sys.executable, `-X utf8` when this
  run has UTF-8 mode, `-B`); an sh or bash one under Git for Windows' <git>/bin/sh.exe or
  bin/bash.exe (git_dir), its path handed over with `/` separators (sh_path); any other file by
  its path. Off Windows: [path].
- py_argv(path): this Python on a Python file, on every host (the same flags).
- which(name, path): PATH's first folder holding `name` or `name.exe`, in PATH order only, as an
  MSYS shell finds a program (None when none does). Off Windows: shutil.which.
- path_argv(name, path): tool_argv of which(name, path), else [name]. Off Windows: [name] (the
  host finds it on the PATH of the environment it is given).
- git_dir(): the Git for Windows folder, or None: the one CLAUDE_CODE_GIT_BASH_PATH names (read
  first, as Claude Code reads it), else the first PATH folder that is part of a Git for Windows
  install (its cmd, where the installer's default PATH points and git.exe sits, bin, usr/bin or
  mingw64/bin), else %ProgramFiles%/Git. A folder counts only when is_git: its bin holds the
  bash.exe and sh.exe launchers, its usr/bin cygpath.exe and its cmd or mingw64/bin (or another
  MSYSTEM's bin) git.exe, so an MSYS2 usr/bin, Cygwin's bin or WSL's System32 bash.exe never
  does. An sh tool
  runs under that Git's bin/sh.exe (bin/bash.exe for bash): the launcher Claude Code (bin/
  bash.exe) and the kit's git-bash steps start, which sets MSYSTEM and puts the folder with
  git.exe (mingw64/bin) and usr/bin first on the tool's PATH (Git for Windows' git-wrapper, as
  replay_os.msys_call_path reads it too; no test here runs it), so the tool's own programs (dirname, tr, git) are found from
  any caller's PATH.
- git_path(git): the PATH of a POSIX host's system folders in Git's form: the folder with git.exe
  (mingw64/bin, clangarm64/bin or mingw32/bin) and usr/bin. <git>/bin is no such folder: MSYS
  reads it as /bin, which Git mounts on /usr/bin, so its git.exe is out of reach there.
- msys_path(path, git, env): the path as Git's MSYS runtime spells it (cygpath -u) for a child
  started with env, or None. The spelling depends on that env: Git mounts /tmp on the child's
  temp folder (usertemp: its TMP, else TEMP), so ask with the env the path's reader gets.
- system_env(): the Windows variables a child needs whatever env it is given (SYSTEMROOT,
  WINDIR, COMSPEC, PATHEXT), as this process has them; {} off Windows.
- child_env(env): env with system_env added on Windows (a name env sets in any case is kept):
  the env every X-gen tool hands a child it starts with an env of its own (git.exe, Git's sh,
  the helper). Off Windows: a copy of env.
- host(): the host name the Perl helper records (uname's node name; Windows: the computer name).
"""
import ntpath, os, shutil, socket, subprocess, sys

SH_NAMES = ("sh", "bash", "dash", "ash")
# The folders of a Git for Windows install that its installer or Git Bash put on PATH, by their
# last one or two names (git.exe sits in cmd and in the MSYSTEM's bin)
GIT_PATH_DIRS = (("cmd",), ("bin",), ("usr", "bin"), ("mingw64", "bin"), ("clangarm64", "bin"), ("mingw32", "bin"))
MSYSTEM_BINS = ("mingw64", "clangarm64", "mingw32")
# The files every Git for Windows has (is_git), besides a git.exe in cmd or an MSYSTEM's bin
GIT_MARKERS = (("bin", "bash.exe"), ("bin", "sh.exe"), ("usr", "bin", "cygpath.exe"))
SYSTEM_VARS = ("SYSTEMROOT", "WINDIR", "COMSPEC", "PATHEXT")
ERROR_PRIVILEGE_NOT_HELD = 1314    # a Windows symlink without the right (no Developer Mode)


class NoShell(OSError):
    """A `#!/bin/sh` script on a Windows host with no Git for Windows found to run it."""


def windows():
    return os.name == "nt"


def interpreter(path):
    """The interpreter a `#!` line names, as a bare name (`/usr/bin/env python3` gives python3),
    or None for a file with no `#!` line (or one that cannot be read)."""
    try:
        with open(path, "rb") as f:
            head = f.readline(512)
    except OSError:
        return None
    if not head.startswith(b"#!"):
        return None
    words = head[2:].decode("utf-8", "replace").split()
    if not words:
        return None
    prog = words[0].replace("\\", "/").rsplit("/", 1)[-1]
    if prog == "env":
        rest = [w for w in words[1:] if not w.startswith("-") and "=" not in w]
        if not rest:
            return None
        prog = rest[0].replace("\\", "/").rsplit("/", 1)[-1]
    return prog


def py_argv(path):
    """This Python on the Python file path, with this run's UTF-8 mode and no bytecode files."""
    return [sys.executable] + (["-X", "utf8"] if sys.flags.utf8_mode else []) + ["-B", path]


def _git_of(exe_path):
    """<git> for a file in one of Git's GIT_PATH_DIRS (<git>/bin/<x>.exe, <git>/usr/bin/<x>.exe,
    <git>/cmd/<x>.exe, ...; either separator), longest match first, else None."""
    parts = exe_path.replace("/", "\\").rstrip("\\").split("\\")[:-1]
    for tail in sorted(GIT_PATH_DIRS, key=len, reverse=True):
        if len(parts) > len(tail) and [x.lower() for x in parts[-len(tail):]] == list(tail):
            g = "\\".join(parts[:-len(tail)])
            return g + "\\" if g.endswith(":") else (g or None)    # a drive root (C:\) keeps its backslash
    return None


def is_git(g, isfile=os.path.isfile):
    """g is a Git for Windows folder: its bin holds the bash.exe and sh.exe launchers, its usr/bin
    MSYS's cygpath.exe, and its cmd or an MSYSTEM's bin (MSYSTEM_BINS) git.exe. Cygwin's root has
    bin/bash.exe and bin/sh.exe too, but no usr/bin (Cygwin mounts /usr/bin on its bin) and no
    git.exe there; an MSYS2 root has no bin launchers."""
    if not g or not all(isfile(ntpath.join(g, *p)) for p in GIT_MARKERS):
        return False
    return any(isfile(ntpath.join(g, d, "git.exe")) for d in ("cmd",) + tuple(ntpath.join(m, "bin") for m in MSYSTEM_BINS))


def git_dir(environ=None, isfile=os.path.isfile):
    """The Git for Windows folder whose bin/sh.exe runs a `#!/bin/sh` script: the one
    CLAUDE_CODE_GIT_BASH_PATH names (<git>/bin/bash.exe or <git>/usr/bin/bash.exe), else the
    first PATH folder of a Git install (GIT_PATH_DIRS: cmd, bin, usr/bin, mingw64/bin), else
    %ProgramFiles%/Git; each only when is_git (WSL's System32 bash.exe, an MSYS2 usr/bin and Cygwin's
    bin never are). None when none is."""
    environ = os.environ if environ is None else environ
    has_sh = lambda g: is_git(g, isfile)
    given = environ.get("CLAUDE_CODE_GIT_BASH_PATH")
    if given:
        g = _git_of(given)
        if has_sh(g):
            return g
    for d in (environ.get("PATH") or "").split(";"):
        d = d.strip().strip('"')
        if not d:
            continue
        g = _git_of(ntpath.join(d, "sh.exe"))
        if has_sh(g):
            return g
    pf = environ.get("ProgramFiles")
    if pf and has_sh(ntpath.join(pf, "Git")):
        return ntpath.join(pf, "Git")
    return None


def sh_path(path):
    """A Windows path as an MSYS sh is handed it to run: with `/` separators (C:/w/x/script). A
    script that finds its own folder from $0 the POSIX way (`case $0 in */*)`, as the plugin's
    launcher does) reads none from a `\\`-only path: it would take the current folder instead.
    The MSYS runtime opens either spelling; Claude Code's `${CLAUDE_PLUGIN_ROOT}/scripts/...` and
    the kit's own starts hand over a `/` too."""
    return path.replace("\\", "/")


def tool_argv(path, environ=None, isfile=os.path.isfile):
    """The argv that runs the file path with no arguments on this host (append the arguments).
    Windows: a python `#!` script under this Python; an sh-family one under Git's bin/sh.exe (or
    bin/bash.exe for bash) on sh_path(path), NoShell when no Git for Windows is found; else
    [path]."""
    if not windows():
        return [path]
    prog = interpreter(path)
    if prog is None:
        return [path]
    if prog.startswith("python"):
        return py_argv(path)
    if prog in SH_NAMES:
        g = git_dir(environ, isfile)
        if g is None:
            raise NoShell("no Git for Windows to run {} (#!{}): set CLAUDE_CODE_GIT_BASH_PATH to Git's "
                          "bin\\bash.exe, or put Git's cmd folder on PATH".format(path, prog))
        return [ntpath.join(g, "bin", ("bash" if prog == "bash" else "sh") + ".exe"), sh_path(path)]
    return [path]


def which(name, path, isfile=os.path.isfile):
    """The program name on the search path `path` (the host's PATH form). Windows: the first PATH
    folder, in PATH order alone, holding `name` or `name.exe` (MSYS's lookup: an extension-less
    stub counts; System32 is not searched first). Elsewhere shutil.which."""
    if not windows():
        return shutil.which(name, path=path)
    for d in (path or "").split(";"):
        d = d.strip().strip('"')
        if not d:
            continue
        for cand in (name, name + ".exe"):
            p = ntpath.join(d, cand)
            if isfile(p):
                return p
    return None


def path_argv(name, path, environ=None, isfile=os.path.isfile):
    """The argv that runs the program `name` from the search path `path` (append the arguments):
    off Windows [name], which the host finds on the PATH of the environment it is given; on
    Windows tool_argv of which(name, path), else [name]."""
    if not windows():
        return [name]
    hit = which(name, path, isfile)
    return tool_argv(hit, environ, isfile) if hit else [name]


def git_path(git, isfile=os.path.isfile):
    """The PATH (Windows form) that stands for a POSIX host's system folders under Git's MSYS
    runtime: the folder with git.exe (the first of MSYSTEM_BINS' bin holding one) and usr/bin."""
    bins = [ntpath.join(git, m, "bin") for m in MSYSTEM_BINS]
    return ";".join([b for b in bins if isfile(ntpath.join(b, "git.exe"))][:1] + [ntpath.join(git, "usr", "bin")])


def system_env(environ=None):
    """SYSTEM_VARS as this process has them (Windows); {} off Windows."""
    if not windows():
        return {}
    environ = os.environ if environ is None else environ
    return {k: environ[k] for k in SYSTEM_VARS if k in environ}


def child_env(env, environ=None):
    """A copy of env, the whole env of a child a tool starts, with system_env added on Windows for
    each of its names env does not set in any case (Windows' names are case-blind: SystemRoot is
    SYSTEMROOT). Off Windows: a plain copy."""
    out = dict(env)
    have = {k.upper() for k in out}
    out.update({k: v for k, v in system_env(environ).items() if k.upper() not in have})
    return out


def msys_path(path, git, env=None, run=None):
    """path as Git's MSYS runtime spells it (<git>/usr/bin/cygpath.exe -u) in a child started with
    env (None: this process's), or None. Give the env of the child that reads the path: /tmp is
    that env's temp folder (Git's usertemp mount). run: subprocess.run, read at the call."""
    try:
        r = (run or subprocess.run)([ntpath.join(git, "usr", "bin", "cygpath.exe"), "-u", path], env=env, stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=30)
    except (OSError, subprocess.SubprocessError):
        return None
    out = r.stdout.decode("utf-8", "replace").strip() if isinstance(r.stdout, bytes) else (r.stdout or "").strip()
    return out if r.returncode == 0 and out.startswith("/") and "\n" not in out else None


def host():
    """The host name the Perl helper records: uname's node name; on Windows, which has no
    os.uname, the computer name."""
    return socket.gethostname() if windows() else os.uname().nodename
