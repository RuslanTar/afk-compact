//! sidecar_write: the session's background tasks and scheduled prompts, kept in 20 slot files
//! `<watch>/<sid>/bg/slot-<k>.json` (plugin/helper/lib/sidecar.pm write), and the scratchpad's path
//! (note_scratchpad). Ids, kinds and states only: of a task's command its sha256 and its length.

use super::rc::number;
use super::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;
use crate::watch::io::{read_handle, rewrite_handle};
use std::collections::HashMap;
use std::fs::File;

const SLOTS: i64 = 20;
/// jobrec::records_of: the newest job row of each task, by the id's characters (`PStr::key_form`).
pub type RecordsOf = fn(Option<&[u8]>, &[PStr]) -> HashMap<Vec<u8>, Val>;

/// sidecar::_clean: a plain value whose text, a final newline apart, is 1 to `max` such characters.
fn clean(v: Option<&Val>, max: usize, ok: impl Fn(&u8) -> bool) -> Option<PStr> {
    let t = v.and_then(util::plain)?;
    let b = t.b.strip_suffix(b"\n").unwrap_or(&t.b);
    ((1..=max).contains(&b.len()) && b.iter().all(ok)).then_some(t)
}

fn id_of(t: &Val) -> Option<PStr> {
    clean(t.get("id"), 128, |c| {
        c.is_ascii_alphanumeric() || b"._:/-".contains(c)
    })
}

/// `type` and `status`: the value, or `other`.
fn word(t: &Val, key: &str) -> Val {
    let ok = |c: &u8| c.is_ascii_alphanumeric() || b"_ -".contains(c);
    match clean(t.get(key), 40, ok) {
        Some(_) => t.get(key).cloned().unwrap_or(Val::Null),
        None => jsonc::s("other"),
    }
}

/// `^/[^\n]{1,1024}$`.
fn is_output(p: &PStr) -> bool {
    let b = p.b.strip_suffix(b"\n").unwrap_or(&p.b);
    let n = util::length(&PStr {
        b: b.to_vec(),
        utf8: p.utf8,
    });
    b.first() == Some(&b'/') && !b.contains(&b'\n') && (2..=1025).contains(&n)
}

fn list<'a>(p: &'a Val, key: &str) -> impl Iterator<Item = &'a Val> {
    let l = match p.get(key) {
        Some(Val::Arr(l)) => l.as_slice(),
        _ => &[],
    };
    l.iter().filter(|v| util::is_hash(v))
}

/// The items with an id, each id once, the first of it.
fn once<'a>(items: impl Iterator<Item = &'a Val>) -> Vec<(PStr, &'a Val)> {
    let mut out: Vec<(PStr, &Val)> = Vec::new();
    for t in items {
        if let Some(id) = id_of(t)
            && !out.iter().any(|(i, _)| *i == id)
        {
            out.push((id, t));
        }
    }
    out.sort_by(|a, b| a.0.b.cmp(&b.0.b));
    out
}

/// sidecar::tasks_of: the tasks and the scheduled prompts' ids, sorted.
fn tasks_of(p: &Val, sid_dir: &[u8], records_of: RecordsOf) -> (Val, Val) {
    let tasks = once(list(p, "background_tasks"));
    let ids: Vec<PStr> = tasks.iter().map(|(id, _)| id.clone()).collect();
    let jobs = records_of(Some(sid_dir), &ids);
    let id = |t: &Val| t.get("id").cloned().unwrap_or(Val::Null);
    let one = |(name, t): &(PStr, &Val)| {
        let job = jobs.get(name.key_form().as_ref());
        let out = job.and_then(|j| util::plain_at(j, "output_path"));
        let source = job.and_then(|j| j.get("output_path_source")).cloned();
        let cmd = util::plain_at(t, "command").filter(|c| !c.b.is_empty());
        let sha = cmd.as_ref().map(|c| crate::sha::hex256(&c.b));
        jsonc::obj(vec![
            ("id", id(t)),
            ("type", word(t, "type")),
            ("status", word(t, "status")),
            (
                "output_path",
                out.filter(is_output).map_or(Val::Null, Val::Str),
            ),
            ("output_path_source", source.unwrap_or(Val::Null)),
            ("command_sha256", jsonc::opt_str(sha.as_deref())),
            (
                "command_chars",
                cmd.map_or(Val::Null, |c| number(util::length(&c))),
            ),
        ])
    };
    let crons = once(list(p, "session_crons"));
    (
        Val::Arr(tasks.iter().map(one).collect()),
        Val::Arr(crons.iter().map(|(_, c)| id(c)).collect()),
    )
}

