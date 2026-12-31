//! watchexport/probes: probes.json of a bundle (plugin/helper/lib/watch/export.pm `_probes`): what the
//! logs already say of the host's capabilities, as counts and class words.

use super::transform::{boolean, object};
use crate::corelib::util;
use crate::jsonc::{self, Num, Val, map};
use crate::watch::{io, rules};
use std::collections::BTreeMap;

/// watch::alerts' $DELIVERY.
const DELIVERY: &str = "status-only";

#[derive(Default)]
struct Counts(BTreeMap<Vec<u8>, i64>);

impl Counts {
    fn add(&mut self, k: &[u8]) {
        *self.0.entry(k.to_vec()).or_default() += 1;
    }

    fn json(self) -> Val {
        object(self.0.into_iter().map(|(k, n)| (k, number(n))))
    }
}

fn number(n: i64) -> Val {
    Val::Num(Num::Iv(n))
}

/// _w: a class word (at most 32 characters), `none` for no value, else `other`.
fn word(v: Option<&Val>) -> Vec<u8> {
    let Some(v) = v.filter(|v| **v != Val::Null) else {
        return b"none".to_vec();
    };
    let ok = |b: &Vec<u8>| {
        let part = |c: &u8| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'.' | b':' | b'-')
        };
        (1..=32).contains(&b.len()) && b[0].is_ascii_lowercase() && b.iter().all(part)
    };
    let w = util::plain(v).map(|p| p.b).filter(ok);
    w.unwrap_or_else(|| b"other".to_vec())
}

/// `<1-4 digits>.<1-4>.<1-6>` as it is; else null.
fn version(v: Option<&Val>) -> Val {
    let Some(v) = v else { return Val::Null };
    let ok = util::plain(v).is_some_and(|p| {
        let parts: Vec<&[u8]> = p.b.split(|c| *c == b'.').collect();
        let n = |p: &[u8], max| (1..=max).contains(&p.len()) && p.iter().all(u8::is_ascii_digit);
        matches!(parts[..], [a, b, c] if n(a, 4) && n(b, 4) && n(c, 6))
    });
    if ok { v.clone() } else { Val::Null }
}

/// The newest smoke check.
struct Smoke<'a> {
    t: f64,
    pass: bool,
    row: &'a Val,
}

fn smoke_json(s: &Smoke) -> Val {
    let check = s.row.get("check").filter(|v| {
        util::plain(v).is_some_and(|p| {
            let part = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
            (1..=32).contains(&p.b.len()) && p.b.iter().all(part)
        })
    });
    map(vec![
        ("result", jsonc::s(if s.pass { "PASS" } else { "FAIL" })),
        ("check", check.cloned().unwrap_or(Val::Null)),
        ("version", version(s.row.get("version"))),
    ])
}

/// _probes over every row of the logs, as they were written.
pub fn probes<'a>(watch: &[u8], rows: &[&'a Val]) -> Val {
    let known = io::read_json_file(&util::join(&[watch, b"/version.json"]));
    let known = |k: &str| version(known.as_ref().and_then(|v| v.get(k)));
    let mut bound: BTreeMap<Vec<u8>, &Val> = BTreeMap::new();
    for r in rows {
        if io::word_at(r, "ev") == b"compaction_boundary"
            && let Some(n) = io::text_at(r, "nonce")
        {
            bound.entry(n).or_insert(r);
        }
    }
    let [
        mut seat,
        mut trigger,
        mut idle,
        mut source,
        mut errors,
        mut keyset,
        mut canary,
    ] = <[Counts; 7]>::default();
    let mut alive = [0, 0];
    let mut smoke: Option<Smoke<'a>> = None;
    for &r in rows {
        let ev = match r.get("ev") {
            None | Some(Val::Null) => b"compaction".to_vec(),
            Some(_) => io::word_at(r, "ev"),
        };
        match ev.as_slice() {
            b"compaction" => {
                let nonce = io::text_at(r, "nonce");
                let joined = nonce
                    .and_then(|n| bound.get(&n))
                    .map(|b| rules::join_row(r, b));
                let j = joined.as_ref().unwrap_or(r);
                seat.add(&word(r.get("seat_state")));
                trigger.add(&word(r.get("trigger")));
                match io::text_at(j, "idle").as_deref() {
                    Some(b"1") => idle.add(b"true"),
                    Some(b"0") => idle.add(b"false"),
                    _ => idle.add(&word(j.get("idle"))),
                }
                if j.get("idle_source").is_some_and(|v| *v != Val::Null) {
                    source.add(&word(j.get("idle_source")));
                }
            }
            b"watch_error" => errors.add(&word(r.get("error_class"))),
            b"postcompact" | b"precompact" => {
                let hex = |b: &Vec<u8>| {
                    b.len() == 8 && b.iter().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
                };
                if let Some(h) = io::text_at(r, "keyset_hash").filter(hex) {
                    keyset.add(&h);
                }
                let was = r.get("mod_alive_this_turn").and_then(boolean);
                if let Some(was) = was.filter(|_| ev == b"postcompact") {
                    alive[usize::from(!was)] += 1;
                }
            }
            b"version_change" | b"keyset_change" | b"trigger_unknown" | b"order_anomaly" => {
                canary.add(&ev);
            }
            b"smoke_pass" | b"smoke_fail" => {
                let ts = io::text_at(r, "ts");
                let t = ts.and_then(|t| io::parse_iso(&t)).unwrap_or(0.0);
                if smoke.as_ref().is_none_or(|s| t >= s.t) {
                    smoke = Some(Smoke {
                        t,
                        pass: ev == b"smoke_pass",
                        row: r,
                    });
                }
            }
            _ => {}
        }
    }
    map(vec![
        ("smoke", smoke.as_ref().map_or(Val::Null, smoke_json)),
        ("smokeDue", known("smokeDue")),
        ("last_version", known("lastVersion")),
        ("canaries", canary.json()),
        ("seat_state", seat.json()),
        (
            "mod_alive",
            map(vec![("yes", number(alive[0])), ("no", number(alive[1]))]),
        ),
        ("keyset_hashes", keyset.json()),
        ("triggers", trigger.json()),
        ("idle", idle.json()),
        ("idle_source", source.json()),
        ("output_path_source", Val::Null),
        ("runtime_trailer_active", Val::Null),
        ("alert_delivery", jsonc::s(DELIVERY)),
        ("watch_error_classes", errors.json()),
    ])
}
