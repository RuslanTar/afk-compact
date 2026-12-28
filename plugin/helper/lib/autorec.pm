package autorec;
# lib/autorec.pm: the one record of a session's automatic work, <watch>/<sid>/auto.json (`auto <verb>`).
# Every load and process on the session changes it only here, under one lock, so what a person does
# in one of them holds for all. The mod reads the file, never writes it (hooks/lib/record.ts); its
# unit tests run a copy of apply() (harness.test.ts), held to this one by recorded replies.
#
# The record (times in ms; flags 0 or 1):
#   v, rev    the form, and a count of the writes
#   gen       raised by every message, Esc and /clear of a person: work due before it is void
#   acted     when the person last did so: a load that could not read the record at its turn's start asks by it
#   owner     {load, pid, start} of the load whose timer runs `op`
#   op        the one automatic submit under way: {id, kind, after, gen, state, due, seen, left,
#             retry, of, token, by, at}. kind: continue, digest or resume (a pause's end). state:
#             pending -> reserved (a place in the hour is held) -> sending (allowed to go out).
#             retry: a continue that did not get through, asked again within the day's budget.
#             of: the id of the try before this one, whose end nobody knew.
#             seen: its owner last looked at it and could not send. left: why it would send nothing.
#   halt      the pause: {reason, since, spent, held, cycle}. spent: the day's resumes are used up;
#             held: nothing resumes it (a person stopped that, or automatic submits are off); cycle: its last cycle's handoff turn has run
#   nonok, refills, noted    the evidence for the next pause, and a background result only noted
#   sends     {id, kind, at, day, open} of the last day, each at the moment it was submitted. open: it
#             was allowed and its end is not known yet; it counts until it is. day: counts toward
#             the day's resumes. kind handoff counts toward nothing here.
#   floor     a person's message in a pause clears the hour's count: sends up to here do not count
#   open      {load => {pid, start, turn, dialogs, at}}: the dialogs open in the loads, and while something
#             waits their running turns, as last told `at` (again every 10 minutes while it is so)
use strict;
use warnings;
use utf8;
use Fcntl qw(O_RDWR O_CREAT LOCK_EX LOCK_NB);

our $HOUR = 3_600_000;
our $DAY = 24 * $HOUR;
# The wait before each resume, by the resumes of the last day: as many a day as the list is long.
our @WAITS = (900_000, $HOUR, 4 * $HOUR);
# A record this far past its last look, of a process that is gone: a person opened an old session.
our $OLD = $HOUR;
# What a load told to be open this long ago and not since: it is gone, though its process may run.
our $STALE = 1_800_000;

sub fresh {
    return { v => 1, rev => 0, gen => 0, acted => 0, owner => undef, op => undef, halt => undef, nonok => 0, refills => [], noted => 0,
             sends => [], floor => 0, open => {} };
}

# ---------------------------------------------------------------- the file

sub path { my ($dir, $sid) = @_; return "$dir/$sid/auto.json" }

