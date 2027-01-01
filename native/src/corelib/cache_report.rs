//! cache_report: the reader of cachestate.pm: whether a session's prompt cache is warm, from Claude
//! Code's own status-line `prompt_cache`, else from the transcript's last main `api-request` line, with
//! the plugin's keep-warm on top. [`report`] is the `<plugin>-cache/v1` object
//! (plugin/assets/cache-contract.md); cache_bar.rs shows it.

use super::cachestate::{self, float, number, set, whole};
use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use std::cmp::Ordering;
use std::ops::{Add, Sub};

/// $PING_S and $LATEST_S: keep-warm's next ping after the last warm request, and the latest one.
const PING_S: f64 = 50.0 * 60.0;
const LATEST_S: f64 = 58.0 * 60.0;
/// $PENDING_S: a ping reads as pending this long after its keep_warm_send row at most.
const PENDING_S: f64 = 150.0;
/// $TOUCH_SLACK_S: a ping counts after a main request whose start only `expires_at` bounds, within
/// this much of that bound.
const TOUCH_SLACK_S: f64 = 5.0;
/// $UNRECORDED_S: a main request Claude Code has not recorded yet reads as warm this long at most.
const UNRECORDED_S: f64 = 600.0;
/// @TAIL: how much of the transcript is read for the last main request, growing once.
const TAIL: [u64; 2] = [256 * 1024, 2 * 1024 * 1024];
const HOUR_S: f64 = 3600.0;

/// cachestate::schema.
pub fn schema(ctx: &Ctx) -> PStr {
    util::cat(&[&ctx.brand, &PStr::ascii("-cache/v1")])
}

/// %TTL_S: the TTLs a cache can have.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ttl {
    Hour,
    Minutes,
}

impl Ttl {
    pub fn of(v: Option<&Val>) -> Option<Ttl> {
        match util::plain(v?)?.b.as_slice() {
            b"1h" => Some(Ttl::Hour),
            b"5m" => Some(Ttl::Minutes),
            _ => None,
        }
    }

    pub fn seconds(self) -> f64 {
        match self {
            Ttl::Hour => HOUR_S,
            Ttl::Minutes => 300.0,
        }
    }

    fn val(self) -> Val {
        jsonc::s(match self {
            Ttl::Hour => "1h",
            Ttl::Minutes => "5m",
        })
    }
}

/// A time or an amount as Perl counts with it: two whole numbers as whole numbers (also past 2^53, where a
/// float has not every one), anything else as floats.
#[derive(Clone, Copy, Debug)]
struct Amount(Num);

impl Amount {
    fn of(n: Num) -> Amount {
        const END: f64 = 9_223_372_036_854_775_808.0;
        Amount(match n {
            Num::Nv(f) if f.fract() == 0.0 && (-END..END).contains(&f) => Num::Iv(f as i64),
            Num::Uv(u) => i64::try_from(u).map_or(n, Num::Iv),
            n => n,
        })
    }

    fn by(self, o: Amount, whole: fn(i128, i128) -> i128, part: fn(f64, f64) -> f64) -> Amount {
        // a result that neither a signed nor an unsigned whole number holds is a float
        let own = match (self.whole(), o.whole()) {
            (Some(a), Some(b)) => {
                let n = whole(a, b);
                let signed = i64::try_from(n).ok().map(Num::Iv);
                signed.or(u64::try_from(n).ok().map(Num::Uv))
            }
            _ => None,
        };
        own.map_or_else(
            || Amount::of(Num::Nv(part(float(self.0), float(o.0)))),
            Amount,
        )
    }

    fn whole(self) -> Option<i128> {
        match self.0 {
            Num::Iv(i) => Some(i.into()),
            Num::Uv(u) => Some(u.into()),
            Num::Nv(_) => None,
        }
    }

    fn max(self, o: Amount) -> Amount {
        if o > self { o } else { self }
    }
}

impl From<f64> for Amount {
    fn from(f: f64) -> Amount {
        Amount::of(Num::Nv(f))
    }
}

