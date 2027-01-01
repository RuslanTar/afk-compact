//! core_calls: the rest of what the skill commands ask of the core layer (plugin/helper/lib/skills/core.pm),
//! and begin.pm's reading of a sidecar slot. Where Perl's wrapper catches an error the answer here says
//! so; where it does not, the command ends with it.

use super::cli::End;
use super::core::Hit;
use super::core_queue::Mode;
use super::perl::{S, join};
use super::sctx::Sctx;
use super::sutil::{self, glue, list_dir, text_deep};
use crate::corelib::bucket::{self, Bucket};
use crate::corelib::detect::{self, Facts, Grammar, Scan};
use crate::corelib::evidence::{self, Caps, Status};
use crate::corelib::files_gate::{self, Class};
use crate::corelib::gsd::state as gsd;
use crate::corelib::ledger::{self, Diff};
use crate::corelib::queue::{self, Lane};
use crate::corelib::rc::RunCtx;
use crate::corelib::settings::FORMER_NAMES;
use crate::corelib::util;
use crate::corelib::{alias_scan, jobrec, ledgermerge, sessions, spec};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use std::ffi::OsString;
use std::sync::Arc;

/// skills::core::watch_dir: the watch folder in force (log_dir, or its safe default).
pub fn watch_dir(c: &Sctx) -> Option<PStr> {
    c.rc.watch().map(util::text)
}

/// skills::core::sid_dir: this session's folder there.
pub fn sid_dir(c: &Sctx) -> Option<PStr> {
    c.rc.sid_dir().map(|d| util::text(&d))
}

/// skills::core::sidecar_newest: the slot with the highest seq in `<sid_dir>/bg`, and its path; the first
/// by name of equal ones.
pub fn sidecar_newest(sid_dir: &PStr) -> Option<(Val, PStr)> {
    let dir = glue(&[sid_dir, &"/bg"]);
    let mut best: Option<(Val, PStr, f64)> = None;
    for f in list_dir(&dir) {
        let n = f.b.strip_prefix(b"slot-");
        let n = n.and_then(|n| n.strip_suffix(b".json"));
        if !n.is_some_and(|n| !n.is_empty() && n.iter().all(u8::is_ascii_digit)) {
            continue;
        }
        let p = glue(&[&dir, &"/", &f]);
        let raw = sutil::read_file(&p, Some(262_144));
        let Some(d) = raw
            .and_then(|r| sutil::json_decode(&r))
            .filter(util::is_hash)
        else {
            continue;
        };
        let seq = crate::corelib::sidecar::seq(&d);
        if best.as_ref().is_none_or(|b| seq > b.2) {
            best = Some((d, p, seq));
        }
    }
    best.map(|(d, p, _)| (d, p))
}

/// One task of a sidecar slot, as begin and inventory read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: Option<PStr>,
    pub kind: PStr,
    pub status: Option<PStr>,
    pub output: Option<PStr>,
}

/// skills::begin::sidecar_tasks.
pub fn sidecar_tasks(d: &Val) -> Vec<Task> {
    let mut out = Vec::new();
    for key in ["tasks", "background_tasks", "crons", "session_crons"] {
        let Some(Val::Arr(l)) = d.get(key) else {
            continue;
        };
        for t in l.iter().filter(|t| util::is_hash(t)) {
            let at = |keys: &[&str]| keys.iter().find_map(|k| sutil::str_at(t, k));
            let kind = if key.contains("cron") {
                "cron"
            } else {
                "shell"
            };
            out.push(Task {
                id: at(&["id", "task_id", "runtime_id"]),
                kind: at(&["kind", "type"]).unwrap_or_else(|| PStr::ascii(kind)),
                status: at(&["status"]),
                output: at(&["output", "output_path", "output_file"]),
            });
        }
    }
    out
}

/// skills::core::job_record: a task's newest job row.
pub fn job_record(sid_dir: &PStr, task: &PStr) -> Option<Val> {
    jobrec::record_of(Some(&sid_dir.b), Some(task)).map(|r| text_deep(&r))
}

/// skills::core::job_rows: every row of a session's jobs.
pub fn job_rows(sid_dir: &PStr) -> Vec<Val> {
    let l = jobrec::read_rows(&jobrec::jobs_path(&sid_dir.b));
    l.iter().map(text_deep).collect()
}

/// skills::core::recipe_command: a recorded command on one line, as a recipe holds it.
pub fn recipe_command(c: &PStr) -> PStr {
    let c = super::perl::S(c.clone()).with_all(r"[\r\n]+", "", " ");
    c.with(r"\A[ \t]+", "", "").with(r"[ \t]+\z", "", "").0
}

