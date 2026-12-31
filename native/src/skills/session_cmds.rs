//! session_cmds: `lane adopt` and `receipt` (plugin/helper/lib/skills/session_cmds.pm).

use super::cli::{self, End, Opts};
use super::perl::S;
use super::sctx::Sctx;
use super::sutil::{self, abs_or, glue};
use super::{core_calls, core_queue, stamp, store_lists};
use crate::corelib::util;
use crate::jsonc::{self, PStr, Val};
use crate::proc::run::configured;
use std::ffi::OsString;

/// $ADOPT_RE.
const ADOPT_RE: &str = r"\Alane:[A-Za-z0-9._\/-]+\z";
const LANE_RE: &str = r"(?:lane|auto):[A-Za-z0-9._\/-]+";
const WHOLE_LANE_RE: &str = r"\A(?:lane|auto):[A-Za-z0-9._\/-]+\z";

fn refused(parts: &[&dyn sutil::Part]) -> End {
    End::Refused {
        why: glue(parts),
        after: Vec::new(),
    }
}

/// `lane adopt --lane ID [--if-free]`: the lane the queue binds this session to. It never adds or answers
/// anything.
pub fn lane(argv: &[OsString]) -> i32 {
    cli::main("lane", |out| {
        let o = cli::opts("lane", None, argv)?;
        if !matches!(o.rest(), [w] if util::is(w, "adopt")) {
            return Err(End::usage("lane adopt --lane ID [--if-free]"));
        }
        let mut c = Sctx::new("lane", &[])?;
        let cmd = c.setting_text("queue_cmd");
        let Some(cmd) = cmd.filter(|v| !sutil::unset_value(Some(v))) else {
            out.say_str("queue: off");
            return Ok(0);
        };
        let lane = o.text("lane").filter(|l| !l.b.is_empty());
        let lane = S(lane.ok_or_else(|| End::usage("--lane ID"))?.clone());
        if !lane.m(ADOPT_RE, "") {
            return Err(End::refuse("lane-id (only lane: ids are adopted)"));
        }
        let Some(prog) = configured(&cmd.b) else {
            return Err(End::refuse("queue degraded (not-executable)"));
        };
        c.resolve_sid(None);
        let mut argv = vec![
            prog,
            "adopt".into(),
            "--lane".into(),
            util::os_word(&lane.0.b),
        ];
        if o.flag("if-free") {
            argv.push("--if-free".into());
        }
        if core_queue::must_exist(&c.rc, &cmd) {
            argv.push("--must-exist".into());
        }
        let r = core_calls::queue_call(&argv, 5000);
        if r.timed_out {
            return Err(End::refuse("queue-timeout"));
        }
        let text = S(r.out);
        let first = text.lines().into_iter().find(|l| l.m(r"\S", ""));
        let first = first.unwrap_or_default();
        let first = first.with_all(r"[\x00-\x1f\x7f-\x9f]", "", "").head(200);
        if r.rc != 0 {
            return Err(adopt_refusal(r.rc, &first));
        }
        let bound = first.cap(LANE_RE, "").map(|m| m.s(0)).or_else(|| {
            let d = sutil::json_decode(&text.0.b).filter(util::is_hash)?;
            let l = S(util::plain_at(&d, "lane")?);
            l.m(WHOLE_LANE_RE, "").then_some(l)
        });
        let Some(bound) = bound else {
            return Err(End::refuse("queue answer names no lane"));
        };
        out.say(&glue(&[&"lane: ", &bound.0]));
        if bound != lane {
            out.say(&glue(&[
                &"mismatch: asked for ",
                &lane.0,
                &"; nothing queued",
            ]));
        }
        Ok(0)
    })
}

/// A refusal of `adopt` by its exit code, its holder as the tool printed it.
fn adopt_refusal(code: i32, first: &S) -> End {
    let kind = match code {
        3 => "held",
        4 => "no-lane",
        6 => "error",
        2 => "unsupported",
        n => return End::refuse(&format!("queue exit {n}")),
    };
    let mut why = PStr::ascii(kind);
    if code == 3 {
        let holder = first.cap(r"\bholder=([A-Za-z0-9._:-]{1,64})(?=\s|\z)", "");
        let by = first.cap(r"\bkind=(process|heartbeat)(?=\s|\z)", "");
        for (k, m) in [(" holder=", holder), (" kind=", by)] {
            if let Some(m) = m {
                why = glue(&[&why, &k, &m.s(1).0]);
            }
        }
    }
    refused(&[&why])
}

const RELATIONS: [&str; 4] = ["same-session", "successor", "other", "unselected"];

/// `/\A\d{1,4}\z/`.
fn count(v: &PStr) -> bool {
    S(v.clone()).m(r"\A\d{1,4}\z", "")
}

/// `0 + $v`.
fn number(v: &PStr) -> Val {
    Val::Num(jsonc::perl_num_from_literal(&String::from_utf8_lossy(&v.b)))
}

