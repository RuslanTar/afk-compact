//! watchexport/scan: the secret scan of an exported file (plugin/helper/lib/watch/export.pm `scan_text`,
//! `secret_hits`): core's rules and the user's, in doubt a hit. `report` has no session, so a user's
//! pattern that is stopped leaves no row and no marker, as in Perl.

use crate::corelib::rc::RunCtx;
use crate::corelib::settings_rules::Extra;
use crate::corelib::user_secrets::user_spans;
use crate::corelib::userre::UserRe;
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::secrets::{self, Rules, UserSpans};
use crate::watch::io;
use std::sync::Arc;

/// userre's $RESERVE_S{manifest}: the user's patterns get so many seconds of their own for it.
const MANIFEST_S: f64 = 2.0;

pub struct Scanner {
    /// None: the spec's rules cannot be read, and nothing is clean.
    rules: Option<Rules>,
    extra: Arc<Extra>,
    user: UserRe,
}

impl Scanner {
    pub fn new(rc: &RunCtx) -> Scanner {
        let rules = rc.spec.as_ref().ok().and_then(|s| s.secret_rules().ok());
        Scanner {
            rules,
            extra: Arc::clone(&rc.extra),
            user: UserRe::for_sub("report"),
        }
    }

    /// secret_hits: the rules that hit, in their order; `scan-error` when there was no scan.
    pub fn hits(&mut self, text: &[u8]) -> Vec<Vec<u8>> {
        let Some(rules) = &self.rules else {
            return vec![b"scan-error".to_vec()];
        };
        if text.is_empty() {
            return Vec::new();
        }
        let text = Arc::new(PStr::bytes(text));
        let x = &self.extra;
        let user = if x.rules.is_empty() && x.unsupported.is_empty() {
            UserSpans::default()
        } else {
            user_spans(&mut self.user, &mut (), x, None, &text)
        };
        let hits = secrets::scan_with(rules, &text, &user).into_iter();
        hits.map(|h| util::plain(&h.id).map_or(h.rule.into_bytes(), |p| p.b))
            .collect()
    }

    /// The manifest is scanned last: the files may have spent the time the user's patterns have (U-06).
    pub fn manifest_hits(&mut self, text: &[u8]) -> Vec<Vec<u8>> {
        let mut user = std::mem::take(&mut self.user);
        let hits = user.reserve(MANIFEST_S, |user| {
            std::mem::swap(&mut self.user, user);
            let hits = self.hits(text);
            std::mem::swap(&mut self.user, user);
            hits
        });
        self.user = user;
        hits
    }
}

/// scan_text: what the scan reads of a staged file: a JSON file's values and the keys below its top
/// level, one a line (the fields' names are the schema's own, and a rule for `key: value` would hit
/// them); any other file, and one that does not parse, as it is.
pub fn text_of(name: &[u8], data: &[u8]) -> Vec<u8> {
    let lines = name.ends_with(b".jsonl");
    if !lines && !name.ends_with(b".json") {
        return data.to_vec();
    }
    let mut out = Vec::new();
    let parts: Vec<&[u8]> = if lines {
        data.split(|c| *c == b'\n').collect()
    } else {
        vec![data]
    };
    for l in parts {
        if l.iter().all(|c| io::space(*c)) {
            continue;
        }
        let Some(v) = io::decode(l) else {
            return data.to_vec();
        };
        values(&v, 0, &mut out);
    }
    if out.is_empty() {
        out.push(b'\n');
    }
    out
}

fn values(v: &Val, depth: usize, out: &mut Vec<u8>) {
    let mut add = |b: &[u8]| {
        out.extend(b);
        out.push(b'\n');
    };
    match v {
        Val::Null => {}
        Val::Arr(l) => l.iter().for_each(|x| values(x, depth + 1, out)),
        Val::Map(kv) | Val::Obj(kv) => {
            let mut kv: Vec<&(PStr, Val)> = kv.iter().collect();
            kv.sort_by(|a, b| a.0.b.cmp(&b.0.b));
            for (k, x) in kv {
                if depth > 0 {
                    out.extend(&k.b);
                    out.push(b'\n');
                }
                values(x, depth + 1, out);
            }
        }
        v => add(&io::text_of(v)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corelib::settings_rules::secret_extra;

    /// A user's pattern with no time left is a hit, never a clean file; the manifest has time of its own;
    /// with no rules nothing is clean.
    #[test]
    fn in_doubt_a_hit() {
        let doc = br#"{"secret_rules":[{"id":"own","re":"abc","class":"HARD"}]}"#;
        let mut s = Scanner {
            rules: Some(secrets::rules_from_spec(&crate::jsonc::decode(doc).unwrap()).unwrap()),
            extra: Arc::new(secret_extra(&crate::jsonc::s("HARD:xy+z"))),
            user: UserRe::default(),
        };
        let ids = |l: Vec<Vec<u8>>| String::from_utf8(l.join(&b","[..])).unwrap();
        assert_eq!(ids(s.hits(b"1 abc xyyz")), "own,user-hard-1");
        assert_eq!(ids(s.hits(b"clean")), "");
        s.user.limits(1.0, 0.0, None);
        assert_eq!(ids(s.hits(b"clean too")), "regex-timeout");
        assert_eq!(ids(s.manifest_hits(b"a clean manifest")), "");
        assert_eq!(ids(s.manifest_hits(b"xyz")), "user-hard-1");
        assert_eq!(ids(s.hits(b"clean again")), "regex-timeout");
        s.rules = None;
        assert_eq!(ids(s.hits(b"")), "scan-error");
    }

    #[test]
    fn a_json_file_is_read_as_its_values() {
        let t = |n: &str, d: &str| String::from_utf8(text_of(n.as_bytes(), d.as_bytes())).unwrap();
        assert_eq!(
            t("a.json", "{\"b\":{\"k\":[1,\"x\\ny\"]},\"a\":null}"),
            "k\n1\nx\ny\n"
        );
        assert_eq!(t("a.jsonl", "{\"a\":1}\n\n{\"a\":true}\n"), "1\n1\n");
        assert_eq!(t("a.jsonl", "{\"a\":1}\n{"), "{\"a\":1}\n{");
        assert_eq!(t("a.md", "{\"a\":1}"), "{\"a\":1}");
        assert_eq!(t("a.json", "null"), "\n");
    }
}
