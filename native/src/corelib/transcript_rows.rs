//! transcript_rows: the facts `reconcile` reads from a transcript's rows
//! (plugin/helper/lib/transcript.pm boundary, idle_prefixes, idle_notice, summary_facts). Only ids,
//! counts, flags and times leave this module; text is read in memory.

use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::watch::io::find;

/// A compact_boundary row.
#[derive(Clone, Debug, PartialEq)]
pub struct Boundary {
    pub uuid: Val,
    /// 0 when the row has no time that reads.
    pub epoch: f64,
    pub trigger: Val,
    pub pre: Val,
    pub post: Val,
    pub duration_ms: Val,
    pub precomputed: bool,
    /// Null when it is no plain value.
    pub version: Val,
}

fn row(line: &[u8]) -> Option<Val> {
    jsonc::decode(line).ok().filter(util::is_hash)
}

/// `$v->{key}`, null when it is not there.
fn at(v: Option<&Val>, key: &str) -> Val {
    v.and_then(|v| v.get(key)).cloned().unwrap_or(Val::Null)
}

fn is(v: &Val, key: &str, word: &str) -> bool {
    v.get(key)
        .and_then(util::scalar)
        .is_some_and(|p| util::is(&p, word))
}

/// transcript::boundary.
pub fn boundary(line: &[u8]) -> Option<Boundary> {
    find(line, b"compact_boundary")?;
    let j = row(line).filter(|j| is(j, "subtype", "compact_boundary"))?;
    let m = j.get("compactMetadata").filter(|m| util::is_hash(m));
    Some(Boundary {
        uuid: at(Some(&j), "uuid"),
        epoch: util::epoch_of(j.get("timestamp")).unwrap_or(0.0),
        trigger: at(m, "trigger"),
        pre: at(m, "preTokens"),
        post: at(m, "postTokens"),
        duration_ms: at(m, "durationMs"),
        precomputed: util::truthy(m.and_then(|m| m.get("precomputed"))),
        version: j
            .get("version")
            .filter(|v| util::plain(v).is_some())
            .cloned()
            .unwrap_or(Val::Null),
    })
}

/// How a native idle compaction's notice starts (transcript::idle_prefixes): canary-baseline.json's
/// `c8.idle_prefixes`, else the literals. In the order Perl tries them.
#[derive(Clone, Debug)]
pub struct IdlePrefixes([(&'static str, PStr); 2]);

impl IdlePrefixes {
    pub fn load(ctx: &Ctx) -> IdlePrefixes {
        let raw = fs::read_file(&ctx.asset_path("canary-baseline.json"), None);
        let doc = raw.and_then(|r| jsonc::decode(&r).ok());
        let own = doc
            .as_ref()
            .and_then(|d| d.get("c8"))
            .and_then(|c| c.get("idle_prefixes"));
        let one = |k: &'static str, fallback: &str| {
            let p = own.and_then(|o| util::plain_at(o, k));
            let p = p.filter(|p| !p.b.is_empty());
            (k, p.unwrap_or_else(|| PStr::ascii(fallback)))
        };
        IdlePrefixes([
            one("notice", "Compacted while idle"),
            one(
                "return",
                "Compacted using a summary written while you were away",
            ),
        ])
    }

    /// transcript::idle_notice: `notice` or `return` for a system row that starts with a prefix.
    pub fn notice(&self, line: &[u8]) -> Option<&'static str> {
        let hit: Vec<_> = self
            .0
            .iter()
            .filter(|(_, p)| find(line, &p.b).is_some())
            .collect();
        if hit.is_empty() {
            return None;
        }
        let j = row(line).filter(|j| is(j, "type", "system"))?;
        let text = util::plain_at(&j, "content")?;
        starts_with(hit, &text)
    }

    /// sweep.pm `idle_notice`: the same of a system row's decoded text, however its JSON writes it.
    pub fn of_text(&self, text: &PStr) -> Option<&'static str> {
        starts_with(&self.0, text)
    }
}

fn starts_with<'a>(
    l: impl IntoIterator<Item = &'a (&'static str, PStr)>,
    text: &PStr,
) -> Option<&'static str> {
    let own = |(_, p): &&(&'static str, PStr)| text.key_form().starts_with(&p.key_form());
    l.into_iter().find(own).map(|(k, _)| *k)
}

/// Whether a line can be a system row at all.
pub fn may_be_system(line: &[u8]) -> bool {
    find(line, b"\"system\"").is_some()
}

/// The engine's own closing sentences of a transcript's summary row, which no copy has.
const ENGINE_TRAILERS: [&[u8]; 3] = [
    b"If you need specific details from before compaction (",
    b"Continue the conversation from where it left off without asking",
    b"The messages after this summary are the most recent messages from before compaction",
];

/// The text transcript::summary_facts reads of an isCompactSummary user row, without the engine's
/// closing sentences; None for any other row.
pub fn summary_text(line: &[u8]) -> Option<PStr> {
    find(line, b"isCompactSummary")?;
    let j = row(line).filter(|j| is(j, "type", "user"))?;
    if !util::truthy(j.get("isCompactSummary")) {
        return None;
    }
    let text = match j
        .get("message")
        .filter(|m| util::is_hash(m))?
        .get("content")?
    {
        Val::Arr(parts) => {
            let parts: Vec<PStr> = parts
                .iter()
                .filter(|p| util::is_hash(p) && is(p, "type", "text"))
                .map(|p| {
                    let t = p.get("text").and_then(util::scalar);
                    t.unwrap_or_else(|| PStr::ascii(""))
                })
                .collect();
            util::join_with("\n", &parts)
        }
        c => util::plain(c)?,
    };
    let mut lines: Vec<&[u8]> = text.b.split(|c| *c == b'\n').collect();
    while let Some(l) = lines.last() {
        let blank = || {
            let l = PStr {
                b: l.to_vec(),
                utf8: text.utf8,
            };
            !util::has_nonspace(&l)
        };
        if !ENGINE_TRAILERS.iter().any(|t| l.starts_with(t)) && !blank() {
            break;
        }
        lines.pop();
    }
    Some(PStr {
        b: lines.join(&b'\n'),
        utf8: text.utf8,
    })
}
