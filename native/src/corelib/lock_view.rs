//! Part of plugin/helper/lib/lock.pm: `peek`, `state` and `blocker`, which look at a lock without
//! taking it. The record is read and judged by lock.rs's own functions.

use super::util;
use crate::jsonc::{PStr, Val};
use crate::lock::{Rec, Verdict, judge, parse, read_raw};
use crate::plat::{OsKind, fs};
use crate::proc::ident;
use std::io::ErrorKind;

/// lock::peek: the record as `lock::with` reads it, the lock not taken; None without a file or
/// without a record in it. A file `with` could not open is [`Rec::Unreadable`].
pub fn peek(path: &[u8]) -> Option<Rec> {
    let opened = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(fs::path(path));
    let rec = match opened {
        Ok(mut f) => parse(read_raw(&mut f).as_deref()),
        Err(e) if e.kind() == ErrorKind::NotFound => return None,
        Err(_) => Rec::Unreadable,
    };
    (!matches!(rec, Rec::Empty)).then_some(rec)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Free,
    Held,
    Stale,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            State::Free => "free",
            State::Held => "held",
            State::Stale => "stale",
        }
    }
}

/// lock::state: as `lock::with` would judge the lock now; one whose record names no holder is free.
pub fn state(path: &[u8]) -> State {
    let Some(rec) = peek(path) else {
        return State::Free;
    };
    let host = PStr::chars(&ident::host());
    match judge(&rec, std::process::id(), &host, OsKind::HOST) {
        Verdict::Go => State::Free,
        Verdict::Wait => State::Held,
        Verdict::Stale(_) => match &rec {
            Rec::Obj(v) if util::truthy(v.get("pid")) => State::Stale,
            _ => State::Free,
        },
    }
}

/// lock::blocker: what a person must know and do when a lock stays held and no later call can take
/// it over by itself: a native Windows helper's record, one of another host, or a file that cannot
/// be read and written. None otherwise. On Windows a native record of this computer is judged by its
/// pid, so it needs nobody.
pub fn blocker(path: &PStr) -> Option<PStr> {
    let rec = peek(&path.b)?;
    let text = |parts: &[&str]| -> PStr {
        let end: Vec<PStr> = parts.iter().map(|p| PStr::ascii(p)).collect();
        let mut all = vec![&end[0], path];
        all.extend(&end[1..]);
        util::cat(&all)
    };
    let none = Val::Map(Vec::new());
    let (fields, native) = match &rec {
        Rec::Unreadable => {
            return Some(text(&[
                "the lock file ",
                " cannot be read and written: give your account both permissions on it, or delete it when no \
                 session uses this plugin",
            ]));
        }
        Rec::Obj(v) => (v, starts_native(v)),
        Rec::Cut(v) => (v, true),
        Rec::Corrupt(_) | Rec::Empty => (&none, false),
    };
    let here = PStr::chars(&ident::host());
    let host = fields.get("host").and_then(util::scalar);
    let pid = fields.get("pid").and_then(util::scalar).map(|p| p.b);
    let pid = pid.filter(|p| (1..=10).contains(&p.len()) && p.iter().all(u8::is_ascii_digit));
    let pid = pid.map(|p| String::from_utf8_lossy(&p).into_owned());
    let own = host.as_ref().is_none_or(|h| util::eq(h, &here));
    // another computer's record first: a pid of its says nothing about this one's processes
    if native && own {
        if OsKind::HOST == OsKind::Windows {
            return None;
        }
        return Some(match pid {
            None => text(&[
                "the lock ",
                " was left by a native Windows helper and names no pid: close every session that uses \
                 this plugin, then delete that file",
            ]),
            Some(p) => text(&[
                "the lock ",
                " is held by a native Windows helper, Windows pid ",
                &p,
                ": if Task Manager shows no helper of this plugin under that pid, delete that file",
            ]),
        });
    }
    let host = host.filter(|_| !own)?;
    let shown = |h: &PStr| -> String {
        let plain = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-');
        if (1..=255).contains(&h.b.len()) && h.b.iter().all(plain) {
            String::from_utf8_lossy(&h.b).into_owned()
        } else {
            "a name with other characters".to_string()
        }
    };
    let (host, here) = (shown(&host), shown(&here));
    let by = match pid {
        Some(p) => format!("{}pid {p}", if native { "Windows " } else { "" }),
        None => "an unknown pid".to_string(),
    };
    Some(text(&[
        "the lock ",
        " was taken on a computer named ",
        &host,
        ", by ",
        &by,
        "; this one is named ",
        &here,
        ": if ",
        &host,
        " is an old name of this computer and no helper runs under that pid, or no session on ",
        &host,
        " uses this folder, delete that file",
    ]))
}

fn starts_native(v: &Val) -> bool {
    let i = v.get("impl").and_then(util::scalar);
    i.is_some_and(|i| i.b.starts_with(b"native-win"))
}
