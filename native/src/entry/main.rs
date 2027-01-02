//! The Windows entry, the launcher's name with `.exe` in scripts/ (tests/launcher/SPEC.md): what src/launcher.tmpl is
//! for a shell, for a PC where no shell stands between Claude Code and the plugin. It picks the helper
//! for this call, Perl or native, starts it with the same arguments and streams, and gives back its
//! exit code; a hook always ends with 0 and an empty stderr.
//!
//! A program of its own beside the helper (Cargo.toml `[[bin]] entry`):
//! - `pick`: which helper (the routing list, the target, the manifest), no system call
//! - `paths`: the path forms it reads and writes, the home folder; no system call
//! - `words`: command lines and the environment of what it starts; no system call
//! - `table`: made by tools/build from src/native/routing.json and src/hooks.json
//! - `call`: one call from its start to its exit code; `end`: when a hook must be over
//! - `off` (HOOK-9), `perl` (PERL-1, PERL-2), `known` (SEL-7), `missing` (MISS-1)
//! - `sys`: every Windows call (the process, its job, the console, the clock)
//! - `border`: the paths among the arguments, as Git Bash's side spells them (CMD-3)
//! - `form`, `owner`: W-PATH-1's form and who owns a file; the helper takes these two, `border` and
//!   `table` as well (src/main.rs), so they name no module but each other
//!
//! It reaches no network, reads no setting of its own and writes two things: MISS-1's row and SEL-7's
//! marker. Elsewhere than on Windows it builds too, so its unit tests run there, and does nothing.

#![cfg_attr(not(windows), allow(dead_code))]

#[allow(dead_code)] // the helper uses the rest of it
mod border;
#[cfg(windows)]
mod call;
mod end;
#[allow(dead_code)] // the helper uses the rest of it
mod form;
#[cfg(windows)]
mod known;
mod missing;
mod off;
#[cfg(windows)]
mod owner;
mod paths;
#[cfg(windows)]
mod perl;
mod pick;
#[cfg(windows)]
mod sys;
mod table;
mod words;

#[cfg(windows)]
fn main() {
    sys::leave(call::run());
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("this program is the Windows entry; here the launcher in scripts/ starts the helper");
    std::process::ExitCode::from(2)
}
