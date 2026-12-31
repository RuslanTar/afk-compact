//! watchexport/keep_warm: the keep-warm statistics (plugin/helper/lib/watch/report.pm `keep_warm`): one
//! gap per idle gap that was kept warm or refused, its pings by result, why it ended, and what the next
//! main request found in the cache. `report` counts the rows it exports, `watch report` the logged ones.

use super::transform::{num, object};
use crate::corelib::util;
use crate::jsonc::{self, Num, Val, map};
use crate::watch::io;
use std::collections::BTreeMap;

/// $KW_GAP_MAX: the gaps listed, the newest.
const GAP_MAX: usize = 1000;

type Counts = BTreeMap<Vec<u8>, i64>;

struct Next {
    result: &'static str,
    miss_reason: Vec<u8>,
    numbers: Vec<(&'static str, Num)>,
}

struct Gap {
    refused: bool,
    /// None: open, no stop was seen.
    why: Option<Vec<u8>>,
    start: f64,
    end: f64,
    sent: i64,
    results: Counts,
    gap_s: Option<Num>,
    handover: bool,
    next: Option<Next>,
    versions: [Val; 2],
}

impl Gap {
    fn new(r: &Val, t: f64, refused: bool) -> Gap {
        let at = |k: &str| r.get(k).cloned().unwrap_or(Val::Null);
        Gap {
            refused,
            why: None,
            start: t,
            end: t,
            sent: 0,
            results: Counts::new(),
            gap_s: None,
            handover: false,
            next: None,
            versions: [at("plugin_version"), at("cc_version")],
        }
    }

    fn result(&self, k: &str) -> i64 {
        self.results.get(k.as_bytes()).copied().unwrap_or(0)
    }
}

/// A row's time: `_t` (watch report has read it), else its `ts`, else 0.
fn time(r: &Val, key: &str) -> Option<f64> {
    io::parse_iso(&io::text_at(r, key)?)
}

fn row_time(r: &Val) -> f64 {
    match r.get("_t") {
        None | Some(Val::Null) => time(r, "ts").unwrap_or(0.0),
        Some(t) => io::number(t),
    }
}

/// A class word of at most 40 characters, else `other`.
fn word(r: &Val, key: &str) -> Vec<u8> {
    let ok = |b: &Vec<u8>| {
        let more = |c: &u8| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b':' | b'-')
        };
        (1..=40).contains(&b.len()) && b[0].is_ascii_lowercase() && b.iter().all(more)
    };
    let w = io::text_at(r, key).filter(ok);
    w.unwrap_or_else(|| b"other".to_vec())
}

/// `\A-?[0-9]+(?:\.[0-9]+)?\z` as a number.
fn plain_number(r: &Val, key: &str) -> Option<Num> {
    let v = r.get(key)?;
    let t = util::plain(v)?.b;
    let digits = |d: &[u8]| !d.is_empty() && d.iter().all(u8::is_ascii_digit);
    let own = t.strip_prefix(b"-").unwrap_or(&t);
    let mut parts = own.splitn(2, |c| *c == b'.');
    let whole = parts.next().is_some_and(digits);
    if !whole || !parts.next().is_none_or(digits) {
        return None;
    }
    // a form the export's own reading refuses (a leading zero, more digits) is still a number
    num(v).or_else(|| Some(jsonc::perl_num_from_literal(&String::from_utf8_lossy(&t))))
}

fn truthy(r: &Val, key: &str) -> bool {
    util::truthy(r.get(key))
}

/// One session's gaps in time order.
fn gaps_of(rows: &[&Val]) -> Vec<Gap> {
    let mut rows: Vec<(f64, &Val)> = rows.iter().map(|r| (row_time(r), *r)).collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut gaps: Vec<Gap> = Vec::new();
    let mut after: Vec<(f64, &Val)> = Vec::new();
    let mut cur: Option<Gap> = None;
    for (t, r) in rows {
        match io::word_at(r, "ev").as_slice() {
            b"keep_warm_start" => {
                gaps.extend(cur.take());
                cur = Some(Gap::new(r, t, false));
            }
            ev @ (b"keep_warm_send" | b"keep_warm_ping" | b"keep_warm_wait") => {
                let Some(g) = cur.as_mut() else { continue };
                g.end = t;
                if ev == b"keep_warm_send" {
                    g.sent += 1;
                } else if ev == b"keep_warm_ping" {
                    *g.results.entry(word(r, "result")).or_default() += 1;
                }
            }
            b"keep_warm_stop" => {
                let pings = plain_number(r, "pings").map(Val::Num);
                let refused = truthy(r, "refused")
                    || cur.is_none()
                        && io::word_at(r, "why") == b"no-idle-path"
                        && !util::truthy(pings.as_ref());
                if refused {
                    gaps.extend(cur.take());
                }
                // any other stop with no start row: a warmed gap whose start was before the window
                let mut g = cur.take().unwrap_or_else(|| Gap::new(r, t, refused));
                g.why = Some(word(r, "why"));
                g.end = t;
                g.gap_s = plain_number(r, "gap_s");
                g.handover = truthy(r, "handover");
                gaps.push(g);
            }
            b"cache_after_gap" => after.push((time(r, "resp_ts").unwrap_or(t), r)),
            _ => {}
        }
    }
    gaps.extend(cur);
    after.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut j = 0;
    for i in 0..gaps.len() {
        let until = gaps.get(i + 1).map(|g| g.start);
        let g = &mut gaps[i];
        if !g.refused && g.why.is_none() {
            continue;
        }
        while after.get(j).is_some_and(|a| a.0 <= g.end) {
            j += 1;
        }
        let Some((_, a)) = after
            .get(j)
            .filter(|a| until.is_none_or(|until| a.0 < until))
        else {
            continue;
        };
        j += 1;
        let result = word(a, "result");
        let known = ["hit", "miss", "none"]
            .into_iter()
            .find(|k| k.as_bytes() == result);
        let keys = [
            "gap_s",
            "cache_read",
            "cache_creation",
            "input",
            "missed_tokens",
        ];
        g.next = Some(Next {
            result: known.unwrap_or("other"),
            miss_reason: word(a, "miss_reason"),
            numbers: keys
                .into_iter()
                .filter_map(|k| Some((k, plain_number(a, k)?)))
                .collect(),
        });
    }
    gaps
}

