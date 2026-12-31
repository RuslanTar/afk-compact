//! `status`: the thresholds, the smallest window that keeps plugin compactions on, and headless loads.

use super::{Piece, at, digits, ev, glue, is_at, joined, last, num, number, text_of};
use crate::corelib::rc::RunCtx;
use crate::corelib::settings_read::whole;
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};

/// The clamp constants (%CLAMP_FALLBACK), the spec's `clamp` in their place where it has a number.
pub struct Clamp {
    native_offset: f64,
    min_target: Num,
    reserve_base: f64,
    reserve_no_handoff: f64,
    soft_ratio: f64,
    target_num: f64,
    target_den: f64,
    handoff_tokens_min: f64,
    handoff_tokens_max: f64,
    target_room: f64,
}

fn float(n: Num) -> f64 {
    num(&n.piece())
}

/// cmd/status.pl `clamp_constants`.
pub fn clamp(rc: &RunCtx) -> Clamp {
    let c = rc.spec.as_ref().ok().and_then(|s| s.get("clamp").ok());
    let get = |key: &str, fallback: Num| -> Num {
        let given = c
            .filter(|c| util::is_hash(c))
            .and_then(|c| util::plain_at(c, key));
        given
            .filter(|p| decimal(&p.b) && num(p) > 0.0)
            .and_then(|p| {
                Some(jsonc::perl_num_from_literal(
                    std::str::from_utf8(&p.b).ok()?,
                ))
            })
            .unwrap_or(fallback)
    };
    let f = |key: &str, fallback: i64| float(get(key, Num::Iv(fallback)));
    Clamp {
        native_offset: f("native_offset", 33_000),
        min_target: get("min_target", Num::Iv(120_000)),
        reserve_base: f("reserve_base", 52_000),
        reserve_no_handoff: f("reserve_no_handoff", 100_000),
        soft_ratio: float(get("soft_ratio", Num::Nv(0.8))),
        target_num: f("target_num", 2),
        target_den: f("target_den", 3),
        handoff_tokens_min: f("handoff_tokens_min", 20_000),
        handoff_tokens_max: f("handoff_tokens_max", 150_000),
        target_room: f("target_room", 100_000),
    }
}

/// `/\A\d+(?:\.\d+)?\z/`.
fn decimal(b: &[u8]) -> bool {
    let ok = |p: &[u8]| !p.is_empty() && p.iter().all(u8::is_ascii_digit);
    match b.iter().position(|c| *c == b'.') {
        Some(i) => ok(&b[..i]) && ok(&b[i + 1..]),
        None => ok(b),
    }
}

impl Clamp {
    /// `_soft_needed`.
    fn soft_needed(&self) -> f64 {
        (float(self.min_target) * self.target_den / self.target_num).ceil()
    }
}

/// A number key's value; 0 for none.
fn setting(rc: &RunCtx, key: &str) -> Num {
    match rc.settings.value(key) {
        Val::Num(n) => *n,
        v => util::plain(v).map_or(Num::Iv(0), |p| jsonc::nv_add_zero(num(&p))),
    }
}

/// cmd/status.pl `target_set`: a value below the smallest one counts as that.
pub fn target_set(rc: &RunCtx, c: &Clamp) -> Num {
    let v = setting(rc, "compact_target_tokens");
    if float(v) < float(c.min_target) {
        c.min_target
    } else {
        v
    }
}

/// cmd/status.pl `min_window`: `never` when compact_soft_max_tokens is below what the target needs.
pub fn min_window(rc: &RunCtx, c: &Clamp) -> PStr {
    let need = c.soft_needed();
    if float(setting(rc, "compact_soft_max_tokens")) < need {
        return "never".piece();
    }
    let turn = util::trim(&util::lc(&rc.settings.text("handoff_turn")));
    let key = "handoff_turn_max_tokens";
    let mut h = match rc.settings.value(key) {
        Val::Null => 64_000.0,
        _ => float(whole(key, setting(rc, key))),
    };
    if h < c.handoff_tokens_min {
        h = c.handoff_tokens_min;
    }
    if h > c.handoff_tokens_max {
        h = c.handoff_tokens_max;
    }
    let reserve = if util::is(&turn, "off") {
        c.reserve_no_handoff
    } else {
        c.reserve_base + h
    };
    let a = need + c.native_offset + reserve;
    let b = (need / c.soft_ratio - 1e-9).ceil();
    number(if a > b { a } else { b })
}

