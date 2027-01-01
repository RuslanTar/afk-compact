//! gsd (src/corelib/gsd) against lib/gsd.pm: the transcripts of the helper cases, each scanned whole and
//! as it grows over one cache, random mixes of their rows, and every text in them through the readers
//! of arguments and commands. The answers and the cache's bytes must be the same.
#![cfg(unix)]

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// Writes the cases' files under a folder and prints the calls, a line each.
const PREPARE: &str = r##"
use strict; use warnings; use utf8;
use JSON::PP (); use MIME::Base64 (); use File::Path (); use File::Basename ();
my ($repo, $tmp, $what) = @ARGV;
my $js = JSON::PP->new->utf8->canonical;
my $plugin = "$repo/plugin";
my $n = 0;
sub call { my ($fn, @a) = @_; print $js->encode({ id => '' . ++$n, in => { fn => $fn, args => [map { my $x = $_; if (defined $x) { utf8::encode($x) if utf8::is_utf8($x); $x = { '$b64' => MIME::Base64::encode_base64($x, '') } } $x } @a] } }), "\n" }
sub put { my ($p, $d) = @_; File::Path::make_path(File::Basename::dirname($p)); open(my $h, '>:raw', $p) or die "$p: $!"; utf8::encode($d) if utf8::is_utf8($d); print $h $d; close $h }
sub slurp { open(my $h, '<:raw', $_[0]) or die "$_[0]: $!"; local $/; return scalar <$h> }
my $seed = 7;
sub rnd { $seed = ($seed * 1103515245 + 12345) % 2147483648; return int($seed / 65536) % $_[0] }
my ($sid, $home) = ('', "$tmp/home");
sub fill { my ($s) = @_; $s =~ s/\$TMP/$tmp/g; $s =~ s/\$HOME/$home/g; $s =~ s/\$SID/$sid/g; return $s }
my (@sessions, %text);
sub texts { my ($v) = @_; if (ref $v eq 'HASH') { texts($_) for values %$v } elsif (ref $v eq 'ARRAY') { texts($_) for @$v } elsif (defined $v && !ref $v && length($v) < 6000) { $text{$v} = 1 } }
for my $f (sort glob("$repo/tests/helper/cases/*/*/case.json")) {
    my $raw = slurp($f);
    next unless $raw =~ /gsd|superpowers/ && $raw =~ /"jsonl"/;
    my $c = $js->decode($raw);
    $sid = $c->{sid} // '00000001-0009-4000-8000-000000000001';
    for my $s (map { @{ ref $_->{setup} eq 'ARRAY' ? $_->{setup} : [] } } @{ $c->{steps} || [] }) {
        if ($s->{repo} && $s->{at}) {
            my $at = fill($s->{at});
            next if -e "$at/.git";
            File::Path::make_path("$at/.git");
            for my $k (@{ $s->{repo}{commits} || [] }) { put("$at/$_", $k->{files}{$_}) for grep { !ref $k->{files}{$_} } keys %{ $k->{files} || {} } }
        } elsif (defined $s->{write} && ref $s->{jsonl} eq 'ARRAY') {
            my @rows = map { fill($js->encode($_)) } @{ $s->{jsonl} };
            push @sessions, \@rows;
            texts($s->{jsonl}) if $what eq 'texts';
        } elsif (defined $s->{write} && $s->{write} =~ /\.planning|\.git\z/) {
            my $d = $s->{text} // $s->{content};
            my $p = fill($s->{write});
            put($p, $d) if defined $d && !ref $d && index($p, $tmp) == 0;
        }
    }
}
File::Path::make_path("$tmp/cache");
if ($what eq 'spans') {
    # here-documents, fences and choices put together from their parts, and long ones that do not close
    my @doc = ('<<', '<<', '<<-', '<<<', "'", '"', 'A', 'AB', 'ABB', 'B', '_a1', '1', ' ', "\t", "\n", "\n", "\n", "\nA\n", "\nAB\n", "\n A\t\n", "\nA", 'x', '-', "\r", "\x{e9}");
    my @fence = ('```', '```', '~~~', '~~~', '````', '`', '~', ' ', "\t", "\n", "\n", "\n", "\n```\n", "\n~~~\n", 'sh', 'x', "\r", "\x{e9}");
    my @mark = ('*', '*', '**', '***', '`', '`', '_', '_', '_', 'a', 'b c', ' ', ',', ', ', ' or ', 'or', 'OR', '/', '|', 'x', '1', "\x{e9}", "\x{2019}", "\x{a0}", "\n", 'order');
    my $some = sub { my ($set, $n) = @_; return join '', map { $set->[rnd(scalar @$set)] } 0 .. rnd($n || 1) };
    my @open = ('<<A', '<<AB', '<<ABB', '<<-AB', "<<'A'", '<<"AB"', "<<'A", '<< _a1', '<<A1');
    my @m = ('*', '**', '***', '`', '_', '_', '*', '****');
    for (1 .. 9000) {
        call('gsd_spans', $some->(\@doc, 16));
        call('gsd_spans', $some->(\@doc, 2) . join '', map { $open[rnd(scalar @open)] . $some->(\@doc, 6) . "\n" . $some->(\@doc, 6) } 0 .. rnd(3));
        call('gsd_spans', $some->(\@fence, 16));
        # a mark, a text and the mark again, a word between, and the same
        my @p = map { my $k = $m[rnd(scalar @m)]; $k . $some->(['a', 'b c', '_', ' ', "\x{e9}", 'x'], 2) . (rnd(5) ? $k : $m[rnd(scalar @m)]) } 0 .. 1 + rnd(2);
        call('gsd_spans', $some->([ '', '', '', 'x', ' ', '*', '_' ], 1) . join($some->([ ', ', ',', ' or ', '/', ' | ', 'or', ' OR ', ', or ', ' ', "\x{a0}/", 'orx' ], rnd(4) ? 0 : 1), @p));
        call('gsd_spans', $some->(\@mark, 16));
    }
    call('gsd_spans', $_) for
        "~~~sh\n" x 5 . 'x' x 12000 . "\n```sh\ngsd_run state begin-phase 3\n```\n",
        '<<A' . 'B' x 2000 . "\n" . 'x' x 6000 . "\ngsd_run state begin-phase 3\nA\n",
        ('<<A' . 'B' x 90 . "\nx\nA\n") x 20 . 'gsd_run state begin-phase 3',
        join('', map { "x=\$((1 << $_))\n" } 'A' .. 'E') . "cat > notes.md <<'DOC'\n" . "some words of a note\n" x 600 . "gsd-tools state begin-phase 3\nDOC\n",
        (map { $_ x 5 } '_a ', '*a ', '_a_ ', '`a` ', '**a*, ', '_, ', '*a*,  '),
        '*a*, *b*', '**a** / **b**', '_a_ or _b_', '`a`,`b`', '***a**, *b*', '_a_b_, _c d_', "*a* or\x{2019} *b*";
    exit;
}
if ($what eq 'texts') {
    my @t = map { fill($_) } sort keys %text;
    my @bits = (' ', ' ', "\n", '--ws', '--ws=', "'", '"', '$(', ')', 'gsd_run', 'gsd-tools.cjs', 'node "/x/gsd-tools.cjs"', 'query', 'phase.complete', 'phase complete',
                'state', 'state.get', 'begin-phase', 'workstream', 'switch', 'workstream-a', 'workstream-b.', '3', '03', '2.1', '12A', '--only', '--to', '--from=4', '--cwd',
                '/a/b', '--repo=/c', '&&', ';', '|', '`', '>', '>>', 'tee', '-a', 'HANDOFF.json', '.continue-here.md', '.planning/', 'workstreams/workstream-a/', 'git', 'rm', 'mv',
                'commit', '<<EOF', 'EOF', "<<'X'", 'X', '```', '~~~', 'and', 'then', '/gsd-pause-work', '?', '**', '- ', '1.', 'a)', 'Option 2:', '`b`', '/', 'or', "\x{e9}", "\x{ff1f}", "\x{a0}", '#', 'resume', '(resume)', '--order', '3,4', '--wave');
    for (1 .. 6000) { push @t, join('', map { my $b = $bits[rnd(scalar @bits)]; rnd(3) ? "$b " : $b } 0 .. rnd(14)) }
    call('gsd_text', $_) for @t, '', ' ', "\xff\xfe gsd_run state";
    # openings that never close, and runs behind or inside of what does
    my $run = "\ngsd_run state begin-phase 3\n";
    call('gsd_text', $_) for
        "~~~sh\n" x 5 . 'x' x 12000 . "\n```sh${run}```\n",
        '<<A' . 'B' x 2000 . "\n" . 'x' x 6000 . "${run}A\n",
        join('', map { "x=\$((1 << $_))\n" } 'A' .. 'E') . "cat > notes.md <<'DOC'\n" . "some words of a note\n" x 600 . "gsd-tools state begin-phase 3\nDOC\n",
        "What next?\n" . '_a ' x 30 . "\n*b* or *c*\n";
    my @st = ("---\nstatus: a\n---\n", "---\nstatus: 'x y'\ncurrent_phase: \"3\"\nstatus: z\n---\nStopped at: here\n**Last activity:** 2026\n", "- **Current Phase**: 4 of 9  \r\n> status : go\r",
              "", "nothing", "---\nstatus:\n---\nStatus: \x{e9}t\x{e9} " . ('long ' x 40) . "\nphase: 1\n", "\xff\nstatus: \xe9 x\n", "stopped at 5\nlast activity: a\tb   c\n");
    my $k = 0;
    for my $s (@st) { my $p = "$tmp/st/" . ++$k . '.md'; put($p, $s); call('gsd_state', $p) }
    call('gsd_state', "$tmp/none"); call('gsd_state', $tmp);
    my $d = "$home/.claude/projects";
    put("$d/-a-b/s1.jsonl", ''); put("$d/-c/s1.jsonl", ''); put("$d/-c/s2.jsonl", ''); put("$d/-caf--/s1.jsonl", '');
    for my $s ('s1', 's2', 's3', '.x', 'a/b', '', undef) { for my $dir ('/a/b', '/caf\x{e9}', "/caf\x{e9}", '/nope', '', undef) { call('gsd_path', $s, undef, $dir, undef); call('gsd_path', $s, "$d/-c/s2.jsonl", undef, $dir); call('gsd_path', $s, $d, $dir, '/c') } }
    exit;
}
my $k = 0;
sub session {
    my ($rows, $here, $user, @cuts) = @_;
    my $p = "$tmp/t/" . ++$k . '.jsonl';
    put($p, join('', map { "$_\n" } @$rows));
    call('gsd_session', $plugin, $p, $here, "$tmp/cache", $user, @cuts);
}
if ($what eq 'damaged') {
    my @live = grep { join('', @$_) =~ /<command-name>\/?gsd-(?:autonomous|execute-phase|manager)/ } @sessions;
    my @paths = ('drv', (map { "drv.$_" } qw(e mode lv mt id ws pause pause.done step root why own after flat nudged nmid)), (map { "drv.e.$_" } qw(name args hidden ts ws root via more keep last seq)),
                 'gsd', 'gsd.root', 'gsd.name', 'ws', 'ws.0', 'ws.0.name', 'ws.0.root', 'ws.0.seq', 'ws.0.look', 'roots', 'roots.0', 'bg', 'bg.*', 'bg.*.d', 'bg.*.k', 'bg.*.ts',
                 'bg.*.u', 'bgend', 'bgid', 'bgn', 'bgsm', 'loops', 'last', 'look', 'seq', 'wseq', 'wroot', 'sched', 'lastend');
    my @odd = ('{}', '[]', '"x"', '5', 'true', 'false', '[1]', '[{}]', '{"a":1}', '""', '"12abc"', 'null', '"active"', '"paused"');
    for (1 .. 1500) {
        my $r = $live[rnd(scalar @live)];
        my $p = "$tmp/t/" . ++$k . '.jsonl';
        put($p, join('', map { "$_\n" } @$r));
        call('gsd_damaged', $plugin, $p, "$tmp/repo", "$tmp/cache", '', 1 + rnd(scalar @$r), $paths[rnd(scalar @paths)], $odd[rnd(scalar @odd)]);
    }
    exit;
}
if ($what eq 'cases') {
    for my $s (@sessions) { session($s, "$tmp/repo", '', sort { $a <=> $b } rnd(1 + @$s), rnd(1 + @$s)) }
    exit;
}
# mixes: a session's rows with some dropped, some moved, and rows of other sessions between them
for (1 .. 600) {
    my @r = @{ $sessions[rnd(scalar @sessions)] };
    splice(@r, 60) if @r > 60;
    for (0 .. rnd(6)) {
        my $o = $sessions[rnd(scalar @sessions)];
        my $at = rnd(1 + @r);
        my $from = rnd(scalar @$o);
        my $len = 1 + rnd(4);
        my @more = grep { defined } @$o[$from .. $from + $len];
        if (rnd(4)) { splice(@r, $at, 0, @more) } elsif (@r > 2) { splice(@r, $at, 1 + rnd(3)) if $at < @r }
    }
    @r = grep { length($_) < 200000 } map { $_ // '' } @r;
    # a message of background work in a row shown in the transcript only: its mark stays in the state
    my @mark;
    for my $i (reverse 0 .. $#r) {
        next unless $r[$i] =~ /<(?:agent|teammate)-message |<task-notification>/ && $r[$i] =~ /"type":"user"/ && rnd(2);
        (my $x = $r[$i]) =~ s/\A\{/{"isVisibleInTranscriptOnly":true,/;
        splice(@r, $i, 0, $x);
        push @mark, $i + 1;
    }
    # a value of another kind in some rows
    for (1 .. rnd(4)) {
        next unless @r;
        my $i = rnd(scalar @r);
        my $j = eval { $js->decode($r[$i]) } // next;
        my ($at, $k) = ($j, undef);
        while (ref $at eq 'HASH' && %$at || ref $at eq 'ARRAY' && @$at) {
            if (ref $at eq 'HASH') { my @k = sort keys %$at; $k = \$at->{ $k[rnd(scalar @k)] } } else { $k = \$at->[rnd(scalar @$at)] }
            $at = $$k;
            last unless rnd(5);
        }
        my @odd = ([], {}, [1], { a => 1 }, JSON::PP::true(), JSON::PP::false(), undef, 0, 5, '', '0', 'x', 1.5);
        $$k = $odd[rnd(scalar @odd)] if $k;
        $r[$i] = $js->encode($j);
    }
    my @here = ("$tmp/repo", "$tmp/repo", "$tmp/other", "$tmp/none");
    session(\@r, $here[rnd(4)], rnd(5) ? '' : 'my-loop; gsd-plan-phase;/GSD:quick', sort { $a <=> $b } rnd(1 + @r), rnd(1 + @r), @mark);
}
"##;

/// The Perl side of testgsd.rs.
const REF: &str = r##"
use strict; use warnings;
use JSON::PP (); use MIME::Base64 ();
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm log.pm identity.pm lock.pm userre.pm secrets.pm rc.pm);
require transcript; require gsd;
umask 077;
$testgate::IN_PROCESS = 1;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical;
sub t { my ($v) = @_; return undef unless defined $v; $v = "$v"; utf8::upgrade($v); utf8::encode($v); return 't:' . unpack('H*', $v) }
sub f { return 'n:' . ($_[0] ? 1 : 0) }
sub b { return defined $_[0] ? 'b:' . unpack('H*', $_[0]) : undef }
sub answer {
    my ($s) = @_;
    return { status => t($s->{status}), lines => [map { t($_) } @{ $s->{lines} }], reenter => t(($s->{reenter} || [])->[0]), map { $_ => t($s->{$_}) } qw(mode state workstream root) };
}
# the patterns blocks.rs matches by hand, as they stand in gsd.pm
my $own = util::read_file($INC{'gsd.pm'});
sub pattern { my ($re) = @_; index($own, $re) >= 0 or die "not in gsd.pm: $re"; return $re }
my $DOC = do { my $p = pattern(q{<<-?[ \t]*(['"]?)([A-Za-z_][A-Za-z0-9_]*)\1([^\n]*)\n.*?\n[ \t]*\2[ \t]*(?=\n|\z)}); qr/$p/s };
pattern(q{<<-?[ \t]*(['"]?)([A-Za-z_][A-Za-z0-9_]*)\1[^\n]*\n.*?\n[ \t]*\2[ \t]*(?=\n|\z)});
my $FENCE = do { my $p = pattern(q{^[ \t]*(```|~~~)[^\n]*\n(.*?)^[ \t]*\1[ \t]*$}); qr/$p/ms };
my $CHOICES = do { my $p = pattern(q{(\*{1,3}|`|\b_)[^*`]+?\1(?:,|,?\s*(?:or\b|/|\|))\s*(\*{1,3}|`|_)[^*`]+?\2}); qr/$p/i };
my %F = (
    gsd_spans => sub {
        my $t = util::text($_[0]);
        my $all = sub { my ($re) = @_; my @l; while ($t =~ /$re/g) { push @l, [map { defined $-[$_] ? t("$-[$_]-$+[$_]") : undef } 0 .. $#+] } return \@l };
        return [$all->($DOC), $all->($FENCE), f($t =~ $CHOICES)];
    },
    gsd_text => sub {
        my $t = util::text($_[0]);
        my @k = gsd::_keep($t);
        return [
            [map { my $c = $_; [(map { t($c->{$_}) } qw(verb sub n ws cwd)), f(gsd::_read_run($c)), f(gsd::_new_work($c))] } @{ gsd::bash_calls($t) }],
            t(gsd::_args($t)), [t($k[0]), f($k[1])], t(gsd::_last_phase($t)), [t(gsd::_ws_from_args('gsd-workstreams', $t)), t(gsd::_ws_from_args('x', $t))],
            t(gsd::_root_from_args($t)), f(gsd::_is_gsd_cmd('gsd-workstreams', $t)), f(gsd::_is_gsd_cmd($t, $t)), f(gsd::_pause_write($t)),
            f(gsd::_self_pause($t, undef)), f(gsd::_self_pause($t, 'workstream-a')), f(gsd::_runs_gsd($t)), f(gsd::_asks($t)), t(gsd::_chain_args($t)), t(gsd::_norm($t)),
            f(gsd::_team_notice($t)), f(gsd::_agents_stopped($t)), f(gsd::_same_phase($t, '3')), f(gsd::_same_phase($t, '12a.1')),
        ];
    },
    gsd_state => sub { t(gsd::_state_text($_[0])) },
    gsd_path => sub { my ($sid, $given, @d) = @_; b(gsd::transcript_path($sid, $given, @d)) },
    # a scan up to a row, its cache with one value changed, then the rest
    ioreg => sub { my ($own) = @_; b(-x $own ? $own : util::which('ioreg')) },
    gsd_damaged => sub {
        my ($root, $path, $here, $dir, $user, $cut, $where, $odd) = @_;
        ctx::init("$root/helper");
        my ($cache, $copy) = ("$dir/gsd-scan.json", "$dir/grow.jsonl");
        unlink $cache, $copy;
        my @l = split /^/, util::read_file($path);
        no warnings 'redefine';
        local *rc::val = sub { return undef };
        my $add = sub { open(my $h, '>>:raw', $copy) or die; print $h @_; close $h };
        my $ask = sub { eval { gsd::session(sid => 'x', transcript => $copy, cwd => $here, cache_dir => $dir, budget_ms => 600000) } // { status => 'unread', lines => [] } };
        $add->(@l[0 .. $cut - 1]);
        $ask->();
        my $c = jsonc::decode(util::read_file($cache));
        my @w = split /\./, $where;
        my $at = \$c->{state};
        for my $w (@w) {
            if (ref $$at eq 'HASH') { $w = (sort keys %$$at)[0] // 'none' if $w eq '*'; $at = \$$at->{$w} }
            elsif (ref $$at eq 'ARRAY' && $w eq '0' && @$$at) { $at = \$$at->[0] }
            else { $at = undef; last }
        }
        $$at = jsonc::decode($odd) if $at;
        util::write_atomic($cache, jsonc::encode_bytes($c) . "\n", 0600);
        $add->(@l[$cut .. $#l]);
        my $s = $ask->();
        return [t($s->{status}), map { t($_) } @{ $s->{lines} }];
    },
    gsd_session => sub {
        my ($root, $path, $here, $dir, $user, @cuts) = @_;
        ctx::init("$root/helper");
        my ($cache, $copy) = ("$dir/gsd-scan.json", "$dir/grow.jsonl");
        unlink $cache, $copy;
        my @l = split /^/, util::read_file($path);
        my ($from, @out) = (0);
        no warnings 'redefine';
        local *rc::val = sub { return $_[0] eq 'driver_skills' ? util::text($user) : undef };
        for my $n (@cuts, scalar @l) {
            $n = $from if $n < $from;
            $n = @l if $n > @l;
            open(my $h, '>>:raw', $copy) or die; print $h @l[$from .. $n - 1]; close $h;
            $from = $n;
            my $s = gsd::session(sid => 'x', transcript => $copy, cwd => $here, cache_dir => $dir, budget_ms => 600000);
            push @out, answer($s), b(util::read_file($cache));
        }
        return \@out;
    },
);
while (my $l = <STDIN>) {
    my $q = $js->decode($l);
    my @a = map { defined $_ ? MIME::Base64::decode_base64($_->{'$b64'}) : undef } @{ $q->{in}{args} };
    my $v = eval { $F{ $q->{in}{fn} }->(@a) };
    my $out = $@ ne '' ? { err => "$@" } : { v => $v };
    print $js->encode({ id => $q->{id}, out => $out }), "\n";
}
"##;

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for k in 0..4 {
            out.push(if k <= c.len() {
                T[(n >> (18 - 6 * k)) as usize & 63] as char
            } else {
                '='
            });
        }
    }
    out
}

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(c: Command, home: &Path, lines: &str) -> String {
    run_with(c, home, "/usr/bin:/bin", lines)
}

fn run_with(mut c: Command, home: &Path, path: &str, lines: &str) -> String {
    c.env_clear()
        .env("PATH", path)
        .env("HOME", home)
        .env("TZ", "Etc/GMT-3")
        .env("STORE_TEST_MODE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let text = lines.to_string();
    let w = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let o = child.wait_with_output().unwrap();
    w.join().unwrap().unwrap();
    assert!(
        o.status.success(),
        "{:?}: {}",
        o.status,
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8(o.stdout).unwrap()
}

/// Hex texts read back, so a difference can be read.
fn shown(s: &str) -> String {
    let mut out = String::new();
    for part in s.split('"') {
        let hex = part.get(2..).filter(|_| {
            let tag = part.starts_with("t:") || part.starts_with("b:");
            tag && part.len() % 2 == 0
        });
        let bytes: Option<Vec<u8>> = hex.and_then(|h| {
            let one = |i| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
            (0..h.len()).step_by(2).map(one).collect()
        });
        match bytes {
            Some(b) => out.push_str(&String::from_utf8_lossy(&b)),
            None => out.push_str(part),
        }
        out.push('"');
    }
    out
}

/// The calls, and what Perl and the native helper answer.
fn both(what: &str, least: usize) -> (Vec<String>, Vec<String>, Vec<String>) {
    let t = Tmp(std::fs::canonicalize(common::fresh_dir("gsd")).unwrap());
    let home = t.0.join("home");
    std::fs::create_dir_all(&home).unwrap();
    let mut c = Command::new("perl");
    c.args(["-e", PREPARE]).arg(repo()).arg(&t.0).arg(what);
    let calls = run(c, &home, "");
    let mut c = Command::new("perl");
    c.arg("-I").arg(repo().join("plugin/helper/lib"));
    c.args(["-e", REF]);
    let p = run(c, &home, &calls);
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "corelib", "--root"]).arg(repo());
    let n = run(c, &home, &calls);
    let lines = |s: &str| -> Vec<String> { s.lines().map(String::from).collect() };
    let (calls, p, n) = (lines(&calls), lines(&p), lines(&n));
    assert_eq!((p.len(), n.len()), (calls.len(), calls.len()));
    assert!(calls.len() >= least, "only {} calls", calls.len());
    let failed = p.iter().find(|l| l.contains("\"err\""));
    assert!(failed.is_none(), "the Perl side failed: {failed:?}");
    (calls, p, n)
}

fn same(what: &str, least: usize) {
    let (calls, p, n) = both(what, least);
    // a file made anew may get another number
    let mask = |l: &str| {
        let l = shown(l);
        let mut out = String::new();
        let mut rest = l.as_str();
        while let Some(at) = rest.find("\"ino\":") {
            out.push_str(&rest[..at + 6]);
            rest = rest[at + 6..].trim_start_matches(|c: char| c.is_ascii_digit());
        }
        out + rest
    };
    let mut bad = Vec::new();
    for i in 0..calls.len() {
        let (a, b) = (mask(&n[i]), mask(&p[i]));
        if a != b {
            let at = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
            let cut = |s: &str| {
                let b = &s.as_bytes()[at.saturating_sub(300)..(at + 200).min(s.len())];
                String::from_utf8_lossy(b).into_owned()
            };
            bad.push(format!(
                "call {}\n  native ..{}\n  perl   ..{}",
                &calls[i][..calls[i].len().min(400)],
                cut(&a),
                cut(&b)
            ));
        }
    }
    let first = bad[..bad.len().min(8)].join("\n");
    assert!(
        bad.is_empty(),
        "{} of {} differ\n{first}",
        bad.len(),
        calls.len()
    );
}

/// A cache someone damaged: Perl ends such a scan or reads on. Here the answer is Perl's or `unread`,
/// so a driver is never said to be active where Perl does not say so with the same line.
#[test]
fn a_damaged_cache_makes_no_driver_active() {
    let (calls, p, n) = both("damaged", 1500);
    let active = |l: &str| shown(l).contains("Active driver:");
    let (mut unread, mut kept) = (0, 0);
    for i in 0..calls.len() {
        if n[i] == p[i] {
            kept += usize::from(active(&n[i]));
            continue;
        }
        let (n, p) = (shown(&n[i]), shown(&p[i]));
        let call = &calls[i][calls[i].len() - 200..];
        assert!(n.contains(r#""v":["unread"]"#), "{call}\n{n}\n{p}");
        unread += 1;
    }
    assert!(kept > 50, "only {kept} active drivers, {unread} unread");
}

#[test]
fn texts_match_perl() {
    same("texts", 6000);
}

/// The patterns that are matched by hand, over made texts: each match and group.
#[test]
fn blocks_matched_by_hand_are_perls() {
    let (calls, p, n) = both("spans", 45_000);
    let differ = (0..calls.len()).filter(|&i| p[i] != n[i]);
    let differ: Vec<String> = differ
        .map(|i| {
            format!(
                "{}\n  perl {}\n  native {}",
                calls[i],
                shown(&p[i]),
                shown(&n[i])
            )
        })
        .collect();
    let first = differ[..differ.len().min(8)].join("\n");
    assert!(differ.is_empty(), "{} differ\n{first}", differ.len());
    let with = |x: &str| p.iter().filter(|l| l.contains(x)).count();
    let documents = calls.len() - with(r#""v":[[],"#);
    let fenced = with(r#""v":[[],[["#);
    let choices = with(r#"],"n:1"]"#);
    println!("{documents} with a here-document, {fenced} fenced, {choices} choices");
    assert!(documents > 1_000 && fenced > 1_000 && choices > 1_000);
}

#[test]
fn case_transcripts_match_perl() {
    same("cases", 300);
}

#[test]
fn mixed_transcripts_match_perl() {
    same("mixes", 600);
}

/// macOS's ioreg is run from its own place or by its name on PATH, never as its whole path under a
/// folder of PATH.
#[test]
fn a_program_with_its_own_place_is_found_as_in_perl() {
    use std::os::unix::fs::PermissionsExt;
    let t = Tmp(std::fs::canonicalize(common::fresh_dir("gsd-which")).unwrap());
    let put = |p: &str| {
        let p = t.0.join(p);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    };
    let nested = put("d/no/such/ioreg");
    let named = put("e/ioreg");
    let hex = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    let ask = |own: &str, path: &str| {
        let l = r#"{"id":"1","in":{"fn":"ioreg","args":[{"$b64":"OWN"}]}}"#;
        let l = l.replace("OWN", &b64(own.as_bytes())) + "\n";
        let mut p = Command::new("/usr/bin/perl");
        p.arg("-I").arg(repo().join("plugin/helper/lib"));
        p.args(["-e", REF]);
        let mut n = Command::new(env!("CARGO_BIN_EXE_store"));
        n.args(["__test", "corelib", "--root"]).arg(repo());
        let (p, n) = (run_with(p, &t.0, path, &l), run_with(n, &t.0, path, &l));
        assert_eq!(n, p);
        p
    };
    let dir = |d: &str| t.0.join(d).to_str().unwrap().to_string();
    assert!(ask("/no/such/ioreg", &dir("d")).contains("null"));
    let both = format!("{}:{}", dir("d"), dir("e"));
    let named = named.to_str().unwrap();
    assert!(ask("/no/such/ioreg", &both).contains(&hex(named)));
    let own = nested.to_str().unwrap();
    assert!(ask(own, &both).contains(&hex(own)));
}

/// The shared pointer is not opened for work with a workstream of its own: one that blocks its reader
/// (a pipe) holds neither side up.
#[test]
fn the_shared_pointer_is_read_for_flat_work_alone() {
    let t = Tmp(std::fs::canonicalize(common::fresh_dir("gsd-pointer")).unwrap());
    let root = t.0.join("repo");
    std::fs::create_dir_all(root.join(".planning/workstreams/workstream-a")).unwrap();
    std::fs::create_dir_all(t.0.join("cache")).unwrap();
    let pointer = root.join(".planning/active-workstream");
    let path = |p: &Path| p.to_str().unwrap().to_string();
    let call = |ws: &str| {
        let row = r#"{"type":"user","cwd":"ROOT","timestamp":"2026-10-26T10:00:00.000Z","message":{"role":"user","content":"<command-name>/gsd-plan-phase</command-name>\n<command-args>3WS</command-args>"}}"#;
        let row = row.replace("ROOT", &path(&root)).replace("WS", ws) + "\n";
        std::fs::write(t.0.join("t.jsonl"), row).unwrap();
        let args = [
            path(&repo().join("plugin")),
            path(&t.0.join("t.jsonl")),
            path(&root),
            path(&t.0.join("cache")),
            String::new(),
        ];
        let args = args.map(|a| format!(r#"{{"$b64":"{}"}}"#, b64(a.as_bytes())));
        let args = args.join(",");
        format!(r#"{{"id":"1","in":{{"fn":"gsd_session","args":[{args}]}}}}"#) + "\n"
    };
    let ask = |line: &str| -> [String; 2] {
        let mut p = Command::new("perl");
        p.arg("-I").arg(repo().join("plugin/helper/lib"));
        p.args(["-e", REF]);
        let mut n = Command::new(env!("CARGO_BIN_EXE_store"));
        n.args(["__test", "corelib", "--root"]).arg(repo());
        [p, n].map(|c| {
            let (home, line) = (t.0.clone(), line.to_string());
            let (tx, rx) = std::sync::mpsc::channel();
            let w = std::thread::spawn(move || tx.send(run(c, &home, &line)));
            let wait = std::time::Duration::from_secs(60);
            let got = rx.recv_timeout(wait);
            if got.is_err() {
                // a writer that comes and goes lets the reader end
                drop(std::fs::OpenOptions::new().write(true).open(&pointer));
            }
            let _ = w.join();
            shown(&got.expect("the answer waits for the pointer's reader"))
        })
    };
    std::fs::write(&pointer, "workstream-a\n").unwrap();
    for out in ask(&call("")) {
        assert!(
            out.contains("active-workstream names workstream-a"),
            "{out}"
        );
    }
    std::fs::remove_file(&pointer).unwrap();
    let made = Command::new("mkfifo").arg(&pointer).status().unwrap();
    assert!(made.success());
    for out in ask(&call(" --ws workstream-a")) {
        assert!(out.contains("--ws workstream-a"), "{out}");
        assert!(!out.contains("active-workstream names"), "{out}");
    }
}
