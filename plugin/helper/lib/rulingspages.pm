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

# Test seam (STORE_TEST_MODE only): STORE_TEST_RULINGS_DEADLINE_MS widens the deadline, never narrows it (util::wide_ms),
# for a case whose subject is what the pages say, not how long they took (RP-21, RP-197a, RP-197b).
sub deadline_ms { return util::wide_ms('STORE_TEST_RULINGS_DEADLINE_MS', $DEADLINE_MS) }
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
    # (VERDICT-21 rule 3: the order time `lo` first, as rulings::_epoch reads it)
    for my $k ($r->{oc} ? qw(lo last at) : qw(stamp at first_seen)) {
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
            pasted => "not the owner's own words (pasted, quoted or taken back in his message)",
            # (VERDICT-24 rule 2: words found only in another session's row read as a `[from …]` row the check does not find)
            other => "not checked (another session's line)");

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
    # (VERDICT-21 rule 2: an exact unit typed in another form prints its typed text, read back, too)
    my $w = defined $r->{us} || defined $r->{ue} ? $r->{uw} : rulings::quote_of($r->{text} // q{});
    return defined $w && length $w ? $w : undef;
}
# _tier_marks(row, tier) -> the mark of a row filed by the model, the same in full and quoted: what the check found
# (`not checked yet`, `not found in the transcript`, …) or that it is another session's line; none for the owner's.
sub _tier_marks {
    my ($r, $tier) = @_;
    return ($PROV{ $r->{prov} // 'unchecked' } // 'unchecked') if $tier eq 'unchecked';
    return "not checked (another session's line)" if $tier eq 'foreign';
    return ();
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
    my @m = _tier_marks($r, $tier);
    # P1, P3, rule 8: question not checked, the pinned owner time
    push @m, rulings::oc_notes($r);
    push @m, 'said ' . _day($r->{at}) if !$r->{oc} && $tier ne 'unchecked' && $tier ne 'foreign' && !defined $r->{stamp} && defined _day($r->{at});
    push @m, 'part replaced by ' . join(', ', @{ $r->{part_by} }) if @{ $r->{part_by} || [] } && !$r->{oc};
    push @m, "$r->{drift} later " . ($r->{drift} == 1 ? 'line words' : 'lines word') . ' it otherwise; these are the words of record' if $r->{drift};
    # (VERDICT-18 rule 4: the rows that repeat these words, by id, before the `model says` note that ends the row)
    push @m, reps_note($reps) if $reps && @$reps;
    push @m, _cut_note(rulings::oc_model($r, $sid8)) // () if $r->{oc};
    # (VERDICT-24 rule 1: a pair to a successor no check found as the owner's typing ended nothing; it is the summary
    # writer's note on the row)
    push @m, "model says: $r->{msaid}; unverified" if !$r->{oc} && defined $r->{msaid};
    return $t . join('', map { " \x{b7} $_" } @m);
}

# VERDICT-18 rule 4 (P1, P5; R18L-01): page room is given by distinct owner words. repeats(\@sections) marks, in placement
# order, every row of this session (an owner-checked or a model-filed row, not another session's) whose printed words
# are the same as those of an owner-checked ruling placed before it, or, for an owner-checked row, cut from them in the
# same typing (the same pinned time), when the two rows' checked facts are the same both ways (_same_facts, VERDICT-19
# rule 1): it gets `rep_of` and that ruling's item lists it in `reps`. Such a row shows by id beside that ruling
# (reps_note) wherever the ruling goes (in full, quoted, or counted) and takes no row of the page budget, however many
# there are; a row whose facts differ keeps a row of its own, so page room counts rows by distinct words and facts and
# the number of a summary's repeats never decides which distinct owner ruling shows its words. By the rows' checked
# words, facts and pins (folded, whole words), never a word list.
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
                next unless _same_facts($r, $c->{it}{row});
                if ($fw eq $c->{fw} || ($r->{oc} && index($c->{fw}, $fw) >= 0 && _same_typing($r, $c->{it}{row}))) { $f = $c; last }
            }
            if ($f) { $it->{rep_of} = $f->{it}{row}{id}; push @{ $f->{it}{reps} }, $r->{id}; next }
            push @first, { it => $it, fw => $fw } if $r->{oc} && $it->{tier} eq 'owner';
        }
    }
}

