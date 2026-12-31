//! watch/rows: one transcript row's facts (plugin/helper/lib/watch/rows.pm), read by key and never by
//! place. Texts are read in memory to find a class and dropped; what stays is ids, counts and classes.
//!
//! Left out are the facts of rows.pm that no reader asks for: a task's status and output file, a hook
//! context's event, a summary's length.

use super::ctx::Ctx;
use super::io;
use super::spec::{Class, Lit, Re, Spec, lit};
use crate::corelib::rc::RunCtx;
use crate::corelib::settings_rules::{self, Protected};
use crate::corelib::{push_words, transcript_person, util};
use crate::jsonc::{PStr, Val};
use crate::plat::fs;
use crate::rx::Hay;
use crate::sha;
use std::io::{Read, Seek, SeekFrom};

/// How a summary row's text starts.
pub const SUMMARY_HEAD: &[u8] = b"This session is being continued from a previous conversation";
/// The words every handoff-turn submit of the plugin carries.
const HT_SUBMIT: &[u8] = b", so the plugin asks for a handoff while the context is still here.";
/// Claude Code's own reasons for a cache miss.
const MISS_KNOWN: [&str; 6] = [
    "model_changed",
    "system_changed",
    "tools_changed",
    "messages_changed",
    "previous_message_not_found",
    "unavailable",
];

static READONLY: Lit = Lit::new(|| {
    lit(
        "",
        concat!(
            r"\A\s*(?:git\s+(?:status|log|diff|show|rev-parse|branch)\b",
            r"|ls\b|rg\b|head\b|tail\b|wc\b|date\b)"
        ),
    )
});
static OP: Lit = Lit::new(|| lit("", r"\A[^\n]*\[([a-z]-[0-9A-Za-z]{1,64})\][ \t]*(?:\n|\z)"));
static ALL_BRANCHES: Lit = Lit::new(|| lit("", r"\A--(?:all?|b[a-z]*|m[a-z]*)\z|\*"));
static CLOSING: Lit = Lit::new(|| lit("", r"[)}]+\z"));

/// What a row is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    Boundary,
    ApiError,
    TaskStatus,
    HookContext,
    /// The nudge the plugin's hook adds after a tool call.
    Nudge,
    Attachment,
    ToolResult,
    Summary,
    /// A plugin's prompt: this one's, or another's.
    Continue,
    PluginPrompt,
    Meta,
    Prompt,
    Assistant,
    #[default]
    Other,
}

/// One tool call.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Call {
    pub id: Field,
    pub name: Vec<u8>,
    /// The outward classes of the command or of an MCP tool's name.
    pub outward: Vec<Vec<u8>>,
    /// It pushes to a protected branch, and where to (hashed) when every push of it is ordinary.
    pub protected: bool,
    pub push_to: Vec<String>,
    pub readonly: bool,
    pub heal: bool,
    pub progress: bool,
    pub stop_id: Option<Vec<u8>>,
    pub ask: bool,
    pub mcp: bool,
}

/// A value of a row as it came; null when it has none.
#[derive(Clone, Debug, PartialEq)]
pub struct Field(pub Val);

impl Default for Field {
    fn default() -> Field {
        Field(Val::Null)
    }
}

impl Field {
    fn at(v: &Val, key: &str) -> Field {
        Field(v.get(key).cloned().unwrap_or(Val::Null))
    }

    pub fn defined(&self) -> bool {
        !matches!(self.0, Val::Null)
    }

    /// `"$v"`, empty for null.
    pub fn text(&self) -> Vec<u8> {
        io::text_of(&self.0)
    }
}

/// One tool result.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolResult {
    pub id: Field,
    pub is_error: bool,
    pub timed_out: bool,
}

/// An answer's cache tokens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub read: i64,
    pub creation: i64,
    pub input: i64,
}

