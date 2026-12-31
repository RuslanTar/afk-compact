//! corelib::userre: the user's own patterns (secret_extra_rules, ticket_pattern, ...) matched with
//! a wall-clock bound; plugin/helper/lib/userre.pm, whose header says why and gives the rules.
//!
//! Perl runs the patterns in a forked child and kills it at the limit. Here they run on a worker
//! thread, which the helper abandons at the same limit with the same answer: `stopped`, and why
//! (`timeout`, `load`, `budget`, `error`). Everything around the child is Perl's: a pattern's
//! limit (more for a large text), the process's budget and ticket_pattern's time of its own, the
//! second try after a busy machine, the session's `once/regex_slow.*` markers (both helpers read
//! and write the same files), the answers kept in memory. The numbers are userre.pm's.
//!
//! **A pattern this helper does not match.** [`compile`] answers [`Pattern::Unsupported`] for a
//! pattern with anything in it that is not on the list of [`Rx::user`], and [`UserRe::run`] and
//! [`UserRe::capture`] answer [`Unsupported`] when one of the entries is such a pattern or cannot
//! match this text. Nothing has run or been written then, so the caller can hand the whole call to
//! Perl or refuse. It is never "invalid", never "no match": a caller that holds a HARD secret rule
//! must not let the text pass on it.
//!
//! **What an abandoned thread costs.** A thread cannot be killed, so it runs on after the answer:
//! - it stops by itself [`GRACE_S`] after the limit, before its next match attempt (rx.rs
//!   `captures_by`), and never starts another pattern. One search has no end of its own: its time
//!   is the text's length times the pattern's compiled size, as the engine is the linear one
//!   (rx/listed.rs);
//! - at most [`MAX_THREADS`] run at once. Past that a pattern is not run and is stopped as
//!   `error`, Perl's answer when it cannot fork. No slice A command can get there: `log`'s budget
//!   stops two patterns and ticket_pattern's own time three;
//! - memory: [`STACK`], the text (shared, not copied) and the engine's own state (rx/listed.rs
//!   counts it before a pattern is taken), so the bound on the threads is the bound on all of it;
//! - it holds no lock, file or pipe of the helper's, and never delays the exit: the process ends
//!   without waiting for it.
//!
//! **Not as in Perl** (accepted):
//! - a pattern Perl stops can be answered in time here: the patterns run in linear time (ten
//!   `[a-z]*a` in a row on a 200-character name);
//! - no clock without Time::HiRes, so no STORE_TEST_NO_HIRES;
//! - a panic in a pattern's thread ends the helper (panic = abort: exit 70, a hook 0); a crashed
//!   child of Perl's is `error`.
//!
//! - `first` runs one entry after the other, where Perl's child runs them all and ends at the first
//!   match: the same answer, one start more of a thread for each.
//!
//! Not here, as no command reaches them: `reserve` and the manifest's time, `clear`.

use super::util;
use crate::jsonc::PStr;
use crate::rx::{Hay, Reads, Rx, RxErr};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

const LIMIT_S: f64 = 1.0;
const BUDGET_S: f64 = 3.0;
const CEIL_S: f64 = 20.0;
const START_S: f64 = 1.0;
const FREE_S: f64 = 0.05;
const CPU_SHARE: f64 = 0.5;
const PER_MB_S: f64 = 0.3;
const TICKET: &str = "ticket_pattern";
/// `$KEY_LIMIT_S{ticket_pattern}` and `$RESERVE_S{ticket_pattern}`.
const TICKET_LIMIT_S: f64 = 0.25;
const TICKET_RESERVE_S: f64 = 0.6;
const MEMO_MAX: usize = 64;
const MEMO_KEY_MAX: usize = 4096;
const MEMO_VALUES_MAX: usize = 4096;

/// Perl's child arms its own alarm this long after the limit; the worker's own stop.
const GRACE_S: f64 = 0.5;
/// The most pattern threads alive at once, abandoned ones included.
const MAX_THREADS: usize = 8;
const STACK: usize = 2 << 20;

/// What a pattern's match gives: numbers, None for Perl's undef.
pub type Values = Vec<Option<usize>>;

