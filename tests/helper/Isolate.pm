package Isolate;
# tests/helper/Isolate.pm: the one isolation rule of the Perl test runners (tests/helper/run.pl
# and the watch driver tests/helper/cases/watch/_driver/run-watch.pl), the Perl twin of
# tools/lib/isolate.py (an earlier incident: a planted hook run with the real HOME wiped a
# user's settings). Core Perl only.
#
# Load it before anything changes %ENV: the real homes and the real Claude Code binaries are read
# once, at load.
#
# Two layers: the text rule below (problems, path_problems, link_problems: what an env value,
#   a whole argv word, a cwd or a path this process writes says, read before anything starts) and
#   the OS write sandbox (sandbox_argv: macOS sandbox-exec, Linux bwrap), which holds what no text
#   rule reads (a path split across shell code, a script's or stub's body, a link a child makes)
#   for the children the runners start in it: every child but a helper run (a start of a
#   launcher the runner staged, known by identity), a nested runner and the runners' own tools,
#   since macOS refuses to start a set-uid program (ps, which the helper reads process start times
#   with) inside a sandbox. The runners' own in-process code and the helper runs are held by the
#   text rule (with the trees check of the folders a sandboxed child could write) alone: a setup
#   write per path (path_problems), a lib step (in-process code) and a start outside the sandbox
#   by tree_problems over those folders first (run.pl's inproc_guard and child_guard); Windows
#   has no sandbox here, so there the text rule is the only layer.
# isolate_env(base, readonly => [dirs], own_tmp => 1, no_xdg => 1) -> {home, stub, mark}: this
#   process's own %ENV as every in-process step and every child gets it: HOME, XDG_CONFIG_HOME and
#   USERPROFILE (on MSYS its Windows spelling) name base/home (made, with .config; with no_xdg,
#   XDG_CONFIG_HOME goes instead, as HOME-GUARD's drop_env takes every XDG_* name: a child then
#   reads base/home/.config by its HOME, the same folder), CLAUDE_CONFIG_DIR,
#   CLAUDECODE and every other CLAUDE_* and ANTHROPIC_* name are gone, so is a variable whose value
#   (or PATH part) lies in or names a real home's .claude or .config and such a PATH folder, a
#   TMPDIR, TMP or TEMP in a real home (with own_tmp: every one) becomes base/tmp, on Windows an
#   APPDATA or LOCALAPPDATA there becomes base/home/AppData/Roaming or Local, any other value
#   but PATH that names a path in a real home outside readonly and this checkout is gone, and
#   base/stub-bin comes first on PATH, holding a `claude` that appends a line to
#   base/stub-bin/claude-called (made here; never through a link put in its place) and exits 1.
# problems(env, roots, argv, cwd) -> [why] for a child about to start with env (a hash ref):
#   - HOME is required (with none a child takes the account's own home); on Windows (MSYS,
#     Cygwin, MSWin32) USERPROFILE is required too: a Windows program takes its profile from it;
#   - HOME, USERPROFILE, XDG_CONFIG_HOME and CLAUDE_CONFIG_DIR, when set, are allow-listed: no
#     `.` or `..` part, and every form of the value (the text as given, a relative one against
#     the child's cwd, and its real path: real_path, every link on the way followed, a dangling
#     one too) lies in one of roots, compared by whole path parts (roots: the folders the caller
#     made);
#   - and, the second check, by identity (stat's dev and ino, so letter case and links do not
#     matter): the value is no real home, and neither it nor a folder above it is a real home's
#     .claude or .config;
#   - what lies under each of those folders: every link in its tree (HOME/.claude, HOME/.config,
#     a deeper HOME/.claude/handoffs) resolves inside roots (tree_problems), so a write the child
#     makes under its home never goes through a link to a real .claude;
#   - every other absolute path the child is given (an env value or a PATH part of one, an argv
#     word, its cwd) that lies in roots by its text lies there by its real path too (a case's
#     $TMP/hr that links out is refused as a handoff root);
#   - argv[0] (found on the child's PATH when it has no slash) is no real Claude Code binary and
#     no argv word names one, unless allow_claude is given (the explicit opt-in);
#   - unless allow_claude: the first claude on the child's PATH is no real Claude Code binary
#     and, when it is not a stub, lies in roots (a case's own fake claude in its $TMP); no env
#     value, PATH part or argv word lies in (an absolute path, by identity of each folder up
#     from it, as written and with its `..` parts resolved) or names (its text, any letter case)
#     a real home's .claude or .config: a case's CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT, LOG_DIR,
#     DISPOSABLE_ROOT or --root cannot point the helper there;
#   - a prune dry run's --root (no --apply in any spelling Getopt::Long takes: it writes nothing
#     there) is a read root, held by the real-home rule alone; every other --root is a write root,
#     and so is a write flag spelled -root or +root (write_roots, _opt_word);
#   - root_problems: each write root (write_roots: every place the helper reads one, settings.pm's
#     dir options as CLAUDE_PLUGIN_OPTION_<KEY>, as an argv flag in any spelling, `--f v` or
#     `--f=v`, in the child's settings file and as a named plugin's manifest default (its file
#     options there, a program it runs and a file it reads, go to the real-home rule below);
#     CLAUDE_PLUGIN_DATA, STORE_RECORD_DIR, STORE_TEST_TRACE, STORE_TEST_ANSWER_OUT, STORE_RECORD_NOTE, STORE_RECORD_FAULT,
#     GIT_DIR, GIT_WORK_TREE and git's other
#     repository places; --to, --out, --dir), read as the helper reads it (child_path: `~` from the
#     child's HOME, a relative one against its cwd, `..` by text; on Windows a drive-form store
#     root through the test drive stand-in of a test-stage Perl helper, seam_root, but never
#     prune's --root nor any root of the watch and report subcommands), passes path_problems
#     (in roots by text and real path) and has no link under it that resolves outside roots; a
#     cwd in roots
#     finds no repository that leads out of them (git_problems); and, unless allow_claude, no other
#     env value or PATH-list part (PATH's own folders are read, never written), argv word (but
#     argv[0], the program run; a relative piece read from the cwd too: word_forms) or cwd lies in
#     a real home (in_real_home) unless it lies in roots or in readonly (and this checkout,
#     $REPO_DEFAULT) by its text and its real path;
#   - trees => [dirs] (a start outside the OS sandbox): every link in those folders' trees
#     resolves inside roots;
#   - a value's absolute paths are read from it and from each piece after a separator (`=`, `,`,
#     a quote, a blank), each split on `:` (abs_parts); on Windows (MSYS, Cygwin) on `;` too, and
#     a drive-form value or part (C:\x, C:/x) is read in its POSIX spelling; one with no POSIX
#     spelling is refused (fail closed).
#   It reads env values, argv words and the helper's settings and manifest files, not shell code:
#   `cd <home> && printf x > .claude/settings.json` passes it, and only the OS sandbox holds such
#   a child.
#   A real home is the HOME and USERPROFILE this process was loaded with, the account's home
#   (getpwuid; on Windows also the profile Windows keeps, win_profiles, never from HOME or
#   USERPROFILE) and ISOLATE_REAL_PROFILE when a parent passes one on (the Windows kit's
#   isolated_env: the user's profile; isolate_env keeps it, the real-home rule does not read
#   its value); a real Claude Code binary is CLAUDE_CODE_EXECPATH, <home>/.local/bin/claude,
#   each <home>/.local/share/claude/versions/* and the first claude on the PATH this process was
#   loaded with, except a stub (a file whose head says "stub: a ... claude call").
# guard(env, what, roots, argv, %o) dies "refused to start <what>: <why>" when problems has any.
# path_problems(p, roots, what => text, nofollow => 1) -> [why] for a path a runner itself is
#   about to write, make, copy to, append to, touch or chmod (a setup step's): absolute, inside
#   roots by its text (`..` taken by text) and by its real path (every link on the way followed,
#   the last part too unless nofollow), no real home and in no real .claude or .config, and, when
#   it is a regular file with more than one name, no name of it outside roots (hardlink_problems).
#   A write through a link that leaves roots, or through a hard link to a file outside, is so
#   refused.
# link_problems(link, target, roots) -> [why] for a link about to be made: its own place
#   (nofollow) and its target (a relative one read from the real path of the link's folder) both
#   pass path_problems, so a link out of roots is refused when it is made.
# path_guard(p, what, roots, %o) and link_guard(link, target, what, roots) die
#   "refused <what>: <why>" when those have any.
# real_path(p, cwd) -> p with every link followed (path_problems' and problems' real path).
# tree_problems(dir, roots, max) -> [why]: a link under dir that resolves outside roots, and a
#   regular file under it with a name outside roots (a hard link: hardlink_problems).
# hardlink_problems([[path, "dev:ino", nlink]...], roots) -> [why]: a regular file with more than
#   one name (st_nlink > 1) is written through only when every name lies in roots (names_in
#   counts its names there): a hard link at a path in the work dirs to a file outside (a real
#   .claude/settings.json) passes every link check, and a write (truncate) or an append through it
#   changes that file. A file the run linked inside its own work dirs (the helper's link() lock
#   fallback, a local git clone) passes, so no record of what the run made is needed. On Windows
#   (NTFS) a Perl stat gives the link count too; not run there yet.
# names_in(roots, {"dev:ino" => 1}, max) -> {"dev:ino" => names in roots}, undef past max entries.
# is_real_home(path) -> 1 when path is a real home (as written, or the same folder by identity).
# in_real_home(path) -> the real home path is or lies in (each folder up, by identity or text).
# work_base_problems(path) -> [why] for a folder a runner makes its work dirs in (run.pl
#   --repo-tmp): no link, no real home, in no real .claude or .config, holding no real home (it
#   is then pinned and may be named like the read-only checkout; the note at the sub).
# abs_parts(value) -> ([absolute POSIX parts], [drive forms with no POSIX spelling]).
# git_problems(dir, roots) -> [why] for git run in dir: the repository it finds (searched up
#   through roots) is a folder or gitfile whose real path, commondir, core.worktree and
#   include.path lie in roots. git_ceiling(roots) -> the GIT_CEILING_DIRECTORIES that stops git's
#   search at their top.
# sandbox_kind() -> 'sandbox-exec', 'bwrap' or undef. sandbox_argv(argv, writable, readonly =>
#   [dirs], marks => [files]) -> argv in the OS write sandbox: writes only in writable (and
#   /dev/null, /dev/zero, /dev/fd/*, a terminal's output), never in the readonly folders in them
#   (a mark there takes data only), no ioctl on a terminal (TIOCSTI), no socket out or in, none
#   of @NO_EXEC run (launchctl, osascript, open, at, batch, crontab and the like: they ask a
#   process outside the sandbox to run code), and (bwrap) its processes end with its first one;
#   runs anything else, reads anything; a writable folder that is or holds a real home or lies in
#   its .claude or .config dies, and so does one that is a link or a pinned root no longer the
#   folder pinned. Each writable folder's own entry is not writable (macOS: a deny of its literal
#   path; bwrap: a bind mount, which cannot be removed or renamed), so a child cannot remove the
#   folder and put a link in its place.
# pin_root(dir), unpin_root(dir), pin_scope(dir), pin_problems(paths...): a writable root's identity
#   when the runner made it (the note at pin_root below); every check given a pinned root, a path
#   in one or a folder above one refuses when it is no longer that folder. Not held: a write a process outside the sandbox makes for the
#   child through another channel left open (macOS mach services), and a set-uid program (macOS
#   will not start one inside: ps fails there). mark => [deny, open] (sandbox_mark) puts the run's
#   mark in the profile: the first file may not be read in the sandbox.
# sandbox_mark(dir) -> [deny, open]: two files made in dir (a folder no sandboxed child may write);
#   reap_marked(mark) -> how many processes it killed: (macOS) every process of this account whose
#   sandbox denies reading the first while it allows reading the second, one that left its
#   session too (setsid, posix_spawn's POSIX_SPAWN_SETSID or SETPGROUP); dies when one does not
#   stop or the reaper fails. A sandbox cannot be left, so the mark finds what a kill by process
#   group misses; tools/lib/isolate.py --reap-loop asks sandbox_check of each pid (a coprocess
#   started once). Not needed for bwrap (--unshare-pid) and Windows (no sandbox).
# write_roots(env, argv, cwd), child_path(v, env, cwd), word_forms(v, env, cwd, rel),
#   seam_root(v, env, argv, cwd), seam_helper(env, argv, cwd): the pieces of root_problems
#   above. msys_canon(p): on Windows a POSIX path in its one mount-table
#   spelling (Git Bash's /c/... drive form and the /tmp mount form agree; child_path's result
#   and each root's forms). win_profiles(): the account's profile as Windows keeps it.
# add_real_home(h): h counts as a real home from now on (what _init does for each home it reads;
#   run.pl's AT-RN self-test adds a stand-in whose path holds a blank, under local copies).
use strict;
use warnings;
use Cwd ();
use POSIX ();

