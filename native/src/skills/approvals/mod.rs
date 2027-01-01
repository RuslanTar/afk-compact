//! approvals: plugin/helper/lib/skills/approvals.pm, the part `measure --compact --copy` reaches (R2):
//! which approvals a compaction summary records may still be used, checked against the user's own words in
//! this session's transcript. Whatever is not recognised asks the user again.
//!
//! - `summary`: the summary's lines read into records, and the lines and the row the check gives;
//! - `acts`, `prod`: what an action does, its gate, and what a text names;
//! - `words`, `answers`: the user's words, and a record held against them;
//! - `denied`: actions a refused call covers.
//!
//! **Fail closed.** A pattern that cannot be run ([`crate::skills::perl::failed`]) makes the whole check
//! answer "could not be checked", as an error of Perl's does; nothing of it is printed as approved.
//! So does what cannot be told: a git call that did not end by itself, a dialog with two results in one
//! row. publish and `measure <handoff>` go on after such a git call: each approval whose check asked for the
//! lost answer counts as unchecked or stays context only, and no other one ([`super::perl::losing`]).
//! A transcript that cannot be read to its end for refused calls makes every approval ask that no
//! refusal found covers.
//!
//! **A section that is not read.** Where the Approvals section of a summary, a handoff or a draft holds, in any of
//! its lines, a character that folds to several letters ([`S::unread`]; `\u{df}` alone is matched as Perl does), no
//! approval of it stands. Perl's `/i` may find a word there that this side does not (a hold, a condition, a use),
//! or the other way round, and any line may be about any approval. That is asked once, of the whole text, before
//! a line is classified; the lines are then read and checked as Perl does, and the doubt takes each yes away and
//! adds nothing else: an approval that would stand is listed as one to ask for again, [`UNREAD`] its reason; what
//! fails, is refused, a gate or used is told as ever. A file of the own chain with such a section lends nothing.
//! Outside the section of a summary only an approval's own line counts.
//!
//! Texts from elsewhere are asked where they come in: an answer with what it answers (quotes.rs `Scan::unread`), all
//! later ones (`settle`), a refused call that matched nothing (`denied`). What would come in another way (a branch
//! or a remote so named) ends at [`Strict`], which an [`Ap`] holds: a pattern under `/i` that meets such a
//! character fails as one that cannot be run.

pub mod acts;
pub mod answers;
pub mod carry;
pub mod denied;
pub mod handoff;
pub mod lint;
pub mod moved;
pub mod past;
pub mod prod;
pub mod records;
pub mod summary;
pub mod testcall;
pub mod words;

use super::perl::{Re, S, Strict, losing, lost};
use super::quotes::Given;
use super::spec;
use crate::corelib::rc::RunCtx;
use crate::corelib::settings_rules;
use crate::jsonc::PStr;
use std::cell::{OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

pub use summary::{Row, checked_lines};

/// An approval a summary records, or the act read from the user's words for one. The fields behind
/// `standing` are the check's own; approvals.pm's comments on `_heard_act` and `_settle` say what each holds.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub id: S,
    pub quote: S,
    pub action: S,
    pub targets: Vec<S>,
    pub targets_text: S,
    pub scope: S,
    pub used: bool,
    pub standing: bool,
    /// All that stands behind the words on the record's line, and what stands before its id.
    pub rest: Option<S>,
    pub pre: Option<S>,
    /// No known form reads the line.
    pub unread: bool,
    /// The act is read from the user's words and the question they answer.
    pub heard: bool,
    pub record: Option<Rc<Entry>>,
    /// The words alone were found.
    pub words: bool,
    pub conds: Vec<S>,
    pub notes: Vec<S>,
    pub adds: Vec<S>,
    pub also: Vec<S>,
    pub later: Vec<S>,
    pub seen: Option<S>,
    pub origin: Option<&'static str>,
    /// Why it asks, when a rule of the check is the reason.
    pub asks: Option<String>,
}

/// Why an approval asks that rests on a text that is not read.
pub(crate) const UNREAD: &str = "a text about it holds a character that is not read";

/// Why one asks that a refused call may cover.
pub(crate) const CALLS: &str = "the calls refused in this session could not all be read";

/// An answer that holds a record's words and counts for it.
pub type Hit = Given;

/// A line that tells of a used approval and is no record.
#[derive(Clone, Debug)]
pub struct Spent {
    pub id: S,
    pub rest: S,
}