/// What runs for each pattern, on the worker thread: Perl's `job` closure over the text. It hands
/// the deadline to every match (`captures_by`, `all_by`).
/// An error: the engine gave up, or the deadline passed.
pub type Job = fn(&Rx, &Hay, Instant) -> Result<Values, RxErr>;

/// A pattern of the user's that Perl takes.
#[derive(Clone)]
pub enum Pattern {
    Re(Arc<Rx>),
    /// Perl takes it, this helper cannot match it (why).
    Unsupported(String),
}

/// `eval { qr/$src/ }` for a user's pattern: None when Perl refuses it (invalid). The length, the
/// eval groups, verbs and wildcard properties are settings::pattern_ok's to refuse before.
pub fn compile(src: &PStr, reads: Reads) -> Option<Pattern> {
    match Rx::user(src, reads) {
        Ok(rx) => Some(Pattern::Re(Arc::new(rx))),
        Err(RxErr::Compile(_)) => None,
        Err(e) => Some(Pattern::Unsupported(e.message().to_string())),
    }
}

/// One pattern of a setting, and its 1-based position there.
#[derive(Clone)]
pub struct Entry {
    pub re: Pattern,
    pub at: usize,
}

/// Why a pattern was stopped or not run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// It used at least half its limit in CPU time, or the session's markers say so: it is slow.
    Timeout,
    /// It did not: the machine was busy, twice.
    Load,
    Budget,
    Error,
}

impl Why {
    pub fn text(self) -> &'static str {
        match self {
            Why::Timeout => "timeout",
            Why::Load => "load",
            Why::Budget => "budget",
            Why::Error => "error",
        }
    }
}

/// A stopped pattern: its setting, its position there and why (`@STOPPED`'s row).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stopped {
    pub key: String,
    pub at: usize,
    pub why: Why,
}

/// What this module asks of the run (rc.pm). `()` is a run with no session.
pub trait Session {
    /// rc::sid_dir: the session's folder; its `once/` holds the markers.
    fn dir(&self) -> Option<Vec<u8>>;
    /// The `regex_timeout {key, index, why}` row, which rc writes once a session for each
    /// `regex_timeout.<key>.<index>.<why>`. Called at each stop.
    fn stopped(&mut self, s: &Stopped);
}

impl Session for () {
    fn dir(&self) -> Option<Vec<u8>> {
        None
    }
    fn stopped(&mut self, _s: &Stopped) {}
}

/// The entries (0-based) with a pattern this helper cannot match on this text. Nothing has run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unsupported(pub Vec<usize>);

/// One call of `run`.
pub struct Call<'a> {
    /// The setting's key.
    pub key: &'a str,
    pub entries: &'a [Entry],
    pub job: Job,
    /// Names the job: the same key, entries, tag and text answer from memory.
    pub tag: &'a str,
    pub text: &'a Arc<PStr>,
    /// Whether the run ends when this entry (0-based) is stopped.
    pub halt: &'a dyn Fn(usize) -> bool,
}

/// `run`'s answer: each entry's numbers (None: stopped, or not reached after a halt), and the
/// stopped entries (0-based) in order.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub values: Vec<Option<Values>>,
    pub stopped: Vec<usize>,
    /// The text it was made from was a character string. A kept answer serves the same characters
    /// in either form, and a job's offsets are bytes of the form it saw: read them with
    /// [`Answer::places`].
    pub chars: bool,
}

impl Answer {
    /// How to read this answer's offsets in `text`, which holds the characters the answer was made
    /// from.
    pub fn places(&self, text: &PStr) -> impl Fn(usize) -> usize {
        // by an offset in the other form, the offset in `text`
        let table = (self.chars != text.utf8 && !text.b.is_ascii()).then(|| {
            let mut t = Vec::with_capacity(text.b.len() + 1);
            for (i, &b) in text.b.iter().enumerate() {
                if text.utf8 {
                    // a character of a byte string is one byte there
                    if b & 0xC0 != 0x80 {
                        t.push(i);
                    }
                } else {
                    // and past 7F two bytes in a character string
                    t.extend(std::iter::repeat_n(i, 1 + usize::from(b >= 0x80)));
                }
            }
            t.push(text.b.len());
            t
        });
        move |at| match &table {
            Some(t) => t.get(at).or(t.last()).copied().unwrap_or(at),
            None => at,
        }
    }
}

