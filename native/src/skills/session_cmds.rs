//! session_cmds: `lane adopt`, `pin` and `receipt` (plugin/helper/lib/skills/session_cmds.pm).

use super::approvals::carry::{claim_found, claim_path};
use super::approvals::handoff::handoff_lines;
use super::cli::{self, End, Opts};
use super::perl::S;
use super::sctx::{self, Identity, Sctx};
use super::sutil::{self, abs_or, glue};
use super::{
    core, core_calls, core_queue, live, pins, stamp, stamps, store, store_lists, workfacts,
};
use crate::corelib::{lock_view, util};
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

/// `pin --sid S --resumed-from PATH [--lane ID]`: this session writes in the bucket of the handoff it
/// resumed. Resuming an ended session's newest handoff also makes this session its successor: that claims
/// the other session and prints its checked approvals, which is Perl's until those readers are here
/// (skills/approvals), so such a call goes to Perl before anything is written.
pub fn pin(argv: &[OsString]) -> i32 {
    cli::main("pin", |out| {
        let o = cli::opts("pin", None, argv)?;
        if let Some(a) = o.rest().first() {
            return Err(stamp::unexpected(a));
        }
        let from = o.text("resumed-from").filter(|p| !p.b.is_empty());
        let from = from.ok_or_else(|| End::usage("--resumed-from PATH"))?;
        let mut c = Sctx::new("pin", &[])?;
        let id = c.resolve_sid(o.text("sid"));
        if id.degraded == Some("no-session-id") {
            return Err(End::refuse("no-session"));
        }
        if let Some(why) = core::roots_check(&c) {
            return Err(End::refuse(why));
        }
        let p = sutil::abs_path(from).filter(sutil::is_file);
        let p = p.ok_or_else(|| End::refuse("not-found"))?;
        // a handoff in the old root can be resumed too; the pin names its bucket under the store root
        let root = abs_or(&c.root);
        let mut roots = c.read_roots().into_iter().map(abs_or);
        let from = roots.find(|r| store_lists::under(&p, r).is_some());
        let from = from.ok_or_else(|| End::refuse("not-under-root"))?;
        let lane = o.text("lane").filter(|l| !sutil::unset_value(Some(l)));
        if lane.is_some_and(|l| !S(l.clone()).m(ADOPT_RE, "")) {
            return Err(End::refuse("lane-id"));
        }
        let mut bucket = store::bucket_of(&p);
        let rel = store_lists::under(&bucket, &from).unwrap_or_else(|| bucket.clone());
        if !util::eq(&from, &root) {
            bucket = glue(&[&root, &"/", &rel]);
        }
        // no run on Windows has shown yet that a predecessor whose process cannot be read counts as running:
        // a call that would lend its approvals goes to Perl there, while nothing is written
        let settled = cfg!(windows).then(|| link_of(&c, &id, &p));
        if matches!(settled, Some(Link::Ready(_))) {
            return Err(End::Perl);
        }
        let w = workfacts::where_is(&sutil::cwd());
        let text = |p: &PStr| Val::Str(p.clone());
        let done = pins::pin_update(&mut c, &id.sid, |mut pin| {
            pins::set(&mut pin, "bucket", text(&rel));
            pins::set(&mut pin, "bucket_path", text(&bucket));
            pins::set(&mut pin, "bucket_source", jsonc::s("pin"));
            pins::set(&mut pin, "resumed_from", text(&p));
            if let Some(w) = &w.worktree {
                pins::set(&mut pin, "worktree", text(w));
            }
            if let Some(l) = lane {
                pins::set(&mut pin, "lane", text(l));
            }
            pin
        })?;
        if done.is_err() {
            // a lock no later call can take over by itself: its path, the holder's pid and the way out
            let lock = glue(&[&pins::pin_path(&c, &id.sid), &".lock"]);
            let b = lock_view::blocker(&lock);
            let b = b.map(|b| glue(&[&b, &"; then run the same command again"]));
            let b = b.into_iter().collect();
            return Err(End::refuse_with("pin-locked", b));
        }
        out.say(&glue(&[&"pinned ", &rel]));
        match link_once(settled, || link_resume(&c, &id, &p)) {
            Link::Own => {}
            Link::None(why) => out.say_str(&format!("relation: other (not linked: {why})")),
            Link::Ready(_) => {
                // the approvals that carry now stand in the place of what measure said before
                out.say_str("relation: successor (handoff-resume)");
                if let Some(d) = store::read_doc(&p) {
                    let (lines, _) = handoff_lines(&mut c, &d, Some(&id.sid));
                    lines.iter().for_each(|l| out.say(&l.0));
                }
            }
        }
        Ok(0)
    })
}

