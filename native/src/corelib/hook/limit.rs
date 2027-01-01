//! hook/limit: the time a session start has before the launcher ends it. Perl's helper has no such limit.
//!
//! The launcher tells a native hook the seconds of its watchdog (STORE_HOOK_LIMIT), which it starts right
//! after this process's fork. So both count from that fork: the deadline is now, less this process's age,
//! plus the limit, and a file that was slow to start has the less left. What a session start can do
//! without (git's facts, the queue, the machine's id) ends [`KEEP_MS`] before it at the latest; the text
//! it has taken for itself is then printed, or laid ready, in time.
//!
//! No value, or one that is none: every wait has its own limit alone. The value never makes one longer.
//! The root checks are not held to it: one cut short refuses its root, and the hook would write nothing.

use crate::corelib::git::{self, Git};
use crate::corelib::util;
use crate::proc::ident;
use crate::proc::run::Outcome;
use crate::timefmt::clock_ms;
use std::sync::OnceLock;

/// Kept for the end: 0.3 s for a child that ignores TERM (proc::run's REAP_WAIT_MS), 0.3 s to claim the
/// text, write and print. test_launcher_cases' ProbeTimes holds it to the other numbers.
const KEEP_MS: i64 = 600;

/// When the optional waits end, in `clock_ms` time.
static END: OnceLock<Option<i64>> = OnceLock::new();

/// From here on `within` counts; `start`: when `main` began.
pub fn begin(start: i64) {
    let told = util::env("STORE_HOOK_LIMIT");
    let now = clock_ms();
    let _ = END.set(end(told.as_deref(), now, now - start, ident::own_age_ms));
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
/// was set since the start).
fn end(told: Option<&[u8]>, now: i64, ran: i64, age: impl Fn() -> Option<i64>) -> Option<i64> {
    let limit = limit_ms(told?)?;
    let age = age().filter(|a| (0..=limit).contains(a)).unwrap_or(0);
    Some(now + limit - age.max(ran) - KEEP_MS)
}

/// `ms`, or what is left for optional waits when that is less: 0 or below when nothing is.
pub fn within(ms: i64) -> i64 {
    match END.get() {
        Some(Some(end)) => ms.min(end - clock_ms()),
        _ => ms,
    }
}

/// `within` for a child's time limit; None: it is not to be started.
pub fn for_child(ms: u64) -> Option<u64> {
    u64::try_from(within(ms as i64)).ok().filter(|ms| *ms > 0)
}

/// The machine's git, each call of which ends in time; one with no time left is not started, and timed out.
pub struct Timed;

impl Git for Timed {
    fn available(&self) -> bool {
        git::Host.available()
    }

    fn call(&self, c: &git::Call) -> Option<Outcome> {
        let Some(timeout_ms) = for_child(c.timeout_ms) else {
            return Some(Outcome {
                exit: -1,
                out: Vec::new(),
                timed_out: true,
                ms: 0,
                started: false,
            });
        };
        git::Host.call(&git::Call {
            timeout_ms,
            ..c.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_of_the_optional_waits() {
        let end = |told: &str, ran, age| end(Some(told.as_bytes()), 100_000, ran, || age);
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
        assert_eq!(super::end(None, 100_000, 20, || Some(20)), None);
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
