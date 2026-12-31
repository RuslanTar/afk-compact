//! acts: what an approval's action does (approvals.pm from `classes` to `_same_target`): its outward
//! classes and its gate, the grammar of an ordinary push or merge, and the branches, merge requests and
//! remotes a text names. approvals.pm's comments say why each rule is there.

use super::prod::{prod_read, tool_read};
use super::words::sentences;
use super::{Ap, Entry};
use crate::corelib::git_words::{plain_push, risky};
use crate::corelib::util;
use crate::jsonc::PStr;
use crate::skills::perl::{S, any, by_git, cat, fmt, holds, join, quote, re, s};
use crate::skills::quotes::{chars, stem};
use crate::skills::{gitfacts, perl};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

/// `@ACTION_WORDS`: plain words of an action, read as outward class ids.
#[rustfmt::skip]
pub const ACTION_WORDS: [(&str, &str, &str); 10] = [
    ("force-push", r"\bforce[- ]?push|--force\b", "i"),
    ("push", r"\bpush", "i"),
    ("mr-write", r"\b(?:merge|pull)[- ]request|\b(?:MR|PR)s?\b|![0-9]+", ""),
    ("publish", r"\bpublish|\brelease\b", "i"),
    ("deploy", r"\bdeploy|\broll[- ]?out\b", "i"),
    ("env-write", r"\bsecrets?\b|\benv(?:ironment)?[- ]var|\bconfig[- ]var", "i"),
    ("infra-write", r"\bterraform|\btofu\b|\bpulumi|\bkubectl|\bhelm\b|\binfra(?:structure)?\b", "i"),
    ("history-rewrite", r"\brebase|\bamend|\bsquash|reset --hard", "i"),
    ("recursive-delete", r"\bdelete|\bwipe|\bdrop\b|\brm -r", "i"),
    ("http-write", r"\b(?:POST|PUT|PATCH|DELETE)\b|\bwebhook", ""),
];

/// `%BRANCH_STOP`: words after "branch" or "push" that are never a branch name.
const BRANCH_STOP: &str = "a an the to up and of on onto into in at for from with by as \
    it its this that these those my your our their i now then here there current same new old \
    other remote local origin upstream is was be name named called first next last";

/// `%SMALL`: small words that are no verb of an action.
const SMALL: &str = "a an the this that these those both all each every any it its them their my our no not never without \
    only in into on onto to up from for with by at of as after before once when if until while local";

fn among(x: &S, words: &str) -> bool {
    words.split_ascii_whitespace().any(|w| *x == w)
}

/// A merge request's number as Perl's hash key.
pub fn id_key(n: i64) -> S {
    s(&n.to_string())
}

/// The acts of a request or a record.
pub type Acts = BTreeSet<&'static str>;

/// The act a word stands for.
fn act_name(x: &S) -> &'static str {
    ["push", "merge", "tag", "release", "mr", "commit", "ship"]
        .into_iter()
        .find(|a| *x == *a)
        .unwrap_or("other")
}

/// classes' answer.
#[derive(Clone, Debug, Default)]
pub struct Classes {
    pub outward: Vec<S>,
    pub gate: Option<S>,
    /// `read` or `write` when the action is about production.
    pub prod: Option<&'static str>,
    /// The shipped protected branches an ordinary push goes to, each `<remote>/<branch>`.
    pub to: Option<Vec<S>>,
    /// An ordinary action at a shipped protected name.
    pub plain: bool,
    /// The ordinary reading when the action goes to a shipped protected name.
    pub ord: Option<Rc<Ordinary>>,
    /// The branches of the user's `protected_branches` it names.
    pub mine: Vec<S>,
    /// It tells of a force, a delete, a rewrite, a publish or an HTTP write.
    pub loose: bool,
}

/// _ordinary's answer. `src`: every branch beside the ones it goes to; `bare`: those of them the targets
/// do not name; `ids`: as written, for `!007` in the targets is another key than the action's `!7`.
#[derive(Clone, Debug, Default)]
pub struct Ordinary {
    pub to: Vec<S>,
    pub remote: S,
    pub push: bool,
    pub acts: Acts,
    pub src: BTreeSet<S>,
    pub ids: BTreeSet<S>,
    pub tag: BTreeSet<S>,
    pub bare: Vec<S>,
}

/// What a text asks for: `_act`'s answer, with what `_request` adds. `named`: a source is named; `git`: a
/// command; `all`: a standing list of acts; `text`: the words read.
#[derive(Clone, Debug, Default)]
pub struct Act {
    pub acts: Acts,
    pub to: Vec<S>,
    pub src: Vec<S>,
    pub ids: Vec<i64>,
    pub rem: Vec<S>,
    pub tags: Vec<S>,
    pub named: bool,
    pub git: bool,
    pub cond: Vec<S>,
    pub all: bool,
    pub text: Option<S>,
}

/// What names this repository in a line. `word`: its folder's name, as a pattern.
#[derive(Debug)]
pub struct Repo {
    pub word: S,
    pub slug: BTreeMap<S, S>,
    pub remote: BTreeSet<S>,
    pub host: BTreeMap<S, S>,
}

/// _names' answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names {
    pub branch: BTreeSet<S>,
    pub mr: BTreeSet<S>,
    pub repo: BTreeSet<S>,
    pub remote: BTreeSet<S>,
}

impl Names {
    fn is_empty(&self) -> bool {
        *self == Names::default()
    }
}

/// approvals::_plain_words.
pub fn plain_words(x: &S) -> S {
    let mut x = x.with_all(r"\s+", "", " ");
    x.gsub(r"\A | \z", "", "");
    if !x.0.b.starts_with(b"git ") {
        x.gsub(
            r#"(?<![^ (])([`'"])([A-Za-z0-9_!#][A-Za-z0-9_.\/!#-]*)\1(?![^ ,.)])"#,
            "",
            "$2",
        );
    }
    x.with(r"(?<=\w)[.!]\z", "", "")
}

