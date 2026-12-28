"""Helper line citations in a contract's prose (CITE): one rule for tests/contract/cli.json,
env.json, files.json and platform.json (tools/contract-cli, contract-env, contract-files,
contract-platform; standard library only). tools/regex-spans-gen holds
tests/vectors/regex-spans/README.md to the same rule in Perl.

A citation is a file name, a colon, then lines or ranges joined by `,`, `, :` or
` and :` (`util.pm:604,606`, `reconcile.pm:383, :431`, `sweep.pm:18 and :37`); a number that runs
on into a word, a `'s` or a version (`, 0.1.11's ...`) is no line of it. The file is read as the
repository path itself when the name holds a `/` and names a file of the checkout
(`plugin/helper/lib/lock.pm`, `./plugin/helper/lib/lock.pm`, `src/recorder.pl`), else as
plugin/helper/<name>, plugin/helper/lib/<name> or plugin/helper/cmd/<name>, the first that exists
(`util.pm` is lib/util.pm, `skills/util.pm` lib/skills/util.pm, `main.pl` main.pl, `hook.pl`
cmd/hook.pl), else the one helper file whose path ends in /<name> (`wait.pm` is
lib/skills/wait.pm); a .pm or .pl name none of those holds fails (CITE NOFILE), and a name two
helper files end in (`export.pm`) is reported: write it with its folder (`watch/export.pm`). A
name that is no .pm or .pl is the file it names with its folder, else the one file under plugin/
or src/ whose path ends in /<name> (`restart.ts` is plugin/hooks/lib/restart.ts, `launcher.tmpl`
src/launcher.tmpl): the mod's code, its generated spec and the launcher template are read like
the helper's; a path written with its folder that names a file of the checkout is read whatever
its extension, or with none (FILE_PATH: `plugin/scripts/afk-compact-store:117-118`). A citation
of code (CODE_EXTS) whose name resolves to no file fails (CITE NOFILE: a file renamed or removed
leaves no citation unread), a line citation written another way (`util.pm line 999`,
`util.pm: 999`, `util.pm, line 999`, `util.pm (line 999)`, `line 999 of util.pm`, `util.pm#L999`,
`util.pm:L999`) fails (CITE FORM), and any other name that resolves to no file (a probe run's
output, a Claude Code doc page) is an outside document, not read. A bare
`:N` (after a space, `(`, `[`, `,`, `;` or a backquote: `the default at :31`) is read against the
nearest file citation before it in the same text, of any file (FILE_ANY: `dispatch.pl:26, the
default at :31` is dispatch.pl:31; `restart.ts:469 and :648` is restart.ts:648; after an outside
document's citation it is not read); one that follows no file citation in its text names no file and is reported (CITE
BARE): write the file name.

A citation is held by the object whose text it is in, not by its neighbours. Its holder is the
nearest object around the text (the text's own object first) that pins lines itself, has a `src`
of its own (an exit code's or stdin's src without an anchor), is an element of a list (a flag,
reply, hole, entry, site, ...), is a value of a map of objects (each exit code, hook verb or enum
of a map is a unit of its own) or is the contract's unit (an item, rule, port fix, entry,
subcommand or variable; a top-level section that is no list or map of those is one unit). An
object pins lines itself with a {src, anchor} pair, an {at, has} pair, a citation field its tool
checks against the code (a reply's sites, a flag's pattern_src, ...), a list or object of bare
{src, anchor} / {at, has} pins (an entry's `also`, its `removers_src`), or its own `cites` list
[{at, has}]. The citation must name exactly a line or range that its holder pins: those fields of
the holder and of the objects inside it that are no holder themselves (the scope stops at each
inner holder: a flag's form, an enum, an exit code, a list element hold their own), or an entry of
the holder's own `cites` (or of such an inner object's). Each `cites` entry holds
its texts (every range holds one of them, every text is in one of the ranges), a range a-b holds
its first text on line a and its last text, a second one, on line b and nowhere else in the range
(so neither end of a range can slide), the list is sorted by at, and each range is needed: some
citation its holder holds names it and no other pin of the holder holds it (CITE UNUSED
otherwise). A top-level text (`about`) is held by the contract's own top-level `cites`, which holds
nothing else. So a cited line is held by text the contract
pins next to the prose that cites it, and a line that moves fails at that pin instead of going
stale in prose. A citation right after another version's possessive (`BASELINE's`, `0.1.11's`,
`v0.1.11's`) is not read; the plugin's own version (`0.1.18's` while plugin.json says 0.1.18) is no
other version, so it is read. A commit's possessive (`651c10b1's`) exempts nothing: write the
version.

The module also holds the contracts' shared top-level rule (TOP, top_problems): a top-level key
that is none of a contract's TOP_KEYS (a stray `"subcommands.planted"` written last, where a
--write form keeps unknown keys) is reported in every contract.

And the contracts' brand rule (BRAND): tools/check's BT-02 renames the plugin (brand.json's name) in
a copy of the tree and runs every contract check there, so no contract names the plugin, or a name
made from it, literally. A contract writes {{brand}} for the plugin's name
(`plugin/scripts/{{brand}}-store:117-118`), {{brand_re}} for that name as a regular expression
(re.escape: files.json's token `brand`) and {{BRAND}} for it upper-cased with `-` as `_` (the
launcher's `{{BRAND}}_LAUNCH`, tools/build launch_env). A tool fills them from brand.json when it
reads its contract (expand_brand), so every rule above reads the filled names, and a --write form
that merges what the source gives writes them back (neutral_brand). The name written in a contract
any other way (any case, `-`, `_` or an escaped `\\-` between its parts) is reported (BRAND,
brand_problems), so a contract that passes on the tree passes in the renamed copy. The build's own
tokens (`{{plugin}}` in a src/ template a contract quotes) are no brand token: they are not filled.
"""
import json, os, re

