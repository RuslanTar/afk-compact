//! copies_lane: the stub that stands on disk for a summary that is not the plugin's, and what a summary
//! leaves to an automatic continue (plugin/helper/lib/copies.pm stub, lane_left).

use super::copies::NO_TEXT;
use super::copy_status::{Step1, lane_of};
use super::detect::{self, Scan};
use super::rc::number;
use super::util;
use crate::jsonc::{self, PStr, Val};

/// copies::stub: what was measured of the text, as one line of JSON; no word of it.
pub fn stub(s: &Scan) -> Vec<u8> {
    let mut kv = vec![
        ("v", number(1)),
        ("summary", jsonc::s(NO_TEXT)),
        ("sha256", jsonc::s(&s.sha256)),
        ("chars", number(s.chars)),
        ("shape", jsonc::s(&detect::shape_class(s))),
        ("check_tokens", detect::check_tokens(s)),
    ];
    let given = [
        ("nonce", jsonc::opt_str(s.nonce.as_deref())),
        ("scope", jsonc::opt_str(s.scope.as_deref())),
        ("marker_line", s.marker_line.clone()),
        ("sentinel_from_end", s.sentinel_from_end.clone()),
        (
            "sentinel_nonce",
            jsonc::opt_str(s.sentinel_nonce.as_deref()),
        ),
        (
            "sentinel_place",
            jsonc::opt_str(s.sentinel_place.as_deref()),
        ),
    ];
    kv.extend(given.into_iter().filter(|(_, v)| *v != Val::Null));
    let said = [
        ("native", s.native),
        ("empty", !util::has_nonspace(&s.normalized)),
        ("scope_missing", s.scope_missing),
        ("has_main_heading", s.has_main_heading),
        ("unclosed", s.unclosed),
    ];
    let said = said.into_iter().filter(|(_, on)| *on);
    kv.extend(said.map(|(k, _)| (k, Val::Bool(true))));
    let mut line = jsonc::encode_bytes(&jsonc::obj(kv));
    line.push(b'\n');
    line
}

/// copies::lane_left's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Left {
    pub finished: bool,
    /// A step to do that nothing holds.
    pub free: bool,
    /// One that waits for the user.
    pub user: bool,
}

/// copies::lane_left, lane.ts `laneLeft`: `nonok`: the summary is not in the handoff form; `driver`: the
/// measure names an Active driver.
pub fn lane_left(body: &PStr, nonok: bool, driver: bool) -> Left {
    let f = lane_of(body);
    let clear = f.todo == 0 && f.unmarked == 0;
    let done = match f.status.as_deref().unwrap_or("") {
        "finished" => {
            clear && matches!(f.step1, Step1::None | Step1::Proposed) && (f.elsewhere || f.listed)
        }
        "hard-blocked" | "soft-blocked" => false,
        _ => clear && f.done > 0 && !f.elsewhere && f.step1 == Step1::None,
    };
    Left {
        finished: !nonok && !f.unstable && !driver && done,
        free: !nonok && f.starts,
        user: !nonok && f.asks,
    }
}
