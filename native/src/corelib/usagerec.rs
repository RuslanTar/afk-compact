//! usagerec: the shared usage record (plugin/helper/lib/usagerec.pm, whose header has the rules):
//! `<state>/usage.v1.json`, the latest reading each session on this machine saw, per window kind and
//! source. Two writers at once: the last one wins, and the lost entry comes back at that
//! session's next write.

use super::cachestate::{self, decimal, float, ms, read_object, says, whole};
use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::timefmt;
use std::cmp::Ordering;
use std::collections::HashSet;

/// $FRESH_S: how long an entry with no reset time counts after it was last read or seen.
const FRESH_S: f64 = 600.0;
/// $SAME_RESET_S: resets this close are of one window.
pub(super) const SAME_RESET_S: f64 = 60.0;
/// %AHEAD_S and $AHEAD_SLACK_S: how far ahead a plan window's reset may be.
const AHEAD_S: &[(&str, f64)] = &[("five_hour", 5.0 * 3600.0), ("seven_day", 7.0 * 86400.0)];
const AHEAD_SLACK_S: f64 = 600.0;
const MAX_ENTRIES: usize = 64;
const MAX_BYTES: usize = 65536;
/// $SAME_S: an unchanged statusline entry's `seen` moves only this much later.
const SAME_S: f64 = 60.0;

/// One entry. `kind` and `sid8` keep the value they came as (a number stays one).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub(super) kind: Val,
    pub(super) pct: Num,
    resets_at: Option<Num>,
    at: Num,
    pub(super) statusline: bool,
    pub(super) sid8: Val,
    seen: Option<Num>,
}

/// Two resets as Perl's `<=>` has them: whole numbers by their exact values, and as floats when
/// one is a float. So a float can equal two whole numbers that differ: this is no total order.
fn by_reset(a: Num, b: Num) -> Ordering {
    match (exact(a), exact(b)) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => float(a).total_cmp(&float(b)),
    }
}

fn exact(n: Num) -> Option<i128> {
    match n {
        Num::Iv(i) => Some(i.into()),
        Num::Uv(u) => Some(u.into()),
        Num::Nv(_) => None,
    }
}

/// Whether a reset is of a later window than the one whose earliest reset is `first`. Two that
/// never come (Inf - Inf is no number) are of one window, as Perl's `>` is false there.
fn far(reset: Num, first: Num) -> bool {
    match (exact(reset), exact(first)) {
        (Some(r), Some(f)) => r - f > SAME_RESET_S as i128,
        _ => float(reset) - float(first) > SAME_RESET_S,
    }
}

fn text(v: &Val) -> Vec<u8> {
    util::plain(v).map_or(Vec::new(), |p| p.b)
}

impl Entry {
    pub(super) fn at(&self) -> f64 {
        float(self.at)
    }

    fn pct(&self) -> f64 {
        float(self.pct)
    }

    pub(super) fn resets(&self) -> Option<f64> {
        self.resets_at.map(float)
    }

    /// usagerec::_last: when it was last read or seen.
    fn last(&self) -> f64 {
        self.seen.map_or(self.at(), float)
    }

    fn src(&self) -> &'static str {
        if self.statusline {
            "statusline"
        } else {
            "plugin"
        }
    }

    /// The session and the kind.
    pub(super) fn window(&self) -> (Vec<u8>, Vec<u8>) {
        (text(&self.sid8), text(&self.kind))
    }

    /// usagerec::_key: `sid8`, `src` and `kind`, joined by NUL.
    fn key(&self) -> Vec<u8> {
        let (sid8, kind) = self.window();
        util::join(&[&sid8, b"\0", self.src().as_bytes(), b"\0", &kind])
    }

    fn val(&self) -> Val {
        let mut kv = vec![
            ("kind", self.kind.clone()),
            ("pct", Val::Num(self.pct)),
            ("resets_at", self.resets_at.map_or(Val::Null, Val::Num)),
            ("at", Val::Num(self.at)),
            ("src", jsonc::s(self.src())),
            ("sid8", self.sid8.clone()),
        ];
        kv.extend(self.seen.map(|s| ("seen", Val::Num(s))));
        jsonc::map(kv)
    }
}

