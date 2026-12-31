//! detect: the marker and closing-line detector, the normalized body and the verdict of a summary
//! (plugin/helper/lib/detect.pm, whose header has the rules). Pure: the spec's patterns come in as a
//! [`Grammar`], which a command makes once.
//!
//! A text is read as characters when its bytes are UTF-8 (`util::text`), else as bytes, and its lines
//! keep that kind. Not here: `alias_scan`.

use super::ctx::Ctx;
use super::idrange::{captures, part, pat, re, word};
use super::rc::number;
use super::spec::{self, Spec};
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use crate::rx::{Flags, Hay, Rx, RxErr};

/// What the detector takes from the spec and assets/canary-baseline.json. A key that is missing or
/// damaged is an error where it is first needed, with Perl's die text.
pub struct Grammar {
    marker: Result<Rx, String>,
    /// None: the spec has no `marker_scopeless_re`.
    scopeless: Option<Result<Rx, String>>,
    sentinel: Result<Rx, String>,
    /// The closing line `normalize` looks for, where it is another one than `sentinel`.
    body_end: Option<Result<Rx, String>>,
    /// None: the default, [`ACUITY`].
    acuity: Option<Result<Rx, String>>,
    /// `_trailers`: both files' lists, without the patterns that do not compile.
    trailers: Result<Vec<Rx>, String>,
    /// The spec's list alone, as `_engine_line` reads it.
    engine: Result<Vec<Rx>, String>,
    main: Vec<PStr>,
    sub: Vec<PStr>,
    /// `unclosed_required`: main, sub; empty for one that is no list.
    required: [Vec<PStr>; 2],
}

fn texts(l: &[Val]) -> Vec<PStr> {
    l.iter().filter_map(util::scalar).collect()
}

/// A trailer's pattern; None when Perl does not take it.
fn trailer(p: &PStr) -> Result<Option<Rx>, String> {
    match spec::rx(p) {
        Ok(rx) => Ok(Some(rx)),
        Err(RxErr::Compile(_)) => Ok(None),
        Err(e) => Err(format!("spec: copy_trailers: {}", e.message())),
    }
}

