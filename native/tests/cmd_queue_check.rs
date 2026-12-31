//! `queue check` against the Perl helper (tests/common/pair.rs): the shipped example, a program for
//! every line of the report, replies of every shape against the shipped schema and changed ones. How
//! long the program took is left out of the comparison.
#![cfg(unix)]

mod common;

use common::pair::{Case, Seen, Stage, case, same_but};

const SID: &str = "00000000-0000-4000-8000-00000000c0de";
/// The keys every reply needs, but for `session`.
const REST: &str = "\"lane\":null,\"open\":0,\"pending\":0,\"preview\":false,\"held_by\":null";

/// `ok list-time (<n> ms, limit`: a run's own number.
fn mask(s: &mut Seen) {
    let out = String::from_utf8_lossy(&s.out).into_owned();
    let line = |l: &str| match l.split_once(" list-time (") {
        Some((st, rest)) if rest.contains(" ms, ") => {
            let rest = rest.split_once(" ms, ").unwrap().1;
            format!("{st} list-time (N ms, {rest}")
        }
        _ => l.to_string(),
    };
    s.out = out
        .split('\n')
        .map(line)
        .collect::<Vec<_>>()
        .join("\n")
        .into_bytes();
}

/// `queue check @D/q`, a shell script.
fn script(text: &str) -> Case {
    case("", &["queue", "check", "@D/q"])
        .again_when(" list-time (no answer in ")
        .file("q", format!("#!/bin/sh\n{text}\n"))
        .mode("q", 0o755)
}

/// A program that prints this.
fn prints(reply: impl AsRef<[u8]>) -> Case {
    script("cat \"$0.out\"")
        .file("q.out", reply)
        .again_when("FAIL list-time (")
}

/// A program whose reply has these keys beside the tag and the session.
fn reply(rest: &str) -> Case {
    prints(format!(
        "{{\"schema\":\"queue-stub/v1\",\"session\":\"{SID}\",{rest}}}\n"
    ))
}

const PASS: &str = "0 ok program (";
const FAIL: &str = "1 ok program (";

#[test]
fn the_program_is_checked_as_perl_checks_it() {
    let stage = Stage::new("qk-file");
    let q = |want: &str, p: &str| case(want, &["queue", "check", p]);
    let set = |v: &str| case("", &["queue", "check"]).option("queue_cmd", v);
    let gone = "1 FAIL program (no file at ";
    let mut all = vec![
        reply(REST).wants(PASS).holds("QUEUE CHECK PASS\n"),
        q("", "@P/assets/examples/queue-folder.sh").env("QUEUE_DIR", "@D/qd"),
        case("1 FAIL program (queue_cmd is empty", &["queue", "check"]),
        q("1 FAIL program (queue_cmd is empty", ""),
        q(gone, "@D/none"),
        q(gone, "@D/\u{e9}'x"),
        q(gone, "none"),
        q(gone, "./a/../b//c/./d/"),
        q(
            gone,
            "../../../../../../../../../../../../../../../../../none",
        ),
        q("1 FAIL program (@D/cwd/.. is not a file)", ".."),
        q("1 FAIL program (/ is not a file)", "/"),
        q(
            "1 FAIL program (@D/cwd/../",
            "../../../../../../../../../../../../../../../../..",
        ),
        q("", "@D/acct").wants("1 FAIL program (~ is not a file)"),
        q("", "@D/it's q")
            .file("it's q", "x")
            .holds("; fix: chmod +x '"),
        q("", "@D/acct/\u{e9} q")
            .file("acct/\u{e9} q", "x")
            .holds("(~/"),
        q("", "@D/l").link("l", "@D/none"),
        q("", "q")
            .file("cwd/q", "#!/bin/sh\necho '{}'\n")
            .mode("cwd/q", 0o755),
        q("", "-q")
            .file("cwd/-q", "#!/bin/sh\necho '{}'\n")
            .mode("cwd/-q", 0o755),
        // the setting
        set("\"@D/none\"").wants(gone),
        set("\"none here\"").wants("1 FAIL program (queue_cmd none here is not a full path)"),
        set("\"~/q\"").file("acct/q", "x"),
        set("7"),
        set("[\"a\"]"),
        set("\"@D/q\"")
            .file("q", "#!/bin/sh\nexit 0\n")
            .mode("q", 0o755)
            .holds(", from queue_cmd)"),
        case("", &["queue", "check", "--queue-cmd", "@D/none"]).holds("note queue_cmd ("),
        set("\"@D/none\"").env("CLAUDE_CONFIG_DIR", "@D/cfg"),
        // usage
        case("64 usage: queue check [<program>]\n", &["queue"]),
        case("64 usage: queue check [<program>]\n", &["queue", "list"]),
        case(
            "64 usage: queue check [<program>]\n",
            &["queue", "check", "a", "b"],
        ),
        case(
            "64 usage: unknown flag --sid\n",
            &["queue", "check", "--sid", "x"],
        ),
        case(
            "64 usage: --root needs a value\n",
            &["queue", "check", "--root"],
        ),
    ];
    all.push(
        q("", "@D/q")
            .file("q", "echo no first line\n")
            .mode("q", 0o755),
    );
    same_but(&stage, &all, mask);
}

