//! prod: which production action is one named read (approvals.pm `_prod_read` and what it asks): an
//! allow list. Whatever is not one command of the read grammar over well-formed targets is the
//! `prod-write` gate, which asks again.

use super::{Ap, Entry};
use crate::skills::perl::S;

/// `%PROD_CLAUSE_WORDS`: words that join a second step or tell a sentence.
const CLAUSE_WORDS: &str = "and then also plus or after afterwards before so to while if when unless until \
    with via using by once xargs tee the a an it them this that";

/// `$skills::risk::PROD_WRITE_RE` (risk.pm).
pub const RISK_WRITE: &str = r"\b(?:insert|update|delete|drop|alter|truncate|create|grant|revoke|merge|upsert|replace|put|post|patch|apply|scale|restart|rollout|migrate|seed|reset|destroy|rm|mv|cp|write|exec)\b";

/// What a flag takes.
enum Takes {
    Nothing,
    Value,
    OneOf(&'static str),
}
use Takes::{Nothing, OneOf, Value};

const KUBECTL_FLAGS: &[(&str, Takes)] = &[
    ("-n", Value),
    ("--namespace", Value),
    ("--context", Value),
    ("-l", Value),
    ("--selector", Value),
    ("--field-selector", Value),
    ("-c", Value),
    ("--container", Value),
    ("--tail", Value),
    ("--since", Value),
    ("-o", OneOf("wide name json yaml")),
    ("--output", OneOf("wide name json yaml")),
    ("-A", Nothing),
    ("--all-namespaces", Nothing),
    ("--show-labels", Nothing),
    ("--no-headers", Nothing),
    ("--show-kind", Nothing),
    ("-p", Nothing),
    ("--previous", Nothing),
    ("--timestamps", Nothing),
    ("--all-containers", Nothing),
    ("--client", Nothing),
];

const HELM_FLAGS: &[(&str, Takes)] = &[
    ("-n", Value),
    ("--namespace", Value),
    ("--kube-context", Value),
    ("--revision", Value),
    ("--max", Value),
    ("-o", OneOf("table json yaml")),
    ("--output", OneOf("table json yaml")),
    ("-a", Nothing),
    ("--all", Nothing),
    ("-A", Nothing),
    ("--all-namespaces", Nothing),
    ("-q", Nothing),
    ("--short", Nothing),
];

fn among(x: &S, words: &str) -> bool {
    words.split_ascii_whitespace().any(|w| *x == w)
}

fn clause_word(x: &S) -> bool {
    among(&x.lc(), CLAUSE_WORDS)
}

/// The words of an action that is one plain command, with the action itself; None when a word is no plain
/// one or joins a second step.
fn command(action: &S) -> Option<(S, Vec<S>)> {
    let mut act = action.with_all(r"\A +| +\z", "", "");
    if let Some(c) = act.cap(r#"\A([`"'])(.*)\1\z"#, "s").map(|c| c.s(2)) {
        act = c;
    }
    act.gsub(r"\A +| +\z", "", "");
    let w = act.split(" +", "");
    let plain = |x: &S| x.m("$PROD_READ_WORD_RE", "") && !clause_word(x);
    (!w.is_empty() && w.iter().all(plain)).then_some((act, w))
}

/// approvals::_tool_read: the action is exactly one `kubectl` or `helm` read command.
pub fn tool_read(action: &S) -> bool {
    let Some((_, w)) = command(action) else {
        return false;
    };
    tool(&w).unwrap_or(false)
}

/// Whether a kubectl or helm command is a read; None for another command.
fn tool(w: &[S]) -> Option<bool> {
    if w[0] == "kubectl" {
        Some(kubectl_read(&w[1..]))
    } else if w[0] == "helm" {
        Some(helm_read(&w[1..]))
    } else {
        None
    }
}

/// approvals::_prod_read, the caller having seen that the action has no outward class or word.
pub fn prod_read(ap: &Ap, e: &Entry, text: &S) -> bool {
    let Some((act, w)) = command(&e.action) else {
        return false;
    };
    let read = tool(&w).unwrap_or_else(|| ap.readonly.as_ref().is_some_and(|re| act.m(re, "")));
    read && !e.targets.is_empty()
        && prod_targets(&e.targets)
        && !text.m("$PROD_WRITE_WORDS", "")
        && !text.m(RISK_WRITE, "i")
}

/// approvals::_read_words: the subcommand and the positional words; None on anything else.
fn read_words(w: &[S], flags: &[(&str, Takes)]) -> Option<Vec<S>> {
    let first = w.first().filter(|x| x.m(r"\A[a-z][a-z-]*\z", ""))?;
    let known = |n: &S| flags.iter().find(|(f, _)| *n == *f).map(|(_, t)| t);
    let mut pos = vec![first.clone()];
    let mut it = w[1..].iter();
    while let Some(t) = it.next() {
        if !t.0.b.starts_with(b"-") {
            if !t.m("$PROD_READ_ARG_RE", "") {
                return None;
            }
            pos.push(t.clone());
            continue;
        }
        let (mut name, mut val) = match t.cap(r"\A(--?[A-Za-z][A-Za-z-]*)=(.*)\z", "s") {
            Some(c) => (c.s(1), Some(c.s(2))),
            None => (t.clone(), None),
        };
        if known(&name).is_none()
            && let Some(c) = t.cap(r"\A(-o)([a-z]+)\z", "")
            && known(&c.s(1)).is_some()
        {
            (name, val) = (c.s(1), Some(c.s(2)));
        }
        let takes = known(&name)?;
        if matches!(takes, Nothing) {
            if val.is_some() {
                return None;
            }
            continue;
        }
        let val = match val {
            Some(v) => v,
            None => it.next()?.clone(),
        };
        let ok = match takes {
            OneOf(l) => among(&val, l),
            _ => val.m("$PROD_READ_VAL_RE", ""),
        };
        if !ok {
            return None;
        }
    }
    Some(pos)
}

/// approvals::_kubectl_read.
fn kubectl_read(w: &[S]) -> bool {
    let Some(pos) = read_words(w, KUBECTL_FLAGS) else {
        return false;
    };
    let (sub, args) = (&pos[0], &pos[1..]);
    // the most operands each takes
    let most = [
        ("get", 2),
        ("describe", 2),
        ("logs", 2),
        ("top", 2),
        ("explain", 1),
        ("version", 0),
        ("api-resources", 0),
    ];
    let secret = |a: &S| a.m(r"(?:\A|[,\/.])secrets?(?:\z|[,\/.])", "i");
    let top = |a: &S| among(a, "pod pods po node nodes no");
    most.iter().any(|(n, k)| *sub == *n && args.len() <= *k)
        && !args.iter().any(secret)
        && (*sub != "top" || args.first().is_some_and(top))
}

/// approvals::_helm_read.
fn helm_read(w: &[S]) -> bool {
    let Some(pos) = read_words(w, HELM_FLAGS) else {
        return false;
    };
    let (sub, mut args) = (&pos[0], &pos[1..]);
    if !among(sub, "list ls status get history") {
        return false;
    }
    if *sub == "get" {
        let [part, rest @ ..] = args else {
            return false;
        };
        if !among(part, "all values manifest notes hooks metadata") {
            return false;
        }
        args = rest;
    }
    args.len() == usize::from(!among(sub, "list ls"))
}

/// approvals::_prod_targets.
fn prod_targets(l: &[S]) -> bool {
    let side = |x: S| {
        let w = x.split_all(" ", "");
        (1..=4).contains(&w.len())
            && w.iter()
                .all(|x| x.m("$PROD_TARGET_WORD_RE", "") && !clause_word(x))
    };
    l.iter().all(|t| {
        t.m(r"\Alane:[A-Za-z0-9_.\/-]+\z", "")
            || t.cap(r"\A(.+?) @ (.+)\z", "s")
                .is_some_and(|c| side(c.s(1)) && side(c.s(2)))
    })
}
