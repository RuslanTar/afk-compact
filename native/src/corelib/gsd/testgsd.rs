//! `__test corelib`, gsd's functions: the Perl side of each name is in native/tests/gsd.rs. A string is
//! written by its characters (`t:<hex of its UTF-8>`), whatever its kind.

use super::scan::{Scan, Status, scan};
use super::state::{Session, answer_of, state_text};
use super::*;
use crate::corelib::ctx::Ctx;
use crate::corelib::testcall::{Args, bytes, flag, list, obj, opt};
use crate::plat::fs::Died;
use crate::testkit::Tv;

fn text(p: &PStr) -> Tv {
    Tv::Str(format!("t:{}", crate::sha::hex(&p.key_form())))
}

fn some(p: Option<&PStr>) -> Tv {
    p.map_or(Tv::Null, text)
}

/// Outer Err: the line is wrong; None: no name of this file.
pub(in crate::corelib) fn call(a: &Args) -> Result<Option<Result<Tv, Died>>, String> {
    Ok(Some(Ok(match a.name {
        "gsd_text" => texts(&util::text(a.at(0)?)),
        "gsd_spans" => spans(&util::text(a.at(0)?)),
        "gsd_state" => text(&state_text(&PStr::bytes(a.at(0)?), 60)),
        "gsd_path" => {
            let dirs = [a.opt(2), a.opt(3)];
            opt(transcript_path(a.opt(0), a.opt(1), &dirs).as_deref())
        }
        "gsd_session" => sessions(a)?,
        "gsd_damaged" => damaged(a)?,
        "ioreg" => {
            let p = crate::corelib::plugver::ioreg(&fs::path(a.at(0)?));
            opt(p.map(|p| fs::os_text(p.as_os_str())).as_deref())
        }
        _ => return Ok(None),
    })))
}

/// What blocks.rs finds in a text: the place of each match and group.
fn spans(t: &PStr) -> Tv {
    let place = |s: &Option<(usize, usize)>| {
        let at = |i: usize| util::length(&slice(t, 0, i));
        s.map_or(Tv::Null, |(a, b)| {
            text(&PStr::ascii(&format!("{}-{}", at(a), at(b))))
        })
    };
    let all = |l: Vec<Groups>| list(&l, |g| list(g, place));
    Tv::Arr(vec![
        all(blocks::heredocs(t)),
        all(blocks::fences(t)),
        flag(blocks::choices(t)),
    ])
}

/// The readers of one text.
fn texts(t: &PStr) -> Tv {
    let v = Val::Str(t.clone());
    let (kept, more) = keep(&v);
    let call = |b: &BashCall| {
        let own = [Some(&b.verb), b.sub.as_ref(), b.n.as_ref(), b.ws.as_ref()];
        let mut l: Vec<Tv> = own.into_iter().map(some).collect();
        l.extend([some(b.cwd.as_ref()), flag(b.reads()), flag(b.new_work())]);
        Tv::Arr(l)
    };
    let name = |n: &str| PStr::ascii(n);
    let ws = |n: &str| some(ws_from_args(&name(n), &v).as_ref());
    let dw = Val::Str(name("workstream-a"));
    Tv::Arr(vec![
        list(&bash_calls(&v), call),
        some(args(&v).as_ref()),
        Tv::Arr(vec![text(&kept), flag(more)]),
        some(last_phase(&v).as_ref()),
        Tv::Arr(vec![ws("gsd-workstreams"), ws("x")]),
        some(root_from_args(&v).as_ref()),
        flag(is_gsd_cmd(&name("gsd-workstreams"), &v)),
        flag(is_gsd_cmd(t, &v)),
        flag(pause_write(&v)),
        flag(self_pause(&v, &Val::Null)),
        flag(self_pause(&v, &dw)),
        flag(runs_gsd(t)),
        flag(asks(t)),
        text(&chain_args(t)),
        text(&norm(t)),
        flag(Scan::team_notice(t)),
        flag(scan::agents_stopped(t)),
        flag(same_phase(t, &name("3"))),
        flag(same_phase(t, &name("12a.1"))),
    ])
}

fn answer(s: &Session) -> Tv {
    obj(vec![
        ("status", text(&PStr::ascii(s.status))),
        ("lines", list(&s.lines, text)),
        ("mode", some(s.mode.map(PStr::ascii).as_ref())),
        ("state", some(s.state.as_ref())),
        ("workstream", some(s.workstream.as_ref())),
        ("root", some(s.root.as_ref())),
        ("reenter", some(s.reenter.as_ref())),
    ])
}

