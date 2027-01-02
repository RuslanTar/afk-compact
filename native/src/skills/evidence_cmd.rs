//! evidence_cmd: `evidence --stage DIR [--keep P...] [--dispose P...] [--clone DIR...]`
//! (plugin/helper/lib/skills/evidence_cmd.pm): copies needed later go to `<bucket>/evidence/<stem>/`, the others
//! to today's `<disposable_root>/<date>/<stem>-evidence/`. Every byte written has passed the secret gate.

use super::cli::{self, Cli, End, Opts};
use super::clone_patches::{FILE_MAX, Patch, clone_patches};
use super::perl::S;
use super::restore::split_ext;
use super::sctx::Sctx;
use super::sutil::{self, abs_or, glue, str_at};
use super::{core, core_calls, stage, stamp, stamps};
use crate::args::GVal;
use crate::corelib::evidence::{self, Caps, Status};
use crate::corelib::{settings_read, spelled, util};
use crate::jsonc::{self, Num, PStr, Val};
use std::collections::VecDeque;
use std::ffi::OsString;

/// How many files a folder stands for.
const EXPAND_MAX: usize = 100;

#[derive(Clone, Copy, PartialEq)]
enum To {
    Keep,
    Dispose,
}

impl To {
    fn label(self) -> &'static str {
        match self {
            To::Keep => "keep",
            To::Dispose => "dispose",
        }
    }
}

/// One thing to copy: a file, or a clone's patch.
struct Job {
    to: To,
    path: Option<PStr>,
    patch: Option<Patch>,
}

/// What became of one job.
struct Done {
    status: &'static str,
    copy: Option<PStr>,
    bytes: Option<u64>,
    sha256: Option<String>,
    mtime: Option<String>,
    scan: Option<&'static str>,
    /// None: the row has none.
    rules: Option<Vec<PStr>>,
}

struct Row {
    done: Done,
    origin: PStr,
    label: Option<String>,
}

fn words(o: &Opts, key: &str) -> Vec<PStr> {
    let l = o.0.arrays.iter().find(|(k, _)| *k == key);
    let one = |v: &GVal| match v {
        GVal::Str(p) => Some(p.clone()),
        _ => None,
    };
    l.map_or(Vec::new(), |(_, l)| l.iter().filter_map(one).collect())
}

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("evidence", |out| {
        let o = cli::opts("evidence", None, argv)?;
        if let Some(a) = o.rest().first() {
            return Err(stamp::unexpected(a));
        }
        let [keep, dispose, clone] = ["keep", "dispose", "clone"].map(|k| words(&o, k));
        if keep.is_empty() && dispose.is_empty() && clone.is_empty() {
            return Err(End::usage("nothing to do"));
        }
        let mut st = stage::open_stage("evidence", o.text("stage"))?;
        if let Some(why) = core::roots_check(&st.ctx) {
            return Err(End::refuse(why));
        }
        evidence(&mut st, [keep, dispose, clone], out)?;
        Ok(0)
    })
}

/// The folders of one call.
struct Dirs {
    bucket: PStr,
    keep: PStr,
    dispose: PStr,
    index: PStr,
}

