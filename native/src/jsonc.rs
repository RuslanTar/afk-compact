//! jsonc: the helper's JSON codec, a port of plugin/helper/lib/jsonc.pm (step 2;
//! the spike's json.rs, 773/773 files).
//!
//! Perl's output depends on two hidden properties of a scalar: its UTF-8 flag (a character
//! string or a byte string) and its numeric flags (IV, UV, NV or a string). Both are explicit
//! here: `PStr { b, utf8 }` keeps Perl's internal buffer, `Num` keeps IV/UV/NV, and
//! `Val::NumStr` is a string scalar that was used in numeric context (jsonc.pm `_is_number`).
//!
//! - `decode` takes bytes (what util::read_file gives). The whole text is read as characters
//!   when Perl's lax `utf8::decode` takes it and it holds a non-ASCII byte, else as bytes; a
//!   string comes back as bytes when it is all ASCII. Errors are jsonc.pm's
//!   `json: <reason> at <offset>`, the offset counting those characters or bytes.
//! - `decode_str` takes a Perl string as jsonc.pm's decode does ("TEXT may be bytes or
//!   characters"): a character string (frontmatter.pm's `utf8::decode`d text) is read as
//!   characters even when it is all ASCII, so its strings come back as Perl's do; a byte string
//!   is `decode`.
//! - The decoder walks the text's bytes (a character text's bytes are Perl's internal UTF-8 of
//!   its characters) and builds each string straight into its buffer; an object's repeated key
//!   is found through a hash of the keys (`key_form`), so a large object decodes in linear time.
//! - `encode` is character mode (a PStr with its flag: the SessionStart hook output, `ident`,
//!   the sidecar hash), `encode_bytes` one line of UTF-8 bytes, where a byte string that is not
//!   (lax) UTF-8 is taken as Latin-1. Hash keys (`Val::Map`) sort as Perl's `sort keys` does:
//!   by the internal UTF-8 of their characters, which is code point order.
//! - Numbers print as Perl prints them: integers exact, an NV with %.15g (`nv_output`). An
//!   integral NV in [2**53, 2**62) prints as perl 5.34 and 5.36 print it once a process has
//!   encoded one NV; the first NV a perl process encodes, and every such NV on perl 5.40, prints
//!   as a number (`nv_output` has the measurements).
//!
//! Rulings settled as copy (tests/vectors/README.md, "Settled rulings": T11-Q1 and T11-Q2;
//! the fix waits until the Perl helper retires). Each is one named constant
//! that copies Perl, and the vector lines bind it; `RULES` holds both, and the unit tests run
//! each setting (`decode_with`, `encode_with`, `encode_bytes_with`), so the later fix is one
//! constant away.
//! - T11-Q1, `T11_Q1_LAX_UTF8`: Perl's `utf8::decode` takes surrogates (`ED A0 80`), code
//!   points past U+10FFFF and Perl's 5- to 13-byte forms, and `encode_bytes` writes them back
//!   (not well-formed UTF-8). `LaxUtf8::Perl` copies that. `LaxUtf8::Replace` writes U+FFFD
//!   for each code point that is not a scalar value: in `decode`, for a character string's
//!   code points and for a byte string's bytes where they are lax UTF-8 (as `encode_bytes`
//!   reads them), and again in both encoders for values that never went through decode. A byte
//!   string that is not lax UTF-8 (Latin-1) is left as it is, so character mode still prints
//!   its bytes as Perl does; only `encode_bytes` output is well-formed UTF-8 in every case.
//! - T11-Q2, `T11_Q2_INFINITY`: a number past the double range (`1e400`) decodes to Perl's
//!   infinity and encodes as the string `"Inf"` / `"-Inf"`. `Infinity::Perl` copies that;
//!   `Infinity::Refuse` makes `decode` fail with `json: number out of range at <offset of the
//!   number>`, and the encoders write an infinite or NaN NV as `null`.
//!
//! Rulings made (no setting: one behaviour):
//! - T11-Q3 ("U+FFFD everywhere"): a lone surrogate escape
//!   (`\ud800`, `\udcff`, a high half followed by anything but a low half's escape) reads as
//!   U+FFFD, as jsonc.pm reads it, for every reader: Perl's watch::json (rows, cache, sweep
//!   lines) writes the surrogate's bytes there and skills::util::json_decode (settings.json,
//!   job lines) keeps the surrogate, and the native watch and skills slices (R1) call this
//!   decoder instead. Two keys that differ only in lone escapes become one key, the last value
//!   winning (`edge:lone_keys_merge`; tests/contract/cli.json port fix PF-12).
//! - PF-13 (T11-Q3 option (A): correct accented letters beside a broken piece read correctly;
//!   tests/contract/cli.json port_fixes): in a byte text (one that is not UTF-8 as a whole),
//!   a string that holds an escape at U+0080 or above is read on its own: its raw runs as UTF-8
//!   when each run with a byte past 0x7F is (lax) UTF-8, else as Latin-1, and its escapes as
//!   their characters (`pf13_reading`). jsonc.pm reads the raw bytes as Latin-1 once an escape
//!   past U+00FF makes the string a character string, and joins an escape at U+0080-U+00FF to
//!   the raw bytes as one byte string (`["\xe9","\xc3\xa9\u00e9"]`: jsonc.pm `Ã©é`, native
//!   `éé`; json_roundtrip `edge:escape_keeps_utf8`, `edge:escape_keeps_utf8_e9`, each a
//!   `port_fix` line; valid escapes too, `["\xff","\u2603\n\xc3\xa9x"]`: jsonc.pm `Ã©`,
//!   native `é`, the `ruled-` lines of tests/jsonc.rs `RULED`). A string whose raw bytes are
//!   ASCII or not UTF-8 keeps jsonc.pm's reading, byte string included, so character mode
//!   prints it as Perl does; so does jsonc.pm's joining of escapes at U+0080-U+00FF into one
//!   byte string (`"\u00c3\u00a9"` reads `é` in a byte and a character text alike, as in
//!   jsonc.pm; PF-13 is about raw bytes).
//! - Repeated keys (ROOT 2): `Val::Obj` keeps a repeated
//!   key and both encoders write every pair in order, so a row writer reproduces log::row's
//!   repeated envelope keys (`"writer":"classic",...,"writer":"postcompact-fallback"`) byte for
//!   byte; `decode` keeps the last value of a repeated key, and `Val::get` the last pair, as
//!   every Perl reader does, so a stream with Perl and native rows reads one way.
//! - Nesting (ROOT 3): jsonc.pm's limit, copied: a value nested deeper than 512
//!   levels is `json: nesting too deep at <offset>` (`[` x 513 decodes, x 514 does not).
//!
//! `__test` builtins (testcmd.rs; tests/vectors/README.md "The files"):
//! - `json_roundtrip`: `{"input": <byte value>}` -> `{"encoded": <text>}` (decode, then
//!   encode_bytes) or `{"error": "json: ..."}` (the decoder's message, an answer).
//! - `jsonc_bytes`: `{"fields": [{"key", "value", "perl"?}]}` -> `{"encoded", "decoded",
//!   "log_line"}`. A field's value is a Perl character string (`perl` chars), a byte string
//!   (`perl` bytes, a byte value), or a number, boolean or null; a JSON integer is an IV (a UV
//!   past i64), any other number an NV; a key is a character string. `encoded` is encode_bytes
//!   of the ordered object, `decoded` that line decoded, and `log_line` the line log::append
//!   writes for the object (`row-too-large` past 4096 bytes with its newline,
//!   `row-not-one-line`), appended to a file in a temp folder of the builtin's own and read
//!   back, without its newline.
//! - `jsonc_encode` (this step's own, not in INDEX.tsv: no vector file pins character mode):
//!   `{"input": <byte value>}` -> `{"bytes": R, "chars": R}`. `bytes` decodes the input as a
//!   byte string (`decode`), `chars` as a character string (`decode_str` of the input after
//!   Perl's `utf8::decode` and `utf8::upgrade`: lax UTF-8 read as characters, other bytes as
//!   Latin-1). Each R is `{"utf8": <flag>, "hex": <Perl's internal buffer, hex>, "line": <hex>}`
//!   of `encode(value)` and `encode_bytes(value)`, or `{"error": "json: ..."}`.
//!   native/tests/jsonc.rs runs every json_roundtrip input through it and through jsonc.pm, and
//!   compares.

use crate::testkit::{Builtin, Ctx, Tv};

// ------------------------------------------------- rulings settled as copy (T11-Q1, T11-Q2)

/// T11-Q1: how the lax UTF-8 of Perl's `utf8::decode` is read and written back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaxUtf8 {
    /// Copy Perl: surrogates, code points past U+10FFFF and Perl's 5- to 13-byte forms pass
    /// through, and `encode_bytes` writes them back as they are.
    Perl,
    /// Each code point that is not a Unicode scalar value is read and written as U+FFFD: a
    /// character string's, and a byte string's where its bytes are lax UTF-8 (the module doc,
    /// T11-Q1). A byte string that is not lax UTF-8 is left as it is.
    Replace,
}

/// T11-Q2: a number literal past the double range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Infinity {
    /// Copy Perl: it decodes to infinity and encodes as the string `"Inf"` / `"-Inf"`.
    Perl,
    /// `decode` fails (`json: number out of range at <offset>`); an infinite or NaN NV encodes
    /// as `null`.
    Refuse,
}

/// T11-Q1, settled as copy (tests/vectors/README.md "Settled rulings"): Perl's behaviour.
pub const T11_Q1_LAX_UTF8: LaxUtf8 = LaxUtf8::Perl;
/// T11-Q2, settled as copy (tests/vectors/README.md "Settled rulings"): Perl's behaviour.
pub const T11_Q2_INFINITY: Infinity = Infinity::Perl;

/// The settings of the T11-Q1 and T11-Q2 rulings that one decode or encode follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub lax_utf8: LaxUtf8,
    pub infinity: Infinity,
}

/// The helper's settings: the two ruling constants.
pub const RULES: Rules = Rules {
    lax_utf8: T11_Q1_LAX_UTF8,
    infinity: T11_Q2_INFINITY,
};

// ------------------------------------------------------------------ the value model

