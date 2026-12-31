//! watchexport/bundle: the `report` zip, written and read (plugin/helper/lib/watch/bundle.pm). Entries
//! are written stored, which is a form Perl writes too (where it has no deflate module), and read stored
//! or deflated. No encryption, no links, no absolute names, no `..`.

use super::inflate::inflate;
use crate::sha::crc32;
use crate::timefmt;

/// One file of a bundle: its name and bytes.
pub type Entry = (String, Vec<u8>);

/// _dos_time: local time and date in the zip's form.
fn dos_time(t: f64) -> (u16, u16) {
    let Some(l) = timefmt::localtime(t.trunc() as i64) else {
        return (0, 1 << 5 | 1);
    };
    let year = l.year.max(1980) - 1980;
    let date = (year << 9) | i64::from(l.mon) << 5 | i64::from(l.mday);
    let time = i64::from(l.hour) << 11 | i64::from(l.min) << 5 | (i64::from(l.sec) / 2);
    (time as u16, date as u16)
}

/// safe_name: a relative name with no `..`, no backslash and no control character.
pub fn safe_name(n: &[u8]) -> bool {
    (1..=200).contains(&n.len())
        && !n.starts_with(b"/")
        && !n.windows(2).any(|w| w == b"//")
        && !n.split(|c| *c == b'/').any(|p| p == b"..")
        && !n.iter().any(|c| *c == b'\\' || *c < 0x20 || *c == 0x7f)
}

/// A regular file, 0600, in the external attributes of an entry made on Unix.
const PLAIN: u32 = 0o100600 << 16;
const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
/// The names are UTF-8.
const UTF8: u16 = 0x0800;

fn u16s(out: &mut Vec<u8>, l: &[u16]) {
    l.iter().for_each(|n| out.extend(n.to_le_bytes()));
}

fn u32s(out: &mut Vec<u8>, l: &[u32]) {
    l.iter().for_each(|n| out.extend(n.to_le_bytes()));
}

/// zip: the archive of these entries. An unsafe name, or more than the form holds, ends the report.
pub fn zip(entries: &[Entry], now: f64) -> Result<Vec<u8>, String> {
    let (time, date) = dos_time(now);
    let (mut out, mut cd) = (Vec::new(), Vec::new());
    let size = |n: usize| u32::try_from(n).map_err(|_| "report: too large".to_string());
    for (name, data) in entries {
        if !safe_name(name.as_bytes()) {
            return Err("bundle: bad entry name".into());
        }
        let (crc, len, at) = (crc32(data), size(data.len())?, size(out.len())?);
        u32s(&mut out, &[LOCAL]);
        u16s(&mut out, &[20, UTF8, 0, time, date]);
        u32s(&mut out, &[crc, len, len]);
        u16s(&mut out, &[name.len() as u16, 0]);
        out.extend(name.as_bytes());
        out.extend(data);
        u32s(&mut cd, &[CENTRAL]);
        u16s(&mut cd, &[3 << 8 | 20, 20, UTF8, 0, time, date]);
        u32s(&mut cd, &[crc, len, len]);
        u16s(&mut cd, &[name.len() as u16, 0, 0, 0, 0]);
        u32s(&mut cd, &[PLAIN, at]);
        cd.extend(name.as_bytes());
    }
    let n = u16::try_from(entries.len()).map_err(|_| "report: too many files".to_string())?;
    let (at, len) = (size(out.len())?, size(cd.len())?);
    out.extend(cd);
    u32s(&mut out, &[END]);
    u16s(&mut out, &[0, 0, n, n]);
    u32s(&mut out, &[len, at]);
    u16s(&mut out, &[0]);
    Ok(out)
}

/// An entry as it was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    pub name: Vec<u8>,
    /// None: it could not be read.
    pub data: Option<Vec<u8>>,
    pub symlink: bool,
    pub encrypted: bool,
    /// `method`, `size` or `crc`.
    pub error: Option<&'static str>,
}

