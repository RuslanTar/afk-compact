//! `prev-copy --sid S --actor main [--text] [--cwd DIR]` (plugin/helper/cmd/prev-copy.pl): the path of
//! this session's newest main copy by its frontmatter `date`, the home folder as `~`, or `none`; with
//! `--text` also `none` when that one is a pointer (no summary text in it).

use crate::args::{self, Stop};
use crate::corelib::{bucket, copies, util};
use crate::plat::fs;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| prev_copy(&args::bytes_of(argv)))
}

fn prev_copy(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("prev-copy", None, argv)?;
    let mut rc = args::init_sid("prev-copy", &opt, None)?;
    if opt.value("actor").is_some_and(|a| a != b"main") {
        return Err(Stop::die("usage: --actor main"));
    }
    let here = || {
        let dir = std::env::current_dir().ok()?;
        Some(fs::os_text(dir.as_os_str()))
    };
    let cwd = opt.value("cwd").map(<[u8]>::to_vec).or_else(here);
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let at = bucket::resolve(&mut rc, &sid, cwd.as_deref(), None, None)?;
    match copies::prev_copy(&rc, &sid, &at.path, opt.truthy("text")) {
        Some(p) => args::out(&util::abbrev(&p.b)),
        None => args::say("none"),
    }
    Ok(0)
}
