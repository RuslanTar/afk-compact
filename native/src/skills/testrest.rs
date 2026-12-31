//! `__test corelib`, package D1's functions: the Perl side of each name is in
//! native/tests/skills_rest.rs. The answers' forms are src/corelib/testcall.rs's.

use super::core_queue;
use crate::corelib::git::Where;
use crate::corelib::rc::{Init, NeedsPerl, RunCtx};
use crate::corelib::roots::Roots;
use crate::corelib::settings;
use crate::corelib::settings_rules as rules;
use crate::corelib::testcall::{Args, ascii, bytes, flag, list, num, obj, opt, string, val};
use crate::corelib::{handoff_turn, jobrec, lock_view, nonce, repomode, transcript_version, util};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::testkit::Tv;

fn json(a: &Args, i: usize) -> Result<Val, String> {
    jsonc::decode(a.at(i)?).map_err(|e| e.0)
}

fn some(v: Option<Val>) -> Tv {
    v.as_ref().map_or(Tv::Null, val)
}

fn path(v: &[u8]) -> Tv {
    bytes(v)
}

/// Outer Err: the line is wrong; None: no name of this file; inner Err: the Perl die text.
pub fn call(a: &Args) -> Result<Option<Result<Tv, Died>>, String> {
    Ok(Some(Ok(match a.name {
        "nonce_draw" => match nonce::draw(a.opt(0), a.opt(1)) {
            Ok(n) => flag(nonce::valid(n.as_bytes())),
            Err(e) => return Ok(Some(Err(e.into()))),
        },
        "list_dir_max" => {
            let max = a.str(1)?.parse().map_err(|e| format!("{e}"))?;
            list(&util::list_dir_max(a.at(0)?, max), |n| bytes(n))
        }
        "version" => transcript_version::version(a.at(0)?).map_or(Tv::Null, |v| string(&v)),
        "lock_state" => ascii(lock_view::state(a.at(0)?).label()),
        "lock_blocker" => {
            lock_view::blocker(&PStr::bytes(a.at(0)?)).map_or(Tv::Null, |b| string(&b))
        }
        "ht_open" => some(handoff_turn::open_for_begin(a.at(0)?)),
        "ht_record" => some(handoff_turn::record(a.at(0)?, a.at(1)?)),
        "ht_bind" => match handoff_turn::bind_stage(a.at(0)?, a.at(1)?, a.at(2)?) {
            Ok((s, resumed)) => Tv::Arr(vec![path(&s), flag(resumed)]),
            Err(e) => return Ok(Some(Err(e))),
        },
        "ht_mark" => match handoff_turn::mark_published(a.at(0)?, a.at(1)?, a.at(2)?) {
            Ok((made, p)) => Tv::Arr(vec![flag(made), path(&p)]),
            Err(e) => return Ok(Some(Err(e))),
        },
        "ht_lines" => {
            let (d, ht) = (a.at(0)?, a.at(1)?);
            Tv::Arr(vec![
                opt(handoff_turn::stage_of(d, ht).as_deref()),
                opt(handoff_turn::published_of(d, ht).as_deref()),
            ])
        }
        "records_of" => {
            let tasks: Vec<PStr> = (1..a.list.len())
                .filter_map(|i| a.opt(i))
                .map(util::text)
                .collect();
            let r = jobrec::records_of(a.opt(0), &tasks);
            let mut kv: Vec<(String, Tv)> = r
                .iter()
                .map(|(k, v)| (String::from_utf8_lossy(k).into_owned(), val(v)))
                .collect();
            kv.sort_by(|a, b| a.0.cmp(&b.0));
            Tv::Obj(kv)
        }
        "repo_check" => match Roots::host().repo_check(a.opt(0), a.opt(1)) {
            Ok(r) => obj(vec![
                ("ok", flag(true)),
                ("path", path(&r.path)),
                ("ignored", flag(r.ignored)),
            ]),
            Err(why) => obj(vec![("ok", flag(false)), ("reason", ascii(why))]),
        },
        "declaration" => declaration(&repomode::declaration(a.at(0)?)),
        "valid_root" => flag(repomode::valid_root(a.at(0)?)),
        "linked" => flag(repomode::linked_worktree(a.opt(0), a.opt(1))),
        "count_exports" => num(repomode::exports(a.at(0)?)),
        "drift" => flag(repomode::gitignore_drift(a.at(0)?)),
        "gitignore_text" => ascii(&repomode::gitignore_text()),
        "mode" | "decide" | "repo_roots" | "relaunch" | "relaunch_allowed" | "queue_mode"
        | "queue_must_exist" | "add_pending" => return with_rc(a).map(Some),
        _ => return super::testlists::call(a),
    })))
}

fn declaration(d: &repomode::Declaration) -> Tv {
    if !d.present {
        return obj(vec![("present", flag(false))]);
    }
    let mut kv = vec![("present", flag(true)), ("valid", flag(d.valid))];
    kv.extend(d.root.as_deref().map(|r| ("root", path(r))));
    kv.extend(d.why.map(|w| ("why", ascii(w))));
    kv.extend(d.unknown.as_ref().map(|u| ("unknown", list(u, string))));
    obj(kv)
}

