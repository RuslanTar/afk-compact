//! `__test approvals`: this folder's readers one by one, for the comparison with Perl
//! (native/tests/approvals.rs holds the Perl side). A line's `in` is `{"op", "args": [text...]}`; `sid` and
//! `cwd` name the run where the op needs one.
//!
//! - `english`, `sentences`, `stem`, `plain`: a text;
//! - `risky`, `words`: git's command reader over a text (`words` with a second argument: a real command);
//! - `names`, `classes` (action, targets), `asking` (text, how);
//! - `deny` (tool, text): the token text, the runner text and the keys of a refused call;
//! - `lines` (copy, transcript or ''): what `measure --copy` prints, and whether a row was written;
//! - `patterns`: every pattern made since the last such line, with its letters;
//! - `texts`: the texts the next lines match; `spans` (letters, pattern): each of them that matches, by its
//!   place, with the spans of every match.

use super::words::{asking, english, sentences};
use super::{Ap, Entry, checked_lines};
use crate::corelib::git_words;
use crate::corelib::rc::{Init, RunCtx};
use crate::jsonc::PStr;
use crate::skills::perl::{Re, S, take_failure, take_used};
use crate::skills::quotes::stem;
use crate::testkit::{Builtin, Ctx, Tv};
use std::cell::RefCell;
use std::collections::HashMap;

pub const BUILTIN: Builtin = Builtin {
    name: "approvals",
    run: call,
};

thread_local!(static TEXTS: RefCell<Vec<S>> = RefCell::default());

fn tv(x: &S) -> Tv {
    Tv::text(&x.0.b)
}

fn list<'a>(l: impl IntoIterator<Item = &'a S>) -> Tv {
    Tv::Arr(l.into_iter().map(tv).collect())
}

fn opt(x: Option<&S>) -> Tv {
    x.map_or(Tv::Null, tv)
}

