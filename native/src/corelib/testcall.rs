//! `__test corelib`: the core layer's functions one call a line, for native/tests/corelib.rs,
//! which runs the same lines through the Perl modules. HOME and the other variables are the
//! process's, so one process is one environment.
//!
//! in: `{"fn": NAME, "args": [byte value or null, ...]}`; out: `{"v": V}` or `{"err": TEXT}` (the
//! Perl die text, no newline). V says what Perl holds, not only what it prints: null for undef,
//! `"b:<hex>"` a byte string, `"c:<hex>"` a character string's internal bytes, `"n:<text>"` a
//! number, `{"bool": 0|1}` a JSON true or false, a list of them, or an object (keys sorted).
//!
//! A function that depends on the plugin takes its root as the first argument.

use super::ctx::{Ctx as Plugin, store_word};
use super::git::{self, Forms, Git, Ignored};
use super::paths::{self, Paths};
use super::roots::{Check, Roots};
use super::settings::{self, KEYS, Resolved};
use super::settings_read::decimal;
use super::settings_rules::{self as rules, Pat, TicketRe};
use super::settings_source::{self as source, Load};
use super::spec::Spec;
use super::util;
use crate::args::{AVal, Parsed};
use crate::jsonc::{PStr, Val};
use crate::plat::fs::Died;
use crate::rx::{Hay, Reads, Rx};
use crate::testkit::{Ctx, Tv};
use std::sync::Arc;

fn hex(tag: &str, b: &[u8]) -> Tv {
    Tv::Str(format!("{tag}:{}", crate::sha::hex(b)))
}

/// A Perl string, with its flag.
pub(crate) fn string(p: &PStr) -> Tv {
    hex(if p.utf8 { "c" } else { "b" }, &p.b)
}

pub(crate) fn bytes(b: &[u8]) -> Tv {
    hex("b", b)
}

pub(crate) fn ascii(s: &str) -> Tv {
    bytes(s.as_bytes())
}

pub(crate) fn opt(b: Option<&[u8]>) -> Tv {
    b.map_or(Tv::Null, bytes)
}

/// A number, a Perl truth value (1 or 0) too.
pub(crate) fn num(n: impl std::fmt::Display) -> Tv {
    Tv::Str(format!("n:{n}"))
}

pub(crate) fn flag(b: bool) -> Tv {
    num(u8::from(b))
}