impl Grammar {
    pub fn load(ctx: &Ctx, spec: &Spec) -> Grammar {
        let re = |key: &str| spec.has(key).then(|| spec.re(key));
        let source = |t: &Val| match t {
            Val::Map(_) => t.get("re").and_then(util::scalar),
            t => util::scalar(t),
        };
        let baseline = fs::read_file(&ctx.asset_path("canary-baseline.json"), None)
            .and_then(|raw| jsonc::decode(&raw).ok())
            .filter(util::is_hash);
        let more: &[Val] = match baseline.as_ref().and_then(|b| b.get("copy_trailers")) {
            Some(Val::Arr(a)) => a,
            _ => &[],
        };
        let listed = spec.list("copy_trailers");
        let trailers = listed.iter().chain(more).filter_map(source);
        let trailers = trailers.filter(|p| !p.b.is_empty());
        let engine = listed.iter().filter_map(util::scalar).map(|p| {
            trailer(&p)?.ok_or_else(|| "spec: copy_trailers does not compile".to_string())
        });
        let required = |k: &str| match spec.get("unclosed_required") {
            Ok(r) if util::is_hash(r) => match r.get(k) {
                Some(Val::Arr(a)) => texts(a),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        Grammar {
            marker: spec.re("marker_re"),
            scopeless: re("marker_scopeless_re"),
            sentinel: spec.re("sentinel_re"),
            body_end: None,
            acuity: re("acuity_re"),
            trailers: trailers.filter_map(|p| trailer(&p).transpose()).collect(),
            engine: engine.collect(),
            main: texts(spec.list("sections_main")),
            sub: texts(spec.list("sections_subagent")),
            required: [required("main"), required("sub")],
        }
    }

    /// No grammar: whatever asks for a pattern gets this error.
    pub fn without(e: &str) -> Grammar {
        Grammar {
            marker: Err(e.into()),
            scopeless: None,
            sentinel: Err(e.into()),
            body_end: None,
            acuity: None,
            trailers: Err(e.into()),
            engine: Err(e.into()),
            main: Vec::new(),
            sub: Vec::new(),
            required: [Vec::new(), Vec::new()],
        }
    }

    /// The grammar of a run's plugin.
    pub fn of(rc: &super::rc::RunCtx) -> Result<Grammar, String> {
        let spec = rc.spec.as_ref().map_err(Clone::clone)?;
        Ok(Grammar::load(&rc.ctx, spec))
    }

    /// The vectors' `trailers`, after the shipped ones.
    fn add_trailers(&mut self, more: &[PStr]) -> Result<(), String> {
        let l = self.trailers.as_mut().map_err(|e| e.clone())?;
        for p in more {
            // patterns of the test files, not of a spec
            l.push(Rx::new(p, Flags::default()).map_err(|e| e.message().to_string())?);
        }
        Ok(())
    }

    /// The same grammar with another marker and closing line, whole ones alone (alias_scan.rs). What
    /// reads a text's end (`normalize`) keeps the spec's closing line in Perl; see there.
    pub(super) fn with_alias(mut self, marker: Rx, sentinel: Rx) -> Grammar {
        self.body_end = Some(std::mem::replace(&mut self.sentinel, Ok(sentinel)));
        self.marker = Ok(marker);
        self.scopeless = None;
        self
    }

    pub fn sentinel_re(&self) -> Result<&Rx, String> {
        self.sentinel.as_ref().map_err(Clone::clone)
    }

    fn marker_re(&self) -> Result<&Rx, String> {
        self.marker.as_ref().map_err(Clone::clone)
    }

    /// The nonce of a line in the closing line's grammar.
    fn closing_nonce(&self, line: &PStr) -> Result<Option<String>, String> {
        Ok(first_group(self.sentinel_re()?, &util::trim_end(line), 1))
    }

    /// Whether `normalize` takes a line after the summary's end as its closing line.
    fn ends_body(&self, line: &PStr) -> Result<bool, String> {
        match &self.body_end {
            None => Ok(self.closing_nonce(line)?.is_some()),
            Some(re) => {
                let re = re.as_ref().map_err(Clone::clone)?;
                Ok(first_group(re, &util::trim_end(line), 1).is_some())
            }
        }
    }

    fn is_heading(&self, line: &PStr) -> bool {
        let mut heads = self.main.iter().chain(&self.sub);
        heads.any(|h| starts_with(line, h))
    }
}

/// Group `i` of the first match, empty when it took no part.
fn first_group(rx: &Rx, s: &PStr, i: usize) -> Option<String> {
    let g = captures(rx, &Hay::new(s), 0)?;
    Some(word(s, &g, i).unwrap_or_default())
}

fn matches(rx: &Rx, s: &PStr) -> bool {
    captures(rx, &Hay::new(s), 0).is_some()
}

/// `index($s, $head) == 0`
pub(super) fn starts_with(s: &PStr, head: &PStr) -> bool {
    s.key_form().starts_with(&head.key_form())
}

fn blank(l: &PStr) -> bool {
    !util::has_nonspace(l)
}

/// The line without its leading white space (`^\s*`).
fn unindented(l: &PStr) -> &[u8] {
    let b = l.b.as_slice();
    if b.first().is_none_or(|c| (0x21..0x80).contains(c)) {
        return b;
    }
    let first = l
        .code_points()
        .iter()
        .position(|&c| !util::space(c, l.utf8));
    let n = first.map_or(b.len(), |n| util::head(l, n).b.len());
    &b[n..]
}

fn find(b: &[u8], word: &str) -> Option<usize> {
    b.windows(word.len()).position(|w| w == word.as_bytes())
}

/// Bytes of a text of `like`'s kind.
fn same_kind(like: &PStr, b: &[u8]) -> PStr {
    PStr {
        b: b.to_vec(),
        utf8: like.utf8,
    }
}

const INSTALLED: &[u8] = b"This session is being continued";

/// `^\s*Summary:\s*$`
fn summary_line(l: &PStr) -> bool {
    let rest = unindented(l).strip_prefix(b"Summary:");
    rest.is_some_and(|r| blank(&same_kind(l, r)))
}

/// `$NOTE_TAG`: a self-closing tag alone on its line, as Claude Code opens a note of its own.
fn note_tag(l: &PStr) -> bool {
    let end = l.b.iter().rposition(|c| !matches!(c, b' ' | b'\t'));
    let body = end.and_then(|e| l.b[..=e].strip_prefix(b"<"));
    let Some(body) = body.and_then(|x| x.strip_suffix(b"/>")) else {
        return false;
    };
    let name = |c: &&u8| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-');
    let n = body.iter().take_while(name).count();
    body.first().is_some_and(u8::is_ascii_alphabetic)
        && body.get(n).is_none_or(|c| matches!(c, b' ' | b'\t'))
        && !body[n..].iter().any(|c| matches!(c, b'<' | b'>'))
}

/// A line the head may go on with after a note: another head part, or the marker.
fn head_part(l: &PStr) -> bool {
    let u = unindented(l);
    let blocks: [&[u8]; 3] = [
        b"<tools-used-before-summary>",
        b"<analysis>",
        b"<system-reminder>",
    ];
    l.b.starts_with(INSTALLED)
        || blocks.iter().any(|t| u.starts_with(t))
        || summary_line(l)
        || l.b.starts_with(b"<summary>")
        || (l.utf8 && l.b.starts_with("\u{27ea}".as_bytes()))
}

/// The index after the run of Claude Code's notes at `i`, when a head part or the marker follows it,
/// else `i`.
fn skip_notes(l: &[PStr], i: usize) -> usize {
    let mut k = i;
    loop {
        while l.get(k).is_some_and(blank) {
            k += 1;
        }
        let Some(x) = l.get(k) else { return i };
        if !note_tag(x) {
            return if k > i && head_part(x) { k } else { i };
        }
        k += 1;
        let text = |x: &PStr| !blank(x) && !note_tag(x) && !head_part(x);
        if l.get(k).is_some_and(text) {
            k += 1;
        }
    }
}

/// detect::normalize's answer.
#[derive(Clone, Debug)]
pub struct Body {
    pub lines: Vec<PStr>,
    pub normalized: PStr,
    /// The place of a closing line moved in from after `</summary>`.
    pub moved: Option<usize>,
    /// Text after `</summary>` stayed outside the body, so no copy holds it.
    pub left: bool,
}

/// `split /\n/, $text, -1`: none for an empty text.
pub(super) fn lines_of(text: &PStr) -> Vec<PStr> {
    if text.b.is_empty() {
        return Vec::new();
    }
    let lines = text.b.split(|&c| c == b'\n');
    lines.map(|l| same_kind(text, l)).collect()
}

/// `join("\n", @lines)`
pub(super) fn joined(lines: &[PStr]) -> PStr {
    if !lines.windows(2).all(|w| w[0].utf8 == w[1].utf8) {
        let lines: Vec<PStr> = lines.iter().map(PStr::upgraded).collect();
        return joined(&lines);
    }
    let b: Vec<&[u8]> = lines.iter().map(|l| l.b.as_slice()).collect();
    PStr {
        b: b.join(&b'\n'),
        utf8: lines.first().is_some_and(|l| l.utf8),
    }
}

/// The line after the first one from `i` on that holds `close`.
fn after_block(l: &[PStr], i: usize, close: &str) -> Option<usize> {
    let at = l[i..].iter().position(|x| find(&x.b, close).is_some())?;
    Some(i + at + 1)
}

/// How many lines the head of a summary takes. A `<summary>` line with text goes on as that text.
fn head_end(l: &mut [PStr]) -> usize {
    // Notes are head parts in an installed message alone, up to its `Summary:` line or `<summary>`
    // tag
    let mut i = skip_notes(l, 0);
    if !l.get(i).is_some_and(|x| x.b.starts_with(INSTALLED)) {
        i = 0;
    }
    let mut installed = false;
    while let Some(x) = l.get(i) {
        let u = unindented(x);
        if blank(x) {
            i += 1;
        } else if x.b.starts_with(INSTALLED) {
            installed = true;
            i += 1;
        } else if installed && note_tag(x) {
            let k = skip_notes(l, i);
            if k == i {
                break;
            }
            i = k;
        } else if u.starts_with(b"<tools-used-before-summary>") {
            // an unclosed one takes all
            i = after_block(l, i, "</tools-used-before-summary>").unwrap_or(l.len());
        } else if u.starts_with(b"<analysis>") || u.starts_with(b"<system-reminder>") {
            let close = if u.starts_with(b"<analysis>") {
                "</analysis>"
            } else {
                "</system-reminder>"
            };
            let Some(k) = after_block(l, i, close) else {
                break;
            };
            i = k;
        } else if summary_line(x) {
            installed = false;
            i += 1;
        } else if let Some(rest) = u.strip_prefix(b"<summary>") {
            installed = false;
            let rest = same_kind(x, rest);
            if !blank(&rest) {
                l[i] = rest;
                break;
            }
            i += 1;
        } else {
            break;
        }
    }
    i.min(l.len())
}

fn cut_blank_end(b: &mut Vec<PStr>) {
    while b.last().is_some_and(blank) {
        b.pop();
    }
}

/// Listed installed-message trailers cut from the end of the body, never above index `keep`.
fn cut_trailers(b: &mut Vec<PStr>, keep: usize, trailers: &[Rx]) {
    let mut end = b.len();
    while !trailers.is_empty() && end > keep {
        end -= 1;
        if blank(&b[end]) {
            continue;
        }
        if !trailers.iter().any(|t| matches(t, &b[end])) {
            break;
        }
        b.truncate(end);
    }
}

/// `s/\r\n?/\n/g`
fn unix_lines(t: &mut PStr) {
    if !t.b.contains(&b'\r') {
        return;
    }
    let mut b = Vec::with_capacity(t.b.len());
    for (i, &c) in t.b.iter().enumerate() {
        match c {
            b'\r' => b.push(b'\n'),
            b'\n' if i > 0 && t.b[i - 1] == b'\r' => {}
            c => b.push(c),
        }
    }
    t.b = b;
}

/// detect::normalize.
pub fn normalize(g: &Grammar, text: &PStr) -> Result<Body, String> {
    const CLOSE: &str = "</summary>";
    let trailers = g.trailers.as_ref().map_err(Clone::clone)?;
    let mut t = as_chars(text);
    unix_lines(&mut t);
    let mut l = lines_of(&t);
    let start = head_end(&mut l);
    let mut b = l.split_off(start);
    let (mut moved, mut left) = (None, false);
    let close = (0..b.len()).find_map(|j| find(&b[j].b, CLOSE).map(|at| (j, at)));
    if let Some((j, at)) = close {
        let rest = b.split_off(j);
        let before = part(&rest[0], 0, at);
        let tail = part(&rest[0], at + CLOSE.len(), rest[0].b.len());
        let after = std::iter::once(tail).chain(rest.into_iter().skip(1));
        let after: Vec<PStr> = after.skip_while(blank).collect();
        if !blank(&before) {
            b.push(before);
        }
        if let Some(first) = after.first() {
            if g.ends_body(first)? {
                cut_blank_end(&mut b);
                let at = b.len();
                moved = Some(at);
                b.extend(after);
                cut_trailers(&mut b, at + 1, trailers);
            } else {
                left = true;
            }
        }
    } else {
        cut_trailers(&mut b, 0, trailers);
    }
    cut_blank_end(&mut b);
    let mut normalized = joined(&b);
    if !b.is_empty() {
        normalized.b.push(b'\n');
    }
    Ok(Body {
        lines: b,
        normalized,
        moved,
        left,
    })
}

/// `_chars`
fn as_chars(t: &PStr) -> PStr {
    if t.utf8 { t.clone() } else { util::text(&t.b) }
}

/// detect::scan's answer, also what a stub stands for (`copies_save::stub_scan`). The numbers are
/// values, as a stub's go into the rows the way its file has them; null: none.
#[derive(Clone, Debug)]
pub struct Scan {
    /// A stub: no lines and no text.
    pub stub: bool,
    /// Claude Code's own form.
    pub native: bool,
    /// A stub's: the summary was blank.
    pub empty: bool,
    pub lines: Vec<PStr>,
    pub normalized: PStr,
    /// The normalized body's sha256.
    pub sha256: String,
    pub chars: usize,
    pub marker_line: Val,
    pub nonce: Option<String>,
    pub scope: Option<String>,
    pub scope_missing: bool,
    pub sentinel_from_end: Val,
    pub sentinel_nonce: Option<String>,
    /// `inside` or `after-close`.
    pub sentinel_place: Option<String>,
    pub has_main_heading: bool,
    pub unclosed: bool,
    /// A stub's own words, measured where the text was.
    pub shape: Option<String>,
    pub check_tokens: Option<Val>,
    pub verdict: Option<String>,
}

impl Scan {
    /// A scan of this body with nothing found in it.
    pub fn of_body(lines: Vec<PStr>, normalized: PStr) -> Scan {
        Scan {
            stub: false,
            native: false,
            empty: false,
            sha256: crate::sha::hex256(&normalized.b),
            chars: util::length(&normalized),
            lines,
            normalized,
            marker_line: Val::Null,
            nonce: None,
            scope: None,
            scope_missing: false,
            sentinel_from_end: Val::Null,
            sentinel_nonce: None,
            sentinel_place: None,
            has_main_heading: false,
            unclosed: false,
            shape: None,
            check_tokens: None,
            verdict: None,
        }
    }
}

/// The marker of the body's first lines: its 1-based line, nonce and scope (None: it has no valid
/// s= field). A whole marker anywhere in the window comes first.
type Marker = (usize, String, Option<String>);

fn marker(g: &Grammar, b: &[PStr], scopeless: bool) -> Result<Option<Marker>, String> {
    let window: Vec<PStr> = b.iter().take(5).map(util::trim_end).collect();
    let whole = g.marker_re()?;
    for (j, x) in window.iter().enumerate() {
        if let Some(m) = captures(whole, &Hay::new(x), 0) {
            let nonce = word(x, &m, 1).unwrap_or_default();
            return Ok(Some((j + 1, nonce, word(x, &m, 2))));
        }
    }
    let Some(bare) = g.scopeless.as_ref().filter(|_| scopeless) else {
        return Ok(None);
    };
    let bare = bare.as_ref().map_err(Clone::clone)?;
    let hit = |(j, x)| Some((j + 1, first_group(bare, x, 1)?, None));
    Ok(window.iter().enumerate().find_map(hit))
}

/// detect::scan. `scopeless`: a marker without a valid s= field counts too.
pub fn scan(g: &Grammar, text: &PStr, scopeless: bool) -> Result<Scan, String> {
    let body = normalize(g, text)?;
    let b = body.lines;
    let mut r = Scan::of_body(Vec::new(), body.normalized);
    let sentinel = g.sentinel_re()?;
    let mut at = None;
    if let Some((line, nonce, scope)) = marker(g, &b, scopeless)? {
        at = closing_line(g, &b, &nonce, line)?;
        r.marker_line = number(line);
        r.scope_missing = scope.is_none();
        (r.nonce, r.scope) = (Some(nonce), scope);
    }
    let mut k = 0;
    for (j, x) in b.iter().enumerate().rev() {
        if at.is_none() && k >= 3 {
            break;
        }
        if blank(x) {
            continue;
        }
        k += 1;
        let n = match at {
            Some(at) if at == j => r.nonce.clone(),
            Some(_) => None,
            None => {
                first_group(sentinel, &util::trim_end(x), 1).filter(|n| r.nonce.as_ref() != Some(n))
            }
        };
        if n.is_some() {
            r.sentinel_from_end = number(k);
            r.sentinel_nonce = n;
            let after = body.moved == Some(j);
            r.sentinel_place = Some(if after { "after-close" } else { "inside" }.into());
            break;
        }
    }
    r.unclosed = unclosed(g, &b, r.scope.as_deref())?;
    let first = g.main.first();
    r.has_main_heading = first.is_some_and(|h| b.iter().any(|l| starts_with(l, h)));
    r.lines = b;
    Ok(r)
}

/// Where the lines of a text start (`^` with `/m`).
fn line_starts(b: &[u8]) -> impl Iterator<Item = usize> + '_ {
    let after = b.iter().enumerate().filter(|(_, c)| **c == b'\n');
    std::iter::once(0).chain(after.map(|(i, _)| i + 1))
}

/// The first line that starts with one of these tags after blanks and tabs: its start, the tag.
fn tag_line<'t>(b: &[u8], tags: &[&'t str]) -> Option<(usize, &'t str)> {
    line_starts(b).find_map(|at| {
        let l = &b[at..];
        let n = l.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
        let tag = tags.iter().find(|t| l[n..].starts_with(t.as_bytes()))?;
        Some((at, *tag))
    })
}

