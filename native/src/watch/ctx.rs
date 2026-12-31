//! watch/ctx: what every watcher entry works from (plugin/helper/lib/watch/ctx.pm): settings, folders,
//! the refusal of an unsafe root (PF-14: mod.rs), the row envelope and the row writers.
//!
//! [`Ctx::new`] is watchcall::ctx and ctx init in one: a native caller always has the run context, so
//! what ctx.pm derives without core (its own settings::resolve, the process walk, a `row` or `append`
//! of the caller's) has no twin. The settings are read as ctx.pm reads them, which is not as the rest
//! of the helper does: an empty value falls through to CLAUDE_PLUGIN_OPTION_<KEY>, then to the default.

use super::hturn::Turns;
use super::io::{self, Die};
use crate::corelib::rc::{Emit, RunCtx};
use crate::corelib::settings;
use crate::corelib::settings_read::{Resolved, switch_read};
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Instant;

const HANDOFF_ROOT: &[u8] = b"~/.local/state/<plugin>/handoffs";

/// ctx.pm's settings (`$ctx->{settings}`).
#[derive(Clone, Debug)]
pub struct Settings {
    pub handoff_root: Vec<u8>,
    /// Empty: `<root>/.watch`.
    pub log_dir: Vec<u8>,
    /// `watcher` is `off`.
    pub off: bool,
    /// The `watcher` value was no known word: it counts as `shadow`, and a row says so.
    pub watcher_unknown: bool,
    pub stall_min: f64,
    pub cache_ttl_s: f64,
    pub compact_target_tokens: f64,
    pub compact_soft_max_tokens: f64,
    pub native_window_tokens: f64,
    pub max_auto_continues_per_hour: f64,
    pub evidence_quota_mb: f64,
    pub handoff_turn_max_tokens: f64,
    pub watch_quota_mb: f64,
    pub triggers: bool,
    pub deny_class_patterns: Vec<u8>,
    /// The word handoff_turn reads as; `halt` when it is none.
    pub handoff_turn: Vec<u8>,
    /// The resolved value alone, never the environment's (a protective key).
    pub protected_branches: Vec<u8>,
}

/// The stashes this run's reconcile left for a later one (`copy_waits`: `n:<nonce>` or `i:<id6>` => the
/// file in pending/), or `busy`: it could not take the session's reconcile lock and left none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waits {
    pub files: BTreeMap<Vec<u8>, Vec<u8>>,
    pub busy: bool,
}

/// The watcher's context of one call.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub sid: Option<Vec<u8>>,
    /// The hook's payload, in the watcher's form (`io::plain`).
    pub payload: Val,
    pub settings: Settings,
    pub root: Vec<u8>,
    pub watch: Vec<u8>,
    pub plugin_root: Vec<u8>,
    pub brand: Vec<u8>,
    /// The Claude Code process; another session's as its record has it, in the cross-session finish.
    pub pid: Val,
    /// That process's start time, for the mod's liveness file (hooks.rs).
    pub pid_lstart: Val,
    pub plugin_version: Val,
    pub cc_version: Val,
    pub now: f64,
    /// Stop: `copy_waits` and `reconcile_busy`. SessionEnd: `reconcile`'s.
    pub waits: Waits,
    /// The run's hard stop (`_deadline`).
    pub deadline: Option<Instant>,
    /// refused()'s kept answer.
    refusal: Option<Option<String>>,
    /// The session's handoff turns, once read ([`Ctx::handoffs`]).
    turns: OnceLock<Turns>,
}

/// ctx.pm `_expand`: None for no value, an empty one and an unresolved placeholder; `~` is HOME.
fn expand(v: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let v = v.filter(|v| !v.is_empty() && !v.starts_with(b"${user_config."))?;
    if v == b"~" || v.starts_with(b"~/") {
        let home = util::env("HOME").unwrap_or_default();
        return Some(util::join(&[&home, &v[1..]]));
    }
    Some(v)
}

/// ctx.pm `_named`.
fn named(v: &[u8], brand: &[u8]) -> Vec<u8> {
    const TOKEN: &[u8] = b"<plugin>";
    let (mut out, mut rest) = (Vec::new(), v);
    while let Some(i) = io::find(rest, TOKEN) {
        out.extend(&rest[..i]);
        out.extend(brand);
        rest = &rest[i + TOKEN.len()..];
    }
    out.extend(rest);
    out
}

