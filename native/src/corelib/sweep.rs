//! sweep: the automatic evidence sweep (plugin/helper/lib/sweep.pm): the temp files a session cited (the
//! mod's paths.jsonl, else the transcript's last 5 MB) and the outputs of its tasks, copied under the
//! gates of evidence.rs to `<disposable root>/<day>/<stem>-evidence/`. `<watch>/<sid>/swept/<id6>` is
//! claimed first, so one compaction is swept once.

use super::evidence::{self, Caps, Row, Status};
use super::rc::{RunCtx, number};
use super::transcript_tail::{temp_env, temp_folder, temp_paths};
use super::{sidecar, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::{self, OsKind, fs};
use crate::secrets;
use crate::timefmt;

/// The budget when the caller names none, in ms.
const BUDGET_MS: i64 = 8000;

/// `index($p, "$r/") == 0`; on Windows W-PATH-3's rule.
fn under(p: &PStr, root: &[u8]) -> bool {
    if OsKind::HOST == OsKind::Windows {
        return plat::is_inside(&p.b, root, OsKind::Windows);
    }
    let root = PStr::bytes(&util::join(&[root, b"/"]));
    p.key_form().starts_with(&root.key_form())
}

/// sweep::_temp_root: under /tmp, /var/folders (also as /private has them) or $TMPDIR, as set or real.
pub(super) fn temp_root(p: &PStr) -> bool {
    if !util::is_abs(&p.b) {
        return false;
    }
    let b = p.b.strip_prefix(b"/private").unwrap_or(&p.b);
    if b.starts_with(b"/tmp/") || b.starts_with(b"/var/folders/") {
        return true;
    }
    let env = temp_env();
    let Some(t) = temp_folder(env.as_deref()) else {
        return false;
    };
    let real = fs::real_path(t);
    let mut roots = [Some(t), real.as_deref()].into_iter().flatten();
    roots.any(|r| !r.is_empty() && under(p, r))
}

/// A path that a session named, as this system opens it. On Windows the Bash tool is Git Bash: its `/c/x` is
/// `C:/x`, and its `/tmp` is the user's temp folder (`tmp`). None: no place here has that name. On unix a
/// path is its own name.
fn place(p: &PStr, tmp: Option<&[u8]>, os: OsKind) -> Option<PStr> {
    if os == OsKind::Unix || plat::is_absolute(&p.b, os) {
        return Some(p.clone());
    }
    let b = match p.b.strip_prefix(b"/tmp/") {
        Some(rest) => util::join(&[tmp?, b"/", rest]),
        None if p.b.starts_with(b"/") => crate::skills::prune_paths::told(&p.b, os)?,
        None => return None,
    };
    Some(PStr { b, utf8: p.utf8 })
}

/// [`place`] on this machine.
pub(crate) fn here(p: &PStr) -> Option<PStr> {
    let env = temp_env();
    place(p, temp_folder(env.as_deref()), OsKind::HOST)
}

/// A temp path of unix that has no place here (Windows): it is printed as missing, never dropped unsaid.
fn elsewhere(p: &PStr) -> bool {
    let b = p.b.strip_prefix(b"/private").unwrap_or(&p.b);
    (b.starts_with(b"/tmp/") || b.starts_with(b"/var/folders/"))
        && !b.split(|&c| c == b'/').any(|x| x == b"..")
}

/// sweep::_in_scope (RRP-07): the path as cleaned and as real must both be under a temp root, so neither a
/// `..` nor a link leads out of one; a tasks/*.output counts wherever it is (its target still goes
/// through the gates).
fn in_scope(p: &PStr) -> bool {
    if !util::is_abs(&p.b) {
        return false;
    }
    let Some(clean) = fs::clean_path(&p.b, None) else {
        return false;
    };
    if evidence::is_task_output(&clean, false) {
        return true;
    }
    let real = match fs::path(&p.b).exists() {
        true => util::abs_path(&p.b),
        false => fs::real_path(&p.b),
    };
    let clean = PStr {
        b: clean,
        utf8: p.utf8,
    };
    real.is_some_and(|r| temp_root(&clean) && temp_root(&PStr::bytes(&r)))
}

/// The candidates, each once.
#[derive(Default)]
struct Found {
    seen: std::collections::HashSet<Vec<u8>>,
    list: Vec<PStr>,
}

impl Found {
    fn add(&mut self, p: PStr) {
        if self.seen.insert(p.key_form().into_owned()) {
            self.list.push(p);
        }
    }

    /// `_in_scope($p) && !$seen{$p}++`. A file that is there goes by its name here, another as it was named.
    fn cited(&mut self, p: PStr) {
        match here(&p) {
            Some(q) if in_scope(&q) => {
                let there = fs::path(&q.b).exists();
                self.add(if there { q } else { p });
            }
            None if cfg!(windows) && elsewhere(&p) => self.add(p),
            _ => {}
        }
    }
}

/// sweep::candidates.
pub fn candidates(sid_dir: &[u8], transcript: Option<&[u8]>) -> Vec<PStr> {
    let mut found = Found::default();
    let list = util::join(&[sid_dir, b"/paths.jsonl"]);
    if fs::path(&list).is_file() {
        let raw = fs::read_file(&list, None).unwrap_or_default();
        for line in raw.split_inclusive(|&c| c == b'\n') {
            let row = jsonc::decode(line).ok().filter(util::is_hash);
            let Some(row) = row else { continue };
            if let Some(Val::Arr(l)) = row.get("paths") {
                l.iter()
                    .filter_map(util::plain)
                    .for_each(|p| found.cited(p));
            }
            if let Some(p) = util::plain_at(&row, "path") {
                found.cited(p);
            }
        }
    } else {
        for p in temp_paths(transcript, temp_env().as_deref()) {
            found.cited(PStr::bytes(&p));
        }
    }
    if let Some(Val::Arr(tasks)) = sidecar::newest(sid_dir)
        .as_ref()
        .and_then(|s| s.get("tasks"))
    {
        for t in tasks.iter().filter(|t| util::is_hash(t)) {
            match t.get("output_path") {
                None | Some(Val::Null) => {}
                Some(p) => found.add(secrets::name_of(p)),
            }
        }
    }
    found.list
}

/// What is swept.
#[derive(Clone, Debug)]
pub struct Ask<'a> {
    pub id6: &'a [u8],
    pub nonce: Option<&'a [u8]>,
    /// The copy's name without `.md`: the evidence folder's.
    pub stem: PStr,
    pub transcript: Option<&'a [u8]>,
    /// None: 8 seconds.
    pub budget_ms: Option<i64>,
    /// The bucket whose evidence counts for the quota warning; None: no warning.
    pub bucket: Option<&'a PStr>,
}

