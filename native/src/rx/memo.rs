//! rx/memo: a pattern of the backtracking engine run with a memory of the places that failed, for the text
//! on which fancy-regex goes back too often ([`super::QUICK`]). It tries the same ways in the same order, but a
//! choice that failed at a position is not tried there again, whatever led to it. That holds because what
//! follows a choice depends on the choice and the position alone:
//! - no backreference is taken, so no group's text is read; a group's bounds are only written, and each is put
//!   back when its way failed;
//! - a counted repeat is written out, each pass with choices of its own, so no counter stands beside the place;
//! - a repeated group that can be empty is not taken: it alone could come to a choice again at the same position
//!   while its second way is still to be tried, and Perl ends such a loop by a rule of its own;
//! - a lookaround's body and an atomic group's are searches of their own with a memory of their own (a
//!   lookbehind's end, and where the body was entered, count there), and their answer hangs on the position
//!   alone. A capture in one is not taken: it would come from a search that is not made again.
//!
//! So the time grows with the pattern times the text, where fancy-regex can
//! double with every word (Perl keeps such a memory too, for repeated groups).
//!
//! It reads the tree fancy-regex's own parser gives, so both engines run the same pattern. A pattern with a
//! construct whose result does depend on the way (a backreference), one that could answer otherwise here (a
//! repeated group that can be empty, a capture inside a lookaround), or anything the translation does not write
//! is not taken: [`Memo::new`] gives None. A lookaround that reads far at every place can still take the text's
//! length squared, so the steps of a search are counted ([`STEPS`]).

use super::{Groups, Work};
use fancy_regex::{Assertion, Expr, LookAround};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// The most steps a pattern may be unrolled to.
const MAX_OPS: usize = 1 << 20;
/// The most choices times positions that are remembered (one bit each).
const MAX_SEEN: usize = 1 << 31;
/// The most steps of one search ([`Work`]), over all its starts, and as many more for each byte of the text as
/// [`STEPS_A_BYTE`] says: at 10 to 17 ns for each
/// (one inside a lookaround or an atomic group costs more, and counts as [`IN_BODY`]), some two seconds of
/// processor time for a text of some 100 KB.
pub const STEPS: usize = 100_000_000;
pub const STEPS_A_BYTE: usize = 64;
/// What an answer that is kept counts, in steps, so that [`STEPS`] bounds the memory too.
const KEPT: usize = 16;
/// What a step inside a body counts: its memory is a set, not a bit.
const IN_BODY: usize = 4;
const NONE: usize = usize::MAX;

/// One character.
enum One {
    Any,
    Is(char),
    /// Which ASCII characters it takes, and the pattern for the others.
    Of(Box<[bool; 128]>, regex::Regex),
}

impl One {
    fn of(re: &str) -> Option<One> {
        let re = regex::Regex::new(&format!(r"\A(?:{re})\z")).ok()?;
        let mut ascii = Box::new([false; 128]);
        for (i, x) in ascii.iter_mut().enumerate() {
            *x = re.is_match(char::from(i as u8).encode_utf8(&mut [0; 4]));
        }
        Some(One::Of(ascii, re))
    }

    fn takes(&self, c: char) -> bool {
        match self {
            One::Any => true,
            One::Is(x) => *x == c,
            One::Of(ascii, _) if c.is_ascii() => ascii[c as usize],
            One::Of(_, re) => re.is_match(c.encode_utf8(&mut [0; 4])),
        }
    }
}

enum At {
    Start,
    End,
    LineStart,
    LineEnd,
    /// A word boundary, or none.
    Word(bool),
}

enum Op {
    One(usize),
    At(At),
    /// The first way, the second, and which of the choices this is.
    Split(usize, usize, usize),
    Jump(usize),
    Save(usize),
    /// A lookaround: its body stands behind it. `width`: of a lookbehind, in characters.
    Look {
        not: bool,
        width: Option<(usize, usize)>,
        next: usize,
    },
    Atomic(usize),
    Done,
}

pub struct Memo {
    ops: Vec<Op>,
    ones: Vec<One>,
    kept: HashMap<String, usize>,
    splits: usize,
    groups: usize,
    word: One,
}

