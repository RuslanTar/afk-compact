//! watch: the watcher. Here so far: what a session's end reaches (part B's `reconcile`, and the
//! SessionEnd hook); the sweep, the rules of a Stop, the delivery and the reports are slice C's.
//!
//! **Refusal rule for the port (H-1).** The rule is
//! tests/contract/cli.json PF-14 rules 1-5 (perl_has c341efa1, release-0.1.1c's merge of
//! v011-roots-guard) with tests/vectors/roots_guard.jsonl; this text does not restate it. Do not
//! copy the pre-c341efa1 no-op guard (refused() read a `{refused}` key roots::check never
//! returns). Native-only: Perl's `roots: check-unavailable` (a roots.pm it cannot load) has no
//! native case, since the check is compiled in.
//!
//! Until PF-14 states them (a spec-lane edit is pending; drop this paragraph when it lands), two
//! points of Perl's _root_refusal (watch/ctx.pm) that rule 1 leaves loose: its second log_dir
//! check is ctx init's watch dir (the folder core passed, else the log_dir setting, else
//! `<root>/.watch`), and a path with no util::clean_path form is skipped.

use crate::corelib::rc::{self, Init, RunCtx};
use crate::corelib::{reconcile, resume_waits, rollup, scope, transcript_rows, watchcall};
use crate::jsonc::{self, PStr, Val};
use crate::testkit::{Builtin, Ctx, Tv};

pub mod alerts;
pub mod cache;
pub mod cache_save;
pub mod compactions;
pub mod ctx;
pub mod deliver;
pub mod evaluate;
pub mod event_rules;
pub mod files;
pub mod heading;
pub mod hook;
pub mod hooks;
pub mod hturn;
pub mod io;
pub mod ledger_shape;
pub mod prune;
pub mod rows;
pub mod rules;
pub mod session_rules;
pub mod shape;
pub mod spec;
pub mod spec_lists;
pub mod status;
pub mod stop;
pub mod supersede;
pub mod sweep;
pub mod task_dirs;
pub mod testcall;
pub mod thresholds;
pub mod transcript_scan;
pub mod values;
pub mod window;

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[
        Builtin {
            name: "watch_end",
            run: t_watch_end,
        },
        Builtin {
            name: "rollup",
            run: t_rollup,
        },
        Builtin {
            name: "w_fs_2",
            run: cache_save::t_w_fs_2,
        },
        Builtin {
            name: "watch_call",
            run: testcall::run,
        },
        Builtin {
            name: "watch_step",
            run: testcall::step,
        },
        Builtin {
            name: "reconcile_run",
            run: t_reconcile_run,
        },
        Builtin {
            name: "reconcile_call",
            run: t_reconcile_call,
        },
    ]
}

fn start(line: &Tv) -> Result<RunCtx, String> {
    let text = |k: &str| line.get(k).and_then(Tv::as_str);
    let init = Init {
        sub: "reconcile",
        sid: text("sid").map(|s| s.as_bytes().to_vec()),
        flags: vec![("handoff_root", jsonc::s(text("root").ok_or("root")?))],
        ..Init::default()
    };
    RunCtx::start(init).map_err(|_| "a call for Perl".to_string())
}

/// `rollup` (native/tests/watch_end.rs): rollup.rs, scope.rs, resume_waits.rs and transcript_rows.rs, one
/// call a line: `{"sid", "root", "fn", "args": [text or null, ..]}` -> what it gives, as a JSON text.
fn t_rollup(_: &Ctx, line: &Tv) -> Result<Tv, String> {
    let mut rc = start(line)?;
    let dir = rc.sid_dir().ok_or("no folder")?;
    let args = line.get("args").and_then(Tv::as_arr).unwrap_or(&[]);
    let arg = |i: usize| args.get(i).and_then(Tv::as_str).map(str::as_bytes);
    let json = |i: usize| arg(i).and_then(|a| jsonc::decode(a).ok());
    let native = match arg(1) {
        Some(b"notice") => Some("notice"),
        Some(b"return") => Some("return"),
        _ => None,
    };
    let flag = |b: bool| Val::Num(jsonc::Num::Iv(i64::from(b)));
    let v = match line.get("fn").and_then(Tv::as_str).ok_or("fn")? {
        "write" => flag(rollup::write(
            &mut rc,
            arg(1).map_or(Val::Null, io::bstr),
            rollup::FIELDS
                .iter()
                .filter_map(|k| Some((*k, json(0)?.get(k)?.clone())))
                .collect(),
        )),
        "resume_state" => {
            let scope = std::str::from_utf8(arg(1).unwrap_or(b"")).unwrap_or("");
            rollup::resume_state(&dir, arg(0), scope, arg(2).unwrap_or(b""))
        }
        "idle_facts" => {
            let i = rollup::idle_facts(json(0).as_ref(), native);
            let source = jsonc::s(i.source);
            Val::Arr(vec![Val::Bool(i.idle), source, i.gap_s, flag(i.mismatch)])
        }
        "acuity_floor" => jsonc::s(&rollup::acuity_floor(&dir, arg(0))),
        "stream_rows" => Val::Arr(rollup::stream_rows(
            rc.stream_path(b"mod").as_deref(),
            &["compacted", "x.y"],
        )),
        "count" => {
            let owner = crate::lock::Owner {
                sid: dir.clone(),
                actor: b"main".to_vec(),
            };
            let was = scope::stored_count(&dir);
            scope::set_count(&mut rc, &dir, 7, &owner);
            let both = [was, scope::stored_count(&dir)];
            Val::Arr(both.map(|n| Val::Num(jsonc::nv_add_zero(n))).into())
        }
        "waits" => flag(resume_waits::waits(&dir, arg(0).unwrap_or(b""))),
        "boundary" => transcript_rows::boundary(arg(0).unwrap_or(b"")).map_or(Val::Null, |b| {
            jsonc::map(vec![
                ("uuid", b.uuid),
                ("epoch", Val::Num(jsonc::nv_add_zero(b.epoch))),
                ("trigger", b.trigger),
                ("pre", b.pre),
                ("post", b.post),
                ("duration_ms", b.duration_ms),
                ("precomputed", flag(b.precomputed)),
                ("version", b.version),
            ])
        }),
        "idle_notice" => {
            let l = arg(0).unwrap_or(b"");
            let p = transcript_rows::IdlePrefixes::load(&rc.ctx);
            jsonc::opt_str(p.notice(l).filter(|_| transcript_rows::may_be_system(l)))
        }
        f => return Err(format!("no function {f}")),
    };
    Ok(Tv::text(&jsonc::encode_bytes(&v)))
}

