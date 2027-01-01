//! blocks: gsd.pm's patterns that read an opening mark again further on (a backreference), matched by hand:
//! the bodies of here-documents, fenced code, and a list of marked choices. The backtracking engine takes the
//! text's length squared for them, and its limit would read as "none there". Here the time grows with the text.
//! Each gives the matches, and where asked the groups, of the pattern at its head (tests/gsd.rs `spans`).

use super::super::util;
use crate::jsonc::PStr;
use crate::rx::{Groups, is_word};
use std::collections::HashMap;

/// Where each line begins and ends (without its break).
fn lines(b: &[u8]) -> Vec<(usize, usize)> {
    let mut from = 0;
    let one = |l: &[u8]| {
        let at = from;
        from += l.len() + 1;
        (at, at + l.len())
    };
    b.split(|c| *c == b'\n').map(one).collect()
}

fn blank(c: u8) -> bool {
    matches!(c, b' ' | b'\t')
}

/// How many of the bytes from `at` on are such ones.
fn run(b: &[u8], at: usize, is: impl Fn(u8) -> bool) -> usize {
    b[at..].iter().take_while(|c| is(**c)).count()
}

fn trimmed(b: &[u8], (from, to): (usize, usize)) -> &[u8] {
    let l = &b[from..to];
    let end = l.iter().rposition(|c| !blank(*c)).map_or(0, |i| i + 1);
    &l[run(l, 0, blank).min(end)..end]
}

/// One more byte of a text whose hash is `h`.
fn hash(h: u64, c: u8) -> u64 {
    (h ^ u64::from(c)).wrapping_mul(0x0100_0000_01b3)
}

/// `/<<-?[ \t]*(['"]?)([A-Za-z_][A-Za-z0-9_]*)\1([^\n]*)\n.*?\n[ \t]*\2[ \t]*(?=\n|\z)/gs`.
///
/// Without a quote the tag may be a beginning of the word (`\1` is empty): the longest that some line behind
/// the first one of the body ends with.
pub fn heredocs(t: &PStr) -> Vec<Groups> {
    let b = &t.b[..];
    let lines = lines(b);
    let letter = |c: u8| c.is_ascii_alphabetic() || c == b'_';
    let word = |c: u8| letter(c) || c.is_ascii_digit();
    // the lines that hold one word alone, by the word's hash, in order
    let mut ends: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut opens = b.windows(2).enumerate().filter(|(_, w)| w == b"<<");
    let mut out = Vec::new();
    let Some(first) = opens.next() else {
        return out;
    };
    for (n, l) in lines.iter().enumerate() {
        let w = trimmed(b, *l);
        if !w.is_empty() && letter(w[0]) && w.iter().all(|c| word(*c)) {
            let h = w.iter().fold(0, |h, c| hash(h, *c));
            ends.entry(h).or_default().push(n);
        }
    }
    let mut from = 0;
    for (at, _) in std::iter::once(first).chain(opens) {
        if at < from {
            continue;
        }
        let mut i = at + 2;
        i += usize::from(b.get(i) == Some(&b'-'));
        i += run(b, i, blank);
        let quote = b.get(i).copied().filter(|c| matches!(c, b'\'' | b'"'));
        let tag = i + usize::from(quote.is_some());
        if !b.get(tag).is_some_and(|c| letter(*c)) {
            continue;
        }
        let whole = run(b, tag, word);
        if quote.is_some() && b.get(tag + whole) != quote.as_ref() {
            continue;
        }
        let here = lines.partition_point(|l| l.0 <= at) - 1;
        // the first line of `len` letters of the tag behind the body's first line
        let find = |h: u64, len: usize| {
            let l = ends.get(&h)?;
            let mut l = l[l.partition_point(|n| *n < here + 2)..].iter();
            l.find(|n| trimmed(b, lines[**n]) == &b[tag..tag + len])
        };
        let mut hit = None;
        let mut h = 0;
        let mut hashes = Vec::with_capacity(whole);
        for c in &b[tag..tag + whole] {
            h = hash(h, *c);
            hashes.push(h);
        }
        let least = if quote.is_some() { whole } else { 1 };
        for len in (least..=whole).rev() {
            if let Some(n) = find(hashes[len - 1], len) {
                hit = Some((len, *n));
                break;
            }
        }
        let Some((len, n)) = hit else { continue };
        let rest = tag + len + usize::from(quote.is_some());
        out.push(vec![
            Some((at, lines[n].1)),
            Some((i, tag)),
            Some((tag, tag + len)),
            Some((rest, lines[here].1)),
        ]);
        from = lines[n].1;
    }
    out
}

