# AT-AN-37: a continue whose mod row says what it follows (`after`: planned, pause, handoff, native or restart)
# is one the plugin meant to send. No A-27 for it (no nudge comes before a planned compaction or a
# pause's end, nor any of the plugin's after Claude Code compacted inside a nudged turn), and a pause's end after two failed summaries raises no A-19. Real faults still do: a
# continue with no row of its own (one row explains one continue), one whose row names nothing it
# follows, and one that is not a pause's end right after two failed summaries. The export keeps `after`,
# and the report counts such continues apart from the nudge-driven compactions.
my @n = map { sprintf('0c1b%04x', $_) } 1 .. 5;
my $pc = sub {
    my ($n, $at, $v) = @_;
    return { call => 'hook', event => 'PostCompact', at => $at, payload => { trigger => 'auto', compact_summary => T::main_body(nonce => $n) },
             ctx => { detect => { verdict => $v, nonce => $n, scope => 'main', marker_line => 1, sentinel_from_end => 0,
                                  normalized => T::main_body(nonce => $n) } } };
};
my $cont = sub { my ($t, %f) = @_; return T::row('continue', $t, result => 'submitted', continues_last_hour => 1, %f) };
my @after = ($cont->(109.9, after => 'planned'), $cont->(159.9, after => 'native'), $cont->(309.8, after => 'pause'), $cont->(409.9), $cont->(509.9, after => 'handoff'));
my (%line, @rows, %got);
my $add = sub { my ($name, $r) = @_; push @rows, $r; $line{$name} = scalar @rows; };
$add->(prompt => T::prompt(0));
my $compact = sub { my ($i, $t) = @_; $add->("b$i" => T::boundary($t, uuid => "b-$i", trigger => 'auto')); $add->("s$i" => T::summary($t + 0.1)); };
$compact->(1, 100);
$add->(planned => T::continue_row(110));
$add->(a1 => T::assistant_text(112));
$add->(norow => T::continue_row(115));                 # the planned row explains the one before it only
$add->(a2 => T::assistant_text(116));
$add->(native => T::continue_row(160));                # after a compaction of Claude Code's own inside a nudged turn
$add->(a2b => T::assistant_text(161));
$compact->(2, 200);
$compact->(3, 300);
$add->(pause => T::continue_row(310));                 # two failed summaries, then the pause ended
$add->(a3 => T::assistant_text(312));
$compact->(4, 400);
$add->(bare => T::continue_row(410));                  # its row names nothing it follows, and two failed again
$add->(a4 => T::assistant_text(412));
$compact->(5, 500);
$add->(handoff => T::continue_row(510));               # not a pause's end, after two failed summaries
$add->(a5 => T::assistant_text(512));
{
    files => [
        map({ { path => "\$WATCH/\$SID/dispatch/$n[$_].json", json => T::dispatch($n[$_], 100 * ($_ + 1) - 1) } } 0 .. $#n),
        { path => '$WATCH/$SID.classic.jsonl', jsonl => [ T::row('config_note', 1, writer => 'helper', key => 'relaunch_auto', note => 'settings-file-only') ] },
        { path => '$WATCH/$SID.jsonl', jsonl => \@after },
    ],
    transcript => \@rows,
    steps => [ $pc->($n[0], 101, 'ok'), map({ $pc->($n[$_], 100 * ($_ + 1) + 1, 'unshaped') } 1 .. 4), { call => 'stop', at => 600 },
        { call => 'code', code => sub {
              require watch::export;
              my $X = { hash => sub { 'h' x 12 }, dropped => {}, headings => {} };
              $got{after} = [ map { watch::export::transform_row({ %{ $cont->(1, after => $_) } }, $X)->{after} } qw(planned pause handoff restart native) ];
          } } ],
    expect => sub {
        my ($E) = @_;
        my @a27 = sort { $a <=> $b } map { $_->{evidence}{line} } $E->alerts('A-27');
        $E->is(join(',', @a27), join(',', @line{qw(norow bare)}), 'A-27: only the continue with no row of its own and the one whose row names nothing');
        my @a19 = sort { $a <=> $b } map { $_->{evidence}{line} } grep { $_->{evidence}{continue_after_halt_cond} } $E->alerts('A-19');
        $E->is(join(',', @a19), join(',', @line{qw(bare handoff)}), 'A-19: not the pause\'s end, but any other continue after two failed summaries');
        $E->is(join(',', @{ $got{after} }), 'planned,pause,handoff,restart,native', 'the export keeps what a continue follows');
    },
};
