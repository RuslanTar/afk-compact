//! watch/cache_save: writes what a cache load read (plugin/helper/lib/watch/cache.pm `save`). Only the Stop
//! that holds the sweeper's lock calls it: one writer a session.

use super::cache::{Cache, dir_of};
use super::ctx::Ctx;
use super::files::write_atomic;
use super::io;
use super::values::{int, number};
use crate::corelib::util;
use crate::plat::fs;
use crate::testkit::{self, Tv};
use std::io::{Seek, SeekFrom, Write};

/// cache.pm `save`: the new rows after the length state.json vouches for, then state.json.
pub fn save(ctx: &Ctx, c: &mut Cache) -> bool {
    let dir = dir_of(ctx);
    if fs::mkdir_p(&dir).is_err() {
        return false;
    }
    let len = if c.rebuilt {
        0
    } else {
        number(&c.state, "len") as u64
    };
    if !rewrite(&util::join(&[&dir, b"/rows.jsonl"]), len, &c.new) {
        return false;
    }
    let len = len + c.new.len() as u64;
    io::set(&mut c.state, "len", int(len as i64));
    c.new.clear();
    c.rebuilt = false;
    let mut line = io::encode(&c.state);
    line.push(b'\n');
    write_atomic(&util::join(&[&dir, b"/state.json"]), &line)
}

/// The file cut to `len` bytes, which drops a tail no state.json vouches for, and `new` after them. It
/// stays the same file.
pub fn rewrite(path: &[u8], len: u64, new: &[u8]) -> bool {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let Ok(mut f) = o.open(fs::path(path)) else {
        return false;
    };
    f.set_len(len).is_ok()
        && f.seek(SeekFrom::End(0)).is_ok()
        && (new.is_empty() || f.write_all(new).is_ok())
}

/// `__test w_fs_2` (tests/vectors/README.md): `{"before", "len", "new"}` -> the file's bytes after
/// [`rewrite`], whether it is the same file, and `mtime`: `moves`, `stays`, or `either` where the save
/// changes nothing on the way.
pub fn t_w_fs_2(ctx: &testkit::Ctx, line: &Tv) -> Result<Tv, String> {
    let of = |k: &str| ctx.bytes(line.get(k).ok_or(k)?);
    let (before, new) = (of("before")?, of("new")?);
    let len = line.get("len").and_then(Tv::as_i64).ok_or("len")? as u64;
    let dir = testkit::fresh_dir("wfs2").map_err(|e| e.to_string())?;
    let out = save_there(&dir.join("rows.jsonl"), &before, len, &new);
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn save_there(p: &std::path::Path, before: &[u8], len: u64, new: &[u8]) -> Result<Tv, String> {
    let why = |e: std::io::Error| e.to_string();
    std::fs::write(p, before).map_err(why)?;
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    let f = std::fs::File::options().write(true).open(p).map_err(why)?;
    f.set_modified(old).map_err(why)?;
    drop(f);
    let name = fs::os_text(p.as_os_str());
    let was = fs::dev_ino(&name);
    if !rewrite(&name, len, new) {
        return Err("the save failed".into());
    }
    let moved = std::fs::metadata(p)
        .and_then(|m| m.modified())
        .map_err(why)?
        != old;
    let mtime = match moved {
        _ if before.len() as u64 == len && new.is_empty() => "either",
        true => "moves",
        false => "stays",
    };
    let after = std::fs::read(p).map_err(why)?;
    Ok(Tv::Obj(vec![
        ("after".into(), Tv::text(&after)),
        (
            "same_file".into(),
            Tv::Bool(was.is_some() && was == fs::dev_ino(&name)),
        ),
        ("mtime".into(), Tv::Str(mtime.into())),
    ]))
}
