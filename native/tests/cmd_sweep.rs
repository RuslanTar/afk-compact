//! Part B's shared functions and `sweep` against their Perl twins. The functions: the same calls go to
//! `store __test corelib` (src/corelib/testbase.rs) and to plugin/helper/lib (the REF script below)
//! under one environment, over the same files, and every answer must be the same, a string's kind
//! (bytes or characters) included. `sweep`: whole calls through each helper's main on a test stage (a
//! plugin copy with the marker), then the exit code, stdout, stderr and every file left with its mode.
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
                  userre.pm secrets.pm rc.pm bucket.pm args.pm transcript.pm dispatch.pm nonce.pm frontmatter.pm sidecar.pm sessions.pm
                  copies.pm skills/util.pm skills/ctx.pm skills/jobs.pm skills/approvals.pm);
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
    read_tail => sub { util::read_tail(@_) },
    copy_file => sub { my $n = util::copy_file($_[0], $_[1], excl => $_[2], mode => 0640); [$n, util::read_file($_[1])] },
    last_prompt => sub { flat(transcript::last_prompt_epoch($_[0])) },
    subagents => sub { [map { [$_->{path}, $_->{agent_id}] } @{ transcript::subagent_files(@_) }] },
    temp_paths => sub { transcript::temp_paths(@_) },
    abs_path => sub { skills::util::abs_path(util::text($_[0])) },
    transcript_path => sub {
        my ($sid, $roots, @cwds) = @_;
        my @r = split /\n/, $roots // '';
        skills::approvals::transcript_path(defined $roots ? { root => $r[0], legacy => $r[1] } : undef, $sid, @cwds);
    },
    records => sub {
        my $l = skills::ctx::records({ root => $_[0] }, $_[1]);
        my $f = [map { [enc($_->{pid}), enc($_->{epoch}), enc($_->{state}), enc($_->{sid8}), enc(util::fsb($_->{path})), flat_of($_->{data})] } @$l];
        return bless \$f, 'RAW';
    },
    find_copy => sub { copies::find(@_) },
    name_gate => sub { my $p = util::text($_[0]); [secrets::never_copy($p), secrets::is_log_or_json($p)] },
    num_clamped => sub {
        my ($root, $k, $v) = @_;
        ctx::init("$root/helper");
        (my $f = $k) =~ tr/_/-/;
        my ($n, $c) = settings::num_clamped($k, settings::resolve(settings::flags_from({ $f => $v })));
        return defined $n ? flat([$n]) && bless(\[enc("$n"), "n:$c"], 'RAW') : undef;
    },
    scan_lines => sub {
        my ($t) = run_ctx(\@_);
        [map { ["$_->{rule}", 0 + $_->{count}, $_->{lines} ? [map { 0 + $_ } @{ $_->{lines} }] : undef] } @{ secrets::scan(util::text($t), lines => 1) }];
    },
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

#[test]
fn file_ends_and_copies_match_perl() {
    let d = Tmp::new("tail");
    let at = |n: &str| d.0.join(n).to_str().unwrap().to_string();
    let mut calls = Vec::new();
    for n in ["0", "1", "3", "4", "5", "9", "10", "100"] {
        for f in ["lines", "one", "empty", "none", "."] {
            calls.push(call("read_tail", &[at(f), n.into()]));
        }
    }
    for (from, to, excl) in [
        ("lines", "new/a/copy", "1"),
        ("lines", "new/a/copy", "1"),
        ("empty", "new/a/copy", "0"),
        ("one", "new/a/copy", "0"),
        ("none", "new/b/copy", "1"),
        (".", "new/dir", "1"),
        ("lines", "lines/x/y", "1"),
        ("lines", "new", "0"),
    ] {
        calls.push(call("copy_file", &[at(from), at(to), excl.into()]));
    }
    same(&calls, &[], &d.0, &|| {
        let _ = std::fs::remove_dir_all(d.0.join("new"));
        put(&d.0.join("lines"), "ab\ncd\n\nef");
        put(&d.0.join("one"), "abcdef");
        put(&d.0.join("empty"), "");
    });
}

