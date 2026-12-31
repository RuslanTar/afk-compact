//! assemble: the asset grammar (plugin/helper/lib/assemble.pm), the same text as tools/assemble and
//! hooks/lib/assemble.ts give (tests/vectors/assemble_goldens.jsonl).
//!
//! The words that name the rulings pages (`rulings_main_tokens` with `rulings_pages` on) are not here:
//! such a compaction is Perl's (hook/mod.rs).

use super::ctx::Ctx;
use super::util;
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs::{self, Died};
use crate::testkit::{self, Tv};

/// %FILES: an asset's short name; any other name is a file's stem.
fn file_of(name: &str) -> String {
    match name {
        "main" => "handoff-instructions.txt".into(),
        "sub" => "subagent-instructions.txt".into(),
        "res" => "resume-context.txt".into(),
        "nudge" => "checkpoint-nudge.txt".into(),
        "turn" => "handoff-turn.txt".into(),
        n => format!("{n}.txt"),
    }
}

/// assemble::text: the asset as characters.
pub fn text(ctx: &Ctx, name: &str) -> Result<PStr, Died> {
    let file = file_of(name);
    match fs::read_file(&ctx.asset_path(&file), None) {
        Some(raw) => Ok(util::text(&raw)),
        None => Err(format!("assemble: assets/{file} missing").into()),
    }
}

/// `split /\r\n|\n|\r/`, without the empty fields at the end.
fn lines(b: &[u8]) -> Vec<&[u8]> {
    let (mut out, mut from, mut i) = (Vec::new(), 0, 0);
    while i < b.len() {
        let n = match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => 2,
            b'\r' | b'\n' => 1,
            _ => 0,
        };
        if n > 0 {
            out.push(&b[from..i]);
            from = i + n;
        }
        i += n.max(1);
    }
    out.push(&b[from..]);
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out
}

/// `^\[([a-z-]+)\] `: the tag and the line after it.
fn tag_of(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = line.strip_prefix(b"[")?;
    let n = rest
        .iter()
        .take_while(|c| c.is_ascii_lowercase() || **c == b'-')
        .count();
    (n > 0).then_some(())?;
    Some((&rest[..n], rest[n..].strip_prefix(b"] ")?))
}

/// assemble::grammar: the text before its tokens are filled. A `[tag] ` line stays, without the tag,
/// when the tag is among `tags` and not in `drop`; a line with a token of `drop` goes.
pub fn grammar(text: &PStr, tags: &[&str], drop: &[&str]) -> PStr {
    let tokens: Vec<String> = drop.iter().map(|d| format!("@{d}@")).collect();
    let named = |l: &[&str], t: &[u8]| l.iter().any(|x| x.as_bytes() == t);
    let mut out: Vec<&[u8]> = Vec::new();
    for mut line in lines(&text.b) {
        if let Some((tag, rest)) = tag_of(line) {
            if !named(tags, tag) || named(drop, tag) {
                continue;
            }
            line = rest;
        }
        let dropped = |t: &String| crate::watch::io::find(line, t.as_bytes()).is_some();
        if !tokens.iter().any(dropped) {
            out.push(line);
        }
    }
    let body = PStr {
        b: out.join(&b'\n'),
        utf8: text.utf8,
    };
    util::cat(&[&util::trim(&body), &PStr::ascii("\n")])
}

/// What fills `@name@`; a path's bytes are read as text.
pub type Runtime<'a> = [(&'a str, PStr)];

/// assemble::fill: a token with no value stays as it is.
pub fn fill(text: &PStr, runtime: &Runtime) -> PStr {
    let b = &text.b;
    let part = |from: usize, to: usize| PStr {
        b: b[from..to].to_vec(),
        utf8: text.utf8,
    };
    let (mut out, mut from, mut i) = (Vec::new(), 0, 0);
    while i < b.len() {
        let name = b[i + 1..]
            .iter()
            .take_while(|c| c.is_ascii_lowercase() || **c == b'_')
            .count();
        let end = i + 1 + name;
        if b[i] != b'@' || name == 0 || b.get(end) != Some(&b'@') {
            i += 1;
            continue;
        }
        let value = runtime.iter().find(|(k, _)| k.as_bytes() == &b[i + 1..end]);
        if let Some((_, v)) = value {
            out.push(part(from, i));
            out.push(crate::rx::text(v));
            from = end + 1;
        }
        i = end + 1;
    }
    out.push(part(from, b.len()));
    util::cat(&out.iter().collect::<Vec<_>>())
}

/// assemble::asset: the asset with these tags, its tokens filled.
pub fn asset(
    ctx: &Ctx,
    name: &str,
    tags: &[&str],
    runtime: &Runtime,
    drop: &[&str],
) -> Result<PStr, Died> {
    Ok(fill(&grammar(&text(ctx, name)?, tags, drop), runtime))
}

/// assemble::classic_fallback: the main text, then the subagent's with `[fallback]`; the words of the
/// setting `rulings_pages` off (module text).
pub fn classic_fallback(
    ctx: &Ctx,
    nonce: &str,
    auto: bool,
    previous_copy: Option<PStr>,
    queue: bool,
) -> Result<PStr, Died> {
    let mut tags = Vec::new();
    let on = [
        ("auto", auto),
        ("chain", previous_copy.is_some()),
        ("queue", queue),
    ];
    tags.extend(on.iter().filter(|t| t.1).map(|t| t.0));
    let nonce = PStr::ascii(nonce);
    let mut runtime = vec![
        ("nonce", nonce.clone()),
        ("u_rows", PStr::ascii("U-")),
        ("u_rule", PStr::ascii("")),
    ];
    runtime.extend(previous_copy.map(|p| ("previous_copy", p)));
    let main = asset(ctx, "main", &tags, &runtime, &["measured"])?;
    let sub = asset(ctx, "sub", &["fallback"], &[("nonce", nonce)], &[])?;
    Ok(util::cat(&[&main, &sub]))
}

/// `__test assemble_goldens`: `{asset, tags, runtime}` in, `{text}` out.
pub fn goldens(t: &testkit::Ctx, input: &Tv) -> Result<Tv, String> {
    let ctx = Ctx::load(&fs::os_text(t.root.join("plugin").as_os_str()));
    let name = input.get("asset").and_then(Tv::as_str).ok_or("asset")?;
    let tags = input.get("tags").and_then(Tv::as_arr).ok_or("tags")?;
    let tags: Vec<&str> = tags.iter().filter_map(Tv::as_str).collect();
    let raw = t.bytes(input.get("runtime").ok_or("runtime")?)?;
    let Ok(Val::Map(runtime)) = jsonc::decode(&raw) else {
        return Err("runtime: not an object".into());
    };
    let names: Vec<String> = runtime
        .iter()
        .map(|(k, _)| String::from_utf8_lossy(&k.b).into_owned())
        .collect();
    let fill: Vec<(&str, PStr)> = names
        .iter()
        .zip(&runtime)
        .filter_map(|(k, (_, v))| Some((k.as_str(), util::scalar(v)?)))
        .collect();
    let out = asset(&ctx, name, &tags, &fill, &[]).map_err(|e| e.to_string())?;
    Ok(Tv::Obj(vec![("text".into(), Tv::text(&out.b))]))
}
