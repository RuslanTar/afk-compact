//! `auto <verb> --sid S [--dir <watch>] --json '{...}'` (plugin/helper/cmd/auto.pl): one step on the
//! session's record of automatic work (corelib::autorec), for the mod. One JSON line:
//! `{"r": <answer>, ..., "rec": <the record as it is now>}`.
//!
//! `--dir` is the watch folder `ident` gave the mod: with it no settings are read and no row is
//! written. Without it the settings say where the folder is.

use crate::args::{self, Parsed, Stop};
use crate::corelib::{autorec, util};
use crate::jsonc::{self, PStr, Val};
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

const VERBS: &[&str] = &[
    "interrupt",
    "lift",
    "open",
    "there",
    "turn",
    "done",
    "seen",
    "compacted",
    "settle",
    "pend",
    "reserve",
    "authorise",
    "sent",
    "unsent",
    "pause",
    "cycle",
    "evidence",
];
/// The flags of its own: it loads no settings, so theirs are unknown to it.
const FLAGS: &[&str] = &["sid", "dir", "json", "root", "log-dir"];
/// Numbers every call has.
const NUMBERS: &[&str] = &["now", "max", "born"];
/// Numbers a call may have.
const MORE_NUMBERS: &[&str] = &[
    "gen",
    "due",
    "at",
    "verdict",
    "target",
    "noted",
    "compacted",
    "drop",
    "refused",
    "unsure",
    "early",
    "asks",
    "answer",
    "answered",
    "calls",
    "note",
    "finished",
    "free",
    "user",
];

fn run(argv: &[OsString]) -> i32 {
    args::main(|| auto(&args::bytes_of(argv)))
}

fn usage(text: &str) -> Stop {
    Stop::die(&format!("usage: {text}"))
}

/// %NEED: what a verb cannot do without.
fn needs(verb: &str) -> &'static [&'static str] {
    match verb {
        "interrupt" => &["how", "at"],
        "lift" | "open" => &["at"],
        "done" => &["answer", "gen"],
        "seen" | "compacted" | "settle" | "unsent" => &["id"],
        "pend" => &["id", "kind", "gen", "due"],
        "reserve" | "authorise" => &["id", "kind", "gen"],
        "sent" => &["id", "at"],
        "pause" => &["reason"],
        _ => &[],
    }
}

/// %WORD and %TURN: the words of a field.
fn words(verb: &str) -> &'static [(&'static str, &'static [&'static str])] {
    if verb == "turn" {
        return &[("kind", &["continue", "handoff", "person", "other"])];
    }
    &[
        ("how", &["message", "esc", "clear", "exit"]),
        ("kind", &["continue", "resume", "digest", "handoff"]),
        ("reason", &["2-nonok", "thrash", "cap"]),
    ]
}

/// `$j->{k}` as a whole number of 1 to 15 digits; a generation can be -1 (of none).
fn whole(j: &Val, k: &str) -> Option<Val> {
    let t = util::plain_at(j, k)?.b;
    let digits = (1..=15).contains(&t.len()) && t.iter().all(u8::is_ascii_digit);
    let t = std::str::from_utf8(&t).ok()?;
    let ok = digits || (k == "gen" && t == "-1");
    ok.then(|| Val::Num(jsonc::perl_num_from_literal(t)))
}

/// 1 to 64 of a-z, 0-9 and -.
fn is_token(j: &Val, k: &str) -> bool {
    let ok = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-';
    util::plain_at(j, k).is_some_and(|t| (1..=64).contains(&t.b.len()) && t.b.iter().all(ok))
}

fn put(j: &mut Val, k: &str, v: Val) {
    let Val::Map(kv) = j else { return };
    match kv.iter_mut().find(|(n, _)| util::is(n, k)) {
        Some(slot) => slot.1 = v,
        None => kv.push((PStr::ascii(k), v)),
    }
}