_NUM = r"[0-9]+(?:-[0-9]+)?(?![\w'-]|\.[0-9])"
CITE = re.compile(r"(?<![\w./-])(?:\.\.?/)*((?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_-]+\.p[lm]):(" + _NUM +
                  r"(?:(?:,[ ]?:?|[ ]and[ ]:)" + _NUM + r")*)")
CITE_RANGE = re.compile(r"([0-9]+)(?:-([0-9]+))?")
_LIST = _NUM + r"(?:(?:,[ ]?:?|[ ]and[ ]:)" + _NUM + r")*"
# a file citation of any file (`restart.ts:469 and :648`, `spec.gen.ts:488-500`): a bare `:N`
# after it is that file's line, so it is read only when that file is a helper file CITE reads
FILE_ANY = re.compile(r"(?<![\w./-])(?:\.\.?/)*((?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_.-]*[A-Za-z0-9_-]\.[A-Za-z][A-Za-z0-9]*):(" +
                      _LIST + r")")
# a file citation of a path written with its folder, of a file with no extension too
# (`plugin/scripts/afk-compact-store:117-118`): read only when the path names a file of the checkout
FILE_PATH = re.compile(r"(?<![\w./-])(?:\.\.?/)*((?:[A-Za-z0-9_.-]+/)+[A-Za-z0-9_-][A-Za-z0-9_.-]*):(" + _LIST + r")")
# a bare `:N` (`the default at :31`, `(:84)`): after a space, `(`, `[`, `,`, `;` or a backquote
BARE = re.compile(r"(?:(?<=[\s(\[,;`])|\A):(" + _LIST + r")")
# another version's lines, not checked: `BASELINE's measure.pm:178`, `0.1.11's lock.pm:44`,
# `v0.1.11's ...` right before the file name (a commit's possessive is no version: write the version)
CITE_PAST = re.compile(r"(?:\bBASELINE|\bv?([0-9]+\.[0-9]+\.[0-9]+))'s $")
HELPER_DIRS = ("plugin/helper/", "plugin/helper/lib/", "plugin/helper/cmd/")
# the repository's own code a contract cites besides the helper: the mod and its generated spec
# (plugin/hooks/lib/*.ts, spec.gen.ts), the launcher template (src/launcher.tmpl); a bare name is
# the one file under these folders whose path ends in /<name>
CODE_DIRS = ("plugin", "src")
# a citation of a file with one of these extensions names code of the checkout, so a name that
# resolves to no file is reported (CITE NOFILE); any other name (a probe run's output, a Claude Code
# doc page: `go.md:69`, `git-bash/facts.txt:51-56`) that resolves to no file is an outside
# document and is not read
CODE_EXTS = ("pm", "pl", "ts", "js", "mjs", "cjs", "tmpl", "sh", "ps1", "py", "rs")
# another spelling of a line citation: not read, so it is reported (CITE FORM): write `util.pm:999`.
# After the file name (a closing backquote may come first): `: 999`, `:L999`, `#L999`, ` line 999`,
# ` lines 3-4`, `, line 999`, ` (line 999)`, ` L999`, ` l. 999`; or before it: `line 999 of util.pm`,
# `lines 3-4 in util.pm`
_FORM_FILE = r"((?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_.-]*[A-Za-z0-9_-]\.(?:" + "|".join(CODE_EXTS) + r"))"
_FORM_NUM = r"([0-9]+(?:-[0-9]+)?)(?![\w'-]|\.[0-9])"
FORM = re.compile(r"(?<![\w./-])(?:\.\.?/)*" + _FORM_FILE + r"`?(?::[ \t]+|:L|#L|[ \t]*,?[ \t]*\(?[ \t]*"
                  r"(?:lines?[ \t]+|l\.[ \t]*|L(?=[0-9])))" + _FORM_NUM +
                  r"|\b[Ll]ines?[ \t]+" + _FORM_NUM + r"[ \t]+(?:of|in)[ \t]+`?(?:\.\.?/)*" + _FORM_FILE + r"(?![\w/])")