/// How many bytes `^\s*` takes; no more of the text is looked at.
fn leading_space(b: &[u8], utf8: bool) -> usize {
    let mut n = 0;
    while let Some(&c) = b.get(n) {
        let len = match c {
            0..0x80 => 1,
            _ if !utf8 => 1,
            _ => 1 + b[n + 1..].iter().take_while(|c| **c & 0xC0 == 0x80).count(),
        };
        let one = PStr {
            b: b[n..n + len].to_vec(),
            utf8,
        };
        if !one
            .code_points()
            .first()
            .is_some_and(|c| util::space(*c, utf8))
        {
            break;
        }
        n += len;
    }
    n
}

/// The text without what comes before the summary's own `<summary>` tag, which can quote every
/// message.
fn from_summary_tag(t: &PStr) -> Vec<u8> {
    const END: &str = "</analysis>";
    let Some((at, tag)) = tag_line(&t.b, &["<analysis>", "<summary>"]) else {
        return t.b.clone();
    };
    let (before, rest) = t.b.split_at(at);
    if line_starts(before).any(|i| before[i..].starts_with(INSTALLED)) {
        return t.b.clone();
    }
    if tag == "<summary>" {
        return rest.to_vec();
    }
    // the scratch text's own end is the one the summary follows: it may quote a tag
    let mut from = 0;
    while let Some(i) = find(&rest[from..], END) {
        from += i + END.len();
        let at = from + leading_space(&rest[from..], t.utf8);
        if rest[at..].starts_with(b"<summary>") {
            return rest[at..].to_vec();
        }
    }
    if let Some((i, _)) = tag_line(rest, &["<summary>"]) {
        return rest[i..].to_vec();
    }
    match find(rest, END) {
        Some(i) => [before, &rest[i + END.len()..]].concat(),
        None => t.b.clone(),
    }
}