# load(path, now) -> the record. A file that is there and cannot be read as one counts as a session
# that has used its hour, and all of its day but one resume: never as one with room.
sub load {
    my ($path, $now) = @_;
    my $raw = util::read_file($path);
    if (!defined $raw) {
        return fresh() if !-e $path;
        die "read $path\n";
    }
    my $r = eval { jsonc::decode($raw) };
    if (ref $r eq 'HASH' && ref $r->{sends} eq 'ARRAY' && ($r->{gen} // '') =~ /\A[0-9]+\z/) {
        my $f = fresh();
        return { %$f, %$r };
    }
    my $n = 0;
    return { %{ fresh() }, gen => int($now / 1000), sends => [map { { id => 'lost-' . ++$n, kind => 'continue', at => $now, day => $_, open => 0 } } (1, 1, (0) x 98)] };
}

# locked(path, owner, code): code under the record's lock. The kernel's lock alone, which ends with
# its holder: lock::with reads this process's start time first (a `ps`), and a person's prompt waits
# for this call. A file system without flock takes lock::with.
sub locked {
    my ($path, $sid, $code) = @_;
    my $t0 = util::clock_ms();
    util::mkdir_p(util::dirname($path));
    while (1) {
        sysopen(my $fh, $path, O_RDWR | O_CREAT, 0600) or die "lock open $path: $!\n";
        if (flock($fh, LOCK_EX | LOCK_NB)) {
            my $named = lock::_named($fh, $path);
            return $code->() if !defined $named || $named;
        } elsif (!$!{EWOULDBLOCK} && !$!{EAGAIN}) {
            close $fh;
            return lock::with($path, { sid => $sid, actor => 'auto' }, $code, wait_ms => 1500, log => 0);
        }
        close $fh;
        die "lock-timeout\n" if util::clock_ms() - $t0 > 1500;
        util::sleep_ms(5);
    }
}

# run(dir, sid, verb, opts) -> the reply {r, ...} with the record as it is now under `rec`; `halted`:
# the reason of a pause this step started or changed, `lifted`: of one it ended
sub run {
    my ($dir, $sid, $verb, $o) = @_;
    my $path = path($dir, $sid);
    return locked("$dir/$sid/auto.lock", $sid, sub {
        my $rec = load($path, $o->{now});
        my $before = jsonc::encode_bytes($rec);
        my $reply = step($rec, $verb, { %$o, alive => \&_alive, found => sub { _found($sid, $_[0]) } });
        if (jsonc::encode_bytes($rec) ne $before) {
            $rec->{rev}++;
            util::write_atomic($path, jsonc::encode_bytes($rec) . "\n", 0600);
        }
        return { %$reply, rec => $rec };
    });
}

sub step {
    my ($rec, $verb, $o) = @_;
    my $was = $rec->{halt} ? $rec->{halt}{reason} : '';
    my $reply = apply($rec, $verb, $o);
    my $is = $rec->{halt} ? $rec->{halt}{reason} : '';
    return { %$reply, ($is ne '' && $is ne $was ? (halted => $is) : ()), ($was ne '' && $is eq '' ? (lifted => $was) : ()) };
}

my %ALIVE;
sub _alive {
    my ($who) = @_;
    return 0 unless defined $who->{pid} && $who->{pid} ne '';
    return $ALIVE{"$who->{pid} $who->{start}"} //= identity::alive($who->{pid}, $who->{start}) ? 1 : 0;
}

# When the prompt that names this operation went into the session, as its transcript row says in ms (1: it
# is there without a time), or 0: it is not in it.
sub _found {
    my ($sid, $id) = @_;
    my $p = eval { gsd::transcript_path($sid) } // return 0;
    my $t = util::read_tail($p, 8_000_000) // return 0;
    return 0 unless $t =~ /^(\{[^\n]*"type":"user"[^\n]*\Q[$id]\E[^\n]*)/m;
    my $at = $1 =~ /"timestamp":"([^"]{1,40})"/ ? util::parse_iso($1) : undef;
    return defined $at ? int($at * 1000) : 1;
}

# ---------------------------------------------------------------- the rules (a copy: harness.test.ts)

