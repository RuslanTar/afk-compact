//! `status`: the rulings pages setting and the health line (cmd/status.pl `rulings_setting_line`,
//! `health_lines`).

use super::{Piece, digits, ev};
use crate::corelib::rc::RunCtx;
use crate::corelib::settings::Source;
use crate::corelib::util;
use crate::jsonc::{PStr, Val};

/// cmd/status.pl `rulings_setting_line`.
pub fn rulings_setting_line(rc: &RunCtx) -> PStr {
    if util::truthy(Some(rc.settings.value("rulings_pages"))) {
        "rulings pages: on (experimental: it can lose a ruling; see the limitations page)"
    } else if rc.settings.source("rulings_pages") == Source::Default {
        "rulings pages: off (the default; experimental)"
    } else {
        "rulings pages: off"
    }
    .piece()
}

/// What rulings/unfiled.json says now (cmd/status.pl `_unfiled_now`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfiled {
    /// The check of the last compaction did not finish, or the count is an older compaction's.
    Stale,
    Count(u64),
}

/// A row's whole number, 0 for anything else.
fn count(row: Option<&Val>, key: &str) -> i64 {
    let d = row.and_then(|r| digits(r.get(key)));
    d.map_or(0, |p| {
        let t = String::from_utf8_lossy(&p.b).into_owned();
        t.parse().unwrap_or(i64::MAX)
    })
}

/// cmd/status.pl `health_lines` over the session's hook rows: one line, once a compaction was checked or
/// rulings pages were rendered.
pub fn health_line(rows: &[Val], unfiled: Option<Unfiled>) -> Option<PStr> {
    let last = |name: &str| super::last(rows, name);
    let times = |name: &str| rows.iter().filter(|r| ev(r) == name.as_bytes()).count();
    let checked = last("health_compaction");
    let (delivered, pages) = (last("pages_delivered"), last("rulings_pages"));
    let said = times("retired_value_stated");
    if checked.is_none() && pages.is_none() && unfiled != Some(Unfiled::Stale) {
        return None;
    }
    let mut p = Vec::new();
    if checked.is_some() {
        p.push(format!("rulings {} in force", count(checked, "in_force")));
        let full = count(checked, "full");
        p.push(format!("{full} in full in the last summary"));
    } else {
        p.push("rulings: no compaction checked yet".into());
    }
    p.push(match (delivered, pages) {
        (Some(_), _) => format!(
            "pages {}/{} delivered",
            count(delivered, "found"),
            count(delivered, "pages")
        ),
        (None, Some(_)) => format!(
            "pages {} rendered, delivery not checked yet",
            count(pages, "pages")
        ),
        (None, None) => "pages none".into(),
    });
    p.push(format!(
        "retired {}, said {said} time{}",
        count(checked.or(pages), "retired"),
        super::plural(said)
    ));
    match (unfiled, checked) {
        (Some(Unfiled::Stale), _) => p.push("unfiled not checked".into()),
        (Some(Unfiled::Count(n)), Some(_)) => p.push(format!("unfiled {n}")),
        (None, Some(_)) => p.push(format!("unfiled {}", count(checked, "unfiled"))),
        (_, None) => {}
    }
    p.push(format!("shown only as an id {}", times("ruling_id_only")));
    Some(format!("health: {}", p.join(" · ")).piece())
}
