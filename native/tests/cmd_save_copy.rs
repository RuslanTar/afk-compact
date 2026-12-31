//! `save-copy` and the saved copies against their Perl twins.
//!
//! The text half: the detector, the ledger, the id ranges and the copy's status (`store __test
//! copy_text`) over the texts of the case files, their lines, and changed versions of both, each
//! answer the same as plugin/helper/lib's (the REF script below).
//!
//! Whole calls: the same arguments, files and environment on a test stage (a plugin copy with the
//! marker, so both sides have the same clock and Claude Code process) through each helper's main; then
//! stdout, stderr, the exit code and every file left, with its mode, are the same after each call.
#![cfg(unix)]

mod common;

use std::collections::BTreeSet;
use std::io::Write;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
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
    attribute => sub {
        my ($root, $log, $sid, $path, $agent, $proof) = @_;
        require $_ for qw(git.pm roots.pm settings.pm paths.pm log.pm identity.pm lock.pm userre.pm secrets.pm rc.pm nonce.pm frontmatter.pm);
        rc::init(sid => $sid, flags => settings::flags_from({ root => $root, 'log-dir' => $log }));
        my $r = copies::attribute(path => $path, agent => ($agent eq '' ? undef : $agent), proof => $proof);
        return $r->{ok} ? { path => a($r->{path}), rel => a($r->{rel}), seq => n($r->{seq}) } : { why => a($r->{why}) };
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

fn answers(mut c: Command, lines: &str, env: &[(&str, &str)]) -> Vec<String> {
    c.env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("STORE_TEST_MODE", "1")
        .envs(env.iter().copied())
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
    same_over(calls, &[], &|| {});
}

/// `same` with these variables, `make` run before each side. The native answers.
fn same_over(calls: &[Call], env: &[(&str, &str)], make: &dyn Fn()) -> Vec<String> {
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
    let t0 = std::time::Instant::now();
    make();
    let mut perl = Command::new("perl");
    perl.arg("-I").arg(repo().join("plugin/helper/lib"));
    let p = answers(
        {
            perl.args(["-e", REF]);
            perl
        },
        &lines,
        env,
    );
    eprintln!("{} calls: perl {:?}", calls.len(), t0.elapsed());
    make();
    let mut native = Command::new(env!("CARGO_BIN_EXE_store"));
    native.args(["__test", "copy_text", "--root"]).arg(repo());
    let n = answers(native, &lines, env);
    eprintln!("and native {:?}", t0.elapsed());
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
    n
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

/// Changed versions of each text, and one text in how many is looked at: 1 and 1 for a wider look by
/// hand (10 minutes).
const ROUNDS: usize = 1;
const STEP: usize = 8;

const SCOPES: [&str; 3] = ["main", "sub", "unknown"];

#[test]
fn the_detector_reads_as_perl() {
    let texts = summaries();
    let mut d = Dice(11);
    let mut calls: Vec<Call> = Vec::new();
    for (i, t) in texts.iter().step_by(STEP).enumerate() {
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
    for t in texts.iter().step_by(9 * STEP) {
        let mut t = t.clone();
        t.insert(d.below(t.len()), 0xff);
        calls.push(("scan", vec![t, b"main".to_vec()]));
    }
    for t in ["", "\n", "\r\n\r", "</summary>", "<summary>"] {
        calls.push(("scan", vec![t.into(), b"main".to_vec()]));
    }
    same(&calls);
}

/// Many closing tags before the summary's own: each is looked at once.
#[test]
fn a_scratch_text_with_many_ends_is_read_as_perl() {
    let ends =
        |n: usize, gap: &str| format!("<analysis>\n{}", format!("</analysis>{gap}").repeat(n));
    let mut calls: Vec<Call> = Vec::new();
    for gap in [
        "",
        "\n",
        "\n\n x",
        "\u{a0}\n",
        "\u{2003}\u{2028} ",
        "\u{85}\t\u{b}",
        "\r\n",
    ] {
        for n in [1, 3] {
            for end in [
                "<summary>\nbody\n</summary>\n",
                "x\n<summary>\nbody\n",
                "body",
            ] {
                let t = ends(n, gap) + end;
                calls.push(("scan", vec![t.clone().into_bytes(), b"main".to_vec()]));
                calls.push((
                    "scan",
                    vec![[t.as_bytes(), b"\xff"].concat(), b"main".to_vec()],
                ));
            }
        }
    }
    let long = ends(40_000, "\n") + "<summary>body";
    calls.push(("scan", vec![long.into_bytes(), b"main".to_vec()]));
    let ids: Vec<String> = (1..6000).map(|i| format!("U-{}", i % 4000)).collect();
    let line = format!("- {}: x", ids.join(", "));
    calls.push(("line", vec![line.into_bytes()]));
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
    let lines: Vec<Vec<u8>> = lines.into_iter().step_by(STEP).collect();
    let mut d = Dice(12);
    let mut calls: Vec<Call> = Vec::new();
    for l in ODD {
        calls.push(("line", vec![l.replace('\n', " ").into()]));
    }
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
        .filter(|t| t.len() < 6000 && t.windows(2).any(|w| matches!(w, b"U-" | b"D-" | b"X-")))
        .collect();
    let mut d = Dice(13);
    let mut calls: Vec<Call> = Vec::new();
    for t in texts.iter().step_by(STEP) {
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

// ------------------------------------------------------------------ whole calls

const NOW: &str = "2026-10-21T14:05:12.345+03:00";
const SID: &str = "0b5e7a10-1111-4222-8333-444455556666";
const STARTED: &str = "Tue Oct 20 14:05:12 2026";
const N1: &str = "1a2b3c4d";
const N2: &str = "5e6f7a8b";
const N3: &str = "9c0d1e2f";

/// A file left: its path, mode and bytes (none for a folder).
type Left = Vec<(String, u32, Option<Vec<u8>>)>;
/// Exit code, stdout, stderr and the files after the call.
type Answer = (i32, String, String, Left);
/// The files of a scenario, by their path under `w`.
type Files = Vec<(String, Vec<u8>)>;

fn put(p: &Path, data: impl AsRef<[u8]>) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let (p, q) = (e.path(), to.join(e.file_name()));
        if p.is_dir() {
            copy(&p, &q);
        } else {
            std::fs::copy(&p, &q).unwrap();
        }
    }
}

fn left(d: &Path, base: &Path, out: &mut Left) {
    let Ok(l) = std::fs::read_dir(d) else { return };
    let mut l: Vec<PathBuf> = l.flatten().map(|e| e.path()).collect();
    l.sort();
    for p in l {
        let name = p.strip_prefix(base).unwrap().to_string_lossy().into_owned();
        if name.ends_with(".git") {
            continue;
        }
        let mode = std::fs::symlink_metadata(&p).unwrap().mode() & 0o7777;
        let folder = p.is_dir() && !p.is_symlink();
        // a FIFO is not opened
        let odd = p.exists() && !p.is_file();
        let data = (!folder).then(|| match odd {
            true => b"(no file)".to_vec(),
            false => std::fs::read(&p).unwrap_or_default(),
        });
        out.push((name, mode, data));
        if folder {
            left(&p, base, out);
        }
    }
}

/// A temp folder: the test stage, and `w`, made anew for each side: the home, the handoff root `r`,
/// the watch folder `l`, the work folder `p`.
struct World {
    dir: PathBuf,
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// One call's words after `save-copy --sid SID --root @/r --log-dir @/l`; `@` is `w`.
type Step = Vec<String>;

fn step(words: &[&str]) -> Step {
    words.iter().map(|w| w.to_string()).collect()
}

/// A usual call: this nonce, file, writer and scope, then more words.
fn save(nonce: &str, from: &str, writer: &str, scope: &str, more: &[&str]) -> Step {
    let mut s = step(&[
        "--nonce", nonce, "--from", from, "--writer", writer, "--scope", scope,
    ]);
    s.extend(more.iter().map(|m| m.to_string()));
    s
}

impl World {
    fn new(tag: &str) -> World {
        let dir = common::fresh_dir(&format!("savecopy-{tag}"));
        let w = World {
            dir: std::fs::canonicalize(&dir).unwrap(),
        };
        copy(&repo().join("plugin"), &w.dir.join("stage"));
        for mark in [".store-test-stage", ".test-consent-home"] {
            put(&w.dir.join("stage").join(mark), b"");
        }
        w
    }

    fn command(&self, native: bool, words: &[String]) -> Command {
        let w = self.dir.join("w");
        let stage = self.dir.join("stage");
        let mut c = if native {
            Command::new(env!("CARGO_BIN_EXE_store"))
        } else {
            let mut c = Command::new("perl");
            c.arg(stage.join("helper/main.pl"));
            c
        };
        let head = [
            "save-copy",
            "--sid",
            SID,
            "--root",
            "@/r",
            "--log-dir",
            "@/l",
        ];
        // a call that gives its own words for these comes with `=` first
        let words: Vec<String> = match words.first() {
            Some(f) if f == "=" => words[1..].to_vec(),
            _ => head
                .iter()
                .map(|h| h.to_string())
                .chain(words.iter().cloned())
                .collect(),
        };
        let at = w.to_str().unwrap();
        c.args(words.iter().map(|a| a.replace('@', at)))
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", w.join("home"))
            .env("TZ", "Europe/Berlin")
            .env("STORE_PLUGIN_ROOT", &stage)
            .env("STORE_TEST_MODE", "1")
            .env("STORE_TEST_NOW", NOW)
            .env(
                "STORE_TEST_CLAUDE_PID",
                format!("{}:{STARTED}", std::process::id()),
            )
            // with STORE_HELPER=perl a hand-over to Perl is refused, so it shows as a difference
            .envs(native.then_some(("STORE_HELPER", "perl")))
            .current_dir(w.join("p"))
            .stdin(Stdio::null());
        c
    }

    /// Each call's answer, over the files made anew.
    fn run(
        &self,
        native: bool,
        files: &Files,
        steps: &[Step],
        make: &dyn Fn(&Path),
    ) -> Vec<Answer> {
        let w = self.dir.join("w");
        let _ = std::fs::remove_dir_all(&w);
        for d in ["home", "p", "r", "l"] {
            std::fs::create_dir_all(w.join(d)).unwrap();
        }
        let at = w.to_str().unwrap();
        for (p, data) in files {
            let data = match std::str::from_utf8(data) {
                Ok(t) => t.replace("@W@", at).into_bytes(),
                Err(_) => data.clone(),
            };
            put(&w.join(p), data);
        }
        make(&w);
        let one = |s: &Step| {
            let o = self.command(native, s).output().unwrap();
            let mut files = Vec::new();
            left(&w, &w, &mut files);
            let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            let code = o.status.code().unwrap_or(-1);
            (code, text(&o.stdout), text(&o.stderr), files)
        };
        steps.iter().map(one).collect()
    }

    /// Both sides give the same answers and leave the same files after every call. The native ones.
    fn same_with(
        &self,
        name: &str,
        files: &Files,
        steps: &[Step],
        make: &dyn Fn(&Path),
    ) -> Vec<Answer> {
        let p = self.run(false, files, steps, make);
        let n = self.run(true, files, steps, make);
        for (i, (n, p)) in n.iter().zip(&p).enumerate() {
            let what = format!("{name}, call {i} {:?}", steps[i]);
            assert_eq!(
                (n.0, &n.1, &n.2),
                (p.0, &p.1, &p.2),
                "{what} (native, perl)"
            );
            let names = |a: &Answer| a.3.iter().map(|f| (f.0.clone(), f.1)).collect::<Vec<_>>();
            assert_eq!(names(n), names(p), "{what}: files (native, perl)");
            for (a, b) in n.3.iter().zip(&p.3) {
                if a.2 != b.2 {
                    let t = |d: &Option<Vec<u8>>| {
                        String::from_utf8_lossy(d.as_deref().unwrap_or(b"")).into_owned()
                    };
                    panic!("{what}: {}\nnative {}\nperl   {}", a.0, t(&a.2), t(&b.2));
                }
            }
        }
        n
    }

    fn same(&self, name: &str, files: &Files, steps: &[Step]) -> Vec<Answer> {
        self.same_with(name, files, steps, &|_| {})
    }
}

fn brand() -> String {
    let b = std::fs::read_to_string(repo().join("brand.json")).unwrap();
    let rest = b.split("\"name\"").nth(1).unwrap();
    rest.split('"').nth(1).unwrap().to_string()
}

/// A whole summary in the plugin's form, with these ledger lines and next steps.
fn summary(nonce: &str, scope: &str, ledger: [&str; 3], next: &str) -> String {
    let b = brand();
    let [user, approvals, decisions] = ledger;
    format!(
        "\u{27ea}{b} v1 n={nonce} s={scope}\u{27eb}\n# LAB-1 \u{2014} caf\u{e9}\n## Resume here\nStatus: hard-blocked \u{b7} State: x\n\
         Step 1: `ls` \u{2014} for \"it\"\nGate: none\n## User constraints\n{user}\n## Approvals\n{approvals}\n## Decisions and do-not-re-raise\n\
         {decisions}\n## In flight\nnone\n## Live state\nnone\n## Open questions\nnone\n## Next steps\n{next}\n\u{27ea}/{b} n={nonce}\u{27eb}\n"
    )
}

fn plain(nonce: &str) -> String {
    let user = "- U-1: \"keep tests fast\" \u{2014} scope all\n- U-2: \"no friday\" \u{2014} scope deploys";
    let decisions = "- D-1: use jobs \u{2014} because cron is off\n- X-1: rejected a cache \u{2014} because stale";
    summary(
        nonce,
        "main",
        [user, "none", decisions],
        "1. Push it \u{b7} todo\n2. Wait for CI \u{b7} waits: job \u{b7} todo",
    )
}

fn record(nonce: &str, more: &str) -> (String, Vec<u8>) {
    let r = format!(
        "{{\"v\":1,\"nonce\":\"{nonce}\",\"session_id\":\"{SID}\",\"actor\":\"main\",\"agent_id\":null,\"trigger\":\"manual\",\
         \"channel\":\"classic\",\"tags\":[],\"ts\":\"2026-10-21T14:00:00+03:00\"{more}}}\n"
    );
    (format!("l/{SID}/dispatch/{nonce}.json"), r.into_bytes())
}

fn file(p: &str, data: impl Into<Vec<u8>>) -> (String, Vec<u8>) {
    (p.to_string(), data.into())
}

/// The one saved file whose name holds `part`.
fn saved<'a>(a: &'a Answer, part: &str) -> &'a str {
    let f =
        a.3.iter()
            .find(|f| f.0.contains("/compact/") && f.0.contains(part));
    let f = f.unwrap_or_else(|| panic!("no copy with {part}: {}{}", a.1, a.2));
    assert_eq!(f.1, 0o400, "{}", f.0);
    std::str::from_utf8(f.2.as_deref().unwrap()).unwrap()
}

#[test]
fn a_summary_is_saved_as_perl_saves_it() {
    let w = World::new("own");
    let t = plain(N1);
    let extra = format!("{t}a line of its own\n");
    let trailer = format!("{t}If you need specific details from before compaction (like x)\n");
    let files = vec![
        record(N1, ""),
        file("a", t.clone()),
        file("b", extra),
        file("c", trailer),
        file("d", t.replace("keep tests fast", "keep tests slow")),
        file(
            "e",
            format!("<analysis>\nx\n</analysis>\n\n<summary>\n{t}</summary>\n")
                .replace('\n', "\r\n"),
        ),
    ];
    let more: &[&str] = &["--tokens", "123456,7890", "--transcript", "@/t/x.jsonl"];
    let steps = [
        save(N1, "@/a", "mod", "main", more),
        save(N1, "@/a", "postcompact", "main", &[]),
        save(N1, "@/b", "mod", "main", &[]),
        save(N1, "@/c", "mod", "main", &[]),
        save(N1, "@/d", "mod", "main", &[]),
        save(N1, "@/e", "postcompact-fallback", "main", &[]),
        save("-", "@/a", "mod", "main", &["--tokens", ",5"]),
        save("-", "@/a", "mod", "unknown", &[]),
        save(N1, "@/a", "mod", "sub", &["--agent", "a1b2c3d4e5f6"]),
        save(N2, "@/a", "mod", "sub", &["--agent", "a1b2c3d4e5f6"]),
        save(N2, "@/a", "mod", "sub", &[]),
    ];
    let a = w.same("own form", &files, &steps);
    assert!(
        a[0].1.contains("VERDICT ok ") && a[0].1.contains("\nSaved copy: "),
        "{}",
        a[0].1
    );
    assert!(saved(&a[0], "-1a2b3c").contains("tokens_before: 123456\n"));
    let ends = [
        " sha-match\n",
        " sha-differs-trailer\n",
        " sha-match\n",
        " sha-differs\n",
    ];
    for (a, end) in a[1..5].iter().zip(ends) {
        assert!(a.1.ends_with(end), "{end}: {}", a.1);
    }

    // both classes of secrets, the spec's and the user's
    let key = format!("{}{}", "AKIA", "ABCDEFGHIJKLMNOP");
    let t = t.replace("keep tests fast", &format!("use {key} and hunter7"));
    let files = vec![
        record(N1, ""),
        file("a", t.clone()),
        file("b", format!("{t}more\n")),
    ];
    let steps = [
        save(N1, "@/a", "mod", "main", &[]),
        save(N1, "@/a", "mod", "main", &[]),
        save(N1, "@/b", "mod", "main", &[]),
    ];
    let a = w.same("secrets", &files, &steps);
    let copy = saved(&a[0], "-1a2b3c");
    assert!(
        !copy.contains(&key) && copy.contains("\nredacted: "),
        "{copy}"
    );
    let rules = "\"secret_extra_rules\":\"HARD:hunter[0-9];WARN:tests\"";
    let set = format!(
        "{{\"pluginConfigs\":{{\"{}@m\":{{\"options\":{{{rules}}}}}}}}}",
        brand()
    );
    let files = vec![
        record(N1, ""),
        file("a", t),
        file("home/.claude/settings.json", set),
    ];
    let steps = [
        save(N1, "@/a", "mod", "main", &[]),
        save(N2, "@/a", "mod", "main", &[]),
    ];
    let a = w.same("the user's secrets", &files, &steps);
    assert!(a[1].1.contains("not saved"), "{}", a[1].1);
    assert!(!saved(&a[0], "-1a2b3c").contains("hunter7"));
}

#[test]
fn a_text_of_another_form_is_a_pointer_as_in_perl() {
    let w = World::new("pointer");
    let t = plain(N1);
    let stub = |more: &str| {
        let sha = "ab".repeat(32);
        format!(
            "{{\"v\":1,\"summary\":\"not saved\",\"sha256\":\"{sha}\",\"chars\":812,\"shape\":\"prose\"{more}}}\n"
        )
    };
    let row = |s: &str| {
        format!("{{\"type\":\"user\",\"timestamp\":\"{s}\",\"message\":{{\"content\":\"x\"}}}}\n")
    };
    let mut files = vec![
        file("a", t.clone()),
        file(
            "prose",
            "<summary>\n1. Primary Request and Intent:\n secret words\n</summary>\n",
        ),
        file(
            "installed",
            "This session is being continued from x.\n\nSummary:\n# A\ntext \u{e9}\n",
        ),
        file("bytes", b"\xff\xfe not text\nSummary: \xc3\xa9\n".to_vec()),
        file("empty", ""),
        file("stub", stub(",\"native\":true,\"verdict\":\"native\"")),
        file(
            "stub2",
            stub(&format!(
                ",\"nonce\":\"{N1}\",\"marker_line\":\"1\",\"sentinel_from_end\":\"2\",\"sentinel_nonce\":\"{N1}\",\"scope\":\"main\""
            )),
        ),
        file(
            "stub3",
            stub(",\"unclosed\":false,\"marker_line\":3,\"nonce\":7"),
        ),
        file("nostub", "{\"v\":1,\"summary\":\"not saved\",}\n"),
        file("t/x.jsonl", row("2026-10-21T10:00:00.000Z")),
        file(&format!("t/x/subagents/agent-{}.jsonl", "ab12"), ""),
    ];
    let tp: &[&str] = &["--transcript", "@/t/x.jsonl"];
    let mut steps: Vec<Step> = Vec::new();
    for (i, f) in [
        "a",
        "prose",
        "installed",
        "bytes",
        "empty",
        "stub",
        "stub2",
        "stub3",
        "nostub",
    ]
    .iter()
    .enumerate()
    {
        let from = format!("@/{f}");
        let nonce = format!("{i}a2b3c4d");
        steps.push(save(&nonce, &from, "mod", "main", tp));
        steps.push(save(
            &nonce,
            &from,
            "postcompact",
            "main",
            &["--form", "native"],
        ));
        steps.push(save(
            "-",
            &from,
            "mod",
            "sub",
            &[
                "--agent",
                "ab12",
                "--form",
                "handoff",
                "--transcript",
                "@/t/x.jsonl",
            ],
        ));
        steps.push(save("-", &from, "mod", "unknown", tp));
    }
    let a = w.same("no record", &files, &steps);
    assert!(
        a[0].1.contains("\nSummary text: not saved; transcript "),
        "{}",
        a[0].1
    );
    let copy = saved(&a[1], "-0a2b3c");
    assert!(
        copy.contains("summary_text: not saved") && !copy.contains("tests"),
        "{copy}"
    );

    // a record of Claude Code's own form, of the mod, of a sub-agent
    files.push(record(
        N1,
        ",\"tags\":[\"native\"],\"channel\":\"mod-hook\",\"trigger\":\"plugin\"",
    ));
    files.push(record(
        N2,
        ",\"agent_id\":\"ab12\",\"channel\":\"mod-self\"",
    ));
    files.push(record(N3, ",\"channel\":null"));
    let alive = |ts: &str, pid: &str, start: &str| {
        format!("{{\"pid\":{pid},\"pid_lstart\":{start},\"ts\":\"{ts}\"}}")
    };
    let me = std::process::id().to_string();
    let started = format!("\"{STARTED}\"");
    let steps = [
        save(N1, "@/a", "mod", "main", tp),
        save(N2, "@/a", "mod", "sub", tp),
        save(N3, "@/a", "mod", "main", tp),
        save(N1, "@/prose", "mod", "main", &["--form", "handoff"]),
    ];
    for (ts, pid, start) in [
        ("2026-10-21T13:00:00+03:00", me.as_str(), started.as_str()),
        ("2026-10-21T12:00:00+03:00", &me, "null"),
        ("2026-10-21T13:00:00+03:00", "1", "null"),
        (
            "2026-10-21T13:00:00+03:00",
            &me,
            "\"Mon Oct 19 14:05:12 2026\"",
        ),
        ("none", &me, "null"),
    ] {
        let mut files = files.clone();
        files.push(file(
            &format!("l/{SID}/mod-alive.json"),
            alive(ts, pid, start),
        ));
        w.same("records", &files, &steps);
    }
}

#[test]
fn a_dropped_ledger_line_comes_back_as_in_perl() {
    let w = World::new("ledger");
    let first = plain(N1);
    let less = summary(
        N2,
        "main",
        ["none stated", "none", "- D-2: other \u{2014} because it is"],
        "1. x \u{b7} todo",
    );
    let other = summary(
        N3,
        "main",
        [
            "- U-1: \"another thing entirely\" \u{2014} scope no",
            "none",
            "Superseded: D-1 by D-4 (2026-01-01)",
        ],
        "",
    );
    let handoff = |date: &str, more: &str| {
        format!(
            "---\nkind: handoff\nsession_id: {SID}\ndate: {date}\n{more}---\n# T\n## User constraints\n- U-9: \"from the handoff\" \u{2014} scope y\n\
             ## Decisions and do-not-re-raise\n- D-8: h \u{2014} because z\n"
        )
    };
    let mut files = vec![
        record(N1, ""),
        record(N2, ""),
        record(N3, ""),
        file("a", first),
        file("b", less),
        file("c", other),
    ];
    let steps = [
        save(N1, "@/a", "mod", "main", &[]),
        save(N2, "@/b", "mod", "main", &[]),
        save(N3, "@/c", "mod", "main", &[]),
        save(N2, "@/b", "mod", "main", &[]),
    ];
    let a = w.same("chain", &files, &steps);
    let copy = saved(&a[1], "-5e6f7a");
    assert!(
        copy.contains("ledger_carried: \"4 lines") && copy.contains("keep tests fast"),
        "{copy}"
    );
    assert!(a[3].1.ends_with(" sha-match\n"), "{}", a[3].1);
    for (date, more) in [
        ("2026-10-21T14:05:12+03:00", ""),
        ("2026-10-20T14:05:12+03:00", ""),
        ("2026-10-22T14:05:12+03:00", "imported_from: /x\n"),
        ("2026-10-22T14:05:12+03:00", "export: repo\n"),
    ] {
        let name = format!("r/p/general/2026-10-21_10-00-00_{}_x.md", &SID[..8]);
        files.push((name, handoff(date, more).into_bytes()));
        w.same("handoff", &files, &steps);
        files.pop();
    }
    // fields that are a list or an object, in a handoff and in the copy before: each is a value that is
    // no word, never a missing one
    let own = |a: &Answer| -> String {
        let copy = a.3.iter().find(|f| f.0.ends_with("-5e6f7a.md")).unwrap();
        String::from_utf8_lossy(copy.2.as_deref().unwrap()).into_owned()
    };
    for (more, back) in [
        ("imported_from: [\"repo:other.md\"]\n", false),
        ("imported_from: {}\n", false),
        ("imported_from: \"\"\n", true),
        ("imported_from: true\n", false),
        ("export: [\"repo\"]\n", true),
        ("export: \"repo\"\n", false),
        ("nonce: [1]\nverdict: [2]\n", true),
    ] {
        let name = format!("r/p/general/2026-10-21_10-00-00_{}_x.md", &SID[..8]);
        files.push((
            name,
            handoff("2026-10-22T14:05:12+03:00", more).into_bytes(),
        ));
        let a = w.same(more, &files, &steps[1..2]);
        assert_eq!(own(&a[0]).contains("from the handoff"), back, "{more}");
        files.pop();
    }
    let copy = |n: u32, date: &str, more: &str, line: &str| {
        let name = format!(
            "r/p/general/compact/2026-10-21_10-00-0{n}_{}_c{n}-{n}{n}{n}{n}{n}{n}.md",
            &SID[..8]
        );
        let body = format!(
            "# T\n## User constraints\n- {line} \u{2014} scope y\n## Decisions and do-not-re-raise\n"
        );
        let front =
            format!("kind: compact-summary\nsession_id: {SID}\nactor: main\ndate: {date}\n{more}");
        file(&name, format!("---\n{front}---\n{body}"))
    };
    for (more, old) in [
        ("verdict: [\"truncated\"]\n", true),
        ("verdict: {}\n", true),
        ("verdict: truncated\n", true),
        ("", false),
        ("verdict: ok\nnonce: [\"5e6f7a8b\"]\n", false),
        ("verdict: ok\nredacted: [\"1 (x); sha256 y\"]\n", false),
        ("verdict: ok\nledger_carried: [\"x\"]\n", false),
        (
            "verdict: ok\nsummary_text: not saved\nsummary_sha256: {}\n",
            false,
        ),
        ("verdict: ok\nactor: [\"main\"]\n", true),
        ("verdict: ok\nsession_id: [1]\n", true),
        ("verdict: ok\ndate: [1]\n", true),
    ] {
        let n = files.len();
        files.push(copy(
            1,
            "2026-10-21T10:00:01+03:00",
            "verdict: ok\n",
            "U-7: \"the older line\"",
        ));
        files.push(copy(
            2,
            "2026-10-21T10:00:02+03:00",
            more,
            "U-8: \"the newer line\"",
        ));
        let a = w.same(more, &files, &steps[1..2]);
        assert_eq!(own(&a[0]).contains("the older line"), old, "{more}");
        files.truncate(n);
    }
    // the legacy root, an unshaped copy between, a pinned bucket and a lineage
    files.push(file(
        &format!("r/.sessions/{SID}.json"),
        "{\"bucket\":\"q/LAB-7\"}",
    ));
    let line = "{\"previous_session_id\":\"aaaaaaaa-1111-4222-8333-444455556666\",\"lineage_reason\":\"clear\"}\n";
    files.push(file(&format!("r/.sessions/{SID}.lineage.json"), line));
    let steps = [
        steps[0].clone(),
        save("-", "@/x", "mod", "main", &[]),
        steps[1].clone(),
        steps[2].clone(),
    ];
    files.push(file("x", "no marker\n"));
    w.same("pinned", &files, &steps);
}

#[test]
fn a_raw_summary_in_pending_is_settled_as_in_perl() {
    let w = World::new("stash");
    let t = plain(N1);
    let key = format!("{}{}", "AKIA", "ABCDEFGHIJKLMNOP");
    let own = |f: &str| format!("l/{SID}/pending/{f}");
    let from = |f: &str| format!("@/l/{SID}/pending/{f}");
    let mod_md = format!("{N1}.mod.md");
    let base = vec![record(N1, ""), file("a", t.clone())];
    let first = save(N1, "@/a", "mod", "main", &[]);
    let second = save(N1, &from(&mod_md), "mod", "main", &[]);
    let texts: Vec<(&str, String)> = vec![
        ("the same", t.clone()),
        ("another", t.replace("tests fast", &key)),
        ("a trailer", format!("{t}one more line\n")),
        (
            "after the close",
            format!("<summary>\n{t}</summary>\nmy words {key}\n"),
        ),
        (
            "both",
            format!("<summary>\n{t}one more\n</summary>\nmy words\n"),
        ),
        ("not ours", "just words\n".into()),
    ];
    for (name, text) in &texts {
        let mut files = base.clone();
        files.push(file(&own(&mod_md), text.clone()));
        w.same(
            name,
            &files,
            &[first.clone(), second.clone(), second.clone()],
        );
        w.same(name, &files, std::slice::from_ref(&second));
        // names that are taken, and a file that is a link
        files.push(file(&own(&format!("{N1}.mod.mismatch.md")), "old"));
        files.push(file(&own(&format!("{N1}.mod-2.mismatch.md")), "old"));
        let a = w.same(name, &files, &[first.clone(), second.clone()]);
        if *name == "another" {
            let kept = a[1]
                .3
                .iter()
                .find(|f| f.0.ends_with(".mod-3.mismatch.md"))
                .unwrap();
            assert!(!String::from_utf8_lossy(kept.2.as_deref().unwrap()).contains(&key));
        }
    }
    // the hook's own: `--from -`
    let meta = |m: &str| {
        format!("{{\"nonce\":\"{N1}\",\"native\":true,\"transcript\":\"/t/\u{e9}.jsonl\"{m}}}\n")
    };
    let md = own("1a2b3c.post.md");
    let json = own("1a2b3c.post.json");
    let left = [
        save(N1, "-", "mod", "main", &[]),
        save(N1, "-", "mod", "main", &[]),
        save("-", "-", "mod", "main", &[]),
    ];
    for (m, text) in [
        (meta(""), Some("words")),
        (meta(",\"native\":false"), Some("words")),
        (meta(",\"nonce\":\"5e6f7a8b\""), Some("words")),
        (meta(""), None),
        ("{".into(), Some("words")),
    ] {
        let mut files = vec![file(&json, m)];
        files.extend(text.map(|t| file(&md, t)));
        w.same("the hook's", &files, &left);
    }
    // which hook's summary a file under the nonce is
    let post = |ts: &str, more: &str| format!("{{\"ts\":\"{ts}\"{more}}}\n");
    let deferred = format!(",\"deferred\":\"{N1}\"");
    let steps = [
        save(N1, "@/x", "postcompact", "main", &[]),
        save(N1, "@/y", "mod", "main", &[]),
        save(N1, "@/a", "mod", "main", &[]),
        save(N1, "@/y", "mod", "main", &["--form", "native"]),
    ];
    for metas in [
        vec![post("2026-10-21T14:00:00+03:00", &deferred)],
        vec![post(
            "2026-10-21T14:00:00+03:00",
            &format!("{deferred},\"unsure\":true"),
        )],
        vec![
            post("2026-10-21T14:00:00+03:00", &deferred),
            post("2026-10-21T14:01:00+03:00", ""),
        ],
        vec![
            post("2026-10-21T14:00:00+03:00", &deferred),
            post("2026-10-21T14:01:00+03:00", ",\"nonce\":\"5e6f7a8b\""),
        ],
        vec![
            post("2026-10-21T14:00:00+03:00", &deferred),
            post("bad", ""),
            "[".into(),
        ],
        // a nonce that is a list is one, and no other's
        vec![post(
            "2026-10-21T14:00:00+03:00",
            &format!("{deferred},\"nonce\":[]"),
        )],
        vec![
            post("2026-10-21T14:00:00+03:00", &deferred),
            post("2026-10-21T14:01:00+03:00", ",\"nonce\":{}"),
        ],
        vec![post("2026-10-21T14:00:00+03:00", ",\"deferred\":[1]")],
    ] {
        let mut files = base.clone();
        files.extend([file("x", "one\n"), file("y", "two\n")]);
        for (i, m) in metas.into_iter().enumerate() {
            files.push(file(&own(&format!("00000{i}.post.json")), m));
        }
        w.same("one hook", &files, &steps);
    }
}

#[test]
fn a_call_that_cannot_save_says_so_as_perl() {
    let w = World::new("refused");
    let files = vec![record(N1, ""), file("a", plain(N1)), file("d/x", "")];
    let ok = save(N1, "@/a", "mod", "main", &[]);
    let with = |k: &str, v: &str| {
        let mut s = ok.clone();
        let at = s.iter().position(|x| x == k);
        match at {
            Some(i) => s[i + 1] = v.into(),
            None => s.extend([k.to_string(), v.to_string()]),
        }
        s
    };
    let without = |k: &str| {
        let i = ok.iter().position(|x| x == k).unwrap();
        [&ok[..i], &ok[i + 2..]].concat()
    };
    let mut steps = vec![
        with("--nonce", "xyz"),
        with("--nonce", "1A2B3C4D"),
        with("--writer", "me"),
        with("--scope", "all"),
        with("--form", "other"),
        with("--tokens", "1"),
        with("--tokens", "a,b"),
        with("--from", "@/none"),
        with("--from", "@/d"),
        with("--from", "-"),
        with("--bogus", "1"),
        step(&["=", "save-copy", "--nonce", N1]),
        step(&["=", "save-copy", "--sid", "bad/sid"]),
    ];
    steps.extend(["--nonce", "--from", "--writer", "--scope"].map(without));
    let a = w.same("usage", &files, &steps);
    assert!(
        a.iter().all(|a| a.0 == 64 || a.1 == "REFUSED: no-stash\n"),
        "{a:?}"
    );

    let own = |root: &str, log: &str| {
        let mut s = step(&[
            "=",
            "save-copy",
            "--sid",
            SID,
            "--root",
            root,
            "--log-dir",
            log,
        ]);
        s.extend(ok.clone());
        s
    };
    let git = |w: &Path| {
        for args in [
            &["init", "-q"][..],
            &["checkout", "-q", "-b", "feature/LAB-42-x"],
        ] {
            let o = Command::new("git")
                .args(args)
                .current_dir(w.join("p"))
                .env("HOME", w)
                .output();
            assert!(o.unwrap().status.success());
        }
    };
    let steps = [
        own("@/p/in", "@/l"),
        own("@/r", "@/p/in"),
        own("rel", "@/l"),
        own("@/r", "rel"),
    ];
    let a = w.same_with("roots", &files, &steps, &git);
    assert_eq!(a[0].0, 3, "{a:?}");
    assert!(a[0].1.contains("\nREFUSED: "), "{}", a[0].1);
    // a ticket of the branch, a commit, a work folder with a name outside ASCII
    let commit = |w: &Path| {
        git(w);
        let o = Command::new("git")
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@example.invalid",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "x",
            ])
            .env("GIT_AUTHOR_DATE", NOW)
            .env("GIT_COMMITTER_DATE", NOW)
            .env("HOME", w)
            .current_dir(w.join("p"))
            .output();
        assert!(o.unwrap().status.success());
        std::fs::create_dir_all(w.join("caf\u{e9}")).unwrap();
    };
    let steps = [
        ok.clone(),
        save(
            N2,
            "@/a",
            "mod",
            "sub",
            &["--cwd", "@/caf\u{e9}", "--agent", "\u{e9}1"],
        ),
        save("-", "@/a", "mod", "main", &["--cwd", "@/none"]),
    ];
    let a = w.same_with("a repository", &files, &steps, &commit);
    assert!(saved(&a[0], "-1a2b3c").contains("branch: feature/LAB-42-x"));
    // folders that cannot be written
    let closed = |w: &Path| {
        let d = w.join("r/p");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o500)).unwrap();
    };
    let a = w.same_with("a closed root", &files, std::slice::from_ref(&ok), &closed);
    assert!(a[0].1.ends_with("REFUSED: write-error\n"), "{}", a[0].1);
    let _ = std::fs::set_permissions(w.dir.join("w/r/p"), std::fs::Permissions::from_mode(0o700));
    // the reason is read from the error's text, which has the path in it
    let taken = |w: &Path| put(&w.join("lock-timeout/p/general/compact"), "a file");
    let steps = [own("@/lock-timeout", "@/l")];
    let a = w.same_with("a path with the word", &files, &steps, &taken);
    assert!(a[0].1.ends_with("REFUSED: lock-timeout\n"), "{}", a[0].1);
}

