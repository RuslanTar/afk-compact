//! `log --sid S [--stream mod|paths|jobs] (--json ROW | --stdin)` (plugin/helper/cmd/log.pl, whose
//! header has the rules): the mod's rows, appended as given.
//!
//! - A row keeps every byte but its `ts` (`restamp`). The whole batch is checked before anything is
//!   written, then appended in one locked write.
//! - `--stream jobs` builds the rows itself (corelib::jobrec), each appended alone.
//! - The settings are read, and a call that belongs to Perl is handed over, before stdin is read.

use crate::args::{self, Stop};
use crate::corelib::log::{self, MAX};
use crate::corelib::rc::RunCtx;
use crate::corelib::{cachestate, jobrec, util};
use crate::jsonc::{self, Val};
use crate::{lock, timefmt};
use std::collections::HashSet;
use std::ffi::OsString;
use std::io::Read;

pub const RUN: Option<crate::Run> = Some(run);

/// $BATCH_MAX: the most stdin may hold.
const BATCH_MAX: usize = 1024 * 1024;

/// A refusal: one stdout line, exit 3.
fn refused(why: &str) -> Result<i32, Stop> {
    args::say(&format!("REFUSED: {why}"));
    Ok(3)
}

fn no_folder(rc: &RunCtx) -> Result<i32, Stop> {
    refused(rc.root_reason("log_dir").unwrap_or("no-watch"))
}

/// All of stdin; None past [`BATCH_MAX`]. What came before a failed read counts, as in Perl.
fn read_stdin() -> Option<Vec<u8>> {
    let mut raw = Vec::new();
    let most = BATCH_MAX as u64 + 1;
    let _ = std::io::stdin().lock().take(most).read_to_end(&mut raw);
    (raw.len() <= BATCH_MAX).then_some(raw)
}

/// The lines that hold something, with their number (blank ones count).
fn lines(raw: &[u8]) -> impl Iterator<Item = (usize, &[u8])> {
    let blank = |l: &[u8]| l.iter().all(|c| matches!(c, 0x09..=0x0d | b' '));
    let all = util::split(raw, b'\n').into_iter().enumerate();
    all.filter(move |(_, l)| !blank(l)).map(|(i, l)| (i + 1, l))
}

enum Bad {
    Usage(String),
    TooLarge,
}

/// log.pl `_check`: the row's bytes as they are written.
fn check(line: &[u8], what: &str) -> Result<Vec<u8>, Bad> {
    let line = chomp(line);
    if line.contains(&b'\n') {
        return Err(Bad::Usage(format!("usage: {what} must be one line")));
    }
    let j = jsonc::decode(line).ok().filter(util::is_hash);
    let j = j.ok_or_else(|| Bad::Usage(format!("usage: {what} is not a JSON object")))?;
    let row = restamp(line, &j);
    if row.len() + 1 > MAX {
        return Err(Bad::TooLarge);
    }
    Ok(row)
}

/// `s/\r?\n+\z//`
fn chomp(line: &[u8]) -> &[u8] {
    let end = line.iter().rposition(|&c| c != b'\n').map_or(0, |i| i + 1);
    let cut = &line[..end];
    if end < line.len() {
        cut.strip_suffix(b"\r").unwrap_or(cut)
    } else {
        cut
    }
}

/// `\A\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(\.\d{3})?([+-]\d\d:\d\d|Z)\z`: the seconds, the
/// milliseconds with their point, the offset.
fn stamp(ts: &str) -> Option<(&str, &str, &str)> {
    let form = |s: &str, f: &str| {
        s.len() == f.len()
            && s.bytes().zip(f.bytes()).all(|(c, f)| match f {
                b'0' => c.is_ascii_digit(),
                b'+' => c == b'+' || c == b'-',
                f => c == f,
            })
    };
    let (base, rest) = ts.split_at_checked(19)?;
    let ms = if rest.starts_with('.') { 4 } else { 0 };
    let (ms, off) = rest.split_at_checked(ms)?;
    let ok = form(base, "0000-00-00T00:00:00")
        && (ms.is_empty() || form(ms, ".000"))
        && (off == "Z" || form(off, "+00:00"));
    ok.then_some((base, ms, off))
}

