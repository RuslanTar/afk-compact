# native/tests/export_rows.pl LIB SPEC WATCH: logs for cmd_report.rs: rows of every `ev` of
# watch/export_schema.pm with every field, whose values are good, odd and wrong ones of its class, in
# turn; keep-warm gaps by a drawn number; and rows the export must drop. The same files each time.
use strict;
use warnings;
use utf8;
my ($lib, $spec_file, $watch) = @ARGV;
unshift @INC, $lib;
require jsonc;
require watch::json;
require watch::export_schema;

my $seed = 20261021;
sub draw { my ($n) = @_; $seed = ($seed * 1103515245 + 12345) & 0x7fffffff; return ($seed >> 8) % $n }

# JSON texts any field may meet. (Not here: escapes of Latin-1 characters that read as UTF-8 together,
# `\u00c3\u00a9`: watch/io.rs takes them for the one character, so such an id has another hash. No row
# the plugin writes has them.)
my @ODD = ('null', 'true', 'false', '0', '1', '-1', '-0', '-0.0', '1.0', '1.5', '1.50', '1e3', '1E+16', '2.5e-3', '1e400',
    '12345678901234567', '123456789012345678', '1234567890123456789', '18446744073709551615', '0.123456789012', '0.1234567890123',
    '0.1', '100000000000000000000', '""', '"0"', '"1"', '"-0"', '"007"', '"12"', '"-12"', '"1.50"', '"1e5"', '"1e1234"', '".5"',
    '"12 "', '"1\n"', '"true"', '"false"', '"yes"', '"x"', '"ok\n"', '"Ok"', '"a_b-c9"', '"9ab"', '"a b"',
    '"' . 'a' x 32 . '"', '"' . 'a' x 33 . '"', '"\u00e9"', '"caf\u00e9 \u4e2d"', '"\ud83d\ude00"', '"a\u0000b"', '"/x/y"', '[]', '{}',
    '[1,"a",null,[2],{"b":3}]', '{"a":1,"B":2,"c c":"3","d":"x","\u00e9":0.5,"e":null}');
my %OF = (
    num => ['5', '0.25', '"0.5"'], int => ['5', '"15"', '123456789012345', '1234567890123456'], bool => [],
    nonce => ['"0a1b2c3d"', '"0A1b2c3d"', '"0a1b2c3d\n"', '12345678', '"0a1b2c3"'],
    id6 => ['"0a1b2c"', '"h12345"', '"0a1b2c-1"', '"h1234f-123"', '"0a1b2c-1234"', '"0a1b2c-"', '"h123456"', '"g12345"', '123456'],
    hex8 => ['"ffffffff"', '"fffffffg"'], hex12 => ['"0123456789ab"', '"0123456789abc"'],
    stamp => ['"2026-10-21 14:05 +0300"', '"2026-10-21 14:05 -0300"', '"2026-10-21 14:05 0300"', '"2026-10-21T14:05 +0300"'],
    ts => ['"2026-10-21T14:05:12.345+03:00"', '"2026-10-21T14:05:12Z"', '"2026-10-21T14:05:12+0300"', '"2026-10-21T14:05:12"',
           '"2026-10-21T14:05:12.1234567Z"', '"2026-10-21 14:05:12Z"', '"2026-10-21T14:05:12.Z"', '"2026-10-21T14:05:12+03:0"'],
    version => ['"2.1.300"', '"2.1.300-beta.1"', '"1.2.3.4"', '"12345.1.1"', '"1.2.3."', '"1.2.3-"', '"1.2"', '"1.2.1234567"', '1.2'],
    model => ['"claude-opus-4-8"', '"claude-x[1m]"', '"claude-x[]"', '"claude-x["', '"arn:aws:x"', '"claude/x"', '"Claude"',
              '"claude-x[123456789]"', '"claude-x[1m]y"'],
    rule => ['"A-12"', '"A-123"', '"a-12"', '"AA12"'],
    window => ['"seven_day:94"', '"arm:unknown"', '"arm:12345"', '"a-b:1"', '"arm:"', '"arm:1:2"', '":1"'],
    wsrc => ['"five_hour:peer"', '"arm:plugin"', '"arm:statusline"', '"arm:other"', '"arm:peer "'],
    hash => ['"some-id"'], actor => ['"main"', '"sub"', '"sub-unknown"', '"unattributed"', '"agent-7"'],
    slot => ['"/x/subagents/a.md"', '"subagents"', '"/x/subagentsy/compact/a"', '"unattributed/x"', '"/x/compact/a.md"', '"/x/compact"',
             '"/x/compact/"', '"compact/a"', '"/x/subagents\n"'],
    word => [], tool => ['"Read"', '"mcp"', '"mcp__srv__do"', '"mcpx"', '"read"', '"Workflow"'],
    heading => ['"preamble"', '"other"', '"main:next-steps"', '"goal"'], drop => ['"secret words"'],
);
open(my $sf, '<:raw', $spec_file) or die $!;
my $spec = watch::json::decode(do { local $/; <$sf> });
for my $k (qw(sections_main sections_subagent)) {
    for my $l (@{ $spec->{$k} }) {
        my $t = ref $l ? $l->{literal} // $l->{heading} // $l->{text} : $l;
        my $s = join '_', grep { length } ((split /[^a-z0-9]+/, lc $t)[0 .. 3]);
        push @{ $OF{heading} }, map { watch::json::encode($_) } $t, $s if defined $t;
    }
}

