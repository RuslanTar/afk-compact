//! store: reading the handoff tree (plugin/helper/lib/skills/store.pm): a document's frontmatter, its
//! bucket, its evidence manifest.

use super::sutil::{self, glue, iso_to_epoch, read_text};
use crate::corelib::{spelled, util};
use crate::jsonc::PStr;

/// `$READ_MAX`: how much of a document is read.
pub const READ_MAX: usize = 4 * 1024 * 1024;

/// A document's text: its frontmatter and what comes after it.
#[derive(Clone, Debug, PartialEq)]
pub struct Parsed {
    /// Frontmatter with an end and no odd line.
    pub ok: bool,
    /// The first line is `---`.
    pub has_fm: bool,
    /// The keys (ASCII) in their order; of a repeated one the last value.
    pub fm: Vec<(String, PStr)>,
    /// The whole text without a closed frontmatter.
    pub body: PStr,
    /// The body's first line in the file, from 1.
    pub body_line: usize,
    /// The first line of the frontmatter that is neither a key, a comment nor blank.
    pub bad_line: Option<usize>,
}

impl Parsed {
    /// `$d->{fm}{key}`.
    pub fn get(&self, key: &str) -> Option<&PStr> {
        self.fm.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// `($d->{fm}{key} // '') eq $text`.
    pub fn is(&self, key: &str, text: &str) -> bool {
        self.get(key).map_or(text.is_empty(), |v| util::is(v, text))
    }
}

/// `/\A---\s*\z/`.
fn fence(l: &PStr) -> bool {
    l.b.strip_prefix(b"---").is_some_and(|r| {
        !util::has_nonspace(&PStr {
            b: r.to_vec(),
            utf8: l.utf8,
        })
    })
}

/// `"..."`, else `'...'`, without its quotes.
fn unquote(v: PStr) -> PStr {
    for q in *b"\"'" {
        if let [a, inner @ .., z] = v.b.as_slice()
            && *a == q
            && *z == q
        {
            return PStr {
                b: inner.to_vec(),
                utf8: v.utf8,
            };
        }
    }
    v
}

/// `/\A([A-Za-z_][A-Za-z0-9_]*):\s*(.*?)\s*\z/`.
fn key_line(l: &PStr) -> Option<(String, PStr)> {
    let n = l.b.iter().position(|&c| c == b':')?;
    let key = std::str::from_utf8(&l.b[..n]).ok()?;
    let own = |c: char| c.is_ascii_alphanumeric() || c == '_';
    if key.is_empty() || key.starts_with(|c: char| c.is_ascii_digit()) || !key.chars().all(own) {
        return None;
    }
    let v = util::trim(&PStr {
        b: l.b[n + 1..].to_vec(),
        utf8: l.utf8,
    });
    Some((key.to_string(), unquote(v)))
}

/// skills::store::parse.
pub fn parse(text: &PStr) -> Parsed {
    let mut r = Parsed {
        ok: false,
        has_fm: false,
        fm: Vec::new(),
        body: text.clone(),
        body_line: 1,
        bad_line: None,
    };
    // the lines and where each starts
    let mut at = 0;
    let mut lines = text.b.split(|&c| c == b'\n').map(|b| {
        let from = at;
        at += b.len() + 1;
        let l = PStr {
            b: b.to_vec(),
            utf8: text.utf8,
        };
        (from, l)
    });
    if !lines.next().is_some_and(|(_, l)| fence(&l)) {
        return r;
    }
    r.has_fm = true;
    for (i, (from, l)) in lines.enumerate() {
        if fence(&l) {
            r.ok = r.bad_line.is_none();
            let rest = text.b.get(from + l.b.len() + 1..).unwrap_or_default();
            r.body.b = rest.to_vec();
            r.body_line = i + 3;
            break;
        }
        let t = util::trim(&l);
        if t.b.is_empty() || t.b[0] == b'#' {
            continue;
        }
        match key_line(&l) {
            Some((k, v)) => match r.fm.iter_mut().find(|(n, _)| *n == k) {
                Some(slot) => slot.1 = v,
                None => r.fm.push((k, v)),
            },
            None => {
                r.bad_line.get_or_insert(i + 2);
            }
        }
    }
    r
}

/// A document of the store.
#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    pub path: PStr,
    pub parsed: Parsed,
    pub text: PStr,
    /// The file's size.
    pub size: u64,
    /// The file is longer than what was read.
    pub cut: bool,
    /// The frontmatter's date.
    pub epoch: Option<i64>,
}

