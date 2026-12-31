//! `status [--sid S] [--cwd D]` (plugin/helper/cmd/status.pl, whose header has the rules): the lines of
//! corelib/status and watch/status.rs in their order. It only reads. Without a session id (or with a
//! placeholder of one) it prints the store-wide lines and writes nothing, no preamble row either.

use crate::args::{self, Parsed, Stop};
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings::FORMER_NAMES;
use crate::corelib::settings_read::flags_from;
use crate::corelib::status::{
    Piece, glue, health, idle, join_copies, plugin, restart, rights, roots, session, usage, values,
    window,
};
use crate::corelib::{
    autorec, cache_report, cachestate, disposable_legacy, gsd, job_stop, plugver, rollup,
    rollup_rows, rulings_count, util,
};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::skills::core_queue;
use crate::{timefmt, watch};
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

/// The run context: a missing, empty, unsubstituted or placeholder `--sid` gives none, and then nothing is
/// written.
fn start(opt: &Parsed) -> Result<RunCtx, Stop> {
    let sid = opt.value("sid");
    if args::no_sid(sid) || sid.is_some_and(args::reserved_sid) {
        return RunCtx::start(Init {
            sub: "status",
            flags: flags_from(opt),
            ..Init::default()
        });
    }
    args::init_sid("status", opt, None)
}

fn now_ms() -> f64 {
    timefmt::now() * 1000.0
}

/// The session's record of automatic work, when it has one.
fn record(rc: &RunCtx) -> Option<Val> {
    let path = autorec::path(rc.watch()?, rc.sid()?);
    let there = fs::path(&path).exists();
    there.then(|| autorec::load(&path, now_ms()).0)
}

/// The time of the session's last main request, from the transcript its cache state keeps.
fn last_main(rc: &RunCtx) -> Option<f64> {
    let state = cachestate::state_of(&rc.ctx, rc.sid()?)?;
    let transcript = util::plain_at(&state, "transcript")?;
    Some(cache_report::last_main(Some(&transcript.b))?.at)
}

fn run(argv: &[OsString]) -> i32 {
    args::main(|| {
        let lines = status(&args::bytes_of(argv))?;
        lines.iter().for_each(args::out);
        Ok(0)
    })
}

/// The command's lines, in the order they are printed.
fn status(argv: &[Vec<u8>]) -> Result<Vec<PStr>, Stop> {
    let opt = super::parse("status", None, argv)?;
    let mut rc = start(&opt)?;
    let (cwd, sid) = (opt.value("cwd"), rc.sid().map(<[u8]>::to_vec));
    let sid = sid.as_deref();
    if rc.watch().is_none() {
        // the roots that refused it, with the fix for one in git
        let why = rc.root_reason("log_dir").unwrap_or("unset");
        let mut out = vec![format!("status: no log folder ({why})").piece()];
        let notice = plugver::line(&mut rc);
        out.extend(plugin::plugin_lines(&rc, notice));
        out.extend(roots::root_lines(&rc));
        return Ok(out);
    }
    let bytes = |l: Vec<u8>| PStr::bytes(&l);
    let mut watcher = watch::ctx::Ctx::bare(&mut rc, sid);
    let mut out: Vec<PStr> = Vec::new();
    out.extend(watch::status::verdict(&watcher).map(bytes));
    out.extend(plugin::watcher_lines(&rc));
    let notice = plugver::line(&mut rc);
    out.extend(plugin::plugin_lines(&rc, notice));
    if let Some(sid) = sid {
        session_lines(&mut rc, sid, cwd, &mut out)?;
    } else {
        out.push(
            "session: unknown (no session id); this session's compactions, escalations, halt, policy and hook \
             rows are not shown"
                .piece(),
        );
        out.push(window::settings_only_line(&rc));
        user_lines(&rc, None, cwd, &mut out);
        store_lines(&mut rc, None, cwd, &mut out)?;
    }
    let lines = watch::status::lines(&rc, &mut watcher);
    out.extend(lines.into_iter().map(bytes));
    Ok(out)
}

/// A session's rows: the mod's, the hooks', and what they say of a headless load.
struct Rows {
    mods: Vec<Val>,
    classic: Vec<Val>,
    headless: Option<window::Headless>,
}

