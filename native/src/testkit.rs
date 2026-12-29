//! The `__test` harness's own types (testcmd.rs runs them): a builtin's signature, what it gets
//! besides its input (`Ctx`), and `Tv`, the harness's JSON: strict RFC 8259 on UTF-8 lines,
//! numbers kept as their text, only for reading the vector lines and printing the answers.
//! `Tv` is not the helper's codec: jsonc.rs is (Perl's quirks, byte strings); a builtin turns
//! its `in` into the bytes or values it tests and its answer back into a Tv.
//!
//! This file names no other module of the crate, so a module's `test_builtins()` can use it
//! without reaching testcmd.rs's registry (the no-network gate follows file references from
//! watchexport/).

use std::path::PathBuf;

pub type BuiltinFn = fn(&Ctx, &Tv) -> Result<Tv, String>;

pub struct Builtin {
    pub name: &'static str,
    pub run: BuiltinFn,
}

/// What a builtin gets besides its input.
pub struct Ctx {
    /// The folder `$file` paths are relative to (the repo root).
    pub root: PathBuf,
}

impl Ctx {
    /// A byte value of an `in` (README "Values"): a string (its UTF-8 bytes), `{"$b64"}`, or
    /// `{"$file", "sha256"?, "fill"?}` (a repo file, `{{plugin}}` replaced by the brand with
    /// fill; the sha256 is the runner's staleness check, not read here).
    pub fn bytes(&self, v: &Tv) -> Result<Vec<u8>, String> {
        match v {
            Tv::Str(s) => Ok(s.as_bytes().to_vec()),
            Tv::Obj(_) => {
                if let Some(b) = v.get("$b64") {
                    let s = b.as_str().ok_or("$b64 is not a string")?;
                    return b64_decode(s).ok_or_else(|| "$b64 is not base64".to_string());
                }
                let f = v
                    .get("$file")
                    .and_then(Tv::as_str)
                    .ok_or("byte value: no $b64 or $file")?;
                let data =
                    std::fs::read(self.repo_path(f)?).map_err(|e| format!("$file {f}: {e}"))?;
                if v.get("fill").is_some_and(|x| *x == Tv::Bool(true)) {
                    let brand = self.brand()?;
                    return Ok(replace_all(&data, b"{{plugin}}", brand.as_bytes()));
                }
                Ok(data)
            }
            _ => Err("byte value: not a string or object".into()),
        }
    }

    /// A repo-relative path with `/` (no absolute path, no `..`), under `root`.
    pub fn repo_path(&self, rel: &str) -> Result<PathBuf, String> {
        if rel.is_empty()
            || rel.starts_with('/')
            || rel.contains('\\')
            || rel.split('/').any(|p| p == ".." || p.is_empty())
        {
            return Err(format!("$file {rel:?} is not a relative repo path"));
        }
        Ok(self.root.join(rel))
    }

    /// The brand: `name` of plugin/.claude-plugin/plugin.json under root, else brand.json's.
    pub fn brand(&self) -> Result<String, String> {
        for rel in ["plugin/.claude-plugin/plugin.json", "brand.json"] {
            let doc = std::fs::read(self.root.join(rel))
                .ok()
                .and_then(|t| Tv::parse(&t).ok());
            if let Some(n) = doc
                .as_ref()
                .and_then(|d| d.get("name"))
                .and_then(Tv::as_str)
            {
                return Ok(n.to_string());
            }
        }
        Err("no brand under --root".into())
    }
}

fn replace_all(hay: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hay.len());
    let mut i = 0;
    while i < hay.len() {
        if hay[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out
}

/// The harness's JSON value. Objects keep their keys in order; numbers keep their text.
#[derive(Clone, Debug, PartialEq)]
pub enum Tv {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Tv>),
    Obj(Vec<(String, Tv)>),
}

impl Tv {
    pub fn parse(text: &[u8]) -> Result<Tv, String> {
        let text = std::str::from_utf8(text).map_err(|e| format!("not UTF-8: {e}"))?;
        let mut p = Parser {
            s: text.as_bytes(),
            i: 0,
            depth: 0,
        };
        p.ws();
        let v = p.value()?;
        p.ws();
        if p.i != p.s.len() {
            return Err(format!("trailing text at byte {}", p.i));
        }
        Ok(v)
    }

