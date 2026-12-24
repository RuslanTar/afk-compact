package lock;
# lib/lock.pm: advisory locks for read-modify-write of our own files.
# lock::with(path, owner, fn):
#   flock(LOCK_EX) on the lock file (released by the kernel when a holder dies),
#   then the owner record inside it: a record left by another holder whose pid is
#   dead, or whose start time differs, is stale -> taken over, one `lock_stale` row.
#   A record of a live holder is never broken: we wait up to `wait_ms`, then give up. A
#   start time this call cannot read is no difference (identity::alive_own): that
#   holder counts as live. A holder's pid is its own $$, an MSYS pid under MSYS and Cygwin perl,
#   so its record is judged by MSYS rules only, never as a Windows pid.
#   A record with impl `native-win` is the native Windows helper's: its pid is a Windows pid,
#   which this perl cannot check, so it is never broken, whatever its pid and start time say.
#   A record that cannot be read counts as held: nothing says that it may be broken.
#
# flock does not stop a native Windows helper, so only the records keep the two apart. What a
# native writer must do: write only on a lock whose record is empty or its own, and make its record
# appear whole (one write into the empty file, or a rename over it). What this file does:
#   - a record that does not decode is taken over: by the rule above it is one of ours, cut short
#     when its writer ended (where flock works, no such writer still runs once we hold it). If it
#     names `native-win` it is kept, as a whole native record is;
#   - judging a record takes time (a `ps` call), so it is read again right before our own is
#     written; when it changed, or another file now has the lock's name, all is judged again;
#   - after fn, our record is cleared only if the lock still holds it.
# Still open, as no call here can compare and write in one step: a native record that appears
# between that last read and the write after it (taking or clearing) is overwritten.
# owner = {sid, actor}; pid and start time are this helper process's, host from uname.
use strict;
use warnings;
use utf8;
use Errno ();
use Fcntl qw(O_RDONLY O_RDWR O_CREAT LOCK_EX LOCK_NB LOCK_UN SEEK_SET);

# _raw(fh) -> the lock file's bytes ('' when it is empty), or undef when they cannot be read
sub _raw {
    my ($fh) = @_;
    return undef unless defined sysseek($fh, 0, SEEK_SET);
    my $raw = '';
    while (1) {
        my $n = sysread($fh, $raw, 65536, length $raw);
        if (!defined $n) { next if $!{EINTR}; return undef }
        return $raw if $n == 0;
    }
}

