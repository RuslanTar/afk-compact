//! watch/testcall: `__test watch_call`, the watcher's functions called one by one for
//! native/tests/watch_hooks.rs. The Perl side (tests/common/watch_twin.pm) sends what its own function gets.
//!
//! A line's `in` is `{"$b64": ..}` of a JSON object in the watcher's own form: `fn`, and for a function that
//! has one `ctx`, Perl's context after ctx.pm's init. `out` is `{"$b64": ..}` of the answer as the watcher
//! writes JSON; `{"die": class}` where the function dies. [`step`] is `__test watch_step`.

use super::ctx::{By, Ctx};
use super::hook::{self, Compaction};
use super::io::{self, Die, set};
use super::rows::Guard;
use super::shape::{self, Input, Known, Times};
use super::spec::Spec;
use super::thresholds::Constants;
use super::transcript_scan::{self, FileRes, Swept};
use super::{deliver, heading, hooks, hturn, spec_lists, stop};
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::transcript_rows::IdlePrefixes;
use crate::corelib::{push_words, util};
use crate::jsonc::{self, PStr, Val};
use crate::testkit::{self, Tv};
use std::time::{Duration, Instant};

pub fn run(ctx: &testkit::Ctx, line: &Tv) -> Result<Tv, String> {
    let raw = jsonc::decode(&ctx.bytes(line)?).map_err(|e| e.0)?;
    // the payload as the hook has it, with its true and false
    let payload = raw.get("ctx").and_then(|c| c.get("payload")).cloned();
    let mut v = io::plain(raw);
    if let (Some(p), Some(c)) = (payload, io::get_mut(&mut v, "ctx")) {
        set(c, "payload", io::payload(p));
    }
    let out = match call(&v)? {
        Ok(v) => v,
        Err(Die(class)) => jsonc::map(vec![("die", jsonc::s(class))]),
    };
    let text = testkit::b64_encode(&io::encode(&out));
    Ok(Tv::Obj(vec![("$b64".into(), Tv::Str(text))]))
}

/// The run the watcher's functions get beside their context.
fn run_ctx() -> Result<RunCtx, String> {
    let init = Init {
        sub: "hook",
        ..Init::default()
    };
    RunCtx::start(init).map_err(|_| "a call for Perl".into())
}

fn call(v: &Val) -> Result<Result<Val, Die>, String> {
    let none = Val::Null;
    let name = String::from_utf8(io::word_at(v, "fn")).map_err(|e| e.to_string())?;
    let given = v.get("ctx").unwrap_or(&none);
    let spec = Spec::translated(
        given
            .get("spec")
            .or(v.get("spec"))
            .cloned()
            .unwrap_or(Val::Null),
    );
    let text = |k: &str| io::text_at(v, k).unwrap_or_default();
    let list = |k: &str| -> Vec<Vec<u8>> {
        match v.get(k) {
            Some(Val::Arr(l)) => l.iter().map(io::text_of).collect(),
            _ => Vec::new(),
        }
    };
    let row = |ctx: &Ctx, ev: &str, r: Result<hooks::Fields, Die>| {
        r.map(|r| {
            let by = By {
                actor: r.actor.as_deref(),
                writer: None,
            };
            ctx.row(ev, r.fields, by)
        })
    };
    let strs = |l: Vec<Vec<u8>>| Val::Arr(l.iter().map(|s| io::bstr(s)).collect());
    Ok(match &name[..] {
        "pre_compact" => {
            let ctx = Ctx::of_perl(given);
            row(&ctx, "precompact", hooks::pre_compact(&ctx, &spec, given))
        }
        "post_compact" => {
            let ctx = Ctx::of_perl(given);
            let r = hooks::post_compact(&ctx, &spec, given, None);
            row(&ctx, "postcompact", r)
        }
        "sweep" => Ok(sweep(&mut run_ctx()?, &Ctx::of_perl(given), &spec, v)),
        "stop" => Ok(stop(&mut run_ctx()?, &mut Ctx::of_perl(given), &spec, v)),
        "hturn" => {
            let ctx = Ctx::of_perl(given);
            let turns = hturn::Turns::load(&ctx);
            let at = v.get("at").map(io::number);
            let got = turns.opened_after(at);
            Ok(got.map_or(Val::Null, |r| jsonc::s(&r.ht)))
        }
        "metrics" => {
            let times = Times::of(&spec);
            let prev = io::text_at(v, "prev");
            let day = io::text_at(v, "day");
            let m = shape::metrics(&Input {
                body: &text("body"),
                spec: &spec,
                times: &times,
                is_main: util::truthy(v.get("is_main")),
                known: Known {
                    measured: util::truthy(v.get("measured")),
                    stamps: &list("stamps"),
                    printed: &list("printed"),
                    day: day.as_deref(),
                },
                prev: prev.as_deref(),
                prev_src: "copy",
            });
            Ok(jsonc::map(vec![
                ("summary_chars", shape::count(m.summary_chars)),
                ("size_band", jsonc::s(m.size_band)),
                ("section_chars", m.section_chars),
                ("elements", m.elements),
                ("fabricated_check_tokens", shape::count(m.fabricated)),
                ("untimed_check_marks", shape::count(m.untimed)),
                ("ledger", m.ledger),
                ("clutter", m.clutter),
                ("tmp_paths", m.tmp_paths),
                ("arm_fp", jsonc::s(&shape::arm_fp(&text("body")))),
            ]))
        }
        "measured_stamps" => {
            let l = shape::measured_stamps(v.get("block"), &Times::of(&spec));
            Ok(strs(l))
        }
        "norm" => {
            let n = super::ledger_shape::Entries::of(&Times::of(&spec));
            Ok(strs(list("lines").iter().map(|l| n.norm(l)).collect()))
        }
        "copy_text" => Ok(jsonc::map(vec![
            ("text", io::bstr(&hooks::copy_text(&text("text"), &spec))),
            ("pointer", Val::Bool(hooks::is_pointer(&text("text")))),
        ])),
        "foreign" => Ok(Val::Bool(hooks::foreign_header(&text("text"), &spec))),
        "push" => {
            let mut rc = run_ctx()?;
            let mut g = Guard::of_run(&spec, &mut rc, &text("user"));
            let cwd = io::text_at(v, "cwd");
            let to = push_words::plain_pushes(&text("cmd"), cwd.as_deref());
            Ok(jsonc::map(vec![
                ("protected", Val::Bool(g.push_protected(&text("cmd")))),
                ("plain", to.map_or(Val::Null, strs)),
            ]))
        }
        "spec" => Ok(spec_view(&spec, v.get("spec").unwrap_or(&none))),
        other => return Err(format!("no function {other}")),
    })
}

