//! restart_note: the notes of a restart (plugin/helper/lib/restart.pm): the launch note
//! `restart.note` in the launcher's folder and the session's carry note `restart.json`, armed, moved
//! on, claimed by the next load, and cancelled. The detached respawn between is Perl's
//! (cmd/restart.rs).

use super::rc::RunCtx;
use super::restart::{self, C_KEYS, PROTO, fits, in_dir, is_at, json_file, move_to, no_slash, put};
use super::restart_launcher::{self as launch, bind_text, bound_sid, private_dir, rebindable};
use super::util;
use crate::args::Stop;
use crate::jsonc::{self, Num, PStr, Val};
use crate::lock::{self, LockErr, Owner};
use crate::plat::fs::{self, Died};
use crate::proc::ident;
use std::io::Write;

/// @L_KEYS: the launch note's keys (contract §4), one a line in this order.
const L_KEYS: [&str; 12] = [
    "proto",
    "state",
    "token",
    "sid",
    "nonce",
    "at",
    "exiting_at",
    "from",
    "to",
    "model",
    "effort",
    "mode",
];
/// @L_STATES, @C_STATES: the states of the two notes.
const L_STATES: [&str; 4] = ["armed", "exiting", "go", "cancelled"];
const C_STATES: [&str; 7] = [
    "armed",
    "exiting",
    "go",
    "sent",
    "cancelled",
    "failed",
    "reported",
];
/// %C_FINAL: states a carry note never leaves; a launch note never leaves `cancelled`.
const C_FINAL: [&str; 3] = ["cancelled", "failed", "reported"];
/// How long a change of the carry note waits for another.
const LOCK_MS: u64 = 1000;

fn one_of(words: &[&str], v: &[u8]) -> bool {
    words.iter().any(|w| w.as_bytes() == v)
}

fn text(b: &[u8]) -> Val {
    Val::Str(PStr::bytes(b))
}

fn number(n: i64) -> Val {
    Val::Num(Num::Iv(n))
}

/// lock::with on the carry note's lock, as this run's session.
fn locked<T>(
    rc: &mut RunCtx,
    dir: &[u8],
    f: impl FnOnce(&mut RunCtx) -> Result<T, Died>,
) -> Result<T, Stop> {
    let owner = Owner {
        sid: rc.sid().unwrap_or(b"").to_vec(),
        actor: b"restart".to_vec(),
    };
    let done = rc.with_lock(&in_dir(dir, "restart.lock"), &owner, LOCK_MS, f);
    match done {
        Ok(r) => Ok(r?),
        Err(LockErr::Timeout) => Err(Stop::die("lock-timeout")),
        Err(LockErr::Open(e) | LockErr::Write(e)) => Err(e.into()),
    }
}

// ------------------------------------------------------------------ the launch note

/// The launch note's values, in L_KEYS' order.
#[derive(Clone, Debug, PartialEq)]
struct LNote([Vec<u8>; 12]);

impl LNote {
    fn at(&self, key: &str) -> &[u8] {
        let i = L_KEYS.iter().position(|k| *k == key);
        i.map_or(b"", |i| &self.0[i])
    }

    fn set(&mut self, key: &str, v: &[u8]) {
        if let Some(i) = L_KEYS.iter().position(|k| *k == key) {
            self.0[i] = v.to_vec();
        }
    }

    /// restart::l_text.
    fn text(&self) -> Vec<u8> {
        let lines = L_KEYS.iter().zip(&self.0);
        let lines = lines.map(|(k, v)| util::join(&[k.as_bytes(), b"=", v, b"\n"]));
        lines.collect::<Vec<_>>().concat()
    }

    /// restart::parse_l: every key once, each value on its pattern.
    fn parse(t: &[u8]) -> Option<LNote> {
        let lines = util::split(t, b'\n');
        if t.contains(&b'\r') || lines.len() != L_KEYS.len() {
            return None;
        }
        let mut seen: [Option<Vec<u8>>; 12] = Default::default();
        for l in lines {
            let at = l.iter().position(|c| *c == b'=')?;
            let slot = L_KEYS.iter().position(|k| k.as_bytes() == &l[..at])?;
            if seen[slot].replace(l[at + 1..].to_vec()).is_some() {
                return None;
            }
        }
        let n = LNote(seen.map(Option::unwrap_or_default));
        let time = |v: &[u8], max: usize| launch::positive(v) && v.len() <= max;
        let ok = n.at("proto") == PROTO.as_bytes()
            && one_of(&L_STATES, n.at("state"))
            && restart::is_hex16(n.at("token"))
            && restart::is_sid(n.at("sid"))
            && restart::is_hex16(n.at("nonce"))
            && time(n.at("at"), 11)
            && (n.at("exiting_at").is_empty() || time(n.at("exiting_at"), 14))
            && restart::is_ver(n.at("from"))
            && restart::is_ver(n.at("to"))
            && restart::is_model(n.at("model"))
            && restart::is_effort(n.at("effort"))
            && restart::is_mode(n.at("mode"));
        ok.then_some(n)
    }