/// `s{/+}{/}g`.
fn one_slash(v: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(v.len());
    for c in v {
        if *c != b'/' || out.last() != Some(&b'/') {
            out.push(*c);
        }
    }
    out
}

/// `s{/+\z}{}`.
fn no_end_slash(v: &[u8]) -> &[u8] {
    &v[..v.len() - v.iter().rev().take_while(|c| **c == b'/').count()]
}

/// ctx.pm `_state_root`: the default root reads under $XDG_STATE_HOME when that is absolute.
fn state_root(v: &[u8], brand: &[u8]) -> Vec<u8> {
    let default = expand(Some(named(HANDOFF_ROOT, brand)));
    let xdg = util::env("XDG_STATE_HOME").filter(|x| x.starts_with(b"/"));
    let (Some(d), Some(xdg)) = (default, xdg) else {
        return v.to_vec();
    };
    let d = one_slash(&d);
    let mut own = one_slash(v);
    if own.len() > 1 && own.last() == Some(&b'/') {
        own.pop();
    }
    let home = util::env("HOME").unwrap_or_default();
    let state = util::join(&[no_end_slash(&home), b"/.local/state"]);
    match d.strip_prefix(state.as_slice()) {
        Some(below) if own == d && below.starts_with(b"/") => {
            util::join(&[no_end_slash(&xdg), below])
        }
        _ => v.to_vec(),
    }
}

impl Settings {
    /// ctx.pm `_settings` over the resolved ones.
    fn of(resolved: &Resolved, brand: &[u8]) -> Settings {
        let env = |k: &str| util::env(&settings::key(k).expect("a settings key").env_name());
        // a list or an object stays what it is: no text of any key
        let text = |k: &str, default: &[u8]| -> Vec<u8> {
            match resolved.value(k) {
                Val::Arr(_) | Val::Obj(_) | Val::Map(_) => b"REF(0x0)".to_vec(),
                Val::Bool(b) => vec![b'0' + u8::from(*b)],
                v => expand(util::plain(v).map(|p| p.b))
                    .or_else(|| expand(env(k)))
                    .unwrap_or_else(|| default.to_vec()),
            }
        };
        let number = |k: &str, default: f64| -> f64 {
            let t = text(k, b"");
            let (whole, frac) = match t.iter().position(|c| *c == b'.') {
                Some(i) => (&t[..i], Some(&t[i + 1..])),
                None => (&t[..], None),
            };
            let digits = |d: &[u8]| !d.is_empty() && d.iter().all(u8::is_ascii_digit);
            if digits(whole) && frac.is_none_or(digits) {
                crate::lock::perl_numify(&t)
            } else {
                default
            }
        };
        let word = |k: &str, v: Val| {
            switch_read(settings::key(k).expect("a settings key"), &v).map(|(w, _)| w.b)
        };
        let root = expand(Some(named(&text("handoff_root", HANDOFF_ROOT), brand)));
        // (a root of `0` is false in Perl)
        let root = root
            .filter(|r| r != b"0")
            .or_else(|| expand(Some(named(HANDOFF_ROOT, brand))));
        let on = util::trim(&util::lc(&PStr::bytes(&text("triggers", b"true")))).b;
        // `watcher`: no value and a placeholder are the default; any other text that is no word is
        // told and counts as `shadow`
        let raw = match resolved.value("watcher") {
            Val::Null | Val::Bool(_) | Val::Arr(_) | Val::Obj(_) | Val::Map(_) => {
                env("watcher").map(|v| PStr::bytes(&v))
            }
            v => util::plain(v),
        };
        let raw = raw.filter(|r| !r.b.starts_with(b"${user_config."));
        let watcher = raw.clone().and_then(|r| word("watcher", Val::Str(r)));
        Settings {
            handoff_root: root.unwrap_or_default(),
            log_dir: text("log_dir", b""),
            off: watcher.as_deref() == Some(b"off"),
            watcher_unknown: raw.is_some() && watcher.is_none(),
            stall_min: number("stall_min", 60.0),
            cache_ttl_s: number("cache_ttl_s", 300.0),
            compact_target_tokens: number("compact_target_tokens", 400_000.0),
            compact_soft_max_tokens: number("compact_soft_max_tokens", 600_000.0),
            native_window_tokens: number("native_window_tokens", 0.0),
            max_auto_continues_per_hour: number("max_auto_continues_per_hour", 6.0),
            evidence_quota_mb: number("evidence_quota_mb", 500.0),
            handoff_turn_max_tokens: number("handoff_turn_max_tokens", 64_000.0),
            watch_quota_mb: number("watch_quota_mb", 50.0),
            triggers: [&b"1"[..], b"true", b"yes", b"on"].contains(&on.as_slice()),
            deny_class_patterns: text("deny_class_patterns", b""),
            handoff_turn: word("handoff_turn", io::bstr(&text("handoff_turn", b"halt")))
                .unwrap_or_else(|| b"halt".to_vec()),
            protected_branches: util::plain(resolved.value("protected_branches"))
                .map_or_else(Vec::new, |p| p.b),
        }
    }
}

