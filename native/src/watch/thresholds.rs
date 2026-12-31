//! thresholds: the threshold clamp the watcher and the settings share (plugin/helper/lib/watch/rules.pm
//! `clamp_constants`, `fallback_thresholds`): what the mod's clamp() makes of the settings when no mod
//! row says it. The constants are the spec's `clamp` object.

use crate::corelib::cachestate::{decimal, float};
use crate::corelib::spec::Spec;
use crate::jsonc::Val;

/// clamp_constants: the spec's `clamp` object; a missing or non-numeric key takes the built-in value,
/// which equals the mod's constant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Constants {
    pub native_offset: f64,
    pub min_target: f64,
    pub reserve_base: f64,
    pub reserve_no_handoff: f64,
    pub window_floor: f64,
    pub soft_ratio: f64,
    pub target_num: f64,
    pub target_den: f64,
    pub handoff_tokens_min: f64,
    pub handoff_tokens_max: f64,
    pub target_room: f64,
    pub nudge_room: f64,
}

impl Constants {
    pub fn of(spec: Option<&Spec>) -> Constants {
        Constants::of_clamp(spec.and_then(|s| s.get("clamp").ok()))
    }

    /// Of the `clamp` value itself.
    pub fn of_clamp(clamp: Option<&Val>) -> Constants {
        let k = |name: &str, own: f64| {
            let v = clamp.and_then(|c: &Val| c.get(name));
            let v = v.and_then(|v| decimal(v, false)).map(float);
            v.filter(|v| *v > 0.0).unwrap_or(own)
        };
        Constants {
            native_offset: k("native_offset", 33000.0),
            min_target: k("min_target", 120_000.0),
            reserve_base: k("reserve_base", 52000.0),
            reserve_no_handoff: k("reserve_no_handoff", 100_000.0),
            window_floor: k("window_floor", 100_000.0),
            soft_ratio: k("soft_ratio", 0.8),
            target_num: k("target_num", 2.0),
            target_den: k("target_den", 3.0),
            handoff_tokens_min: k("handoff_tokens_min", 20000.0),
            handoff_tokens_max: k("handoff_tokens_max", 150_000.0),
            target_room: k("target_room", 100_000.0),
            nudge_room: k("nudge_room", 52000.0),
        }
    }
}

/// $SOFT_DEFAULT: compact_soft_max_tokens unset: such a nudge point holds back no target.
pub const SOFT_DEFAULT: f64 = 600_000.0;

/// The settings the thresholds come from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Points {
    /// `triggers` is false.
    pub triggers_off: bool,
    /// native_window_tokens; 0 or None: not configured.
    pub window: Option<f64>,
    /// `handoff_turn` is off.
    pub handoff_off: bool,
    pub handoff_max: Option<f64>,
    pub soft_max: f64,
    pub target: f64,
}

/// fallback_thresholds' answer. `min_window`: the smallest window that stays enabled; None: never.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thresholds {
    TriggersOff,
    /// `trigger-disabled-small-window`; the points as they would be.
    SmallWindow {
        window: f64,
        min_window: Option<f64>,
        soft_max: f64,
        target: f64,
    },
    On {
        window: f64,
        min_window: Option<f64>,
        soft_max: f64,
        target: f64,
        native: f64,
    },
}

/// fallback_thresholds; None: the window is not known. `cc_window`: Claude Code's own, the window
/// while none is configured.
pub fn fallback(s: &Points, k: &Constants, cc_window: Option<f64>) -> Option<Thresholds> {
    if s.triggers_off {
        return Some(Thresholds::TriggersOff);
    }
    let set = |w: Option<f64>| w.filter(|w| *w > 0.0);
    let window = set(s.window).or(set(cc_window))?.max(k.window_floor);
    let ht = s.handoff_max.unwrap_or(64000.0).trunc();
    // (not `clamp`: the bounds are the spec's)
    let ht = ht.max(k.handoff_tokens_min).min(k.handoff_tokens_max);
    let reserve = if s.handoff_off {
        k.reserve_no_handoff
    } else {
        k.reserve_base + ht
    };
    let native = window - k.native_offset;
    let soft = s.soft_max;
    let gate = soft
        .min(native - reserve)
        .min((k.soft_ratio * window).floor());
    let of_gate = |g: f64| ((g * k.target_num) / k.target_den).floor();
    // as config.ts reads a lower value
    let least = s.target.max(k.min_target);
    let mut target = least.min(native - k.target_room);
    if soft != SOFT_DEFAULT {
        target = target.min(soft);
    }
    let soft_max = target.max(soft.min(native - k.nudge_room));
    // the smallest gate that reaches min_target, then the smallest window giving it: whole steps from
    // a close start, with the clamp's own expressions
    let mut s0 = ((k.min_target * k.target_den) / k.target_num).ceil();
    while s0 > 0.0 && of_gate(s0 - 1.0) >= k.min_target {
        s0 -= 1.0;
    }
    while of_gate(s0) < k.min_target {
        s0 += 1.0;
    }
    let mut w0 = (s0 / k.soft_ratio).ceil();
    while w0 > 0.0 && (k.soft_ratio * (w0 - 1.0)).floor() >= s0 {
        w0 -= 1.0;
    }
    while (k.soft_ratio * w0).floor() < s0 {
        w0 += 1.0;
    }
    let needs = s0 + k.native_offset + reserve;
    let min_window = (soft >= s0).then(|| needs.max(w0).max(k.window_floor));
    Some(if least.min(of_gate(gate)) < k.min_target {
        Thresholds::SmallWindow {
            window,
            min_window,
            soft_max,
            target,
        }
    } else {
        Thresholds::On {
            window,
            min_window,
            soft_max,
            target,
            native,
        }
    })
}
