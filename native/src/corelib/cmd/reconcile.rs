//! `reconcile --sid S [--transcript PATH] [--cwd DIR] [--final] [--orphans [--full]]`
//! (plugin/helper/cmd/reconcile.pl): the reconciler for one session, then with `--orphans` the
//! cross-session finish pass. One line; an error of a lock's record comes after it, on stderr.

use crate::args::{self, Stop};
use crate::corelib::orphans::{self, Pass};
use crate::corelib::reconcile::{self, Ask, Counts};
use crate::corelib::watchcall;
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::watch::ctx::Waits;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

/// reconcile.pl's $FULL_MS: the budget of `--full`.
const FULL_MS: i64 = 10_000;

fn run(argv: &[OsString]) -> i32 {
    args::main(|| reconcile(&args::bytes_of(argv)))
}

fn reconcile(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("reconcile", None, argv)?;
    let mut rc = args::init_sid("reconcile", &opt, None)?;
    if opt.truthy("full") && !opt.truthy("orphans") {
        return Err(Stop::die("usage: --full needs --orphans"));
    }
    let text = |v: &[u8]| Val::Str(PStr::bytes(v));
    let here = || {
        let dir = std::env::current_dir().ok()?;
        Some(text(&fs::os_text(dir.as_os_str())))
    };
    let cwd = opt.value("cwd").map(text).or_else(here);
    let ask = Ask {
        transcript: opt.value("transcript").map_or(Val::Null, text),
        cwd: cwd.unwrap_or(Val::Null),
        budget_ms: 2000,
        last: opt.truthy("final"),
        cutoff: reconcile::cutoff(&rc),
    };
    let n = reconcile::run(&mut rc, &ask);
    if let Some(e) = n.lock_error {
        return Err(e.into());
    }
    let mut line = n.line();
    let mut err = None;
    if opt.truthy("orphans") {
        let how = if opt.truthy("full") {
            Pass {
                budget_ms: FULL_MS,
                max_sids: 1_000_000,
                full: true,
            }
        } else {
            Pass {
                budget_ms: orphans::PASS_MS,
                max_sids: orphans::MAX_SIDS,
                full: false,
            }
        };
        let o = orphans::pass(&mut rc, how, &mut |rc, n: &Counts, meta, left_ms| {
            let waits = Waits {
                files: n.waits.clone(),
                busy: n.busy,
            };
            let transcript = meta.get("transcript").cloned().unwrap_or(Val::Null);
            watchcall::finished(rc, waits, transcript, left_ms);
        });
        line.push_str(&format!(
            "; orphans finished={} kept={} left={}",
            o.finished, o.kept, o.left
        ));
        err = o.lock_error;
    }
    args::say(&line);
    err.map_or(Ok(0), |e| Err(e.into()))
}