/// What the check of one root gives: ok, not ok with its reason, or no answer (it died).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Checked {
    Ok,
    Unsafe(Option<&'static str>),
    Failed,
}

/// ctx.pm `_root_refusal` (PF-14, rule 1): None when every root is safe, else `<key>: <reason>`. The
/// order: the configured log_dir (else `<handoff_root>/.watch`, else `<root>/.watch`), the folder this
/// call writes to, `root`, the handoff_root setting; each once, in core's form.
pub fn root_refusal(
    log_dir: Option<&[u8]>,
    handoff_root: Option<&[u8]>,
    root: Option<&[u8]>,
    watch: Option<&[u8]>,
    check: &mut dyn FnMut(&[u8]) -> Checked,
) -> Option<String> {
    fn set(p: Option<&[u8]>) -> Option<&[u8]> {
        p.filter(|p| !p.is_empty())
    }
    let under = |p: &[u8]| util::join(&[p, b"/.watch"]);
    let log = set(log_dir)
        .map(<[u8]>::to_vec)
        .or_else(|| set(handoff_root).map(under))
        .or_else(|| root.map(under));
    let mut ask: Vec<(&str, Vec<u8>)> = Vec::new();
    for (key, p) in [
        ("log_dir", log.as_deref()),
        ("log_dir", watch),
        ("handoff_root", root),
        ("handoff_root", handoff_root),
    ] {
        let Some(p) = set(p) else { continue };
        let Some(p) = util::root_form(p) else {
            return Some(format!("{key}: root-invalid"));
        };
        let Some(p) = fs::clean_path(&p, None) else {
            continue;
        };
        if ask.iter().all(|(_, q)| *q != p) {
            ask.push((key, p));
        }
    }
    if ask.is_empty() {
        return Some("handoff_root: root-unset".into());
    }
    ask.iter().find_map(|(key, p)| match check(p) {
        Checked::Ok => None,
        Checked::Unsafe(why) => Some(format!("{key}: {}", why.unwrap_or("root-unsafe"))),
        Checked::Failed => Some(format!("{key}: check-failed")),
    })
}

/// A row's `actor` and `writer` (`unknown`, `classic` when not given).
#[derive(Clone, Copy, Debug, Default)]
pub struct By<'a> {
    pub actor: Option<&'a [u8]>,
    pub writer: Option<&'a [u8]>,
}

/// A row by this actor.
pub fn by(actor: &str) -> By<'_> {
    By {
        actor: Some(actor.as_bytes()),
        writer: None,
    }
}

impl Ctx {
    /// hturn.pm `records`: read when a row first asks for them, and the same for all that ask in this call
    /// (`_hturns`), so the sweep and the rules cannot see two states of the folder.
    pub fn handoffs(&self) -> &Turns {
        self.turns.get_or_init(|| Turns::load(self))
    }

    /// Another session's context: nothing read for this one stays.
    pub fn of_session(&self, sid: &[u8]) -> Ctx {
        Ctx {
            sid: Some(sid.to_vec()),
            payload: Val::Map(Vec::new()),
            turns: OnceLock::new(),
            ..self.clone()
        }
    }

