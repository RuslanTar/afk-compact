//! When a hook must be over (HOOK-4): one moment, fixed as the entry starts. What is left of it is counted
//! again right before each wait, so no step before the wait, however slow, moves the end.

use std::time::{Duration, Instant};

/// None: a command, which has no end of its own.
#[derive(Clone, Copy, Debug)]
pub struct End(Option<Instant>);

/// `WaitForSingleObject`'s INFINITE.
const ALWAYS: u32 = u32::MAX;

impl End {
    pub const NEVER: End = End(None);

    /// `ms` after this process began, which was `age` ms ago. One that is past is now.
    pub fn of_process(ms: i64, age: i64) -> End {
        End::from_now(u64::try_from(ms - age).unwrap_or(0))
    }

    fn from_now(ms: u64) -> End {
        End(Some(Instant::now() + Duration::from_millis(ms)))
    }

    /// This end, and no later than `ms` from now.
    pub fn sooner(self, ms: u64) -> End {
        let End(other) = End::from_now(ms);
        End(Some(self.0.into_iter().chain(other).min().unwrap()))
    }

    /// `ms` after this end.
    pub fn later(self, ms: u64) -> End {
        End(self.0.map(|t| t + Duration::from_millis(ms)))
    }

    /// The whole ms left now, for a wait.
    pub fn left(self) -> u32 {
        self.0.map_or(ALWAYS, |t| {
            let ms = t.saturating_duration_since(Instant::now()).as_millis();
            ms.min(u128::from(ALWAYS - 1)) as u32
        })
    }

    /// What `f` answers before the end. It runs on a thread of its own, so a disk or an account server that
    /// does not answer holds nothing up: the process then ends without it.
    pub fn ask<T: Send + 'static>(self, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        if self.0.is_none() {
            return Some(f());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let run = move || {
            let _ = tx.send(f());
        };
        std::thread::Builder::new().spawn(run).ok()?;
        rx.recv_timeout(Duration::from_millis(self.left().into()))
            .ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_is_counted_again() {
        let end = End::of_process(5_000, 1_000);
        let first = end.left();
        assert!(first > 3_000 && first <= 4_000, "{first}");
        std::thread::sleep(Duration::from_millis(30));
        assert!(end.left() <= first - 30, "{first} {}", end.left());
        assert_eq!(End::of_process(1_700, 9_000).left(), 0);
        assert_eq!(End::NEVER.left(), ALWAYS);
        assert!(End::NEVER.sooner(500).left() <= 500);
        assert!(end.sooner(60_000).left() <= first);
        assert!(end.sooner(200).left() <= 200);
        assert!(end.later(200).left() > end.left());
        assert_eq!(End::NEVER.later(1).left(), ALWAYS);
    }

    #[test]
    fn a_question_that_hangs_holds_nothing_up() {
        let t = Instant::now();
        let slow = End::NEVER.sooner(50).ask(|| {
            std::thread::sleep(Duration::from_secs(60));
            1
        });
        assert_eq!(slow, None);
        assert!(t.elapsed() < Duration::from_secs(30));
        assert_eq!(End::NEVER.ask(|| 2), Some(2));
        assert_eq!(End::NEVER.sooner(60_000).ask(|| 3), Some(3));
    }
}
