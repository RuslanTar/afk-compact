//! watchexport/config: config.json of a bundle (plugin/helper/lib/watch/export.pm `_config`): each
//! setting by its export class (numbers, on or off, a listed word, `custom` for a path, a list's length),
//! whether it is the default, and whether the clamp moves it. Never a value as it is written.

use super::transform::object;
use crate::corelib::ctx::Ctx;
use crate::corelib::settings::{Class, Key};
use crate::corelib::settings_read::{self, Resolved};
use crate::corelib::settings_view::{clamped_keys, export_view};
use crate::corelib::spec::Spec;
use crate::corelib::util;
use crate::jsonc::{self, Num, PStr, Val, map};
use crate::watch::io;

/// %settings::EXPORT's word for a class.
fn class_name(c: Class) -> &'static str {
    match c {
        Class::Num => "num",
        Class::Bool => "bool",
        Class::Enum => "enum",
        Class::Path => "path",
        Class::List => "list",
        Class::Drop => "drop",
    }
}

/// `\A-?[0-9]+(?:\.[0-9]+)?\z`.
fn number_text(b: &[u8]) -> bool {
    let b = b.strip_prefix(b"-").unwrap_or(b);
    let digits = |d: &[u8]| !d.is_empty() && d.iter().all(u8::is_ascii_digit);
    let mut parts = b.splitn(2, |c| *c == b'.');
    parts.next().is_some_and(digits) && parts.next().is_none_or(digits)
}

/// _same: two exported values, numbers by their value, a bool as 1 or 0.
fn same(x: &Val, y: &Val) -> bool {
    let plain = |v: &Val| match v {
        Val::Bool(b) => Some(PStr::ascii(if *b { "1" } else { "0" })),
        v => util::plain(v),
    };
    let (x, y) = match (plain(x), plain(y)) {
        (Some(x), Some(y)) => (x, y),
        (x, y) => return x.is_none() && y.is_none(),
    };
    if number_text(&x.b) && number_text(&y.b) {
        let n = |p: PStr| io::number(&Val::Str(p));
        return n(x) == n(y);
    }
    util::eq(&x, &y)
}

/// An exported value as config.json has it.
fn plain(v: Val) -> Val {
    match v {
        Val::Bool(b) => Val::Bool(b),
        Val::Num(Num::Nv(0.0)) => Val::Num(Num::Iv(0)),
        v => io::plain(v),
    }
}

fn row((key, value): &(&'static Key, Val), default: &Val, clamped: bool) -> Val {
    map(vec![
        ("class", jsonc::s(class_name(key.class))),
        ("value", plain(value.clone())),
        ("default", Val::Bool(same(value, default))),
        ("clamped", Val::Bool(clamped)),
    ])
}

/// _config over the settings in force.
pub fn config(ctx: &Ctx, settings: &Resolved, spec: Option<&Spec>) -> Val {
    let now = export_view(ctx, settings);
    let defaults = export_view(ctx, &settings_read::defaults(ctx));
    let clamped = clamped_keys(ctx, settings, spec);
    let keys = now.iter().map(|own| {
        let name = own.0.name;
        let default = defaults.iter().find(|(k, _)| k.name == name);
        let default = default.map_or(&Val::Null, |(_, v)| v);
        let r = row(own, default, clamped.contains(name));
        (name.as_bytes().to_vec(), r)
    });
    map(vec![
        ("available", Val::Bool(true)),
        ("keys", object(keys.collect::<Vec<_>>())),
    ])
}
