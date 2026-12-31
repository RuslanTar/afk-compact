//! watchexport/build: a bundle from the logs (plugin/helper/lib/watch/export.pm `build`, `_assemble`):
//! the files are staged, each passes the identity scan and the secret scan or is withheld, the manifest
//! passes both too or there is no report, and what is left is zipped. Over the size given, the oldest rows
//! go first.

use super::bundle::{self, Entry};
use super::content::{self, Content};
use super::identity::{self, System};
use super::keep_warm::keep_warm;
use super::readme::{With, readme};
use super::schema::{self, CONTENT};
use super::transform::Transform;
use super::{probes, scan};
use crate::corelib::util;
use crate::jsonc::{self, Num, Val, map};
use crate::plat::fs;
use crate::timefmt;
use crate::watch::ctx::Ctx;
use crate::watch::{files, io};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

/// `$SCHEMA_NAME_SUFFIX`.
pub const SCHEMA_SUFFIX: &str = "-report/1";

/// Why a file is not in the bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// So many of the names.
    Identity(usize),
    /// The rules that hit.
    Secret(Vec<Vec<u8>>),
    /// A summary or a handoff, and the names of the user's account could not be read.
    Account,
}

impl Reason {
    pub fn word(&self) -> &'static str {
        match self {
            Reason::Identity(_) | Reason::Account => "identity",
            Reason::Secret(_) => "secret",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Withheld {
    pub file: String,
    pub reason: Reason,
}

/// What a bundle is built from, besides the logs.
pub struct Ask<'a> {
    pub ctx: &'a Ctx,
    pub spec: &'a Val,
    pub brand: &'a str,
    pub config: Val,
    pub system: &'a System,
    /// Rows from this time on; None: all.
    pub since: Option<f64>,
    pub max_bytes: usize,
    pub salt: &'a [u8],
    pub install_id: Option<&'a str>,
    /// The names the files with checked values may not hold.
    pub identity: &'a [Vec<u8>],
    /// Those a summary or a handoff may not hold.
    pub identity_all: &'a [Vec<u8>],
    /// Whether the account's own names are among them: without, no summary and no handoff goes in.
    pub account: bool,
    /// The files the user added, by kind.
    pub added: Vec<(&'static str, Vec<content::File>)>,
    pub with: With,
    pub started: Instant,
}

pub struct Built {
    pub zip: Vec<u8>,
    pub entries: Vec<Entry>,
    pub withheld: Vec<Withheld>,
    pub rows: usize,
    pub from: Option<f64>,
    pub to: Option<f64>,
    pub truncated: bool,
    /// Where each summary and handoff was read, by its name in the zip.
    pub sources: BTreeMap<String, Vec<u8>>,
}

/// One exported row: its session's hash, its time, the row.
type Row = (Vec<u8>, f64, Val);

/// _canon.
fn line(v: &Val) -> Vec<u8> {
    let mut b = io::encode(v);
    b.push(b'\n');
    b
}

/// _notice_id: the first-run notice's marker.
fn notice_id(spec: &Val) -> Vec<u8> {
    let id = spec.get("notice").and_then(|n| io::text_at(n, "id"));
    let ok = |b: &Vec<u8>| {
        let part = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-';
        (1..=32).contains(&b.len()) && b.iter().all(part)
    };
    id.filter(ok).unwrap_or_else(|| b"watcher-1".to_vec())
}

/// _stamp: `2026-10-21 14:05 +0300`.
fn stamp(t: f64) -> String {
    let iso = io::iso(t.trunc());
    let (day, time) = iso.split_once('T').unwrap_or((&iso, ""));
    let offset: String = time.chars().skip(12).filter(|c| *c != ':').collect();
    format!("{day} {} {offset}", time.get(..5).unwrap_or(""))
}

/// The files that do not depend on which rows are kept, scanned once.
struct Fixed {
    ok: Vec<Entry>,
    withheld: Vec<Withheld>,
}

struct Builder<'a> {
    ask: &'a Ask<'a>,
    scan: &'a mut scan::Scanner,
    dropped: Val,
    versions: Val,
    before: Fixed,
    /// The user's added texts, until they are scanned.
    added: Vec<Entry>,
    after: Option<Fixed>,
}

fn number(n: usize) -> Val {
    Val::Num(Num::Iv(n as i64))
}

fn date(t: Option<f64>) -> Val {
    t.map_or(Val::Null, |t| jsonc::s(&files::local_date(t)))
}

/// Both scans of the staged files: a hit withholds the file.
fn sift(ask: &Ask, scan: &mut scan::Scanner, staged: Vec<Entry>) -> Fixed {
    let mut out = Fixed {
        ok: Vec::new(),
        withheld: Vec::new(),
    };
    for (name, data) in staged {
        let free = schema::content_kind(name.as_bytes()).is_some();
        let names = if free { ask.identity_all } else { ask.identity };
        let n = identity::hits(&data, names);
        let reason = if free && !ask.account {
            Some(Reason::Account)
        } else if n > 0 {
            Some(Reason::Identity(n))
        } else {
            let mut rules = scan.hits(&scan::text_of(name.as_bytes(), &data));
            let mut seen = BTreeSet::new();
            rules.retain(|r| seen.insert(r.clone()));
            (!rules.is_empty()).then_some(Reason::Secret(rules))
        };
        match reason {
            Some(reason) => out.withheld.push(Withheld { file: name, reason }),
            None => out.ok.push((name, data)),
        }
    }
    out
}

/// build.
pub fn build(ask: &Ask, scan: &mut scan::Scanner) -> Result<Built, String> {
    let watch = &ask.ctx.watch;
    let mut x = Transform::new(ask.salt, Some(ask.spec));
    let added: Vec<Content> = ask
        .added
        .iter()
        .flat_map(|(kind, l)| content::entries(kind, l, &x))
        .collect();
    let logged = content::all_rows(watch);
    let mut versions = BTreeSet::new();
    let mut by_session: BTreeMap<Vec<u8>, Vec<(f64, Val)>> = BTreeMap::new();
    for (sid, rows) in &logged {
        let hash = x.hash(sid).unwrap_or_default().into_bytes();
        for r in rows {
            let t = io::text_at(r, "ts").and_then(|t| io::parse_iso(&t));
            if ask.since.is_some_and(|since| t.is_none_or(|t| t < since)) {
                continue;
            }
            let Some(own) = x.row(r) else { continue };
            versions.extend(io::text_at(&own, "cc_version"));
            let to = by_session.entry(hash.clone()).or_default();
            to.push((t.unwrap_or(0.0), own));
        }
    }
    let of =
        |(h, l): (Vec<u8>, Vec<(f64, Val)>)| l.into_iter().map(move |(t, r)| (h.clone(), t, r));
    let mut rows: Vec<Row> = by_session.into_iter().flat_map(of).collect();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    let raw: Vec<&Val> = logged.iter().flat_map(|(_, l)| l).collect();
    let file = |name: &str, v: &Val| (name.to_string(), line(v));
    let sources = added.iter().map(|c| (c.name.clone(), c.path.clone()));
    let sources = sources.collect();
    let before = vec![
        (
            "README.txt".to_string(),
            readme(ask.brand, ask.with).into_bytes(),
        ),
        file("config.json", &ask.config),
        file("probes.json", &probes::probes(watch, &raw)),
        file("sizes.json", &content::sizes(watch)),
    ];
    let added = added.into_iter().map(|c| (c.name, c.data)).collect();
    let dropped = x.dropped.iter();
    let dropped = dropped.map(|(k, n)| (k.clone(), Val::Num(Num::Iv(*n))));
    let mut b = Builder {
        ask,
        dropped: super::transform::object(dropped.collect::<Vec<_>>()),
        versions: Val::Arr(versions.iter().map(|v| io::bstr(v)).collect()),
        before: sift(ask, scan, before),
        added,
        after: None,
        scan,
    };
    let (mut cut, mut truncated) = (0, false);
    loop {
        let keep = &rows[cut..];
        let mut built = b.assemble(keep, truncated)?;
        if built.zip.len() <= ask.max_bytes || keep.is_empty() {
            built.sources = sources;
            return Ok(built);
        }
        truncated = true;
        cut += (keep.len() / 10).max(1);
    }
}

impl Builder<'_> {
    /// _assemble: the bundle of these rows.
    fn assemble(&mut self, keep: &[Row], truncated: bool) -> Result<Built, String> {
        let ask = self.ask;
        let mut sessions: BTreeMap<Vec<u8>, Vec<&Val>> = BTreeMap::new();
        for (h, _, r) in keep {
            sessions.entry(h.clone()).or_default().push(r);
        }
        let times = keep.iter().map(|r| r.1).filter(|t| *t != 0.0);
        let from = times.clone().reduce(f64::min);
        let to = times.reduce(f64::max);
        let mut staged = vec![("keep-warm.json".to_string(), line(&keep_warm(&sessions)))];
        staged.extend(sessions.iter().map(|(h, rows)| {
            let name = format!("rows/{}.jsonl", String::from_utf8_lossy(h));
            (name, rows.iter().flat_map(|r| line(r)).collect())
        }));
        self.scan.read_again();
        let own = sift(ask, self.scan, staged);
        // the added texts after the rows, as Perl stages them, and once: no cut changes them
        if self.after.is_none() {
            self.scan.read_again();
            let added = std::mem::take(&mut self.added);
            self.after = Some(sift(ask, self.scan, added));
        }
        let all = [&self.before, &own, self.after.as_ref().expect("set above")];
        let ok: Vec<Entry> = all.iter().flat_map(|f| f.ok.clone()).collect();
        let withheld: Vec<Withheld> = all.iter().flat_map(|f| f.withheld.clone()).collect();
        let manifest = self.manifest(&ok, &withheld, (from, to, truncated));
        let text = line(&manifest);
        if identity::hits(&text, ask.identity) > 0 {
            return Err("report: identity in the manifest".into());
        }
        let hits = self
            .scan
            .manifest_hits(&scan::text_of(b"manifest.json", &text));
        if !hits.is_empty()
            && hits
                .iter()
                .all(|h| h == crate::secrets::TIMEOUT_RULE.as_bytes())
        {
            return Err(
                "report: a secret_extra_rules pattern could not finish on the manifest \
                (make the pattern simpler)"
                    .into(),
            );
        }
        if !hits.is_empty() {
            return Err("report: secret in the manifest".into());
        }
        let (mut entries, rest): (Vec<Entry>, Vec<Entry>) =
            ok.into_iter().partition(|(n, _)| n == "README.txt");
        entries.push(("manifest.json".into(), text));
        entries.extend(rest);
        Ok(Built {
            zip: bundle::zip(&entries, ask.ctx.now)?,
            entries,
            withheld,
            rows: keep.len(),
            from,
            to,
            truncated,
            sources: BTreeMap::new(),
        })
    }