PLUGIN_JSON = "plugin/.claude-plugin/plugin.json"
LINES = re.compile(r"\A[0-9]+(?:-[0-9]+)?(?:,[0-9]+(?:-[0-9]+)?)*\Z")
PIN_FIELDS = ("src", "anchor", "at", "has")


_VERSION = {}


def own_version(root, _cache=_VERSION):
    """The plugin's own version (plugin.json), or None where the checkout has none."""
    if root not in _cache:
        v = None
        try:
            with open(os.path.join(root, *PLUGIN_JSON.split("/")), encoding="utf-8") as f:
                v = json.load(f).get("version")
        except (OSError, ValueError, AttributeError):
            v = None
        _cache[root] = v if isinstance(v, str) else None
    return _cache[root]


_FILES = {}     # root -> the helper's .pm and .pl files, read once per check (reset())
_CODE = {}      # root -> the files under CODE_DIRS, read once per check (reset())


def reset():
    """Forget the helper file lists read so far (a check run starts with reset(), so a tree that
    changed since an earlier run in the same process is read again)."""
    _FILES.clear()
    _CODE.clear()
    _VERSION.clear()


BRAND_JSON = "brand.json"


def brand_name(root):
    """The plugin's name: brand.json's name (the one BT-02's renamed copy changes)."""
    with open(os.path.join(root, BRAND_JSON), encoding="utf-8") as f:
        name = json.load(f).get("name")
    if not isinstance(name, str) or not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._-]*", name):
        raise ValueError("{} has no plugin name: {!r}".format(BRAND_JSON, name))
    return name


def brand_fills(root):
    """(token, text) for each brand token, the text as it is written inside a JSON string."""
    name = brand_name(root)
    return [("{{brand_re}}", json.dumps(re.escape(name))[1:-1]),
            ("{{BRAND}}", json.dumps(name.upper().replace("-", "_"))[1:-1]),
            ("{{brand}}", json.dumps(name)[1:-1])]


def expand_brand(root, raw):
    """A contract's JSON text with its brand tokens filled from brand.json."""
    for tok, text in brand_fills(root):
        raw = raw.replace(tok, text)
    return raw


def _bounded(text, flags=0):
    return re.compile(r"(?<![A-Za-z0-9])" + re.escape(text) + r"(?![A-Za-z0-9])", flags)


def neutral_brand(root, text):
    """A --write form's JSON text with the names {{BRAND}} and {{brand}} fill written back as the
    tokens (a whole name only: not inside a longer word)."""
    fills = dict(brand_fills(root))
    for tok in ("{{BRAND}}", "{{brand}}"):
        text = _bounded(fills[tok]).sub(lambda m, t=tok: t, text)
    return text


def brand_problems(root, rel, raw):
    """BRAND lines: each line of a contract's JSON text that names the plugin literally (any case;
    `-`, `_` or an escaped `-` between the parts of its name) instead of by a brand token."""
    parts = [p for p in re.split(r"[-_]", brand_name(root)) if p]
    pat = re.compile(r"(?<![A-Za-z0-9])" + r"(?:\\*[-_])".join(re.escape(p) for p in parts) + r"(?![A-Za-z0-9])",
                     re.I)
    out = []
    for no, line in enumerate(raw.splitlines(), 1):
        for m in pat.finditer(line):
            out.append("BRAND {}:{}: `{}` names the plugin ({}'s name) literally: write {{{{brand}}}}, "
                       "{{{{brand_re}}}} or {{{{BRAND}}}}".format(rel, no, m.group(0), BRAND_JSON))
    return out


def helper_files(root, name, _files=_FILES):
    """Every repo path a cited file name can mean: [the file] when the name resolves (see the
    module docstring), every helper file whose path ends in /<name> when several do (an ambiguous
    name), [] when none does."""
    if "/" in name and os.path.isfile(os.path.join(root, *name.split("/"))):
        return [name]
    for d in HELPER_DIRS:
        if os.path.isfile(os.path.join(root, *(d + name).split("/"))):
            return [d + name]
    if root not in _files:
        got = []
        for dp, dns, fns in os.walk(os.path.join(root, "plugin", "helper")):
            dns.sort()
            rel = os.path.relpath(dp, root).replace(os.sep, "/")
            got += [rel + "/" + f for f in sorted(fns) if f.endswith((".pm", ".pl"))]
        _files[root] = got
    return [f for f in _files[root] if f.endswith("/" + name)]


