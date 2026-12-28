# AT-AN-38 (lib/watch/supersede.pm _a09): the re-check of an older A-09 where a file is a pointer (no summary text in
# it). As the compaction's own there is nothing to compare, so the alert stays as it is, never closed by an empty text;
# as an earlier one it is passed over, and the copy with a text before it is compared; with none, the alert stays.
my $OTHER = '4d4e5f60-0000-4000-8000-00000000c0e1';
my ($c1, $c2, $c3) = ('3e3f0301', '3e3f0302', '3e3f0303');
my $aid = sub { watch::alerts::alert_id($_[0], $OTHER, @_[1 .. $#_]) };
my $alert = sub {
    my ($id, $n) = @_;
    my $r = T::row('alert', 2000, writer => 'classic', sid => $OTHER, alert_id => $id, rule => 'A-09', severity => 'critical',
                   key => { session_id => $OTHER, actor => 'main', nonce => $n },
                   evidence => { lost_U => 1, lost_D => 0, lost_X => 0, ledger_src => 'copy' });
    $r->{plugin_version} = '0.1.3';
    return $r;
};
my ($d1, $d2) = ('3e3f0311', '3e3f0312');    # another session: only a pointer before the summary
my $THIRD = '4d4e5f61-0000-4000-8000-00000000c0e2';
my $did = watch::alerts::alert_id('A-09', $THIRD, "p:$d2");
my @old = ($alert->($aid->('A-09', "p:$c2"), $c2), $alert->($aid->('A-09', "p:$c3"), $c3));
my $od = $alert->($did, $d2);
$od->{sid} = $od->{key}{session_id} = $THIRD;
my $body = sub { my ($n, $fm, @u) = @_; return "---\nkind: compact-summary\n$fm---\n" . T::main_body(nonce => $n, U => \@u) };
my $rel = sub { "repo/general/compact/2026-10-21_x_c$_[0]-" . substr($_[1], 0, 6) . '.md' };
my $copy = sub { my ($k, $n, $t) = @_; return { %{ T::row('copy', $t, writer => 'classic', result => 'saved', slot => 'main', nonce => $n,
                                                           id6 => substr($n, 0, 6), rel_path => $rel->($k, $n)) }, sid => $OTHER } };
my $pc = sub { my ($n, $t) = @_; return { %{ T::row('postcompact', $t, writer => 'classic', nonce_found => $n, scope_found => 'main', verdict => 'ok') },
                                          sid => $OTHER } };
my %got;
{
    transcript => [ T::prompt(0), T::assistant_text(5) ],
    files => [
        { path => "\$WATCH/$OTHER.classic.jsonl",
          jsonl => [ $copy->(1, $c1, 1100), $pc->($c2, 1199), $copy->(2, $c2, 1200), $pc->($c3, 1299), $copy->(3, $c3, 1300) ] },
        { path => '$ROOT/' . $rel->(1, $c1), text => $body->($c1, '', 'U-1 "CANARY-TEXT-keep"', 'U-2 "CANARY-TEXT-two"') },
        # the second compaction's file is a pointer
        { path => '$ROOT/' . $rel->(2, $c2), text => "---\nkind: compact-summary\nsummary_text: not saved\n---\nThis file holds no summary text.\n" },
        # the third summary kept both lines of the first
        { path => '$ROOT/' . $rel->(3, $c3), text => $body->($c3, '', 'U-1 "CANARY-TEXT-keep"', 'U-2 "CANARY-TEXT-two"') },
        { path => "\$WATCH/$OTHER.alerts.jsonl", jsonl => \@old },
        { path => "\$WATCH/$THIRD.classic.jsonl",
          jsonl => [ map { +{ %$_, sid => $THIRD } } $copy->(4, $d1, 1100), $pc->($d2, 1199), $copy->(5, $d2, 1200) ] },
        { path => '$ROOT/' . $rel->(4, $d1), text => "---\nkind: compact-summary\nsummary_text: not saved\n---\nThis file holds no summary text.\n" },
        { path => '$ROOT/' . $rel->(5, $d2), text => $body->($d2, '', 'U-1 "CANARY-TEXT-keep"') },
        { path => "\$WATCH/$THIRD.alerts.jsonl", jsonl => [$od] },
    ],
    steps => [
        { call => 'stop', at => 3000, ctx => { plugin_version => '0.1.4' } },
        { call => 'code', code => sub {
              $got{closed} = [ grep { ($_->{ev} // '') eq 'alert_closed' } @{ watch::io::read_jsonl("$_[0]{WATCH}/$OTHER.alerts.jsonl") } ];
              $got{third} = [ grep { ($_->{ev} // '') eq 'alert_closed' } @{ watch::io::read_jsonl("$_[0]{WATCH}/$THIRD.alerts.jsonl") } ];
          } },
    ],
    expect => sub {
        my ($E) = @_;
        my %c = map { ($_->{alert_id} => $_) } @{ $got{closed} || [] };
        $E->ok(!$c{ $aid->('A-09', "p:$c2") }, 'the A-09 of a compaction whose own file is a pointer stays as it is: nothing to compare');
        $E->ok($c{ $aid->('A-09', "p:$c3") }, 'the next one is compared with the copy before the pointer and closed: it lost nothing');
        $E->ok(!grep({ $_->{alert_id} eq $did } @{ $got{third} || [] }), 'with only a pointer before it there is nothing to compare: it stays');
    },
};
