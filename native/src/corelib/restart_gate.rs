//! restart_gate: whether a session may be restarted on an update, and in which mode
//! (plugin/helper/lib/restart.pm): the relaunch mode, a background job's flags, a held version, the
//! background work, then `gate`. It reads only.
//!
//! `flags_mode` is not here: only the detached respawn asks for it, which is Perl's (cmd/restart.rs).

use super::restart::{self, fits, in_dir, json_file, ms, ms_at, no_slash};
use super::restart_launcher::{self as launch, Launcher};
use super::{sidecar, util};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::proc::ident::Claude;
use std::cmp::Ordering;

/// $MODE_SLACK_MS: a read of the last turn may be stamped so much before that turn's start.
const MODE_SLACK_MS: i64 = 1000;
/// $HOLD_MAX: a Claude Code cache file larger than this is not read.
const HOLD_MAX: usize = 8_000_000;

/// @KEEP_VAL: the respawn flags a restart keeps with their value.
const KEEP_VAL: &[&str] = &[
    "--model",
    "-m",
    "--permission-mode",
    "--inherit-permission-mode",
    "--launch-model-request",
    "--proactivity",
    "--agent",
    "--agents",
    "--routine",
    "--effort",
    "--fast-mode",
    "--add-dir",
    "--mcp-config",
    "--settings",
    "--setting-sources",
    "--managed-settings",
    "--client-data-url",
    "--system-prompt",
    "--system-prompt-file",
    "--append-system-prompt",
    "--append-system-prompt-file",
    "--system-prompt-snapshot",
    "--append-subagent-system-prompt",
    "--append-subagent-system-prompt-file",
    "--fallback-model",
    "--advisor",
    "--channels",
    "--watch-artifact",
    "--watch-artifact-no-autoreact",
    "--permission-prompt-tool",
    "--permission-prompts",
    "--allowed-tools",
    "--allowedTools",
    "--disallowed-tools",
    "--disallowedTools",
    "--tools",
    "--session-id",
    "--debug-file",
    "-n",
    "--name",
    "--autocompact",
    "--betas",
    "--file",
    "--max-budget-usd",
    "--max-thinking-tokens",
    "--max-turns",
    "--task-budget",
    "--plan-mode-instructions",
    "--plugin-dir",
    "--plugin-dir-no-mcp",
    "--plugin-url",
    "--rewind-files",
    "--thinking",
    "--thinking-display",
    "--remote-control-session-name-prefix",
    "--json-schema",
];
/// @KEEP_VAR: those of them that take every word up to the next flag.
const KEEP_VAR: &[&str] = &[
    "--allowed-tools",
    "--allowedTools",
    "--disallowed-tools",
    "--disallowedTools",
    "--tools",
    "--mcp-config",
    "--betas",
    "--add-dir",
    "--file",
    "--channels",
];
/// @KEEP_BOOL: the flags without a value that a restart keeps.
const KEEP_BOOL: &[&str] = &[
    "--dangerously-skip-permissions",
    "--allow-dangerously-skip-permissions",
    "--strict-mcp-config",
    "--dangerously-allow-browser-network-access",
    "--restricted",
    "--disable-slash-commands",
    "--include-unsupported-models",
    "--verbose",
    "--reply-on-resume",
    "--ide",
    "--chrome",
    "--no-chrome",
    "--bare",
    "--safe-mode",
    "--brief",
    "--remote-control",
    "--rc",
    "--local",
    "--unsandboxed",
    "--personal",
    "--allow-other-models",
];
/// @DROP_OK: dropped flags that restrict nothing.
const DROP_OK: &[&str] = &[
    "-c",
    "--continue",
    "-r",
    "--resume",
    "--fork-session",
    "-m",
    "-d",
    "--debug",
    "--ax-screen-reader",
    "--prompt-suggestions",
    "--exclude-dynamic-system-prompt-sections",
];
/// @LOSS_OK beside @DROP_OK: flags whose loss never widens what the session may do.
const LOSS_OK: &[&str] = &[
    "--model",
    "--effort",
    "--launch-model-request",
    "-n",
    "--name",
    "--session-id",
    "--debug-file",
    "--verbose",
    "--reply-on-resume",
    "--dangerously-skip-permissions",
    "--allow-dangerously-skip-permissions",
];
/// @KEEPSET_CHECKED: the Claude Code versions known to keep these flags.
const KEEPSET_CHECKED: &[&str] = &["2.1.333", "2.1.334", "2.1.335", "2.1.336", "2.1.337"];

