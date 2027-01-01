"""tools/lib/replay_os.py: what a replay changes for the helper kind and the OS it runs on (helper
used by tools/helper-replay and tools/lib/scenarios.py). Python 3.9+, standard
library only.

- A cmd= helper (a binary, or an interpreter and its script) gets STORE_PLUGIN_ROOT, as the sh
  shim exports it to a native helper (tests/contract/env.json; tests/launcher/SPEC.md ENT-2): the
  staged plugin, in the W-PATH-1 form (`C:/...`) on Windows. Without it a native binary falls
  back to a root of its own (the folder three levels above itself, canonicalised into the
  `\\\\?\\C:\\...` form on Windows), which is not the plugin under test.
- On Windows a helper call also gets TEMP and TMP (the call's TMPDIR: the record's $TMP/tmpdir,
  a scenario's tmpdir) and USERPROFILE (its HOME): the Windows names of the temp folder and the
  home folder that a unix call reads from TMPDIR and HOME.
- A native helper on Windows has no TMPDIR, as a user there has none, and TEMP and TMP name the folder that
  holds $TMP (under_tmp): a recorded $TMP lay below /tmp, which is a temp folder on unix by its name, so a
  path of the case is a temp path on both. What a call leaves there beside $TMP is a difference.
- On Windows a call runs with this machine's PATH (the step's: Git for Windows when it is
  there, none in the hidden Git Bash leg), not the recorded unix one. A record whose PATH names
  another folder has no Windows form and does not apply there. For a native helper so does the
  case's own stub folder first (sh scripts) or a PATH without /usr/bin (a case that hides git);
  in the hidden Git Bash leg a PATH of system folders without /usr/bin is that leg's own form
  (no git) and applies. An MSYS helper (below) starts sh scripts and gets the stub folders first
  and, for a case that hides git, the runtime's usr/bin alone (msys_call_path), set again after
  Git's launcher has put its own folders first (msys_path_word, through msys_argv's file).
- On Windows a record does not apply when its pre-state holds a name Windows refuses (W-FS-5),
  a FIFO, a symbolic link (Developer Mode or admin rights to make one), or an entry whose mode
  Windows cannot enforce (a folder without its owner's write bit, anything without its owner's
  read bit: os.chmod sets only the read-only attribute, which Windows ignores on a folder and
  which never makes a file unreadable), or a configured queue_cmd without its owner's exec bit
  (no exec bit on Windows; Git Bash's noacl mounts read a `#!` file as executable; for a native
  helper provisional until the port's W-PROC decision on what an executable queue_cmd is); nor, for a
  native helper, when its call ran a `#!` script (the configured queue_cmd, a pre-state or $FIX
  file: CreateProcess, W-PROC-4, cannot start one; the MSYS runtime does); nor when a job the
  call verified runs a program this machine's PATH lacks (V7 passed when recorded); nor when its
  settings name a folder by a `\\x` path, a plain name on unix and a folder of the drive's root
  here (root_option); nor when git has to read a file of its repository whose path is past
  MAX_PATH here (git_too_deep, asked once the files are laid out); nor, when
  this machine's PATH has no git (the hidden Git Bash leg), when its call runs git: the
  recording had git there.
- A native helper on Windows (native_rules, native_expected, native_state, volume_serial): a record does
  not apply when its case stands in for Git Bash's Perl (the MSYS_SEAMS, which a native helper does
  not read), when it configures or names a `#!` queue program (W-PROC-4), when its pre-state holds a
  record of a native Windows helper (the recorded answer is another system's view of it), or when the
  answer is that restarts are not offered on this OS. The pid records the recording helper wrote are
  this helper's own in the replay, so they get `"impl":"native-win"` (platform.json W-LOCK-4). Read
  back, it is taken out of pid records alone, and a pid record without it is a difference (unmarked).
  What the recorded call answers by its OS is set to Windows's answer: no machine id
  in a load record, `restart on update: not available on Windows yet`, no read-only mode (W-FS-1:
  modes mean nothing there), `prune`'s refusal there with nothing touched, and `risk` asking where it
  said `none`. dev:ino holds the volume's 32-bit serial (H-5), which Python's st_dev is not.
- On every OS a helper that is no Perl writes no list of loaded Perl modules (PERL_ONLY), and how often
  it starts git is its own matter: of the case's step trace the `git` lines are left out on both sides and
  Perl's `hook-lazy-load` lines on the recorded one (steps_aside), and nothing else of it.
- remove_tree removes a tree whose files or folders are read-only, without the chmod program:
  os.chmod clears the read-only attribute on Windows and adds the owner's write bit on unix.
- On Windows the replay keeps one form of a path, W-PATH-1's `C:/...` (post_path,
  windows_values): in what it writes into files and the stdin (a backslash path would make a
  JSON file or hook input invalid), in its walk of the post-state and in what the restore wrote,
  so a path below a root meets the recorded `$TMP/x` whatever separator Windows joins with; the
  env, argv and cwd get the values as they are. A native helper's output encodes back from that
  form alone, its whole contract (the call's own `C:\\T\\replay-1/home` stays a difference), unless it
  says that it handed the call to Perl (handed_over): then the spellings below count, and no mark is owed. A
  helper under Git Bash's MSYS runtime (msys_helper: a cmd= helper run by bash.exe, sh.exe or
  another MSYS program, the Perl helper) may spell a path more ways, and each of those encodes
  back too: the value's own spelling, the backslash form, either drive-letter case,
  the MSYS spelling (its runtime hands an MSYS program HOME, TMPDIR, TMP, TEMP and the cwd in
  POSIX form, so a path printed under them is spelt so): what that Git install's cygpath answers
  (MsysPaths: `/tmp/...` under the /tmp mount, Git's `usertemp` on the temp folder, else
  `/c/...`) and the cygdrive `/c/...` form, and the JSON-escaped backslash form `C:\\\\...` (a
  path from argv, printed in JSON). For such a helper the replay asks the runtime once per run
  (MsysPaths: the mount prefixes, a volume's device number, the uid), fills the helper's own
  state files with its roots in MSYS spelling (msys_state_values), and passes the argv past the
  Windows command line (msys_argv).
- On Windows there is no pid 1. A record that reads pid 1 (reads_pid1: its
  STORE_TEST_CLAUDE_PID seam is `1:<start>`, or its pre-state or stdin names pid 1 or uses
  $LSTART1) replays with a live stand-in in its place (PidStandIn): a process the replay starts
  and the helper can see (under an MSYS helper an MSYS bash, started before any helper call,
  whose pid is the MSYS one Perl's kill sees; else a Python child, whose pid is the Windows one;
  a record that already holds that pid gets one of its own, holds_pid), the seam and the
  pre-state's pid 1 rewritten to its pid (swap_pid: pid members, lines that start `pid: 1`,
  `pid:1:` keys, by-pid/1-<start> names), $LSTART1 its start time in the record's zone (an
  MSYS stand-in's from its runtime's /proc, as the MSYS helper reads it, msys_proc_start; else,
  and when /proc cannot be read, the OS's, GetProcessTimes; the run's NOTE gives both, and
  the /proc start read again at stop, stand_in_note), and the actual side's stand-in pid read
  back as 1. When no stand-in can start, the record is N/A there, and helper-replay fails the
  run. `--pid1-stand-in` does the same on any OS (the check on macOS).
"""
import json, os, re, shutil, stat, subprocess, sys, tempfile, threading, time

sys.dont_write_bytecode = True
import callrec  # noqa: E402

# the recorded PATH entries that name this machine's own programs (the golden runner's
# BASEPATH, tests/helper/run.pl): on Windows the step's PATH stands for them
SYSTEM_DIRS = ("/usr/bin", "/bin", "/usr/sbin", "/sbin")


def w_path_1(p):
    """A Windows path in the W-PATH-1 form: forward slashes, an upper-case drive letter, no
    `\\\\?\\` prefix, `//server/share/...` for a UNC path. Any other text is returned as it is."""
    if p.startswith("\\\\?\\UNC\\"):
        p = "\\\\" + p[len("\\\\?\\UNC\\"):]
    elif p.startswith("\\\\?\\"):
        p = p[len("\\\\?\\"):]
    if re.match(r"^[A-Za-z]:[\\/]", p) or p.startswith("\\\\"):
        p = p.replace("\\", "/")
        if re.match(r"^[a-z]:/", p):
            p = p[0].upper() + p[1:]
    return p


def win_native(p):
    """A drive or UNC path with backslashes, as Windows itself writes TEMP and USERPROFILE."""
    if re.match(r"^[A-Za-z]:[\\/]", p) or p.startswith(("//", "\\\\")):
        return p.replace("/", "\\")
    return p


DRIVE_PATH = re.compile(rb"^([A-Za-z]):[\\/]")


def post_path(p, windows):
    """A path (str or bytes) the replay reads from this machine (its walk of the post-state,
    what the restore wrote, a scope root, its own $TMP) as it keys and encodes it: on Windows
    the W-PATH-1 form (w_path_1: every separator `/`, an upper-case drive letter), so a path
    below a root meets the recorded `$TMP/x` whatever separators os.path.join and the
    placeholder values gave it (`C:\\T\\replay-1/home\\x`); elsewhere as it is."""
    if not windows:
        return p
    if isinstance(p, bytes):
        return w_path_1(p.decode("utf-8", "surrogateescape")).encode("utf-8", "surrogateescape")
    return w_path_1(p)


def windows_values(values, tokens=()):
    """The placeholder values ({name: bytes}) in the one form the replay uses on Windows for
    what it writes into files and the stdin and for what it reads back: each path value in its
    W-PATH-1 form (post_path; a value that is no drive or UNC path stays as it is), the token
    values (tokens: a session id, a host, a start text) as they are. A backslash value would
    also make a JSON file or hook input that names it invalid (`"C:\\Users"` is no JSON
    string)."""
    return {n: (v if n in tokens else post_path(v, True)) for n, v in values.items()}


def windows_path_aliases(b, msys=False, posix=()):
    """The other spellings of a Windows drive path b (bytes) the helper may print, each of which
    stands for b. A native helper (msys false) owes W-PATH-1 (tests/contract/platform.json:
    forward slashes, an upper-case drive letter, for stdout, records and rows): only that form,
    so a native helper's `/c/x`, `C:\\\\x` or `c:\\x` stays a difference. A helper under Git
    Bash's MSYS runtime (msys: the Perl helper through the sh launcher; msys_helper) may also
    print the backslash form `C:\\x` and either drive-letter case; the MSYS spelling of the path
    (posix: what that Git install's cygpath answers, which follows its mount table, so a path
    under the /tmp mount reads `/tmp/x`; MsysPaths), and the cygdrive form `/c/x` as a fallback
    (lower-case drive letter, `/` separators: the runtime gives an MSYS program HOME, TMPDIR,
    TMP, TEMP and its cwd in POSIX form); and the JSON-escaped form of each spelling with a
    backslash (`C:\\\\x`: a path from argv printed in JSON). [] for any other text (a UNC
    path's forward form is W-PATH-1's own)."""
    m = DRIVE_PATH.match(b)
    if not m:
        return []
    rest = b[2:]
    if not msys:
        forms = [w_path_1(b.decode("utf-8", "surrogateescape")).encode("utf-8", "surrogateescape")]
    else:
        forms = []
        for d in (m.group(1).upper(), m.group(1).lower()):
            for r in (rest.replace(b"\\", b"/"), rest.replace(b"/", b"\\"), rest):
                forms.append(d + b":" + r)
        forms += [p for p in posix if p]
        forms.append(b"/" + m.group(1).lower() + rest.replace(b"\\", b"/"))
        forms += [f.replace(b"\\", b"\\\\") for f in forms if b"\\" in f]
    out = []
    for f in forms:
        if f != b and f not in out:
            out.append(f)
    return out


def tmp_spellings(b, folders):
    """[the `/tmp/...` names of the drive path b (bytes)] under Git Bash, whose /tmp is the temp folder that its first
    process was given: one of folders."""
    w, out = w_path_1(b.decode("utf-8", "surrogateescape")), []
    for d in folders:
        d = w_path_1(d).rstrip("/") if d else ""
        if re.match(r"[A-Z]:/.", d) and _under(w, d):
            out.append(("/tmp" + w[len(d):]).encode("utf-8", "surrogateescape"))
    return out


def handed_over(path):
    """Whether the native helper's own file (STORE_TEST_ANSWER_OUT) says that Perl answers the call; it is removed, and
    the launcher's note beside it."""
    try:
        with open(path, "rb") as f:
            said = f.read()
    except OSError:
        return False
    for p in (path, path + ".launcher"):
        try:
            os.unlink(p)
        except OSError:
            pass
    return b"\nto perl" in said


MSYS_DLL = "msys-2.0.dll"


def _which(prog):
    """prog's file: as given when it names a folder, else found on this machine's PATH."""
    if "/" in prog or "\\" in prog:
        return prog
    return shutil.which(prog) or prog


