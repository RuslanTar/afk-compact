//! cache_start: what a session's start and end write of the prompt cache's state, and the stable
//! launcher shim for status lines (plugin/helper/lib/cachestate.pm on_start, on_end, keep_shim).

use super::cachestate::{MAX_BYTES, base, delete, file, put, read_state, schema, set, time};
use super::ctx::Ctx;
use super::settings_source::{Kind, inline_key, load_source};
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::timefmt;
use std::cmp::Ordering;

/// cachestate::_update: the state, a new one with `create`, changed by `f` and written when it says so.
fn update(ctx: &Ctx, sid: &[u8], create: bool, f: impl FnOnce(&mut Val) -> bool) {
    let Some(path) = file(ctx, sid) else { return };
    let fresh = || {
        let sid = Val::Str(PStr::bytes(sid));
        create.then(|| jsonc::map(vec![("schema", Val::Str(schema(ctx))), ("sid", sid)]))
    };
    let Some(mut s) = read_state(ctx, &path, sid).or_else(fresh) else {
        return;
    };
    if !f(&mut s) {
        return;
    }
    set(&mut s, "updated_at", time(timefmt::now()));
    let mut line = jsonc::encode_bytes(&s);
    line.push(b'\n');
    put(&path, &line, 0o600);
}

/// `m{\A/} && length <= 4096 && !/[\x00-\x1f]/`.
fn is_plain_path(p: &PStr) -> bool {
    p.b.first() == Some(&b'/') && util::length(p) <= 4096 && !p.b.iter().any(|c| *c < 0x20)
}

/// cachestate::on_start: the session's transcript, and the session live again.
pub fn on_start(ctx: &Ctx, sid: &[u8], transcript: Option<&Val>) {
    let path = transcript.and_then(util::plain).filter(is_plain_path);
    update(ctx, sid, true, |s| {
        let mut changed = false;
        if let Some(p) = path {
            let have = s.get("transcript").and_then(util::scalar);
            if !have.is_some_and(|h| util::eq(&h, &p)) {
                set(s, "transcript", Val::Str(p));
                changed = true;
            }
        }
        if s.get("ended_at").is_some() {
            delete(s, "ended_at");
            changed = true;
        }
        changed
    });
}

/// cachestate::on_end: the session's end, on a state already kept.
pub fn on_end(ctx: &Ctx, sid: &[u8]) {
    update(ctx, sid, false, |s| {
        set(s, "ended_at", time(timefmt::now()));
        true
    });
}

/// cachestate::_sh_word: one single-quoted word of sh.
fn sh_word(p: &PStr) -> PStr {
    let mut b = b"'".to_vec();
    for c in &p.b {
        match c {
            b'\'' => b.extend_from_slice(b"'\\''"),
            c => b.push(*c),
        }
    }
    b.push(b'\'');
    PStr { b, utf8: p.utf8 }
}

/// cachestate::_shim_text: nothing printed, exit 0, once its launcher is gone.
fn shim_text(ctx: &Ctx, target: &PStr) -> PStr {
    let w = sh_word(target);
    let a = PStr::ascii;
    util::cat(&[
        &a("#!/bin/sh\n# "),
        &ctx.brand,
        &a(
            ": a fixed path to the installed plugin's helper, for status lines (README: the cache state in your status line); kept by its SessionStart hook.\n[ -x ",
        ),
        &w,
        &a(" ] || exit 0\nexec "),
        &w,
        &a(" \"$@\"\n"),
    ])
}

/// `'/(?:[^'\n]|'\\'')*'` at the start: the path it stands for, and what follows.
fn read_word(t: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let mut rest = t.strip_prefix(b"'")?;
    let mut out = Vec::new();
    loop {
        if let Some(more) = rest.strip_prefix(b"'\\''") {
            out.push(b'\'');
            rest = more;
        } else if let Some(more) = rest.strip_prefix(b"'") {
            return out.starts_with(b"/").then_some((out, more));
        } else {
            let (c, more) = rest.split_first()?;
            if *c == b'\n' {
                return None;
            }
            out.push(*c);
            rest = more;
        }
    }
}

