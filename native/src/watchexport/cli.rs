//! watchexport/cli: `report` and `report verify` (plugin/helper/lib/watch/export.pm `cli`, `verify_cli`):
//! the arguments, the output folder, the zip and the lines on the screen. What it writes: the zip (never
//! over a file that is there), the local salt, the install id and a `report_withheld` row per file left
//! out; `--dry-run` writes nothing. Nothing is uploaded.

use super::build::{self, Ask, Built, Reason};
use super::identity::{self, From};
use super::readme::With;
use super::scan::Scanner;
use super::schema::{self, CONTENT};
use super::{config, content, verify};
use crate::args::Stop;
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings_rules::repo_roots;
use crate::corelib::util;
use crate::exit;
use crate::jsonc::{self, Val};
use crate::plat::fs;
use crate::watch::ctx::{By, Ctx};
use crate::watch::{files, io};
use crate::{lock, seams, sha};
use std::collections::BTreeSet;
use std::time::Instant;

/// $MAX_MB_DEFAULT.
const MAX_MB: usize = 20;
/// The most `report verify` reads of a zip.
const ZIP_MAX: usize = 256 << 20;

const USAGE: [&str; 3] = [
    "usage: report [--dry-run] [--since <N>d|<YYYY-MM-DD>] [--out DIR] [--max-mb N] [--with-summaries]",
    "              [--with-handoffs]",
    "       report verify --zip FILE",
];

/// _usage.
fn usage() -> i32 {
    USAGE.iter().for_each(|l| exit::err_line(l));
    64
}

fn print(parts: &[&[u8]]) {
    exit::out(&parts.concat());
}

fn say(text: &str) {
    exit::out(text.as_bytes());
}

fn refuse(why: &str) {
    print(&[b"REFUSED: ", why.as_bytes(), b"\n"]);
}

/// report.pl: a die is `report: internal error`, with the text of one that is the report's own.
fn died(e: &str) -> i32 {
    let e = e.split('\n').next().unwrap_or("");
    let own = e.strip_prefix("report: ").filter(|t| {
        (1..=60).contains(&t.len()) && t.bytes().all(|c| c.is_ascii_lowercase() || c == b' ')
    });
    let own = own.map_or(String::new(), |t| format!(" ({t})"));
    exit::err_line(&format!("report: internal error{own}"));
    70
}

// ------------------------------------------------------------------ the arguments

#[derive(Default)]
struct Opts {
    dry: bool,
    since: Option<Vec<u8>>,
    out: Option<Vec<u8>>,
    max_mb: Option<usize>,
    with: With,
}

/// `[1-9][0-9]{0,3}`.
fn megabytes(b: &[u8]) -> Option<usize> {
    let ok = (1..=4).contains(&b.len()) && b[0] != b'0' && b.iter().all(u8::is_ascii_digit);
    ok.then(|| b.iter().fold(0, |n, c| n * 10 + usize::from(c - b'0')))
}

/// A long flag's value in the same word; none when it is empty or holds a line end (Perl's `(.+)`).
fn joined<'a>(word: &'a [u8], flag: &str) -> Option<&'a [u8]> {
    let v = word.strip_prefix(flag.as_bytes())?;
    (!v.is_empty() && !v.contains(&b'\n')).then_some(v)
}

/// None: a usage error.
fn parse(argv: &[Vec<u8>]) -> Option<Opts> {
    let mut o = Opts::default();
    let mut a = argv.iter();
    while let Some(x) = a.next() {
        match x.as_slice() {
            b"--dry-run" => o.dry = true,
            b"--since" => o.since = Some(a.next()?.clone()),
            b"--out" => o.out = Some(a.next().filter(|d| !d.is_empty())?.clone()),
            b"--max-mb" => o.max_mb = Some(megabytes(a.next()?)?),
            // only on the command line, each after the user's own yes to that kind in this run
            b"--with-summaries" => o.with.summaries = true,
            b"--with-handoffs" => o.with.handoffs = true,
            x => {
                if let Some(v) = joined(x, "--since=") {
                    o.since = Some(v.to_vec());
                } else if let Some(v) = joined(x, "--out=") {
                    o.out = Some(v.to_vec());
                } else {
                    o.max_mb = Some(megabytes(joined(x, "--max-mb=")?)?);
                }
            }
        }
    }
    Some(o)
}