/// skills::core::settings_notes: the settings' notes on these keys.
pub fn settings_notes(c: &Sctx, keys: &[&str]) -> Vec<PStr> {
    let own = |n: &&String| {
        let k = n.split_once(':').map(|(k, _)| k);
        k.is_some_and(|k| keys.contains(&k))
    };
    let notes = c.rc.settings.notes.iter().filter(own);
    notes.map(|n| util::text(n.as_bytes())).collect()
}

// ------------------------------------------------------------------ secrets and evidence

fn hits(l: Vec<crate::secrets::Hit>) -> Vec<Hit> {
    let one = |h: crate::secrets::Hit| Hit {
        rule: util::text(h.rule.as_bytes()),
        class: h.class.to_uppercase(),
    };
    l.into_iter().map(one).collect()
}

/// skills::core::classify_file_hits: `copy`, `redact` or `withhold`, the hits, and for the first two the
/// bytes the gate scanned: write those, never a second read of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct Gate {
    pub verdict: &'static str,
    pub hits: Vec<Hit>,
    pub raw: Option<Vec<u8>>,
}

pub fn classify_file_hits(rc: &mut RunCtx, path: &PStr) -> Result<Gate, End> {
    let (verdict, l, raw) = match rc.classify_file(path)? {
        Class::Copy(raw) => ("copy", Vec::new(), Some(raw)),
        Class::Redact(l, raw) => ("redact", l, Some(raw)),
        Class::Withhold(l) => ("withhold", l, None),
    };
    Ok(Gate {
        verdict,
        hits: hits(l),
        raw,
    })
}

/// skills::core::denied_path: a path the name gate refuses, by its own name or its target's.
pub fn denied_path(rc: &mut RunCtx, path: &PStr) -> Result<bool, End> {
    Ok(rc.denied_name(path)? || files_gate::never_copy(path))
}

/// skills::core::secrets_redact: the text with each hit replaced, whatever its class, and the hits.
pub fn secrets_redact(rc: &mut RunCtx, text: &PStr) -> Result<(PStr, Vec<Hit>), End> {
    let (text, l) = rc.redact(text, None)?;
    Ok((text, hits(l)))
}

/// skills::core::evidence_copy's row.
#[derive(Clone, Debug, PartialEq)]
pub struct Evidence {
    pub status: Status,
    pub origin: PStr,
    pub copy: Option<PStr>,
    pub bytes: u64,
    /// Empty when the file was not read.
    pub sha256: String,
    pub mtime: Option<String>,
    pub scan: &'static str,
    pub rules: Vec<PStr>,
}

/// skills::core::evidence_copy: a file into a folder under the gates, with a row in `index`, and neither
/// a MANIFEST row nor an excerpt's file: publish writes the manifest. `used`: the bytes copied so far.
pub fn evidence_copy(
    rc: &mut RunCtx,
    src: &PStr,
    dir: &PStr,
    used: &mut u64,
    caps: Caps,
    index: Option<&PStr>,
) -> Result<Evidence, End> {
    let caps = Caps {
        manifest: false,
        ref_file: false,
        ..caps
    };
    let r = evidence::copy(rc, src, dir, used, caps, index.map(|i| &i.b[..]))?;
    // a file withheld by its name is not hashed there; the sum is no content
    let by_name = r.sha256.is_none() && r.status == Status::Withheld && sutil::is_file(src);
    let own = by_name.then(|| crate::sha::hex256_file(&fs::path(&src.b)));
    Ok(Evidence {
        status: r.status,
        origin: sutil::text(src),
        copy: r.copy.as_ref().map(sutil::text),
        bytes: r.bytes.unwrap_or(0),
        sha256: r.sha256.or(own.flatten()).unwrap_or_default(),
        mtime: r.mtime,
        scan: r.scan.unwrap_or(match r.status {
            Status::Copied => "full",
            s => s.label(),
        }),
        rules: r.rules.iter().map(sutil::text).collect(),
    })
}

// ------------------------------------------------------------------ sessions, buckets, tickets

/// skills::core::session_ended: every process record of the session has ended; false without one.
pub fn session_ended(rc: &RunCtx, sid: &PStr) -> bool {
    sessions::ended(rc, &sid.b)
}

/// skills::core::bucket_resolve; the path and the folder name in characters.
pub fn bucket_resolve(
    rc: &mut RunCtx,
    sid: &PStr,
    cwd: &PStr,
    topic: Option<&PStr>,
) -> Result<Bucket, End> {
    let b = bucket::resolve(rc, &sid.b, Some(&cwd.b), topic, None);
    let b = b.map_err(|_| End::Perl)?;
    Ok(Bucket {
        path: sutil::text(&b.path),
        rel: sutil::text(&b.rel),
        ..b
    })
}

