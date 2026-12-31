//! transcript, the owner's own input (plugin/helper/lib/transcript.pm `person_input` and what it
//! asks): whether a transcript row is the owner's typing, and its text. The one rule is transcript.pm's
//! "Person input"; every reader that acts on "the user said this" asks it here.

use super::util;
use crate::jsonc::{PStr, Val};
use crate::rx::{Flags, Hay, Rx};
use std::sync::OnceLock;

/// `@PERSON_ORIGINS`.
pub const PERSON_ORIGINS: [&str; 3] = ["human", "composer", "bridge"];
/// `@PERSON_SOURCES`.
pub const PERSON_SOURCES: [&str; 2] = ["typed", "queued"];
/// The class word of a row without an origin.
pub const NO_ORIGIN: &str = "none";

/// A row of the owner's own typing: its class word (the origin's kind, or [`NO_ORIGIN`]) and text.
#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub kind: &'static str,
    pub text: PStr,
}

/// `$LEAD`: white space and Unicode's format characters, as transcript.pm spells them out.
const LEAD: &str = r"\A[\s\x{AD}\x{600}-\x{605}\x{61C}\x{6DD}\x{70F}\x{890}-\x{891}\x{8E2}\x{180E}\x{200B}-\x{200F}\x{202A}-\x{202E}\x{2060}-\x{2064}\x{2066}-\x{206F}\x{FEFF}\x{FFF9}-\x{FFFB}\x{110BD}\x{110CD}\x{13430}-\x{1343F}\x{1BCA0}-\x{1BCA3}\x{1D173}-\x{1D17A}\x{E0001}\x{E0020}-\x{E007F}]*";

struct Marks {
    never: Rx,
    not_typed: Rx,
    tag: Rx,
    owner_tag: Rx,
}

fn marks() -> &'static Marks {
    static MARKS: OnceLock<Marks> = OnceLock::new();
    MARKS.get_or_init(|| {
        let re = |after: &str| {
            Rx::new(&PStr::ascii(&after.replace("$LEAD", LEAD)), Flags::default())
                .expect("a pattern of this file compiles")
        };
        Marks {
            never: re(r"$LEAD(?:Another Claude session sent a message|\[Cross-session |<(?:teammate-message|cross-session-message|agent-message)\b|Here is a note offered by a side agent:|\[Request interrupted)"),
            not_typed: re(r"$LEAD<(?:task-notification|scheduled-task|local-command-stdout|local-command-stderr|bash-stdout|bash-stderr|system-reminder|local-command-caveat)\b"),
            tag: re(r"$LEAD<[A-Za-z/!?]"),
            owner_tag: re(r"$LEAD<(?:bash-input|command-name|command-message|command-args|ide_opened_file|ide_selection)>|$LEAD<pasted_content[\s>]"),
        }
    })
}

/// The patterns are linear and start at `\A`: they have no limit to run into.
fn hit(rx: &Rx, s: &PStr) -> bool {
    rx.is_match(&Hay::new(s))
        .unwrap_or_else(|e| panic!("person input: {}", e.message()))
}

/// `$t =~ $NEVER`: a relay or notice form, whatever the origin.
pub fn is_relayed(t: &PStr) -> bool {
    hit(&marks().never, t)
}

/// `$t =~ $NOT_TYPED`: a notification, command output or reminder tag.
pub fn is_not_typed(t: &PStr) -> bool {
    hit(&marks().not_typed, t)
}

/// `($v // '') eq $word`.
fn is(v: Option<&Val>, word: &str) -> bool {
    v.and_then(util::scalar).is_some_and(|p| util::is(&p, word))
}

fn on(v: &Val, key: &str) -> bool {
    util::truthy(v.get(key))
}

fn defined(v: Option<&Val>) -> bool {
    !matches!(v, None | Some(Val::Null))
}

/// transcript::_chars: a text as characters when it is UTF-8, else as it is; empty for undef. A
/// list or an object is named without the address Perl prints.
pub fn chars(v: Option<&Val>) -> PStr {
    match v {
        None | Some(Val::Null) => PStr::ascii(""),
        Some(v) => crate::rx::text(&crate::secrets::name_of(v)),
    }
}

/// transcript::_text_parts: the text parts of a message's content or a queued prompt: the string,
/// or each text item of a list (null for one with no text).
pub fn text_parts(c: Option<&Val>) -> Vec<&Val> {
    match c {
        Some(Val::Arr(l)) => l
            .iter()
            .filter(|x| util::is_hash(x) && is(x.get("type"), "text"))
            .map(|x| x.get("text").unwrap_or(&Val::Null))
            .collect(),
        Some(v) if util::plain(v).is_some() => vec![v],
        _ => Vec::new(),
    }
}