/// One check: the run context, the folder the session works in, the spec's patterns, and what was asked of
/// git and read before.
pub struct Ap<'a> {
    rc: RefCell<&'a mut RunCtx>,
    /// Bytes for a summary's approvals (cmd/measure.pl's getcwd), characters for a handoff's
    /// (`skills::util::cwd`): what a word beside it names differs in a folder whose name is not ASCII.
    cwd: PStr,
    outward: Vec<(S, Rc<Re>)>,
    gates: BTreeSet<S>,
    /// `protected_branch_re`, `readonly_cmd_re`, `standing_words_re`, `carry.tag_re`.
    pre: Option<Rc<Re>>,
    readonly: Option<Rc<Re>>,
    standing: Option<Rc<Re>>,
    tag: Option<Rc<Re>>,
    git: Rc<Asked>,
    heard: RefCell<HashMap<Vec<u8>, Option<Rc<answers::Heard>>>>,
    granted: RefCell<HashMap<Vec<u8>, bool>>,
    lines: RefCell<HashMap<Vec<u8>, Rc<answers::Fields>>>,
    strict: RefCell<Option<Strict>>,
}

/// What git told, asked for once. A lost answer is noted at every reading of it, so that each approval
/// that rests on it is known.
struct Told<T>(OnceCell<(T, bool)>);

impl<T> Default for Told<T> {
    fn default() -> Told<T> {
        Told(OnceCell::new())
    }
}

impl<T> Told<T> {
    fn get(&self, ask: impl FnOnce() -> T) -> &T {
        let (told, gone) = self.0.get_or_init(|| losing(ask));
        if *gone {
            lost("an answer of git's");
        }
        told
    }
}

/// What a call asked git of its folder, for all its checks (`%REPO`, `%REF_NAMES`, `%DEFAULT_BRANCHES`; Perl
/// keeps them by folder, a call here has one).
#[derive(Default)]
pub struct Asked {
    repo: Told<acts::Repo>,
    refs: Told<BTreeSet<S>>,
    defaults: Told<BTreeSet<S>>,
}

impl<'a> Ap<'a> {
    pub fn new(rc: &'a mut RunCtx, cwd: PStr) -> Ap<'a> {
        Ap::sharing(rc, cwd, Rc::default())
    }

    /// A check of a call that made others in the same folder.
    pub fn sharing(rc: &'a mut RunCtx, cwd: PStr, git: Rc<Asked>) -> Ap<'a> {
        let doc = rc.spec.as_ref().ok();
        let re = |key: &str| spec::regex_at(doc, key);
        Ap {
            cwd,
            outward: spec::outward_classes(doc),
            gates: spec::strings(doc, "explicit_gate_classes")
                .into_iter()
                .collect(),
            pre: re("protected_branch_re"),
            readonly: re("readonly_cmd_re"),
            standing: re("standing_words_re"),
            tag: re("carry.tag_re"),
            git,
            heard: RefCell::default(),
            granted: RefCell::default(),
            lines: RefCell::default(),
            strict: RefCell::new(Some(Strict::new())),
            rc: RefCell::new(rc),
        }
    }

    /// Whether an approval that was found carries in no reading: a gate, or a used one that is not standing (one
    /// whose line says so may be by words that are not read). [`summary::report`] tells the first and leaves out the second, as in Perl, so no doubt is added.
    fn never(&self, e: &Entry) -> bool {
        let c = self.classes(e);
        let stands = e.standing || e.quote.unread() && e.scope.m(r"\Astanding\b", "");
        c.gate.is_some() || e.words && c.loose || e.used && !stands
    }

    /// The section is not read, so nothing found from here on lets an approval stand: patterns run on any text.
    fn nothing_stands(&self) {
        self.strict.take();
    }

    /// `settings::prod_class($text, skills::core::prod())` names a class.
    fn prod_class(&self, text: &S) -> bool {
        settings_rules::core_prod_class(&mut self.rc.borrow_mut(), &text.0).is_some()
    }

    /// `skills::core::protected_user($name, ...)` names an entry of the user's `protected_branches`.
    fn protected_user(&self, name: &S) -> bool {
        settings_rules::protected_user(&mut self.rc.borrow_mut(), &name.0).is_some()
    }

    fn no_user_branches(&self) -> bool {
        self.rc.borrow().protected.globs.is_empty()
    }
}

/// The lines as the caller prints them.
fn printed(l: Vec<S>) -> Vec<PStr> {
    l.into_iter().map(|x| x.0).collect()
}
