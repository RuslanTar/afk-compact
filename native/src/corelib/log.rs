//! log: content-free rows in the watcher's envelope (plugin/helper/lib/log.pm). Every row is one
//! O_APPEND write of at most 4 KB under the file's lock (`lock::append`, util::append's port).
//!
//! A field may repeat an envelope key (`writer` in a copy row): both are written, the envelope's
//! first, as Perl writes them (ROOT 2; jsonc.rs "Repeated keys").

use super::ctx::Ctx;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::Died;
use crate::timefmt;

/// log.pm's $MAX: a row's bytes, its newline included.
pub const MAX: usize = 4096;

/// What log::row takes from its caller; a null takes the default Perl gives it (`ts`: now,
/// `actor`: `unknown`, `writer`: `helper`, the others: null).
#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    pub ts: Val,
    pub sid: Val,
    pub actor: Val,
    pub writer: Val,
    pub pid: Val,
    pub cc_version: Val,
    pub turn_seq: Val,
}

impl Default for Envelope {
    fn default() -> Envelope {
        Envelope {
            ts: Val::Null,
            sid: Val::Null,
            actor: Val::Null,
            writer: Val::Null,
            pid: Val::Null,
            cc_version: Val::Null,
            turn_seq: Val::Null,
        }
    }
}

/// log::row: the envelope, then the fields: an object's pairs in order (`jsonc::obj`: Perl's list
/// of pairs), a hash's by key; no fields from anything else.
pub fn row(ctx: &Ctx, ev: &str, fields: Val, c: Envelope) -> Val {
    let or = |v: Val, d: &dyn Fn() -> Val| if v == Val::Null { d() } else { v };
    let mut kv: Vec<(PStr, Val)> = [
        ("v", Val::Num(Num::Iv(1))),
        (
            "ts",
            or(c.ts, &|| jsonc::s(&timefmt::iso(timefmt::now(), true))),
        ),
        ("ev", jsonc::s(ev)),
        ("sid", c.sid),
        ("actor", or(c.actor, &|| jsonc::s("unknown"))),
        ("writer", or(c.writer, &|| jsonc::s("helper"))),
        ("pid", c.pid),
        ("plugin_version", ctx.version.clone()),
        ("cc_version", c.cc_version),
        ("turn_seq", c.turn_seq),
    ]
    .into_iter()
    .map(|(k, v)| (PStr::ascii(k), v))
    .collect();
    match fields {
        Val::Obj(f) => kv.extend(f),
        Val::Map(mut f) => {
            f.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
            kv.extend(f);
        }
        _ => {}
    }
    Val::Obj(kv)
}

/// The line log::append writes, without its newline: `row-too-large` past [`MAX`] with it,
/// `row-not-one-line` for a text of several lines.
pub fn line(mut bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    while bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.len() + 1 > MAX {
        return Err("row-too-large".into());
    }
    if bytes.contains(&b'\n') {
        return Err("row-not-one-line".into());
    }
    Ok(bytes)
}

/// log::append of a row.
pub fn append(path: &[u8], row: &Val) -> Result<(), Died> {
    append_line(path, jsonc::encode_bytes(row))
}

/// log::append of a line that is encoded already (UTF-8 bytes).
pub fn append_line(path: &[u8], bytes: Vec<u8>) -> Result<(), Died> {
    let mut l = line(bytes)?;
    l.push(b'\n');
    crate::lock::append(path, &l)
}