def msys_bin(prog):
    """The MSYS runtime's folder for the program prog (a path or a name on PATH): its own folder
    when that holds msys-2.0.dll (Git's usr/bin: bash.exe, sh.exe, perl.exe, cygpath.exe), or
    `<root>/usr/bin` for Git's `<root>/bin/bash.exe` or `sh.exe` (launchers that run
    usr/bin/bash.exe; the rest of Git's bin/, such as git.exe, runs native programs under
    mingw64/); None when neither does (a native program)."""
    d = os.path.dirname(_which(prog).replace("\\", "/"))
    if not d:
        return None
    launcher = os.path.basename(d).lower() == "bin" and _base(prog) in ("bash", "sh")
    cands = [d] + ([os.path.join(os.path.dirname(d), "usr", "bin")] if launcher else [])
    for cand in cands:
        if os.path.isfile(os.path.join(cand, MSYS_DLL)):
            return cand
    return None


def _base(prog):
    return re.sub(r"\.exe$", "", os.path.basename(prog.replace("\\", "/")).lower())


def msys_helper(helper, windows):
    """Whether the helper runs under Git Bash's MSYS runtime on this machine: on Windows a cmd=
    helper whose program is an MSYS one (bash.exe or sh.exe, Git's or by that name: the Perl
    helper through the sh launcher, as the kit runs it; or any program beside msys-2.0.dll, such
    as Git's usr/bin/perl.exe run directly). Never on unix; never a native helper (a cmd= .exe
    of its own); not the launcher kinds `perl` and `native`, which Windows cannot start (the
    launcher is a sh script)."""
    if not windows or not helper or not helper.startswith("cmd="):
        return False
    words = [w for w in helper[4:].split(" ") if w]
    return bool(words) and (_base(words[0]) in ("bash", "sh") or msys_bin(words[0]) is not None)


def _under(w, prefix):
    """Whether the W-PATH-1 path w is prefix or below it, by whole parts and in any letter case
    (NTFS and the MSYS mount table both ignore case)."""
    a, b = w.lower(), prefix.rstrip("/").lower()
    return a == b or a.startswith(b + "/")


# one line of the MSYS runtime's `mount` (Git's usr/bin/mount.exe, which the kit's facts and each
# git-bash step's head record, tests/windows/kit/runkit.py msys_view):
# `C:/winkit/w/t on /tmp type ntfs (binary,noacl,posix=0,usertemp)`, `C: on /c type ntfs (...)`
MOUNT_LINE = re.compile(r"^(?P<win>[A-Za-z]:.*?|//.+?|\\\\.+?) on (?P<point>/.*?) type \S+ \([^)]*\)\s*$")


def parse_mounts(lines):
    """The MSYS mount table from `mount` output lines: [(mount point, its Windows folder in the
    W-PATH-1 form)], the longest mount point first, so the first that holds a path is the one the
    runtime maps it by. A bare drive (`C: on /c`, the cygdrive entries) is its root, `C:/`.
    Lines of any other shape are skipped."""
    out = []
    for ln in lines:
        m = MOUNT_LINE.match(ln.rstrip("\r\n"))
        if not m:
            continue
        win = m.group("win").replace("\\", "/")
        win = w_path_1(win + "/" if re.match(r"^[A-Za-z]:$", win) else win)
        if len(win) > 3:
            win = win.rstrip("/")
        point = m.group("point").rstrip("/") or "/"
        if point not in [p for p, _ in out]:
            out.append((point, win))
    out.sort(key=lambda x: -len(x[0]))
    return out


def msys_windows_path(p, mounts):
    """The Windows path (W-PATH-1 form) an MSYS program means by its POSIX path p, as its runtime
    maps it: by the longest mount point of mounts (parse_mounts) that p is or lies below (a part
    at a time, in any letter case), but the root mount `/` comes after a cygdrive form `/x/...`
    of a drive the table does not list (`X:/...`); None for a p that is not an absolute POSIX
    path, or that nothing maps (no `/` mount, no drive form)."""
    if not p.startswith("/") or p.startswith("//"):
        return None
    for point, win in mounts:
        if point == "/":
            continue
        if _under(p, point):
            rest = p[len(point):]
            return (win.rstrip("/") + rest) if rest else win
    m = re.match(r"\A/([A-Za-z])(/.*)?\Z", p)
    if m:
        return m.group(1).upper() + ":" + (m.group(2) or "/")
    root = next((win for point, win in mounts if point == "/"), None)
    if root is None:
        return None
    return root if p == "/" else root.rstrip("/") + p


class MsysPaths:
    """What one Git install's MSYS runtime makes of this machine, asked once per run and then
    answered in-process (the triage's FX-27, FX-03 and FX-12; each ask has a timeout and one
    retry, and every failed attempt is counted):
    - spell: the MSYS spelling of a Windows path (what `cygpath -u` gives it). load() asks
      cygpath once for the mount prefixes the replay's path values lie under (the temp folder,
      which Git's `usertemp` mount names /tmp; the Git root, which is /; this repo; the replay's
      own folders) and for each such drive's cygdrive root (`/c`); a path is then spelt by its
      longest such prefix, else under its drive's cygdrive root, as the runtime's own mount
      lookup does. Asking cygpath per record cost one MSYS start per value set, and one of them
      stalled for 30 s on the PC. The mount table is set by the first MSYS process
      alive for the user: the replay starts pid 1's MSYS stand-in before it loads (an open Git
      Bash window would set it first: then its own temp folder is /tmp, and cygpath answers
      that). When cygpath cannot answer, every path gets the cygdrive form `/c/...` (risky: a
      value under the temp folder or the Git root is spelt otherwise by the runtime).
    - dev_of: the device number the runtime's stat gives the volume a file is on (`stat -c %d`,
      asked once per volume): Python's st_dev on Windows is another number for the same volume
      (the PC's MSYS side read another number), while the inodes agree, so the replay keys and
      rewrites a file's "dev:ino" in the helper's own numbering (callrec.restore, the walk).
    - uid: the user's MSYS uid (`id -u`): the Perl helper's Claude Code temp folder is
      /tmp/claude-<uid> under msys (jobrec.pm path_from_layout), the replay's $CCTMP there."""

    def __init__(self, bindir, timeout=60, retries=1):
        self.bin = bindir
        self.cygpath = os.path.join(bindir, "cygpath.exe")
        self.timeout, self.retries = timeout, retries
        self.lock, self._load_lock = threading.Lock(), threading.Lock()
        self.prefixes = None      # [(W-PATH-1 prefix, its MSYS spelling)], longest first, once loaded
        self.drives = {}          # {"c": "/c"}: a drive root's cygdrive spelling, as cygpath gave it
        self.loaded = False       # cygpath answered the load
        self.failures = []        # why each failed attempt of an MSYS call failed
        self.lost = 0             # MSYS calls that failed every attempt
        self.fallback = 0         # spell() answers with a value spelt by the cygdrive fallback, cygpath having failed
        self.risky = 0            # of those, answers with a value under the temp folder or the Git root
        self.risky_dirs = []
        self.devs = {}            # {Python st_dev: the runtime's}
        self.dev_failed = []      # the volumes (a file there) whose runtime device number could not be read
        self._uid = None
        self._uid_asked = False
        self._mounts = None       # parse_mounts of the runtime's `mount`, once asked ([] when it did not answer)
        self.mounts_failed = None  # why mount.exe did not answer (its last attempt's failure), once asked

    @property
    def why(self):
        """The last failure, or None when every MSYS call answered."""
        return self.failures[-1] if self.failures else None

    @classmethod
    def for_helper(cls, helper):
        """The MsysPaths of the Git install a cmd= MSYS helper runs from; None when its cygpath
        is not found (a bare `bash` that PATH does not resolve, a bash.exe without Git)."""
        if not helper or not helper.startswith("cmd="):
            return None
        words = [w for w in helper[4:].split(" ") if w]
        d = msys_bin(words[0]) if words else None
        return cls(d) if d and os.path.isfile(os.path.join(d, "cygpath.exe")) else None

    def git_root(self):
        """The Git install's root (the MSYS /): the folder above usr/bin."""
        b = w_path_1(self.bin.replace("\\", "/")).rstrip("/")
        return b[:-len("/usr/bin")] if b.lower().endswith("/usr/bin") else None

    def ask(self, prog, args):
        """prog's stdout lines (str, no line ends) for args, or None after its retries failed
        (each failure kept in failures)."""
        exe = os.path.join(self.bin, prog)
        for _ in range(1 + self.retries):
            try:
                r = subprocess.run([exe] + list(args), capture_output=True, timeout=self.timeout)
            except (OSError, subprocess.TimeoutExpired) as e:
                why = "{}: {}".format(exe, e)
            else:
                if r.returncode == 0:
                    lines = r.stdout.decode("utf-8", "surrogateescape").replace("\r", "").split("\n")
                    if lines and lines[-1] == "":
                        lines.pop()
                    return lines
                why = "{} {} exited {}".format(exe, " ".join(args[:1]), r.returncode)
            with self.lock:
                self.failures.append(why)
        with self.lock:
            self.lost += 1
        return None

    def load(self, probes=()):
        """Ask cygpath once for the MSYS spelling of the folders probes names (str or bytes;
        drive paths only count), of the temp folder and of the Git root, and of each one's
        drive root. Later calls do nothing."""
        with self._load_lock:
            if self.prefixes is not None:
                return
            want = [tempfile.gettempdir(), os.environ.get("TEMP") or "", os.environ.get("TMP") or "",
                    self.git_root() or ""] + [os.fsdecode(p) for p in probes]
            dirs, risky = [], []
            for i, p in enumerate(want):
                w = w_path_1(p.replace("\\", "/") if re.match(r"^[A-Za-z]:", p) else p).rstrip("/")
                if not re.match(r"^[A-Z]:/.", w):
                    continue
                if i < 4:
                    risky.append(w)
                if w.lower() not in [d.lower() for d in dirs]:
                    dirs.append(w)
            roots = sorted({d[:1].upper() + ":/" for d in dirs})
            lines = self.ask("cygpath.exe", ["-u"] + dirs + roots) if dirs else []
            pre, drives = [], {}
            if not dirs:
                self.loaded = True      # nothing under a drive to ask about
            elif lines is not None and len(lines) == len(dirs) + len(roots):
                self.loaded = True
                for d, s in zip(dirs, lines):
                    if s.startswith("/"):
                        pre.append((d, s.rstrip("/") or "/"))
                for r, s in zip(roots, lines[len(dirs):]):
                    if s.startswith("/"):
                        drives[r[0].lower()] = s.rstrip("/")
            elif lines is not None:
                with self.lock:
                    self.failures.append("{} -u answered {} lines for {} paths".format(self.cygpath, len(lines),
                                                                                       len(dirs) + len(roots)))
                    self.lost += 1
            pre.sort(key=lambda x: -len(x[0]))
            self.drives = drives
            self.risky_dirs = risky
            self.prefixes = pre

    def spell_one(self, w):
        """The MSYS spelling (str) of the W-PATH-1 drive path w."""
        for p, s in self.prefixes or ():
            if _under(w, p):
                rest = w[len(p):]
                return (s.rstrip("/") + rest) if rest else s
        return self.drives.get(w[0].lower(), "/" + w[0].lower()) + w[2:]

    def spell(self, paths, count=False):
        """{path: its MSYS spelling} (bytes) for the Windows drive paths in paths (bytes). count:
        paths are one record's values (the replay asks so once per record), counted for the
        NOTE when cygpath gave no prefixes; other asks for the same record are not."""
        self.load()
        out, fell, risky = {}, False, False
        for p in dict.fromkeys(paths):
            if not DRIVE_PATH.match(p):
                continue
            w = w_path_1(p.decode("utf-8", "surrogateescape"))
            out[p] = self.spell_one(w).encode("utf-8", "surrogateescape")
            if not self.loaded:
                fell = True
                risky = risky or any(_under(w, d) for d in self.risky_dirs)
        if fell and count:
            with self.lock:
                self.fallback += 1
                self.risky += risky
        return out

    def dev_of(self, st_dev, path):
        """The device number the MSYS runtime's stat gives the volume of path (a file there),
        whose Python st_dev is st_dev: asked once per volume; st_dev itself when stat fails (the
        NOTE then names that volume: the run's dev:ino rows are not the helper's numbering)."""
        with self.lock:
            if st_dev in self.devs:
                return self.devs[st_dev]
        lines = self.ask("stat.exe", ["-c", "%d", w_path_1(os.fsdecode(path))])
        ok = bool(lines) and lines[0].strip().isdigit()
        with self.lock:
            if st_dev not in self.devs and not ok:
                self.dev_failed.append(w_path_1(os.fsdecode(path)))
            return self.devs.setdefault(st_dev, int(lines[0]) if ok else st_dev)

    def mounts(self):
        """The runtime's mount table (parse_mounts of `mount`, the tool and the lines the kit's
        facts record), asked once; [] when mount.exe does not answer (the failure is kept). The
        table belongs to the first MSYS process alive for the user, so it is read when first
        needed, after the helper calls it maps the paths of, never copied from an earlier run."""
        with self.lock:
            if self._mounts is not None:
                return self._mounts
        lines = self.ask("mount.exe", [])
        with self.lock:
            if self._mounts is None:
                self._mounts = parse_mounts(lines or [])
                if lines is None:    # why mount.exe gave no table, for a line that maps nothing
                    self.mounts_failed = self.failures[-1] if self.failures else "no answer"
            return self._mounts

    def windows_path(self, p):
        """The Windows path (W-PATH-1) the runtime means by the POSIX path p (msys_windows_path
        over mounts()), or None."""
        return msys_windows_path(p, self.mounts())

    def uid(self):
        """The user's MSYS uid (`id -u`), or None when it cannot be read."""
        with self.lock:
            if self._uid_asked:
                return self._uid
        lines = self.ask("id.exe", ["-u"])
        with self.lock:
            self._uid_asked = True
            self._uid = int(lines[0]) if lines and lines[0].strip().isdigit() else None
            return self._uid

    def note(self):
        """The run's NOTE about the MSYS calls that failed or answered nothing usable, or None."""
        n = len(self.failures)
        bits = ["{} attempt{} of an MSYS call failed, {} call{} after their retry too (last: {})".format(
            n, "" if n == 1 else "s", self.lost, "" if self.lost == 1 else "s", self.failures[-1])] if n else []
        if not self.loaded and self.prefixes is not None:
            bits.append("cygpath gave no mount prefixes, so {} record{} spelt their path values in the /<drive>/ form "
                        "only, {} of them a value under the temp folder or the Git root, which the runtime spells "
                        "otherwise (/tmp/..., /...)".format(self.fallback, "" if self.fallback == 1 else "s", self.risky))
        if self.dev_failed:
            bits.append("the runtime's device number of {} volume{} could not be read (stat -c %d on {}), so a dev:ino "
                        "there is Python's numbering, not the helper's: this run's dev:ino rows are not evidence".format(
                            len(self.dev_failed), "" if len(self.dev_failed) == 1 else "s", ", ".join(self.dev_failed)))
        if self._uid_asked and self._uid is None:
            bits.append("the MSYS uid could not be read (id -u), so $CCTMP has no value and a record that names it is N/A")
        return "NOTE: " + "; ".join(bits) if bits else None


