//! Step 5's own check (native/README.md "Each step's check"): timefmt and proc::ident through
//! the binary's `__test timefmt` and `__test proc_ident`, against Perl's util.pm and
//! identity.pm (plugin/helper/lib, `perl -e`) and against `ps`, on the OS the test runs on:
//! macOS here, Linux in a container (the musl build of this test binary; it needs perl and
//! procps' ps, which node:20 has).
//!
//! - Time formats: iso (with and without ms), stamp, file_stamp, day, hhmm over 19 zones (DST
//!   gaps and repeats, 30 and 45 minute offsets, Lord Howe's 30 minute DST, an empty and an
//!   unknown TZ, POSIX TZ strings) and a few hundred epochs each; parse_iso and lstart_epoch over
//!   local times in skipped and repeated hours and malformed text. Native and Perl must agree
//!   line for line, where both use this OS's C library for local time; on Linux the differences
//!   src/timefmt.rs lists are told apart and each is checked for what it claims.
//! - stamp and iso where a local time repeats with the same isdst (a zone lowering its standard
//!   offset, the end of local mean time): the native against `date` on each OS (the instant's
//!   offset with musl and glibc's date; macOS's own %z), and against Perl on macOS.
//! - util::now under STORE_TEST_NOW.
//! - Start times: every process `ps` lists, against `LC_ALL=C ps -o lstart=` (macOS; Linux's
//!   /proc field 22, what procps reads), and sleepers, pid 1, pid 0, the test process and its
//!   parent against Perl's identity::start_time (field 22 since bfaccb3; src/proc/ident.rs's
//!   unit test checks identity.pm's pattern).
//! - The parent walk's (ppid, comm) against `ps -o ppid=,comm=` for the user's own processes
//!   (macOS) or Perl's _parent_and_comm (Linux); on macOS also every byte in argv[0], a zombie
//!   and pid 1 (another user's: `(launchd)`); claude_pid, alive (with and without the
//!   STORE_TEST_CLAUDE_PID seam, malformed seams, alive before and after claude_pid) and host
//!   against Perl.
//! - Locale: LANG, LC_ALL and LC_TIME set to German and French. Where Perl's text has C names
//!   (macOS; Linux without those locales installed) both must agree; where Perl's names are
//!   localized (a glibc Linux with the locale installed), the native must write C names, the
//!   documented difference (src/proc/ident.rs, LINUX_LOCALE_NAMES).
//! - With the `tzdb-host` feature (`cargo test --features tzdb-host`; tools/check native runs
//!   it), the binary reads every TZ value through timefmt's Windows zone code (jiff's bundled
//!   database, W-TIME) on unix, and the same Perl comparisons check that code. Its documented
//!   differences from the C library Perl uses (src/timefmt.rs) are told apart and each is
//!   checked for what it claims: the instant's offset where macOS's %z prints today's
//!   (`INSTANT_OFFSET`), and mktime's pick in a skipped or repeated hour (`libc_choice`).
#![cfg(unix)]

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

fn bin() -> String {
    env!("CARGO_BIN_EXE_store").to_string()
}

/// The repo folder above native/, read at run time: cargo test sets CARGO_MANIFEST_DIR when it
/// runs this binary (tools/native-linux sets it in its container), so a binary reused from
/// another checkout that shares the target folder still reads this checkout's files.
fn repo() -> std::path::PathBuf {
    #[allow(clippy::disallowed_methods)] // a test's own setting, not the helper's environment
    let dir = std::env::var_os("CARGO_MANIFEST_DIR");
    std::path::PathBuf::from(dir.unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into())).join("..")
}

fn lib() -> String {
    repo().join("plugin/helper/lib").display().to_string()
}

// ---------------------------------------------------------------- a small JSON reader

#[derive(Clone, Debug, PartialEq)]
enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(BTreeMap<String, J>),
}

impl J {
    fn get(&self, k: &str) -> Option<&J> {
        match self {
            J::Obj(m) => m.get(k),
            _ => None,
        }
    }
    /// The Perl reference's text for a value: strings as they are, numbers as numbers,
    /// undef for null.
    fn text(&self) -> String {
        match self {
            J::Null => "\u{1}undef".into(),
            J::Bool(b) => (if *b { "1" } else { "0" }).into(),
            J::Num(n) => fmt_num(*n),
            J::Str(s) => s.clone(),
            other => format!("{other:?}"),
        }
    }
}

fn fmt_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

struct P<'a> {
    s: &'a [u8],
    i: usize,
}

impl P<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn val(&mut self) -> J {
        self.ws();
        match self.s[self.i] {
            b'n' => {
                self.i += 4;
                J::Null
            }
            b't' => {
                self.i += 4;
                J::Bool(true)
            }
            b'f' => {
                self.i += 5;
                J::Bool(false)
            }
            b'"' => J::Str(self.string()),
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                loop {
                    self.ws();
                    if self.s[self.i] == b']' {
                        self.i += 1;
                        break;
                    }
                    v.push(self.val());
                    self.ws();
                    if self.s[self.i] == b',' {
                        self.i += 1;
                    }
                }
                J::Arr(v)
            }
            b'{' => {
                self.i += 1;
                let mut m = BTreeMap::new();
                loop {
                    self.ws();
                    if self.s[self.i] == b'}' {
                        self.i += 1;
                        break;
                    }
                    let k = self.string();
                    self.ws();
                    self.i += 1; // :
                    let v = self.val();
                    m.insert(k, v);
                    self.ws();
                    if self.s[self.i] == b',' {
                        self.i += 1;
                    }
                }
                J::Obj(m)
            }
            _ => {
                let st = self.i;
                while self.i < self.s.len()
                    && matches!(
                        self.s[self.i],
                        b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9'
                    )
                {
                    self.i += 1;
                }
                J::Num(
                    std::str::from_utf8(&self.s[st..self.i])
                        .unwrap()
                        .parse()
                        .unwrap(),
                )
            }
        }
    }
    fn string(&mut self) -> String {
        self.i += 1;
        let mut out: Vec<u16> = Vec::new();
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let c = self.s[self.i];
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = self.s[self.i];
                    self.i += 1;
                    let ch = match e {
                        b'n' => '\n' as u16,
                        b't' => '\t' as u16,
                        b'r' => '\r' as u16,
                        b'b' => 8,
                        b'f' => 12,
                        b'u' => {
                            let h = std::str::from_utf8(&self.s[self.i..self.i + 4]).unwrap();
                            self.i += 4;
                            u16::from_str_radix(h, 16).unwrap()
                        }
                        other => other as u16,
                    };
                    flush(&mut bytes, &mut out);
                    out.push(ch);
                }
                _ => bytes.push(c),
            }
        }
        flush(&mut bytes, &mut out);
        String::from_utf16_lossy(&out)
    }
}

