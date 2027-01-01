//! denied: which approval a refused call covers (approvals.pm "Denied actions", `_deny_bash` to
//! `_denied`): one whose action or targets hold a distinctive token of the call's outward step, a service
//! word of its tool, or, when the call names no such token, share its outward class. A wrong match costs one
//! more question.

use super::acts::ACTION_WORDS;
use super::{Ap, Entry};
use crate::skills::denied::Call;
use crate::skills::perl::{Cap, S, apart, fmt, join, lost, quote, re, s};
use std::cell::RefCell;
use std::collections::BTreeSet;

/// `%DENY_STOP`: words of a tool's name that name no service.
const STOP: &str = "mcp plugin claude server api app get set edit create update delete add remove write \
    read list search find send post put patch fetch query run new the issue issues page pages comment comments \
    message messages file files item items record records data info for and with tool tools";

/// What a refused call is known by (_deny_keys). `run`: words of what runs the command, which only match.
#[derive(Debug, Default)]
pub struct Key {
    pub tok: BTreeSet<S>,
    pub run: BTreeSet<S>,
    pub word: BTreeSet<S>,
    pub cls: BTreeSet<S>,
    /// The call's text is not read: where it covers no approval, it may still be one that does.
    pub unread: bool,
}

/// approvals::_deny_mask: quoted text holding a space becomes a numbered mark.
fn mask(t: &S) -> (S, Vec<S>) {
    let q = RefCell::new(Vec::new());
    let t = t.with_all(r#""((?:[^"\\]|\\.)*)"|'([^']*)'"#, "", |c: &Cap| {
        let x = match c.o(1) {
            Some(d) => d.with_all(r"\\(.)", "s", "$1"),
            None => c.s(2),
        };
        if !x.m(r"\s", "") {
            return fmt(" {} ", &[&x]);
        }
        let mut q = q.borrow_mut();
        q.push(x);
        s(&format!(" \u{1}{}\u{1} ", q.len() - 1))
    });
    (t, q.into_inner())
}

/// approvals::_deny_tokens.
fn tokens(t: &S, out: &mut BTreeSet<S>) {
    let two = |x: &S| x.m("[A-Za-z0-9]{2}", "");
    for x in t.split("$DENY_TOKEN_SPLIT", "") {
        let x = x.with(r"[.:?]+\z", "", "");
        if x.len() < 3 || x.0.b.starts_with(b"-") || !two(&x) || !x.m(r"[0-9\/.:#!\@_-]", "") {
            continue;
        }
        // the file name of a path, and the host of `user@host`
        let base = x.cap(r"/([^/]{3,})\z", "").map(|c| c.s(1));
        out.extend(base.filter(|b| b.m(r"[0-9.:#!\@_-]", "") && two(b)));
        let host = x.cap(r"\A[^\@\/]+\@([^\@\/]{3,})\z", "").map(|c| c.s(1));
        out.extend(host.filter(|h| h.m("[0-9.:_-]", "") && two(h)));
        out.insert(x);
    }
}

/// Whether the text before a heredoc runs its body.
fn runs(t: &S) -> bool {
    t.m("$DENY_RUNNER", "")
}