# --- pid 1 (STORE_TEST_CLAUDE_PID=1:$LSTART1) ------------------------------------------------

SEAM = "STORE_TEST_CLAUDE_PID"


def reads_pid1(rec, blobs=None):
    """The record's call reads pid 1: its STORE_TEST_CLAUDE_PID seam names pid 1 as Claude
    Code's process (`1:<start>`, whatever the start text: 95 d4 records `1:$LSTART1`, 5 a fixed
    text), or (blobs given) what the replay writes for the call names pid 1 where swap_pid
    writes a process id (the pre-state's session and lock files, `"pid":1`, by-pid/1-<start>
    names, link targets, the stdin) or uses $LSTART1, pid 1's start text (env, argv, pre-state,
    stdin): 29 d4 records under another seam (AT-ST-05/06, HT-IN-01, HT-PI-01, HT-JV-02 to 05,
    AT-TX, AT-PR-RA, AT-P5-05, AT-M5-04). The helper then checks that pid 1 runs (identity.pm
    alive: kill 0) and reads its start (start_time), which on unix is init's and on Windows
    names no process."""
    v = (rec.get("env") or {}).get(SEAM)
    if v is None:
        v = (rec.get("seams") or {}).get(SEAM)
    if v is not None and _text(v).startswith("1:"):
        return True
    if blobs is None:
        return False
    lst = b"$LSTART1"
    if any(lst in callrec.bs_decode(x) for x in list((rec.get("env") or {}).values()) + list(rec.get("call") or [])):
        return True
    return any(lst in t or swap_pid(t, 1, 2) != t for t in _inputs(rec, blobs))


def _texts(blobs, e):
    if e and e.get("sha") and blobs.has(e["sha"]):
        data = blobs.get(e["sha"])
        if b"\0" not in data:
            return [data]
    return []


def _entries(entries, blobs):
    """Each entry's path, its link target and a text file's bytes (placeholder text)."""
    for e in entries or []:
        yield callrec.bs_decode(e["path"])
        if e.get("kind") == "link" and e.get("target") is not None:
            yield callrec.bs_decode(e["target"])
        if e.get("kind") == "file":
            yield from _texts(blobs, e)


def _inputs(rec, blobs):
    """What the replay writes for the call and swap_pid rewrites: the pre-state and the stdin."""
    yield from _entries(rec.get("pre"), blobs)
    yield from _texts(blobs, rec.get("stdin"))


def holds_pid(rec, blobs, pid):
    """Whether the record already names process id pid where swap_pid writes one, in what the
    replay writes (pre-state, stdin) or what the call left (stdout, stderr, post-state): pid 1's
    stand-in must not have that pid, or the swap gives Claude Code's pid to a recorded writer
    and the swap back turns the writer's pid into 1."""
    texts = list(_inputs(rec, blobs)) + _texts(blobs, rec.get("stdout")) + _texts(blobs, rec.get("stderr"))
    texts += list(_entries((rec.get("post") or {}).get("changed"), blobs))
    return any(swap_pid(t, pid, 0) != t for t in texts)

def swap_pid(b, old, new):
    """b (bytes: file contents or a path) with process id old written as new where the helper
    and the cases store a process id: a JSON pid member (`"pid": 1`, `"cc_pid":1`), a line
    that starts with `pid: 1` (`claude_pid: 1`, `pid: 1 session ...`; not a mid-line `{ pid: 1`,
    which is source text such as the plugin's TypeScript tests), a `pid:1:<start>` key and a
    by-pid/<pid>-<start> name. Other numbers stay as they are."""
    o, n = str(old).encode(), str(new).encode()
    if o not in b:
        return b
    b = re.sub(rb'("(?:pid|[A-Za-z0-9]+_pid)"\s*:\s*)' + o + rb'(?![\d.eE])', lambda m: m.group(1) + n, b)
    b = re.sub(rb'(?m)^([ \t]*[a-z_]*pid: )' + o + rb'(?![0-9])', lambda m: m.group(1) + n, b)
    b = re.sub(rb'((?<![A-Za-z0-9_])pid:)' + o + rb'(?=:)', lambda m: m.group(1) + n, b)
    return re.sub(rb'((?:^|[\\/])by-pid[\\/])' + o + rb'(?=-[0-9])', lambda m: m.group(1) + n, b)


def lstart_text(epoch, tz):
    """`ps -o lstart` text of epoch seconds (single spaces, as the replay and identity.pm read
    it: `Wed Oct 28 15:20:00 2026`) in the zone tz (a TZ value); this process's zone when tz is
    unset or not a zone this machine knows."""
    import normalize
    off = normalize.zone_offset(tz, epoch) if tz else None
    t = time.gmtime(epoch + off) if off is not None else time.localtime(epoch)
    return "{} {} {} {}".format(time.strftime("%a %b", t), t.tm_mday, time.strftime("%H:%M:%S", t), t.tm_year)


def process_start(pid):
    """pid's start in epoch seconds from the OS on Windows (GetProcessTimes' creation time,
    what a native helper's lstart reads there), else None (and on any failure)."""
    if os.name != "nt":
        return None
    try:
        import ctypes
        from ctypes import wintypes
        k = ctypes.WinDLL("kernel32", use_last_error=True)
        k.OpenProcess.restype = wintypes.HANDLE
        k.OpenProcess.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
        ft = ctypes.POINTER(wintypes.FILETIME)
        k.GetProcessTimes.argtypes = (wintypes.HANDLE, ft, ft, ft, ft)
        k.GetProcessTimes.restype = wintypes.BOOL
        k.CloseHandle.argtypes = (wintypes.HANDLE,)
        h = k.OpenProcess(0x1000, False, pid)      # PROCESS_QUERY_LIMITED_INFORMATION
        if not h:
            return None
        try:
            t = [wintypes.FILETIME() for _ in range(4)]
            if not k.GetProcessTimes(h, *[ctypes.byref(x) for x in t]):
                return None
            ticks = (t[0].dwHighDateTime << 32) | t[0].dwLowDateTime
            return (ticks - 116444736000000000) // 10 ** 7
        finally:
            k.CloseHandle(h)
    except (OSError, AttributeError, ValueError):
        return None


def _msys_out(msys_dir, exe, args, timeout):
    """(stdout text of the MSYS program exe in msys_dir run with args, None) or (None, why)."""
    path = os.path.join(msys_dir, exe + ".exe" if os.name == "nt" else exe)
    what = " ".join([exe] + args)
    try:
        r = subprocess.run([path] + args, capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return None, "{} timed out after {} s".format(what, timeout)
    except OSError as e:
        return None, "cannot start {}: {}".format(path, e)
    if r.returncode != 0:
        return None, "{} exited {}".format(what, r.returncode)
    return r.stdout.decode("utf-8", "surrogateescape"), None


# /proc/<pid>/stat (proc(5)): 1 pid, 2 (comm: may hold spaces and parentheses, so the match ends
# at the last `)`), 3 state, 4 ppid, 5-21, 22 starttime: identity.pm's _proc_stat
PROC_STAT = re.compile(r"\A\d+ \((.*)\) (\S) (\d+)(?: \S+){17} (\d+)", re.S)


def msys_proc_start(msys_dir, pid, timeout=10):
    """(start, None) or (None, why): the MSYS process pid's start in epoch seconds as the Perl
    helper under that runtime reads it (identity.pm's _read_start on MSYS): btime from
    /proc/stat plus /proc/<pid>/stat's field 22 (clock ticks since boot) // CLK_TCK, each
    read with the runtime's own programs in msys_dir (Git's usr/bin: cat, getconf). That
    clock is not the launcher's GetProcessTimes (process_start): the two may name different
    seconds."""
    if not msys_dir:
        return None, "no MSYS runtime folder"
    raw, why = _msys_out(msys_dir, "cat", ["/proc/{}/stat".format(pid)], timeout)
    if why:
        return None, why
    m = PROC_STAT.match(raw)
    if not m:
        return None, "/proc/{}/stat has no field 22 ({!r})".format(pid, raw[:60])
    raw, why = _msys_out(msys_dir, "cat", ["/proc/stat"], timeout)
    if why:
        return None, why
    b = re.search(r"(?m)^btime (\d+)", raw)
    if not b:
        return None, "/proc/stat has no btime line"
    raw, why = _msys_out(msys_dir, "getconf", ["CLK_TCK"], timeout)
    if why:
        return None, why
    hz = raw.strip()
    if not hz.isdigit() or int(hz) == 0:
        return None, "getconf CLK_TCK gave {!r}".format(hz[:20])
    return int(b.group(1)) + int(m.group(4)) // int(hz), None


def _utc(epoch):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(epoch)) if epoch is not None else "none"


LSTART_TEXT = re.compile(r"\A[A-Z][a-z]{2} [A-Z][a-z]{2} +\d{1,2} \d{2}:\d{2}:\d{2} \d{4}\Z")


def msys_ps_lstart(msys_dir, pid, timeout=30):
    """Whether the MSYS runtime in msys_dir (Git's usr/bin) reads a start time through `ps -o
    lstart=`, as the Perl helper under it does (identity.pm's start_time; run.pl's ps_lstart,
    needs token ps-lstart): its own ps.exe, asked for pid (the runner's MSYS stand-in) with
    TZ=UTC, exits 0 and prints a `ps -o lstart` text. P-W7: Git for Windows' ps
    exits 1 with "unknown option -- o". False when there is no such ps, it fails or times out
    (once more on a timeout)."""
    if not msys_dir:
        return False
    exe = os.path.join(msys_dir, "ps.exe" if os.name == "nt" else "ps")
    if not os.path.isfile(exe):
        return False
    for _ in range(2):
        try:
            r = subprocess.run([exe, "-o", "lstart=", "-p", str(pid)], capture_output=True, timeout=timeout,
                               env=dict(os.environ, TZ="UTC"))
        except subprocess.TimeoutExpired:
            continue
        except OSError:
            return False
        return r.returncode == 0 and bool(LSTART_TEXT.match(" ".join(r.stdout.decode("utf-8", "replace").split())))
    return False


def stand_in_argv(helper, windows):
    """(argv, reads_pid) for pid 1's stand-in: under Git Bash's MSYS runtime (msys_helper: on
    Windows a cmd= helper run by an MSYS program) an MSYS bash, the helper's own bash.exe or
    sh.exe or the bash.exe beside its MSYS program, that prints its own pid (the MSYS pid, which
    MSYS Perl's kill sees; its Windows pid differs) and waits; else a Python child (pid: its
    process id, the Windows one there), which waits for its stdin to close. Either ends when the
    replay closes its stdin or ends itself."""
    if msys_helper(helper, windows):
        prog = [w for w in helper[4:].split(" ") if w][0]
        bash = prog if _base(prog) in ("bash", "sh") else os.path.join(msys_bin(prog), "bash.exe")
        return [bash, "-c", "echo $$; read -r _ || :"], True
    return [sys.executable, "-c", "import sys; sys.stdin.buffer.read()"], False


def _read_line(f, timeout):
    """(f's next line or None when none came within timeout seconds, the reader thread): a
    pipe has no read timeout on Windows."""
    box = []
    t = threading.Thread(target=lambda: box.append(f.readline()), daemon=True)
    t.start()
    t.join(timeout)
    return (box[0] if box else None), t