# apply(record, verb, o) -> {r => ...}, the record changed in place. o: load, pid, start (who asks),
# now, max (continues an hour), rnd (8 hex), alive (who -> 1), found (id -> when it went in, or 0), and the verb's own.
sub apply {
    my ($r, $verb, $o) = @_;
    my $me = { load => $o->{load}, pid => $o->{pid}, start => $o->{start} };
    my $now = $o->{now};
    @{ $r->{sends} } = grep { $_->{open} || $now - $_->{at} < $DAY + $HOUR } @{ $r->{sends} };
    recover($r, $o);
    my $op = $r->{op};
    my $mine = $r->{owner} && $r->{owner}{load} eq $me->{load} ? 1 : 0;
    # `by`: an operation this very call may finish
    my $by = $op && $op->{by} && $op->{by}{load} eq $me->{load} && defined $o->{id} && $op->{id} eq $o->{id} ? 1 : 0;

    if ($verb eq 'interrupt') {
        my $how = $o->{how};
        delete $r->{open}{ $me->{load} } if $how eq 'clear' || $how eq 'exit';
        my $end = ($how eq 'clear' || $how eq 'exit') && ($mine || !$r->{owner}) ? 1 : 0;
        # a load that does not hold the record any more just goes
        return { r => 'other' } if $how eq 'exit' && !$end;
        $r->{gen}++;
        # Told late (the helper gave no answer before), it may come after what a person did later in another
        # load: that is over this load's work too.
        my $late = $r->{acted} > $o->{at} ? 1 : 0;
        $r->{acted} = $o->{at} unless $late;
        cancel($r);
        if ($end) { @$r{qw(owner halt nonok refills noted)} = (undef, undef, 0, [], 0) }
        elsif ($r->{halt}) { $r->{halt}{held} = 1 }
        $r->{owner} = $me if $how eq 'message' && $o->{own};
        return { r => $late ? 'late' : 'ok' };
    }
    if ($verb eq 'lift') {
        return { r => 'none' } unless $r->{halt};
        @$r{qw(nonok refills)} = (0, []);
        cancel($r);
        @$r{qw(halt floor owner)} = (undef, $now, $me);
        return { r => 'ok' };
    }
    if ($verb eq 'adopt') {
        if ($o->{import} && !$r->{rev}) {
            push @{ $r->{sends} }, map { { id => "old-$_", kind => 'continue', at => 0 + $_, day => 0, open => 0 } } @{ $o->{import}{stamps} || [] };
            my $h = $o->{import}{halt};
            pause($r, $h, $o) if $h;
        }
        my $was = $r->{owner};
        my $reload = $was && same($was, $me) ? 1 : 0;
        return { r => 'other' } if $was && !$mine && !$reload && !$o->{take} && $o->{alive}->($was);
        # What was open in this process under an earlier load still is.
        my %kept;
        for my $l (keys %{ $r->{open} }) {
            my $x = $r->{open}{$l};
            next unless same($x, $me);
            $kept{turn} ||= $x->{turn};
            $kept{dialogs}{$_} = 1 for @{ $x->{dialogs} };
            delete $r->{open}{$l} if $l ne $me->{load};
        }
        my $open = { turn => $kept{turn} ? 1 : 0, dialogs => [sort keys %{ $kept{dialogs} || {} }] };
        opened($r, $me, $open, $now);
        return { r => 'mine', open => $open } if $mine;
        $r->{owner} = $me if $op || $r->{halt};
        if ($op && !$reload && $o->{take} && $op->{state} eq 'pending' && $now - ($op->{due} > $op->{seen} ? $op->{due} : $op->{seen}) > $OLD
            && !($was && $o->{alive}->($was))) {
            $r->{op} = undef;
            ended($r) if $r->{halt};
            return { r => 'old' };
        }
        return { r => 'ok', open => $open };
    }
    if ($verb eq 'turn') {
        # A main turn that is no automatic one's starts: a waiting continue gives way to it.
        $r->{owner} = $me if $op || $r->{halt};
        if ($op && $op->{state} ne 'sending') {
            if ($op->{kind} ne 'resume') { $r->{op} = undef }
            else { waiting($op) }
        }
        opened($r, $me, $o->{open}, $now);
        return { r => 'ok' };
    }
    if ($verb eq 'open') {
        opened($r, $me, $o->{open}, $now);
        $op->{left} = $o->{left} if $op && $mine && exists $o->{left};
        return { r => 'ok' };
    }
    if ($verb eq 'seen') {
        return { r => 'stale' } unless $mine && $op && $op->{id} eq $o->{id};
        $op->{seen} = $now;
        return { r => 'ok' };
    }
    if ($verb eq 'compacted') {
        # The compaction this continue follows has ended (the PostCompact hook, postcompact.pm): the load
        # that asked for it may not see that, and `pend` gave it a time of ten minutes for that case.
        return { r => 'stale' } unless $op && $op->{id} eq $o->{id} && $op->{state} eq 'pending';
        @$op{qw(due seen)} = ($now, $now) if $op->{due} > $now;
        return { r => 'ok' };
    }
    if ($verb eq 'settle') {
        # Nothing is left to do: what waited is over, and its pause with it.
        return { r => 'stale' } unless $mine && $op && $op->{id} eq $o->{id} && $op->{state} eq 'pending';
        $r->{op} = undef;
        ended($r) if $op->{kind} eq 'resume';
        return { r => 'ok' };
    }
    if ($verb eq 'pend') {
        return { r => 'stale' } if $o->{gen} != $r->{gen};
        return { r => 'halted' } if $r->{halt};
        # One that waits already is not given up for a compaction that may still fail.
        return { r => 'taken' } if $op && ($op->{state} ne 'pending' || !$mine || ($o->{early} && $op->{id} ne $o->{id}));
        # A full hour is the same pause however it is found: a dialog open just now does not get around it.
        # (`early`: before its compaction, in case this load does not see the end of it. The hour is asked after.)
        return pause($r, { reason => 'cap', left => $o->{left} }, $o) if !$o->{early} && room($r, $now, $o->{max}) > $now;
        $r->{op} = newop($r, $o, kind => $o->{kind}, id => $o->{id}, after => $o->{after}, due => $o->{due});
        $r->{owner} = $me;
        opened($r, $me, $o->{open}, $now);
        return { r => 'ok' };
    }
    if ($verb eq 'reserve') {
        return { r => 'stale' } if $o->{gen} != $r->{gen};
        return { r => 'taken' } if grep { $_->{id} eq $o->{id} } @{ $r->{sends} };
        my $same = $op && $op->{id} eq $o->{id} ? 1 : 0;
        return { r => 'taken' } if $op && $op->{state} ne 'pending' && !($by && $op->{state} eq 'reserved');
        return { r => 'stale' } if $same ? !$mine : $o->{kind} eq 'resume';
        return { r => 'halted' } if $r->{halt} && !($same && $op->{kind} eq 'resume');
        return { r => 'taken' } if $op && !$same && !$mine;
        if ($same && defined $op->{of} && $o->{found}->($op->{of})) {
            # The try before this one went out after all, as when a menu had held it: no second one.
            $r->{op} = undef;
            ended($r) if $op->{kind} eq 'resume';
            return { r => 'taken' };
        }
        $op = newop($r, $o, kind => $o->{kind}, id => $o->{id}, after => $o->{after}, due => $now) unless $same;
        waiting($op);
        # Asked for before its time (`early`): it is due now, for another load that takes over too.
        $op->{due} = $now if $op->{due} > $now;
        my $day = $op->{retry} || $op->{kind} eq 'resume' ? 1 : 0;
        if ($day && days($r, $now) >= @WAITS) {
            $r->{op} = undef;
            $r->{halt}{spent} = 1 if $r->{halt};
            return { r => 'spent' };
        }
        my $room = room($r, $now, $o->{max});
        if ($room > $now) {
            # A digest is no work: it is not asked again, so it starts no pause either.
            return { r => 'cap', due => $room } if $op->{kind} eq 'digest';
            if ($day) {
                @$op{qw(due seen)} = ($room, $room);
                return { r => 'cap', due => $room };
            }
            return pause($r, { reason => 'cap', left => $op->{left} }, $o);
        }
        @$r{qw(op owner)} = ($op, $me);
        return { r => 'open' } if elsewhere($r, $o);
        @$op{qw(state token by at)} = ('reserved', $o->{rnd}, $me, $now);
        return { r => 'ok', token => $o->{rnd} };
    }
    if ($verb eq 'authorise') {
        if ($o->{kind} eq 'handoff') {
            return { r => 'stale' } if $o->{gen} != $r->{gen};
            return { r => 'taken' } if ($op && $op->{state} ne 'pending') || grep { $_->{id} eq $o->{id} } @{ $r->{sends} };
            return { r => 'open' } if elsewhere($r, $o);
            push @{ $r->{sends} }, { id => $o->{id}, kind => 'handoff', at => $now, day => 0, open => 0 };
            return { r => 'ok' };
        }
        return { r => 'stale' } unless $by && $mine && $op->{state} eq 'reserved' && $op->{token} eq $o->{token}
            && $op->{gen} == $r->{gen} && $o->{gen} == $r->{gen};
        if (elsewhere($r, $o)) {
            waiting($op);
            return { r => 'open' };
        }
        @$op{qw(state at)} = ('sending', $now);
        return { r => 'ok' };
    }
    if ($verb eq 'sent') {
        if ($by && $op->{state} eq 'sending' && $op->{token} eq $o->{token}) {
            finish($r, $o, $o->{at}, $o->{failed} ? 1 : 0);
            return { r => 'ok' };
        }
        for my $s (grep { $_->{open} && $_->{id} eq $o->{id} } @{ $r->{sends} }) {
            @$s{qw(at open)} = ($o->{at}, 0);
            delete $s->{by};
            return { r => 'ok' };
        }
        return { r => 'stale' };
    }
    if ($verb eq 'unsent') {
        if ($by && $op->{state} ne 'pending' && $op->{token} eq $o->{token}) {
            # The load that took the session over meanwhile still sends it.
            if ($o->{drop} && $mine && $op->{kind} ne 'resume') { $r->{op} = undef }
            else { waiting($op) }
            return { r => 'ok' };
        }
        my $n = @{ $r->{sends} };
        @{ $r->{sends} } = grep { !($_->{open} && $_->{id} eq $o->{id}) } @{ $r->{sends} };
        return { r => $n > @{ $r->{sends} } ? 'ok' : 'stale' };
    }
    if ($verb eq 'pause') { return pause($r, $o, $o) }
    if ($verb eq 'cycle') {
        # The one last cycle of a pause: its handoff turn, and the compaction after it.
        return { r => 'none' } unless $r->{halt};
        return { r => 'used' } if $r->{halt}{cycle};
        $r->{halt}{cycle} = 1;
        return { r => 'ok' };
    }
    if ($verb eq 'evidence') {
        my $f = $r->{refills};
        $f->[-1]{turns} += $o->{turns} if @$f && !defined $f->[-1]{refilled} && $o->{turns};
        $r->{noted} = $o->{noted} if defined $o->{noted};
        if (defined $o->{verdict}) {
            $r->{nonok} = $o->{verdict} ? 0 : $r->{nonok} + 1;
            return pause($r, { reason => '2-nonok', gen => $o->{gen} }, $o) if $r->{nonok} >= 2;
        }
        if ($o->{compacted}) {
            push @$f, { turns => 0, refilled => undef };
            shift @$f while @$f > 2;
        }
        if (defined $o->{target}) {
            my $last = $f->[-1];
            if ($last && !defined $last->{refilled}) {
                if ($last->{turns} >= 3) { $last->{refilled} = 0 }
                elsif ($last->{turns} >= 1 && $o->{target}) { $last->{refilled} = 1 }
            }
            return pause($r, { reason => 'thrash', gen => $o->{gen} }, $o) if looped($r) && (!$r->{halt} || $r->{halt}{reason} eq 'cap');
        }
        return { r => 'ok' };
    }
    die "usage: unknown verb $verb\n";
}

