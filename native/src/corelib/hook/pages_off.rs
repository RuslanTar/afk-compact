//! hook/pages_off: the rulings pages' own commands, `hook SessionStart --page N` and
//! `hook UserPromptSubmit`, with the setting `rulings_pages` off: nothing is printed. With it on they are
//! Perl's (hook/mod.rs).

use super::{Call, actor};
use crate::corelib::live_records;
use crate::corelib::util;

/// hook.pl session_page up to its test of the setting: page N of a `clear` can be the first to run, so it
/// writes the lineage.
pub fn session_page(c: &mut Call) {
    let source = util::plain_at(&c.payload, "source");
    if actor::sub_payload(&c.payload) || !source.is_some_and(|s| util::is(&s, "clear")) {
        return;
    }
    let sid = c.rc.sid().unwrap_or(b"").to_vec();
    live_records::at_start(&mut c.rc, &sid, "clear");
}

/// hook.pl prompt_page up to its test of the setting: it reads and writes nothing.
pub fn prompt_page(_: &mut Call) {}