/// skills::gitfacts::ticket: the ticket of a branch or a name under the ticket_pattern setting.
pub fn ticket(rc: &mut RunCtx, s: Option<&PStr>) -> Result<Option<PStr>, End> {
    match s.filter(|s| !s.b.is_empty()) {
        None => Ok(None),
        Some(s) => bucket::branch_ticket(rc, s).map_err(|_| End::Perl),
    }
}

// ------------------------------------------------------------------ gsd and the queue

/// skills::core::gsd: this session's GSD facts from its own transcript; None when it worked with
/// neither GSD nor a driver skill.
pub fn gsd(
    rc: &RunCtx,
    sid: &PStr,
    cwd: Option<&PStr>,
    worktree: Option<&PStr>,
) -> Option<gsd::Session> {
    let cache = rc.sid_dir().filter(|d| fs::path(d).is_dir());
    let ask = gsd::Ask {
        sid: Some(&sid.b),
        cwd: cwd.map(|p| &p.b[..]),
        worktree: worktree.map(|p| &p.b[..]),
        cache_dir: cache.as_deref(),
        ..gsd::Ask::default()
    };
    gsd_facts(gsd::session(rc, &ask))
}

/// A session's facts as the skills hold them; None when it has no line to say.
pub(crate) fn gsd_facts(s: gsd::Session) -> Option<gsd::Session> {
    if s.lines.is_empty() {
        return None;
    }
    let text = |p: Option<PStr>| p.as_ref().map(sutil::text);
    Some(gsd::Session {
        lines: s.lines.iter().map(sutil::text).collect(),
        line: text(s.line),
        reentry: text(s.reentry),
        driver: text(s.driver),
        state: text(s.state),
        workstream: text(s.workstream),
        root: text(s.root),
        reenter: text(s.reenter),
        ..s
    })
}

/// skills::core::gsd_state: a STATE.md's position on one line of 400 characters at most; the stopped-at
/// text gives way first.
pub fn gsd_state(path: &PStr) -> Option<PStr> {
    const MAX: usize = 400;
    if path.b.is_empty() {
        return None;
    }
    if !sutil::is_file(path) {
        return Some(sutil::text(&glue(&[path, &" missing"])));
    }
    let s = gsd::state(&path.b).unwrap_or_default();
    let cut = |v: &PStr, n: usize| {
        let v = S(v.clone()).with_all(r"\s+", "", " ");
        if v.len() > n {
            glue(&[&v.head(n - 1).0, &"\u{2026}"])
        } else {
            v.0
        }
    };
    let line = |stop: usize| {
        let parts = [
            ("status ", &s.status, 30),
            ("phase ", &s.phase, 40),
            ("stopped at ", &s.stopped_at, stop),
            ("last activity ", &s.last_activity, 30),
        ];
        let part = |(k, v, n): (&'static str, &Option<PStr>, usize)| {
            Some(glue(&[&k, &cut(v.as_ref()?, n)]))
        };
        let l: Vec<PStr> = parts.into_iter().filter_map(part).collect();
        if l.is_empty() {
            glue(&[path, &": no position recorded"])
        } else {
            glue(&[path, &": ", &sutil::join(" \u{b7} ", &l)])
        }
    };
    let mut l = line(60);
    let over = util::length(&l).saturating_sub(MAX);
    if over > 0 && s.stopped_at.is_some() {
        l = line(60usize.saturating_sub(over).max(10));
    }
    if util::length(&l) > MAX {
        l = glue(&[&util::head(&l, MAX - 1), &"\u{2026}"]);
    }
    Some(sutil::text(&l))
}

/// skills::core::queue_call's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Called {
    pub rc: i32,
    pub out: PStr,
    pub timed_out: bool,
}

/// skills::core::queue_call: the queue's program with its arguments. The call is traced twice, as in
/// Perl: here and in queue::call.
pub fn queue_call(argv: &[OsString], budget_ms: u64) -> Called {
    util::trace("queue_cmd");
    let r = queue::call(argv, None, budget_ms, 256 * 1024);
    Called {
        rc: r.exit,
        out: util::text(&r.out),
        timed_out: r.timed_out,
    }
}

/// skills::core::queue_lane.
pub fn queue_lane(rc: &mut RunCtx, sid: &PStr, cmd: Option<&PStr>, budget_ms: u64) -> Lane {
    match cmd.filter(|c| !sutil::unset_value(Some(c))) {
        None => Lane::Off,
        Some(cmd) => queue::lane(rc, &sid.b, cmd, budget_ms, false),
    }
}

