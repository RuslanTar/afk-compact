//! `handoff read <path> [--part N]` (plugin/helper/cmd/handoff.pl, lib/handoffread.pm `cli`): one
//! part of a handoff between a line that names it and the command for the next one. Exit 0, 64
//! (usage), 70 (a file that cannot be read). Nothing is written.

use crate::args::{self, Stop};
use crate::corelib::ctx::{self, Ctx};
use crate::corelib::handoff_read::{self, grouped};
use crate::corelib::util;
use crate::jsonc::PStr;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| read(&args::bytes_of(argv)))
}

/// `\A[1-9][0-9]{0,3}\z`.
fn part_number(b: &[u8]) -> Option<usize> {
    let ok = (1..=4).contains(&b.len()) && b[0] != b'0' && b.iter().all(u8::is_ascii_digit);
    ok.then(|| std::str::from_utf8(b).ok()?.parse().ok())?
}

fn read(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let words = argv.get(1..).unwrap_or(&[]);
    let opt = super::parse("handoff", argv.first().map(Vec::as_slice), words)?;
    let [path] = opt.rest.as_slice() else {
        return Err(Stop::die("usage: handoff read <path> [--part N]"));
    };
    let n = part_number(opt.value("part").unwrap_or(b"1"))
        .ok_or_else(|| Stop::die("usage: --part is a whole number from 1"))?;
    let path = util::text(path);
    let p = handoff_read::part(&path, n)?;
    let span = format!(
        "[handoff read \u{b7} part {n} of {} \u{b7} characters {}\u{2013}{} of {} \u{b7} ",
        p.count,
        grouped(p.from + 1),
        grouped(p.to),
        grouped(p.len)
    );
    let a = PStr::ascii;
    args::out(&util::cat(&[&PStr::chars(&span), &path, &a("]")]));
    args::out(&PStr {
        b: p.text.b.strip_suffix(b"\n").unwrap_or(&p.text.b).to_vec(),
        utf8: p.text.utf8,
    });
    if n >= p.count {
        args::say("[end of file]");
        return Ok(0);
    }
    let store = Ctx::of_process().and_then(|c| c.store_cmd());
    let store = store.map_or_else(|| a(""), |s| util::cat(&[&s, &a(" ")]));
    let word = ctx::store_word(&path).unwrap_or_else(|| util::cat(&[&a("'"), &path, &a("'")]));
    let part = a(&format!(" --part {}`]", n + 1));
    let next = [&a("[next: `"), &store, &a("handoff read "), &word, &part];
    args::out(&util::cat(&next));
    Ok(0)
}