/// The entries as a JSON list.
pub fn list(l: &[Entry]) -> Val {
    Val::Arr(l.iter().map(Entry::val).collect())
}

/// usagerec::schema.
pub fn schema(ctx: &Ctx) -> PStr {
    util::cat(&[&ctx.brand, &PStr::ascii("-usage/v1")])
}

/// usagerec::sid8: the first 8 characters of a session id, None for none.
pub fn sid8(sid: Option<&[u8]>) -> Option<Val> {
    let s = sid.filter(|s| cachestate::sid_ok(s))?;
    Some(Val::Str(PStr::bytes(&s[..s.len().min(8)])))
}

/// usagerec::file.
fn file(ctx: &Ctx) -> Option<Vec<u8>> {
    Some(util::join(&[&cachestate::base(ctx)?, b"/usage.v1.json"]))
}

/// usagerec::_num.
fn num(v: Option<&Val>) -> Option<Num> {
    decimal(v?, true)
}

/// An entry's `at`: a time after 0.
fn read_at(v: Option<&Val>) -> Option<f64> {
    num(v).map(float).filter(|a| *a > 0.0)
}

/// usagerec::_entry: a clean entry; None when a field is out of form. A reset further ahead of
/// `now` than the window is long reads as none.
fn entry(e: &Val, now: f64) -> Option<Entry> {
    if !util::is_hash(e) {
        return None;
    }
    clean(|k| e.get(k), read_at(e.get("at")), now)
}

/// The session's own readings (cmd/usage.pl), their one time and session read once and shared: an
/// input within its size limit can name many windows and a long `at`.
pub fn own(windows: &[Val], at: Option<&Val>, sid8: &Val, now: f64) -> Vec<Entry> {
    let at = read_at(at);
    let src = jsonc::s("plugin");
    let one = |w: &Val| {
        let field = |k: &str| match k {
            "src" => Some(&src),
            "sid8" => Some(sid8),
            "seen" => None,
            k => w.get(k),
        };
        clean(field, at, now)
    };
    let windows = windows.iter().filter(|w| util::is_hash(w));
    windows.filter_map(one).collect()
}

/// usagerec::from_statusline: the rate_limits of a status line's JSON, of its session, shown `now`
/// (`note` keeps an unchanged one's first time).
pub fn from_statusline(input: &Val, now: f64) -> Vec<Entry> {
    let sid = input.get("session_id").and_then(util::plain);
    let Some(sid8) = sid8(sid.as_ref().map(|s| s.b.as_slice())) else {
        return Vec::new();
    };
    let Some(Val::Map(limits)) = input.get("rate_limits") else {
        return Vec::new();
    };
    let mut limits: Vec<&(PStr, Val)> = limits.iter().filter(|(_, w)| util::is_hash(w)).collect();
    limits.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
    let src = jsonc::s("statusline");
    let one = |(kind, w): &(PStr, Val)| {
        let kind = Val::Str(kind.clone());
        let field = |k: &str| match k {
            "kind" => Some(&kind),
            "pct" => w.get("used_percentage"),
            "resets_at" => w.get("resets_at"),
            "src" => Some(&src),
            "sid8" => Some(&sid8),
            _ => None,
        };
        clean(field, Some(now).filter(|n| *n > 0.0), now)
    };
    limits.into_iter().filter_map(one).collect()
}

/// `entry` of the fields `get` gives, but for `at`.
fn clean<'a>(get: impl Fn(&str) -> Option<&'a Val>, at: Option<f64>, now: f64) -> Option<Entry> {
    let read = at?;
    let word = |key: &str, max: usize, ok: &dyn Fn(u8) -> bool| {
        let v = get(key)?;
        let b = util::plain(v)?.b;
        ((1..=max).contains(&b.len()) && b.iter().all(|&c| ok(c))).then(|| v.clone())
    };
    let small = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_';
    let id = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-');
    let kind = word("kind", 40, &small)?;
    let statusline = match util::plain(get("src")?)?.b.as_slice() {
        b"plugin" => false,
        b"statusline" => true,
        _ => return None,
    };
    let sid8 = word("sid8", 8, &id)?;
    let pct = num(get("pct")).filter(|p| (0.0..=1000.0).contains(&float(*p)))?;
    let name = text(&kind);
    let ahead = AHEAD_S.iter().find(|(k, _)| k.as_bytes() == name);
    let resets_at = num(get("resets_at"))
        .filter(|r| ahead.is_none_or(|(_, a)| float(*r) - now <= a + AHEAD_SLACK_S))
        .filter(|r| float(*r) > 0.0)
        .map(whole);
    let seen = num(get("seen")).map(float).filter(|s| *s > read).map(ms);
    Some(Entry {
        kind,
        pct,
        resets_at,
        at: ms(read),
        statusline,
        sid8,
        seen,
    })
}