#[test]
fn transcript_ends_match_perl() {
    let d = Tmp::new("transcript");
    let ts = |n: u32| format!("\"timestamp\":\"2026-10-21T14:05:{n:02}Z\"");
    let mut rows = vec![user_row(&format!(",{}", ts(10)), "\"hi\"")];
    for (i, k) in ["isMeta", "isCompactSummary", "isSidechain", "x"]
        .iter()
        .enumerate()
    {
        for v in ODD {
            rows.push(user_row(
                &format!(",\"{k}\":{v},{}", ts(20 + i as u32)),
                "\"hi\"",
            ));
        }
    }
    rows.push(user_row(
        &format!(",{}", ts(40)),
        "[{\"type\":\"tool_result\"}]",
    ));
    rows.push(user_row(
        &format!(",{}", ts(41)),
        "[{\"type\":\"text\"}, 3]",
    ));
    rows.push(user_row(",\"timestamp\":7", "\"hi\""));
    rows.push(b"{\"type\":\"user\"".to_vec());
    rows.push(b"[\"user\"]".to_vec());
    let mut calls: Vec<Call> = vec![("last_prompt", vec![None]), call("last_prompt", &["/none"])];
    for (i, _) in rows.iter().enumerate() {
        calls.push(call("last_prompt", &[format!("p{i}")]));
    }
    for (path, sid) in [
        ("s.jsonl", "id"),
        ("t.jsonl", "id"),
        ("u.jsonl", "none"),
        ("s", "id"),
        ("", "id"),
        ("e.jsonl", "id"),
    ] {
        calls.push(call("subagents", &[d.0.join(path).to_str().unwrap(), sid]));
        calls.push(("subagents", vec![Some(path.into()), None]));
    }
    calls.push(("subagents", vec![None, None]));
    let n = same(&calls, &[], &d.0, &|| {
        for i in 0..rows.len() {
            put(&d.0.join(format!("p{i}")), rows[..=i].join(&b"\n"[..]));
        }
        for f in [
            "s/subagents/agent-a1.jsonl",
            "s/subagents/agent-B_-2.jsonl",
            "s/subagents/agent-.jsonl",
            "s/subagents/agent-x.json",
            "s/subagents/agent-x y.jsonl",
            "s/subagents/agent-n.jsonl\n",
            "id/subagents/agent-id.jsonl",
            "e/subagents/x",
        ] {
            put(&d.0.join(f), "");
        }
    });
    assert!(some(&n) > rows.len(), "{}", some(&n));
}

#[test]
fn cited_temp_paths_match_perl() {
    let d = Tmp::new("cited");
    let long = "a".repeat(5000);
    let mut texts: Vec<Vec<u8>> = [
        "see /tmp/a/b.txt, and \"/private/tmp/x\" (/var/folders/zz/T/y).",
        "/tmp/ /tmp",
        "x/tmp/a:/tmp/b",
        "/scratch/u/tasks/b1.output/scratch/u/tasks/b2.output",
        "/a/tasks/x.output.output)",
        "/a/tasks/.output /b/tasks/a.outputs/tasks/",
        "/a/tasks/x.output,/tmp/z",
        "/a/tasks/x.output/tmp/z /a/tasks/x.outputq/tasks/y.output",
        "q/tasks/a/tasks/b.output//tmp/c",
        "/private/private/tmp/a",
        "/private/var/folders/a/tmp/b",
        "t'/tmp/a'b|/tmp/c;/tmp/d&/tmp/e`/tmp/f`<\\/tmp/g>",
        "/tmp/a),.:",
        "/tmp/),.",
        "/tmp/a /tmp/a",
        "/scratch dir/x/y /scratch dir//z.",
        "/scratch dir/",
        "/scratch dir//scratch dir/x",
        "\\n/tmp/a\\n",
        "/tmp/a\u{a0}b /tmp/\u{e9}",
        "C:/tasks/x.output",
        "/tasks/x.output",
        "/tasks//tasks/x.output/tasks/",
        "./tasks/a-b_c.d.output.x",
    ]
    .iter()
    .map(|t| t.as_bytes().to_vec())
    .collect();
    texts.push(b"/tmp/\xa0\x85x /tmp/\x0b/tmp/\x1c".to_vec());
    texts.push(format!("{long}/tasks/{long}.output{long} {long}/tmp/{long}").into_bytes());
    texts.push(texts.join(&b" "[..]));
    texts.push(texts.concat());
    for dir in ["AT-E-02", "AT-E-08", "AT-ST-13-agent-output", "RRP-07"] {
        let case = repo().join("tests/helper/cases").join(dir);
        for f in std::fs::read_dir(&case)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().is_file())
        {
            texts.push(std::fs::read(f.path()).unwrap());
        }
    }
    let mut calls = vec![
        ("temp_paths", vec![None, None]),
        call("temp_paths", &["none", "/x"]),
    ];
    for i in 0..texts.len() {
        for t in [
            "/scratch dir",
            "/scratch dir///",
            "/",
            "//",
            "",
            "scratch",
            "/tmp",
        ] {
            calls.push(call("temp_paths", &[format!("t{i}"), t.into()]));
        }
        calls.push(("temp_paths", vec![Some(format!("t{i}").into()), None]));
    }
    same(&calls, &[], &d.0, &|| {
        for (i, t) in texts.iter().enumerate() {
            put(&d.0.join(format!("t{i}")), t);
        }
    });
}

