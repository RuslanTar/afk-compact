//! rx: the regex layer (step 8).
//!
//! Perl's regex dialect over Perl strings (`jsonc::PStr`: a byte string or a character string),
//! with Perl's match spans in **bytes** of the string's buffer whatever the string holds. Check:
//! the 63 span goldens (tests/vectors/regex-spans) with zero diffs, through the `__test
//! regex_spans` builtin, which `tools/vectors-check --regex-spans` runs.
//!
//! **Which rules a match uses** (Perl's `/d`, the default): Unicode rules when the pattern is
//! held as characters (a spec string with a non-ASCII literal, `jsonc::decode` gives the rest
//! as bytes), when it names a Unicode-only construct (`\p{..}`, `\N{U+..}`, a code point above
//! FF), or when the string is a character string; else ASCII rules over bytes. A byte string
//! matched under Unicode rules reads as Latin-1 (byte n is U+00n). So:
//! - ASCII rules: `regex::bytes` with Unicode off, one byte per character; `\s` is
//!   `[\t\n\x0B\f\r ]`, `\w` `[0-9A-Za-z_]`, `\d` `[0-9]`, `\b` beside them; `\h` and `\v`
//!   are Perl's fixed sets (`\h` takes the byte A0, `\v` the byte 85). A pattern for the
//!   backtracking engine runs on the string's Latin-1 copy instead (fancy-regex's bytes mode
//!   refuses a literal above 7F and its `\b` is Unicode's), with those ASCII classes spelled
//!   out and `\b` as lookarounds over `[0-9A-Za-z_]`.
//! - Unicode rules: the string's characters as UTF-8 (a "prepared" copy, offsets mapped back),
//!   `\w`, `\d`, `\s` and the POSIX classes from the pinned tables below (Perl 5.34.1, Unicode
//!   13.0.0: `\w` 733 ranges, `\s` 10, `\d` 61), never from the regex
//!   crate's own newer tables. `\b` is the engines' Unicode word boundary, made Perl's by the
//!   stand-ins ([`stand_in`]): a character the two `\w` tables disagree on ([`RUST_ONLY_WORD`],
//!   [`PERL_ONLY_WORD`]; both pinned, a unit test recomputes them over every code point) is
//!   matched as a stand-in of Perl's class, each [`RUST_ONLY_WORD`] character and each
//!   surrogate as one of its own (Plane 16 private use, in no class as emitted here, with no
//!   case), so a class or literal that names one of them takes it alone. A class item's range
//!   is translated through the same map ([`uni_range`]).
//!
//! **Two engines** (one engine per site): `regex` (linear) for a pattern with no
//! lookaround, backreference, atomic group or possessive quantifier after translation;
//! `fancy-regex` (backtracking) for the rest, behind a `regex` prefilter derived from the same
//! pattern (lookarounds dropped, `$` as `(?m:$)`, a backreference replaced by its group's
//! text under `(?i:...)`, or by any text when the group holds an assertion or an `/i` scope,
//! which hold only where the group stood): the prefilter matches a superset, so the exact
//! engine runs anchored at each prefilter start, in order, and the first that matches is
//! Perl's leftmost match. An attempt that goes back more than [`QUICK`] times ends, and the search
//! goes on from there (or from the start after [`STARTS`] others that failed) in memo.rs, which gives the
//! same matches and remembers the places that failed, as Perl does for repeated groups: some patterns take
//! twice the time for each more word otherwise. What memo.rs does not take is tried at each start with a
//! greater limit after the other ([`TIERS`]). Both count what they do against one budget ([`Work`]) that a
//! search has for all its starts, and [`Rx::all`] for all its matches. (The first
//! attempts are not counted, [`STARTS`] of [`QUICK`] steps back at most for each match: a text of many
//! matches, each after that many steps, takes longer than the budget says. No shipped pattern does so.) Past it the answer is
//! [`RxErr::Limit`], which no caller may take for "no match" where that lets something pass. That is two or
//! three seconds of processor time in a release build, and more for a text of several 100 KB. What the prefilter reads is counted too:
//! past its share the search goes on without it. The
//! `wait` user regex with [`USER_BACKTRACK_LIMIT`] per attempt, and a deadline
//! if the caller sets one ([`Rx::until`], checked before each attempt and each match of
//! [`Rx::all`]): past either a match answers [`RxErr::Limit`], which the caller maps to exit 70
//! ([`RxErr::EXIT`], as Perl's `--max` alarm exits 70).
//!
//! **Translation** (Perl syntax to the engines'): `$` without `/m` is `(?=\n?\z)` (end, or
//! before a final newline) and `\Z` the same; `^` with `/m` is Perl's (not after a final
//! newline at the end); `.` is `[^\n]`; `\h \H \v \V \R \N` are their classes; classes are
//! re-emitted item by item (so `&&`, `--`, `~~` and `[` stay literal, as in Perl); `/x` is
//! applied here (Perl keeps blanks inside a class); `{,n}` and blanks inside braces as Perl
//! 5.34, a bound above 65534 refused as Perl refuses it; a `{` that is no quantifier is
//! literal; an unknown escaped letter is the letter (Perl passes it through with a warning);
//! a bare `(?i)` covers the rest of its group, later branches too, emitted as `(?i:...)`
//! scopes (fancy-regex would carry a bare one past the group into a backreference); under
//! `/i` a POSIX class is not folded (Perl's `[:upper:]` and `[:lower:]` are then `Cased`,
//! `[:ascii:]` does not take the long s).
//!
//! **Two refusals.** [`RxErr::Compile`] says that Perl refuses the pattern too (a code block is
//! one: Perl takes none in a pattern made at run time). [`RxErr::Unsupported`] is for a pattern
//! Perl takes and this layer does not: `\G`, `\K`, `\X`, `\b{..}`, `\N{name}`, verbs, recursion,
//! conditionals, branch reset, `(?[..])`, the `n`, `a`, `u`, `l`, `d`, `p` and `xx` modifiers,
//! `{n,m}` with n > m, a digit that is none in `\x{..}` or `\o{..}`, groups nested more than
//! [`MAX_NEST`] deep (the translation and the engines' parsers recurse per level; Perl's own
//! limit is 999), and what an engine itself refuses. It is also the answer where this layer
//! cannot tell: the reading stops there, so a syntax error after it is not seen, nor is a
//! property, a character name or a lookbehind length Perl refuses told from one it takes. A
//! caller must never take it for "invalid" or "no match" (a secret rule dropped so would let a
//! secret through). The unit test `the_two_refusals_are_perls` holds both to Perl's answers.
//!
//! **A user's pattern** is compiled by [`Rx::user`] alone, which takes only what the list in
//! listed.rs names: runs of plain ASCII, matched by the linear engine on the string's own bytes.
//! Neither this translation nor the backtracking engine has a part in it. The rest is
//! [`RxErr::Unsupported`], so the known gaps below, and any not known yet, are out of its reach.
//!
//! **A pattern of the spec** is compiled by [`Rx::of_spec`]: the shipped ones, a closed set
//! (shipped.rs) that the goldens compare with Perl, by this translation; any other one (a damaged
//! or changed spec) as a user's.
//!
//! Known gaps, none exercised by the goldens or the spec's patterns:
//! - `/i` under Unicode rules folds to several letters as Perl does for the characters of
//!   [`MULTI`] in a run of literals ([`P::fold_run`]), not for the other ones of [`SEVERAL`] (Perl finds
//!   `wait` in `wai\u{1e97}` where it stands beside another word: `(?:wait|hold)`), nor in a class
//!   that names one, nor for letters that a group, an escape or a class of one letter parts, nor in a
//!   backreference. [`Rx::unsure`] tells where that may matter, and an approval is not judged there
//!   (skills/perl.rs `Strict`). And under ASCII rules on the
//!   backtracking engine a class still folds the Latin-1 letters C0-FE;
//! - `\p{..}` uses the regex crate's Unicode tables (16.0) and property names, so it differs
//!   from Perl on characters assigned after Unicode 13 (matched as private-use stand-ins);
//! - after an empty match the next search starts one character on (Perl first tries a
//!   non-empty match at the same place);
//! - a quantified group whose last pass matched empty keeps the previous pass's capture (Perl:
//!   `(a*)+b` on `aab` gives group 1 `[2,2]`, the engines `[0,2]`);
//! - Perl stops a repeated group that holds a quantifier (its CURLYX loop) after 65,535 passes
//!   and goes on from there: `(?:\n[ \t]*)*` on 70,000 newlines matches 65,535; the engines
//!   take all (secrets.rs matches the spec's `pem` rule by hand with Perl's limit; `cookie`
//!   would differ on a header of more than 65,535 `name=value;` pairs);
//! - fancy-regex runs a repeated group that holds a lookaround or backreference in its own VM,
//!   one stack entry per pass, with a fixed stack of 1,000,000 entries: past it memo.rs
//!   goes on, and a pattern that one does not take answers [`RxErr::Limit`], where Perl matches;
//! - Perl leaves a group set that a negative lookahead which failed has set (`(?!(b)ba)` on `babb`: group 1 is
//!   `[0,1]`), the engines do not; no pattern of the helper reads such a group;
//! - a search and a global one stop at their budget ([`Work`]) with [`RxErr::Limit`]; Perl has no limit;
//! - every code point past U+10FFFF is one stand-in, every real character of Plane 16's
//!   private use area (U+100000 to U+10FFFD) another, U+10FFFE and U+10FFFF a third: a literal
//!   or class that names one of a group takes the whole group (`\x{110000}` matches U+110001),
//!   and a backreference cannot tell them apart;
//! - nesting: unsupported past [`MAX_NEST`] levels (Perl takes 999); the regex crate's own limit
//!   of 250 counts the scopes the translation adds, and fancy-regex has a lower one for nested
//!   lookarounds, so a few patterns nested less deep are unsupported too;
//! - a counted repeat Perl takes (up to 65534) can pass the engines' size limit (128 MiB
//!   compiled) and not compile;
//! - the user regex: a fixed backtrack count per attempt where Perl has a wall-clock alarm
//!   (`--max` plus the slack), so a match Perl finishes inside `--max` can answer
//!   [`RxErr::Limit`] (exit 70) here: `^(?:(a)|a)+\1?$` on 28 a's and `\nb` stops after
//!   0.2 s, perl 5.34.1 answered after 80 s. Matching Perl needs the caller to run the match on
//!   a thread it abandons at the deadline, as corelib/userre.rs does for the settings' patterns.
//!
//! Checks besides the goldens (unit tests): the pinned tables (`\w \s \d \h \v` and every
//! POSIX class, with and without `/i`) against this machine's perl when it has Unicode
//! 13.0.0; every code point through `\w \s \d \h \v \b` and every POSIX class, with and
//! without `/i`, against the tables; the stand-in ranges recomputed from the engines' `\w`;
//! and Perl's own spans for each case of `CASES` (syntax, modifiers, both rules, both
//! engines), run through `perl` (no perl fails these tests, unless STORE_NO_PERL=1 skips them).
//!
//! The spec strings are read three ways by the Perl helper (tests/vectors/regex-spans/README.md
//! "Readers", open question T12-Q1): [`Reading::Core`] (these goldens), [`Reading::Skills`]
//! (every string as characters) and [`Reading::Watch`] (every string as bytes). The type
//! carries all three, so a site can say which one it copies.
//!
//! `__test regex_spans` (line format of tests/vectors/regex-spans/README.md "Runner contract
//! (R0b)"): `in` = `{"text": <byte value>, "mode": "bytes"|"text", "patterns": [{"id", "re",
//! "chars", "flags"?}], "reading"?}`. `text` mode is util::text: a string with a byte >= 80
//! that Perl's lax `utf8::decode` takes becomes a character string. `reading` (default `core`)
//! is `core` (each pattern as `chars` says), `skills` (as characters) or `watch` (as bytes);
//! `flags` is Perl modifier letters (`i`, `m`, `s`, `x`). `out` = one spans value per pattern,
//! as the span files write it (`[[[start, end], group or null, ...], ...]`).

use crate::jsonc::PStr;
use crate::testkit::{Builtin, Ctx, Tv};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

mod listed;
mod memo;
mod shipped;
pub use listed::Reads;

/// One match: the whole match, then every capture group of the pattern (None: it took no part),
/// as byte offsets into the string's buffer.
pub type Groups = Vec<Option<(usize, usize)>>;

/// The backtrack limit of the `wait` user regex, per match attempt of the backtracking engine
/// (each prefilter candidate is one attempt: [`Rx::until`] bounds them all).
pub const USER_BACKTRACK_LIMIT: usize = 10_000_000;

/// How often one attempt of the backtracking engine may go back before memo.rs takes the search over: a
/// matter of time only.
const QUICK: usize = 10_000;

/// How many starts of a search may fail, each within [`QUICK`], before memo.rs takes it over: what failed for
/// one start is not tried for the next there.
const STARTS: usize = 4096;

/// How often an attempt may go back, one limit tried after the other, for a pattern memo.rs does not take. An
/// attempt counts as its limit, so at most some 30 times what it did.
const TIERS: [usize; 4] = [64, QUICK, 300_000, 10_000_000];

/// What one search may cost, over all its starts, and [`Rx::all`] over all its matches: the text's own size
/// is part of it.
struct Work {
    /// Steps of memo.rs, and how often the backtracking engine goes back.
    steps: Cell<usize>,
    /// Bytes the prefilter may still read, as far as it says (to the end of each match).
    pre: Cell<usize>,
}

impl Work {
    fn of(len: usize) -> Work {
        Work {
            steps: Cell::new(memo::STEPS + memo::STEPS_A_BYTE * len),
            pre: Cell::new((1 << 24) + 64 * len),
        }
    }

    /// Takes `n` steps; None when they are not left.
    fn take(&self, n: usize) -> Option<()> {
        let left = self.steps.get().checked_sub(n);
        self.steps.set(left.unwrap_or(0));
        left.map(|_| ())
    }

    /// The prefilter's next start, while it may read on: Err when it may not.
    fn next(
        &self,
        pre: &regex::bytes::Regex,
        text: &[u8],
        pos: usize,
    ) -> Result<Option<usize>, ()> {
        let left = self.pre.get();
        if left == 0 {
            return Err(());
        }
        let m = pre.find_at(text, pos);
        let read = m.map_or(text.len(), |m| m.end()) - pos;
        self.pre.set(left.saturating_sub(read + 1));
        Ok(m.map(|m| m.start()))
    }
}

/// Perl's modifiers this layer takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Flags {
    pub i: bool,
    pub m: bool,
    pub s: bool,
    pub x: bool,
}

impl Flags {
    /// Modifier letters (`i`, `m`, `s`, `x`); any other letter is refused.
    pub fn parse(letters: &str) -> Result<Flags, RxErr> {
        let mut f = Flags::default();
        for c in letters.chars() {
            match c {
                'i' => f.i = true,
                'm' => f.m = true,
                's' => f.s = true,
                'x' => f.x = true,
                _ => {
                    return Err(RxErr::Unsupported(format!("modifier {c} is not supported")));
                }
            }
        }
        Ok(f)
    }
}

/// How a spec string is held (tests/vectors/regex-spans/README.md "Readers"; T12-Q1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    /// spec.pm (`jsonc::decode`): ASCII strings as bytes, a string with a non-ASCII literal as
    /// characters. The span goldens pin this one.
    Core,
    /// skills::spec (`skills::util::json_decode`): every string as characters.
    Skills,
    /// watch::ctx (`watch::json::decode`): every string as bytes (a non-ASCII literal is its
    /// UTF-8 bytes).
    Watch,
}

impl Reading {
    pub fn parse(name: &str) -> Option<Reading> {
        match name {
            "core" => Some(Reading::Core),
            "skills" => Some(Reading::Skills),
            "watch" => Some(Reading::Watch),
            _ => None,
        }
    }

    /// The pattern string this reading gives for a spec string's text (`chars`: what the core
    /// reading holds it as).
    pub fn pattern(self, text: &str, chars: bool) -> PStr {
        let as_chars = match self {
            Reading::Core => chars,
            Reading::Skills => true,
            Reading::Watch => false,
        };
        if as_chars {
            PStr::chars(text)
        } else {
            PStr::bytes(text.as_bytes())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RxErr {
    /// The pattern does not compile (Perl: `qr//` dies).
    Compile(String),
    /// Perl takes the pattern, or may (the module text, "Two refusals"), and this layer cannot
    /// match it: never "invalid", never "no match".
    Unsupported(String),
    /// The backtracking engine gave up (its backtrack limit, or its stack), or the deadline
    /// ([`Rx::until`]) passed: exit 70.
    Limit(String),
}

impl RxErr {
    /// The exit code of a [`RxErr::Limit`] (Perl's `wait` overrun: `$X{internal}`).
    pub const EXIT: i32 = 70;

    pub fn message(&self) -> &str {
        match self {
            RxErr::Compile(m) | RxErr::Unsupported(m) | RxErr::Limit(m) => m,
        }
    }
}

enum Engine {
    /// `regex` on the string's own bytes (ASCII rules, Unicode off) or on its prepared copy.
    Lin(regex::bytes::Regex),
    /// `regex` with Unicode off, on the own bytes of a string of either kind: a user's pattern
    /// (listed.rs).
    Plain(regex::bytes::Regex),
    /// `fancy-regex` (Unicode mode) on the prepared copy, with a `regex` prefilter over the
    /// same copy. Under ASCII rules too: a byte string's copy is its Latin-1 reading and the
    /// pattern says `\w`, `\s`, `\d` and `\b` in ASCII terms (fancy-regex's bytes mode refuses a
    /// literal above 7F, and its own `\b` is Unicode's).
    Fancy {
        re: fancy_regex::Regex,
        pre: Option<regex::bytes::Regex>,
        slow: Option<Box<Slow>>,
    },
}

/// What takes over from an attempt past [`QUICK`]; each made when it is first needed.
struct Slow {
    exact: String,
    groups: usize,
    memo: OnceLock<Option<memo::Memo>>,
    /// The pattern with each limit of [`TIERS`].
    tiers: [OnceLock<Result<fancy_regex::Regex, String>>; TIERS.len()],
}

impl Slow {
    /// The leftmost match at `pos` or later (only at one of `pre`'s starts, as long as that one may read).
    fn captures_at(
        &self,
        text: &str,
        mut pos: usize,
        mut pre: Option<&regex::bytes::Regex>,
        deadline: Option<Instant>,
        work: &Work,
    ) -> Result<Option<Groups>, RxErr> {
        let memo = || memo::Memo::new(&self.exact, self.groups);
        let memo = self.memo.get_or_init(memo).as_ref();
        let mut search = memo.and_then(|m| memo::Search::new(m, text, deadline, work));
        while pos <= text.len() {
            past(deadline)?;
            if let Some(p) = pre {
                match work.next(p, text.as_bytes(), pos) {
                    Ok(None) => return Ok(None),
                    Ok(Some(start)) => pos = start,
                    Err(()) => pre = None,
                }
            }
            let hit = match &mut search {
                Some(s) => s.at(pos).map_err(|why| RxErr::Limit(why.into()))?,
                None => self.hard(text, pos, work)?,
            };
            if hit.is_some() {
                return Ok(hit);
            }
            pos += text[pos..].chars().next().map_or(1, char::len_utf8);
        }
        Ok(None)
    }

    /// The match that starts at `pos`, by the backtracking engine.
    fn hard(&self, text: &str, pos: usize, work: &Work) -> Result<Option<Groups>, RxErr> {
        for (limit, made) in TIERS.iter().zip(&self.tiers) {
            if work.take(*limit).is_none() {
                break;
            }
            let re = made.get_or_init(|| fancy(&self.exact, *limit).map_err(|e| e.to_string()));
            let re = re.as_ref().map_err(|e| RxErr::Limit(e.clone()))?;
            let hit = attempt(re, text, pos, true, self.groups);
            if !past_limit(&hit) {
                return hit.map_err(|e| RxErr::Limit(format!("regex: {e}")));
            }
        }
        Err(RxErr::Limit("the match goes back too often".into()))
    }
}

/// Whether an attempt went back more often than its limit allows, or kept more places to go back to than the
/// engine holds (memo.rs has no such end).
fn past_limit<T>(r: &Result<T, fancy_regex::Error>) -> bool {
    use fancy_regex::{
        Error,
        RuntimeError::{BacktrackLimitExceeded, StackOverflow},
    };
    matches!(
        r,
        Err(Error::RuntimeError(BacktrackLimitExceeded | StackOverflow))
    )
}

/// One attempt of the backtracking engine: at `pos` alone, or at it and later.
fn attempt(
    re: &fancy_regex::Regex,
    text: &str,
    pos: usize,
    anchored: bool,
    groups: usize,
) -> Result<Option<Groups>, fancy_regex::Error> {
    let input = fancy_regex::RegexInput::new(text)
        .from_pos(pos)
        .anchored(anchored);
    let r = re.captures_input(input)?;
    Ok(r.map(|c| {
        let group = |i| c.get(i).map(|m| (m.start(), m.end()));
        (0..=groups).map(group).collect()
    }))
}

fn fancy(exact: &str, limit: usize) -> Result<fancy_regex::Regex, fancy_regex::Error> {
    let mut b = fancy_regex::RegexBuilder::new(exact);
    b.backtrack_limit(limit);
    b.delegate_size_limit(1 << 27);
    b.build()
}

/// A compiled Perl pattern.
pub struct Rx {
    /// For byte strings when the pattern allows ASCII rules; None when it needs Unicode rules.
    ascii: Option<Engine>,
    /// For character strings, and byte strings when the pattern needs Unicode rules. An error
    /// here (the Unicode form of a pattern that compiled under ASCII rules failed: an engine
    /// limit) is the answer of such a match.
    uni: Result<Engine, RxErr>,
    /// For a character string where one character can stand for several letters of the pattern under
    /// `/i`, or the other way round; made at the first such string. None: no literal is read so.
    folded: OnceLock<Option<Result<Engine, RxErr>>>,
    /// What [`Rx::folded`] is made from: the pattern, its modifiers, the limit, and whether a
    /// character of [`MULTI`] or [`SEVERAL`] stands in the pattern itself. None: nothing is under `/i`.
    fold: Option<Fold>,
    groups: usize,
    /// Which engine byte strings and character strings get: `regex`, `fancy` or
    /// `fancy+prefilter` (`-`: none, the pattern needs Unicode rules / does not compile there).
    pub kind: (&'static str, &'static str),
    /// Past it a match answers [`RxErr::Limit`] ([`Rx::until`]).
    deadline: Option<Instant>,
    qr: PStr,
}

struct Fold {
    cps: Vec<u64>,
    flags: Flags,
    limit: usize,
    own: bool,
    /// A character of [`SEVERAL`] stands in a part of the pattern under `/i`.
    several: bool,
    /// Perl reads the pattern by Unicode's rules whatever the string holds (`/u`).
    u: bool,
}

impl Fold {
    /// Of a pattern a part of which is under `/i`.
    fn of(cps: Vec<u64>, flags: Flags, limit: usize, several: bool, u: bool) -> Fold {
        Fold {
            own: cps.iter().any(|&c| multi(c).is_some()),
            several,
            cps,
            flags,
            limit,
            u,
        }
    }

    fn engine(&self) -> Option<Result<Engine, RxErr>> {
        match translate_folded(&self.cps, self.flags, self.u) {
            Ok((_, 0)) => None,
            Ok((t, _)) => Some(build(&t, true, self.limit)),
            Err(e) => Some(Err(e)),
        }
    }
}

/// The characters that Perl's `/i` folds to several ASCII letters, and those letters.
const MULTI: [(char, &str); 9] = [
    ('\u{DF}', "ss"),
    ('\u{1E9E}', "ss"),
    ('\u{FB00}', "ff"),
    ('\u{FB01}', "fi"),
    ('\u{FB02}', "fl"),
    ('\u{FB03}', "ffi"),
    ('\u{FB04}', "ffl"),
    ('\u{FB05}', "st"),
    ('\u{FB06}', "st"),
];

/// The characters whose full case fold has several characters, but for U+00DF: Unicode 13's
/// CaseFolding.txt, status F (a test asks Perl's `fc`). No match under `/i` on a text that holds one is relied
/// on where an approval is judged ([`Rx::unsure`]).
const SEVERAL: [(u32, u32); 28] = [
    (0x130, 0x130),
    (0x149, 0x149),
    (0x1F0, 0x1F0),
    (0x390, 0x390),
    (0x3B0, 0x3B0),
    (0x587, 0x587),
    (0x1E96, 0x1E9A),
    (0x1E9E, 0x1E9E),
    (0x1F50, 0x1F50),
    (0x1F52, 0x1F52),
    (0x1F54, 0x1F54),
    (0x1F56, 0x1F56),
    (0x1F80, 0x1FAF),
    (0x1FB2, 0x1FB4),
    (0x1FB6, 0x1FB7),
    (0x1FBC, 0x1FBC),
    (0x1FC2, 0x1FC4),
    (0x1FC6, 0x1FC7),
    (0x1FCC, 0x1FCC),
    (0x1FD2, 0x1FD3),
    (0x1FD6, 0x1FD7),
    (0x1FE2, 0x1FE4),
    (0x1FE6, 0x1FE7),
    (0x1FF2, 0x1FF4),
    (0x1FF6, 0x1FF7),
    (0x1FFC, 0x1FFC),
    (0xFB00, 0xFB06),
    (0xFB13, 0xFB17),
];

fn folds_to_several(cp: u64) -> bool {
    cp >= 0x130 && u32::try_from(cp).is_ok_and(|c| in_table(&SEVERAL, c))
}

/// Whether the string holds a character of [`SEVERAL`].
pub fn holds_several(s: &PStr) -> bool {
    s.utf8 && !s.b.is_ascii() && s.code_points().into_iter().any(folds_to_several)
}

fn multi(cp: u64) -> Option<&'static str> {
    let l = MULTI.iter().find(|(c, _)| u64::from(*c as u32) == cp);
    l.map(|(_, to)| *to)
}

impl Rx {
    /// `qr/$src/` with these modifiers (the spec patterns, internal ones).
    pub fn new(src: &PStr, flags: Flags) -> Result<Rx, RxErr> {
        Rx::with_limit(src, flags, usize::MAX)
    }

    /// A pattern of the user's, the one way to compile one: only what is on the list of
    /// listed.rs, which means the same here and in Perl on every string. [`RxErr::Compile`] is then
    /// Perl's own refusal, and everything else [`RxErr::Unsupported`]. With [`Reads::Span`] it has
    /// no groups.
    pub fn user(src: &PStr, reads: Reads) -> Result<Rx, RxErr> {
        let p = listed::read(src, reads)?;
        // the list says that Perl takes it
        let re = lin(&p.re, false).or_else(|e| unsupported(format!("regex: {e}")))?;
        Ok(Rx {
            ascii: Some(Engine::Plain(re.clone())),
            uni: Ok(Engine::Plain(re)),
            folded: OnceLock::new(),
            fold: None,
            groups: p.groups,
            kind: ("plain", "plain"),
            deadline: None,
            qr: qr_text(src, Flags::default(), false, false),
        })
    }

    /// A pattern the spec holds: one that shipped (shipped.rs) by the whole translation, any other
    /// as a user's, so [`RxErr::Compile`] is Perl's refusal and nothing else.
    pub fn of_spec(src: &PStr) -> Result<Rx, RxErr> {
        if shipped(src) {
            Rx::new(src, Flags::default())
        } else {
            Rx::user(src, Reads::Groups)
        }
    }

    /// Whether [`Rx::of_spec`] leaves this pattern to Perl. The shipped ones compile (a test).
    pub fn left_to_perl(src: &PStr) -> bool {
        !shipped(src)
            && matches!(Rx::user(src, Reads::Groups), Err(e) if !matches!(e, RxErr::Compile(_)))
    }

    /// `new` with a limit of backtracks for one attempt. Never for a user's pattern
    /// ([`Rx::user`]).
    pub fn with_limit(src: &PStr, flags: Flags, limit: usize) -> Result<Rx, RxErr> {
        Rx::made(src, flags, limit, false)
    }

    /// [`Rx::new`] of an ASCII pattern for character strings alone (a byte string is read as Latin-1). It is
    /// still Perl's `/d` pattern: which characters that fold to several letters it finds hangs on that.
    pub fn for_chars(src: &PStr, flags: Flags) -> Result<Rx, RxErr> {
        Rx::made(
            &src.upgraded(),
            flags,
            usize::MAX,
            !src.utf8 && src.b.is_ascii(),
        )
    }

    /// `wide`: the pattern is held as characters here alone.
    fn made(src: &PStr, flags: Flags, limit: usize, wide: bool) -> Result<Rx, RxErr> {
        let cps = pattern_cps(src);
        let uni_engine = || -> Result<(Engine, Tr), RxErr> {
            let tu = translate(&cps, flags, Rules::Unicode)?;
            Ok((build(&tu, true, limit)?, tu))
        };
        let mut ascii = None;
        if !src.utf8 {
            let mut ta = translate(&cps, flags, Rules::Ascii)?;
            if !ta.force_uni {
                let uni = ta.hard;
                if uni {
                    ta = translate(&cps, flags, Rules::AsciiLatin1)?;
                }
                ascii = Some((build(&ta, uni, limit)?, ta));
            }
        }
        let (ascii, uni, t) = match ascii {
            // a pattern that needs Unicode rules: its Unicode form must compile
            None => {
                let (u, t) = uni_engine()?;
                (None, Ok(u), t)
            }
            // else a failure of the Unicode form shows on a character string only
            Some((a, t)) => (Some(a), uni_engine().map(|(u, _)| u), t),
        };
        let kind = (
            ascii.as_ref().map(Engine::kind).unwrap_or("-"),
            uni.as_ref().map(Engine::kind).unwrap_or("-"),
        );
        Ok(Rx {
            ascii,
            uni,
            folded: OnceLock::new(),
            fold: t.any_i.then(|| {
                Fold::of(
                    cps,
                    flags,
                    limit,
                    t.several,
                    t.force_uni || src.utf8 && !wide,
                )
            }),
            groups: t.groups,
            kind,
            deadline: None,
            qr: qr_text(src, flags, t.wide, t.run_on),
        })
    }

    /// `"$re"`, the text Perl gives the compiled pattern (`(?^:SRC)`); its bytes as UTF-8 name
    /// a pattern's marker file (corelib/userre.rs). Perl's own for every pattern [`Rx::user`]
    /// takes. Not kept for others: the `u` of a class of several code points with one above FF.
    pub fn qr(&self) -> &PStr {
        &self.qr
    }

    /// Whether this pattern can match on this string at all: a character string needs the
    /// Unicode form, which an engine may have refused ([`RxErr::Unsupported`]) although the other
    /// one compiled.
    pub fn runs_on(&self, s: &PStr) -> Result<(), RxErr> {
        match &self.ascii {
            Some(_) if !s.utf8 => Ok(()),
            _ => self.uni.as_ref().map(|_| ()).map_err(Clone::clone),
        }
    }

    /// A deadline (the `wait` user regex: Perl's `--max` alarm): a match still running at it
    /// answers [`RxErr::Limit`]. It is checked before each attempt of the backtracking engine
    /// (one per prefilter candidate) and before each match of [`Rx::all`]; one attempt is
    /// bounded by the backtrack limit only.
    pub fn until(mut self, deadline: Instant) -> Rx {
        self.deadline = Some(deadline);
        self
    }

    /// Whether memo.rs takes the pattern; None: it runs on the linear engine.
    #[cfg(test)]
    pub fn remembered(&self) -> Option<bool> {
        match &self.uni {
            Ok(Engine::Fancy { slow: Some(s), .. }) => {
                let memo = || memo::Memo::new(&s.exact, s.groups);
                Some(s.memo.get_or_init(memo).is_some())
            }
            _ => None,
        }
    }

    /// The number of capture groups (`$#+`).
    pub fn groups(&self) -> usize {
        self.groups
    }

    /// The leftmost match starting at byte `pos` or later (the text before `pos` is context,
    /// as with Perl's `pos`). `pos` must be a character boundary of a character string.
    pub fn captures_at(&self, hay: &Hay, pos: usize) -> Result<Option<Groups>, RxErr> {
        self.captures_by(hay, pos, self.deadline)
    }

    /// [`Rx::captures_at`] with a deadline of this call's own (as [`Rx::until`]).
    pub fn captures_by(
        &self,
        hay: &Hay,
        pos: usize,
        deadline: Option<Instant>,
    ) -> Result<Option<Groups>, RxErr> {
        self.captures_with(hay, pos, deadline, &Work::of(hay.size()))
    }

    fn captures_with(
        &self,
        hay: &Hay,
        pos: usize,
        deadline: Option<Instant>,
        work: &Work,
    ) -> Result<Option<Groups>, RxErr> {
        let engine = match (&self.ascii, hay.s.utf8) {
            (Some(Engine::Lin(re)), false) | (Some(Engine::Plain(re)), _) => {
                return Ok(lin_captures(re, &hay.s.b, pos, self.groups));
            }
            (Some(e), false) => e,
            _ => self.unicode(hay)?,
        };
        let p = hay.prep();
        let g = engine.captures_at(&p.buf, p.o2p(pos), self.groups, deadline, work)?;
        Ok(g.map(|g| {
            g.into_iter()
                .map(|s| s.map(|(a, b)| (p.p2o(a), p.p2o(b))))
                .collect()
        }))
    }

    /// The engine for this string under Unicode rules.
    fn unicode(&self, hay: &Hay) -> Result<&Engine, RxErr> {
        let fold = self.fold.as_ref().filter(|f| f.own || hay.prep().multi);
        let folded = fold.and_then(|f| self.folded.get_or_init(|| f.engine()).as_ref());
        folded.unwrap_or(&self.uni).as_ref().map_err(Clone::clone)
    }

    /// Whether Perl may see a match under `/i` here that this layer does not, or the other way round: a part of
    /// the pattern is under `/i`, and it or the string holds a character of [`SEVERAL`].
    pub fn unsure(&self, hay: &Hay) -> bool {
        let fold = self.fold.as_ref();
        fold.is_some_and(|f| f.several || hay.s.utf8 && hay.prep().several)
    }

    /// `$s =~ /$re/`.
    pub fn is_match(&self, hay: &Hay) -> Result<bool, RxErr> {
        Ok(self.captures_at(hay, 0)?.is_some())
    }

    /// Perl's `while ($s =~ /$re/g)` loop: every match in order. After an empty match the
    /// search goes on one character later (module doc, "Known gaps").
    pub fn all(&self, hay: &Hay) -> Result<Vec<Groups>, RxErr> {
        self.all_by(hay, self.deadline)
    }

    /// [`Rx::all`] with a deadline of this call's own.
    pub fn all_by(&self, hay: &Hay, deadline: Option<Instant>) -> Result<Vec<Groups>, RxErr> {
        let mut out = Vec::new();
        let len = hay.s.b.len();
        let mut pos = 0;
        let work = Work::of(len);
        while pos <= len {
            past(deadline)?;
            let Some(g) = self.captures_with(hay, pos, deadline, &work)? else {
                break;
            };
            let (s, e) = g[0].unwrap_or((pos, pos));
            out.push(g);
            if s < e {
                pos = e;
            } else if e >= len {
                break;
            } else {
                pos = hay.next_char(e);
            }
        }
        Ok(out)
    }
}

/// [`RxErr::Limit`] once the deadline has passed.
fn past(deadline: Option<Instant>) -> Result<(), RxErr> {
    match deadline {
        Some(d) if Instant::now() >= d => Err(RxErr::Limit("the deadline passed".into())),
        _ => Ok(()),
    }
}

fn lin_captures(re: &regex::bytes::Regex, buf: &[u8], pos: usize, groups: usize) -> Option<Groups> {
    re.captures_at(buf, pos).map(|c| {
        (0..=groups)
            .map(|i| c.get(i).map(|m| (m.start(), m.end())))
            .collect()
    })
}

impl Engine {
    fn kind(&self) -> &'static str {
        match self {
            Engine::Lin(_) => "regex",
            Engine::Plain(_) => "plain",
            Engine::Fancy { pre: Some(_), .. } => "fancy+prefilter",
            Engine::Fancy { pre: None, .. } => "fancy",
        }
    }

    /// On a prepared copy (UTF-8).
    fn captures_at(
        &self,
        text: &str,
        pos: usize,
        groups: usize,
        deadline: Option<Instant>,
        work: &Work,
    ) -> Result<Option<Groups>, RxErr> {
        let buf = text.as_bytes();
        let (re, pre, slow) = match self {
            Engine::Lin(re) | Engine::Plain(re) => {
                return Ok(lin_captures(re, buf, pos, groups));
            }
            Engine::Fancy { re, pre, slow } => (re, pre, slow),
        };
        // None: past its limit
        let run = |p: usize, anchored: bool| -> Result<Option<Option<Groups>>, RxErr> {
            past(deadline)?;
            let r = attempt(re, text, p, anchored, groups);
            if slow.is_some() && past_limit(&r) {
                return Ok(None);
            }
            r.map(Some).map_err(|e| RxErr::Limit(format!("regex: {e}")))
        };
        // it searches from `p` on, so its answer is that of all the rest, "none" too
        let rest = |p: usize, pre: Option<&regex::bytes::Regex>| match slow {
            Some(slow) => slow.captures_at(text, p, pre, deadline, work),
            None => Err(RxErr::Limit("the match goes back too often".into())),
        };
        let Some(pre) = pre else {
            return match run(pos, false)? {
                Some(hit) => Ok(hit),
                None => rest(pos, None),
            };
        };
        let mut p = pos;
        let mut starts = 0;
        while p <= buf.len() {
            starts += 1;
            if slow.is_some() && starts > STARTS {
                return rest(p, Some(pre));
            }
            let cs = match work.next(pre, buf, p) {
                Ok(None) => return Ok(None),
                Ok(Some(start)) => start,
                Err(()) if slow.is_some() => return rest(p, None),
                // a limit of the caller's own, and a deadline: each place is tried
                Err(()) => p,
            };
            match run(cs, true)? {
                Some(None) => {}
                Some(hit) => return Ok(hit),
                None => return rest(cs, Some(pre)),
            }
            if cs >= buf.len() {
                return Ok(None);
            }
            p = cs + 1;
            while p < buf.len() && !text.is_char_boundary(p) {
                p += 1;
            }
        }
        Ok(None)
    }
}

/// The linear engine; `uni`: with Unicode on.
fn lin(src: &str, uni: bool) -> Result<regex::bytes::Regex, regex::Error> {
    regex::bytes::RegexBuilder::new(src)
        .unicode(uni)
        .size_limit(1 << 27)
        .dfa_size_limit(1 << 25)
        .build()
}

/// Whether the shipped spec holds this pattern, held as it is read from there: ASCII as bytes, any
/// other text as characters.
fn shipped(src: &PStr) -> bool {
    let id = crate::sha::hex256(&neutral(&src.b));
    src.utf8 != src.b.is_ascii() && shipped::SHA256.contains(&id.as_str())
}

/// A marker's pattern with the plugin's name in it (after U+27EA, or that and a slash) as `plugin`,
/// whatever the build calls it: a run of small letters, digits and `-`, which mean themselves.
fn neutral(b: &[u8]) -> Vec<u8> {
    const OPEN: &[u8] = "\u{27ea}".as_bytes();
    let Some(at) = b.windows(OPEN.len()).position(|w| w == OPEN) else {
        return b.to_vec();
    };
    let from = at + OPEN.len();
    let from = from + usize::from(b.get(from) == Some(&b'/'));
    let name = |c: &&u8| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'-');
    let n = b[from..].iter().take_while(name).count();
    // a name that a quantifier follows is no name
    if n == 0 || b.get(from + n) != Some(&b' ') {
        return b.to_vec();
    }
    [&b[..from], b"plugin", &b[from + n..]].concat()
}

