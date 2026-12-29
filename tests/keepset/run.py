#!/usr/bin/python3
"""tests/keepset/run.py: fixture binaries for tools/respawn-keepset's reader scope check.

Usage: tests/keepset/run.py
  Builds small binaries shaped like a Claude Code 2.1.333+ build (a Bun module graph whose
  sanitizer chunk imports the index reader M from another chunk) in a temp folder and runs
  tools/respawn-keepset --claude on each. The good one, whose Sets are restart.pm's table, must
  PASS with M read as the index. Each bad one breaks one scope fact, so a call of M may not mean
  `n[e]`: the tool must leave the calls as they are and report that the walk differs (exit 1).
  The bad ones: the reviewer's wrapped case (the sanitizer moved into a function whose own M
  reads the next word), the sanitizer in a block, M bound again in the sanitizer's chunk (let,
  const, var, function, class, parameter, arrow parameter, catch, rest parameter, destructuring),
  the import naming a chunk that
  does not export M through `export{...}` or a path not in the graph, the exporting chunk
  binding M twice or only inside a block, and no module graph at all.
  Then the version's name (LINKS): Claude Code 2.1.357 and later install as a link named after the
  version into bundles/<version@hash>/claude.app/Contents/MacOS/claude. The first name on the way
  from the given path (or `claude` on PATH) to the file that is a version is the one meant; with
  none, or one in other digits than ASCII ones, the tool refuses (exit 2).
  Then which versions count (RULE), run in a small copy of the tool and its table: a listed one
  and the newest readable one when it is newer than every listed one. With none of them there is
  nothing to compare: exit 1, one line that names each version seen and why it does not count,
  no other finding and nothing recorded. The order of the --claude paths changes nothing.
  tools/check's X-tools probe `respawn-keepset` runs on the good binary (write_good).
  Prints `ok` or `not ok` per case, then `KEEPSET-TESTS: PASS|FAIL (...)`. Exit 0 or 1.
"""
import importlib.machinery, importlib.util, os, re, shutil, struct, subprocess, sys, tempfile

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
TOOL = os.path.join(REPO, "tools", "respawn-keepset")


def load_tool():
    loader = importlib.machinery.SourceFileLoader("respawn_keepset", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("respawn_keepset", loader))
    loader.exec_module(mod)
    return mod


rk = load_tool()
SANI_PATH = "/$bunfs/root/chunk-sani0001.js"
READ_PATH = "/$bunfs/root/chunk-read0001.js"
DECOY_PATH = "/$bunfs/root/chunk-deco0001.js"
LOG_PATH = "/$bunfs/root/chunk-log00001.js"
READER_FN = ('function M(r,t){let n=r[t];if(n===void 0){let e=TypeError("Read an index that holds nothing");'
             'throw Error.captureStackTrace?.(e,M),e}return n}')
HEAD = "// @bun @bytecode\n// (c) fixture\n\n// Version: 9.9.0\n"


def sanitizer_fn():
    """WALK with names put back and its index reads made calls of M, as 2.1.333 writes it."""
    s = rk.WALK
    for old, new in (("let $6=$2[$5];", "let $6=M($2,$5);"), ("!$2[$5+1].startsWith", "!M($2,$5+1).startsWith")):
        if s.count(old) != 1:
            sys.exit("tests/keepset: WALK has no single " + old)
        s = s.replace(old, new)
    names = {1: "adt", 2: "n", 3: "r", 4: "i", 5: "e", 6: "o", 7: "a", 8: "l", 9: "Ekt", 10: "w4o", 11: "d",
             12: "h", 13: "_", 14: "MIn", 15: "t", 16: "y", 17: "w"}
    for k in sorted(names, reverse=True):
        s = s.replace("$" + str(k), names[k])
    return s


def sets():
    table = rk.read_table()[0]

    def lit(xs):
        return "new Set([" + ",".join('"{}"'.format(x) for x in xs) + "])"
    return "var Ekt={},MIn={},w4o={};".format(lit(table["val"]), lit(table["var"]), lit(table["bool"]))


