//! watch/alerts: the alert rows of a session's alerts log (plugin/helper/lib/watch/alerts.pm): reading
//! them, raising one and closing one. The delivery at a Stop (`deliver`, `text_for`, `shown_text`) is
//! not here: only the Stop hook reaches it.

use super::cache::Cache;
use super::ctx::{By, Ctx, by};
use super::io;
use crate::corelib::util;
use crate::jsonc::{self, Val};
use std::collections::{HashMap, HashSet};

/// alerts.pm's $LOG_RE: a line that can be an alert or its closing.
pub fn log_line(line: &[u8]) -> bool {
    io::has_ev(line, |ev| ev == b"alert" || ev == b"alert_closed")
}

/// The alerts written so far (alerts.pm `load_existing`).
#[derive(Clone, Debug, Default)]
pub struct Existing {
    pub ids: HashSet<Vec<u8>>,
    /// Every alert row of a rule, and those not closed.
    pub by_rule: HashMap<Vec<u8>, i64>,
    pub open_by_rule: HashMap<Vec<u8>, i64>,
    pub rows: Vec<Val>,
    /// alert_id => the reason it was closed for.
    pub closed: HashMap<Vec<u8>, Vec<u8>>,
    pub open: Vec<Val>,
    /// The rows this run raised.
    pub new: Vec<Val>,
}

/// One alert to raise.
pub struct Alert<'a> {
    pub rule: &'a str,
    pub severity: &'a str,
    pub id_parts: Vec<Option<Vec<u8>>>,
    /// None: the session's alone.
    pub key: Option<Val>,
    pub evidence: Val,
    /// None: `main`.
    pub actor: Option<Vec<u8>>,
}

/// alerts.pm `load_existing`: from a cache load, else from the alerts log.
pub fn load_existing(ctx: &Ctx, cache: Option<&Cache>) -> Existing {
    let read;
    let rows = match cache {
        Some(c) => &c.rows.alerts,
        None => {
            read = io::read_jsonl(&ctx.alerts_log(), Some(&log_line)).0;
            &read
        }
    };
    let (alerts, closed) = split_rows(rows);
    let mut e = Existing {
        closed,
        ..Existing::default()
    };
    for r in alerts {
        let id = io::word_at(&r, "alert_id");
        let rule = io::word_at(&r, "rule");
        e.ids.insert(id.clone());
        *e.by_rule.entry(rule.clone()).or_default() += 1;
        if !e.closed.contains_key(&id) {
            e.open.push(r.clone());
            *e.open_by_rule.entry(rule).or_default() += 1;
        }
        e.rows.push(r);
    }
    e
}

/// alerts.pm `split_rows`: the alert rows, and why each closed alert was closed (the first reason).
pub fn split_rows(rows: &[Val]) -> (Vec<Val>, HashMap<Vec<u8>, Vec<u8>>) {
    let (mut alerts, mut closed) = (Vec::new(), HashMap::new());
    for r in rows {
        let Some(id) = io::text_at(r, "alert_id") else {
            continue;
        };
        match io::word_at(r, "ev").as_slice() {
            b"alert" => alerts.push(r.clone()),
            b"alert_closed" => {
                let why = io::text_at(r, "reason").unwrap_or_else(|| b"closed".to_vec());
                closed.entry(id).or_insert(why);
            }
            _ => {}
        }
    }
    (alerts, closed)
}

/// alerts.pm `alert_id`: a stable id of the rule, the session and the parts.
pub fn alert_id(rule: &str, sid: Option<&[u8]>, parts: &[Option<Vec<u8>>]) -> String {
    let mut all = vec![rule.as_bytes(), sid.unwrap_or(b"")];
    all.extend(parts.iter().map(|p| p.as_deref().unwrap_or(b"")));
    let short: String = rule
        .to_ascii_lowercase()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    format!("{short}-{}", io::fnv8(&all.join(&b'|')))
}

/// alerts.pm `raise`: writes the alert unless its id exists; the id when it was written.
pub fn raise(ctx: &Ctx, ex: &mut Existing, a: Alert) -> Option<String> {
    let id = alert_id(a.rule, ctx.sid.as_deref(), &a.id_parts);
    if ex.ids.contains(id.as_bytes()) {
        return None;
    }
    let key = a.key.unwrap_or_else(|| {
        jsonc::map(vec![
            ("session_id", ctx.sid.as_deref().map_or(Val::Null, io::bstr)),
            ("actor", Val::Null),
            ("compaction_seq", Val::Null),
            ("nonce", Val::Null),
        ])
    });
    let fields = vec![
        ("alert_id", jsonc::s(&id)),
        ("rule", jsonc::s(a.rule)),
        ("severity", jsonc::s(a.severity)),
        ("key", key),
        ("evidence", a.evidence),
    ];
    let by = By {
        actor: Some(a.actor.as_deref().unwrap_or(b"main")),
        writer: None,
    };
    let row = ctx.row("alert", fields, by);
    if !ctx.write_row(&ctx.alerts_log(), &row) {
        return None;
    }
    let rule = a.rule.as_bytes().to_vec();
    ex.ids.insert(id.clone().into_bytes());
    *ex.by_rule.entry(rule.clone()).or_default() += 1;
    *ex.open_by_rule.entry(rule).or_default() += 1;
    ex.rows.push(row.clone());
    ex.open.push(row.clone());
    ex.new.push(row);
    Some(id)
}

/// alerts.pm `close_alert`: one `alert_closed` row for an open alert; whether it was written.
pub fn close_alert(ctx: &Ctx, ex: &mut Existing, r: &Val, reason: &str) -> bool {
    let Some(id) = r.get("alert_id").and_then(util::scalar).map(|p| p.b) else {
        return false;
    };
    if ex.closed.contains_key(&id) {
        return false;
    }
    let fields = vec![
        ("alert_id", io::bstr(&id)),
        ("rule", r.get("rule").cloned().unwrap_or(Val::Null)),
        ("reason", jsonc::s(reason)),
    ];
    let row = ctx.row("alert_closed", fields, by("main"));
    if !ctx.write_row(&ctx.alerts_log(), &row) {
        return false;
    }
    let same = |o: &Val| io::word_at(o, "alert_id") == id;
    if ex.open.iter().any(same)
        && let Some(n) = ex.open_by_rule.get_mut(&io::word_at(r, "rule"))
        && *n > 0
    {
        *n -= 1;
    }
    ex.open.retain(|o| !same(o));
    ex.closed.insert(id, reason.into());
    true
}