/// `capture`'s answer; the offsets are bytes of the text's buffer, as rx.rs's (Perl: characters).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capture {
    Match {
        whole: (usize, usize),
        /// Group 1, None when the pattern has none or it took no part.
        first: Option<(usize, usize)>,
    },
    NoMatch,
    /// Stopped or not run.
    Stopped,
    /// This helper cannot match this pattern: not an answer about the text.
    Unsupported,
}

/// `$SUB_S{sub}`: the limit, the budget and the ceiling of a subcommand the mod calls with a short
/// timeout.
pub fn sub_limits(sub: &str) -> Option<(f64, f64, Option<f64>)> {
    Some(match sub {
        "log" | "ident" | "dispatch" | "prev-copy" | "claim" | "auto" | "notice"
        | "handoff-turn" | "handoff-state" => (0.25, 0.4, None),
        "measure" => (0.5, 0.6, None),
        "sweep" | "save-copy" => (1.0, 2.0, Some(5.0)),
        "checkpoint" => (1.0, 2.0, Some(6.0)),
        // cmd/hook.pl %REGEX_S
        "hook.PreCompact" | "hook.SessionStart" | "hook.SessionEnd" => (0.5, 1.0, None),
        "hook.PostCompact" => (1.0, 2.0, Some(6.0)),
        "hook.Stop" => (1.0, 1.5, Some(3.0)),
        "hook.SubagentStop" => (0.3, 0.6, None),
        "hook.StopFailure" | "hook.PermissionDenied" | "hook.UserPromptSubmit" => (0.25, 0.4, None),
        _ => return None,
    })
}

/// A pattern's runs that did not finish: (text length, CPU ms).
type Runs = Vec<(u64, i64)>;

/// The session's markers, and the session folder they were listed in.
struct Names {
    dir: Option<Vec<u8>>,
    names: HashSet<Vec<u8>>,
}

/// The module's state for one process.
pub struct UserRe {
    limit: f64,
    budget: f64,
    ceil: f64,
    start: f64,
    /// What large texts added to the budget.
    grant: f64,
    spent: f64,
    ticket_spent: f64,
    /// By key and the pattern's text.
    rec: HashMap<(String, Vec<u8>), Runs>,
    names: Option<Names>,
    noted: HashSet<(String, usize)>,
    /// `@STOPPED`: one per key and position, in order.
    pub stopped: Vec<Stopped>,
    memo: HashMap<Vec<u8>, Arc<Answer>>,
    memo_big: Option<(Vec<u8>, Arc<Answer>)>,
    /// Pattern threads alive.
    live: Arc<AtomicUsize>,
}

impl Default for UserRe {
    fn default() -> UserRe {
        UserRe {
            limit: LIMIT_S,
            budget: BUDGET_S,
            ceil: CEIL_S,
            start: START_S,
            grant: 0.0,
            spent: 0.0,
            ticket_spent: 0.0,
            rec: HashMap::new(),
            names: None,
            noted: HashSet::new(),
            stopped: Vec::new(),
            memo: HashMap::new(),
            memo_big: None,
            live: Arc::new(AtomicUsize::new(0)),
        }
    }
}

impl UserRe {
    /// The state of a run of this subcommand (main.pl sets `limits(@{$SUB_S{$sub}})`).
    pub fn for_sub(sub: &str) -> UserRe {
        let mut u = UserRe::default();
        if let Some((l, b, c)) = sub_limits(sub) {
            u.limits(l, b, c);
        }
        u
    }

    /// The ceiling is the budget when not given: large texts then add nothing.
    pub fn limits(&mut self, limit: f64, budget: f64, ceil: Option<f64>) {
        if limit > 0.0 {
            self.limit = limit;
        }
        if budget >= 0.0 {
            self.budget = budget;
            self.ceil = ceil.filter(|&c| c > budget).unwrap_or(budget);
        }
    }