def sani_chunk(wrap=("", ""), extra="", reader_path=READ_PATH):
    return (HEAD + 'import{{t}}from"{}";import{{M}}from"{}";\n'.format(LOG_PATH, reader_path) + sets()
            + 'function w(n){let r=[];for(let i=0;i<n.length;i++){let e=M(n,i);r.push(e)}return r}'
            + "function y(n){return n.filter((x)=>x!==\"}\")}"
            + wrap[0] + sanitizer_fn() + wrap[1] + extra
            + 'function k(n){return /[{"\'`]/.test(n)?n:`x${n.map((v)=>({a:v,M:1}))}`/2}'
            + "\nexport{Ekt,MIn,w4o,adt};\n")


def reader_chunk(body=READER_FN, tail="\nexport{M};\n"):
    return HEAD + body + tail


def binary(chunks, graph=True):
    """Bytes shaped like a Bun build: a prefix, the payload (the chunks and module names, then
    the module list), the offsets and the trailer. chunks: [(name, text)], the entry first."""
    payload = bytearray(b"\x00fixture payload\x00")
    mods = []
    for name, text in chunks:
        n_at = len(payload)
        payload += name.encode()
        payload += b"\x00"
        c_at = len(payload)
        body = text.encode("latin-1")
        payload += body + b"\x00"
        mods.append((n_at, len(name), c_at, len(body)))
    table = bytearray()
    for n_at, n_len, c_at, c_len in mods:
        table += struct.pack("<12I", n_at, n_len, c_at, c_len, 0, 0, 0, 0, 0, 0, 0, 0) + b"\x00" * 4
    mods_at = len(payload)
    payload += table
    out = b"\x7fELF fixture\x00" * 4 + bytes(payload)
    if graph:
        out += rk.OFFSETS.pack(len(payload), mods_at, len(table), 0, 0, 0, 0) + rk.TRAILER
    return out


def build(sani, reader=None, decoy=None, graph=True):
    chunks = [("/$bunfs/root/cli", HEAD + 'import"./chunk-sani0001.js";\n'),
              (LOG_PATH, HEAD + "function t(n,r){}\nexport{t};\n"),
              (SANI_PATH, sani)]
    if reader is not None:
        chunks.append((READ_PATH, reader))
    if decoy is not None:
        chunks.append((DECOY_PATH, decoy))
    return binary(chunks, graph)


def write_good(path):
    """Write the good binary to path (its file name is the version): its Sets are this tree's table."""
    with open(path, "wb") as f:
        f.write(build(sani_chunk(), reader_chunk()))


def aot():
    """An AOT build: the entry point holds nothing, another module the compiled image."""
    return binary([("/$bunfs/root/cli", ""), ("/$bunfs/root/image", "BUNAOT01 fixture")])


def wrapped(extra):
    return sani_chunk(extra=extra)


CASES = [
    # name, binary, the walk read as WALK (and M read as the index)
    ("good", build(sani_chunk(), reader_chunk()), True),
    ("wrapped", build(sani_chunk(wrap=("function outer(){let M=(n,e)=>n[e+1];", "return adt}")), reader_chunk()), False),
    ("block", build(sani_chunk(wrap=("if(!0){", "}")), reader_chunk()), False),
    ("let", build(wrapped("function q(){let M=1;return M}"), reader_chunk()), False),
    ("const", build(wrapped("function q(){const x=1,M=2;return M}"), reader_chunk()), False),
    ("var", build(wrapped("function q(){var M;return 1}"), reader_chunk()), False),
    ("function", build(wrapped("function q(){function M(){}return 1}"), reader_chunk()), False),
    ("class", build(wrapped("function q(){class M{}return 1}"), reader_chunk()), False),
    ("param", build(wrapped("function q(n,M){return 1}"), reader_chunk()), False),
    ("arrow", build(wrapped("let q=M=>1;"), reader_chunk()), False),
    ("arrow-list", build(wrapped("let q=(n,M)=>1;"), reader_chunk()), False),
    ("catch", build(wrapped("try{q()}catch(M){}"), reader_chunk()), False),
    ("rest", build(wrapped("function q(...M){return 1}"), reader_chunk()), False),
    ("destructure", build(wrapped("function q(){let{a:x,M}=n;return x}"), reader_chunk()), False),
    ("other-exporter", build(sani_chunk(), reader_chunk(body="export function M(r,t){return r[t+1]}", tail="\n"),
                             decoy=reader_chunk()), False),
    ("path-not-in-graph", build(sani_chunk(reader_path="/$bunfs/root/chunk-none0001.js"), decoy=reader_chunk()), False),
    ("exporter-var", build(sani_chunk(), reader_chunk(body=READER_FN + "var M;")), False),
    ("exporter-block", build(sani_chunk(), reader_chunk(body="{" + READER_FN + "}")), False),
    ("exporter-not-reader", build(sani_chunk(), reader_chunk(
        body=READER_FN.replace("let n=r[t];", "let n=r[t+1];"))), False),
    ("no-graph", build(sani_chunk(), reader_chunk(), graph=False), False),
]


