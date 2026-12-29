//! timefmt: ISO local time, stamps, lstart strings, TZ (step 5;
//! plugin/helper/lib/util.pm's time part).
//!
//! Local time is the C library's, as Perl's: `localtime_r` for POSIX::localtime and `mktime`
//! (isdst -1) for POSIX::mktime, so TZ, /etc/localtime and the zone data are read the way Perl
//! reads them on the same OS. The text is formatted here, not by strftime: every format util.pm
//! uses is numeric apart from lstart's day and month names, which are the C locale's (W-PROC-1's
//! rule; proc/ident.rs has the one place Perl differs, Linux's locale-following names).
//! `%z` (stamp, and iso through util.pm's `_offset`, which turns it into `+hh:mm`, or `Z` when
//! it is not `[+-]hhmm`) is the C library's own strftime text for localtime's fields (`Tm::z`):
//! - musl (the shipped Linux binary) prints the instant's offset (tm_gmtoff, seconds dropped),
//!   what util.pm's stamp() comment specifies, and what glibc's `date` prints.
//! - macOS's strftime prints the zone's offset of today by isdst, not the instant's, so a time
//!   from before a zone changed its rules gets today's offset there (Asia/Almaty in 2023:
//!   `+0500`, while it was +06; New York in 1811: `-0500`, not local mean time). Perl and
//!   macOS's `date` print the same, so native and Perl agree byte for byte on macOS.
//! - glibc Perl does not print the instant's offset where two instants share the local fields
//!   and the isdst: POSIX::strftime gets the nine fields and no tm_gmtoff, so Perl refills it
//!   by mktime of those fields with localtime's isdst, and gets one of the two instants. That
//!   is the hour repeated when a zone lowers its standard offset (Europe/Moscow 2014-10-26,
//!   Europe/Volgograd 2020-12-27, Asia/Almaty 2024-03-01) and the end of local mean time
//!   (America/New_York 1883-11-18 12:00, `-0456` against the instant's `-0500`). Which of the
//!   two Perl prints depends on its earlier mktime calls. The native keeps the instant's
//!   offset there; copying Perl cannot be exact (glibc's pick depends on earlier calls, and
//!   musl's mktime picks differently). tests/timefmt.rs checks these instants against `date`.
//!
//! The year is `%Y` of the C library Perl uses (`year`): macOS's has 4 digits, glibc's no zeros
//! before a year below 1000 (the shipped musl binary writes glibc's). `log` writes such a year
//! when a row's own time has one.
//!
//! Linux: the shipped binary links musl statically, while Perl uses the system's glibc. They
//! agree on every format above for the zones tests/timefmt.rs runs, except for the %z case
//! above and where the C libraries differ (measured in node:20, Perl 5.36, glibc, tzdata
//! 2025b):
//! - mktime with isdst -1 for a local time in a skipped or repeated hour (parse_iso without
//!   an offset, lstart_epoch): POSIX leaves the pick to the library, and they pick differently
//!   (musl: the earlier epoch of a repeated hour; glibc's pick also depends on its earlier
//!   calls). The vectors accept either (w_proc_1's `one_of`); a native and a Perl helper can
//!   disagree there, as two Perls on two OSes do.
//! - TZ=EST5EDT, CST6CDT, MST7MDT or PST8PDT: a POSIX TZ string without transition rules that
//!   is also a zoneinfo file. glibc reads the file (US rules); musl reads the string and, with
//!   no rules, applies summer time all year. The native is then an hour wrong in winter in
//!   every function here (stamp, iso, file_stamp, day, hhmm, lstart, parse_iso, lstart_epoch:
//!   `2026-01-15 08:00 -0400` where glibc gives `07:00 -0500`), and a Perl and a native lstart
//!   of one process differ in winter, so alive() reads a live holder as stale. `:EST5EDT` and
//!   `America/New_York` agree. A recorded defect (native/README.md).
//! - right/<zone> (leap-second zones): glibc counts the leap seconds, musl does not, so local
//!   times differ by them (right/UTC at 2026-01-01T00:00Z: musl `00:00`, glibc `23:59`).
//! - A relative TZ (`../zoneinfo/Asia/Tokyo`) or a zone found only through TZDIR: glibc reads
//!   it, musl ignores TZDIR and does not resolve the name, and the native falls back to UTC.
//! - Legacy one-word names (CET, EST, Japan, Singapore, ...), `:`-prefixed names and absolute
//!   paths agree.
//!
//! W-TIME: an IANA TZ on every OS, else the OS zone (platform.json W-TIME). Unix:
//! libc reads TZ. Windows: a TZ value goes through the `tzdb` module below, jiff's bundled
//! copy of the time zone database (W-TIME's pin: the jiff crate with jiff-tzdb built in, no
//! system zone files, no file read at all, no network). `tzdb` reads a value as a zone name: a
//! leading `:` dropped, then a zone of the database (Etc/GMT-3 is UTC+3, the POSIX-inverted
//! sign, as in the database), else a POSIX TZ string jiff reads (`JST-9`, `<+0330>-3:30`, a
//! summer time with its rules). Any other value (unset, empty, a name the database lacks, a
//! path, a Windows zone name such as `Pacific Standard Time`, a summer time with no rules such
//! as `GMT0BST`, which the Microsoft C runtime reads by its own rules) is no zone for `tzdb`,
//! and Windows uses the OS zone through SystemTimeToTzSpecificLocalTime, as with no TZ.
//! Its local time is the instant's offset (`%z` as musl prints it), and mktime's pick in a
//! skipped hour is the later instant (the earlier offset), in a repeated hour the earlier one
//! (jiff's `compatible`; musl's pick in a repeated hour, by the Linux notes above; macOS's
//! pick changes within one repeated hour). Where it differs from the C library Perl uses:
//! - macOS's `%z` for an instant before a zone changed its rules (above): `tzdb` prints the
//!   instant's offset.
//! - mktime in a skipped or repeated hour: macOS picks the earlier or the later instant by the
//!   minute (America/New_York 2026-11-01: 01:30 the earlier, 01:59:59 the later; PST8PDT 01:30
//!   the later), and answers undef (-1) for some skipped hours (Africa/Sao_Tome 2018-01-01
//!   01:30) and for local times before about 1900 in some zones (Africa/Algiers 1891), where
//!   `tzdb` gives an epoch. w_proc_1's `one_of` takes either pick.
//! - after 2037, America/Nuuk (Godthab) and America/Scoresbysund: `tzdb` follows the zone's
//!   POSIX rule (-01:00 in summer), Perl and `date` on macOS print -02:00.
//! - a database name in another case (`asia/tokyo`): jiff finds it; a case-sensitive file
//!   system does not, so libc reads UTC there.
//! - jiff-tzdb's database version, not the OS's (tzdata 2026e in jiff-tzdb 0.1.9, the same as
//!   this Mac's).
//!
//! The four US names that are also database zones (EST5EDT, ...) are the database's (since
//! 2024b links to America/New_York, ...), as glibc reads them.
//!
//! Before year -4000 and after 8300, an instant (or mktime's local time) is moved by whole 400
//! year cycles into jiff's range (about -9999 to 9999), where the calendar, the weekdays and a
//! zone's rules repeat (before its first transition a zone has one offset, after its last its
//! POSIX rule applies), and moved back; a year past a C int is None, as localtime_r's failure.
//! With the `tzdb-host` feature (Cargo.toml) unix uses `tzdb` for every TZ value it reads, and
//! libc for the others (where Windows uses the OS zone), so the Windows zone code runs against
//! Perl's util.pm on the Mac (tools/check native's tzdb-host leg, a host build only); the
//! Windows calls around it run only on Windows.
//!
//! Check: tests/vectors/stamp_spec.jsonl and w_proc_1.jsonl through `__test`, and
//! tests/timefmt.rs (this module and proc::ident against Perl's util.pm and identity.pm on
//! each OS it runs on).
//!
//! `__test` builtins:
//! - `stamp_spec` (vector): `{tz, epoch}` -> `{stamp}` (util::stamp in that zone).
//! - `w_proc_1` (vector): `{filetime, tz}` -> `{epoch, lstart, roundtrip}`. `roundtrip` is what
//!   `proc::ident::lstart_epoch` gives back for `lstart`; when another epoch within 2 hours
//!   formats to the same text (a repeated hour) and lstart_epoch's answer is one of them, it is
//!   `{"one_of": [the epochs, ascending]}`, as the vectors write it.
//! - `timefmt` (this step's own, for tests/timefmt.rs): `{fn, tz?, ...}` with fn `iso`
//!   (`epoch`, `ms`), `stamp`, `file_stamp`, `day`, `hhmm` (`epoch`), `parse_iso` (`s`),
//!   `lstart` (`epoch`), `mktime` (`sec`, `min`, `hour`, `mday`, `mon` 0-11, `year` - 1900),
//!   `now` (no arguments: util::now, so STORE_TEST_NOW in test mode);
//!   answer `{"v": ...}`, null for Perl's undef. Numbers out are integers when whole, else the
//!   shortest text that reads back to the same double (Rust's `{}`), the runner compares them
//!   as numbers.
//!
//! The signatures of `now`, `clock_ms`, `sleep_ms`, `iso` and `parse_iso` are the skeleton's
//! cross-module API; a change is a change for every caller.