#[test]
fn a_sessions_transcript_is_found_as_perl_finds_it() {
    let d = Tmp::new("path");
    let at = |n: &str| d.0.join(n).to_str().unwrap().to_string();
    let slug = |p: &str, per: usize| -> String {
        p.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c.to_string()
                } else {
                    "-".repeat(if c.is_ascii() { 1 } else { per })
                }
            })
            .collect()
    };
    let (work, uni) = (at("work"), at("w\u{e9}"));
    let mut calls = Vec::new();
    let sids = [
        "session-1",
        "session-2",
        "session-3",
        "session-4",
        "session-5",
        "session-6",
        "short",
        "session/1",
        "",
    ];
    let roots = format!("{}\n{}", at("r"), at("old"));
    for s in sids {
        for cwd in [
            &work,
            &at("link"),
            &uni,
            &at("none"),
            &"work".to_string(),
            &String::new(),
        ] {
            calls.push(call("transcript_path", &[s, roots.as_str(), cwd.as_str()]));
        }
        calls.push(call("transcript_path", &[s, roots.as_str()]));
        calls.push(call(
            "transcript_path",
            &[s, roots.as_str(), "/none", work.as_str()],
        ));
        calls.push((
            "transcript_path",
            vec![Some(s.into()), None, Some("/none".into())],
        ));
    }
    let paths = [
        "",
        "~",
        "~/x",
        "~x",
        "/",
        "/.",
        "work",
        "work/",
        "none",
        "none/",
        "none/x",
        "link",
        "link/",
        "link/..",
        "link/../none",
        "./work/../work",
        "dead",
        "dead/",
        "loop",
        "work/f",
        "work/f/",
        "work/f/x",
        "w\u{e9}",
        "w\u{e9}/none\u{e9}",
        "//",
        "up",
        "up/f",
    ];
    for p in paths {
        calls.push(call("abs_path", &[p]));
        calls.push(call("abs_path", &[at(p)]));
    }
    for (r, s) in [
        ("r", None),
        ("r", Some("session0")),
        ("old", None),
        ("none", None),
    ] {
        calls.push(("records", vec![Some(at(r).into()), s.map(|s| s.into())]));
    }
    let env = [("CLAUDE_CONFIG_DIR", OsString::from(at("cfg\u{e9}")))];
    let tree = || {
        for t in ["r", "old", "work", "cfg\u{e9}", "home"] {
            let _ = std::fs::remove_dir_all(d.0.join(t));
        }
        for l in ["link", "dead", "loop", "up"] {
            let _ = std::fs::remove_file(d.0.join(l));
        }
        put(&d.0.join("work/f"), "");
        put(&d.0.join("w\u{e9}/f"), "");
        for (l, to) in [
            ("link", "work"),
            ("dead", "gone"),
            ("loop", "loop"),
            ("up", "link/../work"),
        ] {
            std::os::unix::fs::symlink(to, d.0.join(l)).unwrap();
        }
        for cfg in ["cfg\u{e9}", "home/.claude"] {
            let p = d.0.join(cfg).join("projects");
            put(&p.join(slug(&work, 1)).join("session-1.jsonl"), "");
            put(&p.join(slug(&uni, 1)).join("session-2.jsonl"), "");
            put(&p.join(slug(&uni, 2)).join("session-3.jsonl"), "");
            put(&p.join("-by-record").join("session-4.jsonl"), "");
            put(&p.join("-by-record").join("session-5.jsonl"), "");
            std::fs::create_dir_all(p.join(slug(&work, 1)).join("session-6.jsonl")).unwrap();
        }
        let rec = |s: &str, cwd: &str| format!("{{\"session_id\":\"{s}\",\"cwd\":{cwd}}}");
        put(
            &d.0.join("r/.sessions/by-pid/1-2.live-session0.json"),
            rec("session-4", "\"/zz\""),
        );
        put(
            &d.0.join("r/.sessions/by-pid/1-3.ended-session0.json"),
            rec("session-4", "\"/by/record\""),
        );
        put(
            &d.0.join("r/.sessions/by-pid/1-4.live-Session0.json"),
            rec("session-4", "null"),
        );
        put(&d.0.join("r/.sessions/by-pid/1-5.live-session0.json"), "[]");
        put(
            &d.0.join("old/.sessions/by-pid/1-2.live-session0.json"),
            rec("session-5", "\"/by/record\""),
        );
        put(
            &d.0.join("old/.sessions/by-pid/1-6.live-session0.json"),
            rec("session-5", "\"/by/record\""),
        );
    };
    let n = same(&calls, &env, &d.0, &tree);
    assert!(
        some(&n[..sids.len() * 9]) > 20,
        "{}",
        some(&n[..sids.len() * 9])
    );
    same(&calls, &[], &d.0, &tree);
}

