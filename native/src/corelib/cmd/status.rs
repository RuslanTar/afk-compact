//! `status` (plugin/helper/cmd/status.pl), parts C and D of the port. Its lines are in corelib/status and
//! watch/status.rs; the command itself waits for the functions of other packages that some of them need.
//! Until then `__test status` ([`t_status`]) prints the lines that are ready, in the command's order.

use crate::args::{self, Parsed, Stop};
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings_read::flags_from;
use crate::corelib::status::join_copies;
use crate::corelib::status::{
    health, idle, plugin, restart, rights, roots, session, usage, values, window,
};
use crate::corelib::{
    autorec, cache_report, cachestate, disposable_legacy, gsd, job_stop, plugver, rollup,
    rollup_rows, util,
};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::skills::core_queue;
use crate::testkit::{Ctx, Tv};
use crate::{timefmt, watch};

/// None until the command is ported (cmd/mod.rs).
pub const RUN: Option<crate::Run> = None;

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

/// What is ready of the command's lines.
fn parts(argv: &[Vec<u8>]) -> Result<Vec<PStr>, Stop> {
    let opt = super::parse("status", None, argv)?;
    let mut rc = start(&opt)?;
    let (cwd, sid) = (opt.value("cwd"), rc.sid().map(<[u8]>::to_vec));
    let sid = sid.as_deref();
    if rc.watch().is_none() {
        let notice = plugver::line(&mut rc);
        let mut out = plugin::plugin_lines(&rc, notice);
        out.extend(roots::root_lines(&rc));
        return Ok(out);
    }
    let bytes = |l: Vec<u8>| PStr::bytes(&l);
    let mut wctx = watch::ctx::Ctx::bare(&mut rc, sid);
    let mut out: Vec<PStr> = watch::status::verdict(&wctx)
        .map(bytes)
        .into_iter()
        .collect();
    out.extend(plugin::watcher_lines(&rc));
    let notice = plugver::line(&mut rc);
    out.extend(plugin::plugin_lines(&rc, notice));
    let rows = |name: &[u8]| rollup::stream_rows(rc.stream_path(name).as_deref(), &[]);
    let (mods, classic) = match sid {
        Some(_) => (rows(b"mod"), rows(b"classic")),
        None => Default::default(),
    };
    let mut headless = None;
    if sid.is_some() {
        out.extend(window::threshold_lines(&rc, &mods));
        headless = window::is_headless(&mods);
        out.extend(window::headless_line(headless));
    } else {
        out.push(window::settings_only_line(&rc));
    }
    if sid.is_some() {
        out.extend(sid.and_then(|s| session::pointer_line(&rc, s)));
        let mut rolls = rollup_rows::rows(&rc.sid_dir().unwrap_or_default());
        join_copies(&mut rolls, &classic);
        out.extend(session::compaction_lines(&rc, &rolls));
        out.push(session::escalation_line(&mods, &classic));
        let record = record(&rc);
        let count = record.as_ref().map(|r| autorec::in_hour(r, now_ms()));
        out.push(session::halt_line(&rc, &mods, record.as_ref().zip(count)));
        out.push(session::policy_line(&mods));
        out.push(session::last_hook_line(&classic));
    }
    out.extend(plugin::smoke_lines(&rc));
    out.extend(rights::allow_lines(&rc, cwd));
    let old = disposable_legacy::disposable_legacy(&rc).path.is_some();
    let old = old || rc.legacy().is_some();
    let queue = core_queue::mode(&rc, None, None) != core_queue::Mode::Off;
    out.extend(rights::user_run_lines(&rc, sid, old, queue));
    out.extend(roots::root_lines(&rc));
    out.extend(roots::legacy_lines(&rc));
    out.extend(roots::mode_lines(&mut rc, cwd));
    let dir = rc.sid_dir();
    let pending = dir.as_deref().map_or_else(Vec::new, job_stop::unmatched);
    out.extend(rights::relaunch_lines(&rc, dir.as_deref(), &pending));
    out.extend(restart::restart_lines(&mut rc, sid, &mods));
    out.extend(rights::prod_lines(&rc));
    out.extend(rights::protected_lines(&rc));
    out.extend(rights::regex_lines(&classic));
    out.extend(idle::idle_lines(&rc, headless, &mods));
    let own = sid.map(|_| mods.as_slice());
    out.push(idle::keep_warm_line(&rc, headless, own, || last_main(&rc)));
    out.push(usage::usage_line(&rc, sid));
    out.push(values::settings_keys_line(&rc));
    out.extend(values::values_lines(&rc)?);
    out.extend(values::queue_lines(&rc));
    out.extend(roots::kept_lines(&rc));
    out.push(health::rulings_setting_line(&rc));
    // (a missing --cwd: this process's folder)
    let here = match cwd {
        Some(c) => Some(c.to_vec()),
        None => std::env::current_dir()
            .ok()
            .map(|d| fs::os_text(d.as_os_str())),
    };
    let find = || gsd::transcript_path(sid, None, &[here.as_deref()]);
    let unfiled = session::unfiled(&rc, find, |_, _| true);
    out.extend(health::health_line(&classic, unfiled));
    let lines = watch::status::lines(&rc, &mut wctx, &|rule| rule.to_vec());
    out.extend(lines.into_iter().map(bytes));
    Ok(out)
}

/// `__test status` (native/tests/cmd_status.rs): `{"args": [..]}` -> null, the lines printed.
pub fn t_status(_: &Ctx, line: &Tv) -> Result<Tv, String> {
    let words = line.get("args").and_then(Tv::as_arr).ok_or("args")?;
    let word = |w: &Tv| w.as_str().map(|s| s.as_bytes().to_vec());
    let argv: Vec<Vec<u8>> = words.iter().filter_map(word).collect();
    match parts(&argv) {
        Ok(l) => l.iter().for_each(args::out),
        Err(Stop::Perl) => return Err("a call for Perl".into()),
        Err(Stop::Die(e)) => return Err(String::from_utf8_lossy(&e.b).into_owned()),
    }
    Ok(Tv::Null)
}
