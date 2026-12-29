package autorec;
# lib/autorec.pm: the one record of a session's automatic work, <watch>/<sid>/auto.json (`auto <verb>`).
# Every load and process on the session changes it only here, under one lock. The mod reads the file,
# never writes it (hooks/lib/record.ts); its unit tests run a copy of apply() (harness.test.ts), held to
# this one by recorded replies.
#
# One process acts for a session: the one the person used last (`actor`: they wrote, pressed Esc,
# answered a dialog, or opened the session there while no turn ran in the one before). Only its newest load may ask for a step of the work;
# every other process and an older load get `other`. A person's act in another process makes that one
# the actor and raises the generation: a message, Esc or an answer voids what waited, while opening the
# session there takes it along. One operation id goes out once at most.
#
# The record (times in ms; flags 0 or 1):
#   v, rev    the form, and a count of the writes
#   gen       raised by a person's message and Esc and by a change of the actor: work due before it is void
#   acted     when the person last wrote or pressed Esc: a load that could not read the record at its turn's start asks by it
#   actor     {load, pid, start, born}: the acting process and its newest load (born: when that load began)
#   procs     [{load, pid, start, born, at, opened, turn, dialogs, draft}] the processes on the session (at: when the person last
#             opened it there, wrote, pressed Esc or answered; opened: `open` said so), and what a person has open in each: a turn of theirs, question and permission dialogs (the
#             agents' too), text in the prompt box. While another process has any, nothing goes out
#   op        the one automatic submit that waits or goes out: {id, kind, after, gen, state, due, seen,
#             left, retry, of, early, asks, token, by, at}. kind: continue, digest or resume (a pause's
#             end). state: pending -> reserved (a place in the hour is held) -> sending (handed to Claude
#             Code; `sends` has it, and what became of it is not known yet). seen: its load last looked at it and could
#             not send. left: why it would send nothing. retry: a continue that did not get through,
#             asked once more. of: the id of the try before this one. early: it stands in for work a
#             reload might lose, and gives way to the load's own next step. asks: the turn before it asked the person
#   turn      {kind, why, calls, note, id, led, queued} of the acting process's running turn: kind continue, handoff (why:
#             its reason), person or other; calls: 4 once it made that many tool calls, 1 once a person's
#             made its first, else null; note:
#             it was told that the plugin goes on with the work; id: Claude Code's name of it; led: a person's
#             message joined it, or the turn that this handoff turn follows, or their Esc ended it, so the work goes on after it only
#             if it closes on the checkpoint block; queued: a prompt of theirs still waited behind it when it began, so a
#             load that comes meanwhile knows whose the next turn is
#   halt      the pause: {reason, since, spent, held, cycle}. spent: the day's resumes are used up;
#             held: nothing resumes it (a person stopped that, or led the turn before it and no background result was noted since; or automatic submits are off); cycle: its last cycle's handoff turn has run
#   nonok, refills    the evidence for the next pause
#   noted     when a background result came that a handoff turn only noted, until a turn has acted on it.
#             With nothing under way for it a continue is made, unless a person acted since (`owed`).
#   sends     {id, kind, at, day, open, why, led} of the last day (why: a handoff turn's reason; led: the person led the turn that one follows), booked before each goes out; the time is set
#             right once it is known. open: what became of it is not known yet, so it counts until it is. day: counts toward
#             the day's resumes. kind handoff counts toward nothing here.
#   floor     a person's message in a pause clears the hour's count: sends up to here do not count
#   lost      when a record that could not be read was put aside (auto.json.bad): the hour counts as full
#             for one hour from then, and the day for one day
use strict;
use warnings;
use utf8;
use Fcntl qw(O_RDWR O_CREAT LOCK_EX LOCK_NB);

our $V = 2;
our $HOUR = 3_600_000;
our $DAY = 24 * $HOUR;
# The wait before each resume, by the resumes of the last day: as many a day as the list is long.
our @WAITS = (900_000, $HOUR, 4 * $HOUR);
# Work this far past its last look, of a process that is gone: a person opened an old session.
our $OLD = $HOUR;
# How long what stands in for lost work waits (`early`): the load's own next steps come first.
our $EARLY = 600_000;
# The processes kept, the newest first.
our $PROCS = 12;

