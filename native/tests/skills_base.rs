//! The skills' shared functions against their Perl twins: the same calls go to `store __test skills`
//! (src/skills/testskills.rs) and to plugin/helper/lib/skills (the REF script below), under one
//! environment, over the same files made anew for each side. Every answer and every file left must be the
//! same.
#![cfg(unix)]

mod common;

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// The Perl side: a line's call, its answer in src/skills/testskills.rs's form.
const REF: &str = r#"
use strict; use warnings;
use JSON::PP (); use MIME::Base64 ();
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm log.pm identity.pm lock.pm
                  userre.pm secrets.pm rc.pm args.pm skills/util.pm skills/cli.pm skills/ctx.pm skills/core.pm skills/store.pm cachestate.pm skills/prune.pm);
umask 077;
$testgate::IN_PROCESS = 1;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical;
my $T = \&skills::util::text;
sub enc {
    my ($v) = @_;
    return undef unless defined $v;
    my $c = utf8::is_utf8($v) && $v =~ /[^\x00-\x7f]/ ? 'c' : 'b';
    utf8::encode($v) if utf8::is_utf8($v);
    return "$c:" . unpack('H*', $v);
}
sub num { my ($v) = @_; return defined $v ? 'n:' . (0 + $v) : undef }
sub flag { return $_[0] ? 'n:1' : 'n:0' }
sub json { return enc(jsonc::encode_bytes($_[0])) }
sub parsed {
    my ($p) = @_;
    return [flag($p->{ok}), flag($p->{has_fm}), [map { (enc($_), enc($p->{fm}{$_})) } sort keys %{ $p->{fm} }],
            enc($p->{body}), num($p->{body_line}), num($p->{bad_line})];
}
sub wrote { my ($f) = @_; my $r = eval { $f->() }; return flag($r) if $@ eq ''; (my $e = $@) =~ s/\n\z//; return enc($T->($e)) }
my %P = (
    abs_path => sub { enc(skills::util::abs_path($T->($_[0]))) },
    real_path => sub { enc($T->(util::real_path($_[0]))) },
    expand_tilde => sub { enc(skills::util::expand_tilde($T->($_[0]))) },
    abbrev_home => sub { enc(skills::util::abbrev_home($T->($_[0]))) },
    dirname => sub { enc(File::Basename::dirname($T->($_[0]))) },
    basename => sub { enc(File::Basename::basename($T->($_[0]))) },
    iso_to_epoch => sub { num(skills::util::iso_to_epoch($T->($_[0]))) },
    now => sub { num(skills::util::now()) },
    sha256_hex => sub { enc(skills::util::sha256_hex($T->($_[0]))) },
    json_decode => sub { my @v = eval { (skills::util::json_decode($_[0])) }; $@ eq '' ? json($v[0]) : undef },
    json_text => sub { my $v = eval { skills::util::json_decode($_[0]) }; ref $v eq 'HASH' ? enc($v->{a}) : undef },
    read_text => sub { enc(skills::util::read_text($T->($_[0]), $_[1])) },
    list_dir => sub { [map { enc($_) } skills::util::list_dir($T->($_[0]))] },
    mkdir_p => sub { my @a = @_; wrote(sub { skills::util::mkdir_p($T->($a[0])) }) },
    write_excl => sub { my @a = map { $T->($_) } @_; wrote(sub { skills::util::write_excl(@a, 0640) }) },
    write_replace => sub { my @a = map { $T->($_) } @_; wrote(sub { skills::util::write_replace(@a, 0640) }) },
    unset_value => sub { flag(skills::util::unset_value($T->($_[0]))) },
    rand_hex => sub { num(length skills::util::rand_hex($_[0])) },
    sid8 => sub { enc(skills::ctx::sid8($T->($_[0]))) },
    valid_sid => sub { flag(skills::ctx::valid_sid($T->($_[0]))) },
    follow => sub { my ($o, $n, $p) = map { $T->($_) } @_; enc(paths::follow([[$o, $n]], $p)) },
    parse => sub { parsed(skills::store::parse($T->($_[0]))) },
    read_doc => sub { my $d = skills::store::read_doc($T->($_[0])) or return undef; [parsed($d), num($d->{size} || 0), flag($d->{cut}), num($d->{epoch})] },
    bucket_of => sub { enc(skills::store::bucket_of($T->($_[0]))) },
    stem_of => sub { enc(skills::store::stem_of($T->($_[0]))) },
    manifest_path => sub { enc(skills::store::manifest_path($T->($_[0]))) },
    read_manifest => sub {
        my $r = skills::store::read_manifest($T->($_[0])) or return undef;
        [map { my $x = $_; [map { enc($x->{$_}) } skills::store::manifest_cols()] } @$r];
    },
);
my %C = (
    ctx => sub {
        my ($c) = @_;
        [enc($c->{root}), enc($c->{watch}), enc($c->{disposable}), enc($c->{legacy}), enc($c->{legacy_refused}), enc($c->{legacy_path}),
         [map { (enc($_->[0]), enc($_->[1])) } @{ $c->{moved} }], enc($c->{sid}), enc(skills::ctx::brand()), enc(skills::ctx::version()),
         [map { (enc($_), enc($c->{notes}{$_})) } sort keys %{ $c->{notes} }], enc($c->{settings}{disposable_keep_days}),
         enc(skills::core::roots_check($c->{settings})), [map { enc($_) } skills::ctx::read_roots($c)]];
    },
    records => sub {
        my ($c, $s) = @_;
        [map { [enc($_->{pid}), enc($_->{epoch}), enc($_->{state}), enc($_->{sid8}), enc($_->{path}), json($_->{data})] } @{ skills::ctx::records($c, $s) }];
    },
    resolve_sid => sub {
        my ($c, $f) = @_;
        my $i = skills::ctx::resolve_sid($c, $T->($f));
        my $anon = $i->{source} eq 'token';
        [[($anon ? (num(length $i->{sid}), num(length $i->{sid8})) : (enc($i->{sid}), enc($i->{sid8}))), enc($i->{source}), enc($i->{degraded}),
          num($i->{pid}), enc($i->{lstart})], enc($c->{watch}), $anon ? undef : enc($T->(rc::sid_dir()))];
    },
    chain => sub { my ($c, $s) = @_; [map { (enc($_->{sid}), enc($_->{reason})) } @{ skills::ctx::chain($c, $T->($s)) }] },
    log => sub { my ($c, $s, $x) = @_; skills::ctx::set_sid($c, $T->($s)); flag($c->log('test', { list => ['x', $T->($x)], a => '1' })) },
    cited => sub {
        my ($c, $t, $b) = @_;
        my %a = (cited => {});
        skills::prune::_cite(\%a, $c, { kind => 'copy', text => $T->($t), bucket => $T->($b) });
        [map { my $k = $_; utf8::upgrade($k); utf8::encode($k); 'b:' . unpack('H*', $k) } sort keys %{ $a{cited} }];
    },
    scan => sub { my ($c, $t) = @_; [map { (enc($_->{rule}), enc($_->{class})) } @{ skills::core::secrets_scan($T->($t)) }] },
);
ctx::init("$ENV{STORE_PLUGIN_ROOT}/helper");
while (my $l = <STDIN>) {
    my $q = $js->decode($l);
    my @a = map { defined $_ ? MIME::Base64::decode_base64($_->{'$b64'}) : undef } @{ $q->{in}{args} };
    my $fn = $q->{in}{fn};
    my $v = eval {
        if ($P{$fn}) { [$P{$fn}->(@a)] }
        else {
            do $INC{$_} for qw(roots.pm secrets.pm);
            $identity::CACHED = undef;
            my ($r, $w, $d, @own) = @a;
            [$C{$fn}->(skills::ctx::new({ handoff_root => $T->($r), log_dir => $T->($w), disposable_root => $T->($d) }), @own)];
        }
    };
    my $out;
    if (!$v) { (my $e = "$@") =~ s/\s+\z//; $out = { end => enc($e) } }
    else { $out = { v => $v->[0] } }
    print $js->encode({ id => $q->{id}, out => $out }), "\n";
}
"#;

const NOW: &str = "2026-10-21T14:05:12.345+03:00";
const STARTED: &str = "Tue Oct 20 14:05:12 2026";
const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
const OLD: &str = "1c5e7a10-1111-4222-8333-444455556666";
const OLDER: &str = "2d5e7a10-1111-4222-8333-444455556666";

/// A temp folder, removed at the end.
struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = common::fresh_dir(&format!("skills-{tag}"));
        Tmp(std::fs::canonicalize(&p).unwrap())
    }

    fn at(&self, p: &str) -> String {
        self.0.join(p).to_str().unwrap().to_string()
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn put(p: impl AsRef<Path>, data: impl AsRef<[u8]>) {
    let p = p.as_ref();
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn b64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = c.iter().fold(0u32, |n, &b| n << 8 | u32::from(b)) << (8 * (3 - c.len()));
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// One call: the function and its arguments (None: undef).
type Call = (&'static str, Vec<Option<Vec<u8>>>);

fn call<A: AsRef<[u8]>>(f: &'static str, args: &[A]) -> Call {
    (f, args.iter().map(|a| Some(a.as_ref().to_vec())).collect())
}

/// A call of a context under root `w`, and its own arguments.
fn in_ctx(t: &Tmp, f: &'static str, own: &[&str]) -> Call {
    let mut a = vec![
        Some(t.at("w").into_bytes()),
        None,
        Some(t.at("d").into_bytes()),
    ];
    a.extend(own.iter().map(|x| Some(x.as_bytes().to_vec())));
    (f, a)
}

fn lines(calls: &[Call]) -> String {
    let arg = |a: &Option<Vec<u8>>| match a {
        Some(a) => format!("{{\"$b64\":\"{}\"}}", b64(a)),
        None => "null".into(),
    };
    let one = |(i, (f, args)): (usize, &Call)| {
        let a: Vec<String> = args.iter().map(arg).collect();
        let a = a.join(",");
        format!("{{\"id\":\"{i}\",\"in\":{{\"fn\":\"{f}\",\"args\":[{a}]}}}}\n")
    };
    calls.iter().enumerate().map(one).collect()
}

/// Every file below a folder: its path, mode and bytes, a row's process number out.
fn files(d: &Path, out: &mut Vec<(PathBuf, u32, String)>) {
    let mut l: Vec<PathBuf> = std::fs::read_dir(d)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    l.sort();
    for p in l {
        let m = std::fs::symlink_metadata(&p).unwrap();
        let dir = m.is_dir();
        let data = if dir {
            Vec::new()
        } else {
            std::fs::read(&p).unwrap_or_default()
        };
        let mut text = String::from_utf8_lossy(&data).into_owned();
        let row = p.extension() == Some(OsStr::new("jsonl"));
        let pids: Vec<usize> = text
            .match_indices("\"pid\":")
            .map(|(i, m)| i + m.len())
            .collect();
        for i in pids.into_iter().rev().filter(|_| row) {
            let n = text[i..].bytes().take_while(u8::is_ascii_digit).count();
            text.replace_range(i..i + n, "N");
        }
        out.push((p.clone(), m.mode(), text));
        if dir {
            files(&p, out);
        }
    }
}

type Env<'a> = [(&'a str, OsString)];
type Side = (Vec<String>, Vec<(PathBuf, u32, String)>);

fn side(mut c: Command, calls: &[Call], env: &Env, t: &Tmp, tree: &dyn Fn()) -> Side {
    let work = t.0.join("in");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    for d in ["home", "w", "d"] {
        let _ = std::fs::remove_dir_all(t.0.join(d));
    }
    std::fs::create_dir_all(t.0.join("home")).unwrap();
    tree();
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TZ", "Europe/Berlin")
        .env("HOME", t.0.join("home"))
        .env("STORE_TEST_MODE", "1")
        .env("STORE_TEST_NOW", NOW)
        .env("STORE_TEST_CLAUDE_PID", format!("4242:{STARTED}"))
        .env(
            "STORE_PLUGIN_ROOT",
            std::fs::canonicalize(repo().join("plugin")).unwrap(),
        )
        .envs(env.iter().map(|(k, v)| (k, v)))
        .current_dir(&work)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let text = lines(calls);
    let w = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let o = child.wait_with_output().unwrap();
    let _ = w.join().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    let wrong: Vec<&str> = out.lines().filter(|l| !l.contains("\"out\"")).collect();
    let err = String::from_utf8_lossy(&o.stderr);
    let first = &wrong[..wrong.len().min(3)];
    assert!(o.status.success(), "{:?}: {err} {first:?}", o.status);
    let mut left = Vec::new();
    files(&t.0, &mut left);
    (out.lines().map(String::from).collect(), left)
}

/// Runs the calls on both sides and compares each answer and the files left; Perl's answers.
fn same(t: &Tmp, calls: &[Call], env: &Env, tree: &dyn Fn()) -> Vec<String> {
    let mut c = Command::new("perl");
    c.arg("-I").arg(repo().join("plugin/helper/lib"));
    c.args(["-e", REF]);
    let (p, pf) = side(c, calls, env, t, tree);
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "skills", "--root"]);
    c.arg(repo());
    let (n, nf) = side(c, calls, env, t, tree);
    assert_eq!((n.len(), p.len()), (calls.len(), calls.len()), "answers");
    let show = |a: &Option<Vec<u8>>| match a {
        Some(a) => String::from_utf8_lossy(a).chars().take(200).collect(),
        None => "undef".to_string(),
    };
    let bad: Vec<String> = (0..calls.len())
        .filter(|&i| n[i] != p[i])
        .map(|i| {
            let args: Vec<String> = calls[i].1.iter().map(show).collect();
            format!(
                "{} {args:?}\n  native {}\n  perl   {}",
                calls[i].0, n[i], p[i]
            )
        })
        .collect();
    let first = bad[..bad.len().min(12)].join("\n");
    assert!(
        bad.is_empty(),
        "{} of {} answers differ\n{first}",
        bad.len(),
        calls.len()
    );
    type L = Vec<(PathBuf, u32, String)>;
    let only = |a: &L, b: &L| -> L { a.iter().filter(|x| !b.contains(x)).cloned().collect() };
    let (n, l) = (only(&nf, &pf), only(&pf, &nf));
    assert!(
        nf == pf,
        "files left by the native side alone {n:#?}\nby Perl alone {l:#?}"
    );
    p
}