def links(tmp):
    """[(name, argv, env, exit, text in the output)]: the ways a version is named through links."""
    good = next(data for _, data, ok in CASES if ok)
    home = os.path.join(tmp, "links")
    versions, bindir = os.path.join(home, "versions"), os.path.join(home, "bin")
    app = os.path.join(versions, "bundles", "9.9.50@0a1b2c3d4e5f.00000000", "claude.app", "Contents", "MacOS")
    os.makedirs(app)
    os.makedirs(bindir)
    with open(os.path.join(app, "claude"), "wb") as f:
        f.write(good)
    os.chmod(os.path.join(app, "claude"), 0o755)
    version = os.path.join(versions, "9.9.50")
    os.symlink(os.path.relpath(os.path.join(app, "claude"), versions), version)
    os.symlink(version, os.path.join(bindir, "claude"))
    named = os.path.join(home, "current")      # a name that is no version, onto a file that has one
    with open(os.path.join(home, "9.9.51"), "wb") as f:
        f.write(good)
    os.symlink("9.9.51", named)
    odd = os.path.join(home, "\uff19.9.50")    # a fullwidth 9
    os.symlink(os.path.join(app, "claude"), odd)
    loop = os.path.join(home, "loop")
    os.symlink("loop", loop)
    env = dict(os.environ, HOME=home)          # no ~/.local/share/claude/versions there
    path = dict(env, PATH=bindir)
    return [
        ("link-into-app", ["--claude", version], env, 0, "respawn-keepset: PASS (1 checked: 9.9.50)"),
        ("link-to-link-into-app", ["--claude", os.path.join(bindir, "claude")], env, 0, "respawn-keepset: PASS (1 checked: 9.9.50)"),
        ("path-into-app", [], path, 0, "respawn-keepset: PASS (1 checked: 9.9.50)"),
        ("link-to-version", ["--claude", named], env, 0, "respawn-keepset: PASS (1 checked: 9.9.51)"),
        ("app-file-itself", ["--claude", os.path.join(app, "claude")], env, 2, "is a version (x.y.z)"),
        ("odd-digits-into-app", ["--claude", odd], env, 2, "is a version (x.y.z)"),
        ("link-loop", ["--claude", loop], env, 2, "is a version (x.y.z)"),
    ]