#[test]
fn the_run_is_judged_as_perl_judges_it() {
    let stage = Stage::new("qk-run");
    let echo =
        "printf '%s|' \"$@\" > \"$0.args\"; env | grep '^PERL' > \"$0.env\"; cat > \"$0.in\"";
    let filler = |n: usize| {
        let j = format!("{{\"schema\":\"queue-stub/v1\",\"session\":\"{SID}\",{REST}}}");
        let pad = " ".repeat(n - j.len());
        j + &pad
    };
    let out = |t: &str, holds: &str| prints(t).wants(FAIL).holds(holds);
    let all = vec![
        script("exit 3").wants(FAIL).holds("exit 3)"),
        script("exit 127").holds("exit 127, or the program did not start)"),
        script("kill -9 $$").holds("exit 137)"),
        script("x")
            .file("q", "#!/no/such/interpreter\n")
            .holds("exit 127, or"),
        // what the program is given
        script(&format!("{echo}; echo '{{}}'"))
            .env("STORE_ORIG_PERL5LIB", "/a")
            .env("STORE_ORIG_PERLLIB", "/b"),
        script(&format!("{echo}; echo '{{}}'")).env("STORE_ORIG_PERL5LIB", ""),
        // what it prints
        out("", "(nothing on stdout)"),
        out(" \n\t\n", "(nothing on stdout)"),
        out("null", "(JSON null, not an object)"),
        out("true", "(JSON boolean, not an object)"),
        out("[]", "(JSON array, not an object)"),
        out("7", "(JSON integer, not an object)"),
        out("7.5", "(JSON number, not an object)"),
        out("1e400", "not an object)"),
        out("\"x\"", "(JSON string, not an object)"),
        out("hello", "(not JSON: "),
        out("{\"a\":1} {}", "(not JSON: "),
        out("{", "(not JSON: "),
        prints(b"{\"a\":\"\xff\"}"),
        prints(b"\xff\xfe"),
        prints(b"\xc2\xa0"),
        prints("{\"schema\":\"\u{e9}\u{4e2d}\"}").holds("\"schema\" is "),
        prints(b"{\"schema\":\"\xe9\"}"),
        out("{}", "(no \"schema\" key"),
        out("{\"schema\":null}", "\"schema\" is null"),
        out("{\"schema\":[\"queue-stub/v1\",1.50]}", "\"schema\" is ["),
        out(
            "{\"schema\":\"queue-stub/v2\"}",
            "\"schema\" is \"queue-stub/v2\"",
        ),
        prints(filler(256 * 1024)).wants(PASS),
        prints(filler(256 * 1024 + 1))
            .wants(FAIL)
            .holds("(the reply is over 256 KiB)"),
        prints("x".repeat(300_000)).holds("(the reply is over 256 KiB)"),
        // slower than the plugin waits after a compaction
        script(&format!("sleep 2; echo '{}'", filler(400))).holds("ms, over 1500 ms)"),
        script("sleep 30")
            .again_when("no such text")
            .holds("FAIL list-time (no answer in 5000 ms)"),
    ];
    same_but(&stage, &all, mask);
}

