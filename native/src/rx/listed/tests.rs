//! The list held to Perl 5.34: what it lets run here answers as Perl does, and what it does not
//! know goes to Perl.

use super::*;
use crate::jsonc::{self, Val};
use crate::rx::{Flags, Groups, Hay, Rx, perl_run, text};
use std::collections::HashMap;

/// Enough for the short texts here; a pattern that needs more is stopped, never "no match".
const LIMIT: usize = 5_000_000;

fn user(p: &PStr, reads: Reads) -> Result<Rx, RxErr> {
    Rx::user(p, reads, LIMIT)
}

fn answer(p: &str, reads: Reads) -> &'static str {
    match user(&text(&PStr::bytes(p.as_bytes())), reads) {
        Ok(_) => "native",
        Err(RxErr::Compile(_)) => "refused",
        Err(RxErr::Unsupported(_)) => "perl",
        Err(RxErr::Limit(_)) => "limit",
    }
}

#[test]
fn what_is_known_to_differ_goes_to_perl() {
    let chain: String = (1..=20).map(|k| format!("(\\{k}\\{k}\\{k})")).collect();
    let chain = format!("(a){chain}");
    for p in [
        // the review's findings: a secret missed here that Perl finds
        r"(?x)PIN [0-9] {4} +",
        "PIN(?#comment)+",
        r"(?:(?<x>alpha)|(?<x>beta))-\k<x>",
        "(?i)strasse",
        // another marker than Perl's
        r"[\x{100}\x{101}]|(?<=X)\z",
        // text without end
        &chain,
        // literals Perl joins, so one character of the text can stand for two of them
        "(?i)s(?:s)",
        "(?i)pas[s]word",
        "(?i)x(?:f|y)?(?:i|z)",
        "(?i)(?:sa|s)+",
        "(?i:f)l",
        "s(?i:t)",
        "(?i)xs|xt",
        "(?i:sw)|si",
        "(?i)a(?:b|c)",
        "(?:x(?i:s)|y)",
        "(?i)caf\u{e9}",
        "\u{e9}(?i:a)",
        // a match of nothing: Perl's loop never leaves it
        "a*",
        "$",
        "^",
        r"\b",
        "(x|)",
        "(?:a?b*)",
        "(?=a)",
        "x*|y",
        // a loop over nothing
        "(?:a*)*b",
        "(a|b?)+c",
        "^*a",
        r"\b+a",
        // written out, more than the limit
        "a{10001}",
        r"\w{251}",
        "(?:(?:a{100}){100}){2}",
        // meanings of their own
        r"\R\n",
        "a++",
        "a{,3}b",
        "a{03}",
        "a{0}b",
        "a{2,1}b",
        "a{3,1}{2}b",
        "a{b",
        "[[:alpha:]]",
        "[]a]",
        "[a-c-e]",
        r"[\w-z]",
        // no character is in it: Perl dies on the match, which withholds
        r"[^\d\D]{2}",
        r"[^\w\D]",
        r"\x{41}",
        r"\xe9",
        r"\x4",
        r"\Qa",
        "a(?i)b",
        "(?i)(?s)a",
        "(?-i:a)",
        "(?ii:a)",
        "(?^:a)",
        r"\p{L}",
        r"\1",
        r"\101",
        "a\u{1}",
        "a\u{10ffff}",
    ] {
        assert_eq!(answer(p, Reads::Span), "perl", "{p}");
    }
    for p in [
        "(?i)api[_-]?key[ \t]*[=:]",
        "(?i)secret",
        "(?i)[a-z][a-z]s",
        "(?i:token)-[A-Za-z0-9+/=]{20,}",
        r"\bPIN[0-9]{4}\b",
        "caf\u{e9}+[\u{df}x]",
        "password",
        r"^(?:prod|live)\.[^\s.]+$",
        r"(?m)^KEY=\S+$",
        r"[A-Z]{2,5}-\d+?",
        r"(a+)+$",
        r"a\x3bb",
        r"\w{250}",
        "a{10000}",
    ] {
        assert_eq!(answer(p, Reads::Span), "native", "{p}");
    }
    for p in [
        "(", "a)", "[a", "a**", "*a", "(?i)+", "a|+", "[z-a]", r"a\", "a{2}{3}",
    ] {
        assert_eq!(answer(p, Reads::Span), "refused", "{p}");
    }
    // a group that is read is not repeated
    for (p, groups) in [
        ("(a)+b", "perl"),
        ("(?:x(a))?b", "perl"),
        ("(?:x+)?(a+)", "native"),
    ] {
        assert_eq!(answer(p, Reads::Span), "native", "{p}");
        assert_eq!(answer(p, Reads::Groups), groups, "{p}");
    }
    // a byte beyond ASCII is no character
    let byte = PStr::bytes(b"a\xe9");
    assert!(matches!(
        user(&byte, Reads::Span),
        Err(RxErr::Unsupported(_))
    ));
}