/// With no spec a stub is still a pointer's facts, as nothing of a text is read; any other text is the
/// spec's error.
#[test]
fn a_stub_needs_no_spec() {
    let w = World::new("nospec");
    std::fs::remove_file(w.dir.join("stage/assets/handoff-spec.json")).unwrap();
    let stub = |more: &str| {
        let sha = "ab".repeat(32);
        format!("{{\"v\":1,\"summary\":\"not saved\",\"sha256\":\"{sha}\",\"chars\":812{more}}}\n")
    };
    let files = vec![
        file("native", stub(",\"native\":true")),
        file("judged", stub(",\"verdict\":\"unshaped\"")),
        file("prose", stub("")),
        file("a", plain(N1)),
    ];
    let steps: Vec<Step> = ["native", "native", "judged", "prose", "a"]
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let n = ["1a2b3c4d", "1a2b3c4d", "2a2b3c4d", "3a2b3c4d", "4a2b3c4d"][i];
            save(
                n,
                &format!("@/{f}"),
                "mod",
                "main",
                &["--transcript", "@/t.jsonl"],
            )
        })
        .collect();
    let a = w.same("no spec", &files, &steps);
    assert!(saved(&a[0], "-1a2b3c").contains("summary_text: not saved"));
    assert_eq!(a[4].0, 70);
}

