//! Part B's shared functions and `sweep` against their Perl twins. The functions: the same calls go to
//! `store __test corelib` (src/corelib/testbase.rs) and to plugin/helper/lib (the REF script below)
//! under one environment, over the same files, and every answer must be the same, a string's kind
//! (bytes or characters) included.
#![cfg(unix)]

mod common;

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm git.pm roots.pm settings.pm paths.pm log.pm identity.pm lock.pm
                  userre.pm secrets.pm rc.pm bucket.pm args.pm transcript.pm dispatch.pm nonce.pm frontmatter.pm sidecar.pm sessions.pm);
umask 077;
$testgate::IN_PROCESS = 1;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical;
sub enc { my ($v) = @_; my $c = utf8::is_utf8($v) ? 'c' : 'b'; utf8::encode($v) if $c eq 'c'; return "$c:" . unpack('H*', $v) }
sub tv {
    return undef unless defined $_[0];
    my $r = ref $_[0];
    return ${ $_[0] } if $r eq 'RAW';
    return { bool => ${ $_[0] } ? 1 : 0 } if $r eq 'jsonc::Bool';
    return [map { tv($_) } @{ $_[0] }] if $r eq 'ARRAY';
    if ($r eq 'HASH') { my $h = $_[0]; return { map { $_ => tv($h->{$_}) } keys %$h } }
    my $f = B::svref_2object(\$_[0])->FLAGS;
    my $v = $_[0];
    return "n:$v" if ($f & (B::SVf_IOK() | B::SVf_NOK())) && !($f & B::SVf_POK());
    return enc($_[0]);
}
# a list or an object as text: no address
sub no_address { my ($t) = @_; $t =~ s/\(0x[0-9a-f]+\)/(0x0)/g; return $t }
# a value whose numbers are texts too
sub flat_of {
    my ($v) = @_;
    return undef unless defined $v;
    my $r = ref $v;
    return { bool => $$v ? 1 : 0 } if $r eq 'jsonc::Bool';
    return [map { flat_of($_) } @$v] if $r eq 'ARRAY';
    return { map { $_ => flat_of($v->{$_}) } keys %$v } if $r eq 'HASH';
    return enc("$v");
}
sub flat { my $f = flat_of($_[0]); return bless \$f, 'RAW' }
# rc::init of (root, sid, the call's own arguments, '--', flags); its own arguments
sub run_ctx {
    my ($root, $sid, @own) = @{ $_[0] };
    my ($i) = grep { ($own[$_] // '') eq '--' } 0 .. $#own;
    my %f = splice(@own, $i + 1);
    pop @own;
    ctx::init("$root/helper");
    do $INC{$_} for qw(roots.pm spec.pm userre.pm secrets.pm);
    rc::init(sid => $sid, flags => settings::flags_from(\%f));
    return @own;
}
sub classic { return util::read_file(rc::watch() . "/$_[0].classic.jsonl") }
sub keyed { return [map { my %r = %$_; my $k = delete $r{_key}; [enc($k), flat_of(\%r)] } @{ $_[0] }] }
my %F = (
    dispatch_read => sub { flat(dispatch::read(@_)) },
    dispatch_all => sub { my @r = dispatch::all(@_); flat([map { my $e = delete $_->{_epoch}; [$e, $_] } @r]) },
    dispatch_is => sub { my $r = jsonc::decode($_[0]); [dispatch::is_native($r), dispatch::is_mod($r)] },
    fm_read => sub { my ($h, $b) = frontmatter::read($_[0]); return $h ? flat([$h, $b]) : undef },
    fm_write => sub { frontmatter::write(jsonc::decode($_[0])) },
    git_measure => sub { my $m = git::measure(@_); delete $m->{ms}; $m->{count} = 0 + $m->{count} if exists $m->{count}; return $m },
    sidecar => sub { flat(sidecar::newest($_[0])) },
    first_row => sub { flat(sessions::first_row(@_)) },
    record_live => sub { sessions::record_live(jsonc::decode($_[0])) },
    lineage => sub { my ($s) = run_ctx(\@_); flat(sessions::lineage($s)) },
    records_for => sub {
        my ($s) = run_ctx(\@_);
        my $r = sessions::records_for($s);
        my $f = { n => "n:$r->{n}", live => keyed($r->{live}), all => keyed($r->{all}), newest => flat_of($r->{newest}) };
        return bless \$f, 'RAW';
    },
    own_start => sub {
        my ($s) = run_ctx(\@_);
        my $r = sessions::own_start($s) or return undef;
        my $f = [enc("$r->{since}"), enc("$r->{until}"), "n:$r->{coarse}"];
        return bless \$f, 'RAW';
    },
    ended => sub { my ($s) = run_ctx(\@_); sessions::ended($s) },
    session_key => sub { run_ctx(\@_); sessions::_key(rc::claude()) },
    as_session => sub {
        my ($s, $by, $c) = run_ctx(\@_);
        rc::emit('before', [x => '1']);
        my $in = rc::as_session($s, { finished_by => $by, claude => defined $c ? jsonc::decode($c) : undef }, sub {
            rc::emit('inside', [x => '1']);
            my $k = rc::claude();
            return [rc::sid_dir(), rc::finished_by(), sessions::_key({ pid => $k->{pid} // 0, lstart => $k->{lstart} })];
        });
        rc::emit('after', [x => '1']);
        return [$in, rc::sid_dir(), classic('before-sid'), classic('other-sid')];
    },
    with_lock => sub {
        my ($path, $old) = run_ctx(\@_);
        if (defined $old) { open(my $fh, '>:raw', $path) or die; print $fh $old; close $fh }
        my $r = eval { lock::with($path, { sid => 'before-sid', actor => 'test' }, sub { rc::emit('held', []); 7 }, wait_ms => 40) };
        (my $e = $@) =~ s/\n\z//;
        return [$r // $e, (util::read_file($path) // 'x') eq '' ? 1 : 0, classic('before-sid')];
    },
    person_input => sub { my ($k, $t) = transcript::person_input(jsonc::decode($_[0])); return defined $k ? [$k, no_address($t)] : undef },
);
while (my $l = <STDIN>) {
    my $q = $js->decode($l);
    my @a = map { defined $_ ? MIME::Base64::decode_base64($_->{'$b64'}) : undef } @{ $q->{in}{args} };
    my $v = eval { [scalar $F{ $q->{in}{fn} }->(@a)] };
    my $e = $@;
    my $out;
    if ($e ne '') { $e =~ s/\n\z//; $out = { err => enc($e) } }
    else { $out = { v => tv($v->[0]) } }
    print $js->encode({ id => $q->{id}, out => $out }), "\n";
}
"#;

/// A temp folder, removed at the end.
struct Tmp(PathBuf);

impl Tmp {
    fn new(tag: &str) -> Tmp {
        let p = common::fresh_dir(&format!("cmdsweep-{tag}"));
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

fn line(id: usize, (f, args): &Call) -> String {
    let a: Vec<String> = args
        .iter()
        .map(|a| match a {
            Some(a) => format!("{{\"$b64\":\"{}\"}}", b64(a)),
            None => "null".into(),
        })
        .collect();
    let a = a.join(",");
    format!("{{\"id\":\"{id}\",\"in\":{{\"fn\":\"{f}\",\"args\":[{a}]}}}}\n")
}

type Env<'a> = [(&'a str, OsString)];

fn side(mut c: Command, lines: &str, env: &Env, cwd: &Path) -> Vec<String> {
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("TZ", "Europe/Berlin")
        .env("HOME", cwd.join("home"))
        .env("STORE_TEST_MODE", "1")
        .envs(env.iter().map(|(k, v)| (k, v)))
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
    let out = String::from_utf8(o.stdout).unwrap();
    // the native side answers a line it cannot take with an error of its own
    let wrong: Vec<&str> = out.lines().filter(|l| !l.contains("\"out\"")).collect();
    let err = String::from_utf8_lossy(&o.stderr);
    let first = &wrong[..wrong.len().min(3)];
    assert!(o.status.success(), "{:?}: {err} {first:?}", o.status);
    out.lines().map(String::from).collect()
}

/// Runs the calls on both sides and compares each answer; `tree` makes the files the calls read and
/// write, anew before each side. The native answers.
fn same(calls: &[Call], env: &Env, cwd: &Path, tree: &dyn Fn()) -> Vec<String> {
    let lines: Vec<String> = calls.iter().enumerate().map(|(i, c)| line(i, c)).collect();
    let lines = lines.concat();
    let mut c = Command::new("perl");
    c.arg("-I").arg(repo().join("plugin/helper/lib"));
    c.args(["-e", REF]);
    tree();
    let p = side(c, &lines, env, cwd);
    let mut c = Command::new(env!("CARGO_BIN_EXE_store"));
    c.args(["__test", "corelib", "--root"].map(OsStr::new));
    c.arg(repo());
    tree();
    let n = side(c, &lines, env, cwd);
    assert_eq!((n.len(), p.len()), (calls.len(), calls.len()), "answers");
    let bad: Vec<String> = (0..calls.len())
        .filter(|&i| n[i] != p[i])
        .map(|i| differs(&calls[i], &n[i], &p[i]))
        .collect();
    assert!(
        bad.is_empty(),
        "{} of {} answers differ\n{}",
        bad.len(),
        calls.len(),
        bad[..bad.len().min(12)].join("\n")
    );
    n
}

/// The call and both answers around the first difference.
fn differs(c: &Call, n: &str, p: &str) -> String {
    let at = n.bytes().zip(p.bytes()).take_while(|(a, b)| a == b).count();
    let cut = |s: &str| s[at.saturating_sub(90)..(at + 90).min(s.len())].to_string();
    let show = |a: &Option<Vec<u8>>| -> String {
        let t = a.as_deref().map_or("undef".into(), String::from_utf8_lossy);
        t.chars().take(400).collect()
    };
    let args: Vec<String> = c.1.iter().map(show).collect();
    format!(
        "{} {args:?}\n  native ..{}\n  perl   ..{}",
        c.0,
        cut(n),
        cut(p)
    )
}

/// How many answers are not null.
fn some(answers: &[String]) -> usize {
    answers.iter().filter(|a| !a.contains("\"v\":null")).count()
}

/// JSON values a field of a row may hold.
const ODD: &[&str] = &[
    "null", "0", "1", "\"\"", "\"0\"", "true", "false", "[]", "{}", "0.0", "\"x\"",
];

const PERSON_TEXTS: &[&str] = &[
    "hello",
    "",
    "0",
    " <3",
    "<div>",
    "</a>",
    "<!x",
    "<?x",
    "< a",
    "\\n<bash-input>ls</bash-input>",
    "<command-name>/x</command-name>",
    "<command-args",
    "<command-message>",
    "<ide_opened_file>",
    "<ide_selection>",
    "<pasted_content x=1>",
    "<pasted_content>",
    "<pasted_contents>",
    "\\u200b\\ufeff <task-notification>",
    "<task-notifications>",
    "<task-notification",
    "<task-notification-x>",
    "<system-reminder>x",
    "<system-reminder\\u0301>",
    "<system-reminder\\u00e9>",
    "<scheduled-task>",
    "<local-command-stdout>",
    "<local-command-stderr>",
    "<bash-stdout>",
    "<bash-stderr>",
    "<local-command-caveat>",
    "Another Claude session sent a message",
    " Another Claude session sent a message: x",
    "another Claude session sent a message",
    "[Cross-session x]",
    "[Cross-sessionx",
    "<teammate-message id=1>",
    "<cross-session-message>",
    "<agent-message_>",
    "Here is a note offered by a side agent: x",
    "[Request interrupted by user]",
    "x [Request interrupted",
    "\\u00ad<system-reminder>",
    "\\u0085<b>",
    "\\u00a0<b>",
    "\\ud834\\udd73<b>",
    "\\udb40\\udc41<i>",
    "\\ud82f\\udca0<i>",
    "\\u061c\\u06dd\\u070f\\u0890\\u08e2\\u180e<system-reminder>",
    "\u{e9}t\u{e9} <b>",
    "\u{a0}<b>",
    "\u{202a}<b>",
    "\\u0660<b>",
];

fn user_row(fields: &str, content: &str) -> Vec<u8> {
    format!("{{\"type\":\"user\"{fields},\"message\":{{\"content\":{content}}}}}").into_bytes()
}

/// A queued prompt's row: the row's own fields, the attachment's, the prompt.
fn queued_row(fields: &str, own: &str, prompt: &str) -> Vec<u8> {
    let a = format!("{{\"type\":\"queued_command\"{own},\"prompt\":{prompt}}}");
    format!("{{\"type\":\"attachment\"{fields},\"attachment\":{a}}}").into_bytes()
}

fn person_rows() -> Vec<Vec<u8>> {
    let (user, queued) = (user_row, queued_row);
    let mut rows: Vec<Vec<u8>> = Vec::new();
    let human = r#","origin":{"kind":"human"}"#;
    for t in PERSON_TEXTS {
        let item = format!("{{\"type\":\"text\",\"text\":\"{t}\"}}");
        let two = format!("[{{\"type\":\"text\",\"text\":\"a\"}},{item}]");
        let more = format!("[{item},{{\"type\":\"image\"}},7,{{\"type\":\"text\"}}]");
        for f in ["", human] {
            rows.push(user(f, &format!("\"{t}\"")));
            rows.push(user(f, &two));
            rows.push(user(f, &more));
            rows.push(queued(f, "", &format!("\"{t}\"")));
            rows.push(queued("", f, &format!("[{item}]")));
        }
    }
    let words = [
        "human", "composer", "bridge", "sdk", "typed", "queued", "peer", "system",
    ];
    let words = words.map(|w| format!("\"{w}\""));
    let odd = ODD.iter().map(|v| v.to_string()).chain(words);
    for m in odd.flat_map(|v| [format!("{{\"kind\":{v}}}"), v]) {
        for key in ["origin", "promptSource", "turnOrigin", "entrypoint"] {
            let f = format!(",\"{key}\":{m}");
            rows.push(user(&f, "\"hi\""));
            rows.push(user(&format!("{f}{human}"), "\"hi\""));
            rows.push(user(&format!("{f},\"entrypoint\":\"sdk-cli\""), "\"hi\""));
            rows.push(queued(&f, "", "\"hi\""));
            rows.push(queued("", &f, "\"hi\""));
            rows.push(queued(human, &f, "\"hi\""));
            rows.push(queued(&f, human, "\"hi\""));
            rows.push(queued(&f, ",\"entrypoint\":\"sdk-py\"", "\"hi\""));
        }
    }
    let flags = [
        "isMeta",
        "isCompactSummary",
        "isSidechain",
        "isVisibleInTranscriptOnly",
        "type",
        "message",
        "attachment",
    ];
    for v in ODD {
        for key in flags {
            let f = format!(",\"{key}\":{v}");
            rows.push(user(&f, "\"hi\""));
            rows.push(
                format!("{{\"type\":\"user\",\"message\":{{\"content\":\"hi\"}}{f}}}").into_bytes(),
            );
            rows.push(queued(&f, "", "\"hi\""));
            rows.push(queued("", &f, "\"hi\""));
        }
        rows.push(queued("", &format!(",\"commandMode\":{v}"), "\"hi\""));
        rows.push(user("", v));
        rows.push(queued("", "", v));
        rows.push(user("", &format!("[{{\"type\":\"text\",\"text\":{v}}}]")));
        rows.push(user("", &format!("[{v},{{\"type\":\"tool_result\"}}]")));
        rows.push(v.as_bytes().to_vec());
    }
    rows.push(queued(
        "",
        ",\"commandMode\":\"task-notification\"",
        "\"hi\"",
    ));
    // raw bytes: a text that is not UTF-8 reads as Latin-1, beside one that is
    let raw: [&[u8]; 5] = [
        b"\xe9 x",
        b"\xa0<b>",
        b"\x85<system-reminder>",
        b"\xad<system-reminder>",
        b"\xc3\xa9",
    ];
    for t in raw {
        rows.push(
            [
                b"{\"type\":\"user\",\"message\":{\"content\":\"",
                t,
                b"\"}}",
            ]
            .concat(),
        );
        let list = [
            &b"{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\""[..],
            t,
            b"\"},{\"type\":\"text\",\"text\":\"\\u2026\"}]}}",
        ];
        rows.push(list.concat());
    }
    rows
}

#[test]
fn person_input_matches_perl() {
    let d = Tmp::new("person");
    let rows = person_rows();
    let calls: Vec<Call> = rows.iter().map(|r| call("person_input", &[r])).collect();
    let n = same(&calls, &[], &d.0, &|| {});
    let yes = some(&n);
    assert!((300..n.len() - 300).contains(&yes), "{yes} of {}", n.len());
}

fn put(p: &Path, data: impl AsRef<[u8]>) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

/// The folder emptied, then these files in it.
fn fill(dir: &Path, files: &[(&str, &[u8])]) {
    let _ = std::fs::remove_dir_all(dir);
    for (name, data) in files {
        put(&dir.join(name), data);
    }
}

#[test]
fn dispatch_records_match_perl() {
    let d = Tmp::new("dispatch");
    let w = d.0.join("w");
    let files: &[(&str, &[u8])] = &[
        ("s/dispatch/0000000a.json", br#"{"nonce":"0000000a","ts":"2026-10-21T14:05:12+02:00","tags":["native"],"channel":"mod-hook"}"#),
        ("s/dispatch/0000000b.json", br#"{"nonce":"0000000b","ts":"2026-10-21T14:05:11.5Z","tags":["x","native"],"channel":"classic"}"#),
        ("s/dispatch/0000000c.json", br#"{"nonce":"\u00e9","ts":"2026-10-21T12:05:12Z","n":1.50}"#),
        ("s/dispatch/0000000d.json", b"{\"nonce\":\"0000000d\",\"ts\":7,\"s\":\"\xe9\"}"),
        ("s/dispatch/0000000e.json", b"[1]"),
        ("s/dispatch/0000000f.json", b"{\"nonce\":"),
        ("s/dispatch/00000010.json", br#"{"ts":"\u0662026-10-21T12:05:12Z"}"#),
        ("s/dispatch/00000011.json\n", br#"{"ts":"2020-01-01T00:00:00Z"}"#),
        ("s/dispatch/00000011.json", br#"{"ts":"2020-01-01T00:00:00Z","own":null}"#),
        ("s/dispatch/00000012.jsonx", b"{}"),
        ("s/dispatch/0000001G.json", b"{}"),
    ];
    let watch = w.to_str().unwrap();
    let mut calls = vec![
        call("dispatch_all", &[watch, "s"]),
        call("dispatch_all", &[watch, "none"]),
        (
            "dispatch_read",
            vec![None, Some(b"s".to_vec()), Some(b"0000000a".to_vec())],
        ),
        (
            "dispatch_read",
            vec![Some(watch.into()), Some(b"s".to_vec()), None],
        ),
    ];
    for n in [
        "0000000a",
        "0000000d",
        "0000000e",
        "0000000f",
        "0000000A",
        "../x",
        "",
        "0000000a\n",
        "00000011\n",
        "0000000z",
    ] {
        calls.push(call("dispatch_read", &[watch, "s", n]));
    }
    for v in ODD.iter().map(|v| v.to_string()).chain(
        [
            "native",
            "mod-hook",
            "mod-self",
            "mod-self\\n",
            "mod-hooks",
            "mod-",
            "classic",
        ]
        .map(|w| format!("\"{w}\"")),
    ) {
        for r in [
            format!("{{\"tags\":{v},\"channel\":{v}}}"),
            format!("{{\"tags\":[{v}]}}"),
        ] {
            calls.push(call("dispatch_is", &[r]));
        }
    }
    let n = same(&calls, &[], &d.0, &|| fill(&w, files));
    assert_eq!(some(&n[2..14]), 2, "{:?}", &n[2..14]);
}

#[test]
fn frontmatter_matches_perl() {
    let d = Tmp::new("front");
    let mut calls = Vec::new();
    let heads: &[&[u8]] = &[
        b"a: b\nc_1: d e",
        b"",
        b"a: ",
        b"a:b",
        b"a: b\n\n  \t\nb: \"q\\u00e9\"",
        b"a: [1,{\"x\":true}]\nb: {\"y\":null}",
        b"a: \"bad",
        b"a: [1",
        b"a-b: c",
        b" a: b",
        b"a: b\na: c\na: \"d\"",
        "a: \u{e9}\n\u{e9}: b".as_bytes(),
        "a: \u{e9}\n\u{3000}\nb: 1".as_bytes(),
        b"a: \xe9\n\xa0\nb: 1",
        b"a: \xe9\nb: x",
        b"a: \"\xe9\"",
        b"a: --- x\nb: 0",
        b"a: 1\r\nb: 2\r",
    ];
    for h in heads {
        for tail in [
            &b"\n---\nbody\n---\nmore"[..],
            b"\n---\n",
            b"\n---",
            b"\n---\n\xc3\xa9\n",
            b"\n---\n\xff",
        ] {
            for start in [&b"---\n"[..], b"--- \n", b"\n---\n"] {
                calls.push(call("fm_read", &[[start, h, tail].concat()]));
            }
        }
    }
    let values = [
        "\"plain\"",
        "\"\"",
        "null",
        "0",
        "\"0\"",
        "12",
        "-5",
        "1.5",
        "true",
        "false",
        "[]",
        "{}",
        "[1,\"a\"]",
        "{\"b\":1,\"a\":[null]}",
        "\"/a/b c.md\"",
        "\"~/x\"",
        "\"_x\"",
        "\".x\"",
        "\"-x\"",
        "\"a: b\"",
        "\"a:b\"",
        "\"a #b\"",
        "\"a \"",
        "\"a\\n\"",
        "\" a\"",
        "\"a\\tb\"",
        "\"a'b\"",
        "\"\\u00e9\"",
        "\"x\\u2014y\"",
        "\"a@b+c~d,(e)=f-g\"",
        "\"a\\\"b\"",
        "\"1e5\"",
        "\"\u{e9}\"",
        "\"a[1]\"",
    ];
    for v in values {
        calls.push(call("fm_write", &[format!("[\"k\",{v},\"next\",\"n\"]")]));
    }
    calls.push(call("fm_write", &[b"[\"k\",\"\xe9 bytes\"]"]));
    calls.push(call("fm_write", &["[]"]));
    let n = same(&calls, &[], &d.0, &|| {});
    let read = some(&n[..heads.len() * 15]);
    assert!((30..heads.len() * 10).contains(&read), "{read}");
}

/// One git call that must succeed.
fn git(dir: &Path, args: &[&str]) {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
}

#[test]
fn git_measure_matches_perl() {
    let d = Tmp::new("measure");
    let commit = |r: &Path, name: &str| {
        put(&r.join(name), name);
        git(r, &["add", "."]);
        git(
            r,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.com",
                "commit",
                "-qm",
                name,
            ],
        );
    };
    let up = d.0.join("up");
    std::fs::create_dir_all(&up).unwrap();
    git(&up, &["init", "-q", "-b", "main"]);
    let empty = d.0.join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    git(&empty, &["init", "-q", "-b", "start"]);
    commit(&up, "one");
    let clone = |name: &str| {
        let r = d.0.join(name);
        git(&d.0, &["clone", "-q", "up", name]);
        r
    };
    let far = clone("far");
    commit(&far, "two");
    commit(&far, "three");
    commit(&up, "four");
    git(&far, &["fetch", "-q"]);
    let gone = clone("gone");
    git(&gone, &["checkout", "-q", "-b", "b\u{e9}", "origin/main"]);
    git(&gone, &["branch", "-q", "-D", "main"]);
    git(&gone, &["update-ref", "-d", "refs/remotes/origin/main"]);
    let detached = clone("detached");
    git(&detached, &["checkout", "-q", "--detach"]);
    let many = clone("many \u{e9}");
    for i in 0..23 {
        put(&many.join(format!("f{i:02}")), "x");
    }
    put(&many.join("one"), "changed");
    let merging = clone("merging");
    put(&merging.join(".git/MERGE_HEAD"), "x");
    let rebasing = clone("rebasing");
    put(&rebasing.join(".git/rebase-apply/x"), "x");
    put(&rebasing.join(".git/MERGE_HEAD"), "x");
    std::fs::create_dir_all(many.join("sub/dir")).unwrap();
    let mut calls: Vec<Call> = Vec::new();
    for p in [
        "up",
        "empty",
        "far",
        "gone",
        "detached",
        "many \u{e9}",
        "many \u{e9}/sub/dir",
        "merging",
        "rebasing",
        ".",
        "none",
        "up/one",
    ] {
        calls.push(call(
            "git_measure",
            &[d.0.join(p).to_str().unwrap(), "60000"],
        ));
    }
    calls.push(("git_measure", vec![None, None]));
    // the time is up before the first call ends
    calls.push(call("git_measure", &[up.to_str().unwrap(), "-1"]));
    let n = same(&calls, &[], &d.0, &|| {});
    let hex = |s: &str| s.bytes().map(|b| format!("{b:02x}")).collect::<String>();
    assert!(
        n[2].contains("\"ahead\":\"n:2\"") && n[2].contains("\"behind\":\"n:1\""),
        "{}",
        n[2]
    );
    assert!(n[3].contains(&hex("gone")), "{}", n[3]);
    assert!(n[8].contains(&hex("rebase")), "{}", n[8]);
    assert!(n[13].contains(&hex("timeout")), "{}", n[13]);
}

#[test]
fn sidecar_newest_matches_perl() {
    let d = Tmp::new("sidecar");
    let sets: &[&[(&str, &[u8])]] = &[
        &[],
        &[
            ("bg/slot-1.json", b"{\"seq\":2,\"tasks\":[]}"),
            ("bg/slot-2.json", b"{\"seq\":10}"),
            ("bg/slot-3.json", b"{\"seq\":\"9\"}"),
        ],
        &[
            ("bg/slot-1.json", b"{\"a\":1}"),
            ("bg/slot-2.json", b"{\"a\":2}"),
            ("bg/slot-3.json", b"{\"seq\":-1}"),
        ],
        &[
            ("bg/slot-1.json", b"[]"),
            ("bg/slot-2.json", b"{"),
            ("bg/slot-x.json", b"{\"seq\":5}"),
            ("bg/slot-03.json", b"{\"seq\":null}"),
        ],
        &[
            ("bg/slot-1.json", b"{\"seq\":true}"),
            ("bg/slot-2.json", b"{\"seq\":\"2x\"}"),
            ("bg/slot-3.json\n", b"{\"seq\":3e0}"),
        ],
    ];
    let folder = |i: usize| d.0.join(format!("w{i}"));
    let calls: Vec<Call> = (0..sets.len())
        .map(|i| call("sidecar", &[folder(i).to_str().unwrap()]))
        .collect();
    let n = same(&calls, &[], &d.0, &|| {
        for (i, s) in sets.iter().enumerate() {
            fill(&folder(i), s);
        }
    });
    assert_eq!(some(&n), 4);
}

/// The calls of functions that need a run context: the plugin, the session, own arguments, the roots.
fn ctx_call(d: &Tmp, f: &'static str, own: &[Option<&[u8]>]) -> Call {
    let mut a: Vec<Option<Vec<u8>>> = vec![
        Some(repo().join("plugin").to_str().unwrap().into()),
        Some(b"before-sid".to_vec()),
    ];
    a.extend(own.iter().map(|o| o.map(<[u8]>::to_vec)));
    let at = |p: &str| Some(d.0.join(p).to_str().unwrap().as_bytes().to_vec());
    let word = |w: &str| Some(w.as_bytes().to_vec());
    a.extend([word("--"), word("root"), at("r"), word("log-dir"), at("w")]);
    (f, a)
}

const FIXED: &str = "4242:Tue Oct 20 14:05:12 2026";

fn fixed() -> Vec<(&'static str, OsString)> {
    vec![
        ("STORE_TEST_NOW", "2026-10-21T14:05:12.345+03:00".into()),
        ("STORE_TEST_CLAUDE_PID", FIXED.into()),
    ]
}

fn host() -> String {
    let o = Command::new("uname").arg("-n").output().unwrap();
    String::from_utf8(o.stdout).unwrap().trim_end().to_string()
}

#[test]
fn session_records_match_perl() {
    let d = Tmp::new("sessions");
    let host = host();
    let me = std::process::id();
    let rec = |sid: &str, more: &str| format!("{{\"session_id\":\"{sid}\"{more}}}").into_bytes();
    let own = format!(",\"host\":\"{host}\",\"pid\":{me}");
    let gone = format!(",\"host\":\"{host}\",\"pid\":99999999");
    let start = |l: &str| format!(",\"host\":\"{host}\",\"pid\":4242,\"pid_lstart\":\"{l}\"");
    let ts = |t: &str| format!(",\"ts\":\"{t}\"");
    // per session: the names after <sid8> decide; two sessions share eight characters
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut add = |name: &str, data: Vec<u8>| files.push((format!("by-pid/{name}"), data));
    add(
        "1-10.live-aaaaaaaa.json",
        rec(
            "aaaaaaaa-1",
            &(own.clone() + &ts("2026-10-21T14:05:12.500Z")),
        ),
    );
    add(
        "2-10.live-aaaaaaaa.json",
        rec("aaaaaaaa-1", &(gone.clone() + &ts("2026-10-21T14:05:12Z"))),
    );
    add("2-10.ended-aaaaaaaa.json", rec("aaaaaaaa-1", ""));
    add(
        "3-10.live-aaaaaaaa.json",
        rec("aaaaaaaa-2", &(gone.clone() + &ts("2026-10-21T14:05:13Z"))),
    );
    add("4-10.live-aaaaaaaa.json", b"{\"session_id\"".to_vec());
    add("5-10.live-aaaaaaaa.jsonl", rec("aaaaaaaa-1", ""));
    add("6.live-aaaaaaaa.json", rec("aaaaaaaa-1", ""));
    add(
        "7-10.live-bbbbbbbb.json",
        rec(
            "bbbbbbbb-1",
            &(gone.clone() + &ts("2026-10-21T14:05:12.250Z")),
        ),
    );
    add(
        "7-11.live-bbbbbbbb.json",
        rec(
            "bbbbbbbb-1",
            &(gone.clone() + &ts("2026-10-21T14:05:12.250Z") + ",\"second\":1"),
        ),
    );
    add(
        "8-10.live-cccccccc.json",
        rec("cccccccc-1", &(gone.clone() + &ts("2026-10-21T14:05:12Z"))),
    );
    add(
        "8-11.live-cccccccc.json",
        rec(
            "cccccccc-1",
            &(gone.clone() + &ts("2026-10-21T14:05:12.750Z")),
        ),
    );
    add(
        "9-10.live-dddddddd.json",
        rec(
            "dddddddd-1",
            ",\"host\":\"elsewhere\",\"pid\":99999999,\"ts\":\"never\"",
        ),
    );
    add("10-10.ended-eeeeeeee.json", rec("eeeeeeee-1", ""));
    add(
        "11-10.live-short.json",
        rec("short", &(ts("2026-10-21 14:05:12.5"))),
    );
    add(
        "12-10.live-ffffffff.json",
        rec(
            "ffffffff-1",
            &(start("Tue Oct 20 14:05:12 2026") + &ts("2026-10-21T14:05:12")),
        ),
    );
    add(
        "13-10.live-gggggggg.json",
        rec(
            "gggggggg-1",
            &(start("Mon Oct 19 14:05:12 2026") + ",\"ts\":1792580712"),
        ),
    );
    let mut calls = Vec::new();
    let sids = [
        "aaaaaaaa-1",
        "aaaaaaaa-2",
        "bbbbbbbb-1",
        "cccccccc-1",
        "dddddddd-1",
        "eeeeeeee-1",
        "short",
        "ffffffff-1",
        "gggggggg-1",
        "none",
        "aaaaaaaa",
        "",
    ];
    for s in sids {
        for f in ["records_for", "own_start", "ended", "lineage"] {
            calls.push(ctx_call(&d, f, &[Some(s.as_bytes())]));
        }
    }
    calls.push(ctx_call(&d, "session_key", &[]));
    let other = Some(&b"other-sid"[..]);
    for by in [None, Some(&b"finisher"[..])] {
        for c in [
            None,
            Some(&b"{\"pid\":77,\"lstart\":\"Tue Oct 20 14:05:12 2026\"}"[..]),
            Some(b"{\"pid\":\"78\"}"),
            Some(b"{\"pid\":null,\"lstart\":\"x\"}"),
        ] {
            calls.push(ctx_call(&d, "as_session", &[other, by, c]));
        }
    }
    for h in [&host, "elsewhere", ""] {
        for p in [
            "1",
            "99999999",
            "0",
            "\"1\"",
            "\"x\"",
            "null",
            "4242",
            "5000000000",
            "-1",
            &me.to_string(),
        ] {
            for l in [
                "null",
                "\"Tue Oct 20 14:05:12 2026\"",
                "\"\"",
                "\"Mon Oct 19 14:05:12 2026\"",
            ] {
                calls.push(call(
                    "record_live",
                    &[format!(
                        "{{\"host\":\"{h}\",\"pid\":{p},\"pid_lstart\":{l}}}"
                    )],
                ));
            }
        }
    }
    calls.push(call("record_live", &["{\"pid\":99999999}"]));
    let sessions = d.0.join("r/.sessions");
    let n = same(&calls, &fixed(), &d.0, &|| {
        let _ = std::fs::remove_dir_all(d.0.join("w"));
        let _ = std::fs::remove_dir_all(&sessions);
        for (name, data) in &files {
            put(&sessions.join(name), data);
        }
        put(
            &sessions.join("aaaaaaaa-1.lineage.json"),
            "{\"previous_session_id\":\"p\",\"lineage_reason\":\"fork\"}",
        );
        put(&sessions.join("bbbbbbbb-1.lineage.json"), "[]");
        put(&sessions.join("cccccccc-1.lineage.json"), "{");
    });
    let fin = "finisher"
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert!(n.iter().any(|a| a.contains(&fin)));
}

#[test]
fn first_row_matches_perl() {
    let d = Tmp::new("first");
    let row = |ev: &str, ts: &str| format!("{{\"ev\":\"{ev}\",\"ts\":\"{ts}\"}}\n");
    let own = |n: usize| row("sweep", "2026-10-21T10:00:00Z").repeat(n);
    let streams = [
        (
            "a",
            row("x", "2026-10-21T14:00:00Z") + &row("x", "2026-10-21T13:00:00Z"),
        ),
        ("b", own(3) + &row("x", "2026-10-21T13:30:00Z")),
        ("own", own(3) + &row("stop_timing", "2026-10-21T09:00:00Z")),
        ("late", own(64) + &row("x", "2026-10-21T08:00:00Z")),
        ("last", own(63) + &row("x", "2026-10-21T08:00:00Z")),
        (
            "bad",
            "{\n\n[]\n{\"ts\":[]}\n{\"ts\":true}\n{\"ts\":\"x\"}\r\n".to_string()
                + row("x", "2026-10-21T13:10:00Z").trim_end()
                + "\r\r\n",
        ),
        (
            "noev",
            "{\"ev\":[],\"ts\":\"2026-10-21T13:20:00.5Z\"}".into(),
        ),
        ("empty", String::new()),
        (
            "alive1/classic-alive.json",
            "{\"ts\":\"2026-10-21T07:00:00Z\"}".into(),
        ),
        (
            "alive1/mod-alive.json",
            "{\"ts\":\"2026-10-21T06:00:00Z\"}".into(),
        ),
        ("alive2/mod-alive.json", "{\"ts\":[]}".into()),
    ];
    for (n, t) in &streams {
        put(&d.0.join(n), t);
    }
    std::os::unix::fs::symlink("a", d.0.join("link")).unwrap();
    let names = [
        "a", "b", "own", "late", "last", "bad", "noev", "empty", "link", "none", "alive1",
    ];
    let at = |n: &str| Some(d.0.join(n).to_str().unwrap().as_bytes().to_vec());
    let mut calls: Vec<Call> = Vec::new();
    for dir in [None, at("alive1"), at("alive2"), at("none")] {
        for n in names {
            calls.push(("first_row", vec![dir.clone(), at(n)]));
            calls.push(("first_row", vec![dir.clone(), at(n), at("own")]));
            calls.push(("first_row", vec![dir.clone(), None, at("a"), at(n)]));
        }
        calls.push(("first_row", vec![dir]));
    }
    let n = same(&calls, &[], &d.0, &|| {});
    assert!(
        some(&n) > 90 && some(&n) < n.len(),
        "{} of {}",
        some(&n),
        n.len()
    );
}

/// The lock's two closures get one run context: the `lock_stale` row stands before the body's.
#[test]
fn with_lock_matches_perl() {
    let d = Tmp::new("lock");
    let l = d.0.join("w/before-sid/x.lock");
    let l = l.to_str().unwrap().as_bytes();
    let live = format!(
        "{{\"host\":\"{}\",\"pid\":{},\"pid_lstart\":null}}\n",
        host(),
        std::process::id()
    );
    let dead = format!(
        "{{\"host\":\"{}\",\"pid\":99999999,\"pid_lstart\":null}}\n",
        host()
    );
    let bad = d.0.join("w/file/x.lock");
    let bad = bad.to_str().unwrap().as_bytes();
    let calls = [
        ctx_call(&d, "with_lock", &[Some(l), None]),
        ctx_call(&d, "with_lock", &[Some(l), Some(dead.as_bytes())]),
        ctx_call(&d, "with_lock", &[Some(l), Some(b"junk")]),
        ctx_call(&d, "with_lock", &[Some(l), Some(live.as_bytes())]),
        ctx_call(&d, "with_lock", &[Some(bad), None]),
    ];
    let n = same(&calls, &fixed(), &d.0, &|| {
        fill(&d.0.join("w"), &[("before-sid/y", b""), ("file", b"")]);
    });
    let stale = "lock_stale"
        .bytes()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    assert!(!n[0].contains(&stale) && n[1].contains(&stale), "{}", n[1]);
}