# An operation whose load is gone. One that only held a place waits again. One that was allowed to
# go out: when its prompt is in the transcript it was sent, at the time that says; else that cannot be told, and it counts
# as sent, with one more try later inside the day's budget (`reserve` looks for it once more then).
sub recover {
    my ($r, $o) = @_;
    my $gone = sub {
        my ($w) = @_;
        return 0 if !$w || $w->{load} eq $o->{load};
        return same($w, $o) || !$o->{alive}->($w) ? 1 : 0;
    };
    for my $s (grep { $_->{open} && $gone->($_->{by}) } @{ $r->{sends} }) {
        my $at = $o->{found}->($s->{id});
        $s->{at} = $at if $at > $s->{at};
        $s->{open} = 0;
        delete $s->{by};
    }
    my $op = $r->{op};
    return unless $op && $op->{state} ne 'pending' && $gone->($op->{by});
    if ($op->{state} eq 'reserved') { waiting($op) }
    elsif ($o->{max} > 0) {
        my $at = $o->{found}->($op->{id});
        finish($r, $o, $at > $op->{at} ? $at : $op->{at}, $at ? 0 : 1);
    }
}

# The operation under way went out at `at`, or (`failed`) did not get through, or nobody knows.
sub finish {
    my ($r, $o, $at, $failed) = @_;
    my $op = $r->{op};
    my $day = $op->{retry} || $op->{kind} eq 'resume' ? 1 : 0;
    push @{ $r->{sends} }, { id => $op->{id}, kind => $op->{kind}, at => $at, day => $day, open => 0 };
    $r->{op} = undef;
    if (!$failed) {
        ended($r) if $op->{kind} eq 'resume';
        return;
    }
    return if $op->{kind} eq 'digest';
    my $due = due($r, $o->{now}, $o->{max});
    if (defined $due) {
        $r->{op} = newop($r, $o, kind => $op->{kind}, after => $op->{after}, due => $due, left => $op->{left}, retry => $op->{kind} eq 'continue' ? 1 : 0, of => $op->{id});
    } elsif ($r->{halt}) { $r->{halt}{spent} = 1 }
}

