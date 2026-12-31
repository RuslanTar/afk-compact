//! evidence: one automatic evidence copy (plugin/helper/lib/evidence.pm). A file over 10 MB is noted by
//! its size, sum and a redacted head and tail; one that passes the total of a compaction, an agent's
//! output, a deny-listed name and a text with a HARD secret are withheld; one that was copied before is
//! named, not copied again; a shell's or a monitor's own output is copied as a redacted head and tail.
//!
//! One difference: before the first line that is not blank [`first_line`] skips any number of blank ones,
//! where Perl's loop stops after 65,535 in one block and takes an empty line for the first; a
//! transcript after so many blank lines is withheld here.

use super::files_gate::{self, Class};
use super::rc::RunCtx;
use super::{settings_read, sidecar, util};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::secrets::{self, Hit};
use crate::{sha, timefmt};

/// evidence.pm's $FILE_MAX.
pub const FILE_MAX: u64 = 10 * 1024 * 1024;
/// $TOTAL_MAX: the total without a usable evidence_total_max_mb.
const TOTAL_MAX: f64 = 50.0 * 1024.0 * 1024.0;
/// $FIRST_LINE_MAX, and what an excerpt is made of.
const READ_MAX: usize = 12 * 1024 * 1024;

/// evidence::total_max: how many bytes one compaction may copy.
pub fn total_max(rc: &RunCtx) -> f64 {
    let mb = settings_read::num_clamped(&rc.ctx, &rc.settings, "evidence_total_max_mb");
    mb.map_or(TOTAL_MAX, |(mb, _)| {
        super::cachestate::float(mb) * 1024.0 * 1024.0
    })
}

/// What a copy is made under. `Default`: the shipped limits, a MANIFEST row and a file for an over-size
/// one's excerpt.
#[derive(Clone, Copy, Debug)]
pub struct Caps {
    pub file_max: u64,
    /// None: [`total_max`].
    pub total_max: Option<f64>,
    pub manifest: bool,
    pub ref_file: bool,
}

impl Default for Caps {
    fn default() -> Caps {
        Caps {
            file_max: FILE_MAX,
            total_max: None,
            manifest: true,
            ref_file: true,
        }
    }
}

/// What became of one file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    Copied,
    Dup,
    RefOnly,
    Redacted,
    Withheld,
    #[default]
    Missing,
    /// The sweep's time was up (sweep.rs).
    ReferencedBudget,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Copied => "copied",
            Status::Dup => "dup",
            Status::RefOnly => "ref-only",
            Status::Redacted => "redacted",
            Status::Withheld => "withheld",
            Status::Missing => "missing",
            Status::ReferencedBudget => "referenced-budget",
        }
    }
}

/// evidence::copy's row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub status: Status,
    pub origin: Option<PStr>,
    pub copy: Option<PStr>,
    pub bytes: Option<u64>,
    pub sha256: Option<String>,
    pub mtime: Option<String>,
    /// The rules that hit, and why it was withheld.
    pub rules: Vec<PStr>,
    /// The agent-output detector that fired: `a`, `b` or `c`.
    pub detector: Option<&'static str>,
    /// `redacted` or `excerpt`.
    pub scan: Option<&'static str>,
}

impl Row {
    pub fn sha8(&self) -> Option<&str> {
        self.sha256.as_deref().and_then(|s| s.get(..8))
    }

    fn ends(self, status: Status, rules: &[&str]) -> Row {
        Row {
            status,
            rules: rules.iter().map(|r| PStr::ascii(r)).collect(),
            ..self
        }
    }
}

/// evidence::_index_lookup: the copy that evidence-index.tsv names for this sum, while it is there.
fn index_lookup(index: &[u8], sha: &str) -> Option<Vec<u8>> {
    let raw = fs::read_file(index, None)?;
    raw.split_inclusive(|&c| c == b'\n').find_map(|l| {
        let mut f = l.split(|&c| c == b'\t');
        let copy = f.next().filter(|s| *s == sha.as_bytes()).and(f.next())?;
        fs::path(copy).exists().then(|| copy.to_vec())
    })
}

