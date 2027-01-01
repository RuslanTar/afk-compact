//! perl: Perl's string and pattern operators, as approvals.pm, transcript.pm and git.pm write them.
//!
//! A pattern stands here as in the Perl source: `$NAME` in it is the pattern of that name in
//! patterns.rs ([`expand`]), put in as Perl puts in a `qr` (with its own modifiers) or, for `$YES`, as a
//! string. rx.rs compiles and runs it. A pattern is compiled once per thread, at its first use.
//!
//! [`S`] is a Perl string that compares, sorts and hashes by its characters, as `eq`, `sort` and a
//! hash key do. Offsets are bytes of its buffer; [`S::len`] counts characters.
//!
//! **A match that cannot be made** (an engine limit, a pattern the layer refuses) is noted
//! ([`failed`]) and answers "no match". Whoever reads the result asks [`take_failure`] first and, when
//! there was one, takes no answer from it: the approvals then ask again.
//!
//! **A character that folds to several** (`\u{fb01}`, `\u{1e97}`): what Perl's `/i` finds in a text that holds one hangs
//! on how its optimizer laid the pattern out, and rx.rs does not follow it everywhere. So a text of an
//! approval that holds one is not read ([`S::unread`], asked where each such text comes in), and as long as an
//! approval is judged ([`Strict`]) no `/i` pattern runs on one: that is a failure as above.

use super::patterns::DEFS;
use crate::corelib::util;
use crate::jsonc::{PStr, push_utf8};
use crate::rx::{Flags, Groups, Hay, Rx, RxErr};
use std::cell::{Cell, OnceCell, RefCell};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::OnceLock;

// ------------------------------------------------------------------ strings

#[derive(Clone, Debug)]
pub struct S(pub PStr);

impl Default for S {
    fn default() -> S {
        S(PStr::ascii(""))
    }
}

impl PartialEq for S {
    fn eq(&self, o: &S) -> bool {
        util::eq(&self.0, &o.0)
    }
}
impl Eq for S {}
impl PartialOrd for S {
    fn partial_cmp(&self, o: &S) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for S {
    fn cmp(&self, o: &S) -> Ordering {
        self.0.key_form().cmp(&o.0.key_form())
    }
}
impl Hash for S {
    fn hash<H: Hasher>(&self, h: &mut H) {
        self.0.key_form().hash(h);
    }
}
impl PartialEq<str> for S {
    fn eq(&self, o: &str) -> bool {
        self.0.key_form().as_ref() == o.as_bytes()
    }
}
impl PartialEq<&str> for S {
    fn eq(&self, o: &&str) -> bool {
        self == *o
    }
}
impl From<&str> for S {
    /// A literal under `use utf8`: characters when it holds more than ASCII.
    fn from(x: &str) -> S {
        S(PStr {
            b: x.as_bytes().to_vec(),
            utf8: !x.is_ascii(),
        })
    }
}
impl From<String> for S {
    fn from(x: String) -> S {
        S::from(x.as_str())
    }
}
impl From<PStr> for S {
    fn from(x: PStr) -> S {
        S(x)
    }
}

impl S {
    /// util::text of bytes.
    pub fn text(b: &[u8]) -> S {
        S(util::text(b))
    }

    pub fn is_empty(&self) -> bool {
        self.0.b.is_empty()
    }

    /// Bytes of the buffer.
    pub fn size(&self) -> usize {
        self.0.b.len()
    }

    /// Perl's `length`.
    pub fn len(&self) -> usize {
        util::length(&self.0)
    }

    /// The part between two offsets of the buffer.
    pub fn at(&self, a: usize, b: usize) -> S {
        S(PStr {
            b: self.0.b[a..b].to_vec(),
            utf8: self.0.utf8,
        })
    }

    pub fn rest(&self, a: usize) -> S {
        self.at(a, self.size())
    }

    /// The `n` characters at an offset, or the fewer there are: for a look at a place, without a copy of the rest.
    pub fn next(&self, a: usize, n: usize) -> S {
        let b = &self.0.b[a..];
        let starts = |(_, c): &(usize, &u8)| !self.0.utf8 || **c & 0xC0 != 0x80;
        let end = b.iter().enumerate().filter(starts).nth(n);
        self.at(a, a + end.map_or(b.len(), |(i, _)| i))
    }

