# AT-WB-13, with the analyzer half of
# AT-WB-14: `python3 -I tools/beta-analyze run INBOX --out DIR` over a real `report` bundle and
# its variants. A zip-slip, absolute-name, symlink, oversize (declared in the headers only),
# ratio-bomb, foreign-name, non-zip and symlinked inbox file is refused at intake; a bad hash
# or a pattern hit is quarantined (not extracted); a byte-identical zip is a duplicate and a
# re-sent bundle's rows dedupe; a bundle under the old plugin name is valid. BETA-REPORT.md
# has the per-install and pooled tables and the §G bars, each install gets the `watch report
# --input` report. The analyzer deletes nothing, writes only under DIR, refuses a DIR that is
# not fresh, needs -I, and has no network or delete code. `forget` lists one install's files
# and removes nothing. When tests/fixtures/beta/ is present, its cases.json
# outcomes hold too. 0.1.4 (T-5, T-6): the install's store also holds a sweep row with four shaped
# main compactions (ok, ok-trailer, ok-unclosed, truncated) and a second alert that a later
# alert_closed row closed, so the verdict mix counts ok-unclosed as ok (3 of 4) and the alerts count
# the open ones (as status does), the closed one apart by its reason (still listed, marked closed),
# all read from the exported rows. T-7: the verdicts counted ok are the bundled spec's ok_verdicts (a
# copy of the tool beside a spec listing ok and truncated counts those), the three of 0.1.3 only
# when the spec has no list.
# The symlinked inbox file needs symlinks: where links cannot be made (Git for Windows' MSYS perl
# copies the file) that step is not run, and the counts hold one bundle fewer, one refused fewer.
# The same goes for the null-device check's two links (its three link checks are then not run).
# That check also covers how the store launcher is started: on Windows a `#!` launcher runs through
# the sh its first line names (CreateProcess cannot start the store script), and the
# guard allows exactly that shell with that launcher, simulated here with a stand-in os.name 'nt'.
# A native Windows python (Git Bash's MSYS perl starting Windows CPython) ends its
# stdout lines with "\r\n" and prints C:\ paths: its output is read in that form (see expect).
# sha256 through core's sha::hex256 (Digest::SHA when it loads, else the embedded one; the driver loads it)
my $REPO = Cwd::abs_path(File::Basename::dirname(Cwd::abs_path(__FILE__)) . '/../../../../..');
my $TOOL = "$REPO/tools/beta-analyze";
my %got;

my $q = sub { return join(' ', map { "'" . s/'/'\\''/gr . "'" } @_) };
my $run = sub {
    my (@cmd) = @_;
    my $ef = File::Temp->new;
    my $o = `@{[ $q->(@cmd) ]} < /dev/null 2> '@{[ $ef->filename ]}'`;
    return { exit => $? >> 8, out => $o, err => watch::io::slurp($ef->filename) };
};
my $analyze = sub { return $run->('python3', '-I', $TOOL, @_) };

# Rewrite one central-directory entry (and its local header) of a STORE zip.
my $patch = sub {
    my ($z, $name, %f) = @_;
    my $eocd = rindex($z, pack('V', 0x06054b50));
    my (undef, undef, undef, undef, $n, undef, $p) = unpack('VvvvvVV', substr($z, $eocd, 20));
    for (1 .. $n) {
        my ($nlen, $xlen, $clen) = unpack('vvv', substr($z, $p + 28, 6));
        my $loff = unpack('V', substr($z, $p + 42, 4));
        if (substr($z, $p + 46, $nlen) eq $name) {
            substr($z, $p + 4, 2) = pack('v', (3 << 8) | 20) if $f{attr};
            substr($z, $p + 38, 4) = pack('V', $f{attr} << 16) if $f{attr};
            if (defined $f{size}) { substr($z, $p + 24, 4) = pack('V', $f{size}); substr($z, $loff + 22, 4) = pack('V', $f{size}) }
            return $z;
        }
        $p += 46 + $nlen + $xlen + $clen;
    }
    die "patch: no entry $name";
};

my $render_fixtures = sub {
    my ($src, $dst, $brand) = @_;
    my $cases = watch::io::read_json_file("$src/cases.json");
    watch::io::mkdir_p($dst);
    for my $name (sort keys %{ $cases->{zips} }) {
        my $z = watch::io::slurp("$src/$name");
        if ($cases->{zips}{$name}{intake} eq 'accept') {
            my $u = watch::bundle::unzip($z);
            $z = watch::bundle::zip([ map { [ $_->{name}, $_->{data} =~ s/\{\{plugin\}\}/$brand/gr ] } @{ $u->{entries} } ], $T::BASE);
        }
        main::write_file("$dst/$name", $z, 0600);
    }
    return $cases;
};