impl PartialEq for Amount {
    fn eq(&self, o: &Amount) -> bool {
        self.partial_cmp(o) == Some(Ordering::Equal)
    }
}
impl PartialOrd for Amount {
    fn partial_cmp(&self, o: &Amount) -> Option<Ordering> {
        match (self.whole(), o.whole()) {
            (Some(a), Some(b)) => a.partial_cmp(&b),
            _ => float(self.0).partial_cmp(&float(o.0)),
        }
    }
}
impl<T: Into<Amount>> Add<T> for Amount {
    type Output = Amount;
    fn add(self, o: T) -> Amount {
        self.by(o.into(), |a, b| a + b, |a, b| a + b)
    }
}
impl<T: Into<Amount>> Sub<T> for Amount {
    type Output = Amount;
    fn sub(self, o: T) -> Amount {
        self.by(o.into(), |a, b| a - b, |a, b| a - b)
    }
}

/// `$v->{k}` as a time or an amount (`_num`).
fn num(v: &Val, k: &str) -> Option<Amount> {
    number(v.get(k)).map(Amount::of)
}

/// The same for what is counted in floats.
fn part(v: &Val, k: &str) -> Option<f64> {
    number(v.get(k)).map(float)
}

/// `int($v)`.
fn int(v: impl Into<Amount>) -> Val {
    Val::Num(whole(v.into().0))
}

fn int_or_null(v: Option<Amount>) -> Val {
    v.map_or(Val::Null, int)
}

fn hash<'a>(v: &'a Val, k: &str) -> Option<&'a Val> {
    v.get(k).filter(|h| util::is_hash(h))
}

/// The last main request in a transcript: when it started, and its cache's TTL (None: it names none).
#[derive(Clone, Copy, Debug)]
pub struct Main {
    pub at: f64,
    pub ttl: Option<Ttl>,
}

/// cachestate::last_main.
pub fn last_main(path: Option<&[u8]>) -> Option<Main> {
    let path = path.filter(|p| util::is_abs(p))?;
    let size = std::fs::metadata(fs::path(path)).ok()?;
    let size = size.is_file().then_some(size.len())?;
    for n in TAIL {
        let tail = util::read_tail(path, n)?;
        if let Some(m) = tail.split(|c| *c == b'\n').rev().find_map(main_row) {
            return Some(m);
        }
        if size <= n {
            break;
        }
    }
    None
}

/// A transcript line that is a main `api-request` one.
fn main_row(line: &[u8]) -> Option<Main> {
    let what = b"\"api-request\"";
    if !line.windows(what.len()).any(|w| w == what) {
        return None;
    }
    let j = jsonc::decode(line).ok().filter(util::is_hash)?;
    if !util::is(&util::plain_at(&j, "type")?, "api-request") {
        return None;
    }
    let source = util::plain_at(&j, "querySource")?.b;
    let more = source.strip_prefix(b"repl_main_thread")?;
    if !more.is_empty() && !more.starts_with(b":") {
        return None;
    }
    let at = cachestate::epoch(&util::plain_at(&j, "timestamp")?)?;
    let ttl = match j.get("cacheControl") {
        Some(Val::Arr(l)) => l.last().map(|last| {
            let v = hash(last, "value");
            Ttl::of(v.and_then(|v| v.get("ttl"))).unwrap_or(Ttl::Minutes)
        }),
        _ => None,
    };
    Some(Main { at, ttl })
}

/// cachestate::_ping: a ping of the gap: its start and its end.
fn ping(kw: &Val, key: &str) -> Option<(Amount, Option<Amount>)> {
    let Some(Val::Arr(p)) = kw.get(key) else {
        return None;
    };
    let at = |i: usize| number(p.get(i)).map(Amount::of);
    Some((at(0)?, at(1)))
}