/// `watch_step`: one hook event, or a sweep that is kept, in a whole run context: `{"sid", "root", "event":
/// "PreCompact" | "PostCompact" | "Stop" | "sweep", "payload", "given"}` -> null. What it does is in the files.
pub fn step(ctx: &testkit::Ctx, line: &Tv) -> Result<Tv, String> {
    let v = jsonc::decode(&ctx.bytes(line)?).map_err(|e| e.0)?;
    let text = |k: &str| util::plain_at(&v, k).map(|p| p.b);
    let own = |k: &str| v.get(k).cloned().unwrap_or(Val::Null);
    let init = Init {
        sub: "hook",
        sid: text("sid"),
        flags: vec![("handoff_root", own("root"))],
        ..Init::default()
    };
    let mut rc = RunCtx::start(init).map_err(|_| "a call for Perl")?;
    let event = match text("event").as_deref() {
        Some(b"PreCompact") => Compaction::Pre,
        Some(b"PostCompact") => Compaction::Post,
        Some(b"Stop") => return Ok(whole_stop(&mut rc, &v)),
        _ => {
            let ctx = Ctx::new(&mut rc, own("payload"));
            let spec = Spec::load(&ctx);
            let soft = Instant::now() + Duration::from_secs(600);
            if let Swept::Run(run) = transcript_scan::run(&ctx, &mut rc, &spec, soft) {
                run.finish();
            }
            return Ok(Tv::Null);
        }
    };
    hook::compaction(&mut rc, event, own("payload"), own("given"));
    Ok(Tv::Null)
}

/// watch::on_stop in a whole run context: `given` is `{"waits": {key: file}, "busy", "away", "script", "left"}`.
fn whole_stop(rc: &mut RunCtx, v: &Val) -> Tv {
    let none = Val::Null;
    let given = v.get("given").unwrap_or(&none);
    let mut own = stop::Given {
        left: given.get("left").map(io::number),
        ..stop::Given::default()
    };
    if let Some(Val::Map(kv)) = given.get("waits") {
        let l = kv.iter().map(|(k, f)| (k.b.clone(), io::text_of(f)));
        own.waits.files = l.collect();
    }
    own.waits.busy = util::truthy(given.get("busy"));
    own.reader.away = util::truthy(given.get("away"));
    own.reader.script = util::truthy(given.get("script"));
    let payload = v.get("payload").cloned().unwrap_or(Val::Null);
    stop::on_stop(rc, payload, own).map_or(Tv::Null, |l| {
        Tv::Obj(vec![("$b64".into(), Tv::Str(testkit::b64_encode(&l)))])
    })
}

