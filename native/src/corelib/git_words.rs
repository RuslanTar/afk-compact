//! git_words: command lines read as words, for approvals (plugin/helper/lib/git.pm `words`, `plain_push`,
//! `risky`). Nothing here runs git.
//!
//! Not here: `plain_pushes` (the watcher's).

use super::util;
use crate::jsonc::push_utf8;
use crate::skills::perl::{S, cat, join, s};

/// git::words: the commands of a shell line, split at `&&`, `||`, `;`, `|`, `&` and a line break, each as
/// its words without quotes, backslashes and redirects. `shell`: a real command, where an apostrophe
/// between letters is a quote.
pub fn words(text: &S, shell: bool) -> Vec<Vec<S>> {
    let t = text.code_points();
    let chars = text.0.utf8;
    let mut r = Reader {
        chars,
        ..Reader::default()
    };
    let is = |i: usize, c: char| t.get(i) == Some(&u64::from(c));
    let letter = |i: Option<&u64>| i.is_some_and(|&c| c < 128 && (c as u8).is_ascii_alphabetic());
    let mut i = 0;
    while i < t.len() {
        if is(i, '\\') && i + 1 < t.len() {
            // a backslash before a line break joins the lines
            if !is(i + 1, '\n') {
                r.add(&t[i + 1..i + 2]);
            }
            i += 2;
            continue;
        }
        if !shell && is(i, '\'') && i > 0 && letter(t.get(i - 1)) && letter(t.get(i + 1)) {
            r.add(&t[i..=i]);
            i += 1;
            continue;
        }
        if is(i, '\'')
            && let Some(n) = t[i + 1..].iter().position(|&c| c == u64::from('\''))
        {
            r.add(&t[i + 1..i + 1 + n]);
            i += n + 2;
            continue;
        }
        if is(i, '"')
            && let Some((x, end)) = quoted(&t, i)
        {
            r.add(&x);
            i = end;
            continue;
        }
        if r.cur.is_none()
            && let Some(end) = redirect(&t, i, chars)
        {
            i = end;
            continue;
        }
        match u8::try_from(t[i]).unwrap_or(b'x') {
            b' ' | b'\t' | b'\r' => {
                r.word();
                i += 1;
            }
            c @ (b';' | b'|' | b'&' | b'\n') => {
                let double = matches!(c, b'&' | b'|') && t.get(i + 1) == Some(&t[i]);
                r.end();
                i += 1 + usize::from(double);
            }
            _ => {
                r.add(&t[i..=i]);
                i += 1;
            }
        }
    }
    r.end();
    r.out
}

#[derive(Default)]
struct Reader {
    chars: bool,
    cur: Option<S>,
    words: Vec<S>,
    out: Vec<Vec<S>>,
}

impl Reader {
    fn add(&mut self, x: &[u64]) {
        let cur = self.cur.get_or_insert_with(S::default);
        cur.0.utf8 = self.chars;
        for &cp in x {
            if self.chars {
                push_utf8(&mut cur.0.b, cp);
            } else {
                cur.0.b.push(cp as u8);
            }
        }
    }

    fn word(&mut self) {
        self.words.extend(self.cur.take());
    }

    fn end(&mut self) {
        self.word();
        if !self.words.is_empty() {
            self.out.push(std::mem::take(&mut self.words));
        }
    }
}

/// The text of a double-quoted part that begins at `i`, and where it ends; None when it is never closed.
fn quoted(t: &[u64], i: usize) -> Option<(Vec<u64>, usize)> {
    let mut x = Vec::new();
    let mut k = i + 1;
    loop {
        match t.get(k)? {
            0x22 => return Some((x, k + 1)),
            0x5c => {
                let c = *t.get(k + 1)?;
                if ![0x22, 0x5c, 0x24, 0x60].contains(&c) {
                    x.push(0x5c);
                }
                x.push(c);
                k += 2;
            }
            &c => {
                x.push(c);
                k += 1;
            }
        }
    }
}

/// `(?:[0-9]*[<>]&[0-9-]|(?:[0-9]+|&)?[<>]+[ \t]*[^\s;&|<>]+)` at `i`: where it ends.
fn redirect(t: &[u64], i: usize, chars: bool) -> Option<usize> {
    let is = |k: usize, set: &str| {
        t.get(k)
            .is_some_and(|&c| set.chars().any(|x| u64::from(x) == c))
    };
    let run = |mut k: usize, set: &str| {
        while is(k, set) {
            k += 1;
        }
        k
    };
    const DIGITS: &str = "0123456789";
    let d = run(i, DIGITS);
    if is(d, "<>") && is(d + 1, "&") && is(d + 2, "0123456789-") {
        return Some(d + 3);
    }
    let from = if d > i {
        d
    } else {
        i + usize::from(is(i, "&"))
    };
    let k = run(from, "<>");
    if k == from {
        return None;
    }
    let k = run(k, " \t");
    let mut end = k;
    while end < t.len() && !util::space(t[end], chars) && !is(end, ";&|<>") {
        end += 1;
    }
    (end > k).then_some(end)
}