    fn manifest(
        &self,
        ok: &[Entry],
        withheld: &[Withheld],
        (from, to, truncated): (Option<f64>, Option<f64>, bool),
    ) -> Val {
        let ask = self.ask;
        let marker = util::join(&[&ask.ctx.watch, b"/notice/", &notice_id(ask.spec), b".shown"]);
        let release = &ask.system.release;
        let major = release.iter().take_while(|c| c.is_ascii_digit()).count();
        let release = if major > 0 {
            &release[..major]
        } else {
            release
        };
        let file = |(name, data): &Entry| {
            map(vec![
                ("name", jsonc::s(name)),
                ("bytes", number(data.len())),
                ("sha256", jsonc::s(&files::sha256_hex(data))),
            ])
        };
        let left_out = |w: &Withheld| {
            let why = match &w.reason {
                Reason::Identity(n) => ("count", number(*n)),
                Reason::Secret(l) => ("rules", Val::Arr(l.iter().map(|r| io::bstr(r)).collect())),
                Reason::Account => ("count", number(0)),
            };
            map(vec![
                ("file", jsonc::s(&w.file)),
                ("reason", jsonc::s(w.reason.word())),
                why,
            ])
        };
        let mut kv = vec![
            ("schema", jsonc::s(&format!("{}{SCHEMA_SUFFIX}", ask.brand))),
            ("plugin", jsonc::s(ask.brand)),
            ("plugin_version", io::plain(ask.ctx.plugin_version.clone())),
            ("created", jsonc::s(&stamp(ask.ctx.now))),
            ("install_id", ask.install_id.map_or(Val::Null, jsonc::s)),
            ("cc_versions_seen", self.versions.clone()),
            (
                "os",
                map(vec![
                    ("name", io::bstr(&ask.system.name)),
                    ("release_major", io::bstr(release)),
                    ("arch", io::bstr(&ask.system.arch)),
                ]),
            ),
            // what made this bundle: `perl <version>` from the Perl helper
            (
                "runtime",
                jsonc::s(concat!("native ", env!("CARGO_PKG_VERSION"))),
            ),
            (
                "window",
                map(vec![
                    ("from", date(from)),
                    ("to", date(to)),
                    ("truncated", Val::Bool(truncated)),
                    ("since", date(ask.since)),
                ]),
            ),
            ("notice_shown", Val::Bool(fs::path(&marker).exists())),
            (
                "watcher",
                jsonc::s(if ask.ctx.settings.off {
                    "off"
                } else {
                    "shadow"
                }),
            ),
            ("files", Val::Arr(ok.iter().map(file).collect())),
            (
                "withheld",
                Val::Arr(withheld.iter().map(left_out).collect()),
            ),
            ("dropped", self.dropped.clone()),
            (
                "scan",
                map(vec![
                    (
                        "secret_rules_version",
                        ask.spec.get("spec_version").cloned().unwrap_or(Val::Null),
                    ),
                    ("identity_list_size", number(ask.identity.len())),
                ]),
            ),
            ("export_schema", Val::Num(Num::Iv(schema::VERSION))),
            (
                "spec_version",
                schema::spec_version(Some(ask.spec)).map_or(Val::Null, |v| Val::Num(Num::Iv(v))),
            ),
            ("ms", number(ask.started.elapsed().as_millis() as usize)),
        ];
        // only in a bundle the user added that kind to
        let of_kind = |kind: &str, name: &str| schema::content_kind(name.as_bytes()) == Some(kind);
        let counts: Vec<(String, Val)> = CONTENT
            .iter()
            .filter(|(kind, _)| ask.with.has(kind))
            .flat_map(|(kind, flag)| {
                let n = ok.iter().filter(|(n, _)| of_kind(kind, n)).count();
                let held = withheld.iter().filter(|w| of_kind(kind, &w.file)).count();
                [
                    (flag.to_string(), Val::Bool(true)),
                    (format!("{kind}_n"), number(n)),
                    (format!("{kind}_withheld"), number(held)),
                ]
            })
            .collect();
        kv.extend(counts.iter().map(|(k, v)| (k.as_str(), v.clone())));
        map(kv)
    }
}

