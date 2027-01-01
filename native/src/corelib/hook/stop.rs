//! hook/stop: Stop (plugin/helper/cmd/hook.pl on_Stop, _warm_gsd, _stop_budget, _stop_left, _stop_row), with
//! `rulings_pages` off, where the pages' and the rulings' health parts do nothing. One budget for the whole
//! process, counted from the helper's start on the real clock: the turn's records first, then reconcile, the
//! cross-session finish, the GSD scan cache, and the watcher (watch/stop.rs) with what is left.

use super::{
    Call, Done, PASS_MIN_LEFT_MS, RECONCILE_MS, Reconciled, pass_now, reconcile_now, seam_digits,
    small,
};
use crate::corelib::gsd::scan::{CACHE_V, Status, scan};
use crate::corelib::gsd::{driver_names, state};
use crate::corelib::orphans::PASS_MS;
use crate::corelib::rc::RunCtx;
use crate::corelib::{job_stop, jobrec, resumeblock, sidecar_write, turn_mode, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt::{self, clock_ms};
use crate::watch;
use crate::watch::ctx::Waits;
use crate::watch::deliver::Reader;

const BUDGET_MS: i64 = 3500;
/// For the rows and the exit.
const RESERVE_MS: i64 = 300;
/// What the watcher is left at least, and the most its rules take.
const WATCH_MIN_MS: i64 = 1000;
const WATCH_HARD_MS: i64 = 3000;
/// A GSD scan cache this far behind the transcript's end is read on here.
const GSD_LAG: u64 = 1 << 20;
const GSD_MS: i64 = 300;
const GSD_MIN_MS: i64 = 50;

/// What this Stop's phases took and what the budget cut (%STOP).
#[derive(Default)]
struct Took {
    reconcile: Option<(i64, i64)>,
    gsd: Option<(&'static str, i64)>,
    cut: Vec<&'static str>,
    did: Reconciled,
}

/// hook.pl _stop_budget; STORE_TEST_STOP_BUDGET_MS widens it.
fn budget() -> i64 {
    let wide = seam_digits("STORE_TEST_STOP_BUDGET_MS", 6).unwrap_or(0);
    wide.max(BUDGET_MS)
}

/// hook.pl _stop_left: ms of the budget still free after the reserve and `keep`, at most `cap`.
fn left(start: i64, cap: i64, keep: i64) -> i64 {
    let l = budget() - RESERVE_MS - keep - (clock_ms() - start);
    l.min(cap).max(0)
}

/// The watcher's window in ms.
fn window(c: &Call) -> i64 {
    left(c.start, WATCH_HARD_MS, 0).max(200)
}

/// That window as Perl prints it: kept in seconds, so `int` gives 1 ms less for some (1001: 1000).
fn printed(window: i64) -> i64 {
    (window as f64 / 1000.0 * 1000.0) as i64
}

/// The digits after `"<key>":` where they first stand in the cache's text.
fn field(raw: &[u8], key: &str) -> Option<u64> {
    let key = format!("\"{key}\":");
    let mut rest = raw;
    while let Some(i) = crate::watch::io::find(rest, key.as_bytes()) {
        rest = &rest[i + key.len()..];
        let n = util::digits(rest).0;
        if !n.is_empty() {
            return std::str::from_utf8(n).ok()?.parse().ok();
        }
    }
    None
}

/// `/"v":(\d+)\}\s*\z/`: the version, the cache's last key.
fn version(raw: &[u8]) -> Option<i64> {
    let end = raw.iter().rposition(|c| !matches!(c, 9..=13 | b' '))? + 1;
    let raw = raw[..end].strip_suffix(b"}")?;
    let at = raw.iter().rposition(|c| !c.is_ascii_digit())? + 1;
    raw[..at].ends_with(b"\"v\":").then_some(())?;
    std::str::from_utf8(&raw[at..]).ok()?.parse().ok()
}

/// hook.pl _warm_gsd: reads the GSD scan cache on when it is another file's or far behind; None: not due.
fn warm_gsd(rc: &RunCtx, d: &[u8], p: &Val, budget: i64) -> Option<&'static str> {
    let path = util::plain_at(p, "transcript_path")
        .filter(|t| !t.b.is_empty())?
        .b;
    let size = std::fs::metadata(fs::path(&path))
        .ok()
        .filter(|m| m.is_file())?
        .len();
    let cache = util::join(&[d, b"/", state::CACHE.as_bytes()]);
    // a pipe or a device in its place would hold the hook
    let raw = Some(&cache).filter(|c| fs::path(c).is_file());
    let raw = raw.and_then(|c| fs::read_file(c, Some(256 * 1024)));
    let raw = raw.unwrap_or_default();
    let same = field(&raw, "offset").is_some_and(|at| {
        let id = fs::dev_ino(&path).unwrap_or_default();
        let (dev, ino) = id.split_once(':').unwrap_or(("", ""));
        let part = |k: &str, v: &str| field(&raw, k).is_some_and(|n| n.to_string() == v);
        version(&raw) == Some(CACHE_V)
            && part("dev", dev)
            && part("ino", ino)
            && at <= size
            && size - at < GSD_LAG
    });
    if same {
        return None;
    }
    if budget < GSD_MIN_MS {
        return Some("no-time");
    }
    util::trace("stop-gsd-warm");
    let names = driver_names(rc.settings.value("driver_skills"));
    let (_, status) = scan(&path, Some(&cache), budget, names, &rc.ctx.brand);
    Some(word(status))
}

/// What the row says of the scan.
pub(crate) fn word(status: Status) -> &'static str {
    match status {
        Status::Ok => "ok",
        Status::Timeout => "timeout",
        Status::Unread | Status::GaveUp => "unread",
    }
}

