//! hook/start: SessionStart (plugin/helper/cmd/hook.pl on_SessionStart, own_data_name, own_data_dir). The
//! block after a compaction is start_compact.rs's.

use super::start_compact::session_compact;
use super::{Call, Done};
use crate::corelib::load_records::{Stashed, note_load};
use crate::corelib::rc::{RunCtx, exec_version};
use crate::corelib::settings_source::load_source;
use crate::corelib::{cache_start, git, live_records, resumeblock, sidecar_write, sweep, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::timefmt;

/// What SessionStart asks of orphans.rs: whether a session's folder holds a stash, and the cross-session
/// finish pass.
pub struct Orphans<'a> {
    pub stashed: Stashed<'a>,
    pub pass: &'a dyn Fn(&mut RunCtx),
}

const SOURCES: [&str; 5] = ["startup", "resume", "clear", "compact", "fork"];

/// The payload's source, or `other`; with the newline Perl's `$` takes.
fn source(p: &Val) -> String {
    let t = util::plain_at(p, "source").map(|t| String::from_utf8_lossy(&t.b).into_owned());
    let known = |t: &String| SOURCES.contains(&t.strip_suffix('\n').unwrap_or(t));
    t.filter(known).unwrap_or_else(|| "other".into())
}

/// hook.pl own_data_name: the plugin's data folder as Claude Code names it.
fn own_data_name(rc: &RunCtx) -> Vec<u8> {
    let mkt = load_source(&rc.ctx, None).mkt;
    let id = util::cat(&[&rc.ctx.brand, &PStr::ascii("@"), &mkt]);
    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    let id = String::from_utf8_lossy(&id.b).into_owned();
    let id: String = id.chars().map(|c| if word(c) { c } else { '-' }).collect();
    id.into_bytes()
}

/// hook.pl own_data_dir: where last-version is kept: this plugin's folder beside the one
/// CLAUDE_PLUGIN_DATA names, whichever plugin's that is; None for any other shape.
fn own_data_dir(rc: &RunCtx) -> Option<Vec<u8>> {
    let data = util::env("CLAUDE_PLUGIN_DATA").filter(|d| d.starts_with(b"/"))?;
    let end = data.iter().rposition(|c| *c != b'/').map_or(1, |i| i + 1);
    let data = &data[..end];
    // Perl's split: an empty first part, which counts
    let parts: Vec<&[u8]> = std::iter::once(&b""[..])
        .chain(data.split(|c| *c == b'/').filter(|p| !p.is_empty()))
        .collect();
    let n = parts.len();
    if n < 4 || parts.iter().any(|p| matches!(*p, b"." | b"..")) {
        return None;
    }
    if parts[n - 3] != b"plugins" || parts[n - 2] != b"data" {
        return None;
    }
    let own = own_data_name(rc);
    if parts[n - 1] == own {
        return Some(data.to_vec());
    }
    let at = data.iter().rposition(|c| *c == b'/')?;
    Some(util::join(&[&data[..at], b"/", &own]))
}

fn under_temp(p: &PStr) -> bool {
    fs::clean_path(&p.b, None).is_some_and(|b| sweep::temp_root(&PStr { b, utf8: p.utf8 }))
}

/// The row and the file of a Claude Code version that is not the last one seen.
fn version_hint(rc: &mut RunCtx) {
    let (Some(now), Some(dir)) = (exec_version(), own_data_dir(rc)) else {
        return;
    };
    let file = util::join(&[&dir, b"/last-version"]);
    let last = fs::read_file(&file, None).map(|mut l| {
        l.retain(|c| !matches!(c, b'\t'..=b'\r' | b' '));
        l
    });
    if last.as_ref().is_some_and(|l| *l == now.b) {
        return;
    }
    if let Some(l) = last.filter(|l| !l.is_empty()) {
        let row = vec![
            ("from", Val::Str(PStr::bytes(&l))),
            ("to", Val::Str(now.clone())),
        ];
        rc.emit("version_hint", row);
    }
    let _ = util::write_atomic(&file, &util::join(&[&now.b, b"\n"]), 0o600);
}