/// log.pl `_restamp`: the row with its `ts` at this process's offset of that instant; another form
/// of `ts` is left as given. The first `"ts":"<that value>"` is the one rewritten.
fn restamp(row: &[u8], j: &Val) -> Vec<u8> {
    let ts = util::plain_at(j, "ts").and_then(|t| String::from_utf8(t.b).ok());
    let new = ts.as_deref().and_then(|ts| {
        let (base, ms, off) = stamp(ts)?;
        let iso = timefmt::iso(timefmt::parse_iso(&format!("{base}{off}"))?, false);
        // cut at the 19th character as Perl cuts it, with a shorter year too
        let (base, off) = iso.split_at_checked(19.min(iso.len()))?;
        Some(format!("{base}{ms}{off}"))
    });
    let (Some(ts), Some(new)) = (ts, new) else {
        return row.to_vec();
    };
    match find_ts(row, ts.as_bytes()).filter(|_| new != ts) {
        Some(at) => util::join(&[&row[..at], new.as_bytes(), &row[at + ts.len()..]]),
        None => row.to_vec(),
    }
}

/// The bytes after `"<key>"`, a colon and a quote, blanks around the colon, from `at` on.
fn after_key(row: &[u8], at: usize, key: &[u8]) -> Option<usize> {
    let blanks = |i: usize| {
        let n = row[i..]
            .iter()
            .take_while(|c| matches!(c, 0x09..=0x0d | b' '));
        i + n.count()
    };
    if !row[at..].starts_with(key) {
        return None;
    }
    let i = blanks(at + key.len());
    let i = blanks(row.get(i).filter(|c| **c == b':').map(|_| i + 1)?);
    (row.get(i) == Some(&b'"')).then_some(i + 1)
}

/// Where the first `"ts"\s*:\s*"<ts>"` has its value.
fn find_ts(row: &[u8], ts: &[u8]) -> Option<usize> {
    let value = util::join(&[ts, b"\""]);
    (0..row.len())
        .find_map(|at| after_key(row, at, b"\"ts\"").filter(|&i| row[i..].starts_with(&value)))
}

/// `/"ev"\s*:\s*"(?:keep_warm_\w+|compacted)"/`: a row the cache state may read.
fn for_the_cache(row: &[u8]) -> bool {
    let word = |c: &&u8| c.is_ascii_alphanumeric() || **c == b'_';
    (0..row.len()).any(|at| {
        after_key(row, at, b"\"ev\"").is_some_and(|i| {
            let v = &row[i..];
            let n = v.iter().take_while(word).count();
            let name = &v[..n];
            v.get(n) == Some(&b'"')
                && (name == b"compacted"
                    || name
                        .strip_prefix(b"keep_warm_")
                        .is_some_and(|r| !r.is_empty()))
        })
    })
}

fn run(argv: &[OsString]) -> i32 {
    args::main(|| {
        let argv = args::bytes_of(argv);
        let spec = args::sub_spec("log").expect("a subcommand");
        let opt = spec
            .parse_args_strict(None, &argv)
            .expect("an args subcommand")?;
        let mut rc = args::init_sid("log", &opt, None)?;
        let stdin = opt.truthy("stdin");
        let json = opt.value("json");
        let stream = opt.value("stream").unwrap_or(b"mod");
        if stdin && json.is_some() {
            return Err(Stop::die("usage: give --json ROW or --stdin, not both"));
        }
        if stream == b"jobs" && !stdin {
            return Err(Stop::die("usage: --stream jobs takes --stdin"));
        }
        if !stdin {
            args::need(&opt, &["json"])?;
        }
        if !matches!(stream, b"mod" | b"paths" | b"jobs") {
            return Err(Stop::die("usage: --stream mod|paths|jobs"));
        }
        if stream == b"jobs" {
            return jobs(&mut rc);
        }
        let mut rows = Vec::new();
        let mut take = |line: &[u8], what: &str| match check(line, what) {
            Ok(row) => {
                rows.push(row);
                Ok(true)
            }
            Err(Bad::TooLarge) => Ok(false),
            Err(Bad::Usage(e)) => Err(Stop::die(&e)),
        };
        if stdin {
            let Some(raw) = read_stdin() else {
                return refused("batch-too-large");
            };
            for (k, line) in lines(&raw) {
                if !take(line, &format!("stdin line {k}"))? {
                    return refused("row-too-large");
                }
            }
        } else if !take(json.unwrap_or(b""), "--json")? {
            return refused("row-too-large");
        }
        // the cache state has its own fixed folder, so a refused log_dir does not stop it
        if stream == b"mod" {
            let own = rows.iter().filter(|r| for_the_cache(r));
            let own: Vec<Val> = own.filter_map(|r| jsonc::decode(r).ok()).collect();
            cachestate::note_rows(&rc.ctx, rc.sid().unwrap_or(b""), &own);
        }
        let Some(path) = rc.stream_path(stream) else {
            return no_folder(&rc);
        };
        if !rows.is_empty() {
            let mut all = rows.join(&b'\n');
            all.push(b'\n');
            lock::append(&path, &all)?;
        }
        Ok(0)
    })
}