    /// The context core passes for a hook event, derived keys filled in (module text).
    pub fn new(rc: &mut RunCtx, payload: Val) -> Ctx {
        let plugin_root = rc.ctx.root.clone();
        let brand = rc.ctx.brand.b.clone();
        let manifest = util::join(&[&plugin_root, b"/.claude-plugin/plugin.json"]);
        let manifest = io::read_json_file(&manifest).unwrap_or(Val::Null);
        let settings = Settings::of(&rc.settings, &brand);
        let root = state_root(&settings.handoff_root, &brand);
        let watch = expand(rc.watch().map(<[u8]>::to_vec))
            .or_else(|| expand(Some(settings.log_dir.clone())))
            .unwrap_or_else(|| util::join(&[&root, b"/.watch"]));
        let payload = match io::payload(payload) {
            p @ Val::Map(_) => p,
            _ => Val::Map(Vec::new()),
        };
        let cc_version = rc.cc_version().map_or(Val::Null, |(v, _)| io::bstr(&v.b));
        let sid = rc.sid().map(<[u8]>::to_vec);
        // a session whose record has no pid gets this process's, as ctx.pm `_identity` looks twice
        let pid = match rc.envelope(&Emit::default()).pid {
            Val::Null => {
                let c = crate::proc::ident::claude_pid(rc.sid_dir().as_deref());
                Val::Num(Num::Iv(c.pid))
            }
            pid => io::plain(pid),
        };
        let pid_lstart = rc.claude().lstart.clone().map_or(Val::Null, io::plain);
        Ctx {
            sid: sid.or_else(|| io::text_at(&payload, "session_id")),
            payload,
            root,
            watch: no_end_slash(&watch).to_vec(),
            settings,
            plugin_root,
            brand,
            pid,
            pid_lstart,
            plugin_version: manifest.get("version").cloned().unwrap_or(Val::Null),
            cc_version,
            now: io::now(),
            waits: Waits::default(),
            deadline: None,
            refusal: None,
            turns: OnceLock::new(),
        }
    }

    /// The context of a call that passes none (watch.pm's `status_lines` and `verdict_line`): the settings
    /// are read again without the command's flags (settings::resolve({})), and the folders follow them alone,
    /// so a `--root` of `status` does not reach the watcher's lines.
    pub fn bare(rc: &mut RunCtx, sid: Option<&[u8]>) -> Ctx {
        let resolved = settings::resolve(&rc.ctx, &Vec::new());
        let mut c = Ctx::new(rc, Val::Null);
        c.settings = Settings::of(&resolved, &c.brand);
        c.root = state_root(&c.settings.handoff_root, &c.brand);
        let watch = expand(Some(c.settings.log_dir.clone()))
            .unwrap_or_else(|| util::join(&[&c.root, b"/.watch"]));
        c.watch = no_end_slash(&watch).to_vec();
        c.sid = sid.map(<[u8]>::to_vec);
        c
    }

    /// ctx.pm `watcher_on`.
    pub fn watcher_on(&self) -> bool {
        !self.settings.off
    }

    /// ctx.pm `refused`: why the watcher must write nothing, `<key>: <reason>`; None when it may. The
    /// answer is kept for this call.
    pub fn refused(&mut self, rc: &RunCtx) -> Option<&str> {
        if self.refusal.is_none() {
            let r = root_refusal(
                Some(&self.settings.log_dir),
                Some(&self.settings.handoff_root),
                Some(&self.root),
                Some(&self.watch),
                &mut |p| match rc.roots.check_path(Some(p)) {
                    c if c.ok => Checked::Ok,
                    c => Checked::Unsafe(c.reason),
                },
            );
            self.refusal = Some(r);
        }
        self.refusal.as_ref().and_then(|r| r.as_deref())
    }

    /// Dies `hard-stop` once the run's deadline has passed (rules.pm `tick`).
    pub fn tick(&self) -> Result<(), Die> {
        match self.deadline {
            Some(d) if Instant::now() >= d => Err(io::HARD_STOP),
            _ => Ok(()),
        }
    }

    fn sid_text(&self) -> &[u8] {
        self.sid.as_deref().unwrap_or(b"")
    }

