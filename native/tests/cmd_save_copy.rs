//! `save-copy` and the saved copies against their Perl twins.
//!
//! The text half: the detector, the ledger, the id ranges and the copy's status (`store __test
//! copy_text`) over the texts of the case files, their lines, and changed versions of both, each
//! answer the same as plugin/helper/lib's (the REF script below).
#![cfg(unix)]

mod common;

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo() -> PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

// ------------------------------------------------------------------ the text half

/// The Perl side of testcopies.rs.
const REF: &str = r#"
use strict; use warnings;
use JSON::PP (); use MIME::Base64 ();
require $_ for qw(util.pm jsonc.pm sha.pm ctx.pm spec.pm detect.pm ledger.pm copies.pm);
$testgate::IN_PROCESS = 1;
$SIG{__WARN__} = sub { };
my $js = JSON::PP->new->utf8->canonical;
sub enc { my ($v) = @_; my $c = utf8::is_utf8($v) ? 'c' : 'b'; utf8::encode($v) if $c eq 'c'; return "$c:" . unpack('H*', $v) }
sub a { my ($v) = @_; return undef unless defined $v; my $x = "$v"; utf8::encode($x) if utf8::is_utf8($x); return 'b:' . unpack('H*', $x) }
sub n { return defined $_[0] ? "n:$_[0]" : undef }
sub f { return $_[0] ? 'n:1' : 'n:0' }
sub l { return [map { a($_) } @{ $_[0] || [] }] }
sub scan_of {
    my ($s, $scope) = @_;
    my $v = detect::verdict($s, scope => $scope);
    return { verdict => a($v), line => enc(detect::verdict_line($s, $v)), acuity => a(detect::acuity($s)), shape => a(detect::shape_class($s)),
             tokens => n(detect::check_tokens($s)), normalized => enc($s->{normalized}), chars => n($s->{chars}), nonce => a($s->{nonce}),
             scope => a($s->{scope}), scope_missing => f($s->{scope_missing}), sentinel_nonce => a($s->{sentinel_nonce}),
             sentinel_place => a($s->{sentinel_place}), main_heading => f($s->{has_main_heading}), unclosed => f($s->{unclosed}),
             lines => n(scalar @{ $s->{lines} }) };
}
my %o;
my %F = (
    scan => sub {
        my ($t, $scope) = @_;
        return { own => scan_of(detect::scan($t), $scope), native => scan_of(detect::scan_native($t), $scope),
                 left => f((detect::normalize($t))[3]), status => a(copies::copy_status($t)) };
    },
    ids => sub { return l([idrange::ids($_[0], kinds => 'UDX', max => 64)]) },
    line => sub {
        my $li = ledger::line_ids($_[0], \%o);
        my ($norm, $sid) = ledger::norm_line($_[0]);
        return { norm => enc($norm), sid => a($sid), ids => l($li->{ids}), kind => a($li->{kind}), retired => l($li->{retired}), to => l($li->{to}),
                 first => a($li->{first}), defines => f($li->{defines}), pointer => f($li->{pointer}) };
    },
    check => sub {
        my ($base, $draft) = @_;
        my $r = ledger::check($base, $draft, %o);
        return { carry => [map { [enc($_->[0]), enc($_->[1]), l($_->[2])] } @{ $r->{carry} }], ids => l($r->{ids}),
                 (map { my $k = $_; $k => [map { [a($_->[0]), n($_->[1])] } @{ $r->{$k} }] } qw(changed reused)), renumbered => n($r->{renumbered}),
                 text => enc(ledger::carry($draft, $r, %o, end_re => spec::re('sentinel_re'))), note => a(ledger::copy_note($r, 'sha')) };
    },
);
while (my $line = <STDIN>) {
    my $q = $js->decode($line);
    if (!%o) { ctx::init(MIME::Base64::decode_base64($q->{in}{root}{'$b64'}) . '/helper'); %o = copies::ledger_opts() }
    my @a = map { util::text(MIME::Base64::decode_base64($_->{'$b64'})) } @{ $q->{in}{args} };
    print $js->encode({ id => $q->{id}, out => $F{ $q->{in}{fn} }->(@a) }), "\n";
}
"#;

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

