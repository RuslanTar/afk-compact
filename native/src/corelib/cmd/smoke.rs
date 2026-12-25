//! `smoke` (plugin/helper/cmd/smoke.pl): the maintainer's Claude Code version check. That file's
//! header says what the checks are and why a check whose input is missing fails; the texts and
//! the order here are its own.
//!
//! What it starts, through proc::run (no stdin, stderr dropped, the caller's environment and folder):
//! - `<claude> --version`, only when the binary's file name is no version, with `--skip-cli` too;
//!   what it printed before its limit counts;
//! - `<claude> plugin validate <root> --strict` and `<claude> plugin test <root>`: the exit code
//!   alone counts (-1: past its limit; 127: not started).
//!
//! What it reads: assets/canary-baseline.json, the binary (C8), the type declarations (C9),
//! <watch>/version.json. What it writes: one row, and version.json without `smokeDue` after a pass.
//! No preamble, and `smoke` stands for a missing --sid.
//!
//! **A baseline Perl would stumble over is Perl's** ([`Baseline::read`]): one with no version, a C9
//! part of another shape, or a pattern `rx` refuses. Perl dies or warns there with its own file and
//! line numbers. The file ships with the plugin, so this is a damaged install; it is looked for
//! before the run context is made, whose root checks ask git: no child has started and nothing is
//! written or traced when the whole call is handed over. What is judged is the file as it is after
//! those checks, where Perl reads it; one put there meanwhile that is Perl's is handed over still,
//! as nothing but git has run by then.
//!
//! **The children's environment** is the one they get from the Perl helper
//! ([`children::perl_route_env`]): `claude` can be a script that runs a perl. (queue_cmd's child has
//! its own rule: tests/contract/env.json.)
//!
//! Windows: the bundled declarations have no known place there (`claude-<uid>`), so C9 without
//! --types fails, as it does wherever they are missing.

use crate::args::{self, Stop};
use crate::corelib::ctx::Ctx;
use crate::corelib::rc::{Emit, Init, RunCtx};
use crate::corelib::settings::flags_from;
use crate::corelib::util::{self, cat};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::{self, fs};
use crate::proc::run as children;
use crate::rx::{Flags, Hay, Rx, RxErr};
use crate::sha;
use std::cmp::Ordering;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

const VERSION_MS: u64 = 20_000;
const VALIDATE_MS: u64 = 120_000;
const TEST_MS: u64 = 300_000;
/// Perl's read size in count_strings: a match is counted in the round where it ends.
const CHUNK: u64 = 8 * 1024 * 1024;

fn run(argv: &[OsString]) -> i32 {
    args::main(|| smoke(&args::bytes_of(argv)))
}