fn flush(bytes: &mut Vec<u8>, out: &mut Vec<u16>) {
    if !bytes.is_empty() {
        out.extend(String::from_utf8_lossy(bytes).encode_utf16());
        bytes.clear();
    }
}

fn parse(line: &str) -> J {
    P {
        s: line.as_bytes(),
        i: 0,
    }
    .val()
}

fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

// ---------------------------------------------------------------- running both sides

fn pipe(mut c: Command, input: String) -> (i32, String, String) {
    c.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut ch = c.spawn().expect("spawn");
    let mut sin = ch.stdin.take().unwrap();
    let w = std::thread::spawn(move || {
        let _ = sin.write_all(input.as_bytes());
    });
    let mut out = String::new();
    ch.stdout.take().unwrap().read_to_string(&mut out).unwrap();
    let mut err = String::new();
    ch.stderr.take().unwrap().read_to_string(&mut err).unwrap();
    w.join().unwrap();
    let st = ch.wait().unwrap();
    (st.code().unwrap_or(-1), out, err)
}

/// `store __test <builtin>` over `ins` (JSON objects); the `out` of each line.
fn native(builtin: &str, ins: &[String], env: &[(&str, &str)]) -> Vec<J> {
    let mut c = Command::new(bin());
    c.args(["__test", builtin, "--root", &repo().display().to_string()])
        .env("STORE_TEST_MODE", "1");
    for (k, v) in env {
        c.env(k, v);
    }
    let input: String = ins
        .iter()
        .enumerate()
        .map(|(i, x)| format!("{{\"id\":{i},\"in\":{x}}}\n"))
        .collect();
    let (code, out, err) = pipe(c, input);
    assert_eq!(
        code, 0,
        "native {builtin}: exit {code}, stderr {err}\n{out}"
    );
    let rows: Vec<J> = out.lines().map(parse).collect();
    assert_eq!(rows.len(), ins.len(), "native {builtin}: answers");
    rows.into_iter()
        .map(|r| {
            r.get("out")
                .and_then(|o| o.get("v"))
                .cloned()
                .unwrap_or_else(|| panic!("native {builtin}: {r:?}"))
        })
        .collect()
}