    /// userre::reserve: the patterns `f` runs take their time from `seconds` of their own, not from the
    /// budget, which is as it was afterwards. `spent`: what is used up of them, by this call too.
    pub fn reserve<T>(
        &mut self,
        seconds: f64,
        spent: &mut f64,
        f: impl FnOnce(&mut UserRe) -> T,
    ) -> T {
        let own = (self.spent, self.budget, self.ceil);
        (self.spent, self.budget, self.ceil) = (*spent, seconds, seconds);
        let r = f(self);
        *spent = self.spent;
        (self.spent, self.budget, self.ceil) = own;
        r
    }

    /// `_budget`: the base and what large texts added, up to the ceiling.
    fn budget_now(&self) -> f64 {
        let b = self.budget + self.grant;
        if b < self.ceil {
            b
        } else {
            self.ceil.max(self.budget)
        }
    }

    /// `_limit`: one pattern's limit on a text of that length.
    fn limit_for(&self, key: &str, len: usize) -> f64 {
        let base = if key == TICKET {
            TICKET_LIMIT_S
        } else {
            self.limit
        };
        base + PER_MB_S * (len >> 20) as f64
    }

    fn note(&mut self, ses: &mut dyn Session, key: &str, at: usize, why: Why) {
        let s = Stopped {
            key: key.to_string(),
            at,
            why,
        };
        ses.stopped(&s);
        if self.noted.insert((s.key.clone(), at)) {
            self.stopped.push(s);
        }
    }

    /// `_records`: the pattern's runs that did not finish, from this session's marker and this
    /// process. The folder is listed once, again when the session changes.
    fn records(&mut self, dir: Option<Vec<u8>>, key: &str, qr: &PStr) -> &mut Runs {
        if self.names.as_ref().is_none_or(|n| n.dir != dir) {
            // another session's markers
            self.rec.clear();
            let names = dir
                .iter()
                .flat_map(|d| util::list_dir(&[d.as_slice(), b"/once"].concat()))
                .filter(|n| n.starts_with(b"regex_slow."))
                .collect();
            self.names = Some(Names { dir, names });
        }
        let names = &self.names;
        self.rec
            .entry((key.to_string(), qr.b.clone()))
            .or_insert_with(|| {
                let name = marker(key, qr);
                match names {
                    Some(Names {
                        dir: Some(d),
                        names,
                    }) if names.contains(name.as_bytes()) => {
                        let path = [d.as_slice(), b"/once/", name.as_bytes()].concat();
                        let raw = crate::plat::fs::read_file(&path, Some(65536));
                        raw.unwrap_or_default()
                            .split(|&b| b == b'\n')
                            .filter_map(marker_line)
                            .collect()
                    }
                    _ => Vec::new(),
                }
            })
    }

    /// `_slow`: the pattern's runs that did not finish, on texts no longer than this one, used
    /// this text's limit in CPU time.
    fn slow(&mut self, dir: Option<Vec<u8>>, key: &str, qr: &PStr, len: usize, limit: f64) -> bool {
        let sum: i64 = self
            .records(dir, key, qr)
            .iter()
            .filter(|r| r.0 <= len as u64)
            .map(|r| r.1)
            .sum();
        sum >= (limit * 1000.0) as i64
    }

    fn record(&mut self, dir: Option<Vec<u8>>, key: &str, qr: &PStr, len: usize, ms: i64) {
        if ms <= 0 {
            return;
        }
        self.records(dir.clone(), key, qr).push((len as u64, ms));
        if let Some(d) = dir {
            let path = [d.as_slice(), b"/once/", marker(key, qr).as_bytes()].concat();
            // a marker that cannot be written costs the next process one more stop
            let _ = crate::lock::append(&path, format!("{len} {ms}\n").as_bytes());
        }
    }

    /// `run`: the job over each entry's pattern, under the time bound.
    pub fn run(&mut self, ses: &mut dyn Session, c: &Call) -> Result<Arc<Answer>, Unsupported> {
        let mut threads = Threads {
            live: Arc::clone(&self.live),
            start: self.start,
        };
        self.run_with(ses, c, &mut threads)
    }