/// `receipt`: one resume_receipt row of counts and fixed words; it prints nothing.
pub fn receipt(argv: &[OsString]) -> i32 {
    cli::main("receipt", |_| {
        let o = cli::opts("receipt", None, argv)?;
        if let Some(a) = o.rest().first() {
            return Err(stamp::unexpected(a));
        }
        let relation = o.text("relation");
        if !relation.is_some_and(|r| RELATIONS.iter().any(|x| util::is(r, x))) {
            let why = format!("--relation {}", RELATIONS.join("|"));
            return Err(End::usage(&why));
        }
        let tier = o.text("tier");
        if !tier.is_some_and(|t| matches!(&t.b[..], b"T1" | b"T2" | b"T3")) {
            return Err(End::usage("--tier T1|T2|T3"));
        }
        for k in ["calls", "questions"] {
            if !o.text(k).is_some_and(count) {
                return Err(End::usage(&format!("--{k} N")));
            }
        }
        for k in ["cmds-asked", "cmds-run"] {
            if o.text(k).is_some_and(|v| !count(v)) {
                return Err(End::usage(&format!("--{k} N")));
            }
        }
        let approvals = approvals(&o)?;
        let drift = tokens(o.text("drift"))?;
        let bg = background(o.text("bg"))?;
        let adopt = tokens(o.text("adopt"))?.into_iter().next();
        let mut c = Sctx::new("receipt", &[])?;
        c.resolve_sid(None);
        let given = |k: &str| o.text(k).map_or(Val::Null, number);
        let text = |v: Option<&PStr>| v.map_or(Val::Null, |v| Val::Str(v.clone()));
        let mut row = vec![
            ("handoff", Val::Str(place(&c, o.text("handoff")))),
            ("relation", text(relation)),
            ("tier", text(tier)),
            ("calls", given("calls")),
            ("drift", Val::Arr(drift.into_iter().map(Val::Str).collect())),
            ("bg", Val::Map(bg)),
            ("questions", given("questions")),
            ("adopt", adopt.map_or_else(|| jsonc::s("none"), Val::Str)),
            ("cmds_asked", given("cmds-asked")),
            ("cmds_run", given("cmds-run")),
        ];
        row.extend(approvals);
        c.log("resume_receipt", row);
        Ok(0)
    })
}

/// The handoff's path below its read root; `external` for one outside.
fn place(c: &Sctx, h: Option<&PStr>) -> PStr {
    let Some(h) = h.filter(|h| !h.b.is_empty() && h.b != b"none") else {
        return PStr::ascii("none");
    };
    let p = abs_or(h);
    let mut roots = c.read_roots().into_iter();
    let rel = roots.find_map(|r| store_lists::under(&p, &abs_or(r)));
    rel.unwrap_or_else(|| PStr::ascii("external"))
}

/// `--approvals carried=n,used=n,asked=n`: null without it, 0 for `none` and for a count not named.
fn approvals(o: &Opts) -> Result<Vec<(&'static str, Val)>, End> {
    const COLS: [(&str, &str); 3] = [
        ("carried", "approvals_carried"),
        ("used", "approvals_used"),
        ("asked", "approvals_asked"),
    ];
    let Some(v) = o.text("approvals").map(|v| S(v.clone())) else {
        return Ok(COLS.map(|(_, k)| (k, Val::Null)).to_vec());
    };
    let mut l = COLS.map(|(name, k)| (name, k, None));
    if !v.m(r"\A(?:none|-)?\z", "") {
        for kv in v.split(",", "") {
            let c = kv.cap(r"\A(carried|used|asked)=(\d{1,4})\z", "");
            let slot = c.and_then(|c| {
                let slot = l.iter_mut().find(|(n, _, v)| c.s(1) == *n && v.is_none())?;
                slot.2 = Some(number(&c.s(2).0));
                Some(())
            });
            slot.ok_or_else(|| End::usage("--approvals carried=n,used=n,asked=n"))?;
        }
    }
    let zero = || number(&PStr::ascii("0"));
    Ok(l.map(|(_, k, v)| (k, v.unwrap_or_else(zero))).to_vec())
}

/// `--bg status=count,...`.
fn background(v: Option<&PStr>) -> Result<Vec<(PStr, Val)>, End> {
    let mut out: Vec<(PStr, Val)> = Vec::new();
    for kv in v.map_or(Vec::new(), |v| S(v.clone()).split(",", "")) {
        if kv.is_empty() || kv.m(r"\A(?:none|-)\z", "") {
            continue;
        }
        let c = kv.cap(r"\A([A-Za-z-]{1,24})=(\d{1,4})\z", "");
        let c = c.ok_or_else(|| End::usage("--bg status=count,…"))?;
        let k = PStr::bytes(&c.s(1).0.b.to_ascii_uppercase());
        let n = number(&c.s(2).0);
        match out.iter_mut().find(|(o, _)| util::eq(o, &k)) {
            Some(slot) => slot.1 = n,
            None => out.push((k, n)),
        }
    }
    Ok(out)
}

/// skills::session_cmds::_tokens: a list of fixed words, in small letters.
fn tokens(v: Option<&PStr>) -> Result<Vec<PStr>, End> {
    let mut out = Vec::new();
    for x in v.map_or(Vec::new(), |v| S(v.clone()).split(",", "")) {
        let x = S(util::trim(&x.0));
        if x.is_empty() || x.m(r"\A(?:none|-)\z", "") {
            continue;
        }
        if !x.m(r"\A[a-z0-9][a-z0-9_:-]{0,31}\z", "i") {
            return Err(End::Usage(glue(&[&"bad token '", &x.0, &"'"])));
        }
        out.push(x.lc().0);
    }
    Ok(out)
}
