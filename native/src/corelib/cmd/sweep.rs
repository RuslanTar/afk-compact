//! `sweep --sid S --nonce N [--transcript PATH] [--cwd DIR]` (plugin/helper/cmd/sweep.pl): one line a file
//! `<status>\t<origin>\t<copy or ->\t<bytes>\t<sha8>`, then `TOTAL ...`, then `WARN quota <bucket> <mb>`
//! when the bucket is over its quota.

use crate::args::{self, Stop};
use crate::corelib::sweep::{self, Ask};
use crate::corelib::{bucket, copies, nonce, util};
use crate::jsonc::PStr;
use crate::plat::fs;
use crate::timefmt;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| sweep(&args::bytes_of(argv)))
}

fn sweep(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("sweep", None, argv)?;
    let mut rc = args::init_sid("sweep", &opt, None)?;
    args::need(&opt, &["nonce"])?;
    let nonce = opt.value("nonce").unwrap_or(b"");
    if !nonce::valid(nonce) {
        return Err(Stop::die("usage: --nonce is 8 lowercase hex"));
    }
    let here = || {
        let dir = std::env::current_dir().ok()?;
        Some(fs::os_text(dir.as_os_str()))
    };
    let cwd = opt.value("cwd").map(<[u8]>::to_vec).or_else(here);
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let at = bucket::resolve(&mut rc, &sid, cwd.as_deref(), None, None)?;
    let id6 = &nonce[..6];
    let stem = copies::find(&at.path, id6).map(|copy| stem_of(&copy));
    let stem = stem.filter(|s| !s.b.is_empty()).unwrap_or_else(|| {
        let stamp = timefmt::file_stamp(timefmt::now());
        let sid8 = &sid[..sid.len().min(8)];
        PStr::bytes(&util::join(&[stamp.as_bytes(), b"_", sid8, b"-", id6]))
    });
    let r = sweep::run(
        &mut rc,
        &Ask {
            id6,
            nonce: Some(nonce),
            stem,
            transcript: opt.value("transcript"),
            budget_ms: Some(8000),
            bucket: Some(&at.path),
        },
    );
    r.lines.iter().for_each(args::out);
    Ok(r.exit)
}

/// The copy's name without `.md` (`s/\.md$//`: before a final newline too).
fn stem_of(copy: &PStr) -> PStr {
    let mut b = fs::basename(&copy.b);
    if b.ends_with(b".md\n") {
        b.truncate(b.len() - 4);
        b.push(b'\n');
    } else if b.ends_with(b".md") {
        b.truncate(b.len() - 3);
    }
    PStr { b, utf8: copy.utf8 }
}
