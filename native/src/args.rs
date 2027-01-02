//! args: the helper's two argument parsers (step 4), checked against
//! tests/contract/cli.json.
//!
//! - **args.pm** (`parse`, `need`, `valid_sid`, `sid_arg`): the parser of the 24 args
//!   subcommands. Bytes in, bytes out (main.pl hands @ARGV over undecoded). `--key value`,
//!   `--key=value`, bools, multi flags, `--`, the name pattern whose `$` also matches before a
//!   final newline, and the known check (the known list, the bools, the multi list and
//!   settings.pm's %FLAG_ALIAS). Perl names one unknown flag in hash order, which changes from
//!   run to run; this port names the first one argv gave (cli.json leaves the name unspecified).
//! - **Getopt::Long 2.52 as skills::cli::opts configures it** (`getopt`, `cli_opts`, `text`):
//!   the parser of the 17 getopt subcommands. no_ignore_case, no_auto_abbrev, permute; the
//!   `--`, `-` and `+` prefixes, and with POSIXLY_CORRECT set (any value, empty included) the
//!   prefixes `--` and `-` only and no `-name=value` split (getopt_compat off). permute stays on
//!   (the config names it). Spec forms: `name`, `name!`, `name+`, `name=s`/`=i` (and `:s`/`:i`)
//!   with `@` and `{min,max}`, `a|b` aliases; `name=s{1,} => \@x` is a spec linked to its own
//!   array (evidence's keep, dispose and clone), whose values go to `GOpts::arrays`, not the
//!   hash. Each argv word is decoded first as skills::util::text does (`text`: Perl's lax UTF-8,
//!   else the bytes as they are), so a value keeps Perl's UTF-8 flag (`PStr`), and the usage
//!   text joins the warnings as Perl does (a flagged part upgrades the byte parts; trailing
//!   `\s` stripped with Unicode rules only on a flagged part).
//! - **The subcommand table** (`SUBS`, `sub_spec`): per subcommand of cli.json its parser and
//!   flag lists, as the Perl source passes them (unit tests compare every flag with cli.json),
//!   and each session-id flag's form (`SidFlag`: the pattern, how it ends, what an invalid value
//!   does). watch and report (hand loops, parser `manual`) and hook (`event`) are only named
//!   here: their loops come with their slices.
//! - **PF-2 to PF-4** (refuse a final newline everywhere, and be strict on
//!   argument forms no caller sends; receipt's non-ASCII digits count too),
//!   as tests/contract/cli.json's port fixes state the native answers: `parse`, `getopt` and
//!   `cli_opts` stay Perl's parsers, which tests/args.rs compares with Perl through `__test
//!   args_parse`; they are private to this module, so the only public parse entry points are
//!   `SubSpec::parse_args_strict` and `SubSpec::getopt_strict` (a slice cannot skip the
//!   port fixes by calling Perl's parser). They refuse, as a usage error:
//!   - PF-2, before the parse: any word after the subcommand that ends in a newline (a verb, a
//!     flag word, a value, a positional): `usage: an argument ends with a newline` (a getopt
//!     subcommand: `<sub>: usage: an argument ends with a newline`), whatever Perl's own check
//!     of that word would say (`handoff-turn close\n`, `ident --sid $'<sid>\n'`, `publish
//!     --slug $'x\n'` alike; scenario pf-trailing-newline);
//!   - an args verb (handoff-turn's, notice's: `ArgsVerbs`) that is not an exact word, with
//!     Perl's usage line, before or after args::parse as Perl checks it;
//!   - Perl's parser's own usage errors, with Perl's texts;
//!   - PF-3, for an args subcommand, in argv order: an empty value given with `=` (`--root=`:
//!     `usage: --root needs a value`) and a positional it leaves unread (`usage: unexpected
//!     argument <word>`; scenario pf-strict-forms);
//!   - for a getopt subcommand, an option given with the `-` or `+` prefix (`-name`,
//!     `+name`, `-name=value`, `+name=value`: `Option name takes the form --name VALUE`),
//!     which no caller sends. `--name`, `--name VALUE` and `--name=value` stay as Perl reads
//!     them (cli.json rule getopt-forms; `--name=value` is the GNU form a model typing a skill
//!     command may use, and args and the manual parsers take it too). cli.json's PF-3 names
//!     only the args subcommands' forms, so the `-`/`+` refusal is the native reading of
//!     PF-3's "forms no caller sends" that the contract has yet to tag (native/README.md).
//!
//!   The usage error exits 64 everywhere but in queue-add, which never exits 64 (cli.json) and
//!   maps any Err of its parse to `NOT QUEUED (invalid): usage queue-add ...` with exit 0, as
//!   Perl's eval around args::parse does. Forms callers send stay as Perl reads them (a value
//!   starting with `-`, args' and getopt's `--key=value`, `--idle=true`, `--root ''`). `valid_sid`
//!   refuses a final newline too. `ascii_count` is receipt's count check (PF-4: --calls,
//!   --questions, --cmds-asked, and --bg's counts), for the receipt slice.
//! - **PF-11** (CW-1, as ship-cw1's args.pm and skills/ctx.pm): `sid_arg` is init_sid's
//!   checks with their reasons (no session id, not substituted, a placeholder id); `no_sid`,
//!   `unsubstituted`, `reserved_sid` and `placeholder_sid` for status, queue-add and the skills'
//!   resolve_sid (their slices). **PF-8**: `unset_value`, the one unset rule ('' or a `${`
//!   prefix) for every parser's settings and skills flags (their slices call it).
//!
//! argv words are bytes: `bytes_of` takes plat::fs::os_text (unix: the bytes as given;
//! Windows: W-ENC's UTF-8, a lone surrogate U+FFFD, so no argument makes the helper fail).
//!
//! `__test args_parse --root DIR` (tests/args.rs runs it next to the Perl parsers), one line:
//! - `{"parser": "args", "argv": [...], "known"?: [...], "bools"?: [...], "multi"?: [...]}`
//!   (no `known`: no known check, as args::parse without one);
//! - `{"parser": "getopt", "argv": [...], "spec": [...]}` (POSIXLY_CORRECT from the
//!   environment, as Getopt::Long reads it);
//! - `{"sub": NAME, "verb"?: VERB, "argv": [...], "strict"?: true}` (the table's lists for that
//!   subcommand; `strict`: with the PF-2 and PF-3 checks, `SubSpec::parse_args_strict` and
//!   `SubSpec::getopt_strict`; an args subcommand's VERB is the word its body shifts).
//!
//! An argv word is a string or `{"$b64"}`. Answer: `{"opt": {name: value}, "rest": [...]}`
//! (getopt adds `"arrays": {name: [...]}`), a value being a text (string or `{"$b64"}`: the
//! bytes Perl prints), a number (getopt `=i` and bools; args.pm's bare bool is `1`) or a list;
//! or `{"usage": TEXT}`: args.pm's one stderr line (`usage: ...`, args::main's first line) or
//! skills::cli's reason (the stderr line is `<sub>: usage: <reason>`, `getopt_usage_line`).

use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings::flags_from;
use crate::jsonc::{Num, PStr};
use crate::plat::OsKind;
use crate::testkit::{Builtin, Ctx, Tv};
use std::collections::VecDeque;
use std::ffi::OsString;

/// An argv word's bytes.
pub fn bytes_of(argv: &[OsString]) -> Vec<Vec<u8>> {
    argv.iter().map(|a| crate::plat::fs::os_text(a)).collect()
}

// ------------------------------------------------------------------------------- args.pm

/// settings.pm's %FLAG_ALIAS keys (settings.pm:236-245, 0.1.11): value flags every args
/// subcommand takes besides its known list.
pub const FLAG_ALIAS: &[&str] = &[
    "root",
    "log-dir",
    "disposable-root",
    "keep-days",
    "quota-mb",
    "repo-roots",
    "relaunch-auto",
    "relaunch-allow",
    "unattended-prod-reads",
    "prod-patterns",
    "queue-cmd",
    "secret-extra-rules",
    "protected-branches",
    "prune-protected-roots",
    "restart-on-update",
];

/// A value of args::parse's %opt.
#[derive(Clone, Debug, PartialEq)]
pub enum AVal {
    /// A bools flag with no `=value`: Perl's 1.
    One,
    Str(Vec<u8>),
    /// A multi flag's values.
    Multi(Vec<Vec<u8>>),
}

impl AVal {
    /// The value as Perl prints it (a multi flag: None, Perl would print ARRAY(0x...)).
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            AVal::One => Some(b"1"),
            AVal::Str(s) => Some(s),
            AVal::Multi(_) => None,
        }
    }

    /// Perl truthiness: '' and '0' are false, any other string is true, an array ref is true.
    pub fn truthy(&self) -> bool {
        match self {
            AVal::One | AVal::Multi(_) => true,
            AVal::Str(s) => !(s.is_empty() || s == b"0"),
        }
    }
}

/// What args::parse returns: %opt (in the order argv first gave each flag) and @rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub opt: Vec<(String, AVal)>,
    pub rest: Vec<Vec<u8>>,
}

impl Parsed {
    pub fn get(&self, k: &str) -> Option<&AVal> {
        self.opt.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }

    /// `$opt->{k}` as bytes (None when absent or a multi flag).
    pub fn value(&self, k: &str) -> Option<&[u8]> {
        self.get(k).and_then(AVal::bytes)
    }

    /// `$opt->{k}` in a Perl truth test (absent: false).
    pub fn truthy(&self, k: &str) -> bool {
        self.get(k).is_some_and(AVal::truthy)
    }

    fn set(&mut self, k: &str, v: AVal) {
        match self.opt.iter_mut().find(|(n, _)| n == k) {
            Some(slot) => slot.1 = v,
            None => self.opt.push((k.to_string(), v)),
        }
    }

    fn push(&mut self, k: &str, v: Vec<u8>) {
        match self.opt.iter_mut().find(|(n, _)| n == k) {
            Some((_, AVal::Multi(list))) => list.push(v),
            Some(slot) => slot.1 = AVal::Multi(vec![v]),
            None => self.opt.push((k.to_string(), AVal::Multi(vec![v]))),
        }
    }
}

/// A usage error of args.pm: the one stderr line args::main prints (`usage: ...`, no newline),
/// exit 64.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Usage(pub Vec<u8>);

impl Usage {
    fn new(s: &str) -> Usage {
        Usage(s.as_bytes().to_vec())
    }

    /// The stderr bytes: the line and a newline.
    pub fn line(&self) -> Vec<u8> {
        let mut v = self.0.clone();
        v.push(b'\n');
        v
    }
}

/// The lists one args::parse call passes. `known: None` is a call without `known` (no check).
#[derive(Clone, Copy, Debug)]
pub struct ArgsSpec<'a> {
    pub known: Option<&'a [&'a str]>,
    pub bools: &'a [&'a str],
    pub multi: &'a [&'a str],
}

/// `--NAME` or `--NAME=VALUE` as args.pm:17 reads a word:
/// `/^--([A-Za-z0-9][A-Za-z0-9-]*)(?:=(.*))?$/s`, whose `$` also matches before a final
/// newline (so `--sid\n` is the flag sid with no value).
fn flag_word(x: &[u8]) -> Option<(&[u8], Option<&[u8]>)> {
    let body = x.strip_prefix(b"--")?;
    if !body.first().is_some_and(u8::is_ascii_alphanumeric) {
        return None;
    }
    let n = body
        .iter()
        .position(|c| !(c.is_ascii_alphanumeric() || *c == b'-'))
        .unwrap_or(body.len());
    let (name, tail) = body.split_at(n);
    match tail {
        [] | [b'\n'] => Some((name, None)),
        [b'=', v @ ..] => Some((name, Some(v))),
        _ => None,
    }
}

/// args::parse (args.pm:8-34).
pub(crate) fn parse(argv: &[Vec<u8>], spec: &ArgsSpec) -> Result<Parsed, Usage> {
    let mut out = Parsed::default();
    let mut i = 0;
    while i < argv.len() {
        let x = &argv[i];
        i += 1;
        if x == b"--" {
            out.rest.extend(argv[i..].iter().cloned());
            break;
        }
        let Some((name, v)) = flag_word(x) else {
            out.rest.push(x.clone());
            continue;
        };
        let k = String::from_utf8_lossy(name).into_owned(); // ASCII by the pattern
        if spec.bools.contains(&k.as_str()) {
            out.set(&k, v.map_or(AVal::One, |v| AVal::Str(v.to_vec())));
            continue;
        }
        let v = match v {
            Some(v) => v.to_vec(),
            None => {
                if i >= argv.len() {
                    return Err(Usage::new(&format!("usage: --{k} needs a value")));
                }
                i += 1;
                argv[i - 1].clone()
            }
        };
        if spec.multi.contains(&k.as_str()) {
            out.push(&k, path_value(&k, v, OsKind::HOST));
        } else {
            out.set(&k, AVal::Str(path_value(&k, v, OsKind::HOST)));
        }
    }
    if let Some(known) = spec.known {
        let ok = |k: &str| {
            known.contains(&k)
                || spec.bools.contains(&k)
                || spec.multi.contains(&k)
                || FLAG_ALIAS.contains(&k)
        };
        if let Some((k, _)) = out.opt.iter().find(|(k, _)| !ok(k)) {
            return Err(Usage::new(&format!("usage: unknown flag --{k}")));
        }
    }
    Ok(out)
}

/// args::need (args.pm:36-39): each key defined and not ''.
pub fn need(opt: &Parsed, keys: &[&str]) -> Result<(), Usage> {
    for k in keys {
        if opt.value(k).is_some_and(|v| v.is_empty()) || opt.get(k).is_none() {
            return Err(Usage::new(&format!("usage: --{k} is required")));
        }
    }
    Ok(())
}

/// args::valid_sid (args.pm:69-72), `^[A-Za-z0-9][A-Za-z0-9._-]{0,127}`, ending as PF-2
/// says: no final newline (Perl's `$` takes one; `SidForm::perl_check`). The hook payload's
/// session_id goes through it too.
pub fn valid_sid(s: &[u8]) -> bool {
    SidForm::Args.valid(s)
}

/// Perl's `\s` on a byte string (no locale, no unicode_strings): the ASCII white space.
fn perl_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// PF-11 (CW-1; ship-cw1's args.pm unsubstituted): a variable reference the skill text or the
/// shell left as written: `${...}` or `$NAME` after optional white space, or a bare
/// `CLAUDE_[A-Z0-9_]+` name (`\z`: no final newline).
pub fn unsubstituted(s: &[u8]) -> bool {
    let after = s.iter().position(|c| !perl_space(*c)).map(|i| &s[i..]);
    after.is_some_and(|a| a.starts_with(b"$"))
        || s.strip_prefix(b"CLAUDE_").is_some_and(|t| {
            !t.is_empty()
                && t.iter()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_')
        })
}

/// PF-11 (ship-cw1's args.pm no_sid): no session id: --sid not given, empty or only white
/// space (`\A\s*\z`), or `unsubstituted`.
pub fn no_sid(s: Option<&[u8]>) -> bool {
    s.is_none_or(|s| s.iter().all(|c| perl_space(*c)) || unsubstituted(s))
}

/// PF-11 (ship-cw1's args.pm reserved_sid): a placeholder id the helper itself logs under,
/// never a real session's: `unknown`, `smoke`, `anon-*`.
pub fn reserved_sid(s: &[u8]) -> bool {
    s == b"unknown" || s == b"smoke" || s.starts_with(b"anon-")
}

/// PF-11 (ship-cw1's skills/ctx.pm placeholder_sid): a given --sid of a skill that is never
/// this session's id, which resolve_sid takes as unset: `reserved_sid` or `unsubstituted`.
/// The value is the getopt one (`text`): skills::cli decodes argv first, so on a decoded value
/// (`utf8`) Perl's `\A\s*\$` skips Unicode white space too (U+00A0, U+3000, U+2028 ...: Rust's
/// `char::is_whitespace`, the White_Space property Perl's `\s` matches); a byte value keeps
/// the ASCII set, as args.pm's `unsubstituted`.
pub fn placeholder_sid(s: &PStr) -> bool {
    if !s.utf8 {
        return placeholder_bytes(&s.b);
    }
    // a lax-UTF-8 piece Rust does not read (a surrogate) is no white space either way
    let t = String::from_utf8_lossy(&s.b);
    reserved_sid(&s.b)
        || t.trim_start_matches(char::is_whitespace).starts_with('$')
        || unsubstituted(&s.b)
}

fn placeholder_bytes(s: &[u8]) -> bool {
    reserved_sid(s) || unsubstituted(s)
}