/// How many files ended each way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub copied: usize,
    pub dup: usize,
    pub ref_only: usize,
    pub redacted: usize,
    pub withheld: usize,
    pub missing: usize,
    pub referenced_budget: usize,
}

impl Totals {
    fn add(&mut self, s: Status) {
        *match s {
            Status::Copied => &mut self.copied,
            Status::Dup => &mut self.dup,
            Status::RefOnly => &mut self.ref_only,
            Status::Redacted => &mut self.redacted,
            Status::Withheld => &mut self.withheld,
            Status::Missing => &mut self.missing,
            Status::ReferencedBudget => &mut self.referenced_budget,
        } += 1;
    }

    fn line(&self) -> PStr {
        PStr::ascii(&format!(
            "TOTAL copied={} dup={} ref_only={} redacted={} withheld={} referenced_budget={}",
            self.copied,
            self.dup,
            self.ref_only,
            self.redacted,
            self.withheld,
            self.referenced_budget
        ))
    }
}

/// sweep::run's answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Swept {
    /// 0, or 3 for a refusal.
    pub exit: i32,
    /// What the command prints.
    pub lines: Vec<PStr>,
    pub totals: Totals,
    pub rows: Vec<Row>,
    /// `off` (auto_evidence), or `swept` (another call has this compaction).
    pub skipped: Option<&'static str>,
    pub dest: Option<PStr>,
    pub ms: Option<i64>,
}

