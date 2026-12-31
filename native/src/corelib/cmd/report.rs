//! `report` and `report verify` (plugin/helper/cmd/report.pl).

use crate::args;
use std::ffi::OsString;

/// None until the command is ported (cmd/mod.rs).
pub const RUN: Option<crate::Run> = Some(run);

/// The work is in watchexport/cli.rs; its exit codes stand in report.pl.
fn run(argv: &[OsString]) -> i32 {
    args::main(|| crate::watchexport::cli::run(&args::bytes_of(argv)))
}
