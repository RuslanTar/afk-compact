"""tools/lib/callrec.py: call records. Python 3.9+, standard
library only, for macOS, Linux and Windows.

A call record is one helper call made through the launcher, self-contained enough to replay on
any machine: the call's arguments, stdin, environment, working folder, clock and test seams, the
files it could see before it (pre) and what it changed (post), its exit code and its output.
File bytes live once in a blob store (blobs/<sha256>). Paths are written with placeholders
($TMP, $HOME, $ROOT, $WATCH, $SID, ...), so nothing in a record names the machine it came from.
The format is in tests/golden/FORMAT.md; this module reads and writes it, and turns the
launcher's raw captures (src/recorder.pl) into records.

Byte strings in JSON: a JSON string when the bytes are valid UTF-8, else {"hex": "..."}.
"""
import hashlib, json, os, re

FORMAT = "store-call-record/1"
RAW_FORMAT = "store-raw-capture/1"
# Placeholder names, and the order they are tried in when two have the same value length.
NAMES = ("WATCH", "ROOT", "DISP", "HOME", "PLUGIN", "STAGE", "CASE", "FIX", "REPO", "CWD", "SYSTMP", "TMP", "TMPENC", "CCTMP",
         "SID", "CLAUDE_BIN", "TYPES", "LSTART1", "RUNNER_LSTART", "HOST")
# A session recording (the session recorder in a test build) names the folders its paths sit in
# (raw `map`); its record places them under the replay's own temp folder.
# SYSTMP is the session's TMPDIR.
SESSION_TREE = ("HOME", "ROOT", "WATCH", "DISP", "CWD", "SYSTMP")
# Placeholders whose values are not paths: substituted only where the whole value is a token of
# its own (never inside a longer word), and not inside blobs for the short ones.
TOKEN_NAMES = {"SID", "HOST", "LSTART1", "RUNNER_LSTART"}
# A load record's scope tag (lib/plugver.pm scope: 8 hex of the sha256 over the scope's kind and
# its folders) derived from this call's own paths: $SCOPE1, $SCOPE2, ... (vars {"sha8": parts}),
# a whole hex word wherever it shows; a replay computes each from its own paths (resolve_vars).
SCOPE_NAME = re.compile(r"\ASCOPE[0-9]+\Z")
# A gsd-scan.json cache's mark in the call's pre-state (gsd.pm _mark: the sha256 of the up to 256
# transcript bytes before the cached offset, which hold the case's $TMP paths): $MARK1, $MARK2,
# ... (vars {"window_sha256": {"file": <the transcript's recorded path>, "offset": N, "max": 256}}),
# a whole hex word wherever it shows; a replay computes each from the transcript it restores
# (window_vars), so the helper finds the cache valid where the recording did.
MARK_NAME = re.compile(r"\AMARK[0-9]+\Z")
# The plan id of a prune --apply that deleted files (skills/prune.pm: the first 12 hex of the
# sha256 over "<path>\t<bytes>\t<mtime>\n" of each file it deletes, sorted by path), which hashes
# the case's $TMP paths and the files' mtimes: $PLAN1 (vars {"plan_of": [<each deleted file's
# recorded path>]}) in the call's --plan argument and output; a replay computes it from the files
# as it restored them (plan_vars), so the helper takes the plan as the recorded call did, and a
# helper that hashes other bytes refuses it (plan-changed).
PLAN_NAME = re.compile(r"\APLAN[0-9]+\Z")
# Placeholders whose value a replay derives from its own inputs: no path, a whole hex word.
DERIVED_NAME = re.compile(r"\A(?:SCOPE|MARK|PLAN)[0-9]+\Z")
LOAD_NAME = re.compile(rb"/\.sessions/[^\0]*/[0-9]+_[0-9]+-[0-9]+_[^/_]+_([0-9a-f]{8})\.json\Z")
# TMPENC is $TMP as Claude Code names a project folder after a path (every byte other than a
# letter or digit becomes `-`); CCTMP is Claude Code's own temp folder, /private/tmp/claude-<uid>
# on macOS and /tmp/claude-<uid> elsewhere (jobrec.pm), which holds background-task output.
# Placeholders the replay must supply from its own machine (not derived from the record's tree).
EXTERNAL = ("PLUGIN", "STAGE", "REPO", "FIX", "CASE", "CLAUDE_BIN", "TYPES", "LSTART1", "RUNNER_LSTART", "HOST")
# What a record must never hold: absolute user and temp paths: the prefix and a
# name under it that ends where a path part ends (a regex alternation such as the spec's
# `(/private/tmp/claude-|...` names no folder). The prefix starts a path: no name byte before it,
# so a folder named home inside another path (`$TMP/home/.claude`, `lazy/home/.local`: the fake
# homes of the 0.1.11 cases) is no absolute user path, while `a:/home/x`, `d -> /Users/x` and
# `\/Users/x` still are.
USER_PATH = re.compile(rb"(?<![A-Za-z0-9._@+-])(?:/Users|/home|/var/folders|/private/tmp|/private/var)/[A-Za-z0-9._@+-]+"
                       rb"(?=/|\s|$|[\"'`,;:)\]}>])")
# The whole path a USER_PATH match starts (for the allow list of paths the repo itself names).
PATH_TOKEN = re.compile(rb"(?:/Users|/home|/var/folders|/private/tmp|/private/var)/[^\s\"'`,;)\]}>|\\]*")


def dash_encode(b):
    """A path as Claude Code names a project folder after it: every non-alphanumeric byte -> `-`."""
    return re.sub(rb"[^A-Za-z0-9]", b"-", b)


def cc_tmp(uid=None):
    """Claude Code's temp folder as the helper names it (jobrec.pm path_from_layout: /private/tmp
    on macOS, else /tmp, then claude-<uid>). uid: the uid the helper runs under, when it is not
    this process's (an MSYS helper on Windows: its MSYS uid, $^O msys, so /tmp/claude-<uid>).
    None on Windows without one (a native helper's rule is the port's to choose)."""
    import sys
    if uid is not None:
        return "/tmp/claude-{}".format(uid).encode()
    if os.name == "nt":
        return None
    return "{}/claude-{}".format("/private/tmp" if sys.platform == "darwin" else "/tmp", os.getuid()).encode()


def repo_literals(repo):
    """Every user-or-temp-looking path the repo's tracked text already names (fixture paths such
    as /Users/bob/k): a record that repeats one leaks nothing."""
    import subprocess
    out = set()
    r = subprocess.run(["git", "-C", repo, "ls-files", "-z"], capture_output=True)
    for rel in r.stdout.decode("utf-8", "surrogateescape").split("\0") if r.returncode == 0 else []:
        p = os.path.join(repo, rel)
        if not rel or not os.path.isfile(p) or os.path.getsize(p) > 8 << 20:
            continue
        with open(p, "rb") as f:
            data = f.read()
        if b"\0" in data:
            continue
        for m in PATH_TOKEN.finditer(data):
            t = m.group(0).replace(b"\\/", b"/")
            out.add(m.group(0))
            out.add(t)
            # the runner's own placeholders for the default session id (run.pl $SID, $SID8)
            out.add(t.replace(b"$SID8", b"11111111").replace(b"$SID", b"11111111-2222-4333-8444-555555555555"))
    return out


class RecordError(Exception):
    pass


# ---------------------------------------------------------------- byte strings

def bs_encode(b):
    """bytes -> JSON value: a string when b is valid UTF-8, else {"hex": ...}."""
    if isinstance(b, str):
        b = b.encode("utf-8", "surrogateescape")
    try:
        return b.decode("utf-8")
    except UnicodeDecodeError:
        return {"hex": b.hex()}


def bs_decode(v):
    """JSON value from bs_encode -> bytes."""
    if v is None:
        return None
    if isinstance(v, dict):
        if set(v) != {"hex"}:
            raise RecordError("byte string object without a hex key: {!r}".format(v))
        return bytes.fromhex(v["hex"])
    if isinstance(v, str):
        return v.encode("utf-8", "surrogatepass")
    raise RecordError("not a byte string: {!r}".format(v))


def sha256(b):
    return hashlib.sha256(b).hexdigest()


# ---------------------------------------------------------------- placeholders

