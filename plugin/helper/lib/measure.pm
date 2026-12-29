package measure;
# lib/measure.pm: facts measured by code (`measure --compact`, the
# measured block). Order: the plugin line when sessions started since run another plugin version
# than this session, or an install replaced this session's copy (0.1.3, 0.1.4, lib/plugver.pm;
# first, so the cap never cuts it and no git line sits under it: between the git header and its
# porcelain list the indented files read as its own); this session's GSD lines (lib/gsd.pm: from its own transcript, never
# from the worktree alone; none for a session that worked with neither GSD nor a driver skill;
# before the git header for the same reason, 0.1.4: between the header and its list the
# changed files read as the GSD line's); the git header line; the porcelain list (<= 20 lines);
# in-flight inventory (every listed id);
# evidence map (<= 8 rows from this compaction's checkpoint or sweep); the Queued: line when
# queue_cmd is set. <= 3,000 B, cut at a line boundary with `(+N lines)`: cap() keeps lines from the
# top, so it drops the Queued:, evidence, in-flight, approvals and porcelain lines, in that order,
# before a GSD line (on main the GSD lines came after the evidence map and were dropped first). With `--copy`
# the approvals lines of the summary follow the git and GSD lines (cmd/measure.pl
# checks them); without it there is none. Times are stamps (`In flight (sidecar 2026-10-21 14:05 +0000)`).
use strict;
use warnings;
use utf8;

our $MAX = 3000;

# shown(text [, sid]): every time in a text the helper prints for the model goes to <watch>/<sid>/stamps.log, one line
# `<local ISO>\t<stamp>` each, as `begin` and `stamp` write their stage's: the watcher takes a check time of a summary
# that is in neither log for a fabricated one (lib/watch/hooks.pm printed_stamps). An ISO time is noted as its stamp.
# Never fails its caller.
sub shown {
    my ($text, $sid) = @_;
    my $w = rc::watch();
    $sid //= rc::sid();
    return 0 unless defined $text && defined $w && defined $sid && $sid ne '';
    my (%t, @l);
    while ($text =~ /(?<![0-9])([0-9]{4}-[0-9]{2}-[0-9]{2})[ T]([0-9]{2}:[0-9]{2})(?::[0-9]{2}(?:\.[0-9]+)?)? ?(Z|[+-][0-9]{2}:?[0-9]{2})(?![0-9])/g) {
        my ($d, $m, $z) = ($1, $2, $3);
        $z = '+0000' if $z eq 'Z';
        $z =~ tr/://d;
        push @l, "$d $m $z" unless $t{"$d $m $z"}++;
    }
    return 0 unless @l;
    my $now = util::iso(util::now());
    return eval { util::append("$w/$sid/stamps.log", join('', map { "$now\t$_\n" } @l)) } ? 1 : 0;
}

sub git_lines {
    my ($g) = @_;
    return ('git: not measured (timeout)') if $g->{status} eq 'timeout';
    return ('git: unavailable') if $g->{status} eq 'unavailable';
    return ('git: not a repository') if $g->{status} eq 'not-git';
    # With no upstream (a new local branch, a detached HEAD) or one whose ref is gone, the commits
    # not pushed are unknown: the line says so instead of `ahead 0` (the away digest's Basis reads
    # it).
    my $u = $g->{upstream} // 'set';
    my $l = sprintf('git: branch %s · HEAD %s · %d changed · %s%s',
                    $g->{branch} // '(detached)', $g->{head} // '-', $g->{count},
                    $u eq 'none' ? 'no upstream' : $u eq 'gone' ? 'upstream gone' : sprintf('ahead %d behind %d', $g->{ahead}, $g->{behind}),
                    $g->{op} ? " · $g->{op} in progress" : '');
    my @out = ($l);
    push @out, map { "  $_" } @{ $g->{porcelain} || [] };
    push @out, sprintf('  (+%d more)', $g->{count} - 20) if $g->{count} > 20;
    return @out;
}