/// A row's facts. A field that its kind has not stays empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub kind: Kind,
    pub uuid: Field,
    pub ts: Option<f64>,
    pub sid: Field,
    // a boundary
    pub trigger: Field,
    pub pre: Field,
    pub post: Field,
    pub duration_ms: Field,
    pub dropped: Field,
    pub version: Field,
    pub precomputed: bool,
    pub preserved_segment: bool,
    /// An API error's class.
    pub error_class: &'static str,
    // a task's status row
    pub task_id: Field,
    pub task_type: Field,
    /// The owner's own typing (a prompt, or one queued while a turn ran).
    pub person: bool,
    // tool results; a background workflow's task and run
    pub results: Vec<ToolResult>,
    pub wf_task: Option<(Vec<u8>, Vec<u8>)>,
    // a summary
    pub is_compact_summary: bool,
    pub visible_only: bool,
    // a continue: it reads as a handoff-turn submit; the operation it names
    pub ht_submit: bool,
    pub op: Option<Vec<u8>>,
    // a prompt that calls the resume command
    pub resume_invocation: bool,
    pub resume_args: bool,
    // an assistant's line
    pub text_only: bool,
    pub calls: Vec<Call>,
    pub usage: Option<Usage>,
    pub msg_id: Option<Vec<u8>>,
    pub side: bool,
    pub miss_reason: &'static str,
    pub missed_tokens: Option<i64>,
}

// ------------------------------------------------------------------ protected branches

/// Whether a branch, lower-cased, is one of the user's.
type Names<'a> = Box<dyn FnMut(&[u8]) -> bool + 'a>;

/// Which branches a push may not go to unasked: the spec's `protected_branch_re`, and the user's
/// `protected_branches` beside it.
pub struct Guard<'a> {
    re: Option<Re>,
    /// Whether the user has any entry.
    any: bool,
    user: Names<'a>,
}

impl<'a> Guard<'a> {
    /// No check at all.
    pub fn none() -> Guard<'static> {
        Guard {
            re: None,
            any: false,
            user: Box::new(|_| false),
        }
    }

    /// The run's own: an entry that is stopped at its time limit counts as protected
    /// (settings::protected_user).
    pub fn of_run(spec: &Spec, rc: &'a mut RunCtx) -> Guard<'a> {
        Guard {
            re: spec.pattern("protected_branch_re"),
            any: !rc.protected.globs.is_empty(),
            user: Box::new(|name| settings_rules::protected_user(rc, &PStr::bytes(name)).is_some()),
        }
    }

    /// The setting's entries matched here, without a run.
    pub fn of_value(spec: &Spec, value: &[u8]) -> Guard<'static> {
        let own: Protected = settings_rules::protected(&io::bstr(value));
        Guard {
            re: spec.pattern("protected_branch_re"),
            any: !own.globs.is_empty(),
            user: Box::new(move |name| {
                let name = PStr::bytes(name);
                let h = Hay::new(&name);
                // no answer counts as protected
                own.globs.iter().any(|g| g.rx.is_match(&h).unwrap_or(true))
            }),
        }
    }

    fn on(&self) -> bool {
        self.re.is_some() || self.any
    }

    /// rows.pm `_protected_name`.
    fn holds(&mut self, name: &[u8]) -> bool {
        let n = name.to_ascii_lowercase();
        self.re.as_ref().is_some_and(|re| re.is(&n)) || (self.any && (self.user)(&n))
    }

    /// rows.pm `push_protected`: a git push in the command names a protected branch, or every branch.
    /// One that names none goes to a branch the transcript does not show: false.
    pub fn push_protected(&mut self, cmd: &[u8]) -> bool {
        if !self.on() {
            return false;
        }
        // quotes and backslashes go first, as the shell would take them
        let mut c = Vec::with_capacity(cmd.len());
        let mut it = cmd.iter();
        while let Some(&b) = it.next() {
            match b {
                b'\\' => c.push(it.next().copied().unwrap_or(b'\\')),
                b => c.push(b),
            }
        }
        c.retain(|b| !matches!(b, b'"' | b'\''));
        for seg in c.split(|b| matches!(b, b'|' | b'&' | b';' | b'\n')) {
            let w: Vec<&[u8]> = seg
                .split(|b| io::space(*b))
                .filter(|w| !w.is_empty())
                .collect();
            let Some(git) = w.iter().position(|w| w.eq_ignore_ascii_case(b"git")) else {
                continue;
            };
            let Some(push) = w[git + 1..].iter().position(|w| *w == b"push") else {
                continue;
            };
            let args = &w[git + push + 2..];
            if args.iter().any(|a| ALL_BRANCHES.is(a)) {
                return true;
            }
            let refs = args.iter().filter(|a| !a.starts_with(b"-")).skip(1);
            for r in refs {
                let d = match r.iter().position(|b| *b == b':') {
                    Some(i) => &r[i + 1..],
                    None => r,
                };
                let d = d.strip_prefix(b"+").unwrap_or(d);
                let d = d.strip_prefix(b"refs/heads/").unwrap_or(d);
                let d = CLOSING.cut(d);
                if !d.is_empty() && self.holds(&d) {
                    return true;
                }
            }
        }
        false
    }
}