fn smoke(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let spec = args::sub_spec("smoke").expect("a subcommand");
    let opt = spec
        .parse_args_strict(None, argv)
        .expect("an args subcommand")?;
    let sid = opt.value("sid");
    if sid.is_some_and(|s| !args::valid_sid(s)) {
        return Err(Stop::die("usage: --sid is not a session id"));
    }
    let ctx = Ctx::of_process().ok_or_else(|| "no plugin root".to_string())?;
    let file = ctx.asset_path("canary-baseline.json");
    let read = || {
        fs::read_file(&file, None)
            .and_then(|raw| jsonc::decode(&raw).ok())
            .filter(util::is_hash)
    };
    // whose call it is: before the run context, whose root checks start git
    if let Some(d) = read() {
        Baseline::read(&d).ok_or(Stop::Perl)?;
    }
    let mut rc = RunCtx::start(Init {
        sub: "smoke",
        sid: Some(sid.unwrap_or(b"smoke").to_vec()),
        flags: flags_from(&opt),
        ..Init::default()
    })?;
    let root = rc.ctx.root.clone();
    // the baseline that counts: read after the root checks, as in Perl
    let doc = read();
    let base = match &doc {
        None => None,
        Some(d) => Some(Baseline::read(d).ok_or(Stop::Perl)?),
    };

    let mut rep = Report::default();
    let what = match &base {
        Some(b) => cat(&[&a("Claude Code "), &b.cc_version]),
        None => a("assets/canary-baseline.json missing"),
    };
    rep.check("baseline", Some(base.is_some()), what);
    let bin = claude_bin(opt.value("claude"));
    let ver = version(bin.as_deref()).unwrap_or_else(|| a("unknown"));
    let skip = opt.truthy("skip-cli");
    if skip {
        rep.check("validate", None, a("skipped by flag"));
        rep.check("test", None, a("skipped by flag"));
    } else if let Some(bin) = &bin {
        let validate: &[&[u8]] = &[bin, b"plugin", b"validate", &root, b"--strict"];
        let test: &[&[u8]] = &[bin, b"plugin", b"test", &root];
        for (name, argv, ms) in [("validate", validate, VALIDATE_MS), ("test", test, TEST_MS)] {
            let exit = child(argv, ms).exit;
            rep.check(name, Some(exit == 0), a(&format!("exit {exit}")));
        }
    } else {
        rep.check("validate", Some(false), a("claude binary not found"));
    }
    if let Some(b) = &base {
        if let Some(why) = c8_unusable(b.c8) {
            let note = cat(&[&a("the baseline has "), &why, &a(", so C8 cannot compare")]);
            rep.check("c8", Some(false), note);
        } else if skip {
            rep.check("c8", None, a("skipped by flag"));
        } else if let Some(bin) = &bin {
            let (ok, note, info) = c8_compare(b.c8, bin);
            rep.check("c8", Some(ok), note);
            rep.lines.extend(info);
        } else {
            rep.check("c8", Some(false), a("claude binary not found"));
        }
        if let Some(c9) = &b.c9 {
            let (ok, note) = c9_check(c9, opt.value("types"), &ver)?;
            rep.check("c9", Some(ok), note);
        }
    }
    rep.lines.iter().for_each(args::out);

    let watch = rc.watch().map(<[u8]>::to_vec);
    let stream = match (sid, &watch) {
        (None, Some(w)) => util::join(&[w, b"/smoke.classic.jsonl"]),
        _ => b"classic".to_vec(),
    };
    let to = Emit {
        stream: &stream,
        ..Emit::default()
    };
    let version = ("version", Val::Str(ver.clone()));
    if let Some(fail) = rep.fail {
        rc.emit_with("smoke_fail", vec![("check", jsonc::s(fail)), version], &to);
        args::say(&format!("SMOKE FAIL {fail}"));
        return Ok(1);
    }
    if let Some(w) = &watch {
        clear_due(&util::join(&[w, b"/version.json"]), &ver)?;
        rc.emit_with("smoke_pass", vec![version], &to);
    }
    args::out(&cat(&[&a("SMOKE PASS "), &ver]));
    Ok(0)
}

/// An ASCII text of this file's.
fn a(s: &str) -> PStr {
    PStr::ascii(s)
}

/// The check lines, and the first check that failed.
#[derive(Default)]
struct Report {
    lines: Vec<PStr>,
    fail: Option<&'static str>,
}

impl Report {
    /// `ok`: None is a check left out.
    fn check(&mut self, name: &'static str, ok: Option<bool>, note: PStr) {
        let word = match ok {
            Some(true) => "ok",
            Some(false) => "FAIL",
            None => "skip",
        };
        let head = a(&format!("{word} {name} ("));
        self.lines.push(cat(&[&head, &note, &a(")")]));
        if ok == Some(false) {
            self.fail.get_or_insert(name);
        }
    }
}

/// After a pass: version.json without `smokeDue`, when it has one.
fn clear_due(file: &[u8], ver: &PStr) -> Result<(), Stop> {
    let doc = fs::read_file(file, None).and_then(|raw| jsonc::decode(&raw).ok());
    let Some(Val::Map(mut kv)) = doc else {
        return Ok(());
    };
    let is = |k: &PStr, name: &str| k.key_form().as_ref() == name.as_bytes();
    if !kv.iter().any(|(k, _)| is(k, "smokeDue")) {
        return Ok(());
    }
    kv.retain(|(k, _)| !is(k, "smokeDue") && !is(k, "lastSmokePass"));
    kv.push((a("lastSmokePass"), Val::Str(ver.clone())));
    let mut line = jsonc::encode_bytes(&Val::Map(kv));
    line.push(b'\n');
    Ok(util::write_atomic(file, &line, 0o600)?)
}