#[test]
fn files_that_are_there_already_read_as_in_perl() {
    let w = World::new("there");
    let t = plain(N1);
    let sha8 = &SID[..8];
    let dir = "r/p/general/compact";
    let ok = save(N1, "@/a", "mod", "main", &[]);
    let none = save("-", "@/x", "mod", "main", &[]);
    let front = |more: &str| {
        format!(
            "---\nkind: compact-summary\nsession_id: {SID}\nactor: main\ndate: 2026-10-21T10:00:00+03:00\n{more}---\n"
        )
    };
    let bodies = [
        "broken\n".to_string(),
        String::new(),
        front("nonce: 1a2b3c4d\nwriter: postcompact-fallback\nverdict: truncated\n") + &t,
        front("nonce: 1a2b3c4d\nwriter: postcompact\n") + "other\n",
        front("nonce: 1a2b3c00\n") + &t,
        front("nonce: 1a2b3c4d\n").replace(SID, "ffffffff-1111-4222-8333-444455556666") + &t,
        front(
            "nonce: 1a2b3c4d\nverdict: native\nsummary_text: not saved\nsummary_sha256: 00\ntranscript_path: \"/t/x\"\n",
        ) + "p\n",
        front("nonce: 1a2b3c4d\nverdict: [\"x\"]\nredacted: \"1 (x); sha256 zz\"\n") + "\n",
        front("nonce: \"1a2b3c4d\ndate\n"),
        // a list or an object is a value: defined, and equal to nothing
        front("nonce: 1a2b3c4d\nverdict: unshaped\nsummary_text: not saved\nsummary_sha256: []\n")
            + "p\n",
        front("nonce: 1a2b3c4d\nverdict: unshaped\nsummary_text: not saved\n") + "p\n",
        front("nonce: []\nverdict: ok\n") + &t,
        front("nonce: [\"1a2b3c4d\"]\n") + "words\n",
        front("nonce: 1a2b3c4d\nwriter: [\"postcompact\"]\nverdict: truncated\n") + "other\n",
        front("nonce: 1a2b3c4d\nwriter: postcompact\nverdict: {\"a\":1}\n") + "other\n",
        front("nonce: 1a2b3c4d\nsummary_text: [\"not saved\"]\nsummary_sha256: 00\n") + "p\n",
        front(
            "nonce: 1a2b3c4d\nsummary_text: not saved\nsummary_sha256: 00\ntranscript_path: [\"/t\"]\n",
        ) + "p\n",
        front("nonce: 1a2b3c4d\n").replace(SID, "[\"x\"]") + &t,
    ];
    for b in &bodies {
        let mut files = vec![record(N1, ""), file("a", t.clone()), file("x", "words\n")];
        for id in ["1a2b3c", "hd9c5d"] {
            files.push(file(
                &format!("{dir}/2026-10-21_10-00-00_{sha8}_c1-{id}.md"),
                b.clone(),
            ));
        }
        w.same(
            "there",
            &files,
            &[
                ok.clone(),
                none.clone(),
                save(N1, "@/x", "postcompact", "main", &[]),
            ],
        );
    }
    // a lock record that another process left
    let locks = [
        "{".to_string(),
        "{\"sid\":\"x\",\"actor\":\"main\",\"pid\":999999,\"pid_lstart\":null,\"host\":\"@H@\",\"ts\":\"2026-10-21T10:00:00+03:00\"}\n".into(),
    ];
    let host = Command::new("perl")
        .args(["-MSys::Hostname", "-e", "print hostname"])
        .output()
        .unwrap();
    let host = String::from_utf8(host.stdout).unwrap();
    for l in locks {
        let files = vec![
            record(N1, ""),
            file("a", t.clone()),
            file(&format!("l/{SID}/seq.lock"), l.replace("@H@", &host)),
        ];
        w.same("a lock", &files, std::slice::from_ref(&ok));
    }
}

