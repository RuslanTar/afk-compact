//! `status`: the allow rule, the commands the user runs, automatic relaunch, production reads, protected branches and the
//! user's patterns that were stopped.

use super::{Piece, at, ev, glue, is_at, text_of, text_or};
use crate::corelib::ctx::LAUNCHER_DIR;
use crate::corelib::git;
use crate::corelib::rc::RunCtx;
use crate::corelib::settings::{Source, key};
use crate::corelib::settings_rules::{Auto, relaunch};
use crate::corelib::{jobrec, settings_read, util};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use std::collections::BTreeSet;

/// The most bytes of a settings file `allow_lines` reads.
const RULES_MAX: usize = 4 * 1024 * 1024;

/// cmd/status.pl `allow_lines`: the rule for default mode, and the older plugin folders an allow rule still
/// names. Read only.
pub fn allow_lines(rc: &RunCtx, cwd: Option<&[u8]>) -> Vec<PStr> {
    let Some(store) = rc.ctx.store_cmd() else {
        return vec![
            "allow rule (default mode): none (the plugin folder path holds both quote kinds: store_path_unquotable)"
                .piece(),
        ];
    };
    let root = &rc.ctx.root;
    let env = util::env("CLAUDE_PLUGIN_ROOT");
    let real = fs::real_path(env.as_deref().unwrap_or(b""));
    let now: Vec<&[u8]> = [Some(root.as_slice()), env.as_deref(), real.as_deref()]
        .into_iter()
        .flatten()
        .filter(|p| !p.is_empty())
        .collect();
    let mut old = BTreeSet::new();
    for f in allow_files(cwd) {
        for dir in rule_folders(rc, &f) {
            let real = fs::real_path(&dir).unwrap_or_default();
            if !now.contains(&dir.as_slice()) && !now.contains(&real.as_slice()) {
                old.insert(dir);
            }
        }
    }
    let mut l = vec![glue(&[
        &"allow rule (default mode): Bash(",
        &crate::rx::text(&store),
        &" wait *)",
    ])];
    l.extend(old.iter().map(|d| {
        glue(&[
            &"allow rule for an older plugin folder: ",
            &util::abbrev(d),
            &"; current: ",
            &util::abbrev(root),
        ])
    }));
    l
}

/// `_allow_files`: the user's settings files and the project's, each once.
fn allow_files(cwd: Option<&[u8]>) -> Vec<Vec<u8>> {
    let mut f: Vec<Vec<u8>> = Vec::new();
    if let Some(cfg) = util::env("CLAUDE_CONFIG_DIR").filter(|c| !c.is_empty()) {
        f.push(util::join(&[&cfg, b"/settings.json"]));
    }
    f.push(util::join(&[&fs::home(), b"/.claude/settings.json"]));
    let cwd = match cwd {
        Some(c) => Some(c.to_vec()),
        None => std::env::current_dir()
            .ok()
            .map(|d| fs::os_text(d.as_os_str())),
    };
    let top = cwd
        .as_deref()
        .and_then(|c| git::where_is(&git::Host, Some(c), 1000).toplevel);
    for p in [cwd, top].into_iter().flatten() {
        for name in [&b"settings.json"[..], b"settings.local.json"] {
            f.push(util::join(&[&p, b"/.claude/", name]));
        }
    }
    let mut seen = BTreeSet::new();
    f.retain(|p| {
        let q = fs::path(p);
        seen.insert(p.clone()) && q.is_file() && !q.is_symlink()
    });
    f
}

/// `_rule_folders`: the plugin folders a settings file's permissions.allow entries name before the
/// launcher's path.
fn rule_folders(rc: &RunCtx, file: &[u8]) -> Vec<Vec<u8>> {
    let j = fs::read_file(file, Some(RULES_MAX)).and_then(|raw| jsonc::decode_as_perl(&raw).ok());
    let allow = j.as_ref().and_then(|j| j.get("permissions")?.get("allow"));
    let Some(Val::Arr(l)) = allow else {
        return Vec::new();
    };
    let tail = util::join(&[
        b"/",
        LAUNCHER_DIR.as_bytes(),
        b"/",
        &rc.ctx.brand.b,
        b"-store",
    ]);
    let mut out = Vec::new();
    for s in l.iter().filter_map(util::plain).map(|p| p.b) {
        let mut from = 0;
        while let Some(i) = crate::watch::io::find(&s[from..], &tail) {
            let end = from + i;
            // what follows the last quote, parenthesis or blank before it
            let cut = |c: &u8| matches!(c, b'"' | b'\'' | b'(' | b' ' | 0x09..=0x0d);
            let start = s[..end].iter().rposition(cut).map_or(0, |n| n + 1);
            if s[start..end].starts_with(b"/") {
                out.push(s[start..end].to_vec());
            }
            from = end + tail.len();
        }
    }
    out
}

