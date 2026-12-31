//! `trial-measure --sid S --cwd DIR [--cc-version V] [--budget-ms N]` (plugin/helper/cmd/trial-measure.pl,
//! whose header has the answers): one JSON line, the local shadow trial's state for this session and the
//! texts its two forks need. Nothing of the trial is written.

use crate::args::{self, Stop};
use crate::corelib::gsd::Hash;
use crate::corelib::measure::here;
use crate::corelib::trial_config::{self as trial, Trial};
use crate::corelib::trial_facts::{facts, place};
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::timefmt;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

/// `^\d{1,6}$`, else the default.
fn budget(v: Option<&[u8]>) -> i64 {
    let v = v.filter(|v| (1..=6).contains(&v.len()) && v.iter().all(u8::is_ascii_digit));
    v.map_or(2500, |v| {
        v.iter().fold(0, |n, c| n * 10 + i64::from(c - b'0'))
    })
}

fn say(kv: Vec<(&str, Val)>) -> Result<i32, Stop> {
    args::out(&jsonc::encode(&jsonc::map(kv)));
    Ok(0)
}

/// On, but not for this session.
fn skip(what: &str, why: &str) -> Result<i32, Stop> {
    say(vec![
        ("state", jsonc::s("on")),
        ("skip", jsonc::s(what)),
        ("why", jsonc::s(why)),
    ])
}

fn run(argv: &[OsString]) -> i32 {
    args::main(|| {
        let argv = args::bytes_of(argv);
        let opt = super::parse("trial-measure", None, &argv)?;
        let mut rc = args::init_sid("trial-measure", &opt, None)?;
        let sid = rc.sid().unwrap_or(b"").to_vec();
        let cwd = opt.value("cwd").map(<[u8]>::to_vec).or_else(here);
        let cwd = cwd.unwrap_or_default();
        let cfg = match trial::load(&rc.ctx) {
            Trial::On(cfg) => cfg,
            other => {
                let (state, why) = other.told();
                let why = why.map_or(Val::Null, Val::Str);
                return say(vec![("state", jsonc::s(state)), ("why", why)]);
            }
        };
        if let Some(why) = trial::owner_skip(&rc, &cfg) {
            return skip("not-owner-config", why);
        }
        let Some(ver) = opt.value("cc-version") else {
            return skip("cc-version", "unknown");
        };
        let listed = |v: &PStr| util::eq(v, &PStr::bytes(ver));
        if !cfg.cc_versions.iter().any(listed) {
            return skip("cc-version", "unlisted");
        }
        let pl = place(&cwd, budget(opt.value("budget-ms")));
        if trial::skipped_repo(&cfg, &pl.repo, &pl.name) {
            return skip("repo-skipped", "skip_repos");
        }
        let mut facts = facts(&mut rc, &sid, &cwd, &cfg, &pl);
        let queue = util::plain(rc.settings.value("queue_cmd"));
        let old = trial::old_skill(&rc.ctx, &cfg, queue.as_ref());
        let native = trial::native(&rc.ctx, &cfg, ver, &sid);
        let measured = timefmt::iso(timefmt::now(), false);
        Hash::set(&mut facts, "measured_at", jsonc::s(&measured));
        say(vec![
            ("state", jsonc::s("on")),
            ("skip", Val::Null),
            ("m3", Val::Bool(cfg.m3)),
            ("native_tail", Val::Bool(cfg.native_tail)),
            ("facts", facts),
            ("old", old),
            ("native", native),
        ])
    })
}
