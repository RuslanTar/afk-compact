package ledger;
# lib/ledger.pm: the stable ledger, helper side (0.1.5: the helper copies U/D/X lines from the
# previous copy and lints the difference; ids unique across a chain).
# Pure text functions, no I/O: publish (skills::core seam) and the summary copies (copies.pm) call
# them with the spec literals they read themselves; the watcher reads a copy's carried lines with
# line_ids (watch::shape::uncarried). Text is characters.
#
#   check(base, draft, %o) -> {carry => [[line, section literal, [the ids it carries]]…], ids => [id…],
#                              changed => [[id, n]…], reused => [[id, n]…], renumbered => n,
#                              retired => [ids], dropped => [ids], keep => [[draft line, id, words]...]}
#     retired: ids of base entries that only a Superseded line of the draft names now; dropped: ids
#     of the base's own usable approvals (not used, not context only) the draft names nowhere
#     keep (keep_user): a draft line that rewrites a U- entry of the base without its quoted words, and
#     the words carry() adds to it after `words kept:`
#   from_copy(copy, base, draft, %o) -> {carry => [[line, section, [id]]...], clash => [ids]}: the U-
#     entries of a later summary copy that neither the base nor the draft holds, by id or by words,
#     and that are not finished; clash: ids the draft gives to an item with other words
#   counts(text, %o) -> {U => n, D => n, X => n, lines => n}: the ledger entries, and all ledger
#     lines, of the text's User constraints and Decisions sections (approvals not counted)
#     base: the own chain's previous file (a handoff, or the session's newest earlier ok copy);
#     draft: the new body. n is the draft's 1-based line number.
#   carry(draft, check result, %o) -> the draft with the carried lines in their sections
#   o: sections (the spec's sections_main literals, in order), user (the User constraints
#      literal), decisions (the Decisions literal), approvals (the Approvals literal),
#      fold_re (the spec's fold_line_re), tag_re (carry.tag_re), none_res ([regex…]: the none-form
#      of User constraints), end_re (a line before which a missing section goes, e.g. the sentinel),
#      keep_user (publish, 0.1.28: only an entry of the draft holds a U- entry of the base, so the
#      user's words stay in the file beside a `Superseded: U-1 by U-9` line)
#   line_ids(line, \%o) -> {ids, kind, retired, to, first, defines} (below)
#
# A base line is carried when it is a ledger line of the base's User constraints or Decisions
# section (an entry `- U-3: …`, `- D-2: …`, `- X-1: …`, a `Superseded:` line, or a §7 fold or
# ledger.md pointer line) and the draft's User constraints, Approvals and Decisions have none of its
# ids: not as an entry, in the id list an entry or one of its merged clauses starts with, before
# `by` on a `Superseded:` line, nor on a fold or pointer line (the id after `by` names the item
# that took over, held only by its own entry; a line elsewhere that starts with the id only cites
# it; a carry tag's id is the other chain's and counts for nothing); an entry
# whose text the draft holds under another id (renumbered) is not carried either. Approval lines
# never are: an approval the draft drops stays dropped (the safe direction; the approval rules
# decide what carries). Lines are copied byte for byte, so the lint treats them as carried lines;
# an entry goes after the last entry of its kind in its kind's section (D- before X-), another line
# to the section it was in.
#
# The difference: a draft entry whose id a base entry has with other text is `changed` (an ask whose
# quoted request is the same, and an approval, only change state: not reported; check stamps are
# not text), or `reused` when the two name different items (_different_item: two whole entries,
# never a status line, whose identities share under half of their words, and of one form whose
# texts do too). Two draft entries with one id and different items are `reused` too, and so is a
# draft entry for an id the base folded, superseded or named after `by` without defining it: ids
# stay unique across the chain. Only the defining lines (led by one id: `- D-2: …`) of User
# constraints, Approvals and Decisions are compared: a line elsewhere, or one led by an id list,
# names the item.
use strict;
use warnings;
use utf8;
use idrange ();

my $ID = qr/\b([UDX])-0*([0-9]+)\b/;
# between the ids of a list (as the watcher reads them): spaces, `,` `/` `&` `+`, and/or/to/through,
# an en dash. Two ids of one kind joined by `to`, `through` or an en dash are a range ($RANGE, read
# first), so these words separate a list only between ids of two kinds (`Q-27 to U-152`).
my $LIST_SEP = qr/(?:\s|,|\/|&|\+|\b(?:and|or|to|through)\b|\x{2013})/;
my $DASH = qr/\s(?:\x{2014}|\x{2013}|-{1,2})\s/;
my %STOP = map { $_ => 1 } qw(the and for with not but are was were this that from into onto its has have had
                               because user agent external rejected refuted failed ask approval scope status
                               open partly done superseded left ends start unknown none per via all any);

sub _id { return "$_[0]-" . ($_[1] + 0) }

