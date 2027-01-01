//! `__test corelib`, package D1's skill functions: the Perl side is in tests/skills_rest_ref.pl. A list of
//! texts is the answer of most: every string as text, a number too.

use super::perl::{S, s};
use super::sctx::Sctx;
use super::store::{self, MANIFEST_COLS};
use super::store_lists::{self as lists, Listed};
use super::sutil::{glue, json_decode, str_at};
use super::{core_calls, gitfacts, live, pins, stage, stamps, workfacts};
use crate::corelib::evidence::Caps;
use crate::corelib::ledgermerge;
use crate::corelib::queue::Lane;
use crate::corelib::rc::RunCtx;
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
            a(live::pid_state(x.at(0)?, rec.as_ref(), true).label())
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
        "check_ignore" => {
            match gitfacts::check_ignore(x.opt(0).map(util::text).as_ref(), &at(1)?) {
                None => Tv::Null,
                Some(on) => n(u8::from(on)),
            }
        }
        "gsd_line" => o(core_calls::gsd_state(&at(0)?).as_ref()),
        "wait" => return Ok(Some(played(x))),
        "wrap" => return Ok(Some(wrapped(x))),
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

fn hits(l: &[super::core::Hit]) -> Tv {
    list(l, |h| Tv::Arr(vec![t(&h.rule), a(&h.class)]))
}

/// The ledger of a draft against its base: what merge, verify and restore say, then the other readers. `l`:
/// the base, the draft, the written text (none: merge's), a summary copy, a word that may not be written.
fn ledger(rc: &RunCtx, l: &[Option<PStr>; 5]) -> Tv {
    let [base, draft, last, copy, bad] = l.clone().map(|x| x.map(S));
    let (draft, copy) = (draft.unwrap_or_default(), copy.unwrap_or_default());
    let o = core_calls::ledger_opts(rc);
    let bad = |t: &S| bad.as_ref().is_some_and(|b| !b.is_empty() && t.has(b));
    let file = s("prev.md");
    let w = ledgermerge::With {
        o: &o,
        bad: &bad,
        file: &file,
        at: 7,
    };
    let m = ledgermerge::merge(base.as_ref(), &draft, &w);
    let last = last.unwrap_or_else(|| m.text.clone());
    let lost = ledgermerge::verify(base.as_ref(), &last, &m, &w);
    let back = ledgermerge::restore(&last, &lost, &w);
    let empty = S::default();
    let was = base.as_ref().unwrap_or(&empty);
    let d = core_calls::ledger_check(rc, was, &draft);
    let words = |l: &[String]| list(l, |x| a(x));
    let pairs = |l: &[(String, usize)]| list(l, |(i, n)| a(&format!("{i} {n}")));
    Tv::Arr(vec![
        t(&m.text.0),
        words(&m.carried),
        words(&m.words),
        words(&m.retired),
        words(&m.dropped),
        words(&m.dropped_used),
        words(&m.state),
        list(&m.withheld, |h| a(&format!("{} {}", h.name, h.n))),
        list(&m.renumbered, |(x, y)| a(&format!("{x} {y}"))),
        pairs(&m.changed),
        list(&m.unnumbered, |n| a(&n.to_string())),
        list(&lost, |x| {
            let head = format!("{} {} {}", x.name, x.n, u8::from(x.appr));
            Tv::Arr(vec![a(&head), o_s(x.sec.as_ref()), t(&x.text.0)])
        }),
        t(&back.0),
        pairs(&d.reused),
        pairs(&d.changed),
        words(&ledgermerge::ids(&draft, &o)),
        words(&core_calls::ledger_ended(rc, &draft)),
        words(&ledgermerge::in_copy(&copy, was, &draft, &o)),
        t(&ledgermerge::unfold(&m.text, |f, n| {
            (*f == "prev.md").then(|| was.lines().get(n.wrapping_sub(8)).cloned())?
        })
        .0
        .upgraded()),
    ])
}

fn o_s(p: Option<&S>) -> Tv {
    o(p.map(|p| &p.0))
}

