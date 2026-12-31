#!/usr/bin/perl
# scripts/native-probe.pl: whether the native helper file runs on this machine, and the record of it.
# Started by the launcher only (store_tell), at a session start that must ask and after a native hook
# that ended badly; the rules are SEL-7 of tests/launcher/SPEC.md:
#   native-probe.pl probe <record> <native file> '' <interpreter or ''>   start the file, keep the answer
#   native-probe.pl keep <record> <native file> <exit code>              keep `bad` with that code only
# It prints nothing and exits 0, but for one end: 9, a probe found the file bad and no record says so,
# so only the caller can know. On a perl older than 5.28 it does nothing.
BEGIN { exit 0 if $] < 5.028 }
use strict;
use warnings;
no warnings 'exec';
use Cwd ();
use Fcntl qw(:DEFAULT :mode);
use POSIX ();
use Time::HiRes ();

our $LIMIT_S = 2;    # tools/build takes these seconds from the watchdog of a hook that follows a probe
my ($do, $rec, $bin, $code, $interp) = @ARGV;
my $parent = getppid;
my $stop   = 0;
open STDIN,  '<', '/dev/null';
open STDOUT, '>', '/dev/null';
open STDERR, '>', '/dev/null';
exit 0 unless defined $bin && $rec =~ m{\A/.+/.+/[^/]+\z}s && $bin !~ /\n/ && $do =~ /\A(?:probe|keep)\z/;
$SIG{$_} = sub { $stop = 1 } for qw(TERM INT HUP);

my $began = Time::HiRes::time();
my $was = ident();
exit 0 unless $was;
$code = probe() if $do eq 'probe';
exit 0 if $stop || !defined $code;
my $word = $code eq '64' && $do eq 'probe' ? 'ok' : 'bad';
$code = 'timeout' if $word eq 'bad' && $code !~ /\A(?!64\z)(?:[1-9][0-9]{0,2}|0)\z/;    # what a bad record may hold
$SIG{$_} = 'IGNORE' for qw(TERM INT HUP XFSZ);
my $kept = eval { keep() };
exit($do eq 'probe' && $word eq 'bad' && !$kept ? 9 : 0);

# ident() -> the native file as it is now: device, inode, size, modification time
sub ident {
    my @s = Time::HiRes::stat($bin) or return undef;
    return join ' ', @s[0, 1, 7, 9];
}

# probe() -> the exit code of the file started with no arguments (above 128: a signal), 'timeout'
# after $LIMIT_S, undef when this process was told to stop. The helper then prints its usage line and
# exits 64 before it reads or writes anything (native/src/main.rs). It runs in a process group of its
# own; the group is killed only while its leader is not reaped, so its number is no one else's.
sub probe {
    my $pid = fork // return undef;
    if (!$pid) {
        POSIX::setpgid(0, 0);
        $SIG{$_} = 'DEFAULT' for qw(TERM INT HUP);
        alarm $LIMIT_S + 1;    # its own end, should this process be killed first
        my @run = grep { defined && $_ ne '' } $interp, $bin;
        exec { $run[0] } @run;
        POSIX::_exit(127);
    }
    POSIX::setpgid($pid, $pid);
    my $end = now() + $LIMIT_S;
    while (1) {
        my $r = waitpid $pid, POSIX::WNOHANG();
        return $? & 127 ? 128 + ($? & 127) : $? >> 8 if $r == $pid;
        return undef if $r < 0;
        last if $stop || getppid != $parent || now() >= $end;
        Time::HiRes::sleep(0.005);
    }
    $stop = 1 if getppid != $parent;
    kill 'KILL', -$pid, $pid;
    # half a second to reap it: one that not even KILL ends now is left to the system
    for (1 .. 100) { last if waitpid $pid, POSIX::WNOHANG(); Time::HiRes::sleep(0.005) }
    return $stop ? undef : 'timeout';
}

sub now { return Time::HiRes::clock_gettime(Time::HiRes::CLOCK_MONOTONIC()) }

# keep() -> 1 when a record that holds is there afterwards. The record is replaced by a new file,
# renamed into place, and only when it is ours; when the answer cannot be kept, an older record of
# ours goes, so that it does not rule on.
sub keep {
    (my $dir = $rec) =~ s{/[^/]+\z}{};
    (my $up  = $dir) =~ s{/[^/]+\z}{};
    my $safe = safe($dir);
    if ($safe) { mk($_) for $up, $dir }
    return 0 unless folder($up) && folder($dir) && ours();
    # the file changed while it was asked: the answer is about neither
    return 0 unless (ident() // '') eq $was;
    my $size = (split / /, $was)[2];
    # an answer from another hook of this session start: the file did run
    return 1 if $word eq 'bad' && $do eq 'probe' && says_ok($size);
    my $tmp = sprintf '%s.%d.%04x', $rec, $$, int rand 65536;
    if ($safe && sysopen my $fh, $tmp, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600) {
        my $ok = print {$fh} "store-native/1 $word $code $size\n$bin\n";
        $ok = close($fh) && $ok;
        # touch -r keeps the time to the nanosecond, which the launcher's -nt and -ot compare
        $ok &&= system({'touch'} 'touch', '-r', $bin, $tmp) == 0;
        $ok &&= (ident() // '') eq $was && ours();
        return 1 if $ok && rename $tmp, $rec;
        unlink $tmp;
    }
    unlink $rec if lstat $rec;
    return 0;
}

# safe(folder) -> 1 when no folder from it up to / holds .git or .planning or is named .planning, on
# the path as given and with its links resolved: store_safe in the launcher
sub safe {
    my ($d) = @_;
    my $e = $d;
    $e =~ s{/[^/]+\z}{} while $e ne '' && !-d $e;
    my $real = Cwd::realpath($e eq '' ? '/' : $e) // return 0;
    $real = '' if $real eq '/';
    for my $p ($d, $real . substr($d, length $e)) {
        return 0 if "$p/" =~ m{/\.planning/}i;
        for (my $q = $p;; $q =~ s{/[^/]*\z}{}) {
            return 0 if -e "$q/.git" || -e "$q/.planning";
            last if $q eq '';
        }
    }
    return 1;
}

# mk(folder): make it and what is missing above it, 0700
sub mk {
    my ($d) = @_;
    return if $d eq '' || -d $d;
    (my $up = $d) =~ s{/[^/]*\z}{};
    mk($up);
    mkdir $d, 0700;
}

# folder(path) -> a real folder of this user's, no link
sub folder { my @s = lstat $_[0]; return @s && S_ISDIR($s[2]) && $s[4] == $> }

# ours() -> nothing is in the record's place, or a regular file of this user's with one link whose
# first line is a record's
sub ours {
    my @s = lstat $rec or return $!{ENOENT};
    return 0 unless S_ISREG($s[2]) && $s[4] == $> && $s[3] == 1;
    return (read_rec() // '') =~ m{\Astore-native/1[ \n]};
}

sub read_rec {
    sysopen my $fh, $rec, O_RDONLY | O_NOFOLLOW or return undef;
    sysread $fh, my $b, 8192;
    return $b;
}

# says_ok(size) -> the record says that this very file runs, and was put there since this process
# began (its change time; its modification time is the native file's)
sub says_ok {
    my ($size) = @_;
    return 0 unless (read_rec() // '') eq "store-native/1 ok 64 $size\n$bin\n";
    my @s = Time::HiRes::stat($rec) or return 0;
    return $s[10] >= $began && "$s[9]" eq (split / /, $was)[3];    # the times rounded alike, as text
}