sub str { return watch::json::encode("$_[0]") }

# a value of a class, the i-th in its turn
sub value {
    my ($c, $i) = @_;
    my ($k, @a) = ref $c ? @$c : ($c);
    my @own = $k eq 'enum' ? (map { str($_) } @a)
            : $k eq 'pre' ? ((map { str($_) } @{ $a[0] }), (map { (str("$_:why"), str("$_:Why x"), str("$_:"), str($_)) } @{ $a[1] }), '"x:y"')
            : $k eq 'or' ? ((map { str($_) } @a[1 .. $#a]), map { value($a[0], $_) } 0 .. 5)
            : $k eq 'list' ? (map { my $n = $_; '[' . join(',', map { value($a[0], $n * 3 + $_ + $i) } 0 .. $n) . ']' } 0 .. 5)
            : $k eq 'counts' ? (map { counts($a[0] // 'word', $i + $_) } 0 .. 5)
            : $k eq 'obj' ? (map { obj($a[0], $i + 7 * $_) } 0 .. 11)
            : @{ $OF{$k} };
    my $n = $i % (@own + @ODD);
    return $n < @own ? $own[$n] : $ODD[ $n - @own ];
}
sub counts {
    my ($c, $i) = @_;
    my %h;
    for my $n (0 .. 4) {
        my $k = value($c, $i * 5 + $n);
        $h{ $k =~ /\A"/ ? $k : str($k) } = ('3', '"4"', '0.5', '"x"', 'null')[ ($n + $i) % 5 ];
    }
    return '{' . join(',', map { "$_:$h{$_}" } sort keys %h) . '}';
}
sub obj {
    my ($f, $i) = @_;
    my $j = 0;
    return '{' . join(',', (map { str($_) . ':' . value($f->{$_}, $i + 11 * $j++) } sort keys %$f), '"new_one":1', '"_own":2') . '}';
}

my $n = 0;
sub ts { my ($i) = @_; my $s = 1792580000 + $i * 7; my @t = gmtime $s; return sprintf '"%04d-%02d-%02dT%02d:%02d:%02d.%03dZ"', $t[5] + 1900, $t[4] + 1, @t[3, 2, 1, 0], $i % 1000 }
sub put { my ($f, @l) = @_; open(my $fh, '>>:raw', "$watch/$f") or die "$f: $!"; print $fh map { "$_\n" } @l; close $fh }

mkdir $watch;
my $s = watch::export_schema::schema();
my $env = watch::export_schema::envelope();
my @ev = sort keys %$s;
for my $e (0 .. $#ev) {
    my %f = (%$env, %{ $s->{ $ev[$e] } });
    delete $f{ev};
    my @f = sort keys %f;
    my @rows;
    for my $i (0 .. 47) {
        my $j = 0;
        my @kv = map { my $v = value($f{$_}, $i * 3 + 5 * $j++); str($_) . ':' . $v } @f;
        # most rows have a time that reads, so that the rows' order says something
        @kv = map { /\A"ts":/ && $i % 6 ? '"ts":' . ts($n++) : $_ } @kv;
        push @rows, '{' . join(',', "\"ev\":\"$ev[$e]\"", @kv, "\"odd_$i\":1", '"_t0":1') . '}';
    }
    put(sprintf('5a%04d-1111-4222-8333-444444444444%s', int($e / 8), ('.jsonl', '.classic.jsonl', '.alerts.jsonl')[ $e % 3 ]), @rows);
}
# keep-warm gaps
for my $k (0 .. 9) {
    my @rows;
    for my $i (0 .. 79) {
        my $ev = (qw(keep_warm_start keep_warm_send keep_warm_ping keep_warm_ping keep_warm_wait keep_warm_stop cache_after_gap))[ draw(7) ];
        my @kv = ("\"ev\":\"$ev\"", '"ts":' . ts($k * 40 + $i * (1 + draw(3))));
        push @kv, '"result":' . ('"warm"', '"late"', '"fork-miss"', '"error"', '"hit"', '"miss"', '"none"', 'null', '7')[ draw(9) ];
        push @kv, '"why":' . ('"no-idle-path"', '"user-turn"', '"cap"', '"Odd"', 'null')[ draw(5) ];
        push @kv, '"refused":' . ('true', 'false', '1', 'null')[ draw(4) ] if draw(2);
        push @kv, '"pings":' . draw(3), '"gap_s":' . ('12', '12.5', '"13"', 'null')[ draw(4) ], '"handover":' . ('true', 'false')[ draw(2) ];
        push @kv, '"resp_ts":' . ts($k * 40 + $i * 2) if draw(2);
        push @kv, '"miss_reason":' . ('"none"', '"system_changed"', '"new-one"')[ draw(3) ], '"cache_read":' . draw(1000), '"input":"' . draw(9) . '"';
        push @kv, '"plugin_version":"0.1.27"', '"cc_version":"2.1.' . draw(400) . '"';
        push @rows, '{' . join(',', @kv) . '}';
    }
    put("6b000$k-1111.jsonl", @rows);
}
# what is no row of the export, and files that are none of its logs
put('7c-odd.classic.jsonl', '{"ev":"no_such_event","x":1}', '{"ev":"No Word"}', '{"ev":["a"]}', '{"ev":""}', '{"x":1}', '[1]', 'not json', '',
    '{"ev":null,"nonce":"0a1b2c3d","trigger":"manual","ts":' . ts(3) . '}', '{"ev":"thrash","compactions":2}');
put('7c odd.jsonl', '{"ev":"thrash","compactions":2}');
put('.jsonl', '{"ev":"thrash","compactions":3}');
mkdir "$watch/8d-dir";
mkdir "$watch/8d-dir/events";
put('8d-dir/compactions.jsonl', map { '{"ev":"compaction","nonce":"0a1b2c3' . $_ . '","idle":"unknown","trigger":"auto","ts":' . ts(20 + $_) . '}' } 0 .. 5);
put('8d-dir.classic.jsonl', map { '{"ev":"compaction_boundary","nonce":"0a1b2c3' . $_ . '","idle":' . ('true', 'false', 'null')[ $_ % 3 ]
    . ',"idle_source":"mod","ts":' . ts(30 + $_) . '}' } 0 .. 4);
put('8d-dir/events/a.json', '{"ev":"smoke_pass","version":"2.1.1","check":"Mod_1","ts":' . ts(40) . '}');
put('8d-dir/events/b.json', '{"ev":"smoke_fail","version":"2.1.x","check":"a b","ts":' . ts(39) . '}');
put('8d-dir/events/c.json', '[1]');
put('8d-dir/events/d.txt', '{"ev":"thrash"}');
put('version.json', '{"lastVersion":"2.1.300","smokeDue":"2.1.x"}');
