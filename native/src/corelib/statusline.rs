//! statusline: which status line Claude Code runs, and the meter's snippet for that case
//! (plugin/helper/lib/statusline.pm, `settings statusline show`). Read-only: it writes no file, and names
//! a command by one basename only, never the command or a value, which can hold a secret.

use super::cache_bar::{self, Look};
use super::ctx::Ctx;
use super::settings_source::config_dir;
use super::settings_view::{Text, line, text_of};
use super::settings_write::shell_word;
use super::{cache_report, cachestate, util};
use crate::jsonc::{self, Num, PStr, Val, push_utf8};
use crate::plat::fs;
use crate::rx::{Flags, Hay, Rx};
use crate::timefmt;

/// $MAX_BYTES: a larger settings file is not read.
const MAX_BYTES: usize = 1024 * 1024;
/// %RUNNER: a first word that runs a package by name.
const RUNNER: &[&str] = &["npx", "bunx", "pnpx", "pnpm", "yarn", "uvx", "pipx", "dlx"];
/// %INTERP: a first word that runs the next one.
const INTERP: &[&str] = &[
    "sh", "bash", "zsh", "dash", "ksh", "env", "node", "bun", "deno", "python", "python3", "perl",
    "ruby", "npx", "bunx", "pnpx", "pnpm", "yarn", "uvx", "pipx", "dlx", "exec",
];
const SHELL: &[&str] = &["sh", "bash", "zsh", "dash", "ksh"];
/// %VALUE_FLAG: flags whose value is the next word.
const VALUE_FLAG: &[&str] = &[
    "-r",
    "-I",
    "-M",
    "-W",
    "-X",
    "-o",
    "-O",
    "-u",
    "-C",
    "-S",
    "--require",
    "--import",
    "--loader",
    "--env-file",
    "--cwd",
    "--config",
    "--unset",
    "--chdir",
];
const SKIP_WORD: &[&str] = &["run", "dlx", "exec", "x"];

fn one_of(l: &[&str], w: &[u8]) -> bool {
    l.iter().any(|x| x.as_bytes() == w)
}

/// _words: a command's words, quotes and backslashes read enough to find the first ones; it ends at a
/// `;`, `|` or `&`.
fn words(c: &PStr) -> Vec<PStr> {
    let (mut out, mut word, mut quote) = (Vec::new(), None::<Vec<u8>>, None);
    let push = |w: &mut Option<Vec<u8>>, cp: u64| {
        let b = w.get_or_insert_with(Vec::new);
        if c.utf8 {
            push_utf8(b, cp);
        } else {
            b.push(cp as u8);
        }
    };
    let done = |b: Vec<u8>| PStr { b, utf8: c.utf8 };
    for cp in c.code_points() {
        if let Some(q) = quote {
            if cp == q {
                quote = None;
            } else {
                push(&mut word, cp);
            }
            continue;
        }
        let ends = b";|&".iter().any(|e| cp == u64::from(*e));
        if cp == u64::from(b'\'') || cp == u64::from(b'"') {
            quote = Some(cp);
            word.get_or_insert_with(Vec::new);
        } else if ends || util::space(cp, c.utf8) {
            out.extend(word.take().map(done));
            if ends {
                break;
            }
        } else {
            push(&mut word, cp);
        }
    }
    out.extend(word.take().map(done));
    out
}

/// `NAME=...`: an environment assignment.
fn assigns(w: &PStr) -> bool {
    let n = w.b.iter().position(|c| *c == b'=').unwrap_or(0);
    let ok = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
    n > 0 && !w.b[0].is_ascii_digit() && w.b[..n].iter().all(ok)
}

