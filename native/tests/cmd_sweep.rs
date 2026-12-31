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
                  userre.pm secrets.pm rc.pm bucket.pm args.pm transcript.pm);
umask 077;
$testgate::IN_PROCESS = 1;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical;
sub enc { my ($v) = @_; my $c = utf8::is_utf8($v) ? 'c' : 'b'; utf8::encode($v) if $c eq 'c'; return "$c:" . unpack('H*', $v) }
sub tv {
    return undef unless defined $_[0];
    my $r = ref $_[0];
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
my %F = (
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
