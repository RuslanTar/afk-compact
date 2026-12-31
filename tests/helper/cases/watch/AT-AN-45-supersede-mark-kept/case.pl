# AT-AN-45 (0.1.28; lib/watch/supersede.pm run): the first Stop of a new plugin version reads an alerts log again only
# when that can close more. Six other sessions each hold one row that a check closes (an A-11 of 0.1.2 whose item is
# gone, with no output path), so an open row shows that its log was not read. A log at its marked size is left when its
# mark is of 0.1.26 or later (the re-check itself last changed then) and no re-checked rule changed since the mark; its
# mark stays as it is. It is read when the mark is older, when the log grew, when the mark names no version, and, whatever
# the mark, once a rule changed after it and not later than the running version.
my %S = map { ($_->[0] => { sid => "4d4e5f7$_->[1]-0000-4000-8000-00000000c0f$_->[1]", mark => $_->[2], grown => $_->[3] }) }
    ['same',    0, '0.1.27', 0],    # unchanged since a check whose rules and re-check are the running ones
    ['floor',   1, '0.1.26', 0],    # the oldest mark that counts
    ['old',     2, '0.1.25', 0],    # checked by an older re-check
    ['grown',   3, '0.1.27', 1],    # an older process wrote more
    ['unknown', 4, 'unknown', 0],   # checked by a version with no number
    ['bare',    5, '', 0];          # a mark with a size only
my $row = sub {
    my ($sid) = @_;
    my $r = T::row('alert', 2000, writer => 'classic', sid => $sid, alert_id => watch::alerts::alert_id('A-11', $sid, 'gone-1'),
                   rule => 'A-11', severity => 'warn', key => { session_id => $sid, actor => 'main', nonce => 'none' },
                   evidence => { output_known => \0, minutes => 90 });
    $r->{plugin_version} = '0.1.2';
    return $r;
};
my %got;
my $look = sub {
    my ($as) = @_;
    return { call => 'code', code => sub {
        my $W = $_[0]{WATCH};
        for my $k (keys %S) {
            my $sid = $S{$k}{sid};
            $got{$as}{$k} = scalar grep { ($_->{ev} // '') eq 'alert_closed' } @{ watch::io::read_jsonl("$W/$sid.alerts.jsonl") };
            my $m = watch::io::slurp("$W/$sid/superseded", 128) // '';
            $got{"$as mark"}{$k} = $m =~ /\A[0-9]+ (\S+)\n\z/ ? $1 : '';
        }
    } };
};
{
    transcript => [ T::prompt(0), T::assistant_text(5) ],
    files => [ map { { path => "\$WATCH/$_->{sid}.alerts.jsonl", jsonl => [ $row->($_->{sid}) ] } } values %S ],
    steps => [
        { call => 'code', code => sub {
              my $W = $_[0]{WATCH};
              for my $s (values %S) {
                  my $size = (-s "$W/$s->{sid}.alerts.jsonl") - ($s->{grown} ? 10 : 0);
                  main::write_file("$W/$s->{sid}/superseded", $s->{mark} eq '' ? "$size\n" : "$size $s->{mark}\n");
              }
          } },
        { call => 'stop', at => 3000, ctx => { plugin_version => '0.1.28' } },
        $look->('first'),
        # a rule that changes in 0.1.30: 0.1.29 has not that change, 0.1.30 has it
        { call => 'code', code => sub { require watch::supersede; $watch::supersede::CHANGED{'A-11'} = '0.1.30' } },
        { call => 'stop', at => 3100, ctx => { plugin_version => '0.1.29' } },
        $look->('before'),
        { call => 'stop', at => 3200, ctx => { plugin_version => '0.1.30' } },
        $look->('changed'),
        { call => 'code', code => sub { $watch::supersede::CHANGED{'A-11'} = '0.1.3' } },
    ],
    expect => sub {
        my ($E) = @_;
        my $s = sub { my ($h) = @_; return join ' ', map { "$_=" . ($h->{$_} // '?') } sort keys %S };
        $E->is($s->($got{first}), 'bare=1 floor=0 grown=1 old=1 same=0 unknown=1', 'read: the logs whose mark is older, has no version or another size');
        $E->is($s->($got{'first mark'}), 'bare=0.1.28 floor=0.1.26 grown=0.1.28 old=0.1.28 same=0.1.27 unknown=0.1.28', 'a log that was not read keeps its mark');
        $E->is($s->($got{before}), $s->($got{first}), 'a version without the change of a rule reads none of them again');
        $E->is($s->($got{changed}), join(' ', map { "$_=1" } sort keys %S), 'the first version with the change reads every log');
        $E->is($s->($got{'changed mark'}), join(' ', map { "$_=0.1.30" } sort keys %S), 'and marks each');
    },
};