/// cachestate::report. `sid`: `--sid`; `input`: the status line's JSON.
pub fn report(ctx: &Ctx, sid: Option<&[u8]>, input: Option<&Val>, now: f64) -> Val {
    let now = Amount::from(now);
    let mut r = jsonc::map(vec![
        ("schema", Val::Str(schema(ctx))),
        ("sid", Val::Null),
        ("now", int(now)),
        ("state", jsonc::s("unknown")),
        ("label", jsonc::s("unknown")),
        ("why", jsonc::s("no-data")),
        ("ttl", Val::Null),
        ("source", Val::Null),
        ("last", Val::Null),
        ("expires_at", Val::Null),
        ("seconds_left", Val::Null),
        ("age_s", Val::Null),
        ("keep_warm", Val::Null),
        ("ended_at", Val::Null),
        ("plugin_version", ctx.version.clone()),
    ]);
    let input = input.filter(|i| util::is_hash(i));
    let field = |k: &str| input.and_then(|i| i.get(k));
    let theirs = field("session_id").filter(|v| util::plain(v).is_some());
    let sid = sid
        .map(|s| Val::Str(PStr::bytes(s)))
        .or_else(|| theirs.cloned());
    // --sid and the status line's session_id must agree
    let own = sid.as_ref().and_then(util::plain).filter(|s| {
        let agrees = |t: &Val| util::plain(t).is_some_and(|t| util::eq(&t, s));
        cachestate::sid_ok(&s.b) && theirs.is_none_or(agrees)
    });
    let (Some(sid), Some(own)) = (sid, own) else {
        set(&mut r, "why", jsonc::s("bad-sid"));
        return r;
    };
    set(&mut r, "sid", sid);
    let st = cachestate::state_of(ctx, &own.b);
    let pc = field("prompt_cache").filter(|p| util::is_hash(p));
    let path = match field("transcript_path").and_then(util::plain) {
        Some(p) => Some(p),
        None => st.as_ref().and_then(|s| util::plain_at(s, "transcript")),
    };
    let main = last_main(path.as_ref().map(|p| p.b.as_slice()));
    let kw = st.as_ref().and_then(|s| hash(s, "keep_warm"));
    let mut around = Around {
        kw,
        ended_at: st.as_ref().and_then(|s| num(s, "ended_at")),
        now,
        main_at: None,
        live: true,
        anchor: None,
    };
    if pc.and_then(|p| p.get("caching_observed")) == Some(&Val::Bool(false)) {
        set(&mut r, "why", jsonc::s("caching-off"));
        return around.with_kw(r);
    }

    // the main session's last request: Claude Code's ledger, else the transcript
    let (mut src, mut ttl, mut exp) = (None, None, None);
    let (mut main_at, mut anchor, mut pc_start) = (None, None, None);
    let main_ttl = main.and_then(|m| m.ttl);
    if let Some((p, e)) = pc.and_then(|p| Some((p, num(p, "expires_at")?))) {
        src = Some("claude-code");
        ttl = Ttl::of(p.get("ttl"));
        exp = Some(e);
        main_at = main.map(|m| m.at.into());
        // the start of the last request prompt_cache has the response of: expires_at less the TTL
        pc_start = ttl.map(|t| e - t.seconds());
        // without the transcript, the last request started no later than that
        anchor = main_at.or(pc_start);
    } else if let (Some(m), Some(t)) = (main, main_ttl) {
        (src, ttl) = (Some("transcript"), Some(t));
        main_at = Some(m.at.into());
        exp = Some(Amount::from(m.at) + t.seconds());
        anchor = main_at;
    }
    let mut last = main_at.map(|at| ("main", at));
    let mut why = None;
    // keep-warm's pings that started after the last main request: the gap's last warm one and its last
    // fork-miss; the later of the two decides
    let after = |p: &(Amount, Option<Amount>)| match (main_at, anchor) {
        (Some(m), _) => p.0 > m,
        (None, Some(a)) => p.1.unwrap_or(p.0) + TOUCH_SLACK_S >= a,
        (None, None) => true,
    };
    let warm = kw.and_then(|k| ping(k, "warm_ping")).filter(after);
    let miss = kw.and_then(|k| ping(k, "miss_ping")).filter(after);
    let compacted = st.as_ref().and_then(|s| num(s, "compacted_at"));
    if let Some((at, _)) = miss.filter(|m| warm.is_none_or(|w| m.0 > w.0)) {
        // the ping did not read the main prefix: the main cache was found cold
        last = Some(("keep_warm", at));
        src = src.or(Some("plugin"));
        // a compaction after that ping leaves a nearly empty context: compacted (below), not cold
        why = compacted.is_none_or(|c| c <= at).then_some("fork-miss");
    } else if let Some((at, _)) = warm {
        last = Some(("keep_warm", at));
        if src.is_none() {
            (src, ttl, exp) = (Some("plugin"), Some(Ttl::Hour), Some(at + HOUR_S));
        } else if ttl == Some(Ttl::Hour) {
            exp = Some(exp.map_or(at + HOUR_S, |e: Amount| e.max(at + HOUR_S)));
        }
    }
    // the transcript's last main request started after the one prompt_cache has the response of, so
    // Claude Code has not recorded it yet: warm from its start, for UNRECORDED_S at most
    let unrecorded = match (why, last, pc_start, main_at) {
        (None, Some(("main", _)), Some(p), Some(m)) => Some(m).filter(|m| *m > p + TOUCH_SLACK_S),
        _ => None,
    };
    let optimistic = unrecorded.filter(|m| {
        let fresh = now - *m <= UNRECORDED_S.into() && *m <= now + TOUCH_SLACK_S;
        fresh && compacted.is_none_or(|c| *m > c)
    });
    if let Some(m) = optimistic {
        ttl = main_ttl.or(ttl);
        exp = ttl.map(|t| m + t.seconds());
    }
    // a compaction after the last request: the next one writes the cache anew. It reads compacted until
    // a main request starts, a ping reads the cache, or prompt_cache moves past it.
    let mut reference = last.map(|l| l.1).or(anchor);
    if unrecorded.is_some() && optimistic.is_none() {
        reference = pc_start;
    }
    let after_last = compacted.is_some_and(|c| reference.is_none_or(|r| c > r));
    if why.is_none() && optimistic.is_none() && src.is_some() && after_last {
        why = Some("compacted");
    }
    set(&mut r, "source", jsonc::opt_str(src));
    set(&mut r, "ttl", ttl.map_or(Val::Null, Ttl::val));
    if let Some((kind, at)) = last {
        let by = if kind == "keep_warm" {
            Some("plugin")
        } else {
            src
        };
        let v = jsonc::map(vec![
            ("kind", jsonc::s(kind)),
            ("at", int(at)),
            ("source", jsonc::opt_str(by)),
        ]);
        set(&mut r, "last", v);
        set(&mut r, "age_s", int(now - at));
    }
    let (state, why) = match (why, src, exp) {
        (Some(w), ..) => ("cold", Some(w)),
        (None, Some(_), Some(e)) => {
            let left = if e > now { e - now } else { 0.0.into() };
            set(&mut r, "expires_at", int(e));
            set(&mut r, "seconds_left", int(left));
            if optimistic.is_some() {
                set(&mut r, "optimistic", Val::Bool(true));
            }
            if e > now {
                ("warm", None)
            } else {
                ("cold", Some("expired"))
            }
        }
        _ => ("unknown", Some("no-data")),
    };
    set(&mut r, "state", jsonc::s(state));
    set(&mut r, "why", jsonc::opt_str(why));
    around.main_at = main_at;
    around.live = pc.is_some();
    around.anchor = anchor;
    around.with_kw(r)
}