fn evidence(st: &mut stage::Stage, asked: [Vec<PStr>; 3], out: &mut Cli) -> Result<(), End> {
    let now = sutil::now();
    let empty = || PStr::ascii("");
    let word = |k: &str| str_at(&st.settings, k).unwrap_or_else(empty);
    let (bucket, stem) = (word("bucket"), word("stem"));
    let c = &mut st.ctx;
    let disposable = c.disposable.clone().unwrap_or_else(empty);
    let watch = c.watch.clone().unwrap_or_else(empty);
    let day = stamps::ymd(Some(now));
    let dirs = Dirs {
        keep: glue(&[&bucket, &"/evidence/", &stem]),
        dispose: glue(&[&disposable, &"/", &day, &"/", &stem, &"-evidence"]),
        index: glue(&[&watch, &"/evidence-index.tsv"]),
        bucket,
    };
    sutil::mkdir_p(&watch)?;
    let counts = |s: &str| matches!(s, "copied" | "redacted");
    let mut used: u64 = stage::evidence_rows(&st.dir)
        .iter()
        .filter(|r| {
            str_at(r, "status").is_some_and(|s| util::is(&s, "copied") || util::is(&s, "redacted"))
        })
        .map(|r| util::number_of(r.get("bytes")) as u64)
        .sum();

    let [keep, dispose, clone] = asked;
    let mut jobs = Vec::new();
    for (to, l) in [(To::Keep, keep), (To::Dispose, dispose)] {
        for path in l.iter().flat_map(expand) {
            let path = Some(path);
            jobs.push(Job {
                to,
                path,
                patch: None,
            });
        }
    }
    for d in &clone {
        let l = clone_patches(c, d)?.into_iter();
        jobs.extend(l.map(|p| Job {
            to: To::Keep,
            path: None,
            patch: Some(p),
        }));
    }

    let mut rows = Vec::new();
    for j in &jobs {
        let src = j.path.as_ref().map(abs_or);
        let done = one(c, j, src.as_ref(), &dirs, used, now)?;
        if counts(done.status) {
            used += done.bytes.unwrap_or(0);
        }
        let origin = j.patch.as_ref().map(|p| p.label.clone());
        let origin = origin.or_else(|| src.clone()).unwrap_or_else(empty);
        let mut v = row_of(&done, &origin, src.as_ref(), j.to, now);
        let mut label = None;
        if let Some(n) = j.patch.as_ref().map(|p| p.partial).filter(|n| *n > 0)
            && done.copy.is_some()
        {
            let l = format!("partial ({n} withheld)");
            v.push(("label", jsonc::s(&l)));
            let m = format!("partial patch: {n} path(s) left out");
            v.push(("meaning", jsonc::s(&m)));
            label = Some(l);
        }
        let mut v = jsonc::map(v);
        spelled::turn(&mut v, &spelled::EVIDENCE, spelled::To::Record);
        let line = glue(&[&stamps::json_encode(&v), &"\n"]);
        stamp::append_line(&glue(&[&st.dir, &"/evidence.jsonl"]), &line)?;
        rows.push(Row {
            done,
            origin,
            label,
        });
    }
    say_rows(st, &rows, &dirs, now, out)
}

/// `defined $p && $p`.
fn there(p: &Option<PStr>) -> bool {
    p.as_ref().is_some_and(|p| !p.b.is_empty() && p.b != b"0")
}

/// The job's row in evidence.jsonl.
fn row_of(
    d: &Done,
    origin: &PStr,
    src: Option<&PStr>,
    to: To,
    now: i64,
) -> Vec<(&'static str, Val)> {
    let text = |p: Option<&PStr>| p.map_or(Val::Null, |p| Val::Str(p.clone()));
    let rules = |l: &Vec<PStr>| Val::Arr(l.iter().cloned().map(Val::Str).collect());
    vec![
        ("status", jsonc::s(d.status)),
        ("copy", text(d.copy.as_ref())),
        ("origin", text(Some(origin))),
        ("src", text(src)),
        (
            "bytes",
            d.bytes.map_or(Val::Null, |n| Val::Num(Num::Iv(n as i64))),
        ),
        ("sha256", jsonc::opt_str(d.sha256.as_deref())),
        ("mtime", jsonc::opt_str(d.mtime.as_deref())),
        ("scan", jsonc::opt_str(d.scan)),
        ("rules", d.rules.as_ref().map_or(Val::Null, rules)),
        ("where", jsonc::s(to.label())),
        ("ts", jsonc::s(&stamps::iso_local(Some(now)))),
    ]
}

fn one(
    c: &mut Sctx,
    j: &Job,
    src: Option<&PStr>,
    dirs: &Dirs,
    used: u64,
    now: i64,
) -> Result<Done, End> {
    let dest = match j.to {
        To::Keep => &dirs.keep,
        To::Dispose => &dirs.dispose,
    };
    if let Some(p) = &j.patch {
        if let Some(rules) = &p.withhold {
            // a path left out of a patch, or a patch the check refused: nothing is written
            return Ok(Done {
                status: "withheld",
                copy: None,
                bytes: p.bytes.as_ref().map(|b| b.len() as u64),
                sha256: p.bytes.as_ref().map(|b| crate::sha::hex256(b)),
                mtime: Some(stamps::iso_local(Some(now))),
                scan: Some("withheld"),
                rules: Some(rules.iter().map(|r| PStr::ascii(r)).collect()),
            });
        }
        if let Some(bytes) = &p.bytes {
            return gate_patch(c, p, bytes, dest, used);
        }
    }
    let file = src.filter(|s| sutil::exists(s) && !sutil::is_dir(s));
    let Some(src) = file else {
        return Ok(Done {
            status: "missing",
            copy: None,
            bytes: Some(0),
            sha256: Some(String::new()),
            mtime: None,
            scan: None,
            rules: None,
        });
    };
    sutil::mkdir_p(dest)?;
    let mut total = used;
    let caps = Caps {
        file_max: FILE_MAX as u64,
        ..Caps::default()
    };
    let index = Some(&dirs.index);
    let r = core_calls::evidence_copy(&mut c.rc, src, dest, &mut total, caps, index)?;
    Ok(Done {
        status: r.status.label(),
        copy: r.copy,
        bytes: Some(r.bytes),
        sha256: Some(r.sha256),
        mtime: r.mtime,
        scan: Some(r.scan),
        rules: Some(r.rules),
    })
}