/// The least and the most characters the expression takes ([`NONE`]: no end).
fn width(e: &Expr) -> Option<(usize, usize)> {
    Some(match e {
        Expr::Empty | Expr::Assertion(_) | Expr::LookAround(..) => (0, 0),
        Expr::Any { .. } | Expr::Delegate { .. } => (1, 1),
        Expr::Literal { val, .. } => (val.chars().count(), val.chars().count()),
        Expr::Concat(l) => l
            .iter()
            .map(width)
            .try_fold((0, 0), |a: (usize, usize), w| {
                let w = w?;
                Some((a.0.saturating_add(w.0), a.1.saturating_add(w.1)))
            })?,
        Expr::Alt(l) => l
            .iter()
            .map(width)
            .try_fold((NONE, 0), |a: (usize, usize), w| {
                let w = w?;
                Some((a.0.min(w.0), a.1.max(w.1)))
            })?,
        Expr::Group(x) => width(x)?,
        Expr::AtomicGroup(x) => width(x)?,
        Expr::Repeat { child, lo, hi, .. } => {
            let w = width(child)?;
            (w.0.saturating_mul(*lo), w.1.saturating_mul(*hi))
        }
        _ => return None,
    })
}

impl Memo {
    pub fn new(re: &str, groups: usize) -> Option<Memo> {
        let tree = Expr::parse_tree(re).ok()?;
        let mut m = Memo {
            ops: Vec::new(),
            ones: Vec::new(),
            kept: HashMap::new(),
            splits: 0,
            groups: 0,
            word: One::of(r"\w")?,
        };
        m.add(&tree.expr, false)?;
        m.ops.push(Op::Done);
        (m.groups == groups).then_some(m)
    }

    fn one(&mut self, key: String, one: impl FnOnce(&str) -> Option<One>) -> Option<()> {
        let n = match self.kept.get(&key) {
            Some(n) => *n,
            None => {
                self.ones.push(one(&key)?);
                self.kept.insert(key, self.ones.len() - 1);
                self.ones.len() - 1
            }
        };
        self.ops.push(Op::One(n));
        Some(())
    }

    /// A choice whose two ways are set later; its place.
    fn split(&mut self) -> usize {
        self.ops.push(Op::Split(0, 0, self.splits));
        self.splits += 1;
        self.ops.len() - 1
    }

    /// `into` first and then `past`, or the other way round.
    fn set(&mut self, at: usize, into: usize, past: usize, greedy: bool) {
        if let Op::Split(a, b, _) = &mut self.ops[at] {
            (*a, *b) = if greedy { (into, past) } else { (past, into) };
        }
    }

    fn add(&mut self, e: &Expr, inside: bool) -> Option<()> {
        if self.ops.len() > MAX_OPS {
            return None;
        }
        match e {
            Expr::Empty => {}
            Expr::Any { newline: true, .. } => self.one("(?s:.)".into(), |_| Some(One::Any))?,
            Expr::Any { crlf: false, .. } => self.one("[^\\n]".into(), One::of)?,
            Expr::Delegate { inner, casei } => {
                let key = if *casei {
                    format!("(?i:{inner})")
                } else {
                    inner.clone()
                };
                self.one(key, One::of)?;
            }
            Expr::Literal { val, casei } => {
                for c in val.chars() {
                    let own = regex::escape(c.encode_utf8(&mut [0; 4]));
                    if *casei {
                        self.one(format!("(?i:{own})"), One::of)?;
                    } else {
                        self.one(own, |_| Some(One::Is(c)))?;
                    }
                }
            }
            Expr::Assertion(a) => self.ops.push(Op::At(match a {
                Assertion::StartText => At::Start,
                Assertion::EndText => At::End,
                Assertion::StartLine { crlf: false } => At::LineStart,
                Assertion::EndLine { crlf: false } => At::LineEnd,
                Assertion::WordBoundary => At::Word(true),
                Assertion::NotWordBoundary => At::Word(false),
                _ => return None,
            })),
            Expr::Concat(l) => {
                for x in l {
                    self.add(x, inside)?;
                }
            }
            Expr::Alt(l) => {
                let mut ends = Vec::new();
                for (i, x) in l.iter().enumerate() {
                    if i + 1 == l.len() {
                        self.add(x, inside)?;
                        break;
                    }
                    let at = self.split();
                    self.add(x, inside)?;
                    ends.push(self.ops.len());
                    self.ops.push(Op::Jump(0));
                    self.set(at, at + 1, self.ops.len(), true);
                }
                let end = self.ops.len();
                for at in ends {
                    self.ops[at] = Op::Jump(end);
                }
            }
            Expr::Group(x) => {
                if inside {
                    return None;
                }
                self.groups += 1;
                let n = self.groups;
                self.ops.push(Op::Save(2 * n));
                self.add(x, inside)?;
                self.ops.push(Op::Save(2 * n + 1));
            }
            Expr::LookAround(x, kind) => {
                let (behind, not) = match kind {
                    LookAround::LookAhead => (false, false),
                    LookAround::LookAheadNeg => (false, true),
                    LookAround::LookBehind => (true, false),
                    LookAround::LookBehindNeg => (true, true),
                };
                let width = if behind { Some(width(x)?) } else { None };
                let at = self.body(x)?;
                let next = self.ops.len();
                self.ops[at] = Op::Look { not, width, next };
            }
            Expr::AtomicGroup(x) => {
                let at = self.body(x)?;
                self.ops[at] = Op::Atomic(self.ops.len());
            }
            Expr::Repeat {
                child,
                lo,
                hi,
                greedy,
            } => {
                let (least, _) = width(child)?;
                // a group's number stands once, however often it is unrolled
                let (first, mut last) = (self.groups, self.groups);
                let mut again = |m: &mut Memo| {
                    m.groups = first;
                    m.add(child, inside)?;
                    last = m.groups;
                    Some(())
                };
                if *hi > 1 && least == 0 {
                    return None;
                }
                for _ in 0..*lo {
                    again(self)?;
                }
                if *hi == NONE {
                    let at = self.split();
                    again(self)?;
                    self.ops.push(Op::Jump(at));
                    self.set(at, at + 1, self.ops.len(), *greedy);
                } else {
                    let mut l = Vec::new();
                    for _ in *lo..*hi {
                        l.push(self.split());
                        again(self)?;
                    }
                    for at in l {
                        self.set(at, at + 1, self.ops.len(), *greedy);
                    }
                }
                if *hi == 0 {
                    return None;
                }
                self.groups = last;
            }
            _ => return None,
        }
        Some(())
    }

