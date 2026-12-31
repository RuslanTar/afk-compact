//! `__test copy_text`: the saved copies' pure text functions (detect, ledger, idrange, copy_status), one
//! call a line, for native/tests/cmd_save_copy.rs, which runs the same lines through the Perl modules.
//!
//! in: `{"fn": NAME, "root": the plugin, "args": [byte value, ...]}`; out: an object of what Perl
//! gives, each text as `testcall::string` writes it.

use super::ctx::Ctx as Plugin;
use super::detect::{self, Facts, Grammar};
use super::ledger::{self, Opts};
use super::rc::{Init, RunCtx};
use super::settings::flags_from;
use super::spec::Spec;
use super::testcall::{ascii, flag, list, num, obj, string};
use super::{copies_save, copy_status, idrange, util};
use crate::args::{AVal, Parsed};
use crate::jsonc::{PStr, Val};
use crate::testkit::{Ctx, Tv};
use std::sync::OnceLock;

fn opt(s: Option<&str>) -> Tv {
    s.map_or(Tv::Null, ascii)
}

fn val(v: &Val) -> Tv {
    util::scalar(v).map_or(Tv::Null, |p| num(String::from_utf8_lossy(&p.b)))
}

fn names(l: &[String]) -> Tv {
    list(l, |i| ascii(i))
}

fn pairs(l: &[(String, usize)]) -> Tv {
    list(l, |(i, n)| Tv::Arr(vec![ascii(i), num(n)]))
}

fn scan_tv(g: &Grammar, mut s: detect::Scan, c: &Facts) -> Result<Tv, String> {
    let v = detect::verdict(g, &mut s, c)?;
    Ok(obj(vec![
        ("verdict", ascii(&v)),
        ("line", string(&detect::verdict_line(&s, &v))),
        ("acuity", ascii(&detect::acuity(g, &s)?)),
        ("shape", ascii(&detect::shape_class(&s))),
        ("tokens", val(&detect::check_tokens(&s))),
        ("normalized", string(&s.normalized)),
        ("chars", num(s.chars)),
        ("nonce", opt(s.nonce.as_deref())),
        ("scope", opt(s.scope.as_deref())),
        ("scope_missing", flag(s.scope_missing)),
        ("sentinel_nonce", opt(s.sentinel_nonce.as_deref())),
        ("sentinel_place", opt(s.sentinel_place.as_deref())),
        ("main_heading", flag(s.has_main_heading)),
        ("unclosed", flag(s.unclosed)),
        ("lines", num(s.lines.len())),
    ]))
}

/// copies::attribute of a run on this handoff root and watch folder (arguments: both, the session's id,
/// the old copy, the agent, the proof). The files are the test's to compare.
fn attribute(plugin: Plugin, a: &[PStr]) -> Result<Tv, String> {
    let [root, log, sid, path, agent, proof] = a else {
        return Err("attribute: 6 arguments".into());
    };
    let flag = |k: &str, v: &PStr| (k.to_string(), AVal::Str(v.b.clone()));
    let flags = Parsed {
        opt: vec![flag("root", root), flag("log-dir", log)],
        rest: Vec::new(),
    };
    let init = Init {
        sub: "save-copy",
        sid: Some(sid.b.clone()),
        flags: flags_from(&flags),
        ..Init::default()
    };
    let mut rc = RunCtx::init(plugin, init).map_err(|e| format!("{e:?}"))?;
    let proof = String::from_utf8_lossy(&proof.b).into_owned();
    let agent = Some(agent).filter(|a| !a.b.is_empty());
    Ok(
        match copies_save::attribute(&mut rc, &path.b, agent, &proof) {
            Ok(r) => obj(vec![
                ("path", ascii(&String::from_utf8_lossy(&r.path.b))),
                ("rel", ascii(&String::from_utf8_lossy(&r.rel.b))),
                ("seq", num(r.seq)),
            ]),
            Err(why) => obj(vec![("why", ascii(why))]),
        },
    )
}

/// `__test copy_text` (module text).
pub fn copy_text(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let name = input.get("fn").and_then(Tv::as_str).ok_or("in.fn")?;
    let root = ctx.bytes(input.get("root").ok_or("in.root")?)?;
    // one process is one plugin
    static MADE: OnceLock<Result<(Grammar, Opts), String>> = OnceLock::new();
    let made = MADE.get_or_init(|| {
        let plugin = Plugin::load(&root);
        let spec = Spec::load(&plugin)?;
        Ok((Grammar::load(&plugin, &spec), Opts::of_spec(&spec)))
    });
    let (g, o) = made.as_ref().map_err(Clone::clone)?;
    let mut a: Vec<PStr> = Vec::new();
    for x in input.get("args").and_then(Tv::as_arr).ok_or("in.args")? {
        a.push(util::text(&ctx.bytes(x)?));
    }
    let arg = |i: usize| a.get(i).ok_or_else(|| format!("{name}: argument {i}"));
    Ok(match name {
        "scan" => {
            let c = Facts {
                scope: Some(String::from_utf8_lossy(&arg(1)?.b).into_owned()),
                ..Facts::default()
            };
            let left = detect::normalize(g, arg(0)?)?.left;
            let own = scan_tv(g, detect::scan(g, arg(0)?, true)?, &c)?;
            let native = scan_tv(g, detect::scan_native(g, arg(0)?)?, &c)?;
            obj(vec![
                ("own", own),
                ("native", native),
                ("left", flag(left)),
                ("status", ascii(copy_status::copy_status(arg(0)?))),
            ])
        }
        "attribute" => attribute(Plugin::load(&root), &a)?,
        "ids" => names(&idrange::ids(arg(0)?, 64)),
        "line" => {
            let li = ledger::line_ids(arg(0)?, o);
            let (n, sid) = ledger::norm_line(arg(0)?);
            obj(vec![
                ("norm", string(&n)),
                ("sid", opt(sid.as_deref())),
                ("ids", names(&li.ids)),
                ("kind", opt(li.kind.map(ledger::Kind::label))),
                ("retired", names(&li.retired)),
                ("to", names(&li.to)),
                ("first", opt(li.first.as_deref())),
                ("defines", flag(li.defines)),
                ("pointer", flag(li.pointer)),
            ])
        }
        "check" => {
            let r = ledger::check(arg(0)?, arg(1)?, o);
            let row = |(l, s, i): &(PStr, PStr, Vec<String>)| {
                Tv::Arr(vec![string(l), string(s), names(i)])
            };
            obj(vec![
                ("carry", list(&r.carry, row)),
                ("ids", names(&r.ids)),
                ("changed", pairs(&r.changed)),
                ("reused", pairs(&r.reused)),
                ("renumbered", num(r.renumbered)),
                ("text", string(&ledger::carry(arg(1)?, &r, o))),
                ("note", ascii(&ledger::copy_note(&r, "sha"))),
            ])
        }
        _ => return Err(format!("copy_text: unknown fn {name}")),
    })
}
