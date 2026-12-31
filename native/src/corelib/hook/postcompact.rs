//! hook/postcompact: PostCompact (plugin/helper/cmd/hook.pl on_PostCompact, _owed_done). Only with
//! `rulings_pages` off, where the rulings' index writes nothing.

use super::{Call, Done, actor};
use crate::corelib::{postcompact_run, turn_mode, util};
use crate::jsonc::Val;
use crate::plat::fs::{self, Died};
use crate::watch::hooks::given_of;
use std::io::{Seek, SeekFrom, Write};

pub fn postcompact(c: &mut Call) -> Result<Done, Died> {
    let (rc, p) = (&mut c.rc, &c.payload);
    if let Some(d) = rc.sid_dir() {
        let _ = turn_mode::note_post(&d, p);
    }
    let ran = postcompact_run::run(rc, p)?;
    if let Some(d) = rc.sid_dir() {
        owed_done(&d, p);
    }
    Ok(Done {
        out: None,
        given: ran.map_or(Val::Null, |r| {
            given_of(&r.scan, &r.verdict, r.rec_nonce.as_deref())
        }),
    })
}

/// hook.pl _owed_done: this main compaction finished, so a start-owed mark its PreCompact left (with the
/// pages on) owes its start pages from now on. Only an existing file is written.
fn owed_done(sid_dir: &[u8], p: &Val) {
    if actor::sub_payload(p) || actor::subagent_how(p).is_some() {
        return;
    }
    let file = util::join(&[sid_dir, b"/rulings/start-owed"]);
    let open = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(fs::path(&file));
    if let Ok(mut f) = open
        && f.seek(SeekFrom::End(0)).is_ok()
    {
        let _ = f.write_all(b"done\n");
    }
}