/// The `thresholds:` lines from the mod's rows (`run`'s first block), `triggers: off` with them.
pub fn threshold_lines(rc: &RunCtx, rows: &[Val]) -> Vec<PStr> {
    let c = clamp(rc);
    let own = min_window(rc, &c);
    let mut out = Vec::new();
    let Some(eff) = last(rows, "config_effective") else {
        out.push(glue(&[
            &"thresholds: no mod row yet (settings: target ",
            &target_set(rc, &c),
            &" · soft max ",
            &rc.settings.text("compact_soft_max_tokens"),
            &" · min_window ",
            &own,
            &")",
        ]));
        if rows.iter().any(|r| ev(r) == b"triggers_off") {
            out.push("triggers: off (triggers-off)".piece());
        }
        return out;
    };
    const KEYS: [&str; 4] = ["target", "soft_max", "window", "native_trigger"];
    // a clamped value's configured one, the last row's; the row can have none
    let mut clamped: Vec<(&str, Val)> = Vec::new();
    for r in rows.iter().filter(|r| ev(r) == b"config_clamped") {
        let key = at(r, "key").map(text_of);
        if let Some(k) = KEYS
            .iter()
            .find(|k| key.as_ref().is_some_and(|p| util::is(p, k)))
        {
            clamped.retain(|(n, _)| n != k);
            clamped.push((k, r.get("configured").cloned().unwrap_or(Val::Null)));
        }
    }
    let mut parts = Vec::new();
    for k in KEYS {
        let Some(v) = at(eff, k) else { continue };
        let v = text_of(v);
        if v.b.starts_with(b"-") {
            continue;
        }
        // the thresholds are read again within a session: a clamp of an earlier read is not this one's
        if let Some(Val::Arr(l)) = eff.get("clamped")
            && !l.iter().any(|x| util::is(&text_of(x), k))
        {
            clamped.retain(|(n, _)| *n != k);
        }
        let known = clamped.iter().any(|(n, _)| *n == k);
        let raw = rc.settings.value("compact_target_tokens");
        if k == "target"
            && !known
            && *raw != Val::Null
            && num(&text_of(raw)) < num(&v)
            && num(&v) == float(target_set(rc, &c))
        {
            clamped.push((k, raw.clone()));
        }
        parts.push(match clamped.iter().find(|(n, _)| *n == k) {
            Some((_, from)) => {
                let from = if *from == Val::Null {
                    "".piece()
                } else {
                    text_of(from)
                };
                glue(&[&k, &" ", &v, &" (clamped from ", &from, &")"])
            }
            None => glue(&[&k, &" ", &v]),
        });
    }
    let row_mw = at(eff, "min_window").and_then(util::plain);
    let mw = digits(eff.get("min_window"))
        .or(row_mw.filter(|p| util::is(p, "never")))
        .unwrap_or(own);
    parts.push(glue(&[&"min_window ", &mw]));
    let small = is_at(eff, "disabled", "trigger-disabled-small-window");
    let disabled = util::truthy(eff.get("disabled"));
    let state = if disabled && !small {
        let why = text_of(&eff.get("disabled").cloned().unwrap_or(Val::Null));
        glue(&[&" · plugin compactions off (", &why, &")"])
    } else {
        "".piece()
    };
    out.push(glue(&[&"thresholds: ", &joined(" · ", &parts), &state]));
    if small {
        out.push(small_window_line(rc, &c, eff.get("window"), &mw));
    }
    if !disabled {
        let of = |k: &str| {
            clamped
                .iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| v.clone())
        };
        let soft = of("soft_max").filter(|v| *v != Val::Null);
        let soft = soft.or_else(|| eff.get("soft_max").cloned());
        out.extend(planned_line(rc, &c, eff, of("target"), soft));
    }
    if is_at(eff, "disabled", "triggers-off") {
        out.push("triggers: off (triggers-off)".piece());
    }
    out
}

/// The thresholds line of a call without a session id.
pub fn settings_only_line(rc: &RunCtx) -> PStr {
    let c = clamp(rc);
    glue(&[
        &"thresholds: settings only (target ",
        &target_set(rc, &c),
        &" · soft max ",
        &rc.settings.text("compact_soft_max_tokens"),
        &" · min_window ",
        &min_window(rc, &c),
        &")",
    ])
}