/// The step's fields, checked: a number is one, a text of a field that has words is one of them.
fn fields(verb: &str, raw: &[u8]) -> Result<Val, Stop> {
    let j = jsonc::decode(raw).ok().filter(util::is_hash);
    let mut j = j.ok_or_else(|| usage("--json is one object"))?;
    let there = |j: &Val, k: &str| j.get(k).is_some();
    let defined = |j: &Val, k: &str| j.get(k).is_some_and(|v| *v != Val::Null);
    let given: Vec<&str> = MORE_NUMBERS
        .iter()
        .filter(|k| there(&j, k))
        .copied()
        .collect();
    for k in NUMBERS.iter().copied().chain(given) {
        let v = whole(&j, k).ok_or_else(|| usage(&format!("{k} is a number")))?;
        put(&mut j, k, v);
    }
    let given = ["id", "token"].into_iter().filter(|k| there(&j, k));
    if let Some(k) = ["load", "rnd"]
        .into_iter()
        .chain(given)
        .find(|k| !is_token(&j, k))
    {
        return Err(usage(&format!("{k} is 1 to 64 of a-z, 0-9 and -")));
    }
    if let Some(k) = needs(verb).iter().find(|k| !defined(&j, k)) {
        return Err(usage(&format!("{verb} needs {k}")));
    }
    let any = |l: &[&str]| l.iter().any(|k| defined(&j, k));
    if verb == "turn" && !any(&["kind", "calls", "note"]) {
        return Err(usage("turn needs kind, calls or note"));
    }
    if verb == "there" && !any(&["there", "answered"]) {
        return Err(usage("there needs there or answered"));
    }
    for (k, words) in words(verb) {
        let Some(v) = j.get(k).filter(|v| **v != Val::Null) else {
            continue;
        };
        let word = util::scalar(v);
        if !word.is_some_and(|w| words.iter().any(|x| util::is(&w, x))) {
            return Err(usage(&format!("no such {k}")));
        }
    }
    if defined(&j, "there") {
        let dialogs = j.get("there").and_then(|t| t.get("dialogs"));
        if !matches!(dialogs, Some(Val::Arr(_))) {
            return Err(usage("there is {turn, dialogs, draft}"));
        }
    }
    for k in ["pid", "start", "token"] {
        let t = j.get(k).and_then(util::scalar);
        put(&mut j, k, Val::Str(t.unwrap_or_else(|| PStr::ascii(""))));
    }
    Ok(j)
}

fn auto(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let first = argv.first().map(Vec::as_slice);
    let opt: Parsed = super::parse("auto", first, argv.get(1..).unwrap_or(&[]))?;
    let verb = first.and_then(|v| VERBS.iter().find(|x| x.as_bytes() == v));
    let verb = verb.ok_or_else(|| usage("auto <verb> --sid S --json '{...}'"))?;
    if let Some((k, _)) = opt.opt.iter().find(|(k, _)| !FLAGS.contains(&k.as_str())) {
        return Err(usage(&format!("unknown flag --{k}")));
    }
    args::need(&opt, &["json"])?;
    let j = fields(verb, opt.value("json").unwrap_or(b""))?;
    let sid = opt.value("sid").unwrap_or(b"").to_vec();
    let dir = match opt.value("dir") {
        Some(dir) => {
            if !util::is_abs(dir) {
                return Err(usage("--dir is an absolute path"));
            }
            if !args::valid_sid(&sid) || args::reserved_sid(&sid) {
                return Err(usage("--sid is not a session id"));
            }
            dir.to_vec()
        }
        None => {
            let rc = args::init_sid("auto", &opt, None)?;
            match rc.watch() {
                Some(w) => w.to_vec(),
                None => return Ok(super::no_watch(&rc)),
            }
        }
    };
    let reply = autorec::run(&dir, &sid, verb, &j)?;
    let mut line = jsonc::encode_bytes(&reply);
    line.push(b'\n');
    crate::exit::out(&line);
    Ok(0)
}
