# AT-AN-40: with no mod row and native_window_tokens unset, the watcher's window is the one Claude Code's settings
# name for the running model, as the mod reads it (config.ts windowSetting): the highest file that names one
# decides, and in one file modelSettings.<model>.autoCompactWindow (where /autocompact saves) comes before the
# top-level autoCompactWindow. The model is the one of the newest main reply in the transcript.
my $M = 'claude-opus-5-5';
my $set = sub { my ($path, $json) = @_; return { call => 'code', code => sub { watch::io::mkdir_p("$_[0]{HOME}/work/.claude"); main::write_file(main::sub_vars($path, $_[0]), "$json\n") } } };
my $user = sub { return $set->('$HOME/.claude/settings.json', $_[0]) };
my $n = 0;
my @want;
my @steps;
# a compaction under the settings before it: `reply` the model of the reply before it
my $c = sub {
    my ($want, $why, %o) = @_;
    my $t = 100 + 200 * $n++;
    push @want, [ "b-$n", $want, $why ];
    push @steps, { call => 'append', rows => [ T::assistant_text($t - 5, model => $o{model} // $M), ($o{after} ? @{ $o{after} } : ()),
                                               T::boundary($t, uuid => "b-$n", trigger => 'auto', preTokens => 250000), T::summary($t + 0.1), T::prompt($t + 50) ] },
                 { call => 'stop', at => $t + 100 };
};
push @steps, $user->(qq({"autoCompactWindow": 200000}));
$c->('triggers-off', 'the top-level value: a small window');
push @steps, $user->(qq({"autoCompactWindow": 200000, "modelSettings": {"$M": {"autoCompactWindow": 800000}}}));
$c->('below-target', "the model's own value before the top-level one");
$c->('below-target', 'the dated and [1m] spellings are the same model', model => "$M-20270101[1m]");
$c->('triggers-off', "another model: the top-level value", model => 'claude-haiku-5-5');
$c->('below-target', "a subagent's or a synthetic reply after it does not name the model",
     after => [ { %{ T::assistant_text(0, model => 'claude-haiku-5-5') }, isSidechain => \1 }, T::assistant_text(0, model => '<synthetic>') ]);
push @steps, $user->(qq({"autoCompactWindow": 200000, "modelSettings": {"$M": {"autoCompactWindow": "auto"}}}));
$c->('-', 'auto: the window tuned for the model, which the watcher does not know');
push @steps, $user->(qq({"autoCompactWindow": 200000, "modelSettings": {"$M": {"autoCompactWindow": true}}}));
$c->('-', 'no number: none');
push @steps, $user->(qq({"modelSettings": {"$M": {"autoCompactWindow": 800000}}})), $set->('$HOME/work/.claude/settings.json', qq({"autoCompactWindow": 200000}));
$c->('triggers-off', 'a higher file decides, also with its top-level value');
push @steps, $set->('$HOME/work/.claude/settings.json', qq({"modelSettings": {"$M": {"effortLevel": "high"}}}));
$c->('below-target', 'a higher file that names no window does not');
{
    files => [ { path => '$WATCH/$SID.classic.jsonl', jsonl => [ T::row('config_note', 1, writer => 'helper', key => 'relaunch_auto', note => 'settings-file-only') ] } ],
    transcript => [ T::prompt(0), T::assistant_text(5) ],
    steps => \@steps,
    expect => sub {
        my ($E) = @_;
        my %b = map { ($_->{uuid} => $_) } $E->boundaries;
        $E->is(($b{ $_->[0] } || {})->{band_position} // '-', $_->[1], $_->[2]) for @want;
    },
};