/// The lines of a call with a session id, to the rulings' health.
fn session_lines(
    rc: &mut RunCtx,
    sid: &[u8],
    cwd: Option<&[u8]>,
    out: &mut Vec<PStr>,
) -> Result<(), Stop> {
    let rows = |name: &[u8]| rollup::stream_rows(rc.stream_path(name).as_deref(), &[]);
    let (mods, classic) = (rows(b"mod"), rows(b"classic"));
    let headless = window::is_headless(&mods);
    let own = Rows {
        mods,
        classic,
        headless,
    };
    out.extend(window::threshold_lines(rc, &own.mods));
    out.extend(window::headless_line(headless));
    let mut rolls = rollup_rows::rows(&rc.sid_dir().unwrap_or_default());
    join_copies(&mut rolls, &own.classic);
    out.extend(session::form_line(rc));
    out.extend(session::pointer_line(rc, sid));
    out.extend(session::compaction_lines(rc, &rolls));
    out.push(session::escalation_line(&own.mods, &own.classic));
    let record = record(rc);
    let count = record.as_ref().map(|r| autorec::in_hour(r, now_ms()));
    out.push(session::halt_line(
        rc,
        &own.mods,
        record.as_ref().zip(count),
    ));
    user_lines(rc, Some(sid), cwd, out);
    out.push(session::policy_line(&own.mods));
    store_lines(rc, Some(&own), cwd, out)?;
    out.push(session::last_hook_line(&own.classic));
    out.push(health::rulings_setting_line(rc));
    // (a missing --cwd: this process's folder)
    let here = match cwd {
        Some(c) => Some(c.to_vec()),
        None => std::env::current_dir()
            .ok()
            .map(|d| fs::os_text(d.as_os_str())),
    };
    let find = || gsd::transcript_path(Some(sid), None, &[here.as_deref()]);
    let fresh = |j: &Val, t: Option<&[u8]>| rulings_count::count_fresh(rc, j, t);
    let unfiled = session::unfiled(rc, find, fresh);
    out.extend(health::health_line(&own.classic, unfiled));
    Ok(())
}

/// The smoke check due, the allow rule and the commands the user runs.
fn user_lines(rc: &RunCtx, sid: Option<&[u8]>, cwd: Option<&[u8]>, out: &mut Vec<PStr>) {
    out.extend(plugin::smoke_lines(rc));
    out.extend(rights::allow_lines(rc, cwd));
    let old = rc.legacy().is_some() || disposable_legacy::disposable_legacy(rc).path.is_some();
    let queue = core_queue::mode(rc, None, None) != core_queue::Mode::Off;
    out.extend(rights::user_run_lines(rc, sid, old, queue));
}

/// cmd/status.pl `store_lines`: the lines from the settings and the store. `own`: the session's rows, none
/// without a session id.
fn store_lines(
    rc: &mut RunCtx,
    own: Option<&Rows>,
    cwd: Option<&[u8]>,
    out: &mut Vec<PStr>,
) -> Result<(), Stop> {
    let (mods, classic) = own.map_or((&[][..], &[][..]), |o| (&o.mods, &o.classic));
    let headless = own.and_then(|o| o.headless);
    let sid = rc.sid().map(<[u8]>::to_vec);
    let dir = rc.sid_dir();
    out.extend(roots::root_lines(rc));
    out.extend(roots::legacy_lines(rc));
    out.extend(roots::mode_lines(rc, cwd));
    let pending = dir.as_deref().map_or_else(Vec::new, job_stop::unmatched);
    out.extend(rights::relaunch_lines(rc, dir.as_deref(), &pending));
    out.extend(restart::restart_lines(rc, sid.as_deref(), mods));
    out.extend(rights::prod_lines(rc));
    out.extend(rights::protected_lines(rc));
    out.extend(rights::regex_lines(classic));
    out.extend(idle::idle_lines(rc, headless, mods));
    let warmed = own.map(|o| o.mods.as_slice());
    out.push(idle::keep_warm_line(rc, headless, warmed, || last_main(rc)));
    out.push(usage::usage_line(rc, sid.as_deref()));
    out.push(values::settings_keys_line(rc));
    out.extend(values::values_lines(rc)?);
    out.extend(values::queue_lines(rc));
    out.extend(roots::kept_lines(rc));
    out.extend(values::former_name_lines(rc, FORMER_NAMES));
    out.extend(rc.settings.notes.iter().map(|n| glue(&[&"note: ", n])));
    Ok(())
}