/// The entries of a list that are in form.
pub fn entries(l: &[Val], now: f64) -> Vec<Entry> {
    l.iter().filter_map(|e| entry(e, now)).collect()
}

/// usagerec::read_all: the entries as kept; none for a record that is missing, unreadable, too large
/// or another schema's.
pub fn read_all(ctx: &Ctx, now: f64) -> Vec<Entry> {
    let Some(j) = file(ctx).and_then(|f| read_object(&f, MAX_BYTES)) else {
        return Vec::new();
    };
    match j.get("readings") {
        Some(Val::Arr(l)) if says(&j, "schema", &schema(ctx)) => entries(l, now),
        _ => Vec::new(),
    }
}

/// usagerec::kept: the entries that still count at `now`.
pub fn kept(all: Vec<Entry>, now: f64) -> Vec<Entry> {
    let counts = |e: &Entry| match e.resets() {
        Some(r) => r > now,
        None => now - e.last() <= FRESH_S,
    };
    all.into_iter().filter(counts).collect()
}

/// usagerec::_latest: the latest of one window's entries: the dated one read last (at the same time
/// the larger share), unless one of unknown time (a clock that stepped back) has a larger share.
pub(super) fn latest<'a>(now: f64, es: &[&'a Entry]) -> Option<&'a Entry> {
    let time = |e: &Entry| (e.at() - now <= SAME_RESET_S).then(|| e.at().min(now));
    let (mut dated, mut undated): (Option<&Entry>, Option<&Entry>) = (None, None);
    for &e in es {
        let Some(x) = time(e) else {
            if undated.is_none_or(|u| e.pct() > u.pct()) {
                undated = Some(e);
            }
            continue;
        };
        let later = dated.is_none_or(|d| {
            let y = time(d).unwrap_or(0.0);
            x > y || (x == y && e.pct() > d.pct())
        });
        if later {
            dated = Some(e);
        }
    }
    match (undated, dated) {
        (Some(u), Some(d)) if u.pct() <= d.pct() => Some(d),
        (Some(u), _) => Some(u),
        (None, d) => d,
    }
}

/// usagerec::_deciding: per window the session and kind whose reading is the latest at `now`.
fn deciding(all: &[Entry], now: f64) -> HashSet<(Vec<u8>, Vec<u8>)> {
    let dated = dated(all);
    // each put after the last one that is no later: `sort_by` may panic without a total order
    let mut es: Vec<(Vec<u8>, Num, &Entry)> = Vec::new();
    for e in &dated {
        let Some(reset) = e.resets_at else { continue };
        let kind = text(&e.kind);
        let later =
            |o: &(Vec<u8>, Num, &Entry)| o.0.cmp(&kind).then_with(|| by_reset(o.1, reset)).is_gt();
        let at = es.iter().rposition(|o| !later(o)).map_or(0, |n| n + 1);
        es.insert(at, (kind, reset, e));
    }
    // a window: one kind, no reset far from its earliest
    let mut windows: Vec<Vec<&(Vec<u8>, Num, &Entry)>> = Vec::new();
    for e in &es {
        match windows.last_mut() {
            Some(w) if w[0].0 == e.0 && !far(e.1, w[0].1) => w.push(e),
            _ => windows.push(vec![e]),
        }
    }
    let of = |w: &Vec<&(Vec<u8>, Num, &Entry)>| {
        let own: Vec<&Entry> = w.iter().map(|e| e.2).collect();
        latest(now, &own).map(Entry::window)
    };
    windows.iter().filter_map(of).collect()
}