    /// The body of a lookaround or an atomic group behind a place for its own step.
    fn body(&mut self, x: &Expr) -> Option<usize> {
        let at = self.ops.len();
        self.ops.push(Op::Done);
        self.add(x, true)?;
        self.ops.push(Op::Done);
        Some(at)
    }
}

/// One search over one text: what failed at a place failed for every later start too.
pub struct Search<'a> {
    m: &'a Memo,
    text: &'a str,
    seen: Vec<u64>,
    /// The end of a lookaround's body or an atomic group from a place; a lookaround's: any end.
    known: HashMap<(usize, usize), Option<usize>>,
    deadline: Option<Instant>,
    /// What it may still take.
    work: &'a Work,
    /// Steps until the clock is read next.
    look_up: usize,
}

/// A place to go back to, or a group's bound to put back.
enum Back {
    To(usize, usize),
    Slot(usize, usize),
}

impl<'a> Search<'a> {
    /// None: too much to remember.
    pub fn new(
        m: &'a Memo,
        text: &'a str,
        deadline: Option<Instant>,
        work: &'a Work,
    ) -> Option<Search<'a>> {
        let bits = m.splits.checked_mul(text.len() + 1)?;
        // the memory is laid out anew for each match of a global search
        if bits <= MAX_SEEN {
            let _ = work.take(bits >> 11);
        }
        (bits <= MAX_SEEN).then(|| Search {
            m,
            text,
            seen: vec![0; bits / 64 + 1],
            known: HashMap::new(),
            deadline,
            work,
            look_up: 4096,
        })
    }

    /// The match that starts at `pos`; Err, and why, when the search had to end.
    pub fn at(&mut self, pos: usize) -> Result<Option<Groups>, &'static str> {
        let mut slots = vec![NONE; 2 * self.m.groups + 2];
        let Some(end) = self.run(0, pos, None, &mut slots, None)? else {
            return Ok(None);
        };
        (slots[0], slots[1]) = (pos, end);
        let pair = |p: &[usize]| (p[0] != NONE && p[1] != NONE).then(|| (p[0], p[1]));
        Ok(Some(slots.chunks(2).map(pair).collect()))
    }

    fn before(&self, i: usize) -> Option<char> {
        self.text[..i].chars().next_back()
    }

    fn behind(&self, i: usize) -> Option<char> {
        self.text[i..].chars().next()
    }

    fn holds(&self, a: &At, i: usize) -> bool {
        let word = |c: Option<char>| c.is_some_and(|c| self.m.word.takes(c));
        match a {
            At::Start => i == 0,
            At::End => i == self.text.len(),
            At::LineStart => matches!(self.before(i), None | Some('\n')),
            At::LineEnd => matches!(self.behind(i), None | Some('\n')),
            At::Word(is) => (word(self.before(i)) != word(self.behind(i))) == *is,
        }
    }

    /// Whether a lookaround's body matches here.
    fn look(
        &mut self,
        pc: usize,
        i: usize,
        width: Option<(usize, usize)>,
    ) -> Result<bool, &'static str> {
        if let Some(r) = self.known.get(&(pc, i)) {
            return Ok(r.is_some());
        }
        let mut none = Vec::new();
        let mut hit = None;
        match width {
            None => hit = self.run(pc + 1, i, None, &mut none, Some(&mut HashSet::new()))?,
            Some((least, most)) => {
                let (mut from, mut n) = (Some(i), 0);
                while let Some(at) = from.filter(|_| n <= most && hit.is_none()) {
                    if n >= least {
                        hit =
                            self.run(pc + 1, at, Some(i), &mut none, Some(&mut HashSet::new()))?;
                    }
                    from = self.before(at).map(|c| at - c.len_utf8());
                    n += 1;
                }
            }
        }
        self.keep(pc, i, hit);
        Ok(hit.is_some())
    }

    fn keep(&mut self, pc: usize, i: usize, end: Option<usize>) {
        // a budget spent here ends the search at its next step
        let _ = self.work.take(KEPT);
        self.known.insert((pc, i), end);
    }

    /// The end of the match from a step at a place, `end` the only one it may have. `own`: the memory of
    /// a body, which another start does not share.
    fn run(
        &mut self,
        pc: usize,
        i: usize,
        end: Option<usize>,
        slots: &mut [usize],
        mut own: Option<&mut HashSet<(usize, usize)>>,
    ) -> Result<Option<usize>, &'static str> {
        let m = self.m;
        let mut back = vec![Back::To(pc, i)];
        let cost = if own.is_some() { IN_BODY } else { 1 };
        while let Some(b) = back.pop() {
            let (mut pc, mut i) = match b {
                Back::To(pc, i) => (pc, i),
                Back::Slot(n, was) => {
                    slots[n] = was;
                    continue;
                }
            };
            loop {
                if self.work.take(cost).is_none() {
                    return Err("the match takes too many steps");
                }
                self.look_up -= 1;
                if self.look_up == 0 {
                    self.look_up = 4096;
                    if self.deadline.is_some_and(|d| Instant::now() >= d) {
                        return Err("the deadline passed");
                    }
                }
                match &m.ops[pc] {
                    Op::One(n) => match self.behind(i).filter(|c| m.ones[*n].takes(*c)) {
                        Some(c) => {
                            i += c.len_utf8();
                            pc += 1;
                        }
                        None => break,
                    },
                    Op::At(a) => {
                        if !self.holds(a, i) {
                            break;
                        }
                        pc += 1;
                    }
                    Op::Split(a, b, n) => {
                        let new = match &mut own {
                            Some(s) => s.insert((pc, i)),
                            None => {
                                let bit = n * (self.text.len() + 1) + i;
                                let was = self.seen[bit / 64];
                                self.seen[bit / 64] |= 1 << (bit % 64);
                                self.seen[bit / 64] != was
                            }
                        };
                        if !new {
                            break;
                        }
                        back.push(Back::To(*b, i));
                        pc = *a;
                    }
                    Op::Jump(to) => pc = *to,
                    Op::Save(n) => {
                        back.push(Back::Slot(*n, slots[*n]));
                        slots[*n] = i;
                        pc += 1;
                    }
                    Op::Look { not, width, next } => {
                        if self.look(pc, i, *width)? == *not {
                            break;
                        }
                        pc = *next;
                    }
                    Op::Atomic(next) => {
                        let hit = match self.known.get(&(pc, i)) {
                            Some(r) => *r,
                            None => {
                                let mut none = Vec::new();
                                let own = Some(&mut HashSet::new());
                                let r = self.run(pc + 1, i, None, &mut none, own)?;
                                self.keep(pc, i, r);
                                r
                            }
                        };
                        match hit {
                            Some(to) => (pc, i) = (*next, to),
                            None => break,
                        }
                    }
                    Op::Done if end.is_none_or(|e| e == i) => return Ok(Some(i)),
                    Op::Done => break,
                }
            }
        }
        Ok(None)
    }
}
