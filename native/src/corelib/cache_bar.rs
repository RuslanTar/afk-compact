//! cache_bar: cachestate.pm's renderer over the object of cache_report.rs: the plain line, or the
//! status-line meter (`cache --bar`). Pure: no file, no clock. Its text may change between versions;
//! `--json` is the machine contract.

use super::cache_report::{Ttl, label};
use super::cachestate::{float, number};
use super::util;
use crate::jsonc::{PStr, Val, fmt_num, fmt_nv};

/// $CELLS.
const CELLS: i64 = 12;

/// How the meter is shown.
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
    /// `#`, `-`, `kw` and `...`.
    pub ascii: bool,
    /// One SGR colour, reset after the segment.
    pub color: bool,
    /// `c <suffix>`, without cells.
    pub short: bool,
    /// The time left, not the age.
    pub left: bool,
}

fn num(r: &Val, k: &str) -> Option<f64> {
    number(r.get(k)).map(float)
}

fn is(r: &Val, k: &str, w: &str) -> bool {
    r.get(k)
        .and_then(util::plain)
        .is_some_and(|t| util::is(&t, w))
}

/// `$r->{k}` as a text.
fn text(r: &Val, k: &str) -> PStr {
    let t = r.get(k).and_then(util::scalar);
    t.unwrap_or_else(|| PStr::ascii(""))
}

/// `int($s / $by)` as a text.
fn per(s: f64, by: f64) -> String {
    fmt_nv((s / by).trunc())
}

fn hours_minutes(h: f64, m: f64) -> String {
    format!("{}h{:02}m", h.trunc() as i64, m.trunc() as i64)
}

/// cachestate::_dur: `14m`, `1h02m`, `3d`.
fn dur(s: f64) -> String {
    let s = s.max(0.0);
    if s >= 86400.0 {
        format!("{}d", per(s, 86400.0))
    } else if s >= 3600.0 {
        hours_minutes(s / 3600.0, (s.trunc() % 3600.0) / 60.0)
    } else {
        format!("{}m", per(s, 60.0))
    }
}

/// cachestate::_span.
fn span(s: f64) -> String {
    let (by, unit) = if s >= 86400.0 {
        (86400.0, 'd')
    } else if s >= 3600.0 {
        (3600.0, 'h')
    } else {
        (60.0, 'm')
    };
    format!("{}{unit}", per(s, by))
}

/// What the meter shows: the cells that are full, the SGR colour, the text after the cells and the one
/// of the short form.
struct Meter {
    fill: i64,
    colour: Option<&'static str>,
    text: String,
    short: String,
}

/// cachestate::bar: the segment, or None when there is nothing to show.
pub fn bar(r: &Val, look: Look) -> Option<PStr> {
    let m = meter(r, look)?;
    let segment = if look.short {
        format!("c {}", m.short)
    } else {
        let (full, empty) = if look.ascii {
            ("#", "-")
        } else {
            ("\u{2588}", "\u{2591}")
        };
        let cells = |c: &str, n: i64| c.repeat(usize::try_from(n).unwrap_or(0));
        let (on, off) = (cells(full, m.fill), cells(empty, CELLS - m.fill));
        format!("{on}{off} {}", m.text)
    };
    Some(PStr::chars(&match m.colour.filter(|_| look.color) {
        Some(c) => format!("\u{1b}[{c}m{segment}\u{1b}[0m"),
        None => segment,
    }))
}

