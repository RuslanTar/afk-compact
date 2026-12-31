//! `handoff read` against the Perl helper (tests/common/pair.rs): the parts of real and made texts,
//! the usage errors, files that cannot be read.
#![cfg(unix)]

mod common;

use common::pair::{Case, Stage, case, same};

/// `handoff read @D/h.md` over a file of these bytes.
fn read(want: &str, data: impl AsRef<[u8]>) -> Case {
    case(want, &["handoff", "read", "@D/h.md"]).file("h.md", data)
}

/// Every part of a text, and the one after the last.
fn parts(data: &[u8], count: usize) -> Vec<Case> {
    let part = |n: usize| {
        let want = format!("0 [handoff read \u{b7} part {n} of {count} \u{b7} characters ");
        read(&want, data).with("--part", n.to_string())
    };
    let mut out: Vec<Case> = (1..=count).map(part).collect();
    let s = if count == 1 { "" } else { "s" };
    let over = format!("64 usage: @D/h.md has {count} part{s}\n");
    out.push(part(count + 1).wants(&over));
    out
}

#[test]
fn parts_are_perls() {
    let stage = Stage::new("handoff");
    let line = |c: &str, n: usize| c.repeat(n) + "\n";
    let empty = "0 [handoff read \u{b7} part 1 of 1 \u{b7} characters 1\u{2013}0 of 0 \u{b7} ";
    let mut all = vec![
        read(empty, ""),
        read("0 [handoff read", "one line"),
        read("0 [handoff read", "\n\n"),
        read("0 [handoff read", "## a\n## b\n"),
        read("0 [handoff read", b"\xff\xfe bytes \xe9\n## x\n"),
        read("0 [handoff read", "\u{e9}\u{4e2d}\r\n## \u{1f600}\n"),
    ];
    // whole sections packed: the joint at the limit, and one over
    for (a, b, count) in [(20_000, 19_996, 1), (20_000, 19_997, 2), (39_999, 1, 2)] {
        let t = format!("{}\n## {}", "x".repeat(a - 1), "y".repeat(b + 1));
        all.extend(parts(t.as_bytes(), count));
    }
    // a long section is cut at line ends, a long line at the limit, in characters
    let long = format!("## a\n{}## b\n{}", line("abcdefg", 9000), line("z", 85_000));
    all.extend(parts(long.as_bytes(), 6));
    let wide = format!(
        "\u{2013}\n{}## \u{e9}\n{}",
        line("\u{4e2d}\u{e9}x", 15_000),
        "\u{1f600}\n".repeat(30_000)
    );
    all.extend(parts(wide.as_bytes(), 5));
    // the same bytes, but no UTF-8: each byte is a character
    let raw = [wide.as_bytes(), b"\xff"].concat();
    all.extend(parts(&raw, 8));
    let lines = "one more line of a handoff\n".repeat(4000) + "## end\nx";
    all.extend(parts(lines.as_bytes(), 3));
    same(&stage, &all);
}

#[test]
fn real_texts_are_read_as_perl_reads_them() {
    let stage = Stage::new("handoff-real");
    let mut all = Vec::new();
    for f in [
        "CHANGELOG.md",
        "PORT-DEBT.md",
        "native/README.md",
        "plugin/helper/lib/rulings.pm",
    ] {
        let data = std::fs::read(common::pair::repo().join(f)).unwrap();
        // whichever parts there are: Perl's answer decides
        all.extend((1..=9).map(|n| read("", &data).with("--part", n.to_string())));
    }
    same(&stage, &all);
}

#[test]
fn refusals_and_odd_paths_are_perls() {
    let stage = Stage::new("handoff-odd");
    const USAGE: &str = "64 usage: handoff read <path> [--part N]\n";
    let of = |want: &str, args: &[&str]| case(want, &["handoff"]).args(args);
    let mut all = vec![
        of(USAGE, &[]),
        of(USAGE, &["write", "x"]),
        of(USAGE, &["--part", "1"]),
        of(USAGE, &["read"]),
        of(USAGE, &["read", "a", "b"]),
        of("64 usage: --part needs a value\n", &["read", "a", "--part"]),
        of(
            "64 usage: unknown flag --sid\n",
            &["read", "a", "--sid", "x"],
        ),
        of("70 error: cannot read nosuch\n", &["read", "nosuch"]),
        of("70 error: cannot read @D\n", &["read", "@D"]),
        of("70 error: cannot read \n", &["read", ""]),
        read("70 error: cannot read @D/h.md\n", "x").mode("h.md", 0),
        read("64 usage: @D/h.md has 1 part\n", "x").args(&["--part", "9999"]),
        // the settings' flags are taken by every command
        read("0 [handoff read", "x").args(&["--root", "@D/r"]),
        of("0 [handoff read", &["read", "--", "--part"]).file("cwd/--part", "x"),
    ];
    for bad in ["0", "", "01", "1.0", "10000", "x", "-1", " 1"] {
        let want = "64 usage: --part is a whole number from 1\n";
        all.push(read(want, "x").args(&["--part", bad]));
    }
    let long = "x\n".repeat(30_000);
    for name in [
        &b"plain name.md"[..],
        b"a'b.md",
        b"a$b.md",
        b"a'b$c`d\\e\".md",
        "\u{e9}\u{4e2d}.md".as_bytes(),
        b"-x.md",
        #[cfg(target_os = "linux")]
        b"\xff\xe9.md",
    ] {
        let named = |part: &str| {
            of("0 [handoff read", &["read", "--part", part])
                .arg([b"@D/", name].concat())
                .file(name, &long)
        };
        all.extend([named("1"), named("2")]);
        let gone = [b"@D/no ", name].concat();
        let gone = of("70 error: cannot read @D/no ", &["read"]).arg(gone);
        // Perl warns of a wide character in the path; one that is no UTF-8 stays bytes, with no warning
        let wide = std::str::from_utf8(name).is_ok_and(|n| !n.is_ascii());
        all.push(if wide { gone.warns() } else { gone });
    }
    all.push(of("70 error: cannot read ", &["read"]).arg(b"@D/\xff\xe9.md"));
    same(&stage, &all);
}

/// The command for the next part names the launcher, quoted as its path needs.
#[test]
fn the_next_command_holds_any_plugin_folder() {
    for name in ["p l", "p$x", "p'q", "p'$q", "p\u{e9}"] {
        let stage = Stage::named("handoff-root", name);
        let long = "x\n".repeat(30_000);
        let c = |file: &str| {
            case("0 [handoff read", &["handoff", "read"])
                .arg(format!("@D/{file}"))
                .file(file, &long)
        };
        same(&stage, &[c("h.md"), c("\u{e9}.md")]);
    }
}