/// Stop's part of hook.pl `run`: core's work, the watcher's, the `stop_timing` row.
pub fn on_stop(c: &mut Call) -> Result<Done, Died> {
    let mut took = stop(c);
    let window = window(c);
    util::trace(&format!("stop-watch-window {}", printed(window)));
    let t0 = clock_ms();
    let out = watched(c, std::mem::take(&mut took.did.waits), window);
    timing_row(c, &took, (t0, window));
    Ok(Done {
        out,
        ..Done::default()
    })
}

/// The watcher's rules, and the line of a delivery to print: none when a script reads the reply.
fn watched(c: &mut Call, waits: Waits, window: i64) -> Option<PStr> {
    if util::is(&c.rc.settings.text("watcher"), "off") {
        return None;
    }
    let script = resumeblock::script_reader(&c.rc);
    let given = watch::stop::Given {
        waits,
        // away: only the pages' health part says so
        reader: Reader {
            script,
            ..Reader::default()
        },
        left: Some(window as f64 / 1000.0),
    };
    // nothing after it reads the payload
    let payload = std::mem::replace(&mut c.payload, Val::Null);
    let line = watch::stop::on_stop(&mut c.rc, payload, given)?;
    (!script && line.starts_with(b"{")).then(|| PStr::bytes(&line))
}

/// hook.pl on_Stop.
fn stop(c: &mut Call) -> Took {
    let mut took = Took::default();
    let (rc, p, start) = (&mut c.rc, &c.payload, c.start);
    let Some(d) = rc.sid_dir() else { return took };
    let _ = sidecar_write::write(&d, p, "Stop", jobrec::records_of);
    let now = format!("{}\n", timefmt::iso(timefmt::now(), true));
    let _ = util::write_atomic(&util::join(&[&d, b"/last-stop"]), now.as_bytes(), 0o600);
    let _ = turn_mode::note_stop(&d, p);
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let _ = resumeblock::settle_armed(&d, &sid);
    // reconcile: no more than leaves the watcher its minimum
    let given = left(start, RECONCILE_MS, WATCH_MIN_MS);
    if given < RECONCILE_MS {
        util::trace(&format!("stop-reconcile-budget {given}"));
    }
    let t0 = clock_ms();
    took.did = reconcile_now(rc, p, given, false);
    let ms = clock_ms() - t0;
    took.reconcile = Some((ms, given));
    if (given < RECONCILE_MS && ms >= given) || took.did.waited > 0 {
        took.cut.push("reconcile");
    }
    let rest = given - (clock_ms() - t0);
    if rest >= PASS_MIN_LEFT_MS {
        pass_now(rc, rest.min(PASS_MS));
    }
    job_stop::on_stop(rc, &d);
    let (given, t0) = (left(start, GSD_MS, WATCH_MIN_MS), clock_ms());
    if let Some(gsd) = warm_gsd(rc, &d, p, given) {
        took.gsd = Some((gsd, clock_ms() - t0));
        if given < GSD_MS && gsd != "ok" {
            took.cut.push("gsd");
        }
    }
    took
}

/// hook.pl _stop_row: one `stop_timing` row a Stop, the last thing written. `watch`: when the watcher
/// started, and its window in ms.
fn timing_row(c: &mut Call, took: &Took, watch: (i64, i64)) {
    if small::watcher_off(&c.rc.settings) {
        return;
    }
    let now = clock_ms();
    let int = |n: i64| Val::Num(Num::Iv(n));
    let opt = |n: Option<i64>| n.map_or(Val::Null, int);
    let row = vec![
        ("ms", int(now - c.start)),
        ("start_ms", int(c.t0 - c.start)),
        ("reconcile_ms", opt(took.reconcile.map(|r| r.0))),
        ("reconcile_budget_ms", opt(took.reconcile.map(|r| r.1))),
        ("gsd", jsonc::s(took.gsd.map_or("none", |g| g.0))),
        ("gsd_ms", opt(took.gsd.map(|g| g.1))),
        ("watch_ms", int(now - watch.0)),
        ("watch_window_ms", int(printed(watch.1))),
        (
            "cut",
            Val::Arr(took.cut.iter().map(|w| jsonc::s(w)).collect()),
        ),
    ];
    c.rc.emit("stop_timing", row);
}

#[cfg(test)]
mod tests {
    /// Perl's `grep { int($_ / 1000 * 1000) != $_ } 200 .. 3000`, each 1 less.
    #[test]
    fn the_window_is_printed_as_perl_rounds_it() {
        let less: Vec<i64> = (200..=3000).filter(|&w| super::printed(w) != w).collect();
        let odd = (1001..=1023).step_by(2);
        let want: Vec<i64> = odd.chain((2002..=2046).step_by(4)).collect();
        assert_eq!(less, want);
        assert!(less.iter().all(|&w| super::printed(w) == w - 1));
    }
}