/// The value a dotted path names in a state (`*`: the first key).
fn place<'a>(v: &'a mut Val, path: &[&str]) -> Option<&'a mut Val> {
    let Some((w, rest)) = path.split_first() else {
        return Some(v);
    };
    if v.is_hash() {
        let mut keys: Vec<PStr> = v.entries().iter().map(|(k, _)| k.clone()).collect();
        keys.sort_by(|a, b| a.key_form().cmp(&b.key_form()));
        let first = keys.first().cloned().unwrap_or(PStr::ascii("none"));
        let k = if *w == "*" { first } else { PStr::ascii(w) };
        if !keys.iter().any(|n| util::eq(n, &k)) {
            v.set_key(&k, Val::Null);
        }
        let Val::Map(kv) = v else {
            return None;
        };
        let at = kv.iter_mut().find(|(n, _)| util::eq(n, &k))?;
        return place(&mut at.1, rest);
    }
    match v {
        Val::Arr(l) if *w == "0" => place(l.first_mut()?, rest),
        _ => None,
    }
}

/// As `sessions`, then a line count, a path in the cache's state and the JSON value put there between
/// the first scan and the second.
fn damaged(a: &Args) -> Result<Tv, String> {
    let ctx = Ctx::load(a.at(0)?);
    let whole = std::fs::read(fs::path(a.at(1)?)).map_err(|e| e.to_string())?;
    let here = a.opt(2).map(PStr::bytes);
    let dir = a.at(3)?;
    let cache = util::join(&[dir, b"/", state::CACHE.as_bytes()]);
    let copy = util::join(&[dir, b"/grow.jsonl"]);
    let _ = std::fs::remove_file(fs::path(&cache));
    let _ = std::fs::remove_file(fs::path(&copy));
    let lines: Vec<&[u8]> = whole.split_inclusive(|c| *c == b'\n').collect();
    let cut: usize = a.str(5)?.parse().map_err(|e| format!("{e}"))?;
    let read = |l: &[&[u8]]| -> Result<(Scan, Status), String> {
        crate::lock::append(&copy, &l.concat()).map_err(|e| e.to_string())?;
        let names = driver_names(&Val::Null);
        Ok(scan(&copy, Some(&cache), 600_000, names, &ctx.brand))
    };
    read(&lines[..cut])?;
    let raw = fs::read_file(&cache, None).ok_or("no cache")?;
    let mut c = jsonc::decode(&raw).map_err(|e| e.0)?;
    let odd = jsonc::decode(a.at(7)?).map_err(|e| e.0)?;
    let path: Vec<&str> = a.str(6)?.split('.').collect();
    if let Some(v) = place(c.hash("state"), &path) {
        *v = odd;
    }
    let b = [&jsonc::encode_bytes(&c)[..], b"\n"].concat();
    util::write_atomic(&cache, &b, 0o600).map_err(|e| e.to_string())?;
    let (st, status) = read(&lines[cut..])?;
    let s = match status {
        Status::Ok => answer_of(st, here),
        _ => Session::unread(),
    };
    let mut out = vec![text(&PStr::ascii(s.status))];
    out.extend(s.lines.iter().map(text));
    Ok(Tv::Arr(out))
}

/// A plugin root, the transcript, the folder, the cache folder, the user's loops, then line counts: a
/// growing copy of the transcript is scanned at each of them and at its end, over one cache. Each
/// answer, then the cache's bytes.
fn sessions(a: &Args) -> Result<Tv, String> {
    let ctx = Ctx::load(a.at(0)?);
    let whole = std::fs::read(fs::path(a.at(1)?)).map_err(|e| e.to_string())?;
    let here = a.opt(2).map(PStr::bytes);
    let dir = a.at(3)?;
    let cache = util::join(&[dir, b"/", state::CACHE.as_bytes()]);
    let copy = util::join(&[dir, b"/grow.jsonl"]);
    let _ = std::fs::remove_file(fs::path(&cache));
    let _ = std::fs::remove_file(fs::path(&copy));
    let lines: Vec<&[u8]> = whole.split_inclusive(|c| *c == b'\n').collect();
    let mut cuts = Vec::new();
    for i in 5..a.list.len() {
        cuts.push(a.str(i)?.parse::<usize>().map_err(|e| e.to_string())?);
    }
    cuts.push(lines.len());
    let mut out = Vec::new();
    let mut from = 0;
    for n in cuts {
        let n = n.clamp(from, lines.len());
        crate::lock::append(&copy, &lines[from..n].concat()).map_err(|e| e.to_string())?;
        from = n;
        let names = driver_names(&Val::Str(util::text(a.at(4)?)));
        let (st, status) = scan(&copy, Some(&cache), 600_000, names, &ctx.brand);
        out.push(match status {
            Status::Ok => answer(&answer_of(st, here.clone())),
            _ => flag(false),
        });
        out.push(bytes(&fs::read_file(&cache, None).unwrap_or_default()));
    }
    Ok(Tv::Arr(out))
}
