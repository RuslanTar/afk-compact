//! spec_read: the spec's frontmatter keys and marker patterns (plugin/helper/lib/skills/spec.pm).

use super::perl::{Re, S};
use super::spec::{regex_at, strings};
use crate::corelib::spec::Spec;
use std::rc::Rc;

/// skills::spec::frontmatter_keys of `handoff`, `copy` or `export`.
pub fn frontmatter_keys(spec: Option<&Spec>, kind: &str) -> Vec<S> {
    strings(spec, &format!("frontmatter_keys_{kind}"))
}

/// skills::spec::marker_re.
pub fn marker_re(spec: Option<&Spec>) -> Option<Rc<Re>> {
    regex_at(spec, "marker_re")
}

/// skills::spec::sentinel_re.
pub fn sentinel_re(spec: Option<&Spec>) -> Option<Rc<Re>> {
    regex_at(spec, "sentinel_re")
}

/// skills::spec::fold_line_re.
pub fn fold_line_re(spec: Option<&Spec>) -> Option<Rc<Re>> {
    regex_at(spec, "fold_line_re")
}
