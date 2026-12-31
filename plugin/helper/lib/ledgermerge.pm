package ledgermerge;
# lib/ledgermerge.pm: the ledger of a handoff (0.1.28). The draft holds only what is new or changed;
# merge() puts the rest of the own chain's previous file back, and verify() reads the written text
# against that file with a reader of its own. Pure text functions, no I/O (skills::core passes the
# spec's literals, as for ledger.pm). A saved summary copy keeps ledger.pm's check and carry.
#
# An item is a line led by an id (or an id range), a `Superseded:` line, or a fold or pointer line,
# with every line that belongs to it: the indented lines under it and unmarked text right behind it.
#
# The rules, each by what the draft's line is, never by an id it mentions:
#   - An id is held by an entry that starts with it (`U-5: …`, `U-5, U-7: …`) and, for D- and X-, by a
#     Superseded line that names it before `by` or a fold line that starts with it. An entry equal to
#     one of the base holds only that one.
#   - An approval (any line of Approvals; in any section a line whose text starts with approval or
#     approved) holds no other line and is never put back: one the draft leaves out is named.
#   - A U- entry stays also beside its Superseded line, and a rewritten one keeps the user's quoted
#     words and its [from] tag.
#   - A Superseded mark stays whatever the draft writes about the row it ends: only a mark that names
#     the same ids stands for it. An entry that leaves hands its mark over as a line of its own.
#   - A fold or pointer line stays, also with a range or with no id.
#   - What the lint would refuse (o{bad}) is not put back when the draft has a form of its own of that
#     item, or when no draft line could stand for it; it is named (withheld). Else the lint names it
#     and the model writes the line clean.
#   - Any other line of the base's ledger sections that the draft does not have is named by number.
#
#   merge(base, draft, %o) -> {text, add => [{text, sec, id, ids, bad}…], and lists of ids: carried,
#       words, retired, withheld, dropped (usable approvals), dropped_used (other approvals),
#       renumbered [[old, new]…], changed [[id, draft line]…], state (an ask whose status alone
#       changed, a line whose check stamp did), unnumbered [base line…]}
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
my $STAMPED = qr/(?:\s*\([^()\n]*\))?/;
my %RANK = (U => 1, D => 2, X => 3);

sub _ids_in {
    my ($s) = @_;
    my @i;
    push @i, idrange::ids(substr($s, $-[0], $+[0] - $-[0]), kinds => 'UDX', max => 2000) while $s =~ /$RANGE/g;
    $s =~ s/$RANGE//g;
    push @i, "$1-" . ($2 + 0) while $s =~ /$ID/g;
    return @i;
}

