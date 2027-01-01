//! `cache [--sid <id>] [--stdin] [--json] [--note-usage] [--bar [--ascii] [--color
//! auto|always|never] [--short] [--left]]` (plugin/helper/cmd/cache.pl): whether the session's prompt
//! cache is warm, for a status line: one plain line, with `--bar` the meter, with `--json` the
//! `<plugin>-cache/v1` object. `--stdin` reads the status line's JSON.
//!
//! It loads no settings, writes nothing (but with `--note-usage` the shared usage record) and always
//! exits 0: a usage error says so on stderr, and with `--bar` nothing at all does.

use crate::args::{self, ArgsSpec, Parsed};
use crate::corelib::cache_bar::{self, Look};
use crate::corelib::ctx::Ctx;
use crate::corelib::{cache_report, usagerec, util};
use crate::jsonc;
use crate::{exit, plat, timefmt};
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

/// $STDIN_MAX: a longer input is not read as one.
const STDIN_MAX: usize = 1024 * 1024;
const VALUES: &[&str] = &["sid", "color"];
const BOOLS: &[&str] = &[
    "stdin",
    "json",
    "note-usage",
    "bar",
    "ascii",
    "short",
    "left",
];
const USAGE: &str = "usage: cache [--sid <id>] [--stdin] [--json] [--note-usage] [--bar [--ascii] \
                     [--color auto|always|never] [--short] [--left]]";

/// The arguments, or None: a usage error.
fn parse(argv: &[Vec<u8>]) -> Option<Parsed> {
    let spec = ArgsSpec {
        known: Some(VALUES),
        bools: BOOLS,
        multi: &[],
    };
    if args::ends_with_newline(argv.iter().map(Vec::as_slice)) {
        return None;
    }
    let opt = args::parse(argv, &spec).ok()?;
    // no settings flag: this command does not load the settings (main.pl %SUB_LIBS)
    let known = |k: &str| VALUES.contains(&k) || BOOLS.contains(&k);
    let color = opt.value("color");
    let ok = opt.rest.is_empty()
        && opt.opt.iter().all(|(k, _)| known(k))
        && color.is_none_or(|c| matches!(c, b"auto" | b"always" | b"never"));
    ok.then_some(opt)
}

fn run(argv: &[OsString]) -> i32 {
    let argv = args::bytes_of(argv);
    if argv.iter().any(|a| a == b"--bar") {
        // the meter shows nothing rather than an error (main.pl $QUIET)
        plat::stderr_to_null();
        plat::sigpipe_ignore();
    }
    let Some(opt) = parse(&argv) else {
        exit::err_line(USAGE);
        return 0;
    };
    // no root can be found only when this binary's own path cannot be read
    let ctx = Ctx::of_process().unwrap_or_else(|| Ctx::load(b""));
    let mut input = None;
    if opt.truthy("stdin") {
        let raw = super::read_stdin(STDIN_MAX + 1);
        if (1..=STDIN_MAX).contains(&raw.len()) {
            input = jsonc::decode(&raw).ok().filter(util::is_hash);
            if let Some(j) = &mut input {
                util::own_paths(j, plat::OsKind::HOST);
            }
        }
        if let Some(input) = input.as_ref().filter(|_| opt.truthy("note-usage")) {
            let new = usagerec::from_statusline(input, timefmt::now());
            usagerec::note(&ctx, new, timefmt::now());
        }
    }
    let r = cache_report::report(&ctx, opt.value("sid"), input.as_ref(), timefmt::now());
    if opt.truthy("json") {
        let mut line = jsonc::encode_bytes(&r);
        line.push(b'\n');
        exit::out(&line);
        return 0;
    }
    let line = if opt.truthy("bar") {
        cache_bar::bar(&r, look(&opt))
    } else {
        cache_bar::line(&r)
    };
    if let Some(l) = line.filter(|l| !l.b.is_empty()) {
        args::out(&l);
    }
    0
}

/// cmd_cache::bar_opts: the meter's look from the flags and the environment: ASCII with `--ascii`, a
/// locale that names another charset than UTF-8 (none set reads as UTF-8), or on Windows outside
/// Windows Terminal (Perl's rule for an MSYS perl); colour by `--color`, `auto` is on unless NO_COLOR
/// is set and not empty or TERM is dumb; short with `--short` or below 60 columns.
fn look(opt: &Parsed) -> Look {
    let env = |k: &str| util::env(k).filter(|v| !v.is_empty());
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter().find_map(env);
    let utf8 = |l: &[u8]| {
        let l = l.to_ascii_lowercase();
        l.windows(4).any(|w| w == b"utf8") || l.windows(5).any(|w| w == b"utf-8")
    };
    let color = match opt.value("color").unwrap_or(b"auto") {
        b"always" => true,
        b"never" => false,
        _ => env("NO_COLOR").is_none() && env("TERM").is_none_or(|t| t != b"dumb"),
    };
    let narrow = |c: Vec<u8>| {
        let n = std::str::from_utf8(&c).ok();
        let n = n.filter(|n| n.len() <= 5 && n.bytes().all(|b| b.is_ascii_digit()));
        n.and_then(|n| n.parse::<u32>().ok())
            .is_some_and(|n| (1..60).contains(&n))
    };
    Look {
        ascii: opt.truthy("ascii")
            || locale.is_some_and(|l| !utf8(&l))
            || (cfg!(windows) && util::env("WT_SESSION").is_none()),
        color,
        short: opt.truthy("short") || env("COLUMNS").is_some_and(narrow),
        left: opt.truthy("left"),
    }
}