/// How many answers are not null.
fn some(answers: &[String]) -> usize {
    answers.iter().filter(|a| !a.contains("\"v\":null")).count()
}

#[test]
fn paths() {
    let t = Tmp::new("paths");
    let tree = || {
        put(t.0.join("in/a/b/f"), "x");
        put(t.0.join("in/Ünï/f"), "x");
        put(t.0.join("home/x/f"), "x");
        for (from, to) in [
            ("in/link", "a/b"),
            ("in/abs", &t.at("in/a")),
            ("in/gone", "nowhere"),
            ("in/gone-deep", "no/where"),
            ("in/up", "a/b/../.."),
            ("in/slash", "a/"),
            ("in/loop", "loop"),
            ("in/a/out", "../../home"),
        ] {
            symlink(to, t.0.join(from)).unwrap();
        }
    };
    let rel = [
        "a",
        "a/",
        "a//b/",
        "a/b/f",
        "a/b/f/x",
        "a/b/f/..",
        "a/b/f/",
        "a/./b/../b",
        "link",
        "link/f",
        "link/..",
        "link/../..",
        "abs/b/f",
        "gone",
        "gone/x",
        "gone/",
        "gone-deep",
        "up",
        "up/a",
        "slash/b",
        "loop",
        "loop/x",
        "a/out/x",
        "a/out/x/..",
        "no",
        "no/",
        "no/x",
        "no/x/y",
        "no/..",
        "no/../a",
        ".",
        "..",
        "../../../../../../../..",
        "Ünï",
        "Ünï/f",
        "Ünï/none/x",
        "a/new\nline",
        "A/B/f",
        "",
        "~",
        "~/x",
        "~/x/f",
        "~x",
        "/",
        "//",
        "/tmp",
        "/tmp/../etc",
        "/none/x",
    ];
    let mut calls: Vec<Call> = Vec::new();
    for r in rel {
        for f in [
            "abs_path",
            "expand_tilde",
            "abbrev_home",
            "dirname",
            "basename",
            "bucket_of",
            "stem_of",
            "manifest_path",
        ] {
            calls.push(call(f, &[r]));
        }
        if !r.is_empty() {
            calls.push(call("real_path", &[r]));
        }
        let full = t.at(&format!("in/{r}"));
        calls.push(call("abs_path", &[&full]));
        calls.push(call("real_path", &[&full]));
        calls.push(call("abbrev_home", &[t.at(&format!("home{r}"))]));
        calls.push(call("abbrev_home", &[t.at(&format!("home/{r}"))]));
    }
    for r in [
        &b"/r/b/x.md"[..],
        b"/r/b/compact/x.md",
        b"/r/b/compact/subagents/x.md",
        b"/r/b/compact/unattributed/x.md.md",
        b"/compact/x.md",
        b"/r/compacts/x",
        b"x.md",
        b"/x.md",
        b"\xff/\xfe.md",
        b"/r//b//x.md/",
    ] {
        for f in [
            "bucket_of",
            "stem_of",
            "manifest_path",
            "dirname",
            "basename",
            "abs_path",
        ] {
            calls.push(call(f, &[r]));
        }
    }
    let got = same(&t, &calls, &[], &tree);
    assert!(some(&got) > calls.len() / 2);
    // a home that is not ASCII, one that is `/`, none
    let home = |v: &str| [("HOME", OsString::from(v))];
    same(&t, &calls, &home(&t.at("in/Ünï")), &tree);
    same(&t, &calls, &home("/"), &tree);
    same(&t, &calls, &home(""), &tree);
}