    pub fn get(&self, key: &str) -> Option<&Tv> {
        match self {
            Tv::Obj(kv) => kv.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        let kv: &[(String, Tv)] = match self {
            Tv::Obj(kv) => kv,
            _ => &[],
        };
        kv.iter().map(|(k, _)| k.as_str())
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Tv::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[Tv]> {
        match self {
            Tv::Arr(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Tv::Num(n) => n.parse().ok(),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Tv::Num(n) => n.parse().ok(),
            _ => None,
        }
    }

    pub fn num(n: impl std::fmt::Display) -> Tv {
        Tv::Num(n.to_string())
    }

    /// An output text (README "Values"): a string when the bytes are UTF-8, else `{"$b64"}`.
    pub fn text(bytes: &[u8]) -> Tv {
        match std::str::from_utf8(bytes) {
            Ok(s) => Tv::Str(s.to_string()),
            Err(_) => Tv::Obj(vec![("$b64".into(), Tv::Str(b64_encode(bytes)))]),
        }
    }

    pub fn to_json(&self) -> String {
        let mut s = String::new();
        self.write(&mut s);
        s
    }

    fn write(&self, o: &mut String) {
        match self {
            Tv::Null => o.push_str("null"),
            Tv::Bool(true) => o.push_str("true"),
            Tv::Bool(false) => o.push_str("false"),
            Tv::Num(n) => o.push_str(n),
            Tv::Str(s) => write_str(s, o),
            Tv::Arr(a) => {
                o.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    v.write(o);
                }
                o.push(']');
            }
            Tv::Obj(kv) => {
                o.push('{');
                for (i, (k, v)) in kv.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    write_str(k, o);
                    o.push(':');
                    v.write(o);
                }
                o.push('}');
            }
        }
    }
}

fn write_str(s: &str, o: &mut String) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                o.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => o.push(c),
        }
    }
    o.push('"');
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    depth: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn err<T>(&self, what: &str) -> Result<T, String> {
        Err(format!("{what} at byte {}", self.i))
    }

    fn eat(&mut self, lit: &[u8]) -> bool {
        if self.s[self.i..].starts_with(lit) {
            self.i += lit.len();
            true
        } else {
            false
        }
    }

    fn value(&mut self) -> Result<Tv, String> {
        if self.depth > 512 {
            return self.err("nested too deep");
        }
        match self.s.get(self.i) {
            None => self.err("unexpected end"),
            Some(b'{') => {
                self.i += 1;
                self.depth += 1;
                let mut kv = Vec::new();
                self.ws();
                if self.eat(b"}") {
                    self.depth -= 1;
                    return Ok(Tv::Obj(kv));
                }
                loop {
                    self.ws();
                    if self.s.get(self.i) != Some(&b'"') {
                        return self.err("expected a key");
                    }
                    let k = self.string()?;
                    self.ws();
                    if !self.eat(b":") {
                        return self.err("expected ':'");
                    }
                    self.ws();
                    let v = self.value()?;
                    kv.push((k, v));
                    self.ws();
                    if self.eat(b",") {
                        continue;
                    }
                    if self.eat(b"}") {
                        self.depth -= 1;
                        return Ok(Tv::Obj(kv));
                    }
                    return self.err("expected ',' or '}'");
                }
            }
            Some(b'[') => {
                self.i += 1;
                self.depth += 1;
                let mut a = Vec::new();
                self.ws();
                if self.eat(b"]") {
                    self.depth -= 1;
                    return Ok(Tv::Arr(a));
                }
                loop {
                    self.ws();
                    a.push(self.value()?);
                    self.ws();
                    if self.eat(b",") {
                        continue;
                    }
                    if self.eat(b"]") {
                        self.depth -= 1;
                        return Ok(Tv::Arr(a));
                    }
                    return self.err("expected ',' or ']'");
                }
            }
            Some(b'"') => Ok(Tv::Str(self.string()?)),
            Some(b't') if self.eat(b"true") => Ok(Tv::Bool(true)),
            Some(b'f') if self.eat(b"false") => Ok(Tv::Bool(false)),
            Some(b'n') if self.eat(b"null") => Ok(Tv::Null),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => self.err("unexpected character"),
        }
    }

    fn number(&mut self) -> Result<Tv, String> {
        let start = self.i;
        let digits = |p: &mut Self| {
            let s = p.i;
            while p.i < p.s.len() && p.s[p.i].is_ascii_digit() {
                p.i += 1;
            }
            p.i - s
        };
        self.eat(b"-");
        if self.eat(b"0") {
            if self.s.get(self.i).is_some_and(u8::is_ascii_digit) {
                return self.err("leading zero");
            }
        } else if digits(self) == 0 {
            return self.err("bad number");
        }
        if self.eat(b".") && digits(self) == 0 {
            return self.err("bad fraction");
        }
        if matches!(self.s.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.s.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if digits(self) == 0 {
                return self.err("bad exponent");
            }
        }
        Ok(Tv::Num(
            String::from_utf8_lossy(&self.s[start..self.i]).into_owned(),
        ))
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let h = self.s.get(self.i..self.i + 4).ok_or("short \\u escape")?;
        let h = std::str::from_utf8(h).map_err(|_| "bad \\u escape")?;
        let n =
            u32::from_str_radix(h, 16).map_err(|_| format!("bad \\u escape at byte {}", self.i))?;
        self.i += 4;
        Ok(n)
    }

    fn string(&mut self) -> Result<String, String> {
        self.i += 1; // the opening quote
        let mut out = String::new();
        loop {
            let start = self.i;
            while self.i < self.s.len()
                && self.s[self.i] != b'"'
                && self.s[self.i] != b'\\'
                && self.s[self.i] >= 0x20
            {
                self.i += 1;
            }
            // The input is a str, and the stops above are ASCII, so this slice is UTF-8.
            out.push_str(std::str::from_utf8(&self.s[start..self.i]).map_err(|e| e.to_string())?);
            match self.s.get(self.i) {
                None => return self.err("unterminated string"),
                Some(b'"') => {
                    self.i += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.i += 1;
                    let c = *self.s.get(self.i).ok_or("unterminated escape")?;
                    self.i += 1;
                    match c {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let hi = self.hex4()?;
                            let cp = if (0xd800..0xdc00).contains(&hi)
                                && self.s[self.i..].starts_with(b"\\u")
                            {
                                let save = self.i;
                                self.i += 2;
                                let lo = self.hex4()?;
                                if (0xdc00..0xe000).contains(&lo) {
                                    0x10000 + ((hi - 0xd800) << 10) + (lo - 0xdc00)
                                } else {
                                    self.i = save;
                                    0xfffd
                                }
                            } else {
                                hi
                            };
                            // A lone surrogate becomes U+FFFD (a Rust String cannot hold it).
                            out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                        }
                        _ => return self.err("bad escape"),
                    }
                }
                Some(_) => return self.err("control character in string"),
            }
        }
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut o = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16
            | (*ch.get(1).unwrap_or(&0) as u32) << 8
            | *ch.get(2).unwrap_or(&0) as u32;
        o.push(B64[(n >> 18) as usize & 63] as char);
        o.push(B64[(n >> 12) as usize & 63] as char);
        o.push(if ch.len() > 1 {
            B64[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        o.push(if ch.len() > 2 {
            B64[n as usize & 63] as char
        } else {
            '='
        });
    }
    o
}

/// Strict base64 (standard alphabet, `=` padding, length a multiple of 4), as Python's
/// b64decode(validate=True) that the vector checker uses.
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    if !b.len().is_multiple_of(4) {
        return None;
    }
    let val = |c: u8| B64.iter().position(|&x| x == c).map(|p| p as u32);
    let mut out = Vec::with_capacity(b.len() / 4 * 3);
    for (q, ch) in b.chunks(4).enumerate() {
        let last = q == b.len() / 4 - 1;
        let pad = ch.iter().rev().take_while(|&&c| c == b'=').count();
        if pad > 2 || (pad > 0 && !last) {
            return None;
        }
        let mut n = 0u32;
        for &c in &ch[..4 - pad] {
            n = n << 6 | val(c)?;
        }
        n <<= 6 * pad as u32;
        out.push((n >> 16) as u8);
        if pad < 2 {
            out.push((n >> 8) as u8);
        }
        if pad < 1 {
            out.push(n as u8);
        }
    }
    Some(out)
}