/// The Perl reference: one tab-separated line per input (`fn`, `tz` or `-`, args), one line
/// out per input (undef as \x01undef).
const PERL_REF: &str = r#"
# the helper's libraries in this process, with no staged plugin root: the in-process stand-in for
# the test-stage marker (lib/testgate.pm, 0.1.17), so STORE_TEST_MODE=1 still turns the seams on
BEGIN { no warnings 'once'; $testgate::IN_PROCESS = 1 }
use strict; use warnings;
$SIG{__WARN__} = sub {};
require "util.pm"; require "identity.pm";
binmode STDOUT; binmode STDIN; $| = 1;
while (my $line = <STDIN>) {
    chomp $line;
    my ($fn, $tz, @a) = split /\t/, $line, -1;
    s/\\n/\n/g, s/\\t/\t/g for @a;
    if ($tz ne '-' && $tz ne ($ENV{TZ} // "\x01")) { $ENV{TZ} = $tz; POSIX::tzset(); }
    my $v;
    if    ($fn eq 'iso')        { $v = util::iso($a[0], $a[1]) }
    elsif ($fn eq 'stamp')      { $v = util::stamp($a[0]) }
    elsif ($fn eq 'file_stamp') { $v = util::file_stamp($a[0]) }
    elsif ($fn eq 'day')        { $v = util::day($a[0]) }
    elsif ($fn eq 'hhmm')       { $v = util::hhmm($a[0]) }
    elsif ($fn eq 'parse_iso')  { $v = util::parse_iso($a[0]) }
    elsif ($fn eq 'now')        { $v = util::now() }
    elsif ($fn eq 'lstart_epoch') { $v = identity::lstart_epoch($a[0]) }
    elsif ($fn eq 'start_time') { $v = identity::start_time($a[0]) }
    elsif ($fn eq 'host')       { $v = identity::host() }
    elsif ($fn eq 'alive')      { $v = identity::alive($a[0], $a[1] eq "\x01undef" ? undef : $a[1]) ? 1 : 0 }
    elsif ($fn eq 'claude_pid') { my $c = identity::claude_pid(); $v = join("\t", $c->{pid}, $c->{lstart} // "\x01undef", $c->{found}) }
    elsif ($fn eq 'parent_and_comm') { my ($p, $c) = identity::_parent_and_comm($a[0]); $v = defined $p ? "$p\t$c" : undef }
    else { die "fn $fn" }
    $v =~ s/\n/\\n/g if defined $v;
    print defined $v ? "$v\n" : "\x01undef\n";
}
"#;

fn perl(lines: &[String], env: &[(&str, &str)]) -> Vec<String> {
    let mut c = Command::new("perl");
    c.args(["-I", &lib(), "-e", PERL_REF]).env("PERL5LIB", "");
    for (k, v) in env {
        c.env(k, v);
    }
    let input: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let (code, out, err) = pipe(c, input);
    assert_eq!(code, 0, "perl: exit {code}: {err}");
    let rows: Vec<String> = out.lines().map(|l| l.replace("\\n", "\n")).collect();
    assert_eq!(rows.len(), lines.len(), "perl answers; stderr {err}");
    rows
}

/// The binary under test reads TZ through timefmt's Windows zone code (the `tzdb-host` feature).
const TZDB: bool = cfg!(feature = "tzdb-host");

fn same_value(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    match (a.parse::<f64>(), b.parse::<f64>()) {
        (Ok(x), Ok(y)) => (x - y).abs() < 1e-6,
        _ => false,
    }
}

// ---------------------------------------------------------------- time formats

const ZONES: &[&str] = &[
    "UTC",
    "America/New_York",
    "Europe/Berlin",
    "Europe/Dublin",
    "Asia/Kolkata",
    "Asia/Kathmandu",
    "Australia/Lord_Howe",
    "America/St_Johns",
    "Pacific/Chatham",
    "America/Sao_Paulo",
    "Africa/Casablanca",
    "Etc/GMT-14",
    "EST5EDT",
    "CST6CDT",
    "MST7MDT",
    "PST8PDT",
    "<+0330>-3:30",
    "",
    "Nowhere/Invalid",
];

fn epochs() -> Vec<String> {
    let mut v: Vec<String> = [
        "0",
        "-1",
        "1",
        "86399",
        "951782400",
        "1709208000",
        "1772951400",
        "1772953199",
        "1772953200",
        "1793511000",
        "1793512799",
        "1793514600",
        "1793516399",
        "2147483647",
        "2147483648",
        "4102444800",
        "253402300799",
        "-2208988800",
        "-5000000000",
        "1792580712.0004",
        "1792580712.9996",
        "1792580712.4995",
        "1792580712.25",
        "-0.5",
        "-1.25",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    // every 3 days and 7 hours 13 minutes over 2026, so each hour of the day and both sides of
    // every zone's transitions get some
    let mut t: i64 = 1_767_225_600;
    while t < 1_798_761_600 {
        v.push(t.to_string());
        t += 3 * 86400 + 7 * 3600 + 13 * 60 + 1;
    }
    // each half hour of the days of the 2026 transitions (northern spring and fall, southern,
    // Lord Howe, Casablanca's Ramadan days)
    for day in [
        1_772_928_000i64, // Mar 8 (US)
        1_774_742_400,    // Mar 29 (EU)
        1_775_347_200,    // Apr 5 (AU)
        1_791_072_000,    // Oct 4 (AU)
        1_792_454_400,    // Oct 18
        1_792_886_400,    // Oct 25 (EU)
        1_793_491_200,    // Nov 1 (US)
        1_771_113_600,    // Feb 15 (Casablanca)
        1_774_224_000,    // Mar 23 (Casablanca)
    ] {
        for k in -4..=52 {
            v.push((day + k * 1800).to_string());
        }
    }
    v
}

fn local_texts() -> Vec<String> {
    let mut v: Vec<String> = [
        "2026-03-08T02:30:00",
        "2026-03-08T01:59:59",
        "2026-03-08T03:00:00",
        "2026-11-01T01:30:00",
        "2026-11-01T01:00:00",
        "2026-11-01T02:00:00",
        "2026-03-29T02:30:00",
        "2026-10-25T02:30:00",
        "2026-10-04T02:15:00",
        "2026-04-05T01:45:00",
        "2026-04-05T01:30:00",
        "2026-04-05 01:45:00.5",
        "2026-10-21 14:05:12",
        "2026-10-21T14:05:12.345",
        "2026-02-30T12:00:00",
        "2026-13-01T00:00:00",
        "2026-10-21T24:00:00",
        "1969-12-31T23:59:59",
        "1970-01-01T00:00:00",
        "2038-01-19T03:14:08",
        "2026-10-21T14:05:12+03:00",
        "2026-10-21T14:05:12-0330",
        "2026-10-21T14:05:12+03x00",
        "2026-10-21T14:05:12+03:00:00",
        "2026-10-21T14:05:12.5Z",
        "2026-10-21T14:05:12Z\\n",
        "2026-10-21T14:05:12 Z",
        "2026-10-21",
        "garbage",
        "",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for h in 0..24 {
        v.push(format!("2026-03-15T{h:02}:30:00"));
    }
    v
}

fn lstart_texts() -> Vec<String> {
    [
        "Sun Mar 8 02:30:00 2026",
        "Sun Mar 8 01:59:59 2026",
        "Sun Nov 1 01:30:00 2026",
        "Sun Nov 1 01:00:00 2026",
        "Sun Nov 1 01:59:59 2026",
        "Sun Oct 25 02:30:00 2026",
        "Sun Apr 5 01:45:00 2026",
        "Wed Oct 21 14:05:12 2026",
        "Wed Oct  21 14:05:12 2026",
        "Xyz Foo 31 25:61:61 2026",
        "Mon Feb 30 12:00:00 2026",
        "Thu Jan 1 00:00:00 1970",
        "Wed Dec 31 23:59:59 1969",
        "Tue Jan 19 03:14:08 2038",
        "Di. Okt. 21 14:05:12 2026",
        "mar oct 21 14:05:12 2026",
        "1792580712",
        "007",
        "Wed Oct 21 14:05:12 2026\\n",
        "",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// (native JSON input, Perl line) pairs.
fn time_cases() -> Vec<(String, String)> {
    let mut cases = Vec::new();
    for tz in ZONES {
        for e in epochs() {
            for (f, ms) in [
                ("iso", Some(false)),
                ("iso", Some(true)),
                ("stamp", None),
                ("file_stamp", None),
                ("day", None),
                ("hhmm", None),
            ] {
                let ms_json = ms.map(|m| format!(",\"ms\":{m}")).unwrap_or_default();
                cases.push((
                    format!("{{\"fn\":\"{f}\",\"tz\":{},\"epoch\":{e}{ms_json}}}", q(tz)),
                    format!(
                        "{f}\t{tz}\t{e}\t{}",
                        if ms == Some(true) { "1" } else { "" }
                    ),
                ));
            }
        }
        for s in local_texts() {
            let raw = s.replace("\\n", "\n");
            cases.push((
                format!(
                    "{{\"fn\":\"parse_iso\",\"tz\":{},\"s\":{}}}",
                    q(tz),
                    q(&raw)
                ),
                format!("parse_iso\t{tz}\t{s}"),
            ));
        }
    }
    cases
}

/// The rule-less POSIX names that are also zoneinfo files, and the fixed zone musl reads each
/// as: no transition rules, so summer time all year (src/timefmt.rs, "Linux:").
const RULELESS: &[(&str, &str)] = &[
    ("EST5EDT", "<-04>4"),
    ("CST6CDT", "<-05>5"),
    ("MST7MDT", "<-06>6"),
    ("PST8PDT", "<-07>7"),
];

const SUMMER_ALL_YEAR: &str =
    "musl reads a rule-less POSIX name as summer time all year (the native's fixed-zone answer)";

/// Linux only: for each (tz, native input, native answer), whether tz is a rule-less POSIX name
/// and the native gives the same answer for that name's fixed zone. Only those lines are
/// excused as musl's reading of the name; any other difference in these zones still fails.
fn summer_all_year(builtin: &str, cases: &[(&str, &str, &J)]) -> Vec<bool> {
    if !cfg!(target_os = "linux") || TZDB {
        return vec![false; cases.len()];
    }
    let mut ins = Vec::new();
    let mut at = Vec::new();
    for (tz, input, _) in cases {
        at.push(RULELESS.iter().find(|r| r.0 == *tz).map(|r| {
            let from = format!("\"tz\":{}", q(tz));
            assert!(input.contains(&from), "{input}");
            ins.push(input.replacen(&from, &format!("\"tz\":{}", q(r.1)), 1));
            ins.len() - 1
        }));
    }
    let back = if ins.is_empty() {
        Vec::new()
    } else {
        native(builtin, &ins, &[])
    };
    cases
        .iter()
        .zip(&at)
        .map(|((_, _, got), k)| k.is_some_and(|k| back[k] == **got))
        .collect()
}

/// Linux only: the shipped binary is static musl, Perl uses glibc, and mktime (isdst -1) in a
/// skipped or repeated local hour is the C library's own pick, not the port's (src/timefmt.rs,
/// "Linux:"; glibc's also depends on its earlier calls; w_proc_1's `one_of` accepts either).
/// Only parse_iso ("iso") and lstart_epoch ("lstart") lines can be that pick. Checked here: the
/// two answers are at most 2 hours apart and both (repeated hour) or neither (skipped hour, of
/// a valid date and time) format back to the text.
///
/// The same holds on every OS for the `tzdb-host` build: its mktime picks by jiff's
/// `compatible` (src/timefmt.rs, W-TIME), Perl's by the C library.
///
/// Returns the reason when a difference is one of these.
fn libc_choice(cases: &[(String, String, f64, f64, &str)]) -> Vec<Option<&'static str>> {
    let mut out = vec![None; cases.len()];
    if !cfg!(target_os = "linux") && !TZDB {
        return out;
    }
    let picks: Vec<usize> = (0..cases.len())
        .filter(|&i| {
            let (_, _, n, p, kind) = &cases[i];
            *kind != "format" && n.is_finite() && p.is_finite() && (n - p).abs() <= 7200.0
        })
        .collect();
    let mut ins = Vec::new();
    for &i in &picks {
        let (tz, _, n, p, kind) = &cases[i];
        for e in [n, p] {
            let f = if *kind == "lstart" { "lstart" } else { "iso" };
            ins.push(format!(
                "{{\"fn\":\"{f}\",\"tz\":{},\"epoch\":{}}}",
                q(tz),
                e.trunc() as i64
            ));
        }
    }
    if ins.is_empty() {
        return out;
    }
    let back = native("timefmt", &ins, &[]);
    for (j, &i) in picks.iter().enumerate() {
        let (_, text, _, _, kind) = &cases[i];
        let want: String = if *kind == "lstart" {
            text.clone()
        } else {
            text.chars()
                .take(19)
                .collect::<String>()
                .replacen(' ', "T", 1)
        };
        let got = |k: usize| -> String {
            let t = back[2 * j + k].text();
            if *kind == "lstart" {
                t
            } else {
                t.chars().take(19).collect()
            }
        };
        let (a, b) = (got(0) == want, got(1) == want);
        out[i] = if a && b {
            Some(if TZDB {
                "repeated hour: jiff (the native's zone code) and the C library pick different epochs"
            } else {
                "repeated hour: the C libraries pick different epochs"
            })
        } else if !a && !b && valid_local(&want, kind) {
            Some(if TZDB {
                "skipped hour: jiff (the native's zone code) and the C library pick different epochs"
            } else {
                "skipped hour: the C libraries pick different epochs"
            })
        } else {
            None
        };
    }
    out
}

/// A local date and time that exists on the calendar (ISO `YYYY-MM-DDTHH:MM:SS` or lstart).
fn valid_local(t: &str, kind: &str) -> bool {
    const MONS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, d, hms): (i64, i64, i64, &str) = if kind == "lstart" {
        let w: Vec<&str> = t.split(' ').collect();
        if w.len() != 5 {
            return false;
        }
        let Some(m) = MONS.iter().position(|x| *x == w[1]) else {
            return false;
        };
        (
            w[4].parse().unwrap_or(0),
            m as i64 + 1,
            w[2].parse().unwrap_or(0),
            w[3],
        )
    } else {
        let num = |a: usize, b: usize| t.get(a..b).and_then(|x| x.parse::<i64>().ok());
        let (Some(y), Some(m), Some(d), Some(hms)) =
            (num(0, 4), num(5, 7), num(8, 10), t.get(11..19))
        else {
            return false;
        };
        (y, m, d, hms)
    };
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let mdays = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let f: Vec<i64> = hms.split(':').map(|x| x.parse().unwrap_or(99)).collect();
    (1..=12).contains(&m)
        && d >= 1
        && d <= mdays[(m - 1) as usize]
        && f.len() == 3
        && f[0] < 24
        && f[1] < 60
        && f[2] < 60
}

const INSTANT_OFFSET: &str =
    "the instant's offset (the native's zone code) where the C library's %z prints another";

/// Seconds of a civil time read as UTC (util::timegm's arithmetic).
fn civil_secs(y: i64, m: i64, d: i64, hms: (i64, i64, i64)) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146097 + doe - 719468) * 86400 + hms.0 * 3600 + hms.1 * 60 + hms.2
}

/// `+hh:mm` (colon) or `+hhmm` of an offset in seconds, the seconds dropped towards zero.
fn offset_text(off: i64, colon: bool) -> String {
    let a = off.unsigned_abs();
    let sign = if off < 0 { '-' } else { '+' };
    let sep = if colon { ":" } else { "" };
    format!("{sign}{:02}{sep}{:02}", a / 3600, a % 3600 / 60)
}

/// The instant's offset at `epoch`, from the local date and time of an iso text: the offset
/// macOS's localtime_r has in its fields (only its %z text is by isdst).
fn offset_from_iso(iso: &str, epoch: &str) -> Option<i64> {
    let (date, time) = iso.split_once('T')?;
    let mut d = date.rsplitn(3, '-');
    let (day, mon, year) = (d.next()?, d.next()?, d.next()?);
    let t: Vec<i64> = time
        .get(..8)?
        .split(':')
        .map(|x| x.parse().ok())
        .collect::<Option<_>>()?;
    let local = civil_secs(
        year.parse().ok()?,
        mon.parse().ok()?,
        day.parse().ok()?,
        (t[0], t[1], t[2]),
    );
    Some(local - epoch.parse::<f64>().ok()?.trunc() as i64)
}

/// `tzdb-host` only: an iso or stamp line where the native prints the instant's offset and
/// Perl's C library another (macOS's %z: today's offset by isdst; glibc's: the offset of
/// mktime's pick). Excused only when the native's text is Perl's with the offset replaced by
/// the instant's, read from Perl's own local fields (its iso line for that zone and epoch).
fn instant_offset(
    line: &str,
    native: &str,
    perl: &str,
    perl_iso: &BTreeMap<(String, String), String>,
) -> bool {
    let w: Vec<&str> = line.split('\t').collect();
    if !TZDB || w.len() < 3 || !matches!(w[0], "iso" | "stamp") {
        return false;
    }
    let Some(off) = perl_iso
        .get(&(w[1].to_string(), w[2].to_string()))
        .and_then(|iso| offset_from_iso(iso, w[2]))
    else {
        return false;
    };
    let (cut, colon) = if w[0] == "iso" { (6, true) } else { (5, false) };
    perl.len() > cut
        && perl.is_char_boundary(perl.len() - cut)
        && native == format!("{}{}", &perl[..perl.len() - cut], offset_text(off, colon))
}

/// Sorts differing lines into the excused (by reason) and the bad ones.
fn sort_diffs(
    builtin: &str,
    diffs: &[usize],
    ins: &[String],
    lines: &[String],
    n: &[J],
    p: &[String],
    kind_of: impl Fn(&str) -> &'static str,
) -> (Vec<String>, BTreeMap<&'static str, usize>) {
    let w = |i: usize| lines[i].split('\t').map(str::to_string).collect::<Vec<_>>();
    let num = |v: &str| v.parse::<f64>().unwrap_or(f64::NAN);
    let tzs: Vec<String> = diffs.iter().map(|&i| w(i)[1].clone()).collect();
    let ruleless = summer_all_year(
        builtin,
        &diffs
            .iter()
            .zip(&tzs)
            .map(|(&i, tz)| (tz.as_str(), ins[i].as_str(), &n[i]))
            .collect::<Vec<_>>(),
    );
    let classed = libc_choice(
        &diffs
            .iter()
            .map(|&i| {
                let w = w(i);
                (
                    w[1].clone(),
                    w[2].clone(),
                    num(&n[i].text()),
                    num(&p[i]),
                    kind_of(&w[0]),
                )
            })
            .collect::<Vec<_>>(),
    );
    // Perl's iso text (no ms) for each zone and epoch, for instant_offset
    let perl_iso: BTreeMap<(String, String), String> = (0..lines.len())
        .filter_map(|i| {
            let w = w(i);
            (w.len() == 4 && w[0] == "iso" && w[3].is_empty())
                .then(|| ((w[1].clone(), w[2].clone()), p[i].clone()))
        })
        .collect();
    let (mut bad, mut libc) = (Vec::new(), BTreeMap::<&str, usize>::new());
    for (k, &i) in diffs.iter().enumerate() {
        let why = if ruleless[k] {
            Some(SUMMER_ALL_YEAR)
        } else if instant_offset(&lines[i], &n[i].text(), &p[i], &perl_iso) {
            Some(INSTANT_OFFSET)
        } else {
            classed[k]
        };
        match why {
            Some(why) => *libc.entry(why).or_default() += 1,
            None => bad.push(format!(
                "{}: native {:?} perl {:?}",
                lines[i],
                n[i].text(),
                p[i]
            )),
        }
    }
    (bad, libc)
}

#[test]
fn time_formats_match_perl() {
    let cases = time_cases();
    let ins: Vec<String> = cases.iter().map(|c| c.0.clone()).collect();
    let lines: Vec<String> = cases.iter().map(|c| c.1.clone()).collect();
    let n = native("timefmt", &ins, &[]);
    let p = perl(&lines, &[]);
    let diffs: Vec<usize> = (0..n.len())
        .filter(|&i| !same_value(&n[i].text(), &p[i]))
        .collect();
    let (bad, libc) = sort_diffs("timefmt", &diffs, &ins, &lines, &n, &p, |f| {
        if f == "parse_iso" { "iso" } else { "format" }
    });
    eprintln!(
        "time formats: {} lines, {} differ, {} by the C library's choice {libc:?}{}",
        lines.len(),
        bad.len(),
        diffs.len() - bad.len(),
        bad.iter()
            .take(40)
            .map(|b| format!("\n  {b}"))
            .collect::<String>()
    );
    assert!(bad.is_empty(), "{} lines differ", bad.len());
}

#[test]
fn lstart_epoch_matches_perl() {
    let mut ins = Vec::new();
    let mut lines = Vec::new();
    for tz in ZONES {
        for l in lstart_texts() {
            let raw = l.replace("\\n", "\n");
            ins.push(format!(
                "{{\"fn\":\"lstart_epoch\",\"tz\":{},\"lstart\":{}}}",
                q(tz),
                q(&raw)
            ));
            lines.push(format!("lstart_epoch\t{tz}\t{l}"));
        }
    }
    let n = native("proc_ident", &ins, &[]);
    // POSIX::mktime's 0 is "0 but true" (Perl's true zero), which the native answers as 0: an
    // accepted difference (src/proc/ident.rs, lstart_epoch); no start time of a running
    // process is the epoch
    let p: Vec<String> = perl(&lines, &[])
        .into_iter()
        .map(|v| if v == "0 but true" { "0".into() } else { v })
        .collect();
    let diffs: Vec<usize> = (0..n.len())
        .filter(|&i| !same_value(&n[i].text(), &p[i]))
        .collect();
    let (bad, libc) = sort_diffs("proc_ident", &diffs, &ins, &lines, &n, &p, |_| "lstart");
    eprintln!(
        "lstart_epoch: {} lines, {} differ, {} by the C library's choice {libc:?} {bad:#?}",
        lines.len(),
        bad.len(),
        diffs.len() - bad.len()
    );
    assert!(bad.is_empty());
}

/// Instants whose local time repeats with the same isdst (src/timefmt.rs, the %z text): a zone
/// lowering its standard offset, and New York's end of local mean time.
const REPEATS: &[(&str, &[i64])] = &[
    ("Europe/Moscow", &[1_414_272_600, 1_414_276_200]), // 2014-10-25T21:30Z, 22:30Z
    ("Europe/Volgograd", &[1_609_018_200, 1_609_021_800]), // 2020-12-26T21:30Z, 22:30Z
    ("Asia/Almaty", &[1_709_227_800, 1_709_231_400]),   // 2024-02-29T17:30Z, 18:30Z
    ("America/New_York", &[-2_717_651_000, -2_717_650_800]), // 1883-11-18 16:56:40Z, 17:00Z
];

/// `date` in that zone: `+%Y-%m-%d %H:%M %z` (GNU's -d @E, BSD's -r E).
fn date_text(tz: &str, epoch: i64, fmt: &str) -> String {
    let mut c = Command::new("date");
    if cfg!(target_os = "linux") {
        c.arg("-d").arg(format!("@{epoch}"));
    } else {
        c.arg("-r").arg(epoch.to_string());
    }
    let out = c
        .arg(fmt)
        .env("TZ", tz)
        .env("LC_ALL", "C")
        .output()
        .expect("date");
    assert!(out.status.success(), "date {tz} {epoch}");
    String::from_utf8(out.stdout)
        .unwrap()
        .trim_end()
        .to_string()
}

#[test]
fn stamp_and_iso_where_a_local_time_repeats() {
    let mut ins = Vec::new();
    let mut lines = Vec::new();
    let mut want = Vec::new();
    for (tz, epochs) in REPEATS {
        for &e in *epochs {
            // %z without seconds, as glibc's and musl's strftime print it (Ubuntu's date, from
            // uutils, prints `-045602` for New York's local mean time); the tzdb-host build's
            // zone code prints the instant's offset on every OS, read here from date's local
            // fields (macOS's date prints today's offset by isdst)
            let z = if TZDB {
                let iso = date_text(tz, e, "+%Y-%m-%dT%H:%M:%S");
                offset_text(offset_from_iso(&iso, &e.to_string()).unwrap(), false)
            } else {
                date_text(tz, e, "+%z")
            };
            let z = &z[..5];
            let stamp = format!("{} {z}", date_text(tz, e, "+%Y-%m-%d %H:%M"));
            let iso = format!(
                "{}{}:{}",
                date_text(tz, e, "+%Y-%m-%dT%H:%M:%S"),
                &z[..3],
                &z[3..]
            );
            for (f, w) in [("stamp", stamp), ("iso", iso)] {
                ins.push(format!("{{\"fn\":\"{f}\",\"tz\":{},\"epoch\":{e}}}", q(tz)));
                lines.push(format!("{f}\t{tz}\t{e}\t"));
                want.push(w);
            }
        }
    }
    let n = native("timefmt", &ins, &[]);
    let p = perl(&lines, &[]);
    let mut report = Vec::new();
    for i in 0..n.len() {
        report.push(format!(
            "{}: native {:?} date {:?} perl {:?}",
            lines[i].trim_end(),
            n[i].text(),
            want[i],
            p[i]
        ));
    }
    eprintln!("repeated local times:\n  {}", report.join("\n  "));
    for i in 0..n.len() {
        // the native prints what `date` prints: the instant's offset with musl (and glibc's
        // date), macOS's strftime offset on macOS; the tzdb-host build the instant's offset
        assert_eq!(n[i].text(), want[i], "native vs date: {}", lines[i]);
        if cfg!(target_os = "macos") && !TZDB {
            assert_eq!(n[i].text(), p[i], "native vs perl: {}", lines[i]);
        } else {
            // glibc Perl: the same local time, the offset of mktime's pick (not compared)
            let cut = if lines[i].starts_with("stamp") {
                16
            } else {
                19
            };
            assert_eq!(
                n[i].text()[..cut],
                p[i][..cut],
                "local time vs perl: {}",
                lines[i]
            );
        }
    }
}

#[test]
fn now_follows_store_test_now() {
    for (tz, now, fixed) in [
        ("UTC", "2026-10-21T14:05:12.25+03:00", true),
        ("UTC", "2026-10-21T14:05:12Z", true),
        ("Asia/Kolkata", "2026-10-21 14:05:12", true),
        ("Asia/Kolkata", "2026-10-21T14:05:12.5", true),
        ("UTC", "garbage", false),
        ("UTC", "", false),
    ] {
        let env = [
            ("TZ", tz),
            ("STORE_TEST_MODE", "1"),
            ("STORE_TEST_NOW", now),
        ];
        let n = native("timefmt", &["{\"fn\":\"now\"}".to_string()], &env)[0].text();
        let p = perl(&["now\t-".to_string()], &env)[0].clone();
        eprintln!("now {tz} {now:?}: native {n} perl {p}");
        if fixed {
            assert!(same_value(&n, &p), "{now:?}: native {n} perl {p}");
        } else {
            let (a, b): (f64, f64) = (n.parse().unwrap(), p.parse().unwrap());
            assert!(
                (a - b).abs() < 30.0 && a > 1.7e9,
                "{now:?}: native {n} perl {p}"
            );
        }
    }
}

// ---------------------------------------------------------------- start times

fn ps(args: &[&str]) -> String {
    let out = Command::new("ps")
        .args(args)
        .env("LC_ALL", "C")
        .env("LANG", "C")
        .env("TZ", TZ_ENV[0].1)
        .output()
        .expect("ps");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// pid -> `ps -o lstart=` (C locale, the native runs' TZ: ps prints local time), runs of white
/// space collapsed (identity.pm's form).
fn ps_lstarts() -> BTreeMap<u32, String> {
    ps(&["-A", "-o", "pid=", "-o", "lstart="])
        .lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let pid = w.next()?.parse().ok()?;
            let rest: Vec<&str> = w.collect();
            (!rest.is_empty()).then(|| (pid, rest.join(" ")))
        })
        .collect()
}

fn start_time_in(pid: u32) -> String {
    format!("{{\"fn\":\"start_time\",\"pid\":{pid}}}")
}

const TZ_ENV: &[(&str, &str)] = &[("TZ", "America/New_York")];

#[test]
fn lstart_matches_ps_for_every_process() {
    // its own processes, so a bare container (where this test may be nearly alone) still
    // compares some
    let s = Sleepers::new(4);
    let before = ps_lstarts();
    for pid in s.pids() {
        assert!(before.contains_key(&pid), "ps does not list sleeper {pid}");
    }
    let pids: Vec<u32> = before.keys().copied().collect();
    let ins: Vec<String> = pids.iter().map(|&p| start_time_in(p)).collect();
    let n = native("proc_ident", &ins, TZ_ENV);
    let after = ps_lstarts();
    let (mut same, mut gone, mut bad) = (0, 0, Vec::new());
    for (pid, nv) in pids.iter().zip(&n) {
        // compared only when ps saw the same process before and after the native read
        match (before.get(pid), after.get(pid)) {
            (Some(a), Some(b)) if a == b => match nv {
                J::Str(s) if s == b => same += 1,
                other => bad.push(format!("{pid}: native {other:?} ps {b:?}")),
            },
            _ => gone += 1,
        }
    }
    eprintln!(
        "lstart vs ps: {} pids, {same} same, {gone} gone or reused, {} differ {bad:#?}",
        pids.len(),
        bad.len()
    );
    assert!(same >= 4, "too few processes compared");
    assert!(bad.is_empty());
    drop(s);
}

struct Sleepers(Vec<std::process::Child>);

impl Sleepers {
    fn new(n: usize) -> Sleepers {
        Sleepers(
            (0..n)
                .map(|_| Command::new("sleep").arg("30").spawn().expect("sleep"))
                .collect(),
        )
    }
    fn pids(&self) -> Vec<u32> {
        self.0.iter().map(|c| c.id()).collect()
    }
}

impl Drop for Sleepers {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn some_pids(s: &Sleepers) -> Vec<u32> {
    let mut pids = s.pids();
    pids.push(1);
    pids.push(0); // macOS: kernel_task, which ps does not list; Linux: no /proc/0
    pids.push(std::process::id());
    pids.push(std::os::unix::process::parent_id());
    pids.push(999_999); // no such process
    pids
}

#[test]
fn start_time_matches_perl() {
    let s = Sleepers::new(3);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let pids = some_pids(&s);
    let lines: Vec<String> = pids.iter().map(|p| format!("start_time\t-\t{p}")).collect();
    let p = perl(&lines, TZ_ENV);
    let n: Vec<J> = native(
        "proc_ident",
        &pids.iter().map(|&p| start_time_in(p)).collect::<Vec<_>>(),
        TZ_ENV,
    );
    let report: Vec<String> = pids
        .iter()
        .enumerate()
        .map(|(i, pid)| format!("{pid}: perl {:?} native {:?}", p[i], n[i].text()))
        .collect();
    eprintln!("start_time:\n  {}", report.join("\n  "));
    // every pid is compared: field 22 does not move with a process's memory
    let stable = s.pids().len() + 2;
    assert_eq!(pids[stable - 1], 0);
    assert_eq!(n[stable - 1], J::Null, "pid 0");
    for i in 0..pids.len() {
        assert_eq!(n[i].text(), p[i], "native vs perl, pid {}", pids[i]);
    }
    assert_eq!(n[pids.len() - 1], J::Null);
    if cfg!(target_os = "linux") {
        // field 22 is what ps shows
        let ps_now = ps_lstarts();
        for (i, pid) in s.pids().iter().enumerate() {
            assert_eq!(n[i].text(), ps_now[pid], "native vs ps, pid {pid}");
        }
    }
}

/// The C locale's lstart shape: `Tue Oct 27 18:08:03 2026`.
fn c_names(t: &str) -> bool {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let w: Vec<&str> = t.split(' ').collect();
    w.len() == 5 && DAYS.contains(&w[0]) && MONS.contains(&w[1])
}

#[test]
fn localized_names_are_perls_or_c() {
    let s = Sleepers::new(1);
    let pid = s.pids()[0];
    let mut localized = 0;
    for env in [
        &[
            ("TZ", "UTC"),
            ("LANG", "de_DE.UTF-8"),
            ("LC_ALL", "de_DE.UTF-8"),
        ][..],
        &[("TZ", "UTC"), ("LANG", "fr_FR.UTF-8"), ("LC_ALL", "")][..],
        &[("TZ", "UTC"), ("LC_TIME", "fr_FR.UTF-8"), ("LANG", "C")][..],
        &[("TZ", "UTC"), ("LC_TIME", "C"), ("LANG", "de_DE.UTF-8")][..],
    ] {
        let p = perl(&[format!("start_time\t-\t{pid}")], env);
        let n = native("proc_ident", &[start_time_in(pid)], env)[0].text();
        eprintln!("locale {env:?}: perl {:?} native {n:?}", p[0]);
        if c_names(&p[0]) {
            assert_eq!(n, p[0], "{env:?}");
            continue;
        }
        // Perl's names are localized (a glibc Linux with that locale installed): the static
        // musl binary writes C names, the documented difference (src/proc/ident.rs,
        // LINUX_LOCALE_NAMES; MUSL_LOCPATH catalogs would change that)
        localized += 1;
        if !cfg!(target_os = "linux") {
            panic!("{env:?}: Perl's names are localized off Linux: {:?}", p[0]);
        }
        assert!(c_names(&n), "{env:?}: native {n:?}");
        let tail = |t: &str| {
            t.rsplitn(4, ' ')
                .take(3)
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(tail(&n), tail(&p[0]), "{env:?}: the day, time and year");
    }
    eprintln!("locale: {localized} of 4 with Perl's localized names (C names in the native)");
}

// ---------------------------------------------------------------- the parent walk

#[test]
fn parent_and_comm_match() {
    if cfg!(target_os = "macos") {
        // ps -o comm= is what identity.pm reads on macOS; the user's own processes only (ps is
        // set-uid root and reads other users' arguments, the native walk does not)
        let uid = String::from_utf8(Command::new("id").arg("-u").output().unwrap().stdout)
            .unwrap()
            .trim()
            .to_string();
        let rows: Vec<(u32, String, String)> = ps(&["-A", "-o", "pid=,uid=,ppid=,comm="])
            .lines()
            .filter_map(|l| {
                let l = l.trim_start();
                let (pid, r) = l.split_once(char::is_whitespace)?;
                let r = r.trim_start();
                let (u, r) = r.split_once(char::is_whitespace)?;
                let r = r.trim_start();
                let (pp, comm) = r.split_once(char::is_whitespace).unwrap_or((r, ""));
                (u == uid).then(|| {
                    (
                        pid.parse().unwrap(),
                        pp.to_string(),
                        comm.trim().to_string(),
                    )
                })
            })
            .collect();
        let ins: Vec<String> = rows
            .iter()
            .map(|r| format!("{{\"fn\":\"parent_and_comm\",\"pid\":{}}}", r.0))
            .collect();
        let n = native("proc_ident", &ins, &[]);
        let later = ps(&["-A", "-o", "pid="]);
        let still: std::collections::BTreeSet<u32> = later
            .split_whitespace()
            .filter_map(|p| p.parse().ok())
            .collect();
        let (mut same, mut gone, mut bad) = (0, 0, Vec::new());
        for (r, v) in rows.iter().zip(&n) {
            if *v == J::Null && !still.contains(&r.0) {
                gone += 1; // exited between ps and the native read
                continue;
            }
            let got = match v {
                J::Null => None,
                v => Some((v.get("ppid").unwrap().text(), v.get("comm").unwrap().text())),
            };
            if got.as_ref() == Some(&(r.1.clone(), r.2.clone())) {
                same += 1;
            } else {
                bad.push(format!("{}: native {got:?} ps ({:?}, {:?})", r.0, r.1, r.2));
            }
        }
        eprintln!(
            "parent_and_comm vs ps: {} own pids, {same} same, {gone} gone, {} differ {bad:#?}",
            rows.len(),
            bad.len()
        );
        // a process may exec or exit between ps and the native read
        assert!(same >= 10 && bad.len() <= 2 + rows.len() / 100, "{bad:#?}");
    }
    let s = Sleepers::new(2);
    let mut pids = s.pids();
    pids.push(std::process::id());
    pids.push(0);
    pids.push(999_999);
    // macOS: a zombie, which ps shows as `<defunct>`
    let mut zombie = Command::new("true").spawn().expect("true");
    if cfg!(target_os = "macos") {
        std::thread::sleep(std::time::Duration::from_millis(300));
        pids.push(zombie.id());
    }
    let lines: Vec<String> = pids
        .iter()
        .map(|p| format!("parent_and_comm\t-\t{p}"))
        .collect();
    let p = perl(&lines, &[]);
    let n = native("proc_ident", &comm_ins(&pids), &[]);
    let _ = zombie.wait();
    for (i, v) in n.iter().enumerate() {
        assert_eq!(comm_text(v), p[i], "pid {}", pids[i]);
    }
    if cfg!(target_os = "macos") {
        assert!(p.last().unwrap().ends_with("\t<defunct>"), "{p:?}");
        // pid 1 is root's: ps (set-uid root) prints its argv[0], the native the p_comm form
        // (the module text)
        if uid() != "0" {
            let one = native("proc_ident", &comm_ins(&[1]), &[]);
            assert_eq!(comm_text(&one[0]), "0\t(launchd)");
        }
    }
}

fn uid() -> String {
    String::from_utf8(Command::new("id").arg("-u").output().unwrap().stdout)
        .unwrap()
        .trim()
        .to_string()
}

fn comm_ins(pids: &[u32]) -> Vec<String> {
    pids.iter()
        .map(|p| format!("{{\"fn\":\"parent_and_comm\",\"pid\":{p}}}"))
        .collect()
}

/// parent_and_comm's answer in the Perl reference's form: `ppid\tcomm`, or undef.
fn comm_text(v: &J) -> String {
    match v {
        J::Null => "\u{1}undef".to_string(),
        v => format!(
            "{}\t{}",
            v.get("ppid").unwrap().text(),
            v.get("comm").unwrap().text()
        ),
    }
}

/// macOS: argv[0] holding every byte but NUL (and a few with outer spaces) gives the text
/// `ps -o comm=` prints, as Perl reads it (vis(3) escapes; src/proc/ident.rs, ps_vis).
#[cfg(target_os = "macos")]
#[test]
fn comm_escapes_match_ps() {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::process::CommandExt;
    let mut names: Vec<Vec<u8>> = (1u8..=255)
        .collect::<Vec<_>>()
        .chunks(32)
        .map(|c| [b"x".as_slice(), c, b"y"].concat())
        .collect();
    names.push(b"  lead and trail  ".to_vec());
    names.push(b"tab\there\n".to_vec());
    names.push("café".as_bytes().to_vec());
    let mut kids: Vec<std::process::Child> = names
        .iter()
        .map(|a| {
            Command::new("/bin/sleep")
                .arg0(std::ffi::OsStr::from_bytes(a))
                .arg("30")
                .spawn()
                .expect("sleep")
        })
        .collect();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let pids: Vec<u32> = kids.iter().map(|k| k.id()).collect();
    let lines: Vec<String> = pids
        .iter()
        .map(|p| format!("parent_and_comm\t-\t{p}"))
        .collect();
    let p = perl(&lines, &[]);
    let n = native("proc_ident", &comm_ins(&pids), &[]);
    for k in &mut kids {
        let _ = k.kill();
        let _ = k.wait();
    }
    for (i, v) in n.iter().enumerate() {
        eprintln!(
            "argv0 {:?}: native {:?} perl {:?}",
            String::from_utf8_lossy(&names[i]),
            comm_text(v),
            p[i]
        );
        assert_eq!(comm_text(v), p[i], "argv0 {:?}", names[i]);
    }
}

#[test]
fn claude_pid_alive_and_host_match_perl() {
    let s = Sleepers::new(1);
    let pid = s.pids()[0];
    std::thread::sleep(std::time::Duration::from_millis(1100));
    let real = native("proc_ident", &[start_time_in(pid)], TZ_ENV)[0].text();
    let seam = format!("{pid}:Thu Oct 22 10:00:00 2026");
    let seam_nl = format!("{seam}\n");
    let seam_x = format!("{pid}x:Thu Oct 22 10:00:00 2026");
    let seam_lines = format!("{pid}:Thu Oct 22\n10:00:00 2026");
    let seams: [Option<&str>; 6] = [
        None,
        Some(&seam),
        Some(&seam_nl),    // `$` matches before a trailing newline: the seam holds
        Some(&seam_x),     // not `^(\d+):`
        Some(&seam_lines), // `.` stops at the newline: no seam
        Some("junk"),
    ];
    let claude = (
        "{\"fn\":\"claude_pid\"}".to_string(),
        "claude_pid\t-".to_string(),
    );
    let checks: Vec<(String, String)> = vec![
        (
            format!("{{\"fn\":\"alive\",\"pid\":{pid},\"lstart\":{}}}", q(&real)),
            format!("alive\t-\t{pid}\t{real}"),
        ),
        (
            format!("{{\"fn\":\"alive\",\"pid\":{pid},\"lstart\":\"Thu Oct 22 10:00:00 2026\"}}"),
            format!("alive\t-\t{pid}\tThu Oct 22 10:00:00 2026"),
        ),
        (
            format!("{{\"fn\":\"alive\",\"pid\":{pid},\"lstart\":\"\"}}"),
            format!("alive\t-\t{pid}\t"),
        ),
        (
            format!("{{\"fn\":\"alive\",\"pid\":{pid}}}"),
            format!("alive\t-\t{pid}\t\u{1}undef"),
        ),
        (
            "{\"fn\":\"alive\",\"pid\":999999}".into(),
            "alive\t-\t999999\t\u{1}undef".into(),
        ),
        (
            "{\"fn\":\"alive\",\"pid\":1,\"lstart\":\"x\"}".into(),
            "alive\t-\t1\tx".into(),
        ),
        (
            "{\"fn\":\"alive\",\"pid\":1}".into(),
            "alive\t-\t1\t\u{1}undef".into(),
        ),
        ("{\"fn\":\"host\"}".into(), "host\t-".into()),
    ];
    for seam in seams {
        // claude_pid first (it fills the start-time cache) and last (alive reads the seam
        // itself)
        for claude_first in [true, false] {
            let mut env = TZ_ENV.to_vec();
            env.push(("STORE_TEST_MODE", "1"));
            if let Some(v) = seam {
                env.push(("STORE_TEST_CLAUDE_PID", v));
            }
            let mut cases = checks.clone();
            if claude_first {
                cases.insert(0, claude.clone());
            } else {
                cases.push(claude.clone());
            }
            let ins: Vec<String> = cases.iter().map(|c| c.0.clone()).collect();
            let lines: Vec<String> = cases.iter().map(|c| c.1.clone()).collect();
            let n = native("proc_ident", &ins, &env);
            let p = perl(&lines, &env);
            for (i, v) in n.iter().enumerate() {
                let got = if lines[i].starts_with("claude_pid") {
                    // the walked start time too: /proc field 22 does not move
                    let lstart = v.get("lstart").unwrap().text();
                    format!(
                        "{}\t{}\t{}",
                        v.get("pid").unwrap().text(),
                        lstart,
                        v.get("found").unwrap().text()
                    )
                } else {
                    v.text()
                };
                eprintln!("{seam:?} {}: native {got:?} perl {:?}", lines[i], p[i]);
                assert_eq!(
                    got, p[i],
                    "{seam:?} claude_pid first {claude_first}: {}",
                    lines[i]
                );
            }
        }
    }
}