pub(crate) fn obj(mut kv: Vec<(&str, Tv)>) -> Tv {
    kv.sort_by(|a, b| a.0.cmp(b.0));
    Tv::Obj(kv.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

pub(crate) fn list<T>(l: &[T], one: impl Fn(&T) -> Tv) -> Tv {
    Tv::Arr(l.iter().map(one).collect())
}

pub(crate) fn val(v: &Val) -> Tv {
    match v {
        Val::Null => Tv::Null,
        Val::Bool(b) => Tv::Obj(vec![("bool".into(), Tv::num(u8::from(*b)))]),
        Val::Num(n) => num(crate::jsonc::fmt_num(*n)),
        Val::Str(p) | Val::NumStr(p) => string(p),
        Val::Arr(a) => list(a, val),
        Val::Obj(kv) | Val::Map(kv) => {
            let mut kv: Vec<(String, Tv)> = kv
                .iter()
                .map(|(k, v)| (String::from_utf8_lossy(&k.key_form()).into_owned(), val(v)))
                .collect();
            kv.sort_by(|a, b| a.0.cmp(&b.0));
            Tv::Obj(kv)
        }
    }
}

fn check(c: &Check) -> Tv {
    let mut kv = vec![("ok", flag(c.ok))];
    kv.extend(c.reason.map(|r| ("reason", ascii(r))));
    if c.ignored {
        kv.push(("ignored", flag(true)));
    }
    kv.extend(c.worktree.as_deref().map(|w| ("worktree", bytes(w))));
    obj(kv)
}

fn paths_tv(p: &Paths) -> Tv {
    let invalid = [
        ("handoff_root", p.invalid.handoff_root),
        ("log_dir", p.invalid.log_dir),
        ("disposable_root", p.invalid.disposable_root),
    ];
    let invalid = invalid
        .iter()
        .filter(|(_, on)| *on)
        .map(|(k, _)| (*k, flag(true)))
        .collect();
    let moved = |(a, b): &(Vec<u8>, Vec<u8>)| Tv::Arr(vec![bytes(a), bytes(b)]);
    obj(vec![
        ("root", opt(p.root.as_deref())),
        ("watch", opt(p.watch.as_deref())),
        ("disposable", opt(p.disposable.as_deref())),
        ("watch_default", bytes(&p.watch_default)),
        ("invalid", obj(invalid)),
        ("from_default", flag(p.from_default)),
        ("legacy", opt(p.legacy.as_deref())),
        ("disposable_from_default", flag(p.disposable_from_default)),
        ("disposable_legacy", opt(p.disposable_legacy.as_deref())),
        ("moved", list(&p.moved, moved)),
    ])
}

fn resolved_tv(r: &Resolved) -> Tv {
    let rows = |f: &dyn Fn(&settings::Row) -> Tv| {
        obj(r.rows.iter().map(|row| (row.key.name, f(row))).collect())
    };
    let legacy = r.legacy.iter().map(|(k, n)| (*k, ascii(n))).collect();
    let mut kv = vec![
        ("values", rows(&|r| val(&r.value))),
        ("source", rows(&|r| ascii(r.source.label()))),
        ("defaults", rows(&|r| val(&r.default))),
        ("notes", list(&r.notes, |n| ascii(n))),
        ("ambiguous", flag(r.ambiguous)),
        ("config_key", r.config_key.as_ref().map_or(Tv::Null, string)),
        ("legacy", obj(legacy)),
    ];
    // Perl has no such answer, so a line that has it differs
    if !r.unsupported.is_empty() {
        kv.push(("unsupported", list(&r.unsupported, |n| ascii(n))));
    }
    obj(kv)
}

fn load_tv(l: &Load) -> Tv {
    obj(vec![
        ("kind", ascii(l.kind.label())),
        ("mkt", string(&l.mkt)),
    ])
}

/// 1, 0, or `limit` when the match was given up.
fn hit(rx: &Rx, s: &PStr) -> Tv {
    rx.is_match(&Hay::new(s)).map_or(ascii("limit"), flag)
}

pub(crate) struct Args<'a> {
    pub(crate) name: &'a str,
    pub(crate) list: Vec<Option<Vec<u8>>>,
}

impl Args<'_> {
    pub(crate) fn opt(&self, i: usize) -> Option<&[u8]> {
        self.list.get(i).and_then(|a| a.as_deref())
    }

    pub(crate) fn at(&self, i: usize) -> Result<&[u8], String> {
        self.opt(i)
            .ok_or_else(|| format!("{}: argument {i} missing", self.name))
    }

    pub(crate) fn str(&self, i: usize) -> Result<&str, String> {
        std::str::from_utf8(self.at(i)?).map_err(|e| format!("{}: {e}", self.name))
    }

    fn int(&self, i: usize) -> Result<i64, String> {
        self.str(i)?
            .parse()
            .map_err(|e| format!("{}: argument {i}: {e}", self.name))
    }

    /// An argument read as text, or undef.
    fn text(&self, i: usize) -> Val {
        self.opt(i).map_or(Val::Null, |b| Val::Str(util::text(b)))
    }

    pub(crate) fn plugin(&self) -> Result<Plugin, String> {
        Ok(Plugin::load(self.at(0)?))
    }

    /// settings::resolve with the flags from argument 1 on: name, value, name, value.
    fn resolve(&self, ctx: &Plugin) -> Result<Resolved, String> {
        let parsed = self.flags(1)?;
        Ok(settings::resolve(ctx, &settings::flags_from(&parsed)))
    }

    /// The flags from argument `from` on, as args::parse gives them.
    pub(crate) fn flags(&self, from: usize) -> Result<Parsed, String> {
        let mut opt = Vec::new();
        for i in (from..self.list.len()).step_by(2) {
            let v = AVal::Str(self.at(i + 1)?.to_vec());
            opt.push((self.str(i)?.to_string(), v));
        }
        Ok(Parsed {
            opt,
            rest: Vec::new(),
        })
    }
}

