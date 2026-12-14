package rulingshealth;
# lib/rulingshealth.pm: the rulings health core (owner-rulings design §2.4, §3.5, §4.2, §4.4 Stage 1,
# §6.1-6.2). Everything it keeps or logs is content-free: ids, counts, places, offsets and the times
# of rows. No ruling text, summary text or message text is stored; what the model is shown is
# rendered again from the documents (lib/rulings.pm) when it is shown.
#
#   compaction(sid, index, summary text, transcript, checked)   PostCompact: the check of this summary
#       (how each owner ruling in force appears in it: full, reworded, inside a range, on a pointer
#       line, id only, absent; stale lines that state a retired value, by place; range forms; id
#       reuse by prefix; scratch paths; Step 1 against Next steps; the opening's size; page text
#       inside the summary), and the owner's unfiled messages since the last handoff as transcript
#       pointers (row uuid and time, never text). Writes `<sid>/rulings/sumcheck.json`,
#       `<sid>/rulings/unfiled.json` and `<sid>/rulings/health.json`; returns the `health_compaction`
#       row's fields.
#   check_text(state, index, …)   the summary check shown with the next prompt (≤ $CHECK_MAX chars).
#   stop(sid, transcript, …)      a main Stop: retired values stated in the reply text or an outward
#       call (detection only, Stage 1: logged and reported, nothing held), at-risk limit rulings
#       that reached the model only as an id (A-30), and the window's counters.
#
# Retired values (design §4.4): a stated value counts only when it is a retired value of an
# owner-checked ruling (an owner-backed link, lib/rulings.pm `retired`), in a sentence that holds one
# of the ruling's subject words, with a limit word within three tokens (verdict 1, M12: a measurement
# in Live state is not a contradiction), no change marker within three tokens before it, and outside
# quotes and code. A newer message of the owner's own typing that states the value ends the check of
# that value for the session (the newest owner statement wins).
use strict;
use warnings;
use utf8;

our $V = 1;
our $CHECK_MAX = 2500;
our $STALE_MAX = 5;
# transcript bytes one Stop reads, from where the last one stopped (G1: health ≤ 150 ms per Stop); a
# line longer than that is stepped over unread (counted as `over`), up to $SKIP_MAX bytes of such
# lines per Stop (verdict 2 rule 10, SC2-04: one long row no longer stops the check for good)
our $SCAN_MAX = 1024 * 1024;
our $SKIP_MAX = 32 * 1024 * 1024;
# the owner counts as away when his last typed message is older than this at delivery (design §6.2)
our $AWAY_S = 300;
# the summary ask (design §3.2) and the opening paragraph's tolerance
our $SUMMARY_ASK = 12000;
our $OPENING_MAX = 600;
# a compaction's at-risk check waits for the pages' delivery at most this many main Stops
our $A30_STOPS = 2;

my $LIMIT_WORD = qr/\b(?:floors?|caps?|capped|limits?|budgets?|needs?|at least|at most|max|maximum|min|minimum|under|over|below|above)\b/i;
my $CHANGE = qr/(?:\b(?:was|were|from|old|older|previous|previously|formerly|instead|replaced|retired|longer|not|lowered|raised|reduced|then)\b|\x{2192}|->)/i;
my $TEMP = qr{(?:/private/tmp/|(?<![\w.])/tmp/|/var/folders/|\$TMPDIR\b|\bscratchpad\b)}i;
# outward calls (design §4.4); Read, Edit, Write and Bash are not checked
my %OUTWARD = map { $_ => 1 } qw(SendMessage Agent Task Workflow AskUserQuestion ExitPlanMode);
my %UNIT_RE = (GB => 'GB', MB => 'MB', TB => 'TB', '%' => '%', min => '(?:minutes|minute|mins|min)',
               h => '(?:hours|hour|hrs|hr|h)', tokens => '(?:tokens|token)', chars => '(?:characters|character|chars|char)',
               calls => '(?:calls|call)');
my $BARE_YES = qr/\A\s*(?:[0-9]{1,3}[.):]\s*)?(?:yes|y|ok|okay|sure|go|go ahead|do it|proceed|approved?|fine|yep|yeah|thanks|thank you|continue|go on)\s*[.!]*\s*\z/i;

sub _dir { my $d = rc::sid_dir(); return defined $d ? "$d/rulings" : undef }