/// detect::scan_native: the scan of a summary in Claude Code's own form: its body and size alone.
pub fn scan_native(g: &Grammar, text: &PStr) -> Result<Scan, String> {
    let t = as_chars(text);
    let body = normalize(g, &same_kind(&t, &from_summary_tag(&t)))?;
    let mut s = Scan::of_body(body.lines, body.normalized);
    s.native = true;
    Ok(s)
}

/// `$FENCE`: a line that opens or closes a code fence.
fn fence(l: &PStr) -> bool {
    let n = l.b.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
    l.b[n..].starts_with(b"```") || l.b[n..].starts_with(b"~~~")
}

/// detect::closing_line: the index of the summary's own closing line.
fn closing_line(
    g: &Grammar,
    b: &[PStr],
    nonce: &str,
    marker_line: usize,
) -> Result<Option<usize>, String> {
    let mut after = false;
    for j in (marker_line..b.len()).rev() {
        let x = &b[j];
        if g.is_heading(x) {
            return Ok(None);
        }
        after |= fence(x);
        if g.closing_nonce(x)?.as_deref() != Some(nonce) {
            continue;
        }
        let n = b[marker_line..j].iter().filter(|l| fence(l)).count();
        if !after || n.is_multiple_of(2) || !quoted_in_fence(g, b, marker_line, j)? {
            return Ok(Some(j));
        }
    }
    Ok(None)
}