/// One call: the function and its texts.
type Call = (&'static str, Vec<Vec<u8>>);

fn answers(mut c: Command, lines: &str) -> Vec<String> {
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("STORE_TEST_MODE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let text = lines.to_string();
    let w = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let o = child.wait_with_output().unwrap();
    let _ = w.join().unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    let wrong: Vec<&str> = out
        .lines()
        .filter(|l| !l.contains("\"out\""))
        .take(3)
        .collect();
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{:?}: {err} {wrong:?}", o.status);
    out.lines().map(String::from).collect()
}

/// Every call's answer is the same from both.
fn same(calls: &[Call]) {
    let root = std::fs::canonicalize(repo().join("plugin")).unwrap();
    let root = b64(root.to_str().unwrap().as_bytes());
    let byte = |a: &Vec<u8>| format!("{{\"$b64\":\"{}\"}}", b64(a));
    let mut lines = String::new();
    for (i, (f, a)) in calls.iter().enumerate() {
        let a: Vec<String> = a.iter().map(byte).collect();
        lines += &format!(
            "{{\"id\":\"{i}\",\"in\":{{\"args\":[{}],\"fn\":\"{f}\",\"root\":{{\"$b64\":\"{root}\"}}}}}}\n",
            a.join(",")
        );
    }
    let mut perl = Command::new("perl");
    perl.arg("-I").arg(repo().join("plugin/helper/lib"));
    let p = answers(
        {
            perl.args(["-e", REF]);
            perl
        },
        &lines,
    );
    let mut native = Command::new(env!("CARGO_BIN_EXE_store"));
    native.args(["__test", "copy_text", "--root"]).arg(repo());
    let n = answers(native, &lines);
    assert_eq!((n.len(), p.len()), (calls.len(), calls.len()));
    let mut bad = Vec::new();
    for ((n, p), (f, a)) in n.iter().zip(&p).zip(calls) {
        if n != p {
            let at = n.bytes().zip(p.bytes()).take_while(|(a, b)| a == b).count();
            let cut = |s: &str| s[at.saturating_sub(90)..(at + 90).min(s.len())].to_string();
            let a: Vec<String> = a
                .iter()
                .map(|a| String::from_utf8_lossy(a).chars().take(900).collect())
                .collect();
            bad.push(format!(
                "{f} {a:?}\n  native ..{}\n  perl   ..{}",
                cut(n),
                cut(p)
            ));
        }
    }
    let some = bad[..bad.len().min(8)].join("\n");
    assert!(
        bad.is_empty(),
        "{} of {} differ\n{some}",
        bad.len(),
        calls.len()
    );
}

fn files(d: &Path, out: &mut Vec<PathBuf>) {
    let mut l: Vec<PathBuf> = std::fs::read_dir(d)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    l.sort();
    for p in l {
        if p.is_dir() {
            files(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// The string literals of a JSON text, the escapes a case file has read.
fn literals(b: &[u8], out: &mut BTreeSet<Vec<u8>>) {
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'"' {
            i += 1;
            continue;
        }
        let mut s = Vec::new();
        i += 1;
        while i < b.len() && b[i] != b'"' {
            if b[i] != b'\\' {
                s.push(b[i]);
                i += 1;
                continue;
            }
            i += 2;
            match b[i - 1] {
                b'n' => s.push(b'\n'),
                b't' => s.push(b'\t'),
                b'r' => s.push(b'\r'),
                b'u' => {
                    let hex = std::str::from_utf8(&b[i..i + 4]).unwrap();
                    let c = char::from_u32(u32::from_str_radix(hex, 16).unwrap());
                    s.extend(c.unwrap_or('?').to_string().bytes());
                    i += 4;
                }
                c => s.push(c),
            }
        }
        i += 1;
        out.insert(s);
    }
}

/// The summaries of the case files: every text of several lines, the plugin's name filled in.
fn summaries() -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    for d in ["tests/helper/cases", "tests/fixtures"] {
        files(&repo().join(d), &mut all);
    }
    let brand = std::fs::read_to_string(repo().join("brand.json")).unwrap();
    let brand = brand
        .split("\"name\"")
        .nth(1)
        .unwrap()
        .split('"')
        .nth(1)
        .unwrap();
    let mut texts = BTreeSet::new();
    for p in all {
        let Ok(raw) = std::fs::read(&p) else { continue };
        match p.extension().and_then(|e| e.to_str()) {
            Some("json" | "jsonl") => literals(&raw, &mut texts),
            Some("txt" | "md") => {
                texts.insert(raw);
            }
            _ => {}
        }
    }
    let marked = |t: &Vec<u8>| {
        let t = String::from_utf8_lossy(t);
        t.len() < 40_000
            && t.contains('\n')
            && (t.contains("## ") || t.contains('\u{27ea}') || t.contains("summary>"))
    };
    let fill = |t: Vec<u8>| match String::from_utf8(t) {
        Ok(t) => t
            .replace("{{plugin}}", brand)
            .replace("$BRAND", brand)
            .into_bytes(),
        Err(e) => e.into_bytes(),
    };
    let texts: BTreeSet<Vec<u8>> = texts.into_iter().filter(marked).map(fill).collect();
    assert!(texts.len() > 300, "{} summaries", texts.len());
    texts.into_iter().collect()
}

/// A stream of numbers that is the same in every run.
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % n.max(1)
    }
}

/// Lines put into a changed text: head and tail parts, fences, odd white space, ledger lines.
const ODD: &[&str] = &[
    "",
    " ",
    "\u{a0}",
    "```",
    "~~~",
    "This session is being continued from before.",
    "Summary:",
    "<summary>",
    " <summary> x",
    "</summary>",
    "x</summary> y",
    "<analysis>",
    "</analysis>",
    "<system-reminder>",
    "</system-reminder>",
    "<tools-used-before-summary>",
    "</tools-used-before-summary>",
    "<total-tokens left=\"3\"/>",
    "a note's words",
    "If you need specific details from before compaction (like code)",
    "Continue the conversation from where it left off without asking",
    "## Next steps",
    "## Resume here",
    "## user constraints (cont.)",
    "### User constraints",
    "## **Approvals**",
    "## 4. Decisions and do-not-re-raise",
    "Status: finished",
    "Status: hard-blocked (waiting for the user's choice on step 2)",
    "Status:\nworking",
    "Step 1: none",
    "Step 1: run it | proposed",
    "Gate: none",
    "Gate: ask user: may I push",
    "Gate: steps 1-2 wait; stay in this Claude Code process",
    "1. Push the branch \u{b7} todo",
    "2. Wait for CI \u{2014} waits: job \u{b7} todo",
    "1. ask user: which one (todo) 2. merge under U-1 \u{b7} todo 3. fix it - done",
    "3. On the timer notification, reply \u{b7} todo",
    "1. After the build, deploy \u{b7} waits: none \u{b7} todo",
    "2. git push origin main (done)",
    "1. When CI finishes, commit \u{b7}\u{a0}todo",
    "\u{661}. caf\u{e9} \u{b7} TODO",
    "see handoff",
    "- U-1: approval \"go\" \u{2014} action push \u{b7} targets main \u{b7} once \u{b7} not yet used",
    "U-2: approval \"ok\" \u{2014} action merge \u{b7} targets x \u{b7} standing",
    "- U-1: \"keep tests fast\" \u{2014} scope all",
    "- D-1: use jobs \u{2014} because cron is off",
    "- X-1: rejected a cache \u{2014} because stale",
    "- D-2: done",
    "- U-1 to U-16, U-73: unchanged; full text in x",
    "- D-1, D-2 settled; full text in ledger.md",
    "Superseded: D-1 by D-3 (2026-01-01)",
    "- D-3: new way \u{2014} because Superseded: D-1..D-2 by D-3",
    "- [from 22222222 \u{b7} U-5 \u{b7} x] U-5: \"y\"",
    "[from 22222222 \u{b7} U-5] - U-5: \"z\"",
    "| 1 | U-7 | \"never on Friday\" | user |",
    "> - U-7: \"a\"",
    "1) U-8: \"b\"",
    "\u{2022} (D-9) \"c\" [verified 2026-01-02 10:00 +0300: x]",
    "**U-7**: \"d\"",
    "**U-7:** \"d\"",
    "- ~~U-7~~ done: \"e\"",
    "- ~~U-7: \"e\"~~",
    "- [x] D-4: f (checked 2026-01-02 10:00 +0300)",
    "- U-3 \u{2013} U-6 kept",
    "- U-3\u{2013}6: kept",
    "- D-007: \u{201c}Quoted Words\u{201d} \u{2014} g",
    "Acuity: stable",
    "State: x \u{b7} Acuity: unstable",
    "checked 12:34 and [verified now]",
    "none stated",
    "1. Primary Request",
    "\u{212a}elvin \u{17f}",
];

fn changed(t: &[u8], other: &[u8], d: &mut Dice) -> Vec<u8> {
    let mut l: Vec<Vec<u8>> = t.split(|c| *c == b'\n').map(<[u8]>::to_vec).collect();
    let more: Vec<&[u8]> = other.split(|c| *c == b'\n').collect();
    for _ in 0..1 + d.below(5) {
        let i = d.below(l.len());
        match d.below(8) {
            0 if l.len() > 1 => {
                l.remove(i);
            }
            1 => l.insert(i, more[d.below(more.len())].to_vec()),
            2..=4 => l.insert(i, ODD[d.below(ODD.len())].as_bytes().to_vec()),
            5 => l[i].extend(ODD[d.below(ODD.len())].bytes()),
            6 => {
                let j = d.below(l.len());
                l.swap(i, j);
            }
            _ => {
                let marks = [
                    "-", "\u{2014}", "\u{b7}", "\u{a0}", "(", "\"", "1", "D-2", "todo", "\r",
                    "\u{2028}",
                ];
                let s = String::from_utf8_lossy(&l[i]).into_owned();
                let at = s
                    .char_indices()
                    .map(|c| c.0)
                    .nth(d.below(s.chars().count()))
                    .unwrap_or(0);
                l[i] = [&s[..at], marks[d.below(marks.len())], &s[at..]]
                    .concat()
                    .into_bytes();
            }
        }
    }
    l.join(&b'\n')
}

/// Changed versions of each text; more of them for a wider look by hand.
const ROUNDS: usize = 1;

const SCOPES: [&str; 3] = ["main", "sub", "unknown"];

#[test]
fn the_detector_reads_as_perl() {
    let texts = summaries();
    let mut d = Dice(11);
    let mut calls: Vec<Call> = Vec::new();
    for (i, t) in texts.iter().enumerate() {
        calls.push(("scan", vec![t.clone(), SCOPES[i % 3].into()]));
        for k in 0..ROUNDS {
            let other = &texts[d.below(texts.len())];
            calls.push((
                "scan",
                vec![changed(t, other, &mut d), SCOPES[k % 3].into()],
            ));
        }
    }
    // bytes that are not UTF-8
    for t in texts.iter().step_by(9) {
        let mut t = t.clone();
        t.insert(d.below(t.len()), 0xff);
        calls.push(("scan", vec![t, b"main".to_vec()]));
    }
    for t in ["", "\n", "\r\n\r", "</summary>", "<summary>"] {
        calls.push(("scan", vec![t.into(), b"main".to_vec()]));
    }
    same(&calls);
}

#[test]
fn the_ledger_reads_a_line_as_perl() {
    let mut lines: BTreeSet<Vec<u8>> = ODD.iter().map(|l| l.as_bytes().to_vec()).collect();
    for t in summaries() {
        lines.extend(
            t.split(|c| *c == b'\n')
                .filter(|l| l.contains(&b'-'))
                .map(<[u8]>::to_vec),
        );
    }
    let lines: Vec<Vec<u8>> = lines.into_iter().collect();
    let mut d = Dice(12);
    let mut calls: Vec<Call> = Vec::new();
    for l in &lines {
        calls.push(("line", vec![l.clone()]));
        let odd = ODD[d.below(ODD.len())].as_bytes();
        calls.push(("line", vec![changed(l, odd, &mut d).replace_newlines()]));
    }
    for r in [
        "U-1..U-3",
        "U-1 .. 16",
        "U-1\u{2026}4",
        "U-1\u{2013}4",
        "U-1 \u{2013} U-4",
        "U-1 \u{2013} 4",
        "D-2 through D-4",
        "D-2 to X-4",
        "D-4 to D-2",
        "U-1 to U-64",
        "U-1 to U-65",
        "U-00 to U-02",
        "U-1",
        " U-1..2 ",
        "U-1-4",
        "U-1 to\u{a0}U-2",
    ] {
        calls.push(("ids", vec![r.into()]));
        calls.push(("line", vec![format!("- {r}: kept; D-9 too").into()]));
    }
    same(&calls);
}

trait OneLine {
    fn replace_newlines(self) -> Self;
}

impl OneLine for Vec<u8> {
    fn replace_newlines(mut self) -> Self {
        self.iter_mut()
            .filter(|c| **c == b'\n')
            .for_each(|c| *c = b' ');
        self
    }
}

#[test]
fn the_ledger_carries_as_perl() {
    let texts: Vec<Vec<u8>> = summaries()
        .into_iter()
        .filter(|t| t.windows(2).any(|w| matches!(w, b"U-" | b"D-" | b"X-")))
        .collect();
    let mut d = Dice(13);
    let mut calls: Vec<Call> = Vec::new();
    for t in &texts {
        for _ in 0..ROUNDS {
            let other = &texts[d.below(texts.len())];
            let draft = changed(t, other, &mut d);
            calls.push(("check", vec![changed(t, other, &mut d), draft]));
        }
        let other = texts[d.below(texts.len())].clone();
        calls.push(("check", vec![t.clone(), other]));
    }
    same(&calls);
}