/// The name of the zip: the brand, local time and the install id's start.
pub fn zip_name(brand: &str, now: f64, install_id: Option<&str>) -> String {
    let t = timefmt::iso(now.trunc(), false);
    let at = |from: usize, to: usize| t.get(from..to).unwrap_or("");
    let id = install_id.unwrap_or("dryrun00");
    format!(
        "{brand}-report-{}_{}-{}-{}-{}.zip",
        at(0, 10),
        at(11, 13),
        at(14, 16),
        at(17, 19),
        &id[..id.len().min(8)]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The files are scanned in the order Perl stages them, the user's own texts last: the time that the
    /// user's patterns have is spent on the rows first. What is cut from the rows leaves the fixed files
    /// as they are.
    #[test]
    fn the_added_texts_are_scanned_after_the_rows() {
        let d = std::env::temp_dir().join(format!("store-build-order-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let at = |n: &str| fs::os_text(d.join(n).as_os_str());
        let rows = "{\"ts\":\"2026-10-21T10:00:00Z\",\"ev\":\"thrash\",\"compactions\":77}\n";
        std::fs::write(d.join("a-1.jsonl"), rows.repeat(200)).unwrap();
        std::fs::write(d.join("s.md"), "the summary\n").unwrap();
        let ctx = Ctx::of_perl(&map(vec![("watch", io::bstr(&at("")))]));
        for max_bytes in [1 << 20, 1] {
            let mut scan = scan::Scanner::plain();
            let ask = Ask {
                ctx: &ctx,
                spec: &Val::Null,
                brand: "b",
                config: Val::Null,
                system: &System::default(),
                since: None,
                max_bytes,
                salt: b"salt",
                install_id: None,
                identity: &[],
                identity_all: &[],
                account: true,
                added: vec![(
                    "summaries",
                    vec![content::File {
                        path: at("s.md"),
                        bytes: 12,
                    }],
                )],
                with: With::default(),
                started: Instant::now(),
            };
            build(&ask, &mut scan).unwrap();
            let place = |t: &[u8]| -> Vec<usize> {
                let all = scan.seen.iter().enumerate();
                all.filter(|(_, s)| s.windows(t.len()).any(|w| w == t))
                    .map(|(i, _)| i)
                    .collect()
            };
            let (row, own) = (place(b"77\n"), place(b"the summary"));
            assert_eq!(own.len(), 1, "{max_bytes}");
            assert!(
                row[0] < own[0],
                "{max_bytes}: rows {row:?}, summary {own:?}"
            );
            // with no names of the account the summary stays out, unscanned
            let mut scan = scan::Scanner::plain();
            let ask = Ask {
                account: false,
                ..ask
            };
            let b = build(&ask, &mut scan).unwrap();
            let l: Vec<_> = b.withheld.iter().map(|w| w.reason.clone()).collect();
            assert_eq!(l, [Reason::Account]);
            assert!(b.entries.iter().all(|(n, _)| !n.starts_with("summaries/")));
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