/// `_quoted_in_fence`: the closing line at `at`, in a code fence that closes after it, is a quote.
fn quoted_in_fence(g: &Grammar, b: &[PStr], marker_line: usize, at: usize) -> Result<bool, String> {
    let mut after = b[at + 1..].iter().filter(|l| !blank(l)).peekable();
    after.next_if(|l| fence(l));
    if let Some(l) = after.next()
        && !engine_line(g, l)?
    {
        return Ok(true);
    }
    let (mut seen, mut fenced, mut own) = (false, false, Vec::new());
    for x in &b[marker_line..at] {
        seen |= g.is_heading(x);
        if !seen {
            continue;
        }
        if fence(x) {
            fenced = !fenced;
        } else if !(fenced && g.is_heading(x)) {
            own.push(x.clone());
        }
    }
    let whole = sections_complete(g, &own, false)? || sections_complete(g, &own, true)?;
    Ok(!whole)
}

/// A line Claude Code adds after a summary: a note's tag line or a listed trailer.
fn engine_line(g: &Grammar, l: &PStr) -> Result<bool, String> {
    if note_tag(l) {
        return Ok(true);
    }
    let listed = g.engine.as_ref().map_err(Clone::clone)?;
    Ok(listed.iter().any(|t| matches(t, l)))
}

