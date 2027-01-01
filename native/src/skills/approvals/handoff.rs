//! handoff: the approvals of a handoff as `measure <handoff>` lists them (approvals.pm `handoff_lines`):
//! only an own handoff's checked lines that are still as publish recorded them carry.

use super::carry::own_relation;
use super::denied::Key;
use super::records::{
    Forms, Line, checked_ids, empty_row, record_of, section_lines, section_unread, verify_checked,
};
use super::summary::{ASK_FIRST, count, report};
use super::{Ap, CALLS, Entry, Row, UNREAD};
use crate::corelib::{session_path, util};
use crate::jsonc::PStr;
use crate::skills::denied;
use crate::skills::perl::{S, fmt, join, losing, s, take_failure, take_lost};
use crate::skills::sctx::Sctx;
use crate::skills::store::{Doc, read_doc};
use crate::skills::sutil;
use crate::testkit::{Builtin, Ctx, Tv};
use std::collections::{BTreeMap, HashMap};

/// approvals::handoff_lines: the lines, and the fields of the `approvals_carry` row; none of both when the
/// spec knows no approvals.
///
/// Not as in Perl: when a pattern cannot be run, no line is listed as checked; the answer is that the
/// approvals could not be checked. An approval whose check wanted an answer git did not give (its time limit,
/// a signal) is listed as unchecked, and so is each one of a section that is not read (mod.rs).
pub fn handoff_lines(c: &mut Sctx, d: &Doc, sid: Option<&PStr>) -> (Vec<S>, Option<Row>) {
    take_failure();
    let out = lines_of(c, d, sid);
    if take_failure().is_some() {
        let why = "Approvals: could not be checked (the check failed). Ask the user before acting on any approval the handoff records.";
        return (vec![s(why)], None);
    }
    out
}

