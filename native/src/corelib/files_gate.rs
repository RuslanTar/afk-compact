//! The secret gate over files (plugin/helper/lib/secrets.pm): by name (`denied_name`, `never_copy`) and by
//! what is in them (`classify_file`). The name gates look at the path as given and at its real target,
//! so a link with a harmless name copies neither a deny-listed file nor a transcript (PRIV-02).

use super::rc::RunCtx;
use super::{settings_source, util};
use crate::jsonc::{self, PStr};
use crate::plat::fs;
use crate::rx::{Flags, Hay, Rx};
use crate::secrets::{self, Hit};
use std::sync::OnceLock;

/// secrets.pm's $SCAN_MAX: a larger file is withheld, as its rest was never looked at.
pub const SCAN_MAX: usize = 12 * 1024 * 1024;

struct Names {
    jsonl: Rx,
    environment: Rx,
    log: Rx,
}

fn names() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| {
        let any_case = Flags::parse("i").expect("a modifier");
        let re = |p: &str| Rx::new(&PStr::ascii(p), any_case).expect("a pattern of this file");
        Names {
            jsonl: re(r"\.jsonl\z"),
            environment: re(r"^(environ|env\.(txt|dump|out))$"),
            log: re(r"\.(log|json|jsonl|ndjson|out|output)$"),
        }
    })
}

/// No answer of an engine counts as a hit: these names are withheld.
fn hit(rx: &Rx, s: &PStr) -> bool {
    rx.is_match(&Hay::new(s)).unwrap_or(true)
}

fn base(p: &PStr) -> PStr {
    PStr {
        b: fs::basename(&p.b),
        utf8: p.utf8,
    }
}

/// `$p =~ /\.jsonl\z/i`.
pub fn is_jsonl(p: &PStr) -> bool {
    hit(&names().jsonl, p)
}

/// secrets::is_log_or_json: a secret found in one is redacted, where another file is withheld.
pub fn is_log_or_json(path: &PStr) -> bool {
    names()
        .log
        .is_match(&Hay::new(&base(path)))
        .unwrap_or(false)
}

/// secrets::_forms: the path and, when it is another, its real one.
fn forms(path: &PStr) -> Vec<PStr> {
    if path.b.is_empty() {
        return Vec::new();
    }
    let real = fs::real_path(&path.b).map(|r| PStr::bytes(&r));
    let real = real.filter(|r| !util::eq(r, path));
    std::iter::once(path.clone()).chain(real).collect()
}

/// secrets::_config_dirs: Claude Code's settings folder, as given and real.
fn config_dirs() -> Vec<Vec<u8>> {
    let mut cd = settings_source::config_dir();
    while cd.last() == Some(&b'/') {
        cd.pop();
    }
    let real = fs::real_path(&cd).filter(|r| *r != cd);
    let mut out = vec![cd];
    out.extend(real);
    out.retain(|d| !d.is_empty());
    out
}

fn never(p: &PStr) -> bool {
    if is_jsonl(p) {
        let place = b"/.claude/projects/";
        if p.b.windows(place.len()).any(|w| w == place) {
            return true;
        }
        let under = |cd: &Vec<u8>| {
            let dir = PStr::bytes(&util::join(&[cd, b"/projects/"]));
            p.key_form().starts_with(&dir.key_form())
        };
        if config_dirs().iter().any(under) {
            return true;
        }
    }
    let (name, env) = (base(p), &names().environment);
    // "env.ou\u{1e97}": Perl finds the word there
    let vague = name
        .b
        .get(..3)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"env"));
    hit(env, &name) || vague && env.unsure(&Hay::new(&name))
}

/// secrets::never_copy: a transcript or another *.jsonl under the settings folder's `projects`, or a dump
/// of an environment.
pub fn never_copy(path: &PStr) -> bool {
    forms(path).iter().any(never)
}

/// classify_file's answer. A copy and a redacted copy come with the bytes that were scanned: what the
/// caller writes is what the gate read.
#[derive(Clone, Debug, PartialEq)]
pub enum Class {
    Copy(Vec<u8>),
    Redact(Vec<Hit>, Vec<u8>),
    Withhold(Vec<Hit>),
}

fn withheld(rule: &str) -> Class {
    Class::Withhold(vec![Hit {
        rule: rule.into(),
        id: jsonc::s(rule),
        class: "HARD".into(),
        count: 1,
    }])
}

impl RunCtx {
    /// secrets::denied_name: the name of the path, or of its real target, is on the spec's deny list or
    /// the user's. A spec that cannot be read names none, as in Perl: then the scan has no rules and
    /// lets nothing through. An error is no permission.
    pub fn denied_name(&mut self, path: &PStr) -> Result<bool, String> {
        let rules = match (self.shipped(), &self.spec) {
            (Ok(rules), _) => Some(rules),
            (Err(_), Ok(spec)) => Some(std::sync::Arc::new(spec.deny_names()?)),
            (Err(_), Err(_)) => None,
        };
        // a user's name withholds whatever the shipped exceptions say
        let own = |b: &PStr| self.extra.names.iter().any(|(_, rx)| hit(rx, b));
        let shipped = |b: &PStr| {
            let rules = rules.as_ref();
            rules.is_some_and(|r| secrets::denied_base(r, b))
        };
        let denied = |p: &PStr| own(&base(p)) || shipped(&base(p));
        Ok(forms(path).iter().any(denied))
    }

    /// secrets::classify_file. An error (a spec that cannot be read, [`secrets::OVER_BUDGET`]) is no
    /// permission to copy.
    pub fn classify_file(&mut self, path: &PStr) -> Result<Class, String> {
        if self.denied_name(path)? || never_copy(path) {
            return Ok(withheld("deny-name"));
        }
        let Some(raw) = fs::read_file(&path.b, Some(SCAN_MAX + 1)) else {
            return Ok(withheld("unreadable"));
        };
        if raw.len() > SCAN_MAX {
            return Ok(withheld("too-large"));
        }
        let hits = self.scan(&PStr::bytes(&raw))?;
        Ok(if hits.is_empty() {
            Class::Copy(raw)
        } else if !is_log_or_json(path) && secrets::has_hard(&hits) {
            Class::Withhold(hits)
        } else {
            Class::Redact(hits, raw)
        })
    }
}