sub fresh {
    return { v => $V, rev => 0, gen => 0, acted => 0, actor => undef, procs => [], op => undef, turn => undef, halt => undef, nonok => 0, refills => [],
             noted => 0, sends => [], floor => 0, lost => 0 };
}

# ---------------------------------------------------------------- the file

sub path { my ($dir, $sid) = @_; return "$dir/$sid/auto.json" }

# parse(text) -> the record, or undef: cut, of another version, or not of the form apply() needs.
sub parse {
    my ($raw) = @_;
    my $r = eval { jsonc::decode($raw) };
    return undef unless ref $r eq 'HASH' && defined $r->{v} && !ref $r->{v} && $r->{v} eq $V;
    for my $k (qw(rev gen acted nonok noted floor lost)) { return undef unless defined $r->{$k} && !ref $r->{$k} && $r->{$k} =~ /\A[0-9]+\z/ }
    for my $k (qw(sends procs refills)) { return undef if ref $r->{$k} ne 'ARRAY' || grep { ref $_ ne 'HASH' } @{ $r->{$k} } }
    for my $k (qw(actor op turn halt)) { return undef if !exists $r->{$k} || (defined $r->{$k} && ref $r->{$k} ne 'HASH') }
    return undef if grep { ref $_->{dialogs} ne 'ARRAY' } @{ $r->{procs} };
    return undef if $r->{op} && (($r->{op}{state} // '') !~ /\A(?:pending|reserved|sending)\z/ || ($r->{op}{kind} // '') !~ /\A(?:continue|digest|resume)\z/);
    return $r;
}

# load(path) -> (the record, 1 when it stands in for one that cannot be used)
sub load {
    my ($path, $now) = @_;
    my $raw = util::read_file($path);
    return (fresh(), 0) if !defined $raw && !-e $path;
    my $r = defined $raw ? parse($raw) : undef;
    return ($r, 0) if $r;
    # Above every count and generation a load may hold. What waited in it is not known: as after a
    # background result that was only noted, one continue comes once the hour has room (`owed`).
    my $n = int($now / 1000);
    my $j = eval { jsonc::decode($raw // '') };
    my $idle = ref $j eq 'HASH' && !$j->{op} && !$j->{halt} && !$j->{noted} ? 1 : 0;
    return ({ %{ fresh() }, rev => $n, gen => $n, lost => $now, noted => $idle ? 0 : $now }, 1);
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
# the reason of a pause this step started or changed, `lifted`: of one it ended, `lost`: the record is a new one
sub run {
    my ($dir, $sid, $verb, $o) = @_;
    my $path = path($dir, $sid);
    return locked("$dir/$sid/auto.lock", $sid, sub {
        my ($rec, $lost) = load($path, $o->{now});
        my $before = jsonc::encode_bytes($rec);
        my $reply = step($rec, $verb, { %$o, alive => \&_alive, found => sub { _found($sid, $_[0]) } });
        if ($lost || jsonc::encode_bytes($rec) ne $before) {
            rename $path, "$path.bad" if $lost;
            $rec->{rev}++;
            # A person's prompt waits for `interrupt`: the others clean up.
            _sweep("$dir/$sid") if $verb ne 'interrupt';
            util::write_atomic($path, jsonc::encode_bytes($rec) . "\n", 0600);
        }
        return { %$reply, ($lost ? (lost => 1) : ()), rec => $rec };
    });
}

# What a write that was cut off left behind (util::write_atomic's names), more than a minute old.
sub _sweep {
    my ($dir) = @_;
    for my $f (grep { /\Aauto\.json\.tmp/ } util::list_dir($dir)) {
        my $m = (stat "$dir/$f")[9];
        unlink "$dir/$f" if defined $m && time - $m > 60;
    }
    return;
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

# apply(record, verb, o) -> {r => ...}, the record changed in place. o: load, pid, start, born (who asks),
# now, max (continues an hour), rnd (8 hex), alive (who -> 1), found (id -> when it went in, or 0), and the verb's own.
sub apply {
    my ($r, $verb, $o) = @_;
    my $now = $o->{now};
    my $me = { load => $o->{load}, pid => $o->{pid}, start => $o->{start}, born => $o->{born} };
    if ($verb eq 'compacted') {
        # The compaction this continue follows has ended (the PostCompact hook, postcompact.pm): the load
        # that asked for it may not see that, nor what its summary leaves to do (`finished`, `free`, `user`).
        my $op = $r->{op};
        return { r => 'stale' } unless $op && $op->{id} eq $o->{id} && $op->{state} eq 'pending';
        @$op{qw(due seen)} = ($now, $now) if $op->{due} > $now;
        $op->{early} = 0;
        $op->{left} = $o->{finished} ? 'finished' : ($op->{asks} == 1 || ($op->{asks} == 2 && $o->{user})) && !$o->{free} ? 'asks-user' : undef;
        return { r => 'ok' };
    }
    @{ $r->{sends} } = grep { $_->{open} || $now - $_->{at} < $DAY + $HOUR } @{ $r->{sends} };
    my $p = seat($r, $me, $now, $verb eq 'interrupt' && $o->{how} =~ /clear|exit/);
    # The actor is this process, and this its newest load.
    my $mine = $p && $r->{actor} && same($r->{actor}, $me) ? 1 : 0;
    $r->{actor} = $me if $mine;
    if ($verb eq 'interrupt') { return interrupt($r, $o, $me, $p, $mine) }
    if ($verb eq 'sent') {
        # What became of one that was handed over: it went in at `at`; Claude Code said no (`refused`; `drop`:
        # and a person or a turn came first); or its answer was an error and nobody knows (`unsure`).
        my ($s) = grep { $_->{open} && $_->{id} eq $o->{id} } @{ $r->{sends} };
        return { r => 'stale' } unless $s;
        if ($o->{unsure}) { $s->{by}{load} = '' }
        else { settled($r, $o, $s, $o->{at}, $o->{refused} ? 1 : 0) }
        return { r => 'ok' };
    }
    return { r => 'other' } unless $p;
    # Who is gone has nothing open any more.
    @{ $r->{procs} } = grep { same($_, $me) || $o->{alive}->($_) } @{ $r->{procs} };
    if ($verb eq 'open') { return opened($r, $o, $me, $p, $mine) }
    my %more = $mine ? recover($r, $o) : ();
    owed($r, $o) if $mine && $r->{lost} == $now;
    if ($verb eq 'there') {
        there($p, $o->{there});
        my $late = $o->{answered} && late($r, $me, $o->{answered});
        used($p, $o->{answered}) if $o->{answered};
        if ($o->{answered} && !$mine && !$late) {
            # A turn that runs where the person was before has the result in view.
            $r->{noted} = 0 if $r->{turn} && $r->{turn}{kind} ne 'handoff' && $o->{alive}->($r->{actor});
            takes($r, $me, 1);
            runs($r) if $o->{runs};
            return { r => 'took' };
        }
        $r->{op}{left} = $o->{left} if $mine && $r->{op} && exists $o->{left};
        return { r => $mine ? 'ok' : 'other' };
    }
    if ($verb eq 'done') {
        # The main turn ended. What it was told of, or left undone by a handoff turn, is written down in the
        # same step, so no reload from here on loses it. (Without `there` the load does not know yet what else is open.)
        $p->{turn} = 0;
        there($p, $o->{there});
        return { r => 'other' } unless $mine;
        my $t = $r->{turn};
        $r->{turn} = undef;
        my $handoff = $t && $t->{kind} eq 'handoff' ? 1 : 0;
        $r->{noted} = 0 if $o->{answer} && !$handoff;
        my $led = $t && $t->{led} || $o->{led} ? 1 : 0;
        if ($led && !$o->{closes} && !$r->{noted} && $r->{halt} && $r->{op} && $r->{op}{kind} eq 'resume' && $r->{op}{state} ne 'sending') {
            # The pause was told after the person's act, though it began before it: nothing resumes over them.
            cancel($r);
            $r->{halt}{held} = 1;
        }
        my $goes = $t && (($handoff && $r->{noted} > $r->{acted}) || (($t->{note} || ($handoff && ($t->{why} // '') eq 'precompact')) && (!$led || $o->{closes}))) ? 1 : 0;
        $r->{op} = newop($r, $o, kind => 'continue', id => "o-$o->{rnd}", after => 'handoff', due => $now + $EARLY, left => $o->{left}, early => 1)
            if $goes && $o->{answer} && $o->{gen} == $r->{gen} && !$r->{halt} && !$r->{op} && $o->{max} > 0;
        return { r => 'ok', turn => $t, %more };
    }
    return { r => 'other' } unless $mine;

    my $op = $r->{op};
    my $same = $op && defined $o->{id} && $op->{id} eq $o->{id} ? 1 : 0;
    # An operation this load has under way, by the token of its place.
    my $by = $same && $op->{by} && $op->{by} eq $me->{load} && defined $op->{token} && $op->{token} eq ($o->{token} // '') ? 1 : 0;

    if ($verb eq 'lift') {
        # Told late, it ends no pause that began after the message.
        return { r => 'none' } if !$r->{halt} || $r->{halt}{since} > $o->{at};
        @$r{qw(nonok refills)} = (0, []);
        cancel($r);
        @$r{qw(halt floor)} = (undef, $now);
        return { r => 'ok' };
    }
    if ($verb eq 'turn') {
        # A main turn starts; or, with `calls` or `note`, the running one made its first or fourth call or was told that the work goes on.
        if (defined $o->{calls} || $o->{note}) {
            runs($r);
            $r->{turn}{calls} = $o->{calls} if defined $o->{calls};
            $r->{turn}{note} = 1 if $o->{note};
            return { r => 'ok' };
        }
        $r->{turn} = { kind => $o->{kind}, why => $o->{why}, calls => undef, note => 0, id => $o->{turn}, led => $o->{led} ? 1 : 0, queued => $o->{queued} ? 1 : 0 };
        $r->{refills}[-1]{turns}++ if @{ $r->{refills} } && !defined $r->{refills}[-1]{refilled};
        # A waiting continue gives way to any turn that is no automatic one's; a pause's end waits for its end.
        if ($op && $o->{kind} =~ /\A(?:person|other)\z/ && $op->{state} ne 'sending') {
            if ($op->{kind} ne 'resume') { $r->{op} = undef }
            else { waiting($op) }
        }
        return { r => 'ok', %more };
    }
    if ($verb eq 'seen') {
        return { r => 'stale', %more } unless $same;
        $op->{seen} = $now;
        return { r => 'ok', %more };
    }
    if ($verb eq 'settle') {
        # Nothing is left to do: what waited is over, and its pause with it. `early`: whatever stands in for lost work.
        return { r => 'stale' } unless $op && $op->{state} eq 'pending' && ($same || ($o->{early} && $op->{early}));
        $r->{op} = undef;
        ended($r) if $op->{kind} eq 'resume';
        return { r => 'ok' };
    }
    if ($verb eq 'pend') {
        return { r => 'stale' } if $o->{gen} != $r->{gen};
        return { r => 'halted' } if $r->{halt};
        # One that waits already is not given up for a compaction that may still fail.
        return { r => 'taken' } if $op && ($op->{state} ne 'pending' || ($o->{early} && !$op->{early} && !$same)) || booked($r, $o->{id});
        # A full hour is the same pause however it is found: a dialog open just now does not get around it.
        # (`early`: before its compaction, in case this load does not see the end of it. The hour is asked after.)
        return pause($r, { reason => 'cap', left => $o->{left} }, $o) if !$o->{early} && !lost_hour($r, $now) && room($r, $now, $o->{max}) > $now;
        $r->{op} = newop($r, $o, map { $_ => $o->{$_} } qw(kind id after due left early asks));
        return { r => 'ok' };
    }
    if ($verb eq 'reserve') {
        return { r => 'stale', %more } if $o->{gen} != $r->{gen};
        return { r => 'taken', %more } if booked($r, $o->{id}) || ($op && $op->{state} ne 'pending' && !($same && $op->{state} eq 'reserved'));
        return { r => 'stale' } if !$same && $o->{kind} eq 'resume';
        return { r => 'halted' } if $r->{halt} && !($same && $op->{kind} eq 'resume');
        if ($same && defined $op->{of} && $o->{found}->($op->{of})) {
            # The try before this one went out after all: no second one.
            $r->{op} = undef;
            ended($r) if $op->{kind} eq 'resume';
            return { r => 'taken' };
        }
        $op = newop($r, $o, kind => $o->{kind}, id => $o->{id}, after => $o->{after}, due => $now) unless $same;
        waiting($op);
        # Asked for before its time (`early`): it is due now, for a load that takes over too.
        $op->{due} = $now if $op->{due} > $now;
        my $day = $op->{retry} || $op->{kind} eq 'resume' ? 1 : 0;
        if ($day && days($r, $now) >= @WAITS) {
            my $later = due($r, $now, $o->{max});
            if (defined $later) {
                @$op{qw(due seen)} = ($later, $later);
                return { r => 'cap', due => $later };
            }
            $r->{op} = undef;
            $r->{halt}{spent} = 1 if $r->{halt};
            return { r => 'spent' };
        }
        my $room = room($r, $now, $o->{max});
        if ($room > $now) {
            # A digest is no work: it is not asked again, so it starts no pause either.
            return { r => 'cap', due => $room } if $op->{kind} eq 'digest';
            if ($day || lost_hour($r, $now)) {
                $r->{op} = $op;
                @$op{qw(due seen)} = ($room, $room);
                return { r => 'cap', due => $room };
            }
            return pause($r, { reason => 'cap', left => $op->{left} }, $o);
        }
        $r->{op} = $op;
        return { r => 'open' } if elsewhere($r, $me) || held($r);
        @$op{qw(state token by at)} = ('reserved', $o->{rnd}, $me->{load}, $now);
        return { r => 'ok', token => $o->{rnd} };
    }
    if ($verb eq 'authorise') {
        if ($o->{kind} eq 'handoff') {
            return { r => 'stale' } if $o->{gen} != $r->{gen};
            return { r => 'taken' } if ($op && $op->{state} ne 'pending') || booked($r, $o->{id});
            return { r => 'open' } if elsewhere($r, $me) || held($r);
            push @{ $r->{sends} }, { id => $o->{id}, kind => 'handoff', at => $now, day => 0, open => 1, by => { %$me }, why => $o->{why}, led => $o->{led} ? 1 : 0 };
            return { r => 'ok' };
        }
        return { r => 'stale' } unless $by && $op->{state} eq 'reserved' && $op->{gen} == $r->{gen} && $o->{gen} == $r->{gen};
        if (elsewhere($r, $me)) {
            waiting($op);
            return { r => 'open' };
        }
        @$op{qw(state at)} = ('sending', $now);
        push @{ $r->{sends} }, { id => $op->{id}, kind => $op->{kind}, at => $now, day => $op->{retry} || $op->{kind} eq 'resume' ? 1 : 0, open => 1, by => { %$me } };
        return { r => 'ok' };
    }
    if ($verb eq 'unsent') {
        # This load's own last look said no, so nothing was handed over: the place is free again.
        return { r => 'stale' } unless $by && $op->{state} ne 'pending';
        @{ $r->{sends} } = grep { !($_->{open} && $_->{id} eq $o->{id}) } @{ $r->{sends} };
        if ($o->{drop} && $op->{kind} ne 'resume') { $r->{op} = undef }
        else { waiting($op) }
        return { r => 'ok' };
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
        if ($o->{noted}) {
            $r->{noted} = $now unless $r->{noted};
            my $h = $r->{halt};
            if ($h && $h->{held} && !$h->{spent} && !$r->{op} && $h->{since} > $r->{acted} && $o->{max} > 0) {
                # The pause had no resume since the person led the turn before it, but this is work all the same.
                $h->{held} = 0;
                $r->{op} = newop($r, $o, kind => 'resume', after => 'pause', due => due($r, $now, $o->{max}));
            }
        }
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

# The entry of the process that asks, of its newest load; none for an older load of it that comes back.
# The first process of a new record acts for the session.
sub seat {
    my ($r, $me, $now, $leaves) = @_;
    my ($p) = grep { same($_, $me) } @{ $r->{procs} };
    if ($p) {
        return undef if $p->{load} ne $me->{load} && $me->{born} < $p->{born};
        @$p{qw(load pid start born)} = @$me{qw(load pid start born)};
        return $p;
    }
    return undef if $leaves;
    $p = { %$me, at => 0, opened => 0, turn => 0, dialogs => [], draft => 0 };
    unshift @{ $r->{procs} }, $p;
    splice @{ $r->{procs} }, $PROCS if @{ $r->{procs} } > $PROCS;
    # (So does the first to ask after a record was lost.)
    $r->{actor} = $me if !$r->{actor} && (!$r->{rev} || $r->{lost} == $now);
    return $p;
}

# A person's message, Esc, or the end of the conversation in this process.
sub interrupt {
    my ($r, $o, $me, $p, $mine) = @_;
    if ($o->{how} eq 'clear' || $o->{how} eq 'exit') {
        @{ $r->{procs} } = grep { !same($_, $me) } @{ $r->{procs} };
        # Another process's work is not over, nor that of a newer load of this one.
        return { r => 'other' } unless $r->{actor} && same($r->{actor}, $me) && $me->{born} >= $r->{actor}{born};
        $r->{gen}++;
        cancel($r);
        @$r{qw(actor turn halt nonok refills noted)} = (undef, undef, undef, 0, [], 0);
        return { r => 'ok' };
    }
    # Told late (the helper gave no answer before), after what a person did later in another process.
    if ($r->{acted} > $o->{at} && !$mine) {
        $p->{turn} = 1 if $p && $o->{how} eq 'message';
        return { r => 'late' };
    }
    $r->{acted} = $o->{at} if $r->{acted} < $o->{at};
    $r->{gen}++;
    cancel($r);
    $r->{halt}{held} = 1 if $r->{halt};
    my $late = late($r, $me, $o->{at});
    if ($p) {
        @$p{qw(turn draft)} = ($o->{how} eq 'message' ? 1 : 0, $o->{how} eq 'message' ? 0 : $p->{draft});
        used($p, $o->{at});
        # They opened the session elsewhere since: what waited is void all the same, but that place acts.
        return { r => 'late' } if $late;
        $r->{turn} = undef unless $mine;
        # Their Esc ends the running turn: should a reload come before its end is told, nothing goes on after it.
        $r->{turn}{led} = 1 if $r->{turn} && $o->{how} eq 'esc';
        if ($o->{runs}) {
            # It joined the running turn: they lead it from here on.
            runs($r)->{led} = 1;
            $r->{turn}{kind} = 'person' if $r->{turn}{kind} eq 'handoff';
        }
        $r->{actor} = $me;
    }
    return { r => 'ok' };
}

# A main turn runs in the acting process, whatever the record knew of it.
sub runs { my ($r) = @_; return $r->{turn} //= { kind => 'other', why => undef, calls => undef, note => 0, id => undef, led => 0, queued => 0 } }

# A load begins. A process that said so before had its plugin reloaded: it is told what is open there. Any
# other one is where the person opened the session: it acts from now on, and what waits goes along; but while a
# turn runs in the process that acts, or a handoff prompt waits there, that one goes on acting, until the person does something here.
sub opened {
    my ($r, $o, $me, $p, $mine) = @_;
    my $now = $o->{now};
    if ($o->{import} && !@{ $r->{sends} } && !$r->{halt} && $mine) {
        push @{ $r->{sends} }, map { { id => "old-$_", kind => 'continue', at => 0 + $_, day => 0, open => 0 } } @{ $o->{import}{stamps} || [] };
        pause($r, $o->{import}{halt}, $o) if $o->{import}{halt};
    }
    if ($p->{opened}) {
        my $is = { turn => $p->{turn}, dialogs => $p->{dialogs}, draft => $p->{draft} };
        return { r => 'other', there => $is } unless $mine;
        my %more = recover($r, $o);
        owed($r, $o);
        return { r => 'mine', there => $is, turn => $r->{turn}, %more };
    }
    $p->{opened} = 1;
    my $late = late($r, $me, $o->{at});
    used($p, $o->{at});
    # Told late, after what the person did in the process that acts.
    return { r => 'other' } if $late;
    my $lives = $r->{actor} && !$mine && $o->{alive}->($r->{actor}) ? 1 : 0;
    # A handoff prompt that Claude Code still holds there (a menu is open) is the turn that comes next.
    return { r => 'other' } if $lives && ($r->{turn} || grep { $_->{open} && $_->{kind} eq 'handoff' && $_->{by}{load} ne '' && same($_->{by}, $r->{actor}) } @{ $r->{sends} });
    takes($r, $me, 0) unless $mine;
    my %more = recover($r, $o);
    my $op = $r->{op};
    if (!$mine && !$lives) {
        # The session was closed: what is long past there does not start by itself now.
        $r->{noted} = 0 if $now - $r->{noted} > $OLD;
        if ($op && $op->{state} eq 'pending' && $now - ($op->{due} > $op->{seen} ? $op->{due} : $op->{seen}) > $OLD) {
            $r->{op} = undef;
            ended($r) if $r->{halt};
            return { r => 'old', %more };
        }
    }
    owed($r, $o);
    return { r => 'ok', %more };
}

# This process acts for the session from now on. What waits goes along, but with `void` (the person
# answered a dialog here, which goes on with the work) only the pause does.
sub takes {
    my ($r, $me, $void) = @_;
    $r->{gen}++;
    @$r{qw(actor turn)} = ($me, undef);
    my $op = $r->{op} // return;
    if ($void && $op->{kind} ne 'resume') { cancel($r) }
    elsif ($op->{state} ne 'sending') {
        waiting($op);
        $op->{gen} = $r->{gen};
    }
    return;
}

# A background result that no turn has acted on, and nothing under way for it: a continue.
sub owed {
    my ($r, $o) = @_;
    return if !$r->{noted} || $r->{noted} <= $r->{acted} || $r->{op} || $r->{halt} || $r->{turn} || $o->{max} <= 0;
    $r->{op} = newop($r, $o, kind => 'continue', after => 'handoff', due => room($r, $o->{now}, $o->{max}));
    return;
}

sub there {
    my ($p, $x) = @_;
    # Told only by a load that opened the session (the record may be a new one since).
    @$p{qw(opened turn dialogs draft)} = (1, $x->{turn} ? 1 : 0, $x->{dialogs}, $x->{draft} ? 1 : 0) if $x;
    return;
}

# The person used this process at that time; and whether they used the acting one, which is another, after it.
sub used { my ($p, $at) = @_; $p->{at} = $at if $p->{at} < $at; return }

sub late {
    my ($r, $me, $at) = @_;
    return scalar grep { $r->{actor} && same($_, $r->{actor}) && !same($_, $me) && $_->{at} > $at } @{ $r->{procs} };
}

sub booked { my ($r, $id) = @_; return scalar grep { $_->{id} eq $id } @{ $r->{sends} } }

# What was handed to Claude Code, and what became of it was not said: its prompt is in the
# transcript, so it went in, at the time that says; or the process that took it is gone and it never will.
# While that process lives it may still hold the prompt: nothing changes. (One with no name counts as
# gone after a day.) A place of an earlier load is free again.
sub recover {
    my ($r, $o) = @_;
    my (@in, @digest);
    for my $s (grep { $_->{open} && $_->{by}{load} ne $o->{load} } @{ $r->{sends} }) {
        my $at = $o->{found}->($s->{id});
        next if !$at && ($s->{by}{pid} eq '' ? $o->{now} - $s->{at} < $DAY : same($s->{by}, $o) || $o->{alive}->($s->{by}));
        my $op = $r->{op};
        push @in, { id => $s->{id}, kind => $s->{kind}, after => $op && $op->{id} eq $s->{id} ? $op->{after} : undef } if $at;
        push @digest, $s->{id} if !$at && $s->{kind} eq 'digest';
        settled($r, $o, $s, $at > $s->{at} ? $at : $s->{at}, $at ? 0 : 1);
    }
    my $op = $r->{op};
    if ($op && $op->{kind} eq 'digest' && $op->{state} ne 'sending' && (!$op->{by} || $op->{by} ne $o->{load})) {
        # It is no work: its block waits for the person.
        push @digest, $op->{id};
        $r->{op} = undef;
    } elsif ($op && $op->{state} eq 'reserved' && $op->{by} ne $o->{load}) { waiting($op) }
    return ((@in ? (in => \@in) : ()), (@digest ? (digest => $digest[-1]) : ()));
}

# What became of a send is known: it went in at `at`, or it did not (`not`): a continue has one more
# try then, a pause the day's next resume, each with an id of its own.
sub settled {
    my ($r, $o, $s, $at, $not) = @_;
    @$s{qw(at open)} = ($at, 0);
    delete $s->{by};
    my $op = $r->{op};
    return unless $op && $op->{id} eq $s->{id};
    $r->{op} = undef;
    if (!$not) {
        ended($r) if $op->{kind} eq 'resume';
        return;
    }
    return if $op->{kind} eq 'digest' || $op->{retry} || ($o->{drop} && $op->{kind} ne 'resume');
    my $due = due($r, $o->{now}, $o->{max});
    if (defined $due) {
        $r->{op} = newop($r, $o, kind => $op->{kind}, after => $op->{after}, due => $due, left => $op->{left}, retry => $op->{kind} eq 'continue' ? 1 : 0, of => $op->{id});
    } elsif ($r->{halt}) { $r->{halt}{spent} = 1 }
    return;
}

# What waits is over. What was handed over already may still have gone in: it stays booked.
sub cancel { my ($r) = @_; $r->{op} = undef; return }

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
    $r->{op} = newop($r, $o, kind => 'resume', after => 'pause', due => $due, left => $a->{left}) if defined $due && !$held;
    return { r => 'paused', due => $held ? undef : $due };
}

# A pause that ends by itself keeps its evidence, one short of the next pause.
sub ended {
    my ($r) = @_;
    $r->{halt} = undef;
    $r->{nonok} = 1 if $r->{nonok} > 1;
    @{ $r->{refills} } = ($r->{refills}[-1]) if looped($r);
    return;
}

sub looped {
    my ($r) = @_;
    my @f = @{ $r->{refills} };
    return @f >= 2 && $f[-1]{refilled} && $f[-2]{refilled} ? 1 : 0;
}

sub newop {
    my ($r, $o, %a) = @_;
    return { id => $a{id} // ($a{kind} eq 'resume' ? 'p-' : 'a-') . $o->{rnd}, kind => $a{kind}, after => $a{after}, gen => $r->{gen}, state => 'pending',
             due => $a{due}, seen => $a{due}, left => $a{left}, retry => $a{retry} ? 1 : 0, of => $a{of}, early => $a{early} ? 1 : 0, asks => $a{asks} // 0,
             token => undef, by => undef, at => undef };
}

sub waiting { my ($op) = @_; @$op{qw(state token by at)} = ('pending', undef, undef, undef); return }

sub lost_hour { my ($r, $now) = @_; return $r->{lost} && $now - $r->{lost} < $HOUR && $r->{floor} < $r->{lost} ? 1 : 0 }
sub lost_day { my ($r, $now) = @_; return $r->{lost} && $now - $r->{lost} < $DAY ? 1 : 0 }

# The resumes of the last day.
sub days {
    my ($r, $now) = @_;
    return scalar @WAITS if lost_day($r, $now);
    return scalar grep { $_->{day} && ($_->{open} || $now - $_->{at} < $DAY) } @{ $r->{sends} };
}

# How many automatic submits count toward the hour now, or undef: not known (the record was lost).
sub in_hour {
    my ($r, $now) = @_;
    return undef if lost_hour($r, $now);
    return scalar grep { $_->{kind} ne 'handoff' && ($_->{open} || ($_->{at} > $r->{floor} && $now - $_->{at} < $HOUR)) } @{ $r->{sends} };
}

# When the hour has room for one more: now, or when enough of its oldest have left it.
sub room {
    my ($r, $now, $max) = @_;
    return $r->{lost} + $HOUR if lost_hour($r, $now);
    my @at = sort { $a <=> $b } map { $_->{open} ? $now : $_->{at} }
        grep { $_->{kind} ne 'handoff' && ($_->{open} || ($_->{at} > $r->{floor} && $now - $_->{at} < $HOUR)) } @{ $r->{sends} };
    return $now if @at < $max;
    return ($max > 0 ? $at[@at - $max] : $now) + $HOUR;
}

# When the next resume may go out, or undef: the day's are used up. After a lost record: a day later.
sub due {
    my ($r, $now, $max) = @_;
    my $room = room($r, $now, $max);
    if (lost_day($r, $now)) { return $r->{lost} + $DAY > $room ? $r->{lost} + $DAY : $room }
    my $wait = $WAITS[days($r, $now)] // return undef;
    return $now + $wait > $room ? $now + $wait : $room;
}

# Two loads of one process: after a plugin reload only the later one runs. A process with no name is its load.
sub same {
    my ($x, $y) = @_;
    return $x->{load} eq $y->{load} ? 1 : 0 if $x->{pid} eq '';
    return $x->{pid} eq $y->{pid} && $x->{start} eq $y->{start} ? 1 : 0;
}

# Claude Code may still hold a prompt of ours: nothing more goes out beside it, unless a person acted
# since, whose work is another one.
sub held { my ($r) = @_; return scalar grep { $_->{open} && $_->{at} > $r->{acted} } @{ $r->{sends} } }

# A person has a turn, a dialog or a draft open in another process of the session.
sub elsewhere {
    my ($r, $me) = @_;
    return scalar grep { !same($_, $me) && ($_->{turn} || $_->{draft} || @{ $_->{dialogs} }) } @{ $r->{procs} };
}

1;