// ------------------------------------------------------------------ the run's context

pub struct Run {
    pub rc: RunCtx,
    pub ctx: Ctx,
    /// The spec in the watcher's form; an empty object when there is none.
    pub spec: Val,
    pub brand: String,
}

/// watch::ctx::init as report.pl calls it: with no run context, so the folders are the settings' own
/// (a refused one is refused, never replaced), and the rows it writes stand for no session. No root is
/// checked until the command asks (`Ctx::refused`): a call that writes nothing under them starts no git.
pub fn start() -> Result<Run, Stop> {
    let mut rc = RunCtx::start(Init {
        sub: "report",
        no_roots: true,
        ..Init::default()
    })?;
    let mut ctx = Ctx::new(&mut rc, Val::Null);
    let log = ctx.settings.log_dir.clone();
    let watch = if log.is_empty() {
        util::join(&[&ctx.root, b"/.watch"])
    } else {
        log
    };
    let slashes = watch.iter().rev().take_while(|c| **c == b'/').count();
    ctx.watch = watch[..watch.len() - slashes].to_vec();
    ctx.sid = Some(b"unknown".to_vec());
    ctx.cc_version = Val::Null;
    let spec = io::read_json_file(&util::join(&[
        &ctx.plugin_root,
        b"/assets/handoff-spec.json",
    ]));
    let spec = spec
        .filter(util::is_hash)
        .unwrap_or_else(|| Val::Map(Vec::new()));
    let brand = String::from_utf8_lossy(&ctx.brand).into_owned();
    Ok(Run {
        rc,
        ctx,
        spec,
        brand,
    })
}

// ------------------------------------------------------------------ the output folder

/// `-w $dir`, with the rights in force.
#[cfg(unix)]
fn writable(dir: &[u8]) -> bool {
    let Ok(p) = std::ffi::CString::new(dir) else {
        return false;
    };
    // SAFETY: p is a NUL-terminated path, live across the call.
    unsafe { libc::faccessat(libc::AT_FDCWD, p.as_ptr(), libc::W_OK, libc::AT_EACCESS) == 0 }
}

/// Windows: the read-only mark of a folder says nothing; the write itself tells.
#[cfg(windows)]
fn writable(dir: &[u8]) -> bool {
    fs::path(dir).is_dir()
}

/// _in_git: a `.git` in the folder or above it.
fn in_git(dir: &[u8]) -> bool {
    let real = util::abs_path(dir).unwrap_or_else(|| dir.to_vec());
    let at = fs::path(&real);
    at.ancestors().any(|p| p.join(".git").exists())
}

/// out_dir: where the zip goes, and whether that is the folder under the logs; None when the folder given
/// cannot be written. `<link>/..` is the folder above the link's target, the one that was checked.
fn out_dir(ctx: &Ctx, given: Option<&[u8]>) -> Option<(Vec<u8>, bool)> {
    let real = |d: &[u8]| util::abs_path(d).unwrap_or_else(|| d.to_vec());
    if let Some(d) = given {
        return (fs::path(d).is_dir() && writable(d)).then(|| (real(d), false));
    }
    let own = util::env("HOME").map(|h| util::join(&[&h, b"/Downloads"]));
    let own = own.filter(|d| {
        let p = fs::path(d);
        p.is_dir() && writable(d) && !p.is_symlink() && !in_git(d)
    });
    Some(match own {
        Some(d) => (real(&d), false),
        None => (util::join(&[&ctx.watch, b"/reports"]), true),
    })
}

// ------------------------------------------------------------------ the salt and the install id

fn created(path: &[u8], data: &[u8]) -> Result<(), String> {
    io::excl_create(path, data)
        .map(|_| ())
        .map_err(|e| e.0.to_string())
}

fn random(n: usize) -> Result<Vec<u8>, String> {
    sha::os_random(n).ok_or_else(|| "report: no random source".to_string())
}

