"""tools/lib/isolate.py: the environment a test or runner gives every hook, plant, generated or
mutated script and kit script it starts, and a guard that refuses any other (an earlier
incident: a planted hook run with the real HOME wiped a user's settings).
tests/helper/Isolate.pm is its Perl twin (the same allow-list rule). Python 3.9+, standard
library only.

env(base, env=None, keep=(), **values) -> a copy of env (default os.environ) where
  - HOME, USERPROFILE and XDG_CONFIG_HOME name a fake home, <base>/<the real home's folder name>
    (made; XDG_CONFIG_HOME is its .config), so a write to "$HOME/.claude/settings.json" lands
    there; the name is the real one's because a profile folder's name reads as the user's name
    (runkit.py's masking: a fake home named "home" would mask every "home" in a log);
  - CLAUDE_CONFIG_DIR, CLAUDECODE and every other CLAUDE_* and ANTHROPIC_* name are gone
    (a name in keep stays; values given here are set last and checked like the rest);
  - a variable whose value (or a PATH-list part of it) lies in a real home's .claude or .config
    is gone, and so is such a PATH folder (a user's PATH may hold ~/.claude/<tool>/bin);
  - a TMPDIR, TMP or TEMP in a real home becomes <base>/tmp and (Windows) an APPDATA or
    LOCALAPPDATA there becomes the fake home's AppData/Roaming or AppData/Local (made); any other
    value but PATH that names a path in a real home outside this checkout (REPO_DEFAULT) is gone;
  - <base>/stub-bin comes first on PATH, holding a `claude` (and on Windows `claude.cmd`) that
    appends a line to <base>/stub-bin/claude-called and exits 1: a planted Claude Code call
    reaches the stub, never the user's install or login. On Windows the PATH folders that hold
    a claude.exe other than a stub are dropped: CreateProcess (an argv-list call in a child)
    appends only .exe, so it would walk past the stub's claude.cmd to the real claude.exe.
call_problems(e, allowed, cwd=None, allow_real_claude=False) -> [why] for the environment of a
  call whose env a case or a record gives (tests/helper/Isolate.pm's problems is its twin;
  tools/helper-replay checks each record's call with it):
  - no HOME (on Windows no USERPROFILE either): a child would take the account's own home;
  - HOME, USERPROFILE, XDG_CONFIG_HOME or CLAUDE_CONFIG_DIR not allow-listed: each must have no
    `.` or `..` part and every form of it (the text as given, a relative one against cwd, and
    its real path) must lie in a folder of allowed (whole path parts; the folders the caller
    made);
  - the second check, by identity (os.stat's st_dev and st_ino, so letter case and links do
    not matter): the value is a real home, or it or a folder above it is a real home's .claude
    or .config;
  - what lies under each of those folders: every link in its tree (HOME/.claude, a deeper
    HOME/.claude/handoffs) resolves inside allowed (tree_problems), so a write the child makes
    under its home never goes through a link to a real .claude;
  - every other absolute path the call is given (an env value or a PATH part of one, its cwd)
    that lies in allowed by its text lies there by its real path too (real_path: every link on
    the way followed, a dangling one too);
  - unless allow_real_claude: any value, or a PATH-list part of one, that lies in a real home's
    .claude or .config (in_real_config: by identity, as written and with `..` resolved, or the
    path's text in it, any letter case; a relative value or piece read against cwd as the helper
    reads a path, word_forms with rel, so `../../<home>/./.claude/x` is caught), so a case's CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT, LOG_DIR
    or DISPOSABLE_ROOT cannot point the helper there; and a first `claude` on PATH that is the
    real Claude Code binary, or is not a stub and lies outside allowed (a case's own fake claude
    in its temp folder passes);
  - root_problems(e, allowed, None, cwd, readonly): a write root (WRITE_ROOT_KEYS) outside
    allowed, a cwd whose repository leads out of allowed (git_problems) and, unless
    allow_real_claude, any other value in a real home outside allowed and readonly.
  It reads env values and whole argv words, not shell code or a script's body: the OS write
  sandbox (sandboxed) is the layer for those.
root_problems(e, allowed, argv=None, cwd=None, readonly=(), allow_real_claude=False) -> [why]
  (Isolate.pm's root_problems, the same lists): each write root (write_roots: every place the
  helper reads one, settings.pm's dir options OPTION_ROOT_KEYS as CLAUDE_PLUGIN_OPTION_<KEY>, as
  an argv flag in any spelling, `--f v` or `--f=v`, in the child's settings file and as a named
  plugin's manifest default, its file options OPTION_READ_KEYS there going to the real-home rule; CLAUDE_PLUGIN_DATA, STORE_RECORD_DIR,
  STORE_TEST_TRACE, STORE_TEST_ANSWER_OUT (a file the native helper makes in test mode),
  STORE_RECORD_NOTE (a file the launcher makes in test mode, a relative name too), STORE_RECORD_FAULT (one the recorder makes), GIT_DIR, GIT_WORK_TREE and git's other repository places; --to, --out, --dir),
  read as the helper reads it (child_path: `~` from the child's HOME, a relative one against its
  cwd, `..` by text; on Windows Git Bash's /x/... drive form and /tmp mount form in their Windows
  spelling, msys_path), passes path_problems and has no link under it that resolves outside allowed;
  a cwd in allowed passes git_problems; and, unless allow_real_claude, no other env value or
  PATH-list part (PATH's own folders are read, never written), argv word (but argv[0], the program
  run) or cwd lies in a real home (a relative value or piece read from the cwd too: word_forms)
  (in_real_home) unless it lies in allowed or in readonly (and this checkout, REPO_DEFAULT) by its
  text and its real path. A value's absolute paths are read from it and from each piece after
  `=`, `,`, a quote or a blank (_abs_parts).
call_problems(..., trees=dirs): a start outside an OS sandbox also has every link in those
  folders' trees checked to resolve inside allowed (Isolate.pm problems' trees).
git_problems(d, allowed) -> [why] for git run in d: the repository it finds, searched up through
  allowed, is a folder or a gitfile (`gitdir: X`) whose real path, commondir, core.worktree and
  include.path lie in allowed. git_ceiling(allowed) -> the GIT_CEILING_DIRECTORIES value that
  stops git's own search at allowed's top. in_real_home(p) -> the real home p is or lies in.
problems(e, allowed, cwd=None, allow_real_claude=False) -> [why] for an environment env() did not
  make: call_problems, and a CLAUDE_CONFIG_DIR, a CLAUDE_* / ANTHROPIC_* name other than
  CLAUDE_PLUGIN_ROOT, a first `claude` on PATH that is not a stub (on Windows also any
  claude.exe on PATH that is not one).
  A real home is this account's home (the password database; on Windows the profile Windows
  keeps, never HOME or USERPROFILE: _windows_profile), ISOLATE_REAL_PROFILE (REAL_PROFILE_KEY)
  when a parent passes one on (the Windows kit's isolated_env: the user's profile), and the HOME
  and USERPROFILE this process started with. ISOLATE_REAL_PROFILE names a home on purpose and is
  read by isolate alone: env() keeps it and the real-home rule does not read its value.
argv_problems(argv, e, allow_real_claude=False) -> [why] when argv starts the real Claude Code
  binary: argv[0] (found on e's PATH when it has no folder) is one, or an argv word names one; on
  Windows a bare `claude` argv[0] too (CreateProcess searches this process's own PATH, not e's).
  A real Claude Code binary is CLAUDE_CODE_EXECPATH, <home>/.local/bin/claude(.exe), each
  <home>/.local/share/claude/versions/* and the first claude on the PATH this process started
  with, except a stub (a file whose head says "stub: a ... claude call").
guard(allowed, forbidden=(), allow_real_claude=False, sandbox=False) -> a context manager: while
  it is active every process start this interpreter makes through the standard library is
  refused with IsolationError before it starts when its env is missing or has
  problems(env, allowed, cwd), when argv_problems has any, when an argv word lies in a real
  home's .claude or .config (in_real_config, unless allow_real_claude), or when its cwd lies
  under, or an argv word names a path under, a folder of forbidden (whole path parts, also
  inside a longer word such as an `sh -c` script); with sandbox, also when it is not started
  through sandboxed() with folders that all lie in allowed. It sees: the audit events
  subprocess.Popen, os.posix_spawn, os.exec and os.spawn (so subprocess.run, call,
  check_output and a Popen imported before the guard too), and _posixsubprocess.fork_exec,
  which raises no audit event (multiprocessing's spawn and forkserver starts go through it;
  isolate wraps it while it is loaded). os.system, os.fork (multiprocessing's fork start too),
  os.forkpty, pty.spawn and os.startfile are refused always (no env to check). allowed and
  forbidden are sets the caller may add to later. NOT seen: starts made outside the standard
  library's calls (ctypes, a C extension's own fork or exec, a _posixsubprocess.fork_exec
  imported by name before isolate loaded); the OS write sandbox is the layer for code the
  checks miss.
real_path(p, cwd=None) -> p with every link on the way followed (a dangling one too), `..` as the
  OS takes it, the missing rest kept; None for a link loop (Isolate.pm's real_path).
path_problems(p, allowed, what, nofollow=False) -> [why] for a path a runner itself writes,
  makes, links or touches: absolute, in allowed by its text (`..` by text) and by its real path
  (the last part too unless nofollow), no real home, in no real .claude or .config; so a write
  through a link out of allowed is refused. link_problems(link, target, allowed) -> [why] for a
  link about to be made: its place (nofollow) and its target (a relative one read from the real
  path of the link's folder) pass path_problems, so a link out of allowed is refused when made.
  path_problems also refuses a regular file with more than one name when a name of it lies
  outside allowed (hardlink_problems: a hard link to a real .claude/settings.json passes every
  link check, and a write or an append through it changes that file; a file with all its names
  in allowed, such as the helper's link() lock fallback, passes).
  tree_problems(d, allowed) -> [why] for each link under d (on Windows any reparse point, a
  directory junction too: _is_link) that resolves outside allowed and each
  regular file under d with a name outside allowed, and for each folder under d it cannot list
  (fail closed: a child can leave a folder it can still pass through, mode 0300, but no one can
  list, and a link out in it would go unseen; one gone since its parent was listed is skipped);
  argv_link_problems(argv, allowed, readonly=(), allow_real_claude=False) the same rule for argv
  words, with root_problems' argv rules (guard applies it). These are
  Isolate.pm's path_problems, link_problems and tree_problems: one rule in two languages.
open_guarded(p, allowed, what, new=False, append=False, rw=False, truncate=True, mode=0o600) -> a
  raw fd to write p (tests/helper/run.pl's open_guarded): path_problems before and after its
  folders are made; the open never follows a link at its last part (O_NOFOLLOW; new: O_EXCL, a
  fresh name, so nothing at all may stand there); the file it opened must be the one at p's real
  path in allowed (fstat against lstat) with no name outside allowed (hardlink_problems); only
  then is it truncated (not new, not append, truncate). opened_problems(fd, p, allowed) is that
  after-open check alone (a file another call opened: a Windows CreateFileW). IsolationError when
  refused. The runners' own files in a folder a child may write (a round's io files, setup
  writes, stubs, a stand-in's lock) are opened so.
drop_config_dirs(path, sep=None) -> a PATH without the folders in or naming a real .claude or
  .config (env() leaves them out the same way).
in_real_config(path) -> the real .claude or .config path lies in (by identity, `..` resolved too,
  or by its text in any letter case), else None; word_config(word) the same for an argv word
  (an absolute path, or one named anywhere in its text).
drop_real_claude_dirs(path, allowed=()) -> a PATH without the folders whose claude is not a stub
  and lies outside allowed.
sandbox_kind() -> "sandbox-exec" (macOS), "bwrap" (Linux with bubblewrap) or None.
sandboxed(argv, writable, docker=False) -> argv wrapped in the OS write sandbox. What it holds:
  the child and everything it starts may write files only in the writable folders (and
  /dev/null, /dev/fd/*, a terminal's output: /dev/tty, /dev/ttys*); it may not ioctl a terminal
  (macOS: file-ioctl denied on /dev/tty and /dev/ttys*, shown denying TIOCSTI, so it cannot push
  input into the user's shell; Linux: bwrap --new-session, no controlling terminal); the stub
  folders isolate.env made there (<w>/stub-bin, <w>/iso/stub-bin) are read-only (the stub's call
  mark, which env makes, takes data only, and the stub never appends through a link put in its
  place); it runs none of NO_EXEC (launchctl, osascript, open, at, batch, crontab and the like:
  they ask a process outside the sandbox to run code; Isolate.pm @NO_EXEC), and (macOS) makes
  neither of their requests itself: no LaunchServices open (lsopen) and no AppleEvent sent
  (appleevent-send), so no app such as Terminal runs a file for it. It opens no socket
  out or in, by IP or unix path (macOS:
  network-outbound, -inbound and -bind denied; Linux: --unshare-all and a tmpfs over /run), so
  it cannot ask a daemon that listens on one (the Docker daemon, a terminal multiplexer, a
  session bus) to act for it. It runs nothing from the writable folders but those stubs
  (macOS; on Linux bwrap cannot forbid that, so a copied binary there still runs), no file
  named claude, claude.exe or claude.cmd but a stub, nothing in a real home's
  .local/share/claude (Linux: hidden by a tmpfs) and no known real Claude Code binary; (macOS)
  it reaches no keychain service. What it does NOT hold: a write that a process outside the
  sandbox makes for the child through a channel left open (macOS mach services such as
  launchd's job submission; Linux: none known with --unshare-all), and reads (a child may read
  any file the account can). docker=True (macOS only) is the PROBE_PWSH client's own profile:
  the same, plus a connect to the Docker socket alone, and only for `docker run` whose options
  before the image are all on an allow-list (docker_run_problems: --rm, -i, -t and a group of
  those two letters, --network none, -e/--env NAME=VALUE, --entrypoint, -w/--workdir,
  --platform; any other word that starts with '-' is refused, so no mount, volume, device, host,
  privilege or namespace word gets in in any spelling: -vX, -iv X, --net host), so the kit code
  that runs in the container gets no host folder. A writable folder that is or holds a real home, or lies
  in a real home's .claude or .config, is refused, and so is one that is a link or a pinned root no
  longer the folder pinned; each writable folder's own entry is not writable (macOS: a deny of its
  literal path; bwrap: a bind mount, which cannot be removed), so a child cannot remove the folder
  and put a link in its place; with no sandbox here it raises IsolationError. A kit script that a static check could miss (a getpwuid home, a path no check
  reads) runs only so.
  helper=True (sandbox-exec alone; Isolate.pm sandbox_argv's profile for a helper run): the
  same, but the child may run programs from the writable folders (a scenario's or launcher
  case's stubs, the staged entry there) and starts the set-uid /bin/ps (OUT_EXEC), which macOS
  will not start inside a sandbox and the helper reads process start times with, out of it
  (`(with no-sandbox)`), and nothing else.
helper_in_sandbox() -> True where a runner starts the helper itself in the OS write sandbox
  (sandboxed(helper=True)): macOS. Under bwrap the helper stays outside (its pid namespace would
  hide the pids the helper reads), and Windows has no sandbox: there start_problems(outside=True)
  checks the runner's folders' trees before each start instead.
start_problems(e, own, allowed, cwd=None, readonly=(), outside=False) -> [why] for a helper call
  a runner starts with env e, its own argv words own (the words a scenario or a case gives,
  after substitution; not the runner's program words) and cwd: call_problems (with the trees of
  allowed when it starts outside the OS sandbox), the first word that lies in or names a real
  .claude or .config (word_config) and argv_link_problems: the checks tools/helper-replay's record
  replays make, for the scenarios runner (tools/lib/scenarios.py) and the launcher cases
  (tools/lib/launcher_cases.py).
pin_root(p, known=None), pin_of(p), unpin_root(p), pinned(p) (a context manager), pin_problems(paths):
  a writable root's identity when the runner made it (the note at _PINS); every check given a pinned
  root, a path in one or a folder above one refuses when it is no longer that folder (Isolate.pm's
  pin_root and pin_problems).
no_processes() -> a context manager under which every process start the audit hook sees raises:
  static checks (a plant's) run under it, so a plant that reached a runner fails its test.
account_home() -> this account's home from the password database (on Windows the profile Windows
  keeps), not $HOME: for a read that must find the user's install (tools/check's pinned Claude
  Code binary) under a fake HOME.
work_base_problems(p) -> [why] for a folder a runner makes its own work folders in (helper-replay
  --fixtures-tmp; Isolate.pm's twin holds run.pl --repo-tmp): no link, no real home, in no real
  .claude or .config, holding no real home.
settings_state() -> (size, sha256) of each real home's .claude/settings.json, for a before and
  after compare around planted code.
hardlink_problems(files, allowed) and names_in(allowed, ids) are Isolate.pm's twins: a file's
  names counted in every folder of allowed.
sandbox_mark(folder) -> (deny, open): the run's sandbox mark, two files made in folder (one no
  sandboxed child may write); sandboxed(..., mark=it) denies reading the first in the profile.
  marked_pids(mark) -> the pids of this account's processes whose sandbox has it (macOS
  sandbox_check: the first file denied, the second allowed); reap_marked(mark) kills them until
  none is left: a sandboxed child that left its session (setsid, posix_spawn's setsid or
  setpgroup) and outlived a kill by process group still has its sandbox. `isolate.py --reap-loop
  DENY OPEN` is Isolate.pm's reaper (one `reap` line in, one `ok N` line out).
"""
import contextlib, os, re, stat, sys

