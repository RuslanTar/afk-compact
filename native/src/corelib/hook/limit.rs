//! hook/limit: the time a session start has before it is ended. Perl's helper has no such limit.
//!
//! Two clocks run. The launcher tells a native hook the seconds of its watchdog (STORE_HOOK_LIMIT), which it
//! starts right after this process's fork: that end is now, less this process's age, plus those seconds, and
//! a file that was slow to start has the less left. Claude Code's own limit began before, at the launcher's
//! start, and holds what the launcher did until the fork (`uname`, perl, the probe): that end is the event's
//! whole limit ([`hook_deadline`]) after the start of the launcher's shell. The earlier one counts. What a
//! session start can do without (git's facts, the queue, the machine's id) ends [`KEEP_MS`] before it at the
//! latest, so the block after a compaction is printed in time: its start has taken the record's one-time mark
//! before it waits, as in Perl, and no other start gives the block then. A resume lays its waiting block ready
//! before any such wait (start.rs).
//!
//! No value, or one that is none: every wait has its own limit alone. Neither clock makes one longer. A
//! launcher whose start is not known, or cannot be (younger than this process, older than Claude Code lets any
//! hook of the event get), counts for nothing. Not counted: a shell of Claude Code's that starts the launcher and stays.
//! The root checks are not held to it (git.rs `Whole`): one cut short refuses its root, and the hook would
//! write nothing.

use crate::corelib::git::{self, Git};
use crate::corelib::util;
use crate::exit::hook_deadline;
use crate::proc::ident;
use crate::proc::run::Outcome;
use crate::timefmt::clock_ms;
use std::sync::OnceLock;

/// Kept for the end: 0.3 s for a child that ignores TERM (proc::run's REAP_WAIT_MS), 0.3 s to claim the
/// text, write and print. test_launcher_cases' ProbeTimes holds it to the other numbers.
const KEEP_MS: i64 = 600;

/// Claude Code ends a hook this much after its whole limit here ([`hook_deadline`] is the timeout in hooks.json
/// less that): a launcher of an age between the two is the right one, with no time left.
const ENDED_MS: i64 = 300;

/// When the optional waits end, in `clock_ms` time.
static END: OnceLock<Option<i64>> = OnceLock::new();

/// An age, and the time it was asked at: asked again while the machine was slow to answer, as the delay
/// would count twice.
fn aged(age: impl Fn() -> Option<i64>) -> (i64, Option<i64>) {
    let mut asked = (clock_ms(), age());
    for _ in 0..3 {
        if clock_ms() - asked.0 <= 2 {
            break;
        }
        asked = (clock_ms(), age());
    }
    asked
}

/// From here on `within` counts for this event; `start`: when `main` began.
pub fn begin(event: &str, start: i64) {
    let told = util::env("STORE_HOOK_LIMIT");
    let whole = hook_deadline(event.as_bytes()).as_millis() as i64;
    let (asked, launcher) = aged(ident::launcher_age_ms);
    let (now, own) = aged(ident::own_age_ms);
    let launcher = launcher.map(|a| (a + now - asked, whole));
    let _ = END.set(end(told.as_deref(), now, now - start, own, launcher));
}

/// A value of the launcher's, `N` or `N.N` seconds, in ms.
fn limit_ms(v: &[u8]) -> Option<i64> {
    let (secs, rest) = util::digits(v);
    let tenths = match rest {
        [] => 0,
        [b'.', d @ b'0'..=b'9'] => i64::from(d - b'0'),
        _ => return None,
    };
    let secs = std::str::from_utf8(secs).ok().filter(|s| s.len() <= 2)?;
    Some(secs.parse::<i64>().ok()? * 1000 + tenths * 100).filter(|ms| *ms > 0)
}

/// `ran`: the time since `main` began, which stands for an age that is not known or cannot be (the clock
/// was set since the start). `launcher`: its age, and the event's whole limit.
fn end(
    told: Option<&[u8]>,
    now: i64,
    ran: i64,
    age: Option<i64>,
    launcher: Option<(i64, i64)>,
) -> Option<i64> {
    let limit = limit_ms(told?)?;
    let age = age.filter(|a| (0..=limit).contains(a)).unwrap_or(0);
    let age = age.max(ran);
    let own = limit - age;
    let whole = launcher.filter(|(a, whole)| (age..=*whole + ENDED_MS).contains(a));
    let left = whole.map_or(own, |(a, whole)| own.min(whole - a));
    Some(now + left - KEEP_MS)
}

