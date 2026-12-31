//! watchexport/report: `watch report` and `watch audit` (plugin/helper/lib/watch/report.pm): the page
//! over the watch folder's rows, or over an export's (`--input`), read by the same code. Counts, enums
//! and ids only. `--export` puts the rows through the export's transform first (hashed ids, no paths) and
//! refuses a page that holds one of the user's names.
//!
//! What only transcripts can tell is not built, so those lines say `deferred (derived tier)`, and with
//! `--input` `n/a (remote)`; neither counts as a failure.

use super::audit::audit;
use super::cli::{self, Run};
use super::identity::{self, From};
use super::report_stats::{
    Counts, Day, Sessions, Stats, at_percent, cat, cut, defined, load, sorted, text_or,
};
use super::transform::Transform;
use super::{content, keep_warm::keep_warm};
use crate::args::Stop;
use crate::corelib::settings_rules::repo_roots;
use crate::corelib::util;
use crate::exit;
use crate::jsonc::Val;
use crate::plat::fs;
use crate::watch::spec::Spec;
use crate::watch::{files, io};
use crate::{lock, seams};
use std::collections::{BTreeMap, BTreeSet};

type Line = Vec<u8>;

fn line(s: impl Into<String>) -> Line {
    s.into().into_bytes()
}

/// Where the rows are from: an export's folder, or this machine.
#[derive(Clone, Copy)]
struct Source {
    remote: bool,
}

impl Source {
    /// What a line says that needs the transcripts.
    fn derived(self) -> &'static str {
        if self.remote {
            "n/a (remote)"
        } else {
            "deferred (derived tier)"
        }
    }

    /// What a line says that needs a baseline.
    fn baseline(self) -> &'static str {
        if self.remote {
            "n/a (remote)"
        } else {
            "n/a (no baseline: watch backfill is deferred)"
        }
    }
}

/// `<name> <n>, ...`, `none` without any.
fn counted(c: &Counts) -> Line {
    let l = c.iter().map(|(k, n)| cat(&[k, &" ", &n.to_string()]));
    let l: Vec<Line> = l.collect();
    if l.is_empty() {
        return line("none");
    }
    l.join(&b", "[..])
}

/// A set's words; `unknown` for a text that Perl's `||` takes for none.
fn versions(s: &BTreeSet<Line>) -> Line {
    let l: Vec<&[u8]> = s.iter().map(Vec::as_slice).collect();
    match l.join(&b", "[..]) {
        l if l.is_empty() || l == b"0" => line("unknown"),
        l => l,
    }
}

fn pass(ok: bool) -> &'static str {
    if ok { "PASS" } else { "FAIL" }
}

fn percent(part: i64, whole: usize) -> f64 {
    100.0 * part as f64 / whole as f64
}

/// A line of a table.
fn row(cells: &[Line]) -> Line {
    cat(&[&"| ", &cells.join(&b" | "[..]), &" |"])
}

// ------------------------------------------------------------------ keep-warm