WINDOWS = os.name == "nt"
STUB_TAG = "isolate.py stub: a planted claude call ends here"
STUB_RE = re.compile(rb"stub: a (?:planted )?claude call")
MARK_NAME = "claude-called"
KEEP_DEFAULT = ("CLAUDE_PLUGIN_ROOT",)
_STRIP = re.compile(r"^(?:CLAUDE_|ANTHROPIC_|CLAUDECODE$)")
_SEPS = re.compile(r"[\\/]") if WINDOWS else re.compile(r"/")
# the folders a child is told to write in (the helper's roots, its trace and record folders,
# git's repository places) and the argv flags that name one: each must lie in allowed
# (tests/helper/Isolate.pm @WRITE_ROOT_KEYS and @WRITE_ROOT_FLAGS: the same lists)
# the helper's own tables (plugin/helper/lib/settings.pm): its option keys of type dir, each
# read from a flag (--<key> with dashes or underscores, FLAG_ALIAS's --root), from
# CLAUDE_PLUGIN_OPTION_<KEY>, from the settings file's pluginConfigs options and from the
# manifest's userConfig default; the skills add --to, --out and --dir, git --git-dir and
# --work-tree (test_isolate.py holds these lists equal to settings.pm's and Isolate.pm's)
OPTION_ROOT_KEYS = ("handoff_root", "log_dir", "disposable_root")
# its options of type file (queue_cmd, a program it runs; otel_log_path, a file it reads): read
# paths, which the real-home rule holds (Isolate.pm @OPTION_READ_KEYS)
OPTION_READ_KEYS = ("queue_cmd", "otel_log_path")
WRITE_ROOT_KEYS = tuple("CLAUDE_PLUGIN_OPTION_" + k.upper() for k in OPTION_ROOT_KEYS) + (
    "CLAUDE_PLUGIN_DATA", "STORE_RECORD_DIR", "STORE_TEST_TRACE", "STORE_TEST_ANSWER_OUT", "STORE_RECORD_NOTE", "STORE_RECORD_FAULT",
    "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_COMMON_DIR")
WRITE_ROOT_FLAGS = ("--root",) + tuple(f for k in OPTION_ROOT_KEYS for f in dict.fromkeys(("--" + k.replace("_", "-"), "--" + k))) + (
    "--to", "--out", "--dir", "--git-dir", "--work-tree")
# the env names whose folders a child reads programs from, never writes as a root
READ_LIST_KEYS = ("PATH",)
HOME_KEYS = ("HOME", "USERPROFILE", "XDG_CONFIG_HOME", "CLAUDE_CONFIG_DIR")
# the repo checkout this file lies in (tools/lib/../..): read-only, so a value there may lie in a
# real home (a checkout under the user's home)
REPO_DEFAULT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


class IsolationError(RuntimeError):
    pass


def _collapse(p):
    """p with doubled separators and a trailing one gone (no `..` is resolved: those are refused)."""
    if WINDOWS:
        p = os.path.normpath(p)
    else:
        p = re.sub(r"/+", "/", p)
    return os.path.normcase(p.rstrip("\\/") or os.sep)


def _norm(p):
    return os.path.normcase(os.path.realpath(p)).rstrip("\\/") or os.sep


def _id(p):
    try:
        st = os.stat(p)
    except (OSError, ValueError):
        return None
    return (st.st_dev, st.st_ino)


def _windows_profile():
    """The account's own profile folder as Windows keeps it, never HOME or USERPROFILE (a test
    runner or the kit's isolated_env replaces both): GetUserProfileDirectoryW of this process's
    token (the account's ProfileList entry), else HKCU\\Volatile Environment's USERPROFILE (set
    at logon). None when neither answers. Not run on Windows yet."""
    try:
        import ctypes
        from ctypes import wintypes
        k32, adv, uenv = (ctypes.WinDLL(n, use_last_error=True) for n in ("kernel32", "advapi32", "userenv"))
        k32.GetCurrentProcess.restype = wintypes.HANDLE
        k32.CloseHandle.argtypes = [wintypes.HANDLE]
        adv.OpenProcessToken.argtypes = [wintypes.HANDLE, wintypes.DWORD, ctypes.POINTER(wintypes.HANDLE)]
        adv.OpenProcessToken.restype = wintypes.BOOL
        uenv.GetUserProfileDirectoryW.argtypes = [wintypes.HANDLE, wintypes.LPWSTR, ctypes.POINTER(wintypes.DWORD)]
        uenv.GetUserProfileDirectoryW.restype = wintypes.BOOL
        tok = wintypes.HANDLE()
        if adv.OpenProcessToken(k32.GetCurrentProcess(), 0x0008, ctypes.byref(tok)):    # TOKEN_QUERY
            try:
                n = wintypes.DWORD(32768)
                buf = ctypes.create_unicode_buffer(n.value)
                if uenv.GetUserProfileDirectoryW(tok, buf, ctypes.byref(n)) and buf.value:
                    return buf.value
            finally:
                k32.CloseHandle(tok)
    except (ImportError, AttributeError, OSError, ValueError):
        pass
    try:
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, "Volatile Environment") as key:
            v = winreg.QueryValueEx(key, "USERPROFILE")[0]
            return v if isinstance(v, str) and v else None
    except (ImportError, OSError):
        return None


def _account_home():
    """This account's own home: the password database's (POSIX), the profile Windows keeps
    (_windows_profile); never HOME or USERPROFILE."""
    if WINDOWS:
        return _windows_profile()
    try:
        import pwd
        return pwd.getpwuid(os.getuid()).pw_dir
    except (ImportError, KeyError, OSError):
        return None


def account_home():
    """This account's own home from the password database (not $HOME); on Windows the profile."""
    return _account_home() or os.environ.get("USERPROFILE") or os.path.expanduser("~")


# a real home a parent passes on (the Windows kit's isolated_env: the user's profile, which the
# step's HOME and USERPROFILE no longer name); it only adds a real home, never removes one
REAL_PROFILE_KEY = "ISOLATE_REAL_PROFILE"


def _real_homes():
    out = []
    for p in (_account_home(), os.environ.get(REAL_PROFILE_KEY), os.environ.get("HOME"), os.environ.get("USERPROFILE")):
        if p and os.path.isabs(p) and _norm(p) not in out and _norm(p) != os.sep:
            out.append(_norm(p))
    return tuple(out)


REAL_HOMES = _real_homes()
_REAL_IDS = {i: h for h in REAL_HOMES for i in [_id(h)] if i}
_CFG_IDS = {i: os.path.join(h, c) for h in REAL_HOMES for c in (".claude", ".config") for i in [_id(os.path.join(h, c))] if i}


def is_stub(p):
    try:
        with open(p, "rb") as f:
            return STUB_RE.search(f.read(4096)) is not None
    except OSError:
        return False


def _which(name, path, exts=None):
    if exts is None:
        exts = [""] + (os.environ.get("PATHEXT", ".COM;.EXE;.BAT;.CMD").lower().split(";") if WINDOWS else [])
    for d in (path or "").split(os.pathsep):
        for x in exts:
            p = os.path.join(d, name + x)
            if d and os.path.isfile(p) and os.access(p, os.X_OK):
                return p
    return None


def _real_claudes():
    cand = [os.environ.get("CLAUDE_CODE_EXECPATH"), _which("claude", os.environ.get("PATH", ""))]
    for h in REAL_HOMES:
        cand += [os.path.join(h, ".local", "bin", "claude"), os.path.join(h, ".local", "bin", "claude.exe")]
        vd = os.path.join(h, ".local", "share", "claude", "versions")
        try:
            cand += [os.path.join(vd, n) for n in sorted(os.listdir(vd))]
        except OSError:
            pass
    ids, paths = {}, []
    for c in cand:
        if not c or not os.path.isfile(c) or is_stub(c):
            continue
        i = _id(c)
        if i:
            ids[i] = c
        for p in (c, os.path.realpath(c)):
            if os.path.normcase(p) not in paths:
                paths.append(os.path.normcase(p))
    return ids, tuple(paths)


_CLAUDE_IDS, CLAUDE_PATHS = _real_claudes()


def _under(p, folder):
    """p is folder or lies in it: whole components, after realpath."""
    a, b = _norm(p), _norm(folder)
    return a == b or a.startswith(b.rstrip(os.sep) + os.sep)


def _inside(form, bases):
    for b in bases:
        if form == b or form.startswith(b.rstrip("\\/") + os.sep):
            return True
    return False


def real_path(p, cwd=None):
    """p as the file system reads it (Isolate.pm's real_path): every part that is a link
    followed, a dangling one too (up to 64 links), `.` and `..` as the OS takes them (`..` from
    the folder a link led to), the parts that do not exist kept as written; a relative p against
    cwd (default the current folder). None for a link loop or an unreadable link. On Windows
    os.path.realpath (junctions and links as the OS resolves them)."""
    if not isinstance(p, str) or not p:
        return None
    if not os.path.isabs(p):
        p = os.path.join(cwd or os.getcwd(), p)
    if WINDOWS:
        return os.path.normcase(os.path.realpath(p)).rstrip("\\/") or os.sep
    todo = p.split("/")
    done = []
    links = 0
    while todo:
        x = todo.pop(0)
        if x in ("", "."):
            continue
        if x == "..":
            if done:
                done.pop()
            continue
        cur = "/" + "/".join(done + [x])
        if os.path.islink(cur):
            links += 1
            if links > 64:
                return None
            try:
                t = os.readlink(cur)
            except OSError:
                return None
            if not t:
                return None
            if t.startswith("/"):
                done = []
            todo = t.split("/") + todo
            continue
        done.append(x)
    return "/" + "/".join(done)


def _lexnorm(p):
    """p with its `.` and `x/..` parts taken out by text (no file system), absolute."""
    if WINDOWS:
        return os.path.normcase(os.path.normpath(p))
    out = []
    for x in p.split("/"):
        if x in ("", "."):
            continue
        if x == "..":
            if out:
                out.pop()
            continue
        out.append(x)
    return "/" + "/".join(out)