/// A command without its heredoc bodies, and each heredoc a shell runs: (its runner, its body).
fn heredocs(cmd: &S) -> (S, Vec<(S, S)>) {
    struct Tag {
        name: S,
        dash: bool,
        before: S,
        /// Where the part behind it begins in the text kept.
        end: usize,
    }
    // each match begins where the last one ended, for the last branch takes any character
    #[rustfmt::skip]
    const SCAN: &str = r#"(?:(\$?\(\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)\)|"(?:[^"\\]|\\.)*"|'[^']*')|(?<!<)<<(?!<)(-?)[ \t]*(?:'(\w+)'|"(\w+)"|\\?(\w+))|(\n)|(&&|\|\||[;|&])|(.))"#;
    let (mut whole, mut part) = (S::default(), S::default());
    let mut tags: Vec<Tag> = Vec::new();
    let mut run = Vec::new();
    let mut at = 0;
    let scan = cmd.walk(SCAN, "s");
    while at < cmd.size() {
        let Some(c) = scan.at(at) else {
            break;
        };
        let (hit, end) = (c.s(0), c.end());
        if let Some(name) = c.o(3).or_else(|| c.o(4)).or_else(|| c.o(5)) {
            tags.push(Tag {
                name,
                dash: !c.s(2).is_empty(),
                before: part.clone(),
                end: whole.size() + hit.size(),
            });
        } else if c.o(6).is_some() {
            let mut from = end;
            for t in tags.drain(..) {
                let lines = cmd.rest(from).split_all("\\n", "");
                let is = |l: &S| {
                    if t.dash {
                        l.with(r"\A\t+", "", "") == t.name
                    } else {
                        *l == t.name
                    }
                };
                let k = lines.iter().position(is);
                // no end line: the rest is its body, as in the shell
                let body = &lines[..k.unwrap_or(lines.len())];
                from = match k {
                    Some(k) => from + join("\n", &lines[..=k]).size() + 1,
                    None => cmd.size(),
                }
                .min(cmd.size());
                // the shell is the heredoc's own command or the next step of its pipe
                let next = whole.rest(t.end);
                let next = next.cap(r"\A[^|&;]*\|(?!\|)([^|&;]*)", "").map(|c| c.s(1));
                let by = if runs(&t.before) {
                    Some(t.before)
                } else {
                    next.filter(runs)
                };
                run.extend(by.map(|r| (r, join("\n", body))));
            }
            part = S::default();
            whole.push(&hit);
            at = from;
            continue;
        } else if c.o(7).is_some() {
            whole.push(&hit);
            part = S::default();
            at = end;
            continue;
        }
        whole.push(&hit);
        part.push(&hit);
        at = end;
    }
    (whole, run)
}

const MARK: &str = r"\x01(\d+)\x01";