class PidStandIn:
    """A live process that stands in for pid 1 (begin(), then pid, start, text(tz); stop()). With
    group, it starts in a session of its own (unix), so it leads its own process group as a
    detached process the helper started does (a live pid record's stand-in: kill -TERM -pid)."""

    def __init__(self, argv, reads_pid, timeout=30, group=False):
        self.argv, self.reads_pid, self.timeout, self.group = argv, reads_pid, timeout, group
        self.proc = self.pid = self.start = None
        # where start came from: "proc" (an MSYS stand-in's /proc start, which the MSYS helper
        # reads), "launcher" (GetProcessTimes of the process this run started) or "clock" (the
        # second before it started); the launcher's start and the /proc one (None when not
        # read) and why the /proc one could not be read, for the run's NOTE (Pid1.diag); and
        # the /proc start read again at stop (reread: proc_again, or again_why)
        self.start_from = self.launcher_start = self.proc_start = self.proc_why = None
        self.proc_again = self.again_why = None

    def begin(self):
        """Start it; returns None, or why it could not start. The pid line of an MSYS stand-in
        is waited for at most timeout seconds (a bash that never prints one, such as WSL's
        System32 bash.exe or a stuck runtime, gives a reason instead of a hang)."""
        t0 = int(time.time())
        try:
            self.proc = subprocess.Popen(self.argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                         stderr=subprocess.DEVNULL, start_new_session=self.group and os.name != "nt")
        except OSError as e:
            return "cannot start {}: {}".format(self.argv[0], e)
        if self.reads_pid:
            line, reader = _read_line(self.proc.stdout, self.timeout)
            if line is None:
                out = self.proc.stdout
                self.stop(read_out=False)
                # it has ended: the reader got end of file, and the pipe can be closed (were
                # it still reading, close would wait for it)
                reader.join(5)
                if not reader.is_alive():
                    out.close()
                return "{} printed no pid within {} s".format(self.argv[0], self.timeout)
            line = line.strip()
            if not line.isdigit():
                self.stop()
                return "{} printed no pid ({!r})".format(self.argv[0], line[:40])
            self.pid = int(line)
        else:
            self.pid = self.proc.pid
        if self.pid < 2 or self.proc.poll() is not None:
            self.stop()
            return "the stand-in for pid 1 ended at once"
        # its start as the helper will read it: an MSYS stand-in's from its runtime's /proc
        # (btime + field 22 // CLK_TCK: the MSYS Perl helper's clock, which may name another
        # second than the launcher's GetProcessTimes); else, and when /proc cannot be read, as
        # the OS keeps it (Windows: GetProcessTimes, which a native helper reads), else the
        # second it was started
        self.launcher_start = process_start(self.proc.pid)
        if self.reads_pid:
            self.proc_start, self.proc_why = msys_proc_start(msys_bin(self.argv[0]), self.pid,
                                                             min(self.timeout, 10))
        if self.proc_start is not None:
            self.start, self.start_from = self.proc_start, "proc"
        elif self.launcher_start:
            self.start, self.start_from = self.launcher_start, "launcher"
        else:
            self.start, self.start_from = t0, "clock"
        return None

    def reread(self):
        """Read an MSYS stand-in's /proc start once more, while it still runs (stop does, unless
        told not to): proc_again, or why not (again_why). The helper reads that entry during the
        run, so a start that moved (a btime that is not stable) shows in the run's NOTE beside
        the one $LSTART1 carries. Once only; nothing for a native stand-in."""
        if not self.reads_pid or self.start_from is None or self.proc_again is not None or self.again_why:
            return
        if self.proc is None or self.proc.poll() is not None:
            self.again_why = "it had ended before the run stopped it"
            return
        self.proc_again, self.again_why = msys_proc_start(msys_bin(self.argv[0]), self.pid, min(self.timeout, 10))

    def diag(self):
        """What the run's NOTE says of its start: the MSYS pid, the /proc start, the launcher's,
        which one it uses (with why /proc could not be read) and the /proc start read again at
        stop (unchanged, moved, or why it was not read)."""
        bits = ["MSYS pid {}".format(self.pid) if self.reads_pid else "pid {}".format(self.pid)]
        if self.reads_pid:
            bits.append("/proc start {}".format(_utc(self.proc_start)))
        bits.append("launcher start {}".format(_utc(self.launcher_start)))
        if self.proc_start is not None and self.launcher_start:
            bits.append("{:+d} s".format(self.launcher_start - self.proc_start))
        src = {"proc": "/proc", "launcher": "the launcher's", "clock": "the second it began"}[self.start_from]
        bits.append("uses {}".format(src) + (" (/proc not read: {})".format(self.proc_why)
                                             if self.reads_pid and self.proc_why else ""))
        again = self.proc_again
        if again is None and self.again_why:
            bits.append("/proc at stop not read: {}".format(self.again_why))
        elif again is not None and self.proc_start is None:
            bits.append("/proc at stop {}".format(_utc(again)))
        elif again is not None and again == self.proc_start:
            bits.append("/proc at stop unchanged")
        elif again is not None:
            bits.append("/proc at stop moved to {} ({:+d} s)".format(_utc(again), again - self.proc_start))
        return ", ".join(bits)

    def text(self, tz):
        """Its start as `ps -o lstart` prints it in the zone tz: from ps where there is one (as
        the recording took $LSTART1), else from its start (Windows)."""
        if os.name != "nt" and not self.reads_pid:
            try:
                env = dict(os.environ, LC_ALL="C")
                if tz:
                    env["TZ"] = tz
                r = subprocess.run(["ps", "-o", "lstart=", "-p", str(self.pid)], capture_output=True, text=True,
                                   env=env, timeout=10)
                v = " ".join(r.stdout.split())
                if r.returncode == 0 and v:
                    return v
            except (OSError, subprocess.TimeoutExpired):
                pass
        return lstart_text(self.start, tz)

    def stop(self, read_out=True, reread=True):
        """End it: close its stdin (it ends on that), else kill it after 5 s. read_out false:
        its stdout is left open (a reader thread may still be in it; closing would wait on it).
        reread false: an MSYS stand-in's /proc start is not read again first (one refused
        unused, which no record read)."""
        if reread:
            self.reread()
        p, self.proc = self.proc, None
        if p is None:
            return
        try:
            p.stdin.close()
        except OSError:
            pass
        try:
            p.wait(timeout=5)
        except subprocess.TimeoutExpired:
            p.kill()
            p.wait()
        if p.stdout and read_out:
            p.stdout.close()


class Pid1:
    """pid 1's stand-in for one replayer, started on first use (thread-safe) and kept for the
    run; spare() starts one more for a record that already holds its pid."""

    def __init__(self, helper, windows, clash=None):
        """clash(standin): true when a new stand-in's start text is one the replay already fills
        in for another process ($RUNNER_LSTART, this process's, when both began in one second:
        the encoder could not tell $LSTART1 from it); one more is then started a second later."""
        self.helper, self.windows, self.clash = helper, windows, clash
        self.lock = threading.Lock()
        self.standin = None
        self.why = None
        # the stand-ins started, for diag: how many, whether any is an MSYS one, how many were
        # refused unused (a clash; a pid the record holds), the spares records used, and how
        # many fell back from /proc (with the last one)
        self._diag_lock = threading.Lock()
        self.last_fallback = None
        self.started = self.fallbacks = self.refused_clash = self.refused_pid = 0
        self.msys_started = False
        self.spares = []

    def _start(self, tries=3):
        """(a started PidStandIn, None) or (None, why)."""
        for _ in range(tries):
            s = PidStandIn(*stand_in_argv(self.helper, self.windows))
            why = s.begin()
            if why:
                return None, why
            with self._diag_lock:
                self.started += 1
                self.msys_started = self.msys_started or s.reads_pid
                if s.reads_pid and s.start_from != "proc":
                    self.fallbacks += 1
                    self.last_fallback = s
            if self.clash is None or not self.clash(s):
                return s, None
            with self._diag_lock:
                self.refused_clash += 1
            time.sleep(1.05)
            s.stop(reread=False)
        return None, "its start text was this process's ($RUNNER_LSTART's) {} times in a row".format(tries)

    def get(self):
        """(PidStandIn, None) or (None, why it cannot start)."""
        with self.lock:
            if self.standin is None and self.why is None:
                self.standin, self.why = self._start()
            return self.standin, self.why

    def spare(self, ok, tries=4):
        """(a new stand-in whose pid ok(pid) accepts, None) or (None, why): for one record, which
        stops it when done. The ones ok refuses live until a fitting one has started, so the OS
        does not give the next one the same pid."""
        refused = []
        try:
            for _ in range(tries):
                s, why = self._start()
                if why:
                    return None, why
                if ok(s.pid):
                    with self._diag_lock:
                        self.spares.append(s)
                    return s, None
                refused.append(s)
            return None, "{} stand-ins in a row had a pid the record already holds ({})".format(
                tries, ", ".join(str(s.pid) for s in refused))
        finally:
            with self._diag_lock:
                self.refused_pid += len(refused)
            for s in refused:
                s.stop(reread=False)

    SPARES_SHOWN = 8

    def diag(self):
        """Its stand-ins' starts for the run's NOTE (None when none started): the one in use
        (get's, whose start $LSTART1 carries: PidStandIn.diag), how many were refused and
        stopped unused, each spare a record used (its starts too; the first SPARES_SHOWN), and
        how many of all fell back from /proc (the last one's diag when not shown already)."""
        with self._diag_lock:
            if not self.started:
                return None
            used = self.standin
            out = [used.diag() if used is not None else
                   "none in use ({})".format(self.why or "none asked for")]
            refused = [t.format(n) for t, n in (("{} for a start text that was $RUNNER_LSTART's", self.refused_clash),
                                                ("{} for a pid the record held", self.refused_pid)) if n]
            if refused:
                out.append("refused and stopped unused: " + ", ".join(refused))
            shown = self.spares[:self.SPARES_SHOWN]
            if shown:
                more = len(self.spares) - len(shown)
                out.append("{} spare{} for records that hold its pid: {}{}".format(
                    len(self.spares), "" if len(self.spares) == 1 else "s",
                    "; ".join("[{}]".format(s.diag()) for s in shown),
                    " and {} more".format(more) if more else ""))
            if self.fallbacks:
                lf = self.last_fallback
                out.append("{} of {} started fell back from /proc{}".format(
                    self.fallbacks, self.started,
                    "" if lf is used or any(lf is s for s in shown) else " (last: {})".format(lf.diag())))
            return "; ".join(out)

    def close(self):
        with self.lock:
            if self.standin is not None:
                self.standin.stop()


def stand_in_note(pid1s):
    """The run's one NOTE on its MSYS stand-ins' start times, or None when none is an MSYS one:
    pid1s is [(whose, Pid1 or None)]. It names each one's MSYS pid, its /proc start (what the
    MSYS helper reads), the launcher's start (GetProcessTimes), which one $LSTART1 or
    $RUNNER_LSTART uses and the /proc start read again at stop, of the stand-in in use and of
    each spare (Pid1.diag), so a record that reads a live owner as ended can be told from a
    clock mismatch or a start that moved. A fallback from /proc (cat or getconf failed) shows
    there too."""
    bits = []
    msys = False
    for whose, p in pid1s:
        d = p.diag() if p is not None else None
        if d:
            bits.append("{}: {}".format(whose, d))
            msys = msys or p.msys_started
    if not msys:
        return None
    return "NOTE: stand-in start times (the MSYS helper reads /proc: btime + field 22 // CLK_TCK): " + " | ".join(bits)


def helper_env(env, helper, plugin, windows, stock=False):
    """env (a dict of str) for one helper call, with what the helper kind and the OS add: a cmd=
    helper's STORE_PLUGIN_ROOT (not for the stock reference, which runs the launcher: the
    launcher sets it itself, and only on the native branch), and on Windows TEMP, TMP and
    USERPROFILE from TMPDIR and HOME."""
    out = dict(env)
    if helper and helper.startswith("cmd=") and not stock and plugin:
        out["STORE_PLUGIN_ROOT"] = w_path_1(plugin) if windows else plugin
    if windows:
        if out.get("TMPDIR"):
            out["TEMP"] = out["TMP"] = win_native(out["TMPDIR"])
        if out.get("HOME"):
            out["USERPROFILE"] = win_native(out["HOME"])
        # the helpers take XDG_STATE_HOME only with a `/` first (util.rs state_home): a user of Git Bash
        # writes `/c/x`, and the launcher is to hand it on so
        x = w_path_1((out.get("XDG_STATE_HOME") or "").replace("\\", "/"))
        if re.match(r"[A-Za-z]:/", x) and helper and helper.startswith("cmd=") and not stock and not msys_helper(helper, windows):
            out["XDG_STATE_HOME"] = cygdrive_spelling(x)
    return out


# the characters of a working folder from which on CreateProcess starts no program there (MAX_PATH less the closing \\ and NUL)
CWD_MAX = 259


def under_tmp(rec):
    """Whether the recorded call had the case runner's own temp folder ($TMP/tmpdir), its $TMP below /tmp."""
    return (rec.get("env") or {}).get("TMPDIR") == "$TMP/tmpdir" and not (rec.get("flags") or {}).get("tmp_in_repo")


def _text(v):
    return callrec.bs_decode(v).decode("utf-8", "surrogateescape")


def _path_parts(rec):
    v = (rec.get("env") or {}).get("PATH")
    return None if v is None else [p for p in _text(v).split(":") if p]


def hides_git(rec):
    """The record's PATH is system folders only, without /usr/bin: the case hides git (on the
    macOS recording host git is only in /usr/bin; a merged-/usr Linux host would still find it
    through /bin, a recording made there is not such a case)."""
    parts = _path_parts(rec)
    return bool(parts is not None and "/usr/bin" not in parts and all(p in SYSTEM_DIRS for p in parts))


