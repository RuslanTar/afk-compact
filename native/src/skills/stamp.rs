//! stamp: `stamp --stage DIR` prints the time of now and notes it in the stage's stamps.log, the times the
//! publish lint accepts as printed by the helper (plugin/helper/lib/skills/stamp.pm); and the line writer
//! of the stage's own files (lib/skills/util.pm `append_line`).

use super::cli::{self, End};
use super::sutil::{self, glue};
use super::{stage, stamps};
use crate::jsonc::PStr;
use crate::plat::fs::Died;
use std::ffi::OsString;

/// skills::util::append_line: text with its newline to the end of a file, whose folder must be there.
pub fn append_line(path: &PStr, line: &PStr) -> Result<(), Died> {
    if !sutil::is_dir(&sutil::dirname(path)) || sutil::is_dir(path) {
        // lock::append would make the folder
        let mut o = std::fs::OpenOptions::new();
        o.append(true);
        if let Err(e) = o.open(crate::plat::fs::path(&path.b)) {
            return Err(Died::at("append", &path.b, &e));
        }
    }
    crate::lock::append(&path.b, &line.b).map_err(|e| {
        let open = [&b"open "[..], &path.b].concat();
        match e.0.strip_prefix(&open[..]) {
            Some(why) => Died([&b"append "[..], &path.b, why].concat()),
            None => e,
        }
    })
}

/// The row of one printed time.
pub fn note(dir: &PStr, now: i64, shown: &str) -> Result<(), Died> {
    let row = format!("{}\t{shown}\n", stamps::iso_local(Some(now)));
    append_line(&glue(&[dir, &"/stamps.log"]), &PStr::ascii(&row))
}

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("stamp", |out| {
        let o = cli::opts("stamp", None, argv)?;
        if let Some(a) = o.rest().first() {
            return Err(unexpected(a));
        }
        let st = stage::open_stage("stamp", o.text("stage"))?;
        let now = sutil::now();
        let shown = stamps::stamp(Some(now));
        note(&st.dir, now, &shown)?;
        out.say_str(&shown);
        Ok(0)
    })
}

/// `die skills::cli::usage('unexpected argument ' . $argv->[0])`.
pub fn unexpected(a: &PStr) -> End {
    End::Usage(glue(&[&"unexpected argument ", a]))
}