/// The wrappers of core.pm that need a context: the store root, the wrapper, its arguments, `--`,
/// settings flags.
fn wrapped(x: &Args) -> Result<Tv, Died> {
    let n_args = x.list.len();
    let all: Vec<Option<PStr>> = (0..n_args).map(|i| x.opt(i).map(util::text)).collect();
    let cut = all
        .iter()
        .position(|p| p.as_ref().is_some_and(|p| p.b == b"--"));
    let (own, flags) = all.split_at(cut.unwrap_or(n_args));
    let arg = |i: usize| own.get(i + 2).cloned().flatten();
    let at = |i: usize| arg(i).unwrap_or_else(|| PStr::ascii(""));
    let mut f = vec![("handoff_root", own[0].as_ref())];
    for p in flags.get(1..).unwrap_or_default().chunks(2) {
        let known = ["ticket_pattern", "log_dir", "queue_cmd", "driver_skills"];
        let k = p[0]
            .as_ref()
            .and_then(|k| known.iter().find(|n| util::is(k, n)));
        f.push((*k.expect("a flag of the list"), p[1].as_ref()));
    }
    let mut c = Sctx::new("inventory", &f).map_err(died)?;
    let sid = at(0);
    let name = own[1]
        .as_ref()
        .map(|p| String::from_utf8_lossy(&p.b).into_owned());
    Ok(match name.as_deref().unwrap_or("") {
        "gate" => {
            let g = core_calls::classify_file_hits(&mut c.rc, &at(0)).map_err(died)?;
            let raw = g.raw.map(|r| PStr::bytes(&r));
            Tv::Arr(vec![a(g.verdict), hits(&g.hits), o(raw.as_ref())])
        }
        "denied" => n(u8::from(
            core_calls::denied_path(&mut c.rc, &at(0)).map_err(died)?,
        )),
        "redact" => {
            let (s, l) = core_calls::secrets_redact(&mut c.rc, &at(0)).map_err(died)?;
            Tv::Arr(vec![t(&s), hits(&l)])
        }
        "evidence" => {
            let mut used = 5;
            let caps = Caps {
                file_max: 200,
                total_max: Some(260.0),
                ..Caps::default()
            };
            let mut l = Vec::new();
            for i in 1.. {
                let Some(src) = arg(i) else { break };
                let index = glue(&[&at(0), &".tsv"]);
                let r = &mut c.rc;
                let e = core_calls::evidence_copy(r, &src, &at(0), &mut used, caps, Some(&index));
                let e = e.map_err(died)?;
                l.push(Tv::Arr(vec![
                    a(e.status.label()),
                    t(&e.origin),
                    o(e.copy.as_ref()),
                    n(e.bytes),
                    a(&e.sha256),
                    e.mtime.as_ref().map_or(Tv::Null, |m| a(m)),
                    a(e.scan),
                    texts(&e.rules),
                    n(used),
                ]));
            }
            Tv::Arr(l)
        }
        "ended" => n(u8::from(core_calls::session_ended(&c.rc, &sid))),
        "bucket" => {
            let b = core_calls::bucket_resolve(&mut c.rc, &sid, &at(1), arg(2).as_ref());
            let b = b.map_err(died)?;
            Tv::Arr(vec![
                t(&b.path),
                t(&b.rel),
                a(b.source.label()),
                t(&util::text(&b.repo)),
            ])
        }
        "ticket" => {
            let id = core_calls::ticket(&mut c.rc, arg(0).as_ref()).map_err(died)?;
            o(id.as_ref())
        }
        "gsd" => {
            c.set_sid(&sid);
            match core_calls::gsd(&c.rc, &sid, arg(1).as_ref(), arg(2).as_ref()) {
                None => Tv::Null,
                Some(s) => Tv::Arr(vec![
                    a(s.status),
                    texts(&s.lines),
                    o(s.line.as_ref()),
                    o(s.driver.as_ref()),
                    s.mode.map_or(Tv::Null, a),
                    o(s.state.as_ref()),
                    o(s.workstream.as_ref()),
                    o(s.reenter.as_ref()),
                ]),
            }
        }
        "queue" => {
            c.set_sid(&sid);
            let l = core_calls::queue_lane(&mut c.rc, &sid, arg(1).as_ref(), 5000);
            let mode = core_calls::queue_mode(&l).text();
            let named = l.named();
            let st = match &l {
                Lane::Off => "off",
                Lane::Timeout => "timeout",
                Lane::Unknown { .. } => "unknown",
                Lane::Ok(_) => "ok",
            };
            Tv::Arr(vec![
                a(st),
                t(&mode),
                o(named.map(|n| &n.lane)),
                named.map_or(Tv::Null, |n| texts(&n.ids)),
                o(named.and_then(|n| n.queued_line.as_ref())),
            ])
        }
        "call" => {
            let cmd: Vec<_> = (0..).map_while(arg).map(|p| util::os_word(&p.b)).collect();
            let r = core_calls::queue_call(&cmd, 5000);
            Tv::Arr(vec![n(r.rc), t(&r.out), n(u8::from(r.timed_out))])
        }
        "ledger" => ledger(&c.rc, &[arg(0), arg(1), arg(2), arg(3), arg(4)]),
        "integrity" => {
            let mut l = Vec::new();
            for on in [false, true] {
                let Some(d) = store::read_doc(&at(0)) else {
                    return Ok(Tv::Null);
                };
                let r = lists::integrity(&c, &d, on);
                let word = |s: &Option<String>| s.as_ref().map_or(Tv::Null, |s| a(s));
                l.push(Tv::Arr(vec![
                    a(r.integrity),
                    n(u8::from(r.marker)),
                    n(u8::from(r.sentinel)),
                    word(&r.scope),
                    word(&r.nonce),
                    word(&r.verdict),
                    r.former.map_or(Tv::Null, a),
                    n(u8::from(r.cut)),
                    o(r.transcript.as_ref()),
                ]));
            }
            Tv::Arr(l)
        }
        w => return Err(Died(format!("no wrapper {w}").into_bytes())),
    })
}