use crate::testkit::{Builtin, Ctx, Tv};

/// util::now: the wall clock in epoch seconds; STORE_TEST_NOW (an ISO time, `parse_iso`)
/// fixes it in test mode.
pub fn now() -> f64 {
    if let Some(v) = crate::seams::get("STORE_TEST_NOW")
        && !v.is_empty()
        && let Some(t) = v.to_str().and_then(parse_iso)
    {
        return t;
    }
    wall_secs()
}

fn wall_secs() -> f64 {
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => d.as_secs_f64(),
        Err(e) => -e.duration().as_secs_f64(),
    }
}

/// util::clock_ms: wall-clock milliseconds for budgets (never the test clock).
pub fn clock_ms() -> i64 {
    (wall_secs() * 1000.0) as i64
}

/// util::sleep_ms.
pub fn sleep_ms(ms: u64) {
    std::thread::sleep(std::time::Duration::from_millis(ms));
}

/// util::poll: the first Some `look` gives, or None once `ms` have passed on the monotonic clock: a
/// busy system stretches each sleep, so a count of sleeps would not do. When the time is up it ends
/// without another look; a caller that wants one takes it.
pub fn poll<T>(ms: u64, step_ms: u64, look: impl FnMut() -> Option<T>) -> Option<T> {
    let t0 = std::time::Instant::now();
    poll_on(ms, step_ms, || t0.elapsed(), std::thread::sleep, look)
}

/// `poll` on a clock and a sleep of the caller's.
pub fn poll_on<T>(
    ms: u64,
    step_ms: u64,
    elapsed: impl Fn() -> std::time::Duration,
    sleep: impl Fn(std::time::Duration),
    mut look: impl FnMut() -> Option<T>,
) -> Option<T> {
    while elapsed() < std::time::Duration::from_millis(ms) {
        if let Some(v) = look() {
            return Some(v);
        }
        sleep(std::time::Duration::from_millis(step_ms));
    }
    None
}

/// A broken-down local time (POSIX::localtime's list, with the offset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tm {
    pub year: i64,
    /// 1-12.
    pub mon: u32,
    pub mday: u32,
    pub hour: u32,
    pub min: u32,
    pub sec: u32,
    /// 0 = Sunday.
    pub wday: u32,
    /// Seconds east of UTC at that instant (tm_gmtoff).
    pub gmtoff: i64,
    /// strftime's `%z` for these fields (the module text): the instant's offset with musl,
    /// Perl's text on macOS.
    pub z: String,
}

/// The C locale's day names (`%a`).
pub const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// The C locale's month names (`%b`).
pub const MONS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// POSIX::localtime(epoch). None where the C library has no answer (Perl's empty list), which
/// only very large values reach.
pub fn localtime(epoch: i64) -> Option<Tm> {
    sys::localtime(epoch)
}

/// POSIX::mktime(sec, min, hour, mday, mon, year, 0, 0, -1): mon 0-11, year - 1900, out of
/// range fields normalised by the C library; None for its -1 (Perl's undef, also for the one
/// real time -1). A field that does not fit a C int is None too.
pub fn mktime(sec: i64, min: i64, hour: i64, mday: i64, mon: i64, year: i64) -> Option<i64> {
    sys::mktime(sec, min, hour, mday, mon, year)
}

/// localtime, else the UTC fields with offset 0 (only where localtime has no answer; Perl's
/// strftime would die there).
fn local_or_utc(epoch: i64) -> Tm {
    localtime(epoch).unwrap_or_else(|| utc(epoch))
}

