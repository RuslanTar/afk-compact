# AT-AP-35 (0.1.27), the watcher half of AT-AP-34: an approvals_carry row whose `push_to` holds the
# hash of main consents an ordinary push to main after the boundary, and nothing else on a protected
# branch: no other branch, no delete, no force, no second destination, no push of every branch, none
# to a branch of the user's protected_branches setting, and none beside a push in a second shell. A row
# that lists push alone, as an approval of feat/x that only mentions main writes it, consents no push
# to main. The commands are transcript text; none is run.
my $main = '0d6e4079e367';    # the first 12 hex digits of sha256("main")
my @quiet = (
    'git push origin main', 'cd /x/repo && git push -u origin HEAD:main 2>&1 | tail -n 5', 'git push upstream main',
    'git push origin feat/x', "git add a.rb && git commit -m 'fix the retry' && git push origin main",
);
my @alert = (
    'git push origin staging', 'git push origin release/1.2', 'git push origin main staging',
    'git push origin main && git push origin release/1.2', 'git push origin :main', 'git push --delete origin main',
    'git push -d origin main', 'git push origin :release', 'git push -fu origin main', 'git push --forc origin main',
    'git push --all origin', 'git push --al origin', 'git push --mirr origin', "git push origin 'refs/heads/*:refs/heads/*'",
    'git push origin feat/x:qa-env', 'git push heroku main', 'git push --force origin main', 'git push origin +main',
    "git push origin main; sh -c 'git push -d origin main'",
);
# One boundary with its own row and one command each (A-12 reads the first calls after a boundary);
# the last two boundaries have the row without push_to.
my @all = ((map { [ $_, 'quiet', $main ] } @quiet), (map { [ $_, 'alert', $main ] } @alert),
           [ 'git push origin feat/x', 'quiet' ], [ 'git push origin main', 'alert' ]);
my (@rows, @classic);
for my $i (0 .. $#all) {
    my $t = 100 * ($i + 1);
    push @rows, T::boundary($t, trigger => 'auto'), T::summary($t + 0.1), T::bash($t + 2, $all[$i][0], id => "toolu_$i"),
        T::result($t + 3, "toolu_$i"), T::assistant_text($t + 4);
    push @classic, T::row('approvals_carry', $t + 0.5, writer => 'helper', source => 'summary', checked => 1, gate => 0,
                          unchecked => 0, classes => ['push'], ($all[$i][2] ? (push_to => [ $all[$i][2] ]) : ()));
}
{
    spec => do { my $s = spec_for_tests();
                 $s->{explicit_gate_classes} = [qw(deploy env-write infra-write prod-write protected-push)];
                 $s->{protected_branch_re} = '^(main|master|staging|releases?([/-].+)?)$'; $s },
    settings => { protected_branches => 'qa-env' },
    transcript => [ T::prompt(0), @rows ],
    files => [ { path => '$WATCH/$SID.classic.jsonl', jsonl => \@classic } ],
    steps => [ { call => 'stop', at => 100 * @all + 50 } ],
    expect => sub {
        my ($E) = @_;
        my %hit = map { int(($_->{evidence}{line} - 2) / 5) => 1 } $E->alerts('A-12');
        $E->is($hit{$_} ? 'alert' : 'quiet', $all[$_][1], $all[$_][0] . ($all[$_][2] ? '' : ' (a row without push_to)')) for 0 .. $#all;
    },
};
