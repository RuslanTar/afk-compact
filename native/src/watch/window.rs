//! watch/window: the points a compaction's size is held against at a Stop (plugin/helper/lib/watch/rules.pm
//! `thresholds`, `band`), and the window Claude Code's own setting names (`cc_compact_window`,
//! `_reply_model`, `_canonical_model`). thresholds.rs has the clamp.

use super::ctx::Ctx;
use super::io;
use super::rules::Session;
use super::spec::{Lit, lit};
use super::thresholds::{Constants, Points, Thresholds, fallback};
use super::values::{at, has, is, num, text};
use crate::corelib::util;
use crate::jsonc::Val;
use crate::plat::fs;

/// rules.pm's $STD_WINDOW: a larger `autoCompactWindow` counts once a context above it was seen.
const STD_WINDOW: f64 = 200_000.0;
const MAX_READ: usize = 1 << 20;
const KEY: &str = "autoCompactWindow";

/// Where the plugin compacts; the values as they came, for an alert's evidence.
#[derive(Clone, Debug, PartialEq)]
pub enum Limits {
    Off,
    On {
        target: Val,
        soft_max: Val,
        native: Val,
    },
}

impl Limits {
    pub fn target(&self) -> Val {
        match self {
            Limits::On { target, .. } => target.clone(),
            Limits::Off => Val::Null,
        }
    }

    pub fn soft_max(&self) -> Val {
        match self {
            Limits::On { soft_max, .. } => soft_max.clone(),
            Limits::Off => Val::Null,
        }
    }

    pub fn native(&self) -> Val {
        match self {
            Limits::On { native, .. } => native.clone(),
            Limits::Off => Val::Null,
        }
    }
}

/// rules.pm `thresholds`: the mod's newest config_effective row, else the clamp over the settings when the
/// window is known. `seen`: the largest main context the session showed.
pub fn limits(ctx: &Ctx, s: &Session, k: &Constants, seen: f64) -> Option<Limits> {
    let cfg = s.rows_of("config_effective").last().map(|r| &r.v);
    let any = |ev: &str| !s.rows_of(ev).is_empty();
    if cfg.is_none() && (any("triggers_off") || any("trigger_disabled_small_window")) {
        return Some(Limits::Off);
    }
    if let Some(c) = cfg {
        if text(c, "disabled").is_some_and(|d| !d.is_empty()) {
            return Some(Limits::Off);
        }
        let first = |keys: &[&str]| {
            let v = keys.iter().filter_map(|k| at(c, k));
            v.into_iter().find(|v| util::plain(v).is_some()).cloned()
        };
        let window = first(&["window", "native_window_tokens", "context_window"]);
        let native = first(&["native_trigger", "native_trigger_tokens"])
            .or_else(|| Some(num(io::number(&window?) - k.native_offset)));
        let target = first(&["target", "target_tokens", "compact_target_tokens"]);
        let soft = first(&["soft_max", "soft_max_tokens", "compact_soft_max_tokens"]);
        if let (Some(target), Some(soft_max), Some(native)) = (target, soft, native) {
            return Some(Limits::On {
                target,
                soft_max,
                native,
            });
        }
    }
    let window = cc_compact_window(ctx, k).filter(|w| *w <= STD_WINDOW || seen > STD_WINDOW);
    let set = &ctx.settings;
    let word = String::from_utf8_lossy(&set.handoff_turn).to_ascii_lowercase();
    let points = Points {
        triggers_off: !set.triggers,
        window: Some(set.native_window_tokens),
        handoff_off: matches!(word.trim_ascii(), "off" | "false"),
        handoff_max: Some(set.handoff_turn_max_tokens),
        soft_max: set.compact_soft_max_tokens,
        target: set.compact_target_tokens,
    };
    Some(match fallback(&points, k, window)? {
        Thresholds::TriggersOff | Thresholds::SmallWindow { .. } => Limits::Off,
        Thresholds::On {
            soft_max,
            target,
            native,
            ..
        } => Limits::On {
            target: num(target),
            soft_max: num(soft_max),
            native: num(native),
        },
    })
}

