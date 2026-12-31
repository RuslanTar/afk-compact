# AT-AN-46: several A-01 are open and more than one is settled at one Stop. Closing the first replaces
# the list of open alerts, so the walk over them must hold its own copy of it (Perl died with "Use of
# freed value in iteration", or read a freed row): both whose copy was saved late are closed at that
# Stop, the third stays open, and no watch_error row says that the run was dropped.
my @n = ('7a7c0001', '7a7c0002', '7a7c0003');
my $post = sub { my ($n, $t) = @_;
                 return T::row('postcompact', $t, writer => 'classic', nonce_found => $n, scope_found => 'main', verdict => 'ok', trigger => 'auto') };
my $roll = sub { my ($n, $t) = @_;
                 return T::row('compaction', $t, writer => 'helper', actor => 'main', nonce => $n, trigger => 'auto', verdict => 'ok',
                               channel => 'mod-hook', copy => 'failed:disk', precomputed => \0) };
my $late = sub { my ($n, $t) = @_;
                 return T::row('copy', $t, writer => 'helper', result => 'late', slot => 'main', nonce => $n, id6 => substr($n, 0, 6),
                               rel_path => "repo/general/compact/x_c1-" . substr($n, 0, 6) . '.md') };
my @first;
{
    files => [
        (map { { path => "\$WATCH/\$SID/dispatch/$n[$_].json", json => T::dispatch($n[$_], 99 + 100 * $_) } } 0 .. 2),
        { path => '$WATCH/$SID.classic.jsonl',
          jsonl => [ T::row('config_note', 1, writer => 'helper', key => 'relaunch_auto', note => 'settings-file-only'),
                     map { $post->($n[$_], 101 + 100 * $_) } 0 .. 2 ] },
        { path => '$WATCH/$SID/compactions.jsonl', jsonl => [ map { $roll->($n[$_], 101 + 100 * $_) } 0 .. 2 ] },
    ],
    transcript => [ T::prompt(0), T::assistant_text(5),
                    map({ (T::boundary(100 + 100 * $_, uuid => "b-two-$_", trigger => 'auto'), T::summary(100.1 + 100 * $_)) } 0 .. 2),
                    T::prompt(400) ],
    steps => [
        { call => 'stop', at => 500 },
        { call => 'code', code => sub {
              @first = map { $_->{key}{nonce} } grep { ($_->{rule} // '') eq 'A-01' && ($_->{ev} // '') eq 'alert' }
                       @{ watch::io::read_jsonl("$_[0]{WATCH}/$T::SID.alerts.jsonl") };
          } },
        { call => 'append', path => '$WATCH/$SID.classic.jsonl', rows => [ $late->($n[0], 550), $late->($n[1], 551) ] },
        { call => 'stop', at => 600 },
    ],
    expect => sub {
        my ($E) = @_;
        $E->is(join(',', @first), join(',', @n), 'the first Stop raises an A-01 for each of the three failed copies');
        my %c = map { ($_->{alert_id} => $_->{reason}) } $E->rows('alerts', 'alert_closed');
        my %id = map { ($_->{key}{nonce} => $_->{alert_id}) } $E->alerts('A-01');
        $E->is($c{ $id{ $n[$_] } // '' }, 'resolved: copy saved', 'A-01 ' . ($_ + 1) . ', whose copy was saved late, is closed') for 0, 1;
        $E->ok(!exists $c{ $id{ $n[2] } // '' }, 'the third, with no saved copy, stays open');
        $E->count([ $E->rows('classic', 'watch_error') ], 0, 'no watch_error row: the run is not dropped');
    },
};
