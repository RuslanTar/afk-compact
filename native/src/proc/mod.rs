//! proc: child processes and process identity (steps 5 and 7), split by
//! step so the two lanes edit different files:
//! - `ident.rs` (step 5, with timefmt): lstart, alive(pid, lstart), the Claude Code parent walk
//!   (the spike's procid.rs; identity.pm).
//! - `run.rs` (step 7): util::run and util::which: a child in a process group (unix) or a Job
//!   Object (windows), timeouts, output caps (exit.rs has the clean-up list and
//!   `exit::child_wait` for util::run's 143).
//!
//! Each file holds its own libc and windows-sys calls (cfg(unix) / cfg(windows) items) with
//! rows under its own heading in netgate.tsv; this file stays as the skeleton made it.

pub mod ident;
pub mod run;