/// PF-8 (small flaw 4, the getopt rule kept): one rule for a flag value that
/// counts as not given, in every parser: not given, '' or a value that starts with `${` (an
/// unfilled placeholder such as `${user_config.handoff_root}` or `${CLAUDE_SESSION_ID}`). The
/// next source then applies (environment, settings file, default). Perl has two rules:
/// settings.pm `_unset` takes only a `${user_config.` prefix for the args subcommands'
/// settings flags (`--log-dir '${HOME}'` is a folder named `${HOME}`), skills::util::unset_value
/// any `${` prefix (cli.json rule unset-values).
pub fn unset_value(v: Option<&[u8]>) -> bool {
    v.is_none_or(|v| v.is_empty() || v.starts_with(b"${"))
}

/// The checks args::init_sid makes before rc::init, as ship-cw1's args.pm makes them (PF-11,
/// CW-1), after PF-2 (the parse refuses a --sid ending in a newline first): no session id
/// (`no_sid`) is `usage: --sid is required (<why>; this command works on one session's state
/// and never runs without its id)`, `<why>` being `the session id was not substituted` for an
/// `unsubstituted` value and `no session id` otherwise; a value that is not a session id
/// (`valid_sid`) `usage: --sid is not a session id`; a placeholder id (`reserved_sid`) `usage:
/// --sid is not a session id (<id> is the plugin's placeholder for rows without one)`. The sid
/// on success. `status` asks `no_sid` and `reserved_sid` first and runs without one, and
/// queue-add maps these to its exit-0 lines (cli.json); both are their slices'.
pub fn sid_arg(opt: &Parsed) -> Result<&[u8], Usage> {
    let v = opt.value("sid");
    if no_sid(v) {
        let why = if v.is_some_and(unsubstituted) {
            "the session id was not substituted"
        } else {
            "no session id"
        };
        return Err(Usage::new(&format!(
            "usage: --sid is required ({why}; this command works on one session's state and \
             never runs without its id)"
        )));
    }
    let sid = v.unwrap_or_default();
    if !valid_sid(sid) {
        return Err(Usage::new("usage: --sid is not a session id"));
    }
    if reserved_sid(sid) {
        let mut u = b"usage: --sid is not a session id (".to_vec();
        u.extend_from_slice(sid);
        u.extend_from_slice(b" is the plugin's placeholder for rows without one)");
        return Err(Usage(u));
    }
    Ok(sid)
}

/// How a command's body ends early.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// Perl's die: its text (`usage: ...`: exit 64, any other: exit 70).
    Die(PStr),
    /// The call belongs to Perl (corelib::rc `NeedsPerl`, or smoke's baseline). Only before stdin
    /// is read and anything is written or printed (git may have run: the root checks).
    Perl,
}

impl Stop {
    /// `die TEXT`; the text of a usage error starts with `usage: `.
    pub fn die(text: &str) -> Stop {
        Stop::Die(PStr::bytes(text.as_bytes()))
    }
}

impl From<Usage> for Stop {
    fn from(u: Usage) -> Stop {
        Stop::Die(PStr::bytes(&u.0))
    }
}

/// A die text of the core layer's functions.
impl From<String> for Stop {
    fn from(e: String) -> Stop {
        Stop::Die(PStr::bytes(e.as_bytes()))
    }
}

/// A die text of the file helpers: its bytes, as Perl prints them.
impl From<crate::plat::fs::Died> for Stop {
    fn from(e: crate::plat::fs::Died) -> Stop {
        Stop::Die(PStr::bytes(&e.0))
    }
}

/// `RunCtx::init` refuses such a pattern before anything runs, so this is an internal error.
impl From<crate::corelib::settings_rules::Unsupported> for Stop {
    fn from(_: crate::corelib::settings_rules::Unsupported) -> Stop {
        Stop::die("a pattern of the settings is not supported by the native helper")
    }
}

/// args::main: a command's body, and its exit code. A die prints its first line on stderr, `usage:`
/// as it is and exit 64, else after `error: ` and exit 70; 2 is never used.
pub fn main(body: impl FnOnce() -> Result<i32, Stop>) -> i32 {
    match body() {
        Ok(code) => exit_code(code),
        Err(Stop::Perl) => crate::corelib::handover::to_perl(),
        Err(Stop::Die(e)) => {
            use std::io::Write;
            let (mut line, code) = die_line(&e);
            line.push(b'\n');
            let _ = std::io::stderr().lock().write_all(&line);
            code
        }
    }
}

pub(crate) fn exit_code(code: i32) -> i32 {
    if code == 2 { 70 } else { code }
}

/// The stderr line of a die text, without its newline, and the exit code.
pub(crate) fn die_line(e: &PStr) -> (Vec<u8>, i32) {
    let e = match e.b.as_slice() {
        b"" | b"0" => &b"internal error"[..],
        b => b.split(|&c| c == b'\n').next().unwrap_or(b""),
    };
    if e.starts_with(b"usage:") {
        (e.to_vec(), 64)
    } else {
        ([&b"error: "[..], e].concat(), 70)
    }
}

/// args::out: one line on stdout, a character string as UTF-8. It waits in exit.rs's buffer as in
/// Perl's STDOUT, so what the command does after it is done before a closed pipe can end the process.
pub fn out(l: &PStr) {
    let mut b = l.b.clone();
    b.push(b'\n');
    crate::exit::out(&b);
}

/// `out` of a text of this helper's own.
pub fn say(l: &str) {
    out(&PStr::bytes(l.as_bytes()));
}

/// args::init_sid: the session id checked (`sid_arg`), the run context for it with the settings
/// among the flags, and the preamble's rows. `sub`: the subcommand; `writer`: None is `helper`.
pub fn init_sid(
    sub: &'static str,
    opt: &Parsed,
    writer: Option<&'static str>,
) -> Result<RunCtx, Stop> {
    let sid = sid_arg(opt)?.to_vec();
    let mut rc = RunCtx::start(Init {
        sub,
        sid: Some(sid),
        writer,
        actor: None,
        flags: flags_from(opt),
        no_roots: false,
    })?;
    rc.preamble();
    Ok(rc)
}

// ------------------------------------------------------------------------------ sid forms

/// The three session-id patterns of cli.json's `form` entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidForm {
    /// args.pm:71, `$` (also before a final newline).
    Args,
    /// skills/ctx.pm:77 valid_sid, `\A...\z`.
    Ctx,
    /// cmd/watch.pl:62 (watch prune --sid), `\A...\z`.
    WatchPrune,
}

impl SidForm {
    /// The pattern as cli.json writes it (`^...$`; read it with `end`).
    pub fn pattern(self) -> &'static str {
        match self {
            SidForm::Args => "^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$",
            SidForm::Ctx => "^[0-9A-Za-z][0-9A-Za-z_-]{7,63}$",
            SidForm::WatchPrune => "^[0-9A-Za-z][0-9A-Za-z-]{7,63}$",
        }
    }

    /// cli.json's `end`: how the Perl pattern ends (`perl_check`).
    pub fn end(self) -> &'static str {
        match self {
            SidForm::Args => "dollar-before-final-newline",
            SidForm::Ctx | SidForm::WatchPrune => "\\z",
        }
    }

    /// The form as the native helper reads it (PF-2: a final newline is refused
    /// everywhere): the pattern ending in `\z` for all three forms.
    pub fn valid(self, s: &[u8]) -> bool {
        !s.ends_with(b"\n") && self.perl_check(s)
    }

    /// The form as Perl reads it, `end` included (args.pm's `$` takes one final newline).
    pub fn perl_check(self, s: &[u8]) -> bool {
        let (s, more, extra): (&[u8], usize, &[u8]) = match self {
            SidForm::Args => (s.strip_suffix(b"\n").unwrap_or(s), 127, b"._-"),
            SidForm::Ctx => (s, 63, b"_-"),
            SidForm::WatchPrune => (s, 63, b"-"),
        };
        let min_more = if self == SidForm::Args { 0 } else { 7 };
        let Some((first, tail)) = s.split_first() else {
            return false;
        };
        first.is_ascii_alphanumeric()
            && (min_more..=more).contains(&tail.len())
            && tail
                .iter()
                .all(|c| c.is_ascii_alphanumeric() || extra.contains(c))
    }
}

/// What the line that applies a form does with an invalid value (cli.json `invalid_exit`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// A usage error, exit 64.
    Usage,
    /// No refusal, exit 0: queue-add's `NOT QUEUED (invalid)`; cache's bad-sid reply and
    /// usage's reading left out (cachestate::sid_ok, 0.1.11).
    Exit0,
    /// The getopt subcommands' --sid: counted as not given.
    Ignored,
}

/// One session-id flag of a subcommand and its form.
#[derive(Clone, Copy, Debug)]
pub struct SidFlag {
    pub flag: &'static str,
    pub form: SidForm,
    pub invalid: Invalid,
}

// ------------------------------------------------------------------------------- Getopt

/// A value Getopt::Long stores.
#[derive(Clone, Debug, PartialEq)]
pub enum GVal {
    Str(PStr),
    Num(Num),
    List(Vec<GVal>),
}

/// What skills::cli::opts gives: the hash, the arrays linked by `=> \@x` specs, and what is
/// left of argv (the positionals, in order).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GOpts {
    pub opt: Vec<(String, GVal)>,
    pub arrays: Vec<(String, Vec<GVal>)>,
    pub rest: Vec<PStr>,
}

impl GOpts {
    pub fn get(&self, k: &str) -> Option<&GVal> {
        self.opt.iter().find(|(n, _)| n == k).map(|(_, v)| v)
    }

    pub fn array(&self, k: &str) -> &[GVal] {
        self.arrays
            .iter()
            .find(|(n, _)| n == k)
            .map_or(&[], |(_, v)| v.as_slice())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum GetoptError {
    /// skills::cli::usage's reason: the warnings joined (exit 64).
    Usage(PStr),
    /// A spec this port does not read (a programming error; Perl dies, exit 70).
    Spec(String),
}

#[derive(Clone, Debug)]
struct Ctl {
    /// b'' (0) a flag, b'!' a negated flag, b'+' an increment, b's', b'i'.
    ty: u8,
    cname: String,
    array: bool,
    amin: usize,
    /// None: no maximum (`{1,}`).
    amax: Option<usize>,
    link: Option<String>,
}

struct Table {
    keys: Vec<(String, usize)>,
    ctls: Vec<Ctl>,
}

impl Table {
    fn find(&self, k: &[u8]) -> Option<usize> {
        self.keys
            .iter()
            .rev()
            .find(|(n, _)| n.as_bytes() == k)
            .map(|(_, i)| *i)
    }
}

/// ParseOptionSpec (Getopt/Long.pm:802-921) for the forms the helper uses, plus `=> \@x`.
fn compile(spec: &[&str]) -> Result<Table, GetoptError> {
    let bad = |s: &str| GetoptError::Spec(format!("Error in option spec: \"{s}\""));
    let mut t = Table {
        keys: Vec::new(),
        ctls: Vec::new(),
    };
    for s in spec {
        let (body, link) = match s.split_once(" => \\@") {
            Some((b, l)) => (b, Some(l.to_string())),
            None => (*s, None),
        };
        let n = body
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '|'))
            .unwrap_or(body.len());
        let (names, kind) = body.split_at(n);
        let names: Vec<&str> = names.split('|').collect();
        if names.iter().any(|x| x.is_empty() || x.starts_with('-')) {
            return Err(bad(s));
        }
        let mut ctl = Ctl {
            ty: 0,
            cname: names[0].to_string(),
            array: false,
            amin: 0,
            amax: Some(0),
            link,
        };
        match kind {
            "" => {}
            "!" => ctl.ty = b'!',
            "+" => ctl.ty = b'+',
            _ => {
                let k = kind.as_bytes();
                if k.len() < 2 || !matches!(k[0], b'=' | b':') {
                    return Err(bad(s));
                }
                ctl.ty = match k[1] {
                    b's' => b's',
                    b'i' | b'n' => b'i',
                    _ => return Err(bad(s)),
                };
                let mut r = &kind[2..];
                if let Some(x) = r.strip_prefix('@') {
                    ctl.array = true;
                    r = x;
                }
                let (mut mi, mut ma, mut comma) = (None, None, false);
                if !r.is_empty() {
                    let inner = r
                        .strip_prefix('{')
                        .and_then(|x| x.strip_suffix('}'))
                        .ok_or_else(|| bad(s))?;
                    let (a, b) = match inner.split_once(',') {
                        Some((a, b)) => {
                            comma = true;
                            (a, b)
                        }
                        None => (inner, ""),
                    };
                    let num = |x: &str| -> Result<Option<usize>, GetoptError> {
                        if x.is_empty() {
                            return Ok(None);
                        }
                        if !x.bytes().all(|c| c.is_ascii_digit()) {
                            return Err(bad(s));
                        }
                        x.parse().map(Some).map_err(|_| bad(s))
                    };
                    mi = num(a)?;
                    ma = num(b)?;
                    if mi == Some(0) && ma.is_none() && !comma {
                        return Err(GetoptError::Spec(format!(
                            "{{0}} is useless in option spec: \"{s}\""
                        )));
                    }
                }
                let mi = mi.unwrap_or(if k[0] == b'=' { 1 } else { 0 });
                if ma.is_none() && !comma {
                    ma = Some(if mi > 0 { mi } else { 1 });
                }
                if ma == Some(0) || ma.is_some_and(|m| m < mi) {
                    return Err(bad(s));
                }
                ctl.amin = mi;
                ctl.amax = ma;
            }
        }
        let idx = t.ctls.len();
        if ctl.ty == b'!' {
            let mut plain = ctl.clone();
            plain.ty = 0;
            t.ctls.push(ctl);
            t.ctls.push(plain);
            for n in &names {
                t.keys.push((format!("no{n}"), idx));
                t.keys.push((format!("no-{n}"), idx));
                t.keys.push((n.to_string(), idx + 1));
            }
        } else {
            t.ctls.push(ctl);
            for n in &names {
                t.keys.push((n.to_string(), idx));
            }
        }
    }
    Ok(t)
}

/// skills::util::text (skills/util.pm:25-30): an argv word with a byte above 0x7f that is
/// Perl's lax UTF-8 becomes a character string; any other word stays bytes.
pub fn text(b: &[u8]) -> PStr {
    let utf8 = b.iter().any(|c| *c >= 0x80) && lax_utf8(b);
    PStr {
        b: b.to_vec(),
        utf8,
    }
}

/// Whether utf8::decode takes the bytes (perl 5.34, probed): Perl's extended UTF-8, so
/// surrogates, non-characters and code points above U+10FFFF up to IV_MAX (the 7- and 13-byte
/// FE and FF forms) are characters; an overlong form, a stray or missing continuation byte, or
/// a value above IV_MAX is not.
fn lax_utf8(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        match char_at(b, i) {
            Some((_, n)) => i += n,
            None => return false,
        }
    }
    true
}

/// The code point at `i` of Perl's extended UTF-8 and its length, or None when malformed.
fn char_at(b: &[u8], i: usize) -> Option<(u64, usize)> {
    let c = b[i];
    let (n, init, min): (usize, u64, u64) = match c {
        0x00..=0x7f => return Some((c as u64, 1)),
        0xc2..=0xdf => (2, (c & 0x1f) as u64, 0x80),
        0xe0..=0xef => (3, (c & 0x0f) as u64, 0x800),
        0xf0..=0xf7 => (4, (c & 0x07) as u64, 0x1_0000),
        0xf8..=0xfb => (5, (c & 0x03) as u64, 0x20_0000),
        0xfc..=0xfd => (6, (c & 0x01) as u64, 0x400_0000),
        0xfe => (7, 0, 0x8000_0000),
        0xff => (13, 0, 1 << 36),
        _ => return None,
    };
    if i + n > b.len() {
        return None;
    }
    let mut v: u64 = init;
    for &x in &b[i + 1..i + n] {
        if x & 0xc0 != 0x80 {
            return None;
        }
        v = v.checked_mul(64)? | (x & 0x3f) as u64;
    }
    if v < min || v > i64::MAX as u64 {
        return None;
    }
    Some((v, n))
}

/// A byte string's internal form as a character string (utf8::upgrade).
fn upgrade(b: &[u8]) -> Vec<u8> {
    let mut o = Vec::with_capacity(b.len());
    for &c in b {
        if c < 0x80 {
            o.push(c);
        } else {
            o.push(0xc0 | (c >> 6));
            o.push(0x80 | (c & 0x3f));
        }
    }
    o
}

/// Perl's concatenation: a flagged part upgrades the byte parts.
fn cat(parts: &[&PStr]) -> PStr {
    let utf8 = parts.iter().any(|p| p.utf8);
    let mut b = Vec::new();
    for p in parts {
        if utf8 && !p.utf8 {
            b.extend(upgrade(&p.b));
        } else {
            b.extend_from_slice(&p.b);
        }
    }
    PStr { b, utf8 }
}

fn ascii(s: &str) -> PStr {
    PStr::ascii(s)
}

fn sub(p: &PStr, from: usize) -> PStr {
    PStr {
        b: p.b[from..].to_vec(),
        utf8: p.utf8,
    }
}

