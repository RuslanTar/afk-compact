package ledgermerge;
# lib/ledgermerge.pm: the ledger of a handoff (0.1.28). The draft holds only what is new or changed;
# merge() puts the rest of the own chain's previous file back, and verify() reads the written text
# against that file with a reader of its own. Pure text functions, no I/O (skills::core passes the
# spec's literals, as for ledger.pm). A saved summary copy keeps ledger.pm's check and carry.
#
# An item is a line led by ids, a `Superseded:` line or a pointer line without ids, with every line
# that belongs to it: the indented lines under it and unmarked text right behind it.
#
# One question, one rule, by the form of the whole line, never by a word somewhere in it:
#   - What replaces a base line? The same item written out: one id at the start and the template's
#     form of its kind behind it (U-: quoted words, or ask and quoted words; D-, X-: a `— because`,
#     or rejected or refuted, a text and a dash).
#     A quoted text of the user that the new U- line lacks is added to it (`words kept:`).
#   - Any other line with that one id is a remark on it: the old text goes behind the remark
#     (`words kept:`, for D- and X- `earlier text:`). A line with several ids replaces nothing: each
#     item comes back, and an ask still open takes a status of the template from it (`status done; was:
#     open`).
#   - What ends an item? A `Superseded: <id> by <id>` at the start of a line or a clause, outside
#     quotes, code and fences. A D- or X- item it names leaves and is named (retired); a U- item stays
#     beside it. The mark itself stays: only a mark that names the same ids stands for it, and an
#     entry that leaves hands its mark over as a line of its own.
#   - An approval (any line of Approvals; elsewhere a U- line in the form of one) is no other item's
#     line and is never put back: one the draft leaves out is named.
#   - What the lint would refuse (o{bad}) is not put back when the draft says anything of that item, or
#     when no line of the draft could stand for it; it is named (withheld). Else the lint names it and
#     the model writes the line clean.
#   - Any other line of the base's ledger sections that the draft does not have is named by number.
#
#   merge(base, draft, %o) -> {text, add => [{text, sec, id, ids, bad}…], and lists of ids: carried,
#       words, retired, withheld, dropped (usable approvals), dropped_used (other approvals),
#       renumbered [[old, new]…], changed [[id, draft line]…], state (only an ask's status or a check
#       stamp changed; publish does not print it, so verify looks these rows up), unnumbered
#       [base line…]}
#   verify(base, final, merge result, %o) -> [what is missing: an id, `line <n>`, `mark of <id>`]
#   ids(text, %o) -> the ids that lead the entries of the text's ledger sections
#   in_copy(copy, base, draft, %o) -> the U- ids of a later summary copy that neither file covers
#   o: ledger_opts of skills::core, bad => sub (text) -> true when the lint would refuse the text
use strict;
use warnings;
use utf8;
use idrange ();
use ledger ();

