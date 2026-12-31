//! `status`: the `restart on update` lines (cmd/status.pl `restart_lines`, `_drift_text`): the setting and
//! the route, this session's last outcome, and store-wide the background restarts that failed after the
//! kill and the launcher's refusals. Read only; `claude --version` runs only while the setting is on.

use super::{Piece, at, glue, joined, text_of, text_or};
use crate::corelib::rc::{self, RunCtx};
use crate::corelib::restart::{self, PROTO};
use crate::corelib::restart_launcher::{self as launcher, REPORT_MS};
use crate::corelib::settings::Source;
use crate::corelib::util;
use crate::jsonc::{PStr, Val};
use crate::proc::run::{self, Opts};
use crate::timefmt;

/// %RESTART_LAST: what a skipped restart waits for.
const WAITS: [(&str, &str); 17] = [
    ("background-work", "background tasks would be lost"),
    ("crons", "session crons would be lost"),
    ("draft", "a draft in the prompt box"),
    ("present", "someone at the prompt"),
    ("remote", "a remote client"),
    ("attached", "a client attached"),
    ("session-rules", "rules set for this session"),
    ("session-dirs", "folders added in this session"),
    ("worktree", "in a worktree"),
    ("no-launcher", "not started through the launcher"),
    (
        "fg-not-shipped",
        "terminal restarts not enabled in this version yet",
    ),
    (
        "bg-not-shipped",
        "background restarts not enabled in this version yet",
    ),
    ("on-hold", "that release is on hold"),
    ("bypass-left", "a permission bypass would come back"),
    (
        "restriction-lost",
        "a restriction it was started with would be lost (a launch flag a restart does not apply again)",
    ),
    (
        "keepset-unverified",
        "a restriction it was started with may be lost (what a restart keeps is not checked for that version yet)",
    ),
    (
        "mode-unknown",
        "the permission mode to restart in is not known",
    ),
];

/// %LAUNCHER_REASON: the launcher's refusal reasons.
const REFUSALS: [(&str, &str); 15] = [
    ("exit-code", "Claude Code did not exit cleanly"),
    ("pattern", "the note was not valid"),
    ("proto", "another note version"),
    ("token", "the note was for another launch"),
    ("age", "the note was too old"),
    ("window", "the exit came too late"),
    ("other-session", "the launch was bound to another session"),
    ("bypass", "bypass was not allowed at launch"),
    ("mode-changed", "the permission mode changed"),
    ("launch-file", "a file it was started with is gone"),
    ("cap", "3 restarts in the last hour"),
    ("no-terminal", "no terminal to start it in"),
    ("consume", "the note could not be taken"),
    ("cancelled", "stopped with Ctrl+C"),
    ("start-failed", "the new version did not start"),
];