def _base_forms(allowed):
    """The forms a folder of allowed is compared in: as written and its real path (a pinned
    root's: the one it had when the runner made it, never what a link put in its place reads)."""
    out = []
    for b in list(allowed or ()):
        if b:
            pin = _PINS.get(_lexnorm(os.path.abspath(b)))
            reals = (pin[2],) if pin else (_norm(b), real_path(os.path.abspath(b)))
            for f in (_collapse(os.path.abspath(b)),) + reals:
                if f and f not in out:
                    out.append(f)
    return out


# ---------------------------------------------------------------- pinned roots
# A writable root is a folder a child may write in (a scenario round's $TMP, a launcher case's
# work folder). A child that may write in it may also remove it and put a link in its place, and
# every later check that reads the root's path then follows that link: its real path becomes the
# link's target. So the runner pins each root it makes (pin_root: its lstat identity, a real
# folder and its (dev, ino), and its real path then), and every check given a pinned root, a path
# in one or a folder that holds one (path_problems, tree_problems, call_problems and so
# start_problems, opened_problems, sandboxed; through them every guarded write, open and start)
# refuses when that root is no longer the folder it pinned (pin_problems): gone, a link (on
# Windows any reparse point: a junction too), no folder, or another folder. Its real path in those
# checks is the pinned one (_base_forms). Where the OS sandbox runs, its profile also denies a
# write to each writable folder's own entry (sandboxed), so a child cannot remove, rename or
# replace the root at all; where none runs (a helper run under bwrap, Windows) the pin is the
# guard. tests/helper/Isolate.pm pin_root and pin_problems are the twin.
_PINS = {}


def pin_identity(p):
    """(dev, ino, real path) of p, a real folder (not a link, not a reparse point); IsolationError
    for anything else."""
    if not isinstance(p, str) or not os.path.isabs(p):
        raise IsolationError("pin_root: {!r} is not an absolute path".format(p))
    t = _lexnorm(p)
    try:
        st = os.lstat(t)
    except OSError as e:
        raise IsolationError("pin_root: {} is no real folder ({})".format(p, e.strerror or e))
    if _is_link(t, st) or not stat.S_ISDIR(st.st_mode):
        raise IsolationError("pin_root: {} is no real folder ({})".format(p, "a link" if _is_link(t, st) else "not a folder"))
    real = real_path(t)
    if real is None:
        raise IsolationError("pin_root: {} does not resolve".format(p))
    return (st.st_dev, st.st_ino, real)


def pin_root(p, known=None):
    """Pin p, a writable root the runner just made (the note above): its identity now, or known
    (a pin_identity another process took when it made p: a stand-in's base). Returns p's key."""
    t = _lexnorm(p)
    _PINS[t] = tuple(known) if known is not None else pin_identity(p)
    return t


def pin_of(p):
    """The (dev, ino, real path) p was pinned with; IsolationError when it is not pinned."""
    pin = _PINS.get(_lexnorm(p)) if isinstance(p, str) and os.path.isabs(p) else None
    if pin is None:
        raise IsolationError("{!r} is not a pinned root".format(p))
    return pin


def unpin_root(p):
    if isinstance(p, str) and os.path.isabs(p):
        _PINS.pop(_lexnorm(p), None)


@contextlib.contextmanager
def pinned(p):
    """p pinned while the block runs (a round, a step), then unpinned."""
    t = pin_root(p)
    try:
        yield t
    finally:
        _PINS.pop(t, None)


def _related(a, b):
    if a in (os.sep, "") or b in (os.sep, "") or (WINDOWS and (len(a) <= 3 or len(b) <= 3)):
        return False
    return a == b or a.startswith(b.rstrip("\\/") + os.sep) or b.startswith(a.rstrip("\\/") + os.sep)


def pin_problems(paths):
    """[why] for each pinned root that is one of paths, lies in one or holds one (by text, or by
    the real path it was pinned with) and is no longer the folder it pinned."""
    if not _PINS:
        return []
    forms = set()
    for p in paths or ():
        if isinstance(p, str) and p and os.path.isabs(p):
            forms.add(_lexnorm(p))
            r = real_path(p)
            if r:
                forms.add(r)
    out = []
    for t, (dev, ino, real) in sorted(_PINS.items()):
        if not any(_related(f, t) or _related(f, real) for f in forms):
            continue
        try:
            st = os.lstat(t)
        except OSError as e:
            now = "gone ({})".format(e.strerror or e)
        else:
            now = ("a link (to {})".format(real_path(t) or "nowhere") if _is_link(t, st)
                   else "no folder" if not stat.S_ISDIR(st.st_mode)
                   else "another folder" if (st.st_dev, st.st_ino) != (dev, ino) else None)
        if now:
            out.append("the work folder {} this run made is now {}: a writable root swapped or replaced since it was made".format(t, now))
    return out


def path_problems(p, allowed, what="a path", nofollow=False):
    """[why] for a path a runner itself is about to write, make, link or touch (Isolate.pm's
    path_problems): absolute, inside allowed by its text (`..` taken by text) and by its real
    path (every link on the way followed, the last part too unless nofollow: a link about to be
    made there), no real home, in no real .claude or .config. A write through a link that leaves
    allowed is so refused."""
    if not isinstance(p, str) or not p:
        return ["{} has no path".format(what)]
    if not os.path.isabs(p):
        return ["{} {} is not an absolute path".format(what, p)]
    bases = _base_forms(allowed)
    lex = _lexnorm(p)
    if nofollow:
        d, b = os.path.split(lex)
        rd = real_path(d or os.sep)
        real = (rd.rstrip("\\/") + os.sep + b) if (rd is not None and b) else (lex if not b else None)
    else:
        real = real_path(p)
    out = []
    if not _inside(lex, bases):
        out.append("{} {} lies outside the folders this test made".format(what, p))
    if real is None:
        out.append("{} {} has a link that does not resolve (a loop or an unreadable link)".format(what, p))
    elif not _inside(real, bases):
        out.append("{} {} resolves outside the folders this test made (to {})".format(what, p, real))
    chk = real or lex
    # a regular file with more than one name: written through only when every name lies in
    # allowed (a hard link to a real file outside passes every link check)
    try:
        st = os.lstat(real) if real else None
    except OSError:
        st = None
    if st is not None and stat.S_ISREG(st.st_mode) and st.st_nlink > 1:
        out += ["{} {}: {}".format(what, p, w) for w in hardlink_problems([(real, (st.st_dev, st.st_ino), st.st_nlink)], allowed)]
    i = _id(chk)
    if i and i in _REAL_IDS:
        out.append("{} {} is the real home {}".format(what, p, _REAL_IDS[i]))
    cfg = _in_real_config(chk)
    if cfg:
        out.append("{} {} lies in the real {}".format(what, p, cfg))
    # a pinned root on the way or in allowed that is no longer the folder the runner made
    out += ["{} {}: {}".format(what, p, w) for w in pin_problems([p] + list(allowed or ()))]
    return out


def link_problems(link, target, allowed):
    """[why] for a link about to be made at link pointing to target (Isolate.pm's
    link_problems): its own place (not followed) and its target (a relative one read from the
    real path of the link's folder) both pass path_problems."""
    out = path_problems(link, allowed, "a link", nofollow=True)
    if not isinstance(target, str) or not target:
        return out + ["a link {} has no target".format(link)]
    dest = target
    if not os.path.isabs(dest):
        d = os.path.dirname(_lexnorm(link)) if isinstance(link, str) and os.path.isabs(link) else os.getcwd()
        dest = os.path.join(real_path(d) or d, target)
    return out + path_problems(dest, allowed, "the target {} of the link {}".format(target, link))


# Windows: a file attribute that marks a reparse point (a symlink, a directory junction, a mount
# point). os.lstat gives a junction (IO_REPARSE_TAG_MOUNT_POINT) S_IFDIR and os.path.islink is
# False for it, so only this attribute (or os.path.isjunction, 3.12+) tells it from a folder.
FILE_ATTRIBUTE_REPARSE_POINT = 0x400


def _is_link(p, st):
    """The entry p (os.lstat result st) is a link: a symlink, or on Windows any reparse point (a
    directory junction too), which the tree walks never descend into."""
    if stat.S_ISLNK(st.st_mode):
        return True
    if not WINDOWS:
        return False
    if getattr(st, "st_file_attributes", 0) & FILE_ATTRIBUTE_REPARSE_POINT:
        return True
    isj = getattr(os.path, "isjunction", None)
    return bool(os.path.islink(p) or (isj and isj(p)))


def tree_problems(d, allowed, max_entries=20000):
    """[why]: a link under d (links are not followed into) that resolves outside allowed, so
    nothing a child writes under a home it was given lands outside them (Isolate.pm's
    tree_problems), and a regular file there with a name outside allowed (hardlink_problems: a
    hard link to a file in a real home would be written through); a tree of more than
    max_entries is refused rather than half read, and so is a folder in it that cannot be listed
    or an entry that cannot be read (fail closed: a folder of this account's of mode 0300 or 0000
    is opened u+rx for the walk and its mode put back afterwards, since a child could do the same
    and write through a link in it; one the account neither owns nor can go through is passed);
    one gone since its parent was listed (a child still running removed it) is skipped: nothing
    is left there to write through."""
    opened = []
    try:
        return _tree_walk(d, allowed, max_entries, opened)
    finally:
        for p, m in reversed(opened):
            try:
                os.chmod(p, m)
            except OSError:
                pass


def _tree_walk(d, allowed, max_entries, opened):
    bases = _base_forms(allowed)
    # the folder itself: a pinned root swapped since it was made, or a link (listing it would
    # walk the link's target and call what it finds there this tree)
    out = pin_problems([d] + list(allowed or ()))
    try:
        dst = os.lstat(d)
    except OSError:
        dst = None
    if dst is not None and _is_link(d, dst):
        return out + ["{} is a link (to {}), not a folder: its tree is not walked".format(d, real_path(d) or "nowhere")]
    multi = []
    todo = [d]
    n = 0
    while todo:
        cur = todo.pop(0)
        try:
            names = os.listdir(cur)
        except FileNotFoundError:
            if os.path.lexists(cur):
                out.append("{} cannot be listed (a link in it would go unseen)".format(cur))
            continue
        except OSError as e:
            names = None
            if not WINDOWS and not os.path.islink(cur) and os.path.isdir(cur):
                st0 = os.stat(cur)
                m = stat.S_IMODE(st0.st_mode)
                if st0.st_uid == os.geteuid() and m & 0o500 != 0o500:
                    try:
                        os.chmod(cur, m | 0o500)
                        opened.append((cur, m))
                        names = os.listdir(cur)
                    except OSError:
                        names = None
            if names is None:
                # one this account neither owns nor can go through (no search bit) holds nothing a
                # child of the account reaches (Isolate.pm's tree_problems); Windows has no such bit
                if not WINDOWS and os.path.isdir(cur) and not os.access(cur, os.X_OK) and os.stat(cur).st_uid != os.geteuid():
                    continue
                out.append("{} cannot be listed ({}): a link in it would go unseen".format(cur, e.strerror or e))
                continue
        for x in names:
            p = os.path.join(cur, x)
            n += 1
            if n > max_entries:
                return ["{} holds more than {} entries to check".format(d, max_entries)]
            try:
                st = os.lstat(p)
            except FileNotFoundError:
                continue
            except OSError as e:
                out.append("{} cannot be read ({}): a link there would go unseen".format(p, e.strerror or e))
                continue
            if _is_link(p, st):    # a Windows junction too: its real path is checked, never walked
                r = real_path(p)
                if r is None:
                    out.append("{} is a link that does not resolve".format(p))
                elif not _inside(r, bases):
                    out.append("{} is a link that resolves outside the folders this test made (to {})".format(p, r))
            elif stat.S_ISDIR(st.st_mode):
                todo.append(p)
            elif stat.S_ISREG(st.st_mode) and st.st_nlink > 1:
                multi.append((p, (st.st_dev, st.st_ino), st.st_nlink))
    return out + hardlink_problems(multi, allowed)


def names_in(allowed, want, max_entries=500000):
    """{(dev, ino): the number of names it has in allowed} for each file id of want: every
    folder of allowed walked once (by identity; links and Windows junctions not followed), None when they hold more
    than max_entries (Isolate.pm's names_in). A folder it cannot list is skipped: its names go
    uncounted, so a file with a name there counts fewer names in allowed than it has, and
    hardlink_problems refuses it (that skip fails closed)."""
    count, seen, out = 0, set(), {}
    todo = []
    for b in list(allowed or ()):
        r = real_path(os.path.abspath(b)) if b else None
        if r and os.path.isdir(r):
            todo.append(r)
    while todo:
        cur = todo.pop(0)
        try:
            ds = os.stat(cur)
        except OSError:
            continue
        if (ds.st_dev, ds.st_ino) in seen:
            continue
        seen.add((ds.st_dev, ds.st_ino))
        try:
            names = os.listdir(cur)
        except OSError:
            continue
        for x in names:
            count += 1
            if count > max_entries:
                return None
            p = os.path.join(cur, x)
            try:
                st = os.lstat(p)
            except OSError:
                continue
            if _is_link(p, st):    # a link, or a Windows junction: its names are not counted through it
                continue
            if stat.S_ISDIR(st.st_mode):
                todo.append(p)
            elif stat.S_ISREG(st.st_mode) and st.st_nlink > 1 and (st.st_dev, st.st_ino) in want:
                out[(st.st_dev, st.st_ino)] = out.get((st.st_dev, st.st_ino), 0) + 1
    return out


