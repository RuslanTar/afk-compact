//! `settings show | set <key>=<value>... | reset <key>...|--all | migrate | statusline show`
//! (plugin/helper/cmd/settings.pl): the plugin's options as they are in force, the settings flow's view
//! (`--json`, `--tier`), the one writer of the user's settings file (a dry run unless `--apply`; never a
//! consent key) and the status line in use.
//!
//! Exit codes: 0, 3 (refused: nothing written, or the backup named), 64 (usage), 70.

use crate::args::{self, Parsed, Stop};
use crate::corelib::ctx::Ctx;
use crate::corelib::rc::{Init, RunCtx};
use crate::corelib::settings::{Key, flags_from, key, resolve};
use crate::corelib::settings_source::{config_dir, options_source};
use crate::corelib::settings_view::{self as view, State, Text, Tier, line, quoted_keys};
use crate::corelib::settings_write::{
    self as writer, Applied, Ask, Change, Plan, Request, Verdict, Why,
};
use crate::corelib::{statusline, util};
use crate::jsonc::{self, PStr, Val};
use crate::rx;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

const USAGE_RESET: &str = "usage: settings reset <key>...|--all [--apply]";
const USAGE_SET: &str = "usage: settings set <key>=<value>... [--apply]";
const USAGE_MIGRATE: &str = "usage: settings migrate [--apply]";

fn run(argv: &[OsString]) -> i32 {
    args::main(|| settings(&args::bytes_of(argv)))
}

fn out(lines: impl IntoIterator<Item = PStr>) {
    lines.into_iter().for_each(|l| args::out(&l));
}

fn json(v: &Val) {
    let mut b = jsonc::encode_bytes(v);
    b.push(b'\n');
    crate::exit::out(&b);
}

fn settings(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let verb = argv.first().map(Vec::as_slice);
    let opt = super::parse("settings", verb, argv.get(1..).unwrap_or(&[]))?;
    let none = || "no plugin root".to_string();
    match verb {
        Some(b"statusline") => {
            let ctx = Ctx::of_process().ok_or_else(none)?;
            return status_line(&ctx, &opt);
        }
        Some(b"show") => {
            if let Some(x) = opt.rest.first() {
                let x = PStr::bytes(x);
                let e = line!("usage: settings show takes no argument (", x, ")");
                return Err(Stop::Die(e));
            }
            let tier = match opt.value("tier") {
                None | Some(b"all") => Tier::All,
                Some(b"common") => Tier::Common,
                Some(b"advanced") => Tier::Advanced,
                Some(_) => return Err(Stop::die("usage: --tier common|advanced|all")),
            };
            if opt.truthy("json") || opt.value("tier").is_some() {
                let ctx = Ctx::of_process().ok_or_else(none)?;
                return the_view(&ctx, &opt, tier);
            }
        }
        _ => {}
    }
    let rc = RunCtx::start(Init {
        sub: "settings",
        sid: None,
        flags: flags_from(&opt),
        ..Init::default()
    })?;
    let ctx = &rc.ctx;
    let call = |sub| Call {
        ctx,
        sub,
        plan: opt.value("plan"),
        apply: opt.truthy("apply"),
    };
    match verb {
        Some(b"set") => {
            if opt.truthy("all") || opt.rest.is_empty() {
                return Err(Stop::die(USAGE_SET));
            }
            call(Sub::Set).write(set_requests(&opt.rest)?, Vec::new(), Vec::new())
        }
        Some(b"migrate") => {
            if opt.truthy("all") || !opt.rest.is_empty() {
                return Err(Stop::die(USAGE_MIGRATE));
            }
            call(Sub::Migrate).migrate()
        }
        Some(b"reset") => {
            let all = opt.truthy("all");
            if all != opt.rest.is_empty() {
                return Err(Stop::die(USAGE_RESET));
            }
            let named = reset_requests(&opt.rest)?;
            if !all {
                return call(Sub::Reset { all }).write(named, Vec::new(), Vec::new());
            }
            let (reqs, kept) = writer::reset_all(options_source(ctx).options.as_ref());
            call(Sub::Reset { all }).write(reqs, kept, Vec::new())
        }
        _ => show(&rc),
    }
}

