//! `__test corelib`, the run context's half: log, rc, bucket, the user's secret rules, args::main
//! and args::init_sid. The Perl side of each name is in native/tests/corelib.rs.

use super::bucket;
use super::ctx::Ctx as Plugin;
use super::log::{self, Envelope};
use super::rc::{Emit, Init, NeedsPerl, RunCtx, exec_version};
use super::settings;
use super::settings_rules::secret_extra;
use super::testcall::{Args, ascii, bytes, flag, list, num, obj, opt, string};
use super::usagerec;
use super::user_secrets::user_spans;
use super::userre::UserRe;
use super::util;
use crate::args::{self, Stop};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::secrets::Hit;
use crate::testkit::Tv;
use std::sync::Arc;

/// Outer Err: the line is wrong; None: no name of this file; inner Err: the Perl die text.
pub(super) fn call(a: &Args) -> Result<Option<Result<Tv, Died>>, String> {
    Ok(Some(match a.name {
        "log_row" => Ok(string(&jsonc::encode(&log_row(a, 0)?))),
        "log_append" => log::append(a.at(0)?, &log_row(a, 1)?).map(|()| flag(true)),
        "usage_note" => Ok(usage_note(a)?),
        "log_line" => log::append_line(a.at(0)?, a.at(1)?.to_vec()).map(|()| flag(true)),
        "read" => Ok(opt(fs::read_file(a.at(0)?, None).as_deref())),
        "exec_version" => Ok(exec_version().map_or(Tv::Null, |v| string(&v))),
        "slug" => Ok(ascii(&bucket::slug(&util::text(a.at(0)?)))),
        "args_main" => Ok(args_main(a)?),
        "init_sid" => init_sid(a)?,
        "user_spans" => Ok(spans(a)?),
        "rc" | "preamble" | "emit" | "once" | "bucket" | "pin_of" | "scan" | "redact" | "batch" => {
            Ok(run(a)?)
        }
        _ => return super::testbase::call(a),
    }))
}

/// usagerec::note of a plugin root, the entries as a JSON list and the clock: the JSON line of what
/// it keeps.
fn usage_note(a: &Args) -> Result<Tv, String> {
    let Val::Arr(new) = json(a, 1)? else {
        return Err("entries: not a list".into());
    };
    let now: f64 = a.str(2)?.parse().map_err(|e| format!("{e}"))?;
    let new = usagerec::entries(&new, now);
    let kept = usagerec::note(&a.plugin()?, new, now);
    Ok(bytes(&jsonc::encode_bytes(&usagerec::list(&kept))))
}

fn json(a: &Args, i: usize) -> Result<Val, String> {
    jsonc::decode(a.at(i)?).map_err(|e| e.0)
}

/// log::row of a plugin root, an event, the fields as JSON (a list is Perl's list of pairs) and
/// the envelope as JSON, from argument `i` on.
fn log_row(a: &Args, i: usize) -> Result<Val, String> {
    let ctx = Plugin::load(a.at(i)?);
    let fields = match json(a, i + 2)? {
        Val::Arr(l) => {
            let mut kv = Vec::new();
            let mut it = l.into_iter();
            while let (Some(k), Some(v)) = (it.next(), it.next()) {
                kv.push((util::scalar(&k).ok_or("a key is no string")?, v));
            }
            Val::Obj(kv)
        }
        v => v,
    };
    let c = json(a, i + 3)?;
    let at = |k: &str| c.get(k).cloned().unwrap_or(Val::Null);
    let c = Envelope {
        ts: at("ts"),
        sid: at("sid"),
        actor: at("actor"),
        writer: at("writer"),
        pid: at("pid"),
        cc_version: at("cc_version"),
        turn_seq: at("turn_seq"),
    };
    Ok(log::row(&ctx, a.str(i + 1)?, fields, c))
}

/// args::main of a body that dies with a text, or gives a code.
fn args_main(a: &Args) -> Result<Tv, String> {
    let (line, code) = if a.str(0)? == "die" {
        let (mut line, code) = args::die_line(&PStr::bytes(a.at(1)?));
        line.push(b'\n');
        (line, code)
    } else {
        let code: i32 = a.str(1)?.parse().map_err(|e| format!("{e}"))?;
        (Vec::new(), args::exit_code(code))
    };
    Ok(Tv::Arr(vec![bytes(&line), num(code)]))
}