#[test]
fn every_key_is_judged_as_perl_judges_it() {
    let stage = Stage::new("qk-keys");
    let mut all = vec![
        prints("{\"schema\":\"queue-stub/v1\"}").holds("(no \"session\")"),
        prints(format!(
            "{{\"schema\":\"queue-stub/v1\",\"session\":\"x\",{REST}}}"
        ))
        .holds("not the --session value"),
        prints(format!(
            "{{\"schema\":\"queue-stub/v1\",\"session\":5,{REST}}}"
        )),
        reply(&format!("{REST},\"more\":[1],\"x\u{e9}\":2")).wants(PASS),
        reply(&format!("{REST},\"lane\":\"lane:b\"")).wants(PASS),
    ];
    let values = [
        "null",
        "true",
        "false",
        "0",
        "3",
        "-1",
        "1.5",
        "2.0",
        "1e3",
        "\"\"",
        "\"x\"",
        "\"3\"",
        "[]",
        "{}",
        "[\"q-1\",\"p/2\"]",
        "[\"q 1\"]",
        "[1]",
        "[\"list\",\"add\"]",
        "[\"list\",\"frob\"]",
        "[null]",
        "\"lane:a/b.c-d_1\"",
        "\"auto:x\"",
        "\"lane:\"",
        "\"lane:a\\n\"",
        "\"a\\nb\"",
        "\"lane:\u{e9}\"",
        "\"\u{4e2d}\"",
        "[{\"id\":\"a\",\"holder\":null,\"open\":1,\"preview\":true}]",
        "[{\"id\":\"a\"}]",
        "12345678901234567890",
        "99999999999999999999999",
    ];
    let long = [
        format!("{:?}", "l".repeat(80)),
        format!("{:?}", "\u{4e2d}".repeat(81)),
    ];
    let ids = [
        format!("[{:?}]", "i".repeat(64)),
        format!("[{:?}]", "i".repeat(65)),
    ];
    let values = values.iter().map(|v| v.to_string()).chain(long).chain(ids);
    let keys = [
        "lane", "open", "pending", "preview", "held_by", "label", "commands", "lanes",
    ];
    for v in values {
        for k in keys {
            // the key's own value comes last, and the last one counts
            all.push(reply(&format!("{REST},\"{k}\":{v}")));
        }
        all.push(prints(format!("{{\"session\":{v},\"schema\":{v},{REST}}}")));
    }
    same_but(&stage, &all, mask);
}