/// The UTC fields of an epoch (no C library).
pub fn utc(epoch: i64) -> Tm {
    let days = epoch.div_euclid(86400);
    let secs = epoch.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    Tm {
        year: y,
        mon: m as u32,
        mday: d as u32,
        hour: (secs / 3600) as u32,
        min: (secs % 3600 / 60) as u32,
        sec: (secs % 60) as u32,
        wday: (days + 4).rem_euclid(7) as u32,
        gmtoff: 0,
        z: "+0000".into(),
    }
}

/// util::_days_from_civil (m 1-12).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The inverse of days_from_civil: (year, month 1-12, day).
pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// util::timegm(sec, min, hour, mday, mon 1-12, full year): no range checks, as util.pm.
pub fn timegm(sec: i64, min: i64, hour: i64, d: i64, m: i64, y: i64) -> i64 {
    days_from_civil(y, m, d) * 86400 + hour * 3600 + min * 60 + sec
}

/// `%z` from an offset: `+hhmm`, the seconds dropped (glibc's and musl's form).
pub fn offset_z(gmtoff: i64) -> String {
    let sign = if gmtoff < 0 { '-' } else { '+' };
    let a = gmtoff.unsigned_abs();
    format!("{sign}{:02}{:02}", a / 3600, a % 3600 / 60)
}

/// util::_offset: `+hh:mm` from `%z`, `Z` when it is not `^([+-])(\d\d)(\d\d)$`.
fn offset_colon(z: &str) -> String {
    let b = z.as_bytes();
    if b.len() == 5 && matches!(b[0], b'+' | b'-') && b[1..].iter().all(u8::is_ascii_digit) {
        format!("{}:{}", &z[..3], &z[3..])
    } else {
        "Z".into()
    }
}

/// Perl's int() of an epoch: towards zero.
fn int_epoch(epoch: f64) -> i64 {
    epoch.trunc() as i64
}

/// strftime's `%Y` (the module text).
fn year(t: &Tm) -> String {
    if cfg!(target_os = "linux") {
        t.year.to_string()
    } else {
        format!("{:04}", t.year)
    }
}

fn ymd_hms(t: &Tm, date_sep: char, mid: char, time_sep: char) -> String {
    format!(
        "{}{date_sep}{:02}{date_sep}{:02}{mid}{:02}{time_sep}{:02}{time_sep}{:02}",
        year(t),
        t.mon,
        t.mday,
        t.hour,
        t.min,
        t.sec
    )
}

/// util::iso: ISO 8601 local time with the offset (`Z` when strftime gives none), with `.mmm`
/// when `ms` (Perl's `int(frac * 1000 + 0.0005)`, so 1000 and negative values print as Perl
/// prints them).
pub fn iso(epoch: f64, ms: bool) -> String {
    let s = int_epoch(epoch);
    let t = local_or_utc(s);
    let mut out = ymd_hms(&t, '-', 'T', ':');
    if ms {
        let frac = ((epoch - s as f64) * 1000.0 + 0.0005).trunc() as i64;
        out.push_str(&format!(".{frac:03}"));
    }
    out.push_str(&offset_colon(&t.z));
    out
}

/// util::file_stamp: `2026-10-21_14-05-12`.
pub fn file_stamp(epoch: f64) -> String {
    ymd_hms(&local_or_utc(int_epoch(epoch)), '-', '_', '-')
}

/// util::stamp: `2026-10-21 14:05 +0300`: local date, time and that instant's offset
/// (macOS: the offset its strftime prints, as Perl; the module text).
pub fn stamp(epoch: f64) -> String {
    let t = local_or_utc(int_epoch(epoch));
    format!(
        "{}-{:02}-{:02} {:02}:{:02} {}",
        year(&t),
        t.mon,
        t.mday,
        t.hour,
        t.min,
        t.z
    )
}

/// util::day: `2026-10-21`.
pub fn day(epoch: f64) -> String {
    let t = local_or_utc(int_epoch(epoch));
    format!("{}-{:02}-{:02}", year(&t), t.mon, t.mday)
}

/// util::hhmm: `14:05`.
pub fn hhmm(epoch: f64) -> String {
    let t = local_or_utc(int_epoch(epoch));
    format!("{:02}:{:02}", t.hour, t.min)
}

/// The `ps -o lstart=` form identity.pm stores, C names: `%a %b %e %H:%M:%S %Y` with the
/// double space of a one-digit `%e` collapsed (`Sun Mar 8 12:00:00 2026`). None where
/// localtime has none.
pub fn lstart(epoch: i64) -> Option<String> {
    let t = localtime(epoch)?;
    Some(lstart_text(
        &t,
        DAYS[t.wday as usize % 7],
        MONS[(t.mon as usize + 11) % 12],
    ))
}

/// lstart's text with the given day and month names.
pub fn lstart_text(t: &Tm, day: &str, mon: &str) -> String {
    format!(
        "{day} {mon} {} {:02}:{:02}:{:02} {}",
        t.mday, t.hour, t.min, t.sec, t.year
    )
}

/// W-PROC-1: a Windows FILETIME (100 ns units since 1601-01-01 UTC) to epoch seconds, the
/// sub-second part dropped (truncated, as `ps` and /proc have whole seconds).
pub fn filetime_to_epoch(ft: u64) -> i64 {
    (ft / 10_000_000) as i64 - 11_644_473_600
}

/// util::parse_iso: `2026-10-21T14:05:12+03:00`, `...12.345Z`, `...12` (local) to epoch
/// seconds. util.pm's pattern, `$` included (a trailing newline matches); its digits are ASCII
/// here, as Perl's `\d` has them in a byte string ([`parse_iso_by`] for the others). A local time
/// goes through mktime (isdst -1): in a skipped or repeated hour the C library picks, as for Perl.
pub fn parse_iso(s: &str) -> Option<f64> {
    parse_iso_by(s, &|c| c.is_ascii_digit())
}

