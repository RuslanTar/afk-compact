package rulingspages;
# lib/rulingspages.pm: the rulings pages (owner-rulings design §4.2 step 1 and OD-1 (a), Stage 1).
#
# After a compaction, and at a resume, a fork, and a startup or /clear whose lineage the plugin
# proves, code shows the owner's rulings in force, rendered from the rulings index
# (lib/rulings.pm: the session's handoffs and saved summary copies), never from the summary:
#   - Pages of at most $PAGE_MAX characters (Claude Code turns hook text over 10,000 characters into
#     a file the model is not asked to read). $SS_PAGES go through SessionStart, one page per hook
#     command (`hook SessionStart --page N`); a page past them goes with the next prompt
#     (UserPromptSubmit, one page per prompt), up to $MAX_PAGES in all. Rows past that go as their
#     exact quoted words with subject words, never as bare ids, and what does not fit even so is
#     counted, with the command that prints it.
#   - Skip-fit (verdict 1, M11): a row that does not fit the page is skipped and the fit goes on
#     with the next row; no page is ever over its budget, and no row is ever cut.
#   - Page 1 opens with a factual header (where the rows come from, as of when, the precedence
#     rule: a newer message the owner typed wins, a summary line never overrides a checked ruling).
#   - Retired values: a value the owner replaced, from a Superseded link whose new value the
#     owner's words or the question they answered back (`D-n because of U-m` reads as U-m's).
#     Rendered `40 GB → 12 GB`; unbacked links are not shown as retired.
#   - Unresolved pairs: two rulings in force with other numbers in one unit and shared subject
#     words, linked by nothing: both ids and values, side by side, never "the newer holds".
#   - The owner's rulings in force, in full: rows the transcript check found as the owner's typing
#     or dialog answer; limits with values first, then limits by word only, then the rest (M9),
#     newest first in each. Then rows filed as the owner's that the check did not find as the
#     owner's words (unchecked, relayed, fragment, not found, no quote), each tagged. Then rows of
#     the session this one continues (the lineage-linked handoff), under their own label.
#   - Never asks, approvals (M8: an approval-like row, in any tier), decisions or options in full;
#     one count line names the open asks the record holds. An owner-checked row is a ruling by its
#     checked words whatever its form (round 4, P1: an owner-typed ask shows as a ruling, with the
#     summary writer's status as a `model says` note), and nothing is silently absent (P5): approvals
#     are named by id whatever a later status says, and this session's other rows (out of force,
#     or of no tier) by one id line with the command.
#   - No Stop block, and no request to restate anything to the owner.
# Delivery (cmd/hook.pl): pages.json in <sid_dir>/rulings holds what was rendered (a content hash,
# page sizes, row ids, the transcript offset) and what was found delivered: no ruling text sits in
# plugin state. A page stays owed until code finds its marker line in the transcript after that
# offset; the next main Stop logs `pages_delivered`, and the next prompt carries a page that was
# found missing (page 1 first) or that never fit the SessionStart pages.
use strict;
use warnings;
use utf8;

our $PAGE_MAX = 9500;
our $SS_PAGES = 3;
our $MAX_PAGES = 4;
# the whole SessionStart path (hook start to print) and the prompt hook's own work
our $DEADLINE_MS = 2000;
# kept free at the end of the last page for the quoted rows, the remainder line and the counts:
# a sixth of the page (1,583 characters of a 9,500-character page)
our $TAIL_SHARE = 6;
# the quoted form: a quote longer than this goes to the count
our $QUOTE_MAX = 300;
our $SPAN_MAX = 300;
# the delivery check reads at most this much of the transcript after the render's offset per call;
# a line longer than that is stepped over unread, up to $SKIP_MAX bytes of such lines per call
# (verdict 2 rule 10, SC2-04: one long row no longer stops the check for good)
our $SCAN_MAX = 16 * 1024 * 1024;
our $SKIP_MAX = 32 * 1024 * 1024;
# verdict 2 rule 10 (SC2-03): a page is carried with a prompt at most this many times per render;
# a page still not found after that is logged once as undelivered and never carried again
our $CARRY_MAX = 2;
our $V = 1;

sub sum0 { my $t = 0; $t += $_ for @_; return $t }

sub deadline_ms { return $DEADLINE_MS }
sub ss_pages { return $SS_PAGES }
sub page_max { return $PAGE_MAX }

# enabled() -> 1 only when the setting `rulings_pages` is true (off, its default since verdict 8 §9:
# experimental; every output is then the earlier release's byte for byte). No settings read (no run
# context) reads as the default, off.
sub enabled {
    my $v = eval { rc::val('rulings_pages') };
    return 0 unless defined $v;
    return $v ? 1 : 0;
}

# ---------------------------------------------------------------- the rows

# an owner-checked row's pinned owner time, else its stamp (verdict 3 rule 8: see rulings::_epoch)
sub _epoch {
    my ($r) = @_;
    for my $k ($r->{oc} ? qw(last at) : qw(stamp at first_seen)) {
        my $e = defined $r->{$k} ? util::parse_iso($r->{$k}) : undef;
        return $e if $e;
    }
    return 0;
}