/// `__test corelib` (module text).
pub fn call(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let name = input
        .get("fn")
        .and_then(Tv::as_str)
        .ok_or("in.fn: not a string")?;
    let mut a = Args {
        name,
        list: Vec::new(),
    };
    for x in input
        .get("args")
        .and_then(Tv::as_arr)
        .ok_or("in.args: not a list")?
    {
        a.list.push(match x {
            Tv::Null => None,
            v => Some(ctx.bytes(v)?),
        });
    }
    let answer = match name {
        "ctx" | "spec" | "keys" => Ok(plugin_call(&a)?),
        "git_available" | "git_where" | "git_check_ignore" | "git_forms" => Ok(git_call(&a)?),
        "check_path" | "resolve" | "paths" | "roots" | "consent" | "load_source" | "options"
        | "account_home" => Ok(settings_call(&a)?),
        "list" | "decimal" | "pattern" | "glob" | "ticket" | "secret_extra" | "prod"
        | "protected" => Ok(rules_call(&a)?),
        _ => match super::testrc::call(&a)? {
            Some(answer) => answer,
            None => match crate::skills::testrest::call(&a)? {
                Some(answer) => answer,
                None => util_call(&a)?,
            },
        },
    };
    Ok(Tv::Obj(vec![match answer {
        Ok(v) => ("v".to_string(), v),
        Err(e) => ("err".to_string(), bytes(&e.0)),
    }]))
}

fn unknown(a: &Args) -> String {
    format!("corelib: unknown fn {}", a.name)
}

/// Outer Err: the line is wrong; inner: the Perl die text.
fn util_call(a: &Args) -> Result<Result<Tv, Died>, String> {
    let text = |i: usize| Ok::<PStr, String>(util::text(a.at(i)?));
    Ok(match a.name {
        "text" => Ok(string(&text(0)?)),
        "abbrev" => Ok(string(&util::abbrev(a.at(0)?))),
        "root_form" => Ok(opt(util::root_form(a.at(0)?).as_deref())),
        "posix_form" => Ok(bytes(&util::posix_form(a.at(0)?))),
        "list_dir" => Ok(list(&util::list_dir(a.at(0)?), |n| bytes(n))),
        // the data, then the file's mode bits are read by the test
        "write_atomic" => util::write_atomic(a.at(0)?, a.at(1)?, 0o600).map(|()| flag(true)),
        "trim" => Ok(string(&util::trim(&text(0)?))),
        "trim_end" => Ok(string(&util::trim_end(&text(0)?))),
        "lc" => Ok(string(&util::lc(&text(0)?))),
        "store_word" => Ok(store_word(&text(0)?).map_or(Tv::Null, |w| string(&w))),
        _ => return Err(unknown(a)),
    })
}

fn plugin_call(a: &Args) -> Result<Tv, String> {
    if a.name == "keys" {
        return Ok(list(KEYS, |k| {
            ascii(&format!("{} {:?}", k.name, k.kind).to_ascii_lowercase())
        }));
    }
    let ctx = a.plugin()?;
    if a.name == "ctx" {
        return Ok(obj(vec![
            ("root", bytes(&ctx.root)),
            ("brand", string(&ctx.brand)),
            ("version", val(&ctx.version)),
            ("launcher", string(&ctx.launcher())),
            ("cmd", ctx.store_cmd().map_or(Tv::Null, |w| string(&w))),
            ("asset", bytes(&ctx.asset_path("x.md"))),
            ("default", ctx.default_of("triggers").map_or(Tv::Null, val)),
        ]));
    }
    // spec: every reading of one key, and what each dies with
    let key = a.str(1)?;
    let die = |e: String| obj(vec![("die", ascii(&e))]);
    let spec = match Spec::load(&ctx) {
        Ok(s) => s,
        Err(e) => return Ok(die(e)),
    };
    let subject = util::text(a.opt(2).unwrap_or(b""));
    let re = spec.re(key).map_or_else(die, |rx| hit(&rx, &subject));
    Ok(obj(vec![
        ("has", flag(spec.has(key))),
        ("get", spec.get(key).map_or_else(die, val)),
        ("list", list(spec.list(key), val)),
        ("re", re),
    ]))
}

