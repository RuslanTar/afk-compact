//! `queue-add` (plugin/helper/cmd/queue-add.pl): one question of the user's for their queue
//! program, a JSON draft on stdin or in `--file`. One line on stdout and exit 0 in every case, a
//! usage error and an internal one too, so the model's call never fails and is never retried.
//!
//! No text of the draft reaches the program, a file or a row before the secret rules have read it:
//! a HARD hit ends the call, a WARN hit is replaced in place. The ledger
//! `<watch>/<sid>/queue-adds.jsonl` holds ids and results alone; each line is one locked append, so
//! a Perl and a native helper can write it side by side. Reading it and adding is not one locked
//! step, as in Perl: two calls with one question at once both ask the program, which knows the
//! client id.

use crate::args::{self, Stop};
use crate::corelib::rc::RunCtx;
use crate::corelib::{bucket, nonce, queue, util};
use crate::jsonc::{self, Num, PStr, Val};
use crate::plat::fs;
use crate::proc::run;
use crate::{secrets, sha, timefmt};
use std::ffi::OsString;
use std::io::Read;

pub const RUN: Option<crate::Run> = Some(run_cmd);

const BUDGET_MS: u64 = 5000;
// queue-add.pl's %MAX: bytes of UTF-8
const QUESTION_MAX: usize = 600;
const BLOCKS_MAX: usize = 200;
const CONTEXT_MAX: usize = 400;
const LABEL_MAX: usize = 40;
const DESCRIPTION_MAX: usize = 300;
const REASON_MAX: usize = 200;

const KINDS: [&str; 3] = ["choice", "approval", "open"];
const REASON: &str = "recommendation_none_reason";

fn run_cmd(argv: &[OsString]) -> i32 {
    args::main(|| match body(&args::bytes_of(argv)) {
        // before any reply: a reply is a call's last act
        Err(Stop::Die(_)) => {
            args::say("NOT QUEUED (error): keep it in Questions");
            Ok(0)
        }
        r => r,
    })
}

/// An option of a draft that passed `check`.
struct Choice {
    label: Val,
    description: Val,
    recommended: bool,
    long_term: bool,
}

/// A draft that passed `check`. A text is a string or a number, and is written as it came.
struct Draft {
    question: Val,
    kind: &'static str,
    /// None for the kind `open`.
    options: Option<Vec<Choice>>,
    reason: Option<Val>,
    blocks: Val,
    context: Option<Val>,
}

/// `$d->{key}` when it is defined.
fn at<'a>(d: &'a Val, key: &str) -> Option<&'a Val> {
    d.get(key).filter(|v| **v != Val::Null)
}

/// A text as Perl reads it.
fn text(v: &Val) -> PStr {
    util::plain(v).unwrap_or_else(|| PStr::ascii(""))
}

/// queue-add.pl's _str: a scalar with something in it.
fn is_text(v: &Val) -> bool {
    util::has_nonspace(&text(v))
}

/// queue-add.pl's _bytes.
fn size(v: &Val) -> usize {
    text(v).b.len()
}

/// `/\?\s*\z/`.
fn asks(q: &PStr) -> bool {
    util::trim_end(q).b.ends_with(b"?")
}

/// queue-add.pl's tidy: whether a blank recommendation_none_reason goes, as an option is
/// recommended and it has nothing to say.
fn reason_goes(d: &Val) -> bool {
    let blank = at(d, REASON)
        .and_then(util::plain)
        .is_some_and(|r| !util::has_nonspace(&r));
    let named = |o: &Val| util::is_hash(o) && o.get("recommended").is_some_and(queue::truthy);
    blank && matches!(d.get("options"), Some(Val::Arr(l)) if l.iter().any(named))
}

