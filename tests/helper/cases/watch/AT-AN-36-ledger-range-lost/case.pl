# AT-AN-36 (rulings design §10, T3, the watcher half): A-09 counts the U ids of an id range or a
# pointer line as lost. The first copy holds U-1 to U-8 in full; the next summary writes them as
# `U-1 to U-3: unchanged; full text in the handoff`, an en-dash range, a `through` range and a
# pointer line for one id (`U-8: unchanged; see handoff`). None of those lines holds an id, so all
# eight are lost (lost_U 8, carried 0, one A-09 critical). On 0.1.17 the `to`, `through` and
# en-dash ranges counted their first id as an entry and their last as carried, and the pointer line
# held U-8, so only U-2 read as lost: the watcher showed lost_U 1 for a summary that kept no line.
my @n = map { sprintf('6c6d%04d', $_) } 1 .. 2;
my @full = map { sprintf('U-%d "CANARY-TEXT-rule-%d"', $_, $_) } 1 .. 8;
my %U = (1 => \@full,
         2 => ['U-1 to U-3: unchanged; full text in the handoff', "U-4\xe2\x80\x93U-5: unchanged",
               'U-6 through U-7 each unchanged; full text in the handoff', 'U-8: unchanged; see handoff']);
my %body = map { $_ => T::main_body(nonce => $n[$_ - 1], U => $U{$_}) } 1 .. 2;
my $rel = sub { sprintf('repo/general/compact/2026-10-21_13-5%d-00_1b2c3d4e_c%d-%s.md', $_[0], $_[0], substr($n[$_[0] - 1], 0, 6)) };
my $copy = sub {
    my ($k, $t) = @_;
    return ({ call => 'code', code => sub { main::write_file("$_[0]{ROOT}/" . $rel->($k), "---\nkind: compact-summary\n---\n$body{$k}", 0400) } },
            { call => 'append', path => '$WATCH/$SID.classic.jsonl',
              rows => [ T::row('copy', $t, writer => 'classic', result => 'saved', slot => 'main', nonce => $n[$k - 1], rel_path => $rel->($k)) ] });
};
my $post = sub {
    my ($k, $t) = @_;
    return { call => 'hook', event => 'PostCompact', at => $t, payload => { trigger => 'auto', compact_summary => $body{$k} },
             ctx => { detect => { verdict => 'ok', nonce => $n[$k - 1], scope => 'main', marker_line => 1, sentinel_from_end => 1,
                                  normalized => $body{$k} } } };
};
{
    files => [ map { { path => "\$WATCH/\$SID/dispatch/$n[$_].json", json => T::dispatch($n[$_], 10 + 100 * $_) } } 0 .. 1 ],
    transcript => [ T::prompt(0), T::assistant_text(1) ],
    steps => [
        $copy->(1, 5),
        $post->(2, 111), $copy->(2, 112),
        { call => 'stop', at => 1000 },
    ],
    expect => sub {
        my ($E) = @_;
        my %p = map { (($_->{nonce_found} // '') => $_->{ledger} || {}) } $E->rows('classic', 'postcompact');
        my $l2 = $p{ $n[1] } || {};
        $E->is(join(' ', map { $l2->{$_} // 'undef' } qw(ledger_src lost_U lost_D renumbered carried)), 'copy 8 0 0 0',
               'ranges and pointer lines hold none of their ids: all eight U lines lost');
        my @a = $E->alerts('A-09');
        $E->count(\@a, 1, 'one A-09');
        $E->is($a[0]{severity}, 'critical', 'a lost U line is critical') if @a;
        $E->is($a[0]{evidence}{lost_U}, 8, 'lost_U 8') if @a;
    },
};