    /// The character before an offset is one of these ASCII ones (`/[...]\z/` on what stands before it).
    pub fn behind(&self, a: usize, l: &[u8]) -> bool {
        self.0.b[..a].last().is_some_and(|c| l.contains(c))
    }

    pub fn upto(&self, b: usize) -> S {
        self.at(0, b)
    }

    /// The offset of character `n` (the end when there are fewer).
    pub fn offset(&self, n: usize) -> usize {
        if !self.0.utf8 {
            return n.min(self.size());
        }
        let starts = self
            .0
            .b
            .iter()
            .enumerate()
            .filter(|(_, b)| **b & 0xC0 != 0x80);
        starts.map(|(i, _)| i).nth(n).unwrap_or(self.size())
    }

    /// `substr($s, 0, n)`.
    pub fn head(&self, n: usize) -> S {
        self.upto(self.offset(n))
    }

    /// `substr($s, -n)` of a string longer than n.
    pub fn tail(&self, n: usize) -> S {
        self.rest(self.offset(self.len().saturating_sub(n)))
    }

    pub fn lc(&self) -> S {
        S(util::lc(&self.0))
    }

    pub fn push(&mut self, x: &S) {
        if x.is_empty() && !(x.0.utf8 && !self.0.utf8) {
            return;
        }
        // what is there is never copied for what comes: a text is put together from thousands of parts
        if x.0.utf8 && !self.0.utf8 {
            self.0 = self.0.upgraded();
        }
        if self.0.utf8 == x.0.utf8 || x.0.b.is_ascii() {
            self.0.b.extend_from_slice(&x.0.b);
        } else {
            self.0.b.extend_from_slice(&x.0.upgraded().b);
        }
    }

    pub fn add(&mut self, x: &str) {
        self.push(&S::from(x));
    }

    /// Perl's `index`: a byte offset of this string's buffer.
    pub fn index(&self, x: &S) -> Option<usize> {
        if self.0.utf8 == x.0.utf8 || (self.0.b.is_ascii() && x.0.b.is_ascii()) {
            return find(&self.0.b, &x.0.b);
        }
        if self.0.utf8 {
            return find(&self.0.b, &x.0.key_form());
        }
        let up = self.0.upgraded().b;
        let at = find(&up, &x.0.b)?;
        // a character of a byte string is one byte there
        Some(up[..at].iter().filter(|b| **b & 0xC0 != 0x80).count())
    }

    pub fn has(&self, x: &S) -> bool {
        self.index(x).is_some()
    }

    /// Whether no approval may rest on this text: it holds a character that folds to several (but the two sharp
    /// s, which rx.rs matches as Perl does).
    pub fn unread(&self) -> bool {
        crate::rx::holds_several(&self.0)
    }

    /// The number a string of digits stands for (`0 + $1`); one too great for it is the greatest.
    pub fn num(&self) -> i64 {
        let x = std::str::from_utf8(&self.0.b).unwrap_or("");
        x.parse().unwrap_or_else(|_| {
            let digits = !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
            if digits { i64::MAX } else { 0 }
        })
    }

    /// Whether the text matches; `$s =~ /p/f`.
    pub fn m(&self, p: impl Pat, f: &'static str) -> bool {
        self.cap(p, f).is_some()
    }