    /// `run` over any children (tests can them).
    fn run_with(
        &mut self,
        ses: &mut dyn Session,
        c: &Call,
        children: &mut dyn Children,
    ) -> Result<Arc<Answer>, Unsupported> {
        let n = c.entries.len();
        let mut res = Vec::with_capacity(n);
        let mut bad = Vec::new();
        for (i, e) in c.entries.iter().enumerate() {
            match &e.re {
                Pattern::Re(rx) if rx.runs_on(c.text).is_ok() => res.push(Arc::clone(rx)),
                _ => bad.push(i),
            }
        }
        if !bad.is_empty() {
            return Err(Unsupported(bad));
        }
        if n == 0 {
            return Ok(Arc::default());
        }
        let (memo, big) = memo_key(c, &res);
        let kept = match &self.memo_big {
            Some((k, a)) if big && *k == memo => Some(a),
            _ => self.memo.get(&memo),
        };
        if let Some(a) = kept {
            return Ok(Arc::clone(a));
        }
        let len = util::length(c.text);
        let limit = self.limit_for(c.key, len);
        self.grant += PER_MB_S * (len >> 20) as f64 * n as f64;
        let mut out = Answer {
            values: vec![None; n],
            stopped: Vec::new(),
            chars: c.text.utf8,
        };
        let mut again = HashSet::new();
        let mut i = 0;
        while i < n {
            let left = if c.key == TICKET {
                TICKET_RESERVE_S - self.ticket_spent
            } else {
                self.budget_now() - self.spent
            };
            let slow = self.slow(ses.dir(), c.key, res[i].qr(), len, limit);
            if slow || left <= 0.01 {
                let why = if slow {
                    Why::Timeout
                } else if again.contains(&i) {
                    Why::Load
                } else {
                    Why::Budget
                };
                self.note(ses, c.key, c.entries[i].at, why);
                out.stopped.push(i);
                if (c.halt)(i) {
                    break;
                }
                i += 1;
                continue;
            }
            let mut to = i;
            while to + 1 < n && !self.slow(ses.dir(), c.key, res[to + 1].qr(), len, limit) {
                to += 1;
            }
            let child = children.run(&Batch {
                res: &res[i..=to],
                job: c.job,
                text: c.text,
                limit,
                cap: left,
            });
            if c.key == TICKET {
                self.ticket_spent += child.cost;
            } else {
                self.spent += child.cost;
            }
            let miss = i + child.got.len();
            for (k, v) in child.got.into_iter().enumerate() {
                out.values[i + k] = Some(v);
            }
            let Some(stop) = child.stop else {
                i = to + 1;
                continue;
            };
            // a second try after a busy machine, cut by the budget: still the machine
            let why = if stop.why == Why::Budget && again.contains(&miss) {
                Why::Load
            } else {
                stop.why
            };
            // a run the budget cut short says nothing of the pattern
            if stop.mid && matches!(stop.why, Why::Timeout | Why::Load) {
                let s = if why == Why::Timeout { limit } else { stop.cpu };
                self.record(ses.dir(), c.key, res[miss].qr(), len, (s * 1000.0) as i64);
            }
            // a busy machine is not a slow pattern: once more, then the safe side for this call
            if why == Why::Load && again.insert(miss) {
                i = miss;
                continue;
            }
            self.note(ses, c.key, c.entries[miss].at, why);
            out.stopped.push(miss);
            if (c.halt)(miss) {
                break;
            }
            i = miss + 1;
        }
        let out = Arc::new(out);
        let numbers: usize = out.values.iter().flatten().map(Vec::len).sum();
        if numbers <= MEMO_VALUES_MAX {
            if big {
                self.memo_big = Some((memo, Arc::clone(&out)));
            } else {
                if self.memo.len() >= MEMO_MAX {
                    self.memo.clear();
                }
                self.memo.insert(memo, Arc::clone(&out));
            }
        }
        Ok(out)
    }

    /// `first` over one text, `match`: the first entry that matches it, or that is stopped. One this
    /// helper cannot match counts too: the callers only ask more for it.
    pub fn first(
        &mut self,
        ses: &mut dyn Session,
        key: &str,
        entries: &[Entry],
        s: &PStr,
    ) -> Option<usize> {
        let text = Arc::new(s.clone());
        entries.iter().position(|e| {
            let call = Call {
                key,
                entries: std::slice::from_ref(e),
                job: hit_job,
                tag: "first.1",
                text: &text,
                halt: &|_| true,
            };
            match self.run(ses, &call) {
                Err(_) => true,
                Ok(a) => a.values[0].as_ref().is_none_or(|v| !v.is_empty()),
            }
        })
    }

