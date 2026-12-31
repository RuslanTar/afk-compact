//! export: the portable export of a published handoff into the repository (repo mode only;
//! plugin/helper/lib/skills/export.pm). The toplevel's paths become relative and the home `~/`, the
//! machine's own keys stay out, the whole text passes the secret scan again (a warning refuses too, as the
//! text would reach git), and nothing is ever overwritten.

use super::cli::End;
use super::core::secrets_scan;
use super::perl::{Cap, S, join, quote, re};
use super::sctx::Sctx;
use super::spec;
use super::spec_read::{frontmatter_keys, marker_re, sentinel_re};
use super::stamps::sha256_file;
use super::store::{self, read_doc};
use super::store_lists::under;
use super::sutil::{self, abs_path, glue, is_link};
use crate::corelib::rc::RunCtx;
use crate::corelib::repomode::Mode;
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::fs::{self, Died};
use std::collections::BTreeSet;

/// A handoff's frontmatter: the keys that are set.
pub type Front = Vec<(String, PStr)>;

fn at<'a>(fm: &'a Front, key: &str) -> Option<&'a PStr> {
    fm.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn word(p: Option<&Vec<u8>>) -> PStr {
    p.map_or_else(|| PStr::ascii(""), |p| util::text(p))
}

/// Where an export goes (skills::export::plan).
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub dir: PStr,
    pub path: PStr,
    /// Below the toplevel, and below the declared root.
    pub rel: PStr,
    pub rel_root: PStr,
    pub topic: PStr,
    pub stem: PStr,
}

pub fn plan(m: &Mode, private: &PStr) -> Plan {
    let topic = sutil::basename(&store::bucket_of(private));
    let stem = store::stem_of(private);
    let dir = glue(&[&word(m.root_path.as_ref()), &"/", &topic]);
    let rel_root = glue(&[&topic, &"/", &stem, &".md"]);
    Plan {
        path: glue(&[&dir, &"/", &stem, &".md"]),
        rel: glue(&[&word(m.root_rel.as_ref()), &"/", &rel_root]),
        dir,
        rel_root,
        topic,
        stem,
    }
}

/// skills::export::rewrite: the toplevel's paths relative, the home as `~/`.
pub fn rewrite(t: &S, m: &Mode) -> S {
    let mut t = t.clone();
    let top = m.toplevel.as_ref().map(|t| util::text(t));
    let real = top.as_ref().and_then(abs_path);
    let mut tops: Vec<S> = Vec::new();
    for x in [top, real].into_iter().flatten().map(S) {
        if !x.is_empty() && !tops.contains(&x) {
            tops.push(x);
        }
    }
    // the longer one first; Perl's sort keeps the order of equal ones
    tops.sort_by_key(|x| std::cmp::Reverse(x.len()));
    for top in &tops {
        let q = quote(top);
        t.gsub(&re(r"(?<![\w.\/~-]){}\/", "", &[&q]), "", "");
        t.gsub(&re(r"(?<![\w.\/~-]){}(?![\w.\/-])", "", &[&q]), "", ".");
    }
    let home = sutil::env("HOME").map(S).filter(|h| !h.is_empty());
    if let Some(home) = home {
        t.gsub(&re(r"(?<![\w.\/~-]){}\/", "", &[&quote(&home)]), "", "~/");
    }
    t
}

/// `s/\@self\@/$path/g`.
pub fn with_self(t: &S, path: &PStr) -> S {
    let path = S(path.clone());
    t.with_all("@self@", "", |_: &Cap| path.clone())
}

/// skills::export::body: the export's body of a draft without its marker and closing line.
pub fn body(text: &S, m: &Mode, plan: &Plan) -> S {
    rewrite(&with_self(text, &plan.rel), m)
}

/// skills::export::front: the export's frontmatter, with its `---` lines.
fn front(rc: &RunCtx, fm: &Front, m: &Mode, plan: &Plan) -> Result<PStr, End> {
    let doc = rc.spec.as_ref().ok();
    let keys = frontmatter_keys(doc, "export");
    if keys.is_empty() {
        return Err(End::die("spec-missing frontmatter_keys_export"));
    }
    let top = m.toplevel.as_ref().map(|t| util::text(t));
    let mark = spec::get(doc, "export_value").and_then(util::plain);
    let mut out = PStr::ascii("---\n");
    for k in &keys {
        let name = String::from_utf8_lossy(&k.0.b);
        let v = match &*name {
            "bucket" => Some(plan.topic.clone()),
            "previous_handoff" => previous_export(m, at(fm, "previous_handoff")),
            "gsd" => at(fm, "gsd")
                .zip(top.as_ref())
                .and_then(|(g, t)| under(g, t)),
            "export" => Some(mark.clone().unwrap_or_else(|| PStr::ascii("repo"))),
            k => at(fm, k).cloned(),
        };
        if let Some(v) = v.filter(|v| !v.b.is_empty()) {
            out = glue(&[&out, &k.0, &": ", &v, &"\n"]);
        }
    }
    Ok(glue(&[&out, &"---\n"]))
}

/// skills::export::previous_export: below the declared root the export of a private handoff, when it is
/// there with the same nonce.
fn previous_export(m: &Mode, prev: Option<&PStr>) -> Option<PStr> {
    let prev = prev.filter(|p| !p.b.is_empty() && sutil::is_file(p))?;
    let pd = read_doc(prev)?;
    let pp = plan(m, prev);
    if !sutil::is_file(&pp.path) || is_link(&pp.path) {
        return None;
    }
    let xd = read_doc(&pp.path)?;
    let nonce = pd.parsed.get("nonce")?;
    let empty = PStr::ascii("");
    let same = util::eq(xd.parsed.get("nonce").unwrap_or(&empty), nonce);
    same.then_some(pp.rel_root)
}

