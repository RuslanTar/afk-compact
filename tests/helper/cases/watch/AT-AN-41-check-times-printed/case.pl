# AT-AN-41: a check time in a summary that the plugin's own helper printed in this session is no fabricated one
# (the count behind A-04; T-10 and AT-AN-42 have the alert). The helper's record is the session's handoff stage: `checked_at` of `begin` in settings.json, and
# stamps.log, one line per later `begin` or `stamp`; and the session's own stamps.log in its watch folder. A time without its date or its zone is a slip of form when
# that minute was printed on the day it can mean; a time nobody printed, another session's, and one that only the
# summary or a message names still count.
my $S = '$ROOT/repo/lab-42/.staging/' . substr($T::SID, 0, 8) . '-0a0a0a0a';
my $OTHER = '1b2c3d4e-0000-4000-8000-0000000fffff';    # the same first 8 characters, another session
my $p = '2026-10-21';
my @rows = (
    [ "checked $p 14:02 +0300", 0, 'checked_at of begin' ],
    [ "[verified $p 14:03 +0300: git status]", 0, 'a stamp' ],
    [ 'checked 14:03 +0300', 0, 'a stamp without its date' ],
    [ 'checked 14:03', 0, 'without date and zone' ],
    [ '[verified 14:03: git status]', 0, 'the same, verified' ],
    [ 'checked 10-21 14:03', 0, 'without the year' ],
    [ "checked $p 14:03", 0, 'without the zone' ],
    [ "checked ${p}T14:03:12+03:00", 0, 'in ISO form' ],
    [ "checked $p 14:04 +0300", 1, 'a minute nobody printed' ],
    [ 'checked 14:04', 1, 'the same, short' ],
    [ 'checked 14:03 +0200', 1, 'another zone' ],
    [ "checked $p 14:03 +0200", 1, 'another zone, whole' ],
    [ "[verified $p 14:03 +0200: x]", 1, 'another zone, verified' ],
    [ 'checked 2025-10-21 14:03 +0300', 1, 'another year' ],
    [ '[verified 2025-10-21 14:03: x]', 1, 'another year, no zone' ],
    [ 'checked 13:50', 1, 'printed on another day only, short' ],
    [ 'checked 2026-10-20 13:50 +0300', 0, 'printed on another day, whole' ],
    [ "checked $p 14:06 +0300", 1, "another session's stamp" ],
    [ "checked $p 14:07 +0300", 1, 'named in a message only' ],
    [ '[verified by hand]', 0, 'no time at all: claims none', 1 ],
    [ '[checked by the test run] and checked the logs', 0, 'the same, checked; a plain word is no mark', 1 ],
    [ '[verified by the long run of the whole suite, at 14:04]', 1, 'a time far into the mark' ],
    [ '[verified at 2 pm]', 1, 'a time in another form' ],
    [ '[verified by hand], [verified 14:04: x]', 1, 'one of each', 1 ],
    [ "checked $p 14:09 +0300", 0, "in the session's own log (measure, the resume block)" ],
    [ "checked $p 14:03 +0300, checked $p 14:04 +0300", 1, 'one printed, one not' ],
);
my @steps;
for my $i (0 .. $#rows) {
    my $n = sprintf 'e0e041%02x', $i;
    my $b = T::main_body(nonce => $n, W => ["CANARY-TEXT-work: tested, $rows[$i][0]"]);
    push @steps, { call => 'hook', event => 'PostCompact', at => 600 + $i, payload => { trigger => 'auto', compact_summary => $b },
                   ctx => { detect => { verdict => 'ok', nonce => $n, scope => 'main', marker_line => 1, sentinel_from_end => 1, normalized => $b } } };
}
{
    files => [
        { path => "$S/settings.json", json => { v => 1, session_id => $T::SID, checked_at => "$p 14:02 +0300" } },
        { path => "$S/stamps.log", text => "2026-10-20T13:50:10+03:00\t2026-10-20 13:50 +0300\n${p}T14:03:10+03:00\t$p 14:03 +0300\nno stamp\n" },
        { path => '$WATCH/$SID/stamps.log', text => "${p}T14:09:10+03:00\t$p 14:09 +0300\n" },
        { path => '$ROOT/repo/lab-42/.staging/' . substr($T::SID, 0, 8) . '-0b0b0b0b/settings.json', json => { v => 1, session_id => $OTHER, checked_at => "$p 14:06 +0300" } },
        map({ { path => sprintf('$WATCH/$SID/dispatch/e0e041%02x.json', $_), json => T::dispatch(sprintf('e0e041%02x', $_), 590 + $_, tags => ['auto']) } } 0 .. $#rows),
    ],
    transcript => [ T::prompt(0, "it was checked $p 14:07 +0300"), T::boundary(599, trigger => 'auto'), T::summary(599.1) ],
    steps => [ @steps, { call => 'stop', at => 700 } ],
    expect => sub {
        my ($E) = @_;
        my %by = map { ($_->{nonce_found} => $_) } $E->rows('classic', 'postcompact');
        $E->is(($by{ sprintf 'e0e041%02x', $_ } || {})->{fabricated_check_tokens}, $rows[$_][1], "$rows[$_][2]: $rows[$_][0]") for 0 .. $#rows;
        $E->is(($by{ sprintf 'e0e041%02x', $_ } || {})->{untimed_check_marks}, $rows[$_][3] // 0, "untimed: $rows[$_][0]") for 0 .. $#rows;
    },
};
