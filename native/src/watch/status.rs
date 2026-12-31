//! watch/status: the watcher's lines in `status` (plugin/helper/lib/watch/status.pm, whose comments have
//! the rules): the one-line verdict, the open alerts of this session and the last 7 days' counts by rule.
//! Fixed texts, ids and counts only; never content. Nothing is written.
//!
//! Both take the context `Ctx::bare` makes, as watch.pm's `status_lines` and `verdict_line` do.

use super::alerts::{self, load_existing};
use super::ctx::Ctx;
use super::hook::sid_ok;
use super::io::{self, find, parse_iso, text_at, word_at};
use super::rules::join_rollup;
use super::spec::Spec;
use crate::corelib::rc::RunCtx;
use crate::corelib::status::{is_saved, join_copies};
use crate::corelib::util;
use crate::jsonc::Val;
use crate::plat::fs;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// $SHOW: the alerts listed.
const SHOW: usize = 10;
/// $STASH_SIDS.
const STASH_SIDS: usize = 5;
/// @RULINGS_RULES: the rules named first in the verdict.
const RULINGS_RULES: [&[u8]; 3] = [b"A-09", b"A-30", b"A-31"];
/// The tail `last_row_ts` reads.
const TAIL: usize = 8192;

fn plural(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// `$r->{key} // $default`.
fn or(r: &Val, key: &str, default: &str) -> Vec<u8> {
    match r.get(key) {
        None | Some(Val::Null) => default.into(),
        Some(_) => word_at(r, key),
    }
}

/// The parts as one line of bytes.
fn line(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

/// `(stat)[9]`, when it is at or after `cut`.
fn recent(path: &[u8], cut: f64) -> bool {
    mtime(path).is_some_and(|t| t as f64 >= cut)
}

fn mtime(path: &[u8]) -> Option<i64> {
    let m = std::fs::metadata(fs::path(path)).ok()?;
    #[cfg(unix)]
    return Some(std::os::unix::fs::MetadataExt::mtime(&m));
    #[cfg(windows)]
    return Some(crate::timefmt::filetime_to_epoch(
        std::os::windows::fs::MetadataExt::last_write_time(&m),
    ));
}

/// A row written at or after `cut`.
fn since(r: &Val, cut: f64) -> bool {
    text_at(r, "ts")
        .and_then(|t| parse_iso(&t))
        .is_some_and(|t| t >= cut)
}

/// `-f $p && !-l $p`.
fn own_file(p: &[u8]) -> bool {
    std::fs::symlink_metadata(fs::path(p)).is_ok_and(|m| m.is_file())
}

fn in_watch(ctx: &Ctx, name: &[u8]) -> Vec<u8> {
    util::join(&[&ctx.watch, b"/", name])
}

/// The alerts of one log that are not closed.
fn open_alerts(path: &[u8]) -> Vec<Val> {
    let (rows, closed) = alerts::split_rows(&io::read_jsonl(path, Some(&alerts::log_line)).0);
    let open = |r: &Val| !closed.contains_key(&word_at(r, "alert_id"));
    rows.into_iter().filter(open).collect()
}

/// watch.pm `status_lines`.
pub fn lines(rc: &RunCtx, ctx: &mut Ctx) -> Vec<Vec<u8>> {
    if !ctx.watcher_on() {
        return vec![b"Watcher: off".to_vec()];
    }
    let mut out: Vec<Vec<u8>> = vec![
        b"Watcher: shadow; alerts are shown here only (Stop delivery waits for a delivery probe), but A-30 and \
          A-31, shown once at a Stop too"
            .to_vec(),
    ];
    if ctx.settings.watcher_unknown {
        out.push(b"Watcher: the watcher setting is not true or false; it counts as true".to_vec());
    }
    if let Some(why) = ctx.refused(rc) {
        out.push(format!("Watcher: writes nothing ({why})").into());
    }
    if sid_ok(ctx.sid.as_deref()) {
        out.extend(session_lines(ctx));
    }
    out.push(week_line(ctx));
    out.extend(superseded_line(ctx));
    out.extend(stash_line(ctx));
    let last = last_row_ts(ctx).unwrap_or_else(|| b"none".to_vec());
    out.push(line(&[b"Last watcher row: ", &last]));
    out
}

/// This session's open alerts, the gravest first, and its size conflicts.
fn session_lines(ctx: &Ctx) -> Vec<Vec<u8>> {
    let mut rows = load_existing(ctx, None).open;
    let severity = |r: &Val| or(r, "severity", "info");
    let rank = |r: &Val| match severity(r).as_slice() {
        b"critical" => 0,
        b"warn" => 1,
        b"info" => 2,
        _ => 3,
    };
    rows.sort_by(|a, b| {
        rank(a)
            .cmp(&rank(b))
            .then_with(|| word_at(a, "ts").cmp(&word_at(b, "ts")))
    });
    let of = |n: usize| rows.iter().filter(|r| rank(r) == n).count();
    let mut out: Vec<Vec<u8>> = vec![
        format!(
            "Alerts this session: {} (critical {}, warn {}, info {})",
            rows.len(),
            of(0),
            of(1),
            of(2)
        )
        .into(),
    ];
    let spec = Spec::load(ctx);
    out.extend(rows.iter().take(SHOW).map(|r| {
        // alerts::text_for: a rule with no text is named
        let rule = word_at(r, "rule");
        let text = std::str::from_utf8(&rule).ok();
        let text = text.and_then(|n| spec.alert_text(n)).unwrap_or(rule);
        line(&[
            b"  ",
            &severity(r),
            b" ",
            &or(r, "rule", "?"),
            b" ",
            &word_at(r, "alert_id"),
            b": ",
            &text,
        ])
    }));
    if rows.len() > SHOW {
        out.push(format!("  (+{} more)", rows.len() - SHOW).into());
    }
    let p = ctx.in_dir(b"compactions.jsonl");
    if own_file(&p) {
        let n = join_rollup(&io::read_jsonl(&p, None).0).2;
        if n > 0 {
            out.push(
                format!(
                    "Compaction size join conflicts this session: {n} (the rollup value is kept)"
                )
                .into(),
            );
        }
    }
    out
}

/// What a verdict counts.
#[derive(Default)]
struct Seen {
    alerts: Vec<Val>,
    rolls: Vec<Val>,
}

/// watch.pm `verdict_line`: `ok` only when every compaction has its copy and no critical or warn alert is
/// open; of this session, or without a session id of the store's last 7 days. None while the watcher is off.
pub fn verdict(ctx: &Ctx) -> Option<Vec<u8>> {
    if !ctx.watcher_on() {
        return None;
    }
    let (mut seen, scope) = (Seen::default(), scope(ctx));
    match ctx.sid.as_deref().filter(|s| sid_ok(Some(s))) {
        Some(sid) => {
            seen.alerts = load_existing(ctx, None).open;
            let rows = rollup_rows(&ctx.in_dir(b"compactions.jsonl"));
            seen.rolls = with_copies(ctx, sid, rows);
        }
        None => store_week(ctx, &mut seen),
    }
    let mut open: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    for r in &seen.alerts {
        if matches!(word_at(r, "severity").as_slice(), b"critical" | b"warn") {
            *open.entry(or(r, "rule", "?")).or_default() += 1;
        }
    }
    let n: usize = open.values().sum();
    let is_there = |r: &&Val| text_at(r, "copy").is_some_and(|c| is_saved(&c));
    let all = seen.rolls.len();
    let saved = seen.rolls.iter().filter(is_there).count();
    let pointers = |r: &&Val| util::truthy(r.get("pointer"));
    let ptr = seen.rolls.iter().filter(pointers).count();
    let mut copies = if all > 0 {
        format!("{saved}/{all} compactions saved {scope}")
    } else {
        format!("no compactions {scope}")
    };
    if ptr > 0 {
        let what = if ptr == 1 { "a pointer" } else { "pointers" };
        copies += &format!(" ({ptr} as {what}, without the summary text)");
    }
    if n == 0 {
        let word = if saved == all { "ok" } else { "attention" };
        return Some(format!("{word}: {copies}, no open alerts").into());
    }
    let rulings: Vec<&[u8]> = RULINGS_RULES
        .into_iter()
        .filter(|r| open.contains_key(*r))
        .collect();
    let lead = if rulings.is_empty() {
        Vec::new()
    } else {
        line(&[b"rulings at risk (", &rulings.join(&b", "[..]), b"); "])
    };
    let rules: Vec<&[u8]> = open.keys().map(Vec::as_slice).collect();
    Some(line(&[
        b"attention: ",
        &lead,
        format!("{n} open alert{} (", plural(n)).as_bytes(),
        &rules.join(&b", "[..]),
        b"); ",
        copies.as_bytes(),
    ]))
}

fn scope(ctx: &Ctx) -> &'static str {
    if sid_ok(ctx.sid.as_deref()) {
        "this session"
    } else {
        "in the last 7 days"
    }
}

fn week_ago(ctx: &Ctx) -> f64 {
    ctx.now - 7.0 * 86400.0
}

/// The store's alerts and compactions of the last 7 days.
fn store_week(ctx: &Ctx, seen: &mut Seen) {
    let cut = week_ago(ctx);
    for f in util::list_dir(&ctx.watch) {
        let p = in_watch(ctx, &f);
        if f.ends_with(b".alerts.jsonl") {
            if recent(&p, cut) {
                let open = open_alerts(&p).into_iter().filter(|r| since(r, cut));
                seen.alerts.extend(open);
            }
        } else if sid_ok(Some(&f)) && fs::path(&p).is_dir() {
            // by the stream's own time: the folder's changes only when an entry is added
            let p = util::join(&[&p, b"/compactions.jsonl"]);
            if recent(&p, cut) {
                let mut rows = rollup_rows(&p);
                rows.retain(|r| since(r, cut));
                seen.rolls.extend(with_copies(ctx, &f, rows));
            }
        }
    }
}

/// `_with_copies`: the rows with what their session's `copy` rows say of each one's file.
fn with_copies(ctx: &Ctx, sid: &[u8], mut rolls: Vec<Val>) -> Vec<Val> {
    let f = in_watch(ctx, &[sid, b".classic.jsonl"].concat());
    if !rolls.is_empty() && fs::path(&f).is_file() {
        let copy = |l: &[u8]| io::has_ev(l, |ev| ev == b"copy");
        join_copies(&mut rolls, &io::read_jsonl(&f, Some(&copy)).0);
    }
    rolls
}

/// `_rollup_rows`: a stream's main and unattributed compactions, precomputed ones left out, one per
/// compaction: the last row of a nonce counts, a row without one for itself.
fn rollup_rows(p: &[u8]) -> Vec<Val> {
    if !own_file(p) {
        return Vec::new();
    }
    let mut out: Vec<(Option<Vec<u8>>, Val)> = Vec::new();
    for r in io::read_jsonl(p, None).0 {
        if or(&r, "ev", "compaction") != b"compaction"
            || !matches!(word_at(&r, "actor").as_slice(), b"main" | b"unattributed")
        {
            continue;
        }
        let list = matches!(r.get("precomputed"), Some(Val::Arr(_) | Val::Map(_)));
        if !list && util::truthy(r.get("precomputed")) {
            continue;
        }
        let nonce = text_at(&r, "nonce").filter(|n| !n.is_empty() && n != b"none");
        let same = |o: &&mut (Option<Vec<u8>>, Val)| nonce.is_some() && o.0 == nonce;
        match out.iter_mut().find(same) {
            Some(slot) => slot.1 = r,
            None => out.push((nonce, r)),
        }
    }
    out.into_iter().map(|(_, r)| r).collect()
}

/// `[0-9]+-[0-9]+\.(?:live|ended)-([0-9A-Za-z-]{1,8})\.json`: the session of a process record.
fn record_sid8(name: &[u8]) -> Option<&[u8]> {
    let (a, rest) = util::digits(name);
    let (b, rest) = util::digits(rest.strip_prefix(b"-")?);
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let ends = [&b".live-"[..], b".ended-"];
    let rest = ends.iter().find_map(|e| rest.strip_prefix(*e))?;
    let s = rest.strip_suffix(b".json")?;
    let ok =
        (1..=8).contains(&s.len()) && s.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-');
    ok.then_some(s)
}

/// `stash_lines`: the open stashes no other session can finish, as their session left no process record.
fn stash_line(ctx: &Ctx) -> Option<Vec<u8>> {
    let records = util::list_dir(&util::join(&[&ctx.root, b"/.sessions/by-pid"]));
    let known: HashSet<&[u8]> = records.iter().filter_map(|f| record_sid8(f)).collect();
    let own = ctx.sid.as_deref().unwrap_or(b"");
    let mut sids: Vec<Vec<u8>> = Vec::new();
    for sid in util::list_dir(&ctx.watch) {
        if !sid_ok(Some(&sid)) || sid == own || known.contains(&sid[..8]) {
            continue;
        }
        let names = util::list_dir(&in_watch(ctx, &[&sid[..], b"/pending"].concat()));
        // a kept `*.mismatch.md` is no open stash
        if names
            .iter()
            .any(|n| n.ends_with(b".post.md") || n.ends_with(b".mod.md"))
        {
            sids.push(sid[..8].to_vec());
        }
    }
    let n = sids.len();
    let shown: Vec<&[u8]> = sids.iter().take(STASH_SIDS).map(Vec::as_slice).collect();
    let more = if n > STASH_SIDS {
        format!(", +{} more", n - STASH_SIDS)
    } else {
        String::new()
    };
    let head = format!(
        "Stashes no other session can finish (their session left no process record): {n} session{} (",
        plural(n)
    );
    (n > 0).then(|| {
        line(&[
            head.as_bytes(),
            &shown.join(&b", "[..]),
            more.as_bytes(),
            b")",
        ])
    })
}

/// `week_counts`: the open alerts of the last 7 days by rule, store-wide.
fn week_line(ctx: &Ctx) -> Vec<u8> {
    let cut = week_ago(ctx);
    let mut rules: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    let mut sessions = 0;
    for f in util::list_dir(&ctx.watch) {
        let p = in_watch(ctx, &f);
        if f.len() <= b".alerts.jsonl".len() || !f.ends_with(b".alerts.jsonl") || !recent(&p, cut) {
            continue;
        }
        let rows: Vec<Val> = open_alerts(&p)
            .into_iter()
            .filter(|r| since(r, cut))
            .collect();
        sessions += usize::from(!rows.is_empty());
        for r in &rows {
            *rules.entry(or(r, "rule", "?")).or_default() += 1;
        }
    }
    if rules.is_empty() {
        return b"Alerts, last 7 days: none".to_vec();
    }
    let each: Vec<Vec<u8>> = rules
        .iter()
        .map(|(r, n)| line(&[r, format!(" {n}").as_bytes()]))
        .collect();
    line(&[
        b"Alerts, last 7 days: ",
        &each.join(&b", "[..]),
        format!(" ({sessions} sessions)").as_bytes(),
    ])
}

/// ` rule changed in N.N.N` at the end of a closing's reason: the version's three numbers and its text.
fn changed_in(reason: &[u8]) -> Option<([u64; 3], String)> {
    const WORDS: &[u8] = b"rule changed in ";
    let at = reason.windows(WORDS.len()).rposition(|w| w == WORDS)?;
    let v = std::str::from_utf8(&reason[at + WORDS.len()..]).ok()?;
    let parts: Vec<&str> = v.split('.').collect();
    let mut n = [0; 3];
    if parts.len() != 3 {
        return None;
    }
    for (slot, p) in n.iter_mut().zip(&parts) {
        if p.is_empty() || !p.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        *slot = p.parse().unwrap_or(u64::MAX);
    }
    Some((n, v.into()))
}

/// `superseded_lines`: the alerts closed as superseded in the last 7 days, and the versions the closing
/// reasons name.
fn superseded_line(ctx: &Ctx) -> Option<Vec<u8>> {
    let cut = week_ago(ctx);
    let mut ids: HashSet<Vec<u8>> = HashSet::new();
    let mut versions = BTreeSet::new();
    for f in util::list_dir(&ctx.watch) {
        let p = in_watch(ctx, &f);
        if !f.ends_with(b".alerts.jsonl") || !recent(&p, cut) {
            continue;
        }
        let closed = |l: &[u8]| io::has_ev(l, |ev| ev == b"alert_closed");
        for r in io::read_jsonl(&p, Some(&closed)).0 {
            let reason = word_at(&r, "reason");
            let Some(id) = text_at(&r, "alert_id").filter(|_| {
                word_at(&r, "ev") == b"alert_closed"
                    && reason.starts_with(b"superseded:")
                    && since(&r, cut)
            }) else {
                continue;
            };
            ids.insert(line(&[&f, b"/", &id]));
            versions.extend(changed_in(&reason));
        }
    }
    let v: Vec<String> = versions.into_iter().map(|(_, t)| t).collect();
    let by = if v.is_empty() {
        "an update".to_string()
    } else {
        v.join(" or ")
    };
    let n = ids.len();
    (n > 0).then(|| {
        format!("Alerts closed as superseded (the rule changed in {by}; rows kept): {n}").into()
    })
}

/// `last_row_ts`: the time of the last row in the newest hook log of the store.
fn last_row_ts(ctx: &Ctx) -> Option<Vec<u8>> {
    let mut best: Option<(i64, Vec<u8>)> = None;
    for f in util::list_dir(&ctx.watch) {
        if !f.ends_with(b".classic.jsonl") {
            continue;
        }
        let p = in_watch(ctx, &f);
        if let Some(t) = mtime(&p)
            && best.as_ref().is_none_or(|(b, _)| t > *b)
        {
            best = Some((t, p));
        }
    }
    let raw = fs::read_file(&best?.1, None)?;
    let tail = &raw[raw.len().saturating_sub(TAIL)..];
    let mut rows = tail.split(|c| *c == b'\n').rev();
    let row = rows.find(|l| find(l, b"\"ts\"").is_some())?;
    // the first `"ts":"(..)"` whose value is a time's characters, 10 to 40 of them
    const KEY: &[u8] = b"\"ts\":\"";
    let mut at = 0;
    while let Some(i) = find(&row[at..], KEY) {
        let v = &row[at + i + KEY.len()..];
        let time = |c: &u8| c.is_ascii_digit() || b"T:.+-".contains(c);
        let n = v.iter().take_while(|c| time(c)).count();
        if (10..=40).contains(&n) && v.get(n) == Some(&b'"') {
            return Some(v[..n].to_vec());
        }
        at += i + 1;
    }
    None
}