#[test]
fn small_readers_match_perl() {
    let d = Tmp::new("small");
    let plugin = repo().join("plugin").to_str().unwrap().to_string();
    let b = d.0.join("b");
    let mut calls = Vec::new();
    for id in ["abcdef", "bcdef", "0a.b", "000000", ""] {
        calls.push(call("find_copy", &[b.to_str().unwrap(), id]));
    }
    calls.push(call("find_copy", &["/none", "abcdef"]));
    for (k, vs) in [
        (
            "evidence_total_max_mb",
            &[
                "", "5", "10", "10.5", "500", "501", "x", "0x20", " 7 ", "-1", "1e2",
            ][..],
        ),
        ("evidence_quota_mb", &["", "0", "-3", "1.5"]),
        (
            "handoff_turn_max_tokens",
            &["", "0.5", "-0.5", "100000.9", "1e9", "abc"],
        ),
        (
            "max_auto_continues_per_hour",
            &["0.5", "3.9", "-0.5", "1000"],
        ),
        ("idle_handoff_min_tokens", &["1.5", "200000.5"]),
        ("handoff_reuse_window_min", &["0.5", "61"]),
    ] {
        for v in vs {
            calls.push(call("num_clamped", &[plugin.as_str(), k, v]));
        }
    }
    let cfg = d.0.join("cfg");
    let cfg = cfg.to_str().unwrap();
    for p in [
        "/x/a.jsonl",
        "/x/.claude/projects/p/a.jsonl",
        "/x/.claude/projects/a.JSONL",
        "/x/.claude/projects/a.json",
        "/x/.claude/project/a.jsonl",
        "cfg/projects/a.jsonl",
        "CFG/projects/a.jsonl",
        "CFG/project/a.jsonl",
        "CFG/projects/\u{e9}.jsonl",
        "/x/environ",
        "/x/ENV.txt",
        "/x/env.dump/",
        "/x/env.log",
        "/x/environ\n",
        "/x/a.log",
        "/x/a.OUTPUT",
        "/x/a.log\n",
        "/x/a.logs",
        "/x/log",
        "/x/\u{e9}.j\u{17f}on",
        "/x/.claude/projects/\u{e9}.j\u{17f}onl",
        "hidden.txt",
        "",
    ] {
        calls.push(call("name_gate", &[p.replace("CFG", cfg)]));
    }
    let key = |v: &str| format!("pass{}={v}", "word");
    let texts = [
        "a\nb".to_string(),
        format!(
            "{}\nx\n{}\n{} {}\n",
            key("hunter2hunter2"),
            key("abcdefgh1234"),
            key("zzzzzz9999"),
            key("yyyyyy8888")
        ),
        format!("\u{e9}\n\n{}", key("\u{e9}abcdefgh1234")),
    ];
    for t in &texts {
        calls.push(ctx_call(&d, "scan_lines", &[Some(t.as_bytes())]));
    }
    let env = [("CLAUDE_CONFIG_DIR", OsString::from(format!("{cfg}/")))];
    let n = same(&calls, &env, &d.0, &|| {
        for f in [
            "compact/x_c1-ABCDEF.md",
            "compact/xabcdef.md",
            "compact/subagents/x-abcdef.md",
            "compact/subagents/y-abcdef.md",
            "compact/unattributed/z_bcdef.md",
            "compact/unattributed/z_0aXb.md",
        ] {
            put(&b.join(f), "");
        }
        put(&d.0.join("cfg/projects/p/s.jsonl"), "");
        let _ = std::fs::remove_file(d.0.join("hidden.txt"));
        std::os::unix::fs::symlink("cfg/projects/p/s.jsonl", d.0.join("hidden.txt")).unwrap();
    });
    assert!(some(&n[..6]) == 2, "{:?}", &n[..6]);
    assert!(
        n.iter().any(|a| a.contains("[\"n:1\",\"n:3\",\"n:4\"]")),
        "{:?}",
        n.last()
    );
}

// ------------------------------------------------------------------ the command

const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
const NONCE: &str = "abcdef12";

/// Files, links and calls; `@` in a file's text, a link's target, a word or a variable is the world's
/// folder.
#[derive(Clone, Default)]
struct Case {
    name: &'static str,
    files: Vec<(String, Vec<u8>)>,
    links: Vec<(&'static str, &'static str)>,
    env: Vec<(&'static str, &'static str)>,
    steps: Vec<Vec<String>>,
}

/// Exit code, stdout, stderr, then every file: its path, mode and bytes.
type Ran = (i32, Vec<u8>, Vec<u8>, Vec<(PathBuf, u32, Vec<u8>)>);

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy_tree(&p, &q);
        } else {
            std::fs::copy(&p, &q).unwrap();
        }
    }
}

fn walk(d: &Path, out: &mut Vec<(PathBuf, u32, Vec<u8>)>) {
    use std::os::unix::fs::MetadataExt;
    let mut l: Vec<PathBuf> = std::fs::read_dir(d)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    l.sort();
    for p in l {
        let m = std::fs::symlink_metadata(&p).unwrap();
        let data = if m.is_file() {
            unclocked(&std::fs::read(&p).unwrap())
        } else {
            Vec::new()
        };
        out.push((p.clone(), m.mode() & 0o7777, data));
        if m.is_dir() {
            walk(&p, out);
        }
    }
}

/// The row's `"ms":<digits>`, which the clock decides, as `"ms":0`.
fn unclocked(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut rest = b;
    while let Some(i) = rest.windows(5).position(|w| w == b"\"ms\":") {
        out.extend_from_slice(&rest[..i + 5]);
        out.push(b'0');
        rest = &rest[i + 5..];
        rest = &rest[rest.iter().take_while(|c| c.is_ascii_digit()).count()..];
    }
    [out, rest.to_vec()].concat()
}

/// A world: `stage` is the plugin; `home`, `w` (the handoff root), `ev` (the disposable root) and `src`
/// are made anew before each side.
struct World(Tmp);

impl World {
    fn new(tag: &str) -> World {
        let w = World(Tmp::new(tag));
        copy_tree(&repo().join("plugin"), &w.0.0.join("stage"));
        for mark in [".store-test-stage", ".test-consent-home"] {
            put(&w.0.0.join("stage").join(mark), "");
        }
        w
    }

    fn dir(&self) -> &str {
        self.0.0.to_str().unwrap()
    }

    fn brand(&self) -> String {
        let m = std::fs::read_to_string(self.0.0.join("stage/.claude-plugin/plugin.json")).unwrap();
        let rest = &m[m.find("\"name\"").unwrap() + 6..];
        rest.split('"').nth(1).unwrap().to_string()
    }

    /// The settings file with these options.
    fn settings(&self, options: &str) -> (String, Vec<u8>) {
        let text = format!(
            "{{\"pluginConfigs\":{{\"{}@m\":{{\"options\":{options}}}}}}}",
            self.brand()
        );
        ("home/.claude/settings.json".into(), text.into_bytes())
    }