/// usagerec::note: the entries kept after the merge, written when anything changed; also with no
/// new one, as those that no longer count go.
pub fn note(ctx: &Ctx, new: Vec<Entry>, now: f64) -> Vec<Entry> {
    let all = read_all(ctx, now);
    let count = all.len();
    let mut at: Vec<(Vec<u8>, Entry)> = Vec::new();
    let put = |at: &mut Vec<(Vec<u8>, Entry)>, e: Entry| {
        let key = e.key();
        match at.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = e,
            None => at.push((key, e)),
        }
    };
    for e in all {
        put(&mut at, e);
    }
    let mut changed = false;
    for e in new {
        if e.at() > now + 300.0 {
            continue;
        }
        let key = e.key();
        let old = at.iter().find(|(k, _)| *k == key).map(|(_, o)| o.clone());
        if old.as_ref().is_some_and(|o| o.last() >= e.at()) {
            continue;
        }
        let reset = |e: &Entry| e.resets_at.unwrap_or(Num::Iv(0));
        let same =
            |o: &Entry| e.statusline && o.pct() == e.pct() && by_reset(reset(o), reset(&e)).is_eq();
        match old {
            Some(o) if same(&o) => {
                if e.at() - o.last() < SAME_S {
                    continue;
                }
                let seen = Some(e.at);
                put(&mut at, Entry { seen, ..o });
            }
            _ => put(&mut at, e),
        }
        changed = true;
    }
    let mut keep = kept(at.into_iter().map(|(_, e)| e).collect(), now);
    // a session's entries together, the sessions last read or seen first
    let newest = |sid8: &[u8]| {
        let own = keep.iter().filter(|e| text(&e.sid8) == sid8);
        own.map(Entry::last).fold(f64::NEG_INFINITY, f64::max)
    };
    let mut order: Vec<(f64, Vec<u8>, Entry)> = keep
        .iter()
        .map(|e| (newest(&text(&e.sid8)), text(&e.sid8), e.clone()))
        .collect();
    order.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| b.2.last().total_cmp(&a.2.last()))
            .then_with(|| a.2.key().cmp(&b.2.key()))
    });
    keep = order.into_iter().map(|(_, _, e)| e).collect();
    if keep.len() > MAX_ENTRIES {
        let dec = deciding(&keep, now);
        let own = keep.iter().filter(|e| dec.contains(&e.window())).count();
        let mut room = MAX_ENTRIES.saturating_sub(own);
        keep.retain(|e| {
            if dec.contains(&e.window()) {
                return true;
            }
            let fits = room > 0;
            room = room.saturating_sub(1);
            fits
        });
        keep.truncate(MAX_ENTRIES);
    }
    if (changed || keep.len() != count)
        && let Some(f) = file(ctx)
    {
        let mut line = jsonc::encode_bytes(&jsonc::map(vec![
            ("schema", Val::Str(schema(ctx))),
            ("updated_at", Val::Num(ms(now))),
            ("readings", list(&keep)),
        ]));
        line.push(b'\n');
        cachestate::put(&f, &line, 0o600);
    }
    keep
}

/// usagerec::dated: the entries as readings: a `statusline` one dated no later than its session's
/// `plugin` entry of the same kind, and left out with none.
pub(super) fn dated(all: &[Entry]) -> Vec<Entry> {
    all.iter()
        .filter_map(|e| {
            if !e.statusline {
                return Some(e.clone());
            }
            let w = e.window();
            let own = all.iter().filter(|p| !p.statusline && p.window() == w);
            let cap = own.max_by(|a, b| a.at().total_cmp(&b.at()))?.at;
            let at = if e.at() < float(cap) { e.at } else { cap };
            Some(Entry { at, ..e.clone() })
        })
        .collect()
}

/// What `usage` prints: the schema, `now` and the readings that count, one JSON line.
pub fn report(ctx: &Ctx, readings: &[Entry], now: f64) -> Vec<u8> {
    let mut line = jsonc::encode_bytes(&jsonc::map(vec![
        ("schema", Val::Str(schema(ctx))),
        ("now", Val::Num(whole(Num::Nv(now)))),
        ("readings", list(readings)),
    ]));
    line.push(b'\n');
    line
}

/// The readings that count, nothing added.
pub fn current(ctx: &Ctx, now: f64) -> Vec<Entry> {
    kept(read_all(ctx, timefmt::now()), now)
}