fn git_call(a: &Args) -> Result<Tv, String> {
    let git = git::Host;
    let ms = |i: usize| Ok::<u64, String>(a.int(i)?.unsigned_abs());
    Ok(match a.name {
        "git_available" => flag(git.available()),
        "git_where" => {
            let w = git::where_is(&git, a.opt(0), ms(1)?);
            let mut kv = vec![
                ("in_git", flag(w.in_git)),
                ("repo", opt(w.repo.as_deref())),
                ("common_dir", opt(w.common_dir.as_deref())),
                ("toplevel", opt(w.toplevel.as_deref())),
                ("head", opt(w.head.as_deref())),
                ("branch", w.branch.as_ref().map_or(Tv::Null, string)),
            ];
            for (k, on) in [("unavailable", w.unavailable), ("timeout", w.timeout)] {
                if on {
                    kv.push((k, flag(true)));
                }
            }
            obj(kv)
        }
        "git_check_ignore" => match git::check_ignore(&git, a.at(0)?, a.at(1)?, ms(2)?) {
            Ignored::Yes => num(1),
            Ignored::No => num(0),
            Ignored::TimedOut => num(-1),
            Ignored::Unknown => Tv::Null,
        },
        "git_forms" => {
            let paths: Vec<Vec<u8>> = a.list[2..].iter().flatten().cloned().collect();
            match git::check_ignore_forms(&git, a.at(0)?, &paths, ms(1)?) {
                Forms::TimedOut => num(-1),
                Forms::Unknown => Tv::Null,
                Forms::Answers(l) => list(&l, |m| match m {
                    None => Tv::Arr(vec![num(0)]),
                    Some(m) => Tv::Arr(vec![num(1), bytes(m)]),
                }),
            }
        }
        _ => return Err(unknown(a)),
    })
}

fn settings_call(a: &Args) -> Result<Tv, String> {
    match a.name {
        "account_home" => return Ok(opt(crate::plat::fs::account_home().as_deref())),
        "check_path" => {
            let mut r = Roots::host();
            if a.opt(1).is_some() {
                r.deadline = Some(crate::timefmt::clock_ms() + a.int(1)?);
            }
            return Ok(check(&r.check_path(a.opt(0))));
        }
        _ => {}
    }
    let ctx = a.plugin()?;
    Ok(match a.name {
        "resolve" => resolved_tv(&a.resolve(&ctx)?),
        "paths" => paths_tv(&paths::for_settings(&ctx, &a.resolve(&ctx)?)),
        "roots" => {
            let p = paths::for_settings(&ctx, &a.resolve(&ctx)?);
            let c = Roots::host().check(&p);
            obj(vec![
                ("handoff_root", check(&c.handoff_root)),
                ("log_dir", check(&c.log_dir)),
                ("disposable_root", check(&c.disposable_root)),
            ])
        }
        "consent" => {
            let (cd, home) = (source::config_dir(), source::consent_dir(&ctx));
            let foreign = source::config_dir_foreign(&cd, home.as_deref());
            obj(vec![
                ("config_dir", bytes(&cd)),
                ("consent_dir", opt(home.as_deref())),
                ("foreign", flag(foreign)),
            ])
        }
        "load_source" => load_tv(&source::load_source(&ctx, a.opt(1))),
        "options" => {
            let o = source::options_source(&ctx);
            obj(vec![
                ("file", bytes(&o.file)),
                ("exists", flag(o.exists)),
                ("json", flag(o.json)),
                ("key", o.key.as_ref().map_or(Tv::Null, string)),
                ("candidates", list(&o.candidates, string)),
                ("ambiguous", flag(o.ambiguous)),
                ("options", o.options.as_ref().map_or(Tv::Null, val)),
            ])
        }
        _ => return Err(unknown(a)),
    })
}