// ------------------------------------------------------------------ rows

/// Reads rows for one plugin name, one set of outward classes and one guard.
pub struct Reader<'a> {
    brand: Vec<u8>,
    outward: Vec<Class>,
    guard: Guard<'a>,
    heal: Re,
    own_read: Re,
}

fn quoted(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len() * 2);
    for c in b {
        if !(c.is_ascii_alphanumeric() || *c == b'_') {
            out.push(b'\\');
        }
        out.push(*c);
    }
    out
}

/// `defined $v->{key} ? .. : ..`.
fn defined<'a>(v: &'a Val, key: &str) -> Option<&'a Val> {
    v.get(key).filter(|v| !matches!(v, Val::Null))
}

fn hash_at<'a>(v: &'a Val, key: &str) -> Option<&'a Val> {
    v.get(key).filter(|v| util::is_hash(v))
}

fn is(v: &Val, key: &str, word: &str) -> bool {
    io::word_at(v, key) == word.as_bytes()
}

fn on(v: &Val, key: &str) -> bool {
    util::truthy(v.get(key))
}

fn has(text: &[u8], part: &[u8]) -> bool {
    io::find(text, part).is_some()
}

fn has_i(text: &[u8], part: &str) -> bool {
    has(&text.to_ascii_lowercase(), part.as_bytes())
}

/// A word of these characters, 1 to `max` long.
fn is_word(b: &[u8], more: &[u8], max: usize) -> bool {
    (1..=max).contains(&b.len())
        && b.iter()
            .all(|c| c.is_ascii_alphanumeric() || more.contains(c))
}

fn word_of(v: Option<&Val>, more: &[u8], max: usize) -> Option<Vec<u8>> {
    let p = v.and_then(util::plain)?.b;
    is_word(&p, more, max).then_some(p)
}

/// rows.pm `_text_of`: a content's text.
fn text_of(content: Option<&Val>) -> Vec<u8> {
    let mut t = Vec::new();
    match content {
        Some(Val::Arr(l)) => {
            for c in l {
                match c {
                    Val::Map(_) if is(c, "type", "text") => t.extend(io::word_at(c, "text")),
                    Val::Map(_) | Val::Arr(_) => {}
                    c => t.extend(io::text_of(c)),
                }
            }
        }
        Some(v) => t.extend(util::plain(v).map_or_else(Vec::new, |p| p.b)),
        None => {}
    }
    t
}

fn items(v: Option<&Val>) -> &[Val] {
    match v {
        Some(Val::Arr(l)) => l,
        _ => &[],
    }
}

fn is_typed(v: &&Val, kind: &str) -> bool {
    util::is_hash(v) && is(v, "type", kind)
}