/// transcript::_marker: a plain word of a marker field, or the kind of an object one; else empty.
pub fn marker(v: Option<&Val>) -> PStr {
    let own = v.and_then(util::plain);
    let kind = || {
        v.filter(|v| util::is_hash(v))
            .and_then(|v| util::plain_at(v, "kind"))
    };
    own.or_else(kind).unwrap_or_else(|| PStr::ascii(""))
}

fn one_of(p: &PStr, words: &[&'static str]) -> Option<&'static str> {
    words.iter().find(|w| util::is(p, w)).copied()
}

/// transcript::_sdk: the row, or a queued prompt's attachment, shows an SDK marker.
pub fn is_sdk(row: &Val, attachment: Option<&Val>) -> bool {
    let h = hashes(row, attachment);
    let sdk = |h: &&Val| {
        ["origin", "promptSource", "turnOrigin"]
            .iter()
            .any(|k| util::is(&marker(h.get(k)), "sdk"))
    };
    if h.iter().any(sdk) {
        return true;
    }
    if h.iter().any(|h| h.get("origin").is_some()) {
        return false;
    }
    let entry =
        |h: &&Val| util::plain_at(h, "entrypoint").is_some_and(|e| e.b.starts_with(b"sdk-"));
    let person = |h: &&Val| one_of(&marker(h.get("promptSource")), &PERSON_SOURCES).is_some();
    h.iter().any(entry) && !h.iter().any(person)
}

fn hashes<'a>(row: &'a Val, attachment: Option<&'a Val>) -> Vec<&'a Val> {
    let all = std::iter::once(row).chain(attachment);
    all.filter(|v| util::is_hash(v)).collect()
}

/// transcript::person_origin: the origin class of a row, or of a queued prompt (its row and its
/// attachment): a person's origin kind (the attachment's when both hold one), [`NO_ORIGIN`] when
/// neither has an origin; None: no authority.
pub fn person_origin(row: &Val, attachment: Option<&Val>) -> Option<&'static str> {
    if !util::is_hash(row) || is_sdk(row, attachment) {
        return None;
    }
    let h = hashes(row, attachment);
    let mut kind = NO_ORIGIN;
    for origin in h.iter().filter_map(|h| h.get("origin")) {
        let k = Some(origin).filter(|o| util::is_hash(o));
        kind = one_of(&k.and_then(|o| util::plain_at(o, "kind"))?, &PERSON_ORIGINS)?;
    }
    if kind == NO_ORIGIN {
        for h in h {
            let (source, turn) = (h.get("promptSource"), h.get("turnOrigin"));
            if defined(source) && one_of(&marker(source), &PERSON_SOURCES).is_none()
                || defined(turn) && !util::is(&marker(turn), "human")
            {
                return None;
            }
        }
    }
    Some(kind)
}

/// transcript::person_input: a row of the owner's own typing, or None for any other row.
pub fn person_input(row: &Val) -> Option<Person> {
    if !util::is_hash(row) {
        return None;
    }
    let (attachment, parts) = if is(row.get("type"), "user") {
        let not = [
            "isMeta",
            "isCompactSummary",
            "isSidechain",
            "isVisibleInTranscriptOnly",
        ];
        if not.iter().any(|k| on(row, k)) {
            return None;
        }
        let message = row.get("message").filter(|m| util::is_hash(m));
        let content = message.and_then(|m| m.get("content"));
        if let Some(Val::Arr(l)) = content
            && l.iter()
                .any(|x| util::is_hash(x) && is(x.get("type"), "tool_result"))
        {
            return None;
        }
        (None, text_parts(content))
    } else if is(row.get("type"), "attachment") {
        let a = row.get("attachment").filter(|a| util::is_hash(a))?;
        if !is(a.get("type"), "queued_command")
            || on(row, "isSidechain")
            || on(row, "isMeta")
            || on(a, "isMeta")
            || is(a.get("commandMode"), "task-notification")
        {
            return None;
        }
        (Some(a), text_parts(a.get("prompt")))
    } else {
        return None;
    };
    let kind = person_origin(row, attachment)?;
    let parts: Vec<PStr> = parts.into_iter().map(|p| chars(Some(p))).collect();
    if parts.iter().any(|p| is_relayed(p) || is_not_typed(p)) {
        return None;
    }
    let text = util::join_with("\n", &parts);
    if kind == NO_ORIGIN && hit(&marks().tag, &text) && !hit(&marks().owner_tag, &text) {
        return None;
    }
    Some(Person { kind, text })
}
