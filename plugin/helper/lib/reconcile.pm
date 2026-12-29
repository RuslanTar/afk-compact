package reconcile;
# lib/reconcile.pm: the reconciler at a main turn end (classic Stop, <= 2 s).
#   - P3 scope proof (live probe S-21): the main compact_boundary row
#     is written after PostCompact, so P3 is evaluated here. Each new main boundary row
#     is matched to the PostCompact just before it (a proven main one first); each new
#     subagent boundary row to an unmatched PostCompact before it (a proven subagent one
#     first). A stash PostCompact deferred for want of proof is then saved: main (and
#     swept) when a main row matched it and no subagent row sits beside it, sub when a
#     subagent row did, else unattributed once it is SETTLE_S old and every transcript
#     has been read to its end. Never a main-slot save or a sweep without proof.
#   - a stashed PostCompact or mod summary with no copy -> save it now, `copy_late`
#   - a non-precompute dispatch older than 10 min with no PostCompact and no
#     after-step -> `compaction_unresolved`; a precompute dispatch never followed
#     by an install -> `precompute_not_reused` (counted, never a failure)
#   - order canary C6: a boundary row with no PostCompact, or a PostCompact with no
#     PreCompact and no `precomputed` -> `order_anomaly`
#   - an undelivered main resume block -> `resume_undelivered` (an idle block still waiting on
#     disk for the next turn is not undelivered yet: step 4)
#   - a save that returned EXISTS sha-differs settles its stash once:
#     `stash_dropped` (redundant) or `stash_kept` (a redacted *.mismatch.md keep)
#   - final mode (SessionEnd, the cross-session finish): no SETTLE_S wait
#   - the stash index marker <watch>/.orphans/<sid> goes once pending/ holds no stash
#   - idle: the first native idle row after a main boundary row (prefix only) and the
#     mod record's `idle` give the rollup idle, idle_source, idle_gap_s (on the compaction_boundary
#     row, or on a rollup row written here); a disagreement -> one `idle_mismatch {nonce}`
# No rule here looks at a stash's age or file time (no age limit); SETTLE_S is the
# wait for a boundary row, measured from the PostCompact time in the stash meta.
# Every row is written once (reconcile reads the rows it wrote before).
#
# Persisted incremental state (F2-4): <watch>/<sid>/reconcile.json, written atomically,
# this session's only. It keeps the byte offset of the classic stream, the rollup file,
# the main transcript and each subagent transcript read so far, and what was read from
# them (copies, own rows, PreCompact times, rollup rows, boundary rows with the
# PostCompact each was matched to), so a Stop reads only the bytes that are new. A file
# that was replaced or shortened is read again from its start (rows dedupe by key).
use strict;
use warnings;
use utf8;

our @OWN_ROWS = qw(copy_late compaction_unresolved precompute_not_reused order_anomaly resume_undelivered idle_mismatch);
our $STATE = 'reconcile.json';
our $LOGGED;
our $READ_MAX = 32 * 1024 * 1024;   # bytes read from one file per Stop; the rest at the next
our $SETTLE_S = 10;                 # an unproven PostCompact younger than this waits
our $MAIN_WINDOW_S = 600;           # a main boundary row at most this long after its PostCompact
our $SUB_WINDOW_S = 120;            # a subagent boundary row at most this long after its PostCompact
our $TOL_S = 2;                     # subagent rows: slack around a PostCompact's time
our $BESIDE_S = 5;                  # a subagent row this far past TOL_S beside a main match: not main
our $CB_BEFORE_S = 10;              # a main boundary row's compaction rollup row: at most this long before it
our $CB_AFTER_S = 30;               # ... and at most this long after it
# 0.1.3 hook speed: a main-proven save is swept right after it (sweep::run claims swept/<id6>,
# once); with less than this left of the run's budget the save and its sweep both wait for the
# next run, so a run cut short by a slow start never claims a sweep it has no time to copy.
our $SWEEP_MIN_MS = 500;
# A main boundary row's PostCompact is one at or before the row, never after it (RR-S21-01):
# the row is written after PostCompact and the mod after-step (S-21), and the stash time
# has milliseconds, so a later PostCompact (an unproven subagent one) cannot take its place.

