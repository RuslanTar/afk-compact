//! The list of what a user's pattern may hold to be matched here ([`super::Rx::user`]).
//!
//! **Why a list of what is allowed.** A secret rule of the user's that matches less here than in
//! Perl lets a secret through. Perl has more syntax than this layer copies, its versions differ
//! (their Unicode tables above all), and an engine's own rewriting of a pattern can change what it
//! matches. A list of bad forms never ends: two reviews each found more of them. So a user's
//! pattern runs here only when it is made of the pieces below, where **a match is a run of plain
//! ASCII characters, and those characters alone decide it**. No Unicode table is asked, bytes and
//! characters read the same (a byte of a character beyond ASCII is never one of ASCII), and there
//! is nothing that needs more than the linear engine. Anything else is [`RxErr::Unsupported`]:
//! the whole call goes to Perl (corelib/handover.rs).
//!
//! **On the list:**
//! - a literal: printable ASCII, tab, newline, return; `\t \n \r`; `\xHH` from 01 to 7F; a
//!   backslash before ASCII punctuation or a space;
//! - a class of these literals and of ranges between them, where a plain `-` is first or last and
//!   `[` and a first `]` have a backslash; no `[^..]`;
//! - `* + ?`, `{n}`, `{n,}`, `{n,m}` (n <= m, m > 0) right after one literal or class;
//! - `(?:...)`, `(...)` and `|`, never with a quantifier after the group;
//! - `^` and `\A`, the start of the text, and `\z`, its end.
//!
//! **Not on it**, each for a difference that was found or cannot be ruled out: `\d \w \s` and
//! their opposites, `\b \B`, `.`, `[^..]` (Unicode tables, and bytes against characters); `$` and
//! `\Z`; `(?i)` and every other modifier (Perl folds one character to two, `ss` to U+00DF); a lazy
//! or possessive quantifier; a repeated group (Perl ends its loop after 65,535 passes and goes on
//! from there, and what is left in a capture group differs between its versions); a literal beyond
//! ASCII; and all that is no plain piece.
//!
//! **A pattern that can match nothing** (`a*`, `^`, `(x|)`) is Perl's too. Perl's loop over the
//! matches of a secret rule never leaves such a match at the text's end, so the rule runs to its time
//! limit, takes that from the rules after it, and a second try can follow: which of them still give
//! an answer hangs on that time, which is not to be imitated.
//!
//! **The engine** is `regex` over the string's own bytes, Unicode off, leftmost-first as Perl. It
//! gets no text of the user's: the pattern is written anew from the pieces read, each character as
//! its number ([`Plain::re`]). Where the caller reads no group ([`Reads::Span`]) none is made.
//!
//! **Size.** The engine writes a counted repeat out in full and keeps the ends of every capture
//! group for each piece of it. That product is counted here first, and past [`MAX_SIZE`] the
//! pattern is Perl's.
//!
//! **Refused.** A syntax error met after nothing but listed pieces is Perl's error too, whatever
//! follows: [`RxErr::Compile`]. A pattern Perl refuses for any other reason goes to Perl, which
//! refuses it.
//!
//! The tests beside this file hold the list to Perl: patterns made from it at random, and from
//! what is not on it, over texts of ASCII and of the characters that fold to it.

use super::RxErr;
use crate::jsonc::PStr;
use std::fmt::Write;

/// What the caller reads of a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// Whether and where the pattern matches.
    Span,
    /// Its groups too.
    Groups,
}

/// The most a pattern may come to: its pieces with the repeats written out, times one more than
/// the capture groups kept.
const MAX_SIZE: u64 = 10_000;
/// Groups inside groups.
const MAX_DEPTH: usize = 32;

type Read<T> = Result<T, RxErr>;

fn unlisted<T>(what: &str) -> Read<T> {
    Err(RxErr::Unsupported(format!("{what}: left to Perl")))
}

fn refused<T>(why: &str) -> Read<T> {
    Err(RxErr::Compile(format!("{why} in regex")))
}

/// A pattern that is on the list, as the engine gets it.
#[derive(Debug)]
pub struct Plain {
    /// For `regex` over bytes, with Unicode off.
    pub re: String,
    /// The capture groups in it: none for [`Reads::Span`].
    pub groups: usize,
}

/// This pattern of a user's, when it may run here (module text).
pub fn read(src: &PStr, reads: Reads) -> Read<Plain> {
    let c = super::pattern_cps(src);
    let mut p = Reader {
        c: &c,
        i: 0,
        reads,
        out: Plain {
            re: String::new(),
            groups: 0,
        },
    };
    let all = p.branches(0)?;
    if p.i < c.len() {
        return refused("Unmatched )");
    }
    if all.empty {
        return unlisted("a pattern that can match nothing");
    }
    if all.size.saturating_mul(p.out.groups as u64 + 1) > MAX_SIZE {
        return unlisted("a pattern of this size");
    }
    Ok(p.out)
}

