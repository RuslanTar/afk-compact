# AT-AN-47: AT-AN-46 at the end of the session: the SessionEnd hook's own pass (lib/watch/rules.pm
# a01_end) closes both settled A-01 and leaves no watch_error row.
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
my $end = watch::json::encode({ session_id => '$SID', transcript_path => '$PROJ/$SID.jsonl', cwd => '$HOME/work', hook_event_name => 'SessionEnd', reason => 'other' });
my %env = (CLAUDE_CODE_TMPDIR => '$TMP/cctmp', CLAUDE_PROJECT_DIR => '$HOME/work', STORE_TEST_CLAUDE_PID => '1111:Tue Oct 21 13:00:00 2026');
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
        { call => 'code', code => sub { watch::io::mkdir_p("$_[0]{HOME}/work"); watch::io::mkdir_p("$_[0]{TMP}/cctmp") } },
        { call => 'cli', at => 600, argv => ['hook', 'SessionEnd'], stdin => $end, stdin_vars => 1, env => \%env },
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