/// statusline::name: the basename of what a command runs: through an interpreter or a package runner its
/// first word that is no flag and no flag's value; a shell's `-c` script is read the same way, four levels
/// at most; inline code of another interpreter names nothing. Printable, 40 characters at most.
pub fn name(c: &PStr) -> Option<String> {
    let mut left = words(c);
    for level in 1..=4 {
        let lead = left.iter().take_while(|w| assigns(w)).count();
        let mut it = left
            .drain(lead..)
            .collect::<Vec<_>>()
            .into_iter()
            .peekable();
        let mut n = fs::basename(&it.next()?.b);
        // `exec` and `env` run the words after them
        if (n == b"exec" || n == b"env") && level < 4 {
            while let Some(f) = it.next_if(|w| w.b.starts_with(b"-")) {
                if one_of(VALUE_FLAG, &f.b) {
                    it.next();
                }
            }
            left = it.collect();
            continue;
        }
        if one_of(INTERP, &n) {
            let shell = one_of(SHELL, &n);
            let (mut next, mut script) = (None, None);
            while let Some(x) = it.next() {
                let flag = x.b.strip_prefix(b"-");
                if shell && flag.is_some_and(is_script) {
                    script = it.next();
                    break;
                }
                let code =
                    flag.is_some_and(|f| one_of(&["e", "E", "c", "p", "-eval", "-print"], f));
                if !shell && code {
                    return None;
                }
                if x.b == b"-m" && it.peek().is_some() {
                    next = it.next();
                    break;
                }
                if flag.is_some() {
                    if one_of(VALUE_FLAG, &x.b) {
                        it.next();
                    }
                    continue;
                }
                if one_of(SKIP_WORD, &x.b) || assigns(&x) {
                    continue;
                }
                next = Some(x);
                break;
            }
            if let Some(s) = script {
                left = words(&s);
                continue;
            }
            n = fs::basename(&next.filter(|w| !w.b.is_empty())?.b);
        }
        let ok = |c: &u8| c.is_ascii_alphanumeric() || b"._@+-".contains(c);
        let shown: String = n
            .iter()
            .filter(|c| ok(c))
            .take(40)
            .map(|c| *c as char)
            .collect();
        return (!shown.is_empty()).then_some(shown);
    }
    None
}

/// `[A-Za-z]*c`: a shell flag that takes a script.
fn is_script(f: &[u8]) -> bool {
    f.ends_with(b"c") && f.iter().all(u8::is_ascii_alphabetic)
}

/// What runs the status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    None,
    Ours,
    Ccstatusline,
    Other,
    Plain,
}

impl Class {
    pub fn label(self) -> &'static str {
        match self {
            Class::None => "none",
            Class::Ours => "ours",
            Class::Ccstatusline => "ccstatusline",
            Class::Other => "other",
            Class::Plain => "plain",
        }
    }
}

fn matches(re: &str, flags: Flags, t: &PStr) -> bool {
    let rx = Rx::new(&PStr::ascii(re), flags).expect("a pattern of our own");
    rx.is_match(&Hay::new(t)).unwrap_or(false)
}

/// `$v->{command}`, when it is a text.
fn command_of(v: &Val) -> Option<PStr> {
    util::plain_at(v, "command")
}

/// statusline::classify, of a statusLine value.
fn classify(ctx: &Ctx, v: &Val) -> Class {
    let own = v.get("type").and_then(util::plain);
    let command = own.is_some_and(|t| util::is(&t, "command"));
    let c = command_of(v).filter(|c| command && util::has_nonspace(c));
    let Some(c) = c else { return Class::Other };
    let ours = |tail: &PStr| matches("\\A['\"]?\\s+cache\\b", Flags::default(), tail);
    let launcher = fs::basename(&ctx.launcher().b);
    let mut at = 0;
    while let Some(i) = c.b[at..]
        .windows(launcher.len())
        .position(|w| w == launcher)
    {
        at += i + launcher.len();
        let tail = PStr {
            b: c.b[at..].to_vec(),
            utf8: c.utf8,
        };
        if ours(&tail) {
            return Class::Ours;
        }
    }
    let any_case = Flags {
        i: true,
        ..Flags::default()
    };
    if matches("ccstatusline", any_case, &c) {
        return Class::Ccstatusline;
    }
    let first = words(&c).into_iter().find(|w| !assigns(w));
    match first {
        Some(w) if one_of(RUNNER, &fs::basename(&w.b)) => Class::Other,
        _ => Class::Plain,
    }
}