    /// restart::read_l.
    fn read(dir: &[u8]) -> Option<LNote> {
        let f = in_dir(dir, "restart.note");
        LNote::parse(&own_file(&f)?)
    }

    /// restart::write_l.
    fn write(&self, dir: &[u8]) -> Result<(), Died> {
        write_launch_file(dir, "restart.note", &self.text())
    }
}

/// A file of the launcher's folder, 4 KB at most; None for a link or no regular file.
fn own_file(f: &[u8]) -> Option<Vec<u8>> {
    let m = std::fs::symlink_metadata(fs::path(f)).ok()?;
    m.is_file().then(|| fs::read_file(f, Some(4096)))?
}

/// restart::_write_launch_file: `<name>.tmp` made anew, then renamed: the only names the launcher's
/// clean-up knows.
fn write_launch_file(dir: &[u8], name: &str, data: &[u8]) -> Result<(), Died> {
    let tmp = fs::path(&in_dir(dir, &format!("{name}.tmp")));
    let died =
        |what: &str, e: std::io::Error| Died::from(format!("{what} {name}: {}", fs::os_reason(&e)));
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp).map_err(|e| died("create", e))?;
    f.write_all(data).map_err(|e| died("write", e))?;
    lock::close(f).map_err(|e| died("close", e))?;
    std::fs::rename(&tmp, fs::path(&in_dir(dir, name))).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        died("rename", e)
    })
}

// ------------------------------------------------------------------ arm

/// `arm`'s arguments.
pub struct Arm<'a> {
    pub setting: &'a [u8],
    pub bg: bool,
    pub nonce: Option<&'a [u8]>,
    pub from: Option<&'a [u8]>,
    pub to: Option<&'a [u8]>,
    pub goes_on: bool,
    pub mode: Option<&'a [u8]>,
    pub effort: &'a [u8],
    pub model: &'a [u8],
    pub launch: Option<&'a [u8]>,
    pub job_short: Option<&'a [u8]>,
    pub load_id: Option<&'a [u8]>,
    /// Milliseconds.
    pub now: i64,
}

/// restart::arm: the launch folder bound to this session (the terminal route), then both notes,
/// `armed`. The token of the launch folder, or why not.
pub fn arm(rc: &mut RunCtx, a: &Arm) -> Result<Result<Option<Vec<u8>>, String>, Stop> {
    let no = |why: &str| Ok(Err(why.to_string()));
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let Some(dir) = rc.sid_dir() else {
        return no("no-watch");
    };
    if a.setting != b"on" {
        return no("off");
    }
    let values = (a.nonce, a.from, a.to, a.mode);
    let (Some(nonce), Some(from), Some(to), Some(mode)) = values else {
        return no("note-pattern");
    };
    let fit = restart::is_sid(&sid)
        && restart::is_hex16(nonce)
        && restart::is_ver(from)
        && restart::is_ver(to)
        && restart::is_mode(mode)
        && restart::is_effort(a.effort)
        && restart::is_model(a.model);
    if !fit {
        return no("note-pattern");
    }
    if !a.bg && !launch::fg_route() {
        return no("fg-not-shipped");
    }
    if a.bg && !launch::bg_route() {
        return no("bg-not-shipped");
    }
    let mut token = None;
    if a.bg {
        if !a.job_short.is_some_and(restart::is_short) {
            return no("job-unknown");
        }
    } else {
        let claude = rc.claude().clone();
        let lr = match launch::launcher(a.launch, &sid, &claude) {
            Ok(lr) => lr,
            Err(why) => return Ok(Err(why)),
        };
        // the binding (contract §2, §6): made once; written anew for this session when the claude
        // that bound it is this one under another session id or is gone, and for this claude when
        // the file names an earlier one
        let file = in_dir(&lr.dir, "sid");
        let bind = bind_text(&sid, &claude);
        if !lock::write_excl(&file, &bind, 0o600)? {
            let (bound, by) = bound_sid(&lr.dir).unwrap_or_default();
            let same = bound == sid;
            let free = rebindable(by.as_ref(), &claude);
            if !same && !free {
                return no("launcher-invalid:other-session");
            }
            let raw = fs::read_file(&file, Some(512)).unwrap_or_default();
            if raw != bind && free {
                write_launch_file(&lr.dir, "sid", &bind)?;
            }
        }
        let at = (a.now / 1000).to_string();
        let note = LNote([
            PROTO.into(),
            b"armed".to_vec(),
            lr.token.clone(),
            sid.clone(),
            nonce.to_vec(),
            at.into_bytes(),
            Vec::new(),
            from.to_vec(),
            to.to_vec(),
            a.model.to_vec(),
            a.effort.to_vec(),
            mode.to_vec(),
        ]);
        note.write(&lr.dir)?;
        token = Some(lr.token);
    }
    let or_null = |v: Option<&[u8]>| v.map_or(Val::Null, text);
    let mut c = Val::Map(Vec::new());
    for key in C_KEYS {
        let v = match key {
            "route" => text(if a.bg { b"bg" } else { b"fg" }),
            "state" => jsonc::s("armed"),
            "sid" => text(&sid),
            "nonce" => text(nonce),
            "from" => text(from),
            "to" => text(to),
            "at" => number(a.now),
            "continue" => Val::Bool(a.goes_on),
            "launch_token" => or_null(token.as_deref()),
            "job_short" => or_null(a.job_short.filter(|_| a.bg)),
            "load_id" => or_null(a.load_id.filter(|l| restart::is_load_id(l))),
            _ => Val::Null,
        };
        put(&mut c, key, v);
    }
    restart::write_c(&dir, &c)?;
    Ok(Ok(token))
}

