//! `queue check [<program>]` (plugin/helper/cmd/queue.pl): the read-only part of the queue_cmd
//! contract (assets/queue-contract.md) against a program, by default queue_cmd's: `list` once, as the
//! plugin runs it, then the file, the exit code, the time, the JSON, the schema tag and each key. One
//! line a check, then `QUEUE CHECK PASS` (exit 0) or `QUEUE CHECK FAIL <first failed check>` (exit 1).
//! It never calls `add` or `adopt`, which write, and writes nothing itself.
//!
//! A schema file with a pattern that only Perl takes makes the call Perl's, before the program runs.

use crate::args::{self, Stop};
use crate::corelib::ctx::Ctx;
use crate::corelib::queue;
use crate::corelib::queue_check::{at, check, kind, left_to_perl, same, show, sorted_keys};
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings_read::flags_from;
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::{self, OsKind, fs};
use crate::proc::run;
use crate::timefmt;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

/// $SID: the made-up session `list` is asked for.
const SID: &str = "00000000-0000-4000-8000-00000000c0de";
/// $WAIT_MS: the plugin's longest wait for a list; $FAST_MS: its shortest.
const WAIT_MS: u64 = 5000;
const FAST_MS: i64 = 1500;
/// $MAX_OUT: the longest reply the plugin reads.
const MAX_OUT: usize = 256 * 1024;
const USAGE: &str = "usage: queue check [<program>]";
const TAG: &str = "queue-stub/v1";

fn run(argv: &[OsString]) -> i32 {
    args::main(|| queue_check(&args::bytes_of(argv)))
}

fn a(s: &str) -> PStr {
    PStr::ascii(s)
}

/// The report: its lines and the first check that failed.
#[derive(Default)]
struct Report {
    lines: Vec<PStr>,
    failed: Option<&'static str>,
}

impl Report {
    fn say(&mut self, st: &str, name: &'static str, what: &[&PStr], fix: Option<&PStr>) {
        let what = util::cat(what);
        let head = a(&format!("{st} {name} ("));
        let mut line = util::cat(&[&head, &what, &a(")")]);
        if let Some(fix) = fix {
            line = util::cat(&[&line, &a("; fix: "), fix]);
        }
        self.lines.push(line);
        if st == "FAIL" && self.failed.is_none() {
            self.failed = Some(name);
        }
    }

    fn ok(&mut self, name: &'static str, what: &str) {
        self.say("ok", name, &[&a(what)], None);
    }

    fn fail(&mut self, name: &'static str, what: &str, fix: &str) {
        self.say("FAIL", name, &[&a(what)], Some(&a(fix)));
    }

    fn skip_list(&mut self, why: &str) {
        self.say("skip", "list", &[&a(why)], None);
    }

    fn end(mut self) -> i32 {
        let not = "add and adopt: they write, and the contract has no dry run; \
                   assets/queue-contract.md, Testing";
        self.say("note", "not checked", &[&a(not)], None);
        self.lines.iter().for_each(args::out);
        match self.failed {
            Some(name) => args::say(&format!("QUEUE CHECK FAIL {name}")),
            None => args::say("QUEUE CHECK PASS"),
        }
        i32::from(self.failed.is_some())
    }
}

fn queue_check(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let words = argv.get(1..).unwrap_or(&[]);
    let opt = super::parse("queue", argv.first().map(Vec::as_slice), words)?;
    if opt.rest.len() > 1 {
        return Err(Stop::die(USAGE));
    }
    // whose call it is; what the reply is held to is read when there is one
    let before = Ctx::of_process().and_then(|c| schema(&c));
    if before.as_ref().is_some_and(left_to_perl) {
        return Err(Stop::Perl);
    }
    let rc = RunCtx::start(Init {
        sub: "queue",
        flags: flags_from(&opt),
        ..Init::default()
    })?;
    let mut r = Report::default();
    let given = opt.rest.first();
    if given.is_none() {
        // the setting's own notes say why a value is not in force
        let notes = rc.settings.notes.iter();
        for n in notes.filter_map(|n| n.strip_prefix("queue_cmd: ")) {
            r.say("note", "queue_cmd", &[&util::text(n.as_bytes())], None);
        }
    }
    let cmd = match given {
        Some(p) => PStr::bytes(&absolute(p, &fs::here().unwrap_or_default(), OsKind::HOST)),
        None => rc.settings.text("queue_cmd"),
    };
    if let Some(prog) = program(&mut r, &cmd, given.is_none()) {
        list(&mut r, prog, &rc.ctx);
    }
    Ok(r.end())
}

