//! store_lists: what the handoff tree holds (plugin/helper/lib/skills/store.pm): its buckets, the documents
//! of one, a repository's exports, the drafts; and a manifest's line.

use super::core_calls;
use super::perl::S;
use super::sctx::Sctx;
use super::stamps::files_ending;
use super::store::{self, Doc, Row};
use super::sutil::{self, abs_or, abs_path, glue, iso_to_epoch, list_dir, str_at};
use crate::corelib::{spelled, util};
use crate::jsonc::{PStr, Val};
use std::ops::{Deref, DerefMut};

/// `index($path, "$dir/") == 0`: what is behind it.
pub fn under(path: &PStr, dir: &PStr) -> Option<PStr> {
    let dir = glue(&[dir, &"/"]);
    let n = util::length(&dir);
    if !util::eq(&util::head(path, n), &dir) {
        return None;
    }
    let p = S(path.clone());
    Some(p.rest(p.offset(n)).0)
}

fn no_slash(p: &PStr) -> PStr {
    S(p.clone()).with(r"/+\z", "", "").0
}

fn shown(n: &PStr) -> bool {
    !n.b.starts_with(b".")
}

/// skills::store::repos: the repo folders of a root.
pub fn repos(root: &PStr) -> Vec<PStr> {
    let l = list_dir(root).into_iter();
    l.filter(|n| shown(n) && sutil::is_dir(&glue(&[root, &"/", n])))
        .collect()
}

/// skills::store::buckets: the bucket folders of a repo in one root.
pub fn buckets(root: &PStr, repo: &PStr) -> Vec<PStr> {
    let base = glue(&[root, &"/", repo]);
    let l = repos(&base).into_iter();
    l.map(|n| glue(&[&base, &"/", &n])).collect()
}

/// skills::store::read_buckets: of a repo in every read root.
pub fn read_buckets(c: &Sctx, repo: &PStr) -> Vec<PStr> {
    let roots = c.read_roots().into_iter();
    roots.flat_map(|r| buckets(r, repo)).collect()
}

/// skills::store::read_repos: (root, repo) of every read root.
pub fn read_repos(c: &Sctx) -> Vec<(PStr, PStr)> {
    let roots = c.read_roots().into_iter();
    roots
        .flat_map(|r| repos(r).into_iter().map(|n| (r.clone(), n)))
        .collect()
}

/// skills::store::twin_buckets: the folders with the same `<repo>/<bucket>` name in every read root, the
/// given one first; one under no read root alone.
pub fn twin_buckets(c: &Sctx, bucket: &PStr) -> Vec<PStr> {
    let bucket = c.follow(bucket);
    let b = abs_or(&bucket);
    let roots = c.read_roots();
    let rel = roots.iter().find_map(|r| under(&b, &abs_or(r)));
    let mut out = vec![bucket];
    if let Some(rel) = rel {
        let all = roots.iter().map(|r| glue(&[*r, &"/", &rel]));
        out.extend(all.filter(|p| sutil::is_dir(p) && !util::eq(&abs_or(p), &b)));
    }
    out
}

/// skills::store::bucket_key: the folder's path below the read root that holds it, else its own.
pub fn bucket_key(c: &Sctx, bucket: &PStr) -> PStr {
    let b = abs_or(bucket);
    let mut roots = c.read_roots().into_iter();
    roots
        .find_map(|r| under(&b, &no_slash(&abs_or(r))))
        .unwrap_or(b)
}

/// skills::store::in_store: the file's real path lies under a read root.
pub fn in_store(c: &Sctx, path: &PStr) -> bool {
    let Some(p) = abs_path(path) else {
        return false;
    };
    let mut roots = c.read_roots().into_iter().filter_map(abs_path);
    roots.any(|r| under(&p, &no_slash(&r)).is_some())
}