sub inflight_lines {
    my ($slot) = @_;
    return ('In flight: not listed (no sidecar yet)') unless $slot;
    my @t = @{ $slot->{tasks} || [] };
    my @c = @{ $slot->{crons} || [] };
    return ('In flight (sidecar ' . util::stamp(util::parse_iso($slot->{ts} // '') // util::now()) . '): nothing listed') unless @t || @c;
    my @out = ('In flight (sidecar ' . util::stamp(util::parse_iso($slot->{ts} // '') // util::now()) . '):');
    for my $x (@t) {
        my $line = "  $x->{id} · $x->{type} · $x->{status}";
        if (defined $x->{output_path}) { $line .= " · output $x->{output_path} (" . (-e $x->{output_path} ? 'exists' : 'missing') . ')' }
        push @out, $line;
    }
    push @out, "  $_ · cron · scheduled" for @c;
    return @out;
}

# 0.1.3 version skew (lib/plugver.pm): one line, only when sessions started since this session
# run another plugin version, or (0.1.4) an install replaced this session's copy;
# /reload-plugins is the user's command, so the model relays it.
sub plugin_lines {
    my $l = plugver::line();
    return defined $l ? ("plugin: $l (tell the user)") : ();
}

sub evidence_lines {
    my ($rows) = @_;
    my @r = grep { $_->{status} =~ /^(copied|redacted|dup|ref-only)$/ } @{ $rows || [] };
    return () unless @r;
    my @out = ('Evidence (automatic copies):');
    for my $x (@r[0 .. ($#r > 7 ? 7 : $#r)]) {
        push @out, sprintf('  %s → %s (%s)', $x->{origin}, util::abbrev($x->{copy} // '-'), $x->{status});
    }
    push @out, sprintf('  (+%d more)', @r - 8) if @r > 8;
    return @out;
}

# gsd_lines(gsd::session result) -> its lines (none for a session without GSD or a driver).
sub gsd_lines {
    my ($g) = @_;
    return () unless ref $g eq 'HASH' && ref $g->{lines} eq 'ARRAY';
    return @{ $g->{lines} };
}

# The GSD scan's budget inside a measure: at most gsd::$SCAN_MS, never past the caller's deadline.
sub gsd_session {
    my ($sid, $cwd, $wt, $transcript, $ms) = @_;
    return { status => 'timeout', lines => ['GSD: not measured (timeout)'] } if $ms < 100;
    my $sid_dir = rc::sid_dir();
    return eval { gsd::session(sid => $sid, transcript => $transcript, cwd => $cwd, worktree => $wt,
                               cache_dir => (defined $sid_dir && -d $sid_dir ? $sid_dir : undef), budget_ms => $ms) }
        // { status => 'unread', lines => [] };
}

sub cap {
    my ($lines, $max, %o) = @_;
    $max //= $MAX;
    my @l = @$lines;
    my $text = join("\n", @l);
    my $len = do { my $c = $text; utf8::encode($c) if utf8::is_utf8($c); length $c };
    return $text if $len <= $max;
    my @keep;
    my $size = 0;
    for my $i (0 .. $#l) {
        my $c = $l[$i];
        utf8::encode($c) if utf8::is_utf8($c);
        my $tag = sprintf('(+%d lines)', @l - $i);
        last if $size + length($c) + 1 + length($tag) > $max;
        push @keep, $l[$i];
        $size += length($c) + 1;
    }
    # 0.1.20 (design §3.2, I-34; with named): the note names what it cut, `(+N lines cut: A, B; ...)`.
    # The lines kept are the same as with the short note; the named note may run past $max by its
    # own length, so naming a cut never cuts one more line.
    push @keep, $o{named} ? cut_note(\@l, scalar @keep, $o{named}) : sprintf('(+%d lines)', @l - @keep);
    return join("\n", @keep);
}

# cut_note([lines], first cut index, command) -> `(+N lines cut: Queued, git; `<command>` prints
# them)`: the labels of the lines from the index on, each once (a line's label: the words before
# its first colon or parenthesis; an indented line takes the label of the line it sits under), at
# most $CUT_LABELS_MAX characters of them (`, …` past that).
our $CUT_LABELS_MAX = 160;
sub _label { my ($l) = @_; return $l =~ /\A([A-Za-z][A-Za-z0-9 \/_.-]{0,40}?)\s*[:(]/ ? $1 : undef }
sub cut_note {
    my ($lines, $from, $cmd) = @_;
    my $cut = [ @$lines[ $from .. $#$lines ] ];
    my $cur;
    for my $i (0 .. $from - 1) { my $x = $lines->[$i] =~ /\A\S/ ? _label($lines->[$i]) : undef; $cur = $x if defined $x }
    my (%seen, @w);
    for my $l (@$cut) {
        my $x = $l =~ /\A\S/ ? _label($l) : undef;
        $cur = $x if defined $x;
        my $w = defined $x ? $x : $l =~ /\A\s/ && defined $cur ? $cur : 'line';
        push @w, $w unless $seen{$w}++;
    }
    my $names = '';
    for my $x (@w) {
        my $next = length $names ? "$names, $x" : $x;
        if (length($next) > $CUT_LABELS_MAX) { $names .= ', …'; last }
        $names = $next;
    }
    return sprintf('(+%d %s cut: %s; `%s` prints %s)', scalar @$cut, (@$cut == 1 ? 'line' : 'lines'), $names, $cmd, (@$cut == 1 ? 'it' : 'them'));
}

our %SCAN_STATUS = (full => 'copied', redacted => 'redacted', excerpt => 'redacted', 'ref-only' => 'ref-only', withheld => 'withheld');

# Rows of the sweep that claimed swept/<nonce6> for this nonce, from its MANIFEST.tsv.
sub _sweep_rows {
    my ($sid_dir, $nonce) = @_;
    my $claim = util::read_file("$sid_dir/swept/" . substr($nonce, 0, 6)) // return undef;
    my ($n, $dest) = $claim =~ /^([0-9a-f]{8})?\t([^\n]+)/ or return undef;
    return undef unless defined $n && $n eq $nonce && -d $dest;
    my $m = util::text(util::read_file("$dest/MANIFEST.tsv")) // return [];
    my @rows;
    for my $l (split /\n/, $m) {
        my ($copy, $origin, undef, undef, undef, undef, undef, $scan) = split /\t/, $l;
        next unless defined $scan && $SCAN_STATUS{$scan} && $copy ne 'copy_path';
        push @rows, { origin => $origin, copy => ($copy eq '-' ? undef : $copy), status => $SCAN_STATUS{$scan} };
    }
    return \@rows;
}

# Evidence rows of this compaction: its checkpoint, else its sweep (the after-step's or
# PostCompact's); with no nonce, this session's newest checkpoint.
sub _evidence_rows {
    my ($sid_dir, $nonce) = @_;
    if ($nonce && !-f "$sid_dir/checkpoint/$nonce.json") { return _sweep_rows($sid_dir, $nonce) // [] }
    my @files = $nonce ? ("$sid_dir/checkpoint/$nonce.json") : map { "$sid_dir/checkpoint/$_" }
                reverse sort { (stat "$sid_dir/checkpoint/$a")[9] <=> (stat "$sid_dir/checkpoint/$b")[9] }
                grep { /\.json$/ } util::list_dir("$sid_dir/checkpoint");
    for my $f (@files) {
        my $raw = util::read_file($f) // next;
        my $j = eval { jsonc::decode($raw) } or next;
        return $j->{evidence_rows} if ref $j eq 'HASH' && ref $j->{evidence_rows} eq 'ARRAY';
        return [map { { origin => $_->{origin}, copy => $_->{copy}, status => $_->{status} } } @{ $j->{evidence_map} || [] }]
            if ref $j eq 'HASH';
    }
    return [];
}

# compact(sid, cwd, nonce, %o{git => result, lane => result, budget_ms => N, transcript => path,
#   gsd => gsd::session result}) -> text (<= 3,000 B)
# One budget for every step that waits (git 2 s, queue 3 s at most): a step that would
# start with too little time left is skipped (git reads `not measured (timeout)`, the
# Queued: line is left out), so a hook caller stays inside its own timeout.
our $BUDGET_MS = 7000;

sub compact {
    my ($sid, $cwd, $nonce, %o) = @_;
    my $t0 = util::clock_ms();
    my $deadline = $t0 + ($o{budget_ms} // $BUDGET_MS);
    my $left = sub { my ($cap) = @_; my $l = $deadline - util::clock_ms(); return $l > $cap ? $cap : $l };
    util::trace('measure');
    my $sid_dir = rc::sid_dir();
    my $g = $o{git} || ($left->(2000) >= 200 ? git::measure($cwd, $left->(2000)) : { status => 'timeout' });
    my @gl = git_lines($g);
    my $wt = $o{worktree} // $g->{toplevel};
    $wt //= git::where($cwd, $left->(2000))->{toplevel} if $g->{status} eq 'ok' && $left->(2000) >= 200;
    # The GSD lines go before the git header line: the cap (it keeps lines from the top) cuts every
    # later line (Queued:, evidence, in flight, approvals, porcelain) before them, so the re-enter
    # command survives, and the git header stays right above its porcelain list (0.1.4).
    my @l = (plugin_lines(), gsd_lines($o{gsd} // gsd_session($sid, $cwd, $wt, $o{transcript}, $left->($gsd::SCAN_MS))), @gl);
    push @l, @{ $o{approvals} } if ref $o{approvals} eq 'ARRAY';
    push @l, inflight_lines(defined $sid_dir ? sidecar::newest($sid_dir) : undef);
    push @l, evidence_lines($o{evidence_rows} || (defined $sid_dir ? _evidence_rows($sid_dir, $nonce) : []));
    my $lane = $o{lane};
    if (!$lane && defined rc::val('queue_cmd') && rc::val('queue_cmd') ne '' && $left->(3000) >= 200) {
        $lane = queue::lane($sid, rc::val('queue_cmd'), $left->(3000));
    }
    push @l, $lane->{queued_line} if $lane && $lane->{queued_line};
    # 0.1.20 (design §3.2, I-34; named, for the resume block, with the rulings setting on): the cap
    # names the lines it cuts and the command that prints them all (`--all`: no cap). The
    # checkpoint's block for the summarizer keeps the short note.
    my $named = $o{named} ? cut_cmd($sid) : undef;
    my $text = $o{all} ? join("\n", @l) : cap(\@l, $o{max} // $MAX, (defined $named ? (named => $named) : ()));
    my $bytes = do { my $c = $text; utf8::encode($c) if utf8::is_utf8($c); length $c };
    rc::emit('measure', [bytes => $bytes, ms => util::clock_ms() - $t0]) unless $o{quiet};
    return $text;
}

# cut_cmd(sid) -> the command a cut note names, or undef (the rulings setting off, its default, or
# not read: the earlier release's `(+N lines)`; no store word: the note has no command either way)
sub cut_cmd {
    my ($sid) = @_;
    my $v = eval { rc::val('rulings_pages') };
    return undef unless $v;
    return defined ctx::store_cmd() ? "<store> measure --sid $sid --compact --all" : undef;
}

# facts(sid, cwd, nonce, %o{transcript => path, budget_ms => N}) -> the measured lines of the block
# after a compaction that kept Claude Code's own form (`measure --compact --facts`), '' when none
# applies: a git operation in progress, the running background tasks, a live driver skill (its line
# with the command that starts it again) and where the summaries before this one are. What ran out of
# time says so ($NOT_MEASURED): no line would read as nothing to report. All rows: the block cuts them
# to its size.
our $NOT_MEASURED = 'Not measured (out of time): ';
sub facts {
    my ($sid, $cwd, $nonce, %o) = @_;
    my $t0 = util::clock_ms();
    my $deadline = $t0 + ($o{budget_ms} // $BUDGET_MS);
    my $left = sub { my ($cap) = @_; my $l = $deadline - util::clock_ms(); return $l > $cap ? $cap : $l };
    my $sid_dir = rc::sid_dir();
    my @l;
    my $g = $left->(2000) >= 200 ? git::measure($cwd, $left->(2000)) : { status => 'timeout' };
    push @l, sprintf('Git: %s in progress on %s.', $g->{op}, $g->{branch} // 'a detached HEAD') if ($g->{status} // '') eq 'ok' && $g->{op};
    push @l, $NOT_MEASURED . 'whether a merge or rebase is in progress.' if ($g->{status} // '') eq 'timeout';
    my $slot = defined $sid_dir ? sidecar::newest($sid_dir) : undef;
    my @run = grep { ($_->{status} // '') =~ /\A(?:running|pending)\z/i } @{ $slot ? $slot->{tasks} || [] : [] };
    if (@run) {
        push @l, 'Running when the last turn ended (' . util::stamp(util::parse_iso($slot->{ts} // '') // util::now()) . '):';
        push @l, map { "  $_->{id} · $_->{type} · $_->{status}" . (defined $_->{output_path} ? " · output $_->{output_path}" : '') } @run;
    }
    my $loop = gsd_session($sid, $cwd, $g->{toplevel}, $o{transcript}, $left->($gsd::SCAN_MS));
    push @l, ($loop->{status} // '') eq 'timeout' ? $NOT_MEASURED . 'whether a loop skill is running.' : grep { /^Active driver/ } gsd_lines($loop);
    my @old = grep { !defined $nonce || ($_->{fm}{nonce} // '') ne $nonce } @{ copies::session_copies($sid, 'main') };
    # A pointer holds no summary: its line names the transcript the summaries are in.
    if (my ($p) = grep { copies::is_pointer($_->{fm}) } reverse @old) {
        my $n = grep { copies::is_pointer($_->{fm}) } @old;
        my $tp = $p->{fm}{transcript_path};
        push @l, sprintf("Earlier summaries of this conversation: %d %s only in Claude Code's transcript%s (rows marked isCompactSummary).",
                         $n, ($n == 1 ? 'is' : 'are'), (defined $tp && !ref $tp && $tp ne '' ? ' ' . util::abbrev($tp) : ''));
        @old = grep { !copies::is_pointer($_->{fm}) } @old;
    }
    if (@old) {
        my $dir = util::dirname($old[-1]{path});
        my $n = grep { util::dirname($_->{path}) eq $dir } @old;
        push @l, sprintf('Earlier summaries of this conversation (read-only, %d %s from before this one): %s/*_%s_c*.md',
                         $n, ($n == 1 ? 'file' : 'files'), util::abbrev($dir), substr($sid, 0, 8));
    }
    my $text = join("\n", @l);
    my $bytes = do { my $c = $text; utf8::encode($c) if utf8::is_utf8($c); length $c };
    rc::emit('measure', [bytes => $bytes, ms => util::clock_ms() - $t0, facts => jsonc::true()]) unless $o{quiet};
    return $text;
}

# brief(sid, cwd, %o{git => result}) -> one line <= $BRIEF_MAX bytes for the `[idle-return]`
# context line: `git: <branch> @ <head>, dirty <n> · in flight: <n> running, <n> ended`. One git
# call (2 s at most) and the newest sidecar slot; nothing else.
our $BRIEF_MAX = 600;

sub brief {
    my ($sid, $cwd, %o) = @_;
    my $t0 = util::clock_ms();
    my $g = $o{git} || git::measure($cwd, 2000);
    my $st = $g->{status} // 'unavailable';
    my $gl = $st eq 'ok' ? sprintf('git: %s @ %s, dirty %d', $g->{branch} // '(detached)', $g->{head} // '-', $g->{count} // 0)
           : $st eq 'timeout' ? 'git: not measured (timeout)'
           : $st eq 'not-git' ? 'git: not a repository' : 'git: unavailable';
    my $sid_dir = rc::sid_dir();
    my $slot = defined $sid_dir ? sidecar::newest($sid_dir) : undef;
    my $fl = 'in flight: not listed';
    if ($slot) {
        my @t = @{ $slot->{tasks} || [] };
        my $run = grep { ($_->{status} // '') =~ /\A(?:running|pending)\z/i } @t;
        $fl = sprintf('in flight: %d running, %d ended', $run, @t - $run);
    }
    my $line = "$gl · $fl";
    my $bytes = do { my $c = $line; utf8::encode($c) if utf8::is_utf8($c); length $c };
    if ($bytes > $BRIEF_MAX) {
        $line = 'git: branch name too long · ' . $fl;
        $bytes = do { my $c = $line; utf8::encode($c) if utf8::is_utf8($c); length $c };
    }
    rc::emit('measure', [bytes => $bytes, ms => util::clock_ms() - $t0, brief => jsonc::true()]) unless $o{quiet};
    return $line;
}

1;
