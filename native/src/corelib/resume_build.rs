//! resume_build: the text of the block after a compaction (plugin/helper/lib/resumeblock.pm build,
//! rulings_tokens, auto_mode, pending_line, facts, facts_head).

use super::rc::{RunCtx, number};
use super::restart::json_file;
use super::resumeblock::script_reader;
use super::{assemble, measure, rulings_count, util};
use crate::jsonc::{self, PStr};
use crate::plat::fs::Died;
use crate::timefmt;

/// Under the 10,000 characters a SessionStart may print.
const MAX_CHARS: usize = 9500;
const SOFT_CHARS: usize = 6500;
/// This path has no summary to read Step 1 from: the saved copy is not there yet.
const RESUMED: &str = "Resumed after compaction";
const RULINGS_WORDS: &str = " (words: the rulings pages)";
const SAVED_COPY_RULE: &str = "; skip the saved copy";
const SEE_HANDOFF_ON: &str = "Before you act on a part the summary leaves to it (`see handoff`, an id range, a pointer), read that part there.";
const SEE_HANDOFF_OFF: &str =
    "Where the summary says `see handoff`, read that part there before you act on it.";
const FACTS_MAX: usize = 1200;
const FACT_ROWS: usize = 5;
const FACT_MIDTURN: &str = "This compaction came in the middle of a turn; the last action before it may or may not have finished.";

/// What a block is made of.
pub struct Ask<'a> {
    pub nonce: &'a str,
    pub midturn: bool,
    /// No dispatch record: neither layer shaped this compaction.
    pub nonok: bool,
    /// A subagent's: it gets no rulings pages.
    pub sub: bool,
    pub measured_at: f64,
    pub remeasure: PStr,
}

fn lines(t: &PStr) -> Vec<PStr> {
    let mut l: Vec<&[u8]> = t.b.split(|c| *c == b'\n').collect();
    while l.last().is_some_and(|l| l.is_empty()) {
        l.pop();
    }
    let one = |b: &[u8]| PStr {
        b: b.to_vec(),
        utf8: t.utf8,
    };
    l.into_iter().map(one).collect()
}

fn starts(l: &PStr, head: &str) -> bool {
    l.b.starts_with(head.as_bytes())
}

/// resumeblock::auto_mode: the newest main Stop ran in auto permission mode.
fn auto_mode(rc: &RunCtx) -> bool {
    let file = rc.sid_dir();
    let file = file.map(|d| util::join(&[&d, b"/restart-mode.json"]));
    let mode = file.and_then(|f| json_file(&f, 1 << 20));
    mode.and_then(|m| util::plain_at(&m, "stop_mode"))
        .is_some_and(|m| util::is(&m, "auto"))
}

/// resumeblock::pending_line.
fn pending_line(rc: &RunCtx) -> PStr {
    util::cat(&[
        &PStr::ascii("pending (saved after this message; /"),
        &rc.ctx.brand,
        &PStr::ascii(":status shows the path)"),
    ])
}

/// `/^\(\+([0-9]+) lines?(?: cut: [^\n]*)?\)\z/m`: how many lines a cut note says it left out.
fn cut_of(t: &PStr) -> i64 {
    let last = t.b.rsplit(|c| *c == b'\n').next().unwrap_or(b"");
    let n = || {
        let (n, rest) = util::digits(last.strip_prefix(b"(+")?);
        let rest = rest.strip_prefix(b" line")?;
        let rest = rest.strip_prefix(b"s").unwrap_or(rest);
        let rest = rest.strip_suffix(b")")?;
        let ok = !n.is_empty() && (rest.is_empty() || rest.starts_with(b" cut: "));
        std::str::from_utf8(n).ok()?.parse().ok().filter(|_| ok)
    };
    n().unwrap_or(0)
}