# ---------------------------------------------------------------- state
sub _load {
    my ($sd) = @_;
    my $raw = util::read_file("$sd/$STATE");
    my $j = defined $raw ? eval { jsonc::decode($raw) } : undef;
    $j = {} unless ref $j eq 'HASH' && ($j->{v} // 0) == 1;
    $j->{v} = 1;
    for my $k (qw(classic rolls main subs copied logged done mism fill cbn subc)) { $j->{$k} = {} unless ref $j->{$k} eq 'HASH' }
    for my $k (qw(pre rolls_l bounds sbounds)) { $j->{$k} = [] unless ref $j->{$k} eq 'ARRAY' }
    return $j;
}

sub _save {
    my ($sd, $st) = @_;
    eval { util::write_atomic("$sd/$STATE", jsonc::encode_bytes($st) . "\n", 0600) };
}

# _new_lines(path, fst [, max]) -> (\@complete_lines, read_to_end): the lines past fst->{off}
# (fst = {ino, off}, updated); a new inode or a shorter file starts again at 0.
sub _new_lines {
    my ($path, $fst, $max) = @_;
    $max //= $READ_MAX;
    return ([], 1) unless defined $path && !ref $path && $path ne '' && -f $path;
    my @s = stat(_);
    my $ino = "$s[0]:$s[1]";
    my $size = $s[7];
    if (($fst->{ino} // '') ne $ino || ($fst->{off} // 0) > $size) { $fst->{ino} = $ino; $fst->{off} = 0 }
    my $off = $fst->{off};
    return ([], 1) if $off >= $size;
    open(my $fh, '<:raw', $path) or return ([], 0);
    seek($fh, $off, 0);
    my $want = $size - $off;
    my $to_end = $want <= $max ? 1 : 0;
    $want = $max unless $to_end;
    my $buf = '';
    my $n = read($fh, $buf, $want) // 0;
    close $fh;
    my $nl = rindex($buf, "\n");
    if ($nl < 0) {
        $fst->{off} = $off + $n unless $to_end;    # one line longer than a whole read: step over it
        return ([], $to_end);
    }
    $buf = substr($buf, 0, $nl + 1);
    $fst->{off} = $off + length $buf;
    return ([split /\n/, $buf], $to_end);
}

sub _ingest_classic {
    my ($st, $path) = @_;
    my $alt = join('|', 'copy', 'precompact(?:_shaped|_marker_orphan|_fallback)?', @OWN_ROWS);
    my $want = qr/"ev"\s*:\s*"(?:$alt)"/;
    my ($lines) = _new_lines($path, $st->{classic});
    for my $l (@$lines) {
        next unless $l =~ $want;
        my $r = eval { jsonc::decode($l) };
        next unless ref $r eq 'HASH';
        my $ev = $r->{ev} // '';
        if ($ev eq 'copy') {
            next if ($r->{result} // '') =~ /^failed/;
            # the copy's path under <root> ('' for a mismatch: that copy holds another body)
            my $mism = ($r->{result} // '') eq 'mismatch';
            my $rel = $mism ? '' : ($r->{rel_path} // '');
            $st->{copied}{ $r->{id6} } = $rel if defined $r->{id6};
            $st->{copied}{ 'n:' . $r->{nonce} } = $rel if defined $r->{nonce};
            # a subagent copy not named by agent: a fill candidate even when its
            # PostCompact is no longer pending (id6, time and nonce only; _fill checks the file)
            if (defined $r->{id6} && !ref $r->{id6} && ($r->{slot} // '') eq 'subagents' && $rel ne ''
                && util::basename($rel) !~ /_[0-9a-z]{8}-a/ && !$st->{fill}{ $r->{id6} }) {
                my $e = util::parse_iso($r->{ts} // '');
                $st->{subc}{ $r->{id6} } = { e => $e, (defined $r->{nonce} && !ref $r->{nonce} ? (nonce => $r->{nonce}) : ()) } if defined $e;
            }
            # the copy a mismatch row names: a stash still beside it is settled once
            if ($mism && defined $r->{rel_path} && !ref $r->{rel_path}) {
                $st->{mism}{ $r->{id6} } = $r->{rel_path} if defined $r->{id6};
                $st->{mism}{ 'n:' . $r->{nonce} } = $r->{rel_path} if defined $r->{nonce};
            }
        } elsif ($ev =~ /^precompact/) {
            my $e = util::parse_iso($r->{ts} // '');
            push @{ $st->{pre} }, $e if defined $e;
        } else {
            $st->{logged}{ "$ev:" . ($r->{nonce} // $r->{uuid} // $r->{id6} // '') } = 1;
        }
    }
}

sub _ingest_rolls {
    my ($st, $path) = @_;
    my ($lines) = _new_lines($path, $st->{rolls});
    for my $l (@$lines) {
        my $r = eval { jsonc::decode($l) };
        next unless ref $r eq 'HASH';
        # the boundary sizes appended for a nonce are no rollup row of their own
        if (($r->{ev} // 'compaction') eq 'compaction_boundary') { $st->{cbn}{ $r->{nonce} } = 1 if defined $r->{nonce}; next }
        next unless ($r->{ev} // 'compaction') eq 'compaction';
        push @{ $st->{rolls_l} }, { id6 => $r->{id6}, nonce => $r->{nonce}, e => util::parse_iso($r->{ts} // '') // 0,
                                    actor => $r->{actor}, pc => ($r->{precomputed} ? 1 : 0), join => $r->{join} };
    }
}

# boundary rows of one transcript file into a list (deduped by uuid); -> read_to_end
sub _ingest_bounds {
    my ($fst, $path, $list, $agent) = @_;
    my ($lines, $to_end) = _new_lines($path, $fst);
    my %seen = map { (($_->{u} // '') => 1) } @$list;
    for my $l (@$lines) {
        # The first system row after a main boundary row that starts with a native idle
        # prefix marks that compaction (ni = notice | return); later ones are not read
        if (!defined $agent && @$list && !defined $list->[-1]{ni} && defined(my $k = transcript::idle_notice($l))) {
            $list->[-1]{ni} = $k;
            next;
        }
        # An agent file's summary row after a boundary (fill step 1): its marker nonce
        # and normalized-body sha only, on the newest boundary of that agent that has none yet
        # (a boundary read in an earlier chunk is carried in the saved state).
        if (defined $agent && (my $sf = transcript::summary_facts($l))) {
            my ($last) = grep { ($_->{a} // '') eq $agent } reverse @$list;
            if ($last && !$last->{s}) { $last->{s} = 1; $last->{n} = $sf->{n}; $last->{h} = $sf->{h} }
            next;
        }
        my $bd = transcript::boundary($l) or next;
        next if defined $bd->{uuid} && $seen{ $bd->{uuid} }++;
        push @$list, { u => $bd->{uuid}, e => $bd->{epoch}, pc => $bd->{precomputed}, pre => $bd->{pre}, post => $bd->{post},
                       ms => $bd->{duration_ms}, v => $bd->{version}, (defined $agent ? (a => $agent) : ()), by => undef };
    }
    return $to_end;
}

# ---------------------------------------------------------------- fill
# A PostCompact whose copy may be a sub-unknown one: proven sub (P2, or P3 at this reconcile)
# with no agent id from P1.
sub _fill_cand { my ($it) = @_; return !defined $it->{agent} && ($it->{scope} eq 'sub' || ($it->{p3} // '') eq 'sub') ? 1 : 0 }

# A sub-unknown copy in compact/subagents/ gets its agent from a subagent boundary row:
# (a) the row's summary nonce equals the copy's nonce; (b) the row's summary sha equals the
# copy's body sha; (c) time only, when exactly one agent has an unjoined boundary row inside
# the copy's window. Otherwise copy_attribution_ambiguous (once). Only PostCompact copies this
# reconcile has metas for (the pool); a copy already named -a<agent8> is never touched.
sub _fill {
    my ($st, $pool, $n, $subs_end, $left) = @_;
    my $root = rc::root();
    my $logged = $st->{logged};
    my @sb = @{ $st->{sbounds} };
    for my $it (grep { _fill_cand($_) } @$pool) {
        last if !$left->();
        my $id6 = $it->{id6};
        next if $st->{fill}{$id6};
        my $rel = $st->{copied}{$id6};
        next unless defined $rel && $rel ne '';    # not saved yet
        my $path = "$root/$rel";
        my ($csha, $fm) = -f $path ? copies::copy_sha($path) : (undef, undef);
        if (!$fm || ($fm->{actor} // '') ne 'sub-unknown' || $rel !~ m{(?:\A|/)compact/subagents/[^/]+\z} || util::basename($rel) =~ /_[0-9a-z]{8}-a/) {
            $st->{fill}{$id6} = 'n/a';    # not a sub-unknown copy in compact/subagents/
            next;
        }
        my ($bd, $proof);
        my $free = sub { !defined $_[0]{f} };
        if (defined $fm->{nonce} && $fm->{nonce} ne '') { ($bd) = grep { $free->($_) && defined $_->{n} && $_->{n} eq $fm->{nonce} } @sb; $proof = 'a' if $bd }
        if (!$bd && defined $csha) { ($bd) = grep { $free->($_) && defined $_->{h} && $_->{h} eq $csha } @sb; $proof = 'b' if $bd }
        if (!$bd) {
            next unless $subs_end;    # an agent file not read to its end may still hold the row
            # candidates: every agent with a free boundary row inside the copy's window, the P3
            # window of _match [e - TOL_S, e + SUB_WINDOW_S]; a fill only when
            # there is exactly one agent (its earliest row in the window)
            my @in = grep { $free->($_) && defined $_->{a} && $_->{e} >= $it->{e} - $TOL_S && $_->{e} - $it->{e} <= $SUB_WINDOW_S } @sb;
            my %ag = map { ($_->{a} => 1) } @in;
            if (keys %ag == 1) { ($bd) = sort { $a->{e} <=> $b->{e} } @in; $proof = 'c' }
            elsif (keys %ag > 1) {
                $st->{fill}{$id6} = 'ambiguous';
                next if $logged->{"copy_attribution_ambiguous:$id6"}++;
                rc::emit('copy_attribution_ambiguous', [id6 => $id6, candidates => [sort keys %ag]]);
                next;
            }
            else { next }
        }
        my $r = copies::attribute(path => $path, agent => $bd->{a}, proof => $proof);
        if (!$r->{ok}) {
            $st->{fill}{$id6} = 'failed';
            rc::emit('copy_attribution_failed', [id6 => $id6, why => $r->{why}]);
            next;
        }
        $bd->{f} = $id6;
        $st->{fill}{$id6} = 'done';
        $st->{copied}{$id6} = $r->{rel};
        $st->{copied}{ 'n:' . $fm->{nonce} } = $r->{rel} if defined $fm->{nonce} && $fm->{nonce} ne '';
        rc::emit('copy_attributed', [id6 => $id6, nonce => $fm->{nonce}, from_rel => $rel, rel_path => $r->{rel}, actor => $bd->{a},
                                     proof => $proof, seq => $r->{seq}, pre_tokens => $bd->{pre}, post_tokens => $bd->{post}]);
        $n->{attributed}++;
    }
}

# PostCompacts not yet done: their .post.json metas (content-free), oldest first
sub _pool {
    my ($sd, $st) = @_;
    my @pool;
    for my $f (util::list_dir("$sd/pending")) {
        next unless $f =~ /^([0-9a-f]{6}|h[0-9a-f]{5}(?:-\d+)?)\.post\.json$/;
        my $id6 = $1;
        next if $st->{done}{$id6};
        my $raw = util::read_file("$sd/pending/$f") // next;
        my $m = eval { jsonc::decode($raw) };
        next unless ref $m eq 'HASH';
        my $e = util::parse_iso($m->{ts} // '') // next;
        push @pool, { %$m, id6 => $id6, e => $e, scope => ($m->{scope} // 'unknown'),
                      scope_deferred => ($m->{scope_deferred} ? 1 : 0), stale => ($m->{stale} ? 1 : 0) };
    }
    return [sort { $a->{e} <=> $b->{e} || $a->{id6} cmp $b->{id6} } @pool];
}

# ---------------------------------------------------------------- P3
# Match boundary rows to PostCompacts; sets $it->{mb} (main row) / $it->{sb} (subagent row)
# and $it->{p3} = main | sub | undef for each pool item.
sub _match {
    my ($st, $pool) = @_;
    my %by = map { ($_->{id6} => $_) } @$pool;
    for my $bd (@{ $st->{bounds} }) { my $it = defined $bd->{by} ? $by{ $bd->{by} } : undef; $it->{mb} = $bd if $it }
    for my $bd (@{ $st->{sbounds} }) { my $it = defined $bd->{by} ? $by{ $bd->{by} } : undef; $it->{sb} = $bd if $it }
    for my $bd (sort { $a->{e} <=> $b->{e} } grep { !defined $_->{by} } @{ $st->{bounds} }) {
        my @c = grep { !$_->{mb} && !$_->{sb} && $_->{scope} ne 'sub'
                       && $_->{e} <= $bd->{e} && $bd->{e} - $_->{e} <= $MAIN_WINDOW_S } @$pool;
        my @proven = grep { $_->{scope} eq 'main' } @c;
        my ($it) = sort { $b->{e} <=> $a->{e} } (@proven ? @proven : @c);
        next unless $it;
        $it->{mb} = $bd;
        $bd->{by} = $it->{id6};
    }
    my @sb = sort { $a->{e} <=> $b->{e} } grep { !defined $_->{by} } @{ $st->{sbounds} };
    for my $pass ('sub', 'unknown') {
        for my $it (grep { !$_->{mb} && !$_->{sb} && $_->{scope} eq $pass } @$pool) {
            my ($sbd) = grep { !defined $_->{by} && $_->{e} >= $it->{e} - $TOL_S && $_->{e} - $it->{e} <= $SUB_WINDOW_S
                               && (!defined $it->{agent} || ($_->{a} // '') eq $it->{agent}) } @sb;
            next unless $sbd;
            $it->{sb} = $sbd;
            $sbd->{by} = $it->{id6};
        }
    }
    for my $it (@$pool) {
        if ($it->{sb}) { $it->{p3} = 'sub'; next }
        next unless $it->{mb};
        # main = P3-main with no subagent signal: a subagent row beside it -> both
        my $beside = grep { !defined $_->{by} && $_->{e} >= $it->{e} - $TOL_S && $_->{e} <= $it->{e} + $TOL_S + $BESIDE_S } @sb;
        $it->{p3} = $beside ? undef : 'main';
    }
}

# ---------------------------------------------------------------- run
# run(transcript => P, cwd => C, budget_ms => 2000, cutoff => epoch, final => 0|1)
#   -> {late, unresolved, precompute_not_reused, order_anomaly, undelivered, saved, kept, dropped,
#       waits, busy (the lock was not taken: nothing ran), lock_error (its record could not be
#       written, as on a full disk; busy is set too)}
# final (final mode: SessionEnd, and the cross-session finish): P3 first, then
# every stash still unproven once the transcripts are read to their end is saved as
# unattributed at once (the SETTLE_S wait is waived); a stash whose transcripts were not
# read to their end within the budget stays for the next run.
sub run {
    my (%a) = @_;
    my $sid_dir = rc::sid_dir() // return {};
    my $n = _counts();
    # one reconciler per session at a time (a Stop and a `reconcile` call may meet)
    my $out = eval {
        lock::with("$sid_dir/reconcile.lock", { sid => rc::sid(), actor => 'reconcile' }, sub { _run(\%a, $n, $sid_dir) }, wait_ms => 300);
    };
    # 0.1.4: `busy` when another reconciler held the lock (a `reconcile` call, another session's
    # cross-session finish): this run read nothing, so its `waits` say nothing about the stashes
    # still in pending/ (the watcher holds their A-01 while the holder works on them)
    my $err = $out ? '' : $@ // '';
    $n->{busy} = 1 if $err =~ /lock-timeout|\Alock write /;
    $n->{lock_error} = $err if $err =~ /\Alock write /;
    return $out // $n;
}

# run_locked(...): the same run for a caller that already holds this session's
# reconcile.lock (the cross-session finish, lib/orphans.pm, in the ended session's context).
sub run_locked {
    my (%a) = @_;
    my $sid_dir = rc::sid_dir() // return {};
    my $n = _counts();
    my $out = eval { _run(\%a, $n, $sid_dir) };
    return $out // $n;
}

sub _counts { return { map { ($_ => 0) } qw(late unresolved precompute_not_reused order_anomaly undelivered saved kept dropped attributed waited) } }

# A save that returned EXISTS sha-differs: the stash is settled once.
sub _settle {
    my ($n, $path, $save, $scan) = @_;
    my $r = copies::settle_mismatch(path => $path, save => $save, scan => $scan) // return;
    $n->{$r eq 'kept' ? 'kept' : 'dropped'}++;
}

sub _run {
    my ($args, $n, $sid_dir) = @_;
    my %a = %$args;
    # test seam: a small read limit stands in for a transcript over READ_MAX (AT-ST-03 c)
    local $READ_MAX = (util::test_mode() && ($ENV{STORE_TEST_READ_MAX} // '') =~ /\A\d+\z/) ? 0 + $ENV{STORE_TEST_READ_MAX} : $READ_MAX;
    my $sid = rc::sid();
    my $watch = rc::watch();
    my $t0 = util::clock_ms();
    my $deadline = $t0 + ($a{budget_ms} // 2000);
    my $left = sub { my $l = $deadline - util::clock_ms(); return $l > 0 ? $l : 0 };
    # a main-proven save waits for the next run when its sweep would not have SWEEP_MIN_MS. The
    # result's `waits` names each stash left so ({"n:<nonce>" or "i:<id6>" => its file in
    # pending/}): the watcher of the same Stop holds that compaction's A-01 (lib/watch/rules.pm).
    my $sweep_waits = sub {
        my ($scope, $f, @keys) = @_;
        return 0 unless $scope eq 'main' && $left->() < $SWEEP_MIN_MS && rc::val('auto_evidence');
        $n->{waited}++;
        $n->{waits}{$_} = $f for map { /\A[ni]:[0-9a-z-]+\z/ ? $_ : () } @keys;
        return 1;
    };
    # the stashes a run out of budget did not reach wait for the next run too, named by their
    # file (`<id6>.post.md`, `<nonce>.mod.md`); a post stash's nonce is in its .post.json, not read
    my $budget_waits = sub {
        for my $f (@_) {
            if ($f =~ /\A([0-9a-f]{6}|h[0-9a-f]{5}(?:-\d+)?)\.post\.md\z/) { $n->{waits}{"i:$1"} //= $f }
            elsif ($f =~ /\A(([0-9a-f]{6})[0-9a-f]{2})\.mod\.md\z/) { $n->{waits}{"n:$1"} //= $f; $n->{waits}{"i:$2"} //= $f }
        }
    };
    my $now = util::now();
    my $st = _load($sid_dir);
    local $LOGGED = $st->{logged};    # the rows this session already has (_save_deferred reads it)

    # only what is new since the last Stop (F2-4)
    _ingest_classic($st, rc::stream_path('classic'));
    _ingest_rolls($st, "$sid_dir/compactions.jsonl");
    my $tp = $a{transcript};
    my $main_end = 1;
    if (defined $tp && !ref $tp && $tp ne '') {
        $st->{main} = { path => $tp } if ($st->{main}{path} // '') ne $tp;
        $main_end = _ingest_bounds($st->{main}, $tp, $st->{bounds});
    }
    my $copied = $st->{copied};
    my $logged = $st->{logged};
    my @disp = dispatch::all($watch, $sid);
    my %disp = map { ($_->{nonce} => $_) } @disp;
    my $root_ok = rc::root_ok('handoff_root');

    # The scan of a stash: its stub's, else its text's in the form its PostCompact meta or its dispatch record
    # names (a stash an earlier version left can hold any text; copies::save writes only what is ours).
    my $scan_of = sub {
        my ($f, $text) = @_;
        my $x = copies::stub_scan($text);
        return $x if $x;
        my $native;
        if ($f =~ /\A([0-9a-f]{8})\.mod\.md\z/) { $native = dispatch::is_native($disp{$1}) }
        else {
            (my $side = $f) =~ s/\.md\z/.json/;
            my $j = eval { jsonc::decode(util::read_file("$sid_dir/pending/$side") // '') };
            $native = ref $j eq 'HASH' && $j->{native} ? 1 : 0;
        }
        my $s = $native ? detect::scan_native($text) : detect::scan($text);
        $s->{sha256} = sha::hex256($s->{normalized});
        return $s;
    };
    # A summary whose scope nothing in its hook proved (PostCompact meta `unsure`): when a file of this
    # session is of that very text, whatever record its hook took for it, the stash goes. -> 1 when it went.
    # Not when both have a nonce of their own (`$own` the stash's) and these differ: two compactions.
    my $drop_if_saved = sub {
        my ($f, $text, $own) = @_;
        my $s = $scan_of->($f, $text);
        my %seen;
        my ($h) = grep {
            my ($sha, $fm) = $_ ne '' && !$seen{$_}++ ? copies::copy_sha(rc::root() . "/$_") : ();
            defined $sha && $sha eq $s->{sha256} && !(defined $own && ($fm->{nonce} // $own) ne $own);
        } sort values %$copied;
        return defined $h ? copies::drop_stash("$sid_dir/pending/$f", 'exists', { rel => $h, path => rc::root() . "/$h", not_ours => 1 }) : 0;
    };
    # The nonce of the record an `unsure` summary belongs to once its boundary row (P3) proved the scope:
    # main's own open record, or that very subagent's (the likeliest one, else its newest from before the hook: one
    # actor compacts once at a time); undef for none. A boundary row can be matched to the wrong hook, so the
    # nonce is a guess: a file under it that is not of this very text ($drop_if_saved asked before) is another
    # compaction's, and then the match proved no scope either.
    my $proven_nonce = sub {
        my ($m, $scope, $sb) = @_;
        my $g = defined $m->{deferred} ? $disp{ $m->{deferred} } : undef;
        return $m->{main_nonce} if $scope eq 'main';
        return undef unless $scope eq 'sub' && $sb && defined $sb->{a};
        my $e = util::parse_iso($m->{ts} // '') // return undef;
        my ($r) = grep { defined $_->{agent_id} && $_->{agent_id} eq $sb->{a} } ($g || ()),
                  grep { ($_->{trigger} // '') ne 'precompute' && $_->{_epoch} <= $e + 1 && dispatch::is_native($_) == ($m->{native} ? 1 : 0) } reverse @disp;
        return $r ? $r->{nonce} : undef;
    };
    # A stash whose summary a copy already holds (same normalized body) is dropped (F2-7); one that no file holds
    # (the copy has another text, or is gone) is settled once: kept redacted at most, so no raw text stays.
    # -> 1 when it was settled so, 0 when that file is another compaction's (copies::others): still to save.
    my $drop_if_held = sub {
        my ($f, $rel, $text) = @_;
        return 1 unless defined $text;
        my $s = $scan_of->($f, $text);
        return 0 if defined $rel && $rel ne '' && copies::others(rc::root() . "/$rel", $s, ($f =~ /\A([0-9a-f]{8})\.mod\.md\z/ ? $1 : undef));
        # a file of the same compaction is there, and this text is not ours: nothing to add, nothing to keep
        if (!copies::ours($sid, $s, ($f =~ /\A([0-9a-f]{8})\.mod\.md\z/ ? $1 : undef))) {
            my $r = defined $rel && $rel ne '' ? $rel : undef;
            copies::drop_stash("$sid_dir/pending/$f", 'exists', { rel => $r, not_ours => 1 });
            return 1;
        }
        if (!defined $rel || $rel eq '') {
            my ($stem) = $f =~ /\A(.+)\.(?:post|mod)\.md\z/ or return 1;
            $rel = $st->{mism}{$stem} // $st->{mism}{ substr($stem, 0, 6) } // $st->{mism}{"n:$stem"};
        }
        my $path = defined $rel && $rel ne '' ? rc::root() . "/$rel" : undef;
        my ($csha) = defined $path ? copies::copy_sha($path) : (undef);
        if (defined $csha && $csha eq $s->{sha256}) {
            copies::drop_stash("$sid_dir/pending/$f", 'exists', { rel => $rel, path => $path });
            return 1;
        }
        _settle($n, "$sid_dir/pending/$f", { result => 'mismatch', path => $path, rel => $rel, verdict => detect::verdict($s) }, $s);
        return 1;
    };
    my $held = sub {
        my ($it) = @_;
        for my $k ($it->{id6}, (defined $it->{nonce} ? 'n:' . $it->{nonce} : ())) { return $copied->{$k} if exists $copied->{$k} }
        return undef;
    };

    # 0. P3 for the PostCompacts not yet done
    my $pool = _pool($sid_dir, $st);
    # fill candidates from this session's subagents/ copy rows whose PostCompact is not in the
    # pool (the fill goes by the agent rows, not by what is still pending); kept
    # until decided or MAIN_WINDOW_S old
    my %inpool = map { ($_->{id6} => 1) } @$pool;
    my @subc;
    for my $id6 (sort keys %{ $st->{subc} }) {
        my $c = $st->{subc}{$id6};
        if ($st->{fill}{$id6} || ref $c ne 'HASH' || !defined $c->{e} || $now - $c->{e} > $MAIN_WINDOW_S) { delete $st->{subc}{$id6}; next }
        push @subc, { id6 => $id6, e => $c->{e}, scope => 'sub', nonce => $c->{nonce} } unless $inpool{$id6};
    }
    my $subs_end = 1;
    if (@subc || grep { (!$_->{sb} && $_->{scope} ne 'main') || (_fill_cand($_) && !$st->{fill}{ $_->{id6} }) } @$pool) {
        for my $f (@{ transcript::subagent_files($tp, $sid) }) {
            my $fst = ($st->{subs}{ $f->{path} } ||= {});
            $subs_end = 0 unless _ingest_bounds($fst, $f->{path}, $st->{sbounds}, $f->{agent_id});
        }
    }
    _match($st, $pool);
    my %p3 = map { ($_->{id6} => $_) } grep { $_->{p3} } @$pool;
    for my $it (grep { $_->{scope_deferred} } @$pool) {
        last if !$left->();
        next unless $root_ok;
        my $f = "$it->{id6}.post.md";
        my $text = util::read_file("$sid_dir/pending/$f");
        my $rel = $held->($it);
        next if defined $rel && $drop_if_held->($f, $rel, $text);
        next unless defined $text;
        next if ($it->{native} || $it->{unsure}) && $drop_if_saved->($f, $text, $it->{nonce});
        my ($scope, $agent, $proof);
        if (($it->{p3} // '') eq 'main') { ($scope, $proof) = ('main', 'p3-main') }
        # P3-sub: the agent only from P1 (the meta); a time match names no agent: the copy is
        # sub-unknown and the fill below decides
        elsif (($it->{p3} // '') eq 'sub') { ($scope, $agent, $proof) = ('sub', $it->{agent}, 'p3-sub') }
        elsif ($main_end && $subs_end && ($a{final} || $now - $it->{e} >= $SETTLE_S)) { ($scope, $proof) = ('unknown', 'none') }
        else { next }    # its boundary row may still come: the next Stop decides
        my $pn = $it->{unsure} ? $proven_nonce->($it, $scope, $it->{sb}) : undef;
        if (defined $pn && exists $copied->{"n:$pn"}) {
            next unless $main_end && $subs_end && ($a{final} || $now - $it->{e} >= $SETTLE_S);
            ($pn, $scope, $agent, $proof) = (undef, 'unknown', undef, 'none');
        }
        next if $sweep_waits->($scope, $f, "i:$it->{id6}", map { defined $_ && !ref $_ ? "n:$_" : () } @$it{qw(nonce dispatch deferred)});
        if ($it->{unsure}) {
            @$it{qw(nonce dispatch join)} = ($pn, $pn, (defined $pn ? 'record' : undef));
        }
        _save_deferred($it, $text, $scan_of->($f, $text), $scope, $agent, $proof, \%a, $left, $copied, $f, $n);
    }

    # 1. stashes without a copy. Not while handoff_root is refused: every
    # save would be refused again and log another failed copy row at each Stop; the
    # stashes wait for a later Stop with a safe root (the refusal row is once per session).
    my @pending = $root_ok ? util::list_dir("$sid_dir/pending") : ();
    for my $i (0 .. $#pending) {
        my $f = $pending[$i];
        if (!$left->()) { $budget_waits->(@pending[$i .. $#pending]); last }
        my ($id6, $kind, $nonce);
        if ($f =~ /^([0-9a-f]{6}|h[0-9a-f]{5}(?:-\d+)?)\.post\.md$/) { ($id6, $kind) = ($1, 'post') }
        elsif ($f =~ /^([0-9a-f]{8})\.mod\.md$/) { ($nonce, $kind) = ($1, 'mod'); $id6 = substr($1, 0, 6) }
        else { next }
        my $text = util::read_file("$sid_dir/pending/$f") // next;
        if (exists $copied->{$id6} || (defined $nonce && exists $copied->{"n:$nonce"})) {
            next if $drop_if_held->($f, (exists $copied->{$id6} ? $copied->{$id6} : $copied->{"n:$nonce"}), $text);
        }
        my %m;
        if ($kind eq 'post') {
            my $raw = util::read_file("$sid_dir/pending/$id6.post.json");
            my $j = defined $raw ? eval { jsonc::decode($raw) } : undef;
            %m = %$j if ref $j eq 'HASH';
            next if $m{scope_deferred};    # step 0's: saved once P3 decides
            next if $m{unsure} && $drop_if_saved->($f, $text, undef);
            # a deferred unmarked summary: the after-step's nonce, if it ever saved, is copied under it. When that
            # copy has another text and another hook can be the nonce's (copies::one_hook), this is not its summary:
            # it has no nonce from here on
            if (!$m{unsure} && !defined $m{nonce} && defined $m{deferred} && exists $copied->{"n:$m{deferred}"}) {
                my $rel = $copied->{"n:$m{deferred}"} // '';
                my ($csha, $fm) = $rel ne '' ? copies::copy_sha(rc::root() . "/$rel") : ();
                if (!defined $csha || $csha eq $scan_of->($f, $text)->{sha256} || copies::one_hook($m{deferred}, $fm)) {
                    next if $drop_if_held->($f, $rel, $text);
                }
                $m{unsure} = 1;
            }
        }
        my $s = $scan_of->($f, $text);
        my $p3 = $p3{$id6};
        $m{nonce} = $proven_nonce->(\%m, $p3->{p3}, $p3->{sb}) if $m{unsure} && $p3;
        ($m{nonce}, $p3) = (undef, undef) if $m{unsure} && defined $m{nonce} && exists $copied->{"n:$m{nonce}"};
        my $mn = $nonce // $m{nonce} // ($m{stale} ? undef : $s->{nonce});
        # P1: the record of the nonce in the mod stash name or the summary marker
        my $p1 = defined $mn ? $disp{$mn} : undef;
        my $drec = $p1 // (defined $m{deferred} && !$m{unsure} ? $disp{ $m{deferred} } : undef);
        # a deferred stash is named under its pending mod dispatch (as the after-step would
        # save it), but that dispatch is no scope proof: the scope is the stash's own, or P3's
        if (!defined $mn && $drec && dispatch::is_mod($drec)) { $mn = $drec->{nonce} }
        my $scope = $m{scope} // 'unknown';
        my $agent = $m{agent};
        if ($scope eq 'unknown' && $p3) {
            $scope = $p3->{p3};
        }
        if ($p1 && dispatch::is_mod($p1)) { $scope = defined $p1->{agent_id} ? 'sub' : 'main' }
        $agent //= $p1->{agent_id} if $p1;
        # unproven: its boundary row may still come; wait as step 0 does
        if ($scope eq 'unknown' && $kind eq 'post') {
            my $e = util::parse_iso($m{ts} // '') // 0;
            next unless $main_end && $subs_end && ($a{final} || $now - $e >= $SETTLE_S);
        }
        if (defined $mn && exists $copied->{"n:$mn"}) { next if $drop_if_held->($f, $copied->{"n:$mn"}, $text) }
        next if $sweep_waits->($scope, $f, "i:$id6", map { defined $_ && !ref $_ ? "n:$_" : () } $mn, @m{qw(dispatch deferred)});
        my $save = copies::save(sid => $sid, text => $text, scan => $s, nonce => $mn, content_name => ($m{stale} ? 1 : 0),
                                writer => ($kind eq 'mod' ? 'mod' : $copies::POSTCOMPACT),
                                scope => $scope, agent => $agent, tokens => $m{tokens}, cwd => $m{cwd} // $a{cwd},
                                transcript => $m{transcript} // $a{transcript}, trigger => ($drec ? $drec->{trigger} : $m{trigger}),
                                dispatch => $drec, channel => ($drec ? $drec->{channel} : 'none'),
                                precomputed => $m{precomputed}, late => 1,
                                verdict_ctx => { dispatch_nonce => ($drec ? $drec->{nonce} : undef), ($m{stale} ? (marker_earlier => 1) : ()) });
        copies::drop_stash("$sid_dir/pending/$f", $save->{result}, $save) if $save->{exit} == 0;
        _settle($n, "$sid_dir/pending/$f", $save, $s) if $save->{exit} == 0;
        next unless $save->{exit} == 0 && $save->{result} eq 'late';
        $n->{late}++;
        $n->{saved}++;
        $copied->{ $save->{id6} } = $save->{rel};
        $copied->{"n:$mn"} = $save->{rel} if defined $mn;
        rc::emit('copy_late', [nonce => $mn, id6 => $save->{id6}, rel_path => $save->{rel}]);
        $logged->{"copy_late:" . ($mn // $save->{id6})} = 1;
        # Main-proven: sweep, as step 0 does (RR-S21-04). The
        # swept/<id6> claim (the nonce's first 6, as the mod's after-step claims it) keeps a
        # compaction from being swept twice.
        my $sweep;
        if ($scope eq 'main') {
            (my $stem = util::basename($save->{path} // '')) =~ s/\.md$//;
            $sweep = sweep::run(sid => $sid, id6 => $save->{id6}, stem => $stem, transcript => $m{transcript} // $a{transcript},
                                budget_ms => $left->(), bucket => ($save->{bucket} ? $save->{bucket}{path} : undef), nonce => $mn);
        }
        my $tot = $sweep ? $sweep->{totals} : undef;
        my @rolled = grep { (($_->{id6} // '') eq $id6) || (defined $mn && ($_->{nonce} // '') eq $mn) } @{ $st->{rolls_l} };
        my $rolled = scalar @rolled;
        # CORE-20: the rollup row PostCompact wrote names the
        # deferred dispatch's actor; when the slot this save took differs, a copy_attributed row
        # says where the copy is and whose it is (readers take it over the rollup row; data only).
        if ($rolled) {
            my $slot_actor = $scope eq 'main' ? 'main' : $scope eq 'sub' ? ($agent // 'sub-unknown') : 'unattributed';
            my ($r0) = @rolled;
            if (($r0->{actor} // '') ne $slot_actor && !$logged->{"copy_attributed:$id6"}++) {
                my $tk = ref $m{tokens} eq 'ARRAY' ? $m{tokens} : [];
                rc::emit('copy_attributed', [id6 => $r0->{id6} // $id6, nonce => $mn, from_rel => undef, rel_path => $save->{rel},
                                             actor => $slot_actor, proof => 'slot', seq => $save->{seq},
                                             pre_tokens => $tk->[0], post_tokens => $tk->[1]]);
            }
        }
        if (!$rolled) {
            my $actor = $scope eq 'main' ? 'main' : $scope eq 'sub' ? ($agent // 'sub-unknown') : 'unattributed';
            rollup::write(session_id => $sid, actor => $actor,
                          compaction_seq => $save->{seq}, nonce => $mn, id6 => $save->{id6}, join => 'reconcile',
                          trigger => ($drec ? $drec->{trigger} : $m{trigger}),
                          ($scope eq 'main' && $p3{$id6} && $p3{$id6}{mb} ? _idle($logged, $drec, $p3{$id6}{mb}, $mn) : (idle => 'unknown')),
                          channel => ($drec ? $drec->{channel} : 'none'), seat_state => ($drec ? (postcompact::seat_state($drec, $a{transcript}))[0] : 'none'),
                          verdict => $save->{verdict}, verdict_source => ($kind eq 'mod' ? 'after-step' : 'postcompact'),
                          marker_line => $s->{marker_line}, sentinel_from_end => $s->{sentinel_from_end},
                          sentinel_place => $s->{sentinel_place},
                          summary_chars => $s->{chars}, shape_class => detect::shape_class($s),
                          copy => 'late', copy_path => $save->{rel},
                          resume => rollup::resume_state($sid_dir, $mn, $scope, ($drec ? $drec->{channel} : "none")),
                          evidence => ($tot ? { copied => $tot->{copied}, dup => $tot->{dup}, ref_only => $tot->{'ref-only'},
                                                redacted => $tot->{redacted}, withheld => $tot->{withheld} } : undef),
                          _bd3(proof => (($p1 && dispatch::is_mod($p1)) || ($m{scope} // 'unknown') ne 'unknown') ? 'P1'
                                        : ($p3{$id6} && $scope ne 'unknown') ? 'P3' : 'none',
                               item => $p3{$id6}, e => (defined $m{ts} ? util::parse_iso($m{ts}) : undef), now => $now),
                          acuity => detect::acuity($s), acuity_floor => rollup::acuity_floor($sid_dir, $drec ? $drec->{nonce} : $mn));
            push @{ $st->{rolls_l} }, { id6 => $save->{id6}, nonce => $mn, e => $now, actor => $actor, pc => 0, join => 'reconcile' };
        }
    }

    # compaction sizes on the mod path: a main boundary row
    # matched to a nonce that already has a rollup row gets one compaction_boundary row, once
    # per nonce, append-only (readers join it by nonce; nothing is rewritten)
    # 0.1.4: the real store never got one of these rows: a boundary row's timestamp comes
    # 0.6 to 3.6 s before its PostCompact (57 of 57 compactions of the 0.1.2/0.1.3 log), so P3
    # (_match) never gave a main boundary its `by`, and a pool item matched later was already done
    # (no longer in the pool). A main boundary now finds its compaction's rollup row itself: by the
    # matched pool item's nonce when P3 matched it (and the item is still pending; that nonce is
    # then its own), else a rollup row of a main (or unattributed) compaction at most CB_BEFORE_S
    # before or CB_AFTER_S after the boundary row, not taken by another boundary, the nearest pairs
    # first (an older boundary next to a later compaction never takes its row). Precomputed
    # boundaries pair with precomputed rollup rows only.
    my %pool_by = map { ($_->{id6} => $_) } @$pool;
    my %taken = map { ($_ => 1) } keys %{ $st->{cbn} };
    my @todo;
    for my $bd (grep { !$_->{cb} } @{ $st->{bounds} }) {
        my $it = (defined $bd->{by} && $bd->{by} ne '-') ? $pool_by{ $bd->{by} } : undef;
        my $nn = $it ? ($it->{unsure} ? $it->{main_nonce} : $it->{nonce} // $it->{dispatch} // $it->{deferred}) : undef;
        my ($roll) = defined $nn ? grep { ($_->{nonce} // '') eq $nn && ($_->{join} // '') ne 'reconcile' } @{ $st->{rolls_l} } : ();
        $taken{$nn} = 1 if defined $nn;
        push @todo, { bd => $bd, it => $it, nn => $nn, roll => $roll };
    }
    my @cand;
    for my $t (grep { !$_->{it} } @todo) {
        my $bd_e = $t->{bd}{e} // next;
        for my $r (@{ $st->{rolls_l} }) {
            next unless defined $r->{nonce} && !$taken{ $r->{nonce} } && ($r->{join} // '') ne 'reconcile'
                        && ($r->{actor} // 'main') =~ /\A(?:main|unattributed)\z/ && ($r->{pc} ? 1 : 0) == ($t->{bd}{pc} ? 1 : 0);
            my $d = ($r->{e} // 0) - $bd_e;
            push @cand, [ $t, $r, abs $d ] if $d >= -$CB_BEFORE_S && $d <= $CB_AFTER_S;
        }
    }
    for my $c (sort { $a->[2] <=> $b->[2] } @cand) {
        my ($t, $r) = @$c;
        next if $t->{roll} || $taken{ $r->{nonce} };
        @$t{qw(roll nn)} = ($r, $r->{nonce});
        $taken{ $r->{nonce} } = 1;
    }
    for my $t (@todo) {
        my ($bd, $it, $nn, $roll) = @$t{qw(bd it nn roll)};
        # the row may come at the next Stop
        next unless $roll || $now - ($it ? $it->{e} : $bd->{e} // 0) > $MAIN_WINDOW_S;
        # the native idle row is written just after the boundary row: decided once it was read,
        # or the transcript was read to its end SETTLE_S after the boundary, or a later one exists
        next if $roll && !_idle_settled($st, $bd, $main_end, $now, $a{final});
        $bd->{cb} = 1;
        next unless $roll && !$st->{cbn}{$nn};
        $taken{$nn} = 1;
        my @idle = _idle($logged, $disp{$nn}, $bd, $nn);
        rc::emit('compaction_boundary', [nonce => $nn, id6 => $roll->{id6} // $it->{id6}, boundary_uuid => $bd->{u},
                                         pre_tokens => $bd->{pre}, post_tokens => $bd->{post}, duration_ms => $bd->{ms},
                                         precomputed => jsonc::bool($bd->{pc}), @idle],
                 stream => 'compactions', actor => 'main', writer => 'helper', cc_version => $bd->{v});
        $st->{cbn}{$nn} = 1;
    }

    # fill: sub-unknown copies get their agent
    _fill($st, [@$pool, @subc], $n, $subs_end, $left) if $root_ok && $left->();

    # done: a PostCompact whose summary is copied and whose rows are matched (or too old to be);
    # a sub-unknown copy also waits for its fill decision
    for my $it (@$pool) {
        my $has = defined $held->($it) || !-e "$sid_dir/pending/$it->{id6}.post.md";
        my $fill_open = _fill_cand($it) && !$st->{fill}{ $it->{id6} } && $now - $it->{e} <= $MAIN_WINDOW_S;
        $st->{done}{ $it->{id6} } = 1 if $has && !$fill_open && ($it->{mb} || $it->{sb} || $now - $it->{e} > $MAIN_WINDOW_S);
    }

    my $in_time = $left->() > 0;
    my $cutoff = $a{cutoff};
    # 2. unresolved and precompute dispatches (> 10 min old)
    my $native_ran;
    if ($in_time) {
        my %post;
        for my $it (@$pool) { $post{$_} = 1 for grep { defined } @$it{qw(nonce dispatch deferred)} }
        for my $d (@disp) {
            last if !$left->();
            next unless $d->{_epoch} && $now - $d->{_epoch} > 600 && $now - $d->{_epoch} < 7 * 86400;
            my $nn = $d->{nonce};
            if (($d->{trigger} // '') eq 'precompute') {
                next if $logged->{"precompute_not_reused:$nn"};
                next if grep { $_->{pc} && $_->{e} >= $d->{_epoch} } @{ $st->{bounds} };
                rc::emit('precompute_not_reused', [nonce => $nn]);
                $logged->{"precompute_not_reused:$nn"} = 1;
                $n->{precompute_not_reused}++;
                next;
            }
            next if $logged->{"compaction_unresolved:$nn"} || exists $copied->{"n:$nn"} || $post{$nn};
            # DP-29: the mod closed this dispatch because a native compaction ran first
            # (compacted {skip: native-ran}): an outcome, not an unresolved compaction; so is a
            # call Claude Code rejected as headless (compact_rejected {error_class: headless}),
            # and a headless `/compact` the host cannot run (compact_command {error_class:
            # no-command or input-ended})
            $native_ran //= _native_ran();
            next if $native_ran->{$nn};
            next if grep { ($_->{nonce} // '') eq $nn } @{ $st->{rolls_l} };
            next if -e "$sid_dir/pending/$nn.mod.md";
            rc::emit('compaction_unresolved', [nonce => $nn, trigger => $d->{trigger}, channel => $d->{channel}]);
            $logged->{"compaction_unresolved:$nn"} = 1;
            $n->{unresolved}++;
        }
    }

    # 3. order canary C6 (only for rows after this session's first record)
    if (defined $cutoff && $left->()) {
        for my $bd (grep { !defined $_->{by} } @{ $st->{bounds} }) {
            next unless $bd->{e} >= $cutoff && $now - $bd->{e} > 15;
            my $key = "order_anomaly:" . ($bd->{u} // '');
            next if $logged->{$key};
            # a rollup row near it also counts as its PostCompact (rows from before the metas)
            next if grep { abs($_->{e} - $bd->{e}) <= 120 } @{ $st->{rolls_l} };
            rc::emit('order_anomaly', [uuid => $bd->{u}, kind => 'boundary-without-postcompact']);
            $logged->{$key} = 1;
            $bd->{by} = '-';
            $n->{order_anomaly}++;
        }
        for my $r (grep { !$_->{ck} } @{ $st->{rolls_l} }) {
            next if $r->{pc} || ($r->{join} // '') eq 'reconcile' || $r->{e} < $cutoff;
            my $key = "order_anomaly:" . ($r->{id6} // '');
            $r->{ck} = 1;
            next if $logged->{$key};
            next if grep { $_ <= $r->{e} + 1 && $_ >= $r->{e} - 900 } @{ $st->{pre} };
            rc::emit('order_anomaly', [id6 => $r->{id6}, nonce => $r->{nonce}, kind => 'postcompact-without-precompact']);
            $logged->{$key} = 1;
            $n->{order_anomaly}++;
        }
    }

    # 4. undelivered main resume blocks. An idle compaction's block (the idle exception:
    # its dispatch is idle with resume_pref prompt.context) waits on disk for the next turn, which
    # may be the first turn of the next process of this session id (resume-persist): while it still
    # waits it is not undelivered, in final mode too (SessionEnd, the cross-session finish), and a
    # later run looks at it again (claimed: nothing; settled with no claim: resume_undelivered).
    for my $r (grep { !$_->{rd} } @{ $st->{rolls_l} }) {
        next unless ($r->{actor} // '') eq 'main' && defined $r->{nonce};
        next unless $now - $r->{e} > 30;
        next if _idle_waits($sid_dir, $disp{ $r->{nonce} }, $r->{nonce});
        $r->{rd} = 1;
        next if -e "$sid_dir/resume-claimed/$r->{nonce}" || $logged->{"resume_undelivered:$r->{nonce}"};
        rc::emit('resume_undelivered', [nonce => $r->{nonce}]);
        $logged->{"resume_undelivered:$r->{nonce}"} = 1;
        $n->{undelivered}++;
    }

    # boundaries.count: the main boundary rows accounted for (matched, or flagged)
    my $acc = grep { defined $_->{by} } @{ $st->{bounds} };
    if ($acc != scope::stored_count($sid_dir)) { eval { scope::set_count($sid_dir, $acc, { sid => $sid, actor => 'main' }) } }
    _save($sid_dir, $st);
    # the stash index: this session's marker goes once pending/ holds no stash
    orphans::unmark($sid, $sid_dir);
    return $n;
}

# Window logging: proof, proof_lag_ms (the matched boundary row's time minus the
# PostCompact stash time; null when unproven), settle_waited_ms (how long the stash waited for
# this decision; null when PostCompact itself decided or the stash has no PostCompact time)
sub _bd3 {
    my (%a) = @_;
    my $it = $a{item};
    my $bd = $it ? ($it->{mb} || $it->{sb}) : undef;
    my $lag = ($a{proof} ne 'none' && $bd && defined $a{e}) ? int(($bd->{e} - $a{e}) * 1000 + ($bd->{e} >= $a{e} ? 0.5 : -0.5)) : undef;
    my $wait = defined $a{e} ? int(($a{now} - $a{e}) * 1000 + 0.5) : undef;
    $wait = 0 if defined $wait && $wait < 0;
    return (proof => $a{proof}, proof_lag_ms => $lag, settle_waited_ms => $wait);
}

# (idle, idle_source, idle_gap_s) pairs for a main compaction whose boundary row was
# read, and one idle_mismatch {nonce} row when the mod record and the native row disagree.
sub _idle {
    my ($logged, $drec, $bd, $nonce) = @_;
    my ($idle, $src, $gap, $mism) = rollup::idle_facts($drec, $bd->{ni});
    my $key = 'idle_mismatch:' . ($nonce // $bd->{u} // '');
    if ($mism && !$logged->{$key}++) { rc::emit('idle_mismatch', [nonce => $nonce]) }
    # A "Compacted while idle" boundary that no plugin dispatch shaped
    # (native idle compaction ran on its own); the watcher raises A-29 from it.
    if (defined $bd->{ni} && !$drec && defined $bd->{u} && !$logged->{ 'idle_unshaped:' . $bd->{u} }++) {
        rc::emit('idle_unshaped', [boundary_uuid => $bd->{u}]);
    }
    return (idle => $idle, idle_source => $src, idle_gap_s => $gap);
}

sub _idle_settled {
    my ($st, $bd, $main_end, $now, $final) = @_;
    return 1 if defined $bd->{ni};
    return 1 if $st->{bounds}[-1] && $st->{bounds}[-1] != $bd;
    return ($main_end && ($final || $now - $bd->{e} >= $SETTLE_S)) ? 1 : 0;
}

# Step 4: an idle mod dispatch whose block goes by prompt.context (every one since the P4 fix,
# boundary.ts `resumePref`) and whose block still waits for a turn (resumeblock::waits).
sub _idle_waits {
    my ($sid_dir, $d, $nonce) = @_;
    return 0 unless $d && dispatch::is_mod($d) && $d->{idle} && ($d->{resume_pref} // '') eq 'prompt.context';
    return resumeblock::waits($sid_dir, $nonce);
}

# Nonces the mod closed with compacted {skip: native-ran} (DP-29) or {skip: user-first} (a
# person's turn or prompt came after the record was written), whose call Claude Code
# rejected as headless (compact_rejected {error_class: headless}), or
# whose headless `/compact` the host cannot run (compact_command {error_class: no-command or
# input-ended}), read from the mod stream (the same rows postcompact::_mod_closed reads; only
# these close an unresolved check: another rejection or failure stays unresolved).
our %HOST_CANNOT = map { $_ => 1 } qw(no-command input-ended);
sub _native_ran {
    my %c;
    for my $row (@{ rollup::stream_rows(rc::stream_path('mod'), evs => [qw(compacted compact_rejected compact_command)]) }) {
        my $ev = $row->{ev} // '';
        next unless defined $row->{nonce} && !ref $row->{nonce};
        $c{ $row->{nonce} } = 1 if ($ev eq 'compacted' && ($row->{skip} // '') =~ /\A(?:native-ran|user-first)\z/)
                                || ($ev eq 'compact_rejected' && ($row->{error_class} // '') eq 'headless')
                                || ($ev eq 'compact_command' && $HOST_CANNOT{ $row->{error_class} // '' });
    }
    return \%c;
}

# Save a stash PostCompact deferred for want of scope proof, as P3 decided.
sub _save_deferred {
    my ($it, $text, $s, $scope, $agent, $proof, $args, $left, $copied, $f, $n) = @_;
    my $sid = rc::sid();
    my $sid_dir = rc::sid_dir();
    my $mn = $it->{stale} ? undef : $it->{nonce};
    my $drec = defined $it->{dispatch} ? dispatch::read(rc::watch(), $sid, $it->{dispatch}) : undef;
    my $rec = defined $s->{nonce} ? dispatch::read(rc::watch(), $sid, $s->{nonce}) : undef;
    my $mb = $it->{mb};
    my $precomputed = ($mb && $mb->{pc}) || $it->{precomputed} ? 1 : 0;
    my $tokens = $mb ? [$mb->{pre}, $mb->{post}] : $it->{tokens};
    my %vc = (precomputed => $precomputed, scope => $scope);
    if (defined $s->{nonce}) { $vc{marker_has_record} = $rec ? 1 : 0; $vc{marker_earlier} = 1 if $it->{stale} }
    my $verdict = detect::verdict($s, %vc);
    my ($seat, $esc) = postcompact::seat_state($drec, $it->{transcript} // $args->{transcript});
    my $channel = $drec ? $drec->{channel} : 'none';
    my $trigger = postcompact::_trigger($drec, $it->{trigger});
    my $save = copies::save(sid => $sid, text => $text, scan => $s, nonce => $mn, content_name => $it->{stale},
                            writer => $copies::POSTCOMPACT, scope => $scope, agent => $agent, tokens => $tokens,
                            cwd => $it->{cwd} // $args->{cwd}, transcript => $it->{transcript} // $args->{transcript},
                            trigger => $trigger, dispatch => ($mn && $rec ? $rec : undef), seat_state => $seat, channel => $channel,
                            precomputed => $precomputed, verdict => $verdict, proof => $proof);
    return unless $save->{exit} == 0;
    copies::drop_stash("$sid_dir/pending/$f", $save->{result}, $save);
    _settle($n, "$sid_dir/pending/$f", $save, $s) if $n;
    $n->{saved}++ if $n && $save->{result} =~ /\A(?:saved|unattributed|late)\z/;
    # Final mode saved it without the settle wait: the session ended first (AT-ST-03 b)
    if ($args->{final} && $save->{result} =~ /\A(?:saved|unattributed)\z/) {
        rc::emit('copy_late', [nonce => $mn, id6 => $save->{id6}, rel_path => $save->{rel}]);
        $n->{late}++ if $n;
    }
    $copied->{ $it->{id6} } = $save->{rel};
    $copied->{"n:$mn"} = $save->{rel} if defined $mn;
    my $sweep;
    if ($scope eq 'main') {
        (my $stem = util::basename($save->{path} // '')) =~ s/\.md$//;
        $sweep = sweep::run(sid => $sid, id6 => $it->{id6}, stem => $stem, transcript => $it->{transcript} // $args->{transcript},
                            budget_ms => $left->(), bucket => ($save->{bucket} ? $save->{bucket}{path} : undef), nonce => $mn);
    }
    my $nonce = $drec ? $drec->{nonce} : $mn;
    my $tot = $sweep ? $sweep->{totals} : undef;
    my $measured = $drec && grep { $_ eq 'measured' } @{ $drec->{tags} || [] };
    my $actor = $scope eq 'main' ? 'main' : $scope eq 'sub' ? ($agent // 'sub-unknown') : 'unattributed';
    rollup::write(
        ts => util::iso($it->{e}), session_id => $sid, actor => $actor, compaction_seq => $save->{seq},
        nonce => $nonce, id6 => $it->{id6}, join => $it->{join}, trigger => $trigger,
        midturn => ($drec ? $drec->{midturn} : undef),
        ($scope eq 'main' && $mb ? _idle($LOGGED // {}, ($rec && dispatch::is_mod($rec) ? $rec : $drec), $mb, $nonce) : (idle => 'unknown')),
        channel => $channel, seat_state => $seat,
        verdict => $verdict, verdict_source => 'postcompact', marker_line => $s->{marker_line},
        sentinel_from_end => $s->{sentinel_from_end}, sentinel_place => $s->{sentinel_place},
        fabricated_check_tokens => ($measured ? 0 : detect::check_tokens($s)),
        instructions_bytes => ($drec ? $drec->{instructions_bytes} : undef), summary_chars => $s->{chars},
        shape_class => detect::shape_class($s), pre_tokens => ($mb ? $mb->{pre} : undef),
        post_tokens => ($mb ? $mb->{post} : undef), duration_ms => ($mb ? $mb->{ms} : undef),
        precomputed => jsonc::bool($precomputed), copy => $save->{result}, copy_path => $save->{rel},
        resume => rollup::resume_state($sid_dir, $nonce, $scope, $channel),
        checkpoint_ms => undef,
        evidence => ($tot ? { copied => $tot->{copied}, dup => $tot->{dup}, ref_only => $tot->{'ref-only'},
                              redacted => $tot->{redacted}, withheld => $tot->{withheld} } : undef),
        nudged => undef, continued => undef, halt => undef,
        _bd3(proof => ($proof =~ /^p3-/ ? 'P3' : 'none'), item => $it, e => $it->{e}, now => util::now()),
        acuity => detect::acuity($s), acuity_floor => rollup::acuity_floor($sid_dir, $nonce));
    rc::emit('scope_leak', [nonce => $s->{nonce}, scope => $scope, marker_scope => $s->{scope}]) if $verdict eq 'scope-leak';
}

# The order canary looks only at boundaries after this session's first record: the same time the
# watcher's history skip takes (0.1.4, sessions::first_row; a Stop's own rows do not start it).
sub cutoff {
    my $d = rc::sid_dir() // return undef;
    return sessions::first_row($d, rc::stream_path('classic'), rc::stream_path('mod'));
}


sub line {
    my ($n) = @_;
    return sprintf('reconciled late=%d unresolved=%d precompute_not_reused=%d order_anomaly=%d undelivered=%d',
                   map { $n->{$_} // 0 } qw(late unresolved precompute_not_reused order_anomaly undelivered));
}

1;