// ------------------------------------------------------------------ the binary

fn child(argv: &[&[u8]], timeout_ms: u64) -> children::Outcome {
    let argv: Vec<OsString> = argv.iter().map(|w| util::os_word(w)).collect();
    let o = children::Opts {
        timeout_ms,
        env: children::perl_route_env(),
        ..children::Opts::default()
    };
    children::run(&argv, &o)
}

/// _claude_bin: --claude, else CLAUDE_CODE_EXECPATH (an empty one of either: `claude` on PATH), when
/// it may be executed; its real path.
fn claude_bin(flag: Option<&[u8]>) -> Option<Vec<u8>> {
    let b = flag
        .map(<[u8]>::to_vec)
        .or_else(|| util::env("CLAUDE_CODE_EXECPATH"))
        .filter(|b| !b.is_empty())
        .or_else(|| children::which("claude").map(|p| fs::os_text(p.as_os_str())))?;
    let file = fs::path(&b);
    if !children::executable(&file) {
        return None;
    }
    // a link's own target: real_path folds `..` before it reads a link
    if std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_symlink())
        && let Ok(p) = std::fs::canonicalize(&file)
    {
        return Some(fs::os_text(plat::out_path(p).as_os_str()));
    }
    fs::real_path(&b)
}

/// _version: the binary's file name when it starts as a version, else the first one its --version
/// prints.
fn version(bin: Option<&[u8]>) -> Option<PStr> {
    let bin = bin?;
    let name = fs::basename(bin);
    if versioned(&name) {
        return Some(PStr::bytes(&name));
    }
    let out = child(&[bin, b"--version"], VERSION_MS).out;
    find_version(&out).map(PStr::bytes)
}

/// `/^[0-9]+\.[0-9]+\.[0-9]+/`.
fn versioned(b: &[u8]) -> bool {
    let mut b = b;
    for part in 0..3 {
        if part > 0 {
            match b.strip_prefix(b".") {
                Some(rest) => b = rest,
                None => return false,
            }
        }
        let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
        if n == 0 {
            return false;
        }
        b = &b[n..];
    }
    true
}

/// `/([0-9]+\.[0-9]+\.[0-9]+\S*)/`.
fn find_version(out: &[u8]) -> Option<&[u8]> {
    // inside a run of digits nothing matches that did not match at its start
    let from = (0..out.len())
        .filter(|&i| i == 0 || !out[i - 1].is_ascii_digit())
        .find(|&i| versioned(&out[i..]))?;
    let rest = &out[from..];
    let end = rest.iter().position(|&c| space(c)).unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Perl's `\s` on a byte string.
fn space(c: u8) -> bool {
    matches!(c, 0x09..=0x0d | b' ')
}

// ------------------------------------------------------------------ the baseline

struct Baseline<'a> {
    cc_version: PStr,
    c8: Option<&'a Val>,
    /// None: no C9 part (an object), so no C9 line.
    c9: Option<Vec<Known>>,
}

/// A declaration C9 looks for, and the later forms of it that pass too (c9.also): one passes when
/// all its parts hash as listed.
struct Known {
    decl: Decl,
    also: Vec<Vec<Decl>>,
}

struct Decl {
    name: PStr,
    start: Rx,
    /// The hash listed for the name; None: none, or no text.
    hash: Option<PStr>,
}

type Pairs = [(PStr, Val)];

/// Perl's `$h->{$name}` with a name that is a value.
fn at<'a>(h: &'a Pairs, name: &PStr) -> Option<&'a Val> {
    h.iter()
        .rev()
        .find(|(k, _)| util::eq(k, name))
        .map(|x| &x.1)
}

/// `@{ $v || [] }` of a missing value, a null or a list; None: another value.
fn list(v: Option<&Val>) -> Option<&[Val]> {
    match v {
        None | Some(Val::Null) => Some(&[]),
        Some(Val::Arr(l)) => Some(l),
        _ => None,
    }
}