/// `gate`'s arguments, as the call gives them.
pub struct Ask<'a> {
    pub sid: &'a [u8],
    pub sid_dir: Option<&'a [u8]>,
    pub setting: &'a [u8],
    /// `--route bg`; any other word is the terminal route.
    pub bg: bool,
    pub launch: Option<&'a [u8]>,
    pub job_dir: Option<&'a [u8]>,
    pub from: Option<&'a [u8]>,
    pub to: Option<&'a [u8]>,
    pub model: &'a [u8],
    pub seen_mode: Option<&'a [u8]>,
    pub seen_at: Option<&'a [u8]>,
    pub turn_at: Option<&'a [u8]>,
    /// Milliseconds.
    pub now: i64,
}

/// `gate`'s answer: it may, or `why` not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gate {
    pub why: Option<String>,
    pub mode: Option<&'static str>,
    pub effort: Option<&'static str>,
    pub job_short: Option<Vec<u8>>,
    pub token: Option<Vec<u8>>,
    /// The kinds of background work that refuse it.
    pub types: Vec<PStr>,
    /// Those a shadow run only notes.
    pub items: Vec<PStr>,
    /// What the launcher check said.
    pub launcher: Option<String>,
}

/// restart::gate: the first thing that does not allow it. `claude` is asked for only with a launch
/// folder.
pub fn gate(a: &Ask, claude: impl FnOnce() -> Claude) -> Gate {
    let mut g = Gate::default();
    g.why = check(a, claude, &mut g).err();
    g
}

fn check(a: &Ask, claude: impl FnOnce() -> Claude, g: &mut Gate) -> Result<(), String> {
    let no = |ok: bool, why: &str| if ok { Ok(()) } else { Err(why.to_string()) };
    no(matches!(a.setting, b"on" | b"shadow"), "off")?;
    let shadow = a.setting == b"shadow";
    let os = launch::os_name();
    no(os == b"darwin" || os == b"linux", "unsupported-os")?;
    let dir = a.sid_dir.ok_or("no-watch")?;
    let mut lr: Option<Launcher> = None;
    if a.bg {
        g.job_short = Some(job(a.job_dir, a.sid, None, a.to)?);
    } else {
        let found = match a.launch.filter(|l| !l.is_empty()) {
            Some(l) => launch::launcher(Some(l), a.sid, &claude()),
            None => Err("no-launcher".to_string()),
        };
        g.launcher = Some(found.as_ref().map_or_else(String::clone, |_| "ok".into()));
        match found {
            Ok(l) => {
                g.token = Some(l.token.clone());
                lr = Some(l);
            }
            Err(why) => no(shadow, &why)?,
        }
    }
    let launch_mode = lr.as_ref().and_then(|l| mode_at(&l.lj, "launch_mode"));
    let seen = a.seen_mode.and_then(mode_of).zip(a.seen_at.and_then(ms));
    let turn = a.turn_at.and_then(ms);
    let (mode, effort) = relaunch_mode(dir, seen, turn, launch_mode).ok_or("mode-unknown")?;
    (g.mode, g.effort) = (Some(mode), effort);
    if a.bg {
        // the bypass flags against the mode it would start in
        job(a.job_dir, a.sid, Some(mode), a.to)?;
    } else {
        let versions = a.from.is_some_and(restart::is_ver) && a.to.is_some_and(restart::is_ver);
        let words = restart::is_sid(a.sid) && versions && restart::is_model(a.model);
        no(words, "note-pattern")?;
        if let Some(why) = lr.and_then(|l| launch::launcher_why(&l, mode, a.now / 1000)) {
            return Err(why.into());
        }
    }
    if let Some((why, types)) = background(dir) {
        if shadow && why == "background-work" {
            g.items = types;
        } else {
            g.types = types;
            return Err(why.into());
        }
    }
    no(transcript_ok(dir, a.sid), "transcript")?;
    hold(a.to.unwrap_or(b""))?;
    let on = !shadow;
    no(a.bg || !on || launch::fg_route(), "fg-not-shipped")?;
    no(!a.bg || !on || launch::bg_route(), "bg-not-shipped")
}

