//! restore: `verify <handoff>`, `restore-evidence <handoff> --to DIR` and `stash <path>`
//! (plugin/helper/lib/skills/restore.pm). Copies only, with private modes; nothing is moved or deleted.

use super::cli::{self, Cli, End, Opts};
use super::core_calls::{classify_file_hits, secrets_redact};
use super::perl::S;
use super::sctx::Sctx;
use super::stamps::{self, Copied};
use super::store::{self, Row};
use super::sutil::{self, glue};
use super::{core, sutil::abs_path};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::fs;
use std::collections::BTreeSet;
use std::ffi::OsString;

fn empty() -> PStr {
    PStr::ascii("")
}

/// `$r->{col} // ''`.
fn cell(r: &Row, col: &str) -> PStr {
    r.get(col).cloned().unwrap_or_else(empty)
}

/// `$a || $b`.
fn or(a: &PStr, b: &PStr) -> PStr {
    if a.b.is_empty() || a.b == b"0" {
        b.clone()
    } else {
        a.clone()
    }
}

/// skills::restore::_handoff_arg.
fn handoff_arg(o: &Opts, usage: &str) -> Result<PStr, End> {
    let [p] = o.rest() else {
        return Err(End::usage(usage));
    };
    let p = abs_path(p).filter(sutil::is_file);
    p.ok_or_else(|| End::refuse("not-found"))
}

/// `$name =~ /\A(.*?)((?:\.[^.]+)?)\z/`: a file's name and its last extension.
pub fn split_ext(name: &PStr) -> (PStr, PStr) {
    let n = S(name.clone());
    let c = n.cap(r"\A(.*?)((?:\.[^.]+)?)\z", "");
    c.map_or_else(|| (empty(), empty()), |c| (c.s(1).0, c.s(2).0))
}

pub fn verify(argv: &[OsString]) -> i32 {
    cli::main("verify", |out| {
        let o = cli::opts("verify", None, argv)?;
        let p = handoff_arg(&o, "verify <handoff>")?;
        let c = Sctx::new("verify", &[])?;
        let Some(rows) = store::read_manifest(&store::manifest_path(&p)) else {
            out.say_str("no manifest");
            return Ok(0);
        };
        for r in &rows {
            verify_row(&c, r, out);
        }
        Ok(0)
    })
}

/// One line: ok, missing, withheld, redacted or pruned.
fn verify_row(c: &Sctx, r: &Row, out: &mut Cli) {
    let mut say = |word: &str, p: &PStr| out.say(&glue(&[&word, &" ", p]));
    let (scan, origin) = (cell(r, "scan"), cell(r, "origin"));
    let copy = c.follow(&cell(r, "copy_path"));
    match &scan.b[..] {
        b"withheld" => return say("withheld", &origin),
        b"pruned" => return say("pruned", &or(&copy, &origin)),
        b"ref-only" => {
            let size = std::fs::metadata(fs::path(&origin.b)).ok().map(|m| m.len());
            let bytes = cell(r, "bytes");
            let n = util::number_of(Some(&crate::jsonc::Val::Str(bytes.clone())));
            let ok = size.is_some_and(|s| bytes.b.is_empty() || s as f64 == n);
            return say(if ok { "ok" } else { "missing" }, &origin);
        }
        _ => {}
    }
    if copy.b.is_empty() || !sutil::is_file(&copy) {
        return say("missing", &or(&copy, &origin));
    }
    if scan.b == b"redacted" {
        return say("redacted", &copy);
    }
    let sha = stamps::sha256_file(&copy).unwrap_or_default();
    if util::is(&cell(r, "sha256"), &sha) {
        say("ok", &copy);
    } else {
        say("missing", &glue(&[&copy, &" sha-differs"]));
    }
}

pub fn restore(argv: &[OsString]) -> i32 {
    cli::main("restore-evidence", |out| {
        let o = cli::opts("restore-evidence", None, argv)?;
        let p = handoff_arg(&o, "restore-evidence <handoff> --to DIR")?;
        let c = Sctx::new("restore-evidence", &[])?;
        let to = o.text("to").filter(|t| !t.b.is_empty());
        let to = to.ok_or_else(|| End::usage("--to DIR"))?;
        let rows = store::read_manifest(&store::manifest_path(&p));
        let rows = rows.ok_or_else(|| End::refuse("no-manifest"))?;
        let to = sutil::abs_or(to);
        sutil::mkdir_p(&to)?;
        for r in &rows {
            if matches!(
                &cell(r, "scan").b[..],
                b"withheld" | b"ref-only" | b"pruned"
            ) {
                continue;
            }
            let src = c.follow(&cell(r, "copy_path"));
            if src.b.is_empty() || !sutil::is_file(&src) {
                continue;
            }
            let (stem, ext) = split_ext(&sutil::basename(&src));
            let dest = stamps::unique_path(&to, &stem, ext)?;
            if stamps::copy_file(&src, &dest, 0o600)? == Copied::Done {
                out.say(&dest);
            }
        }
        Ok(0)
    })
}

/// The secret gate reads the file once, and what it read is what is written: a copy, or one with its hits
/// redacted and their rules named, never their values.
pub fn stash(argv: &[OsString]) -> i32 {
    cli::main("stash", |out| {
        let o = cli::opts("stash", None, argv)?;
        let src = handoff_arg(&o, "stash <path>")?;
        let mut c = Sctx::new("stash", &[])?;
        if let Some(why) = core::roots_check(&c) {
            return Err(End::refuse(why));
        }
        let gate = classify_file_hits(&mut c.rc, &src)?;
        if gate.verdict == "withhold" {
            return Err(End::refuse("withheld"));
        }
        let Some(raw) = gate.raw else {
            let why = [
                &"stash: the gate returned no scanned bytes for " as &dyn sutil::Part,
                &src,
            ];
            return Err(End::Die(glue(&why)));
        };
        let raw = PStr::bytes(&raw);
        let now = Some(sutil::now());
        let root = c.disposable.clone().unwrap_or_else(empty);
        let dir = glue(&[&root, &"/", &stamps::ymd(now), &"/stash"]);
        sutil::mkdir_p(&dir)?;
        let (stem, ext) = split_ext(&sutil::basename(&src));
        let stem = glue(&[&stamps::stem_time(now), &"_", &stem]);
        let dest = stamps::unique_path(&dir, &stem, ext)?;
        let mut write = |text: &PStr| match sutil::write_excl(&dest, text, 0o600)? {
            true => Ok(()),
            false => Err(End::die("stash: exists")),
        };
        if gate.verdict == "redact" {
            let (red, more) = secrets_redact(&mut c.rc, &raw)?;
            write(&red)?;
            let all: Vec<_> = gate.hits.iter().chain(&more).collect();
            for (word, hard) in [("hard", true), ("warn", false)] {
                let l = all.iter().filter(|h| h.hard() == hard);
                let l: BTreeSet<S> = l.map(|h| S(h.rule.clone())).collect();
                if !l.is_empty() {
                    let l: Vec<PStr> = l.into_iter().map(|r| r.0).collect();
                    let l = sutil::join(",", &l);
                    out.say(&glue(&[&"ADVISORY secret-", &word, &" rules=", &l]));
                }
            }
        } else {
            write(&raw)?;
        }
        out.say(&dest);
        Ok(0)
    })
}
