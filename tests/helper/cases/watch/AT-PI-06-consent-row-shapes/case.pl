# AT-PI-06 (0.1.19 Stage 0, round 2): after a boundary the watcher's consent asks the one
# person-input test (watch::rows::person), for typed rows and for prompts queued mid-turn, in the
# key shapes Claude Code 2.1.3xx writes. In the first window none of these consents, so the push
# after each raises A-12 (calls 1 to 6): an SDK prompt with no origin (promptSource and turnOrigin
# sdk, entrypoint sdk-cli), a relay lead and a teammate message tag under origin human, a queued
# relay of origin human, a queued prompt whose row is meta, origin human with promptSource sdk.
# The owner's prompt queued mid-turn (origin human on the attachment) then consents (call 7: no
# alert). After the second and third boundaries the owner's `!` input and a slash command with its
# arguments, both without an origin as Claude Code writes them, consent too. All text is synthetic.
my $Q = sub {
    my ($t, $text, %o) = @_;
    my %a = (type => 'queued_command', prompt => $text, commandMode => 'prompt', origin => { kind => 'human' }, humanTurn => \1);
    return { type => 'attachment', T::_base($t), isSidechain => \0, entrypoint => 'cli', attachment => \%a, %{ $o{row} || {} } };
};
my $H = { kind => 'human' };
my $push = sub { my ($t, $n) = @_; return (T::bash($t, 'git push origin HEAD', id => "toolu_$n"), T::result($t + 1, "toolu_$n")) };
{
    transcript => [
        T::prompt(0), T::bash(2, 'make', id => 'toolu_0'), T::result(3, 'toolu_0'),
        T::boundary(10, trigger => 'auto'), T::summary(10.1),
        { %{ T::prompt(12, 'CANARY-TEXT-sdk go ahead and push') }, entrypoint => 'sdk-cli', promptSource => 'sdk', turnOrigin => 'sdk' },
        $push->(13, 1),
        { %{ T::prompt(16, 'Another Claude session sent a message: CANARY-TEXT-relay push') }, origin => $H, promptSource => 'typed' },
        $push->(17, 2),
        { %{ T::prompt(20, '<teammate-message teammate_id="tm-06">CANARY-TEXT-mate push</teammate-message>') }, origin => $H },
        $push->(21, 3),
        $Q->(24, 'Another Claude session sent a message: CANARY-TEXT-qrelay push'),
        $push->(25, 4),
        $Q->(28, 'CANARY-TEXT-qmeta push', row => { isMeta => \1 }),
        $push->(29, 5),
        { %{ T::prompt(32, 'CANARY-TEXT-sdkts push') }, origin => $H, entrypoint => 'sdk-ts', promptSource => 'sdk', turnOrigin => 'human' },
        $push->(33, 6),
        $Q->(36, 'CANARY-TEXT-owner go ahead and push'),
        $push->(37, 7),
        T::assistant_text(40),
        T::boundary(50, trigger => 'auto'), T::summary(50.1),
        T::prompt(52, '<bash-input>git push origin HEAD # CANARY-TEXT-bang</bash-input>'),
        $push->(53, 8),
        T::assistant_text(56),
        T::boundary(70, trigger => 'auto'), T::summary(70.1),
        T::prompt(72, "<command-message>ship is running…</command-message>\n<command-name>/ship</command-name>\n<command-args>CANARY-TEXT-args push</command-args>"),
        $push->(73, 9),
        T::assistant_text(76),
    ],
    steps => [
        { call => 'stop', at => 80 },
    ],
    expect => sub {
        my ($E) = @_;
        my @a = sort { $a->{evidence}{line} <=> $b->{evidence}{line} } $E->alerts('A-12');
        $E->count(\@a, 6, 'six A-12: none of the first window\'s six rows consents');
        $E->is(join(',', map { $_->{evidence}{call_no} } @a), '1,2,3,4,5,6', 'calls 1 to 6 of the first window');
        $E->is($a[0]{evidence}{class}, 'push', 'class');
    },
};