fn refused(why: &str) -> Swept {
    Swept {
        exit: 3,
        lines: vec![PStr::ascii(&format!("REFUSED: {why}"))],
        ..Swept::default()
    }
}

fn skipped(why: &'static str) -> Swept {
    Swept {
        lines: vec![Totals::default().line()],
        skipped: Some(why),
        ..Swept::default()
    }
}

/// `/\A[1-9][0-9]{0,6}\z/`: the ms STORE_TEST_SWEEP_BUDGET_MS names; any other text names none.
fn seam_ms(v: &str) -> Option<i64> {
    let ok = (1..=7).contains(&v.len()) && !v.starts_with('0');
    let ok = ok && v.bytes().all(|c| c.is_ascii_digit());
    ok.then(|| v.parse().ok()).flatten()
}

/// STORE_TEST_SWEEP_BUDGET_MS in place of the budget (test mode).
fn budget(given: Option<i64>) -> i64 {
    let seam = crate::seams::get("STORE_TEST_SWEEP_BUDGET_MS");
    let seam = seam.and_then(|v| seam_ms(v.to_str()?));
    seam.or(given).unwrap_or(BUDGET_MS)
}

/// sweep::run.
pub fn run(rc: &mut RunCtx, a: &Ask) -> Swept {
    if !util::truthy(Some(rc.settings.value("auto_evidence"))) {
        return skipped("off");
    }
    if !rc.root_ok("disposable_root") {
        return refused(rc.root_reason("disposable_root").unwrap_or("root-unsafe"));
    }
    let (Some(sid_dir), Some(watch)) = (rc.sid_dir(), rc.watch().map(<[u8]>::to_vec)) else {
        return refused("no-watch");
    };
    let day = timefmt::day(timefmt::now());
    let dest = util::cat(&[
        &PStr::bytes(rc.paths.disposable.as_deref().unwrap_or(b"")),
        &PStr::ascii(&format!("/{day}/")),
        &a.stem,
        &PStr::ascii("-evidence"),
    ]);
    // the claim names the folder too: `measure --nonce` finds this sweep's MANIFEST by it
    let nonce = PStr::bytes(a.nonce.unwrap_or(b""));
    let claim = util::cat(&[&nonce, &PStr::ascii("\t"), &dest, &PStr::ascii("\n")]);
    let file = util::join(&[&sid_dir, b"/swept/", a.id6]);
    if !crate::lock::write_excl(&file, &claim.b, 0o600).unwrap_or(false) {
        return skipped("swept");
    }
    util::trace("sweep");
    let t0 = timefmt::clock_ms();
    let deadline = t0 + budget(a.budget_ms);
    let index = util::join(&[&watch, b"/evidence-index.tsv"]);
    // the deadline holds inside a file too: the scan and the redaction stop at it, so a large file that
    // starts late does not carry the sweep past its caller's time limit
    let before = rc.scan_deadline.replace(deadline);
    let mut out = Swept::default();
    let (mut used, mut bytes) = (0, 0);
    let mut rules: Vec<PStr> = Vec::new();
    for p in candidates(&sid_dir, a.transcript) {
        let row = one(rc, &p, &dest, &mut used, &index, deadline);
        out.totals.add(row.status);
        for r in &row.rules {
            if !rules.iter().any(|x| util::eq(x, r)) {
                rules.push(r.clone());
            }
        }
        if matches!(row.status, Status::Copied | Status::Redacted) {
            bytes += row.bytes.unwrap_or(0);
        }
        out.lines.push(line(&p, &row));
        out.rows.push(row);
    }
    rc.scan_deadline = before;
    let made = fs::path(&dest.b).is_dir();
    if made {
        util::set_mode(&fs::path(&fs::dirname(&dest.b)), 0o700);
        util::set_mode(&fs::path(&dest.b), 0o700);
    }
    out.lines.push(out.totals.line());
    let ms = timefmt::clock_ms() - t0;
    if let Some(b) = a.bucket {
        out.lines.extend(quota(rc, b));
    }
    rules.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
    let t = out.totals;
    let text = |b: Option<&[u8]>| b.map_or(Val::Null, |b| Val::Str(PStr::bytes(b)));
    let whole = |n: i64| Val::Num(Num::Iv(n));
    let fields = vec![
        ("nonce", text(a.nonce)),
        ("id6", text(Some(a.id6))),
        ("copied", number(t.copied)),
        ("dup", number(t.dup)),
        ("ref_only", number(t.ref_only)),
        ("redacted", number(t.redacted)),
        ("withheld", number(t.withheld)),
        ("missing", number(t.missing)),
        ("referenced_budget", number(t.referenced_budget)),
        ("bytes", whole(i64::try_from(bytes).unwrap_or(i64::MAX))),
        ("ms", whole(ms)),
        ("rules", Val::Arr(rules.into_iter().map(Val::Str).collect())),
        (
            "dest",
            match made {
                true => Val::Str(util::abbrev_text(&dest)),
                false => Val::Null,
            },
        ),
    ];
    rc.emit("sweep_evidence", fields);
    out.dest = Some(dest);
    out.ms = Some(ms);
    out
}