/// evidence::_excerpt: a text of more than 2n lines as its first n, a line that says how many are left
/// out, and its last n - 1. Each line is read as text on its own.
fn excerpt(raw: Vec<u8>, n: usize) -> PStr {
    let mut l: Vec<&[u8]> = raw.split(|&c| c == b'\n').collect();
    if l.last().is_some_and(|l| l.is_empty()) {
        l.pop();
    }
    if l.len() <= 2 * n {
        return PStr::bytes(&raw);
    }
    let cut = PStr::chars(&format!(
        "[\u{2026} {} lines not copied \u{2026}]",
        l.len() - (2 * n - 1)
    ));
    let mut out: Vec<PStr> = l[..n].iter().map(|l| util::text(l)).collect();
    out.push(cut);
    out.extend(l[l.len() + 1 - n..].iter().map(|l| util::text(l)));
    out.push(PStr::ascii(""));
    util::join_with("\n", &out)
}

/// evidence::_unique: a free name in the folder: the file's with each other character as `_`, then with
/// `2-`, `3-` before it.
fn unique(dir: &PStr, name: &PStr) -> PStr {
    let keep = |c: u64| match u8::try_from(c) {
        Ok(c) if c.is_ascii_alphanumeric() || b"._-".contains(&c) => c,
        _ => b'_',
    };
    let mut name = PStr {
        b: name.code_points().into_iter().map(keep).collect(),
        utf8: name.utf8,
    };
    if name.b.iter().all(|&c| c == b'.') {
        name = PStr::ascii("file");
    }
    let mut p = util::cat(&[dir, &PStr::ascii("/"), &name]);
    let mut i = 2;
    while fs::path(&p.b).exists() {
        p = util::cat(&[dir, &PStr::ascii(&format!("/{i}-")), &name]);
        i += 1;
    }
    p
}

/// What a MANIFEST row says beside the file's own facts.
struct Entry<'a> {
    copy: Option<&'a PStr>,
    scan: &'a str,
    meaning: &'a str,
}

fn withheld(meaning: &str) -> Entry<'_> {
    Entry {
        copy: None,
        scan: "withheld",
        meaning,
    }
}

const MANIFEST_HEAD: &str =
    "copy_path\torigin\tbytes\tsha256\tmtime\tcopied_at\tmode\tscan\tregen_cmd\tmeaning\n";

/// evidence::_manifest: one row of `<folder>/MANIFEST.tsv`.
fn manifest(dir: &PStr, r: &Row, e: Entry) -> Result<(), String> {
    let dash = || PStr::ascii("-");
    let text = |t: Option<&str>| t.map_or_else(dash, PStr::ascii);
    let bytes = r.bytes.map(|b| b.to_string());
    let mode = e.copy.map(|_| "0600");
    let mut fields = [
        e.copy.cloned().unwrap_or_else(dash),
        r.origin.clone().unwrap_or_else(dash),
        text(bytes.as_deref()),
        text(r.sha256.as_deref()),
        text(r.mtime.as_deref()),
        text(Some(&timefmt::iso(timefmt::now(), false))),
        text(mode),
        text(Some(e.scan)),
        dash(),
        text(Some(e.meaning)),
    ];
    for f in &mut fields {
        for c in f.b.iter_mut().filter(|c| matches!(c, b'\t' | b'\n')) {
            *c = b' ';
        }
    }
    let line = util::cat(&[&util::join_with("\t", &fields), &PStr::ascii("\n")]);
    let file = util::cat(&[dir, &PStr::ascii("/MANIFEST.tsv")]).b;
    if !fs::path(&file).exists() {
        crate::lock::append(&file, MANIFEST_HEAD.as_bytes())?;
    }
    Ok(crate::lock::append(&file, &line.b)?)
}