/// The frontmatter's keys that hold a path; one that the Perl helper wrote under Git Bash is read as this
/// program names it (corelib/spelled.rs).
const FRONT_PATHS: [&str; 4] = [
    "gsd",
    "own_previous_handoff",
    "previous_handoff",
    "worktree",
];

/// skills::store::read_doc.
pub fn read_doc(path: &PStr) -> Option<Doc> {
    let text = read_text(path, Some(READ_MAX))?;
    let mut parsed = parse(&text);
    for (k, v) in &mut parsed.fm {
        if FRONT_PATHS.contains(&k.as_str()) {
            *v = spelled::own(v);
        }
    }
    let size = std::fs::metadata(crate::plat::fs::path(&path.b)).map_or(0, |m| m.len());
    Some(Doc {
        path: path.clone(),
        epoch: parsed.get("date").and_then(iso_to_epoch),
        parsed,
        text,
        size,
        cut: size > READ_MAX as u64,
    })
}

/// skills::store::bucket_of: the bucket folder a document sits in.
pub fn bucket_of(path: &PStr) -> PStr {
    let mut d = sutil::dirname(path);
    let inner = [&b"/compact"[..], b"/subagents", b"/unattributed"];
    while inner.iter().any(|e| d.b.ends_with(e)) {
        d = sutil::dirname(&d);
    }
    d
}

/// skills::store::stem_of.
pub fn stem_of(path: &PStr) -> PStr {
    let mut b = sutil::basename(path);
    if b.b.ends_with(b".md") {
        b.b.truncate(b.b.len() - 3);
    }
    b
}

/// skills::store::manifest_path.
pub fn manifest_path(path: &PStr) -> PStr {
    glue(&[
        &bucket_of(path),
        &"/evidence/",
        &stem_of(path),
        &"/MANIFEST.tsv",
    ])
}

/// The columns of a MANIFEST.tsv.
pub const MANIFEST_COLS: [&str; 10] = [
    "copy_path",
    "origin",
    "bytes",
    "sha256",
    "mtime",
    "copied_at",
    "mode",
    "scan",
    "regen_cmd",
    "meaning",
];

/// One row of a MANIFEST.tsv: a value per column, '' for a `-`, None for a column the line has not.
#[derive(Clone, Debug, PartialEq)]
pub struct Row(pub [Option<PStr>; 10]);

impl Row {
    pub fn get(&self, col: &str) -> Option<&PStr> {
        let i = MANIFEST_COLS.iter().position(|c| *c == col);
        self.0[i.expect("a column")].as_ref()
    }
}

/// skills::store::read_manifest; None when the file cannot be read.
pub fn read_manifest(path: &PStr) -> Option<Vec<Row>> {
    let t = read_text(path, None)?;
    let rows = util::split(&t.b, b'\n').into_iter();
    let rows = rows.filter(|l| !l.is_empty() && !l.starts_with(b"copy_path\t"));
    let row = |l: &[u8]| {
        let mut r = Row(Default::default());
        for (slot, f) in r.0.iter_mut().zip(l.split(|&c| c == b'\t')) {
            *slot = Some(PStr {
                b: if f == b"-" { Vec::new() } else { f.to_vec() },
                utf8: t.utf8,
            });
        }
        for p in r.0[..2].iter_mut().flatten() {
            *p = spelled::own(p);
        }
        r
    };
    Some(rows.map(row).collect())
}
