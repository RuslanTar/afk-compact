//! `status`: the last usage readings from the shared record (cmd/status.pl `usage_lines`, whose comment has
//! the rules).

use super::{Piece, glue, joined, text_of};
use crate::corelib::cachestate::float;
use crate::corelib::rc::RunCtx;
use crate::corelib::usagerec::{self, Entry, SAME_RESET_S, dated, latest};
use crate::jsonc::PStr;
use crate::timefmt;
use std::collections::BTreeMap;

/// $USAGE_PEERS_SHOWN.
const PEERS_SHOWN: usize = 6;

/// A window: its first reset (None: no reset time) and its readings.
type Window<'a> = (Option<f64>, Vec<&'a Entry>);

fn windows<'a>(mut l: Vec<&'a Entry>) -> Vec<Vec<&'a Entry>> {
    l.sort_by(|a, b| {
        let reset = |e: &Entry| e.resets().unwrap_or(0.0);
        text_of(&a.kind)
            .b
            .cmp(&text_of(&b.kind).b)
            .then_with(|| reset(a).total_cmp(&reset(b)))
            .then_with(|| text_of(&a.sid8).b.cmp(&text_of(&b.sid8).b))
    });
    let mut out: Vec<Window> = Vec::new();
    for e in l {
        let same_kind = |w: &Window| text_of(&w.1[0].kind).b == text_of(&e.kind).b;
        let found = match e.resets() {
            Some(r) => out
                .last_mut()
                .filter(|w| same_kind(w) && w.0.is_some_and(|first| r - first <= 60.0)),
            None => out
                .iter_mut()
                .find(|w| w.0.is_none() && w.1[0].window() == e.window()),
        };
        match found {
            Some(w) => w.1.push(e),
            None => out.push((e.resets(), vec![e])),
        }
    }
    out.into_iter().map(|(_, l)| l).collect()
}

fn ago(s: f64) -> String {
    let x = if s < 0.0 { 0 } else { s as i64 };
    match x {
        0..60 => format!("{x}s"),
        60..3600 => format!("{}m", x / 60),
        3600..172_800 => format!("{}h", x / 3600),
        _ => format!("{}d", x / 86400),
    }
}

/// cmd/status.pl `usage_lines`: one line.
pub fn usage_line(rc: &RunCtx, sid: Option<&[u8]>) -> PStr {
    let now = timefmt::now();
    let own = usagerec::sid8(sid).map(|v| text_of(&v).b);
    let all = dated(&usagerec::read_all(&rc.ctx, now));
    let counts = |e: &Entry| match e.resets() {
        Some(r) => r > now,
        None => (now - e.at()).abs() <= 600.0,
    };
    let is_own = |e: &Entry| own.as_ref().is_some_and(|s| *s == text_of(&e.sid8).b);
    let mut mine: BTreeMap<Vec<u8>, &Entry> = BTreeMap::new();
    let mut peers: Vec<&Entry> = Vec::new();
    for e in &all {
        if is_own(e) {
            let kind = text_of(&e.kind).b;
            let newer = mine
                .get(&kind)
                .is_none_or(|o| e.at() > o.at() || (e.at() == o.at() && !e.statusline));
            if newer {
                mine.insert(kind, e);
            }
        } else if counts(e) {
            peers.push(e);
        }
    }
    // one with no reset time is left out where its session has one of the kind with it
    let timed: Vec<_> = peers
        .iter()
        .filter(|e| e.resets().is_some())
        .map(|e| e.window())
        .collect();
    peers.retain(|e| e.resets().is_some() || !timed.contains(&e.window()));
    let win: Vec<&Entry> = windows(peers.clone())
        .iter()
        .filter_map(|w| latest(now, w))
        .collect();
    // an own reading whose window's latest is another session's
    let mut over: BTreeMap<Vec<u8>, &Entry> = BTreeMap::new();
    let mut both = peers;
    both.extend(mine.values().filter(|e| e.resets().is_some() && counts(e)));
    for g in windows(both) {
        let Some(o) = g.iter().copied().find(|e| is_own(e)) else {
            continue;
        };
        let mut l = vec![o];
        l.extend(g.iter().copied().filter(|e| !std::ptr::eq(*e, o)));
        if let Some(best) = latest(now, &l).filter(|b| !std::ptr::eq(*b, o)) {
            over.insert(text_of(&o.kind).b, best);
        }
    }
    let when = |e: &Entry| {
        if e.at() - now > SAME_RESET_S {
            "time unknown".to_string()
        } else {
            format!("{} ago", ago(now - e.at()))
        }
    };
    let reset = |e: &Entry| match e.resets() {
        None if counts(e) => "no reset time".to_string(),
        None => "no reset time: not counted after 10 min".to_string(),
        Some(r) if r > now => format!("resets in {}", ago(r - now)),
        Some(_) => "reset passed: not counted".to_string(),
    };
    let pct = |e: &Entry| (float(e.pct) as i64).to_string();
    let own_line = |(kind, e): (&Vec<u8>, &&Entry)| {
        let later = over.get(kind).map_or(String::new(), |o| {
            format!(
                "; decided by another session's later {}%, {}",
                pct(o),
                when(o)
            )
        });
        let src = if e.statusline {
            "status line"
        } else {
            "plugin"
        };
        glue(&[
            &text_of(&e.kind),
            &format!(" {}% ({src}, {}, {}{later})", pct(e), when(e), reset(e)),
        ])
    };
    let w: Vec<PStr> = mine.iter().map(own_line).collect();
    let mut line = if !w.is_empty() {
        glue(&[&"usage: ", &joined(" · ", &w)])
    } else if own.is_some() {
        "usage: no reading of this session".piece()
    } else {
        "usage: unknown (no session id)".piece()
    };
    if !win.is_empty() {
        let one = |e: &&Entry| {
            glue(&[
                &text_of(&e.kind),
                &format!(" {}% ({}, {})", pct(e), when(e), reset(e)),
            ])
        };
        let mut p: Vec<PStr> = win.iter().take(PEERS_SHOWN).map(one).collect();
        if win.len() > PEERS_SHOWN {
            p.push(format!("+{} more", win.len() - PEERS_SHOWN).piece());
        }
        line = glue(&[
            &line,
            &"; other sessions on this machine: ",
            &joined(" · ", &p),
        ]);
    }
    line
}