    fn run(&self, native: bool, c: &Case) -> Vec<Ran> {
        let d = &self.0.0;
        let here = |t: &str| t.replace('@', self.dir());
        for x in ["home", "w", "ev", "src"] {
            let _ = std::fs::remove_dir_all(d.join(x));
        }
        std::fs::create_dir_all(d.join("home")).unwrap();
        for (p, data) in &c.files {
            put(&d.join(p), replace_at(data, self.dir().as_bytes()));
            let f = std::fs::File::options()
                .write(true)
                .open(d.join(p))
                .unwrap();
            f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_792_000_000))
                .unwrap();
        }
        for (p, to) in &c.links {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(here(to), d.join(p)).unwrap();
        }
        let one = |words: &Vec<String>| {
            let mut cmd = if native {
                Command::new(env!("CARGO_BIN_EXE_store"))
            } else {
                let mut p = Command::new("perl");
                p.arg(d.join("stage/helper/main.pl"));
                p
            };
            cmd.args(words.iter().map(|w| here(w)))
                .env_clear()
                .env("PATH", "/usr/bin:/bin")
                .env("HOME", d.join("home"))
                .env("TZ", "Europe/Berlin")
                .env("STORE_PLUGIN_ROOT", d.join("stage"))
                .env("STORE_TEST_MODE", "1")
                .envs(fixed())
                // no case but the deadline's own depends on how busy the host is
                .env("STORE_TEST_SWEEP_BUDGET_MS", "3600000")
                // with STORE_HELPER=perl a hand-over to Perl is refused, so it shows as a difference
                .envs(native.then_some(("STORE_HELPER", "perl")))
                .envs(c.env.iter().map(|(k, v)| (k, here(v))))
                .current_dir(d)
                .stdin(Stdio::null());
            let o = cmd.output().unwrap();
            let mut files = Vec::new();
            for x in ["home", "w", "ev", "src"] {
                walk(&d.join(x), &mut files);
            }
            (o.status.code().unwrap_or(-1), o.stdout, o.stderr, files)
        };
        c.steps.iter().map(one).collect()
    }

    /// Every case must be the same on both sides; the Perl side's answers.
    fn same(&self, cases: &[Case]) -> Vec<Vec<Ran>> {
        let mut bad = Vec::new();
        let mut out = Vec::new();
        for c in cases {
            let (p, n) = (self.run(false, c), self.run(true, c));
            let first = (0..p.len()).find(|&i| p[i] != n[i]);
            bad.extend(first.map(|i| format!("{} step {i}: {}", c.name, unlike(&n[i], &p[i]))));
            out.push(p);
        }
        assert!(
            bad.is_empty(),
            "{} of {} cases differ\n{}",
            bad.len(),
            cases.len(),
            bad.join("\n")
        );
        out
    }
}

fn replace_at(data: &[u8], dir: &[u8]) -> Vec<u8> {
    let parts: Vec<&[u8]> = data.split(|&c| c == b'@').collect();
    parts.join(dir)
}

fn unlike(n: &Ran, p: &Ran) -> String {
    let show = |r: &Ran| format!("{} {}\n    {}", r.0, r.1.escape_ascii(), r.2.escape_ascii());
    if (n.0, &n.1, &n.2) != (p.0, &p.1, &p.2) {
        return format!("\n  native {}\n  perl   {}", show(n), show(p));
    }
    let only = |a: &Ran, b: &Ran| -> Vec<String> {
        let new = a.3.iter().filter(|f| !b.3.contains(f));
        new.take(3)
            .map(|(p, m, d)| {
                let d = d.escape_ascii().to_string();
                format!(
                    "{} {m:o} {}",
                    p.display(),
                    d.chars().take(1500).collect::<String>()
                )
            })
            .collect()
    };
    format!("\n  native {:#?}\n  perl   {:#?}", only(n, p), only(p, n))
}

/// `sweep` for this nonce, and more words.
fn sweep(nonce: &str, more: &[&str]) -> Vec<String> {
    let mut a = vec![
        "sweep",
        "--sid",
        SID,
        "--nonce",
        nonce,
        "--root",
        "@/w",
        "--disposable-root",
        "@/ev",
    ];
    a.extend(more);
    a.into_iter().map(String::from).collect()
}

fn watch(name: &str) -> String {
    format!("w/.watch/{SID}/{name}")
}

/// The mod's list of temp paths, one row each.
fn cited(paths: &[&str]) -> (String, Vec<u8>) {
    let rows: String = paths
        .iter()
        .map(|p| format!("{{\"paths\":[\"{p}\"]}}\n"))
        .collect();
    (watch("paths.jsonl"), rows.into_bytes())
}

/// A key's form that holds no secret in this file.
fn hard() -> String {
    format!("AKIA{}", "ABCDEFGHIJKLMNOP")
}

fn warn() -> String {
    format!("pass{}=hunter2hunter2", "word")
}

fn src(name: &str, data: impl AsRef<[u8]>) -> (String, Vec<u8>) {
    (format!("src/{name}"), data.as_ref().to_vec())
}

