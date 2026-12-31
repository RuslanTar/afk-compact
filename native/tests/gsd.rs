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
if ($what eq 'texts') {
    my @t = map { fill($_) } sort keys %text;
    my @bits = (' ', ' ', "\n", '--ws', '--ws=', "'", '"', '$(', ')', 'gsd_run', 'gsd-tools.cjs', 'node "/x/gsd-tools.cjs"', 'query', 'phase.complete', 'phase complete',
                'state', 'state.get', 'begin-phase', 'workstream', 'switch', 'workstream-a', 'workstream-b.', '3', '03', '2.1', '12A', '--only', '--to', '--from=4', '--cwd',
                '/a/b', '--repo=/c', '&&', ';', '|', '`', '>', '>>', 'tee', '-a', 'HANDOFF.json', '.continue-here.md', '.planning/', 'workstreams/workstream-a/', 'git', 'rm', 'mv',
                'commit', '<<EOF', 'EOF', "<<'X'", 'X', '```', '~~~', 'and', 'then', '/gsd-pause-work', '?', '**', '- ', '1.', 'a)', 'Option 2:', '`b`', '/', 'or', "\x{e9}", "\x{ff1f}", "\x{a0}", '#', 'resume', '(resume)', '--order', '3,4', '--wave');
    for (1 .. 6000) { push @t, join('', map { my $b = $bits[rnd(scalar @bits)]; rnd(3) ? "$b " : $b } 0 .. rnd(14)) }
    call('gsd_text', $_) for @t, '', ' ', "\xff\xfe gsd_run state";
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
if ($what eq 'cases') {
    for my $s (@sessions) { session($s, "$tmp/repo", '', sort { $a <=> $b } rnd(1 + @$s), rnd(1 + @$s)) }
    exit;
}
# mixes: a session's rows with some dropped, some moved, and rows of other sessions between them
for (1 .. 2500) {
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
    @r = grep { length($_) < 200000 } @r;
    my @here = ("$tmp/repo", "$tmp/repo", "$tmp/other", "$tmp/none");
    session(\@r, $here[rnd(4)], rnd(5) ? '' : 'my-loop; gsd-plan-phase;/GSD:quick', sort { $a <=> $b } rnd(1 + @r), rnd(1 + @r));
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
my %F = (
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

struct Tmp(PathBuf);

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(mut c: Command, home: &Path, lines: &str) -> String {
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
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

fn same(what: &str, least: usize) {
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
    let (p, n): (Vec<&str>, Vec<&str>) = (p.lines().collect(), n.lines().collect());
    let calls: Vec<&str> = calls.lines().collect();
    assert_eq!((p.len(), n.len()), (calls.len(), calls.len()));
    assert!(calls.len() >= least, "only {} calls", calls.len());
    let failed = p.iter().find(|l| l.contains("\"err\""));
    assert!(failed.is_none(), "the Perl side failed: {failed:?}");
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
        let (a, b) = (mask(n[i]), mask(p[i]));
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

#[test]
fn texts_match_perl() {
    same("texts", 6000);
}

#[test]
fn case_transcripts_match_perl() {
    same("cases", 300);
}

#[test]
fn mixed_transcripts_match_perl() {
    same("mixes", 2500);
}
