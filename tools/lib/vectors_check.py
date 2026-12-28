#!/usr/bin/python3
"""tools/lib/vectors_check.py: the shape of every line of tests/vectors/*.jsonl (the helper
port's vectors). tools/vectors-gen --check runs it; it also runs alone.

Usage: python3 tools/lib/vectors_check.py [--check] [--dir DIR]
  DIR     the vectors folder (default tests/vectors of this repo); `$file` paths are read from
          this repo either way

Checks (tests/vectors/README.md holds the format):
  line    each line is well-formed UTF-8, one JSON object with the keys id, source, from, in,
          out (spec lines may add note and pending; perl lines may add ruling, a question id
          of README "Open rulings", or port_fix, a fix id of tests/contract/cli.json port_fixes
          with perl_out, Perl's answer, which differs from out, the native one), ids are unique
          in their file, source is the file's (INDEX.tsv)
  shape   in and out hold the keys and JSON types of the file's builtin (SHAPES below)
  values  {"$b64"} decodes; {"$file"} names a file of the repo by a relative path with `/`, and
          its sha256 matches when given; {"$sha256", "$length"} is 64 lower-case hex and a count
  paths   no line names a home or temp folder of a unix machine (/Users/, /home/, /var/folders/,
          /private/tmp/, the config folder under ~/: LOCAL below); `X:/Users/` (a Windows path
          form) is allowed
  index   INDEX.tsv lists exactly the .jsonl files; each row's cases equals the file's line count,
          and for Perl files cases >= checks; the 13 builtins and the 10 spec files are there;
          `twin` is no exactly for the runner-only files (RUNNER_ONLY) and process exactly for
          the spec files a runner checks by starting a process (PROCESS: w_enc)
The checks column is counted by tools/vectors-gen apart from its case lists (run.pl's loops);
--check there also needs a line for every check. This check only reads INDEX.tsv.
Exit 0 when every line passes, 1 otherwise. Output: `SHAPE <file>:<line>: <problem>` lines, then
`VECTORS-CHECK: PASS|FAIL (...)`. Python 3, standard library only.
"""
import base64, hashlib, json, os, re, sys

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
BUILTINS = ["json_roundtrip", "jsonc_bytes", "sha_vectors", "stamp_spec", "secret_corpus", "detect_tsv",
            "settings_prod", "repo_check", "roots_guard", "bd2_pins", "assemble_goldens", "handoff_turn_api",
            "assembly_runtime_fill"]
SPEC = ["w_proc_1", "w_path_1", "w_fs_5", "w_path_3", "w_proc_4", "w_fs_2", "w_enc_paths", "w_enc", "w_root_check", "w_proc_2"]
# builtins that test the runner's own code (run.pl), with no native __test twin
RUNNER_ONLY = {"assembly_runtime_fill"}
# spec files checked by starting a process, not through __test (INDEX.tsv twin `process`, README)
PROCESS = {"w_enc"}
RULING = re.compile(r"\AT[0-9]+-Q[0-9]+\Z")
PORT_FIX = re.compile(r"\APF-[0-9]+\Z")
INDEX_HEAD = ["file", "builtin", "source", "cases", "checks", "fill", "twin", "check_unit"]
# (tools/vectors-gen's $LOCAL_RE is its twin: a generated text that matches goes as its digest)
LOCAL = re.compile(r"(?<![A-Za-z]:)/Users/|/home/|/var/folders/|/private/tmp/|~/\.claude")
HEX64 = re.compile(r"\A[0-9a-f]{64}\Z")

# ---------------------------------------------------------------- the type language
# A type is one of:
#   "str" "int" "num" "bool" "null" "any"     JSON types ("int": a number without a fraction)
#   "bytes"      a byte value: a string, {"$b64"} or {"$file", "sha256"?, "fill"?}
#   "text"       an output text: a string, {"$b64"}, {"$sha256", "$length"} or {"$file"}
#   ("enum", [values]), ("list", T), ("map", T) (an object of T values), ("or", [T...]),
#   {"key": T, "key?": T}  an object with exactly these keys ("?" = optional)
HIT = {"rule": "str", "class": ("enum", ["HARD", "WARN"]), "count": "int"}
TREE_ACTION = ("or", [{"repo": "str", "files": ("map", "str"), "ignore?": ("list", "str")},
                      {"mkdir": "str"}, {"symlink": "str", "to": "str"}])