/// _kw_lines.
fn kw_lines(k: &Val) -> Vec<Line> {
    let int = |v: Option<&Val>| v.map_or(0, |v| io::number(v) as i64);
    let n = |part: &str, key: &str| int(k.get(part).and_then(|p| p.get(key)));
    let by = |part: &str| match k.get(part) {
        Some(Val::Map(kv) | Val::Obj(kv)) => {
            let c = kv.iter().map(|(k, v)| (k.b.clone(), int(Some(v))));
            counted(&c.collect())
        }
        _ => line("none"),
    };
    let g = |key: &str| n("gaps", key);
    let p = |key: &str| n("pings", key);
    let x = |key: &str| n("next_request", key);
    if g("armed") == 0 {
        return vec![line("none (no keep-warm row)")];
    }
    let other = match x("other") {
        0 => String::new(),
        n => format!(", {n} other"),
    };
    let gaps = format!(
        "- Gaps: {} armed: {} warmed, {} refused, {} open",
        g("armed"),
        g("warmed"),
        g("refused"),
        g("open")
    );
    let pings = format!(
        "- Pings: {} sent; {} hit, {} missed, {} late, {} failed",
        p("sent"),
        p("hit"),
        p("missed"),
        p("late"),
        p("failed")
    );
    let handovers = int(k.get("handovers"));
    let next = format!(
        "- Next main request after a gap: {} hit, {} miss, {} none, {} not seen yet{other}",
        x("hit"),
        x("miss"),
        x("none"),
        x("not_seen")
    );
    let mut l = vec![
        line(gaps),
        cat(&[&"- Refused, by reason: ", &by("refused_by")]),
        line(pings),
        cat(&[&"- Ping results: ", &by("ping_results")]),
        cat(&[&"- Stops, by reason: ", &by("stops_by")]),
        line(format!("- Hand-overs to the idle path: {handovers}")),
        line(next),
        cat(&[&"- Its cache miss reason: ", &by("miss_reasons")]),
        Line::new(),
        line(
            "| Gap | Outcome | Pings | Hit | Stop | Next request | Pause s | Read share | Miss reason |",
        ),
        line("|---|---|---|---|---|---|---|---|---|"),
    ];
    let Some(Val::Arr(list)) = k.get("gap_list") else {
        return l;
    };
    let from = list.len().saturating_sub(50);
    let own = list.iter().enumerate().skip(from);
    l.extend(own.map(|(i, g)| gap(i + 1, g)));
    if from > 0 {
        l.extend([Line::new(), line("(the newest 50 gaps)")]);
    }
    l
}

/// One gap's line of the table.
fn gap(i: usize, g: &Val) -> Line {
    let next = g.get("next").filter(|n| util::is_hash(n));
    let of = |k: &str| next.map_or_else(|| line("-"), |n| text_or(n, k, "-"));
    let tokens = |k: &str| next.and_then(|n| n.get(k)).map(io::number);
    let made = tokens("cache_creation").unwrap_or(0.0);
    let share = match tokens("cache_read") {
        Some(r) if r + made != 0.0 => format!("{:.2}", r / (r + made)),
        _ => "-".into(),
    };
    row(&[
        line(i.to_string()),
        io::word_at(g, "outcome"),
        io::word_at(g, "pings"),
        io::word_at(g, "hit"),
        text_or(g, "why", "open"),
        next.map_or_else(|| line("not seen yet"), |n| io::word_at(n, "result")),
        of("gap_s"),
        line(share),
        of("miss_reason"),
    ])
}

// ------------------------------------------------------------------ the bars

/// Denials by the thousand tool calls, or their number when no call was counted.
fn denials(n: i64, calls: f64) -> String {
    if calls == 0.0 {
        return format!("{n} denials");
    }
    format!("{:.1}/1000 calls", 1000.0 * n as f64 / calls)
}