/// The folder whose project and local settings count.
fn project_dir() -> Option<Vec<u8>> {
    let given = util::env("CLAUDE_PROJECT_DIR").filter(|p| util::is_abs(p));
    given.or_else(|| Some(fs::os_text(std::env::current_dir().ok()?.as_os_str())))
}

/// A scope's settings file and what its status line is.
pub struct Scope {
    pub scope: &'static str,
    pub file: PStr,
    pub exists: bool,
    pub readable: bool,
    pub set: bool,
    pub class: Class,
    pub name: Option<String>,
    pub has_bar: bool,
}

/// statusline::read_scope and the reading of its value.
fn read(ctx: &Ctx, scope: &'static str, path: &[u8]) -> Scope {
    let at = fs::path(path);
    let raw = at
        .is_file()
        .then(|| fs::read_file(path, Some(MAX_BYTES + 1)));
    let raw = raw.flatten().filter(|r| r.len() <= MAX_BYTES);
    let doc = raw
        .and_then(|r| jsonc::decode_as_perl(&r).ok())
        .filter(util::is_hash);
    let value = doc.as_ref().and_then(|d| d.get("statusLine"));
    let value = value.filter(|v| **v != Val::Null);
    let class = value.map_or(Class::None, |v| classify(ctx, v));
    let command = value.and_then(command_of);
    let bar = |c: &PStr| matches("\\s--bar\\b", Flags::default(), c);
    Scope {
        scope,
        file: util::abbrev(path),
        exists: at.exists(),
        readable: doc.is_some(),
        set: value.is_some(),
        class,
        name: command.as_ref().and_then(name),
        has_bar: class == Class::Ours && command.as_ref().is_some_and(bar),
    }
}

/// The three scopes, a later one over an earlier one.
fn scopes(ctx: &Ctx) -> Vec<Scope> {
    let user = util::join(&[&config_dir(), b"/settings.json"]);
    let mut out = vec![read(ctx, "user", &user)];
    if let Some(p) = project_dir().filter(|p| util::is_abs(p)) {
        for (scope, file) in [
            ("project", &b"/.claude/settings.json"[..]),
            ("local", b"/.claude/settings.local.json"),
        ] {
            out.push(read(ctx, scope, &util::join(&[&p, file])));
        }
    }
    out
}

/// statusline::command: the meter's command: the shim as one quoted sh word, run only when it exists.
fn command(ctx: &Ctx) -> PStr {
    let shim = cachestate::shim_path(ctx);
    let own = || {
        let b = &ctx.brand;
        line!("~/.local/state/", b, "/bin/", b, "-store")
    };
    let w = shell_word(&shim.unwrap_or_else(own));
    line!(
        "[ ! -f ",
        w,
        " ] || sh ",
        w,
        " cache --stdin --bar --note-usage"
    )
}

/// statusline::samples: fixed reports for the preview.
fn samples() -> Vec<(&'static str, Val)> {
    let num = |n: i64| Val::Num(Num::Iv(n));
    let warm = |left: i64, source: &str, kw: Val| {
        jsonc::map(vec![
            ("state", jsonc::s("warm")),
            ("ttl", jsonc::s("1h")),
            ("source", jsonc::s(source)),
            ("now", num(0)),
            ("expires_at", num(left)),
            ("keep_warm", kw),
        ])
    };
    let kw = |active: i64, n: i64, pending: i64, off: Val| {
        jsonc::map(vec![
            ("active", num(active)),
            ("n", num(n)),
            ("max", num(7)),
            ("pending", num(pending)),
            ("off", off),
        ])
    };
    let cold = |why: &str, expires: Val| {
        jsonc::map(vec![
            ("state", jsonc::s("cold")),
            ("why", jsonc::s(why)),
            ("ttl", jsonc::s("1h")),
            ("source", jsonc::s("claude-code")),
            ("now", num(0)),
            ("expires_at", expires),
        ])
    };
    let cc = "claude-code";
    let off = kw(0, 0, 0, jsonc::s("near-limit"));
    vec![
        ("warm", warm(3000, cc, Val::Null)),
        ("warm, half the hour gone", warm(1500, cc, Val::Null)),
        ("warm, nearly cold", warm(200, cc, Val::Null)),
        (
            "keep-warm, ping 3 of 7",
            warm(3300, cc, kw(1, 3, 0, Val::Null)),
        ),
        (
            "keep-warm, a ping pending",
            warm(3300, cc, kw(1, 3, 1, Val::Null)),
        ),
        ("keep-warm off near a usage limit", warm(1800, cc, off)),
        (
            "TTL read from the transcript",
            warm(2700, "transcript", Val::Null),
        ),
        ("cold", cold("expired", num(-120))),
        ("keep-warm ping missed", cold("fork-miss", Val::Null)),
        ("compacted", cold("compacted", Val::Null)),
    ]
}