/// `watch_end` (native/tests/watch_end.rs): watchcall::finished for a session: `{"sid", "root",
/// "transcript"?, "waits": {key: file}, "busy": 0|1, "left_ms"}` -> null. What it does is in the files.
fn t_watch_end(_: &Ctx, line: &Tv) -> Result<Tv, String> {
    let text = |k: &str| line.get(k).and_then(Tv::as_str);
    let mut rc = start(line)?;
    let mut waits = ctx::Waits::default();
    if let Some(w) = line.get("waits") {
        for k in w.keys() {
            let f = w.get(k).and_then(Tv::as_str).ok_or("waits")?;
            waits.files.insert(k.into(), f.into());
        }
    }
    waits.busy = line.get("busy").and_then(Tv::as_i64) == Some(1);
    let transcript = text("transcript").map_or(Val::Null, |t| io::bstr(t.as_bytes()));
    let left = line.get("left_ms").and_then(Tv::as_i64).ok_or("left_ms")?;
    watchcall::finished(&mut rc, waits, transcript, left);
    Ok(Tv::Null)
}

/// `reconcile_run` (native/tests/cmd_reconcile.rs): reconcile::run with a budget: `{"sid", "root",
/// "transcript", "cwd", "budget_ms", "sweep_min_ms", "final": 0|1}` -> its counts and `waits`, as a JSON text.
fn t_reconcile_run(_: &Ctx, line: &Tv) -> Result<Tv, String> {
    let mut rc = start(line)?;
    let text = |k: &str| {
        let t = line.get(k).and_then(Tv::as_str);
        t.map_or(Val::Null, |t| io::bstr(t.as_bytes()))
    };
    let int = |k: &str| line.get(k).and_then(Tv::as_i64);
    let ask = reconcile::Ask {
        transcript: text("transcript"),
        cwd: text("cwd"),
        budget_ms: int("budget_ms").ok_or("budget_ms")?,
        last: int("final") == Some(1),
        cutoff: reconcile::cutoff(&rc),
    };
    let sweep_min = int("sweep_min_ms").ok_or("sweep_min_ms")?;
    let n = reconcile::run_sweeping(&mut rc, &ask, sweep_min);
    let mut kv: Vec<(&str, Val)> = [
        ("late", n.late),
        ("unresolved", n.unresolved),
        ("precompute_not_reused", n.precompute_not_reused),
        ("order_anomaly", n.order_anomaly),
        ("undelivered", n.undelivered),
        ("saved", n.saved),
        ("kept", n.kept),
        ("dropped", n.dropped),
        ("attributed", n.attributed),
        ("waited", n.waited),
    ]
    .map(|(k, n)| (k, rc::number(n)))
    .into();
    if n.busy {
        kv.push(("busy", rc::number(1)));
    }
    if !n.waits.is_empty() {
        let waits = n.waits.iter().map(|(k, f)| (PStr::bytes(k), io::bstr(f)));
        kv.push(("waits", Val::Map(waits.collect())));
    }
    Ok(Tv::text(&jsonc::encode_bytes(&jsonc::map(kv))))
}

/// `reconcile_call` (native/tests/cmd_reconcile.rs): the whole command with a minute for each budget: its
/// words as a list -> its exit code; what it prints comes
/// after all answers.
fn t_reconcile_call(_: &Ctx, line: &Tv) -> Result<Tv, String> {
    let words = line.as_arr().ok_or("no list")?;
    let words: Option<Vec<Vec<u8>>> = words.iter().map(|w| Some(w.as_str()?.into())).collect();
    let code = crate::corelib::cmd::reconcile::with_time(&words.ok_or("no text")?);
    Ok(Tv::Num(code.to_string()))
}