fn meter(r: &Val, look: Look) -> Option<Meter> {
    let state = text(r, "state");
    if state.b.is_empty() || util::is(&state, "unknown") {
        return None;
    }
    let ttl = Ttl::of(r.get("ttl"))?.seconds();
    let kw = r.get("keep_warm").filter(|k| util::is_hash(k));
    let tilde = if is(r, "source", "transcript") {
        "~"
    } else {
        ""
    };
    let now = num(r, "now")?;
    let exp = num(r, "expires_at");
    // the age of the cache that expires then
    let age = |e: f64| format!("{tilde}{}", dur(now - (e - ttl)));
    if util::is(&label(r), "compacted") {
        return Some(Meter {
            fill: 0,
            colour: None,
            text: "compacted".into(),
            short: "cmp".into(),
        });
    }
    if util::is(&state, "cold") {
        return Some(Meter {
            fill: CELLS,
            colour: Some("35"),
            text: match exp {
                _ if is(r, "why", "fork-miss") => "cold miss".into(),
                Some(e) => format!("cold {}", age(e)),
                None => "cold".into(),
            },
            short: "cold".into(),
        });
    }
    let exp = exp?;
    let left = (exp - now).max(0.0);
    let part = ((ttl - left) / ttl).clamp(0.0, 1.0);
    let mut fill = (CELLS as f64 * part) as i64;
    let mut colour = match part {
        p if p >= 0.9 => "31",
        p if p >= 0.5 => "33",
        _ => "34",
    };
    let m = ((left + 59.0) / 60.0).trunc();
    let mut t = match look.left {
        true if m >= 60.0 => format!("{tilde}{} left", hours_minutes(m / 60.0, m % 60.0)),
        true => format!("{tilde}{m}m left"),
        false => age(exp),
    };
    if let Some(k) = kw.filter(|k| util::truthy(k.get("active"))) {
        let n = number(k.get("n"));
        let max = number(k.get("max"));
        colour = "36";
        if let Some(max) = max.map(float).filter(|m| *m > 0.0) {
            fill = (CELLS as f64 * n.map_or(0.0, float).min(max) / max) as i64;
        }
        t = if look.ascii { "kw" } else { "\u{21bb}" }.to_string();
        t.push_str(&n.map_or("0".to_string(), fmt_num));
        if let Some(max) = max {
            t.push_str(&format!("/{}", fmt_num(max)));
        }
        if util::truthy(k.get("pending")) {
            t.push_str(if look.ascii { "..." } else { "\u{2026}" });
        }
    } else if kw.is_some_and(|k| is(k, "off", "near-limit")) {
        t.push_str(" off");
    }
    Some(Meter {
        fill,
        colour: Some(colour),
        text: t.clone(),
        short: t,
    })
}

/// cachestate::line: the one plain line, or None when the state is unknown: `cache 1h warm 42m left
/// ↻3/7`, `cache 1h cold (expired 12m ago)`, `cache compacted`; then ` · ping pending` while a ping is
/// out, and ` · keep-warm off (<why>)` for every reason but no-jobs.
pub fn line(r: &Val) -> Option<PStr> {
    if is(r, "state", "unknown") {
        return None;
    }
    let lit = PStr::chars;
    let kw = r.get("keep_warm").filter(|k| util::is_hash(k));
    let mut tail = lit("");
    if kw.is_some_and(|k| util::truthy(k.get("pending"))) {
        tail = lit(" \u{b7} ping pending");
    }
    let off = kw.and_then(|k| util::plain_at(k, "off"));
    if let Some(off) = off.filter(|o| !util::is(o, "no-jobs")) {
        tail = util::cat(&[&tail, &lit(" \u{b7} keep-warm off ("), &off, &lit(")")]);
    }
    let ttl = match r.get("ttl").and_then(util::scalar) {
        Some(t) => util::cat(&[&lit(" "), &t]),
        None => lit(""),
    };
    let at = |k: &str| num(r, k).unwrap_or(0.0);
    if is(r, "state", "warm") {
        let mut ping = lit("");
        if let Some(k) = kw.filter(|k| util::truthy(k.get("active"))) {
            ping = util::cat(&[&lit(" \u{21bb}"), &text(k, "n")]);
            if let Some(max) = k.get("max").and_then(util::scalar) {
                ping = util::cat(&[&ping, &lit("/"), &max]);
            }
        }
        let left = per(at("seconds_left") + 59.0, 60.0);
        let left = lit(&format!(" warm {left}m left"));
        return Some(util::cat(&[&lit("cache"), &ttl, &left, &ping, &tail]));
    }
    if is(r, "why", "expired") {
        let ago = span(at("now") - at("expires_at"));
        let ago = lit(&format!(" cold (expired {ago} ago)"));
        return Some(util::cat(&[&lit("cache"), &ttl, &ago, &tail]));
    }
    if util::is(&label(r), "compacted") {
        return Some(util::cat(&[&lit("cache compacted"), &tail]));
    }
    let why = if is(r, "why", "fork-miss") {
        lit("keep-warm ping missed")
    } else {
        text(r, "why")
    };
    Some(util::cat(&[&lit("cache cold ("), &why, &lit(")"), &tail]))
}
