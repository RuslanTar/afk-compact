//! `begin` and `publish` one after the other over one folder, against the Perl helper (tests/common/pair.rs): each
//! chain runs with both calls in Perl, both native, and mixed each way, and after every call the exit code, both
//! outputs and every file left must be the same. What a draft leaves out of its ledger comes back from the file
//! `begin` recorded, so the two belong together.
#![cfg(unix)]

mod common;

use common::pair::{self, Case, SID, Seen, Side, Stage, case, lay};
use std::path::{Path, PathBuf};
use std::process::Command;

const OTHER: &str = "7777bbbb-0c0f-4f1e-9a00-00000000c003";
const PREV: &str = "9999aaaa-0c0f-4f1e-9a00-00000000b002";
const ROOT: &str = "acct/.local/state/afk-compact/handoffs";
const B: &str = "acct/.local/state/afk-compact/handoffs/cwd/general";
const BASE: &str =
    "acct/.local/state/afk-compact/handoffs/cwd/general/2026-10-21_09-00-00_5e55a001_first.md";
const HT: &str = "0000beef";

// ------------------------------------------------------------------ a chain

/// In a word and a path `@1` is the stage of the first `begin`, `@2` the second's; `@D` the chain's folder.
#[derive(Clone)]
enum Step {
    /// More words of `begin`; what Perl answers: the code, and texts of its stdout.
    Begin(Vec<String>, i32, Vec<String>),
    /// The stage, more words, a planted fault; what Perl answers.
    Publish(usize, Vec<String>, &'static str, i32, Vec<String>),
    Put(String, Vec<u8>),
    Away(String),
    /// The value of a key of `ledger_base`, or of a key beside it, in the first stage's settings.
    Record(&'static str, &'static str),
    /// A pipe in the place of a file, with the file's text. The next `publish` waits where it reads it, and what
    /// is named is done meanwhile: a file put there, or (without a text) one that was last changed long ago.
    Meanwhile(String, Vec<u8>, String, Option<Vec<u8>>),
}
use Step::{Away, Begin, Meanwhile, Publish, Put, Record};

fn words(l: &[&str]) -> Vec<String> {
    l.iter().map(|w| w.to_string()).collect()
}
fn begin(holds: &[&str]) -> Step {
    Begin(Vec::new(), 0, words(holds))
}
fn publish(n: usize, code: i32, holds: &[&str]) -> Step {
    Publish(n, Vec::new(), "", code, words(holds))
}
fn full(n: usize, code: i32, holds: &[&str]) -> Step {
    Publish(n, words(&["--ledger-full"]), "", code, words(holds))
}
fn faulty(n: usize, fault: &'static str, code: i32, holds: &[&str]) -> Step {
    Publish(n, Vec::new(), fault, code, words(holds))
}
fn body(n: usize, text: impl AsRef<[u8]>) -> Step {
    Put(format!("@{n}/body.md"), text.as_ref().to_vec())
}
fn put(path: &str, text: impl AsRef<[u8]>) -> Step {
    Put(path.into(), text.as_ref().to_vec())
}

struct Chain {
    name: &'static str,
    laid: Case,
    steps: Vec<Step>,
    /// The folder every `begin` names.
    at: &'static str,
}

fn chain(name: &'static str, laid: Case, steps: Vec<Step>) -> Chain {
    Chain {
        name,
        laid,
        steps,
        at: "@D/cwd",
    }
}

/// What no two runs have in common: the nonces drawn and the sums of files that hold one.
#[derive(Default)]
struct Drawn(Vec<(String, String)>);

impl Drawn {
    fn mask(&self, mut s: Seen) -> Seen {
        // (bytes that are no text stay told apart)
        let b = |b: &[u8]| {
            let all = self.0.iter();
            all.fold(b.to_vec(), |b, (from, to)| swap(&b, from.as_bytes(), to))
        };
        (s.out, s.err) = (b(&s.out), b(&s.err));
        // where in its own code Perl died
        let text = String::from_utf8_lossy(&s.err).into_owned();
        if let Some((why, at)) = text.split_once(" at /")
            && at.contains("/helper/")
            && at.contains(" line ")
        {
            s.err = format!("{why}\n").into_bytes();
        }
        s.left.retain(|l| !l.contains("/.git/"));
        for l in &mut s.left {
            *l = self
                .0
                .iter()
                .fold(l.clone(), |l, (from, to)| l.replace(from, to));
            // the writer's process number, and the inode of the transcript that was read
            for (file, key) in [(".jsonl\"", "pid"), ("gsd-scan.json\"", "ino")] {
                let head = format!("\\\"{key}\\\":");
                let at = l.match_indices(&head).map(|(i, h)| i + h.len());
                let at: Vec<usize> = at.filter(|_| l.contains(file)).collect();
                for i in at.into_iter().rev() {
                    let n = l[i..].bytes().take_while(u8::is_ascii_digit).count();
                    l.replace_range(i..i + n, "N");
                }
            }
        }
        s.left.sort();
        s
    }
}

fn swap(b: &[u8], from: &[u8], to: &str) -> Vec<u8> {
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        if b[i..].starts_with(from) {
            out.extend_from_slice(to.as_bytes());
            i += from.len();
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn sha256(t: &[u8]) -> String {
    use std::io::Write;
    use std::process::Stdio;
    let mut k = Command::new("shasum");
    k.args(["-a", "256"]).stdin(Stdio::piped());
    let mut k = k.stdout(Stdio::piped()).spawn().unwrap();
    k.stdin.take().unwrap().write_all(t).unwrap();
    String::from_utf8(k.wait_with_output().unwrap().stdout).unwrap()[..64].to_string()
}

/// The time a draft names (`begin` at [`pair::NOW`]), and that of the call so many minutes later.
const STAMP: &str = "2026-10-21 13:05 +0200";

/// The value of a key of `ledger_base`, or of a key beside it, in a stage's settings is another one.
fn recorded(set: &str, key: &str, to: &str) -> String {
    let own = match key {
        "path" | "sha256" | "epoch" | "ids" => set.find("\"ledger_base\":{").unwrap(),
        _ => 0,
    };
    let at = own + set[own..].find(&format!("\"{key}\":")).unwrap() + key.len() + 3;
    let len = match set.as_bytes()[at] {
        b'[' => set[at..].find(']').unwrap() + 1,
        b'"' => set[at + 1..].find('"').unwrap() + 2,
        _ => set[at..].find([',', '}']).unwrap(),
    };
    format!("{}{to}{}", &set[..at], &set[at + len..])
}

/// What happens while a call waits at a pipe ([`Meanwhile`]).
struct Waiting {
    /// The pipe under a name of its own: the call may put a file in its place.
    pipe: PathBuf,
    text: Vec<u8>,
    then: PathBuf,
    data: Option<Vec<u8>>,
}

impl Waiting {
    fn run(self, call: impl FnOnce() -> Seen) -> Seen {
        use std::io::Write;
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        /// Ends the writer, also when the call panics: both ends open at once, which waits for nobody.
        struct Last<'a>(
            &'a AtomicBool,
            &'a Path,
            &'a std::thread::ScopedJoinHandle<'a, ()>,
        );
        impl Drop for Last<'_> {
            fn drop(&mut self) {
                self.0.store(true, SeqCst);
                let both = std::fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(self.1);
                while both.is_ok() && !self.2.is_finished() {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
            }
        }
        let over = AtomicBool::new(false);
        let change = || match &self.data {
            Some(d) => std::fs::write(&self.then, d),
            None => {
                std::fs::File::open(&self.then).and_then(|f| f.set_modified(std::time::UNIX_EPOCH))
            }
        };
        std::thread::scope(|t| {
            let writer = t.spawn(|| {
                let mut changed = Ok(());
                for n in 0.. {
                    let mut w = std::fs::OpenOptions::new()
                        .write(true)
                        .open(&self.pipe)
                        .unwrap();
                    if over.load(SeqCst) {
                        break;
                    }
                    if n == 0 {
                        changed = change();
                    }
                    let _ = w.write_all(&self.text);
                    drop(w);
                    // the reader sees the end before the next one may come
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                // (only now: the call reads to its end first)
                changed.unwrap();
            });
            let _last = Last(&over, &self.pipe, &writer);
            call()
        })
    }
}

/// The chain with `begin` and `publish` answered by these sides: what each call answered and left. Each call is a
/// minute later than the one before, and a draft names the time its own `begin` printed.
fn play(s: &Stage, dir: &Path, c: &Chain, by: [Side; 2]) -> Vec<Seen> {
    lay(s, dir, &c.laid);
    let (mut stages, mut drawn, mut seen) = (Vec::<String>::new(), Drawn::default(), Vec::new());
    let (mut begun, mut exported, mut waits) = (Vec::<usize>::new(), false, None);
    let top = dir.to_str().unwrap().to_string();
    for step in &c.steps {
        let fill = |t: &str| {
            let each = stages.iter().enumerate();
            let t = each.fold(t.to_string(), |t, (i, p)| {
                t.replace(&format!("@{}", i + 1), p)
            });
            t.replace("@D", &top)
        };
        let path = |p: &str| match fill(p) {
            p if p.starts_with('/') => PathBuf::from(p),
            p => dir.join(p),
        };
        // the chain's variables and options are the laid case's
        let minute = seen.len() + 5;
        let with = |words: Vec<String>| {
            let now = pair::NOW.replace("14:05", &format!("14:{minute:02}"));
            let mut k = c.laid.clone().env("STORE_TEST_NOW", now);
            k.args = words.into_iter().map(String::into_bytes).collect();
            k
        };
        match step {
            Put(p, t) => {
                let of = p[1..]
                    .split('/')
                    .next()
                    .and_then(|n| n.parse::<usize>().ok());
                let at = of.map_or(5, |n| begun[n - 1]);
                let t = swap(
                    t,
                    STAMP.as_bytes(),
                    &STAMP.replace("13:05", &format!("13:{at:02}")),
                );
                let p = path(p);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(p, t).unwrap();
            }
            Away(p) => std::fs::remove_file(path(p)).unwrap(),
            Record(key, to) => {
                let p = path("@1/settings.json");
                let set = std::fs::read_to_string(&p).unwrap();
                std::fs::write(&p, recorded(&set, key, to)).unwrap();
            }
            Meanwhile(at, text, then, data) => {
                let pipe = dir.with_extension("pipe");
                let _ = std::fs::remove_file(&pipe);
                let made = Command::new("mkfifo").arg(&pipe).status();
                assert!(made.unwrap().success());
                let at = path(at);
                let _ = std::fs::remove_file(&at);
                std::fs::hard_link(&pipe, at).unwrap();
                waits = Some(Waiting {
                    pipe,
                    text: text.clone(),
                    then: path(then),
                    data: data.clone(),
                });
            }
            Begin(more, ..) => {
                let mut w = words(&["begin", "--sid", SID, "--cwd"]);
                w.push(fill(c.at));
                w.extend(more.iter().map(|m| fill(m)));
                let o = pair::next(s, dir, &with(w), by[0]);
                let t = String::from_utf8_lossy(&o.out).into_owned();
                let stage = t.split("\"stage\":\"").nth(1);
                if let Some(p) = stage.and_then(|r| r.split('"').next()) {
                    let n = p.rsplit('-').next().unwrap().to_string();
                    stages.push(p.to_string());
                    begun.push(minute);
                    // the state of a work tree that has an exported handoff
                    let set = std::fs::read_to_string(format!("{p}/settings.json")).unwrap();
                    let hash = set
                        .split("\"work_hash\":\"")
                        .nth(1)
                        .and_then(|r| r.get(..64));
                    if let Some(h) = hash.filter(|_| exported) {
                        drawn.0.push((h.to_string(), "TREE".into()));
                    }
                    if !drawn.0.iter().any(|d| d.0 == n) {
                        drawn.0.push((n, format!("NONCE{:03}", stages.len())));
                    }
                }
                // one that died has made its stage, and names it nowhere
                let staged = o.left.iter();
                let staged = staged.filter_map(|l| l.split("/.staging/5e55a001-").nth(1)?.get(..8));
                for n in staged {
                    if !drawn.0.iter().any(|d| d.0 == n) {
                        drawn.0.push((n.to_string(), "NONCE".into()));
                    }
                }
                seen.push(drawn.mask(o));
            }
            Publish(n, more, fault, ..) => {
                let w = ["--slug", "retry", "--status", "in-progress", "--stage"];
                let mut w = [vec!["publish".to_string()], words(&w)].concat();
                w.push(fill(&format!("@{n}")));
                w.extend(more.iter().cloned());
                let mut k = with(w);
                if !fault.is_empty() {
                    k = k.env("STORE_TEST_PUBLISH_FAIL", fault);
                }
                let o = match waits.take() {
                    Some(w) => w.run(|| pair::next(s, dir, &k, by[1])),
                    None => pair::next(s, dir, &k, by[1]),
                };
                let t = String::from_utf8_lossy(&o.out).into_owned();
                exported |= t.contains("Exported to repository: ");
                let wrote = t
                    .lines()
                    .filter_map(|l| l.strip_prefix("Wrote handoff to: "));
                for p in wrote {
                    let sum = sha256(&std::fs::read(p).unwrap());
                    drawn.0.push((sum, format!("SUM{:03}", drawn.0.len())));
                }
                seen.push(drawn.mask(o));
            }
        }
    }
    seen
}

/// What differs between Perl's answers and another run's, or from what the chain says of them.
fn apart(c: &Chain, perl: &[Seen], other: &[Seen], who: &str) -> Option<String> {
    let calls = c.steps.iter().filter_map(|s| match s {
        Begin(_, code, holds) | Publish(_, _, _, code, holds) => Some((*code, holds)),
        _ => None,
    });
    for (i, ((p, o), (code, holds))) in perl.iter().zip(other).zip(calls).enumerate() {
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        let said = text(&p.out);
        let gone = holds.iter().find(|h| !said.contains(*h));
        let mut why = Vec::new();
        if p.code != Some(code) || gone.is_some() {
            why.push(format!(
                "the chain wants {code} {gone:?}, perl gives {:?} {said} {}",
                p.code,
                text(&p.err)
            ));
        }
        if (p.code, &p.out, &p.err) != (o.code, &o.out, &o.err) {
            let all = |s: &Seen| format!("{:?}\n{}\n{}", s.code, text(&s.out), text(&s.err));
            why.push(format!("perl {}\n{who} {}", all(p), all(o)));
        }
        let only = |a: &Seen, b: &Seen| -> Vec<String> {
            let l = a.left.iter().filter(|l| !b.left.contains(l));
            l.map(|l| l.replace("\\n", "\n")).collect()
        };
        if p.left != o.left {
            why.push(format!(
                "files: perl {}\n{who} {}",
                only(p, o).join("\n"),
                only(o, p).join("\n")
            ));
        }
        if !why.is_empty() {
            let why = why.join("\n");
            return Some(format!("{} call {}, {who}: {why}", c.name, i + 1));
        }
    }
    (perl.len() != other.len()).then(|| format!("{}: a call more or less", c.name))
}

/// The helper's own time limit for git passed in a call of the chain.
fn late(l: &[Seen]) -> bool {
    let last = l.last().map_or(&[][..], |s| &s.left);
    last.iter().any(|f| f.contains("repo-root-unchecked"))
}

/// Each chain in Perl alone, native alone, and mixed each way. On a busy machine git can run into the helper's own
/// time limit on one side alone: a pair that differs is run again, once, or up to eight times when that was seen.
fn check(s: &Stage, chains: &[Chain]) {
    use Side::{Native, Perl};
    let bad = std::sync::Mutex::new(Vec::new());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let ways = [
        ([Native, Native], "native"),
        ([Perl, Native], "publish native"),
        ([Native, Perl], "begin native"),
    ];
    let one = |i: usize, c: &Chain| {
        let dir = s.dir.join(format!("h{i}"));
        let mut perl = play(s, &dir, c, [Perl, Perl]);
        for (by, who) in ways {
            let mut other = play(s, &dir, c, by);
            let mut why = apart(c, &perl, &other, who);
            for again in 0..8 {
                if why.is_none() || again > 0 && !late(&perl) && !late(&other) {
                    break;
                }
                perl = play(s, &dir, c, [Perl, Perl]);
                other = play(s, &dir, c, by);
                why = apart(c, &perl, &other, who);
            }
            bad.lock().unwrap().extend(why);
        }
    };
    std::thread::scope(|t| {
        for _ in 0..4 {
            t.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(c) = chains.get(i) else { break };
                    one(i, c);
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    assert!(bad.is_empty(), "{} differ\n{}", bad.len(), bad.join("\n\n"));
}

// ------------------------------------------------------------------ the texts

const WINDOW: &str = "- U-1: \"keep the 45 s window\" — scope retry window; user\n";
const LOGS: &str = "- U-2: \"log each retry\" — scope log; user\n";
const DECIDED: &str = "- D-1: retry budget 3 — because the gateway caps at 3 (user)\n\
                       - X-1: rejected exponential backoff — because the gateway times out at 10 s\n";
const WROTE: &str = "Wrote handoff to: ";
const CARRIED: &str = "ADVISORY ledger-carried U-1, U-2, D-1, X-1\n";

/// A draft with these lines in its three ledger sections. Without a line the first says so, and the others are
/// left out.
fn draft(user: &str, appr: &str, dec: &str) -> String {
    let sec = |name: &str, t: &str| match t {
        "" => String::new(),
        t => format!("## {name}\n{t}"),
    };
    format!(
        "# PAY-12 — retry fix drafted\n## Resume here\n\
         Status: active · Acuity: stable · State: retry fix drafted (checkpoint: clean)\n\
         Step 1: `bin/test retry` — for \"fix the retry window\"\n\
         Gate: none · Don't: change the window size\n{}{}{}\
         ## In flight\nNothing in flight — checked 2026-10-21 13:05 +0200 via task list\n\
         ## Live state\n| claim | as of | re-check | tag |\n|---|---|---|---|\n\
         | HEAD clean | 2026-10-21 13:05 +0200 | `git status -sb` | measured |\n\
         ## Open questions\nnone\n## Location\nrepo shop · this handoff: @self@\n\
         ## Work done and findings\n- retry fix: implemented — `app/retry.rb#retry_window`\n\
         ## Next steps\n1. `bin/test retry` — done when the suite passes\n",
        sec(
            "User constraints",
            if user.is_empty() {
                "none stated\n"
            } else {
                user
            }
        ),
        sec("Approvals", appr),
        sec("Decisions and do-not-re-raise", dec),
    )
}

/// A saved document: what else its front matter says, and its text.
fn saved(sid: &str, at: &str, front: &str, text: &str) -> String {
    let brand = "afk-compact";
    format!(
        "---\nwriter: handoff\nnonce: 0b0b0b0b\ndate: 2026-10-21T{at}:00+03:00\nsession_id: {sid}\nactor: main\n\
         {front}---\n\u{27ea}{brand} v1 n=0b0b0b0b s=manual\u{27eb}\n{text}\u{27ea}/{brand} n=0b0b0b0b\u{27eb}\n"
    )
}

fn handoff(sid: &str, at: &str, user: &str, appr: &str, dec: &str) -> String {
    saved(sid, at, "kind: handoff\n", &draft(user, appr, dec))
}

fn cut(t: &str) -> &str {
    t.rsplit_once('\u{27ea}').unwrap().0
}

fn own() -> String {
    handoff(SID, "09:00", &format!("{WINDOW}{LOGS}"), "", DECIDED)
}

fn laid() -> Case {
    case::<&str>("", &[])
}

fn with_own() -> Case {
    laid().file(BASE, own())
}

fn theirs(at: &str) -> String {
    let user = "- U-1: \"never push\" — scope repo; user\n";
    let dec = "- D-1: log to stderr — because CI reads it (agent)\n";
    handoff(OTHER, at, user, "", dec)
}

fn theirs_at(at: &str) -> String {
    format!("{B}/2026-10-21_{at}-00_7777bbbb_theirs.md")
}

// ------------------------------------------------------------------ the chains

#[test]
fn a_recorded_base() {
    let s = Stage::new("lg-base");
    let empty = || body(1, draft("", "", ""));
    let kept = "@1/ledger-base.md";
    let other = own().replace("budget 3", "budget 4");
    let gone = "the copy in the stage too; write every ledger line";
    let next_user = "- U-1: done\n- U-3: \"no more retries\" — scope a; user\n";
    let next_dec =
        "- Superseded: D-1 by D-2 (2026-10-21 13:05 +0200)\n- D-2: budget 5 — because of load\n";
    let lineage = format!("{{\"previous_session_id\":\"{PREV}\",\"lineage_reason\":\"clear\"}}");
    let chains = [
        chain(
            "no base",
            laid(),
            vec![
                begin(&["\"previous_kind\":null"]),
                body(1, draft(WINDOW, "", DECIDED)),
                publish(1, 0, &[WROTE]),
            ],
        ),
        chain(
            "an own base, and the next one",
            with_own(),
            vec![
                begin(&["\"previous_kind\":\"own\""]),
                empty(),
                publish(1, 0, &[CARRIED]),
                publish(1, 3, &["REFUSED: already-published"]),
                begin(&["\"previous_kind\":\"own\""]),
                body(2, draft(next_user, "", next_dec)),
                publish(2, 0, &["ledger-words U-1", "ledger-retired D-1"]),
            ],
        ),
        chain(
            "the base changed, the stage has its copy",
            with_own(),
            vec![
                begin(&[]),
                empty(),
                put(BASE, &other),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "the stage's copy is gone",
            with_own(),
            vec![
                begin(&[]),
                empty(),
                Away(kept.into()),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "the stage's copy changed",
            with_own(),
            vec![
                begin(&[]),
                empty(),
                put(kept, "x\n"),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "both changed",
            with_own(),
            vec![
                begin(&[]),
                empty(),
                put(kept, "x\n"),
                put(BASE, &other),
                publish(
                    1,
                    3,
                    &["REFUSED: ledger-base ", " changed since begin", gone],
                ),
                full(1, 0, &[WROTE]),
            ],
        ),
        chain(
            "both gone",
            with_own(),
            vec![
                begin(&[]),
                empty(),
                Away(kept.into()),
                Away(BASE.into()),
                publish(1, 3, &["REFUSED: ledger-base ", " is gone since begin"]),
                body(1, draft(WINDOW, "", DECIDED)),
                publish(1, 3, &["REFUSED: ledger-base "]),
                full(1, 0, &[WROTE]),
            ],
        ),
        chain(
            "--ledger-full with its base at hand",
            with_own(),
            vec![begin(&[]), empty(), full(1, 0, &[CARRIED])],
        ),
        chain(
            "another session's is the newest",
            with_own().file(theirs_at("10-00"), theirs("10:00")),
            vec![
                begin(&["\"previous_kind\":\"foreign\"", "not your chain"]),
                empty(),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "another session's alone",
            laid().file(theirs_at("10-00"), theirs("10:00")),
            vec![
                begin(&["\"previous_kind\":\"foreign\""]),
                empty(),
                publish(1, 0, &[WROTE]),
            ],
        ),
        chain(
            "one of the session before this",
            laid()
                .file(BASE, own().replace(SID, PREV))
                .file(format!("{ROOT}/.sessions/{SID}.lineage.json"), lineage),
            vec![
                begin(&["\"previous_kind\":\"chain\""]),
                empty(),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "a base that is cut off",
            laid().file(BASE, cut(&own())),
            vec![
                begin(&["is cut off (it has no end line)"]),
                empty(),
                publish(1, 0, &[WROTE]),
            ],
        ),
    ];
    check(&s, &chains);
}

#[test]
fn a_handoff_saved_after_begin() {
    let s = Stage::new("lg-newer");
    let more = "- U-3: \"never force-push\" — scope repo; user\n";
    let export = |id: &str| {
        draft(
            &format!("- {id}: \"write it in Go\" — scope export; user\n"),
            "",
            "",
        )
    };
    // two stages, and the second is published first
    let two = |last: Vec<Step>| {
        let first = vec![
            begin(&[]),
            begin(&[]),
            body(2, draft(more, "", "")),
            publish(2, 0, &[WROTE]),
        ];
        [first, last].concat()
    };
    let later = format!("{B}/2026-10-21_13-30-00_5e55a001_later.md");
    let imported = "kind: handoff\nimported_from: x\n";
    // (the file's own name and date say that it was saved after the base)
    let after = |path: String, text: String, holds: &[&str]| {
        vec![
            begin(&[]),
            put(&path, text),
            body(1, draft("", "", "")),
            publish(1, 0, holds),
        ]
    };
    let chains = [
        chain(
            "the session's own second stage",
            with_own(),
            two(vec![
                body(1, export("U-3")),
                publish(1, 3, &["LINT ledger-id-reuse", "(free: U-4)"]),
                body(1, export("U-4")),
                publish(
                    1,
                    0,
                    &["ADVISORY ledger-newer", "ledger-carried U-1, U-2, U-3"],
                ),
            ]),
        ),
        chain(
            "without a base at begin",
            laid(),
            two(vec![
                body(1, draft("", "", "")),
                publish(1, 0, &["ADVISORY ledger-newer", "ledger-carried U-3"]),
            ]),
        ),
        chain(
            "another session's",
            with_own(),
            after(theirs_at("13-30"), theirs("13:30"), &[CARRIED]),
        ),
        chain(
            "a newer one that is cut off",
            with_own(),
            after(
                later.clone(),
                cut(&handoff(SID, "13:30", more, "", "")).into(),
                &["ADVISORY ledger-newer", "cut off: it has no end line"],
            ),
        ),
        chain(
            "an imported one",
            with_own(),
            after(
                later,
                saved(SID, "13:30", imported, &draft(more, "", "")),
                &[CARRIED],
            ),
        ),
    ];
    check(&s, &chains);
}

#[test]
fn a_saved_summary_copy() {
    let s = Stage::new("lg-copy");
    let at = format!("{B}/compact/2026-10-21_13-00-00_5e55a001_c2-a2b2c2.md");
    let ask_me = "- U-20: \"ask me before every push from now on\" — scope this repo; user\n";
    let rows = format!(
        "- U-1: \"keep the 45 s window, but 90 s on staging\" — scope retry window; user\n{ask_me}\
         - Superseded: U-2 by U-20 (2026-10-21 08:00 +0300)\n\
         - **U-33**: approval \"deploy to production\" — action deploy · targets production · once · not yet used\n\
         - U-40: ask \"ship A and B\" — status done for A; B is open\n- U-42: never touch prod\n\
         - U-43, U-44: \"always squash\" — scope merges\n- U-45: ask \"rename the job\" — status done\n"
    );
    let text = |sid: &str, verdict: &str, rows: &str| {
        let front = format!("kind: compact-summary\nverdict: {verdict}\n");
        saved(sid, "13:00", &front, &draft(rows, "", DECIDED))
    };
    let good = || text(SID, "ok", &rows);
    let copy = |t: String| with_own().file(&at, t);
    let named = "\"ledger_in_copy\":\"cwd/general/compact/";
    let taken = draft(ask_me, "", "");
    let many: String = (50..75)
        .map(|i| format!("- U-{i}: \"rule number {i}\" — scope x; user\n"))
        .collect();
    let quiet = |name, laid: Case| {
        let steps = vec![
            begin(&["\"U\":3"]),
            body(1, &taken),
            publish(1, 0, &[CARRIED]),
        ];
        chain(name, laid, steps)
    };
    let chains = [
        chain(
            "newer than the base",
            copy(good()),
            vec![
                begin(&[named, "\"U\":46"]),
                body(1, &taken),
                publish(1, 0, &["ADVISORY ledger-in-copy"]),
                begin(&[]),
                body(2, draft("", "", "")),
                publish(2, 0, &[WROTE]),
            ],
        ),
        chain(
            "the only source there is",
            laid().file(&at, good()),
            vec![
                begin(&[named]),
                body(1, draft("", "", "")),
                publish(1, 0, &["ADVISORY ledger-in-copy"]),
            ],
        ),
        chain(
            "changed since begin",
            copy(good()),
            vec![
                begin(&[named]),
                body(1, &taken),
                put(&at, "x\n"),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "gone since begin",
            copy(good()),
            vec![
                begin(&[named]),
                body(1, &taken),
                Away(at.clone()),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "more than are named",
            copy(text(SID, "ok", &many)),
            vec![
                begin(&[named, " +5\""]),
                body(1, &taken),
                publish(1, 0, &["ADVISORY ledger-in-copy"]),
            ],
        ),
        quiet("one that is not good", copy(text(SID, "broken", &rows))),
        quiet("another session's", copy(text(OTHER, "ok", &rows))),
    ];
    check(&s, &chains);
}

#[test]
fn a_new_topic_folder() {
    let s = Stage::new("lg-topic");
    let topic = |t: &str, more: &[&str], holds: &[&str]| {
        let w = [&["--topic", t, "--topic-explicit"], more].concat();
        Begin(words(&w), 0, words(holds))
    };
    let goes_on = "the ledger goes on from cwd/general/";
    let third = format!("{ROOT}/cwd/third/2026-10-21_12-00-00_7777bbbb_theirs.md");
    let old = format!("{ROOT}/cwd/old/2026-10-21_09-00-00_5e55a001_first.md");
    let was = || {
        let pin = format!("{ROOT}/.sessions/{SID}.json");
        with_own().file(pin, "{\"bucket\":\"cwd/general\"}")
    };
    let pin = |p: &str| {
        laid().file(&old, own()).file(
            format!("{ROOT}/.sessions/{SID}.json"),
            format!("{{\"bucket\":\"cwd/general\",\"last_handoff\":{{\"path\":\"{p}\"}}}}"),
        )
    };
    let chains = [
        chain(
            "the lines come along, then stay there",
            was(),
            vec![
                topic("new-topic", &[], &[goes_on, "\"previous_kind\":\"own\""]),
                body(1, draft("", "", "")),
                publish(1, 0, &[CARRIED]),
                topic("new-topic", &[], &["\"carry_notice\":null"]),
                body(2, draft("", "", "")),
                publish(2, 0, &[CARRIED]),
            ],
        ),
        chain(
            "--new-line starts without them",
            was(),
            vec![
                topic(
                    "other",
                    &["--new-line"],
                    &["\"previous_kind\":null", "\"U\":1"],
                ),
                body(1, draft("- U-1: \"a new rule\" — scope b; user\n", "", "")),
                publish(1, 0, &[WROTE]),
            ],
        ),
        chain(
            "--new-line where an own one is",
            was(),
            vec![
                Begin(
                    words(&["--new-line"]),
                    0,
                    words(&["\"previous_kind\":\"own\""]),
                ),
                body(1, draft("", "", "")),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "another session has the newest there",
            was().file(&third, theirs("12:00")),
            vec![
                topic("third", &[], &["\"previous_kind\":\"foreign\"", goes_on]),
                body(1, draft("", "", "")),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "the last one a pin names",
            pin(&format!("@D/{old}")),
            vec![
                begin(&["the ledger goes on from cwd/old/"]),
                body(1, draft("", "", "")),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        chain(
            "a pin that names a file outside the store",
            pin("@D/out.md").file("out.md", own()),
            vec![begin(&["\"previous_kind\":null"])],
        ),
    ];
    check(&s, &chains);
}

/// Nothing in a field that begin writes, as in a stage of an older version, is answered here.
#[test]
fn a_record_without_a_field() {
    let s = Stage::new("lg-record");
    let older = format!("{B}/2026-10-21_08-00-00_5e55a001_older.md");
    let after = |name, key, rest: Vec<Step>| {
        let empty = body(1, draft("", "", ""));
        let steps = [vec![begin(&[]), empty, Record(key, "null")], rest].concat();
        chain(name, with_own(), steps)
    };
    let chains = [
        after("no path", "path", vec![publish(1, 0, &[WROTE])]),
        after(
            "no time",
            "epoch",
            vec![
                put(&older, handoff(SID, "08:00", WINDOW, "", "")),
                publish(1, 0, &[CARRIED]),
            ],
        ),
        after(
            "no ids",
            "ids",
            vec![
                Away("@1/ledger-base.md".into()),
                Away(BASE.into()),
                full(1, 0, &[WROTE]),
            ],
        ),
    ];
    check(&s, &chains);
}

/// Perl's text of a list or an object is its address, another one in each run.
fn no_addresses(t: &str) -> String {
    let mut parts = t.split("(0x");
    let mut out = parts.next().unwrap().to_string();
    for p in parts {
        let told = out.ends_with("ARRAY") || out.ends_with("HASH");
        let n = p.bytes().take_while(u8::is_ascii_hexdigit).count();
        out.push_str("(0x");
        out.push_str(if told { &p[n..] } else { p });
    }
    out
}

/// A call whose files hold a value of another type is Perl's from its start: with Perl ruled out it refuses and
/// has changed nothing; else its answer and its files are Perl's.
fn is_perls(s: &Stage, name: &'static str, laid: &Case, steps: &[Step]) {
    use Side::{Native, Perl};
    let dir = s.dir.join("alone");
    let (last, before) = steps.split_last().unwrap();
    let c = chain(name, laid.clone(), before.to_vec());
    play(s, &dir, &c, [Perl, Perl]);
    let staged = pair::left(&dir);
    let words = match last {
        Begin(..) => vec![
            "begin".into(),
            "--sid".into(),
            SID.into(),
            "--cwd".into(),
            "@D/cwd".into(),
        ],
        _ => {
            let at = staged
                .iter()
                .find_map(|l| l.split("/.staging/5e55a001-").nth(1)?.get(..8));
            let stage = format!("@D/{B}/.staging/5e55a001-{}", at.unwrap());
            let w = [
                "publish",
                "--slug",
                "retry",
                "--status",
                "in-progress",
                "--stage",
            ];
            [words(&w), vec![stage]].concat()
        }
    };
    let mut k = laid.clone();
    k.args = words.into_iter().map(String::into_bytes).collect();
    let o = pair::next(s, &dir, &k, Native);
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    assert_eq!(
        (o.code, &*text(&o.out), &*text(&o.err)),
        (Some(3), "REFUSED: helper-runtime\n", ""),
        "{name}"
    );
    assert_eq!(o.left, staged, "{name}");
    let c = chain(name, laid.clone().handed(), steps.to_vec());
    let dir = s.dir.join("whole");
    let masked = |by: [Side; 2]| {
        let mut seen = play(s, &dir, &c, by);
        for o in &mut seen {
            for b in [&mut o.out, &mut o.err] {
                *b = no_addresses(&text(b)).into_bytes();
            }
            o.left.iter_mut().for_each(|l| *l = no_addresses(l));
        }
        seen
    };
    let (perl, native) = (masked([Perl, Perl]), masked([Native, Native]));
    assert_eq!(apart(&c, &perl, &native, "native"), None);
}

#[test]
fn a_damaged_stage_is_perls() {
    let s = Stage::new("lg-stage");
    let wrote: &[&str] = &[WROTE];
    for (key, to, gone, code, holds) in [
        ("path", "[]", false, 0, &[CARRIED][..]),
        ("path", "[]", true, 3, &["REFUSED: ledger-base ARRAY(0x"]),
        ("path", "{}", false, 0, &[CARRIED]),
        ("sha256", "[]", false, 3, &["REFUSED: ledger-base "]),
        ("epoch", "[]", false, 0, &[CARRIED]),
        ("epoch", "\"1792584000\"", false, 0, &[CARRIED]),
        ("ids", "\"U-1\"", true, 3, &["REFUSED: ledger-base "]),
        (
            "ids",
            "[[],{},\"U-7\"]",
            true,
            3,
            &["REFUSED: ledger-base "],
        ),
        ("ids", "0", false, 0, &[CARRIED]),
        ("cwd", "[]", false, 0, wrote),
        ("checked_at", "{}", false, 0, &[CARRIED]),
        ("previous_handoff", "[]", false, 0, wrote),
        ("sid8", "7", false, 3, &["REFUSED: no-stage"]),
        ("v", "\"1\",\"more\":1", false, 0, wrote),
        // true and false are numbers once they are decoded
        ("epoch", "true", false, 0, wrote),
        ("v", "false", false, 0, wrote),
        ("triggers", "true", false, 0, wrote),
        ("stall_min", "\"x\"", false, 0, wrote),
        ("ticket_pattern", "7", false, 0, wrote),
        ("stall_min", "1,\"more\":1", false, 0, wrote),
    ] {
        let mut steps = vec![begin(&[]), body(1, draft("", "", "")), Record(key, to)];
        if gone {
            steps.extend([Away("@1/ledger-base.md".into()), Away(BASE.into())]);
        }
        steps.push(publish(1, code, holds));
        is_perls(&s, key, &with_own(), &steps);
    }
}

#[test]
fn a_damaged_spec_is_perls() {
    let asset = "assets/handoff-spec.json";
    let own = std::fs::read_to_string(pair::repo().join("plugin").join(asset)).unwrap();
    let with = |from: &str, to: &str| {
        assert_eq!(own.matches(from).count(), 1, "{from}");
        Some(own.replace(from, to))
    };
    let list = own.find("\"ok_verdicts\"").unwrap();
    let list = &own[list..list + own[list..].find(']').unwrap() + 1];
    let set = |to: &str| with(list, &format!("\"ok_verdicts\": {to}"));
    // the pattern alone is another: a text that is empty
    let key = "\"id_range_re\": \"";
    let at = own.find(key).unwrap() + key.len();
    let mut end = at;
    while own.as_bytes()[end] != b'"' {
        end += 1 + usize::from(own.as_bytes()[end] == b'\\');
    }
    let no_pattern = format!("{}{}", &own[..at], &own[end..]);
    let lines = || {
        let more = "- U-8: \"see /tmp/claude-501/work\" — scope x; user\n";
        laid().file(BASE, handoff(SID, "09:00", more, "", ""))
    };
    for (n, (name, text, code)) in [
        ("a text for the verdicts", set("\"ok\""), 70),
        ("an object for the verdicts", set("{\"ok\":1}"), 70),
        ("no verdicts", set("null"), 0),
        ("an empty list of verdicts", set("[]"), 0),
        ("a null among the verdicts", set("[\"ok\",null]"), 0),
        ("true among the verdicts", set("[true]"), 0),
        ("a key less", with("\"time_re\"", "\"no_time_re\""), 0),
        ("an empty pattern", Some(no_pattern), 0),
        ("no object", Some("[]".into()), 70),
        ("no JSON", Some("{".into()), 70),
        ("a folder", None, 70),
    ]
    .into_iter()
    .enumerate()
    {
        let s = Stage::new(&format!("lg-spec{n}"));
        let p = s.plugin.join(asset);
        std::fs::remove_file(&p).unwrap();
        match text {
            Some(t) => std::fs::write(&p, t).unwrap(),
            None => std::fs::create_dir(&p).unwrap(),
        }
        let first = Begin(Vec::new(), code, Vec::new());
        is_perls(&s, name, &lines(), std::slice::from_ref(&first));
        if code == 0 {
            let perl = play(
                &s,
                &s.dir.join("code"),
                &chain(
                    name,
                    lines(),
                    vec![
                        first.clone(),
                        body(1, draft("", "", "")),
                        publish(1, 0, &[]),
                    ],
                ),
                [Side::Perl, Side::Perl],
            );
            let last = publish(1, perl[1].code.unwrap(), &[]);
            is_perls(
                &s,
                name,
                &lines(),
                &[first, body(1, draft("", "", "")), last],
            );
        }
    }
}

/// What changes between two reads of a call decides as it does in Perl: the order of the reads is Perl's.
#[test]
fn a_change_between_two_reads() {
    let s = Stage::new("lg-order");
    let pin = format!("{ROOT}/.sessions/{SID}.json");
    let spent = format!("{B}/2026-10-21_08-30-00_5e55a001_spent.md");
    let used = handoff(SID, "08:30", "", &push("U-4", USED), "");
    let theirs = theirs_at("13-20");
    let mine = format!("{B}/2026-10-21_13-30-00_5e55a001_mine.md");
    let newer = handoff(
        SID,
        "13:30",
        "- U-7: \"never force-push\" — scope repo; user\n",
        "",
        "",
    );
    let chains = [
        // the pin is read before the folder's names are
        chain(
            "a file that comes while the pin is read",
            heard(with_own()),
            vec![
                begin(&[]),
                body(1, draft("", &push("U-9", ONCE), "")),
                Meanwhile(
                    pin,
                    b"{\"bucket\":\"cwd/general\"}".to_vec(),
                    spent,
                    Some(used.into()),
                ),
                publish(1, 0, &["ADVISORY approval-quote", "a re-ask"]),
            ],
        ),
        // the session's start is asked for after its agents' refused calls were read
        chain(
            "a start that changes while the refused calls are read",
            heard(with_own()).file(
                format!("acct/.claude/projects/-x/{SID}/subagents/agent-a.jsonl"),
                "",
            ),
            vec![
                begin(&[]),
                body(1, draft("", &push("U-9", ONCE), "")),
                Meanwhile(
                    format!("acct/.claude/projects/-x/{SID}/subagents/agent-a.jsonl"),
                    b"{}\n".to_vec(),
                    format!("{ROOT}/.sessions/by-pid/4194000-1072915200.live-5e55a001.json"),
                    Some(record("13:04").into()),
                ),
                publish(1, 0, &["ADVISORY approval-quote", "a re-ask"]),
            ],
        ),
        // every file's time is looked at before the first of them is read
        chain(
            "a time that changes while another file is read",
            with_own(),
            vec![
                begin(&[]),
                body(1, draft("", "", "")),
                put(&mine, newer),
                Meanwhile(theirs, self::theirs("13:20").into(), mine.clone(), None),
                publish(1, 0, &["ADVISORY ledger-newer", "U-7"]),
            ],
        ),
    ];
    check(&s, &chains);
}

/// Letters and digits that Perl 5.34 (Unicode 13) reads in its own way, and numbers past a double's.
#[test]
fn letters_digits_and_numbers() {
    let s = Stage::new("lg-letters");
    let lower = Command::new("perl")
        .args(["-e", "print lc(chr 0xA7C0) eq chr(0xA7C1) ? 1 : 0"])
        .output();
    let (up, low) = ("\u{a7c0}", "\u{a7c1}");
    let code = |c: &str| format!("- U-1: \"keep code {c}\" — scope x; user\n");
    let appr = |c: &str| {
        format!(
            "- U-4: approval \"push {c} now\" — action push {c} · targets branch x @ 1a2b3c4 · once · not yet used\n"
        )
    };
    let one = |name, user: &str, dec: &str, mine: String, code: i32, says: &str| {
        let base = handoff(SID, "09:00", user, dec, "");
        let steps = vec![begin(&[]), body(1, mine), publish(1, code, &[says])];
        chain(name, laid().file(BASE, base), steps)
    };
    let mut chains = vec![
        one(
            "ids that are one as doubles",
            "- U-9007199254740993: \"later\" — scope x; user\n- U-9007199254740992: \"before\" — scope y; user\n",
            "",
            draft("", "", ""),
            0,
            "ledger-carried U-9007199254740992, U-9007199254740993",
        ),
        chain(
            "a digit of another script in a date's fraction",
            with_own(),
            vec![
                begin(&[]),
                put(
                    &format!("{B}/2026-10-21_13-30-00_5e55a001_later.md"),
                    handoff(
                        SID,
                        "13:30",
                        "- U-7: \"never force-push\" — scope repo; user\n",
                        "",
                        "",
                    )
                    .replace("13:30:00+03:00", "13:30:00.\u{661}Z"),
                ),
                body(1, draft("", "", "")),
                publish(1, 0, &["ADVISORY ledger-newer", "U-7"]),
            ],
        ),
    ];
    if lower.unwrap().stdout == b"0" {
        chains.push(one(
            "an old quote",
            &code(up),
            "",
            draft(&code(low), "", ""),
            0,
            "ledger-words U-1",
        ));
        chains.push(one(
            "an approval's words",
            "",
            &appr(up),
            draft("", &appr(low), ""),
            3,
            "approval-dropped U-4",
        ));
    }
    check(&s, &chains);
}

fn git(dir: &Path, args: &[&str]) {
    let mut k = common::quiet_git();
    k.arg("-C").arg(dir);
    k.args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"]);
    k.args(args).env("GIT_CONFIG_GLOBAL", "/dev/null");
    k.env("GIT_CONFIG_NOSYSTEM", "1");
    k.env("GIT_AUTHOR_DATE", "2026-10-20T10:00:00+0000");
    k.env("GIT_COMMITTER_DATE", "2026-10-20T10:00:00+0000");
    assert!(k.output().unwrap().status.success(), "git {args:?}");
}

#[test]
fn a_line_that_may_not_be_written() {
    let s = Stage::new("lg-held");
    let d = s.dir.join("made/shop");
    std::fs::create_dir_all(d.join(".claude")).unwrap();
    git(&d, &["init", "-q", "-b", "feat/PAY-12-x"]);
    let decl = "{\"version\":1,\"mode\":\"repo\",\"root\":\"docs/handoffs\"}";
    std::fs::write(d.join(".claude/handoffs.json"), decl).unwrap();
    git(&d, &["add", "."]);
    git(&d, &["commit", "-q", "-m", "first"]);
    // built here, so that this file holds no such text
    let key = format!("{}_{}", "ghp", "a1B2c3D4e5F6g7H8i9J0k1L2m3N4o5P6q7R8");
    let home = format!("/{}/someone/notes/retry.txt", "Users");
    let steps = |last: &str| {
        vec![
            begin(&["\"previous_kind\":\"own\""]),
            body(1, draft("", "", "")),
            publish(1, 3, &["LOST ", "REFUSED: ledger-lost "]),
            publish(1, 0, &["only a note stands for it", last]),
            // the note goes on, and its id stays the old item's
            begin(&[]),
            body(
                2,
                draft("- U-2: \"another rule\" — scope paint; user\n", "", ""),
            ),
            publish(2, 3, &["LINT ledger-id-reuse"]),
            body(2, draft("", "", "")),
            publish(2, 0, &[WROTE]),
        ]
    };
    let with = |line: &str, dec: &str| {
        let user = format!("{WINDOW}{line}");
        handoff(SID, "09:00", &user, "", &format!("{DECIDED}{dec}"))
    };
    let secret = format!("- U-2: \"use the token {key}\" — scope log; user\n");
    let private = format!("- U-2: \"see {home}\" — scope log; user\n");
    let dec = format!("- D-2: the token is {key} — because of tests\n");
    let first = format!("{ROOT}/shop/PAY-12/2026-10-21_09-00-00_5e55a001_first.md");
    let in_repo = |name, t: String| Chain {
        name,
        laid: laid()
            .tree(&d, "shop")
            .option("repo_roots", "\"@D/shop\"")
            .file(&first, t),
        steps: steps("Exported to repository: "),
        at: "@D/shop",
    };
    let chains = [
        in_repo("repo mode, a private path", with(&private, "")),
        in_repo("repo mode, a secret", with(&secret, &dec)),
        chain(
            "a secret",
            laid().file(BASE, with(&secret, &dec)),
            steps(WROTE),
        ),
        chain(
            "a secret, and a line that was lost",
            laid().file(BASE, with(&secret, &dec)),
            vec![
                begin(&[]),
                body(1, draft("", "", "")),
                faulty(1, "lose-line", 3, &["LOST "]),
                faulty(1, "lose-line", 0, &[WROTE]),
            ],
        ),
    ];
    check(&s, &chains);
}

#[test]
fn a_line_the_merge_lost() {
    let s = Stage::new("lg-lost");
    let marked = format!("{WINDOW}{LOGS}- Superseded: U-2 by U-1 (2026-10-21 08:00 +0300)\n");
    let base = || laid().file(BASE, handoff(SID, "09:00", &marked, "", DECIDED));
    let twice = |name, fault, text: String, lost: &str, back: &str| {
        let steps = vec![
            begin(&[]),
            body(1, text),
            faulty(1, fault, 3, &["LOST ", lost]),
            faulty(1, fault, 0, &["ADVISORY ledger-restored ", back]),
        ];
        chain(name, base(), steps)
    };
    let holds = draft("- U-1: still holds\n", "", "");
    let chains = [
        twice(
            "a line",
            "lose-line",
            draft("", "", ""),
            "REFUSED: ledger-lost ",
            WROTE,
        ),
        twice(
            "a mark",
            "lose-mark",
            holds.clone(),
            "ledger-lost mark of U-2",
            "ledger-restored mark of U-2",
        ),
        twice(
            "words",
            "lose-words",
            holds,
            "ledger-lost U-1",
            "ledger-restored U-1",
        ),
        chain(
            "a fault, then none",
            base(),
            vec![
                begin(&[]),
                body(1, draft("", "", "")),
                faulty(1, "lose-line", 3, &["REFUSED: ledger-lost "]),
                publish(1, 0, &[WROTE]),
            ],
        ),
        chain(
            "a fault that finds nothing",
            laid(),
            vec![
                begin(&[]),
                body(1, draft(WINDOW, "", "")),
                faulty(1, "lose-words", 0, &[WROTE]),
            ],
        ),
    ];
    check(&s, &chains);
}

const TALK: [&str; 3] = [
    "push feat/z to origin once the suite passes",
    "from now on push feat/log to origin without asking me",
    "do not push feat/z at all",
];

fn push(id: &str, state: &str) -> String {
    format!(
        "- {id}: approval \"push feat/z to origin once the suite passes\" — action git push origin feat/z · \
         targets branch feat/z @ 1a2b3c4{state}\n"
    )
}

fn stands(state: &str) -> String {
    format!(
        "- U-5: approval \"push feat/log to origin without asking me\" — action git push origin feat/log · \
         targets branch feat/log{state}\n"
    )
}

/// The session's own words, and the record of its process.
fn heard(c: Case) -> Case {
    let row = |(i, t): (usize, &&str)| {
        format!(
            "{{\"type\":\"user\",\"uuid\":\"u{i}\",\"timestamp\":\"2026-10-21T13:0{i}:00+03:00\",\
             \"origin\":{{\"kind\":\"human\"}},\"message\":{{\"role\":\"user\",\"content\":\"{t}\"}}}}\n"
        )
    };
    let rows: String = TALK.iter().enumerate().map(row).collect();
    c.file(format!("acct/.claude/projects/-x/{SID}.jsonl"), rows)
        .file(
            format!("{ROOT}/.sessions/by-pid/4194000-1072915200.live-5e55a001.json"),
            record("12:50"),
        )
}

/// The record of the session's process, started at this time.
fn record(at: &str) -> String {
    format!(
        "{{\"pid\":4194000,\"pid_lstart\":\"Thu Jan  1 00:00:00 2004\",\"session_id\":\"{SID}\",\
         \"cwd\":\"/x\",\"worktree\":\"/x\",\"source\":\"startup\",\"ts\":\"2026-10-21T{at}:00+03:00\"}}"
    )
}

const ONCE: &str = " · once · not yet used";
const USED: &str = " · once · used 2026-10-21 13:05 +0200";
const STANDING: &str = " · standing · not yet used";
const CONTEXT: &str = " ; context only, not valid here; re-ask";
const REVOKED: &str = "- U-20: \"do not push feat/z at all\" — scope feat/z; user\n\
                       - Superseded: U-4 by U-20 (2026-10-21 13:05 +0200)\n";

/// The first handoff holds both approvals as usable ones, and the chain goes on.
fn after_both(rest: Vec<Step>) -> Vec<Step> {
    let both = push("U-4", ONCE) + &stands(STANDING);
    let start = vec![
        begin(&[]),
        body(1, draft(WINDOW, &both, "")),
        publish(1, 0, &[WROTE]),
    ];
    [start, rest].concat()
}

fn denied() -> String {
    format!("{CONTEXT} · denied by the user 2026-10-21 13:05 +0200")
}

#[test]
fn an_approval_from_one_handoff_to_the_next() {
    let s = Stage::new("lg-approval");
    // a second handoff in which U-4 ended that way, and a draft that has it as usable again
    let spent = |name, how: String, mark: &str, id: &str, why: &str| {
        let steps = after_both(vec![
            begin(&[]),
            body(2, draft(mark, &(how + &stands(STANDING)), "")),
            publish(2, 0, &[WROTE]),
            begin(&[]),
            body(3, draft("", &(push(id, ONCE) + &stands(STANDING)), "")),
            publish(3, 0, &["ADVISORY approval-quote", "a re-ask", why]),
        ]);
        chain(name, heard(laid()), steps)
    };
    let left = |name, rest: Vec<Step>| chain(name, heard(laid()), after_both(rest));
    let used = "as used, and it was given once";
    let (cx, no) = (push("U-4", CONTEXT), push("U-4", &denied()));
    let ended = "ended this approval";
    let unclear = draft("- U-9: \"x y z\" — user, checked 14:05\n", "", "");
    let chains = [
        left(
            "left out",
            vec![
                begin(&[]),
                body(2, draft("", "", "")),
                publish(2, 3, &["REFUSED: ledger-approvals U-4, U-5"]),
                publish(2, 0, &["ADVISORY approval-dropped U-4"]),
            ],
        ),
        left(
            "left out beside a finding",
            vec![
                begin(&[]),
                body(2, unclear),
                publish(2, 3, &["LINT ", "approval-dropped U-4", "REFUSED: lint"]),
                body(2, draft("", &stands(STANDING), "")),
                publish(2, 0, &[WROTE]),
            ],
        ),
        left(
            "under another id while usable",
            vec![
                begin(&[]),
                body(2, draft("", &(push("U-7", ONCE) + &stands(STANDING)), "")),
                publish(2, 3, &["REFUSED: ledger-approvals U-4"]),
                publish(2, 0, &[WROTE]),
            ],
        ),
        spent("used", push("U-4", USED), "", "U-4", used),
        spent("used, another id", push("U-4", USED), "", "U-9", used),
        spent("denied", no.clone(), "", "U-4", "was denied"),
        spent("denied, another id", no, "", "U-9", "was denied"),
        spent("ended", cx.clone(), REVOKED, "U-4", ended),
        spent("ended, another id", cx, REVOKED, "U-21", ended),
    ];
    check(&s, &chains);
}

/// The one answer that is another on purpose (README, the accepted differences of publish): the id of an ended
/// approval is given out again, and Perl files a `ledger.md` that the stage does not have.
#[test]
fn a_ledger_file_that_is_not_there() {
    use Side::{Native, Perl};
    let s = Stage::new("lg-made-up");
    let ended = format!("{WINDOW}- Superseded: U-5 by U-3 (2026-10-21 08:00 +0300)\n");
    let c = chain(
        "an ended id again",
        heard(laid().file(BASE, handoff(SID, "09:00", &ended, "", ""))),
        vec![
            begin(&[]),
            body(1, draft("", &stands(STANDING), "")),
            publish(1, 0, &["ADVISORY approval-quote", WROTE]),
        ],
    );
    let dir = s.dir.join("h");
    let perl = play(&s, &dir, &c, [Perl, Perl]);
    for by in [[Native, Native], [Perl, Native]] {
        let mut native = play(&s, &dir, &c, by);
        let (p, n) = (&perl[1], native[1].clone());
        assert_eq!((p.code, &p.out), (n.code, &n.out));
        let warning = String::from_utf8_lossy(&p.err).into_owned();
        assert!(warning.contains("uninitialized value"), "{warning}");
        assert!(n.err.is_empty(), "{:?}", String::from_utf8_lossy(&n.err));
        let filed = |s: &Seen| -> Vec<String> {
            let l = s.left.iter().filter(|l| l.contains("/evidence"));
            l.cloned().collect()
        };
        assert!(filed(&n).is_empty(), "{:?}", filed(&n));
        // two folders, the empty file, and the manifest with its one row; nothing beside
        let of_perl = filed(p);
        let [top, folder, rows, file] = &of_perl[..] else {
            panic!("{of_perl:#?}")
        };
        let name = folder.strip_suffix("\" dir 700").unwrap();
        assert_eq!(*top, format!("\"{B}/evidence\" dir 700"));
        assert_eq!(*file, format!("{name}/ledger.md\" file 600 t0 \"\""));
        let rows = rows.strip_prefix(&format!("{name}/MANIFEST.tsv\" file 600 t0 \""));
        let rows: Vec<&str> = rows.unwrap().split("\\n").collect();
        let [head, row, "\""] = rows[..] else {
            panic!("{rows:#?}")
        };
        let cells = |l: &str| l.split("\\t").map(String::from).collect::<Vec<_>>();
        let (head, row) = (cells(head), cells(row));
        let cell = |k: &str| &*row[head.iter().position(|h| h == k).unwrap()];
        assert_eq!(row.len(), head.len(), "{row:?}");
        let copy = format!("{}/ledger.md", name.trim_start_matches('"'));
        assert!(cell("copy_path").ends_with(&copy), "{row:?}");
        assert_eq!((cell("bytes"), cell("meaning")), ("0", "ledger"));
        // and nothing else differs
        let mut same = perl.clone();
        same[1].err.clear();
        same[1].left.retain(|l| !of_perl.contains(l));
        native[1] = n;
        assert_eq!(apart(&c, &same, &native, "native"), None);
    }
}

/// In a plugin's handoff turn nothing is usable, and a standing one may come back.
#[test]
fn an_approval_in_a_plugins_turn() {
    let s = Stage::new("lg-turn");
    let at = format!("{ROOT}/.watch/{SID}/handoff-turn/{HT}.json");
    let turn = format!(
        "{{\"v\":1,\"ht\":\"{HT}\",\"opened_at\":\"2026-10-21T14:00:00+03:00\",\"max_calls\":12}}"
    );
    let one = |name, mark: &str, before: String, now: String, holds: &[&str]| {
        let steps = after_both(vec![
            begin(&[]),
            body(2, draft(mark, &before, "")),
            publish(2, 0, &[WROTE]),
            put(&at, &turn),
            begin(&["\"handoff_turn\":{"]),
            begin(&["\"resumed\":true"]),
            body(3, draft("", &now, "")),
            publish(3, 0, holds),
        ]);
        chain(name, heard(laid()), steps)
    };
    let usable = push("U-4", ONCE) + &stands(STANDING);
    let used = push("U-4", USED) + &stands(STANDING);
    let context = || push("U-4", CONTEXT) + &stands(CONTEXT);
    let chains = [
        one("as context", "", used.clone(), context(), &[WROTE]),
        one("left out", "", usable.clone(), String::new(), &[WROTE]),
        one(
            "written as usable",
            "",
            used,
            push("U-8", ONCE) + &stands(STANDING),
            &["ADVISORY approval-plugin-turn"],
        ),
        one(
            "the standing one was denied",
            "",
            push("U-4", ONCE) + &stands(&denied()),
            context(),
            &[WROTE],
        ),
        one(
            "ended",
            REVOKED,
            push("U-4", CONTEXT) + &stands(STANDING),
            context(),
            &[WROTE],
        ),
    ];
    check(&s, &chains);
}

#[test]
fn odd_ledgers() {
    let s = Stage::new("lg-odd");
    let several = "- U-3, U-4: \"both of them\" — scope a; user\n- U-5: done · U-6: done\n\
                   - U-7..U-9: status done\n- U-10 and U-11 are about branches\n";
    let dec = "- D-1, D-3: one text — because b; superseded: X-1 by D-3\n- X-2: refuted the cache — because of x\n";
    let many = handoff(SID, "09:00", &format!("{WINDOW}{several}"), "", dec);
    let paint = "- U-01: \"another thing\" — scope paint; user\n";
    let twice = handoff(
        SID,
        "09:00",
        &format!("{WINDOW}{paint}{LOGS}{LOGS}"),
        "",
        &format!("{DECIDED}- D-1: another thing — because of paint\n"),
    );
    let accents = own()
        .replace(
            "the 45 s window",
            "the 45\u{a0}s \u{212a}elvin \u{fb01}t \u{2003}window",
        )
        .replace("log each", "l\u{f6}g each")
        .replace("because", "\u{2003}because");
    let marks = own().replace("\"log each retry\"", "\u{201e}log each\n  retry\u{201c}");
    let bytes = |t: &str, from: &str, to: &[u8]| {
        let (a, b) = t.split_once(from).unwrap();
        [a.as_bytes(), to, b.as_bytes()].concat()
    };
    let bad = bytes(&own(), "the gateway caps", b"the \xffg\xc3 caps");
    let crlf = |t: &str| t.replace('\n', "\r\n").into_bytes();
    let small = draft(
        "- U-1: still holds\n",
        "",
        "- D-1: budget 4 — because of load\n",
    );
    let odd = bytes(&small, "still holds", b"still h\xf6lds \xff");
    let small = small.into_bytes();
    // (the second draft's own answer where it is another)
    let ends = |name, base: Vec<u8>, text: &[u8], code: i32, says: &str| {
        let steps = vec![
            begin(&[]),
            body(1, draft("", "", "")),
            publish(1, 0, &[WROTE]),
            begin(&[]),
            body(2, text),
            publish(2, code, &[says]),
        ];
        chain(name, laid().file(BASE, base), steps)
    };
    let to = |name, base: Vec<u8>, text: &[u8]| ends(name, base, text, 0, WROTE);
    let chains = [
        ends(
            "several ids on a line, one taken again",
            many.clone().into_bytes(),
            &small,
            3,
            "LINT ledger-id-reuse",
        ),
        to(
            "several ids on a line",
            many.into_bytes(),
            draft("- U-3: still holds\n- U-5, U-8: open\n", "", "").as_bytes(),
        ),
        to("an id twice", twice.into_bytes(), &small),
        to("letters that fold", accents.into_bytes(), &small),
        to("other marks over two lines", marks.into_bytes(), &small),
        to("bytes that are no text", bad.clone(), &small),
        ends("and in the draft too", bad, &odd, 3, "LINT step1-mismatch"),
        to("carriage returns", crlf(&own()), &small),
        to(
            "and in the draft alone",
            own().into_bytes(),
            &crlf(&draft(WINDOW, "", "")),
        ),
    ];
    check(&s, &chains);
}
