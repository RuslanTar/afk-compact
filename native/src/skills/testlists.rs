//! `__test corelib`, package D1's skill functions: the Perl side is in tests/skills_rest_ref.pl. A list of
//! texts is the answer of most: every string as text, a number too.

use super::sctx::Sctx;
use super::store::{self, MANIFEST_COLS};
use super::store_lists::{self as lists, Listed};
use super::sutil::{glue, json_decode, str_at};
use super::{core_calls, live, pins, stage, stamps, workfacts};
use crate::corelib::testcall::{Args, list, string};
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::Died;
use crate::testkit::Tv;

/// A text by its bytes alone: a character string's flag is not compared.
fn t(p: &PStr) -> Tv {
    string(&PStr::bytes(&p.b))
}

fn a(s: &str) -> Tv {
    t(&PStr::ascii(s))
}

fn n(i: impl std::fmt::Display) -> Tv {
    a(&i.to_string())
}

fn o(p: Option<&PStr>) -> Tv {
    p.map_or(Tv::Null, t)
}

fn texts(l: &[PStr]) -> Tv {
    list(l, t)
}

fn doc(d: &Listed) -> Tv {
    Tv::Arr(vec![
        t(&d.path),
        n(d.epoch.unwrap_or(0)),
        n(u8::from(d.is_copy)),
        t(&lists::title_of(d)),
        o(d.source.as_ref()),
        o(d.export_root.as_ref()),
        o(d.export_path.as_ref()),
        n(u8::from(lists::is_handoff(d))),
        n(u8::from(lists::imported(d))),
        n(u8::from(lists::is_export(d))),
    ])
}

/// Outer Err: the line is wrong; None: no name of this file; inner Err: the Perl die text.
pub fn call(x: &Args) -> Result<Option<Result<Tv, Died>>, String> {
    let at = |i: usize| Ok::<PStr, String>(util::text(x.at(i)?));
    Ok(Some(Ok(match x.name {
        "json_encode" => t(&stamps::json_encode(
            &json_decode(x.at(0)?).ok_or("no JSON")?,
        )),
        "times" => {
            let e: i64 = x.str(0)?.parse().map_err(|e| format!("{e}"))?;
            Tv::Arr(vec![
                a(&stamps::iso_local(Some(e))),
                a(&stamps::stamp(Some(e))),
                a(&stamps::ymd(Some(e))),
                a(&stamps::stem_time(Some(e))),
            ])
        }
        "copy" => match stamps::copy_file(&at(0)?, &at(1)?, 0o640) {
            Ok(c) => a(match c {
                stamps::Copied::Done => "copied",
                stamps::Copied::Missing => "missing",
                stamps::Copied::Exists => "exists",
            }),
            Err(e) => return Ok(Some(Err(e))),
        },
        "unique" => match stamps::unique_path(&at(0)?, &at(1)?, x.str(2)?) {
            Ok(p) => t(&p),
            Err(e) => return Ok(Some(Err(e))),
        },
        "sha_file" => stamps::sha256_file(&at(0)?).map_or(Tv::Null, |s| a(&s)),
        "facts" => facts(&at(0)?),
        "work_hash" => workfacts::work_hash(&at(0)?).map_or(Tv::Null, |h| a(&h)),
        "commits" => match workfacts::commits_since(&at(0)?, &at(1)?, 200) {
            None => Tv::Null,
            Some(l) => list(&l, |c| {
                let l = [
                    Some(&c.hash),
                    c.short.as_ref(),
                    c.author.as_ref(),
                    c.ctime.as_ref(),
                ];
                list(&l, |f| o(*f))
            }),
        },
        "ancestor" => n(u8::from(workfacts::is_ancestor(&at(0)?, &at(1)?, &at(2)?))),
        "worktrees" => texts(&workfacts::worktrees(&at(0)?)),
        "pid_state" => {
            let rec = x.opt(1).map(util::text);
            a(live::pid_state(x.at(0)?, rec.as_ref()).label())
        }
        "heading" => lists::heading_line(&at(0)?, &at(1)?).map_or(Tv::Null, n),
        "manifest" => {
            let rows = store::read_manifest(&at(0)?).unwrap_or_default();
            assert_eq!(MANIFEST_COLS.len(), 10);
            list(&rows, |r| t(&lists::manifest_line(r)))
        }
        "recipe_command" => t(&core_calls::recipe_command(&at(0)?)),
        "sidecar_tasks" => match core_calls::sidecar_newest(&at(0)?) {
            None => Tv::Null,
            Some((d, p)) => Tv::Arr(vec![
                t(&p),
                list(&core_calls::sidecar_tasks(&d), |k| {
                    Tv::Arr(vec![
                        o(k.id.as_ref()),
                        t(&k.kind),
                        o(k.status.as_ref()),
                        o(k.output.as_ref()),
                    ])
                }),
            ]),
        },
        "exports" | "stage" | "store" | "pin" | "peers" => {
            return Ok(Some(with_ctx(x)));
        }
        _ => return Ok(None),
    })))
}