// ------------------------------------------------------------------ set

/// `set`'s arguments.
pub struct Set<'a> {
    pub setting: &'a [u8],
    pub nonce: Option<&'a [u8]>,
    pub state: &'a [u8],
    pub exiting_at: Option<i64>,
    pub launch: Option<&'a [u8]>,
    pub now: i64,
}

/// What `set` did to the launch note and to the carry note: `written`, `absent`, `mismatch` or
/// `final`; with `why` it changed neither.
pub struct Moved {
    pub l: &'static str,
    pub c: &'static str,
    pub why: Option<&'static str>,
}

/// restart::set_state: one change of state of both notes that hold this nonce, the launch note first.
/// The two states the launcher acts on are checked again.
pub fn set_state(rc: &mut RunCtx, a: &Set) -> Result<Moved, Stop> {
    let no = |why| {
        Ok(Moved {
            l: "absent",
            c: "absent",
            why: Some(why),
        })
    };
    let nonce = a.nonce.filter(|n| restart::is_hex16(n));
    let Some(nonce) = nonce.filter(|_| one_of(&C_STATES, a.state)) else {
        return no("usage");
    };
    if matches!(a.state, b"exiting" | b"go") {
        if !launch::fg_route() {
            return no("fg-not-shipped");
        }
        if a.state == b"exiting" && a.setting != b"on" {
            return no("off");
        }
    }
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let work = |dir: Option<&[u8]>| -> Result<Moved, Died> {
        Ok(Moved {
            l: move_l(a, &sid, nonce)?,
            c: dir.map_or(Ok("absent"), |d| move_c(a, &sid, nonce, d))?,
            why: None,
        })
    };
    match rc.sid_dir() {
        Some(dir) => locked(rc, &dir, |_| work(Some(&dir))),
        None => Ok(work(None)?),
    }
}

fn move_l(a: &Set, sid: &[u8], nonce: &[u8]) -> Result<&'static str, Died> {
    let launch = a.launch.filter(|l| !l.is_empty()).map(no_slash);
    let dir = launch.filter(|d| one_of(&L_STATES, a.state) && private_dir(d).is_none());
    let Some(dir) = dir else { return Ok("absent") };
    let Some(mut n) = LNote::read(dir) else {
        let there = fs::path(&in_dir(dir, "restart.note")).exists();
        return Ok(if there { "mismatch" } else { "absent" });
    };
    if n.at("nonce") != nonce || n.at("sid") != sid {
        return Ok("mismatch");
    }
    if n.at("state") == b"cancelled" && a.state != b"cancelled" {
        return Ok("final");
    }
    n.set("state", a.state);
    n.set("at", (a.now / 1000).to_string().as_bytes());
    if let Some(ex) = a.exiting_at {
        n.set("exiting_at", ex.to_string().as_bytes());
    }
    n.write(dir)?;
    Ok("written")
}