JB_FIELD = {"key": "str", "value": ("or", ["bytes", "num", "bool", "null"]), "perl?": ("enum", ["chars", "bytes"])}
HT_IN = {"tz": "str", "now": "str", "files": ("map", "bytes")}
# roots_guard: git's canned answer, and each git call the guard made (the temp work tree as <wt>)
RG_GIT = {"exit": "int", "stdout": "str", "timed_out?": "int"}
RG_CALL = {"cwd": "str", "args": ("list", "str"), "stdin": ("or", ["str", "null"])}
RG_CHECK = ("or", [{"ok": "int", "reason?": "str", "ignored?": "int"}, "str"])
NULLABLE = lambda t: ("or", [t, "null"])
OS_ENUM = ("enum", ["windows", "unix"])

SHAPES = {
    "json_roundtrip": [({"input": "bytes"}, ("or", [{"encoded": "text"}, {"error": "str"}]))],
    "jsonc_bytes": [({"fields": ("list", JB_FIELD)}, {"encoded": "text", "decoded": ("map", "any"), "log_line": "text"})],
    "sha_vectors": [({"input": "bytes"}, {"hex": "hex64"}),
                    ({"fill": {"len": "int", "mul": "int", "add": "int"}}, {"hex": "hex64"})],
    "stamp_spec": [({"tz": "str", "epoch": "int"}, {"stamp": "str"})],
    "secret_corpus": [({"fn": ("enum", ["scan"]), "parts": ("list", "str"), "prefix": "str", "suffix": "str"},
                       {"hits": ("list", HIT), "hard": "bool"}),
                      ({"fn": ("enum", ["redact"]), "parts": ("list", "str"), "prefix": "str", "suffix": "str",
                        "classes": NULLABLE(("list", ("enum", ["HARD", "WARN"])))},
                       {"text": "text", "hits": ("list", HIT)}),
                      ({"fn": ("enum", ["denied_name"]), "name": "str"}, {"denied": "bool"})],
    "bd2_pins": [({"parts": ("list", "str")}, {"text": "text", "markers": "int", "touch": "bool"})],
    "detect_tsv": [({"text": "bytes", "ctx": {"marker_has_record?": "int", "dispatch_nonce?": "str",
                                               "scope?": ("enum", ["main", "sub", "unknown"])},
                     "trailers": ("list", "str")},
                    {"verdict": ("enum", ["ok", "ok-trailer", "ok-unclosed", "truncated", "unshaped", "stale", "scope-leak"]),
                     "marker_line": NULLABLE("int"), "sentinel_from_end": NULLABLE("int"), "nonce": NULLABLE("str"),
                     "scope": NULLABLE("str"), "sentinel_place": NULLABLE("str"), "normalized": "text"})],
    "settings_prod": [({"fn": ("enum", ["prod"]), "values": ("map", "any")},
                       {"reads": ("enum", ["forbid", "allow"]), "user": "int", "invalid": ("list", "str")}),
                      ({"fn": ("enum", ["prod_class"]), "values": ("map", "any"), "text": "str"},
                       {"class": NULLABLE("str")})],
    "repo_check": [({"tree": ("list", TREE_ACTION), "top": "str", "root": "str"},
                    ("or", [{"result": ("enum", ["ok"]), "ignored": "int"}, {"result": "str"}]))],
    "roots_guard": [({"fn": ("enum", ["forms"]), "paths": ("list", "str"), "git": RG_GIT},
                     {"status": ("enum", ["ok", "unknown", "timeout"]),
                      "answers": ("or", [("list", ("or", [{"ignored": ("enum", [1]), "match": ("list", "str")},
                                                          {"ignored": ("enum", [0])}])), "null"]),
                      "git": ("list", RG_CALL)}),
                    ({"fn": ("enum", ["check"]), "rel": "str", "made": "int", "git": RG_GIT},
                     {"result": "str", "git": ("list", RG_CALL)}),
                    ({"fn": ("enum", ["refused"]), "settings": ("map", "str"), "root?": "str", "watch?": "str",
                      "checks": ("map", RG_CHECK)},
                     {"refused": ("or", [("enum", [0]), "str"]), "asked": ("list", "str")})],
    "assemble_goldens": [({"asset": "str", "tags": ("list", "str"), "runtime": "bytes"}, {"text": "text"})],
    "handoff_turn_api": [(dict(HT_IN, op=("enum", ["open_for_begin"])), {"ht": NULLABLE("str"), "files": ("map", "bytes")}),
                         (dict(HT_IN, op=("enum", ["bind_stage"]), ht="str", arg="str"),
                          {"stage": "str", "resumed": "int", "files": ("map", "bytes")}),
                         (dict(HT_IN, op=("enum", ["mark_published"]), ht="str", arg="str"),
                          {"created": "int", "path": "str", "files": ("map", "bytes")})],
    "assembly_runtime_fill": [({"file": "bytes", "key": "str"}, {"value": ("or", ["str", "num", "null"])})],
    "w_proc_1": [({"filetime": "digits", "tz": "str"},
                  {"lstart": "str", "epoch": "int", "roundtrip": ("or", ["int", {"one_of": ("list", "int")}])})],
    "w_path_1": [({"path": "str", "os": ("enum", ["windows", "unix"])}, {"path": "str"})],
    "w_fs_5": [({"name": "str"}, {"unix": "str", "windows": "str"})],
    "w_path_3": [({"fn": ("enum", ["absolute"]), "os": OS_ENUM, "path": "str"}, {"absolute": "bool"}),
                 ({"fn": ("enum", ["same"]), "os": OS_ENUM, "a": "str", "b": "str"}, {"same": "bool"}),
                 ({"fn": ("enum", ["inside"]), "os": OS_ENUM, "root": "str", "path": "str"}, {"inside": "bool"}),
                 ({"fn": ("enum", ["resolve"]), "os": OS_ENUM, "cwd": "str", "path": "str"}, {"path": NULLABLE("str")})],
    "w_proc_4": [({"os": OS_ENUM, "path": "str", "kind": ("enum", ["file", "dir", "missing"]), "mode?": "str",
                   "head?": "str", "pathext?": "str", "cwd?": "str", "beside?": ("list", "str"),
                   "on_path?": ("list", "str")},
                  {"executable": "bool", "start": ("enum", ["direct", "batch", "none"]), "runs": NULLABLE("str")})],
    "w_fs_2": [({"before": "str", "len": "int", "new": "str"},
                {"after": "str", "same_file": "bool", "mtime": ("enum", ["moves", "either"])})],
    "w_enc_paths": [({"tree": ("list", ("or", [{"file": "str"}, {"mkdir": "str"}])), "cwd": "str", "path": "str", "home?": "str"},
                     {"path": "str"})],
    "w_enc": [({"os": ("enum", ["windows"]), "cmdline": "str"}, {"argv": ("list", "str")})],
    # W-PATH-3's root check on a temp work tree, git canned and its call pinned as
    # roots_guard's check pins it
    "w_root_check": [({"os": OS_ENUM, "rel": "str", "made": ("enum", [1]),
                       "form": ("enum", ["backslash", "slash", "msys", "rooted", "drive-relative"]), "git": RG_GIT},
                      {"result": "str", "git": ("list", RG_CALL)})],
    # W-PROC-2's parent walk (identity.pm claude_pid) on a canned process table, E-5 included
    "w_proc_2": [({"os": OS_ENUM, "self": "int",
                   "procs": ("list", {"pid": "int", "ppid": "int", "image": "str", "created?": "str"}),
                   "claude_pid?": "str", "util_os?": "str"},
                  {"pid": "int", "found": "bool"})],
}


