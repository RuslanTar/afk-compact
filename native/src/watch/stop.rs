//! watch/stop: the watcher at a main Stop (plugin/helper/lib/watch.pm `on_stop`): the sweep of the new
//! transcript rows, the rules, the rows, the delivery, and the re-check of older versions' alerts.
//!
//! It never fails and never prints: the answer is the one line the hook may print. Every phase runs inside
//! the hard stop. When that passes in the sweep, the cache load or the rules, the run is dropped: no offset
//! and no session state is kept (the cache keeps what it read), one `sweep_partial` row says so, and the
//! next Stop reads the same input again; an alert already written is not written twice (stable ids).

use super::alerts;
use super::cache;
use super::cache_save;
use super::ctx::{By, Ctx, Waits, by};
use super::deliver::{self, Reader};
use super::evaluate::{self, Facts};
use super::hook::sid_ok;
use super::io::{self, Die, HARD_STOP};
use super::rules::{KINDS, load_session};
use super::spec::{self, Spec};
use super::supersede;
use super::thresholds::Constants;
use super::transcript_scan::{self, FileRes, Run, Swept};
use super::values::{at, int, num};
use crate::corelib::rc::RunCtx;
use crate::corelib::util;
use crate::jsonc::{self, Val};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long a Stop's watcher may take when the hook names no time, and how long it reads at most.
const HARD_S: f64 = 3.0;
const SOFT_S: f64 = 2.0;

/// What the hook knows beside the payload.
#[derive(Clone, Debug, Default)]
pub struct Given {
    /// What this Stop's reconcile left for a later one.
    pub waits: Waits,
    pub reader: Reader,
    /// Seconds until the hard stop, none or less when it has passed.
    pub left: Option<f64>,
}

/// The run's clock.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Reading stops here, so the rules still fit.
    pub soft: Instant,
    pub hard: Instant,
}

fn after(start: Instant, s: f64) -> Instant {
    let d = Duration::try_from_secs_f64(s.abs()).unwrap_or(Duration::ZERO);
    let at = if s < 0.0 {
        start.checked_sub(d)
    } else {
        start.checked_add(d)
    };
    at.unwrap_or(start)
}

impl Clock {
    pub fn new(start: Instant, left: Option<f64>) -> Clock {
        let mut left = left.unwrap_or(HARD_S);
        // the test seam: at least this window, however late a busy machine starts the Stop
        let least = crate::seams::get("STORE_TEST_WATCH_MIN_MS");
        let least = least.map(|v| v.as_encoded_bytes().to_vec());
        let own = |v: &Vec<u8>| (1..=5).contains(&v.len()) && v.iter().all(u8::is_ascii_digit);
        if let Some(ms) = least.filter(own) {
            left = left.max(crate::lock::perl_numify(&ms) / 1000.0);
        }
        Clock {
            soft: after(start, SOFT_S.min(left * 2.0 / 3.0)),
            hard: after(start, left),
        }
    }
}

/// `watch::on_stop`: the line to print, or None. `payload`: the hook's.
pub fn on_stop(rc: &mut RunCtx, payload: Val, given: Given) -> Option<Vec<u8>> {
    // the window starts when the context is there, as watch.pm's does: watchcall::ctx makes it before
    // the call (Claude Code's version can take a while to find)
    let mut ctx = Ctx::new(rc, payload);
    let clock = Clock::new(Instant::now(), given.left);
    ctx.waits = given.waits;
    if !sid_ok(ctx.sid.as_deref()) || !ctx.watcher_on() || ctx.refused(rc).is_some() {
        return None;
    }
    if let Err(Die(class)) = ctx.note_watcher_value() {
        failed(&ctx, "stop", class);
        return None;
    }
    if at(&ctx.payload, "agent_id").is_some() {
        return None;
    }
    spec::gave_up();
    let spec = Spec::of_run(rc, &ctx);
    let own = Own {
        clamp: Constants::of_clamp(spec.get("clamp")),
        secrets: spec.secret_classes(&rc.extra),
        reader: given.reader,
    };
    let swept = transcript_scan::run(&ctx, rc, &spec, clock.soft);
    after_sweep(&mut ctx, &spec, &own, swept, clock)
}

/// What a run reads beside the context.
pub struct Own {
    pub clamp: Constants,
    pub secrets: BTreeMap<Vec<u8>, Vec<u8>>,
    pub reader: Reader,
}

/// ctx.pm `error_row`, where the roots were found safe already.
fn failed(ctx: &Ctx, stage: &str, class: &str) {
    let f = vec![("stage", jsonc::s(stage)), ("error_class", jsonc::s(class))];
    ctx.log_row("watch_error", f, By::default());
}

/// The Stop from the sweep on. A failed run keeps no offset: its lock is let go before the row is written.
pub fn after_sweep(
    ctx: &mut Ctx,
    spec: &Spec,
    own: &Own,
    swept: Swept,
    clock: Clock,
) -> Option<Vec<u8>> {
    let mut stage = "sweep";
    work(ctx, spec, own, swept, clock, &mut stage).unwrap_or_else(|Die(class)| {
        failed(ctx, stage, class);
        None
    })
}