/// `=~ m{/tasks/[^/]+\.output\z}`; `dollar`: a final newline allowed.
pub(super) fn is_task_output(p: &[u8], dollar: bool) -> bool {
    let p = match p.strip_suffix(b"\n") {
        Some(p) if dollar => p,
        _ => p,
    };
    let mut parts = p.rsplit(|&c| c == b'/');
    let name = parts.next().and_then(|n| n.strip_suffix(b".output"));
    name.is_some_and(|n| !n.is_empty()) && parts.next() == Some(b"tasks") && parts.next().is_some()
}

/// evidence::copy: `src` (its bytes name the file) to the folder `dest` under the gates, with a row in
/// `index` (evidence-index.tsv). `used`: the bytes this run has copied. An error: Perl's die text; what
/// was written by then stays.
pub fn copy(
    rc: &mut RunCtx,
    src: &PStr,
    dest: &PStr,
    used: &mut u64,
    caps: Caps,
    index: Option<&[u8]>,
) -> Result<Row, String> {
    let row = Row {
        origin: Some(src.clone()),
        ..Row::default()
    };
    let total = caps.total_max.unwrap_or_else(|| total_max(rc));
    let Some(meta) = std::fs::metadata(fs::path(&src.b))
        .ok()
        .filter(|m| m.is_file())
    else {
        return Ok(row);
    };
    let size = meta.len();
    let mut row = Row {
        bytes: Some(size),
        mtime: Some(timefmt::iso(mtime(&meta) as f64, false)),
        ..row
    };
    let note = |row: &Row, e: Entry| match caps.manifest {
        true => manifest(dest, row, e),
        false => Ok(()),
    };
    // an agent's output is withheld whatever its form; only a shell's or a monitor's own gets an excerpt
    if is_task_output(&src.b, false)
        && let Some(by) = agent_output(rc, src)
    {
        note(&row, withheld("agent output"))?;
        row.detector = Some(by);
        return Ok(row.ends(Status::Withheld, &["agent-output"]));
    }
    if rc.denied_name(src)? || files_gate::never_copy(src) {
        note(&row, withheld("withheld by name"))?;
        return Ok(row.ends(Status::Withheld, &["deny-name"]));
    }
    row.sha256 = sha::hex256_file(&fs::path(&src.b));
    if let (Some(sha), Some(index)) = (&row.sha256, index)
        && let Some(copy) = index_lookup(index, sha)
    {
        row.copy = Some(PStr::bytes(&copy));
        return Ok(row.ends(Status::Dup, &[]));
    }
    fs::mkdir_p(&dest.b)?;
    let base = PStr {
        b: fs::basename(&src.b),
        utf8: src.utf8,
    };
    let is_task = is_task_output(&src.b, true);
    if !is_task && size <= caps.file_max && (*used + size) as f64 > total {
        note(&row, withheld("over the total cap"))?;
        return Ok(row.ends(Status::Withheld, &["over-total"]));
    }
    if !is_task && size > caps.file_max {
        if caps.ref_file {
            let text = reference(rc, src, &row)?;
            let to = unique(dest, &util::cat(&[&base, &PStr::ascii(".ref.txt")]));
            crate::lock::write_excl(&to.b, &text.b, 0o600)?;
            let e = Entry {
                copy: Some(&to),
                scan: "ref-only",
                meaning: "over the size cap",
            };
            note(&row, e)?;
            row.copy = Some(to);
        }
        return Ok(row.ends(Status::RefOnly, &[]));
    }
    let class = match is_task {
        true => None,
        false => Some(rc.classify_file(src)?),
    };
    let ids =
        |hits: &[Hit]| -> Vec<PStr> { hits.iter().map(|h| secrets::name_of(&h.id)).collect() };
    if let Some(Class::Withhold(hits)) = &class {
        note(&row, withheld("secret gate"))?;
        row.rules = ids(hits);
        row.status = Status::Withheld;
        return Ok(row);
    }
    let to = unique(dest, &base);
    let indexed = |row: &Row| -> Result<(), String> {
        let (Some(index), Some(sha)) = (index, &row.sha256) else {
            return Ok(());
        };
        let fields = [
            PStr::ascii(sha),
            to.clone(),
            src.clone(),
            PStr::ascii(&size.to_string()),
            PStr::ascii(&timefmt::iso(timefmt::now(), false)),
        ];
        let line = util::cat(&[&util::join_with("\t", &fields), &PStr::ascii("\n")]);
        Ok(crate::lock::append(index, &line.b)?)
    };
    let copied = |scan| Entry {
        copy: Some(&to),
        scan,
        meaning: "automatic evidence copy",
    };
    let (text, hits, scan) = match class {
        Some(Class::Copy(_)) => {
            util::copy_file(&src.b, &to.b, true, 0o600)?;
            *used += size;
            indexed(&row)?;
            note(&row, copied("full"))?;
            row.copy = Some(to);
            return Ok(row.ends(Status::Copied, &[]));
        }
        Some(Class::Redact(hits, raw)) => (PStr::bytes(&raw), hits, "redacted"),
        _ => {
            let raw = fs::read_file(&src.b, Some(READ_MAX)).unwrap_or_default();
            (excerpt(raw, 40), Vec::new(), "excerpt")
        }
    };
    let (red, more) = rc.redact(&text, None)?;
    let mut rules: Vec<PStr> = Vec::new();
    for id in ids(&hits).into_iter().chain(ids(&more)) {
        if !rules.iter().any(|r| util::eq(r, &id)) {
            rules.push(id);
        }
    }
    crate::lock::write_excl(&to.b, &red.b, 0o600)?;
    *used += util::length(&red) as u64;
    indexed(&row)?;
    note(&row, copied(scan))?;
    row.copy = Some(to);
    row.rules = rules;
    row.scan = Some(scan);
    row.status = Status::Redacted;
    Ok(row)
}