def windows_path_rule(rec, git_here=True, msys=False):
    """Why the record's PATH has no Windows form (None: the plain system list, which the step's
    PATH stands for). The recorded value is placeholder text (`$TMP/bin:/usr/bin:...`).
    git_here: this machine's PATH has git; without it (the hidden Git Bash leg) a PATH that hides
    git is what this machine's PATH already is, and applies. msys: the helper runs under Git
    Bash's MSYS runtime (msys_helper), which starts the case's sh scripts and has a PATH form for
    a case that hides git (msys_call_path): for it only a PATH naming another folder has no
    Windows form; the stub and hidden-PATH rules are a native helper's."""
    parts = _path_parts(rec)
    if parts is None:
        return None
    stubs = [p for p in parts if p.startswith("$")]
    if stubs and not msys:
        return "its PATH puts the case's own programs first ({}: sh scripts, which a Windows helper does not " \
               "start), so it has no Windows form".format(", ".join(stubs))
    other = [p for p in parts if p not in SYSTEM_DIRS and not p.startswith("$")]
    if other:
        return "its PATH names {}, which has no Windows form".format(", ".join(other))
    if "/usr/bin" not in parts and not msys and not (not git_here and hides_git(rec)):
        return "its PATH ({}) leaves out /usr/bin, where git and the other programs are (the case hides them), " \
               "which has no Windows form".format(":".join(parts) or "empty")
    return None


def msys_call_path(rec, decode, here, msys_dir):
    """The PATH (Windows form, `;`-separated, which the MSYS runtime turns into its own) an MSYS
    helper's call gets on Windows: the case's own program folders first, as recorded (decode:
    placeholder text -> the folder), then this machine's PATH (here) when the recorded PATH has
    /usr/bin, else the runtime's own folder msys_dir alone (Git's usr/bin: sh, perl and the
    other programs, no git), which is what a case that hides git gets (its PATH is system
    folders without /usr/bin, where the recording host's git is). A record with no PATH gets
    here. Git's bin/bash.exe and bin/sh.exe launchers put <git>/mingw64/bin (git.exe) and
    <git>/usr/bin in front of the PATH they get [I: Git for Windows' git-wrapper], so this is
    only what the launcher starts from: msys_path_word sets it again after the launcher."""
    parts = _path_parts(rec)
    if parts is None:
        return here
    stubs = [win_native(decode(p)) for p in parts if p.startswith("$")]
    tail = here if "/usr/bin" in parts else (win_native(msys_dir) if msys_dir else here)
    return ";".join(stubs + ([tail] if tail else []))


def cygdrive_spelling(w):
    """The MSYS spelling of a W-PATH-1 drive path when no Git install answers: `/c/...` (Git's
    cygdrive prefix is `/`); any other text as it is."""
    w = w_path_1(w)
    return "/" + w[0].lower() + w[2:] if re.match(r"^[A-Z]:/", w) else w


def msys_path_word(rec, decode, msys_dir, spell=cygdrive_spelling):
    """The PATH word (the first word of msys_argv's file) that makes an MSYS helper's call see
    the PATH its case set, after Git's launcher has put its own folders (mingw64/bin, which
    holds git.exe, and usr/bin) first: `+<folders>` puts the case's own program folders (each
    in MSYS spelling: spell, a W-PATH-1 path -> its MSYS form) in front of the PATH the launcher
    left, which stands for the recorded system folders as it does for every other record;
    `=<folder>` makes the runtime's own folder (Git's usr/bin, no git) the whole PATH for a case
    that hides git; "" leaves the PATH as the launcher made it (no case PATH, or one without
    either). None when the case needs one and msys_dir is unknown (no runtime folder to name)."""
    parts = _path_parts(rec)
    if parts is None:
        return ""
    stubs = [spell(w_path_1(decode(p))) for p in parts if p.startswith("$")]
    if "/usr/bin" not in parts:
        if not msys_dir:
            return None
        return "=" + ":".join(stubs + [spell(w_path_1(msys_dir))])
    return "+" + ":".join(stubs) if stubs else ""


def _rel(path_text):
    """A pre-state path below its placeholder root: `$TMP/a/b` -> `a/b`."""
    parts = path_text.split("/")
    if parts and parts[0].startswith("$"):
        parts = parts[1:]
    return "/".join(parts)


def _mode(e):
    try:
        return int(e.get("mode"), 8)
    except (TypeError, ValueError):
        return None


def windows_state_rule(rec):
    """Why the record's pre-state cannot be made on Windows (None: it can): a symbolic link, a
    FIFO, a name Windows refuses (W-FS-5: < > : " | ? * \\, control characters, a trailing dot
    or space, CON, PRN, AUX, NUL, COM1-9, LPT1-9), or a mode Windows does not enforce: a folder
    without its owner's write bit (os.chmod sets the folder's read-only attribute, and Windows
    still creates files in it; the cases make one to provoke a failed write) or an entry without
    its owner's read bit (the attribute never makes anything unreadable). A deny ACL could make
    either; the replay does not set ACLs (tests/golden/FORMAT.md)."""
    for e in rec.get("pre") or []:
        p = _text(e["path"])
        if e.get("kind") == "link":
            return "its pre-state holds a symbolic link ({}): Windows makes one only with Developer Mode or " \
                   "admin rights".format(p)
        if e.get("kind") == "other":
            return "its pre-state holds a {} ({}): Windows has none".format(e.get("other") or "FIFO", p)
        m = _mode(e)
        if m is not None and e.get("kind") in ("dir", "file"):
            if e["kind"] == "dir" and not m & stat.S_IWUSR:
                return "its pre-state holds a folder without its owner's write bit ({} {}): Windows does not enforce " \
                       "a folder's read-only attribute".format(p, e["mode"])
            if not m & stat.S_IRUSR:
                return "its pre-state holds a {} without its owner's read bit ({} {}): Windows has no such " \
                       "mode".format("folder" if e["kind"] == "dir" else "file", p, e["mode"])
        rel = _rel(p)
        why = callrec.windows_path_problem(rel) if rel else None
        if why:
            return "its pre-state holds a name Windows refuses (W-FS-5): {}: {}".format(p, why)
    return None


def _lines(blobs, e, line):
    if not e or not e.get("sha") or not blobs.has(e["sha"]):
        return 0
    return blobs.get(e["sha"]).split(b"\n").count(line)


def trace_gained(rec, blobs, line):
    """Whether the call's test trace (STORE_TEST_TRACE, which every golden call sets) gained a
    `line` line; None when the record has no trace (a session record)."""
    trace = (rec.get("env") or {}).get("STORE_TEST_TRACE")
    if trace is None:
        return None
    key = callrec.bs_decode(trace)
    pre = next((e for e in rec.get("pre") or [] if callrec.bs_decode(e["path"]) == key), None)
    post = next((e for e in (rec.get("post") or {}).get("changed") or [] if callrec.bs_decode(e["path"]) == key), None)
    return post is not None and _lines(blobs, post, line) > _lines(blobs, pre, line)


def _exports_identities(call, env):
    """The call builds the export identity list with git: `report` (the support bundle) or
    `watch report --export`, unless STORE_TEST_MODE=1 and STORE_TEST_NO_GIT=1 (watch/export.pm
    identity_list, watch/report.pm report_cli)."""
    if _text(env.get("STORE_TEST_MODE", "")) == "1" and _text(env.get("STORE_TEST_NO_GIT", "")) == "1":
        return False
    return call[:1] == ["report"] or (call[:2] == ["watch", "report"] and "--export" in call[2:])


def runs_git(rec, blobs):
    """Whether the recorded call ran git. The helper writes a `git` line to its test trace
    before each git run (lib/git.pm cmd, the skills runner's trace => 'git'): the trace file
    gained one. Also a call that builds the export identity list (`report`, `watch report
    --export`) whose pre-state holds a repository (a `.git` folder, or a worktree's `.git` file):
    the list runs `git -C <root> remote -v` for each repo_roots root (watch/export.pm), which
    writes no trace line. A record with no trace (a session record) runs git when its pre-state
    holds a repository."""
    env = rec.get("env") or {}
    has_repo = any(e.get("kind") in ("dir", "file") and _text(e["path"]).endswith("/.git") for e in rec.get("pre") or [])
    call = [_text(a) for a in rec.get("call") or []]
    if has_repo and _exports_identities(call, env):
        return True
    gained = trace_gained(rec, blobs, b"git")
    return has_repo if gained is None else gained


QUEUE_CMD = re.compile(rb'"queue_cmd"\s*:\s*"((?:[^"\\]|\\.)*)"')


def queue_cmds(rec, blobs, settings_only=False):
    """The queue_cmd values the pre-state's settings files set (placeholder text, `$TMP/bin/q`);
    settings_only: only Claude Code's settings files (claude_code_file), where the user
    configures it, not the helper's stage records that copied an earlier one."""
    out = []
    for e in rec.get("pre") or []:
        if e.get("kind") != "file" or not e.get("sha") or not blobs.has(e["sha"]):
            continue
        if settings_only and not claude_code_file(_text(e["path"])):
            continue
        for m in QUEUE_CMD.finditer(blobs.get(e["sha"])):
            try:
                v = json.loads(b'"' + m.group(1) + b'"')
            except ValueError:
                continue
            if v and v not in out:
                out.append(v)
    return out


def _head(rec, blobs, path_text, fix_root, plugin_root=None):
    """(the first bytes, executable) of the program path_text names: a pre-state file, or a
    $FIX file read from fix_root (the fixture tree the replay gives $FIX) or a $PLUGIN file from
    plugin_root; None when none of them."""
    for e in rec.get("pre") or []:
        if e.get("kind") == "file" and _text(e["path"]) == path_text:
            m = _mode(e)
            data = blobs.get(e["sha"]) if e.get("sha") and blobs.has(e["sha"]) else b""
            return data[:2], m is None or bool(m & stat.S_IXUSR)
    for name, root in (("$FIX/", fix_root), ("$PLUGIN/", plugin_root)):
        if not root or not path_text.startswith(name):
            continue
        rel = path_text[len(name):]
        if all(x not in ("", ".", "..") for x in rel.split("/")):
            p = os.path.join(root, *rel.split("/"))
            try:
                with open(p, "rb") as f:
                    return f.read(2), True   # the recording ran it: executable there
            except OSError:
                return None
    return None


def runs_script(rec, blobs, fix_root=None):
    """The `#!` script the recorded call ran (its placeholder path), or None. The program a call
    runs by its path is the configured queue_cmd (lib/queue.pm call, skills/core.pm: each writes
    a `queue_cmd` trace line first), and smoke's Claude binary (cmd/smoke.pl: --claude or
    CLAUDE_CODE_EXECPATH, which no recorded call runs today: tmp/golden-d3-r1's smoke calls pass
    --skip-cli, so this rule leaves it out); the rest it runs through PATH, which windows_path_rule covers. So: the trace gained a `queue_cmd` line, and an executable queue_cmd the pre-state's settings
    name (a pre-state file, or a $FIX file under fix_root) starts with `#!`."""
    if not trace_gained(rec, blobs, b"queue_cmd"):
        return None
    for v in queue_cmds(rec, blobs):
        h = _head(rec, blobs, v, fix_root)
        if h and h[1] and h[0] == b"#!":
            return v
    return None


def noexec_queue_cmd(rec, blobs):
    """Why the record's pre-state cannot be made on Windows for its queue_cmd (None: it can):
    the queue_cmd its Claude Code settings configure is a pre-state file without its owner's exec bit (the
    cases' deliberately not-executable stubs, 0644 or 0600). Windows keeps no exec bit (os.chmod
    sets only the read-only attribute), and Git Bash's noacl mounts read a `#!` file as
    executable by its content, so the helper would find the stub executable and run it. For a
    native helper this is provisional: what an executable queue_cmd is for the Rust helper on
    Windows is an open W-PROC port decision (the triage's R8); once taken, these records get a
    Windows form or the rule is kept to an MSYS helper, so replay-native compares them."""
    for v in queue_cmds(rec, blobs, settings_only=True):
        for e in rec.get("pre") or []:
            if e.get("kind") == "file" and _text(e["path"]) == v:
                m = _mode(e)
                if m is not None and not m & stat.S_IXUSR:
                    return "its settings configure the queue_cmd {}, a pre-state file without its owner's exec bit " \
                           "({}): Windows keeps no exec bit (Git Bash's noacl mounts read a #! file as executable), " \
                           "so it cannot be made not executable there".format(v, e["mode"])
    return None


# jobs.pm %BUILTIN: a job command's first word that runnable() takes as found without a lookup
JOB_BUILTINS = {"cd", "export", "source", ".", "test", "[", "echo", "exec", "set", "true", "false", ":", "printf",
                "eval", "command", "env"}


def job_first_word(cmd):
    """The program a job command runs as skills::jobs::runnable reads it (jobs.pm): the first
    word after any VAR=value words, its outer quotes stripped; None for a builtin, a path (a word
    with a slash, looked up by itself) or no word."""
    w = [x for x in re.split(r"\s+", cmd) if x != ""]
    while w and re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", w[0]):
        w.pop(0)
    if not w:
        return None
    first = re.sub(r"^['\"]|['\"]$", "", w[0])
    if first in JOB_BUILTINS or "/" in first or not first:
        return None
    return first


