//! `__test skills`: the skills' shared functions one call a line, for native/tests/skills_base.rs, which
//! runs the same lines through the Perl modules. HOME, the plugin and the other variables are the
//! process's.
//!
//! in: `{"fn": NAME, "args": [byte value or null, ...]}`; out: `{"v": V}` or `{"end": TEXT}` (the die text).
//! V says what Perl holds: null for undef, `"b:<hex>"` a byte string, `"c:<hex>"` a character string's
//! internal bytes (one of ASCII alone counts as bytes), `"n:<text>"` a number, or a list of them.

use super::cli::End;
use super::perl::{S, take_failure};
use super::risk::{self, Ask, Source};
use super::risk_paths::{self, Place};
use super::sctx::{self, Identity, Record, Sctx};
use super::store::{self, Parsed};
use super::{core, sutil};
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::testkit::{Ctx, Tv};

fn string(p: &PStr) -> Tv {
    let tag = if p.utf8 && !p.b.is_ascii() { "c" } else { "b" };
    Tv::Str(format!("{tag}:{}", crate::sha::hex(&p.b)))
}

fn ascii(s: &str) -> Tv {
    string(&PStr::ascii(s))
}

fn opt(p: Option<PStr>) -> Tv {
    p.map_or(Tv::Null, |p| string(&p))
}

fn num(n: impl std::fmt::Display) -> Tv {
    Tv::Str(format!("n:{n}"))
}

fn flag(b: bool) -> Tv {
    num(u8::from(b))
}

fn list(l: impl IntoIterator<Item = Tv>) -> Tv {
    Tv::Arr(l.into_iter().collect())
}

fn json(v: &Val) -> Tv {
    string(&PStr::bytes(&jsonc::encode_bytes(v)))
}

struct Args(Vec<Option<Vec<u8>>>);

impl Args {
    fn opt(&self, i: usize) -> Option<PStr> {
        self.0.get(i)?.as_deref().map(util::text)
    }

    fn at(&self, i: usize) -> Result<PStr, String> {
        self.opt(i).ok_or_else(|| format!("no argument {i}"))
    }

    fn raw(&self, i: usize) -> Result<&[u8], String> {
        let a = self.0.get(i).and_then(|a| a.as_deref());
        a.ok_or_else(|| format!("no argument {i}"))
    }

    fn num(&self, i: usize) -> Result<usize, String> {
        let t = String::from_utf8_lossy(self.raw(i)?).into_owned();
        t.parse().map_err(|e| format!("argument {i}: {e}"))
    }
}

fn parsed(p: &Parsed) -> Tv {
    let mut fm: Vec<&(String, PStr)> = p.fm.iter().collect();
    fm.sort_by(|a, b| a.0.cmp(&b.0));
    list([
        flag(p.ok),
        flag(p.has_fm),
        list(fm.iter().flat_map(|(k, v)| [ascii(k), string(v)])),
        string(&p.body),
        num(p.body_line),
        p.bad_line.map_or(Tv::Null, num),
    ])
}

fn record(r: &Record) -> Tv {
    let bytes = |b: &[u8]| string(&PStr::bytes(b));
    list([
        bytes(&r.pid),
        bytes(&r.epoch),
        ascii(if r.live { "live" } else { "ended" }),
        bytes(&r.sid8),
        string(&r.path),
        json(&r.data),
    ])
}

/// A fresh id is random: its lengths.
fn identity(i: &Identity) -> Tv {
    let anon = i.source == "token";
    let of = |s: &PStr| {
        if anon { num(s.b.len()) } else { string(s) }
    };
    list([
        of(&i.sid),
        of(&PStr::ascii(&i.sid8)),
        ascii(i.source),
        i.degraded.map_or(Tv::Null, ascii),
        i.pid.map_or(Tv::Null, num),
        opt(i.lstart.as_ref().and_then(util::scalar)),
    ])
}

/// `risk`'s functions of a segment, the folder it runs in and the top of its work tree.
fn paths_of_risk(name: &str, a: &Args) -> Result<Option<Tv>, String> {
    let seg = S(a.at(0)?);
    let all = |l: Vec<S>| list(l.iter().map(|x| string(&x.0)));
    let (cwd, top) = (a.opt(1).unwrap_or(PStr::ascii("")), a.opt(2));
    let at = Place {
        cwd: &cwd,
        top: top.as_ref(),
    };
    let v = match name {
        "words" => all(risk_paths::words(&seg)),
        "forms" => all(risk::forms(&seg)),
        "path_parts" => all(risk_paths::path_parts(&seg)),
        "steps_out" => flag(risk_paths::steps_out(&seg, &cwd, &a.at(2)?)),
        "write_outside" => flag(risk_paths::write_outside(&seg, at)),
        "read_outside" => flag(risk_paths::read_outside(&seg, at)),
        _ => return Ok(None),
    };
    match take_failure() {
        Some(why) => Err(why),
        None => Ok(Some(v)),
    }
}

