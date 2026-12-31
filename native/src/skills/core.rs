//! core: where the skill commands call the core layer (plugin/helper/lib/skills/core.pm).
//! `settings`, `bind_sid` and `paths` are part of [`Sctx`] (sctx.rs), whose run context stands for
//! Perl's package globals.

use super::cli::End;
use super::sctx::Sctx;
use super::sutil::{self, glue};
use crate::corelib::log::{self, Envelope};
use crate::corelib::rc::RunCtx;
use crate::jsonc::{self, Num, PStr, Val};
use crate::proc::ident::Claude;

/// skills::core::roots_check: None when the folders the skills write in are safe, else the reason.
/// log_dir is not asked: the core falls back to its default.
pub fn roots_check(c: &Sctx) -> Option<&'static str> {
    let bad = ["handoff_root", "disposable_root"]
        .into_iter()
        .find(|k| !c.rc.root_ok(k))?;
    Some(c.rc.root_reason(bad).unwrap_or("root-unsafe"))
}

/// skills::core::log_event (`$ctx->log`): one row in `<watch>/<sid>.classic.jsonl`; false when it was
/// not written. The process is the helper's own, and there is no Claude Code version.
///
/// As in Perl the folder is log_dir as it is set, also where the root check refuses it.
pub fn log_event(c: &Sctx, ev: &str, fields: Vec<(&str, Val)>) -> bool {
    let Some(watch) = &c.watch else { return false };
    let file = glue(&[watch, &"/", &c.sid, &".classic.jsonl"]);
    if sutil::mkdir_p(watch).is_err() {
        return false;
    }
    let env = Envelope {
        ts: Val::Null,
        sid: Val::Str(c.sid.clone()),
        actor: jsonc::s(c.actor),
        writer: jsonc::s("helper"),
        pid: Val::Num(Num::Iv(i64::from(std::process::id()))),
        cc_version: Val::Null,
        turn_seq: Val::Null,
    };
    let row = log::row(&c.rc.ctx, ev, jsonc::map(fields), env);
    log::append(&file.b, &row).is_ok()
}

/// skills::core::claude_pid: None when there is no process number.
pub fn claude_pid(rc: &mut RunCtx) -> Option<Claude> {
    let c = rc.claude();
    (c.pid != 0).then(|| c.clone())
}

/// A hit of the secret rules, without its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub rule: PStr,
    /// In capitals: `HARD` or `WARN`.
    pub class: String,
}

impl Hit {
    pub fn hard(&self) -> bool {
        self.class == "HARD"
    }
}

/// skills::core::secrets_scan without `lines`. An error (a spec that cannot be read) is no clean text:
/// end the command with it.
pub fn secrets_scan(rc: &mut RunCtx, text: &PStr) -> Result<Vec<Hit>, End> {
    let hits = rc.scan(text)?;
    let one = |h: crate::secrets::Hit| Hit {
        rule: sutil::text(&PStr::bytes(h.rule.as_bytes())),
        class: h.class.to_uppercase(),
    };
    Ok(hits.into_iter().map(one).collect())
}
