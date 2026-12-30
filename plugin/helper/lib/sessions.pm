package sessions;
# lib/sessions.pm: per-process records and lineage.
# All records are write-once by exclusive create.
#   <root>/.sessions/by-pid/<pid>-<lstart_epoch>.live-<sid8>.json  {pid, pid_lstart, host, session_id, cwd, worktree, head, source, ts}
#     (host added for the cross-session finish; additive)
#     (head: the work tree's HEAD commit when the record was written, null outside git or on an
#     unborn branch; the start HEAD that `risk` compares build files with; additive)
#   <root>/.sessions/by-pid/<pid>-<lstart_epoch>.ended-<sid8>.json {session_id, reason, ts}
#     (reason `gone`: written when the same session starts again in another process and the
#     earlier one ended with no SessionEnd, close_gone; its ts is that later start, not the end,
#     which is unknown)
#   <root>/.sessions/<sid>.lineage.json {previous_session_id, lineage_reason}
#   prune_records: once a day (with the load prune, lib/plugver.pm) drops a session's later live-
#     records of ended processes, over a week old, and their ended- twins; never a session's
#     earliest record, one of a session with a stash, or one of a process that may still run.
use strict;
use warnings;
use utf8;

sub dir { return rc::root() . '/.sessions' }
sub by_pid { return dir() . '/by-pid' }
# Legacy root: the readers below also read the legacy root's records and lineage (rc::read_roots, the
# effective root first); every write goes to dir() and by_pid() only.
sub read_dirs { return map { "$_/.sessions" } rc::read_roots() }
# _pid_files() -> ([folder, name] …): the by-pid file names of every read root.
sub _pid_files {
    my @out;
    for my $d (map { "$_/by-pid" } read_dirs()) { push @out, map { [ $d, $_ ] } util::list_dir($d) }
    return @out;
}

sub _key {
    my ($c) = @_;
    my $e = identity::lstart_epoch($c->{lstart});
    return defined $e ? "$c->{pid}-$e" : "$c->{pid}-0";
}

sub write_live {
    my ($sid, $cwd, $worktree, $source, $head) = @_;
    my $c = rc::claude();
    my $f = by_pid() . '/' . _key($c) . '.live-' . substr($sid, 0, 8) . '.json';
    # ts in milliseconds when Time::HiRes loads (own_start: a row from the record's second may be
    # the session's own launch prompt); without it no fraction is written, and own_start reads the
    # record as coarse (that second is decided by row order, never by time).
    my $now = util::now();
    my $rec = jsonc::obj(pid => $c->{pid}, pid_lstart => $c->{lstart}, host => identity::host(), session_id => $sid, cwd => $cwd,
                         worktree => $worktree, head => $head, source => $source, ts => (util::stamp_ms() ? util::iso_ms($now) : util::iso($now)));
    return util::write_excl($f, jsonc::encode_bytes($rec) . "\n", 0600);
}

sub write_ended {
    my ($sid, $reason) = @_;
    my $c = rc::claude();
    my $f = by_pid() . '/' . _key($c) . '.ended-' . substr($sid, 0, 8) . '.json';
    my $rec = jsonc::obj(session_id => $sid, reason => $reason, ts => util::iso(util::now()));
    return util::write_excl($f, jsonc::encode_bytes($rec) . "\n", 0600);
}

our $CLOSE_GONE_MS = 300;

# _gone(pid, lstart) -> 1 only when the process surely ended: no such pid, or a start time
# read now that differs from the recorded one. An unreadable start time is not proof, nor is an
# alive-unknown Windows pid under MSYS or Cygwin (identity::liveness), nor there a start that
# differs while the same number, read as a Windows pid, maps to the recorded start
# (identity::win_alt_start).
sub _gone {
    my ($pid, $lstart) = @_;
    return 0 unless defined $pid && !ref $pid && $pid =~ /\A[0-9]+\z/ && $pid > 0;
    my $lv = identity::liveness($pid);
    return 1 if $lv eq 'gone';
    return 0 if $lv eq 'unknown';
    return 0 unless defined $lstart && !ref $lstart && $lstart ne '';
    my $now = identity::start_time($pid);
    return 0 if !defined $now || identity::same_start($now, $lstart);
    return 1 unless identity::cyg();
    my $alt = identity::win_alt_start($pid);
    return defined $alt && identity::same_start($alt, $lstart) ? 0 : 1;
}