/// `parse_iso` with the digits `digit` takes. Perl's `\d` takes every script's in a character
/// string, and a field's number is then that of the ASCII digits it starts with, 0 with none.
pub fn parse_iso_by(s: &str, digit: &dyn Fn(char) -> bool) -> Option<f64> {
    let s = s.strip_suffix('\n').unwrap_or(s);
    let b: Vec<char> = s.chars().collect();
    let number = |part: &[char]| -> Option<i64> {
        let ascii = part.iter().map_while(|c| c.to_digit(10));
        let n = ascii.fold(0, |n, d| n * 10 + i64::from(d));
        part.iter().all(|&c| digit(c)).then_some(n)
    };
    let digits = |from: usize, n: usize| number(b.get(from..from + n)?);
    if b.len() < 19
        || b[4] != '-'
        || b[7] != '-'
        || !matches!(b[10], 'T' | ' ')
        || b[13] != ':'
        || b[16] != ':'
    {
        return None;
    }
    let (y, mo, d) = (digits(0, 4)?, digits(5, 2)?, digits(8, 2)?);
    let (h, mi, se) = (digits(11, 2)?, digits(14, 2)?, digits(17, 2)?);
    let mut i = 19;
    let mut frac = 0.0;
    if b.get(i) == Some(&'.') {
        let own: Vec<char> = b[i + 1..]
            .iter()
            .copied()
            .take_while(|&c| digit(c))
            .collect();
        if own.is_empty() {
            return None;
        }
        i += 1 + own.len();
        let ascii: String = own.iter().take_while(|c| c.is_ascii_digit()).collect();
        frac = format!("0.{ascii}").parse::<f64>().ok()?;
    }
    let rest = &b[i..];
    let off = match rest {
        [] => None,
        ['Z'] => Some(0),
        [sign @ ('+' | '-'), r @ ..] => {
            let (hh, mm) = match r.len() {
                4 => (&r[0..2], &r[2..4]),
                5 if r[2] == ':' => (&r[0..2], &r[3..5]),
                _ => return None,
            };
            let o = number(hh)? * 3600 + number(mm)? * 60;
            Some(if *sign == '+' { o } else { -o })
        }
        _ => return None,
    };
    match off {
        None => mktime(se, mi, h, d, mo - 1, y - 1900).map(|l| l as f64 + frac),
        Some(o) => Some((timegm(se, mi, h, d, mo, y) - o) as f64 + frac),
    }
}

/// Runs `f` with TZ set to `tz` (None: the process's own TZ). Only for the `__test` builtins,
/// whose vector lines name a zone each: setting the environment is not safe while another
/// thread reads it, so the helper proper never calls this, and the unit tests leave TZ alone
/// (tests/timefmt.rs runs zones through the binary). TZ is set, and tzset run, only when the
/// zone changes from one line to the next (a zone file is read per tzset; 63,000 lines in
/// one zone each took 80 s on a loaded Mac). Not reentrant: `f` must not call it.
pub fn with_tz<R>(tz: Option<&str>, f: impl FnOnce() -> R) -> R {
    use std::ffi::OsString;
    /// The process's own TZ once a line changed it, and the zone a line set last.
    struct State {
        own: Option<Option<OsString>>,
        set: Option<String>,
    }
    static STATE: std::sync::Mutex<State> = std::sync::Mutex::new(State {
        own: None,
        set: None,
    });
    let mut st = STATE.lock().unwrap_or_else(|e| e.into_inner());
    match tz {
        None => {
            if st.set.take().is_some() {
                set_tz(st.own.clone().flatten());
            }
        }
        Some(tz) if st.set.as_deref() != Some(tz) => {
            if st.own.is_none() {
                st.own = Some(crate::seams::env("TZ"));
            }
            set_tz(Some(tz.into()));
            st.set = Some(tz.to_string());
        }
        Some(_) => {}
    }
    f()
}

fn set_tz(v: Option<std::ffi::OsString>) {
    // SAFETY: test-mode `__test` lines only (above): the builtin runs on the one thread that
    // reads lines, the signal thread reads no environment, and LOCK keeps two callers apart.
    unsafe {
        match v {
            Some(v) => std::env::set_var("TZ", v),
            None => std::env::remove_var("TZ"),
        }
    }
    sys::tzset_now();
}

#[cfg(unix)]
mod sys {
    use super::Tm;

    // The libc crate declares no tzset for these targets; POSIX does (time.h).
    unsafe extern "C" {
        fn tzset();
    }

    pub fn tzset_now() {
        // SAFETY: tzset takes no arguments; it reads TZ and the zone files.
        unsafe { tzset() }
        #[cfg(feature = "tzdb-host")]
        super::tzdb::tzset_now();
    }

    fn once_tzset() {
        static DONE: std::sync::Once = std::sync::Once::new();
        DONE.call_once(tzset_now);
    }

    pub fn localtime(epoch: i64) -> Option<Tm> {
        once_tzset();
        #[cfg(feature = "tzdb-host")]
        if let Some(z) = super::tzdb::zone() {
            return super::tzdb::localtime(&z, epoch);
        }
        // time_t is 64 bits on every target this builds for (localtime_r takes it as i64)
        let t = epoch;
        // SAFETY: tm is plain data; localtime_r writes it and returns null on failure.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        let r = unsafe { libc::localtime_r(&t, &mut tm) };
        if r.is_null() {
            return None;
        }
        let mut buf = [0u8; 32];
        // SAFETY: buf's length is passed; strftime writes at most that, NUL included.
        let n = unsafe { libc::strftime(buf.as_mut_ptr().cast(), buf.len(), c"%z".as_ptr(), &tm) };
        Some(Tm {
            year: i64::from(tm.tm_year) + 1900,
            mon: (tm.tm_mon + 1) as u32,
            mday: tm.tm_mday as u32,
            hour: tm.tm_hour as u32,
            min: tm.tm_min as u32,
            sec: tm.tm_sec as u32,
            wday: tm.tm_wday as u32,
            gmtoff: tm.tm_gmtoff as i64,
            z: String::from_utf8_lossy(&buf[..n]).into_owned(),
        })
    }

    pub fn mktime(sec: i64, min: i64, hour: i64, mday: i64, mon: i64, year: i64) -> Option<i64> {
        once_tzset();
        let c = |v: i64| -> Option<libc::c_int> { v.try_into().ok() };
        #[cfg(feature = "tzdb-host")]
        if let Some(z) = super::tzdb::zone() {
            return super::tzdb::mktime(
                &z,
                [c(sec)?, c(min)?, c(hour)?, c(mday)?, c(mon)?, c(year)?],
            );
        }
        // SAFETY: tm is plain data; mktime reads and normalises it.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        tm.tm_sec = c(sec)?;
        tm.tm_min = c(min)?;
        tm.tm_hour = c(hour)?;
        tm.tm_mday = c(mday)?;
        tm.tm_mon = c(mon)?;
        tm.tm_year = c(year)?;
        tm.tm_isdst = -1;
        let t = unsafe { libc::mktime(&mut tm) };
        if t == -1 { None } else { Some(t as i64) }
    }
}

