//! watchexport/verify: `report verify` (plugin/helper/lib/watch/export.pm `verify_zip`,
//! `_section_id_problems`): whether a bundle is one the export could have made: known names only, the
//! files the manifest lists with their sizes and hashes, session text only with its flag, no path,
//! address or secret, and section ids of one kind.

use super::build::SCHEMA_SUFFIX;
use super::bundle::{self, Read};
use super::identity::FIXED;
use super::scan::{self, Scanner};
use super::schema::{self, CONTENT, How};
use crate::corelib::util;
use crate::jsonc::Val;
use crate::watch::spec::{self, Lit, lit};
use crate::watch::{files, io};
use std::collections::{BTreeMap, BTreeSet};

/// @PATTERN_CLASSES: what no file with checked values holds.
static PATHS: Lit = Lit::new(|| {
    lit(
        "",
        r"(?:/U[s]ers/|/h[o]me/|/private/|/var/folders/|[A-Za-z]:\\\\)",
    )
});
static EMAIL: Lit = Lit::new(|| lit("", r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+\.[A-Za-z0-9.-]+"));
static URL: Lit = Lit::new(|| lit("i", r#"[a-z][a-z0-9+.-]*://[^\s"/]+"#));

type Data = BTreeMap<Vec<u8>, Vec<u8>>;

struct Problems(Vec<Vec<u8>>);

impl Problems {
    /// `what`, and the name or text it is about.
    fn add(&mut self, what: &str, of: &[u8]) {
        self.0.push([what.as_bytes(), of].concat());
    }
}

/// `rows/<12 hex>.jsonl`.
fn rows_name(n: &[u8]) -> bool {
    let id = n.strip_prefix(b"rows/");
    id.and_then(|n| n.strip_suffix(b".jsonl"))
        .is_some_and(schema::is_hash12)
}

/// The entries: each name, and what is wrong with it. The bytes by name, and the names of each kind.
fn entries(l: Vec<Read>, p: &mut Problems) -> (Data, BTreeMap<&'static str, Vec<Vec<u8>>>) {
    let mut data = Data::new();
    let mut content: BTreeMap<&'static str, Vec<Vec<u8>>> = BTreeMap::new();
    for e in l {
        let n = e.name;
        let kind = schema::content_kind(&n);
        if let Some(k) = kind {
            content.entry(k).or_default().push(n.clone());
        }
        let known = FIXED.iter().any(|f| f.as_bytes() == n) || kind.is_some() || rows_name(&n);
        if !bundle::safe_name(&n) || !known {
            p.add("name: ", &n);
        }
        if e.symlink {
            p.add("symlink: ", &n);
        }
        if e.encrypted {
            p.add("encrypted: ", &n);
        }
        if let Some(why) = e.error {
            p.add("entry ", &util::join(&[&n, b": ", why.as_bytes()]));
        }
        if data.contains_key(&n) {
            p.add("duplicate: ", &n);
        }
        if let Some(d) = e.data {
            data.insert(n, d);
        }
    }
    (data, content)
}

fn digits(b: &[u8], max: usize) -> bool {
    (1..=max).contains(&b.len()) && b.iter().all(u8::is_ascii_digit)
}

/// Whether the manifest's schema is this export's, and its plugin's.
fn schema_ok(m: &Val) -> bool {
    let (schema, plugin) = (io::text_at(m, "schema"), io::text_at(m, "plugin"));
    let (Some(s), Some(plugin)) = (schema, plugin) else {
        return false;
    };
    let name = s.strip_suffix(SCHEMA_SUFFIX.as_bytes());
    name.is_some_and(|n| {
        let part = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
        (1..=41).contains(&n.len())
            && part(&n[0])
            && n.iter().all(|c| part(c) || *c == b'-')
            && n == plugin
    })
}

/// _section_id_problems: the ids in the rows follow the manifest's spec_version: from 2 on the fixed
/// ones, before it none of them.
fn section_ids(m: &Val, data: &Data, p: &mut Problems) {
    let version = m.get("spec_version").filter(|v| **v != Val::Null);
    let given = version.map(io::text_of);
    let fixed = match &given {
        None => false,
        Some(t) if digits(t, 4) && t.iter().any(|c| *c != b'0') => {
            t.iter().fold(0, |n, c| n * 10 + u32::from(c - b'0')) >= 2
        }
        Some(_) => return p.add("manifest: spec_version", b""),
    };
    let wrong = |id: &[u8]| !schema::section_kept(id) && schema::section_id(id) != fixed;
    for (name, d) in data.iter().filter(|(n, _)| n.starts_with(b"rows/")) {
        let lines = d.split(|c| *c == b'\n');
        let bad = lines.filter_map(io::decode).any(|r| {
            let ev = io::text_at(&r, "ev").unwrap_or_default();
            let fields = schema::heading_fields(&ev).into_iter();
            fields.into_iter().any(|(f, how)| match (how, r.get(f)) {
                (How::Key, Some(Val::Map(kv))) => kv.iter().any(|(k, _)| wrong(&k.b)),
                (How::Key, _) | (_, None) => false,
                (How::Value, Some(Val::Arr(l))) => {
                    let ids = l.iter().filter_map(util::plain);
                    ids.into_iter().any(|id| wrong(&id.b))
                }
                (How::Value, Some(v)) => util::plain(v).is_some_and(|id| wrong(&id.b)),
            })
        });
        if bad {
            let what: &[u8] = if fixed {
                b" holds an id that is not a fixed section id"
            } else {
                b" holds a fixed section id"
            };
            let sv = given.as_deref().unwrap_or(b"none");
            let text = [name, what, b" (manifest spec_version ", sv, b")"].concat();
            p.add("section ids: ", &text);
        }
    }
}

/// verify_zip: what is wrong with a bundle; nothing when it is valid.
pub fn problems(z: &[u8], scan: &mut Scanner) -> Vec<Vec<u8>> {
    let mut p = Problems(Vec::new());
    let (read, error) = bundle::unzip(z);
    if let Some(e) = error {
        p.add("unreadable: ", e.as_bytes());
        if e != "bad-local-header" {
            return p.0;
        }
    }
    let (data, content) = entries(read, &mut p);
    let manifest = data.get(&b"manifest.json"[..]).and_then(|d| io::decode(d));
    let Some(m) = manifest.filter(util::is_hash) else {
        p.add("manifest: missing or not JSON", b"");
        return p.0;
    };
    // session text only with its kind's own flag, and as many files as the manifest says
    let mut with = BTreeSet::new();
    for (kind, flag) in CONTENT {
        let have = content.get(kind).map_or(&[][..], |l| l);
        let count = format!("{kind}_n");
        if schema::content_allowed(&m, kind) {
            with.insert(*kind);
            let n = io::text_at(&m, &count).filter(|n| digits(n, 6));
            let n = n.map(|n| n.iter().fold(0, |n, c| n * 10 + usize::from(c - b'0')));
            if n != Some(have.len()) {
                p.add("manifest: ", count.as_bytes());
            }
        } else {
            for n in have {
                p.add(&format!("{kind} without {flag}: "), n);
            }
        }
    }
    section_ids(&m, &data, &mut p);
    if !schema_ok(&m) {
        p.add("manifest: schema", b"");
    }
    let mut listed = BTreeSet::new();
    if let Some(Val::Arr(l)) = m.get("files") {
        for f in l.iter().filter(|f| util::is_hash(f)) {
            let Some(name) = f.get("name").filter(|n| **n != Val::Null) else {
                continue;
            };
            let name = io::text_of(name);
            listed.insert(name.clone());
            let Some(d) = data.get(&name) else {
                p.add("missing: ", &name);
                continue;
            };
            let sha = io::text_at(f, "sha256");
            if sha.is_none_or(|s| s != files::sha256_hex(d).as_bytes()) {
                p.add("sha256: ", &name);
            }
            let bytes = f.get("bytes").filter(|b| **b != Val::Null);
            if bytes.is_none_or(|b| io::number(b) != d.len() as f64) {
                p.add("bytes: ", &name);
            }
        }
    }
    for n in data.keys() {
        if n != b"manifest.json" && n != b"README.txt" && !listed.contains(n) {
            p.add("not in manifest: ", n);
        }
    }
    for (n, d) in &data {
        // a summary or a handoff the user added holds paths and addresses; its secrets still count
        if !schema::content_kind(n).is_some_and(|k| with.contains(k)) {
            for (id, re) in [("abs-path", &PATHS), ("email", &EMAIL), ("url", &URL)] {
                // a search that ended without an answer is no clean file
                let _ = spec::gave_up();
                if re.is(d) || spec::gave_up() {
                    p.add(&format!("pattern {id}: "), n);
                }
            }
        }
        let hits = scan.hits(&scan::text_of(n, d));
        if !hits.is_empty() {
            p.add("secret ", &[&hits.join(&b","[..]), &b": "[..], n].concat());
        }
    }
    p.0
}
