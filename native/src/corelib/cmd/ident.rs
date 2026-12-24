//! `ident --sid S` (plugin/helper/cmd/ident.pl): one JSON line, which the mod keeps from
//! session.start on: the Claude Code process (`pid`, `pid_lstart`), `execpath_version`, `watch` (the
//! log folder in force after the root checks, null when both were refused), `restart` (the
//! restart_on_update setting) and `restart_reports`: the background restarts that failed after the
//! old process ended, each marked as reported here. They are looked for only while the setting is
//! not `off`.

use crate::args::{self, Stop};
use crate::corelib::{rc, restart, util};
use crate::jsonc::{self, Num, PStr, Val};
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| ident(&args::bytes_of(argv)))
}

fn ident(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("ident", None, argv)?;
    let mut rc = args::init_sid("ident", &opt, None)?;
    let claude = rc.claude().clone();
    let setting = match rc.settings.value("restart_on_update") {
        Val::Null => jsonc::s("off"),
        v => v.clone(),
    };
    let failed = if util::scalar(&setting).is_some_and(|s| util::is(&s, "off")) {
        Vec::new()
    } else {
        restart::report_failed(rc.watch(), restart::now_ms())
    };
    let report =
        |f: restart::Failed| jsonc::obj(vec![("short", f.short), ("to", f.to), ("code", f.code)]);
    let bytes = |b: Option<&[u8]>| b.map_or(Val::Null, |b| Val::Str(PStr::bytes(b)));
    args::out(&jsonc::encode(&jsonc::obj(vec![
        ("pid", Val::Num(Num::Iv(claude.pid))),
        (
            "pid_lstart",
            bytes(claude.lstart.as_deref().map(str::as_bytes)),
        ),
        (
            "execpath_version",
            rc::exec_version().map_or(Val::Null, Val::Str),
        ),
        ("watch", bytes(rc.watch())),
        ("restart", setting),
        (
            "restart_reports",
            Val::Arr(failed.into_iter().map(report).collect()),
        ),
    ])));
    Ok(0)
}