/// W-TIME's zone code (module text): a TZ value read through jiff's bundled database. Windows
/// always; unix only in a `tzdb-host` check build. A TZ value it cannot read (unset and empty
/// included) is None here, and the caller uses its own zone: the OS zone on Windows, libc on
/// unix.
#[cfg(any(windows, feature = "tzdb-host"))]
mod tzdb {
    use super::Tm;
    use jiff::Timestamp;
    use jiff::civil::DateTime;
    use jiff::tz::TimeZone;

    /// The zone TZ named at the last tzset (None: no zone `named` reads), None before the first.
    static ZONE: std::sync::Mutex<Option<Option<TimeZone>>> = std::sync::Mutex::new(None);

    /// 400 Gregorian years in seconds: the calendar, the weekdays and the rules repeat.
    const CYCLE: i64 = 146_097 * 86_400;
    /// Instants and local times moved into ±this by whole cycles (year -4368 to 8307), well
    /// inside jiff's range (year -9999 to 9999) with any zone offset.
    const SPAN: i64 = 200_000_000_000;

    /// TZ read again (tzset).
    pub fn tzset_now() {
        let z = read();
        *ZONE.lock().unwrap_or_else(|e| e.into_inner()) = Some(z);
    }

    /// The zone of the last tzset, read once when none ran yet.
    pub fn zone() -> Option<TimeZone> {
        let mut g = ZONE.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(read).clone()
    }

    fn read() -> Option<TimeZone> {
        named(&crate::seams::env("TZ")?.to_string_lossy())
    }

    /// A TZ value as a zone name (module text): `:` dropped, a database zone, else a POSIX TZ
    /// string jiff reads. None for any other value (empty included): the caller's own zone
    /// then, the OS zone on Windows, libc in a `tzdb-host` unix build. No file is read.
    pub fn named(v: &str) -> Option<TimeZone> {
        let name = v.strip_prefix(':').unwrap_or(v);
        if name.is_empty() {
            return None;
        }
        TimeZone::get(name)
            .ok()
            .or_else(|| TimeZone::posix(name).ok())
    }

    /// `x` moved by whole cycles into ±SPAN: (the moved value, the cycles taken off). A later
    /// `x` lands in the span's last cycle (year 7908 on, after every zone's last transition),
    /// an earlier one in its first (before every zone's first), never in between, where the
    /// rules do not repeat.
    fn into_span(x: i64) -> (i64, i64) {
        let k = if x > SPAN {
            (x - SPAN - 1).div_euclid(CYCLE) + 1
        } else if x < -SPAN {
            -((-SPAN - x - 1).div_euclid(CYCLE) + 1)
        } else {
            0
        };
        (x - k * CYCLE, k)
    }

    /// POSIX::localtime in zone `z`: the local fields, the instant's offset (`%z` as musl).
    pub fn localtime(z: &TimeZone, epoch: i64) -> Option<Tm> {
        let (e, k) = into_span(epoch);
        let off = i64::from(z.to_offset(Timestamp::from_second(e).ok()?).seconds());
        let mut t = super::utc(e + off);
        t.year = t.year.checked_add(k.checked_mul(400)?)?;
        // localtime_r fails where tm_year (year - 1900) leaves a C int
        i32::try_from(t.year - 1900).ok()?;
        t.gmtoff = off;
        t.z = super::offset_z(off);
        Some(t)
    }