/// The functions that need no context.
fn pure(name: &str, a: &Args) -> Result<Option<Tv>, String> {
    let wrote = |r: Result<bool, crate::plat::fs::Died>| match r {
        Ok(b) => flag(b),
        Err(e) => string(&util::text(&e.0)),
    };
    Ok(Some(match name {
        "abs_path" => opt(sutil::abs_path(&a.at(0)?)),
        "real_path" => opt(sutil::core_real_path(a.raw(0)?).map(|b| util::text(&b))),
        "expand_tilde" => string(&sutil::expand_tilde(&a.at(0)?)),
        "abbrev_home" => string(&sutil::abbrev_home(&a.at(0)?)),
        "dirname" => string(&sutil::dirname(&a.at(0)?)),
        "basename" => string(&sutil::basename(&a.at(0)?)),
        "iso_to_epoch" => sutil::iso_to_epoch(&a.at(0)?).map_or(Tv::Null, num),
        "now" => num(sutil::now()),
        "sha256_hex" => ascii(&sutil::sha256_hex(&a.at(0)?)),
        "json_decode" => sutil::json_decode(a.raw(0)?).map_or(Tv::Null, |v| json(&v)),
        "json_text" => {
            let v = sutil::json_decode(a.raw(0)?);
            opt(v.and_then(|v| sutil::str_at(&v, "a")))
        }
        "read_text" => {
            let max = a.0.get(1).map(|_| a.num(1)).transpose()?;
            opt(sutil::read_text(&a.at(0)?, max))
        }
        "list_dir" => list(sutil::list_dir(&a.at(0)?).iter().map(string)),
        "mkdir_p" => wrote(sutil::mkdir_p(&a.at(0)?).map(|()| true)),
        "write_excl" => wrote(sutil::write_excl(&a.at(0)?, &a.at(1)?, 0o640)),
        "write_replace" => wrote(sutil::write_replace(&a.at(0)?, &a.at(1)?, 0o640).map(|()| true)),
        "unset_value" => flag(sutil::unset_value(a.opt(0).as_ref())),
        "rand_hex" => num(sutil::rand_hex(a.num(0)?).len()),
        "sid8" => ascii(&sctx::sid8(&a.at(0)?)),
        "valid_sid" => flag(sctx::valid_sid(&a.at(0)?)),
        "follow" => string(&sctx::follow(&[(a.at(0)?, a.at(1)?)], &a.at(2)?)),
        "parse" => parsed(&store::parse(&a.at(0)?)),
        "read_doc" => store::read_doc(&a.at(0)?).map_or(Tv::Null, |d| {
            let epoch = d.epoch.map_or(Tv::Null, num);
            list([parsed(&d.parsed), num(d.size), flag(d.cut), epoch])
        }),
        "bucket_of" => string(&store::bucket_of(&a.at(0)?)),
        "stem_of" => string(&store::stem_of(&a.at(0)?)),
        "manifest_path" => string(&store::manifest_path(&a.at(0)?)),
        "read_manifest" => store::read_manifest(&a.at(0)?).map_or(Tv::Null, |rows| {
            list(
                rows.iter()
                    .map(|r| list(r.0.iter().map(|f| opt(f.clone())))),
            )
        }),
        _ => return Ok(None),
    }))
}

