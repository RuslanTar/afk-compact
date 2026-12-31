#!/usr/bin/perl
# run-watch.pl: library-level driver for the watcher cases.
#
# Usage: run-watch.pl [--assume-missing LIST] [CASE_DIR...]   (default: every case dir beside _driver)
#   --assume-missing LIST  run the cases as another machine sees them, as the core runner's option
#                does: the comma-separated need tokens (symlinks, exact-modes, long-paths,
#                posix-names, unix-os, posix-paths, unix-pid1, nonroot, os-sandbox) count as missing whatever
#                this machine has. With exact-modes, expected file modes (Checker mode_is) compare
#                the owner write bit only, as on Git for Windows' noacl mounts. Only the driver's
#                view changes; the helper still sees this machine.
#
# Each case dir holds `case.pl`, which returns a hash: `files` (records to
# place), `transcript` / `subagents` (synthetic JSONL rows), `steps` (hook,
# stop, append, move, cli calls) and `expect` (a sub given the checker).
# Steps call watch::on_hook / watch::on_stop in-process with the ctx core will
# pass, plus `cli` steps that run the real launcher (`stdin_vars => 1` fills
# $WATCH, $SID, $PROJ, ... in their stdin). Every call's stdout and stderr are
# captured and must be empty unless a step says otherwise.
# A case that returns `skip => <reason>` (its input, e.g. a fixture, is not on this
# branch yet) prints `ok - <id> # SKIP <reason>` and runs nothing. A case that needs a tool
# (`needs => ["cmd:<name>"]`) that is not on PATH, or does not run there (the probe runs it:
# `<name> -c 0` for python3 and python, else `<name> --version`, and wants exit 0; a Microsoft
# Store alias under WindowsApps, which prints "Python was not found" and exits 9009, is refused
# unrun), prints `not ok - <id> # TODO not run: needs <name> (<why>)`, counted as not run, neither
# passed nor skipped; the run does not fail on it.
# Skip needs (`needs => [...]`, the core runner's tokens; unknown tokens count as met): "symlinks"
# skips under a Windows Perl whose symlink() makes no real link (Git for Windows' MSYS perl: a
# copy, or ENOENT for a missing target); "exact-modes" skips where chmod does not set the mode stat
# reads back (noacl_modes: Git for Windows' noacl mounts, where a mode 0 file stays readable);
# "nonroot" skips when the driver runs as root (uid 0 ignores file modes); "unix-os",
# "posix-names" and "posix-paths" skip under a Windows Perl; "os-sandbox" skips where the host has
# no OS write sandbox for the driver's children (Windows; a Linux without bwrap: $SANDBOX none),
# so no step is held to its case folder and nothing a step leaves running is reaped. A macOS host
# always has one (sandbox-exec): there a missing one is no skip, the steps run and fail. A case whose
# needs this machine lacks prints `ok - <id> # SKIP needs <token> (<why>)`.
# Step needs (`needs => [...]` on a step, the same tokens): a step whose needs this machine lacks
# is not run, the steps after it run as they are, and the case line is followed by `#   not run
# here: step <n> <call>[: <what>] (needs <token>: <why>)`; the run ends with a `# steps not run
# here` count. A case whose expectations rest on such a step asks `$E->met(<token>)`
# (or main::need_met at load time) and expects what the machine without the step gives.
# Expected modes: `$E->mode_is(<mode>, <want>, <msg>)` compares the whole mode, or, where chmod does
# not set the mode stat reads back (noacl_modes), only the owner write bit, and the run ends with
# a `# modes compared by the owner write bit only` count.
# Each case runs in a fresh temp HOME with STORE_TEST_MODE=1.
# Isolation (tests/helper/Isolate.pm, the rule tests/helper/run.pl keeps too): before any case
# the driver moves its own environment to a temp home in its own work folder (HOME, USERPROFILE;
# no XDG_CONFIG_HOME: the home's .config by HOME), drops CLAUDE_CONFIG_DIR, CLAUDECODE and every other CLAUDE_* and ANTHROPIC_*
# name and puts a stub claude first on PATH, so the in-process watch code and every child see
# none of them; each case's temp folder lies in that work folder, and every `cli` and `exec`
# step passes Isolate::guard before it starts (a HOME, USERPROFILE, XDG_CONFIG_HOME or
# CLAUDE_CONFIG_DIR outside the work folder, a real home, or the real Claude Code binary is
# refused). An `exec` step runs its argv as given; `refused => qr/why/` on a cli or exec step
# says the guard must refuse it, for that reason, and nothing starts (the isolation case ISO-01).
# The driver's own writes (a case's files, write, append and chmod steps) pass Isolate::path_guard
# first: the path lies in the work folder by its text and by its real path (every link on the way
# followed), so a case cannot write through a link out of it. So do the in-process calls' places
# (hook, stop, status): a step's ctx watch, root and plugin_root and its transcript path.
# A case.pl, and each of its `code` steps, is Perl run in this driver's own process: trusted code
# that no rule here reads or holds. Every `exec` step, and any start whose argv[0] is not this
# driver's staged launcher by identity (stat; no name or word decides it), starts in the OS write
# sandbox (Isolate::sandbox_argv; macOS sandbox-exec, Linux bwrap), writable only in its case's
# own folder (the staged plugin, the stub folder and the driver's home and temp folder read-only),
# in its own session, every process it leaves there killed when it ends (and every process of
# its sandbox, one that left the session too: Isolate::reap_marked), so its shell code or
# script cannot write anywhere else whatever its text says. On macOS a `cli` step (the helper)
# runs in it too, as tests/helper/run.pl's helper calls do (the profile starts the helper's
# set-uid ps out of the sandbox, and nothing else: Isolate::helper_in_sandbox), its TMPDIR in the
# case folder; under bwrap it runs outside it (the pid namespace would hide the pids the helper
# reads), once every link in the case folder resolves inside the work folder and the staged
# plugin is as it was staged. On a host with none (Windows) the text rule is the only layer, and
# the driver says so on stderr.
# HOME-GUARD (0.1.2; the guard is tests/helper/homeguard.pm, shared with the core case runner):
# the driver itself runs in a fresh environment (none of the caller's Claude Code, XDG, helper or
# git variables) with a temp HOME, each case with its own $HOME (a `cli` step's env may set a
# CLAUDE_CONFIG_DIR or state folder of its own under a temp folder). The driver runs
# homeguard::check on the environment before a `cli` step's child, a T::_git child, a
# `cmd:<name>` need's probe child (tool_why, which passes Isolate::guard too), each in-process step and each `expect` sub; an
# environment whose HOME, CLAUDE_CONFIG_DIR, state folders (PATH_VARS), XDG defaults under HOME
# or any link under those folders leads to a real home, into a real config or state folder or
# outside the temp folders (the full list is homeguard::check's) dies with a `HOME-GUARD:` line
# and nothing starts
# (AT-RN-07-watch-home-guard). A TMPDIR that is relative, has a `..` part, lies in a real config
# or state folder or at or above a real home ends the driver at start, exit 2, before it writes
# anything. Code run when
# case.pl loads gets the driver's own temp HOME. A child that step or expect code starts itself
# (backticks, system) inherits the environment checked before that step or sub; code that changes
# %ENV or makes a link under HOME before it starts one checks again (homeguard::check(\%ENV, ...),
# as AT-WB-02-canary-install does).
#
# This driver exists because the core case runner (tests/helper/run.*), the
# core `hook` dispatcher and the shared watcher fixtures are other work
# packages; at integration these cases also run through `hook <Event>`.
use strict;
use warnings;
no warnings q(once);
use Cwd ();
use File::Basename ();
use File::Temp ();
use POSIX ();