/// `s/\s+\z//`: ASCII whitespace (and \cK) on a byte string; on a character string also
/// U+0085, U+00A0, U+1680, U+2000-U+200A, U+2028, U+2029, U+202F, U+205F and U+3000.
fn strip_trailing_space(p: &PStr) -> PStr {
    let ascii_ws = |c: u64| matches!(c, 0x09..=0x0d | 0x20);
    let mut end = p.b.len();
    if !p.utf8 {
        while end > 0 && ascii_ws(p.b[end - 1] as u64) {
            end -= 1;
        }
    } else {
        let mut starts = Vec::new();
        let mut i = 0;
        while i < p.b.len() {
            let (v, n) = char_at(&p.b, i).unwrap_or((p.b[i] as u64, 1));
            starts.push((i, v));
            i += n;
        }
        while let Some(&(at, v)) = starts.last() {
            let uni = matches!(
                v,
                0x85 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000
            );
            if !(ascii_ws(v) || uni) {
                break;
            }
            end = at;
            starts.pop();
        }
    }
    PStr {
        b: p.b[..end].to_vec(),
        utf8: p.utf8,
    }
}

/// The prefixes Getopt::Long reads (`$genprefix`): `(--|-|\+)`, or `(--|-)` under
/// POSIXLY_CORRECT. The longest that matches is the first alternative that matches.
fn starter(b: &[u8], posix: bool) -> Option<usize> {
    if b.starts_with(b"--") {
        Some(2)
    } else if b.starts_with(b"-") || (!posix && b.starts_with(b"+")) {
        Some(1)
    } else {
        None
    }
}

/// `/^$prefix.+/` (no /s): some alternative of the prefix is followed by a character that
/// is not a newline.
fn looks_like_option(b: &[u8], posix: bool) -> bool {
    let after = |n: usize| b.len() > n && b[n] != b'\n';
    (b.starts_with(b"--") && after(2))
        || (b.starts_with(b"-") && after(1))
        || (!posix && b.starts_with(b"+") && after(1))
}

/// PAT_INT `^[-+]?_*[0-9][0-9_]*$` (/si; `$` also before a final newline).
fn int_ok(b: &[u8]) -> bool {
    let b = b.strip_suffix(b"\n").unwrap_or(b);
    let b = b.strip_prefix(b"-").or(b.strip_prefix(b"+")).unwrap_or(b);
    let first_digit = b.iter().position(|c| *c != b'_');
    match first_digit {
        Some(i) => b[i].is_ascii_digit() && b[i..].iter().all(|c| c.is_ascii_digit() || *c == b'_'),
        None => false,
    }
}

/// `tr/_//d; 0+$arg` for a word that passed int_ok: an IV, a UV, or an NV past both.
fn int_value(b: &[u8]) -> Num {
    let s: Vec<u8> = b
        .iter()
        .copied()
        .filter(|c| *c != b'_' && *c != b'\n')
        .collect();
    let (neg, digits) = match s.split_first() {
        Some((b'-', d)) => (true, d),
        Some((b'+', d)) => (false, d),
        _ => (false, &s[..]),
    };
    let mut v: u128 = 0;
    let mut big = false;
    for d in digits {
        v = v * 10 + (d - b'0') as u128;
        if v > u64::MAX as u128 {
            big = true;
            break;
        }
    }
    if !big {
        if !neg {
            return if v <= i64::MAX as u128 {
                Num::Iv(v as i64)
            } else {
                Num::Uv(v as u64)
            };
        }
        if v <= 1u128 << 63 {
            return Num::Iv((-(v as i128)) as i64);
        }
    }
    let text = String::from_utf8_lossy(digits);
    let f: f64 = text.parse().unwrap_or(f64::INFINITY);
    Num::Nv(if neg { -f } else { f })
}

/// A number as Perl prints it (an NV with %.15g, Inf, NaN).
pub fn num_text(n: Num) -> String {
    match n {
        Num::Iv(i) => i.to_string(),
        Num::Uv(u) => u.to_string(),
        Num::Nv(x) => g15(x),
    }
}

fn g15(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Inf" } else { "-Inf" }.into();
    }
    if x == 0.0 {
        return if x.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let trim = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            s.to_string()
        }
    };
    let e = format!("{x:.14e}");
    let (m, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..15).contains(&exp) {
        let sign = if exp < 0 { '-' } else { '+' };
        format!("{}e{}{:02}", trim(m), sign, exp.abs())
    } else {
        trim(&format!("{:.*}", (14 - exp) as usize, x))
    }
}

/// ValidValue (Getopt/Long.pm:1299-1333): may the next word be another value?
fn valid_value(ctl: &Ctl, arg: &PStr, mand: bool, posix: bool) -> bool {
    match ctl.ty {
        b's' => mand || arg.b == b"-" || !(arg.b == b"--" || looks_like_option(&arg.b, posix)),
        _ => int_ok(&arg.b),
    }
}

enum Found {
    NotOption,
    /// An error was warned; nothing to store.
    Error,
    /// The control and the first value.
    Value(usize, GVal),
}

fn warn(errs: &mut Vec<PStr>, parts: &[&PStr]) {
    errs.push(cat(parts));
}

/// FindOption (Getopt/Long.pm:924-1297) with bundling, auto-abbreviation, ignore-case,
/// gnu_compat and pass_through off.
fn find_option(
    argv: &mut VecDeque<PStr>,
    t: &Table,
    word: &PStr,
    posix: bool,
    errs: &mut Vec<PStr>,
) -> Found {
    let Some(sl) = starter(&word.b, posix) else {
        return Found::NotOption;
    };
    if word.b == b"-" {
        return Found::NotOption;
    }
    let start = PStr {
        b: word.b[..sl].to_vec(),
        utf8: word.utf8,
    };
    let mut opt = sub(word, sl);
    let mut optarg: Option<PStr> = None;
    // index($opt, '=', 1) > 0: a '=' after the first character ('=' is never inside one).
    if (sl == 2 || !posix)
        && let Some(p) = opt.b.iter().skip(1).position(|c| *c == b'=')
    {
        let p = p + 1;
        optarg = Some(sub(&opt, p + 1));
        opt.b.truncate(p);
    }
    let Some(ci) = t.find(&opt.b) else {
        if opt.b.is_empty() {
            warn(
                errs,
                &[&ascii("Missing option after "), &start, &ascii("\n")],
            );
        } else {
            warn(errs, &[&ascii("Unknown option: "), &opt, &ascii("\n")]);
        }
        return Found::Error;
    };
    let ctl = &t.ctls[ci];
    if matches!(ctl.ty, 0 | b'!' | b'+') {
        if optarg.is_some() {
            warn(
                errs,
                &[
                    &ascii("Option "),
                    &opt,
                    &ascii(" does not take an argument\n"),
                ],
            );
            return Found::Error;
        }
        let v = if ctl.ty == b'!' { 0 } else { 1 };
        return Found::Value(ci, GVal::Num(Num::Iv(v)));
    }
    let mand = ctl.amin > 0;
    let none = match &optarg {
        Some(a) => a.b.is_empty(),
        None => argv.is_empty(),
    };
    if none {
        if mand {
            warn(
                errs,
                &[&ascii("Option "), &opt, &ascii(" requires an argument\n")],
            );
            return Found::Error;
        }
        let v = if ctl.ty == b's' {
            GVal::Str(ascii(""))
        } else {
            GVal::Num(Num::Iv(0))
        };
        return Found::Value(ci, v);
    }
    let from_eq = optarg.is_some();
    let arg = match optarg {
        Some(a) => a,
        None => argv.pop_front().unwrap_or_else(|| ascii("")),
    };
    if ctl.ty == b's' {
        if mand || from_eq || arg.b == b"-" {
            return Found::Value(ci, GVal::Str(arg));
        }
        if arg.b == b"--" || looks_like_option(&arg.b, posix) {
            argv.push_front(arg);
            return Found::Value(ci, GVal::Str(ascii("")));
        }
        return Found::Value(ci, GVal::Str(arg));
    }
    if int_ok(&arg.b) {
        return Found::Value(ci, GVal::Num(int_value(&arg.b)));
    }
    if from_eq || mand {
        warn(
            errs,
            &[
                &ascii("Value \""),
                &arg,
                &ascii("\" invalid for option "),
                &opt,
                &ascii(" (number expected)\n"),
            ],
        );
        return Found::Error;
    }
    argv.push_front(arg);
    Found::Value(ci, GVal::Num(Num::Iv(0)))
}

/// The call's arguments as this helper reads them: on Windows an operand that Git Bash's side names
/// `/c/x` is `C:/x` (entry/border.rs).
pub fn operands(argv: Vec<std::ffi::OsString>) -> Vec<std::ffi::OsString> {
    if OsKind::HOST == OsKind::Unix {
        return argv;
    }
    let words: Vec<Vec<u8>> = argv.iter().map(|a| crate::plat::fs::os_text(a)).collect();
    let new = crate::entry::border::to_windows(&words);
    let text = |b: Vec<u8>| String::from_utf8_lossy(&b).into_owned().into();
    let all = argv.into_iter().zip(new);
    all.map(|(was, new)| new.map_or(was, text)).collect()
}

/// A flag's value as it is kept: on Windows a path in W-PATH-1's form (`C:\\x` is `C:/x`).
fn path_value(flag: &str, v: Vec<u8>, os: OsKind) -> Vec<u8> {
    if os == OsKind::Windows && crate::entry::border::PATH_FLAGS.contains(&flag) {
        return crate::plat::output_form(&v, os);
    }
    v
}

fn store(out: &mut GOpts, ctl: &Ctl, v: GVal) {
    let v = match v {
        GVal::Str(p) => GVal::Str(PStr {
            b: path_value(&ctl.cname, p.b, OsKind::HOST),
            utf8: p.utf8,
        }),
        v => v,
    };
    if let Some(l) = &ctl.link {
        match out.arrays.iter_mut().find(|(n, _)| n == l) {
            Some((_, a)) => a.push(v),
            None => out.arrays.push((l.clone(), vec![v])),
        }
        return;
    }
    let slot = out.opt.iter_mut().find(|(n, _)| *n == ctl.cname);
    let v = match (slot.as_ref().map(|s| &s.1), ctl) {
        (Some(GVal::List(old)), c) if c.array => {
            let mut l = old.clone();
            l.push(v);
            GVal::List(l)
        }
        (_, c) if c.array => GVal::List(vec![v]),
        (Some(GVal::Num(Num::Iv(a))), c) if c.ty == b'+' => match v {
            GVal::Num(Num::Iv(b)) => GVal::Num(Num::Iv(a + b)),
            other => other,
        },
        _ => v,
    };
    match slot {
        Some(s) => s.1 = v,
        None => out.opt.push((ctl.cname.clone(), v)),
    }
}

/// Getopt::Long::Parser->getoptionsfromarray(\@argv, \%o, @spec) under skills::cli's config
/// (GetOptionsFromArray, Getopt/Long.pm:287-782). `argv` is already decoded (`text`). Ok:
/// the options and what is left of argv; Err(Usage): the warnings joined as skills::cli::opts
/// joins them.
fn getopt(argv: &[PStr], spec: &[&str], posix: bool) -> Result<GOpts, GetoptError> {
    getopt_traced(argv, spec, posix, None)
}

/// An option word `getopt` took with the `-` or `+` prefix, with or without `=` (PF-3's
/// form check, `cli_opts_strict`).
struct OtherForm {
    /// The option's control name.
    name: String,
    takes_value: bool,
}

fn getopt_traced(
    argv: &[PStr],
    spec: &[&str],
    posix: bool,
    mut trace: Option<&mut Vec<OtherForm>>,
) -> Result<GOpts, GetoptError> {
    let t = compile(spec)?;
    let mut argv: VecDeque<PStr> = argv.iter().cloned().collect();
    let mut out = GOpts::default();
    // A linked array exists (empty) whatever argv holds.
    for c in &t.ctls {
        if let Some(l) = &c.link
            && !out.arrays.iter().any(|(n, _)| n == l)
        {
            out.arrays.push((l.clone(), Vec::new()));
        }
    }
    let mut kept: Vec<PStr> = Vec::new();
    let mut errs: Vec<PStr> = Vec::new();
    while let Some(word) = argv.pop_front() {
        if word.b == b"--" {
            break;
        }
        let (ci, first) = match find_option(&mut argv, &t, &word, posix, &mut errs) {
            Found::NotOption => {
                kept.push(word);
                continue;
            }
            Found::Error => continue,
            Found::Value(ci, v) => {
                // `--name=value` is a form callers send (cli.json getopt-forms; args takes it
                // too): only the `-` and `+` prefixes are traced, with or without `=`.
                if !word.b.starts_with(b"--")
                    && let Some(tr) = trace.as_deref_mut()
                {
                    let c = &t.ctls[ci];
                    tr.push(OtherForm {
                        name: c.cname.clone(),
                        takes_value: matches!(c.ty, b's' | b'i'),
                    });
                }
                (ci, v)
            }
        };
        let ctl = &t.ctls[ci];
        let mut arg = Some(first);
        let mut count = 0;
        while let Some(v) = arg.take() {
            store(&mut out, ctl, v);
            count += 1;
            if ctl.amax.is_some_and(|m| count >= m) {
                break;
            }
            let opt = ascii(&ctl.cname);
            if count < ctl.amin {
                match argv.front() {
                    Some(next) if valid_value(ctl, next, true, posix) => {
                        arg = argv.pop_front().map(|w| convert(ctl, w));
                        continue;
                    }
                    Some(next) => {
                        let next = next.clone();
                        warn(
                            &mut errs,
                            &[
                                &ascii("Value \""),
                                &next,
                                &ascii("\" invalid for option "),
                                &opt,
                                &ascii("\n"),
                            ],
                        );
                    }
                    None => warn(
                        &mut errs,
                        &[
                            &ascii("Insufficient arguments for option "),
                            &opt,
                            &ascii("\n"),
                        ],
                    ),
                }
            }
            if argv
                .front()
                .is_some_and(|next| valid_value(ctl, next, false, posix))
            {
                arg = argv.pop_front().map(|w| convert(ctl, w));
            }
        }
    }
    kept.extend(argv);
    out.rest = kept;
    if errs.is_empty() {
        return Ok(out);
    }
    let stripped: Vec<PStr> = errs.iter().map(strip_trailing_space).collect();
    let mut parts: Vec<&PStr> = Vec::new();
    let sep = ascii(" ");
    for (i, e) in stripped.iter().enumerate() {
        if i > 0 {
            parts.push(&sep);
        }
        parts.push(e);
    }
    let why = cat(&parts);
    Err(GetoptError::Usage(if why.b.is_empty() {
        ascii("bad option")
    } else {
        why
    }))
}

fn convert(ctl: &Ctl, w: PStr) -> GVal {
    if ctl.ty == b'i' {
        GVal::Num(int_value(&w.b))
    } else {
        GVal::Str(w)
    }
}

/// skills::cli::opts as skills::cli::main runs it: each word decoded (`text`), Getopt::Long with
/// POSIXLY_CORRECT from the environment.
fn cli_opts(argv: &[Vec<u8>], spec: &[&str]) -> Result<GOpts, GetoptError> {
    let words: Vec<PStr> = argv.iter().map(|w| text(w)).collect();
    getopt(&words, spec, posixly_correct())
}

/// Whether POSIXLY_CORRECT is set (Getopt::Long's ConfigDefaults: defined, any value).
pub fn posixly_correct() -> bool {
    crate::seams::env("POSIXLY_CORRECT").is_some()
}

/// skills::cli::main's stderr bytes for a usage error: `<name>: usage: <why>\n`.
pub fn getopt_usage_line(name: &str, why: &PStr) -> Vec<u8> {
    let mut v = format!("{name}: usage: ").into_bytes();
    v.extend_from_slice(&why.b);
    v.push(b'\n');
    v
}

// ----------------------------------------------------------------------- the subcommands

/// One getopt parse of a subcommand: the verb that selects it (project's argv[0]) and the
/// specs, as the Perl source passes them.
#[derive(Clone, Copy, Debug)]
pub struct GetoptForm {
    pub verb: Option<&'static str>,
    pub spec: &'static [&'static str],
}

#[derive(Clone, Copy, Debug)]
pub enum SubParser {
    /// args::parse with `known` and `bools` (no subcommand passes `multi`).
    Args {
        known: &'static [&'static str],
        bools: &'static [&'static str],
    },
    Getopt(&'static [GetoptForm]),
    /// watch, report: hand-written loops (their slices).
    Manual,
    /// hook: the event name.
    Event,
}

/// The verb (argv[0]) of an args subcommand (cli.json `verbs`: handoff-turn's, notice's), as
/// its Perl body checks it: the words, its usage line, and whether the check runs before
/// args::parse (handoff-turn.pl:23) or after it (notice.pl:19).
#[derive(Clone, Copy, Debug)]
pub struct ArgsVerbs {
    pub words: &'static [&'static str],
    pub usage: &'static str,
    pub before_parse: bool,
    /// The verbs whose Perl body hands the rest to a parse of its own (settings statusline).
    pub own: &'static [VerbArgs],
}

