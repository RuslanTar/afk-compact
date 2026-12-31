//! watch/sweep: the session state the sweeper keeps in the main transcript's offset file
//! (plugin/helper/lib/watch/sweep.pm), read and written outside a Stop. The sweep itself is the Stop
//! hook's and not here.

use super::ctx::Ctx;
use super::io::{self, Die};
use crate::corelib::util;
use crate::jsonc::Val;
use crate::plat::fs;
use std::fs::File;

/// sweep.pm `_off_path`: `<sid dir>/offsets/<file name>.off`.
pub fn off_path(ctx: &Ctx, file: &[u8]) -> Vec<u8> {
    // `s{.*/}{}`: `.` stops at a newline, so only the first line with a slash is cut
    let mut from = 0;
    for line in file.split_inclusive(|c| *c == b'\n') {
        if let Some(i) = line.iter().rposition(|c| *c == b'/') {
            let at = from + i + 1;
            let start = &file[..from];
            return ctx.in_dir(&util::join(&[b"offsets/", start, &file[at..], b".off"]));
        }
        from += line.len();
    }
    ctx.in_dir(&util::join(&[b"offsets/", file, b".off"]))
}

/// sweep.pm `_load_state`: an empty hash for a file that holds none.
pub fn load_state(f: &mut File) -> Val {
    io::decode(&io::read_handle(f))
        .filter(util::is_hash)
        .unwrap_or(Val::Map(Vec::new()))
}

/// sweep.pm `_save_state`.
pub fn save_state(f: &mut File, state: &Val) -> bool {
    let mut line = io::encode(state);
    line.push(b'\n');
    io::rewrite_handle(f, &line)
}

/// sweep.pm `with_state`: `f` over the main state under the sweeper's lock; the state is written back
/// only when `f` says so. No transcript path, or no state yet: `f` gets None. A Stop that holds the
/// lock: `f` does not run, and the answer is false.
pub fn with_state(
    ctx: &Ctx,
    f: impl FnOnce(Option<&mut Val>) -> Result<bool, Die>,
) -> Result<bool, Die> {
    let main = io::text_at(&ctx.payload, "transcript_path").filter(|p| !p.is_empty());
    let off = main.map(|m| off_path(ctx, &m));
    let Some(off) = off.filter(|o| fs::path(o).is_file()) else {
        return f(None);
    };
    let Some(mut file) = io::open_locked(&off) else {
        return Ok(false);
    };
    let mut state = load_state(&mut file);
    let keep = f(Some(&mut state))?;
    if keep {
        save_state(&mut file, &state);
    }
    Ok(keep)
}