/// `uni`: the engines read the prepared copy (UTF-8), else the string's own bytes.
fn build(t: &Tr, uni: bool, limit: usize) -> Result<Engine, RxErr> {
    // the translation took it, so as far as this layer can tell Perl does too
    let cerr = |e: String| RxErr::Unsupported(format!("regex: {e}"));
    if !t.hard {
        let re = lin(&t.exact, uni).map_err(|e| cerr(e.to_string()))?;
        return Ok(Engine::Lin(re));
    }
    let re = fancy(&t.exact, if limit == usize::MAX { QUICK } else { limit });
    let re = re.map_err(|e| cerr(e.to_string()))?;
    let pre = t.pre.as_deref().and_then(|p| lin(p, uni).ok());
    let slow = (limit == usize::MAX).then(|| {
        Box::new(Slow {
            exact: t.exact.clone(),
            groups: t.groups,
            memo: OnceLock::new(),
            tiers: Default::default(),
        })
    });
    Ok(Engine::Fancy { re, pre, slow })
}

// ---- strings

/// A string to match: a Perl string, and its prepared copy for Unicode rules (made once, on
/// first use).
pub struct Hay<'a> {
    s: &'a PStr,
    prep: OnceLock<Prep>,
}

struct Prep {
    buf: String,
    /// (prepared offset, original offset) after each character whose length changed; empty:
    /// the offsets are the same.
    bps: Vec<(usize, usize)>,
    /// A character of [`MULTI`] is in it.
    multi: bool,
    /// One of [`SEVERAL`] is.
    several: bool,
}

impl Prep {
    fn p2o(&self, p: usize) -> usize {
        let k = self.bps.partition_point(|&(pp, _)| pp <= p);
        if k == 0 {
            return p;
        }
        let (pp, oo) = self.bps[k - 1];
        oo + (p - pp)
    }

    fn o2p(&self, o: usize) -> usize {
        let k = self.bps.partition_point(|&(_, oo)| oo <= o);
        if k == 0 {
            return o;
        }
        let (pp, oo) = self.bps[k - 1];
        pp + (o - oo)
    }
}

impl<'a> Hay<'a> {
    pub fn new(s: &'a PStr) -> Hay<'a> {
        Hay {
            s,
            prep: OnceLock::new(),
        }
    }

    /// The bytes of the string's buffer.
    pub fn size(&self) -> usize {
        self.s.b.len()
    }

    fn prep(&self) -> &Prep {
        self.prep.get_or_init(|| {
            let mut p = prepare(self.s);
            if !p.buf.is_ascii() {
                let any = |f: &dyn Fn(u64) -> bool| p.buf.chars().any(|c| f(u64::from(c as u32)));
                (p.multi, p.several) = (any(&|c| multi(c).is_some()), any(&folds_to_several));
            }
            p
        })
    }

    /// The byte offset of the character after the one at `o`.
    fn next_char(&self, o: usize) -> usize {
        if !self.s.utf8 {
            return o + 1;
        }
        match lax_char(&self.s.b, o) {
            Some((_, n)) => o + n,
            None => o + 1,
        }
    }
}

/// What a pattern or string character is matched as under Unicode rules. Each character of
/// [`RUST_ONLY_WORD`] and each surrogate has a stand-in of its own, in order, from
/// [`SLOT_BASE`] (Plane 16, private use: no case, and in no class as [`uni_range`] emits the
/// tables); the real characters of Plane 16 are [`PLANE16_STAND_IN`] or
/// [`PLANE16_NONCHAR_STAND_IN`], code points past U+10FFFF all [`OVER_STAND_IN`].
fn stand_in(cp: u64) -> char {
    let slot = |k: u32| char::from_u32(SLOT_BASE + k).unwrap_or(OVER_STAND_IN);
    if cp > 0x10FFFF {
        return OVER_STAND_IN;
    }
    let c32 = cp as u32;
    if (0xD800..=0xDFFF).contains(&c32) {
        return slot(rust_only_count() + (c32 - 0xD800));
    }
    if c32 >= SLOT_BASE {
        return if c32 >= 0x10FFFE {
            PLANE16_NONCHAR_STAND_IN
        } else {
            PLANE16_STAND_IN
        };
    }
    if let Some(k) = rust_only_index(c32) {
        return slot(k);
    }
    if in_table(PERL_ONLY_WORD, c32) {
        return WORD_STAND_IN;
    }
    char::from_u32(c32).unwrap_or(OVER_STAND_IN)
}

/// The first stand-in slot: [`RUST_ONLY_WORD`]'s characters, then the 2048 surrogates.
const SLOT_BASE: u32 = 0x10_0000;
/// Every real character of Plane 16's private use area (U+100000 to U+10FFFD).
const PLANE16_STAND_IN: char = '\u{10FFFC}';
/// U+10FFFE and U+10FFFF (noncharacters: in no Perl class, where the private use area is in
/// `[:graph:]`).
const PLANE16_NONCHAR_STAND_IN: char = '\u{10FFFB}';
/// Every code point past U+10FFFF (and a byte Perl's lax UTF-8 does not take).
const OVER_STAND_IN: char = '\u{10FFFD}';
/// Stand-in for a character Perl's `\w` takes and the engines' does not (none in the pinned
/// tables today; a unit test keeps it so).
const WORD_STAND_IN: char = '\u{4E00}';

/// The number of characters in [`RUST_ONLY_WORD`] before each of its ranges, and in all.
fn rust_only_starts() -> &'static (Vec<u32>, u32) {
    static S: OnceLock<(Vec<u32>, u32)> = OnceLock::new();
    S.get_or_init(|| {
        let mut starts = Vec::with_capacity(RUST_ONLY_WORD.len());
        let mut n = 0;
        for &(a, b) in RUST_ONLY_WORD {
            starts.push(n);
            n += b - a + 1;
        }
        (starts, n)
    })
}

fn rust_only_count() -> u32 {
    rust_only_starts().1
}

/// The index of a [`RUST_ONLY_WORD`] character among them all.
fn rust_only_index(cp: u32) -> Option<u32> {
    let k = RUST_ONLY_WORD.partition_point(|&(_, hi)| hi < cp);
    let &(lo, _) = RUST_ONLY_WORD.get(k).filter(|r| r.0 <= cp)?;
    Some(rust_only_starts().0[k] + (cp - lo))
}

fn prepare(s: &PStr) -> Prep {
    let b = &s.b;
    if s.utf8 {
        if let Ok(t) = std::str::from_utf8(b)
            && t.chars().all(|c| c.is_ascii() || stand_in(c as u64) == c)
        {
            return Prep {
                buf: t.to_string(),
                bps: Vec::new(),
                multi: false,
                several: false,
            };
        }
        let mut buf = String::with_capacity(b.len() + 8);
        let mut bps = Vec::new();
        let mut o = 0;
        while o < b.len() {
            let (cp, n) = lax_char(b, o).unwrap_or((u64::from(b[o]) | 0x1_0000_0000, 1));
            let c = stand_in(cp);
            buf.push(c);
            o += n;
            if c.len_utf8() != n {
                bps.push((buf.len(), o));
            }
        }
        return Prep {
            buf,
            bps,
            multi: false,
            several: false,
        };
    }
    if b.is_ascii() {
        return Prep {
            buf: String::from_utf8_lossy(b).into_owned(),
            bps: Vec::new(),
            multi: false,
            several: false,
        };
    }
    let mut buf = String::with_capacity(b.len() * 2);
    let mut bps = Vec::new();
    for (o, &x) in b.iter().enumerate() {
        let c = stand_in(u64::from(x));
        buf.push(c);
        if c.len_utf8() != 1 {
            bps.push((buf.len(), o + 1));
        }
    }
    Prep {
        buf,
        bps,
        multi: false,
        several: false,
    }
}

/// One character of Perl's lax UTF-8 at `o` (what `utf8::decode` takes, perl 5.34: surrogates,
/// code points past U+10FFFF and Perl's extended forms of 5 to 13 bytes up to 2^63 - 1; no
/// overlong form): (code point, length), or None.
fn lax_char(b: &[u8], o: usize) -> Option<(u64, usize)> {
    let x = *b.get(o)?;
    let (n, init, min): (usize, u64, u64) = match x {
        0x00..=0x7F => return Some((u64::from(x), 1)),
        0xC0..=0xDF => (2, u64::from(x & 0x1F), 0x80),
        0xE0..=0xEF => (3, u64::from(x & 0x0F), 0x800),
        0xF0..=0xF7 => (4, u64::from(x & 0x07), 0x1_0000),
        0xF8..=0xFB => (5, u64::from(x & 0x03), 0x20_0000),
        0xFC..=0xFD => (6, u64::from(x & 0x01), 0x400_0000),
        0xFE => (7, 0, 0x8000_0000),
        0xFF => (13, 0, 0x10_0000_0000),
        _ => return None,
    };
    let tail = b.get(o + 1..o + n)?;
    let mut cp: u128 = u128::from(init);
    for &t in tail {
        if t & 0xC0 != 0x80 {
            return None;
        }
        cp = (cp << 6) | u128::from(t & 0x3F);
    }
    if cp < u128::from(min) || cp > i64::MAX as u128 {
        return None;
    }
    Some((cp as u64, n))
}

/// Perl's `utf8::decode` would take these bytes (util::text decodes only then).
pub fn lax_utf8(b: &[u8]) -> bool {
    let mut o = 0;
    while o < b.len() {
        match lax_char(b, o) {
            Some((_, n)) => o += n,
            None => return false,
        }
    }
    true
}

/// util::text: a byte string with a byte >= 80 that `utf8::decode` takes becomes a character
/// string; anything else is returned as it is.
pub fn text(s: &PStr) -> PStr {
    if s.utf8 || s.b.is_ascii() || !lax_utf8(&s.b) {
        return s.clone();
    }
    PStr {
        b: s.b.clone(),
        utf8: true,
    }
}

/// The characters of a pattern string (a byte string: one per byte).
fn pattern_cps(src: &PStr) -> Vec<u64> {
    if !src.utf8 {
        return src.b.iter().map(|&x| u64::from(x)).collect();
    }
    let mut out = Vec::with_capacity(src.b.len());
    let mut o = 0;
    while o < src.b.len() {
        let (cp, n) = lax_char(&src.b, o).unwrap_or((u64::from(src.b[o]), 1));
        out.push(cp);
        o += n;
    }
    out
}

fn in_table(t: &[(u32, u32)], cp: u32) -> bool {
    let k = t.partition_point(|&(_, hi)| hi < cp);
    k < t.len() && t[k].0 <= cp
}

// ---- translation

struct Tr {
    exact: String,
    /// The prefilter (a superset, for `regex`), when one could be made.
    pre: Option<String>,
    hard: bool,
    force_uni: bool,
    /// Something stands under `/i`, and a character of [`SEVERAL`] does.
    any_i: bool,
    several: bool,
    groups: usize,
    /// A literal above FF ([`qr_text`]'s `u`).
    wide: bool,
    /// An `/x` comment runs to the end of the pattern ([`qr_text`]'s newline).
    run_on: bool,
}

fn cerr<T>(m: impl Into<String>) -> Result<T, RxErr> {
    Err(RxErr::Compile(m.into()))
}

fn unsupported<T>(m: impl Into<String>) -> Result<T, RxErr> {
    Err(RxErr::Unsupported(m.into()))
}

/// `"$re"` of a compiled pattern: its modifiers, with `u` when it is held as characters or a
/// literal above FF makes it so, and a newline after a comment that runs to its end.
fn qr_text(src: &PStr, flags: Flags, wide: bool, run_on: bool) -> PStr {
    let chars = (src.utf8 && !src.b.is_empty()) || wide;
    let mut b = b"(?^".to_vec();
    for (on, c) in [
        (chars, b'u'),
        (flags.m, b'm'),
        (flags.s, b's'),
        (flags.i, b'i'),
        (flags.x, b'x'),
    ] {
        if on {
            b.push(c);
        }
    }
    b.push(b':');
    if chars {
        b.extend_from_slice(&src.upgraded().b);
    } else {
        b.extend_from_slice(&src.b);
    }
    if run_on {
        b.push(b'\n');
    }
    b.push(b')');
    PStr { b, utf8: chars }
}

struct P<'a> {
    c: &'a [u64],
    i: usize,
    uni: bool,
    /// ASCII rules on the backtracking engine: `\b` as lookarounds (its own `\b` is Unicode).
    look_b: bool,
    groups: usize,
    total: usize,
    names: Vec<(String, usize)>,
    /// Each group's prefilter text, and whether it is context-free (no assertion, no change of
    /// `/i` inside it): a backreference's prefilter piece is built from it.
    gtext: Vec<Option<(String, bool)>>,
    hard: bool,
    force_uni: bool,
    pre_ok: bool,
    /// The `/i` the engines read at the cursor (the scopes emitted so far): a Perl `(?i)` is
    /// emitted as a scope over the atoms it covers, never as the engines' own `(?i)`.
    amb_i: bool,
    /// Context-dependent pieces emitted so far (assertions, `/i` scopes).
    ctx: usize,
    /// Groups open at the cursor.
    depth: usize,
    wide: bool,
    run_on: bool,
    /// Lookbehinds open at the cursor.
    behind: usize,
    /// What the backreferences may still add to the prefilter ([`MAX_REF_TEXT`]).
    ref_text: usize,
    /// Runs of literals are read with the characters of [`MULTI`]: how many so far.
    folds: Option<usize>,
    /// The pattern is Perl's `/u` ([`Fold::u`]).
    u: bool,
    /// Something was read under `/i`, and a character of [`SEVERAL`].
    any_i: bool,
    several: bool,
    /// Where the word ends that the branch at the cursor starts with, when Perl puts it into one table
    /// with the next branch's ([`P::words`]).
    word: usize,
}

/// The most letters of one run that overlapping folds take: every way to write them is put in the pattern, which
/// grows with the square of it.
const MAX_FOLDS: usize = 64;

/// Every way to write the letters `a` to `b` of a run, by its halves: with a character of [`MULTI`] over the
/// middle, or with none. `takes`: how many letters from a place on a fold stands for there.
fn ways(text: &str, a: usize, b: usize, takes: &impl Fn(&str, usize) -> usize) -> String {
    let char_for = |at: usize, n: usize| {
        let l = MULTI.iter().filter(|(_, to)| takes(to, at) == n);
        l.map(|(c, _)| hexlit(*c as u32, true)).collect::<Vec<_>>()
    };
    let mut l = Vec::new();
    match b - a {
        0 => {}
        1 => {
            l.push(text[a..b].to_string());
            l.extend(char_for(a, 1));
        }
        _ => {
            let m = a.midpoint(b);
            l.push(ways(text, a, m, takes) + &ways(text, m, b, takes));
            for from in a..m {
                for to in m + 1..=b.min(from + 3) {
                    let c = char_for(from, to - from);
                    if !c.is_empty() {
                        let (x, y) = (ways(text, a, from, takes), ways(text, to, b, takes));
                        l.push(format!("{x}(?:{}){y}", c.join("|")));
                    }
                }
            }
        }
    }
    if l.is_empty() {
        String::new()
    } else {
        format!("(?:{})", l.join("|"))
    }
}

/// The deepest group nesting a pattern may have (Perl's own limit is 999; each level costs
/// stack in the translation and the engines' parsers, and the regex crate stops at 250).
pub const MAX_NEST: usize = 250;

/// The most bytes the backreferences of one pattern may add to its prefilter: past it one stands
/// for any text. Each repeats its group's text, which can hold others, so 200 characters of
/// pattern could ask for more than any memory holds.
const MAX_REF_TEXT: usize = 1 << 16;

/// Perl's largest counted repeat (`{n,m}`).
const MAX_REPEAT: u32 = 65534;

/// Perl refuses a lookbehind that can take more characters. Here one quantifier inside it is
/// held to that, so nested bounded ones that pass it together still compile (Perl refuses them).
const MAX_BEHIND: u32 = 255;

/// A quantifier's text can repeat more than `max` times.
fn repeats_past(q: &str, max: u32) -> bool {
    match q {
        "?" => false,
        "*" | "+" => true,
        q => {
            let hi = q.trim_matches(['{', '}']).rsplit(',').next();
            hi.and_then(|h| h.parse::<u32>().ok())
                .is_none_or(|h| h > max)
        }
    }
}

/// One translated piece: the exact form and the prefilter form.
type Piece = (String, String);

/// What `group_head` read.
enum Head {
    /// No body to read: a comment, `(?i)`, `(?P=name)`.
    Whole(Option<Piece>),
    Open(Box<Group>),
}

/// An open group: the flags its body starts with, its translated start (both forms), the
/// engines' `/i` around it, and what its end does.
struct Group {
    inner: Flags,
    start: Piece,
    outer: bool,
    kind: Kind,
}

enum Kind {
    Plain,
    /// `(?i:...)` and the like; `scope`: its `/i` is not the engines' outside.
    Flags {
        scope: bool,
    },
    Capture {
        idx: usize,
        ctx: usize,
    },
    /// A lookaround: `pre_ok` and the groups counted before it.
    Look {
        behind: bool,
        pre_ok: bool,
        before: usize,
    },
}

enum ClassItem {
    Cp(u64),
    Set(String),
}

/// Which rules and syntax a translation is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Rules {
    /// Unicode rules, `\x{..}` literals, on a prepared copy.
    Unicode,
    /// ASCII rules on the string's own bytes (`regex`, Unicode off: `\xHH` literals).
    Ascii,
    /// ASCII rules on the Latin-1 copy (the backtracking engine): `\x{..}` literals, `\b` as
    /// lookarounds over `[0-9A-Za-z_]`, no case folding of the bytes 80-FF.
    AsciiLatin1,
}

fn translate(c: &[u64], flags: Flags, rules: Rules) -> Result<Tr, RxErr> {
    translated(c, flags, rules, None, true).map(|(t, _)| t)
}

/// Under Unicode rules, with the folds to several letters, and how many places have one.
fn translate_folded(c: &[u64], flags: Flags, u: bool) -> Result<(Tr, usize), RxErr> {
    translated(c, flags, Rules::Unicode, Some(0), u)
}

fn translated(
    c: &[u64],
    flags: Flags,
    rules: Rules,
    folds: Option<usize>,
    u: bool,
) -> Result<(Tr, usize), RxErr> {
    let uni = rules == Rules::Unicode;
    let look_b = rules == Rules::AsciiLatin1;
    let (total, names) = count_groups(c);
    let mut p = P {
        c,
        i: 0,
        uni,
        look_b,
        groups: 0,
        total,
        names,
        gtext: vec![None; total + 1],
        hard: false,
        force_uni: false,
        pre_ok: true,
        amb_i: flags.i,
        ctx: 0,
        depth: 0,
        wide: false,
        run_on: false,
        behind: 0,
        ref_text: MAX_REF_TEXT,
        folds,
        u,
        any_i: false,
        several: false,
        word: 0,
    };
    let mut fl = flags;
    let (mut e, mut pr) = p.alt(&mut fl)?;
    if p.i < c.len() {
        return cerr("Unmatched ) in regex");
    }
    if flags.i {
        e = format!("(?i){e}");
        pr = format!("(?i){pr}");
    }
    let t = Tr {
        exact: e,
        pre: if p.pre_ok { Some(pr) } else { None },
        hard: p.hard,
        force_uni: p.force_uni,
        any_i: p.any_i,
        several: p.several,
        groups: p.groups,
        wide: p.wide,
        run_on: p.run_on,
    };
    Ok((t, p.folds.unwrap_or(0)))
}