/// Every string of the shipped files that is a pattern: compiled here, and none has a construct the
/// review found (they do not go through the list).
#[test]
fn the_shipped_patterns_hold_nothing_known_to_differ() {
    fn walk(v: &Val, out: &mut Vec<PStr>) {
        match v {
            Val::Map(kv) | Val::Obj(kv) => {
                for (k, v) in kv {
                    match v {
                        Val::Str(p) if k.b == b"re" || k.b.ends_with(b"_re") => out.push(p.clone()),
                        v => walk(v, out),
                    }
                }
            }
            Val::Arr(l) => l.iter().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    for f in ["handoff-spec.json", "canary-baseline.json"] {
        let path = crate::testkit::repo_dir().join("plugin/assets").join(f);
        let doc = jsonc::decode(&std::fs::read(path).unwrap()).unwrap();
        walk(&doc, &mut all);
    }
    assert!(all.len() > 80, "{}", all.len());
    // modifiers (a spaced quantifier, a fold), named groups, a possessive quantifier, a code point
    // by number, and the escapes with a meaning of their own
    let odd = r"\(\?[\^a-z-]+[:)]|\(\?(?:P?<[A-Za-z_]|'|#|\||\(|\d|R|&)|\(\*|\\(?:[kgpPNRXKGoc]|x\{)|[*+?}]\+";
    let odd = Rx::new(&PStr::ascii(odd), Flags::default()).unwrap();
    for p in &all {
        let shown = String::from_utf8_lossy(&p.b).into_owned();
        assert!(Rx::new(p, Flags::default()).is_ok(), "{shown}");
        // a class and an escaped sign as one letter: what stands in them has no such meaning
        let mut bare = Vec::new();
        let (mut i, mut class) = (0, false);
        while i < p.b.len() {
            let sign = p.b.get(i + 1).is_some_and(|c| !c.is_ascii_alphanumeric());
            match (p.b[i], class) {
                (b'\\', true) => i += 1,
                (b'\\', false) if sign => {
                    bare.push(b'E');
                    i += 1;
                }
                (b'[', false) => class = true,
                (b']', true) => {
                    bare.push(b'C');
                    class = false;
                }
                (_, true) => {}
                (c, false) => bare.push(c),
            }
            i += 1;
        }
        let bare = PStr::bytes(&bare);
        assert!(!odd.is_match(&Hay::new(&bare)).unwrap(), "{shown}");
        let refs =
            p.b.windows(2)
                .filter(|w| w[0] == b'\\' && matches!(w[1], b'1'..=b'9'));
        assert!(refs.count() <= 1, "{shown}");
    }
}

// ------------------------------------------------------------------ patterns made at random

/// A fixed sequence of numbers (a linear congruential generator).
struct Seq(u64);

impl Seq {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n as u64) as usize
    }
    fn pick(&mut self, of: &[&'static str]) -> &'static str {
        of[self.below(of.len())]
    }
}

/// Characters a pattern and a text both draw from: the letters of the folds first.
#[rustfmt::skip]
const SHARED: &[&str] = &[
    "s", "S", "s", "t", "T", "f", "F", "i", "I", "l", "k", "K", "a", "A", "b", "x", "1", "0", "-",
    "_", " ", "=", ":", "/", "#", "}", "]", "\t", "\n", "\u{e9}", "\u{df}", "\u{17f}", "\u{212a}",
    "\u{fb01}", "\u{436}",
];
#[rustfmt::skip]
const ESCAPED: &[&str] = &[
    r"\.", r"\-", r"\(", r"\$", r"\\", r"\ ", r"\t", r"\n", r"\x73", r"\x3b", r"\x46", r"\#", r"\]",
];
const SETS: &[&str] = &[r"\d", r"\w", r"\s", r"\D", r"\W", r"\S"];
const PLACES: &[&str] = &["^", "$", r"\A", r"\z", r"\Z", r"\b", r"\B"];
const COUNTS: &[&str] = &["*", "+", "?", "{2}", "{1,}", "{0,2}", "{1,3}", "{2,}"];
const RANGES: &[&str] = &["a-z", "A-Z", "0-9", " -~", "e-t", "+-9", r"\n-a"];
/// Not on the list, or no pattern at all.
#[rustfmt::skip]
const ODD: &[&str] = &[
    r"\R", r"\h", r"\v", r"\N", r"\K", r"\X", r"\1", r"\k<x>", "(?<x>s)", "(?x)", " {2} +", "+",
    "?+", "(?#c)", "(?=s)", "(?!s)", "(?<=s)", "(?>s+)", "{,3}", "{3,1}", "{", "[[:alpha:]]", "[]s]",
    r"\x{73}", r"\x{100}", r"\xe9", r"\o{163}", r"\p{L}", "(?-i)", "(?i)", "(?^:s)", r"\b{wb}", ")",
    "(", "[", "**", "\\", r"\e", r"\cA", "(?|s|t)", "(?n)", "[s-a]", "[a-c-e]", r"[\w-z]", "(*F)",
];

fn class(q: &mut Seq, out: &mut String) {
    out.push('[');
    if q.below(3) == 0 {
        out.push('^');
    }
    if q.below(6) == 0 {
        out.push('-');
    }
    for _ in 0..1 + q.below(3) {
        match q.below(6) {
            0 => out.push_str(q.pick(RANGES)),
            1 => out.push_str(q.pick(SETS)),
            2 => out.push_str(q.pick(ESCAPED)),
            _ => match q.pick(SHARED) {
                "-" | "]" => out.push('s'),
                c => out.push_str(c),
            },
        }
    }
    if q.below(6) == 0 {
        out.push('-');
    }
    out.push(']');
}

fn atom(q: &mut Seq, depth: usize, odd: bool, out: &mut String) {
    if odd && q.below(8) == 0 {
        out.push_str(q.pick(ODD));
        return;
    }
    match q.below(if depth < 3 { 16 } else { 12 }) {
        0 => out.push_str(q.pick(ESCAPED)),
        1 => out.push_str(q.pick(SETS)),
        2 => out.push_str(q.pick(PLACES)),
        3 => out.push('.'),
        4 | 5 => class(q, out),
        6..=11 => out.push_str(q.pick(SHARED)),
        _ => {
            out.push_str(q.pick(&["(", "(?:", "(", "(?:", "(?i:", "(?s:", "(?im:"]));
            branches(q, depth + 1, odd, out);
            out.push(')');
        }
    }
}

fn branches(q: &mut Seq, depth: usize, odd: bool, out: &mut String) {
    for k in 0..1 + q.below(5) / 3 {
        if k > 0 {
            out.push('|');
        }
        for _ in 0..1 + q.below(3) {
            atom(q, depth, odd, out);
            // few loops inside loops: their time grows with a power of the text
            if q.below(3 + depth * 2) == 0 {
                out.push_str(q.pick(COUNTS));
                if q.below(4) == 0 {
                    out.push('?');
                }
            }
        }
    }
}

/// Reads texts (`t`), then patterns (`p`), each tagged with its kind; one line a pattern: `-` when
/// Perl refuses it, else the hex of its text and its matches in each text, every group's ends in
/// bytes of the text's buffer; `slow` when it takes Perl more than 5 s (a child runs them, and the
/// next child goes on after the one that ended it).
const MATCHES: &str = r#"no warnings; use POSIX ();
sub unhex { my $s = pack('H*', substr($_[0], 1)); if ($_[0] =~ /^c/) { utf8::decode($s); utf8::upgrade($s) } return $s }
my (@t, @p);
while (my $l = <STDIN>) {
  chomp $l;
  my ($what, $s) = split / /, $l, -1;
  $s = unhex($s);
  if ($what ne 't') { push @p, $s; next }
  my @at = (0);
  my $u = utf8::is_utf8($s);
  for my $c (split //, $s) { utf8::encode($c) if $u; push @at, $at[-1] + length $c }
  push @t, [$s, \@at];
}
sub line {
  my ($s) = @_;
  my $re = eval { qr/$s/ };
  return '-' if !defined $re;
  my $q = "$re"; utf8::encode($q) if utf8::is_utf8($q);
  my @out = unpack('H*', $q);
  for my $x (@t) {
    my ($t, $at) = @$x;
    my @m;
    eval {
      while ($t =~ /$re/g) {
        push @m, join ',', map { defined $-[$_] ? "$at->[$-[$_]]:$at->[$+[$_]]" : '-' } 0 .. $#+;
        last if @m > 40;
      }
      1;
    } or @m = ('died');
    push @out, join '/', @m;
  }
  return join ' ', @out;
}
my $k = 0;
while ($k < @p) {
  pipe(my $r, my $w) or die;
  my $pid = fork() // die;
  if (!$pid) {
    close $r;
    for my $i ($k .. $#p) { alarm 5; my $l = line($p[$i]); alarm 0; syswrite $w, "$l\n" }
    POSIX::_exit(0);
  }
  close $w;
  while (my $l = <$r>) { print $l; $k++ }
  waitpid $pid, 0;
  if ($k < @p) { print "slow\n"; $k++ }
}"#;

fn tagged(p: &PStr) -> String {
    format!(
        "{}{}",
        if p.utf8 { 'c' } else { 'b' },
        crate::sha::hex(&p.b)
    )
}

/// The same line of this side; None when an attempt was stopped.
fn line_of(rx: &Rx, texts: &[PStr]) -> Option<String> {
    let one = |g: &Groups| {
        let ends = |s: &Option<(usize, usize)>| s.map_or("-".into(), |(a, b)| format!("{a}:{b}"));
        g.iter().map(ends).collect::<Vec<String>>().join(",")
    };
    let mut out = vec![crate::sha::hex(&rx.qr().b)];
    for t in texts {
        let all = rx.all(&Hay::new(t)).ok()?;
        out.push(all.iter().take(41).map(one).collect::<Vec<_>>().join("/"));
    }
    Some(out.join(" "))
}

/// The first number pair of each match alone.
fn spans_only(line: &str) -> String {
    let word = |w: &str| -> String {
        let m = w.split('/').map(|m| m.split(',').next().unwrap_or(""));
        m.collect::<Vec<_>>().join("/")
    };
    line.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// Native, native with its groups, native and matched, Perl's, refused, stopped on either side.
type Counts = [usize; 6];

/// A share of the patterns against Perl's lines.
fn compare(patterns: &[PStr], perl: &[&str], texts: &[PStr]) -> (Counts, Vec<String>) {
    let (mut n, mut bad) = ([0; 6], Vec::new());
    for (p, want) in patterns.iter().zip(perl) {
        let shown = String::from_utf8_lossy(&p.b).into_owned();
        let rx = match user(p, Reads::Span) {
            Err(RxErr::Compile(why)) => {
                n[4] += 1;
                if *want != "-" {
                    bad.push(format!("{shown:?}: refused ({why}), Perl takes it"));
                }
                continue;
            }
            Err(_) => {
                n[3] += 1;
                continue;
            }
            // Perl stops it at its limit
            Ok(_) if *want == "slow" => {
                n[5] += 1;
                continue;
            }
            Ok(rx) => rx,
        };
        let Some(got) = line_of(&rx, texts) else {
            n[5] += 1;
            continue;
        };
        let groups = check(p, Reads::Groups).is_ok();
        n[0] += 1;
        n[1] += usize::from(groups);
        n[2] += usize::from(got.contains(':'));
        let (g, w) = match groups {
            true => (got, want.to_string()),
            false => (spans_only(&got), spans_only(want)),
        };
        if g != w {
            let at = g.split(' ').zip(w.split(' ')).position(|(a, b)| a != b);
            let word = |l: &str| at.and_then(|k| l.split(' ').nth(k).map(String::from));
            let t = at.and_then(|k| texts.get(k.wrapping_sub(1)));
            bad.push(format!(
                "{shown:?} on {t:?}: {:?}, Perl {:?}",
                word(&g),
                word(&w)
            ));
        }
    }
    (n, bad)
}

fn random_patterns(q: &mut Seq, n: usize) -> Vec<PStr> {
    let mut out = Vec::new();
    for n in 0..n {
        let start = ["", "", "", "(?i)", "(?i)", "(?s)", "(?im)", "(?ms)"];
        let mut p = q.pick(&start).to_string();
        // every fourth one may have something that is not on the list
        branches(q, 0, n % 4 == 0, &mut p);
        if p.chars().count() > 200 {
            continue;
        }
        // as settings hold it: characters when it is not ASCII; every fifth of the others too
        // (an ASCII entry beside one that is not)
        out.push(match n % 5 {
            0 => PStr::chars(&p),
            _ => text(&PStr::bytes(p.as_bytes())),
        });
    }
    out
}

fn random_texts(q: &mut Seq) -> Vec<PStr> {
    // short ones: Perl's time over loops in loops grows with a power of the length
    let mut words: Vec<String> = [
        "stra\u{df}e x\u{df}",
        "STRASSE",
        "Stra\u{1e9e}e",
        "o\u{fb03}ce o\u{fb01}ce",
        "\u{fb02}at \u{fb00} \u{fb05}\u{fb06}",
        "\u{17f}\u{17f} \u{17f}t \u{212a}a",
        "k \u{130}i \u{149}x\u{1e97}",
        "sst\nfi\n",
        "a-b_1 s=t/x#",
        "\n\ns\n",
        "\u{e9}s\u{a0}\u{85}t \u{663}1\u{301}a",
        "",
    ]
    .map(String::from)
    .to_vec();
    for _ in 0..12 {
        words.push((0..3 + q.below(10)).map(|_| q.pick(SHARED)).collect());
    }
    let mut out = Vec::new();
    for w in &words {
        out.push(PStr::chars(w));
        // the same characters a byte each, else the text's own bytes
        let latin: Option<Vec<u8>> = w.chars().map(|c| u8::try_from(c as u32).ok()).collect();
        out.push(PStr::bytes(&latin.unwrap_or_else(|| w.as_bytes().to_vec())));
    }
    out
}

#[test]
fn patterns_made_from_the_list_match_as_in_perl_or_go_there() {
    let mut q = Seq(20_261_225);
    let patterns = random_patterns(&mut q, 12_000);
    let texts = random_texts(&mut q);
    let mut feed = String::new();
    for t in &texts {
        feed.push_str(&format!("t {}\n", tagged(t)));
    }
    for p in &patterns {
        feed.push_str(&format!("p {}\n", tagged(p)));
    }
    let Some(out) = perl_run(MATCHES, &[], feed.into_bytes()) else {
        return;
    };
    let out = String::from_utf8(out).unwrap();
    let perl: Vec<&str> = out.lines().collect();
    assert_eq!(perl.len(), patterns.len());

    let threads = std::thread::available_parallelism().map_or(2, |n| n.get());
    let step = patterns.len().div_ceil(threads);
    let (mut n, mut bad): (Counts, _) = ([0; 6], Vec::new());
    std::thread::scope(|s| {
        let runs: Vec<_> = patterns
            .chunks(step)
            .zip(perl.chunks(step))
            .map(|(p, w)| s.spawn(|| compare(p, w, &texts)))
            .collect();
        for r in runs {
            let (m, b) = r.join().unwrap();
            n.iter_mut().zip(m).for_each(|(a, b)| *a += b);
            bad.extend(b);
        }
    });
    let shown = bad.iter().take(20).cloned().collect::<Vec<_>>().join("\n");
    assert!(bad.is_empty(), "{} of {n:?} differ:\n{shown}", bad.len());
    eprintln!("native, with groups, matched, to Perl, refused, stopped: {n:?}");
    assert!(n[0] > 500 && n[1] > 300 && n[2] > 300, "{n:?}");
    assert!(n[3] > 500 && n[4] > 20 && n[5] < 20, "{n:?}");
}

// ------------------------------------------------------------------ every code point

#[test]
fn every_character_whose_fold_is_ascii_letters_holds_a_listed_pair() {
    let script = r#"no warnings; use feature 'fc';
for my $c (0 .. 0xD7FF, 0xE000 .. 0x10FFFF) { my $s = chr $c; utf8::upgrade($s); my $f = fc($s); print "$f\n" if length($f) > 1 && $f !~ /[^\x00-\x7f]/ }"#;
    let Some(out) = perl_run(script, &[], Vec::new()) else {
        return;
    };
    let mut folds: Vec<&[u8]> = out
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(folds.len(), 9, "{:?}", String::from_utf8_lossy(&out));
    folds.sort();
    folds.dedup();
    for f in &folds {
        let listed = f.windows(2).any(|w| PAIRS.contains(&(w[0], w[1])));
        assert!(listed, "{f:?}");
    }
    for (a, b) in PAIRS {
        assert!(folds.contains(&&[a, b][..]), "{a} {b}");
        let upper = b.to_ascii_uppercase();
        assert!(Letters::of(a, true).joins(Letters::of(b, false)));
        assert!(Letters::of(a, false).joins(Letters::of(upper, true)));
        assert!(!Letters::of(a, false).joins(Letters::of(b, false)));
    }
}

/// The matches of each pattern in one block of characters, a mark after each: `from:to` in
/// characters.
fn runs_in(block: &[char], rxs: &[Rx]) -> Vec<Vec<String>> {
    let mut t = String::new();
    let mut at = HashMap::new();
    for (i, &c) in block.iter().enumerate() {
        at.insert(t.len(), 2 * i);
        t.push(c);
        at.insert(t.len(), 2 * i + 1);
        t.push('\u{1}');
    }
    at.insert(t.len(), 2 * block.len());
    let t = PStr::chars(&t);
    let hay = Hay::new(&t);
    let show = |g: &Groups| {
        let (a, b) = g[0].unwrap();
        format!("{}:{}", at[&a], at[&b])
    };
    rxs.iter()
        .map(|rx| rx.all(&hay).unwrap().iter().map(show).collect())
        .collect()
}

/// Each kind of set and each letter under `(?i)`, over every character.
#[test]
fn every_code_point_reads_as_in_perl() {
    let mut sets: Vec<String> = ('a'..='z').map(|c| format!("(?i:{c})")).collect();
    for s in [
        ".", "[^a]", r"[\s\S]", r"\w", r"\W", r"\s", r"\S", r"\d", r"\D", r"[\w.-]", r"[^\W_]",
        r"[\d\s]",
    ] {
        sets.push(s.into());
        sets.push(format!("(?i:{s})"));
    }
    for s in [
        "[a-z]",
        "[^a-z]",
        "[ks]",
        "[^KS]",
        "[ -~]",
        "[^ -~]",
        r#"[^\s"']"#,
        r"[\Da]",
    ] {
        sets.push(format!("(?i:{s})"));
    }
    // runs of members, each with a mark after it; short of the 65,535 passes Perl makes at most
    let patterns: Vec<PStr> = sets
        .iter()
        .map(|s| PStr::ascii(&format!("(?:{s}\\x01)+")))
        .collect();
    let script = r#"no warnings;
alarm 600;
my @p = map { chomp; qr/$_/ } <STDIN>;
my @c = grep { $_ < 0xD800 || $_ > 0xDFFF } 0 .. 0x10FFFF;
while (my @b = splice @c, 0, 40000) {
  my $s = join '', map { chr($_) . "\x01" } @b;
  utf8::upgrade($s);
  for my $re (@p) { my @m; push @m, "$-[0]:$+[0]" while $s =~ /$re/g; print "@m\n" }
}"#;
    let feed: Vec<u8> = patterns
        .iter()
        .flat_map(|p| [&p.b[..], b"\n"].concat())
        .collect();
    let Some(out) = perl_run(script, &[], feed) else {
        return;
    };
    let out = String::from_utf8(out).unwrap();
    let perl: Vec<&str> = out.lines().collect();
    let cps: Vec<char> = ('\0'..=char::MAX).collect();
    let blocks: Vec<&[char]> = cps.chunks(40_000).collect();
    assert_eq!(perl.len(), blocks.len() * patterns.len());
    let rxs: Vec<Rx> = patterns
        .iter()
        .map(|p| user(p, Reads::Span).unwrap_or_else(|e| panic!("{p:?}: {e:?}")))
        .collect();
    let mut bad = Vec::new();
    for (some, perl) in blocks.chunks(4).zip(perl.chunks(4 * rxs.len())) {
        std::thread::scope(|s| {
            let runs: Vec<_> = some.iter().map(|b| s.spawn(|| runs_in(b, &rxs))).collect();
            for ((r, block), want) in runs.into_iter().zip(some).zip(perl.chunks(rxs.len())) {
                for ((got, want), set) in r.join().unwrap().iter().zip(want).zip(&sets) {
                    if got.join(" ") != *want {
                        let odd = got.iter().find(|x| !want.split(' ').any(|w| w == *x));
                        let from = u32::from(block[0]);
                        bad.push(format!("{set} from U+{from:X}: {odd:?}"));
                    }
                }
            }
        });
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