/// The modification time in whole seconds, as Perl's stat gives it.
fn mtime(m: &std::fs::Metadata) -> i64 {
    #[cfg(unix)]
    {
        std::os::unix::fs::MetadataExt::mtime(m)
    }
    #[cfg(not(unix))]
    {
        let since = |t: std::time::SystemTime| t.duration_since(std::time::UNIX_EPOCH).ok();
        let since = m.modified().ok().and_then(since);
        since.map_or(0, |d| d.as_secs() as i64)
    }
}

/// What stands for a file over the size cap: its facts, and the first and last 40 lines of its first and
/// last 64 KB, redacted, when it is text.
fn reference(rc: &mut RunCtx, src: &PStr, row: &Row) -> Result<PStr, String> {
    const PART: usize = 64 * 1024;
    let head = fs::read_file(&src.b, Some(PART)).unwrap_or_default();
    let facts = format!(
        "\nbytes: {}\nsha256: {}\nmtime: {}\n",
        row.bytes.unwrap_or(0),
        row.sha256.as_deref().unwrap_or("unavailable"),
        row.mtime.as_deref().unwrap_or("")
    );
    let mut out = vec![PStr::ascii("origin: "), src.clone(), PStr::ascii(&facts)];
    if !head.contains(&0) {
        let tail = util::read_tail(&src.b, PART as u64).unwrap_or_default();
        let last = util::split(&tail, b'\n');
        let first = util::split(&head, b'\n').into_iter().take(40);
        let mut l: Vec<PStr> = first.map(util::text).collect();
        l.push(PStr::chars("[\u{2026}]"));
        l.extend(
            last[last.len().saturating_sub(40)..]
                .iter()
                .map(|l| util::text(l)),
        );
        l.push(PStr::ascii(""));
        let (red, _) = rc.redact(&util::join_with("\n", &l), None)?;
        out.push(PStr::ascii("--- head/tail (redacted) ---\n"));
        out.push(red);
    }
    let out: Vec<&PStr> = out.iter().collect();
    Ok(util::cat(&out))
}