my $HERE;
BEGIN { $HERE = File::Basename::dirname(Cwd::abs_path(__FILE__)) }
my $REPO = Cwd::abs_path("$HERE/../../../../..");
use lib "$HERE";
use lib "$HERE/../../..";
# first, before anything changes %ENV: it reads the real homes and Claude Code binaries as it loads
use Isolate ();
BEGIN { unshift @INC, File::Basename::dirname(Cwd::abs_path(__FILE__)) . '/../../../../../plugin/helper/lib' }
use T;
# core's util and sha, loaded as the helper (main.pl) always loads them: without Digest::SHA
# (Fedora's perl-interpreter) the watcher's sha256 falls back to sha::hex256
BEGIN { require "util.pm"; require "sha.pm" }
# the helper libraries run in this process (no staged root): the driver stands in for the test-stage marker
# (lib/testgate.pm); its `cli` steps run a staged copy that holds the marker
BEGIN { no warnings "once"; $testgate::IN_PROCESS = 1 }
use watch;
use watch::json;
use watch::io;
use watch::alerts;

# HOME-GUARD: the real HOME, config folder and state folders are read once, here, before
# anything is localised; from here on the driver runs in a fresh environment, as the core
# runner's helper calls do (child_env): homeguard::fresh_env keeps PATH, TMPDIR, the locale, the
# account names, the shell, the terminal and the perl library path, with HOME a temp folder of the
# driver's own. No CLAUDE_CONFIG_DIR, CLAUDE_PLUGIN_DATA, CLAUDE_PLUGIN_OPTION_*, CLAUDE_CODE_*,
# XDG_*, STORE_* or GIT_* of the caller's reaches the in-process steps or any child: a driver
# started in a Claude Code session or a plugin hook (XDG_STATE_HOME, CLAUDE_PLUGIN_DATA set) wrote
# the cases' watch logs into the owner's state folders.
require "$REPO/tests/helper/homeguard.pm";
# a TMPDIR that is relative, has a `..` part, lies at or under a real config or state folder or
# at or above a real home ends the run here, exit 2, before the driver makes its temp folders in it
eval { homeguard::init(); 1 } or do { print STDERR $@; exit 2 };
# WATCH_CASE_DUMP: a debug switch the driver reads itself, kept for the driver only
my $DUMP = $ENV{WATCH_CASE_DUMP};
my $DRIVER_HOME = File::Temp::tempdir('watchdriver-XXXXXX', TMPDIR => 1, CLEANUP => 1) . '/home';
watch::io::mkdir_p($DRIVER_HOME);
%ENV = %{ homeguard::fresh_env($DRIVER_HOME) };

$ENV{TZ} = 'Etc/GMT-3';
POSIX::tzset();

# the driver's work folder: its own temp home, the stub claude, the staged plugin and each case's
# temp folder (the Isolation note)
my $WORK = Cwd::abs_path(File::Temp::tempdir('watchrun-XXXXXX', TMPDIR => 1, CLEANUP => 1));
# pinned (Isolate::pin_root): a check of a path in it refuses once it is no longer this folder
Isolate::pin_root($WORK);
our $SANDBOX = Isolate::sandbox_kind() // do {
    print STDERR "run-watch.pl: no OS write sandbox on this host ($^O): the text rule (tests/helper/Isolate.pm) is the only isolation layer\n";
    'none';
};
# no_xdg, as run.pl's isolate_runner: homeguard::fresh_env above passes no XDG_* name on, and
# AT-RN-07 refuses a caller's XDG_CONFIG_HOME; the temp home's .config is still the one a child
# reads (by HOME)
my $ISO = Isolate::isolate_env($WORK, own_tmp => 1, no_xdg => 1);
Isolate::guard(\%ENV, 'run-watch.pl itself', [$WORK]);
# the run's sandbox mark (Isolate::sandbox_mark, in the stub folder no sandboxed step may write):
# after each sandboxed step every process whose sandbox has it is killed, one that left the
# step's session too (setsid, a posix_spawn with a new session or group)
our $MARK = $SANDBOX eq 'sandbox-exec' ? Isolate::sandbox_mark("$WORK/stub-bin") : undef;

my $brand_json = watch::io::read_json_file("$REPO/brand.json") || {};
$T::BRAND = $brand_json->{name} || 'plugin';
$T::REPO = $REPO;