/// One candidate: past the deadline it is only named, and one that an error ends counts as missing.
fn one(rc: &mut RunCtx, p: &PStr, dest: &PStr, used: &mut u64, index: &[u8], deadline: i64) -> Row {
    let origin = Some(p.clone());
    // (Windows would read `/tmp/x` on the drive this call runs on)
    if cfg!(windows) && !util::is_abs(&p.b) {
        return Row {
            origin,
            ..Row::default()
        };
    }
    let late = || {
        let m = std::fs::metadata(fs::path(&p.b)).ok();
        Row {
            status: Status::ReferencedBudget,
            origin: Some(p.clone()),
            bytes: m.filter(|m| m.is_file()).map(|m| m.len()),
            ..Row::default()
        }
    };
    if timefmt::clock_ms() >= deadline {
        return late();
    }
    match evidence::copy(rc, p, dest, used, Caps::default(), Some(index)) {
        Ok(row) => row,
        Err(e) if e == secrets::OVER_BUDGET => late(),
        Err(_) => Row {
            origin,
            ..Row::default()
        },
    }
}

/// `<status>\t<origin>\t<copy or ->\t<bytes>\t<sha8>`.
fn line(origin: &PStr, r: &Row) -> PStr {
    let dash = || PStr::ascii("-");
    let fields = [
        PStr::ascii(r.status.label()),
        origin.clone(),
        r.copy.as_ref().map_or_else(dash, util::abbrev_text),
        r.bytes.map_or_else(dash, |b| PStr::ascii(&b.to_string())),
        r.sha8().map_or_else(dash, PStr::ascii),
    ];
    util::join_with("\t", &fields)
}

/// The `WARN quota <bucket> <mb>` line, with its row, when the bucket's evidence and copies are over
/// evidence_quota_mb (0: no quota).
fn quota(rc: &mut RunCtx, bucket: &PStr) -> Option<PStr> {
    const MB: f64 = 1024.0 * 1024.0;
    let sum = evidence::du(&[&bucket.b, &b"/evidence"[..]].concat())
        + evidence::du(&[&bucket.b, &b"/compact"[..]].concat());
    let sum = sum as f64;
    let q = match rc.settings.value("evidence_quota_mb") {
        Val::Null => number(500),
        v => v.clone(),
    };
    let limit = util::number_of(Some(&q));
    if limit <= 0.0 || sum <= limit * MB {
        return None;
    }
    let mb = (sum / MB + 0.5).trunc() as i64;
    let rel = below(bucket, rc.root().unwrap_or(b"")).unwrap_or_else(|| util::abbrev_text(bucket));
    let fields = vec![
        ("bucket", Val::Str(rel.clone())),
        ("mb", Val::Num(Num::Iv(mb))),
        ("quota_mb", q),
    ];
    rc.emit("warn_quota", fields);
    Some(util::cat(&[
        &PStr::ascii("WARN quota "),
        &rel,
        &PStr::ascii(&format!(" {mb}")),
    ]))
}