def repo_files(root, name, _code=_CODE):
    """Every repo path a cited file name can mean: helper_files for a .pm or .pl name; else [the
    file] when the name holds a `/` and names a file of the checkout (after any `./`), else every
    file under CODE_DIRS whose path ends in /<name> ([] when none does)."""
    if name.endswith((".pm", ".pl")):
        return helper_files(root, name)
    rel = re.sub(r"\A(?:\.\.?/)+", "", name)
    if "/" in rel and os.path.isfile(os.path.join(root, *rel.split("/"))):
        return [rel]
    if root not in _code:
        got = []
        for top in CODE_DIRS:
            for dp, dns, fns in os.walk(os.path.join(root, top)):
                dns[:] = sorted(d for d in dns if d not in ("node_modules", ".git"))
                r = os.path.relpath(dp, root).replace(os.sep, "/")
                got += [r + "/" + f for f in sorted(fns)]
        _code[root] = got
    return [f for f in _code[root] if f.endswith("/" + rel)]


def _kind(name):
    """How a problem names the files a name can mean."""
    return "helper files" if name.endswith((".pm", ".pl")) else "files"


def is_code(name):
    """Whether a cited name is code of the checkout by its extension (CODE_EXTS)."""
    return name.rpartition(".")[2] in CODE_EXTS


def helper_file(root, name):
    """The repo path of a cited file name, or None (no file, or two that end in it)."""
    hits = helper_files(root, name)
    return hits[0] if len(hits) == 1 else None


def is_past(root, before):
    """Whether the text right before a citation is another version's possessive (CITE_PAST)."""
    m = CITE_PAST.search(before)
    return bool(m) and not (m.group(1) is not None and m.group(1) == own_version(root))


def file_citations(s, root=None):
    """The file citations of a text, by start: each FILE_ANY match (a name with an extension, any
    file), and each FILE_PATH match (a path with its folder, with no extension too) that names a file
    of the checkout at root and starts where no FILE_ANY match does."""
    out = list(FILE_ANY.finditer(s))
    if root is not None:
        starts = {m.start() for m in out}
        for m in FILE_PATH.finditer(s):
            rel = re.sub(r"\A(?:\.\.?/)+", "", m.group(1))
            if m.start() not in starts and not any(a.start() <= m.start() < a.end() for a in out) and \
                    os.path.isfile(os.path.join(root, *rel.split("/"))):
                out.append(m)
        out.sort(key=lambda m: m.start())
    return out


def _bare(s, root=None):
    """[(bare match, the file citation before it in s, or None)]: each bare `:N` of a text (BARE,
    not inside a file citation) with the nearest file citation (file_citations, any file) that ends
    before it."""
    files = file_citations(s, root)
    spans = [(m.start(), m.end()) for m in files]
    out = []
    for b in BARE.finditer(s):
        if any(a <= b.start() < e for a, e in spans):
            continue
        prev = [m for m in files if m.end() <= b.start()]
        out.append((b, prev[-1] if prev else None))
    return out


def citations(root, s):
    """[(name, file, (a, b), text, shown)]: each line or range a text cites, its file resolved
    (repo_files: a helper file, the mod's code, the launcher template, any file of the checkout
    named with its folder); past versions' citations, names that resolve to no file or to several
    (nofile_problems, ambiguous report those) left out. A bare `:N` is read against the nearest
    file citation before it in the text, when that one is read (a file of the checkout, not
    another version's); shown is how a problem names the citation."""
    out = []
    read = {}       # start of a file citation -> its file, for the bare `:N` after it
    for m in file_citations(s, root):
        if is_past(root, s[max(0, m.start() - 48):m.start()]):
            continue
        hits = repo_files(root, m.group(1))
        if len(hits) != 1:
            continue
        f = hits[0]
        read[m.start()] = (m.group(1), f)
        for r in CITE_RANGE.finditer(m.group(2)):
            out.append((m.group(1), f, (int(r.group(1)), int(r.group(2) or r.group(1))), r.group(0),
                        "{}:{}".format(m.group(1), r.group(0))))
    for b, prev in _bare(s, root):
        # the file citation before it must be one citations read (a file it resolved)
        if prev is None or prev.start() not in read:
            continue
        name, f = read[prev.start()]
        for r in CITE_RANGE.finditer(b.group(1)):
            out.append((name, f, (int(r.group(1)), int(r.group(2) or r.group(1))), r.group(0),
                        ":{} (read as {}:{}, after {})".format(r.group(0), name, r.group(0), prev.group(0))))
    return out


def bare_problems(s, root=None):
    """[raw]: each bare `:N` of a text that follows no file citation in it (CITE BARE): it names no
    file, so write the file name."""
    return [b.group(1) for b, prev in _bare(s, root) if prev is None]


