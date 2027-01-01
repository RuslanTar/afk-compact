//! hook: `hook <Event>`, the command hook's entry (plugin/helper/cmd/hook.pl `run`). It always exits 0 and
//! prints nothing or exactly the event's documented output; an error inside an event is one
//! `watch_error {stage, error_class}` row.
//!
//! **Who answers.** Before stdin is read and anything is written, a call is handed to Perl
//! (handover.rs) when the setting `rulings_pages` is on and the event reads or writes the pages, or when a
//! pattern only Perl takes is in the settings or the spec. No root is checked for that, so a call handed over
//! has spent no time on git. A hand-over that cannot start Perl is silent, exit 0.
//!
//! **What the call goes by.** Once stdin has ended the settings are read again and the roots are checked, as
//! Perl does it then: a setting taken back while the payload was open runs nothing, and a folder is written
//! only when it is fit by then. Settings that would now make the call Perl's come too late: it ends here and
//! does less (rc.rs `Read::less`). The spec is the one the call was routed by, for the watcher too.
//!
//! The time budgets count from the first line of `main` ([`mark_start`]), as Perl's do from main.pl's.
//! The end of a hook that runs too long is exit.rs's watchdog, or before it the launcher's, whose limit
//! SessionStart, PostCompact, Stop and SessionEnd keep their optional waits under (limit.rs).

pub mod actor;
pub mod end;
pub mod limit;
pub mod pages_off;
pub mod postcompact;
pub mod precompact;
pub mod small;
pub mod start;
pub mod start_compact;
pub mod stop;

use super::ctx::Ctx;
use super::rc::{Init, RunCtx};
use super::settings::Resolved;
use super::spec::Spec;
use super::{handover, keyset, orphans, reconcile, util, watchcall};
use crate::args;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::Died;
use crate::proc::ident;
use crate::timefmt::clock_ms;
use crate::watch::ctx::Waits;
use crate::watch::hook::Compaction;
use crate::watch::{self, spec};
use std::cell::Cell;
use std::ffi::OsString;
use std::io::Read;
use std::sync::OnceLock;

static START: OnceLock<i64> = OnceLock::new();

/// The helper's start (main.pl's $T_START_MS): `main`'s first line.
pub fn mark_start() {
    let _ = START.set(clock_ms());
}

/// A seam's value of `min..=max` digits.
fn seam_digits(name: &str, max: usize) -> Option<i64> {
    let v = crate::seams::get(name)?.into_string().ok()?;
    let ok = (1..=max).contains(&v.len()) && v.bytes().all(|c| c.is_ascii_digit());
    ok.then(|| v.parse().ok())?
}

/// hook.pl _start_ms; STORE_TEST_HOOK_START_AGO_MS moves the start back.
fn start_ms() -> i64 {
    let now = clock_ms();
    let Some(start) = START.get().filter(|s| **s <= now) else {
        return now;
    };
    start - seam_digits("STORE_TEST_HOOK_START_AGO_MS", 6).unwrap_or(0)
}

/// The root checks' share when a panic's row is written (exit.rs gives the row 500 ms).
const PANIC_ROOTS_MS: i64 = 250;

/// One hook call.
pub struct Call {
    pub rc: RunCtx,
    /// The payload, an object.
    pub payload: Val,
    /// The helper's start, and this run's, in `clock_ms` time.
    pub start: i64,
    pub t0: i64,
}

/// What a session's reconcile left (reconcile.rs `Counts`): the stashes that wait for a later one, whether
/// it could not take its lock, and how many proven saves wait for want of time.
#[derive(Default)]
pub struct Reconciled {
    pub waits: Waits,
    pub waited: usize,
}