/// cachestate::_label: the state in one word: `state`, except right after a compaction.
pub fn label(r: &Val) -> PStr {
    let is = |k: &str, w: &str| {
        r.get(k)
            .and_then(util::plain)
            .is_some_and(|t| util::is(&t, w))
    };
    if is("state", "cold") && is("why", "compacted") {
        return PStr::ascii("compacted");
    }
    let state = r.get("state").and_then(util::scalar);
    state.unwrap_or_else(|| PStr::ascii("unknown"))
}

/// What `_with_kw` adds the keep-warm part from.
struct Around<'a> {
    kw: Option<&'a Val>,
    ended_at: Option<Amount>,
    now: Amount,
    /// The last main request.
    main_at: Option<Amount>,
    /// The status line gave its prompt_cache.
    live: bool,
    /// The last main request's bound from prompt_cache.
    anchor: Option<Amount>,
}

impl Around<'_> {
    /// cachestate::_with_kw: keep_warm, ended_at and label.
    fn with_kw(&self, mut r: Val) -> Val {
        let now = self.now;
        let resumed = |end: &Amount| self.main_at.is_some_and(|m| m > *end);
        let end = self.ended_at.filter(|e| !self.live && !resumed(e));
        set(&mut r, "ended_at", int_or_null(end));
        let word = Val::Str(label(&r));
        set(&mut r, "label", word);
        let Some(kw) = self.kw else { return r };
        let raw = |k: &str| number(kw.get(k)).map_or(Val::Null, Val::Num);
        let hours = part(kw, "hours");
        let max = hours.map(|h| ((h * 60.0 - 1.0) / 50.0).trunc().max(0.0).into());
        let started = num(kw, "started_at");
        let stop = hash(kw, "stop");
        let gap = num(kw, "gap_start");
        let warm = num(kw, "warm_at").or(gap);
        // a reset wait's next ping, when a row set one after the last warm request
        let next = num(kw, "next_at").filter(|n| warm.is_some_and(|w| *n > w));
        // the gap's own interval between pings, and the scale of the bounds below
        let ping = part(kw, "ping_s").filter(|p| *p >= 1.0).unwrap_or(PING_S);
        let scale = ping / PING_S;
        // warming runs from its start row to its stop row; a gap whose stop never came ends at the bound
        // of its last warm request, at the cutoff, at the session's end, or at a main request after it
        let active = warm.filter(|w| {
            let Some(started) = started else { return false };
            let last = num(kw, "last_at").unwrap_or(started);
            let cutoff = |h: f64| gap.unwrap_or(started) + h * 3600.0 * scale + 600.0;
            stop.is_none()
                && end.is_none()
                && now <= *w + LATEST_S * scale + 120.0
                && hours.is_none_or(|h| now < cutoff(h))
                && !self.main_at.is_some_and(|m| m > last)
        });
        // a ping is out: its send row, no result row yet
        let sent = num(kw, "sent_at");
        let pending = active.is_some() && sent.is_some_and(|s| now - s <= PENDING_S.into());
        // keep-warm refused the gap before warming: its reason, until a main request after that row
        let stopped = stop.and_then(|s| num(s, "at"));
        let holds = |at: Amount| match self.main_at.or(self.anchor) {
            Some(m) => m <= at,
            None => now < at + HOUR_S,
        };
        let refused = stop.is_some_and(|s| util::truthy(s.get("refused")));
        let off = refused && end.is_none() && stopped.is_some_and(holds);
        let why = || {
            let w = stop.and_then(|s| s.get("why"));
            w.cloned().unwrap_or(Val::Null)
        };
        let count = |v: &Val, k: &str| Val::Num(number(v.get(k)).unwrap_or(Num::Iv(0)));
        let stop = stop.map_or(Val::Null, |s| {
            jsonc::map(vec![
                ("why", why()),
                ("pings", count(s, "pings")),
                ("at", int_or_null(stopped)),
            ])
        });
        let result = kw.get("result").filter(|v| util::plain(v).is_some());
        let due = active.map(|w| next.unwrap_or(w + ping));
        let shown = jsonc::map(vec![
            ("active", Val::Bool(active.is_some())),
            ("n", count(kw, "n")),
            ("max", int_or_null(max)),
            ("hours", raw("hours")),
            ("gap_started_at", int_or_null(gap)),
            ("next_due_at", int_or_null(due)),
            ("last_result", result.cloned().unwrap_or(Val::Null)),
            ("stop", stop),
            ("pending", Val::Bool(pending)),
            ("off", if off { why() } else { Val::Null }),
        ]);
        set(&mut r, "keep_warm", shown);
        r
    }
}
