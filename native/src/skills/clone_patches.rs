//! clone_patches: a scratch clone as patches for `evidence --clone` (plugin/helper/lib/skills/evidence_cmd.pm
//! `_git_bytes` to `_clone_patches`): one for each local commit, one for the uncommitted diff, built in memory.
//! A patch that touches a path the name gate refuses is built again without it.

use super::cli::End;
use super::core_calls::denied_path;
use super::sctx::Sctx;
use super::sutil::{abs_or, glue};
use super::{gitfacts, workfacts};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::proc::run;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;

/// evidence_cmd.pm's $FILE_MAX.
pub const FILE_MAX: usize = 10 * 1024 * 1024;
/// $CLONE_MAX.
const CLONE_MAX: usize = 50;

/// What the run loop takes for one patch, or for one path left out of a patch.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub name: String,
    pub label: PStr,
    pub top: PStr,
    /// None: there is nothing to write, nor to hash.
    pub bytes: Option<Vec<u8>>,
    /// The paths it touches; None when git did not say.
    pub paths: Option<Vec<PStr>>,
    /// How many paths it was built without.
    pub partial: usize,
    /// The rules that keep it back.
    pub withhold: Option<Vec<&'static str>>,
}

impl Patch {
    fn of(label: &PStr) -> Patch {
        Patch {
            name: String::new(),
            label: label.clone(),
            top: PStr::ascii(""),
            bytes: None,
            paths: None,
            partial: 0,
            withhold: None,
        }
    }
}

/// skills::evidence_cmd::_git_bytes: up to one byte over the file cap is kept, so a patch over the cap is
/// seen as such; None when git did not end with 0.
fn git_bytes(top: &PStr, args: &[&[u8]], stdin: Option<Vec<u8>>) -> Option<Vec<u8>> {
    if gitfacts::usable().is_none() {
        return None;
    }
    util::trace("git");
    let mut argv: Vec<OsString> = vec!["git".into(), "-C".into(), util::os_word(&top.b)];
    argv.extend(args.iter().map(|a| util::os_word(a)));
    let o = run::Opts {
        timeout_ms: 10_000,
        max_out: FILE_MAX + 1,
        stdin,
        env: run::perl_route_env(),
        ..run::Opts::default()
    };
    let r = run::run(&argv, &o);
    (r.exit == 0).then_some(r.out)
}

fn git(top: &PStr, args: &[&str]) -> Option<Vec<u8>> {
    let args: Vec<&[u8]> = args.iter().map(|a| a.as_bytes()).collect();
    git_bytes(top, &args, None)
}

/// `split /\0/, $out, -1` without the empty field at the end.
fn fields(out: &[u8]) -> Vec<Vec<u8>> {
    let mut l: Vec<Vec<u8>> = out.split(|&c| c == 0).map(<[u8]>::to_vec).collect();
    if l.last().is_some_and(Vec::is_empty) {
        l.pop();
    }
    l
}

/// skills::evidence_cmd::_name_status: the paths of each entry (two of a rename or a copy).
fn name_status(out: &[u8]) -> Option<Vec<Vec<Vec<u8>>>> {
    let mut f = fields(out).into_iter();
    let mut l = Vec::new();
    while let Some(st) = f.next() {
        let (k, n) = st.split_first()?;
        if !k.is_ascii_uppercase() || !n.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let count = if matches!(k, b'R' | b'C') { 2 } else { 1 };
        let p: Vec<Vec<u8>> = f.by_ref().take(count).collect();
        if p.len() < count || p.iter().any(Vec::is_empty) {
            return None;
        }
        l.push(p);
    }
    Some(l)
}

