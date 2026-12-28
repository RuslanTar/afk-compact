#!/usr/bin/perl
# helper/main.pl: entry of the plugin helper, started by the launcher in scripts/.
# Dispatches `<subcommand>` to cmd/<subcommand>.pl.
#
# The guard below must stay parsable by perl 5.8: it runs before any other
# `use`, so an old perl that reaches this file still takes the fallback. The
# launcher checks no version itself (one perl start per call): a hook runs the
# launcher's fallback (the launcher file again, with --fallback-hook hook
# <Event>), which reads stdin, writes its one content-free row and exits 0;
# stdin is left unread here for it. The launcher's hook wrapper hands over its
# own path in $main::STORE_LAUNCHER. Without a launcher to run, a hook drains
# stdin and exits 0. Anything else refuses, exit 3. Test seam (test mode only, lib/testgate.pm:
# STORE_TEST_MODE=1 on a test stage): STORE_TEST_PERL_V=5.NNN stands in for $] (a perl older than
# this host's). testgate is loaded first, from this file's own folder, and is perl 5.8-safe.
our %ABS_LOADS;
BEGIN {
    require Cwd;
    require File::Basename;
    my %pre = %INC;
    unshift @INC, File::Basename::dirname(Cwd::abs_path(__FILE__)) . '/lib';
    %main::ABS_LOADS = map { ($_ => 1) } grep { !exists $pre{$_} } keys %INC;
    require testgate;
    my $v = $];
    $v = $ENV{STORE_TEST_PERL_V}
        if testgate::on() && ($ENV{STORE_TEST_PERL_V} || '') =~ /\A5\.[0-9]{1,6}\z/;
    if ($v < 5.028) {
        if (@ARGV && $ARGV[0] eq 'hook') {
            my $launcher = defined $main::STORE_LAUNCHER ? $main::STORE_LAUNCHER : '';
            exec('/bin/sh', $launcher, '--fallback-hook', @ARGV) if $launcher =~ m{\A/} && -f $launcher && -r _ && -x '/bin/sh';
            local $/;
            my $drain = <STDIN>;
            exit 0;
        }
        # 0.1.13: the status-line meter (`cache --bar`) prints nothing and exits 0 instead
        exit 0 if @ARGV && $ARGV[0] eq 'cache' && grep { $_ eq '--bar' } @ARGV;
        print "REFUSED: helper-runtime\n";
        exit 3;
    }
}

# The helper's start (util::clock_ms's clock), before its libraries compile: a hook's budget
# that must cover the whole process (Stop's) counts from here.
our $T_START_MS;
BEGIN { $T_START_MS = eval { require Time::HiRes; int(Time::HiRes::time() * 1000) } }

use strict;
use warnings;
use utf8;
use File::Basename ();
use Cwd ();
my $HELPER_DIR;
# %ABS_LOADS: the modules main.pl's two Cwd::abs_path calls (the first BEGIN's and this one) load
# themselves, for STORE_TEST_PERL_INC_OUT's seam (below) only. The first BEGIN's call, which runs
# before testgate is loaded, is where they load under MSYS and Cygwin perl; this one adds them only
# where that one did not.
BEGIN {
    my %pre = %INC;
    $HELPER_DIR = File::Basename::dirname(Cwd::abs_path(__FILE__));
    $ABS_LOADS{$_} = 1 for grep { !exists $pre{$_} } keys %INC;
}
use lib "$HELPER_DIR/lib";

umask 077;
binmode STDOUT;
binmode STDIN;

# Subcommands. Each one lives in cmd/<sub>.pl.
my %KNOWN = map { $_ => 1 } qw(
    hook ident dispatch prev-copy checkpoint save-copy sweep claim auto measure log
    reconcile status smoke handoff-turn handoff-state queue-add
    begin stamp evidence publish locate inventory heal-check verify
    restore-evidence stash lane pin receipt risk wait project
    watch report notice trial-measure trial-save restart settings migrate prune
    queue cache usage ledger rulings handoff
);

my $sub = shift @ARGV;
if (!defined $sub || !$KNOWN{$sub}) {
    print STDERR "usage: <subcommand> [args]\n";
    exit 64;
}