def hardlink_problems(files, allowed):
    """[why] for regular files with more than one name, each (path, (dev, ino), st_nlink) (Isolate.pm's
    hardlink_problems): such a file is written through only when every one of its names lies in
    allowed (names_in counts them), so a hard link at a path in allowed to a file outside (a real
    home's .claude/settings.json) is refused before a write or an append changes that file; a
    file this run made and linked inside its own folders (the helper's link() lock fallback, a
    local git clone) passes. A file that falls short is looked at again, twice, before it is refused."""
    files = list(files)
    if not files:
        return []
    for again in (True, True, False):
        counts = names_in(allowed, {f[1] for f in files})
        if counts is None:
            return ["{} is a hard link ({} names) and the folders this test made are too big to count its names".format(p, links)
                    for p, _, links in files]
        files = [f for f in files if counts.get(f[1], 0) < f[2]]
        if not files or not again:
            break
        files = _multi_now(files)
    return ["{} is a hard link with a name outside the folders this test made ({} names, {} in them)".format(
        p, links, counts.get(fid, 0)) for p, fid, links in files]


def _multi_now(files):
    """files as they are now, without those that are gone or have one name left: a helper call beside
    this one can take its own second name away between the stat and the count (lock.rs write_excl)."""
    out = []
    for f in files:
        p = f[0]
        try:
            st = os.lstat(p)
        except FileNotFoundError:
            continue
        except OSError:
            out.append(f)
            continue
        if stat.S_ISREG(st.st_mode) and st.st_nlink > 1:
            out.append((p, (st.st_dev, st.st_ino), st.st_nlink))
    return out


NOFOLLOW = getattr(os, "O_NOFOLLOW", 0)


def opened_problems(fd, p, allowed, what="a write to"):
    """[why] for fd, a file just opened at p to write (open_guarded's after-open check): it must
    be the file at p's real path (fstat against lstat), that path must lie in allowed, and it may
    have no name outside allowed (hardlink_problems)."""
    pins = pin_problems([p] + list(allowed or ()))
    if pins:
        return ["{} {}: {}".format(what, p, w) for w in pins]
    real = real_path(p)
    try:
        st = os.fstat(fd)
        ls = os.lstat(real) if real else None
    except OSError:
        ls = None
    if real is None or ls is None or (st.st_dev, st.st_ino) != (ls.st_dev, ls.st_ino) \
            or not _inside(real, _base_forms(allowed)):
        return ["{} {}: the file it opened is not the one at its real path in the folders this test made".format(what, p)]
    if stat.S_ISREG(st.st_mode) and st.st_nlink > 1:
        return ["{} {}: {}".format(what, p, w)
                for w in hardlink_problems([(real, (st.st_dev, st.st_ino), st.st_nlink)], allowed)]
    if not stat.S_ISREG(st.st_mode):
        return ["{} {}: not a regular file".format(what, p)]
    return []


def open_guarded(p, allowed, what="a write to", new=False, append=False, rw=False, truncate=True, mode=0o600):
    """A raw fd to write p, a file in allowed (the module's note; tests/helper/run.pl's
    open_guarded): path_problems before and after its folders are made; a link at p that
    resolves inside allowed is written at its real path; the open never follows a link at the
    last part (O_NOFOLLOW) and, new, takes a fresh name only (O_EXCL: anything standing there, a
    dangling link too, refuses it); opened_problems after the open; then truncated unless new,
    append or not truncate. rw: opened for reading too (a call's io file read back through the
    same fd). Raises IsolationError, and OSError from the open itself."""
    why = path_problems(p, allowed, what, nofollow=new)
    if why:
        raise IsolationError("; ".join(why))
    os.makedirs(os.path.dirname(p), exist_ok=True)
    why = path_problems(p, allowed, what, nofollow=new)
    if why:
        raise IsolationError("; ".join(why))
    at = p if new or not os.path.islink(p) else (real_path(p) or p)
    flags = ((os.O_RDWR if rw else os.O_WRONLY) | os.O_CREAT | NOFOLLOW | getattr(os, "O_BINARY", 0)
             | (os.O_EXCL if new else 0) | (os.O_APPEND if append else 0))
    fd = os.open(at, flags, mode)
    try:
        why = opened_problems(fd, at, allowed, what)
        if why:
            raise IsolationError("; ".join(why))
        if truncate and not (new or append):
            os.ftruncate(fd, 0)
    except BaseException:
        os.close(fd)
        raise
    return fd


_BLANK_PATH = re.compile(r"\s+(?=[/~\\]|[A-Za-z]:[\\/])")


def _segments(v):
    """v and each piece of it after a separator (`=`, `,`, a quote, a blank; `;` on Windows):
    `--log-dir=<home>/x`, `a=b,<home>/k` and `"<home>"/x` each give the home path (Isolate.pm's
    _segments). So that a home whose path holds a blank (a Windows profile such as
    C:\\Users\\John Smith) is not cut: v with its quotes taken out, its pieces between the
    separators but a blank (of v and of v without quotes), and the rest of each such piece after
    a blank that a path starts (`/`, `~`, `\\`, a drive letter)."""
    if not isinstance(v, str) or not v:
        return []
    every = re.compile(r"[=,\"'\s;]" if WINDOWS else r"[=,\"'\s]")
    nb = re.compile(r"[=,\"';]" if WINDOWS else r"[=,\"']")
    q = re.sub(r"[\"']", "", v)
    whole = nb.split(v) + nb.split(q)
    tails = [p[m.end():] for p in whole for m in _BLANK_PATH.finditer(p)]
    return [x for x in dict.fromkeys([v, q] + every.split(v) + whole + tails) if x]


def _abs_parts(v, sep=None):
    """The absolute paths in v: v and each of its _segments, each with its PATH-list parts (split
    on sep, default os.pathsep; Isolate.pm's abs_parts)."""
    out = []
    for g in _segments(v):
        out += [g] + g.split(sep or os.pathsep)
    return [p for p in dict.fromkeys(out) if p and os.path.isabs(p)]


_MSYS_DRIVE = re.compile(r"^/([A-Za-z])(?=/|$)")
_MSYS_TMP = re.compile(r"^/tmp(?=/|$)")
_DRIVE = re.compile(r"^[A-Za-z]:[\\/]")


def msys_path(p, e=None):
    """p, a path with `/` separators, in its Windows spelling when it is one of Git Bash's (MSYS)
    forms, else None: `/x` and `/x/...` name the drive X: (/c/winkit -> C:/winkit); `/tmp` and
    `/tmp/...` the folder Git for Windows mounts on /tmp for a child started with env e (its
    usertemp mount: e's TMP, else TEMP, GetTempPathW's order), None when e has neither in a drive
    form. Isolate.pm's msys_canon reads both forms the other way (twins: test_isolate.py). A
    native Windows program given such a form reads it as \\x\\... on the current drive, which is
    no real home either. Any other absolute POSIX path (Git Bash's root-mount forms: /usr/bin/x,
    /etc/x) gives None, so child_path keeps it rooted on the current drive, as a native child
    reads it; Isolate.pm (MSYS Perl) reads it through its mount table into the Git install
    folder (C:\\Program Files\\Git\\usr\\bin\\x). The twins differ there by design: a native
    Python has no mount table to read. Neither reading is a real home unless Git is installed in
    the user's profile (a per-user install); test_isolate.py's
    MsysForms.test_twins_differ_on_root_mount_forms pins both."""
    if not isinstance(p, str):
        return None
    m = _MSYS_DRIVE.match(p)
    if m:
        return m.group(1).upper() + ":" + (p[2:] or "/")
    if _MSYS_TMP.match(p):
        get = {k.upper(): v for k, v in (e or {}).items() if isinstance(k, str)}
        t = next((t for t in (get.get("TMP"), get.get("TEMP")) if isinstance(t, str) and _DRIVE.match(t)), None)
        return t.replace("\\", "/").rstrip("/") + p[4:] if t else None
    return None


def child_path(v, e=None, cwd=None):
    """v as the helper reads a path it is given (util::clean_path; Isolate.pm's child_path): `~`
    and `~/...` from the child's HOME, a relative one against the child's cwd (default this
    process's), `.` and `..` taken by text; on Windows Git Bash's /x/... and /tmp forms in their
    Windows spelling (msys_path). None when it has none (a `~` with no HOME, a /tmp form with no
    TMP or TEMP in e to read its mount from)."""
    if not isinstance(v, str) or not v:
        return None

    def msys(t):    # an MSYS form is written with `/` (a rooted \c\x is a native path)
        return msys_path(t, e) if WINDOWS and t.startswith("/") and not t.startswith("//") else None
    p = v.replace("\\", "/") if WINDOWS else v
    if p == "~" or p.startswith("~/"):
        h = (e or {}).get("HOME") or (e or {}).get("USERPROFILE" if WINDOWS else "HOME")
        h = (msys(h) or h) if isinstance(h, str) else h
        if not h or not os.path.isabs(h):
            return None
        p = h.replace("\\", "/") + p[1:] if WINDOWS else h + p[1:]
    elif WINDOWS:
        m = msys(v)
        if m:
            p = m
        elif v.startswith("/") and _MSYS_TMP.match(v):
            return None
    if not os.path.isabs(p):
        p = os.path.join(cwd or os.getcwd(), p)
    return _lexnorm(p)


def word_forms(v, e=None, cwd=None, rel=False):
    """The absolute paths v names (Isolate.pm's word_forms): _abs_parts', and with rel (an argv
    word, an env value) each relative piece (a segment, or a PATH-list part of one) that holds a
    separator, is `..` or starts with `~`, read as the helper reads a path (child_path): from a
    cwd outside the folders a call was given, `../../x/./.claude/y` names a real .claude."""
    out = _abs_parts(v)
    if WINDOWS:
        # Git Bash's /x/... and /tmp forms (written with `/`) in their Windows spelling too
        # (msys_path): read as a rooted \x\... alone, /c/Users/<name>/.claude would name no real
        # home; an MSYS list (`:` between /... parts) is split too
        for g in _segments(v):
            for s in dict.fromkeys([g] + g.split(os.pathsep) + (re.split(r":(?=/)", g) if g.startswith("/") else [])):
                m = msys_path(s, e) if s.startswith("/") and not s.startswith("//") else None
                if m and _lexnorm(m) not in out:
                    out.append(_lexnorm(m))
    if rel:
        for g in _segments(v):
            for s in dict.fromkeys([g] + g.split(os.pathsep)):
                if not s or os.path.isabs(s) or not (_SEPS.search(s) or s == ".." or s.startswith("~")):
                    continue
                p = child_path(s, e, cwd)
                if p and p not in out:
                    out.append(p)
    return out


def _json_file(p):
    """A plain JSON file's data: None when it is absent; ValueError when it does not parse."""
    import json
    try:
        with open(p, "rb") as f:
            raw = f.read()
    except OSError:
        return None
    return json.loads(raw.decode("utf-8"))


def _settings_file(p):
    """The child's settings file as the helper reads it (Isolate.pm _settings_file; settings.pm
    options_source: jsonc::decode): None when it is absent or unreadable; ValueError when it does
    not parse that way either. jsonc takes bytes that are not UTF-8 as Latin-1 and a lone surrogate
    escape as U+FFFD; json.loads takes a lone surrogate as itself, so one left after the load is
    made U+FFFD (a pair has become one character by then)."""
    import json
    try:
        with open(p, "rb") as f:
            raw = f.read()
    except OSError:
        return None
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError:
        text = raw.decode("latin-1")

    def fix(x):
        if isinstance(x, str):
            return re.sub("[\ud800-\udfff]", "\ufffd", x)
        if isinstance(x, dict):
            return {fix(k): fix(v) for k, v in x.items()}
        if isinstance(x, list):
            return [fix(v) for v in x]
        return x
    return fix(json.loads(text))


