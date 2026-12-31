//! `status`: who compacts an idle session, and keep-warm (cmd/status.pl `idle_line` to `keep_warm_lines`,
//! whose comments have the rules).

use super::window::Headless;
use super::{Piece, at, digits, ev, glue, is_at, last, num, text_of};
use crate::corelib::rc::RunCtx;
use crate::corelib::settings_read::num_clamped;
use crate::corelib::{settings_source, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;

const NATIVE_ON: &str = "native idle compaction (Claude Code; your settings allow it, Claude Code decides per account whether it runs)";
const NATIVE_UNKNOWN: &str =
    "native idle compaction (Claude Code; unknown: the settings could not be read)";
const NATIVE_OFF: &str = "native idle compaction is off (\"idleCompaction\": false)";
const FAILED: &str = "it failed twice in this session; it is back once the plugin reloads";
const TURN: &str = "idle handoff turn";

/// `s/\A\s+|\s+\z//g` of an environment variable; empty for none.
fn env_word(name: &str) -> Vec<u8> {
    util::trim(&PStr::bytes(&util::env(name).unwrap_or_default())).b
}

/// `_env_true`.
fn env_true(name: &str) -> bool {
    let v = env_word(name);
    ["1", "true", "yes", "on"]
        .iter()
        .any(|w| v.eq_ignore_ascii_case(w.as_bytes()))
}

fn whole(b: &[u8], max: usize) -> Option<i64> {
    let ok = (1..=max).contains(&b.len()) && b.iter().all(u8::is_ascii_digit);
    ok.then(|| std::str::from_utf8(b).ok()?.parse().ok())?
}

/// `_compact_min`: CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS as Claude Code reads it.
fn compact_min() -> i64 {
    match whole(&env_word("CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS"), 15) {
        Some(v) if v > 0 => v.max(100_000),
        _ => 200_000,
    }
}

/// `_cache_s`: the test seam STORE_TEST_IDLE_CACHE_S.
fn cache_s() -> Option<i64> {
    let v = crate::seams::get("STORE_TEST_IDLE_CACHE_S")?;
    let v = util::trim(&PStr::bytes(&fs::os_text(&v))).b;
    whole(&v, 6).filter(|v| (120..=3600).contains(v))
}

/// `_thousands`: commas in the digits at the start.
fn thousands(p: &PStr) -> String {
    let t = String::from_utf8_lossy(&p.b).into_owned();
    let n = t.bytes().take_while(u8::is_ascii_digit).count();
    let mut out = String::new();
    for (i, c) in t[..n].chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out + &t[n..]
}

/// `_user_native`: Claude Code's own idle compaction as the user settings file and the environment say, and
/// whether the file says `"idleCompaction": false`.
fn user_native() -> (&'static str, bool) {
    let file = util::join(&[&settings_source::config_dir(), b"/settings.json"]);
    let (mut native, mut vetoed) = ("on", false);
    if fs::path(&file).exists() {
        let j = fs::read_file(&file, None).and_then(|raw| jsonc::decode_as_perl(&raw).ok());
        match j.filter(util::is_hash) {
            None => native = "unknown",
            Some(j) => {
                let off = |k: &str| j.get(k) == Some(&Val::Bool(false));
                vetoed = off("idleCompaction");
                if off("autoCompactEnabled") {
                    native = "compaction-off";
                } else if vetoed {
                    native = "vetoed";
                }
            }
        }
    }
    if env_true("DISABLE_COMPACT") || env_true("DISABLE_AUTO_COMPACT") {
        native = "compaction-off";
    }
    (native, vetoed)
}

/// The policy one session's idle time follows.
struct Policy {
    native: Vec<u8>,
    turn: Vec<u8>,
    compact: Vec<u8>,
    /// The idle-compaction minimum; None: not known.
    min: Option<PStr>,
}

/// cmd/status.pl `idle_line`.
fn idle_line(p: &Policy, headless: bool, compact_off: bool, hmin: &PStr) -> String {
    let min = p
        .min
        .clone()
        .unwrap_or_else(|| PStr::ascii(&compact_min().to_string()));
    let (m, h) = (thousands(&min), thousands(hmin));
    let (hn, mn) = (num(hmin), num(&min));
    let (pt, pc) = (p.turn.as_slice(), p.compact.as_slice());
    let start = "idle compaction: ";
    // the turn's band under a compaction from the minimum up
    let under = |at: &str| {
        if hn < mn {
            format!(" · {h}–{m} → {TURN}{at} · below → nothing")
        } else {
            format!(
                " · below {m} → nothing (no {TURN}: idle_handoff_min_tokens {h} is not below the minimum)"
            )
        }
    };
    // the turn alone: from idle_handoff_min_tokens up
    let alone = || format!(" · {h}+ → {TURN} at 49 min · below → nothing");
    let no_turn = if headless {
        format!(" · no {TURN} (headless session)")
    } else {
        format!(" · no {TURN} (idle_handoff_turn: false)")
    };
    let turn_or = || {
        if pt == b"on" {
            alone()
        } else {
            no_turn.clone()
        }
    };
    if p.native == b"vetoed" {
        let c = format!("{start}{NATIVE_OFF} · ");
        return match pc {
            b"on" => {
                let c =
                    format!("{c}{m}+ → plugin idle compaction about 54 min after the last request");
                if pt == b"on" {
                    c + &under(" at 49 min")
                } else {
                    format!("{c} · below → nothing (no {TURN}: idle_handoff_turn: false)")
                }
            }
            b"failed" => format!(
                "{c}plugin idle compaction: none for now ({FAILED}){}",
                turn_or()
            ),
            b"queued" => format!(
                "{c}plugin idle compaction: none for now (its /compact waited in the queue and did not start in time; \
                 it is back once the plugin reloads) · no {TURN} (headless session)"
            ),
            _ if headless => format!(
                "{c}plugin idle compaction does not run in a headless session yet · no {TURN} (headless session)"
            ),
            _ => format!(
                "{c}plugin idle compaction is off (idle_compact: false){}",
                turn_or()
            ),
        };
    }
    if p.native == b"compaction-off" {
        return format!(
            "{start}none (automatic compaction is off: \"autoCompactEnabled\": false or DISABLE_AUTO_COMPACT){}",
            turn_or()
        );
    }
    let who = if p.native == b"unknown" {
        NATIVE_UNKNOWN
    } else {
        NATIVE_ON
    };
    let head = format!("{start}idle at 55.5 min: {m}+ → {who}, else ");
    if pc == b"check" {
        let rest = if pt == b"check" {
            under("")
        } else {
            format!(" · below → nothing (no {TURN}: idle_handoff_turn: false)")
        };
        return format!("{head}plugin idle compaction{rest}");
    }
    // the plugin does not compact: native's band first, then the turn
    if pt == b"check" {
        let why = match pc {
            b"agents" => " (plugin idle compaction only while agents run)".to_string(),
            b"failed" => format!(" (plugin idle compaction: none for now; {FAILED})"),
            _ => " (plugin idle compaction is off: idle_compact: false)".to_string(),
        };
        let from = if hn > mn {
            format!(" from {h} up")
        } else {
            String::new()
        };
        let below = if hn < mn {
            format!(" · {h}–{m} → {TURN} · below {h}")
        } else {
            format!(" · below {m}")
        };
        return format!("{head}{TURN}{from}{why}{below} → nothing");
    }
    let why = if headless {
        "headless session".to_string()
    } else if pc == b"failed" {
        format!("idle_handoff_turn: false; plugin idle compaction: {FAILED}")
    } else if compact_off {
        "idle_handoff_turn and idle_compact: false".to_string()
    } else {
        "idle_handoff_turn: false".to_string()
    };
    format!(
        "{start}idle at about 54 min: {m}+ → {who} · below → nothing; the plugin does not check: no plugin idle \
         compaction, no {TURN} ({why})"
    )
}

/// cmd/status.pl `idle_lines`.
pub fn idle_lines(rc: &RunCtx, headless: Option<Headless>, rows: &[Val]) -> Vec<PStr> {
    let headless = headless.is_some();
    let opt = |k: &str| match rc.settings.value(k) {
        Val::Null => b"auto".to_vec(),
        v => util::lc(&text_of(v)).b,
    };
    let (turn_opt, compact_opt) = (opt("idle_handoff_turn"), opt("idle_compact"));
    let (own, own_vetoed) = user_native();
    // a row without plugin_compact was written before the plugin's own idle compaction
    let row = last(rows, "idle_mode").filter(|r| {
        ["plugin_compact", "native", "plugin_turn"]
            .iter()
            .all(|k| at(r, k).is_some())
    });
    let (policy, cache) = match row {
        Some(r) => {
            let word = |k: &str| at(r, k).map_or_else(Vec::new, |v| text_of(v).b);
            let min = digits(r.get("compact_min")).filter(|p| p.b.len() <= 15);
            let p = Policy {
                native: word("native"),
                turn: word("plugin_turn"),
                compact: word("plugin_compact"),
                min,
            };
            (p, digits(r.get("cache_s")).filter(|p| p.b.len() <= 6))
        }
        None => {
            // as the mod's policy reads it: a headless load has neither path
            let live = matches!(own, "on" | "unknown");
            let word = |opt: &[u8]| match (opt == b"auto" && !headless, live) {
                (false, _) => "off",
                (true, true) => "check",
                (true, false) => "on",
            };
            let compact = if own == "compaction-off" {
                "off"
            } else {
                word(&compact_opt)
            };
            let p = Policy {
                native: own.into(),
                turn: word(&turn_opt).into(),
                compact: compact.into(),
                min: Some(PStr::ascii(&compact_min().to_string())),
            };
            (p, cache_s().map(|n| PStr::ascii(&n.to_string())))
        }
    };
    let hmin = clamped(rc, "idle_handoff_min_tokens", 200_000);
    let mut line = idle_line(&policy, headless, compact_opt == b"off", &hmin);
    if row.is_none() {
        line += " (from your user settings; the session decides at its next turn end)";
    }
    let mut out = vec![line.piece()];
    if matches!(policy.native.as_slice(), b"on" | b"unknown") {
        let file = util::join(&[&settings_source::config_dir(), b"/settings.json"]);
        let brand = &rc.ctx.brand;
        out.push(glue(&[
            &"note: native idle compaction also runs in sessions where ",
            brand,
            &" is not enabled. To keep idle compaction to ",
            brand,
            &" sessions, set \"idleCompaction\": false in ",
            &util::abbrev(&file),
            &"; plugin idle compaction then takes its place.",
        ]));
    }
    if row.is_some() && policy.native == b"on" && own_vetoed {
        out.push(
            "note: your user settings say \"idleCompaction\": false, but a project, local, --settings or managed \
             value turns native idle compaction back on in this session."
                .piece(),
        );
    }
    if let Some(c) = cache {
        out.push(glue(&[
            &"idle timers: test scale, cache ",
            &c,
            &" s (STORE_TEST_IDLE_CACHE_S)",
        ]));
    }
    out
}

enum Warm {
    None,
    Warming,
    Refused,
    Stopped,
}

/// A number key's value within its limits, as it prints.
fn clamped(rc: &RunCtx, key: &str, none: i64) -> PStr {
    let v = num_clamped(&rc.ctx, &rc.settings, key);
    v.map_or(Num::Iv(none), |(n, _)| n).piece()
}

/// cmd/status.pl `keep_warm_lines`. `rows`: the session's mod
/// rows, None without a session id; `last_main`: the time of the session's last main request, asked only
/// where the line needs it.
pub fn keep_warm_line(
    rc: &RunCtx,
    headless: Option<Headless>,
    rows: Option<&[Val]>,
    last_main: impl FnOnce() -> Option<f64>,
) -> PStr {
    let h = clamped(rc, "keep_warm_hours", 6);
    if num(&h) <= 0.0 {
        return "keep-warm: off (keep_warm_hours: 0)".piece();
    }
    let on = glue(&[
        &"keep-warm: on (up to ",
        &h,
        &" h of an idle gap, only while this session's own background jobs run, on the one-hour cache)",
    ]);
    if headless.is_some() {
        return glue(&[&on, &"; not in a headless session"]);
    }
    let Some(rows) = rows else { return on };
    let (mut pings, mut state) = (0usize, Warm::None);
    let (mut why, mut since): (Option<PStr>, Option<f64>) = (None, None);
    for r in rows {
        // a list or an object is no reason and no time
        let reason = || util::plain_at(r, "why");
        let refusal = |why: Option<PStr>| {
            let ts = r.get("ts").and_then(util::plain).map(Val::Str);
            (0, Warm::Refused, why, util::epoch_of(ts.as_ref()))
        };
        match ev(r).as_slice() {
            b"keep_warm_start" => (pings, state, why) = (0, Warm::Warming, None),
            b"keep_warm_ping" => {
                if matches!(state, Warm::Warming) && is_at(r, "result", "warm") {
                    pings += 1;
                }
            }
            b"keep_warm_stop" => {
                let listed = matches!(r.get("why"), Some(Val::Arr(_) | Val::Map(_) | Val::Bool(_)));
                // a gap keep-warm refused: its one stop row, with no start row before it
                if util::truthy(r.get("refused")) && !listed {
                    (pings, state, why, since) = refusal(reason());
                } else if matches!(state, Warm::Warming) {
                    (state, why) = (Warm::Stopped, reason());
                } else if is_at(r, "why", "no-idle-path") {
                    (pings, state, why, since) = refusal(reason());
                }
            }
            _ => {}
        }
    }
    let n = format!("{pings} ping{}", super::plural(pings));
    let word = |p: &PStr| {
        (1..=24).contains(&p.b.len())
            && p.b
                .iter()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
    };
    let why = why.filter(word).unwrap_or_else(|| PStr::ascii("other"));
    let rest = match state {
        Warm::Warming => format!(" · this gap: warming, {n} so far").piece(),
        Warm::None => " · this gap: not warming".piece(),
        Warm::Stopped => glue(&[
            &" · this gap: not warming (the last warmed gap: ",
            &n,
            &", stopped: ",
            &why,
            &")",
        ]),
        Warm::Refused => {
            let more = if util::is(&why, "no-idle-path") {
                ": no plugin idle compaction or idle handoff turn to take it over"
            } else {
                ""
            };
            let off = glue(&[&"keep-warm off (", &why, &")", &more]);
            // this gap's while no main request came after the row
            let this = since.is_some_and(|t| last_main().is_some_and(|m| m <= t));
            if this {
                glue(&[&" · this gap: ", &off])
            } else {
                glue(&[&" · this gap: not warming (the last gap: ", &off, &")"])
            }
        }
    };
    glue(&[&on, &rest])
}