# The ids a line defines or names: {ids => [...], kind, retired => [...], to => [...]}; also the
# watcher's reader of a copy's carried lines (watch::shape::uncarried), so the two never differ.
# kind: entry (an id leads the line), fold (§7 fold or ledger.md pointer line), superseded, or undef.
# retired: the ids that left the chain on the line (a fold line's, the ids before `by` on a
# Superseded line or mark); to: the ids after `by`, which ids leave out. A carry tag is read first
# and removed: the id it names is the other chain's.
# A tagged fold or pointer line keeps the other chain's ids, so they are named `<sid8>:<id>`.
# An id range holds none of its ids, as the watcher reads it, except before `by` on a Superseded
# line, where it names each id (at most 64). A range is `..` or `…` between two ids (the second may
# drop its kind), or `to`, `through` or an en dash between two ids of one kind (`U-1 to U-16`,
# `U-63–U-71`, `U-6–7`; with spaces around the en dash the second id keeps its kind, so
# `D-3 – 5 retries` is no range). A plain dash after an id is a separator. The grammar is
# lib/idrange.pm's, shared with the watcher and the rulings index.
my $RANGE = idrange::re(kinds => 'UDX');
sub _range_list { return idrange::ids($_[0], kinds => 'UDX', max => 64) }
# An id-led line whose rest is a pointer, not an item (`- U-1 to U-16, U-73: unchanged; full text
# in <handoff>`, `- U-77: unchanged; see handoff`): its rest has the status form and says the text
# is elsewhere. It holds none of its ids, so the lines it stands for are carried.
my $POINTER = qr/\b(?:unchanged|full text in|see (?:the )?handoff)\b/i;
sub _pointer {
    my ($rest) = @_;
    (my $uq = $rest) =~ s/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}//g;
    return $uq =~ $POINTER && _form($rest) eq 'status' ? 1 : 0;
}
sub line_ids { return _line_ids(@_) }