class Shape(Exception):
    pass


def is_int(v):
    return isinstance(v, int) and not isinstance(v, bool)


def check_value_object(v, kind, at, root):
    """the {"$..."} value forms"""
    keys = set(v)
    if keys == {"$b64"}:
        try:
            base64.b64decode(v["$b64"], validate=True)
        except Exception:
            raise Shape("{}: $b64 is not base64".format(at))
        return
    if "$file" in v and kind in ("bytes", "text"):
        allowed = {"$file", "sha256", "fill"} if kind == "bytes" else {"$file"}
        if not keys <= allowed:
            raise Shape("{}: $file object has keys {}".format(at, sorted(keys - allowed)))
        p = v["$file"]
        if not isinstance(p, str) or p.startswith("/") or "\\" in p or ".." in p.split("/") or p == "":
            raise Shape("{}: $file {!r} is not a relative repo path with /".format(at, p))
        full = os.path.join(root, *p.split("/"))
        if not os.path.isfile(full):
            raise Shape("{}: $file {} does not exist".format(at, p))
        if "sha256" in v:
            with open(full, "rb") as f:
                h = hashlib.sha256(f.read()).hexdigest()
            if not (isinstance(v["sha256"], str) and HEX64.match(v["sha256"])):
                raise Shape("{}: $file sha256 is not 64 hex".format(at))
            if h != v["sha256"]:
                raise Shape("{}: $file {} has sha256 {}, the line says {}".format(at, p, h, v["sha256"]))
        if "fill" in v and v["fill"] is not True:
            raise Shape("{}: fill must be true when present".format(at))
        return
    if keys == {"$sha256", "$length"} and kind == "text":
        if not (isinstance(v["$sha256"], str) and HEX64.match(v["$sha256"])):
            raise Shape("{}: $sha256 is not 64 lower-case hex".format(at))
        if not (is_int(v["$length"]) and v["$length"] >= 0):
            raise Shape("{}: $length is not a count".format(at))
        return
    raise Shape("{}: not a {} value: {}".format(at, kind, json.dumps(v, ensure_ascii=False)[:120]))