/// A document of a bucket, with where it was found.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub doc: Doc,
    pub bucket: PStr,
    /// A saved compaction summary, in `compact/`.
    pub is_copy: bool,
    /// `repo:<label>` of a repository's export.
    pub source: Option<PStr>,
    pub export_root: Option<PStr>,
    /// The export of this private document.
    pub export_path: Option<PStr>,
}

impl Deref for Listed {
    type Target = Doc;
    fn deref(&self) -> &Doc {
        &self.doc
    }
}

impl DerefMut for Listed {
    fn deref_mut(&mut self) -> &mut Doc {
        &mut self.doc
    }
}

/// `sort { ($b->{epoch} // 0) <=> ($a->{epoch} // 0) }`.
pub fn newest_first(l: &mut [Listed]) {
    l.sort_by_key(|d| std::cmp::Reverse(d.doc.epoch.unwrap_or(0)));
}

/// skills::store::docs_in: the handoffs of a bucket, with `compact` its copies too; the newest first.
pub fn docs_in(bucket: &PStr, compact: bool) -> Vec<Listed> {
    let mut paths = files_ending(bucket, ".md");
    if compact {
        for sub in ["compact", "compact/subagents", "compact/unattributed"] {
            paths.extend(files_ending(&glue(&[bucket, &"/", &sub]), ".md"));
        }
    }
    let mut out: Vec<Listed> = paths
        .iter()
        .filter_map(|p| {
            Some(Listed {
                doc: store::read_doc(p)?,
                bucket: bucket.clone(),
                is_copy: p.b.windows(9).any(|w| w == b"/compact/"),
                source: None,
                export_root: None,
                export_path: None,
            })
        })
        .collect();
    newest_first(&mut out);
    out
}

/// skills::store::is_handoff.
pub fn is_handoff(d: &Doc) -> bool {
    d.parsed.is("kind", "handoff")
}

/// skills::store::imported: a private copy of a repository's export; its recipes are not local.
pub fn imported(d: &Doc) -> bool {
    d.parsed
        .get("imported_from")
        .is_some_and(|v| !v.b.is_empty())
}

/// skills::store::is_export.
pub fn is_export(d: &Doc) -> bool {
    d.parsed.is("export", "repo")
}

/// skills::store::export_buckets: the topic folders under a repository's export root, no link followed.
pub fn export_buckets(top: &PStr, root: &PStr) -> Vec<PStr> {
    let base = glue(&[top, &"/", root]);
    if !sutil::is_dir(&base) || sutil::is_link(&base) {
        return Vec::new();
    }
    let l = list_dir(&base).into_iter().filter(shown);
    l.map(|n| glue(&[&base, &"/", &n]))
        .filter(|p| !sutil::is_link(p) && sutil::is_dir(p))
        .collect()
}

/// skills::store::export_docs: the exports of a repository's root.
pub fn export_docs(top: &PStr, root: &PStr, label: &PStr) -> Vec<Listed> {
    let mut out = Vec::new();
    for b in export_buckets(top, root) {
        for mut d in docs_in(&b, false) {
            if is_handoff(&d) && is_export(&d) && !sutil::is_link(&d.path) {
                d.source = Some(glue(&[&"repo:", label]));
                d.export_root = Some(glue(&[top, &"/", root]));
                out.push(d);
            }
        }
    }
    out
}

/// The nonce and the session of a document; None when one is missing (or "0").
fn twin_key(d: &Doc) -> (Vec<u8>, bool) {
    let at = |k: &str| d.parsed.get(k).cloned();
    let (n, s) = (at("nonce"), at("session_id"));
    let on = |v: &Option<PStr>| v.as_ref().is_some_and(|v| !v.b.is_empty() && v.b != b"0");
    let full = on(&n) && on(&s);
    let empty = || PStr::ascii("");
    let k = glue(&[&n.unwrap_or_else(empty), &"\t", &s.unwrap_or_else(empty)]);
    (k.key_form().into_owned(), full)
}