/// The repo folder above native/, for tests that read the contract files (tests only: the
/// build path must not reach a shipped binary). Read at run time: cargo test sets
/// CARGO_MANIFEST_DIR when it runs a test binary (tools/native-linux sets it in its container),
/// so a binary that cargo reused from another checkout sharing the target folder still reads
/// this checkout's files. The compiled-in folder is only the fallback for a binary run by hand.
#[cfg(test)]
pub fn repo_dir() -> PathBuf {
    crate::seams::env("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")))
        .join("..")
}

/// A new folder under the temp folder, for its owner alone (unix: mode 0700). It is made
/// exclusively, so it never is one that was there (an earlier run's, or another user's): the
/// caller may remove it. Its path is absolute, also when TMPDIR's is not. tests/common/mod.rs has the test files' copy.
pub fn fresh_dir(tag: &str) -> std::io::Result<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    #[allow(unused_mut)] // Windows sets no mode
    let mut new = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut new, 0o700);
    loop {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!("store-{tag}-{}-{n}", std::process::id());
        let p = std::path::absolute(std::env::temp_dir().join(name))?;
        match new.create(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            r => return r.map(|()| p),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The folders an earlier run left under the names `fresh_dir` takes next stay as they are, and
    /// the new folder is another one, empty.
    #[test]
    fn a_fresh_dir_is_never_one_that_was_there() {
        let first = fresh_dir("kit").unwrap();
        let (stem, n) = first.to_str().unwrap().rsplit_once('-').unwrap();
        // other tests take numbers at the same time: a hundred names are taken
        let n: u64 = n.parse().unwrap();
        let left: Vec<PathBuf> = (n + 1..n + 101)
            .map(|k| PathBuf::from(format!("{stem}-{k}")))
            .collect();
        for p in &left {
            std::fs::create_dir(p).unwrap();
            std::fs::write(p.join("kept"), b"x").unwrap();
        }
        let second = fresh_dir("kit").unwrap();
        assert!(!left.contains(&second), "{second:?}");
        assert_eq!(std::fs::read_dir(&second).unwrap().count(), 0);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&second).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        for p in &left {
            assert!(p.join("kept").exists(), "{p:?}");
            std::fs::remove_dir_all(p).unwrap();
        }
        std::fs::remove_dir(&first).unwrap();
        std::fs::remove_dir(&second).unwrap();
    }

    #[test]
    fn parse_and_print() {
        let v =
            Tv::parse(br#" {"id":"a\u00e9\ud83d\ude00","in":[1,-2.5e+3,true,null,{"k":"\n"}]} "#)
                .unwrap();
        assert_eq!(v.get("id").unwrap().as_str().unwrap(), "a\u{e9}\u{1f600}");
        assert_eq!(
            v.to_json(),
            "{\"id\":\"a\u{e9}\u{1f600}\",\"in\":[1,-2.5e+3,true,null,{\"k\":\"\\n\"}]}"
        );
        assert_eq!(
            Tv::parse(br#""\ud800x""#).unwrap(),
            Tv::Str("\u{fffd}x".into())
        );
        for bad in [
            &b"{"[..],
            b"[1,]",
            b"01",
            b"\"\x01\"",
            b"{\"a\" 1}",
            b"1 2",
            b"\"\\x\"",
            b"-",
            b"1.",
            b"1e",
        ] {
            assert!(
                Tv::parse(bad).is_err(),
                "{:?}",
                String::from_utf8_lossy(bad)
            );
        }
        assert!(Tv::parse(b"\"\xff\"").is_err());
    }

    #[test]
    fn base64_round_trip() {
        for n in 0..40u8 {
            let data: Vec<u8> = (0..n).map(|i| i.wrapping_mul(37).wrapping_add(n)).collect();
            assert_eq!(b64_decode(&b64_encode(&data)).unwrap(), data);
        }
        assert_eq!(b64_encode(b"foob"), "Zm9vYg==");
        assert!(b64_decode("Zm9vYg=").is_none());
        assert!(b64_decode("Zm=vYg==").is_none());
        assert!(b64_decode("Zm9v!g==").is_none());
    }

    #[test]
    fn byte_values() {
        let ctx = Ctx {
            root: repo_dir().to_path_buf(),
        };
        assert_eq!(ctx.bytes(&Tv::Str("é".into())).unwrap(), "é".as_bytes());
        let b = Tv::parse(br#"{"$b64":"/w=="}"#).unwrap();
        assert_eq!(ctx.bytes(&b).unwrap(), vec![0xff]);
        let f = Tv::parse(br#"{"$file":"tests/vectors/INDEX.tsv"}"#).unwrap();
        assert!(ctx.bytes(&f).unwrap().starts_with(b"file\tbuiltin"));
        for bad in ["/etc/passwd", "../x", "a//b", "a\\b", ""] {
            assert!(ctx.repo_path(bad).is_err(), "{bad}");
        }
        assert_eq!(
            replace_all(b"a{{plugin}}b{{plugin}}", b"{{plugin}}", b"X"),
            b"aXbX"
        );
        assert!(!ctx.brand().unwrap().is_empty());
        assert_eq!(Tv::text(&[0xff]), Tv::parse(br#"{"$b64":"/w=="}"#).unwrap());
    }
}