/// args::init_sid of a sid (or none) and flags; the plugin is STORE_PLUGIN_ROOT's.
fn init_sid(a: &Args) -> Result<Result<Tv, Died>, String> {
    let mut opt = a.flags(1)?;
    if let Some(sid) = a.opt(0) {
        let v = args::AVal::Str(sid.to_vec());
        opt.opt.push(("sid".into(), v));
    }
    Ok(match args::init_sid("claim", &opt, None) {
        Ok(rc) => Ok(sid_tv(&rc)),
        Err(Stop::Perl) => Ok(ascii("perl")),
        Err(Stop::Die(e)) => Err(Died(e.b)),
    })
}

fn sid_tv(rc: &RunCtx) -> Tv {
    opt(rc.sid())
}

fn hits(l: &[Hit]) -> Tv {
    let one = |h: &Hit| Tv::Arr(vec![ascii(&h.rule), ascii(&h.class), num(h.count)]);
    list(l, one)
}

fn classes<'a>(a: &'a Args, i: usize) -> Result<Vec<&'a str>, String> {
    Ok(match a.opt(i) {
        Some(_) => a.str(i)?.split(',').filter(|c| !c.is_empty()).collect(),
        None => Vec::new(),
    })
}

/// secrets::_user_spans of the setting's value, a text and the classes, with no session.
fn spans(a: &Args) -> Result<Tv, String> {
    let x = secret_extra(&Val::Str(util::text(a.at(0)?)));
    let text = Arc::new(util::text(a.at(1)?));
    let only = classes(a, 2)?;
    let s = user_spans(&mut UserRe::default(), &mut (), &x, Some(&only), &text);
    let ends = |&(s, e): &(usize, usize)| Tv::Arr(vec![num(s), num(e)]);
    // Perl's hash holds the rules that matched and those that did not, not the stopped ones
    let rules: Vec<(&str, Tv)> = s
        .rules
        .iter()
        .map(|r| {
            let id = std::str::from_utf8(&r.id.b).unwrap_or("");
            (id, Tv::Arr(vec![num(r.count), list(&r.spans, ends)]))
        })
        .collect();
    Ok(obj(vec![
        ("rules", obj(rules)),
        ("stopped", ascii(s.stopped.unwrap_or(""))),
    ]))
}