/// skills::store::dedupe_exports: the exports with no private twin (the same nonce and session); a
/// twin keeps its export's path.
pub fn dedupe_exports(private: &mut [Listed], exports: Vec<Listed>) -> Vec<Listed> {
    let keys: Vec<Option<Vec<u8>>> = private
        .iter()
        .map(|d| Some(twin_key(d)).filter(|(_, full)| *full).map(|(k, _)| k))
        .collect();
    let mut rest = Vec::new();
    for x in exports {
        let (k, _) = twin_key(&x);
        match keys.iter().position(|o| o.as_ref() == Some(&k)) {
            Some(i) => {
                private[i].export_path.get_or_insert(x.doc.path);
            }
            None => rest.push(x),
        }
    }
    rest
}

/// A draft in `<bucket>/.staging/` that was refused or never published.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub path: PStr,
    pub stage: PStr,
    pub date: Option<PStr>,
    pub sid: Option<PStr>,
    pub epoch: i64,
}

/// skills::store::drafts_in, the newest first.
pub fn drafts_in(bucket: &PStr) -> Vec<Draft> {
    let dir = glue(&[bucket, &"/.staging"]);
    let mut out = Vec::new();
    for e in list_dir(&dir) {
        let stage = glue(&[&dir, &"/", &e]);
        let path = glue(&[&stage, &"/body.md"]);
        let done = sutil::exists(&glue(&[&stage, &"/published"]));
        if !sutil::is_dir(&stage) || !sutil::is_file(&path) || done {
            continue;
        }
        let set = sutil::read_object(&glue(&[&stage, &"/settings.json"]));
        let set = set.unwrap_or(Val::Map(Vec::new()));
        let date = str_at(&set, "date");
        let changed = || {
            let m = std::fs::metadata(crate::plat::fs::path(&path.b)).ok();
            m.map_or(0, |m| sutil::mtime(&m))
        };
        let epoch = date.as_ref().and_then(iso_to_epoch).unwrap_or_else(changed);
        out.push(Draft {
            sid: str_at(&set, "session_id"),
            path,
            stage,
            date,
            epoch,
        });
    }
    out.sort_by_key(|d| std::cmp::Reverse(d.epoch));
    out
}

/// skills::store::title_of: the first `# ` line of the first 39.
pub fn title_of(d: &Doc) -> PStr {
    let body = &d.parsed.body;
    let mut lines = body.b.splitn(40, |&c| c == b'\n').map(|l| {
        S(PStr {
            b: l.to_vec(),
            utf8: body.utf8,
        })
    });
    let hit = lines.find_map(|l| l.cap(r"\A#\s+(.+?)\s*\z", "").map(|c| c.s(1)));
    hit.unwrap_or_default().0
}

/// skills::store::heading_line: the line (from 1) that starts with this text.
pub fn heading_line(text: &PStr, literal: &PStr) -> Option<usize> {
    let lit = S(literal.clone());
    let l = S(text.clone()).lines();
    l.iter()
        .position(|l| l.index(&lit) == Some(0))
        .map(|i| i + 1)
}

/// skills::store::manifest_line: a row as MANIFEST.tsv holds it, with its newline; its two paths, the copy and
/// where it was, as both helpers read them (corelib/spelled.rs).
pub fn manifest_line(r: &Row) -> PStr {
    let cell = |v: &Option<PStr>| match v {
        Some(v) if !v.b.is_empty() => {
            let flat = |c: &u8| if matches!(c, b'\t' | b'\n') { b' ' } else { *c };
            PStr {
                b: v.b.iter().map(flat).collect(),
                utf8: v.utf8,
            }
        }
        _ => PStr::ascii("-"),
    };
    let path = |v: &Option<PStr>| cell(&v.as_ref().map(spelled::kept));
    let [copy, origin, rest @ ..] = &r.0;
    let l = [path(copy), path(origin)].into_iter();
    let l: Vec<PStr> = l.chain(rest.iter().map(cell)).collect();
    glue(&[&sutil::join("\t", &l), &"\n"])
}