/// unzip: the entries, and why the reading ended early.
pub fn unzip(z: &[u8]) -> (Vec<Read>, Option<&'static str>) {
    let u16_at = |p: usize| usize::from(u16::from_le_bytes([z[p], z[p + 1]]));
    let u32_at = |p: usize| u32::from_le_bytes([z[p], z[p + 1], z[p + 2], z[p + 3]]);
    let long = |p: usize| u32_at(p) as usize;
    let end = z.windows(4).rposition(|w| w == END.to_le_bytes());
    let Some(end) = end.filter(|e| z.len() - e >= 22) else {
        return (Vec::new(), Some("no-end-record"));
    };
    // the entries in all, not those "on this disk" (end + 8)
    let (n, size, from) = (u16_at(end + 10), long(end + 12), long(end + 16));
    if from + size > z.len() {
        return (Vec::new(), Some("bad-directory"));
    }
    let mut out = Vec::new();
    let mut p = from;
    for _ in 0..n {
        if p + 46 > z.len() || u32_at(p) != CENTRAL {
            // (Perl gives no entry here, those before it included)
            return (Vec::new(), Some("bad-directory"));
        }
        let (made, flags, method) = (u16_at(p + 4), u16_at(p + 8), u16_at(p + 10));
        let (crc, csize, size) = (u32_at(p + 16), long(p + 20), long(p + 24));
        let (nlen, xlen, clen) = (u16_at(p + 28), u16_at(p + 30), u16_at(p + 32));
        let (ext, at) = (u32_at(p + 38), long(p + 42));
        let mode = ext >> 16 & 0o170_000;
        let mut r = Read {
            name: part(z, p + 46, nlen).unwrap_or_default().to_vec(),
            symlink: made >> 8 == 3 && mode == 0o120_000,
            encrypted: flags & 1 == 1,
            ..Read::default()
        };
        p += 46 + nlen + xlen + clen;
        if at + 30 > z.len() || u32_at(at) != LOCAL {
            return (out, Some("bad-local-header"));
        }
        let body = part(z, at + 30 + u16_at(at + 26) + u16_at(at + 28), csize);
        r.data = match method {
            0 => body.map(<[u8]>::to_vec),
            8 => body.and_then(|b| inflate(b, size).ok()),
            _ => None,
        };
        r.error = match &r.data {
            None if method != 0 => Some("method"),
            Some(d) if d.len() != size => Some("size"),
            Some(d) if crc32(d) != crc => Some("crc"),
            _ => None,
        };
        out.push(r);
    }
    (out, None)
}

/// Perl's substr: what there is of `len` bytes at `at`; None past the end.
fn part(z: &[u8], at: usize, len: usize) -> Option<&[u8]> {
    let rest = z.get(at..)?;
    Some(&rest[..len.min(rest.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for n in ["a", "rows/0123456789ab.jsonl", "a..b/..c", &"x".repeat(200)] {
            assert!(safe_name(n.as_bytes()), "{n}");
        }
        for n in [
            "",
            "/a",
            "a//b",
            "..",
            "a/..",
            "../a",
            "a\\b",
            "a\nb",
            "a\x7f",
            &"x".repeat(201),
        ] {
            assert!(!safe_name(n.as_bytes()), "{n:?}");
        }
    }

    #[test]
    fn a_bundle_reads_back() {
        let e = vec![
            ("README.txt".to_string(), b"hi\n".to_vec()),
            ("rows/x".into(), vec![]),
        ];
        let z = zip(&e, 1_792_580_712.0).unwrap();
        let (r, err) = unzip(&z);
        assert_eq!(err, None);
        assert!(r.iter().all(|r| r.error.is_none() && !r.symlink));
        let back = r.into_iter().map(|r| {
            (
                String::from_utf8(r.name).unwrap(),
                r.data.unwrap_or_default(),
            )
        });
        assert_eq!(back.collect::<Vec<_>>(), e);
        assert_eq!(unzip(&z[..z.len() - 1]).1, Some("no-end-record"));
        let mut bad = z.clone();
        bad[40] ^= 1;
        assert_eq!(unzip(&bad).0[0].error, Some("crc"));
        assert!(zip(&[("../x".into(), vec![])], 0.0).is_err());
    }
}