/// keys_for: the salt of the keyed hashes and the install id, made on the first real run. A dry run makes
/// neither: the salt is then one of its own.
pub fn keys_for(watch: &[u8], dry: bool) -> Result<(Vec<u8>, Option<String>), String> {
    let salt_file = util::join(&[watch, b"/export-salt"]);
    // looked at first: a FIFO is not opened
    let read = |p: &[u8]| {
        let p = Some(p).filter(|p| content::plain_file(p))?;
        fs::read_file(p, Some(64))
    };
    let whole = |s: &Vec<u8>| s.len() == 32;
    let salt = match read(&salt_file).filter(whole) {
        Some(s) => s,
        None if dry => random(32)?,
        None => {
            created(&salt_file, &random(32)?)?;
            let made = fs::read_file(&salt_file, Some(64)).filter(whole);
            made.ok_or("report: salt")?
        }
    };
    let id_file = util::join(&[watch, b"/install-id"]);
    let id_of = |b: Vec<u8>| {
        let n = b.iter().rev().take_while(|c| io::space(**c)).count();
        let t = String::from_utf8(b[..b.len() - n].to_vec()).ok()?;
        let hex = |c: u8| matches!(c, b'0'..=b'9' | b'a'..=b'f');
        (t.len() == 16 && t.bytes().all(hex)).then_some(t)
    };
    let id = match read(&id_file).and_then(id_of) {
        Some(id) => Some(id),
        None if dry => None,
        None => {
            let own = format!("{}\n", sha::hex(&random(8)?));
            created(&id_file, own.as_bytes())?;
            let made = fs::read_file(&id_file, Some(64)).and_then(id_of);
            Some(made.ok_or("report: install id")?)
        }
    };
    Ok((salt, id))
}

// ------------------------------------------------------------------ the lines

/// _human.
fn human(n: usize) -> String {
    let f = n as f64;
    match n {
        0..1024 => format!("{n} B"),
        1024..1_048_576 => format!("{:.1} KB", f / 1024.0),
        _ => format!("{:.1} MB", f / 1_048_576.0),
    }
}

/// util_abbrev: a path with the home folder as `~`.
fn abbrev(p: Option<&Vec<u8>>) -> Vec<u8> {
    let Some(p) = p else { return b"?".to_vec() };
    let home = util::env("HOME").unwrap_or_default();
    let n = home.iter().rev().take_while(|c| **c == b'/').count();
    let home = &home[..home.len() - n];
    match p.strip_prefix(home) {
        Some(rest) if !home.is_empty() && (rest.is_empty() || rest[0] == b'/') => {
            util::join(&[b"~", rest])
        }
        _ => p.clone(),
    }
}

/// _file_kind: a withheld file as its row names it.
fn file_kind(name: &str) -> &str {
    if name.starts_with("rows/") {
        return "rows";
    }
    if let Some(kind) = schema::content_kind(name.as_bytes()) {
        return kind;
    }
    let cut = name
        .rsplit_once('.')
        .filter(|(_, end)| !end.is_empty() && end.bytes().all(|c| c.is_ascii_lowercase()));
    cut.map_or(name, |(head, _)| head)
}

/// The word of one content file and that of its kind's closing line.
fn content_words(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "summaries" => ("SUMMARY", "SUMMARIES"),
        _ => ("HANDOFF", "HANDOFFS"),
    }
}

/// FILES, and TRUNCATED when rows were left out.
fn files_lines(b: &Built) {
    let date = |t: Option<f64>| t.map_or("?".to_string(), files::local_date);
    let names = || b.entries.iter().map(|(n, _)| n.as_str());
    let kind = |n: &str| schema::content_kind(n.as_bytes());
    let rows = names().filter(|n| n.starts_with("rows/")).count();
    let mut l: Vec<String> = names()
        .filter(|n| !n.starts_with("rows/") && kind(n).is_none())
        .map(String::from)
        .collect();
    if rows > 0 {
        let (from, to) = (date(b.from), date(b.to));
        l.push(format!(
            "rows/ ({rows} sessions, {} rows, {from}..{to})",
            b.rows
        ));
    }
    for (k, _) in CONTENT {
        let n = names().filter(|n| kind(n) == Some(k)).count();
        if n > 0 {
            l.push(format!("{k}/ ({n} files)"));
        }
    }
    say(&format!("FILES {}: {}\n", b.entries.len(), l.join(", ")));
    if b.truncated {
        say(&format!(
            "TRUNCATED: over --max-mb, the newest rows are kept (from {})\n",
            date(b.from)
        ));
    }
}