/// The meter of a report in UTF-8 and in ASCII; empty for nothing to show.
fn meters(r: &Val) -> (PStr, PStr) {
    let ascii = Look {
        ascii: true,
        ..Look::default()
    };
    let one = |look| cache_bar::bar(r, look).unwrap_or_else(|| PStr::ascii(""));
    (one(Look::default()), one(ascii))
}

/// What to paste where.
struct Snippet {
    case: Class,
    target: PStr,
    lines: Vec<PStr>,
}

/// statusline::view: the whole reading.
pub struct View {
    schema: PStr,
    scopes: Vec<Scope>,
    /// The scope Claude Code runs.
    winner: Option<usize>,
    shim: Option<PStr>,
    shim_there: bool,
    command: PStr,
    /// The session's report and its meter.
    live: Option<(Val, PStr, PStr)>,
    snippet: Snippet,
}

/// statusline::view. `sid`: the session whose meter is shown too.
pub fn view(ctx: &Ctx, sid: Option<&[u8]>) -> View {
    let scopes = scopes(ctx);
    let winner = scopes.iter().rposition(|s| s.set);
    let shim = cachestate::shim_path(ctx);
    let live = sid.filter(|s| !s.is_empty()).map(|s| {
        let r = cache_report::report(ctx, Some(s), None, timefmt::now());
        let (utf8, ascii) = meters(&r);
        (r, utf8, ascii)
    });
    let snippet = snippet(ctx, winner.map(|i| &scopes[i]), scopes[0].exists);
    View {
        schema: line!(ctx.brand, "-statusline/v1"),
        shim_there: shim.as_ref().is_some_and(|s| fs::path(&s.b).is_file()),
        shim: shim.map(|s| util::abbrev(&s.b)),
        command: command(ctx),
        scopes,
        winner,
        live,
        snippet,
    }
}