fn move_c(a: &Set, sid: &[u8], nonce: &[u8], dir: &[u8]) -> Result<&'static str, Died> {
    let Some(mut c) = restart::read_c(dir) else {
        return Ok("absent");
    };
    if !is_at(&c, "nonce", nonce) || !is_at(&c, "sid", sid) {
        return Ok("mismatch");
    }
    if C_FINAL.iter().any(|s| is_at(&c, "state", s.as_bytes())) && !is_at(&c, "state", a.state) {
        return Ok("final");
    }
    move_to(&mut c, text(a.state), a.now);
    if let Some(ex) = a.exiting_at {
        put(&mut c, "exiting_at", number(ex));
    }
    restart::write_c(dir, &c)?;
    Ok("written")
}

// ------------------------------------------------------------------ claim

/// `claim`'s arguments.
pub struct Claim<'a> {
    pub load_id: Option<&'a [u8]>,
    pub launch: Option<&'a [u8]>,
    pub bg: bool,
    pub now: i64,
}

/// restart::claim: the new load takes the carry note by renaming it (one winner), once the launcher's
/// used note (terminal) or the `sent` state (background) proves the restart. The reply's fields.
pub fn claim(rc: &RunCtx, a: &Claim) -> Result<Vec<(&'static str, Val)>, Stop> {
    let sid = rc.sid().unwrap_or(b"");
    let told = launch::refusals(&rc.ctx, Some(sid), a.launch, true);
    let note = rc.sid_dir().and_then(|d| Some((restart::read_c(&d)?, d)));
    let note =
        note.filter(|(c, _)| is_at(c, "sid", sid) && fits(c.get("nonce"), restart::is_hex16));
    let (claimed, why) = match &note {
        Some((c, dir)) => take(a, sid, c, dir)?,
        None => (false, Some("none")),
    };
    let of = |key: &str| {
        let c = note.as_ref().map(|(c, _)| c);
        c.and_then(|c| c.get(key)).cloned().unwrap_or(Val::Null)
    };
    let at = note.as_ref().and_then(|(c, _)| restart::ms_at(c, "at"));
    let goes_on = util::truthy(Some(&of("continue")));
    let refused = told.iter().map(|r| {
        let at = number(r.at);
        jsonc::obj(vec![("reason", text(&r.reason)), ("at", at)])
    });
    Ok(vec![
        ("claimed", Val::Bool(claimed)),
        ("why", jsonc::opt_str(why)),
        ("route", of("route")),
        ("from", of("from")),
        ("to", of("to")),
        ("continue", Val::Bool(goes_on)),
        ("nonce", of("nonce")),
        ("at", at.map_or(Val::Null, number)),
        ("refused", Val::Arr(refused.collect())),
    ])
}

/// `$now - ($at // 0)`, whole numbers exactly; None for a time that is a list or an object (Perl
/// counts with its address).
fn age(now: i64, at: Option<&Val>) -> Option<f64> {
    let whole = match at {
        None | Some(Val::Null) => Some(0),
        Some(Val::Bool(b)) => Some(i128::from(*b)),
        Some(Val::Arr(_) | Val::Obj(_) | Val::Map(_)) => return None,
        Some(Val::Num(Num::Iv(n))) => Some(i128::from(*n)),
        Some(Val::Num(Num::Uv(n))) => Some(i128::from(*n)),
        Some(Val::Num(Num::Nv(_))) => None,
        Some(v) => util::plain(v).and_then(|t| {
            let t = std::str::from_utf8(&t.b).ok()?;
            t.parse::<i64>().ok().map(i128::from)
        }),
    };
    Some(match whole {
        Some(at) => (i128::from(now) - at) as f64,
        None => now as f64 - util::number_of(at),
    })
}

fn take(a: &Claim, sid: &[u8], c: &Val, dir: &[u8]) -> Result<(bool, Option<&'static str>), Stop> {
    let age = age(a.now, c.get("at"));
    let (fg, bg) = (is_at(c, "route", b"fg"), is_at(c, "route", b"bg"));
    let leaving = is_at(c, "state", b"exiting") || is_at(c, "state", b"go");
    let open = (bg && is_at(c, "state", b"sent")) || (fg && leaving);
    let proof = open && if fg { used(a, sid, c) } else { a.bg };
    let max = restart::CLAIM_MAX_MS as f64;
    if proof && age.is_some_and(|x| (0.0..max).contains(&x)) {
        let id = a.load_id.filter(|l| restart::is_load_id(l));
        let id = id.map_or("load".into(), String::from_utf8_lossy);
        let to = in_dir(dir, &format!("restart.claimed-{id}.json"));
        let done = std::fs::rename(fs::path(&restart::carry_path(dir)), fs::path(&to));
        return Ok(match done {
            Ok(()) => (true, None),
            Err(_) => (false, Some("taken")),
        });
    }
    if open && age.is_some_and(|x| x >= max) {
        let mut c = c.clone();
        move_to(&mut c, jsonc::s("failed"), a.now);
        restart::write_c(dir, &c)?;
        return Ok((false, Some("not-confirmed")));
    }
    Ok((false, Some("no-proof")))
}

