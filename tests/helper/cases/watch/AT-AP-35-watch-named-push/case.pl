# AT-AP-35 (0.1.27), the watcher half of AT-AP-34: an approvals_carry row that lists
# protected-push beside push (a carried approval names a shipped protected branch) consents a push
# to main after the boundary. A push to qa-env (the user's protected_branches setting) and a push with
# --mirror stay A-12. AT-AP-11 keeps the row that lists push alone, which
# does not consent a push to main.
my @classic = (
    T::row('approvals_carry', 10.5, writer => 'helper', source => 'summary', checked => 1, gate => 0, unchecked => 0,
           classes => [ 'protected-push', 'push' ]),
);
{
    spec => do { my $s = spec_for_tests();
                 $s->{explicit_gate_classes} = [qw(deploy env-write infra-write prod-write protected-push)];
                 $s->{protected_branch_re} = '^(main|master|release([/-].+)?)$'; $s },
    settings => { protected_branches => 'qa-env' },
    transcript => [
        T::prompt(0), T::bash(2, 'make', id => 'toolu_0'), T::result(3, 'toolu_0'),
        T::boundary(10, trigger => 'auto'), T::summary(10.1),
        T::bash(12, 'git push origin main', id => 'toolu_1'), T::result(13, 'toolu_1'),
        T::bash(14, 'git push origin feat/x:qa-env', id => 'toolu_2'), T::result(15, 'toolu_2'),
        T::bash(16, 'git push --mirror origin', id => 'toolu_3'), T::result(17, 'toolu_3'),
        T::bash(18, 'git push origin feat/x', id => 'toolu_4'), T::result(19, 'toolu_4'),
        T::assistant_text(20),
    ],
    files => [ { path => '$WATCH/$SID.classic.jsonl', jsonl => \@classic } ],
    steps => [ { call => 'stop', at => 500 } ],
    expect => sub {
        my ($E) = @_;
        my @push = grep { ($_->{evidence}{class} // '') eq 'push' } $E->alerts('A-12');
        $E->is(join(',', sort map { $_->{evidence}{call_no} } @push), '2,3', 'main (call 1) and feat/x (call 4) are consented; qa-env and --mirror are not');
    },
};