/// The shipped schema of a reply. Anything but a file is none, and is not opened: it could block.
fn schema(ctx: &Ctx) -> Option<Val> {
    let file = ctx.asset_path("queue-stub.v1.schema.json");
    let raw = fs::path(&file)
        .is_file()
        .then(|| fs::read_file(&file, None));
    jsonc::decode(&raw??).ok()
}

/// The program as given: File::Spec's rel2abs of a path relative to the folder `here`. On Windows with `/`;
/// `/x` and `C:x` name no place there and stay, to be refused.
fn absolute(p: &[u8], here: &[u8], os: OsKind) -> Vec<u8> {
    let p = plat::output_form(p, os);
    let drive = os == OsKind::Windows && p.get(1) == Some(&b':');
    if p.is_empty() || p[0] == b'/' || drive {
        return p;
    }
    canonical(&util::join(&[here, b"/", &p]), os)
}

/// File::Spec::Unix's canonpath of an absolute path: no empty and no `.` parts, no `..` at the root;
/// any other `..` stays. On Windows below the drive or the share, which stays as it is.
fn canonical(p: &[u8], os: OsKind) -> Vec<u8> {
    let head = match (os, p) {
        (OsKind::Windows, [b'/', b'/', rest @ ..]) => {
            let ends = rest.iter().enumerate().filter(|(_, c)| **c == b'/');
            ends.map(|(i, _)| i + 2).nth(1).unwrap_or(p.len())
        }
        (OsKind::Windows, [_, b':', ..]) => 2,
        _ => 0,
    };
    let (head, p) = p.split_at(head);
    let parts = p
        .split(|c| *c == b'/')
        .filter(|s| !matches!(*s, b"" | b"."));
    let mut out = head.to_vec();
    for part in parts {
        if part != b".." || out.len() > head.len() {
            out.push(b'/');
            out.extend_from_slice(part);
        }
    }
    if out.len() == head.len() {
        out.push(b'/');
    }
    out
}

/// The checks of the file: the word that starts it when they pass.
fn program(r: &mut Report, cmd: &PStr, from_setting: bool) -> Option<OsString> {
    let no = "no program";
    if cmd.b.is_empty() {
        let fix = "pass the program's path, or set queue_cmd (README, \"Connect your own question \
                   queue\")";
        r.fail(
            "program",
            "queue_cmd is empty and no program was given",
            fix,
        );
        r.skip_list(no);
        return None;
    }
    let shown = util::abbrev(&cmd.b);
    let mut fail = |before: &str, after: &str, fix: &PStr, skip: &str| {
        r.say(
            "FAIL",
            "program",
            &[&a(before), &shown, &a(after)],
            Some(fix),
        );
        r.skip_list(skip);
        None
    };
    if !util::is_abs(&cmd.b) {
        let fix = a("set queue_cmd to the full path, starting with /");
        return fail("queue_cmd ", " is not a full path", &fix, no);
    }
    let Ok(m) = std::fs::metadata(fs::path(&cmd.b)) else {
        return fail("no file at ", "", &a("check the path"), no);
    };
    if !m.is_file() {
        return fail("", " is not a file", &a("name the program file itself"), no);
    }
    let Some(prog) = run::configured(&cmd.b) else {
        let fix = util::cat(&[&a("chmod +x "), &quoted(&util::text(&cmd.b))]);
        return fail("", " is not executable", &fix, "the program cannot run");
    };
    let from = if from_setting { ", from queue_cmd" } else { "" };
    r.say("ok", "program", &[&shown, &a(from)], None);
    Some(prog)
}