/// queue-add.pl's tidy and check: the draft, or the rule it breaks.
fn check(d: &Val) -> Result<Draft, &'static str> {
    if !util::is_hash(d) {
        return Err("not-an-object");
    }
    let question = at(d, "question")
        .filter(|q| is_text(q) && asks(&text(q)))
        .ok_or("question")?;
    if size(question) > QUESTION_MAX {
        return Err("question-size");
    }
    let kind = at(d, "kind")
        .and_then(util::plain)
        .and_then(|k| KINDS.into_iter().find(|n| util::is(&k, n)))
        .ok_or("kind")?;
    let blocks = at(d, "blocks").filter(|b| is_text(b)).ok_or("blocks")?;
    if size(blocks) > BLOCKS_MAX {
        return Err("blocks-size");
    }
    let context = at(d, "context");
    if context.is_some_and(|c| !is_text(c) || size(c) > CONTEXT_MAX) {
        return Err("context");
    }
    let reason = at(d, REASON).filter(|_| !reason_goes(d));
    if reason.is_some_and(|r| !is_text(r) || size(r) > REASON_MAX) {
        return Err(REASON);
    }
    let options = match (kind, at(d, "options")) {
        ("open", None) => None,
        ("open", Some(Val::Arr(l))) if l.is_empty() => None,
        ("open", Some(_)) => return Err("options-on-open"),
        (_, Some(Val::Arr(l))) if (2..=4).contains(&l.len()) => {
            Some(l.iter().map(choice).collect::<Result<Vec<_>, _>>()?)
        }
        _ => return Err("options"),
    };
    if let Some(l) = &options {
        match l.iter().filter(|o| o.recommended).count() {
            0 if reason.is_none() => return Err(REASON),
            0 | 1 => {}
            _ => return Err("recommended"),
        }
    }
    Ok(Draft {
        question: question.clone(),
        kind,
        options,
        reason: reason.cloned(),
        blocks: blocks.clone(),
        context: context.cloned(),
    })
}

fn choice(o: &Val) -> Result<Choice, &'static str> {
    let part = |k: &str| at(o, k).filter(|v| is_text(v)).cloned();
    let (Some(label), Some(description)) = (part("label"), part("description")) else {
        return Err("option");
    };
    if size(&label) > LABEL_MAX || size(&description) > DESCRIPTION_MAX {
        return Err("option-size");
    }
    let flag = |k: &str| match at(o, k) {
        None => Ok(false),
        Some(Val::Bool(b)) => Ok(*b),
        Some(_) => Err("option-flags"),
    };
    Ok(Choice {
        label,
        description,
        recommended: flag("recommended")?,
        long_term: flag("long_term")?,
    })
}

impl Draft {
    /// queue-add.pl's caps: the sizes again, for the draft as redacted (a mark can be longer than
    /// what it replaces).
    fn caps(&self) -> Result<(), &'static str> {
        let over = |v: &Option<Val>, max: usize| v.as_ref().is_some_and(|v| size(v) > max);
        let big = |o: &Choice| size(&o.label) > LABEL_MAX || size(&o.description) > DESCRIPTION_MAX;
        if size(&self.question) > QUESTION_MAX {
            Err("question-size")
        } else if size(&self.blocks) > BLOCKS_MAX {
            Err("blocks-size")
        } else if over(&self.context, CONTEXT_MAX) {
            Err("context")
        } else if over(&self.reason, REASON_MAX) {
            Err(REASON)
        } else if self.options.iter().flatten().any(big) {
            Err("option-size")
        } else {
            Ok(())
        }
    }

    /// queue-add.pl's texts: every text the draft carries, for the secret rules.
    fn texts(&mut self) -> Vec<&mut Val> {
        let mut t = vec![&mut self.question, &mut self.blocks];
        t.extend(self.context.as_mut());
        t.extend(self.reason.as_mut());
        for o in self.options.iter_mut().flatten() {
            t.push(&mut o.label);
            t.push(&mut o.description);
        }
        t
    }

    /// queue-add.pl's model_fields, in the queue-add/v1 order.
    fn fields(&self) -> Vec<(&'static str, Val)> {
        let mut f = vec![
            ("question", self.question.clone()),
            ("kind", jsonc::s(self.kind)),
        ];
        if let Some(l) = &self.options {
            let one = |o: &Choice| {
                jsonc::obj(vec![
                    ("label", o.label.clone()),
                    ("description", o.description.clone()),
                    ("recommended", Val::Bool(o.recommended)),
                    ("long_term", Val::Bool(o.long_term)),
                ])
            };
            f.push(("options", Val::Arr(l.iter().map(one).collect())));
        }
        if let Some(r) = &self.reason {
            f.push((REASON, r.clone()));
        }
        f.push(("blocks", self.blocks.clone()));
        if let Some(c) = &self.context {
            f.push(("context", c.clone()));
        }
        f
    }

    /// queue-add.pl's client_id: `ck-` and 12 hex digits over the session, the question in lower
    /// case with its spaces made one, and the labels.
    fn client_id(&self, sid: &[u8]) -> String {
        let zero = PStr::ascii("\0");
        let mut parts = vec![
            PStr::bytes(sid),
            zero.clone(),
            one_spaced(&text(&self.question)),
        ];
        for o in self.options.iter().flatten() {
            parts.push(zero.clone());
            parts.push(text(&o.label));
        }
        let all = util::cat(&parts.iter().collect::<Vec<_>>());
        format!("ck-{}", &sha::hex256(&all.b)[..12])
    }
}