def _arg_after(call, flag):
    for i, a in enumerate(call[:-1]):
        if a == flag:
            return call[i + 1]
    return None


def missing_job_program(rec, blobs, path):
    """Why the record does not apply on this machine for a job's program (None: it does): the
    recorded call verified a job (`signal: V7 runnable pass` in its stdout: heal-check prints the
    V7 signal of its --item's job, skills::jobs::verify), the job's command (the pre-state's
    jobs.jsonl row of that task) runs a program by name, the recording host found it (V7
    passed), and this machine's PATH (path: the PATH the call gets; shutil.which, PATHEXT on
    Windows) has none of it: AT-PR-RA-prod-cases' `make test` jobs on a PC whose Git for Windows
    ships no make. That is a difference of the machines, not of the helper. A program the
    case's own program folders hold (a pre-state file in a `$...` folder of the recorded PATH)
    is found there whatever this machine's PATH holds."""
    out = rec.get("stdout") or {}
    if not out.get("sha") or not blobs.has(out["sha"]) or b"signal: V7 runnable pass" not in blobs.get(out["sha"]):
        return None
    item = _arg_after([_text(a) for a in rec.get("call") or []], "--item")
    if item is None:
        return None
    stubs = [p.rstrip("/") for p in _path_parts(rec) or [] if p.startswith("$")]
    own = {_text(e["path"]) for e in rec.get("pre") or [] if e.get("kind") == "file"}
    for e in rec.get("pre") or []:
        if e.get("kind") != "file" or not _text(e["path"]).endswith("/jobs.jsonl") or not e.get("sha") \
                or not blobs.has(e["sha"]):
            continue
        for line in blobs.get(e["sha"]).split(b"\n"):
            try:
                row = json.loads(line.decode("utf-8"))
            except ValueError:
                continue
            if not isinstance(row, dict) or row.get("task_id") != item or not isinstance(row.get("command"), str):
                continue
            prog = job_first_word(row["command"])
            if prog and not any(s + "/" + prog in own for s in stubs) and shutil.which(prog, path=path) is None:
                return "its job {} runs {}, which the recording host had (V7 runnable passed) and this machine's PATH " \
                       "has none of".format(item, prog)
    return None


DIR_OPTION = re.compile(rb'"(handoff_root|log_dir|disposable_root)"\s*:\s*"(\\\\(?:[^"\\]|\\.)*)"')


def root_option(rec, blobs):
    """`<option> <value>` of a pre-state settings.json that gives a folder option a value with a backslash
    first, or None: on unix a name with a backslash in it, below the working folder; on Windows a folder of
    the drive's root, outside all that the replay made, which the home rule never lets a call use."""
    for e in rec.get("pre") or []:
        if e.get("kind") == "file" and _text(e["path"]).endswith("/settings.json"):
            for b in _texts(blobs, e):
                m = DIR_OPTION.search(b)
                if m:
                    return "{} {}".format(m.group(1).decode(), json.loads('"' + m.group(2).decode("utf-8", "replace") + '"'))
    return None


# a path of this many characters or more Git for Windows opens only with core.longpaths, which is off by default
MAX_PATH = 260


def git_too_deep(rec, blobs, cwd, paths):
    """A file of the repository that holds cwd whose path is MAX_PATH characters or longer, when the recorded
    call ran git (None: no such file, or no git run). paths: every file the replay laid out."""
    if not runs_git(rec, blobs):
        return None
    at = os.path.abspath(cwd).replace("\\", "/").rstrip("/")
    files = [os.fsdecode(p).replace("\\", "/") for p in paths]
    while "/" in at:
        own = [p for p in files if p.startswith(at + "/.git/")]
        if own:
            return max((p for p in own if len(p) >= MAX_PATH), key=len, default=None)
        at = at.rpartition("/")[0]
    return None


def windows_rules(rec, blobs, git_here, fix_root=None, msys=False, path=None):
    """Why the record does not apply on Windows (None: it does). git_here: this machine's PATH,
    which the call gets there, has git (false in the hidden Git Bash leg). fix_root: the fixture
    tree the replay gives $FIX (a $FIX queue_cmd is read there). msys: the helper runs under Git
    Bash's MSYS runtime (msys_helper), which starts `#!` scripts: the W-PROC-4 rule (and the
    PATH rules windows_path_rule names) are a native helper's only. path: the PATH the call
    gets (default: this machine's)."""
    why = windows_state_rule(rec) or windows_path_rule(rec, git_here, msys) or noexec_queue_cmd(rec, blobs)
    if why:
        return why
    named = root_option(rec, blobs)
    if named:
        return "its settings name the folder {}: a plain name on unix, and on Windows a folder of the drive's root, outside " \
               "the test's folders".format(named)
    script = None if msys else runs_script(rec, blobs, fix_root)
    if script:
        return "its call runs {}, a #! script (the configured queue_cmd), which CreateProcess cannot start " \
               "(W-PROC-4)".format(script)
    # a record whose PATH hid git ran without git when recorded too, so it holds no git trace
    # line (each git run checks that git is there before it writes one): the hidden leg is its
    # own form. The hides_git test is belt and braces.
    if not git_here and not hides_git(rec) and runs_git(rec, blobs):
        return "its call runs git, and this machine's PATH has none (the hidden Git Bash leg; the recording had git)"
    return missing_job_program(rec, blobs, os.environ.get("PATH", "") if path is None else path)


# --- a native helper -----------------------------------------------------------------------------

# files that only the Perl helper writes: the modules a process loaded (plugin/helper/main.pl)
PERL_ONLY = ("STORE_TEST_INC_OUT", "STORE_TEST_PERL_INC_OUT")
# the cases' stand-ins for Perl under Git Bash: its OS name, drive mount, pid map and /proc
MSYS_SEAMS = ("STORE_TEST_CYGDRIVE", "STORE_TEST_NO_CYGWIN", "STORE_TEST_PROC_ROOT", "STORE_TEST_WINPIDS")
IMPL = b'"impl":"native-win"'
# what prune prints on Windows (skills/prune.pm _not_on_windows, prune.rs not_on_windows)
PRUNE_REFUSED = (b"REFUSED: prune-on-windows\n"
                 b"nothing listed, nothing deleted: prune does not run on Windows yet, where a path has more spellings\n"
                 b"than it can read, so it could delete a file that a handoff cites\n")
# what risk prints on Windows for a command that it finds harmless elsewhere (skills/risk.pm classify)
RISK_ASKS = (b"risk: ask (opaque)\n"
             b"note: on Windows this check cannot read every path yet, so a command that looks harmless asks too\n")
RESTART_LINE = re.compile(rb"(?m)^restart on update: .*(?:\n  (?:install|then start sessions with): .*)*$")
NO_RESTART = b"restart on update: not available on Windows yet"


def native_rules(rec, blobs, fix_root=None, plugin_root=None):
    """Why the record does not apply to a native helper on Windows, beside windows_rules (None: it does).
    plugin_root: the plugin's own folder, where its example queue program lies ($PLUGIN/...)."""
    env = {k: _text(v) for k, v in (rec.get("env") or {}).items()}
    seam = next((s for s in MSYS_SEAMS if env.get(s)), None)
    if env.get("STORE_TEST_OS") in ("msys", "cygwin", "MSWin32"):
        seam = "STORE_TEST_OS=" + env["STORE_TEST_OS"]
    if seam:
        return "its case stands in for Git Bash's Perl ({}), which a native helper does not read".format(seam)
    call = [_text(a) for a in rec.get("call") or []]
    named = call[1:] if call[:1] == ["queue"] else []
    for v in queue_cmds(rec, blobs, settings_only=True) + named:
        h = _head(rec, blobs, v, fix_root, plugin_root)
        if h and h[0] == b"#!":
            return "its queue program {} is a #! script, which CreateProcess cannot start (W-PROC-4)".format(v)
    for t in _inputs(rec, blobs):
        if b"native-win" in t:
            return "it holds a record of a native Windows helper, and the recorded answer is another system's view of it"
    return None


def native_expected(rec, blobs, put, windows):
    """rec as a native helper owes it (the module text); blobs: the record's, put (bytes -> sha) stores a
    changed text. rec itself when nothing changes."""
    env = rec.get("env") or {}
    gone = {callrec.bs_decode(env[k]) for k in PERL_ONLY if env.get(k)}
    post = rec.get("post") or {}
    changed = [e for e in post.get("changed") or [] if callrec.bs_decode(e["path"]) not in gone]
    out = rec.get("stdout")
    if windows:
        changed = [_windows_entry(e, blobs, put) for e in changed]
        if out and out.get("sha") and blobs.has(out["sha"]):
            was = blobs.get(out["sha"])
            now = RESTART_LINE.sub(NO_RESTART, was)
            call = [_text(a) for a in rec.get("call") or []][:1]
            if call == ["prune"] and rec.get("exit") in (0, 3) and \
                    (not was.startswith(b"REFUSED: ") or was.startswith(b"REFUSED: plan-changed")):
                # past its usage and protected-path refusals it does nothing at all there
                trace = env.get("STORE_TEST_TRACE")
                return dict(rec, exit=3, stdout={"sha": put(PRUNE_REFUSED), "raw256": callrec.sha256(PRUNE_REFUSED)},
                            post=dict(post, changed=[e for e in changed if trace and e["path"] == trace], removed=[]))
            if call == ["risk"] and was.startswith(b"risk: none ("):
                now = RISK_ASKS
                changed = [_risk_row_asks(e, blobs, put) for e in changed]
            if now != was:
                out = {"sha": put(now), "raw256": callrec.sha256(now)}
    if out is rec.get("stdout") and changed == (post.get("changed") or []):
        return rec
    return dict(rec, stdout=out, post=dict(post, changed=changed))


def _risk_row_asks(e, blobs, put):
    """The log with the call's own row (the last `risk` one) as the answer that asks has it."""
    if not _text(e["path"]).endswith(".jsonl") or not e.get("sha") or not blobs.has(e["sha"]):
        return e
    was = blobs.get(e["sha"])
    at = was.rfind(b'"ev":"risk"')
    if at < 0:
        return e
    at = was.rfind(b"\n", 0, at) + 1
    end = was.find(b"\n", at)
    end = len(was) if end < 0 else end
    row = was[at:end].replace(b'"result":"none"', b'"result":"ask"').replace(b'"classes":[]', b'"classes":["opaque"]')
    now = was[:at] + row + was[end:]
    return e if now == was else dict(e, sha=put(now), raw256=callrec.sha256(now), size=len(now))


# the step trace's line for a module that Perl loads only when a hook calls into it (plugin/helper/main.pl)
PERL_LOADS = b"hook-lazy-load "


def steps_aside(rec, actual, blobs, mem):
    """(rec, [the names of what was left out]): the step trace of the case (STORE_TEST_TRACE, a line for each
    child) without its `git` lines, on both sides, and without the recorded lines that name a module Perl
    loaded late; a trace that held nothing else is no file then. How often a native helper starts git for
    an answer is its own matter, and it has no module to load; what it answers, writes and leaves is
    compared as ever, and the other lines of the trace too. actual changes in place."""
    trace = (rec.get("env") or {}).get("STORE_TEST_TRACE")
    if trace is None:
        return rec, []
    n, loads = [0, 0], []

    def without(entries, side, store):
        out = []
        for e in entries:
            if e.get("path") == trace and e.get("kind") == "file" and e.get("sha") and store.has(e["sha"]):
                lines = store.get(e["sha"]).split(b"\n")
                n[side] = lines.count(b"git")
                keep = [x for x in lines if x != b"git"]
                if side == 0 and any(x.startswith(PERL_LOADS) for x in keep):
                    loads.append("native-no-perl-modules")
                    keep = [x for x in keep if not x.startswith(PERL_LOADS)]
                if len(keep) < len(lines):
                    b = b"\n".join(keep)
                    if not b:
                        continue
                    e = dict(e, sha=mem.put(b), raw256=callrec.sha256(b), size=len(b))
            out.append(e)
        return out
    post = rec.get("post") or {}
    out = dict(rec, pre=without(rec.get("pre") or [], 0, blobs), post=dict(post, changed=without(post.get("changed") or [], 0, blobs)))
    actual["post"]["changed"] = without(actual["post"]["changed"], 1, mem)
    return (out if n[0] or loads else rec), loads[:1] + ["native-git-starts"] * (n[0] != n[1])


def _windows_entry(e, blobs, put):
    m = _mode(e)
    if e.get("kind") == "file" and m is not None and not m & stat.S_IWUSR:
        e = dict(e, mode="{:04o}".format(m | stat.S_IWUSR))
    if "/.sessions/loads/" in _text(e["path"]) and e.get("sha") and blobs.has(e["sha"]):
        was = blobs.get(e["sha"])
        now = re.sub(rb',"machine":"[0-9a-f]*"|"machine":"[0-9a-f]*",', b"", was)
        if now != was:
            e = dict(e, sha=put(now), raw256=callrec.sha256(now), size=len(now))
    return e


WATCH_MB = re.compile(rb'("watch_mb":\{[^{}]*"mb":)([0-9.eE+-]+)')