fn n(n: i64) -> Val {
    Val::Num(Num::Iv(n))
}

fn counts(c: Counts) -> Val {
    object(c.into_iter().map(|(k, v)| (k, n(v))))
}

fn shown(g: Gap) -> Val {
    let next = g.next.map(|x| {
        let mut kv = vec![
            ("result", jsonc::s(x.result)),
            ("miss_reason", io::bstr(&x.miss_reason)),
        ];
        kv.extend(x.numbers.into_iter().map(|(k, v)| (k, Val::Num(v))));
        map(kv)
    });
    let count = |k: &str| {
        let own = g.results.get(k.as_bytes());
        n(own.copied().unwrap_or(0))
    };
    let (hit, late, missed) = (count("warm"), count("late"), count("fork-miss"));
    let [plugin, cc] = g.versions;
    map(vec![
        (
            "outcome",
            jsonc::s(if g.refused { "refused" } else { "warmed" }),
        ),
        ("why", g.why.map_or(Val::Null, |w| io::bstr(&w))),
        ("pings", n(g.results.values().sum())),
        ("hit", hit),
        ("late", late),
        ("missed", missed),
        ("gap_s", g.gap_s.map_or(Val::Null, Val::Num)),
        ("handover", Val::Bool(g.handover)),
        ("next", next.unwrap_or(Val::Null)),
        ("plugin_version", plugin),
        ("cc_version", cc),
    ])
}

/// keep_warm: the statistics over the sessions' rows, each session's in the order they were read.
pub fn keep_warm(sessions: &BTreeMap<Vec<u8>, Vec<&Val>>) -> Val {
    let mut all: Vec<Gap> = sessions.values().flat_map(|r| gaps_of(r)).collect();
    all.sort_by(|a, b| a.start.total_cmp(&b.start).then(a.end.total_cmp(&b.end)));
    let (mut refused, mut open, mut handovers, mut sent) = (0, 0, 0, 0);
    let [mut hit, mut missed, mut late, mut failed] = [0i64; 4];
    let mut next = [
        ("hit", 0),
        ("miss", 0),
        ("none", 0),
        ("other", 0),
        ("not_seen", 0),
    ];
    let mut by = [(); 4].map(|()| Counts::new());
    let [refused_by, stops_by, ping_results, miss_reasons] = &mut by;
    for g in &all {
        let pings: i64 = g.results.values().sum();
        sent += g.sent.max(pings);
        for (k, v) in &g.results {
            *ping_results.entry(k.clone()).or_default() += v;
        }
        let known = [g.result("warm"), g.result("fork-miss"), g.result("late")];
        hit += known[0];
        missed += known[1];
        late += known[2];
        failed += pings - known.iter().sum::<i64>();
        refused += i64::from(g.refused);
        match &g.why {
            Some(w) if g.refused => *refused_by.entry(w.clone()).or_default() += 1,
            Some(w) => *stops_by.entry(w.clone()).or_default() += 1,
            None => open += 1,
        }
        handovers += i64::from(g.handover);
        let seen = g.next.as_ref().map_or("not_seen", |x| x.result);
        if let Some(slot) = next.iter_mut().find(|(k, _)| *k == seen) {
            slot.1 += 1;
        }
        if let Some(x) = &g.next {
            *miss_reasons.entry(x.miss_reason.clone()).or_default() += 1;
        }
    }
    let armed = all.len() as i64;
    let over = all.len().saturating_sub(GAP_MAX);
    let list = all.into_iter().skip(over).map(shown).collect();
    let [refused_by, stops_by, ping_results, miss_reasons] = by;
    map(vec![
        ("v", n(1)),
        (
            "gaps",
            map(vec![
                ("armed", n(armed)),
                ("warmed", n(armed - refused)),
                ("refused", n(refused)),
                ("open", n(open)),
            ]),
        ),
        ("refused_by", counts(refused_by)),
        ("stops_by", counts(stops_by)),
        (
            "pings",
            map(vec![
                ("sent", n(sent)),
                ("hit", n(hit)),
                ("missed", n(missed)),
                ("late", n(late)),
                ("failed", n(failed)),
            ]),
        ),
        ("ping_results", counts(ping_results)),
        ("handovers", n(handovers)),
        (
            "next_request",
            map(next.iter().map(|(k, v)| (*k, n(*v))).collect()),
        ),
        ("miss_reasons", counts(miss_reasons)),
        ("gap_list", Val::Arr(list)),
        ("gap_list_truncated", Val::Bool(over > 0)),
    ])
}