    /// POSIX::mktime(sec, min, hour, mday, mon 0-11, year - 1900) with isdst -1 in zone `z`:
    /// out of range fields normalised (into one local second count, as the C libraries do),
    /// a skipped or repeated hour by jiff's `compatible`; None for -1 (Perl's undef).
    pub fn mktime(z: &TimeZone, f: [i32; 6]) -> Option<i64> {
        let [sec, min, hour, mday, mon, year] = f.map(i64::from);
        let y = year + 1900 + mon.div_euclid(12);
        let m = mon.rem_euclid(12) + 1;
        let naive = super::days_from_civil(y, m, 1)
            .checked_add(mday - 1)?
            .checked_mul(86_400)?
            .checked_add(hour * 3600 + min * 60 + sec)?;
        let (n, k) = into_span(naive);
        let t = super::utc(n);
        let dt = DateTime::new(
            i16::try_from(t.year).ok()?,
            t.mon as i8,
            t.mday as i8,
            t.hour as i8,
            t.min as i8,
            t.sec as i8,
            0,
        )
        .ok()?;
        let ts = z.to_ambiguous_timestamp(dt).compatible().ok()?;
        let e = ts.as_second().checked_add(k.checked_mul(CYCLE)?)?;
        if e == -1 { None } else { Some(e) }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn names_as_the_c_libraries_read_them() {
            let at = |v: &str, e: i64| {
                named(v).map(|z| localtime(&z, e).map(|t| (t.hour, t.z)).unwrap())
            };
            let e = 1_792_580_712; // 2026-10-21T11:05:12Z
            assert_eq!(at("Etc/GMT-3", e), Some((14, "+0300".into())));
            assert_eq!(at(":Etc/GMT-3", e), Some((14, "+0300".into())));
            assert_eq!(at("Asia/Kolkata", e), Some((16, "+0530".into())));
            assert_eq!(at("<+0330>-3:30", e), Some((14, "+0330".into())));
            assert_eq!(at("JST-9", e), Some((20, "+0900".into())));
            assert_eq!(at("EST5EDT", e), Some((7, "-0400".into())));
            assert_eq!(at("UTC", e), Some((11, "+0000".into())));
            // a database name in another case (a case-sensitive file system: UTC there)
            assert_eq!(at("asia/tokyo", e), Some((20, "+0900".into())));
            // no zone for `tzdb` (the OS zone on Windows, libc on unix): a name the database
            // lacks, a path (no file is read), a Windows zone name, a summer time with no rules
            // (the C libraries apply their own), empty
            for v in [
                "Nowhere/Invalid",
                "Not/AZone",
                "/no/such/zone",
                "/usr/share/zoneinfo/Asia/Tokyo",
                "C:/Windows/nope",
                "\\\\host\\share\\zone",
                "Pacific Standard Time",
                "AAA3BBB",
                "GMT0BST",
                "GST-1GDT",
                "",
                ":",
            ] {
                assert_eq!(at(v, e), None, "{v:?}");
            }
        }

        #[test]
        fn far_instants_move_by_whole_cycles() {
            let utc = TimeZone::UTC;
            for e in [
                253_402_300_799i64, // 9999-12-31T23:59:59Z
                -5_000_000_000_000,
                67_767_976_233_316_800,
                i64::MIN / 2,
            ] {
                let a = localtime(&utc, e);
                let b = Some(super::super::utc(e)).filter(|t| i32::try_from(t.year - 1900).is_ok());
                assert_eq!(a, b, "{e}");
            }
            let ny = named("America/New_York").unwrap();
            // 9999-12-31 in Sao Paulo: -03 (no summer time since 2019), not 1999's -02
            let t = localtime(&named("America/Sao_Paulo").unwrap(), 253_402_300_799).unwrap();
            assert_eq!((t.year, t.hour, t.z.as_str()), (9999, 20, "-0300"));
            for x in [
                SPAN + 1,
                SPAN + CYCLE,
                i64::MAX,
                -SPAN - 1,
                -SPAN - CYCLE,
                i64::MIN,
            ] {
                let (m, k) = into_span(x);
                assert!(k != 0 && (-SPAN..=SPAN).contains(&m), "{x}");
                assert!(!(-SPAN + CYCLE..=SPAN - CYCLE).contains(&m), "{x}");
            }
            // 9999-12-31 in New York: EST, its POSIX rule's winter
            let t = localtime(&ny, 253_402_300_799).unwrap();
            assert_eq!(
                (t.year, t.mon, t.mday, t.hour, t.z.as_str()),
                (9999, 12, 31, 18, "-0500")
            );
            // 1811: local mean time, -4:56:02
            let t = localtime(&ny, -5_000_000_000).unwrap();
            assert_eq!((t.gmtoff, t.z.as_str()), (-17_762, "-0456"));
            assert_eq!(
                mktime(&ny, [59, 59, 18, 31, 11, 8099]),
                Some(253_402_300_799)
            );
            assert_eq!(
                mktime(&utc, [59, 59, 23, 31, 11, 8099]),
                Some(253_402_300_799)
            );
            assert_eq!(mktime(&utc, [59, 59, 23, 31, 11, 69]), None); // -1: Perl's undef
        }

        #[test]
        fn mktime_picks_in_skipped_and_repeated_hours() {
            let ny = named("America/New_York").unwrap();
            // 2026-03-08 02:30 does not exist: EST's reading, 03:30 EDT
            assert_eq!(mktime(&ny, [0, 30, 2, 8, 2, 126]), Some(1_772_955_000));
            // 2026-11-01 01:30 twice: the first, EDT
            assert_eq!(mktime(&ny, [0, 30, 1, 1, 10, 126]), Some(1_793_511_000));
            // out of range fields: hour 25 of Oct 20 is Oct 21 01:00
            assert_eq!(
                mktime(&ny, [0, 0, 25, 20, 9, 126]),
                mktime(&ny, [0, 0, 1, 21, 9, 126])
            );
        }
    }
}

#[cfg(windows)]
mod sys {
    use super::Tm;
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
        TzSpecificLocalTimeToSystemTime,
    };

    pub fn tzset_now() {
        super::tzdb::tzset_now();
    }

    fn ft_of(epoch: i64) -> Option<FILETIME> {
        let ticks = u64::try_from(epoch.checked_add(11_644_473_600)?)
            .ok()?
            .checked_mul(10_000_000)?;
        Some(FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        })
    }

    fn zeroed() -> SYSTEMTIME {
        SYSTEMTIME {
            wYear: 0,
            wMonth: 0,
            wDayOfWeek: 0,
            wDay: 0,
            wHour: 0,
            wMinute: 0,
            wSecond: 0,
            wMilliseconds: 0,
        }
    }

    /// A TZ value `tzdb` reads: the bundled database; any other (unset, empty, unreadable):
    /// the OS zone (W-TIME's "otherwise").
    pub fn localtime(epoch: i64) -> Option<Tm> {
        if let Some(z) = super::tzdb::zone() {
            return super::tzdb::localtime(&z, epoch);
        }
        let ft = ft_of(epoch)?;
        let (mut u, mut l) = (zeroed(), zeroed());
        // SAFETY: plain structs in and out; a null zone is the current one.
        unsafe {
            if FileTimeToSystemTime(&ft, &mut u) == 0 {
                return None;
            }
            if SystemTimeToTzSpecificLocalTime(std::ptr::null(), &u, &mut l) == 0 {
                return None;
            }
        }
        let lsec = super::timegm(
            i64::from(l.wSecond),
            i64::from(l.wMinute),
            i64::from(l.wHour),
            i64::from(l.wDay),
            i64::from(l.wMonth),
            i64::from(l.wYear),
        );
        Some(Tm {
            year: i64::from(l.wYear),
            mon: u32::from(l.wMonth),
            mday: u32::from(l.wDay),
            hour: u32::from(l.wHour),
            min: u32::from(l.wMinute),
            sec: u32::from(l.wSecond),
            wday: u32::from(l.wDayOfWeek),
            gmtoff: lsec - epoch,
            z: super::offset_z(lsec - epoch),
        })
    }

    /// A TZ value: the bundled database (`tzdb`, each field a C int as the CRT's mktime takes).
    /// The system zone: mktime's normalisation by hand (fields to a naive local second count),
    /// then the zone's local-to-UTC rule. In a skipped or repeated hour Windows picks, as the
    /// CRT would. The year is bounded to SYSTEMTIME's (1601-30827) before any arithmetic on it.
    pub fn mktime(sec: i64, min: i64, hour: i64, mday: i64, mon: i64, year: i64) -> Option<i64> {
        if let Some(z) = super::tzdb::zone() {
            let c = |v: i64| -> Option<i32> { v.try_into().ok() };
            return super::tzdb::mktime(
                &z,
                [c(sec)?, c(min)?, c(hour)?, c(mday)?, c(mon)?, c(year)?],
            );
        }
        let y = year.checked_add(1900)?.checked_add(mon.div_euclid(12))?;
        if !(1601..=30827).contains(&y) {
            return None;
        }
        let m = mon.rem_euclid(12) + 1;
        let naive = super::days_from_civil(y, m, 1)
            .checked_add(mday.checked_sub(1)?)?
            .checked_mul(86400)?
            .checked_add(hour.checked_mul(3600)?)?
            .checked_add(min.checked_mul(60)?)?
            .checked_add(sec)?;
        let t = super::utc(naive);
        let l = SYSTEMTIME {
            wYear: u16::try_from(t.year).ok()?,
            wMonth: t.mon as u16,
            wDayOfWeek: t.wday as u16,
            wDay: t.mday as u16,
            wHour: t.hour as u16,
            wMinute: t.min as u16,
            wSecond: t.sec as u16,
            wMilliseconds: 0,
        };
        let mut u = zeroed();
        let mut ft = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        // SAFETY: plain structs in and out; a null zone is the current one.
        unsafe {
            if TzSpecificLocalTimeToSystemTime(std::ptr::null(), &l, &mut u) == 0 {
                return None;
            }
            if SystemTimeToFileTime(&u, &mut ft) == 0 {
                return None;
            }
        }
        let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
        let e = super::filetime_to_epoch(ticks);
        if e == -1 { None } else { Some(e) }
    }
}