/// The session's reconcile; `last`: the session ended.
fn reconcile_now(rc: &mut RunCtx, p: &Val, budget_ms: i64, last: bool) -> Reconciled {
    let at = |k: &str| p.get(k).cloned().unwrap_or(Val::Null);
    let ask = reconcile::Ask {
        transcript: at("transcript_path"),
        cwd: at("cwd"),
        budget_ms,
        last,
        cutoff: reconcile::cutoff(rc),
    };
    let n = reconcile::run(rc, &ask);
    Reconciled {
        waits: Waits {
            files: n.waits,
            busy: n.busy,
        },
        waited: n.waited,
    }
}

/// The cross-session finish, and the watcher's end pass for each session it finished. Not once the hook's
/// optional time is over (limit.rs): a git that was not asked would file a copy as of no repository.
fn pass_now(rc: &mut RunCtx, budget_ms: i64) {
    let budget_ms = limit::within(budget_ms);
    if limit::over() {
        return;
    }
    let ask = orphans::Pass {
        budget_ms,
        max_sids: orphans::MAX_SIDS,
        full: false,
    };
    let _ = orphans::pass(rc, ask, &mut |rc, n, meta, left| {
        let waits = Waits {
            files: n.waits.clone(),
            busy: n.busy,
        };
        let transcript = meta.get("transcript").cloned().unwrap_or(Val::Null);
        watchcall::finished(rc, waits, transcript, left);
    });
}

/// orphans.pm's $STOP_MIN_LEFT_MS.
const PASS_MIN_LEFT_MS: i64 = 500;
/// The most one reconcile of a hook takes ($RECONCILE_MS).
const RECONCILE_MS: i64 = 2000;

/// What an event's handler answers: the text to print, and what the watcher's hook is given beside the
/// payload (watch/hook.rs), null when the event failed.
pub struct Done {
    pub out: Option<PStr>,
    pub given: Val,
}

impl Default for Done {
    fn default() -> Self {
        Done {
            out: None,
            given: Val::Null,
        }
    }
}

type Handler = fn(&mut Call) -> Result<Done, Died>;

struct Event {
    name: &'static str,
    /// rc.rs's and userre.rs's name for its patterns and their time limits.
    sub: &'static str,
    /// The payload's keys are held against the baseline.
    keyset: bool,
    /// None: the event is a page's command alone.
    run: Option<Handler>,
    /// The watcher's part of it (watch/hook.rs), after core's.
    watch: Option<Compaction>,
}

const fn event(name: &'static str, sub: &'static str, keyset: bool, run: Option<Handler>) -> Event {
    Event {
        name,
        sub,
        keyset,
        run,
        watch: match name.as_bytes() {
            b"PreCompact" => Some(Compaction::Pre),
            b"PostCompact" => Some(Compaction::Post),
            _ => None,
        },
    }
}

static EVENTS: [Event; 9] = [
    event(
        "PreCompact",
        "hook.PreCompact",
        true,
        Some(precompact::precompact),
    ),
    event(
        "PostCompact",
        "hook.PostCompact",
        true,
        Some(postcompact::postcompact),
    ),
    event(
        "SessionStart",
        "hook.SessionStart",
        true,
        Some(start::session_start),
    ),
    event(
        "SessionEnd",
        "hook.SessionEnd",
        false,
        Some(end::session_end),
    ),
    event("Stop", "hook.Stop", false, Some(stop::on_stop)),
    event(
        "SubagentStop",
        "hook.SubagentStop",
        false,
        Some(small::subagent_stop),
    ),
    event(
        "StopFailure",
        "hook.StopFailure",
        false,
        Some(small::stop_failure),
    ),
    event(
        "PermissionDenied",
        "hook.PermissionDenied",
        false,
        Some(small::permission_denied),
    ),
    event("UserPromptSubmit", "hook.UserPromptSubmit", false, None),
];

/// hook.pl _page_flag: `--page N` (1 to 9) among the flags.
fn is_page(flags: &[Vec<u8>]) -> bool {
    let one = |w: &[Vec<u8>]| w[0] == b"--page" && matches!(w[1][..], [b'1'..=b'9']);
    flags.windows(2).any(one)
}