def at_ranges(at):
    """(file, [(a, b)]) of a `<file>:<lines>` string (`lib/x.pm:3,5-7`), or (None, [])."""
    if not isinstance(at, str):
        return None, []
    f, _, lines = at.rpartition(":")
    if not f or not LINES.match(lines):
        return None, []
    out = []
    for part in lines.split(","):
        a, _, b = part.partition("-")
        out.append((int(a), int(b or a)))
    return f, out


def held(x, keys=(), out=None):
    """{file: {(a, b)}}: the lines every anchored entry below x holds: every {src, anchor} pair and
    {at, has} entry, and the values (a `<file>:<lines>` string or a list of them) of the citation
    fields `keys` the tool checks against the code (tools/contract-platform: an item's src)."""
    out = {} if out is None else out

    def add(at):
        f, rs = at_ranges(at)
        if f:
            out.setdefault(f, set()).update(rs)

    if isinstance(x, dict):
        if isinstance(x.get("src"), str) and "anchor" in x:
            add(x["src"])
        if isinstance(x.get("at"), str) and "has" in x:
            add(x["at"])
        for k, v in x.items():
            if k in keys:
                for at in (v if isinstance(v, list) else [v]):
                    add(at)
            held(v, keys, out)
    elif isinstance(x, list):
        for v in x:
            held(v, keys, out)
    return out


def prose(x, skip=(), path=""):
    """(field path, text) of every string below x, the fields in skip (and their values) left out."""
    if isinstance(x, str):
        yield path, x
    elif isinstance(x, dict):
        for k in sorted(x):
            if k in skip:
                continue
            yield from prose(x[k], skip, (path + "." if path else "") + k)
    elif isinstance(x, list):
        for i, v in enumerate(x):
            yield from prose(v, skip, "{}[{}]".format(path, i))


def _where(unit, path):
    """`<unit> <field path>` (`probes[0] question` for an element of a section that is a list), or the
    unit alone for a top-level text."""
    if path.startswith("["):
        i = path.find("]") + 1
        unit, path = unit + path[:i], path[i:].lstrip(".")
    return "{} {}".format(unit, path) if path else unit


def ambiguous(root, s):
    """[(name, [files])]: the citations in a text whose bare name several helper files end in
    (`export.pm`: lib/skills/export.pm and lib/watch/export.pm), past versions' left out; such a
    citation reads no file, so it is reported: write the name with its folder."""
    out = []
    for m in file_citations(s, root):
        if is_past(root, s[max(0, m.start() - 48):m.start()]):
            continue
        hits = repo_files(root, m.group(1))
        if len(hits) > 1:
            out.append((m.group(1), hits))
    return out


def nofile_problems(root, where, s):
    """CITE NOFILE and CITE FORM lines of one text: each citation of code (CODE_EXTS: a .pm, .pl,
    .ts, .tmpl, ...) whose name resolves to no file of the checkout (a file renamed or removed
    would leave its citations unread), past versions' left out; and each line citation written
    another way (`util.pm line 999`, `util.pm: 999`), which is not read."""
    out = []
    for m in FILE_ANY.finditer(s):
        if is_past(root, s[max(0, m.start() - 48):m.start()]) or not is_code(m.group(1)):
            continue
        if not repo_files(root, m.group(1)):
            out.append("CITE NOFILE {}: {}:{} names no file of the checkout ({}); write the path it has now, or "
                       "the version's possessive for another version's line".format(
                           where, m.group(1), m.group(2),
                           "a helper file is plugin/helper/<name>, lib/<name>, cmd/<name> or the one helper file "
                           "ending in /<name>" if m.group(1).endswith((".pm", ".pl")) else
                           "a name is the file it names with its folder, or the one file under {} ending in "
                           "/<name>".format(" and ".join(d + "/" for d in CODE_DIRS))))
    for m in FORM.finditer(s):
        name, lines = (m.group(1), m.group(2)) if m.group(1) else (m.group(4), m.group(3))
        at = m.start() if m.group(1) else m.start(4)
        if is_past(root, s[max(0, at - 48):at]):
            continue
        out.append("CITE FORM {}: {!r} is a line citation in a form that is not read; write {}:{}".format(
            where, m.group(0), name, lines))
    return out


def problems(root, unit, texts, have, what="the unit's anchored lines",
             hint="cite a line one of its {src, anchor} pairs holds, or add one"):
    """CITE lines: each citation in texts [(field path, text)] that names no line or range of have
    ({file: {(a, b)}}), and each whose name is ambiguous."""
    out = []
    texts = list(texts)
    for path, s in texts:
        for name, hits in ambiguous(root, s):
            out.append("CITE {}: {} is the name of {} {} ({}); write it with its folder".format(
                _where(unit, path), name, len(hits), _kind(name), ", ".join(hits)))
    for path, s in texts:
        out += bare_text_problems(_where(unit, path), s, root)
        out += nofile_problems(root, _where(unit, path), s)
        for name, f, rng, raw, shown in citations(root, s):
            if rng not in have.get(f, ()):
                out.append("CITE {}: {} is no range of {} for {} ({})".format(
                    _where(unit, path), shown, what, f, hint))
    return out


