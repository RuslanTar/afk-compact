//! checkpoint: the facts kept before a compaction (plugin/helper/lib/checkpoint.pm): the inventory, git,
//! this session's GSD lines, the queue's lane and the evidence sweep, each within what is left of one
//! budget; one JSON line of at most 6 KB, also written once to
//! `<watch>/<sid>/checkpoint/<nonce>.json`.

use super::git::{self, Measure, Status, Where};
use super::gsd::{self, Hash, cat, int, list_of, map, object};
use super::measure::{self, Evidence, Given};
use super::queue::{self, Lane};
use super::rc::{RunCtx, number};
use super::sweep::{self, Swept};
use super::{bucket, sidecar, util};
use crate::args::Stop;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::timefmt;

const JSON_MAX: usize = 6 * 1024;

/// What a checkpoint is asked.
pub struct Ask<'a> {
    pub nonce: &'a [u8],
    pub budget_ms: i64,
    /// With the measured block.
    pub measured: bool,
    pub cwd: Option<&'a [u8]>,
    pub transcript: Option<&'a [u8]>,
}

/// checkpoint::_shrink_json: the lists lose their last entries, one list after the other, then the
/// measured block goes.
fn shrink(o: &mut Val) -> Vec<u8> {
    let mut j = jsonc::encode_bytes(o);
    for k in ["evidence_map", "inventory", "gsd"] {
        while j.len() > JSON_MAX && !o.at(k).items().is_empty() {
            let mut l = o.at(k).items().to_vec();
            l.pop();
            o.set(k, Val::Arr(l));
            j = jsonc::encode_bytes(o);
        }
    }
    if j.len() > JSON_MAX {
        o.set("measured_block", Val::Null);
        j = jsonc::encode_bytes(o);
    }
    j
}

/// The newest sidecar slot's tasks and crons, and whether each output exists.
fn inventory(slot: Option<&Val>) -> Result<Vec<Val>, String> {
    let Some(slot) = slot else {
        return Ok(Vec::new());
    };
    let mut l = Vec::new();
    for t in list_of(slot.at("tasks"))? {
        let t = object(t)?;
        let mut r = map(vec![
            ("id", t.at("id").clone()),
            ("kind", t.at("type").clone()),
            ("status", t.at("status").clone()),
        ]);
        let out = t.at("output_path");
        if out.defined() {
            r.set("output", out.clone());
            let there = fs::path(&out.text().b).exists();
            r.set("exists", Val::Bool(there));
        }
        l.push(r);
    }
    for c in list_of(slot.at("crons"))? {
        l.push(map(vec![
            ("id", c.clone()),
            ("kind", jsonc::s("cron")),
            ("status", jsonc::s("scheduled")),
        ]));
    }
    Ok(l)
}

fn git_facts(g: &Measure) -> Val {
    match g.status {
        Status::Ok => map(vec![
            ("branch", g.branch.clone().map_or(Val::Null, Val::Str)),
            (
                "head",
                g.head
                    .as_deref()
                    .map_or(Val::Null, |h| Val::Str(PStr::bytes(h))),
            ),
            ("count", number(g.count)),
            ("ahead", int(g.ahead as i64)),
            ("behind", int(g.behind as i64)),
        ]),
        Status::Timeout => jsonc::s("not measured (timeout)"),
        s => jsonc::s(s.label()),
    }
}

/// The sweep's rows as the measured block and the evidence map read them.
fn evidence(sw: &Swept) -> Vec<Evidence> {
    let row = |r: &super::evidence::Row| Evidence {
        origin: r.origin.clone().unwrap_or_else(|| PStr::ascii("")),
        copy: r.copy.clone(),
        status: PStr::ascii(r.status.label()),
    };
    sw.rows.iter().map(row).collect()
}

