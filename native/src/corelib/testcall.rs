//! `__test corelib`: the core layer's functions one call a line, for native/tests/corelib.rs,
//! which runs the same lines through the Perl modules. HOME and the other variables are the
//! process's, so one process is one environment.
//!
//! in: `{"fn": NAME, "args": [byte value or null, ...]}`; out: `{"v": V}` or `{"err": TEXT}` (the
//! Perl die text, no newline). V says what Perl holds, not only what it prints: null for undef,
//! `"b:<hex>"` a byte string, `"c:<hex>"` a character string's internal bytes, a list of them.

use super::util;
use crate::jsonc::PStr;
use crate::testkit::{Ctx, Tv};

fn hex(tag: &str, b: &[u8]) -> Tv {
    Tv::Str(format!("{tag}:{}", crate::sha::hex(b)))
}

/// A Perl string, with its flag.
fn string(p: &PStr) -> Tv {
    hex(if p.utf8 { "c" } else { "b" }, &p.b)
}

fn bytes(b: &[u8]) -> Tv {
    hex("b", b)
}

/// `__test corelib` (module text).
pub fn call(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let name = input
        .get("fn")
        .and_then(Tv::as_str)
        .ok_or("in.fn: not a string")?;
    let mut args = Vec::new();
    for a in input
        .get("args")
        .and_then(Tv::as_arr)
        .ok_or("in.args: not a list")?
    {
        args.push(match a {
            Tv::Null => None,
            v => Some(ctx.bytes(v)?),
        });
    }
    let arg = |i: usize| -> Result<&[u8], String> {
        args.get(i)
            .and_then(|a| a.as_deref())
            .ok_or_else(|| format!("{name}: argument {i} missing"))
    };
    let answer: Result<Tv, String> = match name {
        "text" => Ok(string(&util::text(arg(0)?))),
        "abbrev" => Ok(string(&util::abbrev(arg(0)?))),
        "root_form" => Ok(util::root_form(arg(0)?).map_or(Tv::Null, |b| bytes(&b))),
        "posix_form" => Ok(bytes(&util::posix_form(arg(0)?))),
        "list_dir" => Ok(Tv::Arr(
            util::list_dir(arg(0)?).iter().map(|n| bytes(n)).collect(),
        )),
        // the data, then the file's mode bits are read by the test
        "write_atomic" => util::write_atomic(arg(0)?, arg(1)?, 0o600).map(|()| bytes(b"1")),
        "trim" => Ok(string(&util::trim(&util::text(arg(0)?)))),
        "lc" => Ok(string(&util::lc(&util::text(arg(0)?)))),
        other => return Err(format!("corelib: unknown fn {other}")),
    };
    Ok(Tv::Obj(vec![match answer {
        Ok(v) => ("v".to_string(), v),
        Err(e) => ("err".to_string(), bytes(e.as_bytes())),
    }]))
}
