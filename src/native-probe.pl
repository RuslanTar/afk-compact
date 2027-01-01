#!/usr/bin/perl
# scripts/native-probe.pl: whether the native helper file runs on this machine, and the marker that says
# it does not. Started by the launcher only (store_tell); the rules are SEL-7 of tests/launcher/SPEC.md:
#   native-probe.pl probe <state home> <folder below it> <native file> <interpreter or ''> <tenths>
#     start the file; bad: make the marker, good: remove it
#   native-probe.pl mark  <the same>    make the marker; not waited for, so in a session of its own
# It prints nothing. The exit status of `probe`: 20, the file is bad; else it is good, and the status is
# <tenths> (of a second, the hook's limit) less the time used here. It ends after $LIMIT_DS at the latest,
# with the answer known by then. On a perl older than 5.28 it does nothing.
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

our $LIMIT_DS = 12;    # tenths of a second for everything here; tools/build reads it
my $RUN_S = 1;         # of them for the native file
my ($do, $top, $sub, $bin, $interp, $hook_ds) = @ARGV;
my ($bad, $group) = (0, 0);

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
$bad = $do eq 'mark' || probe() if $was;
eval { keep() } if $was;
finish();

sub now { return Time::HiRes::clock_gettime(Time::HiRes::CLOCK_MONOTONIC()) }

# finish(): end with what is known now (the handler of every signal too)
sub finish {
    kill 'KILL', -$group if $group;
    my $used = POSIX::ceil((now() - $began) * 10);
    $used = $LIMIT_DS if $used > $LIMIT_DS;
    POSIX::_exit($bad ? 20 : $hook_ds - $used);
}

# ident() -> the native file as it is now: device, inode, size, modification time
sub ident {
    my @s = Time::HiRes::stat($bin) or return undef;
    return join ' ', @s[0, 1, 7, 9];
}

# probe() -> 1 unless the file, started with no arguments, exits 64 within $RUN_S: the helper then prints
# its usage line before it reads or writes anything (native/src/main.rs). It runs in a process group of its
# own. Its end is noticed before it is reaped, and the group is killed in between: its number is no one
# else's then, and no child of the file's stays.
sub probe {
    my $done = 0;
    local $SIG{CHLD} = sub { $done = 1 };
    my $pid = fork // return 0;
    if (!$pid) {
        $SIG{$_} = 'DEFAULT' for qw(ALRM CHLD TERM INT HUP);
        POSIX::setpgid(0, 0);
        alarm 1 + POSIX::ceil($RUN_S);    # its own end, should this process be killed first
        my @run = grep { defined && $_ ne '' } $interp, $bin;
        exec { $run[0] } @run;
        POSIX::_exit(127);
    }
    POSIX::setpgid($pid, $pid);
    $group = $pid;
    my $end = now() + $RUN_S;
    Time::HiRes::sleep(0.01) until $done || now() >= $end;
    $bad = 1 if !$done;                   # the answer should this process's own time end below
    kill 'KILL', -$pid;
    $group = 0;
    waitpid $pid, 0;
    return !$done || $? != 64 << 8;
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
    return 0 if $top !~ m{\A/} || $bin !~ m{\A/} || $path =~ m{\n|/(?:|\.|\.\.|\.git|\.planning)(?:/|\z)}i;
    my $at = Cwd::realpath($top) // return 0;
    return 0 if $at =~ m{/\.(?:git|planning)(?:/|\z)}i || !chdir $at;
    $at =~ s{/\z}{};
    for (my $q = $at;; $q =~ s{/[^/]*\z}{}) {
        return 0 if tree("$q/");
        last if $q eq '';
    }
    my @part = split m{/}, $below;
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
