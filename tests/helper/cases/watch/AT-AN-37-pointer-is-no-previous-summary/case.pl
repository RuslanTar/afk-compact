# AT-AN-37 (lib/watch/hooks.pm previous_summary): a pointer, the file of a compaction whose summary text is not
# saved (frontmatter `summary_text: not saved`), is no previous summary: the newest copy with a text before it is.
# A chain of three: the first copy holds U-1 and U-2, the second is a pointer, the third summary dropped U-2: one
# A-09 for it, never `nothing lost` against the pointer's one sentence.
my @n = map { sprintf('7a7c%04d', $_) } 1 .. 3;
my %U = (1 => ['U-1 "CANARY-TEXT-keep"', 'U-2 "CANARY-TEXT-two"'],
         2 => [],
         3 => ['U-1 "CANARY-TEXT-keep"']);
my %body = map { $_ => T::main_body(nonce => $n[$_ - 1], U => $U{$_}) } 1 .. 3;
my %copy = (%body, 2 => "This file holds no summary text.\n");
my %fm = (2 => "summary_text: not saved\n");
my $rel = sub { sprintf('repo/general/compact/2026-10-21_13-5%d-00_1b2c3d4e_c%d-%s.md', $_[0], $_[0], substr($n[$_[0] - 1], 0, 6)) };
my $copy = sub {
    my ($k, $t) = @_;
    return ({ call => 'code', code => sub { main::write_file("$_[0]{ROOT}/" . $rel->($k), "---\nkind: compact-summary\n" . ($fm{$k} // '') . "---\n$copy{$k}", 0400) } },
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
    files => [ map { { path => "\$WATCH/\$SID/dispatch/$n[$_].json", json => T::dispatch($n[$_], 10 + 100 * $_) } } 0 .. 2 ],
    transcript => [ T::prompt(0), T::assistant_text(1) ],
    steps => [
        $copy->(1, 5),
        $copy->(2, 112),
        $post->(3, 211), $copy->(3, 212),
        { call => 'stop', at => 1000 },
    ],
    expect => sub {
        my ($E) = @_;
        my %p = map { (($_->{nonce_found} // '') => $_->{ledger} || {}) } $E->rows('classic', 'postcompact');
        $E->is(join(' ', map { $p{ $n[2] }{$_} // 'undef' } qw(ledger_src lost_U)), 'copy 1', 'compared with the first copy, past the pointer');
        my @a = $E->alerts('A-09');
        $E->count(\@a, 1, 'one A-09 for the rule the third summary lost');
        $E->is($a[0]{key}{nonce}, $n[2], 'for the third compaction') if @a;
    },
};
