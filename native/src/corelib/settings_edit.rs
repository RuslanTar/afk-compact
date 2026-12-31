//! settings_edit: the text edits of the settings writer (plugin/helper/lib/settings_write.pm, the member
//! scanner and `edit`): one member of the plugin's options set or removed in the text of the user's own
//! settings.json, every other byte left as it is. The text is valid JSON here (jsonc::decode took it
//! first); positions are byte offsets. Nothing here touches a file.

use super::util;
use crate::jsonc::{self, PStr, Val};

/// Why the text cannot be edited.
#[derive(Clone, Debug, PartialEq)]
pub enum Refusal {
    NotJson,
    /// A member on the path that is no object.
    Unparseable,
    /// A member named twice on the path or in the options object.
    Twice(PStr),
    /// The scanner and the decoder do not agree (Perl's `scan: ...` die text).
    Scan(String),
}

/// One change of a member of the plugin's options.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit<'a> {
    Set { key: &'a str, json: &'a [u8] },
    Remove { key: &'a str },
}

/// A member of an object: its key, and where the key and the value start and end.
struct Member {
    key: PStr,
    kstart: usize,
    kend: usize,
    vstart: usize,
    vend: usize,
}

/// Where each object of the path starts (its `{`); None: the member is missing.
struct Path {
    root: usize,
    configs: Option<usize>,
    entry: Option<usize>,
    options: Option<usize>,
}

fn at(t: &[u8], p: usize) -> u8 {
    t.get(p).copied().unwrap_or(0)
}

/// _ws: the offset after the white space at `p`.
fn ws(t: &[u8], mut p: usize) -> usize {
    while matches!(at(t, p), b' ' | b'\t' | b'\r' | b'\n') {
        p += 1;
    }
    p
}

fn scan(what: &str, p: usize) -> Refusal {
    Refusal::Scan(format!("scan: {what} at {p}"))
}

/// _skip: the offset just after the value that starts at `p`, after white space.
fn skip(t: &[u8], p: usize) -> Result<usize, Refusal> {
    let mut p = ws(t, p);
    let close = match at(t, p) {
        b'"' => {
            let start = p;
            p += 1;
            loop {
                match t.get(p) {
                    Some(b'"') => return Ok(p + 1),
                    Some(b'\\') if p + 1 < t.len() => p += 2,
                    Some(b'\\') | None => return Err(scan("string", start)),
                    Some(_) => p += 1,
                }
            }
        }
        b'{' => b'}',
        b'[' => b']',
        _ => {
            let end = |c: &u8| matches!(c, b',' | b']' | b'}' | b' ' | 0x09..=0x0d);
            let n = t[p.min(t.len())..].iter().take_while(|c| !end(c)).count();
            return if n > 0 {
                Ok(p + n)
            } else {
                Err(scan("value", p))
            };
        }
    };
    let object = close == b'}';
    p = ws(t, p + 1);
    if at(t, p) == close {
        return Ok(p + 1);
    }
    loop {
        if object {
            // the key, then ':'
            p = ws(t, skip(t, p)?) + 1;
        }
        p = ws(t, skip(t, p)?);
        match at(t, p) {
            c if c == close => return Ok(p + 1),
            b',' => p = ws(t, p + 1),
            _ => return Err(scan("expected ,", p)),
        }
    }
}

/// _members: the members of the object whose `{` is at `open`, and the offset of its `}`.
fn members(t: &[u8], open: usize) -> Result<(Vec<Member>, usize), Refusal> {
    let mut out = Vec::new();
    let mut p = ws(t, open + 1);
    if at(t, p) == b'}' {
        return Ok((out, p));
    }
    loop {
        let kstart = p;
        let kend = skip(t, p)?;
        let key = match jsonc::decode_as_perl(&t[ws(t, kstart)..kend]) {
            Ok(Val::Str(k)) => k,
            _ => return Err(scan("key", kstart)),
        };
        let vstart = ws(t, ws(t, kend) + 1);
        let vend = skip(t, vstart)?;
        out.push(Member {
            key,
            kstart,
            kend,
            vstart,
            vend,
        });
        p = ws(t, vend);
        match at(t, p) {
            b'}' => return Ok((out, p)),
            b',' => p = ws(t, p + 1),
            _ => return Err(scan("expected ,", p)),
        }
    }
}

