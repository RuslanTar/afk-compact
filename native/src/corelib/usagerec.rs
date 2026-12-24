//! usagerec: the shared usage record (plugin/helper/lib/usagerec.pm, whose header has the rules):
//! `<state>/usage.v1.json`, the latest reading each session on this machine saw, per window kind and
//! source. Two writers at once: the last one wins, and the lost entry comes back at that
//! session's next write.
//!
//! Not here: `from_statusline` (`cache --note-usage`).

use super::cachestate::{self, decimal, float, ms, read_object, says, whole};
use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::timefmt;
use std::collections::HashSet;

/// $FRESH_S: how long an entry with no reset time counts after it was last read or seen.
const FRESH_S: f64 = 600.0;
/// $SAME_RESET_S: resets this close are of one window.
const SAME_RESET_S: f64 = 60.0;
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
    kind: Val,
    pct: Num,
    resets_at: Option<Num>,
    at: Num,
    statusline: bool,
    sid8: Val,
    seen: Option<Num>,
}

fn text(v: &Val) -> Vec<u8> {
    util::plain(v).map_or(Vec::new(), |p| p.b)
}

impl Entry {
    fn at(&self) -> f64 {
        float(self.at)
    }

    fn pct(&self) -> f64 {
        float(self.pct)
    }

    fn resets(&self) -> Option<f64> {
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
    fn window(&self) -> (Vec<u8>, Vec<u8>) {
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

/// usagerec::_entry: a clean entry; None when a field is out of form. A reset further ahead of
/// `now` than the window is long reads as none.
fn entry(e: &Val, now: f64) -> Option<Entry> {
    if !util::is_hash(e) {
        return None;
    }
    let word = |key: &str, max: usize, ok: &dyn Fn(u8) -> bool| {
        let v = e.get(key)?;
        let b = util::plain(v)?.b;
        ((1..=max).contains(&b.len()) && b.iter().all(|&c| ok(c))).then(|| v.clone())
    };
    let small = |c: u8| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_';
    let id = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-');
    let kind = word("kind", 40, &small)?;
    let statusline = match util::plain_at(e, "src")?.b.as_slice() {
        b"plugin" => false,
        b"statusline" => true,
        _ => return None,
    };
    let sid8 = word("sid8", 8, &id)?;
    let num = |key: &str| e.get(key).and_then(|v| decimal(v, true));
    let pct = num("pct").filter(|p| (0.0..=1000.0).contains(&float(*p)))?;
    let read = num("at").filter(|a| float(*a) > 0.0).map(float)?;
    let name = text(&kind);
    let ahead = AHEAD_S.iter().find(|(k, _)| k.as_bytes() == name);
    let resets_at = num("resets_at")
        .filter(|r| ahead.is_none_or(|(_, a)| float(*r) - now <= a + AHEAD_SLACK_S))
        .filter(|r| float(*r) > 0.0)
        .map(whole);
    let seen = num("seen").map(float).filter(|s| *s > read).map(ms);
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

/// usagerec::read_all: the entries as kept; none for a record that is missing, unreadable, too large
/// or another schema's.
pub fn read_all(ctx: &Ctx, now: f64) -> Vec<Entry> {
    let Some(j) = file(ctx).and_then(|f| read_object(&f, MAX_BYTES)) else {
        return Vec::new();
    };
    match j.get("readings") {
        Some(Val::Arr(l)) if says(&j, "schema", &schema(ctx)) => {
            l.iter().filter_map(|e| entry(e, now)).collect()
        }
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
fn latest<'a>(now: f64, es: &[&'a Entry]) -> Option<&'a Entry> {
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
    let mut es: Vec<(Vec<u8>, f64, &Entry)> = dated
        .iter()
        .filter_map(|e| Some((text(&e.kind), e.resets()?, e)))
        .collect();
    es.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    // a window: one kind, no reset further from its earliest. Two that never come (Inf - Inf is no
    // number) are of one window, as Perl's `>` is false there.
    let far = |reset: f64, first: f64| reset - first > SAME_RESET_S;
    let mut windows: Vec<Vec<&(Vec<u8>, f64, &Entry)>> = Vec::new();
    for e in &es {
        match windows.last_mut() {
            Some(w) if w[0].0 == e.0 && !far(e.1, w[0].1) => w.push(e),
            _ => windows.push(vec![e]),
        }
    }
    let of = |w: &Vec<&(Vec<u8>, f64, &Entry)>| {
        let own: Vec<&Entry> = w.iter().map(|e| e.2).collect();
        latest(now, &own).map(Entry::window)
    };
    windows.iter().filter_map(of).collect()
}

/// usagerec::note: the entries kept after the merge, written when anything changed.
pub fn note(ctx: &Ctx, new: &[Val], now: f64) -> Vec<Entry> {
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
    for e in new.iter().filter_map(|e| entry(e, now)) {
        if e.at() > now + 300.0 {
            continue;
        }
        let key = e.key();
        let old = at.iter().find(|(k, _)| *k == key).map(|(_, o)| o.clone());
        if old.as_ref().is_some_and(|o| o.last() >= e.at()) {
            continue;
        }
        let same = |o: &Entry| {
            e.statusline
                && o.pct() == e.pct()
                && o.resets().unwrap_or(0.0) == e.resets().unwrap_or(0.0)
        };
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
fn dated(all: &[Entry]) -> Vec<Entry> {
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
