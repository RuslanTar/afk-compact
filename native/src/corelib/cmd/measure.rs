//! `measure --sid S --compact [--cwd DIR] [--nonce N] [--copy FILE] [--transcript FILE] [--budget-ms MS]
//! [--all]`, `--compact --brief` and `--compact --facts` (plugin/helper/cmd/measure.pl). `measure
//! <handoff>`, and every call without `--compact`, is Perl's: it is handed over before anything is read
//! or written.

use crate::args::{self, Stop};
use crate::corelib::measure::{self, Given};
use crate::corelib::{gsd, nonce, util};
use crate::jsonc::PStr;
use crate::plat::fs;
use crate::timefmt;
use std::ffi::OsString;

/// None until skills::approvals gives the lines of `--copy`.
pub const RUN: Option<crate::Run> = None;

#[allow(dead_code)] // `RUN`'s, once it is set
fn run(argv: &[OsString]) -> i32 {
    args::main(|| compact(&args::bytes_of(argv)))
}

fn compact(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let t0 = timefmt::clock_ms();
    let opt = super::parse("measure", None, argv)?;
    if !opt.truthy("compact") {
        return Err(Stop::Perl);
    }
    let usage = |text: &str| Err(Stop::die(text));
    let mut rc = args::init_sid("measure", &opt, None)?;
    let id = opt.value("nonce");
    if id.is_some_and(|n| !nonce::valid(n)) {
        return usage("usage: --nonce is 8 lowercase hex");
    }
    let budget = opt.value("budget-ms");
    let count = |b: &[u8]| args::ascii_count(b, 6) && b[0] != b'0';
    if budget.is_some_and(|b| !count(b)) {
        return usage("usage: --budget-ms is a number of milliseconds");
    }
    let budget = budget.and_then(|b| std::str::from_utf8(b).ok()?.parse::<i64>().ok());
    // what is left of the whole call's budget
    let left = || budget.map(|b| b - (timefmt::clock_ms() - t0));
    let cwd = opt.value("cwd").map(<[u8]>::to_vec).or_else(measure::here);
    let cwd = cwd.as_deref();
    let copy = opt.value("copy");
    if opt.truthy("brief") {
        if copy.is_some() {
            return usage("usage: --brief takes no --copy");
        }
        args::out(&measure::brief(&mut rc, cwd));
        return Ok(0);
    }
    let transcript = opt.value("transcript").filter(|t| !t.is_empty());
    let transcript = transcript.map(fs::expand_tilde);
    let transcript = transcript.as_deref();
    if opt.truthy("facts") {
        if copy.is_some() {
            return usage("usage: --facts takes no --copy");
        }
        let text = measure::facts(&mut rc, cwd, id, transcript, left());
        measure::shown(&rc, &text);
        if !text.b.is_empty() {
            args::out(&text);
        }
        return Ok(0);
    }
    let approvals = copy.map(|c| approvals(&mut rc, &fs::expand_tilde(c), transcript, cwd));
    let given = Given {
        approvals: approvals.unwrap_or_default(),
        transcript,
        budget_ms: left(),
        all: opt.truthy("all"),
        // the mod puts this block in the resume block, whose first line defines <store>
        named: true,
        ..Given::default()
    };
    let facts = measure::compact(&mut rc, cwd, id, given);
    // with the time of this very print: the mod's resume block heads these facts with it
    let now = timefmt::stamp(timefmt::now());
    measure::shown(
        &rc,
        &util::cat(&[&gsd::lit(&now), &PStr::ascii("\n"), &facts]),
    );
    args::out(&facts);
    Ok(0)
}

/// The summary's approvals, checked.
fn approvals(
    _rc: &mut crate::corelib::rc::RunCtx,
    _copy: &[u8],
    _transcript: Option<&[u8]>,
    _cwd: Option<&[u8]>,
) -> Vec<PStr> {
    todo!("skills::approvals::checked_lines")
}
