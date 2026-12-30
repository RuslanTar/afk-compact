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
#   A record whose impl starts with `native-win` is the native Windows helper's: its pid is a
#   Windows pid, which this perl cannot check, so it is never broken, whatever its pid and start
#   time say.
#   Nor is one of another host (its pid cannot be checked here), also when that is this computer's
#   old name: blocker() tells the user what to do. A lock file that cannot be read, or opened for
#   writing, counts as held.
#
# flock does not stop a native Windows helper, so only the records keep the two apart. What a
# native writer must do: write only on a lock whose record is empty or its own, and make its record
# appear whole (one write into the empty file, or a rename over it). What this file does:
#   - a record that does not decode is taken over, unless it can only be a native one cut short
#     (_cut_native). The cut-short forms that stay ambiguous, and are taken over so that a crash of
#     this helper never blocks a lock for good: an empty file, `{`, and a native record that starts
#     as ours does (no spaces, the keys actor, host, pid, pid_lstart, sid, ts in that order, the
#     pid a number) and ends before its `impl` key, or before the first key that ours does not
#     have there;
#   - judging a record takes time (a `ps` call), so it is read again right before our own is
#     written; when it changed, or the lock's name no longer leads to the open file, all is
#     judged again;
#   - fn runs only once our whole record is written and the lock's name still leads to the file that
#     holds it (watch/prune.pm, which removes lock files, takes their flock first), and after it
#     the record is cleared only if the lock still holds exactly that.
# Still open, as no call here can compare and write in one step: a native record that appears
# between that last read and the write after it (taking or clearing) is overwritten.
# On a file system without flock two callers can both read a free lock and both write. Each then
# waits $SETTLE_MS and reads again: the later record stands, and the one it replaced waits for it.
# Both still go on when the later one stops for longer than that between its last read and its write.
# owner = {sid, actor}; pid and start time are this helper process's, host from uname.
use strict;
use warnings;
use utf8;
use Errno ();
use Fcntl qw(O_RDWR O_CREAT LOCK_EX LOCK_NB LOCK_UN SEEK_SET);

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

# _text(the inside of a JSON string, maybe cut short) -> its text; an escape that was cut is left out
sub _text {
    my ($s) = @_;
    $s =~ s/((?:[^\\]++|\\u[0-9A-Fa-f]{4}|\\[^u])*+).*\z/$1/s;
    my $t = eval { jsonc::decode(qq(["$s"])) };
    return ref $t eq 'ARRAY' ? $t->[0] : $s;
}