/// The functions of a context, made from the flags in the first three arguments: handoff_root, log_dir,
/// disposable_root (null: not given).
fn context(name: &str, a: &Args) -> Result<Result<Tv, End>, String> {
    let given: Vec<Option<PStr>> = (0..3).map(|i| a.opt(i)).collect();
    let keys = ["handoff_root", "log_dir", "disposable_root"];
    let flags = keys.into_iter().zip(given.iter().map(Option::as_ref));
    let mut c = match Sctx::new("risk", &flags.collect::<Vec<_>>()) {
        Ok(c) => c,
        Err(e) => return Ok(Err(e)),
    };
    let copy = |p: &Option<PStr>| opt(p.clone());
    Ok(Ok(match name {
        "ctx" => list([
            string(&c.root),
            copy(&c.watch),
            copy(&c.disposable),
            copy(&c.legacy),
            c.legacy_refused.map_or(Tv::Null, ascii),
            copy(&c.legacy_path),
            list(c.moved.iter().flat_map(|(a, b)| [string(a), string(b)])),
            string(&c.sid),
            string(&c.brand()),
            string(&c.version()),
            list(c.notes.iter().flat_map(|(k, v)| [ascii(k), ascii(v)])),
            opt(c.setting_text("disposable_keep_days")),
            core::roots_check(&c).map_or(Tv::Null, ascii),
            list(c.read_roots().into_iter().map(string)),
        ]),
        "records" => {
            let sid8 = a.opt(3);
            let l = c.records(sid8.as_ref().map(|p| p.b.as_slice()));
            list(l.iter().map(record))
        }
        "resolve_sid" => {
            let i = c.resolve_sid(a.opt(3).as_ref());
            let dir = c.rc.sid_dir().map(|d| util::text(&d));
            let dir = dir.filter(|_| i.source != "token");
            list([identity(&i), copy(&c.watch), opt(dir)])
        }
        "chain" => {
            let l = c.chain(&a.at(3)?, 3);
            list(l.iter().flat_map(|l| [string(&l.sid), string(&l.reason)]))
        }
        "log" => {
            c.set_sid(&a.at(3)?);
            let l = Val::Arr(vec![jsonc::s("x"), Val::Str(a.at(4)?)]);
            flag(c.log("test", vec![("list", l), ("a", jsonc::s("1"))]))
        }
        "cited" => {
            let l = super::prune::cited_by(&c, &a.at(3)?, &a.at(4)?);
            list(l.iter().map(|k| string(&PStr::bytes(k))))
        }
        "start_heads" => {
            let l = risk::start_heads(&c, a.opt(3).as_ref());
            let one =
                |(t, h): &(PStr, Option<String>)| [string(t), h.as_deref().map_or(Tv::Null, ascii)];
            let mut l: Vec<_> = l.0.iter().map(one).collect();
            l.sort_by_key(|x| format!("{x:?}"));
            list(l.into_iter().flatten())
        }
        // a session, own or foreign, the folder, the command
        "classify" => {
            let heads = risk::start_heads(&c, a.opt(3).as_ref());
            let ask = Ask {
                source: match a.raw(4)? {
                    b"own" => Source::Own,
                    _ => Source::Foreign,
                },
                cwd: &a.at(5)?,
                watch: c.watch.as_ref(),
                start_heads: Some(&heads),
            };
            match risk::classify(&mut c.rc, &a.at(6)?, &ask) {
                Ok(r) if r.unsure.is_some() => ascii("unsure"),
                Ok(r) => list([
                    list(r.classes.iter().map(|x| ascii(x))),
                    list(r.ids.iter().map(string)),
                    r.why.map_or(Tv::Null, ascii),
                    list(r.notes.iter().map(string)),
                ]),
                Err(e) => return Ok(Err(e)),
            }
        }
        "scan" => match core::secrets_scan(&mut c.rc, &a.at(3)?) {
            Ok(l) => list(l.iter().flat_map(|h| [string(&h.rule), ascii(&h.class)])),
            Err(e) => return Ok(Err(e)),
        },
        _ => return Err(format!("no function {name}")),
    }))
}

pub fn call(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let name = input.get("fn").and_then(Tv::as_str).ok_or("no fn")?;
    let args = input.get("args").and_then(Tv::as_arr).ok_or("no args")?;
    let one = |v: &Tv| match v {
        Tv::Null => Ok(None),
        v => ctx.bytes(v).map(Some),
    };
    let a = Args(args.iter().map(one).collect::<Result<_, _>>()?);
    let v = match pure(name, &a)? {
        Some(v) => Some(v),
        None if a.opt(0).is_some() => paths_of_risk(name, &a)?,
        None => None,
    };
    let r = match v {
        Some(v) => Ok(v),
        None => context(name, &a)?,
    };
    let of = |k: &str, v: Tv| Tv::Obj(vec![(k.to_string(), v)]);
    Ok(match r {
        Ok(v) => of("v", v),
        Err(End::Die(e)) => of("end", string(&super::cli::strip_end(&e))),
        Err(e) => of("end", ascii(&format!("{e:?}"))),
    })
}