/// The plugin's schema file changed: other keywords, a damaged file, patterns of another's.
#[test]
fn a_changed_schema_is_read_as_perl_reads_it() {
    let schema = |tag: &str, text: &[u8]| {
        let stage = Stage::new(tag);
        let f = stage.plugin.join("assets/queue-stub.v1.schema.json");
        std::fs::write(f, text).unwrap();
        stage
    };
    let props = |p: &str| format!("{{\"required\":[\"schema\",\"a\"],\"properties\":{p}}}");
    let odd = props(
        "{\"schema\":{},\"a\":{\"minLength\":2,\"maxLength\":3,\"description\":\"\u{e9}\"},
          \"b\":{\"type\":\"array\",\"minItems\":1,\"maxItems\":2,\"items\":{\"type\":[\"number\",\"null\"]}},
          \"c\":{\"enum\":[1,\"\u{e9}\",null,[1]]},
          \"d\":{\"anyOf\":[{\"type\":\"string\"},{\"minimum\":5}]},
          \"e\":{\"const\":{\"x\":1}},
          \"f\":{\"required\":[\"k\"],\"properties\":{\"k\":{\"type\":\"integer\"},\"j\":{\"enum\":[]}}},
          \"g\":{\"pattern\":\"^[a-z]+$\"},\"h\":{\"anyOf\":[]},\"i\":{\"pattern\":\"x[$]\"},
          \"j\":{\"maxLength\":\"3\"},\"k\":[],\"l\":{\"type\":\"number\",\"minimum\":-1.50}}",
    );
    let stage = schema("qk-odd", odd.as_bytes());
    let mut all = Vec::new();
    let values = [
        "1",
        "7",
        "-3.25",
        "null",
        "true",
        "\"\"",
        "\"x\"",
        "\"xyz\"",
        "\"wxyz\"",
        "\"\u{e9}\"",
        "\"x$\"",
        "[]",
        "[1]",
        "[1,null]",
        "[1,2,3]",
        "[\"a\"]",
        "{}",
        "{\"k\":1}",
        "{\"k\":\"1\"}",
        "{\"k\":1,\"j\":2}",
        "{\"x\":1}",
    ];
    for v in values {
        for k in ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"] {
            all.push(reply(&format!("{REST},\"a\":\"ab\",\"{k}\":{v}")));
        }
    }
    same_but(&stage, &all, mask);
    for (tag, text) in [
        ("qk-none", &b""[..]),
        ("qk-list", b"[]"),
        ("qk-cut", b"{\"properties\":"),
        ("qk-empty", b"{\"properties\":{}}"),
        ("qk-noprops", b"{\"required\":[\"a\"]}"),
        (
            "qk-noreq",
            b"{\"properties\":{\"zz\":{},\"lane\":{\"type\":\"null\"}}}",
        ),
    ] {
        same_but(&schema(tag, text), &[reply(REST)], mask);
    }
    // a pattern that only Perl takes: the call is Perl's, and the program runs once
    let stage = schema(
        "qk-perl",
        props("{\"a\":{\"pattern\":\"^\\\\d+$\"}}").as_bytes(),
    );
    let counted = format!("echo run >> \"$0.runs\"; cat \"$0.out\" # {SID}");
    let c = |a: &str| {
        let j = format!("{{\"schema\":\"queue-stub/v1\",\"session\":\"{SID}\",{REST},\"a\":{a}}}");
        script(&counted)
            .file("q.out", j)
            .again_when("FAIL list-time (")
            .handed()
    };
    same_but(&stage, &[c("\"12\""), c("\"x\"")], mask);
}

/// The schema is read when the reply is there: the program of this case writes it. One that cannot be
/// opened without waiting never holds up what is said of the program.
#[test]
fn the_schema_is_read_after_the_reply() {
    use common::steps::{Step, Who, World, call, file};
    let w = World::new("qk-late");
    let schema = w.stage().join("assets/queue-stub.v1.schema.json");
    let good = std::fs::read(&schema).unwrap();
    let at = schema.to_str().unwrap();
    let d = common::fresh_dir("qk-late-own");
    for (before, after, want) in [
        (&good[..], &b"{"[..], "FAIL list-keys"),
        (b"{", &good, "ok list-keys"),
    ] {
        let reply = format!("{{\"schema\":\"queue-stub/v1\",\"session\":\"{SID}\",{REST}}}\n");
        let steps = [
            Step::File("new".into(), after.to_vec(), 0o600),
            file("reply", reply),
            Step::File(
                "q".into(),
                format!("#!/bin/sh\ncat '$D/new' > '{at}'\ncat '$D/reply'\n").into(),
                0o755,
            ),
            call(&["queue", "check", "$D/q"]),
        ];
        for who in [Who::Perl, Who::Native] {
            std::fs::write(&schema, before).unwrap();
            let ran = w.run(who, &d, &steps);
            let out = String::from_utf8_lossy(&ran[0].0.1).into_owned();
            assert!(out.contains(want), "{who:?}: {out}");
        }
    }
    std::fs::remove_file(&schema).unwrap();
    let made = std::process::Command::new("mkfifo").arg(&schema).status();
    assert!(made.unwrap().success());
    w.same(&[("a pipe".into(), vec![call(&["queue", "check", "$D/none"])])]);
}
