//! `status`: the settings in short, the queue, and options saved under a former name.

use super::{Piece, glue, joined};
use crate::corelib::rc::RunCtx;
use crate::corelib::settings_read::num_clamped;
use crate::corelib::settings_rules::{TicketRe, ticket_re};
use crate::corelib::settings_view::{Shown, effective_rows, row_text, value_warnings};
use crate::corelib::{settings_source, util};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::skills::core_queue::{self, Mode};

/// cmd/status.pl `settings_keys_line`.
pub fn settings_keys_line(rc: &RunCtx) -> PStr {
    let s = &rc.settings;
    let proceed = !util::is(&s.text("resume_proceed"), "confirm");
    let ticket = match ticket_re(s.value("ticket_pattern")) {
        TicketRe::Default | TicketRe::Unsupported => "default",
        TicketRe::Custom(_) => "custom",
        TicketRe::Invalid => "invalid (default used)",
    };
    let [reuse, evidence, quota] = [
        "handoff_reuse_window_min",
        "evidence_total_max_mb",
        "watch_quota_mb",
    ]
    .map(|k| num_clamped(&rc.ctx, s, k).map_or_else(|| "?".piece(), |(n, _)| n.piece()));
    glue(&[
        &format!(
            "settings: resume_proceed {proceed} ({}) · handoff_reuse_window_min ",
            s.source("resume_proceed").label()
        ),
        &reuse,
        &format!(
            " · ticket_pattern {ticket} · secret_extra_rules {} · evidence_total_max_mb ",
            rc.extra.rules.len() + rc.extra.names.len()
        ),
        &evidence,
        &" · watch_quota_mb ",
        &quota,
    ])
}

/// $AT_DEFAULT_PER_LINE.
const AT_DEFAULT_PER_LINE: usize = 22;

/// cmd/status.pl `values_lines`: every value in force: one line for each that is not its default, one or
/// two for those that are, then the warnings. Err: a pattern of the user's that only Perl can judge, for
/// which RunCtx::start has handed the call over already.
pub fn values_lines(rc: &RunCtx) -> Result<Vec<PStr>, String> {
    let saved = settings_source::options_source(&rc.ctx);
    let rows = effective_rows(&rc.ctx, &rc.settings, &saved);
    let rows = rows.map_err(|_| "a settings pattern left to Perl".to_string())?;
    let (def, set): (Vec<&Shown>, Vec<&Shown>) = rows.iter().partition(|r| r.at_default);
    let head = format!(
        "settings values: {} not at default, {} at default",
        set.len(),
        def.len()
    );
    let mut l = vec![head.piece()];
    l.extend(set.iter().map(|r| {
        let key = format!("  {} ", r.key.name);
        glue(&[&key, &row_text(r)])
    }));
    let per = if def.len() > AT_DEFAULT_PER_LINE {
        def.len().div_ceil(2)
    } else {
        def.len().max(1)
    };
    for part in def.chunks(per) {
        let one = |r: &&Shown| glue(&[&format!("{}=", r.key.name), &r.value]);
        let part: Vec<PStr> = part.iter().map(one).collect();
        l.push(glue(&[&"  at default: ", &joined(" · ", &part)]));
    }
    let store = rc.ctx.store_cmd();
    l.extend(value_warnings(&rc.ctx, &rows, &saved, store.as_ref()));
    Ok(l)
}

/// The queue adapter's mode (no queue call: the setting, the file and this session's last list outcome).
pub fn queue_lines(rc: &RunCtx) -> Vec<PStr> {
    let m = core_queue::mode(rc, None, None);
    let mut line = glue(&[&"queue: ", &m.text()]);
    if m == Mode::On && rc.sid_dir().is_none() {
        line = glue(&[
            &line,
            &" (this session's queue state unknown: no session id)",
        ]);
    }
    let mut l = vec![line];
    if m != Mode::Off && rc.ctx.store_cmd().is_some() {
        l.push(
            "  queue check (user-run, above) runs your program's list once and checks the reply against \
             assets/queue-contract.md"
                .piece(),
        );
    }
    l
}

/// settings::former_name_keys: the pluginConfigs keys of the settings file that start `<former name>@`,
/// sorted, with how many options each has; those with none left out.
fn former_name_keys(rc: &RunCtx, names: &[&str]) -> Vec<(PStr, usize)> {
    let other = |n: &&&str| !util::is(&rc.ctx.brand, n);
    let names: Vec<String> = names
        .iter()
        .filter(other)
        .map(|n| format!("{n}@"))
        .collect();
    let file = util::join(&[&settings_source::config_dir(), b"/settings.json"]);
    let s = fs::read_file(&file, None).and_then(|raw| jsonc::decode_as_perl(&raw).ok());
    let Some(Val::Map(all)) = s.as_ref().and_then(|s| s.get("pluginConfigs")) else {
        return Vec::new();
    };
    let options = |v: &Val| match v.get("options") {
        Some(Val::Map(o)) => o.len(),
        _ => 0,
    };
    let old = |k: &PStr| names.iter().any(|n| k.b.starts_with(n.as_bytes()));
    let mut out: Vec<(PStr, usize)> = all
        .iter()
        .filter(|(k, _)| old(k))
        .map(|(k, v)| (k.clone(), options(v)))
        .filter(|(_, n)| *n > 0)
        .collect();
    out.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
    out
}

/// cmd/status.pl `former_name_lines`; `names`: settings.pm's @FORMER_NAMES.
pub fn former_name_lines(rc: &RunCtx, names: &[&str]) -> Vec<PStr> {
    let now = match &rc.settings.config_key {
        Some(k) if !util::is(k, "ambiguous") => k.clone(),
        _ => glue(&[&rc.ctx.brand, &"@…"]),
    };
    let line = |(k, n): (PStr, usize)| {
        let (options, is, it) = if n == 1 {
            ("option", "is", "it")
        } else {
            ("options", "are", "them")
        };
        glue(&[
            &format!("warning: {n} plugin {options} saved under the old name \""),
            &k,
            &format!("\" {is} not read; move {it} to \""),
            &now,
            &"\" in /config",
        ])
    };
    former_name_keys(rc, names).into_iter().map(line).collect()
}
