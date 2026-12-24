//! `usage [--sid <id>] [--stdin]` (plugin/helper/cmd/usage.pl): the shared usage record for the
//! mod. With --stdin and --sid it first adds the session's own reading, one JSON object; then it
//! prints every entry that still counts. It always exits 0.
//!
//! It needs no run context, so it writes no preamble row and never hands over to Perl. A usage error
//! is one stderr line and nothing on stdout; an argument that ends with a newline (PF-2) is one.

use crate::args::{self, ArgsSpec};
use crate::corelib::ctx::Ctx;
use crate::corelib::{usagerec, util};
use crate::exit;
use crate::jsonc::{self, Val};
use crate::timefmt;
use std::ffi::OsString;
use std::io::{Read, Write};

pub const RUN: Option<crate::Run> = Some(run);

/// $STDIN_MAX: a longer input adds nothing.
const STDIN_MAX: usize = 65536;

fn run(argv: &[OsString]) -> i32 {
    let argv = args::bytes_of(argv);
    let spec = ArgsSpec {
        known: Some(&["sid"]),
        bools: &["stdin"],
        multi: &[],
    };
    let newline = args::ends_with_newline(argv.iter().map(Vec::as_slice));
    // no settings flag: this command does not load the settings (main.pl %SUB_LIBS)
    let known = |k: &str| matches!(k, "sid" | "stdin");
    let opt = args::parse(&argv, &spec)
        .ok()
        .filter(|o| o.rest.is_empty() && o.opt.iter().all(|(k, _)| known(k)));
    let Some(opt) = opt.filter(|_| !newline) else {
        exit::err_line("usage: usage [--sid <id>] [--stdin]");
        return 0;
    };
    let now = timefmt::now();
    // no root can be found only when this binary's own path cannot be read
    let ctx = Ctx::of_process().unwrap_or_else(|| Ctx::load(b""));
    let mut all = None;
    if opt.truthy("stdin") {
        let mut raw = Vec::new();
        let most = STDIN_MAX as u64 + 1;
        // what came before a failed read counts, as in Perl
        let _ = std::io::stdin().lock().take(most).read_to_end(&mut raw);
        let input = (1..=STDIN_MAX)
            .contains(&raw.len())
            .then(|| jsonc::decode(&raw).ok())
            .flatten()
            .filter(util::is_hash);
        if let Some(sid8) = usagerec::sid8(opt.value("sid"))
            && let Some(input) = input
            && let Some(Val::Arr(windows)) = input.get("windows")
        {
            let at = |v: &Val, k: &str| v.get(k).cloned().unwrap_or(Val::Null);
            let new: Vec<Val> = windows
                .iter()
                .filter(|w| util::is_hash(w))
                .map(|w| {
                    jsonc::map(vec![
                        ("kind", at(w, "kind")),
                        ("pct", at(w, "pct")),
                        ("resets_at", at(w, "resets_at")),
                        ("at", at(&input, "at")),
                        ("src", jsonc::s("plugin")),
                        ("sid8", sid8.clone()),
                    ])
                })
                .collect();
            all = Some(usagerec::note(&ctx, &new, now));
        }
    }
    let all = all.unwrap_or_else(|| usagerec::current(&ctx, now));
    let line = usagerec::report(&ctx, &all, now);
    let _ = std::io::stdout().lock().write_all(&line);
    0
}
