//! The list of what a user's pattern may hold to be matched here ([`super::Rx::user`]).
//!
//! **Why a list of what is allowed.** A secret rule of the user's that matches less here than in
//! Perl lets a secret through. Perl has more syntax than this layer copies, and the differences
//! known so far were each found one at a time (a blank before a possessive `+` under `/x`, two
//! groups of one name, `(?i)ss` on `ß`, the `u` in a marker's name): a list of bad forms never
//! ends. So a user's pattern runs here only when this reader knows every piece of it, and each
//! piece means the same in Perl 5.34 and in the engines on every text, bytes or characters.
//! Anything else is [`RxErr::Unsupported`]: the whole call goes to Perl (corelib/handover.rs).
//!
//! **On the list:**
//! - a literal: printable ASCII, tab, newline, return; beyond ASCII a character of a character
//!   string, but not in a pattern with `(?i)`; `\t \n \r`, `\xHH` below 80, and a backslash before
//!   ASCII punctuation or a space;
//! - `.`, `\d \w \s \D \W \S`, and a class of these escapes, literals and ASCII ranges, where a
//!   plain `-` is first or last and `[` and a first `]` have a backslash; a `[^..]` with `\D`, `\W` or
//!   `\S` has no second escape of the six (Perl 5.34 dies on a counted class that takes no character);
//! - `^ $ \A \z \Z \b \B`;
//! - `(...)`, `(?:...)`, `|`, `(?ims:...)` with some of those letters, and `(?ims)` as the pattern's
//!   start;
//! - `* + ?`, `{n}`, `{n,}`, `{n,m}` (n <= m, m > 0), and each with a `?` after it, on a piece
//!   that cannot match nothing (Perl and the engines leave such a loop at different places).
//!
//! **A pattern that can match nothing** (`a*`, `$`, `(x|)`) is Perl's too. Perl's loop over the
//! matches of a secret rule never leaves such a match at the text's end, so the rule runs to its time
//! limit, takes that from the rules after it, and a second try can follow: which of them still give
//! an answer hangs on that time, which is not to be imitated.
//!
//! **`(?i)`.** ASCII letters fold alike on both sides, one character to one (`s` to U+017F and `k`
//! to U+212A too). Perl also folds one character to several: those whose fold is ASCII are `ss`,
//! `st`, `ff`, `fi`, `fl`, `ffi` and `ffl`, and Perl's compiler joins literals that stand apart in
//! the text of a pattern (`s(?:s)`, `s[s]`). So such a pair may not stand anywhere one letter can
//! come right after the other in a match, when either is under `(?i)`; and no literal beyond ASCII
//! stands in a pattern with `(?i)`. Nor does a `|` with anything under `(?i)` in its branches: Perl
//! makes one table of the words they start with, and reads such a character there by halves
//! (`(?i)xs|xt` matches `x` and U+00DF, which no `(?i)xs` does).
//!
//! **Groups.** Where the caller reads a group ([`Reads::Groups`]), no capture group may be under a
//! quantifier: what is left in one after several rounds differs between Perl's own versions.
//!
//! **Size.** The engines write a counted repeat out in full: what that makes is counted here first,
//! and past [`MAX_SIZE`] the pattern is Perl's.
//!
//! **Refused.** A syntax error met after nothing but listed pieces is Perl's error too, whatever
//! follows: [`RxErr::Compile`]. A pattern Perl refuses for any other reason goes to Perl, which
//! refuses it.
//!
//! The text Perl gives such a pattern ([`super::Rx::qr`]) is `(?^:SRC)`, or `(?^u:SRC)` when it is held
//! as characters: nothing on the list changes that.
//!
//! The tests beside this file hold the list to Perl: patterns made from it at random, and from
//! what is not on it, over texts of the characters above; every code point through each kind of
//! class; and Perl's own table of folds.

use super::RxErr;
use crate::jsonc::PStr;

/// What the caller reads of a match.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reads {
    /// Whether and where the pattern matches.
    Span,
    /// Its groups too.
    Groups,
}

/// The most a pattern may come to, its repeats written out: literals and ASCII classes count 1.
const MAX_SIZE: u64 = 10_000;
/// Groups inside groups.
const MAX_DEPTH: usize = 32;
/// What the other pieces count (`\w` is 733 ranges of characters).
const DOT: u64 = 3;
const SPACES: u64 = 4;
const DIGITS: u64 = 10;
const WORDS: u64 = 40;