/// The key a word names, once.
fn known(sub: &str, word: &[u8], seen: &mut Vec<&'static Key>) -> Result<&'static Key, Stop> {
    let k = std::str::from_utf8(word).ok().and_then(key);
    let w = PStr::bytes(word);
    let Some(k) = k else {
        let e = line!("usage: settings ", sub, ": ", w);
        return Err(Stop::Die(line!(e, " is no setting of this plugin")));
    };
    if seen.contains(&k) {
        let e = line!("usage: settings ", sub, ": ", w, " given twice");
        return Err(Stop::Die(e));
    }
    seen.push(k);
    Ok(k)
}

fn set_requests(words: &[Vec<u8>]) -> Result<Vec<Request>, Stop> {
    let mut seen = Vec::new();
    let one = |w: &Vec<u8>| {
        let name = |c: &u8| c.is_ascii_alphanumeric() || *c == b'_';
        let n = w.iter().take_while(|c| name(c)).count();
        if n == 0 || w.get(n) != Some(&b'=') {
            let w = PStr::bytes(w);
            let e = line!("usage: settings set: ", w, " is not <key>=<value>");
            return Err(Stop::Die(e));
        }
        Ok(Request {
            key: known("set", &w[..n], &mut seen)?,
            ask: Ask::Set(PStr::bytes(&w[n + 1..])),
        })
    };
    words.iter().map(one).collect()
}

fn reset_requests(words: &[Vec<u8>]) -> Result<Vec<Request>, Stop> {
    let mut seen = Vec::new();
    let one = |w: &Vec<u8>| {
        Ok(Request {
            key: known("reset", w, &mut seen)?,
            ask: Ask::Remove,
        })
    };
    words.iter().map(one).collect()
}

/// `settings statusline show`: read-only.
fn status_line(ctx: &Ctx, opt: &Parsed) -> Result<i32, Stop> {
    if let Some(x) = opt.rest.first() {
        let lead = "usage: settings statusline show takes no argument (";
        return Err(Stop::Die(line!(lead, PStr::bytes(x), ")")));
    }
    let v = statusline::view(ctx, opt.value("sid"));
    if opt.truthy("json") {
        json(&v.val());
    } else {
        out(v.lines());
    }
    Ok(0)
}

/// cmd_settings::_file_text: the settings file as it is shown.
fn file_text() -> PStr {
    let f = util::join(&[&config_dir(), b"/settings.json"]);
    rx::text(&util::abbrev(&f))
}

/// The settings flow's view: one JSON object, or a heading a section and a line a key.
fn the_view(ctx: &Ctx, opt: &Parsed, tier: Tier) -> Result<i32, Stop> {
    let r = resolve(ctx, &flags_from(opt));
    if !r.unsupported.is_empty() {
        return Err(Stop::Perl);
    }
    let v = view::view(ctx, &r, tier);
    if opt.truthy("json") {
        json(&v.val());
    } else {
        out(v.lines());
    }
    Ok(0)
}

fn show(rc: &RunCtx) -> Result<i32, Stop> {
    let ctx = &rc.ctx;
    let o = options_source(ctx);
    let what = if !o.exists {
        "no plugin options saved".p()
    } else if !o.json {
        "not plain JSON: the plugin reads no options from it".p()
    } else if o.ambiguous {
        "several plugin option keys: every key at its default".p()
    } else {
        match o.key.as_ref().filter(|_| o.options.is_some()) {
            Some(k) => line!("plugin options under \"", rx::text(k), "\""),
            None => "no plugin options saved".p(),
        }
    };
    let there = if o.exists { "" } else { " (none)" };
    let head = line!("settings file: ", file_text(), there, " \u{b7} ", what);
    let rows = view::effective_rows(ctx, &rc.settings, &o).map_err(|_| Stop::Perl)?;
    let store = ctx.store_cmd();
    let mut l = vec![head];
    let row = |w: &view::Shown| line!(w.key.name, " ", view::row_text(w));
    l.extend(rows.iter().map(row));
    l.extend(view::value_warnings(ctx, &rows, &o, store.as_ref()));
    l.extend(rc.settings.notes.iter().map(|n| line!("note: ", n)));
    if let Some(s) = &store {
        l.push(line!(
            "change or reset (a dry run unless you add --apply; never a consent key): ",
            rx::text(s),
            " settings set <key>=<value>... | settings reset <key>..."
        ));
    }
    out(l);
    Ok(0)
}

// ------------------------------------------------------------------ the writer's calls

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sub {
    Set,
    Reset { all: bool },
    Migrate,
}

impl Sub {
    fn name(self) -> &'static str {
        match self {
            Sub::Set => "set",
            Sub::Reset { .. } => "reset",
            Sub::Migrate => "migrate",
        }
    }
}

