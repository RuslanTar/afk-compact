package ledgermerge;
# lib/ledgermerge.pm: the ledger of a handoff (0.1.29). The draft holds only what is new or changed;
# merge() puts the rest of the own chain's previous file back, and verify() reads the written text
# against that file with a reader of its own. Pure text functions, no I/O (skills::core passes the
# spec's literals, as for ledger.pm). A saved summary copy keeps ledger.pm's check and carry.
#
# An item is a line led by ids, a `Superseded:` line or a pointer line without ids, with every line
# that belongs to it: the indented lines under it and unmarked text right behind it.
#
# One question, one rule, by the form of the whole line, never by a word somewhere in it:
#   - What replaces a base line? The same item written out: its id at the start and the template's
#     form of its kind behind it (U-: quoted words, or ask and quoted words; D-, X-: a `— because`,
#     or rejected or refuted, a text and a dash). Written out under several ids it is that item under
#     each of them, one line an id. A quoted text of the user that the new U- line lacks is added to
#     it (`words kept:`).
#   - Any other line with that one id is a remark on it: the old text goes behind the remark
#     (`words kept:`, for D- and X- `earlier text:`).
#   - Any other line with several ids is a note. It replaces nothing: each item comes back, and an ask
#     still open takes a status of the template from it (`status done; was: open`). A note of the base
#     stays until the draft itself writes a new line for each of its ids, or ends it; then it is named
#     by its number. A line that publish puts back, or that the draft only repeats, changes nothing.
#   - What ends an item? A `Superseded: <id> by <id>` at the start of a line or a clause, outside
#     quotes, code and fences. A D- or X- item it names leaves and is named (retired); a U- item stays
#     beside it. The mark itself stays: only a mark that names the same ids stands for it, and an
#     entry that leaves hands its mark over as a line of its own.
#   - An approval (any line of Approvals; elsewhere a U- line in the form of one) is no other item's
#     line and is never put back: one the draft leaves out is named.
#   - What the lint would refuse (o{bad}) is never put back and never gone in silence: where the old
#     text would stand, a note says that it is withheld and which line of which file has it. Publish
#     refuses once for it, then names it as lost. No note for an item that a mark of the draft ends
#     (retired; for D- and X- any mark), nor for a quoted text when the draft's line quotes a new one in
#     its place. The note keeps its id for the old item: unfold gives that line to the reuse check.
#   - Any other line of the base's ledger sections that the draft does not have is named by number.
#
#   merge(base, draft, %o) -> {text, add => [{text, sec, id, ids}…], and lists of ids: carried,
#       words, retired, dropped (usable approvals), dropped_used (other approvals), state (only an
#       ask's status or a check stamp changed; publish does not print it, so verify looks these rows
#       up); withheld [{name, n (base line)}…], renumbered [[old, new]…], changed [[id, draft line]…],
#       unnumbered [base line…]; told {"<base line> <id>" => the list that names this row's
#       id; `anew`: changed, with a text that may not be written, so not looked up}}
#   verify(base, final, merge result, %o) -> [what is missing: an id, `line <n>`, `mark of <id>`]; the
#       merge result gains lost => [{name, sec, text (the base's lines), appr}…]
#   restore(final, [lost…], %o) -> the text with those lines in it, each in its section
#   one_id(base, draft, %o) -> (base, draft, [draft line index of each line]): both with one line an id
#       for an item written out under several (a draft line that the base has too stays)
#   place(n, %o) -> `line <n> of <file>`, the words for where a base line stands
#   unfold(text, sub (file, n) -> that line or undef) -> the text with each withheld line as it was,
#       only to compare items: never for a file or a message
#   ids(text, %o) -> the ids that lead the entries of the text's ledger sections
#   ended(text, %o) -> the ids that a Superseded mark of the text ends
#   in_copy(copy, base, draft, %o) -> the U- ids of a later summary copy that neither file covers
#   o: ledger_opts of skills::core, bad => sub (text) -> true when the lint would refuse the text,
#      from => {file, at (the lines before the base's text in it)}
use strict;
use warnings;
use utf8;
use idrange ();
use ledger ();

