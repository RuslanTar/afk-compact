# AT-AN-42: a compaction whose summary holds only check times the helper printed in this session, or marks with
# no time in them, raises no A-04
# (AT-AN-41 has the forms; T-10 a time with no record).
my $n = 'e0e04200';
my $b = T::main_body(nonce => $n, W => ['CANARY-TEXT-work: tested, checked 2026-10-21 14:02 +0300', 'Live: nothing running (checked 14:02 +0300)', 'Released [verified by publish receipt]']);
{
    files => [
        { path => '$ROOT/repo/lab-42/.staging/' . substr($T::SID, 0, 8) . '-0a0a0a0a/settings.json',
          json => { v => 1, session_id => $T::SID, checked_at => '2026-10-21 14:02 +0300' } },
        { path => "\$WATCH/\$SID/dispatch/$n.json", json => T::dispatch($n, 290, tags => ['auto']) },
    ],
    transcript => [ T::prompt(0), T::boundary(300, trigger => 'auto'), T::summary(300.1) ],
    steps => [
        { call => 'hook', event => 'PostCompact', at => 301, payload => { trigger => 'auto', compact_summary => $b },
          ctx => { detect => { verdict => 'ok', nonce => $n, scope => 'main', marker_line => 1, sentinel_from_end => 1, normalized => $b } } },
        { call => 'stop', at => 330 },
    ],
    expect => sub {
        my ($E) = @_;
        my ($r) = $E->rows('classic', 'postcompact');
        $E->is($r->{fabricated_check_tokens}, 0, 'no fabricated token');
        $E->is($r->{untimed_check_marks}, 1, 'the mark without a time is counted apart');
        $E->count([ $E->alerts('A-04') ], 0, 'no A-04');
    },
};