/// skills::export::scan: why a text may not be exported (`secret`, or `secret-warn`) and the rules; None:
/// it is clean.
pub fn scan(rc: &mut RunCtx, text: &PStr) -> Result<Option<(&'static str, Vec<PStr>)>, End> {
    let hits = secrets_scan(rc, text)?;
    let ids = |hard: bool| {
        let l: BTreeSet<S> = hits
            .iter()
            .filter(|h| h.hard() == hard)
            .map(|h| S(h.rule.clone()))
            .collect();
        l.into_iter().map(|x| x.0).collect::<Vec<_>>()
    };
    let (hard, warn) = (ids(true), ids(false));
    Ok(if !hard.is_empty() {
        Some(("secret", hard))
    } else if !warn.is_empty() {
        Some(("secret-warn", warn))
    } else {
        None
    })
}

fn same_as(path: &PStr, text: &PStr) -> &'static str {
    let old = sha256_file(path).unwrap_or_default();
    if old == sutil::sha256_hex(text) {
        "exists"
    } else {
        "export-exists"
    }
}

/// skills::export::write_export: `exported`, `exists`, `export-exists` or `repo-root-symlink`.
fn write_export(p: &Plan, text: &PStr) -> Result<&'static str, End> {
    const LINK: &str = "repo-root-symlink";
    if is_link(&p.dir) || is_link(&sutil::dirname(&p.dir)) {
        return Ok(LINK);
    }
    if is_link(&p.path) {
        return Ok("export-exists");
    }
    if sutil::exists(&p.path) {
        return Ok(same_as(&p.path, text));
    }
    sutil::mkdir_p(&p.dir)?;
    if is_link(&p.dir) {
        return Ok(LINK);
    }
    let pid = std::process::id().to_string();
    let tmp = glue(&[&p.dir, &"/.", &p.stem, &".md.tmp-", &pid]);
    if !sutil::write_excl(&tmp, text, 0o600)? {
        return Err(Died(glue(&[&"export tmp exists: ", &tmp]).b).into());
    }
    let to = fs::path(&p.path.b);
    let made = std::fs::hard_link(fs::path(&tmp.b), &to);
    let _ = std::fs::remove_file(fs::path(&tmp.b));
    if let Err(e) = made {
        if !sutil::exists(&p.path) {
            return Err(Died::at("export link", &p.path.b, &e).into());
        }
        return Ok(same_as(&p.path, text));
    }
    util::set_mode(&to, 0o600);
    Ok("exported")
}

/// A handoff to export: its private file, its frontmatter, and its body without the marker and the closing
/// line, `@self@` unfilled.
pub struct Source<'a> {
    pub private: &'a PStr,
    pub front: &'a Front,
    pub body: &'a S,
    pub marker: &'a PStr,
    pub sentinel: &'a PStr,
}

/// What became of an export.
#[derive(Clone, Debug, PartialEq)]
pub struct Exported {
    /// `exported`, `exists`, `would-export` or `refused`.
    pub result: &'static str,
    /// Why it is refused, and the secret rules that say so.
    pub reason: Option<&'static str>,
    pub rules: Vec<PStr>,
    pub bytes: usize,
    pub rel: PStr,
    pub path: PStr,
}

/// skills::export::export_one; `dry`: nothing is written.
pub fn export_one(c: &mut Sctx, m: &Mode, x: &Source, dry: bool) -> Result<Exported, End> {
    let p = plan(m, x.private);
    let head = front(&c.rc, x.front, m, &p)?;
    let main = body(x.body, m, &p).0;
    let text = glue(&[&head, x.marker, &"\n", &main, &"\n", x.sentinel, &"\n"]);
    if let Some(e) = super::perl::take_failure() {
        // a path that was not rewritten could reach git
        return Err(End::die(&e));
    }
    let mut r = Exported {
        result: "refused",
        reason: None,
        rules: Vec::new(),
        bytes: text.b.len(),
        rel: p.rel.clone(),
        path: p.path.clone(),
    };
    if let Some((why, rules)) = scan(&mut c.rc, &text)? {
        (r.reason, r.rules) = (Some(why), rules);
        return Ok(r);
    }
    let w = if !dry {
        write_export(&p, &text)?
    } else if sutil::exists(&p.path) {
        same_as(&p.path, &text)
    } else {
        "would-export"
    };
    if matches!(w, "exported" | "exists" | "would-export") {
        r.result = w;
    } else {
        r.reason = Some(w);
    }
    Ok(r)
}

/// A published handoff in its parts.
#[derive(Clone, Debug, PartialEq)]
pub struct Parts {
    pub front: Front,
    pub body: S,
    pub marker: PStr,
    pub sentinel: PStr,
}

/// skills::export::split_doc; None: no whole frontmatter, marker or closing line.
pub fn split_doc(rc: &RunCtx, text: &PStr) -> Option<Parts> {
    let d = store::parse(text);
    if !d.ok {
        return None;
    }
    let mut l = S(d.body).split_all("\\n", "");
    while l.last().is_some_and(S::is_empty) {
        l.pop();
    }
    if l.len() < 2 {
        return None;
    }
    let doc = rc.spec.as_ref().ok();
    let (mre, sre) = (marker_re(doc)?, sentinel_re(doc)?);
    if !l[0].m(&mre, "") || !l[l.len() - 1].m(&sre, "") {
        return None;
    }
    let sentinel = l.pop()?.0;
    let marker = l.remove(0).0;
    Some(Parts {
        front: d.fm,
        body: join("\n", &l),
        marker,
        sentinel,
    })
}