# A person acted: what waits is over. What was allowed to go out already may still have gone.
sub cancel {
    my ($r) = @_;
    my $op = $r->{op} // return;
    if ($op->{state} eq 'sending') {
        push @{ $r->{sends} }, { id => $op->{id}, kind => $op->{kind}, at => $op->{at}, day => $op->{retry} || $op->{kind} eq 'resume' ? 1 : 0, open => 1, by => $op->{by} };
    }
    $r->{op} = undef;
}

# The pause starts, or a graver reason takes over one for the hour's cap, which keeps its time.
sub pause {
    my ($r, $a, $o) = @_;
    my $h = $r->{halt};
    if ($h) {
        return { r => 'on' } if $a->{reason} eq 'cap' || $h->{reason} ne 'cap';
        $h->{reason} = $a->{reason};
        return { r => 'graver' };
    }
    cancel($r);
    # A person acted since the work began that led here: the pause is on, and nothing resumes over them.
    # So it is where this load sends nothing by itself (max 0).
    my $held = $o->{max} <= 0 || (defined $a->{gen} && $a->{gen} != $r->{gen}) ? 1 : 0;
    my $due = due($r, $o->{now}, $o->{max});
    $r->{halt} = { reason => $a->{reason}, since => $o->{now}, spent => defined $due ? 0 : 1, held => $held, cycle => 0 };
    $r->{owner} = { load => $o->{load}, pid => $o->{pid}, start => $o->{start} };
    $r->{op} = newop($r, $o, kind => 'resume', after => 'pause', due => $due, left => $a->{left}) if defined $due && !$held;
    return { r => 'paused', due => $held ? undef : $due };
}