def same_watch_mb(was, now):
    """now with the log folder's size (`watch_mb`) as was has it, when the two differ by less than 512 bytes: what
    `"impl":"native-win"` adds to the records of a session."""
    a, b = WATCH_MB.search(was), WATCH_MB.search(now)
    if not a or not b:
        return now
    try:
        near = abs(float(a.group(2)) - float(b.group(2))) * 1048576 < 512
    except ValueError:
        return now
    return now[:b.start(2)] + a.group(2) + now[b.end(2):] if near else now


PID_FILE = re.compile(r"/\.sessions/(?:by-pid|loads)/[^/]*\.json\Z|\.lock\Z|/jobs(?:-pending)?\.jsonl\Z")


def native_state(restored):
    """Write `"impl":"native-win"` into each pid record that the restore wrote (restored: callrec.restore's
    info, whose digests follow); their times stay."""
    for p, x in restored.items():
        t = os.fsdecode(p).replace("\\", "/")
        if x.get("kind") != "file" or not PID_FILE.search(t):
            continue
        with open(p, "rb") as f:
            was = f.read()
        now = marked(t, was)
        if now == was:
            continue
        st = os.stat(p)
        with open(p, "r+b") as f:
            f.write(now)
        os.utime(p, ns=(st.st_atime_ns, st.st_mtime_ns))
        if "raw256" in x:
            x["raw256"] = callrec.sha256(now)


def pid_record(path):
    """Whether a file's path (bytes, either separator) is one of a pid record."""
    return bool(PID_FILE.search(os.fsdecode(path).replace("\\", "/")))


def marked(path, was):
    """The pid record (or the job rows) at path with `"impl":"native-win"` where a pid stands without an impl."""
    if path.endswith(".jsonl"):
        return re.sub(rb'("owner"\s*:\s*\{)(\s*"pid"\s*:)', rb"\1" + IMPL + rb",\2", was)
    if was.startswith(b"{") and b'"impl"' not in was:
        return re.sub(rb'"pid"\s*:', lambda m: IMPL + b"," + m.group(0), was, count=1)
    return was


def unmarked(path, data):
    """Whether a pid record at path, as a native Windows helper left it, names a process without the mark by
    which the Perl helper tells that pid from its own (W-LOCK-4)."""
    return pid_record(path) and marked(os.fsdecode(path).replace("\\", "/"), data) != data


def drop_impl(b):
    """A pid record without the mark that native_state and the helper itself give it."""
    return b.replace(IMPL + b",", b"").replace(b"," + IMPL, b"") if IMPL in b else b


def swap_dev(b, old, new):
    """b with a JSON member `dev` that holds the device number old written as new (gsd-scan.json keeps the
    scanned transcript's)."""
    return re.sub(rb'("dev"\s*:\s*)%d(?![\d.eE])' % old, lambda m: m.group(1) + b"%d" % new, b) if b'"dev"' in b else b


def recorded_dev(rec):
    """The device number of the recording's files: the one that most entries hold; None when none does."""
    n = {}
    for e in (rec.get("pre") or []) + ((rec.get("post") or {}).get("changed") or []):
        if isinstance(e.get("dev"), int):
            n[e["dev"]] = n.get(e["dev"], 0) + 1
    return max(n, key=n.get) if n else None


_SERIALS = {}


def volume_serial(st_dev, path):
    """Windows: the 32-bit serial of the volume that holds path, asked once per volume (st_dev); st_dev
    itself elsewhere (a test of the Windows rules on another OS)."""
    if os.name != "nt":
        return st_dev
    if st_dev in _SERIALS:
        return _SERIALS[st_dev]
    import ctypes
    from ctypes import wintypes
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.GetVolumePathNameW.argtypes = [wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.DWORD]
    k.GetVolumeInformationW.argtypes = [wintypes.LPCWSTR, wintypes.LPWSTR, wintypes.DWORD] + \
        [ctypes.POINTER(wintypes.DWORD)] * 3 + [wintypes.LPWSTR, wintypes.DWORD]
    root, serial = ctypes.create_unicode_buffer(1024), wintypes.DWORD()
    at = win_native(os.path.abspath(os.fsdecode(path)))
    if not k.GetVolumePathNameW(at, root, len(root)) or \
            not k.GetVolumeInformationW(root.value, None, 0, ctypes.byref(serial), None, None, None, 0):
        raise OSError("no volume serial for {}: error {}".format(at, ctypes.get_last_error()))
    return _SERIALS.setdefault(st_dev, serial.value)


# --- an MSYS helper's argv, kept off the Windows command line ---------------------------------

# Read NUL-separated words from the file $1: the PATH word (msys_path_word: "" keeps PATH,
# `=X` sets it to X, `+X` puts X in front of it), then the program and its whole argv, which
# it execs. `read -d ''` (not mapfile -d, bash 4.4) and `${a[@]:1}` so any bash runs it, the
# macOS /bin/bash of the tests too; `IFS=` keeps a word's own leading and trailing blanks.
MSYS_ARGV_SCRIPT = (b"a=()\n"
                    b"while IFS= read -r -d '' x; do a+=(\"$x\"); done < \"$1\" || exit 126\n"
                    b"[ ${#a[@]} -gt 1 ] || exit 126\n"
                    b"case ${a[0]} in\n"
                    b"=*) PATH=${a[0]#=}; export PATH ;;\n"
                    b"+*) PATH=${a[0]#+}${PATH:+:$PATH}; export PATH ;;\n"
                    b"esac\n"
                    b"exec \"${a[@]:1}\"\n")
_SCRIPTS, _SCRIPTS_LOCK = {}, threading.Lock()

# A word that list2cmdline writes as it is and the MSYS runtime reads back as it is: no blank,
# quote, glob or brace character, nothing outside ASCII, not empty (a backslash is no escape
# there unless a quote follows it, and with no glob character nothing is globbed), and no `@`:
# Cygwin's parse (dcrt0.cc build_argv, insert_file) takes an unquoted word that starts with `@`
# and names a file as a response file and puts that file's words in its place
_CMDLINE_SAFE = re.compile(r"[A-Za-z0-9_./:=%+,\\-]+")


def msys_cmdline_safe(argv):
    """Whether every word of argv reaches an MSYS program unchanged through the Windows command
    line, so the runners that kill or signal the entry itself (the scenarios and cases runners)
    can keep starting it as before; otherwise its argv goes through msys_argv's file."""
    return all(_CMDLINE_SAFE.fullmatch(a) for a in argv)


def msys_argv(argv, where, path_word=""):
    """(argv to start, the file to remove after the call) that runs argv under the MSYS runtime
    with every argument as given, and with the PATH path_word gives (msys_path_word: the case's
    PATH, set after Git's launcher has put its own folders first); None when argv[0] is no MSYS
    program whose folder is known.
    A native parent hands an MSYS program a Windows command line, which the runtime parses
    again by Cygwin rules: a backslash is no escape (list2cmdline's `\\"` leaves it in and the
    quote opens a quoted stretch), and an unquoted word is globbed, braces too (`${x}` loses its
    braces): JSON argv words and ${...} placeholders arrive changed (S3).
    MSYS=noglob stops only the globbing. So the words go NUL-separated into a file under where,
    and the runtime's bash reads them back and execs them (MSYS_ARGV_SCRIPT): MSYS to MSYS, argv
    passes as it is. The command line holds only the script's and the file's paths. Git's
    bin/bash.exe or sh.exe (a launcher) still starts first, as before; the words then run the
    MSYS bash or sh beside the runtime (`bash <script> <args>`, as the launcher ran them); any
    other MSYS program (usr/bin/perl.exe) is run by the runtime's bash.exe."""
    prog = argv[0]
    d = msys_bin(prog)
    if d is None:
        return None
    base = _base(prog)
    if base in ("bash", "sh"):
        runner, first = prog, os.path.join(d, base + ".exe")
    else:
        runner, first = os.path.join(d, "bash.exe"), prog
    # the program the runtime execs, in W-PATH-1's one form (msys_bin's folder has `/`, and
    # os.path.join adds a backslash on Windows)
    first = w_path_1(first)
    with _SCRIPTS_LOCK:
        script = _SCRIPTS.get(where)
        if script is None or not os.path.isfile(script):
            script = os.path.join(where, "msys-argv.sh")
            with open(script, "wb") as f:
                f.write(MSYS_ARGV_SCRIPT)
            _SCRIPTS[where] = script
    fd, path = tempfile.mkstemp(prefix="argv-", dir=where)
    with os.fdopen(fd, "wb") as f:
        f.write(b"".join(os.fsencode(a) + b"\0" for a in [path_word or "", first] + list(argv[1:])))
    return [runner, w_path_1(script), w_path_1(path)], path


# --- what is still alive at a call's cap ----------------------------------------------------

def _windows_processes():
    """[(pid, ppid, name)] of every process (Toolhelp32 snapshot), or [] on any failure."""
    try:
        import ctypes
        from ctypes import wintypes

        class Entry(ctypes.Structure):
            _fields_ = [("dwSize", wintypes.DWORD), ("cntUsage", wintypes.DWORD), ("th32ProcessID", wintypes.DWORD),
                        ("th32DefaultHeapID", ctypes.c_size_t), ("th32ModuleID", wintypes.DWORD),
                        ("cntThreads", wintypes.DWORD), ("th32ParentProcessID", wintypes.DWORD),
                        ("pcPriClassBase", ctypes.c_long), ("dwFlags", wintypes.DWORD),
                        ("szExeFile", ctypes.c_wchar * 260)]
        k = ctypes.WinDLL("kernel32", use_last_error=True)
        k.CreateToolhelp32Snapshot.restype = wintypes.HANDLE
        k.CreateToolhelp32Snapshot.argtypes = (wintypes.DWORD, wintypes.DWORD)
        k.Process32FirstW.argtypes = k.Process32NextW.argtypes = (wintypes.HANDLE, ctypes.POINTER(Entry))
        k.CloseHandle.argtypes = (wintypes.HANDLE,)
        h = k.CreateToolhelp32Snapshot(2, 0)        # TH32CS_SNAPPROCESS
        if not h or h == ctypes.c_void_p(-1).value:
            return []
        out = []
        try:
            e = Entry()
            e.dwSize = ctypes.sizeof(Entry)
            ok = k.Process32FirstW(h, ctypes.byref(e))
            while ok:
                out.append((e.th32ProcessID, e.th32ParentProcessID, e.szExeFile))
                ok = k.Process32NextW(h, ctypes.byref(e))
        finally:
            k.CloseHandle(h)
        return out
    except (OSError, AttributeError, ValueError):
        return []


def _unix_processes():
    try:
        r = subprocess.run(["ps", "-A", "-o", "pid=,ppid=,comm="], capture_output=True, timeout=10)
    except (OSError, subprocess.TimeoutExpired):
        return []
    out = []
    for line in r.stdout.decode("utf-8", "replace").splitlines():
        w = line.split(None, 2)
        if len(w) >= 2 and w[0].isdigit() and w[1].isdigit():
            out.append((int(w[0]), int(w[1]), w[2] if len(w) > 2 else ""))
    return out


def process_tree(pid):
    """[(pid, ppid, name)] of the process pid and every process below it (parent first), or []
    when the processes cannot be listed or pid has ended."""
    rows = _windows_processes() if os.name == "nt" else _unix_processes()
    kids = {}
    for p, pp, name in rows:
        kids.setdefault(pp, []).append((p, pp, name))
    me = [r for r in rows if r[0] == pid]
    out, todo, seen = [], me[:1], set()
    while todo:
        r = todo.pop(0)
        if r[0] in seen:
            continue
        seen.add(r[0])
        out.append(r)
        todo += [k for k in kids.get(r[0], []) if k[0] != r[0]]
    return out


def kill_tree(proc, tree=None):
    """End the process proc (Popen) and everything below it: on Windows taskkill /T /F, which
    ends the whole tree (an MSYS exec leaves the Windows process that started it waiting for
    the one it runs); elsewhere each process of tree (process_tree's rows) below it, then proc."""
    if os.name == "nt":
        try:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(proc.pid)], capture_output=True, timeout=30)
        except (OSError, subprocess.TimeoutExpired):
            pass
    else:
        import signal
        for p, _pp, _n in (tree or [])[1:]:
            try:
                os.kill(p, signal.SIGKILL)
            except OSError:
                pass
    try:
        proc.kill()
    except OSError:
        pass


def tree_leaves_first(rows, root, created):
    """The pids of root and of every process below it, leaves first (the order to end them in).
    rows: [(pid, ppid, name)] (a process list); created(pid): a comparable creation time, or
    None for a process that has ended or cannot be opened (left out, with what is below it).
    A process counts as a child only when it was created no earlier than its parent: Windows
    keeps the parent pid of a process whose parent has ended, and that pid may be reused, so a
    process older than the one its ppid now names is not that one's child."""
    kids = {}
    for p, pp, _n in rows:
        if p != pp:
            kids.setdefault(pp, []).append(p)
    t_root = created(root)
    if t_root is None:
        return []
    order, todo, seen = [], [(root, t_root)], {root}
    while todo:
        pid, t = todo.pop(0)
        order.append(pid)
        for c in kids.get(pid, []):
            if c in seen:
                continue
            tc = created(c)
            if tc is None or tc < t:
                continue
            seen.add(c)
            todo.append((c, tc))
    return order[::-1]