def bare_text_problems(where, s, root=None):
    """CITE BARE lines of one text (bare_problems)."""
    return ["CITE BARE {}: :{} follows no file citation in its text, so it names no file; write the file name "
            "(`<file>:{}`)".format(where, raw, raw) for raw in bare_problems(s, root)]


def _read_lines(root, f, read=None):
    if read is not None:
        return read(root, f).splitlines()
    with open(os.path.join(root, *f.split("/")), encoding="utf-8", errors="surrogateescape") as fh:
        return fh.read().splitlines()


def check_at(root, ref, read=None):
    """None, or what is wrong with one {at: file:lines, has: [texts]} entry: the file exists,
    each line range is inside it, each range holds at least one of the texts, and each text is in
    one of the ranges (so a reference that drifts off its code fails)."""
    f, rs = at_ranges(ref.get("at"))
    if f is None:
        return "at is no <file>:<lines>"
    p = os.path.join(root, *f.split("/"))
    if not os.path.isfile(p):
        return "no file {}".format(f)
    text = _read_lines(root, f, read)
    n = len(text)
    found = set()
    for a, b in rs:
        part = "{}-{}".format(a, b) if b != a else str(a)
        if not 1 <= a <= b <= n:
            return "lines {} outside {} ({} lines)".format(part, f, n)
        chunk = "\n".join(text[a - 1:b])
        hit = {h for h in ref.get("has") or [] if h in chunk}
        if not hit:
            return "lines {} hold none of {}".format(part, ref.get("has"))
        found |= hit
    lost = [h for h in ref.get("has") or [] if h not in found]
    if lost:
        return "{} not in the lines cited".format(lost)
    return None


def range_ends(lines, a, b, first, last):
    """None, or why a range a-b of a file's lines (a list) does not pin both its ends: its first
    text starts on line a, and its last text (a second one; it may hold a newline) occurs once in
    the range and ends on line b."""
    chunk = "\n".join(lines[a - 1:b])
    head = len(lines[a - 1])
    if not any(m.start() <= head for m in re.finditer(re.escape(first), chunk)):
        return "line {} does not hold its first text {!r} (a range starts at the line its first text is on)".format(
            a, first)
    if last is None:
        return "a range holds a second text, its last line's (lines {}-{} end on {!r})".format(a, b, lines[b - 1])
    hits = [m for m in re.finditer(re.escape(last), chunk)]
    if len(hits) != 1 or "\n" in chunk[hits[0].end():]:
        return "its last text {!r} is not on line {} once and on no other line of the range (a range ends at the " \
               "line its last text is on; line {} is {!r})".format(last, b, b, lines[b - 1])
    return None


def _direct(d, keys, out, cites_out=None, owner=None):
    """Adds to out ({file: {(a, b)}}) the lines object d pins itself (the module docstring's pins),
    its own `cites` entries to cites_out ({(file, (a, b)): [owner ids]}) instead, when given;
    returns whether d pins any line."""
    got = [False]

    def add(at, to_cites=False):
        f, rs = at_ranges(at)
        if not f:
            return
        got[0] = True
        if to_cites and cites_out is not None:
            for r in rs:
                cites_out.setdefault((f, r), []).append(owner)
        else:
            out.setdefault(f, set()).update(rs)

    def pin(x):
        return isinstance(x, dict) and set(x) <= set(PIN_FIELDS) and \
            ((isinstance(x.get("src"), str) and "anchor" in x) or (isinstance(x.get("at"), str) and "has" in x))

    if isinstance(d.get("src"), str) and "anchor" in d:
        add(d["src"])
    if isinstance(d.get("at"), str) and "has" in d:
        add(d["at"])
    for k, v in d.items():
        if k in keys:
            for at in (v if isinstance(v, list) else [v]):
                add(at)
        elif k == "cites" and isinstance(v, list):
            for e in v:
                if isinstance(e, dict):
                    add(e.get("at"), True)
        elif pin(v):
            add(v.get("src") if "anchor" in v else v.get("at"))
        elif isinstance(v, (list, dict)) and v and all(pin(e) for e in (v.values() if isinstance(v, dict) else v)):
            for e in (v.values() if isinstance(v, dict) else v):
                add(e.get("src") if "anchor" in e else e.get("at"))
    return got[0]


def _map_of_units(x):
    """Whether x is a map of objects (cli.json's exits by code, a hook's verbs, enums): each of its
    values is a unit of its own, so each holds its own texts."""
    return isinstance(x, dict) and bool(x) and all(isinstance(v, dict) for v in x.values())