/// evidence::agent_output: which detector says that a tasks/<id>.output is an agent's: `a` its real path
/// is a transcript, `b` this session's sidecar lists the task with a type that is neither `shell` nor
/// `monitor`, `c` its first line that is not blank is a transcript row (or a JSON one too long to read).
pub fn agent_output(rc: &RunCtx, src: &PStr) -> Option<&'static str> {
    let real = fs::real_path(&src.b).map(|r| PStr::bytes(&r));
    let real = real.filter(|r| !util::eq(r, src));
    if real.is_some_and(|r| files_gate::is_jsonl(&r) || files_gate::never_copy(&r)) {
        return Some("a");
    }
    let id = fs::basename(&src.b);
    let id = id
        .strip_suffix(b".output")
        .filter(|id| !id.is_empty() && !id.contains(&b'\n'));
    if let (Some(id), Some(dir)) = (id, rc.sid_dir()) {
        let id = PStr {
            b: id.to_vec(),
            utf8: src.utf8,
        };
        let own = |t: &&Val| {
            let own = t.get("id").and_then(util::scalar);
            util::is_hash(t) && own.is_some_and(|own| util::eq(&own, &id))
        };
        let slot = sidecar::newest(&dir);
        let task = match slot.as_ref().and_then(|s| s.get("tasks")) {
            Some(Val::Arr(l)) => l.iter().find(own),
            _ => None,
        };
        let kind = task
            .and_then(|t| t.get("type"))
            .filter(|k| **k != Val::Null);
        let shell = |k: &Val| util::scalar(k).is_some_and(|k| k.b == b"shell" || k.b == b"monitor");
        if kind.is_some_and(|k| !shell(k)) {
            return Some("b");
        }
    }
    let (line, cut) = first_line(&src.b, READ_MAX)?;
    let blank = line
        .iter()
        .take_while(|c| matches!(c, b'\t'..=b'\r' | b' '));
    if line.get(blank.count()) != Some(&b'{') {
        return None;
    }
    if cut {
        return Some("c");
    }
    let row = jsonc::decode(&line).ok().filter(util::is_hash)?;
    let kind = row.get("type").is_some_and(|t| *t != Val::Null);
    let of = row.get("sessionId").or(row.get("parentUuid")).is_some();
    (kind && of).then_some("c")
}

/// evidence::_first_line: the first line that is not blank, without its newline, and whether it runs past
/// `cap` bytes, read in blocks of 64 KB. None when the file cannot be read or no such line starts within
/// the cap.
fn first_line(path: &[u8], cap: usize) -> Option<(Vec<u8>, bool)> {
    use std::io::Read;
    let blank = |c: &u8| matches!(c, b'\t'..=b'\r' | b' ');
    let mut f = std::fs::File::open(fs::path(path)).ok()?;
    let mut buf: Vec<u8> = Vec::new();
    let (mut total, mut from) = (0, 0);
    loop {
        // the blank lines before it
        let spaces = buf.iter().take_while(|c| blank(c)).count();
        if let Some(end) = buf[..spaces].iter().rposition(|&c| c == b'\n') {
            buf.drain(..=end);
            from = 0;
        }
        if let Some(n) = buf[from..].iter().position(|&c| c == b'\n') {
            buf.truncate(from + n);
            return Some((buf, false));
        }
        from = buf.len();
        let mut block = Vec::new();
        if total < cap {
            // what came before a read error counts
            let _ = f.by_ref().take(64 * 1024).read_to_end(&mut block);
        }
        if block.is_empty() {
            return (!buf.iter().all(&blank)).then_some((buf, total >= cap));
        }
        total += block.len();
        buf.append(&mut block);
    }
}

/// evidence::du: the bytes of the files under a folder; links are not followed.
pub fn du(dir: &[u8]) -> u64 {
    let mut n = 0;
    let mut left = vec![dir.to_vec()];
    while let Some(d) = left.pop() {
        for e in util::list_dir(&d) {
            let p = util::join(&[&d, b"/", &e]);
            match std::fs::symlink_metadata(fs::path(&p)) {
                Ok(m) if m.is_dir() => left.push(p),
                Ok(m) if m.is_file() => n += m.len(),
                _ => {}
            }
        }
    }
    n
}