/// The launch folder is the note's, and its `restart.used` holds this nonce and session: the launcher
/// took this very note.
fn used(a: &Claim, sid: &[u8], c: &Val) -> bool {
    let Some(dir) = a.launch.map(no_slash) else {
        return false;
    };
    let token = util::plain_at(c, "launch_token").unwrap_or_else(|| PStr::ascii(""));
    // a folder's name is bytes, a token beyond ASCII characters: never the same text
    let name = util::cat(&[&PStr::ascii("L-"), &token]);
    if private_dir(dir).is_some() || !util::eq(&PStr::bytes(&fs::basename(dir)), &name) {
        return false;
    }
    let used = parse_used(&in_dir(dir, "restart.used"));
    used.is_some_and(|(nonce, by)| is_at(c, "nonce", &nonce) && by == sid)
}

/// restart::parse_used: the nonce and the session of a consumed launch note.
fn parse_used(f: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let raw = own_file(f)?;
    let first = |key: &[u8], ok: fn(&[u8]) -> bool| {
        let mut values = raw
            .split(|c| *c == b'\n')
            .filter_map(|l| l.strip_prefix(key));
        values.find(|v| ok(v)).map(<[u8]>::to_vec)
    };
    let sid = |v: &[u8]| {
        v.len() == 36
            && v.iter()
                .all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f' | b'-'))
    };
    Some((first(b"nonce=", restart::is_hex16)?, first(b"sid=", sid)?))
}

// ------------------------------------------------------------------ respawn-cancel

/// restart::respawn_cancel: this nonce's background note that is still open becomes `state`, then
/// TERM to the detached helper's group when its record is of this nonce and that process still runs.
/// Whether one was signalled, and whether the note was written.
pub fn respawn_cancel(rc: &mut RunCtx, nonce: &[u8], failed: bool) -> (bool, bool) {
    let Some(dir) = rc.sid_dir().filter(|_| restart::is_hex16(nonce)) else {
        return (false, false);
    };
    let state = if failed { "failed" } else { "cancelled" };
    let note = locked(rc, &dir, |_| {
        let open = |c: &Val| {
            is_at(c, "nonce", nonce)
                && is_at(c, "route", b"bg")
                && (is_at(c, "state", b"armed") || is_at(c, "state", b"sent"))
        };
        let Some(mut c) = restart::read_c(&dir).filter(open) else {
            return Ok(false);
        };
        move_to(&mut c, jsonc::s(state), restart::now_ms());
        restart::write_c(&dir, &c)?;
        Ok(true)
    });
    let note = note.unwrap_or(false);
    let file = in_dir(&dir, "restart-respawn.pid");
    let p = json_file(&file, 4096).filter(|p| is_at(p, "nonce", nonce));
    let Some(p) = p else { return (false, note) };
    let pid = p.get("pid").and_then(util::scalar);
    let pid = pid.filter(|v| launch::positive(&v.b));
    let pid = pid.and_then(|v| launch::number(&v.b));
    let start = p.get("lstart").and_then(util::scalar);
    let start = start.map(|s| String::from_utf8_lossy(&s.b).into_owned());
    // a start time that cannot be read never lets the TERM go
    if !ident::alive_verified(pid, start.as_deref()) {
        return (false, note);
    }
    let killed = pid.is_some_and(term);
    let _ = std::fs::remove_file(fs::path(&file));
    (killed, note)
}

/// TERM to the process group `pid` leads and to `pid`: whether either was sent.
#[cfg(unix)]
fn term(pid: i64) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: signals only; the caller has just checked that this process is the recorded one.
    let (group, own) = unsafe {
        let group = libc::kill(-pid, libc::SIGTERM);
        (group, libc::kill(pid, libc::SIGTERM))
    };
    group == 0 || own == 0
}

#[cfg(not(unix))]
fn term(_pid: i64) -> bool {
    false
}
