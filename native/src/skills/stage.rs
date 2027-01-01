//! stage: a stage made by `begin`, `<bucket>/.staging/<sid8>-<nonce>/` (plugin/helper/lib/skills/stage.pm).

use super::cli::End;
use super::perl::S;
use super::sctx::Sctx;
use super::sutil::{self, abs_or, abs_path, glue, str_at};
use crate::corelib::paths::Moved;
use crate::corelib::settings::Kind;
use crate::corelib::{settings, util};
use crate::jsonc::{PStr, Val};
use std::collections::BTreeSet;

/// The byte copy begin keeps of the file the unchanged ledger lines come from.
pub const LEDGER_BASE: &str = "ledger-base.md";
/// What publish has named before the save, one a line: the approvals left out, and the lines lost.
pub const APPR_TOLD: &str = "approvals-told";
pub const LOST_TOLD: &str = "ledger-lost";

/// A stage, its settings.json and the context they give.
pub struct Stage {
    pub dir: PStr,
    /// settings.json; its `bucket` in the root in force.
    pub settings: Val,
    pub ctx: Sctx,
}

/// What `begin` writes as a text, or as nothing, into a stage's settings.json.
const TEXTS: &[&str] = &[
    "session_id",
    "sid8",
    "actor",
    "nonce",
    "stem",
    "date",
    "checked_at",
    "bucket",
    "bucket_rel",
    "bucket_source",
    "repo",
    "worktree",
    "branch",
    "head",
    "work_hash",
    "cwd",
    "previous_session_id",
    "lineage_reason",
    "previous_handoff",
    "previous_kind",
    "previous_sid8",
    "previous_stamp",
    "own_previous_handoff",
    "queue_lane",
    "queue_mode",
    "handoff_ht",
    "slug",
    "mode",
    "mode_reason",
    "gsd_state",
    "identity_degraded",
    "acuity_floor",
];

/// Whether a stage's settings.json holds only keys that `begin` writes (this version's or an older one's), each
/// with a value of its type or none. `begin` and `publish` read no other one: the whole call is Perl's then, before
/// anything is written. So a key that is not here cannot be read from a stage, and a new one must be put here.
/// It is asked of the file's text: a decoded stage has numbers where true and false stood, which no `begin` writes.
pub fn as_begun(raw: &[u8]) -> bool {
    fn each(v: &Val, ok: impl Fn(&str, &Val) -> bool) -> bool {
        match v {
            Val::Map(kv) => {
                (kv.iter()).all(|(k, v)| std::str::from_utf8(&k.b).is_ok_and(|k| ok(k, v)))
            }
            v => matches!(v, Val::Null),
        }
    }
    let text = |v: &Val| matches!(v, Val::Null | Val::Str(_));
    let number = |v: &Val| matches!(v, Val::Null | Val::Num(_));
    let ids = |v: &Val| match v {
        Val::Arr(l) => l.iter().all(|v| matches!(v, Val::Str(_))),
        v => matches!(v, Val::Null),
    };
    let file = |k: &str, v: &Val| match k {
        "path" | "sha256" => text(v),
        "epoch" => number(v),
        "ids" => ids(v),
        _ => false,
    };
    // Perl writes a number with an exponent, or of more than 16 digits, as a text
    let long = |v: &Val| match v {
        Val::Str(p) => std::str::from_utf8(&p.b).is_ok_and(|t| t.parse::<f64>().is_ok()),
        _ => false,
    };
    let setting = |k: &str, v: &Val| {
        settings::key(k).is_some_and(|k| match k.kind {
            Kind::Num => number(v) || long(v),
            Kind::Bool => number(v),
            Kind::Dir | Kind::File | Kind::Str => text(v),
        })
    };
    sutil::json_typed(raw).is_some_and(|s| {
        each(&s, |k, v| match k {
            "v" => number(v),
            "settings" => each(v, setting),
            "ledger_base" | "ledger_copy" => each(v, file),
            k => TEXTS.contains(&k) && text(v),
        })
    })
}

