//! pins: a session's pin, `<root>/.sessions/<sid>.json` (plugin/helper/lib/skills/ctx.pm).

use super::cli::End;
use super::live::with_lock;
use super::prune_paths;
use super::sctx::Sctx;
use super::stamps::{iso_local, json_encode};
use super::sutil::{self, glue};
use crate::corelib::{spelled, util};
use crate::jsonc::{self, PStr, Val};
use crate::plat::OsKind;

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
    let mut pin = sutil::read_object(&p)?;
    own_folders(&mut pin, OsKind::HOST);
    Some(pin)
}

/// A pin that Perl wrote under Git Bash (a `pin` that links a predecessor is its, session_cmds.rs) names its
/// folders and its last handoff `/d/x`, which is no path to a Windows program: read as `D:/x`.
fn own_folders(pin: &mut Val, os: OsKind) {
    if os == OsKind::Unix {
        return;
    }
    for key in ["bucket_path", "resumed_from", "worktree"] {
        own_path(pin, key, os);
    }
    if let Val::Map(kv) | Val::Obj(kv) = pin
        && let Some((_, last)) = kv.iter_mut().find(|(k, _)| util::is(k, "last_handoff"))
    {
        own_path(last, "path", os);
    }
}

fn own_path(v: &mut Val, key: &str, os: OsKind) {
    let p = sutil::str_at(v, key).filter(|p| p.b.starts_with(b"/") && !p.b.starts_with(b"//"));
    if let Some((told, p)) = p.and_then(|p| Some((prune_paths::told(&p.b, os)?, p))) {
        let p = PStr {
            b: told,
            utf8: p.utf8,
        };
        set(v, key, Val::Str(p));
    }
}

/// A pin as it is written, its paths as the Perl helper reads them too (corelib/spelled.rs).
fn record(mut pin: Val) -> Val {
    use spelled::To::Record;
    spelled::turn(
        &mut pin,
        &["bucket_path", "resumed_from", "worktree"],
        Record,
    );
    if let Val::Map(kv) | Val::Obj(kv) = &mut pin
        && let Some((_, last)) = kv.iter_mut().find(|(k, _)| util::is(k, "last_handoff"))
    {
        spelled::turn(last, &["path"], Record);
    }
    pin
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
        let text = glue(&[&json_encode(&record(new.clone())), &"\n"]);
        sutil::write_replace(&path, &text, 0o600)
            .map(|()| new)
            .map_err(|e| PStr::bytes(&e.0))
    });
    Ok(done.and_then(|r| r))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pin_of_perls_names_its_folders_for_windows() {
        let perls = br#"{"bucket":"repo/hr","bucket_path":"/d/h/repo/hr","resumed_from":"/d/h/repo/hr/a.md","worktree":"/c/w","last_handoff":{"path":"/d/h/repo/hr/b.md","head":"/c/x"}}"#;
        let ours = br#"{"bucket":"repo/hr","bucket_path":"D:/h/repo/hr","resumed_from":"D:/h/repo/hr/a.md","worktree":"C:/w","last_handoff":{"path":"D:/h/repo/hr/b.md","head":"/c/x"}}"#;
        let other = br#"{"bucket":"/d/x","bucket_path":"/tmp/x","resumed_from":null,"last_handoff":{"path":"/tmp/x.md"}}"#;
        for (text, os, want) in [
            (&perls[..], OsKind::Windows, &ours[..]),
            (&ours[..], OsKind::Windows, &ours[..]),
            (&perls[..], OsKind::Unix, &perls[..]),
            (&other[..], OsKind::Windows, &other[..]),
        ] {
            let mut pin = jsonc::decode(text).unwrap();
            own_folders(&mut pin, os);
            let want = jsonc::encode_bytes(&jsonc::decode(want).unwrap());
            assert_eq!(jsonc::encode_bytes(&pin), want, "{os:?}");
        }
    }
}