def write_roots(e, argv=None, cwd=None, sub_at=1):
    """[(what, value)]: every folder or file the child is told to write in, from every place the
    helper reads one (Isolate.pm's write_roots): WRITE_ROOT_KEYS in e; an argv WRITE_ROOT_FLAGS
    value (`--f v` or `--f=v`, also spelled `-f` or `+f`, as the helper's Getopt::Long reads
    them); each pluginConfigs entry's OPTION_ROOT_KEYS option in the child's settings file (CLAUDE_CONFIG_DIR, else HOME/.claude, then settings.json); the userConfig
    default of those keys in the manifest of each plugin the child names (a launcher
    <root>/scripts/<name>-store word, CLAUDE_PLUGIN_ROOT, STORE_PLUGIN_ROOT). A manifest that does
    not parse gives a (what, None) entry: refused; a settings file that does not parse gives none
    (the helper takes nothing from it). A file option (OPTION_READ_KEYS) from the settings file or
    the manifest comes as (what, value, "read"): a path read or run, held by the real-home rule
    alone; so does a prune dry run's --root (the subcommand word right after the program, or after
    a main.pl word, with no --apply in any spelling): it writes nothing there (Isolate.pm's
    write_roots; HT-PR-04's --root at the macOS join point, /System/Volumes/Data). sub_at is the
    subcommand word's index: 1 for an argv that starts with the program (Isolate.pm's form), 0 for
    the words after it (helper-replay's)."""
    e = e or {}
    get = {k.upper(): v for k, v in e.items()} if WINDOWS else e
    out = [("the write root " + k, get[k]) for k in WRITE_ROOT_KEYS if isinstance(get.get(k), str) and get[k]]
    words = list(_words(argv)) if argv is not None else []

    def opt_word(w):
        # every spelling the helper's Getopt::Long takes (skills::cli::opts: no bundling, the
        # default prefixes --, - and +), as Isolate.pm's _opt_word reads it
        return re.match(r"(--|-|\+)([A-Za-z0-9][A-Za-z0-9_-]*)(?:=(.*))?\Z", w, re.S) if isinstance(w, str) else None
    sub = words[sub_at] if len(words) > sub_at else None
    if sub_at and sub is not None and re.search(r"(?:\A|/)main\.pl\Z", sub):
        sub = words[sub_at + 1] if len(words) > sub_at + 1 else None
    dry_prune = sub == "prune" and not any(m and m.group(2) == "apply" for m in map(opt_word, words))
    for i, w in enumerate(words):
        m = opt_word(w)
        if not m or "--" + m.group(2) not in WRITE_ROOT_FLAGS:
            continue
        read = ("read",) if dry_prune and m.group(2) == "root" else ()
        if m.group(3) is None:
            if i + 1 < len(words) and words[i + 1]:
                out.append(("the argv " + w, words[i + 1]) + read)
            continue
        if m.group(3):
            out.append(("the argv " + m.group(1) + m.group(2), m.group(3)) + read)
    cd = child_path(get["CLAUDE_CONFIG_DIR"], get, cwd) if get.get("CLAUDE_CONFIG_DIR") else (
        child_path(get["HOME"] + "/.claude", get, cwd) if get.get("HOME") else None)
    if cd:
        f = os.path.join(cd, "settings.json")
        # a settings file that does not parse holds no roots for the helper either: it reads the
        # file with jsonc::decode and takes no option from it when that fails; read here as jsonc
        # reads it (_settings_file), so a file the helper reads is never passed unchecked
        try:
            s = _settings_file(f)
        except ValueError:
            s = None
        if isinstance(s, dict) and isinstance(s.get("pluginConfigs"), dict):
            for name in sorted(s["pluginConfigs"]):
                o = s["pluginConfigs"][name].get("options") if isinstance(s["pluginConfigs"][name], dict) else None
                if not isinstance(o, dict):
                    continue
                for k in OPTION_ROOT_KEYS + OPTION_READ_KEYS:
                    v = o.get(k)
                    if v is not None and not isinstance(v, (dict, list)) and str(v) != "":
                        out.append(("the settings file's {} option {}".format(name, k), str(v)) + (("read",) if k in OPTION_READ_KEYS else ()))
    roots = [m.group(1) for m in (re.match(r"(.+)/scripts/[^/]+-store(?:\.exe)?\Z", w, re.S) for w in words) if m]
    roots += [get[k] for k in ("CLAUDE_PLUGIN_ROOT", "STORE_PLUGIN_ROOT") if isinstance(get.get(k), str) and get[k]]
    for m in dict.fromkeys(child_path(r + "/.claude-plugin/plugin.json", get, cwd) for r in roots):
        if not m:
            continue
        try:
            d = _json_file(m)
        except ValueError:
            out.append(("the manifest {} (it does not parse, so its defaults cannot be read)".format(m), None))
            continue
        uc = d.get("userConfig") if isinstance(d, dict) and isinstance(d.get("userConfig"), dict) else {}
        for k in OPTION_ROOT_KEYS + OPTION_READ_KEYS:
            v = uc[k].get("default") if isinstance(uc.get(k), dict) else None
            if v is not None and not isinstance(v, (dict, list)) and str(v) != "":
                out.append(("the manifest {} default of {}".format(m, k), str(v)) + (("read",) if k in OPTION_READ_KEYS else ()))
    return out


def in_real_home(p):
    """The real home p is or lies in, else None: each folder up from p (as written, with its
    `..` parts taken by text, and its real path) by identity, or by its text (any letter case on
    Windows) (Isolate.pm's in_real_home)."""
    if not isinstance(p, str) or not os.path.isabs(p):
        return None
    seen = set()
    for f in (_collapse(p), _lexnorm(p), real_path(p)):
        d = f
        while d and d not in seen:
            seen.add(d)
            i = _id(d)
            if i and i in _REAL_IDS:
                return _REAL_IDS[i]
            if os.path.normcase(d) in REAL_HOMES:
                return d
            up = os.path.dirname(d)
            if up == d:
                break
            d = up
    low = os.path.normcase(_collapse(p))
    for h in REAL_HOMES:
        if low == h or low.startswith(h.rstrip("\\/") + os.sep):
            return h
    return None


def work_base_problems(p):
    """[why] for a folder a runner is given to make its own work folders in (tools/helper-replay
    --fixtures-tmp, the Windows kit's w/rt; tests/helper/Isolate.pm work_base_problems is the twin,
    for run.pl --repo-tmp). The runner writes there and a child may name what it makes there as
    it names the read-only checkout (readonly), so the folder must not open the real-home rule: p
    (absolute) has no `.` or `..` part (the runner makes the folder at the path as written, and
    the OS takes a `..` after a link from the link's target: X/lnk/../rt is no X/rt), is no link
    and no file, and in each form (as written with `..` taken by text, the real path of that, and
    the real path of p as written, `..` as the OS takes it) is no real home, lies in no real
    home's .claude or .config (by identity of each folder up, or by text for one not made yet:
    in_real_config) and holds no real home (`/`, /Users: by identity of each folder up from the
    home, or by text). A folder not made yet is read by its text and the real path of the
    folders that exist on the way."""
    if not isinstance(p, str) or not p:
        return ["it names no folder"]
    if not os.path.isabs(p):
        return ["{} is not an absolute path".format(p)]
    lex = _lexnorm(p)
    why = []
    if any(part in (".", "..") for part in _SEPS.split(p)):
        why.append("{} has a . or .. part".format(p))
    try:
        st = os.lstat(lex)
    except OSError:
        st = None
    if st is not None and _is_link(lex, st):
        why.append("{} is a link (to {}), not a folder".format(p, real_path(lex) or "nowhere"))
    elif st is not None and not stat.S_ISDIR(st.st_mode):
        why.append("{} is not a folder".format(p))
    real = real_path(p)
    if real is None:
        why.append("{} has a link that does not resolve (a loop or an unreadable link)".format(p))
    forms = []
    for f in (lex, real_path(lex), real):
        if f and f not in forms:
            forms.append(f)
    for f in forms:
        fid = _id(f)
        home = bool(fid and fid in _REAL_IDS) or _collapse(f) in REAL_HOMES
        if home:
            why.append("{} is a real home".format(p))
        c = in_real_config(f)
        if c:
            why.append("{} lies in the real {}".format(p, c))
        if home:
            continue
        cf = _collapse(f)
        for h in REAL_HOMES:
            holds = False
            for hf in dict.fromkeys((h, real_path(h) or h)):
                if _inside(_collapse(hf), [cf]):
                    holds = True
                d = hf
                while not holds and fid:
                    if _id(d) == fid:
                        holds = True
                    up = os.path.dirname(d)
                    if up == d:
                        break
                    d = up
            if holds:
                why.append("{} holds the real home {}".format(p, h))
    return list(dict.fromkeys(why))


def _in_ro(part, bases, ro):
    lex, r = _lexnorm(part), real_path(part)
    return (_inside(lex, bases) or _inside(lex, ro)) and r is not None and (_inside(r, bases) or _inside(r, ro))


def _unmakable(p):
    """True when nothing is at p (no file, no link) and the nearest folder up from it (by text)
    that exists is one this account cannot write in (Isolate.pm's _unmakable)."""
    if not isinstance(p, str) or not os.path.isabs(p):
        return False
    d = os.path.normpath(p)
    if os.path.lexists(d):
        return False
    while True:
        up = os.path.dirname(d)
        if up == d:
            return False
        d = up
        if os.path.lexists(d):
            return os.path.isdir(d) and not os.access(d, os.W_OK)


def git_problems(d, allowed):
    """[why] for git run in d (Isolate.pm's git_problems): the repository git finds from d,
    searched up through allowed, is a folder or a gitfile (`gitdir: X`) whose real path lies in
    allowed, and its commondir, its core.worktree and an include.path of its config lie in allowed
    too. A d with no .git up to allowed's top, or outside allowed, gives none."""
    bases = _base_forms(allowed)
    cur = real_path(d) if isinstance(d, str) else None
    if not cur or not _inside(cur, bases):
        return []
    while _inside(cur, bases):
        g = os.path.join(cur, ".git")
        if os.path.lexists(g):
            gd = g
            if os.path.isfile(g):
                try:
                    with open(g, "rb") as f:
                        line = f.readline().decode("utf-8", "replace")
                except OSError:
                    line = ""
                m = re.match(r"gitdir:[ \t]*(.*?)[ \t\r\n]*\Z", line, re.S)
                if not m or not m.group(1):
                    return ["git: {} is a gitfile with no gitdir line".format(g)]
                gd = m.group(1) if os.path.isabs(m.group(1)) else os.path.join(cur, m.group(1))
                # a gitfile naming nothing that this account could make is no repository: git
                # stops with "not a git repository" and writes nothing there (Isolate.pm's
                # git_problems, _unmakable); a missing gitdir in a writable folder stays refused
                if _unmakable(gd):
                    return []
            why = ["git: " + w for w in path_problems(gd, allowed, "the repository {} names".format(g))]
            rgd = real_path(gd)
            if why or not rgd or not os.path.isdir(rgd):
                return why
            cfgs = [os.path.join(rgd, "config")]
            try:
                with open(os.path.join(rgd, "commondir"), "rb") as f:
                    c = f.read().decode("utf-8", "replace").strip()
            except OSError:
                c = ""
            if c:
                cd = c if os.path.isabs(c) else os.path.join(rgd, c)
                why += ["git: " + w for w in path_problems(cd, allowed, "the commondir of {}".format(g))]
                cfgs.append(os.path.join(cd, "config"))
            for cf in cfgs:
                try:
                    with open(cf, "rb") as f:
                        lines = f.read().decode("utf-8", "replace").splitlines()
                except OSError:
                    continue
                sec = ""
                for ln in lines:
                    m = re.match(r"\s*\[\s*([A-Za-z0-9.-]+)", ln)
                    if m:
                        sec = m.group(1).lower()
                        continue
                    m = re.match(r"\s*([A-Za-z0-9-]+)\s*=\s*(.*?)\s*\Z", ln)
                    if not m:
                        continue
                    key, val = m.group(1).lower(), m.group(2)
                    if not ((sec == "core" and key == "worktree") or (sec.startswith("include") and key == "path")):
                        continue
                    if len(val) > 1 and val[0] == val[-1] == '"':
                        val = val[1:-1]
                    vp = val if os.path.isabs(val) else os.path.join(rgd, val)
                    why += ["git: " + w for w in path_problems(vp, allowed, "{}.{} in {}".format(sec, key, cf))]
            return why
        up = os.path.dirname(cur)
        if up == cur:
            break
        cur = up
    return []


def git_ceiling(allowed):
    """The GIT_CEILING_DIRECTORIES value that stops git's repository search at allowed's top:
    each folder's parent (its real path), so git looks in the folder itself and never above it."""
    out = []
    for a in allowed or ():
        if a:
            p = os.path.dirname(real_path(os.path.abspath(a)) or os.path.abspath(a))
            if p not in out:
                out.append(p)
    return os.pathsep.join(out)


def root_problems(e, allowed, argv=None, cwd=None, readonly=(), allow_real_claude=False, sub_at=1):
    """[why] (Isolate.pm's root_problems): a write root (write_roots, read as the helper reads it:
    child_path) must lie in allowed by its text and its real path (path_problems), with no link
    under it that leaves allowed; a cwd in allowed must find no repository that leads out of it
    (git_problems); and, unless
    allow_real_claude, no other absolute env value or PATH-list part of one (PATH's own folders
    are read, not written), argv word or cwd may lie in a real home (in_real_home) unless it lies
    in allowed or in readonly (and this checkout, REPO_DEFAULT) by its text and its real path.
    Isolate.pm alone also reads a drive-form store root through a test-stage Perl helper's
    STORE_TEST_CYGDRIVE stand-in (seam_root, seam_helper: MSYS and Cygwin Perl, a marked stage, no
    native routing); this twin never does, so it reads every root as this host does, which is
    stricter. A parity edit that copies seam_root here brings its seam_helper checks with it."""
    out = []
    e = e or {}
    get = {k.upper(): v for k, v in e.items()} if WINDOWS else e
    bases = _base_forms(allowed)
    ro = _base_forms(list(readonly or ()) + [REPO_DEFAULT])
    c = os.fsdecode(cwd) if cwd is not None else None
    # each write root, read as the helper reads it (child_path), lies in allowed by its text and
    # its real path, and every link under it resolves inside allowed too
    read = []
    for what, v, *kind in write_roots(e, argv, c, sub_at):
        if v is None:
            out.append(what)
            continue
        p = child_path(v, get, c)
        if not p:
            tmp_form = WINDOWS and isinstance(v, str) and bool(_MSYS_TMP.match(v))
            out.append("{} {} has no path to check here ({})".format(
                what, v, "a /tmp form with no TMP or TEMP to read its mount from" if tmp_form else "a ~ with no HOME"))
            continue
        if kind == ["read"]:
            read.append((what, p))
            continue
        out += path_problems(p, allowed, what if p == v else "{} {}, read as".format(what, v))
        r = real_path(p)
        if r and os.path.isdir(r) and _inside(r, bases):
            out += ["under {}: {}".format(what, w) for w in tree_problems(r, allowed)]
    words = list(_words(argv)) if argv is not None else []
    if c and os.path.isabs(c):
        r = real_path(c)
        if r and _inside(r, bases):
            out += git_problems(c, allowed)
    if allow_real_claude:
        return out
    skip = set(HOME_KEYS + READ_LIST_KEYS + WRITE_ROOT_KEYS + (REAL_PROFILE_KEY,))
    named = [(k, v) for k, v in sorted(e.items()) if k.upper() not in skip and isinstance(v, str)]
    # argv[0] is the program run, read like PATH's folders (an interpreter installed in a home);
    # the real Claude Code binary is refused apart (argv_problems)
    named += [("an argv word", w) for w in words[1:]]
    if c:
        named.append(("the cwd", c))
    named += read
    # every value is read as the helper would read a path it is given (word_forms with rel): a
    # relative one against the call's cwd, so `../../<home>/./.claude/x` is the path it names
    for k, v in named:
        for part in word_forms(v, get, c, True):
            if _in_ro(part, bases, ro):
                continue
            h = in_real_home(part)
            if h:
                out.append("{} {} lies in the real home {} (only the folders this test made and the read-only checkout "
                           "may be named there)".format(k, part, h))
                break
    return out