/// cmd/status.pl `user_run_lines`. `old_folder`: an old default folder is read; `queue`: queue_cmd is set.
pub fn user_run_lines(rc: &RunCtx, sid: Option<&[u8]>, old_folder: bool, queue: bool) -> Vec<PStr> {
    let Some(store) = rc.ctx.store_cmd() else {
        return Vec::new();
    };
    let store = crate::rx::text(&store);
    let first = ["smoke", "project init", "project copy", "watch prune"];
    let mut words: Vec<PStr> = first.iter().map(Piece::piece).collect();
    if let Some(sid) = sid {
        words.push(glue(&[
            &"reconcile --sid ",
            &PStr::bytes(sid),
            &" --orphans --full",
        ]));
    }
    words.push("report".piece());
    words.push("settings reset <key> --apply".piece());
    if old_folder {
        words.push("migrate".piece());
    }
    if queue {
        words.push("queue check".piece());
    }
    let mut l = vec!["user-run commands (type them yourself, with the leading !):".piece()];
    l.extend(words.iter().map(|w| glue(&[&"  ! ", &store, &" ", w])));
    l
}

/// cmd/status.pl `relaunch_lines`. `dir`: the session's folder; `unmatched`: jobrec::unmatched's rows, the
/// relaunches no recorded job matched. A job's output path comes from the Bash result text
/// (jobrec::$OUTPUT_PATH_SOURCE `result-text`, the one source this helper has).
pub fn relaunch_lines(rc: &RunCtx, dir: Option<&[u8]>, unmatched: &[Val]) -> Vec<PStr> {
    let r = relaunch(&rc.ctx, &rc.settings);
    let auto = r.auto.label();
    let state = match r.auto {
        Auto::On => "active (read-only jobs and allowlisted jobs)",
        Auto::Shadow => "shadow (reports would-relaunch, runs nothing)",
        Auto::Off => "off",
    };
    let mut l = vec![format!(
        "automatic relaunch: {state} · relaunch_auto {auto}"
    )];
    let mut jobs = dir.map_or_else(Vec::new, |d| jobrec::read_rows(&jobrec::jobs_path(d)));
    jobs.retain(|r| ev(r) == b"job");
    let mut line = "  output path: from the Bash result text, checked against the task-file layout"
        .to_string();
    if !jobs.is_empty() {
        let with = jobs.iter().filter(|j| at(j, "output_path").is_some());
        let (n, with) = (jobs.len(), with.count());
        line += &format!(" · this session {n} jobs, {with} with an output path");
    }
    let differs = |j: &&Val| is_at(j, "output_path_check", "differs");
    match jobs.iter().filter(differs).count() {
        0 => {}
        n => line += &format!(", {n} differ from the layout"),
    }
    l.push(line);
    if !r.allow.is_empty() {
        let used = if r.auto == Auto::On {
            "active".to_string()
        } else {
            format!("not used while relaunch_auto is {auto}")
        };
        l.push(format!(
            "  relaunch_allow: {} patterns, {used}",
            r.allow.len()
        ));
    }
    for (key, _) in &r.invalid {
        let what = if *key == "relaunch_auto" {
            "off used"
        } else {
            "pattern dropped"
        };
        l.push(format!("  config: {key} invalid, {what}"));
    }
    let mut l: Vec<PStr> = l.iter().map(Piece::piece).collect();
    if let Some(from) = &r.clamped {
        l.push(glue(&[
            &"  config: relaunch_quiet_s ",
            &text_of(from),
            &" clamped to ",
            &r.quiet_s,
        ]));
    }
    l.extend(unmatched.iter().map(|p| {
        glue(&[
            &"  relaunch unmatched: ",
            &text_or(p, "task_id", "-"),
            &" (no recorded job ran the bumped command)",
        ])
    }));
    l
}