/// statusline::snippet.
fn snippet(ctx: &Ctx, win: Option<&Scope>, user_file: bool) -> Snippet {
    let case = win.map_or(Class::None, |w| w.class);
    let cmd = command(ctx);
    let target = match win.map(|w| w.scope) {
        Some("project") => ".claude/settings.json in the project folder".p(),
        Some("local") => ".claude/settings.local.json in the project folder".p(),
        _ => util::abbrev(&util::join(&[&config_dir(), b"/settings.json"])),
    };
    let t = &target;
    let quoted = PStr::bytes(&jsonc::encode_bytes(&Val::Str(cmd.clone())));
    let json = line!(
        "\"statusLine\": {\"type\": \"command\", \"command\": ",
        quoted,
        ", \"refreshInterval\": 30}"
    );
    let shim = cachestate::shim_path(ctx).unwrap_or_else(|| PStr::ascii(""));
    let script = [
        "#!/bin/sh".p(),
        "in=$(head -c 1048576)".p(),
        "printf '%s' \"$in\" | <your current command>".p(),
        line!(
            "t=",
            shell_word(&shim),
            "; [ -x \"$t\" ] && printf '%s' \"$in\" | \"$t\" cache --stdin --bar --note-usage ",
            "2>/dev/null"
        ),
        "exit 0".p(),
    ];
    let wrap = "or keep your line and add the meter as a second line: save this script, make it \
                executable, put your current command where it says, and point statusLine's command \
                at the script:";
    let mut lines = match case {
        Class::Ours if win.is_some_and(|w| w.has_bar) => {
            vec!["already set: nothing to change".p()]
        }
        Class::Ours => vec![line!(
            "already set, as the plain line: add --bar to the command in ",
            t,
            " for the meter"
        )],
        Class::None if !user_file => vec![
            line!(t, " does not exist yet: create it holding"),
            line!("{ ", json, " }"),
        ],
        Class::None => vec![
            line!(
                "add at the top level of ",
                t,
                " (inside its outer { }, with a comma after the entry before it):"
            ),
            json,
        ],
        Class::Ccstatusline => vec![
            line!(
                "add a Custom Command widget in ccstatusline's own settings screen ",
                "(its config file is left as it is):"
            ),
            line!("  command: ", cmd),
            "  timeout: 1000".p(),
            line!(
                "  preserve colors: on (or add --color never to the command and leave ",
                "it off)"
            ),
        ],
        Class::Other => vec![
            line!(
                "add this command where your status line tool takes a command of your own ",
                "(a custom command widget):"
            ),
            line!("  ", cmd),
        ],
        Class::Plain => vec![
            line!(
                "your status line runs a command of your own (set in ",
                t,
                "). Claude Code runs one command, so replacing it drops your line;"
            ),
            line!("to replace it, set statusLine in ", t, " to:"),
            json,
        ],
    };
    if matches!(case, Class::Ccstatusline | Class::Other | Class::Plain) {
        lines.push(wrap.p());
        lines.extend(script);
    }
    Snippet {
        case,
        target,
        lines,
    }
}

impl View {
    fn win(&self) -> Option<&Scope> {
        self.winner.map(|i| &self.scopes[i])
    }

    fn class(&self) -> Class {
        self.win().map_or(Class::None, |w| w.class)
    }

    /// The object `--json` prints.
    pub fn val(&self) -> Val {
        let text = |p: &PStr| Val::Str(p.clone());
        let named = |n: &Option<String>| jsonc::opt_str(n.as_deref());
        let scope = |s: &Scope| {
            jsonc::map(vec![
                ("scope", jsonc::s(s.scope)),
                ("file", text(&s.file)),
                ("exists", Val::Bool(s.exists)),
                ("readable", Val::Bool(s.readable)),
                ("set", Val::Bool(s.set)),
                ("class", jsonc::s(s.class.label())),
                ("name", named(&s.name)),
                ("has_bar", Val::Bool(s.has_bar)),
            ])
        };
        let sample = |(name, r): (&str, Val)| {
            let (utf8, ascii) = meters(&r);
            jsonc::map(vec![
                ("name", jsonc::s(name)),
                ("utf8", Val::Str(utf8)),
                ("ascii", Val::Str(ascii)),
            ])
        };
        let live = self.live.as_ref().map_or(Val::Null, |(r, utf8, ascii)| {
            let of = |k: &'static str| (k, r.get(k).cloned().unwrap_or(Val::Null));
            jsonc::map(vec![
                ("utf8", text(utf8)),
                ("ascii", text(ascii)),
                of("state"),
                of("why"),
                of("ttl"),
            ])
        });
        let shim = jsonc::map(vec![
            ("path", self.shim.as_ref().map_or(Val::Null, text)),
            ("exists", Val::Bool(self.shim_there)),
        ]);
        let s = &self.snippet;
        let snippet = jsonc::map(vec![
            ("case", jsonc::s(s.case.label())),
            ("target", text(&s.target)),
            ("lines", Val::Arr(s.lines.iter().map(text).collect())),
        ]);
        let win = self.win();
        jsonc::map(vec![
            ("schema", text(&self.schema)),
            ("scopes", Val::Arr(self.scopes.iter().map(scope).collect())),
            ("winner", jsonc::opt_str(win.map(|w| w.scope))),
            ("class", jsonc::s(self.class().label())),
            ("name", win.map_or(Val::Null, |w| named(&w.name))),
            ("has_bar", Val::Bool(win.is_some_and(|w| w.has_bar))),
            ("managed", jsonc::s("not-read")),
            ("shim", shim),
            ("command", text(&self.command)),
            ("live", live),
            (
                "samples",
                Val::Arr(samples().into_iter().map(sample).collect()),
            ),
            ("snippet", snippet),
        ])
    }