def _holds_self(x, keys, element=False, in_map=False):
    """Whether object x holds its own texts: it is a list element or a value of a map of units, it
    pins lines itself (_direct), or it describes code at a line of its own (a `src` string, as an
    exit code's or stdin's src without an anchor)."""
    return element or in_map or isinstance(x.get("src"), str) or _direct(x, keys, {})


def _scope(d, keys):
    """(pins {file: {(a, b)}}, cites {(file, (a, b)): [ids of the objects whose `cites` hold it]}) of
    holder d: its own and those of the objects inside it that are no holder themselves (no list
    element, no value of a map of units, no object that pins lines or has a src of its own): a
    holder's scope stops at each inner holder, which holds its own texts."""
    pins, cites = {}, {}

    def walk(x):
        _direct(x, keys, pins, cites, id(x))
        for v in x.values():
            if isinstance(v, dict) and not _holds_self(v, keys, in_map=_map_of_units(x)):
                walk(v)
    walk(d)
    return pins, cites


def _check_cites(root, where, lst, out):
    """CITE problems of one `cites` list (well formed, check_at, range ends, sorted, no twice)."""
    if not isinstance(lst, list):
        out.append("CITE {}: `cites` is a list of {{at, has}} entries".format(where))
        return
    seen = set()
    for i, e in enumerate(lst):
        if not isinstance(e, dict) or set(e) != {"at", "has"} or not isinstance(e["has"], list) or not e["has"] \
                or not all(isinstance(h, str) and h for h in e["has"]):
            out.append("CITE {} cites[{}]: each entry is {{at: <file>:<lines>, has: [texts]}}".format(where, i))
            continue
        f, rs = at_ranges(e["at"])
        why = None
        if f and os.path.isfile(os.path.join(root, *f.split("/"))):
            # both ends of each range first: a range that slid says which end moved
            body = _read_lines(root, f)
            for a, b in rs:
                if b != a and 1 <= a < b <= len(body):
                    why = why or range_ends(body, a, b, e["has"][0], e["has"][-1] if len(e["has"]) > 1 else None)
        why = why or check_at(root, e)
        if why:
            out.append("CITE {} cites {}: {}".format(where, e["at"], why))
        if e["at"] in seen:
            out.append("CITE {} cites {}: listed twice".format(where, e["at"]))
        seen.add(e["at"])
    ats = [e.get("at") for e in lst if isinstance(e, dict)]
    if ats != sorted(a for a in ats if isinstance(a, str)):
        out.append("CITE {}: `cites` entries are sorted by at".format(where))


def check_doc(root, doc, units, keys=(), skip=PIN_FIELDS, label="the contract"):
    """CITE problems of a whole contract: every citation in the prose of each unit [(name, value)]
    (every string but the fields in skip, keys and `cites`) is held by its holder (the module
    docstring); each `cites` list is well formed and each of its ranges is needed (CITE UNUSED
    otherwise). The contract's own top-level `cites` holds its top-level texts only."""
    reset()
    out = []
    lists = {}      # id(object) -> (where, its cites list), for UNUSED
    used = set()    # (id(owner), file, (a, b))
    leave = set(skip) | set(keys) | {"cites"}

    def text(name, path, s, holder, hpath):
        for nm, hits in ambiguous(root, s):
            out.append("CITE {}: {} is the name of {} {} ({}); write it with its folder".format(
                _where(name, path), nm, len(hits), _kind(nm), ", ".join(hits)))
        out.extend(bare_text_problems(_where(name, path), s, root))
        out.extend(nofile_problems(root, _where(name, path), s))
        cs = citations(root, s)
        if not cs:
            return
        # the contract itself holds only its top-level texts, by its own `cites`
        pins, cites = ({}, {}) if holder is doc else _scope(holder, keys)
        if holder is doc:
            _direct({"cites": doc.get("cites")} if isinstance(doc.get("cites"), list) else {}, (), {}, cites, id(doc))
        hname = "the contract" if holder is doc else _where(name, hpath) if hpath else name
        for nm, f, rng, raw, shown in cs:
            if rng in pins.get(f, ()):
                continue
            if (f, rng) in cites:
                for o in cites[(f, rng)]:
                    used.add((o, f, rng))
                continue
            out.append("CITE {}: {} is held by no {{src, anchor}} pair, checked citation or `cites` entry of {} "
                       "for {} (add {{\"at\": \"{}:{}\", \"has\": [a text of that line]}} to the `cites` of {})".format(
                           _where(name, path), shown, hname, f, f, raw, hname))

    def walk(name, x, path, holder, hpath, element, in_map=False):
        if isinstance(x, str):
            text(name, path, x, holder, hpath)
            return
        if isinstance(x, dict):
            if holder is None or element or in_map or (holder is not doc and _holds_self(x, keys)) or \
                    (holder is doc and not all(isinstance(v, str) for v in x.values())):
                holder, hpath = x, path
            if "cites" in x:
                _check_cites(root, _where(name, path) if path else name, x["cites"], out)
                if isinstance(x["cites"], list):
                    lists[id(x)] = (_where(name, path) if path else name, x["cites"])
            for k in sorted(x):
                if k in leave:
                    continue
                walk(name, x[k], (path + "." if path else "") + k, holder, hpath, False, _map_of_units(x))
        elif isinstance(x, list):
            for i, v in enumerate(x):
                walk(name, v, "{}[{}]".format(path, i), holder, hpath, True)

    if "cites" in doc:
        _check_cites(root, "the contract", doc["cites"], out)
        if isinstance(doc["cites"], list):
            lists[id(doc)] = ("the contract", doc["cites"])
    for name, u in units:
        # a unit that is an object holds its texts; a top-level text, list of texts or map of texts
        # (platform.json's tags) is held by the contract's own top-level `cites`, which holds nothing else
        texts = not isinstance(u, dict) or all(isinstance(v, str) for v in u.values())
        walk(name, u, "", doc if texts else None, "", False)
    for oid, (where, lst) in lists.items():
        for e in lst:
            if not isinstance(e, dict):
                continue
            f, rs = at_ranges(e.get("at"))
            for r in rs:
                if (oid, f, r) not in used:
                    out.append("CITE UNUSED {} cites {}: no citation it holds needs {}:{} (or another pin of it "
                               "holds that line)".format(where, e.get("at"), f,
                                                         "{}-{}".format(*r) if r[1] != r[0] else r[0]))
    return out