impl<'a> Reader<'a> {
    pub fn new(brand: &[u8], outward: Vec<Class>, guard: Guard<'a>) -> Reader<'a> {
        let store = util::join(&[&quoted(brand), br"\-store"]);
        let re = |end: &[u8]| {
            let src = util::join(&[br"(?:\A|[\s\/])", &store, br"\s+", end, br"\b"]);
            Re::new(&src, "").expect("a quoted name")
        };
        Reader {
            brand: brand.to_vec(),
            outward,
            guard,
            heal: re(b"heal-check"),
            own_read: re(b"(?:locate|measure|verify|inventory)"),
        }
    }

    /// rows.pm `bash_classes`.
    fn classes(&self, cmd: &[u8]) -> Vec<Vec<u8>> {
        let text = PStr::bytes(cmd);
        let h = Hay::new(&text);
        let hit = self.outward.iter().filter(|(_, re)| re.at(&h, 0).is_some());
        hit.map(|(id, _)| id.clone()).collect()
    }

    /// `Note from the user's <brand> plugin:`.
    fn note(&self) -> Vec<u8> {
        util::join(&[b"Note from the user's ", &self.brand, b" plugin:"])
    }

    /// rows.pm `classify`.
    pub fn classify(&mut self, r: &Val) -> Facts {
        let mut f = Facts {
            uuid: Field::at(r, "uuid"),
            ts: io::text_at(r, "timestamp").and_then(|t| io::parse_iso(&t)),
            sid: Field::at(r, "sessionId"),
            ..Facts::default()
        };
        let kind = io::word_at(r, "type");
        if kind == b"system" && is(r, "subtype", "compact_boundary") {
            boundary(&mut f, r);
        } else if r.get("apiError").is_some() || on(r, "isApiErrorMessage") {
            f.kind = Kind::ApiError;
            f.error_class = error_class(r);
        } else if let (b"attachment", Some(a)) = (&kind[..], hash_at(r, "attachment")) {
            self.attachment(&mut f, r, a);
        } else if kind == b"user" {
            self.user(&mut f, r);
        } else if kind == b"assistant" {
            self.assistant(&mut f, r);
        }
        f
    }

    fn attachment(&self, f: &mut Facts, r: &Val, a: &Val) {
        f.kind = match &io::word_at(a, "type")[..] {
            b"task_status" => {
                f.task_id = Field::at(a, "taskId");
                f.task_type = Field::at(a, "taskType");
                Kind::TaskStatus
            }
            b"hook_additional_context" => {
                let own = is(a, "hookEvent", "PostToolUse")
                    && text_of(a.get("content")).starts_with(&self.note());
                if own { Kind::Nudge } else { Kind::HookContext }
            }
            b"queued_command" => {
                f.person = transcript_person::person_input(r).is_some();
                Kind::Attachment
            }
            _ => Kind::Attachment,
        };
    }

    fn user(&self, f: &mut Facts, r: &Val) {
        let content = hash_at(r, "message").and_then(|m| m.get("content"));
        let results = items(content).iter();
        let results: Vec<&Val> = results.filter(|c| is_typed(c, "tool_result")).collect();
        if !results.is_empty() {
            f.kind = Kind::ToolResult;
            let one = |c: &&Val| ToolResult {
                id: Field::at(c, "tool_use_id"),
                is_error: on(c, "is_error"),
                timed_out: has_i(&text_of(c.get("content")), "timed out"),
            };
            f.results = results.iter().map(one).collect();
            // a background workflow's launch names its task and its run
            let u = hash_at(r, "toolUseResult").filter(|u| is(u, "taskType", "local_workflow"));
            f.wf_task = u.and_then(|u| {
                let id = |k: &str| word_of(u.get(k), b"_-", 64);
                Some((id("taskId")?, id("runId")?))
            });
            return;
        }
        let text = text_of(content);
        if text.starts_with(SUMMARY_HEAD) {
            f.kind = Kind::Summary;
            f.is_compact_summary = on(r, "isCompactSummary");
            f.visible_only = on(r, "isVisibleInTranscriptOnly");
            return;
        }
        let origin = hash_at(r, "origin").filter(|o| is(o, "kind", "plugin"));
        if let Some(o) = origin {
            if io::word_at(o, "name") != self.brand {
                f.kind = Kind::PluginPrompt;
                return;
            }
            f.kind = Kind::Continue;
            let lead = util::join(&[&self.note(), b" "]);
            f.ht_submit = has(&text, &lead) && has(&text, HT_SUBMIT);
            // the operation the note names at a line's end
            let mut from = 0;
            while let Some(i) = io::find(&text[from..], &lead) {
                from += i + lead.len();
                if let Some(op) = OP.group(&text[from..], 1) {
                    f.op = Some(op.to_vec());
                    break;
                }
            }
            return;
        }
        if on(r, "isMeta") {
            f.kind = Kind::Meta;
            return;
        }
        f.kind = Kind::Prompt;
        f.person = transcript_person::person_input(r).is_some();
        let cmd = util::join(&[b"/", &self.brand, b":resume"]);
        let start = &text[text.iter().take_while(|c| io::space(**c)).count()..];
        let typed = start
            .strip_prefix(&cmd[..])
            .filter(|rest| rest.first().is_none_or(|c| io::space(*c)));
        let tag = util::join(&[b"<command-name>", &cmd, b"</command-name>"]);
        if typed.is_some() || has(&text, &tag) {
            let some = |b: &[u8]| b.iter().any(|c| !io::space(*c));
            const ARGS: &[u8] = b"<command-args>";
            f.resume_invocation = true;
            f.resume_args = typed.is_some_and(some)
                || io::find(&text, ARGS).is_some_and(|i| some(&text[i + ARGS.len()..]));
        }
    }

    fn assistant(&mut self, f: &mut Facts, r: &Val) {
        let msg = hash_at(r, "message");
        let uses = items(msg.and_then(|m| m.get("content"))).iter();
        let uses: Vec<&Val> = uses.filter(|c| is_typed(c, "tool_use")).collect();
        f.kind = Kind::Assistant;
        f.text_only = uses.is_empty();
        f.calls = uses.into_iter().map(|u| self.call(u, r)).collect();
        cache_facts(f, r, msg);
    }

    fn call(&mut self, u: &Val, r: &Val) -> Call {
        let name = io::text_at(u, "name").unwrap_or_else(|| b"other".to_vec());
        let none = Val::Null;
        let input = hash_at(u, "input").unwrap_or(&none);
        let mut c = Call {
            id: Field::at(u, "id"),
            name: if is_word(&name, b"_.:-", 80) {
                name.clone()
            } else {
                b"other".to_vec()
            },
            ..Call::default()
        };
        match &name[..] {
            b"Bash" => {
                let cmd = io::text_at(input, "command").unwrap_or_default();
                self.bash(&mut c, &cmd, r);
            }
            b"Edit" | b"Write" | b"NotebookEdit" => c.progress = true,
            b"Workflow" if defined(input, "resumeFromRunId").is_some() => c.heal = true,
            b"Agent" | b"Task" | b"Workflow" => c.progress = true,
            b"SendMessage" | b"TaskStop" | b"Monitor" | b"CronCreate" => {
                c.heal = true;
                if name == b"TaskStop" {
                    let id = ["task_id", "taskId", "id"]
                        .iter()
                        .find_map(|k| defined(input, k));
                    c.stop_id = word_of(id, b"_.:-", 80);
                }
            }
            b"AskUserQuestion" => c.ask = true,
            n if n.starts_with(b"mcp__") => {
                c.mcp = true;
                c.outward = self.classes(n);
            }
            _ => {}
        }
        c
    }

    fn bash(&mut self, c: &mut Call, cmd: &[u8], r: &Val) {
        c.outward = self.classes(cmd);
        let pushes = c.outward.iter().any(|o| o == b"push" || o == b"force-push");
        c.protected = self.guard.on() && pushes && self.guard.push_protected(cmd);
        // the protected branches of an ordinary push, each with its remote and hashed as an
        // approvals_carry row keeps them; without them no approval covers it
        if c.protected {
            let cwd = io::text_at(r, "cwd");
            for to in push_words::plain_pushes(cmd, cwd.as_deref()).unwrap_or_default() {
                let at = to.iter().position(|b| *b == b'/').map_or(0, |i| i + 1);
                if self.guard.holds(&to[at..]) {
                    c.push_to.push(sha::hex256(&to)[..12].to_string());
                }
            }
        }
        c.readonly = READONLY.is(cmd);
        if self.heal.is(cmd) {
            c.heal = true;
        } else if self.own_read.is(cmd) {
            c.readonly = true;
        }
        c.progress = !(c.readonly || c.heal);
    }
}

fn boundary(f: &mut Facts, r: &Val) {
    let none = Val::Null;
    let m = hash_at(r, "compactMetadata").unwrap_or(&none);
    f.kind = Kind::Boundary;
    f.trigger = Field::at(m, "trigger");
    f.pre = Field::at(m, "preTokens");
    f.post = Field::at(m, "postTokens");
    f.duration_ms = Field::at(m, "durationMs");
    f.precomputed = on(m, "precomputed");
    f.dropped = Field::at(m, "cumulativeDroppedTokens");
    f.preserved_segment = hash_at(m, "preservedSegment").is_some();
    f.version = Field::at(r, "version");
}

fn error_class(r: &Val) -> &'static str {
    let msg = text_of(hash_at(r, "message").and_then(|m| m.get("content")));
    let own = io::text_at(r, "apiError").unwrap_or_default();
    let all = util::join(&[&own, b" ", &msg]).to_ascii_lowercase();
    let is = |w: &str| has(&all, w.as_bytes());
    // `prompt[-_ ]too[-_ ]long`
    let long = || {
        let gap = |c: Option<&u8>| matches!(c, Some(b'-' | b'_' | b' '));
        all.windows(15).any(|w| {
            w.starts_with(b"prompt")
                && gap(w.get(6))
                && &w[7..10] == b"too"
                && gap(w.get(10))
                && &w[11..] == b"long"
        })
    };
    if is("autocompact_thrash") {
        "thrash"
    } else if is("error compacting conversation") {
        "compact"
    } else if is("prompt is too long") || long() {
        "prompt-too-long"
    } else {
        "other"
    }
}