/// detect::unclosed: a summary complete but for its closing line.
pub fn unclosed(g: &Grammar, b: &[PStr], scope: Option<&str>) -> Result<bool, String> {
    for l in b {
        if g.closing_nonce(l)?.is_some() {
            return Ok(false);
        }
    }
    sections_complete(g, b, scope == Some("sub"))
}

pat! {
    AFTER_COLON = re("", r":\s*\S");
    CHECKED = re("", r"checked \d\d:\d\d");
    NUMBERED = re("", r"^\s*1\.\s+Primary Request");
    ACUITY = re("", r"(?:^|· )Acuity: (stable|watch|unstable)\b");
}

/// `_sections_complete`: every required section there, in order, with text of its own under the
/// last.
fn sections_complete(g: &Grammar, b: &[PStr], sub: bool) -> Result<bool, String> {
    let heads = &g.required[usize::from(sub)];
    let Some(last) = heads.last() else {
        return Ok(false);
    };
    let mut j = 0;
    for h in heads {
        match b[j..].iter().position(|l| starts_with(l, h)) {
            Some(n) => j += n + 1,
            None => return Ok(false),
        }
    }
    let line = &b[j - 1];
    let head = util::head(line, util::length(last)).b.len();
    if AFTER_COLON.is(&part(line, head, line.b.len())) {
        return Ok(true);
    }
    match b[j..].iter().find(|l| !blank(l)) {
        Some(first) => Ok(!engine_line(g, first)?),
        None => Ok(false),
    }
}

/// detect::acuity: the Acuity word of a shaped summary, or `-`.
pub fn acuity(g: &Grammar, s: &Scan) -> Result<String, String> {
    if s.native {
        return Ok("-".into());
    }
    let hit = match &g.acuity {
        Some(re) => {
            let re = re.as_ref().map_err(Clone::clone)?;
            s.lines.iter().find_map(|l| first_group(re, l, 1))
        }
        None => s.lines.iter().find_map(|l| word(l, &ACUITY.find(l)?, 1)),
    };
    Ok(hit.unwrap_or_else(|| "-".into()))
}