/// skills::core::queue_mode: a reply that keeps the contract but names no usable lane is on.
pub fn queue_mode(l: &Lane) -> Mode {
    match l {
        Lane::Off => Mode::Off,
        Lane::Ok(_) => Mode::On,
        Lane::Timeout => Mode::Degraded(PStr::ascii("timeout")),
        Lane::Unknown { why, .. } if ["no-lane", "preview", "auto-empty"].contains(why) => Mode::On,
        Lane::Unknown { why, .. } => Mode::Degraded(PStr::ascii(why)),
    }
}

// ------------------------------------------------------------------ the detector and the ledger

/// skills::core::detect_summary. `scopeless`: a marker without its s= field counts; a handoff file's,
/// which code writes whole, does not.
pub fn detect_summary(rc: &RunCtx, text: &PStr, scopeless: bool) -> Option<Scan> {
    let g = Grammar::of(rc).ok()?;
    if scopeless {
        return detect::summary(&g, text, &Facts::default()).ok();
    }
    let mut s = detect::scan(&g, text, false).ok()?;
    s.verdict = Some(detect::verdict(&g, &mut s, &Facts::default()).ok()?);
    Some(s)
}

/// skills::core::former_names: the plugin's former names, the current one left out.
fn former_names(rc: &RunCtx) -> impl Iterator<Item = &'static str> {
    let ok = |n: &&str| alias_scan::name_ok(n.as_bytes()) && n.as_bytes() != &rc.ctx.brand.b[..];
    FORMER_NAMES.iter().copied().filter(ok)
}

/// skills::core::detect_former's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Former {
    pub name: &'static str,
    pub marker_line: Val,
    pub sentinel_from_end: Val,
    /// The marker's and the closing line's.
    pub nonce: String,
    pub scope: Option<String>,
}

/// skills::core::detect_former: the first former name whose marker and closing line both stand in the
/// text with one nonce.
pub fn detect_former(rc: &RunCtx, text: &PStr) -> Option<Former> {
    former_names(rc).find_map(|name| {
        let s = alias_scan::alias_scan(rc, text, name)?;
        let nonce = s.nonce.filter(|n| s.sentinel_nonce.as_ref() == Some(n))?;
        Some(Former {
            name,
            marker_line: s.marker_line,
            sentinel_from_end: s.sentinel_from_end,
            nonce,
            scope: s.scope,
        })
    })
}

/// skills::core::ledger_opts.
pub fn ledger_opts(rc: &RunCtx) -> ledger::Opts {
    let Ok(sp) = rc.spec.as_ref() else {
        return ledger::Opts::default();
    };
    let base = ledger::Opts::of_spec(sp);
    let forms = match super::spec::get(Some(sp), "none_forms_handoff") {
        Some(Val::Map(kv) | Val::Obj(kv)) => &kv[..],
        _ => &[],
    };
    let own = |k: &PStr| base.user.as_ref().is_some_and(|u| util::eq(u, k));
    let none = match forms.iter().find(|(k, _)| own(k)) {
        Some((_, Val::Arr(l))) => l
            .iter()
            .filter_map(|f| spec::rx(&util::plain(f)?).ok().map(Arc::new))
            .collect(),
        _ => Vec::new(),
    };
    let sections = super::spec::sections_main(Some(sp));
    ledger::Opts {
        sections: sections.into_iter().map(|s| s.0).collect(),
        none,
        end: None,
        ..base
    }
}

/// skills::core::ledger_check: an item written out under several ids is compared under each of them; the
/// lines are the draft's.
pub fn ledger_check(rc: &RunCtx, base: &S, draft: &S) -> Diff {
    let o = ledger_opts(rc);
    let (base, draft, from) = ledgermerge::one_id(base, draft, &o);
    let mut r = ledger::check(&base.0, &draft.0, &o);
    for (_, n) in r.reused.iter_mut().chain(&mut r.changed) {
        *n = from[*n - 1] + 1;
    }
    r
}

/// skills::core::ledger_ended: the ids ended by the marks of a text; only its headings, fences and lines
/// with a mark are read.
pub fn ledger_ended(rc: &RunCtx, text: &S) -> Vec<String> {
    let mut l = text.lines();
    l.retain(|l| l.m(r"\bsuperseded\b", "i") || l.m(r"\A(?:#|\s*(?:```|~~~))", ""));
    let text = join("\n", &l);
    if !text.m(r"\bsuperseded\b", "i") {
        return Vec::new();
    }
    ledgermerge::ended(&text, &ledger_opts(rc))
}
