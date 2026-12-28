# AT-AN-39: one operation (`op`, in the continue's row and at the end of its note) explains one continue.
# Two submits of one pause's resume, each with a row of its own, nine seconds apart: the second one
# raises A-27, whether the note names the operation or not (an older note), in one sweep or in two, and
# also after a nudged compaction. Two operations, or one held in Claude Code's queue for minutes (its row
# comes when it is delivered), raise nothing. A dispatch with no `compacted` row whose continue went out
# all the same (the load was reloaded during the compaction) raises no A-17; one with neither does.
my @n = map { sprintf('0c3b%04x', $_) } 1 .. 4;
my $pc = sub {
    my ($n, $at) = @_;
    return { call => 'hook', event => 'PostCompact', at => $at, payload => { trigger => 'auto', compact_summary => T::main_body(nonce => $n) },
             ctx => { detect => { verdict => 'ok', nonce => $n, scope => 'main', marker_line => 1, sentinel_from_end => 0,
                                  normalized => T::main_body(nonce => $n) } } };
};
my $cont = sub { my ($t, $after, $op) = @_; return T::row('continue', $t, result => 'submitted', continues_last_hour => 1, after => $after, op => $op) };
my (%line, @rows);
my $add = sub { my ($name, $r) = @_; push @rows, $r; $line{$name} = scalar @rows; };
$add->(prompt => T::prompt(0));
$add->(b1 => T::boundary(100, uuid => 'b-1', trigger => 'auto'));
$add->(s1 => T::summary(100.1));
$add->(p1 => T::continue_row(300, op => 'p-aaaa'));
$add->(a1 => T::assistant_text(302));
$add->(p1again => T::continue_row(309, op => 'p-aaaa'));
$add->(a2 => T::assistant_text(311));
$add->(p2 => T::continue_row(320, op => 'p-bbbb'));    # another operation of the same kind
$add->(a3 => T::assistant_text(322));
$add->(old => T::continue_row(400));                   # notes that name no operation
$add->(a4 => T::assistant_text(402));
$add->(oldagain => T::continue_row(409));
$add->(a5 => T::assistant_text(411));
$add->(held => T::continue_row(500, op => 'h-dddd'));  # its row is 6 minutes away
$add->(a6 => T::assistant_text(502));
my $sweep1 = @rows;
$add->(later => T::continue_row(1500, op => 'p-bbbb'));
$add->(a7 => T::assistant_text(1502));
{
    files => [
        map({ { path => "\$WATCH/\$SID/dispatch/$n[$_].json", json => T::dispatch($n[$_], 99 + $_, channel => 'mod-plugin') } } 0 .. 2),
        { path => '$WATCH/$SID.classic.jsonl', jsonl => [ T::row('config_note', 1, writer => 'helper', key => 'relaunch_auto', note => 'settings-file-only') ] },
        { path => '$WATCH/$SID.jsonl', jsonl => [ T::row('compacted', 100, nonce => $n[0]),
              $cont->(300, 'pause', 'p-aaaa'), $cont->(309, 'pause', 'p-aaaa'), $cont->(320, 'pause', 'p-bbbb'),
              $cont->(400, 'pause', 'p-cccc'), $cont->(409, 'pause', 'p-cccc'), $cont->(860, 'handoff', 'h-dddd'),
              $cont->(700, 'planned', "c-$n[1]") ] },
    ],
    transcript => [ @rows[0 .. $sweep1 - 1] ],
    steps => [ $pc->($n[0], 101), { call => 'stop', at => 870 },
        { call => 'append', rows => [ @rows[$sweep1 .. $#rows] ] }, { call => 'stop', at => 1510 } ],
    expect => sub {
        my ($E) = @_;
        my $lines = sub { join(',', sort { $a <=> $b } map { $_->{evidence}{line} } @_) };
        $E->is($lines->($E->alerts('A-27')), join(',', @line{qw(p1again oldagain later)}), 'A-27: every second continue of one operation, and nothing else');
        $E->is($lines->(grep { $_->{evidence}{op_sent_twice} } $E->alerts('A-27')), join(',', @line{qw(p1again later)}), 'the alert says that the operation went out twice');
        $E->is(join(',', map { $_->{key}{nonce} } grep { ($_->{evidence}{failed} // '') eq 'no-after' } $E->alerts('A-17')), $n[2],
               'A-17: a dispatch with no step after it, but not the one whose continue went out');
    },
};