impl Ap<'_> {
    /// approvals::_deny_outward_at: where the word begins at which the text's first outward command starts.
    fn outward_at(&self, t: &S) -> Option<usize> {
        let class = self.outward.iter().filter_map(|(_, p)| t.cap(p, ""));
        let at = class.map(|c| c.start()).min().or_else(|| {
            let word = ACTION_WORDS.iter().filter_map(|(_, p, f)| t.cap(*p, f));
            word.map(|c| c.start()).min()
        })?;
        t.upto(at).cap(r"(\S*)\z", "").map(|c| c.start())
    }

    /// approvals::_deny_bash: the words of a refused command's outward step, and those of what runs it.
    pub fn deny_bash(&self, cmd: &S) -> (S, S) {
        let (whole, run) = heredocs(cmd);
        let (masked, q) = mask(&whole);
        let bare = |x: &S| x.with_all(MARK, "", " ");
        let (mut parts, mut out, mut words) = (Vec::new(), Vec::new(), Vec::new());
        for p in masked.split(r"&&|\|\||[;|&\n]", "") {
            if !p.m(r"\S", "") {
                continue;
            }
            let b = bare(&p);
            let mut ran = false;
            for c in p.all(MARK, "") {
                let n = usize::try_from(c.s(1).num()).unwrap_or(usize::MAX);
                let Some(text) = q.get(n) else {
                    continue;
                };
                if !bare(&p.upto(c.start())).m("$DENY_SHELL", "") || self.outward_at(text).is_none()
                {
                    continue;
                }
                let (t, w) = self.deny_bash(text);
                out.push(t);
                words.push(w);
                ran = true;
            }
            if ran {
                words.push(b.clone());
            } else if let Some(at) = self.outward_at(&b) {
                words.push(b.upto(at));
                out.push(b.rest(at));
            }
            parts.push(b);
        }
        for (runner, body) in run {
            if self.outward_at(&body).is_none() {
                continue;
            }
            let (t, w) = self.deny_bash(&body);
            out.push(t);
            words.push(w);
            words.push(bare(&mask(&runner).0));
        }
        if !out.is_empty() {
            return (join(" ", &out), join(" ", &words));
        }
        // outward only inside quotes no shell runs: no token, the class covers
        if self.outward_at(&whole).is_some() {
            return Default::default();
        }
        (join(" ", &parts), S::default())
    }

    /// approvals::_deny_keys.
    pub fn deny_key(&self, c: &Call) -> Key {
        Key {
            unread: c.tool.unread() || c.text.unread(),
            ..apart(|| self.key(c))
        }
    }

    fn key(&self, c: &Call) -> Key {
        let bash = c.tool == "Bash";
        let (text, runner) = if bash {
            self.deny_bash(&c.text)
        } else {
            (c.text.clone(), S::default())
        };
        let mut k = Key::default();
        tokens(&text, &mut k.tok);
        tokens(&runner, &mut k.run);
        if let Some(m) = c.tool.cap(r"\Amcp__(.+?)__(.+)\z", "") {
            for x in [m.s(1), m.s(2)] {
                let l = x.split("(?<=[a-z0-9])(?=[A-Z])|[^A-Za-z0-9]+", "");
                let l = l.iter().map(S::lc).filter(|w| {
                    w.len() >= 3
                        && w.m("[a-z]", "")
                        && !STOP.split_ascii_whitespace().any(|x| *w == x)
                });
                k.word.extend(l);
            }
        }
        // classes read the whole command
        for (class, p) in &self.outward {
            if c.tool.m(p, "") || bash && c.text.m(p, "") {
                k.cls.insert(class.clone());
            }
        }
        if bash {
            let l = ACTION_WORDS.iter().filter(|(_, p, f)| c.text.m(*p, f));
            k.cls.extend(l.map(|(n, _, _)| s(n)));
        }
        k
    }

    /// approvals::_denied. A call that is not read and covers nothing is noted as a lost answer.
    pub fn denied(&self, e: &Entry, keys: &[Key]) -> bool {
        let hit = self.covered(e, keys);
        if !hit && keys.iter().any(|k| k.unread) {
            lost("a refused call that is not read");
        }
        hit
    }

    /// The match alone. A refusal it finds counts, whatever the texts hold.
    pub(super) fn covered(&self, e: &Entry, keys: &[Key]) -> bool {
        apart(|| self.matches(e, keys))
    }

    fn matches(&self, e: &Entry, keys: &[Key]) -> bool {
        let text = fmt("{} · {}", &[&e.action, &e.targets_text]);
        let low = text.lc();
        let token = |t: &S| {
            let p = re(r"(?<![\w.\/-]){}(?![\w\/-]|\.\w)", "", &[&quote(t)]);
            text.m(&p, "")
        };
        let word = |w: &S| {
            let p = re("(?<![a-z0-9]){}(?![a-z0-9])", "", &[&quote(w)]);
            low.m(&p, "")
        };
        let mut own: Option<BTreeSet<S>> = None;
        keys.iter().any(|k| {
            if k.tok.iter().chain(&k.run).any(token) || k.word.iter().any(word) {
                return true;
            }
            if !k.tok.is_empty() || k.cls.is_empty() {
                return false;
            }
            let own = own.get_or_insert_with(|| {
                let mut l: BTreeSet<S> = self.classes(e).outward.into_iter().collect();
                let w = ACTION_WORDS.iter().filter(|(_, p, f)| e.action.m(*p, f));
                l.extend(w.map(|(n, _, _)| s(n)));
                l
            });
            !own.is_disjoint(&k.cls)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(t: &str) -> (String, Vec<(String, String)>) {
        let plain = |x: &S| String::from_utf8_lossy(&x.0.b).into_owned();
        let (whole, run) = heredocs(&S::text(t.as_bytes()));
        let run = run.iter().map(|(by, x)| (plain(by), plain(x)));
        (plain(&whole), run.collect())
    }

    #[test]
    fn heredocs_a_shell_runs() {
        let one = |t: &str| (t.to_string(), Vec::new());
        assert_eq!(read("cat <<<EOF\nEOF\n"), one("cat <<<EOF\nEOF\n"));
        assert_eq!(
            read("echo 'a <<X' \"b\n<<Y\"\nX"),
            one("echo 'a <<X' \"b\n<<Y\"\nX")
        );
        assert_eq!(read("echo $((1<<2))\n2\n"), one("echo $((1<<2))\n2\n"));
        let (whole, run) = read("ls; bash <<'E'\ngit push é\nE\nls\n");
        assert_eq!(whole, "ls; bash <<'E'\nls\n");
        assert_eq!(run, [(" bash ".to_string(), "git push é".to_string())]);
        assert_eq!(read("cat <<E\nx\nE\nls").0, "cat <<E\nls");
        assert_eq!(
            read("cat <<-E | sh\n\tx\n\tE\n").1,
            [(" sh".into(), "\tx".into())]
        );
    }

    /// Some 100,000 steps for each unit: too many for a copy of the rest at each of them.
    #[test]
    fn a_long_command_is_read_in_one_pass() {
        for unit in ["a b-c/d ", "é <<<x; "] {
            let long = unit.repeat(60_000 / unit.len());
            let (whole, run) = read(&format!("{long}\nbash <<E\ngit push\nE\n{long}"));
            assert_eq!(whole, format!("{long}\nbash <<E\n{long}"));
            assert_eq!(run, [("bash ".to_string(), "git push".to_string())]);
        }
    }
}