class Placeholders:
    """Substitutes placeholder values in byte strings, reversibly.

    encode() writes `$NAME` where a value stood (the longest value first; a value matches only
    where the next byte cannot continue a path or a word, and a token-only value also only where
    the byte before cannot). A literal `$` run that already stands right before a placeholder
    name or a value is doubled, so decode() can tell the two apart: before a name, an odd run of
    `$` is (run-1)/2 literal `$` plus the placeholder, an even run is run/2 literal `$` plus the
    name as text. Nothing else changes.
    values: {name: bytes}; aliases: {name: [bytes]} also encode to $name (decode gives the value).
    """

    def __init__(self, values, aliases=None, tokens_only=()):
        self.values = {n: v for n, v in values.items() if v}
        self.aliases = {n: list(al) for n, al in (aliases or {}).items()}
        pairs = [(v, n) for n, v in self.values.items()]
        for n, al in (aliases or {}).items():
            pairs += [(a, n) for a in al if a and n in self.values]
        order = {n: i for i, n in enumerate(NAMES)}
        pairs.sort(key=lambda p: (-len(p[0]), order.get(p[1], 99)))
        self.pairs = pairs
        self.tokens_only = set(tokens_only)
        self.fingerprint = repr((pairs, sorted(self.tokens_only)))
        # the derived hex words ($SCOPE<n>, $MARK<n>) differ from call to call within a case; a
        # text that holds none of them encodes as without them (enc_blob's cache key)
        self.derived = [v for v, n in pairs if DERIVED_NAME.match(n)]
        self.base_fingerprint = repr(([p for p in pairs if not DERIVED_NAME.match(p[1])], sorted(self.tokens_only))) \
            if self.derived else self.fingerprint
        names = sorted(set(NAMES) | set(self.values) | {"RUNNER_PID"}, key=len, reverse=True)
        name_rx = b"(?:" + b"|".join(re.escape(n.encode()) for n in names) + b")(?![A-Za-z0-9_])"
        alts = []
        # a load record's scope tag (8 hex), a cache's mark (64 hex), a prune plan (12 hex): a whole hex word, also
        # after `_` (the last part of <epoch>_<pid>-<start>_<version>_<tag>.json), put in by a
        # second pass (one lookup per hex word: a call can hold a hundred marks, AT-GR-01)
        self.derived_map = {v: n for v, n in pairs if DERIVED_NAME.match(n)}
        self.pairs = pairs = [p for p in pairs if not DERIVED_NAME.match(p[1])]
        for v, n in pairs:
            pat = re.escape(v)
            if n in self.tokens_only:
                # a token (a session id, a host): whole words only; a path: up to a path part's end
                alts.append(b"(?<![A-Za-z0-9_.-])" + pat + b"(?![A-Za-z0-9_-])")
            elif n == "TMPENC":
                # a dash-encoded path (a Claude Code project folder): a folder under $TMP
                # continues it with `-<name>`, so a `-` may follow
                alts.append(pat + b"(?![A-Za-z0-9_.])")
            else:
                alts.append(pat + b"(?![A-Za-z0-9_.-])")
        ahead = b"|".join([name_rx] + alts)
        groups = [b"(?P<lit>\\$+)(?=" + ahead + b")"]
        groups += [b"(?P<v" + str(i).encode() + b">" + a + b")" for i, a in enumerate(alts)]
        self.enc_rx = re.compile(b"|".join(groups))
        self.dec_rx = re.compile(b"(\\$+)(" + name_rx + b")")
        # what any match of enc_rx holds: a `$` (the literal run) or a whole value or alias.
        # A text with none of them is its own encoding, found with a plain substring search per
        # needle instead of the regex's try at every byte (an 11 MiB big.bin: about 3.5 s on
        # the Mac, ten times that under MSYS Perl's larger alias set)
        self.needles = sorted({b"$"} | {v for v, _ in pairs} | set(self.derived_map), key=len)
        # (64 hex a mark, 12 a prune plan, 8 a scope tag)
        self.hex_rx = re.compile(rb"(\$*)(?<![0-9A-Za-z])([0-9a-f]{64}|[0-9a-f]{12}|[0-9a-f]{8})(?![0-9A-Za-z])")

    def encode(self, b):
        if not any(nd in b for nd in self.needles):
            return b
        pairs = self.pairs

        def sub(m):
            if m.group("lit") is not None:
                return m.group("lit") * 2
            i = int(m.lastgroup[1:])
            return b"$" + pairs[i][1].encode()
        b = self.enc_rx.sub(sub, b)
        dm = self.derived_map
        if dm and any(v in b for v in dm):
            def hexsub(m):
                n = dm.get(m.group(2))
                if n is None:
                    return m.group(0)
                # a `$` run before it was no placeholder's in the first pass: doubled here
                return m.group(1) * 2 + b"$" + n.encode()
            b = self.hex_rx.sub(hexsub, b)
        return b

    def decode(self, b, values=None):
        vals = self.values if values is None else values

        def sub(m):
            run, name = len(m.group(1)), m.group(2).decode()
            if run % 2 == 1:
                if name not in vals:
                    raise RecordError("placeholder ${} has no value here".format(name))
                return b"$" * ((run - 1) // 2) + vals[name]
            return b"$" * (run // 2) + m.group(2)
        return self.dec_rx.sub(sub, b)


def resolve_vars(var_exprs, roots):
    """{name: expression or None} + {name: bytes} for the roots -> {name: bytes}: each expression
    ("$TMP/home") resolved through the others; {"value": ...} is a literal."""
    out = dict(roots)
    for n, e in var_exprs.items():
        if isinstance(e, dict) and "value" in e and n not in out:
            out[n] = bs_decode(e["value"])
    pending = {n: e for n, e in var_exprs.items() if n not in out and isinstance(e, str) and e != "external"}
    while pending:
        progress = False
        for n, e in list(pending.items()):
            refs = re.findall(r"\$([A-Z][A-Z0-9_]*)", e)
            if all(r in out for r in refs):
                out[n] = Placeholders(out).decode(e.encode("utf-8"))
                del pending[n]
                progress = True
        if not progress:
            raise RecordError("vars cannot be resolved: {}".format(sorted(pending)))
    for n, e in var_exprs.items():
        if isinstance(e, dict) and "dash_encode" in e and e["dash_encode"] in out:
            out[n] = dash_encode(out[e["dash_encode"]])
    for n, e in var_exprs.items():
        if isinstance(e, dict) and "sha8" in e:
            v = scope_tag(e, out)
            if v is not None:
                out[n] = v
    return out


def scope_tag(e, values):
    """The tag a {"sha8": [part, ...], "real": [i, ...]} var stands for under these values: the
    first 8 hex of the sha256 of its parts joined by newlines, each part's placeholders filled,
    the parts listed in `real` read as their real path (lib/plugver.pm scope hashes the plugin's
    folder as main.pl's abs_path gives it); None when a placeholder has no value."""
    parts = []
    try:
        for i, t in enumerate(e["sha8"]):
            b = Placeholders(values).decode(t.encode("utf-8", "surrogateescape"))
            if i in (e.get("real") or []) and os.name == "posix":
                b = os.fsencode(os.path.realpath(os.fsdecode(b)))
            parts.append(b)
    except RecordError:
        return None
    return sha256(b"\n".join(parts))[:8].encode()


def plan_id(files):
    """skills/prune.pm's plan id over files [(path bytes, size, whole-second mtime)]: the first 12
    hex of the sha256 of "<path>\t<size>\t<mtime>\n" per file, sorted by path (Perl's cmp on the
    bytes)."""
    return sha256(b"".join(b"%s\t%d\t%d\n" % (q, s, mt) for q, s, mt in sorted(files)))[:12]


def plan_vars(rec, values, spelled=None):
    """{name: 12 hex}: each {"plan_of": [path, ...]} var of rec (PLAN_NAME) over the files as they
    are now under these values (a replay calls it after the restore): each path filled, its size
    and whole-second mtime from lstat. The hash takes each path as the helper spells it: under
    `spelled` (other values for the same names) when given, else these values. On Windows the
    replay passes the helper's own spelling, as for a load record's scope tag: an MSYS Perl
    helper builds its roots from its HOME in /c/... form (skills/prune.pm hashes those paths), a
    native helper uses the W-PATH-1 form; lstat still takes these values. A var with a path that
    is missing or no file gets no value (the call is then given the recorded text, and refuses it
    as a changed plan)."""
    out = {}
    ph = Placeholders(values)
    hp = Placeholders(spelled) if spelled is not None else ph
    for n, e in sorted((rec.get("vars") or {}).items()):
        if not PLAN_NAME.match(n) or not isinstance(e, dict) or not isinstance(e.get("plan_of"), list):
            continue
        files = []
        for x in e["plan_of"]:
            try:
                q = ph.decode(bs_decode(x))
                st = os.lstat(os.fsdecode(q))
                h = hp.decode(bs_decode(x))
            except (RecordError, OSError, ValueError):
                files = None
                break
            import stat as S
            if not S.S_ISREG(st.st_mode):
                files = None
                break
            files.append((h, st.st_size, int(st.st_mtime // 1)))
        if files:
            out[n] = plan_id(files).encode()
    return out


def window_vars(rec, blobs, values, text_values=None, rewrite=None):
    """{name: 64 hex}: each {"window_sha256": ...} var of rec (MARK_NAME) under these values: the
    sha256 of the up to `max` bytes before `offset` in the pre-state file `file` as the restore
    writes it (its blob decoded with these values, text_values and rewrite as restore() takes
    them), as gsd.pm _mark hashes them. A var whose file is not in the pre-state as a text, or
    shorter than the offset, gets no value (its record cannot be restored)."""
    out = {}
    want = {n: e["window_sha256"] for n, e in (rec.get("vars") or {}).items()
            if MARK_NAME.match(n) and isinstance(e, dict) and isinstance(e.get("window_sha256"), dict)}
    if not want:
        return out
    ph = Placeholders(values)
    by_path = {json.dumps(x["path"], sort_keys=True): x for x in rec.get("pre", []) if x.get("kind") == "file"}
    for n, w in sorted(want.items()):
        e = by_path.get(json.dumps(w.get("file"), sort_keys=True))
        off, mx = w.get("offset"), w.get("max", 256)
        if e is None or not e.get("sha") or not blobs.has(e["sha"]) or not _int_field(off) or not _int_field(mx) or off <= 0:
            continue
        data = blobs.get(e["sha"])
        if b"\0" not in data:
            tv = text_values(bs_decode(e["path"]).decode("utf-8", "surrogateescape")) if text_values else None
            try:
                data = ph.decode(data, tv) if tv is not None else ph.decode(data)
            except RecordError:
                continue
            if rewrite is not None:
                data = rewrite(data)
        if off > len(data):
            continue
        k = min(off, mx)
        out[n] = sha256(data[off - k:off]).encode()
    return out


def scope_tags(values, aliases, paths, projects=()):
    """{tag: {"sha8": [...], "real": [...]}}: every scope tag lib/plugver.pm scope may give a call
    whose placeholder values, their aliases, and folders (paths) are these: kind `dir` over a
    folder (a --plugin-dir copy: the plugin's own folder), `user` over a folder (an install's
    cache folder <config>/plugins/cache/<marketplace>/<name>), `project` over a folder and a
    project path (projects: the projectPath texts of installed_plugins.json). The plugin's folder
    and the folders above it are read as real paths. Each part in placeholder form."""
    ph = Placeholders(values, aliases)
    folders = set()
    for n, v in list(values.items()) + [(n, a) for n, al in (aliases or {}).items() for a in al]:
        if n in TOKEN_NAMES or DERIVED_NAME.match(n) or not v.startswith(b"/"):
            continue
        folders.add(v)
    for p in paths:
        if p.startswith(b"/"):
            folders.add(p)
    above = set()
    for f in folders:
        d = f
        for _ in range(4):
            d = d.rsplit(b"/", 1)[0]
            if not d:
                break
            above.add(d)
    folders |= above
    out = {}
    for f in sorted(folders):
        t = ph.encode(f).decode("utf-8", "surrogateescape")
        if not t.startswith("$"):
            continue
        for kind in (b"dir", b"user"):
            out.setdefault(sha256(kind + b"\n" + f)[:8].encode(), {"sha8": [kind.decode(), t], "real": [1]})
        for q in projects:
            qt = ph.encode(q).decode("utf-8", "surrogateescape")
            out.setdefault(sha256(b"project\n" + f + b"\n" + q)[:8].encode(),
                           {"sha8": ["project", t, qt], "real": [1]})
    return out


# ---------------------------------------------------------------- blob store

class BlobStore:
    def __init__(self, root):
        self.root = root

    def path(self, sha):
        if not re.fullmatch(r"[0-9a-f]{64}", sha or ""):
            raise RecordError("bad blob id {!r}".format(sha))
        return os.path.join(self.root, sha)

    def get(self, sha):
        with open(self.path(sha), "rb") as f:
            data = f.read()
        if sha256(data) != sha:
            raise RecordError("blob {} does not match its sha256".format(sha))
        return data

    def has(self, sha):
        return os.path.isfile(self.path(sha))

    def put(self, data):
        sha = sha256(data)
        p = self.path(sha)
        if not os.path.exists(p):
            os.makedirs(self.root, exist_ok=True)
            tmp = "{}.{}.tmp".format(p, os.getpid())
            with open(tmp, "wb") as f:
                f.write(data)
            os.replace(tmp, p)
        return sha

    def total(self):
        n = size = 0
        for f in os.listdir(self.root) if os.path.isdir(self.root) else []:
            if re.fullmatch(r"[0-9a-f]{64}", f):
                n += 1
                size += os.path.getsize(os.path.join(self.root, f))
        return n, size


# ---------------------------------------------------------------- read and write

# ---------------------------------------------------------------- the recording's own trees

# DIR/recording.json, next to records/ and blobs/ (tools/golden-record; tests/golden/FORMAT.md):
# the commit the recording ran at, the plugin tree stock Perl ran (the reference a replay asks
# about a refresh call's git index) and the fixture tree the cases read through $FIX, each file
# with its sha256 (its bytes in blobs/), whether it is executable and its mtime in nanoseconds.
RECORDING = "recording.json"
RECORDING_FORMAT = "store-recording/1"
# names a tree manifest leaves out: Finder's folder files, the plugin's installed modules
TREE_SKIP = {".DS_Store", "node_modules", "__pycache__"}
# whether os.stat reports a file's execute bit here: on Windows CPython sets it only for .exe,
# .bat, .cmd and .com names, so a manifest made there knows no exec bit (None)
EXEC_BITS = os.name != "nt"


def tree_manifest(root, blobs=None):
    """{relative path with /: {sha, exec, mtime_ns}} for every regular file under root (no link
    is followed; names in TREE_SKIP are left out); each file's bytes go into blobs when given.
    exec is None where the OS reports no execute bit (EXEC_BITS: Windows)."""
    out = {}
    for d, dirs, files in os.walk(root):
        dirs[:] = sorted(x for x in dirs if x not in TREE_SKIP and not os.path.islink(os.path.join(d, x)))
        for f in sorted(files):
            if f in TREE_SKIP:
                continue
            p = os.path.join(d, f)
            st = os.lstat(p)
            if not os.path.isfile(p) or os.path.islink(p):
                continue
            with open(p, "rb") as fh:
                data = fh.read()
            rel = os.path.relpath(p, root).replace(os.sep, "/")
            out[rel] = {"sha": blobs.put(data) if blobs is not None else sha256(data),
                        "exec": bool(st.st_mode & 0o100) if EXEC_BITS else None, "mtime_ns": st.st_mtime_ns}
    return out


def tree_digest(manifest, like=None):
    """The sha256 of a tree manifest's paths, bytes and exec bits (not its mtimes): the same
    plugin is the same digest on any machine. A file whose exec bit is unknown (None: a
    manifest made on Windows) takes the bit of the same path with the same bytes in like (the
    pinned manifest it is compared with), else `-`: so a tree read on Windows has the digest of
    the unix tree it was recorded from when paths and bytes agree."""
    def x(rel, e):
        v = e.get("exec")
        if v is None and like is not None:
            o = like.get(rel)
            v = o.get("exec") if o is not None and o.get("sha") == e["sha"] else None
        return "x" if v else "-"
    lines = "".join("{}\t{}\t{}\n".format(rel, x(rel, e), e["sha"]) for rel, e in sorted(manifest.items()))
    return sha256(lines.encode("utf-8"))


def tree_differs(manifest, root, mtimes=True):
    """The relative paths where the tree at root is not the manifest's (bytes, exec bit where
    both sides know it, and with mtimes its mtime to the microsecond; a file missing on either
    side), sorted."""
    have = tree_manifest(root) if os.path.isdir(root) else {}
    bad = []
    for rel in sorted(set(manifest) | set(have)):
        a, b = manifest.get(rel), have.get(rel)
        if a is None or b is None or a["sha"] != b["sha"] or (
                a.get("exec") is not None and b.get("exec") is not None and bool(a["exec"]) != bool(b["exec"])):
            bad.append(rel)
        elif mtimes and a.get("mtime_ns") is not None and abs(a["mtime_ns"] - b["mtime_ns"]) >= 1000:
            bad.append(rel)
    return bad


def tree_write(manifest, blobs, dst, mtimes=True):
    """The manifest's tree written under dst (a new folder): each file's bytes from blobs, mode
    0755 or 0644 by its exec bit, and with mtimes its recorded mtime. Raises RecordError for a
    missing blob or a path with a `.` or `..` part."""
    os.makedirs(dst, exist_ok=True)
    for rel, e in sorted(manifest.items()):
        parts = rel.split("/")
        if any(x in ("", ".", "..") for x in parts):
            raise RecordError("recording tree: bad path {!r}".format(rel))
        if not blobs.has(e["sha"]):
            raise RecordError("recording tree: no blob for {}".format(rel))
        p = os.path.join(dst, *parts)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        _write_new(p, blobs.get(e["sha"]))
        os.chmod(p, 0o755 if e.get("exec") else 0o644)
        if mtimes and e.get("mtime_ns") is not None:
            os.utime(p, ns=(e["mtime_ns"], e["mtime_ns"]))
    return dst


def read_recording(root):
    """DIR/recording.json as a dict, or None (a recording made before it existed)."""
    try:
        with open(os.path.join(root, RECORDING), "rb") as f:
            r = json.loads(f.read().decode("utf-8"))
    except (OSError, ValueError):
        return None
    return r if isinstance(r, dict) and r.get("format") == RECORDING_FORMAT else None


def strings_of(x):
    """Every byte string a record holds (decoded), for the user-path check."""
    if isinstance(x, dict):
        if set(x) == {"hex"}:
            yield bs_decode(x)
            return
        for k, v in x.items():
            yield k.encode("utf-8")
            yield from strings_of(v)
    elif isinstance(x, list):
        for v in x:
            yield from strings_of(v)
    elif isinstance(x, str):
        yield x.encode("utf-8", "surrogatepass")


_SCHEMA = []


def schema_errors(rec):
    """[errors] of the record against tests/golden/record.schema.json (none when that file is not
    next to this tool, as in a bare copy of tools/)."""
    if not _SCHEMA:
        p = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tests", "golden", "record.schema.json")
        try:
            with open(p, encoding="utf-8") as f:
                _SCHEMA.append(json.load(f))
        except OSError:
            _SCHEMA.append(None)
    if _SCHEMA[0] is None:
        return []
    import schema
    return schema.validate(rec, _SCHEMA[0])


def check_record(rec, blobs=None, allow=(), known=(), paths=True):
    """Raise RecordError when the record breaks the format or names a user path: in any
    string, and, given the blob store, in any blob it names that is text (no NUL byte) and is not
    one of the `known` blobs (sha256 of files the repo itself holds, such as a copied plugin
    asset whose patterns name /private/tmp/claude-: repo content is no leak)."""
    if rec.get("format") != FORMAT:
        raise RecordError("format is {!r}, want {}".format(rec.get("format"), FORMAT))
    for k in ("id", "call", "env", "cwd", "exit", "stdout", "pre", "post", "vars"):
        if k not in rec:
            raise RecordError("record {} lacks {}".format(rec.get("id"), k))
    errs = schema_errors(rec)
    if errs:
        raise RecordError("record {} breaks record.schema.json: {}".format(rec.get("id"), "; ".join(errs[:3])))
    allow = {a.encode() if isinstance(a, str) else a for a in allow}
    if not paths:
        return

    def bad(b):
        for m in USER_PATH.finditer(b):
            tok = PATH_TOKEN.match(b, m.start())
            t = tok.group(0) if tok else m.group(0)
            if t in allow or t.rstrip(b".:") in allow:
                continue
            return b[max(0, m.start() - 4): m.end() + 40]
        return None
    for s in strings_of(rec):
        hit = bad(s)
        if hit is not None:
            raise RecordError("record {} names a user path: {!r}".format(rec.get("id"), hit))
    if blobs is not None:
        for sha in blob_ids(rec):
            if sha in known or not blobs.has(sha):
                continue
            data = blobs.get(sha)
            if b"\0" in data:
                continue
            hit = bad(data)
            if hit is not None:
                raise RecordError("record {}: blob {} names a user path: {!r}".format(rec.get("id"), sha[:12], hit))


def blob_ids(rec):
    out = []
    for k in ("stdin", "stdout", "stderr"):
        v = rec.get(k)
        if isinstance(v, dict) and v.get("sha"):
            out.append(v["sha"])
    entries = list(rec.get("pre", [])) + list(rec.get("post", {}).get("changed", []))
    out += [e["sha"] for e in entries if e.get("sha") and e.get("blob", True)]
    return out


def dumps(rec):
    return json.dumps(rec, sort_keys=True, ensure_ascii=False, separators=(",", ":")) + "\n"


def write_record(path, rec, blobs=None, allow=(), known=(), paths=True):
    """Check, then write the record as one line of JSON (keys sorted: the same record is the same
    bytes). The blob store, when given, is checked for user paths too; paths=False skips the
    user-path check (a session recording, which never leaves the machine it was made on)."""
    check_record(rec, blobs, allow, known, paths)
    data = dumps(rec).encode("utf-8")
    os.makedirs(os.path.dirname(path) or ".", exist_ok=True)
    tmp = path + ".tmp"
    with open(tmp, "wb") as f:
        f.write(data)
    os.replace(tmp, path)
    return path


def read_record(path):
    with open(path, "rb") as f:
        rec = json.loads(f.read().decode("utf-8"))
    if rec.get("format") != FORMAT:
        raise RecordError("{}: format {!r}".format(path, rec.get("format")))
    return rec


# A record path must also be a Windows path (the records go to a Windows runner as an artifact,
# or to a Windows PC in the kit): no part holds a byte Win32 refuses in a file name, or ends in a
# dot or a space; `%` is encoded too, so the encoding reads back. The full case id stays in the
# record ("case", "id"); only the folder name is encoded.
WINDOWS_BAD = set('"*:<>?|\\/%') | {chr(c) for c in range(32)} | {"\x7f"}
WINDOWS_RESERVED = re.compile(r"(?i)^(?:con|prn|aux|nul|com[0-9]|lpt[0-9])(?:\..*)?$")


def windows_safe(name):
    """name with every byte Win32 refuses in a file name (and `%`, and a trailing dot or space)
    written as %XX of its UTF-8 bytes.

    The test-data folder encoding of record_dir (whose <nnn>- prefix keeps device names such as
    CON harmless), not the helper's W-FS-5 rule: the helper follows tests/vectors/w_fs_5.jsonl,
    which differs (W-FS-5 gives 'name.%2E' and '%43ON' where this gives 'name%2E%2E' and 'CON')."""
    out = "".join("".join("%{:02X}".format(b) for b in c.encode("utf-8")) if c in WINDOWS_BAD else c for c in name)
    tail = len(out) - len(out.rstrip(". "))
    if tail:
        out = out[:len(out) - tail] + "".join("%{:02X}".format(ord(c)) for c in out[len(out) - tail:])
    return out


def record_dir(n, case):
    """The folder of case number n's records under records/: <nnn>-<case id, Windows-safe>."""
    return "{:0>3}-{}".format(n, windows_safe(case if isinstance(case, str) else "session"))


def windows_path_problem(rel):
    """Why a /-separated relative path cannot be a Windows path, or None."""
    for part in rel.split("/"):
        bad = sorted({c for c in part if c in WINDOWS_BAD - {"%"}})
        if not part:
            return "an empty part"
        if bad:
            return "{!r} holds {}".format(part, " ".join(repr(c) for c in bad))
        if part[-1] in ". ":
            return "{!r} ends in {!r}".format(part, part[-1])
        if WINDOWS_RESERVED.match(part):
            return "{!r} is a reserved device name".format(part)
    return None


def iter_records(root):
    """(path, record) for every *.json record under root/records, in path order."""
    base = os.path.join(root, "records")
    for d, dirs, files in os.walk(base):
        dirs.sort()
        for f in sorted(files):
            if f.endswith(".json"):
                p = os.path.join(d, f)
                yield p, read_record(p)


# ---------------------------------------------------------------- raw capture -> record

def repo_blob_shas(repo):
    """sha256 of every file the repo holds (tracked files and the generated plugin/ tree)."""
    import subprocess
    out = set()
    r = subprocess.run(["git", "-C", repo, "ls-files", "-z"], capture_output=True)
    rels = [x for x in r.stdout.decode("utf-8", "surrogateescape").split("\0") if x] if r.returncode == 0 else []
    for d, _, fs in os.walk(os.path.join(repo, "plugin")):
        rels += [os.path.relpath(os.path.join(d, f), repo) for f in fs]
    for rel in set(rels):
        p = os.path.join(repo, rel)
        if os.path.isfile(p) and not os.path.islink(p):
            with open(p, "rb") as f:
                out.add(sha256(f.read()))
    return out


def octal(m):
    return "{:04o}".format(m)


class Converter:
    """Turns raw captures (one recorder run) into records, with one placeholder map per case."""

    def __init__(self, raw_root, out_root, allow=(), known=(), runner=None):
        self.raw_root = raw_root
        # the test runner's pid, `ps -o lstart` text and start in epoch seconds as
        # tools/golden-record took them while the recording ran (runner.json); None: unknown,
        # then the lstart text is read in this process's zone (lstart_zone_guessed counts it)
        self.runner = runner if isinstance(runner, dict) else None
        self.lstart_zone_guessed = 0
        # raw blobs the repo itself holds (repo_blob_shas), and what they became once encoded
        self.known_raw = set(known)
        self.known = set()
        self.raw_blobs = BlobStore(os.path.join(raw_root, "blobs"))
        self.out_root = out_root
        self.blobs = BlobStore(os.path.join(out_root, "blobs"))
        self.allow = allow
        self._enc_cache = {}
        self.session = False
        self.scope_exprs = {}

    def case_map(self, n):
        p = os.path.join(self.raw_root, "map", "{}.json".format(n))
        if not os.path.isfile(p):
            return None
        with open(p, "rb") as f:
            return json.loads(f.read().decode("utf-8"))

    def placeholders(self, m, extra=None, tz=None):
        """The encoder of one call: the map's values, extra (derived values) and, for a call whose
        TZ (tz) is not the zone the map's start times were written in (LSTART_TZ: the case's),
        those start times ($LSTART1, $RUNNER_LSTART) as `ps -o lstart` prints them in the call's
        own zone too: run.pl fills them in a step's own zone (FX-runner-zones' steps under
        <+03>-3 and <+0530>-5:30), and the helper reads and writes them in it."""
        vals, aliases = dict(extra or {}), {}
        for n in NAMES:
            v = m.get(n)
            if not isinstance(v, str) or v == "":
                continue
            if n == "HOST" and len(v) < 6:
                continue
            b = v.encode("utf-8")
            vals[n] = b
            al = []
            # macOS: /var and /tmp are links into /private; the same folder shows both ways
            for pre in (b"/private/var/", b"/private/tmp/"):
                if b.startswith(pre):
                    al.append(b[len("/private"):])
                elif b.startswith(pre[len("/private"):]):
                    al.append(b"/private" + b)
            if al:
                aliases[n] = al
        if vals.get("STAGE") == vals.get("PLUGIN"):
            vals.pop("STAGE", None)
        ztz = m.get("LSTART_TZ") if isinstance(m.get("LSTART_TZ"), str) and m.get("LSTART_TZ") else None
        if tz and ztz and tz != ztz:
            for n in ("LSTART1", "RUNNER_LSTART"):
                if n not in vals:
                    continue
                e = lstart_epoch(vals[n].decode("utf-8", "replace"), tz=ztz)
                txt = lstart_text(e, tz) if e is not None else None
                if txt is not None and txt.encode() != vals[n]:
                    aliases.setdefault(n, []).append(txt.encode())
        if "TMP" in vals:
            vals["TMPENC"] = dash_encode(vals["TMP"])
            aliases["TMPENC"] = [dash_encode(a) for a in aliases.get("TMP", [])]
        cc = cc_tmp()
        if cc:
            vals["CCTMP"] = cc
        return Placeholders(vals, aliases, TOKEN_NAMES)

    def scope_values(self, ph, raw):
        """({name: tag}, {name: var expression}): the scope tags in the names of this call's load
        records (<root>/.sessions/loads/..._<tag>.json, loads-drop/<move>/..._<tag>.json; a
        fixture's own or the helper's) that scope_tags derives from the call's own paths, as
        SCOPE1, SCOPE2, ... in the order of their expressions (so two recordings of a call name
        them alike). A tag no formula gives (a fixture's fixed `deadbeef`) stays as it is."""
        paths, want, projects = set(), set(), set()
        cfgs, mkts, brands = set(), set(), set()

        def json_of(e):
            try:
                return json.loads(self.raw_blobs.get(e["h"]).decode("utf-8")) if e.get("h") and self.raw_blobs.has(e["h"]) \
                    else None
            except (ValueError, UnicodeDecodeError):
                return None
        for r in raw.get("roots", []):
            root = bs_decode(r["path"])
            for e in list(r.get("pre", [])) + list(r.get("post", [])):
                rel = bs_decode(e["p"])
                path = root if rel == b"" else root + b"/" + rel
                m = LOAD_NAME.search(path)
                if m:
                    want.add(m.group(1))
                if e.get("k") == "d":
                    paths.add(path)
                elif e.get("k") == "f" and path.endswith(b"/.claude-plugin/plugin.json"):
                    j = json_of(e)
                    if isinstance(j, dict) and isinstance(j.get("name"), str) and j["name"] and "/" not in j["name"]:
                        brands.add(j["name"].encode("utf-8"))
                elif e.get("k") == "f" and path.endswith(b"/plugins/known_marketplaces.json"):
                    j = json_of(e)
                    cfgs.add(path.rsplit(b"/", 2)[0])
                    for k in j if isinstance(j, dict) else ():
                        if k and "/" not in k:
                            mkts.add(k.encode("utf-8"))
                elif e.get("k") == "f" and path.endswith(b"/installed_plugins.json"):
                    j = json_of(e)
                    cfg = path.rsplit(b"/", 2)[0]
                    pl = (j.get("plugins") if isinstance(j, dict) else None) or {}
                    for key, lst in pl.items() if isinstance(pl, dict) else ():
                        # <name>@<marketplace>: the cache folder of that install, which a copy
                        # read in place from the marketplace's folder takes its scope from (0.1.9)
                        name, _, mkt = key.rpartition("@")
                        if name and mkt and "/" not in key:
                            paths.add(cfg + b"/plugins/cache/" + mkt.encode("utf-8") + b"/" + name.encode("utf-8"))
                        for x in lst if isinstance(lst, list) else ():
                            if isinstance(x, dict) and isinstance(x.get("projectPath"), str):
                                projects.add(x["projectPath"].encode("utf-8"))
        if not want:
            return {}, {}
        # a copy read in place from a marketplace's folder: the cache folder that marketplace's
        # install would have (<config>/plugins/cache/<marketplace>/<name>), installed or not
        for c in cfgs:
            for mk in mkts:
                for b in brands:
                    paths.add(c + b"/plugins/cache/" + mk + b"/" + b)
        known = scope_tags(ph.values, ph.aliases, sorted(paths), sorted(projects))
        hits = sorted((json.dumps(known[t], sort_keys=True), t) for t in want if t in known)
        vals, exprs = {}, {}
        for i, (x, t) in enumerate(hits, 1):
            vals["SCOPE{}".format(i)] = t
            exprs["SCOPE{}".format(i)] = json.loads(x)
        return vals, exprs

    def mark_values(self, ph, raw):
        """({name: mark}, {name: var expression}): the marks of the gsd-scan.json caches in this
        call's pre-state (gsd.pm _mark) that are the sha256 of the up to 256 bytes before the
        cache's offset in the transcript its path member names, as that transcript was before
        the call, as MARK1, MARK2, ... in the order of their expressions. A mark no transcript
        in the pre-state gives (a fixture's stale cache) stays as it is."""
        files, caches = {}, []
        for r in raw.get("roots", []):
            root = bs_decode(r["path"])
            for e in r.get("pre", []):
                if e.get("k") != "f":
                    continue
                rel = bs_decode(e["p"])
                path = root if rel == b"" else root + b"/" + rel
                files[path] = e
                if path.endswith(b"/gsd-scan.json"):
                    caches.append(e)
        hits = {}
        for e in caches:
            try:
                j = json.loads(self.raw_blobs.get(e["h"]).decode("utf-8")) if e.get("h") and self.raw_blobs.has(e["h"]) else None
            except (ValueError, UnicodeDecodeError):
                j = None
            if not isinstance(j, dict) or not isinstance(j.get("mark"), str) or not re.fullmatch(r"[0-9a-f]{64}", j["mark"]):
                continue
            off, p = j.get("offset"), j.get("path")
            if not _int_field(off) or off <= 0 or not isinstance(p, str):
                continue
            pb = p.encode("utf-8", "surrogateescape")
            for cand in (pb, b"/private" + pb, pb[len(b"/private"):] if pb.startswith(b"/private/") else None):
                t = files.get(cand) if cand else None
                if t is None or not t.get("h") or not self.raw_blobs.has(t["h"]):
                    continue
                data = self.raw_blobs.get(t["h"])
                k = min(off, 256)
                if off <= len(data) and sha256(data[off - k:off]) == j["mark"]:
                    x = {"file": bs_encode(ph.encode(cand)), "offset": off, "max": 256}
                    hits.setdefault(j["mark"], json.dumps(x, sort_keys=True))
                break
        vals, exprs = {}, {}
        for i, (x, mk) in enumerate(sorted((x, mk) for mk, x in hits.items()), 1):
            vals["MARK{}".format(i)] = mk.encode()
            exprs["MARK{}".format(i)] = {"window_sha256": json.loads(x)}
        return vals, exprs

    def plan_values(self, ph, raw):
        """({PLAN1: plan}, {PLAN1: {"plan_of": [path, ...]}}): a `prune --apply --plan H` call
        whose H is plan_id() over the files it deleted (in the pre-state, gone after the call), each
        as the call named it (its recorded path, or the same path through /private on macOS); a
        prune dry run that printed `plan: H (apply: prune --apply --plan H,` where a later step of
        its case is such an apply with that H, and the files that apply deleted were in the dry
        run's own pre-state with the sizes and mtimes it hashed (the dry run's H is plan_id() over
        its own entries of them: skills/prune.pm hashes the same @drop for the dry run and the
        apply); else ({}, {}): a refused apply (a stale plan, nothing deleted) keeps its H, and a
        dry run no such apply follows keeps its H (NORMALIZE.json prune-plan sets it aside)."""
        call = [bs_decode(a) for a in raw.get("call") or [] if isinstance(a, (str, dict))]
        if not call or call[0] != b"prune":
            return {}, {}
        if b"--apply" not in call:
            return self.dry_plan_values(ph, raw)
        want = self._apply_plan(call)
        if want is None:
            return {}, {}
        gone = [(q, s_, mt) for q, (s_, mt, there) in self._raw_files(raw).items() if not there]
        return self._plan_match(ph, gone, want)

    @staticmethod
    def _apply_plan(call):
        """The --plan H (12 hex) of a `prune --apply --plan H` call, else None."""
        if not call or call[0] != b"prune" or b"--apply" not in call or b"--plan" not in call:
            return None
        i = call.index(b"--plan")
        want = call[i + 1] if i + 1 < len(call) else b""
        return want if re.fullmatch(rb"[0-9a-f]{12}", want) else None

    @staticmethod
    def _raw_files(raw):
        """{path: (size, whole-second mtime, still there after the call)} of the regular files in
        a raw capture's pre-state (each root's path joined with the entry's)."""
        out = {}
        for r in raw.get("roots", []):
            root = bs_decode(r["path"])
            post = {bs_decode(e["p"]) for e in r.get("post", [])}
            for e in r.get("pre", []):
                rel = bs_decode(e["p"])
                if e.get("k") == "f" and isinstance(e.get("mt"), (int, float)):
                    out[root if rel == b"" else root + b"/" + rel] = (e.get("s", 0), int(e["mt"] // 1), rel in post)
        return out

    def _plan_match(self, ph, files, want):
        """({PLAN1: want}, {PLAN1: {"plan_of": [...]}}) when plan_id() over files [(path, size,
        mtime)] in one of the spellings macOS gives a temp path (as recorded, without or with
        /private) is want, else ({}, {})."""
        if not files:
            return {}, {}
        for spell in (lambda q: q, lambda q: q[len(b"/private"):] if q.startswith(b"/private/") else q,
                      lambda q: b"/private" + q if q.startswith((b"/var/", b"/tmp/")) else q):
            fs = [(spell(q), s_, mt) for q, s_, mt in files]
            if plan_id(fs) == want.decode():
                return ({"PLAN1": want}, {"PLAN1": {"plan_of": [bs_encode(ph.encode(q)) for q, _, _ in sorted(fs)]}})
        return {}, {}

    def dry_plan_values(self, ph, raw):
        """plan_values for a prune dry run (see there): the plan of the files the next `prune
        --apply --plan H` of its case with the H it printed deleted, taken from its own
        pre-state."""
        out = raw.get("stdout")
        if not isinstance(out, dict) or not out.get("sha") or not self.raw_blobs.has(out["sha"]):
            return {}, {}
        m = re.search(rb"plan: ([0-9a-f]{12}) \(apply: prune --apply --plan \1,", self.raw_blobs.get(out["sha"]))
        tag = (raw.get("tag") or "").split("/")
        if m is None or len(tag) != 3 or not tag[1].isdigit():
            return {}, {}
        want, mine = m.group(1), self._raw_files(raw)
        for step, path in self._case_raw(tag[0]):
            if step <= int(tag[1]):
                continue
            try:
                with open(path, "rb") as f:
                    later = json.loads(f.read().decode("utf-8"))
            except (OSError, ValueError):
                continue
            call = [bs_decode(a) for a in later.get("call") or [] if isinstance(a, (str, dict))]
            if self._apply_plan(call) != want:
                continue
            gone = [q for q, (_, _, there) in self._raw_files(later).items() if not there]
            if gone and all(q in mine for q in gone):
                return self._plan_match(ph, [(q, mine[q][0], mine[q][1]) for q in gone], want)
            return {}, {}
        return {}, {}

    def _case_raw(self, n):
        """[(step, raw capture path), ...] of case number n, in step order (an index of every raw
        capture's tag, read once)."""
        if getattr(self, "_raw_index", None) is None:
            idx = {}
            for p in raw_files(self.raw_root):
                try:
                    with open(p, "rb") as f:
                        head = f.read()
                except OSError:
                    continue
                t = re.search(rb'"tag": ?"([0-9]+)/([0-9]+)/', head)
                if t:
                    idx.setdefault(t.group(1).decode(), []).append((int(t.group(2)), p))
            self._raw_index = {k: sorted(v) for k, v in idx.items()}
        return self._raw_index.get(n, [])

    def session_exprs(self, ph):
        """{name: expression} for a session recording: its folders go under the replay's own temp
        folder, each written through the folder that holds it when there is one ($HOME/.claude/
        handoffs), else as its own folder there ($TMP/root); SID keeps its value; the rest is
        external."""
        out = {"TMP": None}
        above = {"HOME": (), "ROOT": ("HOME",), "WATCH": ("ROOT", "HOME"), "DISP": ("ROOT", "HOME"),
                 "CWD": ("WATCH", "ROOT", "HOME"), "SYSTMP": ("HOME",)}
        for n, v in ph.values.items():
            if n in ("TMP", "TMPENC", "CCTMP"):
                continue
            if n == "SID":
                out[n] = {"value": bs_encode(v)}
            elif n in above:
                e = None
                for b in above[n]:
                    bv = ph.values.get(b)
                    if bv and (v == bv or v.startswith(bv + b"/")):
                        e = "$" + b + v[len(bv):].decode("utf-8", "surrogateescape")
                        break
                out[n] = e or "$TMP/" + n.lower()
            else:
                out[n] = "external"
        return out

    def var_exprs(self, ph):
        """{name: expression}: TMP is the root (None); HOME, ROOT, WATCH and DISP are written
        through the tree's own placeholders ("$TMP/home"); FIX and CASE through $REPO; a plugin
        copy inside $TMP through $TMP; TMPENC is derived from TMP; SID keeps its value
        ({"value": ...}: the call's own input); everything else is external: the replay supplies
        its own (the plugin under test, the repo, this machine's host, Claude Code's temp
        folder, the start times of pid 1 and of the runner)."""
        tree = ("TMP", "HOME", "ROOT", "WATCH", "DISP")
        out = {}
        for n, v in ph.values.items():
            if n == "TMP":
                out[n] = None
                continue
            if n == "TMPENC":
                out[n] = {"dash_encode": "TMP"}
                continue
            if n == "SID":
                out[n] = {"value": bs_encode(v)}
                continue
            if n in self.scope_exprs:
                out[n] = self.scope_exprs[n]
                continue
            bases = {"HOME": tree, "ROOT": tree, "WATCH": tree, "DISP": tree, "FIX": ("REPO",), "CASE": ("REPO",),
                     "PLUGIN": ("TMP",), "STAGE": ("TMP",)}.get(n, ())
            others = Placeholders({k: x for k, x in ph.values.items() if k != n and k in bases})
            e = others.encode(v).decode("utf-8", "surrogateescape") if bases else ""
            out[n] = e if e.startswith("$") and not e.startswith("$$") else "external"
        return out

    def enc_blob(self, ph, raw_sha, stored=True):
        """The raw blob with placeholders substituted (text only: no NUL byte), stored; its sha."""
        # by what the encoder substitutes, not by id(ph): a freed encoder's id can be reused by
        # another call's, whose values (a scope tag more) differ
        key = (ph.fingerprint, raw_sha)
        if key in self._enc_cache:
            return self._enc_cache[key]
        if not stored or not self.raw_blobs.has(raw_sha):
            self._enc_cache[key] = (None, False)
            return None, False
        data = self.raw_blobs.get(raw_sha)
        if ph.derived and not any(v in data for v in ph.derived):
            # no derived word in it: the same encoding as under the case's other calls (a big
            # transcript is encoded once per case, not once per call with another cache mark)
            base = (ph.base_fingerprint, raw_sha)
            if base not in self._enc_cache:
                self._enc_cache[base] = self.enc_blob_data(ph, raw_sha, data)
            self._enc_cache[key] = self._enc_cache[base]
            return self._enc_cache[key]
        self._enc_cache[key] = self.enc_blob_data(ph, raw_sha, data)
        return self._enc_cache[key]

    def enc_blob_data(self, ph, raw_sha, data):
        if b"\0" not in data:
            data = ph.encode(data)
        sha = self.blobs.put(data)
        if raw_sha in self.known_raw:
            self.known.add(sha)
        return sha, True

    def entries(self, ph, root, raw_entries, t0):
        """The record entries for the raw manifest entries under root."""
        out = []
        for e in raw_entries:
            rel = bs_decode(e["p"])
            path = root if rel == b"" else root + b"/" + rel
            o = {"path": bs_encode(ph.encode(path)), "kind": {"f": "file", "d": "dir", "l": "link"}.get(e["k"], "other"),
                 "mode": octal(e["m"]), "mtime_rel": mtime_rel(e["mt"], t0)}
            # the file's device and inode numbers when the recorder gave them: which file a
            # stored inode names (restore and the file-identity rule)
            for k, f in (("dv", "dev"), ("i", "ino")):
                if isinstance(e.get(k), int) and not isinstance(e.get(k), bool):
                    o[f] = e[k]
            if e["k"] == "f":
                o["size"] = e.get("s", 0)
                if e.get("live") is True:
                    # a pid record whose process ran with its start time when the call began
                    # (the recorder's mark_live): a replay puts a stand-in in its place
                    o["live"] = True
                if e.get("big"):
                    o["big"] = True
                elif e.get("unreadable"):
                    o["unreadable"] = True
                else:
                    sha, ok = self.enc_blob(ph, e["h"], e.get("blob", True))
                    if ok:
                        o["sha"] = sha
                        if not e.get("withheld"):
                            # the sha256 of the bytes as the call saw them (before placeholders):
                            # a digest of this file in an output names this file (a session
                            # record too, since 0.1.x's gsd-scan.json `mark` digests the transcript
                            # in the log folder; a session recording never leaves its machine)
                            o["raw256"] = e["h"]
                    else:
                        o["raw_sha"] = e["h"]
                        o["blob"] = False
            elif e["k"] == "l":
                o["target"] = bs_encode(ph.encode(bs_decode(e["t"])))
            elif e["k"] == "o" and e.get("ot"):
                o["other"] = e["ot"]
            elif e.get("unreadable"):
                o["unreadable"] = True
            if e.get("withheld"):
                o["withheld"] = e["withheld"]
                o.pop("sha", None)
                o["raw_sha"] = e.get("h")
                o["blob"] = False
            out.append(o)
        return out

    def transcript_outside(self, raw):
        """A session hook's input names a transcript (`transcript_path`, `agent_transcript_path`)
        that the capture does not hold: outside every recorded root, or in the log folder but
        outside the session's scope (`<sid>`, `<sid>.*`). The helper reads it (Stop, PostCompact
        and the reconcile pass), so a replay without its bytes cannot show what the call saw."""
        v = raw.get("stdin")
        if not isinstance(v, dict) or v.get("withheld") or not v.get("stored", True) or not self.raw_blobs.has(v.get("sha", "")):
            return False
        try:
            inp = json.loads(self.raw_blobs.get(v["sha"]).decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            return False
        if not isinstance(inp, dict):
            return False
        roots = []
        for r in raw.get("roots", []):
            sid = r["scope"].get("sid") if isinstance(r.get("scope"), dict) else None
            roots.append((bs_decode(r["path"]).rstrip(b"/"), sid.encode() if isinstance(sid, str) and sid else None))
        for k, p in sorted(inp.items()):
            if not (k.endswith("transcript_path") and isinstance(p, str) and p):
                continue
            path = p.encode("utf-8")
            held = False
            for root, sid in roots:
                if not path.startswith(root + b"/"):
                    continue
                top = path[len(root) + 1:].split(b"/", 1)[0]
                if sid is None or top == sid or top.startswith(sid + b"."):
                    held = True
                    break
            if not held:
                return True
        return False

    def convert(self, raw_path, calls=None):
        """The record of one raw capture, or None for a note of a call that was not recorded
        (raw `unrecorded`: `no-perl` from the launcher, `recorder-failed` with its `why` from the
        recorder; tools/golden-record tells a fault from a call not recorded)."""
        with open(raw_path, "rb") as f:
            raw = json.loads(f.read().decode("utf-8"))
        if raw.get("format") != RAW_FORMAT:
            raise RecordError("{}: not a raw capture".format(raw_path))
        if raw.get("unrecorded"):
            return None
        tag = raw.get("tag") or ""
        session = isinstance(raw.get("map"), dict)
        n = tag.split("/")[0] if tag and not session else None
        m = self.case_map(n) if n else None
        if session:
            m = {k: v for k, v in raw["map"].items() if isinstance(v, str)}
        if m is None:
            m = {}
        self.session = session
        tzv = (raw.get("env") or {}).get("TZ")
        try:
            call_tz = bs_decode(tzv).decode("utf-8") if isinstance(tzv, (str, dict)) and not session else None
        except Exception:
            call_tz = None
        ph = self.placeholders(m, tz=call_tz)
        tags, self.scope_exprs = ({}, {}) if session else self.scope_values(ph, raw)
        if tags:
            ph = self.placeholders(m, tags, tz=call_tz)
        marks, mark_exprs = ({}, {}) if session else self.mark_values(ph, raw)
        if marks:
            tags = dict(tags, **marks)
            self.scope_exprs = dict(self.scope_exprs, **mark_exprs)
            ph = self.placeholders(m, tags, tz=call_tz)
        plans, plan_exprs = ({}, {}) if session else self.plan_values(ph, raw)
        if plans:
            tags = dict(tags, **plans)
            self.scope_exprs = dict(self.scope_exprs, **plan_exprs)
            ph = self.placeholders(m, tags, tz=call_tz)
        env_ph = Placeholders(dict(ph.values, **({"RUNNER_PID": str(m["RUNNER_PID"]).encode()} if m.get("RUNNER_PID") else {})),
                              None, TOKEN_NAMES | {"RUNNER_PID"})
        t0 = float(raw["t0"])
        flags = {"concurrent": tag.endswith("p"), "partial": False}
        if (raw.get("recorder") or {}).get("hires") is True:
            # the recorder kept each mtime's fraction: an unchanged mtime means the call did not
            # write the file (normalize's mtime classes)
            flags["mtime_exact"] = True

        def held(v):
            # a session value the secret scan withheld: its hash only
            flags["withheld_input"] = True
            return {"withheld": v["withheld"], "raw_sha": v.get("sha")}
        env = {}
        for k, v in sorted(raw.get("env", {}).items()):
            if k.startswith("STORE_RECORD_"):
                continue
            env[k] = held(v) if isinstance(v, dict) and "withheld" in v else bs_encode(env_ph.encode(bs_decode(v)))
        helper = {"selected": "", "reason": "", "target": ""}
        for part in (raw.get("helper") or "").split():
            k, _, v = part.partition("=")
            if k == "helper":
                helper["selected"] = v
            elif k in ("reason", "target"):
                helper[k] = v
        pre, post_changed, removed = [], [], []
        roots, scope = [], []
        for r in raw.get("roots", []):
            root = bs_decode(r["path"])
            roots.append(bs_encode(ph.encode(root)))
            if isinstance(r.get("scope"), dict) and r["scope"].get("sid"):
                scope.append({"root": roots[-1], "sid": r["scope"]["sid"]})
            a = self.entries(ph, root, r["pre"], t0)
            b = self.entries(ph, root, r["post"], t0)
            pre += a
            before = {json.dumps(x["path"], sort_keys=True): x for x in a}
            after = {json.dumps(x["path"], sort_keys=True): x for x in b}
            for k, x in after.items():
                y = before.get(k)
                # a new inode at the same path is a new file, even with the same bytes; a file
                # (not a folder: any new name in it moves its mtime) whose mtime alone moved was
                # written in place with the same bytes (a lock or offset file rewritten)
                if y is None or any(y.get(f) != x.get(f) for f in ("kind", "mode", "size", "sha", "raw_sha", "target", "dev", "ino")) or (
                        x.get("kind") != "dir" and y.get("mtime_rel") != x.get("mtime_rel")):
                    post_changed.append(x)
            removed += [before[k]["path"] for k in before if k not in after]
        for x in pre + post_changed:
            if x.get("big") or x.get("blob") is False or x.get("unreadable"):
                flags["partial"] = True
        plugin = ph.values.get("PLUGIN", b"")
        tmp = ph.values.get("TMP", b"\0")
        flags["plugin_in_state"] = bool(plugin) and plugin.startswith(tmp + b"/")
        # run.pl's tmp_base "repo": the case's temp folder lay under the repo's git-ignored tmp/,
        # not under a system temp folder (the publish lint treats those paths as ephemeral), so
        # a replay puts its own temp folder there too
        repo = ph.values.get("REPO")
        if not session and repo and tmp.startswith(repo + b"/"):
            flags["tmp_in_repo"] = True

        def io(v):
            if not isinstance(v, dict):
                return None
            if v.get("tty"):
                return {"tty": True}
            if v.get("withheld"):
                flags["partial"] = True
                return {"raw_sha": v["sha"], "size": v.get("size"), "blob": False, "withheld": v["withheld"]}
            sha, ok = self.enc_blob(ph, v["sha"], v.get("stored", True))
            if not ok:
                flags["partial"] = True
                return {"raw_sha": v["sha"], "size": v.get("size"), "blob": False}
            return {"sha": sha, "size": len(self.blobs.get(sha))}

        call = [held(a) if isinstance(a, dict) and "withheld" in a else bs_encode(env_ph.encode(bs_decode(a)))
                for a in raw.get("call", [])]
        if session and raw.get("hook") and self.transcript_outside(raw):
            flags["transcript_not_recorded"] = True
        launcher = bs_decode(raw.get("launcher", ""))
        rec = {
            "format": FORMAT,
            "id": "{}#{}".format("session" if session else m.get("case", "session"), tag or os.path.basename(raw_path)[:-5]),
            "case": None if session else m.get("case"),
            "tag": tag,
            "source": "session" if session or not m else "golden",
            "launcher": bs_encode(ph.encode(launcher)),
            "call": call,
            "hook": bool(raw.get("hook")),
            "cwd": bs_encode(ph.encode(bs_decode(raw.get("cwd", "")))),
            "env": env,
            "seams": {k: v for k, v in env.items() if k.startswith("STORE_TEST_")},
            "clock": {"elapsed_ms": int(round((float(raw["t1"]) - t0) * 1000)),
                      "t0": int(t0),
                      "now": bs_decode(env["STORE_TEST_NOW"]).decode("utf-8", "replace") if "STORE_TEST_NOW" in env else None,
                      "tz": bs_decode(env["TZ"]).decode("utf-8", "replace") if "TZ" in env else None},
            "stdin": io(raw.get("stdin")),
            "stdout": io(raw.get("stdout")),
            "stderr": io(raw.get("stderr")),
            "exit": raw.get("exit"),
            "signal": raw.get("signal"),
            "helper": helper,
            "vars": self.session_exprs(ph) if session else self.var_exprs(ph),
            "lens": dict({k: len(v) for k, v in ph.values.items() if k not in TOKEN_NAMES}, **real_lens(ph.values)),
            "roots": roots,
            "scope": scope,
            "pre": pre,
            "post": {"changed": post_changed, "removed": removed},
            "flags": flags,
        }
        # the last part of $TMP's path (run.pl's c<N>): the helper names a bucket after its cwd's
        # folder, so a replay ends its own temp folder with the same name
        t = ph.values.get("TMP", b"").rstrip(b"/")
        if not session and t:
            rec["tmp_name"] = bs_encode(t.rsplit(b"/", 1)[-1])
        # the test runner that stood in for Claude Code (run.pl's map): its pid shows as a
        # number in rows and file names, which placeholders do not cover (a JSON number stays a
        # number); its start time as $RUNNER_LSTART
        if not session and isinstance(m.get("RUNNER_PID"), int) and not isinstance(m.get("RUNNER_PID"), bool):
            rec["runner"] = {"pid": m["RUNNER_PID"]}
            if isinstance(m.get("RUNNER_LSTART"), str) and m["RUNNER_LSTART"]:
                rec["runner"]["lstart"] = m["RUNNER_LSTART"]
                # in epoch seconds too: lstart is local time in the zone it was made in, and a
                # replay elsewhere (another zone, a container) cannot read it back. run.pl makes
                # the text in the case's zone (UTC for a case with none) and names that zone in
                # its map (LSTART_TZ): read there, the text gives the start in any converting
                # zone. The start golden-record took for this runner (runner.json, under TZ=UTC)
                # is exact and is used when it is this runner's (the same pid, and the same text
                # or the same instant). Only raw captures of a run.pl before LSTART_TZ with no
                # runner.json of theirs are read in this process's zone, right only in the
                # recording host's zone (lstart_zone_guessed counts them)
                ri = self.runner
                zone = m.get("LSTART_TZ") if isinstance(m.get("LSTART_TZ"), str) and m.get("LSTART_TZ") else None
                in_zone = lstart_epoch(m["RUNNER_LSTART"], tz=zone) if zone else None
                if (ri and ri.get("pid") == m["RUNNER_PID"]
                        and (ri.get("lstart") == m["RUNNER_LSTART"] or (in_zone is not None and ri.get("start") == in_zone))
                        and isinstance(ri.get("start"), int) and not isinstance(ri.get("start"), bool)):
                    st = ri["start"]
                elif in_zone is not None:
                    st = in_zone
                else:
                    st = lstart_epoch(m["RUNNER_LSTART"])
                    self.lstart_zone_guessed += 1
                if st:
                    rec["runner"]["start"] = st
        return rec


def real_lens(values):
    """{"PLUGIN_REAL": n}: the length of $PLUGIN's real path, the form the helper prints (on
    macOS /var/... and /tmp/... are links into /private), so a replay can stage its plugin at a
    path of that length on any OS."""
    import sys
    v = values.get("PLUGIN")
    if not v:
        return {}
    if sys.platform == "darwin" and (v.startswith(b"/var/") or v.startswith(b"/tmp/")):
        v = b"/private" + v
    return {"PLUGIN_REAL": len(v)}


def raw_files(raw_root):
    d = os.path.join(raw_root, "raw")
    return sorted(os.path.join(d, f) for f in os.listdir(d) if f.endswith(".json")) if os.path.isdir(d) else []


# ---------------------------------------------------------------- tree restore

def _inside(path, root):
    """path is root or under it, compared by whole path parts."""
    path, root = os.path.normcase(path), os.path.normcase(root)
    return path == root or path.startswith(root.rstrip(os.sep) + os.sep)


def _no_dots(path):
    parts = re.split(r"[\\/]", path)
    return ".." not in parts and "." not in parts[1:]


def system_link(e, target, path, below):
    """Whether a pre-state link whose target leaves the replay folder may be restored: a case's
    stand-in for a system program (AT-RM-15/16's $TMP/nogit/<tool> -> /bin/<tool>, a PATH that
    holds no git): its target is an absolute path the record holds as it is (no placeholder),
    that is a file here (not a folder, not missing) the replaying user cannot write, in a folder
    they cannot write, and nothing in the pre-state lies below the link, so the restore writes
    nothing through it. The call reads it, as it did when recorded. The targets are the
    recording machine's (macOS /bin/launchctl and the like): on another system a missing one
    fails the record's restore, as it should."""
    t = bs_decode(e.get("target"))
    real = os.path.realpath(target) if os.path.isabs(target) else None
    # a system program: one the replaying user cannot write (no file of theirs, such as a
    # user-owned /opt/homebrew/bin tool, that a replayed call could then change)
    return (real is not None and b"$" not in t and bs_decode(e["path"]) not in below
            and os.path.exists(real) and not os.path.isdir(real) and not os.access(real, os.W_OK)
            and not os.access(os.path.dirname(real), os.W_OK))


# the largest unreadable file a restore fills to its recorded size (the cases' are a few KB)
UNREADABLE_FILL_MAX = 1 << 20


def _int_field(v):
    return isinstance(v, int) and not isinstance(v, bool)


def _write_new(path, data):
    """data into path, never following a link at its own name; the same inode on a rewrite."""
    flags = os.O_WRONLY | os.O_CREAT | os.O_TRUNC | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_BINARY", 0)
    fd = os.open(path, flags, 0o600)
    with os.fdopen(fd, "wb") as f:
        f.write(data)


# A JSON member that stores a file's inode (watch/sweep.pm `inode`, watch/cache.pm `ino`) or its
# "dev:ino" (reconcile.pm `ino`): what restore() rewrites to the restored file's numbers.
INO_MEMBER = re.compile(rb'("(?:ino|inode)"\s*:\s*)(?:"(\d+):(\d+)"|(\d+)(?![\d.eE]))')
# A JSON member that stores a process id (`pid`, `cc_pid`, ...): the test runner's is rewritten,
# a number or a string of digits (a lock owner record a case writes as `"pid": "$RUNNER_PID"`:
# WIN-ID-10's seq.lock, which lib/lock.pm reads as a number either way).
PID_MEMBER = re.compile(rb'("(?:pid|[A-Za-z0-9]+_pid)"\s*:\s*)(?:(\d+)(?![\d.eE])|"(\d+)")')
# A handoff's front-matter line that stores Claude Code's pid (`claude_pid: <pid>`, the
# handoff writer's key; WIN-ID-13's handoff names the test runner there): rewritten as PID_MEMBER.
FRONT_PID = re.compile(rb'(?m)^(claude_pid:[ \t]*)(\d+)(?=[ \t]*\r?$)')
# A sha256 in hex as a whole word: a digest of a restored file's bytes is rewritten.
DIGEST64 = re.compile(rb"(?<![0-9a-f])[0-9a-f]{64}(?![0-9a-f])")


def mtime_rel(mt, t0):
    """An entry's mtime_rel: mt (epoch seconds) from the call's start floored to whole seconds,
    an integer for a whole-second mt, else with its fraction (6 decimals, as the recorder
    writes it)."""
    rel = mt - int(t0)
    if isinstance(mt, int) or float(mt).is_integer():
        return int(rel)
    return round(rel, 6)


def restore_mtime_base(rec):
    """The time restore() writes mtimes from: the call's own start (clock.t0) when the call ran
    with the clock seam (STORE_TEST_NOW), so every file has its recorded mtime and the helper's
    test clock sees the same ages, the same cache keys (path|mtime|size) and prints the same
    mtimes; else None (now: the ages the real clock saw)."""
    c = rec.get("clock") or {}
    return c.get("t0") if c.get("now") is not None and isinstance(c.get("t0"), int) else None


def lstart_epoch(s, utc=False, tz=None):
    """Epoch seconds of a `ps -o lstart` time, or None: a text ps printed in this process's
    zone (time.mktime; in the repeated hour of a DST change it picks one of the two), with
    utc=True one ps printed under TZ=UTC (exact), or with tz (an IANA name such as Etc/GMT-3 or
    America/New_York) one ps printed under TZ=tz, read in that zone whatever this process's is
    (the earlier instant in a repeated hour; None where this machine has no data for tz, or
    for a weekday that is not its date's)."""
    import calendar, time
    if not isinstance(s, str) or not s.strip():
        return None
    try:
        t = time.strptime(" ".join(s.split()), "%a %b %d %H:%M:%S %Y")
    except (ValueError, OverflowError):
        return None
    # strptime takes %a as given: a weekday that is not its date's is no such text
    if t.tm_wday != calendar.weekday(t.tm_year, t.tm_mon, t.tm_mday):
        return None
    fixed = posix_fixed_offset(tz) if tz is not None else None
    if fixed is not None:
        return int(calendar.timegm(t)) - fixed
    if tz is not None and tz not in ("UTC", "Etc/UTC"):
        import datetime
        try:
            import zoneinfo
            z = zoneinfo.ZoneInfo(tz)
        except Exception:    # no zoneinfo (Python < 3.9), no data for tz, or a name it refuses
            return None
        return int(datetime.datetime(*t[:6], tzinfo=z).timestamp())
    try:
        return int(calendar.timegm(t) if utc or tz is not None else time.mktime(t))
    except (ValueError, OverflowError):
        return None


POSIX_FIXED = re.compile(r"<([+-]?[0-9]{2,4}|[A-Za-z]{3,})>([+-]?)([0-9]{1,2})(?::([0-9]{2}))?|([A-Za-z]{3,})([+-]?)([0-9]{1,2})(?::([0-9]{2}))?")


def posix_fixed_offset(tz):
    """The UTC offset in seconds east of a POSIX TZ string with a fixed offset and no DST rule
    (`<+03>-3`, `<+0530>-5:30`, `UTC0`, `GMT0`: the forms run.pl hands a helper for a fixed zone,
    which need no zone data; the POSIX sign is west of UTC), else None."""
    if not isinstance(tz, str):
        return None
    m = POSIX_FIXED.fullmatch(tz[1:] if tz.startswith(":") else tz)
    if not m:
        return None
    g = m.groups()
    sign, h, mi = (g[1], g[2], g[3]) if g[2] is not None else (g[5], g[6], g[7])
    secs = int(h) * 3600 + int(mi or 0) * 60
    return secs if sign == "-" else -secs


def lstart_text(epoch, tz):
    """`ps -o lstart` text of epoch seconds in the zone tz (single spaces: `Wed Oct 28 15:20:00
    2026`), or None when tz is no zone this machine can read (zoneinfo, or a POSIX fixed offset)."""
    import calendar, datetime, time
    if epoch is None:
        return None
    off = posix_fixed_offset(tz)
    if off is None:
        if tz in ("UTC", "Etc/UTC"):
            off = 0
        else:
            try:
                import zoneinfo
                d = datetime.datetime.fromtimestamp(epoch, datetime.timezone.utc).astimezone(zoneinfo.ZoneInfo(tz))
                off = int(d.utcoffset().total_seconds())
            except Exception:
                return None
    t = time.gmtime(epoch + off)
    return "{} {} {} {}".format(time.strftime("%a %b", t), t.tm_mday, time.strftime("%H:%M:%S", t), t.tm_year)


def start_utc(pid):
    """The start of process pid in epoch seconds, from `ps -o lstart` under TZ=UTC (no zone or
    DST guess), or None (no ps, no such process)."""
    import subprocess
    try:
        r = subprocess.run(["ps", "-o", "lstart=", "-p", str(pid)], capture_output=True, text=True, timeout=10,
                           env=dict(os.environ, TZ="UTC", LC_ALL="C"))
    except (OSError, subprocess.TimeoutExpired):
        return None
    return lstart_epoch(" ".join(r.stdout.split()), utc=True) if r.returncode == 0 else None


class Stopped(RecordError):
    """restore() was told to stop (its `stop` callable returned true): a replay ending on a signal."""


def restore(rec, blobs, values, base_root, mtime_base=None, runner=None, info=None, stop=None, rewrite=None,
            dev_of=None, text_values=None):
    """Write the record's pre-state under the placeholder values given (the replay's own folders);
    returns the decoder. Files get their bytes (placeholders filled), modes and mtimes (relative
    to mtime_base, else to now, as recorded); links their targets; an `other` entry recorded as a
    FIFO (or, in a record made before the recorder named the kind, any `other` entry) becomes a
    FIFO where the OS has them, and a socket or device stops the restore; folders their modes last.
    A restored file is a new file with a new inode: a JSON member `ino` or `inode` in a restored
    file that holds a recorded file's inode (or "dev:ino") gets the restored file's numbers, so
    the helper finds the file it recorded as the same file (records whose entries carry `ino`).
    Its bytes are the recorded ones with this machine's placeholder values, so their sha256 can
    differ: a whole-word sha256 in a restored text file that is a recorded file's digest
    (`raw256`) becomes the restored file's (an evidence MANIFEST row, evidence-index.tsv), so a
    check of a copy against its digest passes as it did. `runner` ({pid, start}: the replaying
    test runner) takes the recorded runner's place: its pid in JSON pid members, its pid and
    start time in a by-pid/<pid>-<start> name, and its pid (4 digits or more) wherever else a
    path holds it as a whole word, where the runner rule reads it (a case's
    $TMP/proc/$RUNNER_PID/stat, by-pid/$RUNNER_PID-0.live-<sid8>.json, a load record
    <epoch>_$RUNNER_PID-<start>_...: HT-WA-03, E-5, V013-VS-08 and -10, which run.pl fills with
    its own pid), so the helper finds the path the case made for its runner.
    Nothing is written outside base_root: a path with a `.` or `..` part, a
    folder whose real path leaves base_root (a link on the way), or a link whose target leaves
    it raises RecordError. Folders are made one part at a time, each part checked before the
    next is made, so no folder appears outside either; a link's target is resolved from the real
    path of its folder, and every link is checked once more after the whole tree is written;
    files are opened without following a link at their own name. Paths under no placeholder of
    base_root are skipped, as before.
    `info` (a dict), when given, gets what was restored: {real path: {kind, dev, ino, mode (the
    restored permission bits as the walk writes them, "0644"), mtime (the restored mtime, epoch
    seconds), and for a file raw256, the sha256 of its restored bytes}}, so a replay can tell which
    files the call then kept, replaced or named by their old digest or inode, and which it left
    or moved as they were (the drain-subset rule compares a left or put-back entry's mode with it).
    `stop` (a callable), when given, is asked before each entry is written: true raises Stopped,
    so a replay that got a signal leaves a big pre-state half written instead of finishing it.
    `rewrite` (a callable on bytes), when given, is applied to each path and to each text file's
    bytes once its placeholders are filled (a replay's stand-in for pid 1: replay_os.swap_pid).
    `dev_of` (a callable (st_dev, path) -> int), when given, is the device number the helper
    under test reads for a restored file: what a "dev:ino" rewrite and `info` hold (an MSYS
    helper on Windows numbers a volume otherwise than Python does). `text_values` (a callable on
    a pre-state file's placeholder path text), when given and it returns values ({name: bytes}),
    fills that file's placeholders with them instead of `values` (an MSYS helper's own state
    files: its roots in MSYS spelling); its path is still `values`'.
    This confines the restore only. A replay runs the record's own env (PERL5OPT and the rest)
    and may run a launcher kept in the record's state, so only records you made are
    replayed (tests/golden/FORMAT.md)."""
    import stat as S
    import time
    ph = Placeholders(values)
    now = time.time() if mtime_base is None else mtime_base
    # the recorded test runner -> the replaying one (its pid in pid members, its pid and start
    # time in a by-pid/<pid>-<start> name), so the helper finds the Claude Code stand-in that
    # wrote those files alive, as it did when recording
    old_run = rec.get("runner") or {}
    swap = None
    if runner and isinstance(old_run.get("pid"), int) and runner.get("pid") and runner["pid"] != old_run["pid"]:
        swap = (old_run["pid"], runner["pid"])
    old_start = old_run.get("start") if isinstance(old_run.get("start"), int) else lstart_epoch(old_run.get("lstart"))
    new_start = runner.get("start") if runner else None
    pid_start = None
    if swap and old_start and new_start:
        pid_start = (re.compile(rb"(?<![0-9])" + ("{}-{}".format(swap[0], old_start)).encode() + rb"(?![0-9])"),
                     "{}-{}".format(swap[1], new_start).encode())
    # the recorded runner's pid in the path parts where a case names its runner's process (no
    # other number that happens to equal it, a year or a UUID group): a stand-in /proc folder
    # ($TMP/proc/<pid>: STORE_TEST_PROC_ROOT), a by-pid/<pid>-<start> record and a load record's
    # <epoch>_<pid>-<start>_... name whose start is a case's own (not the runner's)
    # (4 digits or more, as the runner rule reads a pid in a compared path: helper-replay
    # pid_word_rx)
    pid_word = None
    if swap and swap[0] >= 1000:
        q = str(swap[0]).encode()
        pid_word = (re.compile(rb"(?:(?<=/proc/)" + q + rb"(?=/|\Z)|(?<=/by-pid/)" + q + rb"(?=-[0-9])"
                               rb"|(?<=_)" + q + rb"(?=-[0-9]+_[^/]*\.json\Z))"),
                    str(swap[1]).encode())
    # the case's process table (STORE_TEST_PROC_STARTS, lib/identity.pm start_epochs: `<pid>
    # <epoch>` lines) lists the runner's pid with the start its load records' names hold: the
    # same swap there, so the helper finds the renamed record's process running
    starts_file = None
    sv = (rec.get("env") or {}).get("STORE_TEST_PROC_STARTS")
    if swap and sv is not None:
        try:
            starts_file = ph.decode(bs_decode(sv))
        except RecordError:
            starts_file = None
    starts_line = re.compile(rb"(?m)^([ \t]*)" + str(swap[0]).encode() + rb"(?=[ \t]+(?:[0-9]+|\?)[ \t\r]*$)") if swap else None
    # the case's Windows process world (0.1.17's WIN-ID cases, lib/identity.pm): its winpid map
    # (STORE_TEST_WINPIDS: `<winpid> <pid>` lines) maps a Claude Code winpid to the runner's MSYS
    # pid, and its stand-in /proc (STORE_TEST_PROC_ROOT) holds <pid>/stat, whose first word is
    # that pid: the same swap in those two files only (the folder name is pid_word's), so the
    # helper maps the winpid to the replaying runner's live pid, as it mapped it to the
    # recording's
    def env_path(name):
        v = (rec.get("env") or {}).get(name)
        if not swap or v is None:
            return None
        try:
            return ph.decode(bs_decode(v))
        except RecordError:
            return None
    winpids_file = env_path("STORE_TEST_WINPIDS")
    proc_stat = env_path("STORE_TEST_PROC_ROOT")
    if proc_stat is not None:
        proc_stat = proc_stat.rstrip(b"/") + b"/" + str(swap[0]).encode() + b"/stat"
    winpid_line = re.compile(rb"(?m)^([ \t]*[0-9]+[ \t]+)" + str(swap[0]).encode() + rb"(?=[ \t\r]*$)") if swap else None
    stat_head = re.compile(rb"\A([ \t]*)" + str(swap[0]).encode() + rb"(?= \()") if swap else None
    real_root = os.path.realpath(base_root)
    dirs = []
    links = []
    files = []
    names = {}
    # the recorded paths that lie below another entry's path (a link with entries below it leads
    # the restore on through it)
    below = set()
    for x in rec["pre"]:
        q = bs_decode(x["path"])
        while b"/" in q:
            q = q.rsplit(b"/", 1)[0]
            below.add(q)

    def checked_dir(d):
        """d made part by part under base_root; a part that is a link must stay inside."""
        rel = os.path.relpath(d, base_root)
        cur = base_root
        os.makedirs(base_root, exist_ok=True)
        for part in ([] if rel == os.curdir else re.split(r"[\\/]", rel)):
            if part in ("", os.curdir):
                continue
            cur = os.path.join(cur, part)
            try:
                st = os.lstat(cur)
            except FileNotFoundError:
                os.mkdir(cur, 0o700)
                st = os.lstat(cur)
            if S.S_ISLNK(st.st_mode):
                if not _inside(os.path.realpath(cur), real_root):
                    raise RecordError("restore: {} leaves the replay folder".format(cur))
                if not os.path.isdir(cur):
                    raise RecordError("restore: {} is not a folder".format(cur))
            elif not S.S_ISDIR(st.st_mode):
                raise RecordError("restore: {} is not a folder".format(cur))
        if not _inside(os.path.realpath(d), real_root):
            raise RecordError("restore: {} leaves the replay folder".format(d))
        return d
    for e in sorted(rec["pre"], key=lambda x: len(bs_decode(x["path"]))):
        if stop is not None and stop():
            raise Stopped("restore: stopped")
        p = ph.decode(bs_decode(e["path"]))
        if rewrite is not None:
            p = rewrite(p)
        if pid_start:
            p = pid_start[0].sub(pid_start[1], p)
        if pid_word:
            p = pid_word[0].sub(pid_word[1], p)
        path = os.fsdecode(p)
        if not _inside(path, base_root):
            continue
        if not _no_dots(path[len(base_root):]):
            raise RecordError("restore: {!r} has a . or .. part".format(path))
        kind = e["kind"]
        if kind == "dir":
            checked_dir(path)
            dirs.append((path, e))
            continue
        parent = checked_dir(os.path.dirname(path))
        if kind == "link":
            target = ph.decode(bs_decode(e["target"]))
            target = os.fsdecode(rewrite(target) if rewrite is not None else target)
            # from the folder's real path: a folder reached through a link inside the replay
            # folder may sit higher up than its path says, and `..` climbs from there
            dest = target if os.path.isabs(target) else os.path.join(os.path.realpath(parent), target)
            out = not _inside(os.path.realpath(dest), real_root)
            if out and not system_link(e, target, path, below):
                raise RecordError("restore: the link {} points outside the replay folder ({})".format(path, target))
            if os.path.lexists(path):
                os.unlink(path)
            os.symlink(target, path)
            if not out:
                links.append((path, target))
            continue
        if kind == "other":
            # a FIFO is what the cases make (a file the helper must refuse to read); a socket
            # or a device cannot be made here, and a FIFO in its place would block an open
            # where the recorded call failed at once
            sub = e.get("other", "fifo")
            if sub != "fifo":
                raise RecordError("restore: {} was a {} when recorded; only a FIFO can be restored".format(path, sub))
            if hasattr(os, "mkfifo") and not os.path.lexists(path):
                os.mkfifo(path, 0o600)
                os.chmod(path, int(e["mode"], 8))
                t = now + e.get("mtime_rel", 0)
                os.utime(path, (t, t))
            continue
        if kind != "file":
            continue
        if e.get("sha") and blobs.has(e["sha"]):
            data = blobs.get(e["sha"])
            if b"\0" not in data:
                tv = text_values(bs_decode(e["path"]).decode("utf-8", "surrogateescape")) if text_values else None
                data = ph.decode(data, tv) if tv is not None else ph.decode(data)
                if rewrite is not None:
                    data = rewrite(data)
                if starts_file is not None and ph.decode(bs_decode(e["path"])) == starts_file:
                    data = starts_line.sub(lambda m: m.group(1) + str(swap[1]).encode(), data)
                if winpids_file is not None and ph.decode(bs_decode(e["path"])) == winpids_file:
                    data = winpid_line.sub(lambda m: m.group(1) + str(swap[1]).encode(), data)
                if proc_stat is not None and ph.decode(bs_decode(e["path"])) == proc_stat:
                    data = stat_head.sub(lambda m: m.group(1) + str(swap[1]).encode(), data)
        elif e.get("unreadable") and _int_field(e.get("size")) and 0 <= e["size"] <= UNREADABLE_FILL_MAX:
            # a file the case made unreadable (mode 0000: AT-ON-01's settings.json, AT-AP-02's
            # transcript): the recorder could not read its bytes either, so it gets its recorded
            # size in NUL bytes, which its mode keeps the helper from reading, as when recorded
            data = b"\0" * e["size"]
        else:
            data = b""
        # a second name of a file restored before (the same recorded device and inode, the same
        # bytes): a hard link to it, as the case made it (AT-SW-02, AT-VD-03: a settings.json
        # with a second name, which the settings writer refuses and the consent rule reads as
        # the same file)
        same = names.get((e.get("dev"), e["ino"])) if _int_field(e.get("ino")) else None
        if same is not None and same[1] == e.get("sha") and hasattr(os, "link"):
            if os.path.lexists(path):
                os.unlink(path)
            os.link(same[0], path)
        else:
            _write_new(path, data)
            if _int_field(e.get("ino")):
                names.setdefault((e.get("dev"), e["ino"]), (path, e.get("sha")))
        files.append((path, e, data))
    # a link made later can change where an earlier one leads (a folder link on its path)
    for path, target in links:
        if not _inside(os.path.realpath(path), real_root):
            raise RecordError("restore: the link {} points outside the replay folder ({})".format(path, target))
    # what the pre-state stores about its own files and processes -> the restored ones (only
    # once every file exists): inodes, the test runner's pid, digests of the files' bytes
    ids = {}
    for path, e in [(p, x) for p, x, _ in files] + dirs:
        if isinstance(e.get("ino"), int):
            st = os.lstat(path)
            ids[(e.get("dev"), e["ino"])] = (dev_of(st.st_dev, path) if dev_of else st.st_dev, st.st_ino)
    by_ino = {}
    for (dev, ino), new in ids.items():
        by_ino.setdefault(ino, []).append(new)

    def renum(m):
        if m.group(4) is not None:
            hit = by_ino.get(int(m.group(4)))
            return m.group(1) + str(hit[0][1]).encode() if hit and len(hit) == 1 else m.group(0)
        new = ids.get((int(m.group(2)), int(m.group(3))))
        return m.group(1) + '"{}:{}"'.format(new[0], new[1]).encode() if new else m.group(0)

    def repid(m):
        if m.group(2) is not None:
            return m.group(1) + str(swap[1]).encode() if int(m.group(2)) == swap[0] else m.group(0)
        return m.group(1) + b'"' + str(swap[1]).encode() + b'"' if int(m.group(3)) == swap[0] else m.group(0)
    contents = {path: data for path, _, data in files}
    # each file's digest as the other files hold it now (first: as recorded)
    held = {path: e["raw256"] for path, e, data in files if isinstance(e.get("raw256"), str) and b"\0" not in data}
    for _ in range(4):
        digests = {}
        for path, d in held.items():
            cur = sha256(contents[path])
            if cur != d:
                digests[d.encode()] = cur.encode()
                held[path] = cur
        changed = False
        for path, e, _ in files:
            data = contents[path]
            if b"\0" in data:
                continue
            new = data
            if ids and (b'"ino"' in new or b'"inode"' in new):
                new = INO_MEMBER.sub(renum, new)
            if swap and b'pid"' in new:
                new = PID_MEMBER.sub(repid, new)
            if swap and b'claude_pid:' in new:
                new = FRONT_PID.sub(repid, new)
            if digests:
                new = DIGEST64.sub(lambda m: digests.get(m.group(0), m.group(0)), new)
            if new != data:
                contents[path] = new
                _write_new(path, new)
                changed = True
        if not changed:
            break
    for path, e, _ in files:
        os.chmod(path, int(e["mode"], 8))
        t = now + e.get("mtime_rel", 0)
        os.utime(path, (t, t))
    for path, e in sorted(dirs, key=lambda x: -len(x[0])):
        t = now + e.get("mtime_rel", 0)
        try:
            os.utime(path, (t, t))
            os.chmod(path, int(e["mode"], 8))
        except OSError:
            pass
    if info is not None:
        for path, kind in [(p, "file") for p, _, _ in files] + [(p, "dir") for p, _ in dirs] + [(p, "link") for p, _ in links]:
            try:
                st = os.lstat(path)
            except OSError:
                continue
            info[path] = {"kind": kind, "dev": dev_of(st.st_dev, path) if dev_of else st.st_dev, "ino": st.st_ino,
                          "mode": octal(st.st_mode & 0o7777), "mtime": st.st_mtime}
            if kind == "file":
                info[path]["raw256"] = sha256(contents[path])
    return ph