# --assume-missing tokens (see the usage above); the probes' answers, made once per run; the
# owner-write-bit mode compares made (Checker mode_is under noacl_modes), for the summary line
my (%ASSUME_MISSING, $SYMLINKS, $NOACL, %TOOL);
my $NOACL_CHECKS = 0;
my @args;
while (@ARGV) {
    my $arg = shift @ARGV;
    if ($arg eq q(--assume-missing)) { $ASSUME_MISSING{$_} = 1 for grep { length } split /,/, (shift @ARGV // ''); next }
    push @args, $arg;
}
my @dirs = @args ? @args : map { "$HERE/../$_" } grep { -f "$HERE/../$_/case.pl" } sort(watch::io::list_dir("$HERE/.."));
my ($pass, $fail, $skipped) = (0, 0, 0);
our ($SKIP, $NOTRUN, @STEP_NOT_RUN);
my ($notrun, $steps_not_run) = (0, 0);
my @failed;

for my $dir (@dirs) {
    my $id = File::Basename::basename(Cwd::abs_path($dir));
    local ($SKIP, $NOTRUN, @STEP_NOT_RUN);
    my @errs = eval { run_case(Cwd::abs_path($dir)) };
    push @errs, "died: $@" if $@;
    if (!@errs && defined $NOTRUN) { $notrun++; print "not ok - $id # TODO not run: $NOTRUN\n"; next }
    if (!@errs && defined $SKIP) { $skipped++; print "ok - $id # SKIP $SKIP\n"; next }
    $steps_not_run += @STEP_NOT_RUN;
    if (@errs) {
        $fail++;
        push @failed, $id;
        print "not ok - $id\n";
        print "#   $_\n" for @errs;
    } else {
        $pass++;
        print "ok - $id\n";
    }
    print "#   not run here: $_\n" for @STEP_NOT_RUN;
}
print "# steps not run here (their needs): $steps_not_run\n" if $steps_not_run;
print "# modes compared by the owner write bit only (chmod does not set modes here): $NOACL_CHECKS checks\n" if $NOACL_CHECKS;
print "# watch cases: $pass passed, $fail failed" . ($skipped ? ", $skipped skipped" : '') . ($notrun ? ", $notrun not run" : '') . "\n";
exit($fail ? 1 : 0);

sub windows_perl { return $^O =~ /\A(?:msys|cygwin|MSWin32)\z/ ? 1 : 0 }

# missing_needs([needs]) -> the skip needs (a case's or a step's) this machine does not meet, in
# order, as the core runner's missing_needs reads them; "cmd:<name>" is not a skip need (tool_why).
# Unknown tokens count as met; any token given to --assume-missing counts as missing.
sub missing_needs {
    my ($needs) = @_;
    return grep { !/\Acmd:/ && ($ASSUME_MISSING{$_} || ($_ eq 'symlinks' && !symlinks_ok()) || ($_ eq 'exact-modes' && noacl_modes())
                                || ($_ eq 'nonroot' && $> == 0) || (/\A(?:unix-os|posix-names|posix-paths)\z/ && windows_perl())
                                || ($_ eq 'os-sandbox' && $SANDBOX eq 'none' && ($Isolate::WINDOWS || $^O eq 'linux'))) }
                @{ ref $needs eq 'ARRAY' ? $needs : [] };
}

# need_met(token...) -> 1 when this machine meets every one of the skip needs: what a case whose
# expectations rest on a step with those needs asks (also as $E->met in its expect sub)
sub need_met { return missing_needs([@_]) ? 0 : 1 }

# need_why(token) -> why a skip need is missing here, for the SKIP and `not run here` lines
sub need_why {
    my ($t) = @_;
    return 'assumed missing' if $ASSUME_MISSING{$t};
    return {
        symlinks => 'symlink() makes no real link here',
        'exact-modes' => 'chmod does not set the mode stat reads back here',
        nonroot => 'running as root',
        'unix-os' => 'a Windows Perl: restart on update runs on macOS and Linux only',
        'posix-names' => 'a Windows Perl: NTFS and Git for Windows refuse such file names',
        'posix-paths' => 'a Windows Perl: a drive-letter name is an absolute path here',
        'os-sandbox' => 'no OS write sandbox here: no step is held to its case folder, nothing it leaves running is reaped',
    }->{$t} // 'missing here';
}

# tool_why(name) -> undef when <name> is on PATH and runs, else why not: not on PATH; a Microsoft
# Store alias (a WindowsApps folder: Windows' python3 stand-in, which a bare -x passes, prints
# "Python was not found ..." and exits 9009, 49 as MSYS reads it); or the probe (`-c 0` for python3
# and python, `--version` for any other tool) exits nonzero or does not start.
sub tool_why {
    my ($c) = @_;
    return $TOOL{$c} if exists $TOOL{$c};
    my ($p) = grep { -x $_ && !-d _ } map { "$_/$c" } grep { length } split /:/, $ENV{PATH} // '';
    return $TOOL{$c} = 'not on PATH' unless defined $p;
    return $TOOL{$c} = "a Microsoft Store alias in WindowsApps, not the tool" if $p =~ m{/WindowsApps/}i;
    my @probe = $c =~ /\Apython[0-9.]*\z/ ? ('-c', '0') : ('--version');
    homeguard::check(\%ENV, "probe $c");
    # and the isolation rule a step start passes (the Isolation note): the env and argv in the work folder
    Isolate::guard(\%ENV, "the probe of $c", [$WORK], [$p, @probe]);
    my $of = File::Temp->new;
    system(join(' ', map { "'" . s/'/'\\''/gr . "'" } $p, @probe) . " < /dev/null > '" . $of->filename . "' 2>&1");
    my $code = $? == -1 ? 'does not start' : $? & 127 ? 'dies with signal ' . ($? & 127) : $? >> 8 ? 'exits ' . ($? >> 8) : undef;
    return $TOOL{$c} = undef unless defined $code;
    my ($first) = split /\r?\n/, watch::io::slurp($of->filename) // '';
    return $TOOL{$c} = "$c @probe $code" . (defined $first && length $first ? ": $first" : '');
}

# noacl_modes() -> 1 under a Windows Perl when chmod does not set the mode stat reads back (a file
# chmodded 0600 reads another mode): Git for Windows' noacl mounts, where a file mode is 0444 or
# 0644 plus x from its name or first bytes, and a mode 0 file stays readable (the core runner's
# noacl_modes; "needs": ["exact-modes"]). --assume-missing exact-modes turns it on anywhere. On a
# Unix host a TMPDIR that ignores chmod fails the mode checks instead.
sub noacl_modes {
    return $NOACL if defined $NOACL;
    return $NOACL = 1 if $ASSUME_MISSING{'exact-modes'};
    return $NOACL = 0 unless windows_perl();
    # in the run's work dir: write_file passes Isolate::path_guard
    my $d = File::Temp::tempdir('mode-probe-XXXXXX', DIR => $WORK, CLEANUP => 1);
    write_file("$d/probe", "x\n", 0600);
    my $m = (stat "$d/probe")[2];
    return $NOACL = (defined $m && ($m & 07777) != 0600) ? 1 : 0;
}

# symlinks_ok() -> 1 when symlink() makes real links (a case's `needs => ["symlinks"]`):
# the case runner's probe, Isolate::symlinks_probe (to an existing file, to a missing one and to
# a folder that reads through), so the two drivers agree on a host. Probed under a Windows Perl
# only, as the core runner does; elsewhere met. --assume-missing symlinks makes it 0 anywhere.
sub symlinks_ok {
    return $SYMLINKS if defined $SYMLINKS;
    return $SYMLINKS = 0 if $ASSUME_MISSING{symlinks};
    return $SYMLINKS = 1 unless windows_perl();
    # in the run's work dir, as every write of this driver (Isolate::pin_root)
    my $d = File::Temp::tempdir('symlink-probe-XXXXXX', DIR => $WORK, CLEANUP => 1);
    return $SYMLINKS = Isolate::symlinks_probe($d);
}

sub spec_for_tests {
    my $o = "\xe2\x9f\xaa";
    my $c = "\xe2\x9f\xab";
    my $b = quotemeta $T::BRAND;
    return {
        # `## Approvals` since scoped approvals (AP-3).
        sections_main => ['## Resume here', '## User constraints', '## Approvals', '## Decisions and do-not-re-raise', '## In flight',
                          '## Live state', '## Open questions', '## Location', '## Work done and findings',
                          '## Evidence', '## Next steps'],
        sections_subagent => ['## Task as assigned', '## Constraints from the parent', '## Report', '## Done',
                              '## Findings', '## Produced but not yet delivered', '## Own background tasks',
                              '## Next action'],
        # stable section ids: spec_version 2 and the fixed section ids, as shipped
        spec_version => 2,
        section_ids => { '## Resume here' => 'main:resume-here', '## User constraints' => 'main:user-constraints',
                         '## Approvals' => 'main:approvals', '## Decisions and do-not-re-raise' => 'main:decisions',
                         '## In flight' => 'main:in-flight', '## Live state' => 'main:live-state',
                         '## Open questions' => 'main:open-questions', '## Location' => 'main:location',
                         '## Work done and findings' => 'main:work-done', '## Evidence' => 'main:evidence',
                         '## Next steps' => 'main:next-steps', '## Task as assigned' => 'sub:task',
                         '## Constraints from the parent' => 'sub:parent-constraints', '## Report' => 'sub:report',
                         '## Done' => 'sub:done', '## Findings' => 'sub:findings',
                         '## Produced but not yet delivered' => 'sub:undelivered',
                         '## Own background tasks' => 'sub:background-tasks', '## Next action' => 'sub:next-action' },
        time_re => "[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}",
        time_legacy_re => "([0-9]{2}-[0-9]{2} )?[0-9]{2}:[0-9]{2}",
        marker_re => "^$o$b v1 n=([0-9a-f]{8}) s=(main|sub|manual)$c\$",
        # MK-01: a summary marker whose s= field is missing or no scope, as shipped
        marker_scopeless_re => "^$o$b v1 n=([0-9a-f]{8})(?: s=[^\\x00-\\x20\\x7f]*)?$c\$",
        sentinel_re => "^$o/$b n=([0-9a-f]{8})$c\$",
        instr_marker_re => "$o$b v1 n=([0-9a-f]{8}) s=(main|sub)$c",
        status_words => [qw(proposed queued implemented tested committed pushed merged deployed published installed blocked)],
        none_forms_compaction => ['none stated', 'Nothing in flight as of the last message (not checked)',
                                  'none beyond git (not checked)', 'none'],
        fold_line_re => '(?:[UDX]-[0-9]+, )*[UDX]-[0-9]+ settled; full text in \S+',
        clutter_classes => { abs_path_line => '^\s*/\S+\s*$', tmp_path => '(?:/private)?/tmp/\S+', log_line => '^.*\b(?:WARN|ERROR)\b.*$' },
        outward_classes => { push => '\bgit\s+push\b(?!.*--force)', 'force-push' => '\bgit\s+push\b.*--force',
                             'mcp-write' => '\Amcp__[A-Za-z0-9_-]+__(?:create|update|delete|send)' },
        secret_rules => [ { id => 'jwt', class => 'HARD', re => 'eyJ[A-Za-z0-9_-]{8,}' },
                          { id => 'kv', class => 'WARN', re => '(?:pass|secret|token|key)\s*[=:]\s*\S{6,}' } ],
        alert_texts => { map { sprintf('A-%02d', $_) => sprintf('test text %02d', $_) } 1 .. 29 },
    };
}

sub sub_vars {
    my ($s, $v) = @_;
    $s =~ s/\$(WATCH|SID|PROJ|HOME|ROOT|TMP|BRAND|PLUGIN)\b/$v->{$1}/g;
    return $s;
}

sub write_file {
    my ($path, $content, $mode) = @_;
    Isolate::path_guard($path, 'a write to', [$WORK]);
    watch::io::mkdir_p(watch::io::dirname_of($path));
    open(my $fh, '>:raw', $path) or die "write $path: $!";
    print $fh $content;
    close $fh;
    chmod($mode // 0600, $path);
}

sub jsonl { return join('', map { watch::json::encode($_) . "\n" } @{ $_[0] }) }

# `cli` steps run a staged copy of plugin/, made once per driver run, as the core case
# runner (tests/helper/run.pl stage_plugin) does: the copy holds core's CR-F34 test seam
# mark (settings::$TEST_CONSENT_MARK), so with STORE_TEST_MODE=1 the consent folder is
# the case's $HOME/.claude. The repo's plugin/ never gets the mark.
my $CLI_STAGE;
# the staged copy's folder and its state when staged (stage_state)
our ($CLI_BASE, $CLI_STATE);
sub copy_tree {
    my ($src, $dst) = @_;
    watch::io::mkdir_p($dst);
    for my $e (watch::io::list_dir($src)) {
        next if $e eq 'node_modules';
        my ($s, $d) = ("$src/$e", "$dst/$e");
        if (-l $s) { symlink(readlink($s), $d) or die "symlink $d: $!"; next }
        if (-d $s) { copy_tree($s, $d); next }
        write_file($d, watch::io::slurp($s), (stat $s)[2] & 07777);
    }
    chmod((stat $src)[2] & 07777, $dst);
}
sub cli_launcher {
    if (!defined $CLI_STAGE) {
        my $base = File::Temp::tempdir('watchstage-XXXXXX', DIR => $WORK, CLEANUP => 1);
        copy_tree("$REPO/plugin", "$base/plugin");
        require settings;
        write_file("$base/plugin/$settings::TEST_CONSENT_MARK", "watch driver test stage\n", 0644);
        write_file("$base/plugin/.store-test-stage", "watch driver test stage\n", 0644);
        # the watcher's `report` command until core lists it in main.pl's %KNOWN
        # writes the staged copy only, never the repo's main.pl.
        my $mp = "$base/plugin/helper/main.pl";
        my $m = watch::io::slurp($mp);
        if (defined $m && $m !~ /^\s+watch report\b/m && $m =~ s/^(\s+)watch\n\);/$1watch report\n);/m) {
            write_file($mp, $m, (stat $mp)[2] & 07777);
        }
        $CLI_STAGE = "$base/plugin";
        $CLI_BASE = $base;
        $CLI_STATE = stage_state();
    }
    my $l = "$CLI_STAGE/scripts/$T::BRAND-store";
    die "run-watch.pl: no launcher at plugin/scripts/$T::BRAND-store (run tools/build)\n" unless -x $l;
    return $l;
}

# is_staged_launcher(path) -> 1 when path is this driver's staged launcher (by identity: stat)
sub is_staged_launcher {
    my ($p) = @_;
    return 0 unless defined $CLI_STAGE && defined $p && $p =~ m{/};
    my @a = stat $p;
    my @b = stat "$CLI_STAGE/scripts/$T::BRAND-store";
    return @a && @b && $a[0] == $b[0] && $a[1] == $b[1] ? 1 : 0;
}

# stage_state() -> a text that changes when a file of the staged plugin changes (path, inode,
# size, mode, mtime); stage_guard() dies before a start outside the sandbox when it did
sub stage_state {
    my @out;
    my @todo = grep { defined && -d } $CLI_BASE;
    while (defined(my $d = shift @todo)) {
        opendir(my $dh, $d) or next;
        for my $e (sort grep { $_ ne '.' && $_ ne '..' } readdir $dh) {
            my @s = lstat "$d/$e" or next;
            push @out, join(' ', "$d/$e", @s[1, 2, 7, 9]);
            push @todo, "$d/$e" if -d _;
        }
        closedir $dh;
    }
    return join("\n", @out);
}
sub stage_guard {
    die "refused to start: a file of the staged plugin changed since it was staged\n" if defined $CLI_STATE && stage_state() ne $CLI_STATE;
}

# run_shell(cmd, session) -> the exit code of /bin/sh -c cmd; with session the shell starts in
# its own session, and every process it leaves there is killed when it ends, and so is every
# process of the run's sandbox (Isolate::reap_marked: one that left the session itself too), so
# no sandboxed process outlives its step to race a later check or write
sub run_shell {
    my ($cmd, $session) = @_;
    my $pid = fork();
    die "fork: $!\n" unless defined $pid;
    if ($pid == 0) {
        POSIX::setsid() if $session;
        { no warnings 'exec'; exec '/bin/sh', '-c', $cmd; }
        POSIX::_exit(127);
    }
    waitpid($pid, 0);
    my $st = $?;
    if ($session) {
        for (1 .. 50) { last unless kill 0, -$pid; kill 'KILL', -$pid; select(undef, undef, undef, 0.01) }
        die "run-watch.pl: a process the sandboxed step left running does not stop\n" if kill 0, -$pid;
        my $n = eval { Isolate::reap_marked($MARK) };
        die "run-watch.pl: $@" unless defined $n;
    }
    return ($st & 127) ? 128 + ($st & 127) : ($st >> 8);
}

# run_child(argv, stdin text, what) -> {exit, stdout, stderr}: argv, each word quoted, run through
# the shell with this process's environment (a `cli` step's env is laid over %ENV by the caller),
# stdin from a file, stdout and stderr captured. HOME-GUARD: homeguard::check(\%ENV, what) runs
# first and dies, before the shell starts, when that environment leads into the real home, config
# folder or state folders (see homeguard::check: HOME, CLAUDE_CONFIG_DIR, the state folders and
# the links under them; argv itself is not read).
sub run_child {
    my ($argv, $stdin, $what) = @_;
    homeguard::check(\%ENV, $what);
    my $inf = File::Temp->new;
    print $inf $stdin;
    close $inf;
    my $of = File::Temp->new;
    my $ef = File::Temp->new;
    my $cmd = join(' ', map { "'" . s/'/'\\''/gr . "'" } @$argv);
    system("$cmd < '" . $inf->filename . "' > '" . $of->filename . "' 2> '" . $ef->filename . "'");
    return { exit => $? >> 8, stdout => watch::io::slurp($of->filename), stderr => watch::io::slurp($ef->filename) };
}

sub capture {
    my ($code) = @_;
    my $tmp = File::Temp->new;
    my $tmpe = File::Temp->new;
    open(my $so, '>&', \*STDOUT) or die;
    open(my $se, '>&', \*STDERR) or die;
    open(STDOUT, '>', $tmp->filename) or die;
    open(STDERR, '>', $tmpe->filename) or die;
    my @r = eval { $code->() };
    my $err = $@;
    close STDOUT; close STDERR;
    open(STDOUT, '>&', $so) or die;
    open(STDERR, '>&', $se) or die;
    die $err if $err;
    return (watch::io::slurp($tmp->filename), watch::io::slurp($tmpe->filename), @r);
}

sub run_case {
    my ($dir) = @_;
    # a case may set the root-check deadline; it ends with the case, also when a step dies
    local $roots::DEADLINE;
    T::reset_ids();
    require watch::sweep;
    $watch::alerts::DELIVERY = q(status-only);
    $watch::sweep::RUN_BYTES = 5 << 20;
    my $case = do "$dir/case.pl";
    die "case.pl: $@" if $@;
    die "case.pl did not return a hash" unless ref $case eq 'HASH';
    # `skip => reason`: a case whose input is not on this branch yet (a fixture)
    if (defined $case->{skip}) { $SKIP = $case->{skip}; return () }
    # `needs => [...]`, as in the core runner: "cmd:<name>" is not run while <name> is not on PATH
    # or does not run there (tool_why: a missing tool, neither a pass nor a skip); a skip need
    # this machine lacks (missing_needs: "nonroot" as root, whose user name is a word every
    # bundle holds; "symlinks"; "exact-modes"; ...) skips. `needs_note` says what the case loses then.
    my @cmd = map { my $w = tool_why($_); defined $w ? "needs $_ ($w)" : () } map { /\Acmd:(.+)\z/ ? $1 : () } @{ $case->{needs} || [] };
    my $note = defined $case->{needs_note} ? ": $case->{needs_note}" : '';
    if (@cmd) { $NOTRUN = join(', ', @cmd) . $note; return () }
    if (my @m = missing_needs($case->{needs})) { $SKIP = join(', ', map { "needs $_ (" . need_why($_) . ")" } @m) . $note; return () }
    my $tmp = File::Temp::tempdir('watchcase-XXXXXX', DIR => $WORK, CLEANUP => 1);
    # the case folder, writable by its sandboxed steps: pinned while the case runs, so a step that
    # swapped it for a link fails every later check of a path in it (Isolate::pin_scope)
    my $case_pin = Isolate::pin_scope($tmp);
    my %v = (TMP => $tmp, HOME => "$tmp/home", SID => $T::SID, BRAND => $T::BRAND, PLUGIN => "$tmp/plugin");
    # State root (0.1.2): the default handoff root is the manifest's (~/.local/state/<name>/handoffs)
    my $droot = do { my $m = watch::io::read_json_file("$REPO/plugin/.claude-plugin/plugin.json") || {};
                     ref $m->{userConfig} eq 'HASH' && ref $m->{userConfig}{handoff_root} eq 'HASH' ? $m->{userConfig}{handoff_root}{default} : undef };
    $droot = '~/.local/state/' . $T::BRAND . '/handoffs' unless defined $droot && !ref $droot && $droot ne '';
    $droot =~ s{\A~/}{$v{HOME}/};
    $v{ROOT} = $droot;
    $v{WATCH} = "$v{ROOT}/.watch";
    $v{PROJ} = "$v{HOME}/.claude/projects/-synthetic-proj";
    watch::io::mkdir_p($v{HOME});
    # the driver's own HOME, outside the case (AT-RN-07 reads it: a temp folder)
    $v{DRIVER_HOME} = $ENV{HOME} // '';
    local $ENV{HOME} = $v{HOME};
    # HOME-GUARD: no CLAUDE_CONFIG_DIR a step set leaks into the next case
    delete local $ENV{CLAUDE_CONFIG_DIR};
    local $ENV{STORE_TEST_MODE} = '1';
    # A plugin root of our own: manifest + spec-literals for the test (the
    # real assets are generated from src/assets/handoff-spec.md).
    write_file("$v{PLUGIN}/.claude-plugin/plugin.json", watch::json::encode({ name => $T::BRAND, version => '0.1.0' }));
    my $spec = $case->{spec} || spec_for_tests();
    write_file("$v{PLUGIN}/assets/handoff-spec.json", watch::json::encode($spec)) unless $case->{no_spec};
    my $tpath = "$v{PROJ}/$T::SID.jsonl";
    $v{TRANSCRIPT} = $tpath;
    write_file($tpath, jsonl($case->{transcript} || [])) if $case->{transcript};
    for my $agent (sort keys %{ $case->{subagents} || {} }) {
        write_file("$v{PROJ}/$T::SID/subagents/agent-$agent.jsonl", jsonl($case->{subagents}{$agent}));
    }
    for my $f (@{ $case->{files} || [] }) {
        my $p = sub_vars($f->{path}, \%v);
        my $content = exists $f->{json} ? watch::json::encode($f->{json}) . "\n"
                    : exists $f->{jsonl} ? jsonl($f->{jsonl}) : ($f->{text} // '');
        write_file($p, $content, $f->{mode});
        utime($f->{mtime}, $f->{mtime}, $p) if defined $f->{mtime};
    }
    my @errs;
    my @outputs;
    my $n = 0;
    for my $s (@{ $case->{steps} || [] }) {
        $n++;
        # `unless => sub { my ($v) = @_; ... }`: the step is left out when this is true (a repeat of
        # a call that has a real-clock budget, for a host so busy that the call before it ran out)
        next if $s->{unless} && $s->{unless}->(\%v);
        # a step whose skip needs this machine lacks is not run; the steps after it run as they are
        if (my @m = missing_needs($s->{needs})) {
            my $what = defined $s->{what} ? ": $s->{what}" : $s->{event} ? " $s->{event}" : $s->{call} eq 'cli' ? " $s->{argv}[0]" : '';
            push @STEP_NOT_RUN, "step $n $s->{call}$what (" . join(', ', map { "needs $_: " . need_why($_) } @m) . ")";
            next;
        }
        my $now = defined $s->{at} ? $T::BASE + $s->{at} : $T::BASE + 3600;
        local $ENV{STORE_TEST_NOW} = watch::io::iso($now);
        my %ctxbase = (sid => $T::SID, watch => $v{WATCH}, root => $v{ROOT}, plugin_root => $v{PLUGIN},
                       settings => { %{ $case->{settings} || {} } }, now => $now, pid => 4242,
                       pid_lstart => 'Tue Oct 21 13:00:00 2026', cc_version => '2.1.306',
                       # 0.1.3: Claude Code's temp root for task output files (rules.pm task_dirs), never /tmp
                       cc_tmpdir => "$tmp/cctmp");
        my $payload_tp = $s->{transcript} ? sub_vars($s->{transcript}, \%v) : $tpath;
        # HOME-GUARD: an in-process step runs the watcher's code here, which may start children of
        # its own (git), and a `code` step may start one itself; a `cli` step is checked again
        # with its env (run_child)
        homeguard::check(\%ENV, "step $s->{call}");
        my ($out, $err, $ret);
        # the places an in-process call writes in or reads from: in the work folder (the Isolation note)
        if ($s->{call} =~ /\A(?:hook|stop|status)\z/) {
            my %c = (%ctxbase, %{ $s->{ctx} || {} });
            for my $k (qw(watch root plugin_root)) { Isolate::path_guard($c{$k}, "the $s->{call} step's ctx $k", [$WORK]) if defined $c{$k} && !ref $c{$k} }
            Isolate::path_guard($payload_tp, "the $s->{call} step's transcript", [$WORK]) if $s->{call} ne 'status';
            # the call runs the watch code in this process, outside the OS sandbox, after exec
            # steps that ran in it and could leave a link in the case folder for its row appends
            # (watch::io::append_row follows one): what a start outside the sandbox gets. Every
            # link in the case folder resolves inside the work folder, no file there has a name
            # outside it, a folder there that cannot be listed is refused (Isolate::tree_problems
            # fails closed), and the staged plugin is as it was staged. `refused => qr/why/`:
            # this check must refuse the step, for that reason (ISO-01), and the call does not run.
            my $ok = eval {
                my $tw = Isolate::tree_problems($tmp, [$WORK], 200000);
                die "refused to run the in-process $s->{call} step: " . join('; ', map { "in the case folder: $_" } @$tw) . "\n" if @$tw;
                stage_guard();
                1;
            };
            if (!$ok) {
                my $why = $@;
                die $why unless $s->{refused};
                push @errs, "step $s->{call}: refused, but not for $s->{refused}: $why" unless $why =~ $s->{refused};
                next;
            }
            if ($s->{refused}) { push @errs, "step $s->{call}: the check let it run, want it refused"; next }
        }
        if ($s->{call} eq 'hook') {
            my $payload = { session_id => $T::SID, transcript_path => $payload_tp, cwd => "$v{HOME}/work",
                            hook_event_name => $s->{event}, %{ $s->{payload} || {} } };
            my %ctx = (%ctxbase, %{ $s->{ctx} || {} });
            ($out, $err) = capture(sub { watch::on_hook($s->{event}, $payload, \%ctx) });
        } elsif ($s->{call} eq 'stop') {
            my $payload = { session_id => $T::SID, transcript_path => $payload_tp, cwd => "$v{HOME}/work",
                            hook_event_name => 'Stop', stop_hook_active => \0, %{ $s->{payload} || {} } };
            my %ctx = (%ctxbase, payload => $payload, %{ $s->{ctx} || {} });
            ($out, $err, $ret) = capture(sub { watch::on_stop(\%ctx, $s->{deadline}) });
            push @outputs, $ret if $s->{expect_output};
            push @errs, "step stop: returned output in status-only mode" if defined $ret && !$s->{expect_output};
        } elsif ($s->{call} eq 'status') {
            my %ctx = (%ctxbase, %{ $s->{ctx} || {} });
            ($out, $err, $ret) = capture(sub { watch::status_lines($T::SID, \%ctx) });
            push @outputs, $ret;
        } elsif ($s->{call} eq 'append') {
            my $p = $s->{path} ? sub_vars($s->{path}, \%v) : $tpath;
            Isolate::path_guard($p, 'an append to', [$WORK]);
            watch::io::mkdir_p(watch::io::dirname_of($p));
            open(my $fh, '>>:raw', $p) or die;
            print $fh jsonl($s->{rows} || []);
            print $fh $s->{raw} if defined $s->{raw};
            close $fh;
            next;
        } elsif ($s->{call} eq 'write') {
            my $p = sub_vars($s->{path}, \%v);
            write_file($p, exists $s->{json} ? watch::json::encode($s->{json}) . "\n" : jsonl($s->{jsonl} || []), $s->{mode});
            next;
        } elsif ($s->{call} eq q(code)) {
            $s->{code}->(\%v);
            next;
        } elsif ($s->{call} eq 'chmod') {
            my $cp = sub_vars($s->{path}, \%v);
            Isolate::path_guard($cp, 'a chmod of', [$WORK]);
            chmod($s->{mode}, $cp);
            next;
        } elsif ($s->{call} eq 'cli' || $s->{call} eq 'exec') {
            # cli: the staged launcher with argv; exec: argv as given
            my @argv = map { sub_vars($_, \%v) } @{ $s->{argv} };
            # Perl for every cli step, whatever the launcher's routing table says: the staged copy holds no
            # native build, and the fallback writes a row of its own (a step's env may name another)
            my %env = (($s->{call} eq 'cli' ? (STORE_HELPER => 'perl') : ()), %{ $s->{env} || {} });
            local @ENV{ keys %env } = map { sub_vars($_, \%v) } values %env;
            my $stdin = defined $s->{stdin} ? $s->{stdin} : '';
            $stdin = sub_vars($stdin, \%v) if $s->{stdin_vars};
            my $inf = File::Temp->new(DIR => $WORK);
            print $inf $stdin;
            close $inf;
            my $of = File::Temp->new(DIR => $WORK);
            my $ef = File::Temp->new(DIR => $WORK);
            my @run = $s->{call} eq 'cli' ? (cli_launcher(), @argv) : @argv;
            # every start runs in the OS sandbox, writable in the case folder alone, the staged
            # plugin and the stub folder read-only; on macOS the launcher this driver staged too
            # (its profile starts the helper's set-uid ps out of the sandbox and nothing else:
            # Isolate::helper_in_sandbox), with its temp folder in the case folder. Under bwrap
            # that launcher (by identity of argv[0], never by a name or a word) runs outside it.
            my $cli = is_staged_launcher($run[0]);
            my $outside = $SANDBOX eq 'none' || ($cli && !Isolate::helper_in_sandbox());
            my $own_tmp = $cli && !$outside && !exists $env{TMPDIR};
            watch::io::mkdir_p("$tmp/tmpdir") if $own_tmp;
            local $ENV{TMPDIR} = $own_tmp ? "$tmp/tmpdir" : $ENV{TMPDIR};
            # `refused => qr/why/`: the guard must refuse this step, for that reason (ISO-01). A
            # start outside the sandbox also has every link in the case folder checked, and the
            # staged plugin must be as it was staged.
            # HOME-GUARD (homeguard::check, as run_child does) after Isolate's guard: both hold every start
            if (!eval { Isolate::guard(\%ENV, "the $s->{call} step @argv", [$WORK], \@run, ($outside ? (trees => [$tmp]) : ()));
                        homeguard::check(\%ENV, "$s->{call} $argv[0]");
                        stage_guard() if $outside; 1 }) {
                my $why = $@;
                die $why unless $s->{refused};
                push @errs, "$s->{call} @argv: refused, but not for $s->{refused}: $why" unless $why =~ $s->{refused};
                next;
            }
            if ($s->{refused}) { push @errs, "$s->{call} @argv: the guard let it start, want it refused"; next }
            my @start = $outside ? @run : @{ Isolate::sandbox_argv(\@run, [$tmp], readonly => [grep { defined } $CLI_BASE, "$WORK/stub-bin", "$WORK/home", "$WORK/tmp"],
                                                                   marks => [$ISO->{mark}], mark => $MARK) };
            my $cmd = join(' ', map { "'" . s/'/'\\''/gr . "'" } @start);
            my $code = run_shell("$cmd < '" . $inf->filename . "' > '" . $of->filename . "' 2> '" . $ef->filename . "'", !$outside);
            $out = watch::io::slurp($of->filename);
            $err = watch::io::slurp($ef->filename);
            push @outputs, { exit => $code, stdout => $out, stderr => $err };
            push @errs, "$s->{call} @argv: exit $code, want " . ($s->{exit} // 0) if $code != ($s->{exit} // 0);
            if (defined $s->{stdout_re}) {
                push @errs, "$s->{call} @argv: stdout '$out' !~ $s->{stdout_re}" unless $out =~ $s->{stdout_re};
            } elsif (!$s->{any_stdout}) {
                push @errs, "$s->{call} @argv: stdout not empty" if length $out;
            }
            next;
        } else {
            die "unknown step $s->{call}";
        }
        my $label = "step $s->{call}" . ($s->{event} ? " $s->{event}" : '');
        push @errs, "$label: stdout not empty (" . length($out) . " bytes)" if length($out // '') && $s->{call} ne 'status';
        push @errs, "$label: stderr not empty: $err" if length($err // '');
    }
    if ($DUMP) {
        for my $f (sort(watch::io::list_dir($v{WATCH}))) {
            next unless $f =~ /\.jsonl\z/;
            print STDERR "== $f\n", watch::io::slurp("$v{WATCH}/$f");
        }
    }
    my $E = Checker->new(\%v, \@outputs);
    # HOME-GUARD: an expect sub may start children of its own (the D-12 cases' git backticks)
    homeguard::check(\%ENV, 'expect') if ref $case->{expect} eq 'CODE';
    $case->{expect}->($E) if ref $case->{expect} eq 'CODE';
    if (!$case->{allow_canary}) {
        my @hits = grep_tree($v{WATCH}, 'CANARY-TEXT');
        push @errs, "canary text in watch files: @hits" if @hits;
    }
    push @errs, @{ $E->{errs} };
    # The rules may read only the row kinds the incremental cache keeps
    # (watch::rules::KINDS); test mode records any other kind asked for.
    if (%watch::rules::MISSED) {
        push @errs, 'rules read kinds the cache does not keep: ' . join(',', sort keys %watch::rules::MISSED);
        %watch::rules::MISSED = ();
    }
    return @errs;
}

sub grep_tree {
    my ($dir, $needle) = @_;
    my @hits;
    my @q = ($dir);
    while (@q) {
        my $d = shift @q;
        opendir(my $dh, $d) or next;
        for my $e (grep { $_ ne '.' && $_ ne '..' } readdir $dh) {
            my $p = "$d/$e";
            if (-d $p) { push @q, $p; next }
            my $c = watch::io::slurp($p) // '';
            push @hits, $p if index($c, $needle) >= 0;
        }
        closedir $dh;
    }
    return @hits;
}

package Checker;

sub new { my ($c, $v, $o) = @_; return bless { v => $v, errs => [], outputs => $o }, $c }
sub var { return $_[0]{v}{ $_[1] } }
sub outputs { return @{ $_[0]{outputs} } }
sub path {
    my ($s, $f) = @_;
    my $v = $s->{v};
    return "$v->{WATCH}/$v->{SID}.classic.jsonl" if $f eq 'classic';
    return "$v->{WATCH}/$v->{SID}.alerts.jsonl" if $f eq 'alerts';
    return main::sub_vars($f, $v);
}
sub rows {
    my ($s, $f, $ev) = @_;
    my $rows = watch::io::read_jsonl($s->path($f));
    return grep { !defined $ev || ($_->{ev} // '') eq $ev } @$rows;
}
sub alerts {
    my ($s, $rule) = @_;
    return grep { !defined $rule || ($_->{rule} // '') eq $rule } $s->rows('alerts', 'alert');
}
sub boundaries {
    my ($s) = @_;
    return map { @{ $_->{boundaries} || [] } } $s->rows('classic', 'sweep');
}
sub ok {
    my ($s, $cond, $msg) = @_;
    push @{ $s->{errs} }, $msg unless $cond;
    return $cond;
}
sub is {
    my ($s, $got, $want, $msg) = @_;
    my $g = defined $got ? (ref $got eq 'SCALAR' ? ($$got ? 'true' : 'false') : "$got") : 'undef';
    my $w = defined $want ? "$want" : 'undef';
    push @{ $s->{errs} }, "$msg: got $g, want $w" unless $g eq $w;
}
sub count { my ($s, $n, $want, $msg) = @_; $s->is(scalar(@$n), $want, $msg) }
# met(token...) -> 1 when this machine meets those skip needs (main::need_met): a case whose
# expectations rest on a step with those needs expects what the machine without that step gives
sub met { my ($s, @t) = @_; return main::need_met(@t) }
# mode_is(mode, want, msg): an expected file mode, compared whole, or, where chmod does not set
# the mode stat reads back (main::noacl_modes: Git for Windows' noacl mounts, where a 0600 file
# reads 0644), by the owner write bit only (counted for the run's summary line)
sub mode_is {
    my ($s, $got, $want, $msg) = @_;
    if (!defined $got) { push @{ $s->{errs} }, "$msg: got undef, want " . sprintf('%o', $want); return }
    my $g = $got & 07777;
    if (main::noacl_modes()) {
        $NOACL_CHECKS++;
        push @{ $s->{errs} }, sprintf('%s: got %o, want %o (owner write bit, noacl)', $msg, $g, $want) if !!($g & 0200) != !!($want & 0200);
        return;
    }
    push @{ $s->{errs} }, sprintf('%s: got %o, want %o', $msg, $g, $want) unless $g == $want;
}
sub truthy { my ($v) = @_; return ref $v eq 'SCALAR' ? $$v : $v }

1;