/// rules.pm `band`: where a compaction's size lies.
pub fn band(l: Option<&Limits>, pre: &Val) -> Option<&'static str> {
    let l = l.filter(|_| *pre != Val::Null)?;
    let Limits::On {
        target,
        soft_max,
        native,
    } = l
    else {
        return Some("triggers-off");
    };
    let pre = io::number(pre);
    Some(if pre >= io::number(native) * 0.98 {
        "at-native"
    } else if pre >= io::number(soft_max) {
        "above-softmax"
    } else if pre >= io::number(target) {
        "in-band"
    } else {
        "below-target"
    })
}

static VERSION: Lit = Lit::new(|| lit("", r"-v[0-9]+(?::[0-9]+)?\z"));
static DATE: Lit = Lit::new(|| lit("", r"-[0-9]{8}\z"));
static VARIANT: Lit = Lit::new(|| lit("", r"\[[^\]]*\]\z"));

/// rules.pm `_canonical_model`: the name a `modelSettings` key has for a model id.
fn canonical_model(id: &[u8]) -> Vec<u8> {
    let m = id.to_ascii_lowercase();
    let blank = |c: &u8| io::space(*c);
    let from = m.iter().take_while(|c| blank(c)).count();
    let end = m[from..].iter().rev().take_while(|c| blank(c)).count();
    let mut m = &m[from..m.len() - end];
    if let Some(i) = m.iter().rposition(|c| *c == b'/') {
        m = &m[i + 1..];
    }
    const VENDOR: &[u8] = b"anthropic.";
    let last = m.windows(VENDOR.len()).rposition(|w| w == VENDOR);
    if let Some(i) = last {
        m = &m[i + VENDOR.len()..];
    }
    let m = VARIANT.cut(m);
    let m = m.split(|c| *c == b'@').next().unwrap_or(b"");
    let m = VERSION.cut(m);
    DATE.cut(&m).into_owned()
}

/// rules.pm `_reply_model`: the model of the newest main reply in the transcript's last 1 MB.
fn reply_model(ctx: &Ctx) -> Option<Vec<u8>> {
    let path = text(&ctx.payload, "transcript_path").filter(|p| fs::path(p).is_file())?;
    // the first line too: it can be whole, and a cut one is no JSON
    let (raw, _) = util::last_bytes(&path, MAX_READ as u64)?;
    let mut lines = raw.split_inclusive(|c| *c == b'\n').rev();
    lines.find_map(|l| {
        if io::find(l, b"\"assistant\"").is_none() || io::find(l, b"\"model\"").is_none() {
            return None;
        }
        let j = io::decode(l)?;
        let message = j.get("message").filter(|m| util::is_hash(m))?;
        if !is(&j, "type", "assistant") || has(&j, "isSidechain") {
            return None;
        }
        let first = |m: &Vec<u8>| m.first().is_some_and(|c| *c != b'<' && !io::space(*c));
        text(message, "model").filter(first)
    })
}

/// The numbers written after `"autoCompactWindow":` in a settings file: a quoted one is none.
fn written(raw: &[u8]) -> Vec<f64> {
    let name = format!("\"{KEY}\"");
    let blanks = |s: &[u8]| s.iter().take_while(|c| io::space(**c)).count();
    let (mut out, mut at) = (Vec::new(), 0);
    while let Some(i) = io::find(&raw[at..], name.as_bytes()) {
        at += i + name.len();
        let r = &raw[at..];
        let Some(r) = r[blanks(r)..].strip_prefix(b":") else {
            continue;
        };
        let r = &r[blanks(r)..];
        out.extend(number_head(r).map(crate::lock::perl_numify));
    }
    out
}

/// `[0-9]+(?:\.[0-9]+)?(?:[eE][+]?[0-9]+)?` at the start.
fn number_head(b: &[u8]) -> Option<&[u8]> {
    let digits = |from: usize| util::digits(&b[from..]).0.len();
    let mut n = Some(digits(0)).filter(|n| *n > 0)?;
    if b.get(n) == Some(&b'.') && digits(n + 1) > 0 {
        n += 1 + digits(n + 1);
    }
    if matches!(b.get(n), Some(b'e' | b'E')) {
        let from = n + 1 + usize::from(b.get(n + 1) == Some(&b'+'));
        if from <= b.len() && digits(from) > 0 {
            n = from + digits(from);
        }
    }
    Some(&b[..n])
}

