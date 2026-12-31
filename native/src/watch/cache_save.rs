//! watch/cache_save: writes what a cache load read (plugin/helper/lib/watch/cache.pm `save`). Only the Stop
//! that holds the sweeper's lock calls it: one writer a session.

use super::cache::{Cache, dir_of};
use super::ctx::Ctx;
use super::files::write_atomic;
use super::io;
use super::values::{int, number};
use crate::corelib::util;
use crate::plat::fs;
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