our $WINDOWS = ($^O eq 'msys' || $^O eq 'cygwin' || $^O eq 'MSWin32') ? 1 : 0;
our $STUB_RE = qr/stub: a (?:planted )?claude call/;
our $STRIP_RE = qr/\A(?:CLAUDE_|ANTHROPIC_|CLAUDECODE\z)/;
our (@REAL_HOMES, %REAL_IDS, %CFG_IDS, %CLAUDE_IDS, @CLAUDE_PATHS);
# the writable roots the runner pinned (pin_root): lexnorm text => {id => "dev:ino", real => path}
our %PINS;
# the folders a child is told to write in (the helper's roots, its trace and record folders,
# git's repository places) and the argv flags that name one: each must lie in the work dirs
# (tools/lib/isolate.py WRITE_ROOT_KEYS and WRITE_ROOT_FLAGS: the same lists)
# The helper's own tables (plugin/helper/lib/settings.pm): @OPTION_ROOT_KEYS are its option keys
# of type dir (the folders it writes in), @OPTION_READ_KEYS those of type file (queue_cmd, a
# program it runs; otel_log_path, a file it reads): the real-home rule holds those. Each is read
# from a flag (--<key> with dashes or with underscores, and FLAG_ALIAS's --root, --log-dir,
# --disposable-root), from CLAUDE_PLUGIN_OPTION_<KEY>, from the settings file's pluginConfigs
# options and from the manifest's userConfig default. The skills add --to, --out and --dir, git
# --git-dir and --work-tree. tools/lib/test_isolate.py holds these lists equal to settings.pm's
# and to isolate.py's.
our @OPTION_ROOT_KEYS = qw(handoff_root log_dir disposable_root);
our @OPTION_READ_KEYS = qw(queue_cmd otel_log_path);
our @WRITE_ROOT_KEYS = ((map { 'CLAUDE_PLUGIN_OPTION_' . uc } @OPTION_ROOT_KEYS),
                        qw(CLAUDE_PLUGIN_DATA STORE_RECORD_DIR STORE_TEST_TRACE STORE_TEST_ANSWER_OUT STORE_RECORD_NOTE STORE_RECORD_FAULT GIT_DIR GIT_WORK_TREE
                           GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR));
our @WRITE_ROOT_FLAGS = ('--root', (map { my $d = $_ =~ tr/_/-/r; ("--$d", ($d ne $_ ? ("--$_") : ())) } @OPTION_ROOT_KEYS),
                         qw(--to --out --dir --git-dir --work-tree));
# the env names whose folders a child reads programs from, never writes as a root: their parts may
# lie in a real home (a user's ~/.local/bin)
our %READ_LIST_KEYS = map { $_ => 1 } qw(PATH);
our %HOME_KEYS = map { $_ => 1 } qw(HOME USERPROFILE XDG_CONFIG_HOME CLAUDE_CONFIG_DIR);
# the repo checkout this file lies in (tests/helper/..): read-only, so a value there may lie in a
# real home (a checkout under the user's home)
our $REPO_DEFAULT = do { my $d = Cwd::abs_path(__FILE__); defined $d ? Cwd::abs_path(($d =~ s{/[^/]+\z}{}r) . '/../..') : undef };

sub _id { no warnings "newline"; my @s = stat($_[0]); return @s ? "$s[0]:$s[1]" : undef }    # a word with a newline is no file

sub _trim { my ($p) = @_; $p =~ s{/+}{/}g; $p =~ s{(?<=.)/\z}{}; return $p }

# posix_of(p) -> a Windows spelling (C:\x, C:/x, \\host\x) in its POSIX one where this Perl can say
# it (MSYS, Cygwin: Cygwin::win_to_posix_path), undef where it cannot; any other value as it is.
# win_of(p) -> a POSIX path in its Windows spelling (Cygwin::posix_to_win_path), else undef.
# Both hand the sub bytes only, and ASCII only (_xs_form), as the helper's util::_drive_posix and
# util::win_form do; they are written here, not called, since those read the helper's own OS
# switch, its test stand-ins and `~`, which this guard must not take from the child's env.
sub posix_of {
    my ($p) = @_;
    return $p unless defined $p && $p =~ m{\A[A-Za-z]:[\\/]|\A\\\\};
    return _xs_form('win_to_posix_path', $p, '/');
}

sub win_of {
    my ($p) = @_;
    return undef unless defined $p;
    return _xs_form('posix_to_win_path', $p, '\\');
}