// ------------------------------------------------------------------ the mode

/// A permission mode's name, when it is one.
fn mode_of(v: &[u8]) -> Option<&'static str> {
    restart::MODES.into_iter().find(|m| m.as_bytes() == v)
}

fn mode_at(v: &Val, key: &str) -> Option<&'static str> {
    mode_of(&util::plain_at(v, key)?.b)
}

/// %MODE_RANK: from the narrowest; two of one rank have no order.
fn rank(mode: &str) -> u8 {
    match mode {
        "plan" | "dontAsk" => 0,
        "default" => 1,
        "acceptEdits" => 2,
        "auto" => 3,
        _ => 4,
    }
}

/// restart::narrower: the more restrictive of two modes; None for plan against dontAsk.
fn narrower(a: &'static str, b: &'static str) -> Option<&'static str> {
    match rank(a).cmp(&rank(b)) {
        _ if a == b => Some(a),
        Ordering::Equal => None,
        Ordering::Less => Some(a),
        Ordering::Greater => Some(b),
    }
}

/// restart::read_mode: the session file of the last main Stop (`restart-mode.json`).
fn read_mode(dir: &[u8]) -> Option<Val> {
    json_file(&in_dir(dir, "restart-mode.json"), 65536)
}

type Mode = (&'static str, Option<&'static str>);

