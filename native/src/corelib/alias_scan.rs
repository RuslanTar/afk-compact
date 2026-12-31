//! alias_scan: the read-only alias of the plugin's former names (plugin/helper/lib/detect.pm
//! `alias_scan`): a handoff file whose marker and closing line were written under one of them. Nothing
//! writes this grammar.

use super::detect::{self, Grammar, Scan};
use super::rc::RunCtx;
use super::spec;
use super::util;
use crate::jsonc::PStr;
use crate::rx::Rx;

/// `/\A[a-z0-9][a-z0-9-]{0,63}\z/`: a name that can stand in the grammar.
pub fn name_ok(name: &[u8]) -> bool {
    let own = |c: &u8| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.len() <= 64 && name.first().is_some_and(own) && name.iter().all(|c| own(c) || *c == b'-')
}

/// A key's pattern with the plugin's name in it replaced; None when it does not hold the name.
fn renamed(rc: &RunCtx, key: &str, name: &str) -> Option<Rx> {
    let src = util::plain(rc.spec.as_ref().ok()?.get(key).ok()?)?;
    let brand = &rc.ctx.brand.b;
    let at = src.b.windows(brand.len()).position(|w| w == &brand[..])?;
    let own = name.replace('-', r"\-");
    let b = util::join(&[&src.b[..at], own.as_bytes(), &src.b[at + brand.len()..]]);
    spec::rx(&PStr { b, utf8: src.utf8 }).ok()
}

/// detect::alias_scan: the text's marker and closing line under `name`; None for a name that is none,
/// the plugin's own, or a grammar without the plugin's name. Whole markers alone.
pub fn alias_scan(rc: &RunCtx, text: &PStr, name: &str) -> Option<Scan> {
    let brand = &rc.ctx.brand.b;
    if !name_ok(name.as_bytes()) || brand.is_empty() || &brand[..] == name.as_bytes() {
        return None;
    }
    let marker = renamed(rc, "marker_re", name)?;
    let closing = renamed(rc, "sentinel_re", name)?;
    let g = Grammar::of(rc).ok()?.with_alias(marker, closing);
    detect::scan(&g, text, false).ok()
}