/// detect::verdict's context.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub precomputed: bool,
    /// `main`, `sub` or `unknown` (when not given).
    pub scope: Option<String>,
    /// The nonce this compaction asked for.
    pub dispatch_nonce: Option<String>,
    /// Some(false): our marker without any dispatch record.
    pub marker_has_record: Option<bool>,
    /// The marker's nonce belongs to an earlier dispatch.
    pub marker_earlier: bool,
}

/// detect::verdict: the first match of the verdict table.
pub fn verdict(g: &Grammar, s: &mut Scan, c: &Facts) -> Result<String, String> {
    if let (true, Some(v)) = (s.stub, &s.verdict) {
        // the mod judged the text itself
        return Ok(v.clone());
    }
    let ok = |v: &str| Ok(v.to_string());
    if s.native {
        let some = if s.stub {
            !s.empty
        } else {
            util::has_nonspace(&s.normalized)
        };
        return ok(if some { "native" } else { "unshaped" });
    }
    if c.precomputed {
        return ok("stale");
    }
    if let Some(n) = &s.nonce {
        let other = c.dispatch_nonce.as_ref().is_some_and(|d| d != n);
        if c.marker_has_record == Some(false) || c.marker_earlier || other {
            return ok("stale");
        }
    }
    let m = s.nonce.is_some();
    let scope = c.scope.as_deref().unwrap_or("unknown");
    // A marker without its s= field has no scope of its own to leak; the heading still can.
    let own = s.scope.as_deref().unwrap_or("");
    if (scope == "sub" && ((m && own == "main") || s.has_main_heading))
        || (scope == "main" && m && own == "sub")
    {
        return ok("scope-leak");
    }
    if !m {
        return ok("unshaped");
    }
    if s.sentinel_nonce != s.nonce {
        let unclosed = if s.scope_missing {
            unclosed(g, &s.lines, Some(s.scope.as_deref().unwrap_or(scope)))?
        } else {
            s.unclosed
        };
        return ok(if unclosed { "ok-unclosed" } else { "truncated" });
    }
    if let Val::Str(p) = &s.sentinel_from_end {
        // compared as a number, Perl writes it as one from here on
        s.sentinel_from_end = Val::NumStr(p.clone());
    }
    let end = util::scalar(&s.sentinel_from_end).map(|n| String::from_utf8_lossy(&n.b).parse());
    let last = !matches!(end, Some(Ok(2u64..)));
    ok(if last { "ok" } else { "ok-trailer" })
}

/// detect::verdict_line.
pub fn verdict_line(s: &Scan, verdict: &str) -> PStr {
    let or = |v: &Val| util::scalar(v).unwrap_or_else(|| PStr::ascii("-"));
    util::cat(&[
        &PStr::ascii(&format!("VERDICT {verdict} marker_line=")),
        &or(&s.marker_line),
        &PStr::ascii(" sentinel_from_end="),
        &or(&s.sentinel_from_end),
    ])
}

/// detect::shape_class: `ours`, `numbered`, `headings` or `prose`.
pub fn shape_class(s: &Scan) -> String {
    if let Some(shape) = &s.shape {
        return shape.clone();
    }
    let heading = |l: &PStr| {
        let n = l.b.iter().take_while(|c| **c == b'#').count();
        (1..=3).contains(&n) && l.b.get(n) == Some(&b' ')
    };
    let shape = if s.nonce.is_some() {
        "ours"
    } else if s.lines.iter().any(|l| NUMBERED.is(l)) {
        "numbered"
    } else if s.lines.iter().any(heading) {
        "headings"
    } else {
        "prose"
    };
    shape.into()
}

/// detect::check_tokens: check lines the summary's writer made up; 0 in Claude Code's own form.
pub fn check_tokens(s: &Scan) -> Val {
    match &s.check_tokens {
        _ if s.native => number(0),
        Some(n) => n.clone(),
        None => number(fabricated_check_tokens(&s.normalized)),
    }
}

/// detect::fabricated_check_tokens.
pub fn fabricated_check_tokens(norm: &PStr) -> usize {
    const VERIFIED: &[u8] = b"[verified ";
    let stamps = norm.b.windows(VERIFIED.len()).filter(|w| *w == VERIFIED);
    CHECKED.all(norm).len() + stamps.count()
}