/// The same for an object.
fn dict(v: Option<&Val>) -> Option<&Pairs> {
    match v {
        None | Some(Val::Null) => Some(&[]),
        Some(Val::Map(kv)) => Some(kv),
        _ => None,
    }
}

impl Baseline<'_> {
    /// None: the call belongs to Perl (module text).
    fn read(doc: &Val) -> Option<Baseline<'_>> {
        let c9 = match doc.get("c9") {
            Some(c9) if util::is_hash(c9) => Some(knowns(c9)?),
            _ => None,
        };
        Some(Baseline {
            cc_version: util::scalar(doc.get("cc_version")?)?,
            c8: doc.get("c8").filter(|c| util::is_hash(c)),
            c9,
        })
    }
}

fn knowns(c9: &Val) -> Option<Vec<Known>> {
    let also = dict(c9.get("also"))?;
    decls(c9)?
        .into_iter()
        .map(|decl| {
            let forms = list(at(also, &decl.name))?;
            let also = forms.iter().map(decls).collect::<Option<_>>()?;
            Some(Known { decl, also })
        })
        .collect()
}

/// The specs of c9 or of one form, each with its hash.
fn decls(part: &Val) -> Option<Vec<Decl>> {
    if !util::is_hash(part) {
        return None;
    }
    let hashes = dict(part.get("hashes"))?;
    list(part.get("specs"))?
        .iter()
        .map(|s| {
            if !util::is_hash(s) {
                return None;
            }
            let name = util::plain_at(s, "name")?;
            let start = Rx::new(&util::plain_at(s, "start_re")?, Flags::default()).ok()?;
            // the lines are bytes
            start.runs_on(&PStr::bytes(b"")).ok()?;
            let hash = at(hashes, &name).and_then(util::plain);
            Some(Decl { name, start, hash })
        })
        .collect()
}

// ------------------------------------------------------------------ C8

/// A value whose text is all digits, as a number: what smoke.pl counts as a whole number.
fn whole(v: &Val) -> Option<Num> {
    let t = util::plain(v)?;
    if t.b.is_empty() || !t.b.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(match v {
        Val::Num(n) => *n,
        _ => jsonc::perl_num_from_literal(std::str::from_utf8(&t.b).ok()?),
    })
}

