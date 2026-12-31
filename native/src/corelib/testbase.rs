//! `__test corelib`, part B's shared functions (B1): the Perl side of each name is in
//! native/tests/cmd_sweep.rs. The answers' forms are testcall.rs's.

use super::testcall::{Args, ascii, string};
use super::transcript_person::person_input;
use crate::jsonc::{self, Val};
use crate::plat::fs::Died;
use crate::testkit::Tv;

fn json(a: &Args, i: usize) -> Result<Val, String> {
    jsonc::decode(a.at(i)?).map_err(|e| e.0)
}

/// Outer Err: the line is wrong; None: no name of this file; inner Err: the Perl die text.
pub(super) fn call(a: &Args) -> Result<Option<Result<Tv, Died>>, String> {
    Ok(Some(Ok(match a.name {
        "person_input" => person_input(&json(a, 0)?)
            .map_or(Tv::Null, |p| Tv::Arr(vec![ascii(p.kind), string(&p.text)])),
        _ => return Ok(None),
    })))
}