# close_gone(sid, budget_ms => N) -> the number of ended- records written. A process that
# stops with no SessionEnd leaves its live- record behind: a background session the supervisor
# moved to a new version (a probe saw SessionStart resume in the new process, none
# ended in the old one), `claude --resume` after a crash. When sid starts again, every live-
# record of sid on this host with no ended- twin whose process is gone (_gone) gets one,
# reason `gone`, within the budget. Only sid's own records: another session's record may be a
# process this one cannot see (another pid namespace under the same host name), and its
# liveness is judged when it is read (record_live). Records of another host, or with no host,
# are left alone; no record is deleted here (own_start reads every live- record; prune_records
# keeps each session's earliest).
sub close_gone {
    my ($sid, %o) = @_;
    return 0 unless defined $sid && !ref $sid && length($sid) >= 8;
    my $sid8 = substr($sid, 0, 8);
    my $end = util::clock_ms() + ($o{budget_ms} // $CLOSE_GONE_MS);
    my $dir = by_pid();
    my @pf = _pid_files();
    my %ended = map { $_->[1] =~ /^(\d+-\d+)\.ended-([^.]+)\.json$/ ? ("$1/$2" => 1) : () } @pf;
    my $host = identity::host();
    my $me = rc::claude();
    my $n = 0;
    for my $pf (@pf) {
        my ($fd, $f) = @$pf;
        last if util::clock_ms() > $end;
        next unless $f =~ /^((\d+)-\d+)\.live-\Q$sid8\E\.json$/;
        my ($key, $pid) = ($1, $2);
        next if $ended{"$key/$sid8"} || ($me && defined $me->{pid} && $me->{pid} == $pid);
        my $j = eval { jsonc::decode(util::read_file("$fd/$f") // '') };
        next unless ref $j eq 'HASH' && ($j->{session_id} // '') eq $sid;
        next unless defined $j->{host} && !ref $j->{host} && $j->{host} eq $host;
        next unless _gone($j->{pid}, $j->{pid_lstart});
        my $rec = jsonc::obj(session_id => $j->{session_id}, reason => 'gone', ts => util::iso(util::now()));
        $ended{"$key/$sid8"} = 1;
        # the ended- twin of a legacy record goes to the effective root too (never the legacy one)
        util::mkdir_p($dir) if $fd ne $dir;
        $n++ if util::write_excl("$dir/$key.ended-$sid8.json", jsonc::encode_bytes($rec) . "\n", 0600);
    }
    return $n;
}

# Newest `ended-` record with reason clear for this process (pid + start time).
sub last_cleared {
    my $c = rc::claude();
    my $k = _key($c);
    my ($best, $best_t);
    for my $pf (_pid_files()) {
        my ($fd, $f) = @$pf;
        next unless index($f, "$k.ended-") == 0;
        my $raw = util::read_file("$fd/$f") // next;
        my $j = eval { jsonc::decode($raw) } or next;
        next unless ref $j eq 'HASH' && ($j->{reason} // '') eq 'clear';
        my $t = util::parse_iso($j->{ts} // '') // 0;
        ($best, $best_t) = ($j, $t) if !defined $best_t || $t >= $best_t;
    }
    return $best;
}

# lineage(sid, source) for clear|fork -> {previous_session_id, lineage_reason} or undef
sub write_lineage {
    my ($sid, $source) = @_;
    my $f = dir() . "/$sid.lineage.json";
    return { exists => 1 } if grep { -e "$_/$sid.lineage.json" } read_dirs();
    my $prev;
    my $e = last_cleared();
    $prev = $e->{session_id} if $e && ($e->{session_id} // '') ne $sid;
    if (!defined $prev) {
        return undef unless $source eq 'fork';
        $prev = 'unknown';
    }
    my $rec = jsonc::obj(previous_session_id => $prev, lineage_reason => $source);
    util::write_excl($f, jsonc::encode_bytes($rec) . "\n", 0600);
    return { previous_session_id => $prev, lineage_reason => $source };
}

sub lineage {
    my ($sid) = @_;
    my ($raw) = grep { defined } map { util::read_file("$_/$sid.lineage.json") } read_dirs();
    return undef unless defined $raw;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' ? $j : undef;
}

# fork_unknown(sid) -> 1 when sid is a fork whose parent session the plugin does not know (verdict
# 4 rule 10, R4D-01), else 0. Two file reads, no transcript: the rulings pages of a fork's start
# note the parent they found, or that none was found, in <watch>/<sid>/rulings/parent.json
# (lib/rulings.pm fork_parent); a fork with no such note (its pages never ran) counts as unknown.
# Such a fork's PreCompact and resume block keep the 0.1.18 words, so every U- row stays in full
# in its summary: the pages cannot show the parent's rulings. Verdict 5 rules 6 and 7: the note
# also says unknown for a fork whose parent's lineage does not reach a session whose rows are its own
# (cause `chain`), and for a session of another start source whose transcript holds copied rows that
# name no session (cause `rows`); `own` notes a session whose rows are its own.
# Round 23: a fork whose parent is known counts too while its rulings/copied.json notes a copied summary
# that no document its pages read holds (`open`).
sub fork_unknown {
    my ($sid) = @_;
    return 0 unless defined $sid && !ref $sid && args::valid_sid($sid);
    my $w = rc::watch();
    my $raw = defined $w ? util::read_file("$w/$sid/rulings/parent.json", 4096) : undef;
    my $j = defined $raw ? eval { jsonc::decode($raw) } : undef;
    if (ref $j eq 'HASH') {
        return 1 if $j->{unknown};
        return 0 if $j->{own};
        # round 23 (P5): a known parent, but a summary the fork copied that no document its pages read holds, as its
        # last render noted (rulings::copied_uncovered): those rulings are only in the summary too
        my $cr = util::read_file("$w/$sid/rulings/copied.json", 65536);
        my $cj = defined $cr ? eval { jsonc::decode($cr) } : undef;
        return 1 if ref $cj eq 'HASH' && defined $cj->{open} && !ref $cj->{open} && $cj->{open} =~ /\A[1-9][0-9]{0,2}\z/;
        my $ps = $j->{parent};
        return 0 if defined $ps && !ref $ps && args::valid_sid($ps) && !args::reserved_sid($ps) && $ps ne $sid;
    }
    my $lin = eval { lineage($sid) };
    return ref $lin eq 'HASH' && ($lin->{lineage_reason} // '') eq 'fork' ? 1 : 0;
}

# rulings_unfiled(sid) -> the count of the owner's unfiled messages as the last rulings check of a
# saved summary or handoff left it (<watch>/<sid>/rulings/unfiled.json, lib/rulingshealth.pm: every
# main PostCompact and handoff publish), or undef when no such check ran (no saved summary or
# handoff of this session was read). Verdict 5 rule 5 (R5V-01): the compaction words let a summary
# leave rows to the pages only when this is 0 (lib/assemble.pm rulings_main_tokens), and VERDICT-21 rule 1 only while
# the pages reached the model too (rulingspages::delivered).
#
# Verdict 9 rule 5 (P5; RDC9-02): the count is read only when its check is newer than the transcript's newest
# compaction (count_fresh), so a count written before compactions it did not see (made while the setting was off,
# when nothing marks it stale) reads as no count. `$tpath`: the transcript (else the session's own, found from the
# payload or the working folder); with none found the count reads as none.
sub rulings_unfiled {
    my ($sid, $tpath) = @_;
    return undef unless defined $sid && !ref $sid && args::valid_sid($sid);
    my $w = rc::watch();
    my $raw = defined $w ? util::read_file("$w/$sid/rulings/unfiled.json", 65536) : undef;
    my $j = defined $raw ? eval { jsonc::decode($raw) } : undef;
    # a check that read the transcript (self-attack set 2: a publish with no transcript counts 0
    # without reading a message)
    return undef unless ref $j eq 'HASH' && ($j->{v} // 0) == 1 && ($j->{sid} // '') eq $sid && $raw =~ /"read"\s*:\s*true\s*[,}]/;
    # a JSON number only, as the mod's resume.ts rulingsFiled reads it (self-attack sets 1 and 2: a
    # string "0" is no count; 0.0 is 0)
    # (self-attack set 3: the top-level count and read mark, as the mod reads them; the raw text
    # holds them as a JSON number and a JSON true)
    my ($n, $rd) = ($j->{count}, $j->{read});
    return undef unless ref $rd eq 'jsonc::Bool' && "$rd" eq 'true';
    return undef unless defined $n && !ref $n && $n =~ /\A-?[0-9]/
                     && $raw =~ /"count"\s*:\s*(-?(?:0|[1-9][0-9]{0,8})(?:\.[0-9]+)?(?:[eE][+-]?[0-9]{1,3})?)\s*[,}]/ && $1 == $n;
    $tpath = rulings_transcript($sid, $j) unless defined $tpath && $tpath ne '' && -f $tpath;
    return undef unless count_fresh($j, $tpath);
    # (in list context, the transcript the count was read against too: the delivery reader reads the same one)
    return wantarray ? (0 + $n, $tpath) : 0 + $n;
}

# rulings_transcript(sid, count record) -> the transcript the count's check read (its `tp`), else the session's own as
# gsd::transcript_path finds it from the working folder, else undef
sub rulings_transcript {
    my ($sid, $j) = @_;
    my $t = ref $j eq 'HASH' && defined $j->{tp} && !ref $j->{tp} ? util::fsb($j->{tp}) : undef;
    return $t if defined $t && $t ne '' && -f $t;
    return eval { require "gsd.pm"; gsd::transcript_path($sid, undef, eval { require Cwd; Cwd::getcwd() }) };
}

# count_fresh(count record, transcript path) -> 1 when no main compact_boundary row lies in the transcript past the
# bytes the count's check read (`ts`), apart from the boundary of the compaction a PostCompact check ran in (`pc`)
# when the check had not read it yet (`own` false: Claude Code writes it after that hook): the first one past those
# bytes, with no message or reply before it. Anything else reads not fresh: no transcript, one shorter than the check
# read, a record with no `ts` (an earlier version's), more than $COUNT_SCAN_MAX bytes to read. Nothing is written, so
# the setting's off path stays as it was, and the compactions made while it was off are still found.
#
# Verdict 10 rule 3 (P5; RDC10-03): and only when its check is newer than the session's newest saved handoff and
# summary copy. The check notes the session's documents it ran with (`ds`, doc_set: how many, and the newest one's
# date; no text); a document saved after it (a handoff or copy saved while the setting was off, or one whose check
# never finished) changes that, so every reader (PreCompact, the mod's `rulings filed`, status) reads the count
# stale until a check runs. A record with no `ds` (an earlier version's) reads stale.
our $COUNT_SCAN_MAX = 64 * 1024 * 1024;
# doc_set(sid) -> `<n>:<epoch>`: the number of the session's saved main summary copies and own handoffs (as
# copies::session_copies and copies::session_handoffs list them, a noted summary once: below) and the newest one's
# date in epoch seconds (0 for none), or undef when they cannot be listed
# Round 12 (RDC11-04, the root's ruling): a main summary a PostCompact check noted (rulings::stash_notes: its id6 and
# sha256) is one document whether its stash is still pending or a saved copy holds it (copies::copy_sha, the summary's
# own sha256): such a copy counts at the note's date, and a pending stash that no copy holds yet counts once at that
# date. So the classic copy a Stop saves from the stash the check already read leaves the set as it was, and the count
# stays fresh on both paths. A copy of any other summary, a handoff, a note that ages out, or a stash that goes with no
# copy holding it changes the set: the count reads stale (fail safe).
sub doc_set {
    my ($sid) = @_;
    return undef unless defined $sid && !ref $sid && args::valid_sid($sid);
    my ($c, $h, $n) = eval { require "copies.pm"; require "rulings.pm";
                             (copies::session_copies($sid, 'main'), copies::session_handoffs($sid), rulings::stash_notes($sid)) };
    return undef if $@ || ref $c ne 'ARRAY' || ref $h ne 'ARRAY';
    my @notes = ref $n eq 'ARRAY' ? @$n : ();
    my (%held, @e);
    for my $x (@$c) {
        my $t = int($x->{epoch} // 0);
        # (a copy is matched only when saved after the note, as rulings::_stash_docs matches them)
        if (my @m = grep { $t >= $_->{epoch} - 2 } @notes) {
            my ($sha) = copies::copy_sha($x->{path});
            if (defined $sha && (my ($k) = grep { $_->{sha} eq $sha } @m)) { $t = int($k->{epoch}); $held{ $k->{id6} } = 1 }
        }
        push @e, $t;
    }
    push @e, map { int($_->{epoch} // 0) } @$h;
    my $w = rc::watch();
    for my $k (@notes) {
        next if $held{ $k->{id6} } || !defined $w;
        my $p = "$w/$sid/pending/$k->{id6}.post.md";
        push @e, int($k->{epoch}) if -f $p && !-l $p;
    }
    my $e = 0;
    for (@e) { $e = $_ if $_ > $e }
    return scalar(@e) . ":$e";
}
sub count_fresh {
    my ($j, $tpath) = @_;
    return 0 unless ref $j eq 'HASH';
    my $ts = $j->{ts};
    return 0 unless defined $ts && !ref $ts && $ts =~ /\A[0-9]{1,15}\z/;
    my $ds = $j->{ds};
    return 0 unless defined $ds && !ref $ds && $ds =~ /\A[0-9]{1,6}:[0-9]{1,12}\z/;
    return 0 unless defined $tpath && !ref $tpath && $tpath ne '' && -f $tpath;
    my $size = -s _;
    # (round 10 lane B self-attack set 1 on rule 5: a count read from another transcript file says nothing of this one;
    # the same file under another path, a link, is the same transcript)
    my $tp = defined $j->{tp} && !ref $j->{tp} ? util::fsb($j->{tp}) : undef;
    return 0 unless defined $tp && $tp ne '';
    if ($tp ne $tpath) {
        my @a = stat $tp;
        my @b = stat $tpath;
        return 0 unless @a && @b && $a[0] == $b[0] && $a[1] == $b[1];
    }
    return 0 if $size < $ts;
    return _docs_same($j, $ds) if $size == $ts;
    return 0 if $size - $ts > $COUNT_SCAN_MAX;
    open(my $fh, '<:raw', $tpath) or return 0;
    seek($fh, $ts, 0) or return 0;
    my $tr = sub { my ($v) = @_; return ref $v && "$v" eq 'true' ? 1 : 0 };
    my $left = $tr->($j->{pc}) && !$tr->($j->{own}) ? 1 : 0;
    my $said = 0;
    while (defined(my $line = <$fh>)) {
        my $side = $line =~ /"isSidechain"\s*:\s*true/ ? 1 : 0;
        if (index($line, 'compact_boundary') >= 0 && !$side && transcript::boundary($line)) {
            return 0 unless $left && !$said;
            $left = 0;
            next;
        }
        $said = 1 if !$said && !$side && $line =~ /"type"\s*:\s*"(?:user|assistant)"/;
    }
    close $fh;
    return _docs_same($j, $ds);
}
# _docs_same(count record, its ds) -> 1 when the session's documents are the set its check ran with
sub _docs_same {
    my ($j, $ds) = @_;
    my $now = doc_set($j->{sid});
    return defined $now && $now eq $ds ? 1 : 0;
}

# records_for(sid) -> {n, live => [records with no ended- twin], all => [every live- record],
# newest => record | undef}: the per-process records of one session (file names by sid8, the full
# id checked inside).
sub records_for {
    my ($sid) = @_;
    my $sid8 = substr($sid // '', 0, 8);
    my (%ended, @live, $newest, $newest_t);
    my $n = 0;
    my %seen;
    for my $pf (_pid_files()) {
        my ($fd, $f) = @$pf;
        next unless $f =~ /^(\d+-\d+)\.(live|ended)-\Q$sid8\E\.json$/;
        my ($key, $kind) = ($1, $2);
        next if $seen{$f}++;    # the same record in both roots counts once
        my $raw = util::read_file("$fd/$f") // next;
        my $j = eval { jsonc::decode($raw) };
        next unless ref $j eq 'HASH' && ($j->{session_id} // '') eq $sid;
        $n++;
        if ($kind eq 'ended') { $ended{$key} = 1; next }
        push @live, { %$j, _key => $key };
        my $t = util::parse_iso($j->{ts} // '') // 0;
        ($newest, $newest_t) = ($j, $t) if !defined $newest_t || $t >= $newest_t;
    }
    return { n => $n, live => [grep { !$ended{ $_->{_key} } } @live], all => \@live, newest => $newest };
}

# own_start(sid) -> {since, until, coarse} | undef: from when a row of sid's transcript can be
# sid's own (forks re-ask). The session's live-
# records (SessionStart writes one before the session writes a row of its own; a launch prompt's
# row may follow it within the same second). Rows that a fork, a `--fork-session` resume or a
# background copy carried over keep the parent's times, all before the first record.
#   - Every record in milliseconds (Time::HiRes present): {since => the earliest, until => the
#     same, coarse => 0}: a row at or after it is own by time.
#   - A record without a fraction (a perl without Time::HiRes, or an older record) names only
#     its second S, and the session may have started anywhere in it: {since => S, until => the
#     next whole second (or an earlier millisecond record), coarse => 1}. A row at or after
#     `until` is own by time; a row in [since, until) is own only by the order rule of
#     transcript::quotes_found: a typed user row that comes after one of this
#     session's SessionStart hook rows (stamped in or after S), with no older row between them.
#     Time alone never makes such a row own, so no clock resolution can let a copy count.
# undef: no record (nothing can be shown to be own).
sub own_start {
    my ($sid) = @_;
    return undef unless defined $sid && !ref $sid && $sid ne '';
    my ($fine, $coarse);
    for my $r (@{ records_for($sid)->{all} || [] }) {
        my $ts = $r->{ts};
        next unless defined $ts && !ref $ts;
        my $e = util::parse_iso($ts) // next;
        if ($ts =~ /T\d\d:\d\d:\d\d\.\d/) { $fine = $e if !defined $fine || $e < $fine }
        else { my $s = int($e); $coarse = $s if !defined $coarse || $s < $coarse }
    }
    return undef unless defined $fine || defined $coarse;
    return { since => $fine, until => $fine, coarse => 0 } if !defined $coarse || (defined $fine && $fine <= $coarse);
    my $until = $coarse + 1;
    $until = $fine if defined $fine && $fine < $until;
    return { since => $coarse, until => $until, coarse => 1 };
}

# own_since(sid) -> epoch | undef: the time from which every row of sid's transcript is own by
# time alone (own_start's `until`).
sub own_since {
    my ($sid) = @_;
    my $s = own_start($sid) or return undef;
    return $s->{until};
}

# first_row(sid_dir, classic stream, mod stream) -> epoch of the session's first record, or undef
# (0.1.4: the one definition core's order canary, reconcile::cutoff, and the watcher's history
# skip, watch::rules::observed_from, both take). Per stream, the first row among its first
# FIRST_ROW_LINES that is not a row a Stop writes itself (OWN_STOP_ROWS: the watcher's sweep,
# sweep_partial, watch_error, precompute_or_failed and core's stop_timing); the earliest of the two
# streams. A session whose streams hold only such rows (the plugin loaded mid-session, its first
# hook a Stop) starts at the earliest of them; one with no row at all at the earliest `ts` of its
# classic-alive.json and mod-alive.json. The streams are append-only, so their first rows never
# change. Pure: reads files only (jsonc, util), no session context.
our @OWN_STOP_ROWS = qw(sweep sweep_partial watch_error precompute_or_failed stop_timing);
our $FIRST_ROW_LINES = 64;
sub first_row {
    my ($sid_dir, @streams) = @_;
    require jsonc;
    require util;
    my %own = map { $_ => 1 } @OWN_STOP_ROWS;
    my ($best, $own);
    for my $p (@streams) {
        next unless defined $p && !ref $p && -f $p && !-l $p;
        open(my $fh, '<:raw', $p) or next;
        my $n = 0;
        while (defined(my $line = <$fh>)) {
            last if ++$n > $FIRST_ROW_LINES;
            (my $raw = $line) =~ s/[\r\n]+\z//;
            my $r = eval { jsonc::decode($raw) };
            next unless ref $r eq 'HASH' && defined $r->{ts} && !ref $r->{ts};
            my $t = util::parse_iso($r->{ts}) // next;
            my $ev = defined $r->{ev} && !ref $r->{ev} ? $r->{ev} : '';
            if ($own{$ev}) { $own = $t if !defined $own || $t < $own; next }
            $best = $t if !defined $best || $t < $best;
            last;
        }
        close $fh;
    }
    return $best // $own if defined $best || defined $own;
    return undef unless defined $sid_dir && !ref $sid_dir;
    my $alive;
    for my $f ("$sid_dir/classic-alive.json", "$sid_dir/mod-alive.json") {
        next unless -f $f && !-l $f;
        my $raw = util::read_file($f);
        my $j = defined $raw ? eval { jsonc::decode($raw) } : undef;
        my $e = ref $j eq 'HASH' && defined $j->{ts} && !ref $j->{ts} ? util::parse_iso($j->{ts}) : undef;
        $alive = $e if defined $e && (!defined $alive || $e < $alive);
    }
    return $alive;
}

# record_live(record) -> 1 when a live- record with no ended- twin still counts as live
# (liveness): a record of this host whose pid is gone or runs with
# another start time counts as ended (a crash). A record with no host field (written before
# the host field) or of another host counts as live: only an ended- record ends it (fail
# closed). The literal reading (only an ended- record) is `return 1` here.
sub record_live {
    my ($rec) = @_;
    my $h = $rec->{host};
    return 1 unless defined $h && !ref $h && $h ne '' && $h eq identity::host();
    return identity::alive($rec->{pid}, $rec->{pid_lstart}) ? 1 : 0;
}

# prune_records(now, max) -> the number of per-process records unlinked. lib/plugver.pm runs it
# with the daily load prune, under that prune's lock, on a process's first start. Kept, per
# session id (read from the record; sid8 groups with a single live- record are not read):
#   - the earliest live- record, with milliseconds and without (own_start reads both kinds, so
#     its since and until stay; a resumed session's words typed in an earlier process keep
#     counting), and their ended- twins;
#   - every record of a session whose <watch>/<sid>/pending/ holds a stash (ended() needs a
#     record, else no other session ever finishes it);
#   - every record of a process that may still run: identity::key_live over one
#     identity::start_epochs call (a start that cannot be read counts as running); a record of
#     another host, or with none, counts as running (record_live);
#   - a record that cannot be read, or whose ts cannot.
# Dropped: the other live- records dated over $RECORDS_AGE_S ago, oldest first, at most max files
# a run, each with its ended- twin when that is as old (else the pair stays). Only the effective
# root's folder: a legacy root is never written.
our $RECORDS_AGE_S = 7 * 86400;
sub prune_records {
    my ($now, $max) = @_;
    return 0 unless defined $max && $max > 0;
    my $d = by_pid();
    my (%by8, %names);
    for my $f (util::list_dir($d)) {
        next unless $f =~ /\A(\d+-\d+)\.(live|ended)-([^.\/]+)\.json\z/;
        $names{$f} = 1;
        push @{ $by8{$3} }, [$1, $f] if $2 eq 'live';
    }
    my $host = identity::host();
    my $w = rc::watch();
    my (@cand, %pid);
    for my $s8 (sort grep { @{ $by8{$_} } > 1 } keys %by8) {
        my %sess;
        for my $x (@{ $by8{$s8} }) {
            my $j = eval { jsonc::decode(util::read_file("$d/$x->[1]", 64 * 1024) // '') };
            next unless ref $j eq 'HASH' && defined $j->{session_id} && !ref $j->{session_id};
            my $ts = $j->{ts};
            my $t = defined $ts && !ref $ts ? util::parse_iso($ts) : undef;
            push @{ $sess{ $j->{session_id} } }, { key => $x->[0], name => $x->[1], s8 => $s8, t => $t, host => $j->{host},
                                                   fine => (defined $t && $ts =~ /T\d\d:\d\d:\d\d\.\d/ ? 1 : 0) };
        }
        for my $sid (sort keys %sess) {
            my @r = @{ $sess{$sid} };
            next if @r < 2;
            next if defined $w && args::valid_sid($sid) && orphans::stash_files("$w/$sid");
            my ($ef, $ec);
            for my $r (grep { defined $_->{t} } @r) {
                if ($r->{fine}) { $ef = $r if !$ef || $r->{t} < $ef->{t} }
                else { $ec = $r if !$ec || int($r->{t}) < int($ec->{t}) }
            }
            for my $r (@r) {
                next if ($ef && $r == $ef) || ($ec && $r == $ec);
                next unless defined $r->{t} && $now - $r->{t} > $RECORDS_AGE_S;
                next unless defined $r->{host} && !ref $r->{host} && $r->{host} eq $host;
                push @cand, $r;
                $pid{$1} = 1 if $r->{key} =~ /\A(\d+)-/;
            }
        }
    }
    return 0 unless @cand;
    my $st = identity::start_epochs([sort { $a <=> $b } keys %pid]);
    my $n = 0;
    for my $r (sort { $a->{t} <=> $b->{t} || $a->{name} cmp $b->{name} } @cand) {
        next if identity::key_live($r->{key}, $st);
        my @go = ($r->{name});
        my $tw = "$r->{key}.ended-$r->{s8}.json";
        if ($names{$tw}) {
            my $j = eval { jsonc::decode(util::read_file("$d/$tw", 64 * 1024) // '') };
            my $t = ref $j eq 'HASH' && defined $j->{ts} && !ref $j->{ts} ? util::parse_iso($j->{ts}) : undef;
            next unless defined $t && $now - $t > $RECORDS_AGE_S;
            push @go, $tw;
        }
        last if $n + @go > $max;
        $n += unlink map { "$d/$_" } @go;
    }
    return $n;
}

# ended(sid) -> 1 when another session may finish sid's stashes (eligible):
# sid has at least one per-process record and none of them is live. A session with no
# record at all is never touched.
sub ended {
    my ($sid) = @_;
    my $r = records_for($sid);
    return 0 unless $r->{n};
    return (grep { record_live($_) } @{ $r->{live} }) ? 0 : 1;
}

# live_peers() -> [{session_id, pid, pid_lstart, cwd, worktree}] : a session is
# live when its pid runs with the same start time and it has no ended- record (identity::alive: a
# start that cannot be read, or an alive-unknown Windows pid under MSYS or Cygwin, counts as live).
sub live_peers { return _live(_pid_files()) }

# live_in(by-pid folder) -> the same as live_peers, from one folder's records only
# (`migrate`: the sessions that still write in the old handoff root).
sub live_in {
    my ($d) = @_;
    return _live(map { [ $d, $_ ] } util::list_dir($d));
}

sub _live {
    my @pf = @_;
    my %ended;
    my @live;
    for my $pf (@pf) {
        if ($pf->[1] =~ /^(\d+-\d+)\.ended-([^.]+)\.json$/) { $ended{"$1/$2"} = 1; next }
    }
    my %seen;
    for my $pf (@pf) {
        my ($fd, $f) = @$pf;
        next unless $f =~ /^(\d+-\d+)\.live-([^.]+)\.json$/;
        next if $ended{"$1/$2"} || $seen{$f}++;
        my $raw = util::read_file("$fd/$f") // next;
        my $j = eval { jsonc::decode($raw) } or next;
        next unless ref $j eq 'HASH';
        next unless identity::alive($j->{pid}, $j->{pid_lstart});
        push @live, $j;
    }
    return \@live;
}

1;