# _xs_form(sub name, path, separator) -> the path through Cygwin::<sub name>, or undef (no such sub,
# no answer). Git for Windows' XS ends perl with "Out of memory!", which no eval catches, when it is
# given a UTF8-flagged string, plain ASCII included, so the sub gets the path's bytes. A path
# holding a non-ASCII byte converts its leading ASCII folders through the sub (the drive, a mount
# point among them; a UNC path needs its host and share there) and keeps the rest as it is, joined
# with the separator (`/` for a POSIX answer, `\` for a Windows one). Characters come back for a
# character input, else bytes.
sub _xs_form {
    my ($name, $p, $sep) = @_;
    my $f = do { no strict 'refs'; defined &{"Cygwin::$name"} ? \&{"Cygwin::$name"} : undef };
    return undef unless defined $f;
    my $chars = utf8::is_utf8($p);
    my $b = $p;
    utf8::encode($b) if $chars;
    my $q;
    if ($b !~ /[^\x00-\x7f]/) {
        $q = eval { $f->($b) };
    } else {
        my ($lead, $rest) = $b =~ m{\A([/\\]*)(.*)\z}s;
        my @part = split m{[/\\]+}, $rest, -1;
        my $i = 0;
        $i++ while $i < @part && $part[$i] !~ /[^\x00-\x7f]/;
        return undef if length($lead) > 1 && $i < 2;
        (my $head = $lead) =~ tr{\\}{/};
        $head .= join('/', @part[0 .. $i - 1]) . '/' if $i;
        my $h = eval { $f->($head) };
        return undef unless defined $h && $h ne '';
        $h =~ s{[/\\]+\z}{};
        $q = join($sep, $h, @part[$i .. $#part]);
    }
    return undef unless defined $q && $q ne '';
    utf8::decode($q) if $chars;
    return $q;
}

sub is_stub {
    my ($f) = @_;
    open(my $fh, '<:raw', $f) or return 0;
    my $n = read($fh, my $head, 4096);
    close $fh;
    return defined $n && $head =~ $STUB_RE ? 1 : 0;
}

sub _which {
    my ($name, $path) = @_;
    for my $d (split /:/, $path // '') {
        next if $d eq '';
        for my $x ($WINDOWS ? ('', '.exe') : ('')) {
            return "$d/$name$x" if -f "$d/$name$x" && -x _;
        }
    }
    return undef;
}

# REAL_PROFILE_KEY: a real home a parent passes on (the Windows kit's isolated_env: the user's
# profile, which a step's HOME and USERPROFILE no longer name); tools/lib/isolate.py's twin. It
# only adds a real home; isolate_env keeps it and the real-home rule does not read its value.
our $REAL_PROFILE_KEY = 'ISOLATE_REAL_PROFILE';

# win_profiles() -> the account's own profile on Windows (MSYS, Cygwin) in its POSIX spelling,
# never from HOME or USERPROFILE (a runner's isolate_env and the kit's isolated_env replace both,
# and getpwuid's home follows HOME under Git for Windows' nsswitch, db_home: env windows):
# HKCU\Volatile Environment's USERPROFILE (set at logon) and the ProfileList entry of the
# account's SID (getpwuid's gecos, U-<domain>\<user>,S-1-5-...), read through $REGISTRY
# (/proc/registry). isolate.py's _windows_profile is its twin. Not run on Windows yet.
our $REGISTRY = '/proc/registry';
sub _reg_value {
    my ($key) = @_;
    open(my $fh, '<:raw', "$REGISTRY/$key") or return undef;
    local $/;
    my $v = <$fh>;
    close $fh;
    return undef unless defined $v;
    $v =~ s/[\0\r\n]+\z//;
    return $v eq '' ? undef : $v;
}
sub win_profiles {
    return () unless $WINDOWS;
    my @got = (_reg_value('HKEY_CURRENT_USER/Volatile Environment/USERPROFILE') // ());
    my $gecos = eval { (getpwuid($<))[6] } // '';
    if ($gecos =~ /\b(S-1-5-21-[0-9-]+)/) {
        my $v = _reg_value("HKEY_LOCAL_MACHINE/SOFTWARE/Microsoft/Windows NT/CurrentVersion/ProfileList/$1/ProfileImagePath");
        # %SystemDrive% and the like, by name in any case (a step's env comes from Python's
        # os.environ, whose names are upper case on Windows)
        my %up = map { (uc($_) => $ENV{$_}) } grep { defined $ENV{$_} } keys %ENV;
        if (defined $v) { $v =~ s/%([A-Za-z_]+)%/defined $up{uc $1} ? $up{uc $1} : "%$1%"/ge; push @got, $v }
    }
    my %seen;
    return grep { defined && m{\A/} && !$seen{$_}++ } map { posix_of($_) } grep { m{\A[A-Za-z]:[\\/]} } @got;
}

# add_real_home(h) -> h (trimmed) once it is a real home (in @REAL_HOMES, its identity and its
# .claude and .config by identity too), undef for a relative path or `/`. _init adds each home it
# reads; run.pl's AT-RN self-test adds a stand-in whose path holds a blank (under a local copy of
# these lists), so every per-home check runs for such a home too.
sub add_real_home {
    my ($h) = @_;
    return undef unless defined $h && $h =~ m{\A/};
    my $t = _trim($h);
    return undef if $t eq '/';
    return $t if grep { $_ eq $t } @REAL_HOMES;
    push @REAL_HOMES, $t;
    @Isolate::CFG_TEXTS = ();    # _cfg_texts reads them again
    my $id = _id($t);
    $REAL_IDS{$id} = $t if defined $id;
    for my $c ('.claude', '.config') {
        my $cid = _id("$t/$c");
        $CFG_IDS{$cid} = "$t/$c" if defined $cid;
    }
    return $t;
}

sub _init {
    my $acct = eval { (getpwuid($<))[7] };
    my $passed = $ENV{$REAL_PROFILE_KEY};
    add_real_home($_) for $ENV{HOME}, posix_of($ENV{USERPROFILE}) // $ENV{USERPROFILE}, $acct, posix_of($passed) // $passed, win_profiles();
    my @cand = grep { defined && $_ ne '' } $ENV{CLAUDE_CODE_EXECPATH}, _which('claude', $ENV{PATH});
    for my $h (@REAL_HOMES) {
        push @cand, "$h/.local/bin/claude", "$h/.local/bin/claude.exe";
        my $vd = "$h/.local/share/claude/versions";
        if (opendir(my $dh, $vd)) {
            push @cand, map { "$vd/$_" } grep { $_ ne '.' && $_ ne '..' } readdir $dh;
            closedir $dh;
        }
    }
    my %pseen;
    for my $c (@cand) {
        next unless -f $c && !is_stub($c);
        my $id = _id($c);
        $CLAUDE_IDS{$id} = $c if defined $id;
        for my $p ($c, Cwd::abs_path($c) // ()) { push @CLAUDE_PATHS, $p unless $pseen{$p}++ }
    }
}
_init();

# the parts of a path (Windows: both slashes); a `.` or `..` among them is refused
sub _parts { my ($p) = @_; return grep { $_ ne '' } split($WINDOWS ? qr{[\\/]} : qr{/}, $p) }

# the real path of p's deepest existing folder, with the rest of p after it
sub resolved {
    my ($p) = @_;
    my @rest;
    my $d = _trim($p);
    while (!-e $d) {
        last if $d eq '/' || $d !~ m{/};
        unshift @rest, ($d =~ m{([^/]+)\z})[0];
        $d =~ s{/[^/]+\z}{};
        $d = '/' if $d eq '';
    }
    my $r = -e $d ? Cwd::abs_path($d) : undef;
    return undef unless defined $r;
    return _trim(join('/', $r, @rest));
}

sub _in {
    my ($form, $roots) = @_;
    for my $r (@$roots) {
        return 1 if $form eq $r || index($form, $r eq '/' ? '/' : "$r/") == 0;
    }
    return 0;
}

# real_path(p, cwd) -> p as the file system reads it: every part that is a link followed (a
# dangling one too, up to 64 links), `.` and `..` taken as the OS takes them (`..` from the
# folder a link led to), the parts that do not exist kept as written; a relative p is read
# against cwd (default the current folder). undef for a link loop or an unreadable link.
sub real_path {
    my ($p, $cwd) = @_;
    return undef unless defined $p && $p ne '';
    no warnings 'newline';    # a part with a newline (an argv word of code) is no link: no stderr line
    $p = ($cwd // Cwd::getcwd() // '/') . "/$p" unless $p =~ m{\A/};
    my @todo = split m{/}, $p;
    my @done;
    my $links = 0;
    while (@todo) {
        my $x = shift @todo;
        next if $x eq '' || $x eq '.';
        if ($x eq '..') { pop @done; next }
        my $cur = '/' . join('/', @done, $x);
        if (-l $cur) {
            return undef if ++$links > 64;
            my $t = readlink($cur);
            return undef unless defined $t && $t ne '';
            @done = () if $t =~ m{\A/};
            unshift @todo, split(m{/}, $t);
            next;
        }
        push @done, $x;
    }
    return '/' . join('/', @done);
}

# the forms a root is compared in: as written (trimmed, `..` taken by text) and its real path (a
# pinned root's: the one it had when the runner made it, never what a link put in its place
# reads now)
sub _root_forms {
    my ($roots) = @_;
    my (@f, %seen);
    for my $r (grep { defined && $_ ne '' } @{ $roots || [] }) {
        my $pin = $r =~ m{\A/} ? $PINS{_lexnorm($r)} : undef;
        for my $x (_trim($r), _lexnorm($r), ($pin ? $pin->{real} : real_path($r)) // ()) {
            push @f, grep { !$seen{$_}++ } $x, msys_canon($x);
        }
    }
    return @f;
}

# ---------------------------------------------------------------- pinned roots
# A writable root is a folder a child may write in: a case's $TMP, the --record folder, the watch
# driver's case folder. A child that may write in it may also remove it and put a link in its
# place, and every later check that reads the root's path then follows that link: its real path
# becomes the link's target. So the runner pins each root it makes (pin_root: its lstat identity,
# a real folder and its dev:ino, and its real path then), and every check that is given a pinned
# root, a path in one or a folder that holds one (path_problems, tree_problems, problems,
# sandbox_argv, and through them every guarded write, open and start) refuses when that root is
# no longer the folder it pinned (pin_problems): gone, a link, no folder, or another folder. The
# root's real path in those checks is the pinned one (_root_forms). Where the OS sandbox runs, its
# profile also denies a write to each writable folder's own entry (sandbox_argv), so a child
# cannot remove, rename or replace the root at all; where none runs (a helper run under bwrap,
# Windows) the pin is the guard.
# pin_root(dir) -> dir (`..` taken by text): dies when dir is no real folder (a link, a file, gone).
# unpin_root(dir); pin_scope(dir) -> an object that unpins dir when it goes (the case in flight).
# pin_problems(paths...) -> [why] for each pinned root that is one of paths, lies in one or holds
#   one (by text, or by the real path it was pinned with) and is no longer that folder.
sub pin_root {
    my ($p) = @_;
    die "pin_root: $p is not an absolute path\n" unless defined $p && $p =~ m{\A/};
    my $t = _lexnorm($p);
    my @s = lstat $t;
    die "pin_root: $p is no real folder (" . (!@s ? "$!" : -l _ ? 'a link' : 'not a folder') . ")\n" unless @s && !-l _ && -d _;
    my $real = real_path($t);
    die "pin_root: $p does not resolve\n" unless defined $real;
    $PINS{$t} = { id => "$s[0]:$s[1]", real => $real };
    return $t;
}
sub unpin_root { my ($p) = @_; delete $PINS{_lexnorm($p)} if defined $p && $p =~ m{\A/}; return }
sub pin_scope { my $t = pin_root(@_); return bless { t => $t }, 'Isolate::PinScope' }
{ package Isolate::PinScope; sub DESTROY { Isolate::unpin_root($_[0]{t}) } }
sub _related {
    my ($a, $b) = @_;
    return 0 if $a eq '/' || $b eq '/';
    return $a eq $b || index($a, "$b/") == 0 || index($b, "$a/") == 0 ? 1 : 0;
}
sub pin_problems {
    my @paths = grep { defined && m{\A/} } map { ref $_ eq 'ARRAY' ? @$_ : $_ } @_;
    return [] unless %PINS && @paths;
    my %forms;
    for my $p (@paths) { $forms{$_} = 1 for _lexnorm($p), (real_path($p) // ()) }
    my @why;
    for my $t (sort keys %PINS) {
        my $pin = $PINS{$t};
        next unless grep { _related($_, $t) || _related($_, $pin->{real}) } keys %forms;
        my @s = lstat $t;
        my $now = !@s ? "gone ($!)" : -l _ ? 'a link (to ' . (real_path($t) // 'nowhere') . ')' : !-d _ ? 'no folder'
                : "$s[0]:$s[1]" ne $pin->{id} ? 'another folder' : undef;
        push @why, "the work folder $t this run made is now $now: a writable root swapped or replaced since it was made" if defined $now;
    }
    return \@why;
}

# path_problems(p, roots, what => text, nofollow => 1) -> [why] for a path a runner is about to
# write, make, link, touch or hand a child: it must be absolute and lie in roots both by its
# text (`..` taken by text) and by its real path (real_path: every link on the way followed,
# the target's own name too unless nofollow, for a link about to be made there), and be no real
# home and lie in no real home's .claude or .config by identity. A link whose target leaves the
# roots is so refused when a write goes through it.
sub path_problems {
    my ($p, $roots, %o) = @_;
    my $what = $o{what} // 'a path';
    return ["$what has no path"] unless defined $p && $p ne '';
    my $q = $WINDOWS ? (posix_of($p) // ($p =~ m{\A[A-Za-z]:} ? undef : $p)) : $p;
    return ["$what $p has no POSIX spelling here to check"] unless defined $q;
    return ["$what $p is not an absolute path"] unless $q =~ m{\A/};
    my @rf = _root_forms($roots);
    my $lex = _lexnorm($q);
    my $real;
    if ($o{nofollow}) {
        my ($d, $b) = $lex =~ m{\A(.*)/([^/]+)\z};
        my $rd = defined $d ? real_path($d eq '' ? '/' : $d) : undef;
        $real = defined $rd ? _trim("$rd/$b") : undef if defined $b;
        $real = $lex unless defined $b;
    } else {
        $real = real_path($q);
    }
    my @why;
    push @why, "$what $p lies outside this run's work dirs" unless _in($lex, \@rf);
    if (!defined $real) { push @why, "$what $p has a link that does not resolve (a loop or an unreadable link)" }
    elsif (!_in($real, \@rf)) { push @why, "$what $p resolves outside this run's work dirs (to $real)" }
    my $chk = $real // $lex;
    # a regular file with more than one name: written through only when every name lies in the
    # roots (a hard link to a real file outside passes every link check)
    if (defined $real) {
        my @s = lstat $real;
        push @why, map { "$what $p: $_" } @{ hardlink_problems([[$real, "$s[0]:$s[1]", $s[3]]], $roots) } if @s && -f _ && $s[3] > 1;
    }
    push @why, "$what $p is a real home" if is_real_home($chk);
    my $cfg = _in_real_config($chk);
    push @why, "$what $p lies in the real $cfg" if defined $cfg;
    # a pinned root on the way or among roots that is no longer the folder the runner made
    push @why, map { "$what $p: $_" } @{ pin_problems($q, @{ $roots || [] }) };
    return \@why;
}

# symlinks_probe(dir) -> 1 when symlink() makes real links in dir (a folder the caller made in its
# own work dir, and removes): one to an existing file, one to a missing target and one to a folder,
# each read back with -l and readlink, and the folder's file read through its link. A symlink()
# that dies (a Perl without it) counts as no link. The one probe of the "symlinks" need: the case
# runner (tests/helper/run.pl symlinks_ok) and the watch driver (run-watch.pl) both ask it, so
# they agree on a host (Git for Windows' MSYS perl copies an existing target and fails on a
# missing one; a symlink() that returned true and made no link).
sub symlinks_probe {
    my ($d) = @_;
    return eval {
        for my $f ("$d/target", "$d/to/f") {
            my $dir = $f =~ s{/[^/]+\z}{}r;
            mkdir $dir unless -d $dir;
            open(my $fh, '>', $f) or return 0;
            print $fh "x\n";
            close $fh or return 0;
        }
        my $all = 1;
        for my $p (['target', "$d/l1"], ['gone', "$d/l2"], ["$d/to", "$d/l3"]) {
            my ($to, $l) = @$p;
            $all = 0 unless symlink($to, $l) && -l $l && (readlink($l) // '') eq $to;
        }
        $all && -f "$d/l3/f" ? 1 : 0;
    } // 0;
}

# link_problems(link, target, roots) -> [why] for a link about to be made at link pointing to
# target: the link's own place and its target (a relative one read from the real path of the
# link's folder) both pass path_problems.
sub link_problems {
    my ($link, $to, $roots) = @_;
    my @why = @{ path_problems($link, $roots, what => 'a link', nofollow => 1) };
    return ["a link $link has no target"] unless defined $to && $to ne '';
    my $dest = $to;
    if ($dest !~ m{\A/}) {
        (my $d = _lexnorm($link)) =~ s{/[^/]+\z}{};
        $dest = (real_path($d eq '' ? '/' : $d) // $d) . "/$to";
    }
    push @why, @{ path_problems($dest, $roots, what => "the target $to of the link $link") };
    return \@why;
}

# tree_problems(dir, roots, max) -> [why]: every link under dir (links are not followed into)
# resolves inside roots, so nothing a child writes under a home it was given lands outside
# them, and no regular file there has a name outside roots (hardlink_problems: a hard link to a
# real file is written through); a tree of more than max entries (default 20000) is refused
# rather than half read, and so is a folder in it that cannot be listed or an entry that cannot
# be read (fail closed: a folder of mode 0300 or 0000 that this account owns is opened u+rx for the
# walk and its mode put back, since a child could do the same; one it does not own and cannot go
# through, no child of it reaches, and is passed); one gone since its parent was listed is skipped (nothing is left there
# to write through). names_in's skip of such a folder fails closed by itself: the names there go
# uncounted, so hardlink_problems refuses a file with one of them.
sub tree_problems {
    my ($dir, $roots, $max) = @_;
    # a folder of this account's that it cannot list (no read or search bit: AT-STATE-ROOT-08's
    # mode-0000 old root) is opened for the walk (u+rx) and its mode put back afterwards, deepest
    # first, whatever the walk does: a child of the account could chmod it back and write through
    # a link in it, so it is walked like any other (fail closed); one it does not own, no child of
    # it can enter either
    my @opened;
    my $r = eval { _tree_walk($dir, $roots, $max, \@opened) };
    my $err = $@;
    chmod($_->[1], $_->[0]) for reverse @opened;
    die $err if $err;
    return $r;
}

sub _tree_walk {
    my ($dir, $roots, $max, $opened) = @_;
    $max //= 20000;
    my @rf = _root_forms($roots);
    my (@why, @multi);
    # the folder itself: a pinned root swapped since it was made, or a link (opendir would walk
    # the link's target and call what it finds there this tree)
    push @why, @{ pin_problems($dir, @{ $roots || [] }) };
    if (-l $dir) { push @why, "$dir is a link (to " . (real_path($dir) // 'nowhere') . "), not a folder: its tree is not walked"; return \@why }
    my @todo = ($dir);
    my $n = 0;
    while (defined(my $d = shift @todo)) {
        my $dh;
        my $ok = opendir($dh, $d);
        if (!$ok && !$WINDOWS && !$!{ENOENT} && !-l $d && -d $d && -o _) {
            my $m = (stat _)[2] & 07777;
            if (($m & 0500) != 0500 && chmod($m | 0500, $d)) { push @$opened, [$d, $m]; $ok = opendir($dh, $d) }
        }
        if (!$ok) {
            my $err = $!;
            next if $!{ENOENT} && !-e $d && !-l $d;
            # one this account neither owns nor can go through (no search bit) holds nothing a
            # child of the account can reach, as HOME-GUARD's link walk reads it (homeguard::_walk);
            # Windows has no such bit here
            next if !$WINDOWS && -d $d && !-x _ && !-o _;
            push @why, "$d cannot be listed ($err): a link in it would go unseen";
            next;
        }
        my @e = grep { $_ ne '.' && $_ ne '..' } readdir $dh;
        closedir $dh;
        for my $x (@e) {
            my $p = "$d/$x";
            return ["$dir holds more than $max entries to check"] if ++$n > $max;
            my @s = lstat $p;
            if (!@s) {
                push @why, "$p cannot be read ($!): a link there would go unseen" unless $!{ENOENT};
                next;
            }
            if (-l _) {
                my $r = real_path($p);
                push @why, "$p is a link that does not resolve" unless defined $r;
                push @why, "$p is a link that resolves outside this run's work dirs (to $r)" if defined $r && !_in($r, \@rf);
                next;
            }
            if (-d _) { push @todo, $p; next }
            push @multi, [$p, "$s[0]:$s[1]", $s[3]] if -f _ && $s[3] > 1;
        }
    }
    push @why, @{ hardlink_problems(\@multi, $roots) } if @multi;
    return \@why;
}

# hardlink_problems([[path, "dev:ino", nlink]...], roots) -> [why]: a regular file with more
# than one name (st_nlink > 1) is written through only when every one of its names lies in
# roots (names_in counts them there). A hard link at a path in the work dirs to a file outside
# (a real home's .claude/settings.json) passes every link check, so a write (truncate) or an
# append through it would change that file: it is refused. A file the run made and linked in
# its own work dirs (the helper's link() lock fallback, a local git clone) passes.
sub hardlink_problems {
    my ($files, $roots) = @_;
    return [] unless $files && @$files;
    my @f = @$files;
    my $n;
    for my $again (1, 1, 0) {
        $n = names_in($roots, { map { $_->[1] => 1 } @f });
        return [map { "$_->[0] is a hard link ($_->[2] names) and the work dirs are too big to count its names" } @f] if !defined $n;
        @f = grep { ($n->{ $_->[1] } // 0) < $_->[2] } @f;
        last if !@f || !$again;
        # as they are now: a helper call beside this one can take its own second name away between
        # the stat and the count (native/src/lock.rs write_excl)
        @f = map { my @s = lstat $_->[0]; @s ? (-f _ && $s[3] > 1 ? [$_->[0], "$s[0]:$s[1]", $s[3]] : ()) : $!{ENOENT} ? () : $_ } @f;
    }
    return [map { "$_->[0] is a hard link with a name outside this run's work dirs ($_->[2] names, " . ($n->{ $_->[1] } // 0) . " in them)" } @f];
}

# names_in(roots, {"dev:ino" => 1}, max) -> {"dev:ino" => the number of its names in roots}:
# every folder of roots walked once (by identity; links not followed); undef when they hold
# more than max entries (default 500000).
sub names_in {
    my ($roots, $want, $max) = @_;
    $max //= 500000;
    my (%n, %seen);
    my $count = 0;
    my @todo = grep { defined && -d } map { real_path($_) } grep { defined && $_ ne '' } @{ $roots || [] };
    while (defined(my $d = shift @todo)) {
        my @ds = stat $d or next;
        next if $seen{"$ds[0]:$ds[1]"}++;
        opendir(my $dh, $d) or next;
        my @e = grep { $_ ne '.' && $_ ne '..' } readdir $dh;
        closedir $dh;
        for my $x (@e) {
            return undef if ++$count > $max;
            my @s = lstat "$d/$x" or next;
            if (-d _) { push @todo, "$d/$x"; next }
            next unless -f _ && $s[3] > 1;
            $n{"$s[0]:$s[1]"}++ if $want->{"$s[0]:$s[1]"};
        }
    }
    return \%n;
}

sub is_real_home {
    my ($p) = @_;
    return 0 unless defined $p && $p ne '';
    my $t = _trim($p);
    return 1 if grep { $_ eq $t } @REAL_HOMES;
    my $id = _id($p);
    return defined $id && exists $REAL_IDS{$id} ? 1 : 0;
}

# a real home's .claude or .config: p itself or a folder above it, by identity
sub _in_real_config {
    my ($p) = @_;
    my $d = _trim($p);
    while (1) {
        my $id = _id($d);
        return $CFG_IDS{$id} if defined $id && exists $CFG_IDS{$id};
        last if $d eq '/' || $d !~ m{/.};
        $d =~ s{/[^/]+\z}{};
        $d = '/' if $d eq '';
    }
    return undef;
}

# p with its `.` and `x/..` parts taken out by text (no file system)
sub _lexnorm {
    my ($p) = @_;
    my @out;
    for my $x (split m{/}, $p) {
        next if $x eq '' || $x eq '.';
        if ($x eq '..') { pop @out; next }
        push @out, $x;
    }
    return '/' . join('/', @out);
}

our @CFG_TEXTS;
sub _cfg_texts {
    return @CFG_TEXTS if @CFG_TEXTS;
    my %t;
    for my $h (@REAL_HOMES) {
        my $r = Cwd::abs_path($h);
        for my $c ('.claude', '.config') { $t{lc "$h/$c"} = 1; $t{lc "$r/$c"} = 1 if defined $r }
        # on Windows the drive spelling too (C:\Users\o\.claude), in forward slashes: config_of
        # reads a value's backslashes as slashes there
        my $w = $WINDOWS ? win_of($h) : undef;
        if (defined $w) { (my $f = lc $w) =~ s{\\}{/}g; $f =~ s{/+\z}{}; $t{"$f/$_"} = 1 for '.claude', '.config' }
    }
    @CFG_TEXTS = sort keys %t;
    return @CFG_TEXTS;
}

sub _is_drive { return defined $_[0] && $_[0] =~ m{\A[A-Za-z]:[\\/]|\A\\\\} ? 1 : 0 }

# abs_parts(v) -> ([absolute POSIX parts], [drive-form parts with no POSIX spelling here]): v itself
# and its PATH-list parts (split on `:`, and on Windows on `;` too). On Windows (MSYS, Cygwin) a
# drive-form part (C:\x, C:/x, \\host\x) is read in its POSIX spelling (posix_of); one with none
# is returned apart, and the callers refuse it (fail closed). Elsewhere a drive form is text.
# The parts are read from v itself and from each piece of it after a separator (`=`, `,`, a quote,
# a blank, and `;` on Windows), each of those split on `:` too: `--log-dir=<home>/x`,
# `a=b,<home>/k` and `"<home>"/x` each give the home path.
# _segments(v): v; v with its quotes taken out; its pieces between any two separators; and, so a
# home whose path holds a blank (a Windows profile such as C:\Users\John Smith) is not cut, its
# pieces between the separators but a blank (of v and of v without quotes), and the rest of each
# such piece after a blank that a path starts (`/`, `~`, `\`, a drive letter). isolate.py's
# _segments is its twin (test_isolate.py's SpacedHome checks they agree).
sub _segments {
    my ($v) = @_;
    return () unless defined $v && $v ne '';
    my $all = $WINDOWS ? qr{[=,"'\s;]} : qr{[=,"'\s]};
    my $nb = $WINDOWS ? qr{[=,"';]} : qr{[=,"']};
    (my $q = $v) =~ s/["']//g;
    my @whole = (split($nb, $v), split($nb, $q));
    my @tails;
    for my $p (@whole) {
        while ($p =~ /\s+(?=[\/~\\]|[A-Za-z]:[\\\/])/g) { push @tails, substr($p, $+[0]) }
    }
    my %seen;
    return grep { $_ ne '' && !$seen{$_}++ } $v, $q, split($all, $v), @whole, @tails;
}

sub abs_parts {
    my ($v) = @_;
    my (@out, @bad, %seen);
    return (\@out, \@bad) unless defined $v && $v ne '';
    my @raw = map { ($_, split(/:/, $_), ($WINDOWS ? split(/;/, $_) : ())) } _segments($v);
    for my $r (@raw) {
        next if !defined $r || $r eq '';
        if (_is_drive($r)) {
            next unless $WINDOWS;
            my $q = posix_of($r);
            if (defined $q && $q =~ m{\A/}) { push @out, $q unless $seen{$q}++ }
            else { push @bad, $r unless $seen{"bad:$r"}++ }
            next;
        }
        push @out, $r if $r =~ m{\A/} && !$seen{$r}++;
    }
    return (\@out, \@bad);
}

# word_forms(v, env, cwd, rel) -> [the absolute paths v names]: abs_parts' (a drive form with no
# POSIX spelling is left out: problems refuses it apart), and with rel (an argv word, an env value)
# each relative piece (a segment, or a `:`-list part of one) that holds a `/` (or `\` on Windows),
# is `..` or starts with `~`, read as the helper reads a path (child_path): `../../../.claude/x`
# from a cwd under the user's home names that home, and `../../<home>/./.claude/x` from any cwd.
sub word_forms {
    my ($v, $env, $cwd, $rel) = @_;
    my ($parts) = abs_parts($v);
    my @out = @$parts;
    if ($rel) {
        my %seen = map { $_ => 1 } @out;
        for my $g (_segments($v)) {
            my %pseen;
            for my $s (grep { $_ ne '' && !$pseen{$_}++ } ($g, (_is_drive($g) ? () : split(/:/, $g)))) {
                next if $s =~ m{\A/} || _is_drive($s);
                next unless $s =~ ($WINDOWS ? qr{[/\\]} : qr{/}) || $s eq '..' || $s =~ /\A~/;
                my $p = child_path($s, $env, $cwd);
                push @out, $p if defined $p && !$seen{$p}++;
            }
        }
    }
    return \@out;
}

# in_real_home(p) -> the real home p is or lies in, else undef: each folder up from p (as written,
# with its `..` parts taken by text, and its real path) by identity (stat) or by its text
sub in_real_home {
    my ($p) = @_;
    return undef unless defined $p && $p =~ m{\A/};
    my %seen;
    for my $form (_trim($p), _lexnorm($p), real_path($p) // ()) {
        my $d = $form;
        while (!$seen{$d}++) {
            if (is_real_home($d)) { my $id = _id($d); return defined $id && exists $REAL_IDS{$id} ? $REAL_IDS{$id} : $d }
            last if $d eq '/' || $d !~ m{/.};
            $d =~ s{/[^/]+\z}{};
            $d = '/' if $d eq '';
        }
    }
    my $low = lc _trim($p);
    for my $h (@REAL_HOMES) { return $h if $low eq lc($h) || index($low, lc($h) . '/') == 0 }
    return undef;
}

# work_base_problems(p) -> [why] for a folder a runner is given to make its own work dirs in
# (run.pl --repo-tmp, the Windows kit's w/rt, tools/check BT-02's outer tmp/). The runner pins
# it (pin_root) once it makes a work dir there, and a child may name it as it names the
# read-only checkout (the real-home rule: git's GIT_CEILING_DIRECTORIES, a nested run's
# --repo-tmp word), never write it as a root. So it must not widen that rule: p (absolute) has
# no `.` or `..` part (the runner makes and pins the folder at the path as written, and the OS
# takes a `..` after a link from the link's target: X/lnk/../rt is no X/rt), is no link and no
# file, and in each form (as written with `..` taken by text, the real path of that, and the
# real path of p as written, `..` as the OS takes it) is no real home, lies in no real home's
# .claude or .config (by identity of each folder up, or by text for one not made yet) and holds
# no real home (`/`, /Users: by identity of each folder up from the home, or by text). A folder
# not made yet is read by its text and the real path of the folders that exist on the way.
sub work_base_problems {
    my ($p) = @_;
    return ['it names no folder'] unless defined $p && $p ne '';
    my $q = $WINDOWS ? (posix_of($p) // ($p =~ m{\A[A-Za-z]:} ? undef : $p)) : $p;
    return ["$p has no POSIX spelling here to check"] unless defined $q;
    return ["$p is not an absolute path"] unless $q =~ m{\A/};
    my $lex = _lexnorm($q);
    my @why;
    push @why, "$p has a . or .. part" if grep { $_ eq '.' || $_ eq '..' } _parts($p), _parts($q);
    if (-l $lex) { push @why, "$p is a link (to " . (real_path($lex) // 'nowhere') . "), not a folder" }
    elsif (-e $lex && !-d _) { push @why, "$p is not a folder" }
    my $real = real_path($q);
    push @why, "$p has a link that does not resolve (a loop or an unreadable link)" unless defined $real;
    my %seen;
    for my $form (grep { defined && !$seen{$_}++ } $lex, real_path($lex), $real) {
        push @why, "$p is a real home" if is_real_home($form);
        my $c = _in_real_config($form);
        if (!defined $c) {
            my $low = lc $form;
            ($c) = grep { $low eq $_ || index($low, "$_/") == 0 } _cfg_texts();
        }
        push @why, "$p lies in the real $c" if defined $c;
        my $fid = _id($form);
        for my $h (@REAL_HOMES) {
            next if is_real_home($form);
            my $holds = 0;
            for my $hf (grep { defined } $h, real_path($h)) {
                $holds = 1 if _in(lc $hf, [lc $form]);
                my $d = $hf;
                while (!$holds && defined $fid) {
                    my $id = _id($d);
                    $holds = 1 if defined $id && $id eq $fid;
                    last if $d eq '/' || $d !~ m{/.};
                    $d =~ s{/[^/]+\z}{};
                    $d = '/' if $d eq '';
                }
            }
            push @why, "$p holds the real home $h" if $holds;
        }
    }
    my %once;
    return [grep { !$once{$_}++ } @why];
}

# config_of(v, env, cwd) -> the real .claude or .config a value (or a PATH part, or an absolute
# argv word) lies in or names: its absolute paths, its relative pieces read against cwd (default
# this process's) as the helper reads a path (word_forms with rel), and its text
sub config_of {
    my ($v, $env, $cwd) = @_;
    return undef unless defined $v && $v ne '';
    for my $part (@{ word_forms($v, $env, $cwd, 1) }) {
        for my $form ($part, _lexnorm($part)) {
            my $c = _in_real_config($form);
            return $c if defined $c;
        }
    }
    (my $low = lc $v) =~ s{/+}{/}g;
    if ($WINDOWS) { $low =~ s{\\+}{/}g; $low =~ s{/+}{/}g }
    for my $t (_cfg_texts()) {
        my $i = index($low, $t);
        while ($i >= 0) {
            my $j = $i + length $t;
            return $t if $j == length($low) || substr($low, $j, 1) =~ m{[/"' \t\n;&|)`:=]};
            $i = index($low, $t, $i + 1);
        }
    }
    return undef;
}

sub problems {
    my ($env, $roots, $argv, $cwd, %o) = @_;
    # a pinned root among roots or trees (or in one) swapped since the runner made it: every
    # later reading of a path in it would follow the link put in its place
    my @why = @{ pin_problems(@{ $roots || [] }, @{ $o{trees} || [] }) };
    my @rf = _root_forms($roots);
    my @need = ('HOME', $WINDOWS ? ('USERPROFILE') : ());
    for my $k (@need) {
        push @why, "no $k (a child would take the account's own home)" unless defined $env->{$k} && $env->{$k} ne '';
    }
    my (@trees, %tseen);
    for my $k (qw(HOME USERPROFILE XDG_CONFIG_HOME CLAUDE_CONFIG_DIR)) {
        my $v = $env->{$k};
        next unless defined $v;
        if ($v eq '') { push @why, "$k is empty"; next }
        # a CLAUDE_CONFIG_DIR of `~` or `~/...` is read as the helper reads it (settings.pm
        # config_dir: util::expand_tilde, from the child's HOME); the real Claude Code binary is
        # started only by a case that needs it (allow_claude), and that keeps the value as written
        if ($k eq 'CLAUDE_CONFIG_DIR' && !$o{allow_claude} && $v =~ m{\A~(?:/|\z)}) {
            my $x = child_path($v, $env, $cwd);
            if (!defined $x) { push @why, "$k $v has no HOME to read its ~ from"; next }
            $v = $x;
        }
        my $p = $k eq 'USERPROFILE' ? posix_of($v) // ($v =~ m{\A[A-Za-z]:} ? undef : $v) : $v;
        if (!defined $p) { push @why, "$k $v has no POSIX spelling here to check"; next }
        if (grep { $_ eq '.' || $_ eq '..' } _parts($v)) { push @why, "$k $v has a . or .. part"; next }
        $p = ($cwd // Cwd::getcwd() // '/') . "/$p" unless $p =~ m{\A/};
        my $real = real_path($p);
        my @forms = (_trim($p), $real // '(unresolved)');
        my @out = grep { !_in($_, \@rf) } @forms;
        push @why, "$k $v lies outside this run's work dirs" . ($out[0] ne $forms[0] ? " (as $out[0])" : '') if @out;
        push @why, "$k $v is a real home" if is_real_home($p);
        my $cfg = _in_real_config($p);
        push @why, "$k $v lies in the real $cfg" if defined $cfg;
        # what lies under it: a link there (HOME/.claude to a real .claude) is followed by every
        # write the child makes, so each link under a home must resolve inside the work dirs too
        push @trees, $real if !@out && defined $real && -d $real && !$tseen{$real}++;
    }
    for my $t (@trees) {
        push @why, map { "under a home: $_" } @{ tree_problems($t, $roots) };
    }
    # trees => [dirs]: a child that starts outside the OS sandbox (a helper run) is given these
    # folders' trees to check too (the caller's whole work dirs): a link a sandboxed child made
    # anywhere in them, under a write root or a cwd's repository, must resolve inside them
    for my $t (grep { defined && -d } @{ $o{trees} || [] }) {
        push @why, map { "in the work dirs: $_" } @{ tree_problems($t, $roots, $o{tree_max} // 200000) };
    }
    # any other absolute path the child is given (an env value, a PATH part, an argv word, its
    # cwd) that lies in the work dirs by its text must lie there by its real path too: a case's
    # $TMP/hr that is a link to a real .claude is refused as a handoff root
    my %vals = map { ($_ => $env->{$_}) } grep { !/\A(?:HOME|USERPROFILE|XDG_CONFIG_HOME|CLAUDE_CONFIG_DIR)\z/ } keys %$env;
    my @named = ((map { ["$_", $vals{$_}] } sort keys %vals),
                 (map { ['an argv word', $_] } grep { defined } @{ $argv || [] }),
                 (defined $cwd ? (['the cwd', $cwd]) : ()));
    for my $n (@named) {
        my ($k, $v) = @$n;
        next unless defined $v && $v ne '';
        my ($parts, $bad) = abs_parts($v);
        if (@$bad) { push @why, "$k $bad->[0] has no POSIX spelling here to check"; next }
        for my $part (@$parts) {
            next unless _in(_lexnorm($part), \@rf);
            my $r = real_path($part);
            if (!defined $r) { push @why, "$k $part has a link that does not resolve"; last }
            if (!_in($r, \@rf)) { push @why, "$k $part lies in the work dirs but resolves outside them (to $r)"; last }
        }
    }
    push @why, @{ root_problems($env, $roots, $argv, $cwd, %o) };
    if (!$o{allow_claude}) {
        for my $k (sort keys %$env) {
            next if $k =~ /\A(?:HOME|USERPROFILE|XDG_CONFIG_HOME|CLAUDE_CONFIG_DIR)\z/;
            my $c = config_of($env->{$k}, $env, $cwd);
            push @why, "$k lies in or names the real $c" if defined $c;
        }
        my @aw = grep { defined } @{ $argv || [] };
        for my $i (0 .. $#aw) {
            my $w = $aw[$i];
            my $c = config_of($w, $env, $cwd);
            # a relative word read as the helper reads a path (word_forms), argv[0] but the program
            if (!defined $c && $i > 0) { for my $f (@{ word_forms($w, $env, $cwd, 1) }) { $c = _in_real_config($f); last if defined $c } }
            if (defined $c) { push @why, "an argv word lies in or names the real $c ($w)"; last }
        }
        my $first = _which('claude', $env->{PATH});
        if (defined $first) {
            my $id = _id($first);
            if (defined $id && exists $CLAUDE_IDS{$id}) {
                push @why, "the first claude on PATH is the real Claude Code binary $first";
            } elsif (!is_stub($first)) {
                my @f = (_trim($first), resolved($first) // '(unresolved)');
                push @why, "the first claude on PATH is $first: no stub and outside this run's work dirs" if grep { !_in($_, \@rf) } @f;
            }
        }
    }
    if ($argv && @$argv && !$o{allow_claude}) {
        my $a0 = $argv->[0];
        my $exe = defined $a0 && $a0 =~ m{/} ? $a0 : _which($a0 // '', $env->{PATH});
        my $id = defined $exe ? _id($exe) : undef;
        push @why, "argv[0] $a0 is the real Claude Code binary ($CLAUDE_IDS{$id})" if defined $id && exists $CLAUDE_IDS{$id};
        for my $w (grep { defined } @$argv) {
            for my $c (@CLAUDE_PATHS) {
                if (index($w, $c) >= 0) { push @why, "an argv word names the real Claude Code binary $c"; last }
            }
        }
    }
    my %once;
    return [grep { !$once{$_}++ } @why];
}

# the write roots and the real-home rule (problems' last two parts; tools/lib/isolate.py's
# root_problems)

# msys_canon(p) -> on Windows (MSYS, Cygwin) an absolute POSIX path in the one spelling this
# process's mount table gives its Windows path: Git Bash's drive form /c/winkit/w/t/x and the /tmp
# mount form /tmp/x (C:/winkit/w/t mounted on /tmp) both read /tmp/x, so a write root in either
# form is compared with the work dirs in the same spelling (the Python twin
# once read /c/... as \c\...). Elsewhere, or with no Windows spelling, p as given. isolate.py's
# msys_path reads both forms the other way, into the Windows spelling (twins: test_isolate.py).
# A root-mount form (/usr/bin/x, /etc/x) is read here through the mount table into the Git
# install folder (C:\Program Files\Git\usr\bin\x), as an MSYS child reads it; isolate.py, a
# native Python with no mount table, keeps it rooted on the current drive (\usr\bin\x), as a
# native child reads it. The twins differ there by design; neither is a real home unless Git is
# installed in the user's profile (test_isolate.py's test_twins_differ_on_root_mount_forms).
sub msys_canon {
    my ($p) = @_;
    return $p unless $WINDOWS && defined $p && $p =~ m{\A/};
    my $w = win_of($p);
    my $q = defined $w ? posix_of($w) : undef;
    return defined $q && $q =~ m{\A/} ? _trim($q) : $p;
}

# child_path(v, env, cwd) -> v as the helper reads a path it is given (util::clean_path): `~` and
# `~/...` from the child's HOME, a relative one against the child's cwd (default this process's),
# `.` and `..` taken by text; on Windows a drive form in its POSIX spelling and `\` read as `/`,
# and the result in its one mount-table spelling (msys_canon: /c/x and the /tmp form agree).
# undef when it has none (no HOME for a `~`, a drive form with no POSIX spelling).
sub child_path {
    my ($v, $env, $cwd) = @_;
    return undef unless defined $v && $v ne '';
    my $p = $v;
    if ($WINDOWS) {
        if (_is_drive($p)) { $p = posix_of($p); return undef unless defined $p }
        $p =~ s{\\}{/}g;
    }
    if ($p eq '~' || $p =~ m{\A~/}) {
        my $h = ($env || {})->{HOME};
        return undef unless defined $h && $h =~ m{\A/};
        $p = $h . substr($p, 1);
    }
    $p = ($cwd // Cwd::getcwd() // '/') . "/$p" unless $p =~ m{\A/};
    return msys_canon(_lexnorm($p));
}

# the helper's subcommands (plugin/helper/main.pl %KNOWN), split by how they read a store root.
# @SEAM_SUBS: core's through rc and paths::for, skills' through their ctx, both util::root_form, so
# a drive form is read through STORE_TEST_CYGDRIVE under test mode (status's and reconcile's
# watcher calls read the raw settings text too, but only read there: their writes take core's
# watch dir). @RAW_ROOT_SUBS: watch (prune, report, audit) and report start watch::ctx::init with
# no seeded root, so they write under the handoff_root and log_dir as the settings text gives them
# (`~` expanded, no root_form, no stand-in), though their refusal check reads them through
# root_form: the guard reads those roots as this host does and refuses a drive form outside the
# work dirs. tools/lib/test_isolate.py holds the two lists to main.pl's, so a new subcommand
# gets a side before it runs under this guard
# (rulings and ledger go through rc::init like core's; handoff only reads the path it is given; auto
# goes through args::init_sid like core's, or writes under its --dir, a POSIX path only, which
# @WRITE_ROOT_FLAGS holds)
our @SEAM_SUBS = qw(hook ident dispatch prev-copy checkpoint save-copy sweep claim measure log reconcile status
                    smoke handoff-turn handoff-state queue-add begin stamp evidence publish locate inventory
                    heal-check verify restore-evidence stash lane pin receipt risk wait project notice
                    trial-measure trial-save restart settings migrate prune queue cache usage rulings ledger handoff
                    auto);
our @RAW_ROOT_SUBS = qw(watch report);
our %SEAM_SUB = map { $_ => 1 } @SEAM_SUBS;

# seam_root(v, env, argv, cwd) -> a drive-form store root (C:\x, C:/x: a handoff_root,
# log_dir or disposable_root, a --root but prune's; write_roots' store entries) as the child's
# helper reads it under its test drive stand-in, else undef, and the caller reads v as this host
# does (child_path). Only on Windows (MSYS, Cygwin; elsewhere a drive form is relative text,
# read in the cwd), and only when the child's env gives STORE_TEST_CYGDRIVE as an absolute POSIX
# path, the child is the Perl helper in a test stage (seam_helper) and its subcommand is one of
# @SEAM_SUBS, whose writes under a store root all take it through util::root_form (the watch and
# report subcommands, @RAW_ROOT_SUBS, take theirs as written; a call with no subcommand word, or
# one not listed, keeps this host's reading): util::_win_to_posix then
# reads C:\x as <CYGDRIVE>/c/x, and util::root_form gives that or nothing (root-invalid, nothing
# written: a STORE_TEST_OS other than msys or cygwin), so the root is checked where the helper
# could write. No other seam is taken: under STORE_TEST_OS, STORE_TEST_NO_CYGWIN or a stand-in
# Cygwin sub of a planted perl the root is read as this host reads it, and refused outside the
# work dirs, so the guard never takes the helper's word that it writes nothing (a step that means
# such a root has a Windows skip).
sub seam_root {
    my ($v, $env, $argv, $cwd) = @_;
    return undef unless $WINDOWS && defined $v && $v =~ m{\A[A-Za-z]:[\\/]};
    my $top = ($env || {})->{STORE_TEST_CYGDRIVE};
    return undef unless defined $top && $top =~ m{\A/} && $SEAM_SUB{_sub_word($argv) // ''} && seam_helper($env, $argv, $cwd);
    (my $x = $v) =~ tr{\\}{/};
    $x =~ s{\A([A-Za-z]):}{$top . '/' . lc $1}e;
    return msys_canon(_lexnorm($x));
}

# _sub_word(argv) -> the helper subcommand a child's argv names: the word after the program (a
# launcher), or after a main.pl word (perl main.pl <sub>); undef when there is none
sub _sub_word {
    my @w = grep { defined } @{ $_[0] || [] };
    return defined $w[1] && $w[1] =~ m{(?:\A|/)main\.pl\z} ? $w[2] : $w[1];
}

# _exec_path(word, env, cwd) -> the file exec starts for an argv[0] word (the runner's exec is
# execvp, after the chdir to cwd and with the child's env): a word holding a `/` read against cwd
# (real_path); a bare word looked up on the child's PATH, each part in order (an empty one is the
# cwd, a relative one read against it), the first that names an executable file. undef when the
# child has no PATH or no part names one, so a bare word is never read as a file in the cwd.
sub _exec_path {
    my ($w, $env, $cwd) = @_;
    return undef unless defined $w && $w ne '';
    return real_path($w, $cwd) if index($w, '/') >= 0;
    my $path = ($env || {})->{PATH};
    return undef unless defined $path && $path ne '';
    for my $d (split /:/, $path, -1) {
        my $f = real_path(($d eq '' ? '.' : $d) . "/$w", $cwd);
        return $f if defined $f && -f $f && -x _;
    }
    return undef;
}

# seam_helper(env, argv, cwd) -> 1 when the child is the Perl helper of a test stage, the one
# reader of the STORE_TEST_* seams, else 0: STORE_TEST_MODE=1; argv[0] is a launcher
# <root>/scripts/<name>-store (the file exec starts: _exec_path, a bare word through the child's
# PATH) or a program named perl given <root>/helper/main.pl (the launcher and main.pl each by its
# real path, as the launcher and helper/lib/testgate.pm find their root);
# that root, CLAUDE_PLUGIN_ROOT and STORE_PLUGIN_ROOT each hold the test-stage marker
# .store-test-stage, a regular file (no link) owned by this account (testgate::marked); and no
# call goes to the native helper, which reads none of these seams: STORE_HELPER unset or perl,
# and for a launcher (unless STORE_HELPER is perl) STORE_NATIVE_SUBS with no word in it and a
# routing table (store_native) that names none.
# The perl that runs (that argv[0], or the first perl on the child's PATH for a launcher) is
# matched by name, not checked to be a real perl: a case may plant one (RF-9's wrapper runs the
# real perl on the staged main.pl with a stand-in Cygwin sub, as Git Bash's perl has one). This
# reading only decides where the guard looks for the helper's store roots; a program a case
# plants and runs can write anywhere on a host with no OS write sandbox (Windows) whatever the
# guard reads, so a real-perl check here would hold nothing back and would refuse RF-9's steps.
sub seam_helper {
    my ($env, $argv, $cwd) = @_;
    $env ||= {};
    return 0 unless ($env->{STORE_TEST_MODE} // '') eq '1';
    my @w = grep { defined } @{ $argv || [] };
    return 0 unless @w;
    my $hs = $env->{STORE_HELPER} // '';
    return 0 unless $hs eq '' || $hs eq 'perl';
    my ($root, $launcher);
    my $a0 = _exec_path($w[0], $env, $cwd) // '';
    if ($a0 =~ m{\A(.+)/scripts/[^/]+-store\z}s) {
        ($root, $launcher) = ($1, $a0);
    } elsif ($w[0] =~ m{(?:\A|/)perl(?:\.exe)?\z} && defined $w[1] && (real_path($w[1], $cwd) // '') =~ m{\A(.+)/helper/main\.pl\z}s) {
        $root = $1;
    } else {
        return 0;
    }
    if (defined $launcher && $hs ne 'perl') {
        return 0 if ($env->{STORE_NATIVE_SUBS} // '') =~ /\S/;
        open(my $fh, '<:raw', $launcher) or return 0;
        my $routed;
        while (my $l = <$fh>) { if ($l =~ /\Astore_native='([^']*)'\s*\z/) { $routed = $1; last } }
        close $fh;
        return 0 unless defined $routed && $routed !~ /\S/;
    }
    for my $r ($root, grep { defined && $_ ne '' } map { $env->{$_} } qw(CLAUDE_PLUGIN_ROOT STORE_PLUGIN_ROOT)) {
        my $p = $r eq $root ? $r : child_path($r, $env, $cwd);
        return 0 unless defined $p;
        my @l = lstat "$p/.store-test-stage";
        return 0 unless @l && -f _ && !-l _ && $l[4] == $<;
    }
    return 1;
}

# a plain JSON file's data (JSON::PP, core): undef when it is absent; dies when it does not parse
sub _json_file {
    my ($f) = @_;
    return undef unless -f $f;
    open(my $fh, '<:raw', $f) or return undef;
    local $/;
    my $raw = <$fh>;
    close $fh;
    require JSON::PP;
    my $d = eval { JSON::PP->new->utf8->allow_nonref->decode($raw) };
    die "$f does not parse as JSON\n" if !defined $d && $@;
    return $d;
}

# _settings_file(f): the child's settings file as the helper reads it (settings.pm options_source:
# util::read_file, then jsonc::decode under eval): undef when it is absent or unreadable; dies when
# it does not parse that way either. jsonc takes the bytes as UTF-8 when they are, else as they are
# (one character per byte, Latin-1), and reads a lone surrogate escape as U+FFFD; JSON::PP refuses
# both, so it gets the text in jsonc's form (characters, lone surrogate escapes made \ufffd). Any
# other text jsonc refuses JSON::PP refuses too (the same strict grammar), so a file that does not
# parse here holds no option for the helper either
sub _settings_file {
    my ($f) = @_;
    return undef unless -f $f;
    open(my $fh, '<:raw', $f) or return undef;
    local $/;
    my $raw = <$fh>;
    close $fh;
    return undef unless defined $raw;
    my $text = $raw;
    $text = $raw unless utf8::decode($text);
    $text =~ s{(\\\\)|\\u([dD][89abAB][0-9a-fA-F]{2})(\\u[dD][c-fC-F][0-9a-fA-F]{2})?|\\u[dD][c-fC-F][0-9a-fA-F]{2}}{
        defined $1 ? $1 : defined $2 && defined $3 ? "\\u$2$3" : '\\ufffd' }ge;
    require JSON::PP;
    my $d = eval { JSON::PP->new->allow_nonref->decode($text) };
    die "$f does not parse as JSON\n" if !defined $d && $@;
    return $d;
}

# write_roots(env, argv, cwd) -> ([what, value]...): every folder or file the child is told to
# write in, from every place the helper reads one (settings.pm resolve: a flag, then
# CLAUDE_PLUGIN_OPTION_<KEY>, then the settings file, then the manifest default; all are read,
# not only the one that wins): @WRITE_ROOT_KEYS in env; an argv @WRITE_ROOT_FLAGS value (`--f v`
# or `--f=v`); each pluginConfigs entry's option of @OPTION_ROOT_KEYS in the child's settings file
# (CLAUDE_CONFIG_DIR, else HOME/.claude, then settings.json); the userConfig default of those keys
# in the manifest of each plugin the child names (a launcher <root>/scripts/<name>-store word,
# CLAUDE_PLUGIN_ROOT, STORE_PLUGIN_ROOT). A manifest that does not parse gives a [what, undef]
# entry (refused: its defaults cannot be read); a settings file that does not parse gives none (the
# helper takes nothing from it). A file option (@OPTION_READ_KEYS) from the settings file or the
# manifest comes as [what, value, 1]: a path read or run, not written, held by the real-home rule
# alone. A store root (an @OPTION_ROOT_KEYS value from any of those places, or a --root but
# prune's) comes as [what, value, read, 1]: the helper reads it through util::root_form, so
# root_problems may read a drive form of it through the child's test drive stand-in (seam_root);
# prune's --root comes with no store tag (%STORE_ROOT_FLAG below says why). A store root the
# helper reads as root-invalid (util::root_form: relative, a drive form off Windows) is still read
# against the child's cwd, as the helper's clean_path once read it.
our %WRITE_FLAG = map { $_ => 1 } @WRITE_ROOT_FLAGS;
# _opt_word(word) -> (--name, value or undef) for an option word as the helper's Getopt::Long
# reads one (skills::cli::opts: no bundling, so `--name`, `-name` and, with its default prefix
# pattern, `+name`, each also as `<prefix>name=value`); () for any other word. Every spelling of
# a write flag is a write flag, and every spelling of --apply ends a prune dry run
sub _opt_word {
    my ($w) = @_;
    return () unless defined $w && $w =~ /\A(?:--|-|\+)([A-Za-z0-9][A-Za-z0-9_-]*)(?:=(.*))?\z/s;
    return ("--$1", $2);
}
our %READ_KEY = map { $_ => 1 } @OPTION_READ_KEYS;
# the store roots among them, the only write roots seam_root reads: an option-root env name and
# flag (the subcommands of @SEAM_SUBS read each through util::root_form: paths.pm's roots, a
# --root, which names the handoff_root in settings.pm's flag table and begin's). Prune reads its
# --root through skills::util::abs_path instead, joined to the cwd, and lists it, never deletes there, so
# write_roots gives prune's --root no store tag and it keeps this host's reading (a drive form
# outside the work dirs is refused)
our %STORE_ROOT_ENV = map { ('CLAUDE_PLUGIN_OPTION_' . uc($_) => 1) } @OPTION_ROOT_KEYS;
our %STORE_ROOT_FLAG = map { $_ => 1 } '--root', map { my $d = $_ =~ tr/_/-/r; ("--$d", "--$_") } @OPTION_ROOT_KEYS;
sub write_roots {
    my ($env, $argv, $cwd) = @_;
    $env ||= {};
    my @r;
    for my $k (@WRITE_ROOT_KEYS) { push @r, ["the write root $k", $env->{$k}, undef, $STORE_ROOT_ENV{$k}] if defined $env->{$k} && $env->{$k} ne '' }
    my @w = grep { defined } @{ $argv || [] };
    # a prune dry run (the subcommand word right after the program, or after a main.pl word, with
    # no --apply) writes nothing under its --root: it lists and prints a plan hash (skills/prune.pm),
    # so its --root is read, held by the real-home rule alone (HT-PR-04: a root at the macOS join
    # point, /System/Volumes/Data, is refused by the helper itself). Any other --root, and a
    # prune's with --apply, is a write root
    my $sub = _sub_word(\@w);
    my $dry_prune = defined $sub && $sub eq 'prune' && !grep { my ($f) = _opt_word($_); defined $f && $f eq '--apply' } @w;
    for my $i (0 .. $#w) {
        my ($f, $v) = _opt_word($w[$i]);
        next unless defined $f && $WRITE_FLAG{$f};
        my @read = ($dry_prune && $f eq '--root' ? 1 : undef, $STORE_ROOT_FLAG{$f} && !($f eq '--root' && defined $sub && $sub eq 'prune') ? 1 : undef);
        if (!defined $v) {
            push @r, ["the argv $w[$i]", $w[$i + 1], @read] if defined $w[$i + 1] && $w[$i + 1] ne '';
            next;
        }
        push @r, ["the argv " . ($w[$i] =~ s/=.*\z//sr), $v, @read] if $v ne '';
    }
    my $cd = defined $env->{CLAUDE_CONFIG_DIR} && $env->{CLAUDE_CONFIG_DIR} ne '' ? child_path($env->{CLAUDE_CONFIG_DIR}, $env, $cwd)
           : defined $env->{HOME} && $env->{HOME} ne '' ? child_path("$env->{HOME}/.claude", $env, $cwd) : undef;
    if (defined $cd) {
        my $f = "$cd/settings.json";
        # a settings file that does not parse holds no roots for the helper either: it reads the
        # file with jsonc::decode under eval and takes no option from it when that fails (AT-IA-05,
        # AT-SW-02: the helper refuses or falls back, writing nothing the file names). It is read
        # here as jsonc reads it (_settings_file: bytes that are not UTF-8, a lone surrogate
        # escape), so a file the helper reads is never passed unchecked
        my $s = eval { _settings_file($f) };
        if (!$@ && ref $s eq 'HASH' && ref $s->{pluginConfigs} eq 'HASH') {
            for my $e (sort keys %{ $s->{pluginConfigs} }) {
                my $o = ref $s->{pluginConfigs}{$e} eq 'HASH' ? $s->{pluginConfigs}{$e}{options} : undef;
                next unless ref $o eq 'HASH';
                for my $k (@OPTION_ROOT_KEYS, @OPTION_READ_KEYS) {
                    push @r, ["the settings file's $e option $k", "$o->{$k}", $READ_KEY{$k}, !$READ_KEY{$k}] if defined $o->{$k} && !ref $o->{$k} && "$o->{$k}" ne '';
                }
            }
        }
    }
    my (@pr, %ps);
    my @cand = ((map { m{\A(.+)/scripts/[^/]+-store(?:\.exe)?\z}s ? $1 : () } @w),
                (grep { defined && $_ ne '' } map { $env->{$_} } qw(CLAUDE_PLUGIN_ROOT STORE_PLUGIN_ROOT)));
    for my $root (@cand) {
        my $m = child_path("$root/.claude-plugin/plugin.json", $env, $cwd);
        push @pr, $m if defined $m && !$ps{$m}++;
    }
    for my $m (@pr) {
        my $d = eval { _json_file($m) };
        if ($@) { push @r, ["the manifest $m (it does not parse, so its defaults cannot be read)", undef]; next }
        my $uc = ref $d eq 'HASH' && ref $d->{userConfig} eq 'HASH' ? $d->{userConfig} : {};
        for my $k (@OPTION_ROOT_KEYS, @OPTION_READ_KEYS) {
            my $v = ref $uc->{$k} eq 'HASH' ? $uc->{$k}{default} : undef;
            push @r, ["the manifest $m default of $k", "$v", $READ_KEY{$k}, !$READ_KEY{$k}] if defined $v && !ref $v && "$v" ne '';
        }
    }
    return @r;
}

sub root_problems {
    my ($env, $roots, $argv, $cwd, %o) = @_;
    my @why;
    my @rf = _root_forms($roots);
    my @ro = _root_forms([grep { defined } @{ $o{readonly} || [] }, $REPO_DEFAULT]);
    # each write root, read as the helper reads it (child_path), lies in the work dirs by its text
    # and its real path, and every link under it resolves inside them too
    my @read;
    for my $r (write_roots($env, $argv, $cwd)) {
        my ($what, $v, $read, $store) = @$r;
        if (!defined $v) { push @why, $what; next }
        my $s = $store && !$read ? seam_root($v, $env, $argv, $cwd) : undef;
        my $p = $s // child_path($v, $env, $cwd);
        if (!defined $p) { push @why, "$what $v has no path to check here (a ~ with no HOME, or no POSIX spelling)"; next }
        if ($read) { push @read, [$what, $p]; next }
        push @why, @{ path_problems($p, $roots, what => $what . (defined $s ? " $v, read through STORE_TEST_CYGDRIVE as" : $p eq $v ? '' : " $v, read as")) };
        my $rp = real_path($p);
        # a recording's folder gets some six files a call: the default of 20000 ended a suite after 3,300 calls
        my $max = $what eq 'STORE_RECORD_DIR' ? 200000 : undef;
        push @why, map { "under $what: $_" } @{ tree_problems($rp, $roots, $max) } if defined $rp && -d $rp && _in($rp, \@rf);
    }
    my @words = grep { defined } @{ $argv || [] };
    if (defined $cwd && $cwd =~ m{\A/}) {
        my $r = real_path($cwd);
        push @why, @{ git_problems($cwd, $roots) } if defined $r && _in($r, \@rf);
    }
    return \@why if $o{allow_claude};
    # any other absolute path in a real home: only the work dirs and the read-only checkout there
    # (argv[0] is the program run, read like PATH's folders: an interpreter in a home is fine; the
    # real Claude Code binary is refused apart)
    my %wr = map { $_ => 1 } @WRITE_ROOT_KEYS;
    my @named = ((map { [$_, $env->{$_}] } grep { !$HOME_KEYS{$_} && !$READ_LIST_KEYS{$_} && !$wr{$_} && $_ ne $REAL_PROFILE_KEY } sort keys %$env),
                 (map { ['an argv word', $_] } @words[1 .. $#words]), (defined $cwd ? (['the cwd', $cwd]) : ()), @read);
    for my $n (@named) {
        my ($k, $v) = @$n;
        # every value read as the helper would read a path it is given: a relative one against
        # the cwd (word_forms with rel), so `../../<home>/./.claude/x` is the path it names
        my $parts = word_forms($v, $env, $cwd, 1);
        for my $part (@$parts) {
            my $lex = _lexnorm($part);
            my $r = real_path($part);
            next if (_in($lex, \@rf) || _in($lex, \@ro)) && defined $r && (_in($r, \@rf) || _in($r, \@ro));
            my $h = in_real_home($part);
            if (defined $h) { push @why, "$k $part lies in the real home $h (only the work dirs and the read-only checkout may be named there)"; last }
        }
    }
    return \@why;
}

# git_problems(dir, roots) -> [why] for git run in dir: the repository git finds from dir,
# searched up through the work dirs, is a folder or a gitfile (`gitdir: X`) whose real path lies
# in them, and its commondir, its core.worktree and an include.path of its config lie in them
# too, so git cannot be pointed at a repository outside them (a real .claude's, a user's
# repo). A dir with no .git up to the work dirs' top gives none here: the caller stops git's
# own search there (GIT_CEILING_DIRECTORIES). A dir outside the work dirs gives none either (the
# other rules hold it).
# _unmakable(path) -> 1 when nothing is at path (no file, no link) and the nearest folder up from
# it (by text) that exists is a folder this account cannot write in, so no process of this account
# can make path
sub _unmakable {
    my ($p) = @_;
    return 0 unless defined $p && $p =~ m{\A/};
    my $d = _lexnorm($p);
    return 0 if -e $d || -l $d;
    while ($d ne '/') {
        $d =~ s{/[^/]+\z}{};
        $d = '/' if $d eq '';
        next unless -e $d || -l $d;
        return -d $d && !-w $d ? 1 : 0;
    }
    return 0;
}
# _git_path(t, base) -> a path git reads from a gitfile, a commondir or a config value, as git on
# this host reads it: absolute when it starts with `/`, and on Windows also with a drive (C:/x,
# C:\x, C:x) or a `\` (Git for Windows' is_absolute_path), which is read in its POSIX spelling
# (posix_of) where this Perl has one and kept as written where not, so path_problems refuses it
# (no POSIX spelling to check, or not absolute); any other path joined to base. Elsewhere a drive
# form is relative text, as git there reads it.
sub _git_path {
    my ($t, $base) = @_;
    return $t if $t =~ m{\A/};
    return posix_of($t) // $t if $WINDOWS && $t =~ m{\A(?:[A-Za-z]:|\\)};
    return "$base/$t";
}
sub git_problems {
    my ($dir, $roots) = @_;
    my @rf = _root_forms($roots);
    my $d = real_path($dir);
    return [] unless defined $d && _in($d, \@rf);
    while (_in($d, \@rf)) {
        my $g = "$d/.git";
        if (-l $g || -e $g) {
            my @why;
            my $gd = $g;
            if (-f $g) {
                my $l = '';
                if (open(my $fh, '<:raw', $g)) { $l = <$fh> // ''; close $fh }
                my ($t) = $l =~ /\Agitdir:[ \t]*(.*?)[ \t\r\n]*\z/s;
                return ["git: $g is a gitfile with no gitdir line"] unless defined $t && $t ne '';
                $gd = _git_path($t, $d);
                # a gitfile naming nothing that this account could make (gitdir: /nonexistent/...:
                # no file or link there, and the nearest folder up that exists is not writable)
                # is no repository: git stops with "not a git repository" and writes nothing
                # there, and nothing of this account can make it one. A missing gitdir outside
                # the work dirs in a writable folder stays refused (git init would make it), in
                # every form git reads as absolute (_git_path: a drive form on Windows too). On
                # Git for Windows' noacl mounts every folder reads writable, so a case's broken
                # gitfile names a missing gitdir inside the work dirs instead (AT-GR-01:
                # gitdir: ../gone/...), which the check below passes on every host.
                return [] if _unmakable($gd);
            }
            push @why, map { "git: $_" } @{ path_problems($gd, $roots, what => "the repository $g names") };
            my $rgd = real_path($gd);
            return \@why if @why || !defined $rgd || !-d $rgd;
            my @cfg = ("$rgd/config");
            if (open(my $ch, '<:raw', "$rgd/commondir")) {
                my $c = <$ch> // '';
                close $ch;
                $c =~ s/[ \t\r\n]+\z//;
                if ($c ne '') {
                    my $cd = _git_path($c, $rgd);
                    push @why, map { "git: $_" } @{ path_problems($cd, $roots, what => "the commondir of $g") };
                    push @cfg, "$cd/config";
                }
            }
            for my $cf (@cfg) {
                open(my $fh, '<:raw', $cf) or next;
                my $sec = '';
                while (my $l = <$fh>) {
                    if ($l =~ /\A\s*\[\s*([A-Za-z0-9.-]+)/) { $sec = lc $1; next }
                    my ($key, $val) = $l =~ /\A\s*([A-Za-z0-9-]+)\s*=\s*(.*?)\s*\z/ or next;
                    $key = lc $key;
                    next unless ($sec eq 'core' && $key eq 'worktree') || ($sec =~ /\Ainclude/ && $key eq 'path');
                    $val =~ s/\A"(.*)"\z/$1/;
                    my $vp = _git_path($val, $rgd);
                    push @why, map { "git: $_" } @{ path_problems($vp, $roots, what => "$sec.$key in $cf") };
                }
                close $fh;
            }
            return \@why;
        }
        last if $d eq '/';
        $d =~ s{/[^/]+\z}{};
        $d = '/' if $d eq '';
    }
    return [];
}

# git_ceiling(roots) -> the GIT_CEILING_DIRECTORIES value that stops git's repository search at
# the work dirs' top: each root's parent folder (its real path), so git looks in the root itself
# and never above it
sub git_ceiling {
    my ($roots) = @_;
    my %s;
    return join(':', grep { !$s{$_}++ } map { my $r = real_path($_) // $_; $r =~ s{/[^/]+\z}{}; $r eq '' ? '/' : $r }
                     grep { defined && $_ ne '' } @{ $roots || [] });
}

# ---------------------------------------------------------------- the OS write sandbox
# sandbox_kind() -> 'sandbox-exec' (macOS), 'bwrap' (Linux, when bubblewrap runs here) or undef
# (Windows and the rest: the text rule above is the only layer there).
our $SANDBOX_EXEC = '/usr/bin/sandbox-exec';
our $SANDBOX_KIND;
sub sandbox_kind {
    return $SANDBOX_KIND if defined $SANDBOX_KIND;
    $SANDBOX_KIND = '';
    if ($^O eq 'darwin' && -x $SANDBOX_EXEC) { $SANDBOX_KIND = 'sandbox-exec' }
    elsif ($^O eq 'linux') {
        my $b = _which('bwrap', $ENV{PATH});
        if (defined $b) {
            my $pid = fork();
            if (defined $pid && $pid == 0) {
                open(STDOUT, '>', '/dev/null'); open(STDERR, '>', '/dev/null');
                { no warnings 'exec'; exec { $b } $b, '--ro-bind', '/', '/', '--dev', '/dev', '--unshare-pid', '--unshare-net', '--die-with-parent', '--', '/bin/sh', '-c', 'exit 0'; }
                POSIX::_exit(127);
            }
            if (defined $pid) { waitpid($pid, 0); $SANDBOX_KIND = 'bwrap' if $? == 0 }
        }
    }
    return $SANDBOX_KIND eq '' ? undef : $SANDBOX_KIND;
}

# helper_in_sandbox() -> 1 when a runner starts the helper itself (its staged launcher) in the OS
# write sandbox too, as every other child: macOS (sandbox-exec), where the profile starts the
# set-uid ps out of the sandbox (@OUT_EXEC) and nothing else. Then no program the helper runs (a
# case's stub on PATH, perl as the launcher finds it, a git hook or core.fsmonitor in a case's
# repo, a queue_cmd) and no code its own launcher is pointed at can write outside the case folder,
# whatever its text. 0 under bwrap (Linux: its --unshare-pid would hide the pids the helper reads,
# so the helper runs outside it, held by the text rule and the outside checks) and where there is
# no sandbox (Windows).
sub helper_in_sandbox { return (sandbox_kind() // '') eq 'sandbox-exec' && @Isolate::OUT_EXEC ? 1 : 0 }

# sandbox_argv(argv, writable) -> argv wrapped in the OS write sandbox: the process and all it
# starts may write files only in the writable folders (and /dev/null, /dev/zero, /dev/fd/*, a
# terminal's output); it may not ioctl a terminal (no TIOCSTI into the user's shell) and, on
# macOS, opens no unix socket (no Docker or other daemon asked to write for it), makes no
# LaunchServices open (lsopen) and sends no AppleEvent (no app such as Terminal runs a file for it). It may run
# anything (a case's stubs in its temp folder) and reach the network by IP. A writable folder
# that is or holds a real home, or lies in a real home's .claude or .config, is refused (dies).
# Not held: a write a process outside the sandbox makes for the child through a channel left
# open (macOS mach services such as launchd's), and reads.
# readonly => [dirs]: folders in the writable ones that stay read-only in the sandbox (the
# caller's staged plugin and stub folders: code that later runs outside it); marks => [files]:
# files in those that stay writable (a stub's call mark).
# The programs a sandboxed child may not run: each asks a process outside the sandbox (launchd,
# another app, the at and cron daemons) to run code for it with the real HOME.
our @NO_EXEC = qw(/bin/launchctl /usr/bin/osascript /usr/bin/open /usr/bin/at /usr/bin/batch /usr/bin/atq /usr/bin/atrm
                  /usr/bin/crontab /usr/bin/automator /usr/bin/shortcuts);
# The one program a sandboxed process starts out of its sandbox (macOS: `process-exec ... (with
# no-sandbox)`): the system's set-uid ps, which macOS will not start inside a sandbox and the
# helper reads process start times and parents with. It writes nothing, runs nothing and takes no
# file to read or write from its argv; a set-uid start drops DYLD_* and the like. So the helper
# itself runs in the sandbox (helper_in_sandbox), and so does all it starts but ps.
our @OUT_EXEC = grep { $^O eq 'darwin' } qw(/bin/ps);
sub sandbox_argv {
    my ($argv, $writable, %o) = @_;
    my $kind = sandbox_kind() // die "no OS write sandbox here\n";
    my (@ws, %seen);
    for my $w (grep { defined && $_ ne '' } @{ $writable || [] }) {
        # the folder itself, never what a link put in its place leads to: a writable folder that
        # is a link, or a pinned root that is no longer the folder the runner made, is refused
        die "a sandbox folder $w is a link (to " . (real_path($w) // 'nowhere') . "), not a folder\n" if -l _trim($w);
        my $pp = pin_problems($w);
        die "a sandbox folder $w: @$pp\n" if @$pp;
        my $r = resolved($w) // die "a sandbox folder $w does not resolve\n";
        die "a sandbox folder $w is not absolute\n" unless $r =~ m{\A/};
        die "$w may not be writable in the sandbox (a real home or its config)\n"
            if $r eq '/' || is_real_home($r) || defined _in_real_config($r) || grep { _in($_, [$r]) } @REAL_HOMES;
        push @ws, $r unless $seen{$r}++;
    }
    die "a sandbox needs a writable folder\n" unless @ws;
    my @ro = grep { defined } map { resolved($_) } grep { defined && $_ ne '' && -e } @{ $o{readonly} || [] };
    my @marks = grep { defined } map { resolved($_) } grep { defined && $_ ne '' } @{ $o{marks} || [] };
    if ($kind eq 'sandbox-exec') {
        for my $w (@ws, @ro, @marks) { die "a sandbox path holds a quote, backslash or line break: $w\n" if $w =~ /["\\\n\r\0]/ }
        my $tty = '(literal "/dev/tty") (regex #"^/dev/ttys[0-9]+$")';
        # the last rule that matches wins: writes only in ws, the readonly folders in them denied
        # again (their marks allowed), no socket out or in (IP or unix: no daemon such as Docker
        # is asked to act for the child), none of @NO_EXEC run
        my @mark = $o{mark} ? (_mark_ok($o{mark}) ? (Cwd::abs_path($o{mark}[0])) : die "not a sandbox mark: @{ $o{mark} }\n") : ();
        my $prof = join("\n", '(version 1)', '(allow default)', '(deny file-write*)',
            '(allow file-write* ' . join(' ', map { qq{(subpath "$_")} } @ws) .
            qq{ (literal "/dev/null") (literal "/dev/zero") (literal "/dev/dtracehelper") (regex #"^/dev/fd/") $tty)},
            # each writable folder's own entry stays as the runner made it: no rmdir, rename,
            # replace or mode change of the root itself, while everything below it is writable
            '(deny file-write* ' . join(' ', map { qq{(literal "$_")} } @ws) . ')',
            (@ro ?('(deny file-write* ' . join(' ', map { qq{(subpath "$_")} } @ro) . ')') : ()),
            (@marks ? ('(allow file-write-data ' . join(' ', map { qq{(literal "$_")} } @marks) . ')') : ()),
            "(deny file-ioctl $tty)", '(deny network-outbound)', '(deny network-inbound)', '(deny network-bind)',
            # what open and osascript (@NO_EXEC) would ask for, asked through the APIs themselves:
            # a LaunchServices open (a .command file run by Terminal) and an AppleEvent to an app
            '(deny lsopen)', '(deny appleevent-send)',
            '(deny process-exec ' . join(' ', map { qq{(literal "$_")} } @NO_EXEC) . ')',
            # the run's mark (sandbox_mark): its first file may not be read here, so reap_marked
            # finds every process of this sandbox, one that left its session too
            (map { qq{(deny file-read* (literal "$_"))} } @mark),
            (map { qq{(allow process-exec (literal "$_") (with no-sandbox))} } @OUT_EXEC), '');
        return [$SANDBOX_EXEC, '-p', $prof, @$argv];
    }
    my $b = _which('bwrap', $ENV{PATH});
    # --unshare-pid: the sandbox's processes end with its first one (no survivor outlives a step);
    # the readonly folders and the @NO_EXEC programs bound read-only or over with /dev/null (each
    # program at its real path: bwrap makes no bind over a link, and Ubuntu's /usr/bin/open is one)
    return [$b, '--ro-bind', '/', '/', '--dev', '/dev', '--proc', '/proc', (map { ('--bind', $_, $_) } @ws),
            (map { ('--ro-bind', $_, $_) } @ro), (map { ('--bind', $_, $_) } grep { -e } @marks),
            (map { ('--ro-bind', '/dev/null', $_) } grep { defined } map { real_path($_) } grep { -e } @NO_EXEC),
            '--unshare-pid', '--unshare-net', '--new-session', '--die-with-parent', '--', @$argv];
}

# ---------------------------------------------------------------- survivors (macOS)
# A sandboxed child that leaves its session (setsid, or posix_spawn's POSIX_SPAWN_SETSID or
# SETPGROUP, which no sandbox rule on the setsid and setpgid calls holds) is out of reach of a
# kill by process group, and once its parent ends launchd takes it. What it cannot leave is its
# sandbox: sandbox_mark(dir) makes the run's mark, two files in dir (a folder no sandboxed child
# may write: the stub folder), sandbox_argv(mark => it) denies reading the first in the profile,
# and reap_marked(mark) kills every process of this account whose sandbox denies reading that
# file while it allows reading the one beside it (sandbox_check by pid, in tools/lib/isolate.py
# --reap-loop, a coprocess started once). No other profile denies a read of a file by its random
# name while it allows its neighbour, and an unsandboxed process may read both, so nothing else
# is killed. Bwrap needs none (--unshare-pid ends the sandbox's processes with its first one);
# Windows has no sandbox.
sub _mark_ok {
    my ($m) = @_;
    return ref $m eq 'ARRAY' && @$m == 2 && defined $m->[0] && defined $m->[1] && $m->[1] eq "$m->[0]-open"
        && $m->[0] =~ m{\A/.*/sbx-fp-[0-9a-f]{24}\z}s && -f $m->[0] && -f $m->[1] ? 1 : 0;
}
sub sandbox_mark {
    my ($dir) = @_;
    open(my $r, '<:raw', '/dev/urandom') or die "read /dev/urandom: $!\n";
    read($r, my $b, 12) == 12 or die "read /dev/urandom: $!\n";
    close $r;
    my $f = "$dir/sbx-fp-" . unpack('H*', $b);
    for my $x ($f, "$f-open") {
        sysopen(my $fh, $x, POSIX::O_WRONLY() | POSIX::O_CREAT() | POSIX::O_EXCL(), 0644) or die "write $x: $!\n";
        print $fh "Isolate.pm sandbox mark\n";
        close $fh or die "write $x: $!\n";
    }
    return [$f, "$f-open"];
}
our ($REAPER_PID, $REAPER_IN, $REAPER_OUT, $REAPER_KEY);
sub _reaper_stop {
    return unless $REAPER_PID;
    close $REAPER_IN if $REAPER_IN;
    close $REAPER_OUT if $REAPER_OUT;
    kill 'KILL', $REAPER_PID;
    waitpid($REAPER_PID, 0);
    ($REAPER_PID, $REAPER_IN, $REAPER_OUT, $REAPER_KEY) = ();
}
END { local $?; _reaper_stop() if $REAPER_PID && $REAPER_KEY && $REAPER_KEY =~ /\A$$ / }
# reap_marked(mark) -> how many processes it killed (dies when one does not stop or the reaper
# fails); 0 at once where there is no sandbox-exec or no mark
sub reap_marked {
    my ($mark) = @_;
    return 0 unless $mark && (sandbox_kind() // '') eq 'sandbox-exec';
    die "not a sandbox mark: @$mark\n" unless _mark_ok($mark);
    my $key = "$$ $mark->[0]";
    if (!($REAPER_PID && $REAPER_KEY eq $key)) {
        _reaper_stop() if $REAPER_PID && $REAPER_KEY =~ /\A$$ /;
        ($REAPER_PID, $REAPER_IN, $REAPER_OUT) = ();
        my $py = (grep { -x } '/usr/bin/python3')[0] // _which('python3', $ENV{PATH}) // die "no python3 here to reap the sandbox's processes\n";
        my $lib = "$REPO_DEFAULT/tools/lib/isolate.py";
        die "no $lib to reap the sandbox's processes\n" unless -f $lib;
        require IPC::Open2;
        $REAPER_PID = IPC::Open2::open2(my $out, my $in, $py, '-I', '-B', $lib, '--reap-loop', @$mark);
        ($REAPER_IN, $REAPER_OUT, $REAPER_KEY) = ($in, $out, $key);
        my $old = select($in); $| = 1; select($old);
    }
    print {$REAPER_IN} "reap\n" or die "the sandbox reaper: $!\n";
    my $rin = '';
    vec($rin, fileno($REAPER_OUT), 1) = 1;
    die "the sandbox reaper did not answer in 60 s\n" unless select(my $rout = $rin, undef, undef, 60);
    my $l = readline($REAPER_OUT);
    die "the sandbox reaper ended\n" unless defined $l;
    return $1 if $l =~ /\Aok (\d+)\s*\z/;
    chomp $l;
    die "the sandbox reaper: $l\n";
}

sub guard {
    my ($env, $what, $roots, $argv, %o) = @_;
    my $why = problems($env, $roots, $argv, $o{cwd}, %o);
    die "refused to start " . ($what // 'a child') . ': ' . join('; ', @$why) . "\n" if @$why;
    return 1;
}

sub path_guard {
    my ($p, $what, $roots, %o) = @_;
    my $why = path_problems($p, $roots, %o, what => $what);
    die "refused $what: " . join('; ', @$why) . "\n" if @$why;
    return 1;
}

sub link_guard {
    my ($link, $to, $what, $roots) = @_;
    my $why = link_problems($link, $to, $roots);
    die "refused $what: " . join('; ', @$why) . "\n" if @$why;
    return 1;
}

sub _mkdir_p {
    my ($d) = @_;
    return if -d $d;
    (my $up = $d) =~ s{/[^/]+/*\z}{};
    _mkdir_p($up) if $up ne '' && $up ne $d;
    mkdir $d or -d $d or die "mkdir $d: $!\n";
}

sub isolate_env {
    my ($base, %o) = @_;
    my $home = "$base/home";
    _mkdir_p("$home/.config");
    _mkdir_p("$base/stub-bin");
    my $mark = "$base/stub-bin/claude-called";
    (my $q = $mark) =~ s/'/'\\''/g;
    my $stub = "$base/stub-bin/claude";
    open(my $fh, '>:raw', "$stub.tmp-$$") or die "write $stub: $!\n";
    # the mark is made here, so a sandboxed stub only appends to it (sandbox_argv marks: data
    # alone), and the stub never appends through a link put in its place
    print $fh "#!/bin/sh\n# Isolate.pm stub: a claude call from a test ends here\n[ -L '$q' ] || printf 'claude %s\\n' \"\$*\" >> '$q'\nexit 1\n";
    close $fh or die "write $stub: $!\n";
    chmod 0755, "$stub.tmp-$$";
    rename("$stub.tmp-$$", $stub) or die "rename $stub: $!\n";
    if (!-e $mark && !-l $mark) { open(my $mh, '>>:raw', $mark) or die "write $mark: $!\n"; close $mh }
    delete @ENV{ grep { /$STRIP_RE/ } keys %ENV };
    $ENV{PATH} = join(':', grep { !defined config_of($_) } split(/:/, $ENV{PATH} // '', -1)) if defined $ENV{PATH};
    delete @ENV{ grep { $_ ne 'PATH' && defined config_of($ENV{$_}) } keys %ENV };
    # a temp root in a real home (Windows' TEMP in the profile) moves into base; any other value
    # that names a path in a real home outside the read-only checkout goes (the real-home rule)
    my @ro = _root_forms([grep { defined } @{ $o{readonly} || [] }, $REPO_DEFAULT]);
    my $inhome = sub {    # problems' reading (word_forms with rel), from this process's cwd
        my $parts = word_forms($_[0], undef, undef, 1);
        for my $p (@$parts) {
            my $r = real_path($p);
            next if _in(_lexnorm($p), \@ro) && defined $r && _in($r, \@ro);
            return 1 if defined in_real_home($p);
        }
        return 0;
    };
    # own_tmp: every temp root in base (a runner in the OS write sandbox may write nowhere else)
    for my $k (qw(TMPDIR TMP TEMP)) {
        next unless $o{own_tmp} ? ($k eq 'TMPDIR' || exists $ENV{$k}) : (exists $ENV{$k} && $inhome->($ENV{$k}));
        _mkdir_p("$base/tmp");
        $ENV{$k} = $k eq 'TMPDIR' || !$WINDOWS ? "$base/tmp" : (win_of("$base/tmp") // "$base/tmp");
    }
    # Windows: an APPDATA or LOCALAPPDATA in a real home becomes the temp home's (isolate.py's env())
    for my $a (['APPDATA', 'AppData/Roaming'], ['LOCALAPPDATA', 'AppData/Local']) {
        next unless $WINDOWS && exists $ENV{ $a->[0] } && $inhome->($ENV{ $a->[0] });
        _mkdir_p("$home/$a->[1]");
        $ENV{ $a->[0] } = win_of("$home/$a->[1]") // "$home/$a->[1]";
    }
    delete @ENV{ grep { $_ ne 'PATH' && $_ ne $REAL_PROFILE_KEY && !$HOME_KEYS{$_} && $inhome->($ENV{$_}) } keys %ENV };
    $ENV{HOME} = $home;
    if ($o{no_xdg}) { delete $ENV{XDG_CONFIG_HOME} } else { $ENV{XDG_CONFIG_HOME} = "$home/.config" }
    if (!$WINDOWS) { $ENV{USERPROFILE} = $home }
    else { my $w = win_of($home); if (defined $w) { $ENV{USERPROFILE} = $w } else { delete $ENV{USERPROFILE} } }
    $ENV{PATH} = "$base/stub-bin" . (defined $ENV{PATH} && $ENV{PATH} ne '' ? ":$ENV{PATH}" : '');
    return { home => $home, stub => $stub, mark => $mark };
}

1;