/// `lc`, then `s/\s+/ /g; s/^ | $//g`.
fn one_spaced(q: &PStr) -> PStr {
    let q = util::lc(q);
    let mut b = Vec::with_capacity(q.b.len());
    let mut gap = false;
    for cp in q.code_points() {
        if util::space(cp, q.utf8) {
            gap = !b.is_empty();
            continue;
        }
        if std::mem::take(&mut gap) {
            b.push(b' ');
        }
        if q.utf8 {
            jsonc::push_utf8(&mut b, cp);
        } else {
            b.push(cp as u8);
        }
    }
    PStr { b, utf8: q.utf8 }
}

/// queue-add.pl's ledger_path.
fn ledger_path(rc: &RunCtx) -> Option<Vec<u8>> {
    Some(util::join(&[&rc.sid_dir()?, b"/queue-adds.jsonl"]))
}

/// queue-add.pl's ledger_hit: the id of the last `queued` or `exists` row for this client id. A
/// line that is no JSON object counts for nothing.
fn ledger_hit(rc: &RunCtx, cid: &str) -> Option<PStr> {
    let raw = fs::read_file(&ledger_path(rc)?, None)?;
    let mut hit = None;
    for l in util::split(&raw, b'\n') {
        let Ok(j) = jsonc::decode(l) else { continue };
        let is = |k: &str, want: &[&str]| {
            let v = j.get(k).and_then(util::scalar);
            v.is_some_and(|v| want.iter().any(|w| util::is(&v, w)))
        };
        // `$` also takes the place before a final newline
        let done = ["queued", "exists", "queued\n", "exists\n"];
        if util::is_hash(&j) && is("client_id", &[cid]) && is("result", &done) {
            hit = match j.get("id") {
                // Perl prints the reference's address here
                Some(Val::Arr(_)) => Some(PStr::ascii("ARRAY(0x0)")),
                Some(Val::Map(_)) => Some(PStr::ascii("HASH(0x0)")),
                v => v.and_then(util::scalar),
            };
        }
    }
    hit
}

/// queue-add.pl's lane_name: the slug of the session's pinned topic.
fn lane_name(rc: &RunCtx) -> Option<String> {
    if rc.root().is_none() || !rc.root_ok("handoff_root") {
        return None;
    }
    let b = bucket::pin_of(rc, &PStr::bytes(rc.sid()?))?;
    let s = bucket::slug(&PStr::bytes(&fs::basename(&b)));
    (!s.is_empty()).then_some(s)
}

/// How a call ended: the word, what it names (an id, or the rule that was broken), the program's
/// exit code.
struct End {
    result: &'static str,
    what: Option<PStr>,
    exit: Option<i32>,
}

impl End {
    fn of(result: &'static str) -> End {
        End {
            result,
            what: None,
            exit: None,
        }
    }

    fn naming(result: &'static str, what: &str) -> End {
        End {
            what: Some(PStr::bytes(what.as_bytes())),
            ..End::of(result)
        }
    }

    /// queue-add.pl's _say: one content-free row, then the reply.
    fn say(&self, rc: &mut RunCtx, t0: i64) {
        let int = |n: i64| Val::Num(Num::Iv(n));
        rc.emit(
            "queue_add",
            vec![
                ("result", jsonc::s(self.result)),
                ("exit", self.exit.map_or(Val::Null, |e| int(e.into()))),
                ("ms", int(timefmt::clock_ms() - t0)),
            ],
        );
        let (before, after) = match (self.result, &self.what) {
            ("queued", _) => (String::from("QUEUED "), ""),
            ("exists", _) => (String::from("EXISTS "), ""),
            (r, Some(_)) => (format!("NOT QUEUED ({r}): "), "; keep it in Questions"),
            (r, None) => (format!("NOT QUEUED ({r}): "), "keep it in Questions"),
        };
        let none = PStr::ascii("");
        args::out(&util::cat(&[
            &PStr::ascii(&before),
            self.what.as_ref().unwrap_or(&none),
            &PStr::ascii(after),
        ]));
    }
}

fn body(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let t0 = timefmt::clock_ms();
    let spec = args::sub_spec("queue-add").expect("a subcommand");
    let opt = spec
        .parse_args_strict(None, argv)
        .expect("an args subcommand");
    let opt = opt.ok().filter(|o| {
        o.value("sid").is_some_and(args::valid_sid) && o.value("nonce").is_some_and(nonce::valid)
    });
    let Some(opt) = opt else {
        args::say(
            "NOT QUEUED (invalid): usage queue-add --sid S --nonce N [--file F]; \
             keep it in Questions",
        );
        return Ok(0);
    };
    let mut rc = args::init_sid("queue-add", &opt, None)?;
    let end = add(&mut rc, &opt)?;
    end.say(&mut rc, t0);
    Ok(0)
}