def units_of(doc, lists=(), maps=(), leave=("format", "cites")):
    """[(name, value)]: a contract's units. Each element of a top-level list in lists
    (`rules[<id>]`, the index where it has no id), each value of a top-level map in maps
    (`subcommands.<name>`), and each other top-level section whole; the sections in leave are
    no unit (a derived summary; the top-level `cites` list, which check_doc reads itself)."""
    out = []
    for k, v in doc.items():
        if k in leave:
            continue
        if k in lists and isinstance(v, list):
            for i, x in enumerate(v):
                xid = x.get("id") if isinstance(x, dict) else None
                out.append(("{}[{}]".format(k, xid if isinstance(xid, str) else i), x))
        elif k in maps and isinstance(v, dict):
            for n, x in v.items():
                out.append(("{}.{}".format(k, n), x))
        else:
            out.append((k, v))
    return out


# Per contract: (lists, maps, the sections that are no unit, the citation fields its tool checks)
CONTRACTS = {
    "tests/contract/cli.json": (("rules", "port_fixes", "settings_flags"), ("subcommands", "exit_codes"),
                                ("format", "cites"), ("sites", "pattern_src", "values_src", "known_src", "required_src",
                                                      "print", "mod")),
    "tests/contract/env.json": (("rules", "scan", "dynamic", "whole_env"), ("vars", "seams", "families"),
                                ("format", "cites"), ("also", "site")),
    "tests/contract/files.json": (("entries", "reads", "deviations"), ("tokens", "roots", "removals"),
                                  ("format", "cites", "summary"), ()),
    "tests/contract/platform.json": ((), (), ("format", "cites", "items"), ()),
}


# Per contract: its top-level keys (TOP): a key no tool reads (a stray `"subcommands.planted"`, a
# unit written back under its dotted name) is reported, wherever in the file it is
TOP_KEYS = {
    "tests/contract/cli.json": ("format", "about", "subcommand_count", "rules", "port_fixes", "exit_codes",
                                "settings_flags", "subcommands", "cites"),
    "tests/contract/env.json": ("format", "about", "scan", "rules", "seams", "families", "dynamic", "whole_env", "vars",
                                "cites"),
    "tests/contract/files.json": ("format", "about", "coverage", "pattern_form", "tokens", "roots", "entries", "reads",
                                  "deviations", "removals", "row_envelope", "lock_record", "summary", "cites"),
    "tests/contract/platform.json": ("format", "about", "plan", "tags", "test_kinds", "windows_runs", "probes", "items",
                                     "cites"),
}


def top_problems(rel, doc):
    """TOP lines: each top-level key of a contract that is none of its TOP_KEYS."""
    if not isinstance(doc, dict):
        return ["TOP {}: the contract is no JSON object".format(rel)]
    return ["TOP {}: no top-level key of {} (it has {})".format(k, rel.rsplit("/", 1)[-1], ", ".join(TOP_KEYS[rel]))
            for k in doc if k not in TOP_KEYS[rel]]


def contract_problems(root, rel, doc):
    """The shared problems of one contract file: TOP (top_problems), then CITE (CONTRACTS;
    platform.json's items are held to their own src by tools/contract-platform)."""
    lists, maps, leave, keys = CONTRACTS[rel]
    return top_problems(rel, doc) + check_doc(root, doc, units_of(doc, lists, maps, leave), keys, label=rel)