/// A Perl string: its buffer and its UTF-8 flag (a character string when `utf8`, its buffer
/// Perl's internal UTF-8, else one byte per character).
#[derive(Clone, Debug, PartialEq)]
pub struct PStr {
    pub b: Vec<u8>,
    pub utf8: bool,
}

impl PStr {
    /// A byte string (what util::read_file gives).
    pub fn bytes(b: &[u8]) -> PStr {
        PStr {
            b: b.to_vec(),
            utf8: false,
        }
    }

    /// A character string.
    pub fn chars(s: &str) -> PStr {
        PStr {
            b: s.as_bytes().to_vec(),
            utf8: true,
        }
    }

    /// A Perl literal from ASCII source text (never flagged).
    pub fn ascii(s: &str) -> PStr {
        PStr {
            b: s.as_bytes().to_vec(),
            utf8: false,
        }
    }

    /// The characters as Perl sees them: code points of the internal UTF-8, or the bytes read
    /// as Latin-1.
    pub fn code_points(&self) -> Vec<u64> {
        if self.utf8 {
            perl_utf8_decode(&self.b).unwrap_or_else(|| {
                String::from_utf8_lossy(&self.b)
                    .chars()
                    .map(|c| c as u64)
                    .collect()
            })
        } else {
            self.b.iter().map(|&x| x as u64).collect()
        }
    }

    fn has_high(&self) -> bool {
        self.b.iter().any(|&x| x >= 0x80)
    }

    /// The characters as one byte form, the same for the same characters whatever the flag:
    /// the internal UTF-8 of the upgraded string. Perl's hash keys and `sort keys` compare
    /// strings this way (sv_cmp upgrades, then compares bytes), and UTF-8 byte order is code
    /// point order, Perl's longer forms included.
    pub fn key_form(&self) -> std::borrow::Cow<'_, [u8]> {
        if self.utf8 || !self.has_high() {
            std::borrow::Cow::Borrowed(&self.b)
        } else {
            std::borrow::Cow::Owned(self.upgraded().b)
        }
    }

    /// utf8::upgrade: the bytes, read as Latin-1, become characters.
    pub fn upgraded(&self) -> PStr {
        if self.utf8 {
            return self.clone();
        }
        let mut out = Vec::with_capacity(self.b.len() * 2);
        for &x in &self.b {
            push_utf8(&mut out, x as u64);
        }
        PStr { b: out, utf8: true }
    }
}

/// A Perl number: IV, UV or NV.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Num {
    Iv(i64),
    Uv(u64),
    Nv(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Null,
    Bool(bool),
    Num(Num),
    /// A string scalar used in numeric context (jsonc.pm `_is_number`): printed as a number
    /// when its numeric value stringifies back to the same text.
    NumStr(PStr),
    Str(PStr),
    Arr(Vec<Val>),
    /// jsonc::obj: keys in the given order.
    Obj(Vec<(PStr, Val)>),
    /// A Perl hash (what decode gives for an object): keys sorted on output.
    Map(Vec<(PStr, Val)>),
}

impl Val {
    /// The value of `key` in an Obj or Map (the last one when a key repeats), else None. Keys
    /// compare as characters, as a Perl hash lookup does: the byte key `\xe9` (Latin-1) is the
    /// key "é", and the byte key `C3 A9` is the two characters "Ã©".
    pub fn get(&self, key: &str) -> Option<&Val> {
        match self {
            Val::Obj(kv) | Val::Map(kv) => kv
                .iter()
                .rev()
                .find(|(k, _)| k.key_form().as_ref() == key.as_bytes())
                .map(|(_, v)| v),
            _ => None,
        }
    }
}

/// An ASCII string value.
pub fn s(x: &str) -> Val {
    Val::Str(PStr::ascii(x))
}

/// An ASCII string value, or null.
pub fn opt_str(x: Option<&str>) -> Val {
    x.map(s).unwrap_or(Val::Null)
}

/// An ordered object (jsonc::obj).
pub fn obj(kv: Vec<(&str, Val)>) -> Val {
    Val::Obj(kv.into_iter().map(|(k, v)| (PStr::ascii(k), v)).collect())
}

/// A hash (keys sorted on output).
pub fn map(kv: Vec<(&str, Val)>) -> Val {
    Val::Map(kv.into_iter().map(|(k, v)| (PStr::ascii(k), v)).collect())
}

// ------------------------------------------------------------------ Perl's UTF-8

/// Appends `cp` in Perl's internal UTF-8: surrogates and code points past U+10FFFF too, in the
/// 5- and 6-byte forms up to 0x7FFFFFFF, the 7-byte form (lead 0xFE) up to 36 bits and the
/// 13-byte form (lead 0xFF) above.
pub fn push_utf8(out: &mut Vec<u8>, cp: u64) {
    let (lead, n): (u8, u32) = match cp {
        0..=0x7F => {
            out.push(cp as u8);
            return;
        }
        0x80..=0x7FF => (0xC0, 1),
        0x800..=0xFFFF => (0xE0, 2),
        0x1_0000..=0x1F_FFFF => (0xF0, 3),
        0x20_0000..=0x3FF_FFFF => (0xF8, 4),
        0x400_0000..=0x7FFF_FFFF => (0xFC, 5),
        0x8000_0000..=0xF_FFFF_FFFF => (0xFE, 6),
        _ => (0xFF, 12),
    };
    let cp = cp as u128;
    out.push(lead | (cp >> (6 * n)) as u8);
    for k in (0..n).rev() {
        out.push(0x80 | ((cp >> (6 * k)) & 0x3F) as u8);
    }
}

/// utf8::decode's test (Perl 5.34's lax UTF-8, probed): well-formed sequences, no overlong
/// form; surrogates, code points past U+10FFFF and Perl's extended forms (5 to 7 bytes, and
/// 13 bytes up to IV_MAX) pass. The code points, or None.
pub fn perl_utf8_decode(b: &[u8]) -> Option<Vec<u64>> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let (cp, n) = lax_utf8_at(b, i)?;
        out.push(cp);
        i += n;
    }
    Some(out)
}

/// One character of Perl's lax UTF-8 at `i`: (code point, its length in bytes), or None.
fn lax_utf8_at(b: &[u8], i: usize) -> Option<(u64, usize)> {
    let x = *b.get(i)?;
    if x < 0x80 {
        return Some((x as u64, 1));
    }
    let (n, init, min): (usize, u64, u64) = match x {
        0xC0..=0xDF => (1, (x & 0x1F) as u64, 0x80),
        0xE0..=0xEF => (2, (x & 0x0F) as u64, 0x800),
        0xF0..=0xF7 => (3, (x & 0x07) as u64, 0x1_0000),
        0xF8..=0xFB => (4, (x & 0x03) as u64, 0x20_0000),
        0xFC..=0xFD => (5, (x & 0x01) as u64, 0x400_0000),
        0xFE => (6, 0, 0x8000_0000),
        0xFF => (12, 0, 0x10_0000_0000),
        _ => return None,
    };
    let mut cp = init as u128;
    for k in 1..=n {
        let c = *b.get(i + k)?;
        if c & 0xC0 != 0x80 {
            return None;
        }
        cp = (cp << 6) | (c & 0x3F) as u128;
    }
    if cp < min as u128 || cp > i64::MAX as u128 {
        return None;
    }
    Some((cp as u64, n + 1))
}

/// utf8::decode's test without building the code points.
pub fn is_lax_utf8(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        if b[i] < 0x80 {
            i += 1;
            continue;
        }
        match lax_utf8_at(b, i) {
            Some((_, n)) => i += n,
            None => return false,
        }
    }
    true
}

/// A Unicode scalar value (no surrogate, nothing past U+10FFFF).
fn is_scalar(cp: u64) -> bool {
    cp <= 0x10FFFF && !(0xD800..=0xDFFF).contains(&cp)
}

/// T11-Q1 `Replace`: lax UTF-8 bytes with each code point that is not a scalar value written
/// as U+FFFD (EF BF BD); bytes that are not lax UTF-8 come back as they are.
fn scalars_only(b: &[u8]) -> Vec<u8> {
    if !is_lax_utf8(b) {
        return b.to_vec();
    }
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some((cp, n)) = lax_utf8_at(b, i) {
        if is_scalar(cp) {
            out.extend_from_slice(&b[i..i + n]);
        } else {
            out.extend_from_slice("\u{FFFD}".as_bytes());
        }
        i += n;
    }
    out
}

// ------------------------------------------------------------------ numbers

/// Perl's stringification of an NV: "%.15g", and Inf, -Inf, NaN.
pub fn fmt_nv(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Inf".into() } else { "-Inf".into() };
    }
    if x == 0.0 {
        return "0".into(); // perl 5.34 prints -0.0 as "0" (probed)
    }
    // C's %.15g: P = 15, X = the exponent of the %e form; P > X >= -4 gives %f with P-1-X
    // decimals, else %e with P-1; then the trailing zeros go (no '#').
    let e = format!("{:.14e}", x);
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let xexp: i32 = exp.parse().unwrap_or(0);
    if !(-4..15).contains(&xexp) {
        let m = strip_zeros(mant);
        let sign = if xexp < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", m, sign, xexp.abs())
    } else {
        let decimals = (14 - xexp) as usize;
        strip_zeros(&format!("{:.*}", decimals, x)).to_string()
    }
}

fn strip_zeros(s: &str) -> &str {
    if !s.contains('.') {
        return s;
    }
    let t = s.trim_end_matches('0');
    t.strip_suffix('.').unwrap_or(t)
}

pub fn fmt_num(n: Num) -> String {
    match n {
        Num::Iv(i) => i.to_string(),
        Num::Uv(u) => u.to_string(),
        Num::Nv(f) => fmt_nv(f),
    }
}