fn lines_of(c: &mut Sctx, d: &Doc, sid: Option<&PStr>) -> (Vec<S>, Option<Row>) {
    let forms = Forms::of(&c.rc);
    if !forms.enabled {
        return (Vec::new(), None);
    }
    let lines = S(d.parsed.body.clone()).lines();
    let own: Vec<&S> = section_lines(&lines)
        .into_iter()
        .map(|i| &lines[i])
        .collect();
    let own: Vec<&S> = own.into_iter().filter(|l| !forms.tagged(l)).collect();
    let mut e: Vec<Line> = own.iter().filter_map(|l| forms.line(l)).collect();
    let rec = record_of(c, d);
    let ids = checked_ids(d.parsed.get("approvals_checked"));
    // a checked id carries only when its line matches the hash publish recorded
    let (ok, unverified) = verify_checked(&forms, d, rec.as_ref(), &ids);
    // own lines that are context only
    let mut context: BTreeMap<S, &'static str> = BTreeMap::new();
    if forms.context_enabled {
        let plugin = d.parsed.is("requested_by", "plugin");
        let label = if plugin {
            "plugin handoff"
        } else {
            "written as context"
        };
        for x in own.iter().filter_map(|l| forms.context(l)) {
            context.entry(x.e.id).or_insert(label);
        }
        // in a file the plugin asked for only a line publish put back from the own chain carries
        let left = |x: &&Line| plugin && !(ok.contains(&x.e.id) && x.e.standing);
        for x in e.iter().filter(left) {
            context.entry(x.e.id.clone()).or_insert(label);
        }
    }
    let line = match own_relation(c, d, sid) {
        Ok(line) => line,
        Err(_) if e.is_empty() && context.is_empty() => {
            return (vec![s("Approvals (checked): none")], Some(empty_row()));
        }
        Err(why) => {
            let l = fmt("Approvals (checked): none ({}: context only)", &[&why]);
            return (vec![l], Some(empty_row()));
        }
    };
    let rec = rec.unwrap_or_default();
    let mut n: HashMap<S, usize> = HashMap::new();
    for x in &e {
        *n.entry(x.e.id.clone()).or_default() += 1;
    }
    e.retain(|x| ok.contains(&x.e.id) && n[&x.e.id] == 1 && !context.contains_key(&x.e.id));
    let mut cand: Vec<Entry> = e.into_iter().map(|x| x.e).collect();
    for x in &mut cand {
        x.origin = rec.origins.get(&x.id).copied();
        x.words = rec.words.contains(&x.id);
    }
    // every session on the own line from the reader to the writer: a refusal in any of them counts
    let mut read: Vec<(Option<PStr>, PStr)> = Vec::new();
    if !cand.is_empty() {
        let roots: Vec<&[u8]> = c.read_roots().into_iter().map(|r| &r.b[..]).collect();
        let here = sutil::cwd();
        let cwds: Vec<&PStr> = d
            .parsed
            .get("worktree")
            .into_iter()
            .chain([&here])
            .collect();
        for x in d.parsed.get("session_id").into_iter().chain(&line) {
            let seen = read.iter().any(|(_, y)| util::eq(x, y));
            if !x.b.is_empty() && !seen {
                let p = session_path::transcript_path(Some(&roots), &x.b, &cwds);
                read.push((p, x.clone()));
            }
        }
    }
    let there = |p: &Option<PStr>| p.as_ref().is_some_and(sutil::is_file);
    let unread = read.iter().filter(|(p, _)| !there(p)).count();
    let ap = Ap::new(&mut c.rc, sutil::cwd());
    let doubt = section_unread(&lines);
    if doubt {
        ap.nothing_stands();
    }
    let mut keys: Vec<Key> = Vec::new();
    if !cand.is_empty() && forms.denied_enabled {
        // as in Perl, the refusals that could be read count, and the check goes on
        keys = read
            .iter()
            .filter_map(|(p, x)| Some(denied::denied_calls(&p.as_ref()?.b, &x.b).l))
            .flatten()
            .map(|call| ap.deny_key(&call))
            .collect();
    }
    let (mut ok, mut unsure, mut refused) = (Vec::new(), Vec::new(), Vec::new());
    for mut x in cand {
        let (hit, lost_there) = losing(|| ap.denied(&x, &keys));
        // the gate, which `report` asks for once more: without git's answer one could be missed
        let (c, lost_gate) = losing(|| ap.classes(&x));
        // `report` lists a gate it finds all the same, and leaves out a used approval: neither carries
        let safe = c.gate.is_some() || x.words && c.loose || x.used && !x.standing;
        if hit {
            refused.push(x);
        } else if doubt && !ap.never(&x) {
            x.asks = Some(UNREAD.into());
            unsure.push(x);
        } else if (lost_there || lost_gate) && !safe {
            let refused = lost_there && keys.iter().any(|k| k.unread);
            x.asks = Some(if refused { CALLS } else { "git gave no answer" }.into());
            unsure.push(x);
        } else {
            ok.push(x);
        }
    }
    let (mut out, mut row) = report(&ap, "handoff", &ok, &unsure, &refused);
    // every approval that rests on a lost answer is among the unchecked ones
    take_lost();
    if unread > 0 {
        row.insert("denied_unread", count(unread));
    }
    let asks = context.len();
    let mut bad = context;
    bad.extend(unverified.iter().map(|(k, v)| (k.clone(), *v)));
    if !bad.is_empty() {
        let mut l: Vec<(&S, &&str)> = bad.iter().collect();
        l.sort_by_key(|(id, _)| super::records::id_number(id));
        let l: Vec<S> = l
            .into_iter()
            .map(|(id, why)| fmt("{} ({})", &[id, &s(why)]))
            .collect();
        let l = join(", ", &l);
        out.push(fmt(
            "Approvals (context only, re-ask): {}{}",
            &[&l, &s(ASK_FIRST)],
        ));
        if !unverified.is_empty() {
            row.insert("unverified", count(unverified.len()));
        }
        if asks > 0 {
            row.insert("context", count(asks));
        }
    }
    (out, Some(row))
}

/// `__test handoff_lines`: in `{"handoff": P, "sid": S}`, out the lines between two newlines; the row is
/// logged (tests/cmd_publish.rs).
pub const BUILTIN: Builtin = Builtin {
    name: "handoff_lines",
    run: answer,
};

fn answer(_: &Ctx, line: &Tv) -> Result<Tv, String> {
    let word = |k: &str| {
        let v = line.get(k).and_then(Tv::as_str);
        v.map(|v| util::text(v.as_bytes())).ok_or(format!("no {k}"))
    };
    let mut c = Sctx::new("measure", &[]).map_err(|e| format!("{e:?}"))?;
    let id = c.resolve_sid(Some(&word("sid")?));
    let d = read_doc(&word("handoff")?).ok_or("no handoff")?;
    let (l, row) = handoff_lines(&mut c, &d, Some(&id.sid));
    if let Some(row) = row {
        c.log("approvals_carry", row.into_iter().collect());
    }
    Ok(Tv::text(&join("\n", &l).0.b))
}