my $IS_HOOK = $sub eq 'hook';
# 0.1.13: the status-line meter shows nothing rather than an error: a helper that cannot load or
# run `cache --bar` exits 0 with nothing on stdout or stderr
my $QUIET = $sub eq 'cache' && grep { $_ eq '--bar' } @ARGV;
if ($IS_HOOK || $QUIET) {
    # Hooks and the meter never write stderr, and nothing but our text reaches stdout. The null
    # device by name, as File::Spec->devnull gives it ('nul' for a native Windows perl, else
    # '/dev/null'), with no module load: this line runs in every hook and meter process.
    open(STDERR, '>', $^O eq 'MSWin32' ? 'nul' : '/dev/null');
    $SIG{__WARN__} = sub { };
    $SIG{PIPE} = 'IGNORE';
}
# STORE_TEST_MODE=1 outside a test stage: every test switch is ignored; say so once (lib/testgate.pm)
testgate::note_ignored($sub) unless $IS_HOOK || $QUIET;

# Core libraries every subcommand may use, in load order.
our @CORE = qw(util jsonc sha ctx spec settings paths roots log rc identity lock nonce
               git gsd queue bucket frontmatter detect assemble secrets evidence
               dispatch transcript scope sessions sidecar idrange ledger copies rulings rulingspages rulingshealth handoffread measure checkpoint
               sweep reconcile orphans keyset resumeblock args rollup postcompact repomode jobrec handoff_turn notice userre
               restart plugver cachestate usagerec autorec);
# 0.1.4: `hook <Event>` loads the base set and its event's table, not all of @CORE
# (compiling every library was the largest part of a hook's start under load). A table holds
# the libraries the event's handler in cmd/hook.pl calls and what they call in turn (a file-level
# reading; reconcile, which the cross-session finish calls only for an ended session, is left out
# where nothing else needs it), every library whose package variables a loaded one reads, and every
# library behind a `defined &pkg::fn` guard a loaded one, or the watcher, holds (detect::summary,
# secrets::scan, identity::claude_pid): such a guard would skip its feature, not fail, if its
# library were left out. A call into a library still left out loads all the rest of @CORE first
# (the AUTOLOAD below), so a call no table foresaw costs the full start, never the feature. Any
# other subcommand, and an unknown event, loads @CORE. Test seams (STORE_TEST_MODE only):
# STORE_TEST_LAZY=full loads @CORE for a hook too; STORE_TEST_INC_OUT=<file> gets one line, the
# helper's own libraries loaded by the end, from helper/lib only (`skills/prune` for one in a
# subfolder; perl's own modules are left out), sorted (HOOK-LAZY-01, CACHE-04);
# STORE_TEST_PERL_INC_OUT=<file> gets one line, the other half: every module loaded by the end
# that is not the helper's own (not from helper/: perl's modules, as %INC names them, such as
# File/Spec.pm), sorted, less those main.pl's two Cwd::abs_path calls loaded themselves (HOOK-LAZY-02).
# Those calls load none where Cwd's abs_path is XS (macOS, Linux); under MSYS and Cygwin perl it is
# the pure-Perl fast_abs_path, which requires File::Spec (and File::Spec::Unix or ::Cygwin,
# constant) in every process, a load no later line of the helper can avoid or add to.
our @HOOK_BASE = qw(util jsonc sha ctx spec settings paths roots log rc identity git detect secrets transcript args repomode userre);
our %HOOK_EVENT = (
    PreCompact       => [qw(lock nonce bucket frontmatter assemble dispatch sessions ledger copies keyset)],
    PostCompact      => [qw(lock nonce queue bucket frontmatter evidence dispatch scope sessions sidecar ledger copies sweep orphans keyset
                            rollup postcompact jobrec restart)],
    SessionStart     => [qw(lock nonce gsd queue assemble evidence dispatch sessions sidecar measure sweep orphans keyset resumeblock
                            rollup jobrec restart plugver cachestate)],
    SessionEnd       => [qw(lock nonce gsd queue bucket frontmatter assemble evidence dispatch scope sessions sidecar ledger copies measure
                            sweep reconcile orphans resumeblock rollup postcompact jobrec restart plugver cachestate)],
    Stop             => [qw(lock nonce gsd queue bucket frontmatter assemble evidence dispatch scope sessions sidecar ledger copies measure
                            sweep reconcile orphans resumeblock rollup postcompact jobrec restart plugver)],
    SubagentStop     => [qw(sessions sidecar jobrec)],
    StopFailure      => [],
    PermissionDenied => [qw(dispatch rollup reconcile ledger copies)],
    # 0.1.20: a rulings page owed to this prompt (cmd/hook.pl prompt_page); the rulings libraries
    # load only when one is (_rulings_libs), as for `hook SessionStart --page N`
    UserPromptSubmit => [],
);
# 0.1.7: `cache` runs from a status line every few seconds and writes nothing (but the
# shared usage record with --note-usage, 0.1.8): it loads only these, not settings, paths, rc or
# identity (whose setup, args::init_sid, writes once-notes and config rows); 0.1.8 `usage`,
# which the mod calls as a usage reading changes, the same. CACHE-04 and USAGE-01 hold the sets
# (STORE_TEST_INC_OUT).
our %SUB_LIBS = (cache => [qw(util jsonc ctx args cachestate usagerec)], usage => [qw(util jsonc ctx args cachestate usagerec)],
                 # the record of a session's automatic work: a person's prompt waits for `auto interrupt`
                 auto => [qw(util jsonc ctx args identity lock autorec)]);