def rule(tmp):
    """[(name, versions in the order given, more argv, exit, lines wanted, texts refused)] and the
    folder of the tool's copy: which versions count, by a table that lists 2.1.333 and 2.1.337."""
    root = os.path.join(tmp, "rule")
    for rel in ("tools/respawn-keepset", rk.TABLE):
        os.makedirs(os.path.dirname(os.path.join(root, rel)), exist_ok=True)
        shutil.copy(os.path.join(REPO, rel), os.path.join(root, rel))
    table = os.path.join(root, rk.TABLE)
    with open(table, encoding="utf-8") as f:
        t = f.read()
    t, n = re.subn(r"^our @KEEPSET_CHECKED = qw\([^)]*\);", "our @KEEPSET_CHECKED = qw(2.1.333 2.1.337);", t, flags=re.M)
    if n != 1:
        sys.exit("tests/keepset: restart.pm has no single @KEEPSET_CHECKED")
    with open(table, "w", encoding="utf-8") as f:
        f.write(t)
    good = build(sani_chunk(), reader_chunk())
    lit = 'new Set(["'
    differs = build(sani_chunk().replace(lit, lit + '--planted","', 1), reader_chunk())
    if differs == good:
        sys.exit("tests/keepset: no Set to plant on")
    bins = os.path.join(root, "bins")
    os.mkdir(bins)
    for v, data in (("2.1.99", differs), ("2.1.325", differs), ("2.1.326", good), ("2.1.337", good), ("2.1.350", differs),
                    ("2.1.351", good), ("2.1.357", aot()), ("2.1.358", aot())):
        with open(os.path.join(bins, v), "wb") as f:
            f.write(data)
    none = "KEEPSET nothing to compare: no version listed in @KEEPSET_CHECKED and none newer than 2.1.337 could be read ("
    older = "{}: older than 2.1.337 and not listed"
    image = "{}: an AOT build"
    end = "); a listed version is needed: 2.1.333 2.1.337"
    note = "KEEPSET {}: differs from the table (an older version not listed; not a finding)"
    planted = "KEEPSET {} val: --planted in Claude Code, not in the table"
    line = "KEEPSET nothing to compare"
    return root, bins, [
        ("older-beside-listed", ["2.1.325", "2.1.337"], [], 0, [note.format("2.1.325")], [line, "--planted"]),
        ("older-beside-aot", ["2.1.325", "2.1.357", "2.1.358"], [], 1,
         [note.format("2.1.325"), none + "; ".join([older.format("2.1.325"), image.format("2.1.357"), image.format("2.1.358")]) + end],
         ["--planted", "PASS"]),
        ("older-alone", ["2.1.325"], [], 1, [none + older.format("2.1.325") + end], ["--planted", "PASS"]),
        ("older-that-matches", ["2.1.326"], ["--record"], 1, [none + older.format("2.1.326") + end], ["PASS", "@KEEPSET_CHECKED = "]),
        ("aot-alone", ["2.1.358", "2.1.357"], ["--record"], 1,
         [none + image.format("2.1.357") + "; " + image.format("2.1.358") + end], ["PASS", "@KEEPSET_CHECKED = "]),
        ("newer-differs", ["2.1.350"], [], 1, [planted.format("2.1.350")], [line, "PASS"]),
        ("newest-given-first", ["2.1.350", "2.1.99", "2.1.337"], [], 1,
         [planted.format("2.1.350"), note.format("2.1.99")], [line, "PASS", planted.format("2.1.99")]),
        ("newest-matches-given-first", ["2.1.351", "2.1.325"], [], 0, [note.format("2.1.325")], [line, "--planted"]),
    ]


def main():
    tmp = tempfile.mkdtemp(prefix="keepset-tests-")
    fails = []
    try:
        for i, (name, data, good) in enumerate(CASES):
            d = os.path.join(tmp, name)
            os.mkdir(d)
            path = os.path.join(d, "9.9.{}".format(i))
            with open(path, "wb") as f:
                f.write(data)
            walk, _, err = rk.sanitizer(path)
            p = subprocess.run([sys.executable, TOOL, "--claude", path], cwd=REPO,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
            out = p.stdout
            if good:
                ok = walk == rk.WALK and err is None and p.returncode == 0 and "respawn-keepset: PASS" in out
            else:
                ok = (walk != rk.WALK and p.returncode == 1
                      and "walk differs from the one respawn_drops follows" in out)
            print("{} {}: {}".format("ok" if ok else "not ok", name,
                                     "exit {}, {}".format(p.returncode, out.strip().splitlines()[-1] if out.strip() else "no output")))
            if not ok:
                fails.append(name)
        named = links(tmp)
        for name, argv, env, code, text in named:
            p = subprocess.run([sys.executable, TOOL] + argv, cwd=REPO, env=env,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
            out = p.stdout.strip()
            ok = p.returncode == code and text in out
            print("{} {}: exit {}, {}".format("ok" if ok else "not ok", name, p.returncode,
                                              out.splitlines()[-1] if out else "no output"))
            if not ok:
                fails.append(name)
        root, bins, rules = rule(tmp)
        with open(os.path.join(root, rk.TABLE), "rb") as f:
            table = f.read()
        for name, versions, more, code, wanted, refused in rules:
            p = subprocess.run([sys.executable, os.path.join(root, "tools", "respawn-keepset")]
                               + [a for v in versions for a in ("--claude", os.path.join(bins, v))] + more, cwd=root,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, universal_newlines=True)
            lines = p.stdout.splitlines()
            with open(os.path.join(root, rk.TABLE), "rb") as f:
                same = f.read() == table
            ok = (p.returncode == code and same and all(lines.count(w) == 1 for w in wanted)
                  and not any(r in p.stdout for r in refused))
            print("{} {}: exit {}, {}".format("ok" if ok else "not ok", name, p.returncode, lines[-1] if lines else "no output"))
            if not ok:
                fails.append(name)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("KEEPSET-TESTS: {} ({} cases{})".format("FAIL" if fails else "PASS", len(CASES) + len(named) + len(rules),
                                                  ", failed: " + " ".join(fails) if fails else ""))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
