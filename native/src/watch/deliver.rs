//! watch/deliver: the alerts a Stop shows (plugin/helper/lib/watch/alerts.pm `deliver`, `shown_text`).

use super::alerts::Existing;
use super::ctx::Ctx;
use super::io::{self, Die};
use super::spec::Spec;
use super::values::{at, is};
use crate::corelib::util;
use crate::jsonc::{self, Val};
use crate::plat::fs;
use std::collections::HashSet;
use std::time::Instant;

/// alerts.pm's $DELIVERY.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Only the rules of [`ALWAYS`] are shown, critical ones alone.
    #[default]
    StatusOnly,
    /// Built, and off until a delivery probe passes: the test calls alone ask for it.
    SystemMessage,
}

/// What the Stop says about its reader.
#[derive(Clone, Copy, Debug, Default)]
pub struct Reader {
    /// The user's last typed message is older than five minutes.
    pub away: bool,
    /// A script reads this session: it gets nothing, and no marker is written.
    pub script: bool,
    pub mode: Mode,
}

/// alerts.pm's %ALWAYS.
const ALWAYS: [&[u8]; 2] = [b"A-30", b"A-31"];
/// The most alerts one Stop shows, and the most warnings a session gets.
const PICK: usize = 3;
const WARNINGS: usize = 3;

/// alerts.pm `shown_text`: the rule's text without a leading `<brand>: `.
fn shown_text(ctx: &Ctx, spec: &Spec, rule: &[u8]) -> Vec<u8> {
    let name = std::str::from_utf8(rule).unwrap_or("");
    let t = spec.alert_text(name).unwrap_or_else(|| rule.to_vec());
    let own = t
        .strip_prefix(ctx.brand.as_slice())
        .and_then(|r| r.strip_prefix(b":"));
    if let Some(r) = own {
        let blanks = r.iter().take_while(|c| io::space(**c)).count();
        if blanks > 0 {
            return r[blanks..].to_vec();
        }
    }
    t
}

/// alerts.pm `deliver`: the line to print, or None. Each alert shown leaves its `delivered/<id>` marker;
/// past `until` no more are picked, and those are shown at a later Stop.
pub fn deliver(
    ctx: &Ctx,
    spec: &Spec,
    ex: &Existing,
    until: Instant,
    reader: Reader,
) -> Result<Option<Vec<u8>>, Die> {
    let only = reader.mode == Mode::StatusOnly;
    let always = |rule: &[u8]| ALWAYS.contains(&rule);
    let due = |r: &Val| always(&io::word_at(r, "rule")) && is(r, "severity", "critical");
    let late = || Instant::now() >= until;
    if reader.script || only && !ex.open.iter().any(due) || late() {
        return Ok(None);
    }
    let dir = ctx.in_dir(b"delivered");
    let (mut shown, mut warned) = (HashSet::new(), 0);
    for id in util::list_dir(&dir) {
        if let Some(r) = ex.rows.iter().find(|r| io::word_at(r, "alert_id") == id) {
            shown.insert(io::word_at(r, "rule"));
            warned += usize::from(is(r, "severity", "warn"));
        }
    }
    let rank = |r: &&Val| match io::word_at(r, "severity").as_slice() {
        b"warn" => 1,
        b"info" => 2,
        _ => 0,
    };
    let mut rows: Vec<&Val> = ex.rows.iter().collect();
    rows.sort_by_key(rank);
    let mut lines = Vec::new();
    for r in rows {
        if lines.len() >= PICK || late() {
            break;
        }
        let (id, rule) = (io::word_at(r, "alert_id"), io::word_at(r, "rule"));
        let mark = util::join(&[&dir, b"/", &id]);
        if fs::path(&mark).exists() || ex.closed.contains_key(&id) {
            continue;
        }
        let severity = at(r, "severity").map_or(b"info".to_vec(), io::text_of);
        let warn = severity == b"warn";
        if severity == b"info"
            || only && !due(r)
            || warn && (warned >= WARNINGS || shown.contains(&rule))
        {
            continue;
        }
        let word: &[u8] = if reader.away { b"away\t" } else { b"shown\t" };
        let own = always(&rule);
        let text = if own {
            util::join(&[word, &rule, b"\n"])
        } else {
            Vec::new()
        };
        if !io::excl_create(&mark, &text)? {
            continue;
        }
        if reader.away && own {
            // the next prompt shows it again; without this file it does not
            let _ = io::excl_create(&ctx.in_dir(b"rulings/notice-again"), b"");
        }
        warned += usize::from(warn);
        let t = shown_text(ctx, spec, &rule);
        lines.push(util::join(&[
            &ctx.brand,
            b" watcher: ",
            &t,
            b" (",
            &id,
            b")",
        ]));
        shown.insert(rule);
    }
    if lines.is_empty() {
        return Ok(None);
    }
    lines.push(util::join(&[b"Details: /", &ctx.brand, b":status"]));
    let message = io::bstr(&lines.join(&b'\n'));
    Ok(Some(io::encode(&jsonc::map(vec![(
        "systemMessage",
        message,
    )]))))
}
