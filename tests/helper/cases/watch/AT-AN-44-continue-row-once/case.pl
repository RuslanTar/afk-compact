# AT-AN-44: one `continue` row explains one transcript continue, also when the two continues are swept at
# different Stops: a second continue near a pause's one logged resume raises A-27 and A-19 (after two
# failed summaries), whether one sweep reads both or each its own. A row whose `after` is no known word
# explains nothing.
my @n = map { sprintf('0c2b%04x', $_) } 1 .. 2;
my $pc = sub {
    my ($n, $at) = @_;
    return { call => 'hook', event => 'PostCompact', at => $at, payload => { trigger => 'auto', compact_summary => T::main_body(nonce => $n) },
             ctx => { detect => { verdict => 'unshaped', nonce => $n, scope => 'main', marker_line => 1, sentinel_from_end => 0,
                                  normalized => T::main_body(nonce => $n) } } };
};
{
    files => [
        map({ { path => "\$WATCH/\$SID/dispatch/$n[$_].json", json => T::dispatch($n[$_], 100 * ($_ + 1) - 1) } } 0 .. 1),
        { path => '$WATCH/$SID.classic.jsonl', jsonl => [ T::row('config_note', 1, writer => 'helper', key => 'relaunch_auto', note => 'settings-file-only') ] },
        { path => '$WATCH/$SID.jsonl', jsonl => [ T::row('continue', 301, result => 'submitted', continues_last_hour => 1, after => 'pause'),
                                                  T::row('continue', 900, result => 'submitted', continues_last_hour => 1, after => 'whatever') ] },
    ],
    transcript => [ T::prompt(0), T::boundary(100, uuid => 'b-1', trigger => 'auto'), T::summary(100.1),
                    T::boundary(200, uuid => 'b-2', trigger => 'auto'), T::summary(200.1),
                    T::continue_row(300.5), T::assistant_text(302) ],
    steps => [ $pc->($n[0], 101), $pc->($n[1], 201), { call => 'stop', at => 305 },
        { call => 'append', rows => [ T::continue_row(310), T::assistant_text(312) ] }, { call => 'stop', at => 315 },
        { call => 'append', rows => [ T::continue_row(900), T::assistant_text(902) ] }, { call => 'stop', at => 910 } ],
    expect => sub {
        my ($E) = @_;
        my $lines = sub { join(',', sort { $a <=> $b } map { $_->{evidence}{line} } @_) };
        $E->is($lines->($E->alerts('A-27')), '8,10', 'A-27: the continue with no row left for it, and the one whose row names no known cause');
        $E->is($lines->(grep { $_->{evidence}{continue_after_halt_cond} } $E->alerts('A-19')), '8,10', 'A-19: the same two, never the resume itself');
    },
};