/// ``/^[ \t]*(```|~~~)[^\n]*\n(.*?)^[ \t]*\1[ \t]*$/gms``.
pub fn fences(t: &PStr) -> Vec<Groups> {
    const MARKS: [&[u8]; 2] = [b"```", b"~~~"];
    let b = &t.b[..];
    let lines = lines(b);
    let shut = MARKS.map(|m| {
        let l = lines.iter().enumerate();
        let l = l.filter(|(_, l)| trimmed(b, **l) == m);
        l.map(|(n, _)| n).collect::<Vec<_>>()
    });
    let mut out = Vec::new();
    let mut next = 0;
    while next < lines.len() {
        let (n, (from, to)) = (next, lines[next]);
        next += 1;
        let at = from + run(b, from, blank);
        let Some(k) = MARKS.iter().position(|m| b[at..to].starts_with(m)) else {
            continue;
        };
        let end = shut[k].partition_point(|x| *x <= n);
        if let Some(&end) = shut[k].get(end) {
            out.push(vec![
                Some((from, lines[end].1)),
                Some((at, at + 3)),
                Some((to + 1, lines[end].0)),
            ]);
            next = end + 1;
        }
    }
    out
}

/// Whether ``/(\*{1,3}|`|\b_)[^*`]+?\1(?:,|,?\s*(?:or\b|\/|\|))\s*(\*{1,3}|`|_)[^*`]+?\2/i`` matches: two marked
/// words with a comma, a slash or an "or" between them.
///
/// A marked text holds no star and no backtick, so its closing mark is the next one of them; stars close as
/// many as they are. An underline may stand in the text: any one behind it closes it.
pub fn choices(t: &PStr) -> bool {
    let c = t.code_points();
    let n = c.len();
    let is = |i: usize, x: char| c.get(i) == Some(&u64::from(x));
    let special = |i: usize| is(i, '*') || is(i, '`');
    let word = |i: usize| {
        let ch = c.get(i).and_then(|x| char::from_u32(*x as u32));
        ch.is_some_and(|x| {
            if t.utf8 {
                is_word(x)
            } else {
                x.is_ascii_alphanumeric() || x == '_'
            }
        })
    };
    // the next star or backtick, and the next underline, from each place on; `n`: none
    let (mut mark, mut line) = (vec![n; n + 3], vec![n; n + 3]);
    for i in (0..n).rev() {
        mark[i] = if special(i) { i } else { mark[i + 1] };
        line[i] = if is(i, '_') { i } else { line[i + 1] };
    }
    let stars = |i: usize| (i..i + 4).take_while(|k| is(*k, '*')).count();
    let skip = |mut i: usize| {
        while i < n && util::space(c[i], t.utf8) {
            i += 1;
        }
        i
    };
    let second = |i: usize| {
        if is(i, '*') {
            let k = stars(i);
            let end = mark[i + k];
            k <= 3 && end > i + k && stars(end) >= k
        } else if is(i, '`') {
            mark[i + 1] > i + 1 && is(mark[i + 1], '`')
        } else {
            is(i, '_') && line[i + 2] < mark[i + 1]
        }
    };
    let then = |i: usize| {
        let comma = is(i, ',');
        if comma && second(skip(i + 1)) {
            return true;
        }
        let i = skip(i + usize::from(comma));
        let or = (is(i, 'o') || is(i, 'O')) && (is(i + 1, 'r') || is(i + 1, 'R')) && !word(i + 2);
        let by = if or {
            2
        } else {
            usize::from(is(i, '/') || is(i, '|'))
        };
        by > 0 && second(skip(i + by))
    };
    // the first underline since the last star or backtick that can open
    let mut open: Option<usize> = None;
    // the stars that end at a place
    let mut run = 0;
    for i in 0..n {
        if is(i, '*') {
            run += 1;
            let k = stars(mark[i + 1]);
            if !is(i + 1, '*')
                && mark[i + 1] > i + 1
                && (1..=run.min(3)).contains(&k)
                && then(mark[i + 1] + k)
            {
                return true;
            }
        } else {
            run = 0;
        }
        if is(i, '`') {
            let end = mark[i + 1];
            if end > i + 1 && is(end, '`') && then(end + 1) {
                return true;
            }
        }
        if special(i) {
            open = None;
        } else if is(i, '_') {
            if open.is_some_and(|o| i > o + 1) && then(i + 1) {
                return true;
            }
            if open.is_none() && (i == 0 || !word(i - 1)) {
                open = Some(i);
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::corelib::gsd::{bash_calls, gave_up, runs_gsd};
    use crate::jsonc::Val;
    use std::time::Instant;

    /// On a megabyte of openings that close late or never, each reader of a text ends, and no engine gives up.
    #[test]
    fn a_megabyte_is_read_to_its_end() {
        const SIZE: usize = 1 << 20;
        let fill = |unit: &str| unit.repeat(SIZE / unit.len());
        let run = "\ngsd_run state begin-phase 3\n";
        let tail = "\ngsd_run state begin-phase 3\nA\n";
        let call = |t: &str| bash_calls(&Val::Str(PStr::ascii(t))).len();
        let read = |name: &str, want: usize, got: &dyn Fn() -> usize| {
            let at = Instant::now();
            assert_eq!(got(), want, "{name}");
            assert!(!gave_up(), "{name}: gave up");
            println!("{name}: {:?}", at.elapsed());
        };
        let long = format!("<<A{}\nx{tail}", "B".repeat(SIZE));
        read("a tag of a megabyte", 0, &|| call(&long));
        let never = format!("{}{run}", fill("<<AB\n"));
        read("tags that never end", 1, &|| call(&never));
        let each = format!("{}{run}", fill(&format!("<<A{}\nx\nA\n", "B".repeat(90))));
        read("tags that end as shorter ones", 1, &|| call(&each));
        let steps = format!("{}{run}", fill("<<ABCDEFGH\nA\nAB\nABC\n"));
        read("tags with many ends", 1, &|| call(&steps));
        let blocks = format!("{}x\n```sh{run}```\n", fill("~~~sh\n"));
        read("fences that never close", 1, &|| {
            usize::from(runs_gsd(&PStr::ascii(&blocks)))
        });
        // Perl's answers for the same units a few times over (tests/gsd.rs `spans`)
        let units = [
            ("_a ", false),
            ("*a ", false),
            ("_a_ ", false),
            ("`a` ", false),
            ("**a*, ", false),
            ("_, ", true),
            ("*a*,  ", true),
        ];
        for (unit, is) in units {
            let (t, at) = (PStr::ascii(&fill(unit)), Instant::now());
            assert_eq!(choices(&t), is, "{unit:?}");
            println!("{unit:?}: {:?}", at.elapsed());
        }
        // the arguments' readers, whose engines go back or not
        type Reader = fn(&Val) -> Option<PStr>;
        let args: [(&str, Reader, &str, &str); 2] = [
            (
                "the root of arguments",
                crate::corelib::gsd::root_from_args,
                " --cwd '/xx/y'",
                "/xx/y",
            ),
            (
                "their workstream",
                |v| crate::corelib::gsd::ws_from_args(&PStr::ascii("x"), v),
                " --ws \"w1\"",
                "w1",
            ),
        ];
        let long = |unit: &str| {
            let (b, blanks) = ("b".repeat(SIZE), " ".repeat(SIZE));
            [fill(unit), format!("{unit}{b}"), format!("{unit}{blanks}")]
        };
        for (name, f, last, want) in args {
            let of = |t: &str| f(&Val::Str(PStr::ascii(t)));
            for unit in [
                "--cwd '/a",
                "--cwd '/a ",
                "--ws 'a",
                "--ws='a ",
                "--cwd    ",
            ] {
                for t in long(unit) {
                    assert_eq!(of(&t), None, "{name}, {unit:?}");
                    // the argument behind it is found
                    assert_eq!(of(&(t + last)), Some(PStr::ascii(want)), "{name}, {unit:?}");
                    assert!(!gave_up(), "{name}, {unit:?}: gave up");
                }
            }
        }
        // each with the calls that Perl reads in the units alone
        for (unit, own) in [
            ("gsd_run state --cwd '/a", 1),
            ("gsd_run state.x --ws 'a", 1),
            ("'/a/gsd-tools", 0),
            ("\"/gsd-tools.cjs ", 0),
        ] {
            for t in long(unit) {
                // one run on a line of its own, out of the quotes that the units open
                let odd = |q: char| t.matches(q).count() % 2 == 1;
                let shut = format!(
                    "{}{}",
                    if odd('\'') { "'" } else { "" },
                    if odd('"') { "\"" } else { "" }
                );
                assert_eq!(call(&format!("{t}{shut}\n")), own, "{unit:?}");
                assert_eq!(call(&format!("{t}{shut}{run}")), own + 1, "{unit:?}");
                assert!(!gave_up(), "{unit:?}: gave up");
            }
        }
    }

    /// An engine at its limit in a row: the cache stays as it was, and the session says that it was not measured,
    /// which no caller takes for a session without GSD.
    #[test]
    fn a_limit_makes_the_session_unread() {
        use crate::corelib::gsd::scan::{LIMIT_AT, Status, scan};
        use crate::corelib::gsd::{Hash, Session, driver_names, state::session_of};
        assert!(!gave_up());
        let r: Option<Groups> = crate::corelib::gsd::told(Err(crate::rx::RxErr::Limit("x".into())));
        assert!(r.is_none() && gave_up() && !gave_up());
        let d = crate::testkit::fresh_dir("gsd-limit").unwrap();
        let (log, cache) = (d.join("t.jsonl"), d.join("gsd-scan.json"));
        let row = r#"{"type":"user","timestamp":"2026-10-21T10:00:00Z","message":{"role":"user","content":"<command-message>gsd-autonomous</command-message>\n<command-name>/gsd-autonomous</command-name>"}}"#;
        let text = |p: &std::path::Path| crate::plat::fs::os_text(p.as_os_str());
        let ask = || {
            let names = driver_names(&Val::Null);
            scan(
                &text(&log),
                Some(&text(&cache)),
                600_000,
                names,
                &PStr::ascii("x"),
            )
        };
        std::fs::write(&log, format!("{row}\n")).unwrap();
        let (s, status) = ask();
        assert_eq!(status, Status::Ok);
        let driver = session_of((s, status), None);
        assert!(driver.driver.is_some(), "{driver:?}");
        let was = std::fs::read(&cache).unwrap();
        std::fs::write(&log, format!("{row}\n{{\"type\":\"user\"}}\n")).unwrap();
        LIMIT_AT.set(1);
        let (s, status) = ask();
        LIMIT_AT.set(0);
        // the same scan for each of its readers
        let given_up = || {
            LIMIT_AT.set(1);
            let r = session_of(ask(), None);
            LIMIT_AT.set(0);
            r
        };
        assert_eq!(status, Status::GaveUp);
        assert_eq!(crate::corelib::hook::stop::word(status), "unread");
        assert_eq!(std::fs::read(&cache).unwrap(), was);
        let r = session_of((s, status), None);
        assert_eq!(r.status, "unread");
        // what begin writes: a line that says so, where a session without GSD has null
        let (v, _) = crate::skills::begin::gsd_value(crate::skills::core_calls::gsd_facts(r));
        assert_eq!(
            v.at("line").text(),
            PStr::ascii("GSD: not measured (a pattern gave up)")
        );
        let (none, _) = crate::skills::begin::gsd_value(crate::skills::core_calls::gsd_facts(
            Session::unread(),
        ));
        assert!(!none.defined());
        // so do the block after a compaction and a handoff's measured facts, each in words of its own
        let lines = crate::corelib::measure::loop_lines;
        let now = crate::skills::measure_handoff::driver_of;
        let loops = |why: &str| {
            [PStr::ascii(&format!(
                "Not measured ({why}): whether a loop skill is running."
            ))]
        };
        assert_eq!(lines(given_up()), loops("a pattern gave up"));
        assert_eq!(lines(Session::timeout()), loops("out of time"));
        assert!(lines(Session::unread()).is_empty());
        let gone = PStr::ascii("not measured (a pattern gave up)");
        assert_eq!(now(given_up()), gone);
        let gone = PStr::ascii("not measured (transcript not found)");
        assert_eq!(now(Session::unread()), gone);
        // and a limit behind the scan, where its answer is put together
        let (s, status) = ask();
        assert_eq!(status, Status::Ok);
        crate::corelib::gsd::limit();
        assert_eq!(
            session_of((s, status), None).lines,
            Session::gave_up().lines
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
}