/// What a killed call left beside the copies: the name lock::write_excl gives a new file is no copy to
/// either helper, so both number the next copy alike, whichever saved before. A name that starts as a
/// copy's counts, whatever its end, as in Perl.
#[test]
fn a_file_left_by_a_killed_save_is_counted_as_perl_counts_it() {
    let w = World::new("left");
    let sha8 = &SID[..8];
    let dir = "r/p/general/compact";
    let name = |n: u32, end: &str| format!("2026-10-21_10-00-00_{sha8}_c{n}-{end}");
    let t = |n: &str| file(n, plain(n));
    let steps = [N1, N2].map(|n| save(n, &format!("@/{n}"), "mod", "main", &[]));
    for (what, left, first) in [
        (
            "staged",
            format!(".{}", name(2, "bbbbbb.md.tmp-4242-0f3a")),
            2,
        ),
        ("another end", name(2, "bbbbbb.md.tmp-4242-0f3a"), 3),
        ("a folder's file", name(2, "x"), 3),
    ] {
        let files = vec![
            record(N1, ""),
            record(N2, ""),
            t(N1),
            t(N2),
            file(&format!("{dir}/{}", name(1, "aaaaaa.md")), "x"),
            file(&format!("{dir}/{left}"), "x"),
        ];
        let a = w.same(what, &files, &steps);
        for (i, a) in a.iter().enumerate() {
            let c = format!("_{sha8}_c{}-", first + i);
            let own = a.3.iter().filter(|f| f.0.contains(&c) && f.1 == 0o400);
            assert_eq!(own.count(), 1, "{what}: {c}");
        }
    }
}