def _link_out(v, bases, sep=None):
    """The first absolute path in v (or a PATH-list part of it) that lies in bases by its text
    but resolves outside them, as (part, real path or None)."""
    for part in [v] + v.split(sep or os.pathsep):
        if not part or not os.path.isabs(part) or not _inside(_lexnorm(part), bases):
            continue
        r = real_path(part)
        if r is None or not _inside(r, bases):
            return part, r
    return None


def _in_real_config(p):
    d = _collapse(p)
    while True:
        i = _id(d)
        if i and i in _CFG_IDS:
            return _CFG_IDS[i]
        up = os.path.dirname(d)
        if up == d:
            return None
        d = up


# the real .claude and .config folders' texts (lower case), whether they exist or not
_CFG_TEXTS = tuple(sorted({os.path.join(f, c).lower() for h in REAL_HOMES for f in {h, _norm(h)}
                           for c in (".claude", ".config")}))


def in_real_config(p):
    """The real .claude or .config that p (a path, absolute or not) is or lies in, else None: by
    identity of each folder up from p, as written and with its `..` parts resolved, and by text
    (any letter case) for a path whose folders do not exist."""
    if not isinstance(p, str) or not p:
        return None
    forms = [p]
    if os.path.isabs(p):
        forms.append(os.path.normpath(p))
    for f in forms:
        c = _in_real_config(f) if os.path.isabs(f) else None
        if c:
            return c
    for f in forms:
        if os.path.isabs(f):
            low = _collapse(f).lower()
            for t in _CFG_TEXTS:
                if low == t or low.startswith(t.rstrip("\\/") + os.sep):
                    return t
    return None


def _mentions_config(word):
    """The real .claude or .config whose path a word holds anywhere in it (any letter case)."""
    low = word.lower() if WINDOWS else re.sub(r"/+", "/", word.lower())
    for t in _CFG_TEXTS:
        i = low.find(t)
        while i >= 0:
            j = i + len(t)
            if j == len(low) or low[j] in "\\/\"' \t\n;&|)`:=":
                return t
            i = low.find(t, i + 1)
    return None


def word_config(word, e=None, cwd=None, rel=True):
    """The real .claude or .config an argv word lies in (an absolute path, or one after a
    separator), names (its text), or reaches as a relative path read as the helper reads one from
    cwd (word_forms)."""
    for p in word_forms(word, e, cwd, rel):
        c = in_real_config(p)
        if c:
            return c
    return _mentions_config(word)


def _value_config(v, e=None, cwd=None):
    """The real .claude or .config an env value (or a PATH-list part of it, or a piece after a
    separator) lies in or names: its absolute paths and its relative pieces read against cwd
    (default this process's), as argv words are (word_forms with rel)."""
    for part in word_forms(v, e, cwd, rel=True):
        c = in_real_config(part)
        if c:
            return c
    return _mentions_config(v)


def stub_dir(base):
    return os.path.join(base, "stub-bin")


def stub_marker(base):
    """The file the stub claude appends a line to when something calls it."""
    return os.path.join(stub_dir(base), MARK_NAME)


def fake_home(base):
    name = os.path.basename(REAL_HOMES[0]) if REAL_HOMES else ""
    return os.path.join(base, name if name and name not in (".", "..") else "home")


