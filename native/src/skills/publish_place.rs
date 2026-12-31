//! publish_place: how `publish` puts files where they belong (plugin/helper/lib/skills/publish.pm): the
//! handoff's exclusive place, the claimed name a retry may fill, the recipes with what the plugin recorded
//! of their jobs, the attempts.

use super::lint::runtime_id;
use super::perl::{S, fmt, s};
use super::stamp::append_line;
use super::stamps::{iso_local, sha256_file};
use super::sutil::{self, glue, str_at};
use super::{core_calls, jobs};
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::plat::fs::{self, Died};
use std::collections::HashMap;
use std::io::{ErrorKind, Write};

/// publish::_place: links the checked temp file to the handoff's path, never over a file: true, it is
/// there; false, the name is taken (after a handoff turn's claim that is an error). Without hard links the
/// same bytes go into an exclusively created file, which is read back; when that fails, the file this call
/// made is removed, so that a retry finds the claim without a file.
pub fn place(tmp: &PStr, path: &PStr, content: &PStr, claimed: bool) -> Result<bool, Died> {
    let to = fs::path(&path.b);
    let taken = || {
        if claimed {
            let t = glue(&[&"handoff name taken after the handoff-turn claim: ", path]);
            return Err(Died(t.b));
        }
        Ok(false)
    };
    let mut there = false;
    if !crate::seams::get("STORE_TEST_PUBLISH_NOLINK").is_some_and(|v| v == "1") {
        match std::fs::hard_link(fs::path(&tmp.b), &to) {
            Ok(()) => return Ok(true),
            Err(e) => there = e.kind() == ErrorKind::AlreadyExists,
        }
    }
    if there || sutil::exists(path) || sutil::is_link(path) {
        return taken();
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let f = match o.open(&to) {
        Ok(f) => f,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return taken(),
        Err(e) => return Err(Died::at("create", &path.b, &e)),
    };
    let mine = id_of_open(&f);
    let r = fill(f, path, content);
    if r.is_err() {
        remove_own(path, mine);
    }
    r.map(|()| true)
}

/// Which file is open, asked of the handle: the path may name another one by now.
fn id_of_open(f: &std::fs::File) -> Option<String> {
    #[cfg(unix)]
    return fs::size_and_id(b"", &f.metadata().ok()?).map(|(_, id)| id);
    #[cfg(windows)]
    return fs::open_id(f).ok();
}

/// Removes the partial file of this call, and nothing else; no file when it is not known which one is its own.
fn remove_own(path: &PStr, mine: Option<String>) {
    let p = fs::path(&path.b);
    let now = std::fs::symlink_metadata(&p).ok().filter(|m| m.is_file());
    let now = now.and_then(|m| fs::size_and_id(&path.b, &m));
    let now = now.map(|(_, id)| id);
    if mine.is_some() && now == mine {
        let _ = std::fs::remove_file(&p);
    }
}

fn fill(mut f: std::fs::File, path: &PStr, content: &PStr) -> Result<(), Died> {
    if crate::seams::get("STORE_TEST_PUBLISH_FAIL").is_some_and(|v| v == "after-create") {
        let t = glue(&[&"write ", path, &": no space left on device (test)"]);
        return Err(Died(t.b));
    }
    f.write_all(&content.b)
        .map_err(|e| Died::at("write", &path.b, &e))?;
    crate::lock::close(f).map_err(|e| Died::at("close", &path.b, &e))?;
    util::set_mode(&fs::path(&path.b), 0o600);
    if sutil::read_file(path, None).is_none_or(|b| b != content.b) {
        return Err(Died(glue(&[&"read-back failed: ", path]).b));
    }
    Ok(())
}

/// publish::_claimed_free: nothing is at the claimed path, and it is a name this stage's publish picks.
pub fn claimed_free(p: &PStr, bucket: &PStr, stem: Option<&PStr>) -> bool {
    if sutil::exists(p) || sutil::is_link(p) || !util::eq(&sutil::dirname(p), bucket) {
        return false;
    }
    let name = S(sutil::basename(p));
    let rest = stem.and_then(|t| {
        let t = S(t.clone());
        (name.index(&t) == Some(0)).then(|| name.rest(name.offset(t.len())))
    });
    rest.is_some_and(|r| r.m(r"\A(?:-[0-9]+)?\.md\z", ""))
}

/// publish::_attempt: the number of this call on the stage; None when it cannot be noted.
pub fn attempt(dir: &PStr) -> Option<usize> {
    let f = glue(&[dir, &"/attempts.log"]);
    let row = PStr::ascii(&format!("{}\n", iso_local(None)));
    append_line(&f, &row).ok()?;
    let t = sutil::read_file(&f, None).unwrap_or_default();
    let n = t.iter().filter(|c| **c == b'\n').count();
    (n > 0).then_some(n)
}

/// publish::_template_rev: the built template the skill reads.
pub fn template_rev(plugin: &[u8]) -> Option<String> {
    let f = glue(&[
        &PStr::bytes(plugin),
        &"/skills/handoff/references/handoff-template.md",
    ]);
    sha256_file(&f).map(|h| h[..8].to_string())
}

/// publish::_jobs: the session's jobs, the newest row of each task.
pub fn recorded(sid_dir: Option<&PStr>) -> HashMap<S, Val> {
    let rows = sid_dir.map(core_calls::job_rows).unwrap_or_default();
    let is_job = |r: &Val| {
        let ev = str_at(r, "ev").or_else(|| str_at(r, "kind"));
        ev.is_some_and(|e| util::is(&e, "job"))
    };
    rows.into_iter()
        .filter(is_job)
        .filter_map(|r| Some((S(str_at(&r, "task_id")?), r)))
        .collect()
}

/// publish::_job_lines: a recipe of a recorded job gets `job: <id> · recorded` and the recorded command (a
/// withheld one is named), one with a runtime id alone `not recorded`.
pub fn job_lines(t: &S, jobs: &HashMap<S, Val>) -> S {
    let Some(id) = runtime_id(t).filter(|_| !t.m(r"^\s*job:", "m")) else {
        return t.clone();
    };
    let below = |t: &S, l: S| {
        t.with(r"^(\s*item:[^\n]*\n)", "m", |c: &super::perl::Cap| {
            fmt("{}{}\n", &[&c.s(1), &l])
        })
    };
    let Some(job) = jobs.get(&id) else {
        return below(t, fmt("job: {} · not recorded", &[&id]));
    };
    let cmd = match jobs::command_of(job) {
        Some(c) => S(core_calls::recipe_command(&c)),
        None => {
            let why = match job.get("command_withheld") {
                Some(Val::Arr(l)) => l.iter().filter_map(util::scalar).map(S).collect(),
                _ => vec![s("secret")],
            };
            fmt("(withheld: {})", &[&super::perl::join(",", &why)])
        }
    };
    let line = fmt("command: {}", &[&cmd]);
    let t = if t.m(r"^\s*command:", "m") {
        t.with(r"^(\s*)command:[^\n]*", "m", |c: &super::perl::Cap| {
            fmt("{}{}", &[&c.s(1), &line])
        })
    } else {
        below(t, line)
    };
    below(&t, fmt("job: {} · recorded", &[&id]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_took_the_place_stays() {
        let d = crate::testkit::fresh_dir("place-own").unwrap();
        let f = d.join("h.md");
        let path = PStr::bytes(&fs::os_text(f.as_os_str()));
        let read = || std::fs::read_to_string(&f).unwrap();
        // the file this call made goes elsewhere, and another writer's takes its place, before anything is asked
        let made = std::fs::File::create(&f).unwrap();
        std::fs::rename(&f, d.join("own")).unwrap();
        std::fs::write(&f, "another writer's").unwrap();
        let mine = id_of_open(&made);
        assert!(mine.is_some());
        drop(made);
        remove_own(&path, mine.clone());
        assert_eq!(read(), "another writer's");
        // nothing goes when it is not known which file is this call's
        remove_own(&path, None);
        assert_eq!(read(), "another writer's");
        std::fs::remove_file(&f).unwrap();
        // a link to this call's own file is not that file
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(d.join("own"), &f).unwrap();
            remove_own(&path, mine.clone());
            assert!(f.symlink_metadata().is_ok());
            std::fs::remove_file(&f).unwrap();
        }
        std::fs::rename(d.join("own"), &f).unwrap();
        remove_own(&path, mine);
        assert!(!f.exists(), "its own partial file goes");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