#[test]
fn a_recorded_path_is_followed_to_the_new_root() {
    let t = Tmp::new("follow");
    let tree = || {
        put(t.0.join("in/new/r/f"), "x");
        put(t.0.join("in/old/kept"), "x");
        put(t.0.join("in/Ü/new/f"), "x");
        std::fs::create_dir_all(t.0.join("in/real")).unwrap();
        symlink("real", t.0.join("in/via")).unwrap();
        symlink("nowhere", t.0.join("in/old/dangling")).unwrap();
    };
    let mut calls = Vec::new();
    for old in ["old", "via/old", "Ü/old", "none/old"] {
        for new in ["new", "Ü/new", "none"] {
            for p in [
                "old/r/f",
                "old/f",
                "old/kept",
                "old/dangling",
                "old/none",
                "real/old/r/f",
                "via/old/r/f",
                "older/f",
                "Ü/old/f",
                "none/old/f",
            ] {
                calls.push(call("follow", &["old", "new", "p"].map(|_| String::new())));
                let a = [old, new, p].map(|x| Some(t.at(&format!("in/{x}")).into_bytes()));
                calls.last_mut().unwrap().1 = a.to_vec();
            }
        }
    }
    let got = same(&t, &calls, &[], &tree);
    assert!(got.iter().any(|a| a.contains(&hex(&t.at("in/new/r/f")))));
}