/// What the small readers of a spec give.
fn spec_view(spec: &Spec, raw: &Val) -> Val {
    let l = |k: &str| Val::Arr(spec_lists::list(raw, k));
    let set =
        |s: std::collections::BTreeSet<Vec<u8>>| Val::Arr(s.iter().map(|w| io::bstr(w)).collect());
    let slugs = spec_lists::list(raw, "sections_main");
    let slugs = slugs
        .iter()
        .map(|h| heading::slug(&PStr::bytes(&io::text_of(h))));
    let ids = |k: &str| {
        let l = spec.classes(k);
        Val::Arr(l.iter().map(|(id, _)| io::bstr(id)).collect())
    };
    let extra = crate::corelib::settings_rules::Extra::default();
    let secret = spec.secret_classes(&extra).into_iter();
    let secret = secret
        .map(|(k, v)| (PStr::bytes(&k), io::bstr(&v)))
        .collect();
    jsonc::map(vec![
        ("main", l("sections_main")),
        ("none", l("none_forms_compaction")),
        ("ids", l("section_ids")),
        ("words", l("status_words")),
        ("ok", set(spec.ok_verdicts())),
        ("healthy", set(spec.healthy_verdicts())),
        ("slugs", Val::Arr(slugs.map(|s| jsonc::s(&s)).collect())),
        ("clutter", ids("clutter_classes")),
        ("outward", ids("outward_classes")),
        ("secret", Val::Map(secret)),
        (
            "alert",
            spec.alert_text("A-01").map_or(Val::Null, |t| io::bstr(&t)),
        ),
    ])
}

/// A run's files and the main state, and none of its offsets kept.
fn sweep(rc: &mut RunCtx, ctx: &Ctx, spec: &Spec, v: &Val) -> Val {
    let guard = Guard::of_run(spec, rc, &ctx.settings.protected_branches);
    let plugin = crate::corelib::ctx::Ctx::load(&ctx.plugin_root);
    let idle = IdlePrefixes::load(&plugin);
    let soft = Instant::now() + Duration::from_secs(600);
    let budget = v.get("bytes").map_or(0.0, io::number) as u64;
    match transcript_scan::run_with(ctx, guard, idle, spec, soft, budget) {
        Swept::None => jsonc::s("none"),
        Swept::Busy => jsonc::s("busy"),
        Swept::Run(run) => jsonc::map(vec![
            ("files", Val::Arr(run.files.iter().map(file_view).collect())),
            ("state", run.state.clone()),
        ]),
    }
}

/// watch.pm `on_stop` from the sweep on, kept: `{"ctx", "left"?, "system_message"?}` -> the line, or null.
fn stop(rc: &mut RunCtx, ctx: &mut Ctx, spec: &Spec, v: &Val) -> Val {
    let given = v.get("ctx").unwrap_or(&Val::Null);
    let start = Instant::now();
    if let Some(Val::Map(kv)) = given.get("copy_waits") {
        let own = kv.iter().map(|(k, f)| (k.b.clone(), io::text_of(f)));
        ctx.waits.files = own.collect();
    }
    ctx.waits.busy = util::truthy(given.get("reconcile_busy"));
    let mode = if util::truthy(v.get("system_message")) {
        deliver::Mode::SystemMessage
    } else {
        deliver::Mode::StatusOnly
    };
    let extra = crate::corelib::settings_rules::Extra::default();
    let own = stop::Own {
        clamp: Constants::of_clamp(spec.get("clamp")),
        secrets: spec.secret_classes(&extra),
        reader: deliver::Reader {
            away: util::truthy(given.get("away")),
            script: util::truthy(given.get("script")),
            mode,
        },
    };
    let clock = stop::Clock::new(start, v.get("left").map(io::number));
    let _ = ctx.note_watcher_value();
    let guard = Guard::of_run(spec, rc, &ctx.settings.protected_branches);
    let idle = IdlePrefixes::load(&crate::corelib::ctx::Ctx::load(&ctx.plugin_root));
    let budget = v.get("bytes").map_or(0.0, io::number) as u64;
    let swept = transcript_scan::run_with(ctx, guard, idle, spec, clock.soft, budget);
    let out = stop::after_sweep(ctx, spec, &own, swept, clock);
    out.map_or(Val::Null, |l| io::bstr(&l))
}

fn file_view(f: &FileRes) -> Val {
    // a boundary event holds its boundary
    let mut events = f.events.clone();
    for e in &mut events {
        if io::word_at(e, "k") == b"boundary" {
            let at = e.get("b").map_or(0.0, io::number) as usize;
            set(e, "b", f.boundaries[at].clone());
        }
    }
    let list = |l: &[Val]| Val::Arr(l.to_vec());
    let rows = f.rows();
    jsonc::map(vec![
        ("file", io::bstr(&f.file)),
        ("actor", io::bstr(&f.actor)),
        ("events", Val::Arr(events)),
        ("boundaries", list(&f.boundaries)),
        ("after_gap", list(&f.after_gap)),
        ("unreadable", Val::Bool(f.unreadable)),
        ("bytes", shape::count(f.bytes() as usize)),
        ("rows", list(&rows)),
    ])
}
