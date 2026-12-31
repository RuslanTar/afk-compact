//! `watch` (plugin/helper/cmd/watch.pl, whose header has the forms and the exit codes): `watch prune`
//! deletes old sessions' logs; `watch report` and `watch audit` are watchexport's. `watch backfill` is no
//! form: a usage error.

use crate::args::{self, SidForm, Stop};
use crate::exit;
use crate::jsonc::{Num, Val};
use crate::plat::fs;
use crate::watch::ctx::By;
use crate::watch::prune::prune;
use crate::watchexport::{cli, report};
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

const USAGE: [&str; 3] = [
    "usage: watch prune --days N [--sid S]",
    "       watch report [--since <N>d|<YYYY-MM-DD>|all] [--input DIR] [--export] [--out FILE]",
    "       watch audit [--since <N>d|<YYYY-MM-DD>|all] [--input DIR]",
];

fn run(argv: &[OsString]) -> i32 {
    args::main(|| {
        let argv = args::bytes_of(argv);
        let done = match argv.split_first() {
            Some((form, rest)) if form == b"report" => report::report(rest)?,
            Some((form, rest)) if form == b"audit" => report::audit_page(rest)?,
            Some((form, rest)) if form == b"prune" => prune_sessions(rest)?,
            _ => None,
        };
        Ok(done.unwrap_or_else(|| {
            USAGE.iter().for_each(|l| exit::err_line(l));
            64
        }))
    })
}

/// `[1-9][0-9]{0,4}`.
fn days(b: &[u8]) -> Option<i64> {
    let ok = (1..=5).contains(&b.len()) && b[0] != b'0' && b.iter().all(u8::is_ascii_digit);
    ok.then(|| b.iter().fold(0, |n, c| n * 10 + i64::from(c - b'0')))
}

/// The days, 30 when not given, and the session named; None: a usage error.
fn words(argv: &[Vec<u8>]) -> Option<(i64, Option<Vec<u8>>)> {
    let (mut n, mut sid) = (30, None);
    let mut a = argv.iter();
    while let Some(x) = a.next() {
        match x.as_slice() {
            b"--days" => n = days(a.next()?)?,
            b"--sid" => sid = Some(a.next().filter(|s| SidForm::WatchPrune.valid(s))?.clone()),
            x => n = days(x.strip_prefix(b"--days=")?)?,
        }
    }
    Some((n, sid))
}

/// `watch prune`; None: a usage error.
fn prune_sessions(argv: &[Vec<u8>]) -> Result<Option<i32>, Stop> {
    let Some((days, sid)) = words(argv) else {
        return Ok(None);
    };
    let mut run = cli::start()?;
    let ctx = &mut run.ctx;
    if sid.is_some() {
        ctx.sid = sid;
    }
    // under a refused log folder or handoff root nothing is deleted or written
    if let Some(why) = ctx.refused(&run.rc) {
        args::say(&format!("REFUSED: {why}"));
        return Ok(Some(3));
    }
    let r = prune(&ctx.watch, days, ctx.now);
    if fs::path(&ctx.watch).is_dir() {
        let n = |n: i64| Val::Num(Num::Iv(n));
        let f = vec![
            ("days", n(days)),
            ("files", n(r.files)),
            ("bytes", n(r.bytes)),
            ("sessions", n(r.sessions)),
            ("kept", n(r.kept)),
        ];
        let by = By {
            actor: Some(b"unknown"),
            writer: Some(b"helper"),
        };
        ctx.log_row("watch_prune", f, by);
    }
    args::say(&format!("pruned files={} bytes={}", r.files, r.bytes));
    Ok(Some(0))
}