/// rows.pm `_cache_facts`: an answer's cache tokens and why its cache missed.
fn cache_facts(f: &mut Facts, r: &Val, msg: Option<&Val>) {
    let none = Val::Null;
    let msg = msg.unwrap_or(&none);
    let n = |v: &Val, k: &str| -> Option<i64> {
        let p = io::text_at(v, k)?;
        let digits = (1..=15).contains(&p.len()) && p.iter().all(u8::is_ascii_digit);
        std::str::from_utf8(&p)
            .ok()
            .filter(|_| digits)?
            .parse()
            .ok()
    };
    if let Some(u) = hash_at(msg, "usage") {
        f.usage = n(u, "cache_read_input_tokens").map(|read| Usage {
            read,
            creation: n(u, "cache_creation_input_tokens").unwrap_or(0),
            input: n(u, "input_tokens").unwrap_or(0),
        });
    }
    f.msg_id = word_of(msg.get("id"), b"_-", 80);
    f.side = on(r, "isSidechain") || defined(r, "agentId").is_some();
    let Some(d) = msg.get("diagnostics") else {
        f.miss_reason = "not-reported";
        return;
    };
    let Some(m) = hash_at(d, "cache_miss_reason") else {
        f.miss_reason = "none";
        return;
    };
    let t = io::text_at(m, "type").unwrap_or_default();
    let known = MISS_KNOWN.iter().find(|k| k.as_bytes() == t);
    f.miss_reason = known.copied().unwrap_or("other");
    f.missed_tokens = n(m, "cache_missed_input_tokens");
}

