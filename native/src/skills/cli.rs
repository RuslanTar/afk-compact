//! cli: the shared entry of the skill commands (plugin/helper/lib/skills/cli.pm).
//!
//! A command's body gets a [`Cli`], says its lines there and ends with its exit code or an [`End`]:
//! - `Refused`: the lines said so far, `REFUSED: <why>`, the lines after it; exit 3;
//! - `Usage`: `<name>: usage: <why>` on stderr, nothing on stdout; exit 64;
//! - `Die`: `<name>: <text>` on stderr, nothing on stdout; exit 70;
//! - `Perl`: the call goes to the Perl helper. Only before anything is written (corelib/handover.rs).

use crate::args::{self, GOpts, GVal, GetoptError, Stop};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::plat::fs::Died;
use std::ffi::OsString;

/// How a body ends early.
#[derive(Clone, Debug, PartialEq)]
pub enum End {
    Refused { why: PStr, after: Vec<PStr> },
    Usage(PStr),
    Die(PStr),
    Perl,
}

impl End {
    /// `die skills::cli::refuse($why)`.
    pub fn refuse(why: &str) -> End {
        End::Refused {
            why: lit(why),
            after: Vec::new(),
        }
    }

    /// `die skills::cli::refuse($why, @after)`.
    pub fn refuse_with(why: &str, after: Vec<PStr>) -> End {
        End::Refused {
            why: lit(why),
            after,
        }
    }

    /// `die skills::cli::usage($why)`.
    pub fn usage(why: &str) -> End {
        End::Usage(lit(why))
    }

    /// `die "$text\n"`.
    pub fn die(text: &str) -> End {
        End::Die(lit(text))
    }
}

impl From<Stop> for End {
    fn from(s: Stop) -> End {
        match s {
            Stop::Die(e) => End::Die(e),
            Stop::Perl => End::Perl,
        }
    }
}

/// A die text of the core layer's functions.
impl From<String> for End {
    fn from(e: String) -> End {
        End::Die(PStr::bytes(e.as_bytes()))
    }
}

impl From<Died> for End {
    fn from(e: Died) -> End {
        End::Die(PStr::bytes(&e.0))
    }
}

/// A literal under `use utf8`: characters when it holds more than ASCII.
pub fn lit(s: &str) -> PStr {
    PStr {
        b: s.as_bytes().to_vec(),
        utf8: !s.is_ascii(),
    }
}

/// skills::cli's `$OUT`: what the command says, printed when it ends.
#[derive(Default)]
pub struct Cli {
    out: Vec<PStr>,
}

impl Cli {
    /// skills::cli::say: one line.
    pub fn say(&mut self, line: &PStr) {
        self.out.push(line.clone());
    }

    /// `say` of a literal.
    pub fn say_str(&mut self, line: &str) {
        self.out.push(lit(line));
    }

    /// `bytes($OUT . ...)`: one string in Perl, so a byte string among character strings is read as
    /// Latin-1.
    pub(super) fn text(&self, more: &[PStr]) -> Vec<u8> {
        let all = || self.out.iter().chain(more);
        let chars = all().any(|p| p.utf8);
        let mut b = Vec::new();
        for p in all() {
            if chars {
                b.extend(p.upgraded().b);
            } else {
                b.extend_from_slice(&p.b);
            }
            b.push(b'\n');
        }
        b
    }
}

/// skills::cli::main: runs a body and prints what it said; the exit code.
pub fn main(name: &str, body: impl FnOnce(&mut Cli) -> Result<i32, End>) -> i32 {
    let mut cli = Cli::default();
    let r = body(&mut cli);
    let (out, err, code) = answer(name, &cli, r);
    let Some(code) = code else {
        return crate::corelib::handover::to_perl();
    };
    if !out.is_empty() {
        crate::exit::out(&out);
    }
    if !err.is_empty() {
        use std::io::Write;
        let _ = std::io::stderr().lock().write_all(&err);
    }
    code
}

