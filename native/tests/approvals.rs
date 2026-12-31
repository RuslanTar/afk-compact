//! The approvals reader (src/skills) against the Perl it ports (lib/skills/approvals.pm, transcript.pm,
//! git.pm), through `store __test approvals`. The driver below, a Perl script, lays each case of
//! tests/helper/cases/skills out as the case runner does, asks both sides and prints what differs:
//!
//! - every `measure --compact --copy` call of those cases: the lines and the approvals_carry row;
//! - every text of the cases through the readers one by one;
//! - every pattern those calls made, over the same texts: Perl's spans against rx.rs's.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Command;

mod common;

const DRIVER: &str = r##"
use strict; use warnings; use utf8;
use JSON::PP (); use File::Path (); use Cwd ();
my ($ROOT, $STORE, $W, $ALL) = @ARGV;
my $P; BEGIN { $P = "$ARGV[0]/plugin"; unshift @INC, "$P/helper/lib"; }
umask 077;
require testgate;
{ no warnings 'once'; $testgate::IN_PROCESS = 1; }
require "$_.pm" for qw(util jsonc sha ctx spec settings paths roots log rc identity lock nonce git gsd queue bucket frontmatter
    secrets dispatch transcript sessions sidecar copies args userre);
ctx::init("$P/helper");
require skills::approvals;
my ($fn) = util::text(util::read_file("$P/helper/cmd/measure.pl")) =~ /^(sub _approvals \{.*?^\})/ms;
eval "package cmd_measure; use strict; use warnings; use utf8; $fn; 1" or die $@;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical->allow_nonref;
my $SID = '11111111-2222-4333-8444-555555555555';
my ($calls, $bad, %text, %act, %pat) = (0, 0);
# two answers are the same JSON, however U+2028 is written
sub same { my ($p, $r) = map { $_ // '' } @_; return $p ne '' && ($p eq $r || $js->encode($js->decode($p)) eq $js->encode($r eq '' ? undef : $js->decode($r))) }
sub differs { my ($what, $p, $r) = @_; $bad++; print "$what\n  perl $p\n  rust $r\n" if $bad <= 20 }

sub b { my ($s) = @_; return undef unless defined $s; $s = "$s"; utf8::encode($s) if utf8::is_utf8($s); utf8::decode($s); return $s }
sub set { return [ map { b($_) } sort keys %{ $_[0] || {} } ] }
sub t { return $_[0] ? JSON::PP::true() : JSON::PP::false() }
sub nums { return [ map { 0 + $_ } sort { $a <=> $b } @_ ] }
my @texts;
sub spans {
    my ($re, $x) = @_;
    my (@all, @off);
    # places in the buffer: a character of a text beyond ASCII is several bytes
    if ($x =~ /[^\x00-\x7f]/) { my $n = 0; for my $c (split //, $x) { push @off, $n; utf8::encode($c); $n += length $c } push @off, $n }
    while ($x =~ /$re/g) { push @all, [ map { defined $-[$_] ? [ map { @off ? $off[$_] : 0 + $_ } $-[$_], $+[$_] ] : undef } 0 .. $#+ ] }
    return \@all;
}
my %OP = (
    texts => sub { my ($cwd, @x) = @_; pop @x; @texts = @x; return undef },
    spans => sub {
        my ($f, $s) = @_[1, 2];
        my $re = $f ? qr/(?$f)$s/ : qr/$s/;
        return [ map { my $l = spans($re, $texts[$_]); @$l ? [ $_, $l ] : () } 0 .. $#texts ];
    },
    english => sub { b(skills::approvals::_english($_[1])) },
    stem => sub { b(transcript::stem($_[1])) },
    plain => sub { b(skills::approvals::_plain_words($_[1])) },
    sentences => sub { [ map { [ defined $_->[0] ? 0 + $_->[0] : undef, b($_->[1]) ] } skills::approvals::_sentences($_[1]) ] },
    risky => sub { git::risky($_[1]) },
    words => sub { b(join "\x02", map { join "\x01", @$_ } git::words($_[1], $_[2] ne '')) },
    names => sub { my $n = skills::approvals::_names($_[1], $_[0]); return { mr => nums(keys %{ $n->{mr} || {} }), map { $_ => set($n->{$_}) } qw(branch remote repo) } },
    asking => sub { my @r = skills::approvals::_asking($_[1], $_[2] eq 'item' ? 'item' : ''); return @r ? [ b($r[0]), t($r[1]), b($r[2]) ] : undef },
    deny => sub { [ map { b($_) } skills::approvals::_deny_bash($_[2]) ] },
    classes => sub {
        my ($cwd, $act, $tgt) = @_;
        my $e = { action => $act, targets_text => $tgt, targets => [ grep { /\S/ } split /,\s+/, $tgt ] };
        my $c = skills::approvals::classes($e, $cwd);
        my $l = sub { [ map { b($_) } @{ $_[0] } ] };
        my $o = $c->{ord};
        return { gate => b($c->{gate}), loose => t($c->{loose}), mine => $l->($c->{mine}), outward => $l->($c->{outward}), plain => t($c->{plain}),
                 prod => $c->{prod}, to => $c->{to} ? $l->($c->{to}) : undef, verbs => $l->(skills::approvals::_verbs_of($e)),
                 ord => $o ? { acts => set($o->{acts}), bare => $l->($o->{bare}), ids => nums(@{ $o->{ids} }), remote => b($o->{remote}),
                               src => $l->($o->{src}), tag => set($o->{tag}), to => $l->($o->{to}) } : undef };
    },
    lines => sub {
        my ($cwd, $copy, $tr, $sid) = @_;
        rc::init(sid => $sid, writer => 'helper', flags => {});
        my $l = cmd_measure::_approvals($sid, $cwd, map { my $x = $_; utf8::encode($x); $x } $copy, $tr);
        return [ map { b($_) } skills::approvals::protected_line(), @$l ];
    },
);

sub spew { my ($p, $t) = @_; File::Path::make_path(util::dirname($p)); open(my $h, '>:raw', $p) or die "$p: $!"; utf8::encode($t); print $h $t; close $h }
sub rows {
    my ($watch, $sid) = @_;
    my @l = grep { /"approvals_carry"/ } split /\n/, util::read_file("$watch/$sid.classic.jsonl") // '';
    return map { my $r = $js->decode($_); delete @$r{qw(ts pid cc_version)}; $js->encode($r) } @l;
}
# a process of its own for each side, with this environment: (request lines) -> (answer lines)
sub ask {
    my ($env, $dir, $side, @l) = @_;
    my ($in, $out) = ("$W/in", "$W/out");
    open(my $h, '>:raw', $in) or die; print $h map { "$_\n" } @l; close $h;
    my $pid = fork // die;
    if (!$pid) {
        %ENV = %$env;
        chdir $dir;
        open(STDIN, '<:raw', $in); open(STDOUT, '>:raw', $out);
        exec($STORE, '__test', $side, '--root', $ROOT) if $side;
        userre::limits(0.5, 0.6);
        rc::init(sid => $SID, writer => 'helper', flags => {});
        while (my $l = <STDIN>) {
            my $j = $js->decode($l);
            my @a = @{ $j->{in}{args} };
            my $cwd = $j->{in}{cwd}; utf8::encode($cwd);
            my $r = eval { $OP{ $j->{in}{op} }->($cwd, (map { my $x = $_; utf8::encode($x); util::text($x) } @a), $j->{in}{sid}) };
            print $js->encode($@ ? { error => "$@" } : { id => $j->{id}, out => $r }), "\n";
        }
        close STDOUT;
        require POSIX; POSIX::_exit(0);
    }
    waitpid $pid, 0;
    return split /\n/, util::read_file($out);
}
sub request { my ($op, $cwd, $sid, @a) = @_; return $js->encode({ id => 'x', in => { op => $op, cwd => $cwd, sid => $sid, args => \@a } }) }

my %V;
sub fill {
    my ($x) = @_;
    return { map { fill($_) => fill($x->{$_}) } keys %$x } if ref $x eq 'HASH';
    return [ map { fill($_) } @$x ] if ref $x eq 'ARRAY';
    $x =~ s/\$(SID8|[A-Z][A-Z0-9_]*)/$V{$1} \/\/ "\$$1"/ge if defined $x && !ref $x;
    return $x;
}
sub git_in { my ($env, $dir, @a) = @_; local %ENV = %$env; open(my $h, '-|', 'git', '-C', $dir, @a) or die; my $o = do { local $/; <$h> } // ''; close $h; $o =~ s/\s+\z//; return $o }
sub lay {
    my ($x, $env) = @_;
    $x = fill($x);
    # only inside this run's folder: a path that names a captured value of a step not run here stays unwritten
    return if grep { defined && index($_, "$W/") != 0 } @$x{qw(at write mkdir rename)};
    if (my $r = $x->{repo}) {
        my $at = $x->{at};
        File::Path::make_path($at);
        git_in($env, $at, 'init', '-q', '-b', $r->{base} // 'main');
        for my $c (@{ $r->{commits} || [ { files => { 'README.md' => "seed\n" } } ] }) {
            spew("$at/$_", $c->{files}{$_}) for keys %{ $c->{files} || {} };
            git_in($env, $at, 'add', '-A');
            git_in($env, $at, 'commit', '-q', '--allow-empty', '-m', $c->{msg} // 'commit');
        }
        git_in($env, $at, 'checkout', '-q', '-b', $r->{branch}) if ($r->{branch} // 'main') ne ($r->{base} // 'main');
    }
    elsif ($x->{git}) { my $o = git_in($env, $x->{cwd} // $V{TMP}, @{ $x->{git} }); $V{ $x->{var} } = $o if $x->{var} }
    elsif ($x->{write}) { spew($x->{write}, $x->{content} // join('', map { b($js->encode($_)) . "\n" } @{ $x->{jsonl} })) }
    elsif ($x->{mkdir}) { File::Path::make_path($x->{mkdir}) }
    elsif ($x->{rename}) { rename $x->{rename}, $x->{to} }
    elsif ($x->{copy}) { }
    else { die 'setup: ' . join ',', keys %$x }
}

sub learn {
    my ($v) = @_;
    if (ref $v eq 'HASH') { learn($_) for values %$v; return }
    if (ref $v eq 'ARRAY') { learn($_) for @$v; return }
    return if !defined $v || ref $v || $v eq '';
    if ($v =~ /\n/) { $text{ substr $v, 0, 1500 } = 1; for my $l (split /\n/, $v) { my $j = $l =~ /\A\{/ ? eval { $js->decode(do { my $x = $l; utf8::encode($x); $x }) } : undef; learn($j // $l) } return }
    return if length $v > 1500;
    $text{$v} = 1;
    $text{$1} = 1 while $v =~ /"([^"]{1,300})"/g;
    if ($v =~ /approval/) {
        $text{$_} = 1 for grep { length } split / ?· ?| — |; /, $v;
        $act{"$1\0" . ($2 // '')} = 1 while $v =~ / — (?:action:? )?(.*?)(?: · targets?:? (.*?))? · /g;
    }
}

my $last;
for my $f (sort glob("$ROOT/tests/helper/cases/skills/*/case.json")) {
    my ($name) = $f =~ m{/(AT-(?:AP|PI|PB|HR)[^/]*)/case\.json\z} or next;
    my $d = $js->decode(util::read_file($f));
    my $tmp = "$W/$name";
    my $h = "$tmp/home";
    my $root = "$h/.local/state/" . ctx::brand() . '/handoffs';
    %V = (TMP => $tmp, HOME => $h, SID => $d->{sid} // $SID, ROOT => $root, WATCH => "$root/.watch", LEGACY => "$h/.claude/handoffs", BRAND => ctx::brand(), PLUGIN => $P);
    $V{SID8} = substr $V{SID}, 0, 8;
    File::Path::make_path("$h/.claude", "$tmp/tmpdir");
    learn($d);
    my (@q, $env, $dir);
    # calls that see the same repository and settings are asked in one process
    my $flush = sub {
        return unless @q;
        my @l = map { request('lines', @$_) } @q;
        my @n0 = map { scalar rows($V{WATCH}, $_) } my @sids = keys %{ { map { $_->[1] => 1 } @q } };
        my @p = ask($env, $dir, '', @l);
        my @rp = map { my @r = rows($V{WATCH}, $sids[$_]); @r[ $n0[$_] .. $#r ] } 0 .. $#sids;
        my @n1 = map { scalar rows($V{WATCH}, $_) } @sids;
        my @r = ask($env, $dir, 'approvals', @l, request('patterns', '', ''));
        my @rr = map { my @r = rows($V{WATCH}, $sids[$_]); @r[ $n1[$_] .. $#r ] } 0 .. $#sids;
        my $pat = $js->decode(pop(@r) // '{}');
        $pat{ $_->[2] . "\0" . $_->[0] }++ for grep { !ref $_->[0] } @{ $pat->{out} || [] };
        for my $i (0 .. $#q) { $calls++; differs("$name $q[$i][2]", $p[$i] // '', $r[$i] // '') if !same($p[$i], $r[$i]) }
        differs("$name: rows", join("\n", @rp), join("\n", @rr)) if "@rp" ne "@rr";
        @q = ();
    };
    my ($k, %set) = (0);
    # a file no call has seen yet changes none of the calls that wait
    my $new = sub { my $p = fill($_[0]{write} // return 0); return !-e $p && $p !~ m{/(?:\.sessions|subagents)/} };
    for my $s (@{ $d->{steps} || [$d] }) {
        my $now = $s->{now} // $d->{now};
        my $e = { PATH => '/usr/bin:/bin:/usr/sbin:/sbin', HOME => $h, TMPDIR => "$tmp/tmpdir", TZ => $s->{tz} // $d->{tz} // 'UTC', STORE_TEST_MODE => '1', LC_ALL => 'C',
                  STORE_TEST_CLAUDE_PID => 'none', STORE_PLUGIN_ROOT => $P, GIT_CONFIG_NOSYSTEM => '1', (defined $now ? (STORE_TEST_NOW => $now) : ()),
                  map { ("GIT_${_}_NAME" => 'Test', "GIT_${_}_EMAIL" => 'test@example.invalid') } qw(AUTHOR COMMITTER) };
        my $o = $s->{options} || (!$k++ && $d->{options});
        my $same = $env && $js->encode($e) eq $js->encode($env);
        $o = undef if $o && !grep { ($set{$_} // "\0") ne fill($o->{$_}) } keys %$o;
        $flush->() if $o || !$same || grep { !$new->($_) } @{ $s->{setup} || [] }, defined $s->{write} ? $s : ();
        $env = $e;
        lay($_, $e) for @{ $s->{setup} || [] };
        lay({ write => $s->{write}, content => $s->{content} }, $e) if defined $s->{write};
        if ($o) {
            my $p = "$h/.claude/settings.json";
            my $j = -f $p ? $js->decode(util::read_file($p)) : {};
            $j->{pluginConfigs}{ ctx::brand() . '@m' }{options}{$_} = $set{$_} = fill($o->{$_}) for keys %$o;
            spew($p, b($js->encode($j)));
        }
        my %a; my @a = @{ fill($s->{argv} || []) };
        while (@a) { my $x = shift @a; $a{$1} = shift @a if $x =~ /\A--(sid|cwd|copy|transcript)\z/ }
        next unless defined $a{copy};
        my $c = fill($s->{cwd} // $tmp);
        $dir = -d $c ? $c : $tmp;
        push @q, [ $a{cwd} // $dir, $a{sid} // $V{SID}, $a{copy}, $a{transcript} // '' ];
    }
    $flush->();
    $last = [ $env, "$tmp/repo" ] if -d "$tmp/repo/.git" && $name =~ /AT-AP-39/;
}
print "$calls calls\n";

my @t = sort keys %text;
my $share = sub { my ($n, @l) = @_; return $ALL ? @l : map { $l[$_ * $n] } 0 .. int($#l / $n) };
{
    my @t = $share->(5, @t);
    my ($env, $cwd) = @$last;
    my @l;
    for my $op (qw(english sentences plain risky names)) { push @l, request($op, $cwd, $SID, $_) for @t }
    for my $t (@t) { push @l, request('words', $cwd, $SID, $t, $_) for '', '1'; push @l, request('asking', $cwd, $SID, $t, $_) for '', 'item'; push @l, request('deny', $cwd, $SID, 'Bash', $t) }
    push @l, request('classes', $cwd, $SID, split /\0/, $_, -1) for sort keys %act;
    push @l, request('stem', $cwd, $SID, $_) for sort keys %{ { map { $_ => 1 } map { /(\w+)/g } @t } };
    my @p = ask($env, $cwd, '', @l);
    my @r = ask($env, $cwd, 'approvals', @l);
    for my $i (0 .. $#l) { differs($l[$i], $p[$i] // '', $r[$i] // '') if !same($p[$i], $r[$i]) }
    print scalar(@l), " readings\n";
}
{
    # a pattern of the source text over all texts, one made with a name of a case over fewer
    my $pairs = 0;
    my @few = map { $t[$_ * 100] } 0 .. int($#t / 100);
    my @t = $share->(30, @t);
    for my $set ([ [ grep { $pat{$_} > 3 } sort keys %pat ], \@t ], [ [ grep { $pat{$_} <= 3 } sort keys %pat ], \@few ]) {
        my ($p, $texts) = @$set;
        my @l = (request('texts', '', $SID, @$texts), map { request('spans', '', $SID, split /\0/, $_, 2) } @$p);
        my @p = ask($last->[0], $W, '', @l);
        my @r = ask($last->[0], $W, 'approvals', @l);
        for my $i (1 .. $#l) { $pairs += @$texts; differs($p->[$i - 1], substr($p[$i] // '', 0, 600), substr($r[$i] // '', 0, 600)) if !same($p[$i], $r[$i]) }
    }
    print "$pairs patterns on texts\n";
}
print "$bad differ\n";
exit($bad ? 1 : 0);
"##;

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// Every call of the cases, and a share of their texts, gives Perl's answer, and there are as many as there
/// should be. STORE_APPROVALS_ALL=1: every text, for a change of the readers (half an hour).
#[test]
fn the_approvals_are_perls() {
    let root = std::fs::canonicalize(repo()).unwrap();
    let work = std::fs::canonicalize(common::fresh_dir("approvals")).unwrap();
    let script = work.join("driver.pl");
    std::fs::write(&script, DRIVER).unwrap();
    #[allow(clippy::disallowed_methods)] // a test's own setting
    let all = std::env::var_os("STORE_APPROVALS_ALL").unwrap_or_default();
    let out = Command::new("perl")
        .arg(&script)
        .args([&root, Path::new(env!("CARGO_BIN_EXE_store")), &work])
        .arg(all)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    let err = String::from_utf8_lossy(&out.stderr);
    println!("{said}{err}");
    std::fs::remove_dir_all(&work).unwrap();
    assert!(out.status.success(), "{said}{err}");
    let count = |what: &str| -> usize {
        let line = said.lines().find_map(|l| l.strip_suffix(what));
        line.and_then(|n| n.trim().parse().ok()).unwrap_or(0)
    };
    assert!(count("calls") >= 1700);
    assert!(count("readings") > 5_000);
    assert!(count("patterns on texts") > 100_000);
}

/// The table of named patterns is what stands in the Perl files.
#[test]
fn the_named_patterns_are_perls() {
    let root = repo();
    let lib = root.join("plugin/helper/lib");
    let read = |p: PathBuf| std::fs::read_to_string(p).unwrap();
    let files = [
        ("T_", read(lib.join("transcript.pm"))),
        ("G_", read(lib.join("git.pm"))),
        ("", read(lib.join("skills/approvals.pm"))),
    ];
    let table = read(root.join("native/src/skills/patterns.rs"));
    let mut n = 0;
    for l in table.lines().filter_map(|l| l.strip_prefix("    (\"")) {
        let (name, rest) = l.split_once("\", r").unwrap();
        let hashes = rest.len() - rest.trim_start_matches('#').len();
        let end = format!("\"{}, \"", "#".repeat(hashes));
        let (src, flags) = rest[hashes + 1..].split_once(&end).unwrap();
        let flags = flags.strip_suffix("\"),").unwrap();
        let (pre, text) = files.iter().find(|(p, _)| name.starts_with(p)).unwrap();
        let own = name.strip_prefix(pre).unwrap();
        let mut src = src
            .replace("$YES", "$transcript::YES")
            .replace("$G_REMOTE", "$git::REMOTE");
        if !pre.is_empty() {
            src = src
                .replace("$transcript::YES", "$YES")
                .replace(&format!("${pre}"), "$");
        }
        let found = [("/", "/"), ("{", "}")]
            .iter()
            .any(|(a, b)| text.contains(&format!("${own} = qr{a}{src}{b}{flags};")));
        assert!(found, "{name} is not in its Perl file as it stands here");
        n += 1;
    }
    assert!(n > 100);
}