/// %SRC.
fn source(rc: &RunCtx, key: &str) -> &'static str {
    match rc.settings.source(key) {
        Source::Settings => "settings file",
        Source::Safe => "safe value",
        _ => "default",
    }
}

/// cmd/status.pl `prod_lines`.
pub fn prod_lines(rc: &RunCtx) -> Vec<PStr> {
    let p = &rc.prod;
    let k = key("unattended_prod_reads").expect("a settings key");
    let reads = settings_read::switch_form(k, &PStr::ascii(p.reads())).unwrap_or("false");
    let shipped = p.classes.len() - p.user();
    let mut l = vec![
        format!(
            "unattended_prod_reads: {reads} ({}) · production patterns: {} + {} yours",
            source(rc, "unattended_prod_reads"),
            if shipped > 0 { "prod-token" } else { "none" },
            p.user()
        )
        .piece(),
    ];
    if p.reads_invalid {
        l.push("  config: unattended_prod_reads invalid, false used".piece());
    }
    let bad = p.invalid.iter();
    l.extend(bad.map(|n| format!("  config: prod_patterns #{n} invalid, dropped").piece()));
    l
}

/// cmd/status.pl `protected_lines`: an ignored entry by its place, never its text.
pub fn protected_lines(rc: &RunCtx) -> Vec<PStr> {
    let p = &rc.protected;
    let mut l = vec![
        format!(
            "protected branches: the shipped list + {} yours ({})",
            p.globs.len(),
            source(rc, "protected_branches")
        )
        .piece(),
    ];
    let warn = |n: &usize| {
        format!(
            "  warning: protected_branches #{n} invalid, ignored (the shipped list still applies)"
        )
        .piece()
    };
    l.extend(p.invalid.iter().map(warn));
    l
}

/// %REGEX_SAFE: what the plugin did instead.
const SAFE: [(&str, &str); 6] = [
    (
        "secret_extra_rules",
        "counted as a hit of its kind on what it checked",
    ),
    ("prod_patterns", "counted as production"),
    ("protected_branches", "counted as protected"),
    ("ticket_pattern", "no ticket used"),
    ("relaunch_allow", "not allowlisted (asks)"),
    ("deny_class_patterns", "not used for the class"),
];

/// %REGEX_WHY, the more telling one last (%REGEX_RANK).
const WHY: [(&str, &str); 4] = [
    ("error", "could not run"),
    ("load", "stopped while the machine was busy"),
    ("budget", "not run (the time for your patterns was used up)"),
    ("timeout", "stopped after its time limit"),
];

/// cmd/status.pl `regex_lines` over the session's hook rows: one line per pattern, by key and place.
pub fn regex_lines(rows: &[Val]) -> Vec<PStr> {
    let rank = |w: &PStr| WHY.iter().position(|(n, _)| util::is(w, n));
    // each pattern in the order it was first seen, with its most telling row
    let mut all: Vec<((&str, &str), PStr, PStr)> = Vec::new();
    for r in rows.iter().filter(|r| ev(r) == b"regex_timeout") {
        let of = |k: &str| text_or(r, k, "");
        let (k, i, w) = (of("key"), of("index"), of("why"));
        if !(1..=3).contains(&i.b.len()) || !i.b.iter().all(u8::is_ascii_digit) {
            continue;
        }
        let Some(key) = SAFE.iter().find(|(n, _)| util::is(&k, n)) else {
            continue;
        };
        match all
            .iter_mut()
            .find(|(n, at, _)| n.0 == key.0 && at.b == i.b)
        {
            Some(slot) if rank(&w) > rank(&slot.2) => slot.2 = w,
            Some(_) => {}
            None => all.push((*key, i, w)),
        }
    }
    let line = |((key, safe), i, w): &((&str, &str), PStr, PStr)| {
        let why = rank(w).map_or("stopped", |n| WHY[n].1);
        let simpler = if util::is(w, "timeout") {
            " (make the pattern simpler)"
        } else {
            ""
        };
        glue(&[
            &format!("warning: {key} #"),
            i,
            &format!(" {why}; {safe}{simpler}"),
        ])
    };
    all.iter().map(line).collect()
}