/// skills::evidence_cmd::_numstat_paths: the paths `git apply --numstat -z` lists, both of a rename.
fn numstat_paths(out: &[u8]) -> Option<BTreeSet<Vec<u8>>> {
    let count = |c: &[u8]| c == b"-" || (!c.is_empty() && c.iter().all(u8::is_ascii_digit));
    let mut f = fields(out).into_iter();
    let mut l = BTreeSet::new();
    while let Some(rec) = f.next() {
        let mut c = rec.splitn(3, |&c| c == b'\t');
        let (add, del, path) = (c.next()?, c.next()?, c.next()?);
        if !count(add) || !count(del) {
            return None;
        }
        if path.is_empty() {
            l.insert(f.next()?);
            l.insert(f.next()?);
        } else {
            l.insert(path.to_vec());
        }
    }
    Some(l)
}

/// The paths a patch touches, and of them (and of a rename's other side) the refused ones with their rule.
type Touched = (Vec<Vec<u8>>, BTreeMap<Vec<u8>, &'static str>);

/// skills::evidence_cmd::_blocked; None when git could not list the paths.
fn blocked(
    c: &mut Sctx,
    top: &PStr,
    plain: Option<Vec<u8>>,
    pairs: Option<Vec<u8>>,
) -> Result<Option<Touched>, End> {
    let all = plain.map(|o| {
        let l = fields(&o).into_iter();
        l.filter(|p| !p.is_empty()).collect::<Vec<_>>()
    });
    let (Some(all), Some(pairs)) = (all, pairs.and_then(|p| name_status(&p))) else {
        return Ok(None);
    };
    let mut denied = |p: &[u8]| denied_path(&mut c.rc, &glue(&[top, &"/", &util::text(p)]));
    let mut out = BTreeMap::new();
    for p in &all {
        if denied(p)? {
            out.insert(p.clone(), "deny-name");
        }
    }
    for e in pairs {
        let mut any = false;
        for p in &e {
            if denied(p)? {
                any = true;
                out.entry(p.clone()).or_insert("deny-name");
            }
        }
        if any && e.len() == 2 {
            for p in e {
                out.entry(p).or_insert("rename-from-denied");
            }
        }
    }
    Ok(Some((all, out)))
}

/// skills::evidence_cmd::_rebuild: the patch without its refused paths, then a row for each of them. The
/// whole patch is withheld when git fails, or when the new one does not list exactly the other paths.
fn rebuild(top: &PStr, label: &PStr, name: &str, touched: &Touched, build: &[&str]) -> Vec<Patch> {
    let (all, blocked) = touched;
    let row = |p: &Vec<u8>| Patch {
        withhold: Some(vec![blocked[p]]),
        ..Patch::of(&glue(&[label, &":", &util::text(p)]))
    };
    let out: Vec<Patch> = all
        .iter()
        .filter(|p| blocked.contains_key(*p))
        .map(row)
        .collect();
    let want: Vec<&Vec<u8>> = all.iter().filter(|p| !blocked.contains_key(*p)).collect();
    if want.is_empty() {
        return out;
    }
    let mut fail = Patch {
        withhold: Some(vec!["exclude-failed"]),
        ..Patch::of(label)
    };
    let with = |first: Patch, out: Vec<Patch>| [vec![first], out].concat();
    let mut args: Vec<Vec<u8>> = build.iter().map(|a| a.as_bytes().to_vec()).collect();
    args.extend([b"--".to_vec(), b".".to_vec()]);
    let exclude = |p: &Vec<u8>| [&b":(top,literal,exclude)"[..], p].concat();
    args.extend(blocked.keys().map(exclude));
    let args: Vec<&[u8]> = args.iter().map(|a| &a[..]).collect();
    let Some(patch) = git_bytes(top, &args, None).filter(|p| !p.is_empty()) else {
        return with(fail, out);
    };
    let part = Patch {
        name: format!("{name}.partial.patch"),
        label: label.clone(),
        top: top.clone(),
        paths: Some(want.iter().map(|p| util::text(p)).collect()),
        partial: out.len(),
        withhold: None,
        bytes: Some(patch.clone()),
    };
    // over the file cap the gate writes nothing, so there is nothing to check
    if patch.len() > FILE_MAX {
        return with(part, out);
    }
    fail.bytes = Some(patch.clone());
    let got = git_bytes(top, &[b"apply", b"--numstat", b"-z"], Some(patch));
    let got = got.and_then(|o| numstat_paths(&o));
    let want: BTreeSet<Vec<u8>> = want.into_iter().cloned().collect();
    let same = got.is_some_and(|got| got == want);
    with(if same { part } else { fail }, out)
}

/// skills::evidence_cmd::_clone_patches; a folder outside git gives one entry with no bytes.
pub fn clone_patches(c: &mut Sctx, clone: &PStr) -> Result<Vec<Patch>, End> {
    let src = abs_or(clone);
    let Some(top) = workfacts::where_is(&src).worktree else {
        return Ok(vec![Patch::of(&src)]);
    };
    let texts = |t: &Option<Touched>| {
        let l = t.as_ref()?.0.iter();
        Some(l.map(|p| util::text(p)).collect::<Vec<_>>())
    };
    let count = format!("--max-count={CLONE_MAX}");
    let args = [
        "rev-list",
        "--reverse",
        &count,
        "HEAD",
        "--not",
        "--remotes",
    ];
    let shas = gitfacts::git(&top.b, &args).map_or(Vec::new(), |o| o.lines());
    let is_sha = |b: &[u8]| {
        let hex = |c: &u8| c.is_ascii_digit() || (b'a'..=b'f').contains(c);
        b.len() == 40 && b.iter().all(hex)
    };
    let mut out = Vec::new();
    let shas = shas.iter().filter(|s| is_sha(&s.0.b));
    for (i, sha) in shas.enumerate() {
        let sha = String::from_utf8_lossy(&sha.0.b).into_owned();
        let name = format!("{:04}-{}", i + 1, &sha[..8]);
        let label = glue(&[&top, &"#", &&sha[..8]]);
        let tree = ["diff-tree", "--no-commit-id", "--name-only", "-r", "--root"];
        let plain = git(&top, &[&tree[..], &["--no-renames", "-z", &sha]].concat());
        let tree = ["diff-tree", "-r", "--root", "--no-commit-id", "-z"];
        let pairs = git(
            &top,
            &[&tree[..], &["--name-status", "-M", "-C", &sha]].concat(),
        );
        let t = blocked(c, &top, plain, pairs)?;
        if let Some(t) = t.as_ref().filter(|t| !t.1.is_empty()) {
            let build = ["format-patch", "--stdout", "--no-renames", "-1", &sha];
            out.extend(rebuild(&top, &label, &name, t, &build));
            continue;
        }
        let patch = git(&top, &["format-patch", "--stdout", "-1", &sha]);
        let Some(patch) = patch.filter(|p| !p.is_empty()) else {
            continue;
        };
        out.push(Patch {
            name: format!("{name}.patch"),
            top: top.clone(),
            bytes: Some(patch),
            paths: texts(&t),
            ..Patch::of(&label)
        });
    }
    let diff = git(&top, &["diff", "HEAD", "--binary"]);
    if let Some(patch) = diff.filter(|d| !d.is_empty()) {
        let label = glue(&[&top, &"#uncommitted"]);
        let plain = git(&top, &["diff", "HEAD", "--name-only", "--no-renames", "-z"]);
        let pairs = git(&top, &["diff", "HEAD", "-z", "--name-status", "-M", "-C"]);
        let t = blocked(c, &top, plain, pairs)?;
        if let Some(t) = t.as_ref().filter(|t| !t.1.is_empty()) {
            let build = ["diff", "HEAD", "--binary", "--no-renames"];
            out.extend(rebuild(&top, &label, "uncommitted", t, &build));
        } else {
            out.push(Patch {
                name: "uncommitted.patch".into(),
                top: top.clone(),
                bytes: Some(patch),
                paths: texts(&t),
                ..Patch::of(&label)
            });
        }
    }
    Ok(out)
}
