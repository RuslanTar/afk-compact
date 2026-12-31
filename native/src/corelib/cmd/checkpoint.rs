//! `checkpoint --sid S --nonce N [--budget-ms N] [--measured] [--cwd DIR] [--transcript PATH]`
//! (plugin/helper/cmd/checkpoint.pl): one JSON line of at most 6 KB.

use crate::args::{self, Stop};
use crate::corelib::checkpoint::{self, Ask};
use crate::corelib::{measure, nonce};
use crate::jsonc::PStr;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

/// The whole call's budget, and its most.
const BUDGET_MS: i64 = 10_000;

fn run(argv: &[OsString]) -> i32 {
    args::main(|| checkpoint(&args::bytes_of(argv)))
}

fn checkpoint(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("checkpoint", None, argv)?;
    let mut rc = args::init_sid("checkpoint", &opt, None)?;
    args::need(&opt, &["nonce"])?;
    let id = opt.value("nonce").unwrap_or(b"");
    if !nonce::valid(id) {
        return Err(Stop::die("usage: --nonce is 8 lowercase hex"));
    }
    let budget_ms = match opt.value("budget-ms") {
        None => BUDGET_MS,
        Some(b) if !b.is_empty() && b.iter().all(u8::is_ascii_digit) => {
            let n = b.iter().fold(0, |n: i64, d| {
                n.saturating_mul(10).saturating_add(i64::from(d - b'0'))
            });
            n.min(BUDGET_MS)
        }
        Some(_) => return Err(Stop::die("usage: --budget-ms is a number")),
    };
    let cwd = opt.value("cwd").map(<[u8]>::to_vec).or_else(measure::here);
    let ask = Ask {
        nonce: id,
        budget_ms,
        measured: opt.truthy("measured"),
        cwd: cwd.as_deref(),
        transcript: opt.value("transcript"),
    };
    let json = checkpoint::run(&mut rc, &ask)?;
    args::out(&PStr::bytes(&json));
    Ok(0)
}