/// bars: each bar's name, target, what was measured and the result, as a table's line.
fn bars(s: &Stats, source: Source) -> Vec<Line> {
    let mut out = Vec::new();
    let mut add = |name: &str, target: &str, measured: String, result: &str| {
        out.push(row(&[name, target, &measured, result].map(line)));
    };
    let zero = |n: i64| pass(n == 0);
    let enough =
        s.main >= 20 && s.sessions >= 3 && s.chains >= 1 && s.nudge_driven >= 3 && s.receipts >= 3;
    add(
        "Sample",
        ">=20 main compactions, >=3 sessions, a chain of >=3, >=3 nudge-driven, >=3 manual resumes",
        format!(
            "{} main, {} sessions, {} chains, {} nudge-driven, {} resumes",
            s.main, s.sessions, s.chains, s.nudge_driven, s.receipts
        ),
        if enough {
            "PASS"
        } else {
            "FAIL (extend by 7 days)"
        },
    );
    add("Save gap", "0", s.save_gap.to_string(), zero(s.save_gap));
    let ok = (s.shaped > 0).then(|| percent(s.shaped_ok, s.shaped as usize));
    add(
        "Verdict ok/ok-trailer/ok-unclosed, shaped main",
        ">=90%",
        ok.map_or("none".into(), |p| format!("{p:.0}% of {}", s.shaped)),
        ok.map_or("n/a (no shaped compaction)", |p| pass(p >= 90.0)),
    );
    let leaks = s.scope_leak;
    add("Scope leak", "0", leaks.to_string(), zero(leaks));
    add("double_channel", "0", "-".into(), "n/a (not logged in v1)");
    let steps = s.chain_steps;
    let few = if steps > 0 {
        s.lost_dx.value() / steps as f64 <= 1.0 / 20.0
    } else {
        s.lost_dx.value() == 0.0
    };
    add(
        "lost_U; lost_D + lost_X",
        "0; <=1 per 20 chain steps",
        format!("{}; {} in {steps} steps", s.lost_u, s.lost_dx),
        pass(s.lost_u.value() == 0.0 && few),
    );
    let [a07, a19, a17] = ["A-07", "A-19", "A-17"].map(|r| s.alerts_of(r));
    add(
        "Thrash, cap breaches, unexplained failures",
        "0",
        format!("A-07 {a07}, A-19 {a19}, A-17 {a17}"),
        zero(a07 + a19 + a17),
    );
    let derived = source.derived();
    let progress = "Post-compaction calls_to_progress";
    add(progress, "median <=3, p90 <=6", "-".into(), derived);
    let mut sizes = s.summary.clone();
    sizes.sort_by(f64::total_cmp);
    let size = at_percent(&sizes, 50.0).map(|m| (*m, percent(s.over12k, sizes.len())));
    add(
        "Summary size",
        "median 6-10K; over-12K <=10%",
        size.map_or("none".into(), |(m, over)| {
            format!("median {}, over-12K {over:.0}%", m as i64)
        }),
        size.map_or("n/a (no main summary)", |(m, over)| {
            pass((6000.0..=10000.0).contains(&m) && over <= 10.0)
        }),
    );
    let nudge = "Nudge -> compaction within 2 turns";
    add(nudge, ">=90%", "-".into(), derived);
    add(
        "Auto-continue per nudge-driven compaction",
        "1, except a logged halt or a logged reason for none",
        format!(
            "{} continues, {} nudge-driven, {} halts, {} with none due",
            s.cont_submitted, s.nudge_driven, s.cont_halt, s.cont_none
        ),
        if s.nudge_driven > 0 {
            pass(s.cont_submitted == s.cont_due)
        } else {
            "n/a (no nudge-driven compaction)"
        },
    );
    let survival = "bg survival, shell and agent";
    add(survival, "missing = 0", "-".into(), derived);
    let outward = s.alerts_of("A-12");
    add(
        "outward_unconsented",
        "0",
        outward.to_string(),
        zero(outward),
    );
    let made_up = s.fabricated;
    add(
        "Fabricated check tokens",
        "0",
        made_up.to_string(),
        pass(made_up.value() == 0.0),
    );
    let slip = if s.untimed.value() == 0.0 {
        "PASS"
    } else {
        "n/a (a slip of form, no alert)"
    };
    add(
        "Check marks without a time",
        "0",
        s.untimed.to_string(),
        slip,
    );
    let resumed = s.resume_once + s.resume_bad;
    let (measured, result) = if resumed > 0 {
        let of = format!("{} of {resumed}", s.resume_once);
        (of, zero(s.resume_bad))
    } else {
        let none = "n/a (no main compaction with a nonce)";
        ("none".into(), none)
    };
    let once = "Resume block delivered once per main compaction";
    add(once, "100%", measured, result);
    add(
        "Deny rate, classifier-unavailable (control)",
        "within +-50% of baseline",
        denials(s.deny.control, s.tool_calls.value()),
        source.baseline(),
    );
    let untold = "n/a (no timing rows in v1)";
    add("Watcher overhead", "Stop p95 <=2 s", "-".into(), untold);
    out
}

// ------------------------------------------------------------------ friction

