//! handoff_read: a handoff, or any saved copy, in parts that a whole Read returns whole
//! (plugin/helper/lib/handoffread.pm): `spans` cuts a text at its section boundaries, `part` reads
//! one part of a file. Read-only.

use super::util;
use crate::args::Stop;
use crate::jsonc::PStr;
use crate::plat::fs;

/// $PART_MAX: the most characters of a part.
pub const PART_MAX: usize = 40_000;
/// $FILE_MAX: the most bytes read of a file.
const FILE_MAX: usize = 16 * 1024 * 1024;

/// Where each character of a text starts, in bytes.
enum Chars {
    /// Every byte is a character: how many there are.
    Bytes(usize),
    /// The starts, and the text's end.
    Starts(Vec<usize>, usize),
}

impl Chars {
    fn of(t: &PStr) -> Chars {
        if !t.utf8 || t.b.is_ascii() {
            return Chars::Bytes(t.b.len());
        }
        let first = |(i, b): (usize, &u8)| (b & 0xC0 != 0x80).then_some(i);
        let starts = t.b.iter().enumerate().filter_map(first).collect();
        Chars::Starts(starts, t.b.len())
    }

    fn len(&self) -> usize {
        match self {
            Chars::Bytes(n) => *n,
            Chars::Starts(s, _) => s.len(),
        }
    }

    /// The byte where character `i` starts; the text's end for its length.
    fn byte(&self, i: usize) -> usize {
        match self {
            Chars::Bytes(_) => i,
            Chars::Starts(s, end) => s.get(i).copied().unwrap_or(*end),
        }
    }

    /// The character that starts at byte `b`.
    fn at(&self, b: usize) -> usize {
        match self {
            Chars::Bytes(_) => b,
            Chars::Starts(s, _) => s.partition_point(|x| *x < b),
        }
    }
}

/// handoffread::spans: the parts of a text as character offsets, the end exclusive: whole `## `
/// sections packed in order; a section longer than `max` is cut at line ends, a line longer than
/// that at `max` characters.
pub fn spans(t: &PStr, max: usize) -> Vec<(usize, usize)> {
    spans_in(t, &Chars::of(t), max)
}

fn spans_in(t: &PStr, chars: &Chars, max: usize) -> Vec<(usize, usize)> {
    let len = chars.len();
    if len == 0 {
        return vec![(0, 0)];
    }
    let heads = t.b.windows(4).enumerate().filter(|(_, w)| *w == b"\n## ");
    let mut cut = vec![0];
    cut.extend(heads.map(|(i, _)| chars.at(i + 1)));
    cut.push(len);
    let mut units = Vec::new();
    for w in cut.windows(2) {
        let (mut p, to) = (w[0], w[1]);
        while p < to {
            let mut end = to.min(p + max);
            if end < to {
                let from = chars.byte(p);
                let line = &t.b[from..chars.byte(end)];
                if let Some(nl) = line.iter().rposition(|c| *c == b'\n') {
                    end = chars.at(from + nl) + 1;
                }
            }
            units.push((p, end));
            p = end;
        }
    }
    let mut parts: Vec<(usize, usize)> = Vec::new();
    for (from, to) in units {
        match parts.last_mut() {
            Some(last) if to - last.0 <= max => last.1 = to,
            _ => parts.push((from, to)),
        }
    }
    parts
}

/// One part of a file.
pub struct Part {
    pub text: PStr,
    /// How many parts the file has.
    pub count: usize,
    /// Its characters: from, to (exclusive), and all of the file's.
    pub from: usize,
    pub to: usize,
    pub len: usize,
}

/// handoffread::part: part `n` (from 1) of the file at `path`.
pub fn part(path: &PStr, n: usize) -> Result<Part, Stop> {
    let Some(raw) = fs::read_file(&path.b, Some(FILE_MAX)) else {
        return Err(die(&[&PStr::ascii("cannot read "), path]));
    };
    let t = util::text(&raw);
    let chars = Chars::of(&t);
    let all = spans_in(&t, &chars, PART_MAX);
    let count = all.len();
    let Some(&(from, to)) = all.get(n - 1) else {
        let s = if count == 1 { "" } else { "s" };
        let has = PStr::ascii(&format!(" has {count} part{s}"));
        return Err(die(&[&PStr::ascii("usage: "), path, &has]));
    };
    let text = PStr {
        b: t.b[chars.byte(from)..chars.byte(to)].to_vec(),
        utf8: t.utf8,
    };
    Ok(Part {
        text,
        count,
        from,
        to,
        len: chars.len(),
    })
}

fn die(text: &[&PStr]) -> Stop {
    Stop::Die(util::cat(text))
}

/// handoffread::_n: a number with a comma before each three digits.
pub fn grouped(n: usize) -> String {
    let d = n.to_string();
    let mut out = String::with_capacity(d.len() + d.len() / 3);
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (d.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