// ---------------------------------------------------------------- __test builtins

/// This module's `__test` builtins (testcmd.rs).
pub fn test_builtins() -> &'static [Builtin] {
    &[
        Builtin {
            name: "stamp_spec",
            run: stamp_spec,
        },
        Builtin {
            name: "w_proc_1",
            run: w_proc_1,
        },
        Builtin {
            name: "timefmt",
            run: timefmt_fn,
        },
    ]
}

fn obj(pairs: Vec<(&str, Tv)>) -> Tv {
    Tv::Obj(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
}

fn str_in<'a>(input: &'a Tv, key: &str) -> Result<&'a str, String> {
    input
        .get(key)
        .and_then(Tv::as_str)
        .ok_or_else(|| format!("in.{key}: not a string"))
}

fn f64_in(input: &Tv, key: &str) -> Result<f64, String> {
    input
        .get(key)
        .and_then(Tv::as_f64)
        .ok_or_else(|| format!("in.{key}: not a number"))
}

fn i64_in(input: &Tv, key: &str) -> Result<i64, String> {
    input
        .get(key)
        .and_then(Tv::as_i64)
        .ok_or_else(|| format!("in.{key}: not an integer"))
}

fn tz_in(input: &Tv) -> Result<Option<&str>, String> {
    match input.get("tz") {
        None | Some(Tv::Null) => Ok(None),
        Some(Tv::Str(s)) => Ok(Some(s)),
        Some(_) => Err("in.tz: not a string".into()),
    }
}

/// A number as Perl would print it back: an integer when whole.
pub fn num_out(v: f64) -> Tv {
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        Tv::num(v as i64)
    } else {
        Tv::num(v)
    }
}

fn opt_str(v: Option<String>) -> Tv {
    v.map(Tv::Str).unwrap_or(Tv::Null)
}

fn stamp_spec(_: &Ctx, input: &Tv) -> Result<Tv, String> {
    let epoch = f64_in(input, "epoch")?;
    let tz = tz_in(input)?;
    Ok(obj(vec![("stamp", Tv::Str(with_tz(tz, || stamp(epoch))))]))
}

/// W-PROC-1's round trip: lstart_epoch's answer, or `{"one_of"}` in a repeated hour.
fn roundtrip(text: &str) -> Tv {
    let Some(e) = crate::proc::ident::lstart_epoch(text) else {
        return Tv::Null;
    };
    if lstart(e).as_deref() != Some(text) {
        return Tv::num(e);
    }
    let mut all: Vec<i64> = [-7200, -3600, -1800, 0, 1800, 3600, 7200]
        .iter()
        .map(|d| e + d)
        .filter(|&c| c == e || lstart(c).as_deref() == Some(text))
        .collect();
    all.sort_unstable();
    if all.len() == 1 {
        Tv::num(e)
    } else {
        obj(vec![(
            "one_of",
            Tv::Arr(all.into_iter().map(Tv::num).collect()),
        )])
    }
}

fn w_proc_1(_: &Ctx, input: &Tv) -> Result<Tv, String> {
    let ft: u64 = str_in(input, "filetime")?
        .parse()
        .map_err(|e| format!("in.filetime: {e}"))?;
    let tz = tz_in(input)?;
    let epoch = filetime_to_epoch(ft);
    with_tz(tz, || {
        let text = lstart(epoch).ok_or("no local time for that epoch")?;
        let rt = roundtrip(&text);
        Ok(obj(vec![
            ("epoch", Tv::num(epoch)),
            ("lstart", Tv::Str(text)),
            ("roundtrip", rt),
        ]))
    })
}