/// A clock that stands still between sleeps; each sleep does the next thing to a file.
struct Play {
    at: f64,
    events: std::vec::IntoIter<String>,
}

impl super::wait_scan::Clock for Play {
    fn now(&mut self) -> f64 {
        self.at
    }

    fn sleep(&mut self, s: f64) {
        use std::io::Write;
        self.at += s;
        let Some(e) = self.events.next() else { return };
        let mut w = e.splitn(3, ' ');
        let mut word = || w.next().unwrap_or("").to_string();
        let (op, path, text) = (word(), word(), word().replace("\\n", "\n"));
        match op.as_str() {
            "add" => {
                let f = std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(path);
                f.unwrap().write_all(text.as_bytes()).unwrap();
            }
            "over" => {
                let f = std::fs::OpenOptions::new()
                    .write(true)
                    .truncate(true)
                    .open(path);
                f.unwrap().write_all(text.as_bytes()).unwrap();
            }
            "new" => {
                std::fs::write("aside", text).unwrap();
                std::fs::rename("aside", path).unwrap();
            }
            // the old file stays: a new one of that name cannot get its inode number
            "away" => std::fs::rename(path, "away").unwrap(),
            "del" => std::fs::remove_file(path).unwrap(),
            "dir" => std::fs::create_dir(path).unwrap(),
            _ => {}
        }
    }
}

/// `wait` over a play: the plugin's root, the events (a line each), then the words of the call. The exit
/// code or the end, what was said, and the clock.
fn played(x: &Args) -> Result<Tv, Died> {
    let ctx = crate::corelib::ctx::Ctx::load(x.opt(0).unwrap_or(b""));
    let events = String::from_utf8_lossy(x.opt(1).unwrap_or(b"")).into_owned();
    let events: Vec<String> = events.split('\n').map(String::from).collect();
    let mut clock = Play {
        at: 100.0,
        events: events.into_iter(),
    };
    let words = (2..x.list.len()).filter_map(|i| x.opt(i));
    let words: Vec<_> = words.map(util::os_word).collect();
    let mut out = super::cli::Cli::default();
    let r = super::wait::body(&mut out, &ctx, &words, &mut clock);
    let code = match r {
        Ok(code) => n(code),
        Err(e) => t(&PStr::bytes(&died(e).0)),
    };
    let said = PStr::bytes(&out.text(&[]));
    Ok(Tv::Arr(vec![code, t(&said), n(clock.at * 100.0)]))
}