/// A verb with a parse of its own: Perl's body shifts `word` (any other word, or none, is a
/// usage error with `usage`, before the parse), then args::parse with these lists; `word: None`
/// is a verb that has no word (`rulings pages`: cmd/rulings.pl drops the verb and hands the
/// rest to the parse of rulingspages::cli). The flags of cli.json whose `verbs` name this verb
/// are its lists; a flag with no `verbs` (or whose `verbs` do not name it) is the main parse's.
#[derive(Clone, Copy, Debug)]
pub struct VerbArgs {
    pub verb: &'static str,
    pub word: Option<&'static str>,
    pub known: &'static [&'static str],
    pub bools: &'static [&'static str],
    pub usage: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct SubSpec {
    pub name: &'static str,
    pub parser: SubParser,
    pub sid: &'static [SidFlag],
    /// An args subcommand's verbs (None: it has none, or it is not an args subcommand; a
    /// getopt subcommand's verbs are its `GetoptForm`s).
    pub args_verbs: Option<ArgsVerbs>,
}

impl SubSpec {
    /// This subcommand's args::parse lists.
    pub fn args_spec(&self) -> Option<ArgsSpec<'static>> {
        match self.parser {
            SubParser::Args { known, bools } => Some(ArgsSpec {
                known: Some(known),
                bools,
                multi: &[],
            }),
            _ => None,
        }
    }

    /// The args::parse lists for `verb`: a verb's own (`ArgsVerbs::own`), else the main ones.
    pub fn args_spec_for(&self, verb: Option<&str>) -> Option<ArgsSpec<'static>> {
        let own = self
            .args_verbs
            .and_then(|v| v.own.iter().find(|o| verb == Some(o.verb)));
        match own {
            Some(o) if self.args_spec().is_some() => Some(ArgsSpec {
                known: Some(o.known),
                bools: o.bools,
                multi: &[],
            }),
            _ => self.args_spec(),
        }
    }

    /// The getopt specs for `verb` (None for a subcommand without verbs).
    pub fn getopt_spec(&self, verb: Option<&str>) -> Option<&'static [&'static str]> {
        match self.parser {
            SubParser::Getopt(forms) => forms.iter().find(|f| f.verb == verb).map(|f| f.spec),
            _ => None,
        }
    }
}

const SID_ARGS: &[SidFlag] = &[sid("sid", SidForm::Args, Invalid::Usage)];

const SID_CTX_IGNORED: &[SidFlag] = &[sid("sid", SidForm::Ctx, Invalid::Ignored)];

const SID_EXIT0: &[SidFlag] = &[sid("sid", SidForm::Args, Invalid::Exit0)];

const fn args(known: &'static [&'static str], bools: &'static [&'static str]) -> SubParser {
    SubParser::Args { known, bools }
}

const fn entry(name: &'static str, parser: SubParser, sid: &'static [SidFlag]) -> SubSpec {
    SubSpec {
        name,
        parser,
        sid,
        args_verbs: None,
    }
}

impl SubSpec {
    const fn verbs(self, v: ArgsVerbs) -> SubSpec {
        SubSpec {
            args_verbs: Some(v),
            ..self
        }
    }
}

const AUTO_VERBS: ArgsVerbs = ArgsVerbs {
    words: &[
        "interrupt",
        "lift",
        "open",
        "there",
        "turn",
        "done",
        "seen",
        "compacted",
        "settle",
        "pend",
        "reserve",
        "authorise",
        "sent",
        "unsent",
        "pause",
        "cycle",
        "evidence",
    ],
    usage: "usage: auto <verb> --sid S --json '{...}'",
    before_parse: true,
    own: &[],
};
const HANDOFF_TURN_VERBS: ArgsVerbs = ArgsVerbs {
    words: &["open", "supersede", "close"],
    usage: "usage: handoff-turn open|supersede|close --sid S --ht H ...",
    before_parse: true,
    own: &[],
};
const HANDOFF_VERBS: ArgsVerbs = ArgsVerbs {
    words: &["read"],
    usage: "usage: handoff read <path> [--part N]",
    before_parse: true,
    own: &[],
};
const LEDGER_VERBS: ArgsVerbs = ArgsVerbs {
    words: &["show", "index", "check", "filed"],
    usage: "usage: ledger show|index|check|filed --sid S [--cwd DIR] [--transcript PATH] \
            [ids | --bucket]",
    before_parse: true,
    own: &[],
};
const NOTICE_VERBS: ArgsVerbs = ArgsVerbs {
    words: &["claim", "text"],
    usage: "usage: notice claim --id ID | notice text [--id ID]",
    before_parse: false,
    own: &[],
};
const QUEUE_VERBS: ArgsVerbs = ArgsVerbs {
    words: &["check"],
    usage: "usage: queue check [<program>]",
    before_parse: true,
    own: &[],
};
// cmd/rulings.pl: `pages` is taken before args::main (rulingspages::cli, which has no verb word
// and a parse of its own); every other verb is rulings::cli's, checked before its parse.
const RULINGS_VERBS: ArgsVerbs = ArgsVerbs {
    words: &["pages", "show", "index", "check", "filed"],
    usage: "usage: rulings show|index|check|filed --sid S [--cwd DIR] [--transcript PATH] \
            [ids | --bucket]",
    before_parse: true,
    own: &[VerbArgs {
        verb: "pages",
        word: None,
        known: &[
            "sid",
            "cwd",
            "root",
            "log-dir",
            "source",
            "transcript",
            "page",
            "page-max",
            "max-pages",
        ],
        bools: &[],
        usage: "usage: rulings pages --sid S [--page N] takes no other arguments",
    }],
};
const SETTINGS_VERBS: ArgsVerbs = ArgsVerbs {
    words: &["show", "set", "reset", "migrate", "statusline"],
    usage: "usage: settings show | settings set <key>=<value>... [--apply] | settings reset \
            <key>...|--all [--apply] | settings migrate [--apply] | settings statusline show \
            [--json] [--sid <id>]",
    before_parse: true,
    // 0.1.13: settings.pl's statusline_cmd
    own: &[VerbArgs {
        verb: "statusline",
        word: Some("show"),
        known: &["sid"],
        bools: &["json"],
        usage: "usage: settings statusline show [--json] [--sid <id>]",
    }],
};

const fn sid(flag: &'static str, form: SidForm, invalid: Invalid) -> SidFlag {
    SidFlag {
        flag,
        form,
        invalid,
    }
}

const fn one(spec: &'static [&'static str]) -> GetoptForm {
    GetoptForm { verb: None, spec }
}

/// Every subcommand of tests/contract/cli.json (sorted), with the lists its Perl source
/// passes: args::parse's `known` and `bools` (cmd/<sub>.pl), skills::cli::opts's specs
/// (lib/skills/*.pm).
#[rustfmt::skip]
pub const SUBS: &[SubSpec] = &[
    entry("auto", args(&["sid", "dir", "json", "root", "log-dir"], &[]), SID_ARGS).verbs(AUTO_VERBS),
    entry("begin", SubParser::Getopt(&[one(&["sid=s", "topic=s", "topic-explicit", "root=s",
        "disposable-root=s", "keep-days=s", "quota-mb=s", "queue-cmd=s", "cwd=s"])]),
        SID_CTX_IGNORED),
    entry("cache", args(&["sid", "color"], &["stdin", "json", "note-usage", "bar", "ascii", "short",
        "left"]), SID_EXIT0),
    entry("checkpoint", args(&["sid", "nonce", "budget-ms", "cwd", "transcript", "root", "log-dir",
        "disposable-root", "queue-cmd", "quota-mb"], &["measured"]), SID_ARGS),
    entry("claim", args(&["sid", "nonce", "channel", "root", "log-dir"], &[]), SID_ARGS),
    entry("dispatch", args(&["sid", "nonce", "actor", "trigger", "channel", "resume-pref", "tags",
        "midturn", "instr-sha8", "instr-bytes", "cc-version", "load-id", "handoff-ht",
        "idle-gap-s", "model", "root", "log-dir"], &["idle"]), SID_ARGS),
    entry("evidence", SubParser::Getopt(&[one(&["stage=s", "keep=s{1,} => \\@keep",
        "dispose=s{1,} => \\@dispose", "clone=s{1,} => \\@clone"])]), &[]),
    entry("handoff", args(&["part"], &[]), &[]).verbs(HANDOFF_VERBS),
    entry("handoff-state", args(&["sid", "ht", "root", "log-dir"], &[]), SID_ARGS),
    entry("handoff-turn", args(&["sid", "ht", "reason", "max-calls", "max-tokens", "nonce", "why",
        "root", "log-dir"], &[]), SID_ARGS).verbs(HANDOFF_TURN_VERBS),
    entry("heal-check", SubParser::Getopt(&[one(&["origin=s", "item=s", "bump"])]),
        &[sid("origin", SidForm::Ctx, Invalid::Usage)]),
    entry("hook", SubParser::Event, &[]),
    entry("ident", args(&["sid", "root", "log-dir"], &[]), SID_ARGS),
    entry("inventory", SubParser::Getopt(&[one(&[])]), &[]),
    entry("lane", SubParser::Getopt(&[one(&["lane=s", "if-free"])]), &[]),
    entry("ledger", args(&["sid", "cwd", "root", "log-dir", "transcript"],
        &["bucket", "delivered"]), SID_ARGS).verbs(LEDGER_VERBS),
    entry("locate", SubParser::Getopt(&[one(&["sid=s", "cwd=s", "arg=s"])]), SID_CTX_IGNORED),
    entry("log", args(&["sid", "stream", "json", "root", "log-dir", "disposable-root"], &["stdin"]),
        SID_ARGS),
    entry("measure", args(&["sid", "cwd", "nonce", "root", "log-dir", "queue-cmd",
        "disposable-root", "copy", "transcript", "budget-ms"], &["compact", "brief", "facts", "all"]), SID_ARGS),
    entry("migrate", args(&["root", "log-dir", "disposable-root"], &["apply"]), &[]),
    entry("notice", args(&["id", "sid", "root", "log-dir"], &[]), SID_ARGS).verbs(NOTICE_VERBS),
    entry("pin", SubParser::Getopt(&[one(&["sid=s", "resumed-from=s", "lane=s"])]),
        SID_CTX_IGNORED),
    entry("prev-copy", args(&["sid", "actor", "cwd", "root", "log-dir"], &["text"]), SID_ARGS),
    entry("project", SubParser::Getopt(&[
        GetoptForm { verb: Some("status"), spec: &["cwd=s", "json"] },
        GetoptForm { verb: Some("init"), spec: &["cwd=s"] },
        GetoptForm { verb: Some("copy"), spec: &["from=s", "ticket=s", "all", "apply", "cwd=s"] },
    ]), &[]),
    entry("prune", SubParser::Getopt(&[one(&["days=s", "min-mb=s", "root=s@", "protect=s@", "apply",
        "plan=s", "all"])]), &[]),
    entry("publish", SubParser::Getopt(&[one(&["stage=s", "slug=s", "status=s"])]), &[]),
    entry("queue", args(&["root", "log-dir"], &[]), &[]).verbs(QUEUE_VERBS),
    entry("queue-add", args(&["sid", "nonce", "file", "root", "log-dir"], &[]),
        &[sid("sid", SidForm::Args, Invalid::Exit0)]),
    entry("receipt", SubParser::Getopt(&[one(&["handoff=s", "relation=s", "tier=s", "calls=s",
        "drift=s", "bg=s", "questions=s", "adopt=s", "cmds-asked=s", "cmds-run=s",
        "approvals=s"])]), &[]),
    entry("reconcile", args(&["sid", "transcript", "cwd", "root", "log-dir", "disposable-root"],
        &["final", "orphans", "full"]), SID_ARGS),
    entry("report", SubParser::Manual, &[]),
    entry("restart", args(&["sid", "root", "log-dir", "route", "launch", "job-dir", "from", "to",
        "model", "seen-mode", "seen-at", "turn-at", "now-ms", "nonce", "continue", "mode",
        "effort", "load-id", "state", "exiting-at", "short", "wait-ms"], &["bg"]), SID_ARGS),
    entry("restore-evidence", SubParser::Getopt(&[one(&["to=s"])]), &[]),
    entry("risk", SubParser::Getopt(&[one(&["cmd-file=s", "source=s", "cwd=s"])]), &[]),
    entry("rulings", args(&["sid", "cwd", "root", "log-dir", "transcript"],
        &["bucket", "delivered"]), SID_ARGS).verbs(RULINGS_VERBS),
    entry("save-copy", args(&["sid", "nonce", "from", "writer", "scope", "form", "agent", "tokens", "cwd",
        "transcript", "root", "log-dir"], &[]), SID_ARGS),
    entry("settings", args(&["plan", "root", "log-dir", "tier"], &["apply", "all", "json"]),
        SID_EXIT0).verbs(SETTINGS_VERBS),
    entry("smoke", args(&["sid", "claude", "types", "root", "log-dir"], &["skip-cli"]), SID_ARGS),
    entry("stamp", SubParser::Getopt(&[one(&["stage=s"])]), &[]),
    entry("stash", SubParser::Getopt(&[one(&[])]), &[]),
    entry("status", args(&["sid", "root", "log-dir", "cwd"], &[]), SID_ARGS),
    entry("sweep", args(&["sid", "nonce", "transcript", "cwd", "root", "log-dir", "disposable-root",
        "quota-mb"], &[]), SID_ARGS),
    entry("trial-measure", args(&["sid", "cwd", "cc-version", "budget-ms", "root", "log-dir"], &[]),
        SID_ARGS),
    entry("trial-save", args(&["sid", "root", "log-dir"], &[]), SID_ARGS),
    entry("usage", args(&["sid"], &["stdin"]), SID_EXIT0),
    entry("verify", SubParser::Getopt(&[one(&[])]), &[]),
    entry("wait", SubParser::Getopt(&[one(&["for=s@", "while=s@", "max=s", "stall=s",
        "deadline=s"])]), &[]),
    entry("watch", SubParser::Manual, &[sid("sid", SidForm::WatchPrune, Invalid::Usage)]),
];

pub fn sub_spec(name: &str) -> Option<&'static SubSpec> {
    SUBS.iter().find(|s| s.name == name)
}

// ------------------------------------------------------------------- PF-2 and PF-3 (strict)

/// PF-2's reason (tests/contract/cli.json port_fixes): an argument after the
/// subcommand whose last byte is a newline, refused before the parse. The stderr line is
/// `usage: an argument ends with a newline`, `<sub>: usage: ...` for a getopt subcommand.
pub const NEWLINE_REASON: &str = "an argument ends with a newline";

/// PF-2: whether a word after the subcommand (a verb, a flag, a value or a positional) ends in
/// a newline. Each parse entry point asks it first; a hand loop (watch, report) asks it before
/// its loop (their slices), and `hook` never does (rule hook-quiet).
pub fn ends_with_newline<'a>(mut words: impl Iterator<Item = &'a [u8]>) -> bool {
    words.any(|w| w.ends_with(b"\n"))
}

/// args::parse after PF-2's check, then PF-3's checks on what Perl took (Perl's own usage
/// errors come first, with Perl's texts). In argv order, the first of:
/// - an empty value given with `=` (`--root=`): `usage: --root needs a value` (Getopt::Long
///   refuses `--stage=` the same way); `--root ''`, an empty value as its own word, stays as
///   Perl takes it (the unset rule's '');
/// - a positional past the first `max_rest`, after `--` too (Perl leaves them unread): `usage:
///   unexpected argument <word>` (a single-dash word such as `-x` is a positional).
///
/// queue-add, which never exits 64 (cli.json), maps any Err of its parse to `NOT QUEUED
/// (invalid): usage queue-add ...` with exit 0, as its `eval` around args::parse does
/// (queue-add.pl:128-131), so these refusals reach it as that answer.
fn parse_strict(argv: &[Vec<u8>], spec: &ArgsSpec, max_rest: usize) -> Result<Parsed, Usage> {
    if ends_with_newline(argv.iter().map(Vec::as_slice)) {
        return Err(Usage::new(&format!("usage: {NEWLINE_REASON}")));
    }
    let p = parse(argv, spec)?;
    let mut rest = 0;
    let mut positional = |w: &[u8]| {
        rest += 1;
        if rest > max_rest {
            let mut u = b"usage: unexpected argument ".to_vec();
            u.extend_from_slice(w);
            return Err(Usage(u));
        }
        Ok(())
    };
    let mut i = 0;
    while i < argv.len() {
        let x = &argv[i];
        i += 1;
        if x == b"--" {
            for w in &argv[i..] {
                positional(w)?;
            }
            break;
        }
        match flag_word(x) {
            None => positional(x)?,
            Some((name, Some(v))) => {
                if v.is_empty() {
                    let k = String::from_utf8_lossy(name);
                    return Err(Usage::new(&format!("usage: --{k} needs a value")));
                }
            }
            Some((name, None)) => {
                let k = String::from_utf8_lossy(name);
                if !spec.bools.contains(&k.as_ref()) {
                    i += 1; // parse found the value there
                }
            }
        }
    }
    Ok(p)
}