/// How this call runs.
#[derive(Clone, Copy)]
enum Kind {
    Event(Handler),
    StartPage,
    Prompt,
}

pub fn run(argv: &[OsString]) -> i32 {
    let argv = args::bytes_of(argv);
    let (start, t0) = (start_ms(), clock_ms());
    let known = |e: &&Event| argv.first().is_some_and(|a| a == e.name.as_bytes());
    let Some(ev) = EVENTS.iter().find(known) else {
        read_stdin();
        return 0;
    };
    if ev.name == "SessionStart" {
        ident::own_start();
        limit::begin(ev.name, start);
    }
    let page = ev.name == "SessionStart" && is_page(&argv[1..]);
    let kind = match ev.run {
        _ if page => Kind::StartPage,
        Some(handler) => Kind::Event(handler),
        None => Kind::Prompt,
    };
    let Some(ctx) = Ctx::of_process() else {
        return handover::to_perl_for("");
    };
    let call = Routed { ev, kind, ctx };
    match call.route() {
        Err(why) => return handover::to_perl_for(why),
        Ok(spec) => answer(call, spec, start, t0),
    }
    0
}

/// One event's call.
struct Routed {
    ev: &'static Event,
    kind: Kind,
    ctx: Ctx,
}

impl Routed {
    fn init(&self, sid: Option<&[u8]>) -> Init {
        Init {
            sub: self.ev.sub,
            writer: Some("classic"),
            sid: sid.map(<[u8]>::to_vec),
            ..Init::default()
        }
    }

    /// The spec the call goes on with; Err: the call is Perl's, with handover.rs's word.
    fn route(&self) -> Result<Result<Spec, String>, &'static str> {
        let why = Cell::new("");
        let mine = |s: &Resolved, spec: Option<&Spec>| {
            let word = perls(self.ev, self.kind, s, spec);
            why.set(word.unwrap_or(""));
            word
        };
        RunCtx::route(&self.ctx, &self.init(None), &mine).map_err(|_| why.get())
    }

    /// The run context once stdin has ended.
    fn open(self, spec: Result<Spec, String>, sid: &[u8], deadline: Option<i64>) -> RunCtx {
        let init = self.init(Some(sid));
        let mine = |s: &Resolved, spec: Option<&Spec>| perls(self.ev, self.kind, s, spec);
        RunCtx::init_routed(self.ctx, init, deadline, spec, &mine)
    }
}

/// What makes this event Perl's beside the patterns of `RunCtx::init`, for handover.rs.
fn perls(ev: &Event, kind: Kind, s: &Resolved, spec: Option<&Spec>) -> Option<&'static str> {
    // on, or not read
    let pages = match s.value("rulings_pages") {
        Val::Null => true,
        v => util::truthy(Some(v)),
    };
    let reads_pages =
        !matches!(kind, Kind::Event(_)) || matches!(ev.name, "PreCompact" | "PostCompact" | "Stop");
    if pages && reads_pages {
        return Some("rulings_pages");
    }
    // the watcher matches more of the spec's patterns than core does
    let watched = (ev.watch.is_some() || ev.name == "Stop") && !small::watcher_off(s);
    if watched && spec.is_some_and(|s| !spec::left_to_perl(s.doc()).is_empty()) {
        return Some("");
    }
    (ev.name == "PermissionDenied" && small::has_deny_patterns(s)).then_some("deny_class_patterns")
}

fn read_stdin() -> Vec<u8> {
    let mut raw = Vec::new();
    let _ = std::io::stdin().lock().read_to_end(&mut raw);
    raw
}

/// The payload and its session id.
fn payload(raw: &[u8]) -> Option<(Val, Vec<u8>)> {
    let p = jsonc::decode(raw).ok().filter(util::is_hash)?;
    let sid = p.get("session_id").and_then(util::scalar)?.b;
    args::valid_sid(&sid).then_some((p, sid))
}

