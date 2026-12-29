//! The list held to Perl: what it lets run here answers as Perl does, and what it does not know
//! goes to Perl.

use super::*;
use crate::jsonc::{self, Val};
use crate::rx::{Flags, Groups, Hay, Rx, neutral, perl_run, shipped, text};

fn user(p: &PStr, reads: Reads) -> Result<Rx, RxErr> {
    Rx::user(p, reads)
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
    // a class of everything but every character
    let blanks: String = "\u{85}\u{a0}\u{1680}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}"
        .chars()
        .chain('\u{2000}'..='\u{200a}')
        .collect();
    let nothing = format!("[^\\S\\t-\\r {blanks}]{{2}}");
    let captures = format!("(?:{}a){{1,10000}}", "()".repeat(90));
    let deep = format!("{}a{}", "(".repeat(40), ")".repeat(40));
    for p in [
        // the first review's findings: a secret missed here that Perl finds
        r"(?x)PIN [0-9] {4} +",
        "PIN(?#comment)+",
        r"(?:(?<x>alpha)|(?<x>beta))-\k<x>",
        "(?i)strasse",
        // the second's: a rewriting of the engine's own that ends a match early
        "(?m)^PIN([0-9]+?)*",
        r"a+b?a+|aSECRET\?$",
        // a class no character is in: Perl dies on the match, which withholds
        &nothing,
        // Unicode tables of other versions
        r"PIN\d{4}",
        r"PIN\D123",
        // a letter before it as bytes and as characters
        r"\bPIN[0-9]{4}",
        // gigabytes of capture slots
        &captures,
        // two ways through each letter, for an engine that goes back
        "^(?:(a)|a)+$|Z",
        // Perl ends a loop over a group after 65,535 passes
        "(?:ab?)+Z|a+ZSECRET",
        // another marker than Perl's
        r"[\x{100}\x{101}]|(?<=X)\z",
        // text without end
        &chain,
        // sets, places and classes that ask a table
        r"\d",
        r"\w+",
        r"a\s",
        r"\D",
        r"a\W",
        r"\S",
        r"[\d]",
        r"[a\w]",
        r"a\b",
        r"\Ba",
        "a.",
        "[^a]",
        "a$",
        r"a\Z",
        // modifiers
        "(?i)a",
        "(?i:a)",
        "(?s)a",
        "(?m)^a",
        "(?-i:a)",
        "(?^:a)",
        "a(?i)b",
        // beyond ASCII
        "caf\u{e9}",
        "[\u{df}x]",
        "\u{20ac}",
        // a match of nothing: Perl's loop never leaves it
        "a*",
        "^",
        r"\A",
        r"\z",
        "(x|)",
        "(?:a?b*)",
        "(?=a)",
        "x*|y",
        // quantifiers of other kinds, or on more than one piece
        "a+?",
        "a??b",
        "a{2}?",
        "a++",
        "a{2}+",
        "(ab)+",
        "(?:a)?b",
        "(a){2}",
        "(?:a*)*b",
        "^*a",
        r"\z?a",
        // written out, more than the limit
        "a{10001}",
        "(?:a{9000}b{1001})",
        &deep,
        // meanings of their own
        r"\R\n",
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
        "[a-\u{e9}]",
        r"\x{41}",
        r"\xe9",
        r"\x00",
        r"\x4",
        r"\Qa",
        r"\p{L}",
        r"\1",
        r"\101",
        r"\e",
        "a\u{1}",
        "a\u{10ffff}",
        "",
    ] {
        assert_eq!(answer(p, Reads::Span), "perl", "{p}");
        assert_eq!(answer(p, Reads::Groups), "perl", "{p}");
    }
    for p in [
        "password",
        "[Pp][Aa][Ss][Ss]",
        "[Aa]pi[_-]?key[ \t]*[=:]",
        "PIN[0-9]{4}",
        "(?:token|key)-[A-Za-z0-9+/=]{20,}",
        r"^(?:prod|live)\.[a-z]+\z",
        r"\AKEY=[!-~]+",
        "(^|,)k=[a-z]+",
        "[A-Z]{2,5}-[0-9]+",
        r"a+b?a+|aSECRET\?",
        r"a\x3bb",
        r"[\x01-\x7f]",
        r"[\]\[a-]",
        "(|a)b",
        "()a",
        "a}",
        "a]",
        "a{10000}",
    ] {
        assert_eq!(answer(p, Reads::Span), "native", "{p}");
    }
    for p in [
        "(", "a)", "[a", "a**", "*a", "a|+", "[z-a]", r"a\", r"[a\", "a{2}{3}", "a{2}*",
    ] {
        assert_eq!(answer(p, Reads::Span), "refused", "{p}");
    }
    // the groups count only where they are kept
    for (p, groups) in [("(a)b{5000}", "perl"), ("(a)b{4000}", "native")] {
        assert_eq!(answer(p, Reads::Span), "native", "{p}");
        assert_eq!(answer(p, Reads::Groups), groups, "{p}");
    }
    // a byte beyond ASCII
    for reads in [Reads::Span, Reads::Groups] {
        let byte = user(&PStr::bytes(b"a\xe9"), reads);
        assert!(matches!(byte, Err(RxErr::Unsupported(_))));
    }
}

/// The whole match and nothing less, in a string of bytes and in one of characters.
#[test]
fn a_users_match_is_perls_to_its_end() {
    let ends = |p: &str, t: &PStr| -> Vec<(usize, usize)> {
        let rx = user(&PStr::ascii(p), Reads::Span).unwrap();
        assert_eq!((rx.kind, rx.groups()), (("plain", "plain"), 0));
        let all = rx.all(&Hay::new(t)).unwrap();
        all.iter().map(|g| g[0].unwrap()).collect()
    };
    let t = PStr::ascii("aSECRET?");
    assert_eq!(ends(r"a+b?a+|aSECRET\?", &t), [(0, 8)]);
    let long = format!("{}ZSECRET", "a".repeat(70_000));
    assert_eq!(ends("a+ZSECRET", &PStr::ascii(&long)), [(0, long.len())]);
    // the letter before it has no say, whatever the string is
    for t in [
        PStr::chars("\u{e9}PIN1234\u{2026}?"),
        PStr::bytes("\u{e9}PIN1234".as_bytes()),
        PStr::bytes(b"\xc3\xffPIN1234"),
    ] {
        assert_eq!(ends("PIN[0-9]{4}", &t), [(2, 9)]);
    }
    // characters that fold to ASCII letters are not those letters
    let t = PStr::chars("\u{212a}k \u{17f}s \u{df}");
    assert_eq!(ends("[Kk]", &t), [(3, 4)]);
    assert_eq!(ends("[Ss]", &t), [(7, 8)]);
    assert!(ends("[Ss][Ss]", &t).is_empty());
}

/// The strings of the spec that are patterns.
fn spec_patterns() -> Vec<PStr> {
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
    let path = crate::testkit::repo_dir().join("plugin/assets/handoff-spec.json");
    walk(
        &jsonc::decode(&std::fs::read(path).unwrap()).unwrap(),
        &mut all,
    );
    all
}

#[test]
fn the_shipped_list_is_the_specs_own() {
    let ids = |l: &[PStr]| -> Vec<String> {
        let mut l: Vec<String> = l
            .iter()
            .map(|p| crate::sha::hex256(&neutral(&p.b)))
            .collect();
        l.sort();
        l.dedup();
        l
    };
    let all = spec_patterns();
    let now = ids(&all);
    assert!(
        now == shipped::SHA256,
        "src/rx/shipped.rs should hold\n    \"{}\",",
        now.join("\",\n    \"")
    );
    // each is one the goldens compare with Perl
    let path = crate::testkit::repo_dir().join("tests/vectors/regex-spans/patterns.jsonl");
    let goldens: Vec<PStr> = std::fs::read(path)
        .unwrap()
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| match jsonc::decode(l).unwrap().get("re") {
            Some(Val::Str(p)) => p.clone(),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ids(&goldens), now);
    for p in &all {
        let shown = String::from_utf8_lossy(&p.b).into_owned();
        assert!(!Rx::left_to_perl(p), "{shown}");
        let rx = Rx::of_spec(p).unwrap_or_else(|e| panic!("{shown}: {e:?}"));
        for t in [PStr::ascii("x"), PStr::chars("\u{e9}")] {
            assert!(rx.runs_on(&t).is_ok(), "{shown}");
        }
    }
}

/// Any other pattern in the spec is a user's: on the list, Perl's, or refused by Perl.
#[test]
fn a_pattern_new_to_the_spec_is_read_as_a_users() {
    let marker = |name: &str| PStr::chars(&format!("^\u{27ea}/{name} n=([0-9a-f]{{8}})\u{27eb}$"));
    // a build under another name is the shipped spec still
    for name in ["plugin", "store-2"] {
        assert!(!Rx::left_to_perl(&marker(name)), "{name}");
        assert!(Rx::of_spec(&marker(name)).is_ok(), "{name}");
    }
    for p in [
        marker("a+"),
        marker("[a]"),
        marker("A"),
        marker(""),
        marker("a b"),
        PStr::bytes(&marker("plugin").b),
        PStr::ascii("PIN(?#comment)+"),
        PStr::ascii("^PIN(?#comment)+$"),
        PStr::ascii(r"^\N{U+0045.004E.0044} ([0-9a-f]{8})$"),
        PStr::ascii(r"\bPIN[0-9]{4}"),
        // a shipped one, held as it never is
        PStr::chars(r"\bgh[pousr]_[A-Za-z0-9]{36,}"),
        PStr::ascii(""),
    ] {
        assert!(Rx::left_to_perl(&p), "{p:?}");
        let r = Rx::of_spec(&p);
        assert!(matches!(r, Err(RxErr::Unsupported(_))), "{p:?}");
    }
    assert!(!Rx::left_to_perl(&PStr::ascii(
        r"\bgh[pousr]_[A-Za-z0-9]{36,}"
    )));
    for (p, ok) in [("PIN[0-9]{4}", true), ("(", false), ("a**", false)] {
        let p = PStr::ascii(p);
        assert!(!Rx::left_to_perl(&p), "{p:?}");
        assert_eq!(Rx::of_spec(&p).is_ok(), ok, "{p:?}");
    }
}

/// Several characters by their numbers: Perl takes them, so the translation never calls them invalid.
#[test]
fn characters_by_number_are_no_syntax_error() {
    for p in [r"\N{U+0045.004E.0044}", r"[\N{U+45.46}]", r"\N{U+4_5}"] {
        let r = Rx::new(&PStr::ascii(p), Flags::default());
        assert!(matches!(r, Err(RxErr::Unsupported(_))), "{p}");
    }
    let r = Rx::new(&PStr::ascii(r"\N{U+zz}"), Flags::default());
    assert!(matches!(r, Err(RxErr::Compile(_))));
}

/// None of the shipped patterns has a construct the first review found.
#[test]
fn the_shipped_patterns_hold_nothing_known_to_differ() {
    let all = spec_patterns();
    assert!(all.len() > 70, "{}", all.len());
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

/// What a text is made of: letters of the folds first, and the characters that fold to them.
#[rustfmt::skip]
const SHARED: &[&str] = &[
    "s", "S", "s", "t", "T", "f", "F", "i", "I", "l", "k", "K", "a", "A", "b", "x", "1", "0", "-",
    "_", " ", "=", ":", "/", "#", "}", "]", "\t", "\n", "\u{e9}", "\u{df}", "\u{17f}", "\u{212a}",
    "\u{fb01}", "\u{436}",
];
/// The literals of a pattern: the first 29 of those.
const LITERALS: usize = 29;
#[rustfmt::skip]
const ESCAPED: &[&str] = &[
    r"\.", r"\-", r"\(", r"\$", r"\\", r"\ ", r"\t", r"\n", r"\x73", r"\x3b", r"\x46", r"\#", r"\]",
];
const PLACES: &[&str] = &["^", r"\A", r"\z"];
const COUNTS: &[&str] = &["*", "+", "?", "{2}", "{1,}", "{0,2}", "{1,3}", "{2,}"];
const RANGES: &[&str] = &[
    "a-z",
    "A-Z",
    "0-9",
    " -~",
    "e-t",
    "+-9",
    r"\n-a",
    r"\x01-\x7f",
];
/// Both cases of a letter: Perl makes a folding literal of such a class.
const CASES: &[&str] = &["[Ss]", "[sS]", "[Kk]", "[Tt]", "[Ff]", "[Ii]", "[Aa]"];
/// Not on the list, or no pattern at all.
#[rustfmt::skip]
const ODD: &[&str] = &[
    r"\d", r"\w", r"\s", r"\D", r"\W", r"\S", r"\b", r"\B", "$", r"\Z", ".", "[^s]", r"[\w-]", "(?i:s)",
    "\u{e9}", "s+?", "(?:st)+", "(s)*", r"\R", r"\h", r"\v", r"\N", r"\K", r"\X", r"\1", r"\k<x>", "(?<x>s)", "(?x)", " {2} +", "+",
    "?+", "(?#c)", "(?=s)", "(?!s)", "(?<=s)", "(?>s+)", "{,3}", "{3,1}", "{", "[[:alpha:]]", "[]s]",
    r"\x{73}", r"\x{100}", r"\xe9", r"\o{163}", r"\p{L}", "(?-i)", "(?i)", "(?^:s)", r"\b{wb}", ")",
    "(", "[", "**", "\\", r"\e", r"\cA", "(?|s|t)", "(?n)", "[s-a]", "[a-c-e]", r"[\w-z]", "(*F)",
];

fn class(q: &mut Seq, out: &mut String) {
    out.push('[');
    if q.below(6) == 0 {
        out.push('-');
    }
    for _ in 0..1 + q.below(3) {
        match q.below(6) {
            0 | 1 => out.push_str(q.pick(RANGES)),
            2 => out.push_str(q.pick(ESCAPED)),
            _ => match q.pick(&SHARED[..LITERALS]) {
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

/// Whether a count may follow: one literal or class.
fn atom(q: &mut Seq, depth: usize, odd: bool, out: &mut String) -> bool {
    if odd && q.below(8) == 0 {
        out.push_str(q.pick(ODD));
        return true;
    }
    match q.below(if depth < 3 { 16 } else { 12 }) {
        0 => out.push_str(q.pick(ESCAPED)),
        1 => {
            out.push_str(q.pick(PLACES));
            return false;
        }
        2 | 3 => class(q, out),
        4 | 5 => out.push_str(q.pick(CASES)),
        6..=11 => out.push_str(q.pick(&SHARED[..LITERALS])),
        _ => {
            out.push_str(q.pick(&["(", "(?:"]));
            branches(q, depth + 1, odd, out);
            out.push(')');
            return false;
        }
    }
    true
}

fn branches(q: &mut Seq, depth: usize, odd: bool, out: &mut String) {
    for k in 0..1 + q.below(5) / 3 {
        if k > 0 {
            out.push('|');
        }
        for _ in 0..1 + q.below(3) {
            if atom(q, depth, odd, out) && q.below(3) == 0 {
                out.push_str(q.pick(COUNTS));
            }
        }
    }
}

/// Reads texts (`t`), then patterns (`p`), each tagged with its kind; one line a pattern: `-` when
/// Perl refuses it, else the hex of its text and its matches in each text, every group's ends in
/// bytes of the text's buffer; `slow` when it takes Perl more than 10 s, and `crash` with the
/// child's status when that ended any other way (a child runs them, and the next child goes on
/// after the one that ended it).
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
    for my $i ($k .. $#p) { alarm 10; my $l = line($p[$i]); alarm 0; syswrite $w, "$l\n" }
    POSIX::_exit(0);
  }
  close $w;
  while (my $l = <$r>) { print $l; $k++ }
  waitpid $pid, 0;
  if ($k < @p) { print $? == POSIX::SIGALRM() ? "slow\n" : "crash $?\n"; $k++ }
}"#;

fn tagged(p: &PStr) -> String {
    format!(
        "{}{}",
        if p.utf8 { 'c' } else { 'b' },
        crate::sha::hex(&p.b)
    )
}

/// The same line of this side; an attempt that was stopped says so in its place.
fn line_of(rx: &Rx, texts: &[PStr]) -> String {
    let one = |g: &Groups| {
        let ends = |s: &Option<(usize, usize)>| s.map_or("-".into(), |(a, b)| format!("{a}:{b}"));
        g.iter().map(ends).collect::<Vec<String>>().join(",")
    };
    let mut out = vec![crate::sha::hex(&rx.qr().b)];
    for t in texts {
        out.push(match rx.all(&Hay::new(t)) {
            Ok(all) => all.iter().take(41).map(one).collect::<Vec<_>>().join("/"),
            Err(e) => format!("stopped({e:?})").replace(' ', "_"),
        });
    }
    out.join(" ")
}

/// The first number pair of each match alone.
fn spans_only(line: &str) -> String {
    let word = |w: &str| -> String {
        let m = w.split('/').map(|m| m.split(',').next().unwrap_or(""));
        m.collect::<Vec<_>>().join("/")
    };
    line.split(' ').map(word).collect::<Vec<_>>().join(" ")
}

/// Native, native and matched, Perl's, refused.
type Counts = [usize; 4];

/// A share of the patterns against Perl's lines. Whatever is no answer on either side (stopped,
/// slow, a crash) is a difference for a pattern that runs here.
fn compare(patterns: &[PStr], perl: &[&str], texts: &[PStr]) -> (Counts, Vec<String>) {
    let (mut n, mut bad) = ([0; 4], Vec::new());
    for (p, want) in patterns.iter().zip(perl) {
        let shown = String::from_utf8_lossy(&p.b).into_owned();
        let span = match user(p, Reads::Span) {
            Err(RxErr::Compile(why)) => {
                n[3] += 1;
                if *want != "-" {
                    bad.push(format!("{shown:?}: refused ({why}), Perl takes it"));
                }
                continue;
            }
            Err(RxErr::Unsupported(_)) => {
                n[2] += 1;
                continue;
            }
            Err(e) => {
                bad.push(format!("{shown:?}: {e:?}"));
                continue;
            }
            Ok(rx) => line_of(&rx, texts),
        };
        // the patterns are short: none is too large with its groups
        let whole = user(p, Reads::Groups).map(|rx| line_of(&rx, texts));
        let whole = whole.unwrap_or_else(|e| format!("{e:?}"));
        n[0] += 1;
        n[1] += usize::from(span.contains(':'));
        for (g, w) in [(span, spans_only(want)), (whole, want.to_string())] {
            if g == w {
                continue;
            }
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
        let mut p = String::new();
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
    let (mut n, mut bad): (Counts, _) = ([0; 4], Vec::new());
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
    eprintln!("native, matched, to Perl, refused: {n:?}");
    assert!(n[0] > 4000 && n[1] > 2000, "{n:?}");
    assert!(n[2] > 500 && n[3] > 20, "{n:?}");
}

// ------------------------------------------------------------------ every code point

/// Each kind of piece over every character and every byte: it takes the ASCII it names alone.
#[test]
fn every_code_point_reads_as_in_perl() {
    let mut pieces: Vec<String> = ('a'..='z')
        .map(|c| format!("[{c}{}]", c.to_ascii_uppercase()))
        .collect();
    for s in [
        "s",
        r"\x4b",
        "[ks]",
        "[ -~]",
        r"[\x01-\x7f]",
        "[A-Za-z0-9_]+",
        r"[\t\n\r -]{2,}",
        "[Ss][Tt]",
        "[Ss]{2}",
        "[Kk]|[Ss]",
    ] {
        pieces.push(s.into());
    }
    let script = r#"no warnings;
alarm 600;
my @p = map { chomp; qr/$_/ } <STDIN>;
my @c = grep { $_ < 0xD800 || $_ > 0xDFFF } 0 .. 0x10FFFF;
my $s = join '', map { chr } @c;
utf8::upgrade($s);
my $b = join '', map { chr } 0 .. 255, 0 .. 255;
utf8::downgrade($b);
for my $t ($s, $b) {
  for my $re (@p) { my @m; push @m, "$-[0]:$+[0]" while $t =~ /$re/g; print "@m\n" }
}"#;
    let feed = pieces.join("\n") + "\n";
    let Some(out) = perl_run(script, &[], feed.into_bytes()) else {
        return;
    };
    let out = String::from_utf8(out).unwrap();
    let all: String = ('\0'..=char::MAX).collect();
    let bytes: Vec<u8> = (0..=255).chain(0..=255).collect();
    let texts = [PStr::chars(&all), PStr::bytes(&bytes)];
    let mut lines = out.lines();
    for t in &texts {
        let hay = Hay::new(t);
        for p in &pieces {
            let rx = user(&PStr::ascii(p), Reads::Span).unwrap_or_else(|e| panic!("{p}: {e:?}"));
            // the matches are of ASCII, which stands before all others: bytes count as characters
            let show = |g: &Groups| g[0].map(|(a, b)| format!("{a}:{b}")).unwrap();
            let got: Vec<String> = rx.all(&hay).unwrap().iter().map(show).collect();
            assert_eq!(got.join(" "), lines.next().unwrap(), "{p}");
        }
    }
    assert!(lines.next().is_none());
}
