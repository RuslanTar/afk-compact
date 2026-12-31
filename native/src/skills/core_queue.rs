//! The queue without a queue call: queue::mode and queue::must_exist (plugin/helper/lib/queue.pm), and
//! what the skills make of them (`queue_*` of lib/skills/core.pm).

use crate::corelib::queue::{caps_entry, caps_key, caps_path, says};
use crate::corelib::rc::RunCtx;
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::proc::run::executable;

/// %CONTRACT_WHY: how a `list` reply breaks the contract.
pub const CONTRACT_WHY: [&str; 5] = ["untagged", "schema", "not-json", "exit", "timeout"];

/// queue::mode's answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    /// queue_cmd is empty.
    Off,
    On,
    /// Why.
    Degraded(PStr),
}

impl Mode {
    /// queue::mode_text, queue_mode_text: `off`, `on` or `degraded (<why>)`.
    pub fn text(&self) -> PStr {
        match self {
            Mode::Off => PStr::ascii("off"),
            Mode::On => PStr::ascii("on"),
            Mode::Degraded(why) => util::cat(&[&PStr::ascii("degraded ("), why, &PStr::ascii(")")]),
        }
    }
}

/// queue::_state_path: `<watch>/<sid>/queue-state.json`, this session's without a sid; None for a sid
/// that is not one path part of the session ids' letters.
pub fn state_path(rc: &RunCtx, sid: Option<&[u8]>) -> Option<Vec<u8>> {
    const NAME: &[u8] = b"/queue-state.json";
    let Some(sid) = sid else {
        return Some(util::join(&[&rc.sid_dir()?, NAME]));
    };
    let more = |c: &u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    let ok = sid.len() <= 128
        && sid.first().is_some_and(u8::is_ascii_alphanumeric)
        && sid.iter().all(more);
    let watch = rc.watch().filter(|_| ok)?;
    Some(util::join(&[watch, b"/", sid, NAME]))
}

/// `-f $cmd && -x _`
fn runs(cmd: &PStr) -> bool {
    let p = fs::path(&cmd.b);
    p.is_file() && executable(&p)
}

/// queue::mode: no queue call, only the setting, the file and the session's last `list` outcome.
/// `cmd` None: the queue_cmd setting.
pub fn mode(rc: &RunCtx, sid: Option<&[u8]>, cmd: Option<&PStr>) -> Mode {
    let cmd = cmd.map_or_else(|| rc.settings.text("queue_cmd"), PStr::clone);
    if cmd.b.is_empty() {
        return Mode::Off;
    }
    if !runs(&cmd) {
        return Mode::Degraded(PStr::ascii("not-executable"));
    }
    let raw = state_path(rc, sid).and_then(|p| fs::read_file(&p, None));
    let s = raw.and_then(|r| jsonc::decode(&r).ok());
    let Some(s) = s.filter(util::is_hash) else {
        return Mode::On;
    };
    let text = |k: &str| s.get(k).and_then(util::scalar);
    let why = text("why").filter(|w| CONTRACT_WHY.iter().any(|c| util::is(w, c)));
    let none = || PStr::ascii("");
    let key = text("key").unwrap_or_else(none);
    match why {
        Some(w) if util::eq(&key, &caps_key(&cmd).unwrap_or_else(none)) => Mode::Degraded(w),
        _ => Mode::On,
    }
}

/// queue_commands: the `commands` of the last list reply that the cache holds for this program.
pub fn commands(rc: &RunCtx, cmd: &PStr) -> Vec<Val> {
    let e = caps_path(rc).zip(caps_key(cmd));
    let e = e.and_then(|(f, k)| caps_entry(&f, &k)).map(Val::Map);
    match e.as_ref().and_then(|e| e.get("commands")) {
        Some(Val::Arr(l)) => l.clone(),
        _ => Vec::new(),
    }
}

/// queue::must_exist: `lane adopt` then passes --must-exist.
pub fn must_exist(rc: &RunCtx, cmd: &PStr) -> bool {
    let l = commands(rc, cmd);
    l.iter().any(|c| says(Some(c), "adopt:must-exist"))
}

/// queue_mode_now: queue::mode of a command as a setting holds it (`${...}` counts as none).
pub fn mode_now(rc: &RunCtx, cmd: Option<&PStr>) -> Mode {
    match cmd.filter(|c| !unset(c)) {
        None => Mode::Off,
        Some(c) => mode(rc, None, Some(c)),
    }
}

/// skills::util::unset_value of a text.
fn unset(v: &PStr) -> bool {
    v.b.is_empty() || v.b.starts_with(b"${")
}