my $ID = qr/\b([UDX])-0*([0-9]+)\b/;
my $RANGE = idrange::re(kinds => 'UDX');
my $SEP = qr/(?:\s|,|\/|&|\+|\b(?:and|or|to|through)\b|\x{2013})/;
my $QUOTED = qr/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}|\x{201e}[^\x{201c}\x{201d}]*[\x{201c}\x{201d}]|\x{ab}[^\x{bb}]*\x{bb}/;
my $OPEN = qr/["\x{201c}\x{201e}\x{ab}]/;   # what a quoted text starts with
my $CHAR = qr/[^"\x{201c}\x{201e}\x{ab}]/;
my $DASH = qr/\s+(?:\x{2014}|\x{2013}|-{1,2})\s+/;
my $STAMPED = qr/(?:\s*\([^()\n]*\))?/;
my $KEPT = qr/\s+\x{2014}\s+(?:words kept|earlier text):\s+/;
# The pointer lines the plugin's texts have asked for, whole lines (ids at the start make an item).
my $POINTER = qr/\A(?:$CHAR*\bsettled; full text in $CHAR+|[0-9]+ more ledger lines in \S+)\z/;
# A row of a summary copy that only refers to the handoff.
my $SAME = qr/\A(?:unchanged|carried)(?:\s*[;,.:]\s*(?:full text in|see)\s$CHAR*)?\.?\z/i;
my %RANK = (U => 1, D => 2, X => 3);

sub _ids_in {
    my ($s) = @_;
    my @i;
    push @i, idrange::ids(substr($s, $-[0], $+[0] - $-[0]), kinds => 'UDX', max => 2000) while $s =~ /$RANGE/g;
    $s =~ s/$RANGE//g;
    push @i, "$1-" . ($2 + 0) while $s =~ /$ID/g;
    return @i;
}

# The ids (or ranges) a text starts with: ([tokens], the text behind them, loose). Two or more ids with
# no separator or end behind them (`U-4 and U-20 are about branches`) are loose: only mentioned.
sub _lead {
    my ($t) = @_;
    my @k;
    my $end = 0;
    while ($t =~ /\G$SEP*($RANGE|[UDX]-[0-9]+\b)/gc) { push @k, $1; $end = pos $t }
    return ([], $t) unless @k;
    my $rest = substr $t, $end;
    my $loose = @k > 1 && $rest !~ /\A\s*(?:\z|$OPEN|[:.;|(\x{2014}\x{2013}\x{b7}-])/ ? 1 : 0;
    $rest =~ s/\A\s*(?:[:.)|]|\x{2014}|\x{2013}|-)?\s*//;
    for my $x (@k) { $x =~ s/-0+(?=[0-9])/-/ unless $x =~ /$RANGE/ }
    return (\@k, $rest, $loose);
}

# The marks of a text outside quoted words and code: [{old => [ids before by], first => [the ids the
# mark starts with], to => [ids after by], text, row}…]. A mark starts the line or a clause, so `not
# superseded: …` is none; one inside a line needs its colon, an id after `by` and nothing behind it.
# row: the entry's ids, so `status superseded by U-20` on U-4's own row is a mark of U-4 (row => 1).
sub _marks {
    my ($t, $row) = @_;
    (my $u = $t) =~ s/$QUOTED|`[^`]*`/ /g;
    my $to = qr/(?:$SEP*(?:$RANGE|[UDX]-[0-9]+\b))+/;
    my @m;
    my $put = sub {
        my ($head, $ids, $st) = @_;
        my ($k) = _lead("$head:");
        push @m, { old => [ _ids_in($head) ], first => [ map { _ids_in($_) } @$k ], to => [ _ids_in($ids) ],
                   text => "- Superseded: $head by " . (length $ids ? $ids : 'a later line') . $st };
    };
    my $at = 0;
    if ($u =~ /\A[\s*_>+-]*superseded:?[*_]*\s*(?=[UDX]-[0-9])(?<h>[^;]*?)\s+by\b\s*(?<to>(?:$to)?)(?<st>$STAMPED)/i) {
        $at = $+[0];
        $put->($+{h}, $+{to}, $+{st});
    }
    pos($u) = $at;
    while ($u =~ /[;.,(|\x{b7}\x{2014}\x{2013}]\s*[*_]*superseded:[*_]*\s*(?=[UDX]-[0-9])(?<h>[^;]*?)\s+by\s+(?<to>$to)(?<st>$STAMPED)(?=\s*(?:\z|[;.,)|\x{b7}\x{2014}\x{2013}\[]))/gi) {
        $put->($+{h}, $+{to}, $+{st});
    }
    if (@{ $row || [] }) {
        (my $v = $u) =~ s/\A\s*(?:[-*+]\s+)?[*_]*(?:$SEP*(?:$RANGE|[UDX]-[0-9]+\b))+[*_]*\s*[:.)]?/;/;
        while ($v =~ /(?:[;,(|\x{b7}\x{2014}\x{2013}]|\s-)\s*(?:status\s+)?superseded\s+by\s+(?<to>$to)(?<st>$STAMPED)/gi) {
            push @m, { row => 1, old => [@$row], first => [@$row], to => [ _ids_in($+{to}) ], text => '- Superseded: ' . join(', ', @$row) . " by $+{to}$+{st}" };
        }
    }
    return \@m;
}

# The section a line of the text is in, per line: [{sec, line}…], undef for a heading line.
sub _sections {
    my ($text, $o) = @_;
    my $sec = '';
    return [ map {
        my $h = ledger::heading_sec($_, $o->{sections}, [ grep { defined } @{$o}{qw(user approvals decisions)} ]);
        $sec = $h if defined $h;
        { sec => $sec, line => $_, head => (defined $h ? 1 : 0) };
    } split /\n/, $text // '', -1 ];
}

# _items(text, \%o, draft => 1) -> ([item…], [index of each other nonblank ledger-section line]).
# item: {n, end (its first and last line index), sec, kind (entry, mark, pointer), toks, ids, loose,
# one (it is led by one id), named (every id it is about), rest (behind the ids, on one line), text (its lines), flat (them on one
# line), key (equal items have one), norm (without the id), full (the item written out), appr, marks, tag}
# In a draft the lines of a closed code fence are no items and no marks (an example holds nothing).
sub _items {
    my ($text, $o, %w) = @_;
    my $rows = _sections($text, $o);
    my %led = map { $_ => 1 } grep { defined && length } @{$o}{qw(user approvals decisions)};
    my %fenced;
    if ($w{draft}) {
        my $open;
        for my $i (0 .. $#$rows) {
            next unless $rows->[$i]{line} =~ /\A\s*(?:```|~~~)/;
            if (defined $open) { @fenced{ $open .. $i } = (1) x ($i - $open + 1); undef $open } else { $open = $i }
        }
    }
    my (@items, @other, $cur, $blank);
    for my $i (0 .. $#$rows) {
        my ($r, $l) = ($rows->[$i], $rows->[$i]{line});
        if ($r->{head} || !$led{ $r->{sec} } || $fenced{$i}) { undef $cur; next }
        if ($l !~ /\S/) { $blank = 1; next }
        my $it = _item($l, $o);
        if ($it) {
            @{$it}{qw(n end sec)} = ($i, $i, $r->{sec});
            push @items, $it;
            $cur = $it;
        } elsif ($cur) {
            my ($in) = $l =~ /\A([ \t]*)/;
            if (length $in > $cur->{in} || (!$blank && $l !~ /\A\s*(?:[-*+|<\x{27ea}]|[0-9]+[.)]\s|```|~~~)/)) { $cur->{end} = $i }
            else { undef $cur; push @other, $i }
        } else { push @other, $i }
        $blank = 0;
    }
    for my $it (@items) {
        my @l = map { $_->{line} } @$rows[ $it->{n} .. $it->{end} ];
        $it->{text} = join "\n", @l;
        my $more = join ' ', @l[ 1 .. $#l ];
        ($it->{flat} = "$l[0] $more") =~ s/\s+/ /g;
        ($it->{rest} = "$it->{rest} $more") =~ s/\s+/ /g;
        s/ \z// for @{$it}{qw(flat rest)};
        # check stamps and tags are no text (ledger::_text); ids stay in the key
        $it->{norm} = lc ledger::_text("- U-0: $it->{rest}", $o);
        $it->{key} = join '|', $it->{kind}, join(',', @{ $it->{toks} }), $it->{norm};
        $it->{full} = $it->{kind} eq 'entry' && _full($it->{toks}[0], $it->{rest});
        $it->{named} = [ map { _ids_in($_) } @{ $it->{toks} } ];
        # `U-2: done \x{b7} U-3: done` is a line of several ids too
        if (!$it->{full} && $it->{rest} =~ /[;|\x{b7}]\s*[UDX]-[0-9]+\s*:/) {
            $it->{one} = 0;
            push @{ $it->{named} }, map { _ids_in($_) } map { @{ (_lead($_))[0] } } _clauses($it->{rest});
        }
        $it->{appr} = $it->{kind} eq 'entry' && ($it->{sec} eq ($o->{approvals} // '') || _approval($it)) ? 1 : 0;
        $it->{marks} = _marks($it->{flat}, $it->{kind} eq 'entry' ? $it->{ids} : undef);
        $it->{tag} = $o->{tag_re} && $it->{flat} =~ /($o->{tag_re})/ ? $1 : undef;
    }
    return (\@items, \@other);
}

# An item written out: its text has the template's form of its kind.
sub _full {
    my ($id, $rest) = @_;
    $rest =~ s/\A\(struck\)\s*//;
    return $rest =~ /\A(?:ask\b$CHAR*)?$QUOTED/ ? 1 : 0 if $id =~ /\AU-/;
    $rest =~ s/$QUOTED/"/g;
    return $rest =~ /\S(?:$DASH)because\b/i || ($id =~ /\AX-/ && $rest =~ /\A(?:rejected|refuted)\s+\S.*?$DASH\S/i) ? 1 : 0;
}

# A U- line outside Approvals that reads as one: it starts with `approval` (the approval lint's
# reading) or with `approved` and the quoted words, or it names an action and its targets.
sub _approval {
    my ($it) = @_;
    return 0 unless $it->{toks}[0] =~ /\AU-/;
    return 1 if $it->{rest} =~ /\A(?:\(struck\)\s*)?(?:(?!\w)$CHAR)*(?:approval\b|approved\b(?:(?!\w)$CHAR)*$OPEN)/i;
    return $it->{rest} =~ s/$QUOTED/ /gr =~ /${DASH}action\s.*\x{b7}\s*targets\s/i ? 1 : 0;
}

# `done \x{b7} U-3: done` -> (done, U-3: done)
sub _clauses { return split /\s*[;|\x{b7}]\s*(?=[UDX]-[0-9]+\s*:)/, $_[0] }

# An item written out under several ids (`D-6, D-8: <choice> \x{2014} because \x{2026}`), as one line an id; ()
# for any other line. An id range stays: the lint has the draft's written as its ids.
sub _each {
    my ($it) = @_;
    return () if $it->{kind} ne 'entry' || $it->{one} || !$it->{full} || $it->{loose} || $it->{appr} || @{ $it->{toks} } != @{ $it->{ids} };
    my ($l, @more) = split /\n/, $it->{text};
    my ($in) = $l =~ /\A([ \t]*)/;
    my (undef, $rest) = _lead(ledger::norm_line($l) =~ s/\A\s*(?:[-*+]\s+)?//r);
    return map { [ $_, join "\n", "$in- $_: $rest", @more ] } @{ $it->{ids} };
}

# _split(text, {keys of items that stay}, \%o, draft => 1) -> (the text with those lines, [the index of
# the line each of its lines comes from])
sub _split {
    my ($text, $stay, $o, @w) = @_;
    my ($it) = _items($text, $o, @w);
    my %e = map { my @e = $stay->{ $_->{key} } ? () : _each($_); @e ? ($_->{n} => [ $_->{end}, map { $_->[1] } @e ]) : () } @$it;
    my @l = split /\n/, $text, -1;
    my (@new, @from);
    for (my $i = 0; $i < @l; $i++) {
        my ($end, @x) = $e{$i} ? @{ $e{$i} } : ($i, $l[$i]);
        @x = map { length $_ ? split(/\n/, $_) : $_ } @x;
        push @new, @x;
        push @from, ($i) x @x;
        $i = $end;
    }
    return (join("\n", @new), \@from);
}

sub _keys { return { map { $_->{key} => 1 } grep { !$_->{appr} } @{ $_[0] } } }

sub one_id {
    my ($base, $draft, %o) = @_;
    my ($bi) = _items($base // '', \%o);
    my ($d, $from) = _split($draft, _keys($bi), \%o, draft => 1);
    return (defined $base ? (_split($base, {}, \%o))[0] : undef, $d, $from);
}

sub place { my ($n, %o) = @_; my $f = $o{from} || {}; return 'line ' . ($n + ($f->{at} // 0)) . ' of ' . ($f->{file} // 'the previous handoff') }

# What stands for a text that may not be written.
sub _held { my ($n, $o) = @_; return 'withheld: a secret or a private path is in it; the old text is ' . place($n, %$o) }
sub unfold {
    my ($text, $line) = @_;
    return $text unless defined $text;
    return join "\n", map { /\bwithheld: .*; the old text is line ([0-9]+) of (\S+)\s*\z/ ? $line->($2, $1) // $_ : $_ } split /\n/, $text, -1;
}
sub _held_line { my ($toks, $n, $o) = @_; return '- ' . (@$toks ? join(', ', @$toks) . ': ' : '') . _held($n, $o) }

sub _item {
    my ($l, $o) = @_;
    my ($in) = $l =~ /\A([ \t]*)/;
    my $t = ledger::norm_line($l);
    $t =~ s/\A\s*(?:[-*+]\s+)?//;
    my %it = (in => length $in, toks => [], ids => [], rest => $t);
    if ($t =~ /\A[*_]*superseded:?[*_]*\s*[UDX]-[0-9]/i) { return { %it, kind => 'mark' } }
    my ($k, $rest, $loose) = _lead($t);
    if (!@$k) {
        (my $p = $t) =~ s/\s*$o->{tag_re}//g if $o->{tag_re};
        return ($p // $t) =~ s/\s+\z//r =~ $POINTER ? { %it, kind => 'pointer' } : undef;
    }
    my @ids = grep { !/$RANGE/ } @$k;
    return { %it, kind => 'entry', toks => $k, ids => \@ids, rest => $rest, loose => $loose, one => (@$k == 1 && @ids == 1 ? 1 : 0) };
}

# ---- what a new line of an item must still hold of the old one

sub _fold { return lc($_[0]) =~ tr/\x{201c}\x{201d}\x{201e}\x{ab}\x{bb}/"""""/r =~ s/\s+/ /gr }

# The parts of an entry's text: what it says itself, then each text kept from before.
sub _parts {
    my ($it, $o) = @_;
    my $t = $it->{ids}[0] =~ /\AU-/ ? ledger::_text("- U-0: $it->{rest}", $o) : $o->{tag_re} ? $it->{rest} =~ s/\s*$o->{tag_re}//gr : $it->{rest};
    return split /$KEPT/, $t;
}

# A part without an ask's status.
sub _core { my ($p) = @_; return $p =~ /\Aask\b/ ? $p =~ s/((?:$CHAR|$QUOTED)*?)$DASH(?=status\b).*\z/$1/sr : $p }

# The clause of a text that holds a quoted text.
sub _clause {
    my ($t, $q) = @_;
    my $brk = qr/\s*[;\x{b7}]\s+|$DASH/;
    while ($t =~ /\G(?:$brk)?((?:$QUOTED|(?!$brk).)+)/gcs) { my $c = $1; return $c if index($c, $q) >= 0 }
    return $q;
}

# What the lines @$new of the draft lack of a base entry: its whole text when none of them writes the
# item out ($full), and each quoted text of a U- entry. -> ([texts], how many may not be written)
sub _missing {
    my ($b, $new, $full, $o) = @_;
    my $user = $b->{ids}[0] =~ /\AU-/;
    my $have = join "\n", map { _fold($_->{rest}) } @$new;
    my @p = _parts($b, $o);
    my (@out, $hid);
    # the first of the texts that may be written: a quoted text with its clause, else alone
    my $put = sub {
        my ($t) = grep { !($o->{bad} && $o->{bad}->($_)) } @_;
        if (defined $t) { push @out, $t; $have .= "\n" . _fold($t) } else { $hid++ }
    };
    for my $n (0 .. $#p) {
        my $c = _core($p[$n]) =~ s/\Aask\s+(?=$OPEN)//r;
        # an old remark goes when a newer one takes its place
        $put->($c) if !$full && ($n || @p == 1 || _full($b->{ids}[0], $p[$n])) && $c =~ /\S/ && index($have, _fold($c)) < 0;
        next unless $user;
        my $first = 1;
        while ($p[$n] =~ /($QUOTED)/g) {
            my ($q, $at) = ($1, $-[0]);
            if ($q !~ /\A.\s*.\z/ && index($have, _fold($q)) < 0) {
                my $i = $first ? index($c, $q) : -1;
                $put->($i >= 0 ? substr($c, $i) : (), _clause($p[$n], $q), $q);
            }
            $first = 0;
        }
    }
    return (\@out, $hid // 0);
}

sub ids {
    my ($text, %o) = @_;
    my ($it) = _items($text, \%o);
    my %s;
    return [ grep { !$s{$_}++ } map { @{ $_->{ids} } } grep { $_->{kind} eq 'entry' && !$_->{appr} && !$_->{loose} } @$it ];
}

sub _has { my ($set, $want) = @_; my %s = map { $_ => 1 } @$set; return !grep { !$s{$_} } @$want }

sub _holds_mark {
    my ($marks, $m) = @_;
    return scalar grep { _has($_->{old}, $m->{old}) && _has($_->{to}, $m->{to}) } @$marks;
}

sub merge {
    my ($base, $draft, %o) = @_;
    my %r = map { $_ => [] } qw(add carried words retired withheld dropped dropped_used renumbered changed state unnumbered);
    $r{text} = $draft;
    return \%r unless defined $base && $base =~ /\S/;
    my ($bi, $bo) = _items($base, \%o);
    my %bkey = %{ _keys($bi) };
    # $dn: the draft's line of each line of its text with one line an id
    ($draft, my $dn) = _split($draft, \%bkey, \%o, draft => 1);
    my ($di, $do) = _items($draft, \%o, draft => 1);
    my @bl = split /\n/, $base;
    my @dl = split /\n/, $draft;
    my $bad = $o{bad} || sub { 0 };
    $r{told} = {};
    my $bsec = _sections($base, \%o);
    # new: the draft's lines of one id; remark: the ask status a line of several ids gives each
    my (%dkey, %dnorm, %new, %remark, %appr, @marks);
    for my $d (@$di) {
        push @marks, @{ $d->{marks} };
        if ($d->{appr}) { $appr{$_} //= $d for @{ $d->{ids} }; next }
        $dkey{ $d->{key} } //= $d;
        next if $d->{kind} ne 'entry' || $d->{loose} || $bkey{ $d->{key} };
        if ($d->{full}) {
            next unless $d->{one};
            $dnorm{ $d->{norm} } //= $d;
            push @{ $new{ $d->{ids}[0] } }, $d;
            next;
        }
        if ($d->{one}) { push @{ $new{ $d->{ids}[0] } }, $d; next }
        my @c = _clauses($d->{rest});
        for my $c ([ $d->{toks}, $c[0] // '' ], map { [ (_lead($_))[0, 1] ] } @c[ 1 .. $#c ]) {
            next unless $c->[1] =~ /\A(?:status\s+)?((?:partly|done|superseded)\b.*)/;
            my $st = $1;
            $remark{$_} //= $st for map { _ids_in($_) } @{ $c->[0] };
        }
    }
    # a mark can also stand in a line without an id (`- Status changes: …; Superseded: U-1 by U-7`)
    push @marks, map { @{ _marks($dl[$_]) } } @$do;
    my %ended = map { $_ => 1 } map { @{ $_->{first} } } grep { !$_->{row} } @marks;
    my @was = map { @{ $_->{marks} } } @$bi;
    my %was = map { $_ => 1 } map { @{ $_->{old} } } @was;
    my %by;
    for my $m (@marks, @was) { $by{$_} //= join ', ', @{ $m->{to} } for grep { @{ $m->{to} } } @{ $m->{first} } }
    # a mark line of the base comes back itself (or the draft has it), so no entry hands over the same
    my @drawn = @marks;
    push @marks, map { @{ $_->{marks} } } grep { $_->{kind} eq 'mark' } @$bi;
    my (%edit, %once);
    my $say = sub { my ($k, @i) = @_; push @{ $r{$k} }, grep { !$once{"$k $_"}++ } @i };
    # the same for an old text that does not come back as it was
    my $tell = sub { my ($b, $k, @i) = @_; $r{told}{ $b->{n} + 1 . " $_" } = $k for @i; $say->($k, @i) if $r{$k} && $k !~ /\A(?:withheld|changed|renumbered)\z/ };
    my $hold = sub {
        my ($b, @i) = @_;
        # what a mark ends needs no note; an older mark ends no U- item (it stays beside the mark)
        if (!grep { !$ended{$_} && ($_ =~ /\AU-/ || !$was{$_}) } @i) { $tell->($b, 'retired', @i); return 0 }
        $tell->($b, 'withheld', @i, 'line ' . ($b->{n} + 1));
        push @{ $r{withheld} }, map { { name => $_, n => $b->{n} + 1 } } @i;
        return 1;
    };
    my $add = sub {
        my ($t, $sec, $b, $ids) = @_;
        $ids //= $b->{ids};
        my @name = @$ids ? @$ids : 'line ' . ($b->{n} + 1);
        if (!$bad->($t)) { $say->('carried', @name) }
        else {
            # `U-7: done \x{b7} U-8: \x{2026}` starts with one of its ids
            my %in = map { $_ => 1 } map { _ids_in($_) } @{ $b->{toks} };
            my @more = grep { !$in{$_}++ } @{ $b->{named} || [] };
            return unless $hold->($b, @name, @more);
            $t = _held_line([ @{ $b->{toks} }, @more ], $b->{n} + 1, \%o);
        }
        push @{ $r{add} }, { text => $t, sec => $sec, id => $name[0], ids => $ids };
    };
    my $hand_over = sub {
        my ($b, $own) = @_;
        for my $m (@{ $b->{marks} }) {
            next if !$own && _holds_mark(\@marks, $m);
            push @marks, $m;
            my $sec = $b->{sec} eq ($o{user} // '') ? $o{user} : $o{decisions};
            my $t = $m->{text};
            $t = '- Superseded: ' . join(', ', @{ $m->{old} }) . ' by ' . join(', ', @{ $m->{to} }) if $bad->($t);
            $add->($t, $sec, $b, $m->{old});
        }
    };
    # an item of the base under several ids is one item an id once the draft says anything of one of them,
    # or when it may not be put back
    my @base = map {
        my $b = $_;
        my @e = !$dkey{ $b->{key} } && (grep({ $new{$_} || $ended{$_} } @{ $b->{ids} }) || $bad->($b->{text})) ? _each($b) : ();
        @e ? map({ my ($id, $t) = @$_; +{ %$b, toks => [$id], ids => [$id], named => [$id], one => 1, text => $t,
                                          flat => $t =~ s/\s+/ /gr, key => join('|', 'entry', $id, $b->{norm}) } } @e) : $b;
    } @$bi;
    my @notes;
    for my $b (@base) {
        my @ids = @{ $b->{ids} };
        if ($b->{appr}) {
            # the draft's approval of that id is the same one when it has the same words
            my $q = ledger::_quote($b->{flat}) // '';
            my @gone = grep { !$appr{$_} || (ledger::_quote($appr{$_}{flat}) // '') ne $q } @ids;
            $say->('state', grep { $appr{$_} } @ids);
            my $use = $b->{tag} || $b->{flat} =~ /\bcontext only\b/ || ($b->{flat} =~ /\x{b7}\s*used\s+[0-9]{4}-/ && $b->{flat} !~ /\x{b7}\s*standing\b/);
            $tell->($b, $use || $ended{$_} || $was{$_} ? 'dropped_used' : 'dropped', $_) for @gone;
            $hand_over->($b) if @gone || !$dkey{ $b->{key} };
            next;
        }
        if ($b->{kind} eq 'mark') {
            my ($m) = @{ $b->{marks} };
            next if $dkey{ $b->{key} } || ($m && _holds_mark(\@drawn, $m));
            if ($m && $bad->($b->{text})) { $hand_over->($b, 1); next }
            $add->($b->{text}, $b->{sec}, $b, [ $m ? @{ $m->{old} } : _ids_in($b->{text}) ]);
            next;
        }
        if (my $d = $dkey{ $b->{key} }) {
            $say->('state', @ids) if $d->{text} ne $b->{text};   # a refreshed check stamp
            $edit{ $d->{n} }{tag} = $b->{tag} if $b->{tag} && !$d->{tag};
            next;
        }
        my $user = ($b->{toks}[0] // '') =~ /\AU-/;
        my $to = $b->{kind} eq 'pointer' ? $b->{sec} : $user ? $o{user} : $o{decisions};
        my @new = $b->{one} ? @{ $new{ $ids[0] } || [] } : ();
        # a U- line with every quoted text of the old line is the item too, wherever they stand in it
        my @q = $user ? map { _fold($_) } $b->{rest} =~ /$QUOTED/g : ();
        my ($full) = grep { my $n = $_; $n->{full} || (@q && !grep { index(_fold($n->{rest}), $_) < 0 } @q) } @new;
        my $leaves = @ids && @ids == @{ $b->{toks} } && !$full && !grep { /\AU-/ || !$ended{$_} } @ids;
        if ($leaves) { $tell->($b, 'retired', @ids); $hand_over->($b); next }
        $say->('retired', grep { $ended{$_} && !$was{$_} } @ids) if $user && !$full;
        if ($b->{kind} eq 'entry' && !$b->{one} && !$b->{full}) { push @notes, [ $b, $to ]; next }
        if (!$b->{one}) { $add->($b->{text}, $to, $b); next }
        my $id = $ids[0];
        if (!@new) {
            if (my $same = $dnorm{ $b->{norm} }) {
                push @{ $r{renumbered} }, [ $id, $same->{ids}[0] ];
                $tell->($b, 'renumbered', $id);
                $hand_over->($b);
                next;
            }
            # an ask still open whose end stands on another line gets that status, so it is not open again
            my $st = $ended{$id} || $was{$id} ? (defined $by{$id} ? "superseded by $by{$id}" : undef) : $remark{$id};
            my $t = $b->{text};
            $t =~ s/\A((?:$CHAR|$QUOTED)*?$DASH)status\s+(?=(?:open|partly)\b)/$1status $st; was: / if $b->{rest} =~ /\Aask\b/ && defined $st;
            $add->($t, $to, $b);
            next;
        }
        # the draft has a line of the item: it is the item now, and takes what it lacks of the old text
        my $d = $full // $new[0];
        $hand_over->($b);
        $edit{ $d->{n} }{tag} = $b->{tag} if $b->{tag} && !$d->{tag};
        my ($lost, $hid) = _missing($b, \@new, $full, \%o);
        my @keep = @$lost;
        # what may not be written needs no note when the item written out quotes a new text in its place
        my %q = map { $_ => 1 } @q;
        my $clean = $user && $full ? grep { !$q{$_}++ && !/\A.\s*.\z/ } map { _fold($_) } $full->{rest} =~ /$QUOTED/g : 0;
        my $anew = $hid && $hid <= $clean;
        $hid = 0 if $anew;
        $tell->($b, 'words', $id) if @keep;
        push @keep, _held($b->{n} + 1, \%o) if $hid && $hold->($b, $id);
        $tell->($b, 'anew', $id) if $anew;
        push @{ $edit{ $d->{n} }{words} }, map { ($user ? 'words kept: ' : 'earlier text: ') . $_ } @keep;
        next if @keep || $hid;   # ($hid: ended, so named as retired)
        my ($cb, $cd) = map { _fold(_core((_parts($_, \%o))[0] // '')) } $b, $d;
        if ($b->{rest} =~ /\Aask\b/ && $cb eq $cd) { $say->('state', $id); next }
        $tell->($b, 'changed', $id) unless $anew;
        push @{ $r{changed} }, [ $id, $dn->[ $d->{n} ] + 1 ] unless $once{"c $id"}++;
    }
    # a note stays while nothing changed: until the draft ends or writes anew each id it speaks of
    my %old = map { $_->{key} => 1 } @$bi;
    my %wrote = (%ended, map { $_->{ids}[0] => 1 } grep { $_->{one} && !$old{ $_->{key} } } @$di);
    for my $n (@notes) {
        my ($b, $to) = @$n;
        if (grep { !$wrote{$_} } @{ $b->{named} }) { $add->($b->{text}, $to, $b); next }
        push @{ $r{unnumbered} }, $b->{n} + 1;
        $hand_over->($b);
    }
    my %have = map { s/\s+\z//r => 1 } @dl;
    for my $i (@$bo) {
        (my $v = $bl[$i]) =~ s/\s+\z//;
        next if $have{$v} || $v =~ /\A\s*\x{27ea}/;
        $hand_over->({ marks => _marks($v), sec => $bsec->[$i]{sec}, n => $i, toks => [] });
        push @{ $r{unnumbered} }, $i + 1 unless _none($v, \%o);
    }
    @{ $r{$_} } = sort { (ledger::_ord($a) || 9e9) <=> (ledger::_ord($b) || 9e9) } @{ $r{$_} } for qw(carried words retired dropped dropped_used);
    @{ $r{withheld} } = sort { (ledger::_ord($a->{name}) || 9e9) <=> (ledger::_ord($b->{name}) || 9e9) || $a->{n} <=> $b->{n} } @{ $r{withheld} };
    $r{text} = _write($draft, $di, \%edit, $r{add}, \%o);
    return \%r;
}

# A line that only says that there is nothing.
sub _none {
    my ($v, $o) = @_;
    $v =~ s/\A\s*(?:[-*]\s+)?|\s+\z//g;
    return $v =~ /\Anone\.?\z/i || grep({ $v =~ $_ } @{ $o->{none_res} || [] }) ? 1 : 0;
}

# The draft with its edited lines and the added items: an entry goes behind the section's last entry of
# its kind (behind all its lines), else before the first entry of a later kind or mark, else to the
# end, as marks and pointers do; a lone none-form gives way; a missing section goes before the next one.
sub _write {
    my ($draft, $di, $edit, $add, $o) = @_;
    my @l = split /\n/, $draft, -1;
    my $nl = @l && $l[-1] eq '' ? 1 : 0;
    pop @l if $nl;
    my %it = map { $_->{n} => $_ } @$di;
    for my $n (keys %$edit) {
        # words go to the item's first line; behind its last one when a quote runs over the line's end
        my $at = ($l[$n] =~ tr/"//) % 2 ? $it{$n}{end} : $n;
        $l[$at] =~ s/\s+\z//;
        $l[$at] .= " \x{2014} $_" for @{ $edit->{$n}{words} || [] };
        $l[$at] .= " $edit->{$n}{tag}" if $edit->{$n}{tag};
    }
    my $rows = _sections(join("\n", @l), $o);
    my $secs = $o->{sections} || [];
    my (%before, %drop, %new);
    for my $sec (grep { defined && length } $o->{user}, $o->{decisions}) {
        my @a = grep { $_->{sec} eq $sec } @$add;
        next unless @a;
        my @in = grep { $rows->[$_]{sec} eq $sec } 0 .. $#$rows;
        if (!@in) {
            my ($w) = grep { $secs->[$_] eq $sec } 0 .. $#$secs;
            my %later = map { $_ => 1 } @$secs[ ($w // $#$secs) + 1 .. $#$secs ];
            my ($at) = grep { $rows->[$_]{head} && $later{ $rows->[$_]{sec} } } 0 .. $#$rows;
            push @{ $before{ $at // scalar @l } }, $sec, map { $_->{text} } @a;
            next;
        }
        my @body = grep { !$rows->[$_]{head} && $l[$_] =~ /\S/ } @in;
        my $end = 1 + (@body ? $body[-1] : $in[0]);
        $drop{ $body[0] } = 1 if @body == 1 && _none($l[ $body[0] ], $o);
        my @di = grep { $_->{sec} eq $sec } @$di;
        my %at;
        for my $x (@a) {
            my $k = substr($x->{ids}[0] // '', 0, 1);
            my $entry = _item((split /\n/, $x->{text})[0], $o);
            my $at = $end;
            if ($k ne '' && $entry && $entry->{kind} eq 'entry') {
                $at = $at{$k} //= do {
                    my ($last) = reverse grep { $_->{kind} eq 'entry' && ($_->{toks}[0] // '') =~ /\A$k/ } @di;
                    my ($next) = grep { $_->{kind} eq 'mark' || ($_->{kind} eq 'entry' && ($RANK{ substr($_->{toks}[0] // 'U', 0, 1) } // 0) > $RANK{$k}) } @di;
                    $last ? $last->{end} + 1 : $next ? $next->{n} : $end;
                };
            }
            push @{ $before{$at} }, $x->{text};
        }
    }
    my @out;
    for my $i (0 .. @l) {
        push @out, @{ $before{$i} || [] };
        push @out, $l[$i] if $i < @l && !$drop{$i};
    }
    return join("\n", @out) . ($nl ? "\n" : '');
}

# verify: the written text against the base, with patterns of its own, so a fault in the reading above
# cannot pass both. A row of the base is a line led by ids, with its lines. In this order:
#   - it stands in the final text line for line, or publish names its number;
#   - each of its ids: the rows of that id in the final text hold its text, clause by clause, a status
#     aside. No quotation mark is read for this, so a row that says all of it always passes;
#   - else a list that publish prints names this id of this row (another row of the id is not
#     excused by it), or of an ask only what stands behind its status changed; what is withheld has its
#     note in a row of that id; and of a U- row every quoted text stands somewhere
#     (the text between a first and a second mark, a third and a fourth, whatever it is: a mark is
#     never skipped, so what lies between two quoted texts is not taken for one).
# An id that a mark of the base ends still has a mark, and an approval has a line under its id in the
# final Approvals, stands elsewhere line for line, or is named.
sub verify {
    my ($base, $final, $r, %o) = @_;
    my $told = $r->{told} || {};
    my %noted = map { $_ => 1 } @{ $r->{unnumbered} || [] };
    my $name = sub { lc($_[0] // '') =~ s/[^a-z]+/ /gr =~ s/\A | \z//gr };
    my %want = map { $name->($o{$_}) => $_ } grep { defined $o{$_} } qw(user decisions approvals);
    my $row = qr/\A(?:[0-9]{1,3}[.)])?[^\w"\x{201c}\x{201e}\x{ab}]*(?=[UDX]-[0-9])/;
    # rows: {n (of the first line), ids, in (user, decisions, approvals), lines, raw}
    my $pick = sub {
        my ($n, $on, $blank, @x) = (0, '', 0);
        for my $l (split /\n/, $_[0]) {
            $n++;
            if ($l =~ /\A(#{1,4})\s/) {
                my $h = $name->($l);
                my ($hit) = grep { index($h, $_) == 0 } keys %want;
                $on = $hit ? $want{$hit} : '' if $hit || length $1 == 2;
                push @x, undef;
                next;
            }
            if ($l !~ /\S/) { $blank = 1; next }
            next unless $on;
            my $t = $l =~ s/\A\s+|\s+\z//gr;
            my @id;
            if ($t =~ /$row/g) { push @id, "$1-" . ($2 + 0) while $t =~ /\G(?:\s|[,\/&+]|(?:and|or)\b)*([UDX])-([0-9]+)\b[*_)\]]*/gc }
            if (!@id && $x[-1] && ($l =~ /\A\s/ || (!$blank && $t !~ /\A(?:[-*+|<\x{27ea}]|[0-9]+[.)]\s|```|~~~)/))) { push @{ $x[-1]{lines} }, $t; push @{ $x[-1]{raw} }, $l }
            else { push @x, { n => $n, ids => \@id, in => $on, lines => [$t], raw => [$l] } }
            $blank = 0;
        }
        return grep { defined } @x;
    };
    my $bare = sub {
        my $t = lc($_[0]) =~ tr/\x{201c}\x{201d}\x{201e}\x{ab}\x{bb}/"""""/r =~ s/\s+/ /gr;
        $t =~ s/\s*\[(?:verified|from) [^\]]*\]//g;
        $t =~ s/\s*\(?\b(?:checked|verified) [0-9]{4}-[0-9-]+(?:[ t][0-9:]+)?(?: ?(?:z|[+-][0-9:]+))?\)?//g;
        return $t;
    };
    my @f = $pick->($final);
    my %have = map { $_ => 1 } map { @{ $_->{lines} } } @f;
    my $all = $bare->(join ' ', map { @{ $_->{lines} } } @f);
    my (%appr, %mine);
    for my $x (@f) {
        my $t = join ' ', @{ $x->{lines} };
        if ($x->{in} eq 'approvals') { $appr{$_} = 1 for @{ $x->{ids} } }
        $mine{$_} .= ' ' . $bare->($t) for @{ $x->{ids} };
    }
    # the marks of a row, line by line: [[ids before by], [ids after]…]; at the start of a line or a
    # clause, outside quoted words and code. $own: also `superseded by U-20` on the row of an id
    my $marks = sub {
        my ($x, $own) = @_;
        my @m;
        for my $l (@{ $x->{lines} }) {
            (my $t = $l) =~ s/$QUOTED|`[^`]*`/ /g;
            push @m, [ [ _ids_in($1) ], [ _ids_in($2) ] ] while $t =~ /(?:\A\W*(?:[UDX]-[0-9]+\W+)?|[;.,(|\x{b7}\x{2014}\x{2013}]\W*)superseded\W+([UDX]-[0-9][^;]*?)\s+by\s+([UDX]-[0-9][^(;.]*)/gi;
            push @m, [ [ @{ $x->{ids} } ], [ _ids_in($1) ] ] if $own && $t =~ /\bsuperseded\s+by\s+([UDX]-[0-9][^(;.]*)/i;
        }
        return @m;
    };
    my %fmark;
    for my $m (map { $marks->($_, 1) } @f) { for my $i (@{ $m->[0] }) { $fmark{"$i $_"} = 1 for @{ $m->[1] } } }
    my (%s, @lost);
    for my $x ($pick->($base)) {
        my $t = join ' ', @{ $x->{lines} };
        next if $t =~ /\A\x{27ea}/ || $t =~ /\A(?:[-*]\s+)?none(?: stated)?\W*\z/i;
        my $gone = sub { my ($what, $text) = @_; push @lost, { name => $what, n => $x->{n}, sec => $o{ $x->{in} }, text => $text // join("\n", @{ $x->{raw} }), appr => ($x->{in} eq 'approvals' ? 1 : 0) } unless $s{"$x->{n} $what"}++ };
        next unless grep { !$have{$_} } @{ $x->{lines} };
        if ($x->{in} eq 'approvals') { for my $i (@{ $x->{ids} }) { $gone->($i) unless $appr{$i} || $told->{"$x->{n} $i"} } next }
        my @m = $marks->($x);
        for my $m (@m) { my ($to) = @{ $m->[1] }; for my $i (grep { !$fmark{"$_ $to"} } @{ $m->[0] }) { $gone->("mark of $i", "- Superseded: $i by $to") } }
        next if $noted{ $x->{n} };
        if (!@{ $x->{ids} }) { $gone->("line $x->{n}") unless @m || ($told->{"$x->{n} line $x->{n}"} && index($all, lc place($x->{n}, %o)) >= 0); next }
        my $body = $bare->($t) =~ s/\A.*?[udx]-[0-9]+[^\w"]*(?:(?:and |or )?[udx]-[0-9]+[^\w"]*)*//r;
        # its clauses; those of an ask before its status are the ask
        my @say = grep { /\w/ } map { s/\A\s+|\s+\z//gr } split /;|\||\x{b7}|\s(?:\x{2014}|\x{2013}|--?)(?=\s)/, $body;
        my ($st) = grep { $say[$_] =~ /\Astatus\b/ } 0 .. $#say;
        my @ask = $body =~ /\Aask\b/ && defined $st ? @say[ 0 .. $st - 1 ] : ();
        splice @say, $st, 1 if defined $st;
        my @q = split /"/, $body, -1;
        for my $i (@{ $x->{ids} }) {
            my $mine = $mine{$i} // '';
            next if length $mine && !grep { index($mine, $_) < 0 } @say;
            my $how = $told->{"$x->{n} $i"} // $told->{"$x->{n} line $x->{n}"} // '';
            if ($how eq 'withheld') { $gone->($i) if index($mine, lc place($x->{n}, %o)) < 0; next }
            if ($how eq '' && !(@ask && !grep { index($mine, $_) < 0 } @ask)) { $gone->($i); next }
            next if $i !~ /\AU-/ || $how =~ /\A(?:dropped|retired|anew)/;
            $gone->($i) if grep { $_ % 2 && $_ < $#q && $q[$_] =~ /\w/ && index($all, $q[$_]) < 0 } 0 .. $#q;
        }
    }
    $r->{lost} = \@lost;
    return [ map { $_->{name} } @lost ];
}

# restore: the lines verify missed, as the base has them, behind the rows of their kind; for one that
# may not be written, the note.
sub restore {
    my ($final, $lost, %o) = @_;
    my ($it) = _items($final, \%o, draft => 1);
    my %s;
    my @add = map {
        my $t = $o{bad} && $o{bad}->($_->{text}) ? _held_line([ _ids_in($_->{name}) ], $_->{n}, \%o) : $_->{text};
        $s{$t}++ ? () : { text => $t, sec => $_->{sec}, ids => [ _ids_in($_->{name}) ] };
    } @$lost;
    return _write($final, $it, {}, \@add, \%o);
}

sub ended {
    my ($text, %o) = @_;
    my ($it, $other) = _items($text // '', \%o, draft => 1);
    my @l = split /\n/, $text // '';
    my %s;
    return [ grep { !$s{$_}++ } map { @{ $_->{first} } } map({ @{ $_->{marks} } } @$it), map { @{ _marks($l[$_]) } } @$other ];
}

# in_copy: what the session's newest summary copy says and neither file covers. Nothing is taken from
# a summary by code (its rows are a model's, in any form, permissions among them): the ids are named
# and the model writes what still binds. A row is covered when a row of the base or the draft holds
# every word it quotes (so a shortened quote is no news, an extended one is), when the draft writes
# its id, or when it only says that it is done.
sub in_copy {
    my ($copy, $base, $draft, %o) = @_;
    my ($ci) = _items($copy, \%o);
    my ($bi) = _items($base // '', \%o);
    my ($di) = _items($draft, \%o, draft => 1);
    my (%b, %d, %m, @have);
    for my $x (@$bi, @$di) { $m{$_} = 1 for map { @{ $_->{old} } } @{ $x->{marks} } }
    for my $p ([ $bi, \%b ], [ $di, \%d ]) {
        for my $x (grep { $_->{kind} eq 'entry' } @{ $p->[0] }) {
            $p->[1]{$_} //= $x for @{ $x->{ids} };
            push @have, ledger::_words($x->{flat});
        }
    }
    my $covered = sub {
        my ($c) = @_;
        my @w = keys %{ ledger::_identity($c->{rest}) };
        return @w && grep { my $h = $_; !grep { !$h->{$_} } @w } @have;
    };
    my (@out, %s);
    my $say = sub { my ($i, $why) = @_; push @out, $i . ($why ? " ($why)" : '') unless $s{$i}++ };
    for my $c (@$ci) {
        $say->($_, 'superseded there') for grep { /\AU-/ && !$m{$_} && ($b{$_} || $d{$_}) } map { @{ $_->{old} } } @{ $c->{marks} };
        next if $c->{kind} ne 'entry' || $c->{rest} =~ $SAME;
        (my $rest = $c->{rest}) =~ s/\A(?:ask\s+)?$QUOTED(?:\s*\([^)]*\))?//;
        my $done = $rest =~ /\A[\s\x{2014}\x{2013}\x{b7}:,-]*(?:status\s+)?(?:done|answered|superseded)\b[^;]*\z/i && $rest !~ /\b(?:open|partly|left|binds?)\b/i;
        for my $i (grep { /\AU-/ && !$m{$_} && !$s{$_} } @{ $c->{ids} }) {
            if (my $x = $d{$i}) { $say->($i, 'other words') if ledger::_different_item($c->{rest}, $x->{rest}); next }
            next if $done || $covered->($c);
            $say->($i, $c->{appr} ? 'approval' : $b{$i} ? 'other words' : '');
        }
    }
    return \@out;
}

1;