/// Perl's `<=>` of two whole numbers: exact between integers.
fn order(a: Num, b: Num) -> Ordering {
    let int = |n: Num| match n {
        Num::Iv(i) => Some(i128::from(i)),
        Num::Uv(u) => Some(i128::from(u)),
        Num::Nv(_) => None,
    };
    let real = |n: Num| match n {
        Num::Iv(i) => i as f64,
        Num::Uv(u) => u as f64,
        Num::Nv(f) => f,
    };
    match (int(a), int(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => real(a).total_cmp(&real(b)),
    }
}

/// _rare_max: None when it is missing or malformed.
fn rare_max(c8: &Val) -> Option<Num> {
    c8.get("rare_max").and_then(whole)
}

/// _rare: a whole number from 1 to `max` (with no max: any from 1).
fn rare(n: Num, max: Option<Num>) -> bool {
    order(n, Num::Iv(1)).is_ge() && max.is_none_or(|m| order(n, m).is_le())
}

/// c8.counts in the order of `sort keys`.
fn counts(c8: &Val) -> Vec<(&PStr, &Val)> {
    let mut kv: Vec<(&PStr, &Val)> = match c8.get("counts") {
        Some(Val::Map(kv)) => kv.iter().map(|(k, v)| (k, v)).collect(),
        _ => Vec::new(),
    };
    kv.sort_by(|x, y| x.0.key_form().cmp(&y.0.key_form()));
    kv
}

fn quoted(k: &PStr) -> PStr {
    cat(&[&a("\""), k, &a("\"")])
}

/// `join(', ', ...)`.
fn joined(l: &[PStr]) -> PStr {
    let comma = a(", ");
    let mut parts = Vec::new();
    for (i, x) in l.iter().enumerate() {
        if i > 0 {
            parts.push(&comma);
        }
        parts.push(x);
    }
    cat(&parts)
}

/// c8_unusable: why the baseline's C8 part cannot be compared.
fn c8_unusable(c8: Option<&Val>) -> Option<PStr> {
    let Some(c8) = c8 else {
        return Some(a("no c8 part"));
    };
    let want = counts(c8);
    if want.is_empty() {
        return Some(a("no c8 counts"));
    }
    let never = "which tools/canary-baseline never writes: an edited or broken baseline";
    if want.iter().any(|(k, _)| k.b.is_empty()) {
        let why = format!("a c8 count for an empty string (\"\"), {never}");
        return Some(a(&why));
    }
    let names = |f: &dyn Fn(&Val) -> bool| -> Vec<PStr> {
        let l = want.iter().filter(|(_, v)| f(v));
        l.map(|(k, _)| quoted(k)).collect()
    };
    let bad = names(&|v| whole(v).is_none());
    if !bad.is_empty() {
        let head = a("a c8 count that is not a whole number (");
        return Some(cat(&[&head, &joined(&bad), &a(")")]));
    }
    let zero = names(&|v| whole(v).is_some_and(|n| order(n, Num::Iv(0)).is_eq()));
    if !zero.is_empty() {
        let head = if zero.len() == 1 {
            "a c8 count of 0 ("
        } else {
            "c8 counts of 0 ("
        };
        let end = a(&format!("), {never}"));
        return Some(cat(&[&a(head), &joined(&zero), &end]));
    }
    // with no max every count of 1 or more is rare
    let max = rare_max(c8)?;
    if order(max, Num::Iv(0)).is_eq() {
        return Some(a("no rare string: c8.rare_max is 0"));
    }
    if names(&|v| whole(v).is_some_and(|n| rare(n, Some(max)))).is_empty() {
        let max = jsonc::fmt_num(max);
        let why = format!("no rare string: every c8 count is above c8.rare_max {max}");
        return Some(a(&why));
    }
    None
}

/// c8_compare, for a part c8_unusable takes: whether it passes, its note, the info lines.
fn c8_compare(c8: Option<&Val>, bin: &[u8]) -> (bool, PStr, Vec<PStr>) {
    let (want, max) = match c8 {
        Some(c8) => (counts(c8), rare_max(c8)),
        None => (Vec::new(), None),
    };
    let keys: Vec<&PStr> = want.iter().map(|(k, _)| *k).collect();
    let Some(have) = count_strings(bin, &keys, CHUNK) else {
        let note = cat(&[&a("cannot read "), &PStr::bytes(bin)]);
        return (false, note, Vec::new());
    };
    let (mut gone, mut info) = (Vec::new(), Vec::new());
    let (mut found, mut common) = (0, 0);
    for ((k, v), now) in want.iter().zip(have) {
        let n = whole(v);
        let is_rare = n.is_some_and(|n| rare(n, max));
        if is_rare {
            found += 1;
        } else {
            common += 1;
        }
        if n.is_some_and(|n| order(n, Num::Uv(now)).is_eq()) {
            continue;
        }
        let was = util::plain(v).unwrap_or_else(|| a(""));
        let d = cat(&[&quoted(k), &a(" "), &was, &a(&format!(" -> {now}"))]);
        if is_rare && now == 0 {
            gone.push(d);
            continue;
        }
        let why = if is_rare {
            "still there"
        } else {
            "a common word"
        };
        let end = a(&format!(" ({why}: information only)"));
        info.push(cat(&[&a("info c8 "), &d, &end]));
    }
    if !gone.is_empty() {
        return (false, cat(&[&a("gone: "), &joined(&gone)]), info);
    }
    let s = |n: i32| if n == 1 { "" } else { "s" };
    let note = format!(
        "{found} rare string{} found; {common} common word{} not compared",
        s(found),
        s(common)
    );
    (true, a(&note), info)
}

/// The bytes Perl's `index` looks for in a byte string: a character string's characters as
/// Latin-1, None (never found) with one above FF.
fn needle(k: &PStr) -> Option<Vec<u8>> {
    k.code_points()
        .into_iter()
        .map(|c| u8::try_from(c).ok())
        .collect()
}

/// A search for these bytes as they are.
fn literal(b: &[u8]) -> regex::bytes::Regex {
    let src: String = b.iter().map(|c| format!("\\x{c:02X}")).collect();
    regex::bytes::RegexBuilder::new(&src)
        .unicode(false)
        .size_limit(usize::MAX)
        .build()
        .expect("a literal")
}

/// count_strings: how often each string is in the file, read in rounds of `chunk` bytes with the
/// longest string's length less one carried over: a match counts in the round where it ends, and
/// the search for the next one starts after it. None when the file cannot be opened; a read that
/// fails ends it.
fn count_strings(path: &[u8], keys: &[&PStr], chunk: u64) -> Option<Vec<u64>> {
    use std::io::Read;
    let wanted: Vec<Option<(regex::bytes::Regex, usize)>> = keys
        .iter()
        .map(|k| {
            let b = needle(k).filter(|b| !b.is_empty())?;
            Some((literal(&b), b.len()))
        })
        .collect();
    let longest = keys.iter().map(|k| util::length(k)).max().unwrap_or(0);
    let over = longest.saturating_sub(1);
    let mut file = std::fs::File::open(fs::path(path)).ok()?;
    let mut n = vec![0; keys.len()];
    let mut data = Vec::new();
    loop {
        let carried = data.len();
        let _ = file.by_ref().take(chunk).read_to_end(&mut data);
        if data.len() == carried {
            return Some(n);
        }
        for (n, w) in n.iter_mut().zip(&wanted) {
            let Some((re, len)) = w else { continue };
            let mut pos = 0;
            while let Some(m) = re.find_at(&data, pos) {
                pos = m.start() + len;
                if pos > carried {
                    *n += 1;
                }
            }
        }
        data.drain(..data.len().saturating_sub(over));
    }
}

// ------------------------------------------------------------------ C9

const HOW: &str = ": type /plugin-authoring once in any Claude Code session, then run smoke again \
                   while it is open; or pass --types FILE";

fn c9_check(c9: &[Known], types: Option<&[u8]>, ver: &PStr) -> Result<(bool, PStr), Stop> {
    let file = match types {
        Some(t) => Some(t.to_vec()),
        None if versioned(&ver.b) => bundled_types(&ver.b),
        None => None,
    };
    let text = file
        .filter(|f| fs::path(f).is_file())
        .and_then(|f| fs::read_file(&f, None));
    let Some(text) = text else {
        let note = match types {
            Some(t) => cat(&[&a("no type declarations at "), &PStr::bytes(t)]),
            None => cat(&[&a("no type declarations for Claude Code "), ver, &a(HOW)]),
        };
        return Ok((false, note));
    };
    let lines: Vec<PStr> = util::split(&text, b'\n')
        .into_iter()
        .map(PStr::bytes)
        .collect();
    let mut changed = Vec::new();
    for k in c9 {
        // an error is an engine's own limit, which no shipped pattern comes near: the children
        // have run, so it ends the call
        if !known(k, &lines).map_err(|e| Stop::die(e.message()))? {
            changed.push(k.decl.name.clone());
        }
    }
    if !changed.is_empty() {
        return Ok((false, cat(&[&a("changed: "), &joined(&changed)])));
    }
    let count = a(&format!("{} declarations", c9.len()));
    let from = lines.first().and_then(|l| types_version(&l.b));
    let note = match from {
        Some(v) => cat(&[&count, &a("; Claude Code "), &PStr::bytes(v), &a(" types")]),
        None => count,
    };
    Ok((true, note))
}

/// c9_same.
fn known(k: &Known, lines: &[PStr]) -> Result<bool, RxErr> {
    if same(&k.decl, lines)? {
        return Ok(true);
    }
    for form in &k.also {
        let mut all = !form.is_empty();
        for d in form {
            all = all && same(d, lines)?;
        }
        if all {
            return Ok(true);
        }
    }
    Ok(false)
}

fn same(d: &Decl, lines: &[PStr]) -> Result<bool, RxErr> {
    let hash = decl_hash(lines, &d.start)?;
    Ok(match (hash, &d.hash) {
        (Some(h), Some(want)) => util::is(want, &h),
        _ => false,
    })
}

/// `m{^// Written by Claude Code (\S+?)\.?\r?$}` on a line without its newline.
fn types_version(line: &[u8]) -> Option<&[u8]> {
    let v = line.strip_prefix(b"// Written by Claude Code ")?;
    let v = v.strip_suffix(b"\r").unwrap_or(v);
    let v = match v.strip_suffix(b".") {
        Some(short) if !short.is_empty() => short,
        _ => v,
    };
    (!v.is_empty() && !v.iter().any(|&c| space(c))).then_some(v)
}

fn find(hay: &[u8], what: &[u8]) -> Option<usize> {
    hay.windows(what.len()).position(|w| w == what)
}

/// decl_hash: from the first line the pattern takes, without comments and the blanks around a
/// line, until every bracket is closed on a line that ends with `;`: sha256, 16 hex digits.
fn decl_hash(lines: &[PStr], start: &Rx) -> Result<Option<String>, RxErr> {
    let mut from = None;
    for (i, l) in lines.iter().enumerate() {
        if start.is_match(&Hay::new(l))? {
            from = Some(i);
            break;
        }
    }
    let Some(from) = from else { return Ok(None) };
    let (mut depth, mut in_block) = (0i64, false);
    let mut kept: Vec<Vec<u8>> = Vec::new();
    for l in &lines[from..] {
        let mut l = &l.b[..];
        if in_block {
            let Some(end) = find(l, b"*/") else { continue };
            l = &l[end + 2..];
            in_block = false;
        }
        // the comments that end on this line, then one that does not, then a line comment
        let mut code = Vec::new();
        while let Some(at) = find(l, b"/*") {
            let Some(end) = find(&l[at + 2..], b"*/") else {
                break;
            };
            code.extend_from_slice(&l[..at]);
            l = &l[at + 2 + end + 2..];
        }
        code.extend_from_slice(l);
        if let Some(at) = find(&code, b"/*") {
            code.truncate(at);
            in_block = true;
        }
        if let Some(at) = find(&code, b"//") {
            code.truncate(at);
        }
        let Some(first) = code.iter().position(|&c| !space(c)) else {
            continue;
        };
        let last = code.iter().rposition(|&c| !space(c)).unwrap_or(first);
        let code = &code[first..=last];
        for c in code {
            match c {
                b'{' | b'(' | b'[' => depth += 1,
                b'}' | b')' | b']' => depth -= 1,
                _ => {}
            }
        }
        kept.push(code.to_vec());
        if depth <= 0 && code.ends_with(b";") {
            break;
        }
    }
    let hash = sha::hex256(&kept.join(&b'\n'));
    Ok(Some(hash[..16].to_string()))
}

/// bundled_types: the declarations Claude Code `ver` wrote when its plugin-authoring skill loaded:
/// the newest plain file (never a link) whose first line names that version, under a claude-<uid>
/// folder this user owns, as another local user could have made the folder first.
#[cfg(unix)]
fn bundled_types(ver: &[u8]) -> Option<Vec<u8>> {
    use std::os::unix::fs::MetadataExt;
    if ver.contains(&b'/') {
        return None;
    }
    let me = fs::real_uid()?;
    let tmp = util::env("CLAUDE_CODE_TMPDIR")
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| b"/tmp".to_vec());
    let base = fs::real_path(&util::join(&[&tmp, format!("/claude-{me}").as_bytes()]))?;
    let m = std::fs::metadata(fs::path(&base)).ok()?;
    if !m.is_dir() || m.uid() != me {
        return None;
    }
    let dir = util::join(&[&base, b"/bundled-skills/", ver]);
    let head = util::join(&[b"// Written by Claude Code ", ver, b"."]);
    let end = b"/plugin-authoring/types/claude-code.d.ts";
    let mut best: Option<(i64, Vec<u8>)> = None;
    for n in util::list_dir(&dir) {
        let f = util::join(&[&dir, b"/", &n, end]);
        let p = fs::path(&f);
        if !std::fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) || !starts(&p, &head) {
            continue;
        }
        let at = std::fs::metadata(&p).map_or(0, |m| m.mtime());
        if best.as_ref().is_none_or(|(b, _)| at >= *b) {
            best = Some((at, f));
        }
    }
    best.map(|(_, f)| f)
}