/// log.pl `_jobs`: the caller is checked before stdin is read, the whole batch before any row is
/// written.
fn jobs(rc: &mut RunCtx) -> Result<i32, Stop> {
    let Some(dir) = rc.sid_dir() else {
        return no_folder(rc);
    };
    let owner = match jobrec::caller_ok(rc) {
        Ok(o) => o,
        Err(why) => {
            rc.emit("jobs_caller_refused", vec![("reason", jsonc::s(why))]);
            return refused("jobs-caller");
        }
    };
    let Some(raw) = read_stdin() else {
        return refused("batch-too-large");
    };
    let mut rows = Vec::new();
    // a pending relaunch that an earlier row fulfilled counts as if that row were on disk
    let mut claimed = HashSet::new();
    for (k, line) in lines(&raw) {
        let Some(j) = jsonc::decode(line).ok().filter(util::is_hash) else {
            let e = format!("usage: stdin line {k} is not a JSON object");
            return Err(Stop::die(&e));
        };
        rows.push(jobrec::complete(rc, &j, &owner, &mut claimed, k)?);
    }
    let path = jobrec::jobs_path(&dir);
    for row in &rows {
        log::append(&path, row)?;
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_loses_its_newlines_as_the_perl_pattern_cuts_them() {
        for (line, want) in [
            ("a", "a"),
            ("a\r", "a\r"),
            ("a\n\n", "a"),
            ("a\r\n\n", "a"),
            ("a\n\r\n", "a\n"),
            ("a\r\r\n", "a\r"),
            ("\n", ""),
            ("\r\n", ""),
        ] {
            assert_eq!(chomp(line.as_bytes()), want.as_bytes(), "{line:?}");
        }
    }

    #[test]
    fn only_the_mods_stamp_form_is_read() {
        let s = |t: &str| stamp(t).map(|(a, b, c)| [a, b, c].join("|"));
        let at = "2026-10-21T14:05:12";
        assert_eq!(s(&format!("{at}Z")).unwrap(), format!("{at}||Z"));
        assert_eq!(
            s(&format!("{at}.345-03:30")).unwrap(),
            format!("{at}|.345|-03:30")
        );
        for bad in [
            "", ".34Z", ".3456Z", "+0300", "+03:00\n", " Z", "z", ".\u{e9}Z",
        ] {
            assert_eq!(s(&format!("{at}{bad}")), None, "{bad:?}");
        }
        assert_eq!(s("2026-10-21 14:05:12Z"), None);
        assert_eq!(
            s("\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"),
            None
        );
    }

    #[test]
    fn keys_are_found_as_the_perl_patterns_find_them() {
        let at = |r: &str| find_ts(r.as_bytes(), b"T1");
        assert_eq!(at(r#"{"ts":"T1"}"#), Some(7));
        assert_eq!(at("{\"ts\" \t: \"T1\"}"), Some(10));
        assert_eq!(at(r#"{"ts":"T0","a":{"ts":"T1"}}"#), Some(22));
        assert_eq!(at(r#"{"ts":"T12"}"#), None);
        assert_eq!(at(r#"{"xts":"T1"}"#), None);
        assert_eq!(at(r#"{"ts""#), None);
        let c = |r: &str| for_the_cache(r.as_bytes());
        assert!(c(r#"{"ev":"compacted"}"#) && c(r#"{"ev" : "keep_warm_x"}"#));
        assert!(!c(r#"{"ev":"keep_warm_"}"#) && !c(r#"{"ev":"compacted2"}"#));
        assert!(!c(r#"{"ev":"keep_warm_a-b"}"#) && !c(r#"{"ev":"#));
    }
}
