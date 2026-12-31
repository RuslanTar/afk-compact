//! `save-copy --sid S --nonce N|- --from FILE|- --writer mod|postcompact --scope main|sub|unknown
//! [--form native|handoff] [--agent ID] [--tokens B,A] [--cwd DIR] [--transcript PATH]`
//! (plugin/helper/cmd/save-copy.pl, whose header has the answers): a summary saved as a copy, or as a
//! pointer when it is not provably in the plugin's own form.

use crate::args::{self, Stop};
use crate::corelib::copies_save::{self, Held, POSTCOMPACT, Save};
use crate::corelib::detect::{self, Facts, Grammar};
use crate::corelib::rc::RunCtx;
use crate::corelib::{dispatch, nonce, postcompact, util};
use crate::jsonc::{self, PStr, Val};
use crate::plat::fs;
use std::ffi::OsString;

pub const RUN: Option<crate::Run> = Some(run);

fn run(argv: &[OsString]) -> i32 {
    args::main(|| save_copy(&args::bytes_of(argv)))
}

/// `--tokens B,A`: digits, either part empty.
fn tokens(v: &[u8]) -> Option<(Val, Val)> {
    let v = std::str::from_utf8(v).ok()?;
    let (before, after) = v.split_once(',')?;
    let count = |d: &str| {
        let digits = d.bytes().all(|c| c.is_ascii_digit());
        digits.then(|| match d {
            "" => Val::Null,
            d => Val::Num(jsonc::perl_num_from_literal(d)),
        })
    };
    Some((count(before)?, count(after)?))
}

/// `--from -`: the text (or its stub) that the PostCompact hook left for this nonce's after-step.
fn left_by_the_hook(rc: &RunCtx, nonce: Option<&str>) -> Option<Vec<u8>> {
    let nonce = nonce?;
    let sd = rc.sid_dir()?;
    let file = |end: &str| util::join(&[&sd, b"/pending/", &nonce.as_bytes()[..6], end.as_bytes()]);
    let meta = jsonc::decode(&fs::read_file(&file(".post.json"), None)?).ok()?;
    let own = meta.get("nonce").and_then(util::scalar);
    let own = util::truthy(meta.get("native")) && own.is_some_and(|n| util::is(&n, nonce));
    Some(file(".post.md")).filter(|f| own && fs::path(f).is_file())
}

fn save_copy(argv: &[Vec<u8>]) -> Result<i32, Stop> {
    let opt = super::parse("save-copy", None, argv)?;
    let mut rc = args::init_sid("save-copy", &opt, None)?;
    args::need(&opt, &["nonce", "from", "writer", "scope"])?;
    let value = |k: &str| opt.value(k).unwrap_or(b"");
    let nonce = Some(value("nonce")).filter(|n| *n != b"-");
    if nonce.is_some_and(|n| !nonce::valid(n)) {
        return Err(Stop::die("usage: --nonce is 8 lowercase hex or -"));
    }
    let nonce = nonce.map(|n| String::from_utf8_lossy(n).into_owned());
    let writer = match value("writer") {
        b"mod" => "mod",
        // the label before 0.1.3 names the same path: written under its new name
        w if copies_save::postcompact_writer(w) => POSTCOMPACT,
        _ => return Err(Stop::die("usage: --writer mod|postcompact")),
    };
    let scope = match value("scope") {
        b"main" => "main",
        b"sub" => "sub",
        b"unknown" => "unknown",
        _ => return Err(Stop::die("usage: --scope main|sub|unknown")),
    };
    let form = opt.value("form");
    if form.is_some_and(|f| f != b"native" && f != b"handoff") {
        return Err(Stop::die("usage: --form native|handoff"));
    }
    let tokens = match opt.value("tokens") {
        Some(v) => tokens(v).ok_or_else(|| Stop::die("usage: --tokens B,A"))?,
        None => (Val::Null, Val::Null),
    };
    let sid = rc.sid().unwrap_or(b"").to_vec();
    let mut from = value("from").to_vec();
    if from == b"-" {
        let Some(f) = left_by_the_hook(&rc, nonce.as_deref()) else {
            args::say("REFUSED: no-stash");
            return Ok(3);
        };
        from = f;
    }
    let Some(raw) = fs::read_file(&from, None) else {
        return Err(Stop::die("usage: --from cannot be read"));
    };
    let rec = dispatch::read(rc.watch(), &sid, nonce.as_ref().map(String::as_bytes));
    let of_rec = |k: &str| rec.as_ref().and_then(|r| r.get(k)).cloned();
    let agent = opt.value("agent").map(PStr::bytes);
    let agent = agent.or_else(|| of_rec("agent_id").as_ref().and_then(util::scalar));
    let here = || {
        let dir = std::env::current_dir().ok()?;
        Some(fs::os_text(dir.as_os_str()))
    };
    let native = match form {
        Some(f) => f == b"native",
        None => dispatch::is_native(rec.as_ref()),
    };
    let text = PStr::bytes(&raw);
    let stub = copies_save::stub_scan(&raw);
    // a stub holds what was read of its text: it needs no pattern of the spec
    let g = match Grammar::of(&rc) {
        Err(e) if stub.is_some() => Grammar::without(&e),
        g => g?,
    };
    let mut s = match stub {
        Some(s) => s,
        None if native => detect::scan_native(&g, &text)?,
        None => detect::scan(&g, &text, true)?,
    };
    let recorded = |n: &String| {
        let file = |w| dispatch::path(w, &sid, n.as_bytes());
        rc.watch().is_some_and(|w| fs::path(&file(w)).exists())
    };
    let facts = Facts {
        dispatch_nonce: nonce.clone(),
        marker_has_record: s.nonce.as_ref().map(recorded),
        ..Facts::default()
    };
    let transcript = opt.value("transcript");
    let (seat, _) = postcompact::seat_state(&mut rc, rec.as_ref(), transcript);
    let a = Save {
        nonce,
        agent,
        tokens,
        cwd: opt
            .value("cwd")
            .map(<[u8]>::to_vec)
            .or_else(here)
            .map(|c| PStr::bytes(&c)),
        transcript: transcript.map(PStr::bytes),
        channel: match &rec {
            Some(_) => of_rec("channel").unwrap_or(Val::Null),
            None => jsonc::s("none"),
        },
        dispatch: rec.clone(),
        seat_state: jsonc::s(seat),
        facts,
        ..Save::new(&sid, writer, scope)
    };
    let r = copies_save::save(&mut rc, &g, &mut s, &a)?;
    // the mod's own raw summary goes once the copy holds it; one that differs is settled once
    let held = Held::from(&r);
    copies_save::drop_stash(&mut rc, &g, &from, &r.result, &held)?;
    if r.result == "mismatch" {
        copies_save::settle_mismatch(&mut rc, &g, &from, &held, Some(&s))?;
    }
    args::out(&r.line1);
    args::out(&r.line2);
    if let Some(t) = &r.transcript {
        let head = PStr::ascii("Summary text: not saved; transcript ");
        args::out(&util::cat(&[&head, &util::abbrev(&t.b)]));
    }
    Ok(r.exit)
}