    /// statusline::show_lines: the text form.
    pub fn lines(&self) -> Vec<PStr> {
        let mut out = Vec::new();
        for (i, s) in self.scopes.iter().enumerate() {
            let what = if !s.exists {
                "no file".to_string()
            } else if !s.readable {
                "not a JSON object, not read".to_string()
            } else if !s.set {
                "no statusLine".to_string()
            } else {
                let name = s.name.as_ref().map(|n| format!(" ({n})"));
                format!("{}{}", s.class.label(), name.unwrap_or_default())
            };
            let mark = if self.winner == Some(i) {
                " <- Claude Code runs this one"
            } else {
                ""
            };
            let lead = format!("status line, {}: {what} \u{b7} ", s.scope);
            out.push(line!(lead, crate::rx::text(&s.file), mark));
        }
        let class = self.class().label();
        out.push(match self.win() {
            Some(w) => format!("status line in use: {class}, from the {} settings", w.scope).p(),
            None => "status line in use: none".p(),
        });
        out.push(line!(
            "note: managed settings (set by an administrator) are not read here; a statusLine ",
            "there wins over these"
        ));
        if !self.shim_there {
            let none = || "(no home folder)".p();
            out.push(line!(
                "note: the meter's path ",
                self.shim.as_ref().map_or_else(none, crate::rx::text),
                " does not exist yet: a session of the installed plugin writes it at its start, ",
                "and until then the meter shows nothing"
            ));
        }
        if let Some((r, utf8, ascii)) = &self.live {
            let of = |k: &str| r.get(k).filter(|v| **v != Val::Null).map(text_of);
            out.push(if !utf8.b.is_empty() {
                line!("this session now: ", utf8, "   (ASCII: ", ascii, ")")
            } else {
                let state = of("state").unwrap_or_else(|| PStr::ascii(""));
                let why = of("why").map_or(PStr::ascii(""), |w| line!(", ", w));
                let ttl = if of("ttl").is_some() { "" } else { ", no TTL" };
                let lead = "this session now: nothing to show (";
                line!(lead, state, why, ttl, ")")
            });
        }
        out.push("samples (UTF-8 | ASCII):".p());
        for (name, r) in samples() {
            let (utf8, ascii) = meters(&r);
            let wide = |p: &PStr| {
                let fill = 24usize.saturating_sub(util::length(p));
                line!(p, " ".repeat(fill))
            };
            out.push(line!("  ", wide(&utf8), " | ", wide(&ascii), " | ", name));
        }
        out.push(line!(
            "the command: ",
            self.command,
            " (--note-usage records the usage limits the status line shows, for the plugin's ",
            "near-limit checks; leave it out to keep it read-only)"
        ));
        out.push(line!(
            "flags: --short (c 14m), --left (time left instead of the age), --ascii, --color ",
            "auto|always|never"
        ));
        out.push(format!("snippet ({}):", self.snippet.case.label()).p());
        out.extend(self.snippet.lines.iter().cloned());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_named_by_one_word() {
        for (c, want) in [
            ("/opt/x/line.sh --token s3cret", Some("line.sh")),
            (
                "A=1 B=2 npx -y ccstatusline@latest",
                Some("ccstatusline@latest"),
            ),
            ("bash -lc 'node /a/b/line.js; x'", Some("line.js")),
            ("python3 -c 'print(1)' secret", None),
            ("python3 -m http.server", Some("http.server")),
            ("env -u X exec \"/a b/run me\" k", Some("runme")),
            ("node --require /a/hook.js main.js", Some("main.js")),
            ("", None),
            ("A=1", None),
            ("sh -c 'sh -c \"sh -c \\\"x\\\"\"'", Some("x")),
        ] {
            assert_eq!(name(&PStr::ascii(c)).as_deref(), want, "{c}");
        }
    }
}