/// stdout, stderr and the exit code; no code for a call of Perl's.
fn answer(name: &str, cli: &Cli, r: Result<i32, End>) -> (Vec<u8>, Vec<u8>, Option<i32>) {
    match r {
        Ok(code) => (cli.text(&[]), Vec::new(), Some(code)),
        Err(End::Refused { why, after }) => {
            let mut more = vec![util::cat(&[&lit("REFUSED: "), &why])];
            more.extend(after);
            (cli.text(&more), Vec::new(), Some(3))
        }
        Err(End::Usage(why)) => (Vec::new(), args::getopt_usage_line(name, &why), Some(64)),
        Err(End::Die(e)) => {
            // a die text ends in a newline, and the skills print it as one line
            let t = super::sutil::text(&strip_end(&e));
            let line = t.b.iter().map(|&c| if c == b'\n' { b' ' } else { c });
            let mut b = format!("{name}: ").into_bytes();
            b.extend(line);
            b.push(b'\n');
            (Vec::new(), b, Some(70))
        }
        Err(End::Perl) => (Vec::new(), Vec::new(), None),
    }
}

/// `s/\s+\z//`.
pub fn strip_end(s: &PStr) -> PStr {
    util::trim_end(s)
}

/// skills::cli::opts for a command of args.rs's table (`verb`: the word that picks its options, for one
/// that has verbs), as the native helper parses it (PF-2, PF-3).
pub fn opts(name: &str, verb: Option<&str>, argv: &[OsString]) -> Result<Opts, End> {
    let spec = args::sub_spec(name).expect("a subcommand");
    let r = spec.getopt_strict(verb, &args::bytes_of(argv));
    match r.expect("a getopt subcommand") {
        Ok(o) => Ok(Opts(o)),
        Err(GetoptError::Usage(why)) => Err(End::Usage(why)),
        Err(GetoptError::Spec(e)) => Err(End::die(&e)),
    }
}

/// A command's options, and what is left of its words.
#[derive(Clone, Debug)]
pub struct Opts(pub GOpts);

impl Opts {
    /// `$o->{key}` of a `key=s` option.
    pub fn text(&self, key: &str) -> Option<&PStr> {
        match self.0.get(key)? {
            GVal::Str(p) => Some(p),
            _ => None,
        }
    }

    /// `$o->{key}` of a flag.
    pub fn flag(&self, key: &str) -> bool {
        self.0.get(key).is_some()
    }

    /// `@{ $o->{key} || [] }` of a `key=s@` option.
    pub fn list(&self, key: &str) -> Vec<&PStr> {
        let one = |v: &'_ GVal| matches!(v, GVal::Str(_));
        match self.0.get(key) {
            Some(GVal::List(l)) => l
                .iter()
                .filter(|v| one(v))
                .filter_map(|v| match v {
                    GVal::Str(p) => Some(p),
                    _ => None,
                })
                .collect(),
            Some(GVal::Str(p)) => vec![p],
            _ => Vec::new(),
        }
    }

    /// The words that are no option.
    pub fn rest(&self) -> &[PStr] {
        &self.0.rest
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_each_end() {
        let mut c = Cli::default();
        c.say_str("one");
        let t = |r| {
            let (o, e, code) = answer("x", &c, r);
            let s = |b| String::from_utf8(b).unwrap();
            (s(o), s(e), code)
        };
        let of = |o: &str, e: &str, c| (o.to_string(), e.to_string(), Some(c));
        assert_eq!(t(Ok(0)), of("one\n", "", 0));
        let after = vec![lit("why · so")];
        assert_eq!(
            t(Err(End::refuse_with("no", after))),
            of("one\nREFUSED: no\nwhy · so\n", "", 3)
        );
        assert_eq!(t(Err(End::usage("u"))), of("", "x: usage: u\n", 64));
        assert_eq!(t(Err(End::die("a\nb \n"))), of("", "x: a b\n", 70));
    }

    #[test]
    fn bytes_among_characters_are_read_as_latin_1() {
        let mut c = Cli::default();
        c.say(&PStr::bytes(b"\xe9"));
        assert_eq!(c.text(&[]), b"\xe9\n");
        c.say(&lit("·"));
        assert_eq!(c.text(&[]), "é\n·\n".as_bytes());
    }
}
