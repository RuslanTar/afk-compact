//! `migrate [--apply]` (plugin/helper/cmd/migrate.pl): copies what the old default state folders hold
//! (~/.claude/handoffs, ~/.claude/trash-staging) into the new ones, while those settings are the
//! defaults. Without `--apply` it only lists. Exit 0; 3 when a new folder is refused, a copy failed or
//! a folder could not be read; 64 usage. The rules of the copy: corelib/migrate.rs.

use crate::args::{self, Stop};
use crate::corelib::disposable_legacy::disposable_legacy;
use crate::corelib::migrate::{Found, Old, Walk, live_in};
use crate::corelib::paths::Moved;
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings_read::flags_from;
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::fs;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

/// $LIST_MAX: how many names a list shows.
const LIST_MAX: usize = 10;

fn run(argv: &[OsString]) -> i32 {
    args::main(|| migrate(&args::bytes_of(argv)))
}

/// A text of this file's own; one with a character outside ASCII is a character string, as in Perl.
fn t(s: &str) -> PStr {
    if s.is_ascii() {
        PStr::ascii(s)
    } else {
        PStr::chars(s)
    }
}

fn show(p: &[u8]) -> PStr {
    util::abbrev(p)
}

fn migrate(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("migrate", None, argv)?;
    if !opt.rest.is_empty() {
        return Err(Stop::die("usage: migrate [--apply]"));
    }
    let apply = opt.truthy("apply");
    let rc = RunCtx::start(Init {
        sub: "migrate",
        sid: Some(b"unknown".to_vec()),
        flags: flags_from(&opt),
        ..Init::default()
    })?;
    let mut out = vec![t(if apply {
        "migrate: copying (nothing is deleted, moved or overwritten)"
    } else {
        "migrate: dry run, nothing written (add --apply to copy; nothing is ever deleted, moved or overwritten)"
    })];
    let mut code = 0;
    let mut live_left = 0;
    for kind in [Old::Handoffs, Old::Disposable] {
        let found = one_root(&rc, kind, apply, &mut out)?;
        let Some(found) = found else { continue };
        let Some(found) = found else {
            code = 3;
            continue;
        };
        tell(&found, apply, &mut out);
        live_left += found.live.values().sum::<usize>();
        if !found.failed.is_empty() {
            code = 3;
        }
    }
    out.push(t(
        "the old folders stay where they are and are still read while these settings are the \
         defaults; once no session of an older version runs and you have checked the copies, you may \
         remove them yourself (paths recorded under them are then read in the new folders; unfinished \
         drafts and watcher files left out go with them)",
    ));
    if live_left > 0 {
        out.push(t(&format!(
            "{live_left} files of sessions still running were left out (listed above): run migrate \
             again after those sessions end"
        )));
    }
    out.iter().for_each(args::out);
    Ok(code)
}

/// One setting's old folder: None when there is nothing to copy, Some(None) when the new folder is
/// refused.
fn one_root(
    rc: &RunCtx,
    kind: Old,
    apply: bool,
    out: &mut Vec<PStr>,
) -> Result<Option<Option<Found>>, Stop> {
    let p = &rc.paths;
    let (moved, new, from_default) = match kind {
        Old::Handoffs => (Moved::Handoff, &p.root, p.from_default),
        Old::Disposable => (Moved::Disposable, &p.disposable, p.disposable_from_default),
    };
    let label = moved.key();
    let mut say = |parts: &[&PStr]| out.push(util::cat(parts));
    if !from_default {
        let to = new.as_deref().map_or_else(|| t("nothing"), show);
        let end = t("; only that folder is used, nothing to copy");
        say(&[&t(&format!("{label}: set to ")), &to, &end]);
        return Ok(None);
    }
    let (old, refused) = match kind {
        Old::Handoffs => (rc.legacy().map(<[u8]>::to_vec), rc.legacy_refused()),
        Old::Disposable => {
            let old = disposable_legacy(rc);
            (old.path, old.refused)
        }
    };
    let new = new.as_deref().unwrap_or(b"");
    let Some(old) = old else {
        let path = fs::clean_path(moved.legacy().as_bytes(), None);
        let path = path.map_or_else(|| t(""), |p| show(&p));
        match refused {
            Some(why) => {
                let head = t(&format!("{label}: old folder "));
                say(&[&head, &path, &t(&format!(" skipped ({why})"))]);
            }
            None => {
                let head = t(&format!("{label}: no old folder "));
                say(&[&head, &path, &t(", nothing to copy")]);
            }
        }
        return Ok(None);
    };
    say(&[
        &t(&format!("{label}: ")),
        &show(&old),
        &t(" -> "),
        &show(new),
    ]);
    if !rc.root_ok(label) {
        let why = rc.root_reason(label).unwrap_or("root-unsafe");
        say(&[&t(&format!("  new folder refused ({why}); nothing copied"))]);
        return Ok(Some(None));
    }
    if apply {
        fs::mkdir_p(new)?;
    }
    let live = match kind {
        Old::Handoffs => live_in(&util::join(&[&old, b"/.sessions/by-pid"])),
        Old::Disposable => Vec::new(),
    };
    let skip = fs::real_path(new);
    let walk = Walk {
        kind,
        old: &old,
        new,
        skip: skip.as_deref(),
        apply,
        live: &live,
    };
    let mut found = Found::default();
    walk.folder(b"", &mut found);
    Ok(Some(Some(found)))
}

/// The lines of one root.
fn tell(f: &Found, apply: bool, out: &mut Vec<PStr>) {
    let what = if apply {
        format!("copied: {} files", f.copied)
    } else {
        format!("to copy: {} files", f.files)
    };
    let mut line = format!(
        "  {what}, {:.1} MB \u{b7} already there: {} \u{b7} differ, left as they are: {} \u{b7} links and \
         special files skipped: {} \u{b7} drafts, watcher files, live records and locks left out: {}",
        f.bytes as f64 / 1_048_576.0,
        f.same,
        f.differ.len(),
        f.skipped,
        f.left_out
    );
    if apply || !f.failed.is_empty() {
        line += &format!(" \u{b7} failed: {}", f.failed.len());
    }
    out.push(t(&line));
    for (label, items) in [("differs", &f.differ), ("failed", &f.failed)] {
        let head = t(&format!("    {label}: "));
        let shown = items.iter().take(LIST_MAX);
        out.extend(shown.map(|i| util::cat(&[&head, &util::text(i)])));
        if items.len() > LIST_MAX {
            out.push(t(&format!("    (+{} more)", items.len() - LIST_MAX)));
        }
    }
    for (sid8, n) in &f.live {
        let head = t("  left out: live session ");
        out.push(util::cat(&[
            &head,
            &PStr::bytes(sid8),
            &t(&format!(": {n}")),
        ]));
    }
}