/// `0 + "<json number literal>"` in Perl (jsonc.pm decode): an integer literal that fits IV or
/// UV stays an integer; anything else is strtod'd, and an exponent literal with an integral
/// value keeps an exact IV/UV (measured: "1e16" -> 10000000000000000); a fraction literal
/// goes through the IV-preserving `0 +` (`nv_add_zero`).
///
/// Perl versions differ at the IV edge: perl 5.34, 5.36 and 5.40 read `9.223372036854775808e18`
/// as the UV 9223372036854775808 (this follows them); perl 5.30 reads it as an NV and prints
/// `9.22337203685478e+18` (measured in an Ubuntu 20.04 container).
pub fn perl_num_from_literal(lit: &str) -> Num {
    let has_exp = lit.contains(['e', 'E']);
    if !has_exp && !lit.contains('.') {
        if let Ok(i) = lit.parse::<i64>() {
            return Num::Iv(i);
        }
        if let Ok(u) = lit.parse::<u64>() {
            return Num::Uv(u);
        }
    }
    let f: f64 = lit.parse().unwrap_or(f64::NAN);
    if has_exp && f.is_finite() && f.fract() == 0.0 {
        if (-9223372036854775808.0..9223372036854775808.0).contains(&f) {
            return Num::Iv(f as i64);
        }
        if f > 0.0 && f < 18446744073709551616.0 {
            return Num::Uv(f as u64);
        }
        return Num::Nv(f);
    }
    nv_add_zero(f)
}

/// jsonc.pm `_is_number` and `(0 + $v) . ''` for a pure NV: (prints as a number, text).
///
/// For an integral NV with 2**53 <= |v| < 2**62 (and -2**62 itself) Perl's answer depends on
/// the process's history and on the Perl version. Measured, each probe in a fresh process:
/// - perl 5.34 (macOS), 5.36 (Debian bookworm) and 5.30 (Ubuntu 20.04): the first NV that
///   reaches `_is_number` in a process prints as a number (its %.15g text); every such NV
///   after it prints as a string. Any NV flips the state (`[0.5]` first,
///   then `[1e16]` gives `"1e+16"`); an IV or a string encoded first does not. One line can
///   hold both forms: `{"a":4000000000000000000.0,"b":4000000000000000000.0}` encodes as
///   `{"a":4e+18,"b":"4e+18"}`.
/// - perl 5.40 (Debian trixie): always a number.
///
/// This copies the 5.34/5.36 state after a process's first NV (a string), so the native
/// differs from jsonc.pm on the first NV of a perl process in this range, and on every one
/// under perl 5.40: a recording made there shows those values as numbers.
pub fn nv_output(f: f64) -> (bool, String) {
    const P53: f64 = 9007199254740992.0;
    const P62: f64 = 4611686018427387904.0;
    if !f.is_finite() {
        return (false, fmt_nv(f));
    }
    if f.fract() == 0.0 {
        if f.abs() < P53 {
            return (true, (f as i64).to_string());
        }
        if (P53..P62).contains(&f) || (-P62..=-P53).contains(&f) {
            return (false, fmt_nv(f));
        }
    }
    (true, fmt_nv(f))
}

/// The IV-preserving `0 + NV`.
pub fn nv_add_zero(f: f64) -> Num {
    if f.is_finite() && f.fract() == 0.0 && f.abs() < 9007199254740992.0 {
        return Num::Iv(f as i64);
    }
    Num::Nv(f)
}

/// /^-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][-+]?[0-9]+)?$/: only such text can print back the same.
fn is_json_number(t: &[u8]) -> bool {
    let digits = |i: &mut usize| {
        let s = *i;
        while t.get(*i).is_some_and(u8::is_ascii_digit) {
            *i += 1;
        }
        *i - s
    };
    let mut i = 0;
    if t.first() == Some(&b'-') {
        i += 1;
    }
    match t.get(i) {
        Some(b'0') => i += 1,
        Some(b'1'..=b'9') => {
            digits(&mut i);
        }
        _ => return false,
    }
    if t.get(i) == Some(&b'.') {
        i += 1;
        if digits(&mut i) == 0 {
            return false;
        }
    }
    if matches!(t.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(t.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return false;
        }
    }
    i == t.len()
}

/// jsonc.pm `_is_number` for a string used in numeric context: its text as a number, or None.
fn numstr_prints_as_number(s: &PStr) -> Option<String> {
    if s.utf8 || !is_json_number(&s.b) {
        return None;
    }
    let t = std::str::from_utf8(&s.b).ok()?;
    let n = perl_num_from_literal(t);
    let canon = fmt_num(n);
    let finite = !matches!(n, Num::Nv(f) if !f.is_finite());
    (canon == t && finite).then_some(canon)
}

// ------------------------------------------------------------------ decode

/// jsonc::decode's message: `json: <reason> at <offset>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeError(pub String);

/// jsonc::decode of a byte string, with the helper's ruling settings.
pub fn decode(raw: &[u8]) -> Result<Val, DecodeError> {
    decode_with(raw, RULES)
}

/// jsonc::decode with the given ruling settings.
pub fn decode_with(raw: &[u8], rules: Rules) -> Result<Val, DecodeError> {
    // `utf8::decode` takes lax UTF-8; the flag turns on only with a non-ASCII character.
    let char_text = raw.iter().any(|&x| x >= 0x80) && is_lax_utf8(raw);
    decode_text(raw, char_text, rules, true)
}

/// jsonc::decode as jsonc.pm has it, without the PF-13 reading: for Claude Code's settings files, whose
/// values choose programs, grant consent and protect, so both helpers must read one value there.
pub fn decode_as_perl(raw: &[u8]) -> Result<Val, DecodeError> {
    let char_text = raw.iter().any(|&x| x >= 0x80) && is_lax_utf8(raw);
    decode_text(raw, char_text, RULES, false)
}

/// jsonc::decode of a Perl string (bytes or characters), with the helper's ruling settings.
pub fn decode_str(text: &PStr) -> Result<Val, DecodeError> {
    decode_str_with(text, RULES)
}

/// jsonc::decode of a Perl string with the given ruling settings. A character string skips
/// `utf8::decode` and is read as characters even when it is all ASCII.
pub fn decode_str_with(text: &PStr, rules: Rules) -> Result<Val, DecodeError> {
    if !text.utf8 {
        return decode_with(&text.b, rules);
    }
    if is_lax_utf8(&text.b) {
        return decode_text(&text.b, true, rules, true);
    }
    // not a buffer Perl can hold; read what it says
    decode_text(
        String::from_utf8_lossy(&text.b).as_bytes(),
        true,
        rules,
        true,
    )
}

/// The decoder over `t`: Perl's internal UTF-8 of a character text, or a byte text, with `pf13` or
/// without.
fn decode_text(t: &[u8], char_text: bool, rules: Rules, pf13: bool) -> Result<Val, DecodeError> {
    let mut d = Dec {
        t,
        p: 0,
        char_text,
        rules,
        pf13,
    };
    let v = d.value(0)?;
    d.ws();
    if d.p < d.t.len() {
        return d.err("trailing text", d.p);
    }
    Ok(v)
}

struct Dec<'a> {
    /// The text's bytes: the internal UTF-8 of its characters (character text) or its bytes.
    /// `p` is a byte index; every place it stops is a character boundary.
    t: &'a [u8],
    p: usize,
    char_text: bool,
    rules: Rules,
    /// The PF-13 reading (module text).
    pf13: bool,
}

/// utf8::upgrade of a string buffer being built: its bytes, read as Latin-1, as UTF-8.
fn upgrade_buf(b: &mut Vec<u8>) {
    if b.iter().any(|&x| x >= 0x80) {
        let mut out = Vec::with_capacity(b.len() * 2);
        for &x in b.iter() {
            push_utf8(&mut out, x as u64);
        }
        *b = out;
    }
}