sub _newest { return sort { _epoch($b) <=> _epoch($a) || ($b->{id} // '') cmp ($a->{id} // '') } @_ }

# in force: active, open or partly, in the pages and in every count alike (verdict 2 rule 1)
sub _in_force { return (($_[0]{state} // 'active') =~ /\A(?:active|open|partly)\z/) ? 1 : 0 }

# a ruling in force (rulings::derive `ruling`: an owner-checked row is one by its checked words, P1)
sub _ruling {
    my ($r) = @_;
    if (!exists $r->{ruling}) {
        return 0 unless ($r->{id} // '') =~ /(?:\A|:)U-[0-9]/;
        return 0 unless ($r->{kind} // 'constraint') eq 'constraint';
        return 0 if $r->{approval} || $r->{approval_like};
    }
    return 0 unless $r->{ruling} // 1;
    return _in_force($r);
}

# kept_out(row) -> 1 for a U- row that the approval test keeps out of the tiers and that the pages
# name by id (verdict 2 rules 2 and 3), whatever a later status line says of it (P5: a row named by
# id only stays named and counted).
sub _kept_out {
    my ($r) = @_;
    return 0 unless ($r->{id} // '') =~ /(?:\A|:)U-[0-9]/ && ($r->{kind} // 'constraint') =~ /\A(?:constraint|approval)\z/;
    return 0 unless $r->{approval} || $r->{approval_like};
    return 1;
}

# _model_done(row) -> 1 for an owner-checked ruling whose newest model word is `done` (a status
# line, the first filing's ask status, or a later filing's: `model says … done; unverified`).
sub _model_done {
    my ($r) = @_;
    return 0 unless $r->{oc};
    return 1 if ($r->{said} // '') =~ /\Adone\b/;
    my $x = $r->{rev};
    return 0 unless ref $x eq 'HASH' && defined $x->{text};
    my ($st) = rulings::_text_state(ledger::_text($x->{text}, { rulings::_opts() }));
    return $st eq 'done' ? 1 : 0;
}

# rows(index) -> {lim_v, lim_w, other, done, unchecked, foreign, tagged, kept, asks, out}: the rows of
# each tier, in order; done: the owner-checked rulings a summary line calls done (still in force,
# placed after every other owner-checked ruling and before the rows a summary filed unchecked, so they
# are the first of the owner's to go to the quoted tail when the pages run short: VERDICT-17 rule 2);
# kept: the approval-like rows named by id only; out: this session's other U- rows (P5: out
# of force, or of no tier), named by id.
sub rows {
    my ($ix) = @_;
    my (@lv, @lw, @o, @u, @f, @t, @k, @out, @dn, @fout);
    my $asks = 0;
    for my $r (@{ $ix->{rows} || [] }) {
        # an ask no check found as the owner's words (an owner-checked one is a ruling, P1)
        if (!defined $r->{ns} && !$r->{oc} && ($r->{kind} // '') eq 'ask' && ($r->{state} // '') =~ /\A(?:active|open|partly)\z/) { $asks++; next }
        if (_kept_out($r)) { push @k, $r; next }
        # P5: a U- row of this session in no tier, and a D- or X- row whose words the owner typed
        if (!_ruling($r)) {
            push @out, $r if !defined $r->{ns} && (($r->{id} // '') =~ /\AU-[0-9]/ || $r->{oc});
            # verdict 4 rule 9: another session's U- row out of force (a summary line there ended or
            # replaced it, never checked here) is named and counted
            push @fout, $r if defined $r->{ns} && ($r->{id} // '') =~ /:U-[0-9]/;
            next;
        }
        if (defined $r->{ns}) { push @{ $r->{tag} ? \@t : \@f }, $r; next }
        if (!$r->{authority}) { push @u, $r; next }
        # root ruling on P1: a ruling a summary line calls done stays in force, after every other row
        if (_model_done($r)) { push @dn, $r; next }
        my $by = $r->{limit_by} // '';
        push @{ $by eq 'value' ? \@lv : $by eq 'word' ? \@lw : \@o }, $r;
    }
    return { lim_v => [ _newest(@lv) ], lim_w => [ _newest(@lw) ], other => [ _newest(@o) ], done => [ _newest(@dn) ], unchecked => [ _newest(@u) ],
             foreign => [ _newest(@f) ], tagged => [ _newest(@t) ], kept => [ map { $_->{id} } @k ], asks => $asks,
             out => [ map { $_->{id} } @out ], fout => [ map { $_->{id} } @fout ] };
}

# ---------------------------------------------------------------- other sessions in the bucket
# Design OD-4 (b), Stage 1: a count line only (the tier with their rows is OD-4 (a), Stage 2). The
# rulings other sessions filed in this session's bucket: each other session's newest published
# handoff there (not imported, not a repository export; not the session this one continues, whose
# rows the pages show under their own label), its U- rulings in force, approvals left out. Never for
# a `<repo>/general` bucket, which mixes unrelated work. At most $OTHERS_MAX sessions, newest first.
our $OTHERS_MAX = 20;

# others(sid, bucket path) -> {n, sessions, list => [{sid, path, date, rows => [row…]}]}
sub others {
    my ($sid, $bucket) = @_;
    my $none = { n => 0, sessions => 0, list => [] };
    return $none unless defined $bucket && -d $bucket && util::basename($bucket) ne 'general';
    my $lin = eval { sessions::lineage($sid) };
    my $prev = ref $lin eq 'HASH' && ($lin->{lineage_reason} // '') =~ /\A(?:clear|handoff-resume|fork)\z/ ? ($lin->{previous_session_id} // '') : '';
    # a fork's parent: its documents are imported, never counted as another session's
    my $fp = eval { scalar rulings::fork_parent($sid) } // '';
    my %newest;
    for my $f (util::list_dir($bucket)) {
        next unless $f =~ /\A[0-9]{4}-[0-9]{2}-[0-9]{2}_[0-9]{2}-[0-9]{2}-[0-9]{2}_[0-9a-f]{8}_[^\/]+\.md\z/ && -f "$bucket/$f" && !-l "$bucket/$f";
        my $raw = util::read_file("$bucket/$f", 8192) // next;
        my ($fm) = frontmatter::read($raw . ($raw =~ /\n---\n/ ? '' : "\n---\n"));
        next unless $fm && ($fm->{kind} // '') eq 'handoff';
        my $os = $fm->{session_id};
        next unless defined $os && !ref $os && args::valid_sid($os) && $os ne $sid && $os ne $prev && $os ne $fp;
        next if (defined $fm->{imported_from} && $fm->{imported_from} ne '') || ($fm->{export} // '') eq 'repo';
        my $e = util::parse_iso($fm->{date} // '') // 0;
        $newest{$os} = { sid => $os, path => "$bucket/$f", date => $fm->{date}, epoch => $e } if !$newest{$os} || $e > $newest{$os}{epoch};
    }
    my @s = sort { $b->{epoch} <=> $a->{epoch} || $a->{sid} cmp $b->{sid} } values %newest;
    splice @s, $OTHERS_MAX if @s > $OTHERS_MAX;
    my ($n, @list) = (0);
    for my $x (@s) {
        my $l = rulings::_load({ path => $x->{path}, kind => 'handoff' }) // next;
        my $ix = rulings::build([$l]);
        my @r = grep { _ruling($_) && !defined $_->{ns} } @{ $ix->{rows} || [] };
        next unless @r;
        $n += @r;
        push @list, { %$x, rows => \@r };
    }
    return { n => $n, sessions => scalar @list, list => \@list };
}

# others_line(others, store, sid) -> the count line, or ''.
sub others_line {
    my ($o, $store, $sid) = @_;
    return '' unless ref $o eq 'HASH' && $o->{n};
    my $who = $o->{sessions} == 1 ? 'another session' : "$o->{sessions} other sessions";
    return "Not in these pages: $who in this bucket filed $o->{n} " . ($o->{n} == 1 ? 'ruling' : 'rulings')
         . (defined $store ? " (`$store rulings show --sid $sid --bucket` prints them)" : '') . '.';
}

my %PROV = (unchecked => 'not checked yet', no_quote => 'no quoted words', not_found => 'not found in the transcript',
            relayed => "not the owner's typing (a relay, an SDK prompt or a tool result)", fragment => 'fragment of a sentence',
            pasted => "not the owner's own words (pasted, quoted or taken back in his message)");

sub _day { my ($s) = @_; return defined $s && $s =~ /\A([0-9]{4}-[0-9]{2}-[0-9]{2})[T ]([0-9]{2}:[0-9]{2})/ ? "$1 $2" : undef }

# row_line(row, tier, sid8) -> the row's line, with what code knows after ` · `. Verdict 4 rule 1: an
# owner-checked row prints its checked facts only (id, quoted words, a checked question), then the
# plugin's notes, then one `model says: …; unverified` note with everything its filings say beyond
# them. Any other row prints as filed (never cut); rule 9: another session's row says it is not
# checked.
# Verdict 10 rule 1's cost measure (the root's ruling): a row whose words are a message of the owner that a row placed
# above on the same page already printed names that row, $same, instead of printing the message again, with its own
# question, notes and `model says` note.
# _printed(row) -> the owner's words an owner-checked row prints: its words of record, else its exact quoted words
sub _printed {
    my ($r) = @_;
    return undef unless $r && $r->{oc};
    my $w = defined $r->{us} ? $r->{uw} : rulings::quote_of($r->{text} // '');
    return defined $w && length $w ? $w : undef;
}
sub row_line {
    my ($r, $tier, $sid8, $same, $reps) = @_;
    my $t;
    my $w = defined $same ? _printed($r) : undef;
    if (defined $w) {
        (my $c = rulings::checked_text($r)) =~ s/\A"\Q$w\E"/(the same words of the owner as $same, above)/;
        $t = rulings::id_label($r->{id}) . ': ' . $c;
    }
    elsif ($r->{oc}) { $t = rulings::oc_line($r) }
    else { ($t = rulings::row_text($r) // (rulings::id_label($r->{id}) . ': (status only)')) =~ s/\s+\z// }
    $t = "- $t" unless $t =~ /\A\s*[-*]\s/;
    my @m;
    push @m, $PROV{ $r->{prov} // 'unchecked' } // 'unchecked' if $tier eq 'unchecked';
    push @m, "not checked (another session's line)" if $tier eq 'foreign';
    # P1, P3, rule 8: question not checked, the pinned owner time
    push @m, rulings::oc_notes($r);
    push @m, 'said ' . _day($r->{at}) if !$r->{oc} && $tier ne 'unchecked' && $tier ne 'foreign' && !defined $r->{stamp} && defined _day($r->{at});
    push @m, 'part replaced by ' . join(', ', @{ $r->{part_by} }) if @{ $r->{part_by} || [] } && !$r->{oc};
    push @m, "$r->{drift} later " . ($r->{drift} == 1 ? 'line words' : 'lines word') . ' it otherwise; these are the words of record' if $r->{drift};
    # (VERDICT-18 rule 4: the rows that repeat these words, by id, before the `model says` note that ends the row)
    push @m, reps_note($reps) if $reps && @$reps;
    push @m, _cut_note(rulings::oc_model($r, $sid8)) // () if $r->{oc};
    return $t . join('', map { " \x{b7} $_" } @m);
}

# VERDICT-18 rule 4 (P1, P5; R18L-01): page room is given by distinct owner words. repeats(\@sections) marks, in placement
# order, every row of this session (an owner-checked or a model-filed row, not another session's) whose printed words
# are the same as those of an owner-checked ruling placed before it, or, for an owner-checked row, cut from them in the
# same typing (the same pinned time), when it adds no question and no plugin note that ruling lacks: it gets `rep_of`
# and that ruling's item lists it in `reps`. Such a row shows by id beside that ruling (reps_note) wherever the ruling goes
# (in full, quoted, or counted) and takes no row of the page budget, however many there are, so the number of a
# summary's repeats never decides which distinct owner ruling shows its words. By the rows' checked words and pins
# (folded, whole words), never a word list.
sub repeats {
    my ($sections) = @_;
    my @first;
    for my $s (@$sections) {
        for my $it (@{ $s->[1] }) {
            my $r = $it->{row} or next;
            next if $it->{tier} eq 'foreign';
            my $w = _printed($r) // ($r->{oc} ? undef : rulings::quote_of($r->{text} // ''));
            next unless defined $w && length $w;
            my $fw = ' ' . rulings::fold($w) . ' ';
            next unless $fw =~ /\S/;
            my $f;
            for my $c (@first) {
                next unless _adds_nothing($r, $c->{it}{row});
                if ($fw eq $c->{fw} || ($r->{oc} && index($c->{fw}, $fw) >= 0 && _same_typing($r, $c->{it}{row}))) { $f = $c; last }
            }
            if ($f) { $it->{rep_of} = $f->{it}{row}{id}; push @{ $f->{it}{reps} }, $r->{id}; next }
            push @first, { it => $it, fw => $fw } if $r->{oc} && $it->{tier} eq 'owner';
        }
    }
}

# _adds_nothing(row, ruling) -> 1 when the row's checked facts beyond its words are the ruling's: no question it answers
# that the ruling does not, and no plugin note (other than when he said it) the ruling lacks.
sub _adds_nothing {
    my ($r, $f) = @_;
    return 1 unless $r->{oc};
    my $q = sub { my ($t) = rulings::checked_text($_[0]) =~ / \(answer to "(.*)"\)\z/s; return $t // '' };
    return 0 if $q->($r) ne '' && $q->($r) ne $q->($f);
    my %fn = map { ($_ => 1) } grep { !/\Asaid / } rulings::oc_notes($f);
    return 0 if grep { !/\Asaid / && !$fn{$_} } rulings::oc_notes($r);
    return 1;
}

# _same_typing(row, ruling) -> 1 when both are pinned to the same typing of the owner (the same pinned time).
sub _same_typing {
    my ($r, $f) = @_;
    my ($a, $b) = ($r->{last} // $r->{at}, $f->{last} // $f->{at});
    return defined $a && defined $b && "$a" eq "$b" ? 1 : 0;
}

# reps_note([ids]) -> `these words (or a part of them) filed again as 400 rows, by id: U-6–U-405`
sub reps_note {
    my ($reps) = @_;
    my $n = scalar @$reps;
    return "these words (or a part of them) filed again as $n " . ($n == 1 ? 'row' : 'rows') . ', by id: ' . id_span(@$reps);
}

# VERDICT-17 rule 2 (P1; R17L-02): page room goes to the owner's words first. The `model says` note of an owner-checked
# row is cut to $NOTE_MAX characters, by its length alone, so model text never decides which owner ruling shows its
# words; the cut says so.
our $NOTE_MAX = 500;
# Round 18 (P1; lane B's fresh set 3): while $NOTE_MARK is set (render's note-free pass) every such note longer than its
# mark is cut to the mark alone, with no model text.
our $NOTE_MARK = 0;
our $NOTE_MARK_TEXT = "model says: \x{2026} (cut by the plugin for room); unverified";
sub _cut_note {
    my ($n) = @_;
    return $n unless defined $n;
    my ($body) = $n =~ /\Amodel says: (.*); unverified\z/s or return $n;
    return length($n) > length($NOTE_MARK_TEXT) ? $NOTE_MARK_TEXT : $n if $NOTE_MARK;
    return $n if length($body) <= $NOTE_MAX;
    return 'model says: ' . substr($body, 0, $NOTE_MAX) . "\x{2026} (cut by the plugin at $NOTE_MAX characters); unverified";
}

# The subject words a row shows (retired and quoted lines): an owner-checked row's from its checked
# words only (P1).
sub _subject { my ($r) = @_; return [] unless $r; return $r->{oc} ? rulings::subject_of(defined $r->{us} && !defined $r->{uw} ? rulings::fact_text($r) : rulings::checked_text($r)) : $r->{subject} || [] }

sub _fmt {
    my ($n, $u) = @_;
    $n = 0 + $n;
    return "$n" if !defined $u || $u eq '';
    return "\$$n" if $u eq '$';
    return "$n%" if $u eq '%';
    return "$n $u";
}

# retired_lines(index) -> [lines]: `- 40 GB → 12 GB: <subject> (U-21, 2026-10-21 09:41; was D-4)`,
# owner-backed links only, once each.
# A value replaced along a chain names the row that holds the newest value (`end`); one replaced
# value prints once, with every old id (RL2-11, RL2-14). A link whose successor no check has seen
# yet (a resume before the quote check) shows tagged `not checked yet`.
sub retired_lines {
    my ($ix) = @_;
    my %by = map { ($_->{id} => $_) } @{ $ix->{rows} || [] };
    my (@keys, %line);
    for my $x (@{ $ix->{retired} || [] }) {
        next unless ($x->{backed} // '') ne '';
        my $id = $x->{end} // $x->{via} // $x->{by} // next;
        my $r = $by{$id} // $by{ $x->{by} // '' };
        my $unchecked = !$x->{authority} && $r && ($r->{prov} // '') eq 'unchecked' ? 1 : 0;
        next unless $x->{authority} || $unchecked;
        my $k = join "\t", $id, $x->{unit} // '', $x->{from}, $x->{to};
        if (my $l = $line{$k}) { push @{ $l->{old} }, $x->{old} unless grep { $_ eq $x->{old} } @{ $l->{old} }; next }
        push @keys, $k;
        $line{$k} = { x => $x, id => $id, r => $r, old => [ $x->{old} ], unchecked => $unchecked };
    }
    my @out;
    for my $k (@keys) {
        my ($x, $id, $r) = @{ $line{$k} }{qw(x id r)};
        my @w = @{ _subject($r) };
        @w = @w[0 .. 3] if @w > 4;
        my $d = _day($x->{end_at} // $x->{at});
        push @out, '- ' . _fmt($x->{from}, $x->{unit}) . " \x{2192} " . _fmt($x->{to}, $x->{unit}) . (@w ? ': ' . join(' ', @w) : '')
                   . ' (' . rulings::id_label($id) . (defined $d ? ", $d" : '') . '; was ' . join(', ', @{ $line{$k}{old} }) . ')'
                   . ($line{$k}{unchecked} ? " \x{b7} not checked yet" : '');
    }
    return \@out;
}

# pair_lines(index) -> [lines]: `- U-5 (30 min) · U-9 (45 min): retry, window`.
sub pair_lines {
    my ($ix) = @_;
    my %by = map { ($_->{id} => $_) } @{ $ix->{rows} || [] };
    my @out;
    for my $p (@{ $ix->{pairs} || [] }) {
        my $v = sub {
            my ($id) = @_;
            my $r = $by{$id} or return $id;
            my @n = map { _fmt($_->{n}, $_->{unit}) } grep { ($_->{unit} // '') eq ($p->{unit} // '') } @{ $r->{values} || [] };
            return @n ? "$id (" . join(', ', @n) . ')' : $id;
        };
        push @out, '- ' . $v->($p->{a}) . " \x{b7} " . $v->($p->{b}) . ': ' . join(', ', @{ $p->{shared} || [] });
    }
    return \@out;
}

# quoted_line(row) -> `- U-40 "keep 45 min" (retry, window)`, or undef when the row has no quoted
# words short enough (it goes to the count).
sub quoted_line {
    my ($r, $reps) = @_;
    my $q = rulings::quote_of($r->{text} // '');
    return undef unless defined $q && length($q) && length($q) <= $QUOTE_MAX;
    $q =~ s/\s+/ /g;
    my @w = @{ _subject($r) };
    @w = @w[0 .. 2] if @w > 3;
    return "- $r->{id} \"$q\"" . (@w ? ' (' . join(', ', @w) . ')' : '') . ($reps && @$reps ? " \x{b7} " . reps_note($reps) : '');
}

# id_span(ids) -> `U-1–U-16, U-20` (consecutive own ids as a range), at most $SPAN_MAX characters,
# else `<first> … <last>`.
sub id_span {
    my (@ids) = @_;
    my (@plain, @rest);
    for (@ids) { if (/\AU-([0-9]+)\z/) { push @plain, $1 } else { push @rest, $_ } }
    my @n = sort { $a <=> $b } @plain;
    my @out;
    my $i = 0;
    while ($i < @n) {
        my $j = $i;
        $j++ while $j + 1 < @n && $n[ $j + 1 ] == $n[$j] + 1;
        push @out, $j > $i + 1 ? "U-$n[$i]\x{2013}U-$n[$j]" : $j == $i + 1 ? ("U-$n[$i]", "U-$n[$j]") : "U-$n[$i]";
        $i = $j + 1;
    }
    my $s = join ', ', @out, @rest;
    return $s if length($s) <= $SPAN_MAX;
    return "$ids[0] \x{2026} $ids[-1]";
}

# ---------------------------------------------------------------- the pages

sub _marker {
    my ($i, $n, $gen) = @_;
    my $b = eval { ctx::brand() } // 'plugin';
    return "[$b rulings \x{b7} page $i of $n \x{b7} $gen]";
}

# The header of page 1. Verdict 2 rule 9: from an index behind the session's latest compaction (its
# summary is in none of the documents: rulings::docs_for), the pages may lack a newer ruling that
# summary holds, so they never claim that a summary line cannot override them; they say they are
# behind instead.
sub _header {
    my ($ix, $a) = @_;
    my $d = $ix->{newest} ? _day(util::iso($ix->{newest})) : undef;
    my $whose = defined $a->{parent} ? "this session and the session this one forked from ($a->{parent}), whose documents it imports" : 'this session';
    my $rule = $ix->{behind}
        ? " These rows were rendered before the latest summary reached the plugin's documents, so a newer ruling in that summary may be missing here."
        : " a summary line never overrides a checked ruling.";
    # VERDICT-17 rule 3 (P2; RDC17-02): a render on a compaction mark whose window check did not finish (cmd/hook.pl
    # _rulings_mark) says so, by form
    # (VERDICT-18 rule 1: `start`, a fork's start pages whose window check, cmd/hook.pl _start_check, did not finish;
    # rule 2: a resume's too, and `prompt`, a page owed to a prompt whose check did not finish or did not read that prompt)
    $rule .= " The plugin's last check of the owner's inputs is older than "
           . ($a->{unread} eq 'start' ? "this session's start" : $a->{unread} eq 'prompt' ? 'the message this page comes with' : 'this compaction')
           . ": a value or row named here as retired, replaced or not in force may be back in force through an input he gave since"
           . " that check." if $a->{unread};
    # verdict 4 rules 1 and 9: what code checked, what the plugin notes, what the summary writer says
    return "The owner's rulings in force in $whose, rendered by the plugin's code from its handoffs and saved summary copies"
         . (defined $d ? " (newest $d)" : '') . ". A newer message the owner typed wins over any row here"
         . ($ix->{behind} ? '.' : ';') . $rule . " A checked row shows only what code checked against the transcript: its id, the"
         . " owner's quoted words, the question they answer (`answer to`) when it was the one asked before them, and when he"
         . " typed them (`said`). The notes after \x{b7} are the plugin's; the last one, `model says: \x{2026}; unverified`, runs to"
         . " the end of the row and holds everything the summary writer filed about it. Rows under the other headings are lines as"
         . " filed, with what the check found; another session's lines are not checked. Asks not checked as the owner's are"
         . " counted, not shown; rows read as approvals are named by id only.";
}

# stray_line([{doc, line}…]) -> `Not read as rows: 2 document lines claim the owner or hold his words
# and no tier reads them, by document and line: <doc> line 9; <doc> lines 4, 12.`, or ''.
sub stray_line {
    my ($st) = @_;
    my @s = @{ $st || [] };
    return '' unless @s;
    my (@docs, %ln);
    for my $x (@s) { push @docs, $x->{doc} unless $ln{ $x->{doc} }; push @{ $ln{ $x->{doc} } }, $x->{line} }
    my $more = @docs > 4 ? ' \x{2026}' : '';
    my @parts = map {
        my @l = @{ $ln{$_} };
        (my $d = $_) =~ s/\.md\z//;
        "$d " . (@l == 1 ? 'line' : 'lines') . ' ' . join(', ', @l[ 0 .. ($#l < 7 ? $#l : 7) ]) . (@l > 8 ? " \x{2026}" : '')
    } @docs[ 0 .. ($#docs < 3 ? $#docs : 3) ];
    my $one = @s == 1;
    return 'Not read as rows: ' . scalar(@s) . ' document ' . ($one ? 'line claims' : 'lines claim') . ' the owner or '
         . ($one ? 'holds' : 'hold') . ' his words and no tier reads ' . ($one ? 'it' : 'them') . ', by document and line: '
         . join('; ', @parts) . "$more.";
}

our $FORK_UNKNOWN_LINE = 'Not in these pages: the rulings of the session this one forked from. The plugin does not know that'
                       . ' session, so its rulings are only in the summary.';
# verdict 5 rule 6: the parent is known, a session further back in its lineage is not (or the chain
# is longer than the plugin reads)
our $FORK_CHAIN_LINE = 'Not in these pages: the rulings of a session further back in this fork\'s chain. The plugin does not'
                     . ' know that session, so its rulings are only in the summary.';
# verdict 5 rule 7: rows older than this session's first start that name no session (a copy started
# another way than a fork, or rows from before the plugin first saw this session)
our $FORK_ROWS_LINE = 'Not in these pages: the rulings in this session\'s rows from before its first start the plugin saw'
                    . ' (copied from a session it does not know, or typed before it ran). They are only in the summary.';

# render(index, sid => S, store => word|undef, parent => sid8|undef, parent_unknown => 1 (a fork whose
# parent is not known), page_max => N, max_pages => N)
# -> {pages => [text…], gen, n, full => [ids], quoted => [ids], counted => [ids], retired, pairs,
#     asks, chars => [n…]}; pages is empty when there is nothing to show.
# VERDICT-17 rule 2 (P1), round 18: when an owner-checked ruling that has a quoted form is left only counted while the
# overflow page holds rows in full, the render is made again with every row that reaches the overflow page in its quoted
# form (by the budget alone), and the render that leaves fewer owner-checked rulings only counted is kept, so the full
# rows' dates and model notes there never take the room an owner's words needed.
# Round 18 (P1, P5; lane B's fresh set 3): when the kept render still leaves an owner-checked ruling only counted (with or
# without a quoted form), both are made again with every `model says` note on an owner-checked row cut to its mark alone,
# and that render is kept when it leaves fewer owner-checked rulings only counted: the notes on the first pages never take
# the room a later ruling's words needed. Renders compare by the owner-checked rulings only counted, then by those of them
# that had a quoted form; a tie keeps the earlier render.
sub _fewer { my ($x, $y) = @_; return $x->{ocount} < $y->{ocount} || ($x->{ocount} == $y->{ocount} && $x->{qcount} < $y->{qcount}) }
sub _render2 {
    my ($ix, %a) = @_;
    my $r = _render($ix, %a);
    return $r unless $r->{qcount} && $r->{lastfull};
    my $q = eval { _render($ix, %a, qlast => 1) };
    return $q && _fewer($q, $r) ? $q : $r;
}
sub render {
    my ($ix, %a) = @_;
    my $r = _render2($ix, %a);
    return $r unless $r->{ocount};
    local $NOTE_MARK = 1;
    my $m = eval { _render2($ix, %a) };
    return $m && _fewer($m, $r) ? $m : $r;
}

sub _render {
    my ($ix, %a) = @_;
    my $max = $a{page_max} // $PAGE_MAX;
    my $maxp = $a{max_pages} // $MAX_PAGES;
    my $t = rows($ix);
    my $ret = retired_lines($ix);
    my $prs = pair_lines($ix);
    # verdict 2 rule 6: every ruling is placed before any pair line; pair lines take only the room
    # left, and none is placed once a ruling had to leave its page
    my @sections = (
        [ 'Retired values (the owner replaced them; the old value is out of date):', [ map { { line => $_ } } @$ret ] ],
        [ 'Limits, in full:', [ map { { row => $_, tier => 'owner' } } @{ $t->{lim_v} }, @{ $t->{lim_w} } ] ],
        [ 'Other rulings, in full:', [ map { { row => $_, tier => 'owner' } } @{ $t->{other} } ] ],
        # VERDICT-17 rule 2 (P1): every owner-checked ruling before any row filed by the model, the ones a summary line
        # calls done last among them
        [ 'Rulings a summary line calls done (only the owner ends a ruling; still in force), in full:',
          [ map { { row => $_, tier => 'owner', done => 1 } } @{ $t->{done} } ] ],
        [ "Filed as the owner's, not checked as the owner's words (no authority until checked):",
          [ map { { row => $_, tier => 'unchecked' } } @{ $t->{unchecked} } ] ],
        [ "From the session this one continues, as filed there, not checked as the owner's words (its ids are its own):",
          [ map { { row => $_, tier => 'foreign' } } @{ $t->{foreign} } ] ],
        [ "Carried in from other sessions by a [from] tag, as filed there, not checked as the owner's words (their ids are their own):",
          [ map { { row => $_, tier => 'foreign' } } @{ $t->{tagged} } ] ],
        [ 'Not linked by the owner (check the scope before acting on either value):', [ map { { line => $_, pair => 1 } } @$prs ] ],
    );
    my @amb = @{ $ix->{ambiguous} || [] };
    my $oth = ref $a{others} eq 'HASH' ? $a{others}{n} // 0 : 0;
    my $none = { pages => [], gen => undef, n => 0, full => [], quoted => [], counted => [], lines_counted => 0, retired => 0, pairs => 0,
                 asks => $t->{asks}, kept => $t->{kept}, ambiguous => scalar @amb, others => $oth, out => [], chars => [] };
    # verdict 3 must-fix 10 (DC3-03): the count line for the session before a linked /clear
    my $link_line = linked_line($a{linked}, $a{store}, $ix);
    # verdict 4 rule 10 (R4D-01): a fork whose parent is not known says so (its PreCompact and resume
    # block keep the 0.1.18 words, so the summary holds every U- row in full)
    # verdict 5 rules 6 and 7: a known parent whose lineage is not (`chain`), copied rows by time (`rows`)
    my $pu = $a{parent_unknown} // 0;
    my $unk_line = !$pu ? '' : $pu eq 'chain' ? (defined $a{parent} ? $FORK_CHAIN_LINE : $FORK_UNKNOWN_LINE)
                 : defined $a{parent} ? '' : $pu eq 'rows' ? $FORK_ROWS_LINE : $FORK_UNKNOWN_LINE;
    # verdict 5 rule 4 (P5): the document lines that claim the owner or hold his words and that no
    # tier reads, by document and line (never their text)
    my $stray_line = stray_line($ix->{stray});
    return $none unless (grep { @{ $_->[1] } } @sections) || @{ $t->{kept} } || @amb || $oth || @{ $t->{out} || [] } || @{ $t->{fout} || [] } || length $link_line
                        || length $unk_line || length $stray_line;
    # every page starts with its marker line (and ` (continued)` after page 1)
    my $mlen = length(_marker($maxp, $maxp, 'x' x 8) . ' (continued)') + 1;
    my $cap = $max - $mlen;
    my $head = _header($ix, \%a);
    # page 1 keeps room for the longer of the two headers (behind or not, with a newest date, which a
    # render with no saved copy yet lacks): a render made before the latest summary reached the
    # documents and the refresh after it place the same rows on page 1 when that summary changed
    # none of them (the round 4 cost rule's one line)
    my $hroom = 0;
    for my $b (0, 1) {
        my $l = length(_header({ %$ix, behind => $b, newest => ($ix->{newest} || 1) }, \%a));
        $hroom = $l if $l > $hroom;
    }
    my (@pages, @skipped, @full, %shown);
    my $lastfull = 0;
    my $cur = { lines => [ $head ], len => $hroom + 1, sec => undef };
    # round 4 cost report: where a render's characters go (sizes only, never text)
    my %parts = (header => length($head) + 1);
    # VERDICT-18 rule 4 (P1; R18L-01): a repeat of a ruling's words goes by id beside it (repeats), never as a row
    repeats(\@sections);
    my $nrep = 0;
    for my $s (@sections) {
        my ($h, $items) = @$s;
        for my $it (@$items) {
            if (defined $it->{rep_of}) { $nrep++; next }
            if ($it->{pair} && grep { $_->{row} } @skipped) { push @skipped, $it; next }
            # a done-noted ruling never takes room another row had to leave
            if ($it->{done} && grep { $_->{row} && !$_->{done} } @skipped) { push @skipped, $it; next }
            # VERDICT-17 rule 2 (P1): a row filed by the model never takes room an owner-checked ruling had to leave (its
            # quoted form needs it on the last pages)
            if ($it->{row} && $it->{tier} ne 'owner' && grep { $_->{row} && $_->{tier} eq 'owner' } @skipped) { push @skipped, $it; next }
            my $r = $it->{row};
            my $pw = _printed($r);
            # (a row of exact quoted words names a row above only when that row printed them as its words of record, a
            # whole message: two short answers with the same words, `yes`, are two typings and both print)
            my $same = defined $pw && $shown{$pw} && (defined $r->{us} || $shown{$pw}[1]) ? $shown{$pw}[0] : undef;
            my $line = defined $it->{line} ? $it->{line} : row_line($r, $it->{tier}, substr($a{sid} // '', 0, 8), $same, $it->{reps});
            while (1) {
                my $last = @pages + 1 >= $maxp;
                # (the second render: every row that reaches the overflow page goes to the quoted tail)
                if ($a{qlast} && $r && $last) { push @skipped, $it; last }
                my $hd = ($cur->{sec} // '') eq $h ? '' : $h;
                my $need = length($line) + 1 + (length $hd ? length($hd) + 1 : 0);
                if ($cur->{len} + $need <= $cap - ($last ? int($max / $TAIL_SHARE) : 0)) {
                    push @{ $cur->{lines} }, (length $hd ? ($hd) : ()), $line;
                    $parts{headings} += length($hd) + 1 if length $hd;
                    $parts{ !$it->{row} ? ($it->{pair} ? 'pairs' : 'retired') : $it->{tier} eq 'owner' ? 'rulings' : 'other_rows' } += length($line) + 1;
                    $cur->{len} += $need;
                    $cur->{sec} = $h;
                    push @full, $it->{row}{id}, @{ $it->{reps} || [] } if $it->{row};
                    $lastfull++ if $it->{row} && $last && $maxp > $SS_PAGES;
                    # (the words a placed owner-checked row printed: its words of record, else its exact quoted words)
                    $shown{$pw} //= [ rulings::id_label($r->{id}), defined $r->{us} ? 1 : 0 ] if defined $pw && !defined $same;
                    last;
                }
                if (!$last && @{ $cur->{lines} }) {
                    push @pages, $cur;
                    $cur = { lines => [], len => 0, sec => undef };
                    # (a page names only rows printed on it: a page that is not delivered takes no other page's words)
                    %shown = ();
                    if (defined $same) { undef $same; $line = row_line($r, $it->{tier}, substr($a{sid} // '', 0, 8), undef, $it->{reps}) }
                    next;
                }
                # skip-fit (M11): no page is left for it; the fit goes on with the next row
                push @skipped, $it;
                last;
            }
        }
    }
    # The tail of the last page: rows past the budget as their exact quoted words (skip-fit), then
    # the count of the rest with the command that prints them, then the asks count. The count line
    # takes the first form that fits: with the command and the ids, with the ids, the count alone.
    if (!@{ $cur->{lines} } && @pages) { $cur = pop @pages }
    my $store = $a{store};
    my $sid = $a{sid} // '';
    my @q = grep { $_->{row} } @skipped;
    my $lines_counted = scalar grep { !$_->{row} } @skipped;
    my $free = sub { return $cap - $cur->{len} };
    my $qh = 'Past the page budget, as their exact quoted words' . (defined $store ? " (`$store rulings show --sid $sid <ids>` prints them in full)" : '') . ':';
    my $asks_line = $t->{asks} ? "Not in these pages: $t->{asks} open " . ($t->{asks} == 1 ? 'ask' : 'asks') . ' (in the summary and the handoff).' : '';
    my $count_forms = sub {
        my ($ids, $nl) = @_;
        my $n = scalar @$ids;
        my @f;
        my %dn = map { ($_->{row}{id} => 1) } grep { $_->{done} } @q;
        my $nd = grep { $dn{$_} } @$ids;
        my $what = join ' and ', ($n ? ("$n more " . ($n == 1 ? 'ruling' : 'rulings') . ($nd ? " ($nd a summary line calls done)" : '')) : ()),
                                 ($nl ? ("$nl retired-value or pair " . ($nl == 1 ? 'line' : 'lines')) : ());
        return () unless length $what;
        push @f, "+$what not shown here: `$store rulings show --sid $sid " . id_span(@$ids) . '`.' if $n && defined $store;
        push @f, "+$what not shown here: " . id_span(@$ids) . '.' if $n;
        push @f, "+$what not shown here.";
        return @f;
    };
    # the approval-like rows by id (verdict 2 rules 2, 3) and the lines that named a reused id (rule 7)
    my @kept = @{ $t->{kept} };
    # verdict 4 §6: the plugin's reading, so that a misread ruling is not stated as out of force
    my $kept_line = @kept ? 'Read by the plugin as approvals, not rulings in force: ' . scalar(@kept) . ' ' . (@kept == 1 ? 'row' : 'rows')
                            . ', by id only: ' . id_span(@kept) . (defined $store ? " (`$store rulings show --sid $sid <ids>` prints them)" : '') . '.' : '';
    my %ai;
    my $amb_line = @amb ? 'Not applied: ' . scalar(@amb) . ' status or Superseded ' . (@amb == 1 ? 'line names' : 'lines name')
                          . ' an id that names two items here (' . id_span(grep { !$ai{$_}++ } map { $_->{id} } @amb) . '); neither item changed.' : '';
    # design OD-4 (b): the rulings other sessions filed in this bucket, as a count with the command
    my $others_line = others_line($a{others}, $store, $sid);
    # P5: this session's other U- rows (out of force, or of no tier), by id, with the command
    my @outs = @{ $t->{out} || [] };
    my $out_line = @outs ? 'Not in force here: ' . scalar(@outs) . ' more ' . (@outs == 1 ? 'row' : 'rows') . ' of this session (ended, replaced or'
                           . ' not a ruling), by id only: ' . id_span(@outs) . (defined $store ? " (`$store rulings show --sid $sid <ids>` prints them)" : '') . '.' : '';
    # verdict 4 rule 9: another session's rows out of force, by id
    my @fouts = @{ $t->{fout} || [] };
    my $fout_line = @fouts ? 'Not in force here: ' . scalar(@fouts) . ' ' . (@fouts == 1 ? 'row' : 'rows') . ' of other sessions (ended or replaced by a'
                             . ' summary line there, not checked), by id only: ' . id_span(@fouts) . (defined $store ? " (`$store rulings show --sid $sid <ids>` prints them)" : '') . '.' : '';
    my @fixed = grep { length } $unk_line, $stray_line, $kept_line, $amb_line, $asks_line, $out_line, $fout_line, $link_line, $others_line;
    my $fixed_len = 0;
    $fixed_len += length($_) + 1 for @fixed;
    # room kept for the count line in its full form (the command and the ids, RL2-16: the widest id
    # span) and the fixed lines
    my $all = [ map { ($_->{row}{id}, @{ $_->{reps} || [] }) } @q ];
    my ($long) = $count_forms->($all, $lines_counted);
    # any subset's id span is at most $SPAN_MAX characters (else its short `first … last` form)
    my $worst = !defined $long ? 0 : length($long) + 1 + (@$all ? $SPAN_MAX - length(id_span(@$all)) : 0);
    my $keep = $worst + $fixed_len;
    # a page with no room left for them: the tail starts the next page while one is left
    if ($free->() < $keep && @pages + 1 < $maxp && @{ $cur->{lines} }) { push @pages, $cur; $cur = { lines => [], len => 0, sec => undef } }
    my (@quoted, @counted, @tail);
    my $used = 0;
    # VERDICT-17 rule 2 (P1, P5; R17L-02): every row past the budget goes to the overflow page in its quoted form
    # before any is only counted, owner-checked rulings first (a done-noted one too, after the others): the tail opens
    # the next page, while one is left, for the quoted forms as it does for the count line; a row filed by the model goes
    # after every owner-checked ruling there too (round 18)
    my $qon = 0;
    my $qcount = 0;
    # (every owner-checked ruling only counted, with a quoted form or none: render's note-free pass reads it)
    my $ocount = 0;
    for my $it ((grep { $_->{tier} eq 'owner' && !$_->{done} } @q), (grep { $_->{tier} eq 'owner' && $_->{done} } @q),
                (grep { $_->{tier} ne 'owner' } @q)) {
        my $ql = quoted_line($it->{row}, $it->{reps});
        if (!defined $ql) { $ocount++ if $it->{tier} eq 'owner'; push @counted, $it->{row}{id}, @{ $it->{reps} || [] }; next }
        my $need = length($ql) + 1 + ($qon ? 0 : length($qh) + 1);
        if ($used + $need + $keep > $free->() && @pages + 1 < $maxp && @{ $cur->{lines} }
            && length($ql) + 1 + length($qh) + 1 + $keep <= $cap) {
            for my $l (@tail) { push @{ $cur->{lines} }, $l; $cur->{len} += length($l) + 1; $parts{quoted} += length($l) + 1 }
            @tail = ();
            push @pages, $cur;
            $cur = { lines => [], len => 0, sec => undef };
            ($used, $qon) = (0, 0);
            $need = length($ql) + 1 + length($qh) + 1;
        }
        if ($used + $need + $keep <= $free->()) {
            push @tail, $qh unless $qon;
            push @tail, $ql;
            push @quoted, $it->{row}{id}, @{ $it->{reps} || [] };
            $used += $need;
            $qon = 1;
        } else {
            # (an owner-checked ruling with a quoted form only counted while the overflow page holds rows in full: the
            # caller renders again with that page in quoted forms)
            $qcount++, $ocount++ if $it->{tier} eq 'owner';
            push @counted, $it->{row}{id}, @{ $it->{reps} || [] };
        }
    }
    my $room = $free->() - $used - $fixed_len;
    my ($cl) = grep { length($_) + 1 <= $room } $count_forms->(\@counted, $lines_counted);
    push @tail, $cl if defined $cl;
    my $left = $free->() - $used - (defined $cl ? length($cl) + 1 : 0);
    for my $l (@fixed) { next if length($l) + 1 > $left; push @tail, $l; $left -= length($l) + 1 }
    for my $l (@tail) { push @{ $cur->{lines} }, $l; $cur->{len} += length($l) + 1 }
    my %fx = (($kept_line ne '' ? ($kept_line => 'approval_ids') : ()), ($out_line ne '' ? ($out_line => 'out_ids') : ()), ($fout_line ne '' ? ($fout_line => 'out_ids') : ()));
    my %qd = map { ($_ => 1) } grep { defined } $qh, map { quoted_line($_->{row}, $_->{reps}) } grep { $_->{row} } @skipped;
    $parts{ $fx{$_} // ($qd{$_} ? 'quoted' : 'counts') } += length($_) + 1 for @tail;
    push @pages, $cur if @{ $cur->{lines} };
    my $n = scalar @pages;
    my $body = join "\n\x{0}\n", map { join "\n", @{ $_->{lines} } } @pages;
    utf8::upgrade($body);
    utf8::encode($body);
    my $gen = substr(sha::hex256($body), 0, 8);
    # the rows' hash, the header left out: two renders that differ only in the header show the same rows
    my @p1 = @{ $pages[0]{lines} };
    shift @p1 if @p1 && $p1[0] eq $head;
    my $rows_body = join "\n\x{0}\n", join("\n", @p1), map { join "\n", @{ $_->{lines} } } @pages[ 1 .. $#pages ];
    utf8::upgrade($rows_body);
    utf8::encode($rows_body);
    my $rows_gen = substr(sha::hex256($rows_body), 0, 8);
    # each page's rows (page 1 without its header): a page whose rows a page delivered earlier in
    # the same compaction window holds goes as one line (lib/rulingspages.pm unchanged_line)
    my @rhs = map {
        my @l = @{ $pages[$_]{lines} };
        shift @l if !$_ && @l && $l[0] eq $head;
        my $b = join "\n", @l;
        utf8::upgrade($b);
        utf8::encode($b);
        substr(sha::hex256($b), 0, 8)
    } 0 .. $#pages;
    my @texts;
    for my $i (0 .. $#pages) {
        my $p = join "\n", _marker($i + 1, $n, $gen) . ($i ? ' (continued)' : ''), @{ $pages[$i]{lines} };
        # never over the page (M11): the fit above keeps this
        die "rulings page over its budget\n" if length($p) > $max;
        push @texts, $p;
    }
    return { pages => \@texts, gen => $gen, rows_gen => $rows_gen, qcount => $qcount, ocount => $ocount, lastfull => $lastfull, behind => ($ix->{behind} ? 1 : 0), n => $n, full => \@full,
             quoted => \@quoted, counted => \@counted,
             lines_counted => $lines_counted, retired => scalar @$ret, pairs => scalar @$prs, asks => $t->{asks}, kept => \@kept,
             ambiguous => scalar @amb, others => $oth, out => [ @{ $t->{out} || [] } ], stray => scalar @{ $ix->{stray} || [] }, repeats => $nrep,
             chars => [ map { length } @texts ], rhs => \@rhs,
             parts => { %parts, markers => (sum0(map { length } @texts) - sum0(values %parts)) } };
}

# ---------------------------------------------------------------- the index for a delivery

# index_of(sid, source, transcript, write => 1, note => 1) -> (index, how, parent sid8 | undef, 1 when
# a fork's parent is not known): this session's
# index (cached or built). Verdict 3 must-fix 10 (DC3-01, DC3-02): a fork's own index imports its
# parent's documents and pins (rulings::fork_parent, docs_for), whichever SessionStart command runs
# first and after the fork's own compactions; with write the parent found is noted for them.
sub index_of {
    my ($sid, $src, $tpath, %a) = @_;
    # test seam (STORE_TEST_MODE only): STORE_TEST_RULINGS_DELAY_MS makes this work that much slower,
    # as a loaded host or a cold cache of many documents would (the deadline case)
    my $dl = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_DELAY_MS} // '') : '';
    select(undef, undef, undef, $dl / 1000) if $dl =~ /\A[0-9]{1,5}\z/;
    # note: a hook of this session that writes no index (the prompt's render) still notes the parent
    # it found, or that none was found, so the fork's compaction words follow (sessions::fork_unknown)
    my $ps = rulings::fork_parent($sid, fork => (($src // '') eq 'fork' ? 1 : 0), transcript => $tpath, write => ($a{write} || $a{note} ? 1 : 0));
    my ($ix, $how) = rulings::index_for($sid, undef, write => $a{write} ? 1 : 0, (defined $ps ? (parent => $ps) : ()));
    # verdict 8 rule 1: the whole units of record, read back from the transcript (in memory only)
    eval { rulings::words_of_record($ix, $tpath) };
    return ($ix, $how, defined $ps ? substr($ps, 0, 8) : undef, unknown_of($sid, $ps, $src));
}

# unknown_of(sid, parent sid | undef, source) -> 0, or how the page names rulings it cannot show
# (verdict 4 rule 10; verdict 5 rules 6 and 7): 1 a fork whose parent is not found, `chain` a fork
# whose parent's lineage does not reach a session whose rows are its own, `rows` copied rows (older
# than the session's first start) that name no session.
sub unknown_of {
    my ($sid, $ps, $src) = @_;
    my $j = eval { rulings::parent_note($sid) };
    my $cause = ref $j eq 'HASH' && $j->{unknown} ? ($j->{cause} // '') : undef;
    return defined $ps ? ($cause // '') eq 'chain' ? 'chain' : 0
         : defined $cause ? ($cause eq 'rows' ? 'rows' : 1)
         : (($src // '') eq 'fork' || eval { sessions::fork_unknown($sid) }) ? 1 : 0;
}

# linked(sid, write => 1) -> {links => [{sid, n, ids}], unknown => 0 | 1} | undef. Verdict 3 must-fix
# 10 (DC3-03), Stage 1: a /clear the lineage links (reason clear, a real previous session) counts the
# rulings in force of the session before it, with the command that prints them (rendering them in
# full here is a later stage). Verdict 6 rule 8 (RV6D-05, P5): the link is inherited as a fork's
# lineage is. The walk goes back from this session through every /clear, fork and handoff resume
# (_link_of), up to $rulings::FORK_DEPTH links: from the first /clear on, each session it reaches is
# counted from its own documents dated up to the start of the session after it (_own_ids), so a
# session two /clears back, or the session before a /clear of a fork's parent, keeps its count
# line. A link the walk cannot follow after a /clear (an unknown or unreadable previous session, a
# loop, the depth cut) sets `unknown`, and the page says so. Counted once and noted in
# rulings/linked.json (ids only, v 2), so this session's later renders keep the lines. undef when no
# /clear is on the way, or none of those sessions filed a ruling and every link was followed.
sub linked {
    my ($sid, %a) = @_;
    my $d = _dir();
    my $raw = defined $d ? util::read_file("$d/linked.json", 65536) : undef;
    my $j = defined $raw ? eval { jsonc::decode($raw) } : undef;
    if (ref $j eq 'HASH' && ($j->{v} // 0) == 2 && ref $j->{links} eq 'ARRAY') {
        my @l = map { { sid => $_->{sid}, n => scalar @{ $_->{ids} }, ids => $_->{ids}, near => (ref $_->{near} && "$_->{near}" eq 'true' ? 1 : 0) } }
                grep { ref $_ eq 'HASH' && rulings::real_sid($_->{sid}, $sid) && ref $_->{ids} eq 'ARRAY' && @{ $_->{ids} } } @{ $j->{links} };
        my $u = ref $j->{unknown} && "$j->{unknown}" eq 'true' ? 1 : 0;
        return @l || $u ? { links => \@l, unknown => $u } : undef;
    }
    my (@links, %seen);
    my ($s, $after, $unk) = ($sid, 0, 0);
    $seen{$sid} = 1;
    for my $hop (1 .. $rulings::FORK_DEPTH + 1) {
        my ($ps, $why) = _link_of($s);
        last unless defined $why;
        $after = 1 if $why eq 'clear';
        if ($hop > $rulings::FORK_DEPTH || !rulings::real_sid($ps, $s) || $seen{$ps}) { $unk = 1 if $after; last }
        if ($after) {
            my @ids = _own_ids($ps, eval { sessions::own_since($s) });
            push @links, { sid => $ps, n => scalar @ids, ids => \@ids, near => ($hop == 1 ? 1 : 0) } if @ids;
        }
        $seen{$ps} = 1;
        $s = $ps;
    }
    return undef unless $after;
    eval { util::write_atomic("$d/linked.json", jsonc::encode_bytes(jsonc::obj(v => 2, links => [ map { jsonc::obj(sid => $_->{sid}, ids => $_->{ids}, near => jsonc::bool($_->{near})) } @links ],
                                                                              unknown => jsonc::bool($unk))) . "\n", 0600) }
        if $a{write} && defined $d && rc::root_ok('handoff_root');
    return @links || $unk ? { links => \@links, unknown => $unk } : undef;
}

# _link_of(sid) -> (the session before it, 'clear' | 'fork' | 'resume') | (): its /clear lineage, its
# fork parent (parent.json, else a fork lineage record; `unknown` when noted so) or a handoff resume.
sub _link_of {
    my ($s) = @_;
    my $lin = eval { sessions::lineage($s) };
    my $why = ref $lin eq 'HASH' ? ($lin->{lineage_reason} // '') : '';
    my $prev = ref $lin eq 'HASH' ? $lin->{previous_session_id} : undef;
    return ($prev, 'clear') if $why eq 'clear';
    my $j = eval { rulings::parent_note($s) };
    if (ref $j eq 'HASH') {
        return ($j->{parent}, 'fork') if rulings::real_sid($j->{parent}, $s);
        return ('unknown', 'fork') if $j->{unknown};
        return () if $j->{own};
    }
    return ($prev, 'fork') if $why eq 'fork';
    return ($prev, 'resume') if $why eq 'handoff-resume';
    return ();
}

# _own_ids(sid, cut epoch | undef) -> the ids of sid's own rulings in force, from its own documents
# dated up to cut (its later work is not the linked session's), with its pins (read only).
sub _own_ids {
    my ($ps, $cut) = @_;
    my $docs = [ grep { !defined $_->{import} && !defined $_->{foreign} && (!defined $cut || ($_->{epoch} // 0) <= $cut) } @{ rulings::docs_for($ps, undef) } ];
    my @loaded = grep { defined } map { rulings::_load($_) } @$docs;
    my $ix = rulings::build(\@loaded, pins => rulings::pins_of($ps));
    return map { $_->{id} } grep { _ruling($_) && !defined $_->{ns} } @{ $ix->{rows} || [] };
}

our $LINK_UNKNOWN_LINE = 'Not in these pages: the rulings of a session further back, before a /clear. The plugin cannot follow'
                       . ' that link, so they are not counted here.';

# linked_line(linked, store, index) -> the count lines (one per linked session whose rows are not
# already in this index), and the line for a link the walk could not follow, or ''.
sub linked_line {
    my ($l, $store, $ix) = @_;
    return '' unless ref $l eq 'HASH';
    my @out;
    for my $x (@{ $l->{links} || [] }) {
        next unless ref $x eq 'HASH' && $x->{n};
        my $s8 = substr($x->{sid}, 0, 8);
        next if grep { ($_->{ns} // '') eq $s8 } @{ $ix->{rows} || [] };
        push @out, 'Not in these pages: ' . ($x->{near} ? 'the session before /clear' : 'a session further back, before a /clear')
                 . " ($s8)" . ($x->{near} ? '' : ',') . " filed $x->{n} " . ($x->{n} == 1 ? 'ruling' : 'rulings') . ' in force'
                 . (defined $store ? " (`$store rulings show --sid $x->{sid} " . id_span(@{ $x->{ids} }) . '` prints them)' : '') . '.';
    }
    push @out, $LINK_UNKNOWN_LINE if $l->{unknown};
    return join("\n", @out);
}

# deadline(ms, code) -> (result, undef) or (undef, 'deadline' | error class): runs code under an
# alarm of ms (at least 1 ms); a die inside, or the alarm, abandons it.
# Verdict 8 rule 6 (RVD8-01, P5: no finished check, no count): the alarm's handler sets $LATE before it
# dies, and an inner eval that swallows that die cannot hide it: a set $LATE, or a run longer than ms,
# is a miss whatever the code returned. The transcript loops the checks run (rulingshealth::unfiled,
# rulings::check_quotes and words_of_record) die again at their next line once $LATE is set, so a late
# check stops there. A caller writes a count only after deadline returned it (never inside code).
our $LATE = 0;
# check_ms(ms) -> the deadline of a rulings check (PostCompact's, a publish's): ms, or in test mode only
# STORE_TEST_RULINGS_CHECK_MS (a test seam beside rulingshealth::unfiled's STORE_TEST_RULINGS_CHECK_DELAY_MS)
sub check_ms {
    my ($ms) = @_;
    my $t = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_CHECK_MS} // '') : '';
    return $t =~ /\A[0-9]{1,5}\z/ ? 0 + $t : $ms;
}
sub deadline {
    my ($ms, $code) = @_;
    return (undef, 'deadline') if $ms <= 0;
    my $hires = eval { require Time::HiRes; 1 };
    my $t0 = util::clock_ms();
    my @r;
    local $LATE = 0;
    my $ok = eval {
        local $SIG{ALRM} = sub { $LATE = 1; die "rulings-deadline\n" };
        if ($hires) { Time::HiRes::ualarm(int($ms * 1000)) } else { alarm(int(($ms + 999) / 1000)) }
        @r = $code->();
        if ($hires) { Time::HiRes::ualarm(0) } else { alarm(0) }
        1;
    };
    my $e = $@;
    if ($hires) { Time::HiRes::ualarm(0) } else { alarm(0) }
    my $late = $LATE || util::clock_ms() - $t0 > $ms ? 1 : 0;
    if (!$ok || $late) {
        # a write the alarm cut leaves this process's temp file (util::write_atomic): remove it
        my $d = eval { _dir() };
        if (defined $d && opendir(my $dh, $d)) { unlink map { "$d/$_" } grep { /\.tmp-\Q$$\E-[0-9a-f]{4}\z/ } readdir $dh; closedir $dh }
        return (undef, $late || ($e // '') =~ /rulings-deadline/ ? 'deadline' : 'error');
    }
    return ($r[0], undef);
}

# ---------------------------------------------------------------- delivery state (no text)

sub _dir { my $d = rc::sid_dir(); return defined $d ? "$d/rulings" : undef }

sub state_read {
    my $d = _dir() // return undef;
    my $raw = util::read_file("$d/pages.json") // return undef;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' && ($j->{v} // 0) == $V ? $j : undef;
}

sub state_write {
    my ($s) = @_;
    my $d = _dir() // return;
    my @p = map {
        my $x = $_;
        jsonc::obj(i => $x->{i}, chars => $x->{chars}, how => $x->{how}, gens => $x->{gens} || [], found => jsonc::bool($x->{found}),
                   missed => jsonc::bool($x->{missed}), carried => $x->{carried}, tries => $x->{tries} // 0,
                   undelivered => jsonc::bool($x->{undelivered}), (defined $x->{rh} ? (rh => $x->{rh}) : ()),
                   (defined $x->{same} ? (same => $x->{same}) : ()))
    } @{ $s->{pages} || [] };
    my @pv = map { jsonc::obj(i => $_->{i}, n => $_->{n}, rh => $_->{rh}, gen => $_->{gen}, at => $_->{at}) } @{ $s->{prev} || [] };
    util::write_atomic("$d/pages.json", jsonc::encode_bytes(jsonc::obj(v => $V, sid => $s->{sid}, gen => $s->{gen}, source => $s->{source},
        at => $s->{at}, offset => $s->{offset}, scanned => $s->{scanned}, n => $s->{n}, ss => $s->{ss}, logged => jsonc::bool($s->{logged}),
        done => jsonc::bool($s->{done}), over => $s->{over} // 0,
        rows => $s->{rows} || [], pages => \@p, (@pv ? (prev => \@pv, win => $s->{win}) : ()))) . "\n", 0600);
}

# note_render(render, source, transcript path, ss => pages printed through SessionStart) -> the
# delivery state for these pages (written; the same render writes the same state, so the page
# commands' writes agree).
sub note_render {
    my ($r, $src, $tpath, %a) = @_;
    my $ss = $a{ss} // $SS_PAGES;
    $ss = $r->{n} if $ss > $r->{n};
    my $off = defined $tpath && -f $tpath ? (-s _) : 0;
    my $old = state_read();
    # a second command of the same render keeps the first one's offset
    $off = $old->{offset} if $old && ($old->{gen} // '') eq $r->{gen} && ($old->{source} // '') eq $src && defined $old->{offset} && $old->{offset} <= $off
                             && !$old->{logged};
    my $s = { sid => rc::sid(), gen => $r->{gen}, source => $src, at => util::iso(util::now()), offset => $off, scanned => $off,
              n => $r->{n}, ss => $ss, rows => [ @{ $r->{full} }, @{ $r->{quoted} } ],
              pages => [ map { { i => $_, chars => $r->{chars}[ $_ - 1 ], how => ($_ <= $ss ? 'sessionstart' : 'prompt'), gens => [ $r->{gen} ],
                                 found => 0, missed => 0, carried => undef, tries => 0, rh => ($r->{rhs} || [])->[ $_ - 1 ] } } 1 .. $r->{n} ] };
    state_write($s);
    return $s;
}

# pending(source, reason): a SessionStart that rendered nothing in time owes the pages to the next
# prompt (a mark with no text).
sub pending {
    my ($src, $why, $tpath, %a) = @_;
    my $d = _dir() // return;
    my $off = defined $tpath && -f $tpath ? (-s _) : 0;
    eval { util::write_atomic("$d/pending.json", jsonc::encode_bytes(jsonc::obj(source => $src, reason => $why, at => util::iso(util::now()), offset => $off,
                                                                                (defined $a{was} && $a{was} ne '' ? (was => $a{was}) : ()))) . "\n", 0600) };
}

sub pending_read {
    my $d = _dir() // return undef;
    my $raw = util::read_file("$d/pending.json") // return undef;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' ? $j : undef;
}

sub pending_clear { my $d = _dir() // return; unlink "$d/pending.json" }

# scan(state, transcript path) -> pages found now (state updated in place): the marker of a page
# (`· page i of n · <gen>]`, of any render that carried it) in a row after the offset that is not
# the model's own text or a tool result. Reads at most $SCAN_MAX bytes per call, from where the
# last call stopped; a line longer than $SCAN_MAX is stepped over unread (counted in the state's
# `over`), never a stop for good.
sub scan {
    my ($s, $tpath) = @_;
    return 0 unless defined $tpath && -f $tpath;
    my @want = grep { !$_->{found} } @{ $s->{pages} || [] };
    return 0 unless @want;
    my %gens;
    for my $p (@want) { $gens{$_} = 1 for @{ $p->{gens} || [] } }
    open(my $fh, '<:raw', $tpath) or return 0;
    my $from = $s->{scanned} // $s->{offset} // 0;
    my $size = -s $fh;
    $from = $s->{offset} // 0 if $from > $size;
    seek($fh, $from, 0);
    # start at a line boundary
    if ($from > 0) { seek($fh, $from - 1, 0); my $c; read($fh, $c, 1); <$fh> if $c ne "\n" }
    my ($read, $skip) = (0, 0);
    my $found = 0;
    while (my $line = <$fh>) {
        my $len = length $line;
        if ($len > $SCAN_MAX) {
            last if $skip > 0 && $skip + $len > $SKIP_MAX;
            $skip += $len;
            $s->{over} = ($s->{over} // 0) + 1;
            next;
        }
        last if $read + $len > $SCAN_MAX;
        $read += $len;
        next unless grep { index($line, $_) >= 0 } keys %gens;
        my $j = eval { jsonc::decode($line) } or next;
        next unless ref $j eq 'HASH';
        my $type = $j->{type} // '';
        next if $type eq 'assistant';
        next if $type eq 'user' && ref $j->{message} eq 'HASH' && ref $j->{message}{content} eq 'ARRAY'
                && grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @{ $j->{message}{content} };
        my $text = util::text(join "\n", _strings($j));
        for my $p (@want) {
            next if $p->{found};
            for my $g (@{ $p->{gens} || [] }) {
                next unless $text =~ /\x{b7} page \Q$p->{i}\E of [0-9]+ \x{b7} \Q$g\E\]/;
                $p->{found} = 1;
                $p->{missed} = 0;
                $found++;
                last;
            }
        }
    }
    $s->{scanned} = $from + $read + $skip;
    close $fh;
    return $found;
}

sub _strings {
    my ($x) = @_;
    return ($x) if !ref $x;
    return map { _strings($_) } @$x if ref $x eq 'ARRAY';
    return map { _strings($x->{$_}) } sort keys %$x if ref $x eq 'HASH';
    return ();
}

# owed(state) -> the page the next prompt carries, or undef: the lowest page a Stop found missing,
# else the lowest page past the SessionStart pages that no prompt has carried yet.
sub owed {
    my ($s) = @_;
    for my $p (@{ $s->{pages} || [] }) { return $p if !$p->{found} && !$p->{undelivered} && $p->{missed} }
    for my $p (@{ $s->{pages} || [] }) { return $p if !$p->{found} && !$p->{undelivered} && $p->{how} eq 'prompt' && !defined $p->{carried} }
    return undef;
}

# give_up(state) -> [pages newly given up]: a page not found after $CARRY_MAX carries is undelivered
# (never carried again; verdict 2 rule 10).
sub give_up {
    my ($s) = @_;
    my @g;
    for my $p (@{ $s->{pages} || [] }) {
        next if $p->{found} || $p->{undelivered} || ($p->{tries} // 0) < $CARRY_MAX;
        $p->{undelivered} = 1;
        $p->{missed} = 0;
        push @g, $p;
    }
    return \@g;
}

# ---------------------------------------------------------------- the same compaction window
# Round 4 cost rule (remove only duplication): a page whose rows a page already delivered in this
# compaction window holds is not sent again in full; one line with its marker says it is unchanged
# since that delivery. Delivered is proven (a Stop or this prompt's scan found the earlier page's
# marker in the transcript), and the window is proven by a counter every main PreCompact moves
# (rulings/window, content-free): nothing is ever left out across a compaction.

sub _window_path { my $d = _dir(); return defined $d ? "$d/window" : undef }

# window() -> this session's compaction count as the PreCompact marks keep it (0 before any).
sub window {
    my $p = _window_path() // return 0;
    my $raw = util::read_file($p, 64) // return 0;
    return $raw =~ /\A([0-9]{1,9})\s*\z/ ? 0 + $1 : 0;
}

# prev_of(state of the render a refresh replaces, transcript path) -> [{i, n, rh, gen, at}]: its pages
# found delivered (a scan from where it stopped first), for the refresh's state.
sub prev_of {
    my ($old, $tpath) = @_;
    return [] unless ref $old eq 'HASH';
    eval { scan($old, $tpath) };
    return [ map { { i => $_->{i}, n => $old->{n}, rh => $_->{rh}, gen => $old->{gen}, at => $old->{at} } } grep { $_->{found} && defined $_->{rh} } @{ $old->{pages} || [] } ];
}

# same_as(state, render, page number) -> the delivered page of this window with the same rows, or undef.
sub same_as {
    my ($s, $r, $i) = @_;
    return undef unless ref $s eq 'HASH' && @{ $s->{prev} || [] } && ($s->{win} // -1) == window();
    my $rh = ($r->{rhs} || [])->[ $i - 1 ] // return undef;
    my ($pv) = grep { ($_->{rh} // '') eq $rh } @{ $s->{prev} };
    return $pv;
}

# unchanged_line(page number, pages, gen, the delivered page) -> the one line sent in its place.
sub unchanged_line {
    my ($i, $n, $gen, $pv) = @_;
    my $t = _day($pv->{at}) // '';
    $t =~ s/\A[0-9-]+ //;
    return _marker($i, $n, $gen) . " unchanged since $t: page $pv->{i} of $pv->{n} shown then ($pv->{gen}) holds the same rows"
         . ($i == 1 ? '; the latest summary is in the documents now and changed none of them.' : '.');
}

# ---------------------------------------------------------------- the command

# cli(argv…) -> exit code: `rulings pages --sid S [--cwd DIR] [--source compact|resume|fork]
# [--transcript PATH] [--page N] [--page-max N] [--max-pages N]`: page N as the hook prints it (its
# text alone), or one JSON line of what the pages hold (counts, sizes, the content hash; never
# text). --page-max (200 to 9,500) and --max-pages (1 to 4) render with a smaller budget, to see
# the fit. Read-only: no cache, no delivery state, no log row is written.
sub cli {
    my (@argv) = @_;
    my ($opt, $rest) = args::parse(\@argv, known => [qw(sid cwd root log-dir source transcript page page-max max-pages)]);
    die "usage: rulings pages --sid S [--page N] takes no other arguments\n" if @$rest;
    die "usage: --sid is required (this command reads one session's rulings)\n" if args::no_sid($opt->{sid});
    die "usage: --sid is not a session id\n" unless args::valid_sid($opt->{sid}) && !args::reserved_sid($opt->{sid});
    my $src = $opt->{source} // 'compact';
    die "usage: --source compact|resume|fork|startup|clear\n" unless $src =~ /\A(?:compact|resume|fork|startup|clear)\z/;
    my $pg = $opt->{page};
    die "usage: --page 1 to $MAX_PAGES\n" if defined $pg && !($pg =~ /\A[1-9]\z/ && $pg <= $MAX_PAGES);
    my $pm = $opt->{'page-max'} // $PAGE_MAX;
    die "usage: --page-max 200 to $PAGE_MAX\n" unless $pm =~ /\A[0-9]{3,4}\z/ && $pm >= 200 && $pm <= $PAGE_MAX;
    my $mp = $opt->{'max-pages'} // $MAX_PAGES;
    die "usage: --max-pages 1 to $MAX_PAGES\n" unless $mp =~ /\A[1-9]\z/ && $mp <= $MAX_PAGES;
    my $sid = $opt->{sid};
    rc::init(sid => $sid, writer => 'helper', flags => settings::flags_from($opt));
    my ($ix, $how, $parent, $unk) = index_of($sid, $src, defined $opt->{transcript} ? util::fsb($opt->{transcript}) : undef, write => 0);
    my $bk = bucket::resolve($sid, $opt->{cwd} // do { require Cwd; Cwd::getcwd() });
    my $r = render($ix, sid => $sid, store => ctx::store_chars(), parent => $parent, parent_unknown => $unk, page_max => 0 + $pm, max_pages => 0 + $mp,
                   others => others($sid, $bk->{path}), linked => eval { linked($sid) });
    if (defined $pg) {
        my $t = $r->{pages}[ $pg - 1 ];
        args::out($t) if defined $t;
        return 0;
    }
    my ($mc) = sort { $b <=> $a } @{ $r->{chars} };
    args::out(jsonc::encode(jsonc::obj(pages => $r->{n}, gen => $r->{gen}, chars => $r->{chars}, max_chars => $mc // 0,
                                       full_n => scalar @{ $r->{full} }, quoted_n => scalar @{ $r->{quoted} },
                                       counted_n => scalar @{ $r->{counted} }, full => $r->{full}, quoted => $r->{quoted},
                                       counted => $r->{counted}, lines_counted => $r->{lines_counted}, retired => $r->{retired},
                                       pairs => $r->{pairs}, asks => $r->{asks}, kept_n => scalar @{ $r->{kept} || [] }, kept => $r->{kept} || [], out => $r->{out} || [],
                                       ambiguous => $r->{ambiguous} // 0, others => $r->{others} // 0, index => $how,
                                       parts => jsonc::obj(map { ($_ => $r->{parts}{$_} // 0) } sort keys %{ $r->{parts} || {} }),
                                       enabled => jsonc::bool(enabled()))));
    return 0;
}

1;