/// checkpoint::run: the JSON line.
pub fn run(rc: &mut RunCtx, a: &Ask) -> Result<Vec<u8>, Stop> {
    util::trace("checkpoint");
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let t0 = timefmt::clock_ms();
    let deadline = t0 + a.budget_ms;
    let left = |cap: i64| (deadline - timefmt::clock_ms()).min(cap).max(0);
    let mut ms: Vec<(&str, Val)> = Vec::new();
    let mut timeouts: Vec<Val> = Vec::new();
    let sid_dir = rc.sid_dir();

    let mut s0 = timefmt::clock_ms();
    let mut lap = |name: &'static str, ms: &mut Vec<(&str, Val)>| {
        let now = timefmt::clock_ms();
        ms.push((name, int(now - s0)));
        s0 = now;
    };
    let slot = sid_dir.as_deref().and_then(sidecar::newest);
    let inv = inventory(slot.as_ref())?;
    lap("inventory", &mut ms);

    let g = if left(2000) > 50 {
        git::measure(&git::Host, a.cwd, Some(left(2000)))
    } else {
        Measure {
            status: Status::Timeout,
            ..Measure::default()
        }
    };
    if g.status == Status::Timeout {
        timeouts.push(jsonc::s("git"));
    }
    lap("git", &mut ms);

    // this session's own GSD line and driver line, never the worktree's STATE.md alone
    let at = if g.status == Status::Ok {
        git::where_is(&git::Host, a.cwd, left(2000).unsigned_abs())
    } else {
        Where::default()
    };
    let top = at.toplevel.clone();
    let scan_ms = left(gsd::SCAN_MS);
    let gsd = measure::gsd_session(rc, a.cwd, top.as_deref(), a.transcript, scan_ms);
    if gsd.status == "timeout" {
        timeouts.push(jsonc::s("gsd"));
    }
    lap("gsd", &mut ms);

    let mut lane = None;
    let cmd = rc.settings.text("queue_cmd");
    if !cmd.b.is_empty() {
        let l = if left(5000) > 50 {
            queue::lane(rc, &sid, &cmd, left(5000).unsigned_abs(), false)
        } else {
            Lane::Timeout
        };
        if l == Lane::Timeout {
            timeouts.push(jsonc::s("lane"));
        }
        let why = match l {
            Lane::Timeout => Some("timeout"),
            Lane::Unknown { why, silent } if !silent => Some(why),
            _ => None,
        };
        if let Some(why) = why {
            rc.emit("lane_unknown", vec![("why", jsonc::s(why))]);
        }
        lane = Some(l);
    }
    lap("lane", &mut ms);

    // the sweep claims swept/<nonce6>
    let place = bucket::resolve(rc, &sid, a.cwd, None, at.in_git.then_some(at))?;
    let stem = cat!(
        timefmt::file_stamp(timefmt::now()),
        "_",
        PStr::bytes(&sid[..sid.len().min(8)]),
        "-",
        PStr::bytes(&a.nonce[..6])
    );
    let sw = (left(8000) > 50).then(|| {
        let ask = sweep::Ask {
            id6: &a.nonce[..6],
            nonce: Some(a.nonce),
            stem,
            transcript: a.transcript,
            budget_ms: Some(left(8000)),
            bucket: Some(&place.path),
        };
        sweep::run(rc, &ask)
    });
    lap("evidence", &mut ms);
    let rows = sw.as_ref().map(evidence).unwrap_or_default();
    let found = rows.iter().filter(|r| !util::is(&r.status, "missing"));
    let shown = found.take(8).map(|r| {
        let copy = r.copy.as_ref().map(|c| Val::Str(util::abbrev(&c.b)));
        map(vec![
            ("origin", Val::Str(r.origin.clone())),
            ("copy", copy.unwrap_or(Val::Null)),
            ("status", Val::Str(r.status.clone())),
        ])
    });
    let evidence_map = Val::Arr(shown.collect());
    let lines = gsd.lines.iter().cloned().map(Val::Str).collect();
    let git = git_facts(&g);

    let mut block = Val::Null;
    if a.measured {
        let given = Given {
            git: Some(g),
            lane: lane.clone(),
            worktree: top,
            gsd: Some(gsd),
            evidence: Some(rows),
            max: Some(measure::MAX - 40),
            quiet: true,
            ..Given::default()
        };
        let facts = measure::compact(rc, a.cwd, Some(a.nonce), given)?;
        let head = timefmt::iso(timefmt::now(), false);
        let mut l = vec![PStr::ascii(&format!("Measured facts ({head}):"))];
        l.extend(util::split(&facts.b, b'\n').into_iter().map(|x| PStr {
            b: x.to_vec(),
            utf8: facts.utf8,
        }));
        let text = measure::cap(&l, measure::MAX, None);
        measure::shown(rc, &text);
        block = Val::Str(text);
    }
    ms.push(("total", int(timefmt::clock_ms() - t0)));
    let ms = jsonc::obj(ms);
    let named = lane.as_ref().and_then(Lane::named);
    let queued = named.and_then(|n| n.queued_line.clone());
    let measured = block.defined();
    let mut o = map(vec![
        ("measured_block", block),
        (
            "lane",
            named.map_or(Val::Null, |n| Val::Str(n.lane.clone())),
        ),
        ("queued_line", queued.map_or(Val::Null, Val::Str)),
        ("gsd", Val::Arr(lines)),
        ("git", git),
        ("inventory", Val::Arr(inv)),
        ("evidence_map", evidence_map),
        ("checkpoint_ms", ms.clone()),
        ("timeouts", Val::Arr(timeouts.clone())),
        // the helper's own reading of the consent key
        (
            "consent",
            jsonc::obj(vec![("unattended_prod_reads", jsonc::s(rc.prod.reads()))]),
        ),
    ]);
    let json = shrink(&mut o);
    // the row counts what the cut left
    let count = o.at("inventory").items().len();
    if let Some(d) = &sid_dir {
        let file = util::join(&[d, b"/checkpoint/", a.nonce, b".json"]);
        let _ = crate::lock::write_excl(&file, &[&json[..], b"\n"].concat(), 0o600);
    }
    let totals = sw.as_ref().map(|s| s.totals).unwrap_or_default();
    let evidence = map(vec![
        ("copied", number(totals.copied)),
        ("redacted", number(totals.redacted)),
        ("withheld", number(totals.withheld)),
        ("ref_only", number(totals.ref_only)),
        ("dup", number(totals.dup)),
    ]);
    rc.emit(
        "checkpoint",
        vec![
            ("nonce", Val::Str(PStr::bytes(a.nonce))),
            ("checkpoint_ms", ms),
            ("timeouts", Val::Arr(timeouts)),
            ("evidence", evidence),
            ("measured", Val::Bool(measured)),
            ("inventory", number(count)),
        ],
    );
    Ok(json)
}