fn timefmt_fn(_: &Ctx, input: &Tv) -> Result<Tv, String> {
    let f = str_in(input, "fn")?;
    let tz = tz_in(input)?;
    let v = with_tz(tz, || -> Result<Tv, String> {
        Ok(match f {
            "iso" => {
                let ms = matches!(input.get("ms"), Some(Tv::Bool(true)));
                Tv::Str(iso(f64_in(input, "epoch")?, ms))
            }
            "stamp" => Tv::Str(stamp(f64_in(input, "epoch")?)),
            "file_stamp" => Tv::Str(file_stamp(f64_in(input, "epoch")?)),
            "day" => Tv::Str(day(f64_in(input, "epoch")?)),
            "hhmm" => Tv::Str(hhmm(f64_in(input, "epoch")?)),
            "lstart" => opt_str(lstart(i64_in(input, "epoch")?)),
            "now" => num_out(now()),
            "parse_iso" => parse_iso(str_in(input, "s")?)
                .map(num_out)
                .unwrap_or(Tv::Null),
            "mktime" => {
                let g = |k| i64_in(input, k);
                mktime(
                    g("sec")?,
                    g("min")?,
                    g("hour")?,
                    g("mday")?,
                    g("mon")?,
                    g("year")?,
                )
                .map(Tv::num)
                .unwrap_or(Tv::Null)
            }
            other => return Err(format!("timefmt: unknown fn {other}")),
        })
    })?;
    Ok(obj(vec![("v", v)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_moves() {
        let a = super::clock_ms();
        super::sleep_ms(5);
        assert!(super::clock_ms() >= a + 4);
        // poll ends by the clock, whatever a sleep took, without a last look
        for (step, looks) in [(20, 15), (100, 3), (700, 1)] {
            let (t, n) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
            let r: Option<()> = super::poll_on(
                300,
                20,
                || std::time::Duration::from_millis(t.get()),
                |_| t.set(t.get() + step),
                || {
                    n.set(n.get() + 1);
                    None
                },
            );
            assert_eq!((r, n.get()), (None, looks), "{step}");
        }
        assert_eq!(super::poll(60_000, 1, || Some(7)), Some(7));
        assert_eq!(super::poll(0, 1, || Some(7)), None);
        assert!(a > 1_700_000_000_000);
    }

    #[test]
    fn civil_round_trips() {
        for z in [-719468, -1, 0, 1, 365, 20_000, 2_932_896, 10_000_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z, "{z}");
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19782), (2024, 2, 29));
    }

    #[test]
    fn timegm_is_util_pms() {
        assert_eq!(timegm(12, 5, 14, 21, 10, 2026), 1_792_591_512);
        assert_eq!(timegm(0, 0, 0, 1, 1, 1970), 0);
        assert_eq!(timegm(8, 14, 3, 19, 1, 2038), 2_147_483_648);
        // no range checks: month 13 is January of the next year
        assert_eq!(timegm(0, 0, 0, 1, 13, 2025), timegm(0, 0, 0, 1, 1, 2026));
    }

    #[test]
    fn utc_fields() {
        let t = utc(1_772_951_400);
        assert_eq!(
            (t.year, t.mon, t.mday, t.hour, t.min, t.wday),
            (2026, 3, 8, 6, 30, 0)
        );
        let t = utc(-1);
        assert_eq!(
            (t.year, t.mon, t.mday, t.sec, t.wday),
            (1969, 12, 31, 59, 3)
        );
    }

    #[test]
    fn offsets_drop_seconds_towards_zero() {
        assert_eq!(offset_z(0), "+0000");
        assert_eq!(offset_z(19800), "+0530");
        assert_eq!(offset_z(-12600), "-0330");
        assert_eq!(offset_z(-17762), "-0456"); // New York LMT, -4:56:02
        assert_eq!(offset_colon("+0545"), "+05:45");
        assert_eq!(offset_colon("-0330"), "-03:30");
        assert_eq!(offset_colon(""), "Z");
        assert_eq!(offset_colon("+05450"), "Z");
    }

    #[test]
    fn parse_iso_with_offsets() {
        // TZ-free cases only: a local time depends on the process's zone (tests/timefmt.rs).
        assert_eq!(
            parse_iso("2026-10-21T14:05:12+03:00"),
            Some(1_792_580_712.0)
        );
        assert_eq!(parse_iso("2026-10-21T14:05:12+0300"), Some(1_792_580_712.0));
        assert_eq!(parse_iso("2026-10-21 11:05:12Z"), Some(1_792_580_712.0));
        assert_eq!(
            parse_iso("2026-10-21T11:05:12.345Z"),
            Some(1_792_580_712.345)
        );
        assert_eq!(parse_iso("2026-10-21T11:05:12Z\n"), Some(1_792_580_712.0));
        assert_eq!(
            parse_iso("2026-10-21T08:05:12-03:00"),
            Some(1_792_580_712.0)
        );
        for bad in [
            "",
            "2026-10-21",
            "2026-10-21T11:05:12Zx",
            "2026-10-21T11:05:12.Z",
            "2026-10-21T11:05:12+3:00",
            "2026-10-21T11:05:12+03:0",
            "2026-10-21T11:05:12+03x00",
            "2026-10-21T11:05:12+0300 ",
            "2026-10-21T11:05:12+03:00:00",
            "2026-10-21t11:05:12Z",
            "2026-10-21T11:05:12Z\n\n",
            " 2026-10-21T11:05:12Z",
            "２026-10-21T11:05:12Z",
        ] {
            assert_eq!(parse_iso(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn another_scripts_digits_end_a_fields_number() {
        let any = |s: &str| parse_iso_by(s, &|c| c.is_numeric());
        let t = 1_767_225_600.0; // 2026-01-01T00:00:00Z
        for (s, want) in [
            ("2026-01-01T00:00:0\u{661}Z", Some(t)),
            ("2026-01-01T00:00:1\u{661}Z", Some(t + 1.0)),
            ("2026-01-01T00:00:\u{661}5Z", Some(t)),
            ("2026-01-01T00:00:00.5\u{661}Z", Some(t + 0.5)),
            ("2026-01-01T00:00:00.\u{661}Z", Some(t)),
            ("2026-01-01T00:00:00+0\u{663}:30", Some(t - 1800.0)),
            ("2026-01-01T00:00:0xZ", None),
        ] {
            assert_eq!(any(s), want, "{s}");
            assert_eq!(parse_iso(s), None, "{s}");
        }
    }

    #[test]
    fn a_year_below_1000_is_the_c_librarys() {
        let t = utc(-30_627_460_800); // 999-06-15T12:00:00Z
        assert_eq!((t.year, t.mon, t.mday), (999, 6, 15));
        let y = if cfg!(target_os = "linux") {
            "999"
        } else {
            "0999"
        };
        assert_eq!(ymd_hms(&t, '-', 'T', ':'), format!("{y}-06-15T12:00:00"));
        // these two are in the machine's own zone, where it can be the day before or after
        let t = local_or_utc(-30_627_460_800);
        let local = format!("{y}-06-{}", t.mday);
        assert!((14..=16).contains(&t.mday), "{local}");
        assert_eq!(day(-30_627_460_800.0), local);
        assert!(stamp(-30_627_460_800.0).starts_with(&format!("{local} ")));
    }

    #[test]
    fn filetime_truncates() {
        assert_eq!(filetime_to_epoch(116_444_736_000_000_000), 0);
        assert_eq!(filetime_to_epoch(134_370_795_129_999_999), 1_792_605_912);
        assert_eq!(filetime_to_epoch(0), -11_644_473_600);
    }

    #[test]
    fn lstart_text_shape() {
        let t = utc(1_772_951_400);
        assert_eq!(lstart_text(&t, "Sun", "Mar"), "Sun Mar 8 06:30:00 2026");
    }

    #[test]
    fn numbers_out() {
        assert_eq!(num_out(5.0), Tv::Num("5".into()));
        assert_eq!(num_out(1.5), Tv::Num("1.5".into()));
        assert_eq!(num_out(-0.25), Tv::Num("-0.25".into()));
    }
}