pub fn session_start(c: &mut Call, orphans: &Orphans) -> Result<Done, Died> {
    let sid = c.rc.sid().unwrap_or(b"").to_vec();
    let src = source(&c.payload);
    let is = |l: &[&str]| l.contains(&src.strip_suffix('\n').unwrap_or(&src));
    let pad = util::plain_at(&c.payload, "scratchpad_dir").filter(|p| p.b.starts_with(b"/"));
    let dir = c.rc.sid_dir();
    if let (Some(d), Some(p)) = (&dir, &pad) {
        let _ = sidecar_write::note_scratchpad(d, p, &src);
    }
    let cwd = util::plain_at(&c.payload, "cwd").map(|c| c.b);
    let _ = note_load(&mut c.rc, &src, cwd.as_deref(), orphans.stashed);
    let agent = c.payload.get("agent_id").is_some_and(|a| *a != Val::Null);
    if !agent {
        cache_start::on_start(&c.rc.ctx, &sid, c.payload.get("transcript_path"));
        if src != "compact" {
            util::trace(&format!("cache-shim {}", cache_start::keep_shim(&c.rc.ctx)));
        }
    }
    if src == "compact" {
        return Ok(Done {
            out: session_compact(c)?,
            given: Val::Null,
        });
    }
    let rc = &mut c.rc;
    if rc.root_ok("handoff_root") {
        let at = git::where_is(&git::Host, cwd.as_deref(), git::TIMEOUT_MS);
        let _ = live_records::write_live(
            rc,
            &sid,
            c.payload.get("cwd"),
            at.toplevel.as_deref(),
            &src,
            at.head.as_deref(),
        );
        let _ = live_records::close_gone(rc, &sid);
    }
    let lineage = live_records::at_start(rc, &sid, &src);
    let own = rc.claude().clone();
    let pid = || Val::Num(Num::Iv(own.pid));
    let start = || own.lstart.clone().unwrap_or(Val::Null);
    if let Some(d) = dir.as_ref().filter(|_| is(&["startup", "resume", "clear"])) {
        let mut line = jsonc::encode_bytes(&jsonc::obj(vec![
            ("pid", pid()),
            ("pid_lstart", start()),
            ("source", jsonc::s(&src)),
            ("ts", jsonc::s(&timefmt::iso(timefmt::now(), false))),
        ]));
        line.push(b'\n');
        util::write_atomic(&util::join(&[d, b"/classic-alive.json"]), &line, 0o600)?;
    }
    if let Some(d) = dir.as_ref().filter(|_| src == "resume") {
        resumeblock::arm(rc, d, &sid);
    }
    if is(&["startup", "resume"]) {
        version_hint(rc);
    }
    let told = |k: &str| {
        lineage
            .as_ref()
            .and_then(|l| l.get(k))
            .cloned()
            .unwrap_or(Val::Null)
    };
    let alive = dir
        .as_ref()
        .is_some_and(|d| fs::path(&util::join(&[d, b"/mod-alive.json"])).exists());
    let temp = pad.as_ref().map(|p| Val::Bool(under_temp(p)));
    let row = vec![
        ("phase", jsonc::s("start")),
        ("source", jsonc::s(&src)),
        ("reason", Val::Null),
        ("mod_loaded", Val::Bool(alive)),
        ("previous_session_id", told("previous_session_id")),
        ("lineage_reason", told("lineage_reason")),
        ("pid", pid()),
        ("pid_lstart", start()),
        (
            "scratchpad",
            jsonc::s(if pad.is_some() { "present" } else { "absent" }),
        ),
        ("under_temp_root", temp.unwrap_or(Val::Null)),
    ];
    rc.emit("session", row);
    if is(&["startup", "resume", "clear"]) {
        (orphans.pass)(rc);
    }
    Ok(Done::default())
}

/// The event without orphans.rs, whose functions are not here yet: no session has a stash, and no
/// cross-session pass runs. For a comparison run only (hook/mod.rs keeps the event with Perl).
pub fn without_orphans(c: &mut Call) -> Result<Done, Died> {
    let orphans = Orphans {
        stashed: &|_| false,
        pass: &|_| {},
    };
    session_start(c, &orphans)
}