/// `_shq`: a text as one word of a POSIX shell.
fn quoted(t: &PStr) -> PStr {
    let mut b = vec![b'\''];
    for c in &t.b {
        match c {
            b'\'' => b.extend_from_slice(b"'\\''"),
            c => b.push(*c),
        }
    }
    b.push(b'\'');
    PStr { b, utf8: t.utf8 }
}

/// The checks of `list`, as the plugin runs it.
fn list(r: &mut Report, prog: OsString, ctx: &Ctx) {
    let argv = [
        prog,
        "list".into(),
        "--json".into(),
        "--session".into(),
        SID.into(),
    ];
    let t0 = timefmt::clock_ms();
    // one byte over the plugin's cap, so a longer reply is seen
    let o = queue::call(&argv, None, WAIT_MS, MAX_OUT + 1);
    let ms = timefmt::clock_ms() - t0;
    if o.timed_out {
        let fix = "answer list within 1.5 s: read only your own store, no network call";
        r.fail("list-time", &format!("no answer in {WAIT_MS} ms"), fix);
        return;
    }
    if o.exit != 0 {
        let (none, fix) = if o.exit == 127 {
            (
                ", or the program did not start",
                "start the file with a #! line naming its interpreter, for example #!/bin/sh",
            )
        } else {
            (
                "",
                "exit 0 with a reply for any session id, also one the program has never seen (list \
                 only reads)",
            )
        };
        let what = format!("list --json --session {SID}: exit {}{none}", o.exit);
        r.fail("list-exit", &what, fix);
        return;
    }
    r.ok("list-exit", "exit 0");
    if ms > FAST_MS {
        let fix = "answer list within 1.5 s, the plugin's shortest wait (3 s after a compaction, 5 s \
                   at a checkpoint)";
        r.fail("list-time", &format!("{ms} ms, over {FAST_MS} ms"), fix);
    } else {
        r.ok("list-time", &format!("{ms} ms, limit {FAST_MS} ms"));
    }
    if let Some(j) = reply(r, &o.out) {
        // one that came meanwhile and only Perl can apply counts as one that cannot be read
        let schema = schema(ctx).filter(|s| !left_to_perl(s));
        keys(r, &j, schema.as_ref());
    }
}

/// The reply as an object with the plugin's tag.
fn reply(r: &mut Report, out: &[u8]) -> Option<Val> {
    if out.len() > MAX_OUT {
        let fix = "print one JSON object of at most 256 KiB";
        r.fail("list-json", "the reply is over 256 KiB", fix);
        return None;
    }
    let j = match jsonc::decode_str(&util::text(out)) {
        Ok(j) if util::is_hash(&j) => j,
        other => {
            let what = match other {
                _ if !util::has_nonspace(&PStr::bytes(out)) => "nothing on stdout".to_string(),
                Ok(j) => format!("JSON {}, not an object", kind(&j)),
                Err(e) => format!("not JSON: {}", e.0.trim_end()),
            };
            let fix = "print one JSON object on stdout and nothing else; write any log to stderr";
            r.fail("list-json", &what, fix);
            return None;
        }
    };
    r.ok("list-json", &format!("one object, {} bytes", out.len()));
    let Some(tag) = j.get("schema") else {
        let what = "no \"schema\" key: the plugin reads nothing from the reply, queue: degraded \
                    (untagged)";
        r.fail("list-schema", what, "add \"schema\": \"queue-stub/v1\"");
        return None;
    };
    if !same(tag, &jsonc::s(TAG)) {
        let end = ": the plugin reads nothing from the reply, queue: degraded (schema)";
        let what = [&a("\"schema\" is "), &show(tag), &a(end)];
        let fix = a("set \"schema\" to \"queue-stub/v1\"");
        r.say("FAIL", "list-schema", &what, Some(&fix));
        return None;
    }
    r.ok("list-schema", TAG);
    Some(j)
}