/// skills::evidence_cmd::_gate_patch: a patch in memory through the gate, as a file goes: over the caps
/// nothing is copied; a refused path, or no list of them, or a hard hit withholds it; other hits are
/// redacted.
fn gate_patch(c: &mut Sctx, p: &Patch, bytes: &[u8], dest: &PStr, used: u64) -> Result<Done, End> {
    let done = |status: Status, scan: &'static str, rules: Vec<PStr>| Done {
        status: status.label(),
        copy: None,
        bytes: Some(bytes.len() as u64),
        sha256: Some(crate::sha::hex256(bytes)),
        mtime: Some(stamps::iso_local(None)),
        scan: Some(scan),
        rules: Some(rules),
    };
    let withheld = |rules| Ok(done(Status::Withheld, "withheld", rules));
    if bytes.len() > FILE_MAX {
        return Ok(done(Status::RefOnly, "ref-only", Vec::new()));
    }
    if (used + bytes.len() as u64) as f64 > evidence::total_max(&c.rc) {
        return withheld(vec![PStr::ascii("over-total")]);
    }
    let mut refused = p.paths.is_none();
    for path in p.paths.iter().flatten() {
        if refused {
            break;
        }
        refused = core_calls::denied_path(&mut c.rc, &glue(&[&p.top, &"/", path]))?;
    }
    if refused {
        return withheld(vec![PStr::ascii("deny-name")]);
    }
    let text = PStr::bytes(bytes);
    let hits = core::secrets_scan(&mut c.rc, &text)?;
    let mut ids: Vec<PStr> = Vec::new();
    for h in &hits {
        if !ids.iter().any(|i| util::eq(i, &h.rule)) {
            ids.push(h.rule.clone());
        }
    }
    if hits.iter().any(core::Hit::hard) {
        return withheld(ids);
    }
    let (text, status, scan) = if hits.is_empty() {
        (text, Status::Copied, "full")
    } else {
        let (red, _) = core_calls::secrets_redact(&mut c.rc, &text)?;
        (red, Status::Redacted, "redacted")
    };
    sutil::mkdir_p(dest)?;
    let (stem, ext) = split_ext(&PStr::ascii(&p.name));
    let to = stamps::unique_path(dest, &stem, ext)?;
    if !sutil::write_excl(&to, &text, 0o600)? {
        return Err(End::Die(glue(&[&"evidence: ", &to, &" exists"])));
    }
    Ok(Done {
        copy: Some(to),
        ..done(status, scan, ids)
    })
}