/// _find: the objects on the path to the plugin's options.
fn find(t: &[u8], ckey: &PStr) -> Result<Path, Refusal> {
    let mut path = Path {
        root: ws(t, 0),
        configs: None,
        entry: None,
        options: None,
    };
    if at(t, path.root) != b'{' {
        return Err(Refusal::NotJson);
    }
    let names = [
        PStr::ascii("pluginConfigs"),
        ckey.clone(),
        PStr::ascii("options"),
    ];
    let mut open = path.root;
    for (i, name) in names.iter().enumerate() {
        let (all, _) = members(t, open)?;
        let mut hit = all.iter().filter(|m| util::eq(&m.key, name));
        let Some(m) = hit.next() else {
            return Ok(path);
        };
        if hit.next().is_some() {
            return Err(Refusal::Twice(name.clone()));
        }
        open = m.vstart;
        if at(t, open) != b'{' {
            return Err(Refusal::Unparseable);
        }
        let slot = [&mut path.configs, &mut path.entry, &mut path.options];
        *slot.into_iter().nth(i).expect("three steps") = Some(open);
    }
    let (all, _) = members(t, open)?;
    for (i, m) in all.iter().enumerate() {
        if all[..i].iter().any(|o| util::eq(&o.key, &m.key)) {
            return Err(Refusal::Twice(m.key.clone()));
        }
    }
    Ok(path)
}

/// Whether the text can be edited at all (`_find` in `plan`).
pub fn check(t: &[u8], ckey: &PStr) -> Result<(), Refusal> {
    find(t, ckey).map(|_| ())
}

// ------------------------------------------------------------------ text edits

fn blanks(b: &[u8]) -> &[u8] {
    let n = b.iter().take_while(|c| matches!(c, b' ' | b'\t')).count();
    &b[..n]
}

/// _line_indent: the white space at the start of the line that holds `p`.
fn line_indent(t: &[u8], p: usize) -> &[u8] {
    let upto = &t[..=p.min(t.len() - 1)];
    let start = upto.iter().rposition(|c| *c == b'\n').map_or(0, |i| i + 1);
    blanks(t.get(start..p).unwrap_or(b""))
}

/// _nl: the file's line break: the first one in it, else \n.
fn line_break(t: &[u8]) -> &'static [u8] {
    match t.iter().position(|c| *c == b'\n') {
        Some(i) if i > 0 && t[i - 1] == b'\r' => b"\r\n",
        _ => b"\n",
    }
}

/// _unit: the file's indent step: the white space before its first member, else two spaces.
fn unit(t: &[u8]) -> &[u8] {
    let root = ws(t, 0);
    let gap = &t[root + 1..ws(t, root + 1)];
    let own = gap.iter().rposition(|c| *c == b'\n').map(|i| &gap[i + 1..]);
    match own {
        Some(b) if !b.is_empty() && blanks(b).len() == b.len() => b,
        _ => b"  ",
    }
}

fn key_json(k: &PStr) -> Vec<u8> {
    jsonc::encode_bytes(&Val::Str(k.clone()))
}

/// How the text around an insert is laid out.
struct Style<'a> {
    unit: &'a [u8],
    nl: &'a [u8],
}

/// _nest: `{n1: {n2: ... leaf}}`, as many levels as names; over lines at that indent, on one line for
/// None.
fn nest(names: &[PStr], leaf: &[u8], indent: Option<&[u8]>, s: &Style) -> Vec<u8> {
    let Some((first, rest)) = names.split_first() else {
        return leaf.to_vec();
    };
    let inner_indent = indent.map(|i| [i, s.unit].concat());
    let inner = nest(rest, leaf, inner_indent.as_deref(), s);
    let key = key_json(first);
    match (indent, &inner_indent) {
        (Some(own), Some(within)) => {
            [b"{", s.nl, within, &key, b": ", &inner, s.nl, own, b"}"].concat()
        }
        _ => [b"{", &key[..], b": ", &inner, b"}"].concat(),
    }
}