def check(v, t, at, root):
    if isinstance(t, str):
        if t == "any":
            return
        if t == "str":
            ok = isinstance(v, str)
        elif t == "int":
            ok = is_int(v)
        elif t == "num":
            ok = isinstance(v, (int, float)) and not isinstance(v, bool)
        elif t == "bool":
            ok = isinstance(v, bool)
        elif t == "null":
            ok = v is None
        elif t == "hex64":
            ok = isinstance(v, str) and bool(HEX64.match(v))
        elif t == "digits":
            ok = isinstance(v, str) and v.isdigit() and v.isascii()
        elif t in ("bytes", "text"):
            if isinstance(v, str):
                return
            if isinstance(v, dict):
                return check_value_object(v, t, at, root)
            ok = False
        else:
            raise AssertionError(t)
        if not ok:
            raise Shape("{}: {} is not {}".format(at, json.dumps(v, ensure_ascii=False)[:80], t))
        return
    if isinstance(t, dict):
        if not isinstance(v, dict):
            raise Shape("{}: not an object".format(at))
        want = {k.rstrip("?"): (k.endswith("?"), tt) for k, tt in t.items()}
        extra = sorted(set(v) - set(want))
        if extra:
            raise Shape("{}: unknown keys {}".format(at, extra))
        for k, (opt, tt) in want.items():
            if k not in v:
                if not opt:
                    raise Shape("{}: no key {}".format(at, k))
                continue
            check(v[k], tt, "{}.{}".format(at, k), root)
        return
    kind = t[0]
    if kind == "enum":
        if v not in t[1] or isinstance(v, bool):
            raise Shape("{}: {!r} is not one of {}".format(at, v, t[1]))
    elif kind == "list":
        if not isinstance(v, list):
            raise Shape("{}: not a list".format(at))
        for i, x in enumerate(v):
            check(x, t[1], "{}[{}]".format(at, i), root)
    elif kind == "map":
        if not isinstance(v, dict):
            raise Shape("{}: not an object".format(at))
        for k, x in v.items():
            check(x, t[1], "{}.{}".format(at, k), root)
    elif kind == "or":
        errs = []
        for alt in t[1]:
            try:
                check(v, alt, at, root)
                return
            except Shape as e:
                errs.append(str(e))
        raise Shape(nearest(errs) if errs else at)
    else:
        raise AssertionError(kind)


def nearest(errs):
    """of the alternatives' errors, the one found deepest in the value (the alternative that
    matched longest), then the shortest"""
    return min(errs, key=lambda e: (-len(e.split(": ", 1)[0]), len(e)))


def check_line(stem, obj, at, root):
    """one line against the file's shapes: the in/out pair whose `in` matches"""
    errs = []
    for tin, tout in SHAPES[stem]:
        try:
            check(obj["in"], tin, at + " in", root)
        except Shape as e:
            errs.append(str(e))
            continue
        check(obj["out"], tout, at + " out", root)
        return
    raise Shape(nearest(errs))


def read_index(path):
    rows = {}
    with open(path, encoding="utf-8") as f:
        lines = f.read().split("\n")
    head = lines[0].split("\t")
    if head != INDEX_HEAD:
        raise Shape("INDEX.tsv: header is {}".format(head))
    for n, l in enumerate(lines[1:], 2):
        if l == "":
            continue
        c = l.split("\t")
        if len(c) != len(INDEX_HEAD):
            raise Shape("INDEX.tsv:{}: {} columns".format(n, len(c)))
        rows[c[0]] = dict(zip(head, c))
    return rows