fn obj(l: Vec<(&str, Tv)>) -> Tv {
    Tv::Obj(l.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn call(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let op = input.get("op").and_then(Tv::as_str).ok_or("no op")?;
    let args = input.get("args").and_then(Tv::as_arr).unwrap_or(&[]);
    let bytes: Vec<Vec<u8>> = args
        .iter()
        .map(|a| ctx.bytes(a))
        .collect::<Result<_, _>>()?;
    let at = |i: usize| S::text(bytes.get(i).map_or(&b""[..], |b| b));
    take_failure();
    let out = match op {
        "english" => tv(&english(&at(0))),
        "stem" => tv(&stem(&at(0))),
        "plain" => tv(&super::acts::plain_words(&at(0))),
        "sentences" => {
            let one = |(n, t): &(Option<i64>, S)| Tv::Arr(vec![n.map_or(Tv::Null, Tv::num), tv(t)]);
            Tv::Arr(sentences(&at(0)).iter().map(one).collect())
        }
        "risky" => git_words::risky(&at(0)).map_or(Tv::Null, |r| Tv::Str(r.into())),
        "words" => tv(&git_words::shown(&at(0), !at(1).is_empty())),
        "texts" => {
            let l = (0..bytes.len()).map(at).collect();
            TEXTS.set(l);
            Tv::Null
        }
        "spans" => {
            let letters = String::from_utf8_lossy(&bytes[0]).into_owned();
            let re = Re::new(at(1), &letters);
            let one = |(i, t): (usize, &S)| {
                let l = re.all(t);
                let l: Vec<Tv> = l.iter().map(crate::rx::groups_tv).collect();
                (!l.is_empty()).then(|| Tv::Arr(vec![Tv::num(i), Tv::Arr(l)]))
            };
            TEXTS.with_borrow(|l| Tv::Arr(l.iter().enumerate().filter_map(one).collect()))
        }
        "patterns" => {
            let one = |(p, f): &(S, &'static str)| {
                Tv::Arr(vec![tv(p), Tv::Bool(p.0.utf8), Tv::Str((*f).into())])
            };
            Tv::Arr(take_used().iter().map(one).collect())
        }
        _ => run(op, input, &bytes, &at)?,
    };
    match take_failure() {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

fn run(op: &str, input: &Tv, bytes: &[Vec<u8>], at: &dyn Fn(usize) -> S) -> Result<Tv, String> {
    let given = |k: &str| input.get(k).and_then(Tv::as_str).unwrap_or("").as_bytes();
    let start = || {
        let init = Init {
            sub: "measure",
            sid: Some(given("sid").to_vec()),
            ..Init::default()
        };
        RunCtx::start(init).map_err(|_| "no run context".to_string())
    };
    if op == "lines" {
        let mut rc = start()?;
        let t = bytes.get(1).filter(|t| !t.is_empty());
        let l = checked_lines(&mut rc, &bytes[0], t.map(|t| &t[..]), Some(given("cwd")));
        return Ok(Tv::Arr(l.iter().map(|x: &PStr| Tv::text(&x.b)).collect()));
    }
    // one run for all lines that name the same session and folder: this process ends with them
    thread_local!(static RUNS: RefCell<HashMap<Vec<u8>, &'static Ap<'static>>> = RefCell::default());
    let key = [given("sid"), b"\0", given("cwd")].concat();
    let kept = RUNS.with_borrow(|r| r.get(&key).copied());
    let ap = match kept {
        Some(ap) => ap,
        None => {
            let rc: &'static mut RunCtx = Box::leak(Box::new(start()?));
            let ap: &'static Ap = Box::leak(Box::new(Ap::new(rc, given("cwd"))));
            RUNS.with_borrow_mut(|r| r.insert(key, ap));
            ap
        }
    };
    Ok(match op {
        "names" => {
            let n = ap.names(&at(0));
            obj(vec![
                ("branch", list(&n.branch)),
                ("mr", Tv::Arr(n.mr.iter().map(Tv::num).collect())),
                ("remote", list(&n.remote)),
                ("repo", list(&n.repo)),
            ])
        }
        "classes" => {
            let l = at(1).split(r",\s+", "");
            let e = Entry {
                action: at(0),
                targets: l.into_iter().filter(|x| x.m(r"\S", "")).collect(),
                targets_text: at(1),
                ..Entry::default()
            };
            let c = ap.classes(&e);
            let ord = c.ord.as_ref().map_or(Tv::Null, |o| {
                let acts = o.acts.iter().map(|a| Tv::Str((*a).into())).collect();
                obj(vec![
                    ("acts", Tv::Arr(acts)),
                    ("bare", list(&o.bare)),
                    ("ids", Tv::Arr(o.ids.iter().map(Tv::num).collect())),
                    ("remote", tv(&o.remote)),
                    ("src", list(&o.src)),
                    ("tag", list(&o.tag)),
                    ("to", list(&o.to)),
                ])
            });
            obj(vec![
                ("gate", opt(c.gate.as_ref())),
                ("loose", Tv::Bool(c.loose)),
                ("mine", list(&c.mine)),
                ("ord", ord),
                ("outward", list(&c.outward)),
                ("plain", Tv::Bool(c.plain)),
                ("prod", c.prod.map_or(Tv::Null, |p| Tv::Str(p.into()))),
                ("to", c.to.as_ref().map_or(Tv::Null, list)),
                ("verbs", list(&ap.verbs_of(&e))),
            ])
        }
        "asking" => {
            let how = if at(1) == "item" { "item" } else { "" };
            asking(&at(0), how).map_or(Tv::Null, |a| {
                Tv::Arr(vec![tv(&a.text), Tv::Bool(a.noun), tv(&a.raw)])
            })
        }
        "deny" => {
            let (a, b) = ap.deny_bash(&at(1));
            Tv::Arr(vec![tv(&a), tv(&b)])
        }
        _ => return Err(format!("no op {op}")),
    })
}