# A pause that ends by itself keeps its evidence, one short of the next pause.
sub ended {
    my ($r) = @_;
    $r->{halt} = undef;
    $r->{nonok} = 1 if $r->{nonok} > 1;
    @{ $r->{refills} } = ($r->{refills}[-1]) if looped($r);
}

sub looped {
    my ($r) = @_;
    my @f = @{ $r->{refills} };
    return @f >= 2 && $f[-1]{refilled} && $f[-2]{refilled} ? 1 : 0;
}

sub newop {
    my ($r, $o, %a) = @_;
    return { id => $a{id} // ($a{kind} eq 'resume' ? 'p-' : 'a-') . $o->{rnd}, kind => $a{kind}, after => $a{after}, gen => $r->{gen}, state => 'pending',
             due => $a{due}, seen => $a{due}, left => $a{left}, retry => $a{retry} ? 1 : 0, of => $a{of}, token => undef, by => undef, at => undef };
}

sub waiting { my ($op) = @_; @$op{qw(state token by at)} = ('pending', undef, undef, undef); return }

# The resumes of the last day.
sub days { my ($r, $now) = @_; return scalar grep { $_->{day} && ($_->{open} || $now - $_->{at} < $DAY) } @{ $r->{sends} } }

# How many automatic submits count toward the hour now.
sub in_hour {
    my ($r, $now) = @_;
    return scalar grep { $_->{kind} ne 'handoff' && ($_->{open} || ($_->{at} > $r->{floor} && $now - $_->{at} < $HOUR)) } @{ $r->{sends} };
}

# When the hour has room for one more: now, or when enough of its oldest have left it.
sub room {
    my ($r, $now, $max) = @_;
    my @at = sort { $a <=> $b } map { $_->{open} ? $now : $_->{at} }
        grep { $_->{kind} ne 'handoff' && ($_->{open} || ($_->{at} > $r->{floor} && $now - $_->{at} < $HOUR)) } @{ $r->{sends} };
    return $now if @at < $max;
    return ($max > 0 ? $at[@at - $max] : $now) + $HOUR;
}

# When the next resume may go out, or undef: the day's are used up.
sub due {
    my ($r, $now, $max) = @_;
    my $wait = $WAITS[days($r, $now)] // return undef;
    my $room = room($r, $now, $max);
    return $now + $wait > $room ? $now + $wait : $room;
}

# Two loads of one process: after a plugin reload only the later one runs.
sub same { my ($x, $y) = @_; return $x->{pid} ne '' && $x->{pid} eq $y->{pid} && $x->{start} eq $y->{start} ? 1 : 0 }

sub opened {
    my ($r, $me, $x, $now) = @_;
    return unless $x;
    if ($x->{turn} || @{ $x->{dialogs} }) { $r->{open}{ $me->{load} } = { pid => $me->{pid}, start => $me->{start}, turn => $x->{turn} ? 1 : 0, dialogs => $x->{dialogs}, at => $now } }
    else { delete $r->{open}{ $me->{load} } }
}

# A turn or a dialog is open in another process on the session that still runs.
sub elsewhere {
    my ($r, $o) = @_;
    my $n = 0;
    for my $l (keys %{ $r->{open} }) {
        next if $l eq $o->{load};
        my $x = $r->{open}{$l};
        if ($o->{now} - $x->{at} < $STALE && !same($x, $o) && $o->{alive}->($x)) { $n++ }
        else { delete $r->{open}{$l} }
    }
    return $n;
}

1;