type Read<T> = Result<T, RxErr>;

fn unlisted<T>(what: &str) -> Read<T> {
    Err(RxErr::Unsupported(format!("{what}: left to Perl")))
}

fn refused<T>(why: &str) -> Read<T> {
    Err(RxErr::Compile(format!("{why} in regex")))
}

/// Whether this pattern of a user's may run here (module text).
pub fn check(src: &PStr, reads: Reads) -> Read<()> {
    let c = super::pattern_cps(src);
    let mut p = Reader {
        c: &c,
        chars: src.utf8,
        i: 0,
        reads,
        folds: false,
        wide: false,
    };
    let mut i = false;
    if p.at(0) == Some('(') && p.at(1) == Some('?') {
        p.i = 2;
        match p.flags(')') {
            Some(on) => i = on,
            None => p.i = 0,
        }
    }
    let all = p.branches(i, 0)?;
    if p.i < c.len() {
        return refused("Unmatched )");
    }
    if all.empty {
        return unlisted("a pattern that can match nothing");
    }
    if p.folds && p.wide {
        return unlisted("a character beyond ASCII beside (?i)");
    }
    if all.size > MAX_SIZE {
        return unlisted("a pattern of this size");
    }
    Ok(())
}

/// The letters the ASCII folds of one character are made of, a bit each; the high byte: the same
/// under `(?i)`.
#[derive(Clone, Copy, Default)]
struct Letters(u16);

/// The letters of `ss`, `st`, `ff`, `fi`, `fl` (`ffi` and `ffl` hold `ff`).
const FOLDED: &[u8; 5] = b"stfil";
const PAIRS: [(u8, u8); 5] = [
    (b's', b's'),
    (b's', b't'),
    (b'f', b'f'),
    (b'f', b'i'),
    (b'f', b'l'),
];

impl Letters {
    fn of(c: u8, i: bool) -> Letters {
        let k = FOLDED.iter().position(|&x| x == c.to_ascii_lowercase());
        Letters(k.map_or(0, |k| 1 << (k + if i { 8 } else { 0 })))
    }

    fn or(self, o: Letters) -> Letters {
        Letters(self.0 | o.0)
    }

    fn has(self, c: u8, i: bool) -> bool {
        self.0 & Letters::of(c, i).0 != 0
    }

    /// One of `self` with one of `next` after it is a fold of one character (module text).
    fn joins(self, next: Letters) -> bool {
        PAIRS.iter().any(|&(a, b)| {
            let i = |x: bool, y: bool| self.has(a, x) && next.has(b, y);
            i(true, true) || i(true, false) || i(false, true)
        })
    }
}

/// What is known of a piece of the pattern.
#[derive(Clone, Copy, Default)]
struct Piece {
    /// It can match nothing.
    empty: bool,
    size: u64,
    /// The letters a match of it can start and end with, those of literals alone.
    first: Letters,
    last: Letters,
    /// It holds a capture group.
    group: bool,
    /// Something in it is under `(?i)`.
    folds: bool,
}

impl Piece {
    /// A place (`^`, `\b`), or nothing at all.
    const PLACE: Piece = Piece {
        empty: true,
        size: 0,
        first: Letters(0),
        last: Letters(0),
        group: false,
        folds: false,
    };

    fn one(c: u64, i: bool) -> Piece {
        let l = u8::try_from(c).map_or(Letters(0), |c| Letters::of(c, i));
        Piece {
            first: l,
            last: l,
            ..Piece::set(1)
        }
    }

    fn set(size: u64) -> Piece {
        Piece {
            empty: false,
            size,
            ..Piece::PLACE
        }
    }

    fn then(self, b: Piece) -> Piece {
        let through = |on: bool, l: Letters| if on { l } else { Letters(0) };
        Piece {
            empty: self.empty && b.empty,
            size: self.size.saturating_add(b.size),
            first: self.first.or(through(self.empty, b.first)),
            last: b.last.or(through(b.empty, self.last)),
            group: self.group || b.group,
            folds: self.folds || b.folds,
        }
    }

    fn or(self, b: Piece) -> Piece {
        Piece {
            empty: self.empty || b.empty,
            size: self.size.saturating_add(b.size),
            first: self.first.or(b.first),
            last: self.last.or(b.last),
            group: self.group || b.group,
            folds: self.folds || b.folds,
        }
    }
}

/// A backslash's meaning in a class.
enum Item {
    Char(u64),
    Set(u64),
}