/// Drops what may follow an action, again and again (`$AFTER`).
pub fn drop_after(x: &mut S) {
    while x.sub(r"[,;]? \(?$AFTER\)?\z", "", "") {}
}

/// approvals::_tag_among: the tags hold the name ('' is any), or the pattern vX.Y.Z.
pub fn tag_among(n: &S, tags: &BTreeSet<S>) -> bool {
    if n.is_empty() {
        return !tags.is_empty();
    }
    let bare = |x: &S| x.with(r"\Av(?=[0-9])", "", "");
    let b = bare(n);
    tags.iter().any(|t| bare(t) == b)
        || tags.contains(&s("vX.Y.Z")) && n.m(r"\Av?[0-9]+\.[0-9]+\.[0-9]+", "")
}

/// approvals::_asked: the stems of the words of a text that can ask for an act.
fn asked(text: &S) -> BTreeSet<S> {
    let no = |x: &S| {
        x.m(
            r"\b(?:not|no|never|later|without|cannot)\b|n['\x{2019}]t\b",
            "i",
        )
    };
    let l = text.split(r"[.!?:;,\n]+", "");
    let l: Vec<&S> = l.iter().filter(|x| !no(x)).collect();
    let words = join(" ", l).firsts(r"([^\W\d_]+)", "");
    words
        .iter()
        .filter(|w| !w.m(r"ed\z", "i"))
        .map(stem)
        .collect()
}