my $ID = qr/\b([UDX])-0*([0-9]+)\b/;
my $RANGE = idrange::re(kinds => 'UDX');
my $SEP = qr/(?:\s|,|\/|&|\+|\b(?:and|or|to|through)\b|\x{2013})/;
my $QUOTED = qr/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}/;
my $DASH = qr/\s+(?:\x{2014}|\x{2013}|-{1,2})\s+/;
my $STAMPED = qr/(?:\s*\([^()\n]*\))?/;
my $KEPT = qr/\s+\x{2014}\s+(?:words kept|earlier text):\s+/;
# The pointer lines the plugin's texts have asked for, whole lines (ids at the start make an item).
my $POINTER = qr/\A(?:[^"\x{201c}]*\bsettled; full text in [^"\x{201c}]+|[0-9]+ more ledger lines in \S+)\z/;
# A row of a summary copy that only refers to the handoff.
my $SAME = qr/\A(?:unchanged|carried)(?:\s*[;,.:]\s*(?:full text in|see)\s[^"\x{201c}]*)?\.?\z/i;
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
    my $loose = @k > 1 && $rest !~ /\A\s*(?:\z|[:.;|("\x{201c}\x{2014}\x{2013}\x{b7}-])/ ? 1 : 0;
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
# one (it is led by one id), rest (behind the ids, on one line), text (its lines), flat (them on one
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
        # `U-2: done \x{b7} U-3: done` is a line of several ids too
        $it->{one} = 0 if !$it->{full} && $it->{rest} =~ /[;|\x{b7}]\s*[UDX]-[0-9]+\s*:/;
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
    return $rest =~ /\A(?:ask\b[^"\x{201c}]*)?$QUOTED/ ? 1 : 0 if $id =~ /\AU-/;
    $rest =~ s/$QUOTED/"/g;
    return $rest =~ /\S(?:$DASH)because\b/i || ($id =~ /\AX-/ && $rest =~ /\A(?:rejected|refuted)\s+\S.*?$DASH\S/i) ? 1 : 0;
}

# A U- line outside Approvals that reads as one: it starts with `approval` (the approval lint's
# reading) or with `approved` and the quoted words, or it names an action and its targets.
sub _approval {
    my ($it) = @_;
    return 0 unless $it->{toks}[0] =~ /\AU-/;
    return 1 if $it->{rest} =~ /\A(?:\(struck\)\s*)?[^\w"\x{201c}]*(?:approval\b|approved\b[^\w"\x{201c}]*["\x{201c}])/i;
    return $it->{rest} =~ s/$QUOTED/ /gr =~ /${DASH}action\s.*\x{b7}\s*targets\s/i ? 1 : 0;
}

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

sub _fold { return lc($_[0]) =~ tr/\x{201c}\x{201d}/""/r =~ s/\s+/ /gr }

# The parts of an entry's text: what it says itself, then each text kept from before.
sub _parts {
    my ($it, $o) = @_;
    my $t = $it->{ids}[0] =~ /\AU-/ ? ledger::_text("- U-0: $it->{rest}", $o) : $o->{tag_re} ? $it->{rest} =~ s/\s*$o->{tag_re}//gr : $it->{rest};
    return split /$KEPT/, $t;
}

# A part without an ask's status.
sub _core { my ($p) = @_; return $p =~ /\Aask\b/ ? $p =~ s/((?:[^"\x{201c}]|$QUOTED)*?)$DASH(?=status\b).*\z/$1/sr : $p }

# The clause of a text that holds a quoted text.
sub _clause {
    my ($t, $q) = @_;
    my $brk = qr/\s*[;\x{b7}]\s+|$DASH/;
    while ($t =~ /\G(?:$brk)?((?:$QUOTED|(?!$brk).)+)/gcs) { my $c = $1; return $c if index($c, $q) >= 0 }
    return $q;
}

# What the lines @$new of the draft lack of a base entry: its whole text when none of them writes the
# item out ($full), and each quoted text of a U- entry.
sub _missing {
    my ($b, $new, $full, $o) = @_;
    my $user = $b->{ids}[0] =~ /\AU-/;
    my $have = join "\n", map { _fold($_->{rest}) } @$new;
    my @p = _parts($b, $o);
    my @out;
    my $put = sub { push @out, $_[0]; $have .= "\n" . _fold($_[0]) };
    for my $n (0 .. $#p) {
        my $c = _core($p[$n]) =~ s/\Aask\s+(?=["\x{201c}])//r;
        # an old remark goes when a newer one takes its place
        $put->($c) if !$full && ($n || @p == 1 || _full($b->{ids}[0], $p[$n])) && $c =~ /\S/ && index($have, _fold($c)) < 0;
        next unless $user;
        my $first = 1;
        while ($p[$n] =~ /($QUOTED)/g) {
            my ($q, $at) = ($1, $-[0]);
            if ($q =~ /\w/ && index($have, _fold($q)) < 0) {
                my $i = $first ? index($c, $q) : -1;
                $put->($i >= 0 ? substr($c, $i) : _clause($p[$n], $q));
            }
            $first = 0;
        }
    }
    return @out;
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
    my ($di, $do) = _items($draft, \%o, draft => 1);
    my @bl = split /\n/, $base;
    my @dl = split /\n/, $draft;
    my $bad = $o{bad} || sub { 0 };
    my $bsec = _sections($base, \%o);
    my %bkey = map { $_->{key} => 1 } grep { !$_->{appr} } @$bi;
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
        my @c = split /\s*[;|\x{b7}]\s*(?=[UDX]-[0-9]+\s*:)/, $d->{rest};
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
    my $changed = sub { my ($i, $d) = @_; push @{ $r{changed} }, [ $i, $d->{n} + 1 ] unless $once{"c $i"}++ };
    # $form: the draft says something of the item, or no line of it could stand for the item
    my $add = sub {
        my ($t, $sec, $ids, $form, $name) = @_;
        my $b = $bad->($t);
        $name //= $ids->[0];
        if ($b && $form) { $say->('withheld', @$ids ? @$ids : $name); return }
        push @{ $r{add} }, { text => $t, sec => $sec, id => $name, ids => $ids, bad => $b };
        $say->('carried', @$ids ? @$ids : $name);
    };
    my $hand_over = sub {
        my ($b, $own) = @_;
        for my $m (@{ $b->{marks} }) {
            next if !$own && _holds_mark(\@marks, $m);
            push @marks, $m;
            my $sec = $b->{sec} eq ($o{user} // '') ? $o{user} : $o{decisions};
            my $t = $m->{text};
            $t = '- Superseded: ' . join(', ', @{ $m->{old} }) . ' by ' . join(', ', @{ $m->{to} }) if $bad->($t);
            $add->($t, $sec, $m->{old}, 1);
        }
    };
    for my $b (@$bi) {
        my @ids = @{ $b->{ids} };
        my $line = 'line ' . ($b->{n} + 1);
        if ($b->{appr}) {
            # the draft's approval of that id is the same one when it has the same words
            my $q = ledger::_quote($b->{flat}) // '';
            my @gone = grep { !$appr{$_} || (ledger::_quote($appr{$_}{flat}) // '') ne $q } @ids;
            $say->('state', grep { $appr{$_} } @ids);
            my $use = $b->{tag} || $b->{flat} =~ /\bcontext only\b/ || ($b->{flat} =~ /\x{b7}\s*used\s+[0-9]{4}-/ && $b->{flat} !~ /\x{b7}\s*standing\b/);
            $say->($use || $ended{$_} || $was{$_} ? 'dropped_used' : 'dropped', $_) for @gone;
            $hand_over->($b) if @gone || !$dkey{ $b->{key} };
            next;
        }
        if ($b->{kind} eq 'mark') {
            my ($m) = @{ $b->{marks} };
            next if $dkey{ $b->{key} } || ($m && _holds_mark(\@drawn, $m));
            if ($m && $bad->($b->{text})) { $hand_over->($b, 1); next }
            $add->($b->{text}, $b->{sec}, [ $m ? @{ $m->{old} } : _ids_in($b->{text}) ], !$m);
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
        $say->('retired', grep { $ended{$_} && !($user && $was{$_}) } @ids) if $leaves || ($user && !$full);
        if ($leaves) { $hand_over->($b); next }
        if (!$b->{one}) { $add->($b->{text}, $to, [@ids], 1, (@ids ? undef : $line)); next }
        my $id = $ids[0];
        if (!@new) {
            if (my $same = $dnorm{ $b->{norm} }) {
                push @{ $r{renumbered} }, [ $id, $same->{ids}[0] ];
                $hand_over->($b);
                next;
            }
            # an ask still open whose end stands on another line gets that status, so it is not open again
            my $st = $ended{$id} || $was{$id} ? (defined $by{$id} ? "superseded by $by{$id}" : undef) : $remark{$id};
            my $t = $b->{text};
            $t =~ s/\A((?:[^"\x{201c}]|$QUOTED)*?$DASH)status\s+(?=(?:open|partly)\b)/$1status $st; was: / if $b->{rest} =~ /\Aask\b/ && defined $st;
            $add->($t, $to, [$id], $ended{$id} || defined $remark{$id});
            next;
        }
        # the draft has a line of the item: it is the item now, and takes what it lacks of the old text
        my $d = $full // $new[0];
        $hand_over->($b);
        $edit{ $d->{n} }{tag} = $b->{tag} if $b->{tag} && !$d->{tag};
        my @lost = _missing($b, \@new, $full, \%o);
        if (grep { $bad->($_) } @lost) { $say->('withheld', $id) }
        elsif (@lost) {
            push @{ $edit{ $d->{n} }{words} }, map { ($user ? 'words kept: ' : 'earlier text: ') . $_ } @lost;
            $say->('words', $id);
        }
        else {
            my ($cb, $cd) = map { _fold(_core((_parts($_, \%o))[0] // '')) } $b, $d;
            if ($b->{rest} =~ /\Aask\b/ && $cb eq $cd) { $say->('state', $id) } else { $changed->($id, $d) }
        }
    }
    my %have = map { s/\s+\z//r => 1 } @dl;
    for my $i (@$bo) {
        (my $v = $bl[$i]) =~ s/\s+\z//;
        next if $have{$v} || $v =~ /\A\s*\x{27ea}/;
        $hand_over->({ marks => _marks($v), sec => $bsec->[$i]{sec} });
        push @{ $r{unnumbered} }, $i + 1 unless _none($v, \%o);
    }
    @{ $r{$_} } = sort { (ledger::_ord($a) || 9e9) <=> (ledger::_ord($b) || 9e9) } @{ $r{$_} } for qw(carried words retired withheld dropped dropped_used);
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
# cannot pass both. A row of the base is a line led by an id, with its lines. Each row of User
# constraints and Decisions stands in the final text (its lines; or its text without an ask's status
# and check stamps), or a list that publish prints has its id (its number, for a line without one);
# every quoted text of a U- row stands there whatever the lists say, unless it was withheld; an id
# that a mark of the base ends still has a mark; and an approval's id stands there or is named.
sub verify {
    my ($base, $final, $r, %o) = @_;
    my %free = map { $_ => 1 } map { @{ $r->{$_} || [] } } qw(withheld dropped dropped_used);
    my %named = (%free, map { $_ => 1 } @{ $r->{words} || [] }, (grep { !/\AU-/ } @{ $r->{retired} || [] }), map { $_->[0] } @{ $r->{changed} || [] }, @{ $r->{renumbered} || [] });
    my %noted = map { $_ => 1 } @{ $r->{unnumbered} || [] };
    my $name = sub { lc($_[0] // '') =~ s/[^a-z]+/ /gr =~ s/\A | \z//gr };
    my %want = map { $name->($o{$_}) => $_ } grep { defined $o{$_} } qw(user decisions approvals);
    my $row = qr/\A(?:[0-9]{1,3}[.)])?[^\w"\x{201c}]*([UDX]-[0-9]+)\b/;
    my $flat = sub { lc($_[0]) =~ tr/\x{201c}\x{201d}/""/r =~ s/\s+/ /gr };
    # rows: {n (of the first line), id, in (user, decisions, approvals), lines}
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
            my $id = $t =~ $row ? $1 : undef;
            if (!defined $id && $x[-1] && ($l =~ /\A\s/ || (!$blank && $t !~ /\A(?:[-*+|<\x{27ea}]|[0-9]+[.)]\s|```|~~~)/))) { push @{ $x[-1]{lines} }, $t }
            else { push @x, { n => $n, id => $id, in => $on, lines => [$t] } }
            $blank = 0;
        }
        return grep { defined } @x;
    };
    my @f = $pick->($final);
    my %have = map { $_ => 1 } map { @{ $_->{lines} } } @f;
    my $bare = sub {
        my $t = $flat->($_[0]);
        $t =~ s/\s*\[(?:verified|from) [^\]]*\]//g;
        $t =~ s/\s*\(?\b(?:checked|verified) [0-9]{4}-[0-9-]+(?:[ t][0-9:]+)?(?: ?(?:z|[+-][0-9:]+))?\)?//g;
        return $t;
    };
    my $all = $bare->(join ' ', map { @{ $_->{lines} } } @f);
    my %ids = map { $_ => 1 } map { _ids_in($_) } map { @{ $_->{lines} } } @f;
    # the marks of a row, line by line: [[ids before by], [ids after]…]; at the start of a line or a
    # clause, outside quoted words and code. $own: also `superseded by U-20` on the row of an id
    my $marks = sub {
        my ($x, $own) = @_;
        my @m;
        for my $l (@{ $x->{lines} }) {
            (my $t = $l) =~ s/"[^"]*"|\x{201c}[^\x{201d}]*\x{201d}|`[^`]*`/ /g;
            push @m, [ [ _ids_in($1) ], [ _ids_in($2) ] ] while $t =~ /(?:\A\W*(?:[UDX]-[0-9]+\W+)?|[;.,(|\x{b7}\x{2014}\x{2013}]\W*)superseded\W+([UDX]-[0-9][^;]*?)\s+by\s+([UDX]-[0-9][^(;.]*)/gi;
            push @m, [ [ $x->{id} ], [ _ids_in($1) ] ] if $own && defined $x->{id} && $t =~ /\bsuperseded\s+by\s+([UDX]-[0-9][^(;.]*)/i;
        }
        return @m;
    };
    my %fmark;
    for my $m (map { $marks->($_, 1) } @f) { for my $i (@{ $m->[0] }) { $fmark{"$i $_"} = 1 for @{ $m->[1] } } }
    my (@lost, %s);
    for my $x ($pick->($base)) {
        my ($n, $id) = @{$x}{qw(n id)};
        my $t = join ' ', @{ $x->{lines} };
        next if $t =~ /\A\x{27ea}/ || $t =~ /\A(?:[-*]\s+)?none(?: stated)?\W*\z/i;
        my @m = $marks->($x);
        for my $m (@m) { my ($to) = @{ $m->[1] }; push @lost, map { "mark of $_" } grep { !$fmark{"$_ $to"} } @{ $m->[0] } }
        if ($x->{in} eq 'approvals') { push @lost, $id if defined $id && !$ids{$id} && !$named{$id}; next }
        my $who = $id // "line $n";
        next if @m && !defined $id;
        if (grep { !$have{$_} } @{ $x->{lines} }) {
            my $core = $bare->($t =~ s/$row\W*//r) =~ s/\A(ask\b(?:[^"]|"[^"]*")*?) \S+ status\b.*\z/$1/r =~ s/\A | \z//gr;
            push @lost, $who if !$named{$who} && !$noted{$n} && !$free{"line $n"} && !(defined $id && index($all, $core) >= 0);
        }
        next unless defined $id && $id =~ /\AU-/ && !$free{$id};
        my $q = $bare->($t);
        while ($q =~ /"([^"]*\w[^"]*)"/g) { push @lost, $id if index($all, $1) < 0 }
    }
    return [ grep { !$s{$_}++ } @lost ];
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
