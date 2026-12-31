//! `restart gate|arm|set|claim|respawn|respawn-cancel --sid S` (plugin/helper/cmd/restart.pl): the
//! mod's calls of a restart on an update. One JSON line a call and exit 0; a usage error exits 64.
//! The replies hold no path of the call.
//!
//! No route ships, so `respawn` answers `bg-not-shipped` and starts nothing. With the background
//! route's test seam on, the whole call is Perl's: the respawn runs in a detached child that Perl
//! forks, which this helper does not do.

use crate::args::{self, Parsed, Stop};
use crate::corelib::rc::RunCtx;
use crate::corelib::restart;
use crate::corelib::restart_gate::{Ask, gate};
use crate::corelib::restart_launcher::bg_route;
use crate::corelib::restart_note::{self as note, Arm, Claim, Set};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

const SUBS: [&[u8]; 6] = [
    b"gate",
    b"arm",
    b"set",
    b"claim",
    b"respawn",
    b"respawn-cancel",
];

fn run(argv: &[OsString]) -> i32 {
    args::main(|| restart_call(&args::bytes_of(argv)))
}

fn restart_call(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("restart", None, argv)?;
    let sub = opt.rest.first().map_or(&b""[..], Vec::as_slice);
    if !SUBS.contains(&sub) {
        let usage = "usage: restart gate|arm|set|claim|respawn|respawn-cancel --sid S";
        return Err(Stop::die(usage));
    }
    if sub == b"respawn" && bg_route() {
        return Err(Stop::Perl);
    }
    let mut rc = args::init_sid("restart", &opt, None)?;
    let now = opt.value("now-ms").and_then(restart::ms);
    let now = now.unwrap_or_else(restart::now_ms);
    let reply = match sub {
        b"gate" => ask(&mut rc, &opt, now),
        b"arm" => arm(&mut rc, &opt, now)?,
        b"set" => set(&mut rc, &opt, now)?,
        b"claim" => {
            let a = Claim {
                load_id: opt.value("load-id"),
                launch: given(&opt, "launch"),
                bg: opt.truthy("bg"),
                now,
            };
            note::claim(&rc, &a)?
        }
        b"respawn" => vec![
            ("ok", Val::Bool(false)),
            ("pid", Val::Null),
            ("why", jsonc::s("bg-not-shipped")),
        ],
        _ => {
            let nonce = opt.value("nonce").unwrap_or(b"");
            let failed = opt.value("state") == Some(b"failed");
            let (killed, note) = note::respawn_cancel(&mut rc, nonce, failed);
            vec![
                ("ok", Val::Bool(true)),
                ("killed", Val::Bool(killed)),
                ("note", Val::Bool(note)),
            ]
        }
    };
    args::out(&jsonc::encode(&jsonc::obj(reply)));
    Ok(0)
}

/// A flag's value that is not empty.
fn given<'a>(opt: &'a Parsed, flag: &str) -> Option<&'a [u8]> {
    opt.value(flag).filter(|v| !v.is_empty())
}

fn text(v: Option<&[u8]>) -> Val {
    v.map_or(Val::Null, |v| Val::Str(PStr::bytes(v)))
}

fn list(l: Vec<PStr>) -> Val {
    Val::Arr(l.into_iter().map(Val::Str).collect())
}

type Reply = Vec<(&'static str, Val)>;

fn ask(rc: &mut RunCtx, opt: &Parsed, now: i64) -> Reply {
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let dir = rc.sid_dir();
    let setting = rc.settings.value("restart_on_update").clone();
    let word = rc.settings.bytes("restart_on_update");
    let bg = opt.value("route") == Some(b"bg");
    let a = Ask {
        sid: &sid,
        sid_dir: dir.as_deref(),
        setting: &word,
        bg,
        launch: given(opt, "launch"),
        job_dir: given(opt, "job-dir"),
        from: opt.value("from"),
        to: opt.value("to"),
        model: opt.value("model").unwrap_or(b""),
        seen_mode: opt.value("seen-mode"),
        seen_at: opt.value("seen-at"),
        turn_at: opt.value("turn-at"),
        now,
    };
    let g = gate(&a, || rc.claude().clone());
    vec![
        ("ok", Val::Bool(g.why.is_none())),
        ("why", jsonc::opt_str(g.why.as_deref())),
        ("setting", setting),
        ("route", jsonc::s(if bg { "bg" } else { "fg" })),
        ("mode", jsonc::opt_str(g.mode)),
        ("effort", jsonc::opt_str(g.effort)),
        ("job_short", text(g.job_short.as_deref())),
        ("token", text(g.token.as_deref())),
        ("types", list(g.types)),
        ("items", list(g.items)),
        ("launcher", jsonc::opt_str(g.launcher.as_deref())),
    ]
}

fn arm(rc: &mut RunCtx, opt: &Parsed, now: i64) -> Result<Reply, Stop> {
    let setting = rc.settings.bytes("restart_on_update");
    let job = given(opt, "job-dir").map(|j| fs::basename(restart::no_slash(j)));
    let a = Arm {
        setting: &setting,
        bg: opt.value("route") == Some(b"bg"),
        nonce: opt.value("nonce"),
        from: opt.value("from"),
        to: opt.value("to"),
        goes_on: opt.value("continue") == Some(b"1"),
        mode: opt.value("mode"),
        effort: opt.value("effort").unwrap_or(b""),
        model: opt.value("model").unwrap_or(b""),
        launch: given(opt, "launch"),
        job_short: job.as_deref(),
        load_id: opt.value("load-id"),
        now,
    };
    let (token, why) = match note::arm(rc, &a)? {
        Ok(token) => (token, None),
        Err(why) => (None, Some(why)),
    };
    Ok(vec![
        ("ok", Val::Bool(why.is_none())),
        ("why", jsonc::opt_str(why.as_deref())),
        ("token", text(token.as_deref())),
    ])
}

fn set(rc: &mut RunCtx, opt: &Parsed, now: i64) -> Result<Reply, Stop> {
    let setting = rc.settings.bytes("restart_on_update");
    let a = Set {
        setting: &setting,
        nonce: opt.value("nonce"),
        state: opt.value("state").unwrap_or(b""),
        exiting_at: opt.value("exiting-at").and_then(restart::ms),
        launch: given(opt, "launch"),
        now,
    };
    let m = note::set_state(rc, &a)?;
    Ok(vec![
        ("ok", Val::Bool(m.why.is_none())),
        ("l", jsonc::s(m.l)),
        ("c", jsonc::s(m.c)),
        ("why", jsonc::opt_str(m.why)),
    ])
}
