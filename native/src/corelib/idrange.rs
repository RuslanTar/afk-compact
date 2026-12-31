//! idrange: the one grammar of id ranges (plugin/helper/lib/idrange.pm `re`, `ids`): `U-1..16`,
//! `U-63–U-71`, `D-2 through D-4`. Also what a file of this layer needs to hold patterns of its own:
//! `pat!` and the matching helpers ([`Pat`]), as this module is the first that has one.

use crate::jsonc::PStr;
use crate::rx::{Flags, Groups, Hay, Rx};

/// A pattern written in the code, compiled on first use: characters when it has one outside ASCII
/// (`use utf8` in the Perl file), else bytes, which take the rules of the string they meet.
pub struct Pat {
    rx: Rx,
    /// Perl's `/aa` in this module's form: pattern and text are UTF-8 bytes, so `\s \w \d \b` and
    /// `/i` know ASCII alone. Such a pattern has no class with a character outside ASCII in it.
    bytes: bool,
}

impl Pat {
    fn compile(src: &PStr, flags: &str, bytes: bool) -> Pat {
        let flags = Flags::parse(flags).expect("flags of the code");
        let rx = Rx::new(src, flags).unwrap_or_else(|e| {
            let src = String::from_utf8_lossy(&src.b);
            panic!("a pattern of the code: {}: {src}", e.message())
        });
        Pat { rx, bytes }
    }

    fn new(src: &str, flags: &str) -> Pat {
        let p = if src.is_ascii() {
            PStr::ascii(src)
        } else {
            PStr::chars(src)
        };
        Pat::compile(&p, flags, false)
    }

    fn aa(src: &str, flags: &str) -> Pat {
        Pat::compile(&PStr::bytes(src.as_bytes()), flags, true)
    }

    fn with<T>(&self, s: &PStr, f: impl FnOnce(&Hay) -> T) -> T {
        if self.bytes && s.utf8 {
            let b = PStr::bytes(&s.b);
            return f(&Hay::new(&b));
        }
        f(&Hay::new(s))
    }

    /// The leftmost match at `pos` or later: offsets into the text's buffer.
    pub fn at(&self, s: &PStr, pos: usize) -> Option<Groups> {
        self.with(s, |h| captures(&self.rx, h, pos))
    }

    /// `while ($s =~ /\G$re/gc)`: the matches that follow on each other from the start.
    pub fn run(&self, s: &PStr) -> Vec<Groups> {
        self.with(s, |h| {
            let (mut out, mut pos) = (Vec::new(), 0);
            while let Some(g) = captures(&self.rx, h, pos) {
                match g[0] {
                    Some((from, to)) if from == pos && to > pos => pos = to,
                    _ => break,
                }
                out.push(g);
            }
            out
        })
    }

    pub fn find(&self, s: &PStr) -> Option<Groups> {
        self.at(s, 0)
    }

    pub fn is(&self, s: &PStr) -> bool {
        self.find(s).is_some()
    }

    /// `while ($s =~ /$re/g)`.
    pub fn all(&self, s: &PStr) -> Vec<Groups> {
        self.with(s, |h| all(&self.rx, h))
    }

    /// `s/$re/$with/g`; `with` is ASCII.
    pub fn replace_all(&self, s: &PStr, with: &str) -> PStr {
        replaced(s, &self.all(s), with)
    }

    /// `s/$re//`.
    pub fn cut_first(&self, s: &PStr) -> PStr {
        replaced(s, self.find(s).as_slice(), "")
    }
}

fn gave_up(e: &crate::rx::RxErr) -> ! {
    panic!("a pattern gave up: {}", e.message())
}

/// A match of a pattern that must answer: an engine that gives up ends the call, never "no match".
pub fn captures(rx: &Rx, h: &Hay, pos: usize) -> Option<Groups> {
    rx.captures_at(h, pos).unwrap_or_else(|e| gave_up(&e))
}

/// Every match, as [`captures`].
pub fn all(rx: &Rx, h: &Hay) -> Vec<Groups> {
    rx.all(h).unwrap_or_else(|e| gave_up(&e))
}

/// The text with these matches replaced.
pub fn replaced(s: &PStr, hits: &[Groups], with: &str) -> PStr {
    let mut b = Vec::with_capacity(s.b.len());
    let mut from = 0;
    for (start, end) in hits.iter().filter_map(|g| g[0]) {
        b.extend_from_slice(&s.b[from..start]);
        b.extend_from_slice(with.as_bytes());
        from = end;
    }
    b.extend_from_slice(&s.b[from..]);
    PStr { b, utf8: s.utf8 }
}

/// Bytes `from..to` of a text, as a text of its kind.
pub fn part(s: &PStr, from: usize, to: usize) -> PStr {
    PStr {
        b: s.b[from..to].to_vec(),
        utf8: s.utf8,
    }
}

/// Capture group `i` of a match in `s`.
pub fn group(s: &PStr, g: &Groups, i: usize) -> Option<PStr> {
    let (from, to) = g.get(i).copied().flatten()?;
    Some(part(s, from, to))
}

/// A group that holds ASCII, as text.
pub fn word(s: &PStr, g: &Groups, i: usize) -> Option<String> {
    group(s, g, i).map(|p| String::from_utf8_lossy(&p.b).into_owned())
}

/// A pattern with Perl's modifiers.
pub fn re(flags: &str, src: impl AsRef<str>) -> Pat {
    Pat::new(src.as_ref(), flags)
}

/// One that Perl has with `/aa`.
pub fn aa(flags: &str, src: impl AsRef<str>) -> Pat {
    Pat::aa(src.as_ref(), flags)
}

/// Patterns by name: `NAME = re(flags, source);` or `aa(..)`.
macro_rules! pat {
    ($($name:ident = $make:expr;)*) => {
        $(static $name: std::sync::LazyLock<$crate::corelib::idrange::Pat> =
            std::sync::LazyLock::new(|| $make);)*
    };
}
pub(super) use pat;

/// idrange::re(kinds => 'UDX') as text, for a pattern that holds it (one group: the kind).
pub const RANGE: &str = concat!(
    r"\b([UDX])-[0-9]+(?:\s*(?:\.\.|…)\s*(?:[UDX]-)?[0-9]+|–(?:\g{-1}-)?[0-9]+",
    r"|\s*–\s*\g{-1}-[0-9]+|\s+(?:to|through)\s+\g{-1}-[0-9]+)\b"
);

pat! {
    IDS = re("", concat!(
        r"\A\s*([UDX])-0*([0-9]+)\s*(?:\.\.|…|–|\s(?:to|through)\s)",
        r"\s*(?:([UDX])-)?0*([0-9]+)\s*\z"
    ));
}

/// idrange::ids(text, kinds => 'UDX', max => max): the ids one whole range names, low to high; none
/// when the text is no range, has two kinds, runs high to low or is too long. A number past 2^63
/// names none (Perl dies there, and its caller then carries nothing).
pub fn ids(text: &PStr, max: u64) -> Vec<String> {
    let Some(g) = IDS.find(text) else {
        return Vec::new();
    };
    let kind = word(text, &g, 1).unwrap_or_default();
    if word(text, &g, 3).is_some_and(|k| k != kind) {
        return Vec::new();
    }
    let n = |i: usize| word(text, &g, i).and_then(|d| d.parse::<i64>().ok());
    let (Some(lo), Some(hi)) = (n(2), n(4)) else {
        return Vec::new();
    };
    if hi < lo || hi.abs_diff(lo) >= max {
        return Vec::new();
    }
    (lo..=hi).map(|i| format!("{kind}-{i}")).collect()
}
