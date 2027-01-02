//! What a started program gets: its command line and its environment block. Text only.

/// An environment, names compared without regard to letter case, as Windows does. Each text was read
/// with every lone surrogate as U+FFFD (CMD-3).
#[derive(Clone, Debug, Default)]
pub struct Env(Vec<(String, String)>);

impl Env {
    pub fn of(vars: impl IntoIterator<Item = (String, String)>) -> Env {
        Env(vars.into_iter().collect())
    }

    /// The value, an empty one too.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// The value, or an empty text.
    pub fn text(&self, name: &str) -> &str {
        self.get(name).unwrap_or("")
    }

    pub fn unset(&mut self, name: &str) {
        self.0.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
    }

    pub fn set(&mut self, name: &str, value: &str) {
        self.unset(name);
        self.0.push((name.into(), value.into()));
    }

    /// CreateProcessW's block: `NAME=value` texts, each ended by a NUL, in the order of their
    /// upper-case names, and one more NUL.
    pub fn block(&self) -> Vec<u16> {
        let mut l: Vec<&(String, String)> = self.0.iter().collect();
        l.sort_by_cached_key(|(k, _)| k.to_uppercase());
        let mut out = Vec::new();
        for (k, v) in l.into_iter().filter(|(k, v)| !has_nul(k) && !has_nul(v)) {
            out.extend(format!("{k}={v}\0").encode_utf16());
        }
        if out.is_empty() {
            out.push(0);
        }
        out.push(0);
        out
    }
}

fn has_nul(s: &str) -> bool {
    s.contains('\0')
}

/// Who reads the command line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    /// A Windows program: the C runtime's rules of 2008 and later.
    Native,
    /// A program of Git Bash's (MSYS), which reads its own command line by Cygwin's rules.
    Msys,
}

/// The longest command line the system takes, its NUL included.
pub const LINE_MAX: usize = 32_767;

/// The command line of `program` with `args`, NUL-ended. None: a text holds a NUL.
pub fn command_line(program: &str, args: &[String], reader: Reader) -> Option<Vec<u16>> {
    if has_nul(program) || args.iter().any(|a| has_nul(a)) {
        return None;
    }
    // a path holds no quote, and the first word of a command line has no escapes
    let mut line = format!("\"{program}\"");
    for a in args {
        line.push(' ');
        match reader {
            Reader::Native => native_word(&mut line, a),
            Reader::Msys => msys_word(&mut line, a),
        }
    }
    line.push('\0');
    Some(line.encode_utf16().collect())
}

/// One word in quotes: a backslash counts only before a quote.
fn native_word(line: &mut String, word: &str) {
    line.push('"');
    let mut slashes = 0;
    for c in word.chars() {
        if c == '"' {
            line.extend(std::iter::repeat_n('\\', slashes + 1));
        }
        slashes = if c == '\\' { slashes + 1 } else { 0 };
        line.push(c);
    }
    line.extend(std::iter::repeat_n('\\', slashes));
    line.push('"');
}

/// One word in quotes, so that Cygwin's start expands no `*`, `?`, `[` or `{` in it. Inside them a
/// backslash stands before a quote or another one, but for a word that starts with a drive, whose
/// backslashes all stay and whose quotes cannot be given: an empty pair of single quotes in front
/// makes it a word like the others (argv-non-ascii's last step, with the real Perl).
fn msys_word(line: &mut String, word: &str) {
    let b = word.as_bytes();
    let drive = b.len() > 1 && b[0].is_ascii_alphabetic() && b[1] == b':';
    if drive && word.contains(['\\', '"']) {
        line.push_str("''");
    }
    line.push('"');
    for c in word.chars() {
        if matches!(c, '\\' | '"') {
            line.push('\\');
        }
        line.push(c);
    }
    line.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn environment() {
        let mut e = Env::of(
            [("Path", "p"), ("b", ""), ("=C:", "C:\\x")].map(|(k, v)| (k.into(), v.into())),
        );
        assert_eq!(
            (e.get("PATH"), e.get("B"), e.get("c")),
            (Some("p"), Some(""), None)
        );
        e.set("PATH", "q");
        e.set("A", "1");
        e.unset("B");
        let block = String::from_utf16(&e.block()).unwrap();
        assert_eq!(block, "=C:=C:\\x\0A=1\0PATH=q\0\0");
        assert_eq!(Env::default().block(), [0, 0]);
    }

    #[test]
    fn words_for_a_windows_program() {
        let l = |a: &[&str]| {
            let a: Vec<String> = a.iter().map(|x| x.to_string()).collect();
            let l = command_line("C:/a b/x.exe", &a, Reader::Native).unwrap();
            String::from_utf16(&l).unwrap()
        };
        assert_eq!(l(&[]), "\"C:/a b/x.exe\"\0");
        assert_eq!(
            l(&["", "a b", r"c\", r#"\"d\\e"#]),
            concat!(r#""C:/a b/x.exe" "" "a b" "c\\" "\\\"d\\e""#, "\0")
        );
        assert_eq!(command_line("x", &["a\0b".into()], Reader::Native), None);
    }

    #[test]
    fn words_for_a_git_bash_program() {
        let w = |a: &str| {
            let mut l = String::new();
            msys_word(&mut l, a);
            l
        };
        assert_eq!(w("C:/a b/*"), r#""C:/a b/*""#);
        assert_eq!(w(r#"{"a":"\x"}"#), r#""{\"a\":\"\\x\"}""#);
        assert_eq!(w(r"C:\x\"), r#"''"C:\\x\\""#);
        assert_eq!(w(""), "\"\"");
    }
}