# _same_facts(row, ruling) -> 1 when an owner-checked row's checked facts beyond its words are the ruling's, both ways
# (VERDICT-19 rule 1, P1, P5; R19L-01): the same checked question or none on both (a dialog pick's question too), and
# the same plugin notes (other than when he said it), so a ruling shown by id beside another row never reads with a
# question, a pick or a note it does not have, nor loses one it has. A model-filed row has no checked fact of its own:
# beside a ruling of the same words it shows by id only (P1's default), whatever that ruling's facts.
sub _same_facts {
    my ($r, $f) = @_;
    return 1 unless $r->{oc};
    return 0 unless $f->{oc};
    my $q = sub { my ($t) = rulings::checked_text($_[0]) =~ / \(answer to "(.*)"\)\z/s; return $t // '' };
    return 0 if $q->($r) ne $q->($f);
    # (R22A-02: nor when he typed the words again; _same_typing compares that time)
    my $n = sub { return join "\n", sort grep { !/\A(?:said|typed again) / } rulings::oc_notes($_[0]) };
    return $n->($r) eq $n->($f) ? 1 : 0;
}

# _same_typing(row, ruling) -> 1 when both are pinned to the same typing of the owner (the same pinned time).
sub _same_typing {
    my ($r, $f) = @_;
    # (VERDICT-21 rule 3: by the order time `lo` first, the pinned time this test read before that rule)
    my ($a, $b) = ($r->{lo} // $r->{last} // $r->{at}, $f->{lo} // $f->{last} // $f->{at});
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
sub _subject { my ($r) = @_; return [] unless $r; return $r->{oc} ? rulings::subject_of((defined $r->{us} || defined $r->{ue}) && !defined $r->{uw} ? rulings::fact_text($r) : rulings::checked_text($r)) : $r->{subject} || [] }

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

# quoted_line(row, reps, tier) -> `- U-40 "keep 45 min" (retry, window)`, or undef when the row has no quoted
# words short enough (it goes to the count).
# VERDICT-20 rule 1 (P1; R20L-02): an owner-checked row's quoted form holds the words its line in full prints (_printed:
# its words of record, the whole message a cut was filed from), never the summary's quote, under the same bound, with
# the notes its line in full carries on those words (rulings::oc_word_notes: a take-back note, the paste mark); one
# whose words of record were not read back has no quoted form, so it is counted. A row filed by the model keeps the
# summary's quote, with the mark its line in full carries (_tier_marks), so no quote of the model's reads as words the
# check found the owner typed.
sub quoted_line {
    my ($r, $reps, $tier) = @_;
    my $q = $r->{oc} ? _printed($r) : rulings::quote_of($r->{text} // '');
    return undef unless defined $q && length($q) && length($q) <= $QUOTE_MAX;
    $q =~ s/\s+/ /g;
    my @w = @{ _subject($r) };
    @w = @w[0 .. 2] if @w > 3;
    return "- $r->{id} \"$q\"" . (@w ? ' (' . join(', ', @w) . ')' : '')
         . join('', map { " \x{b7} $_" } _tier_marks($r, $tier // 'owner'), rulings::oc_word_notes($r))
         . ($reps && @$reps ? " \x{b7} " . reps_note($reps) : '');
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

# VERDICT-22 rule 2 (P5; R22DC-02): owed_line(pages in all, rows, store, sid, the owed page numbers…) -> the bounded fixed
# line the last SessionStart page ($SS_PAGES) of a render that owes later pages to a prompt ends with: which pages, how many
# rows they hold, and the command that prints them now. No row text: its length does not depend on the rulings.
sub owed_line {
    my ($n, $rows, $store, $sid, @pg) = @_;
    my $b = eval { ctx::brand() } // 'plugin';
    my $pp = @pg == 1 ? "page $pg[0]" : 'pages ' . join(', ', @pg[ 0 .. $#pg - 1 ]) . " and $pg[-1]";
    my $cmd = (defined $store ? "$store " : '') . 'rulings pages --sid ' . ($sid // '') . " --page $pg[0]";
    return "[$b rulings \x{b7} $pp owed] Not on this page or the ones before it: $pp of $n, with $rows " . ($rows == 1 ? 'row' : 'rows')
         . ', which ' . (@pg == 1 ? 'goes with the next prompt' : 'go one with each next prompt') . '; '
         . (defined $store ? "`$cmd`" : "the plugin's `$cmd` command") . (@pg > 1 ? ' (then --page ' . join(', ', @pg[ 1 .. $#pg ]) . ')' : '')
         . ' prints ' . (@pg == 1 ? 'it' : 'them') . ' now.';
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
# round 23 (P5): compaction summaries in a fork's copied history that no document these pages read holds
our $FORK_SUMS_LINE = 'Not in these pages: the rulings of %s in the history this session copied when it forked. The plugin'
                    . ' holds no saved copy of %s, so they are only in %s.';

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
# VERDICT-21 rule 1 (b) (R21DC-02): a deadline's alarm that one of these evals swallowed dies again after it (as the
# check loops do, $LATE), and so does each row of the fit, so a render past its deadline stops within a row and the hook
# prints its fixed line in time, not after every remaining render (round 22: 200 rulings ran 2.4 s past the alarm)
sub _render2 {
    my ($ix, %a) = @_;
    my $r = _render($ix, %a);
    return $r unless $r->{qcount} && $r->{lastfull};
    my $q = eval { _render($ix, %a, qlast => 1) };
    die "rulings-deadline\n" if $rulingspages::LATE;
    return $q && _fewer($q, $r) ? $q : $r;
}
sub render {
    my ($ix, %a) = @_;
    # test seam (STORE_TEST_MODE only): STORE_TEST_RULINGS_RENDER_DELAY_MS makes the render that much slower after the
    # index was read, as many rulings would (VERDICT-21 rule 1 (b): the notice line with the count known)
    my $rd = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_RENDER_DELAY_MS} // '') : '';
    select(undef, undef, undef, $rd / 1000) if $rd =~ /\A[0-9]{1,5}\z/;
    die "rulings-deadline\n" if $rulingspages::LATE;
    my $r = _render2($ix, %a);
    return $r unless $r->{ocount};
    local $NOTE_MARK = 1;
    my $m = eval { _render2($ix, %a) };
    die "rulings-deadline\n" if $rulingspages::LATE;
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
    my $unk_line = unk_line($a{parent_unknown} // 0, $a{parent});
    # verdict 5 rule 4 (P5): the document lines that claim the owner or hold his words and that no
    # tier reads, by document and line (never their text)
    my $stray_line = stray_line($ix->{stray});
    return $none unless (grep { @{ $_->[1] } } @sections) || @{ $t->{kept} } || @amb || $oth || @{ $t->{out} || [] } || @{ $t->{fout} || [] } || length $link_line
                        || length $unk_line || length $stray_line;
    # every page starts with its marker line (and ` (continued)` after page 1)
    my $mlen = length(_marker($maxp, $maxp, 'x' x 8) . ' (continued)') + 1;
    my $cap = $max - $mlen;
    # VERDICT-22 rule 2 (P5; R22DC-02): the last SessionStart page keeps room for the owed-page line (owed_line, its widest
    # form) whenever later pages can exist, so a render that owes pages to a prompt names them on it within the budget
    my $oroom = $maxp > $SS_PAGES && !$a{no_oroom} ? length(owed_line($maxp, 99999, $a{store}, $a{sid}, $SS_PAGES + 1 .. $maxp)) + 1 : 0;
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
    my $resv = sub { return @pages + 1 == $SS_PAGES ? $oroom : 0 };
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
            die "rulings-deadline\n" if $rulingspages::LATE;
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
                if ($cur->{len} + $need <= $cap - ($last ? int($max / $TAIL_SHARE) : 0) - $resv->()) {
                    push @{ $cur->{lines} }, (length $hd ? ($hd) : ()), $line;
                    $parts{headings} += length($hd) + 1 if length $hd;
                    $parts{ !$it->{row} ? ($it->{pair} ? 'pairs' : 'retired') : $it->{tier} eq 'owner' ? 'rulings' : 'other_rows' } += length($line) + 1;
                    $cur->{len} += $need;
                    $cur->{sec} = $h;
                    push @full, $it->{row}{id}, @{ $it->{reps} || [] } if $it->{row};
                    $cur->{rows} += 1 + @{ $it->{reps} || [] } if $it->{row};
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
    my $free = sub { return $cap - $cur->{len} - $resv->() };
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
    # (the rows the tail's quoted lines name, for the page they land on: owed_line's count)
    my $trows = 0;
    # (every owner-checked ruling only counted, with a quoted form or none: render's note-free pass reads it)
    my $ocount = 0;
    for my $it ((grep { $_->{tier} eq 'owner' && !$_->{done} } @q), (grep { $_->{tier} eq 'owner' && $_->{done} } @q),
                (grep { $_->{tier} ne 'owner' } @q)) {
        die "rulings-deadline\n" if $rulingspages::LATE;
        my $ql = quoted_line($it->{row}, $it->{reps}, $it->{tier});
        if (!defined $ql) { $ocount++ if $it->{tier} eq 'owner'; push @counted, $it->{row}{id}, @{ $it->{reps} || [] }; next }
        my $need = length($ql) + 1 + ($qon ? 0 : length($qh) + 1);
        if ($used + $need + $keep > $free->() && @pages + 1 < $maxp && @{ $cur->{lines} }
            && length($ql) + 1 + length($qh) + 1 + $keep <= $cap) {
            for my $l (@tail) { push @{ $cur->{lines} }, $l; $cur->{len} += length($l) + 1; $parts{quoted} += length($l) + 1 }
            @tail = ();
            $cur->{rows} += $trows;
            $trows = 0;
            push @pages, $cur;
            $cur = { lines => [], len => 0, sec => undef };
            ($used, $qon) = (0, 0);
            $need = length($ql) + 1 + length($qh) + 1;
        }
        if ($used + $need + $keep <= $free->()) {
            push @tail, $qh unless $qon;
            push @tail, $ql;
            push @quoted, $it->{row}{id}, @{ $it->{reps} || [] };
            $trows += 1 + @{ $it->{reps} || [] };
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
    $cur->{rows} += $trows + (defined $cl ? scalar @counted : 0);
    my %fx =(($kept_line ne '' ? ($kept_line => 'approval_ids') : ()), ($out_line ne '' ? ($out_line => 'out_ids') : ()), ($fout_line ne '' ? ($fout_line => 'out_ids') : ()));
    my %qd = map { ($_ => 1) } grep { defined } $qh, map { quoted_line($_->{row}, $_->{reps}, $_->{tier}) } grep { $_->{row} } @skipped;
    $parts{ $fx{$_} // ($qd{$_} ? 'quoted' : 'counts') } += length($_) + 1 for @tail;
    push @pages, $cur if @{ $cur->{lines} };
    my $n = scalar @pages;
    # Round 23 (rule 2's room, P5): the room kept for the owed-page line never makes a page owed by itself. When the pages
    # past the last SessionStart page hold no more than about the line's room twice over, the render is made again
    # without that room, and kept when it then fits the SessionStart pages (no page owed, so no line); otherwise this
    # render stands, with its line. The extra render runs only for such a small spill, never for a quoted tail's pages.
    if ($n > $SS_PAGES && $oroom && !$a{no_oroom} && sum0(map { $_->{len} } @pages[ $SS_PAGES .. $#pages ]) <= 2 * $oroom) {
        my $r2 = eval { _render($ix, %a, no_oroom => 1) };
        die "rulings-deadline\n" if $rulingspages::LATE;
        return $r2 if $r2 && $r2->{n} <= $SS_PAGES;
    }
    # VERDICT-22 rule 2 (P5; R22DC-02): a render that owes pages to a prompt names them, with their rows and the command, at
    # the end of the last SessionStart page (its room kept above), so no page is missing without a line
    if ($n > $SS_PAGES) {
        my $ol = owed_line($n, sum0(map { $_->{rows} // 0 } @pages[ $SS_PAGES .. $#pages ]), $a{store}, $a{sid}, $SS_PAGES + 1 .. $n);
        push @{ $pages[ $SS_PAGES - 1 ]{lines} }, $ol;
        $pages[ $SS_PAGES - 1 ]{len} += length($ol) + 1;
        $parts{counts} += length($ol) + 1;
    }
    my $body =join "\n\x{0}\n", map { join "\n", @{ $_->{lines} } } @pages;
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
    return ($ix, $how, defined $ps ? substr($ps, 0, 8) : undef, unknown_of($sid, $ps, $src, $tpath));
}

# unknown_of(sid, parent sid | undef, source) -> 0, or how the page names rulings it cannot show
# (verdict 4 rule 10; verdict 5 rules 6 and 7): 1 a fork whose parent is not found, `chain` a fork
# whose parent's lineage does not reach a session whose rows are its own, `rows` copied rows (older
# than the session's first start) that name no session.
sub unknown_of {
    my ($sid, $ps, $src, $tp) = @_;
    my $j = eval { rulings::parent_note($sid) };
    my $cause = ref $j eq 'HASH' && $j->{unknown} ? ($j->{cause} // '') : undef;
    my $u = defined $ps ? ($cause // '') eq 'chain' ? 'chain' : 0
          : defined $cause ? ($cause eq 'rows' ? 'rows' : 1)
          : (($src // '') eq 'fork' || eval { sessions::fork_unknown($sid) }) ? 1 : 0;
    return $u if $u || !defined $ps;
    # round 23 (P5): a known parent whose pages hold no saved copy of a summary in the copied history (`sums:<n>`)
    $tp //= $sid eq (rc::sid() // '') ? rc::transcript() : undef;
    my $k = eval { rulings::copied_uncovered($sid, $tp, write => (rc::root_ok(q(handoff_root)) ? 1 : 0)) };
    die $@ if !defined $k && ($@ // '') eq "rulings-deadline\n";
    return $k ? "sums:$k" : 0;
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
# loop, the depth cut) sets `unknown`, and the page says so. Counted and noted in rulings/linked.json
# (ids, and the transcript and size each count's check read; v 4), so this session's later renders keep
# the lines while those checks still read every input there (VERDICT-20 rule 2, below). undef when no
# /clear is on the way, or none of those sessions filed a ruling and every link was followed.
#
# VERDICT-19 rule 2 (P2, P5; R19DC-01): each count rests on a window check that read every row of that session's own
# transcript that can be an input. Its last finished check does when no such row follows it (rulings::unread_since); else,
# with `until` (a clock time in ms: the start page's share, cmd/hook.pl), that session's check runs again on its own
# transcript (rulings::check `of`, in memory), as a resume's start check runs, every link up to four back sharing the one
# share. A count no such check backs (no transcript found, the share spent) is noted `unread`: its line says by form that a
# ruling named replaced there may be back in force, and its command names every owner ruling of that session's, in force
# or not (`all`). A cached `unread` link is counted again whenever a share is given.
#
# VERDICT-20 rule 2 (P2, P5; R20L-01): that holds at every render, not only the first. A cached count holds only while the
# transcript its check read has no row that can be an input after the size it was taken at; else, with `until`, the walk
# runs again (each link's check again where its own last finished check is older than an input, the one share); without
# `until` (PostCompact's comparison render, the `rulings pages` command) the line takes its unread form.
sub linked {
    my ($sid, %a) = @_;
    my $d = _dir();
    my $raw = defined $d ? util::read_file("$d/linked.json", 65536) : undef;
    my $j = defined $raw ? eval { jsonc::decode($raw) } : undef;
    my $tr = sub { my ($v) = @_; return ref $v && "$v" eq 'true' ? 1 : 0 };
    # VERDICT-20 rule 2 (P2, P5; R20L-01): a cached link holds only while the transcript its count's check read holds no row
    # that can be an input after the size it was taken at (_link_held, at every render, every link the walk reached after
    # the /clear, a link with nothing to count too). With `until` a link that no longer holds sends the walk back to its
    # check, in the page's one share; without it that link's line takes its unread form. A v3 cache (no size kept) holds
    # nothing, so the walk runs again
    if (ref $j eq 'HASH' && ($j->{v} // 0) == 4 && ref $j->{links} eq 'ARRAY') {
        my @c = grep { ref $_ eq 'HASH' && rulings::real_sid($_->{sid}, $sid) && ref $_->{ids} eq 'ARRAY' } @{ $j->{links} };
        my %held = map { ($_ => _link_held($c[$_])) } 0 .. $#c;
        if (!defined $a{until} || !grep { !$held{$_} } 0 .. $#c) {
            my @l = map { my $x = $c[$_]; { sid => $x->{sid}, n => scalar @{ $x->{ids} }, ids => $x->{ids}, near => $tr->($x->{near}), unread => ($held{$_} ? 0 : 1),
                                             all => (ref $x->{all} eq 'ARRAY' ? $x->{all} : $x->{ids}), by => (rulings::real_sid($x->{by}, $sid) ? $x->{by} : $x->{sid}) } }
                    grep { @{ $c[$_]{ids} } || (ref $c[$_]{all} eq 'ARRAY' && @{ $c[$_]{all} }) } 0 .. $#c;
            my $u = $tr->($j->{unknown});
            return @l || $u ? { links => \@l, unknown => $u } : undef;
        }
    }
    my (@links, %seen);
    my ($s, $after, $unk) = ($sid, 0, 0);
    # (round 20, P2 and P5: the check that read the rows of the session the walk reaches next. A fork's parent reached
    # after a /clear is the fork's history: its rows up to the fork, copied into the fork's transcript with the fork's
    # own inputs after them, are read by the fork's check, never by the parent's, whose transcript holds neither those
    # inputs nor anything the /clear continued. So the parent is counted with the pins of the nearest session after it
    # whose check read its rows (theirs win, the parent's own fill the rest), unread when that check is, and its line's
    # command prints them from that session. Decided by the link's form, never by a count or a word)
    my $rd;
    $seen{$sid} = 1;
    for my $hop (1 .. $rulings::FORK_DEPTH + 1) {
        my ($ps, $why) = _link_of($s);
        last unless defined $why;
        $after = 1 if $why eq 'clear';
        if ($hop > $rulings::FORK_DEPTH || !rulings::real_sid($ps, $s) || $seen{$ps}) { $unk = 1 if $after; last }
        if ($after) {
            my ($pins, $unread, $by, $btp, $bsz);
            if ($why eq 'fork' && $rd) { ($pins, $unread, $by, $btp, $bsz) = ({ %{ rulings::pins_of($ps) }, %{ $rd->{pins} } }, @$rd{qw(unread by tp size)}) }
            else { ($pins, $unread, $btp, $bsz) = _link_pins($ps, $a{tp}, $a{until}); $by = $ps }
            $rd = { pins => $pins, unread => $unread, by => $by, tp => $btp, size => $bsz };
            my ($ids, $all) = _own_ids($ps, eval { sessions::own_since($s) }, $pins);
            # (VERDICT-20 rule 2: every session reached with an owner ruling of its own is kept with the transcript and size
            # its check read, so a later input there is seen at the next render even where nothing is counted now)
            push @links, { sid => $ps, n => scalar @$ids, ids => $ids, near => ($hop == 1 ? 1 : 0), unread => $unread, all => $all, by => $by,
                           tp => ($unread ? undef : $btp), size => ($unread ? undef : $bsz), show => (@$ids || ($unread && @$all) ? 1 : 0) }
                if @$ids || @$all;
        }
        $seen{$ps} = 1;
        $s = $ps;
    }
    return undef unless $after;
    eval { util::write_atomic("$d/linked.json", jsonc::encode_bytes(jsonc::obj(v => 4, links => [ map { jsonc::obj(sid => $_->{sid}, ids => $_->{ids}, near => jsonc::bool($_->{near}),
                                                                                                                  unread => jsonc::bool($_->{unread}), all => $_->{all}, by => $_->{by},
                                                                                                                  (defined $_->{tp} ? (tp => util::text($_->{tp}) // '', size => 0 + $_->{size}) : ())) } @links ],
                                                                              unknown => jsonc::bool($unk))) . "\n", 0600) }
        if $a{write} && defined $d && rc::root_ok('handoff_root');
    @links = grep { $_->{show} } @links;
    return @links || $unk ? { links => \@links, unknown => $unk } : undef;
}

# _link_pins(sid, this session's transcript | undef, until ms | undef) -> (pins, 1 when no check backs them, the transcript
# that check read and its size before the check | undef): a linked session's pins, from a window check that read every row
# of its own transcript that can be an input (VERDICT-19 rule 2). The size is taken before the test or the check, so a row
# written meanwhile is read again at the next render (linked: VERDICT-20 rule 2).
sub _link_pins {
    my ($ps, $tp, $until) = @_;
    my $ptp = _link_tp($ps, $tp);
    return (rulings::pins_of($ps), 1) unless defined $ptp;
    my $sz = -s $ptp;
    $sz = defined $sz && $sz =~ /\A[0-9]+\z/ ? 0 + $sz : 0;
    return (rulings::pins_of($ps), 0, $ptp, $sz) unless eval { rulings::unread_since($ps, $ptp) } // 1;
    my $left = defined $until ? $until - util::clock_ms() : 0;
    return (rulings::pins_of($ps), 1) if $left < 1;
    my ($p) = deadline($left, sub { my (undef, undef, $x) = rulings::check($ps, undef, $ptp, of => 1); return $x });
    return ref $p eq 'HASH' ? ($p, 0, $ptp, $sz) : (rulings::pins_of($ps), 1);
}

# _link_held(cached link) -> 1 while the check that backed a cached count still reads every input of its session: the
# transcript that check read holds no row that can be an input after the size it was taken at (rulings::inputs_after), by
# the row's form alone. A link noted unread, or with no transcript and size noted, is not held.
sub _link_held {
    my ($x) = @_;
    return 0 if ref $x->{unread} && "$x->{unread}" eq 'true';
    my ($t, $z) = ($x->{tp}, $x->{size});
    return 0 unless defined $t && !ref $t && $t ne '' && defined $z && !ref $z && $z =~ /\A[0-9]+\z/;
    my $f = util::fsb($t);
    return 0 unless -f $f && !-l $f;
    return (eval { rulings::inputs_after($f, $z) } // 1) ? 0 : 1;
}

# _link_tp(sid, this session's transcript | undef) -> a linked session's own transcript (bytes), or undef: the file of its
# name beside this session's (a /clear starts the new session in the same project folder), else the one its last finished
# check read, else its own as gsd::transcript_path finds it from the working folder.
sub _link_tp {
    my ($ps, $tp) = @_;
    if (defined $tp && !ref $tp && $tp ne '') {
        my $ft = util::fsb($tp);
        (my $dir = $ft) =~ s{/[^/]*\z}{};
        my $f = "$dir/$ps.jsonl";
        return $f if $dir ne $ft && -f $f && !-l $f;
    }
    my $c = eval { rulings::checked($ps) };
    my $t = $c ? util::fsb($c->{tp}) : undef;
    return $t if defined $t && $t ne '' && -f $t;
    my $g = eval { require "gsd.pm"; gsd::transcript_path($ps, undef, eval { require Cwd; Cwd::getcwd() }) };
    return defined $g && -f $g ? $g : undef;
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

# _own_ids(sid, cut epoch | undef, pins | undef) -> ([the ids of sid's own rulings in force], [the ids of its own owner
# rulings in force or not]), from its own documents dated up to cut (its later work is not the linked session's), with
# the pins given (else its stored pins; read only).
sub _own_ids {
    my ($ps, $cut, $pins) = @_;
    my $docs = [ grep { !defined $_->{import} && !defined $_->{foreign} && (!defined $cut || ($_->{cepoch} // $_->{epoch} // 0) <= $cut) } @{ rulings::docs_for($ps, undef) } ];
    my @loaded = grep { defined } map { rulings::_load($_) } @$docs;
    my $ix = rulings::build(\@loaded, pins => $pins // rulings::pins_of($ps));
    my @own = grep { !defined $_->{ns} } @{ $ix->{rows} || [] };
    return ([ map { $_->{id} } grep { _ruling($_) } @own ], [ map { $_->{id} } grep { _ruling({ %$_, state => 'active' }) } @own ]);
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
        next unless ref $x eq 'HASH' && ($x->{n} || ($x->{unread} && @{ $x->{all} || [] }));
        my $s8 = substr($x->{sid}, 0, 8);
        next if grep { ($_->{ns} // '') eq $s8 } @{ $ix->{rows} || [] };
        # (VERDICT-19 rule 2: a count no check of every input there backs says so, and its command names every owner ruling)
        my @ids = $x->{unread} ? @{ $x->{all} } : @{ $x->{ids} };
        push @out, 'Not in these pages: ' . ($x->{near} ? 'the session before /clear' : 'a session further back, before a /clear')
                 . " ($s8)" . ($x->{near} ? '' : ',') . " filed $x->{n} " . ($x->{n} == 1 ? 'ruling' : 'rulings') . ' in force'
                 . ($x->{unread} ? " by the plugin's last check of its inputs, which is older than its last input there: a ruling it"
                                 . ' named replaced or not in force may be back in force' : '')
                 . (defined $store ? " (`$store rulings show --sid " . ($x->{by} // $x->{sid}) . ' ' . id_span(@ids) . '` prints them'
                                   . ($x->{unread} ? ', in force or not' : '') . ')' : '') . '.';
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
# (lane B's round-23 item 4, the root's long-term option: one process alarm serves every deadline, so a deadline run
# inside another, the parent's check inside a render under its hook's deadline, cancelled the outer alarm when it
# returned, and the outer code ran on to its end, late. Now $END_AT holds the clock the running deadline ends at: a
# nested one ends no later than the one around it, and when it returns it arms the outer alarm again with the time that
# deadline has left, at once when none is left, so the outer deadline still cuts its code at its time. RP-175a)
our $END_AT;
sub _arm {
    my ($hires, $ms) = @_;
    if ($hires) { Time::HiRes::ualarm($ms > 0 ? (int($ms * 1000) || 1) : 0) } else { alarm($ms > 0 ? (int(($ms + 999) / 1000) || 1) : 0) }
}
sub deadline {
    my ($ms, $code) = @_;
    return (undef, 'deadline') if $ms <= 0;
    my $hires = eval { require Time::HiRes; 1 };
    my $t0 = util::clock_ms();
    my $outer = $END_AT;
    my $end = defined $outer && $outer < $t0 + $ms ? $outer : $t0 + $ms;
    my (@r, $ok, $e, $late);
    {
        local $LATE = 0;
        local $END_AT = $end;
        $ok = eval {
            local $SIG{ALRM} = sub { $LATE = 1; die "rulings-deadline\n" };
            _arm($hires, $end > $t0 ? $end - $t0 : 0.001);
            @r = $code->();
            _arm($hires, 0);
            1;
        };
        $e = $@;
        _arm($hires, 0);
        $late = $LATE || util::clock_ms() - $t0 > $ms || util::clock_ms() > $end ? 1 : 0;
    }
    my @ret = ($r[0], undef);
    if (!$ok || $late) {
        # a write the alarm cut leaves this process's temp file (util::write_atomic): remove it
        my $d = eval { _dir() };
        if (defined $d && opendir(my $dh, $d)) { unlink map { "$d/$_" } grep { /\.tmp-\Q$$\E-[0-9a-f]{4}\z/ } readdir $dh; closedir $dh }
        @ret = (undef, $late || ($e // '') =~ /rulings-deadline/ ? 'deadline' : 'error');
    }
    # (VERDICT-24 rule 4: this deadline's cleanup runs first, with no alarm armed, so no outer alarm can cut it or ring
    # inside its eval, where the die would be swallowed and the outer's code would run on with its alarm gone; round 25
    # set 2. Then an outer deadline with time left gets its alarm back for that time. One whose time is gone never gets a
    # sub-millisecond alarm, which could ring after the outer's eval had ended and kill the process, R24DC-02: it is late
    # and stops synchronously inside its own scope: its flag is set (an eval in its code that swallows the die cannot hide
    # it) and its code is left by a die its own eval catches, so no signal is pending once it returns)
    if (defined $outer) {
        my $left = $outer - util::clock_ms();
        if ($left >= 1) { _arm($hires, $left) } else { $LATE = 1; die "rulings-deadline\n" }
    }
    return @ret;
}

# ---------------------------------------------------------------- delivery state (no text)

sub _dir { my $d = rc::sid_dir(); return defined $d ? "$d/rulings" : undef }

sub state_read {
    my $d = _dir() // return undef;
    my $raw = util::read_file("$d/pages.json") // return undef;
    my $j = eval { jsonc::decode($raw) };
    return undef unless ref $j eq 'HASH' && ($j->{v} // 0) == $V;
    # (VERDICT-24 rule 3: the live-branch walk, kept only when whole; an earlier state's mark `ck` is read again by a walk)
    delete $j->{ck};
    my $bw = exists $j->{bw} ? _bw_valid($j->{bw}, 1e15) : undef;
    if ($bw) { $j->{bw} = $bw } else { delete $j->{bw} }
    return $j;
}

sub state_write {
    my ($s) = @_;
    my $d = _dir() // return;
    my @p = map {
        my $x = $_;
        jsonc::obj(i => $x->{i}, chars => $x->{chars}, how => $x->{how}, gens => $x->{gens} || [], found => jsonc::bool($x->{found}),
                   missed => jsonc::bool($x->{missed}), carried => $x->{carried}, tries => $x->{tries} // 0,
                   undelivered => jsonc::bool($x->{undelivered}), (defined $x->{rh} ? (rh => $x->{rh}) : ()), ($x->{lined} ? (lined => jsonc::bool(1)) : ()),
                   ($x->{lined} && _sv($x->{ld}) && _iv($x->{lo}) ? (ld => $x->{ld}, lo => 0 + $x->{lo},
                       (_sv($x->{lu}) && $x->{lu} ne '' && _iv($x->{lf}) ? (lu => $x->{lu}, lf => 0 + $x->{lf}) : ())) : ()),
                   ($x->{found} && $x->{ron} && !$x->{on} ? (ron => jsonc::bool(1)) : ()),
                   (defined $x->{same} ? (same => $x->{same}) : ()), (defined $x->{co} ? (co => $x->{co}) : ()), hd => [ grep { defined && !ref } @{ ref $x->{hd} eq 'ARRAY' ? $x->{hd} : [] } ],
                   ($x->{found} && defined $x->{fo} ? (fu => $x->{fu} // '', fo => $x->{fo}) : ()),
                   ($x->{found} && $x->{on} ? (on => jsonc::bool(1)) : ()))
    } @{ $s->{pages} || [] };
    my @pv = map { jsonc::obj(i => $_->{i}, n => $_->{n}, rh => $_->{rh}, gen => $_->{gen}, at => $_->{at}) } @{ $s->{prev} || [] };
    my $bw = _bw_json($s->{bw});
    util::write_atomic("$d/pages.json", jsonc::encode_bytes(jsonc::obj(v => $V, sid => $s->{sid}, gen => $s->{gen}, source => $s->{source},
        at => $s->{at}, offset => $s->{offset}, scanned => $s->{scanned}, n => $s->{n}, ss => $s->{ss}, logged => jsonc::bool($s->{logged}),
        done => jsonc::bool($s->{done}), over => $s->{over} // 0,
        rows => $s->{rows} || [], pages => \@p, (@pv ? (prev => \@pv, win => $s->{win}) : ()), ($bw ? (bw => $bw) : ()))) . "\n", 0600);
}

# _bw_json(walk) -> the live-branch walk as the state keeps it (VERDICT-24 rule 3: its place across turns), or undef
sub _bw_json {
    my ($w) = @_;
    return undef unless ref $w eq 'HASH';
    my $m = $w->{m} // '';
    return jsonc::obj(m => 'fo') if $m eq 'fo';
    return jsonc::obj(m => 'all', (defined $w->{te} ? (te => $w->{te}) : ())) if $m eq 'all';
    return undef unless $m eq 'ch';
    my $one = sub {
        my ($x) = @_;
        return (t => $x->{t}, ts => $x->{ts}, te => $x->{te}, c => $x->{c}, p => $x->{p}, on => [ @{ $x->{on} || [] } ],
                fin => jsonc::bool($x->{fin}), ($x->{lng} ? (lng => jsonc::bool(1)) : ()), ($x->{ps} ? (ps => jsonc::bool(1)) : ()),
                (($x->{pu} // '') ne '' ? (pu => $x->{pu}, pts => $x->{pts}, pte => $x->{pte}, ppar => $x->{ppar}, pkey => jsonc::bool($x->{pkey})) : ()),
                ($x->{pok} ? (pok => jsonc::bool(1)) : ()));
    };
    return jsonc::obj(m => 'ch', $one->($w), ($w->{rw} ? (rw => jsonc::bool(1)) : ()),
                      (_iv($w->{rs}) ? (rs => $w->{rs}) : ()), ($w->{rx} ? (rx => jsonc::bool(1)) : ()),
                      as => [ map { jsonc::obj($one->($_)) } @{ $w->{as} || [] } ]);
}

# _sv(v) -> 1 for a plain string value; _iv(v) -> 1 for an offset (digits)
sub _sv { return defined $_[0] && !ref $_[0] ? 1 : 0 }
sub _iv { return defined $_[0] && !ref $_[0] && $_[0] =~ /\A[0-9]{1,15}\z/ ? 1 : 0 }

# VERDICT-23 rule 1 (P5; R23DC-02): digest(text) -> 16 hex of the sha256 of the text's UTF-8 form. A page's delivery state
# keeps the digest of each text a hook printed for it (`hd`: the page as rendered, or a prompt's whole added context with
# it), never the text; a hook row proves the page only when its whole content has one of those digests.
sub digest {
    my ($t) = @_;
    return undef unless defined $t && !ref $t;
    my $b = $t;
    utf8::upgrade($b);
    utf8::encode($b);
    return substr(sha::hex256($b), 0, 16);
}

# note_printed(page number, gen, text) -> the prompt hook printed this text (the page, or the one-line unchanged page,
# with what goes beside it) for that page of the state's render: its digest joins the page's `hd`. 1 when written.
sub note_printed {
    my ($i, $gen, $text) = @_;
    my $s = state_read() or return 0;
    return 0 unless ($s->{gen} // '') ne '' && grep { $_ eq ($gen // '') } map { @{ $_->{gens} || [] } } @{ $s->{pages} || [] };
    my ($p) = grep { ($_->{i} // 0) == $i } @{ $s->{pages} || [] };
    my $h = digest($text);
    return 0 unless $p && defined $h;
    $p->{hd} = [ grep { defined && !ref } @{ ref $p->{hd} eq 'ARRAY' ? $p->{hd} : [] } ];
    return 1 if grep { $_ eq $h } @{ $p->{hd} };
    push @{ $p->{hd} }, $h;
    state_write($s);
    return 1;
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
                                 found => 0, missed => 0, carried => undef, tries => 0, rh => ($r->{rhs} || [])->[ $_ - 1 ],
                                 # (VERDICT-23 rule 1: a start page's hook prints the page as rendered, nothing beside it)
                                 hd => [ grep { defined } digest(($r->{pages} || [])->[ $_ - 1 ]) ] } } 1 .. $r->{n} ] };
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
                                                                                (defined $a{was} && $a{was} ne '' ? (was => $a{was}) : ()),
                                                                                ($a{lined} ? (lined => jsonc::bool(1)) : ()))) . "\n", 0600) };
}

sub pending_read {
    my $d = _dir() // return undef;
    my $raw = util::read_file("$d/pending.json") // return undef;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' ? $j : undef;
}

sub pending_clear { my $d = _dir() // return; unlink "$d/pending.json" }

# VERDICT-21 rule 1 (P5; R21DC-02): delivered(transcript path) -> (1, 'delivered') when the compaction words may leave
# rows to the pages: this session's last render of them reached the model since the transcript's newest compaction;
# else (0, why). Default deny on delivery, as on the count (sessions::rulings_unfiled), so the pages' words need both:
#   - `owed`: pages are owed to a prompt (pending.json: a start render that missed its deadline, a refresh; start-owed:
#     a compaction whose start pages never ran with the setting on);
#   - `none`: no render of this session's pages (no delivery state, another session's, or one with no pages);
#   - `missed`: a page of the last render is not found in the transcript after its offset (the Stop's scan, or one
#     more scan here, in memory, within $DELIVERED_SCAN_MS), or its own row no longer lies on the live branch (branch,
#     VERDICT-23 rule 1), or that read did not finish within the same time;
#   - `older`: a main compaction boundary lies past that render's offset, other than the boundary of the compaction a
#     start render ran in (Claude Code writes it after the start hooks: the first one past the offset, with no message
#     or reply before it), or the transcript is not there or cannot be read that far.
# Reads only: nothing is written, so the Stop's delivery log stays its own.
our $DELIVERED_SCAN_MS = 1000;
our $FRESH_SCAN_MAX = 64 * 1024 * 1024;
sub delivered {
    my ($tpath) = @_;
    my $d = _dir() // return (0, 'none');
    return (0, 'owed') if -e "$d/pending.json" || -e "$d/start-owed";
    my $s = state_read() or return (0, 'none');
    my $sid = rc::sid();
    return (0, 'none') unless defined $sid && ($s->{sid} // '') eq $sid;
    my @p = @{ $s->{pages} || [] };
    return (0, 'none') unless @p && ($s->{n} // -1) == @p;
    my $tp = defined $tpath && !ref $tpath && $tpath ne '' && -f $tpath ? $tpath : undef;
    return (0, 'older') unless defined $tp;
    # VERDICT-23 rule 1 (P5; R23DC-01): every found page's own row must still lie on the live branch (branch); a check
    # that does not finish within the scan's time proves nothing
    # (VERDICT-24 rule 3: the walk goes on from the place the turns' ends kept; one that has not decided every found page
    # within the time proves nothing)
    my ($ok) = deadline($DELIVERED_SCAN_MS, sub {
        scan($s, $tp) if grep { !$_->{found} } @p;
        branch($s, $tp) // return 0;
        _unfind($s, branch_off($s));
        return $s->{bwu} ? 0 : 1;
    });
    return (0, 'missed') if !$ok || grep { !$_->{found} } @p;
    return _render_fresh($s, $tp) ? (1, 'delivered') : (0, 'older');
}

# _render_fresh(state, transcript path) -> 1 when no main compaction boundary lies past the render's offset, apart from
# the first one of a compaction's start render with no message or reply before it (sessions::count_fresh's form)
sub _render_fresh {
    my ($s, $tp) = @_;
    my $off = $s->{offset};
    return 0 unless defined $off && !ref $off && $off =~ /\A[0-9]{1,15}\z/;
    my $size = -s $tp;
    return 0 unless defined $size && $size >= $off;
    return 1 if $size == $off;
    return 0 if $size - $off > $FRESH_SCAN_MAX;
    open(my $fh, '<:raw', $tp) or return 0;
    seek($fh, $off, 0) or return 0;
    my $left = ($s->{source} // '') eq 'compact' ? 1 : 0;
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
    return 1;
}

# VERDICT-21 rule 1 (b) (P5; R21DC-02): late_line(…) -> the one fixed line a start page or a prompt page prints when its
# render missed the deadline, so the model is never left with nothing: the pages could not be built in time, the command
# that prints them, and the counts. It needs no render: its length does not depend on the rulings' text.
# VERDICT-22 rule 2 (P5; R22DC-01): a start page 2 or 3 prints it too, naming its page (`page`), which the next prompt
# carries (late_mark); a prompt's line names only the pages owed (`owed`; none given: the whole render, page 1 on).
# VERDICT-22 rule 3 (P5; R22DC-03): it states what it read, per source, as the page in time would: this session's count as
# this session's (with a fork's known parent, as theirs: `parent`), the rows of other sessions the index lists, a fork
# whose parent's rulings are only in the summary (`unk`), the linked /clear counts (`linked`, read before the deadline),
# the other sessions' count line (`others`, `oread` 1); what was not read before the deadline is said to be unknown
# (`nf` undef, `oread` 0), so it never states a bare `0 rulings are in force` where the page would name more.
# late_line(nf =>, store =>, sid =>, page =>, owed => [n…], parent =>, unk =>, ix =>, linked =>, others =>, oread =>)
sub late_line {
    my (%a) = @_;
    my $b = eval { ctx::brand() } // 'plugin';
    my ($store, $sid, $pg) = ($a{store}, $a{sid} // '', $a{page});
    # (the last start page would have named the pages owed after it: its line names them as far as the pages run)
    my $tail = defined $pg && $pg == $SS_PAGES && $SS_PAGES < $MAX_PAGES;
    my @owed = defined $pg && $pg > 1 ? ($tail ? ($pg .. $MAX_PAGES) : ($pg)) : @{ $a{owed} || [] };
    my $cmd = (defined $store ? "$store " : '') . "rulings pages --sid $sid --page " . (@owed ? $owed[0] : 1);
    my $head = defined $pg && $pg > 1
        ? "[$b rulings \x{b7} page $pg not built in time] Page $pg" . ($tail ? ' and any page after it' : '') . " of the owner's rulings"
          . " pages, if they run that far, could not be built within this hook's time limit, so " . ($tail ? 'none is' : 'it is not')
          . ' shown here; ' . ($tail ? 'they' : 'it') . ' may hold rulings the latest summary left out, and the next prompt'
          . ($tail ? 's carry them, one each.' : ' carries it.')
        : "[$b rulings \x{b7} pages not built in time] The owner's rulings pages could not be built within this hook's time"
          . ' limit, so no page is shown here; they may hold rulings the latest summary left out.';
    my @s;
    my $ix = ref $a{ix} eq 'HASH' ? $a{ix} : undef;
    my $whose = defined $a{parent} ? "this session and the session this one forked from ($a{parent})" : 'this session';
    if (defined $a{nf} && $a{nf} =~ /\A[0-9]{1,9}\z/) {
        push @s, ($a{nf} == 1 ? '1 ruling is' : "$a{nf} rulings are") . " in force in $whose.";
        my $fn = $ix ? scalar(grep { defined $_->{ns} && _ruling($_) } @{ $ix->{rows} || [] }) : 0;
        push @s, "The pages also list $fn " . ($fn == 1 ? 'ruling' : 'rulings') . ' of other sessions, as filed there.' if $fn;
    } else {
        push @s, 'How many rulings are in force here could not be read in time either.';
    }
    my $ul = defined $a{unk} ? unk_line($a{unk}, $a{parent}) : '';
    push @s, $ul if length $ul;
    (my $ll = linked_line($a{linked}, $store, $ix || {})) =~ s/\n/ /g;
    push @s, $ll if length $ll;
    if (defined $a{oread}) {
        my $ol = $a{oread} ? others_line($a{others}, $store, $sid) : 'Whether other sessions in this bucket filed rulings could not be read in time.';
        push @s, $ol if length $ol;
    }
    my $run = 'Run ' . (defined $store ? '' : "the plugin's ") . "`$cmd`" . (defined $store ? '' : ' command');
    $run .= !@owed ? ' (then --page 2, 3 and 4, as far as the pages run) to read them.'
          : @owed == 1 ? ' to read it' . (defined $pg && $pg > 1 ? ' now' : '') . '.'
          : ' (then --page ' . join(', ', @owed[ 1 .. $#owed ]) . ') to read them.';
    return join ' ', $head, @s, $run;
}

# unk_line(unknown_of's value, parent sid8 | undef) -> the line a page prints for rulings it cannot show (verdict 4 rule 10,
# verdict 5 rules 6 and 7), or ''.
sub unk_line {
    my ($pu, $parent) = @_;
    if ($pu && $pu =~ /\Asums:([0-9]{1,3})\z/) {
        return $1 == 1 ? sprintf($FORK_SUMS_LINE, 'a compaction summary', 'it', 'that summary')
                       : sprintf($FORK_SUMS_LINE, "$1 compaction summaries", 'them', 'those summaries');
    }
    return !$pu ? '' : $pu eq 'chain' ? (defined $parent ? $FORK_CHAIN_LINE : $FORK_UNKNOWN_LINE)
         : defined $parent ? '' : $pu eq 'rows' ? $FORK_ROWS_LINE : $FORK_UNKNOWN_LINE;
}

# VERDICT-22 rule 2 (P5; R22DC-01): late_mark(page, source, transcript) -> a start page 2 or 3 whose render missed its
# deadline owes itself to the next prompt (rulings/late-<n>.json, no text: the start's source and the transcript's size);
# late_take(state) applies the marks of this state's start (same source, a size not before the render's offset) to it as
# pages missed and already named by a fixed line, and removes every mark. 1 when the state changed.
sub late_mark {
    my ($n, $src, $tpath) = @_;
    my $d = _dir() // return;
    my $off = defined $tpath && -f $tpath ? (-s _) : 0;
    eval { util::write_atomic("$d/late-$n.json", jsonc::encode_bytes(jsonc::obj(page => 0 + $n, source => $src, offset => $off, at => util::iso(util::now()))) . "\n", 0600) };
}
sub late_take {
    my ($s) = @_;
    my $d = _dir() // return 0;
    my $ch = 0;
    for my $n (2 .. $SS_PAGES) {
        my $f = "$d/late-$n.json";
        next unless -e $f;
        my $j = eval { jsonc::decode(util::read_file($f, 4096) // '') };
        unlink $f;
        next unless ref $j eq 'HASH' && ref $s eq 'HASH' && !$s->{done} && ($j->{source} // '') eq ($s->{source} // '');
        my ($mo, $so) = ($j->{offset} // '', $s->{offset} // '');
        next unless !ref $mo && !ref $so && $mo =~ /\A[0-9]{1,15}\z/ && $so =~ /\A[0-9]{1,15}\z/ && $mo >= $so;
        my ($p) = grep { $_->{i} == $n } @{ $s->{pages} || [] };
        next unless $p && !$p->{found} && !$p->{undelivered} && ($p->{how} // '') eq 'sessionstart';
        $p->{missed} = 1;
        $p->{lined} = 1;
        $ch = 1;
    }
    return $ch;
}

# VERDICT-22 R22DC-05 (the root's long-term option): owed_pages(state) -> the pages owed to a prompt (owed's set, all of
# them), so a missed render's fixed line names only those, and prints once per owed render (`lined`).
sub owed_pages {
    my ($s) = @_;
    return grep { !$_->{found} && !$_->{undelivered} && ($_->{missed} || (($_->{how} // '') eq 'prompt' && !defined $_->{carried})) } @{ $s->{pages} || [] };
}

# pending_lined() -> the pages owed to the next prompt as a whole render are marked as named by a fixed line (once per
# owed render: R22DC-05); 1 when they already were.
sub pending_lined {
    my $d = _dir() // return 0;
    my $j = pending_read() // return 0;
    return 1 if $j->{lined};
    eval { util::write_atomic("$d/pending.json", jsonc::encode_bytes(jsonc::obj((map { ($_ => $j->{$_}) } grep { defined $j->{$_} } qw(source reason at offset was)), lined => jsonc::bool(1))) . "\n", 0600) };
    return 0;
}

# VERDICT-25 rule 3 (P5; R25DC-04): a prompt's line naming owed pages counts as given only while its own hook row lies on
# the live branch. The prompt that prints it notes it (note_lined: `lined`, the digest of the prompt's whole added
# context, `ld`, and the transcript's size then, `lo`); a later prompt whose page misses its time again prints nothing
# for those pages only when a read it finished within $LINE_CHECK_MS proves that row on the branch (line_check for a
# state's pages, pending_named for a whole render owed), so a rewind past the line's prompt brings the line back. A line
# a start page printed (no `ld`) stands as before: no rewind reaches back past a start's rows.
our $LINE_CHECK_MS = 200;

# note_lined([page numbers] | 'pending', text, transcript) -> 1 when the line's note was written
sub note_lined {
    my ($which, $text, $tpath) = @_;
    my $h = digest($text) // return 0;
    my $off = defined $tpath && !ref $tpath && $tpath ne '' && -f $tpath ? (-s _) : 0;
    if (!ref $which) {
        my $d = _dir() // return 0;
        my $j = pending_read() // return 0;
        eval { util::write_atomic("$d/pending.json", jsonc::encode_bytes(jsonc::obj((map { ($_ => $j->{$_}) } grep { defined $j->{$_} } qw(source reason at offset was)),
                                                                                     lined => jsonc::bool(1), ld => $h, lo => $off)) . "\n", 0600) };
        return 1;
    }
    my $s = state_read() or return 0;
    my %n = map { ($_ => 1) } @$which;
    my $c = 0;
    for my $p (grep { $n{ $_->{i} } && !$_->{found} } @{ $s->{pages} || [] }) {
        $p->{lined} = 1;
        @$p{qw(ld lo)} = ($h, $off);
        delete @$p{qw(lu lf)};
        $c++;
    }
    state_write($s) if $c;
    return $c ? 1 : 0;
}

# line_check(state, transcript) -> the state read again for its owed pages' lines (scan, then the branch read, within
# $LINE_CHECK_MS): a found page off the branch is owed again, a line off it is spent, `lon` marks a line proven on.
# The state is written.
sub line_check {
    my ($s, $tp) = @_;
    deadline($LINE_CHECK_MS, sub { scan($s, $tp); branch($s, $tp); return 1 });
    _unfind($s, branch_off($s));
    state_write($s);
    return 1;
}

# pending_named(transcript) -> 1 when the whole render owed (pending) was named by a line that still counts: a start
# page's (no digest), or a prompt's whose own hook row a read finished now proves on the live branch
sub pending_named {
    my ($tp) = @_;
    my $j = pending_read() // return 0;
    return 0 unless $j->{lined};
    return 1 unless _sv($j->{ld});
    return 0 unless _iv($j->{lo});
    my $t = { sid => rc::sid(), offset => 0 + $j->{lo}, scanned => 0 + $j->{lo},
              pages => [ { i => 0, gens => [], found => 0, missed => 1, lined => 1, ld => $j->{ld}, lo => 0 + $j->{lo}, how => 'prompt' } ] };
    deadline($LINE_CHECK_MS, sub { scan($t, $tp); branch($t, $tp); return 1 });
    branch_off($t);
    return $t->{pages}[0]{lon} ? 1 : 0;
}

# scan(state, transcript path) -> pages found now (state updated in place): the marker of a page
# (`· page i of n · <gen>]`, of any render that carried it) in a row after the offset. Reads at most $SCAN_MAX bytes per
# call, from where the last call stopped; a line longer than $SCAN_MAX is stepped over unread (counted in the state's
# `over`), never a stop for good.
# VERDICT-22 rule 4 (P5; R22RV-06, R22DC-04): a page is delivered only when its hook's own row is found, by the row's
# form: an `attachment` row of type `hook_additional_context`, not a sidechain row, of the state's session (its
# sessionId), from the event that carried that render (SessionStart for a start page, UserPromptSubmit for a page a
# prompt carried; its hookEvent, else its hookName's event), with the marker in that attachment's own content. Every
# other row holding the text, whatever its type (an owner prompt, a sidechain or progress row, an isMeta or system row,
# another session's row, a compact summary, the model's reply, a tool result), is no delivery: the page stays owed.
sub _hook_row {
    my ($j, $sid) = @_;
    return undef unless ($j->{type} // '') eq 'attachment' && ref $j->{attachment} eq 'HASH';
    my $a = $j->{attachment};
    return undef unless ($a->{type} // '') eq 'hook_additional_context';
    my $side = $j->{isSidechain};
    return undef if defined $side && (ref $side ? "$side" eq 'true' : $side);
    my $s = $j->{sessionId};
    return undef unless defined $s && !ref $s && defined $sid && $s eq $sid;
    my $ev = $a->{hookEvent};
    $ev = $1 if (!defined $ev || ref $ev) && defined $a->{hookName} && !ref $a->{hookName} && $a->{hookName} =~ /\A([A-Za-z]+)(?::|\z)/;
    return undef unless defined $ev && !ref $ev && $ev =~ /\A(?:SessionStart|UserPromptSubmit)\z/;
    my $c = $a->{content};
    my @t = map { ref $_ eq 'HASH' ? $_->{text} : $_ } (ref $c eq 'ARRAY' ? @$c : ($c));
    return [ $ev, util::text(join "\n", grep { defined && !ref } @t) ];
}
sub scan {
    my ($s, $tpath) = @_;
    return 0 unless defined $tpath && -f $tpath;
    my @want = grep { !$_->{found} } @{ $s->{pages} || [] };
    return 0 unless @want;
    my %gens;
    for my $p (@want) { $gens{$_} = 1 for @{ $p->{gens} || [] } }
    open(my $fh, '<:raw', $tpath) or return 0;
    my $from = $s->{scanned} // $s->{offset} // 0;
    # (round 25, VERDICT-24 rule 3: a page carried by a prompt has its row after the transcript's size at that carry, `co`;
    # when every page looked for has one, rows before the lowest hold none of them, so the read starts there: a page a
    # rewind owed again is found at its next carry, not after the rows of a large abandoned turn)
    my @co = map { $_->{co} } grep { defined $_->{co} && !ref $_->{co} && $_->{co} =~ /\A[0-9]{1,15}\z/ } @want;
    if (@co && @co == @want) { my ($m) = sort { $a <=> $b } @co; $from = $m if $m > $from }
    my $size = -s $fh;
    $from = $s->{offset} // 0 if $from > $size;
    seek($fh, $from, 0);
    # start at a line boundary
    if ($from > 0) { seek($fh, $from - 1, 0); my $c; read($fh, $c, 1); <$fh> if $c ne "\n" }
    my ($read, $skip) = (0, 0);
    my $found = 0;
    # VERDICT-25 rule 3 (P5; R25DC-04): the own hook row of a prompt's line naming owed pages, by its form and its whole
    # content's digest (`ld`), after the transcript's size when it was printed (`lo`): branch walks for it
    my @lw = grep { $_->{lined} && _sv($_->{ld}) && _iv($_->{lo}) && !_iv($_->{lf}) } @want;
    while (1) {
        my $at = tell($fh);
        my $line = <$fh>;
        last unless defined $line && length $line;
        my $len = length $line;
        if ($len > $SCAN_MAX) {
            last if $skip > 0 && $skip + $len > $SKIP_MAX;
            $skip += $len;
            $s->{over} = ($s->{over} // 0) + 1;
            next;
        }
        last if $read + $len > $SCAN_MAX;
        $read += $len;
        if (@lw && index($line, 'not built in time') >= 0 && index($line, 'hook_additional_context') >= 0) {
            my $j = eval { jsonc::decode($line) };
            my $h = ref $j eq 'HASH' ? _hook_row($j, $s->{sid}) : undef;
            if ($h && $h->[0] eq 'UserPromptSubmit' && defined $h->[1]) {
                my $hd = digest($h->[1]);
                my $u = $j->{uuid};
                for my $p (grep { !_iv($_->{lf}) && $_->{ld} eq ($hd // '') && $at >= $_->{lo} } @lw) {
                    @$p{qw(lu lf)} = (_sv($u) ? "$u" : '', $at);
                    _bw_drop($s, $at);
                }
                @lw = grep { !_iv($_->{lf}) } @lw;
            }
        }
        next unless %gens && grep { index($line, $_) >= 0 } keys %gens;
        next unless index($line, 'hook_additional_context') >= 0;
        my $j = eval { jsonc::decode($line) } or next;
        next unless ref $j eq 'HASH';
        my $h = _hook_row($j, $s->{sid}) or next;
        my ($ev, $text) = @$h;
        next unless defined $text;
        # VERDICT-23 rule 1 (P5; R23DC-02): the row's whole content must be a text the hook printed for the page (its
        # digest in the page's `hd`): a row that holds part of it, or more (another hook's echo of the marker line), is
        # no delivery
        my $hd = digest($text);
        for my $p (@want) {
            next if $p->{found};
            # (the event that carried the page: SessionStart for a start page, UserPromptSubmit once a prompt carried it)
            next unless $ev eq 'SessionStart' ? ($p->{how} // '') eq 'sessionstart' : (($p->{how} // '') eq 'prompt' || defined $p->{carried});
            next unless defined $hd && grep { defined && $_ eq $hd } @{ ref $p->{hd} eq 'ARRAY' ? $p->{hd} : [] };
            for my $g (@{ $p->{gens} || [] }) {
                next unless $text =~ /\x{b7} page \Q$p->{i}\E of [0-9]+ \x{b7} \Q$g\E\]/;
                $p->{found} = 1;
                $p->{missed} = 0;
                # (rule 1: where the row stands, for the live-branch check; '' when it has no uuid)
                my $u = $j->{uuid};
                $p->{fu} = defined $u && !ref $u ? "$u" : '';
                $p->{fo} = $at;
                # (a page found now on rows the live-branch walk read past was not one it looked for: it starts again)
                _bw_drop($s, $at);
                $found++;
                last;
            }
        }
    }
    $s->{scanned} = $from + $read + $skip;
    close $fh;
    return $found;
}

# ---------------------------------------------------------------- the live branch (VERDICT-23 rule 1, VERDICT-24 rule 3; P5)
# A rewind keeps the rows it abandons in the transcript; the conversation goes on from an earlier row, which the new
# row's parentUuid names. A page is delivered only while its own hook row lies on the parentUuid chain that ends at the
# branch's tip: the newest user or assistant message row of this session in the transcript (not a sidechain row; a row
# with no sessionId reads as this session's), never a system, progress or attachment row (VERDICT-24 rule 3, R24RV-03:
# a late row hung off the abandoned branch moves no tip). A page whose own row was written after the tip stays found
# until a later tip decides it: no message row was written since, and a rewind writes one (its prompt). When the tip
# carries no parentUuid key, its place is unknown: every found page before it is owed again (round 24, default deny),
# unless no main row of this session since the earliest found page names a parent, where file order stands.
#
# The read walks the chain back from the tip, one row at a time, by each row's named parent (the walk, `bw` in the
# state). VERDICT-24 rule 3 (P5; R24DC-01), both forms the root ruled:
#   - the walk keeps its place across turns: cut by a turn's deadline, the next turn goes on from where it stopped (and
#     a tip whose chain meets an earlier walk's tip takes that walk's place and what it proved), so it always finishes
#     within a bounded number of turns;
#   - while it has not finished, every found page whose row lies at or past the walk's place and is not on the chain it
#     walked is off the branch at once: a rewind's chain goes back, by named parents, past the abandoned rows to the
#     rewind's target, so every page found after that target is owed again before the walk reaches the earlier pages (a
#     bounded re-send, never silent). A page the walk has not reached stays as it was until the walk does.
# A row too long to read where the walk needs it proves nothing: every page the walk has not proven on is owed again.

our $BW_BLOCK = 1 << 20;
our $BW_OVER = 1 << 16;
our $BW_CHECK = 64;

# _top(line) -> {uuid, parentUuid, isSidechain, sessionId, type, isMeta, isCompactSummary, has_<key>} read from the line's top-level object only,
# by the JSON's form (a key of a nested object or an array is never read; a later key of the same name replaces an
# earlier one), or undef for a line that is no JSON object. A string value is kept as written (ids hold no escapes).
sub _top { my ($l) = @_; return _top_ref(\$l, 0) }

# _top_ref(\text, offset) -> _top of the line starting at that offset of the text, read in place (no copy); a raw newline
# ends the line, so a line cut short reads as no object
sub _top_ref {
    my ($r, $at) = @_;
    my %o;
    pos($$r) = $at;
    return undef unless $$r =~ /\G[ \t\r]*\{/gc;
    my $d = 1;
    while (1) {
        next if $$r =~ /\G[^"{}\[\]\n]+/gc;
        if ($$r =~ /\G"((?:[^"\\\n]++|\\.)*+)"/gc) {
            next unless $d == 1;
            my $k = $1;
            next unless $$r =~ /\G\s*:\s*/gc;
            next unless $k eq 'uuid' || $k eq 'parentUuid' || $k eq 'isSidechain' || $k eq 'sessionId' || $k eq 'type' || $k eq 'isMeta' || $k eq 'isCompactSummary';
            $o{"has_$k"} = 1;
            delete $o{$k};
            if ($$r =~ /\G"((?:[^"\\\n]++|\\.)*+)"/gc) { $o{$k} = $1 }
            elsif ($$r =~ /\Gtrue\b/gc) { $o{$k} = \1 }
            next;
        }
        if ($$r =~ /\G[{\[]/gc) { $d++; next }
        if ($$r =~ /\G[}\]]/gc) { $d--; return \%o if $d == 0; next }
        return undef;
    }
}

# _blk(read, k) -> block k of the transcript ($BW_BLOCK bytes from k * $BW_BLOCK, plus $BW_OVER bytes of the next, so a
# needle across the edge is whole in one block), cut at the size the read began with; four kept
sub _blk {
    my ($cx, $k) = @_;
    my $c = $cx->{blk} ||= {};
    return \$c->{$k} if exists $c->{$k};
    my $o = $k * $BW_BLOCK;
    return undef if $o >= $cx->{size};
    my $n = $BW_BLOCK + $BW_OVER;
    $n = $cx->{size} - $o if $o + $n > $cx->{size};
    my $b = '';
    seek($cx->{fh}, $o, 0) or return undef;
    my $r = read($cx->{fh}, $b, $n);
    return undef unless defined $r && $r == $n;
    my $l = $cx->{lru} ||= [];
    delete $c->{ shift @$l } if @$l >= 4;
    push @$l, $k;
    $c->{$k} = $b;
    return \$c->{$k};
}

# _rfind(read, needle, hi, lo, stop ms) -> the offset of the last needle wholly inside [lo, hi), -1 when none, or
# (undef, p) when the time ran out first: no needle starts at p or later below hi (at least one block is searched)
sub _rfind {
    my ($cx, $nd, $hi, $lo, $stop) = @_;
    my $L = length $nd;
    return (-1) if $hi - $lo < $L;
    my $k = int(($hi - $L) / $BW_BLOCK);
    my $first = 1;
    while ($k >= 0) {
        my $bo = $k * $BW_BLOCK;
        return (undef, $bo + $BW_BLOCK) if !$first && defined $stop && util::clock_ms() >= $stop;
        $first = 0;
        my $b = _blk($cx, $k) // return (-1);
        my $max = $hi - $L - $bo;
        $max = $BW_BLOCK - 1 if $max > $BW_BLOCK - 1;
        my $r = rindex($$b, $nd, $max);
        return ($bo + $r) if $r >= 0 && $bo + $r >= $lo;
        return (-1) if $r >= 0 || $bo <= $lo;
        $k--;
    }
    return (-1);
}

# _line_at(read, offset) -> (start, end after its newline) of the line holding that offset; (start, undef) for a last
# line with no newline yet (a row still being written); () when the line is longer than $SCAN_MAX or unreadable
sub _line_at {
    my ($cx, $m) = @_;
    my ($ls, $le);
    my $pos = $m - 1;
    while (1) {
        if ($pos < 0) { $ls = 0; last }
        my $bo = int($pos / $BW_BLOCK) * $BW_BLOCK;
        my $b = _blk($cx, int($pos / $BW_BLOCK)) // return ();
        my $r = rindex($$b, "\n", $pos - $bo);
        if ($r >= 0) { $ls = $bo + $r + 1; last }
        return () if $m - $bo > $SCAN_MAX;
        $pos = $bo - 1;
    }
    $pos = $m;
    while (1) {
        return ($ls, undef) if $pos >= $cx->{size};
        my $bo = int($pos / $BW_BLOCK) * $BW_BLOCK;
        my $b = _blk($cx, int($pos / $BW_BLOCK)) // return ();
        my $r = index($$b, "\n", $pos - $bo);
        if ($r >= 0) { $le = $bo + $r + 1; last }
        return () if $bo + length($$b) - $ls > $SCAN_MAX;
        $pos = $bo + length $$b;
    }
    return () if $le - $ls > $SCAN_MAX;
    return ($ls, $le);
}

# _top_at(read, offset) -> (start of the line holding that offset, its _top: undef for no object, '' for a last line
# with no newline yet), read in place in its block when the line lies in one; () when the line is longer than
# $SCAN_MAX or unreadable
sub _top_at {
    my ($cx, $m) = @_;
    my $k = int($m / $BW_BLOCK);
    my $bo = $k * $BW_BLOCK;
    my $b = _blk($cx, $k) // return ();
    my $r = $m > $bo ? rindex($$b, "\n", $m - $bo - 1) : -1;
    if ($r >= 0) {
        my $e = index($$b, "\n", $m - $bo);
        return ($bo + $r + 1, _top_ref($b, $r + 1)) if $e >= 0;
    }
    my ($ls, $le) = _line_at($cx, $m);
    return () unless defined $ls;
    return ($ls, '') unless defined $le;
    my $l = _line($cx, $ls, $le) // return ();
    return ($ls, _top($l));
}

# _line(read, start, end) -> the line's bytes
sub _line {
    my ($cx, $ls, $le) = @_;
    my $k = int($ls / $BW_BLOCK);
    my $b = _blk($cx, $k) // return undef;
    my $bo = $k * $BW_BLOCK;
    return substr($$b, $ls - $bo, $le - $ls) if $le - $bo <= length $$b;
    my $l = '';
    seek($cx->{fh}, $ls, 0) or return undef;
    my $r = read($cx->{fh}, $l, $le - $ls);
    return defined $r && $r == $le - $ls ? $l : undef;
}

# _main(top, sid) -> 1 for a row of this session's main chain (not a sidechain row; no sessionId reads as this session's)
sub _main {
    my ($t, $sid) = @_;
    return 0 if ref $t->{isSidechain};
    return 0 if $t->{has_sessionId} && !(defined $t->{sessionId} && !ref $t->{sessionId} && defined $sid && $t->{sessionId} eq $sid);
    return 1;
}

# _tip(read, lo, sid, stop ms) -> the branch's tip at or after offset lo: {u, ts, te, key (1 when it has a parentUuid
# key), par ('' for none)}; {none => 1} when no message row of this session stands there; {lng => 1} when a line too
# long to read stands after it; undef when the time ran out
sub _tip {
    my ($cx, $lo, $sid, $stop) = @_;
    my ($q) = _rfind($cx, "\n", $cx->{size}, 0, undef);
    return { none => 1 } if !defined $q || $q < 0;
    my ($e, $n) = ($q + 1, 0);
    while ($e > $lo) {
        return undef if $n++ && defined $stop && util::clock_ms() >= $stop;
        my ($r) = _rfind($cx, "\n", $e - 1, 0, undef);
        my $ls = defined $r && $r >= 0 ? $r + 1 : 0;
        return { lng => 1 } if $e - $ls > $SCAN_MAX;
        my $l = _line($cx, $ls, $e);
        if (defined $l && (index($l, '"user"') >= 0 || index($l, '"assistant"') >= 0)) {
            my $t = _top($l);
            if ($t && defined $t->{type} && !ref $t->{type} && ($t->{type} eq 'user' || $t->{type} eq 'assistant')
                && defined $t->{uuid} && !ref $t->{uuid} && $t->{uuid} ne '' && _main($t, $sid)) {
                my $p = $t->{parentUuid};
                my $tip = { u => $t->{uuid}, ts => $ls, te => $e, key => $t->{has_parentUuid} ? 1 : 0, par => defined $p && !ref $p ? $p : '' };
                my $pr = _prompt_row($cx, $l, $t, $ls, $e, $lo, $sid, $stop) // return undef;
                @$tip{qw(pu pts pte ppar pkey)} = @$pr{qw(u ts te par key)} if $pr->{u};
                return $tip;
            }
        }
        $e = $ls;
    }
    return { none => 1 };
}

# _prompt_row(read, tip line, its top, start, end, lo, sid, stop ms) -> {u, ts, te, par, key} of the newest prompt row of
# this session at or after lo, the tip's row included: a user row of the main chain that is no meta row, no compaction
# summary and holds no tool result (no `tool_use_id` key, which a typed text inside a JSON string cannot form); {} when
# none stands there; undef when the time ran out
sub _prompt_row {
    my ($cx, $l, $t, $ls, $e, $lo, $sid, $stop) = @_;
    my ($n, $bk, $bb) = (0, undef, undef);
    while (1) {
        if ($t && ($t->{type} // '') eq 'user' && !ref $t->{type} && defined $t->{uuid} && !ref $t->{uuid} && $t->{uuid} ne '' && _main($t, $sid)
            && !ref $t->{isMeta} && !ref $t->{isCompactSummary} && index($l, '"tool_use_id"') < 0) {
            my $p = $t->{parentUuid};
            return { u => $t->{uuid}, ts => $ls, te => $e, key => $t->{has_parentUuid} ? 1 : 0, par => defined $p && !ref $p ? $p : '' };
        }
        $e = $ls;
        return {} if $e <= $lo;
        return undef if $n++ && !($n & 15) && defined $stop && util::clock_ms() >= $stop;
        # (the row before, read in place in its cached block when it lies wholly there: a row that cannot be a prompt row,
        # with no `"user"` or with a `"tool_use_id"` key, is passed over uncopied; else read as below)
        my $k = int(($e - 1) / $BW_BLOCK);
        my $bo = $k * $BW_BLOCK;
        ($bk, $bb) = ($k, _blk($cx, $k)) if !defined $bk || $bk != $k;
        my $b = $e - 1 > $bo ? $bb : undef;
        my $r = $b ? rindex($$b, "\n", $e - 2 - $bo) : -1;
        if ($r >= 0 && $e - $bo <= length $$b) {
            $ls = $bo + $r + 1;
            return {} if $ls < $lo || $e - $ls > $SCAN_MAX;
            my $u = index($$b, '"user"', $ls - $bo);
            if ($u < 0 || $u >= $e - $bo) { $t = undef; next }
            my $x = index($$b, '"tool_use_id"', $ls - $bo);
            if ($x >= 0 && $x < $e - $bo) { $t = undef; next }
            $l = substr($$b, $ls - $bo, $e - $ls);
            $t = _top($l);
            next;
        }
        ($r) = _rfind($cx, "\n", $e - 1, 0, undef);
        $ls = defined $r && $r >= 0 ? $r + 1 : 0;
        return {} if $ls < $lo || $e - $ls > $SCAN_MAX;
        $l = _line($cx, $ls, $e) // return {};
        # (a row holding a tool result is no prompt row by that key's form, so it is passed over unparsed)
        $t = index($l, '"user"') >= 0 && index($l, '"tool_use_id"') < 0 ? _top($l) : undef;
    }
}

# _any_par(read, lo, hi, sid, stop ms) -> 1 when a main row of this session after the row at lo (the earliest found
# page's) and before hi names a parent (a parentUuid of text), 0 when none does, undef when the time ran out
sub _any_par {
    my ($cx, $lo, $hi, $sid, $stop) = @_;
    my $fh = $cx->{fh};
    seek($fh, $lo, 0) or return 0;
    my $first = <$fh>;
    return 0 unless defined $first;
    my ($at, $n) = ($lo + length $first, 0);
    while ($at < $hi) {
        return undef if $n++ % 256 == 255 && defined $stop && util::clock_ms() >= $stop;
        my $l = <$fh>;
        last unless defined $l && length $l;
        $at += length $l;
        next if length $l > $SCAN_MAX || index($l, '"parentUuid"') < 0;
        my $t = _top($l) or next;
        next unless defined $t->{uuid} && !ref $t->{uuid} && $t->{uuid} ne '' && _main($t, $sid);
        return 1 if defined $t->{parentUuid} && !ref $t->{parentUuid} && $t->{parentUuid} ne '';
    }
    return 0;
}

# _bw_copy(walk) -> a copy for the state (a checkpoint a deadline's cut leaves whole)
sub _bw_copy {
    my ($w) = @_;
    return { %$w, on => [ @{ $w->{on} || [] } ], as => [ map { +{ %$_, on => [ @{ $_->{on} || [] } ] } } @{ $w->{as} || [] } ] };
}

# _walk(read, state, walk, lo, {page row uuid}, stop ms, most steps) -> 1 when the walk finished, 0 when the time ran out (its place
# kept in the walk). Each step finds the cursor's own row (the last row before the walk's place whose top-level uuid
# is the cursor), notes it when it is a found page's row, and moves the cursor to its named parent.
sub _walk {
    my ($cx, $s, $w, $lo, $want, $stop, $max) = @_;
    my $n = 0;
    while (!$w->{fin}) {
        if ($w->{c} eq '' || $w->{p} <= $lo) { $w->{fin} = 1; last }
        return 0 if $n && ((defined $stop && !($n & 7) && util::clock_ms() >= $stop) || (defined $max && $n >= $max));
        $s->{bw} = _bw_copy($w) if $n && $n % $BW_CHECK == 0;
        $n++;
        my $nd = '"' . $w->{c} . '"';
        my ($m, $h) = _rfind($cx, $nd, $w->{ps} ? $w->{p} + length($nd) - 1 : $w->{p}, $lo, $stop);
        if (!defined $m) { $w->{p} = $h if $h < $w->{p}; $w->{ps} = 1; return 0 }
        if ($m < 0) { $w->{p} = $lo; $w->{fin} = 1; last }
        my ($ls, $t) = _top_at($cx, $m);
        if (!defined $ls) { $w->{lng} = 1; $w->{fin} = 1; last }
        delete $w->{ps};
        $w->{p} = $ls;
        next if !defined $t || $t eq '';
        next unless $t && defined $t->{uuid} && !ref $t->{uuid} && $t->{uuid} eq $w->{c};
        # (round 25 lane B set 1, P5: the live branch is the one the owner's newest prompt row lies on; a tip whose chain
        # passes that prompt's place without holding it, a late message row hung off an abandoned branch, is no tip: the
        # walk starts again from that prompt row, and the rows after it wait for a later tip)
        if (!$w->{pok} && ($w->{pu} // '') ne '' && $ls < $w->{pts} && $w->{c} ne $w->{pu}) {
            # (its own row is the walk's next step, so an earlier walk from it is met there and taken over)
            @$w{qw(t ts te c p)} = @$w{qw(pu pts pte pu pte)};
            $w->{on} = [];
            delete $w->{ps};
            next;
        }
        # (a found page's own row: the row with its uuid at its own offset, so another row carrying that uuid proves nothing)
        push @{ $w->{on} }, $w->{c} if defined $want->{ $w->{c} } && $want->{ $w->{c} } == $ls && !grep { $_ eq $w->{c} } @{ $w->{on} };
        $w->{pok} = 1 if ($w->{pu} // '') ne '' && $w->{c} eq $w->{pu};
        # (an earlier walk's tip, at its own place: this walk goes on from that walk's place, with what it proved)
        my $as = $w->{as} || [];
        my ($a) = @$as ? grep { $_->{t} eq $w->{c} && $_->{ts} == $ls } @$as : ();
        if ($a) {
            my %h = map { ($_ => 1) } @{ $w->{on} };
            push @{ $w->{on} }, grep { !$h{$_}++ } @{ $a->{on} || [] };
            @$w{qw(c p)} = @$a{qw(c p)};
            $w->{$_} = $a->{$_} ? 1 : 0 for qw(fin lng ps);
            # (the owner's newest prompt row no newer than that tip is the one that walk checked: its check carries over)
            if (!$w->{pok} && ($w->{pu} // '') ne '' && $w->{pts} <= $a->{ts}) {
                @$w{qw(pu pts pte ppar pkey)} = @$a{qw(pu pts pte ppar pkey)};
                $w->{pok} = $a->{pok} ? 1 : 0;
                delete @$w{qw(pu pts pte ppar pkey)} if ($a->{pu} // '') eq '';
                $w->{pok} = 1 if ($a->{pu} // '') eq '';
            }
            $w->{as} = [ grep { $_ != $a && $_->{ts} < $ls } @{ $w->{as} } ];
            next;
        }
        # (the chain passed an earlier walk's tip without meeting it and reached this older row: it left that branch, a
        # rewind proven by form; its pages are owed afresh, _unfind)
        if (@$as) {
            my @keep;
            for my $x (@$as) { if ($x->{ts} < $ls) { push @keep, $x } else { $w->{rw} = 1 } }
            $w->{as} = \@keep;
        }
        my $p = $t->{parentUuid};
        $w->{c} = $t->{has_parentUuid} && defined $p && !ref $p ? $p : '';
    }
    return 1;
}

# _bw_valid(walk, size) -> the walk read from the state when whole, else undef
sub _bw_valid {
    my ($w, $size) = @_;
    return undef unless ref $w eq 'HASH';
    my $m = $w->{m} // '';
    return { m => 'fo' } if $m eq 'fo';
    my $int = sub { my $v = shift; return defined $v && !ref $v && $v =~ /\A[0-9]{1,15}\z/ ? 1 : 0 };
    my $str = sub { my $v = shift; return defined $v && !ref $v ? 1 : 0 };
    return { m => 'all', ($int->($w->{te}) && $w->{te} <= $size ? (te => 0 + $w->{te}) : ()) } if $m eq 'all';
    return undef unless $m eq 'ch';
    my $one = sub {
        my ($x) = @_;
        return undef unless ref $x eq 'HASH' && $str->($x->{t}) && $x->{t} ne '' && $int->($x->{ts}) && $int->($x->{te}) && $x->{ts} < $x->{te}
            && $x->{te} <= $size && $str->($x->{c}) && $int->($x->{p}) && $x->{p} <= $x->{te} && ref $x->{on} eq 'ARRAY' && !grep { !$str->($_) } @{ $x->{on} };
        my %pr;
        if ($str->($x->{pu}) && $x->{pu} ne '' && $int->($x->{pts}) && $int->($x->{pte}) && $x->{pts} < $x->{pte} && $x->{pte} <= $size && $str->($x->{ppar})) {
            %pr = (pu => $x->{pu}, pts => 0 + $x->{pts}, pte => 0 + $x->{pte}, ppar => $x->{ppar}, pkey => $x->{pkey} ? 1 : 0);
        }
        return { t => $x->{t}, ts => 0 + $x->{ts}, te => 0 + $x->{te}, c => $x->{c}, p => 0 + $x->{p}, on => [ @{ $x->{on} } ], %pr,
                 map { ($_ => $x->{$_} ? 1 : 0) } qw(fin lng ps rw pok) };
    };
    my $v = $one->($w) // return undef;
    $v->{m} = 'ch';
    # (the newest prompt's parent search by position, _rew: its place and whether it is done)
    if (defined $v->{pu}) {
        $v->{rs} = 0 + $w->{rs} if $int->($w->{rs}) && $w->{rs} <= $v->{pts};
        $v->{rx} = 1 if $w->{rx} && defined $v->{rs};
    }
    $v->{as} = [ grep { defined } map { $one->($_) } @{ ref $w->{as} eq 'ARRAY' ? $w->{as} : [] } ];
    return $v;
}

# _fo_ok(page) -> 1 when a found page has its row's offset
sub _fo_ok { return defined $_[0]{fo} && !ref $_[0]{fo} && $_[0]{fo} =~ /\A[0-9]{1,15}\z/ ? 1 : 0 }

# _lf_ok(page) -> 1 when an owed page is named by a prompt's line whose own hook row was found (its uuid and offset)
sub _lf_ok { my ($p) = @_; return $p->{lined} && !$p->{found} && _sv($p->{ld}) && _sv($p->{lu}) && $p->{lu} ne '' && _iv($p->{lf}) ? 1 : 0 }

# branch(state, transcript) -> [found pages whose own row is not on the live branch] (branch_off, after the walk went as
# far as its time let it), or undef when the transcript cannot be read. The walk is kept in the state (`bw`).
# VERDICT-25 rule 3 (P5; R25DC-01): a delivery is proved only by a read this call finished. Until its tip and
# newest-prompt search finishes, the walk the state kept proves nothing (`bwok` unset): branch_off then counts every
# found page undecided and none on, so delivered() fails safe, and a deadline that cuts this read, or leaves it no time
# to start, leaves it so.
sub branch {
    my ($s, $tp) = @_;
    delete $s->{bwok};
    my @f = grep { $_->{found} } @{ $s->{pages} || [] };
    my @ln = grep { _lf_ok($_) } @{ $s->{pages} || [] };
    return [] unless @f || @ln;
    return undef unless defined $tp && !ref $tp && -f $tp;
    my @k = grep { _fo_ok($_) } @f;
    unless (@k || @ln) { $s->{bwok} = 1; return branch_off($s) }
    my ($lo) = sort { $a <=> $b } (map { $_->{fo} } @k), (map { 0 + $_->{lf} } @ln);
    my %want = map { ($_->{fu} => $_->{fo}) } grep { defined $_->{fu} && !ref $_->{fu} && $_->{fu} ne '' } @k;
    # (a line's own hook row is walked for as a page's row is: rule 3, branch_off)
    $want{ $_->{lu} } //= 0 + $_->{lf} for @ln;
    open(my $fh, '<:raw', $tp) or return undef;
    my $cx = { fh => $fh, size => -s $fh };
    my $stop = _bw_stop();
    my $w = _bw_valid($s->{bw}, $cx->{size});
    my $tip = _tip($cx, $lo, $s->{sid}, $stop);
    if (!defined $tip) { close $fh; $s->{bw} = $w if $w; return branch_off($s) }
    if ($tip->{none}) { close $fh; $s->{bw} = { m => 'fo' }; $s->{bwok} = 1; return branch_off($s) }
    if ($tip->{lng}) { close $fh; $s->{bw} = { m => 'all' }; $s->{bwok} = 1; return branch_off($s) }
    if (!$tip->{key}) {
        my $any = _any_par($cx, $lo, $tip->{te}, $s->{sid}, $stop);
        close $fh;
        if (!defined $any) { $s->{bw} = $w if $w; return branch_off($s) }
        $s->{bw} = $any ? { m => 'all', te => $tip->{te} } : { m => 'fo' };
        $s->{bwok} = 1;
        return branch_off($s);
    }
    if (!($w && ($w->{m} // '') eq 'ch' && $w->{t} eq $tip->{u} && $w->{ts} == $tip->{ts} && $w->{te} == $tip->{te})) {
        my $old = $w && ($w->{m} // '') eq 'ch' ? $w : undef;
        my @as = $old ? ({ map { ($_ => $old->{$_}) } grep { exists $old->{$_} } qw(t ts te c p on fin lng ps pu pts pte ppar pkey pok) }, @{ $old->{as} || [] }) : ();
        splice(@as, 3) if @as > 3;
        $w = { m => 'ch', t => $tip->{u}, ts => $tip->{ts}, te => $tip->{te}, c => $tip->{par}, p => $tip->{ts},
               on => [ defined $want{ $tip->{u} } && $want{ $tip->{u} } == $tip->{ts} ? ($tip->{u}) : () ],
               (defined $tip->{pu} ? (pu => $tip->{pu}, pts => $tip->{pts}, pte => $tip->{pte}, ppar => $tip->{ppar}, pkey => $tip->{pkey}) : ()),
               pok => (defined $tip->{pu} && $tip->{pu} eq $tip->{u}) ? 1 : 0, fin => 0,
               lng => 0, ps => 0, rw => 0, as => \@as };
    }
    $s->{bw} = _bw_copy($w);
    $s->{bwok} = 1;
    _rew($cx, $w, $lo, $stop);
    $s->{bw} = _bw_copy($w) if defined $w->{rs};
    # (test seam, STORE_TEST_MODE only: STORE_TEST_RULINGS_WALK_STEPS bounds the steps one call takes, as a deadline on a
    # large transcript would, so a case can show the walk keeping its place across turns)
    my $ws = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_WALK_STEPS} // '') : '';
    _walk($cx, $s, $w, $lo, \%want, $stop, $ws =~ /\A[1-9][0-9]{0,5}\z/ ? 0 + $ws : undef);
    $s->{bw} = $w;
    close $fh;
    return branch_off($s);
}

# VERDICT-25 rule 3 (P5; R25DC-02): _rew(read, walk, lo, stop ms) -> a rewind proven by position, as soon as it is seen.
# The newest prompt row's parent is its own row: the last row before the prompt whose top-level uuid the prompt's
# parentUuid names, looked for back from the prompt as a walk's step does. Every row of a transcript is written after
# the row its parentUuid names, so no row between that parent's row and the prompt lies on the prompt's branch, the live
# one. `rs` is the place the search has reached: no row with the parent's uuid starts at or after it, below the prompt
# (one past the parent's row once found; lo when none stands there). Every found row from `rs` to the prompt is off the
# branch at once (branch_off): after a rewind (the parent older than the walk's earlier tip, or than a page an
# interrupted turn carried), before the walk has crossed the rewound turn. A search the time cut goes on from its
# place at the next call; a row too long to read proves nothing.
sub _rew {
    my ($cx, $w, $lo, $stop) = @_;
    return if $w->{rx} || !defined $w->{pts} || !$w->{pkey};
    my $par = $w->{ppar} // '';
    return if $par eq '';
    my $nd = '"' . $par . '"';
    my $hi = defined $w->{rs} ? $w->{rs} + length($nd) - 1 : $w->{pts};
    $hi = $w->{pts} if $hi > $w->{pts};
    while (1) {
        my ($m, $h) = _rfind($cx, $nd, $hi, $lo, $stop);
        if (!defined $m) { $w->{rs} = $h if !defined $w->{rs} || $h < $w->{rs}; last }
        if ($m < 0) { $w->{rs} = $lo if !defined $w->{rs} || $lo < $w->{rs}; $w->{rx} = 1; last }
        my ($ls, $t) = _top_at($cx, $m);
        if (!defined $ls) { $w->{rx} = 1; last }
        if (ref $t eq 'HASH' && _sv($t->{uuid}) && $t->{uuid} eq $par) { $w->{rs} = $ls + 1; $w->{rx} = 1; last }
        $w->{rs} = $ls if !defined $w->{rs} || $ls < $w->{rs};
        $hi = $ls;
    }
    return;
}

# _bw_stop() -> the time the walk stops at, inside the deadline it runs in (undef: none), so it returns, its place kept,
# before the alarm rings
sub _bw_stop {
    return undef unless defined $END_AT;
    my $now = util::clock_ms();
    my $m = int(($END_AT - $now) / 4);
    $m = 25 if $m < 25;
    return $END_AT - $m;
}

# branch_off(state) -> [found pages the walk in the state proves off the live branch], from the walk alone (so a walk a
# deadline cut keeps what it proved up to its last checkpoint); `bwu` in the state counts the found pages it has not
# decided yet, `on` marks a page it proved on the branch
#
# VERDICT-25 rule 3 (P5): with no read finished this call (`bwok`, branch), every found page is undecided and none stays
# `on` (R25DC-01); a page found between the newest prompt and its parent's row is off at once (`rs`, _rew; R25DC-02). A prompt's line naming owed pages (`lined`) counts as given only while its own hook row lies on the
# live branch (R25DC-04): `lon` marks a line this read proved on, and a line it proved off is spent, so the next prompt
# whose page misses its time names those pages again.
sub branch_off {
    my ($s) = @_;
    my @f = grep { $_->{found} } @{ $s->{pages} || [] };
    my @lost = grep { !_fo_ok($_) } @f;
    my @k = grep { _fo_ok($_) } @f;
    my @ln = grep { _lf_ok($_) } @{ $s->{pages} || [] };
    delete $_->{lon} for @{ $s->{pages} || [] };
    my $w = $s->{bw};
    $s->{bwu} = 0;
    if (ref $w ne 'HASH' || !$s->{bwok}) {
        for my $p (@k) { $p->{ron} = 1 if $p->{on}; delete $p->{on} }
        $s->{bwu} = scalar @k;
        return [@lost];
    }
    my $m = $w->{m} // '';
    # (a line's row off the branch: spent; on it: `lon`)
    my $lines = sub { my ($off) = @_; for my $p (@ln) { if ($off->($p)) { delete @$p{qw(lined ld lo lu lf)} } else { $p->{lon} = 1 } } };
    if ($m eq 'fo') { $lines->(sub { 0 }); return [@lost] }
    if ($m eq 'all') {
        my $te = $w->{te};
        $lines->(sub { !defined $te || $_[0]{lf} < $te });
        return [@lost, @k] if !defined $te;
        return [@lost, grep { $_->{fo} < $te } @k];
    }
    my %on = map { ($_ => 1) } @{ $w->{on} || [] };
    my $rp = defined $w->{rs} && defined $w->{pts} ? $w->{rs} : undef;
    my @off;
    for my $p (@k) {
        next if $p->{fo} >= $w->{te};
        my $u = defined $p->{fu} && !ref $p->{fu} ? $p->{fu} : '';
        if ($u ne '' && $on{$u}) { $p->{on} = 1; delete $p->{ron}; next }
        if (defined $rp && $p->{fo} >= $rp && $p->{fo} < $w->{pts}) { $w->{rw} = 1 if $p->{on} || $p->{ron}; push @off, $p; next }
        if ($u eq '' || $w->{fin} || $p->{fo} >= $w->{p}) { push @off, $p; next }
        $s->{bwu}++;
    }
    for my $p (@ln) {
        my $f = $p->{lf};
        if ($f >= $w->{te}) { next }
        if ($on{ $p->{lu} }) { $p->{lon} = 1; next }
        if ((defined $rp && $f >= $rp && $f < $w->{pts}) || $w->{fin} || $f >= $w->{p}) { delete @$p{qw(lined ld lo lu lf)} }
    }
    return [@lost, @off];
}

# _bw_drop(state, offset) -> a page found now at that offset, on rows the walk in the state has read past, was not one
# the walk looked for: the walk starts again (a row after the walk's tip waits for the next tip)
sub _bw_drop {
    my ($s, $at) = @_;
    my $w = $s->{bw};
    return unless ref $w eq 'HASH';
    delete $s->{bw} unless defined $w->{te} && !ref $w->{te} && $at >= $w->{te};
}

# _bw_sig(state) -> the walk's state as text (the Stop writes the state when it changed)
sub _bw_sig {
    my ($s) = @_;
    my $w = $s->{bw};
    return '' unless ref $w eq 'HASH';
    my $one = sub { my $x = shift; join ',', (map { $x->{$_} // '' } qw(m t ts te c p fin lng ps rw pu pts pok rs rx)), join('+', @{ $x->{on} || [] }) };
    # (with each page's marks a read sets: on, set aside, its line and the line's row)
    my $pg = join '', map { join(',', map { $_ // '' } @$_{qw(on ron lined lu lf)}) . '/' } @{ $s->{pages} || [] };
    return join ';', $pg, $one->($w), map { $one->($_) } @{ $w->{as} || [] };
}

# _unfind(state, [pages]) -> those pages are owed again (missed, so the next prompt carries them, page 1 first), their
# delivery logged again; 1 when any changed.
# Round 24 (P5; attack set 1's two rewinds): a page a live-branch read proved on the branch (`on`) and that a proven
# rewind then left (the walk's `rw`: its chain passed an earlier walk's tip without meeting it and reached an older row
# of the transcript by named parents) is owed afresh, its earlier carries not counted toward giving it up ($CARRY_MAX),
# so a second rewind past its second carry no longer leaves it out until the next compaction behind a line that says it
# comes with the next prompt. Any other page keeps its count (a row with no uuid, a chain that stops at a row naming no
# parent, a tip with no parent key), so such forms still give it up after $CARRY_MAX carries; each fresh count needs a
# rewind, an owner's act.
sub _unfind {
    my ($s, $off) = @_;
    return 0 unless ref $off eq 'ARRAY' && @$off;
    my $rew = ref $s->{bw} eq 'HASH' && $s->{bw}{rw} ? 1 : 0;
    for my $p (@$off) {
        # (`ron`: proven on by an earlier read, its mark set aside while a read that did not finish proved nothing)
        $p->{tries} = 0 if ($p->{on} || $p->{ron}) && $rew;
        $p->{found} = 0;
        $p->{missed} = 1;
        delete @$p{qw(fu fo lined on ron ld lo lu lf)};
    }
    $s->{done} = 0;
    $s->{logged} = 0;
    return 1;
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
