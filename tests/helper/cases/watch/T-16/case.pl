# T-16: a malformed JSON line and an unreadable transcript ->
# watch_error rows; no stdout; the hook path exits 0. The rows after the bad
# line are still swept. The unreadable half needs exact-modes: where chmod 0 leaves the transcript
# readable (Git for Windows' noacl mounts) its two chmod steps are not run, and that Stop writes
# no unreadable row.
{
    needs => [q(nonroot)], needs_note => q(chmod 0 does not stop root reading the transcript, so no unreadable row; the whole case skips),
    transcript => [ T::prompt(0) ],
    steps => [
        { call => 'append', raw => "{\"type\":\"user\", not json\n" },
        { call => 'append', rows => [ T::assistant_text(5), T::boundary(10, trigger => 'manual'), T::summary(10.1) ] },
        { call => 'stop', at => 20 },
        { call => 'append', rows => [ T::prompt(30) ] },
        { call => 'chmod', path => '$PROJ/$SID.jsonl', mode => 0, needs => ['exact-modes'], what => 'the transcript made unreadable by chmod 0' },
        { call => 'stop', at => 40 },
        { call => 'chmod', path => '$PROJ/$SID.jsonl', mode => 0600, needs => ['exact-modes'], what => 'the transcript readable again' },
        { call => 'cli', argv => ['hook', 'Stop'], stdin => "not json {", exit => 0 },
        { call => 'cli', argv => ['hook', 'PostCompact'], stdin => '', exit => 0 },
    ],
    expect => sub {
        my ($E) = @_;
        my @e = $E->rows('classic', 'watch_error');
        $E->count([ grep { $_->{stage} eq 'sweep' && $_->{error_class} eq 'bad-json' } @e ], 1, 'bad-json row');
        $E->count([ grep { $_->{stage} eq 'sweep' && $_->{error_class} eq 'unreadable' } @e ], $E->met('exact-modes') ? 1 : 0,
                  $E->met('exact-modes') ? 'unreadable row' : 'no unreadable row (the transcript was not made unreadable)');
        my ($sw) = $E->rows('classic', 'sweep');
        $E->is($sw->{bad_lines}, 1, 'one bad line counted');
        $E->count([ $E->boundaries ], 1, 'the boundary after the bad line is found');
    },
};