/// watch.pm `_hard_stop`: the run is dropped, and one row says in which phase.
fn hard_stop(ctx: &Ctx, run: Option<Box<Run>>, stage: &str) {
    drop(run);
    let f = vec![
        ("file", Val::Null),
        ("from_off", Val::Null),
        ("to_off", Val::Null),
        ("reason", jsonc::s("hard-stop")),
        ("stage", jsonc::s(stage)),
    ];
    ctx.log_row("sweep_partial", f, by("main"));
}

fn work(
    ctx: &mut Ctx,
    spec: &Spec,
    own: &Own,
    swept: Swept,
    clock: Clock,
    stage: &mut &'static str,
) -> Result<Option<Vec<u8>>, Die> {
    let mut run = match swept {
        Swept::Busy => return Ok(None),
        Swept::None => None,
        Swept::Run(run) => Some(run),
    };
    if spec::gave_up() {
        return Err(Die("pattern-limit"));
    }
    if Instant::now() >= clock.hard {
        hard_stop(ctx, run, "sweep");
        return Ok(None);
    }
    let (mut no_files, mut no_state) = (Vec::new(), Val::Map(Vec::new()));
    // the session state, with what the rules read of the sweep's own beside it
    let state = run.as_ref().map_or(&no_state, |r| &r.state);
    let hash = |k: &str| state.get(k).filter(|v| util::is_hash(v));
    let mut sess = hash("session").cloned().unwrap_or(Val::Map(Vec::new()));
    let carried = |k: &str| hash("carry")?.get(k).filter(|v| util::is_hash(v)).cloned();
    for (k, of) in [("task_kinds", "task_types"), ("task_runs", "task_runs")] {
        if let Some(v) = carried(of) {
            io::set(&mut sess, k, v);
        }
    }
    *stage = "load";
    let mut kept = cache::load(ctx, KINDS, Some(clock.hard));
    if run.is_some() {
        // only the Stop that holds the sweeper's lock keeps the cache
        cache_save::save(ctx, &mut kept);
    }
    if !kept.complete {
        hard_stop(ctx, run, "load");
        return Ok(None);
    }
    // rules first: they add the joined fields to each boundary before its sweep row is written
    *stage = "rules";
    let s = load_session(ctx, &kept);
    let mut ex = alerts::load_existing(ctx, Some(&kept));
    ctx.deadline = Some(clock.hard);
    let facts = Facts {
        spec,
        clamp: &own.clamp,
        secrets: &own.secrets,
    };
    let files = run.as_mut().map_or(&mut no_files, |r| &mut r.files);
    let done = evaluate::evaluate(ctx, &facts, &s, &mut ex, &mut sess, files);
    match done.and_then(|()| ctx.tick()) {
        Err(e) if e == HARD_STOP => {
            hard_stop(ctx, run, "rules");
            return Ok(None);
        }
        done => done?,
    }
    // from here the run is kept: its rows and offsets are written together
    *stage = "sweep";
    for f in run.as_ref().map_or(&no_files, |r| &r.files) {
        write_rows(ctx, f);
    }
    io::set(&mut sess, "last_stop_ts", num(ctx.now));
    io::delete(&mut sess, "task_kinds");
    io::delete(&mut sess, "task_runs");
    let state = run.as_mut().map_or(&mut no_state, |r| &mut r.state);
    if let Some(carry) = io::get_mut(state, "carry")
        && matches!(carry, Val::Map(kv) if !kv.is_empty())
    {
        io::set(carry, "last_stop_ts", num(ctx.now));
    }
    io::set(state, "session", sess);
    if let Some(run) = run {
        run.finish();
    }
    *stage = "deliver";
    let out = deliver::deliver(ctx, spec, &ex, clock.hard, own.reader)?;
    if Instant::now() < clock.hard {
        match supersede::run(ctx, spec) {
            Err(e) if e != HARD_STOP => failed(ctx, "supersede", e.0),
            _ => {}
        }
    }
    Ok(out)
}

/// One file's rows: what went wrong, its `sweep` rows, the answers after a pause, and a time cut.
fn write_rows(ctx: &Ctx, f: &FileRes) {
    let own = By {
        actor: Some(&f.actor),
        writer: None,
    };
    if f.unreadable {
        failed(ctx, "sweep", "unreadable");
    }
    if f.bad_lines > 0 {
        failed(ctx, "sweep", "bad-json");
    }
    let rows = f.rows();
    let rows = rows.iter().map(|r| ("sweep", r));
    for (ev, r) in rows.chain(f.after_gap.iter().map(|r| ("cache_after_gap", r))) {
        let Val::Map(kv) = r else { continue };
        let names = kv.iter().map(|(k, _)| String::from_utf8_lossy(&k.b));
        let names: Vec<_> = names.collect();
        let fields = names.iter().zip(kv).map(|(k, (_, v))| (&**k, v.clone()));
        ctx.log_row(ev, fields.collect(), own);
    }
    // only a time cut breaks the budget (A-25); what the 5 MB cap leaves is `partial` alone
    if f.time_cut {
        let of = |n: Option<u64>| n.map_or(Val::Null, |n| int(n as i64));
        let fields = vec![
            ("file", io::bstr(&f.file)),
            ("from_off", of(f.span.map(|s| s.0))),
            ("to_off", of(f.span.map(|s| s.1))),
            ("reason", jsonc::s("time")),
            ("stage", jsonc::s("sweep")),
        ];
        ctx.log_row("sweep_partial", fields, own);
    }
}