/// Each summary and handoff in the zip, and every file left out. A source path is shown here, on the
/// user's screen, never in the zip.
fn content_lines(b: &Built) {
    for (k, _) in CONTENT {
        let own = |n: &str| schema::content_kind(n.as_bytes()) == Some(k);
        for (name, data) in b.entries.iter().filter(|(n, _)| own(n)) {
            let head = format!("{} {name} {} from ", content_words(k).0, human(data.len()));
            let from = abbrev(b.sources.get(name));
            print(&[head.as_bytes(), &from, b"\n"]);
        }
    }
    for w in &b.withheld {
        let free = schema::content_kind(w.file.as_bytes()).is_some();
        let why = match &w.reason {
            Reason::Identity(_) if free => b"identity: your names, paths or hosts".to_vec(),
            Reason::Identity(_) => b"identity; please tell the developer".to_vec(),
            Reason::Account => b"identity: your account's name could not be read".to_vec(),
            Reason::Secret(l) => util::join(&[b"secret: ", &l.join(&b","[..])]),
        };
        print(&[b"WITHHELD ", w.file.as_bytes(), b" (", &why, b")"]);
        if free {
            print(&[b" from ", &abbrev(b.sources.get(&w.file))]);
        }
        print(&[b"\n"]);
    }
}

/// What is not in the zip, by the kinds added.
fn left_out_lines(with: With) {
    let kinds = || CONTENT.iter().map(|(k, _)| *k);
    for k in kinds().filter(|k| with.has(k)) {
        say(&format!(
            "{}: added at your request; secrets and your names, paths and hosts were scanned, but business \
             content is not masked\n",
            content_words(k).1
        ));
    }
    if !with.any() {
        say(
            "NOT INCLUDED: conversation text, summaries, handoffs, commands, file paths, repo and branch \
             names, settings paths\n",
        );
        return;
    }
    let mut out: Vec<&str> = kinds().filter(|k| !with.has(k)).collect();
    out.push("settings paths");
    let inside: Vec<String> = kinds()
        .filter(|k| with.has(k))
        .map(|k| format!("{k}/"))
        .collect();
    say(&format!(
        "NOT INCLUDED: {}; outside {} also conversation text, commands, file paths, repo and branch names\n",
        out.join(", "),
        inside.join(" and ")
    ));
}

// ------------------------------------------------------------------ report

/// The body of `report` and `report verify`.
pub fn run(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    if argv.first().is_some_and(|a| a == b"verify") {
        return verify_zip(&argv[1..]);
    }
    let Some(o) = parse(argv) else {
        return Ok(usage());
    };
    let started = Instant::now();
    let run = start()?;
    let since = match o.since.as_deref().map(|s| content::since(s, run.ctx.now)) {
        Some(Err(())) => return Ok(usage()),
        since => since.and_then(Result::ok),
    };
    Ok(report(run, &o, since, started).unwrap_or_else(|e| died(&e)))
}