impl Dec<'_> {
    fn ws(&mut self) {
        while self.p < self.t.len() && matches!(self.t[self.p], b' ' | b'\t' | b'\r' | b'\n') {
            self.p += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.t.get(self.p).copied()
    }

    /// The message with Perl's offset: characters before byte `at` in a character text (the
    /// bytes that do not continue a sequence), else bytes.
    fn err<T>(&self, what: &str, at: usize) -> Result<T, DecodeError> {
        let at = if self.char_text {
            self.t[..at].iter().filter(|&&x| x & 0xC0 != 0x80).count()
        } else {
            at
        };
        Err(DecodeError(format!("json: {what} at {at}")))
    }

    fn value(&mut self, depth: usize) -> Result<Val, DecodeError> {
        if depth > 512 {
            return self.err("nesting too deep", self.p);
        }
        self.ws();
        let Some(ch) = self.peek() else {
            return self.err("unexpected end", self.p);
        };
        if ch == b'{' {
            self.p += 1;
            let mut h: Vec<(PStr, Val)> = Vec::new();
            self.ws();
            if self.peek() == Some(b'}') {
                self.p += 1;
                return Ok(Val::Map(h));
            }
            // A Perl hash: the same key (as characters) replaces the value and the key's form
            // (measured). Each key's index in `h`, by its characters (`key_form`).
            let mut at: std::collections::HashMap<Vec<u8>, usize> =
                std::collections::HashMap::new();
            loop {
                self.ws();
                if self.peek() != Some(b'"') {
                    return self.err("expected string key", self.p);
                }
                let k = self.string()?;
                self.ws();
                if self.peek() != Some(b':') {
                    return self.err("expected ':'", self.p);
                }
                self.p += 1;
                let v = self.value(depth + 1)?;
                match at.entry(k.key_form().into_owned()) {
                    std::collections::hash_map::Entry::Occupied(e) => h[*e.get()] = (k, v),
                    std::collections::hash_map::Entry::Vacant(e) => {
                        e.insert(h.len());
                        h.push((k, v));
                    }
                }
                self.ws();
                let d = self.peek();
                self.p += 1;
                if d == Some(b',') {
                    continue;
                }
                if d == Some(b'}') {
                    return Ok(Val::Map(h));
                }
                return self.err("expected ',' or '}'", self.p - 1);
            }
        }
        if ch == b'[' {
            self.p += 1;
            let mut a = Vec::new();
            self.ws();
            if self.peek() == Some(b']') {
                self.p += 1;
                return Ok(Val::Arr(a));
            }
            loop {
                a.push(self.value(depth + 1)?);
                self.ws();
                let d = self.peek();
                self.p += 1;
                if d == Some(b',') {
                    continue;
                }
                if d == Some(b']') {
                    return Ok(Val::Arr(a));
                }
                return self.err("expected ',' or ']'", self.p - 1);
            }
        }
        if ch == b'"' {
            return Ok(Val::Str(self.string()?));
        }
        if let Some(n) = self.number()? {
            return Ok(Val::Num(n));
        }
        for (lit, v) in [
            ("true", Val::Bool(true)),
            ("false", Val::Bool(false)),
            ("null", Val::Null),
        ] {
            if self.t[self.p..].starts_with(lit.as_bytes()) {
                self.p += lit.len();
                return Ok(v);
            }
        }
        self.err("unexpected character", self.p)
    }

    fn is_digit(&self, i: usize) -> bool {
        self.t.get(i).is_some_and(u8::is_ascii_digit)
    }

    /// /\G(-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][-+]?[0-9]+)?)/, then `0 + $n`.
    fn number(&mut self) -> Result<Option<Num>, DecodeError> {
        let s = self.p;
        let mut i = s;
        if self.t.get(i) == Some(&b'-') {
            i += 1;
        }
        if self.t.get(i) == Some(&b'0') {
            i += 1;
        } else if self.is_digit(i) {
            while self.is_digit(i) {
                i += 1;
            }
        } else {
            return Ok(None);
        }
        if self.t.get(i) == Some(&b'.') && self.is_digit(i + 1) {
            i += 1;
            while self.is_digit(i) {
                i += 1;
            }
        }
        if matches!(self.t.get(i), Some(b'e' | b'E')) {
            let mut j = i + 1;
            if matches!(self.t.get(j), Some(b'+' | b'-')) {
                j += 1;
            }
            if self.is_digit(j) {
                while self.is_digit(j) {
                    j += 1;
                }
                i = j;
            }
        }
        // ASCII digits, signs, '.', 'e' only
        let lit = std::str::from_utf8(&self.t[s..i]).unwrap_or("");
        let n = perl_num_from_literal(lit);
        if self.rules.infinity == Infinity::Refuse && matches!(n, Num::Nv(f) if !f.is_finite()) {
            return self.err("number out of range", s);
        }
        self.p = i;
        Ok(Some(n))
    }

    /// `\uXXXX` at `i` (ASCII hex digits only, as Perl's [0-9a-fA-F]).
    fn hex4(&self, i: usize) -> Option<u64> {
        let h = self.t.get(i..i + 4)?;
        let mut n = 0u64;
        for &x in h {
            let d = (x as char).to_digit(16).filter(|_| x.is_ascii())?;
            n = n << 4 | d as u64;
        }
        Some(n)
    }

    fn string(&mut self) -> Result<PStr, DecodeError> {
        self.p += 1; // the opening quote
        // Perl's $out starts as a byte string; a character appended upgrades it. `b` holds
        // its buffer: bytes until `flagged`, then the internal UTF-8.
        let mut b: Vec<u8> = Vec::new();
        let mut flagged = false;
        let replace = self.rules.lax_utf8 == LaxUtf8::Replace;
        // A byte text's string as written: its raw runs and its escapes' code points, for the
        // PF-13 reading of a string with an escape at U+0080 or above (`pf13_reading`).
        let mut segs: Vec<Seg> = Vec::new();
        let mut high_esc = false;
        loop {
            let Some(ch) = self.peek() else {
                return self.err("bad string", self.p);
            };
            if ch != b'"' && ch != b'\\' && ch > 0x1f {
                let s = self.p;
                while let Some(x) = self.peek() {
                    if x == b'"' || x == b'\\' || x <= 0x1f {
                        break;
                    }
                    self.p += 1;
                }
                let run = &self.t[s..self.p];
                if !self.char_text {
                    segs.push(Seg::Raw(s, self.p));
                }
                if self.char_text {
                    // characters of the text (their internal UTF-8 already)
                    if !flagged {
                        upgrade_buf(&mut b);
                        flagged = true;
                    }
                    if replace {
                        b.extend_from_slice(&scalars_only(run));
                    } else {
                        b.extend_from_slice(run);
                    }
                } else if flagged {
                    for &x in run {
                        push_utf8(&mut b, x as u64);
                    }
                } else {
                    b.extend_from_slice(run);
                }
                continue;
            }
            if ch == b'"' {
                self.p += 1;
                if self.pf13 && high_esc && !self.char_text {
                    // PF-13: raw UTF-8 beside the escape reads as UTF-8
                    let (raw_high, raw_utf8) = self.raw_runs(&segs);
                    if raw_high && raw_utf8 {
                        b = self.pf13_reading(&segs, replace);
                        flagged = true;
                    }
                }
                if flagged && b.iter().all(|&x| x < 0x80) {
                    flagged = false; // utf8::downgrade of an ASCII string
                }
                if !flagged && replace && b.iter().any(|&x| x >= 0x80) {
                    // a byte string encode_bytes would read as lax UTF-8 (T11-Q1)
                    b = scalars_only(&b);
                }
                return Ok(PStr { b, utf8: flagged });
            }
            // a backslash (or a control character: bad string)
            let at = self.p;
            if ch == b'\\'
                && self.t.get(at + 1) == Some(&b'u')
                && let Some(mut cp) = self.hex4(at + 2)
            {
                self.p = at + 6;
                if (0xD800..=0xDBFF).contains(&cp) {
                    let lo = (self.t.get(self.p) == Some(&b'\\')
                        && self.t.get(self.p + 1) == Some(&b'u'))
                    .then(|| self.hex4(self.p + 2))
                    .flatten()
                    .filter(|lo| (0xDC00..=0xDFFF).contains(lo));
                    match lo {
                        Some(lo) => {
                            self.p += 6;
                            cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                        }
                        None => cp = 0xFFFD,
                    }
                } else if (0xDC00..=0xDFFF).contains(&cp) {
                    cp = 0xFFFD;
                }
                if !self.char_text {
                    segs.push(Seg::Esc(cp));
                    high_esc |= cp >= 0x80;
                }
                if flagged {
                    push_utf8(&mut b, cp);
                } else if cp <= 0xFF {
                    b.push(cp as u8);
                } else {
                    upgrade_buf(&mut b);
                    flagged = true;
                    push_utf8(&mut b, cp);
                }
                continue;
            }
            if ch == b'\\' {
                let u = match self.t.get(at + 1) {
                    Some(b'"') => Some(b'"'),
                    Some(b'\\') => Some(b'\\'),
                    Some(b'/') => Some(b'/'),
                    Some(b'b') => Some(0x08),
                    Some(b'f') => Some(0x0c),
                    Some(b'n') => Some(b'\n'),
                    Some(b'r') => Some(b'\r'),
                    Some(b't') => Some(b'\t'),
                    _ => None,
                };
                if let Some(u) = u {
                    if !self.char_text {
                        segs.push(Seg::Esc(u as u64));
                    }
                    b.push(u); // ASCII: the same byte in either form
                    self.p = at + 2;
                    continue;
                }
            }
            return self.err("bad string", at);
        }
    }
}

/// A piece of a byte text's string: a raw run (`t[from..to]`) or an escape's code point.
enum Seg {
    Raw(usize, usize),
    Esc(u64),
}

impl Dec<'_> {
    /// A byte text's string's raw runs: (any byte past 0x7F, every run with one is lax UTF-8).
    /// A run is judged whole, so a sequence that an escape splits is not UTF-8.
    fn raw_runs(&self, segs: &[Seg]) -> (bool, bool) {
        let (mut high, mut utf8) = (false, true);
        for s in segs {
            if let Seg::Raw(a, z) = *s {
                let run = &self.t[a..z];
                if run.iter().any(|&x| x >= 0x80) {
                    high = true;
                    utf8 &= is_lax_utf8(run);
                }
            }
        }
        (high, utf8)
    }

    /// PF-13 (module text): a byte text's string that holds an escape at U+0080 or above and
    /// raw UTF-8 (`raw_runs`: every run with a byte past 0x7F is lax UTF-8, as a string without
    /// such an escape is read by `encode_bytes`), read on its own as internal UTF-8 (a character
    /// string): its raw runs as UTF-8, its escapes as their characters. jsonc.pm instead
    /// upgrades the raw bytes as Latin-1 once an escape past U+00FF flags the string
    /// (`["\xe9","\xc3\xa9\udcff"]`: `Ã©` and U+FFFD, native `é` and U+FFFD), and appends
    /// an escape at U+0080-U+00FF as one byte to the raw ones, which encode_bytes then reads as
    /// Latin-1 when the whole is not UTF-8 (`"\xc3\xa9\u00e9"`: jsonc.pm `Ã©é`, native `éé`).
    fn pf13_reading(&self, segs: &[Seg], replace: bool) -> Vec<u8> {
        let mut out = Vec::new();
        for s in segs {
            match *s {
                Seg::Raw(a, z) if replace => out.extend_from_slice(&scalars_only(&self.t[a..z])),
                Seg::Raw(a, z) => out.extend_from_slice(&self.t[a..z]),
                Seg::Esc(cp) => push_utf8(&mut out, cp),
            }
        }
        out
    }
}

// ------------------------------------------------------------------ encode

/// The output text with its representation, joined as Perl joins strings.
struct Out {
    b: Vec<u8>,
    utf8: bool,
}

impl Out {
    fn push_ascii(&mut self, s: &str) {
        self.b.extend_from_slice(s.as_bytes());
    }

    /// Perl concatenation: a byte string joined to a character string is upgraded (Latin-1).
    fn push(&mut self, p: &PStr) {
        if p.utf8 == self.utf8 {
            self.b.extend_from_slice(&p.b);
        } else if p.utf8 {
            let up = PStr::bytes(&self.b).upgraded();
            self.b = up.b;
            self.utf8 = true;
            self.b.extend_from_slice(&p.b);
        } else {
            self.b.extend_from_slice(&p.upgraded().b);
        }
    }
}