fn meaning(l: &[(&str, &'static str)], word: &[u8]) -> Option<&'static str> {
    let found = l.iter().find(|(w, _)| w.as_bytes() == word);
    found.map(|(_, t)| *t)
}

/// cmd/status.pl `restart_lines`; `rows`: the session's mod rows.
pub fn restart_lines(rc: &mut RunCtx, sid: Option<&[u8]>, rows: &[Val]) -> Vec<PStr> {
    let mut l = setting_lines(rc, sid);
    l.extend(last_line(rows));
    let now = restart::now_ms();
    for f in restart::failed_bg(rc.watch(), now, true) {
        let short = text_of(&f.report.short);
        l.push(glue(&[
            &"  restart of background session ",
            &short,
            &" failed (",
            &text_of(&f.report.code),
            &format!(
                ", {}). Start it again with: claude respawn ",
                timefmt::hhmm((f.at / 1000) as f64)
            ),
            &short,
            &"   or look at it with: claude attach ",
            &short,
        ]));
    }
    for r in launcher::refusals(&rc.ctx, None, None, false) {
        let Some(sid) = r.sid.filter(|_| now - r.at * 1000 < REPORT_MS) else {
            continue;
        };
        let why = meaning(&REFUSALS, &r.reason).map_or(String::new(), |w| format!(": {w}"));
        l.push(glue(&[
            &"  launcher did not restart session ",
            &PStr::bytes(&sid[..sid.len().min(8)]),
            &" (",
            &PStr::bytes(&r.reason),
            &why,
            &format!(
                ", {}). Resume with: claude --resume ",
                timefmt::hhmm(r.at as f64)
            ),
            &PStr::bytes(&sid),
        ]));
    }
    l
}

/// The setting, its route and the drift.
fn setting_lines(rc: &mut RunCtx, sid: Option<&[u8]>) -> Vec<PStr> {
    let os = launcher::os_name();
    if os != b"darwin" && os != b"linux" {
        return vec!["restart on update: not available on Windows yet".piece()];
    }
    let set = rc.settings.text("restart_on_update");
    if util::is(&set, "off") || *rc.settings.value("restart_on_update") == Val::Null {
        let default = rc.settings.source("restart_on_update") == Source::Default;
        let how = if default {
            " (default) · set restart_on_update in ~/.claude/settings.json to turn it on"
        } else {
            ""
        };
        return vec![glue(&[&"restart on update: off", &how])];
    }
    if util::is(&set, "shadow") {
        return vec!["restart on update: shadow (logs would-restart, restarts nothing)".piece()];
    }
    // a route that has not shipped yet is off: no `→ restarts` clause follows
    let (route, off) = if util::env("CLAUDE_CODE_SESSION_KIND").as_deref() == Some(b"bg") {
        let off = !launcher::bg_route();
        let more = if off {
            " · background restarts are not enabled in this version yet"
        } else {
            ""
        };
        (glue(&[&"background session (claude respawn)", &more]), off)
    } else {
        let brand = rc.ctx.brand.clone();
        let launch = util::env(&launcher::launch_env_name(&rc.ctx)).filter(|v| !v.is_empty());
        let found = launch
            .zip(sid)
            .and_then(|(dir, sid)| launcher::launcher(Some(&dir), sid, rc.claude()).ok());
        let Some(found) = found else {
            return vec![
                "restart on update: on · this session was not started through the launcher; foreground sessions need it:"
                    .piece(),
                glue(&[
                    &"  install: \"",
                    &util::text(&rc.ctx.root),
                    &"/scripts/",
                    &brand,
                    &"-claude\" --install",
                ]),
                glue(&[
                    &"  then start sessions with: ",
                    &brand,
                    &"-claude [your claude arguments]",
                ]),
            ];
        };
        let off = !launcher::fg_route();
        let more = if off {
            " · terminal restarts are not enabled in this version yet"
        } else {
            ""
        };
        let how = format!("-claude (proto {PROTO}, pid {}){more}", found.pid);
        (glue(&[&"launcher ", &brand, &how]), off)
    };
    vec![glue(&[
        &"restart on update: on · ",
        &route,
        &" · ",
        &drift_text(rc, off),
    ])]
}

/// `/\A\s*([0-9]+\.[0-9]+\.[0-9]+)(?:\s|\z)/`: the version a `claude --version` prints.
fn printed_version(out: &[u8]) -> Option<&[u8]> {
    let space = |c: &u8| matches!(c, 0x09..=0x0d | b' ');
    let from = out.iter().position(|c| !space(c))?;
    let v = out[from..].split(space).next()?;
    let parts: Vec<&[u8]> = v.split(|c| *c == b'.').collect();
    let ok = |p: &&[u8]| !p.is_empty() && p.iter().all(u8::is_ascii_digit);
    (parts.len() == 3 && parts.iter().all(ok)).then_some(v)
}

/// cmd/status.pl `_drift_text`.
fn drift_text(rc: &mut RunCtx, off: bool) -> PStr {
    let own = rc::exec_version().or_else(|| rc.cc_version().map(|(v, _)| v));
    let printed = launcher::claude_bin().map(|bin| {
        let r = run::run(&[util::os_word(&bin), "--version".into()], &Opts::default());
        if r.exit == 0 { r.out } else { Vec::new() }
    });
    let found = printed.as_deref().and_then(printed_version);
    let Some((there, own)) = found.zip(own.filter(|v| restart::is_ver(&v.b))) else {
        return "installed version unknown".piece();
    };
    if !launcher::vcmp(there, &own.b).is_gt() {
        return glue(&[&"up to date (", &own, &")"]);
    }
    let next = if off {
        ""
    } else {
        " → restarts at the next compaction"
    };
    glue(&[
        &"Claude Code ",
        &own,
        &" running, ",
        &PStr::bytes(there),
        &" installed",
        &next,
    ])
}

/// The items of a row's list.
fn items(row: &Val, key: &str) -> Vec<PStr> {
    match row.get(key) {
        Some(Val::Arr(l)) => l
            .iter()
            .map(|v| util::scalar(v).unwrap_or_else(|| "".piece()))
            .collect(),
        _ => Vec::new(),
    }
}

/// This session's last outcome.
fn last_line(rows: &[Val]) -> Option<PStr> {
    let kinds = ["done", "skipped", "failed", "would", "start"];
    let kind = |r: &Val| {
        let ev = super::ev(r);
        let rest = ev.strip_prefix(b"refresh_")?.to_vec();
        kinds.into_iter().find(|k| k.as_bytes() == rest)
    };
    let (r, kind) = rows.iter().rev().find_map(|r| Some((r, kind(r)?)))?;
    let ts = util::epoch_of(at(r, "ts")).unwrap_or_else(timefmt::now);
    let t = timefmt::hhmm(ts);
    let why = text_or(r, "why", "other");
    let ends: Vec<PStr> = ["from", "to"]
        .iter()
        .filter_map(|k| at(r, k).map(text_of))
        .collect();
    let ft = joined(" → ", &ends);
    Some(match kind {
        "done" => glue(&[
            &"  last: restarted ",
            &ft,
            &format!(" at {t} (same session)"),
        ]),
        "would" => {
            let running = items(r, "items");
            let line = glue(&[&"  last: would restart ", &ft, &format!(" ({t})")]);
            if running.is_empty() {
                line
            } else {
                glue(&[&line, &"; running then: ", &joined(", ", &running)])
            }
        }
        "start" => glue(&[
            &"  last: restarting on ",
            &text_or(r, "to", ""),
            &format!(" ({t})"),
        ]),
        "skipped" => {
            let w = meaning(&WAITS, &why.b).map_or(why, |w| w.piece());
            let types = items(r, "types");
            let types = if types.is_empty() {
                "".piece()
            } else {
                glue(&[&" (", &joined(", ", &types), &")"])
            };
            glue(&[&"  last: waiting, ", &w, &types, &format!(" (as of {t})")])
        }
        _ => {
            let again = [
                "exit-not-run",
                "exit-refused",
                "respawn-refused",
                "not-respawned",
            ];
            let retry = if again.iter().any(|w| util::is(&why, w)) {
                "; one more try at the next compaction"
            } else {
                ""
            };
            glue(&[&"  last: failed, ", &why, &format!(" ({t}){retry}")])
        }
    })
}