/// What resuming a handoff makes of its session.
#[derive(Clone, Debug, PartialEq)]
enum Link {
    /// It is this session, or one of its chain already.
    Own,
    /// No link, and why.
    None(String),
    /// Everything holds for a link to this session but the claim on it, which [`link_resume`] makes.
    Ready(PStr),
}

/// The answer taken before the pin was written, where one was (Windows), else the one `make` gives. The records
/// can change in between: a second look could find that a link holds by then, and write it here.
fn link_once(settled: Option<Link>, make: impl FnOnce() -> Link) -> Link {
    settled.unwrap_or_else(make)
}

/// `link_resume`: the handoff's session is claimed for this one by exclusive create, then the lineage link is
/// written; [`Link::Ready`]: it is linked. Fail closed: another session's claim, in either root, makes none.
fn link_resume(c: &Sctx, id: &Identity, p: &PStr) -> Link {
    let none = |why: &str| Link::None(why.to_string());
    let ps = match link_of(c, id, p) {
        Link::Ready(ps) => ps,
        l => return l,
    };
    let reason = ("lineage_reason", jsonc::s("handoff-resume"));
    let line = |l: Vec<(&str, Val)>| glue(&[&stamps::json_encode(&jsonc::map(l)), &"\n"]);
    let own = claim_path(c, &ps);
    // a claim in the old root holds as one in the store root does; a new one goes to the store root
    let prior = claim_found(c, &ps);
    let made = if prior.as_ref().is_some_and(|p| !util::eq(p, &own)) {
        false
    } else {
        let text = line(vec![
            ("session_id", Val::Str(id.sid.clone())),
            reason.clone(),
            ("ts", jsonc::s(&stamps::iso_local(None))),
        ]);
        let made = sutil::mkdir_p(&sutil::dirname(&own))
            .and_then(|()| sutil::write_excl(&own, &text, 0o600));
        match made {
            Ok(made) => made,
            Err(_) => return none("claim failed"),
        }
    };
    if !made {
        let by = sutil::read_object(&prior.unwrap_or(own));
        let by = by.and_then(|c| sutil::str_at(&c, "session_id"));
        if by.is_none_or(|by| !util::eq(&by, &id.sid)) {
            return none("claimed by another session");
        }
    }
    let lineage = glue(&[&c.root, &"/.sessions/", &id.sid, &".lineage.json"]);
    let text = line(vec![("previous_session_id", Val::Str(ps.clone())), reason]);
    match sutil::write_excl(&lineage, &text, 0o600) {
        Ok(true) => Link::Ready(ps),
        _ => none("this session has a lineage link"),
    }
}