# norm_line(line) -> the line in the `- U-7: …` form, and in list context the session of a [from] tag
# written before its marker (verdict 4 rule 4, P5: no U- line drops out of the index for its form):
# a numbered (`1.`, `1)`), `+` or round bullet before the id, a bold id (`**U-7**:`, `**U-7:**`), a
# table row (`| U-7 | "…" | user, … |`: its cells after the id, joined by dashes), and a [from] tag
# before the marker in any form (`[from 22222222 · U-5] - U-5: …`).
#   Round 5 self-attack: also a task box (`- [ ] U-7:`), blockquote marks before the list form (`> -
#   U-7:`), a bracketed id (`- (U-7) "…"`, `- [U-7] "…"`) and a table row whose id is any cell (`| 1 |
#   U-7 | "…" |`: the other cells, numbers and empty ones left out).
my $BULLET = qr/[0-9]{1,3}[.)]|[+\x{2022}\x{25E6}\x{2023}\x{2043}\x{25AA}\x{25CF}]/;
my $IDC = qr/(?:\*\*|__)?[\(\[]?[UDX]-[0-9]+[\)\]]?(?:\*\*|__)?/;
sub norm_line {
    my ($l) = @_;
    my $sid;
    $l = '' unless defined $l;
    $l =~ s/\A\s*(?:>\s?)+(?=\s*(?:\[from [0-9a-f]{8}\b|\||(?:[-*]|$BULLET)\s|$IDC))//;
    $sid = $1 if $l =~ s/\A\s*\[from ([0-9a-f]{8})\b[^\]\n]*\]\s*//;
    # verdict 5 rule 4: a struck id (`- ~~U-7~~ done: "…"`) or a struck line (`- ~~U-7: "…"~~`) that
    # holds quoted words is the row, its strike kept as a mark (`(struck)`) of the summary writer's
    if ($l =~ /["\x{201c}]/) {
        $l =~ s/\A(\s*(?:[-*]\s+)?)~~([UDX]-[0-9]+)~~\s*:?\s*/$1$2: (struck) /
            || $l =~ s/\A(\s*(?:[-*]\s+)?)~~([UDX]-[0-9]+)\s*:?\s*(.*?)\s*~~\s*\z/$1$2: (struck) $3/;
    }
    if ($l =~ /\A\s*\|(.*)\z/s && (my @all = map { (my $x = $_) =~ s/\A\s+|\s+\z//g; $x } split /\|/, $1)) {
        my ($at) = grep { $all[$_] =~ /\A(?:\*\*|__)?[UDX]-[0-9]+(?:\*\*|__)?\z/ } 0 .. $#all;
        if (defined $at) {
            my ($id) = $all[$at] =~ /([UDX]-[0-9]+)/;
            my @c = grep { /\S/ && !/\A[0-9]{1,4}[.)]?\z/ } @all[ $at + 1 .. $#all ], @all[ 0 .. $at - 1 ];
            $l = "- $id: " . join(" \x{2014} ", @c);
        }
    } else {
        $l =~ s/\A(\s*)$BULLET\s+(?=$IDC)/$1- /;
        $l =~ s/\A(\s*(?:[-*]\s+)?)\[[ xX]\]\s+(?=$IDC)/$1/;
        $l =~ s/\A(\s*(?:[-*]\s+)?)[\(\[]([UDX]-[0-9]+)[\)\]]\s*:?\s*/$1$2: /;
        $l =~ s/\A(\s*(?:[-*]\s+)?)(\*\*|__)([UDX]-[0-9]+\b[^*_\n]*?)\2/$1$3/;
    }
    return wantarray ? ($l, $sid) : $l;
}

# tag_of(line, \%o) -> (sid8, origin id) of the line's [from] tag: the spec's carry tag anywhere, or a
# [from] tag before the marker in any form; () for none.
sub tag_of {
    my ($l, $o) = @_;
    my ($n, $sid) = norm_line($l);
    if ($o->{tag_re} && $n =~ $o->{tag_re}) {
        my ($s, $k, $d) = substr($n, $-[0], $+[0] - $-[0]) =~ /\A\[from ([0-9a-f]{8})\b(?:\s*\x{b7}\s*([UDX])-0*([0-9]+)\b)?/;
        return ($s, defined $k ? _id($k, $d) : undef) if defined $s;
    }
    return () unless defined $sid;
    my ($k, $d) = $l =~ /\A\s*\[from [0-9a-f]{8}\b[^\]\n]*?\b([UDX])-0*([0-9]+)\b/;
    return ($sid, defined $k ? _id($k, $d) : undef);
}

sub _line_ids {
    my ($l, $o) = @_;
    my $sid;
    ($l, $sid) = norm_line($l);
    if ($o->{tag_re} && $l =~ $o->{tag_re}) {
        ($sid) = substr($l, $-[0], $+[0] - $-[0]) =~ /\A\[from ([0-9a-f]{8})\b/;
        $l =~ s/$o->{tag_re}//g;
        $l =~ s/\s+\z//;
    }
    my $t = $l;
    $t =~ s/\A\s*(?:[-*]\s+)?//;
    my $entry = $t =~ /\A[UDX]-[0-9]+\b/;
    # A Superseded mark is `Superseded: <id>` outside quoted words. A line naming ledger.md is a
    # pointer line only when it says no item: not `- D-7: …`, and after its leading ids no ask,
    # quoted constraint, rejected option or because-clause (`- D-7 (45 s) — because …; see ledger.md`
    # is D-7's entry).
    (my $uq = $l) =~ s/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}//g;
    (my $rest = $t) =~ s/\A(?:$LIST_SEP*(?:$RANGE|[UDX]-[0-9]+\b))+\s*(?:[:.)]|\x{2014}|\x{2013}|-)?\s*//;
    # An entry (`- D-4: …`) that ends in the tag form of the mark stays the entry and retires the ids
    # before its `by`.
    my $keyed = $t =~ /\A[UDX]-[0-9]+\s*:/;
    my $marked = $uq =~ /\bSuperseded:\s*[UDX]-[0-9]+\b/;
    my $kind = $marked && !$keyed ? 'superseded'
             : (($o->{fold_re} && $l =~ $o->{fold_re}) || $l =~ /\bsettled;\s*full text in\s/
                || ($l =~ /\bledger\.md\b/ && !$keyed && _form($rest) eq 'status')) ? 'fold' : undef;
    my ($old, $after) = _superseded($marked && ($kind // 'superseded') eq 'superseded' ? $l : '');
    if ($kind) {
        # A Superseded line holds the ids it retires; the id after `by` is held only by its own entry
        # or a fold line, so a draft that keeps the line and drops that entry has it carried.
        return { ids => [ @$old, @{ $after->{pre} } ], kind => $kind, retired => $old, to => $after->{to} }
            if $kind eq 'superseded' && $after->{by};
        (my $s = $l) =~ s/$RANGE//g;
        my @ids;
        push @ids, _id($1, $2) while $s =~ /$ID/g;
        my @retired = $kind eq 'fold' ? @ids : ();
        if ($kind eq 'fold' && defined $sid) { @ids = map { "$sid:$_" } @ids; @retired = () }
        return { ids => \@ids, kind => $kind, retired => \@retired };
    }
    return { ids => [], kind => undef } unless $entry;
    return { ids => [], kind => undef, pointer => 1 } if _pointer($rest);
    (my $s = $t) =~ s/$RANGE//g;
    my (@ids, %seen, $lead);
    for my $clause (split /;|\x{b7}|\|/, $s) {
        while ($clause =~ /\G$LIST_SEP*([UDX])-0*([0-9]+)\b/gc) { my $i = _id($1, $2); push @ids, $i unless $seen{$i}++ }
    }
    # the ids leading the line as written (a range there counts as more than one)
    $lead = 0;
    $lead++ while $t =~ /\G$LIST_SEP*(?:$RANGE|[UDX]-[0-9]+\b)/gc && $lead < 2;
    $lead = 2 if $lead == 1 && $t =~ /\A$RANGE/;
    return { ids => [], kind => undef } unless @ids;
    # Only a line led by one id (`- D-2: …`, `U-1 "…" — …`) defines an item; a line led by an id
    # list (`- D-7, D-8 kept …`) names them.
    return { ids => \@ids, kind => 'entry', first => $ids[0], defines => (($lead // 0) == 1 ? 1 : 0),
             retired => $old, to => $after->{to} };
}

# The ids a Superseded mark retires (before its `by`; a range names each id) and the rest:
# {by => 1 when it has a `by`, pre => the ids before the mark, to => the ids after `by`}.
sub _superseded {
    my ($l) = @_;
    my (@old, @pre, @to);
    return ([], { pre => [], to => [] }) unless $l =~ /\bSuperseded:\s*(.*?)\s+by\s/;
    my ($mark, $from, $end) = ($-[0], $-[1], $+[0]);
    my $head = $1;
    while ($head =~ /$RANGE/g) { push @old, _range_list(substr($head, $-[0], $+[0] - $-[0])) }
    (my $h = $head) =~ s/$RANGE//g;
    push @old, _id($1, $2) while $h =~ /$ID/g;
    (my $p = substr($l, 0, $mark)) =~ s/$RANGE//g;
    push @pre, _id($1, $2) while $p =~ /$ID/g;
    (my $t = substr($l, $end)) =~ s/$RANGE//g;
    push @to, _id($1, $2) while $t =~ /$ID/g;
    my %o = map { $_ => 1 } @old;
    return (\@old, { by => 1, pre => [ grep { !$o{$_} } @pre ], to => \@to });
}

# An entry's text without bullet, leading id and its separator, carry tags and check stamps
# (`[verified <stamp>: <cmd>]`, `(checked <stamp>)`, `checked <stamp>`: a refreshed check is the
# same line, as the watcher's norm_entry reads it); spaces folded.
my $STAMP = qr/[0-9]{4}-[0-9]{2}-[0-9]{2}(?:[ T][0-9]{2}:[0-9]{2}(?::[0-9]{2})?)?(?:\s*(?:Z|[+-][0-9]{2}:?[0-9]{2}))?/;
sub _text {
    my ($l, $o) = @_;
    my $t = norm_line($l);
    $t =~ s/\A\s*(?:[-*]\s+)?[UDX]-[0-9]+\b\s*(?::|\.|\)|\x{2014}|-)?\s*//;
    $t =~ s/$o->{tag_re}//g if $o->{tag_re};
    $t =~ s/\s*\[verified\s+$STAMP[^\]\n]*\]//g;
    $t =~ s/\s*\(\s*(?:checked|verified)\s+$STAMP\s*\)//g;
    $t =~ s/\s*\b(?:checked|verified)\s+$STAMP//g;
    $t =~ s/\s+/ /g;
    $t =~ s/\A | \z//g;
    return $t;
}

sub _norm { return lc _text(@_) }

sub _words {
    my ($s) = @_;
    my %w;
    for my $x (split /[^\w.\/-]+/, lc($s // '')) {
        $x =~ s/\A[.\/-]+|[.\/-]+\z//g;
        # a path or a dotted name counts as its parts too (`lib/ledger.pm`: lib, ledger)
        for my $y ($x, ($x =~ m{[./]} ? split(m{[./]+}, $x) : ())) {
            next unless length $y;
            next unless length($y) >= 3 || $y =~ /[0-9]/;
            next if $STOP{$y};
            $w{$y} = 1;
        }
    }
    return \%w;
}

# The words that name the item: the first quoted text, else the text before the first dash.
sub _identity {
    my ($text) = @_;
    return _words($1) if $text =~ /"([^"]+)"/ || $text =~ /\x{201c}([^\x{201d}]+)\x{201d}/;
    my ($head) = split $DASH, $text, 2;
    return _words($head);
}

sub _quote { my ($t) = @_; return ($t =~ /"([^"]+)"/ || $t =~ /\x{201c}([^\x{201d}]+)\x{201d}/) ? lc($1) =~ s/\s+/ /gr : undef }

# The share of the smaller word set that the other one holds, or undef when one is empty.
sub _share {
    my ($x, $y) = @_;
    my ($nx, $ny) = (scalar(keys %$x), scalar(keys %$y));
    return undef unless $nx && $ny;
    my $shared = grep { $y->{$_} } keys %$x;
    return $shared / ($nx < $ny ? $nx : $ny);
}

# The template form of an entry's text: approval, ask, constraint (`"<words>" — scope …`), option
# (`rejected …`, `refuted …`), decision (a because-clause), else status (`done (commit …)`,
# `done · U-3: done`: a state, not an item).
sub _form {
    my ($t) = @_;
    return $t =~ /\Aapproval\b/i ? 'approval' : $t =~ /\Aask\b/i ? 'ask' : $t =~ /\A["\x{201c}]/ ? 'constraint'
         : $t =~ /\A(?:rejected|refuted)\b/i ? 'option' : $t =~ /\bbecause\b/i ? 'decision' : 'status';
}

# The user's words of an entry: [[quote folded, the text from that quote on]...], one for its first quoted
# text and one for each `words kept:` part. An ask gives its request without the old status.
sub _user_words {
    my ($l, $o) = @_;
    my $t = _text($l, $o);
    my $ask = _ask($l);
    my @w;
    for my $p (split /\s+\x{2014}\s+words kept:\s+/, $t) {
        my $q = _quote($p);
        next unless defined $q && $q =~ /\S/;
        (my $x = $p) =~ s/\A[^"\x{201c}]*//;
        $x =~ s/\s+[\x{2014}\x{2013}-]+\s+status\b.*\z// if $ask;
        $ask = 0;
        push @w, [ $q, $x ];
    }
    return \@w;
}

# A line quotes the words when they stand whole between quotation marks.
sub _quotes {
    my ($l, $q, $o) = @_;
    return _norm($l, $o) =~ /["\x{201c}]\Q$q\E["\x{201d}]/ ? 1 : 0;
}

# Two texts of one id name different items (the id was reused) only when both are whole entries
# (never a status line) and their identities (the first quoted text, else the text before the
# first dash) share under half of their words; of one form, the whole texts must share under half
# too, so a reworded line or a changed choice with its reason kept stays one item (ledger-changed).
sub _different_item {
    my ($p, $q) = @_;
    my ($fa, $fb) = (_form($p), _form($q));
    return 0 if $fa eq 'status' || $fb eq 'status';
    my $id = _share(_identity($p), _identity($q));
    return 0 unless defined $id && $id < 0.5;
    return 1 if $fa ne $fb;
    my $all = _share(_words($p), _words($q));
    return defined $all && $all < 0.5 ? 1 : 0;
}

sub _approval { return $_[0] =~ /\A\s*(?:[-*]\s+)?U-[0-9]+:\s*approval\b/ ? 1 : 0 }
# An approval of the own chain the next session could still act on: not used, not context only,
# not another session's.
sub _usable_approval {
    my ($l, $o) = @_;
    return 0 unless _approval($l) || $l =~ /\A\s*(?:[-*]\s+)?U-[0-9]+\s+approval\b/;
    return 0 if $o->{tag_re} && $l =~ $o->{tag_re};
    return 0 if $l =~ /\bcontext only\b/;
    return $l =~ /\x{b7}\s*used\s+[0-9]{4}-/ && $l !~ /\x{b7}\s*standing\b/ ? 0 : 1;
}
sub _ask { return _text($_[0], {}) =~ /\Aask\b/ ? 1 : 0 }

# heading_sec(line, [section literals], [ledger section literals]) -> the literal of the section a
# heading line opens, '' for another `## ` heading, undef for a line that changes no section.
# Verdict 4 rule 4 (P5): a section heading is read in any casing, spacing, emphasis or numbering
# (`## user constraints (cont.)`, `## **User constraints**`, `## 1. User constraints`); a heading at
# another level (1, 3 or 4) opens only a ledger section (`### User constraints` under another
# section) and is otherwise a line of the section it is in (`### Location limits` inside User
# constraints leaves it there).
sub heading_sec {
    my ($l, $secs, $ledger) = @_;
    return undef unless defined $l && $l =~ /\A(#{1,4})[ \t]+(.*?)\s*\z/;
    my ($lv, $t) = (length $1, lc $2);
    $t =~ s/(?:\*\*|__|[*_`])//g;
    $t =~ s/\A\s*[0-9]{1,2}[.)]\s*//;
    $t =~ s/\s+/ /g;
    $t =~ s/\A //;
    my ($sec) = grep { my $s = lc($_) =~ s/\A#+\s*//r =~ s/\s+/ /gr; length $s && index($t, $s) == 0 } @{ $secs || [] };
    return defined $sec ? $sec : '' if $lv == 2;
    return undef unless defined $sec;
    return (grep { defined && $_ eq $sec } @{ $ledger || [] }) ? $sec : undef;
}

# [{n, text, sec, li}] with sec the literal of the `## ` section the line is in.
sub _scan {
    my ($text, $o) = @_;
    my (@out, $sec);
    my $n = 0;
    for my $l (split /\n/, $text // '', -1) {
        $n++;
        my $hs = heading_sec($l, $o->{sections}, [ grep { defined } @{$o}{qw(user approvals decisions)} ]);
        if (defined $hs) {
            $sec = $hs;
            next;
        }
        push @out, { n => $n, text => $l, sec => $sec // '', li => _line_ids($l, $o) };
    }
    return \@out;
}

sub check {
    my ($base, $draft, %o) = @_;
    my $res = { carry => [], ids => [], changed => [], reused => [], renumbered => 0, retired => [], dropped => [], keep => [] };
    my $d = _scan($draft, \%o);
    my %ledger_sec = map { $_ => 1 } grep { defined && length } @o{qw(user decisions)};
    my %cmp_sec = (%ledger_sec, map { $_ => 1 } grep { defined && length } $o{approvals});
    my (%present, %entry, %holds, %dnorm, %dfirst);
    for my $r (@$d) {
        # Only the ledger sections hold or define items; a line elsewhere that starts with an id
        # (`- D-3 implemented — commit abc1234` in Work done) cites it.
        next unless $cmp_sec{ $r->{sec} };
        $present{$_} = 1 for @{ $r->{li}{ids} }, @{ $r->{li}{retired} || [] };
        next unless ($r->{li}{kind} // '') eq 'entry';
        $entry{$_} = 1 for @{ $r->{li}{ids} };
        push @{ $holds{$_} }, $r for @{ $r->{li}{ids} };
        $dnorm{ _norm($r->{text}, \%o) } = 1;
        next unless $r->{li}{defines};
        my $id = $r->{li}{first};
        if (my $f = $dfirst{$id}) {
            push @{ $res->{reused} }, [ $id, $r->{n} ]
                if !_approval($f->{text}) && !_approval($r->{text}) && _different_item(_text($f->{text}, \%o), _text($r->{text}, \%o));
        } else {
            $dfirst{$id} = $r;
        }
    }
    return $res unless defined $base && $base =~ /\S/;
    my $bs = _scan($base, \%o);
    my (%bfirst, %btaken, %carried, %kept);
    # ids the base itself had superseded or folded already
    my %bold = map { $_ => 1 } map { @{ $_->{li}{retired} || [] } } grep { $cmp_sec{ $_->{sec} } } @$bs;
    for my $r (@$bs) {
        my $k = $r->{li}{kind} // next;
        if ($k eq 'entry' && $r->{li}{defines} && $cmp_sec{ $r->{sec} } && !$bfirst{ $r->{li}{first} }) {
            $bfirst{ $r->{li}{first} } = $r;
        }
        # an id the base folds or supersedes has left the chain, and one a Superseded mark names after
        # `by` was given to an item: each is taken for good
        if ($cmp_sec{ $r->{sec} }) { $btaken{$_} //= $r for @{ $r->{li}{retired} || [] }, @{ $r->{li}{to} || [] } }
        # A Superseded line carries as a fold line does (template rule 8): the ids it retires stay
        # taken over the whole chain, not for one hop.
        if ($k eq 'entry' && $cmp_sec{ $r->{sec} } && _usable_approval($r->{text}, \%o)) {
            push @{ $res->{dropped} }, grep { !$present{$_} } $r->{li}{first};
        }
        next unless $ledger_sec{ $r->{sec} };
        next if $k eq 'entry' && _approval($r->{text});
        my $held = $o{keep_user} && $k eq 'entry' && $r->{li}{first} =~ /\AU-/ ? \%entry : \%present;
        my @miss = grep { !$held->{$_} } @{ $r->{li}{ids} };
        push @{ $res->{retired} }, $r->{li}{first}
            if $k eq 'entry' && $r->{li}{defines} && $present{ $r->{li}{first} } && !$entry{ $r->{li}{first} } && !$bold{ $r->{li}{first} };
        # The user's quoted words of a U- entry stay: a line of the draft with its id that does not quote
        # them (`- U-12: done`) gets them added; when only a merged line names the id, the entry itself
        # is carried.
        if ($o{keep_user} && $k eq 'entry' && $r->{li}{defines} && $r->{li}{first} =~ /\AU-/ && !@miss) {
            my $id = $r->{li}{first};
            my @h = @{ $holds{$id} || [] };
            my @lost = grep { my $q = $_->[0]; !grep { _quotes($_->{text}, $q, \%o) } @h } @{ _user_words($r->{text}, \%o) };
            next unless @lost;
            my ($own) = grep { $_->{li}{defines} && $_->{li}{first} eq $id && !_approval($_->{text}) } @h;
            if ($own) {
                push @{ $res->{keep} }, map { [ $own->{text}, $id, $_->[1] ] } @lost;
                $kept{$id} = 1;
                next;
            }
            # an ask comes back without its old status: the merged line has the new one
            push @{ $res->{carry} }, [ _ask($r->{text}) ? $r->{text} =~ s/\s+[\x{2014}\x{2013}-]+\s+status\b.*\z//sr : $r->{text}, $o{user}, [$id] ];
            $carried{$id} = 1;
            next;
        }
        next unless @miss;
        if ($k eq 'entry' && $dnorm{ _norm($r->{text}, \%o) }) { $res->{renumbered}++; next }
        # an entry goes to the section of its kind, a Superseded, fold or pointer line to the one it was in
        my $to = $k ne 'entry' ? $r->{sec} : $r->{li}{first} =~ /\AU-/ ? $o{user} : $o{decisions};
        push @{ $res->{carry} }, [ $r->{text}, $to, [@miss] ];
        $carried{$_} = 1 for @miss;
    }
    $res->{ids} = [ sort { _ord($a) <=> _ord($b) || $a cmp $b } keys %carried ];
    for my $id (sort { _ord($a) <=> _ord($b) || $a cmp $b } keys %dfirst) {
        my $dr = $dfirst{$id};
        # a new entry for an id the base folded, superseded or named after `by` (and does not define)
        if (!$bfirst{$id} && $btaken{$id}) { push @{ $res->{reused} }, [ $id, $dr->{n} ]; next }
        my $br = $bfirst{$id} or next;
        my ($bt, $dt) = (_text($br->{text}, \%o), _text($dr->{text}, \%o));
        next if lc $bt eq lc $dt;
        if (_different_item($bt, $dt)) { push @{ $res->{reused} }, [ $id, $dr->{n} ]; next }
        next if _approval($br->{text}) || _approval($dr->{text});
        my ($qb, $qd) = (_quote($bt), _quote($dt));
        next if _ask($br->{text}) && _ask($dr->{text}) && defined $qb && defined $qd && $qb eq $qd;
        push @{ $res->{changed} }, [ $id, $dr->{n} ] unless $kept{$id};
    }
    @{ $res->{reused} } = sort { $a->[1] <=> $b->[1] } @{ $res->{reused} };
    return $res;
}

# A finished ask or status row (`ask "..." - status done`, `"..." - done.`): the words after the quote
# start with the state.
sub _finished {
    my ($t) = @_;
    (my $r = $t) =~ s/\A(?:ask\s+)?["\x{201c}][^"\x{201d}]*["\x{201d}](?:\s*\([^)]*\))?//;
    return $r =~ /\A[\s\x{2014}\x{2013}\x{b7}:,-]*(?:status\s+)?(?:done|answered|superseded|finished|ended)\b/i ? 1 : 0;
}

sub from_copy {
    my ($copy, $base, $draft, %o) = @_;
    my $res = { carry => [], clash => [] };
    my %sec = map { $_ => 1 } grep { defined && length } @o{qw(user decisions approvals)};
    my (%id, %first, %quote, %norm);
    for my $r (@{ _scan($base, \%o) }, @{ _scan($draft, \%o) }) {
        next unless $sec{ $r->{sec} } && defined $r->{li}{kind};
        $id{$_} = 1 for @{ $r->{li}{ids} }, @{ $r->{li}{retired} || [] }, @{ $r->{li}{to} || [] };
        next unless $r->{li}{kind} eq 'entry';
        my $t = _text($r->{text}, \%o);
        $norm{ lc $t } = 1;
        my $q = _quote($t);
        $quote{$q} = 1 if defined $q;
        $first{ $r->{li}{first} } = $t if $r->{li}{defines};
    }
    my %seen;
    for my $r (@{ _scan($copy, \%o) }) {
        next unless $r->{sec} eq ($o{user} // '') && ($r->{li}{kind} // '') eq 'entry' && $r->{li}{defines};
        my $i = $r->{li}{first};
        next if $i !~ /\AU-/ || $seen{$i}++ || _approval($r->{text}) || ($o{tag_re} && $r->{text} =~ $o{tag_re});
        my $t = _text($r->{text}, \%o);
        my $q = _quote($t);
        next if !defined $q || _finished($t) || $norm{ lc $t } || $quote{$q};
        if ($id{$i}) { push @{ $res->{clash} }, $i if defined $first{$i} && _different_item($t, $first{$i}); next }
        push @{ $res->{carry} }, [ $r->{text}, $o{user}, [$i] ];
    }
    return $res;
}

sub counts {
    my ($text, %o) = @_;
    my %n = (U => 0, D => 0, X => 0, lines => 0);
    my %sec = map { $_ => 1 } grep { defined && length } @o{qw(user decisions)};
    for my $r (@{ _scan($text, \%o) }) {
        next unless $sec{ $r->{sec} } && defined $r->{li}{kind};
        next if $r->{li}{kind} eq 'entry' && _approval($r->{text});
        $n{lines}++;
        $n{ substr($r->{li}{first}, 0, 1) }++ if $r->{li}{kind} eq 'entry' && $r->{li}{defines};
    }
    return \%n;
}

# U before D before X, then by number; the ids of another chain's pointer line (`<sid8>:D-1`) last.
my %KIND_ORD = (U => 1, D => 2, X => 3);
sub _ord {
    my ($p, $k, $n) = $_[0] =~ /\A((?:[0-9a-f]{8}:)?)([UDX])-([0-9]+)\z/ or return 0;
    return (length $p ? 1e7 : 0) + $KIND_ORD{$k} * 1e6 + $n;
}

sub carry {
    my ($draft, $res, %o) = @_;
    return $draft unless $res && (@{ $res->{carry} || [] } || @{ $res->{keep} || [] });
    my @lines = split /\n/, $draft, -1;
    # words first: they are added to lines of the draft, found by their text
    my %add;
    push @{ $add{ $_->[0] } }, $_->[2] for @{ $res->{keep} || [] };
    for my $l (@lines) {
        my $w = delete $add{$l} or next;
        $l =~ s/\s+\z//;
        $l .= " \x{2014} words kept: $_" for @$w;
    }
    my $final_nl = @lines && $lines[-1] eq '' ? 1 : 0;
    pop @lines if $final_nl;
    for my $sec (grep { defined && length } $o{user}, $o{decisions}) {
        my @add = map { $_->[0] } grep { ($_->[1] // '') eq $sec } @{ $res->{carry} };
        next unless @add;
        _insert(\@lines, $sec, \@add, \%o);
    }
    return join("\n", @lines) . ($final_nl ? "\n" : '');
}

sub _heading_at {
    my ($l, $o) = @_;
    my $hs = heading_sec($l, $o->{sections}, [ grep { defined } @{$o}{qw(user approvals decisions)} ]);
    return undef unless defined $hs;
    my $secs = $o->{sections} || [];
    for my $i (0 .. $#$secs) { return $i if length $hs && $secs->[$i] eq $hs }
    return -1;
}

sub _insert {
    my ($lines, $sec, $add, $o) = @_;
    my $secs = $o->{sections} || [];
    my ($want) = grep { $secs->[$_] eq $sec } 0 .. $#$secs;
    my ($start, $end);
    for my $i (0 .. $#$lines) {
        my $h = _heading_at($lines->[$i], $o);
        next unless defined $h;
        if (defined $start) { $end = $i; last }
        $start = $i if $h == ($want // -2);
    }
    if (!defined $start) {
        # The section is missing: it goes before the first later section, else before end_re's line,
        # else at the end.
        my $at;
        for my $i (0 .. $#$lines) {
            my $h = _heading_at($lines->[$i], $o);
            if (defined $h && defined $want && $h > $want) { $at = $i; last }
        }
        if (!defined $at && $o->{end_re}) { for my $i (0 .. $#$lines) { if ($lines->[$i] =~ $o->{end_re}) { $at = $i; last } } }
        $at //= scalar @$lines;
        splice @$lines, $at, 0, $sec, @$add;
        return;
    }
    $end //= do {
        my $e = scalar @$lines;
        if ($o->{end_re}) { for my $i ($start + 1 .. $#$lines) { if ($lines->[$i] =~ $o->{end_re}) { $e = $i; last } } }
        $e;
    };
    my @body = grep { $lines->[$_] =~ /\S/ } $start + 1 .. $end - 1;
    # A lone none-form (`none stated`) gives way to the carried lines.
    if (@body == 1) {
        (my $v = $lines->[ $body[0] ]) =~ s/\A\s*(?:[-*]\s+)?|\s+\z//g;
        if (grep { $v =~ $_ } @{ $o->{none_res} || [] }) {
            splice @$lines, $body[0], 1, @$add;
            return;
        }
    }
    # Each entry goes after the section's last entry of its kind, else before the first entry of a
    # later kind (U, D, X) or a Superseded line, else after the section's last line, so D- lines stay
    # before X- lines as the template orders them; a fold or pointer line goes last.
    my %rank = (U => 1, D => 2, X => 3);
    for my $l (@$add) {
        my @b = grep { $lines->[$_] =~ /\S/ } $start + 1 .. $end - 1;
        my $k = _entry_kind($l, $o);
        my $at;
        if (defined $k) {
            my ($last) = reverse grep { (_entry_kind($lines->[$_], $o) // '') eq $k } @b;
            if (defined $last) { $at = $last + 1 }
            else {
                ($at) = grep { my $x = _entry_kind($lines->[$_], $o);
                               (defined $x && $rank{$x} > $rank{$k}) || (_line_ids($lines->[$_], $o)->{kind} // '') eq 'superseded' } @b;
            }
        }
        $at //= @b ? $b[-1] + 1 : $start + 1;
        splice @$lines, $at, 0, $l;
        $end++;
    }
}

# The kind letter of an entry line (`- D-2: …` -> D), else undef (a fold, Superseded or other line).
sub _entry_kind {
    my ($l, $o) = @_;
    my $li = _line_ids($l, $o);
    return undef unless ($li->{kind} // '') eq 'entry' && defined $li->{first};
    return substr($li->{first}, 0, 1);
}

# The frontmatter value a summary copy records: `<n> lines (U-3, D-2); sha256 <summary sha>`.
sub copy_note {
    my ($res, $sha) = @_;
    my $n = scalar @{ $res->{carry} || [] };
    return sprintf('%d line%s (%s); sha256 %s', $n, ($n == 1 ? '' : 's'), join(', ', @{ $res->{ids} }), $sha);
}

1;