fn everything() -> Case {
    let many = |n: usize| {
        (0..n)
            .map(|i| format!("line {i} \u{e9}\n"))
            .collect::<String>()
            .into_bytes()
    };
    let mut long = many(200);
    long.extend_from_slice(format!("raw \u{e9} {}\n\n", hard()).as_bytes());
    let mut latin = b"\xe9 latin\n".to_vec();
    latin.extend(many(90));
    latin.extend_from_slice(b"\xff end");
    let mut big = many(1000);
    big.extend_from_slice(format!("{}\n", warn()).as_bytes());
    big.resize(10 * 1024 * 1024 + 1, b'x');
    big.extend_from_slice(format!("\n\ntail {}\n", hard()).as_bytes());
    let transcript = r#"{"type":"user","sessionId":"s","message":{}}"#;
    let mut late = b"\n \t\r\n".to_vec();
    late.extend_from_slice(transcript.as_bytes());
    let files = vec![
        src("plain.txt", "plain\n"),
        src("again.txt", "plain\n"),
        src("sub/plain.txt", "other\n"),
        src("empty", ""),
        src("run.log", format!("a {}\nb {}\n", hard(), warn())),
        src("run.json", format!("{{\"k\":\"{}\"}}", hard())),
        src("hard.txt", format!("x {} y {}", hard(), warn())),
        src("warn.txt", format!("\u{e9} {}", warn())),
        src("warn.bin", [warn().as_bytes(), b"\0\xff"].concat()),
        src(".env.local", "A=1"),
        src(".env.example", "A=2"),
        src("environ", "A=3"),
        src("env.dump", "A=4"),
        src("odd name\u{e9}!.txt", "odd"),
        src("...", "dots"),
        src("big.txt", big),
        src("big.bin", vec![0; 10 * 1024 * 1024 + 1]),
        src("dir/x", ""),
        src("tasks/shell1.output", long),
        src("tasks/shell2.output", latin),
        src("tasks/mon.output", "short\n"),
        src("tasks/agent.output", "an agent's words"),
        src("tasks/row.output", transcript),
        src("tasks/late.output", late),
        src("tasks/notrow.output", "{\"type\":\"x\"}\n"),
        src("tasks/open.output", "{\"type\":\"user\",\"sessionId\""),
        src("tasks/real.jsonl", "{}"),
        cited(&["@/src/plain.txt", "@/src/again.txt", "@/src/sub/plain.txt", "@/src/empty", "@/src/run.log", "@/src/run.json", "@/src/hard.txt",
                "@/src/warn.txt", "@/src/warn.bin", "@/src/.env.local", "@/src/.env.example", "@/src/environ", "@/src/env.dump", "@/src/odd name\u{e9}!.txt",
                "@/src/...", "@/src/big.txt", "@/src/big.bin", "@/src/dir", "@/src/none.txt", "@/src/none\u{e9}/x", "@/src/link.txt", "@/src/secret-link",
                "@/src/out-link", "/etc/hosts", "/tmp/../etc/hosts", "@/src/../src/plain.txt", "@/src/plain.txt", "relative.txt", "@/src/tasks/shell1.output",
                "@/src/tasks/shell2.output", "@/src/tasks/mon.output", "@/src/tasks/agent.output", "@/src/tasks/row.output", "@/src/tasks/late.output",
                "@/src/tasks/notrow.output", "@/src/tasks/open.output", "@/src/tasks/linked.output"]),
        (watch("bg/slot-1.json"), br#"{"seq":1,"tasks":[{"id":"agent","type":"shell"}]}"#.to_vec()),
        (watch("bg/slot-2.json"), br#"{"seq":2,"tasks":[{"id":"agent","type":"local_agent"},{"id":"mon","type":"monitor"},{"id":"shell1","type":"shell","output_path":"@/src/tasks/shell1.output"},
            7,{"output_path":null},{"output_path":"@/src/tasks/gone.output"},{"output_path":"/etc/none"},{"output_path":5}]}"#.to_vec()),
        (format!("w/{SID}/x"), Vec::new()),
    ];
    Case {
        name: "everything",
        files,
        links: vec![
            ("src/link.txt", "@/src/sub/plain.txt"),
            ("src/secret-link", "@/src/.env.local"),
            ("src/out-link", "/etc/hosts"),
            ("src/tasks/linked.output", "@/src/tasks/real.jsonl"),
        ],
        steps: vec![
            sweep(NONCE, &[]),
            sweep(NONCE, &[]),
            sweep("99abcdef", &[]),
            sweep("12345678", &["--cwd", "@/src"]),
        ],
        ..Case::default()
    }
}