/// The reason an option given in a form no caller sends is refused (PF-3).
fn form_reason(name: &str, takes_value: bool) -> String {
    let value = if takes_value { " VALUE" } else { "" };
    format!("Option {name} takes the form --{name}{value}")
}

/// skills::cli::opts (`cli_opts`) after PF-2's check, then PF-3's form check on what
/// Getopt::Long took (its own warnings come first, with their texts): an option given with the
/// `-` or `+` prefix (`-stage x`, `+stage x`, `-stage=x`, `+stage=x`, `-if-free`), which no
/// caller sends, is `Option stage takes the form --stage VALUE` (a flag: `Option if-free takes
/// the form --if-free`), the first one in argv order. `--stage=x` is taken as Perl takes it
/// (cli.json rule getopt-forms). The reason's stderr line is
/// `<sub>: usage: <reason>` (`getopt_usage_line`). The getopt subcommands already refuse a
/// positional they do not read (cli.json `positionals_extra` usage), so this adds no count.
fn cli_opts_strict(argv: &[Vec<u8>], spec: &[&str]) -> Result<GOpts, GetoptError> {
    if ends_with_newline(argv.iter().map(Vec::as_slice)) {
        return Err(GetoptError::Usage(ascii(NEWLINE_REASON)));
    }
    let words: Vec<PStr> = argv.iter().map(|w| text(w)).collect();
    let mut other = Vec::new();
    let g = getopt_traced(&words, spec, posixly_correct(), Some(&mut other))?;
    if let Some(o) = other.first() {
        return Err(GetoptError::Usage(ascii(&form_reason(
            &o.name,
            o.takes_value,
        ))));
    }
    Ok(g)
}

/// A count value of receipt (`--calls N`, `--questions N`, `--cmds-asked N`;
/// skills/session_cmds.pm:112-116; and each `status=count` pair's count in `--bg`,
/// session_cmds.pm:121's `=(\d{1,4})\z`): ASCII digits only, 1 to `max_digits` of them,
/// nothing after; `ascii_count(v, 4)` for each (PF-4). Perl's `\d{1,4}` runs on the decoded
/// argument (skills::cli::main decodes argv), where `\d` also takes other scripts' digits
/// (`--calls ١٢` and `--bg x=١٢` pass there); its usage texts (`--calls N`, `--bg
/// status=count,…`) stay.
pub fn ascii_count(v: &[u8], max_digits: usize) -> bool {
    (1..=max_digits).contains(&v.len()) && v.iter().all(u8::is_ascii_digit)
}

/// PF-3's args subcommands (cli.json port_fixes PF-3 `subcommands`; a test holds the two lists
/// together): the ones that refuse a positional word they do not read. 0.1.11's args
/// subcommands (cache, migrate, queue, restart, settings, trial-measure, trial-save, usage) are
/// not among them: their words stay in the rest list, as in Perl, whose own checks read them
/// (restart's verb, settings' keys, queue's program).
pub const PF3_SUBCOMMANDS: &[&str] = &[
    "ident",
    "dispatch",
    "prev-copy",
    "checkpoint",
    "save-copy",
    "sweep",
    "claim",
    "measure",
    "log",
    "reconcile",
    "status",
    "smoke",
    "handoff-turn",
    "handoff-state",
    "queue-add",
    "notice",
];

impl SubSpec {
    /// The positionals an args subcommand may give past its parse (cli.json `positionals`):
    /// `measure <handoff>` without --compact, whose own check refuses any count but one with
    /// its usage text, so no limit here; none for the other PF-3 subcommands (handoff-turn's
    /// and notice's verb is argv[0], taken before the parse); no limit outside PF-3.
    fn max_rest(&self, p: &Parsed) -> usize {
        if !PF3_SUBCOMMANDS.contains(&self.name) || (self.name == "measure" && !p.truthy("compact"))
        {
            usize::MAX
        } else {
            0
        }
    }

    /// This args subcommand's strict parse (PF-2, PF-3). `verb`: for a subcommand with
    /// `args_verbs` (handoff-turn, notice), the argv[0] its Perl body shifts (None: argv was
    /// empty); None for any other. `argv`: what Perl's body hands args::parse (the words after
    /// the verb). First PF-2 (the verb or a word ending in a newline: `usage: an argument ends
    /// with a newline`), then the verb as an exact word with Perl's usage line, before or after
    /// args::parse as Perl checks it, then `parse_strict` (args::parse and PF-3). None for a
    /// subcommand of another parser, or a verb given to a subcommand without verbs.
    pub fn parse_args_strict(
        &self,
        verb: Option<&[u8]>,
        argv: &[Vec<u8>],
    ) -> Option<Result<Parsed, Usage>> {
        let spec = self.args_spec()?;
        let verb_ok = match (self.args_verbs, verb) {
            (None, None) => true,
            (None, Some(_)) => return None,
            (Some(v), w) => w.is_some_and(|w| v.words.iter().any(|x| x.as_bytes() == w)),
        };
        if ends_with_newline(verb.into_iter().chain(argv.iter().map(Vec::as_slice))) {
            return Some(Err(Usage::new(&format!("usage: {NEWLINE_REASON}"))));
        }
        let verb_usage = || Usage(self.args_verbs.map_or("", |v| v.usage).as_bytes().to_vec());
        if !verb_ok && self.args_verbs.is_some_and(|v| v.before_parse) {
            return Some(Err(verb_usage()));
        }
        // a verb with a parse of its own: its word first, then its lists
        if let Some(own) = self
            .args_verbs
            .and_then(|v| v.own.iter().find(|o| verb == Some(o.verb.as_bytes())))
        {
            let skip = match own.word {
                Some(w) if argv.first().map(Vec::as_slice) != Some(w.as_bytes()) => {
                    return Some(Err(Usage(own.usage.as_bytes().to_vec())));
                }
                Some(_) => 1,
                None => 0,
            };
            let spec = ArgsSpec {
                known: Some(own.known),
                bools: own.bools,
                multi: &[],
            };
            return Some(match parse(&argv[skip..], &spec) {
                Ok(_) => parse_strict(&argv[skip..], &spec, usize::MAX),
                Err(u) => Err(u),
            });
        }
        let p = match parse(argv, &spec) {
            Ok(p) => p,
            Err(u) => return Some(Err(u)),
        };
        if !verb_ok {
            return Some(Err(verb_usage()));
        }
        Some(parse_strict(argv, &spec, self.max_rest(&p)))
    }

    /// This getopt subcommand's parse for `verb` under the strict rules (`cli_opts_strict`: PF-2,
    /// Getopt::Long, the one option form). A verb ending in a newline is PF-2's refusal too.
    /// None for a subcommand of another parser, or a verb it does not have.
    pub fn getopt_strict(
        &self,
        verb: Option<&str>,
        argv: &[Vec<u8>],
    ) -> Option<Result<GOpts, GetoptError>> {
        if matches!(self.parser, SubParser::Getopt(_)) && verb.is_some_and(|v| v.ends_with('\n')) {
            return Some(Err(GetoptError::Usage(ascii(NEWLINE_REASON))));
        }
        let spec = self.getopt_spec(verb)?;
        Some(cli_opts_strict(argv, spec))
    }
}

// ------------------------------------------------------------------------------ __test

/// This module's `__test` builtins (testcmd.rs): `args_parse` (the header's line format).
pub fn test_builtins() -> &'static [Builtin] {
    &[Builtin {
        name: "args_parse",
        run: args_parse,
    }]
}

fn strs(v: Option<&Tv>, what: &str) -> Result<Vec<String>, String> {
    let Some(v) = v else { return Ok(Vec::new()) };
    v.as_arr()
        .ok_or(format!("{what} is not a list"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(str::to_string)
                .ok_or(format!("{what}: not a string"))
        })
        .collect()
}

fn gval_tv(v: &GVal) -> Tv {
    match v {
        GVal::Str(p) => Tv::text(&p.b),
        GVal::Num(n) => Tv::Num(num_text(*n)),
        GVal::List(l) => Tv::Arr(l.iter().map(gval_tv).collect()),
    }
}

fn args_answer(r: Result<Parsed, Usage>) -> Tv {
    match r {
        Err(u) => Tv::Obj(vec![("usage".into(), Tv::text(&u.0))]),
        Ok(p) => {
            let opt = p
                .opt
                .iter()
                .map(|(k, v)| {
                    let t = match v {
                        AVal::One => Tv::num(1),
                        AVal::Str(s) => Tv::text(s),
                        AVal::Multi(l) => Tv::Arr(l.iter().map(|s| Tv::text(s)).collect()),
                    };
                    (k.clone(), t)
                })
                .collect();
            let rest = p.rest.iter().map(|s| Tv::text(s)).collect();
            Tv::Obj(vec![
                ("opt".into(), Tv::Obj(opt)),
                ("rest".into(), Tv::Arr(rest)),
            ])
        }
    }
}

fn getopt_answer(r: Result<GOpts, GetoptError>) -> Result<Tv, String> {
    match r {
        Err(GetoptError::Spec(e)) => Err(e),
        Err(GetoptError::Usage(why)) => Ok(Tv::Obj(vec![("usage".into(), Tv::text(&why.b))])),
        Ok(g) => {
            let opt = g.opt.iter().map(|(k, v)| (k.clone(), gval_tv(v))).collect();
            let arrays = g
                .arrays
                .iter()
                .map(|(k, v)| (k.clone(), Tv::Arr(v.iter().map(gval_tv).collect())))
                .collect();
            let rest = g.rest.iter().map(|p| Tv::text(&p.b)).collect();
            Ok(Tv::Obj(vec![
                ("opt".into(), Tv::Obj(opt)),
                ("arrays".into(), Tv::Obj(arrays)),
                ("rest".into(), Tv::Arr(rest)),
            ]))
        }
    }
}