    pub fn cap(&self, p: impl Pat, f: &'static str) -> Option<Cap<'_>> {
        let g = p.re(f).at(self, 0)?;
        Some(Cap { s: self, g })
    }

    /// `while ($s =~ /p/g)`.
    pub fn all(&self, p: impl Pat, f: &'static str) -> Vec<Cap<'_>> {
        let l = p.re(f).all(self);
        l.into_iter().map(|g| Cap { s: self, g }).collect()
    }

    /// `while ($s =~ /\Gp/gc)` with a `pos` of the caller's.
    pub fn walk(&self, p: impl Pat, f: &'static str) -> Walk<'_> {
        let re = p.re(f);
        Walk {
            s: self,
            chars: re.by_chars(self),
            re,
            hay: Hay::new(&self.0),
        }
    }

    /// Group 1 of each match, for `$s =~ /(p)/g` in list context.
    pub fn firsts(&self, p: impl Pat, f: &'static str) -> Vec<S> {
        self.all(p, f).iter().map(|c| c.s(1)).collect()
    }

    /// `$s =~ s/p/../`: whether it matched.
    pub fn sub(&mut self, p: impl Pat, f: &'static str, to: impl Rep) -> bool {
        let hit = p.re(f).at(self, 0);
        self.put(hit.into_iter().collect(), to) > 0
    }

    /// `$s =~ s/p/../g`.
    pub fn gsub(&mut self, p: impl Pat, f: &'static str, to: impl Rep) -> usize {
        let l = p.re(f).all(self);
        self.put(l, to)
    }

    fn put(&mut self, l: Vec<Groups>, to: impl Rep) -> usize {
        let n = l.len();
        if n == 0 {
            return 0;
        }
        let mut out = S(PStr {
            b: Vec::with_capacity(self.size()),
            utf8: self.0.utf8,
        });
        let mut from = 0;
        for g in l {
            let c = Cap { s: self, g };
            let (a, b) = c.span(0);
            out.push(&self.at(from, a));
            out.push(&to.of(&c));
            from = b;
        }
        out.push(&self.rest(from));
        *self = out;
        n
    }

    /// `s/p/../r`.
    pub fn with(&self, p: impl Pat, f: &'static str, to: impl Rep) -> S {
        let mut x = self.clone();
        x.sub(p, f, to);
        x
    }

    /// `s/p/../gr`.
    pub fn with_all(&self, p: impl Pat, f: &'static str, to: impl Rep) -> S {
        let mut x = self.clone();
        x.gsub(p, f, to);
        x
    }

    /// `split /p/, $s`: the groups of the pattern stand between the fields (an unset one empty); no
    /// empty fields at the end; no empty first field from a match of no width.
    pub fn split(&self, p: impl Pat, f: &'static str) -> Vec<S> {
        let mut out = self.split_all(p, f);
        while out.last().is_some_and(S::is_empty) {
            out.pop();
        }
        out
    }

    /// `split /p/, $s, -1`.
    pub fn split_all(&self, p: impl Pat, f: &'static str) -> Vec<S> {
        let mut out = Vec::new();
        if self.is_empty() {
            return out;
        }
        let mut from = 0;
        for c in self.all(p, f) {
            let (a, b) = c.span(0);
            if a == b && (a == 0 || a >= self.size()) {
                continue;
            }
            out.push(self.at(from, a));
            for k in 1..c.g.len() {
                out.push(c.s(k));
            }
            from = b;
        }
        out.push(self.rest(from));
        out
    }

    /// `split /\n/, $s`.
    pub fn lines(&self) -> Vec<S> {
        self.fields(b'\n')
    }

    /// `split` at one ASCII character.
    pub fn fields(&self, sep: u8) -> Vec<S> {
        let one = |b: &[u8]| {
            S(PStr {
                b: b.to_vec(),
                utf8: self.0.utf8,
            })
        };
        util::split(&self.0.b, sep).into_iter().map(one).collect()
    }

    /// Each character as a string of its own.
    pub fn code_points(&self) -> Vec<u64> {
        self.0.code_points()
    }
}

fn find(hay: &[u8], x: &[u8]) -> Option<usize> {
    if x.is_empty() {
        return Some(0);
    }
    if x.len() > hay.len() {
        return None;
    }
    let last = hay.len() - x.len();
    let mut i = 0;
    while i <= last {
        i += hay[i..=last].iter().position(|&b| b == x[0])?;
        if hay[i..].starts_with(x) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Bytes in bytes.
pub fn holds(hay: &[u8], x: &[u8]) -> bool {
    find(hay, x).is_some()
}

/// Perl's `.` over all parts.
pub fn cat(parts: &[&S]) -> S {
    let l: Vec<&PStr> = parts.iter().map(|p| &p.0).collect();
    S(util::cat(&l))
}

pub fn s(x: &str) -> S {
    S::from(x)
}

/// Perl's `join`.
pub fn join<'a>(sep: &str, l: impl IntoIterator<Item = &'a S>) -> S {
    let sep = s(sep);
    let mut out = S::default();
    for (i, x) in l.into_iter().enumerate() {
        if i > 0 {
            out.push(&sep);
        }
        out.push(x);
    }
    out
}

/// A format of [`S`] parts: `{}` stands for the next one.
pub fn fmt(f: &str, parts: &[&S]) -> S {
    let mut out = S::default();
    let mut it = parts.iter();
    for (i, x) in f.split("{}").enumerate() {
        if i > 0 {
            out.push(it.next().expect("as many parts as places"));
        }
        out.add(x);
    }
    out
}

// ------------------------------------------------------------------ matches

/// One match: Perl's `$&`, `$1`, `@-` and `@+`, as offsets of the string's buffer.
pub struct Cap<'a> {
    pub s: &'a S,
    pub g: Groups,
}

impl Cap<'_> {
    pub fn o(&self, k: usize) -> Option<S> {
        let (a, b) = self.g.get(k).copied().flatten()?;
        Some(self.s.at(a, b))
    }

    /// The group's text; '' when it took no part.
    pub fn s(&self, k: usize) -> S {
        self.o(k).unwrap_or_default()
    }

    pub fn span(&self, k: usize) -> (usize, usize) {
        self.g.get(k).copied().flatten().unwrap_or((0, 0))
    }

    pub fn start(&self) -> usize {
        self.span(0).0
    }

    pub fn end(&self) -> usize {
        self.span(0).1
    }
}

/// A string that is read match by match. It is looked over once, however many matches there are.
pub struct Walk<'a> {
    s: &'a S,
    re: Rc<Re>,
    chars: bool,
    hay: Hay<'a>,
}

impl<'a> Walk<'a> {
    /// The match that begins at the place; the text before it is there for a look behind.
    pub fn at(&self, from: usize) -> Option<Cap<'a>> {
        let rx = self.re.of(self.chars)?;
        if unsure(rx, &self.hay) {
            return None;
        }
        let r = rx.captures_at(&self.hay, from);
        let g = r.map_err(|e| failed(e.message())).ok().flatten()?;
        let c = Cap { s: self.s, g };
        (c.start() == from).then_some(c)
    }
}

/// What a match is replaced by: a text with `$1` to `$9`, or a function.
pub trait Rep {
    fn of(&self, c: &Cap) -> S;
}

impl Rep for &str {
    fn of(&self, c: &Cap) -> S {
        let mut out = S::default();
        let mut rest = *self;
        while let Some(i) = rest.find('$') {
            out.add(&rest[..i]);
            let k = rest
                .as_bytes()
                .get(i + 1)
                .map_or(0, |d| d.wrapping_sub(b'0'));
            assert!((1..=9).contains(&k), "a group of the match: {self}");
            out.push(&c.s(usize::from(k)));
            rest = &rest[i + 2..];
        }
        out.add(rest);
        out
    }
}

impl<F: Fn(&Cap) -> S> Rep for F {
    fn of(&self, c: &Cap) -> S {
        self(c)
    }
}

// ------------------------------------------------------------------ patterns

/// A pattern of the source text, or one made at run time.
pub trait Pat {
    fn re(&self, f: &'static str) -> Rc<Re>;
}

impl Pat for &'static str {
    fn re(&self, f: &'static str) -> Rc<Re> {
        type Key = (usize, usize, &'static str);
        thread_local!(static KEPT: RefCell<HashMap<Key, Rc<Re>>> = RefCell::default());
        let key = (self.as_ptr() as usize, self.len(), f);
        if let Some(r) = KEPT.with_borrow(|k| k.get(&key).cloned()) {
            return r;
        }
        let r = made(&expand(self), f);
        KEPT.with_borrow_mut(|k| k.insert(key, r.clone()));
        r
    }
}

impl Pat for &S {
    fn re(&self, f: &'static str) -> Rc<Re> {
        made(self, f)
    }
}

impl Pat for &Rc<Re> {
    fn re(&self, _f: &'static str) -> Rc<Re> {
        Rc::clone(self)
    }
}

/// How many patterns with their letters a run keeps.
const KEEP: usize = 4096;

fn made(src: &S, f: &'static str) -> Rc<Re> {
    type Key = (Vec<u8>, bool, &'static str);
    thread_local!(static KEPT: RefCell<HashMap<Key, Rc<Re>>> = RefCell::default());
    let key = (src.0.b.clone(), src.0.utf8, f);
    if let Some(r) = KEPT.with_borrow(|k| k.get(&key).cloned()) {
        return r;
    }
    let r = Rc::new(Re::new(src.clone(), f));
    KEPT.with_borrow_mut(|k| {
        if k.len() >= KEEP {
            k.clear();
        }
        k.insert(key, r.clone())
    });
    if crate::seams::test_mode() {
        USED.with_borrow_mut(|u| u.push((src.clone(), f)));
    }
    r
}

/// As long as one lives (each check of an approval holds one, in `approvals::Ap`), a match under `/i` that a
/// character with several letters in its fold could change is a failure.
pub struct Strict(());

impl Strict {
    pub fn new() -> Strict {
        STRICT.set(STRICT.get() + 1);
        Strict(())
    }
}

impl Drop for Strict {
    fn drop(&mut self) {
        STRICT.set(STRICT.get() - 1);
    }
}

/// Runs `f` as if no [`Strict`] lived: what it reads is asked for such characters by itself.
pub fn apart<T>(f: impl FnOnce() -> T) -> T {
    let was = STRICT.replace(0);
    let r = f();
    STRICT.set(was);
    r
}

/// Whether the match cannot be relied on; it is noted then.
fn unsure(rx: &Rx, hay: &Hay) -> bool {
    let unsure = STRICT.get() > 0 && rx.unsure(hay);
    if unsure {
        failed("a character that folds to several");
    }
    unsure
}

thread_local! {
    static STRICT: Cell<usize> = const { Cell::new(0) };
    static FAILURE: RefCell<Option<String>> = const { RefCell::new(None) };
    static LOST: Cell<Option<&'static str>> = const { Cell::new(None) };
    static USED: RefCell<Vec<(S, &'static str)>> = const { RefCell::new(Vec::new()) };
}

/// The patterns made since the last call, in test mode: tests/approvals.rs compares each with Perl.
pub fn take_used() -> Vec<(S, &'static str)> {
    USED.take()
}

/// Notes that an answer cannot be relied on.
pub fn failed(why: &str) {
    FAILURE.with_borrow_mut(|f| {
        f.get_or_insert_with(|| why.to_string());
    });
}

/// Why an answer since the last call cannot be relied on; None: all of them can.
pub fn take_failure() -> Option<String> {
    let lost = take_lost();
    FAILURE.take().or(lost.map(String::from))
}

/// Notes that git did not say what it was asked. Whoever can tell which answers rest on it asks with
/// [`losing`] and then [`take_lost`]; for anyone else it is a failure ([`take_failure`]).
pub fn lost(why: &'static str) {
    LOST.set(LOST.get().or(Some(why)));
}

/// The first answer of git's that was lost since the last call.
pub fn take_lost() -> Option<&'static str> {
    LOST.take()
}

/// Runs `f`, and whether an answer of git's was lost in it. The note stays.
pub fn losing<T>(f: impl FnOnce() -> T) -> (T, bool) {
    let before = LOST.take();
    let r = f();
    let now = LOST.get();
    LOST.set(before.or(now));
    (r, now.is_some())
}

/// Runs a question to git: a failure noted in it is an answer that was lost ([`lost`]).
pub fn by_git<T>(f: impl FnOnce() -> T) -> T {
    let before = FAILURE.take();
    let r = f();
    if FAILURE.take().is_some() {
        lost("a git call that did not end by itself");
    }
    FAILURE.set(before);
    r
}

/// A compiled pattern. On ASCII text and on characters it runs by Unicode's rules, which say the same
/// of ASCII text as Perl's byte rules; the form for other bytes is made when such a text comes.
pub struct Re {
    src: S,
    f: Flags,
    chars: OnceCell<Option<Rx>>,
    bytes: OnceCell<Option<Rx>>,
}

fn kept(r: Result<Rx, RxErr>) -> Option<Rx> {
    r.map_err(|e| failed(e.message())).ok()
}

impl Re {
    pub fn new(src: S, f: &str) -> Re {
        Re {
            src,
            f: Flags::parse(f).expect("Perl's i, m, s or x"),
            chars: OnceCell::new(),
            bytes: OnceCell::new(),
        }
    }

    /// `"$re"`, to stand in another pattern.
    pub fn qr(&self) -> S {
        let on = |b: bool, c: &'static str| if b { c } else { "" };
        let f = self.f;
        let head = [
            "(?^",
            on(f.m, "m"),
            on(f.s, "s"),
            on(f.i, "i"),
            on(f.x, "x"),
            ":",
        ]
        .concat();
        fmt("{}{})", &[&s(&head), &self.src])
    }

    fn on(&self, t: &S) -> Option<&Rx> {
        self.of(self.by_chars(t))
    }

    /// Whether it runs on the text's characters, not its bytes. It looks over the whole text.
    fn by_chars(&self, t: &S) -> bool {
        t.0.utf8 || self.src.0.utf8 || t.0.b.is_ascii()
    }

    fn of(&self, chars: bool) -> Option<&Rx> {
        if chars {
            let wide = || kept(Rx::for_chars(&self.src.0, self.f));
            self.chars.get_or_init(wide).as_ref()
        } else {
            self.bytes
                .get_or_init(|| kept(Rx::new(&self.src.0, self.f)))
                .as_ref()
        }
        .or_else(|| {
            failed("a pattern that does not compile");
            None
        })
    }

    /// The first match at an offset or behind it.
    pub fn at(&self, t: &S, from: usize) -> Option<Groups> {
        let (rx, hay) = (self.on(t)?, Hay::new(&t.0));
        if unsure(rx, &hay) {
            return None;
        }
        let r = rx.captures_at(&hay, from);
        r.map_err(|e| failed(e.message())).ok().flatten()
    }

    pub fn all(&self, t: &S) -> Vec<Groups> {
        let Some(rx) = self.on(t) else {
            return Vec::new();
        };
        let hay = Hay::new(&t.0);
        if unsure(rx, &hay) {
            return Vec::new();
        }
        let r = rx.all(&hay);
        r.map_err(|e| failed(e.message())).unwrap_or_default()
    }
}

/// A pattern made of a text with `{}` places and the parts for them.
pub fn re(p: &str, f: &'static str, parts: &[&S]) -> Rc<Re> {
    made(&fmt_re(p, parts), f)
}

/// [`fmt`] of a pattern: `{}` is no quantifier there either.
pub fn fmt_re(p: &str, parts: &[&S]) -> S {
    let l: Vec<S> = p.split("{}").map(expand).collect();
    let mut out = S::default();
    for (i, x) in l.iter().enumerate() {
        if i > 0 {
            out.push(parts[i - 1]);
        }
        out.push(x);
    }
    assert_eq!(l.len(), parts.len() + 1, "{p}");
    out
}

/// Perl's `quotemeta`, as far as a pattern reads it: a backslash before each ASCII character that is no
/// word character.
pub fn quote(x: &S) -> S {
    let mut b = Vec::with_capacity(x.size());
    for &c in &x.0.b {
        if c < 0x80 && !c.is_ascii_alphanumeric() && c != b'_' {
            b.push(b'\\');
        }
        b.push(c);
    }
    S(PStr { b, utf8: x.0.utf8 })
}

/// `join '|', map { quotemeta } @l`.
pub fn any<'a>(l: impl IntoIterator<Item = &'a S>) -> S {
    let q: Vec<S> = l.into_iter().map(quote).collect();
    join("|", &q)
}

/// `$transcript::YES`: the short answers that agree, the longest first.
const YES: &[&str] = &[
    "yes",
    "y",
    "yep",
    "yeah",
    "yup",
    "ok",
    "okay",
    "sure",
    "approve",
    "approved",
    "confirm",
    "confirmed",
    "agree",
    "agreed",
    "go",
    "go ahead",
    "go on",
    "go for it",
    "do it",
    "do that",
    "do so",
    "proceed",
    "please do",
    "sounds good",
    "lgtm",
    "of course",
    "так",
    "ага",
    "ок",
    "окей",
    "добре",
    "гаразд",
    "згоден",
    "згодна",
    "погоджуюсь",
    "погоджуюся",
    "підтверджую",
    "схвалюю",
    "схвалено",
    "роби",
    "давай",
    "звісно",
    "продовжуй",
    "да",
    "хорошо",
    "ладно",
    "согласен",
    "согласна",
    "подтверждаю",
    "одобряю",
    "одобрено",
    "делай",
    "конечно",
    "продолжай",
    "вперед",
    "вперёд",
    "ja",
    "klar",
    "einverstanden",
    "bestätigt",
    "genehmigt",
    "mach das",
    "mach es",
    "mach weiter",
    "in ordnung",
    "passt",
    "nur zu",
];

fn yes() -> String {
    let mut l = YES.to_vec();
    l.sort_by_key(|x| std::cmp::Reverse(x.chars().count()));
    l.iter()
        .map(|x| x.replace(' ', "\\ "))
        .collect::<Vec<_>>()
        .join("|")
}

/// The named patterns, each with those it names put in.
fn named() -> &'static HashMap<&'static str, String> {
    static L: OnceLock<HashMap<&'static str, String>> = OnceLock::new();
    L.get_or_init(|| {
        let mut l = HashMap::from([("YES", yes())]);
        for (name, src, f) in DEFS {
            let x = put_in(src, &l);
            // Perl writes the modifiers in this order
            let f: String = "msix".chars().filter(|c| f.contains(*c)).collect();
            l.insert(name, format!("(?^{f}:{x})"));
        }
        l
    })
}

/// A pattern of the source text with the named ones put in.
pub fn expand(p: &str) -> S {
    s(&put_in(p, named()))
}

fn put_in(p: &str, l: &HashMap<&'static str, String>) -> String {
    let mut out = String::with_capacity(p.len());
    let mut rest = p;
    while let Some(i) = rest.find('$') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        let (name, end) = match after.strip_prefix('{') {
            Some(a) => match a.find('}') {
                Some(e) => (&a[..e], e + 2),
                None => ("", 0),
            },
            None => {
                let n = after.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
                let n = n.unwrap_or(after.len());
                (&after[..n], n)
            }
        };
        if i > 0 && rest.as_bytes()[i - 1] == b'\\'
            || !name.starts_with(|c: char| c.is_ascii_uppercase())
        {
            out.push('$');
            rest = after;
            continue;
        }
        out.push_str(
            l.get(name)
                .unwrap_or_else(|| panic!("no pattern ${name} in {p}")),
        );
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// One character as a string.
pub fn chr(cp: u64) -> S {
    let mut b = Vec::new();
    push_utf8(&mut b, cp);
    let utf8 = cp >= 0x80;
    S(PStr { b, utf8 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// A source file beside this one, read as the test runs.
    fn source(file: &str) -> String {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/skills")
            .join(file);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    /// The raw strings of a source file, its tests left out: every pattern stands in one.
    fn raw(file: &str) -> Vec<String> {
        let code = file.split("#[cfg(test)]").next().unwrap_or("");
        let lit = regex::Regex::new(r###"(?s)\br(?:"([^"]*)"|#"(.*?)"#|##"(.*?)"##)"###).unwrap();
        let one = |c: regex::Captures| {
            let m = (1..=3).find_map(|i| c.get(i)).unwrap();
            // a part put in later: a word
            m.as_str().replace("{}", "[a-z]+")
        };
        lit.captures_iter(code).map(one).collect()
    }

    /// What reads its opening quote again at the end: the limit of rx.rs ends these.
    const AGAIN: [&str; 2] = [
        r#"\A([`"'])(.*)\1\z"#,
        r#"(?<![^ (])([`'"])([A-Za-z0-9_!#][A-Za-z0-9_.\/!#-]*)\1(?![^ ,.)])"#,
    ];

    /// No pattern of the approvals or the lint can run on and on: each is linear or one that rx/memo.rs takes
    /// (but for [`AGAIN`]),
    /// and each ends on long lists of its own words that do not end as it wants.
    #[test]
    fn no_pattern_of_the_approvals_or_the_lint_runs_on() {
        let files = [
            "approvals/acts.rs",
            "approvals/answers.rs",
            "approvals/carry.rs",
            "approvals/denied.rs",
            "approvals/handoff.rs",
            "approvals/lint.rs",
            "approvals/mod.rs",
            "approvals/moved.rs",
            "approvals/prod.rs",
            "approvals/records.rs",
            "approvals/summary.rs",
            "approvals/words.rs",
            "lint/mod.rs",
            "lint/fix.rs",
            "lint/ids.rs",
            "lint/items.rs",
        ];
        let mut l: BTreeSet<String> = files.iter().flat_map(|f| raw(&source(f))).collect();
        assert!(l.len() > 300, "{}", l.len());
        l.extend(DEFS.iter().map(|(name, _, _)| format!("${name}")));
        let word = regex::Regex::new(r"[A-Za-z]{2,}").unwrap();
        let (mut hard, mut bad, mut times) = (0, Vec::new(), Vec::new());
        for p in &l {
            for f in ["", "i"] {
                let r = Re::new(expand(p), f);
                let a = s("a");
                // what is no pattern, and what the linear engine runs
                let known = r.on(&a).and_then(Rx::remembered);
                take_failure();
                let Some(known) = known else { continue };
                hard += 1;
                if !known && !AGAIN.contains(&&**p) {
                    bad.push(format!("not remembered: {p}"));
                }
                let src = String::from_utf8_lossy(&r.src.0.b).into_owned();
                let words: BTreeSet<&str> = word.find_iter(&src).map(|m| m.as_str()).collect();
                let words: Vec<&str> = words.into_iter().collect();
                let at = std::time::Instant::now();
                let step = words.len().div_ceil(8).max(1);
                for (i, w) in words.iter().enumerate().step_by(step) {
                    let next = words[(i * 7 + 3) % words.len()];
                    for sep in [", ", " ", " and "] {
                        let part = [w, sep, next, sep].concat();
                        let t = part.repeat(1_600 / part.len());
                        for t in [format!("{t}\u{1}"), format!("; ({t}x: 1"), format!("`{t}'")] {
                            r.all(&s(&t));
                            if let Some(why) = take_failure() {
                                bad.push(format!("{why}: {p} on {t}"));
                            }
                        }
                    }
                }
                times.push((at.elapsed().as_millis(), p));
            }
        }
        times.sort();
        println!("{hard} patterns, {:?}", &times[times.len() - 12..]);
        assert!(hard > 150, "{hard}");
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Parts of either kind give what Perl's `.` gives, and a part added costs its own length: ASCII parts in a
    /// text of characters took the length of the whole text each.
    #[test]
    fn a_part_added_copies_nothing_else() {
        let kinds = [
            S(PStr::ascii("")),
            S(PStr::chars("")),
            S(PStr::ascii("a")),
            S(PStr::chars("a")),
            S(PStr::bytes(b"\xe9")),
            S(PStr::chars("\u{2014}")),
        ];
        for a in &kinds {
            for b in &kinds {
                let mut x = a.clone();
                x.push(b);
                assert_eq!(x, cat(&[a, b]), "{a:?} {b:?}");
                if !b.is_empty() {
                    assert_eq!(x.0.utf8, a.0.utf8 || b.0.utf8, "{a:?} {b:?}");
                }
            }
        }
        let mut x = S(PStr::chars("\u{2014}"));
        x.0.b.reserve(1 << 20);
        let at = x.0.b.as_ptr();
        for _ in 0..200_000 {
            x.push(&kinds[2]);
            x.push(&kinds[4]);
        }
        // no new buffer: nothing was copied
        assert_eq!((x.0.b.as_ptr(), x.len()), (at, 400_001));
    }

    /// Reports of many verbs that end in other words: twice the time for each more verb without a memory.
    #[test]
    fn a_long_report_is_read() {
        let r = Re::new(expand("$REPORT"), "");
        let dates = |n: usize| {
            let one = |i: usize| format!("confirmed {:02}:{:02}", 9 + i / 4, 15 * (i % 4));
            (0..n).map(one).collect::<Vec<_>>().join(", ")
        };
        for (name, t) in [
            ("16 dates", dates(16) + ", the docs are next"),
            ("20 dates", dates(20) + ", the docs are next"),
            ("50 dates", dates(50) + ", the docs are next"),
            ("20 asked", "asked, ".repeat(20) + "X"),
            ("20 given", "given and ".repeat(20) + "X"),
            ("190 given", "given and ".repeat(190) + "X"),
            ("14 asked", "asked, ".repeat(14) + "then push"),
        ] {
            let at = std::time::Instant::now();
            assert_eq!(r.all(&s(&t)), Vec::<crate::rx::Groups>::new(), "{name}");
            println!("{name}, {} characters: {:?}", t.len(), at.elapsed());
            assert_eq!(take_failure(), None, "{name}");
        }
        assert_eq!(r.all(&s(&dates(20))).len(), 1);
    }

    #[test]
    fn every_named_pattern_compiles() {
        let t = s("yes, push it to main");
        let mut l: Vec<(u128, &str)> = Vec::new();
        for (name, _, _) in DEFS {
            let p = expand(&format!("${name}"));
            let at = std::time::Instant::now();
            let r = Re::new(p, "");
            r.at(&t, 0);
            l.push((at.elapsed().as_micros(), name));
            assert_eq!(take_failure(), None, "{name}");
        }
        l.sort();
        println!(
            "{} us in all, {:?}",
            l.iter().map(|x| x.0).sum::<u128>(),
            &l[l.len() - 25..]
        );
    }
}
