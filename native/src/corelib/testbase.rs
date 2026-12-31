//! `__test corelib`, part B's shared functions (B1): the Perl side of each name is in
//! native/tests/cmd_sweep.rs. The answers' forms are testcall.rs's; [`flat`] writes a number as text
//! too, since Perl's number is a text as well once it was matched or printed.

use super::rc::{Init, NeedsPerl, RunCtx};
use super::testcall::{Args, ascii, bytes, flag, list, num, obj, opt, string};
use super::transcript_person::person_input;
use super::{dispatch, frontmatter, git, sessions, settings, sidecar, util};
use crate::jsonc::{self, PStr, Val};
use crate::lock::{LockErr, Owner};
use crate::plat::fs::{self, Died};
use crate::testkit::Tv;

fn json(a: &Args, i: usize) -> Result<Val, String> {
    jsonc::decode(a.at(i)?).map_err(|e| e.0)
}

/// A value whose numbers are texts.
fn flat(v: &Val) -> Tv {
    match v {
        Val::Null => Tv::Null,
        Val::Bool(b) => Tv::Obj(vec![("bool".into(), Tv::num(u8::from(*b)))]),
        Val::Arr(l) => list(l, flat),
        Val::Obj(kv) | Val::Map(kv) => {
            let text = |k: &PStr| String::from_utf8_lossy(&k.key_form()).into_owned();
            let mut kv: Vec<(String, Tv)> = kv.iter().map(|(k, v)| (text(k), flat(v))).collect();
            kv.sort_by(|a, b| a.0.cmp(&b.0));
            Tv::Obj(kv)
        }
        v => util::scalar(v).map_or(Tv::Null, |p| string(&p)),
    }
}

fn some(v: Option<Val>) -> Tv {
    v.as_ref().map_or(Tv::Null, flat)
}

fn time(t: f64) -> Tv {
    ascii(&jsonc::fmt_nv(t))
}

/// Outer Err: the line is wrong; None: no name of this file; inner Err: the Perl die text.
pub(super) fn call(a: &Args) -> Result<Option<Result<Tv, Died>>, String> {
    Ok(Some(Ok(match a.name {
        "person_input" => person_input(&json(a, 0)?)
            .map_or(Tv::Null, |p| Tv::Arr(vec![ascii(p.kind), string(&p.text)])),
        "dispatch_read" => some(dispatch::read(a.opt(0), a.at(1)?, a.opt(2))),
        "dispatch_all" => list(&dispatch::all(a.at(0)?, a.at(1)?), |d| {
            Tv::Arr(vec![time(d.epoch), flat(&d.rec)])
        }),
        "dispatch_is" => {
            let r = json(a, 0)?;
            Tv::Arr(vec![
                flag(dispatch::is_native(Some(&r))),
                flag(dispatch::is_mod(Some(&r))),
            ])
        }
        "fm_read" => frontmatter::read_text(&PStr::bytes(a.at(0)?))
            .map_or(Tv::Null, |(h, b)| Tv::Arr(vec![flat(&h), string(&b)])),
        "fm_write" => fm_write(a)?,
        "git_measure" => measure(a)?,
        "sidecar" => some(sidecar::newest(a.at(0)?)),
        "first_row" => {
            let streams: Vec<Option<&[u8]>> = (1..a.list.len()).map(|i| a.opt(i)).collect();
            sessions::first_row(a.opt(0), &streams).map_or(Tv::Null, time)
        }
        "record_live" => flag(sessions::record_live(&json(a, 0)?)),
        "lineage" | "records_for" | "own_start" | "ended" | "session_key" | "as_session"
        | "with_lock" => run(a)?,
        _ => return super::gsd::testgsd::call(a),
    })))
}

/// The pairs as a JSON list: key, value, key, value.
fn fm_write(a: &Args) -> Result<Tv, String> {
    let Val::Arr(l) = json(a, 0)? else {
        return Err("pairs: not a list".into());
    };
    let text = |k: &Val| util::scalar(k).map(|k| String::from_utf8_lossy(&k.b).into_owned());
    let keys: Vec<String> = l.iter().step_by(2).filter_map(text).collect();
    let values = l.iter().skip(1).step_by(2).cloned();
    let pairs: Vec<(&str, Val)> = keys.iter().map(String::as_str).zip(values).collect();
    Ok(bytes(&frontmatter::write(&pairs)))
}