/// One call of the writer.
struct Call<'a> {
    ctx: &'a Ctx,
    sub: Sub,
    /// --plan: the hash a dry run printed.
    plan: Option<&'a [u8]>,
    apply: bool,
}

impl Call<'_> {
    /// `migrate`: the values saved in a form from before 0.1.6 set to their new one; a consent key among
    /// them is listed with the user-run ways, never written.
    fn migrate(&self) -> Result<i32, Stop> {
        let o = options_source(self.ctx);
        if o.ambiguous {
            let why = Why::File(State::Ambiguous.label());
            return Ok(self.refused(None, &[why], None, None));
        }
        let old = view::old_values(self.ctx, &o);
        let old = old
            .into_iter()
            .filter_map(|x| Some((x.key, x.to?, x.consent)));
        let (consent, own): (Vec<_>, Vec<_>) = old.partition(|x| x.2);
        let mut extra = Vec::new();
        for (k, to, _) in consent {
            let v = Val::Str(to);
            let key = o.key.as_ref();
            extra.extend(writer::consent_lines(self.ctx, k, Some(&v), None, key));
        }
        if own.is_empty() {
            let why = if extra.is_empty() {
                ": no saved value is in a form from before 0.1.6"
            } else {
                " but the consent keys below"
            };
            let first = line!("settings migrate: nothing to change", why);
            out([first].into_iter().chain(extra));
            return Ok(0);
        }
        let one = |(key, to, _)| Request {
            key,
            ask: Ask::Set(to),
        };
        self.write(own.into_iter().map(one).collect(), Vec::new(), extra)
    }

    /// cmd_settings::write_cmd. `kept`: what `reset --all` leaves.
    fn write(
        &self,
        reqs: Vec<Request>,
        kept: Vec<&'static Key>,
        extra: Vec<PStr>,
    ) -> Result<i32, Stop> {
        let sub = self.sub.name();
        let reset = matches!(self.sub, Sub::Reset { .. });
        let p = writer::plan(self.ctx, &reqs)?;
        if p.verdict == Verdict::Refused {
            return Ok(self.refused(Some(&p), &p.refusals, None, None));
        }
        let file = file_text();
        let place = place(&p);
        let mut tail: Vec<PStr> = Vec::new();
        for s in &p.same {
            let what = if s.not_saved {
                "not saved, nothing to remove"
            } else {
                "unchanged"
            };
            tail.push(format!("  {what}: {}", s.key.name).p());
        }
        if !kept.is_empty() {
            tail.push(line!(
                "  kept by --all (consent or protective: the writer never writes a consent key, ",
                "never takes an entry from a protective list and never moves resume_proceed back ",
                "to true; change those in /config or the file by hand): ",
                writer::names(kept.into_iter())
            ));
        }
        if p.verdict == Verdict::Nothing {
            let why = if !p.file_there() {
                line!(" (no ", file, ")")
            } else if !p.any_saved {
                line!(" (no plugin options in ", file, ")")
            } else {
                "".p()
            };
            let what = if reset { "remove" } else { "change" };
            let first = line!("settings ", sub, ": nothing to ", what, why);
            out([first].into_iter().chain(tail).chain(extra));
            return Ok(0);
        }
        if self.plan.is_some_and(|h| h != p.sha.as_bytes()) {
            return Ok(self.refused(Some(&p), &[Why::File("changed")], None, None));
        }
        let changes: Vec<PStr> = p.changes.iter().map(|c| self.change(c)).collect();
        tail.extend(writer::reset_notes(&p));
        tail.extend(writer::clamp_notes(self.ctx, &p));
        tail.extend(extra);
        let keys = || p.changes.iter().map(|c| c.key);
        if !self.apply {
            let again = format!(" --plan {} --apply", p.sha);
            let how = match self.sub {
                Sub::Reset { all } => {
                    let store = self.ctx.store_cmd();
                    let store = store.map_or("".p(), |s| line!(rx::text(&s), " "));
                    let what = if all {
                        "--all".p()
                    } else {
                        let l: Vec<PStr> = keys().map(|k| k.name.p()).collect();
                        util::join_with(" ", &l)
                    };
                    line!(store, "settings reset ", what)
                }
                _ => "the same command with".p(),
            };
            let first = line!("settings ", sub, ": dry run, nothing written \u{b7} ");
            let first = line!(first, file, " \u{b7} ", place);
            let would = changes.iter().map(|c| {
                let rest = PStr {
                    b: c.b[2..].to_vec(),
                    utf8: c.utf8,
                };
                line!("  would change ", rest)
            });
            let last = line!("to apply it: ", how, again);
            out([first].into_iter().chain(would).chain(tail).chain([last]));
            return Ok(0);
        }
        let backup = match writer::apply(self.ctx, &p)? {
            Applied::Done { backup } => backup,
            Applied::Refused { why, error, backup } => {
                let backup = backup.as_deref();
                return Ok(self.refused(Some(&p), &[why], error.as_deref(), backup));
            }
        };
        let what = if reset {
            line!("removed ", writer::names(keys()), " from ")
        } else {
            "changed ".p()
        };
        let first = line!("settings ", sub, ": ", what, file, " (", place, ")");
        let effect = line!(
            "  takes effect: the plugin's helper reads the new values at its next call; Claude Code ",
            "passes them to the hooks once it reads its settings again (whether a running session ",
            "does that by itself is not checked yet: run /reload-plugins or restart Claude Code to ",
            "be sure)"
        );
        let lines = [first].into_iter().chain(changes);
        let lines = lines.chain([backup_line(&backup)]).chain(tail);
        out(lines.chain([effect]));
        Ok(0)
    }

    /// `  <key>: <old> -> <new>`. A value saved in a form from before 0.1.6 shows as saved, and migrate
    /// shows the new form as written.
    fn change(&self, c: &Change) -> PStr {
        let json = |v: &Val| PStr::bytes(&jsonc::encode_bytes(v));
        let raw = c.raw.as_ref().filter(|v| writer::old_form(c.key, v));
        let old = raw.map_or_else(|| c.old.clone(), json);
        let new = match &c.set {
            Some(v) if self.sub == Sub::Migrate => PStr::bytes(&v.json),
            _ => c.new.clone(),
        };
        let gone = if c.set.is_none() { " (removed)" } else { "" };
        line!("  ", c.key.name, ": ", old, " -> ", new, gone)
    }

    /// cmd_settings::_refused: one line for the file, or a heading and a line a key.
    fn refused(
        &self,
        p: Option<&Plan>,
        why: &[Why],
        error: Option<&str>,
        backup: Option<&[u8]>,
    ) -> i32 {
        let sub = self.sub.name();
        let ckey = p.and_then(|p| p.ckey.as_ref()).map(|(k, _)| k);
        let mut l = vec![line!("settings ", sub, ": refused, nothing written")];
        for w in why {
            match w {
                Why::File(_) | Why::Twice(_) => {
                    let lead = line!("settings ", sub, ": refused, ");
                    l = vec![line!(lead, self.why(w))];
                    l.extend(error.map(|e| line!("  error: ", e)));
                    l.extend(backup.map(backup_line));
                }
                Why::Consent { key, value, detail } => l.extend(writer::consent_lines(
                    self.ctx,
                    key,
                    value.as_ref(),
                    detail.as_deref(),
                    ckey,
                )),
                Why::Invalid { key, detail } => {
                    l.push(line!("  ", key.name, ": not valid: ", detail));
                }
                Why::Loosen { key, detail } => {
                    l.push(line!("  ", key.name, ": looser, refused: ", detail));
                }
            }
        }
        out(l);
        3
    }

    /// cmd_settings::_refused_text.
    fn why(&self, w: &Why) -> PStr {
        let word = match w {
            Why::File(word) => *word,
            Why::Twice(name) => {
                return line!(
                    "your settings.json names \"",
                    rx::text(name),
                    "\" twice in one object; edit it by hand or in /config"
                );
            }
            _ => "",
        };
        if word == State::Ambiguous.label() {
            return line!(
                "several plugin option keys in your settings.json (",
                quoted_keys(&options_source(self.ctx).candidates),
                "); remove the one no longer used, then run this again"
            );
        }
        match refused_text(word) {
            Some(t) => t.p(),
            None => format!("refused ({word})").p(),
        }
    }
}