/// A FIFO with a handoff's name in a bucket is passed over, never opened.
#[test]
fn a_handoff_that_is_no_file_is_not_opened() {
    use std::os::unix::fs::OpenOptionsExt;
    use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
    let w = World::new("fifo");
    let fifo = format!("r/p/general/2026-10-21_10-00-00_{}_topic.md", &SID[..8]);
    let make = |w: &Path| {
        let p = w.join(&fifo);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        assert!(Command::new("mkfifo").arg(&p).status().unwrap().success());
    };
    let files = vec![record(N1, ""), file("a", plain(N1))];
    let (done, met) = (AtomicBool::new(false), AtomicBool::new(false));
    std::thread::scope(|s| {
        let _end = common::SetAtEnd(&done);
        // opens only while a reader waits, and lets it go on
        s.spawn(|| {
            while !done.load(SeqCst) {
                let mut o = std::fs::OpenOptions::new();
                o.write(true).custom_flags(libc::O_NONBLOCK);
                if o.open(w.dir.join("w").join(&fifo)).is_ok() {
                    met.store(true, SeqCst);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        w.same_with(
            "a FIFO",
            &files,
            &[save(N1, "@/a", "mod", "main", &[])],
            &make,
        );
    });
    assert!(!met.load(SeqCst), "a call opened the FIFO");
}

#[test]
fn the_case_files_summaries_are_saved_as_perl_saves_them() {
    let w = World::new("texts");
    let texts = summaries();
    let mut files: Files = Vec::new();
    let mut steps = Vec::new();
    let mut seen = BTreeSet::new();
    for (i, t) in texts.iter().step_by(97).enumerate() {
        let name = format!("s/{i}");
        steps.push(save(
            "-",
            &format!("@/{name}"),
            ["mod", "postcompact"][i % 2],
            SCOPES[i % 3],
            &[],
        ));
        // the record each marker names, so that the text is ours
        for m in String::from_utf8_lossy(t).split(" n=").skip(1) {
            if m.len() > 8
                && m.is_char_boundary(8)
                && m[..8].bytes().all(|c| c.is_ascii_hexdigit())
                && seen.insert(m[..8].to_string())
            {
                files.push(record(&m[..8], ""));
            }
        }
        files.push((name, t.clone()));
    }
    assert!(steps.len() > 30, "{}", steps.len());
    let a = w.same("texts", &files, &steps);
    let own = a.last().unwrap().3.iter().filter(|f| {
        f.0.contains("/compact/")
            && f.2
                .as_deref()
                .is_some_and(|d| !String::from_utf8_lossy(d).contains("summary_text: not saved"))
    });
    assert!(own.count() > 5);
}

#[test]
fn a_copy_gets_its_agents_name_as_in_perl() {
    let w = World::new("attribute");
    let at = |p: &str| w.dir.join("w").join(p).to_str().unwrap().to_string();
    let sha8 = &SID[..8];
    let dir = "r/p/general/compact/subagents";
    let front = |more: &str| {
        format!(
            "---\nkind: subagent-summary\nsession_id: {SID}\n{more}---\nbody \u{e9}\n---\nmore\n"
        )
    };
    let name = |id: &str| format!("{dir}/2026-10-21_10-00-00_{sha8}_c1-{id}.md");
    let files = vec![
        file(
            &name("aaaaaa"),
            front("actor: sub-unknown\ncompaction_seq: 1\nwriter: mod\n"),
        ),
        file(
            &name("bbbbbb"),
            front("actor: sub-unknown\nbucket: \"caf\u{e9}\"\n"),
        ),
        file(&name("cccccc"), front("actor: main\n")),
        file(&name("dddddd"), "no block\n"),
        file(&name("eeeeee"), "---\nactor: sub-unknown\n---\n"),
        file(&format!("{dir}/x.md"), front("actor: sub-unknown\n")),
        file(
            &format!("{dir}/2026-10-20_10-00-00_{sha8}-aa1b2c3d4_c1-ffffff.md"),
            front(""),
        ),
        file(
            &format!("r/p/general/compact/2026-10-21_10-00-00_{sha8}_c1-aaaaaa.md"),
            front("actor: sub-unknown\n"),
        ),
        file(
            &format!("{dir}/2026-10-21_10-00-00_{sha8}-aab_c1-abcdef.md"),
            "taken",
        ),
        file(&name("abcdef"), front("actor: sub-unknown\n")),
        file(
            &name("abc123"),
            front("actor: sub-unknown\n").replace(SID, "[\"x\"]"),
        ),
        file(&name("abc456"), front("actor: [\"sub-unknown\"]\n")),
    ];
    let make = || {
        let _ = std::fs::remove_dir_all(w.dir.join("w"));
        for (p, d) in &files {
            put(&w.dir.join("w").join(p), d);
        }
        std::fs::create_dir_all(w.dir.join("w/home")).unwrap();
    };
    let call = |p: &str, agent: &str| -> Call {
        let a = [&at("r"), &at("l"), SID, &at(p), agent, "a"];
        (
            "attribute",
            a.iter().map(|a| a.as_bytes().to_vec()).collect(),
        )
    };
    let calls: Vec<Call> = vec![
        call(&name("aaaaaa"), "a1b2c3d4e5"),
        call(&name("aaaaaa"), "a1b2c3d4e5"),
        call(&name("bbbbbb"), "a1b2c3d4e5"),
        call(&name("bbbbbb"), ""),
        call(&name("bbbbbb"), "-x"),
        call(&name("cccccc"), "ab"),
        call(&name("dddddd"), "ab"),
        call(&name("eeeeee"), "ab"),
        call(&format!("{dir}/x.md"), "ab"),
        call(
            &format!("r/p/general/compact/2026-10-21_10-00-00_{sha8}_c1-aaaaaa.md"),
            "ab",
        ),
        call(&name("abcdef"), "ab"),
        call(&name("abc123"), "ab"),
        call(&name("abc456"), "ab"),
    ];
    let pid = format!("{}:{STARTED}", std::process::id());
    let home = at("home");
    for corrupt in ["0", "1"] {
        let env = [
            ("HOME", home.as_str()),
            ("TZ", "Europe/Berlin"),
            ("STORE_TEST_NOW", NOW),
            ("STORE_TEST_CLAUDE_PID", &pid),
            ("STORE_TEST_FILL_CORRUPT", corrupt),
        ];
        // the files a side left are looked at as the other one starts, and at the end
        let seen = std::cell::RefCell::new(Vec::new());
        let look = || {
            let mut l = Vec::new();
            left(&w.dir.join("w"), &w.dir.join("w"), &mut l);
            seen.borrow_mut().push(l);
        };
        let n = same_over(&calls, &env, &|| {
            look();
            make();
        });
        look();
        let seen = seen.borrow();
        assert_eq!(seen[1], seen[2], "files (perl, native)");
        assert_eq!(n[0].contains("\"seq\""), corrupt == "0", "{}", n[0]);
    }
}
