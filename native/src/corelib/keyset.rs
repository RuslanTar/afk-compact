//! keyset: the payload key-set canary (plugin/helper/lib/keyset.pm). A hook payload with a key outside
//! its event's baseline (assets/canary-baseline.json), or without a required one, writes one
//! `keyset_change` row per event and key set, marked by `<watch>/keyset/<event>-<sha8>`.

use super::rc::RunCtx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;

fn names(v: Option<&Val>) -> Vec<PStr> {
    match v {
        Some(Val::Arr(l)) => l.iter().filter_map(util::scalar).collect(),
        _ => Vec::new(),
    }
}

/// `/^[A-Za-z0-9_]{1,64}$/`, a final newline allowed.
fn is_word(k: &PStr) -> bool {
    let b = k.b.strip_suffix(b"\n").unwrap_or(&k.b);
    (1..=64).contains(&b.len()) && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'_')
}

/// keyset::check.
pub fn check(rc: &mut RunCtx, event: &str, payload: &Val) {
    let Val::Map(kv) = payload else { return };
    let raw = fs::read_file(&rc.ctx.asset_path("canary-baseline.json"), None);
    let base = raw.and_then(|r| jsonc::decode(&r).ok());
    let sets = base.as_ref().and_then(|b| b.get("keysets"));
    let Some(set) = sets.and_then(|s| s.get(event)).filter(|s| util::is_hash(s)) else {
        return;
    };
    let required = names(set.get("required"));
    let optional = names(set.get("optional"));
    let mut keys: Vec<&PStr> = kv.iter().map(|(k, _)| k).collect();
    keys.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
    let known = |k: &PStr| required.iter().chain(&optional).any(|n| util::eq(n, k));
    let added: Vec<&PStr> = keys.iter().filter(|k| !known(k)).copied().collect();
    let gone = |n: &&PStr| !keys.iter().any(|k| util::eq(k, n));
    let missing: Vec<&PStr> = required.iter().filter(gone).collect();
    if added.is_empty() && missing.is_empty() {
        return;
    }
    let Some(watch) = rc.watch() else { return };
    let all: Vec<PStr> = keys.into_iter().cloned().collect();
    let sha8 = crate::sha::hex256(&util::join_with(",", &all).b)[..8].to_string();
    let mark = util::join(&[watch, b"/keyset/", event.as_bytes(), b"-", sha8.as_bytes()]);
    if !crate::lock::write_excl(&mark, b"", 0o600).unwrap_or(false) {
        return;
    }
    let clip = |k: &PStr| match is_word(k) {
        true => Val::Str(k.clone()),
        false => jsonc::s("other"),
    };
    let row = vec![
        ("event", jsonc::s(event)),
        ("keyset_sha8", jsonc::s(&sha8)),
        (
            "baseline_sha8",
            set.get("sha8").cloned().unwrap_or(Val::Null),
        ),
        (
            "added",
            Val::Arr(added.into_iter().take(10).map(clip).collect()),
        ),
        (
            "missing",
            Val::Arr(missing.into_iter().map(|k| Val::Str(k.clone())).collect()),
        ),
    ];
    rc.emit("keyset_change", row);
}