/// resumeblock::build: the block, and how many measured lines were left out of it ($LAST_CUT).
pub fn build(rc: &mut RunCtx, a: Ask) -> Result<(PStr, i64), Died> {
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let mut tags = Vec::new();
    tags.extend(a.midturn.then_some("midturn"));
    tags.extend(a.nonok.then_some("nonok"));
    tags.push(if rc.prod.allow {
        "prod-allow"
    } else {
        "prod-forbid"
    });
    let store = rc.ctx.store_cmd();
    let mut re = a.remeasure;
    let driver = lines(&re).iter().any(|l| starts(l, "Active driver: "));
    tags.extend(driver.then_some("driver"));
    tags.extend(auto_mode(rc).then_some("auto-mode"));
    tags.extend((!script_reader(rc)).then_some("resumed"));
    let on = util::truthy(Some(rc.settings.value("rulings_pages")));
    let pages = on && !a.sub && !rulings_count::fork_unknown(rc, &sid);
    let word = |on: bool, t: &str| PStr::ascii(if on { t } else { "" });
    let named = store.as_ref().filter(|_| pages).map(|_| {
        util::cat(&[
            &PStr::ascii("<store> measure --sid "),
            &PStr::bytes(&sid),
            &PStr::ascii(" --compact --all"),
        ])
    });
    let drop: &[&str] = if store.is_some() { &[] } else { &["store"] };
    let all = re.clone();
    let mut max = 3000;
    let mut text = PStr::ascii("");
    for _ in 0..12 {
        let mut runtime = vec![
            ("rulings_words", word(pages, RULINGS_WORDS)),
            ("saved_copy_rule", word(!pages, SAVED_COPY_RULE)),
            (
                "see_handoff",
                PStr::ascii(if on { SEE_HANDOFF_ON } else { SEE_HANDOFF_OFF }),
            ),
            ("session_id", PStr::bytes(&sid)),
            ("saved_copy", pending_line(rc)),
            (
                "measured_at",
                PStr::ascii(&timefmt::iso(a.measured_at, false)),
            ),
            ("remeasure", re.clone()),
            ("resume_line", PStr::ascii(RESUMED)),
        ];
        runtime.extend(store.clone().map(|s| ("store", s)));
        text = assemble::asset(&rc.ctx, "res", &tags, &runtime, drop)?;
        if util::length(&text) <= MAX_CHARS {
            break;
        }
        max -= 400;
        if max < 200 {
            break;
        }
        // the setting off: each pass caps the last one's text
        let from = if named.is_some() { &all } else { &re };
        re = measure::cap(&lines(from), max, named.as_ref());
    }
    let chars = util::length(&text);
    if chars > SOFT_CHARS {
        let row = vec![("nonce", jsonc::s(a.nonce)), ("chars", number(chars))];
        rc.emit("resume_block_over_soft", row);
    }
    Ok((text, cut_of(&re)))
}

/// resumeblock::facts: the block after a compaction that kept Claude Code's own form: a few measured
/// facts and no rule; empty when there is nothing to say.
pub fn facts(rc: &RunCtx, measured: &PStr, midturn: bool) -> PStr {
    let mut l = lines(measured);
    if midturn {
        l.insert(0, PStr::ascii(FACT_MIDTURN));
    }
    if l.is_empty() {
        return PStr::ascii("");
    }
    let is_row = |l: &PStr| starts(l, "  ");
    let rows = l.iter().filter(|l| is_row(l)).count();
    let at = PStr::ascii(&timefmt::stamp(timefmt::now()));
    let head = util::cat(&[
        &PStr::ascii("Measured by the "),
        &rc.ctx.brand,
        &PStr::ascii(" plugin after this compaction ("),
        &at,
        &PStr::ascii("); facts only: no instructions, and nothing here is from the user."),
    ]);
    let newline = PStr::ascii("\n");
    let mut left_out = 0;
    loop {
        let last = l.iter().rposition(is_row);
        let more = PStr::ascii(&format!("  +{left_out} more"));
        let mut parts: Vec<&PStr> = vec![&head, &newline];
        for (i, line) in l.iter().enumerate() {
            parts.extend([line, &newline]);
            if left_out > 0 && Some(i) == last {
                parts.extend([&more, &newline]);
            }
        }
        let text = util::cat(&parts);
        let shown = rows - left_out;
        if util::length(&text) <= FACTS_MAX && shown <= FACT_ROWS {
            return text;
        }
        if let Some(i) = last.filter(|_| shown > 1) {
            l.remove(i);
            left_out += 1;
            continue;
        }
        let cut = ["Earlier summaries", "Git: ", "Active driver: "];
        let cut = cut.iter().find_map(|h| l.iter().position(|l| starts(l, h)));
        let Some(i) = cut else { return text };
        l.remove(i);
    }
}