fn args_parse(ctx: &Ctx, input: &Tv) -> Result<Tv, String> {
    let argv: Vec<Vec<u8>> = input
        .get("argv")
        .and_then(Tv::as_arr)
        .ok_or("no argv list")?
        .iter()
        .map(|w| ctx.bytes(w))
        .collect::<Result<_, _>>()?;
    if let Some(name) = input.get("sub") {
        let name = name.as_str().ok_or("sub is not a string")?;
        let s = sub_spec(name).ok_or(format!("unknown subcommand {name}"))?;
        let verb = input.get("verb").and_then(Tv::as_str);
        match input.get("strict") {
            None | Some(Tv::Bool(false)) => {}
            Some(Tv::Bool(true)) => {
                if let Some(r) = s.parse_args_strict(verb.map(str::as_bytes), &argv) {
                    return Ok(args_answer(r));
                }
                let r = s
                    .getopt_strict(verb, &argv)
                    .ok_or(format!("{name}: no parse for verb {verb:?} in this table"))?;
                return getopt_answer(r);
            }
            Some(_) => return Err("strict is not a boolean".into()),
        }
        // a verb with a parse of its own: argv is what follows its word
        if let Some(a) = s.args_spec_for(verb) {
            return Ok(args_answer(parse(&argv, &a)));
        }
        let spec = s
            .getopt_spec(verb)
            .ok_or(format!("{name}: no parse for verb {verb:?} in this table"))?;
        return getopt_answer(cli_opts(&argv, spec));
    }
    match input.get("parser").and_then(Tv::as_str) {
        Some("args") => {
            let known = match input.get("known") {
                Some(k) => Some(strs(Some(k), "known")?),
                None => None,
            };
            let bools = strs(input.get("bools"), "bools")?;
            let multi = strs(input.get("multi"), "multi")?;
            let known_r: Option<Vec<&str>> = known
                .as_ref()
                .map(|k| k.iter().map(String::as_str).collect());
            let bools_r: Vec<&str> = bools.iter().map(String::as_str).collect();
            let multi_r: Vec<&str> = multi.iter().map(String::as_str).collect();
            let spec = ArgsSpec {
                known: known_r.as_deref(),
                bools: &bools_r,
                multi: &multi_r,
            };
            Ok(args_answer(parse(&argv, &spec)))
        }
        Some("getopt") => {
            let spec = strs(input.get("spec"), "spec")?;
            let spec_r: Vec<&str> = spec.iter().map(String::as_str).collect();
            getopt_answer(cli_opts(&argv, &spec_r))
        }
        _ => Err("parser is not args or getopt, and no sub".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::repo_dir;

    fn cli() -> Tv {
        let t = std::fs::read(repo_dir().join("tests/contract/cli.json")).unwrap();
        Tv::parse(&t).unwrap()
    }

    fn b(s: &str) -> Vec<u8> {
        s.as_bytes().to_vec()
    }

    fn tv_strs(v: &Tv) -> Vec<String> {
        v.as_arr()
            .unwrap()
            .iter()
            .map(|x| x.as_str().unwrap().to_string())
            .collect()
    }

    fn rule_vectors(c: &Tv, prefix: &str) -> Vec<Tv> {
        let rules = c.get("rules").unwrap().as_arr().unwrap();
        let r = rules
            .iter()
            .find(|r| {
                r.get("fact")
                    .and_then(Tv::as_str)
                    .is_some_and(|f| f.starts_with(prefix))
                    && r.get("vectors").is_some()
            })
            .unwrap_or_else(|| panic!("no rule {prefix}"));
        r.get("vectors").unwrap().as_arr().unwrap().to_vec()
    }

    fn opt_tv(o: &Tv) -> Vec<(String, Tv)> {
        let mut v: Vec<(String, Tv)> = match o {
            Tv::Obj(kv) => kv.clone(),
            _ => panic!("not an object"),
        };
        v.sort_by(|a, b| a.0.cmp(&b.0));
        v
    }

    /// On Windows a flag's path is kept with `/`, and no other value is touched.
    #[test]
    fn a_path_flag_in_one_form() {
        let w = |flag: &str, v: &str| path_value(flag, v.into(), OsKind::Windows);
        assert_eq!(w("cwd", r"c:\w\repo"), b"C:/w/repo");
        assert_eq!(w("protect", r"..\x"), b"../x");
        assert_eq!(w("resumed-from", r"C:\h.md"), b"C:/h.md");
        assert_eq!(w("json", r#"{"a":"\n"}"#), br#"{"a":"\n"}"#);
        assert_eq!(path_value("cwd", r"a\b".into(), OsKind::Unix), br"a\b");
    }

    #[test]
    fn args_rule_vectors_of_cli_json() {
        let c = cli();
        let vs = rule_vectors(&c, "parser args: `--key value`");
        assert_eq!(vs.len(), 12);
        for v in vs {
            let argv: Vec<Vec<u8>> = tv_strs(v.get("argv").unwrap())
                .iter()
                .map(|s| b(s))
                .collect();
            let note = v.get("note").and_then(Tv::as_str).unwrap_or("");
            let bools: &[&str] = if note.contains("bools") { &["b"] } else { &[] };
            let multi: &[&str] = if note.contains("multi") { &["m"] } else { &[] };
            let spec = ArgsSpec {
                known: None,
                bools,
                multi,
            };
            let got = args_answer(parse(&argv, &spec));
            if let Some(e) = v.get("error") {
                assert_eq!(v.get("exit").and_then(Tv::as_i64), Some(64));
                assert_eq!(got.get("usage"), Some(e), "{argv:?}");
                continue;
            }
            assert_eq!(
                opt_tv(got.get("opt").unwrap()),
                opt_tv(v.get("opt").unwrap()),
                "{argv:?}"
            );
            assert_eq!(got.get("rest"), v.get("rest"), "{argv:?}");
        }
    }

    #[test]
    fn getopt_rule_vectors_of_cli_json() {
        let c = cli();
        let vs = rule_vectors(&c, "parser getopt: Getopt::Long");
        assert_eq!(vs.len(), 16);
        let mut eq_forms = 0;
        for v in vs {
            let spec = tv_strs(v.get("spec").unwrap());
            let spec_r: Vec<&str> = spec.iter().map(String::as_str).collect();
            let argv: Vec<PStr> = tv_strs(v.get("argv").unwrap())
                .iter()
                .map(|s| text(s.as_bytes()))
                .collect();
            let got = getopt_answer(getopt(&argv, &spec_r, false)).unwrap();
            // the strict parse (PF-2, PF-3) gives Perl's answer for every form the rule records but
            // the `-` and `+` prefixes, which none of its vectors uses as an option:
            // `--tag=b`, `--f=1` and `--stage=` included (`--name=value` is taken)
            let words: Vec<Vec<u8>> = argv.iter().map(|w| w.b.clone()).collect();
            if !posixly_correct() {
                let strict = getopt_answer(cli_opts_strict(&words, &spec_r)).unwrap();
                assert_eq!(strict.to_json(), got.to_json(), "strict {spec:?} {argv:?}");
                eq_forms += usize::from(
                    words
                        .iter()
                        .any(|w| w.starts_with(b"--") && w.len() > 2 && w[2..].contains(&b'=')),
                );
            }
            if let Some(e) = v.get("error") {
                assert_eq!(v.get("exit").and_then(Tv::as_i64), Some(64));
                assert_eq!(got.get("usage"), Some(e), "{spec:?} {argv:?}");
                continue;
            }
            let want_opt = v.get("opt").cloned().unwrap_or(Tv::Obj(vec![]));
            assert_eq!(
                opt_tv(got.get("opt").unwrap()),
                opt_tv(&want_opt),
                "{spec:?}"
            );
            if let Some(k) = v.get("keep") {
                assert_eq!(got.get("arrays").unwrap().get("keep"), Some(k), "{spec:?}");
            }
            assert_eq!(got.get("rest"), v.get("rest"), "{spec:?}");
        }
        if !posixly_correct() {
            assert!(eq_forms >= 3, "{eq_forms} `--name=value` vectors");
        }
    }

    #[test]
    fn decode_vectors_of_cli_json() {
        let c = cli();
        let vs = rule_vectors(&c, "parser getopt: each argument is decoded");
        // the byte vectors (the argv ones are the subcommand's output, the wait slice's)
        let vs: Vec<Tv> = vs
            .into_iter()
            .filter(|v| v.get("bytes").is_some())
            .collect();
        assert_eq!(vs.len(), 9);
        for v in vs {
            let hex = v.get("bytes").and_then(Tv::as_str).unwrap();
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            let p = text(&bytes);
            assert_eq!(Tv::Bool(p.utf8), *v.get("decoded").unwrap(), "{hex}");
            let mut chars = Vec::new();
            let mut i = 0;
            while i < p.b.len() {
                let (c, n) = if p.utf8 {
                    char_at(&p.b, i).unwrap()
                } else {
                    (p.b[i] as u64, 1)
                };
                chars.push(format!("{c:X}"));
                i += n;
            }
            assert_eq!(chars, tv_strs(v.get("chars").unwrap()), "{hex}");
        }
    }

    #[test]
    fn extended_utf8_boundaries_as_perl_5_34() {
        // (hex, decoded) from perl 5.34.1's utf8::decode.
        let cases = [
            ("F888808080", true),
            ("F887BFBFBF", false),
            ("FC83BFBFBFBF", false),
            ("FE828080808080", true),
            ("FE81BFBFBFBFBF", false),
            ("FEBFBFBFBFBFBF", true),
            ("FF808080808081808080808080", true),
            ("FF8087BFBFBFBFBFBFBFBFBFBF", true),
            ("FF808880808080808080808080", false),
            ("FF808080808080BFBFBFBFBFBF", false),
            ("FF8090808080808080808080", false),
            ("E080AF", false),
            ("F08F8080", false),
            ("EDBFBF", true),
            ("EFBFBF", true),
            ("C380C3", false),
            ("C2", false),
        ];
        for (hex, want) in cases {
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
                .collect();
            assert_eq!(text(&bytes).utf8, want, "{hex}");
        }
    }

    #[test]
    fn settings_flags_are_flag_alias() {
        let c = cli();
        let names: Vec<String> = c
            .get("settings_flags")
            .unwrap()
            .as_arr()
            .unwrap()
            .iter()
            .map(|f| f.get("name").unwrap().as_str().unwrap().to_string())
            .collect();
        assert_eq!(names, FLAG_ALIAS);
    }

    /// cli.json's getopt_spec of a table spec (the `=> \@x` link is the Perl source's).
    fn bare(spec: &str) -> &str {
        spec.split(" => ").next().unwrap()
    }

    #[test]
    fn table_matches_cli_json_for_every_flag() {
        let c = cli();
        let subs = c.get("subcommands").unwrap();
        let mut names: Vec<&str> = subs.keys().collect();
        names.sort();
        assert_eq!(names, SUBS.iter().map(|s| s.name).collect::<Vec<_>>());
        let mut flags_checked = 0;
        for s in SUBS {
            let cs = subs.get(s.name).unwrap();
            let parser = cs.get("parser").unwrap().as_str().unwrap();
            let flags = cs.get("flags").unwrap().as_arr().unwrap();
            match s.parser {
                SubParser::Args { known, bools } => {
                    assert_eq!(parser, "args", "{}", s.name);
                    let own = s.args_verbs.map_or(&[][..], |v| v.own);
                    // a verb with a parse of its own (cli.json own_parse): its flags; the main
                    // parse has every other flag, and a listed flag whose verbs name a main verb
                    let owned = |verb: &str| -> Vec<String> {
                        cs.get("verbs")
                            .and_then(|v| v.get(verb))
                            .and_then(|v| v.get("own_parse"))
                            .and_then(|o| o.get("flags"))
                            .map(tv_strs)
                            .unwrap_or_default()
                    };
                    for o in own {
                        assert!(
                            !owned(o.verb).is_empty(),
                            "{} {}: no own_parse",
                            s.name,
                            o.verb
                        );
                    }
                    let mut want_v = Vec::new();
                    let mut want_b = Vec::new();
                    let mut own_v: Vec<(&str, &str)> = Vec::new();
                    let mut own_b: Vec<(&str, &str)> = Vec::new();
                    for f in flags {
                        let name = f.get("name").unwrap().as_str().unwrap();
                        assert_eq!(f.get("repeatable"), Some(&Tv::Bool(false)), "{}", s.name);
                        let takes = f.get("takes").unwrap().as_str().unwrap();
                        let fverbs: Vec<String> = f.get("verbs").map(tv_strs).unwrap_or_default();
                        let mut listed = false;
                        for o in own {
                            if owned(o.verb).iter().any(|x| x == name) {
                                listed = true;
                                // a flag entry for other verbs (rulings' main `sid`) is not
                                // this verb's entry
                                if !fverbs.is_empty() && !fverbs.iter().any(|v| v == o.verb) {
                                    continue;
                                }
                                if takes == "value" {
                                    own_v.push((o.verb, name));
                                } else {
                                    own_b.push((o.verb, name));
                                }
                            }
                        }
                        let main =
                            !listed || fverbs.iter().any(|v| !own.iter().any(|o| o.verb == v));
                        if main {
                            match takes {
                                "value" => want_v.push(name),
                                "bool" => want_b.push(name),
                                t => panic!("{} {name}: takes {t}", s.name),
                            }
                        }
                        flags_checked += 1;
                    }
                    assert_eq!(known, &want_v[..], "{} known", s.name);
                    assert_eq!(bools, &want_b[..], "{} bools", s.name);
                    for o in own {
                        let k: Vec<&str> = own_v
                            .iter()
                            .filter(|x| x.0 == o.verb)
                            .map(|x| x.1)
                            .collect();
                        let b: Vec<&str> = own_b
                            .iter()
                            .filter(|x| x.0 == o.verb)
                            .map(|x| x.1)
                            .collect();
                        assert_eq!(o.known, &k[..], "{} {} known", s.name, o.verb);
                        assert_eq!(o.bools, &b[..], "{} {} bools", s.name, o.verb);
                    }
                }
                SubParser::Getopt(forms) => {
                    assert_eq!(parser, "getopt", "{}", s.name);
                    let verbs: Vec<String> = match cs.get("verbs") {
                        Some(Tv::Obj(kv)) if forms.iter().any(|f| f.verb.is_some()) => {
                            kv.iter().map(|(k, _)| k.clone()).collect()
                        }
                        _ => Vec::new(),
                    };
                    let mut want: Vec<(Option<String>, String, String, bool)> = Vec::new();
                    for f in flags {
                        let name = f.get("name").unwrap().as_str().unwrap().to_string();
                        let spec = f.get("getopt_spec").unwrap().as_str().unwrap().to_string();
                        let rep = f.get("repeatable") == Some(&Tv::Bool(true));
                        let fverbs = f.get("verbs").map(tv_strs);
                        match fverbs {
                            Some(vs) => {
                                for v in vs {
                                    want.push((Some(v), name.clone(), spec.clone(), rep));
                                }
                            }
                            None => want.push((None, name.clone(), spec.clone(), rep)),
                        }
                        flags_checked += 1;
                    }
                    let mut have = Vec::new();
                    for f in forms {
                        if let Some(v) = f.verb {
                            assert!(verbs.iter().any(|x| x == v), "{} verb {v}", s.name);
                        }
                        for sp in f.spec {
                            let t = compile(&[sp]).unwrap();
                            let ctl = &t.ctls[0];
                            let rep = ctl.array || ctl.link.is_some() || ctl.amax.is_none();
                            have.push((
                                f.verb.map(str::to_string),
                                ctl.cname.clone(),
                                bare(sp).to_string(),
                                rep,
                            ));
                        }
                    }
                    want.sort();
                    have.sort();
                    assert_eq!(have, want, "{}", s.name);
                    let takes_ok = flags.iter().all(|f| {
                        let spec = f.get("getopt_spec").unwrap().as_str().unwrap();
                        let takes = f.get("takes").unwrap().as_str().unwrap();
                        (takes == "bool") == !spec.contains('=')
                    });
                    assert!(takes_ok, "{} takes", s.name);
                }
                SubParser::Manual => assert_eq!(parser, "manual", "{}", s.name),
                SubParser::Event => assert_eq!(parser, "event", "{}", s.name),
            }
        }
        assert!(flags_checked > 150, "{flags_checked} flags");
    }

    #[test]
    fn linked_specs_are_the_perl_sources() {
        let dir = repo_dir().join("plugin/helper/lib/skills");
        let mut src = String::new();
        for e in std::fs::read_dir(&dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "pm") {
                src.push_str(&std::fs::read_to_string(&p).unwrap());
            }
        }
        let mut linked = 0;
        for s in SUBS {
            let SubParser::Getopt(forms) = s.parser else {
                continue;
            };
            for f in forms {
                for sp in f.spec {
                    match sp.split_once(" => \\@") {
                        Some((spec, arr)) => {
                            let perl = format!("'{spec}' => \\my @{arr}");
                            assert!(src.contains(&perl), "{}: {perl}", s.name);
                            linked += 1;
                        }
                        None => {
                            let perl = format!("'{sp}' =>");
                            assert!(!src.contains(&perl), "{}: {sp} is linked in Perl", s.name);
                        }
                    }
                }
            }
        }
        assert_eq!(linked, 3);
    }

    #[test]
    fn sid_forms_match_cli_json() {
        let c = cli();
        let subs = c.get("subcommands").unwrap();
        let mut seen = 0;
        for s in SUBS {
            let flags = subs
                .get(s.name)
                .unwrap()
                .get("flags")
                .unwrap()
                .as_arr()
                .unwrap();
            let mut want: Vec<(String, String, String, String)> = Vec::new();
            for f in flags {
                let Some(fm) = f.get("form") else { continue };
                // the session-id forms (cli.json gives every checked flag a form)
                let name = f.get("name").unwrap().as_str().unwrap();
                if !(name == "sid" || (s.name == "heal-check" && name == "origin")) {
                    continue;
                }
                // several sites of one check (rulings, ledger) are a list: they all carry the
                // same pattern, end and exit, which the first with a pattern gives
                let fm = match fm {
                    Tv::Arr(l) => l.iter().find(|x| x.get("pattern").is_some()).unwrap(),
                    o => o,
                };
                let inv = match fm.get("invalid_exit").unwrap() {
                    Tv::Num(n) => n.clone(),
                    Tv::Str(s) => s.clone(),
                    o => panic!("{o:?}"),
                };
                want.push((
                    f.get("name").unwrap().as_str().unwrap().to_string(),
                    fm.get("pattern").unwrap().as_str().unwrap().to_string(),
                    fm.get("end").unwrap().as_str().unwrap().to_string(),
                    inv,
                ));
            }
            // rulings has one sid flag entry per verb set (pages, the others): one table form
            want.dedup();
            let have: Vec<(String, String, String, String)> = s
                .sid
                .iter()
                .map(|f| {
                    let inv = match f.invalid {
                        Invalid::Usage => "64",
                        Invalid::Exit0 => "0",
                        Invalid::Ignored => "ignored",
                    };
                    (
                        f.flag.to_string(),
                        f.form.pattern().to_string(),
                        f.form.end().to_string(),
                        inv.to_string(),
                    )
                })
                .collect();
            assert_eq!(have, want, "{}", s.name);
            seen += have.len();
        }
        assert_eq!(seen, 30);
    }

    #[test]
    fn sid_form_edges() {
        let a = SidForm::Args;
        assert!(a.perl_check(b"a"));
        assert!(a.perl_check(b"abc12345\n"));
        assert!(!a.perl_check(b"abc12345\n\n"));
        assert!(!a.perl_check(b"\n"));
        assert!(!a.perl_check(b""));
        assert!(!a.perl_check(b".abc"));
        assert!(a.perl_check(b"a.b_c-d"));
        assert!(a.perl_check(&[b'a'; 128]));
        assert!(!a.perl_check(&[b'a'; 129]));
        let c = SidForm::Ctx;
        assert!(c.perl_check(b"abcd_123"));
        assert!(!c.perl_check(b"abcd123"));
        assert!(!c.perl_check(b"abcd1234\n"));
        assert!(!c.perl_check(b"abcd.1234"));
        assert!(c.perl_check(&[b'a'; 64]));
        assert!(!c.perl_check(&[b'a'; 65]));
        let w = SidForm::WatchPrune;
        assert!(w.perl_check(b"abcd-123"));
        assert!(!w.perl_check(b"abcd_123"));
        assert!(!w.perl_check(b"-abcd123"));
        // PF-2: the native reading refuses a final newline in every form, and is
        // Perl's otherwise
        for f in [SidForm::Args, SidForm::Ctx, SidForm::WatchPrune] {
            assert!(!f.valid(b"abcd1234\n"), "{f:?}");
            assert!(f.valid(b"abcd1234"), "{f:?}");
            assert!(!f.valid(b"abcd1234\n\n"), "{f:?}");
            for s in [
                &b"a"[..],
                b"abcd_123",
                b"abcd-123",
                b"a.b",
                b"",
                b".abc",
                &[b'a'; 129],
            ] {
                assert_eq!(f.valid(s), f.perl_check(s), "{f:?} {s:?}");
            }
        }
        assert!(!valid_sid(b"abc12345\n"));
        assert!(valid_sid(b"abc12345"));
    }

    #[test]
    fn need_and_sid_arg() {
        let spec = ArgsSpec {
            known: Some(&["sid", "ht"]),
            bools: &["b"],
            multi: &[],
        };
        let p = parse(&[b("--sid="), b("--b")], &spec).unwrap();
        assert_eq!(
            sid_arg(&p),
            Err(Usage::new(
                "usage: --sid is required (no session id; this command works on one session's \
                 state and never runs without its id)"
            ))
        );
        let p = parse(&[b("--sid"), b("--root"), b("X")], &spec).unwrap();
        assert_eq!(
            sid_arg(&p),
            Err(Usage::new("usage: --sid is not a session id"))
        );
        assert_eq!(p.rest, vec![b("X")]);
        // PF-2: Perl's `$` takes the final newline (ident exits 0); the native refuses it
        let p = parse(&[b("--sid"), b("abc12345\n")], &spec).unwrap();
        assert_eq!(
            sid_arg(&p),
            Err(Usage::new("usage: --sid is not a session id"))
        );
        let p = parse(&[b("--sid"), b("abc12345")], &spec).unwrap();
        assert_eq!(sid_arg(&p), Ok(&b"abc12345"[..]));
        assert_eq!(
            need(&p, &["ht"]),
            Err(Usage::new("usage: --ht is required"))
        );
        assert_eq!(
            Usage::new("usage: --ht is required").line(),
            b"usage: --ht is required\n"
        );
    }

    #[test]
    fn args_known_check_and_order() {
        let spec = ArgsSpec {
            known: Some(&["sid"]),
            bools: &["stdin"],
            multi: &[],
        };
        // settings flags pass; the first unknown flag argv gave is named.
        assert!(parse(&[b("--keep-days"), b("3"), b("--prod-patterns=x")], &spec).is_ok());
        assert_eq!(
            parse(&[b("--zz"), b("1"), b("--aa"), b("2")], &spec),
            Err(Usage::new("usage: unknown flag --zz"))
        );
        // a missing value is found during the loop, before the known check.
        assert_eq!(
            parse(&[b("--zz"), b("1"), b("--sid")], &spec),
            Err(Usage::new("usage: --sid needs a value"))
        );
        // not flags: an underscore, three dashes, `--=x`, a word after a newline.
        let p = parse(
            &[
                b("--log_dir"),
                b("---x"),
                b("--=x"),
                b("--sid\nx"),
                b("-sid"),
            ],
            &spec,
        )
        .unwrap();
        assert!(p.opt.is_empty());
        assert_eq!(p.rest.len(), 5);
        let p = parse(&[b("--stdin=0"), b("--sid=a\n")], &spec).unwrap();
        assert!(!p.truthy("stdin"));
        assert_eq!(p.value("sid"), Some(&b"a\n"[..]));
        let p = parse(&[b("--stdin")], &spec).unwrap();
        assert_eq!(p.get("stdin"), Some(&AVal::One));
        assert!(p.truthy("stdin"));
    }

    #[test]
    fn getopt_prefixes_and_posixly_correct() {
        let spec = ["sid=s", "bump"];
        let run = |argv: &[&str], posix: bool| {
            let w: Vec<PStr> = argv.iter().map(|s| text(s.as_bytes())).collect();
            getopt_answer(getopt(&w, &spec, posix)).unwrap().to_json()
        };
        // env.json POSIXLY_CORRECT notes.
        assert_eq!(
            run(&["+sid", "abc", "pos"], false),
            r#"{"opt":{"sid":"abc"},"arrays":{},"rest":["pos"]}"#
        );
        assert_eq!(
            run(&["+sid", "abc", "pos"], true),
            r#"{"opt":{},"arrays":{},"rest":["+sid","abc","pos"]}"#
        );
        for posix in [false, true] {
            for argv in [
                &["--sid", "abc"][..],
                &["-sid", "abc"],
                &["pos", "--sid", "abc"],
            ] {
                assert!(
                    run(argv, posix).contains(r#""sid":"abc""#),
                    "{argv:?} {posix}"
                );
            }
        }
        assert!(run(&["-sid=x"], false).contains(r#""sid":"x""#));
        assert_eq!(
            run(&["-sid=x"], true),
            r#"{"usage":"Unknown option: sid=x"}"#
        );
        assert_eq!(
            run(&["+", "-", "---a"], false),
            r#"{"usage":"Missing option after + Unknown option: -a"}"#
        );
        assert_eq!(
            run(&["--bump=1", "--sid"], false),
            r#"{"usage":"Option bump does not take an argument Option sid requires an argument"}"#
        );
    }

    #[test]
    fn getopt_usage_joins_as_perl() {
        // perl 5.34.1 / Getopt::Long 2.52 through skills::cli::opts: a flagged part upgrades a
        // byte part (FF becomes C3 BF), and \s strips U+00A0 only from a flagged part.
        let argv = [
            b"--zz\xc2\xa0".to_vec(),
            b"--q\xc2\xa0".to_vec(),
            b"--w\xff".to_vec(),
            b"+".to_vec(),
            b"-".to_vec(),
            b"---a".to_vec(),
        ];
        let w: Vec<PStr> = argv.iter().map(|x| text(x)).collect();
        let Err(GetoptError::Usage(why)) = getopt(&w, &["s=s"], false) else {
            panic!()
        };
        assert_eq!(
            why.b,
            b"Unknown option: zz Unknown option: q Unknown option: w\xc3\xbf Missing option after + Unknown option: -a"
        );
        assert!(why.utf8);
        let bytes_only = PStr::bytes(b"a\x85\xa0 \x0b");
        assert_eq!(strip_trailing_space(&bytes_only).b, b"a\x85\xa0");
        assert_eq!(
            getopt_usage_line("stamp", &why)[..15].to_vec(),
            b"stamp: usage: U"
        );
    }

    #[test]
    fn getopt_types_and_counts() {
        let run = |spec: &[&str], argv: &[&str]| {
            let w: Vec<PStr> = argv.iter().map(|s| text(s.as_bytes())).collect();
            getopt_answer(getopt(&w, spec, false)).unwrap().to_json()
        };
        assert_eq!(
            run(&["n=i"], &["--n", "1_000", "--n=+5\n"]),
            r#"{"opt":{"n":5},"arrays":{},"rest":[]}"#
        );
        assert_eq!(
            run(
                &["n=i@"],
                &["--n", "99999999999999999999", "--n", "-9223372036854775809"]
            ),
            r#"{"opt":{"n":[1e+20,-9.22337203685478e+18]},"arrays":{},"rest":[]}"#
        );
        assert_eq!(
            run(&["v+", "f!"], &["--v", "--v", "--nof", "--f"]),
            r#"{"opt":{"v":2,"f":1},"arrays":{},"rest":[]}"#
        );
        assert_eq!(
            run(&["p=s{2}"], &["--p", "a", "-b", "c"]),
            r#"{"opt":{"p":"-b"},"arrays":{},"rest":["c"]}"#
        );
        assert_eq!(
            run(&["p=s{2} => \\@p"], &["--p", "a"]),
            r#"{"usage":"Insufficient arguments for option p"}"#
        );
        assert_eq!(
            run(&["p=i{2} => \\@p"], &["--p", "1", "x"]),
            r#"{"usage":"Value \"x\" invalid for option p"}"#
        );
        assert_eq!(
            run(&["o:s"], &["--o", "--x"]),
            r#"{"usage":"Unknown option: x"}"#
        );
        assert_eq!(
            run(&["o:s", "x"], &["--o", "--x"]),
            r#"{"opt":{"o":"","x":1},"arrays":{},"rest":[]}"#
        );
        assert!(matches!(compile(&["a=f"]), Err(GetoptError::Spec(_))));
        assert!(matches!(compile(&["a=s{0}"]), Err(GetoptError::Spec(_))));
    }

    #[test]
    fn perl_number_text() {
        assert_eq!(g15(1e20), "1e+20");
        assert_eq!(g15(-9223372036854775809.0), "-9.22337203685478e+18");
        assert_eq!(g15(123456789012345.0), "123456789012345");
        assert_eq!(g15(1234567890123456.0), "1.23456789012346e+15");
        assert_eq!(g15(0.0001), "0.0001");
        assert_eq!(g15(0.00001), "1e-05");
        assert_eq!(g15(2.5), "2.5");
        assert_eq!(num_text(int_value(b"-0")), "0");
        assert_eq!(
            num_text(int_value(b"18446744073709551615")),
            "18446744073709551615"
        );
        assert_eq!(
            num_text(int_value(b"-9223372036854775808")),
            "-9223372036854775808"
        );
        assert_eq!(num_text(int_value(b"_5")), "5");
    }

    #[test]
    fn pf2_pf3_args_family() {
        let claim = sub_spec("claim").unwrap();
        let run = |argv: &[&[u8]]| {
            let a: Vec<Vec<u8>> = argv.iter().map(|w| w.to_vec()).collect();
            claim.parse_args_strict(None, &a).unwrap()
        };
        let usage = |s: &str| Err(Usage(s.as_bytes().to_vec()));
        let nl = "usage: an argument ends with a newline";
        // what Perl takes and no port fix touches: the same answer
        let ok: &[&[u8]] = &[
            b"--sid",
            b"abc12345",
            b"--nonce=deadbeef",
            b"--channel",
            b"-x",
        ];
        let a: Vec<Vec<u8>> = ok.iter().map(|w| w.to_vec()).collect();
        assert_eq!(run(ok), parse(&a, &claim.args_spec().unwrap()));
        // PF-2: a word ending in a newline (a value, the `=` form's value, a flag word, a
        // positional after --, a value Perl's own check would refuse) is refused before the
        // parse, so before Perl's own errors too
        for argv in [
            &[&b"--nonce"[..], b"deadbeef\n"][..],
            &[b"--sid", b"abc12345", b"--root=x\n"],
            &[b"--nonce\n", b"deadbeef"],
            &[b"--", b"x\n"],
            &[b"--sid", b"abc12345\n"],
            &[b"--sid=abc12345\n"],
            &[b"--channel", b"prompt.submit\n"],
            &[b"--channel\n"],
            &[b"--zz", b"1", b"x\n"],
            &[b"stray", b"--sid", b"\n"],
        ] {
            assert_eq!(run(argv), usage(nl), "{argv:?}");
        }
        // PF-3: a stray positional, anywhere, after -- too; argv order picks the first problem
        assert_eq!(
            run(&[b"stray", b"--sid", b"abc12345"]),
            usage("usage: unexpected argument stray")
        );
        assert_eq!(
            run(&[b"--sid", b"abc12345", b"--", b"x"]),
            usage("usage: unexpected argument x")
        );
        assert_eq!(
            run(&[b"-k", b"--nonce", b"a"]),
            usage("usage: unexpected argument -k")
        );
        // PF-3: an empty value given with `=`; an empty value as its own word stays
        assert_eq!(
            run(&[b"--sid", b"abc12345", b"--root="]),
            usage("usage: --root needs a value")
        );
        assert_eq!(
            run(&[b"--root=", b"stray"]),
            usage("usage: --root needs a value")
        );
        assert_eq!(
            run(&[b"stray", b"--root="]),
            usage("usage: unexpected argument stray")
        );
        let p = run(&[b"--sid", b"abc12345", b"--root", b""]).unwrap();
        assert_eq!(p.value("root"), Some(&b""[..]));
        // a value `--root=` is a value, not a flag
        assert!(run(&[b"--channel", b"--root="]).is_ok());
        // Perl's own errors first, with Perl's texts
        assert_eq!(
            run(&[b"stray", b"--zz", b"1"]),
            usage("usage: unknown flag --zz")
        );
        assert_eq!(
            run(&[b"stray", b"--sid"]),
            usage("usage: --sid needs a value")
        );
        // a value that is a word starting with `-` is still a value
        assert!(run(&[b"--sid", b"--root", b"--nonce", b"x"]).is_ok());
        // bools: `--idle=true` as callers send it; `--idle=` and a newline refused
        let dispatch = sub_spec("dispatch").unwrap();
        let d = |argv: &[&[u8]]| {
            let a: Vec<Vec<u8>> = argv.iter().map(|w| w.to_vec()).collect();
            dispatch.parse_args_strict(None, &a).unwrap()
        };
        assert!(
            d(&[b"--idle=true", b"--idle-gap-s=40"])
                .unwrap()
                .truthy("idle")
        );
        assert!(d(&[b"--idle", b"--sid", b"a"]).unwrap().truthy("idle"));
        assert_eq!(d(&[b"--idle="]), usage("usage: --idle needs a value"));
        assert_eq!(d(&[b"--idle=true\n"]), usage(nl));
        assert_eq!(d(&[b"--idle\n"]), usage(nl));
        // measure: <handoff> without --compact (its own check counts them), none with it
        let m = sub_spec("measure").unwrap();
        let mr = |argv: &[&[u8]]| {
            let a: Vec<Vec<u8>> = argv.iter().map(|w| w.to_vec()).collect();
            m.parse_args_strict(None, &a).unwrap()
        };
        assert_eq!(mr(&[b"h.md"]).unwrap().rest, vec![b("h.md")]);
        assert_eq!(mr(&[b"a", b"b"]).unwrap().rest.len(), 2);
        assert_eq!(
            mr(&[b"--compact", b"--sid", b"abc12345", b"h.md"]),
            usage("usage: unexpected argument h.md")
        );
        assert_eq!(mr(&[b"h.md\n"]), usage(nl));
        assert_eq!(mr(&[b"--sid", b"abc12345\n", b"h.md"]), usage(nl));
        assert_eq!(
            mr(&[b"--sid", b"abc12345", b"h.md"]).unwrap().value("sid"),
            Some(&b"abc12345"[..])
        );
        // queue-add: an Err, which its run maps to `NOT QUEUED (invalid)` with exit 0
        let q = sub_spec("queue-add").unwrap();
        let a = vec![b("--sid"), b("abc12345\n")];
        assert_eq!(q.parse_args_strict(None, &a).unwrap(), usage(nl));
        let a = vec![b("--sid"), b("abc12345"), b("later")];
        assert_eq!(
            q.parse_args_strict(None, &a).unwrap(),
            usage("usage: unexpected argument later")
        );
        assert!(
            sub_spec("begin")
                .unwrap()
                .parse_args_strict(None, &a)
                .is_none()
        );
    }

    #[test]
    fn pf2_pf3_getopt_family() {
        let run = |name: &str, verb: Option<&str>, argv: &[&[u8]]| {
            let a: Vec<Vec<u8>> = argv.iter().map(|w| w.to_vec()).collect();
            getopt_answer(sub_spec(name).unwrap().getopt_strict(verb, &a).unwrap())
                .unwrap()
                .to_json()
        };
        let usage = |s: &str| format!("{{\"usage\":\"{s}\"}}");
        let nl = usage(NEWLINE_REASON);
        // the same answer as Perl's parser where no port fix applies
        let ok: &[&[u8]] = &[b"--stage", b"--slug", b"x", b"--status", b"y"];
        let a: Vec<Vec<u8>> = ok.iter().map(|w| w.to_vec()).collect();
        assert_eq!(
            run("publish", None, ok),
            getopt_answer(cli_opts(
                &a,
                sub_spec("publish").unwrap().getopt_spec(None).unwrap()
            ))
            .unwrap()
            .to_json()
        );
        // `--name=value` is taken as Perl takes it (cli.json getopt-forms), through a real
        // getopt subcommand: the same answer as Perl's parser and as `--name value`
        let eq: &[&[u8]] = &[b"--stage=a"];
        let sp: &[&[u8]] = &[b"--stage", b"a"];
        let perl = getopt_answer(cli_opts(
            &[b"--stage=a".to_vec()],
            sub_spec("stamp").unwrap().getopt_spec(None).unwrap(),
        ))
        .unwrap()
        .to_json();
        assert_eq!(run("stamp", None, eq), perl);
        assert_eq!(run("stamp", None, eq), run("stamp", None, sp));
        assert!(perl.contains(r#""stage":"a""#), "{perl}");
        assert_eq!(
            run("begin", None, &[b"--topic=x"]),
            run("begin", None, &[b"--topic", b"x"])
        );
        // the `-` and `+` prefixes, with or without `=`
        for w in [
            &[&b"-stage=s"[..]][..],
            &[b"+stage=s"],
            &[b"-stage", b"s"],
            &[b"+stage", b"s"],
        ] {
            assert_eq!(
                run("stamp", None, w),
                usage("Option stage takes the form --stage VALUE"),
                "{w:?}"
            );
        }
        for w in [&b"-if-free"[..], b"+if-free"] {
            assert_eq!(
                run("lane", None, &[b"--lane", b"x", w]),
                usage("Option if-free takes the form --if-free"),
                "{w:?}"
            );
        }
        // PF-2 before anything else: a value, a linked array's value, a repeated option's
        // value, a positional, a session-id flag's value, a value Perl's own check refuses
        for (name, verb, argv) in [
            (
                "begin",
                None,
                &[&b"--topic"[..], b"x\n", b"-sid", b"abcd1234"][..],
            ),
            ("begin", None, &[b"+topic", b"x", b"--cwd", b"y\n"]),
            ("evidence", None, &[b"--keep", b"a", b"b\n"]),
            ("wait", None, &[b"--for", b"x", b"--for", b"y\n"]),
            ("project", Some("copy"), &[b"--cwd", b"a\n"]),
            ("verify", None, &[b"h.md\n"]),
            ("begin", None, &[b"--sid", b"abcd1234\n"]),
            ("heal-check", None, &[b"--origin", b"abcd1234\n"]),
            ("publish", None, &[b"--slug", b"abc\n"]),
            ("stamp", None, &[b"--zz", b"--stage=\n"]),
        ] {
            assert_eq!(run(name, verb, argv), nl, "{name} {argv:?}");
        }
        // a verb ending in a newline (project's), before the lookup of its form
        let p = sub_spec("project").unwrap();
        assert!(matches!(
            p.getopt_strict(Some("copy\n"), &[]),
            Some(Err(GetoptError::Usage(_)))
        ));
        assert!(p.getopt_strict(Some("nope"), &[]).is_none());
        assert_eq!(
            getopt_usage_line("begin", &ascii(NEWLINE_REASON)),
            b"begin: usage: an argument ends with a newline\n"
        );
        // Getopt::Long's own errors first
        assert_eq!(
            run("stamp", None, &[b"--stage="]),
            usage("Option stage requires an argument")
        );
        assert_eq!(
            run("lane", None, &[b"--if-free=1"]),
            usage("Option if-free does not take an argument")
        );
        // a value starting with `-` is still a value
        assert!(run("begin", None, &[b"--topic", b"-x"]).contains("\"topic\":\"-x\""));
        assert!(
            sub_spec("claim")
                .unwrap()
                .getopt_strict(None, &[])
                .is_none()
        );
    }

    #[test]
    fn pf2_args_verbs() {
        let run = |name: &str, verb: Option<&[u8]>, argv: &[&[u8]]| {
            let a: Vec<Vec<u8>> = argv.iter().map(|w| w.to_vec()).collect();
            sub_spec(name).unwrap().parse_args_strict(verb, &a).unwrap()
        };
        let usage = |s: &str| Err(Usage(s.as_bytes().to_vec()));
        let nl = "usage: an argument ends with a newline";
        let ht = "usage: handoff-turn open|supersede|close --sid S --ht H ...";
        let notice = "usage: notice claim --id ID | notice text [--id ID]";
        for v in ["open", "supersede", "close"] {
            assert!(run("handoff-turn", Some(v.as_bytes()), &[b"--ht", b"deadbeef"]).is_ok());
        }
        // PF-2 first: `handoff-turn close\n` (scenario pf-trailing-newline), and a
        // newline after a good verb
        assert_eq!(
            run("handoff-turn", Some(b"close\n"), &[b"--zz", b"1"]),
            usage(nl)
        );
        assert_eq!(
            run("handoff-turn", Some(b"close"), &[b"--why\n"]),
            usage(nl)
        );
        // handoff-turn.pl:23 checks the verb before args::parse, with Perl's usage line
        for v in [&b"Close"[..], b"", b"--ht"] {
            assert_eq!(
                run("handoff-turn", Some(v), &[b"--zz", b"1"]),
                usage(ht),
                "{v:?}"
            );
        }
        assert_eq!(run("handoff-turn", None, &[]), usage(ht));
        // notice.pl:19 checks it after args::parse (`\z`): Perl's parse errors come first
        assert_eq!(run("notice", Some(b"claim\n"), &[b"--zz", b"1"]), usage(nl));
        assert_eq!(
            run("notice", Some(b"clam"), &[b"--zz", b"1"]),
            usage("usage: unknown flag --zz")
        );
        assert_eq!(run("notice", Some(b"clam"), &[]), usage(notice));
        assert_eq!(run("notice", None, &[]), usage(notice));
        assert!(run("notice", Some(b"claim"), &[b"--id", b"a"]).is_ok());
        // a verb given to a subcommand without verbs: no such parse
        assert!(
            sub_spec("claim")
                .unwrap()
                .parse_args_strict(Some(b"open"), &[])
                .is_none()
        );
        // the table's verbs are cli.json's
        let c = cli();
        for s in SUBS {
            let Some(v) = s.args_verbs else { continue };
            let cs = c.get("subcommands").unwrap().get(s.name).unwrap();
            let want: Vec<&str> = cs.get("verbs").unwrap().keys().collect();
            assert_eq!(v.words, &want[..], "{}", s.name);
        }
        for s in SUBS {
            let cs = c.get("subcommands").unwrap().get(s.name).unwrap();
            if matches!(s.parser, SubParser::Args { .. })
                && matches!(cs.get("verbs"), Some(Tv::Obj(_)))
            {
                assert!(s.args_verbs.is_some(), "{} has verbs in cli.json", s.name);
            }
        }
    }

    /// An argv vector's word as bytes (tools/contract-cli `_argv_bytes`: `\xHH` is a byte).
    fn vector_word(s: &str) -> Vec<u8> {
        let b = s.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'\\'
                && b.get(i + 1) == Some(&b'x')
                && let Some(h) = s.get(i + 2..i + 4)
                && let Ok(x) = u8::from_str_radix(h, 16)
            {
                out.push(x);
                i += 4;
                continue;
            }
            out.push(b[i]);
            i += 1;
        }
        out
    }

    /// The stderr line the strict parse of a whole argv (`<sub> ...`) gives, if it refuses it:
    /// the verb of handoff-turn, notice and project taken as the slices take it.
    fn strict_refusal(argv: &[Vec<u8>]) -> Option<Vec<u8>> {
        let name = std::str::from_utf8(argv.first()?).ok()?;
        let s = sub_spec(name)?;
        let words = &argv[1..];
        match s.parser {
            SubParser::Args { .. } => {
                let (verb, rest) = match s.args_verbs {
                    Some(_) => (
                        words.first().map(Vec::as_slice),
                        words.get(1..).unwrap_or(&[]),
                    ),
                    None => (None, words),
                };
                s.parse_args_strict(verb, rest)?.err().map(|u| u.line())
            }
            SubParser::Getopt(forms) => {
                let (verb, rest) = if forms.iter().any(|f| f.verb.is_some()) {
                    let v = std::str::from_utf8(words.first()?).ok()?;
                    (Some(v), &words[1..])
                } else {
                    (None, words)
                };
                match s.getopt_strict(verb, rest)? {
                    Err(GetoptError::Usage(why)) => Some(getopt_usage_line(name, &why)),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// cli.json's vectors against the strict parse (step 4, "check now"):
    /// rule args-forms through `parse_strict` at the parser level (a tagged vector against its
    /// `native` answer, an untagged one against Perl's); every argv vector whose answer is a
    /// usage error of the parse, tagged or not, through the subcommand's strict parse; and a
    /// tagged PF-2 or PF-3 argv vector must be refused by the parse with its `native` text.
    #[test]
    fn strict_parse_meets_cli_json_vectors() {
        let c = cli();
        let mut seen = [0usize; 3];
        for v in rule_vectors(&c, "parser args: `--key value`") {
            let argv: Vec<Vec<u8>> = tv_strs(v.get("argv").unwrap())
                .iter()
                .map(|s| b(s))
                .collect();
            let note = v.get("note").and_then(Tv::as_str).unwrap_or("");
            let bools: &[&str] = if note.contains("bools") { &["b"] } else { &[] };
            let multi: &[&str] = if note.contains("multi") { &["m"] } else { &[] };
            let spec = ArgsSpec {
                known: None,
                bools,
                multi,
            };
            let got = args_answer(parse_strict(&argv, &spec, usize::MAX));
            let (err, opt) = match v.get("native") {
                Some(n) => {
                    assert_eq!(n.get("exit").and_then(Tv::as_i64), Some(64));
                    seen[0] += 1;
                    (n.get("error"), None)
                }
                None => (v.get("error"), v.get("opt")),
            };
            match err {
                Some(e) => assert_eq!(got.get("usage"), Some(e), "{argv:?}"),
                None => {
                    assert_eq!(
                        opt_tv(got.get("opt").unwrap()),
                        opt_tv(opt.unwrap()),
                        "{argv:?}"
                    );
                    assert_eq!(got.get("rest"), v.get("rest"), "{argv:?}");
                }
            }
        }
        // every argv vector under a `*vectors` key (`vectors`, a subcommand's `verbs_vectors`)
        fn walk(x: &Tv, out: &mut Vec<Tv>) {
            match x {
                Tv::Obj(kv) => {
                    for (k, v) in kv {
                        if let (true, Tv::Arr(vs)) = (k.ends_with("vectors"), v) {
                            out.extend(vs.iter().filter(|v| v.get("argv").is_some()).cloned());
                        }
                    }
                    kv.iter().for_each(|(_, v)| walk(v, out));
                }
                Tv::Arr(a) => a.iter().for_each(|v| walk(v, out)),
                _ => {}
            }
        }
        // apart from that walk, every PF-2- or PF-3-tagged object anywhere in cli.json whose
        // argv starts with a subcommand: the count the subcommand half must reach, so a change
        // of cli.json's vector shape cannot turn that half into a silent pass
        fn tagged(x: &Tv, subs: &[String], n: &mut usize) {
            match x {
                Tv::Obj(kv) => {
                    let fix = x.get("port_fix").and_then(Tv::as_str);
                    let first = x
                        .get("argv")
                        .and_then(Tv::as_arr)
                        .and_then(|a| a.first())
                        .and_then(Tv::as_str);
                    if matches!(fix, Some("PF-2" | "PF-3"))
                        && first.is_some_and(|f| subs.iter().any(|s| s == f))
                    {
                        *n += 1;
                    }
                    kv.iter().for_each(|(_, v)| tagged(v, subs, n));
                }
                Tv::Arr(a) => a.iter().for_each(|v| tagged(v, subs, n)),
                _ => {}
            }
        }
        let subs: Vec<String> = match c.get("subcommands") {
            Some(Tv::Obj(kv)) => kv.iter().map(|(k, _)| k.clone()).collect(),
            other => panic!("cli.json subcommands: {other:?}"),
        };
        let mut want_tagged = 0;
        tagged(&c, &subs, &mut want_tagged);
        let mut vs = Vec::new();
        walk(&c, &mut vs);
        for v in vs {
            let argv: Vec<Vec<u8>> = tv_strs(v.get("argv").unwrap())
                .iter()
                .map(|s| vector_word(s))
                .collect();
            if sub_spec(std::str::from_utf8(&argv[0]).unwrap_or("")).is_none() {
                continue;
            }
            let fix = v.get("port_fix").and_then(Tv::as_str).unwrap_or("");
            let want = v.get("native").unwrap_or(&v);
            let got = strict_refusal(&argv);
            if fix == "PF-2" || fix == "PF-3" {
                let stderr = want.get("stderr").and_then(Tv::as_str).unwrap();
                assert_eq!(want.get("exit").and_then(Tv::as_i64), Some(64), "{argv:?}");
                assert_eq!(got, Some(format!("{stderr}\n").into_bytes()), "{argv:?}");
                seen[1] += 1;
                continue;
            }
            let Some(got) = got else { continue };
            // the parse refuses it: the vector's answer is that usage error
            assert_eq!(want.get("exit").and_then(Tv::as_i64), Some(64), "{argv:?}");
            // a vector that records only the exit (some `verbs_vectors`) is held to it alone
            if let Some(stderr) = want.get("stderr").and_then(Tv::as_str) {
                assert_eq!(format!("{stderr}\n").into_bytes(), got, "{argv:?}");
            }
            seen[2] += 1;
        }
        assert!(seen[0] >= 3 && seen[2] >= 1, "{seen:?}");
        assert!(
            want_tagged >= 1 && seen[1] == want_tagged,
            "{seen:?}: {want_tagged} PF-2/PF-3 subcommand vectors in cli.json"
        );
    }

    #[test]
    fn pf11_session_ids() {
        let p = |argv: &[&[u8]]| {
            let a: Vec<Vec<u8>> = argv.iter().map(|w| w.to_vec()).collect();
            parse(&a, &sub_spec("ident").unwrap().args_spec().unwrap()).unwrap()
        };
        let usage = |s: &str| Err(Usage(s.as_bytes().to_vec()));
        let tail = "; this command works on one session's state and never runs without its id)";
        let none = format!("usage: --sid is required (no session id{tail}");
        let unsub = format!("usage: --sid is required (the session id was not substituted{tail}");
        assert_eq!(sid_arg(&p(&[])), usage(&none));
        assert_eq!(sid_arg(&p(&[b"--sid", b""])), usage(&none));
        assert_eq!(sid_arg(&p(&[b"--sid", b" \t"])), usage(&none));
        for v in [
            &b"${CLAUDE_SESSION_ID}"[..],
            b"$CLAUDE_SESSION_ID",
            b"  $x",
            b"CLAUDE_SESSION_ID",
        ] {
            assert_eq!(sid_arg(&p(&[b"--sid", v])), usage(&unsub), "{v:?}");
        }
        // not bare names (a lower-case letter, a dot, `CLAUDE_` alone): session ids
        for v in [&b"CLAUDE_x"[..], b"CLAUDE_A.B", b"CLAUDE_"] {
            assert_eq!(sid_arg(&p(&[b"--sid", v])), Ok(v), "{v:?}");
        }
        for v in [&b"../x"[..], b"a b"] {
            assert_eq!(
                sid_arg(&p(&[b"--sid", v])),
                usage("usage: --sid is not a session id"),
                "{v:?}"
            );
        }
        for v in ["unknown", "smoke", "anon-0123456789abcdef"] {
            assert_eq!(
                sid_arg(&p(&[b"--sid", v.as_bytes()])),
                usage(&format!(
                    "usage: --sid is not a session id ({v} is the plugin's placeholder for rows \
                     without one)"
                ))
            );
        }
        assert_eq!(sid_arg(&p(&[b"--sid", b"abc12345"])), Ok(&b"abc12345"[..]));
        // the skills' placeholder set: reserved ids and unsubstituted values
        for v in [
            &b"anon-1"[..],
            b"unknown",
            b"smoke",
            b"$X",
            b" \t$X",
            b"CLAUDE_X",
        ] {
            assert!(placeholder_sid(&text(v)), "{v:?}");
            assert!(placeholder_sid(&PStr::bytes(v)), "{v:?}");
        }
        for v in [&b"abcd1234"[..], b"anonymous", b"CLAUDE_", b"x$X"] {
            assert!(!placeholder_sid(&text(v)), "{v:?}");
        }
        // Unicode white space before `$` on a decoded value (perl -MEncode: `\A\s*\$` on
        // decode_utf8 of these is true; on the bytes, false), not on a byte value
        for v in ["\u{a0}$X", "\u{3000}$X", "\u{2028}\u{85} $X", "\u{1680}$X"] {
            let t = text(v.as_bytes());
            assert!(t.utf8 && placeholder_sid(&t), "{v:?}");
            assert!(!placeholder_sid(&PStr::bytes(v.as_bytes())), "{v:?}");
        }
        // U+200B (zero width space) is not White_Space in Perl or Rust
        assert!(!placeholder_sid(&text("\u{200b}$X".as_bytes())));
        assert!(no_sid(None) && no_sid(Some(b"\x0b\x0c\r")) && !no_sid(Some(b"x")));
        // cli.json's PF-11 vector on ident: the placeholder text
        let c = cli();
        let f = c
            .get("subcommands")
            .unwrap()
            .get("ident")
            .unwrap()
            .get("flags")
            .unwrap();
        let sid = f
            .as_arr()
            .unwrap()
            .iter()
            .find(|x| x.get("name").and_then(Tv::as_str) == Some("sid"))
            .unwrap();
        let v = &sid
            .get("form")
            .unwrap()
            .get("vectors")
            .unwrap()
            .as_arr()
            .unwrap()[0];
        let argv = tv_strs(v.get("argv").unwrap());
        let words: Vec<&[u8]> = argv[1..].iter().map(|s| s.as_bytes()).collect();
        // a `native` answer when Perl differs, else Perl's (0.1.11 has PF-11)
        let want = v
            .get("native")
            .unwrap_or(v)
            .get("stderr")
            .and_then(Tv::as_str)
            .unwrap();
        assert_eq!(sid_arg(&p(&words)), usage(want));
    }

    #[test]
    fn pf8_one_unset_rule() {
        for (v, want) in [
            (None, true),
            (Some(&b""[..]), true),
            (Some(b"${user_config.handoff_root}"), true),
            (Some(b"${CLAUDE_SESSION_ID}"), true),
            (Some(b"${HOME}"), true),
            (Some(b"$HOME"), false),
            (Some(b" ${x}"), false),
            (Some(b"x"), false),
        ] {
            assert_eq!(unset_value(v), want, "{v:?}");
        }
        // cli.json's PF-8 vector: an args settings flag `--log-dir '${HOME}'` is unset natively
        let c = cli();
        let v = rule_vectors(&c, "An empty or unfilled-placeholder flag value")
            .into_iter()
            .find(|v| v.get("port_fix").and_then(Tv::as_str) == Some("PF-8"))
            .unwrap();
        let argv = tv_strs(v.get("argv").unwrap());
        let at = argv
            .iter()
            .position(|w| {
                w.strip_prefix("--")
                    .is_some_and(|f| FLAG_ALIAS.contains(&f))
            })
            .unwrap();
        assert!(unset_value(Some(argv[at + 1].as_bytes())));
    }

    #[test]
    fn pf4_receipt_counts() {
        for (v, want) in [
            (&b"0"[..], true),
            (b"12", true),
            (b"1234", true),
            (b"12345", false),
            (b"", false),
            (b"12\n", false),
            (b"+1", false),
            (b" 1", false),
            ("\u{661}\u{662}".as_bytes(), false), // Arabic-Indic digits: Perl's \d takes them
            ("\u{ff11}".as_bytes(), false),       // a fullwidth digit
        ] {
            assert_eq!(ascii_count(v, 4), want, "{v:?}");
        }
    }

    #[test]
    fn pf3_subcommands_are_cli_json_s() {
        let c = cli();
        let pf3 = c
            .get("port_fixes")
            .unwrap()
            .as_arr()
            .unwrap()
            .iter()
            .find(|p| p.get("id").and_then(Tv::as_str) == Some("PF-3"))
            .unwrap();
        assert_eq!(tv_strs(pf3.get("subcommands").unwrap()), PF3_SUBCOMMANDS);
        for n in PF3_SUBCOMMANDS {
            assert!(sub_spec(n).unwrap().args_spec().is_some(), "{n}");
        }
    }

    #[test]
    fn sub_table_lookups() {
        let s = sub_spec("project").unwrap();
        assert_eq!(s.getopt_spec(Some("copy")).unwrap().len(), 5);
        assert!(s.getopt_spec(None).is_none());
        assert!(sub_spec("claim").unwrap().args_spec().is_some());
        assert_eq!(sub_spec("stash").unwrap().getopt_spec(None), Some(&[][..]));
        assert!(sub_spec("watch").unwrap().getopt_spec(None).is_none());
    }
}