/// skills::store::integrity's answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Integrity {
    /// `ok`, `possibly truncated`, `legacy`, `unshaped`, `pointer` or `s=sub`.
    pub integrity: &'static str,
    pub marker: bool,
    pub sentinel: bool,
    pub scope: Option<String>,
    pub nonce: Option<String>,
    pub verdict: Option<String>,
    /// The former name its marker was written under.
    pub former: Option<&'static str>,
    pub cut: bool,
    /// Where the summary of a pointer is (`-`: not told).
    pub transcript: Option<PStr>,
}

/// skills::store::integrity. `alias`: the caller has shown that the file is this chain's own, in the
/// private store: only then does a marker under a former name count.
pub fn integrity(c: &Sctx, d: &Doc, alias: bool) -> Integrity {
    let fm = &d.parsed;
    let copy = ["mod", "postcompact", "postcompact-fallback"];
    let copy = copy.iter().any(|w| fm.is("writer", w));
    let det = core_calls::detect_summary(&c.rc, &fm.body, copy);
    let there = |v: &Val| util::scalar(v).is_some_and(|v| !util::is(&v, "-"));
    let mut r = Integrity {
        integrity: "legacy",
        marker: det.as_ref().is_some_and(|s| there(&s.marker_line)),
        sentinel: det.as_ref().is_some_and(|s| there(&s.sentinel_from_end)),
        scope: det.as_ref().and_then(|s| s.scope.clone()),
        nonce: det.as_ref().and_then(|s| s.nonce.clone()),
        verdict: det.as_ref().and_then(|s| s.verdict.clone()),
        former: None,
        cut: d.cut,
        transcript: None,
    };
    if r.scope.is_none() && det.is_some_and(|s| s.scope_missing) {
        // the scope the save recorded, never the text's
        let main = fm.is("kind", "compact-summary") && fm.is("actor", "main");
        r.scope = if fm.is("kind", "subagent-summary") {
            Some("sub".into())
        } else {
            main.then(|| "main".into())
        };
    }
    let same = |own: &str| fm.get("nonce").is_none_or(|n| util::is(n, own));
    if alias && !r.marker && !r.sentinel && fm.is("kind", "handoff") && !copy {
        let f = core_calls::detect_former(&c.rc, &fm.body);
        if let Some(f) = f.filter(|f| same(&f.nonce)) {
            (r.marker, r.sentinel) = (true, true);
            (r.scope, r.nonce, r.former) = (f.scope, Some(f.nonce), Some(f.name));
        }
    }
    let shaped = |v: &PStr| {
        let ok = ["ok", "ok-trailer", "ok-unclosed"];
        ok.iter().any(|o| util::is(v, o))
    };
    let verdict = r.verdict.as_ref().map(|v| PStr::ascii(v));
    let verdict = fm.get("verdict").cloned().or(verdict);
    let pointer = copy && fm.is("summary_text", "not saved");
    r.integrity = if pointer {
        let at = fm.get("transcript_path").cloned();
        r.transcript = Some(at.unwrap_or_else(|| PStr::ascii("-")));
        if fm.is("kind", "subagent-summary") {
            "s=sub"
        } else {
            "pointer"
        }
    } else if r.scope.as_deref() == Some("sub") {
        "s=sub"
    } else if copy {
        if verdict.as_ref().is_some_and(shaped) {
            "ok"
        } else {
            "unshaped"
        }
    } else if !r.marker {
        "legacy"
    } else if r.sentinel && fm.ok && !d.cut && r.nonce.as_deref().is_none_or(same) {
        "ok"
    } else {
        "possibly truncated"
    };
    if d.cut && r.integrity == "ok" {
        // a document read only in part is never ok
        r.integrity = "possibly truncated";
    }
    r
}