/// The settings files Claude Code reads its window from, the highest first.
fn settings_files(ctx: &Ctx) -> Vec<Vec<u8>> {
    let set = |name: &str| util::env(name).filter(|v| !v.is_empty());
    let config = set("CLAUDE_CONFIG_DIR")
        .or_else(|| set("HOME").map(|h| util::join(&[&h, b"/.claude"])))
        .map(|d| util::join(&[&d, b"/settings.json"]));
    let project = set("CLAUDE_PROJECT_DIR")
        .or_else(|| text(&ctx.payload, "cwd"))
        .filter(|p| !p.is_empty());
    let managed = if cfg!(target_os = "macos") {
        b"/Library/Application Support/ClaudeCode/managed-settings.json".to_vec()
    } else if cfg!(windows) {
        let base = util::env("ProgramFiles").unwrap_or_else(|| b"C:/Program Files".to_vec());
        util::join(&[&base, b"/ClaudeCode/managed-settings.json"])
    } else {
        b"/etc/claude-code/managed-settings.json".to_vec()
    };
    let mut out = vec![managed];
    if let Some(p) = project {
        out.push(util::join(&[&p, b"/.claude/settings.local.json"]));
        out.push(util::join(&[&p, b"/.claude/settings.json"]));
    }
    out.extend(config);
    out
}

/// rules.pm `cc_compact_window`: the window the `autoCompactWindow` setting names for the running model:
/// the highest file that names one decides, and in it the model's own value before the top one.
fn cc_compact_window(ctx: &Ctx, k: &Constants) -> Option<f64> {
    let mut model = None;
    for p in settings_files(ctx) {
        let Some(raw) = fs::read_file(&p, Some(MAX_READ)) else {
            continue;
        };
        if io::find(&raw, KEY.as_bytes()).is_none() {
            continue;
        }
        let Some(j) = io::decode(&raw).filter(util::is_hash) else {
            continue;
        };
        let mut own: Vec<(&[u8], &Val)> = Vec::new();
        if let Some(Val::Map(kv)) = j.get("modelSettings") {
            let v = |v: &'_ Val| util::is_hash(v) && v.get(KEY).is_some();
            let kv = kv.iter().filter(|(_, x)| v(x));
            own.extend(kv.filter_map(|(m, x)| Some((m.b.as_slice(), x.get(KEY)?))));
        }
        if !own.is_empty() {
            // no reply yet: which value counts is not known
            model = Some(model.or_else(|| reply_model(ctx))?);
        }
        let named = |m: &[u8]| own.iter().find(|(k, _)| *k == m).map(|(_, v)| *v);
        let of_model = model
            .as_ref()
            .and_then(|m| named(m).or_else(|| named(&canonical_model(m))));
        let Some(v) = of_model.or_else(|| j.get(KEY)) else {
            continue;
        };
        let t = util::plain(v)?.b;
        let x = io::number(v);
        let whole = number_head(&t).is_some_and(|n| n.len() == t.len());
        if !whole || x <= 0.0 || !written(&raw).contains(&x) {
            return None;
        }
        return Some(x.trunc().max(k.window_floor));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_has_one_name() {
        for (id, name) in [
            ("claude-x-4-20260101", "claude-x-4"),
            ("Claude-X-4[1m]", "claude-x-4"),
            ("us.anthropic.claude-x-4-20260101-v1:0", "claude-x-4"),
            ("a/b/claude-x-4@20260101", "claude-x-4"),
            (" claude-x-4-v2 ", "claude-x-4"),
        ] {
            let got = canonical_model(id.as_bytes());
            assert_eq!(String::from_utf8(got).unwrap(), name, "{id}");
        }
    }

    #[test]
    fn a_written_number() {
        let raw = br#"{"autoCompactWindow" : 8e5,"x":{"autoCompactWindow":"7"},"autoCompactWindow":1.5x}"#;
        assert_eq!(written(raw), [800_000.0, 1.5]);
    }
}