/// restart::relaunch_mode: the newest mode read, when it is of the last main turn (`turn`) or later;
/// else the narrower of it and the launch's. With the last Stop's effort. None: not known.
fn relaunch_mode(
    dir: &[u8],
    seen: Option<(&'static str, i64)>,
    turn: Option<i64>,
    launch: Option<&'static str>,
) -> Option<Mode> {
    let file = read_mode(dir).unwrap_or(Val::Null);
    let stop = mode_at(&file, "stop_mode").zip(ms_at(&file, "stop_at"));
    let (mode, at) = match (stop, seen) {
        (Some(stop), Some(seen)) if seen.1 > stop.1 => seen,
        (stop, seen) => stop.or(seen)?,
    };
    let effort = util::plain_at(&file, "stop_effort");
    let effort = effort.and_then(|e| {
        let mut all = restart::EFFORTS.into_iter();
        all.find(|x| x.as_bytes() == e.b)
    });
    if turn.is_some_and(|t| at + MODE_SLACK_MS >= t) {
        return Some((mode, effort));
    }
    Some((narrower(launch.unwrap_or("default"), mode)?, effort))
}

// ------------------------------------------------------------------ a background job

/// restart::job: the short id of a background session's job whose state.json names this session and
/// whose flags a restart onto `to` in `mode` may not lose.
fn job(
    job_dir: Option<&[u8]>,
    sid: &[u8],
    mode: Option<&str>,
    to: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let unknown = || "job-unknown".to_string();
    let dir = job_dir.filter(|d| util::is_abs(d) && fs::path(d).is_dir());
    let dir = no_slash(dir.ok_or_else(unknown)?);
    let short = fs::basename(dir);
    if !restart::is_short(&short) {
        return Err(unknown());
    }
    let state = json_file(&in_dir(dir, "state.json"), 4 * 1024 * 1024);
    let state = state.filter(|s| util::plain_at(s, "sessionId").is_some_and(|v| v.b == sid));
    let state = state.ok_or_else(unknown)?;
    // flags that are no list of words count as one unknown flag
    let flags = flag_words(state.get("respawnFlags"));
    let Some(flags) = flags.filter(|f| !drops(f)) else {
        return Err("restriction-lost".into());
    };
    let checked = to.is_some_and(|v| KEEPSET_CHECKED.iter().any(|k| k.as_bytes() == v));
    if !checked && risky(&flags) {
        return Err("keepset-unverified".into());
    }
    if mode.is_some_and(|m| m != "bypassPermissions") && bypasses(&flags) {
        return Err("bypass-left".into());
    }
    Ok(short)
}

/// A list of strings.
fn flag_words(v: Option<&Val>) -> Option<Vec<Vec<u8>>> {
    let Some(Val::Arr(a)) = v else { return None };
    a.iter().map(|w| util::plain(w).map(|p| p.b)).collect()
}

fn in_list(l: &[&str], name: &[u8]) -> bool {
    l.iter().any(|x| x.as_bytes() == name)
}

/// `--name=value`: the name, and the value when there is one.
fn split_flag(w: &[u8]) -> (&[u8], Option<&[u8]>) {
    match w.iter().position(|c| *c == b'=') {
        Some(i) => (&w[..i], Some(&w[i + 1..])),
        None => (w, None),
    }
}

/// restart::respawn_drops: a restart of the job would drop a flag that may restrict the session.
fn drops(a: &[Vec<u8>]) -> bool {
    let word = |i: usize| a.get(i).is_some_and(|w| !w.starts_with(b"-"));
    let mut i = 0;
    while i < a.len() {
        let at = i;
        i += 1;
        if word(at) {
            continue;
        }
        let (name, value) = split_flag(&a[at]);
        let (val, flag) = (in_list(KEEP_VAL, name), in_list(KEEP_BOOL, name));
        let kept = if value.is_some() {
            name != b"-m" && (val || flag)
        } else if val {
            let has = i < a.len();
            i += usize::from(has);
            let kept = name != b"-m" && has;
            while kept && in_list(KEEP_VAR, name) && word(i) {
                i += 1;
            }
            kept
        } else {
            flag
        };
        if !kept {
            if !in_list(DROP_OK, name) {
                return true;
            }
            while word(i) {
                i += 1;
            }
        }
    }
    false
}

/// restart::risky_flags: a flag whose loss may widen the session.
fn risky(a: &[Vec<u8>]) -> bool {
    a.iter().enumerate().any(|(i, w)| {
        if !w.starts_with(b"-") {
            return false;
        }
        let (name, value) = split_flag(w);
        if name == b"--permission-mode" {
            let v = value.or_else(|| a.get(i + 1).map(Vec::as_slice));
            let wide = ["default", "acceptEdits", "auto", "bypassPermissions"];
            return !v.is_some_and(|v| in_list(&wide, v));
        }
        !in_list(DROP_OK, name) && !in_list(LOSS_OK, name)
    })
}

/// restart::bypass_flags.
fn bypasses(a: &[Vec<u8>]) -> bool {
    a.iter().enumerate().any(|(i, w)| match w.as_slice() {
        b"--dangerously-skip-permissions" | b"--permission-mode=bypassPermissions" => true,
        b"--permission-mode" => a.get(i + 1).is_some_and(|v| v == b"bypassPermissions"),
        _ => false,
    })
}

// ------------------------------------------------------------------ hold, background work, transcript

/// restart::hold: the version Claude Code's own cache says is the last allowed is older than `to`; a
/// cache that cannot be read says nothing, which refuses too.
fn hold(to: &[u8]) -> Result<(), String> {
    let unknown = || Err("version-unknown".to_string());
    let dir = util::env("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty());
    let dir = dir.unwrap_or_else(fs::home);
    let file = in_dir(no_slash(&dir), ".claude.json");
    let m = std::fs::symlink_metadata(fs::path(&file)).ok();
    if !m.is_some_and(|m| m.is_file() && m.len() <= HOLD_MAX as u64) {
        return unknown();
    }
    let Some(mut at) = json_file(&file, HOLD_MAX + 1) else {
        return unknown();
    };
    for key in ["cachedGrowthBookFeatures", "tengu_max_version_config"] {
        match at.get(key) {
            None | Some(Val::Null) => return Ok(()),
            Some(v @ Val::Map(_)) => at = v.clone(),
            Some(_) => return unknown(),
        }
    }
    match at.get("external") {
        None | Some(Val::Null) => Ok(()),
        v if !fits(v, restart::is_ver) => unknown(),
        v => {
            let last = v.and_then(util::plain).unwrap_or_else(|| PStr::ascii(""));
            match launch::vcmp(to, &last.b) {
                Ordering::Greater => Err("on-hold".into()),
                _ => Ok(()),
            }
        }
    }
}

/// restart::background: what the newest Stop listed: `background-work` with the tasks' types, or
/// `crons`.
fn background(dir: &[u8]) -> Option<(&'static str, Vec<PStr>)> {
    // where nothing says which slot is the newest, what any of them lists is under way
    let slots = sidecar::newest_of(dir);
    let list = |key: &str| -> Vec<&Val> {
        let own = slots.iter().filter_map(|s| match s.get(key) {
            Some(Val::Arr(a)) => Some(a),
            _ => None,
        });
        own.flatten().collect()
    };
    let kind = |t: &Val| {
        let kind = t.get("type").and_then(util::scalar);
        kind.unwrap_or_else(|| PStr::ascii("other"))
    };
    let mut types: Vec<PStr> = list("tasks").into_iter().map(kind).collect();
    if !types.is_empty() {
        types.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
        types.dedup_by(|a, b| util::eq(a, b));
        return Some(("background-work", types));
    }
    (!list("crons").is_empty()).then(|| ("crons", Vec::new()))
}

/// restart::transcript_ok: the transcript the hooks noted is `<sid>.jsonl` and holds something.
fn transcript_ok(dir: &[u8], sid: &[u8]) -> bool {
    let noted = read_mode(dir).and_then(|m| util::plain_at(&m, "transcript"));
    noted.is_some_and(|t| {
        let file = std::fs::metadata(fs::path(&t.b));
        fs::basename(&t.b) == util::join(&[sid, b".jsonl"])
            && file.is_ok_and(|m| m.is_file() && m.len() > 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lists are restart.pm's, which tools/respawn-keepset holds to every Claude Code.
    #[test]
    fn the_flag_lists_are_perls() {
        let pm = crate::testkit::repo_dir().join("plugin/helper/lib/restart.pm");
        let pm = std::fs::read_to_string(pm).unwrap();
        let list = |name: &str| -> Vec<String> {
            let from = pm.find(&format!("our @{name} =")).unwrap();
            let l = &pm[from..];
            let l = &l[l.find("qw(").unwrap() + 3..];
            let l = l[..l.find(')').unwrap()].split_whitespace();
            l.map(str::to_string).collect()
        };
        assert_eq!(list("KEEP_VAL"), KEEP_VAL);
        assert_eq!(list("KEEP_VAR"), KEEP_VAR);
        assert_eq!(list("KEEP_BOOL"), KEEP_BOOL);
        assert_eq!(list("DROP_OK"), DROP_OK);
        assert_eq!(list("LOSS_OK"), LOSS_OK);
        assert_eq!(list("KEEPSET_CHECKED"), KEEPSET_CHECKED);
        assert_eq!(list("MODES"), restart::MODES);
        assert_eq!(list("EFFORTS"), restart::EFFORTS);
        assert_eq!(list("C_KEYS"), restart::C_KEYS);
        assert!(pm.contains("our @LOSS_OK = (@DROP_OK, qw("));
    }
}