/// The capture groups of a pattern (for `\10` as a backreference or octal) and their names.
fn count_groups(c: &[u64]) -> (usize, Vec<(String, usize)>) {
    let ch = |k: usize| c.get(k).and_then(|&x| char::from_u32(x as u32));
    let mut n = 0;
    let mut names = Vec::new();
    let mut i = 0;
    let mut in_class = false;
    while i < c.len() {
        match ch(i) {
            Some('\\') => i += 1,
            Some('[') if !in_class => {
                in_class = true;
                if ch(i + 1) == Some('^') {
                    i += 1;
                }
                if ch(i + 1) == Some(']') {
                    i += 1;
                }
            }
            Some('[') if in_class && ch(i + 1) == Some(':') => {
                if let Some(end) = (i + 2..c.len()).find(|&k| ch(k) == Some(']')) {
                    i = end;
                }
            }
            Some(']') if in_class => in_class = false,
            Some('(') if !in_class => {
                if ch(i + 1) != Some('?') {
                    n += 1;
                } else {
                    let (start, close) = match (ch(i + 2), ch(i + 3)) {
                        (Some('<'), Some(x)) if x != '=' && x != '!' => (i + 3, '>'),
                        (Some('P'), Some('<')) => (i + 4, '>'),
                        (Some('\''), _) => (i + 3, '\''),
                        _ => (0, ' '),
                    };
                    if start > 0 {
                        n += 1;
                        let name: String = (start..c.len())
                            .map_while(|k| ch(k).filter(|&x| x != close))
                            .collect();
                        names.push((name, n));
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    (n, names)
}

fn is_word_ascii(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// The digits of `\x{..}` or `\o{..}`: Perl refuses a code point past its range, and reads a
/// character that is no digit with a warning.
fn number(digits: &str, radix: u32) -> Result<u64, RxErr> {
    if digits.is_empty() {
        return cerr("Empty \\o{} in regex");
    }
    if !digits.chars().all(|c| c.is_digit(radix)) {
        return unsupported("a character that is no digit in a \\x{} or \\o{} is not supported");
    }
    u64::from_str_radix(digits, radix)
        .ok()
        .filter(|&cp| cp <= i64::MAX as u64)
        .ok_or_else(|| RxErr::Compile("Use of a code point past the permissible max".into()))
}

impl P<'_> {
    fn peek(&self) -> Option<char> {
        self.at(0)
    }

    fn at(&self, k: usize) -> Option<char> {
        self.c
            .get(self.i + k)
            .map(|&x| char::from_u32(x as u32).unwrap_or('\u{FFFD}'))
    }

    fn eat(&mut self, ch: char) -> bool {
        if self.peek() == Some(ch) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn next_cp(&mut self) -> Option<u64> {
        let x = *self.c.get(self.i)?;
        self.i += 1;
        Some(x)
    }

    fn skip_x(&mut self) {
        loop {
            match self.peek() {
                Some(
                    ' ' | '\t' | '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{200E}'
                    | '\u{200F}' | '\u{2028}' | '\u{2029}',
                ) => self.i += 1,
                Some('#') => loop {
                    match self.next_cp() {
                        Some(0x0A) => break,
                        Some(_) => {}
                        None => {
                            self.run_on = true;
                            return;
                        }
                    }
                },
                _ => return,
            }
        }
    }

    fn alt(&mut self, fl: &mut Flags) -> Result<Piece, RxErr> {
        let mut e = String::new();
        let mut p = String::new();
        let mut words = match self.folds {
            Some(_) => self.words().into_iter(),
            None => Vec::new().into_iter(),
        };
        loop {
            self.word = words.next().unwrap_or(0);
            let (se, sp) = self.seq(fl)?;
            e.push_str(&se);
            p.push_str(&sp);
            if self.eat('|') {
                e.push('|');
                p.push('|');
                continue;
            }
            return Ok((e, p));
        }
    }

    /// One branch. A Perl `(?i)` / `(?-i)` changes `fl` for the rest of the enclosing group
    /// (its later branches too); the atoms read under an `/i` other than the engines' are
    /// emitted inside a `(?i:...)` / `(?-i:...)` scope, so the change ends where Perl's does
    /// (fancy-regex carries a bare `(?i)` past the group into a backreference).
    fn seq(&mut self, fl: &mut Flags) -> Result<Piece, RxErr> {
        let mut e = String::new();
        let mut p = String::new();
        // the atoms since the last change of /i, and that /i
        let mut run: Piece = (String::new(), String::new());
        let mut run_i = fl.i;
        loop {
            if fl.x {
                self.skip_x();
            }
            if matches!(self.peek(), None | Some('|') | Some(')')) {
                break;
            }
            if fl.i != run_i {
                self.flush(&mut e, &mut p, &mut run, run_i);
                run_i = fl.i;
            }
            let outer = self.amb_i;
            self.amb_i = run_i;
            self.any_i |= run_i;
            let from = self.i;
            let fold = if fl.i && self.folds.is_some() {
                self.fold_run(fl.x)
            } else {
                Ok(None)
            };
            let open = matches!(fold, Ok(None)) && self.eat('(');
            let atom = if open {
                self.paren(fl)
            } else {
                let a = match fold {
                    Ok(None) => self.atom(fl),
                    f => f,
                };
                // (what stands in a group is read under its own /i)
                let own = self.c.get(from..self.i).unwrap_or_default();
                self.several |= run_i && own.iter().any(|c| folds_to_several(*c));
                a
            };
            self.amb_i = outer;
            if let Some(piece) = atom? {
                self.repeated(piece, fl.x, &mut run)?;
            }
        }
        self.flush(&mut e, &mut p, &mut run, run_i);
        Ok((e, p))
    }

    /// For each branch of the group at the cursor the end of the word it starts with, or 0: Perl makes one
    /// table of the words of neighbouring branches, and there a word that ends inside a character's fold is
    /// found too (`off` in `o\u{fb03}ce`). A word is the run of letters with a case at the start. One ASCII
    /// letter alone is none (Perl makes a set of it, but for `s` and `k`, which other characters fold to);
    /// an empty branch stands in the table too. In a pattern that is not `/u` no word with `ss` stands there: Perl
    /// leaves open what it means until it sees the string. (Under `/x` a branch that starts with a blank is read
    /// as none.)
    #[inline(never)] // as repeated
    fn words(&self) -> Vec<usize> {
        const EMPTY: usize = usize::MAX;
        let at = |i: usize| self.c.get(i).and_then(|&x| char::from_u32(x as u32));
        let cased = |c: char| {
            c.is_ascii_alphabetic() || !c.is_ascii() && (c.is_lowercase() || c.is_uppercase())
        };
        let starts = |i: &mut usize| {
            let from = *i;
            if matches!(at(from), None | Some('|' | ')')) {
                return EMPTY;
            }
            while at(*i).is_some_and(cased) && !matches!(at(*i + 1), Some('*' | '+' | '?' | '{')) {
                *i += 1;
            }
            let alone = |c: char| c.is_ascii() && !matches!(c, 's' | 'S' | 'k' | 'K');
            let s = |k: usize| matches!(at(k), Some('s' | 'S'));
            if !self.u && (from + 1..*i).any(|k| s(k - 1) && s(k)) {
                return 0;
            }
            match *i - from {
                0 => 0,
                1 if at(from).is_some_and(alone) => 0,
                _ => *i,
            }
        };
        let (mut i, mut depth, mut class) = (self.i, 0, false);
        let mut out = vec![starts(&mut i)];
        while let Some(c) = at(i) {
            i += 1;
            match c {
                '\\' => i += 1,
                ']' if class => class = false,
                _ if class => {}
                '[' => {
                    class = true;
                    i += usize::from(at(i) == Some('^'));
                    i += usize::from(at(i) == Some(']'));
                }
                '(' => depth += 1,
                ')' if depth == 0 => break,
                ')' => depth -= 1,
                '|' if depth == 0 => out.push(starts(&mut i)),
                _ => {}
            }
        }
        let with = |k: usize| out.get(k).is_some_and(|e| *e > 0);
        let own = |(k, e): (usize, &usize)| {
            if with(k + 1) || k > 0 && with(k - 1) {
                *e
            } else {
                0
            }
        };
        out.iter().enumerate().map(own).collect()
    }

    /// The literals at the cursor that a character of [`MULTI`] can stand for under `/i`, or that hold
    /// one: Perl compares a run of literals by its full fold, so each way to read the letters is an
    /// alternative (which one a text takes, the text alone decides). A run ends before a character that
    /// a quantifier follows, and before anything that is no letter.
    #[inline(never)] // as repeated
    fn fold_run(&mut self, x: bool) -> Result<Option<Piece>, RxErr> {
        let start = self.i;
        // the fold of the run, and where each of its characters ends in it
        let (mut text, mut ends) = (String::new(), Vec::new());
        while let Some(&cp) = self.c.get(self.i) {
            let own = multi(cp);
            let letter = match cp {
                // what folds to one ASCII letter: the long s and the Kelvin sign
                0x17F => Some(b's'),
                0x212A => Some(b'k'),
                _ => u8::try_from(cp).ok().filter(u8::is_ascii_alphabetic),
            };
            if own.is_none() && letter.is_none() {
                break;
            }
            self.i += 1;
            let after = self.i;
            if x {
                self.skip_x();
            }
            let again = match self.peek() {
                Some('*' | '+' | '?') => true,
                Some('{') => self.brace_quant()?.is_some(),
                _ => false,
            };
            self.i = after;
            if again && !ends.is_empty() {
                break;
            }
            match own {
                Some(to) => text.push_str(to),
                None => text.extend(letter.map(|c| char::from(c.to_ascii_lowercase()))),
            }
            ends.push(text.len());
            if again {
                break;
            }
        }
        self.i = start;
        let open = start + ends.len() == self.word;
        // the letters from here that the fold takes
        let takes = |to: &str, at: usize| {
            let rest = &text[at..];
            if rest.starts_with(to) {
                to.len()
            } else if open && to.starts_with(rest) {
                rest.len()
            } else {
                0
            }
        };
        let longest = |at: usize| {
            let l = MULTI.iter().map(|(_, to)| takes(to, at));
            l.max().unwrap_or(0)
        };
        // the letters that overlapping folds take, to the end of a character
        let (mut end, mut at) = (longest(0), 0);
        while at < end {
            end = end.max(at + longest(at));
            if let Some(e) = ends.iter().find(|e| **e >= end) {
                end = *e;
            }
            at += 1;
        }
        if end == 0 {
            return Ok(None);
        }
        if end > MAX_FOLDS {
            return unsupported("a run of letters with too many folds is not supported");
        }
        self.i += ends.iter().filter(|e| **e <= end).count();
        self.folds = self.folds.map(|n| n + 1);
        let s = ways(&text, 0, end, &takes);
        Ok(Some((s.clone(), s)))
    }

    /// Adds an atom to the run with the quantifier after it (`x`: white space may come first).
    #[inline(never)] // not in seq's frame, which every open group holds
    fn repeated(&mut self, (ae, ap): Piece, x: bool, run: &mut Piece) -> Result<(), RxErr> {
        if x {
            self.skip_x();
        }
        match self.quant()? {
            None => {
                run.0.push_str(&ae);
                run.1.push_str(&ap);
            }
            Some((q, lazy, possessive)) => {
                let lz = if lazy { "?" } else { "" };
                if possessive {
                    self.hard = true;
                    run.0.push_str(&format!("(?>(?:{ae}){q})"));
                } else {
                    run.0.push_str(&format!("(?:{ae}){q}{lz}"));
                }
                // only where a match can start is asked of it: the shortest one tells
                run.1.push_str(&format!("(?:{ap}){q}?"));
            }
        }
        Ok(())
    }

    /// Appends a run of atoms read under `/i` = `run_i`, in a scope when the engines read
    /// another `/i` here.
    fn flush(&mut self, e: &mut String, p: &mut String, run: &mut Piece, run_i: bool) {
        if run.0.is_empty() && run.1.is_empty() {
            return;
        }
        if run_i == self.amb_i {
            e.push_str(&run.0);
            p.push_str(&run.1);
        } else {
            self.ctx += 1;
            let f = if run_i { "i" } else { "-i" };
            e.push_str(&format!("(?{f}:{})", run.0));
            p.push_str(&format!("(?{f}:{})", run.1));
        }
        run.0.clear();
        run.1.clear();
    }

    /// A quantifier at the cursor: (text, lazy, possessive).
    fn quant(&mut self) -> Result<Option<(String, bool, bool)>, RxErr> {
        let q = match self.peek() {
            Some(c @ ('*' | '+' | '?')) => {
                self.i += 1;
                c.to_string()
            }
            Some('{') => {
                let Some((q, len)) = self.brace_quant()? else {
                    return Ok(None);
                };
                self.i += len;
                q
            }
            _ => return Ok(None),
        };
        let lazy = self.eat('?');
        let possessive = !lazy && self.eat('+');
        if matches!(self.peek(), Some('*' | '+' | '?'))
            || (self.peek() == Some('{') && self.brace_quant()?.is_some())
        {
            return cerr("Nested quantifiers in regex");
        }
        if self.behind > 0 && repeats_past(&q, MAX_BEHIND) {
            return unsupported("Lookbehind longer than 255 not implemented in regex");
        }
        Ok(Some((q, lazy, possessive)))
    }

    /// `{n}`, `{n,}`, `{n,m}`, `{,m}`, blanks allowed inside (perl 5.34): (`{..}`, length).
    fn brace_quant(&self) -> Result<Option<(String, usize)>, RxErr> {
        let mut k = 1;
        let blanks = |k: &mut usize| {
            while matches!(self.at(*k), Some(' ' | '\t')) {
                *k += 1;
            }
        };
        let digits = |k: &mut usize| {
            let s = *k;
            while self.at(*k).is_some_and(|c| c.is_ascii_digit()) {
                *k += 1;
            }
            (s..*k)
                .map(|j| self.at(j).unwrap_or('0'))
                .collect::<String>()
        };
        blanks(&mut k);
        let lo = digits(&mut k);
        blanks(&mut k);
        let mut hi: Option<String> = None;
        if self.at(k) == Some(',') {
            k += 1;
            blanks(&mut k);
            hi = Some(digits(&mut k));
            blanks(&mut k);
        }
        if self.at(k) != Some('}') {
            return Ok(None);
        }
        let parse = |s: &str| match s.parse::<u32>() {
            Ok(n) if n <= MAX_REPEAT => Ok(n),
            _ => Err(RxErr::Compile(format!(
                "Quantifier in {{,}} bigger than {MAX_REPEAT} in regex"
            ))),
        };
        let q = match (&lo[..], hi.as_deref()) {
            ("", None) | ("", Some("")) => return Ok(None),
            (l, None) => format!("{{{}}}", parse(l)?),
            (l, Some("")) => format!("{{{},}}", parse(l)?),
            (l, Some(h)) => {
                let lo = if l.is_empty() { 0 } else { parse(l)? };
                let hi = parse(h)?;
                if lo > hi {
                    // Perl warns and never matches it
                    return unsupported("{n,m} with n > m");
                }
                format!("{{{lo},{hi}}}")
            }
        };
        Ok(Some((q, k + 1)))
    }

    /// `\x{..}` literals (the prepared copy) or `\xHH` (bytes, Unicode off).
    fn brace(&self) -> bool {
        self.uni || self.look_b
    }

    /// A literal outside a class. On the Latin-1 copy a byte 80-FF does not fold under `/i`
    /// (Perl's ASCII rules fold ASCII letters only).
    fn lit(&mut self, cp: u64) -> Piece {
        self.wide |= cp > 0xFF;
        let mut s = self.lit_str(cp);
        if self.look_b && (0x80..=0xFF).contains(&cp) {
            self.ctx += 1;
            s = format!("(?-i:{s})");
        }
        (s.clone(), s)
    }

    fn lit_str(&mut self, cp: u64) -> String {
        if cp > 0xFF {
            self.force_uni = true;
        }
        let c = if self.uni {
            stand_in(cp)
        } else {
            char::from_u32(cp as u32).unwrap_or('\u{FFFD}')
        };
        if is_word_ascii(c) {
            c.to_string()
        } else {
            hexlit(c as u32, self.brace())
        }
    }

    /// An atom that opens no group.
    #[inline(never)] // as repeated
    fn atom(&mut self, fl: &mut Flags) -> Result<Option<Piece>, RxErr> {
        let Some(cp) = self.next_cp() else {
            return Ok(None);
        };
        let c = char::from_u32(cp as u32).unwrap_or('\u{FFFD}');
        let piece = match c {
            '[' => self.class()?,
            '.' => {
                let s = if fl.s { "(?s:.)" } else { "[^\\n]" };
                (s.to_string(), s.to_string())
            }
            '^' if fl.m => {
                self.hard = true;
                self.ctx += 1;
                (r"(?:\A|(?<=\n)(?!\z))".into(), "(?m:^)".into())
            }
            '^' => {
                self.ctx += 1;
                (r"\A".into(), r"\A".into())
            }
            '$' if fl.m => {
                self.ctx += 1;
                ("(?m:$)".into(), "(?m:$)".into())
            }
            '$' => {
                self.hard = true;
                self.ctx += 1;
                (r"(?=\n?\z)".into(), "(?m:$)".into())
            }
            '\\' => return self.escape().map(Some),
            '*' | '+' | '?' => return cerr("Quantifier follows nothing in regex"),
            _ => self.lit(cp),
        };
        Ok(Some(piece))
    }

    /// A group, after its `(`. A level of nesting is one frame each of this, `alt` and `seq`, so
    /// what they do besides is in functions of their own, never inlined: [`MAX_NEST`] levels must
    /// fit a thread's 2 MiB stack in a debug build too.
    fn paren(&mut self, fl: &mut Flags) -> Result<Option<Piece>, RxErr> {
        self.depth += 1;
        let mut g = match self.group_head(fl)? {
            Head::Whole(piece) => {
                self.depth -= 1;
                return Ok(piece);
            }
            Head::Open(g) => g,
        };
        let body = self.alt(&mut g.inner);
        self.depth -= 1;
        self.group_tail(&g, body)
    }

    /// The group's start read and its state set up; what is no group with a body, whole.
    #[inline(never)]
    fn group_head(&mut self, fl: &mut Flags) -> Result<Head, RxErr> {
        // a limit of our own: the translation and the engines' parsers recurse per level
        if self.depth > MAX_NEST {
            return unsupported(format!(
                "Too many nested groups in regex (more than {MAX_NEST})"
            ));
        }
        if self.peek() == Some('*')
            && self
                .at(1)
                .is_some_and(|x| x == ':' || x.is_ascii_alphabetic())
        {
            return unsupported("(*VERB) is not supported");
        }
        if !self.eat('?') {
            return Ok(self.capture(fl));
        }
        let Some(c) = self.peek() else {
            return cerr("Sequence (? incomplete");
        };
        match c {
            '#' => {
                while let Some(x) = self.peek() {
                    self.i += 1;
                    if x == ')' {
                        return Ok(Head::Whole(None));
                    }
                }
                cerr("Sequence (?#... not terminated")
            }
            ':' => {
                self.i += 1;
                Ok(self.open(*fl, "(?:", "(?:", Kind::Plain))
            }
            '=' | '!' => {
                self.i += 1;
                Ok(self.look(fl, &format!("(?{c}"), false))
            }
            '<' if matches!(self.at(1), Some('=' | '!')) => {
                let k = self.at(1).unwrap_or('=');
                self.i += 2;
                self.behind += 1;
                Ok(self.look(fl, &format!("(?<{k}"), true))
            }
            '<' | '\'' => {
                self.i += 1;
                self.named(fl, if c == '<' { '>' } else { '\'' })
            }
            'P' if self.at(1) == Some('<') => {
                self.i += 2;
                self.named(fl, '>')
            }
            'P' if self.at(1) == Some('=') => {
                self.i += 2;
                let name = self.name_until(')')?;
                self.backref_name(&name).map(Head::Whole)
            }
            '>' => {
                self.i += 1;
                self.hard = true;
                Ok(self.open(*fl, "(?>", "(?:", Kind::Plain))
            }
            '^' | '-' | 'i' | 'm' | 's' | 'x' | 'a' | 'u' | 'l' | 'd' | 'n' | 'p' => {
                let mut nf = *fl;
                let mut on = true;
                let mut xs = 0;
                let caret = self.eat('^');
                if caret {
                    nf = Flags::default();
                }
                loop {
                    let Some(x) = self.peek() else {
                        return cerr("Sequence (?... not terminated");
                    };
                    self.i += 1;
                    match x {
                        // `-` may come once, and not after `^`
                        '-' if caret || !on => {
                            return cerr("Sequence (?...-...) not recognized");
                        }
                        '-' => on = false,
                        'i' => nf.i = on,
                        'm' => nf.m = on,
                        's' => nf.s = on,
                        'x' if xs > 0 => return unsupported("modifier xx is not supported"),
                        'x' => {
                            nf.x = on;
                            xs += 1;
                        }
                        ':' | ')' => {
                            if x == ')' {
                                // the rest of the enclosing group (seq emits the scope)
                                *fl = nf;
                                return Ok(Head::Whole(None));
                            }
                            let (start, scope) = match (nf.i == self.amb_i, nf.i) {
                                (true, _) => ("(?:", false),
                                (_, true) => ("(?i:", true),
                                (_, false) => ("(?-i:", true),
                            };
                            let g = self.open(nf, start, start, Kind::Flags { scope });
                            self.amb_i = nf.i;
                            return Ok(g);
                        }
                        'a' | 'u' | 'l' | 'd' if !on => {
                            return cerr(format!("modifier {x} may not appear after the -"));
                        }
                        'a' | 'u' | 'l' | 'd' | 'n' | 'p' => {
                            return unsupported(format!("modifier {x} is not supported"));
                        }
                        '0'..='9' if !on => return unsupported("recursion is not supported"),
                        _ => return cerr(format!("Sequence (?{x}...) not recognized")),
                    }
                }
            }
            '|' | 'R' | '0'..='9' | '+' | '&' | '(' | '[' => {
                unsupported(format!("(?{c}...) is not supported"))
            }
            'P' if self.at(1) == Some('>') => unsupported("(?P>name) is not supported"),
            _ => cerr(format!("Sequence (?{c}...) not recognized")),
        }
    }

    fn open(&self, inner: Flags, exact: &str, pre: &str, kind: Kind) -> Head {
        Head::Open(Box::new(Group {
            inner,
            start: (exact.to_string(), pre.to_string()),
            outer: self.amb_i,
            kind,
        }))
    }

    fn look(&mut self, fl: &Flags, start: &str, behind: bool) -> Head {
        self.hard = true;
        let kind = Kind::Look {
            behind,
            pre_ok: self.pre_ok,
            before: self.groups,
        };
        self.open(*fl, start, "", kind)
    }

    /// The group's `)` after its body, and the whole piece.
    #[inline(never)]
    fn group_tail(
        &mut self,
        g: &Group,
        body: Result<Piece, RxErr>,
    ) -> Result<Option<Piece>, RxErr> {
        self.amb_i = g.outer;
        if let Kind::Look { behind: true, .. } = g.kind {
            self.behind -= 1;
        }
        let (e, p) = body?;
        if let Kind::Look { pre_ok, before, .. } = g.kind {
            self.pre_ok = pre_ok;
            // a group inside a lookaround consumes nothing of the match: no prefilter text for it
            for k in before + 1..=self.groups.min(self.gtext.len() - 1) {
                self.gtext[k] = None;
            }
        }
        if !self.eat(')') {
            return cerr("Unmatched ( in regex");
        }
        let (exact, pre) = &g.start;
        let pre = match g.kind {
            Kind::Look { .. } => "(?:)".to_string(),
            Kind::Capture { idx, ctx } => {
                if idx < self.gtext.len() {
                    self.gtext[idx] = Some((p.clone(), self.ctx == ctx));
                }
                format!("{pre}{p})")
            }
            Kind::Flags { scope } => {
                self.ctx += usize::from(scope);
                format!("{pre}{p})")
            }
            Kind::Plain => format!("{pre}{p})"),
        };
        Ok(Some((format!("{exact}{e})"), pre)))
    }

    fn name_until(&mut self, end: char) -> Result<String, RxErr> {
        let mut name = String::new();
        loop {
            match self.peek() {
                None => return cerr("Sequence (?<... not terminated"),
                Some(x) if x == end => {
                    self.i += 1;
                    return Ok(name);
                }
                Some(x) => {
                    name.push(x);
                    self.i += 1;
                }
            }
        }
    }

    fn named(&mut self, fl: &Flags, end: char) -> Result<Head, RxErr> {
        let name = self.name_until(end)?;
        if name.is_empty()
            || name.starts_with(|c: char| c.is_ascii_digit())
            || !name.chars().all(|c| is_word_ascii(c) || !c.is_ascii())
        {
            return cerr("Group name must start with a non-digit word character");
        }
        if !name.is_ascii() {
            return unsupported("a group name beyond ASCII is not supported");
        }
        Ok(self.capture(fl))
    }

    /// A capture group (after `(`, `(?<name>`, ...).
    fn capture(&mut self, fl: &Flags) -> Head {
        self.groups += 1;
        let kind = Kind::Capture {
            idx: self.groups,
            ctx: self.ctx,
        };
        self.open(*fl, "(", "(", kind)
    }

    /// The prefilter piece must match every text the backreference can (the prefilter is a
    /// superset): the group's own text, case-insensitive (the group, or the reference, may be
    /// under `/i`), when that text holds no assertion and no `/i` scope (those depend on where
    /// the group stood) and the pattern's backreferences have not passed [`MAX_REF_TEXT`]; else any
    /// text.
    fn backref(&mut self, n: usize) -> Result<Option<Piece>, RxErr> {
        if n == 0 || n > self.total {
            return cerr("Reference to nonexistent group in regex");
        }
        self.hard = true;
        let pre = match self.gtext.get(n).and_then(Option::as_ref) {
            Some((g, true)) if g.len() <= self.ref_text => {
                self.ref_text -= g.len();
                format!("(?i:(?:{g}))")
            }
            Some(_) => "(?s:.*?)".to_string(),
            None => {
                self.pre_ok = false;
                String::new()
            }
        };
        Ok(Some((format!("\\{n}"), pre)))
    }

    fn backref_name(&mut self, name: &str) -> Result<Option<Piece>, RxErr> {
        match self.names.iter().find(|(n, _)| n == name) {
            Some(&(_, idx)) => self.backref(idx),
            None => cerr("Reference to nonexistent named group in regex"),
        }
    }

    fn hex_digits(&mut self, max: usize) -> u64 {
        let mut v: u64 = 0;
        let mut n = 0;
        while n < max {
            match self.peek().and_then(|c| c.to_digit(16)) {
                Some(d) => {
                    v = v.saturating_mul(16).saturating_add(u64::from(d));
                    self.i += 1;
                    n += 1;
                }
                None => break,
            }
        }
        v
    }

    fn braced(&mut self) -> Result<String, RxErr> {
        if !self.eat('{') {
            return cerr("Missing braces in regex");
        }
        let s = self.name_until('}')?;
        Ok(s.trim().to_string())
    }

    /// A code point escape at the cursor (after the backslash and its letter), shared by
    /// atoms and classes.
    fn cp_escape(&mut self, c: char) -> Result<Option<u64>, RxErr> {
        Ok(Some(match c {
            't' => 9,
            'n' => 10,
            'r' => 13,
            'f' => 12,
            'e' => 27,
            'a' => 7,
            'x' => {
                if self.peek() == Some('{') {
                    let h = self.braced()?;
                    let h: String = h.chars().filter(|&c| c != '_').collect();
                    if h.is_empty() { 0 } else { number(&h, 16)? }
                } else {
                    self.hex_digits(2)
                }
            }
            'o' => {
                let o = self.braced()?;
                number(&o, 8)?
            }
            'c' => {
                let x = self.peek().filter(|x| matches!(x, ' '..='~') && *x != '{');
                let Some(x) = x else {
                    return cerr("Character following \"\\c\" must be printable ASCII");
                };
                self.i += 1;
                u64::from(x.to_ascii_uppercase() as u32 ^ 64)
            }
            'N' if self.peek() == Some('{') => {
                let n = self.braced()?;
                if n.is_empty() {
                    return cerr("Unknown charname '' in regex");
                }
                let Some(h) = n.strip_prefix("U+") else {
                    return unsupported("\\N{NAME} is not supported");
                };
                // several characters (`U+45.4E`), or `_` between digits: Perl takes both
                if h.contains(['.', '_']) {
                    return unsupported("\\N{U+...} of this form is not supported");
                }
                self.force_uni = true;
                u64::from_str_radix(h, 16).map_err(|_| {
                    RxErr::Compile("Invalid hexadecimal number in \\N{U+...}".into())
                })?
            }
            _ => return Ok(None),
        }))
    }

    fn octal_from(&mut self, first: char, max: usize) -> u64 {
        let mut v = u64::from(first.to_digit(8).unwrap_or(0));
        let mut n = 1;
        while n < max {
            match self.peek().and_then(|c| c.to_digit(8)) {
                Some(d) => {
                    v = v * 8 + u64::from(d);
                    self.i += 1;
                    n += 1;
                }
                None => break,
            }
        }
        v
    }

    fn escape(&mut self) -> Result<Piece, RxErr> {
        let Some(cp) = self.next_cp() else {
            return cerr("Trailing \\ in regex");
        };
        let c = char::from_u32(cp as u32).unwrap_or('\u{FFFD}');
        let s = |x: &str| -> Result<Piece, RxErr> { Ok((x.to_string(), x.to_string())) };
        if matches!(c, 'A' | 'z' | 'Z' | 'b' | 'B') {
            self.ctx += 1;
        }
        match c {
            'A' => s(r"\A"),
            'z' => s(r"\z"),
            'Z' => {
                self.hard = true;
                Ok((r"(?=\n?\z)".into(), "(?m:$)".into()))
            }
            'b' | 'B' if self.peek() == Some('{') => match self.braced()?.as_str() {
                "gcb" | "g" | "lb" | "sb" | "wb" => unsupported("\\b{...} is not supported"),
                x => cerr(format!("'{x}' is an unknown bound type")),
            },
            'b' | 'B' => {
                // on the Latin-1 copy the prefilter's `\b` is the bytes' (ASCII) one
                let pre = if self.look_b {
                    format!("(?-u:\\{c})")
                } else {
                    format!("\\{c}")
                };
                let exact = if self.look_b {
                    let w = "[0-9A-Za-z_]";
                    if c == 'b' {
                        format!("(?:(?<={w})(?!{w})|(?<!{w})(?={w}))")
                    } else {
                        format!("(?:(?<={w})(?={w})|(?<!{w})(?!{w}))")
                    }
                } else {
                    pre.clone()
                };
                Ok((exact, pre))
            }
            'd' | 'w' | 's' | 'D' | 'W' | 'S' | 'h' | 'H' | 'v' | 'V' => {
                let x = self.class_escape(c);
                s(&x)
            }
            'R' => {
                let v = self.class_escape('v');
                s(&format!("(?:\\x{{D}}\\x{{A}}|{v})"))
            }
            'N' if self.peek() != Some('{') => s("[^\\n]"),
            'p' | 'P' => {
                let x = self.property(c)?;
                s(&x)
            }
            'G' | 'K' | 'X' => unsupported(format!("\\{c} is not supported")),
            'C' => cerr("\\C no longer supported"),
            '0' => {
                let v = self.octal_from('0', 3);
                Ok(self.lit(v))
            }
            '1'..='9' => {
                let start = self.i - 1;
                let mut n = c.to_digit(10).unwrap_or(0) as usize;
                while let Some(d) = self.peek().and_then(|x| x.to_digit(10)) {
                    n = n.saturating_mul(10).saturating_add(d as usize);
                    self.i += 1;
                }
                if n < 10 || n <= self.total {
                    return self.backref(n).map(|o| o.unwrap_or_default());
                }
                self.i = start + 1;
                if c > '7' {
                    return cerr("Reference to nonexistent group in regex");
                }
                let v = self.octal_from(c, 3);
                Ok(self.lit(v))
            }
            'g' => {
                let r = if self.peek() == Some('{') {
                    self.braced()?
                } else {
                    let mut t = String::new();
                    if self.eat('-') {
                        t.push('-');
                    }
                    while let Some(d) = self.peek().filter(char::is_ascii_digit) {
                        t.push(d);
                        self.i += 1;
                    }
                    t
                };
                if let Some(rel) = r.strip_prefix('-') {
                    let k: usize = rel
                        .parse()
                        .map_err(|_| RxErr::Compile("Unterminated \\g... pattern".into()))?;
                    if k == 0 || k > self.groups {
                        return cerr("Reference to nonexistent or unclosed group");
                    }
                    let n = self.groups + 1 - k;
                    return self.backref(n).map(|o| o.unwrap_or_default());
                }
                if let Ok(n) = r.parse::<usize>() {
                    return self.backref(n).map(|o| o.unwrap_or_default());
                }
                self.backref_name(&r).map(|o| o.unwrap_or_default())
            }
            'k' => {
                let end = match self.peek() {
                    Some('<') => '>',
                    Some('\'') => '\'',
                    Some('{') => '}',
                    _ => return cerr("Sequence \\k... not terminated"),
                };
                self.i += 1;
                let name = self.name_until(end)?;
                self.backref_name(name.trim())
                    .map(|o| o.unwrap_or_default())
            }
            _ => {
                if let Some(v) = self.cp_escape(c)? {
                    return Ok(self.lit(v));
                }
                // an unknown escaped letter is the letter; any other escaped character itself
                Ok(self.lit(cp))
            }
        }
    }

    fn property(&mut self, c: char) -> Result<String, RxErr> {
        self.force_uni = true;
        let body = if self.peek() == Some('{') {
            self.braced()?
        } else {
            match self.peek() {
                Some(x) if x.is_ascii_alphabetic() => {
                    self.i += 1;
                    x.to_string()
                }
                _ => return cerr("Empty \\p in regex"),
            }
        };
        if body.is_empty() {
            return cerr("Empty \\p{} in regex");
        }
        let (neg, name) = match body.strip_prefix('^') {
            Some(n) => (c == 'p', n.trim().to_string()),
            None => (c == 'P', body),
        };
        Ok(format!("\\{}{{{}}}", if neg { 'P' } else { 'p' }, name))
    }

    /// `\d \w \s \h \v` and their negations, as a class.
    fn class_escape(&self, c: char) -> String {
        let neg = c.is_ascii_uppercase();
        let h = |cp: u32| hexlit(cp, self.brace());
        let set: String = match (c.to_ascii_lowercase(), self.uni) {
            ('d', true) => table_class(PERL_DIGIT),
            ('w', true) => table_class(PERL_WORD),
            ('s', true) => table_class(PERL_SPACE),
            ('d', false) => "0-9".into(),
            ('w', false) => "0-9A-Za-z_".into(),
            ('s', false) => format!("{}-{} ", h(9), h(0xD)),
            ('h', true) => table_class(PERL_HSPACE),
            ('v', true) => table_class(PERL_VSPACE),
            ('h', false) => format!("{} {}", h(9), h(0xA0)),
            (_, false) => format!("{}-{}{}", h(0xA), h(0xD), h(0x85)),
            _ => unreachable!(),
        };
        format!("[{}{set}]", if neg { "^" } else { "" })
    }

    /// A bracketed class (after the `[`). Under Unicode rules and `/i`, Perl does not fold a
    /// POSIX class (`[:ascii:]` does not take U+017F, the long s, and `[:upper:]` is Perl's
    /// `Cased`), and the engines would fold every item: the POSIX items then stand apart, in a
    /// `(?-i:...)` scope.
    fn class(&mut self) -> Result<Piece, RxErr> {
        let neg = self.eat('^');
        let mut out = String::new();
        let mut posix = String::new();
        let mut first = true;
        let mut items = 0;
        let mut single = 0;
        loop {
            let Some(cp) = self.next_cp() else {
                return cerr("Unmatched [ in regex");
            };
            let c = char::from_u32(cp as u32).unwrap_or('\u{FFFD}');
            if c == ']' && !first {
                break;
            }
            first = false;
            items += 1;
            let item = match c {
                '[' if matches!(self.peek(), Some(':' | '.' | '='))
                    && self.posix_end().is_some() =>
                {
                    let set = self.posix()?;
                    if self.uni && self.amb_i {
                        posix.push_str(&set);
                        continue;
                    }
                    ClassItem::Set(set)
                }
                '\\' => self.class_item_escape()?,
                _ => ClassItem::Cp(cp),
            };
            let a = match item {
                ClassItem::Set(s) => {
                    out.push_str(&s);
                    continue;
                }
                ClassItem::Cp(a) => a,
            };
            if self.peek() != Some('-') || matches!(self.at(1), None | Some(']')) {
                single = a;
                let la = self.lit_str(a);
                out.push_str(&la);
                continue;
            }
            self.i += 1;
            let bcp = self.next_cp().unwrap_or(0);
            let b = if bcp == u64::from('\\') {
                self.class_item_escape()?
            } else {
                ClassItem::Cp(bcp)
            };
            match b {
                ClassItem::Cp(b) => {
                    if b < a {
                        return cerr("Invalid [] range in regex");
                    }
                    let r = self.range(a, b);
                    out.push_str(&r);
                }
                ClassItem::Set(s) => {
                    // `a-\d`: Perl takes the `-` as a literal
                    let la = self.lit_str(a);
                    out.push_str(&la);
                    out.push_str("\\x2D");
                    out.push_str(&s);
                }
            }
        }
        // a class of one character is that literal ([`Rx::qr`])
        self.wide |= !neg && items == 1 && single > 0xFF;
        let n = if neg { "^" } else { "" };
        if posix.is_empty() {
            let s = format!("[{n}{out}]");
            return Ok((s.clone(), s));
        }
        self.ctx += 1;
        let p = format!("(?-i:[{n}{posix}])");
        if out.is_empty() {
            return Ok((p.clone(), p));
        }
        if !neg {
            let s = format!("(?:[{out}]|{p})");
            return Ok((s.clone(), s));
        }
        // in neither: not the folded items, and not the POSIX ones
        self.hard = true;
        Ok((format!("(?:(?![{out}]){p})"), p))
    }

    fn class_item_escape(&mut self) -> Result<ClassItem, RxErr> {
        let Some(cp) = self.next_cp() else {
            return cerr("Unmatched [ in regex");
        };
        let c = char::from_u32(cp as u32).unwrap_or('\u{FFFD}');
        Ok(match c {
            'd' | 'w' | 's' | 'D' | 'W' | 'S' | 'h' | 'H' | 'v' | 'V' => {
                ClassItem::Set(self.class_escape(c))
            }
            'p' | 'P' => ClassItem::Set(self.property(c)?),
            'b' => ClassItem::Cp(8),
            'N' if self.peek() != Some('{') => {
                return cerr("\\N in a character class must be a named character");
            }
            '0'..='7' => ClassItem::Cp(self.octal_from(c, 3)),
            _ => match self.cp_escape(c)? {
                Some(v) => ClassItem::Cp(v),
                None => ClassItem::Cp(cp),
            },
        })
    }

    /// A range of a class; under Unicode rules the characters of the range that are matched
    /// as a stand-in ([`stand_in`]) are their stand-ins.
    fn range(&mut self, a: u64, b: u64) -> String {
        if b > 0xFF {
            self.force_uni = true;
        }
        if !self.uni {
            let br = self.brace();
            return format!(
                "{}-{}",
                hexlit(a as u32, br),
                hexlit(b.min(0xFF) as u32, br)
            );
        }
        let mut s = String::new();
        uni_range(a, b, &mut s);
        s
    }

    fn posix_end(&self) -> Option<usize> {
        let open = self.peek()?;
        (1..64).find(|&k| self.at(k) == Some(open) && self.at(k + 1) == Some(']'))
    }

    fn posix(&mut self) -> Result<String, RxErr> {
        let end = self.posix_end().unwrap_or(1);
        let open = self.peek().unwrap_or(':');
        let name: String = (1..end).filter_map(|k| self.at(k)).collect();
        self.i += end + 2;
        if open != ':' {
            return cerr(format!(
                "POSIX syntax [{open} {open}] is reserved for future extensions"
            ));
        }
        let (neg, name) = match name.strip_prefix('^') {
            Some(n) => (true, n.to_string()),
            None => (false, name),
        };
        let Some(tables) = posix_tables(&name, self.amb_i) else {
            return cerr(format!("POSIX class [:{name}:] unknown in regex"));
        };
        if !self.uni {
            return Ok(format!("[[:{}{name}:]]", if neg { "^" } else { "" }));
        }
        let set: String = tables.iter().map(|t| table_class(t)).collect();
        Ok(format!("[{}{set}]", if neg { "^" } else { "" }))
    }
}

/// The POSIX class `[:name:]` under Unicode rules, as a union of Perl 5.34's tables (Unicode
/// 13.0.0); under `/i` (`i`) `upper` and `lower` are both `Cased`, as in Perl. None: no such
/// class.
fn posix_tables(name: &str, i: bool) -> Option<&'static [&'static [(u32, u32)]]> {
    Some(match name {
        "alpha" => &[PERL_ALPHA],
        "alnum" => &[PERL_ALPHA, PERL_DIGIT],
        "ascii" => &[&[(0, 0x7F)]],
        "blank" => &[PERL_HSPACE],
        "cntrl" => &[&[(0, 0x1F), (0x7F, 0x9F)]],
        "digit" => &[PERL_DIGIT],
        "graph" => &[PERL_GRAPH],
        "lower" if i => &[PERL_CASED],
        "lower" => &[PERL_LOWER],
        "print" => &[PERL_GRAPH, PERL_PRINT_BLANKS],
        "punct" => &[PERL_PUNCT],
        "space" => &[PERL_SPACE],
        "upper" if i => &[PERL_CASED],
        "upper" => &[PERL_UPPER],
        "word" => &[PERL_WORD],
        "xdigit" => &[PERL_XDIGIT],
        _ => return None,
    })
}

/// The POSIX class names, in the order Perl's documentation lists them.
#[cfg(test)]
const POSIX_NAMES: &[&str] = &[
    "alpha", "alnum", "ascii", "blank", "cntrl", "digit", "graph", "lower", "print", "punct",
    "space", "upper", "word", "xdigit",
];

/// Test support (rx.rs and secrets.rs): `perl -e SCRIPT ARGS...` with `feed` on its stdin,
/// written from a thread (perl answers line by line: writing all of a long feed first would
/// block both sides once the pipes fill), under LC_ALL=C; perl's stdout. With no perl the
/// test fails, unless STORE_NO_PERL=1 asks to skip (then None).
#[cfg(test)]
pub(crate) fn perl_run(script: &str, args: &[&std::ffi::OsStr], feed: Vec<u8>) -> Option<Vec<u8>> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let spawned = Command::new("perl")
        .arg("-e")
        .arg(script)
        .arg("--")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let mut child = match spawned {
        Ok(c) => c,
        Err(e) if crate::seams::env("STORE_NO_PERL").is_some_and(|v| v == "1") => {
            eprintln!("skipped: no perl ({e}), and STORE_NO_PERL=1");
            return None;
        }
        Err(e) => panic!("no perl ({e}): this test compares with Perl; STORE_NO_PERL=1 skips it"),
    };
    let mut stdin = child.stdin.take().expect("perl's stdin");
    let writer = std::thread::spawn(move || stdin.write_all(&feed));
    let out = child.wait_with_output().expect("perl's output");
    writer
        .join()
        .expect("the feed thread")
        .expect("writing perl's feed");
    assert!(out.status.success(), "perl: {}", out.status);
    Some(out.stdout)
}

/// A literal in the engines' syntax: `\xHH` under ASCII rules (with Unicode off, regex-syntax
/// takes only that form as one byte), `\x{H}` under Unicode rules.
fn hexlit(cp: u32, uni: bool) -> String {
    if uni {
        format!("\\x{{{cp:X}}}")
    } else {
        format!("\\x{cp:02X}")
    }
}

/// A pinned table as class items (Unicode rules: through [`uni_range`]).
fn table_class(t: &[(u32, u32)]) -> String {
    let mut s = String::with_capacity(t.len() * 18);
    for &(a, b) in t {
        uni_range(u64::from(a), u64::from(b), &mut s);
    }
    s
}

/// The class items for the code points `a..=b` under Unicode rules: the real characters, and
/// the stand-ins ([`stand_in`]) of the ones a prepared copy holds as a stand-in.
fn uni_range(a: u64, b: u64, s: &mut String) {
    let mut part = |x: u64, y: u64| {
        if x == y {
            s.push_str(&format!("\\x{{{x:X}}}"));
        } else if x < y {
            s.push_str(&format!("\\x{{{x:X}}}-\\x{{{y:X}}}"));
        }
    };
    // the real characters (a RUST_ONLY_WORD one never shows in a prepared copy)
    part(a, b.min(0xD7FF));
    part(a.max(0xE000), b.min(u64::from(SLOT_BASE) - 1));
    let slot = |k: u32| u64::from(SLOT_BASE + k);
    let first = RUST_ONLY_WORD.partition_point(|&(_, hi)| u64::from(hi) < a);
    let starts = &rust_only_starts().0;
    for (&(lo, hi), &k) in RUST_ONLY_WORD[first..].iter().zip(&starts[first..]) {
        let (lo, hi) = (u64::from(lo), u64::from(hi));
        if lo > b {
            break;
        }
        let base = slot(k);
        part(base + (a.max(lo) - lo), base + (b.min(hi) - lo));
    }
    let (x, y) = (a.max(0xD800), b.min(0xDFFF));
    if x <= y {
        let k = slot(rust_only_count());
        part(k + (x - 0xD800), k + (y - 0xD800));
    }
    let mut one = |c: char| s.push_str(&format!("\\x{{{:X}}}", c as u32));
    if a <= 0x10FFFD && b >= u64::from(SLOT_BASE) {
        one(PLANE16_STAND_IN);
    }
    if a <= 0x10FFFF && b >= 0x10FFFE {
        one(PLANE16_NONCHAR_STAND_IN);
    }
    if b > 0x10FFFF {
        one(OVER_STAND_IN);
    }
    if PERL_ONLY_WORD
        .iter()
        .any(|&(x, y)| u64::from(x) <= b && a <= u64::from(y))
    {
        one(WORD_STAND_IN);
    }
}

// ---- __test regex_spans

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[Builtin {
        name: "regex_spans",
        run: regex_spans,
    }]
}

type Key = (Vec<u8>, bool, Flags);

fn compiled(src: &PStr, flags: Flags) -> Result<Arc<Rx>, String> {
    static CACHE: OnceLock<Mutex<HashMap<Key, Arc<Rx>>>> = OnceLock::new();
    let key = (src.b.clone(), src.utf8, flags);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(r) = cache.lock().map_err(|e| e.to_string())?.get(&key) {
        return Ok(r.clone());
    }
    let rx = Arc::new(Rx::new(src, flags).map_err(|e| e.message().to_string())?);
    cache
        .lock()
        .map_err(|e| e.to_string())?
        .insert(key, rx.clone());
    Ok(rx)
}

/// One match as the span files write it.
pub fn groups_tv(g: &Groups) -> Tv {
    Tv::Arr(
        g.iter()
            .map(|s| match s {
                Some((a, b)) => Tv::Arr(vec![Tv::num(a), Tv::num(b)]),
                None => Tv::Null,
            })
            .collect(),
    )
}

fn regex_spans(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let bytes = ctx.bytes(input.get("text").ok_or("no text")?)?;
    let raw = PStr::bytes(&bytes);
    let s = match input.get("mode").and_then(Tv::as_str) {
        Some("bytes") => raw,
        Some("text") => text(&raw),
        other => return Err(format!("mode {other:?}: not bytes or text")),
    };
    let reading = match input.get("reading") {
        None => Reading::Core,
        Some(r) => r
            .as_str()
            .and_then(Reading::parse)
            .ok_or("reading: not core, skills or watch")?,
    };
    let hay = Hay::new(&s);
    let mut out = Vec::new();
    for p in input
        .get("patterns")
        .and_then(Tv::as_arr)
        .ok_or("no patterns")?
    {
        let re = p.get("re").and_then(Tv::as_str).ok_or("pattern: no re")?;
        let chars = p.get("chars").is_some_and(|c| *c == Tv::Bool(true));
        let flags = match p.get("flags") {
            None => Flags::default(),
            Some(f) => Flags::parse(f.as_str().ok_or("flags: not a string")?)
                .map_err(|e| e.message().to_string())?,
        };
        let rx = compiled(&reading.pattern(re, chars), flags)?;
        let all = rx.all(&hay).map_err(|e| e.message().to_string())?;
        out.push(Tv::Arr(all.iter().map(groups_tv).collect()));
    }
    Ok(Tv::Arr(out))
}

// ---- the character-mode table (Perl 5.34.1, Unicode 13.0.0)
//
// Made with `perl` 5.34.1: for every code point 0..=10FFFF but the surrogates, `chr($cp)`
// upgraded, matched against `/\A\w\z/`, `/\A\s\z/`, `/\A\d\z/`, `/\A\h\z/`, `/\A\v\z/`; one
// (first, last) pair per run. A unit test re-runs that with the perl on PATH when its Unicode
// version is 13.0.0, and checks the matchers against these tables on every code point.

/// Code points the engines' Unicode `\w` takes and Perl 5.34's does not: letters, marks and
/// digits assigned after Unicode 13 (regex-syntax 0.8.11, the Cargo.lock pin, has Unicode 16).
/// 101 ranges; a unit test recomputes them over every code point, so a crate update that moves
/// the engines' tables fails it.
#[rustfmt::skip]
pub(crate) const RUST_ONLY_WORD: &[(u32, u32)] = &[
    (0x870, 0x887), (0x889, 0x88E), (0x897, 0x89F), (0x8B5, 0x8B5),
    (0x8C8, 0x8D2), (0xC3C, 0xC3C), (0xC5D, 0xC5D), (0xCDD, 0xCDD),
    (0xCF3, 0xCF3), (0xECE, 0xECE), (0x170D, 0x170D), (0x1715, 0x1715),
    (0x171F, 0x171F), (0x180F, 0x180F), (0x1AC1, 0x1ACE), (0x1B4C, 0x1B4C),
    (0x1C89, 0x1C8A), (0x1DFA, 0x1DFA), (0x2C2F, 0x2C2F), (0x2C5F, 0x2C5F),
    (0x9FFD, 0x9FFF), (0xA7C0, 0xA7C1), (0xA7CB, 0xA7CD), (0xA7D0, 0xA7D1),
    (0xA7D3, 0xA7D3), (0xA7D5, 0xA7DC), (0xA7F2, 0xA7F4), (0x10570, 0x1057A),
    (0x1057C, 0x1058A), (0x1058C, 0x10592), (0x10594, 0x10595), (0x10597, 0x105A1),
    (0x105A3, 0x105B1), (0x105B3, 0x105B9), (0x105BB, 0x105BC), (0x105C0, 0x105F3),
    (0x10780, 0x10785), (0x10787, 0x107B0), (0x107B2, 0x107BA), (0x10D40, 0x10D65),
    (0x10D69, 0x10D6D), (0x10D6F, 0x10D85), (0x10EC2, 0x10EC4), (0x10EFC, 0x10EFF),
    (0x10F70, 0x10F85), (0x11070, 0x11075), (0x110C2, 0x110C2), (0x1123F, 0x11241),
    (0x11380, 0x11389), (0x1138B, 0x1138B), (0x1138E, 0x1138E), (0x11390, 0x113B5),
    (0x113B7, 0x113C0), (0x113C2, 0x113C2), (0x113C5, 0x113C5), (0x113C7, 0x113CA),
    (0x113CC, 0x113D3), (0x113E1, 0x113E2), (0x116D0, 0x116E3), (0x11740, 0x11746),
    (0x11AB0, 0x11ABF), (0x11BC0, 0x11BE0), (0x11BF0, 0x11BF9), (0x11F00, 0x11F10),
    (0x11F12, 0x11F3A), (0x11F3E, 0x11F42), (0x11F50, 0x11F5A), (0x12F90, 0x12FF0),
    (0x1342F, 0x1342F), (0x13440, 0x13455), (0x13460, 0x143FA), (0x16100, 0x16139),
    (0x16A70, 0x16ABE), (0x16AC0, 0x16AC9), (0x16D40, 0x16D6C), (0x16D70, 0x16D79),
    (0x18CFF, 0x18CFF), (0x1AFF0, 0x1AFF3), (0x1AFF5, 0x1AFFB), (0x1AFFD, 0x1AFFE),
    (0x1B11F, 0x1B122), (0x1B132, 0x1B132), (0x1B155, 0x1B155), (0x1CCF0, 0x1CCF9),
    (0x1CF00, 0x1CF2D), (0x1CF30, 0x1CF46), (0x1DF00, 0x1DF1E), (0x1DF25, 0x1DF2A),
    (0x1E030, 0x1E06D), (0x1E08F, 0x1E08F), (0x1E290, 0x1E2AE), (0x1E4D0, 0x1E4F9),
    (0x1E5D0, 0x1E5FA), (0x1E7E0, 0x1E7E6), (0x1E7E8, 0x1E7EB), (0x1E7ED, 0x1E7EE),
    (0x1E7F0, 0x1E7FE), (0x2A6DE, 0x2A6DF), (0x2B735, 0x2B739), (0x2EBF0, 0x2EE5D),
    (0x31350, 0x323AF),
];

/// Code points Perl 5.34's `\w` takes and the engines' does not.
pub(crate) const PERL_ONLY_WORD: &[(u32, u32)] = &[];

/// Perl's `\w` for one character of a text in characters.
pub(crate) fn is_word(c: char) -> bool {
    let i = PERL_WORD.partition_point(|&(_, hi)| hi < c as u32);
    PERL_WORD.get(i).is_some_and(|&(lo, _)| lo <= c as u32)
}

#[rustfmt::skip]
pub(crate) const PERL_HSPACE: &[(u32, u32)] = &[
    (0x9, 0x9), (0x20, 0x20), (0xA0, 0xA0), (0x1680, 0x1680), (0x2000, 0x200A), (0x202F, 0x202F),
    (0x205F, 0x205F), (0x3000, 0x3000),
];

#[rustfmt::skip]
pub(crate) const PERL_VSPACE: &[(u32, u32)] = &[
    (0xA, 0xD), (0x85, 0x85), (0x2028, 0x2029),
];

#[rustfmt::skip]
pub(crate) const PERL_WORD: &[(u32, u32)] = &[
    (0x30, 0x39), (0x41, 0x5A), (0x5F, 0x5F), (0x61, 0x7A),
    (0xAA, 0xAA), (0xB5, 0xB5), (0xBA, 0xBA), (0xC0, 0xD6),
    (0xD8, 0xF6), (0xF8, 0x2C1), (0x2C6, 0x2D1), (0x2E0, 0x2E4),
    (0x2EC, 0x2EC), (0x2EE, 0x2EE), (0x300, 0x374), (0x376, 0x377),
    (0x37A, 0x37D), (0x37F, 0x37F), (0x386, 0x386), (0x388, 0x38A),
    (0x38C, 0x38C), (0x38E, 0x3A1), (0x3A3, 0x3F5), (0x3F7, 0x481),
    (0x483, 0x52F), (0x531, 0x556), (0x559, 0x559), (0x560, 0x588),
    (0x591, 0x5BD), (0x5BF, 0x5BF), (0x5C1, 0x5C2), (0x5C4, 0x5C5),
    (0x5C7, 0x5C7), (0x5D0, 0x5EA), (0x5EF, 0x5F2), (0x610, 0x61A),
    (0x620, 0x669), (0x66E, 0x6D3), (0x6D5, 0x6DC), (0x6DF, 0x6E8),
    (0x6EA, 0x6FC), (0x6FF, 0x6FF), (0x710, 0x74A), (0x74D, 0x7B1),
    (0x7C0, 0x7F5), (0x7FA, 0x7FA), (0x7FD, 0x7FD), (0x800, 0x82D),
    (0x840, 0x85B), (0x860, 0x86A), (0x8A0, 0x8B4), (0x8B6, 0x8C7),
    (0x8D3, 0x8E1), (0x8E3, 0x963), (0x966, 0x96F), (0x971, 0x983),
    (0x985, 0x98C), (0x98F, 0x990), (0x993, 0x9A8), (0x9AA, 0x9B0),
    (0x9B2, 0x9B2), (0x9B6, 0x9B9), (0x9BC, 0x9C4), (0x9C7, 0x9C8),
    (0x9CB, 0x9CE), (0x9D7, 0x9D7), (0x9DC, 0x9DD), (0x9DF, 0x9E3),
    (0x9E6, 0x9F1), (0x9FC, 0x9FC), (0x9FE, 0x9FE), (0xA01, 0xA03),
    (0xA05, 0xA0A), (0xA0F, 0xA10), (0xA13, 0xA28), (0xA2A, 0xA30),
    (0xA32, 0xA33), (0xA35, 0xA36), (0xA38, 0xA39), (0xA3C, 0xA3C),
    (0xA3E, 0xA42), (0xA47, 0xA48), (0xA4B, 0xA4D), (0xA51, 0xA51),
    (0xA59, 0xA5C), (0xA5E, 0xA5E), (0xA66, 0xA75), (0xA81, 0xA83),
    (0xA85, 0xA8D), (0xA8F, 0xA91), (0xA93, 0xAA8), (0xAAA, 0xAB0),
    (0xAB2, 0xAB3), (0xAB5, 0xAB9), (0xABC, 0xAC5), (0xAC7, 0xAC9),
    (0xACB, 0xACD), (0xAD0, 0xAD0), (0xAE0, 0xAE3), (0xAE6, 0xAEF),
    (0xAF9, 0xAFF), (0xB01, 0xB03), (0xB05, 0xB0C), (0xB0F, 0xB10),
    (0xB13, 0xB28), (0xB2A, 0xB30), (0xB32, 0xB33), (0xB35, 0xB39),
    (0xB3C, 0xB44), (0xB47, 0xB48), (0xB4B, 0xB4D), (0xB55, 0xB57),
    (0xB5C, 0xB5D), (0xB5F, 0xB63), (0xB66, 0xB6F), (0xB71, 0xB71),
    (0xB82, 0xB83), (0xB85, 0xB8A), (0xB8E, 0xB90), (0xB92, 0xB95),
    (0xB99, 0xB9A), (0xB9C, 0xB9C), (0xB9E, 0xB9F), (0xBA3, 0xBA4),
    (0xBA8, 0xBAA), (0xBAE, 0xBB9), (0xBBE, 0xBC2), (0xBC6, 0xBC8),
    (0xBCA, 0xBCD), (0xBD0, 0xBD0), (0xBD7, 0xBD7), (0xBE6, 0xBEF),
    (0xC00, 0xC0C), (0xC0E, 0xC10), (0xC12, 0xC28), (0xC2A, 0xC39),
    (0xC3D, 0xC44), (0xC46, 0xC48), (0xC4A, 0xC4D), (0xC55, 0xC56),
    (0xC58, 0xC5A), (0xC60, 0xC63), (0xC66, 0xC6F), (0xC80, 0xC83),
    (0xC85, 0xC8C), (0xC8E, 0xC90), (0xC92, 0xCA8), (0xCAA, 0xCB3),
    (0xCB5, 0xCB9), (0xCBC, 0xCC4), (0xCC6, 0xCC8), (0xCCA, 0xCCD),
    (0xCD5, 0xCD6), (0xCDE, 0xCDE), (0xCE0, 0xCE3), (0xCE6, 0xCEF),
    (0xCF1, 0xCF2), (0xD00, 0xD0C), (0xD0E, 0xD10), (0xD12, 0xD44),
    (0xD46, 0xD48), (0xD4A, 0xD4E), (0xD54, 0xD57), (0xD5F, 0xD63),
    (0xD66, 0xD6F), (0xD7A, 0xD7F), (0xD81, 0xD83), (0xD85, 0xD96),
    (0xD9A, 0xDB1), (0xDB3, 0xDBB), (0xDBD, 0xDBD), (0xDC0, 0xDC6),
    (0xDCA, 0xDCA), (0xDCF, 0xDD4), (0xDD6, 0xDD6), (0xDD8, 0xDDF),
    (0xDE6, 0xDEF), (0xDF2, 0xDF3), (0xE01, 0xE3A), (0xE40, 0xE4E),
    (0xE50, 0xE59), (0xE81, 0xE82), (0xE84, 0xE84), (0xE86, 0xE8A),
    (0xE8C, 0xEA3), (0xEA5, 0xEA5), (0xEA7, 0xEBD), (0xEC0, 0xEC4),
    (0xEC6, 0xEC6), (0xEC8, 0xECD), (0xED0, 0xED9), (0xEDC, 0xEDF),
    (0xF00, 0xF00), (0xF18, 0xF19), (0xF20, 0xF29), (0xF35, 0xF35),
    (0xF37, 0xF37), (0xF39, 0xF39), (0xF3E, 0xF47), (0xF49, 0xF6C),
    (0xF71, 0xF84), (0xF86, 0xF97), (0xF99, 0xFBC), (0xFC6, 0xFC6),
    (0x1000, 0x1049), (0x1050, 0x109D), (0x10A0, 0x10C5), (0x10C7, 0x10C7),
    (0x10CD, 0x10CD), (0x10D0, 0x10FA), (0x10FC, 0x1248), (0x124A, 0x124D),
    (0x1250, 0x1256), (0x1258, 0x1258), (0x125A, 0x125D), (0x1260, 0x1288),
    (0x128A, 0x128D), (0x1290, 0x12B0), (0x12B2, 0x12B5), (0x12B8, 0x12BE),
    (0x12C0, 0x12C0), (0x12C2, 0x12C5), (0x12C8, 0x12D6), (0x12D8, 0x1310),
    (0x1312, 0x1315), (0x1318, 0x135A), (0x135D, 0x135F), (0x1380, 0x138F),
    (0x13A0, 0x13F5), (0x13F8, 0x13FD), (0x1401, 0x166C), (0x166F, 0x167F),
    (0x1681, 0x169A), (0x16A0, 0x16EA), (0x16EE, 0x16F8), (0x1700, 0x170C),
    (0x170E, 0x1714), (0x1720, 0x1734), (0x1740, 0x1753), (0x1760, 0x176C),
    (0x176E, 0x1770), (0x1772, 0x1773), (0x1780, 0x17D3), (0x17D7, 0x17D7),
    (0x17DC, 0x17DD), (0x17E0, 0x17E9), (0x180B, 0x180D), (0x1810, 0x1819),
    (0x1820, 0x1878), (0x1880, 0x18AA), (0x18B0, 0x18F5), (0x1900, 0x191E),
    (0x1920, 0x192B), (0x1930, 0x193B), (0x1946, 0x196D), (0x1970, 0x1974),
    (0x1980, 0x19AB), (0x19B0, 0x19C9), (0x19D0, 0x19D9), (0x1A00, 0x1A1B),
    (0x1A20, 0x1A5E), (0x1A60, 0x1A7C), (0x1A7F, 0x1A89), (0x1A90, 0x1A99),
    (0x1AA7, 0x1AA7), (0x1AB0, 0x1AC0), (0x1B00, 0x1B4B), (0x1B50, 0x1B59),
    (0x1B6B, 0x1B73), (0x1B80, 0x1BF3), (0x1C00, 0x1C37), (0x1C40, 0x1C49),
    (0x1C4D, 0x1C7D), (0x1C80, 0x1C88), (0x1C90, 0x1CBA), (0x1CBD, 0x1CBF),
    (0x1CD0, 0x1CD2), (0x1CD4, 0x1CFA), (0x1D00, 0x1DF9), (0x1DFB, 0x1F15),
    (0x1F18, 0x1F1D), (0x1F20, 0x1F45), (0x1F48, 0x1F4D), (0x1F50, 0x1F57),
    (0x1F59, 0x1F59), (0x1F5B, 0x1F5B), (0x1F5D, 0x1F5D), (0x1F5F, 0x1F7D),
    (0x1F80, 0x1FB4), (0x1FB6, 0x1FBC), (0x1FBE, 0x1FBE), (0x1FC2, 0x1FC4),
    (0x1FC6, 0x1FCC), (0x1FD0, 0x1FD3), (0x1FD6, 0x1FDB), (0x1FE0, 0x1FEC),
    (0x1FF2, 0x1FF4), (0x1FF6, 0x1FFC), (0x200C, 0x200D), (0x203F, 0x2040),
    (0x2054, 0x2054), (0x2071, 0x2071), (0x207F, 0x207F), (0x2090, 0x209C),
    (0x20D0, 0x20F0), (0x2102, 0x2102), (0x2107, 0x2107), (0x210A, 0x2113),
    (0x2115, 0x2115), (0x2119, 0x211D), (0x2124, 0x2124), (0x2126, 0x2126),
    (0x2128, 0x2128), (0x212A, 0x212D), (0x212F, 0x2139), (0x213C, 0x213F),
    (0x2145, 0x2149), (0x214E, 0x214E), (0x2160, 0x2188), (0x24B6, 0x24E9),
    (0x2C00, 0x2C2E), (0x2C30, 0x2C5E), (0x2C60, 0x2CE4), (0x2CEB, 0x2CF3),
    (0x2D00, 0x2D25), (0x2D27, 0x2D27), (0x2D2D, 0x2D2D), (0x2D30, 0x2D67),
    (0x2D6F, 0x2D6F), (0x2D7F, 0x2D96), (0x2DA0, 0x2DA6), (0x2DA8, 0x2DAE),
    (0x2DB0, 0x2DB6), (0x2DB8, 0x2DBE), (0x2DC0, 0x2DC6), (0x2DC8, 0x2DCE),
    (0x2DD0, 0x2DD6), (0x2DD8, 0x2DDE), (0x2DE0, 0x2DFF), (0x2E2F, 0x2E2F),
    (0x3005, 0x3007), (0x3021, 0x302F), (0x3031, 0x3035), (0x3038, 0x303C),
    (0x3041, 0x3096), (0x3099, 0x309A), (0x309D, 0x309F), (0x30A1, 0x30FA),
    (0x30FC, 0x30FF), (0x3105, 0x312F), (0x3131, 0x318E), (0x31A0, 0x31BF),
    (0x31F0, 0x31FF), (0x3400, 0x4DBF), (0x4E00, 0x9FFC), (0xA000, 0xA48C),
    (0xA4D0, 0xA4FD), (0xA500, 0xA60C), (0xA610, 0xA62B), (0xA640, 0xA672),
    (0xA674, 0xA67D), (0xA67F, 0xA6F1), (0xA717, 0xA71F), (0xA722, 0xA788),
    (0xA78B, 0xA7BF), (0xA7C2, 0xA7CA), (0xA7F5, 0xA827), (0xA82C, 0xA82C),
    (0xA840, 0xA873), (0xA880, 0xA8C5), (0xA8D0, 0xA8D9), (0xA8E0, 0xA8F7),
    (0xA8FB, 0xA8FB), (0xA8FD, 0xA92D), (0xA930, 0xA953), (0xA960, 0xA97C),
    (0xA980, 0xA9C0), (0xA9CF, 0xA9D9), (0xA9E0, 0xA9FE), (0xAA00, 0xAA36),
    (0xAA40, 0xAA4D), (0xAA50, 0xAA59), (0xAA60, 0xAA76), (0xAA7A, 0xAAC2),
    (0xAADB, 0xAADD), (0xAAE0, 0xAAEF), (0xAAF2, 0xAAF6), (0xAB01, 0xAB06),
    (0xAB09, 0xAB0E), (0xAB11, 0xAB16), (0xAB20, 0xAB26), (0xAB28, 0xAB2E),
    (0xAB30, 0xAB5A), (0xAB5C, 0xAB69), (0xAB70, 0xABEA), (0xABEC, 0xABED),
    (0xABF0, 0xABF9), (0xAC00, 0xD7A3), (0xD7B0, 0xD7C6), (0xD7CB, 0xD7FB),
    (0xF900, 0xFA6D), (0xFA70, 0xFAD9), (0xFB00, 0xFB06), (0xFB13, 0xFB17),
    (0xFB1D, 0xFB28), (0xFB2A, 0xFB36), (0xFB38, 0xFB3C), (0xFB3E, 0xFB3E),
    (0xFB40, 0xFB41), (0xFB43, 0xFB44), (0xFB46, 0xFBB1), (0xFBD3, 0xFD3D),
    (0xFD50, 0xFD8F), (0xFD92, 0xFDC7), (0xFDF0, 0xFDFB), (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F), (0xFE33, 0xFE34), (0xFE4D, 0xFE4F), (0xFE70, 0xFE74),
    (0xFE76, 0xFEFC), (0xFF10, 0xFF19), (0xFF21, 0xFF3A), (0xFF3F, 0xFF3F),
    (0xFF41, 0xFF5A), (0xFF66, 0xFFBE), (0xFFC2, 0xFFC7), (0xFFCA, 0xFFCF),
    (0xFFD2, 0xFFD7), (0xFFDA, 0xFFDC), (0x10000, 0x1000B), (0x1000D, 0x10026),
    (0x10028, 0x1003A), (0x1003C, 0x1003D), (0x1003F, 0x1004D), (0x10050, 0x1005D),
    (0x10080, 0x100FA), (0x10140, 0x10174), (0x101FD, 0x101FD), (0x10280, 0x1029C),
    (0x102A0, 0x102D0), (0x102E0, 0x102E0), (0x10300, 0x1031F), (0x1032D, 0x1034A),
    (0x10350, 0x1037A), (0x10380, 0x1039D), (0x103A0, 0x103C3), (0x103C8, 0x103CF),
    (0x103D1, 0x103D5), (0x10400, 0x1049D), (0x104A0, 0x104A9), (0x104B0, 0x104D3),
    (0x104D8, 0x104FB), (0x10500, 0x10527), (0x10530, 0x10563), (0x10600, 0x10736),
    (0x10740, 0x10755), (0x10760, 0x10767), (0x10800, 0x10805), (0x10808, 0x10808),
    (0x1080A, 0x10835), (0x10837, 0x10838), (0x1083C, 0x1083C), (0x1083F, 0x10855),
    (0x10860, 0x10876), (0x10880, 0x1089E), (0x108E0, 0x108F2), (0x108F4, 0x108F5),
    (0x10900, 0x10915), (0x10920, 0x10939), (0x10980, 0x109B7), (0x109BE, 0x109BF),
    (0x10A00, 0x10A03), (0x10A05, 0x10A06), (0x10A0C, 0x10A13), (0x10A15, 0x10A17),
    (0x10A19, 0x10A35), (0x10A38, 0x10A3A), (0x10A3F, 0x10A3F), (0x10A60, 0x10A7C),
    (0x10A80, 0x10A9C), (0x10AC0, 0x10AC7), (0x10AC9, 0x10AE6), (0x10B00, 0x10B35),
    (0x10B40, 0x10B55), (0x10B60, 0x10B72), (0x10B80, 0x10B91), (0x10C00, 0x10C48),
    (0x10C80, 0x10CB2), (0x10CC0, 0x10CF2), (0x10D00, 0x10D27), (0x10D30, 0x10D39),
    (0x10E80, 0x10EA9), (0x10EAB, 0x10EAC), (0x10EB0, 0x10EB1), (0x10F00, 0x10F1C),
    (0x10F27, 0x10F27), (0x10F30, 0x10F50), (0x10FB0, 0x10FC4), (0x10FE0, 0x10FF6),
    (0x11000, 0x11046), (0x11066, 0x1106F), (0x1107F, 0x110BA), (0x110D0, 0x110E8),
    (0x110F0, 0x110F9), (0x11100, 0x11134), (0x11136, 0x1113F), (0x11144, 0x11147),
    (0x11150, 0x11173), (0x11176, 0x11176), (0x11180, 0x111C4), (0x111C9, 0x111CC),
    (0x111CE, 0x111DA), (0x111DC, 0x111DC), (0x11200, 0x11211), (0x11213, 0x11237),
    (0x1123E, 0x1123E), (0x11280, 0x11286), (0x11288, 0x11288), (0x1128A, 0x1128D),
    (0x1128F, 0x1129D), (0x1129F, 0x112A8), (0x112B0, 0x112EA), (0x112F0, 0x112F9),
    (0x11300, 0x11303), (0x11305, 0x1130C), (0x1130F, 0x11310), (0x11313, 0x11328),
    (0x1132A, 0x11330), (0x11332, 0x11333), (0x11335, 0x11339), (0x1133B, 0x11344),
    (0x11347, 0x11348), (0x1134B, 0x1134D), (0x11350, 0x11350), (0x11357, 0x11357),
    (0x1135D, 0x11363), (0x11366, 0x1136C), (0x11370, 0x11374), (0x11400, 0x1144A),
    (0x11450, 0x11459), (0x1145E, 0x11461), (0x11480, 0x114C5), (0x114C7, 0x114C7),
    (0x114D0, 0x114D9), (0x11580, 0x115B5), (0x115B8, 0x115C0), (0x115D8, 0x115DD),
    (0x11600, 0x11640), (0x11644, 0x11644), (0x11650, 0x11659), (0x11680, 0x116B8),
    (0x116C0, 0x116C9), (0x11700, 0x1171A), (0x1171D, 0x1172B), (0x11730, 0x11739),
    (0x11800, 0x1183A), (0x118A0, 0x118E9), (0x118FF, 0x11906), (0x11909, 0x11909),
    (0x1190C, 0x11913), (0x11915, 0x11916), (0x11918, 0x11935), (0x11937, 0x11938),
    (0x1193B, 0x11943), (0x11950, 0x11959), (0x119A0, 0x119A7), (0x119AA, 0x119D7),
    (0x119DA, 0x119E1), (0x119E3, 0x119E4), (0x11A00, 0x11A3E), (0x11A47, 0x11A47),
    (0x11A50, 0x11A99), (0x11A9D, 0x11A9D), (0x11AC0, 0x11AF8), (0x11C00, 0x11C08),
    (0x11C0A, 0x11C36), (0x11C38, 0x11C40), (0x11C50, 0x11C59), (0x11C72, 0x11C8F),
    (0x11C92, 0x11CA7), (0x11CA9, 0x11CB6), (0x11D00, 0x11D06), (0x11D08, 0x11D09),
    (0x11D0B, 0x11D36), (0x11D3A, 0x11D3A), (0x11D3C, 0x11D3D), (0x11D3F, 0x11D47),
    (0x11D50, 0x11D59), (0x11D60, 0x11D65), (0x11D67, 0x11D68), (0x11D6A, 0x11D8E),
    (0x11D90, 0x11D91), (0x11D93, 0x11D98), (0x11DA0, 0x11DA9), (0x11EE0, 0x11EF6),
    (0x11FB0, 0x11FB0), (0x12000, 0x12399), (0x12400, 0x1246E), (0x12480, 0x12543),
    (0x13000, 0x1342E), (0x14400, 0x14646), (0x16800, 0x16A38), (0x16A40, 0x16A5E),
    (0x16A60, 0x16A69), (0x16AD0, 0x16AED), (0x16AF0, 0x16AF4), (0x16B00, 0x16B36),
    (0x16B40, 0x16B43), (0x16B50, 0x16B59), (0x16B63, 0x16B77), (0x16B7D, 0x16B8F),
    (0x16E40, 0x16E7F), (0x16F00, 0x16F4A), (0x16F4F, 0x16F87), (0x16F8F, 0x16F9F),
    (0x16FE0, 0x16FE1), (0x16FE3, 0x16FE4), (0x16FF0, 0x16FF1), (0x17000, 0x187F7),
    (0x18800, 0x18CD5), (0x18D00, 0x18D08), (0x1B000, 0x1B11E), (0x1B150, 0x1B152),
    (0x1B164, 0x1B167), (0x1B170, 0x1B2FB), (0x1BC00, 0x1BC6A), (0x1BC70, 0x1BC7C),
    (0x1BC80, 0x1BC88), (0x1BC90, 0x1BC99), (0x1BC9D, 0x1BC9E), (0x1D165, 0x1D169),
    (0x1D16D, 0x1D172), (0x1D17B, 0x1D182), (0x1D185, 0x1D18B), (0x1D1AA, 0x1D1AD),
    (0x1D242, 0x1D244), (0x1D400, 0x1D454), (0x1D456, 0x1D49C), (0x1D49E, 0x1D49F),
    (0x1D4A2, 0x1D4A2), (0x1D4A5, 0x1D4A6), (0x1D4A9, 0x1D4AC), (0x1D4AE, 0x1D4B9),
    (0x1D4BB, 0x1D4BB), (0x1D4BD, 0x1D4C3), (0x1D4C5, 0x1D505), (0x1D507, 0x1D50A),
    (0x1D50D, 0x1D514), (0x1D516, 0x1D51C), (0x1D51E, 0x1D539), (0x1D53B, 0x1D53E),
    (0x1D540, 0x1D544), (0x1D546, 0x1D546), (0x1D54A, 0x1D550), (0x1D552, 0x1D6A5),
    (0x1D6A8, 0x1D6C0), (0x1D6C2, 0x1D6DA), (0x1D6DC, 0x1D6FA), (0x1D6FC, 0x1D714),
    (0x1D716, 0x1D734), (0x1D736, 0x1D74E), (0x1D750, 0x1D76E), (0x1D770, 0x1D788),
    (0x1D78A, 0x1D7A8), (0x1D7AA, 0x1D7C2), (0x1D7C4, 0x1D7CB), (0x1D7CE, 0x1D7FF),
    (0x1DA00, 0x1DA36), (0x1DA3B, 0x1DA6C), (0x1DA75, 0x1DA75), (0x1DA84, 0x1DA84),
    (0x1DA9B, 0x1DA9F), (0x1DAA1, 0x1DAAF), (0x1E000, 0x1E006), (0x1E008, 0x1E018),
    (0x1E01B, 0x1E021), (0x1E023, 0x1E024), (0x1E026, 0x1E02A), (0x1E100, 0x1E12C),
    (0x1E130, 0x1E13D), (0x1E140, 0x1E149), (0x1E14E, 0x1E14E), (0x1E2C0, 0x1E2F9),
    (0x1E800, 0x1E8C4), (0x1E8D0, 0x1E8D6), (0x1E900, 0x1E94B), (0x1E950, 0x1E959),
    (0x1EE00, 0x1EE03), (0x1EE05, 0x1EE1F), (0x1EE21, 0x1EE22), (0x1EE24, 0x1EE24),
    (0x1EE27, 0x1EE27), (0x1EE29, 0x1EE32), (0x1EE34, 0x1EE37), (0x1EE39, 0x1EE39),
    (0x1EE3B, 0x1EE3B), (0x1EE42, 0x1EE42), (0x1EE47, 0x1EE47), (0x1EE49, 0x1EE49),
    (0x1EE4B, 0x1EE4B), (0x1EE4D, 0x1EE4F), (0x1EE51, 0x1EE52), (0x1EE54, 0x1EE54),
    (0x1EE57, 0x1EE57), (0x1EE59, 0x1EE59), (0x1EE5B, 0x1EE5B), (0x1EE5D, 0x1EE5D),
    (0x1EE5F, 0x1EE5F), (0x1EE61, 0x1EE62), (0x1EE64, 0x1EE64), (0x1EE67, 0x1EE6A),
    (0x1EE6C, 0x1EE72), (0x1EE74, 0x1EE77), (0x1EE79, 0x1EE7C), (0x1EE7E, 0x1EE7E),
    (0x1EE80, 0x1EE89), (0x1EE8B, 0x1EE9B), (0x1EEA1, 0x1EEA3), (0x1EEA5, 0x1EEA9),
    (0x1EEAB, 0x1EEBB), (0x1F130, 0x1F149), (0x1F150, 0x1F169), (0x1F170, 0x1F189),
    (0x1FBF0, 0x1FBF9), (0x20000, 0x2A6DD), (0x2A700, 0x2B734), (0x2B740, 0x2B81D),
    (0x2B820, 0x2CEA1), (0x2CEB0, 0x2EBE0), (0x2F800, 0x2FA1D), (0x30000, 0x3134A),
    (0xE0100, 0xE01EF),
];
#[rustfmt::skip]
pub(crate) const PERL_SPACE: &[(u32, u32)] = &[
    (0x9, 0xD), (0x20, 0x20), (0x85, 0x85), (0xA0, 0xA0),
    (0x1680, 0x1680), (0x2000, 0x200A), (0x2028, 0x2029), (0x202F, 0x202F),
    (0x205F, 0x205F), (0x3000, 0x3000),
];
#[rustfmt::skip]
pub(crate) const PERL_DIGIT: &[(u32, u32)] = &[
    (0x30, 0x39), (0x660, 0x669), (0x6F0, 0x6F9), (0x7C0, 0x7C9),
    (0x966, 0x96F), (0x9E6, 0x9EF), (0xA66, 0xA6F), (0xAE6, 0xAEF),
    (0xB66, 0xB6F), (0xBE6, 0xBEF), (0xC66, 0xC6F), (0xCE6, 0xCEF),
    (0xD66, 0xD6F), (0xDE6, 0xDEF), (0xE50, 0xE59), (0xED0, 0xED9),
    (0xF20, 0xF29), (0x1040, 0x1049), (0x1090, 0x1099), (0x17E0, 0x17E9),
    (0x1810, 0x1819), (0x1946, 0x194F), (0x19D0, 0x19D9), (0x1A80, 0x1A89),
    (0x1A90, 0x1A99), (0x1B50, 0x1B59), (0x1BB0, 0x1BB9), (0x1C40, 0x1C49),
    (0x1C50, 0x1C59), (0xA620, 0xA629), (0xA8D0, 0xA8D9), (0xA900, 0xA909),
    (0xA9D0, 0xA9D9), (0xA9F0, 0xA9F9), (0xAA50, 0xAA59), (0xABF0, 0xABF9),
    (0xFF10, 0xFF19), (0x104A0, 0x104A9), (0x10D30, 0x10D39), (0x11066, 0x1106F),
    (0x110F0, 0x110F9), (0x11136, 0x1113F), (0x111D0, 0x111D9), (0x112F0, 0x112F9),
    (0x11450, 0x11459), (0x114D0, 0x114D9), (0x11650, 0x11659), (0x116C0, 0x116C9),
    (0x11730, 0x11739), (0x118E0, 0x118E9), (0x11950, 0x11959), (0x11C50, 0x11C59),
    (0x11D50, 0x11D59), (0x11DA0, 0x11DA9), (0x16A60, 0x16A69), (0x16B50, 0x16B59),
    (0x1D7CE, 0x1D7FF), (0x1E140, 0x1E149), (0x1E2F0, 0x1E2F9), (0x1E950, 0x1E959),
    (0x1FBF0, 0x1FBF9),
];

// The POSIX classes under Unicode rules, made the same way with `/\A[[:name:]]\z/` (and `/i`).
/// `[[:alpha:]]` (695 ranges).
#[rustfmt::skip]
pub(crate) const PERL_ALPHA: &[(u32, u32)] = &[
    (0x41, 0x5A), (0x61, 0x7A), (0xAA, 0xAA), (0xB5, 0xB5),
    (0xBA, 0xBA), (0xC0, 0xD6), (0xD8, 0xF6), (0xF8, 0x2C1),
    (0x2C6, 0x2D1), (0x2E0, 0x2E4), (0x2EC, 0x2EC), (0x2EE, 0x2EE),
    (0x345, 0x345), (0x370, 0x374), (0x376, 0x377), (0x37A, 0x37D),
    (0x37F, 0x37F), (0x386, 0x386), (0x388, 0x38A), (0x38C, 0x38C),
    (0x38E, 0x3A1), (0x3A3, 0x3F5), (0x3F7, 0x481), (0x48A, 0x52F),
    (0x531, 0x556), (0x559, 0x559), (0x560, 0x588), (0x5B0, 0x5BD),
    (0x5BF, 0x5BF), (0x5C1, 0x5C2), (0x5C4, 0x5C5), (0x5C7, 0x5C7),
    (0x5D0, 0x5EA), (0x5EF, 0x5F2), (0x610, 0x61A), (0x620, 0x657),
    (0x659, 0x65F), (0x66E, 0x6D3), (0x6D5, 0x6DC), (0x6E1, 0x6E8),
    (0x6ED, 0x6EF), (0x6FA, 0x6FC), (0x6FF, 0x6FF), (0x710, 0x73F),
    (0x74D, 0x7B1), (0x7CA, 0x7EA), (0x7F4, 0x7F5), (0x7FA, 0x7FA),
    (0x800, 0x817), (0x81A, 0x82C), (0x840, 0x858), (0x860, 0x86A),
    (0x8A0, 0x8B4), (0x8B6, 0x8C7), (0x8D4, 0x8DF), (0x8E3, 0x8E9),
    (0x8F0, 0x93B), (0x93D, 0x94C), (0x94E, 0x950), (0x955, 0x963),
    (0x971, 0x983), (0x985, 0x98C), (0x98F, 0x990), (0x993, 0x9A8),
    (0x9AA, 0x9B0), (0x9B2, 0x9B2), (0x9B6, 0x9B9), (0x9BD, 0x9C4),
    (0x9C7, 0x9C8), (0x9CB, 0x9CC), (0x9CE, 0x9CE), (0x9D7, 0x9D7),
    (0x9DC, 0x9DD), (0x9DF, 0x9E3), (0x9F0, 0x9F1), (0x9FC, 0x9FC),
    (0xA01, 0xA03), (0xA05, 0xA0A), (0xA0F, 0xA10), (0xA13, 0xA28),
    (0xA2A, 0xA30), (0xA32, 0xA33), (0xA35, 0xA36), (0xA38, 0xA39),
    (0xA3E, 0xA42), (0xA47, 0xA48), (0xA4B, 0xA4C), (0xA51, 0xA51),
    (0xA59, 0xA5C), (0xA5E, 0xA5E), (0xA70, 0xA75), (0xA81, 0xA83),
    (0xA85, 0xA8D), (0xA8F, 0xA91), (0xA93, 0xAA8), (0xAAA, 0xAB0),
    (0xAB2, 0xAB3), (0xAB5, 0xAB9), (0xABD, 0xAC5), (0xAC7, 0xAC9),
    (0xACB, 0xACC), (0xAD0, 0xAD0), (0xAE0, 0xAE3), (0xAF9, 0xAFC),
    (0xB01, 0xB03), (0xB05, 0xB0C), (0xB0F, 0xB10), (0xB13, 0xB28),
    (0xB2A, 0xB30), (0xB32, 0xB33), (0xB35, 0xB39), (0xB3D, 0xB44),
    (0xB47, 0xB48), (0xB4B, 0xB4C), (0xB56, 0xB57), (0xB5C, 0xB5D),
    (0xB5F, 0xB63), (0xB71, 0xB71), (0xB82, 0xB83), (0xB85, 0xB8A),
    (0xB8E, 0xB90), (0xB92, 0xB95), (0xB99, 0xB9A), (0xB9C, 0xB9C),
    (0xB9E, 0xB9F), (0xBA3, 0xBA4), (0xBA8, 0xBAA), (0xBAE, 0xBB9),
    (0xBBE, 0xBC2), (0xBC6, 0xBC8), (0xBCA, 0xBCC), (0xBD0, 0xBD0),
    (0xBD7, 0xBD7), (0xC00, 0xC03), (0xC05, 0xC0C), (0xC0E, 0xC10),
    (0xC12, 0xC28), (0xC2A, 0xC39), (0xC3D, 0xC44), (0xC46, 0xC48),
    (0xC4A, 0xC4C), (0xC55, 0xC56), (0xC58, 0xC5A), (0xC60, 0xC63),
    (0xC80, 0xC83), (0xC85, 0xC8C), (0xC8E, 0xC90), (0xC92, 0xCA8),
    (0xCAA, 0xCB3), (0xCB5, 0xCB9), (0xCBD, 0xCC4), (0xCC6, 0xCC8),
    (0xCCA, 0xCCC), (0xCD5, 0xCD6), (0xCDE, 0xCDE), (0xCE0, 0xCE3),
    (0xCF1, 0xCF2), (0xD00, 0xD0C), (0xD0E, 0xD10), (0xD12, 0xD3A),
    (0xD3D, 0xD44), (0xD46, 0xD48), (0xD4A, 0xD4C), (0xD4E, 0xD4E),
    (0xD54, 0xD57), (0xD5F, 0xD63), (0xD7A, 0xD7F), (0xD81, 0xD83),
    (0xD85, 0xD96), (0xD9A, 0xDB1), (0xDB3, 0xDBB), (0xDBD, 0xDBD),
    (0xDC0, 0xDC6), (0xDCF, 0xDD4), (0xDD6, 0xDD6), (0xDD8, 0xDDF),
    (0xDF2, 0xDF3), (0xE01, 0xE3A), (0xE40, 0xE46), (0xE4D, 0xE4D),
    (0xE81, 0xE82), (0xE84, 0xE84), (0xE86, 0xE8A), (0xE8C, 0xEA3),
    (0xEA5, 0xEA5), (0xEA7, 0xEB9), (0xEBB, 0xEBD), (0xEC0, 0xEC4),
    (0xEC6, 0xEC6), (0xECD, 0xECD), (0xEDC, 0xEDF), (0xF00, 0xF00),
    (0xF40, 0xF47), (0xF49, 0xF6C), (0xF71, 0xF81), (0xF88, 0xF97),
    (0xF99, 0xFBC), (0x1000, 0x1036), (0x1038, 0x1038), (0x103B, 0x103F),
    (0x1050, 0x108F), (0x109A, 0x109D), (0x10A0, 0x10C5), (0x10C7, 0x10C7),
    (0x10CD, 0x10CD), (0x10D0, 0x10FA), (0x10FC, 0x1248), (0x124A, 0x124D),
    (0x1250, 0x1256), (0x1258, 0x1258), (0x125A, 0x125D), (0x1260, 0x1288),
    (0x128A, 0x128D), (0x1290, 0x12B0), (0x12B2, 0x12B5), (0x12B8, 0x12BE),
    (0x12C0, 0x12C0), (0x12C2, 0x12C5), (0x12C8, 0x12D6), (0x12D8, 0x1310),
    (0x1312, 0x1315), (0x1318, 0x135A), (0x1380, 0x138F), (0x13A0, 0x13F5),
    (0x13F8, 0x13FD), (0x1401, 0x166C), (0x166F, 0x167F), (0x1681, 0x169A),
    (0x16A0, 0x16EA), (0x16EE, 0x16F8), (0x1700, 0x170C), (0x170E, 0x1713),
    (0x1720, 0x1733), (0x1740, 0x1753), (0x1760, 0x176C), (0x176E, 0x1770),
    (0x1772, 0x1773), (0x1780, 0x17B3), (0x17B6, 0x17C8), (0x17D7, 0x17D7),
    (0x17DC, 0x17DC), (0x1820, 0x1878), (0x1880, 0x18AA), (0x18B0, 0x18F5),
    (0x1900, 0x191E), (0x1920, 0x192B), (0x1930, 0x1938), (0x1950, 0x196D),
    (0x1970, 0x1974), (0x1980, 0x19AB), (0x19B0, 0x19C9), (0x1A00, 0x1A1B),
    (0x1A20, 0x1A5E), (0x1A61, 0x1A74), (0x1AA7, 0x1AA7), (0x1ABF, 0x1AC0),
    (0x1B00, 0x1B33), (0x1B35, 0x1B43), (0x1B45, 0x1B4B), (0x1B80, 0x1BA9),
    (0x1BAC, 0x1BAF), (0x1BBA, 0x1BE5), (0x1BE7, 0x1BF1), (0x1C00, 0x1C36),
    (0x1C4D, 0x1C4F), (0x1C5A, 0x1C7D), (0x1C80, 0x1C88), (0x1C90, 0x1CBA),
    (0x1CBD, 0x1CBF), (0x1CE9, 0x1CEC), (0x1CEE, 0x1CF3), (0x1CF5, 0x1CF6),
    (0x1CFA, 0x1CFA), (0x1D00, 0x1DBF), (0x1DE7, 0x1DF4), (0x1E00, 0x1F15),
    (0x1F18, 0x1F1D), (0x1F20, 0x1F45), (0x1F48, 0x1F4D), (0x1F50, 0x1F57),
    (0x1F59, 0x1F59), (0x1F5B, 0x1F5B), (0x1F5D, 0x1F5D), (0x1F5F, 0x1F7D),
    (0x1F80, 0x1FB4), (0x1FB6, 0x1FBC), (0x1FBE, 0x1FBE), (0x1FC2, 0x1FC4),
    (0x1FC6, 0x1FCC), (0x1FD0, 0x1FD3), (0x1FD6, 0x1FDB), (0x1FE0, 0x1FEC),
    (0x1FF2, 0x1FF4), (0x1FF6, 0x1FFC), (0x2071, 0x2071), (0x207F, 0x207F),
    (0x2090, 0x209C), (0x2102, 0x2102), (0x2107, 0x2107), (0x210A, 0x2113),
    (0x2115, 0x2115), (0x2119, 0x211D), (0x2124, 0x2124), (0x2126, 0x2126),
    (0x2128, 0x2128), (0x212A, 0x212D), (0x212F, 0x2139), (0x213C, 0x213F),
    (0x2145, 0x2149), (0x214E, 0x214E), (0x2160, 0x2188), (0x24B6, 0x24E9),
    (0x2C00, 0x2C2E), (0x2C30, 0x2C5E), (0x2C60, 0x2CE4), (0x2CEB, 0x2CEE),
    (0x2CF2, 0x2CF3), (0x2D00, 0x2D25), (0x2D27, 0x2D27), (0x2D2D, 0x2D2D),
    (0x2D30, 0x2D67), (0x2D6F, 0x2D6F), (0x2D80, 0x2D96), (0x2DA0, 0x2DA6),
    (0x2DA8, 0x2DAE), (0x2DB0, 0x2DB6), (0x2DB8, 0x2DBE), (0x2DC0, 0x2DC6),
    (0x2DC8, 0x2DCE), (0x2DD0, 0x2DD6), (0x2DD8, 0x2DDE), (0x2DE0, 0x2DFF),
    (0x2E2F, 0x2E2F), (0x3005, 0x3007), (0x3021, 0x3029), (0x3031, 0x3035),
    (0x3038, 0x303C), (0x3041, 0x3096), (0x309D, 0x309F), (0x30A1, 0x30FA),
    (0x30FC, 0x30FF), (0x3105, 0x312F), (0x3131, 0x318E), (0x31A0, 0x31BF),
    (0x31F0, 0x31FF), (0x3400, 0x4DBF), (0x4E00, 0x9FFC), (0xA000, 0xA48C),
    (0xA4D0, 0xA4FD), (0xA500, 0xA60C), (0xA610, 0xA61F), (0xA62A, 0xA62B),
    (0xA640, 0xA66E), (0xA674, 0xA67B), (0xA67F, 0xA6EF), (0xA717, 0xA71F),
    (0xA722, 0xA788), (0xA78B, 0xA7BF), (0xA7C2, 0xA7CA), (0xA7F5, 0xA805),
    (0xA807, 0xA827), (0xA840, 0xA873), (0xA880, 0xA8C3), (0xA8C5, 0xA8C5),
    (0xA8F2, 0xA8F7), (0xA8FB, 0xA8FB), (0xA8FD, 0xA8FF), (0xA90A, 0xA92A),
    (0xA930, 0xA952), (0xA960, 0xA97C), (0xA980, 0xA9B2), (0xA9B4, 0xA9BF),
    (0xA9CF, 0xA9CF), (0xA9E0, 0xA9EF), (0xA9FA, 0xA9FE), (0xAA00, 0xAA36),
    (0xAA40, 0xAA4D), (0xAA60, 0xAA76), (0xAA7A, 0xAABE), (0xAAC0, 0xAAC0),
    (0xAAC2, 0xAAC2), (0xAADB, 0xAADD), (0xAAE0, 0xAAEF), (0xAAF2, 0xAAF5),
    (0xAB01, 0xAB06), (0xAB09, 0xAB0E), (0xAB11, 0xAB16), (0xAB20, 0xAB26),
    (0xAB28, 0xAB2E), (0xAB30, 0xAB5A), (0xAB5C, 0xAB69), (0xAB70, 0xABEA),
    (0xAC00, 0xD7A3), (0xD7B0, 0xD7C6), (0xD7CB, 0xD7FB), (0xF900, 0xFA6D),
    (0xFA70, 0xFAD9), (0xFB00, 0xFB06), (0xFB13, 0xFB17), (0xFB1D, 0xFB28),
    (0xFB2A, 0xFB36), (0xFB38, 0xFB3C), (0xFB3E, 0xFB3E), (0xFB40, 0xFB41),
    (0xFB43, 0xFB44), (0xFB46, 0xFBB1), (0xFBD3, 0xFD3D), (0xFD50, 0xFD8F),
    (0xFD92, 0xFDC7), (0xFDF0, 0xFDFB), (0xFE70, 0xFE74), (0xFE76, 0xFEFC),
    (0xFF21, 0xFF3A), (0xFF41, 0xFF5A), (0xFF66, 0xFFBE), (0xFFC2, 0xFFC7),
    (0xFFCA, 0xFFCF), (0xFFD2, 0xFFD7), (0xFFDA, 0xFFDC), (0x10000, 0x1000B),
    (0x1000D, 0x10026), (0x10028, 0x1003A), (0x1003C, 0x1003D), (0x1003F, 0x1004D),
    (0x10050, 0x1005D), (0x10080, 0x100FA), (0x10140, 0x10174), (0x10280, 0x1029C),
    (0x102A0, 0x102D0), (0x10300, 0x1031F), (0x1032D, 0x1034A), (0x10350, 0x1037A),
    (0x10380, 0x1039D), (0x103A0, 0x103C3), (0x103C8, 0x103CF), (0x103D1, 0x103D5),
    (0x10400, 0x1049D), (0x104B0, 0x104D3), (0x104D8, 0x104FB), (0x10500, 0x10527),
    (0x10530, 0x10563), (0x10600, 0x10736), (0x10740, 0x10755), (0x10760, 0x10767),
    (0x10800, 0x10805), (0x10808, 0x10808), (0x1080A, 0x10835), (0x10837, 0x10838),
    (0x1083C, 0x1083C), (0x1083F, 0x10855), (0x10860, 0x10876), (0x10880, 0x1089E),
    (0x108E0, 0x108F2), (0x108F4, 0x108F5), (0x10900, 0x10915), (0x10920, 0x10939),
    (0x10980, 0x109B7), (0x109BE, 0x109BF), (0x10A00, 0x10A03), (0x10A05, 0x10A06),
    (0x10A0C, 0x10A13), (0x10A15, 0x10A17), (0x10A19, 0x10A35), (0x10A60, 0x10A7C),
    (0x10A80, 0x10A9C), (0x10AC0, 0x10AC7), (0x10AC9, 0x10AE4), (0x10B00, 0x10B35),
    (0x10B40, 0x10B55), (0x10B60, 0x10B72), (0x10B80, 0x10B91), (0x10C00, 0x10C48),
    (0x10C80, 0x10CB2), (0x10CC0, 0x10CF2), (0x10D00, 0x10D27), (0x10E80, 0x10EA9),
    (0x10EAB, 0x10EAC), (0x10EB0, 0x10EB1), (0x10F00, 0x10F1C), (0x10F27, 0x10F27),
    (0x10F30, 0x10F45), (0x10FB0, 0x10FC4), (0x10FE0, 0x10FF6), (0x11000, 0x11045),
    (0x11082, 0x110B8), (0x110D0, 0x110E8), (0x11100, 0x11132), (0x11144, 0x11147),
    (0x11150, 0x11172), (0x11176, 0x11176), (0x11180, 0x111BF), (0x111C1, 0x111C4),
    (0x111CE, 0x111CF), (0x111DA, 0x111DA), (0x111DC, 0x111DC), (0x11200, 0x11211),
    (0x11213, 0x11234), (0x11237, 0x11237), (0x1123E, 0x1123E), (0x11280, 0x11286),
    (0x11288, 0x11288), (0x1128A, 0x1128D), (0x1128F, 0x1129D), (0x1129F, 0x112A8),
    (0x112B0, 0x112E8), (0x11300, 0x11303), (0x11305, 0x1130C), (0x1130F, 0x11310),
    (0x11313, 0x11328), (0x1132A, 0x11330), (0x11332, 0x11333), (0x11335, 0x11339),
    (0x1133D, 0x11344), (0x11347, 0x11348), (0x1134B, 0x1134C), (0x11350, 0x11350),
    (0x11357, 0x11357), (0x1135D, 0x11363), (0x11400, 0x11441), (0x11443, 0x11445),
    (0x11447, 0x1144A), (0x1145F, 0x11461), (0x11480, 0x114C1), (0x114C4, 0x114C5),
    (0x114C7, 0x114C7), (0x11580, 0x115B5), (0x115B8, 0x115BE), (0x115D8, 0x115DD),
    (0x11600, 0x1163E), (0x11640, 0x11640), (0x11644, 0x11644), (0x11680, 0x116B5),
    (0x116B8, 0x116B8), (0x11700, 0x1171A), (0x1171D, 0x1172A), (0x11800, 0x11838),
    (0x118A0, 0x118DF), (0x118FF, 0x11906), (0x11909, 0x11909), (0x1190C, 0x11913),
    (0x11915, 0x11916), (0x11918, 0x11935), (0x11937, 0x11938), (0x1193B, 0x1193C),
    (0x1193F, 0x11942), (0x119A0, 0x119A7), (0x119AA, 0x119D7), (0x119DA, 0x119DF),
    (0x119E1, 0x119E1), (0x119E3, 0x119E4), (0x11A00, 0x11A32), (0x11A35, 0x11A3E),
    (0x11A50, 0x11A97), (0x11A9D, 0x11A9D), (0x11AC0, 0x11AF8), (0x11C00, 0x11C08),
    (0x11C0A, 0x11C36), (0x11C38, 0x11C3E), (0x11C40, 0x11C40), (0x11C72, 0x11C8F),
    (0x11C92, 0x11CA7), (0x11CA9, 0x11CB6), (0x11D00, 0x11D06), (0x11D08, 0x11D09),
    (0x11D0B, 0x11D36), (0x11D3A, 0x11D3A), (0x11D3C, 0x11D3D), (0x11D3F, 0x11D41),
    (0x11D43, 0x11D43), (0x11D46, 0x11D47), (0x11D60, 0x11D65), (0x11D67, 0x11D68),
    (0x11D6A, 0x11D8E), (0x11D90, 0x11D91), (0x11D93, 0x11D96), (0x11D98, 0x11D98),
    (0x11EE0, 0x11EF6), (0x11FB0, 0x11FB0), (0x12000, 0x12399), (0x12400, 0x1246E),
    (0x12480, 0x12543), (0x13000, 0x1342E), (0x14400, 0x14646), (0x16800, 0x16A38),
    (0x16A40, 0x16A5E), (0x16AD0, 0x16AED), (0x16B00, 0x16B2F), (0x16B40, 0x16B43),
    (0x16B63, 0x16B77), (0x16B7D, 0x16B8F), (0x16E40, 0x16E7F), (0x16F00, 0x16F4A),
    (0x16F4F, 0x16F87), (0x16F8F, 0x16F9F), (0x16FE0, 0x16FE1), (0x16FE3, 0x16FE3),
    (0x16FF0, 0x16FF1), (0x17000, 0x187F7), (0x18800, 0x18CD5), (0x18D00, 0x18D08),
    (0x1B000, 0x1B11E), (0x1B150, 0x1B152), (0x1B164, 0x1B167), (0x1B170, 0x1B2FB),
    (0x1BC00, 0x1BC6A), (0x1BC70, 0x1BC7C), (0x1BC80, 0x1BC88), (0x1BC90, 0x1BC99),
    (0x1BC9E, 0x1BC9E), (0x1D400, 0x1D454), (0x1D456, 0x1D49C), (0x1D49E, 0x1D49F),
    (0x1D4A2, 0x1D4A2), (0x1D4A5, 0x1D4A6), (0x1D4A9, 0x1D4AC), (0x1D4AE, 0x1D4B9),
    (0x1D4BB, 0x1D4BB), (0x1D4BD, 0x1D4C3), (0x1D4C5, 0x1D505), (0x1D507, 0x1D50A),
    (0x1D50D, 0x1D514), (0x1D516, 0x1D51C), (0x1D51E, 0x1D539), (0x1D53B, 0x1D53E),
    (0x1D540, 0x1D544), (0x1D546, 0x1D546), (0x1D54A, 0x1D550), (0x1D552, 0x1D6A5),
    (0x1D6A8, 0x1D6C0), (0x1D6C2, 0x1D6DA), (0x1D6DC, 0x1D6FA), (0x1D6FC, 0x1D714),
    (0x1D716, 0x1D734), (0x1D736, 0x1D74E), (0x1D750, 0x1D76E), (0x1D770, 0x1D788),
    (0x1D78A, 0x1D7A8), (0x1D7AA, 0x1D7C2), (0x1D7C4, 0x1D7CB), (0x1E000, 0x1E006),
    (0x1E008, 0x1E018), (0x1E01B, 0x1E021), (0x1E023, 0x1E024), (0x1E026, 0x1E02A),
    (0x1E100, 0x1E12C), (0x1E137, 0x1E13D), (0x1E14E, 0x1E14E), (0x1E2C0, 0x1E2EB),
    (0x1E800, 0x1E8C4), (0x1E900, 0x1E943), (0x1E947, 0x1E947), (0x1E94B, 0x1E94B),
    (0x1EE00, 0x1EE03), (0x1EE05, 0x1EE1F), (0x1EE21, 0x1EE22), (0x1EE24, 0x1EE24),
    (0x1EE27, 0x1EE27), (0x1EE29, 0x1EE32), (0x1EE34, 0x1EE37), (0x1EE39, 0x1EE39),
    (0x1EE3B, 0x1EE3B), (0x1EE42, 0x1EE42), (0x1EE47, 0x1EE47), (0x1EE49, 0x1EE49),
    (0x1EE4B, 0x1EE4B), (0x1EE4D, 0x1EE4F), (0x1EE51, 0x1EE52), (0x1EE54, 0x1EE54),
    (0x1EE57, 0x1EE57), (0x1EE59, 0x1EE59), (0x1EE5B, 0x1EE5B), (0x1EE5D, 0x1EE5D),
    (0x1EE5F, 0x1EE5F), (0x1EE61, 0x1EE62), (0x1EE64, 0x1EE64), (0x1EE67, 0x1EE6A),
    (0x1EE6C, 0x1EE72), (0x1EE74, 0x1EE77), (0x1EE79, 0x1EE7C), (0x1EE7E, 0x1EE7E),
    (0x1EE80, 0x1EE89), (0x1EE8B, 0x1EE9B), (0x1EEA1, 0x1EEA3), (0x1EEA5, 0x1EEA9),
    (0x1EEAB, 0x1EEBB), (0x1F130, 0x1F149), (0x1F150, 0x1F169), (0x1F170, 0x1F189),
    (0x20000, 0x2A6DD), (0x2A700, 0x2B734), (0x2B740, 0x2B81D), (0x2B820, 0x2CEA1),
    (0x2CEB0, 0x2EBE0), (0x2F800, 0x2FA1D), (0x30000, 0x3134A),
];
/// `[[:graph:]]` (682 ranges).
#[rustfmt::skip]
pub(crate) const PERL_GRAPH: &[(u32, u32)] = &[
    (0x21, 0x7E), (0xA1, 0x377), (0x37A, 0x37F), (0x384, 0x38A),
    (0x38C, 0x38C), (0x38E, 0x3A1), (0x3A3, 0x52F), (0x531, 0x556),
    (0x559, 0x58A), (0x58D, 0x58F), (0x591, 0x5C7), (0x5D0, 0x5EA),
    (0x5EF, 0x5F4), (0x600, 0x61C), (0x61E, 0x70D), (0x70F, 0x74A),
    (0x74D, 0x7B1), (0x7C0, 0x7FA), (0x7FD, 0x82D), (0x830, 0x83E),
    (0x840, 0x85B), (0x85E, 0x85E), (0x860, 0x86A), (0x8A0, 0x8B4),
    (0x8B6, 0x8C7), (0x8D3, 0x983), (0x985, 0x98C), (0x98F, 0x990),
    (0x993, 0x9A8), (0x9AA, 0x9B0), (0x9B2, 0x9B2), (0x9B6, 0x9B9),
    (0x9BC, 0x9C4), (0x9C7, 0x9C8), (0x9CB, 0x9CE), (0x9D7, 0x9D7),
    (0x9DC, 0x9DD), (0x9DF, 0x9E3), (0x9E6, 0x9FE), (0xA01, 0xA03),
    (0xA05, 0xA0A), (0xA0F, 0xA10), (0xA13, 0xA28), (0xA2A, 0xA30),
    (0xA32, 0xA33), (0xA35, 0xA36), (0xA38, 0xA39), (0xA3C, 0xA3C),
    (0xA3E, 0xA42), (0xA47, 0xA48), (0xA4B, 0xA4D), (0xA51, 0xA51),
    (0xA59, 0xA5C), (0xA5E, 0xA5E), (0xA66, 0xA76), (0xA81, 0xA83),
    (0xA85, 0xA8D), (0xA8F, 0xA91), (0xA93, 0xAA8), (0xAAA, 0xAB0),
    (0xAB2, 0xAB3), (0xAB5, 0xAB9), (0xABC, 0xAC5), (0xAC7, 0xAC9),
    (0xACB, 0xACD), (0xAD0, 0xAD0), (0xAE0, 0xAE3), (0xAE6, 0xAF1),
    (0xAF9, 0xAFF), (0xB01, 0xB03), (0xB05, 0xB0C), (0xB0F, 0xB10),
    (0xB13, 0xB28), (0xB2A, 0xB30), (0xB32, 0xB33), (0xB35, 0xB39),
    (0xB3C, 0xB44), (0xB47, 0xB48), (0xB4B, 0xB4D), (0xB55, 0xB57),
    (0xB5C, 0xB5D), (0xB5F, 0xB63), (0xB66, 0xB77), (0xB82, 0xB83),
    (0xB85, 0xB8A), (0xB8E, 0xB90), (0xB92, 0xB95), (0xB99, 0xB9A),
    (0xB9C, 0xB9C), (0xB9E, 0xB9F), (0xBA3, 0xBA4), (0xBA8, 0xBAA),
    (0xBAE, 0xBB9), (0xBBE, 0xBC2), (0xBC6, 0xBC8), (0xBCA, 0xBCD),
    (0xBD0, 0xBD0), (0xBD7, 0xBD7), (0xBE6, 0xBFA), (0xC00, 0xC0C),
    (0xC0E, 0xC10), (0xC12, 0xC28), (0xC2A, 0xC39), (0xC3D, 0xC44),
    (0xC46, 0xC48), (0xC4A, 0xC4D), (0xC55, 0xC56), (0xC58, 0xC5A),
    (0xC60, 0xC63), (0xC66, 0xC6F), (0xC77, 0xC8C), (0xC8E, 0xC90),
    (0xC92, 0xCA8), (0xCAA, 0xCB3), (0xCB5, 0xCB9), (0xCBC, 0xCC4),
    (0xCC6, 0xCC8), (0xCCA, 0xCCD), (0xCD5, 0xCD6), (0xCDE, 0xCDE),
    (0xCE0, 0xCE3), (0xCE6, 0xCEF), (0xCF1, 0xCF2), (0xD00, 0xD0C),
    (0xD0E, 0xD10), (0xD12, 0xD44), (0xD46, 0xD48), (0xD4A, 0xD4F),
    (0xD54, 0xD63), (0xD66, 0xD7F), (0xD81, 0xD83), (0xD85, 0xD96),
    (0xD9A, 0xDB1), (0xDB3, 0xDBB), (0xDBD, 0xDBD), (0xDC0, 0xDC6),
    (0xDCA, 0xDCA), (0xDCF, 0xDD4), (0xDD6, 0xDD6), (0xDD8, 0xDDF),
    (0xDE6, 0xDEF), (0xDF2, 0xDF4), (0xE01, 0xE3A), (0xE3F, 0xE5B),
    (0xE81, 0xE82), (0xE84, 0xE84), (0xE86, 0xE8A), (0xE8C, 0xEA3),
    (0xEA5, 0xEA5), (0xEA7, 0xEBD), (0xEC0, 0xEC4), (0xEC6, 0xEC6),
    (0xEC8, 0xECD), (0xED0, 0xED9), (0xEDC, 0xEDF), (0xF00, 0xF47),
    (0xF49, 0xF6C), (0xF71, 0xF97), (0xF99, 0xFBC), (0xFBE, 0xFCC),
    (0xFCE, 0xFDA), (0x1000, 0x10C5), (0x10C7, 0x10C7), (0x10CD, 0x10CD),
    (0x10D0, 0x1248), (0x124A, 0x124D), (0x1250, 0x1256), (0x1258, 0x1258),
    (0x125A, 0x125D), (0x1260, 0x1288), (0x128A, 0x128D), (0x1290, 0x12B0),
    (0x12B2, 0x12B5), (0x12B8, 0x12BE), (0x12C0, 0x12C0), (0x12C2, 0x12C5),
    (0x12C8, 0x12D6), (0x12D8, 0x1310), (0x1312, 0x1315), (0x1318, 0x135A),
    (0x135D, 0x137C), (0x1380, 0x1399), (0x13A0, 0x13F5), (0x13F8, 0x13FD),
    (0x1400, 0x167F), (0x1681, 0x169C), (0x16A0, 0x16F8), (0x1700, 0x170C),
    (0x170E, 0x1714), (0x1720, 0x1736), (0x1740, 0x1753), (0x1760, 0x176C),
    (0x176E, 0x1770), (0x1772, 0x1773), (0x1780, 0x17DD), (0x17E0, 0x17E9),
    (0x17F0, 0x17F9), (0x1800, 0x180E), (0x1810, 0x1819), (0x1820, 0x1878),
    (0x1880, 0x18AA), (0x18B0, 0x18F5), (0x1900, 0x191E), (0x1920, 0x192B),
    (0x1930, 0x193B), (0x1940, 0x1940), (0x1944, 0x196D), (0x1970, 0x1974),
    (0x1980, 0x19AB), (0x19B0, 0x19C9), (0x19D0, 0x19DA), (0x19DE, 0x1A1B),
    (0x1A1E, 0x1A5E), (0x1A60, 0x1A7C), (0x1A7F, 0x1A89), (0x1A90, 0x1A99),
    (0x1AA0, 0x1AAD), (0x1AB0, 0x1AC0), (0x1B00, 0x1B4B), (0x1B50, 0x1B7C),
    (0x1B80, 0x1BF3), (0x1BFC, 0x1C37), (0x1C3B, 0x1C49), (0x1C4D, 0x1C88),
    (0x1C90, 0x1CBA), (0x1CBD, 0x1CC7), (0x1CD0, 0x1CFA), (0x1D00, 0x1DF9),
    (0x1DFB, 0x1F15), (0x1F18, 0x1F1D), (0x1F20, 0x1F45), (0x1F48, 0x1F4D),
    (0x1F50, 0x1F57), (0x1F59, 0x1F59), (0x1F5B, 0x1F5B), (0x1F5D, 0x1F5D),
    (0x1F5F, 0x1F7D), (0x1F80, 0x1FB4), (0x1FB6, 0x1FC4), (0x1FC6, 0x1FD3),
    (0x1FD6, 0x1FDB), (0x1FDD, 0x1FEF), (0x1FF2, 0x1FF4), (0x1FF6, 0x1FFE),
    (0x200B, 0x2027), (0x202A, 0x202E), (0x2030, 0x205E), (0x2060, 0x2064),
    (0x2066, 0x2071), (0x2074, 0x208E), (0x2090, 0x209C), (0x20A0, 0x20BF),
    (0x20D0, 0x20F0), (0x2100, 0x218B), (0x2190, 0x2426), (0x2440, 0x244A),
    (0x2460, 0x2B73), (0x2B76, 0x2B95), (0x2B97, 0x2C2E), (0x2C30, 0x2C5E),
    (0x2C60, 0x2CF3), (0x2CF9, 0x2D25), (0x2D27, 0x2D27), (0x2D2D, 0x2D2D),
    (0x2D30, 0x2D67), (0x2D6F, 0x2D70), (0x2D7F, 0x2D96), (0x2DA0, 0x2DA6),
    (0x2DA8, 0x2DAE), (0x2DB0, 0x2DB6), (0x2DB8, 0x2DBE), (0x2DC0, 0x2DC6),
    (0x2DC8, 0x2DCE), (0x2DD0, 0x2DD6), (0x2DD8, 0x2DDE), (0x2DE0, 0x2E52),
    (0x2E80, 0x2E99), (0x2E9B, 0x2EF3), (0x2F00, 0x2FD5), (0x2FF0, 0x2FFB),
    (0x3001, 0x303F), (0x3041, 0x3096), (0x3099, 0x30FF), (0x3105, 0x312F),
    (0x3131, 0x318E), (0x3190, 0x31E3), (0x31F0, 0x321E), (0x3220, 0x9FFC),
    (0xA000, 0xA48C), (0xA490, 0xA4C6), (0xA4D0, 0xA62B), (0xA640, 0xA6F7),
    (0xA700, 0xA7BF), (0xA7C2, 0xA7CA), (0xA7F5, 0xA82C), (0xA830, 0xA839),
    (0xA840, 0xA877), (0xA880, 0xA8C5), (0xA8CE, 0xA8D9), (0xA8E0, 0xA953),
    (0xA95F, 0xA97C), (0xA980, 0xA9CD), (0xA9CF, 0xA9D9), (0xA9DE, 0xA9FE),
    (0xAA00, 0xAA36), (0xAA40, 0xAA4D), (0xAA50, 0xAA59), (0xAA5C, 0xAAC2),
    (0xAADB, 0xAAF6), (0xAB01, 0xAB06), (0xAB09, 0xAB0E), (0xAB11, 0xAB16),
    (0xAB20, 0xAB26), (0xAB28, 0xAB2E), (0xAB30, 0xAB6B), (0xAB70, 0xABED),
    (0xABF0, 0xABF9), (0xAC00, 0xD7A3), (0xD7B0, 0xD7C6), (0xD7CB, 0xD7FB),
    (0xE000, 0xFA6D), (0xFA70, 0xFAD9), (0xFB00, 0xFB06), (0xFB13, 0xFB17),
    (0xFB1D, 0xFB36), (0xFB38, 0xFB3C), (0xFB3E, 0xFB3E), (0xFB40, 0xFB41),
    (0xFB43, 0xFB44), (0xFB46, 0xFBC1), (0xFBD3, 0xFD3F), (0xFD50, 0xFD8F),
    (0xFD92, 0xFDC7), (0xFDF0, 0xFDFD), (0xFE00, 0xFE19), (0xFE20, 0xFE52),
    (0xFE54, 0xFE66), (0xFE68, 0xFE6B), (0xFE70, 0xFE74), (0xFE76, 0xFEFC),
    (0xFEFF, 0xFEFF), (0xFF01, 0xFFBE), (0xFFC2, 0xFFC7), (0xFFCA, 0xFFCF),
    (0xFFD2, 0xFFD7), (0xFFDA, 0xFFDC), (0xFFE0, 0xFFE6), (0xFFE8, 0xFFEE),
    (0xFFF9, 0xFFFD), (0x10000, 0x1000B), (0x1000D, 0x10026), (0x10028, 0x1003A),
    (0x1003C, 0x1003D), (0x1003F, 0x1004D), (0x10050, 0x1005D), (0x10080, 0x100FA),
    (0x10100, 0x10102), (0x10107, 0x10133), (0x10137, 0x1018E), (0x10190, 0x1019C),
    (0x101A0, 0x101A0), (0x101D0, 0x101FD), (0x10280, 0x1029C), (0x102A0, 0x102D0),
    (0x102E0, 0x102FB), (0x10300, 0x10323), (0x1032D, 0x1034A), (0x10350, 0x1037A),
    (0x10380, 0x1039D), (0x1039F, 0x103C3), (0x103C8, 0x103D5), (0x10400, 0x1049D),
    (0x104A0, 0x104A9), (0x104B0, 0x104D3), (0x104D8, 0x104FB), (0x10500, 0x10527),
    (0x10530, 0x10563), (0x1056F, 0x1056F), (0x10600, 0x10736), (0x10740, 0x10755),
    (0x10760, 0x10767), (0x10800, 0x10805), (0x10808, 0x10808), (0x1080A, 0x10835),
    (0x10837, 0x10838), (0x1083C, 0x1083C), (0x1083F, 0x10855), (0x10857, 0x1089E),
    (0x108A7, 0x108AF), (0x108E0, 0x108F2), (0x108F4, 0x108F5), (0x108FB, 0x1091B),
    (0x1091F, 0x10939), (0x1093F, 0x1093F), (0x10980, 0x109B7), (0x109BC, 0x109CF),
    (0x109D2, 0x10A03), (0x10A05, 0x10A06), (0x10A0C, 0x10A13), (0x10A15, 0x10A17),
    (0x10A19, 0x10A35), (0x10A38, 0x10A3A), (0x10A3F, 0x10A48), (0x10A50, 0x10A58),
    (0x10A60, 0x10A9F), (0x10AC0, 0x10AE6), (0x10AEB, 0x10AF6), (0x10B00, 0x10B35),
    (0x10B39, 0x10B55), (0x10B58, 0x10B72), (0x10B78, 0x10B91), (0x10B99, 0x10B9C),
    (0x10BA9, 0x10BAF), (0x10C00, 0x10C48), (0x10C80, 0x10CB2), (0x10CC0, 0x10CF2),
    (0x10CFA, 0x10D27), (0x10D30, 0x10D39), (0x10E60, 0x10E7E), (0x10E80, 0x10EA9),
    (0x10EAB, 0x10EAD), (0x10EB0, 0x10EB1), (0x10F00, 0x10F27), (0x10F30, 0x10F59),
    (0x10FB0, 0x10FCB), (0x10FE0, 0x10FF6), (0x11000, 0x1104D), (0x11052, 0x1106F),
    (0x1107F, 0x110C1), (0x110CD, 0x110CD), (0x110D0, 0x110E8), (0x110F0, 0x110F9),
    (0x11100, 0x11134), (0x11136, 0x11147), (0x11150, 0x11176), (0x11180, 0x111DF),
    (0x111E1, 0x111F4), (0x11200, 0x11211), (0x11213, 0x1123E), (0x11280, 0x11286),
    (0x11288, 0x11288), (0x1128A, 0x1128D), (0x1128F, 0x1129D), (0x1129F, 0x112A9),
    (0x112B0, 0x112EA), (0x112F0, 0x112F9), (0x11300, 0x11303), (0x11305, 0x1130C),
    (0x1130F, 0x11310), (0x11313, 0x11328), (0x1132A, 0x11330), (0x11332, 0x11333),
    (0x11335, 0x11339), (0x1133B, 0x11344), (0x11347, 0x11348), (0x1134B, 0x1134D),
    (0x11350, 0x11350), (0x11357, 0x11357), (0x1135D, 0x11363), (0x11366, 0x1136C),
    (0x11370, 0x11374), (0x11400, 0x1145B), (0x1145D, 0x11461), (0x11480, 0x114C7),
    (0x114D0, 0x114D9), (0x11580, 0x115B5), (0x115B8, 0x115DD), (0x11600, 0x11644),
    (0x11650, 0x11659), (0x11660, 0x1166C), (0x11680, 0x116B8), (0x116C0, 0x116C9),
    (0x11700, 0x1171A), (0x1171D, 0x1172B), (0x11730, 0x1173F), (0x11800, 0x1183B),
    (0x118A0, 0x118F2), (0x118FF, 0x11906), (0x11909, 0x11909), (0x1190C, 0x11913),
    (0x11915, 0x11916), (0x11918, 0x11935), (0x11937, 0x11938), (0x1193B, 0x11946),
    (0x11950, 0x11959), (0x119A0, 0x119A7), (0x119AA, 0x119D7), (0x119DA, 0x119E4),
    (0x11A00, 0x11A47), (0x11A50, 0x11AA2), (0x11AC0, 0x11AF8), (0x11C00, 0x11C08),
    (0x11C0A, 0x11C36), (0x11C38, 0x11C45), (0x11C50, 0x11C6C), (0x11C70, 0x11C8F),
    (0x11C92, 0x11CA7), (0x11CA9, 0x11CB6), (0x11D00, 0x11D06), (0x11D08, 0x11D09),
    (0x11D0B, 0x11D36), (0x11D3A, 0x11D3A), (0x11D3C, 0x11D3D), (0x11D3F, 0x11D47),
    (0x11D50, 0x11D59), (0x11D60, 0x11D65), (0x11D67, 0x11D68), (0x11D6A, 0x11D8E),
    (0x11D90, 0x11D91), (0x11D93, 0x11D98), (0x11DA0, 0x11DA9), (0x11EE0, 0x11EF8),
    (0x11FB0, 0x11FB0), (0x11FC0, 0x11FF1), (0x11FFF, 0x12399), (0x12400, 0x1246E),
    (0x12470, 0x12474), (0x12480, 0x12543), (0x13000, 0x1342E), (0x13430, 0x13438),
    (0x14400, 0x14646), (0x16800, 0x16A38), (0x16A40, 0x16A5E), (0x16A60, 0x16A69),
    (0x16A6E, 0x16A6F), (0x16AD0, 0x16AED), (0x16AF0, 0x16AF5), (0x16B00, 0x16B45),
    (0x16B50, 0x16B59), (0x16B5B, 0x16B61), (0x16B63, 0x16B77), (0x16B7D, 0x16B8F),
    (0x16E40, 0x16E9A), (0x16F00, 0x16F4A), (0x16F4F, 0x16F87), (0x16F8F, 0x16F9F),
    (0x16FE0, 0x16FE4), (0x16FF0, 0x16FF1), (0x17000, 0x187F7), (0x18800, 0x18CD5),
    (0x18D00, 0x18D08), (0x1B000, 0x1B11E), (0x1B150, 0x1B152), (0x1B164, 0x1B167),
    (0x1B170, 0x1B2FB), (0x1BC00, 0x1BC6A), (0x1BC70, 0x1BC7C), (0x1BC80, 0x1BC88),
    (0x1BC90, 0x1BC99), (0x1BC9C, 0x1BCA3), (0x1D000, 0x1D0F5), (0x1D100, 0x1D126),
    (0x1D129, 0x1D1E8), (0x1D200, 0x1D245), (0x1D2E0, 0x1D2F3), (0x1D300, 0x1D356),
    (0x1D360, 0x1D378), (0x1D400, 0x1D454), (0x1D456, 0x1D49C), (0x1D49E, 0x1D49F),
    (0x1D4A2, 0x1D4A2), (0x1D4A5, 0x1D4A6), (0x1D4A9, 0x1D4AC), (0x1D4AE, 0x1D4B9),
    (0x1D4BB, 0x1D4BB), (0x1D4BD, 0x1D4C3), (0x1D4C5, 0x1D505), (0x1D507, 0x1D50A),
    (0x1D50D, 0x1D514), (0x1D516, 0x1D51C), (0x1D51E, 0x1D539), (0x1D53B, 0x1D53E),
    (0x1D540, 0x1D544), (0x1D546, 0x1D546), (0x1D54A, 0x1D550), (0x1D552, 0x1D6A5),
    (0x1D6A8, 0x1D7CB), (0x1D7CE, 0x1DA8B), (0x1DA9B, 0x1DA9F), (0x1DAA1, 0x1DAAF),
    (0x1E000, 0x1E006), (0x1E008, 0x1E018), (0x1E01B, 0x1E021), (0x1E023, 0x1E024),
    (0x1E026, 0x1E02A), (0x1E100, 0x1E12C), (0x1E130, 0x1E13D), (0x1E140, 0x1E149),
    (0x1E14E, 0x1E14F), (0x1E2C0, 0x1E2F9), (0x1E2FF, 0x1E2FF), (0x1E800, 0x1E8C4),
    (0x1E8C7, 0x1E8D6), (0x1E900, 0x1E94B), (0x1E950, 0x1E959), (0x1E95E, 0x1E95F),
    (0x1EC71, 0x1ECB4), (0x1ED01, 0x1ED3D), (0x1EE00, 0x1EE03), (0x1EE05, 0x1EE1F),
    (0x1EE21, 0x1EE22), (0x1EE24, 0x1EE24), (0x1EE27, 0x1EE27), (0x1EE29, 0x1EE32),
    (0x1EE34, 0x1EE37), (0x1EE39, 0x1EE39), (0x1EE3B, 0x1EE3B), (0x1EE42, 0x1EE42),
    (0x1EE47, 0x1EE47), (0x1EE49, 0x1EE49), (0x1EE4B, 0x1EE4B), (0x1EE4D, 0x1EE4F),
    (0x1EE51, 0x1EE52), (0x1EE54, 0x1EE54), (0x1EE57, 0x1EE57), (0x1EE59, 0x1EE59),
    (0x1EE5B, 0x1EE5B), (0x1EE5D, 0x1EE5D), (0x1EE5F, 0x1EE5F), (0x1EE61, 0x1EE62),
    (0x1EE64, 0x1EE64), (0x1EE67, 0x1EE6A), (0x1EE6C, 0x1EE72), (0x1EE74, 0x1EE77),
    (0x1EE79, 0x1EE7C), (0x1EE7E, 0x1EE7E), (0x1EE80, 0x1EE89), (0x1EE8B, 0x1EE9B),
    (0x1EEA1, 0x1EEA3), (0x1EEA5, 0x1EEA9), (0x1EEAB, 0x1EEBB), (0x1EEF0, 0x1EEF1),
    (0x1F000, 0x1F02B), (0x1F030, 0x1F093), (0x1F0A0, 0x1F0AE), (0x1F0B1, 0x1F0BF),
    (0x1F0C1, 0x1F0CF), (0x1F0D1, 0x1F0F5), (0x1F100, 0x1F1AD), (0x1F1E6, 0x1F202),
    (0x1F210, 0x1F23B), (0x1F240, 0x1F248), (0x1F250, 0x1F251), (0x1F260, 0x1F265),
    (0x1F300, 0x1F6D7), (0x1F6E0, 0x1F6EC), (0x1F6F0, 0x1F6FC), (0x1F700, 0x1F773),
    (0x1F780, 0x1F7D8), (0x1F7E0, 0x1F7EB), (0x1F800, 0x1F80B), (0x1F810, 0x1F847),
    (0x1F850, 0x1F859), (0x1F860, 0x1F887), (0x1F890, 0x1F8AD), (0x1F8B0, 0x1F8B1),
    (0x1F900, 0x1F978), (0x1F97A, 0x1F9CB), (0x1F9CD, 0x1FA53), (0x1FA60, 0x1FA6D),
    (0x1FA70, 0x1FA74), (0x1FA78, 0x1FA7A), (0x1FA80, 0x1FA86), (0x1FA90, 0x1FAA8),
    (0x1FAB0, 0x1FAB6), (0x1FAC0, 0x1FAC2), (0x1FAD0, 0x1FAD6), (0x1FB00, 0x1FB92),
    (0x1FB94, 0x1FBCA), (0x1FBF0, 0x1FBF9), (0x20000, 0x2A6DD), (0x2A700, 0x2B734),
    (0x2B740, 0x2B81D), (0x2B820, 0x2CEA1), (0x2CEB0, 0x2EBE0), (0x2F800, 0x2FA1D),
    (0x30000, 0x3134A), (0xE0001, 0xE0001), (0xE0020, 0xE007F), (0xE0100, 0xE01EF),
    (0xF0000, 0xFFFFD), (0x100000, 0x10FFFD),
];
/// `[[:punct:]]` (180 ranges).
#[rustfmt::skip]
pub(crate) const PERL_PUNCT: &[(u32, u32)] = &[
    (0x21, 0x2F), (0x3A, 0x40), (0x5B, 0x60), (0x7B, 0x7E),
    (0xA1, 0xA1), (0xA7, 0xA7), (0xAB, 0xAB), (0xB6, 0xB7),
    (0xBB, 0xBB), (0xBF, 0xBF), (0x37E, 0x37E), (0x387, 0x387),
    (0x55A, 0x55F), (0x589, 0x58A), (0x5BE, 0x5BE), (0x5C0, 0x5C0),
    (0x5C3, 0x5C3), (0x5C6, 0x5C6), (0x5F3, 0x5F4), (0x609, 0x60A),
    (0x60C, 0x60D), (0x61B, 0x61B), (0x61E, 0x61F), (0x66A, 0x66D),
    (0x6D4, 0x6D4), (0x700, 0x70D), (0x7F7, 0x7F9), (0x830, 0x83E),
    (0x85E, 0x85E), (0x964, 0x965), (0x970, 0x970), (0x9FD, 0x9FD),
    (0xA76, 0xA76), (0xAF0, 0xAF0), (0xC77, 0xC77), (0xC84, 0xC84),
    (0xDF4, 0xDF4), (0xE4F, 0xE4F), (0xE5A, 0xE5B), (0xF04, 0xF12),
    (0xF14, 0xF14), (0xF3A, 0xF3D), (0xF85, 0xF85), (0xFD0, 0xFD4),
    (0xFD9, 0xFDA), (0x104A, 0x104F), (0x10FB, 0x10FB), (0x1360, 0x1368),
    (0x1400, 0x1400), (0x166E, 0x166E), (0x169B, 0x169C), (0x16EB, 0x16ED),
    (0x1735, 0x1736), (0x17D4, 0x17D6), (0x17D8, 0x17DA), (0x1800, 0x180A),
    (0x1944, 0x1945), (0x1A1E, 0x1A1F), (0x1AA0, 0x1AA6), (0x1AA8, 0x1AAD),
    (0x1B5A, 0x1B60), (0x1BFC, 0x1BFF), (0x1C3B, 0x1C3F), (0x1C7E, 0x1C7F),
    (0x1CC0, 0x1CC7), (0x1CD3, 0x1CD3), (0x2010, 0x2027), (0x2030, 0x2043),
    (0x2045, 0x2051), (0x2053, 0x205E), (0x207D, 0x207E), (0x208D, 0x208E),
    (0x2308, 0x230B), (0x2329, 0x232A), (0x2768, 0x2775), (0x27C5, 0x27C6),
    (0x27E6, 0x27EF), (0x2983, 0x2998), (0x29D8, 0x29DB), (0x29FC, 0x29FD),
    (0x2CF9, 0x2CFC), (0x2CFE, 0x2CFF), (0x2D70, 0x2D70), (0x2E00, 0x2E2E),
    (0x2E30, 0x2E4F), (0x2E52, 0x2E52), (0x3001, 0x3003), (0x3008, 0x3011),
    (0x3014, 0x301F), (0x3030, 0x3030), (0x303D, 0x303D), (0x30A0, 0x30A0),
    (0x30FB, 0x30FB), (0xA4FE, 0xA4FF), (0xA60D, 0xA60F), (0xA673, 0xA673),
    (0xA67E, 0xA67E), (0xA6F2, 0xA6F7), (0xA874, 0xA877), (0xA8CE, 0xA8CF),
    (0xA8F8, 0xA8FA), (0xA8FC, 0xA8FC), (0xA92E, 0xA92F), (0xA95F, 0xA95F),
    (0xA9C1, 0xA9CD), (0xA9DE, 0xA9DF), (0xAA5C, 0xAA5F), (0xAADE, 0xAADF),
    (0xAAF0, 0xAAF1), (0xABEB, 0xABEB), (0xFD3E, 0xFD3F), (0xFE10, 0xFE19),
    (0xFE30, 0xFE52), (0xFE54, 0xFE61), (0xFE63, 0xFE63), (0xFE68, 0xFE68),
    (0xFE6A, 0xFE6B), (0xFF01, 0xFF03), (0xFF05, 0xFF0A), (0xFF0C, 0xFF0F),
    (0xFF1A, 0xFF1B), (0xFF1F, 0xFF20), (0xFF3B, 0xFF3D), (0xFF3F, 0xFF3F),
    (0xFF5B, 0xFF5B), (0xFF5D, 0xFF5D), (0xFF5F, 0xFF65), (0x10100, 0x10102),
    (0x1039F, 0x1039F), (0x103D0, 0x103D0), (0x1056F, 0x1056F), (0x10857, 0x10857),
    (0x1091F, 0x1091F), (0x1093F, 0x1093F), (0x10A50, 0x10A58), (0x10A7F, 0x10A7F),
    (0x10AF0, 0x10AF6), (0x10B39, 0x10B3F), (0x10B99, 0x10B9C), (0x10EAD, 0x10EAD),
    (0x10F55, 0x10F59), (0x11047, 0x1104D), (0x110BB, 0x110BC), (0x110BE, 0x110C1),
    (0x11140, 0x11143), (0x11174, 0x11175), (0x111C5, 0x111C8), (0x111CD, 0x111CD),
    (0x111DB, 0x111DB), (0x111DD, 0x111DF), (0x11238, 0x1123D), (0x112A9, 0x112A9),
    (0x1144B, 0x1144F), (0x1145A, 0x1145B), (0x1145D, 0x1145D), (0x114C6, 0x114C6),
    (0x115C1, 0x115D7), (0x11641, 0x11643), (0x11660, 0x1166C), (0x1173C, 0x1173E),
    (0x1183B, 0x1183B), (0x11944, 0x11946), (0x119E2, 0x119E2), (0x11A3F, 0x11A46),
    (0x11A9A, 0x11A9C), (0x11A9E, 0x11AA2), (0x11C41, 0x11C45), (0x11C70, 0x11C71),
    (0x11EF7, 0x11EF8), (0x11FFF, 0x11FFF), (0x12470, 0x12474), (0x16A6E, 0x16A6F),
    (0x16AF5, 0x16AF5), (0x16B37, 0x16B3B), (0x16B44, 0x16B44), (0x16E97, 0x16E9A),
    (0x16FE2, 0x16FE2), (0x1BC9F, 0x1BC9F), (0x1DA87, 0x1DA8B), (0x1E95E, 0x1E95F),
];
/// `[[:upper:]]` (643 ranges).
#[rustfmt::skip]
pub(crate) const PERL_UPPER: &[(u32, u32)] = &[
    (0x41, 0x5A), (0xC0, 0xD6), (0xD8, 0xDE), (0x100, 0x100),
    (0x102, 0x102), (0x104, 0x104), (0x106, 0x106), (0x108, 0x108),
    (0x10A, 0x10A), (0x10C, 0x10C), (0x10E, 0x10E), (0x110, 0x110),
    (0x112, 0x112), (0x114, 0x114), (0x116, 0x116), (0x118, 0x118),
    (0x11A, 0x11A), (0x11C, 0x11C), (0x11E, 0x11E), (0x120, 0x120),
    (0x122, 0x122), (0x124, 0x124), (0x126, 0x126), (0x128, 0x128),
    (0x12A, 0x12A), (0x12C, 0x12C), (0x12E, 0x12E), (0x130, 0x130),
    (0x132, 0x132), (0x134, 0x134), (0x136, 0x136), (0x139, 0x139),
    (0x13B, 0x13B), (0x13D, 0x13D), (0x13F, 0x13F), (0x141, 0x141),
    (0x143, 0x143), (0x145, 0x145), (0x147, 0x147), (0x14A, 0x14A),
    (0x14C, 0x14C), (0x14E, 0x14E), (0x150, 0x150), (0x152, 0x152),
    (0x154, 0x154), (0x156, 0x156), (0x158, 0x158), (0x15A, 0x15A),
    (0x15C, 0x15C), (0x15E, 0x15E), (0x160, 0x160), (0x162, 0x162),
    (0x164, 0x164), (0x166, 0x166), (0x168, 0x168), (0x16A, 0x16A),
    (0x16C, 0x16C), (0x16E, 0x16E), (0x170, 0x170), (0x172, 0x172),
    (0x174, 0x174), (0x176, 0x176), (0x178, 0x179), (0x17B, 0x17B),
    (0x17D, 0x17D), (0x181, 0x182), (0x184, 0x184), (0x186, 0x187),
    (0x189, 0x18B), (0x18E, 0x191), (0x193, 0x194), (0x196, 0x198),
    (0x19C, 0x19D), (0x19F, 0x1A0), (0x1A2, 0x1A2), (0x1A4, 0x1A4),
    (0x1A6, 0x1A7), (0x1A9, 0x1A9), (0x1AC, 0x1AC), (0x1AE, 0x1AF),
    (0x1B1, 0x1B3), (0x1B5, 0x1B5), (0x1B7, 0x1B8), (0x1BC, 0x1BC),
    (0x1C4, 0x1C4), (0x1C7, 0x1C7), (0x1CA, 0x1CA), (0x1CD, 0x1CD),
    (0x1CF, 0x1CF), (0x1D1, 0x1D1), (0x1D3, 0x1D3), (0x1D5, 0x1D5),
    (0x1D7, 0x1D7), (0x1D9, 0x1D9), (0x1DB, 0x1DB), (0x1DE, 0x1DE),
    (0x1E0, 0x1E0), (0x1E2, 0x1E2), (0x1E4, 0x1E4), (0x1E6, 0x1E6),
    (0x1E8, 0x1E8), (0x1EA, 0x1EA), (0x1EC, 0x1EC), (0x1EE, 0x1EE),
    (0x1F1, 0x1F1), (0x1F4, 0x1F4), (0x1F6, 0x1F8), (0x1FA, 0x1FA),
    (0x1FC, 0x1FC), (0x1FE, 0x1FE), (0x200, 0x200), (0x202, 0x202),
    (0x204, 0x204), (0x206, 0x206), (0x208, 0x208), (0x20A, 0x20A),
    (0x20C, 0x20C), (0x20E, 0x20E), (0x210, 0x210), (0x212, 0x212),
    (0x214, 0x214), (0x216, 0x216), (0x218, 0x218), (0x21A, 0x21A),
    (0x21C, 0x21C), (0x21E, 0x21E), (0x220, 0x220), (0x222, 0x222),
    (0x224, 0x224), (0x226, 0x226), (0x228, 0x228), (0x22A, 0x22A),
    (0x22C, 0x22C), (0x22E, 0x22E), (0x230, 0x230), (0x232, 0x232),
    (0x23A, 0x23B), (0x23D, 0x23E), (0x241, 0x241), (0x243, 0x246),
    (0x248, 0x248), (0x24A, 0x24A), (0x24C, 0x24C), (0x24E, 0x24E),
    (0x370, 0x370), (0x372, 0x372), (0x376, 0x376), (0x37F, 0x37F),
    (0x386, 0x386), (0x388, 0x38A), (0x38C, 0x38C), (0x38E, 0x38F),
    (0x391, 0x3A1), (0x3A3, 0x3AB), (0x3CF, 0x3CF), (0x3D2, 0x3D4),
    (0x3D8, 0x3D8), (0x3DA, 0x3DA), (0x3DC, 0x3DC), (0x3DE, 0x3DE),
    (0x3E0, 0x3E0), (0x3E2, 0x3E2), (0x3E4, 0x3E4), (0x3E6, 0x3E6),
    (0x3E8, 0x3E8), (0x3EA, 0x3EA), (0x3EC, 0x3EC), (0x3EE, 0x3EE),
    (0x3F4, 0x3F4), (0x3F7, 0x3F7), (0x3F9, 0x3FA), (0x3FD, 0x42F),
    (0x460, 0x460), (0x462, 0x462), (0x464, 0x464), (0x466, 0x466),
    (0x468, 0x468), (0x46A, 0x46A), (0x46C, 0x46C), (0x46E, 0x46E),
    (0x470, 0x470), (0x472, 0x472), (0x474, 0x474), (0x476, 0x476),
    (0x478, 0x478), (0x47A, 0x47A), (0x47C, 0x47C), (0x47E, 0x47E),
    (0x480, 0x480), (0x48A, 0x48A), (0x48C, 0x48C), (0x48E, 0x48E),
    (0x490, 0x490), (0x492, 0x492), (0x494, 0x494), (0x496, 0x496),
    (0x498, 0x498), (0x49A, 0x49A), (0x49C, 0x49C), (0x49E, 0x49E),
    (0x4A0, 0x4A0), (0x4A2, 0x4A2), (0x4A4, 0x4A4), (0x4A6, 0x4A6),
    (0x4A8, 0x4A8), (0x4AA, 0x4AA), (0x4AC, 0x4AC), (0x4AE, 0x4AE),
    (0x4B0, 0x4B0), (0x4B2, 0x4B2), (0x4B4, 0x4B4), (0x4B6, 0x4B6),
    (0x4B8, 0x4B8), (0x4BA, 0x4BA), (0x4BC, 0x4BC), (0x4BE, 0x4BE),
    (0x4C0, 0x4C1), (0x4C3, 0x4C3), (0x4C5, 0x4C5), (0x4C7, 0x4C7),
    (0x4C9, 0x4C9), (0x4CB, 0x4CB), (0x4CD, 0x4CD), (0x4D0, 0x4D0),
    (0x4D2, 0x4D2), (0x4D4, 0x4D4), (0x4D6, 0x4D6), (0x4D8, 0x4D8),
    (0x4DA, 0x4DA), (0x4DC, 0x4DC), (0x4DE, 0x4DE), (0x4E0, 0x4E0),
    (0x4E2, 0x4E2), (0x4E4, 0x4E4), (0x4E6, 0x4E6), (0x4E8, 0x4E8),
    (0x4EA, 0x4EA), (0x4EC, 0x4EC), (0x4EE, 0x4EE), (0x4F0, 0x4F0),
    (0x4F2, 0x4F2), (0x4F4, 0x4F4), (0x4F6, 0x4F6), (0x4F8, 0x4F8),
    (0x4FA, 0x4FA), (0x4FC, 0x4FC), (0x4FE, 0x4FE), (0x500, 0x500),
    (0x502, 0x502), (0x504, 0x504), (0x506, 0x506), (0x508, 0x508),
    (0x50A, 0x50A), (0x50C, 0x50C), (0x50E, 0x50E), (0x510, 0x510),
    (0x512, 0x512), (0x514, 0x514), (0x516, 0x516), (0x518, 0x518),
    (0x51A, 0x51A), (0x51C, 0x51C), (0x51E, 0x51E), (0x520, 0x520),
    (0x522, 0x522), (0x524, 0x524), (0x526, 0x526), (0x528, 0x528),
    (0x52A, 0x52A), (0x52C, 0x52C), (0x52E, 0x52E), (0x531, 0x556),
    (0x10A0, 0x10C5), (0x10C7, 0x10C7), (0x10CD, 0x10CD), (0x13A0, 0x13F5),
    (0x1C90, 0x1CBA), (0x1CBD, 0x1CBF), (0x1E00, 0x1E00), (0x1E02, 0x1E02),
    (0x1E04, 0x1E04), (0x1E06, 0x1E06), (0x1E08, 0x1E08), (0x1E0A, 0x1E0A),
    (0x1E0C, 0x1E0C), (0x1E0E, 0x1E0E), (0x1E10, 0x1E10), (0x1E12, 0x1E12),
    (0x1E14, 0x1E14), (0x1E16, 0x1E16), (0x1E18, 0x1E18), (0x1E1A, 0x1E1A),
    (0x1E1C, 0x1E1C), (0x1E1E, 0x1E1E), (0x1E20, 0x1E20), (0x1E22, 0x1E22),
    (0x1E24, 0x1E24), (0x1E26, 0x1E26), (0x1E28, 0x1E28), (0x1E2A, 0x1E2A),
    (0x1E2C, 0x1E2C), (0x1E2E, 0x1E2E), (0x1E30, 0x1E30), (0x1E32, 0x1E32),
    (0x1E34, 0x1E34), (0x1E36, 0x1E36), (0x1E38, 0x1E38), (0x1E3A, 0x1E3A),
    (0x1E3C, 0x1E3C), (0x1E3E, 0x1E3E), (0x1E40, 0x1E40), (0x1E42, 0x1E42),
    (0x1E44, 0x1E44), (0x1E46, 0x1E46), (0x1E48, 0x1E48), (0x1E4A, 0x1E4A),
    (0x1E4C, 0x1E4C), (0x1E4E, 0x1E4E), (0x1E50, 0x1E50), (0x1E52, 0x1E52),
    (0x1E54, 0x1E54), (0x1E56, 0x1E56), (0x1E58, 0x1E58), (0x1E5A, 0x1E5A),
    (0x1E5C, 0x1E5C), (0x1E5E, 0x1E5E), (0x1E60, 0x1E60), (0x1E62, 0x1E62),
    (0x1E64, 0x1E64), (0x1E66, 0x1E66), (0x1E68, 0x1E68), (0x1E6A, 0x1E6A),
    (0x1E6C, 0x1E6C), (0x1E6E, 0x1E6E), (0x1E70, 0x1E70), (0x1E72, 0x1E72),
    (0x1E74, 0x1E74), (0x1E76, 0x1E76), (0x1E78, 0x1E78), (0x1E7A, 0x1E7A),
    (0x1E7C, 0x1E7C), (0x1E7E, 0x1E7E), (0x1E80, 0x1E80), (0x1E82, 0x1E82),
    (0x1E84, 0x1E84), (0x1E86, 0x1E86), (0x1E88, 0x1E88), (0x1E8A, 0x1E8A),
    (0x1E8C, 0x1E8C), (0x1E8E, 0x1E8E), (0x1E90, 0x1E90), (0x1E92, 0x1E92),
    (0x1E94, 0x1E94), (0x1E9E, 0x1E9E), (0x1EA0, 0x1EA0), (0x1EA2, 0x1EA2),
    (0x1EA4, 0x1EA4), (0x1EA6, 0x1EA6), (0x1EA8, 0x1EA8), (0x1EAA, 0x1EAA),
    (0x1EAC, 0x1EAC), (0x1EAE, 0x1EAE), (0x1EB0, 0x1EB0), (0x1EB2, 0x1EB2),
    (0x1EB4, 0x1EB4), (0x1EB6, 0x1EB6), (0x1EB8, 0x1EB8), (0x1EBA, 0x1EBA),
    (0x1EBC, 0x1EBC), (0x1EBE, 0x1EBE), (0x1EC0, 0x1EC0), (0x1EC2, 0x1EC2),
    (0x1EC4, 0x1EC4), (0x1EC6, 0x1EC6), (0x1EC8, 0x1EC8), (0x1ECA, 0x1ECA),
    (0x1ECC, 0x1ECC), (0x1ECE, 0x1ECE), (0x1ED0, 0x1ED0), (0x1ED2, 0x1ED2),
    (0x1ED4, 0x1ED4), (0x1ED6, 0x1ED6), (0x1ED8, 0x1ED8), (0x1EDA, 0x1EDA),
    (0x1EDC, 0x1EDC), (0x1EDE, 0x1EDE), (0x1EE0, 0x1EE0), (0x1EE2, 0x1EE2),
    (0x1EE4, 0x1EE4), (0x1EE6, 0x1EE6), (0x1EE8, 0x1EE8), (0x1EEA, 0x1EEA),
    (0x1EEC, 0x1EEC), (0x1EEE, 0x1EEE), (0x1EF0, 0x1EF0), (0x1EF2, 0x1EF2),
    (0x1EF4, 0x1EF4), (0x1EF6, 0x1EF6), (0x1EF8, 0x1EF8), (0x1EFA, 0x1EFA),
    (0x1EFC, 0x1EFC), (0x1EFE, 0x1EFE), (0x1F08, 0x1F0F), (0x1F18, 0x1F1D),
    (0x1F28, 0x1F2F), (0x1F38, 0x1F3F), (0x1F48, 0x1F4D), (0x1F59, 0x1F59),
    (0x1F5B, 0x1F5B), (0x1F5D, 0x1F5D), (0x1F5F, 0x1F5F), (0x1F68, 0x1F6F),
    (0x1FB8, 0x1FBB), (0x1FC8, 0x1FCB), (0x1FD8, 0x1FDB), (0x1FE8, 0x1FEC),
    (0x1FF8, 0x1FFB), (0x2102, 0x2102), (0x2107, 0x2107), (0x210B, 0x210D),
    (0x2110, 0x2112), (0x2115, 0x2115), (0x2119, 0x211D), (0x2124, 0x2124),
    (0x2126, 0x2126), (0x2128, 0x2128), (0x212A, 0x212D), (0x2130, 0x2133),
    (0x213E, 0x213F), (0x2145, 0x2145), (0x2160, 0x216F), (0x2183, 0x2183),
    (0x24B6, 0x24CF), (0x2C00, 0x2C2E), (0x2C60, 0x2C60), (0x2C62, 0x2C64),
    (0x2C67, 0x2C67), (0x2C69, 0x2C69), (0x2C6B, 0x2C6B), (0x2C6D, 0x2C70),
    (0x2C72, 0x2C72), (0x2C75, 0x2C75), (0x2C7E, 0x2C80), (0x2C82, 0x2C82),
    (0x2C84, 0x2C84), (0x2C86, 0x2C86), (0x2C88, 0x2C88), (0x2C8A, 0x2C8A),
    (0x2C8C, 0x2C8C), (0x2C8E, 0x2C8E), (0x2C90, 0x2C90), (0x2C92, 0x2C92),
    (0x2C94, 0x2C94), (0x2C96, 0x2C96), (0x2C98, 0x2C98), (0x2C9A, 0x2C9A),
    (0x2C9C, 0x2C9C), (0x2C9E, 0x2C9E), (0x2CA0, 0x2CA0), (0x2CA2, 0x2CA2),
    (0x2CA4, 0x2CA4), (0x2CA6, 0x2CA6), (0x2CA8, 0x2CA8), (0x2CAA, 0x2CAA),
    (0x2CAC, 0x2CAC), (0x2CAE, 0x2CAE), (0x2CB0, 0x2CB0), (0x2CB2, 0x2CB2),
    (0x2CB4, 0x2CB4), (0x2CB6, 0x2CB6), (0x2CB8, 0x2CB8), (0x2CBA, 0x2CBA),
    (0x2CBC, 0x2CBC), (0x2CBE, 0x2CBE), (0x2CC0, 0x2CC0), (0x2CC2, 0x2CC2),
    (0x2CC4, 0x2CC4), (0x2CC6, 0x2CC6), (0x2CC8, 0x2CC8), (0x2CCA, 0x2CCA),
    (0x2CCC, 0x2CCC), (0x2CCE, 0x2CCE), (0x2CD0, 0x2CD0), (0x2CD2, 0x2CD2),
    (0x2CD4, 0x2CD4), (0x2CD6, 0x2CD6), (0x2CD8, 0x2CD8), (0x2CDA, 0x2CDA),
    (0x2CDC, 0x2CDC), (0x2CDE, 0x2CDE), (0x2CE0, 0x2CE0), (0x2CE2, 0x2CE2),
    (0x2CEB, 0x2CEB), (0x2CED, 0x2CED), (0x2CF2, 0x2CF2), (0xA640, 0xA640),
    (0xA642, 0xA642), (0xA644, 0xA644), (0xA646, 0xA646), (0xA648, 0xA648),
    (0xA64A, 0xA64A), (0xA64C, 0xA64C), (0xA64E, 0xA64E), (0xA650, 0xA650),
    (0xA652, 0xA652), (0xA654, 0xA654), (0xA656, 0xA656), (0xA658, 0xA658),
    (0xA65A, 0xA65A), (0xA65C, 0xA65C), (0xA65E, 0xA65E), (0xA660, 0xA660),
    (0xA662, 0xA662), (0xA664, 0xA664), (0xA666, 0xA666), (0xA668, 0xA668),
    (0xA66A, 0xA66A), (0xA66C, 0xA66C), (0xA680, 0xA680), (0xA682, 0xA682),
    (0xA684, 0xA684), (0xA686, 0xA686), (0xA688, 0xA688), (0xA68A, 0xA68A),
    (0xA68C, 0xA68C), (0xA68E, 0xA68E), (0xA690, 0xA690), (0xA692, 0xA692),
    (0xA694, 0xA694), (0xA696, 0xA696), (0xA698, 0xA698), (0xA69A, 0xA69A),
    (0xA722, 0xA722), (0xA724, 0xA724), (0xA726, 0xA726), (0xA728, 0xA728),
    (0xA72A, 0xA72A), (0xA72C, 0xA72C), (0xA72E, 0xA72E), (0xA732, 0xA732),
    (0xA734, 0xA734), (0xA736, 0xA736), (0xA738, 0xA738), (0xA73A, 0xA73A),
    (0xA73C, 0xA73C), (0xA73E, 0xA73E), (0xA740, 0xA740), (0xA742, 0xA742),
    (0xA744, 0xA744), (0xA746, 0xA746), (0xA748, 0xA748), (0xA74A, 0xA74A),
    (0xA74C, 0xA74C), (0xA74E, 0xA74E), (0xA750, 0xA750), (0xA752, 0xA752),
    (0xA754, 0xA754), (0xA756, 0xA756), (0xA758, 0xA758), (0xA75A, 0xA75A),
    (0xA75C, 0xA75C), (0xA75E, 0xA75E), (0xA760, 0xA760), (0xA762, 0xA762),
    (0xA764, 0xA764), (0xA766, 0xA766), (0xA768, 0xA768), (0xA76A, 0xA76A),
    (0xA76C, 0xA76C), (0xA76E, 0xA76E), (0xA779, 0xA779), (0xA77B, 0xA77B),
    (0xA77D, 0xA77E), (0xA780, 0xA780), (0xA782, 0xA782), (0xA784, 0xA784),
    (0xA786, 0xA786), (0xA78B, 0xA78B), (0xA78D, 0xA78D), (0xA790, 0xA790),
    (0xA792, 0xA792), (0xA796, 0xA796), (0xA798, 0xA798), (0xA79A, 0xA79A),
    (0xA79C, 0xA79C), (0xA79E, 0xA79E), (0xA7A0, 0xA7A0), (0xA7A2, 0xA7A2),
    (0xA7A4, 0xA7A4), (0xA7A6, 0xA7A6), (0xA7A8, 0xA7A8), (0xA7AA, 0xA7AE),
    (0xA7B0, 0xA7B4), (0xA7B6, 0xA7B6), (0xA7B8, 0xA7B8), (0xA7BA, 0xA7BA),
    (0xA7BC, 0xA7BC), (0xA7BE, 0xA7BE), (0xA7C2, 0xA7C2), (0xA7C4, 0xA7C7),
    (0xA7C9, 0xA7C9), (0xA7F5, 0xA7F5), (0xFF21, 0xFF3A), (0x10400, 0x10427),
    (0x104B0, 0x104D3), (0x10C80, 0x10CB2), (0x118A0, 0x118BF), (0x16E40, 0x16E5F),
    (0x1D400, 0x1D419), (0x1D434, 0x1D44D), (0x1D468, 0x1D481), (0x1D49C, 0x1D49C),
    (0x1D49E, 0x1D49F), (0x1D4A2, 0x1D4A2), (0x1D4A5, 0x1D4A6), (0x1D4A9, 0x1D4AC),
    (0x1D4AE, 0x1D4B5), (0x1D4D0, 0x1D4E9), (0x1D504, 0x1D505), (0x1D507, 0x1D50A),
    (0x1D50D, 0x1D514), (0x1D516, 0x1D51C), (0x1D538, 0x1D539), (0x1D53B, 0x1D53E),
    (0x1D540, 0x1D544), (0x1D546, 0x1D546), (0x1D54A, 0x1D550), (0x1D56C, 0x1D585),
    (0x1D5A0, 0x1D5B9), (0x1D5D4, 0x1D5ED), (0x1D608, 0x1D621), (0x1D63C, 0x1D655),
    (0x1D670, 0x1D689), (0x1D6A8, 0x1D6C0), (0x1D6E2, 0x1D6FA), (0x1D71C, 0x1D734),
    (0x1D756, 0x1D76E), (0x1D790, 0x1D7A8), (0x1D7CA, 0x1D7CA), (0x1E900, 0x1E921),
    (0x1F130, 0x1F149), (0x1F150, 0x1F169), (0x1F170, 0x1F189),
];
/// `[[:lower:]]` (652 ranges).
#[rustfmt::skip]
pub(crate) const PERL_LOWER: &[(u32, u32)] = &[
    (0x61, 0x7A), (0xAA, 0xAA), (0xB5, 0xB5), (0xBA, 0xBA),
    (0xDF, 0xF6), (0xF8, 0xFF), (0x101, 0x101), (0x103, 0x103),
    (0x105, 0x105), (0x107, 0x107), (0x109, 0x109), (0x10B, 0x10B),
    (0x10D, 0x10D), (0x10F, 0x10F), (0x111, 0x111), (0x113, 0x113),
    (0x115, 0x115), (0x117, 0x117), (0x119, 0x119), (0x11B, 0x11B),
    (0x11D, 0x11D), (0x11F, 0x11F), (0x121, 0x121), (0x123, 0x123),
    (0x125, 0x125), (0x127, 0x127), (0x129, 0x129), (0x12B, 0x12B),
    (0x12D, 0x12D), (0x12F, 0x12F), (0x131, 0x131), (0x133, 0x133),
    (0x135, 0x135), (0x137, 0x138), (0x13A, 0x13A), (0x13C, 0x13C),
    (0x13E, 0x13E), (0x140, 0x140), (0x142, 0x142), (0x144, 0x144),
    (0x146, 0x146), (0x148, 0x149), (0x14B, 0x14B), (0x14D, 0x14D),
    (0x14F, 0x14F), (0x151, 0x151), (0x153, 0x153), (0x155, 0x155),
    (0x157, 0x157), (0x159, 0x159), (0x15B, 0x15B), (0x15D, 0x15D),
    (0x15F, 0x15F), (0x161, 0x161), (0x163, 0x163), (0x165, 0x165),
    (0x167, 0x167), (0x169, 0x169), (0x16B, 0x16B), (0x16D, 0x16D),
    (0x16F, 0x16F), (0x171, 0x171), (0x173, 0x173), (0x175, 0x175),
    (0x177, 0x177), (0x17A, 0x17A), (0x17C, 0x17C), (0x17E, 0x180),
    (0x183, 0x183), (0x185, 0x185), (0x188, 0x188), (0x18C, 0x18D),
    (0x192, 0x192), (0x195, 0x195), (0x199, 0x19B), (0x19E, 0x19E),
    (0x1A1, 0x1A1), (0x1A3, 0x1A3), (0x1A5, 0x1A5), (0x1A8, 0x1A8),
    (0x1AA, 0x1AB), (0x1AD, 0x1AD), (0x1B0, 0x1B0), (0x1B4, 0x1B4),
    (0x1B6, 0x1B6), (0x1B9, 0x1BA), (0x1BD, 0x1BF), (0x1C6, 0x1C6),
    (0x1C9, 0x1C9), (0x1CC, 0x1CC), (0x1CE, 0x1CE), (0x1D0, 0x1D0),
    (0x1D2, 0x1D2), (0x1D4, 0x1D4), (0x1D6, 0x1D6), (0x1D8, 0x1D8),
    (0x1DA, 0x1DA), (0x1DC, 0x1DD), (0x1DF, 0x1DF), (0x1E1, 0x1E1),
    (0x1E3, 0x1E3), (0x1E5, 0x1E5), (0x1E7, 0x1E7), (0x1E9, 0x1E9),
    (0x1EB, 0x1EB), (0x1ED, 0x1ED), (0x1EF, 0x1F0), (0x1F3, 0x1F3),
    (0x1F5, 0x1F5), (0x1F9, 0x1F9), (0x1FB, 0x1FB), (0x1FD, 0x1FD),
    (0x1FF, 0x1FF), (0x201, 0x201), (0x203, 0x203), (0x205, 0x205),
    (0x207, 0x207), (0x209, 0x209), (0x20B, 0x20B), (0x20D, 0x20D),
    (0x20F, 0x20F), (0x211, 0x211), (0x213, 0x213), (0x215, 0x215),
    (0x217, 0x217), (0x219, 0x219), (0x21B, 0x21B), (0x21D, 0x21D),
    (0x21F, 0x21F), (0x221, 0x221), (0x223, 0x223), (0x225, 0x225),
    (0x227, 0x227), (0x229, 0x229), (0x22B, 0x22B), (0x22D, 0x22D),
    (0x22F, 0x22F), (0x231, 0x231), (0x233, 0x239), (0x23C, 0x23C),
    (0x23F, 0x240), (0x242, 0x242), (0x247, 0x247), (0x249, 0x249),
    (0x24B, 0x24B), (0x24D, 0x24D), (0x24F, 0x293), (0x295, 0x2B8),
    (0x2C0, 0x2C1), (0x2E0, 0x2E4), (0x345, 0x345), (0x371, 0x371),
    (0x373, 0x373), (0x377, 0x377), (0x37A, 0x37D), (0x390, 0x390),
    (0x3AC, 0x3CE), (0x3D0, 0x3D1), (0x3D5, 0x3D7), (0x3D9, 0x3D9),
    (0x3DB, 0x3DB), (0x3DD, 0x3DD), (0x3DF, 0x3DF), (0x3E1, 0x3E1),
    (0x3E3, 0x3E3), (0x3E5, 0x3E5), (0x3E7, 0x3E7), (0x3E9, 0x3E9),
    (0x3EB, 0x3EB), (0x3ED, 0x3ED), (0x3EF, 0x3F3), (0x3F5, 0x3F5),
    (0x3F8, 0x3F8), (0x3FB, 0x3FC), (0x430, 0x45F), (0x461, 0x461),
    (0x463, 0x463), (0x465, 0x465), (0x467, 0x467), (0x469, 0x469),
    (0x46B, 0x46B), (0x46D, 0x46D), (0x46F, 0x46F), (0x471, 0x471),
    (0x473, 0x473), (0x475, 0x475), (0x477, 0x477), (0x479, 0x479),
    (0x47B, 0x47B), (0x47D, 0x47D), (0x47F, 0x47F), (0x481, 0x481),
    (0x48B, 0x48B), (0x48D, 0x48D), (0x48F, 0x48F), (0x491, 0x491),
    (0x493, 0x493), (0x495, 0x495), (0x497, 0x497), (0x499, 0x499),
    (0x49B, 0x49B), (0x49D, 0x49D), (0x49F, 0x49F), (0x4A1, 0x4A1),
    (0x4A3, 0x4A3), (0x4A5, 0x4A5), (0x4A7, 0x4A7), (0x4A9, 0x4A9),
    (0x4AB, 0x4AB), (0x4AD, 0x4AD), (0x4AF, 0x4AF), (0x4B1, 0x4B1),
    (0x4B3, 0x4B3), (0x4B5, 0x4B5), (0x4B7, 0x4B7), (0x4B9, 0x4B9),
    (0x4BB, 0x4BB), (0x4BD, 0x4BD), (0x4BF, 0x4BF), (0x4C2, 0x4C2),
    (0x4C4, 0x4C4), (0x4C6, 0x4C6), (0x4C8, 0x4C8), (0x4CA, 0x4CA),
    (0x4CC, 0x4CC), (0x4CE, 0x4CF), (0x4D1, 0x4D1), (0x4D3, 0x4D3),
    (0x4D5, 0x4D5), (0x4D7, 0x4D7), (0x4D9, 0x4D9), (0x4DB, 0x4DB),
    (0x4DD, 0x4DD), (0x4DF, 0x4DF), (0x4E1, 0x4E1), (0x4E3, 0x4E3),
    (0x4E5, 0x4E5), (0x4E7, 0x4E7), (0x4E9, 0x4E9), (0x4EB, 0x4EB),
    (0x4ED, 0x4ED), (0x4EF, 0x4EF), (0x4F1, 0x4F1), (0x4F3, 0x4F3),
    (0x4F5, 0x4F5), (0x4F7, 0x4F7), (0x4F9, 0x4F9), (0x4FB, 0x4FB),
    (0x4FD, 0x4FD), (0x4FF, 0x4FF), (0x501, 0x501), (0x503, 0x503),
    (0x505, 0x505), (0x507, 0x507), (0x509, 0x509), (0x50B, 0x50B),
    (0x50D, 0x50D), (0x50F, 0x50F), (0x511, 0x511), (0x513, 0x513),
    (0x515, 0x515), (0x517, 0x517), (0x519, 0x519), (0x51B, 0x51B),
    (0x51D, 0x51D), (0x51F, 0x51F), (0x521, 0x521), (0x523, 0x523),
    (0x525, 0x525), (0x527, 0x527), (0x529, 0x529), (0x52B, 0x52B),
    (0x52D, 0x52D), (0x52F, 0x52F), (0x560, 0x588), (0x10D0, 0x10FA),
    (0x10FD, 0x10FF), (0x13F8, 0x13FD), (0x1C80, 0x1C88), (0x1D00, 0x1DBF),
    (0x1E01, 0x1E01), (0x1E03, 0x1E03), (0x1E05, 0x1E05), (0x1E07, 0x1E07),
    (0x1E09, 0x1E09), (0x1E0B, 0x1E0B), (0x1E0D, 0x1E0D), (0x1E0F, 0x1E0F),
    (0x1E11, 0x1E11), (0x1E13, 0x1E13), (0x1E15, 0x1E15), (0x1E17, 0x1E17),
    (0x1E19, 0x1E19), (0x1E1B, 0x1E1B), (0x1E1D, 0x1E1D), (0x1E1F, 0x1E1F),
    (0x1E21, 0x1E21), (0x1E23, 0x1E23), (0x1E25, 0x1E25), (0x1E27, 0x1E27),
    (0x1E29, 0x1E29), (0x1E2B, 0x1E2B), (0x1E2D, 0x1E2D), (0x1E2F, 0x1E2F),
    (0x1E31, 0x1E31), (0x1E33, 0x1E33), (0x1E35, 0x1E35), (0x1E37, 0x1E37),
    (0x1E39, 0x1E39), (0x1E3B, 0x1E3B), (0x1E3D, 0x1E3D), (0x1E3F, 0x1E3F),
    (0x1E41, 0x1E41), (0x1E43, 0x1E43), (0x1E45, 0x1E45), (0x1E47, 0x1E47),
    (0x1E49, 0x1E49), (0x1E4B, 0x1E4B), (0x1E4D, 0x1E4D), (0x1E4F, 0x1E4F),
    (0x1E51, 0x1E51), (0x1E53, 0x1E53), (0x1E55, 0x1E55), (0x1E57, 0x1E57),
    (0x1E59, 0x1E59), (0x1E5B, 0x1E5B), (0x1E5D, 0x1E5D), (0x1E5F, 0x1E5F),
    (0x1E61, 0x1E61), (0x1E63, 0x1E63), (0x1E65, 0x1E65), (0x1E67, 0x1E67),
    (0x1E69, 0x1E69), (0x1E6B, 0x1E6B), (0x1E6D, 0x1E6D), (0x1E6F, 0x1E6F),
    (0x1E71, 0x1E71), (0x1E73, 0x1E73), (0x1E75, 0x1E75), (0x1E77, 0x1E77),
    (0x1E79, 0x1E79), (0x1E7B, 0x1E7B), (0x1E7D, 0x1E7D), (0x1E7F, 0x1E7F),
    (0x1E81, 0x1E81), (0x1E83, 0x1E83), (0x1E85, 0x1E85), (0x1E87, 0x1E87),
    (0x1E89, 0x1E89), (0x1E8B, 0x1E8B), (0x1E8D, 0x1E8D), (0x1E8F, 0x1E8F),
    (0x1E91, 0x1E91), (0x1E93, 0x1E93), (0x1E95, 0x1E9D), (0x1E9F, 0x1E9F),
    (0x1EA1, 0x1EA1), (0x1EA3, 0x1EA3), (0x1EA5, 0x1EA5), (0x1EA7, 0x1EA7),
    (0x1EA9, 0x1EA9), (0x1EAB, 0x1EAB), (0x1EAD, 0x1EAD), (0x1EAF, 0x1EAF),
    (0x1EB1, 0x1EB1), (0x1EB3, 0x1EB3), (0x1EB5, 0x1EB5), (0x1EB7, 0x1EB7),
    (0x1EB9, 0x1EB9), (0x1EBB, 0x1EBB), (0x1EBD, 0x1EBD), (0x1EBF, 0x1EBF),
    (0x1EC1, 0x1EC1), (0x1EC3, 0x1EC3), (0x1EC5, 0x1EC5), (0x1EC7, 0x1EC7),
    (0x1EC9, 0x1EC9), (0x1ECB, 0x1ECB), (0x1ECD, 0x1ECD), (0x1ECF, 0x1ECF),
    (0x1ED1, 0x1ED1), (0x1ED3, 0x1ED3), (0x1ED5, 0x1ED5), (0x1ED7, 0x1ED7),
    (0x1ED9, 0x1ED9), (0x1EDB, 0x1EDB), (0x1EDD, 0x1EDD), (0x1EDF, 0x1EDF),
    (0x1EE1, 0x1EE1), (0x1EE3, 0x1EE3), (0x1EE5, 0x1EE5), (0x1EE7, 0x1EE7),
    (0x1EE9, 0x1EE9), (0x1EEB, 0x1EEB), (0x1EED, 0x1EED), (0x1EEF, 0x1EEF),
    (0x1EF1, 0x1EF1), (0x1EF3, 0x1EF3), (0x1EF5, 0x1EF5), (0x1EF7, 0x1EF7),
    (0x1EF9, 0x1EF9), (0x1EFB, 0x1EFB), (0x1EFD, 0x1EFD), (0x1EFF, 0x1F07),
    (0x1F10, 0x1F15), (0x1F20, 0x1F27), (0x1F30, 0x1F37), (0x1F40, 0x1F45),
    (0x1F50, 0x1F57), (0x1F60, 0x1F67), (0x1F70, 0x1F7D), (0x1F80, 0x1F87),
    (0x1F90, 0x1F97), (0x1FA0, 0x1FA7), (0x1FB0, 0x1FB4), (0x1FB6, 0x1FB7),
    (0x1FBE, 0x1FBE), (0x1FC2, 0x1FC4), (0x1FC6, 0x1FC7), (0x1FD0, 0x1FD3),
    (0x1FD6, 0x1FD7), (0x1FE0, 0x1FE7), (0x1FF2, 0x1FF4), (0x1FF6, 0x1FF7),
    (0x2071, 0x2071), (0x207F, 0x207F), (0x2090, 0x209C), (0x210A, 0x210A),
    (0x210E, 0x210F), (0x2113, 0x2113), (0x212F, 0x212F), (0x2134, 0x2134),
    (0x2139, 0x2139), (0x213C, 0x213D), (0x2146, 0x2149), (0x214E, 0x214E),
    (0x2170, 0x217F), (0x2184, 0x2184), (0x24D0, 0x24E9), (0x2C30, 0x2C5E),
    (0x2C61, 0x2C61), (0x2C65, 0x2C66), (0x2C68, 0x2C68), (0x2C6A, 0x2C6A),
    (0x2C6C, 0x2C6C), (0x2C71, 0x2C71), (0x2C73, 0x2C74), (0x2C76, 0x2C7D),
    (0x2C81, 0x2C81), (0x2C83, 0x2C83), (0x2C85, 0x2C85), (0x2C87, 0x2C87),
    (0x2C89, 0x2C89), (0x2C8B, 0x2C8B), (0x2C8D, 0x2C8D), (0x2C8F, 0x2C8F),
    (0x2C91, 0x2C91), (0x2C93, 0x2C93), (0x2C95, 0x2C95), (0x2C97, 0x2C97),
    (0x2C99, 0x2C99), (0x2C9B, 0x2C9B), (0x2C9D, 0x2C9D), (0x2C9F, 0x2C9F),
    (0x2CA1, 0x2CA1), (0x2CA3, 0x2CA3), (0x2CA5, 0x2CA5), (0x2CA7, 0x2CA7),
    (0x2CA9, 0x2CA9), (0x2CAB, 0x2CAB), (0x2CAD, 0x2CAD), (0x2CAF, 0x2CAF),
    (0x2CB1, 0x2CB1), (0x2CB3, 0x2CB3), (0x2CB5, 0x2CB5), (0x2CB7, 0x2CB7),
    (0x2CB9, 0x2CB9), (0x2CBB, 0x2CBB), (0x2CBD, 0x2CBD), (0x2CBF, 0x2CBF),
    (0x2CC1, 0x2CC1), (0x2CC3, 0x2CC3), (0x2CC5, 0x2CC5), (0x2CC7, 0x2CC7),
    (0x2CC9, 0x2CC9), (0x2CCB, 0x2CCB), (0x2CCD, 0x2CCD), (0x2CCF, 0x2CCF),
    (0x2CD1, 0x2CD1), (0x2CD3, 0x2CD3), (0x2CD5, 0x2CD5), (0x2CD7, 0x2CD7),
    (0x2CD9, 0x2CD9), (0x2CDB, 0x2CDB), (0x2CDD, 0x2CDD), (0x2CDF, 0x2CDF),
    (0x2CE1, 0x2CE1), (0x2CE3, 0x2CE4), (0x2CEC, 0x2CEC), (0x2CEE, 0x2CEE),
    (0x2CF3, 0x2CF3), (0x2D00, 0x2D25), (0x2D27, 0x2D27), (0x2D2D, 0x2D2D),
    (0xA641, 0xA641), (0xA643, 0xA643), (0xA645, 0xA645), (0xA647, 0xA647),
    (0xA649, 0xA649), (0xA64B, 0xA64B), (0xA64D, 0xA64D), (0xA64F, 0xA64F),
    (0xA651, 0xA651), (0xA653, 0xA653), (0xA655, 0xA655), (0xA657, 0xA657),
    (0xA659, 0xA659), (0xA65B, 0xA65B), (0xA65D, 0xA65D), (0xA65F, 0xA65F),
    (0xA661, 0xA661), (0xA663, 0xA663), (0xA665, 0xA665), (0xA667, 0xA667),
    (0xA669, 0xA669), (0xA66B, 0xA66B), (0xA66D, 0xA66D), (0xA681, 0xA681),
    (0xA683, 0xA683), (0xA685, 0xA685), (0xA687, 0xA687), (0xA689, 0xA689),
    (0xA68B, 0xA68B), (0xA68D, 0xA68D), (0xA68F, 0xA68F), (0xA691, 0xA691),
    (0xA693, 0xA693), (0xA695, 0xA695), (0xA697, 0xA697), (0xA699, 0xA699),
    (0xA69B, 0xA69D), (0xA723, 0xA723), (0xA725, 0xA725), (0xA727, 0xA727),
    (0xA729, 0xA729), (0xA72B, 0xA72B), (0xA72D, 0xA72D), (0xA72F, 0xA731),
    (0xA733, 0xA733), (0xA735, 0xA735), (0xA737, 0xA737), (0xA739, 0xA739),
    (0xA73B, 0xA73B), (0xA73D, 0xA73D), (0xA73F, 0xA73F), (0xA741, 0xA741),
    (0xA743, 0xA743), (0xA745, 0xA745), (0xA747, 0xA747), (0xA749, 0xA749),
    (0xA74B, 0xA74B), (0xA74D, 0xA74D), (0xA74F, 0xA74F), (0xA751, 0xA751),
    (0xA753, 0xA753), (0xA755, 0xA755), (0xA757, 0xA757), (0xA759, 0xA759),
    (0xA75B, 0xA75B), (0xA75D, 0xA75D), (0xA75F, 0xA75F), (0xA761, 0xA761),
    (0xA763, 0xA763), (0xA765, 0xA765), (0xA767, 0xA767), (0xA769, 0xA769),
    (0xA76B, 0xA76B), (0xA76D, 0xA76D), (0xA76F, 0xA778), (0xA77A, 0xA77A),
    (0xA77C, 0xA77C), (0xA77F, 0xA77F), (0xA781, 0xA781), (0xA783, 0xA783),
    (0xA785, 0xA785), (0xA787, 0xA787), (0xA78C, 0xA78C), (0xA78E, 0xA78E),
    (0xA791, 0xA791), (0xA793, 0xA795), (0xA797, 0xA797), (0xA799, 0xA799),
    (0xA79B, 0xA79B), (0xA79D, 0xA79D), (0xA79F, 0xA79F), (0xA7A1, 0xA7A1),
    (0xA7A3, 0xA7A3), (0xA7A5, 0xA7A5), (0xA7A7, 0xA7A7), (0xA7A9, 0xA7A9),
    (0xA7AF, 0xA7AF), (0xA7B5, 0xA7B5), (0xA7B7, 0xA7B7), (0xA7B9, 0xA7B9),
    (0xA7BB, 0xA7BB), (0xA7BD, 0xA7BD), (0xA7BF, 0xA7BF), (0xA7C3, 0xA7C3),
    (0xA7C8, 0xA7C8), (0xA7CA, 0xA7CA), (0xA7F6, 0xA7F6), (0xA7F8, 0xA7FA),
    (0xAB30, 0xAB5A), (0xAB5C, 0xAB68), (0xAB70, 0xABBF), (0xFB00, 0xFB06),
    (0xFB13, 0xFB17), (0xFF41, 0xFF5A), (0x10428, 0x1044F), (0x104D8, 0x104FB),
    (0x10CC0, 0x10CF2), (0x118C0, 0x118DF), (0x16E60, 0x16E7F), (0x1D41A, 0x1D433),
    (0x1D44E, 0x1D454), (0x1D456, 0x1D467), (0x1D482, 0x1D49B), (0x1D4B6, 0x1D4B9),
    (0x1D4BB, 0x1D4BB), (0x1D4BD, 0x1D4C3), (0x1D4C5, 0x1D4CF), (0x1D4EA, 0x1D503),
    (0x1D51E, 0x1D537), (0x1D552, 0x1D56B), (0x1D586, 0x1D59F), (0x1D5BA, 0x1D5D3),
    (0x1D5EE, 0x1D607), (0x1D622, 0x1D63B), (0x1D656, 0x1D66F), (0x1D68A, 0x1D6A5),
    (0x1D6C2, 0x1D6DA), (0x1D6DC, 0x1D6E1), (0x1D6FC, 0x1D714), (0x1D716, 0x1D71B),
    (0x1D736, 0x1D74E), (0x1D750, 0x1D755), (0x1D770, 0x1D788), (0x1D78A, 0x1D78F),
    (0x1D7AA, 0x1D7C2), (0x1D7C4, 0x1D7C9), (0x1D7CB, 0x1D7CB), (0x1E922, 0x1E943),
];
/// `[[:upper:]]` and `[[:lower:]]` under `/i` (141 ranges).
#[rustfmt::skip]
pub(crate) const PERL_CASED: &[(u32, u32)] = &[
    (0x41, 0x5A), (0x61, 0x7A), (0xAA, 0xAA), (0xB5, 0xB5),
    (0xBA, 0xBA), (0xC0, 0xD6), (0xD8, 0xF6), (0xF8, 0x1BA),
    (0x1BC, 0x1BF), (0x1C4, 0x293), (0x295, 0x2B8), (0x2C0, 0x2C1),
    (0x2E0, 0x2E4), (0x345, 0x345), (0x370, 0x373), (0x376, 0x377),
    (0x37A, 0x37D), (0x37F, 0x37F), (0x386, 0x386), (0x388, 0x38A),
    (0x38C, 0x38C), (0x38E, 0x3A1), (0x3A3, 0x3F5), (0x3F7, 0x481),
    (0x48A, 0x52F), (0x531, 0x556), (0x560, 0x588), (0x10A0, 0x10C5),
    (0x10C7, 0x10C7), (0x10CD, 0x10CD), (0x10D0, 0x10FA), (0x10FD, 0x10FF),
    (0x13A0, 0x13F5), (0x13F8, 0x13FD), (0x1C80, 0x1C88), (0x1C90, 0x1CBA),
    (0x1CBD, 0x1CBF), (0x1D00, 0x1DBF), (0x1E00, 0x1F15), (0x1F18, 0x1F1D),
    (0x1F20, 0x1F45), (0x1F48, 0x1F4D), (0x1F50, 0x1F57), (0x1F59, 0x1F59),
    (0x1F5B, 0x1F5B), (0x1F5D, 0x1F5D), (0x1F5F, 0x1F7D), (0x1F80, 0x1FB4),
    (0x1FB6, 0x1FBC), (0x1FBE, 0x1FBE), (0x1FC2, 0x1FC4), (0x1FC6, 0x1FCC),
    (0x1FD0, 0x1FD3), (0x1FD6, 0x1FDB), (0x1FE0, 0x1FEC), (0x1FF2, 0x1FF4),
    (0x1FF6, 0x1FFC), (0x2071, 0x2071), (0x207F, 0x207F), (0x2090, 0x209C),
    (0x2102, 0x2102), (0x2107, 0x2107), (0x210A, 0x2113), (0x2115, 0x2115),
    (0x2119, 0x211D), (0x2124, 0x2124), (0x2126, 0x2126), (0x2128, 0x2128),
    (0x212A, 0x212D), (0x212F, 0x2134), (0x2139, 0x2139), (0x213C, 0x213F),
    (0x2145, 0x2149), (0x214E, 0x214E), (0x2160, 0x217F), (0x2183, 0x2184),
    (0x24B6, 0x24E9), (0x2C00, 0x2C2E), (0x2C30, 0x2C5E), (0x2C60, 0x2CE4),
    (0x2CEB, 0x2CEE), (0x2CF2, 0x2CF3), (0x2D00, 0x2D25), (0x2D27, 0x2D27),
    (0x2D2D, 0x2D2D), (0xA640, 0xA66D), (0xA680, 0xA69D), (0xA722, 0xA787),
    (0xA78B, 0xA78E), (0xA790, 0xA7BF), (0xA7C2, 0xA7CA), (0xA7F5, 0xA7F6),
    (0xA7F8, 0xA7FA), (0xAB30, 0xAB5A), (0xAB5C, 0xAB68), (0xAB70, 0xABBF),
    (0xFB00, 0xFB06), (0xFB13, 0xFB17), (0xFF21, 0xFF3A), (0xFF41, 0xFF5A),
    (0x10400, 0x1044F), (0x104B0, 0x104D3), (0x104D8, 0x104FB), (0x10C80, 0x10CB2),
    (0x10CC0, 0x10CF2), (0x118A0, 0x118DF), (0x16E40, 0x16E7F), (0x1D400, 0x1D454),
    (0x1D456, 0x1D49C), (0x1D49E, 0x1D49F), (0x1D4A2, 0x1D4A2), (0x1D4A5, 0x1D4A6),
    (0x1D4A9, 0x1D4AC), (0x1D4AE, 0x1D4B9), (0x1D4BB, 0x1D4BB), (0x1D4BD, 0x1D4C3),
    (0x1D4C5, 0x1D505), (0x1D507, 0x1D50A), (0x1D50D, 0x1D514), (0x1D516, 0x1D51C),
    (0x1D51E, 0x1D539), (0x1D53B, 0x1D53E), (0x1D540, 0x1D544), (0x1D546, 0x1D546),
    (0x1D54A, 0x1D550), (0x1D552, 0x1D6A5), (0x1D6A8, 0x1D6C0), (0x1D6C2, 0x1D6DA),
    (0x1D6DC, 0x1D6FA), (0x1D6FC, 0x1D714), (0x1D716, 0x1D734), (0x1D736, 0x1D74E),
    (0x1D750, 0x1D76E), (0x1D770, 0x1D788), (0x1D78A, 0x1D7A8), (0x1D7AA, 0x1D7C2),
    (0x1D7C4, 0x1D7CB), (0x1E900, 0x1E943), (0x1F130, 0x1F149), (0x1F150, 0x1F169),
    (0x1F170, 0x1F189),
];
/// `[[:xdigit:]]`.
#[rustfmt::skip]
pub(crate) const PERL_XDIGIT: &[(u32, u32)] = &[
    (0x30, 0x39), (0x41, 0x46), (0x61, 0x66), (0xFF10, 0xFF19),
    (0xFF21, 0xFF26), (0xFF41, 0xFF46),
];
/// `[[:print:]]` less `[[:graph:]]` (`\h` less the tab).
#[rustfmt::skip]
pub(crate) const PERL_PRINT_BLANKS: &[(u32, u32)] = &[
    (0x20, 0x20), (0xA0, 0xA0), (0x1680, 0x1680), (0x2000, 0x200A),
    (0x202F, 0x202F), (0x205F, 0x205F), (0x3000, 0x3000),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The ranges of the code points 0..=10FFFF (surrogates left out) a predicate takes.
    fn ranges(f: impl Fn(u32) -> bool) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = Vec::new();
        for cp in 0..=0x10FFFFu32 {
            if (0xD800..=0xDFFF).contains(&cp) || !f(cp) {
                continue;
            }
            match out.last_mut() {
                Some(r) if r.1 + 1 == cp => r.1 = cp,
                _ => out.push((cp, cp)),
            }
        }
        out
    }

    fn engines_word(cp: u32) -> bool {
        static RE: OnceLock<regex::Regex> = OnceLock::new();
        let re = RE.get_or_init(|| regex::Regex::new(r"\A\w\z").unwrap());
        char::from_u32(cp).is_some_and(|c| re.is_match(c.encode_utf8(&mut [0; 4])))
    }

    #[test]
    fn the_word_stand_ins_are_where_the_two_tables_differ() {
        let rust_only = ranges(|cp| engines_word(cp) && !in_table(PERL_WORD, cp));
        let perl_only = ranges(|cp| !engines_word(cp) && in_table(PERL_WORD, cp));
        let fmt = |r: &[(u32, u32)]| {
            r.iter()
                .map(|(a, b)| format!("(0x{a:X}, 0x{b:X}),"))
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(
            rust_only,
            RUST_ONLY_WORD,
            "RUST_ONLY_WORD: {}",
            fmt(&rust_only)
        );
        assert_eq!(
            perl_only,
            PERL_ONLY_WORD,
            "PERL_ONLY_WORD: {}",
            fmt(&perl_only)
        );
    }

    fn perl_unicode_13() -> bool {
        let Some(v) = perl_run(
            "use Unicode::UCD; print Unicode::UCD::UnicodeVersion()",
            &[],
            Vec::new(),
        ) else {
            return false;
        };
        if v != b"13.0.0" {
            eprintln!(
                "skipped: this perl's Unicode::UCD says {:?} (the tables are 13.0.0)",
                String::from_utf8_lossy(&v)
            );
            return false;
        }
        true
    }

    /// The union of some tables, as sorted, merged ranges.
    fn union(tables: &[&[(u32, u32)]]) -> Vec<(u32, u32)> {
        let mut all: Vec<(u32, u32)> = tables.iter().flat_map(|t| t.iter().copied()).collect();
        all.sort_unstable();
        let mut out: Vec<(u32, u32)> = Vec::new();
        for (a, b) in all {
            match out.last_mut() {
                Some(r) if a <= r.1 + 1 => r.1 = r.1.max(b),
                _ => out.push((a, b)),
            }
        }
        out
    }

    #[test]
    fn the_pinned_tables_are_what_perl_gives() {
        if !perl_unicode_13() {
            return;
        }
        // stdin: one regex per line; stdout: the ranges each takes, one line per regex
        let script = r#"no warnings;
my @re = map { chomp; qr/$_/ } <STDIN>;
my @r = map { [] } @re; my @start;
for my $cp (0 .. 0x110000) {
  my $c; if ($cp < 0x110000 && !($cp >= 0xD800 && $cp <= 0xDFFF)) { $c = chr($cp); utf8::upgrade($c) }
  for my $k (0 .. $#re) {
    my $in = defined $c && $c =~ $re[$k] ? 1 : 0;
    if ($in && !defined $start[$k]) { $start[$k] = $cp }
    if (!$in && defined $start[$k]) { push @{ $r[$k] }, sprintf("%X-%X", $start[$k], $cp - 1); undef $start[$k] }
  }
}
print join(",", @$_), "\n" for @r;"#;
        let mut res = vec![
            (r"\w".to_string(), union(&[PERL_WORD])),
            (r"\s".to_string(), union(&[PERL_SPACE])),
            (r"\d".to_string(), union(&[PERL_DIGIT])),
            (r"\h".to_string(), union(&[PERL_HSPACE])),
            (r"\v".to_string(), union(&[PERL_VSPACE])),
        ];
        for name in POSIX_NAMES {
            for i in [false, true] {
                let t = posix_tables(name, i).unwrap();
                res.push((
                    format!("(?{}:[[:{name}:]])", if i { "i" } else { "" }),
                    union(t),
                ));
            }
        }
        let feed: String = res.iter().map(|(re, _)| format!("\\A{re}\\z\n")).collect();
        let out = perl_run(script, &[], feed.into_bytes()).unwrap();
        let text = String::from_utf8(out).unwrap();
        let fmt = |t: &[(u32, u32)]| {
            t.iter()
                .map(|(a, b)| format!("{a:X}-{b:X}"))
                .collect::<Vec<_>>()
                .join(",")
        };
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), res.len());
        for (got, (re, t)) in lines.iter().zip(&res) {
            assert_eq!(*got, fmt(t), "{re}");
        }
        // the stand-ins hold: no RUST_ONLY_WORD character is in a class of Perl's
        for (re, t) in &res {
            for &(a, b) in RUST_ONLY_WORD {
                assert!(
                    !t.iter().any(|&(x, y)| x <= b && a <= y),
                    "{re} takes a RUST_ONLY_WORD character in {a:X}-{b:X}"
                );
            }
        }
    }

    /// Perl's lax UTF-8 form of a code point (what a Perl character string holds).
    fn lax_encode(cp: u64, out: &mut Vec<u8>) {
        if cp < 0x80 {
            out.push(cp as u8);
            return;
        }
        let n = match cp {
            0..=0x7FF => 2,
            0x800..=0xFFFF => 3,
            0x1_0000..=0x1F_FFFF => 4,
            _ => 5,
        };
        let lead = [0, 0, 0xC0u8, 0xE0, 0xF0, 0xF8][n];
        let mut bytes = vec![0u8; n];
        let mut v = cp;
        for k in (1..n).rev() {
            bytes[k] = 0x80 | (v & 0x3F) as u8;
            v >>= 6;
        }
        bytes[0] = lead | v as u8;
        out.extend_from_slice(&bytes);
    }

    /// Every code point (surrogates and a few past U+10FFFF too) as one character string,
    /// each followed by a NUL (in no class), and each character's (offset, code point).
    fn every_code_point() -> (PStr, Vec<(usize, u64)>) {
        let mut b = Vec::new();
        let mut at = Vec::new();
        let extra = [0x11_0000u64, 0x1F_FFFF, 0x20_0000];
        for cp in (0..=0x10FFFFu64).chain(extra) {
            at.push((b.len(), cp));
            lax_encode(cp, &mut b);
            b.push(0);
        }
        assert!(lax_utf8(&b));
        (PStr { b, utf8: true }, at)
    }

    fn class_of(t: &[(u32, u32)], cp: u64) -> bool {
        cp <= 0x10FFFF && in_table(t, cp as u32)
    }

    #[test]
    fn every_code_point_matches_the_table_under_unicode_rules() {
        let (s, at) = every_code_point();
        let hay = Hay::new(&s);
        let starts: HashMap<usize, u64> = at.iter().copied().collect();
        for (re, t) in [
            (r"\w", PERL_WORD),
            (r"\s", PERL_SPACE),
            (r"\d", PERL_DIGIT),
            (r"\h", PERL_HSPACE),
            (r"\v", PERL_VSPACE),
        ] {
            // each character on its own: the NUL after it is in no class
            let rx = Rx::new(&PStr::ascii(&format!("{re}(?=\\x00)")), Flags::default())
                .unwrap_or_else(|e| panic!("{re}: {e:?}"));
            let got: std::collections::BTreeSet<u64> = rx
                .all(&hay)
                .unwrap()
                .iter()
                .map(|g| {
                    let o = g[0].unwrap().0;
                    *starts.get(&o).unwrap_or_else(|| {
                        panic!(
                            "{re}: a match at byte {o}, not a character start: {:02x?}",
                            &s.b[o.saturating_sub(6)..o + 6]
                        )
                    })
                })
                .collect();
            for &(_, cp) in &at {
                assert_eq!(got.contains(&cp), class_of(t, cp), "{re} on U+{cp:X}");
            }
        }
        // \b: before and after each word character, nowhere else
        let rx = Rx::new(&PStr::ascii(r"\b"), Flags::default()).unwrap();
        let got: std::collections::BTreeSet<usize> = rx
            .all(&hay)
            .unwrap()
            .iter()
            .map(|g| g[0].unwrap().0)
            .collect();
        let mut want = std::collections::BTreeSet::new();
        for (k, &(o, cp)) in at.iter().enumerate() {
            if class_of(PERL_WORD, cp) {
                want.insert(o);
                let end = at.get(k + 1).map(|x| x.0 - 1).unwrap_or(s.b.len() - 1);
                want.insert(end);
            }
        }
        assert_eq!(got.len(), want.len());
        assert!(got == want, "\\b differs from the table");
    }

    /// Every POSIX class, with and without `/i`, on every code point: what the tables give
    /// (the engines' own case folding of a class adds nothing, the stand-ins are in none).
    #[test]
    fn every_code_point_matches_the_posix_tables() {
        let (s, at) = every_code_point();
        let hay = Hay::new(&s);
        let mut bad = Vec::new();
        for name in POSIX_NAMES {
            for i in [false, true] {
                let t = union(posix_tables(name, i).unwrap());
                let fl = Flags {
                    i,
                    ..Flags::default()
                };
                // one match per run of members (each character is followed by its NUL)
                let rx = Rx::new(&PStr::ascii(&format!("(?:[[:{name}:]]\\x00)+")), fl).unwrap();
                let mut got = vec![false; at.len()];
                for g in rx.all(&hay).unwrap() {
                    let (a, b) = g[0].unwrap();
                    let k = at.partition_point(|&(o, _)| o < a);
                    assert_eq!(at[k].0, a, "[:{name}:] /i={i}: a match inside a character");
                    for slot in got[k..]
                        .iter_mut()
                        .zip(&at[k..])
                        .take_while(|(_, x)| x.0 < b)
                    {
                        *slot.0 = true;
                    }
                }
                for (&(_, cp), &hit) in at.iter().zip(&got) {
                    if hit != class_of(&t, cp) {
                        bad.push(format!("[:{name}:] /i={i} on U+{cp:X}"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} differ: {}", bad.len(), bad.join(", "));
    }

    #[test]
    fn bytes_use_ascii_rules_and_latin1_under_a_character_pattern() {
        let all: Vec<u8> = (0..=255u8).collect();
        let s = PStr::bytes(&all);
        let hay = Hay::new(&s);
        let hits = |re: &str, chars: bool| -> Vec<usize> {
            let src = if chars {
                PStr::chars(re)
            } else {
                PStr::ascii(re)
            };
            Rx::new(&src, Flags::default())
                .unwrap()
                .all(&hay)
                .unwrap()
                .iter()
                .map(|g| g[0].unwrap().0)
                .collect()
        };
        assert_eq!(hits(r"\s", false), vec![9, 10, 11, 12, 13, 32]);
        assert_eq!(hits(r"\h", false), vec![9, 32, 0xA0]);
        assert_eq!(hits(r"\v", false), vec![10, 11, 12, 13, 0x85]);
        assert_eq!(hits(r"\w", false).len(), 63);
        // a character pattern reads the bytes as Latin-1: Unicode rules on 80-FF
        assert_eq!(hits(r"·?\s", true), vec![9, 10, 11, 12, 13, 32, 0x85, 0xA0]);
        let w: Vec<usize> = (0..256)
            .filter(|&b| class_of(PERL_WORD, b as u64))
            .collect();
        assert_eq!(hits(r"·?\w", true), w);
        assert_eq!(hits("·", true), vec![0xB7]);
        assert_eq!(hits("⟪", true), Vec::<usize>::new());
    }

    #[test]
    fn stand_ins_keep_offsets_in_bytes() {
        // U+0870 (a Unicode 14 letter, not \w for Perl 5.34), a surrogate, U+110000
        let mut b = b"a".to_vec();
        lax_encode(0x870, &mut b);
        b.extend_from_slice(b"b \xED\xA0\x80x \xF4\x90\x80\x80y");
        let s = PStr { b, utf8: true };
        let hay = Hay::new(&s);
        let rx = Rx::new(&PStr::ascii(r"\b\w+\b"), Flags::default()).unwrap();
        let spans: Vec<(usize, usize)> = rx
            .all(&hay)
            .unwrap()
            .iter()
            .map(|g| g[0].unwrap())
            .collect();
        // a@0, U+0870@1-3 (not \w for Perl), b@4, the surrogate@6-8, x@9, U+110000@11-14, y@15
        assert_eq!(spans, vec![(0, 1), (4, 5), (9, 10), (15, 16)]);
        let dot = Rx::new(&PStr::ascii(r"x ."), Flags::default()).unwrap();
        assert_eq!(dot.all(&hay).unwrap()[0][0], Some((9, 15)));
        let sur = Rx::new(&PStr::ascii(r" .x"), Flags::default()).unwrap();
        assert_eq!(sur.all(&hay).unwrap()[0][0], Some((5, 10)));
    }

    #[test]
    fn lax_utf8_is_perls() {
        // perl 5.34.1's utf8::decode (tests/vectors/regex-spans/README.md)
        for (hex, ok) in [
            ("f4908080", true),
            ("f888808080", true),
            ("fdbfbfbfbfbf", true),
            ("fe828080808080", true),
            ("ff808080808081808080808080", true),
            ("eda080", true),
            ("c0af", false),
            ("e08080", false),
            ("fe808080808080", false),
            ("ff818080808080808080808080", false),
            ("c328", false),
            ("e29f", false),
        ] {
            let b: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            assert_eq!(lax_utf8(&b), ok, "{hex}");
        }
    }

    /// The patterns of this layer's two refusals, and a few it takes, against `qr/$src/`.
    /// `Compile` must be Perl's own refusal: a pattern Perl takes is never called invalid.
    #[test]
    fn the_two_refusals_are_perls() {
        // Perl takes these; this layer has no answer for them
        let unsupported = [
            r"\Ga",
            r"a\Kb",
            r"\X",
            r"\b{wb}",
            r"\B{gcb}",
            r"(?|(a)|(b))",
            r"(a)(?1)",
            "(?R)",
            "(?0)",
            "(a)(?-1)",
            "(?+1)(a)",
            "(?&n)(?<n>a)",
            "(?P>n)(?<n>a)",
            "(a)?(?(1)b|c)",
            "(?(DEFINE)(?<n>a))b",
            "(?[ [a] ])",
            "(*ACCEPT)",
            "(*F)",
            "(*SKIP)a",
            "(*pla:a)",
            "(*:a)b",
            "(?a)a",
            "(?aa)a",
            "(?u)a",
            "(?l)a",
            "(?d)a",
            "(?n)(a)",
            "(?p)a",
            "(?xx)a",
            "(?-n)a",
            "(?-p)a",
            r"\N{LATIN SMALL LETTER A}",
            r"\x{zz}",
            r"[\x{zz}]",
            r"\x{+1}",
            r"\o{9}",
            "a{3,2}",
            "a{2,1}|b",
            r"\p{IsFoo}",
            "(?=a)*",
            r"\x{4g}",
            r"\o{19}",
            r"\G",
            r"a\K",
            "(*FAIL)",
            "(?|a)",
            "(?(1)a|b)",
            "(?a)x",
            "(?n)x",
        ];
        // Perl refuses these, and this layer cannot tell
        let untold = [
            r"\p{Nope}",
            r"\p{NoSuchProperty}",
            "(?1)",
            "(?<=a+)b",
            "(?<=a*)b",
            "(?<!a{2,})b",
            "(?<=a{256})b",
            "(?<=(a|b{256}))c",
            r"\N{nope}",
            "(*z)a",
            r"\Ga)",
            "(?|(a)",
            "(?<\u{e9}>c)",
        ];
        let invalid = [
            r"\C",
            r"\b{zz}",
            r"\b{",
            "(?{1})",
            "(??{1})",
            "(?{ 1 })",
            "(??{ 1 })",
            r"\c{",
            "\\c\u{1}",
            "(?^-i:a)",
            "(?-i-m:a)",
            "(?i--m:a)",
            "(?--i)a",
            "(?<1a>x)",
            "a{1}{2}",
            "a{1,2}?{2}",
            "a{1,2}+{2}",
            "a*+*",
            "(*)",
            "(?z)a",
            "(?-a)a",
            "(?-u)a",
            "(?-l)a",
            "(?-d)a",
            "(?^-i)a",
            "(?^i-s:a)",
            "(?i",
            "(?i-",
            "(?^",
            "(?",
            "(?Pz)",
            r"\p1",
            r"\p",
            r"\p{}",
            r"[\N]",
            r"\x{ffffffffffffffffffff}",
            r"\x{8000000000000000}",
            r"\o",
            r"\o{}",
            r"\c",
            r"\N{}",
            r"\N{U+}",
            "(?<1a>b)",
            "(?<a",
            "(?<>a)",
            "(?<a-b>c)",
            "a{65535}",
            "a{1,65535}",
            "a{65535,}",
            "a{,65535}",
            "a{4294967296}",
            "a**",
            "a+*",
            "a???",
            "a{2}{3}",
            "a{2}*",
            "*a",
            "(?i)*",
            "(a",
            "a)",
            "(?i:a",
            "(?#abc",
            "[a",
            "[]",
            "[b-a]",
            "[[:alphabet:]]x",
            "[[.a.]]",
            "[[=a=]]",
            r"\1",
            r"\2(a)",
            r"\8",
            r"\g{2}(a)",
            r"(a)\g{-2}",
            r"\g",
            r"\g{}",
            r"\k<n>",
            r"\k",
            r"a\",
        ];
        let taken = [
            "a",
            "a*+",
            "a{2}+",
            "a??",
            "a{,3}",
            "(?<=a?)b",
            "(?<=a{255})b",
            "a{ 1 , 2 }",
            "a{,}",
            "a{",
            "{2}",
            "]",
            "[]a]",
            "[a-]",
            "(?i-)a",
            "(?-)a",
            "(?^i:a)",
            r"\x{}",
            r"\x{110000}",
            r"\xzz",
            r"\12",
            r"\N{U+e9}",
            r"[\N{U+e9}]",
            r"\p{Lu}",
            r"\p{Script=Greek}",
            "(?<n>a)\\k{n}",
            "(?P<n>a)(?P=n)",
            r"(a)\g{-1}",
            "^+",
            r"\z+",
            "x{0}",
            "(?#a)b",
            "a{65534}",
            "(?x)a #c",
            "(?x)a #c)",
            "(?x)a #c\nb",
            "(?x)#",
            "a#b",
            "x[\u{100}]",
            r"\N{U+100}",
            r"[\x{100}]",
            r"[\x{100}a]",
            r"[^\x{100}]",
            r"[a-\x{100}]",
            r"\400",
            r"[\400]",
            r"(?i)\x{100}",
            "caf\u{e9}",
            r"\x{e9}",
            "\u{e9}\\x{100}",
            "",
        ];
        let lossy = |p: &PStr| String::from_utf8_lossy(&p.b).into_owned();
        let src = |re: &str| {
            // the Latin-1 bytes where a pattern has them (a byte string), else characters
            let b: Option<Vec<u8>> = re.chars().map(|c| u8::try_from(c as u32).ok()).collect();
            b.map_or_else(|| PStr::chars(re), |b| PStr::bytes(&b))
        };
        let mut cases: Vec<(PStr, &str)> = Vec::new();
        for (list, kind) in [
            (&unsupported[..], "unsupported"),
            (&untold[..], "untold"),
            (&invalid[..], "invalid"),
            (&taken[..], "taken"),
        ] {
            for re in list {
                cases.push((src(re), kind));
                cases.push((PStr::chars(re), kind));
            }
        }
        let mut feed = Vec::new();
        for (p, _) in &cases {
            feed.extend_from_slice(if p.utf8 { b"c" } else { b"b" });
            feed.extend_from_slice(crate::sha::hex(&p.b).as_bytes());
            feed.push(b'\n');
        }
        let script = r#"no warnings;
while (my $l = <STDIN>) {
  chomp $l; my $s = pack('H*', substr($l, 1)); if ($l =~ /^c/) { utf8::decode($s); utf8::upgrade($s) }
  my $re = eval { qr/$s/ };
  if (!defined $re) { print "-\n"; next }
  my $t = "$re"; utf8::encode($t) if utf8::is_utf8($t); print unpack('H*', $t), "\n";
}"#;
        let Some(out) = perl_run(script, &[], feed) else {
            return;
        };
        let out = String::from_utf8(out).unwrap();
        let perl: Vec<&str> = out.lines().collect();
        assert_eq!(perl.len(), cases.len());
        let mut bad = Vec::new();
        for ((p, kind), perl) in cases.iter().zip(perl) {
            let got = match Rx::new(p, Flags::default()) {
                Ok(rx) => {
                    if crate::sha::hex(&rx.qr().b) != perl {
                        bad.push(format!("the text of {p:?}: {:?}", lossy(rx.qr())));
                    }
                    "taken"
                }
                Err(RxErr::Compile(_)) => "invalid",
                Err(RxErr::Unsupported(_)) if perl == "-" => "untold",
                Err(RxErr::Unsupported(_)) => "unsupported",
                Err(RxErr::Limit(m)) => panic!("{p:?}: {m}"),
            };
            // held as characters, Perl takes a group name beyond ASCII
            let want = if p.b == "(?<\u{e9}>c)".as_bytes() {
                "unsupported"
            } else {
                *kind
            };
            if got != want || (perl == "-") != matches!(got, "invalid" | "untold") {
                bad.push(format!("{:?}: {got}, not {want}; perl {perl}", lossy(p)));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
        // the modifiers in the text, in Perl's order
        let all = Flags {
            i: true,
            m: true,
            s: true,
            x: true,
        };
        for (src, want) in [
            (PStr::ascii("a"), "(?^msix:a)"),
            (PStr::chars("\u{e9}"), "(?^umsix:\u{e9})"),
        ] {
            assert_eq!(Rx::new(&src, all).unwrap().qr().b, want.as_bytes());
        }
        // POSIX classes compile under both rules; Perl's largest counted repeat does
        assert!(Rx::new(&PStr::ascii("[[:alpha:]]x"), Flags::default()).is_ok());
        assert!(Rx::new(&PStr::chars("[[:alpha:]]x"), Flags::default()).is_ok());
        assert!(Rx::new(&PStr::ascii("a{65534}"), Flags::default()).is_ok());
    }

    #[test]
    fn deep_nesting_is_unsupported_not_a_crash() {
        let nest = |open: &str, n: usize| format!("{}a{}", open.repeat(n), ")".repeat(n));
        for open in ["(?:", "(", "(?=", "(?i:", "(?<n>"] {
            for n in [MAX_NEST + 1, 100_000] {
                let src = PStr::ascii(&nest(open, n));
                match Rx::new(&src, Flags::default()) {
                    Err(RxErr::Unsupported(m)) => {
                        assert!(m.contains("nested"), "{open} x {n}: {m}")
                    }
                    other => panic!("{open} x {n}: {:?}", other.map(|r| r.kind)),
                }
            }
        }
        // well inside the limit: compiles and matches
        let rx = Rx::new(&PStr::ascii(&nest("(?:", 100)), Flags::default()).unwrap();
        assert_eq!(rx.all(&Hay::new(&PStr::ascii("a"))).unwrap().len(), 1);
    }

    #[test]
    fn the_backtracking_engine_stops_at_its_limit() {
        // 2^28 ways to split the a's, and the prefilter (`$` as `(?m:$)`) matches at 0
        let s = PStr::ascii(&format!("{}\nb", "a".repeat(28)));
        let hay = Hay::new(&s);
        let src = PStr::ascii(r"^(?:(a)|a)+\1?$");
        let rx = Rx::with_limit(&src, Flags::default(), 1000).unwrap();
        assert!(matches!(rx.is_match(&hay), Err(RxErr::Limit(_))));
        assert_eq!(RxErr::EXIT, 70);
        // the same pattern with no limit (the spec patterns): Perl's answer
        let short = PStr::ascii("aaaaaaaa\nb");
        let rx = Rx::new(&src, Flags::default()).unwrap();
        assert_eq!(rx.is_match(&Hay::new(&short)), Ok(false));
        // the `wait` regex: a hard pattern well inside the limit
        let user = |src: &PStr| Rx::with_limit(src, Flags::default(), USER_BACKTRACK_LIMIT);
        let rx = user(&PStr::ascii("(?<=a)a+$")).unwrap();
        assert_eq!(rx.kind, ("fancy+prefilter", "fancy+prefilter"));
        let line = PStr::ascii(&format!("{}\n", "a".repeat(28)));
        assert_eq!(rx.all(&Hay::new(&line)).unwrap(), vec![vec![Some((1, 28))]]);
        // at its own limit (USER_BACKTRACK_LIMIT: Perl's alarm gives exit 70)
        let rx = user(&src).unwrap();
        assert!(matches!(rx.is_match(&hay), Err(RxErr::Limit(_))));
    }

    /// Twenty groups, each three times the one before: written out, more than any memory holds.
    #[test]
    fn a_chain_of_backreferences_makes_no_text_without_end() {
        let chain: String = (1..=20).map(|k| format!(r"(\{k}\{k}\{k})")).collect();
        let src = PStr::ascii(&format!("(a){chain}"));
        assert_eq!(src.b.len(), 196);
        let flat = Flags::default();
        let t = translate(&pattern_cps(&src), flat, Rules::Unicode).unwrap();
        assert!(t.pre.is_some_and(|p| p.len() < 4 * MAX_REF_TEXT));
        // the prefilter still lets every match through: 3^n of one letter for the n-th group
        let four = PStr::ascii(r"(a)(\1\1\1)(\2\2\2)(\3\3\3)");
        let rx = Rx::new(&four, flat).unwrap();
        let s = PStr::ascii(&format!("b{}", "a".repeat(1 + 3 + 9 + 27)));
        assert_eq!(rx.all(&Hay::new(&s)).unwrap()[0][0], Some((1, 41)));
        // a user's: Perl's from the start
        let user = Rx::user(&src, Reads::Span);
        assert!(matches!(user, Err(RxErr::Unsupported(_))));
    }

    #[test]
    fn a_deadline_stops_the_match() {
        use std::time::{Duration, Instant};
        let src = PStr::ascii(r"(?<=a)b");
        let line = PStr::ascii("ab ab ab");
        let hay = Hay::new(&line);
        let rx = Rx::new(&src, Flags::default())
            .unwrap()
            .until(Instant::now() + Duration::from_secs(600));
        assert_eq!(rx.all(&hay).unwrap().len(), 3);
        let rx = Rx::new(&src, Flags::default())
            .unwrap()
            .until(Instant::now());
        assert!(matches!(rx.all(&hay), Err(RxErr::Limit(_))));
        // the linear engine too, between the matches of all()
        let rx = Rx::new(&PStr::ascii("b"), Flags::default())
            .unwrap()
            .until(Instant::now());
        assert_eq!(rx.kind.0, "regex");
        assert!(matches!(rx.all(&hay), Err(RxErr::Limit(_))));
    }

    /// Patterns whose attempts go back more and more with each word end, with Perl's answer; and memo.rs gives
    /// fancy-regex's matches for every pattern of the cases it takes.
    #[test]
    fn a_slow_pattern_ends_with_the_same_matches() {
        use std::time::{Duration, Instant};
        let slow = [
            (
                r"(?<!x)(?:(?:asked|\w+ed)(?: and (?:asked|\w+ed))?(?:, |,? and )?)*(?=\z)",
                "confirmed, ",
            ),
            (r"(?<=;)(\s*)((?:a|b|ab)+)(?=\.)", "ab"),
            (r"(?<!x)(?:a+)+(?!a)b", "a"),
            (r"(?!y)(?:a|a)*?c", "a"),
        ];
        for (p, word) in slow {
            let rx = Rx::new(&PStr::ascii(p), Flags::default()).unwrap();
            for (n, end) in [(3, " x"), (60, " x"), (60, ".c"), (400, " x")] {
                let s = PStr::ascii(&format!("z;{}{end}", word.repeat(n)));
                let at = Instant::now();
                let own = rx.all(&Hay::new(&s)).unwrap();
                assert!(at.elapsed() < Duration::from_secs(30), "{p} {n}");
                // by memo.rs from the start
                let Ok(Engine::Fancy {
                    slow: Some(slow),
                    pre,
                    ..
                }) = &rx.uni
                else {
                    panic!("{p}");
                };
                let t = std::str::from_utf8(&s.b).unwrap();
                let first = slow
                    .captures_at(t, 0, pre.as_ref(), None, &Work::of(t.len()))
                    .unwrap();
                assert_eq!(own.first(), first.as_ref(), "{p} {n}");
                assert!(slow.memo.get().unwrap().is_some(), "{p}");
            }
        }
        let (mut taken, mut not) = (0, 0);
        for c in CASES {
            let src = if c.2 {
                PStr::chars(c.0)
            } else {
                PStr::bytes(c.0.as_bytes())
            };
            let raw = PStr::bytes(c.3);
            let s = if c.4 == "text" { text(&raw) } else { raw };
            let Ok(rx) = Rx::new(&src, Flags::parse(c.1).unwrap()) else {
                continue;
            };
            let Ok(Engine::Fancy {
                slow: Some(slow),
                re,
                pre,
            }) = &rx.uni
            else {
                continue;
            };
            let hay = Hay::new(&s);
            let t = &hay.prep().buf;
            if memo::Memo::new(&slow.exact, slow.groups).is_none() {
                not += 1;
                continue;
            }
            taken += 1;
            let mine = slow
                .captures_at(t, 0, pre.as_ref(), None, &Work::of(t.len()))
                .unwrap();
            let own = attempt(re, t, 0, false, slow.groups).unwrap();
            assert_eq!(mine, own, "{:?} on {t:?}", c.0);
        }
        println!("{taken} patterns by memo.rs, {not} not taken");
        assert!(taken > 20);
    }

    /// Made patterns on made texts: memo.rs gives fancy-regex's match and groups. The kinds are those whose
    /// outcome could hang on more than a choice and its position: groups, lazy, counted and nested repeats,
    /// lookarounds, atomic groups. (Beside the port the same generator was held against Perl.)
    #[test]
    fn the_memory_changes_no_match() {
        struct Made(u64, usize);
        impl Made {
            fn one<'a>(&mut self, l: &[&'a str]) -> &'a str {
                l[self.below(l.len())]
            }
            fn below(&mut self, n: usize) -> usize {
                self.0 ^= self.0 << 13;
                self.0 ^= self.0 >> 7;
                self.0 ^= self.0 << 17;
                (self.0 >> 20) as usize % n
            }
            fn atom(&mut self, depth: usize, inside: bool) -> String {
                let k = self.below(if depth == 0 { 45 } else { 100 });
                let part = |m: &mut Made, open: &str, inside| {
                    format!("{open}{})", m.branches(depth - 1, inside))
                };
                match k {
                    0..45 => self
                        .one(&["a", "b", "c", "a", "b", "[ab]", "[^a]", ".", "(?:ab)"])
                        .into(),
                    45..60 => part(self, "(?:", inside),
                    60..75 if !inside => {
                        self.1 += 1;
                        part(self, "(", false)
                    }
                    60..80 => part(self, "(?=", true),
                    80..85 => part(self, "(?!", true),
                    85..91 => self
                        .one(&["(?<=a)", "(?<=ab)", "(?<=a|b)", "(?<!b)", "(?<!ab)"])
                        .into(),
                    91..96 => part(self, "(?>", true),
                    _ => self.one(&[r"\b", r"\A", r"\z", r"\B"]).into(),
                }
            }
            fn branches(&mut self, depth: usize, inside: bool) -> String {
                let mut out = String::new();
                for i in 0..=self.below(3) {
                    out += if i > 0 { "|" } else { "" };
                    for _ in 0..=self.below(3) {
                        let a = self.atom(depth, inside);
                        let bare =
                            a.starts_with('\\') || a.starts_with("(?=") || a.starts_with("(?!");
                        let bare = bare || a.starts_with("(?<");
                        let q = [
                            "", "", "", "*", "+", "?", "*?", "+?", "{2}", "{1,2}", "{2,}",
                        ];
                        out += &a;
                        out += if bare { "" } else { self.one(&q) };
                    }
                }
                out
            }
        }
        let mut made = Made(0x2027_0101, 0);
        let (mut taken, mut hits) = (0, 0);
        for _ in 0..4_000 {
            made.1 = 0;
            let p = made.branches(3, false);
            let groups = made.1;
            let Some(m) = memo::Memo::new(&p, groups) else {
                continue;
            };
            let re = fancy(&p, usize::MAX).unwrap();
            taken += 1;
            let work = Work::of(0);
            for _ in 0..4 {
                let t: String = (0..made.below(9))
                    .map(|_| made.one(&["a", "b", "c"]))
                    .collect();
                let mut s = memo::Search::new(&m, &t, None, &work).unwrap();
                let mine = (0..=t.len()).find_map(|i| s.at(i).unwrap());
                let own = attempt(&re, &t, 0, false, groups).unwrap();
                hits += usize::from(own.is_some());
                assert_eq!(mine, own, "{p} on {t}");
            }
        }
        assert!(taken > 1_000 && hits > 1_000, "{taken} {hits}");
    }

    /// The budget is one for all starts of a search and for all matches of a global one, and counts work, not
    /// starts.
    #[test]
    fn a_budget_is_for_the_whole_search() {
        // here-documents that never close, and one that does: more of them than a few are no end
        let doc =
            r#"<<-?[ \t]*(['"]?)([A-Za-z_][A-Za-z0-9_]*)\1[^\n]*\n.*?\n[ \t]*\2[ \t]*(?=\n|\z)"#;
        let re = Rx::new(&PStr::ascii(doc), Flags::parse("s").unwrap()).unwrap();
        assert_eq!(re.remembered(), Some(false));
        let open: String = ('A'..='H').map(|c| format!("x=$((1 << {c}))\n")).collect();
        let t = format!(
            "{open}cat > n.md <<'DOC'\n{}DOC\n",
            "some words of a note\n".repeat(600)
        );
        let l = re.all(&Hay::new(&PStr::ascii(&t))).unwrap();
        let at = t.find("<<'DOC").unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!(l[0][0], Some((at, t.len() - 1)));
        // each match alone is within the limits, all of them together are not
        let one = format!("<<A{}\nx\nA\n", "B".repeat(90));
        let all = |n: usize| re.all(&Hay::new(&PStr::ascii(&one.repeat(n))));
        assert_eq!(all(8).unwrap().len(), 8);
        assert!(matches!(all(500), Err(RxErr::Limit(_))));
    }

    /// What the search by memo.rs finds from a start on is the answer for all the rest: it is not asked again for
    /// the next start. And the prefilter reads no more than its share.
    #[test]
    fn a_search_is_made_once() {
        let spent = |re: &str, t: &str| {
            let rx = Rx::new(&PStr::ascii(re), Flags::default()).unwrap();
            let (s, work) = (PStr::ascii(t), Work::of(t.len()));
            let had = (work.steps.get(), work.pre.get());
            let hit = rx.captures_with(&Hay::new(&s), 0, None, &work).unwrap();
            assert_eq!(hit, None, "{re}");
            (had.0 - work.steps.get(), had.1 - work.pre.get())
        };
        let list = r"(?<!x)(?:(?:asked|\w+ed)(?: and (?:asked|\w+ed))?(?:, |,? and )?)*(?=\z)";
        let (a, b) = (
            spent(
                &format!("{list}(?<=Y)"),
                &format!("{}X", "asked, ".repeat(300)),
            )
            .0,
            spent(
                &format!("{list}(?<=Y)"),
                &format!("{}X", "asked, ".repeat(600)),
            )
            .0,
        );
        assert!(b < 5 * a, "{a} steps, and {b} for twice the text");
        // a path at each place, and none that counts
        let path = r"(?<![\w.\/~-])/tmp/[^\s]*[a-z]";
        let n = 20_000;
        let at = Instant::now();
        let t = format!("x{}x", "/tmp/".repeat(n));
        let (_, read) = spent(path, &t);
        println!(
            "{n} paths: {read} bytes by the prefilter, {:?}",
            at.elapsed()
        );
        // what the prefilter itself reads from each start to the end of its match: a little for each, not the
        // rest of the line, and the search counts that much
        let rx = Rx::new(&PStr::ascii(path), Flags::default()).unwrap();
        let Ok(Engine::Fancy { pre: Some(pre), .. }) = &rx.uni else {
            panic!("a prefilter");
        };
        let (mut p, mut own, mut finds) = (0, 0, 0);
        while let Some(m) = pre.find_at(t.as_bytes(), p) {
            own += m.end() - p;
            finds += 1;
            p = m.start() + 1;
        }
        own += t.len() - p;
        assert_eq!(finds, n);
        assert!(own < 20 * n, "{own} bytes for {n} starts");
        assert_eq!(read, own + finds + 1);
        // past its share the search goes on without it, and finds the match that is there
        let t = format!("{t} /tmp/a b");
        let (s, work) = (PStr::ascii(&t), Work::of(t.len()));
        work.pre.set(1_000);
        let hit = rx.captures_with(&Hay::new(&s), 0, None, &work).unwrap();
        assert_eq!(hit.unwrap()[0], Some((t.len() - 8, t.len() - 2)));
        assert_eq!(work.pre.get(), 0);
        // and so does one of memo.rs alone, past the starts that the first engine tries
        let many = format!("{} /tmp/a b", "x/tmp/ ".repeat(STARTS + 50));
        let hit = rx.captures_at(&Hay::new(&PStr::ascii(&many)), 0).unwrap();
        assert_eq!(hit.unwrap()[0], Some((many.len() - 8, many.len() - 2)));
    }

    /// Perl's `fc` names the characters of [`SEVERAL`].
    #[test]
    fn the_characters_that_fold_to_several_are_perls() {
        if !perl_unicode_13() {
            return;
        }
        let script = r#"no warnings; for my $c (0 .. 0x10FFFF) { next if $c >= 0xD800 && $c <= 0xDFFF;
            print "$c\n" if length(CORE::fc(chr $c)) > 1 }"#;
        let Some(out) = perl_run(script, &[], Vec::new()) else {
            return;
        };
        let want: Vec<u32> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| l.parse().unwrap())
            .filter(|c| *c != 0xDF)
            .collect();
        let mine = SEVERAL.iter().flat_map(|(a, b)| *a..=*b);
        assert_eq!(mine.collect::<Vec<_>>(), want);
    }

    /// Past the limits a search gives no answer, and soon: a pattern memo.rs does not take, and one that reads
    /// the rest of the text at every place.
    #[test]
    fn a_search_without_end_is_no_answer() {
        for (p, t, memo) in [
            (r"^(?:(a)|a)+\1?$", format!("{}\nb", "a".repeat(40)), false),
            (
                r"(?<!x)(?:(?!.*yy).)+z(?=q)",
                format!("{}zq yy", "ab ".repeat(6_000)),
                true,
            ),
        ] {
            let rx = Rx::new(&PStr::ascii(p), Flags::default()).unwrap();
            assert_eq!(rx.remembered(), Some(memo), "{p}");
            let at = Instant::now();
            let r = rx.is_match(&Hay::new(&PStr::ascii(&t)));
            assert!(matches!(r, Err(RxErr::Limit(_))), "{p}: {r:?}");
            // under 2 s in a release build (the port's notes); a test build takes far longer
            println!("{p}: {:?}", at.elapsed());
        }
    }

    /// `/i` with the characters that fold to several letters, against Perl: literals, runs that folds
    /// overlap in, quantifiers, groups, alternatives, classes and lookarounds, over words spelled every way.
    #[test]
    fn folds_to_several_letters_are_perls() {
        let patterns = [
            "confirmed",
            "fi",
            "f",
            "i",
            "ff",
            "ffi",
            "affix",
            "office",
            "stop",
            "st",
            "ss",
            "s",
            "sst",
            "tests?",
            "tess?t",
            "pass(?:es|ed)?",
            "po?st",
            "fi+",
            "f+i",
            "(f)(i)",
            "(fi)x?",
            "f(?:i|x)",
            "(?:stop|wait|hold)",
            "(?:un)?confirm\\w*",
            "(?:first|last|off)",
            "[fi]",
            "[a-z]",
            "[^f]",
            "\\bfi",
            "fi\\b",
            "(?<!con)firm",
            "(?<=con)firm",
            "(?=fi)\\w+",
            "(?!fi)\\w+",
            "\\w+ed",
            "(?<!st)op",
            "(?<=st)op",
            "(?<!s)top",
            "(?<=o)ffi",
            "(?<!fi)x",
            "(?<=fi)x",
            "st(?!op)",
            "ss?t",
            "(?:st|x)op",
            "(?:off|offi)ce",
            "(?:o|of)f",
            "(?:pas|past)",
            "(?:te|tes)t",
            "(?-i:fi)x",
            "fi{2}",
            "(?:fi){2}",
            "s{2}",
            "f f",
            "xst\\.",
            "au\u{df}er",
            "au\u{df}+er",
            "\u{fb01}",
            "mis{1}t",
            "a{fi}",
            "\\Astopp?\\z",
            "(?:a|fi|b)x",
            "(?:ff|f)i",
            "sss",
            "ssss",
            "fluff",
            "(?>fi)x",
            "of|a",
            "(?:off|x)\\w",
            "(?:of|to)$",
            "(?:off(?:er)?|la)",
            "x|(?:of)",
            "(?:a|of|s)",
            "(?:pas|tes)t?",
            "[ab]|of",
            "(?:of+|a)",
            "\\bof|ab",
            "tes\\.|of",
            "(?:of f|a)",
            "(?:has|less|pass)(?![a-z])",
            "(?:has|less|pass|\u{434}\u{456})(?![a-z])",
            "green|pass(?:es|ed)?|done",
            "green|pass(?:es|ed)?|done|\u{434}\u{456}",
            "(?:x|\\x{2019})\\W|pass|done",
            "(?:pa|pass)t?",
            "(?:done|spa|pass|off)",
            "(?:ss|done)",
            "(?:pas x|done)",
            "sssssssssssssss",
            "s ffffffffffffffffi",
            "a|",
            "k",
            "\u{17f}t",
            "of|ab",
            "of|abc",
            "(?:a|of|s)",
            "(?:of|a|s)",
            "(?:zz|of|a)",
            "(?:of|b|a)",
            "(?:off|xyz)\\w",
            "(?:of|a )",
            "(?:of|ab )",
            "(?:of f|ab)",
            "(?:of|x\\.)",
            "(?:of|xy\\.)",
            "(?:of|n't)",
            "(?:of|12)",
            "(?:of|)",
            "(?:of|k)",
            "(?:of|o)",
            "(?:of|ab?)",
            "(?:of|ab+)",
            "(?:of|a+)",
            "(?:of|ok(?:ay)?)",
            "(?:of|\\w+ed)",
            "(?:of|yes|x\\w)",
            "(?:of?|yes)",
            "(?:yes|of+)",
            "(?:yes|of{1})",
            "(?:of\\w|yes)",
            "(?:of(?=.)|yes)",
            "(?:of(?:x|.)|yes)",
            "(?:of|ab(?!b))",
            "(?:pos|a)",
            "(?:pos|tes)",
            "(?:of|\u{434}\u{456}\u{43c})",
            "(?:of|\u{432})",
            "(?:of|\u{4e00})",
            "(?:of|\u{4e00}\u{4e01})",
            "(?:tes|x|pos)e?",
        ];
        let words = [
            "confirmed",
            "con\u{fb01}rmed",
            "CON\u{fb01}RMED",
            "\u{fb01}",
            "\u{fb00}",
            "\u{fb00}i",
            "f\u{fb01}",
            "\u{fb03}",
            "\u{fb03}x",
            "\u{fb01}x",
            "a\u{fb03}x",
            "o\u{fb03}ce",
            "o\u{fb00}ice",
            "of\u{fb01}ce",
            "\u{fb06}op",
            "\u{fb05}opp",
            "s\u{fb06}",
            "\u{df}t",
            "\u{1e9e}",
            "te\u{df}t",
            "te\u{fb06}s",
            "pa\u{df}ed",
            "PA\u{1e9e}ES",
            "po\u{fb06}",
            "\u{17f}\u{fb06}",
            "\u{17f}t",
            "au\u{df}er",
            "ausser",
            "AUSSER",
            "au\u{df}\u{df}er",
            "\u{fb01}r\u{fb06}",
            "la\u{fb06}",
            "o\u{fb00}",
            "un\u{fb01}rm",
            "s\u{df}",
            "\u{df}s",
            "\u{df}\u{df}",
            "sss",
            "\u{fb02}u\u{fb00}",
            "\u{fb04}",
            "\u{fb01}\u{fb01}",
            "\u{fb01}fi",
            "x\u{fb06}.",
            "mi\u{fb06}",
            "a{\u{fb01}}",
            "\u{212a}",
            "\u{149} fi",
            "f\u{131}",
            "o\u{fb00} f",
            "xo\u{fb00}.",
            "te\u{df}",
            "pa\u{df}",
            "pas\u{fb06}",
            "pas\u{df}",
            "ha\u{df} b",
            "pa\u{df} x",
            "bypas\u{fb06}",
            "\u{df}s\u{df}s\u{df}s\u{df}s\u{df}s\u{df}",
            "s fff\u{fb00}fff\u{fb00}ff\u{fb00}f\u{fb03}",
        ];
        let script = r#"no warnings; use utf8; binmode STDIN, ':utf8';
my @l = map { chomp; $_ } <STDIN>; my $n = shift @l; my @p = splice @l, 0, $n;
for my $p (map { my $x = $_; $x =~ /[^\x00-\x7f]/ ? ($x, $x) : do { utf8::encode($x); ($_, $x) } } @p) { for my $t (@l) {
  my @m; my $q = qr/$p/i;
  while ($t =~ /$q/g) { push @m, join ',', map { defined $-[$_] ? do { my $a = substr $t, 0, $-[$_]; my $b = substr $t, 0, $+[$_]; utf8::encode($_) for $a, $b; length($a) . '-' . length($b) } : 'x' } 0 .. $#+ }
  print "@m\n" } }"#;
        let feed = format!(
            "{}\n{}\n{}\n",
            patterns.len(),
            patterns.join("\n"),
            words.join("\n")
        );
        let Some(out) = perl_run(script, &[], feed.into_bytes()) else {
            return; // no perl, and STORE_NO_PERL=1
        };
        let out = String::from_utf8(out).unwrap();
        let mut lines = out.lines();
        let (mut bad, mut folded) = (Vec::new(), 0);
        // each pattern as characters, and as bytes where it can be
        for (p, chars) in patterns
            .iter()
            .flat_map(|p| [(p, true), (p, !p.is_ascii())])
        {
            let src = if chars {
                PStr::chars(p)
            } else {
                PStr::ascii(p)
            };
            let rx = Rx::new(&src, Flags::parse("i").unwrap()).unwrap();
            for w in words {
                let s = PStr::chars(w);
                let one =
                    |s: &Option<(usize, usize)>| s.map_or("x".into(), |(a, b)| format!("{a}-{b}"));
                let g = rx.all(&Hay::new(&s)).unwrap();
                let l: Vec<String> = g
                    .iter()
                    .map(|g| g.iter().map(one).collect::<Vec<_>>().join(","))
                    .collect();
                let (got, want) = (l.join(" "), lines.next().unwrap());
                folded += usize::from(!want.is_empty() && !w.is_ascii());
                if got != want {
                    bad.push(format!(
                        "/{p}/i {chars} on {w:?}: perl {want:?}, native {got:?}"
                    ));
                }
            }
        }
        assert!(folded > 300, "{folded}");
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// The three readings of a spec string (T12-Q1), on lines where they differ (perl 5.34.1's
    /// spans: tests/vectors/regex-spans/README.md "Readers").
    #[test]
    fn the_three_readings_hold_a_spec_string_as_they_say() {
        assert!(!Reading::Core.pattern(r"\w+", false).utf8);
        assert!(Reading::Core.pattern("·", true).utf8);
        assert!(Reading::Skills.pattern(r"\w+", false).utf8);
        assert!(Reading::Skills.pattern("·", true).utf8);
        assert!(!Reading::Watch.pattern(r"\w+", false).utf8);
        assert!(!Reading::Watch.pattern("·", true).utf8);
        let spans = |r: Reading, re: &str, chars: bool, text: &[u8]| -> Vec<(usize, usize)> {
            let rx = Rx::new(&r.pattern(re, chars), Flags::default()).unwrap();
            let s = PStr::bytes(text);
            rx.all(&Hay::new(&s))
                .unwrap()
                .iter()
                .map(|g| g[0].unwrap())
                .collect()
        };
        // an ASCII string: bytes for core and watch (ASCII rules), characters for skills
        // (Unicode rules: the byte E9 is é, a word character)
        assert_eq!(spans(Reading::Core, r"\w+", false, b"\xe9 a"), vec![(2, 3)]);
        assert_eq!(
            spans(Reading::Watch, r"\w+", false, b"\xe9 a"),
            vec![(2, 3)]
        );
        assert_eq!(
            spans(Reading::Skills, r"\w+", false, b"\xe9 a"),
            vec![(0, 1), (2, 3)]
        );
        // a non-ASCII string: characters for core and skills (U+00B7 is the byte B7 of a byte
        // string), its UTF-8 bytes for watch
        for r in [Reading::Core, Reading::Skills] {
            assert_eq!(spans(r, "·", true, b"\xb7"), vec![(0, 1)]);
            assert_eq!(spans(r, "·", true, b"\xc2\xb7"), vec![(1, 2)]);
        }
        assert_eq!(spans(Reading::Watch, "·", true, b"\xb7"), vec![]);
        assert_eq!(spans(Reading::Watch, "·", true, b"\xc2\xb7"), vec![(0, 2)]);
    }

    /// One differential case: a pattern (as characters when `chars`), modifiers, an input, a
    /// mode (`bytes`, or `text` for util::text).
    struct Case(
        &'static str,
        &'static str,
        bool,
        &'static [u8],
        &'static str,
    );

    const CASES: &[Case] = &[
        Case(r"a$", "", false, b"xa\n", "bytes"),
        Case(r"a$", "", false, b"xa\n\n", "bytes"),
        Case(r"a\Z", "", false, b"a\n", "bytes"),
        Case(r"a\z", "", false, b"a\n", "bytes"),
        Case(r"^a", "m", false, b"a\na\n", "bytes"),
        Case(r"^", "m", false, b"a\nb\n", "bytes"),
        Case(r"a$", "m", false, b"a\na\n", "bytes"),
        Case(r"(?m)^b|c$", "", false, b"b\nc\nb", "bytes"),
        Case(r"a.c", "", false, b"a\nc abc", "bytes"),
        Case(r"a.c", "s", false, b"a\nc abc", "bytes"),
        Case(r"a b # comment", "x", false, b"ab a b", "bytes"),
        Case(r"[a b]+", "x", false, b"a b", "bytes"),
        Case(r"x{2,3}?", "", false, b"xxxx", "bytes"),
        Case(r"x{,2}y", "", false, b"xxxy", "bytes"),
        Case(r"x{ 1 , 2 }y", "", false, b"xxxy", "bytes"),
        Case(r"x{a}", "", false, b"x{a}", "bytes"),
        Case(r"{x}", "", false, b"{x}", "bytes"),
        Case(r"[&&a]+", "", false, b"&&a--~~", "bytes"),
        Case(r"[a--b~~]+", "", false, b"a--b~~", "bytes"),
        Case(r"[[a]+", "", false, b"[a[", "bytes"),
        Case(r"[]a]+", "", false, b"]a]", "bytes"),
        Case(r"[^]a]+", "", false, b"]a]bc", "bytes"),
        Case(r"[a-]+", "", false, b"a-a", "bytes"),
        Case(r"[\d-z]+", "", false, b"1-z", "bytes"),
        Case(r"[\w.]+", "", false, b"a.b c", "bytes"),
        Case(r"\y\<\>", "", false, b"y<>", "bytes"),
        Case(r"\x41\x{42}\101\o{103}\cD", "", false, b"ABAC\x04", "bytes"),
        Case(r"\t\n\r\f\e\a", "", false, b"\t\n\r\x0C\x1B\x07", "bytes"),
        Case(
            r"(a)(?:b)(?<n>c)\k<n>\g1\g{-2}",
            "",
            false,
            b"abcca a",
            "bytes",
        ),
        Case(r"(a)(b)\g{-1}", "", false, b"abb", "bytes"),
        Case(r"(?<q>['\x22]).*?\k<q>", "", false, b"x 'a' \"b\"", "bytes"),
        Case(r"(?<=a)b", "", false, b"ab cb", "bytes"),
        Case(r"(?<!a)b", "", false, b"ab cb", "bytes"),
        Case(r"a(?!b)", "", false, b"ab ac", "bytes"),
        Case(r"(?>a+)b", "", false, b"aab", "bytes"),
        Case(r"a++b", "", false, b"aab", "bytes"),
        Case(r"a*+a", "", false, b"aaa", "bytes"),
        Case(r"(?i)abc", "", false, b"ABC aBc", "bytes"),
        Case(r"a(?i:b)c", "", false, b"aBc aBC", "bytes"),
        Case(r"a(?i)b|c", "", false, b"aB C", "bytes"),
        Case(r"(?^i:a)(?-i:b)", "i", false, b"AB Ab", "bytes"),
        Case(r"abc", "i", false, b"ABC", "bytes"),
        Case(r"\bé", "", false, "xé é".as_bytes(), "bytes"),
        Case(r"\bé", "", false, "xé é".as_bytes(), "text"),
        Case(r"(?=\w)\bx\b", "", false, "éx x".as_bytes(), "bytes"),
        Case(r"(?=\w)\bx\b", "", false, "éx x".as_bytes(), "text"),
        Case(r"\w+", "", false, "żółw ab".as_bytes(), "text"),
        Case(r"\w+", "", false, "żółw ab".as_bytes(), "bytes"),
        Case(
            r"\s+",
            "",
            false,
            "a\u{85}\u{a0}\u{2028}b".as_bytes(),
            "text",
        ),
        Case(r"\s+", "", false, b"a\x85\xa0b", "bytes"),
        Case(r"\d+", "", false, "1\u{663}2".as_bytes(), "text"),
        Case(
            r"\h+\v+\R",
            "",
            false,
            "\u{a0}\t\u{2028}\r\n\r\n".as_bytes(),
            "text",
        ),
        Case(r"\H\V\N", "", false, b"ab\nc", "bytes"),
        Case(r"\p{L}+", "", false, "aé b".as_bytes(), "bytes"),
        Case(r"\P{L}+", "", false, "aé b".as_bytes(), "text"),
        Case(r"\x{e9}", "", false, b"\xe9", "bytes"),
        Case(r"\x{100}|\xe9", "", false, b"\xe9", "bytes"),
        Case(r"\N{U+E9}", "", false, b"\xe9", "bytes"),
        Case(r"[\x{e9}-\x{ff}]+", "", false, b"\xe9\xff", "bytes"),
        Case("é+", "", true, "éé".as_bytes(), "text"),
        Case("é+", "", true, b"\xe9\xe9", "bytes"),
        Case("[à-ÿ]+", "", true, b"\xc3\xa9\xe9", "bytes"),
        Case("·", "", true, "a·b".as_bytes(), "text"),
        Case("·", "", false, "a·b".as_bytes(), "text"),
        Case("·", "", false, "a·b".as_bytes(), "bytes"),
        Case(r".", "", false, b"\xed\xa0\x80a", "text"),
        Case(r"[^a]", "", false, b"\xf4\x90\x80\x80a", "text"),
        Case(r"x*", "", false, b"axxb", "bytes"),
        Case(r"\b", "", false, b"ab cd", "bytes"),
        Case(r"(a)|(b)", "", false, b"ab", "bytes"),
        Case(r"(?:(a)|b)+", "", false, b"ab", "bytes"),
        Case(r"(?#note)a", "", false, b"a", "bytes"),
        Case(r"a\.b\/c\-d", "", false, b"a.b/c-d", "bytes"),
        Case(r"[\]\\\-]+", "", false, b"]\\-", "bytes"),
        Case(r"[\b]", "", false, b"\x08", "bytes"),
        Case(r"\Qa.b", "", false, b"Qa.b", "bytes"),
        Case(r"\12", "", false, b"\n", "bytes"),
        Case(r"(a)\1", "", false, b"aa", "bytes"),
        // the backtracking engine under ASCII rules (the Latin-1 copy)
        Case(r"(?=a)a\xe9", "", false, b"a\xe9 a\xc3\xa9", "bytes"),
        Case(r"(?<=\xe9)x", "", false, b"\xe9x \xc3x", "bytes"),
        Case(r"\bx(?=y)", "", false, b"\xe9xy axy", "bytes"),
        Case(r"\Bx(?=y)", "", false, b"\xe9xy axy", "bytes"),
        Case(r"(?=\xe9)\xe9", "i", false, b"\xc9\xe9", "bytes"),
        Case(r"[\x80-\xff]+(?=a)", "", false, b"x\x80\xffa", "bytes"),
        Case(r"\s+(?=\S)", "", false, b"a\x85\xa0 \x0bb", "bytes"),
        Case(r".+(?=b$)", "", false, b"\xff\xfeb\n", "bytes"),
        Case(r"(?=\w)\w+\b", "", false, "żółw ab".as_bytes(), "text"),
        Case(r"(.)\1", "", false, "ééx".as_bytes(), "text"),
        Case(r"(.)\1", "", false, "ééx".as_bytes(), "bytes"),
        // a backreference's prefilter piece: the group's assertions and /i do not carry over
        Case(r"(\bfoo)\1", "", false, b"foofoo", "bytes"),
        Case(r"(^a)\1", "", false, b"aa", "bytes"),
        Case(r"(a$)\1", "", false, b"aa", "bytes"),
        Case(r"(\Ba)\1", "", false, b"xaa", "bytes"),
        Case(r"(?i:(a))\1", "", false, b"AA aa", "bytes"),
        Case(r"(?i:(?<q>x))\k<q>", "", false, b"XX", "bytes"),
        Case("(?i:(é))\\1", "", true, "ÉÉ".as_bytes(), "text"),
        Case(r"(a)\1", "i", false, b"aA", "bytes"),
        Case(r"(?i)(a)\1", "", false, b"aA", "bytes"),
        // a bare (?i) ends with its group, its later branches included
        Case(r"((?i)a)\1", "", false, b"Aa aA AA", "bytes"),
        Case(r"((?i)a)b(?=x)", "", false, b"Abx aBx", "bytes"),
        Case(r"(?i)(a)(?-i)\1", "", false, b"Aa AA", "bytes"),
        Case(r"(a(?i)b|c)\1", "", false, b"abAB cC CC", "bytes"),
        Case(r"(?i:a(?-i)b)c", "", false, b"Abc ABc AbC", "bytes"),
        // POSIX classes under Unicode rules, with and without /i
        Case(r"[[:alpha:]]+", "", false, "é ab".as_bytes(), "text"),
        Case(r"[[:upper:]]+", "", false, "aB ª ǅ Ⅻ ⓐ".as_bytes(), "text"),
        Case(r"[[:upper:]]+", "i", false, "aB ª ǅ Ⅻ ⓐ".as_bytes(), "text"),
        Case(r"[[:^lower:]]+", "i", false, "aB ª ǅ 1".as_bytes(), "text"),
        Case(
            r"[[:punct:][:digit:]]+",
            "",
            false,
            "a!¡٣¿~b".as_bytes(),
            "text",
        ),
        Case(
            r"[[:print:]]+",
            "",
            false,
            "a\u{a0}\u{85}b\t".as_bytes(),
            "text",
        ),
        Case(r"[[:xdigit:]]+", "i", false, "fF０ｆg".as_bytes(), "text"),
        Case(r"[[:cntrl:]]+", "", false, b"a\x7f\x85\x9f\xa0", "bytes"),
        Case(r"[[:alpha:]]+(?=\xe9)", "", false, b"ab\xe9", "bytes"),
        // each stand-in its own: a class or literal that names one matches it alone
        Case(
            r"\x{870}",
            "",
            false,
            "\u{870}\u{871}\u{10fffd}".as_bytes(),
            "text",
        ),
        Case(r"[\x{870}]", "", false, "\u{871}\u{898}".as_bytes(), "text"),
        Case(
            r"[\x{10000}-\x{10FFFF}]",
            "",
            false,
            "\u{870}\u{a7c0}\u{10570}".as_bytes(),
            "text",
        ),
        Case(
            r"[^\x00-\x{FFFF}]",
            "",
            false,
            "a\u{10570}\u{10fffd}".as_bytes(),
            "text",
        ),
        Case(r"[^\x{10FFFD}]", "", false, b"\xed\xa0\x80", "text"),
        Case(
            r"(.)\1",
            "",
            false,
            "\u{870}\u{871} \u{870}\u{870}".as_bytes(),
            "text",
        ),
        Case(r"(.)\1", "", false, b"\xed\xa0\x80\xed\xb0\x80", "text"),
        Case(r"[\x{D800}-\x{DFFF}]", "", false, b"a\xed\xa0\x80b", "text"),
        // an empty match steps one character of a character string
        Case(r"x*", "", false, "é".as_bytes(), "text"),
        Case(r"\b|é", "", false, "aé b".as_bytes(), "text"),
        // Perl's limits
        Case(r"a{65534}", "", false, b"aaa", "bytes"),
        Case(r"a{65535}", "", false, b"aaa", "bytes"),
        Case(r"a{0,65535}", "", false, b"aaa", "bytes"),
        Case(r"(?i)*a", "", false, b"a", "bytes"),
    ];

    /// Cases whose answer depends on Perl's Unicode version: run only against a perl whose
    /// `\w` does not take U+0870 (Unicode 13, perl 5.34; perl 5.36 has Unicode 14).
    const CASES_UNICODE_13: &[Case] = &[
        Case(r"\W+", "", false, "\u{870}\u{10ffff}a".as_bytes(), "text"),
        // U+A7C0 and U+A7C1 are a case pair from Unicode 14 on
        Case(
            r"\x{A7C1}",
            "i",
            false,
            "\u{a7c0}\u{870}\u{a7c1}".as_bytes(),
            "text",
        ),
    ];

    fn perl_word_has_870() -> bool {
        std::process::Command::new("perl")
            .args(["-e", r#"my $c = chr(0x870); print $c =~ /\w/ ? 1 : 0"#])
            .output()
            .is_ok_and(|o| o.stdout == b"1")
    }

    #[test]
    fn spans_are_perls_on_the_differential_cases() {
        // one line per case: pattern hex, chars, flags, mode, input hex -> spans as JSON
        let script = r#"no warnings;
sub unhex { pack "H*", $_[0] }
while (my $l = <STDIN>) {
  chomp $l; my ($re, $chars, $fl, $mode, $in) = split /\t/, $l, -1;
  $re = unhex($re); utf8::decode($re) if $chars;
  my $s = unhex($in);
  if ($mode eq 'text' && $s =~ /[\x80-\xff]/) { my $c = $s; $s = $c if utf8::decode($c) }
  my $q = eval { length $fl ? qr/(?$fl)$re/ : qr/$re/ };
  unless ($q) { print "ERR\n"; next }
  my $off = sub { my $x = substr($s, 0, $_[0]); utf8::encode($x) if utf8::is_utf8($x); length $x };
  my @m;
  while ($s =~ /$q/g) {
    my @g;
    for my $i (0 .. $#+) { push @g, defined $-[$i] ? "[" . $off->($-[$i]) . "," . $off->($+[$i]) . "]" : "null" }
    push @m, "[" . join(",", @g) . "]";
  }
  print "[", join(",", @m), "]\n";
}"#;
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let mut feed = String::new();
        let mut cases: Vec<&Case> = CASES.iter().collect();
        if perl_word_has_870() {
            eprintln!("left out: CASES_UNICODE_13 (this perl's \\w takes U+0870, Unicode 14+)");
        } else {
            cases.extend(CASES_UNICODE_13);
        }
        for c in &cases {
            feed.push_str(&format!(
                "{}\t{}\t{}\t{}\t{}\n",
                hex(c.0.as_bytes()),
                if c.2 { 1 } else { 0 },
                c.1,
                c.4,
                hex(c.3)
            ));
        }
        // written beside the reading: perl answers while it reads
        let Some(out) = perl_run(script, &[], feed.into_bytes()) else {
            return; // no perl, and STORE_NO_PERL=1
        };
        let answers = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = answers.lines().collect();
        assert_eq!(lines.len(), cases.len());
        let mut bad = Vec::new();
        for (c, want) in cases.iter().zip(lines) {
            let src = if c.2 {
                PStr::chars(c.0)
            } else {
                PStr::bytes(c.0.as_bytes())
            };
            let raw = PStr::bytes(c.3);
            let s = if c.4 == "text" { text(&raw) } else { raw };
            let got = match Rx::new(&src, Flags::parse(c.1).unwrap()) {
                Err(_) => "ERR".to_string(),
                Ok(rx) => match rx.all(&Hay::new(&s)) {
                    Err(e) => format!("error {}", e.message()),
                    Ok(all) => Tv::Arr(all.iter().map(groups_tv).collect()).to_json(),
                },
            };
            if got != want {
                bad.push(format!(
                    "{:?} /{}/ on {:?} {}: perl {want}, native {got}",
                    c.0,
                    c.1,
                    String::from_utf8_lossy(c.3),
                    c.4
                ));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