/// detect::summary: the scan with its verdict; a marker without its s= field takes a proven scope.
pub fn summary(g: &Grammar, text: &PStr, c: &Facts) -> Result<Scan, String> {
    let mut s = scan(g, text, true)?;
    if s.scope_missing
        && let Some(scope @ ("main" | "sub")) = c.scope.as_deref()
    {
        s.scope = Some(scope.to_string());
    }
    s.verdict = Some(verdict(g, &mut s, c)?);
    Ok(s)
}

// ------------------------------------------------------------------ the vectors

use crate::testkit::{self, Tv};

/// What [`instructions`] found: Perl's `{found, has_record, nonce, scope}`.
#[derive(Debug, Default)]
pub struct Instructions {
    marker: Option<(String, String)>,
    has_record: bool,
}

impl Instructions {
    pub fn found(&self) -> bool {
        self.marker.is_some()
    }

    pub fn nonce(&self) -> Option<&str> {
        self.marker.as_ref().map(|m| m.0.as_str())
    }

    pub fn has_record(&self) -> bool {
        self.has_record
    }

    pub fn value(&self) -> Val {
        let on = |b: bool| number(usize::from(b));
        let mut m = vec![
            ("found", on(self.found())),
            ("has_record", on(self.has_record)),
        ];
        if let Some((n, s)) = &self.marker {
            m.extend([("nonce", jsonc::s(n)), ("scope", jsonc::s(s))]);
        }
        jsonc::map(m)
    }
}

/// detect::instructions: the last marker of a compaction's instructions, and whether the session has its
/// dispatch record.
pub fn instructions(rc: &super::rc::RunCtx, text: Option<&PStr>) -> Result<Instructions, String> {
    let spec = rc.spec.as_ref().map_err(Clone::clone)?;
    let re = spec.re("instr_marker_re")?;
    let Some(text) = text.filter(|t| !t.b.is_empty()) else {
        return Ok(Instructions::default());
    };
    let text = if text.utf8 {
        text.clone()
    } else {
        util::text(&text.b)
    };
    let all = super::idrange::all(&re, &Hay::new(&text));
    let Some(g) = all.last() else {
        return Ok(Instructions::default());
    };
    let at = |i: usize| word(&text, g, i).unwrap_or_default();
    let (nonce, scope) = (at(1), at(2));
    let file = rc.watch().zip(rc.sid());
    let file = file.map(|(w, s)| super::dispatch::path(w, s, nonce.as_bytes()));
    Ok(Instructions {
        has_record: file.is_some_and(|f| fs::path(&f).exists()),
        marker: Some((nonce, scope)),
    })
}

/// `__test detect_tsv` (tests/vectors/README.md): `summary` over a text, with the vectors' own
/// trailers.
pub fn detect_tsv(ctx: &testkit::Ctx, input: &Tv) -> Result<Tv, String> {
    let plugin = ctx.root.join("plugin");
    let plugin = Ctx::load(&fs::os_text(plugin.as_os_str()));
    let mut g = Grammar::load(&plugin, &Spec::load(&plugin)?);
    let mut more = Vec::new();
    for t in input.get("trailers").and_then(Tv::as_arr).unwrap_or(&[]) {
        more.push(util::text(&ctx.bytes(t)?));
    }
    g.add_trailers(&more)?;
    let c = input.get("ctx");
    let at = |k: &str| c.and_then(|c| c.get(k));
    let text = |k: &str| at(k).and_then(Tv::as_str).map(String::from);
    let facts = Facts {
        scope: text("scope"),
        dispatch_nonce: text("dispatch_nonce"),
        marker_has_record: at("marker_has_record").and_then(Tv::as_i64).map(|n| n != 0),
        ..Facts::default()
    };
    let raw = ctx.bytes(input.get("text").ok_or("in.text: missing")?)?;
    let s = summary(&g, &PStr::bytes(&raw), &facts)?;
    let str_of = |s: Option<String>| s.map_or(Tv::Null, Tv::Str);
    let num_of =
        |v: &Val| util::scalar(v).map_or(Tv::Null, |n| Tv::num(String::from_utf8_lossy(&n.b)));
    let mut kv = vec![
        ("verdict", str_of(s.verdict)),
        ("marker_line", num_of(&s.marker_line)),
        ("sentinel_from_end", num_of(&s.sentinel_from_end)),
        ("nonce", str_of(s.nonce)),
        ("scope", str_of(s.scope)),
        ("sentinel_place", str_of(s.sentinel_place)),
        ("normalized", Tv::text(&s.normalized.b)),
    ];
    kv.sort_by_key(|(k, _)| *k);
    Ok(Tv::Obj(
        kv.into_iter().map(|(k, v)| (k.into(), v)).collect(),
    ))
}