fn facts(cwd: &PStr) -> Tv {
    let (w, f) = workfacts::facts(cwd);
    let mut l = vec![n(u8::from(w.in_git)), t(&w.repo), o(w.worktree.as_ref())];
    l.push(o(w.common_dir.as_ref()));
    if let Some(f) = f {
        let m = |v: Option<i64>| v.map_or(Tv::Null, n);
        l.extend([
            o(f.branch.as_ref()),
            o(f.head.as_ref()),
            o(f.head_full.as_ref()),
            n(u8::from(f.measured)),
            texts(&f.porcelain),
            n(f.dirty_count),
            m(f.behind),
            m(f.ahead),
            list(&f.in_progress, |s| a(s)),
        ]);
    }
    Tv::Arr(l)
}

/// The end of a command that did not run, as its die text.
fn died(e: super::cli::End) -> Died {
    use super::cli::End;
    Died(match e {
        End::Refused { why, .. } => [b"refused ", &why.b[..]].concat(),
        End::Usage(w) => [b"usage ", &w.b[..]].concat(),
        End::Die(w) => w.b,
        End::Perl => b"perl".to_vec(),
    })
}

/// The functions that need a context: the store root first.
fn with_ctx(x: &Args) -> Result<Tv, Died> {
    let at = |i: usize| x.opt(i).map(util::text);
    let arg = |i: usize| at(i).unwrap_or_else(|| PStr::ascii(""));
    if x.name == "stage" {
        let s = stage::open_stage("publish", at(0).as_ref()).map_err(died)?;
        return Ok(Tv::Arr(vec![
            t(&s.dir),
            t(&stamps::json_encode(&s.settings)),
            t(&s.ctx.root),
            t(&s.ctx.sid),
            list(
                &stage::printed_times(&s.dir, &s.settings)
                    .into_iter()
                    .collect::<Vec<_>>(),
                |p| t(&p.0),
            ),
            list(&stage::evidence_rows(&s.dir), |r| {
                t(&stamps::json_encode(r))
            }),
        ]));
    }
    let root = arg(0);
    let mut c = Sctx::new("inventory", &[("handoff_root", Some(&root))]).map_err(died)?;
    Ok(match x.name {
        "exports" => {
            let mut own = lists::docs_in(&arg(1), false);
            let all = lists::export_docs(&arg(2), &arg(3), &PStr::ascii("lbl"));
            let first = list(&all, doc);
            let rest = lists::dedupe_exports(&mut own, all);
            Tv::Arr(vec![first, list(&rest, doc), list(&own, doc)])
        }
        "store" => {
            let b = arg(1);
            let repos = lists::read_repos(&c);
            Tv::Arr(vec![
                list(&repos, |(r, p)| Tv::Arr(vec![t(r), t(p)])),
                list(&repos, |(_, p)| texts(&lists::read_buckets(&c, p))),
                texts(&lists::twin_buckets(&c, &b)),
                t(&lists::bucket_key(&c, &b)),
                n(u8::from(lists::in_store(&c, &b))),
                list(&lists::docs_in(&b, true), doc),
                list(&lists::drafts_in(&b), |d| {
                    Tv::Arr(vec![
                        t(&d.path),
                        t(&d.stage),
                        o(d.date.as_ref()),
                        o(d.sid.as_ref()),
                        n(d.epoch),
                    ])
                }),
            ])
        }
        "pin" => {
            let sid = arg(1);
            let before = pins::pin_read(&c, &sid);
            let r = pins::pin_update(&mut c, &sid, |mut p| {
                pins::set(&mut p, "x\u{7f}", jsonc::s("a\"\u{1}"));
                p
            });
            let r = r.map_err(died)?;
            let show = |v: &Val| t(&stamps::json_encode(v));
            Tv::Arr(vec![
                before.as_ref().map_or(Tv::Null, show),
                r.as_ref().map_or_else(t, show),
                o(super::sutil::read_text(&pins::pin_path(&c, &sid), None).as_ref()),
            ])
        }
        _ => {
            let (wt, sid) = (at(1), at(2));
            let all = c.records(None);
            Tv::Arr(vec![
                list(&all, |r| {
                    let id = str_at(&r.data, "session_id");
                    let on = n(u8::from(live::record_live(r, &all)));
                    Tv::Arr(vec![o(id.as_ref()), on])
                }),
                list(&live::live_peers(&c, wt.as_ref(), sid.as_ref()), |p| {
                    t(&glue(&[
                        &p.sid8,
                        &" ",
                        &p.pid.to_string(),
                        &" ",
                        &p.session_id,
                    ]))
                }),
            ])
        }
    })
}