/// jsonc.pm `_str`.
fn esc_str(s: &PStr, bytes_mode: bool, rules: Rules) -> PStr {
    let mut s = s.clone();
    if bytes_mode {
        if s.utf8 {
            s.utf8 = false; // utf8::encode
        } else if s.has_high() && perl_utf8_decode(&s.b).is_none() {
            // bytes that are not UTF-8 are taken as Latin-1
            s = PStr::bytes(&s.upgraded().b);
        }
    }
    // T11-Q1 Replace: a character string's code points, a byte string's lax UTF-8 (in
    // character mode too, so a byte string that never went through decode prints no
    // surrogate's bytes)
    if rules.lax_utf8 == LaxUtf8::Replace && s.has_high() {
        s.b = scalars_only(&s.b);
    }
    let mut out = Vec::with_capacity(s.b.len() + 2);
    out.push(b'"');
    let mut i = 0;
    while i < s.b.len() {
        let x = s.b[i];
        match x {
            b'"' => out.extend_from_slice(b"\\\""),
            b'\\' => out.extend_from_slice(b"\\\\"),
            b'\n' => out.extend_from_slice(b"\\n"),
            b'\r' => out.extend_from_slice(b"\\r"),
            b'\t' => out.extend_from_slice(b"\\t"),
            0x08 => out.extend_from_slice(b"\\b"),
            0x0c => out.extend_from_slice(b"\\f"),
            0x00..=0x1f | 0x7f => out.extend_from_slice(format!("\\u{x:04x}").as_bytes()),
            0xe2 if (s.utf8 || bytes_mode)
                && s.b.get(i + 1) == Some(&0x80)
                && matches!(s.b.get(i + 2), Some(0xa8 | 0xa9)) =>
            {
                // U+2028 / U+2029: a character, or its UTF-8 bytes under encode_bytes
                out.extend_from_slice(if s.b[i + 2] == 0xa8 {
                    b"\\u2028"
                } else {
                    b"\\u2029"
                });
                i += 3;
                continue;
            }
            _ => out.push(x),
        }
        i += 1;
    }
    out.push(b'"');
    PStr {
        b: out,
        utf8: s.utf8,
    }
}

fn enc(v: &Val, bytes_mode: bool, rules: Rules, out: &mut Out) {
    match v {
        Val::Null => out.push_ascii("null"),
        Val::Bool(b) => out.push_ascii(if *b { "true" } else { "false" }),
        Val::Num(Num::Nv(f)) => {
            // _is_number: `0 + $v eq $v` and `$v * 0 == 0`; when the `0 +` text differs, or for
            // Inf and NaN, Perl prints a string.
            let (is_num, text) = nv_output(*f);
            if !f.is_finite() && rules.infinity == Infinity::Refuse {
                out.push_ascii("null")
            } else if is_num {
                out.push_ascii(&text)
            } else {
                out.push(&esc_str(&PStr::ascii(&text), bytes_mode, rules))
            }
        }
        Val::Num(n) => out.push_ascii(&fmt_num(*n)),
        Val::NumStr(s) => match numstr_prints_as_number(s) {
            Some(n) => out.push_ascii(&n),
            None => out.push(&esc_str(s, bytes_mode, rules)),
        },
        Val::Str(s) => out.push(&esc_str(s, bytes_mode, rules)),
        Val::Arr(a) => {
            out.push_ascii("[");
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push_ascii(",");
                }
                enc(x, bytes_mode, rules, out);
            }
            out.push_ascii("]");
        }
        Val::Obj(kv) => {
            out.push_ascii("{");
            for (i, (k, x)) in kv.iter().enumerate() {
                if i > 0 {
                    out.push_ascii(",");
                }
                out.push(&esc_str(k, bytes_mode, rules));
                out.push_ascii(":");
                enc(x, bytes_mode, rules, out);
            }
            out.push_ascii("}");
        }
        Val::Map(kv) => {
            // `sort keys`: by the keys' characters (`key_form`, code point order)
            let forms: Vec<_> = kv.iter().map(|(k, _)| k.key_form()).collect();
            let mut idx: Vec<usize> = (0..kv.len()).collect();
            idx.sort_by(|&a, &b| forms[a].cmp(&forms[b]));
            out.push_ascii("{");
            for (n, &i) in idx.iter().enumerate() {
                if n > 0 {
                    out.push_ascii(",");
                }
                out.push(&esc_str(&kv[i].0, bytes_mode, rules));
                out.push_ascii(":");
                enc(&kv[i].1, bytes_mode, rules, out);
            }
            out.push_ascii("}");
        }
    }
}

/// jsonc::encode: one line in character mode (printing it through args::out gives `.b`).
pub fn encode(v: &Val) -> PStr {
    encode_with(v, RULES)
}

/// jsonc::encode with the given ruling settings.
pub fn encode_with(v: &Val, rules: Rules) -> PStr {
    let mut o = Out {
        b: Vec::new(),
        utf8: false,
    };
    enc(v, false, rules, &mut o);
    PStr {
        b: o.b,
        utf8: o.utf8,
    }
}

/// jsonc::encode_bytes: one line as UTF-8 bytes.
pub fn encode_bytes(v: &Val) -> Vec<u8> {
    encode_bytes_with(v, RULES)
}

/// jsonc::encode_bytes with the given ruling settings.
pub fn encode_bytes_with(v: &Val, rules: Rules) -> Vec<u8> {
    let mut o = Out {
        b: Vec::new(),
        utf8: false,
    };
    enc(v, true, rules, &mut o);
    o.b
}

// ------------------------------------------------------------------ __test builtins

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[
        Builtin {
            name: "json_roundtrip",
            run: t_json_roundtrip,
        },
        Builtin {
            name: "jsonc_bytes",
            run: t_jsonc_bytes,
        },
        Builtin {
            name: "jsonc_encode",
            run: t_jsonc_encode,
        },
    ]
}