/// _insert: a member names[0] whose value nests the rest down to the leaf, after the object's last
/// member with that member's separator and spacing, or as the only member of an empty object.
fn insert(t: &mut Vec<u8>, open: usize, names: &[PStr], leaf: &[u8]) -> Result<(), Refusal> {
    let (first, rest) = names.split_first().expect("a name");
    let (unit, nl) = (unit(t).to_vec(), line_break(t));
    let style = Style { unit: &unit, nl };
    let key = key_json(first);
    let (all, close) = members(t, open)?;
    let Some(last) = all.last() else {
        let own = line_indent(t, open).to_vec();
        let within = [&own[..], &unit].concat();
        let value = nest(rest, leaf, Some(&within), &style);
        let new = [nl, &within, &key, b": ", &value, nl, &own].concat();
        t.splice(open + 1..close, new);
        return Ok(());
    };
    // after the `,` (or the `{`)
    let before = all.len().checked_sub(2).map_or(open, |i| all[i].vend) + 1;
    let gap = t.get(before..last.kstart).unwrap_or(b"");
    let indent = gap
        .contains(&b'\n')
        .then(|| line_indent(t, last.kstart).to_vec());
    let sep = t[last.kend..last.vstart].to_vec();
    let value = nest(rest, leaf, indent.as_deref(), &style);
    let lead = match &indent {
        Some(i) => [b",", nl, i].concat(),
        None => b", ".to_vec(),
    };
    let new = [&lead[..], &key, &sep, &value].concat();
    t.splice(last.vend..last.vend, new);
    Ok(())
}

fn remove(t: &mut Vec<u8>, open: usize, key: &str) -> Result<(), Refusal> {
    let (all, close) = members(t, open)?;
    let Some(i) = all.iter().position(|m| util::is(&m.key, key)) else {
        return Ok(());
    };
    let gone = if all.len() == 1 {
        open + 1..close
    } else if i + 1 < all.len() {
        all[i].kstart..all[i + 1].kstart
    } else {
        all[i - 1].vend..all[i].vend
    };
    t.drain(gone);
    Ok(())
}

/// edit: the changes done in order, each on the text the one before left.
pub fn edit(text: &[u8], ckey: &PStr, changes: &[Edit]) -> Result<Vec<u8>, Refusal> {
    let mut t = text.to_vec();
    for c in changes {
        let path = find(&t, ckey)?;
        let (key, json) = match c {
            Edit::Remove { key } => {
                if let Some(open) = path.options {
                    remove(&mut t, open, key)?;
                }
                continue;
            }
            Edit::Set { key, json } => (*key, *json),
        };
        if let Some(open) = path.options {
            let (all, _) = members(&t, open)?;
            if let Some(m) = all.iter().find(|m| util::is(&m.key, key)) {
                t.splice(m.vstart..m.vend, json.iter().copied());
                continue;
            }
        }
        let names = [
            PStr::ascii("pluginConfigs"),
            ckey.clone(),
            PStr::ascii("options"),
            PStr::ascii(key),
        ];
        let (open, from) = match (path.options, path.entry, path.configs) {
            (Some(o), _, _) => (o, 3),
            (_, Some(o), _) => (o, 2),
            (_, _, Some(o)) => (o, 1),
            _ => (path.root, 0),
        };
        insert(&mut t, open, &names[from..], json)?;
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(text: &str, key: &str, json: &str) -> String {
        let c = [Edit::Set {
            key,
            json: json.as_bytes(),
        }];
        let new = edit(text.as_bytes(), &PStr::ascii("p@m"), &c).unwrap();
        String::from_utf8(new).unwrap()
    }

    #[test]
    fn a_member_keeps_the_file_as_it_is() {
        let own =
            "{\r\n\t\"a\": 1,\r\n\t\"pluginConfigs\": {\"p@m\": {\"options\": {\"x\":2 }}}\r\n}";
        assert_eq!(
            set(own, "y", "3"),
            own.replace("\"x\":2 ", "\"x\":2, \"y\":3 ")
        );
        assert_eq!(set(own, "x", "3"), own.replace(":2", ":3"));
        assert_eq!(
            set("{}", "x", "3"),
            "{\n  \"pluginConfigs\": {\n    \"p@m\": {\n      \"options\": {\n        \"x\": 3\n      \
             }\n    }\n  }\n}"
        );
    }

    #[test]
    fn a_name_that_comes_twice_is_refused() {
        let twice = |t: &str| check(t.as_bytes(), &PStr::ascii("p@m"));
        let r = twice("{\"pluginConfigs\":{},\"plugin\\u0043onfigs\":{}}");
        assert_eq!(r, Err(Refusal::Twice(PStr::ascii("pluginConfigs"))));
        let r = twice("{\"pluginConfigs\":{\"p@m\":{\"options\":{\"a\":1,\"a\":2}}}}");
        assert_eq!(r, Err(Refusal::Twice(PStr::ascii("a"))));
        let r = twice("{\"pluginConfigs\":{\"p@m\":[]}}");
        assert_eq!(r, Err(Refusal::Unparseable));
        assert_eq!(twice("{\"x\":[{\"a\":1},{\"a\":1}]}"), Ok(()));
    }
}