fn say_rows(
    st: &mut stage::Stage,
    rows: &[Row],
    dirs: &Dirs,
    now: i64,
    out: &mut Cli,
) -> Result<(), End> {
    let sha8 = |r: &Row| {
        let s = r.done.sha256.clone().unwrap_or_default();
        s.chars().take(8).collect::<String>()
    };
    for r in rows {
        let dash = || PStr::ascii("-");
        let sha = Some(sha8(r)).filter(|s| !s.is_empty());
        let mut l = vec![
            PStr::ascii(r.done.status),
            r.done.copy.clone().unwrap_or_else(dash),
            r.done
                .bytes
                .map_or_else(dash, |n| PStr::ascii(&n.to_string())),
            sha.map_or_else(dash, |s| PStr::ascii(&s)),
            one_line(&r.origin),
        ];
        l.extend(r.label.as_deref().map(PStr::ascii));
        out.say(&sutil::join(" ", &l));
    }
    let all = stage::evidence_rows(&st.dir);
    let any = |to: To| {
        all.iter().any(|r| {
            let at = str_at(r, "where").is_some_and(|w| util::is(&w, to.label()));
            at && util::truthy(r.get("copy"))
        })
    };
    if any(To::Keep) {
        let (n, b) = dir_size(&dirs.keep);
        let mb = b as f64 / 1_048_576.0;
        let size = format!("/ ({n} files, {mb:.1} MB; MANIFEST.tsv)");
        out.say(&glue(&[&"Evidence: ", &dirs.keep, &size]));
    }
    if any(To::Dispose) {
        let kd = st.ctx.setting_text("disposable_keep_days");
        let kd = kd.filter(|k| !k.b.is_empty() && k.b != b"0");
        let note = match kd {
            None => PStr::ascii("kept until you remove it"),
            Some(kd) => glue(&[&"retention ", &kd, &" days"]),
        };
        out.say(&glue(&[
            &"Disposable: ",
            &dirs.dispose,
            &"/ (",
            &note,
            &")",
        ]));
    }
    let shown = stamps::stamp(Some(now));
    if rows.iter().any(|r| r.done.status == "missing") {
        // a time the model may copy: noted as `stamp` notes its own
        stamp::note(&st.dir, now, &shown)?;
    }
    let c = &st.ctx;
    for r in rows {
        match r.done.status {
            "ref-only" => {
                let (n, sha) = (r.done.bytes.unwrap_or(0), sha8(r));
                let end = format!(" \u{2014} {n} B, sha256 {sha}");
                out.say(&glue(&[&"Ref-only: ", &r.origin, &end]));
            }
            "missing" => {
                let end = format!(" \u{2014} missing at {shown}");
                out.say(&glue(&[&"Volatile: ", &r.origin, &end]));
            }
            "withheld" => {
                let rules = r.done.rules.clone().unwrap_or_default();
                let end = if rules.iter().any(|r| util::is(r, "over-total")) {
                    let key = "evidence_total_max_mb";
                    let mb = settings_read::num_clamped(&c.rc.ctx, &c.rc.settings, key);
                    let mb = mb.map_or_else(|| "?".into(), |(n, _)| jsonc::fmt_num(n));
                    PStr::chars(&format!(" \u{2014} withheld: over-total ({key} {mb})"))
                } else {
                    let l = sutil::join(",", &rules);
                    let l = if rules.is_empty() {
                        l
                    } else {
                        glue(&[&" (", &l, &")"])
                    };
                    glue(&[&" \u{2014} withheld by the secret gate", &l])
                };
                out.say(&glue(&[&"Volatile: ", &one_line(&r.origin), &end]));
            }
            _ => {}
        }
    }
    let quota = st.ctx.setting_text("evidence_quota_mb").map(S);
    if let Some(q) = quota.filter(|q| q.m(r"\A\d+\z", "")) {
        let quota = util::number_of(Some(&Val::Str(q.0)));
        let size = |d: &str| dir_size(&glue(&[&dirs.bucket, &"/", &d])).1;
        if quota > 0.0 {
            let mb = (size("evidence") + size("compact")) as f64 / 1_048_576.0;
            if mb > quota {
                let mb = format!(" {}", (mb + 0.5) as i64);
                out.say(&glue(&[&"WARN quota ", &dirs.bucket, &mb]));
            }
        }
    }
    Ok(())
}

/// skills::evidence_cmd::_line: a control character as `?`.
fn one_line(p: &PStr) -> PStr {
    let flat = |c: &u8| if *c < 0x20 || *c == 0x7f { b'?' } else { *c };
    PStr {
        b: p.b.iter().map(flat).collect(),
        utf8: p.utf8,
    }
}

/// skills::evidence_cmd::_expand: a folder stands for its regular files, those nearest to it first.
fn expand(path: &PStr) -> Vec<PStr> {
    let abs = abs_or(path);
    if !sutil::is_dir(&abs) {
        return vec![path.clone()];
    }
    let mut files = Vec::new();
    let mut dirs = VecDeque::from([abs]);
    while files.len() < EXPAND_MAX
        && let Some(d) = dirs.pop_front()
    {
        for e in sutil::list_dir(&d) {
            let p = glue(&[&d, &"/", &e]);
            if sutil::is_link(&p) {
                continue;
            }
            if sutil::is_dir(&p) {
                if e.b != b".git" {
                    dirs.push_back(p);
                }
            } else if sutil::is_file(&p) {
                files.push(p);
                if files.len() >= EXPAND_MAX {
                    break;
                }
            }
        }
    }
    files
}

/// skills::evidence_cmd::_dir_size: how many files a folder holds, but for its MANIFEST.tsv, and their
/// bytes; no link is followed.
fn dir_size(d: &PStr) -> (usize, u64) {
    let (mut n, mut b) = (0, 0);
    if !sutil::is_dir(d) {
        return (0, 0);
    }
    let mut dirs = vec![d.clone()];
    while let Some(d) = dirs.pop() {
        for e in sutil::list_dir(&d) {
            let p = glue(&[&d, &"/", &e]);
            if sutil::is_link(&p) {
                continue;
            }
            if sutil::is_dir(&p) {
                dirs.push(p);
            } else if e.b != b"MANIFEST.tsv" {
                n += 1;
                b += sutil::lstat(&p).map_or(0, |m| m.len());
            }
        }
    }
    (n, b)
}