# _parse(bytes) -> the record, or undef when there is none (a free lock). {unreadable => 1}: the
# bytes could not be read; {corrupt => 1}: they are no record. native is set for a native Windows
# helper's record, also for one that does not decode.
sub _parse {
    my ($raw) = @_;
    return { rec => {}, unreadable => 1 } unless defined $raw;
    return undef unless $raw =~ /\S/;
    my $j = eval { jsonc::decode($raw) };
    return { rec => {}, corrupt => 1, native => index($raw, 'native-win') >= 0 ? 1 : 0 } unless ref $j eq 'HASH';
    return { rec => $j, native => ($j->{impl} // '') eq 'native-win' ? 1 : 0 };
}

# peek(path) -> the record in a lock file as with() reads it, without taking the lock: undef (no
# file, or no record in it) or {rec => \%record, native, corrupt, unreadable}
sub peek {
    my ($path) = @_;
    sysopen(my $fh, $path, O_RDONLY) or return $!{ENOENT} ? undef : _parse(undef);
    my $p = _parse(_raw($fh));
    close $fh;
    return $p;
}

# blocker(path) -> what a person must know when a lock stays held and no later call can take it
# over by itself, or undef: a native Windows helper's record, or a file that cannot be read
sub blocker {
    my ($path) = @_;
    my $p = peek($path) or return undef;
    return "the lock file $path cannot be read; make it readable for your account, or delete it when no other session uses this plugin"
        if $p->{unreadable};
    return undef unless $p->{native};
    my $pid = $p->{rec}{pid};
    return "the lock $path is held by a native Windows helper whose pid the record does not give; delete that file when no session uses this plugin"
        unless defined $pid && !ref $pid && $pid =~ /\A[0-9]{1,10}\z/;
    return "the lock $path is held by a native Windows helper, Windows pid $pid; if no helper of this plugin runs under that pid (see Task Manager), delete that file and try again";
}

sub _write_record {
    my ($fh, $line) = @_;
    sysseek($fh, 0, SEEK_SET);
    truncate($fh, 0);
    syswrite($fh, $line) if length $line;
}

# _replaced(fh, path) -> 1 when another file now has the lock's name (a record put there by a
# rename), so fh no longer reads what others see; a name that is gone is no such file
sub _replaced {
    my ($fh, $path) = @_;
    my @p = stat($path) or return 0;
    my @f = stat($fh) or return 0;
    return $p[0] != $f[0] || $p[1] != $f[1] ? 1 : 0;
}

# _take(path, t0, wait) -> (fh, 1 when flock holds it): dies "lock-timeout" while another has it
sub _take {
    my ($path, $t0, $wait) = @_;
    my $fh;
    sysopen($fh, $path, O_RDWR | O_CREAT, 0600) or die "lock open $path: $!\n";
    while (1) {
        my $ok = flock($fh, LOCK_EX | LOCK_NB);
        return ($fh, 1) if $ok;
        return ($fh, 0) if !$!{EWOULDBLOCK} && !$!{EAGAIN};    # no flock here: records only
        die "lock-timeout\n" if util::clock_ms() - $t0 > $wait;
        util::sleep_ms(10);
    }
}

# with(path, owner, fn, wait_ms => 5000) -> fn's return value; dies "lock-timeout"
sub with {
    my ($path, $owner, $fn, %o) = @_;
    my $wait = $o{wait_ms} // 5000;
    util::mkdir_p(util::dirname($path));
    my $t0 = util::clock_ms();
    my ($fh, $have_flock) = _take($path, $t0, $wait);
    my $me = { sid => $owner->{sid}, actor => $owner->{actor} // 'unknown', pid => $$,
               pid_lstart => identity::start_time_own($$), host => identity::host(), ts => util::iso(util::now()) };
    my $line = jsonc::encode_bytes($me) . "\n";
    while (1) {
        my $raw = _raw($fh);
        my $p = _parse($raw);
        my $rec = $p ? $p->{rec} : undef;
        my $stale = 0;
        if (!$p) { }
        elsif ($p->{native} || $p->{unreadable}) { }    # a Windows pid, or nothing to judge: cannot check
        elsif ($p->{corrupt}) { $stale = 1 }
        elsif (defined $rec->{host} && $rec->{host} ne $me->{host}) { }    # cannot check another host
        else { $stale = identity::alive_own($rec->{pid}, $rec->{pid_lstart}) ? 0 : 1 }    # a holder's own $$ (MSYS rules)
        my $why = !$stale ? undef : $p->{corrupt} ? 'corrupt' : (defined $rec->{pid} && (kill(0, $rec->{pid}) || $!{EPERM})) ? 'start-time' : 'dead';
        my $ours = $p && !$p->{native} && defined $rec->{pid} && $rec->{pid} == $$;
        my $free = !$p || $stale || $ours;
        # the last look before the write: the same file, and the bytes that were judged
        my $moved = _replaced($fh, $path);
        my $again = $free && !$moved ? _raw($fh) : undef;
        if (defined $again && $again eq $raw) {
            _write_record($fh, $line);
            rc::emit('lock_stale', [lock => util::basename($path), reason => $why]) if $stale && ($o{log} // 1);
            last;
        }
        # A live holder without flock (no-flock file system) or a native one: never break it.
        if (util::clock_ms() - $t0 > $wait) { flock($fh, LOCK_UN) if $have_flock; close $fh; die "lock-timeout\n" }
        if ($moved) { close $fh; ($fh, $have_flock) = _take($path, $t0, $wait) }
        util::sleep_ms(20);
    }
    my @r = eval { $fn->() };
    my $err = $@;
    # only our own record, whole or cut short by a failed write; one we cannot read stays (once this
    # process has ended, its pid shows that it is stale)
    my $left = _raw($fh);
    _write_record($fh, '') if defined $left && index($line, $left) == 0;
    flock($fh, LOCK_UN) if $have_flock;
    close $fh;
    die $err if $err;
    return wantarray ? @r : $r[0];
}

1;