/// skills::stage::open_stage for the command `sub`: the stage must be `<bucket>/.staging/<sid8>-<nonce>`
/// of the bucket its settings name.
///
/// A stage begun while the store was still the old default root, ~/.claude/handoffs, goes on in the
/// root in force: its bucket is the same `<repo>/<bucket>` there, and only its own folder stays.
pub fn open_stage(sub: &'static str, dir: Option<&PStr>) -> Result<Stage, End> {
    let none = || End::refuse("no-stage");
    let dir = dir.filter(|d| !d.b.is_empty());
    let dir = dir.ok_or_else(|| End::usage("--stage is required"))?;
    let dir = S(abs_or(dir)).with(r"/+\z", "", "");
    if !sutil::is_dir(&dir.0) || !dir.m(r"/\.staging/[0-9a-z]+-[0-9a-f]{8}\z", "") {
        return Err(none());
    }
    let dir = dir.0;
    let raw = sutil::read_file(&glue(&[&dir, &"/settings.json"]), Some(262_144));
    let raw = raw.ok_or_else(none)?;
    let s = sutil::json_decode(&raw);
    let mut s = s.filter(util::is_hash).ok_or_else(none)?;
    if false && sub == "publish" && !as_begun(&raw) {
        return Err(End::Perl);
    }
    let sid = str_at(&s, "session_id").filter(|_| util::truthy(s.get("session_id")));
    let sid = sid.ok_or_else(none)?;
    let bucket = util::plain_at(&s, "bucket").and_then(|b| abs_path(&b));
    let bucket = bucket.ok_or_else(none)?;
    let word = |k: &str| str_at(&s, k).unwrap_or_else(|| PStr::ascii(""));
    let name = glue(&[&word("sid8"), &"-", &word("nonce")]);
    let above = sutil::dirname(&sutil::dirname(&dir));
    if !util::eq(&bucket, &above) || !util::eq(&sutil::basename(&dir), &name) {
        return Err(none());
    }
    let mut flags: Vec<(&'static str, PStr)> = Vec::new();
    let given = s.get("settings").filter(|v| util::truthy(Some(v)));
    if let Some(v) = given {
        crate::corelib::gsd::object(v).map_err(|e| End::Die(util::text(e.as_bytes())))?;
    }
    if let Some(Val::Map(kv) | Val::Obj(kv)) = given {
        for (k, v) in kv {
            let key = std::str::from_utf8(&k.b).ok().and_then(settings::key);
            if let (Some(key), Some(v)) = (key, util::plain(v)) {
                flags.push((key.name, v));
            }
        }
    }
    let open = |without: Option<&str>| {
        let l: Vec<_> = flags
            .iter()
            .filter(|(k, _)| Some(*k) != without)
            .map(|(k, v)| (*k, Some(v)))
            .collect();
        Sctx::new(sub, &l)
    };
    // the settings as they read now, without the stage's root, say whether the old root is read
    let mut moved: Option<(Sctx, PStr)> = None;
    let root = flags.iter().find(|(k, _)| *k == "handoff_root");
    let old = abs_path(&PStr::ascii(Moved::Handoff.legacy()));
    let given = root.and_then(|(_, v)| abs_path(v));
    if let (Some(a), Some(old)) = (given, old)
        && util::eq(&a, &old)
    {
        let c = open(Some("handoff_root"))?;
        let b = c.legacy_path.as_ref().and_then(abs_path);
        if !a.b.is_empty() && b.is_some_and(|b| util::eq(&a, &b)) {
            moved = Some((c, a));
        }
    }
    let mut ctx = match moved {
        None => open(None)?,
        Some((c, was)) => {
            let now = abs_or(&c.root);
            if let Some(rest) = super::store_lists::under(&bucket, &was)
                && !util::eq(&now, &was)
            {
                let b = glue(&[&now, &"/", &rest]);
                super::pins::set(&mut s, "bucket", Val::Str(b));
            }
            c
        }
    };
    ctx.set_sid(&sid);
    Ok(Stage {
        dir,
        settings: s,
        ctx,
    })
}

/// skills::stage::printed_times: every stamp the helper printed for this stage, whole.
pub fn printed_times(dir: &PStr, s: &Val) -> BTreeSet<S> {
    let first = str_at(s, "checked_at").filter(|_| util::truthy(s.get("checked_at")));
    let mut out: BTreeSet<S> = first.into_iter().map(S).collect();
    let log = sutil::read_text(&glue(&[dir, &"/stamps.log"]), None);
    let log = S(log.unwrap_or_else(|| PStr::ascii("")));
    for l in log.lines() {
        if let Some(i) = l.0.b.iter().position(|&c| c == b'\t') {
            out.insert(l.rest(i + 1));
        }
    }
    out
}

/// skills::stage::evidence_rows: what `evidence` recorded for this stage.
pub fn evidence_rows(dir: &PStr) -> Vec<Val> {
    let raw = sutil::read_file(&glue(&[dir, &"/evidence.jsonl"]), None).unwrap_or_default();
    let rows = util::split(&raw, b'\n').into_iter();
    rows.filter_map(sutil::json_decode)
        .filter(util::is_hash)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_begin_writes() {
        let of = |t: &str| as_begun(t.as_bytes());
        let others = [
            "null",
            "\"x\"",
            "7",
            "[]",
            "{}",
            "[\"x\"]",
            "[null]",
            "{\"x\":1}",
            "[{}]",
            "true",
            "false",
            "\"1e+25\"",
        ];
        // the key, and which of the others it may be
        let mut keys: Vec<(String, &[usize])> = TEXTS
            .iter()
            .map(|k| (format!("\"{k}\":@"), &[0, 1, 11][..]))
            .collect();
        for (k, may) in [
            ("\"v\":@", &[0, 2][..]),
            ("\"more\":@", &[]),
            ("\"settings\":@", &[0, 4, 7]),
            ("\"settings\":{\"any\":@}", &[]),
            ("\"settings\":{\"stall_min\":@}", &[0, 2, 11]),
            ("\"settings\":{\"triggers\":@}", &[0, 2]),
            ("\"settings\":{\"handoff_root\":@}", &[0, 1, 11]),
            ("\"settings\":{\"queue_cmd\":@}", &[0, 1, 11]),
            ("\"settings\":{\"ticket_pattern\":@}", &[0, 1, 11]),
            ("\"ledger_base\":@", &[0, 4]),
            ("\"ledger_copy\":@", &[0, 4]),
            ("\"ledger_base\":{\"path\":@}", &[0, 1, 11]),
            ("\"ledger_copy\":{\"path\":@}", &[0, 1, 11]),
            ("\"ledger_base\":{\"sha256\":@}", &[0, 1, 11]),
            ("\"ledger_base\":{\"epoch\":@}", &[0, 2]),
            ("\"ledger_base\":{\"ids\":@}", &[0, 3, 5]),
            ("\"ledger_base\":{\"more\":@}", &[]),
        ] {
            keys.push((k.into(), may));
        }
        for (k, may) in keys {
            for (i, o) in others.iter().enumerate() {
                let t = format!("{{{}}}", k.replace('@', o));
                assert_eq!(of(&t), may.contains(&i), "{t}");
            }
        }
    }
}