class _Kernel32Procs:
    """The Windows calls TreeWatch makes: the process list (a Toolhelp32 snapshot), a handle that
    may end a process and read its times, its creation time, the end itself, the close."""

    def __init__(self):
        import ctypes
        from ctypes import wintypes
        self.ctypes, self.wintypes = ctypes, wintypes
        k = self.k = ctypes.WinDLL("kernel32", use_last_error=True)
        k.OpenProcess.restype = wintypes.HANDLE
        k.OpenProcess.argtypes = (wintypes.DWORD, wintypes.BOOL, wintypes.DWORD)
        k.GetProcessTimes.argtypes = (wintypes.HANDLE,) + (ctypes.POINTER(wintypes.FILETIME),) * 4
        k.TerminateProcess.argtypes = (wintypes.HANDLE, wintypes.UINT)
        k.CloseHandle.argtypes = (wintypes.HANDLE,)

    def rows(self):
        return _windows_processes()

    def open(self, pid):
        return self.k.OpenProcess(0x0001 | 0x1000, False, pid) or None    # TERMINATE, QUERY_LIMITED_INFORMATION

    def created(self, h):
        t = [self.wintypes.FILETIME() for _ in range(4)]
        if not self.k.GetProcessTimes(h, *[self.ctypes.byref(x) for x in t]):
            return None
        return (t[0].dwHighDateTime << 32) | t[0].dwLowDateTime

    def terminate(self, h):
        # a failure means it is ending already (access denied on an exiting process)
        self.k.TerminateProcess(h, 1)

    def close(self, h):
        self.k.CloseHandle(h)


class TreeWatch:
    """The Windows process pid and every process below it, kept listed while a caller polls for
    the moment to end them (scenarios' kill_when), so that the kill itself is only
    TerminateProcess calls on handles held already: under Git's bin/bash.exe the Perl helper
    runs three or four processes down (an MSYS exec leaves the process that started it waiting
    for the one it runs), and Perl's lock hold is short, too short for a
    process snapshot and an OpenProcess per process after the hit, let alone taskkill.exe's
    start-up. start() lists the tree every every_s seconds on its own thread (refresh) until
    end(), which ends the last listed tree at once, leaves first (tree_leaves_first), then lists
    again for a process started since, up to passes times. end() alone, without start(), is a
    plain in-process tree kill (terminate_tree). The handles stay open until close(), so no pid
    it has seen can be reused meanwhile. api: the Windows calls (_Kernel32Procs; a test passes
    its own)."""

    def __init__(self, pid, every_s=0.02, api=None):
        self.root, self.every_s = pid, every_s
        self.api = api if api is not None else _Kernel32Procs()
        self.handles, self.times = {}, {}    # pid: a handle (None: cannot be opened), its creation time
        self.order = []                      # the tree as last listed, leaves first
        self.ended = set()
        self.listed = 0                      # how many listings succeeded
        self._stop = threading.Event()
        self._thread = None

    def _created(self, p):
        if p not in self.times:
            if p not in self.handles:
                self.handles[p] = self.api.open(p)
            h = self.handles[p]
            # a held handle keeps the process object, so its time stays and its pid is not reused
            self.times[p] = self.api.created(h) if h else None
        return self.times[p]

    def refresh(self):
        """List the tree once; False when the processes cannot be listed."""
        rows = self.api.rows()
        if not rows:
            return False
        self.order = tree_leaves_first(rows, self.root, self._created)
        self.listed += 1
        return True

    def _loop(self):
        while not self._stop.is_set():
            try:
                self.refresh()
            except Exception:    # a listing that fails leaves the last one; end() lists again
                pass
            self._stop.wait(self.every_s)

    def start(self):
        try:
            self.refresh()
        except Exception:
            pass
        self._thread = threading.Thread(target=self._loop, daemon=True)
        self._thread.start()
        return self

    def _end(self, pids):
        for p in pids:
            if p not in self.ended and self.handles.get(p):
                self.api.terminate(self.handles[p])
                self.ended.add(p)

    def end(self, passes=3):
        """End the tree; how many processes were ended, or None when the processes could never
        be listed (the caller falls back to taskkill /T /F)."""
        self._stop.set()
        self._end(list(self.order))    # what was listed last, before waiting on the thread
        if self._thread is not None:
            self._thread.join()
        for _ in range(passes):
            if not self.refresh():
                break
            todo = [p for p in self.order if p not in self.ended]
            if not todo:
                break
            self._end(todo)
        return len(self.ended) if (self.listed or self.ended) else None

    def close(self):
        self._stop.set()
        if self._thread is not None:
            self._thread.join()
        for h in self.handles.values():
            if h:
                self.api.close(h)
        self.handles = {}


def terminate_tree(pid, passes=3, api=None):
    """End the Windows process pid and every process below it from this process (TreeWatch.end
    with no watch before it): a Toolhelp32 snapshot, then TerminateProcess on each, leaves first,
    and another snapshot for a child started meanwhile, up to passes times. It starts no
    taskkill.exe. Returns how many processes it ended, or None when the processes cannot be
    listed (the caller falls back to taskkill /T /F)."""
    w = TreeWatch(pid, api=api)
    try:
        return w.end(passes)
    finally:
        w.close()


# --- what the replay writes for an MSYS helper ------------------------------------------------

# The helper's own state roots: the handoff root and what lies in it, its disposal folder. The
# Perl helper derives them from its HOME, which the MSYS runtime hands it in POSIX form, so a
# path it wrote into its own state under them is spelt so.
HELPER_ROOTS = ("ROOT", "WATCH", "DISP")


def _from_home(name, exprs, seen=()):
    e = exprs.get(name)
    if not isinstance(e, str) or name in seen:
        return False
    m = re.match(r"^\$([A-Z][A-Z0-9_]*)(?:/|$)", e)
    if not m:
        return False
    return m.group(1) == "HOME" or _from_home(m.group(1), exprs, seen + (name,))


def helper_state_roots(exprs):
    """The record's helper roots (HELPER_ROOTS) that derive from $HOME (its vars, exprs): the
    roots the Perl helper builds from its HOME itself. A root a case sets elsewhere (handoff_root
    in its settings, `$TMP/r`) reaches the helper in that file's spelling and is left out."""
    return [n for n in HELPER_ROOTS if _from_home(n, exprs)]


def claude_code_file(path_text):
    """Whether a pre-state file (its placeholder path text) is one Claude Code or the user
    writes, not the helper: a settings.json or settings.local.json in a .claude folder."""
    parts = path_text.split("/")
    return len(parts) >= 2 and parts[-2] == ".claude" and parts[-1] in ("settings.json", "settings.local.json")


def helper_state_file(path_text):
    """Whether a pre-state file (placeholder path text) is the helper's own state: it lies
    under one of its roots (`$ROOT/...`, `$WATCH/...`, `$DISP/...`; a stage's settings.json
    there is the helper's record of the stage). Claude Code's files (its settings files under
    `$HOME/.claude` or a project's `.claude`, its transcripts) lie outside them."""
    first = path_text.split("/", 1)[0]
    return first.startswith("$") and first[1:] in HELPER_ROOTS


def helper_spelling(written, state):
    """The values as the helper spells the paths it builds itself, for what the replay derives
    from them on Windows (a load record's scope tag, callrec.scope_tag; a prune plan,
    callrec.plan_vars): an MSYS Perl helper's state roots in their MSYS /c/... spelling (state:
    msys_state_values, None for a native helper or when nothing changes), else the W-PATH-1
    values written."""
    return state if state is not None else written


def plan_spelling(written, state, msys_paths=None):
    """The values a prune plan ($PLAN<n>, callrec.plan_vars) is hashed under on Windows: the
    helper's own spelling (helper_spelling) and, for an MSYS Perl helper (msys_paths given), its
    HOME in MSYS spelling too. The helper builds the folders it prunes from its HOME, which the
    MSYS runtime hands it in POSIX form: its state roots (msys_state_values covers those) and the
    cache state folder (cachestate.pm base: `$h/.local/state/<plugin>`, refused unless HOME
    starts with `/`), whose paths HT-PR-03's plan holds as `$HOME/.local/state/...`. A native
    helper (msys_paths None) takes the W-PATH-1 values. XDG_STATE_HOME stays as written: the
    runtime does not convert it, and base takes it only when it already starts with `/`."""
    base = helper_spelling(written, state)
    home = written.get("HOME")
    if msys_paths is None or not isinstance(home, bytes) or not DRIVE_PATH.match(home):
        return base
    sp = msys_paths.spell([home])
    if home not in sp:
        return base
    return dict(base, HOME=sp[home])


def msys_state_values(written, exprs, msys_paths):
    """written (the W-PATH-1 values) with each of the record's helper state roots that derive
    from $HOME (helper_state_roots) in its MSYS spelling (msys_paths.spell): what the replay
    fills into the helper's own state files for an MSYS helper (FX-20, its pre-state part). The
    helper compares such a stored path with one it builds from its HOME by string (begin.pm's
    holder pin, `bucket_path` against `$root/repo/held`): written C:/... it never matches.
    Claude Code's own inputs (the stdin, settings files) keep Claude Code's form, as do the
    other placeholders ($TMP, $HOME: argv, env and HOME in MSYS spelling is a later decision).
    None when nothing changes."""
    names = [n for n in helper_state_roots(exprs) if n in written and DRIVE_PATH.match(written[n])]
    if not names or msys_paths is None:
        return None
    sp = msys_paths.spell([written[n] for n in names])
    out = dict(written)
    for n in names:
        if written[n] in sp:
            out[n] = sp[written[n]]
    return out


def msys_argv_values(written, msys_paths):
    """written (the W-PATH-1 values) with every drive path in its MSYS spelling: what Git Bash puts
    into an MSYS Perl helper's arguments. None when nothing changes."""
    sp = msys_paths.spell([v for v in written.values() if isinstance(v, bytes)]) if msys_paths is not None else {}
    return {n: sp.get(v, v) if isinstance(v, bytes) else v for n, v in written.items()} if sp else None


def json_text(b):
    """Whether b (bytes) is a JSON object or array: an argv or env value that is JSON text (a
    `--json` row) gets the W-PATH-1 values, as the stdin does, since a backslash path makes it
    invalid JSON (`"C:\\winkit"` holds the escape `\\w`)."""
    s = b.strip()
    if not s[:1] in (b"{", b"["):
        return False
    try:
        json.loads(s.decode("utf-8"))
    except ValueError:
        return False
    return True


def read_only(mode):
    """The one mode bit Windows keeps: a file without its owner's write bit is read-only (what
    os.chmod sets there and os.stat reports: 0444 against 0666, 0555 against 0777)."""
    try:
        return not (int(mode, 8) & stat.S_IWUSR)
    except (TypeError, ValueError):
        return None


def extended_path(path, windows=None):
    """path, made absolute, in the Win32 extended form on Windows (`\\\\?\\C:\\...`, or
    `\\\\?\\UNC\\server\\share\\...` for a share), which every file call takes past 260 characters
    whatever LongPathsEnabled says; already in that form, or not on Windows: absolute, as it is."""
    import ntpath
    if windows is None:
        windows = os.name == "nt"
    if not windows:
        return os.path.abspath(path)
    p = ntpath.normpath(ntpath.abspath(path) if os.name == "nt" else path)
    if p.startswith("\\\\?\\"):
        return p
    if p.startswith("\\\\"):
        return "\\\\?\\UNC\\" + p[2:]
    return "\\\\?\\" + p


def remove_tree(path):
    """Remove the tree at path, read-only files and folders too, whatever the OS: an entry that
    cannot be removed gets its owner's read and write bits (and search on a folder; os.chmod
    clears the read-only attribute on Windows), as does its folder when that is inside the tree,
    and is tried once more. Nothing outside the tree is changed. On Windows the walk goes by the
    extended form (extended_path), so a tree deeper than 260 characters (w-path-6-long-path's 24
    folders) goes on a PC with LongPathsEnabled 0 too."""
    top = extended_path(path)
    tried = set()

    def inside(q):
        return q == top or q.startswith(top.rstrip(os.sep) + os.sep)

    def loosen(q):
        try:
            st = os.lstat(q)
        except OSError:
            return
        if stat.S_ISLNK(st.st_mode):
            return
        want = stat.S_IMODE(st.st_mode) | stat.S_IRUSR | stat.S_IWUSR | (stat.S_IXUSR if stat.S_ISDIR(st.st_mode) else 0)
        try:
            os.chmod(q, want)
        except OSError:
            pass

    def fix(func, p, _exc):
        p = os.path.abspath(p)
        if p in tried or not inside(p):
            return
        tried.add(p)
        for q in (os.path.dirname(p), p):
            if inside(q):
                loosen(q)
        try:
            if func in (os.rmdir, os.unlink, os.remove):
                func(p)
            else:   # the folder could not be listed or opened: once more, now that it can
                rm(p)
        except OSError:
            pass

    def rm(p):
        if sys.version_info >= (3, 12):
            shutil.rmtree(p, onexc=fix)
        else:
            shutil.rmtree(p, onerror=fix)
    if not os.path.lexists(top):
        return
    if os.path.islink(top) or not os.path.isdir(top):
        try:
            os.unlink(top)
        except OSError:
            pass
        return
    rm(top)