/// `ms`, or what is left for optional waits when that is less: 0 or below when nothing is.
pub fn within(ms: i64) -> i64 {
    match END.get() {
        Some(Some(end)) => ms.min(end - clock_ms()),
        _ => ms,
    }
}

/// The optional waits' time is over: a wait that ended without an answer may have been cut by it.
pub fn over() -> bool {
    within(1) <= 0
}

/// `within` for a child's time limit; None: it is not to be started.
pub fn for_child(ms: u64) -> Option<u64> {
    u64::try_from(within(ms as i64)).ok().filter(|ms| *ms > 0)
}

/// The machine's git, each call of which ends in time; one with no time left is not started, and timed out.
pub struct Timed;

impl Git for Timed {
    fn available(&self) -> bool {
        // one that was not found for want of time is timed out, not missing
        git::Host.available() || over()
    }

    fn call(&self, c: &git::Call) -> Option<Outcome> {
        self.call_cut(c).0
    }

    fn call_cut(&self, c: &git::Call) -> (Option<Outcome>, bool) {
        let Some(timeout_ms) = for_child(c.timeout_ms) else {
            let none = Outcome {
                exit: -1,
                out: Vec::new(),
                timed_out: true,
                ms: 0,
                started: false,
            };
            return (Some(none), true);
        };
        let r = git::Host.call(&git::Call {
            timeout_ms,
            ..c.clone()
        });
        let cut = timeout_ms < c.timeout_ms && r.as_ref().is_some_and(|r| r.timed_out);
        (r, cut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_the_optional_waits() {
        let end = |told: &str, ran, age| end(Some(told.as_bytes()), 100_000, ran, age, None);
        // the process's age counts, and the time since main where that is not known or cannot be
        assert_eq!(end("4.0", 20, Some(450)), Some(102_950));
        assert_eq!(end("4", 20, Some(450)), Some(102_950));
        assert_eq!(end("14.7", 20, Some(20)), Some(114_080));
        for odd in [None, Some(-1), Some(4001)] {
            assert_eq!(end("4.0", 20, odd), Some(103_380), "{odd:?}");
        }
        assert_eq!(end("4.0", 20, Some(10)), Some(103_380));
        assert_eq!(end("4.0", 5000, Some(5000)), Some(98_400));
        for bad in [
            "", "x", "-1", "+4", "0", "0.0", "4.", ".5", "4.75", "4,0", " 4.0", "4.0\n", "99999",
        ] {
            assert_eq!(end(bad, 20, Some(20)), None, "{bad:?}");
        }
        let all = Some((20, 4700));
        assert_eq!(super::end(None, 100_000, 20, Some(20), all), None);
    }

    #[test]
    fn the_launchers_start_counts_when_its_end_is_earlier() {
        let end = |age, launcher| end(Some(b"4.3"), 100_000, 20, age, Some((launcher, 4700)));
        let own = Some(103_300);
        assert_eq!(end(Some(400), 1250), Some(102_850));
        // a quick one: the watchdog's end is the earlier
        assert_eq!(end(Some(400), 500), own);
        // one that Claude Code is about to end: no time is left
        assert_eq!(end(Some(400), 4700), Some(99_400));
        assert_eq!(end(Some(400), 4701), Some(99_399));
        assert_eq!(end(Some(400), 5000), Some(99_100));
        // younger than its child, or there for longer than any hook: some other process
        for odd in [-1, 0, 399, 5001, 90_000] {
            assert_eq!(end(Some(400), odd), own, "{odd}");
        }
        // this process's own age not known
        assert_eq!(end(None, 1250), Some(102_850));
        assert_eq!(end(None, 10), Some(103_680));
    }

    #[test]
    fn a_process_knows_its_age() {
        let age = ident::own_age_ms();
        assert_eq!(age.is_some(), cfg!(unix));
        if let Some(a) = age {
            crate::timefmt::sleep_ms(60);
            let b = ident::own_age_ms().unwrap();
            assert!(a >= 0 && (50..60_000).contains(&(b - a)), "{a} {b}");
        }
    }
}