/// `%PUSH_PLAIN`: the options of a push that change neither what is pushed nor what the server or the
/// hooks do.
const PUSH_PLAIN: &[&str] = &[
    "-u",
    "--set-upstream",
    "-v",
    "--verbose",
    "-q",
    "--quiet",
    "--progress",
    "--no-progress",
    "--porcelain",
    "-n",
    "--dry-run",
    "--atomic",
];

/// plain_push's answer. `to` is empty when the command names no branch; `from`: the branch of a
/// `<src>:<dst>` that is another one.
#[derive(Debug, Default)]
pub struct Push {
    pub remote: Option<S>,
    pub to: Vec<S>,
    pub from: Vec<S>,
}

/// git::plain_push of one command's words: an ordinary push, or None.
pub fn plain_push(w: &[S]) -> Option<Push> {
    let [git, push, rest @ ..] = w else {
        return None;
    };
    if *git != "git" || *push != "push" {
        return None;
    }
    let mut l = rest.iter().filter(|x| !PUSH_PLAIN.iter().any(|p| *x == p));
    let mut out = Push {
        remote: l.next().cloned(),
        ..Push::default()
    };
    if out
        .remote
        .as_ref()
        .is_some_and(|r| !r.m(r"\A(?:$G_REMOTE|\.)\z", ""))
    {
        return None;
    }
    let l: Vec<&S> = l.collect();
    for x in &l {
        if l.len() == 1 && x.m(r"\A(?:HEAD|\@)\z", "") {
            continue;
        }
        let c = x.cap(r"\A(?:[A-Za-z0-9_@][A-Za-z0-9_./~^@-]*:)?(?:refs/heads/)?([A-Za-z0-9_][A-Za-z0-9_./-]*)\z", "")?;
        let to = c.s(1);
        if x.m(r"refs/(?!heads/)", "") || to == "HEAD" {
            return None;
        }
        if let Some(c) = x.cap(r"\A(?:refs/heads/)?([^:]+):", "") {
            let from = c.s(1);
            if from != to && !from.m(r"\A(?:HEAD|\@|[0-9a-f]{7,40})(?:[~^].*)?\z", "") {
                out.from.push(from);
            }
        }
        out.to.push(to);
    }
    Some(out)
}