struct Reader<'a> {
    c: &'a [u64],
    /// The pattern is a character string.
    chars: bool,
    i: usize,
    reads: Reads,
    /// It has an `(?i)`, a literal beyond ASCII.
    folds: bool,
    wide: bool,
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

    /// The next character and its code point.
    fn next(&mut self) -> Option<(char, u64)> {
        let c = self.peek()?;
        self.i += 1;
        Some((c, self.c[self.i - 1]))
    }

    /// Letters of `ims`, each once, then `end`: whether `i` is among them. None, with nothing read,
    /// for anything else.
    fn flags(&mut self, end: char) -> Option<bool> {
        let mut seen = Vec::new();
        while let Some(c @ ('i' | 'm' | 's')) = self.at(seen.len()) {
            if seen.contains(&c) {
                return None;
            }
            seen.push(c);
        }
        if seen.is_empty() || self.at(seen.len()) != Some(end) {
            return None;
        }
        self.i += seen.len() + 1;
        let i = seen.contains(&'i');
        self.folds |= i;
        Some(i)
    }

    /// The branches up to the group's `)` or the end. `i`: under `(?i)`.
    fn branches(&mut self, i: bool, depth: usize) -> Read<Piece> {
        if depth > MAX_DEPTH {
            return unlisted("groups nested this deep");
        }
        let mut all = self.branch(i, depth)?;
        while self.eat('|') {
            all = all.or(self.branch(i, depth)?);
            if all.folds {
                return unlisted("branches under (?i)");
            }
        }
        Ok(all)
    }

    fn branch(&mut self, i: bool, depth: usize) -> Read<Piece> {
        let mut all = Piece::PLACE;
        while !matches!(self.peek(), None | Some('|' | ')')) {
            let mut one = self.atom(i, depth)?;
            one.folds |= i;
            let one = self.repeated(one)?;
            if all.last.joins(one.first) {
                return unlisted("ss, st, ff, fi or fl under (?i)");
            }
            all = all.then(one);
        }
        Ok(all)
    }

    fn atom(&mut self, i: bool, depth: usize) -> Read<Piece> {
        let Some((c, cp)) = self.next() else {
            return Ok(Piece::PLACE);
        };
        match c {
            '(' => self.group(i, depth),
            '[' => self.class(i),
            '.' => Ok(Piece::set(DOT)),
            '^' | '$' => Ok(Piece::PLACE),
            '\\' => self.escape(i),
            '*' | '+' | '?' => refused("Quantifier follows nothing"),
            '{' => unlisted("a { that starts no plain count"),
            _ => {
                self.literal(cp)?;
                Ok(Piece::one(cp, i))
            }
        }
    }

    /// Whether this character may stand for itself.
    fn literal(&mut self, cp: u64) -> Read<()> {
        match cp {
            9 | 10 | 13 | 0x20..=0x7E => Ok(()),
            0x80..=0xD7FF | 0xE000..=0xE_FFFF if self.chars => {
                self.wide = true;
                Ok(())
            }
            _ => unlisted("a control character, a byte beyond ASCII or a private character"),
        }
    }

    /// A group, after its `(`.
    fn group(&mut self, i: bool, depth: usize) -> Read<Piece> {
        let mut inner = i;
        let mut capture = false;
        if self.peek() == Some('*') {
            return unlisted("(*");
        }
        if !self.eat('?') {
            capture = true;
        } else if !self.eat(':') {
            match self.flags(':') {
                Some(on) => inner |= on,
                None => return unlisted("a (? other than (?: and (?ims:"),
            }
        }
        let mut p = self.branches(inner, depth + 1)?;
        if !self.eat(')') {
            return refused("Unmatched (");
        }
        p.group |= capture;
        Ok(p)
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
        let lazy = self.eat('?');
        match self.peek() {
            Some('+') if !lazy => return unlisted("a possessive quantifier"),
            Some('*' | '+' | '?') => return refused("Nested quantifiers"),
            Some('{') if self.count().is_some() => return refused("Nested quantifiers"),
            _ => {}
        }
        if p.empty {
            return unlisted("a quantifier on what can match nothing");
        }
        if p.group && self.reads == Reads::Groups {
            return unlisted("a repeated group whose text is read");
        }
        if hi != Some(1) && p.last.joins(p.first) {
            return unlisted("ss or ff under (?i)");
        }
        Ok(Piece {
            empty: lo == 0,
            size: p.size.saturating_mul(hi.unwrap_or(lo + 1)),
            ..p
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

    /// What a backslash stands before, outside a class.
    fn escape(&mut self, i: bool) -> Read<Piece> {
        match self.peek() {
            None => refused("Trailing \\"),
            Some('b' | 'B') if self.at(1) == Some('{') => unlisted("\\b{"),
            Some('b' | 'B' | 'A' | 'z' | 'Z') => {
                self.i += 1;
                Ok(Piece::PLACE)
            }
            Some(_) => Ok(match self.escaped()? {
                Item::Char(c) => Piece::one(c, i),
                Item::Set(size) => Piece::set(size),
            }),
        }
    }

    /// An escape that means the same in a class and outside; there is a character after the
    /// backslash.
    fn escaped(&mut self) -> Read<Item> {
        let Some((c, cp)) = self.next() else {
            return refused("Trailing \\");
        };
        Ok(match c {
            'd' | 'D' => Item::Set(DIGITS),
            's' | 'S' => Item::Set(SPACES),
            'w' | 'W' => Item::Set(WORDS),
            't' => Item::Char(9),
            'n' => Item::Char(10),
            'r' => Item::Char(13),
            'x' => {
                let hex = |k: usize| self.at(k).and_then(|c| c.to_digit(16));
                match (hex(0), hex(1)) {
                    (Some(a @ 0..=7), Some(b)) if a + b > 0 => {
                        self.i += 2;
                        Item::Char(u64::from(a * 16 + b))
                    }
                    _ => return unlisted("\\x other than two digits below 80"),
                }
            }
            c if c == ' ' || c.is_ascii_punctuation() => Item::Char(cp),
            _ => return unlisted("this escape"),
        })
    }

    /// A class, after its `[`.
    fn class(&mut self, i: bool) -> Read<Piece> {
        const OPEN: &str = "Unmatched [";
        let neg = self.eat('^');
        let from = self.i;
        let mut size = if neg { DOT } else { 1 };
        // the ASCII members in lower case, and whether there are others
        let mut ascii = 0u128;
        let mut other = false;
        // the escapes that are sets, and whether one is an opposite
        let (mut sets, mut opposite) = (0, false);
        loop {
            let first = self.i == from;
            let Some((c, cp)) = self.next() else {
                return refused(OPEN);
            };
            let next = self.peek();
            let a = match c {
                ']' if !first => break,
                ']' | '[' => return unlisted("a plain [ or a first ] in a class"),
                '-' if next == Some(']') || (first && next != Some('-')) => cp,
                '-' => return unlisted("a - inside a class"),
                '\\' if next.is_none() => return refused(OPEN),
                '\\' => match self.escaped()? {
                    Item::Char(c) => c,
                    Item::Set(n) => {
                        size += n;
                        sets += 1;
                        opposite |= next.is_some_and(|c| c.is_ascii_uppercase());
                        other = true;
                        continue;
                    }
                },
                _ => {
                    self.literal(cp)?;
                    cp
                }
            };
            let mut b = a;
            if self.peek() == Some('-') && !matches!(self.at(1), None | Some(']')) {
                self.i += 1;
                b = self.range_end()?;
                if a > 0x7F || b > 0x7F {
                    return unlisted("a range beyond ASCII");
                }
                if b < a {
                    return refused("Invalid [] range");
                }
            }
            if a > 0x7F {
                size += 1;
                other = true;
                continue;
            }
            for x in a..=b {
                ascii |= 1 << (x as u8).to_ascii_lowercase();
            }
        }
        if neg && opposite && sets > 1 {
            return unlisted("a class that may take no character");
        }
        // Perl makes a literal of a class of one character
        if !neg && !other && ascii.count_ones() == 1 {
            return Ok(Piece::one(u64::from(ascii.trailing_zeros()), i));
        }
        Ok(Piece::set(size))
    }

    /// The last character of a range, after its `-`.
    fn range_end(&mut self) -> Read<u64> {
        match self.next() {
            Some(('\\', _)) if self.peek().is_some() => match self.escaped()? {
                Item::Char(c) => Ok(c),
                Item::Set(_) => unlisted("a range that ends in a class"),
            },
            Some((c, cp)) if !matches!(c, '\\' | '[' | '-') => {
                self.literal(cp)?;
                Ok(cp)
            }
            _ => unlisted("this end of a range"),
        }
    }
}

#[cfg(test)]
mod tests;
