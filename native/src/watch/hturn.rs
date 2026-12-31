//! watch/hturn: the handoff turns the plugin submitted, as their files say it
//! (plugin/helper/lib/watch/hturn.pm): which plugin row in a transcript is such a submit, and which turn
//! a halted continue got. Read only.

use super::ctx::Ctx;
use super::io;
use crate::corelib::util;
use crate::plat::fs;

/// How long after its opening a turn's submit row can come, and the clock skew before it.
const SUBMIT_AFTER_S: f64 = 300.0;
const SKEW_S: f64 = 5.0;
/// How far after a halted continue a handoff turn may open.
pub const OPEN_AFTER_ROW_S: f64 = 120.0;
/// The turns that never follow a continue.
const OPTIONAL: [&[u8]; 2] = [b"precompact", b"idle"];

/// One record of handoff-turn/.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub ht: String,
    /// Epoch seconds.
    pub opened: f64,
    pub reason: Option<Vec<u8>>,
    pub published: bool,
}

/// This session's records, oldest first (hturn.pm `records`): read once per call and passed on.
#[derive(Clone, Debug, Default)]
pub struct Turns(pub Vec<Record>);

impl Turns {
    pub fn load(ctx: &Ctx) -> Turns {
        let dir = ctx.in_dir(b"handoff-turn");
        let at = |name: &[u8]| util::join(&[&dir, b"/", name]);
        let mut out = Vec::new();
        for f in util::list_dir(&dir) {
            let Some(ht) = f
                .strip_suffix(b".json")
                .filter(|h| super::hooks::nonce_ok(h))
            else {
                continue;
            };
            let Some(j) = io::read_json_file(&at(&f)).filter(util::is_hash) else {
                continue;
            };
            let Some(opened) = io::text_at(&j, "opened_at").and_then(|t| io::parse_iso(&t)) else {
                continue;
            };
            out.push(Record {
                opened,
                reason: io::text_at(&j, "reason"),
                published: fs::path(&at(&util::join(&[ht, b".published"]))).exists(),
                ht: String::from_utf8_lossy(ht).into_owned(),
            });
        }
        out.sort_by(|a, b| a.opened.total_cmp(&b.opened).then_with(|| a.ht.cmp(&b.ht)));
        Turns(out)
    }

    /// hturn.pm `submit_for`: the turn a plugin row at `ts` submits, the latest that fits and is not
    /// `used`.
    pub fn submit_for(&self, ts: Option<f64>, used: impl Fn(&str) -> bool) -> Option<&Record> {
        let ts = ts?;
        let fits = |r: &&Record| r.opened <= ts + SKEW_S && ts - r.opened <= SUBMIT_AFTER_S;
        let mut l = self.0.iter().rev().filter(|r| !used(&r.ht));
        l.find(fits)
    }

    /// hturn.pm `opened_after`: the last-cycle turn opened for a halted continue row at `rt`.
    pub fn opened_after(&self, rt: Option<f64>) -> Option<&Record> {
        let rt = rt?;
        let own = |r: &&Record| r.reason.as_deref().is_none_or(|w| !OPTIONAL.contains(&w));
        let mut l = self.0.iter().filter(own);
        l.find(|r| r.opened >= rt - SKEW_S && r.opened <= rt + OPEN_AFTER_ROW_S)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jsonc::{self, Val};

    /// A record that lands between the sweep and the rules is not in this call, for either.
    #[test]
    fn one_reading_a_call() {
        let d = std::env::temp_dir().join(format!("store-hturn-{}", std::process::id()));
        let sid = "0b5e7a10-1111-4222-8333-444455556666";
        let turns = d.join(sid).join("handoff-turn");
        std::fs::create_dir_all(&turns).unwrap();
        let put = |ht: &str| {
            let text = "{\"opened_at\":\"2026-10-21T14:00:00.000+03:00\"}";
            std::fs::write(turns.join(format!("{ht}.json")), text).unwrap();
        };
        put("0123abcd");
        let given = jsonc::map(vec![
            ("sid", jsonc::s(sid)),
            ("watch", jsonc::s(d.to_str().unwrap())),
            ("now", Val::Null),
        ]);
        let ctx = Ctx::of_perl(&given);
        let first = ctx.handoffs().clone();
        put("0123abce");
        assert_eq!((first.0.len(), ctx.handoffs().0.len()), (1, 1));
        assert_eq!(Turns::load(&ctx).0.len(), 2);
        assert_eq!(ctx.of_session(sid.as_bytes()).handoffs().0.len(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