/// cmd/status.pl `small_window_line`; never a negative number.
fn small_window_line(rc: &RunCtx, c: &Clamp, window: Option<&Val>, mw: &PStr) -> PStr {
    if util::is(mw, "never") {
        let (v, least) = (setting(rc, "compact_soft_max_tokens"), c.soft_needed());
        let why = if float(v) < least {
            glue(&[
                &"compact_soft_max_tokens is ",
                &v,
                &", and the smallest that works is ",
                &number(least),
            ])
        } else {
            "a setting this session started with is too low".piece()
        };
        return glue(&[&"plugin compactions off on every window: ", &why]);
    }
    let end = glue(&[&"below ", mw, &", the smallest for these settings"]);
    match digits(window) {
        Some(w) => glue(&[&"plugin compactions off: window ", &w, &" is ", &end]),
        None => glue(&[&"plugin compactions off: the window is ", &end]),
    }
}

/// cmd/status.pl `planned_line`: why the planned compaction comes before the size set. `soft`: the
/// nudge point as configured.
fn planned_line(
    rc: &RunCtx,
    c: &Clamp,
    eff: &Val,
    set: Option<Val>,
    soft: Option<Val>,
) -> Option<PStr> {
    let t = digits(eff.get("target"))?;
    let n = digits(eff.get("native_trigger"))?;
    let w = digits(eff.get("window"))?;
    let mut set = digits(set.as_ref())?;
    if num(&t) >= num(&set) || num(&n) > num(&w) {
        return None;
    }
    let default = &rc.settings.row("compact_soft_max_tokens").default;
    let default = util::plain(default).map_or(600_000.0, |p| num(&p));
    let soft = digits(soft.as_ref()).filter(|s| num(s) != default && num(s) < num(&set));
    let head = |set: &PStr| {
        glue(&[
            &"planned compaction at ",
            &t,
            &" tokens, not at the ",
            &set,
            &" set: ",
        ])
    };
    if let Some(s) = soft {
        if num(&t) >= num(&s) {
            return Some(glue(&[
                &head(&set),
                &"compact_soft_max_tokens is ",
                &s,
                &", and the planned compaction never comes after a nudge point you set.",
            ]));
        }
        set = s;
    }
    let more = num(&set) + c.target_room + num(&w) - num(&n);
    Some(glue(&[
        &head(&set),
        &"Claude Code compacts by itself at ",
        &n,
        &" on this window, and the plugin stays ",
        &number(c.target_room),
        &" below that so a long turn does not run into it. A window of about ",
        &number(more),
        &" or more gives ",
        &set,
        &".",
    ]))
}

/// How a headless load compacts (cmd/status.pl `is_headless`; None there is '').
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Headless {
    /// The mod runs `/compact`.
    Command,
    None,
}

/// cmd/status.pl `is_headless`: the mod's last `headless` row, when no `session` start row follows it.
pub fn is_headless(rows: &[Val]) -> Option<Headless> {
    let mut found = None;
    for r in rows {
        match ev(r).as_slice() {
            b"session" if is_at(r, "phase", "start") => found = None,
            b"headless" if is_at(r, "compact", "command") => found = Some(Headless::Command),
            b"headless" => found = Some(Headless::None),
            _ => {}
        }
    }
    found
}

/// cmd/status.pl `headless_lines`.
pub fn headless_line(headless: Option<Headless>) -> Option<PStr> {
    let t = match headless? {
        Headless::Command => {
            "automatic compaction: by /compact; Claude Code runs this session headless (claude -p, the Agent SDK, \
             or an app or editor built on it), where it rejects a plugin's compaction call, so the plugin runs /compact \
             at a turn end at or above the target and shapes it as usual, with no nudge, handoff turn or continue; \
             Claude Code's own automatic compaction is not affected"
        }
        Headless::None => {
            "automatic compaction: not available here; Claude Code runs this session headless (claude -p, the Agent SDK, \
             or an app or editor built on it), where it rejects a plugin's compaction call and its /compact did not \
             work for the plugin, so the plugin does not nudge or start compactions; Claude Code's own automatic \
             compaction is not affected"
        }
    };
    Some(t.piece())
}