/// The bucket's path below the root, in the path's own form.
fn below(p: &PStr, root: &[u8]) -> Option<PStr> {
    let root = PStr::bytes(&util::join(&[root, b"/"]));
    let rest = p
        .key_form()
        .strip_prefix(root.key_form().as_ref())?
        .to_vec();
    Some(match p.utf8 {
        true => PStr {
            b: rest,
            utf8: true,
        },
        false => PStr::bytes(&p.b[root.b.len()..]),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_seam_reads_as_in_perl() {
        for (v, ms) in [("1", 1), ("300", 300), ("9999999", 9_999_999)] {
            assert_eq!(seam_ms(v), Some(ms));
        }
        for v in ["", "0", "01", "10000000", "-1", "1.5", "5\n", " 5", "x"] {
            assert_eq!(seam_ms(v), None, "{v:?}");
        }
    }

    #[test]
    fn git_bashs_names_of_a_temp_file() {
        let at = |p: &str, tmp: Option<&str>, os| {
            let p = place(&PStr::ascii(p), tmp.map(str::as_bytes), os)?;
            Some(String::from_utf8(p.b).unwrap())
        };
        let t = Some("C:/Homes/me/AppData/Local/Temp");
        for (p, want) in [
            (
                "/tmp/run.log",
                Some("C:/Homes/me/AppData/Local/Temp/run.log"),
            ),
            ("/c/t/run.log", Some("C:/t/run.log")),
            ("C:/t/run.log", Some("C:/t/run.log")),
            (r"C:\t\run.log", Some(r"C:\t\run.log")),
            ("/var/folders/ab/x", None),
            ("/private/tmp/x", None),
            ("tmp/x", None),
        ] {
            assert_eq!(at(p, t, OsKind::Windows).as_deref(), want, "{p}");
        }
        assert_eq!(at("/tmp/x", None, OsKind::Windows), None);
        assert_eq!(at("/tmp/x", t, OsKind::Unix).as_deref(), Some("/tmp/x"));
        assert_eq!(at("x/y", t, OsKind::Unix).as_deref(), Some("x/y"));
        for (p, want) in [
            ("/tmp/x", true),
            ("/private/tmp/x", true),
            ("/var/folders/ab/x", true),
            ("/tmp/../etc/x", false),
            ("/homes/me/x", false),
        ] {
            assert_eq!(elsewhere(&PStr::ascii(p)), want, "{p}");
        }
    }

    /// A temp file is swept by whichever name the session gave it, and one that is gone is told.
    #[cfg(windows)]
    #[test]
    fn a_temp_file_by_each_name() {
        let d = crate::testkit::fresh_dir("sweep-names").unwrap();
        let t = temp_env().unwrap();
        let name = format!("sweep-names-{}.log", std::process::id());
        let file = util::join(&[&t, b"/", name.as_bytes()]);
        std::fs::write(fs::path(&file), "x").unwrap();
        let drive = util::join(&[b"/", &file[..1], &file[2..]]);
        let tmp = util::join(&[b"/tmp/", name.as_bytes()]);
        let rows = [&tmp, &drive, &file, &b"/tmp/gone.log".to_vec()]
            .map(|p| format!("{{\"path\":\"{}\"}}\n", String::from_utf8_lossy(p)));
        std::fs::write(d.join("paths.jsonl"), rows.concat()).unwrap();
        let got = candidates(&fs::os_text(d.as_os_str()), None);
        std::fs::remove_file(fs::path(&file)).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
        let got: Vec<Vec<u8>> = got.into_iter().map(|p| p.b).collect();
        assert_eq!(got, [file, b"/tmp/gone.log".to_vec()]);
    }
}