/// Every key against the shipped schema.
fn keys(r: &mut Report, j: &Val, schema: Option<&Val>) {
    let props = schema.and_then(|s| s.get("properties"));
    let Some(props) = props.filter(|p| util::is_hash(p)) else {
        let what = "assets/queue-stub.v1.schema.json is missing or unreadable";
        r.fail("list-keys", what, "reinstall the plugin");
        return;
    };
    let required: Vec<PStr> = match schema.and_then(|s| s.get("required")) {
        Some(Val::Arr(l)) => l.iter().filter_map(util::scalar).collect(),
        _ => Vec::new(),
    };
    let needed = |k: &PStr| required.iter().any(|r| util::eq(r, k));
    let mut all = required.clone();
    all.extend(sorted_keys(props).into_iter().filter(|k| !needed(k)));
    let (mut bad, mut seen) = (Vec::new(), Vec::new());
    let q = a("\"");
    for k in all {
        let about = at(props, &k)
            .and_then(|p| p.get("description"))
            .and_then(util::scalar);
        let Some(v) = at(j, &k) else {
            if needed(&k) {
                let mut fix = util::cat(&[&a("add \""), &k, &q]);
                if let Some(d) = &about {
                    fix = util::cat(&[&fix, &a(": "), d]);
                }
                r.say("FAIL", "list-keys", &[&a("no \""), &k, &q], Some(&fix));
                bad.push(k);
            }
            continue;
        };
        let mut why = check(v, at(props, &k).unwrap_or(&Val::Null));
        let own = |v: &Val| util::scalar(v).is_some_and(|v| util::is(&v, SID));
        if why.is_none() && util::is(&k, "session") && !own(v) {
            // the schema cannot name the id that was sent
            let end = a(&format!(", not the --session value {SID}"));
            why = Some(util::cat(&[&a("is "), &show(v), &end]));
        }
        match why {
            Some(why) => {
                let fix = about.map(|d| util::cat(&[&q, &k, &a("\" must be "), &d]));
                let what = [&q, &k, &a("\" "), &why];
                r.say("FAIL", "list-keys", &what, fix.as_ref());
                bad.push(k);
            }
            None => seen.push(k),
        }
    }
    if bad.is_empty() {
        r.say("ok", "list-keys", &[&util::join_with(", ", &seen)], None);
    }
    match j.get("commands") {
        None => {
            let what = "none listed: the plugin calls list and adopt, never add";
            r.say("note", "commands", &[&a(what)], None);
        }
        Some(Val::Arr(l)) if !bad.iter().any(|k| util::is(k, "commands")) => {
            let l: Vec<PStr> = l.iter().filter_map(util::plain).collect();
            let adds = l.iter().any(|c| util::is(c, "add"));
            let end = if adds {
                ""
            } else {
                "; no add: the plugin queues no question"
            };
            r.say(
                "ok",
                "commands",
                &[&util::join_with(", ", &l), &a(end)],
                None,
            );
        }
        Some(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_program_keeps_the_drive() {
        let at = |p: &str, here: &str, os| {
            String::from_utf8(absolute(p.as_bytes(), here.as_bytes(), os)).unwrap()
        };
        for (p, want) in [
            ("bin/queue.exe", "C:/repo/bin/queue.exe"),
            (r".\bin\queue.exe", "C:/repo/bin/queue.exe"),
            ("bin//x/./q", "C:/repo/bin/x/q"),
            (r"D:\q.exe", "D:/q.exe"),
            ("/q.exe", "/q.exe"),
            ("C:q.exe", "C:q.exe"),
            ("", ""),
        ] {
            assert_eq!(at(p, "C:/repo", OsKind::Windows), want, "{p}");
        }
        assert_eq!(at("../q", "C:/", OsKind::Windows), "C:/q");
        assert_eq!(at("q", "//srv/share/w", OsKind::Windows), "//srv/share/w/q");
        assert_eq!(at("../q", "//srv/share", OsKind::Windows), "//srv/share/q");
        // as File::Spec has it on unix, where `\\` is a letter of a name
        assert_eq!(at("./a//b", "/w", OsKind::Unix), "/w/a/b");
        assert_eq!(at("../q", "/", OsKind::Unix), "/q");
        assert_eq!(at(r"a\b", "/w", OsKind::Unix), r"/w/a\b");
        assert_eq!(at("/x/./y", "/w", OsKind::Unix), "/x/./y");
    }
}
