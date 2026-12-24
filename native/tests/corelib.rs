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
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm settings.pm paths.pm);
umask 077;
my $js = JSON::PP->new->utf8->canonical;
sub enc { my ($v) = @_; my $c = utf8::is_utf8($v) ? 'c' : 'b'; utf8::encode($v) if $c eq 'c'; return "$c:" . unpack('H*', $v) }
my %F = (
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
    elsif (ref $v) { $out = { v => [map { enc($_) } @$v] } }
    else { $out = { v => defined $v ? enc($v) : undef } }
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

fn line(id: usize, f: &str, args: &[&[u8]]) -> String {
    let a: Vec<String> = args
        .iter()
        .map(|a| format!("{{\"$b64\":\"{}\"}}", b64(a)))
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

/// Runs the calls on both sides and compares each answer; `tree` makes the files the calls read and
/// write, anew before each side, so neither sees what the other wrote.
fn same(calls: &[(&str, Vec<&[u8]>)], home: &OsStr, cwd: &Path, tree: &dyn Fn()) -> Vec<String> {
    let lines: String = calls
        .iter()
        .enumerate()
        .map(|(i, (f, a))| line(i, f, a))
        .collect();
    let env = [("HOME", home)];
    tree();
    let p = perl(&lines, &env, cwd);
    tree();
    let n = native(&lines, &env, cwd);
    assert_eq!(n.len(), calls.len(), "native answers");
    assert_eq!(p.len(), calls.len(), "perl answers");
    for i in 0..calls.len() {
        assert_eq!(
            mask(&n[i]),
            mask(&p[i]),
            "{} {:?} HOME={home:?}",
            calls[i].0,
            calls[i]
                .1
                .iter()
                .map(|a| String::from_utf8_lossy(a))
                .collect::<Vec<_>>()
        );
    }
    n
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
        let mut calls: Vec<(&str, Vec<&[u8]>)> = Vec::new();
        for s in TEXTS.iter().chain(PATHS) {
            for f in ["text", "trim", "lc"] {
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
    let mut calls: Vec<(&str, Vec<&[u8]>)> = Vec::new();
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