fn report(mut run: Run, o: &Opts, since: Option<f64>, started: Instant) -> Result<i32, String> {
    // a real run writes under the watch folder: with it or the handoff root refused, nothing runs
    if !o.dry
        && let Some(why) = run.ctx.refused(&run.rc)
    {
        refuse(why);
        return Ok(3);
    }
    let Run {
        rc,
        ctx,
        spec,
        brand,
    } = &run;
    let Some((dir, fallback)) = out_dir(ctx, o.out.as_deref()) else {
        refuse("output folder not writable");
        return Ok(73);
    };
    let (salt, install_id) = keys_for(&ctx.watch, o.dry)?;
    let system = identity::system();
    let roots = repo_roots(rc.settings.value("repo_roots")).roots;
    let no_git = seams::get("STORE_TEST_NO_GIT").is_some_and(|v| v == "1");
    let from = From {
        root: &ctx.root,
        repo_roots: &roots,
        no_git,
        system: &system,
    };
    let (names, mut account) = identity::names(&from);
    let words = identity::vocabulary(brand, spec, &system);
    let available = [
        ("summaries", content::summary_files(&ctx.root, since)),
        ("handoffs", content::handoff_files(&ctx.root, since)),
    ];
    let added = available.iter().filter(|(k, _)| o.with.has(k));
    // free text is held against the names as they are once it was found, as in Perl, and those before
    let mut all = names.clone();
    if o.with.any() {
        let (now, known) = identity::names(&from);
        all.extend(now);
        account |= known;
    }
    let mut scan = Scanner::new(rc);
    let built = build::build(
        &Ask {
            ctx,
            spec,
            brand,
            config: config::config(&rc.ctx, &rc.settings, rc.spec.as_ref().ok()),
            system: &system,
            since,
            max_bytes: o.max_mb.unwrap_or(MAX_MB) << 20,
            salt: &salt,
            install_id: install_id.as_deref(),
            identity: &identity::list(&names, &words),
            identity_all: &identity::list(&all, &BTreeSet::new()),
            account,
            added: added.cloned().collect(),
            with: o.with,
            started,
        },
        &mut scan,
    )?;
    let name = build::zip_name(brand, ctx.now, install_id.as_deref());
    let path = util::join(&[&dir, b"/", name.as_bytes()]);
    if !o.dry {
        if fallback && fs::mkdir_p(&dir).is_err() {
            refuse("output folder not writable");
            return Ok(73);
        }
        if !write_new(&path, &built.zip) {
            return Ok(73);
        }
        for w in &built.withheld {
            let f = vec![
                ("reason", jsonc::s(w.reason.word())),
                ("file_kind", jsonc::s(file_kind(&w.file))),
            ];
            let by = By {
                actor: Some(b"unknown"),
                writer: Some(b"helper"),
            };
            ctx.log_row("report_withheld", f, by);
        }
    }
    let size = human(built.zip.len());
    let note: &[u8] = if o.dry {
        b" (dry run: nothing written)\n"
    } else {
        b"\n"
    };
    print(&[b"REPORT ", &path, b" ", size.as_bytes(), note]);
    files_lines(&built);
    if o.dry {
        for (kind, l) in &available {
            let bytes: u64 = l.iter().map(|f| f.bytes).sum();
            let kb = bytes.div_ceil(1024);
            say(&format!("{kind}: {} available ({kb} KB)\n", l.len()));
        }
    }
    content_lines(&built);
    left_out_lines(o.with);
    say("SEND: attach this file to a message to the developer. Nothing was uploaded.\n");
    if !o.dry {
        if cfg!(target_os = "macos") {
            print(&[b"REVEAL: ! open -R \"", &path, b"\"\n"]);
            print(&[
                b"COPY:   ! osascript -e 'set the clipboard to (POSIX file \"",
                &path,
                b"\")'\n",
            ]);
        } else {
            print(&[b"REVEAL: ! xdg-open \"", &dir, b"\"\n"]);
        }
    }
    Ok(0)
}

/// _write_new: the zip under a name nobody has: the whole file or none, and never over a file or a link
/// that is there (mod.rs, the output-name rule).
fn write_new(path: &[u8], data: &[u8]) -> bool {
    match lock::publish(path, data) {
        Ok(true) => return true,
        Ok(false) => refuse("output file exists"),
        Err(_) => refuse("output folder not writable"),
    }
    false
}

// ------------------------------------------------------------------ report verify

/// verify_cli.
fn verify_zip(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let mut zip: Option<Vec<u8>> = None;
    let mut a = argv.iter();
    while let Some(x) = a.next() {
        if x == b"--zip" {
            zip = a.next().cloned();
        } else if let Some(v) = joined(x, "--zip=") {
            zip = Some(v.to_vec());
        } else {
            return Ok(usage());
        }
    }
    let Some(zip) = zip.filter(|z| !z.is_empty()) else {
        return Ok(usage());
    };
    let run = start()?;
    let data = Some(&zip).filter(|z| content::plain_file(z));
    let Some(data) = data.and_then(|z| fs::read_file(z, Some(ZIP_MAX))) else {
        say("VERIFY FAIL unreadable\n");
        return Ok(1);
    };
    let problems = verify::problems(&data, &mut Scanner::new(&run.rc));
    for p in &problems {
        print(&[b"VERIFY FAIL ", p, b"\n"]);
    }
    if problems.is_empty() {
        say("VERIFY OK\n");
        return Ok(0);
    }
    Ok(1)
}
