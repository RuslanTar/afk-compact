//! stamp: `stamp --stage DIR` prints the time of now and notes it in the stage's stamps.log, the times the
//! publish lint accepts as printed by the helper (plugin/helper/lib/skills/stamp.pm); and the line writer
//! of the stage's own files (lib/skills/util.pm `append_line`).

use super::cli::{self, End};
use super::sutil::{self, glue};
use super::{stage, stamps};
use crate::jsonc::PStr;
use crate::plat::fs::Died;
use std::ffi::OsString;

/// skills::util::append_line: text with its newline to the end of a file, whose folder must be there.
pub fn append_line(path: &PStr, line: &PStr) -> Result<(), Died> {
    crate::lock::append_line(&path.b, &line.b)
}

/// The row of one printed time.
pub fn note(dir: &PStr, now: i64, shown: &str) -> Result<(), Died> {
    let row = format!("{}\t{shown}\n", stamps::iso_local(Some(now)));
    append_line(&glue(&[dir, &"/stamps.log"]), &PStr::ascii(&row))
}

pub fn run(argv: &[OsString]) -> i32 {
    cli::main("stamp", |out| {
        let o = cli::opts("stamp", None, argv)?;
        if let Some(a) = o.rest().first() {
            return Err(unexpected(a));
        }
        let st = stage::open_stage("stamp", o.text("stage"))?;
        let now = sutil::now();
        let shown = stamps::stamp(Some(now));
        note(&st.dir, now, &shown)?;
        out.say_str(&shown);
        Ok(0)
    })
}

/// `die skills::cli::usage('unexpected argument ' . $argv->[0])`.
pub fn unexpected(a: &PStr) -> End {
    End::Usage(glue(&[&"unexpected argument ", a]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stage moved away is not made again.
    #[test]
    fn a_line_makes_no_folder() {
        let name = format!(
            "store-gone-{}-{}",
            std::process::id(),
            crate::sha::rand_hex(6)
        );
        let dir = std::env::temp_dir().join(name);
        let file = dir.join("stamps.log");
        let path = PStr::bytes(file.to_str().unwrap().as_bytes());
        let e = crate::lock::append_line(&path.b, b"x\n").unwrap_err();
        assert!(
            e.0.starts_with(&[b"append ", &path.b[..], b": "].concat()),
            "{e}"
        );
        assert!(append_line(&path, &PStr::ascii("x\n")).is_err() && !dir.exists());
    }
}