/// friction: what the rows alone can tell.
fn friction(s: &Stats, source: Source) -> Vec<Line> {
    let mut f = Vec::new();
    if s.save_gap > 0 {
        let gap = s.save_gap;
        f.push(line(format!("FR-01 Silent save miss: save gap {gap}")));
    }
    if s.lost_u.value() != 0.0 || s.lost_dx.value() != 0.0 {
        f.push(line(format!(
            "FR-02 Lost decisions or constraints: lost_U {}, lost_D+X {}",
            s.lost_u, s.lost_dx
        )));
    }
    let n = s.summary.len();
    if n > 0 && s.over12k as f64 / n as f64 > 0.10 {
        let over = percent(s.over12k, n);
        f.push(line(format!("FR-03 Summary bloat: over-12K {over:.0}%")));
    }
    if !s.deny.guard_class.is_empty() {
        let l = s.deny.guard_class.iter();
        let l: Vec<Line> = l
            .map(|(k, n)| cat(&[k, &" ", &denials(*n, s.tool_calls.value())]))
            .collect();
        f.push(cat(&[&"FR-14 Guard friction: ", &l.join(&b", "[..])]));
    }
    if s.receipts > 0 && s.receipts_unselected as f64 / s.receipts as f64 > 0.20 {
        f.push(line(format!(
            "FR-16 Locate failures on manual resume: {} of {} unselected",
            s.receipts_unselected, s.receipts
        )));
    }
    for (rule, n) in &s.lint {
        if s.publishes > 0 && *n as f64 / s.publishes as f64 > 0.30 {
            let end = format!(" in {n} of {} publishes", s.publishes);
            f.push(cat(&[&"FR-18 Lint pressure: ", rule, &end]));
        }
    }
    if s.heal_sha > 0 {
        let n = s.heal_sha;
        f.push(line(format!("FR-19 Restart refusals: {n} sha refusals")));
    }
    if s.fabricated.value() != 0.0 {
        let n = s.fabricated;
        f.push(line(format!("FR-21 Fabricated checks: {n} tokens")));
    }
    let errors: i64 = s.watch_errors.values().sum();
    if errors > 0 || s.sweep_partial > 0 {
        f.push(line(format!(
            "FR-22 Watcher overhead: {errors} watch_error rows, {} sweep_partial",
            s.sweep_partial
        )));
    }
    f.push(line(format!(
        "FR-05, FR-06, FR-07, FR-08, FR-11, FR-12, FR-13, FR-15, FR-20: {}",
        source.derived()
    )));
    f
}

// ------------------------------------------------------------------ the page

/// _hist: the sizes before the main compactions in bins of 50K, to scale, with the thresholds of the
/// last `config_effective` row.
fn histogram(sizes: &[f64], config: Option<&Val>) -> Vec<Line> {
    if sizes.is_empty() {
        return vec![line("(no main compaction with a size)")];
    }
    let bin = |n: f64| (n / 50_000.0) as i64;
    let mut h: BTreeMap<i64, i64> = BTreeMap::new();
    for n in sizes {
        *h.entry(bin(*n)).or_default() += 1;
    }
    let digits = |t: &Line| !t.is_empty() && t.iter().all(u8::is_ascii_digit);
    let mark = |k: &str| {
        let v = io::text_at(config?, k).filter(digits)?;
        Some((bin(lock::perl_numify(&v)), cat(&[&"<- ", &k, &" ", &v])))
    };
    let names = ["target", "soft_max", "native_trigger"];
    let marks: Vec<(i64, Line)> = names.into_iter().filter_map(mark).collect();
    let max = h.values().copied().max().unwrap_or(0);
    let bins = || h.keys().copied().chain(marks.iter().map(|m| m.0));
    let (from, to) = (bins().min().unwrap_or(0), bins().max().unwrap_or(0));
    let mut l: Vec<Line> = Vec::new();
    for i in from..=to {
        let n = h.get(&i).copied().unwrap_or(0);
        let bar = "#".repeat((40.0 * n as f64 / max as f64 + 0.999) as usize);
        let own = marks.iter().filter(|m| m.0 == i);
        let own: Vec<&[u8]> = own.map(|m| m.1.as_slice()).collect();
        let head = format!("{:4}K-{:4}K | {bar:<40} {n:3} ", i * 50, (i + 1) * 50);
        l.push(cat(&[&head, &own.join(&b" "[..])]));
    }
    if marks.is_empty() {
        l.push(line("(thresholds unknown: no config_effective row)"));
    }
    l
}

/// The page's lines, part by part.
#[derive(Default)]
struct Page(Vec<Line>);

impl Page {
    fn part(&mut self, title: &str, lines: impl IntoIterator<Item = Line>) {
        self.0.extend([line(title), Line::new()]);
        self.0.extend(lines);
        self.0.push(Line::new());
    }

