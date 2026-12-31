//! pins: a session's pin, `<root>/.sessions/<sid>.json` (plugin/helper/lib/skills/ctx.pm).

use super::cli::End;
use super::live::with_lock;
use super::sctx::Sctx;
use super::stamps::{iso_local, json_encode};
use super::sutil::{self, glue};
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};

/// skills::ctx::pin_path: where the pin is written.
pub fn pin_path(c: &Sctx, sid: &PStr) -> PStr {
    glue(&[&c.root, &"/.sessions/", sid, &".json"])
}

/// skills::ctx::pin_read: the pin in the store root, else in the old root; None without one, or when
/// the first there is no JSON object.
pub fn pin_read(c: &Sctx, sid: &PStr) -> Option<Val> {
    let mut l = c.read_roots().into_iter();
    let p = l.find_map(|r| {
        let p = glue(&[r, &"/.sessions/", sid, &".json"]);
        sutil::exists(&p).then_some(p)
    })?;
    sutil::read_object(&p)
}

/// `$v->{key} = $x` of an object.
pub fn set(v: &mut Val, key: &str, x: Val) {
    if let Val::Map(kv) | Val::Obj(kv) = v {
        match kv.iter_mut().find(|(k, _)| util::is(k, key)) {
            Some(slot) => slot.1 = x,
            None => kv.push((PStr::ascii(key), x)),
        }
    }
}

/// skills::ctx::pin_update: the pin (or an empty object) through `f` and back, under the pin lock.
/// Outer Err: the store's folder cannot be made, or the file cannot be written there; inner Err: why
/// the lock was not taken, or the write's die text.
pub fn pin_update(
    c: &mut Sctx,
    sid: &PStr,
    f: impl FnOnce(Val) -> Val,
) -> Result<Result<Val, PStr>, End> {
    let path = pin_path(c, sid);
    sutil::mkdir_p(&glue(&[&c.root, &"/.sessions"]))?;
    let done = with_lock(c, &glue(&[&path, &".lock"]), sid, |c| {
        let mut new = f(pin_read(c, sid).unwrap_or(Val::Map(Vec::new())));
        set(&mut new, "session_id", Val::Str(sid.clone()));
        set(&mut new, "updated", jsonc::s(&iso_local(None)));
        let text = glue(&[&json_encode(&new), &"\n"]);
        sutil::write_replace(&path, &text, 0o600)
            .map(|()| new)
            .map_err(|e| PStr::bytes(&e.0))
    });
    Ok(done.and_then(|r| r))
}