fn obj_tv(kv: Vec<(&str, Tv)>) -> Tv {
    Tv::Obj(kv.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn input_bytes(ctx: &Ctx, input: &Tv) -> Result<Vec<u8>, String> {
    ctx.bytes(input.get("input").ok_or("no input")?)
}

fn t_json_roundtrip(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let raw = input_bytes(ctx, input)?;
    Ok(match decode(&raw) {
        Ok(v) => obj_tv(vec![("encoded", Tv::text(&encode_bytes(&v)))]),
        Err(e) => obj_tv(vec![("error", Tv::Str(e.0))]),
    })
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `utf8::decode` then `utf8::upgrade` of bytes: lax UTF-8 as characters, else Latin-1.
fn as_chars(raw: &[u8]) -> PStr {
    if is_lax_utf8(raw) {
        PStr {
            b: raw.to_vec(),
            utf8: true,
        }
    } else {
        PStr::bytes(raw).upgraded()
    }
}

fn t_jsonc_encode(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let raw = input_bytes(ctx, input)?;
    let answer = |r: Result<Val, DecodeError>| match r {
        Ok(v) => {
            let e = encode(&v);
            obj_tv(vec![
                ("utf8", Tv::Bool(e.utf8)),
                ("hex", Tv::Str(hex(&e.b))),
                ("line", Tv::Str(hex(&encode_bytes(&v)))),
            ])
        }
        Err(e) => obj_tv(vec![("error", Tv::Str(e.0))]),
    };
    Ok(obj_tv(vec![
        ("bytes", answer(decode(&raw))),
        ("chars", answer(decode_str(&as_chars(&raw)))),
    ]))
}

/// A vector's number: an IV when it is an integer that fits (a UV past i64), else an NV.
fn tv_num(t: &str) -> Result<Num, String> {
    if let Ok(i) = t.parse::<i64>() {
        return Ok(Num::Iv(i));
    }
    if let Ok(u) = t.parse::<u64>() {
        return Ok(Num::Uv(u));
    }
    t.parse::<f64>()
        .map(Num::Nv)
        .map_err(|_| format!("bad number {t}"))
}

fn field_val(ctx: &Ctx, f: &Tv) -> Result<Val, String> {
    let v = f.get("value").ok_or("field: no value")?;
    match f
        .get("perl")
        .map(|p| p.as_str().ok_or("perl is not a string"))
    {
        Some(Ok("bytes")) => Ok(Val::Str(PStr::bytes(&ctx.bytes(v)?))),
        Some(Ok("chars")) => {
            let b = ctx.bytes(v)?;
            let t = std::str::from_utf8(&b).map_err(|_| "a chars value is not UTF-8")?;
            Ok(Val::Str(PStr::chars(t)))
        }
        Some(Ok(other)) => Err(format!("perl {other:?}")),
        Some(Err(e)) => Err(e.into()),
        None => match v {
            Tv::Num(t) => Ok(Val::Num(tv_num(t)?)),
            Tv::Bool(b) => Ok(Val::Bool(*b)),
            Tv::Null => Ok(Val::Null),
            _ => Err("a value without perl is not a number, boolean or null".into()),
        },
    }
}

fn key_pstr(k: &str) -> PStr {
    if k.is_ascii() {
        PStr::ascii(k)
    } else {
        PStr::chars(k)
    }
}

/// A decoded value as the harness's JSON (strings as characters).
fn val_tv(v: &Val) -> Result<Tv, String> {
    let text = |p: &PStr| -> Result<String, String> {
        p.code_points()
            .into_iter()
            .map(|c| {
                u32::try_from(c)
                    .ok()
                    .and_then(char::from_u32)
                    .ok_or_else(|| format!("code point {c:#x} is not a character"))
            })
            .collect()
    };
    Ok(match v {
        Val::Null => Tv::Null,
        Val::Bool(b) => Tv::Bool(*b),
        Val::Num(Num::Nv(f)) if !f.is_finite() => return Err(format!("number {}", fmt_nv(*f))),
        Val::Num(n) => Tv::Num(fmt_num(*n)),
        Val::NumStr(p) | Val::Str(p) => Tv::Str(text(p)?),
        Val::Arr(a) => Tv::Arr(a.iter().map(val_tv).collect::<Result<_, _>>()?),
        Val::Obj(kv) | Val::Map(kv) => Tv::Obj(
            kv.iter()
                .map(|(k, x)| Ok((text(k)?, val_tv(x)?)))
                .collect::<Result<_, String>>()?,
        ),
    })
}

/// log::append's line for an object: (the line, or its die message).
fn log_line(row: &Val) -> Result<Vec<u8>, String> {
    crate::corelib::log::line(encode_bytes(row))
}

/// Appends `line` and a newline to rows.jsonl in a new temp folder and reads the file back;
/// the folder goes when done, or with the exit routine's clean-ups.
fn append_and_read(line: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Write;
    let dir = crate::testkit::fresh_dir("jsonc-bytes").map_err(|e| format!("temp folder: {e}"))?;
    let file = dir.join("rows.jsonl");
    let (d, f) = (dir.clone(), file.clone());
    let token = crate::exit::register(crate::exit::Cleanup::Call(Box::new(move || {
        let _ = std::fs::remove_file(&f);
        let _ = std::fs::remove_dir(&d);
    })));
    let mut row = line.to_vec();
    row.push(b'\n');
    let res = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .and_then(|mut h| h.write_all(&row))
        .and_then(|_| std::fs::read(&file))
        .map_err(|e| format!("rows.jsonl: {e}"));
    if let Some(crate::exit::Cleanup::Call(done)) = crate::exit::unregister(token) {
        done();
    }
    res
}

fn t_jsonc_bytes(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let fields = input
        .get("fields")
        .and_then(Tv::as_arr)
        .ok_or("no fields")?;
    let mut kv = Vec::with_capacity(fields.len());
    for f in fields {
        let k = f.get("key").and_then(Tv::as_str).ok_or("field: no key")?;
        kv.push((key_pstr(k), field_val(ctx, f)?));
    }
    let row = Val::Obj(kv);
    let out = encode_bytes(&row);
    let back = decode(&out).map_err(|e| format!("decode of the line: {}", e.0))?;
    let mut written = append_and_read(&log_line(&row)?)?;
    if written.last() == Some(&b'\n') {
        written.pop();
    }
    Ok(obj_tv(vec![
        ("encoded", Tv::text(&out)),
        ("decoded", val_tv(&back)?),
        ("log_line", Tv::text(&written)),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERL: Rules = Rules {
        lax_utf8: LaxUtf8::Perl,
        infinity: Infinity::Perl,
    };
    const FIXED: Rules = Rules {
        lax_utf8: LaxUtf8::Replace,
        infinity: Infinity::Refuse,
    };

    fn rt(raw: &[u8], rules: Rules) -> Result<Vec<u8>, String> {
        decode_with(raw, rules)
            .map(|v| encode_bytes_with(&v, rules))
            .map_err(|e| e.0)
    }

    #[test]
    fn get_takes_the_last_of_a_repeated_key() {
        let v = Val::Map(vec![(PStr::ascii("a"), s("1")), (PStr::ascii("a"), s("2"))]);
        assert_eq!(v.get("a"), Some(&s("2")));
        assert_eq!(obj(vec![("b", Val::Null)]).get("b"), Some(&Val::Null));
        assert_eq!(s("x").get("a"), None);
    }

    #[test]
    fn get_compares_characters_as_a_perl_hash_does() {
        // the Latin-1 byte key \xe9 is "é"; the byte key C3 A9 is the two characters "Ã©"
        let v = Val::Map(vec![
            (PStr::bytes(b"\xe9"), s("latin1")),
            (PStr::bytes(b"\xc3\xa9x"), s("two")),
            (PStr::chars("\u{414}"), s("char")),
        ]);
        assert_eq!(v.get("\u{e9}"), Some(&s("latin1")));
        assert_eq!(v.get("\u{e9}x"), None);
        assert_eq!(v.get("\u{c3}\u{a9}x"), Some(&s("two")));
        assert_eq!(v.get("\u{414}"), Some(&s("char")));
        // what decode gives: \u00e9 is a byte key, found by the character
        let d = decode(b"{\"\\u00e9\":1}").unwrap();
        assert_eq!(d.get("\u{e9}"), Some(&Val::Num(Num::Iv(1))));
    }

    #[test]
    fn decode_str_reads_a_character_string_as_characters() {
        // perl: decode of q{["\u00e9abc"]} gives a byte string; after utf8::upgrade of the
        // same text, a character string (probed on 5.34)
        let text = b"[\"\\u00e9abc\"]";
        let bytes = decode_str(&PStr::bytes(text)).unwrap();
        assert_eq!(bytes, Val::Arr(vec![Val::Str(PStr::bytes(b"\xe9abc"))]));
        let chars = decode_str(&PStr::bytes(text).upgraded()).unwrap();
        assert_eq!(chars, Val::Arr(vec![Val::Str(PStr::chars("\u{e9}abc"))]));
        assert_eq!(encode(&chars), PStr::chars("[\"\u{e9}abc\"]"));
        // an escape alone stays a byte string; ASCII is downgraded
        assert_eq!(
            decode_str(&PStr::chars("[\"\\u00e9\",\"a\"]")).unwrap(),
            Val::Arr(vec![
                Val::Str(PStr::bytes(b"\xe9")),
                Val::Str(PStr::ascii("a"))
            ])
        );
        // offsets count characters
        assert_eq!(
            decode_str(&PStr::chars("[\"\u{414}\",]")).unwrap_err().0,
            "json: unexpected character at 5"
        );
    }

    #[test]
    fn a_large_object_decodes_in_linear_time() {
        let n = 50_000;
        let mut t = String::from("{");
        for i in 0..n {
            t.push_str(&format!("\"k{i}\":{i},"));
        }
        t.push_str("\"k7\":\"last\"}");
        let start = std::time::Instant::now();
        let v = decode(t.as_bytes()).unwrap();
        let took = start.elapsed();
        let Val::Map(kv) = &v else {
            panic!("not a map")
        };
        assert_eq!(kv.len(), n);
        assert_eq!(v.get("k7"), Some(&s("last")));
        // a quadratic key search took 35 s on 20,000 keys in a debug build
        assert!(took.as_secs() < 10, "{n} keys took {took:?}");
    }

    #[test]
    fn the_settled_questions_copy_perl() {
        assert_eq!(T11_Q1_LAX_UTF8, LaxUtf8::Perl);
        assert_eq!(T11_Q2_INFINITY, Infinity::Perl);
        assert_eq!(RULES, PERL);
    }

    #[test]
    fn t11_q1_surrogates_both_ways() {
        // json_roundtrip edge:cesu_surrogate: Perl writes the surrogate bytes back
        let raw = b"\"\xed\xa0\x80\"";
        assert_eq!(rt(raw, PERL).unwrap(), raw.to_vec());
        assert_eq!(rt(raw, FIXED).unwrap(), b"\"\xef\xbf\xbd\"".to_vec());
        // past U+10FFFF and a 5-byte form, inside an array with a scalar value beside them
        let raw = b"[\"\xf4\x90\x80\x80\",\"\xf8\x88\x80\x80\x80\",\"\xc3\xa9\"]";
        assert_eq!(rt(raw, PERL).unwrap(), raw.to_vec());
        assert_eq!(
            rt(raw, FIXED).unwrap(),
            b"[\"\xef\xbf\xbd\",\"\xef\xbf\xbd\",\"\xc3\xa9\"]".to_vec()
        );
        // a byte string that never went through decode (a path read from disk)
        let v = Val::Str(PStr::bytes(b"a\xed\xb0\x80"));
        assert_eq!(encode_bytes_with(&v, PERL), b"\"a\xed\xb0\x80\"".to_vec());
        assert_eq!(encode_bytes_with(&v, FIXED), b"\"a\xef\xbf\xbd\"".to_vec());
        // Latin-1 bytes are not lax UTF-8 either way: taken as Latin-1
        let v = Val::Str(PStr::bytes(b"caf\xe9"));
        assert_eq!(encode_bytes_with(&v, FIXED), b"\"caf\xc3\xa9\"".to_vec());
        // character mode under Replace: a flagged string with a surrogate
        let v = Val::Str(PStr {
            b: b"\xed\xa0\x80".to_vec(),
            utf8: true,
        });
        assert_eq!(encode_with(&v, PERL).b, b"\"\xed\xa0\x80\"".to_vec());
        assert_eq!(encode_with(&v, FIXED).b, b"\"\xef\xbf\xbd\"".to_vec());
        // a lone \ud800 escape is U+FFFD either way
        assert_eq!(
            rt(b"\"\\ud800\"", PERL).unwrap(),
            b"\"\xef\xbf\xbd\"".to_vec()
        );
    }

    #[test]
    fn t11_q1_decode_half() {
        // a character text: the surrogate is read as U+FFFD under Replace
        let raw = b"\"\xed\xa0\x80\"";
        assert_eq!(
            decode_with(raw, PERL),
            Ok(Val::Str(PStr {
                b: b"\xed\xa0\x80".to_vec(),
                utf8: true
            }))
        );
        assert_eq!(
            decode_with(raw, FIXED),
            Ok(Val::Str(PStr::chars("\u{FFFD}")))
        );
        // two surrogate keys are one U+FFFD key under Replace, the last value winning
        let raw = b"{\"\xed\xa0\x80\":1,\"\xed\xa0\x81\":2}";
        assert_eq!(
            decode_with(raw, FIXED),
            Ok(Val::Map(vec![(
                PStr::chars("\u{FFFD}"),
                Val::Num(Num::Iv(2))
            )]))
        );
        let Ok(Val::Map(kv)) = decode_with(raw, PERL) else {
            panic!("not a map")
        };
        assert_eq!(kv.len(), 2);
        // a byte text (the \xe9 is not UTF-8): the surrogate's bytes are a byte string, which
        // Replace reads as encode_bytes does; character mode then prints no surrogate
        let raw = b"[\"\xe9\",\"\xed\xa0\x80\"]";
        let fixed = decode_with(raw, FIXED).unwrap();
        assert_eq!(
            fixed,
            Val::Arr(vec![
                Val::Str(PStr::bytes(b"\xe9")),
                Val::Str(PStr::bytes(b"\xef\xbf\xbd"))
            ])
        );
        assert_eq!(
            encode_with(&fixed, FIXED),
            PStr::bytes(b"[\"\xe9\",\"\xef\xbf\xbd\"]")
        );
        let perl = decode_with(raw, PERL).unwrap();
        assert_eq!(
            encode_with(&perl, PERL),
            PStr::bytes(b"[\"\xe9\",\"\xed\xa0\x80\"]")
        );
        assert_eq!(
            encode_bytes_with(&perl, PERL),
            b"[\"\xc3\xa9\",\"\xed\xa0\x80\"]".to_vec()
        );
        // escapes that spell the surrogate's bytes make a byte string too
        assert_eq!(
            decode_with(b"\"\\u00ed\\u00a0\\u0080\"", FIXED),
            Ok(Val::Str(PStr::bytes(b"\xef\xbf\xbd")))
        );
        assert_eq!(
            decode_with(b"\"\\u00ed\\u00a0\\u0080\"", PERL),
            Ok(Val::Str(PStr::bytes(b"\xed\xa0\x80")))
        );
        // character mode, a byte string that never went through decode
        let v = Val::Str(PStr::bytes(b"a\xed\xb0\x80"));
        assert_eq!(encode_with(&v, PERL), PStr::bytes(b"\"a\xed\xb0\x80\""));
        assert_eq!(encode_with(&v, FIXED), PStr::bytes(b"\"a\xef\xbf\xbd\""));
        // Latin-1 is left alone in character mode
        let v = Val::Str(PStr::bytes(b"caf\xe9"));
        assert_eq!(encode_with(&v, FIXED), PStr::bytes(b"\"caf\xe9\""));
    }

    #[test]
    fn t11_q2_infinity_both_ways() {
        assert_eq!(rt(b"1e400", PERL).unwrap(), b"\"Inf\"".to_vec());
        assert_eq!(rt(b"-1e400", PERL).unwrap(), b"\"-Inf\"".to_vec());
        assert_eq!(
            rt(b"1e400", FIXED).unwrap_err(),
            "json: number out of range at 0"
        );
        assert_eq!(
            rt(b"[1, -1e400]", FIXED).unwrap_err(),
            "json: number out of range at 4"
        );
        // the largest double stays a number either way
        for r in [PERL, FIXED] {
            assert_eq!(
                rt(b"1.7976931348623157e308", r).unwrap(),
                b"1.79769313486232e+308"
            );
        }
        let inf = Val::Arr(vec![
            Val::Num(Num::Nv(f64::INFINITY)),
            Val::Num(Num::Nv(f64::NAN)),
        ]);
        assert_eq!(encode_bytes_with(&inf, PERL), b"[\"Inf\",\"NaN\"]".to_vec());
        assert_eq!(encode_bytes_with(&inf, FIXED), b"[null,null]".to_vec());
        assert_eq!(encode_with(&inf, FIXED).b, b"[null,null]".to_vec());
    }

    #[test]
    fn perl_lax_utf8_forms() {
        // what perl 5.34's utf8::decode takes and gives (probed)
        for (b, cp) in [
            (&b"\xed\xa0\x80"[..], 0xD800u64),
            (b"\xf4\x90\x80\x80", 0x110000),
            (b"\xf7\xbf\xbf\xbf", 0x1FFFFF),
            (b"\xf8\x88\x80\x80\x80", 0x200000),
            (b"\xfc\x84\x80\x80\x80\x80", 0x4000000),
            (b"\xfd\xbf\xbf\xbf\xbf\xbf", 0x7FFFFFFF),
            (b"\xfe\x82\x80\x80\x80\x80\x80", 0x80000000),
            (b"\xfe\xbf\xbf\xbf\xbf\xbf\xbf", 0xF_FFFF_FFFF),
            (
                b"\xff\x80\x80\x80\x80\x80\x81\x80\x80\x80\x80\x80\x80",
                0x10_0000_0000,
            ),
            (
                b"\xff\x80\x87\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf\xbf",
                i64::MAX as u64,
            ),
            (b"\xef\xbf\xbe", 0xFFFE),
        ] {
            assert_eq!(perl_utf8_decode(b), Some(vec![cp]), "{b:x?}");
            assert!(
                is_lax_utf8(b) && is_lax_utf8(&[b"a", b, b"z"].concat()),
                "{b:x?}"
            );
            let mut back = Vec::new();
            push_utf8(&mut back, cp);
            assert_eq!(back, b.to_vec());
        }
        for b in [
            &b"\xc0\xaf"[..],
            b"\xc1\xbf",
            b"\xe0\x80\xaf",
            b"\xf8\x80\x80\x80\xaf",
            b"\xff\x80\x80\x80\x80\x80\x80\x81\x80\x80\x80\x80\x80",
            b"\xff\x80\x88\x80\x80\x80\x80\x80\x80\x80\x80\x80\x80",
            b"\xc3",
            b"\x80",
            b"a\xbf",
            b"\xe9t",
        ] {
            assert_eq!(perl_utf8_decode(b), None, "{b:x?}");
            assert!(!is_lax_utf8(b), "{b:x?}");
        }
    }

    #[test]
    fn nv_text() {
        assert_eq!(fmt_nv(0.1), "0.1");
        assert_eq!(fmt_nv(1e20), "1e+20");
        assert_eq!(fmt_nv(1e-5), "1e-05");
        assert_eq!(fmt_nv(-1.25e-7), "-1.25e-07");
        assert_eq!(fmt_nv(123456789012345.5), "123456789012346");
        assert_eq!(fmt_nv(-0.0), "0");
        assert_eq!(nv_output(1e15), (true, "1000000000000000".to_string()));
        assert_eq!(nv_output(1e16), (false, "1e+16".to_string()));
        assert_eq!(nv_output(1e21), (true, "1e+21".to_string()));
    }

    #[test]
    fn nv_from_2_53_copies_perl_after_its_first_nv() {
        // perl 5.34/5.36 after one NV in the process (nv_output's doc): a string from 2**53
        // up to 2**62, and from -2**62 up to -2**53, both ends of the negative range included
        const P53: f64 = 9007199254740992.0;
        const P62: f64 = 4611686018427387904.0;
        for f in [P53, -P53, -P62, 1e16, 4e18, P62 - 1024.0] {
            assert!(!nv_output(f).0, "{f}");
        }
        for f in [P53 - 1.0, -(P53 - 1.0), P62, -P62 - 1024.0, 1e19] {
            assert!(nv_output(f).0, "{f}");
        }
        // the second of two such values: what perl prints for both after its first NV
        assert_eq!(
            rt(b"[9007199254740992.0,9007199254740992.0]", PERL).unwrap(),
            b"[\"9.00719925474099e+15\",\"9.00719925474099e+15\"]"
        );
        assert_eq!(
            rt(b"[-4611686018427387904.0,4611686018427387904.0]", PERL).unwrap(),
            b"[\"-4.61168601842739e+18\",4.61168601842739e+18]"
        );
    }

    #[test]
    fn literals() {
        assert_eq!(perl_num_from_literal("1e16"), Num::Iv(10000000000000000));
        assert_eq!(
            perl_num_from_literal("18446744073709551615"),
            Num::Uv(u64::MAX)
        );
        assert_eq!(perl_num_from_literal("-0.0"), Num::Iv(0));
        assert_eq!(perl_num_from_literal("-0"), Num::Iv(0));
        assert_eq!(perl_num_from_literal("0.5"), Num::Nv(0.5));
        assert_eq!(
            rt(b"-9223372036854775809", PERL).unwrap(),
            b"-9.22337203685478e+18"
        );
        assert_eq!(
            rt(b"-9223372036854775808", PERL).unwrap(),
            b"-9223372036854775808"
        );
    }

    #[test]
    fn numstr_prints_back_or_stays_a_string() {
        let ns = |t: &str| encode_bytes(&Val::NumStr(PStr::ascii(t)));
        assert_eq!(ns("42"), b"42");
        assert_eq!(ns("-1.5"), b"-1.5");
        assert_eq!(ns("042"), b"\"042\"");
        assert_eq!(ns("1.0"), b"\"1.0\"");
        assert_eq!(ns("1e400"), b"\"1e400\"");
        assert_eq!(ns(" 1"), b"\" 1\"");
        assert_eq!(ns(""), b"\"\"");
        // a character string is never a number (`_is_number`'s first test)
        assert_eq!(
            encode_bytes(&Val::NumStr(PStr::chars("42"))),
            b"\"42\"".to_vec()
        );
        assert!(is_json_number(b"-0.5e+3") && !is_json_number(b"1.") && !is_json_number(b"-"));
    }

    #[test]
    fn latin1_rule_and_character_mode() {
        let v = Val::Str(PStr::bytes(b"caf\xe9"));
        assert_eq!(encode_bytes(&v), b"\"caf\xc3\xa9\"".to_vec());
        // character mode keeps the byte string as Latin-1 characters, flag off
        assert_eq!(encode(&v), PStr::bytes(b"\"caf\xe9\""));
        // ... and joined to a character string it is upgraded
        let mixed = Val::Arr(vec![v, Val::Str(PStr::chars("\u{414}"))]);
        let e = encode(&mixed);
        assert!(e.utf8);
        assert_eq!(e.b, "[\"caf\u{e9}\",\"\u{414}\"]".as_bytes());
        assert_eq!(
            encode_bytes(&mixed),
            "[\"caf\u{e9}\",\"\u{414}\"]".as_bytes()
        );
        // U+2028 escaped as a character and as UTF-8 bytes under encode_bytes only
        assert_eq!(encode(&Val::Str(PStr::chars("\u{2028}"))).b, b"\"\\u2028\"");
        assert_eq!(
            encode_bytes(&Val::Str(PStr::bytes("\u{2029}".as_bytes()))),
            b"\"\\u2029\""
        );
        assert_eq!(
            encode(&Val::Str(PStr::bytes("\u{2029}".as_bytes()))).b,
            "\"\u{2029}\"".as_bytes()
        );
    }

    #[test]
    fn decode_reads_strings_per_document() {
        // a UTF-8 document: strings with non-ASCII are characters, ASCII ones bytes
        let v = decode("[\"\u{e9}\",\"a\"]".as_bytes()).unwrap();
        assert_eq!(
            v,
            Val::Arr(vec![
                Val::Str(PStr::chars("\u{e9}")),
                Val::Str(PStr::ascii("a"))
            ])
        );
        // a byte document: each string is bytes; encode_bytes decides per string
        let raw = b"[\"\xc3\xa9\",\"\xe9\"]";
        assert_eq!(
            rt(raw, PERL).unwrap(),
            b"[\"\xc3\xa9\",\"\xc3\xa9\"]".to_vec()
        );
        // \u00e9 alone is a byte, \u0414 makes a character string
        assert_eq!(
            decode(b"\"\\u00e9\"").unwrap(),
            Val::Str(PStr::bytes(b"\xe9"))
        );
        assert_eq!(
            decode(b"\"\\u00e9\\u0414\"").unwrap(),
            Val::Str(PStr::chars("\u{e9}\u{414}"))
        );
        // in a byte document, bytes after a character are Latin-1 characters
        assert_eq!(
            decode(b"[\"\\u0414\xe9\"]").unwrap(),
            Val::Arr(vec![Val::Str(PStr::chars("\u{414}\u{e9}"))])
        );
        // offsets count characters in a UTF-8 document
        assert_eq!(
            decode("[\"\u{e9}\",]".as_bytes()).unwrap_err().0,
            "json: unexpected character at 5"
        );
        assert_eq!(
            decode(b"[\"\xe9\",]").unwrap_err().0,
            "json: unexpected character at 5"
        );
    }

    #[test]
    fn decode_errors_and_hash_keys() {
        for (raw, msg) in [
            (&b""[..], "json: unexpected end at 0"),
            (b"[1,]", "json: unexpected character at 3"),
            (b"{\"a\"}", "json: expected ':' at 4"),
            (b"[1 2]", "json: expected ',' or ']' at 3"),
            (b"01", "json: trailing text at 1"),
            (b"\"abc", "json: bad string at 4"),
            (b"\"a\\x\"", "json: bad string at 2"),
            (b"\"a\x01b\"", "json: bad string at 2"),
            (b"{1:2}", "json: expected string key at 1"),
        ] {
            assert_eq!(decode(raw).unwrap_err().0, msg, "{raw:x?}");
        }
        let deep = |n: usize| [vec![b'['; n], vec![b']'; n]].concat();
        assert!(decode(&deep(513)).is_ok());
        assert_eq!(
            decode(&deep(514)).unwrap_err().0,
            "json: nesting too deep at 513"
        );
        // the last of a repeated key wins; keys sort by code point
        assert_eq!(
            rt(b"{\"b\":1,\"a\":2,\"b\":3}", PERL).unwrap(),
            b"{\"a\":2,\"b\":3}"
        );
        assert_eq!(
            rt("{\"\u{e9}\":1,\"z\":2}".as_bytes(), PERL).unwrap(),
            "{\"z\":2,\"\u{e9}\":1}".as_bytes()
        );
    }

    #[test]
    fn jsonc_bytes_builtin_answers() {
        let ctx = Ctx {
            root: crate::testkit::repo_dir().to_path_buf(),
        };
        let input = Tv::parse(
            r#"{"fields":[{"key":"m","perl":"bytes","value":"a · b"},{"key":"l","perl":"bytes","value":{"$b64":"Y2Fm6Q=="}},{"key":"kД","value":1},{"key":"c","value":1e+21}]}"#.as_bytes(),
        )
        .unwrap();
        let out = t_jsonc_bytes(&ctx, &input).unwrap();
        let line = "{\"m\":\"a · b\",\"l\":\"café\",\"kД\":1,\"c\":1e+21}";
        assert_eq!(out.get("encoded"), Some(&Tv::Str(line.into())));
        assert_eq!(out.get("log_line"), Some(&Tv::Str(line.into())));
        let dec = out.get("decoded").unwrap();
        assert_eq!(dec.get("l"), Some(&Tv::Str("café".into())));
        assert_eq!(dec.get("c"), Some(&Tv::Num("1e+21".into())));
        let big = Val::Obj(vec![(PStr::ascii("x"), s(&"y".repeat(4090)))]);
        assert_eq!(log_line(&big).unwrap_err(), "row-too-large");
        let ok = Val::Obj(vec![(PStr::ascii("x"), s(&"y".repeat(4087)))]);
        assert_eq!(log_line(&ok).unwrap().len(), 4095);
        // 4096 bytes before the newline: one past log.pm's $MAX with it
        let edge = Val::Obj(vec![(PStr::ascii("x"), s(&"y".repeat(4088)))]);
        assert_eq!(encode_bytes(&edge).len(), 4096);
        assert_eq!(log_line(&edge).unwrap_err(), "row-too-large");
    }

    #[test]
    fn t11_q3_lone_escapes_are_u_fffd() {
        // json_roundtrip edge:lone_high, lone_low, lone_low_max, high_then_a, lone_keys_merge,
        // under either T11-Q1 setting
        for rules in [PERL, FIXED] {
            for (raw, want) in [
                (&b"\"\\ud800\""[..], "\"\u{FFFD}\""),
                (b"\"\\udc00x\"", "\"\u{FFFD}x\""),
                (b"\"\\udfff\"", "\"\u{FFFD}\""),
                (b"\"\\ud800\\u0041\"", "\"\u{FFFD}A\""),
                (b"\"\\ud800\\ud800\\udc00\"", "\"\u{FFFD}\u{10000}\""),
                (b"{\"\\ud800\":1,\"\\udfff\":2}", "{\"\u{FFFD}\":2}"),
            ] {
                assert_eq!(rt(raw, rules).unwrap(), want.as_bytes(), "{raw:x?}");
            }
        }
    }

    #[test]
    fn pf13_accent_beside_a_high_escape() {
        let chars = |s: &str| Val::Str(PStr::chars(s));
        // a byte text (the \xe9 alone is not UTF-8): jsonc.pm reads the second string as
        // "Ã©" + U+FFFD; PF-13 reads the raw UTF-8 as UTF-8
        let raw = b"[\"\xe9\",\"\xc3\xa9\\udcff\"]";
        for rules in [PERL, FIXED] {
            let v = decode_with(raw, rules).unwrap();
            assert_eq!(
                v,
                Val::Arr(vec![
                    Val::Str(PStr::bytes(b"\xe9")),
                    chars("\u{e9}\u{FFFD}")
                ])
            );
            assert_eq!(
                encode_bytes_with(&v, rules),
                "[\"\u{e9}\",\"\u{e9}\u{FFFD}\"]".as_bytes()
            );
        }
        // the escape first, a simple escape between, a high escape beside
        assert_eq!(
            decode(b"[\"\xff\",\"\\u2603\\n\xc3\xa9\\u00e9\"]").unwrap(),
            Val::Arr(vec![
                Val::Str(PStr::bytes(b"\xff")),
                chars("\u{2603}\n\u{e9}\u{e9}")
            ])
        );
        // a run that is not UTF-8 keeps every run Latin-1 (jsonc.pm's reading)
        assert_eq!(
            decode(b"\"\\u0414\xe9\xc3\xa9\"").unwrap(),
            chars("\u{414}\u{e9}\u{c3}\u{a9}")
        );
        assert_eq!(
            decode(b"\"\xc3\xa9\\u0414\xe9\"").unwrap(),
            chars("\u{c3}\u{a9}\u{414}\u{e9}")
        );
        // a sequence the escape splits is two runs, neither UTF-8
        assert_eq!(
            decode(b"[\"\xff\",\"\xc3\\u0414\xa9\"]").unwrap(),
            Val::Arr(vec![
                Val::Str(PStr::bytes(b"\xff")),
                chars("\u{c3}\u{414}\u{a9}")
            ])
        );
        // an escape at U+0080-U+00FF beside raw UTF-8 (PF-13, edge:escape_keeps_utf8_e9):
        // jsonc.pm's byte string C3 A9 E9 is not UTF-8, so encode_bytes would print "Ã©é"
        let v = decode(b"[\"\xff\",\"\xc3\xa9\\u00e9\"]").unwrap();
        assert_eq!(
            v,
            Val::Arr(vec![Val::Str(PStr::bytes(b"\xff")), chars("\u{e9}\u{e9}")])
        );
        assert_eq!(encode_bytes(&v), "[\"\u{ff}\",\"\u{e9}\u{e9}\"]".as_bytes());
        // with no raw byte past 0x7F the string stays jsonc.pm's: a byte string, and escapes
        // that spell UTF-8 read as it, as in a character text
        assert_eq!(
            decode(b"[\"\xff\",\"a\\u00e9\"]").unwrap(),
            Val::Arr(vec![
                Val::Str(PStr::bytes(b"\xff")),
                Val::Str(PStr::bytes(b"a\xe9"))
            ])
        );
        assert_eq!(
            decode(b"[\"\xff\",\"\\u00c3\\u00a9\"]").unwrap(),
            Val::Arr(vec![
                Val::Str(PStr::bytes(b"\xff")),
                Val::Str(PStr::bytes(b"\xc3\xa9"))
            ])
        );
        // a raw run that is not UTF-8 keeps jsonc.pm's byte string
        assert_eq!(
            decode(b"\"\xe9\\u00e9\"").unwrap(),
            Val::Str(PStr::bytes(b"\xe9\xe9"))
        );
        // surrogate bytes in the raw run: kept under Perl, U+FFFD under Replace
        let raw = b"[\"\xff\",\"\xed\xa0\x80\\u0414\"]";
        let Val::Arr(a) = decode_with(raw, PERL).unwrap() else {
            panic!()
        };
        assert_eq!(
            a[1],
            Val::Str(PStr {
                b: b"\xed\xa0\x80\xd0\x94".to_vec(),
                utf8: true
            })
        );
        let Val::Arr(a) = decode_with(raw, FIXED).unwrap() else {
            panic!()
        };
        assert_eq!(a[1], chars("\u{FFFD}\u{414}"));
    }

    #[test]
    fn repeated_keys_written_in_order_read_last() {
        // log::row's envelope repeats `writer`: both pairs are written, in order
        let row = Val::Obj(vec![
            (PStr::ascii("writer"), s("classic")),
            (PStr::ascii("sid"), s("a")),
            (PStr::ascii("writer"), s("postcompact-fallback")),
        ]);
        let line = br#"{"writer":"classic","sid":"a","writer":"postcompact-fallback"}"#;
        assert_eq!(encode_bytes(&row), line.to_vec());
        assert_eq!(encode(&row).b, line.to_vec());
        assert_eq!(row.get("writer"), Some(&s("postcompact-fallback")));
        // read back: one key, the last value
        let back = decode(line).unwrap();
        assert_eq!(back.get("writer"), Some(&s("postcompact-fallback")));
        let Val::Map(kv) = &back else { panic!() };
        assert_eq!(kv.len(), 2);
        assert_eq!(
            encode_bytes(&back),
            br#"{"sid":"a","writer":"postcompact-fallback"}"#.to_vec()
        );
    }
}