# _cut_native(bytes that do not decode) -> 1 when they are a native Windows helper's record cut
# short, by its `impl` field, or an object cut short that this file cannot have written (@OURS: the
# keys in the order the encoder writes them, no spaces, the pid a number) and whose impl is not
# there to read
our @OURS = qw(actor host pid pid_lstart sid ts);
sub _cut_native {
    my ($raw) = @_;
    my $str = qr/"((?:[^"\\]++|\\.)*+)("|\\?\z)/s;
    my $ours = $raw =~ /\A\{/ ? 1 : 0;
    $raw =~ /\G\s*\{/gc or return 0;
    for (my $i = 0; ; $i++) {
        $ours = 0 if $raw =~ /\G\s+/gc;
        return !$ours if $raw =~ /\G\z/gc;
        $raw =~ /\G$str/gc or return 0;    # no object: nobody's record
        my ($key, $whole) = (_text($1), $2 eq '"');
        my $want = $OURS[$i] // '';
        $ours = 0 unless $whole ? $key eq $want : $want ne '' && index($want, $key) == 0;
        return !$ours unless $whole;
        my $impl = $key eq 'impl';
        $ours = 0 if $raw =~ /\G\s+/gc;
        return $impl || !$ours if $raw =~ /\G\z/gc;
        $raw =~ /\G:/gc or return 0;
        $ours = 0 if $raw =~ /\G\s+/gc;
        return $impl || !$ours if $raw =~ /\G\z/gc;
        if ($raw =~ /\G$str/gc) {
            my ($v, $all) = (_text($1), $2 eq '"');
            return $v =~ /\Anative-win/ || (!$all && index('native-win', $v) == 0) if $impl;
            $ours = 0 if $key eq 'pid';
            return !$ours unless $all;
        }
        elsif ($impl) { return 0 }
        elsif ($raw =~ /\G[\[{]/gc) { return 1 }    # ours holds no list or object
        else {
            $raw =~ /\G([-+.0-9A-Za-z]+)/gc or return 0;
            $ours = 0 if $key eq 'pid' && $1 =~ /[^0-9]/;    # null, false: ours is always a number
        }
        $ours = 0 if $raw =~ /\G\s+/gc;
        return !$ours if $raw =~ /\G\z/gc;
        $raw =~ /\G,/gc or return 0;
    }
}

# _fields(bytes that do not decode) -> the fields in front of the cut that are whole: a string with
# its closing quote, a number with the comma after it (a whole list or object is passed over)
sub _fields {
    my ($raw) = @_;
    my $str = qr/"((?:[^"\\]++|\\.)*+)"/s;
    my $box = qr/([\[{](?:[^\[\]{}"]++|"(?:[^"\\]++|\\.)*+"|(?-1))*+[\]}])/s;
    my %f;
    $raw =~ /\G\s*\{/gc or return \%f;
    while ($raw =~ /\G\s*$str\s*:\s*(?:$str\s*(?:,|\z)|([-+.0-9A-Za-z]+)\s*,|$box\s*,)/gc) {
        my ($k, $s, $n) = ($1, $2, $3);
        next if defined $4;
        $f{ _text($k) } = defined $s ? _text($s) : $n eq 'null' ? undef : $n;
    }
    return \%f;
}

# _parse(bytes) -> the record, or undef when there is none (a free lock): {rec => \%record},
# {unreadable => 1}: the bytes could not be read, {corrupt => 1}: they are no record. native is
# set for a native Windows helper's record, also for one cut short (_cut_native), whose rec then
# holds the fields that are whole.
sub _parse {
    my ($raw) = @_;
    return { rec => {}, unreadable => 1 } unless defined $raw;
    return undef unless $raw =~ /\S/;
    my $j = eval { jsonc::decode($raw) };
    if (ref $j ne 'HASH') {
        my $native = _cut_native($raw) ? 1 : 0;
        return { rec => $native ? _fields($raw) : {}, corrupt => 1, native => $native };
    }
    return { rec => $j, native => ($j->{impl} // '') =~ /\Anative-win/ ? 1 : 0 };
}

# _judge(parsed record, my host) -> free | held | stale, and why it is stale
sub _judge {
    my ($p, $host) = @_;
    return 'free' unless $p;
    return 'held' if $p->{native} || $p->{unreadable};    # a Windows pid, or nothing to judge
    return ('stale', 'corrupt') if $p->{corrupt};
    my ($rh, $pid, $ps) = @{ $p->{rec} }{qw(host pid pid_lstart)};
    return 'held' if defined $rh && $rh ne $host;    # another host's pid: cannot check
    # our own record: the pid alone does not say so (another host has the same numbers)
    if (defined $rh && defined $pid && $pid eq $$) {
        my $start = identity::start_time_own($$);
        return 'free' if !defined $ps || !defined $start || identity::same_start($start, $ps);
    }
    return 'held' if identity::alive_own($pid, $ps);    # a holder's own $$ (MSYS rules)
    return ('stale', defined $pid && $pid =~ /\A[0-9]+\z/ && (kill(0, $pid) || $!{EPERM}) ? 'start-time' : 'dead');
}

# peek(path) -> the record in a lock file as with() reads it, without taking the lock: undef (no
# file, or no record in it), else as _parse. A file that with() could not open is unreadable.
sub peek {
    my ($path) = @_;
    sysopen(my $fh, $path, O_RDWR) or return $!{ENOENT} ? undef : _parse(undef);
    my $p = _parse(_raw($fh));
    close $fh;
    return $p;
}

# state(path) -> free | held | stale, as with() would judge the lock now; a lock whose record
# names no holder is free
sub state {
    my ($path) = @_;
    my $p = peek($path);
    my ($st) = _judge($p, identity::host());
    return $st eq 'stale' && ($p->{corrupt} || !$p->{rec}{pid}) ? 'free' : $st;
}

# blocker(path) -> what a person must know and do when a lock stays held and no later call can
# take it over by itself, or undef: a native Windows helper's record, one of another host, or a
# file that cannot be read or written
sub blocker {
    my ($path) = @_;
    my $p = peek($path) or return undef;
    return "the lock file $path cannot be read and written: give your account both permissions on it, or delete it when no session uses this plugin"
        if $p->{unreadable};
    my ($pid, $host, $here) = (@{ $p->{rec} }{qw(pid host)}, identity::host());
    $pid = undef unless defined $pid && $pid =~ /\A[0-9]{1,10}\z/;
    # (another computer's record first: a pid of its says nothing about this one's processes)
    if ($p->{native} && (!defined $host || $host eq $here)) {
        return "the lock $path was left by a native Windows helper and names no pid: close every session that uses this plugin, then delete that file"
            unless defined $pid;
        return "the lock $path is held by a native Windows helper, Windows pid $pid: if Task Manager shows no helper of this plugin under that pid, delete that file";
    }
    return undef if !defined $host || $host eq $here;
    ($host, $here) = map { /\A[A-Za-z0-9._-]{1,255}\z/ ? $_ : 'a name with other characters' } $host, $here;
    return "the lock $path was taken on a computer named $host, by " . (defined $pid ? ($p->{native} ? 'Windows ' : '') . "pid $pid" : 'an unknown pid')
         . "; this one is named $here: if $host is an old name of this computer and no helper runs under that pid, or no session on $host uses this folder, delete that file";
}

# _write_record(fh, bytes) -> 1 when the file holds exactly these bytes, else 0 ($! says why)
sub _write_record {
    my ($fh, $line) = @_;
    return 0 unless defined sysseek($fh, 0, SEEK_SET) && truncate($fh, 0);
    my $off = 0;
    while ($off < length $line) {
        my $n = syswrite($fh, $line, length($line) - $off, $off);
        if (!defined $n) { next if $!{EINTR}; return 0 }
        if ($n == 0) { $! = Errno::ENOSPC(); return 0 }
        $off += $n;
    }
    return 1;
}

# _clear(fh, bytes) -> empty the file when it holds exactly these bytes: our own record
sub _clear {
    my ($fh, $line) = @_;
    my $left = _raw($fh);
    _write_record($fh, '') if defined $left && $left eq $line;
}

# _named(fh, path) -> 1 while the lock's name leads to the open file; 0 when it is gone or leads to
# another one (a rename, a prune): open it again; undef when that cannot be told. Without usable
# file identities (a native Windows perl, as in skills/prune.pm) only a missing name shows.
sub _named {
    my ($fh, $path) = @_;
    my @p = stat $path;
    if (!@p) { return $!{ENOENT} ? 0 : undef }
    return 1 if $^O eq 'MSWin32' || !$p[1];
    my @f = stat $fh;
    return undef unless @f;
    return $p[0] == $f[0] && $p[1] == $f[1] ? 1 : 0;
}

# _pause(t0, wait, ms) -> 0 when the wait is over, else 1 after a sleep of ms, or of what is left
# of the wait: with a wait of 0 there is no second try
sub _pause {
    my ($t0, $wait, $ms) = @_;
    my $left = $wait - (util::clock_ms() - $t0);
    return 0 if $left <= 0;
    util::sleep_ms($left < $ms ? $left : $ms);
    return 1;
}

# _settled(fh, bytes) -> 1 when the file still holds exactly these bytes, our record, $SETTLE_MS
# after they were written (no flock: the header)
our $SETTLE_MS = 30;
sub _settled {
    my ($fh, $line) = @_;
    my $end = util::clock_ms() + $SETTLE_MS;
    while ((my $left = $end - util::clock_ms()) > 0) { util::sleep_ms($left) }    # (a signal ends a sleep)
    my $now = _raw($fh);
    return defined $now && $now eq $line ? 1 : 0;
}

# _flock(fh) -> 1 when it is ours, 0 while another has it, undef when this file system has none: any
# other error, $FLOCK_TRIES times in a row, so that a passing one does not leave a caller with
# records only beside others that hold the lock
our $FLOCK_TRIES = 3;
sub _flock {
    my ($fh) = @_;
    for my $n (1 .. $FLOCK_TRIES) {
        return 1 if flock($fh, LOCK_EX | LOCK_NB);
        return 0 if $!{EWOULDBLOCK} || $!{EAGAIN};
        util::sleep_ms(10) if $n < $FLOCK_TRIES;
    }
    return undef;
}

# _take(path, t0, wait) -> (fh, 1 when flock holds it): dies "lock-timeout" while another has it.
# Each try opens the name again: the file under it may be a new one. A prune may have removed the
# folder too, also right before the open, which then answers ENOENT (on macOS EINVAL too): both are
# done again, $OPEN_TRIES times at most, as the same answer may be there to stay (a link to nothing).
our $OPEN_TRIES = 10;
sub _take {
    my ($path, $t0, $wait) = @_;
    my $n = 0;
    while (1) {
        if (!eval { util::mkdir_p(util::dirname($path)); 1 }) { die $@ if ++$n >= $OPEN_TRIES; next }
        if (!sysopen(my $fh, $path, O_RDWR | O_CREAT, 0600)) {
            die "lock open $path: $!\n" if ++$n >= $OPEN_TRIES || !($!{ENOENT} || $!{EINVAL});
        }
        else {
            my $got = _flock($fh);
            return ($fh, 1) if $got;
            return ($fh, 0) if !defined $got;    # no flock here: records only
            close $fh;
            $n = 0;
            _pause($t0, $wait, 10) or die "lock-timeout\n";
        }
    }
}

# with(path, owner, fn, wait_ms => 5000) -> fn's return value; dies "lock-timeout", or "lock
# open …" / "lock write …" when the file cannot be opened or our record not written (fn not run)
sub with {
    my ($path, $owner, $fn, %o) = @_;
    my $wait = $o{wait_ms} // 5000;
    my $t0 = util::clock_ms();
    my ($fh, $have_flock) = _take($path, $t0, $wait);
    my $me = { sid => $owner->{sid}, actor => $owner->{actor} // 'unknown', pid => $$,
               pid_lstart => identity::start_time_own($$), host => identity::host(), ts => util::iso(util::now()) };
    my $line = jsonc::encode_bytes($me) . "\n";
    my $release = sub { flock($fh, LOCK_UN) if $have_flock; close $fh };
    while (1) {
        my $raw = _raw($fh);
        my ($state, $why) = _judge(_parse($raw), $me->{host});
        # the last look before the write: the same file, and the bytes that were judged
        my $named = _named($fh, $path);
        my $again = $named && $state ne 'held' ? _raw($fh) : undef;
        if (defined $again && $again eq $raw) {
            if (!_write_record($fh, $line)) {
                my $e = "$!";
                # the first bytes of our record may be there (a full disk still takes this); should
                # they stay, a later call takes them over. Anything else is another writer's.
                my $left = _raw($fh);
                truncate($fh, 0) if defined $left && $left ne '' && index($line, $left) == 0;
                $release->();
                die "lock write $path: $e\n";
            }
            my $ours = $have_flock || _settled($fh, $line);
            $named = _named($fh, $path);
            if ($named && $ours) {
                rc::emit('lock_stale', [lock => util::basename($path), reason => $why]) if $state eq 'stale' && ($o{log} // 1);
                last;
            }
            _clear($fh, $line);    # the name was taken away meanwhile (the next caller locks another file), or another's record is there
        }
        # A live holder without flock (no-flock file system) or a native one: never break it.
        if (!_pause($t0, $wait, 20)) { $release->(); die "lock-timeout\n" }
        if (defined $named && !$named) { close $fh; ($fh, $have_flock) = _take($path, $t0, $wait) }
    }
    my @r = eval { $fn->() };
    my $err = $@;
    # one we cannot read or clear stays: once this process has ended, its pid shows that it is stale
    _clear($fh, $line);
    $release->();
    die $err if $err;
    return wantarray ? @r : $r[0];
}

1;