#[test]
fn sweep_matches_perl() {
    let w = World::new("whole");
    let plain = || src("plain.txt", "plain\n");
    let one = |name, files: Vec<(String, Vec<u8>)>, steps| Case {
        name,
        files,
        steps,
        ..Case::default()
    };
    let usual = || vec![plain(), cited(&["@/src/plain.txt"])];
    let with_env = |name, env: &[(&'static str, &'static str)]| Case {
        env: env.to_vec(),
        ..one(name, usual(), vec![sweep(NONCE, &[])])
    };
    let words = |l: &[&str]| -> Vec<String> { l.iter().map(|x| x.to_string()).collect() };
    let mut copies = usual();
    copies.push((
        format!(
            "w/{}/general/compact/2026-10-21_10-00-00_0b5e7a10_c1-abcdef.md",
            w.0.0.file_name().unwrap().to_str().unwrap()
        ),
        vec![b'x'; 2 << 20],
    ));
    copies.push(cited(&["@/src/plain.txt", "@/src/t.log"]));
    copies.push(src("t.log", warn()));
    let transcript = format!(
        "{{\"text\":\"see @/src/plain.txt, @/src/a.log\\n(@/src/gone) @/src/tasks/b.output)\"}}\n{{\"text\":\"@/src/{}\"}}\n",
        "none"
    );
    let mut odd_rows = usual();
    odd_rows.push((watch("paths.jsonl"), [&b"{\n[]\nnull\n{\"paths\":{},\"path\":\"@/src/plain.txt\"}\n{\"paths\":[null,3,{},[\"x\"],true,\"\"],\"path\":[]}\n{\"path\":\"@/src/\xe9\"}\n"[..], "{\"path\":\"@/src/\u{e9}\"}".as_bytes()].concat()));
    let mut rules = usual();
    rules.extend([
        src("a.txt", "has zebra here"),
        src("b.txt", "has lion here"),
        src("skip.me", "x"),
        src(".env.example", "x"),
        src("b.log", "zebra lion"),
        cited(&[
            "@/src/a.txt",
            "@/src/b.txt",
            "@/src/skip.me",
            "@/src/.env.example",
            "@/src/b.log",
        ]),
        w.settings(
            "{\"secret_extra_rules\":\"HARD:zebra;WARN:lion;NAME:*.me;NAME:.env.*;HARD:(\"}",
        ),
    ]);
    let mut claimed = usual();
    claimed.push((watch("swept/abcdef"), b"x".to_vec()));
    let mut index_dir = usual();
    index_dir.push(("w/.watch/evidence-index.tsv/x".into(), Vec::new()));
    let mut manifest_dir = usual();
    manifest_dir.push((
        "ev/2026-10-21/2026-10-21_13-05-12_0b5e7a10-abcdef-evidence/MANIFEST.tsv/x".into(),
        Vec::new(),
    ));
    let mut dest_file = usual();
    dest_file.push(("ev/2026-10-21".into(), b"a file".to_vec()));
    let mut stale_index = usual();
    let sum = "0".repeat(64);
    stale_index.push((
        "w/.watch/evidence-index.tsv".into(),
        format!("{sum}\t@/src/x\n\nnot a row\n").into_bytes(),
    ));
    let mut total = vec![cited(&["@/src/a", "@/src/b", "@/src/c"])];
    total.extend(["a", "b", "c"].map(|n| src(n, vec![n.as_bytes()[0]; 6 << 20])));
    let cases = vec![
        everything(),
        one("a copy's stem and the quota", copies.clone(), vec![sweep(NONCE, &["--quota-mb", "1"]), sweep("00000000", &["--quota-mb", "0"]), sweep("00000001", &["--quota-mb", "2"])]),
        one("the transcript", vec![plain(), src("a.log", warn()), src("tasks/b.output", "x"), ("src/t.jsonl".into(), transcript.into_bytes())],
            vec![sweep(NONCE, &["--transcript", "@/src/t.jsonl"]), sweep("00000000", &["--transcript", "@/none"]), sweep("00000001", &[])]),
        one("odd rows", odd_rows, vec![sweep(NONCE, &[])]),
        one("the user's rules", rules, vec![sweep(NONCE, &[])]),
        one("claimed before", claimed, vec![sweep(NONCE, &[])]),
        one("the index is a folder", index_dir, vec![sweep(NONCE, &[])]),
        one("the manifest is a folder", manifest_dir, vec![sweep(NONCE, &[])]),
        one("the day is a file", dest_file, vec![sweep(NONCE, &[])]),
        one("an index of other files", stale_index, vec![sweep(NONCE, &[])]),
        Case { env: vec![("CLAUDE_PLUGIN_OPTION_EVIDENCE_TOTAL_MAX_MB", "12")], ..one("the total", total, vec![sweep(NONCE, &[])]) },
        with_env("off", &[("CLAUDE_PLUGIN_OPTION_AUTO_EVIDENCE", "false")]),
        with_env("a temp folder not in ASCII", &[("TMPDIR", "@/src")]),
        with_env("a config folder over the source", &[("CLAUDE_CONFIG_DIR", "@/src")]),
        one("nothing cited", vec![cited(&[])], vec![sweep(NONCE, &[])]),
        one("refusals", usual(), vec![
            words(&["sweep", "--sid", SID, "--nonce", NONCE, "--root", "@/w", "--disposable-root", "ev"]),
            words(&["sweep", "--sid", SID, "--nonce", NONCE, "--root", "@/w", "--disposable-root", "@/src/.planning/x"]),
            words(&["sweep", "--sid", SID, "--nonce", NONCE, "--root", "w", "--log-dir", "x", "--disposable-root", "@/ev"]),
            words(&["sweep"]),
            words(&["sweep", "--sid", "a b", "--nonce", NONCE, "--root", "@/w"]),
            words(&["sweep", "--sid", "unknown", "--nonce", NONCE, "--root", "@/w"]),
            words(&["sweep", "--sid", SID, "--root", "@/w"]),
            words(&["sweep", "--sid", SID, "--nonce", "ABCDEF12", "--root", "@/w"]),
            words(&["sweep", "--sid", SID, "--nonce", "abcdef1", "--root", "@/w"]),
            words(&["sweep", "--sid", SID, "--nonce", NONCE, "--root", "@/w", "--unknown", "1"]),
            words(&["sweep", "--sid", SID, "--nonce", NONCE, "--root", "@/w", "--cwd"]),
        ]),
        one("roots not in ASCII", vec![plain(), src("n\u{e9}.log", warn()), src("tasks/x\u{e9}.output", "x"),
              (format!("w/\u{e9}/.watch/{SID}/paths.jsonl"), "{\"paths\":[\"@/src/plain.txt\",\"@/src/n\u{e9}.log\",\"@/src/n\\u00e9.log\",\"@/src/tasks/x\u{e9}.output\"]}".as_bytes().to_vec())],
            vec![words(&["sweep", "--sid", SID, "--nonce", NONCE, "--root", "@/w/\u{e9}", "--disposable-root", "@/ev/\u{e9}"])]),
    ];
    let ran = w.same(&cases);
    let out = |c: usize, i: usize| String::from_utf8_lossy(&ran[c][i].1).into_owned();
    let has = |c: usize, i: usize, t: &str| assert!(out(c, i).contains(t), "{t}: {}", out(c, i));
    for s in [
        "copied\t",
        "dup\t",
        "ref-only\t",
        "redacted\t",
        "withheld\t",
        "missing\t",
    ] {
        has(0, 0, s);
    }
    assert!(!out(0, 0).contains("/etc/hosts"), "{}", out(0, 0));
    has(0, 1, "TOTAL copied=0 dup=0");
    has(0, 2, "dup\t");
    has(1, 0, "WARN quota ");
    has(2, 0, "redacted=2");
    has(15, 0, "REFUSED: ");
    let kept: Vec<&PathBuf> = ran
        .iter()
        .flatten()
        .flat_map(|r| &r.3)
        .filter(|(p, _, _)| p.components().any(|c| c.as_os_str() == "ev"))
        .filter(|(_, _, d)| d.windows(20).any(|x| x == hard().as_bytes()))
        .map(|(p, _, _)| p)
        .collect();
    assert!(kept.is_empty(), "a secret was copied: {kept:?}");
}