    /// `capture`: the first match of one pattern, and its group 1.
    pub fn capture(&mut self, ses: &mut dyn Session, key: &str, e: &Entry, s: &PStr) -> Capture {
        let call = Call {
            key,
            entries: std::slice::from_ref(e),
            job: capture_job,
            tag: "capture",
            text: &Arc::new(s.clone()),
            halt: &|_| false,
        };
        let Ok(a) = self.run(ses, &call) else {
            return Capture::Unsupported;
        };
        let place = a.places(s);
        let at = |v: &Values, k: usize| v.get(k).copied().flatten().map(&place);
        let pair = |v: &Values, k: usize| Some((at(v, k)?, at(v, k + 1)?));
        match a.values[0].as_ref() {
            None => Capture::Stopped,
            Some(v) => pair(v, 0).map_or(Capture::NoMatch, |whole| Capture::Match {
                whole,
                first: pair(v, 2),
            }),
        }
    }
}

/// `first`'s job: a number when it matches, none when it does not.
fn hit_job(rx: &Rx, hay: &Hay, by: Instant) -> Result<Values, RxErr> {
    let hit = rx.captures_by(hay, 0, Some(by))?;
    Ok(hit.map_or(Vec::new(), |_| vec![Some(1)]))
}

/// `capture`'s job: the ends of the match and of group 1; nothing when there is no match.
fn capture_job(rx: &Rx, hay: &Hay, by: Instant) -> Result<Values, RxErr> {
    let Some(g) = rx.captures_by(hay, 0, Some(by))? else {
        return Ok(Vec::new());
    };
    let ends = |k: usize| g.get(k).copied().flatten();
    Ok([ends(0), ends(1)]
        .iter()
        .flat_map(|p| [p.map(|p| p.0), p.map(|p| p.1)])
        .collect())
}

/// A marker's file name: `regex_slow.<key>.<16 hex of the sha256 of the pattern's text>`.
fn marker(key: &str, qr: &PStr) -> String {
    format!("regex_slow.{key}.{}", &crate::sha::hex256(&qr.b)[..16])
}

/// `\A([0-9]{1,12}) ([0-9]{1,9})\z`.
fn marker_line(l: &[u8]) -> Option<(u64, i64)> {
    let l = std::str::from_utf8(l).ok()?;
    let (a, b) = l.split_once(' ')?;
    let digits =
        |s: &str, n: usize| (1..=n).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(a, 12) || !digits(b, 9) {
        return None;
    }
    Some((a.parse().ok()?, b.parse().ok()?))
}

/// The key of a kept answer, as Perl makes it and compares it: joined as strings, equal when the
/// characters are, whatever form the text or a pattern is held in. A text whose characters were
/// scanned before gets that scan's answer, so in one batch the second form of a command that was
/// withheld is withheld too, though its own scan could read a letter past 7F otherwise. And whether
/// it is one of the long keys, of which only the last is kept.
fn memo_key(c: &Call, res: &[Arc<Rx>]) -> (Vec<u8>, bool) {
    let nul = PStr::ascii("\0");
    let (key, tag) = (PStr::ascii(c.key), PStr::ascii(c.tag));
    let mut parts = vec![&key];
    for p in res.iter().map(|rx| rx.qr()).chain([&tag, &**c.text]) {
        parts.extend([&nul, p]);
    }
    let k = util::cat(&parts);
    let big = util::length(&k) > MEMO_KEY_MAX;
    (k.key_form().into_owned(), big)
}

// ------------------------------------------------------------------ the child

/// Patterns to run one after the other in one child.
struct Batch<'a> {
    res: &'a [Arc<Rx>],
    job: Job,
    text: &'a Arc<PStr>,
    /// Seconds for one pattern.
    limit: f64,
    /// Seconds for them all, the free part of the start apart.
    cap: f64,
}