/// skills::session_cmds::link_resume up to the claim: every rule there that only reads.
fn link_of(c: &Sctx, id: &Identity, p: &PStr) -> Link {
    let none = |why: &str| Link::None(why.to_string());
    let Some(d) = store::read_doc(p) else {
        return none("unreadable");
    };
    let ps = d.parsed.get("session_id").cloned();
    let ps = ps.unwrap_or_else(|| PStr::ascii(""));
    let chain = c.chain(&id.sid, 3);
    if util::eq(&ps, &id.sid) || chain.iter().any(|l| util::eq(&l.sid, &ps)) {
        return Link::Own;
    }
    if !sctx::valid_sid(&ps) {
        return none("no session id");
    }
    if !store_lists::is_handoff(&d) {
        return none("not a handoff");
    }
    if store_lists::is_export(&d) {
        return none("a repository export");
    }
    if store_lists::imported(&d) {
        return none("an imported copy");
    }
    let int = store_lists::integrity(c, &d, true);
    if int.integrity != "ok" {
        return none(&format!("integrity {}", int.integrity));
    }
    if id.degraded.is_some() {
        return none("identity degraded");
    }
    if c.lineage_of(&id.sid).is_some() {
        return none("this session has a lineage link");
    }
    let all = c.records(None);
    let of = |live: bool, sid: &PStr| {
        let l = all.iter().filter(|r| r.live == live);
        let l = l.filter(|r| util::eq(&live::sid_of(r), sid));
        l.collect::<Vec<_>>()
    };
    let mine = of(true, &id.sid);
    if mine.is_empty() {
        return none("no start record");
    }
    for r in mine {
        let src = util::plain_at(&r.data, "source").map(S);
        if !src
            .as_ref()
            .is_some_and(|s| *s == *"startup" || *s == *"resume")
        {
            let word = src.filter(|s| s.m(r"\A[a-z-]{1,16}\z", ""));
            let word = word.unwrap_or_else(|| S::from("unknown"));
            return none(&format!(
                "started as {}",
                String::from_utf8_lossy(&word.0.b)
            ));
        }
    }
    if !core_calls::session_ended(&c.rc, &ps) {
        return none("predecessor not ended");
    }
    let cleared = |r: &&sctx::Record| {
        let why = sutil::str_at(&r.data, "reason");
        why.is_some_and(|w| util::is(&w, "clear"))
    };
    if of(false, &ps).iter().any(cleared) {
        return none("predecessor cleared");
    }
    if !newest_of(c, &ps, &d) {
        return none("not the newest");
    }
    Link::Ready(ps)
}

/// skills::session_cmds::_newest_of: no other handoff of this session in the store is as new; one with no
/// date that reads counts as newer.
fn newest_of(c: &Sctx, ps: &PStr, d: &store::Doc) -> bool {
    /// How much of a file is read for its frontmatter.
    const FM_READ_MAX: usize = 4096;
    let Some(t) = d.epoch else { return false };
    let mine = abs_or(&d.path);
    let repos = store_lists::read_repos(c).into_iter();
    let files = repos
        .flat_map(|(root, repo)| store_lists::buckets(&root, &repo))
        .flat_map(|b| stamps::files_ending(&b, ".md"));
    for path in files.filter(|p| !util::eq(&abs_or(p), &mine)) {
        let head = sutil::read_text(&path, Some(FM_READ_MAX));
        let Some(head) = head.filter(|h| h.b.starts_with(b"---")) else {
            continue;
        };
        let whole = S(head.clone()).m(r"\n---[ \t]*(?:\n|\z)", "");
        let fm = if whole {
            Some(store::parse(&head))
        } else {
            store::read_doc(&path).map(|d| d.parsed)
        };
        let theirs = |f: &store::Parsed| {
            let sid = f.get("session_id").is_some_and(|s| util::eq(s, ps));
            let imported = f.get("imported_from").is_some_and(|v| !v.b.is_empty());
            sid && f.is("kind", "handoff") && !imported
        };
        let Some(fm) = fm.filter(theirs) else {
            continue;
        };
        let e = fm.get("date").and_then(sutil::iso_to_epoch);
        if e.is_none_or(|e| e >= t) {
            return false;
        }
    }
    true
}

const RELATIONS: [&str; 4] = ["same-session", "successor", "other", "unselected"];

/// `/\A[0-9]{1,4}\z/`: a count is ASCII digits (PF-4), where Perl's `\d` takes any script's.
fn count(v: &PStr) -> bool {
    crate::args::ascii_count(&v.b, 4)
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
            let c = kv.cap(r"\A(carried|used|asked)=([0-9]{1,4})\z", "");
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
        let c = kv.cap(r"\A([A-Za-z-]{1,24})=([0-9]{1,4})\z", "");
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

#[cfg(test)]
mod tests {
    use super::*;

    /// On Windows the look before the pin decides: no link is made after it.
    #[test]
    fn a_settled_link_is_not_made() {
        let none = || Link::None("no start record".into());
        for l in [none(), Link::Own] {
            assert_eq!(link_once(Some(l.clone()), || panic!("made")), l);
        }
        let ready = || Link::Ready(PStr::ascii("x"));
        assert_eq!(link_once(None, ready), ready());
    }
}