fn measure(a: &Args) -> Result<Tv, String> {
    let budget = a.opt(1).map(|_| a.str(1)).transpose()?;
    let budget = budget.map(|b| b.parse().map_err(|e| format!("{e}")));
    let m = git::measure(&git::Host, a.opt(0), budget.transpose()?);
    let mut kv = vec![("status", ascii(m.status.label()))];
    if m.status == git::Status::Ok {
        kv.extend([
            ("branch", m.branch.as_ref().map_or(Tv::Null, string)),
            ("head", opt(m.head.as_deref())),
            ("porcelain", list(&m.porcelain, string)),
            ("count", num(m.count)),
            ("ahead", num(m.ahead)),
            ("behind", num(m.behind)),
            ("upstream", ascii(m.upstream)),
            ("op", m.op.map_or(Tv::Null, ascii)),
            ("toplevel", opt(m.toplevel.as_deref())),
        ]);
    }
    Ok(obj(kv))
}

/// What needs a run context: a plugin root and a session id (or none), the function's own arguments up
/// to a `--` word, then flags.
fn run(a: &Args) -> Result<Tv, String> {
    let end = a.list.iter().position(|x| x.as_deref() == Some(&b"--"[..]));
    let end = end.ok_or("no -- among the arguments")?;
    let init = Init {
        sub: "sweep",
        sid: a.opt(1).map(<[u8]>::to_vec),
        flags: settings::flags_from(&a.flags(end + 1)?),
        ..Init::default()
    };
    let mut rc = match RunCtx::init(a.plugin()?, init) {
        Ok(rc) => rc,
        Err(NeedsPerl(l)) => return Ok(obj(vec![("needs_perl", list(&l, |k| ascii(k)))])),
    };
    let own = |i: usize| a.opt(i).filter(|_| i < end);
    let sid = own(2).unwrap_or(b"").to_vec();
    Ok(match a.name {
        "lineage" => some(sessions::lineage(&rc, &sid)),
        "records_for" => {
            let r = sessions::records_for(&rc, &sid);
            let live = |l: &sessions::Live| Tv::Arr(vec![bytes(&l.key), flat(&l.rec)]);
            obj(vec![
                ("n", num(r.n)),
                ("live", list(&r.live, live)),
                ("all", list(&r.all, live)),
                ("newest", some(r.newest)),
            ])
        }
        "own_start" => sessions::own_start(&rc, &sid).map_or(Tv::Null, |s| {
            Tv::Arr(vec![time(s.since), time(s.until), flag(s.coarse)])
        }),
        "ended" => flag(sessions::ended(&rc, &sid)),
        "session_key" => ascii(&sessions::key(rc.claude())),
        // the other session, the finisher (or none), its process as JSON or none
        "as_session" => {
            let by = own(3).map(PStr::bytes);
            let process = own(4).map(|_| json(a, 4)).transpose()?;
            let at = |v: &Val, k: &str| v.get(k).cloned().unwrap_or(Val::Null);
            let process = process.map(|p| (at(&p, "pid"), at(&p, "lstart")));
            let x = || vec![("x", jsonc::s("1"))];
            rc.emit("before", x());
            let seen = rc.as_session(&sid, by.as_ref(), process, |rc| {
                rc.emit("inside", x());
                let key = sessions::key(rc.claude());
                let (dir, by) = (rc.sid_dir(), rc.finished_by().cloned());
                Tv::Arr(vec![
                    opt(dir.as_deref()),
                    by.as_ref().map_or(Tv::Null, string),
                    ascii(&key),
                ])
            });
            rc.emit("after", x());
            Tv::Arr(vec![
                seen,
                opt(rc.sid_dir().as_deref()),
                rows(&rc, "/before-sid.classic.jsonl"),
                rows(&rc, "/other-sid.classic.jsonl"),
            ])
        }
        // the lock's path and what it holds first (or none)
        "with_lock" => {
            if let Some(old) = own(3) {
                std::fs::write(fs::path(&sid), old).map_err(|e| e.to_string())?;
            }
            let owner = Owner {
                sid: b"before-sid".to_vec(),
                actor: b"test".to_vec(),
            };
            let r = rc.with_lock(&sid, &owner, 40, |rc| {
                rc.emit("held", Vec::new());
                7
            });
            let r = match r {
                Ok(n) => num(n),
                Err(LockErr::Timeout) => ascii("lock-timeout"),
                Err(LockErr::Open(e) | LockErr::Write(e)) => bytes(&e.0),
            };
            let left = fs::read_file(&sid, None);
            let empty = flag(left.is_some_and(|l| l.is_empty()));
            Tv::Arr(vec![r, empty, rows(&rc, "/before-sid.classic.jsonl")])
        }
        _ => return Err(format!("corelib: unknown fn {}", a.name)),
    })
}

fn rows(rc: &RunCtx, name: &str) -> Tv {
    let watch = rc.watch().unwrap_or(b"");
    let raw = fs::read_file(&util::join(&[watch, name.as_bytes()]), None);
    opt(raw.as_deref())
}