/// The rules' answers over a subject (the last argument): which patterns match it.
fn rules_call(a: &Args) -> Result<Tv, String> {
    let places = |l: &[usize]| list(l, |n| num(n));
    let unsupported = |kv: &mut Vec<(&str, Tv)>, l: Vec<usize>| {
        if !l.is_empty() {
            kv.push(("unsupported", places(&l)));
        }
    };
    Ok(match a.name {
        "list" => list(&rules::list(&a.text(0)), string),
        "decimal" => decimal(&a.text(0)).map_or(Tv::Null, |n| num(crate::jsonc::fmt_num(n))),
        "pattern" => {
            match rules::pattern_ok(&util::text(a.at(0)?), rules::PATTERN_MAX, Reads::Span) {
                Pat::Ok(_) => ascii("ok"),
                Pat::Invalid => ascii("invalid"),
                Pat::Unsupported => ascii("unsupported"),
            }
        }
        "glob" => {
            let g = util::text(a.at(0)?);
            let double = a.str(1)? == "**";
            let linear = flag(!double || rules::glob_linear(&g));
            match rules::glob_re(&g, double) {
                Ok(rx) => Tv::Arr(vec![linear, hit(&rx, &util::text(a.at(2)?))]),
                Err(e) => ascii(e.message()),
            }
        }
        "ticket" => {
            // no time bound here: the comparison's patterns are quick
            let mut run =
                |rx: &Arc<Rx>, s: &PStr| Ok(rx.captures_at(&Hay::new(s), 0).ok().flatten());
            let re = rules::ticket_re(&a.text(0));
            let id = match rules::ticket(&util::text(a.at(1)?), &re, &mut run) {
                Ok(id) => id.map_or(Tv::Null, |id| string(&id)),
                Err(rules::Unsupported) => ascii("unsupported"),
            };
            obj(vec![
                ("custom", flag(matches!(re, TicketRe::Custom(_)))),
                ("invalid", flag(matches!(re, TicketRe::Invalid))),
                ("id", id),
            ])
        }
        "secret_extra" => {
            let x = rules::secret_extra(&a.text(0));
            let s = util::text(a.at(1)?);
            let rule =
                |r: &rules::ExtraRule| Tv::Arr(vec![string(&r.id()), num(r.at), hit(&r.rx, &s)]);
            let name = |(n, rx): &(usize, Rx)| {
                Tv::Arr(vec![ascii(&format!("user-name-{n}")), hit(rx, &s)])
            };
            let mut kv = vec![
                ("rules", list(&x.rules, rule)),
                ("names", list(&x.names, name)),
                ("invalid", places(&x.invalid)),
            ];
            unsupported(&mut kv, x.unsupported.iter().map(|(n, _)| *n).collect());
            obj(kv)
        }
        "prod" => {
            let spec = Spec::load(&a.plugin()?);
            let p = rules::prod(&a.text(1), &a.text(2), spec.as_ref().ok());
            let s = util::text(a.at(3)?);
            let class = |c: &rules::ProdClass| Tv::Arr(vec![string(&c.id), hit(&c.rx, &s)]);
            let mut kv = vec![
                ("reads", ascii(p.reads())),
                ("reads_invalid", flag(p.reads_invalid)),
                ("classes", list(&p.classes, class)),
                ("user", num(p.user())),
                ("invalid", places(&p.invalid)),
            ];
            unsupported(&mut kv, p.unsupported);
            obj(kv)
        }
        "protected" => {
            let p = rules::protected(&a.text(0));
            let s = util::text(a.at(1)?);
            let glob =
                |g: &rules::BranchGlob| Tv::Arr(vec![num(g.at), flag(g.linear), hit(&g.rx, &s)]);
            let mut kv = vec![
                ("globs", list(&p.globs, glob)),
                ("invalid", places(&p.invalid)),
            ];
            unsupported(&mut kv, p.unsupported);
            obj(kv)
        }
        _ => return Err(unknown(a)),
    })
}