sub _read_json {
    my ($name) = @_;
    my $d = _dir() // return undef;
    my $raw = util::read_file("$d/$name") // return undef;
    my $j = eval { jsonc::decode($raw) };
    return ref $j eq 'HASH' && ($j->{v} // 0) == $V ? $j : undef;
}

sub _write_json {
    my ($name, @kv) = @_;
    my $d = _dir() // return;
    util::write_atomic("$d/$name", jsonc::encode_bytes(jsonc::obj(v => $V, @kv)) . "\n", 0600);
}

# unfiled_write(sid, count) -> writes the count of a check that finished (verdict 8 rule 6: only after its
# deadline returned it); unfiled_stale(sid) -> the stale mark PreCompact writes (read false: both readers,
# sessions::rulings_unfiled and the mod's rulingsFiled, then give the 0.1.18 words), which every check path
# writes before its check
sub unfiled_write {
    my ($sid, $u) = @_;
    # (verdict 9 rule 5: when the check finished, the transcript bytes it read, whether it ran at a PostCompact and had
    # read that compaction's boundary, and the transcript it read: sessions::count_fresh)
    _write_json('unfiled.json', sid => $sid, since => $u->{since}, count => $u->{count}, read => jsonc::bool($u->{read}),
                at => util::iso_ms(util::now()), (defined $u->{ts} && $u->{ts} >= 0 ? (ts => 0 + $u->{ts}) : ()), pc => jsonc::bool($u->{pc}), own => jsonc::bool($u->{own}),
                (defined $u->{tp} && length $u->{tp} ? (tp => util::text($u->{tp})) : ()),
                # (verdict 10 rule 3: the set of the session's saved documents the check ran with, sessions::count_fresh)
                (defined $u->{ds} ? (ds => $u->{ds}) : ()),
                pending => [ map { jsonc::obj(uuid => $_->{uuid}, at => $_->{at}) } @{ $u->{pending} || [] } ]);
}
sub unfiled_stale {
    my ($sid) = @_;
    _write_json('unfiled.json', sid => $sid, stale => jsonc::true(), read => jsonc::false(), at => util::iso_ms(util::now()));
}
sub health_read  { return _read_json('health.json') }
sub check_read   { return _read_json('sumcheck.json') }
sub unfiled_read { return _read_json('unfiled.json') }

# ---------------------------------------------------------------- what the index says

# rulings(index) -> the owner rulings in force of this session (no other session's rows), as the
# pages count them (lib/rulingspages.pm: U- constraints in force, never asks or approvals).
sub rulings_in_force {
    my ($ix) = @_;
    return [ grep { !defined $_->{ns} && rulingspages::_ruling($_) } @{ $ix->{rows} || [] } ];
}

# retired(index) -> [{id, old, by, unit, from, to, at, epoch, words}]: the retired values of
# owner-backed links whose ruling has authority, once each; words are the subject words of the
# ruling, its successor and the old row (lowercase).
sub retired {
    my ($ix) = @_;
    my %by = map { ($_->{id} => $_) } @{ $ix->{rows} || [] };
    my (@out, %seen);
    for my $x (@{ $ix->{retired} || [] }) {
        next unless ($x->{backed} // '') ne '' && $x->{authority};
        my $u = $x->{unit} // '';
        next unless $u eq '$' || $UNIT_RE{$u};
        my $id = $x->{end} // $x->{via} // $x->{by} // next;
        next if $seen{"$id\t$x->{from}\t$u"}++;
        my (%w, @w);
        for my $rid ($x->{old}, $x->{by}, $x->{via}, $id) { next unless defined $rid && $by{$rid}; push @w, grep { !$w{$_}++ } map { lc } @{ $by{$rid}{subject} || [] } }
        push @out, { id => $id, old => $x->{old}, by => $x->{by}, unit => $u, from => $x->{from}, to => $x->{to}, at => $x->{at},
                     epoch => (defined $x->{at} ? util::parse_iso($x->{at}) : undef) // 0, words => \@w };
    }
    return \@out;
}

sub _num_re {
    my ($n) = @_;
    my $s = 0 + $n;
    return quotemeta($s) if $s != int $s;
    (my $g = "$s") =~ s/(?<=[0-9])(?=(?:[0-9]{3})+\z)/,?/g;
    return "$g(?:\\.0+)?";
}

sub _value_re {
    my ($r) = @_;
    return $r->{re} //= do {
        my $num = _num_re($r->{from});
        $r->{unit} eq '$' ? qr/(?<![\w.])\$[ \x{A0}]?$num(?![\w.,])/
                          : qr/(?<![\w.\$-])$num[ \x{A0}]?-?$UNIT_RE{ $r->{unit} }(?![A-Za-z0-9])/i;
    };
}

# blank(text) -> the text with fenced code, code spans and quoted words turned to spaces.
sub blank {
    my ($t) = @_;
    $t //= '';
    $t =~ s/```.*?(?:```|\z)/' ' x length($&)/gse;
    $t =~ s/`[^`\n]*`/' ' x length($&)/ge;
    $t =~ s/"[^"\n]*"|\x{201c}[^\x{201d}\n]*\x{201d}/' ' x length($&)/ge;
    return $t;
}

sub _sentences { my ($t) = @_; return map { split /(?<=[.!?;])\s+/ } split /\n/, $t }

# states(sentence (blanked), retired value) -> 1 when the sentence states the retired value as a
# limit (see the header).
sub states {
    my ($s, $r) = @_;
    my $lc = lc $s;
    return 0 unless grep { $lc =~ /(?<![a-z0-9])\Q$_\E/ } @{ $r->{words} || [] };
    my $re = _value_re($r);
    while ($s =~ /$re/g) {
        my ($a, $b) = ($-[0], $+[0]);
        my @before = substr($s, 0, $a) =~ /(\S+)/g;
        @before = @before[-3 .. -1] if @before > 3;
        my @after = substr($s, $b) =~ /(\S+)/g;
        @after = @after[0 .. 2] if @after > 3;
        my ($bw, $aw) = (join(' ', @before), join(' ', @after));
        next unless $bw =~ $LIMIT_WORD || $aw =~ $LIMIT_WORD;
        next if $bw =~ $CHANGE;
        next if $aw =~ /\A(?:\x{2192}|->|to\b|now\b)/i;
        return 1;
    }
    return 0;
}

# ---------------------------------------------------------------- the summary check (PostCompact)

my %PLACE = ('resume here' => 'resume', 'user constraints' => 'constraints', 'approvals' => 'approvals',
             'decisions and do-not-re-raise' => 'decisions', 'in flight' => 'in-flight', 'live state' => 'live-state',
             'open questions' => 'questions', 'location' => 'location', 'work done and findings' => 'work-done',
             'evidence' => 'evidence', 'next steps' => 'next-steps');
sub _place {
    my ($h) = @_;
    $h = lc($h // '');
    $h =~ s/[:,(].*\z//;
    $h =~ s/\s+\z//;
    for my $k (sort { length($b) <=> length($a) } keys %PLACE) { return $PLACE{$k} if index($h, $k) == 0 }
    return 'other';
}

# _newer_owner_words(index, id, line, opts, epoch) -> 1 when the line's quote (with its question) is
# pinned as words the owner typed or answered (a unit of his that holds them too) after the epoch.
sub _newer_owner_words {
    my ($ix, $id, $line, $opts, $e) = @_;
    my $t = ledger::_text($line, $opts);
    my $k = rulings::pin_key(rulings::quote_of($t), rulings::question_of($t)) // return 0;
    my $pins = $ix->{_pins} // eval { rulings::pins() } // {};
    my $p = $pins->{"$id\t$k"} or return 0;
    # (verdict 8 rule 1: words inside a unit of his pin that unit; the unit is newer owner words too)
    return 0 unless ($p->{prov} // '') =~ /\A(?:owner|dialog)\z/;
    # (VERDICT-21 rule 3: the order time `lo` first, as before that rule)
    my $pe = util::parse_iso($p->{lo} // $p->{last} // $p->{at} // q{}) // 0;
    return $pe && $pe > ($e // 0) ? 1 : 0;
}

# summary(index, text) -> the content-free check of one summary (see the header).
sub summary {
    my ($ix, $text) = @_;
    $text //= '';
    my $opts = { copies::ledger_opts() };
    my $rul = rulings_in_force($ix);
    my $ret = retired($ix);
    my %state = map { (($_->{id} // '') => ($_->{state} // 'active')) } grep { !defined $_->{ns} } @{ $ix->{rows} || [] };
    my $range_re = idrange::re(kinds => 'UDX');
    my (%def, %defs, %mention, %inrange, %onptr, @stale, %seen_stale, %reuse);
    my %rec = map { ($_->{id} => $_) } grep { !defined $_->{ns} && defined $_->{text} } @{ $ix->{rows} || [] };
    my ($opening, $body, $fence, $sec) = (0, 0, 0, '');
    my %n = (ranges => 0, scratch => 0, page_text => 0, ledger_rows => 0, dead_rows => 0);
    my ($step1, $next1);
    my @lines = split /\n/, $text;
    for my $i (0 .. $#lines) {
        my $l = $lines[$i];
        if (!$body) {
            if ($l =~ /\A\s*(?:\x{27ea}|#)/) { $body = 1 } elsif ($l =~ /\S/) { $opening += length($l) + 1 }
        }
        $sec = _place($1) if $l =~ /\A##\s+(.*)/;
        my $place = $body ? ($sec eq '' ? 'head' : $sec) : 'opening';
        $fence = !$fence if $l =~ /\A\s*```/;
        $n{scratch}++ if $l =~ $TEMP;
        $n{page_text}++ if $l =~ /\x{b7} page [0-9]+ of [0-9]+ \x{b7} [0-9a-f]{8}\]/;
        while ($l =~ /$range_re/g) {
            my $m = substr($l, $-[0], $+[0] - $-[0]);
            $n{ranges}++;
            $inrange{$_} = 1 for idrange::ids($m, kinds => 'U', max => 2000);
        }
        my $li = ledger::line_ids($l, $opts);
        my $ptr = $li->{pointer} || ($li->{kind} // '') eq 'fold';
        if (($li->{kind} // '') eq 'entry' && $li->{defines}) {
            $n{ledger_rows}++;
            my $st = $state{ $li->{first} };
            $n{dead_rows}++ if defined $st && $st !~ /\A(?:active|open|partly)\z/;
            if ($li->{first} =~ /\AU-/) { $def{ $li->{first} } //= $l; push @{ $defs{ $li->{first} } }, $l }
            # an id this summary gives to another item than the record's (negation-aware): reuse
            my $o = $rec{ $li->{first} };
            $reuse{ lc substr($li->{first}, 0, 1) }++ if $o && !rulings::same_item(ledger::_text($l, $opts), ledger::_text($o->{text}, $opts));
        }
        (my $nr = $l) =~ s/$range_re/ /g;
        while ($nr =~ /\bU-0*([0-9]+)\b/g) { $mention{"U-$1"} = 1; $onptr{"U-$1"} = 1 if $ptr }
        $step1 //= $1 if $l =~ /\A\s*Step 1:\s*`([^`]+)`/;
        $next1 //= $1 if $sec eq 'next-steps' && $l =~ /\A\s*(?:[-*]\s+)?1\.\s*`([^`]+)`/;
        next if $fence || !@$ret || $l =~ /\bSuperseded:/;
        my $bl = blank($l);
        for my $r (@$ret) {
            next if $seen_stale{"$r->{id}\t$r->{from}\t$place"};
            next if ($li->{first} // '') eq ($r->{old} // '');
            next unless grep { states($_, $r) } _sentences($bl);
            $seen_stale{"$r->{id}\t$r->{from}\t$place"} = 1;
            push @stale, { id => $r->{id}, from => 0 + $r->{from}, unit => $r->{unit}, place => $place, line => $i + 1 };
        }
    }
    # full: the line keeps the record's words; reworded: the same item in other words (drift);
    # other_item: the id names another item here (reuse, a flipped polarity included)
    my %c = map { $_ => 0 } qw(full reworded other_item range pointer id_only absent);
    my %class;
    # verdict 2 rule 5: a line that holds the words of a newer owner-checked item of the same id (its
    # primed sibling) is that item in full; the older item is then named by id only, never `reworded`
    my %wk;
    for my $r (grep { !defined $_->{ns} && defined $_->{text} } @{ $ix->{rows} || [] }) { $wk{ $r->{base} // $r->{id} }{ rulings::_words_key($r->{text}) } //= $r }
    for my $r (@$rul) {
        my $b = $r->{base} // $r->{id};
        my $rk = rulings::_words_key($r->{text} // '');
        # any line of this id that holds the row's words holds it in full (a reused id has two lines)
        my ($d) = grep { rulings::_words_key($_) eq $rk } @{ $defs{$b} || [] };
        $d //= $def{$b};
        my $dk = defined $d ? rulings::_words_key($d) : undef;
        my $sib = defined $dk ? $wk{$b}{$dk} : undef;
        # (verdict 8 rule 1: a sibling whose filed words are cut from a unit of his holds no words of his)
        my $newer = $sib && $sib != $r && $sib->{authority} && !defined $sib->{us} && rulings::_epoch($sib) >= rulings::_epoch($r);
        # R3L-15: a line whose quote the check found in a newer message of the owner (his typing, a
        # dialog answer or part of a sentence he typed) never reads as `the record holds` against it
        $newer ||= defined $d && $dk ne $rk && _newer_owner_words($ix, $b, $d, $opts, rulings::_epoch($r));
        # (verdict 8 rule 1: a row whose filed words are only part of the owner's unit is never held in full by
        # those words: they are the same item in other words)
        my $k = defined $d ? ($dk eq $rk ? (defined $r->{us} ? 'reworded' : 'full') : $newer ? 'id_only'
                              : rulings::same_item(ledger::_text($d, $opts), ledger::_text($r->{text} // '', $opts)) ? 'reworded' : 'other_item')
              : $inrange{$b} ? 'range' : $onptr{$b} ? 'pointer' : $mention{$b} ? 'id_only' : 'absent';
        $c{$k}++;
        $class{ $r->{id} } = $k;
    }
    my @risk = grep { $_->{at_risk} && ($_->{limit_by} // '') ne '' && $_->{authority} } @$rul;
    my %by_place;
    $by_place{ $_->{place} }++ for @stale;
    return { in_force => scalar @$rul, owner => scalar(grep { $_->{authority} } @$rul), %c, class => \%class,
             at_risk => scalar @risk, risk => [ map { $_->{id} } @risk ],
             risk_full => [ map { $_->{id} } grep { $class{ $_->{id} } eq 'full' } @risk ],
             stale => \@stale, stale_by_place => \%by_place, retired => scalar @$ret, reused => \%reuse,
             step1 => (!defined $step1 ? 'none' : !defined $next1 ? 'no-next' : $step1 eq $next1 ? 'same' : 'differs'),
             opening => $opening, chars => length($text), %n };
}

# unfiled(sid, transcript, index) -> {count, pending => [{uuid, at}], since, read}: the owner's own
# inputs that may hold a ruling no row holds. A pending entry is a pointer, never text; it leaves the
# list only when a filing covers every sentence of it.
# Verdict 6 rule 6 (P5, default deny: the count misses no owner input):
#   - every owner input of the transcript is read, the copied rows of a fork (another session's id)
#     and dialog answers (labels, free text, notes, responses) too. The window starts at the newest
#     handoff whose own check counted 0, and a message pending at a handoff stays pending until a
#     filing covers it, so with the filings read now no message before that handoff is open: the
#     count is every open input, and `since` names that handoff (the newest one before the oldest
#     open input);
#   - a message opening with `/` counts; a slash command the transcript records (Claude Code's
#     command tags) counts by its arguments only;
#   - only a row whose quote pins owner-typed or a dialog answer covers, and it covers a sentence only
#     when the folded sentence (a listed opener aside) is that quote or one of its sentences, whole.
our $PENDING_KEEP = 50;
my $CMD_RECORD = qr{\A\s*(?:<command-(?:name|message)>[^<]*</command-(?:name|message)>\s*)+(?:<command-args>(.*?)</command-args>\s*)?\z}s;
# command_args(text) -> the arguments of a slash command record Claude Code wrote (the count's reading), or undef
sub command_args { my ($t) = @_; return defined $t && $t =~ $CMD_RECORD ? ($1 // '') : undef }
# a tool result Claude Code wrote as the user's rejection (verdict 7 rule 7: _reject_reasons): one of its user-denied
# leads right after a content or text key, or a structured reject; one regex pass, so other results cost no decode
my $REJECT_PRE = qr/"(?:content|text)"\s*:\s*"(?:\s|\\[nrt])*(?:<tool_use_error>(?:\s|\\[nrt])*)?(?:Error:\s*)?(?:The user doesn't want to|Permission for this tool use)|"decision"\s*:\s*"reject"/;
# reject_line(raw transcript line) -> 1 when the line may be a rejection the user gave (the quote check's
# rule 5 reads its reasons with _reject_reasons, as the count does)
sub reject_line { return defined $_[0] && $_[0] =~ $REJECT_PRE ? 1 : 0 }
# _side_row(raw line) -> 1 when the decoded row is a subagent's (its own isSidechain); a line that does not decode is not
sub _side_row { my $x = eval { jsonc::decode($_[0]) }; return ref $x eq 'HASH' && $x->{isSidechain} ? 1 : 0 }
# VERDICT-12 rule 1 (P2, P3, P5): adds_words(owner input text) -> 1 when the input has text: its decoded text (a slash
# command record read by its arguments) holds any character beyond whitespace. Decided by form, never by its words: an
# assent, a courtesy, an emoji or a mark alone is text and ends the assistant's turn for every reader (the count and the
# quote check alike); only an input with no text (an image only, blank parts, a command record with no arguments, an
# empty list) keeps the earlier turn and position. (Round 12's reading through the listed assents and courtesies kept the
# turn across the owner's own answer: R12L-01, R12L-02, RDC12-03.)
sub adds_words {
    my ($t) = @_;
    $t = util::text($t) // '';
    $t = $1 // '' if $t =~ $CMD_RECORD;
    return $t =~ /\S/ ? 1 : 0;
}
sub unfiled {
    my ($sid, $tpath, $ix) = @_;
    my @hand = sort { $a <=> $b } grep { $_ > 0 } map { $_->{epoch} // 0 }
               grep { $_->{kind} eq 'handoff' && !defined $_->{foreign} && !defined $_->{import} } @{ rulings::docs_for($sid, undef) };
    $ix //= eval { (rulings::index_for($sid, undef))[0] };
    # verdict 7 rule 2 (P2, P5): an input is covered only by a row whose pin knows it (the pin's latest
    # typing is that input or a later one) and that was in force when it was typed: a row in force, or
    # one its owner-checked successor replaced after it. An ended row never covers a later input.
    my %cov;
    my %end;
    for my $s (@{ ref $ix eq 'HASH' ? $ix->{supersede} || [] : [] }) {
        next unless $s->{applied} && !$s->{part} && defined $s->{old};
        my $e = util::parse_iso($s->{at} // '') // next;
        $end{ $s->{old} } = $e if !defined $end{ $s->{old} } || $e < $end{ $s->{old} };
    }
    # Verdict 8 rule 4 (P2, P5): only a row the pages show in full as a ruling in force covers: an approval row,
    # a row that is no ruling (a question back, words that state nothing) and another session's row cover
    # nothing; a row an owner-checked successor replaced covers what was typed before the replacement. A row
    # whose filed words are only part of a unit of the owner's (verdict 8 rule 1) covers nothing: a cut never
    # stands in for his words, so the unit stays counted until a filing holds it whole. Answer-like words (an
    # assent, a pick, a short value) are the same order only with their question: such a row covers only the
    # inputs it was pinned at (its typing of record and its latest typing, which moves only with an answer to
    # its checked question), never another answer with the same words.
    # VERDICT-14 rule 2 (P2, P5; RDC14-01, RDC14-03): a row whose typing of record is a row the session test reads as
    # another session's (`lf`: a copied one, the lineage's own row between two rows of another session too, or a later one)
    # covers no input, its own typing included, so the compaction keeps the 0.1.18 words while it stands unchecked; it still
    # shows whole, marked
    for my $r (@{ ref $ix eq 'HASH' ? $ix->{rows} || [] : [] }) {
        next unless defined $r->{text} && ($r->{prov} // '') =~ /\A(?:owner|dialog)\z/ && $r->{oc} && !defined $r->{ns} && !defined $r->{us};
        next if $r->{lf};
        next unless ($r->{ruling} // 0) && !rulingspages::_kept_out($r);
        my $q = rulings::quote_of($r->{text});
        next unless defined $q && length $q;
        my $live = rulingspages::_in_force($r);
        my $end = $live ? 9e18 : $end{ $r->{id} } // next;
        # (VERDICT-21 rule 3: up to the order time `lo`, the latest typing this reading took before that rule)
        my $le = util::parse_iso($r->{lo} // $r->{last} // $r->{at} // q{}) // next;
        # (self-attack set 2: words filed as the answer to a question, `the first one`, `both`, are answer-like too)
        my $al = $q =~ $BARE_YES || rulings::_bare($q) || rulings::_chatter($q) || rulings::_appr_form($q) || defined $r->{qa} ? 1 : 0;
        # verdict 9 rule 2 (P2, P3, P5): an answer row covers only the whole order it was checked against: a row whose
        # question is not checked (none filed, or one the transcript does not hold), or whose order was not seen whole,
        # covers nothing, so the owner's answer stays counted until a filing holds it with its order
        next if $al && (($r->{qa} // '') ne 'asked' || !defined $r->{qo});
        # verdict 10 rule 2 (P2, P3, P5): an answer row covers only its own typing of record (`at`), never a later input
        # with the same words, and only when its filed question holds the whole order it answers (the page prints that
        # question in full beside it); a question that points outside itself (`Should I do that?`) holds no order
        my @at = $al ? (grep { defined } map { util::parse_iso($_ // '') } $r->{at}) : ();
        my $qt = $al ? rulings::_qnorm(rulings::question_of($r->{text}) // '') : undef;
        for my $f (rulings::fold(rulings::_demark($q)), @{ rulings::_all_sents($q) }) {
            next unless defined $f && length $f;
            my $o = rulings::_open_strip($f);
            push @{ $cov{$_} }, [ $le, $end, ($al ? \@at : undef), ($al ? $r->{qo} : undef), $qt ] for grep { length } $f, $o;
        }
    }
    # $covered->(sentence, time, order, whole, answer): `order` gives the key of the whole order the input answers (a code
    # ref, read only when an answer row could cover the sentence; rulings::answer_order), `whole` the tokens of that order
    # (rulings::answer_whole); an answer row covers the sentence only at its typing of record, only when that key is the
    # row's own (verdict 9 rule 2) and only when its filed question holds that whole order (verdict 10 rule 2). `answer`:
    # the input is an answer by its position (rulings::answer_pos, a dialog's answer), so only an answer row covers it: a
    # row filed bare covers it nothing, whatever its words (verdict 10 rule 2)
    my $covered = sub {
        my ($f, $e, $ko, $kw, $pos) = @_;
        my $o = rulings::_open_strip($f);
        my ($k, $w);
        my $key = sub { $k //= [ ref $ko eq 'CODE' ? $ko->() : undef ]; return $k->[0] };
        my $whole = sub { $w //= [ ref $kw eq 'CODE' ? $kw->() : undef ]; return $w->[0] };
        return (grep { $e <= $_->[0] && $e < $_->[1]
                       && ($_->[2] ? ((grep { abs($_ - $e) < 1 } @{ $_->[2] }) && defined $_->[3] && defined $key->() && $key->() eq $_->[3]
                                      && rulings::holds($_->[4], $whole->()))
                                   : !$pos) }
                @{ $cov{$f} || [] }, (length $o ? @{ $cov{$o} || [] } : ())) ? 1 : 0;
    };
    my @pending;
    # test seam (STORE_TEST_MODE only): STORE_TEST_RULINGS_CHECK_DELAY_MS makes the count that much slower inside an
    # eval that swallows a die, as the per-line decode below does (verdict 8 rule 6: a deadline such an eval swallowed
    # is still a miss, and no count is written)
    my $dl = util::test_mode() ? ($ENV{STORE_TEST_RULINGS_CHECK_DELAY_MS} // '') : '';
    eval { select(undef, undef, undef, $dl / 1000) } if $dl =~ /\A[0-9]{1,5}\z/;
    # read: the transcript was read (self-attack set 2, verdict 5 rule 5: a check that read no
    # transcript never lets the compaction words leave rows to the pages)
    my $out = { count => 0, pending => \@pending, since => (@hand ? util::iso($hand[-1]) : undef), read => 0,
                ds => scalar eval { require "sessions.pm"; sessions::doc_set($sid) } };
    return $out unless defined $tpath && -f $tpath;
    open(my $fh, '<:raw', $tpath) or return $out;
    $out->{read} = 1;
    # (`$pin`, the owner's typed input before the turn, part of the whole order answer_order keys; `$lin`, the latest one)
    my (%asked, @order, @abuf, $nt, $acut, $pin, $lin);
    # (verdict 10 rule 2: `@pbuf`, the assistant's rows since the owner's last input of any kind, a dialog's answer or a
    # rejection reason too, for the position reading; a second input with no reply between still reads the turn before)
    # (verdict 11 rule 3, P2, P5: `$tact`, the turn since the owner's last input that adds words holds a tool call, a plan,
    # a dialog or a tool result it reports, read by form (rulings::asst_acts); `@tchk`, the turn's other rows, decoded
    # only when an answer needs the reading (`$acts`). An answer to such a turn is uncoverable: no listed one-time form
    # exempts it and no row covers it, since its order sits outside any filed question)
    my (@pbuf, $pnt, $pcut, $tact, @tchk);
    # (VERDICT-12 rule 1, P2, P5: `$lpa`, the owner's previous input with text, a dialog's answer or a rejection reason
    # stood in answer position. An answer whose previous input stood there is uncoverable: the turn it answers may point
    # back past that input (`Want me to do that from now on?` after a `yes`), and since every input with text ends the
    # turn, that order sits outside any filed question. Decided by position, never by the words of either input; the
    # cost is fail safe: a chained exchange stays counted)
    my $lpa = 0;
    # (VERDICT-14 rule 1, P1, P4, P5: another session's row is never this session's turn, whatever its type, by the quote
    # check's own sessionId-and-position test (rulings::session_test). Such an assistant row holds no question, opens no
    # ask window and acts for no turn of this session; it ends the turn, and `$tfor` makes the input right after it, with
    # no reply of this session between, an answer by position that no row covers and no listed form exempts: it stays
    # counted. A dialog it opens is no question, and its answers count as every dialog answer does)
    # (VERDICT-15 rule 1, P4, P5; R15L-03: such a reply removes only itself from the turn. The turn an input answers still
    # runs back to the owner's previous input, so this session's earlier replies, acts, dialogs and cut marks stay in it,
    # and `$tfor` holds for the whole interval since that input: an input whose interval holds another session's reply
    # that shows anything is an answer no row covers, whatever replies of this session follow it there. It is cleared
    # only where that interval ends, at the next reply after an input of the owner's that ends the turn (`$pnt`), so a
    # second input with no reply between reads it too. Decided by position, never by a word)
    my $ftest = rulings::session_test($tpath, $sid);
    my ($tfor, $boff) = (0, 0);
    my $acts = sub {
        return 1 if $tact || $tfor;
        while (@tchk) {
            next unless rulings::asst_acts(shift @tchk);
            ($tact, @tchk) = (1);
            return 1;
        }
        return 0;
    };
    # verdict 9 rule 5: `own`, a main compaction boundary with no owner input or reply after it (the check has read the
    # boundary of the compaction it runs in); `ts` below, the bytes read (sessions::count_fresh reads on from there)
    my $own = 0;
    # verdict 7 rule 1 (P5): every sentence of the input counts, own, pasted, quoted or fenced alike.
    # Verdict 7 rule 3 (P5): an answer-like sentence (an assent, a courtesy or opener words alone) is
    # read against the question it answers, by approval_like's own test (rulings::answer_once): the
    # assistant's last turn before a typed or queued input, a dialog's question (its header and the
    # picked option's description too) for a dialog answer. Such a sentence, alone or beside other words
    # of the owner (verdict 8 rule 3, round 9 set 1), is exempt only when that order is a listed one-time
    # form, so one to a standing question, to a turn that asks nothing or to no turn counts. `$q` gives
    # the question (a code ref, read once, only when an answer-like sentence needs it).
    # Verdict 8 rule 3 (P2, P5): `$cut`, a turn whose rows the reader had to drop (rulings::asst_push), reads as
    # standing: its answers are never exempt.
    # `$ko` gives the key of the whole order the input answers (verdict 9 rule 2: $covered)
    # (`$kw` gives the tokens of the whole order the input answers, `$pos` 1 when the input is an answer by its position:
    # verdict 10 rule 2, $covered)
    # (`$act`, verdict 11 rule 3: a code ref, 1 when the turn the input answers acted; read only when a sentence would be
    # exempt or covered; then nothing exempts or covers it)
    my $open_of = sub {
        my ($t, $e, $q, $whole, $ko, $cut, $kw, $pos, $act) = @_;
        my $un;
        my $unc = sub { $un //= ref $act eq 'CODE' && $act->() ? 1 : 0 };
        $t = util::text($t) // '';
        if ($t =~ $CMD_RECORD) { $t = $1 // '' }
        my @s = grep { length } @{ rulings::_all_sents($t) };
        my @al = map { $_ =~ $BARE_YES || rulings::_chatter($_) || !length rulings::_open_strip($_) ? 1 : 0 } @s;
        my $qt;
        my $qget = sub { $qt //= $q ? ($q->() // '') : '' };
        my $n = 0;
        for my $i (0 .. $#s) {
            # (round 9 self-attack set 1, verdict 8 rule 3: an answer-like sentence beside other words of the owner
            # answers the turn too, whether or not the turn asks: a turn that asks nothing, such as an order stated
            # with no question mark, reads as standing, so such a sentence is exempt only when the order it answers
            # is a listed one-time form)
            if ($al[$i]) {
                next if !$cut && rulings::answer_once($s[$i], $qget->(), $whole) && !$unc->();
            }
            # (self-attack set 3: an opener a cover sets aside, `yes, never …`, answers the question too: the sentence
            # is covered only when that opener agrees to a listed one-time order; round 9 set 1: when the turn asks
            # nothing as well)
            my $op = rulings::opener_of($s[$i]);
            if (!$al[$i] && length $op && ($cut || !rulings::answer_once($op, $qget->(), $whole))) { $n++; next }
            $n++ unless $covered->($s[$i], $e, $ko, $kw, $pos) && !$unc->();
        }
        return $n;
    };
    while (my $line = <$fh>) {
        # verdict 8 rule 6: past the deadline (rulingspages::deadline), stop at the next line
        die "rulings-deadline\n" if $rulingspages::LATE;
        my $off = $boff;
        $boff += length $line;
        if (index($line, 'compact_boundary') >= 0 && index($line, '"isSidechain":true') < 0 && transcript::boundary($line)) { $own = 1; next }
        # the assistant's last turn: its main rows since the owner's input before them (raw, decoded only
        # for an answer-like sentence); a second input of the owner with no reply between reads it too
        # (round 12 lane B self-attack set 2, verdict 11 rule 4: a row is a subagent's only when the decoded row says so; the
        # raw pair may stand inside a tool call's input, whose act must not be skipped)
        if (index($line, '"assistant"') >= 0 && $line =~ /"type"\s*:\s*"assistant"/
            && (index($line, '"isSidechain":true') < 0 || !_side_row($line))) {
            $own = 0;
            if ($ftest->($line, $off)) {
                my $fj = eval { jsonc::decode($line) };
                next unless ref $fj eq 'HASH' && ($fj->{type} // '') eq 'assistant' && !$fj->{isSidechain};
                transcript::_dialogs_asked($fj, \%asked, \@order) if index($line, '"AskUserQuestion"') >= 0;
                # (a row of thinking alone shows nothing to answer: no turn, and it ends none)
                next unless rulings::asst_shows($fj);
                # (VERDICT-15 rule 1: it is never part of the turn, and it drops none of it; after an input of the owner's
                # it starts the new interval as any reply does, and marks it)
                if ($nt) { @abuf = (); $nt = 0; $acut = 0; $pin = $lin }
                if ($pnt) { @pbuf = (); $pnt = 0; $pcut = 0; ($tact, @tchk) = (0) }
                $tfor = 1;
                next;
            }
            my $j;
            if (index($line, '"AskUserQuestion"') >= 0) {
                $j = eval { jsonc::decode($line) };
                undef $j unless ref $j eq 'HASH' && ($j->{type} // '') eq 'assistant';
                transcript::_dialogs_asked($j, \%asked, \@order) if $j && !$j->{isSidechain};
            }
            if (index($line, '"AskUserQuestion"') < 0 || $j) {
                if ($nt) { @abuf = (); $nt = 0; $acut = 0; $pin = $lin }
                if ($pnt) { @pbuf = (); $pnt = 0; $pcut = 0; ($tact, @tchk) = (0); $tfor = 0 }
                if (!$tact) {
                    if ($j || $line =~ $rulings::ACT_RAW) { $tact = 1 if rulings::asst_acts($j // $line) }
                    else { push @tchk, $line }
                }
                rulings::asst_push(\@abuf, $j // $line, \$acut);
                rulings::asst_push(\@pbuf, $j // $line, \$pcut);
                # (self-attack set 2: a dialog the owner dismissed and answered by typing is the turn's
                # question too: its header, question and option descriptions are read, and the turn asks)
                if ($j) {
                    my @dq = _dialog_text($j);
                    if (@dq) {
                        my $dr = { type => 'assistant', dlg => 1, message => { content => [ map { { type => 'text', text => $_ } } @dq ] } };
                        rulings::asst_push(\@abuf, $dr, \$acut);
                        rulings::asst_push(\@pbuf, $dr, \$pcut);
                    }
                }
                next;
            }
        }
        next unless index($line, '"user"') >= 0 || index($line, '"queued_command"') >= 0;
        # a tool result, known by its key (typed text holds no unescaped key)
        my $tr = $line =~ /"tool_use_id"\s*:/ ? 1 : 0;
        # (verdict 11 rule 3: a tool result in the turn, an agent's result too, is a reported result whose words no filed
        # question holds: the turn acted)
        $tact = 1 if $tr;
        # verdict 7 rule 7: a tool result with Claude Code's user-denied or reject-with-feedback text
        my $rj = $tr && $line =~ $REJECT_PRE ? 1 : 0;
        next if $tr && !%asked && !$rj;
        my $j = eval { jsonc::decode($line) };
        next unless ref $j eq 'HASH' && defined $j->{timestamp} && !ref $j->{timestamp};
        my $e = util::parse_iso($j->{timestamp}) // next;
        # (VERDICT-14 rule 2: a row the session test reads as another session's, copied or later (round 15 lane B set 2: the
        # own-id and forkedFrom copy models put a fork's copied rows after its first own row), is counted whole: no row covers
        # it and no listed form exempts it, decided by its sessionId and position, never by its words)
        my $lfr = $ftest->($line, $off) ? 1 : 0;
        my $acts2 = $lfr ? sub { 1 } : $acts;
        my $open = 0;
        my $mine = $tr && ($j->{type} // '') eq 'user' && !$j->{isSidechain} && defined transcript::person_origin($j) ? 1 : 0;
        my @ans = $mine && %asked ? _count_answers($j, \%asked) : ();
        my @rej = $mine && $rj ? _reject_reasons($j) : ();
        if (@ans || @rej) {
            # (verdict 8 rule 3: a dialog whose asks name no act of their own answers the turn's order: the turn's
            # text, the dialog's included, read as one turn; a cut turn reads as standing)
            my $turn = rulings::_asst_text([ grep { !(ref $_ eq 'HASH' && $_->{dlg}) } @abuf ]);
            for my $x (@ans) {
                my $w = $x->{q};
                # (verdict 9 rule 2: the whole order this answer answers, the turn's text and the whole dialog)
                my $ko = sub { return rulings::answer_order($turn, $acut, $x->{ord}, $pin) };
                # (verdict 10 rule 2: a dialog's answer is an answer by its position; a row covers it only when its filed
                # question holds the turn's stated text and the dialog's question)
                my $kw = sub { return rulings::answer_whole($turn, $acut, $x->{qq} // $w) };
                # (verdict 11 rule 3: the dialog is a block of the turn, its question and options outside any filed
                # question, so its answer is uncoverable: `$acts` reads 1)
                if (rulings::q_points($w)) {
                    my $tw = rulings::q_turn($turn, $x->{qq}, $w);
                    $open += $open_of->($x->{text}, $e, sub { $tw }, 0, $ko, $acut, $kw, 1, $acts2);
                }
                else { $open += $open_of->($x->{text}, $e, sub { $w }, 1, $ko, undef, $kw, 1, $acts2) }
            }
            # (verdict 10 rule 2: a rejection reason after a turn that asks or states an order is an answer by its position
            # too; it never pins a row, so no answer row covers it and it stays counted; verdict 11 rule 3: the tool call it
            # rejects is in the turn)
            my $rpos = @rej ? ($acts2->() || rulings::answer_pos(rulings::_asst_text(\@pbuf), $pcut)) : 0;
            $open += $open_of->($_, $e, undef, 0, undef, undef, undef, $rpos, $acts2) for @rej;
            $pnt = 1;
            $lpa = 1;
        } elsif ($tr) {
            next;
        } else {
            # verdict 7 rule 1: a reminder or interrupt part is dropped by itself, the row's other parts count
            my ($k, $t) = transcript::owner_input($j);
            next unless defined $k;
            my $actx;
            # (verdict 9 rule 2: a typed answer's whole order is the turn's text, read as the quote check reads it: no
            # dialog's synthetic paragraphs)
            my $tturn;
            my $tt = sub { $tturn //= rulings::_asst_text([ grep { !(ref $_ eq 'HASH' && $_->{dlg}) } @abuf ]) };
            my $ko = sub { return rulings::answer_order($tt->(), $acut, undef, $pin) };
            # (verdict 10 rule 2: an input after a turn that asks or states an order is an answer by its position, whatever
            # its words or script: only a row whose question checks and holds the turn's whole stated text covers it; a
            # dismissed dialog's paragraphs count for the position)
            my $kw = sub { return rulings::answer_whole($tt->(), $acut, undef) };
            # (verdict 11 rule 3: an input after a turn that acted is uncoverable, `$acts`; rule 4: the reply's text is its
            # decoded text parts, words beyond a courtesy or an assent, never a tool input's key; a turn already known to
            # have acted is an answer's position without decoding its text: nothing covers that input either way)
            my $pos = $tact || $tfor || (@pbuf || $pcut ? rulings::answer_pos(rulings::_asst_text(\@pbuf), $pcut) : 0);
            # (VERDICT-12 rule 1: an answer after an input of the owner's that stood in answer position is uncoverable, `$lpa`)
            my $chain = $lpa && $pos ? 1 : 0;
            $open = $open_of->($t, $e, sub { $actx //= rulings::_asst_text(\@abuf) }, 0, $ko, $acut, $kw, $pos, sub { $lfr || $chain || $acts->() });
            # (VERDICT-12 rule 1, P2, P3, P5: any input with text, an assent, a courtesy or an emoji alone too, ends the turn:
            # the next reply starts a new one. Only an input with no text, an image only, blank parts, a command with no
            # arguments, an empty list, keeps the earlier turn and position)
            # (round 16 lane A set 3, P1, P5: another session's input row, typed or queued, is no input of the owner's: as
            # its reply does, it removes only itself, ends no interval of this session and marks the one it stands in,
            # `$tfor`, so the owner's next input there stays counted. Decided by its sessionId and position)
            if ($lfr) {
                if ($nt) { @abuf = (); $nt = 0; $acut = 0; $pin = $lin }
                if ($pnt) { @pbuf = (); $pnt = 0; $pcut = 0; ($tact, @tchk) = (0) }
                $tfor = 1;
            } elsif (rulings::adds_words($t)) {
                $nt = 1;
                $pnt = 1;
                $lin = $t;
                $lpa = $pos ? 1 : 0;
            }
            $own = 0;
        }
        next unless $open;
        push @pending, { uuid => (ref $j->{uuid} ? undef : $j->{uuid}), at => $j->{timestamp}, e => $e };
    }
    @$out{qw(ts own tp)} = (tell($fh), $own, $tpath);
    close $fh;
    $out->{count} = scalar @pending;
    if (@pending) {
        my $first = (sort { $a <=> $b } map { $_->{e} } @pending)[0];
        my @before = grep { $_ < $first } @hand;
        $out->{since} = @before ? util::iso($before[-1]) : undef;
    }
    splice(@pending, 0, @pending - $PENDING_KEEP) if @pending > $PENDING_KEEP;
    return $out;
}

# _count_answers(result row, asked dialogs) -> the owner's answers in a dialog result row, for the count
# (self-attack set 1, P5 default deny: every answer the record holds counts, whatever the result text
# shows): each answer value (each pick of a list), each note and the response, and the result text of a
# dialog the answer record does not answer in full (no record, two dialogs in one row). Nothing for a row that answers no recorded dialog, an error result, a dialog that
# timed out or was followed up, and one a hook, rule or classifier answered (the listed forms that are
# not the owner's). The dialog is forgotten once its result is seen.
sub _count_answers {
    my ($j, $asked) = @_;
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return () unless ref $c eq 'ARRAY';
    my @mine = grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' && defined $_->{tool_use_id} && !ref $_->{tool_use_id}
                      && $asked->{ $_->{tool_use_id} } } @$c;
    return () unless @mine;
    my @ds = map { [ $_, delete $asked->{ $_->{tool_use_id} } ] } @mine;
    return () if grep { $_->{is_error} } @mine;
    if (exists $j->{permissionDecision}) {
        my $pd = $j->{permissionDecision};
        return () unless ref $pd eq 'HASH' && defined $pd->{source} && !ref $pd->{source}
            && ($pd->{source} eq 'user_temporary' || $pd->{source} eq 'user_permanent');
        return () if defined $pd->{decision} && $pd->{decision} ne 'accept';
    }
    my $u = $j->{toolUseResult};
    return () if ref $u eq 'HASH' && ($u->{afkTimeoutMs} || $u->{followUp});
    # verdict 7 rule 3: each answer with the question it answers, whole (the header, the question and
    # the picked option's description), for the bare-answer test; a response or result text answers
    # every question of its dialogs
    my (@t, %qw);
    for my $x (@ds) {
        my $d = $x->[1];
        for my $q (@{ ref $d eq 'HASH' ? $d->{qs} || [] : [] }) { $qw{ $q->{key} } = $q }
    }
    my $whole = sub {
        my ($k, $pick) = @_;
        my $q = $qw{$k} or return join "\n", map { $_->{text} } values %qw;
        my %d = ref $q->{desc} eq 'HASH' ? %{ $q->{desc} } : ();
        return join "\n", grep { defined && /\S/ } $q->{header}, $q->{text}, (defined $pick ? $d{ util::text($pick) // '' } : ());
    };
    # (verdict 9 rule 2: the dialog's part of the whole order each answer answers; a response or result text answers every
    # question, in the order of their keys, as the quote check reads it)
    my $ord = sub { my ($k) = @_; my $q = $qw{$k}; return defined $q ? transcript::dialog_order($q) : join("\n\n", map { transcript::dialog_order($qw{$_}) } sort keys %qw) };
    my $rec = ref $u eq 'HASH' && ref $u->{answers} eq 'HASH' ? $u->{answers} : undef;
    if ($rec) {
        for my $k (keys %$rec) {
            my $v = $rec->{$k};
            push @t, map { [ $_, $whole->($k, $_), ($qw{$k} ? $qw{$k}{text} : undef), $ord->($k) ] } ref $v eq 'ARRAY' ? (grep { defined && !ref } @$v) : (defined $v && !ref $v ? ($v) : ());
        }
        if (ref $u->{annotations} eq 'HASH') {
            for my $k (keys %{ $u->{annotations} }) {
                my $a = $u->{annotations}{$k};
                push @t, [ $a->{notes}, $whole->($k), undef, $ord->($k) ] if ref $a eq 'HASH' && defined $a->{notes} && !ref $a->{notes};
            }
        }
        push @t, [ $u->{response}, $whole->("\x{0}"), undef, $ord->("\x{0}") ] if defined $u->{response} && !ref $u->{response};
    }
    # (self-attack set 2) a result whose dialog the record does not answer in full counts by its text
    for my $x (@ds) {
        my ($r, $d) = @$x;
        my @keys = map { $_->{key} } @{ ref $d eq 'HASH' ? $d->{qs} || [] : [] };
        next if $rec && @keys && !grep { !exists $rec->{$_} } @keys;
        my $rc = $r->{content};
        push @t, map { [ $_, $whole->("\x{0}") ] } !ref $rc ? ($rc // '') : ref $rc eq 'ARRAY' ? map { $_->{text} // '' } grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'text' } @$rc : ();
    }
    return grep { length $_->{text} && $_->{text} ne '(notes only)' } map { { text => util::text($_->[0]) // '', q => $_->[1], qq => $_->[2], ord => $_->[3] } } @t;
}

# _dialog_text(assistant row) -> the text of its question dialogs, one paragraph per question: the header,
# the question and each option's description (the count's reading of a typed answer to a dismissed dialog)
sub _dialog_text {
    my ($j) = @_;
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return () unless ref $c eq 'ARRAY';
    my @o;
    for my $it (grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_use' && ($_->{name} // '') eq 'AskUserQuestion' } @$c) {
        my $qs = ref $it->{input} eq 'HASH' && ref $it->{input}{questions} eq 'ARRAY' ? $it->{input}{questions} : [];
        for my $q (grep { ref $_ eq 'HASH' } @$qs) {
            my @op = grep { ref $_ eq 'HASH' } @{ ref $q->{options} eq 'ARRAY' ? $q->{options} : [] };
            push @o, join "\n", grep { defined && !ref && /\S/ } $q->{header}, $q->{question}, map { $_->{description} } @op;
        }
    }
    return grep { /\S/ } @o;
}

# _reject_reasons(result row) -> the owner's words in a tool result Claude Code wrote as his
# rejection of the call (verdict 7 rule 7, P5): a result the user denied at the prompt (the row's
# structured decision, else the user-denied texts of transcript @DENIED) counts by the text after the
# reject-with-feedback lead (`… the user said:`); without that lead, by its text with Claude Code's
# fixed sentences taken out (default deny: any other word counts). Never a pin: a tool's own output
# could hold the same text, so only the count reads it.
my $REJECT_LEAD = qr/\A.*?\bthe user said:[ \t]*\n?/is;
my @REJECT_FIXED = (
    qr/The user doesn't want to (?:proceed with|take) this (?:tool use|action)(?: right now)?\./i,
    qr/The tool use[ ]was rejected(?:\s*\([^()]*\))?\./i,
    qr/STOP what you are doing and wait for the user to tell you how to proceed\./i,
    qr/Permission for this tool use[ ]was denied\./i,
    qr/Try a different approach or report the limitation to complete your task\./i,
);
sub _reject_reasons {
    my ($j) = @_;
    my $c = ref $j->{message} eq 'HASH' ? $j->{message}{content} : undef;
    return () unless ref $c eq 'ARRAY';
    my @tr = grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'tool_result' } @$c;
    my @out;
    for my $r (@tr) {
        my $t = $r->{content};
        $t = join("\n", map { $_->{text} // '' } grep { ref $_ eq 'HASH' && ($_->{type} // '') eq 'text' } @$t) if ref $t eq 'ARRAY';
        next if ref $t;
        $t = util::text($t) // '';
        # (self-attack sets 2 and 3: a tool_use_error wrapper and an `Error:` lead are read through)
        $t =~ s/\A\s*<tool_use_error>\s*//;
        $t =~ s/\A\s*Error:\s*//;
        $t =~ s/\s*<\/tool_use_error>\s*\z//;
        next unless (transcript::_denied_class($j, $t, scalar @tr) // '') eq 'user';
        if ($t =~ s/$REJECT_LEAD//) { push @out, $t; next }
        $t =~ s/$_//g for @REJECT_FIXED;
        push @out, $t if $t =~ /\S/;
    }
    return @out;
}

# compaction(sid, index, summary text, transcript, quote-check counts, \$count) -> the health_compaction
# row's fields; writes the check state (no text) and owes the summary check to the next prompt when it has
# something to say. Verdict 8 rule 6 (P5): the count is not written here: it goes to $$count, and the
# caller writes it (unfiled_write) only once its deadline returned the check as finished.
sub compaction {
    my ($sid, $ix, $text, $tpath, $checked, $count) = @_;
    my $s = summary($ix, $text);
    my $u = unfiled($sid, $tpath, $ix);
    $u->{pc} = 1;
    $$count = $u if ref $count eq 'SCALAR' || ref $count eq 'REF';
    my $b = $text // '';
    utf8::upgrade($b);
    utf8::encode($b);
    my $gen = substr(sha::hex256($b), 0, 8);
    my $say = ($s->{in_force} > $s->{full}) || @{ $s->{stale} } ? 1 : 0;
    _write_json('sumcheck.json', sid => $sid, gen => $gen, at => util::iso(util::now()), shown => jsonc::bool(!$say),
                in_force => $s->{in_force}, full => $s->{full}, reworded => [ grep { $s->{class}{$_} eq 'reworded' } sort keys %{ $s->{class} } ],
                ranged => [ grep { $s->{class}{$_} =~ /\A(?:range|pointer)\z/ } sort keys %{ $s->{class} } ],
                other => [ grep { $s->{class}{$_} eq 'other_item' } sort keys %{ $s->{class} } ],
                risk => $s->{risk}, risk_full => $s->{risk_full},
                stale => [ map { jsonc::obj(id => $_->{id}, place => $_->{place}, line => $_->{line}) } @{ $s->{stale} } ]);
    my $h = health_read() // {};
    # the first checked compaction starts the Stop's reading here: what was said before it is not read
    if (!defined $h->{offset} && defined $tpath && -f $tpath) {
        my @st = stat _;
        ($h->{offset}, $h->{scanned_ino}) = ($st[7], "$st[0]:$st[1]");
    }
    _write_json('health.json', sid => $sid, gen => $gen, at => util::iso(util::now()), retired => $s->{retired},
                risk => $s->{risk}, risk_full => $s->{risk_full}, a30_done => jsonc::false(), a30_stops => 0,
                offset => $h->{offset}, scanned_ino => $h->{scanned_ino}, last_person_at => $h->{last_person_at},
                restated => $h->{restated} || []);
    my $d = _dir();
    if ($say && defined $d) { util::write_atomic("$d/check-owed", "$gen\n", 0600) } elsif (defined $d) { unlink "$d/check-owed" }
    my %q = %{ $checked || {} };
    return (gen => $gen, in_force => $s->{in_force}, owner => $s->{owner}, full => $s->{full}, reworded => $s->{reworded},
            other_item => $s->{other_item}, range => $s->{range}, pointer => $s->{pointer}, id_only => $s->{id_only}, absent => $s->{absent},
            at_risk => $s->{at_risk}, at_risk_full => scalar @{ $s->{risk_full} }, retired => $s->{retired},
            stale => scalar @{ $s->{stale} }, stale_places => $s->{stale_by_place}, ranges => $s->{ranges},
            reused => $s->{reused}, scratch => $s->{scratch}, step1 => $s->{step1}, opening => $s->{opening},
            opening_over => jsonc::bool($s->{opening} > $OPENING_MAX), chars => $s->{chars},
            over_ask => jsonc::bool($s->{chars} > $SUMMARY_ASK), page_text => $s->{page_text},
            ledger_rows => $s->{ledger_rows}, dead_rows => $s->{dead_rows}, unfiled => $u->{count},
            checked => $q{checked} // 0, owner_quotes => $q{owner} // 0, dialog => $q{dialog} // 0,
            fragment => $q{fragment} // 0, relayed => $q{relayed} // 0, not_found => $q{not_found} // 0);
}

# ---------------------------------------------------------------- publish

# a whole Read of a handoff is returned whole up to 57,408 B and cut from 62,099 B (design §3.2)
our $READ_CUT = 57408;
our $PUBLISH_MS = 2000;

# publish(sid, handoff path, transcript) -> the health_publish row's fields, or () when the setting
# is off: the quote check of the rows no pin holds yet (design §2.4 step 3, as at PostCompact), the
# handoff's bytes and read-cut risk, this session's U- rows by provenance, those with no stamp, and
# the unfiled count (its pointers rewritten), under $PUBLISH_MS.
sub publish {
    my ($sid, $path, $tpath) = @_;
    return () unless rulingspages::enabled() && defined rc::sid_dir();
    my $t0 = util::clock_ms();
    my $bytes = defined $path && -f $path ? -s _ : 0;
    # verdict 8 rule 6 (RVD8-05, P5): the stale mark first, so a publish whose check does not finish leaves no
    # count; the count is written only after the deadline returned the check as finished
    unfiled_stale($sid);
    my $u;
    my ($r, $err) = rulingspages::deadline(rulingspages::check_ms($PUBLISH_MS), sub {
        my ($ix, $n) = rulings::check($sid, undef, $tpath, write => 1);
        $u = unfiled($sid, $tpath, $ix);
        my @own = grep { !defined $_->{ns} && ($_->{id} // '') =~ /\AU-/ && !$_->{approval} } @{ $ix->{rows} || [] };
        my %p;
        $p{ $_->{prov} // 'unchecked' }++ for @own;
        # design §6.1: short answers filed with no question, and Superseded pairs whose old row the
        # documents do not hold (no old value to show)
        my %have = map { ($_->{id} => 1) } @{ $ix->{rows} || [] };
        my %gone;
        $gone{ $_->{old} } = 1 for grep { defined $_->{old} && !$have{ $_->{old} } } @{ $ix->{supersede} || [] };
        my $short = grep { short_answer($_->{text}) } @own;
        return { rows => scalar @own, undated => scalar(grep { !defined $_->{stamp} && !defined $_->{at} } @own),
                 short_no_q => $short, superseded_no_old => scalar keys %gone,
                 checked => $n->{checked} // 0, owner => ($p{owner} // 0) + ($p{dialog} // 0), unchecked => $p{unchecked} // 0,
                 relayed => $p{relayed} // 0, not_found => $p{not_found} // 0, fragment => $p{fragment} // 0, unfiled => $u->{count} };
    });
    rc::emit('watch_error', [stage => 'rulings-publish', error_class => $err]) if defined $err;
    unfiled_write($sid, $u) if !defined $err && ref $u eq 'HASH';
    return (bytes => 0 + $bytes, read_cut => jsonc::bool($bytes > $READ_CUT), %{ $r || {} }, ms => util::clock_ms() - $t0);
}

# short_answer(row text) -> 1 for a row whose quote is a short answer (a bare yes, no, ok or sure, or a
# choice like `2.` or `b)` with at most four words) filed with no `answer to` question.
sub short_answer {
    my ($t) = @_;
    return 0 unless defined $t;
    my $q = rulings::quote_of($t);
    return 0 unless defined $q && !defined rulings::question_of($t);
    my @w = split ' ', $q;
    return 0 unless @w && @w <= 4;
    return $q =~ /\A\s*(?:[0-9]{1,2}[.)]|[a-z][.)]|(?:yes|no|ok|okay|sure)\b)/i ? 1 : 0;
}

# ---------------------------------------------------------------- the summary check (next prompt)

my %PLACE_TEXT = (opening => 'the opening paragraph', head => 'the title line', resume => 'Resume here',
                  constraints => 'User constraints', approvals => 'Approvals', decisions => 'Decisions',
                  'in-flight' => 'In flight', 'live-state' => 'Live state', questions => 'Open questions',
                  location => 'Location', 'work-done' => 'Work done', evidence => 'Evidence', 'next-steps' => 'Next steps',
                  other => 'another section');

sub _fmt { my ($n, $u) = @_; return rulingspages::_fmt($n, $u) }

# The ids of a check line: own ids as ranges, a reused id with its prime and `(another item than
# U-n)` (verdict 2 rule 7).
sub _span {
    my (@ids) = @_;
    my @p = grep { !/\x{2032}\z/ } @ids;
    return join ', ', grep { length } (@p ? rulingspages::id_span(@p) : ()), map { rulings::id_label($_) } grep { /\x{2032}\z/ } @ids;
}

# check_text(state, index, store => word, sid => S, brand => B) -> the summary check's text, or ''
# when it has nothing to say. At most $CHECK_MAX characters; ids only, and the values and subject
# words of retired values as the index renders them now.
sub check_text {
    my ($s, $ix, %a) = @_;
    return '' unless ref $s eq 'HASH';
    my $brand = $a{brand} // 'plugin';
    my $sid = $a{sid} // '';
    my @l = ("[$brand summary check \x{b7} " . ($s->{gen} // '') . ']');
    my ($tot, $full) = ($s->{in_force} // 0, $s->{full} // 0);
    if ($tot > $full) {
        my $cmd = defined $a{store} ? " (`$a{store} rulings show --sid $sid <ids>` prints any of them)" : '';
        push @l, "This summary holds $full of $tot owner rulings in force in full; the words of record of the others are in the plugin's rulings pages$cmd.";
    }
    my @rw = @{ $s->{reworded} || [] };
    push @l, 'Worded otherwise than the record (the record holds): ' . _span(@rw) . '.' if @rw;
    my @ot = @{ $s->{other} || [] };
    push @l, 'Given to another item here than the record (the record holds; a new item takes the next free id): ' . _span(@ot) . '.' if @ot;
    my @rg = @{ $s->{ranged} || [] };
    push @l, 'Named only by a range or pointer line, which holds none of their words: ' . _span(@rg) . '.' if @rg;
    my %rf = map { $_ => 1 } @{ $s->{risk_full} || [] };
    my @rk = grep { !$rf{$_} } @{ $s->{risk} || [] };
    push @l, 'Limits at risk that this summary does not hold in full (read them before acting on their subject): ' . _span(@rk) . '.' if @rk;
    my $ret = retired($ix);
    my %by = map { ("$_->{id}\t" . (0 + $_->{from})) => $_ } @$ret;
    my $n = 0;
    for my $x (@{ $s->{stale} || [] }) {
        last if $n >= $STALE_MAX;
        my ($r) = grep { $_->{id} eq $x->{id} } @$ret or next;
        my @w = @{ $r->{words} };
        @w = @w[0 .. 2] if @w > 3;
        push @l, "Stale: $PLACE_TEXT{ $x->{place} // 'other' } (line $x->{line}) states " . _fmt($r->{from}, $r->{unit})
               . (@w ? ' (' . join(', ', @w) . ')' : '') . '; the owner replaced it: ' . _fmt($r->{to}, $r->{unit}) . ' (' . rulings::id_label($r->{id}) . ').';
        $n++;
    }
    return '' if @l == 1;
    my $t = join "\n", @l;
    while (length($t) > $CHECK_MAX && @l > 2) { pop @l; $t = join "\n", @l }
    return length($t) <= $CHECK_MAX ? $t : substr($t, 0, $CHECK_MAX);
}

# ---------------------------------------------------------------- a main Stop

sub _strings {
    my ($x) = @_;
    return ($x) if !ref $x;
    return map { _strings($_) } @$x if ref $x eq 'ARRAY';
    return map { _strings($x->{$_}) } sort keys %$x if ref $x eq 'HASH';
    return ();
}

# scan(sid, transcript, health state, retired | undef) -> {said => [{id, carrier, tool}], counts}:
# reads the transcript on from the state's offset (at most $SCAN_MAX bytes); updates the state's
# offset, the owner's last typed message time and the values the owner restated.
sub scan {
    my ($sid, $tpath, $h, $ret) = @_;
    my %c = (assistant => 0, calls => 0, outward => 0, rulings_reads => 0, handoff_reads => 0, said_text => 0, said_tool => 0, over => 0,
             reads_cut => 0);
    my $out = { said => [], counts => \%c, bytes => 0, cited => {} };
    return $out unless defined $tpath && -f $tpath;
    my @st = stat _;
    open(my $fh, '<:raw', $tpath) or return $out;
    my $size = $st[7];
    my $from = $h->{offset};
    # a new file (another inode) or one that shrank starts again near its end
    if (!defined $from || ($h->{scanned_ino} // '') ne "$st[0]:$st[1]" || $from > $size) {
        $from = $size > $SCAN_MAX ? $size - $SCAN_MAX : 0;
    }
    seek($fh, $from, 0);
    if ($from > 0) { seek($fh, $from - 1, 0); my $ch; read($fh, $ch, 1); <$fh> if $ch ne "\n" }
    my $pos = tell $fh;
    my %restated = map { $_ => 1 } @{ $h->{restated} || [] };
    my %hit;
    my ($read, $skip) = (0, 0);
    while (my $line = <$fh>) {
        my $len = length $line;
        if ($len > $SCAN_MAX) {
            last if $skip > 0 && $skip + $len > $SKIP_MAX;
            $skip += $len;
            $c{over}++;
            next;
        }
        last if $read + $len > $SCAN_MAX && $read > 0;
        $read += $len;
        my $isa = index($line, '"assistant"') >= 0;
        my $isu = !$isa && (index($line, '"user"') >= 0 || index($line, '"queued_command"') >= 0) && index($line, '"tool_use_id"') < 0;
        next unless $isa || $isu;
        my $j = eval { jsonc::decode($line) };
        next unless ref $j eq 'HASH' && !$j->{isSidechain};
        my $ts = (defined $j->{timestamp} && !ref $j->{timestamp}) ? $j->{timestamp} : undef;
        my $e = defined $ts ? util::parse_iso($ts) : undef;
        if ($isu) {
            my ($k, $t) = transcript::person_input($j);
            next unless defined $k;
            $h->{last_person_at} = $ts if defined $ts;
            next unless $ret && @$ret;
            my $bl = blank(util::text($t) // '');
            for my $r (@$ret) {
                my $key = "$r->{id}\t" . (0 + $r->{from});
                next if $restated{$key};
                my $re = _value_re($r);
                # verdict 2 rule 12: the owner states the value (the test replies get), not a mention of it
                $restated{$key} = 1 if grep { states($_, $r) } _sentences($bl);
            }
            next;
        }
        next unless ($j->{type} // '') eq 'assistant' && ref $j->{message} eq 'HASH' && ref $j->{message}{content} eq 'ARRAY';
        $c{assistant}++;
        for my $b (@{ $j->{message}{content} }) {
            next unless ref $b eq 'HASH';
            my $type = $b->{type} // '';
            my ($carrier, $tool, $txt);
            if ($type eq 'text') {
                ($carrier, $txt) = ('text', $b->{text});
            } elsif ($type eq 'tool_use') {
                $c{calls}++;
                my $name = (defined $b->{name} && !ref $b->{name}) ? $b->{name} : '';
                my $in = ref $b->{input} eq 'HASH' ? $b->{input} : {};
                if ($name eq 'Bash' && defined $in->{command} && !ref $in->{command}) {
                    $c{rulings_reads}++ if $in->{command} =~ /\b(?:rulings|ledger) show\b/;
                    $c{handoff_reads}++ if $in->{command} =~ /\bhandoff read\b/;
                }
                # design §6.1: a whole Read (no offset or limit) of a file over the read cut, which
                # Claude Code returns cut
                $c{reads_cut}++ if $name eq 'Read' && !defined $in->{offset} && !defined $in->{limit} && defined $in->{file_path}
                                   && !ref $in->{file_path} && $in->{file_path} =~ m{\A/} && (-s util::fsb($in->{file_path}) // 0) > $READ_CUT;
                next unless $OUTWARD{$name} || $name =~ /\Amcp__/;
                $c{outward}++;
                ($carrier, $tool, $txt) = ('tool', ($name =~ /\Amcp__/ ? 'mcp' : $name), join("\n", _strings($in)));
            } else {
                next;
            }
            # design §6.1: the U- ids the reply and the outward calls cite (the Stop counts those whose
            # words the window never had)
            if (defined $txt && !ref $txt) { $out->{cited}{"U-$1"} = 1 while $txt =~ /(?<![\w-])U-0*([0-9]{1,5})(?![\w])/g }
            next unless $ret && @$ret && defined $txt && !ref $txt;
            my $bl = blank(util::text($txt) // '');
            for my $r (@$ret) {
                next if $restated{"$r->{id}\t" . (0 + $r->{from})};
                next if defined $e && $r->{epoch} && $e <= $r->{epoch};
                next unless grep { states($_, $r) } _sentences($bl);
                my $k = join "\t", $r->{id}, $carrier, $tool // '';
                next if $hit{$k}++;
                push @{ $out->{said} }, { id => $r->{id}, carrier => $carrier, tool => $tool };
                $c{ $carrier eq 'text' ? 'said_text' : 'said_tool' }++;
            }
        }
    }
    $h->{offset} = $pos + $read + $skip;
    $h->{scanned_ino} = "$st[0]:$st[1]";
    $h->{restated} = [ sort keys %restated ];
    $out->{bytes} = $read;
    close $fh;
    return $out;
}

# away(health state, now) -> 1 when the owner's last typed message is older than $AWAY_S (or none
# was seen).
sub away {
    my ($h, $now) = @_;
    my $e = defined $h->{last_person_at} ? util::parse_iso($h->{last_person_at}) : undef;
    return !defined $e || ($now // util::now()) - $e > $AWAY_S ? 1 : 0;
}

# a30(health state, pages state) -> [ids] of at-risk limit rulings that reached the model only as an
# id: not in full in this compaction's summary and not on a page found delivered. Decided once per
# compaction: when the pages of a render after it were all found, or after $A30_STOPS Stops.
sub a30 {
    my ($h, $ps) = @_;
    return [] if $h->{a30_done};
    my @risk = @{ $h->{risk} || [] };
    my %full = map { $_ => 1 } @{ $h->{risk_full} || [] };
    my $at = util::parse_iso($h->{at} // '') // 0;
    my $pages_now = ref $ps eq 'HASH' && (util::parse_iso($ps->{at} // '') // 0) >= $at - 1 ? $ps : undef;
    $h->{a30_stops} = ($h->{a30_stops} // 0) + 1;
    return [] unless ($pages_now && $pages_now->{done}) || $h->{a30_stops} >= $A30_STOPS;
    $h->{a30_done} = 1;
    my %shown = $pages_now && $pages_now->{done} ? (map { $_ => 1 } @{ $pages_now->{rows} || [] }) : ();
    return [ grep { !$full{$_} && !$shown{$_} } @risk ];
}

sub health_write {
    my ($h) = @_;
    _write_json('health.json', map { ($_ => $h->{$_}) } grep { $_ ne 'v' } sort keys %$h);
}

# ---------------------------------------------------------------- notices shown again

# The A-30 and A-31 notices a Stop delivered while the owner was away are shown once more with his
# next prompt (lib/watch/alerts.pm marks them `away`). again(dir, brand, text_for) -> the message,
# or '' (each marker turns to `again`, so it is never shown a third time).
sub again {
    my ($watch_sid_dir, $brand, $text_for) = @_;
    my $dd = "$watch_sid_dir/delivered";
    my $d = _dir();
    unlink "$d/notice-again" if defined $d;
    opendir(my $dh, $dd) or return '';
    my @ids = sort grep { !/\A\./ } readdir $dh;
    closedir $dh;
    my @l;
    for my $id (@ids) {
        my $m = util::read_file("$dd/$id") // next;
        next unless $m =~ /\Aaway\t(A-[0-9]{2})\b/;
        my $rule = $1;
        util::write_atomic("$dd/$id", "again\t$rule\n", 0600);
        push @l, "$brand watcher (while you were away): " . $text_for->($rule) . " ($id)";
    }
    return '' unless @l;
    return join("\n", @l) . "\nDetails: /$brand:status";
}

1;