/// What needs a run context: a plugin root and a session id (or none), the function's own
/// arguments up to a `--` word, then flags.
fn run(a: &Args) -> Result<Tv, String> {
    let end = a.list.iter().position(|x| x.as_deref() == Some(&b"--"[..]));
    let end = end.ok_or("no -- among the arguments")?;
    let init = Init {
        sub: "",
        sid: a.opt(1).map(<[u8]>::to_vec),
        flags: settings::flags_from(&a.flags(end + 1)?),
        ..Init::default()
    };
    let mut rc = match RunCtx::init(a.plugin()?, init) {
        Ok(rc) => rc,
        Err(NeedsPerl(l)) => return Ok(obj(vec![("needs_perl", list(&l, |k| ascii(k)))])),
    };
    let own = |i: usize| a.opt(i).filter(|_| i < end);
    let text = |i: usize| -> Result<PStr, String> {
        Ok(util::text(own(i).ok_or("an argument is missing")?))
    };
    Ok(match a.name {
        "rc" => context(&mut rc),
        "preamble" => {
            // twice: each row is written once a session
            rc.preamble();
            rc.preamble();
            tree(rc.watch().unwrap_or(b""))
        }
        // the event, the stream, the actor, the ts, the cc_version, then the fields as JSON pairs
        "emit" => {
            let str_of = |i: usize| own(i).map(|b| Val::Str(PStr::bytes(b)));
            let o = Emit {
                stream: own(3).unwrap_or(b"classic"),
                actor: own(4).map(PStr::bytes),
                writer: None,
                ts: str_of(5).unwrap_or(Val::Null),
                cc_version: str_of(6),
            };
            let Val::Arr(l) = json(a, 7)? else {
                return Err("fields: not a list".into());
            };
            let keys: Vec<String> = l
                .iter()
                .step_by(2)
                .filter_map(util::scalar)
                .map(|k| String::from_utf8_lossy(&k.b).into_owned())
                .collect();
            let values = l.iter().skip(1).step_by(2).cloned();
            let fields = keys.iter().map(String::as_str).zip(values).collect();
            let ok = rc.emit_with(a.str(2)?, fields, &o);
            Tv::Arr(vec![flag(ok), tree(rc.watch().unwrap_or(b""))])
        }
        "once" => {
            let name = a.str(2)?;
            Tv::Arr(vec![flag(rc.once(name)), flag(rc.once(name))])
        }
        "pin_of" => opt(bucket::pin_of(&rc, &PStr::bytes(a.at(2)?)).as_deref()),
        // the cwd and the topic
        "bucket" => {
            let sid = rc.sid().unwrap_or(b"").to_vec();
            let topic = own(3).map(util::text);
            match bucket::resolve(&mut rc, &sid, own(2), topic.as_ref(), None) {
                Ok(b) => obj(vec![
                    ("path", string(&b.path)),
                    ("rel", string(&b.rel)),
                    ("source", ascii(b.source.label())),
                    ("repo", bytes(&b.repo)),
                ]),
                Err(_) => ascii("unsupported"),
            }
        }
        "scan" => {
            let h = rc.scan(&text(2)?)?;
            Tv::Arr(vec![hits(&h), tree(rc.watch().unwrap_or(b""))])
        }
        "redact" => {
            let only = classes(a, 3)?;
            let (t, h) = rc.redact(&text(2)?, Some(&only))?;
            Tv::Arr(vec![string(&t), hits(&h)])
        }
        // several texts scanned and redacted in one run, as a batch of jobs is
        "batch" => {
            let mut out = Vec::new();
            for i in 2..end {
                let t = text(i)?;
                let h = rc.scan(&t)?;
                let (r, _) = rc.redact(&t, None)?;
                out.push(Tv::Arr(vec![hits(&h), string(&r)]));
            }
            Tv::Arr(out)
        }
        _ => return Err(format!("corelib: unknown fn {}", a.name)),
    })
}

fn context(rc: &mut RunCtx) -> Tv {
    let keys = ["handoff_root", "log_dir", "disposable_root"];
    let ok = keys.map(|k| (k, flag(rc.root_ok(k))));
    let reason = keys.map(|k| (k, rc.root_reason(k).map_or(Tv::Null, ascii)));
    let streams = [
        "classic",
        "mod",
        "compactions",
        "paths",
        "alerts",
        "x",
        "a/b",
    ];
    let streams = streams.map(|s| (s, opt(rc.stream_path(s.as_bytes()).as_deref())));
    let mut kv = vec![
        ("sid", sid_tv(rc)),
        ("root", opt(rc.root())),
        ("watch", opt(rc.watch())),
        ("sid_dir", opt(rc.sid_dir().as_deref())),
        ("legacy", opt(rc.legacy())),
        (
            "legacy_refused",
            rc.legacy_refused().map_or(Tv::Null, ascii),
        ),
        ("read_roots", list(&rc.read_roots(), |r| bytes(r))),
        ("ok", obj(ok.into())),
        ("reason", obj(reason.into())),
        ("streams", obj(streams.into())),
    ];
    let cc = rc.cc_version();
    let (v, src) = cc.map_or((Tv::Null, Tv::Null), |(v, src)| (string(&v), ascii(src)));
    kv.extend([("cc_version", v), ("cc_version_src", src)]);
    let c = rc.claude();
    // a number is a text here, as the Perl side's: identity.pm has matched it by then
    let start = c.lstart.as_ref().and_then(util::scalar);
    let start = start.map_or(Tv::Null, |l| string(&l));
    kv.push(("claude", Tv::Arr(vec![num(c.pid), start, flag(c.found)])));
    obj(kv)
}

/// Every file under a folder, by name: its path and bytes.
fn tree(dir: &[u8]) -> Tv {
    fn walk(dir: &[u8], out: &mut Vec<Tv>) {
        for n in util::list_dir(dir) {
            let p = util::join(&[dir, b"/", &n]);
            if fs::path(&p).is_dir() {
                walk(&p, out);
            } else {
                let data = fs::read_file(&p, None);
                out.push(Tv::Arr(vec![bytes(&p), opt(data.as_deref())]));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, &mut out);
    Tv::Arr(out)
}