/// The time is up before the first file: every one is only named, in both. The list takes longer to read
/// than the budget (a busy host only adds to it).
#[test]
fn sweep_stops_at_its_deadline() {
    let w = World::new("late");
    let rows: Vec<String> = (0..30_000)
        .map(|i| format!("{{\"paths\":[\"/none/{i}\",\"@/src/plain.txt\"]}}\n"))
        .collect();
    let case = Case {
        name: "late",
        files: vec![
            src("plain.txt", "plain\n"),
            (watch("paths.jsonl"), rows.concat().into_bytes()),
            (
                watch("bg/slot-1.json"),
                br#"{"tasks":[{"output_path":"@/none.output"}]}"#.to_vec(),
            ),
        ],
        env: vec![("STORE_TEST_SWEEP_BUDGET_MS", "1")],
        steps: vec![sweep(NONCE, &[])],
        ..Case::default()
    };
    // and inside a file: its many hits take longer than the budget, so the file is only named too
    let dense = b"tok q7Zp4Xk2Lm9Rb3Vt8Nc1Hy6Jw5Gd0Fs+Ea/Ui2Ko7Pl3Mn\n".repeat(200_000);
    let inside = Case {
        name: "inside a file",
        files: vec![
            src("dense.bin", dense),
            src("plain.txt", "plain\n"),
            cited(&["@/src/dense.bin", "@/src/plain.txt"]),
        ],
        env: vec![("STORE_TEST_SWEEP_BUDGET_MS", "300")],
        steps: vec![sweep(NONCE, &[])],
        ..Case::default()
    };
    for r in w.same(&[case, inside]) {
        let out = String::from_utf8_lossy(&r[0].1).into_owned();
        assert!(out.contains("referenced_budget=2"), "{out}");
    }
}

/// With no spec, or one without secret rules, no file can be called clean: none is copied.
#[test]
fn sweep_without_secret_rules_copies_nothing() {
    let w = World::new("nospec");
    let files = vec![
        src("plain.txt", "plain\n"),
        src("tasks/a.output", "x"),
        src(".env", "x"),
        src("big.bin", vec![0; 10 * 1024 * 1024 + 1]),
        cited(&[
            "@/src/plain.txt",
            "@/src/tasks/a.output",
            "@/src/.env",
            "@/src/big.bin",
        ]),
    ];
    let spec = w.0.0.join("stage/assets/handoff-spec.json");
    for left in [
        None,
        Some("[]"),
        Some("{\"deny_names\":[\"^[.]env\"]}"),
        Some("{\"deny_names\":{\"globs\":[\".env*\"]}}"),
    ] {
        std::fs::remove_file(&spec).unwrap_or_default();
        if let Some(left) = left {
            put(&spec, left);
        }
        let case = Case {
            name: "no secret rules",
            files: files.clone(),
            steps: vec![sweep(NONCE, &[])],
            ..Case::default()
        };
        let ran = w.same(&[case]);
        let out = String::from_utf8_lossy(&ran[0][0].1).into_owned();
        assert!(
            out.starts_with("missing\t") && out.contains("copied=0"),
            "{out}"
        );
    }
}