/// cachestate::_shim_target: the launcher a shim of ours runs: this form, or the earlier one, which
/// did not look whether it is there and had no `'` in the path.
fn shim_target(t: &[u8]) -> Option<Vec<u8>> {
    const END: &[u8] = b" \"$@\"\n";
    let body = t.strip_prefix(b"#!/bin/sh\n# ")?;
    let (first, rest) = body.split_at(body.iter().position(|c| *c == b'\n')?);
    if !first.ends_with(b"kept by its SessionStart hook.") {
        return None;
    }
    let rest = &rest[1..];
    if let Some(r) = rest.strip_prefix(b"[ -x ") {
        let (checked, r) = read_word(r)?;
        let (run, r) = read_word(r.strip_prefix(b" ] || exit 0\nexec ")?)?;
        return (checked == run && r == END).then_some(run);
    }
    let path = rest.strip_prefix(b"exec '")?.strip_suffix(END)?;
    let path = path.strip_suffix(b"'")?;
    (path.starts_with(b"/") && !path.iter().any(|c| matches!(c, b'\'' | b'\n')))
        .then(|| path.to_vec())
}

/// `/\A([0-9]+)\.([0-9]+)\.([0-9]+)/`, as digits without zeros in front.
fn version_parts(v: &PStr) -> Option<[Vec<u8>; 3]> {
    let mut rest = v.b.as_slice();
    let mut out = [Vec::new(), Vec::new(), Vec::new()];
    for (i, part) in out.iter_mut().enumerate() {
        if i > 0 {
            rest = rest.strip_prefix(b".")?;
        }
        let (d, more) = util::digits(rest);
        if d.is_empty() {
            return None;
        }
        let zeros = d.iter().take_while(|c| **c == b'0').count();
        *part = d[zeros..].to_vec();
        rest = more;
    }
    Some(out)
}

/// cachestate::_vcmp by major, minor and patch; None when either has no such form.
fn version_cmp(a: Option<&Val>, b: Option<&Val>) -> Option<Ordering> {
    let parts = |v: Option<&Val>| version_parts(&util::scalar(v?)?);
    let (a, b) = (parts(a)?, parts(b)?);
    let one = |(a, b): (&Vec<u8>, &Vec<u8>)| a.len().cmp(&b.len()).then_with(|| a.cmp(b));
    let first = a.iter().zip(&b).map(one).find(|o| *o != Ordering::Equal);
    Some(first.unwrap_or(Ordering::Equal))
}

/// cachestate::installed: Claude Code installed this copy (never a --plugin-dir load).
fn installed(ctx: &Ctx) -> bool {
    let kind = || load_source(ctx, Some(&ctx.root)).kind;
    inline_key(ctx).is_none() && matches!(kind(), Kind::Cache | Kind::Synced | Kind::Marketplace)
}

/// cachestate::keep_shim: what it did. The shim runs this copy's launcher unless it runs a newer
/// version's that is still there; a file there that is no such shim is left alone.
pub fn keep_shim(ctx: &Ctx) -> &'static str {
    if !installed(ctx) {
        return "dev-load";
    }
    let target = ctx.launcher();
    if !fs::path(&target.b).is_file() {
        return "no-launcher";
    }
    if target.b.iter().any(|c| *c < 0x20) {
        return "unquotable";
    }
    let Some(base) = base(ctx) else {
        return "no-home";
    };
    let path = util::cat(&[
        &PStr::bytes(&base),
        &PStr::ascii("/bin/"),
        &ctx.brand,
        &PStr::ascii("-store"),
    ]);
    let shim = &path.b;
    let want = shim_text(ctx, &target);
    let there = std::fs::symlink_metadata(fs::path(shim));
    if there.as_ref().is_ok_and(|m| !m.is_file()) {
        return "foreign";
    }
    if there.is_ok() {
        let have = fs::read_file(shim, Some(4096));
        if have.as_deref() == Some(want.b.as_slice()) {
            return "same";
        }
        let Some(cur) = have.as_deref().and_then(shim_target) else {
            return "foreign";
        };
        if fs::path(&cur).is_file() {
            // <root>/scripts/<launcher> -> <root>/.claude-plugin/plugin.json
            let root = fs::dirname(&fs::dirname(&cur));
            let f = util::join(&[&root, b"/.claude-plugin/plugin.json"]);
            let m = fs::read_file(&f, Some(MAX_BYTES)).and_then(|r| jsonc::decode(&r).ok());
            let theirs = m.as_ref().and_then(|m| m.get("version"));
            if version_cmp(theirs, Some(&ctx.version)) == Some(Ordering::Greater) {
                return "newer-kept";
            }
        }
    }
    if put(shim, &want.b, 0o755) {
        "written"
    } else {
        "failed"
    }
}