# The ids (or ranges) a text starts with: ([tokens], the text behind them, loose). A list of two or
# more is loose when no separator, quote, state word or end follows it (`U-4 and U-20 are about
# branches`): such a line stays as an item of the base, but in a draft it only mentions its ids.
sub _lead {
    my ($t) = @_;
    my @k;
    my $end = 0;
    while ($t =~ /\G$SEP*($RANGE|[UDX]-[0-9]+\b)/gc) { push @k, $1; $end = pos $t }
    return ([], $t) unless @k;
    my $rest = substr $t, $end;
    my $loose = @k > 1 && $rest !~ /\A\s*(?:\z|[:.;|("\x{201c}\x{2014}\x{2013}\x{b7}-]|(?:done|answered|superseded|settled|unchanged|carried)\b)/ ? 1 : 0;
    $rest =~ s/\A\s*(?:[:.)|]|\x{2014}|\x{2013}|-)?\s*//;
    for my $x (@k) { $x =~ s/-0+(?=[0-9])/-/ unless $x =~ /$RANGE/ }
    return (\@k, $rest, $loose);
}

# The marks of a text outside quoted words: [{old => [ids before by], first => [the ids the mark
# starts with], to => [ids after by], text}…]. `Superseded: U-4 by U-20 (<stamp>)`; at the start of a
# line also without its colon. row: the entry's ids, so `status superseded by U-20` on U-4's own row
# is a mark of U-4.
sub _marks {
    my ($t, $row) = @_;
    (my $u = $t) =~ s/$QUOTED/ /g;
    my @m;
    while ($u =~ /(?:\A[\s*_>+-]*|\b)superseded(:?)[*_]*\s*(?=[UDX]-[0-9])(.*?)\s+by\s+(?<to>(?:$SEP*(?:$RANGE|[UDX]-[0-9]+\b))*)(?<st>$STAMPED)/gis) {
        my ($colon, $head, $to, $st, $at) = ($1, $2, $+{to}, $+{st}, $-[0]);   # $RANGE has a group of its own
        next unless length $colon || $at == 0;
        my ($k) = _lead("$head:");
        push @m, { old => [ _ids_in($head) ], first => [ map { _ids_in($_) } @$k ], to => [ _ids_in($to) ],
                   text => "- Superseded: $head by " . (length $to ? $to : 'a later line') . $st };
    }
    if (@{ $row || [] }) {
        while ($u =~ /\bsuperseded\s+by\s+((?:$SEP*[UDX]-[0-9]+\b)+)($STAMPED)/gi) {
            push @m, { old => [@$row], first => [@$row], to => [ _ids_in($1) ], text => '- Superseded: ' . join(', ', @$row) . " by $1$2" };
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
# item: {n, end (its first and last line index), sec, kind (entry, mark, fold), toks, ids, rest, text
# (its lines), flat (them on one line), key (equal items have one), norm (without the id), appr, tag}
# In a draft the lines of a closed code fence are no items (an example of a row holds nothing).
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
        if ($r->{head} || !$led{ $r->{sec} }) { undef $cur; next }
        if ($l !~ /\S/) { $blank = 1; next }
        my $it = $fenced{$i} ? undef : _item($l, $o);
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
        $it->{flat} =~ s/ \z//;
        # check stamps and tags are no text (ledger::_text); ids stay in the key
        $it->{norm} = lc ledger::_text("- U-0: $it->{rest} $more", $o);
        $it->{key} = join '|', $it->{kind}, join(',', @{ $it->{toks} }), $it->{norm};
        my $first = $it->{rest} =~ s/\A\(struck\)\s*//r;
        $it->{appr} = $it->{kind} eq 'entry' && ($it->{sec} eq ($o->{approvals} // '') || $first =~ /\A[^\w"\x{201c}]*approv(?:al|ed)\b/i) ? 1 : 0;
        $it->{marks} = _marks($it->{flat}, $it->{kind} eq 'entry' ? $it->{ids} : undef);
        $it->{tag} = $o->{tag_re} && $it->{flat} =~ /($o->{tag_re})/ ? $1 : undef;
    }
    return (\@items, \@other);
}

sub _item {
    my ($l, $o) = @_;
    my ($in) = $l =~ /\A([ \t]*)/;
    my $t = ledger::norm_line($l);
    $t =~ s/\A\s*(?:[-*+]\s+)?//;
    my %it = (in => length $in, toks => [], ids => [], rest => $t);
    if ($t =~ /\A[*_]*superseded:?[*_]*\s*[UDX]-[0-9]/i) { return { %it, kind => 'mark' } }
    my ($k, $rest, $loose) = _lead($t);
    my $li = ledger::line_ids($l, $o);
    (my $u = $t) =~ s/$QUOTED/ /g;
    my $fold = $li->{pointer} || ($li->{kind} // '') eq 'fold' || (!@$k && $u =~ /\bfull text (?:\w+ ){0,2}in\b|\bledger\.md\b/i);
    return undef unless @$k || $fold;
    return { %it, kind => ($fold ? 'fold' : 'entry'), toks => $k, ids => [ grep { !/$RANGE/ } @$k ], rest => $rest, loose => $loose };
}

# The user's words of a U- entry: [[quote folded, the text from that quote on]…], one for its first quoted
# text and one for each `words kept:` part. An ask gives its request without the old status.
sub _user_words {
    my ($l, $o) = @_;
    my $t = ledger::_text($l, $o);
    my $ask = $t =~ /\Aask\b/;
    my @w;
    for my $p (split /\s+\x{2014}\s+words kept:\s+/, $t) {
        my $q = ledger::_quote($p);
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
    return ledger::_norm($l, $o) =~ /["\x{201c}]\Q$q\E["\x{201d}]/ ? 1 : 0;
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
    my (%dkey, %dnorm, %hold, %appr, %left, %said, @marks);
    for my $d (@$di) {
        push @marks, @{ $d->{marks} };
        if ($d->{appr}) { $appr{$_} //= $d for @{ $d->{ids} }; next }
        $dkey{ $d->{key} } //= $d;
        $dnorm{ $d->{norm} } //= $d if $d->{kind} eq 'entry' && $d->{norm} =~ /\S \S+ \S/;   # `done` is no item's text
        if ($d->{kind} eq 'fold') { $left{$_} = 1 for grep { !/\AU-/ && !$d->{loose} } @{ $d->{ids} } }
        next unless $d->{kind} eq 'entry';
        # `U-2: done · U-3: done`: U-3 is not held, but its old status is out of date
        $said{ "$1-" . ($2 + 0) } = 1 while $d->{flat} =~ /[;\x{b7}|]\s*([UDX])-0*([0-9]+):/g;
        next if $bkey{ $d->{key} } || $d->{loose};
        push @{ $hold{$_} }, $d for @{ $d->{ids} };
    }
    # a mark can also stand in a line without an id (`- Status changes: …; Superseded: U-1 by U-7`)
    push @marks, map { @{ _marks($dl[$_]) } } @$do;
    my %ended = map { $_ => 1 } map { @{ $_->{first} } } @marks;
    my %was = map { $_ => 1 } map { @{ $_->{old} } } map { @{ $_->{marks} } } @$bi;
    # a mark line of the base comes back itself (or the draft has it), so no entry hands over the same
    my @drawn = @marks;
    push @marks, map { @{ $_->{marks} } } grep { $_->{kind} eq 'mark' } @$bi;
    my (%edit, %once);
    my $say = sub { my ($k, @i) = @_; push @{ $r{$k} }, grep { !$once{"$k $_"}++ } @i };
    # $form: the draft has its own form of the item, or none could stand for it
    my $add = sub {
        my ($t, $sec, $ids, $form, $name) = @_;
        my $b = $bad->($t);
        $name //= $ids->[0];
        if ($b && $form) { $say->('withheld', $name); return }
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
    # an ask without its old status, where a line of the draft has the new one
    my $cut = sub {
        my ($b) = @_;
        my $t = $b->{text};
        $say->('state', @{ $b->{ids} }) if $b->{rest} =~ /\Aask\b/ && $t =~ s/\s+[\x{2014}\x{2013}-]+\s+status\b.*\z//s;
        return $t;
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
        if ($b->{kind} eq 'fold') {
            if (my $d = $dkey{ $b->{key} }) { $say->('state', @ids) if $d->{text} ne $b->{text}; next }
            my ($d) = grep { $_->{kind} eq 'fold' && @{ $b->{toks} } && _has($_->{toks}, $b->{toks}) } @$di;
            if ($d) { push @{ $r{changed} }, [ (_ids_in($b->{toks}[0]))[0], $d->{n} + 1 ]; next }
            my $range = @ids < @{ $b->{toks} } || !@ids;
            $add->($b->{text}, $b->{sec}, [@ids], $range, (@ids ? undef : $line));
            next;
        }
        my $to = ($b->{toks}[0] // '') =~ /\AU-/ ? $o{user} : $o{decisions};
        if (my $d = $dkey{ $b->{key} }) {
            $say->('state', @ids) if $d->{text} ne $b->{text};   # a refreshed check stamp
            $edit{ $d->{n} }{tag} = $b->{tag} if $b->{tag} && !$d->{tag};
            next;
        }
        if (!@ids) { $add->($b->{text}, $to, [], 1, $line); next }
        my $user = $ids[0] =~ /\AU-/;
        my @miss = grep { !$hold{$_} && ($user || (!$ended{$_} && !$left{$_})) } @ids;
        $say->('retired', grep { !$hold{$_} && !($user && $was{$_}) && ($ended{$_} || (!$user && $left{$_})) } @ids);
        if (@miss) {
            my $same = $dnorm{ $b->{norm} };
            if ($same && !grep { $hold{$_} } @ids) {
                push @{ $r{renumbered} }, map { [ $_, $same->{ids}[0] // $same->{toks}[0] ] } @ids;
                $hand_over->($b);
                next;
            }
            # a replaced ask comes back beside its mark, never as open
            my $over = $b->{text} !~ /\bstatus\s+(?:done|answered|superseded)\b/i && !grep { !$ended{$_} && !$was{$_} } @ids;
            my $t = $over || (@ids == 1 && $said{ $ids[0] }) ? $cut->($b) : $b->{text};
            $add->($t, $to, [@ids], (grep { !$ended{$_} && !$hold{$_} } @ids) ? 0 : 1);
            next;
        }
        # the draft has its own form of every id of the item
        my %h;
        my @h = grep { !$h{ $_->{n} }++ } map { @{ $hold{$_} || [] } } @ids;
        $hand_over->($b);
        next unless @h;
        if ($user) {
            my ($own) = grep { @{ $_->{toks} } == 1 } @h;
            $edit{ $own->{n} }{tag} = $b->{tag} if $own && $b->{tag} && !$own->{tag};
            my $l1 = "- $ids[0]: " . ($b->{flat} =~ s/\A.*?(?=\Q$b->{rest}\E)//sr);
            my @lost = grep { my $q = $_->[0]; !grep { _quotes("- U-0: $_->{flat}", $q, \%o) } @h } @{ _user_words($l1, \%o) };
            if (@lost) {
                if (grep { $bad->($_->[1]) } @lost) { $say->('withheld', @ids) }
                elsif ($own) { push @{ $edit{ $own->{n} }{words} }, map { $_->[1] } @lost; $say->('words', @ids) }
                else { $add->($cut->($b), $to, [@ids], 1) }
                next;
            }
        }
        my $d = $h[0];
        my ($qb, $qd) = map { ledger::_quote($_->{rest}) } $b, $d;
        if ($b->{n} == $b->{end} && $b->{rest} =~ /\Aask\b/ && $d->{rest} =~ /\Aask\b/ && defined $qb && defined $qd && $qb eq $qd) { $say->('state', @ids) }
        else { push @{ $r{changed} }, [ $_, $hold{$_}[0]{n} + 1 ] for grep { !$once{"c $_"}++ } grep { $hold{$_} } @ids }
    }
    my %have = map { s/\s+\z//r => 1 } @dl;
    for my $i (@$bo) {
        (my $v = $bl[$i]) =~ s/\s+\z//;
        next if $have{$v} || $v =~ /\A\s*\x{27ea}/;
        $hand_over->({ marks => _marks($v), sec => $bsec->[$i]{sec} });
        (my $n = $v) =~ s/\A\s*(?:[-*]\s+)?//;
        push @{ $r{unnumbered} }, $i + 1 unless grep { $n =~ $_ } @{ $o{none_res} || [] };
    }
    @{ $r{$_} } = sort { (ledger::_ord($a) || 9e9) <=> (ledger::_ord($b) || 9e9) } @{ $r{$_} } for qw(carried words retired withheld dropped dropped_used);
    $r{text} = _write($draft, $di, \%edit, $r{add}, \%o);
    return \%r;
}

# The draft with its edited lines and the added items: an entry goes behind the section's last entry of
# its kind (behind all its lines), else before the first entry of a later kind or mark, else to the
# end, as marks and folds do; a lone none-form gives way; a missing section goes before the next one.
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
        $l[$at] .= " \x{2014} words kept: $_" for @{ $edit->{$n}{words} || [] };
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
        if (@body == 1) {
            (my $v = $l[ $body[0] ]) =~ s/\A\s*(?:[-*]\s+)?|\s+\z//g;
            $drop{ $body[0] } = 1 if grep { $v =~ $_ } @{ $o->{none_res} || [] };
        }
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

# verify: the written text against the base, line by line and with patterns of its own, so a fault in
# the reading above cannot pass both. Every line of the base's User constraints and Decisions stands in
# the final text, or its row's id (its number, for a line without one) is on one of merge's lists;
# an id that a mark of the base ends still has a mark; the first quoted words of a U- row still stand.
sub verify {
    my ($base, $final, $r, %o) = @_;
    my %named = map { $_ => 1 } (map { @{ $r->{$_} || [] } } qw(words withheld dropped dropped_used state)), (grep { !/\AU-/ } @{ $r->{retired} || [] }),
        map { $_->[0] } @{ $r->{changed} || [] }, @{ $r->{renumbered} || [] };
    my %noted = map { $_ => 1 } @{ $r->{unnumbered} || [] };
    my %free = map { $_ => 1 } @{ $r->{withheld} || [] };
    my $name = sub { lc($_[0] // '') =~ s/[^a-z]+/ /gr =~ s/\A | \z//gr };
    my %want = map { $name->($_) => 1 } grep { defined } @o{qw(user decisions)};
    my $pick = sub {
        my ($n, $on, @x) = (0, 0);
        for my $l (split /\n/, $_[0]) {
            $n++;
            if ($l =~ /\A(#{1,4})\s/) {
                my $h = $name->($l);
                my $hit = grep { index($h, $_) == 0 } keys %want;
                $on = $hit ? 1 : 0 if $hit || length $1 == 2;
                next;
            }
            push @x, [ $n, $l =~ s/\A\s+|\s+\z//gr, $l =~ /\A\s/ ] if $on && $l =~ /\S/;
        }
        return @x;
    };
    my @f = $pick->($final);
    my %have = map { $_->[1] => 1 } @f;
    my $all = lc join(' ', map { $_->[1] } @f) =~ s/\s+/ /gr;
    my $row = qr/\A(?:[0-9]{1,3}[.)])?[^\w"\x{201c}]*([UDX]-[0-9]+)\b/;
    my %fmark;
    for my $l (map { $_->[1] } @f) {
        while ($l =~ /\bsuperseded\b([^"\x{201c}]*?)\bby\b([^"\x{201c}(;]*)/gi) {
            my ($h, $to) = ($1, $2);
            for my $i (_ids_in($h), ($h !~ /[UDX]-[0-9]/ && $l =~ $row ? $1 : ())) { $fmark{$i} = 1; $fmark{"$i $_"} = 1 for _ids_in($to) }
        }
    }
    my (@lost, $cur, %s);
    for my $x ($pick->($base)) {
        my ($n, $l, $in) = @$x;
        if ($l =~ $row) { $cur = $1 } elsif (!$in && $l =~ /\A[-*+|]/) { undef $cur }
        next if $l =~ /\A\s*\x{27ea}/ || $l =~ /\A\s*(?:[-*]\s+)?none stated\W*\z/i;
        my ($h, $to) = $l =~ /(?:\A\W*superseded:?|\bsuperseded:)([^"\x{201c}]*?)\bby\b\s*([UDX]-[0-9]+)?/i;
        for my $i (defined $h ? _ids_in($h) : ()) { push @lost, "mark of $i" if !$fmark{ defined $to ? "$i $to" : $i } }
        next if $have{$l};
        if (defined $h && $l !~ $row) { push @lost, "line $n" if grep { !$fmark{ defined $to ? "$_ $to" : $_ } } _ids_in($h); next }
        my $k = $cur // '';
        if (!$named{$k} && !$noted{$n} && !$noted{ "line $n" } && !$free{"line $n"}) { push @lost, length $k ? $k : "line $n"; next }
        next unless $l =~ $row && $k =~ /\AU-/ && !$free{$k} && $l !~ /\A[^"\x{201c}]*\bapprov/i;
        my ($q) = $l =~ /"([^"]+)"/;
        next unless defined $q;
        push @lost, $k if index($all, lc($q) =~ s/\s+/ /gr) < 0;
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
        next unless $c->{kind} eq 'entry';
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