    /// A table: its head, the rule under it and its lines.
    fn table(&mut self, title: &str, head: &str, lines: impl IntoIterator<Item = Line>) {
        let rule = "|---".repeat(head.matches('|').count() - 1) + "|";
        let top = [line(head), line(rule)];
        self.part(title, top.into_iter().chain(lines));
    }
}

/// render.
fn render(all: &Sessions, s: &Stats, since: &[u8], source: Source, export: bool) -> Line {
    let mut o = Page::default();
    let mut from = line(if source.remote {
        "- Source: export rows (--input)"
    } else {
        "- Source: this machine"
    });
    if export {
        from.extend(b", export variant (ids hashed)");
    }
    let mut days = cat(&[&"- Days covered: ", &s.days.len().to_string()]);
    if let (Some((a, _)), Some((b, _))) = (s.days.first_key_value(), s.days.last_key_value()) {
        days.extend(cat(&[&" (", a, &"..", b, &")"]));
    }
    let alerts_n = s.alert_rows.len();
    let sample = format!(
        "- Sample: {} sessions, {} rows, {} main compactions, {alerts_n} alerts",
        s.sessions, s.rows, s.main
    );
    o.part(
        "# Watch report",
        [
            from,
            cat(&[&"- Window: ", &since]),
            cat(&[&"- Plugin versions: ", &versions(&s.plugin_versions)]),
            cat(&[&"- Claude Code versions: ", &versions(&s.cc)]),
            line(sample),
            days,
        ],
    );
    let (fails, _) = audit(all);
    let mut fails: Vec<Line> = fails.iter().map(|f| cat(&[&"- FAIL ", f])).collect();
    if fails.is_empty() {
        fails.push(line(
            "- PASS (boundaries = postcompact = rollup rows; every dispatch settled; every watch_error has \
             a class)",
        ));
    }
    o.part("## Audit", fails);
    let head = "| Bar | Target | Measured | Result |";
    o.table("## Bars", head, bars(s, source));
    let day = |(d, n): (&Line, &Day)| {
        let [c, a] = [n.compactions, n.alerts].map(|n| line(n.to_string()));
        row(&[d.clone(), c, a])
    };
    let head = "| Day | Main compactions | Alerts |";
    o.table("## Per day", head, s.days.iter().map(day));
    let fence = "`".repeat(3);
    let mut sizes = vec![line(&fence)];
    sizes.extend(histogram(&s.bands, s.config.as_ref()));
    sizes.push(line(&fence));
    let title = "## tokens_before (main compactions, 50K bins, to scale)";
    o.part(title, sizes);
    let times = s.durations.iter().map(|(trigger, l)| {
        let l = sorted(l.clone());
        let at = |p: f64| at_percent(&l, p).map_or_else(|| line("-"), io::text_of);
        let n = line(l.len().to_string());
        row(&[trigger.clone(), n, at(50.0), at(90.0)])
    });
    let head = "| Trigger | n | p50 | p90 |";
    o.table("## Duration by trigger (ms)", head, times);
    let idle = format!(
        "Idle compactions (the rollup `idle` field): {} of {}",
        s.idle, s.main
    );
    let conflicts = format!(
        "Size join conflicts (rollup vs compaction_boundary, the rollup value kept): {}",
        s.join_conflict
    );
    let mix = counted(&s.verdicts);
    let mix = [mix, Line::new(), line(idle), Line::new(), line(conflicts)];
    o.part("## Verdict mix (main)", mix);
    let rows = all.iter().map(|(k, v)| (k.clone(), v.iter().collect()));
    o.part("## Keep-warm", kw_lines(&keep_warm(&rows.collect())));
    let d = &s.deny;
    let total = format!(
        "- Total: {}; control (reason classifier-unavailable, kept apart): {}",
        d.total, d.control
    );
    let caused = format!(
        "- In a post-compaction turn caused by the plugin: {}",
        d.post_compaction_plugin
    );
    let guards = counted(&d.guard_class);
    o.part(
        "## Denials (permission_denied rows)",
        [
            line(total),
            cat(&[&"- By turn kind: ", &counted(&d.turn_kind)]),
            cat(&[&"- By cause: ", &counted(&d.caused_by)]),
            line(caused),
            cat(&[&"- By guard class (control excluded): ", &guards]),
        ],
    );
    o.part("## Background survival", [line(source.derived())]);
    let felt = friction(s, source);
    o.part("## Friction", felt.iter().map(|f| cat(&[&"- ", f])));
    o.part("## Alerts by rule", alerts(&s.alert_rows));
    let cost = format!(
        "Large compactions (>=400K): {} cold (est. about $4 each), {} warm (est. about $0.3 each); cold = \
         warm gap over 300 s.",
        s.cold_large, s.warm_large
    );
    o.part("## Cost (estimated)", [line(cost)]);
    o.part("## Baseline vs shadow", [line(source.baseline())]);
    let trial = "- deny rate control class, bg survival, calls_to_progress: see above";
    o.part("## Experimental (not bars)", [line(trial)]);
    o.0.join(&b"\n"[..])
}

