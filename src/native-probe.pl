#!/usr/bin/perl
# scripts/native-probe.pl: whether the native helper file runs on this machine, and the marker that says
# it does not. Started by the launcher only (store_tell); the rules are SEL-7 of tests/launcher/SPEC.md:
#   native-probe.pl probe <state home> <folder below it> <native file> <interpreter or ''> <tenths>
#     start the file; bad: make the marker, good: remove it
#   native-probe.pl mark  <the same>    make the marker; not waited for, so in a session of its own
# It prints nothing. The exit status of `probe`: 200, the file is bad; 0, nobody knows, and the marker
# stays as it is (an older perl than 5.28, no fork, this script's own time over first); else the file is
# good, and the status is <tenths> (of a second, the hook's limit) less the time used here. It ends after
# $LIMIT_DS at the latest, with the answer known by then.
BEGIN { exit 0 if $] < 5.028 }
use strict;
use warnings;
no warnings 'exec';
use Time::HiRes ();
my $began;
BEGIN { $began = Time::HiRes::clock_gettime(Time::HiRes::CLOCK_MONOTONIC()) }
use Cwd ();
use Fcntl qw(:DEFAULT :mode);
use POSIX ();

# Whatever the probe does, the hook after it keeps the 3.5 s the helper may work on a compaction's start
# (BUDGET_MS in native/src/corelib/hook/start_compact.rs, $SESSION_COMPACT_MS in the Perl hook), the 0.3 s
# the helper may then wait for a child that ignores TERM (REAP_WAIT_MS in native/src/proc/run.rs, run() in
# util.pm), and 0.2 s to start and to print: $LIMIT_DS <= 47 (SessionStart's watchdog, in tenths) - 35 - 3
# - 2. The file's time leaves 0.2 s to this script. test_launcher_cases' ProbeTimes holds the numbers to this.
our $LIMIT_DS = 7;     # tenths of a second for everything here; tools/build reads it
my $RUN_S = 0.5;       # of them, in seconds, for the native file
my ($do, $top, $sub, $bin, $interp, $hook_ds) = @ARGV;
my ($known, $bad, $group) = (0, 0, 0);

exit 0 unless defined $hook_ds;
POSIX::setsid() if $do eq 'mark';
# no descriptor of the caller's stays open here or in the file: a pipe would be held, its data read
my $dh;
my @fd = opendir($dh, '/dev/fd') ? grep { /\A[0-9]+\z/ && $_ > 255 } readdir $dh : ();
undef $dh;
POSIX::close($_) for 3 .. 255, @fd;
open STDIN,  '<', '/dev/null';
open STDOUT, '>', '/dev/null';
open STDERR, '>', '/dev/null';
POSIX::sigprocmask(POSIX::SIG_SETMASK(), POSIX::SigSet->new);
$SIG{$_} = \&finish for qw(ALRM TERM INT HUP);
my $left = $LIMIT_DS / 10 - (now() - $began);
$left > 0.001 ? Time::HiRes::alarm($left) : finish();

my $was = ident();
if ($do eq 'mark') { $known = $bad = 1 } elsif ($was) { probe() }
eval { keep() } if $was && $known;
finish();

sub now { return Time::HiRes::clock_gettime(Time::HiRes::CLOCK_MONOTONIC()) }

# finish(): end with what is known now (the handler of every signal too)
sub finish {
    kill 'KILL', -$group, $group if $group;
    my $used = POSIX::ceil((now() - $began) * 10);
    $used = $LIMIT_DS if $used > $LIMIT_DS;
    POSIX::_exit(!$known ? 0 : $bad ? 200 : $hook_ds - $used);
}

# ident() -> the native file as it is now: device, inode, size, modification time
sub ident {
    my @s = Time::HiRes::stat($bin) or return undef;
    return join ' ', @s[0, 1, 7, 9];
}

# probe(): $bad unless the file, started with no arguments, exits 64 within $RUN_S: the helper then prints
# its usage line before it reads or writes anything (native/src/main.rs). It runs in a process group of its
# own. Its end is noticed before it is reaped, and the group is killed in between: its number is no one
# else's then, and no child of the file's stays.
sub probe {
    my $done = 0;
    local $SIG{CHLD} = sub { $done = 1 };
    my $pid = fork // return;
    if (!$pid) {
        $SIG{$_} = 'DEFAULT' for qw(ALRM CHLD TERM INT HUP);
        POSIX::setpgid(0, 0);             # only here: with a call in the parent too, 4 of 300 files kept the old group on macOS
        alarm 1 + POSIX::ceil($RUN_S);    # its own end, should this process be killed first
        my @run = grep { defined && $_ ne '' } $interp, $bin;
        exec { $run[0] } @run;
        POSIX::_exit(127);
    }
    $group = $pid;
    my $end = now() + $RUN_S;
    Time::HiRes::sleep(0.01) until $done || now() >= $end;
    $known = $bad = 1 if !$done;          # the answer should this process's own time end below
    kill 'KILL', -$pid, $pid;
    $group = 0;
    waitpid $pid, 0;
    $bad = 1 if $? != 64 << 8;
    $known = 1;
}

# keep(): make or remove the marker, in the folder walk() went to. Nothing when the file changed since it
# was asked, and no marker of a file dated in the future, which would never count.
sub keep {
    my ($name) = $bin =~ m{([^/]+)\z} or return;
    walk() or return;
    return if (ident() // '') ne $was;
    my $made = (split / /, $was)[3];
    return if $bad && $made > Time::HiRes::time();
    if (my @m = Time::HiRes::lstat($name)) {
        # anything but an empty file of this user's is not ours; one that still counts stays as it is
        return if !S_ISREG($m[2]) || $m[4] != $> || $m[7] || ($bad && $m[9] >= $made);
        unlink $name or return;
    }
    sysopen my $fh, $name, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600 if $bad;
}

# walk() -> 1 when the current folder is the marker's: <state home>/<folder below it>/native/<the native
# file's own folder>. Each part is a real folder of this user's, looked at and then entered by its bare
# name, so a link put in its place later leads nowhere. Missing ones are made for a bad file only. Nothing
# is made, and nothing found, in or below a git work tree or a .planning folder (MISS-1's rule).
sub walk {
    my $below = "$sub/native$bin";
    my $path  = $top =~ s{/\z}{}r . "/$below";
    return 0 if $top !~ m{\A/} || $bin !~ m{\A/} || $path =~ m{\n|/(?:\.\.|\.git|\.planning)(?:/|\z)}i;
    my $at = Cwd::realpath($top) // return 0;
    return 0 if $at =~ m{/\.(?:git|planning)(?:/|\z)}i || !chdir $at;
    $at =~ s{/\z}{};
    for (my $q = $at;; $q =~ s{/[^/]*\z}{}) {
        return 0 if tree("$q/");
        last if $q eq '';
    }
    my @part = grep { $_ ne '' && $_ ne '.' } split m{/}, $below;
    pop @part;
    for my $p (@part) {
        my @s = lstat $p;
        if (!@s) {
            return 0 if !$bad || !$!{ENOENT};
            mkdir $p, 0700 or $!{EEXIST} or return 0;
            @s = lstat $p or return 0;
        }
        return 0 unless S_ISDIR($s[2]) && $s[4] == $> && chdir $p;
        my @in = lstat '.';
        return 0 if !@in || "@in[0, 1]" ne "@s[0, 1]" || tree('');
    }
    return 1;
}

sub tree { return lstat "$_[0].git" || lstat "$_[0].planning" }
