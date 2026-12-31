//! watch/spec_lists: the lists of the spec-literals block (plugin/helper/lib/watch/spec.pm `list`). The
//! caller's spec keeps its own string form: watch::json's bytes for the watcher, characters elsewhere.

use crate::jsonc::Val;

fn defined(v: Option<&Val>) -> Option<&Val> {
    v.filter(|v| !matches!(v, Val::Null))
}

/// watch::spec::list: a list's items (an object among them by its `literal`, `heading` or `text`, and
/// left out without one), an object's values by key order (null ones too), a plain value alone, and
/// nothing for a missing key.
pub fn list(spec: &Val, key: &str) -> Vec<Val> {
    match defined(spec.get(key)) {
        None => Vec::new(),
        Some(Val::Arr(a)) => a
            .iter()
            .filter_map(|v| match v {
                Val::Null => None,
                Val::Map(_) | Val::Obj(_) => ["literal", "heading", "text"]
                    .iter()
                    .find_map(|k| defined(v.get(k)))
                    .cloned(),
                v => Some(v.clone()),
            })
            .collect(),
        Some(Val::Map(kv) | Val::Obj(kv)) => {
            let mut kv: Vec<_> = kv.iter().collect();
            kv.sort_by(|a, b| a.0.key_form().cmp(&b.0.key_form()));
            kv.into_iter().map(|(_, v)| v.clone()).collect()
        }
        Some(v) => vec![v.clone()],
    }
}