    fn stream(&self, end: &[u8]) -> Vec<u8> {
        util::join(&[&self.watch, b"/", self.sid_text(), end])
    }

    pub fn classic_log(&self) -> Vec<u8> {
        self.stream(b".classic.jsonl")
    }

    pub fn mod_log(&self) -> Vec<u8> {
        self.stream(b".jsonl")
    }

    pub fn alerts_log(&self) -> Vec<u8> {
        self.stream(b".alerts.jsonl")
    }

    pub fn sid_dir(&self) -> Vec<u8> {
        self.stream(b"")
    }

    /// A path under the session's folder.
    pub fn in_dir(&self, rest: &[u8]) -> Vec<u8> {
        util::join(&[&self.sid_dir(), b"/", rest])
    }

    /// ctx.pm `row`: the envelope, every key there, and the fields, which replace its keys.
    pub fn row(&self, ev: &str, fields: Vec<(&str, Val)>, by: By) -> Val {
        let mut r = jsonc::map(vec![
            ("v", Val::Num(Num::Iv(1))),
            ("ts", jsonc::s(&io::iso(self.now))),
            ("ev", jsonc::s(ev)),
            ("sid", self.sid.as_deref().map_or(Val::Null, io::bstr)),
            ("actor", io::bstr(by.actor.unwrap_or(b"unknown"))),
            ("writer", io::bstr(by.writer.unwrap_or(b"classic"))),
            ("pid", self.pid.clone()),
            ("plugin_version", self.plugin_version.clone()),
            ("cc_version", self.cc_version.clone()),
            ("turn_seq", Val::Null),
        ]);
        for (k, v) in fields {
            io::set(&mut r, k, v);
        }
        r
    }

    /// ctx.pm `write_row`: whether the row was written.
    pub fn write_row(&self, path: &[u8], row: &Val) -> bool {
        io::append_row(path, row).is_ok()
    }

    /// ctx.pm `log_row` to the classic log. A row that could not be written leaves a `watch_error` row.
    pub fn log_row(&self, ev: &str, fields: Vec<(&str, Val)>, by: By) -> bool {
        let path = self.classic_log();
        let r = self.row(ev, fields, by);
        if self.write_row(&path, &r) {
            return true;
        }
        if ev != "watch_error" {
            let long = io::encode(&r).len() + 1 > io::MAX_ROW;
            let class = if long {
                "row-too-large"
            } else {
                "write-failed"
            };
            let f = vec![("stage", jsonc::s(ev)), ("error_class", jsonc::s(class))];
            self.write_row(&path, &self.row("watch_error", f, By::default()));
        }
        false
    }

    /// ctx.pm `error_row`: the stage and the class only; nothing under a refused root.
    pub fn error_row(&mut self, rc: &RunCtx, stage: &str, class: &str) -> bool {
        if self.refused(rc).is_some() {
            return false;
        }
        let f = vec![("stage", jsonc::s(stage)), ("error_class", jsonc::s(class))];
        self.log_row("watch_error", f, By::default())
    }

    /// ctx.pm `note_watcher_value`: one `config_note` row a session when `watcher` was no known word.
    pub fn note_watcher_value(&self) -> Result<bool, Die> {
        if !self.settings.watcher_unknown
            || !io::excl_create(&self.in_dir(b"config-note-watcher"), b"")?
        {
            return Ok(false);
        }
        let f = vec![
            ("key", jsonc::s("watcher")),
            ("note", jsonc::s("watcher_value_unknown")),
        ];
        Ok(self.log_row("config_note", f, By::default()))
    }
}

