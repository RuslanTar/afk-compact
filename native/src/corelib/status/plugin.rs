//! `status`: this plugin copy, the watcher's logs and the smoke check that is due.

use super::{Piece, at, glue, text_of, text_or};
use crate::corelib::rc::RunCtx;
use crate::corelib::{notice, util};
use crate::jsonc::{self, PStr};
use crate::plat::fs;
use std::collections::HashSet;

/// cmd/status.pl `_watch_size`'s bound.
const ENTRIES_MAX: usize = 100_000;

/// cmd/status.pl `plugin_lines`. `notice`: plugver::line's.
pub fn plugin_lines(rc: &RunCtx, notice: Option<PStr>) -> Vec<PStr> {
    let mut l = vec![glue(&[
        &"plugin: ",
        &text_of(&rc.ctx.version),
        &" · ",
        &util::abbrev(&rc.ctx.root),
    ])];
    l.extend(notice.map(|n| glue(&[&"plugin notice: ", &n])));
    l
}

/// cmd/status.pl `watcher_lines`: the watcher's state, the size of its logs, and the first-run notice while
/// its marker is missing.
pub fn watcher_lines(rc: &RunCtx) -> Vec<PStr> {
    let watcher = util::trim(&util::lc(&rc.settings.text("watcher")));
    if util::is(&watcher, "off") {
        return vec![
            "watcher: false · existing logs kept (nothing deleted) · core files still written: copies check, \
             background list, heal counters, rollups, liveness"
                .piece(),
        ];
    }
    let Some(w) = rc.watch() else {
        return Vec::new();
    };
    let (bytes, sids) = watch_size(w);
    let logs = size(bytes);
    let mut l = vec![glue(&[
        &format!("watcher: true · logs {logs} in {sids} sessions · share: /"),
        &rc.ctx.brand,
        &":report · off: watcher = false in /config",
    ])];
    let (id, text) = notice::spec(rc);
    if !notice::shown(w, &id.b) {
        l.push(glue(&[&"notice: ", &text]));
    }
    l
}

/// The session of a stream file: `/\A([0-9A-Za-z][0-9A-Za-z._-]*?)(?:\.classic|\.alerts)?\.jsonl\z/`.
fn stream_sid(name: &[u8]) -> Option<&[u8]> {
    let n = name.strip_suffix(b".jsonl")?;
    let ok = |s: &&[u8]| {
        s.first().is_some_and(u8::is_ascii_alphanumeric)
            && s.iter()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
    };
    let mut ends = [&b".classic"[..], b".alerts"].into_iter();
    let short = ends.find_map(|e| n.strip_suffix(e)).filter(ok);
    short.or(Some(n).filter(ok))
}

/// cmd/status.pl `_watch_size`: the bytes of every file under the folder, no link followed, and the number
/// of sessions with a stream file.
fn watch_size(dir: &[u8]) -> (u64, usize) {
    let (mut bytes, mut seen, mut sids) = (0u64, 0usize, HashSet::new());
    let mut stack = vec![dir.to_vec()];
    while seen < ENTRIES_MAX
        && let Some(d) = stack.pop()
    {
        for e in util::list_dir(&d) {
            seen += 1;
            let p = util::join(&[&d, b"/", &e]);
            // one gone since the folder was read counts by its name alone
            let m = std::fs::symlink_metadata(fs::path(&p)).ok();
            if m.as_ref().is_some_and(|m| m.is_symlink()) {
                continue;
            }
            if m.as_ref().is_some_and(|m| m.is_dir()) {
                stack.push(p);
                continue;
            }
            bytes += m.filter(|m| m.is_file()).map_or(0, |m| m.len());
            if d == dir {
                sids.extend(stream_sid(&e).map(<[u8]>::to_vec));
            }
        }
    }
    (bytes, sids.len())
}

/// cmd/status.pl `_size`.
fn size(b: u64) -> String {
    let f = b as f64;
    if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{} KB", (f / 1024.0 + 0.5) as u64)
    } else if b < 1024 * 1024 * 1024 {
        format!("{:.1} MB", f / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", f / (1024.0 * 1024.0 * 1024.0))
    }
}

/// cmd/status.pl `smoke_lines` (machine-wide: `<watch>/version.json`).
pub fn smoke_lines(rc: &RunCtx) -> Vec<PStr> {
    let file = util::join(&[rc.watch().unwrap_or(b""), b"/version.json"]);
    let v = fs::read_file(&file, None)
        .and_then(|raw| jsonc::decode(&raw).ok())
        .filter(util::is_hash);
    let due = v.as_ref().and_then(|v| at(v, "smokeDue")).map(text_of);
    let Some((v, due)) = v.as_ref().zip(due.filter(|d| !d.b.is_empty())) else {
        let known = v.filter(|v| util::truthy(v.get("lastVersion")));
        let last = known.map(|v| text_or(&v, "lastVersion", ""));
        let last = last.map(|l| glue(&[&" (Claude Code ", &l, &")"]));
        return vec![glue(&[
            &"smokeDue: none",
            &last.unwrap_or_else(|| "".piece()),
        ])];
    };
    let run = match rc.ctx.store_cmd() {
        Some(s) => glue(&[&"run: ! ", &crate::rx::text(&s), &" smoke)"]),
        None => {
            "run the plugin's smoke command; its folder path holds both quote kinds, so no command line can \
             name it: store_path_unquotable)"
                .piece()
        }
    };
    vec![
        glue(&[&"smokeDue: ", &due, &" (Claude Code changed; ", &run]),
        glue(&[
            &"  the instruction text's \"next window has / lacks\" list was last reviewed for ",
            &text_or(v, "previousVersion", "the previous version"),
            &"; live smoke checks to re-run: compaction and resume delivery, the compaction nudge, background \
              subagents",
        ]),
    ]
}