my $TEST = testgate::on();
my %load = map { ($_ => 1) } @CORE;
if ($IS_HOOK && defined $ARGV[0] && $HOOK_EVENT{ $ARGV[0] } && !($TEST && ($ENV{STORE_TEST_LAZY} || '') eq 'full')) {
    %load = map { ($_ => 1) } @HOOK_BASE, @{ $HOOK_EVENT{ $ARGV[0] } };
} elsif ($SUB_LIBS{$sub}) {
    %load = map { ($_ => 1) } @{ $SUB_LIBS{$sub} };
}
for my $lib (grep { $load{$_} } @CORE) {
    my $ok = eval { require "$lib.pm"; 1 };
    if (!$ok) {
        if ($IS_HOOK) { local $/; my $d = <STDIN>; exit 0 }
        exit 0 if $QUIET;
        print STDERR "$sub: cannot load $lib: $@";
        exit 70;
    }
}
my @LATER = grep { !$load{$_} } @CORE;
# (perl sets the $AUTOLOAD of the package a sub was compiled in: main's, for these)
our $AUTOLOAD;
for my $pkg (@LATER) {
    no strict 'refs';
    *{"${pkg}::AUTOLOAD"} = sub {
        my $name = $AUTOLOAD;
        return if $name =~ /::DESTROY\z/;
        util::trace("hook-lazy-load $name");
        require "$_.pm" for grep { !$INC{"$_.pm"} } @LATER;
        die "Undefined subroutine &$name called\n" unless defined &$name;
        goto &$name;
    };
}
END {
    my $f = $TEST ? $ENV{STORE_TEST_INC_OUT} : undef;
    if (defined $f && $f =~ m{\A/} && open(my $fh, '>>', $f)) {
        print $fh join(' ', sort map { m{\A([a-z_]+(?:/[a-z_]+)*)\.pm\z} && index($INC{$_} // '', "$HELPER_DIR/lib/") == 0 ? $1 : () } keys %INC), "\n";
        close $fh;
    }
    my $g = $TEST ? $ENV{STORE_TEST_PERL_INC_OUT} : undef;
    if (defined $g && $g =~ m{\A/} && open(my $fh, '>>', $g)) {
        print $fh join(' ', sort grep { index($INC{$_} // '', "$HELPER_DIR/") != 0 && !$ABS_LOADS{$_} } keys %INC), "\n";
        close $fh;
    }
}
# T-14: SessionStart writes this session's classic-alive.json, so it reads Claude Code's start time
# itself (identity::claude_pid); every other call may take it from that record
{
    # (identity.pm declares it, but loads after main.pl compiles: no "used only once" warning on stderr)
    no warnings 'once';
    $identity::OWN_START = 1 if $IS_HOOK && defined $ARGV[0] && $ARGV[0] eq 'SessionStart';
}
ctx::init($HELPER_DIR);
# U-06: the time bound of the user's patterns for a subcommand the mod calls with a short timeout
userre::limits(@{ $userre::SUB_S{$sub} }) if $userre::SUB_S{$sub};

my $file = "$HELPER_DIR/cmd/$sub.pl";
if (!-f $file) {
    if ($IS_HOOK) { local $/; my $d = <STDIN>; exit 0 }
    exit 0 if $QUIET;
    print STDERR "$sub: not implemented\n";
    exit 70;
}
my $ok = do $file;
if (!defined $ok && $@) {
    exit 0 if $IS_HOOK || $QUIET;
    print STDERR "$sub: $@";
}
exit($IS_HOOK || $QUIET ? 0 : 70);