my $tsv = sub {
    my ($path) = @_;
    my @l = split /\n/, (watch::io::slurp($path) // '');
    my @h = split /\t/, shift(@l) // '';
    return [ map { my @c = split /\t/, $_, -1; my %r; @r{@h} = @c; \%r } @l ];
};

# The guard and the null device, on this machine and on Windows simulated here (on
# Windows os.devnull is 'nul' and ntpath.realpath('nul') is '\\.\NUL', so subprocess.DEVNULL was
# refused as a write outside DIR). The script loads the tool as a module (the guard is then live in
# that process; it writes nothing) and calls the audit hook with each path; each check prints
# PASS or FAIL, then PLATFORM <os.name> LINK <yes|no> and DONE <count>. The same script checks how
# the store launcher is started (a `#!` launcher on Windows runs through its sh) and the guard's
# allowance for it.
my $NUL_GUARD_PY = <<'PY';
import contextlib, importlib.machinery, importlib.util, io, ntpath, os, shutil, sys, types

sys.dont_write_bytecode = True  # loading the tool writes no tools/__pycache__
tool, work = sys.argv[1], sys.argv[2]
loader = importlib.machinery.SourceFileLoader("beta_analyze", tool)
spec = importlib.util.spec_from_loader("beta_analyze", loader)
mod = importlib.util.module_from_spec(spec)
loader.exec_module(mod)  # installs the guard in this process; nothing below writes a file
W = os.O_WRONLY | os.O_CREAT | os.O_TRUNC
n = [0]


def check(label, want, event, args):
    try:
        mod._audit(event, args)
        got = "passes"
    except PermissionError:
        got = "refused"
    n[0] += 1
    print(("PASS %s: %s" % (label, got)) if got == want else ("FAIL %s: %s, want %s" % (label, got, want)))


def opens(label, want, path, flags=W):
    check(label, want, "open", (path, None, flags))


def verdict(label, got, want):
    n[0] += 1
    print(("PASS %s: %s" % (label, got)) if got == want else ("FAIL %s: %s, want %s" % (label, got, want)))


# As this process runs. POSIX: exactly /dev/null and its realpath; a file named nul is a file.
os.chdir(work)
mod.GUARD["write_root"] = os.path.realpath(os.path.join(work, "out"))
opens("native: os.devnull for writing", "passes", os.devnull)
opens("native: os.devnull as subprocess.DEVNULL opens it", "passes", os.devnull, os.O_RDWR)
opens("native: os.devnull as bytes", "passes", os.fsencode(os.devnull))
opens("native: a file under DIR", "passes", os.path.join(work, "out", "a.tsv"))
opens("native: a file beside DIR", "refused", os.path.join(work, "a.tsv"))
check("native: mkdir os.devnull", "refused", "os.mkdir", (os.devnull, 0o700, None))
check("native: chmod os.devnull", "refused", "os.chmod", (os.devnull, 0o600, None))
check("native: utime os.devnull", "refused", "os.utime", (os.devnull, None, None, None))
check("native: chown os.devnull", "refused", "os.chown", (os.devnull, 0, 0, None))
check("native: symlink os.devnull beside DIR", "refused", "os.symlink", (os.devnull, os.path.join(work, "lnk"), None))
check("native: link os.devnull beside DIR", "refused", "os.link", (os.devnull, os.path.join(work, "lnk"), None, None))
# a link is made at its destination: one from a file under DIR to beside DIR is a write beside DIR
inside, beside = os.path.join(work, "out", "a.tsv"), os.path.join(work, "made-link")
check("native: symlink from under DIR to beside DIR", "refused", "os.symlink", (inside, beside, None))
check("native: link from under DIR to beside DIR", "refused", "os.link", (inside, beside, None, None))
# and both of its paths must be under DIR: a hard link into DIR of a file beside it is refused too
check("native: symlink from beside DIR into DIR", "refused", "os.symlink", (beside, os.path.join(work, "out", "c.tsv"), None))
check("native: link from beside DIR into DIR", "refused", "os.link", (beside, os.path.join(work, "out", "c.tsv"), None, None))
check("native: symlink within DIR", "passes", "os.symlink", (inside, os.path.join(work, "out", "b.tsv"), None))
check("native: link within DIR", "passes", "os.link", (inside, os.path.join(work, "out", "b.tsv"), None, None))
check("native: posix_spawn os.devnull", "refused", "os.posix_spawn", (os.devnull, [os.devnull], {}))
if os.name != "nt":
    opens("posix: /dev/../dev/null", "passes", "/dev/../dev/null")
    for p in ("nul", "NUL", "./nul", os.path.join(work, "nul"), "\\\\.\\nul", "\\\\.\\NUL", "//./nul", "/dev/null2", "/dev/nul",
              os.path.join(work, "null"), "/tmp/null"):
        opens("posix: %s outside DIR" % p, "refused", p)
# Where links work, the Perl step made lnk -> deep/a/b/c and lnk-dev -> /dev in the work folder: a
# path that reads /dev/null only by its text (normpath) is not the device, one that resolves to it is.
link = os.name != "nt" and os.path.islink(os.path.join(work, "lnk"))
if link:
    lnk = os.path.join(work, "lnk")
    ups = len([c for c in lnk.split("/") if c])
    opens("posix: <lnk>/../../dev/null outside DIR", "refused", lnk + "/../../dev/null")
    opens("posix: <lnk>/..x%d/dev/null outside DIR (its text is /dev/null)" % ups, "refused", lnk + "/.." * ups + "/dev/null")
    opens("posix: <lnk-dev>/null for writing (it resolves to /dev/null)", "passes", os.path.join(work, "lnk-dev", "null"))
try:
    os.close(os.open(os.devnull, os.O_RDWR))  # the real event, through the installed hook
    print("PASS native: os.open(os.devnull, O_RDWR) under the guard")
except PermissionError as e:
    print("FAIL native: os.open(os.devnull, O_RDWR) under the guard: %s" % e)
n[0] += 1


# Windows, simulated: os.name 'nt', os.devnull 'nul', the cwd C:\work, and os.path an ntpath whose
# realpath is one of three:
# - CPython's own: the host's ntpath.py loaded afresh with a stand-in nt module, so its nt branch
#   of realpath runs (_getfinalpathname, _findfirstfile and readlink fail as for a missing file,
#   winerror 2 and 4390; abspath is the pure one). A change in CPython's realpath shows here.
# - a copy of that branch (normcase(normpath(p)) == 'nul' gives the device; other paths joined to
#   C:\work and normalised), giving the device as '\\.\NUL' and as '\\.\nul', to vary the case.
# Neither calls the host's ntpath.abspath: on Windows that is GetFullPathNameW, which maps
# C:\work\nul to the device and would make the results differ by host.
def windows(path_mod):
    sim_os = types.ModuleType("os_sim")
    sim_os.__dict__.update(os.__dict__)
    sim_os.name, sim_os.devnull, sim_os.sep, sim_os.path = "nt", "nul", "\\", path_mod
    sim_os.getcwd, sim_os.getcwdb = (lambda: "C:\\work"), (lambda: b"C:\\work")
    return sim_os


def copied_ntpath(form):
    sim_path = types.ModuleType("ntpath_copy")
    sim_path.__dict__.update(ntpath.__dict__)

    def realpath(p, *a, **k):
        p = ntpath.normpath(os.fsdecode(os.fspath(p)))
        if ntpath.normcase(p) == "nul":
            return form
        return ntpath.normpath(p if ntpath.isabs(p) else ntpath.join("C:\\work", p))

    sim_path.realpath = realpath
    return sim_path


def cpython_ntpath():
    def fails(code):
        def f(*a, **k):
            e = OSError(code, "simulated")
            e.winerror = code
            raise e
        return f

    nt = types.ModuleType("nt")
    nt._getfinalpathname, nt._findfirstfile, nt.readlink = fails(2), fails(2), fails(4390)
    saved = sys.modules.get("nt")
    sys.modules["nt"] = nt
    try:
        spec = importlib.util.spec_from_file_location("ntpath_cpython", ntpath.__file__)
        m = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(m)
    finally:
        if saved is None:
            del sys.modules["nt"]
        else:
            sys.modules["nt"] = saved
    m.os = windows(m)  # its getcwd is C:\work
    return m


real_os = os
modes = [("CPython's ntpath.realpath", cpython_ntpath())]
modes += [("realpath('nul') = %s" % form, copied_ntpath(form)) for form in ("\\\\.\\NUL", "\\\\.\\nul")]
for name, path_mod in modes:
    mod.os = windows(path_mod)
    mod.GUARD["write_root"] = "C:\\work\\out"
    tag = "windows (%s)" % name
    for p in ("nul", "NUL", "Nul", b"nul", "\\\\.\\nul", "\\\\.\\NUL", "//./nul", "//./NUL", "\\\\?\\NUL", "\\\\?\\nul"):
        opens("%s: %r for writing" % (tag, p), "passes", p)
    # spellings only the realpath arm lets through (realpath normalises them to 'nul' first)
    for p in (".\\nul", "./nul", "x\\..\\nul", "nul\\", "nul\\.", ".\\NUL"):
        opens("%s: %r for writing (via realpath)" % (tag, p), "passes", p)
    opens("%s: 'nul' as subprocess.DEVNULL opens it" % tag, "passes", "nul", os.O_RDWR)
    opens("%s: a file under DIR" % tag, "passes", "C:\\work\\out\\a.tsv")
    for p in ("C:\\work\\x.tsv", "nul.txt", "nulx", "C:\\work\\nul", "..\\nul", "C:nul", "\\\\.\\nul2", "\\\\.\\C:\\work\\x", "/dev/null"):
        opens("%s: %r outside DIR" % (tag, p), "refused", p)
    check("%s: mkdir nul" % tag, "refused", "os.mkdir", ("nul", 0o700, None))
    check("%s: chmod nul" % tag, "refused", "os.chmod", ("nul", 0o600, None))
    check("%s: utime \\\\.\\NUL" % tag, "refused", "os.utime", ("\\\\.\\NUL", None, None, None))
    check("%s: chown nul" % tag, "refused", "os.chown", ("nul", 0, 0, None))
    check("%s: symlink nul beside DIR" % tag, "refused", "os.symlink", ("nul", "C:\\work\\lnk", None))
    check("%s: link \\\\.\\NUL beside DIR" % tag, "refused", "os.link", ("\\\\.\\NUL", "C:\\work\\lnk", None, None))
    check("%s: symlink from under DIR to beside DIR" % tag, "refused", "os.symlink", ("C:\\work\\out\\a", "C:\\work\\lnk", None))
    check("%s: link from under DIR to beside DIR" % tag, "refused", "os.link", ("C:\\work\\out\\a", "C:\\work\\lnk", None, None))
    check("%s: symlink from beside DIR into DIR" % tag, "refused", "os.symlink", ("C:\\work\\x", "C:\\work\\out\\c", None))
    check("%s: link from beside DIR into DIR" % tag, "refused", "os.link", ("C:\\work\\x", "C:\\work\\out\\c", None, None))
    check("%s: posix_spawn nul" % tag, "refused", "os.posix_spawn", ("nul", ["nul"], {}))
    check("%s: Popen with no executable (as Windows audits it)" % tag, "refused", "subprocess.Popen", (None, ["x"], "/", None))

# The 'as given' arm on its own: a realpath that never gives the device form (one that resolves
# every path to a file beside DIR) still lets the spellings CPython gives through as they are,
# and nothing else.
no_device = copied_ntpath(None)
no_device.realpath = lambda p, *a, **k: "C:\\work\\resolved"
mod.os = windows(no_device)
mod.GUARD["write_root"] = "C:\\work\\out"
tag = "windows (realpath gives no device form)"
for p in ("nul", "NUL", b"nul", "\\\\.\\nul", "//./NUL", "\\\\?\\NUL"):
    opens("%s: %r for writing" % (tag, p), "passes", p)
for p in ("nul.txt", "C:\\work\\nul", "/dev/null"):
    opens("%s: %r outside DIR" % (tag, p), "refused", p)

# run_store names the launcher as executable=, so the Windows audit (the executable as the caller
# passed it, None without it) sees the launcher: subprocess.run stands in for the Windows
# _execute_child's audit, with Windows still simulated.
real_sp = mod.subprocess
sim_sp = types.ModuleType("subprocess_sim")
sim_sp.__dict__.update(real_sp.__dict__)


def sim_run(args, executable=None, cwd=None, env=None, **k):
    mod._audit("subprocess.Popen", (executable, args, cwd, env))
    return types.SimpleNamespace(returncode=0, stdout=b"", stderr=b"")


sim_sp.run = sim_run
mod.subprocess = sim_sp
store = "C:\\tools\\afk-compact-store"
mod.GUARD["exec"].add(mod._real(store))
try:
    mod.run_store(store, ["report", "verify"])
    print("PASS windows: run_store's launcher passes the Popen audit")
except PermissionError as e:
    print("FAIL windows: run_store's launcher passes the Popen audit: %s" % e)
n[0] += 1
mod.GUARD["exec"].discard(mod._real(store))
mod.subprocess = real_sp
mod.os = real_os


# The launcher (CreateProcess cannot start the `#!/bin/sh` store, WinError 193). On
# Windows a `#!` launcher runs through the sh or bash its first line names, resolved once to an
# absolute path (<name>.exe in an absolute PATH folder, else the Git for Windows beside git.exe),
# with the launcher in `/` form as its first argument (the store finds its plugin root from $0's
# last `/`; ntpath.realpath gives only `\`); the guard allows exactly executable=<that shell> with
# the command line [<that shell>, <that argument>, ...]. POSIX, and a launcher without `#!`, run the
# launcher itself. Windows simulated: os.name 'nt', an ntpath whose realpath leaves a path as it is
# (the launchers are real files the Perl step wrote in the work folder; the stand-in one under ROOT
# opens the store-sh one), isfile true for the stand-in files and never asking the disk under ROOT
# (on a Windows host the work folder is a C: path too), a stand-in PATH, a stand-in shutil.which as the
# Windows one searches (the current folder first, then each PATH folder with .COM .EXE .BAT .CMD;
# the tool no longer calls it, so a tool that went back to which shows here), and subprocess.run recording argv and executable= and auditing as the Windows Popen does (the
# command line, subprocess.list2cmdline of the argv).
ROOT = "C:\\Stand In"
GIT = ROOT + "\\Git"
GIT_USR, GIT_CMD, GIT_MINGW = GIT + "\\usr\\bin", GIT + "\\cmd", GIT + "\\mingw64\\bin"
SH, BASH = GIT_USR + "\\sh.exe", GIT_USR + "\\bash.exe"
STORE_NT = ROOT + "\\plugin\\scripts\\afk-compact-store"  # as ntpath.realpath gives a launcher path
STORE_ARG = "C:/Stand In/plugin/scripts/afk-compact-store"


def fwd(p):
    return p.replace("\\", "/")


L = {k: os.path.join(work, "store-" + k) for k in ("sh", "env", "bash", "bin", "py", "arg")}
OTHER = os.path.join(work, "other.sh")
real_shutil = getattr(mod, "shutil", shutil)
real_in_git = mod.in_git
saved = (set(mod.GUARD["exec"]), set(mod.GUARD.get("via", ())), dict(getattr(mod, "LAUNCH", {})))
calls = []


def sim_windows(files, path):
    pm = types.ModuleType("ntpath_launch")
    pm.__dict__.update(ntpath.__dict__)
    pm.realpath = lambda p, *a, **k: os.fsdecode(os.fspath(p))
    pm.isfile = lambda p: p in files or (not p.startswith(ROOT) and real_os.path.isfile(p))
    sim = windows(pm)
    sim.environ, sim.pathsep = {"PATH": ";".join(path)}, ";"
    return sim


def sim_shutil(files, path):
    m = types.ModuleType("shutil_sim")
    m.__dict__.update(real_shutil.__dict__)
    low = {f.lower(): f for f in files}

    def which(name, *a, **k):
        for d in ["."] + list(path):
            for ext in (".COM", ".EXE", ".BAT", ".CMD"):
                hit = low.get(ntpath.join(d, name + ext).lower())
                if hit:
                    return hit
        return None

    m.which = which
    return m


def sim_open(p, *a, **k):
    if p == STORE_NT:
        p = L["sh"]
    elif isinstance(p, str) and p.startswith(ROOT):
        raise FileNotFoundError(2, "simulated", p)
    return open(p, *a, **k)


def sim_subprocess(nt):
    m = types.ModuleType("subprocess_rec")
    m.__dict__.update(real_sp.__dict__)

    def run(args, executable=None, cwd=None, env=None, **k):
        calls.append((list(args), executable))
        mod._audit("subprocess.Popen", (executable, real_sp.list2cmdline(args) if nt else list(args), cwd, env))
        return types.SimpleNamespace(returncode=0, stdout=b"", stderr=b"")

    m.run = run
    return m


def fresh(nt=True, path=(), files=()):
    mod.GUARD["exec"], mod.GUARD["via"] = set(), set()
    if hasattr(mod, "LAUNCH"):
        mod.LAUNCH.clear()
    mod.os = sim_windows(set(files), path) if nt else real_os
    mod.shutil = sim_shutil(files, path) if nt else real_shutil
    if nt:
        mod.open = sim_open
    else:
        mod.__dict__.pop("open", None)
    mod.subprocess = sim_subprocess(nt)
    del calls[:]


def launches(label, store, want, nt=True, path=(), files=()):
    """allow_store(store), then run_store(store, ['report', 'verify']): the argv and executable=
    it ran with, after the guard let it through, or the refusal line."""
    try:
        fresh(nt, path, files)
        why = mod.allow_store(store)
        if why:
            got = "refused: " + why
        else:
            mod.run_store(store, ["report", "verify"])
            got = repr(calls)
    except Exception as e:  # 0.1.18's beta-analyze has no allow_store; a guard refusal shows here too
        got = "error %s: %s" % (e.__class__.__name__, e)
    if isinstance(want, list):
        want = repr([(want + ["report", "verify"], want[0])])
    elif got.startswith("refused: ") and want in got:
        want = got
    else:
        want = "refused: ...%s..." % want
    verdict("launcher: " + label, got, want)


try:
    launches("windows, #!/bin/sh, sh.exe in a PATH folder", L["sh"], [SH, fwd(L["sh"])], path=[GIT_USR], files=[SH])
    launches("windows, #!/usr/bin/env sh, sh.exe in a PATH folder", L["env"], [SH, fwd(L["env"])], path=[GIT_USR], files=[SH])
    launches("windows, #!/bin/bash, bash.exe in a PATH folder", L["bash"], [BASH, fwd(L["bash"])], path=[GIT_USR], files=[SH, BASH])
    launches("windows, the launcher as ntpath.realpath gives it (only \\): sh's first argument is its / form", STORE_NT,
             [SH, STORE_ARG], path=[GIT_USR], files=[SH])
    launches("windows, #!/bin/sh, no sh on PATH, Git's bin\\sh.exe beside cmd\\git.exe", L["sh"], [GIT + "\\bin\\sh.exe", fwd(L["sh"])],
             path=[GIT_CMD], files=[GIT_CMD + "\\git.exe", GIT + "\\bin\\sh.exe"])
    launches("windows, #!/bin/sh, no sh on PATH, Git's usr\\bin\\sh.exe beside mingw64\\bin\\git.exe", L["sh"], [SH, fwd(L["sh"])],
             path=[GIT_MINGW], files=[GIT_MINGW + "\\git.exe", SH])
    launches("windows, #!/bin/sh, a sh.cmd in a PATH folder before sh.exe's: the .exe", L["sh"], [SH, fwd(L["sh"])],
             path=[ROOT + "\\a", GIT_USR], files=[ROOT + "\\a\\sh.cmd", SH])
    launches("windows, #!/bin/sh, only a sh.bat on PATH and no git", L["sh"], "no sh.exe was found",
             path=[ROOT + "\\a"], files=[ROOT + "\\a\\sh.bat"])
    launches("windows, #!/bin/sh, a sh.exe in the current folder and one in a PATH folder: the PATH one", L["sh"], [SH, fwd(L["sh"])],
             path=[GIT_USR], files=[".\\sh.exe", SH])
    launches("windows, #!/bin/sh, only .\\sh.exe in the current folder", L["sh"], "no sh.exe was found", files=[".\\sh.exe"])
    launches("windows, #!/bin/sh, sh.exe only in relative PATH entries", L["sh"], "no sh.exe was found",
             path=["bin", "."], files=["bin\\sh.exe", ".\\sh.exe"])
    launches("windows, #!/bin/sh, git.exe only in a relative PATH entry", L["sh"], "no sh.exe was found",
             path=["cmd"], files=["cmd\\git.exe", "bin\\sh.exe", "usr\\bin\\sh.exe"])
    launches("windows, #!/bin/sh, git.exe outside a Git layout, sh.exe in folders above it", L["sh"], "no sh.exe was found",
             path=[ROOT + "\\tools\\x\\cmd"], files=[ROOT + "\\tools\\x\\cmd\\git.exe", ROOT + "\\tools\\bin\\sh.exe", ROOT + "\\bin\\sh.exe"])
    launches("windows, #!/bin/sh, no sh and no git", L["sh"], "no sh.exe was found")
    launches("windows, #!/bin/sh, git.exe but no sh.exe beside it", L["sh"], "no sh.exe was found",
             path=[GIT_CMD], files=[GIT_CMD + "\\git.exe"])
    launches("windows, #!/usr/bin/python3", L["py"], "names no sh or bash", path=[GIT_USR, ROOT + "\\py"], files=[SH, ROOT + "\\py\\python3.exe"])
    launches("windows, #!/bin/sh -e (an argument after the shell)", L["arg"], "names no sh or bash", path=[GIT_USR], files=[SH])
    launches("windows, a launcher that cannot be read", ROOT + "\\plugin\\scripts\\gone", "cannot be read", path=[GIT_USR], files=[SH])
    launches("windows, a launcher without #! runs directly", L["bin"], [L["bin"]], path=[GIT_USR], files=[SH])
    if real_os.name != "nt":
        rl = real_os.path.realpath(L["sh"])  # allow_store gets a real path, as cmd_run passes it
        launches("posix, #!/bin/sh runs directly, as before", rl, [rl], nt=False)

    # no shell: `run` says why and exits 69 (no store launcher), not 70 (internal error); a tool
    # that let it through stops at the next stage (in_git), before anything is written
    try:
        fresh()
        if not hasattr(mod, "allow_store"):
            raise AttributeError("no allow_store")

        def past(p):
            raise RuntimeError("past the launcher check, at in_git")

        mod.in_git = past
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            code = mod.main(["run", work, "--store", L["sh"], "--out", os.path.join(work, "never-made")])
        got = "exit %s: %s" % (code, out.getvalue().strip())
    except Exception as e:
        got = "error %s: %s" % (e.__class__.__name__, e)
    finally:
        mod.in_git = real_in_git
    ok = got.startswith("exit 69: beta-analyze: the store launcher ") and "no sh.exe was found" in got
    verdict("launcher: windows, no sh: run exits 69 with the reason", got, got if ok else "exit 69: beta-analyze: the store launcher ... no sh.exe was found ...")

    # the guard's allowance, after allow_store resolved SH for the #!/bin/sh launcher STORE_NT
    fresh(path=[GIT_USR], files=[SH])
    try:
        mod.allow_store(STORE_NT)
    except Exception:
        pass
    A, B, cl = STORE_ARG, STORE_NT, real_sp.list2cmdline
    full = cl([SH, A, "report", "verify"])
    for label, want, ev, exe, argv in (
            ("its command line", "passes", "subprocess.Popen", SH, full),
            ("[sh, launcher] as a command line", "passes", "subprocess.Popen", SH, cl([SH, A])),
            ("[sh, launcher, ...] as a list (Windows audits only a command line)", "refused", "subprocess.Popen", SH, [SH, A, "report"]),
            ("[sh, the launcher in \\ form] as a command line", "refused", "subprocess.Popen", SH, cl([SH, B, "report"])),
            ("[sh, another script]", "refused", "subprocess.Popen", SH, [SH, fwd(OTHER)]),
            ("[sh, another script, ...] as a command line", "refused", "subprocess.Popen", SH, cl([SH, fwd(OTHER), "report"])),
            ("[sh, -c, ...]", "refused", "subprocess.Popen", SH, [SH, "-c", "echo x"]),
            ("[sh, -c, ...] as a command line", "refused", "subprocess.Popen", SH, cl([SH, "-c", A])),
            ("[sh] alone", "refused", "subprocess.Popen", SH, [SH]),
            ("sh alone as a command line", "refused", "subprocess.Popen", SH, cl([SH])),
            ("the launcher's name run on by its command line", "refused", "subprocess.Popen", SH, cl([SH, A]) + "x"),
            ("another program as argv[0]", "refused", "subprocess.Popen", SH, ["C:\\x\\evil.exe", A]),
            ("another program as argv[0], a command line", "refused", "subprocess.Popen", SH, cl(["C:\\x\\evil.exe", A])),
            ("a bare sh", "refused", "subprocess.Popen", "sh", ["sh", A]),
            ("a bare sh, a command line", "refused", "subprocess.Popen", "sh", cl(["sh", A])),
            ("bash, not the resolved sh", "refused", "subprocess.Popen", BASH, cl([BASH, A])),
            # executable= is the program CreateProcess starts: argv[0] is only text in the command line
            ("executable= a bare sh, the resolved sh's command line", "refused", "subprocess.Popen", "sh", full),
            ("executable= a bare sh.exe, the resolved sh's command line", "refused", "subprocess.Popen", "sh.exe", full),
            ("executable= another sh.exe, the resolved sh's command line", "refused", "subprocess.Popen", ROOT + "\\evil\\sh.exe", full),
            ("executable= another program, the resolved sh's command line", "refused", "subprocess.Popen", ROOT + "\\evil\\evil.exe", full),
            ("executable= cmd.exe, the resolved sh's command line", "refused", "subprocess.Popen", "C:\\Windows\\System32\\cmd.exe", full),
            ("executable= the launcher, the resolved sh's command line", "refused", "subprocess.Popen", B, full),
            ("no executable=", "refused", "subprocess.Popen", None, full),
            ("the #! launcher itself", "refused", "subprocess.Popen", B, cl([B])),
            ("posix_spawn of [sh, launcher]", "refused", "os.posix_spawn", SH, [SH, A]),
            ("posix_spawn of the resolved sh's command line", "refused", "os.posix_spawn", SH, full)):
        args = (exe, argv, {}) if ev == "os.posix_spawn" else (exe, argv, "/", None)
        check("launcher guard (windows, sh resolved): %s" % label, want, ev, args)
finally:
    mod.GUARD["exec"], mod.GUARD["via"] = saved[0], saved[1]
    if hasattr(mod, "LAUNCH"):
        mod.LAUNCH.clear()
        mod.LAUNCH.update(saved[2])
    mod.os, mod.subprocess = real_os, real_sp
    mod.shutil = real_shutil
    mod.in_git = real_in_git
    mod.__dict__.pop("open", None)
print("PLATFORM %s LINK %s" % (real_os.name, "yes" if link else "no"))
print("DONE %d" % n[0])
PY

my $files = T::beta_install();
my ($classic) = grep { $_->{path} eq '$WATCH/$SID.classic.jsonl' } @$files;
my @verdicts = qw(ok ok-trailer ok-unclosed truncated);
push @{ $classic->{jsonl} }, T::row('sweep', 37, writer => 'classic', file => "$T::SID.jsonl", from_off => 999, to_off => 1999,
    boundaries => [ map { { line => 10 + $_, uuid => "u-shaped-$_", ts => T::z(20 + $_), trigger => 'auto', pre => 400000,
                            attributed => 'main', channel => 'classic', verdict => $verdicts[$_] } } 0 .. $#verdicts ]);
my ($alog) = grep { $_->{path} eq '$WATCH/$SID.alerts.jsonl' } @$files;
push @{ $alog->{jsonl} },
    T::row('alert', 38, writer => 'classic', alert_id => 'a05-5678abcd', rule => 'A-05', severity => 'warn',
           key => { session_id => $T::SID, actor => 'main', compaction_seq => 1, nonce => 'f0f00001' }, evidence => { line => 3 }),
    T::row('alert_closed', 39, writer => 'classic', alert_id => 'a05-5678abcd', rule => 'A-05', reason => 'superseded: rule changed in 0.1.3');

{
    needs => [q(cmd:python3)], needs_note => q(tools/beta-analyze is a python3 tool),
    allow_canary => 1,
    files => $files,
    transcript => [ T::prompt(0) ],
    steps => [
        { call => 'code', code => sub { my ($v) = @_; watch::io::mkdir_p("$v->{TMP}/out") } },
        { call => 'cli', argv => [ 'report', '--out', '$TMP/out' ], env => { STORE_TEST_NO_GIT => '1' }, stdout_re => qr/\AREPORT / },
        { call => 'code', code => sub {
              my ($v) = @_;
              require watch::bundle;
              my $in = "$v->{TMP}/beta/inbox";
              watch::io::mkdir_p($in);
              my ($zp) = T::zips_in("$v->{TMP}/out");
              my $z = watch::io::slurp($zp);
              my $e = T::zip_entries($zp);
              my @order = ('README.txt', 'manifest.json', grep { $_ ne 'README.txt' && $_ ne 'manifest.json' } sort keys %$e);
              my $m0 = watch::json::decode($e->{'manifest.json'}{data});
              $got{install} = $m0->{install_id};
              my ($rowsf) = grep { m{\Arows/} } @order;
              $got{rows_n} = () = $e->{$rowsf}{data} =~ /\n/g;
              # remake(file, manifest changes, entry changes, fix the manifest hashes, extra entries)
              my $remake = sub {
                  my ($file, $mch, $ech, $rehash, $extra) = @_;
                  my %d = map { $_ => $e->{$_}{data} } @order;
                  $d{$_} = $ech->{$_} for keys %{ $ech || {} };
                  my $m = watch::json::decode($e->{'manifest.json'}{data});
                  $m->{$_} = $mch->{$_} for keys %{ $mch || {} };
                  if ($rehash) {
                      for my $f (@{ $m->{files} }) { $f->{sha256} = sha::hex256($d{ $f->{name} }); $f->{bytes} = length $d{ $f->{name} } }
                  }
                  $d{'manifest.json'} = watch::json::encode($m) . "\n";
                  my $bytes = watch::bundle::zip([ (map { [ $_, $d{$_} ] } @order), @{ $extra || [] } ], $T::BASE);
                  main::write_file("$in/$file", $bytes, 0600) if defined $file;
                  return $bytes;
              };
              main::write_file("$in/good.zip", $z, 0600);
              main::write_file("$in/good-copy.zip", $z, 0600);
              # The re-sent bundle is newer (the manifest's own `YYYY-MM-DD HH:MM +hhmm` stamp)
              # and carries a config.json with the B.5 default marks: it is the install's latest.
              $got{created0} = $m0->{created};
              my $cfg = '{"available":true,"keys":{"disposable_keep_days":{"class":"num","clamped":false,"default":false,"value":3},'
                      . '"triggers":{"class":"bool","clamped":false,"default":true,"value":true}}}' . "\n";
              $remake->('good-again.zip', { created => '2030-01-02 01:30 +0300' }, { 'config.json' => $cfg }, 1);
              # The other install sent a bundle from a helper without export classes (config.json as
              # `report` writes it then), whatever this branch's core exports.
              $remake->('old-name.zip', { install_id => 'feedfacefeedface', plugin => 'storewatch', schema => 'storewatch-report/1' },
                        { 'config.json' => qq({"available":false,"why":"no-export-classes"}\n) }, 1);
              $remake->('bad-hash.zip', undef, { 'probes.json' => "{\"smoke\":null}\n" });
              (my $hit = $e->{$rowsf}{data}) =~ s/\n\z/\n{"v":1,"ev":"skip","why":"\/Users\/someone\/x"}\n/;
              $remake->('pattern-hit.zip', undef, { $rowsf => $hit }, 1);
              my $zz = $remake->(undef, undef, undef, 0, [ [ 'zz/escape.txt', "x\n" ] ]);
              main::write_file("$in/zip-slip.zip", $zz =~ s{zz/escape\.txt}{../escape.txt}gr, 0600);
              main::write_file("$in/abs-name.zip", $zz =~ s{zz/escape\.txt}{/z/escape.txt}gr, 0600);
              main::write_file("$in/foreign-name.zip", $remake->(undef, undef, undef, 0, [ [ 'notes.txt', "hi\n" ] ]), 0600);
              main::write_file("$in/symlink.zip", $patch->($z, $rowsf, attr => 0120777), 0600);
              main::write_file("$in/oversize.zip", $patch->($z, $rowsf, size => 60 << 20), 0600);
              main::write_file("$in/ratio-bomb.zip", $patch->($z, 'sizes.json', size => 200 * length($e->{'sizes.json'}{data})), 0600);
              main::write_file("$in/junk.zip", "not a zip\n", 0600);
              main::write_file("$in/notes.md", "ignored\n", 0600);
          } },
        # a symlinked inbox file; where links cannot be made (a copy would be a second duplicate of
        # good.zip) the step is not run, and the counts hold one bundle fewer, one refused fewer
        { call => 'code', needs => ['symlinks'], what => 'the inbox link link.zip', code => sub {
              my ($v) = @_;
              my $in = "$v->{TMP}/beta/inbox";
              symlink("$in/good.zip", "$in/link.zip") or die "symlink: $!";
          } },
        { call => 'code', code => sub {
              my ($v) = @_;
              my $in = "$v->{TMP}/beta/inbox";
              $got{in0} = T::tree($in);
              $got{home0} = T::tree($v->{HOME});
              $got{tmp0} = T::tree($v->{TMP});
              # the python's own os.name: a native Windows one ('nt', as on a Windows host under Git Bash's
              # MSYS perl) writes its stdout in text mode and names paths in its own form
              $got{py_os} = $run->('python3', '-I', '-c', 'import os; print(os.name)');
              my $l = main::cli_launcher();
              my $ana = "$v->{TMP}/beta/ana";
              $got{run} = $analyze->('run', $in, '--out', $ana, '--store', $l);
              $got{in1} = T::tree($in);
              $got{home1} = T::tree($v->{HOME});
              $got{tmp1} = T::tree($v->{TMP});
              $got{md} = watch::io::slurp("$ana/BETA-REPORT.md") // '';
              $got{bundles} = { map { $_->{zip} => $_ } @{ $tsv->("$ana/bundles.tsv") } };
              $got{installs} = $tsv->("$ana/installs.tsv");
              $got{alerts} = $tsv->("$ana/alerts.tsv");
              $got{raw} = [ sort(watch::io::list_dir("$ana/raw")) ];
              $got{inst} = [ sort(watch::io::list_dir("$ana/installs")) ];
              $got{wr} = [ map { -s "$ana/installs/$_/WATCH-REPORT.md" ? 1 : 0 } @{ $got{inst} } ];
              $got{tsvs} = [ map { -f "$ana/$_" ? 1 : 0 } qw(bundles.tsv installs.tsv alerts.tsv config-changed.tsv) ];
              $got{mode} = (stat $ana)[2] & 07777;
              $got{again} = $analyze->('run', $in, '--out', $ana, '--store', $l);
              $got{tmp2} = T::tree($v->{TMP});
              # the default DIR is INBOX/../beta-analysis/<stamp>/, so `forget` finds it there
              $got{dflt} = $analyze->('run', $in, '--store', $l);
              $got{tmp3} = T::tree($v->{TMP});
              $got{forget} = $analyze->('forget', $got{install}, $in);
              $got{forget_bad} = $analyze->('forget', 'nope', $in);
              $got{tmp4} = T::tree($v->{TMP});
              # -B: without -I the macOS python3 keeps its bytecode under $HOME/Library/Caches
              $got{noiso} = $run->('python3', '-B', $TOOL, 'run', $in, '--out', "$v->{TMP}/beta/x", '--store', $l);
              $got{nostore} = $analyze->('run', $in, '--out', "$v->{TMP}/beta/y", '--store', "$v->{TMP}/none");
              $got{tmp5} = T::tree($v->{TMP});
              $got{src} = watch::io::slurp($TOOL);
              # 0.1.4 (T-7, review F-4): the verdict mix takes the bundled spec's ok_verdicts, the three
              # of 0.1.3 only without a usable list: the tool copied beside a spec whose list differs
              # from that fallback, and beside one with no list, over the install's bundle alone
              for my $k (qw(list none)) {
                  my $fr = "$v->{TMP}/spec-$k";
                  watch::io::mkdir_p("$fr/tools");
                  watch::io::mkdir_p("$fr/plugin/assets");
                  watch::io::mkdir_p("$fr/inbox");
                  main::write_file("$fr/tools/beta-analyze", watch::io::slurp($TOOL), 0700);
                  main::write_file("$fr/plugin/assets/handoff-spec.json",
                                   watch::json::encode($k eq 'list' ? { ok_verdicts => [ 'ok', 'truncated' ] } : {}) . "\n", 0600);
                  main::write_file("$fr/inbox/good.zip", watch::io::slurp("$in/good.zip"), 0600);
                  my $sr = $run->('python3', '-I', "$fr/tools/beta-analyze", 'run', "$fr/inbox", '--out', "$fr/ana", '--store', $l);
                  $got{"spec_$k"} = { exit => $sr->{exit}, err => $sr->{err}, md => watch::io::slurp("$fr/ana/BETA-REPORT.md") // '' };
              }
              if (-f "$REPO/tests/fixtures/beta/cases.json") {
                  my $fin = "$v->{TMP}/fx/inbox";
                  $got{fx_cases} = $render_fixtures->("$REPO/tests/fixtures/beta", $fin, $T::BRAND);
                  $got{fx_run} = $analyze->('run', $fin, '--out', "$v->{TMP}/fx/ana", '--store', $l);
                  $got{fx} = { map { $_->{zip} => $_ } @{ $tsv->("$v->{TMP}/fx/ana/bundles.tsv") } };
                  # AT-WB-14 on the fixture: good-1.zip rendered under an old plugin name is valid
                  my $fo = "$v->{TMP}/fx-old/inbox";
                  $render_fixtures->("$REPO/tests/fixtures/beta", $fo, 'storewatch');
                  unlink(grep { !m{/good-1\.zip\z} } map { "$fo/$_" } watch::io::list_dir($fo));
                  $got{fx_old_run} = $analyze->('run', $fo, '--out', "$v->{TMP}/fx-old/ana", '--store', $l);
                  $got{fx_old} = { map { $_->{zip} => $_ } @{ $tsv->("$v->{TMP}/fx-old/ana/bundles.tsv") } };
              }
          } },
        # the check's links: lnk to a folder three below it, lnk-dev to /dev
        { call => 'code', needs => ['symlinks'], what => "the null-device check's links lnk and lnk-dev", code => sub {
              my ($v) = @_;
              my $w = "$v->{TMP}/nul-guard";
              watch::io::mkdir_p("$w/deep/a/b/c");
              symlink("$w/deep/a/b/c", "$w/lnk") or die "symlink: $!";
              symlink('/dev', "$w/lnk-dev") or die "symlink: $!";
          } },
        { call => 'code', code => sub {
              my ($v) = @_;
              my $w = "$v->{TMP}/nul-guard";
              watch::io::mkdir_p($w);
              main::write_file("$w/check.py", $NUL_GUARD_PY, 0600);
              # the launchers the check starts (it runs none of them)
              my %head = (sh => '#!/bin/sh', env => '#!/usr/bin/env sh', bash => '#!/bin/bash', py => '#!/usr/bin/python3',
                          arg => '#!/bin/sh -e', bin => 'MZ not a script');
              main::write_file("$w/store-$_", "$head{$_}\nexit 0\n", 0700) for sort keys %head;
              main::write_file("$w/other.sh", "#!/bin/sh\nexit 0\n", 0700);
              my $pyc0 = -e "$REPO/tools/__pycache__" ? 1 : 0;
              $got{nul_guard} = $run->('python3', '-I', '-B', "$w/check.py", $TOOL, $w);
              $got{nul_pyc} = !$pyc0 && -e "$REPO/tools/__pycache__" ? 1 : 0;
          } },
    ],
    expect => sub {
        my ($E) = @_;
        # A native Windows python (os.name 'nt': a Windows CPython started by Git Bash's MSYS perl)
        # writes its stdout in text mode, each line ending "\r\n", and names paths in its own form
        # (C:\...\beta\ana: realpath and os.path.join give `\`). Its output is read with "\r\n" as the
        # line end and the tool's path lines with `\` as `/`; any other python's is read as written,
        # so a stray "\r" or `\` there still fails.
        (my $pyos = $got{py_os}{out} // '') =~ s/\r?\n\z//;
        my $nt = $pyos eq 'nt';
        $E->ok(($pyos =~ /\A[a-z]+\z/ ? 1 : 0), "the python names its os.name ($pyos)");
        my ($ana_line) = ($got{run}{out} // '') =~ /^ANALYSIS (.*?)\r?$/m;
        $E->ok(((($ana_line // '') =~ ($nt ? qr/\A[A-Za-z]:\\/ : qr{\A/})) ? 1 : 0),
               "ANALYSIS names DIR in the python's own path form (os.name $pyos: @{[ $ana_line // 'missing' ]})");
        for my $k (grep { ref $got{$_} } qw(run again dflt forget forget_bad nul_guard)) {
            next unless $nt && defined $got{$k}{out};
            $got{$k}{out} =~ s/\r\n/\n/g;
            $got{$k}{out} =~ s{^((?:ANALYSIS|REPORT|FILE|FOLDER|MENTIONS) )(.*)$}{$1 . ($2 =~ tr|\\|/|r)}gme;
        }
        my $r = $got{run};
        $E->is($r->{exit}, 0, "run exit 0 ($r->{err})");
        $E->is($r->{err}, '', 'run stderr empty');
        my $o = $r->{out};
        my $has = sub { my ($s, $re, $msg) = @_; $E->ok(($s =~ $re ? 1 : 0), $msg) };
        # symlinks: with no link.zip (the link step not run) the inbox holds one bundle fewer, one refused fewer
        my ($nb, $nr) = $E->met('symlinks') ? (14, 8) : (13, 7);
        $has->($o, qr/^BUNDLES $nb: 3 valid, 2 quarantined, $nr refused, 1 duplicate, 0 unverified$/m, "bundle counts ($o)");
        my $kept = 2 * $got{rows_n};
        $has->($o, qr/^INSTALLS 2, ROWS $kept \($got{rows_n} duplicate rows dropped\)$/m, 'rows dedupe across bundles of one install only');
        my %want = ('zip-slip.zip' => qr/\A'\.\.' in name/, 'abs-name.zip' => qr/\Aabsolute name/, 'symlink.zip' => qr/\Asymlink rows\//,
                    'oversize.zip' => qr/\Aentry over 50 MB/, 'ratio-bomb.zip' => qr/\Acompression ratio over 100 sizes\.json/,
                    'foreign-name.zip' => qr/\Aname outside the bundle names notes\.txt/, 'junk.zip' => qr/\Anot a zip/,
                    ($E->met('symlinks') ? ('link.zip' => qr/\Anot a regular file/) : ()));
        for my $zn (sort keys %want) {
            my $b = $got{bundles}{$zn} || {};
            $E->is($b->{status} // '', 'refused', "$zn refused");
            $has->($b->{note} // '', $want{$zn}, "$zn reason ($b->{note})");
            $has->($o, qr/^REFUSED \Q$zn\E \(/m, "$zn REFUSED line");
        }
        $E->is($got{bundles}{'bad-hash.zip'}{status} // '', 'quarantined', 'bad hash quarantined');
        $has->($got{bundles}{'bad-hash.zip'}{note} // '', qr/sha256: probes\.json/, 'bad hash reason');
        $E->is($got{bundles}{'pattern-hit.zip'}{status} // '', 'quarantined', 'pattern hit quarantined');
        $has->($got{bundles}{'pattern-hit.zip'}{note} // '', qr/pattern abs-path: rows\//, 'pattern hit reason');
        $has->($o, qr/^QUARANTINED pattern-hit\.zip \(.*P0/m, 'QUARANTINED line says P0');
        $E->is($got{bundles}{'good.zip'}{status} // '', 'duplicate', 'byte-identical zip is a duplicate');
        $E->is($got{bundles}{$_}{status} // '', 'valid', "$_ valid") for qw(good-copy.zip good-again.zip old-name.zip);
        $E->is(scalar @{ $got{raw} }, 3, 'only the valid bundles are extracted');
        $E->is(join(',', @{ $got{inst} }), join(',', sort($got{install}, 'feedfacefeedface')), 'one folder per install');
        $E->is(join(',', @{ $got{wr} }), '1,1', 'each install has its watch report');
        $E->is(join(',', @{ $got{tsvs} }), '1,1,1,1', 'the TSVs are written');
        $E->mode_is($got{mode}, 0700, 'DIR is 0700');
        my $md = $got{md};
        for my $h ('# Closed beta report', '## Per install', '## Installs by setup', '## cc versions seen', '## OS',
                   '## Runtime', '## Seat state (compactions)', '## Trigger mix and idle share',
                   '## Verdict mix, shaped main compactions', '## tokens_before at main compactions (to scale)',
                   '## Alerts by rule', '## watch_error classes (stage/class)', '## Watcher overhead p95 per hook',
                   '## Config changed from default', '## Notice and watcher off') {
            $has->($md, qr/^\Q$h\E$/m, "BETA-REPORT has $h");
        }
        $has->($md, qr/^## Benefit bars$/m, "BETA-REPORT has ## Benefit bars");
        $has->($md, qr/^- Bundles: $nb \(3 valid, 2 quarantined, $nr refused at intake, 1 duplicate, 0 unverified\)$/m, 'header counts');
        $has->($md, qr/^\| Uptake \| >=3 installs each return >=1 valid bundle \| 2 \| FAIL \|$/m, 'uptake bar');
        $has->($md, qr/^\| Bundle validity \| .* \| 3 of @{[ $nb - 1 ]} valid, 2 quarantined \| FAIL \|$/m, 'validity bar');
        $has->($md, qr/^\| Ease \| .* \| p95 \d+\.\d s \| PASS; friend answers: owner review \|$/m, 'ease bar from the manifests');
        my $d0 = '?';
        if (($got{created0} // '') =~ /\A(\d{4})-(\d\d)-(\d\d) (\d\d):(\d\d) ([+-])(\d\d)(\d\d)\z/) {
            my $t = watch::io::timegm(0, $5, $4, $3, $2 - 1, $1) - ($6 eq '-' ? -1 : 1) * ($7 * 3600 + $8 * 60);
            my @g = gmtime $t;
            $d0 = sprintf('%04d-%02d-%02d', $g[5] + 1900, $g[4] + 1, $g[3]);
        }
        $has->($md, qr/^- Bundle dates \(created, UTC\): \Q$d0\E \.\. 2030-01-01$/m, "date range from the manifests' own stamps ($got{created0})");
        $has->($md, qr/^\| disposable_keep_days \| 1 \| 1 \|$/m, "config changed from default, from the install's latest bundle");
        $has->($md, qr/^\| triggers \| 0 \| 1 \|$/m, 'a key at its default counts as not changed');
        $has->($md, qr/^- Installs without export classes in config\.json: 1$/m, 'the other install has no export classes');
        $has->($md, qr/^Quarantined bundles are P0 bugs/m, 'quarantine note');
        $has->($md, qr/^\| auto \| \d+ \|$/m, 'trigger mix row');
        $has->($md, qr/^- \Q$got{install}\E [a-z0-9_.:-]+ A-01 critical session [0-9a-f]{12} nonce f0f00001 line 3$/m, 'per-alert line to ask about');
        $has->($md, qr/\| \Q$got{install}\E \| 3 \| /m, 'per-install row counts its bundles (two valid, one duplicate)');
        # T-5: the four shaped main compactions of each install; ok-unclosed is an ok verdict
        $has->($md, qr/^## Verdict mix, shaped main compactions\n\n- 75% ok\/ok-trailer\/ok-unclosed of 8$/m, 'verdict mix: 3 of 4 ok per install, ok-unclosed counted');
        $has->($md, qr/^\| $_ \| 2 \|$/m, "verdict $_ counted once per install") for @verdicts;
        # T-6: the closed A-05 is not an open alert; it is counted by its close reason
        my ($by_rule) = $md =~ /^## Alerts by rule\n\n(.*?)\n\n/ms;
        $E->is($by_rule // '', "| Value | Alerts |\n|---|---|\n| A-01 | 2 |", 'alerts by rule: the open ones only');
        $has->($md, qr/^## Alerts closed, by reason\n\n\| Value \| Alerts \|\n\|---\|---\|\n\| superseded: rule changed in 0\.1\.3 \| 2 \|$/m, 'closed alerts by reason');
        $has->($md, qr/^\| \Q$got{install}\E \|(?: [^|]* \|){9} 1 \|/m, 'per-install alerts: the open one');
        $has->($md, qr/^- \Q$got{install}\E a05-5678abcd A-05 warn session [0-9a-f]{12} nonce f0f00001 line 3 \(closed: superseded: rule changed in 0\.1\.3\)$/m,
               'the closed alert stays in the list to ask about, marked closed with its reason');
        my %st = map { ($_->{alert_id} => $_->{state}) } grep { $_->{install_id} eq $got{install} } @{ $got{alerts} || [] };
        $E->is($st{'a05-5678abcd'} // 'missing', 'closed: superseded: rule changed in 0.1.3', 'alerts.tsv: the closed alert, its state with the reason');
        my @open = grep { $_ ne 'a05-5678abcd' } sort keys %st;
        $E->is(join(',', map { $st{$_} } @open), 'open', 'alerts.tsv: the other alert is open');
        $E->ok(($md !~ m{/U[s]ers/|/h[o]me/} ? 1 : 0), 'no path in BETA-REPORT');
        # deletes nothing, writes only under DIR
        $E->is(watch::json::encode($got{in1}), watch::json::encode($got{in0}), 'INBOX unchanged');
        $E->is(watch::json::encode($got{home1}), watch::json::encode($got{home0}), 'HOME unchanged');
        my @gone = grep { !exists $got{tmp1}{$_} || $got{tmp1}{$_} ne $got{tmp0}{$_} } keys %{ $got{tmp0} };
        $E->is(join(',', @gone), '', 'no file changed or removed');
        my @new = grep { !exists $got{tmp0}{$_} && !m{\Abeta/ana/} } keys %{ $got{tmp1} };
        $E->is(join(',', @new), '', 'new files only under DIR');
        $E->is($got{again}{exit}, 73, 'a DIR that is not empty is refused');
        $has->($got{again}{out}, qr/\AREFUSED: DIR exists and is not an empty folder/, 'refusal line');
        $E->is(watch::json::encode($got{tmp2}), watch::json::encode($got{tmp1}), 'the refused run wrote nothing');
        $E->is($got{dflt}{exit}, 0, 'default DIR run');
        $has->($got{dflt}{out}, qr{^ANALYSIS \S+/beta/beta-analysis/\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d$}m, 'default DIR is INBOX/../beta-analysis/<stamp>');
        # forget lists and removes nothing
        my $f = $got{forget};
        $E->is($f->{exit}, 0, 'forget exit 0');
        $has->($f->{out}, qr/^FILE \S+\/good\.zip$/m, 'forget lists good.zip');
        $has->($f->{out}, qr/^FILE \S+\/good-again\.zip$/m, 'forget lists the re-sent bundle');
        $has->($f->{out}, qr/^FILE \S+\/pattern-hit\.zip$/m, 'forget lists a quarantined bundle of the install too');
        $E->ok(($f->{out} !~ /old-name\.zip|feedface|\/junk\.zip|\/link\.zip/ ? 1 : 0), 'forget lists no other install and no unreadable zip');
        $has->($f->{out}, qr{^FOLDER \S+/installs/\Q$got{install}\E$}m, 'forget lists the install folder');
        $has->($f->{out}, qr{^FOLDER \S+/raw/[0-9a-f]{8}$}m, 'forget lists the raw folders');
        $has->($f->{out}, qr{^MENTIONS \S+/BETA-REPORT\.md$}m, 'forget lists the pooled files');
        $has->($f->{out}, qr/^REMOVED NOTHING/m, 'forget says it removed nothing');
        $E->is($got{forget_bad}{exit}, 64, 'forget with a bad id is a usage error');
        $E->is(watch::json::encode($got{tmp4}), watch::json::encode($got{tmp3}), 'forget changed nothing');
        $E->is($got{noiso}{exit}, 64, 'without -I the tool refuses');
        $E->is($got{nostore}{exit}, 69, 'no store launcher: exit 69');
        $E->is(join(',', sort grep { !exists $got{tmp4}{$_} } keys %{ $got{tmp5} }), '', 'the refused runs wrote nothing');
        # no network, no model, no delete (static)
        my $src = $got{src};
        $E->ok(($src !~ /^\s*(?:import|from)\s+(?:socket|urllib|http|ssl|ftplib|smtplib|asyncio|xmlrpc|telnetlib|poplib|imaplib|webbrowser|requests)\b/m ? 1 : 0), 'no network module');
        $E->ok(($src !~ /\b(?:os|shutil)\.(?:remove|unlink|rmdir|removedirs|rmtree|rename|replace|truncate|system|popen)\s*\(/ ? 1 : 0), 'no delete or shell call');
        my $calls = () = $src =~ /\bsubprocess\.(?:run|Popen|call|check_call|check_output)\(/g;
        $E->is($calls, 1, 'one process call (the store launcher)');
        $E->ok(($src =~ /sys\.addaudithook\(_audit\)/ ? 1 : 0), 'the audit guard is installed');
        $E->ok(($src !~ /\b(?:claude|codex|anthropic|openai)\b/i ? 1 : 0), 'no model client named');
        # 0.1.4 (T-7): the verdict mix counts and names the bundled spec's ok_verdicts (T-5 above checks
        # the shipped spec's output), the three of 0.1.3 only without a list
        for my $k (qw(list none)) {
            my $sr = $got{"spec_$k"} || {};
            $E->is($sr->{exit}, 0, "spec $k: run exit 0 ($sr->{err})");
        }
        $has->($got{spec_list}{md}, qr/^- 50% ok\/truncated of 4$/m, "a spec listing ok and truncated: 2 of the install's 4 shaped compactions ok, by that list");
        $has->($got{spec_none}{md}, qr/^- 75% ok\/ok-trailer\/ok-unclosed of 4$/m, 'a spec with no list: the three of 0.1.3');
        # The fixture zips (tests/fixtures/beta), once that folder is on the branch
        if ($got{fx_cases}) {
            $E->is($got{fx_run}{exit}, 0, "fixture run exit 0 ($got{fx_run}{err})");
            for my $zn (sort keys %{ $got{fx_cases}{zips} }) {
                my $c = $got{fx_cases}{zips}{$zn};
                my $want = $c->{intake} eq 'refuse' ? 'refused' : $c->{verify};
                my $st = $got{fx}{$zn}{status} // '';
                my $dup = $c->{dedupe_with} ? $got{fx}{ $c->{dedupe_with} }{status} // '' : '';
                $E->ok(($st eq $want || ($want eq 'valid' && $st eq 'duplicate') ? 1 : 0), "fixture $zn: $st, want $want");
                $E->ok((($st eq 'duplicate') ^ ($dup eq 'duplicate') ? 1 : 0), "fixture $zn dedupes with $c->{dedupe_with}") if $c->{dedupe_with};
            }
            $E->is($got{fx_old_run}{exit}, 0, "old-name fixture run exit 0 ($got{fx_old_run}{err})");
            $E->is($got{fx_old}{'good-1.zip'}{status}, 'valid', 'AT-WB-14: fixture good-1.zip under an old plugin name is valid');
        }
        # the null device: the platform's in every form CPython gives passes, nothing else does
        my $ng = $got{nul_guard} || {};
        $E->is($ng->{exit}, 0, "null-device check exit 0 ($ng->{err})");
        $E->is($got{nul_pyc}, 0, 'loading the tool as a module writes no tools/__pycache__');
        my @ngl = split /\n/, $ng->{out} // '';
        my @res = grep { /\A(?:PASS|FAIL) / } @ngl;
        $E->ok((/\APASS / ? 1 : 0), "null device: $_") for @res;
        my ($done) = map { /\ADONE (\d+)\z/ ? $1 : () } @ngl;
        # every check ran: COMMON of them everywhere, POSIX more on a POSIX python, LINK more where
        # the link step ran (a Windows python runs the POSIX ones on no host)
        my ($plat, $link) = map { /\APLATFORM (\S+) LINK (yes|no)\z/ ? ($1, $2) : () } @ngl;
        my ($COMMON, $POSIX, $LINK) = (192, 13, 3);
        $E->is($plat // 'missing', $pyos, "null-device check: its PLATFORM is the python's os.name");
        my $posix = ($plat // '') ne 'nt';
        my $want_n = $COMMON + ($posix ? $POSIX : 0) + ($posix && ($link // '') eq 'yes' ? $LINK : 0);
        $E->is($link // 'missing', ($posix && $E->met('symlinks')) ? 'yes' : 'no', "null-device check: its links where the link step ran (python $plat)") if defined $plat;
        $E->ok((defined $done && $done == @res && $done == $want_n ? 1 : 0),
               "null-device check ran to the end (DONE @{[ $done // 'missing' ]}, @{[ scalar @res ]} results, want $want_n on @{[ $plat // 'missing' ]})");
    },
};