fn mode(m: &repomode::Mode) -> Tv {
    let mut kv = vec![
        ("mode", ascii(m.label())),
        ("reason", ascii(m.reason)),
        ("declared", flag(m.declared)),
        ("accepted", flag(m.accepted)),
        ("ignored", flag(m.ignored)),
        ("gitignore_drift", flag(m.gitignore_drift)),
        ("exports", num(m.exports)),
        ("store_inside", flag(m.store_inside)),
        ("stale", list(&m.stale, string)),
    ];
    kv.push(("toplevel", opt(m.toplevel.as_deref())));
    kv.push(("main_checkout", opt(m.main_checkout.as_deref())));
    kv.push(("root_rel", opt(m.root_rel.as_deref())));
    kv.push(("root_path", opt(m.root_path.as_deref())));
    kv.push(("decl", m.decl.as_ref().map_or(Tv::Null, declaration)));
    obj(kv)
}

/// A run context of (plugin root, sid, the function's own arguments, `--`, flags).
fn with_rc(a: &Args) -> Result<Result<Tv, Died>, String> {
    let end = a.list.iter().position(|x| x.as_deref() == Some(&b"--"[..]));
    let end = end.ok_or("no -- among the arguments")?;
    let init = Init {
        sub: "sweep",
        sid: a.opt(1).map(<[u8]>::to_vec),
        flags: settings::flags_from(&a.flags(end + 1)?),
        ..Init::default()
    };
    let mut rc = match RunCtx::init(a.plugin()?, init) {
        Ok(rc) => rc,
        Err(NeedsPerl(l)) => {
            return Ok(Ok(obj(vec![("needs_perl", list(&l, |k| ascii(k)))])));
        }
    };
    let own = |i: usize| a.opt(i + 2).filter(|_| i + 2 < end);
    Ok(Ok(match a.name {
        "mode" => {
            repomode::forget();
            let m = repomode::mode(&mut rc, own(0));
            repomode::mode(&mut rc, own(0));
            Tv::Arr(vec![mode(&m), classic(&rc)])
        }
        // a canned git::where: toplevel, common dir
        "decide" => {
            let w = Where {
                in_git: true,
                toplevel: own(1).map(<[u8]>::to_vec),
                common_dir: own(2).map(<[u8]>::to_vec),
                ..Where::default()
            };
            mode(&repomode::decide(&mut rc, own(0), Some(&w), true))
        }
        "repo_roots" => {
            let r = rules::repo_roots(rc.settings.value("repo_roots"));
            Tv::Arr(vec![
                list(&r.roots, |p| path(p)),
                list(&r.stale, string),
                list(&r.invalid, string),
            ])
        }
        "relaunch" => {
            let r = rules::relaunch(&rc.ctx, &rc.settings);
            Tv::Arr(vec![
                ascii(r.auto.label()),
                list(&r.allow, |e| ascii(&e.at.to_string())),
                ascii(&jsonc::fmt_num(r.quiet_s)),
                list(&r.invalid, |(k, v)| Tv::Arr(vec![ascii(k), text(v)])),
                r.clamped.as_ref().map_or(Tv::Null, text),
            ])
        }
        "relaunch_allowed" => {
            let r = rules::relaunch(&rc.ctx, &rc.settings);
            let cmd = util::text(own(0).unwrap_or(b""));
            flag(rules::relaunch_allowed(&mut rc, &cmd, &r))
        }
        "queue_mode" => {
            let cmd = own(1).map(PStr::bytes);
            string(&core_queue::mode(&rc, own(0), cmd.as_ref()).text())
        }
        "queue_must_exist" => {
            let cmd = PStr::bytes(own(0).unwrap_or(b""));
            flag(core_queue::must_exist(&rc, &cmd))
        }
        "add_pending" => {
            let dir = rc.sid_dir().unwrap_or_default();
            let p = json(a, 2)?;
            let at = |k: &str| p.get(k).cloned().unwrap_or(Val::Null);
            let sha = util::scalar(&at("sha256")).map_or(Vec::new(), |s| s.b);
            let r = jobrec::add_pending(
                &mut rc,
                &dir,
                &sha,
                at("origin_sid"),
                at("task_id"),
                p.get("epoch"),
            );
            if let Err(e) = r {
                return Ok(Err(e));
            }
            opt(fs::read_file(&jobrec::pending_path(&dir), None).as_deref())
        }
        _ => return Err(format!("corelib: unknown fn {}", a.name)),
    }))
}

/// A value as text.
fn text(v: &Val) -> Tv {
    util::scalar(v).map_or(Tv::Null, |p| string(&p))
}

/// The session's rows.
fn classic(rc: &RunCtx) -> Tv {
    let f = rc.stream_path(b"classic");
    opt(f.and_then(|f| fs::read_file(&f, None)).as_deref())
}