/// queue-add.pl's run, from the program's check on.
fn add(rc: &mut RunCtx, opt: &args::Parsed) -> Result<End, Stop> {
    let sid = opt.value("sid").unwrap_or_default();
    let cmd = rc.settings.text("queue_cmd");
    let Some(prog) = run::configured(&cmd.b) else {
        return Ok(End::of("off"));
    };
    let raw = match opt.value("file") {
        Some(f) => fs::read_file(f, Some(queue::ADD_MAX + 1)),
        None => Some(stdin_draft()),
    };
    let Some(raw) = raw.filter(|r| r.len() <= queue::ADD_MAX) else {
        return Ok(End::naming("invalid", "draft-size"));
    };
    let mut d = match check(&jsonc::decode(&raw).unwrap_or(Val::Null)) {
        Ok(d) => d,
        Err(rule) => return Ok(End::naming("invalid", rule)),
    };
    if let Some(rule) = clean(rc, &mut d)? {
        return Ok(End {
            what: Some(secrets::name_of(&rule)),
            ..End::of("secret")
        });
    }
    // the caps hold for the draft the program receives
    if let Err(rule) = d.caps() {
        return Ok(End::naming("invalid", rule));
    }
    let cid = d.client_id(sid);
    if let Some(id) = ledger_hit(rc, &cid) {
        return Ok(End {
            what: Some(id),
            ..End::of("exists")
        });
    }
    if !queue::add_supported(rc, &cmd) {
        return Ok(End::of("unsupported"));
    }
    let now = || jsonc::s(&timefmt::iso(timefmt::now(), false));
    let bytes = |b: &[u8]| Val::Str(PStr::bytes(b));
    let source = jsonc::obj(vec![
        ("plugin", Val::Str(rc.ctx.brand.clone())),
        ("kind", jsonc::s("checkpoint")),
        ("nonce", bytes(opt.value("nonce").unwrap_or_default())),
    ]);
    let mut f = vec![
        ("schema", jsonc::s(queue::ADD_SCHEMA)),
        ("client_id", jsonc::s(&cid)),
        ("session", bytes(sid)),
        ("asked_at", now()),
        ("source", source),
    ];
    f.append(&mut d.fields());
    let json = jsonc::encode_bytes(&jsonc::obj(f));
    if json.len() > queue::ADD_MAX {
        return Ok(End::naming("invalid", "draft-size"));
    }
    let lane = lane_name(rc);
    let r = queue::add(prog, sid, &cid, lane.as_deref(), json, BUDGET_MS);
    if r.result == "unsupported" {
        let _ = queue::put_unsupported(rc, &cmd);
    }
    if let Some(ledger) = ledger_path(rc) {
        let row = jsonc::obj(vec![
            ("client_id", jsonc::s(&cid)),
            ("result", jsonc::s(r.result)),
            ("id", r.id.clone().unwrap_or(Val::Null)),
            ("ts", now()),
        ]);
        let _ = crate::corelib::log::append(&ledger, &row);
    }
    Ok(End {
        result: r.result,
        what: r.id.as_ref().and_then(util::plain),
        exit: Some(r.exit),
    })
}

/// The draft on stdin, one byte past the cap at most; empty when it cannot be read.
fn stdin_draft() -> Vec<u8> {
    let mut raw = Vec::new();
    let max = queue::ADD_MAX as u64 + 1;
    match std::io::stdin().lock().take(max).read_to_end(&mut raw) {
        Ok(_) => raw,
        Err(_) => Vec::new(),
    }
}

/// The secret rules over every text: the id of the first HARD rule that hit (nothing may be sent),
/// else None with every WARN hit replaced. A rule that gave no answer is a hit of its class.
fn clean(rc: &mut RunCtx, d: &mut Draft) -> Result<Option<Val>, Stop> {
    let mut hard = None;
    for t in d.texts() {
        let hits = rc.scan(&text(t))?;
        let first = hits.into_iter().find(|h| h.class == "HARD");
        hard = hard.or(first.map(|h| h.id));
    }
    if hard.is_some() {
        return Ok(hard);
    }
    for t in d.texts() {
        let was = text(t);
        if rc.scan(&was)?.is_empty() {
            continue;
        }
        let (red, hits) = rc.redact(&was, Some(&["WARN"]))?;
        if !hits.is_empty() {
            *t = Val::Str(red);
        }
    }
    // a mark can take the closing `?`: it comes back
    let q = text(&d.question);
    if !asks(&q) {
        d.question = Val::Str(util::cat(&[&util::trim_end(&q), &PStr::ascii("?")]));
    }
    Ok(None)
}