impl Ap<'_> {
    /// A shipped protected name or the remote's default branch.
    pub fn is_shipped(&self, n: &S) -> bool {
        self.pre.as_ref().is_some_and(|p| n.lc().m(p, "")) || self.defaults().contains(n)
    }

    /// Perl's `$is`; `names`: false for the reading that knows no protected name.
    fn is(&self, names: bool, n: &S) -> bool {
        names && self.is_shipped(n)
    }

    /// approvals::_default_branches.
    fn defaults(&self) -> &BTreeSet<S> {
        self.git.defaults.get(|| {
            let one = |r: &str| {
                let name = format!("refs/remotes/{r}/HEAD");
                let args = ["symbolic-ref", "--short", "-q", &name];
                let x = gitfacts::line(by_git(|| gitfacts::git_sure(&self.cwd.b, &args)))?;
                let b = x.cap(&re(r"\A{}/(.+)\z", "", &[&s(r)]), "")?.s(1);
                Some(b)
            };
            ["origin", "upstream"].into_iter().filter_map(one).collect()
        })
    }

    /// approvals::_ref_names.
    pub fn ref_names(&self) -> &BTreeSet<S> {
        self.git.refs.get(|| {
            let args = [
                "for-each-ref",
                "--format=%(refname)",
                "refs/heads",
                "refs/remotes",
            ];
            let one = |l: S| {
                if let Some(c) = l.cap(r"\Arefs/heads/(.+)\z", "") {
                    return Some(c.s(1));
                }
                let b = l.cap(r"\Arefs/remotes/[^/]+/(.+)\z", "")?.s(1);
                (b != "HEAD").then_some(b)
            };
            let out = by_git(|| gitfacts::git_sure(&self.cwd.b, &args)).unwrap_or_default();
            out.lines().into_iter().filter_map(one).collect()
        })
    }

    /// approvals::_repo.
    pub fn repo(&self) -> &Repo {
        self.git.repo.get(|| {
            let name = by_git(|| gitfacts::repo(&self.cwd.b));
            let last = name.cap(r"-([^-]+)\z", "").map(|c| c.s(1));
            let w: Vec<S> = std::iter::once(name.clone())
                .chain(last)
                .filter(|x| !x.is_empty())
                .collect();
            let mut r = Repo {
                word: if w.is_empty() {
                    s("(?^:(?:))")
                } else {
                    // a `qr`: it keeps its own letters in a pattern that ignores case
                    fmt("(?^:(?:(?:{}) )?)", &[&any(&w)])
                },
                slug: BTreeMap::new(),
                remote: BTreeSet::new(),
                host: BTreeMap::new(),
            };
            let args = ["config", "--get-regexp", r"^remote\..*\.url$"];
            let out = by_git(|| gitfacts::git_sure(&self.cwd.b, &args)).unwrap_or_default();
            for l in out.lines() {
                if let Some(c) = l.cap(r"\Aremote\.(\S+)\.url ", "") {
                    r.remote.insert(c.s(1).lc());
                }
                if let Some(c) = l.cap(
                    r"\Aremote\.($G_REMOTE)\.url \S*?(github|gitlab)\.com[:\/]",
                    "",
                ) {
                    r.host.entry(c.s(2).lc()).or_insert_with(|| c.s(1));
                }
                if let Some(c) = l.cap(
                    r"\Aremote\.($G_REMOTE)\.url \S*?[:/]([^/:\s]+/[^/:\s]+?)(?:\.git)?/?\z",
                    "",
                ) {
                    r.slug.entry(c.s(2).lc()).or_insert_with(|| c.s(1));
                }
            }
            r
        })
    }

    /// This repository's owner/repo stands for its remote.
    pub fn slugs(&self, x: &mut S) {
        if x.0.b.starts_with(b"git ") {
            return;
        }
        let remote = |c: &perl::Cap| {
            let r = self.repo().slug.get(&c.s(1).lc());
            r.cloned().unwrap_or_else(|| c.s(1))
        };
        x.gsub(
            r"(?<![^ ])(?:git(?:hub|lab)\.com/)?([\w.-]+/[\w.-]+)(?![^ ,])",
            "",
            remote,
        );
    }

    /// approvals::_branch_word.
    pub fn branch_word(&self, w: &S) -> bool {
        let w = w.with(r"\Arefs/(?:heads|remotes)/", "", "");
        if !w.m(r"\A[A-Za-z0-9_][A-Za-z0-9._/-]*\z", "")
            || w.m(r"//|[/.]\z", "")
            || !w.m("[A-Za-z]", "")
            || w.m(r"\A(?:HEAD|@)(?:[~^].*)?\z", "")
            || w.m(r"\.[A-Za-z][A-Za-z0-9]{0,5}\z", "")
            || among(&w.lc(), BRANCH_STOP)
            || w.m("$TAG_NAME", "")
        {
            return false;
        }
        // Perl's `"$cwd/$w"`: a folder held as bytes (Ap's `cwd`) beside a word cut from a text beyond ASCII
        // is encoded once more, so in a folder with such a name that word is no file
        let path = [&self.cwd, &PStr::ascii("/"), &w.0];
        if crate::plat::fs::path(&util::cat(&path).b).exists() {
            return false;
        }
        w.0.b.contains(&b'/') || self.ref_names().contains(&w)
    }

    /// approvals::classes.
    pub fn classes(&self, e: &Entry) -> Classes {
        let text = fmt("{} · {}", &[&e.action, &e.targets_text]);
        let act = &e.action;
        let mut ids: Vec<S> = Vec::new();
        for (c, p) in &self.outward {
            if text.m(p, "") && !ids.contains(c) {
                ids.push(c.clone());
            }
        }
        let told = ACTION_WORDS.iter().filter(|(_, p, f)| act.m(*p, f));
        let mut word: Vec<S> = told.map(|(n, _, _)| s(n)).collect();
        let infra = s("infra-write");
        if word.contains(&infra) && !act.m("$INFRA_OTHER_RE", "") && tool_read(act) {
            word.retain(|w| *w != infra);
        }
        if ids.is_empty() {
            ids.clone_from(&word);
        }
        let (push, force) = (s("push"), s("force-push"));
        if ids.contains(&force) && !ids.contains(&push) {
            ids.push(push.clone());
        }
        let any_of = |x: &S| ids.contains(x) || word.contains(x);
        let pushes = any_of(&push) || any_of(&force);
        let gates = |x: &&S| self.gates.contains(x);
        let mut gate = ids.iter().chain(&word).find(gates).cloned();
        if gate.is_none() {
            gate = risky(act).map(s);
        }
        let mut prod = self.prod_class(&text).then_some("write");
        if prod.is_some() && gate.is_none() {
            if ids.is_empty() && word.is_empty() && prod_read(self, e, &text) {
                prod = Some("read");
            } else {
                gate = Some(s("prod-write"));
            }
        }
        let merge = act.m(r"\bmerge\b", "i") && !any_of(&s("mr-write"));
        // a merge request's merge counts for the user's own list only
        let mr = act.m(
            r"\b(?:merg(?:e|es|ing)|land|integrate|ff|fast-forward)\b|\b(?:accept|squash)\b.*(?:\b(?:MR|PR|branch|merge request|pull request)\b|![0-9])",
            "i",
        );
        let mut out = Classes {
            prod,
            ..Classes::default()
        };
        if gate.is_none() && (pushes || merge || mr) {
            let shipped = self.names_protected(e, &mut out.mine);
            // `--all`, `--branches` and `--mirror` push every branch, protected ones too
            let every = pushes && act.m(r"(?<![\w-])--(?:all|branches|mirror)(?![\w-])", "");
            let mut asks = !out.mine.is_empty() || every;
            let mut ord = None;
            if !asks && (pushes || merge) {
                if shipped {
                    ord = self.ordinary(e, true);
                    out.plain = ord.is_some();
                    asks = ord.is_none();
                    out.to = ord.as_ref().filter(|o| o.push).map(|o| {
                        let to = o.to.iter().filter(|t| self.is_shipped(t));
                        to.map(|t| fmt("{}/{}", &[&o.remote, t])).collect()
                    });
                } else {
                    asks = pushes && !self.push_named(e);
                }
            }
            // a local merge with no targets must name the branch it merges into
            if !asks && !shipped && merge && e.targets.is_empty() {
                asks = !self.merge_into_named(act);
            }
            // a merge request's merge is no gate, but one outside the grammar says more than a merge
            if !asks && shipped && mr && ord.is_none() {
                ord = self.ordinary(e, true).or_else(|| {
                    let bare = Entry {
                        action: self.untitled(act),
                        ..e.clone()
                    };
                    self.ordinary(&bare, true)
                });
                asks = ord.is_none();
            }
            if asks {
                gate = Some(s("protected-push"));
            }
            let goes = |o: &Ordinary| o.to.iter().any(|t| self.is_shipped(t));
            out.ord = ord.filter(goes).map(Rc::new);
        }
        let act = act.with_all(
            r"\bsquash[- ]merge|--squash\b|\bsquash(?= (?:MR|PR|!))",
            "i",
            "",
        );
        let bad = |x: &str| {
            matches!(
                x,
                "force-push" | "history-rewrite" | "recursive-delete" | "publish" | "http-write"
            )
        };
        let bad_class = |c: &S| std::str::from_utf8(&c.0.b).is_ok_and(bad);
        out.loose = !out.plain
            && (ACTION_WORDS.iter().any(|(n, p, f)| bad(n) && act.m(*p, f))
                || self
                    .outward
                    .iter()
                    .any(|(c, p)| bad_class(c) && act.m(p, ""))
                || act.m(r"\b(?:forc(?:e|ed|ing|ibly)|remov(?:e|es|ing)|prun(?:e|ing)|overwrit(?:e|es|ing)|clean|discard|eras(?:e|ing)|kill|purg(?:e|ing)|destroy|reset|revert|get(?:ting)? rid)\b", "i"));
        out.outward = ids;
        out.gate = gate;
        out
    }

    /// Whether the entry's words name a shipped protected branch; `mine` gets those of the user's setting.
    fn names_protected(&self, e: &Entry, mine: &mut Vec<S>) -> bool {
        let mut shipped = false;
        for t in e.targets.iter().chain([&e.action]) {
            let id = t.with(r"\s+@\s.*\z", "s", "");
            for w in id.split(r#"[\s`'"]+"#, "") {
                let w = w.with(r"[.,;:!?)\]>\/]+\z", "", "");
                let w = w.with(r"\A[(\[<]+", "", "");
                for part in w.fields(b':') {
                    let b = part.with(r"\A\+", "", "");
                    let b = b.with(r"\Arefs/(?:heads|remotes)/", "", "");
                    let rest = b.cap(r"\A[^/]+/(.+)\z", "").map(|c| c.s(1));
                    for n in std::iter::once(b.clone()).chain(rest) {
                        shipped = shipped || self.is_shipped(&n);
                        if self.protected_user(&n) && !mine.contains(&n) {
                            mine.push(n);
                        }
                    }
                }
            }
        }
        shipped
    }

    /// approvals::_ordinary; `names`: whether a shipped protected name is known as a branch.
    pub fn ordinary(&self, e: &Entry, names: bool) -> Option<Ordinary> {
        let w = &self.repo().word;
        let plain = |x: &S| {
            let mut x = plain_words(x);
            self.slugs(&mut x);
            x
        };
        let mut act = plain(&e.action);
        let mut tgt = plain(&e.targets_text);
        // targets written behind the action without their label
        if tgt.is_empty()
            && let Some((t, at)) = act.cap(" · (.+)\\z", "").map(|c| (c.s(1), c.start()))
        {
            tgt = t;
            act = act.upto(at);
        }
        tgt.gsub(r" \($AFTER(?:, $AFTER)*\)| $FF(?=,|\z)", "", "");
        // each target is a branch, a merge request, a tag or a remote, at its state, and nothing else
        let mut t: BTreeMap<S, S> = BTreeMap::new();
        let mut mr: Vec<(Option<S>, Option<S>)> = Vec::new();
        let mut tag = BTreeSet::new();
        let mut trem = None;
        let is_mr = re(r"\A{}$MR([0-9]+)(?: into ($NAME))?$STATE?\z", "", &[w]);
        let is_branch = re(
            r"\A(?:branch )?{}(?:($RM)[/ ])?($NAME)(?: \(($RM)\))?(?: from $NAME)?$STATE?(?: \(base $NAME$STATE?\))?\z",
            "",
            &[w],
        );
        for x in tgt.split(", ", "") {
            if let Some(c) = x.cap(&is_mr, "") {
                mr.push((c.o(1), c.o(2)));
            } else if x.m(r"\A(?:MR|PR) (?:in)?to $NAME(?: \@ new)?\z", "") {
                mr.push((None, None));
            } else if let Some(c) = x.cap(r"\Atags? ($TAG)$STATE?\z", "") {
                tag.insert(c.s(1));
            } else if let Some(c) = x
                .cap(r"\A(?:remote|repo) ($RM)\z", "")
                .or_else(|| x.cap(r"\A(origin|upstream)\z", "i"))
            {
                trem = Some(c.s(1).lc());
            } else {
                let c = x.cap(&is_branch, "")?;
                let rem = c.o(1).or_else(|| c.o(3)).unwrap_or_default();
                t.insert(c.s(2), rem.lc());
            }
        }
        let p = self.act(act, names, &t, w)?;
        let push = p.acts.contains("push");
        let mut to = p.to.clone();
        if p.acts.contains("merge") && to.is_empty() {
            return None;
        }
        // what is merged: ids the targets hold when they hold any, and names of branches or commits
        let held = |n: &i64| {
            let mut own = mr.iter().filter_map(|m| m.0.as_ref());
            own.any(|x| x.num() == *n)
        };
        if !mr.is_empty() && !p.ids.iter().all(held) {
            return None;
        }
        if !p.git && t.len() > 1 && p.src.iter().any(|b| !t.contains_key(b)) {
            return None;
        }
        if to.is_empty() {
            if t.len() != 1 {
                return None;
            }
            to = t.keys().cloned().collect();
        }
        // a train of merge requests names the branch it goes into in the action alone; so does a line
        // with no targets
        if to.iter().any(|b| !t.contains_key(b))
            && (!t.is_empty()
                || to.len() > 1
                || !mr.is_empty() && (push || p.named)
                || !(self.is(names, &to[0]) || self.branch_word(&to[0])))
        {
            return None;
        }
        if !push && mr.iter().any(|m| m.1.as_ref().is_some_and(|b| *b != to[0])) {
            return None;
        }
        // a tag is pushed beside the branch only when a target names it
        if !p.tags.iter().all(|x| tag_among(x, &tag)) {
            return None;
        }
        let r: BTreeSet<S> = p.rem.iter().map(S::lc).collect();
        let tr = to.iter().filter_map(|b| t.get(b)).cloned().chain(trem);
        let tr: BTreeSet<S> = tr.filter(|x| !x.is_empty()).collect();
        if self.remotes(&e.action, &e.targets_text).len() > 1 || r.len() > 1 || tr.len() > 1 {
            return None;
        }
        if let (Some(a), Some(_)) = (r.first(), tr.first())
            && !tr.contains(a)
        {
            return None;
        }
        let beside = |b: &&S| !to.contains(b);
        let ids = p.ids.iter().map(|n| id_key(*n));
        let ids = ids.chain(mr.iter().filter_map(|m| m.0.clone()));
        Some(Ordinary {
            remote: r
                .first()
                .or(tr.first())
                .cloned()
                .unwrap_or_else(|| s("origin")),
            push,
            src: p
                .src
                .iter()
                .chain(t.keys())
                .filter(beside)
                .cloned()
                .collect(),
            ids: ids.collect(),
            bare: p
                .src
                .iter()
                .filter(beside)
                .filter(|b| !t.contains_key(b))
                .cloned()
                .collect(),
            acts: p.acts,
            tag,
            to,
        })
    }

    /// approvals::_remotes.
    pub fn remotes(&self, action: &S, targets: &S) -> BTreeSet<S> {
        let mut n = BTreeSet::new();
        for x in [action, targets] {
            for w in x.split(r#"[\s`'"*,;()\[\]<>|]+"#, "") {
                let w = w.with_all(r"\A[^\w]+|[^\w]+\z", "", "");
                let Some(r) = w.cap(r"\A([^/:]+)(?:/.|\z)", "").map(|c| c.s(1)) else {
                    continue;
                };
                let known = r.m(r"\A$RM\z", "");
                if !known && !self.repo().remote.contains(&r.lc()) || self.ref_names().contains(&w)
                {
                    continue;
                }
                // a branch of that name is no remote
                if w == r && !known {
                    let p = r"(?:\A|, |\bremote |\b(?:to|on|at) ){}(?:,|\z)";
                    if !x.m(&re(p, "", &[&quote(&r)]), "") {
                        continue;
                    }
                }
                n.insert(r.lc());
            }
        }
        n
    }

    /// approvals::_untitled: an action without a title right behind a merge request's id.
    pub fn untitled(&self, action: &S) -> S {
        if action.len() > 2000 {
            return action.clone();
        }
        let keep = |c: &perl::Cap| {
            let x = c
                .s(3)
                .with_all(r"\b(?:fix(?:es)?|closes?|refs?|see) #[0-9]+\b", "i", "");
            let says = x.m("[!#][0-9]", "")
                || x.m("$WIDER", "")
                || x.m("$HOLD", "")
                || x.m("$OTHER", "")
                || x.m("$B(?:$CONN|$ACTS)", "i");
            if says || !self.names(&x).is_empty() {
                c.s(1)
            } else {
                c.s(2)
            }
        };
        let act = action.with_all(r"(($MR[0-9]+) \(([^()]*)\))", "", keep);
        act.with_all(r#"(($MR[0-9]+) "([^"]*)")"#, "", keep)
    }

    /// approvals::_act: what one push or merge in the grammar does. `t`: the branches of the targets; `w`:
    /// the repository's word.
    pub fn act(&self, act: S, names: bool, t: &BTreeMap<S, S>, w: &S) -> Option<Act> {
        let mut act = act;
        drop_after(&mut act);
        let mut a = Act {
            git: act.0.b.starts_with(b"git "),
            ..Act::default()
        };
        let mut rem: Vec<Option<S>> = Vec::new();
        let mut from: Option<S> = None;
        if a.git {
            // a quote, an escape or a variable stays in a word here, so plain_push refuses it
            let c = act.split(" && ", "");
            for x in &c {
                let p = plain_push(&x.fields(b' '))?;
                if c.len() > 1 && p.to.is_empty() {
                    return None;
                }
                rem.push(p.remote);
                for b in p.to {
                    if b.m(r"\A$TAG\z", "") && !t.contains_key(&b) {
                        a.tags.push(b);
                    } else {
                        a.to.push(b);
                    }
                }
                a.src.extend(p.from);
            }
            if !a.tags.is_empty() {
                if a.to.is_empty() {
                    return None;
                }
                a.acts.insert("tag");
            }
            a.acts.insert("push");
        } else if act.sub(
            r"\A(?:commit(?: $WORK)?(?:,| and)(?: then)? )?push\b",
            "i",
            "",
        ) {
            a.acts.insert("push");
            from = self.pushed(act, w, &mut a, &mut rem)?;
        } else {
            a.acts.insert("merge");
            from = self.merged(act, w, &mut a, &mut rem)?;
        }
        if !a.git {
            for b in &mut a.to {
                b.gsub(r"\A$HEADS|(?<=.) branch\z", "", "");
                if let Some((r, end)) = b.cap(r"\A($RM)/", "").map(|c| (c.s(1), c.end())) {
                    *b = b.rest(end);
                    rem.push(Some(r));
                } else if let Some(x) = b.cap(r"\A[^/]+/(.+)\z", "").map(|c| c.s(1))
                    && self.is(names, &x)
                    && !self.ref_names().contains(b)
                {
                    // "heroku/main": an unknown remote, unless it is a branch here
                    return None;
                }
            }
        }
        let from = from.unwrap_or_default().with_all("[()]|:(?= )", "", "");
        for x in from.split(", | (?:->|→) | ", "") {
            if x.m("$PART", "") {
                continue;
            }
            if let Some(c) = x.cap(r"\A[!#]?([0-9]{1,6})\z", "") {
                a.ids.push(c.s(1).num());
                continue;
            }
            let sha = x.m(r"\A$SHA\z", "");
            if !sha && !t.contains_key(&x) && !self.is(names, &x) && !self.branch_word(&x) {
                return None;
            }
            if !sha {
                a.src.push(x.with(r"\A$RM/", "", ""));
            }
            a.named = true;
        }
        a.rem = rem.into_iter().flatten().collect();
        Some(a)
    }

    /// The rest of a push behind its verb: the branch it comes from, when it names one.
    fn pushed(
        &self,
        mut act: S,
        w: &S,
        a: &mut Act,
        rem: &mut Vec<Option<S>>,
    ) -> Option<Option<S>> {
        let beside = act.cap(
            r"\A((?:(?:, and |, | and |\/)(?:tag|release))+)(?= |\z)",
            "",
        );
        if let Some((l, end)) = beside.map(|c| (c.s(1), c.end())) {
            act = act.rest(end);
            a.tags.push(S::default());
            for x in l.all("tag|release", "") {
                a.acts.insert(act_name(&x.s(0)));
            }
            // "push, tag and release 0.1.13"
            let named = act
                .cap(r"\A ($TAG)(?= to |\z)", "")
                .map(|c| (c.s(1), c.end()));
            if let Some((n, end)) = named {
                act = act.rest(end);
                a.tags.push(n);
            }
        }
        let tag = act.cap(
            r"(?:, and|,| and)(?: then)?(?: push)?(?: the)? tag(?: it| ($TAG))?((?:, and|,| and) release(?: it)?)?\z",
            "",
        );
        if let Some((n, release, at)) = tag.map(|c| (c.s(1), c.o(2).is_some(), c.start())) {
            act = act.upto(at);
            a.tags.push(n);
            a.acts.insert("tag");
            if release {
                a.acts.insert("release");
            }
        }
        let mr = act.sub(r"$OPEN_MR\z", "", "");
        if mr {
            a.acts.insert("mr");
        }
        let place = |p: &str| re(p, "", &[w]);
        let mut from = None;
        let list;
        if let Some(c) = act.cap(r"\A(?: $WORK)?(?: to ($RM))?\z", "") {
            rem.push(c.o(1));
            return (!mr).then_some(None);
        } else if let Some(c) = act.cap(
            &place(r"\A(?: (?:$WORK|(?:commit )?$SHA))? to {}(?:($RM) )?($BRANCHES)(?: (?:on|at) ($RM))?\z"),
            "",
        ) {
            list = c.s(2);
            rem.extend([c.o(1), c.o(3)]);
        } else if let Some(c) = act.cap(r"\A (?:($RM) )?($BRANCHES)(?: to ($RM))?\z", "") {
            list = c.s(2);
            rem.extend([c.o(1), c.o(3)]);
        } else {
            let p = place(r"\A $HEADS($NAME)(?: branch)? to {}(?:($RM) )?($BRANCHES)(?: (?:on|at) ($RM))?\z");
            let c = act.cap(&p, "")?;
            let f = c.s(1);
            list = c.s(3);
            rem.extend([c.o(2), c.o(4)]);
            if f != "HEAD" && f.m("$PART", "") {
                return None;
            }
            from = Some(f);
        }
        a.to = list.split(", and | and |, ", "");
        Some(from)
    }

    /// A merge: what is merged, when it is named.
    fn merged(
        &self,
        mut act: S,
        w: &S,
        a: &mut Act,
        rem: &mut Vec<Option<S>>,
    ) -> Option<Option<S>> {
        // the branch merged into is pushed too when the line says so
        let mut pushed = None;
        let c = act.cap(
            r"(?:,| and)(?: then)? push(?: it)?(?: to)?(?: (?:($RM)(?:[ /]|\z))?($NAME)?)?(?: to ($RM))?\z",
            "",
        );
        if let Some((l, at)) = c.map(|c| ([c.o(1), c.o(2), c.o(3)], c.start())) {
            act = act.upto(at);
            a.acts.insert("push");
            let [r1, p, r2] = l;
            pushed = p;
            rem.extend([r1, r2]);
        }
        act.sub(r" --(?:no-ff|ff-only|squash)\z", "", "");
        let into = re(
            r"\A(?:$MERGE(?: (.+?))? (?:in)?to|(?:ff|fast-forward) (.+?) into) {}(?:($RM) )?($BRANCH)\z",
            "i",
            &[w],
        );
        let (from, to);
        if let Some(c) = act.cap(&into, "") {
            from = c.o(1).or_else(|| c.o(2));
            to = c.o(4);
            rem.push(c.o(3));
        } else if let Some(c) = act.cap(r"\A(?:ff|fast-forward) ($BRANCH)(?: to ($NAME))?\z", "i") {
            to = c.o(1);
            from = c.o(2);
        } else {
            from = act.cap(r"\A$MERGE(?: (.+))?\z", "i")?.o(1);
            to = None;
        }
        if let Some(p) = pushed {
            let b = to.clone().unwrap_or_default();
            let b = b.with(r"\A$HEADS(?:$RM/)?", "", "");
            if p != b.with(r" branch\z", "", "") {
                return None;
            }
        }
        a.to = to.into_iter().collect();
        Some(from)
    }

    /// approvals::_merge_into_named.
    fn merge_into_named(&self, act: &S) -> bool {
        let p = r#"\binto[ \t]+(?:the[ \t]+)?(?:branch[ \t]+)?[`'"]?([^\s`'",;)]+)"#;
        let w = act.firsts(p, "i");
        w.iter()
            .any(|w| self.branch_word(&w.with(r"[.:!?]+\z", "", "")))
    }

    /// approvals::_push_named.
    fn push_named(&self, e: &Entry) -> bool {
        let all = || e.targets.iter().chain([&e.action]);
        if all().any(|t| t.m("$PUSH_TAG", "")) {
            return false;
        }
        for t in all() {
            let id = t.with(r"\s+@\s.*\z", "s", "");
            let w = id.firsts(r#"\bbranch[ \t]+[`'"]?([^\s`'",;)]+)"#, "i");
            if w.iter().any(|w| self.branch_word(w)) {
                return true;
            }
        }
        let mut git = false;
        for seg in e.action.split(r"&&|\|\||[;|\n]", "") {
            let Some(rest) = seg.cap(r"\bgit\b.*?\bpush\b(.*)\z", "s").map(|c| c.s(1)) else {
                continue;
            };
            if rest.m(r"[\$`]", "") {
                return false;
            }
            git = true;
            let w = rest.split(r"\s+", "").into_iter();
            let w = w.map(|x| x.with_all(r#"\A[`'"]+|[`'".,)]+\z"#, "", ""));
            let mut w = w.filter(|x| !x.is_empty());
            let mut remote = false;
            while let Some(x) = w.next() {
                if x.0.b.starts_with(b"-") {
                    if x.m(r"\A(?:-o|--push-option|--repo|--receive-pack|--exec)\z", "") {
                        w.next();
                    }
                } else if !remote {
                    remote = true;
                } else {
                    let sides = x.with(r"\A\+", "", "").fields(b':');
                    if sides.iter().any(|b| self.branch_word(b)) {
                        return true;
                    }
                }
            }
        }
        if git {
            return false;
        }
        let w = e.action.split(r"\s+", "").into_iter();
        let w = w.map(|x| x.with_all(r#"\A[`'"(]+|[`'".,;:!?)]+\z"#, "", ""));
        let w: Vec<S> = w.collect();
        (0..w.len()).any(|i| {
            w[i].m(r"\A(?:force-?)?push(?:ed|es|ing)?\z", "i")
                && w[i + 1..]
                    .iter()
                    .find(|x| !x.m("$PUSH_FILLER", ""))
                    .is_some_and(|x| self.branch_word(x))
        })
    }

    /// approvals::_listed: the words, or the question they answer, name a branch of the user's
    /// `protected_branches` for a push or a merge whose record leaves it out.
    pub fn listed(&self, action: &S, targets: &S, words: &S, text: &S) -> bool {
        if !action.m(
            r"\b(?:push|merg|land|integrate|ff\b|fast-forward|squash)",
            "i",
        ) {
            return false;
        }
        if self.no_user_branches() {
            return false;
        }
        let all: Vec<S> = sentences(text).into_iter().map(|x| x.1).collect();
        let ask = all.iter().rev().find(|x| x.m(r"[?\x{ff1f}]", ""));
        let said = match ask {
            Some(a) => std::slice::from_ref(a),
            None => &all[..],
        };
        let record = cat(&[action, &s(" "), targets]);
        for x in std::iter::once(&chars(words)).chain(said) {
            for w in x.split(r#"[\s`'"*,;()\[\]<>|]+"#, "") {
                let w = w.with_all(r"\A[^\w.~\/]+|[^\w]+\z", "", "");
                if !w.m(r"\w", "") {
                    continue;
                }
                let rest = w.cap(r"\A[^/]+/(.+)\z", "").map(|c| c.s(1));
                for n in std::iter::once(w.clone()).chain(rest) {
                    if self.protected_user(&n) && !record.has(&n) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// approvals::_verbs_of.
    pub fn verbs_of(&self, e: &Entry) -> Vec<S> {
        let mut act = plain_words(&e.action);
        act.sub(" · .*", "", "");
        drop_after(&mut act);
        let t = e.targets_text.firsts(r"([\w./-]+)", "");
        let t = t.iter().filter(|x| !x.m(r"\Atags?\z", "i")).map(S::lc);
        let t: BTreeSet<S> = t.collect();
        let mut v: Vec<S> = Vec::new();
        for c in act.split(r"\s*(?:&&|\|\||[;,|])\s*|\s+(?:and|then)\s+", "") {
            let w = c.fields(b' ').into_iter();
            let w: Vec<S> = w.filter(|x| !x.0.b.starts_with(b"-")).collect();
            let mut w = &w[..];
            if w.first().is_some_and(|x| among(x, "git gh glab")) {
                w = &w[1..];
                while w.len() > 1 && among(&w[0], "pr mr release and then") {
                    w = &w[1..];
                }
            }
            while w.first().is_some_and(|x| among(x, "and then")) {
                w = &w[1..];
            }
            let w = w.first().map(S::lc).unwrap_or_default();
            if !w.m(r"\A[^\W\d_]+(?:-[^\W\d_]+)*\z", "")
                || among(&w, SMALL)
                || !v.is_empty() && t.contains(&w)
            {
                continue;
            }
            let parts = w.with(r"\A(?:squash|ff)-", "", "").fields(b'-');
            let parts: Vec<S> = parts.iter().map(stem).collect();
            v.push(join("-", &parts));
        }
        // an act that only prepares or looks, beside another one, need not have been asked for
        let looks = |x: &S| {
            x.m(
                r"\A(?:prepar|draft|check|verify|review|list|show|read)\z",
                "",
            )
        };
        if v.iter().any(|x| !looks(x)) {
            v.retain(|x| !looks(x));
        }
        v
    }

    /// approvals::_names.
    pub fn names(&self, x: &S) -> Names {
        let mut n = Names::default();
        let ids = x.firsts(
            r"(?:(?<![\w!])[!#]|\b(?:MRs?|PRs?|merge requests?|pull requests?) [!#]?|merge_requests\/|\/pull\/)([0-9]{1,6})\b",
            "i",
        );
        n.mr.extend(ids.iter().map(|x| id_key(x.num())));
        let w = x.split(r#"[\s`'"*,;()\[\]<>|]+"#, "").into_iter();
        let w = w.map(|x| x.with_all(r"\A[^\w.~\/]+|[^\w]+\z", "", ""));
        let w: Vec<S> = w.collect();
        for (i, x) in w.iter().enumerate() {
            if x.is_empty() || holds(&x.0.b, b"://") || !x.m(r"\A\w[\w./-]*\z", "") {
                continue;
            }
            if self.repo().slug.contains_key(&x.lc()) {
                n.repo.insert(x.lc());
                continue;
            }
            if x.m(r"\A(?:origin|upstream|fork)\z", "i") {
                n.remote.insert(x.lc());
                continue;
            }
            let mut x = x.clone();
            if let Some((r, end)) = x.cap(r"\A($RM)/(?=.)", "").map(|c| (c.s(1), c.end())) {
                n.remote.insert(r.lc());
                x = x.rest(end);
            }
            let none = S::default();
            let before = if i > 0 { &w[i - 1] } else { &none };
            let by = cat(&[before, &s(" "), w.get(i + 1).unwrap_or(&none)]).lc();
            if x.m(r"\A(?:releases?|stable)\z", "i")
                && !by.m(r"\A(?:to|into|onto|branch)\b|\bbranch\z", "")
            {
                continue;
            }
            if self.is_shipped(&x) || self.branch_word(&x) {
                n.branch.insert(x);
            }
        }
        n
    }

    /// approvals::_fits.
    pub fn fits(&self, e: &Entry, verbs: &[S], text: &S) -> bool {
        if verbs.is_empty() {
            return false;
        }
        let w = asked(text);
        let all = |v: &S| v.fields(b'-').iter().all(|p| w.contains(p));
        verbs.iter().all(all) && self.same_target(e, text)
    }

    /// approvals::_says: `act`, `open` or ''.
    pub fn says(&self, e: &Entry, verbs: &[S], quote: &S) -> &'static str {
        // shipping a version is releasing it
        let one = |x: &S| {
            if among(x, "ship publish") {
                s("releas")
            } else {
                x.clone()
            }
        };
        let w: BTreeSet<S> = asked(quote).iter().map(one).collect();
        if w.is_empty() || !self.same_target(e, quote) {
            return "";
        }
        let told = |v: &S| v.fields(b'-').iter().all(|p| w.contains(&one(p)));
        if verbs.iter().any(told) {
            "act"
        } else {
            "open"
        }
    }

    /// approvals::_same_target.
    pub fn same_target(&self, e: &Entry, text: &S) -> bool {
        let said = self.names(text);
        if said.is_empty() {
            return true;
        }
        let mut t = self.names(if e.targets_text.is_empty() {
            &e.action
        } else {
            &e.targets_text
        });
        // merge requests as targets: the branch they go into stands in the action
        if t.branch.is_empty()
            && let Some(c) = e.action.cap(r"\b(?:in)?to (.+)", "i")
        {
            t.branch = self.names(&c.s(1)).branch;
        }
        if t.branch.is_empty() && t.mr.is_empty() && t.repo.is_empty() {
            return true;
        }
        if t.remote.is_empty() {
            t.remote = self.names(&e.action).remote;
        }
        if t.remote.is_empty() {
            t.remote.insert(s("origin"));
        }
        if !said.branch.is_empty()
            && t.branch
                .iter()
                .any(|b| self.is_shipped(b) && !said.branch.contains(b))
        {
            return false;
        }
        // each kind the text names must agree: Perl's look for a name makes the target's kind when it has
        // none, so the test for one behind it is always true
        let same = |a: &BTreeSet<S>, b: &BTreeSet<S>| a.is_empty() || !a.is_disjoint(b);
        same(&said.branch, &t.branch)
            && same(&said.mr, &t.mr)
            && same(&said.repo, &t.repo)
            && same(&said.remote, &t.remote)
    }

    /// approvals::_covers.
    pub fn covers(&self, r: &Act, o: &Ordinary) -> bool {
        let shipped = r.acts.contains("ship") && o.acts.contains("release");
        if !o.acts.iter().all(|a| r.acts.contains(a) || shipped) {
            return false;
        }
        if r.to.iter().any(|b| !o.to.contains(b)) {
            return false;
        }
        let to: BTreeSet<&S> = o.to.iter().collect();
        if r.to.is_empty() {
            if to.len() > 1 && !r.all {
                return false;
            }
        } else if to.iter().any(|b| !r.to.contains(b)) {
            return false;
        }
        if r.src.iter().any(|b| !o.src.contains(b) && !to.contains(b)) {
            return false;
        }
        // a yes to more merge requests or tags than the record holds covers the record, never one to fewer
        let ids: BTreeSet<S> = r.ids.iter().map(|n| id_key(*n)).collect();
        if !ids.is_empty() && (o.ids.is_empty() || !o.ids.is_subset(&ids)) {
            return false;
        }
        let rg: BTreeSet<S> = r.tags.iter().filter(|t| !t.is_empty()).cloned().collect();
        let tagged = |t: &S| {
            if *t == "vX.Y.Z" {
                rg.iter().any(|x| tag_among(x, &o.tag))
            } else {
                tag_among(t, &rg)
            }
        };
        if !rg.is_empty() && !o.tag.iter().all(tagged) {
            return false;
        }
        // "GitHub" is the remote there, when no remote has that name
        let repo = self.repo();
        let known = |x: &S| {
            let x = x.lc();
            let host = repo.host.get(&x).filter(|_| !repo.remote.contains(&x));
            host.cloned().unwrap_or(x)
        };
        let to = known(&o.remote);
        if r.rem.iter().any(|x| known(x) != to) {
            return false;
        }
        !r.rem.is_empty()
            || to == "origin"
            || to == "."
            || repo.remote.len() == 1 && repo.remote.contains(&to)
    }

    /// approvals::_words_carry.
    pub fn words_carry(&self, e: &Entry) -> bool {
        let c = self.classes(e);
        c.gate.is_none() && !c.loose
    }
}