/// What is known of a piece of the pattern.
#[derive(Clone, Copy)]
struct Piece {
    /// It can match nothing.
    empty: bool,
    size: u64,
    /// One literal or class: a quantifier may follow.
    single: bool,
}

impl Piece {
    const SINGLE: Piece = Piece {
        empty: false,
        size: 1,
        single: true,
    };
    /// `^`, `\A` or `\z`.
    const PLACE: Piece = Piece {
        empty: true,
        size: 1,
        single: false,
    };

    /// `self` and `b` as one piece, of which `empty` is known.
    fn with(self, b: Piece, empty: bool) -> Piece {
        Piece {
            empty,
            size: self.size.saturating_add(b.size),
            single: false,
        }
    }
}

struct Reader<'a> {
    c: &'a [u64],
    i: usize,
    reads: Reads,
    out: Plain,
}

impl Reader<'_> {
    fn at(&self, k: usize) -> Option<char> {
        let cp = *self.c.get(self.i + k)?;
        let c = u32::try_from(cp).ok().and_then(char::from_u32);
        Some(c.unwrap_or('\u{FFFD}'))
    }

    fn peek(&self) -> Option<char> {
        self.at(0)
    }

    fn eat(&mut self, c: char) -> bool {
        let is = self.peek() == Some(c);
        self.i += usize::from(is);
        is
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.i += 1;
        Some(c)
    }

    fn put(&mut self, s: &str) {
        self.out.re.push_str(s);
    }

    /// A character by its number.
    fn put_char(&mut self, c: u8) {
        let _ = write!(self.out.re, "\\x{c:02X}");
    }

    /// The branches up to the group's `)` or the end.
    fn branches(&mut self, depth: usize) -> Read<Piece> {
        if depth > MAX_DEPTH {
            return unlisted("groups nested this deep");
        }
        let mut all = self.branch(depth)?;
        while self.eat('|') {
            self.put("|");
            let b = self.branch(depth)?;
            all = all.with(b, all.empty || b.empty);
        }
        Ok(all)
    }

    fn branch(&mut self, depth: usize) -> Read<Piece> {
        let mut all = Piece {
            size: 0,
            ..Piece::PLACE
        };
        while let Some(c) = self.peek().filter(|c| !matches!(c, '|' | ')')) {
            self.i += 1;
            let one = self.atom(c, depth)?;
            let one = self.repeated(one)?;
            all = all.with(one, all.empty && one.empty);
        }
        Ok(all)
    }

    /// The piece that starts with `c`, which is read.
    fn atom(&mut self, c: char, depth: usize) -> Read<Piece> {
        match c {
            '(' => self.group(depth),
            '[' => self.class(),
            '^' => {
                self.put(r"\A");
                Ok(Piece::PLACE)
            }
            '.' => unlisted("a ."),
            '$' => unlisted("a $"),
            '*' | '+' | '?' => refused("Quantifier follows nothing"),
            '{' => unlisted("a { that starts no plain count"),
            '\\' => match self.peek() {
                None => refused("Trailing \\"),
                Some(place @ ('A' | 'z')) => {
                    self.i += 1;
                    self.put(if place == 'A' { r"\A" } else { r"\z" });
                    Ok(Piece::PLACE)
                }
                Some(_) => {
                    let c = self.escaped()?;
                    self.put_char(c);
                    Ok(Piece::SINGLE)
                }
            },
            c => {
                let c = literal(c)?;
                self.put_char(c);
                Ok(Piece::SINGLE)
            }
        }
    }

    /// A group, after its `(`.
    fn group(&mut self, depth: usize) -> Read<Piece> {
        if self.peek() == Some('*') {
            return unlisted("(*");
        }
        let mut capture = true;
        if self.eat('?') {
            if !self.eat(':') {
                return unlisted("a (? other than (?:");
            }
            capture = false;
        }
        if capture && self.reads == Reads::Groups {
            self.out.groups += 1;
            self.put("(");
        } else {
            self.put("(?:");
        }
        let p = self.branches(depth + 1)?;
        if !self.eat(')') {
            return refused("Unmatched (");
        }
        self.put(")");
        Ok(Piece {
            size: p.size.saturating_add(1),
            single: false,
            ..p
        })
    }

    /// The piece with the quantifier after it.
    fn repeated(&mut self, p: Piece) -> Read<Piece> {
        let Some((lo, hi, len)) = self.count() else {
            return Ok(p);
        };
        self.i += len;
        // first of all: Perl reads on after one without a look at what follows
        if hi.is_some_and(|hi| hi == 0 || hi < lo) {
            return unlisted("a count of none");
        }
        match self.peek() {
            Some('?') => return unlisted("a lazy quantifier"),
            Some('+') => return unlisted("a possessive quantifier"),
            Some('*') => return refused("Nested quantifiers"),
            Some('{') if self.count().is_some() => return refused("Nested quantifiers"),
            _ => {}
        }
        if !p.single {
            return unlisted("a quantifier on more than one literal or class");
        }
        let hi_text = hi.map_or(String::new(), |hi| hi.to_string());
        self.put(&format!("{{{lo},{hi_text}}}"));
        Ok(Piece {
            empty: lo == 0,
            size: p.size.saturating_mul(hi.unwrap_or(lo + 1)),
            single: false,
        })
    }

    /// The quantifier at the cursor: least, most (None: no end), length. None: there is none, or
    /// a brace that is no plain count, which `atom` then refuses.
    fn count(&self) -> Option<(u64, Option<u64>, usize)> {
        match self.peek()? {
            '*' => return Some((0, None, 1)),
            '+' => return Some((1, None, 1)),
            '?' => return Some((0, Some(1), 1)),
            '{' => {}
            _ => return None,
        }
        let mut k = 1;
        let lo = self.number(&mut k)?;
        let hi = match self.at(k)? {
            '}' => Some(lo),
            ',' if self.at(k + 1) == Some('}') => {
                k += 1;
                None
            }
            ',' => {
                k += 1;
                Some(self.number(&mut k)?)
            }
            _ => return None,
        };
        (self.at(k) == Some('}')).then_some((lo, hi, k + 1))
    }

    /// The digits at `k`: at most 5, no leading zero (Perl refuses one).
    fn number(&self, k: &mut usize) -> Option<u64> {
        let digits: Vec<char> = (*k..)
            .map_while(|j| self.at(j).filter(char::is_ascii_digit))
            .collect();
        *k += digits.len();
        if !(1..=5).contains(&digits.len()) || (digits.len() > 1 && digits[0] == '0') {
            return None;
        }
        digits.iter().collect::<String>().parse().ok()
    }

    /// The character a backslash and what follows stand for, in a class and outside; there is a
    /// character after the backslash.
    fn escaped(&mut self) -> Read<u8> {
        Ok(match self.next() {
            None => return refused("Trailing \\"),
            Some('t') => b'\t',
            Some('n') => b'\n',
            Some('r') => b'\r',
            Some('x') => {
                let hex = |k: usize| self.at(k).and_then(|c| c.to_digit(16));
                match (hex(0), hex(1)) {
                    (Some(a @ 0..=7), Some(b)) if a + b > 0 => {
                        self.i += 2;
                        (a * 16 + b) as u8
                    }
                    _ => return unlisted("\\x other than two digits from 01 to 7F"),
                }
            }
            Some(c) if c == ' ' || c.is_ascii_punctuation() => c as u8,
            Some(_) => return unlisted("this escape"),
        })
    }

    /// A class, after its `[`.
    fn class(&mut self) -> Read<Piece> {
        const OPEN: &str = "Unmatched [";
        if self.peek() == Some('^') {
            return unlisted("a class of all but some");
        }
        self.put("[");
        let from = self.i;
        loop {
            let first = self.i == from;
            let Some(c) = self.next() else {
                return refused(OPEN);
            };
            let next = self.peek();
            let a = match c {
                ']' if !first => break,
                ']' | '[' => return unlisted("a plain [ or a first ] in a class"),
                '-' if next == Some(']') || (first && next != Some('-')) => b'-',
                '-' => return unlisted("a - inside a class"),
                '\\' if next.is_none() => return refused(OPEN),
                '\\' => self.escaped()?,
                c => literal(c)?,
            };
            let mut b = a;
            if self.peek() == Some('-') && !matches!(self.at(1), None | Some(']')) {
                self.i += 1;
                b = self.range_end()?;
                if b < a {
                    return refused("Invalid [] range");
                }
            }
            self.put_char(a);
            self.put("-");
            self.put_char(b);
        }
        self.put("]");
        Ok(Piece::SINGLE)
    }

    /// The last character of a range, after its `-`.
    fn range_end(&mut self) -> Read<u8> {
        match self.next() {
            Some('\\') if self.peek().is_some() => self.escaped(),
            Some(c) if !matches!(c, '\\' | '[' | '-') => literal(c),
            _ => unlisted("this end of a range"),
        }
    }
}

/// A character that may stand for itself.
fn literal(c: char) -> Read<u8> {
    match c {
        '\t' | '\n' | '\r' | ' '..='~' => Ok(c as u8),
        _ => unlisted("a control character or one beyond ASCII"),
    }
}

#[cfg(test)]
mod tests;