/// %REFUSED.
fn refused_text(why: &str) -> Option<&'static str> {
    Some(match why {
        "not-json" => {
            "your settings.json is not plain JSON (comments, a trailing comma or a syntax error); \
             edit it by hand or in /config"
        }
        "unparseable" => {
            "your settings.json, its pluginConfigs or the plugin's entry there is not a JSON object; \
             edit it by hand or in /config"
        }
        "unreadable" => "your settings.json cannot be read as a file",
        "no-file" => "there is no settings.json yet; save a setting in /config first",
        "config-dir-foreign" => {
            "CLAUDE_CONFIG_DIR names another folder than ~/.claude, and the writer edits \
             ~/.claude/settings.json only; edit that folder's file by hand or in /config"
        }
        "home-foreign" => {
            "HOME is not your account's home folder, and the writer edits your own \
             ~/.claude/settings.json only"
        }
        "inline" => {
            "the plugin runs from --plugin-dir, so its options key there is not one Claude Code \
             saves; use /config"
        }
        "no-key" => {
            "your settings.json has no entry for the plugin and its marketplace is not known here; \
             save one setting in /config first"
        }
        "changed" => "your settings.json changed since the dry run; run the dry run again",
        "changed-now" => {
            "your settings.json changed while this ran (another program wrote it); nothing written, \
             run it again"
        }
        "verify" => {
            "the edited text did not read back as your settings with exactly those changes; nothing \
             written"
        }
        "not-file" => "your settings.json is not a regular file",
        "hard-link" => {
            "your settings.json has a second name (a hard link) and a write puts a new file under \
             one name only; edit it by hand or in /config"
        }
        "backup" => "no backup could be written next to your settings.json",
        "write" => "the new text could not be written; your settings.json keeps its old text",
        "after" => {
            "the file read back after the write is not the text written (another program wrote it at \
             the same moment); check it, the backup holds the text before"
        }
        _ => return None,
    })
}

fn backup_line(b: &[u8]) -> PStr {
    let at = rx::text(&util::abbrev(b));
    line!("  backup: ", at, " (the file as it was)")
}

/// cmd_settings::_where: the plugin's key.
fn place(p: &Plan) -> PStr {
    let Some((k, found)) = &p.ckey else {
        return "".p();
    };
    let new = if *found { "" } else { " (a new entry)" };
    line!("plugin options under \"", rx::text(k), "\"", new)
}