/// git::risky: the id of a command in an action line that always asks again, or None.
pub fn risky(text: &S) -> Option<&'static str> {
    for w in words(text, false) {
        let c: Vec<S> = w
            .iter()
            .map(|x| {
                x.with(r#"\A[`"'(\$]+"#, "", "")
                    .with(r#"[`"',.;)]+\z"#, "", "")
            })
            .collect();
        let (mut not, mut shell) = (false, false);
        for i in 0..c.len() {
            if w[i].0.b.starts_with(b"(") {
                not = false;
            }
            if c[i].m("$G_NOT", "") {
                not = true;
            }
            if shell
                && w[i].m(r"\s", "")
                && let Some(r) = risky(&w[i])
            {
                return Some(r);
            }
            if c[i].m(r"\A(?:\S*/)?(?:sh|bash|zsh|dash|ksh|ssh|eval|su)\z", "") {
                shell = true;
            }
            if !not {
                let mut a = Vec::new();
                for k in i + 1..c.len() {
                    if c[k].m("$G_NOT", "") || c[k].m(r"\A(?:and|then|but)\z", "i") {
                        break;
                    }
                    a.push(c[k].clone());
                    if w[k].0.b.ends_with(b")") {
                        break;
                    }
                }
                let cmd = c[i].with(r"\A.*/", "s", "").lc();
                let at = i == 0
                    || w[i - 1].m("$G_BEFORE", "")
                    || w[i].0.b.starts_with(b"(")
                    || cmd == "git" && a.iter().any(|x| x.m(r"\A(?:$G_REMOTE\z|[^-/]\S*/\S)", ""));
                if at && let Some(r) = risky_command(cmd, a) {
                    return Some(r);
                }
            }
            if w[i].m(r"[,:;.)]\z", "") {
                not = false;
            }
        }
    }
    None
}

/// git::_short: a bundle of short options holds one of the letters before a letter of `stop`.
fn short(a: &[S], letters: &str, stop: &str) -> bool {
    a.iter().any(|x| {
        let cps = x.code_points();
        let is = |c: u64, set: &str| set.chars().any(|l| u64::from(l) == c);
        let Some((45, rest)) = cps.split_first().map(|(c, r)| (*c, r)) else {
            return false;
        };
        let to = rest
            .iter()
            .find(|&&c| is(c, "-") || is(c, stop) || is(c, letters));
        to.is_some_and(|&c| is(c, letters))
    })
}

/// git::_long: one is that long option or an abbreviation of at least so many characters.
fn long(a: &[S], option: &str, least: usize) -> bool {
    a.iter().any(|x| {
        let x = x.with(r"=.*", "s", "").lc();
        x.len() >= least && option.as_bytes().starts_with(&x.0.b)
    })
}

fn risky_command(mut cmd: S, mut a: Vec<S>) -> Option<&'static str> {
    if cmd == "rm" {
        return (short(&a, "rR", "=") || long(&a, "--recursive", 3)).then_some("recursive-delete");
    }
    if cmd == "git-filter-repo" {
        return Some("history-rewrite");
    }
    if cmd == "gh" || cmd == "glab" {
        let l: Vec<S> = a
            .iter()
            .filter(|x| !x.0.b.starts_with(b"-"))
            .map(S::lc)
            .collect();
        let t = join(" ", &l);
        let is = |lit: &'static str| a.iter().any(|x| *x == lit);
        let stop = if cmd == "gh" { "tbFAR" } else { "mR" };
        if t.m(r"\A(?:pr|mr) merge\b", "")
            && (short(&a, "d", stop)
                || a.iter()
                    .any(|x| x.m(r"\A--(?:delete|remove-source)-branch(?:=true)?\z", "")))
        {
            return Some("ref-delete");
        }
        if t.m(r"\Arelease delete\b", "") && is("--cleanup-tag") {
            return Some("ref-delete");
        }
        let del = |x: &S| x.m(r"\A(?:-X|--method=)?DELETE\z", "i");
        let refs = |x: &S| {
            x.m(
                r"/(?:git/refs/(?:heads|tags)|repository/(?:branches|tags))/",
                "",
            )
        };
        return (is("api") && a.iter().any(del) && a.iter().any(refs)).then_some("ref-delete");
    }
    if cmd == "git" {
        while a.first().is_some_and(|x| x.0.b.starts_with(b"-")) {
            let two = a[0].m(r"\A(?:-[Cc]|--(?:git-dir|work-tree|namespace))\z", "");
            a.drain(..a.len().min(1 + usize::from(two)));
        }
        cmd = if a.is_empty() {
            S::default()
        } else {
            a.remove(0).lc()
        };
        if cmd.m(r"\Afilter-(?:repo|branch)\z", "") {
            return Some("history-rewrite");
        }
        if (cmd == "branch" || cmd == "tag") && (short(&a, "dD", "umFn") || long(&a, "--delete", 3))
        {
            return Some("ref-delete");
        }
        if cmd == "update-ref" && short(&a, "d", "m") {
            return Some("ref-delete");
        }
        if cmd != "push" {
            return None;
        }
    } else if cmd != "push" || a.iter().any(|x| !x.m(r"\A(?:-.+|$G_REMOTE|\S+/\S+)\z", "")) {
        return None;
    }
    // the value of -o and its kind is no option and no refspec
    let mut o = Vec::new();
    let mut it = a.into_iter();
    while let Some(x) = it.next() {
        if x.m(r"\A(?:-o|--push-option|--repo|--receive-pack|--exec)\z", "") {
            it.next();
            continue;
        }
        o.push(x);
    }
    let has = |p: &'static str, f: &'static str| o.iter().any(|x| x.m(p, f));
    if short(&o, "f", "o") || has(r"\A(?:--for|\+[^\s+])", "i") {
        return Some("force-push");
    }
    if short(&o, "d", "o")
        || long(&o, "--delete", 4)
        || long(&o, "--prune", 5)
        || has(r"\A:[^\s:]", "")
    {
        return Some("ref-delete");
    }
    let every = long(&o, "--all", 4) || long(&o, "--branches", 3) || long(&o, "--mirror", 3);
    (every || has(r"\*", "")).then_some("protected-push")
}

/// The words of a line with a mark between commands: what the comparison with Perl prints.
pub fn shown(text: &S, shell: bool) -> S {
    let l: Vec<S> = words(text, shell)
        .iter()
        .map(|w| join("\u{1}", w))
        .collect();
    cat(&[&join("\u{2}", &l), &s("")])
}
