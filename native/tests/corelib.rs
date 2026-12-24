//! The core layer (src/corelib) against the Perl modules it ports, through the binary: the same
//! calls go to `store __test corelib` and to plugin/helper/lib (the REF script below) under the
//! same environment, each in a temp HOME of its own, and every answer must be the same, a string's
//! kind (bytes or characters) included.
#![cfg(unix)]

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The repo folder above native/, read at run time, as in the other test files.
fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

/// The Perl side: a line's call, its answer in src/corelib/testcall.rs's form.
const REF: &str = r#"
use strict; use warnings;
use JSON::PP (); use MIME::Base64 ();
require B;
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm);
umask 077;
$testgate::IN_PROCESS = 1;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical;
sub enc { my ($v) = @_; my $c = utf8::is_utf8($v) ? 'c' : 'b'; utf8::encode($v) if $c eq 'c'; return "$c:" . unpack('H*', $v) }
# a value in testcall.rs's form
sub tv {
    return undef unless defined $_[0];
    my $r = ref $_[0];
    return { bool => ${ $_[0] } ? 1 : 0 } if $r eq 'jsonc::Bool';
    return [map { tv($_) } @{ $_[0] }] if $r eq 'ARRAY';
    if ($r eq 'HASH') { my $h = $_[0]; return { map { $_ => tv($h->{$_}) } keys %$h } }
    my $f = B::svref_2object(\$_[0])->FLAGS;
    my $v = $_[0];    # printing a number makes it a string too
    return "n:$v" if ($f & (B::SVf_IOK() | B::SVf_NOK())) && !($f & B::SVf_POK());
    return enc($_[0]);
}
# a module's file variables as at its start (caches)
sub fresh { do $INC{$_} for @_ }
sub at { ctx::init("$_[0]/helper") }
sub hit { my ($re, $s) = @_; return $s =~ $re ? 1 : 0 }
sub die_or { my ($f) = @_; my $v = eval { [$f->()] }; return $v->[0] if $v; (my $e = $@) =~ s/\n\z//; return { die => $e } }
sub resolved { my ($root, %f) = @_; at($root); return settings::resolve(settings::flags_from(\%f)) }
sub one_check { my ($c) = @_; return { %$c } }
my %F = (
    store_word => sub { ctx::store_word(util::text($_[0])) },
    trim_end => sub { my $s = util::text($_[0]); $s =~ s/\s+$//; $s },
    keys => sub { [map { "$_->[0] $_->[1]" } @settings::KEYS] },
    ctx => sub {
        at($_[0]);
        my $c = ctx::user_config()->{triggers};
        return { root => ctx::root(), brand => '' . ctx::brand(), version => ctx::version(), launcher => ctx::launcher(), cmd => ctx::store_cmd(),
                 asset => ctx::asset_path('x.md'), default => ref $c eq 'HASH' ? $c->{default} : undef };
    },
    spec => sub {
        my ($root, $key, $s) = @_;
        at($root); fresh('spec.pm');
        my $l = die_or(sub { spec::load() });
        return $l if exists $l->{die};
        my $re = die_or(sub { spec::re($key) });
        return { has => spec::has($key), get => die_or(sub { spec::get($key) }), list => [spec::list($key)],
                 re => ref $re eq 'HASH' ? $re : hit($re, util::text($s // '')) };
    },
    git_available => sub { git::available() },
    git_where => sub { return { (map { $_ => undef } qw(common_dir toplevel head branch)), %{ git::where($_[0], $_[1]) } } },
    git_check_ignore => sub { git::check_ignore(@_) },
    git_forms => sub { my ($wt, $ms, @p) = @_; git::check_ignore_forms($wt, \@p, $ms) },
    check_path => sub {
        fresh('roots.pm');
        local $roots::DEADLINE = defined $_[1] ? util::clock_ms() + $_[1] : undef;
        return one_check(roots::check_path($_[0]));
    },
    account_home => sub { settings::account_home() },
    resolve => sub {
        my $r = resolved(@_);
        my $uc = ctx::user_config();
        my %d = %{ $r->{defaults} };
        # a fallback number that paths::named has looked at is a string to Perl too
        for my $k (keys %d) { $d{$k} = 0 + $d{$k} if $settings::TYPE{$k} =~ /\A(?:num|bool)\z/ && !(ref $uc->{$k} eq 'HASH' && exists $uc->{$k}{default}) }
        my @n = map { my $n = $_; utf8::encode($n) if utf8::is_utf8($n); $n } @{ $r->{notes} };
        return { (map { $_ => $r->{$_} } qw(values source ambiguous config_key legacy)), defaults => \%d, notes => \@n };
    },
    paths => sub {
        my $p = paths::for(resolved(@_));
        return { %$p, map { $_ => $p->{$_} ? 1 : 0 } qw(from_default disposable_from_default) };
    },
    roots => sub { my $r = resolved(@_); fresh('roots.pm'); my $c = roots::check($r); return { map { $_ => one_check($c->{$_}) } keys %$c } },
    consent => sub { at($_[0]); return { config_dir => settings::config_dir(), consent_dir => settings::consent_dir(), foreign => settings::config_dir_foreign() } },
    load_source => sub { at($_[0]); fresh('settings.pm'); return { %{ settings::load_source($_[1]) } } },
    options => sub { at($_[0]); fresh('settings.pm'); my $o = settings::options_source(); return { options => undef, %$o } },
    list => sub { [settings::list(util::text($_[0]))] },
    decimal => sub { settings::_decimal(util::text($_[0])) },
    pattern => sub { settings::pattern_ok(util::text($_[0]), 200) ? 'ok' : 'invalid' },
    glob => sub { my ($g, $f, $s) = @_; $g = util::text($g); [settings::glob_linear($g, $f), hit(settings::glob_re($g, $f), util::text($s))] },
    ticket => sub {
        my $r = { values => { ticket_pattern => util::text($_[0]) } };
        my $t = settings::ticket_re($r);
        return { custom => $t->{custom}, invalid => $t->{invalid}, id => settings::ticket(util::text($_[1]), $r) };
    },
    secret_extra => sub {
        my $x = settings::secret_extra({ values => { secret_extra_rules => util::text($_[0]) } });
        my $s = util::text($_[1]);
        return { rules => [map { [$_->{id}, 0 + $_->{at}, hit($_->{re}, $s)] } @{ $x->{rules} }], names => [map { [$_->{id}, hit($_->{re}, $s)] } @{ $x->{names} }],
                 invalid => [map { 0 + $_ } @{ $x->{invalid} }] };
    },
    prod => sub {
        my ($root, $reads, $pats, $s) = @_;
        at($root); fresh('spec.pm');
        my $p = settings::prod({ values => { unattended_prod_reads => util::text($reads), prod_patterns => util::text($pats) } });
        $s = util::text($s);
        return { reads => $p->{reads}, reads_invalid => (grep { $_->{key} eq 'unattended_prod_reads' } @{ $p->{invalid} }) ? 1 : 0,
                 classes => [map { ['' . $_->{id}, hit($_->{re}, $s)] } @{ $p->{classes} }], user => 0 + $p->{user}, invalid => [map { defined $_->{index} ? 0 + $_->{index} : () } @{ $p->{invalid} }] };
    },
    protected => sub {
        my $p = settings::protected({ values => { protected_branches => util::text($_[0]) } });
        my $s = util::text($_[1]);
        return { globs => [map { [0 + $_->{at}, $_->{linear}, hit($_->{re}, $s)] } @{ $p->{globs} }], invalid => [map { 0 + $_->{index} } @{ $p->{invalid} }] };
    },
    text => sub { util::text($_[0]) }, abbrev => sub { util::abbrev($_[0]) },
    root_form => sub { util::root_form($_[0]) }, posix_form => sub { util::posix_form($_[0]) },
    list_dir => sub { [util::list_dir($_[0])] }, write_atomic => sub { util::write_atomic($_[0], $_[1]) },
    trim => sub { settings::trim(util::text($_[0])) }, lc => sub { lc util::text($_[0]) },
);
while (my $l = <STDIN>) {
    my $q = $js->decode($l);
    my @a = map { defined $_ ? MIME::Base64::decode_base64($_->{'$b64'}) : undef } @{ $q->{in}{args} };
    my $v = eval { $F{ $q->{in}{fn} }->(@a) };
    my $e = $@;
    my $out;
    if ($e ne '') { $e =~ s/\n\z//; $out = { err => enc($e) } }
    else { $out = { v => tv($v) } }
    print $js->encode({ id => $q->{id}, out => $out }), "\n";
}
"#;

/// A temp folder, removed at the end.
struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = std::env::temp_dir().join(format!("store-corelib-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Tmp(std::fs::canonicalize(&p).unwrap())
    }
}

impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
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

fn line(id: usize, f: &str, args: &[Option<Vec<u8>>]) -> String {
    let a: Vec<String> = args
        .iter()
        .map(|a| match a {
            Some(a) => format!("{{\"$b64\":\"{}\"}}", b64(a)),
            None => "null".into(),
        })
        .collect();
    format!(
        "{{\"id\":\"{id}\",\"in\":{{\"fn\":\"{f}\",\"args\":[{}]}}}}\n",
        a.join(",")
    )
}

/// Runs a side with these lines on stdin, an environment of `env` and PATH alone, in `cwd`.
fn side(mut c: Command, lines: &str, env: &[(&str, &OsStr)], cwd: &Path) -> Vec<String> {
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("STORE_TEST_MODE", "1")
        .envs(env.iter().copied())
        .current_dir(cwd)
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
    String::from_utf8(o.stdout)
        .unwrap()
        .lines()
        .map(String::from)
        .collect()
}

fn native(lines: &str, env: &[(&str, &OsStr)], cwd: &Path) -> Vec<String> {
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "corelib", "--root"]).arg(repo());
    side(c, lines, env, cwd)
}

fn perl(lines: &str, env: &[(&str, &OsStr)], cwd: &Path) -> Vec<String> {
    let mut c = Command::new("perl");
    c.arg("-I").arg(repo().join("plugin/helper/lib"));
    c.args(["-e", REF]);
    side(c, lines, env, cwd)
}

/// The temp name of write_atomic holds the process id and a random number.
fn mask(answer: &str) -> String {
    let dot_tmp = "2e746d702d"; // hex of ".tmp-"
    let Some(at) = answer.find(dot_tmp) else {
        return answer.to_string();
    };
    // digits (hex 30-39), "-" (2d), 4 hex digits (30-39, 61-66), as hex pairs
    let mut end = at + dot_tmp.len();
    while answer.get(end..end + 1) == Some("3") {
        end += 2;
    }
    format!("{}TMP{}", &answer[..at], &answer[end + 2 + 8..])
}

/// `same_env` with HOME alone.
fn same(
    calls: &[(&'static str, Vec<&[u8]>)],
    home: &OsStr,
    cwd: &Path,
    tree: &dyn Fn(),
) -> Vec<String> {
    let calls: Vec<Call> = calls.iter().map(|(f, a)| call(f, a)).collect();
    same_env(&calls, &[("HOME", home)], cwd, tree)
}

/// Runs the calls on both sides and compares each answer; `tree` makes the files the calls read and
/// write, anew before each side, so neither sees what the other wrote. The native answers.
fn same_env(calls: &[Call], env: &[(&str, &OsStr)], cwd: &Path, tree: &dyn Fn()) -> Vec<String> {
    let (n, p) = both(calls, env, cwd, tree);
    let mut bad = Vec::new();
    for i in 0..calls.len() {
        let (n, p) = (mask(&n[i]), mask(&p[i]));
        if n != p {
            bad.push(differs(&calls[i], &n, &p));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} answers differ under {env:?}\n{}",
        bad.len(),
        calls.len(),
        bad[..bad.len().min(12)].join("\n")
    );
    n
}

fn both(
    calls: &[Call],
    env: &[(&str, &OsStr)],
    cwd: &Path,
    tree: &dyn Fn(),
) -> (Vec<String>, Vec<String>) {
    let lines: String = calls
        .iter()
        .enumerate()
        .map(|(i, (f, a))| line(i, f, a))
        .collect();
    tree();
    let p = perl(&lines, env, cwd);
    tree();
    let n = native(&lines, env, cwd);
    assert_eq!(n.len(), calls.len(), "native answers");
    assert_eq!(p.len(), calls.len(), "perl answers");
    (n, p)
}

/// The call and both answers around the first difference.
fn differs(c: &Call, n: &str, p: &str) -> String {
    let at = n.bytes().zip(p.bytes()).take_while(|(a, b)| a == b).count();
    let cut = |s: &str| s[at.saturating_sub(90)..(at + 90).min(s.len())].to_string();
    let args: Vec<String> =
        c.1.iter()
            .map(|a| {
                let t = a.as_deref().map_or("undef".into(), String::from_utf8_lossy);
                t.chars().take(300).collect()
            })
            .collect();
    format!(
        "{} {args:?}\n  native ..{}\n  perl   ..{}",
        c.0,
        cut(n),
        cut(p)
    )
}

const TEXTS: &[&[u8]] = &[
    b"",
    b"a",
    b" \t A b\x0b\x0c\r\n ",
    "\u{a0} \u{c9}t\u{c9} \u{3000}".as_bytes(),
    b"\xa0 \xc9 \x85",
    b"\xff\xfe",
    "\u{212a}\u{17f}\u{130}\u{3a3}".as_bytes(),
    b"\xed\xa0\x80 X",
];

const PATHS: &[&[u8]] = &[
    b"",
    b"~",
    b"~/x",
    b"~x/y",
    b"/",
    b"/a//b/",
    b"rel/x",
    b"./x",
    b"C:/x",
    b"C:\\x",
    b"\\x",
    b"/h/caf\xc3\xa9",
    b"/h/\xff",
    b"/h/a",
    b"/h",
    b"/hx",
    b"/h/caf\xc3\xa9/z",
    b"/h/\xff/z",
    b"/h/caf\xe9/z",
];

#[test]
fn strings_and_path_forms_match_perl() {
    let t = Tmp::new("forms");
    for home in [
        &b"/h"[..],
        b"",
        b"/",
        b"/h/caf\xc3\xa9",
        b"/h/\xff",
        b"/h/caf\xe9",
        b"/h/",
    ] {
        let mut calls: Vec<(&'static str, Vec<&[u8]>)> = Vec::new();
        for s in TEXTS.iter().chain(PATHS) {
            for f in ["text", "trim", "trim_end", "lc", "store_word"] {
                calls.push((f, vec![s]));
            }
        }
        for p in PATHS {
            for f in ["abbrev", "root_form", "posix_form"] {
                calls.push((f, vec![p]));
            }
        }
        same(&calls, OsStr::from_bytes(home), &t.0, &|| {});
    }
}

#[test]
fn files_match_perl() {
    let t = Tmp::new("files");
    let at = |rel: &[u8]| {
        let mut p = t.0.clone().into_os_string().into_vec();
        p.push(b'/');
        p.extend_from_slice(rel);
        p
    };
    let os = |rel: &[u8]| PathBuf::from(OsString::from_vec(at(rel)));
    let tree = || {
        for e in std::fs::read_dir(&t.0).unwrap().flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() {
                std::fs::remove_dir_all(&p).unwrap();
            } else {
                std::fs::remove_file(&p).unwrap();
            }
        }
        std::fs::create_dir_all(os(b"d/sub")).unwrap();
        for n in [&b"b"[..], b"a", b".x", "\u{e9}".as_bytes(), b"Z z"] {
            std::fs::write(os(&[b"d/", n].concat()), b"1").unwrap();
        }
        std::os::unix::fs::symlink(os(b"d"), os(b"ln")).unwrap();
        std::os::unix::fs::symlink(os(b"none"), os(b"dangling")).unwrap();
        std::fs::create_dir(os(b"full")).unwrap();
        std::fs::write(os(b"full/x"), b"1").unwrap();
        std::fs::create_dir(os(b"locked")).unwrap();
        std::fs::set_permissions(os(b"locked"), std::fs::Permissions::from_mode(0o500)).unwrap();
    };
    let names: Vec<Vec<u8>> = [
        &b"d"[..],
        b"ln",
        b"dangling",
        b"none",
        b"d/a",
        b"new/deep/f",
        b"d/a/f",
        b"full",
        b"locked/f",
        b"caf\xc3\xa9/f",
        b"ln/viaf",
    ]
    .iter()
    .map(|n| at(n))
    .collect();
    let mut calls: Vec<(&'static str, Vec<&[u8]>)> = Vec::new();
    for n in &names[..5] {
        calls.push(("list_dir", vec![n]));
    }
    for n in &names[4..] {
        calls.push(("write_atomic", vec![n, b"data \xff\n"]));
        calls.push(("list_dir", vec![&names[0]]));
    }
    // a link at the path is replaced by the file, never followed
    calls.push(("write_atomic", vec![&names[2], b"x"]));
    let out = same(&calls, t.0.as_os_str(), &t.0, &tree);
    assert!(
        out.iter().any(|l| l.contains("\"err\"")),
        "no error case ran"
    );
    let f = os(b"new/deep/f");
    assert_eq!(std::fs::read(&f).unwrap(), b"data \xff\n");
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!((mode(&f), mode(&os(b"new"))), (0o600, 0o700));
    assert!(os(b"dangling").symlink_metadata().unwrap().is_file());
    std::fs::set_permissions(os(b"locked"), std::fs::Permissions::from_mode(0o700)).unwrap();
}

// ------------------------------------------------------------------ the plugin and its settings

fn none() {}

fn join(dir: &Path, rel: &[u8]) -> Vec<u8> {
    let mut p = dir.as_os_str().as_bytes().to_vec();
    p.push(b'/');
    p.extend_from_slice(rel);
    p
}

fn put(p: &[u8], data: &[u8]) {
    let p = PathBuf::from(OsString::from_vec(p.to_vec()));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, data).unwrap();
}

fn manifest() -> String {
    std::fs::read_to_string(repo().join("plugin/.claude-plugin/plugin.json")).unwrap()
}

/// The plugin's name, from its manifest.
fn brand() -> String {
    let m = manifest();
    let rest = &m[m.find("\"name\"").unwrap() + 6..];
    rest.split('"').nth(1).unwrap().to_string()
}

/// A plugin copy with what the core layer reads; `mark`: the consent folder is $HOME/.claude.
fn plugin(dir: &Path, mark: bool) -> Vec<u8> {
    put(
        &join(dir, b".claude-plugin/plugin.json"),
        manifest().as_bytes(),
    );
    let spec = std::fs::read(repo().join("plugin/assets/handoff-spec.json")).unwrap();
    put(&join(dir, b"assets/handoff-spec.json"), &spec);
    if mark {
        put(&join(dir, b".test-consent-home"), b"");
    }
    dir.as_os_str().as_bytes().to_vec()
}

#[test]
fn ctx_and_spec_match_perl() {
    let t = Tmp::new("ctx");
    let long = manifest();
    let mut calls = Vec::new();
    for dir in [
        &b"plain"[..],
        b"it's",
        b"a\"b",
        b"$x",
        b"both'\"",
        "caf\u{e9}".as_bytes(),
        b"no\xffutf",
    ] {
        let root = join(&t.0, dir);
        let m = [&root[..], b"/.claude-plugin/plugin.json"].concat();
        let sp = [&root[..], b"/assets/handoff-spec.json"].concat();
        calls.push(call("ctx", &[&root]));
        calls.push(call("spec", &[&root[..], b"marker_re"]));
        for text in [
            long.as_bytes(),
            b"{}",
            b"[]",
            b"{",
            b"",
            br#"{"name":"","version":null}"#,
            br#"{"name":"x y","version":2.50,"userConfig":[]}"#,
            br#"{"name":7,"version":"1.2","userConfig":{"triggers":{"default":null}}}"#,
            br#"{"name":true,"version":{"a":[1]},"userConfig":{"triggers":{"default":["a"]}}}"#,
            "{\"name\":\"caf\u{e9}\",\"version\":\"\\u00e9\"}".as_bytes(),
            br#"{"name":"caf\u00e9"}"#,
        ] {
            calls.push(call("write_atomic", &[&m[..], text]));
            calls.push(call("ctx", &[&root]));
        }
        for text in [
            &br#"{"marker_re":"^a(b|c)\\s","l":["x",{"y":1},null],"n":5,"o":{},"b":true,"z":null,"bad":"(","s":""}"#[..],
            b"[1]",
            b"{\"a\":",
            b"",
        ] {
            calls.push(call("write_atomic", &[&sp[..], text]));
            for key in ["marker_re", "l", "n", "o", "b", "z", "bad", "s", "missing"] {
                calls.push(call("spec", &[&root[..], key.as_bytes(), b"ab 5"]));
            }
        }
    }
    let home = t.0.as_os_str().to_owned();
    let tree = || {
        for e in std::fs::read_dir(&t.0).unwrap().flatten() {
            std::fs::remove_dir_all(e.path()).unwrap();
        }
    };
    same_env(&calls, &[("HOME", &home)], &t.0, &tree);
    // the shipped spec, every key
    let root = plugin(&t.0.join("shipped"), false);
    let calls: Vec<Call> = [
        "marker_re",
        "sentinel_re",
        "instr_marker_re",
        "fold_line_re",
        "prod_classes",
        "secret_rules",
    ]
    .iter()
    .map(|k| call("spec", &[&root[..], k.as_bytes(), b"plain text"]))
    .collect();
    same_env(&calls, &[("HOME", &home)], &t.0, &none);
}

const NUMBERS: &[&[u8]] = &[
    b"0",
    b"1",
    b"30",
    b"200000",
    b"0.5",
    b".5",
    b"5.",
    b".",
    b"-3",
    b"+7",
    b"--1",
    b"1e3",
    b"1E+2",
    b"1e",
    b"0e5",
    b"0x10",
    b"0X1f",
    b"0o17",
    b"0b101",
    b"-0x2",
    b"0b12",
    b"0o8",
    b"0x",
    b"0xg",
    b"0b",
    b"0a1",
    b"abc",
    b" 12 ",
    b"\t7\n",
    b"5\n",
    b"1e999",
    b"-1e999",
    b"007",
    b"1e16",
    b"1e15",
    b"9007199254740993",
    b"9223372036854775807",
    b"9223372036854775808",
    b"18446744073709551616",
    b"99999999999999999999",
    b"0xffffffffffffffff",
    b"0x1ffffffffffffffff",
    b"0x123456789abcdef0123",
    b"0b10101010101010101010101010101010101010101010101010101010101010101011",
    b"0o7777777777777777777777777",
    b"12abc",
    b"1_000",
    b"1,5",
    b"-0",
    b"-0.0",
    b"1e-7",
    b"0.1",
    b"123456789.123456789",
    b"Infinity",
    b"NaN",
    "\u{ff11}".as_bytes(),
    "\u{a0}5\u{a0}".as_bytes(),
    b"\xa05",
];

const WORDS: &[&[u8]] = &[
    b"true",
    b"false",
    b" True ",
    b"FALSE",
    b"TRUE",
    b"on",
    b"On",
    b"on\n",
    b"off",
    b"auto",
    b"halt",
    b"model",
    b"code",
    b"shadow",
    b" Shadow",
    b"allow",
    b"forbid",
    b"confirm",
    b"yes",
    b"Yes\n",
    b"no",
    b"none",
    b"disabled",
    b"1",
    b"0",
    b"weird",
    b"run",
    b"skip",
    b" Skip-Spend ",
    b"submit",
    b"return",
    b" ",
    b"\t\n",
    "caf\u{e9}".as_bytes(),
    "ye\u{17f}".as_bytes(),
    "\u{a0}true\u{a0}".as_bytes(),
    b"tru\xff",
    b"${user_config.x}",
    b"${user_config.",
    b"",
];

const DIRS: &[&[u8]] = &[
    b"~",
    b"~/x",
    b"/abs/p",
    b"/a/../b//c/",
    b"rel/p",
    b"~u/x",
    "/a/caf\u{e9}".as_bytes(),
    b"/a/\xff",
    b" ",
    b"C:/x",
    b"C:\\x",
    b"\\x",
];

const LISTS: &[&[u8]] = &[
    b"a;b; c ;;",
    b";",
    b"HARD:(",
    b"HARD:foo+;WARN:ba[rz];NAME:*.key",
    b"NAME:a/b;NAME:x\\x3by;NAME:\\x3B?;nope;HARD:;WARN: x ;hard:x",
    b"^[A-Z]+-\\d+$",
    b"([a-z]+)/x",
    b"(?{1})",
    b"(",
    b"[A-Z][A-Z0-9]+-[0-9]+",
    b"feature/*;!x;refs/heads/Rel-*;Main;a**b*;**",
    "HARD:caf\u{e9};caf\u{e9}*".as_bytes(),
    b"HARD:\\p{name=/x/};\\p{L}+",
];

/// `n` entries, and one of `len` characters.
fn long_lists() -> Vec<Vec<u8>> {
    let many = |e: &str| vec![e; 34].join(";").into_bytes();
    vec![
        many("HARD:ab"),
        many("NAME:x*"),
        many("main"),
        format!("HARD:{};WARN:{}", "a".repeat(200), "a".repeat(201)).into_bytes(),
        format!("{};{}", "\u{e9}".repeat(200), "\u{e9}".repeat(201)).into_bytes(),
        format!("NAME:{};NAME:{}", "a".repeat(200), "a".repeat(201)).into_bytes(),
    ]
}

const SUBJECTS: &[&[u8]] = &[
    b"",
    b"foo bar 1",
    b"id.key",
    b"x;y",
    b"feature/ab",
    b"feature/a/b",
    b"rel-1",
    b"main",
    b"a/b/cb",
    b"prod",
    b"my-production-db",
    "caf\u{e9}s".as_bytes(),
    b"caf\xe9",
    b"ab\n",
];

#[test]
fn lists_and_patterns_match_perl() {
    let t = Tmp::new("rules");
    let root = plugin(&t.0.join("p"), false);
    let long = long_lists();
    let lists: Vec<&[u8]> = LISTS
        .iter()
        .copied()
        .chain(long.iter().map(|l| &l[..]))
        .chain([&b""[..], b"${user_config.x}"])
        .collect();
    let mut calls = Vec::new();
    for v in NUMBERS.iter().chain(WORDS) {
        calls.push(call("decimal", &[v]));
    }
    for s in SUBJECTS {
        calls.push(call("secret_extra", &[&b"NAME:x\\X3By"[..], s]));
    }
    for v in &lists {
        calls.push(call("list", &[v]));
        for s in SUBJECTS {
            calls.push(call("secret_extra", &[v, s]));
            calls.push(call("protected", &[v, s]));
            calls.push(call("prod", &[&root[..], b"false", v, s]));
        }
    }
    let reads: [Option<&[u8]>; 5] = [None, Some(b"x"), Some(b" Allow "), Some(b"true"), Some(b"")];
    for v in reads {
        let v = v.map(<[u8]>::to_vec);
        let root = Some(root.clone());
        calls.push(("prod", vec![root, v, None, Some(b"a-prod-b".to_vec())]));
    }
    // no spec at all, a spec without prod_classes, and classes of odd shapes
    let odd = t.0.join("odd");
    let sp = join(&odd, b"assets/handoff-spec.json");
    let odd = odd.as_os_str().as_bytes();
    calls.push(call("prod", &[odd, b"true", b"x", b"a prod b"]));
    for spec in [
        &b"{}"[..],
        br#"{"prod_classes":[]}"#,
        br#"{"prod_classes":[{"id":"a","re":"("},{"id":"b","re":"x"},{"re":"x"},3,{"id":5,"re":true}]}"#,
        br#"{"prod_classes":{"id":"a"}}"#,
    ] {
        calls.push(call("write_atomic", &[&sp[..], spec]));
        calls.push(call("prod", &[odd, b"true", b"x", b"a prod x true"]));
    }
    let globs: &[&[u8]] = &[
        b"",
        b"*",
        b"**",
        b"***",
        b"?",
        b"a*b*c",
        b"a**b",
        b"a*b**c",
        b"*?*",
        b"x*?",
        b"f*r/**",
        b"a.b+c",
        "\u{e9}*".as_bytes(),
        b"\xe9*",
        b"*\n",
    ];
    let subjects: &[&[u8]] = &[
        b"",
        b"a",
        b"abc",
        b"aXbYbZc",
        b"a/b/c",
        b"abbcbc",
        b"for/x/y",
        b"a.b+c",
        b"axb+c",
        b"xy",
        b"x/",
        "\u{e9}x".as_bytes(),
        b"\xe9x",
        b"a\n",
    ];
    for g in globs {
        for f in [&b""[..], b"**"] {
            for s in subjects {
                calls.push(call("glob", &[g, f, s]));
            }
        }
    }
    let tickets: [Option<&[u8]>; 9] = [
        None,
        Some(b""),
        Some(b"[a-z]+-(\\d+)"),
        Some(b"(x)?JIRA"),
        Some(b"^feature/(.*)$"),
        Some(b"[A-Z][A-Z0-9]+-[0-9]+"),
        Some(b"("),
        Some(b"(?{1})"),
        Some(b"\\w+"),
    ];
    for p in tickets {
        for s in [
            &b"feature/ABC-12-x"[..],
            b"abc-7",
            b"JIRA",
            b"feature/a..b",
            b"feature/a/b",
            b"-x",
            b"",
            "\u{e9}\u{e9}-AB-1".as_bytes(),
            b"\xe9 AB-1",
            &[b'a'; 300],
        ] {
            calls.push(("ticket", vec![p.map(<[u8]>::to_vec), Some(s.to_vec())]));
        }
    }
    let far = [&b"x".repeat(250)[..], b"ABC-1234567"].concat();
    calls.push(("ticket", vec![None, Some(far)]));
    let home = t.0.as_os_str().to_owned();
    let tree = || {
        let _ = std::fs::remove_dir_all(t.0.join("odd"));
    };
    let out = same_env(&calls, &[("HOME", &home)], &t.0, &tree);
    assert!(!out.iter().any(|l| l.contains("unsupported")));
}

/// Patterns of every kind, one a line: this helper may not support a pattern Perl takes, and must
/// then say so (ruling: never as Perl's refusal, never as an answer).
const PATTERNS: &str = r"a{3,2}
\x{zz}
\x{}
\o{9}
\o{}
\N{U+zz}
\N{U+}
\N{U+41}
\N{}
[\N]
[\N{SPACE}]
\C
\K
\G
\X
\b{wb}
\B{gcb}
\b{foo}
(?|a|b)
(?(1)a|b)
(a)(?1)
(?R)
(?q)
(?n:a)
(?a:a)
(?aa:a)
(?^:a)
(?^-i:a)
(?i-:a)
(?-i-m:a)
(?<1a>x)
(?<a>x)\k<b>
(?<a>x)\k{a}
(?<a>x)\k'a'
\k
\ka
\g{1}
(a)\g1
(a)\g{-1}
(a)\g{-2}
\g
\1
(a)\2
\10
\8
a**
a{,3}
a{1}{2}
a{1}+
a{1}?
a+++
+a
(?=a)*
^*
$*
\b*
(?:)*
()
[a-\d]
[\d-z]
[[:foo:]]
[[.a.]]
[[=a=]]
[[:alpha:]
[]
[]a]
[^]
[z-a]
[\w-a]
\p
\p{
\p{}
\p{Foo}
\p{IsFoo}
\pZ
\p{L}
\p{Script=Greek}
\p{Greek}
\p1
\c
\cA
\c{
(?#abc
(?#abc)x
(?
(?i
(?i)a
(?<n
(?<n>
(?P<n>a)(?P=n)
(?P<n>a)(?P>n)
(?'n'a)
(?<=a+)b
(?<=a|bc)d
(?<=a{1,300})d
(?<!a*)b
\
a{65534}
a{65535}
a{0,65535}
{
{}
{1}
a{1
a{ 1 }
a{1, 2}
a|*
(|a)
(*
(*FAIL)
|
x{0}
[a-z-9]
[a-c-e]
\E
\u
\y
\z
\Z
\A
\h
\R
\v
[\R]
[\X]
[\b]
[\B]
\e
\07
\08
\777
\400
\x
\xg
[\x]
(?:a
a)
((((((((((a))))))))))\10
\p{^L}
\P{^L}
\p{ L }
@foo
$foo
a$b
(?x: a # c)
(?x: a )
(?<=\X)a
(?!)
(?>a|b)
(?{1})
(??{1})
\p{name=/x/}
\P{gc:/L/}
\p{gc=L}
x\\p{a=/b/}";

#[test]
fn a_pattern_is_never_called_invalid_when_perl_takes_it() {
    let t = Tmp::new("patterns");
    let mut calls: Vec<Call> = PATTERNS.lines().map(|p| call("pattern", &[p])).collect();
    calls.push(call("pattern", &["caf\u{e9}\\c\u{e9}"]));
    calls.push(call("pattern", &["x".repeat(201)]));
    calls.push(call("pattern", &["(".repeat(99) + &")".repeat(99)]));
    let home = t.0.as_os_str().to_owned();
    let (n, p) = both(&calls, &[("HOME", &home)], &t.0, &none);
    let says = |l: &str, w: &[u8]| {
        let hex: String = w.iter().map(|b| format!("{b:02x}")).collect();
        l.contains(&format!("\"b:{hex}\""))
    };
    let (mut ok, mut open, mut bad) = (0, 0, Vec::new());
    for i in 0..calls.len() {
        if says(&n[i], b"unsupported") {
            open += 1;
        } else if n[i] != p[i] {
            bad.push(differs(&calls[i], &n[i], &p[i]));
        } else if says(&n[i], b"ok") {
            ok += 1;
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(ok > 60 && open < 45, "{ok} ok, {open} unsupported");
}

#[test]
fn consent_and_plugin_loads_match_perl() {
    let t = Tmp::new("load");
    let b = brand();
    let at = |rel: &str| join(&t.0, rel.as_bytes());
    let marked = plugin(&t.0.join("marked"), true);
    let shipped = plugin(&t.0.join("shipped"), false);
    // whose settings.json: home/.claude's own, a copy, links to the folder and to the file
    put(&at("home/.claude/settings.json"), b"{}");
    put(&at("copy/settings.json"), b"{}");
    put(&at("hard/x"), b"");
    std::fs::hard_link(
        t.0.join("home/.claude/settings.json"),
        t.0.join("hard/settings.json"),
    )
    .unwrap();
    put(&at("soft/x"), b"");
    let sym = |to: &str, at: &str| std::os::unix::fs::symlink(t.0.join(to), t.0.join(at)).unwrap();
    sym("home/.claude/settings.json", "soft/settings.json");
    sym("home/.claude", "same");
    std::fs::create_dir_all(t.0.join("dirfile/settings.json")).unwrap();
    // marketplaces: a folder one, a file one, one by its install location, two that overlap
    for d in [
        "mk/dir/plug",
        "mk/file/.claude-plugin",
        "mk/loc",
        "mk/two",
        "mk/none",
    ] {
        std::fs::create_dir_all(t.0.join(d)).unwrap();
    }
    let s = |p: &str| String::from_utf8(at(p)).unwrap();
    let known = format!(
        r#"{{"dirm":{{"source":{{"source":"directory","path":"{}"}}}},"filem":{{"source":{{"source":"file","path":"{}/marketplace.json"}}}},
"locm":{{"installLocation":"{}/","source":{{"source":"github"}}}},"twoa":{{"installLocation":"{}"}},"twob":{{"installLocation":"{}"}},
"noinst":{{"installLocation":"{}"}},"bad/name":{{"installLocation":"{}"}},"rel":{{"installLocation":"mk"}},"list":[1],"ref":{{"installLocation":["{}"]}}}}"#,
        s("mk/dir"),
        s("mk/file/.claude-plugin"),
        s("mk/loc"),
        s("mk/two"),
        s("mk/two"),
        s("mk/none"),
        s("mk/none"),
        s("mk/none"),
    );
    let installed = format!(
        "{{\"plugins\":{{\"{b}@dirm\": [ {{\"a\":1}}], \"{b}@filem\":[{{}}],\"{b}@locm\"\n:\t[\n{{}}],\"{b}@twoa\":[{{}}],\"{b}@twob\":[{{}}],\
         \"{b}@old.one\":[{{}}],\"{b}@old.one\":[{{}}],\"{b}@amb-a\":[{{}}],\"{b}@amb.a\":[{{}}],\"{b}@empty\":[],\"x\\\"{b}@quoted\":[{{}}],\"{b}@inline\":[{{}}]}}}}"
    );
    for cfg in ["home/.claude", "copy"] {
        put(
            &at(&format!("{cfg}/plugins/known_marketplaces.json")),
            known.as_bytes(),
        );
        put(
            &at(&format!("{cfg}/plugins/installed_plugins.json")),
            installed.as_bytes(),
        );
    }
    let roots: Vec<Vec<u8>> = vec![
        at(&format!("x/plugins/cache/mkt/{b}/1.0")),
        at(&format!("x/plugins/cache/mkt/{b}/1.0/")),
        at("x/plugins/cache/mkt/other/1.0"),
        format!("/plugins/cache/m/{b}/v").into_bytes(),
        format!("/cache/m/{b}/v").into_bytes(),
        at(&format!("x/plugins/synced/k/{b}")),
        at(&format!("x/plugins/synced/k/{b}~g12")),
        at(&format!("x/plugins/synced/k/{b}~g")),
        at(&format!("x/plugins/synced/k/{b}~g1x")),
        at("mk/dir"),
        at("mk/dir/plug"),
        at("mk/dir/gone/deep"),
        at("mk/dirx"),
        at("mk/file"),
        at("mk/loc"),
        at("mk/two"),
        at("mk/none"),
        at("home/.claude/plugins/data"),
        at("home/.claude/plugins"),
        at("elsewhere"),
        b"rel/path".to_vec(),
        b"".to_vec(),
    ];
    let mut calls = vec![call("account_home", &[""; 0])];
    for root in [&marked, &shipped] {
        calls.push(call("consent", &[root]));
        calls.push(call("options", &[root]));
        calls.push(("load_source", vec![Some(root.clone()), None]));
    }
    for r in &roots {
        calls.push(call("load_source", &[&marked, r]));
    }
    let home = t.0.join("home").into_os_string();
    let dirs: Vec<Option<Vec<u8>>> = [
        "copy",
        "hard",
        "soft",
        "same",
        "dirfile",
        "none",
        "home/.claude",
        "home/.claude/",
    ]
    .iter()
    .map(|d| Some(at(d)))
    .chain([
        None,
        Some(b"".to_vec()),
        Some(b"0".to_vec()),
        Some(b"~/.claude".to_vec()),
    ])
    .collect();
    let mut kinds = String::new();
    for cd in &dirs {
        for data in [
            None,
            Some(format!("/z/data/{b}-inline")),
            Some(format!("/z/data/{b}-old-one//")),
            Some(format!("/z/data/{b}-amb-a")),
            Some(format!("/z/data/{b}-gone")),
            Some("/z/data/".into()),
        ] {
            // the data folder's name matters for the first two settings folders alone
            if data.is_some() && ![Some(at("copy")), None].contains(cd) {
                continue;
            }
            let mut env = vec![("HOME", home.as_os_str())];
            env.extend(
                cd.as_ref()
                    .map(|c| ("CLAUDE_CONFIG_DIR", OsStr::from_bytes(c))),
            );
            env.extend(data.as_ref().map(|d| ("CLAUDE_PLUGIN_DATA", OsStr::new(d))));
            kinds += &same_env(&calls, &env, &t.0, &none).concat();
        }
    }
    for k in ["cache", "synced", "marketplace", "config", "inline"] {
        let hex: String = k.bytes().map(|b| format!("{b:02x}")).collect();
        assert!(kinds.contains(&format!("\"kind\":\"b:{hex}\"")), "no {k}");
    }
    // the root and the plugin's own key in the environment
    for r in roots.iter().step_by(4).chain([&marked]) {
        let env = [
            ("HOME", home.as_os_str()),
            ("CLAUDE_PLUGIN_ROOT", OsStr::from_bytes(r)),
        ];
        same_env(&calls[..7], &env, &t.0, &none);
    }
}

/// xorshift: the same choices on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }

    fn pick<'a>(&mut self, l: &[&'a [u8]]) -> &'a [u8] {
        l[self.next(l.len())]
    }
}

/// A JSON string of these bytes, raw but for what must be escaped.
fn json_str(b: &[u8]) -> Vec<u8> {
    let mut out = vec![b'"'];
    for &c in b {
        match c {
            b'"' | b'\\' => out.extend([b'\\', c]),
            0..=0x1f => out.extend(format!("\\u{c:04x}").bytes()),
            _ => out.push(c),
        }
    }
    out.push(b'"');
    out
}

/// JSON values that are no plain string.
const JSON: &[&[u8]] = &[
    b"true",
    b"false",
    b"null",
    b"0",
    b"1",
    b"30",
    b"3.5",
    b"-2",
    b"1e3",
    b"1e400",
    b"12345678901234567890",
    b"\"\"",
    b"\"\\u0074rue\"",
    b"\"caf\\u00e9\"",
    b"\"\\ud800\"",
    b"\"on\"",
    b"[]",
    b"[\"a\",\"b;c\"]",
    b"[1,2.5]",
    b"[\"HARD:x\",\"caf\\u00e9\",\"caf\xc3\xa9\"]",
    b"[\"a\",null]",
    b"[true]",
    b"[[1]]",
    b"{}",
    b"{\"a\":1}",
];

struct Keys(Vec<(String, String)>);

impl Keys {
    /// The settings keys and their types, as both sides list them.
    fn load(t: &Tmp) -> Keys {
        let out = same_env(
            &[call("keys", &[""; 0])],
            &[("HOME", t.0.as_os_str())],
            &t.0,
            &none,
        );
        let text = |hex: &str| -> String {
            let b: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            String::from_utf8(b).unwrap()
        };
        let keys: Vec<(String, String)> = out[0]
            .split("\"b:")
            .skip(1)
            .map(|p| {
                let row = text(p.split('"').next().unwrap());
                let (k, kind) = row.split_once(' ').unwrap();
                (k.to_string(), kind.to_string())
            })
            .collect();
        assert!(keys.len() > 40);
        Keys(keys)
    }

    /// A value for a key: mostly of its own kind.
    fn value(&self, rng: &mut Rng, i: usize) -> Vec<u8> {
        let of = if rng.next(5) == 0 {
            [NUMBERS, WORDS, DIRS, LISTS][rng.next(4)]
        } else {
            match self.0[i].1.as_str() {
                "num" => NUMBERS,
                "dir" | "file" => DIRS,
                "bool" => WORDS,
                _ if self.0[i].0.ends_with('s') || self.0[i].0.contains("pattern") => LISTS,
                _ => WORDS,
            }
        };
        rng.pick(of).to_vec()
    }
}

/// settings::resolve over every key and every set of sources at once: each run sets a random part
/// of the environment, each call a random part of the flags and of the settings file.
#[test]
fn resolve_matches_perl_for_every_key_and_source() {
    let t = Tmp::new("resolve");
    let marked = plugin(&t.0.join("marked"), true);
    let shipped = plugin(&t.0.join("shipped"), false);
    let keys = Keys::load(&t);
    let b = brand();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut seen = vec![0u8; keys.0.len()];
    let home = t.0.join("home");
    std::fs::create_dir_all(home.join(".claude")).unwrap();
    std::fs::create_dir_all(t.0.join("other")).unwrap();
    for run in 0..20 {
        // no other folder; another one; and the same folder under another name
        let cfg = match run % 4 {
            0 | 1 => None,
            2 => Some(t.0.join("other")),
            _ => Some(home.join(".claude/../.claude")),
        };
        let root = if run % 7 == 6 { &shipped } else { &marked };
        let file = join(
            cfg.as_deref().unwrap_or(&home.join(".claude")),
            b"settings.json",
        );
        let mut env: Vec<(String, OsString)> = vec![("HOME".into(), home.clone().into())];
        env.extend(cfg.map(|c| ("CLAUDE_CONFIG_DIR".to_string(), c.into())));
        let mut in_env = vec![false; keys.0.len()];
        for (i, (k, _)) in keys.0.iter().enumerate() {
            // the first runs have no environment at all
            if run >= 4 && rng.next(2) == 0 {
                in_env[i] = true;
                let v = OsString::from_vec(keys.value(&mut rng, i));
                env.push((format!("CLAUDE_PLUGIN_OPTION_{}", k.to_uppercase()), v));
            }
        }
        let mut calls = Vec::new();
        for n in 0..36 {
            let mut json = format!("{{\"pluginConfigs\":{{\"{b}@m\":{{\"options\":{{").into_bytes();
            let mut args = vec![root.clone()];
            let mut first = true;
            for (i, (k, _)) in keys.0.iter().enumerate() {
                let (flag, saved) = (rng.next(2) == 0, rng.next(2) == 0);
                seen[i] |=
                    1 << (usize::from(flag) * 4 + usize::from(in_env[i]) * 2 + usize::from(saved));
                if flag {
                    args.push(k.replace('_', "-").into_bytes());
                    args.push(keys.value(&mut rng, i));
                }
                if saved {
                    let v = if rng.next(3) == 0 {
                        rng.pick(JSON).to_vec()
                    } else {
                        json_str(&keys.value(&mut rng, i))
                    };
                    if !first {
                        json.push(b',');
                    }
                    first = false;
                    json.extend(format!("\"{k}\":").bytes());
                    json.extend(v);
                }
            }
            json.extend(b"}}");
            if n == 35 {
                // a second key for the plugin: no saved option counts
                json.extend(format!(",\"{b}@n\":{{}}").bytes());
            }
            json.extend(b"}}");
            calls.push(call("write_atomic", &[&file, &json]));
            calls.push(call("resolve", &args));
            calls.push(call("resolve", &[root]));
            // the file alone, and nothing but the environment
            if n % 9 == 8 {
                calls.push(call("write_atomic", &[&file[..], b"{}"]));
                calls.push(call("resolve", &args));
                calls.push(call("resolve", &[root]));
            }
        }
        let env: Vec<(&str, &OsStr)> = env.iter().map(|(k, v)| (&k[..], &v[..])).collect();
        let out = same_env(&calls, &env, &t.0, &none);
        assert!(!out.iter().any(|l| l.contains("\"unsupported\"")));
    }
    for (i, (k, _)) in keys.0.iter().enumerate() {
        assert_eq!(seen[i], 0xff, "{k}: a set of sources never ran");
    }
}

/// The settings file in every shape, other manifests, and the flags' short forms.
#[test]
fn settings_files_and_manifests_match_perl() {
    let t = Tmp::new("files2");
    let root = plugin(&t.0.join("p"), true);
    let b = brand();
    let home = t.0.join("home");
    let file = join(&home, b".claude/settings.json");
    let mut calls = vec![call("options", &[&root]), call("resolve", &[&root])];
    let shapes = [
        String::new(),
        "{".into(),
        "[]".into(),
        "null".into(),
        "{}".into(),
        r#"{"pluginConfigs":[]}"#.into(),
        r#"{"pluginConfigs":{}}"#.into(),
        format!(r#"{{"pluginConfigs":{{"{b}":{{"options":{{"watcher":"off"}}}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a":{{"options":{{"watcher":"off"}}}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a@b":{{"options":{{"watcher":false}}}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a":{{"options":[1]}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a":{{}}}}}}"#),
        format!(r#"{{"pluginConfigs":{{"{b}@a":3}}}}"#),
        format!(
            r#"{{"pluginConfigs":{{"{b}@b":{{}},"{b}@a":{{"options":{{"watcher":"off"}}}}}}}}"#
        ),
        format!(
            r#"{{"pluginConfigs":{{"{b}@a":{{"options":{{"watcher":"on"}}}},"{b}@a":{{"options":{{"watcher":"off"}}}}}}}}"#
        ),
        format!(
            r#"{{"pluginConfigs":{{"{b}@inline":{{"options":{{"watcher":"off"}}}},"{b}@a":{{"options":{{"watcher":"shadow"}}}}}}}}"#
        ),
        format!(r#"{{"pluginConfigs":{{"{b}x@a":{{}},"@a":{{}},"":{{}},"x@{b}":{{}}}}}}"#),
        format!(
            r#"{{"pluginConfigs":{{"{b}@caf\u00e9":{{"options":{{"log_dir":"/caf\u00e9"}}}}}}}}"#
        ),
    ];
    for s in &shapes {
        calls.push(call("write_atomic", &[&file[..], s.as_bytes()]));
        calls.push(call("options", &[&root]));
        calls.push(call("resolve", &[&root]));
    }
    for (flag, v) in [
        ("root", "/r"),
        ("log-dir", "~/l"),
        ("log_dir", "~/l"),
        ("disposable-root", "/d"),
        ("keep-days", "3"),
        ("quota-mb", "4"),
        ("repo-roots", "/x"),
        ("queue-cmd", "x"),
        ("prod-patterns", "x"),
        ("stage", "x"),
        ("triggers", "${user_config.x}"),
    ] {
        calls.push(call("resolve", &[&root[..], flag.as_bytes(), v.as_bytes()]));
    }
    // a manifest with no default for some keys, and with defaults of other types
    let m = join(&t.0, b"p/.claude-plugin/plugin.json");
    for text in [
        "{}".to_string(),
        r#"{"name":"x","userConfig":{"triggers":{"default":5},"watcher":{"default":true},"idle_compact":{"default":"off"},"resume_proceed":{"default":"false"},"keep_warm_hours":{"default":"x"},"handoff_root":{"default":"~/.local/state"},"idle_handoff_turn":{},"disposable_root":{"default":""}}}"#.into(),
        manifest(),
    ] {
        calls.push(call("write_atomic", &[&m[..], text.as_bytes()]));
        for v in ["", " ", "off", "confirm"] {
            let mut a = vec![&root[..]];
            for k in ["idle-compact", "idle-handoff-turn", "resume-proceed", "restart-on-update", "idle-handoff-near-limit"] {
                a.extend([k.as_bytes(), v.as_bytes()]);
            }
            calls.push(call("resolve", &a));
        }
        calls.push(call("paths", &[&root]));
    }
    let inline = t.0.join("p");
    for pr in [None, Some(inline.as_os_str()), Some(OsStr::new("rel"))] {
        let mut env = vec![("HOME", home.as_os_str())];
        env.extend(pr.map(|p| ("CLAUDE_PLUGIN_ROOT", p)));
        let tree = || {
            let _ = std::fs::remove_dir_all(&home);
            plugin(&t.0.join("p"), true);
        };
        same_env(&calls, &env, &t.0, &tree);
    }
    // a folder where the file should be, and one nobody may read
    let env = [("HOME", home.as_os_str())];
    let few = [call("options", &[&root]), call("resolve", &[&root])];
    let at = home.join(".claude/settings.json");
    let folder = || {
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&at).unwrap();
    };
    same_env(&few, &env, &t.0, &folder);
    let locked = || {
        let _ = std::fs::remove_dir_all(&home);
        put(&file, b"{}");
        std::fs::set_permissions(&at, std::fs::Permissions::from_mode(0o000)).unwrap();
    };
    same_env(&few, &env, &t.0, &locked);
}

/// PF-8: a flag that starts with `${` counts as not given, whatever follows; the environment and
/// the file keep Perl's narrower rule (compared above).
#[test]
fn an_unfilled_flag_is_no_flag() {
    let t = Tmp::new("pf8");
    let root = plugin(&t.0.join("p"), true);
    let home = t.0.as_os_str().to_owned();
    let a: [&[u8]; 5] = [&root, b"log-dir", b"${HOME}", b"queue-cmd", b"${X}"];
    let calls = [call("resolve", &[&root]), call("resolve", &a)];
    let lines: String = calls.iter().map(|(f, a)| line(0, f, a)).collect();
    let n = native(&lines, &[("HOME", &home)], &t.0);
    assert_eq!(n[0], n[1]);
}

// ------------------------------------------------------------------ paths, roots, git

#[test]
fn paths_match_perl() {
    let t = Tmp::new("paths");
    let root = plugin(&t.0.join("p"), true);
    let b = brand();
    let h = |rel: &str| t.0.join(rel);
    // the old folders there; the state folder a link to the old one; nothing
    std::fs::create_dir_all(h("old/.claude/handoffs")).unwrap();
    std::fs::create_dir_all(h("old/.claude/trash-staging")).unwrap();
    std::fs::create_dir_all(h("ln/.claude/handoffs")).unwrap();
    let state = format!("ln/.local/state/{b}");
    std::fs::create_dir_all(h(&state)).unwrap();
    std::os::unix::fs::symlink(h("ln/.claude/handoffs"), h(&state).join("handoffs")).unwrap();
    std::fs::create_dir_all(h("new")).unwrap();
    let def = format!("~/.local/state/{b}/handoffs");
    let disp = format!("~/.local/state/{b}/disposable");
    let own = [
        "~/.claude/handoffs",
        "/tmp/x/../y",
        "rel",
        "C:/x",
        "~",
        "~/.claude/trash-staging",
        &def,
        &disp,
        "/",
    ];
    let mut calls = vec![call("paths", &[&root])];
    for v in own {
        for flags in [
            vec!["root", v],
            vec!["disposable-root", v],
            vec!["log-dir", v],
            vec!["root", v, "log-dir", "/w", "disposable-root", "rel"],
        ] {
            let mut a = vec![&root[..]];
            a.extend(flags.iter().map(|f| f.as_bytes()));
            calls.push(call("paths", &a));
        }
    }
    let homes = [
        h("old").into_os_string(),
        h("ln").into_os_string(),
        h("new").into_os_string(),
        "".into(),
        "/".into(),
        "relhome".into(),
    ];
    let xdg = h("old/.local/state").into_os_string();
    for home in &homes {
        for x in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("rel")),
            Some(OsStr::new("/x//y")),
            Some(xdg.as_os_str()),
        ] {
            let mut env = vec![("HOME", home.as_os_str())];
            env.extend(x.map(|x| ("XDG_STATE_HOME", x)));
            same_env(&calls, &env, &t.0, &none);
        }
    }
    let env = [
        ("HOME", homes[0].as_os_str()),
        ("CLAUDE_PLUGIN_OPTION_HANDOFF_ROOT", OsStr::new(&def)),
        (
            "CLAUDE_PLUGIN_OPTION_LOG_DIR",
            OsStr::from_bytes(b"/l/\xff"),
        ),
    ];
    same_env(&calls, &env, &t.0, &none);
}

fn git(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "init.defaultBranch=main", "-c", "user.name=t"])
        .args([
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("HOME", dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// Work trees with every kind of ignore rule, and folders beside them; the paths to ask about.
fn trees(t: &Path) -> Vec<Vec<u8>> {
    let mut ask = Vec::new();
    let rules: [&[u8]; 12] = [
        b"",
        b"wlogs/\n",
        b"wlogs\n",
        b"wlogs/*\n!wlogs/*.jsonl\n",
        b"*\n",
        b"*\n!wlogs/\n",
        b"*/\n!wlogs/\n",
        b"!wlogs/\n",
        "caf\u{e9}/\n".as_bytes(),
        "!cafe\u{301}/\n*\n".as_bytes(),
        b"/deep/wlogs/\n",
        b":(top)x\n[ab]*/\n",
    ];
    for (i, r) in rules.iter().enumerate() {
        let wt = t.join(format!("wt{i}"));
        std::fs::create_dir_all(wt.join("made")).unwrap();
        git(&wt, &["init", "-q"]);
        put(&join(&wt, b".gitignore"), r);
        for rel in [
            &b"wlogs"[..],
            b"made",
            b"made/wlogs",
            b"deep/wlogs",
            "caf\u{e9}".as_bytes(),
            "cafe\u{301}".as_bytes(),
            "\u{43f}\u{440}\u{43e}\u{435}\u{43a}\u{442}".as_bytes(),
            "\u{3b1}".as_bytes(),
            b"no\xffutf",
            b":(top)x",
            b"abc",
            b".planning/x",
            b"x/.Planning",
            b".git/x",
            b".planningx",
        ] {
            ask.push(join(&wt, rel));
        }
        ask.push(join(t, format!("wt{i}").as_bytes()));
        ask.push(join(t, format!("wt{i}/").as_bytes()));
    }
    // an existing folder that git ignores, and one it brings back
    for (i, rel) in [(1, "wlogs"), (3, "wlogs"), (5, "wlogs"), (4, "wlogs")] {
        let wt = t.join(format!("wt{i}m"));
        std::fs::create_dir_all(wt.join(rel)).unwrap();
        git(&wt, &["init", "-q"]);
        put(&join(&wt, b".gitignore"), rules[i]);
        ask.push(join(&wt, rel.as_bytes()));
        ask.push(join(&wt, b"wlogs/sub/new"));
    }
    std::os::unix::fs::symlink(t.join("wt1"), t.join("link")).unwrap();
    std::fs::create_dir_all(t.join("fake/.git")).unwrap();
    std::fs::create_dir_all(t.join("plain")).unwrap();
    std::fs::create_dir_all(t.join("dangling")).unwrap();
    std::os::unix::fs::symlink(t.join("nowhere"), t.join("dangling/.git")).unwrap();
    put(&join(t, b"plain/file"), b"");
    for rel in [
        "link/wlogs",
        "fake/x",
        "plain",
        "plain/file/x",
        "plain/new",
        "dangling/x",
        "none",
    ] {
        ask.push(join(t, rel.as_bytes()));
    }
    ask
}

#[test]
fn roots_and_ignore_checks_match_perl() {
    let t = Tmp::new("roots");
    let root = plugin(&t.0.join("p"), true);
    let w = t.0.join("w");
    std::fs::create_dir_all(&w).unwrap();
    let ask = trees(&w);
    let mut calls: Vec<Call> = Vec::new();
    for p in &ask {
        calls.push(call("check_path", &[p]));
        calls.push(call("roots", &[&root[..], b"root", p]));
    }
    for ms in ["-5", "40", "60000"] {
        calls.push(call("check_path", &[&ask[0][..], ms.as_bytes()]));
        calls.push(call(
            "check_path",
            &[&join(&w, b"plain/new")[..], ms.as_bytes()],
        ));
    }
    calls.push(("check_path", vec![None]));
    for p in ["", "/", "rel/x", "~/x", "w/wt1/wlogs"] {
        calls.push(call("check_path", &[p]));
    }
    for (a, b) in [("rel", "/x"), ("~", "rel"), ("/x", "~/w/wt2/wlogs")] {
        let args = ["root", a, "log-dir", b, "disposable-root", b];
        let mut l = vec![&root[..]];
        l.extend(args.iter().map(|a| a.as_bytes()));
        calls.push(call("roots", &l));
    }
    let wt = join(&w, b"wt3");
    for paths in [
        vec![],
        vec!["./wlogs"],
        vec!["./wlogs/", "./made", "./x y"],
        vec!["../out"],
        vec![""],
    ] {
        let mut l = vec![&wt[..], b"2000"];
        l.extend(paths.iter().map(|p| p.as_bytes()));
        calls.push(call("git_forms", &l));
    }
    for (d, p) in [
        ("wt2", "wlogs"),
        ("wt2", "x"),
        ("plain", "x"),
        ("none", "x"),
        ("wt2", "../x"),
    ] {
        let d = join(&w, d.as_bytes());
        calls.push(call("git_check_ignore", &[&d[..], p.as_bytes(), b"2000"]));
    }
    let home = t.0.as_os_str().to_owned();
    let out = same_env(&calls, &[("HOME", &home)], &t.0, &none).concat();
    for r in [
        "root-in-git",
        "root-in-planning",
        "root-unchecked",
        "root-unset",
        "root-invalid",
    ] {
        let hex: String = r.bytes().map(|b| format!("{b:02x}")).collect();
        assert!(out.contains(&hex), "no {r}");
    }
    assert!(out.contains("\"ignored\":\"n:1\""));
    // no git on PATH at all
    let mut few = calls[..40].to_vec();
    few.push(call("git_available", &[""; 0]));
    few.push(call("git_where", &[&wt[..], b"2000"]));
    few.push(call("git_where", &[&b"/none"[..], b"2000"]));
    let perl_dir = perl_only(&t.0);
    let env = [("HOME", home.as_os_str()), ("PATH", perl_dir.as_os_str())];
    same_env(&few, &env, &t.0, &none);
}

/// A PATH folder with perl and no git.
fn perl_only(t: &Path) -> PathBuf {
    let d = t.join("perl-bin");
    std::fs::create_dir_all(&d).unwrap();
    std::os::unix::fs::symlink("/usr/bin/perl", d.join("perl")).unwrap();
    d
}

#[test]
fn git_where_matches_perl() {
    let t = Tmp::new("where");
    let w = &t.0;
    let repo = |name: &str| {
        let d = w.join(name);
        std::fs::create_dir_all(d.join("sub/deep")).unwrap();
        git(&d, &["init", "-q"]);
        d
    };
    let commit = |d: &Path| git(d, &["commit", "-q", "--allow-empty", "-m", "x"]);
    commit(&repo("one"));
    repo("unborn");
    let d = repo("detached");
    commit(&d);
    git(&d, &["checkout", "-q", "--detach"]);
    let d = repo("caf\u{e9} x");
    commit(&d);
    git(&d, &["checkout", "-q", "-b", "feature/\u{e9}-1"]);
    git(
        &w.join("one"),
        &["worktree", "add", "-q", "-b", "side", "../tree"],
    );
    let bare = w.join("bare.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "-q", "--bare"]);
    std::fs::create_dir_all(w.join("plain")).unwrap();
    put(&join(w, b"file"), b"");
    std::os::unix::fs::symlink(w.join("one/sub"), w.join("ln")).unwrap();
    let mut calls: Vec<Call> = [
        "one",
        "one/sub/deep",
        "one/.git",
        "unborn",
        "detached",
        "caf\u{e9} x",
        "caf\u{e9} x/sub",
        "tree",
        "bare.git",
        "plain",
        "file",
        "none",
        "ln",
    ]
    .iter()
    .map(|d| call("git_where", &[&join(w, d.as_bytes())[..], b"5000"]))
    .collect();
    calls.push(("git_where", vec![None, Some(b"5000".to_vec())]));
    calls.push(call("git_where", &["one", "5000"]));
    calls.push(call("git_where", &["", "5000"]));
    let home = w.as_os_str().to_owned();
    let out = same_env(&calls, &[("HOME", &home)], w, &none);
    assert!(out[0].contains("\"in_git\":\"n:1\""), "{}", out[0]);
    // a git that prints odd things: each is a program of its own on PATH
    for (i, script) in [
        "exit 128",
        "echo one; exit 1",
        "printf 'a\\nb\\nABCDEF0\\n'",
        "printf '/r/.git//\\n/r\\n0123456789abcdef\\nx\\n'; [ \"$3\" = symbolic-ref ] && exit 3",
        "case $4 in --path-format*) exit 129;; esac; printf '.git\\n/top\\n'",
        "case $4 in --path-format*) printf 'x\\n'; exit 129;; esac; printf '\\n\\n'",
        "printf 'a \\303\\251 \\n'",
        "printf '%s\\n' \"$GIT_OPTIONAL_LOCKS$LC_ALL\" \"$GIT_TERMINAL_PROMPT\"",
        "printf 'x\\0001\\0p/\\0./a\\0x\\0001\\0p/\\0./a/\\0'",
        "sleep 3",
    ]
    .iter()
    .enumerate()
    {
        let bin = w.join(format!("bin{i}"));
        let f = join(&bin, b"git");
        put(&f, format!("#!/bin/sh\n{script}\n").as_bytes());
        std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut path = bin.into_os_string();
        path.push(":/usr/bin:/bin");
        let one = join(w, b"one");
        let calls = [
            call("git_where", &[&one[..], b"400"]),
            call("git_check_ignore", &[&one[..], b"x", b"400"]),
            call("git_forms", &[&one[..], b"400", b"./a", b"./a/"]),
            call("git_forms", &[&one[..], b"400", b"./a"]),
            call("check_path", &[&join(w, b"one/new")[..], b"400"]),
        ];
        let env = [("HOME", home.as_os_str()), ("PATH", path.as_os_str())];
        same_env(&calls, &env, w, &none);
    }
}