def run(vdir, root, out):
    problems = []
    say = lambda m: (problems.append(m), out.write(m + "\n"))
    try:
        index = read_index(os.path.join(vdir, "INDEX.tsv"))
    except (OSError, Shape) as e:
        say("SHAPE INDEX.tsv: {}".format(e))
        index = {}
    files = sorted(f for f in os.listdir(vdir) if f.endswith(".jsonl"))
    want = ["{}.jsonl".format(b) for b in BUILTINS + SPEC]
    for f in want:
        if f not in files:
            say("SHAPE {}: missing".format(f))
        if f not in index:
            say("SHAPE INDEX.tsv: no row for {}".format(f))
    for f in sorted(set(files) - set(want)):
        say("SHAPE {}: not a vector file this check knows".format(f))
    for f in sorted(set(index) - set(files)):
        say("SHAPE INDEX.tsv: row for {}, which does not exist".format(f))
    nlines = 0
    for f in files:
        stem = f[:-len(".jsonl")]
        if stem not in SHAPES:
            continue
        row = index.get(f, {})
        source = row.get("source", "spec" if stem in SPEC else "perl")
        with open(os.path.join(vdir, f), "rb") as fh:
            data = fh.read()
        if data and not data.endswith(b"\n"):
            say("SHAPE {}: does not end with a newline".format(f))
        ids = set()
        n = 0
        for n, raw in enumerate(data.split(b"\n")[:-1] if data.endswith(b"\n") else data.split(b"\n"), 1):
            at = "{}:{}".format(f, n)
            try:
                try:
                    text = raw.decode("utf-8")
                except UnicodeDecodeError as e:
                    raise Shape("{}: not well-formed UTF-8 ({})".format(at, e.reason))
                if LOCAL.search(text):
                    raise Shape("{}: names a local folder ({})".format(at, LOCAL.search(text).group(0)))
                try:
                    obj = json.loads(text)
                except ValueError as e:
                    raise Shape("{}: not JSON ({})".format(at, e))
                if not isinstance(obj, dict):
                    raise Shape("{}: not an object".format(at))
                keys = set(obj)
                need = {"id", "source", "from", "in", "out"}
                allowed = need | ({"note", "pending"} if source == "spec" else {"ruling", "port_fix", "perl_out"})
                if not need <= keys or not keys <= allowed:
                    raise Shape("{}: keys {}, want {}{}".format(at, sorted(keys), sorted(need),
                                                                " (+ note, pending)" if source == "spec"
                                                                else " (+ ruling, or port_fix with perl_out)"))
                if ("port_fix" in obj) != ("perl_out" in obj):
                    raise Shape("{}: port_fix and perl_out come together".format(at))
                if "port_fix" in obj and not (isinstance(obj["port_fix"], str) and PORT_FIX.match(obj["port_fix"])):
                    raise Shape("{}: port_fix {!r} is not a port fix id (PF-<n>)".format(at, obj["port_fix"]))
                if "port_fix" in obj and obj["perl_out"] == obj["out"]:
                    raise Shape("{}: perl_out equals out: Perl has the fix, drop the port_fix mark".format(at))
                for k in ("id", "from") + tuple(k for k in ("note", "pending", "ruling") if k in obj):
                    if not isinstance(obj[k], str) or obj[k] == "":
                        raise Shape("{}: {} is not a non-empty string".format(at, k))
                if "ruling" in obj and not RULING.match(obj["ruling"]):
                    raise Shape("{}: ruling {!r} is not a question id (T<n>-Q<n>)".format(at, obj["ruling"]))
                if obj["source"] != source:
                    raise Shape("{}: source {!r}, the file's is {!r}".format(at, obj["source"], source))
                if obj["id"] in ids:
                    raise Shape("{}: id {!r} twice".format(at, obj["id"]))
                ids.add(obj["id"])
                check_line(stem, obj, at, root)
                if "perl_out" in obj:
                    check_line(stem, {"in": obj["in"], "out": obj["perl_out"]}, at + " perl_out:", root)
            except Shape as e:
                say("SHAPE {}".format(e))
        nlines += n
        if row:
            twin = "no" if stem in RUNNER_ONLY else "process" if stem in PROCESS else "yes"
            if row["twin"] != twin:
                say("SHAPE INDEX.tsv: {} twin {!r}, want {!r}".format(f, row["twin"], twin))
            if row["cases"] != str(n):
                say("SHAPE INDEX.tsv: {} has {} lines, the row says {}".format(f, n, row["cases"]))
            if row["source"] == "perl":
                if not row["checks"].isdigit():
                    say("SHAPE INDEX.tsv: {} checks {!r} is not a count".format(f, row["checks"]))
                elif n < int(row["checks"]):
                    say("SHAPE INDEX.tsv: {} has {} cases, fewer than the {} checks of its builtin".format(f, n, row["checks"]))
    summary = "{} files, {} lines".format(len(files), nlines)
    if problems:
        out.write("VECTORS-CHECK: FAIL ({}; {} problems)\n".format(summary, len(problems)))
        return 1
    out.write("VECTORS-CHECK: PASS ({})\n".format(summary))
    return 0


def main(argv, root=REPO, out=sys.stdout):
    vdir = os.path.join(root, "tests", "vectors")
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--check":
            continue
        if a == "--dir" and args:
            vdir = os.path.abspath(args.pop(0))
            continue
        out.write(__doc__)
        return 2
    return run(vdir, root, out)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