// ------------------------------------------------------------------ a file's end

/// The last `max` bytes of a file from the first whole line on; None when it cannot be read.
pub fn tail_bytes(path: &[u8], max: u64) -> Option<Vec<u8>> {
    let mut f = std::fs::File::open(fs::path(path)).ok()?;
    let size = f.metadata().ok()?.len();
    let from = size.saturating_sub(max);
    f.seek(SeekFrom::Start(from)).ok()?;
    let mut data = Vec::new();
    // what came before an error counts
    let _ = f.read_to_end(&mut data);
    if from > 0 {
        let line = data.iter().position(|c| *c == b'\n').map(|i| i + 1);
        data.drain(..line.unwrap_or(data.len()));
    }
    Some(data)
}

/// rows.pm `tail_rows`: the facts of the rows in a file's last `max` bytes, whole lines only. No outward
/// class is asked for.
pub fn tail_rows(ctx: &Ctx, path: Option<&[u8]>, max: u64) -> Vec<Facts> {
    let data = path.filter(|p| fs::path(p).is_file());
    let data = data.and_then(|p| tail_bytes(p, max)).unwrap_or_default();
    let mut reader = Reader::new(&ctx.brand, Vec::new(), Guard::none());
    data.split_inclusive(|c| *c == b'\n')
        .filter(|l| l.ends_with(b"\n"))
        .filter_map(|l| io::decode(l).filter(util::is_hash))
        .map(|r| reader.classify(&r))
        .collect()
}