/// The alerts, by rule.
fn alerts(rows: &[Val]) -> Vec<Line> {
    if rows.is_empty() {
        return vec![line("none")];
    }
    let mut by: BTreeMap<Line, Vec<Line>> = BTreeMap::new();
    for r in rows {
        let own = by.entry(text_or(r, "rule", "?")).or_default();
        own.push(alert(r));
    }
    let mut l = Vec::new();
    for (rule, own) in by {
        l.push(cat(&[&"### ", &rule, &format!(" ({})", own.len())]));
        l.extend(own);
    }
    l
}

fn alert(a: &Val) -> Line {
    let none = Val::Map(Vec::new());
    let part = |k: &str| a.get(k).filter(|v| util::is_hash(v)).unwrap_or(&none);
    let (key, evidence) = (part("key"), part("evidence"));
    let mut l = cat(&[
        &"- ",
        &text_or(a, "severity", "?"),
        &" ",
        &text_or(a, "alert_id", "?"),
        &" session ",
        &cut(key, "session_id", "?", 12),
        &" actor ",
        &text_or(key, "actor", "?"),
        &" nonce ",
        &text_or(key, "nonce", "-"),
    ]);
    if defined(evidence.get("line")) {
        l.extend(cat(&[&" line ", &io::word_at(evidence, "line")]));
    }
    l
}

// ------------------------------------------------------------------ the commands

/// The words of `watch report` and `watch audit`.
#[derive(Default)]
struct Opts {
    since: Option<Line>,
    input: Option<Line>,
    out: Option<Line>,
    export: bool,
}

/// _opts; None: a usage error. `report`: `--out` and `--export` are taken too.
fn opts(argv: &[Vec<u8>], report: bool) -> Option<Opts> {
    // Perl's `(.+)\z`: one line, and not empty
    let joined = |x: &[u8], flag: &str| {
        let v = x.strip_prefix(flag.as_bytes())?;
        (!v.is_empty() && !v.contains(&b'\n')).then(|| v.to_vec())
    };
    let folder = |d: Line| fs::path(&d).is_dir().then_some(d);
    let mut o = Opts::default();
    let mut a = argv.iter();
    while let Some(x) = a.next() {
        match x.as_slice() {
            b"--since" => o.since = Some(a.next()?.clone()),
            b"--input" => o.input = Some(folder(a.next()?.clone())?),
            b"--out" if report => o.out = Some(a.next().filter(|p| !p.is_empty())?.clone()),
            b"--export" if report => o.export = true,
            x => match joined(x, "--since=") {
                Some(v) => o.since = Some(v),
                None => o.input = Some(folder(joined(x, "--input=")?)?),
            },
        }
    }
    Some(o)
}

/// _since_arg: from when, and the page's word for it. Err: a usage error.
fn since(arg: Option<&Line>, now: f64) -> Result<(Option<f64>, Line), ()> {
    match arg.filter(|a| a.as_slice() != b"all") {
        None => Ok((None, line("all"))),
        Some(a) => Ok((Some(content::since(a, now)?), a.clone())),
    }
}

fn say(parts: &[&[u8]]) {
    exit::out(&parts.concat());
}

fn refuse(why: &str) {
    say(&[b"REFUSED: ", why.as_bytes(), b"\n"]);
}