def _write_stub(base):
    d = stub_dir(base)
    os.makedirs(d, exist_ok=True)
    mark = stub_marker(base)
    sh = os.path.join(d, "claude")
    with open(sh, "w", encoding="utf-8", newline="\n") as f:
        q = mark.replace("'", "'\\''")
        # the mark is made here, so a sandboxed stub only appends to it (sandboxed: data alone), and
        # the stub never appends through a link put in its place
        f.write("#!/bin/sh\n# {}\n[ -L '{}' ] || printf 'claude %s\\n' \"$*\" >> '{}'\nexit 1\n".format(STUB_TAG, q, q))
    os.chmod(sh, os.stat(sh).st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    if not os.path.lexists(mark):
        open(mark, "ab").close()
    if WINDOWS:
        with open(os.path.join(d, "claude.cmd"), "w", encoding="ascii", newline="\r\n") as f:
            f.write("@echo off\nrem {}\necho claude %*>> \"{}\"\nexit /b 1\n".format(STUB_TAG, mark))


def strip_names(env, keep=KEEP_DEFAULT):
    """env without CLAUDE_CONFIG_DIR, CLAUDECODE and the CLAUDE_* / ANTHROPIC_* names (keep stays)."""
    keep_u = {k.upper() for k in keep}
    return {k: v for k, v in env.items() if k.upper() in keep_u or not _STRIP.match(k.upper())}


def _real_exe_dirs(path):
    """The PATH folders holding a claude.exe that is not a stub (Windows: CreateProcess's pick)."""
    return [d for d in (path or "").split(os.pathsep)
            if d and os.path.isfile(os.path.join(d, "claude.exe")) and not is_stub(os.path.join(d, "claude.exe"))]


def env(base, env=None, keep=(), **values):
    base = os.path.abspath(base)
    home = fake_home(base)
    os.makedirs(os.path.join(home, ".config"), exist_ok=True)
    _write_stub(base)
    e = strip_names(dict(os.environ if env is None else env), tuple(keep) + KEEP_DEFAULT)
    if "CLAUDE_PLUGIN_ROOT" not in keep and "CLAUDE_PLUGIN_ROOT" not in values:
        e.pop("CLAUDE_PLUGIN_ROOT", None)
    if WINDOWS:
        for k in [k for k in e if k.upper() in ("HOME", "USERPROFILE", "XDG_CONFIG_HOME", "PATH") and k not in
                  ("HOME", "USERPROFILE", "XDG_CONFIG_HOME", "PATH")]:
            e[k.upper()] = e.pop(k)
    e.update(HOME=home, USERPROFILE=home, XDG_CONFIG_HOME=os.path.join(home, ".config"))
    path = drop_config_dirs(e.get("PATH") or "")
    for k in [k for k, v in e.items() if k != "PATH" and _value_config(v)]:
        del e[k]
    # a temp root or (Windows) an AppData folder in a real home moves into the fake one; any other
    # value that names a path in a real home outside this checkout goes (root_problems' rule)
    ro = _base_forms([REPO_DEFAULT])

    def inhome(v):    # call_problems' reading (word_forms with rel), from this process's cwd
        return any(in_real_home(p) for p in word_forms(v, None, None, rel=True) if not _in_ro(p, [], ro))
    moves = {"TMPDIR": os.path.join(base, "tmp"), "TMP": os.path.join(base, "tmp"), "TEMP": os.path.join(base, "tmp"),
             "APPDATA": os.path.join(home, "AppData", "Roaming"), "LOCALAPPDATA": os.path.join(home, "AppData", "Local")}
    for k in [k for k in e if k.upper() in moves and isinstance(e[k], str) and inhome(e[k])]:
        os.makedirs(moves[k.upper()], exist_ok=True)
        e[k] = moves[k.upper()]
    for k in [k for k, v in e.items() if k.upper() not in ("PATH", REAL_PROFILE_KEY) + HOME_KEYS and isinstance(v, str) and inhome(v)]:
        del e[k]
    if WINDOWS:
        drop = {os.path.normcase(d) for d in _real_exe_dirs(path)}
        path = os.pathsep.join(d for d in path.split(os.pathsep) if os.path.normcase(d) not in drop)
    e["PATH"] = stub_dir(base) + (os.pathsep + path if path else "")
    e.update(values)
    bad = problems(e, [base])
    if bad:
        raise IsolationError("; ".join(bad))
    return e


def _home_problems(k, v, bases, cwd):
    if not v:
        return ["{} is empty".format(k)]
    if any(part in (".", "..") for part in _SEPS.split(v)):
        return ["{} {} has a . or .. part".format(k, v)]
    p = v if os.path.isabs(v) else os.path.join(cwd or os.getcwd(), v)
    out = []
    forms = (_collapse(p), _norm(p), real_path(p) or "(unresolved)")
    outside = [f for f in forms if not _inside(f, bases)]
    if outside:
        out.append("{} {} lies outside the folders this test made{}".format(
            k, v, "" if outside[0] == forms[0] else " (as {})".format(outside[0])))
    i = _id(p)
    if i and i in _REAL_IDS:
        out.append("{} {} is the real home {}".format(k, v, _REAL_IDS[i]))
    cfg = _in_real_config(p)
    if cfg:
        out.append("{} {} lies in the real {}".format(k, v, cfg))
    return out


def call_problems(e, allowed=(), cwd=None, allow_real_claude=False, readonly=(), trees=()):
    return _once(_call_problems(e, allowed, cwd, allow_real_claude, readonly, trees))


def _once(why):
    seen = set()
    return [w for w in why if not (w in seen or seen.add(w))]


def _call_problems(e, allowed=(), cwd=None, allow_real_claude=False, readonly=(), trees=()):
    # a pinned root among allowed or trees (or in one) swapped since the runner made it: every
    # later reading of a path in it would follow the link put in its place
    out = pin_problems(list(allowed or ()) + list(trees or ()))
    get = {k.upper(): v for k, v in e.items()} if WINDOWS else e
    if not get.get("HOME"):
        out.append("no HOME: a child would take the account's own home")
    if WINDOWS and not get.get("USERPROFILE"):
        out.append("no USERPROFILE: a Windows child would take the account's own profile")
    bases = _base_forms(allowed)
    trees_ = []
    for k in ("HOME", "USERPROFILE", "XDG_CONFIG_HOME", "CLAUDE_CONFIG_DIR"):
        if get.get(k) is not None:
            v = get[k]
            # a CLAUDE_CONFIG_DIR of `~` or `~/...` is read as the helper reads it (expand_tilde,
            # from the child's HOME), unless the real Claude Code may start (Isolate.pm's problems)
            if k == "CLAUDE_CONFIG_DIR" and not allow_real_claude and (v == "~" or v.startswith("~/")):
                x = child_path(v, get, cwd)
                if not x:
                    out.append("{} {} has no HOME to read its ~ from".format(k, v))
                    continue
                v = x
            why = _home_problems(k, v, bases, cwd)
            out += why
            p = v if os.path.isabs(v) else os.path.join(cwd or os.getcwd(), v)
            r = real_path(p)
            if not why and r and os.path.isdir(r) and r not in trees_:
                trees_.append(r)
    # what lies under each home: a link there (HOME/.claude to a real .claude) is followed by
    # every write the child makes
    for t in trees_:
        out += ["under a home: " + w for w in tree_problems(t, allowed)]
    # trees: a call that starts outside an OS sandbox is given these folders to check too (the
    # caller's work folders): a link anywhere in them must resolve inside allowed
    for t in trees or ():
        if os.path.isdir(t):
            out += ["in the work folders: " + w for w in tree_problems(t, allowed, 200000)]
    # any other absolute path the call is given (an env value or a PATH part, its cwd) that
    # lies in allowed by its text must lie there by its real path too
    named = [(k, v) for k, v in sorted(e.items())
             if k.upper() not in ("HOME", "USERPROFILE", "XDG_CONFIG_HOME", "CLAUDE_CONFIG_DIR") and isinstance(v, str)]
    if cwd is not None:
        named.append(("the cwd", os.fsdecode(cwd)))
    for k, v in named:
        lo = _link_out(v, bases)
        if lo:
            out.append("{} {} lies in the folders this test made but resolves outside them (to {})".format(
                k, lo[0], lo[1] or "an unresolvable link"))
    out += root_problems(e, allowed, None, cwd, readonly, allow_real_claude)
    if allow_real_claude:
        return out
    for k in sorted(e):
        if k.upper() in ("HOME", "USERPROFILE", "XDG_CONFIG_HOME", "CLAUDE_CONFIG_DIR"):
            continue
        c = _value_config(e[k], get, os.fsdecode(cwd) if cwd is not None else None)
        if c:
            out.append("{} lies in or names the real {} ({})".format(k, c, e[k][:200]))
    found = _which("claude", get.get("PATH", ""))
    i = _id(found) if found else None
    if i and i in _CLAUDE_IDS:
        out.append("the first claude on PATH is the real Claude Code binary {}".format(found))
    elif found and not is_stub(found) and not all(_inside(f, bases) for f in (_collapse(found), _norm(found))):
        out.append("the first claude on PATH is {}: no stub and outside the folders this test made".format(found))
    return out


def problems(e, allowed=(), cwd=None, allow_real_claude=False, readonly=()):
    out = call_problems(e, allowed, cwd, allow_real_claude, readonly)
    get = {k.upper(): v for k, v in e.items()} if WINDOWS else e
    for k in sorted(e):
        u = k.upper()
        if u == "CLAUDE_CONFIG_DIR":
            out.append("CLAUDE_CONFIG_DIR is set ({})".format(e[k]))
        elif u == "CLAUDE_PLUGIN_ROOT":
            if os.path.isabs(e[k]) and _in_real_config(e[k]):
                out.append("CLAUDE_PLUGIN_ROOT lies in the real .claude ({})".format(e[k]))
        elif _STRIP.match(u):
            out.append("{} is set".format(k))
    found = _which("claude", get.get("PATH", ""))
    if not found or not is_stub(found):
        out.append("the first claude on PATH is {} (want the stub first)".format(found or "none"))
    if WINDOWS:
        for d in _real_exe_dirs(get.get("PATH", "")):
            out.append("{} holds a claude.exe that is not a stub (an argv-list call would start it)".format(d))
    return out


def argv_link_problems(argv, allowed, readonly=(), allow_real_claude=False, home=None, cwd=None, sub_at=1):
    """[why] for an argv word that is an absolute path in allowed by its text but resolves
    outside them (a --root in the test's folder that links out), and root_problems' argv rules: a
    write root flag's value outside allowed, a word in a real home outside allowed and readonly
    (unless allow_real_claude). A relative word is read from cwd and a `~` from home: the call's
    own (default this process's cwd, and no HOME: a `~` root is then refused). sub_at: as
    write_roots (0 when argv holds no program word)."""
    bases = _base_forms(allowed)
    out = []
    for w in _words(argv):
        if os.path.isabs(w):
            lo = _link_out(w, bases)
            if lo:
                out.append("an argv word {} lies in the folders this test made but resolves outside them (to {})".format(
                    lo[0], lo[1] or "an unresolvable link"))
                break
    return out + root_problems({"HOME": home} if home else {}, allowed, argv, cwd, readonly, allow_real_claude, sub_at)


def drop_config_dirs(path, sep=None):
    """path (its folders split on sep, default os.pathsep) without the folders that lie in or
    name a real home's .claude or .config (a user's PATH may hold ~/.claude/<tool>/bin), as
    env() leaves them out: a call given this machine's PATH (a Windows replay) passes
    call_problems in the user's own shell."""
    sep = sep or os.pathsep
    return sep.join(d for d in (path or "").split(sep) if not (d and _value_config(d)))


def drop_real_claude_dirs(path, allowed=(), sep=None):
    """path (its folders split on sep, default os.pathsep) without the folders whose claude (any
    PATHEXT form on Windows) is not a stub and lies outside allowed: a replayed call keeps this
    machine's PATH (Windows) without the user's Claude Code install."""
    sep = sep or os.pathsep
    bases = _base_forms(allowed)
    keep = []
    exts = [""] + (os.environ.get("PATHEXT", ".COM;.EXE;.BAT;.CMD").lower().split(";") if WINDOWS else [])
    for d in (path or "").split(sep):
        found = next((p for p in (os.path.join(d, "claude" + x) for x in exts) if d and os.path.isfile(p)
                      and os.access(p, os.X_OK)), None)
        if found and not is_stub(found) and not all(_inside(f, bases) for f in (_collapse(found), _norm(found))):
            continue
        keep.append(d)
    return sep.join(keep)


def _words(args):
    words = [args] if isinstance(args, (str, bytes, os.PathLike)) else list(args or [])
    for w in words:
        if isinstance(w, os.PathLike):
            w = os.fspath(w)
        if isinstance(w, bytes):
            w = os.fsdecode(w)
        if isinstance(w, str):
            yield w


def _mentions(word, folder):
    """word names folder or a path under it (whole parts), anywhere in it."""
    w = os.path.normcase(word)
    for f in {os.path.normcase(folder.rstrip("\\/")), _norm(folder)}:
        i = w.find(f)
        while i >= 0:
            j = i + len(f)
            if j == len(w) or w[j] in "\\/\"' \t\n;&|)`":
                return True
            i = w.find(f, i + 1)
    return False


def argv_problems(argv, e, allow_real_claude=False, executable=None):
    if allow_real_claude:
        return []
    words = list(_words(argv))
    out = []
    a0 = os.fspath(executable) if executable is not None else (words[0] if words else None)
    if isinstance(a0, bytes):
        a0 = os.fsdecode(a0)
    if a0 and executable is None and WINDOWS and isinstance(argv, (str, bytes)):
        # a Windows command line: its first word, as CreateProcess reads it
        m = re.match(r'\s*(?:"([^"]*)"|(\S+))', a0)
        a0 = (m.group(1) or m.group(2)) if m else a0
    if a0:
        if WINDOWS and not _SEPS.search(a0) and re.fullmatch(r"(?i)claude(?:\.exe)?", a0):
            out.append("a bare {} argv[0] on Windows (CreateProcess searches this process's PATH, not the stub's)".format(a0))
        exe = a0 if (os.path.isabs(a0) or _SEPS.search(a0)) else _which(a0, (e or {}).get("PATH", ""))
        i = _id(exe) if exe else None
        if i and i in _CLAUDE_IDS:
            out.append("argv[0] {} is the real Claude Code binary ({})".format(a0, _CLAUDE_IDS[i]))
    for w in words:
        for c in CLAUDE_PATHS:
            if _mentions(w, c):
                out.append("an argv word names the real Claude Code binary {}".format(c))
                break
    return out


# the audit hook: one per process (an audit hook cannot be removed), live only while a guard or
# no_processes is (the stack below; the innermost wins)
_ACTIVE = []
_HOOKED = []
_EVENTS = {"subprocess.Popen", "os.posix_spawn", "os.exec", "os.spawn", "os.system", "os.fork", "os.forkpty",
           "os.startfile", "pty.spawn"}
FORK_EXEC = "_posixsubprocess.fork_exec"

# the OS write sandbox: the argv prefixes sandboxed() made -> their writable folders
SANDBOX_EXEC = "/usr/bin/sandbox-exec"
# the programs a sandboxed child may not run (tests/helper/Isolate.pm @NO_EXEC: the same list)
NO_EXEC = ("/bin/launchctl", "/usr/bin/osascript", "/usr/bin/open", "/usr/bin/at", "/usr/bin/batch", "/usr/bin/atq",
           "/usr/bin/atrm", "/usr/bin/crontab", "/usr/bin/automator", "/usr/bin/shortcuts")
_WRAPS = {}


def sandbox_kind():
    if sys.platform == "darwin" and os.access(SANDBOX_EXEC, os.X_OK):
        return "sandbox-exec"
    if sys.platform.startswith("linux"):
        import shutil
        if shutil.which("bwrap"):
            return "bwrap"
    return None


def _sb_text(p):
    if any(c in p for c in '"\\\n\r\0'):
        raise IsolationError("a sandbox path holds a quote, backslash or line break: {!r}".format(p))
    return '"' + p + '"'


def _stub_dirs(ws):
    """The stub folders isolate.env made in a writable folder (<w>/stub-bin, <w>/iso/stub-bin)
    whose claude is a stub: they stay runnable in the sandbox and become read-only there."""
    out = []
    for w in ws:
        for d in (stub_dir(w), stub_dir(os.path.join(w, "iso"))):
            if os.path.isdir(d) and is_stub(os.path.join(d, "claude")) and d not in out:
                out.append(os.path.realpath(d))
    return out


# a docker client in the sandbox (sandboxed(docker=True)): `docker run` with these options alone
# before the image (an allow-list: any other word that starts with '-' is refused, so no mount,
# volume, device, host network, privilege, namespace, daemon or context word gets in, in any
# spelling: -v X, -vX, -iv X, --volume=X); 1 = it takes a value (the next word, or after `=` for
# a long one). Short letters may be grouped (-it) only from DOCKER_SHORT_GROUP.
DOCKER_RUN_OPTIONS = {"--rm": 0, "-i": 0, "-t": 0, "--interactive": 0, "--tty": 0, "--network": 1, "-e": 1, "--env": 1,
                      "--entrypoint": 1, "-w": 1, "--workdir": 1, "--platform": 1}
DOCKER_SHORT_GROUP = frozenset("it")


def docker_run_problems(words):
    """[why] for a docker client argv the docker sandbox profile would run: `docker run`, then only
    DOCKER_RUN_OPTIONS (an -e/--env value is NAME=VALUE), `--network none`, then the image and the
    container's own command (not read)."""
    words = list(words)
    if not words or os.path.basename(words[0]) != "docker" or words[1:2] != ["run"]:
        return ["a docker sandbox runs `docker run ...` alone: {!r}".format(words[:3])]
    bad, net, i = [], None, 2
    while i < len(words):
        w = words[i]
        if w == "--":
            i += 1
            break
        if not w.startswith("-") or w == "-":
            break
        if w.startswith("--"):
            name, eq, val = w.partition("=")
            takes = DOCKER_RUN_OPTIONS.get(name)
            if takes is None or (takes == 0 and eq):
                bad.append(w)
            elif takes == 1 and not eq:
                if i + 1 >= len(words):
                    bad.append(w)
                    break
                i += 1
                val = words[i]
        elif w in ("-e", "-w"):
            if i + 1 >= len(words):
                bad.append(w)
                break
            name, val = w, words[i + 1]
            i += 1
        elif len(w) > 1 and set(w[1:]) <= DOCKER_SHORT_GROUP:
            name, val = w, ""
        else:
            bad.append(w)
            name, val = w, ""
        if name == "--network":
            net = val
        if name in ("-e", "--env") and not re.match(r"[A-Za-z_][A-Za-z0-9_]*=", val):
            bad.append("{} {} (want NAME=VALUE)".format(name, val))
        i += 1
    if i >= len(words):
        bad.append("no image")
    if net != "none":
        bad.append("no --network none")
    return ["a docker sandbox runs `docker run --network none` with the allowed options alone ({})".format(", ".join(bad))] if bad else []


_TTY = '(literal "/dev/tty") (regex #"^/dev/ttys[0-9]+$")'


def docker_socket_paths():
    """The Docker daemon's socket as its own path and its real path (Docker Desktop links
    /var/run/docker.sock into the account's ~/.docker/run)."""
    out = []
    for p in ("/var/run/docker.sock",):
        if os.path.lexists(p):
            for f in (p, os.path.realpath(p)):
                if f not in out:
                    out.append(f)
    return out


# The one program a sandboxed helper run starts out of its sandbox (sandboxed(helper=True), macOS
# `process-exec ... (with no-sandbox)`; Isolate.pm @OUT_EXEC): the system's set-uid ps, which macOS
# will not start inside a sandbox and the helper reads process start times and parents with. It
# writes nothing, runs nothing and takes no file to read or write from its argv.
OUT_EXEC = ("/bin/ps",) if sys.platform == "darwin" else ()


def helper_in_sandbox():
    return sandbox_kind() == "sandbox-exec" and bool(OUT_EXEC)


def start_problems(e, own, allowed, cwd=None, readonly=(), outside=False):
    why = call_problems(e, allowed, cwd, readonly=readonly, trees=allowed if outside else ())
    why += ["an argv word lies in or names the real {}".format(c)
            for c in (word_config(w, e, cwd) for w in own or ()) if c][:1]
    why += argv_link_problems(list(own or ()), allowed, readonly=readonly, home=e.get("HOME"), cwd=cwd)
    return why


def sandboxed(argv, writable, docker=False, mark=None, helper=False):
    kind = sandbox_kind()
    if kind is None:
        raise IsolationError("no OS write sandbox here (sandbox-exec on macOS, bwrap on Linux)")
    if helper and not (kind == "sandbox-exec" and OUT_EXEC):
        raise IsolationError("a helper run is sandboxed on macOS only (under bwrap its pid namespace would hide the pids it reads)")
    writable = list(writable or ())
    for w in writable:
        # the folder itself, never what a link put in its place leads to: a writable folder that
        # is a link, or a pinned root that is no longer the folder the runner made, is refused
        if w and os.path.islink(w.rstrip("\\/") or w):
            raise IsolationError("a sandbox folder {} is a link (to {}), not a folder".format(w, real_path(w) or "nowhere"))
        why = pin_problems([w]) if w else []
        if why:
            raise IsolationError("a sandbox folder {}: {}".format(w, "; ".join(why)))
    ws = sorted({os.path.realpath(w) for w in writable if w})
    if not ws:
        raise IsolationError("a sandbox needs a writable folder")
    for w in ws:
        bad = [h for h in REAL_HOMES if _under(h, w)]
        if w == os.sep or bad or in_real_config(w):
            raise IsolationError("{} may not be writable in the sandbox (a real home or its config)".format(w))
    words = list(_words(argv))
    if docker:
        bad = docker_run_problems(words)
        if bad:
            raise IsolationError("; ".join(bad))
    claudes = sorted({os.path.realpath(c) for c in CLAUDE_PATHS})
    installs = sorted({os.path.join(h, ".local", "share", "claude") for h in REAL_HOMES})
    stubs = _stub_dirs(ws)
    if kind == "sandbox-exec":
        # the last rule that matches wins: writes only in ws (the stub folders read-only), no
        # socket out or in (IP and unix: a daemon such as Docker, a terminal multiplexer or a
        # session bus cannot be asked to act), nothing run from ws but the stubs, no real Claude
        # Code (each install folder, each known binary, any file named claude but a stub)
        prof = ["(version 1)", "(allow default)", "(deny file-write*)",
                "(allow file-write* " + " ".join("(subpath {})".format(_sb_text(w)) for w in ws) +
                ' (literal "/dev/null") (literal "/dev/zero") (literal "/dev/dtracehelper")'
                ' (regex #"^/dev/fd/") ' + _TTY + ")",
                # each writable folder's own entry stays as the runner made it: no rmdir, rename,
                # replace or mode change of the root itself, while everything below it is writable
                "(deny file-write* " + " ".join("(literal {})".format(_sb_text(w)) for w in ws) + ")",
                # a terminal's output may be written, but no ioctl on it (TIOCSTI would push input
                # into the user's shell, which runs outside the sandbox)
                "(deny file-ioctl " + _TTY + ")",
                "(deny network-outbound)", "(deny network-bind)", "(deny network-inbound)",
                # what open and osascript (NO_EXEC) would ask for, asked through the APIs
                # themselves: LaunchServices' LSOpen* (a .command file run by Terminal) and an
                # AppleEvent to another app, each a process outside the sandbox with the real HOME
                "(deny lsopen)", "(deny appleevent-send)",
                '(deny mach-lookup (global-name "com.apple.SecurityServer") (global-name "com.apple.securityd")'
                ' (global-name "com.apple.securityd.xpc"))']
        if not helper:    # a helper run may run its case's stubs and the entry staged in ws
            prof.append("(deny process-exec " + " ".join("(subpath {})".format(_sb_text(w)) for w in ws) + ")")
        prof += ['(deny process-exec (regex #"/claude(\\.exe|\\.cmd)?$"))',
                # nothing that asks a process outside the sandbox (launchd, another app, at, cron)
                # to run code for the child with the real HOME (Isolate.pm @NO_EXEC)
                "(deny process-exec " + " ".join("(literal {})".format(_sb_text(p)) for p in NO_EXEC) + ")"]
        if installs:
            prof.append("(deny process-exec " + " ".join("(subpath {})".format(_sb_text(i)) for i in installs) + ")")
        if claudes:
            prof.append("(deny process-exec " + " ".join("(literal {})".format(_sb_text(c)) for c in claudes) + ")")
        if mark is not None:
            # the run's mark (sandbox_mark): its first file may not be read in this sandbox, so
            # reap_marked can find every process in it, one that left its session too
            if not _mark_ok(mark):
                raise IsolationError("not a sandbox mark: {!r}".format(mark))
            prof.append("(deny file-read* (literal {}))".format(_sb_text(os.path.realpath(mark[0]))))
        for s in stubs:
            prof.append("(deny file-write* (subpath {}))".format(_sb_text(s)))
            prof.append("(allow file-write-data (literal {}))".format(_sb_text(os.path.join(s, MARK_NAME))))
            prof.append("(allow process-exec (literal {}))".format(_sb_text(os.path.join(s, "claude"))))
        if helper:    # the set-uid ps starts outside the sandbox, and nothing else
            prof += ["(allow process-exec (literal {}) (with no-sandbox))".format(_sb_text(x)) for x in OUT_EXEC]
        if docker:
            socks = docker_socket_paths()
            if not socks:
                raise IsolationError("a docker sandbox, but no Docker socket here")
            prof.append("(allow network-outbound " + " ".join(
                "(remote unix-socket (path-literal {}))".format(_sb_text(p)) for p in socks) + ")")
        prefix = (SANDBOX_EXEC, "-p", "\n".join(prof) + "\n")
    else:
        if docker:
            raise IsolationError("a docker sandbox is made on macOS only (bwrap here: run pwsh itself)")
        import shutil
        prefix = [shutil.which("bwrap"), "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/run"]
        if os.path.isdir("/var/run") and not os.path.islink("/var/run"):
            prefix += ["--tmpfs", "/var/run"]
        for i in installs:
            if os.path.isdir(i):
                prefix += ["--tmpfs", i]
        for w in ws:
            prefix += ["--bind", w, w]
        for c in claudes:
            prefix += ["--ro-bind", "/dev/null", c]
        for p in NO_EXEC:
            if os.path.exists(p):
                # at its real path: bwrap makes no bind over a link (Ubuntu's /usr/bin/open)
                prefix += ["--ro-bind", "/dev/null", os.path.realpath(p)]
        for s in stubs:
            prefix += ["--ro-bind", s, s]
        # --new-session: no controlling terminal in the sandbox (no TIOCSTI into the user's shell)
        prefix = tuple(prefix + ["--unshare-all", "--new-session", "--die-with-parent", "--"])
    _WRAPS[prefix] = tuple(ws)
    return list(prefix) + words


def _unwrap(words):
    """(prefix's writable folders, the argv inside) when words start with a prefix sandboxed()
    made, else (None, words)."""
    for p, ws in _WRAPS.items():
        if tuple(words[:len(p)]) == p:
            return ws, words[len(p):]
    return None, words


def _refuse_start(mode, event, args):
    if mode[0] == "none":
        return ["a static check started a process ({})".format(event)]
    _kind, allowed, forbidden, allow_claude, need_sandbox = mode
    if event == "subprocess.Popen":
        executable, argv, cwd, e = args
    elif event == "os.posix_spawn":
        executable, argv, e = args
        cwd = None
    elif event == "os.exec":
        executable, argv, e = args
        cwd = None
    elif event == "os.spawn":
        _m, executable, argv, e = args
        cwd = None
    elif event == FORK_EXEC:
        exe_list, argv, cwd, e = args
        executable = list(exe_list)[0] if exe_list else None
        if e is not None:
            e = dict(os.fsdecode(kv).split("=", 1) for kv in e if "=" in os.fsdecode(kv))
    else:
        return ["{} is refused here (no env= to check)".format(event)]
    if e is None:
        return ["no env= (the child would inherit this process's environment)"]
    e = dict(e)
    e = {os.fsdecode(k): os.fsdecode(v) for k, v in e.items()}
    why = problems(e, allowed, os.fsdecode(cwd) if cwd is not None else None, allow_claude)
    words = list(_words(argv))
    ws, inner = _unwrap(words)
    if ws is not None:
        if executable is not None and os.path.realpath(os.fsdecode(executable)) != os.path.realpath(words[0]):
            why.append("the executable {} is not the sandbox's".format(executable))
        bases = _base_forms(allowed)
        why += ["the sandbox may write in {}, outside the folders this test made".format(w)
                for w in ws if not _inside(w, bases)]
        argv, executable = inner, None
    elif need_sandbox:
        why.append("not started inside the OS write sandbox (isolate.sandboxed)")
    why += argv_problems(argv, e, allow_claude, executable)
    why += argv_link_problems(argv, allowed, allow_real_claude=allow_claude, home=(e or {}).get("HOME"),
                              cwd=os.fsdecode(cwd) if cwd is not None else None)
    words = list(_words(argv))
    if not allow_claude:
        for i, w in enumerate(words):
            c = word_config(w, e, os.fsdecode(cwd) if cwd is not None else None, i > 0)
            if c:
                why.append("an argv word lies in or names the real {} ({})".format(c, w[:200]))
                break
    words += [os.fsdecode(os.fspath(cwd))] if cwd is not None else []
    for root in list(forbidden):
        for w in words:
            if _mentions(w, root) or (os.path.isabs(w) and _under(w, root)):
                why.append("{} lies in or names a plant's tree ({})".format(w, root))
                break
    return why


def _audit(event, args):
    if not _ACTIVE or event not in _EVENTS:
        return
    why = _refuse_start(_ACTIVE[-1], event, args)
    if why:
        shown = args[1] if event in ("subprocess.Popen", "os.posix_spawn", "os.exec") else args
        if event != "os.spawn" and isinstance(shown, (list, tuple)):
            ws, inner = _unwrap(list(_words(shown)))
            shown = ["<sandbox>"] + inner if ws is not None else shown
        raise IsolationError("refused to start {!r}: {}".format(shown, "; ".join(why)))


def _wrap_fork_exec():
    """_posixsubprocess.fork_exec raises no audit event (multiprocessing's spawn and forkserver
    starts call it by module attribute): checked here like the events while a guard is active."""
    try:
        import _posixsubprocess
    except ImportError:
        return
    orig = _posixsubprocess.fork_exec
    if getattr(orig, "_isolate_wrapped", False):
        return

    def fork_exec(*args, **kw):
        if _ACTIVE:
            argv, exe_list, cwd, env_list = args[0], args[1], args[4], args[5]
            why = _refuse_start(_ACTIVE[-1], FORK_EXEC, (exe_list, argv, cwd, env_list))
            if why:
                raise IsolationError("refused to start {!r}: {}".format(argv, "; ".join(why)))
        return orig(*args, **kw)
    fork_exec._isolate_wrapped = True
    _posixsubprocess.fork_exec = fork_exec


def _install():
    if not _HOOKED:
        sys.addaudithook(_audit)
        _HOOKED.append(True)
    _wrap_fork_exec()


@contextlib.contextmanager
def guard(allowed, forbidden=(), allow_real_claude=False, sandbox=False):
    _install()
    mode = ("guard", allowed, forbidden, allow_real_claude, sandbox)
    _ACTIVE.append(mode)
    try:
        yield
    finally:
        _ACTIVE.remove(mode)


@contextlib.contextmanager
def no_processes():
    _install()
    mode = ("none",)
    _ACTIVE.append(mode)
    try:
        yield
    finally:
        _ACTIVE.remove(mode)


def settings_state():
    """(size, sha256) of each real home's .claude/settings.json (None when absent): taken before
    and after planted code runs, it must not change. A read."""
    import hashlib
    out = {}
    for h in REAL_HOMES:
        p = os.path.join(h, ".claude", "settings.json")
        try:
            with open(p, "rb") as f:
                data = f.read()
            out[p] = (len(data), hashlib.sha256(data).hexdigest())
        except OSError:
            out[p] = None
    return out


# ---------------------------------------------------------------- survivors (macOS)
# A sandboxed child that leaves its session (setsid, or posix_spawn's POSIX_SPAWN_SETSID or
# SETPGROUP, which no sandbox rule on the setsid and setpgid calls holds) is out of reach of a
# kill by process group, and once its parent ends launchd takes it. What it cannot leave is its
# sandbox: so a runner gives every sandboxed child's profile a mark of its own (sandbox_mark: a
# file it may not read, beside one it may), and after a step reap_marked kills every process of
# this account whose sandbox has that mark (sandbox_check, asked of each process by its pid).
# Unique to the run: no other profile denies a read of a file by its random name while it allows
# the file beside it, and an unsandboxed process may read both.
MARK_RE = re.compile(r"^sbx-fp-[0-9a-f]{24}$")


def sandbox_mark(folder):
    """(deny, open): two files made in folder (one the sandbox may not read, one beside it it may),
    the mark tests/helper/Isolate.pm's sandbox_argv(mark => ...) and sandboxed(mark=...) put in a
    profile; folder must be one no sandboxed child may write (the stub folder)."""
    name = "sbx-fp-" + os.urandom(12).hex()
    pair = (os.path.join(folder, name), os.path.join(folder, name + "-open"))
    for f in pair:
        with open(f, "x") as fh:
            fh.write("isolate.py sandbox mark\n")
    return pair


def _mark_ok(mark):
    deny, open_ = mark
    return (isinstance(deny, str) and isinstance(open_, str) and os.path.isabs(deny) and open_ == deny + "-open"
            and bool(MARK_RE.match(os.path.basename(deny))) and os.path.isfile(deny) and os.path.isfile(open_))


def _libs():
    import ctypes
    sb = ctypes.CDLL("/usr/lib/libSystem.B.dylib")
    sb.sandbox_check.restype = ctypes.c_int
    # sandbox_check is variadic: with argtypes for its fixed part, ctypes passes the path as a
    # variadic argument (on arm64 Darwin those go on the stack, not in a register)
    sb.sandbox_check.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_int]
    no_report = ctypes.c_int.in_dll(sb, "SANDBOX_CHECK_NO_REPORT").value
    lp = ctypes.CDLL("/usr/lib/libproc.dylib")
    return ctypes, sb, no_report, lp