fn hex(s: &str) -> String {
    s.bytes().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn texts_and_times() {
    let t = Tmp::new("texts");
    let mut calls: Vec<Call> = Vec::new();
    for d in [
        "2026-10-21",
        "2026-02-29",
        "2024-02-29",
        "2026-13-01",
        "2026-00-10",
        "1969-12-31",
        "1600-03-01",
        "2026-3-01",
        "2026-10-25",
        "2026-03-29",
    ] {
        for h in [
            "T14:05",
            " 14:05:12",
            "T02:30:00.5",
            "T02:30:00.",
            "T99:99:99",
            "T14",
            "x14:05",
            "T14:05:1",
        ] {
            for z in [
                "", "Z", "+03:00", "-0330", " +0000", "\u{a0}Z", " ", "\n", "z", "+3", "+03:0",
            ] {
                calls.push(call("iso_to_epoch", &[format!("{d}{h}{z}")]));
            }
        }
    }
    let json = [
        "{}",
        "[]",
        "",
        " ",
        "null",
        "true",
        "[true,false,null]",
        "{\"a\":1,\"a\":2}",
        "{\"b\":{\"c\":[1.5,\"x\"]}}",
        "{\"a\":\"\\u00e9é\"}",
        "{a}",
        "[1",
        "1 2",
        "\"\u{5c}ud83d\u{5c}ude00\"",
        "[-0.5,1e3,\"1\"]",
    ];
    calls.extend(json.iter().map(|j| call("json_decode", &[j])));
    // a string's kind, bytes or characters, decides what it is beside another one. Not here: an escape
    // below U+0100 in a file that is no UTF-8, a character in Perl and a byte in this helper
    for v in [
        "x",
        "\\u00e9",
        "\u{e9}",
        "\\u00e9\u{e9}",
        "\\u0041",
        "\\u20ac",
        "\u{20ac}\\u00e9",
        "\u{5c}ud83d\u{5c}ude00",
        "\\u007f",
        "\\u0080",
    ] {
        calls.push(call("json_text", &[format!("{{\"a\":\"{v}\"}}")]));
        calls.push(call(
            "json_text",
            &[format!("{{\"a\":\"{v}\",\"b\":\"\u{4e2d}\"}}")],
        ));
    }
    let raw = [
        &b"{\"a\":\"\xe9\"}"[..],
        b"{\"a\":\"\xe9 \\u20ac\"}",
        b"{\"a\":\"x\",\"b\":\"\xff\"}",
    ];
    calls.extend(raw.iter().map(|r| call("json_text", &[r])));
    for s in [
        "",
        "0b5e7a10",
        SID,
        "short",
        "ABC-DEF-0123",
        "-0b5e7a10",
        "0b5e7a10\n",
        "é5e7a10xx",
        "${CLAUDE_SESSION_ID}",
        "$x",
        "${",
    ] {
        for f in ["sid8", "valid_sid", "unset_value", "sha256_hex"] {
            calls.push(call(f, &[s]));
        }
    }
    calls.push(("unset_value", vec![None]));
    calls.push(("now", vec![]));
    calls.push(call("rand_hex", &["8"]));
    let got = same(&t, &calls, &[], &|| {});
    assert!(some(&got) > 100);
    same(&t, &calls, &[("TZ", "Pacific/Chatham".into())], &|| {});
    for now in ["2026-10-21 14:05", "nonsense"] {
        // a clock that does not read is the machine's: only the readable one is compared
        if now != "nonsense" {
            same(
                &t,
                &[("now", vec![])],
                &[("STORE_TEST_NOW", now.into())],
                &|| {},
            );
        }
    }
}

#[test]
fn documents() {
    let t = Tmp::new("docs");
    let docs: Vec<Vec<u8>> = [
        "",
        "\n",
        "---",
        "---\n---",
        "---\n---\n",
        "---\nkind: handoff\n---\n# T\n\nx\n",
        "--- \r\nkind: handoff\r\n---\t\r\nbody\r\n",
        "---\ndate: 2026-10-21T14:05:12+03:00\nkind: \"hand off\"\n---\nx",
        "---\na: 'x'\nb: \"x'\nc: \"\nd: ''\ne:\nf:x:y\n_g: \"a\" b\"\n---\nx",
        "---\nkind: a\nkind: b\n---\n",
        "---\nbad line\nkind: x\nworse\n---\nbody",
        "---\n# note\n\n  # in\n  kind: x\n---\nbody",
        "---\nkind: x\nno end\n",
        "no\n---\nkind: x\n---\n",
        "---\nk\u{e9}y: x\n---\n",
        "---\ntitle: \u{a0}caf\u{e9}\u{a0}\n---\u{a0}\nb\u{f6}dy",
        "----\n---\n",
        "---\n9a: x\n---\n",
        "---\nkind: x\n---\nlast",
        "---\n: x\n---\n",
    ]
    .iter()
    .map(|s| s.as_bytes().to_vec())
    .chain([
        b"---\ntitle: caf\xe9\xa0\n---\xa0\nb\xf6dy".to_vec(),
        b"---\nk: \xe9\xa0\n---\nx\xff".to_vec(),
    ])
    .collect();
    let rows: Vec<&[u8]> = vec![
        b"",
        b"copy_path\torigin\n",
        b"/a\t/b\t1\tsha\t5\t6\tcopy\tclean\t-\t-\n\n/c\n-\t-\n",
        b"a\t\tb\tc\td\te\tf\tg\th\ti\tj\tk",
        "é\tü\n".as_bytes(),
        b"\xe9\t\xff\n",
    ];
    let big = [
        vec![b'x'; 4 * 1024 * 1024 - 1],
        "é tail".as_bytes().to_vec(),
    ]
    .concat();
    let tree = || {
        for (i, d) in docs.iter().enumerate() {
            put(t.0.join(format!("in/{i}.md")), d);
        }
        for (i, r) in rows.iter().enumerate() {
            put(t.0.join(format!("in/{i}.tsv")), r);
        }
        put(t.0.join("in/big.md"), &big);
        for n in ["z", "é", "a b", "Z", ".dot"] {
            put(t.0.join("in/names").join(n), "");
        }
        put(t.0.join("in/cut"), "aé€\u{1f600}b");
    };
    let mut calls: Vec<Call> = docs.iter().map(|d| call("parse", &[d])).collect();
    calls.extend((0..docs.len()).map(|i| call("read_doc", &[t.at(&format!("in/{i}.md"))])));
    calls.extend((0..rows.len()).map(|i| call("read_manifest", &[t.at(&format!("in/{i}.tsv"))])));
    calls.extend((0..13).map(|n| call("read_text", &[t.at("in/cut"), n.to_string()])));
    for p in ["in/big.md", "in/none", "in/names", "in/names/z"] {
        for f in ["read_doc", "read_text", "list_dir", "read_manifest"] {
            calls.push(call(f, &[t.at(p)]));
        }
    }
    assert!(some(&same(&t, &calls, &[], &tree)) > 60);
}

#[test]
fn files_written() {
    let t = Tmp::new("write");
    let tree = || {
        put(t.0.join("in/there"), "old");
        std::fs::create_dir_all(t.0.join("in/dir")).unwrap();
        symlink("there", t.0.join("in/link")).unwrap();
        symlink("nowhere", t.0.join("in/dangling")).unwrap();
    };
    let mut calls = Vec::new();
    for p in [
        "new", "there", "dir", "link", "dangling", "none/x", "there/x", "Ünï",
    ] {
        for text in ["caf\u{e9}\n", ""] {
            calls.push(call("write_excl", &[t.at(&format!("in/{p}")), text.into()]));
        }
        // a temp name is random, and the text of a failure names it
        if !matches!(p, "none/x" | "there/x") {
            calls.push(call(
                "write_replace",
                &[t.at(&format!("in/{p}")), "two".into()],
            ));
        }
        calls.push(call("mkdir_p", &[t.at(&format!("in/m/{p}"))]));
        calls.push(call("mkdir_p", &[t.at(&format!("in/{p}"))]));
    }
    calls.retain(|(f, a)| !(*f == "write_replace" && a[0].as_ref().unwrap().ends_with(b"/dir")));
    same(&t, &calls, &[], &tree);
}

fn record(
    pid: &str,
    epoch: &str,
    state: &str,
    sid: &str,
    ts: &str,
    start: &str,
) -> (String, String) {
    let name = format!(
        "w/.sessions/by-pid/{pid}-{epoch}.{state}-{}.json",
        &sid[..8]
    );
    let data = format!(
        "{{\"session_id\":\"{sid}\",\"ts\":\"{ts}\",\"pid_lstart\":\"{start}\",\"live\":true}}"
    );
    (name, data)
}

fn session_calls(t: &Tmp) -> Vec<Call> {
    let mut calls = vec![
        in_ctx(t, "ctx", &[]),
        in_ctx(t, "records", &[]),
        in_ctx(t, "records", &[&SID[..8]]),
    ];
    calls.push((
        "resolve_sid",
        in_ctx(t, "", &[]).1.into_iter().chain([None]).collect(),
    ));
    for s in [
        SID,
        OLD,
        "",
        "anon-0123456789",
        "unknown",
        "smoke",
        "$X",
        "${CLAUDE_SESSION_ID}",
        "CLAUDE_SESSION_ID",
        "bad id",
        "0b5e7a10\n",
        "\u{3000}$x",
    ] {
        calls.push(in_ctx(t, "resolve_sid", &[s]));
        calls.push(in_ctx(t, "chain", &[s]));
    }
    calls
}

#[test]
fn sessions() {
    let t = Tmp::new("sessions");
    let own = |sid: &str, ts: &str| {
        record(
            "4242",
            "1792497912",
            "live",
            sid,
            ts,
            "Tue Oct 20  14:05:12 2026",
        )
    };
    let trees: Vec<Vec<(String, String)>> = vec![
        vec![],
        vec![own(SID, "2026-10-21T10:00:00Z")],
        // the newest of two, by time and not by text
        vec![
            own(OLD, "2026-10-21T10:00:00+03:00"),
            own(SID, "2026-10-21T09:00:00Z"),
        ],
        vec![
            own(SID, "2026-10-21T10:00:00Z"),
            record("4242", "1792497912", "ended", SID, "x", STARTED),
        ],
        // another process, another start, a damaged record, odd names
        vec![
            record(
                "4243",
                "1792497912",
                "live",
                SID,
                "2026-10-21T10:00:00Z",
                STARTED,
            ),
            record(
                "4242",
                "1",
                "live",
                OLD,
                "2026-10-21T10:00:00Z",
                "Tue Oct 20 14:05:13 2026",
            ),
            (
                "w/.sessions/by-pid/4242-5.live-0b5e7a10.json".into(),
                "{".into(),
            ),
            (
                "w/.sessions/by-pid/4242-5.live-0B5e7a10.json".into(),
                "{}".into(),
            ),
            (
                "w/.sessions/by-pid/4242-5.gone-0b5e7a10.json".into(),
                "{}".into(),
            ),
            (
                "w/.sessions/by-pid/x4242-5.live-0b5e7a10.json".into(),
                "{}".into(),
            ),
            (
                "w/.sessions/by-pid/4242-5.live-0b5e7a10.json.tmp".into(),
                "{}".into(),
            ),
        ],
        // a record that holds no session id, or no text
        vec![(
            own(SID, "").0,
            "{\"session_id\":[1],\"pid_lstart\":\"Tue Oct 20 14:05:12 2026\"}".into(),
        )],
        vec![(
            own(SID, "").0,
            "{\"session_id\":12345678,\"pid_lstart\":\"Tue Oct 20 14:05:12 2026\"}".into(),
        )],
        // the lineage: three hops, a circle, a damaged link
        vec![
            (
                format!("w/.sessions/{SID}.lineage.json"),
                format!("{{\"previous_session_id\":\"{OLD}\",\"lineage_reason\":\"clear\"}}"),
            ),
            (
                format!("w/.sessions/{OLD}.lineage.json"),
                format!("{{\"previous_session_id\":\"{OLDER}\"}}"),
            ),
            (
                format!("w/.sessions/{OLDER}.lineage.json"),
                "{\"previous_session_id\":\"3d5e7a10-1111\",\"lineage_reason\":\"fork\"}".into(),
            ),
            (
                "w/.sessions/3d5e7a10-1111.lineage.json".into(),
                "{\"previous_session_id\":\"4d5e7a10-1111\"}".into(),
            ),
        ],
        vec![
            (
                format!("w/.sessions/{SID}.lineage.json"),
                format!("{{\"previous_session_id\":\"{OLD}\",\"lineage_reason\":\"clear\"}}"),
            ),
            (
                format!("w/.sessions/{OLD}.lineage.json"),
                format!("{{\"previous_session_id\":\"{SID}\"}}"),
            ),
        ],
        vec![
            (format!("w/.sessions/{SID}.lineage.json"), "[]".into()),
            (
                format!("w/.sessions/{OLD}.lineage.json"),
                "{\"previous_session_id\":\"x y\"}".into(),
            ),
        ],
    ];
    let calls = session_calls(&t);
    for l in &trees {
        let tree = || l.iter().for_each(|(p, d)| put(t.0.join(p), d));
        same(&t, &calls, &[], &tree);
    }
}

/// The roots by flag, by default, in git, with an old default root, and the rows.
#[test]
fn contexts() {
    let t = Tmp::new("ctx");
    let tree = || {
        put(
            t.0.join("home/.claude/handoffs/.sessions/by-pid/4242-7.live-1c5e7a10.json"),
            format!(
                "{{\"session_id\":\"{OLD}\",\"ts\":\"2026-10-21T10:00:00Z\",\"pid_lstart\":\"{STARTED}\"}}"
            ),
        );
        put(t.0.join("home/.claude/trash-staging/2026-10-01/x/f"), "x");
        put(t.0.join("in/.planning/x"), "x");
        put(t.0.join("in/Ünï/x"), "x");
        put(t.0.join("in/repo/x"), "x");
        put(t.0.join("in/file"), "x");
        let ok = Command::new("git")
            .args(["init", "-q"])
            .arg(t.0.join("in/repo"))
            .env("HOME", &t.0)
            .status()
            .unwrap();
        assert!(ok.success());
    };
    let secret = format!(
        "token ghp_{} and\nAKIA{}",
        "a1B2".repeat(9),
        "Q2W3E4R5T6Y7U8I9"
    );
    let roots: [Option<String>; 9] = [
        None,
        Some(t.at("w")),
        Some(t.at("in/.planning/r")),
        Some(t.at("in/repo/r")),
        Some(t.at("in/Ünï/r")),
        Some("rel".into()),
        Some("~/r".into()),
        Some("${user_config.x}".into()),
        Some(String::new()),
    ];
    let mut calls: Vec<Call> = Vec::new();
    let b = |v: &Option<String>| v.as_ref().map(|v| v.clone().into_bytes());
    for r in &roots {
        for (w, d) in [(&None, &None), (r, r), (&None, r), (r, &None)] {
            for r in [r, &None] {
                calls.push(("ctx", vec![b(r), b(w), b(d)]));
            }
        }
        for own in [SID, "unknown"] {
            let own = Some(own.as_bytes().to_vec());
            let text = Some("caf\u{e9}".as_bytes().to_vec());
            calls.push(("log", vec![b(r), None, None, own.clone(), text.clone()]));
            calls.push(("log", vec![None, b(r), None, own.clone(), text]));
            calls.push(("resolve_sid", vec![b(r), None, None, own]));
        }
        calls.push(("records", vec![b(r)]));
    }
    for text in ["", "plain", &secret] {
        calls.push(in_ctx(&t, "scan", &[text]));
    }
    let long = "x".repeat(5000);
    calls.push(in_ctx(&t, "log", &[SID, &long]));
    calls.push((
        "log",
        vec![
            None,
            Some(t.at("in/file").into_bytes()),
            None,
            Some(SID.into()),
            Some("x".into()),
        ],
    ));
    let got = same(&t, &calls, &[], &tree);
    assert!(
        got.iter().any(|a| a.contains(&hex("root-in-git")))
            && got.iter().any(|a| a.contains(&hex("HARD")))
    );
    let bytes = OsStr::from_bytes("Ünï".as_bytes());
    same(
        &t,
        &calls,
        &[("HOME", t.0.join("in").join(bytes).into())],
        &tree,
    );
    same(
        &t,
        &calls,
        &[("XDG_STATE_HOME", t.0.join("in/state").into())],
        &tree,
    );
}

/// The paths a text cites, over random texts of the pieces that matter to the patterns.
#[test]
fn citations() {
    let t = Tmp::new("cited");
    let pieces = [
        "/",
        "~/",
        "$HOME/",
        "${HOME}/",
        "evidence/",
        "./evidence/",
        "./",
        "a",
        "b.txt",
        "log",
        " ",
        " ",
        "\n",
        "\t",
        "`",
        "`",
        "\"",
        "\"",
        "'",
        "'",
        ":12",
        ":12-14",
        ":12\u{2013}14",
        "#L3",
        "#L3-L9",
        "#L3-9",
        ".",
        ":",
        "!",
        "?",
        ",",
        "(",
        ")",
        "-",
        "_",
        "\u{e9}",
        "\u{a0}",
        "\u{2026}",
        "\u{301}",
        "\u{200d}",
        "//",
        "../",
        "<",
        "*",
        "evidence",
        "~",
        "$HOME",
        "\u{4e2d}",
    ];
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut calls = Vec::new();
    for i in 0..500 {
        let n = 1 + next(80);
        let mut text: Vec<u8> = (0..n)
            .flat_map(|_| pieces[next(pieces.len())].bytes())
            .collect();
        if i % 7 == 0 {
            // no UTF-8: read byte by byte
            text.insert(next(text.len() + 1), 0xe9);
        }
        let mut c = in_ctx(&t, "cited", &[]);
        c.1.extend([Some(text), Some(t.at("in/b").into_bytes())]);
        calls.push(c);
    }
    let tree = || {
        put(t.0.join("in/b/evidence/a/log"), "x");
        put(t.0.join("home/a/log"), "x");
        symlink("a", t.0.join("home/log")).unwrap();
    };
    let got = same(&t, &calls, &[], &tree);
    assert!(got.iter().filter(|a| !a.contains("\"v\":[]")).count() > 250);
}
