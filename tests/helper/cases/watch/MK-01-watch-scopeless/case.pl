# MK-01: a summary marker the model wrote without its s= field is ours, not a
# foreign header. A PreCompact whose instructions hold one on its own line (an earlier summary
# pasted in) logs ci_foreign_header 0, while the instruction-marker search stays strict: no nonce
# is read from it (code always writes the instruction marker whole). Another plugin's header
# without s= is still foreign.
my $o = "\xe2\x9f\xaa";
my $c = "\xe2\x9f\xab";
my $ci = "Use this earlier summary as a guide:\n${o}$T::BRAND v1 n=0badf00d$c\n# LAB-9 old work\n${o}/$T::BRAND n=0badf00d$c";
my $other = "keep the SQL\n${o}otherplug v1 n=12345678$c";
{
    steps => [
        { call => 'hook', event => 'PreCompact', at => 1, payload => { trigger => 'manual', custom_instructions => $ci } },
        { call => 'hook', event => 'PreCompact', at => 2, payload => { trigger => 'manual', custom_instructions => $other } },
    ],
    expect => sub {
        my ($E) = @_;
        my @q = $E->rows('classic', 'precompact');
        $E->count(\@q, 2, 'two precompact rows');
        $E->is($q[0]{ci_foreign_header}, 0, 'our marker without s= is not a foreign header');
        $E->is($q[0]{ci_has_nonce}, 0, 'the instruction search stays strict: no nonce from it');
        $E->is($q[0]{ci_nonce}, undef, 'no nonce');
        $E->is($q[1]{ci_foreign_header}, 1, "another plugin's header without s= is foreign");
    },
};