impl Ctx {
    /// The context Perl's ctx.pm init made (`$ctx`), for the test calls that compare one function
    /// (testcall.rs): its settings and its derived keys as they are.
    pub fn of_perl(v: &Val) -> Ctx {
        let none = Val::Null;
        let set = v.get("settings").unwrap_or(&none);
        let text = |v: &Val, k: &str| io::text_at(v, k).unwrap_or_default();
        let number = |k: &str| set.get(k).map_or(0.0, io::number);
        let own = |k: &str| v.get(k).cloned().unwrap_or(Val::Null);
        Ctx {
            sid: io::text_at(v, "sid"),
            payload: Some(own("payload"))
                .filter(util::is_hash)
                .unwrap_or(Val::Map(Vec::new())),
            settings: Settings {
                handoff_root: text(set, "handoff_root"),
                log_dir: text(set, "log_dir"),
                off: text(set, "watcher") == b"off",
                watcher_unknown: util::truthy(set.get("watcher_unknown")),
                stall_min: number("stall_min"),
                cache_ttl_s: number("cache_ttl_s"),
                compact_target_tokens: number("compact_target_tokens"),
                compact_soft_max_tokens: number("compact_soft_max_tokens"),
                native_window_tokens: number("native_window_tokens"),
                max_auto_continues_per_hour: number("max_auto_continues_per_hour"),
                evidence_quota_mb: number("evidence_quota_mb"),
                handoff_turn_max_tokens: number("handoff_turn_max_tokens"),
                watch_quota_mb: number("watch_quota_mb"),
                triggers: text(set, "triggers") == b"true",
                deny_class_patterns: text(set, "deny_class_patterns"),
                handoff_turn: text(set, "handoff_turn"),
                protected_branches: text(set, "protected_branches"),
            },
            root: text(v, "root"),
            watch: text(v, "watch"),
            plugin_root: text(v, "plugin_root"),
            brand: text(v, "brand"),
            pid: own("pid"),
            pid_lstart: own("pid_lstart"),
            plugin_version: own("plugin_version"),
            cc_version: own("cc_version"),
            now: v.get("now").map_or(0.0, io::number),
            waits: Waits::default(),
            deadline: None,
            refusal: None,
            turns: OnceLock::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use crate::testkit::{Tv, repo_dir};

    /// roots_guard.jsonl's `refused` lines: the refusal, and which paths were checked, in order.
    #[cfg(unix)]
    #[test]
    fn refused_lines() {
        let file = repo_dir().join("tests/vectors/roots_guard.jsonl");
        let raw = std::fs::read(file).unwrap();
        let mut n = 0;
        for line in raw.split(|c| *c == b'\n').filter(|l| !l.is_empty()) {
            let v = Tv::parse(line).unwrap();
            let (id, i, out) = (v.get("id"), v.get("in").unwrap(), v.get("out").unwrap());
            if i.get("fn").and_then(Tv::as_str) != Some("refused") {
                continue;
            }
            let path = |v: Option<&Tv>| Some(v?.as_str()?.as_bytes().to_vec());
            let set = i.get("settings").unwrap();
            let mut asked = Vec::new();
            let mut check = |p: &[u8]| {
                let p = std::str::from_utf8(p).unwrap();
                asked.push(p.to_string());
                match i.get("checks").and_then(|c| c.get(p)) {
                    None => Checked::Ok,
                    Some(Tv::Str(_)) => Checked::Failed,
                    Some(c) if c.get("ok").and_then(Tv::as_i64) == Some(1) => Checked::Ok,
                    Some(c) => Checked::Unsafe(
                        ["root-in-git", "root-in-planning", "root-unchecked"]
                            .into_iter()
                            .find(|r| c.get("reason").and_then(Tv::as_str) == Some(r)),
                    ),
                }
            };
            let got = root_refusal(
                path(set.get("log_dir")).as_deref(),
                path(set.get("handoff_root")).as_deref(),
                path(i.get("root")).as_deref(),
                path(i.get("watch")).as_deref(),
                &mut check,
            );
            assert_eq!(
                got.as_deref(),
                out.get("refused").and_then(Tv::as_str),
                "{id:?}"
            );
            let want: Vec<&str> = match out.get("asked") {
                Some(Tv::Arr(a)) => a.iter().filter_map(Tv::as_str).collect(),
                other => panic!("{id:?}: asked {other:?}"),
            };
            assert_eq!(asked, want, "{id:?}");
            n += 1;
        }
        assert_eq!(n, 12);
    }

    #[test]
    fn a_root_with_no_absolute_form_is_refused_unasked() {
        let mut check = |_: &[u8]| -> Checked { panic!("asked") };
        let r = root_refusal(Some(b"logs"), Some(b"/h"), None, None, &mut check);
        assert_eq!(r.as_deref(), Some("log_dir: root-invalid"));
    }
}