fn error_row(rc: &mut RunCtx, stage: &str, class: &str) {
    let row = vec![("stage", jsonc::s(stage)), ("error_class", jsonc::s(class))];
    rc.emit("watch_error", row);
}

/// The row of a panic in this event, as Perl's for an event that dies. It uses nothing of the call that
/// panicked: the settings and the root checks are read again.
fn panic_row(ev: &'static Event, sid: &[u8], transcript: Option<Val>) -> Box<dyn FnOnce() + Send> {
    let sid = sid.to_vec();
    Box::new(move || {
        let init = Init {
            sub: ev.sub,
            writer: Some("classic"),
            sid: Some(sid),
            ..Init::default()
        };
        let by = Some(clock_ms() + PANIC_ROOTS_MS);
        let rc = Ctx::of_process().and_then(|ctx| RunCtx::init_by(ctx, init, by).ok());
        if let Some(mut rc) = rc {
            rc.note_transcript(transcript.as_ref());
            error_row(&mut rc, &format!("hook.{}", ev.name), "internal");
        }
    })
}

fn answer(call: Routed, spec: Result<Spec, String>, start: i64, t0: i64) {
    let (ev, kind) = (call.ev, call.kind);
    let stage = format!("hook.{}", ev.name);
    let Some((payload, sid)) = payload(&read_stdin()) else {
        error_row(&mut call.open(spec, b"unknown", None), &stage, "payload");
        return;
    };
    // root checks (git check-ignore) share one short budget: PreCompact must print well inside its 5 s
    let budget = if ev.name == "PreCompact" { 500 } else { 1500 };
    let mut rc = call.open(spec, &sid, Some(t0 + budget));
    // after the root checks, which keep their own time
    if matches!(ev.name, "PostCompact" | "Stop" | "SessionEnd") {
        limit::begin(ev.name, start);
    }
    rc.note_transcript(payload.get("transcript_path"));
    crate::exit::on_hook_panic(panic_row(ev, &sid, payload.get("transcript_path").cloned()));
    crate::seams::run_later();
    let mut c = Call {
        rc,
        payload,
        start,
        t0,
    };
    let handler = match kind {
        Kind::StartPage => return pages_off::session_page(&mut c),
        Kind::Prompt => return pages_off::prompt_page(&mut c),
        Kind::Event(h) => h,
    };
    if ev.name == "SessionStart" {
        launcher_fallback(&mut c.rc);
    }
    c.rc.preamble();
    if ev.keyset {
        keyset::check(&mut c.rc, ev.name, &c.payload);
    }
    let done = handler(&mut c).unwrap_or_else(|e| {
        error_row(&mut c.rc, &stage, watchcall::error_class(&e.0));
        Done::default()
    });
    if let Some(w) = ev
        .watch
        .filter(|_| !util::is(&c.rc.settings.text("watcher"), "off"))
    {
        watch::hook::compaction(&mut c.rc, w, c.payload, done.given);
    }
    if let Some(out) = done.out {
        crate::exit::out(&out.b);
    }
}

/// Why the launcher sent the session's native calls to Perl (%NATIVE_FALLBACK).
const NATIVE_FALLBACK: [&str; 8] = [
    "platform",
    "darwin-old",
    "windows-not-routed",
    "no-binary",
    "not-executable",
    "no-runtime",
    "quarantine",
    "exec-failed",
];

/// hook.pl _launcher_fallback: one `helper_native_fallback` row per session and reason.
fn launcher_fallback(rc: &mut RunCtx) {
    let why = util::env("STORE_NATIVE_FALLBACK").unwrap_or_default();
    let Some(why) = NATIVE_FALLBACK.iter().find(|n| n.as_bytes() == why) else {
        return;
    };
    if rc.once(&format!("helper_native_fallback.{why}")) {
        rc.emit("helper_native_fallback", vec![("reason", jsonc::s(why))]);
    }
}