/// slot.lock, open and locked; on a file system without locks open alone, as in Perl.
fn open_slots(path: &[u8]) -> Result<File, Died> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let f = o.open(fs::path(path));
    let f = f.map_err(|e| Died::from(format!("slot lock: {}", fs::os_reason(&e))))?;
    crate::lock::os_lock(&f, true);
    Ok(f)
}

/// sidecar::write: the next slot, only when the tasks are not those of the last one; the count and the
/// last hash are in slot.lock, under its lock.
pub fn write(
    sid_dir: &[u8],
    payload: &Val,
    source: &str,
    records_of: RecordsOf,
) -> Result<(), Died> {
    let (tasks, crons) = tasks_of(payload, sid_dir, records_of);
    let both = Val::Arr(vec![tasks, crons]);
    let hash = crate::sha::hex256(&jsonc::encode(&both).b)[..8].to_string();
    let Val::Arr(mut both) = both else {
        return Ok(());
    };
    let dir = util::join(&[sid_dir, b"/bg"]);
    fs::mkdir_p(&dir)?;
    let lock = util::join(&[&dir, b"/slot.lock"]);
    let mut f = open_slots(&lock)?;
    let st = match jsonc::decode(&read_handle(&mut f)) {
        Ok(v @ Val::Map(_)) => v,
        // Perl reads a key of it and dies
        Ok(v) if util::truthy(Some(&v)) => return Err("Not a HASH reference".to_string().into()),
        _ => Val::Map(Vec::new()),
    };
    let last = st.get("last").and_then(util::scalar);
    if last.is_some_and(|l| util::is(&l, &hash)) {
        return Ok(());
    }
    let n = util::number_of(st.get("n")) as i64;
    let next = Val::Num(Num::Iv(n + 1));
    let crons = both.pop().unwrap_or(Val::Null);
    let tasks = both.pop().unwrap_or(Val::Null);
    let mut line = jsonc::encode_bytes(&jsonc::obj(vec![
        ("v", Val::Num(Num::Iv(1))),
        ("ts", jsonc::s(&timefmt::iso(timefmt::now(), true))),
        ("seq", next.clone()),
        ("set_hash", jsonc::s(&hash)),
        ("source", jsonc::s(source)),
        ("tasks", tasks),
        ("crons", crons),
    ]));
    line.push(b'\n');
    let k = n.rem_euclid(SLOTS);
    let slot = util::join(&[&dir, format!("/slot-{k}.json").as_bytes()]);
    util::write_atomic(&slot, &line, 0o600)?;
    let mut count = jsonc::encode_bytes(&jsonc::map(vec![("n", next), ("last", jsonc::s(&hash))]));
    count.push(b'\n');
    rewrite_handle(&mut f, &count);
    Ok(())
}

/// sidecar::note_scratchpad: the payload's `scratchpad_dir` in `<sid dir>/scratchpad.json`; no row holds
/// the path.
pub fn note_scratchpad(sid_dir: &[u8], path: &PStr, source: &str) -> Result<(), Died> {
    let fits = util::length(path) <= 4096 && !path.b.iter().any(|c| matches!(c, b'\n' | b'\r'));
    if path.b.first() != Some(&b'/') || !fits {
        return Ok(());
    }
    let file = util::join(&[sid_dir, b"/scratchpad.json"]);
    let have = fs::read_file(&file, None).and_then(|r| jsonc::decode(&r).ok());
    let have = have.and_then(|j| util::plain_at(&j, "scratchpad_dir"));
    if have.is_some_and(|h| util::eq(&h, path)) {
        return Ok(());
    }
    let mut line = jsonc::encode_bytes(&jsonc::obj(vec![
        ("scratchpad_dir", Val::Str(path.clone())),
        ("source", jsonc::s(source)),
        ("ts", jsonc::s(&timefmt::iso(timefmt::now(), false))),
    ]));
    line.push(b'\n');
    util::write_atomic(&file, &line, 0o600)
}