def marked_pids(mark):
    """The pids of this account's processes whose sandbox holds mark (denies reading its first
    file and allows reading the second), never this process. macOS only."""
    if sys.platform != "darwin":
        raise IsolationError("marked_pids reads macOS sandboxes only")
    if not _mark_ok(mark):
        raise IsolationError("not a sandbox mark: {!r}".format(mark))
    ctypes, sb, no_report, lp = _libs()
    uid = os.getuid()
    n = lp.proc_listpids(4, uid, None, 0)   # PROC_UID_ONLY
    buf = (ctypes.c_int * (max(n, 0) // 4 + 512))()
    n = lp.proc_listpids(4, uid, buf, ctypes.sizeof(buf))
    deny, open_ = (os.fsencode(os.path.realpath(m)) for m in mark)
    me = {os.getpid(), os.getppid()}
    out = []
    for pid in buf[: max(n, 0) // 4]:
        if pid <= 1 or pid in me:
            continue
        if sb.sandbox_check(pid, b"file-read-data", 1 | no_report, deny) == 1 and \
                sb.sandbox_check(pid, b"file-read-data", 1 | no_report, open_) == 0:
            out.append(pid)
    return out


def reap_marked(mark, tries=50):
    """Kill (SIGKILL) every process marked_pids finds, again until none is left (one that forks
    on is found again); returns how many were killed. IsolationError when some still run after
    tries rounds."""
    import signal, time
    killed = set()
    for _ in range(tries):
        pids = marked_pids(mark)
        if not pids:
            return len(killed)
        for pid in pids:
            try:
                os.kill(pid, signal.SIGKILL)
                killed.add(pid)
            except ProcessLookupError:
                pass
        time.sleep(0.01)
    left = marked_pids(mark)
    if left:
        raise IsolationError("sandboxed processes that do not stop: {}".format(left))
    return len(killed)


def _reap_loop(mark):
    """`isolate.py --reap-loop DENY OPEN`: Isolate.pm's reaper. Each `reap` line read from stdin
    is answered `ok N` (N processes killed) or `stuck <why>`; it ends at end of input."""
    if not _mark_ok(mark):
        print("stuck not a sandbox mark", flush=True)
        return 2
    for line in sys.stdin:
        if line.strip() != "reap":
            print("stuck unknown request", flush=True)
            continue
        try:
            print("ok {}".format(reap_marked(mark)), flush=True)
        except (IsolationError, OSError) as e:
            print("stuck {}".format(str(e).replace("\n", " ")), flush=True)
    return 0


if __name__ == "__main__":
    if sys.argv[1:2] == ["--reap-loop"] and len(sys.argv) == 4:
        sys.exit(_reap_loop((sys.argv[2], sys.argv[3])))
    sys.exit("tools/lib/isolate.py is a library (see its docstring); --reap-loop DENY OPEN is Isolate.pm's reaper")
