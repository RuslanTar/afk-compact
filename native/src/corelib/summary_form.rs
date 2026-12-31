//! summary_form: the setting `summary_form` as a compaction with no dispatch record reads it
//! (plugin/helper/lib/settings.pm native_form, plus_form); a record's tag decides before it.

use super::settings::Resolved;
use super::util;

/// settings::native_form: Claude Code's own summary form is kept; not with the rulings pages on, which
/// find rulings by the lines of the plugin's form.
pub fn native_form(s: &Resolved) -> bool {
    let form = s.text("summary_form");
    (util::is(&form, "native") || util::is(&form, "native-plus"))
        && !util::truthy(Some(s.value("rulings_pages")))
}

/// settings::plus_form: PreCompact adds its one instruction to a main compaction.
pub fn plus_form(s: &Resolved) -> bool {
    native_form(s) && util::is(&s.text("summary_form"), "native-plus")
}