/// Module text: no known place on Windows.
#[cfg(not(unix))]
fn bundled_types(_ver: &[u8]) -> Option<Vec<u8>> {
    None
}

/// Whether the file's first line is `head` (its end `\n` or `\r\n`, or none).
#[cfg(unix)]
fn starts(p: &std::path::Path, head: &[u8]) -> bool {
    use std::io::BufRead;
    let Ok(f) = std::fs::File::open(p) else {
        return false;
    };
    let mut l = Vec::new();
    let mut f = std::io::BufReader::new(f);
    if f.read_until(b'\n', &mut l).is_err() {
        return false;
    }
    if l.last() == Some(&b'\n') {
        l.pop();
        if l.last() == Some(&b'\r') {
            l.pop();
        }
    }
    l == head
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The limits are Perl's (the comparison in tests/cmd_smoke.rs waits for the first alone).
    #[test]
    fn the_time_limits_are_perls() {
        let p = crate::testkit::repo_dir().join("plugin/helper/cmd/smoke.pl");
        let pl = std::fs::read_to_string(p).unwrap();
        for (call, ms) in [
            ("'--version']", VERSION_MS),
            ("'validate', $root, '--strict']", VALIDATE_MS),
            ("'test', $root]", TEST_MS),
        ] {
            let want = format!("{call}, timeout_ms => {ms})");
            assert!(pl.contains(&want), "{want}");
        }
        assert_eq!(pl.matches("util::run(").count(), 3);
    }

    #[test]
    fn versions_are_found_as_perl_finds_them() {
        let text = |b: Option<&[u8]>| b.map(|b| String::from_utf8(b.to_vec()).unwrap());
        for (out, want) in [
            ("2.1.300 (Claude Code)\n", Some("2.1.300")),
            ("v12.3.4-b+c\tx", Some("12.3.4-b+c")),
            ("1.2 1.2. 1.2.x 7.8.9", Some("7.8.9")),
            ("1.2.3.4", Some("1.2.3.4")),
            ("1..2.3.4", Some("2.3.4")),
            ("1.2", None),
            ("", None),
        ] {
            assert_eq!(text(find_version(out.as_bytes())).as_deref(), want, "{out}");
        }
        for (rest, want) in [
            ("2.1.3.", Some("2.1.3")),
            ("2.1.3\r", Some("2.1.3")),
            ("2.1.3..\r", Some("2.1.3.")),
            (".", Some(".")),
            ("2 1", None),
            ("", None),
        ] {
            let l = format!("// Written by Claude Code {rest}");
            assert_eq!(text(types_version(l.as_bytes())).as_deref(), want, "{l}");
        }
    }

    /// Rounds of a few bytes: a match across a border counts once, and one that ends in the bytes
    /// carried over is not counted again.
    #[test]
    fn strings_are_counted_across_rounds() {
        let dir = crate::testkit::fresh_dir("smoke-count").unwrap();
        let p = dir.join("f");
        std::fs::write(&p, b"abcabcab--aaaaa--\xe9--abc").unwrap();
        let file = fs::os_text(p.as_os_str());
        let keys = [
            PStr::ascii("abc"),
            PStr::ascii("aa"),
            PStr::chars("\u{e9}"),
            PStr::chars("\u{e9}\u{3b1}"),
            PStr::ascii("b"),
        ];
        let keys: Vec<&PStr> = keys.iter().collect();
        for chunk in [3, 4, 7, 100] {
            let n = count_strings(&file, &keys, chunk).unwrap();
            assert_eq!((n[0], n[2], n[3], n[4]), (3, 1, 0, 4), "{chunk}");
        }
        assert_eq!(count_strings(&file, &keys, 100).unwrap()[1], 2);
        std::fs::remove_file(&p).unwrap();
        assert!(count_strings(&file, &keys, 100).is_none());
        std::fs::remove_dir(&dir).unwrap();
    }
}
