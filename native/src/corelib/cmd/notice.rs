//! `notice` (plugin/helper/cmd/notice.pl): the watcher's first-run notice, `claim --id ID` and
//! `text [--id ID]`. Not under args::init_sid: a call with no session is the session `unknown`, and
//! no row is written.

use crate::args::{self, Stop};
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings::flags_from;
use crate::corelib::{notice, util};
use crate::jsonc::PStr;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| body(&args::bytes_of(argv)))
}

fn body(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let (verb, rest) = match argv.split_first() {
        Some((v, rest)) => (Some(v.as_slice()), rest),
        None => (None, argv),
    };
    let spec = args::sub_spec("notice").expect("a subcommand");
    let opt = spec
        .parse_args_strict(verb, rest)
        .expect("an args subcommand with verbs")?;
    let sid = opt.value("sid");
    if sid.is_some_and(|s| !args::valid_sid(s)) {
        return Err(Stop::die("usage: --sid is not a session id"));
    }
    let rc = RunCtx::start(Init {
        sub: "notice",
        sid: Some(sid.unwrap_or(b"unknown").to_vec()),
        flags: flags_from(&opt),
        ..Init::default()
    })?;
    let id = opt.value("id");
    let bad_id = || Stop::die("usage: --id is lowercase letters, digits and -");
    if verb == Some(&b"text"[..]) {
        if id.is_some_and(|id| !notice::valid_id(id)) {
            return Err(bad_id());
        }
        args::out(&notice::text(&rc));
        return Ok(0);
    }
    args::need(&opt, &["id"])?;
    let id = id.filter(|id| notice::valid_id(id)).ok_or_else(bad_id)?;
    let watcher = util::scalar(rc.settings.value("watcher"));
    let watcher = watcher.unwrap_or_else(|| PStr::ascii("shadow"));
    if util::is(&util::trim(&util::lc(&watcher)), "off") {
        args::say("off");
        return Ok(0);
    }
    let Some(watch) = rc.watch() else {
        let why = rc.root_reason("log_dir").unwrap_or("no-watch");
        args::say(&format!("REFUSED: {why}"));
        return Ok(3);
    };
    match notice::claim(watch, id)? {
        Some(said) => {
            args::say(said);
            Ok(0)
        }
        None => {
            args::say("REFUSED: marker-unwritable");
            Ok(3)
        }
    }
}