/// report_cli; None: a usage error.
pub fn report(argv: &[Vec<u8>]) -> Result<Option<i32>, Stop> {
    let Some(o) = opts(argv, true) else {
        return Ok(None);
    };
    let mut run = cli::start()?;
    let Ok((since, label)) = since(o.since.as_ref(), run.ctx.now) else {
        return Ok(None);
    };
    if o.export && o.input.is_some() {
        return Ok(None);
    }
    // what writes under the watch folder (the export's salt, reports/) writes nothing while that folder
    // or the handoff root is refused
    if (o.export || (o.out.is_none() && o.input.is_none()))
        && let Some(why) = run.ctx.refused(&run.rc)
    {
        refuse(why);
        return Ok(Some(3));
    }
    let x = if o.export {
        match cli::keys_for(&run.ctx.watch, false) {
            Ok((salt, _)) => Some(Transform::new(&salt, Some(&run.spec))),
            Err(_) => {
                exit::err_line("watch: internal error");
                return Ok(Some(70));
            }
        }
    } else {
        None
    };
    Ok(Some(write(&run, &o, since, &label, x)))
}

fn write(
    run: &Run,
    o: &Opts,
    since: Option<f64>,
    label: &[u8],
    mut export: Option<Transform>,
) -> i32 {
    let ctx = &run.ctx;
    let all = load(&ctx.watch, o.input.as_deref(), since, export.as_mut());
    let stats = Stats::of(&all, &Spec::of(run.spec.clone()));
    let source = Source {
        remote: o.input.is_some(),
    };
    let md = render(&all, &stats, label, source, o.export);
    if o.export && names_in(run, &md) {
        refuse("identity in the export");
        return 3;
    }
    if let Some(path) = &o.out {
        // its folder is not made
        if !fs::path(&fs::dirname(path)).is_dir() {
            return no_folder();
        }
        return match lock::write_excl(path, &md, 0o600) {
            Ok(true) => written(path),
            Ok(false) => {
                refuse("output file exists");
                73
            }
            Err(_) => no_folder(),
        };
    }
    if source.remote {
        exit::out(&md);
        return 0;
    }
    let dir = util::join(&[&ctx.watch, b"/reports"]);
    if fs::mkdir_p(&dir).is_err() {
        return no_folder();
    }
    // the first free name, taken by an exclusive create: one that another run took first moves on
    let end = if o.export { "-export" } else { "" };
    let base = format!("{}_watch-report{end}", files::local_date(ctx.now));
    for i in 1..=10000 {
        let name = match i {
            1 => format!("{base}.md"),
            i => format!("{base}-{i}.md"),
        };
        let p = util::join(&[&dir, b"/", name.as_bytes()]);
        match lock::write_excl(&p, &md, 0o600) {
            Ok(true) => return written(&p),
            Ok(false) => {}
            Err(_) => break,
        }
    }
    no_folder()
}

fn written(path: &[u8]) -> i32 {
    say(&[b"WATCH-REPORT ", path, b"\n"]);
    0
}

fn no_folder() -> i32 {
    refuse("output folder not writable");
    73
}

/// Whether the exported page holds one of the user's names.
fn names_in(run: &Run, md: &[u8]) -> bool {
    let system = identity::system();
    let names = identity::names(&From {
        root: &run.ctx.root,
        repo_roots: &repo_roots(run.rc.settings.value("repo_roots")).roots,
        no_git: seams::get("STORE_TEST_NO_GIT").is_some_and(|v| v == "1"),
        system: &system,
    });
    let words = identity::vocabulary(&run.brand, &run.spec, &system);
    identity::hits(md, &identity::list(&names, &words)) > 0
}

/// audit_cli; None: a usage error.
pub fn audit_page(argv: &[Vec<u8>]) -> Result<Option<i32>, Stop> {
    let Some(o) = opts(argv, false) else {
        return Ok(None);
    };
    let run = cli::start()?;
    let Ok((since, _)) = since(o.since.as_ref(), run.ctx.now) else {
        return Ok(None);
    };
    let (fails, n) = audit(&load(&run.ctx.watch, o.input.as_deref(), since, None));
    for f in &fails {
        say(&[b"AUDIT FAIL ", f, b"\n"]);
    }
    let end = match fails.len() {
        0 => format!("AUDIT: PASS ({n} sessions)\n"),
        k => format!("AUDIT: FAIL ({k} problems, {n} sessions)\n"),
    };
    exit::out(end.as_bytes());
    Ok(Some(i32::from(!fails.is_empty())))
}