/// `_child`'s answer: the numbers of the first patterns, and what stopped the next one.
struct Child {
    got: Vec<Values>,
    /// Seconds from the start to the last answer, or to the stop, less the free part of the start.
    cost: f64,
    /// None: every pattern answered.
    stop: Option<Stop>,
}

struct Stop {
    why: Why,
    /// The pattern was being matched (the child had started).
    mid: bool,
    /// The CPU seconds it had used.
    cpu: f64,
}

trait Children {
    fn run(&mut self, b: &Batch) -> Child;
}

/// The worker threads.
struct Threads {
    live: Arc<AtomicUsize>,
    /// `$START_S`: a thread not started by then (a busy machine) is stopped as `load`.
    start: f64,
}

/// A thread's place among [`MAX_THREADS`], given back when the thread ends.
struct Seat(Arc<AtomicUsize>);

impl Seat {
    fn take(live: &Arc<AtomicUsize>) -> Option<Seat> {
        // counted first and given back at once when there is no place
        let seat = Seat(Arc::clone(live));
        (live.fetch_add(1, Ordering::Relaxed) < MAX_THREADS).then_some(seat)
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

enum Msg {
    Ready(sys::Clock),
    Got(Values),
    /// The match gave up: at its own deadline, or an engine error.
    Failed {
        deadline: bool,
    },
}

/// The worker: tells when it starts, then each pattern's numbers. It ends when nobody listens.
fn work(res: &[Arc<Rx>], job: Job, text: &PStr, limit: f64, tx: &Sender<Msg>) {
    if tx.send(Msg::Ready(sys::clock())).is_err() {
        return;
    }
    let hay = Hay::new(text);
    for rx in res {
        let by = Instant::now() + Duration::from_secs_f64(limit + GRACE_S);
        let m = match job(rx, &hay, by) {
            Ok(v) => Msg::Got(v),
            Err(_) => Msg::Failed {
                deadline: Instant::now() >= by,
            },
        };
        let failed = matches!(m, Msg::Failed { .. });
        if tx.send(m).is_err() || failed {
            return;
        }
    }
}

/// A stop at the limit is the pattern's only when it used `$CPU_SHARE` of the limit in CPU time.
fn blame(why: Why, cpu: f64, limit: f64) -> Why {
    if why == Why::Timeout && cpu < limit * CPU_SHARE {
        Why::Load
    } else {
        why
    }
}

impl Children for Threads {
    fn run(&mut self, b: &Batch) -> Child {
        let t0 = Instant::now();
        let el = || t0.elapsed().as_secs_f64();
        let (tx, rx) = channel();
        let spawned = Seat::take(&self.live).and_then(|seat| {
            let (res, job, text) = (b.res.to_vec(), b.job, Arc::clone(b.text));
            let limit = b.limit;
            std::thread::Builder::new()
                .name("userre".into())
                .stack_size(STACK)
                .spawn(move || {
                    let _seat = seat;
                    work(&res, job, &text, limit, &tx);
                })
                .ok()
        });
        let Some(thread) = spawned else {
            let t = el();
            return Child {
                got: Vec::new(),
                cost: t - t.min(FREE_S),
                stop: Some(Stop {
                    why: Why::Error,
                    mid: false,
                    cpu: 0.0,
                }),
            };
        };
        let mut got = Vec::new();
        // the clock of the thread and when it started; the last message, and its CPU time then
        let mut ready: Option<(sys::Clock, f64)> = None;
        let mut since = 0.0;
        let mut cpu_at = 0.0;
        let why = loop {
            let (mut end, mut what) = match ready {
                None => (self.start, Why::Load),
                Some(_) => (since + b.limit, Why::Timeout),
            };
            let stop = b.cap + ready.map_or(FREE_S, |r| r.1.min(FREE_S));
            if stop < end {
                (end, what) = (stop, Why::Budget);
            }
            let left = end - el();
            if left <= 0.0 {
                break Some(what);
            }
            match rx.recv_timeout(Duration::from_secs_f64(left)) {
                Ok(Msg::Ready(clock)) => {
                    since = el();
                    cpu_at = sys::cpu(&thread, clock);
                    ready = Some((clock, since));
                }
                Ok(Msg::Got(v)) => {
                    since = el();
                    got.push(v);
                    if got.len() == b.res.len() {
                        break None;
                    }
                    cpu_at = ready.map_or(0.0, |r| sys::cpu(&thread, r.0));
                }
                Ok(Msg::Failed { deadline }) => {
                    break Some(match deadline {
                        false => Why::Error,
                        true if el() >= end => what,
                        true => Why::Timeout,
                    });
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break Some(Why::Error),
            }
        };
        let Some(why) = why else {
            // it has nothing left to do
            let _ = thread.join();
            return Child {
                got,
                cost: since - ready.map_or(0.0, |r| r.1.min(FREE_S)),
                stop: None,
            };
        };
        let t = el();
        let cpu = ready.map_or(0.0, |r| sys::cpu(&thread, r.0) - cpu_at);
        Child {
            got,
            cost: t - ready.map_or(t, |r| r.1).min(FREE_S),
            stop: Some(Stop {
                why: blame(why, cpu, b.limit),
                mid: ready.is_some(),
                cpu,
            }),
        }
        // `thread` and `rx` go here: the thread is on its own, and its next message ends it
    }
}

/// A thread's CPU time, read from another thread: `clock()` runs on the thread itself, `cpu`
/// gives its seconds, 0 when they cannot be read (it has ended): the stop is then the machine's,
/// and the pattern gets its second try.
#[cfg(target_os = "linux")]
mod sys {
    pub type Clock = Option<libc::clockid_t>;

    pub fn clock() -> Clock {
        let mut id: libc::clockid_t = 0;
        // SAFETY: the calling thread's own handle; id is writable.
        let r = unsafe { libc::pthread_getcpuclockid(libc::pthread_self(), &mut id) };
        (r == 0).then_some(id)
    }

    pub fn cpu(_thread: &std::thread::JoinHandle<()>, clock: Clock) -> f64 {
        let Some(id) = clock else {
            return 0.0;
        };
        let mut t = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: t is writable; the clock of an ended thread is an error.
        if unsafe { libc::clock_gettime(id, &mut t) } != 0 {
            return 0.0;
        }
        t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
    }
}

#[cfg(target_os = "macos")]
mod sys {
    pub type Clock = libc::mach_port_t;

    pub fn clock() -> Clock {
        // SAFETY: the calling thread's own handle.
        unsafe { libc::pthread_mach_thread_np(libc::pthread_self()) }
    }

    pub fn cpu(_thread: &std::thread::JoinHandle<()>, clock: Clock) -> f64 {
        // SAFETY: plain data, all zero is a value of it.
        let mut i: libc::thread_basic_info = unsafe { std::mem::zeroed() };
        let mut n = libc::THREAD_BASIC_INFO_COUNT;
        // SAFETY: i has the n words this flavor fills; the port of an ended thread is an error.
        let r = unsafe {
            libc::thread_info(
                clock,
                libc::THREAD_BASIC_INFO as libc::thread_flavor_t,
                (&raw mut i).cast(),
                &mut n,
            )
        };
        if r != 0 {
            return 0.0;
        }
        let s = |t: libc::time_value_t| f64::from(t.seconds) + f64::from(t.microseconds) / 1e6;
        s(i.user_time) + s(i.system_time)
    }
}

#[cfg(windows)]
mod sys {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetThreadTimes;

    /// The thread's handle is enough.
    #[derive(Clone, Copy)]
    pub struct Clock;

    pub fn clock() -> Clock {
        Clock
    }

    pub fn cpu(thread: &std::thread::JoinHandle<()>, _clock: Clock) -> f64 {
        const ZERO: FILETIME = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut c, mut e, mut k, mut u) = (ZERO, ZERO, ZERO, ZERO);
        // SAFETY: the handle is the JoinHandle's, open while it lives; the times are writable.
        let ok = unsafe { GetThreadTimes(thread.as_raw_handle(), &mut c, &mut e, &mut k, &mut u) };
        if ok == 0 {
            return 0.0;
        }
        let s = |t: FILETIME| {
            (f64::from(t.dwHighDateTime) * 4_294_967_296.0 + f64::from(t.dwLowDateTime)) / 1e7
        };
        s(k) + s(u)
    }
}

#[cfg(test)]
mod tests;
