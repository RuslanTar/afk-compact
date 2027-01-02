"""tools/lib/normalize.py: compare call records and helper outputs under tests/golden/NORMALIZE.json.
Python 3.9+, standard library only.

A rule names one kind of value that differs between two runs of the same call for a reason that
is not a behaviour difference (a pid, the clock, a random nonce, a file's inode, the host), says
why it is safe to set aside and what is still compared, and says how it is neutralised. Kinds:
  mask           every match of `pattern` becomes the token `as` (a template: \\1 keeps group 1)
  rename        every distinct value becomes <id#k>, k counting distinct values in the order they
                 first show within one call (see prime), so a value that is the same in two places
                 must still be the same after renaming. The values are the matches of `pattern`
                 (group 1), or, with `define`, the values a definition establishes: a JSON string
                 member named in define.keys whose whole value matches define.value, or group 1 of
                 a define.text match anywhere; then every whole-word occurrence of a defined
                 value is renamed wherever it shows (file names, JSON keys, text), and with
                 `prefix: n` also its first n characters as a whole word (<id#k/n>). With
                 `pin: "inputs"` a defined value the call was given (its stdin, arguments,
                 environment or pre-state) keeps its literal in a replay: there it is the same on
                 both sides, so only values the call drew itself are renamed. `forms: ["sid8"]`
                 also renames a value's session-id short form (skills/ctx.pm sid8: its letters
                 and digits, lower-cased, the first 8) as a whole word (<id#k/8>)
  keys           JSON members with these names (any depth; "*suffix" matches a name ending so;
                 `under` names objects whose every scalar member counts) get their value replaced
                 by the token, keeping its JSON type
  duration       a duration the call measured on the real clock (also `texts`: {pattern, where},
                 group 1 the ms a text prints, set aside within the same bound): a member named in `keys` of a row
                 (an object with an `ev` member) whose ev is one of `events`, and every scalar
                 member of an object named in `under` that is in such a row or in no row at all (a
                 document such as the checkpoint's own stdout); between two recordings also the
                 `under` members of rows whose ev is one of `copied` (a row that copies a duration
                 an earlier call measured: a replay restores that call's file, so there the copy is
                 compared exactly). In a replay only a number from 0 to the longer of the two
                 calls' run times plus slack_ms is set aside; anything else is compared exactly
  budget-left    what is left of a hook's real-clock budget for a phase (hook.pl _stop_left:
                 min(cap, budget_ms - reserve_ms - keep - the time since the helper started), at
                 least floor): `items` ({key, cap, keep, floor, pattern, where}) name a row
                 member (a row whose ev is one of `events`) and a text (pattern, group 1 the ms)
                 that hold it. A value within that range on its own side (the budget widened by
                 the record's seam_widen value, the start moved back by its seam_ago value; in a
                 replay the time since the start at most the longer call's run time plus
                 slack_ms) becomes <budget-left:KEY>; any other value is compared as it is;
                 `silent_at_cap`: a trace line the helper writes only for a value under the
                 cap, which in a replay one side may have and the other not
  age            `locate`'s age line (`pattern`, group 1 the age as printed) in a text that also
                 holds the date it counts from (`date`, group 1 an ISO 8601 time): it becomes the
                 token `as` when it is what skills/locate.pm _age prints for some now in that
                 side's own run (clock.t0 to t1 + 1 s), else it stays as it is
  digest-of     JSON members (`members`: {key, of: [sibling member names], sep} or {key,
                 window: {path, offset, max}}) that hold a sha256 the helper computed over its own
                 text: the named sibling string members joined by sep, or the up to max bytes
                 before offset of the listed file the sibling path member names. On a side that
                 can give that text's raw bytes (the replay's own result, which carries its
                 decoder; a text with no placeholder) the value must be that digest: then
                 <sha256:of:NAMES> or <sha256:window:MEMBER>, else <sha256:other>. A side that
                 cannot (a recording whose text holds a placeholder: its paths are not kept)
                 gives the same token, as sha8-of counts such a stdout as its own
  sha8-of       JSON members with these names hold the first 8 digits of the sha256 of the
                 call's stdout (`of`) or a value the call was given: in a replay a value its
                 inputs hold keeps its literal (between two recordings: <sha8:given>); else
                 <sha8:stdout> when it is that side's stdout's sha8 (or that cannot be known: the
                 record keeps only a placeholder form of a stdout holding a placeholder), and
                 <sha8:other> when it is neither
  pid            JSON members with these names: the test runner's pid becomes <runner-pid>; in a
                 replay a pid the call was given keeps its literal; 0, 1 and negative numbers
                 (no process, init, an error value) keep their literal; any other pid becomes <pid>
  pid-file       a file with one of these names whose whole content is one decimal number of 2
                 or more, with the same whitespace around it on both sides
  runner         the test runner's pid and its start time (epoch seconds) as whole words
  file-identity  inode numbers (JSON members named in keys, as a number or "dev:ino", and whole
                 numbers of at least min_digits digits in text) become <ino:PATH>, the path of the
                 listed entry with that inode (the record's own entries; a replay's own tree and
                 restored state), <ino:PATH@pre> for the version the call replaced (unless a file that is
                 there now has the number again); a "dev:ino"
                 must match the device too when the entries carry devices
  wall-clock     a time read from the real clock: ISO 8601 with an offset, "YYYY-MM-DD HH:MM
                 +ZZZZ", RFC 2822, "YYYY-MM-DD_HH-MM-SS" and 10-digit epoch seconds that fall
                 between back_s before either call's start (clock.t0) and ahead_s after its end
                 (in paths: ahead_s on both sides) become <wall-clock:SHAPE> (SHAPE: the time as
                 written with its digits as D and its zone literal, or <tz-offset:FORM> when the
                 zone is the offset the record's own TZ has at that instant, so the format, the
                 fraction's length and the zone's form are compared exactly and a DST change
                 between recording and replay is not a difference), and each pair of them is then
                 compared: the same instant, or the same instant relative to its own call's
                 start within setup_s plus both calls' run times plus 2 seconds, plus the
                 format's precision (two calls less than close_s apart: the same instant only;
                 in a replay of a test-clock call, a pair where either time is a pre-state
                 file's recorded mtime, which the restore wrote back exactly and no file the
                 call wrote also has: the same instant only). A zoneless stamp's instant is
                 read in the record's TZ when it has one. A test-clock time is the same in both runs; a real time where a test-clock time
                 was due is days off. In a replay a time the call's inputs hold, as written,
                 keeps its literal, unless it falls in the recorded call's own run (from its
                 start, clock.t0, or the start of t0's minute for a form without seconds, to 1 s
                 after its end; a zoneless stamp read in the record's TZ): there it
                 could be the recorded helper's own fresh reading in the same second
  redacted-temp  a high-entropy redaction marker followed by the rest of this side's own temp
                 folder path (up to and including its last part, the record's tmp_name; in a
                 replay a suffix of the replay's own $TMP real path) becomes the token; the rest
                 of the path after it, and any text after a marker that is not that, stay
  link-mode      a symbolic link's own mode is not compared (its target is)
  content-hash   a sha256 (64 digits, or its first 8 as a whole word) that is the digest of a
                 listed file's bytes as the call saw them (raw256) becomes <sha256:PATH> (PATH@pre:
                 the version before the call, when the call changed it)
  sorted-by      lists the helper sorts by a drawn value (`lists`: a path pattern with `member`, the
                 member whose entries of a JSON-lines file are sorted, or `at`, the dotted place of a
                 list) are compared in the order of their normalised entries, and the file is
                 numbered last
  git-index      a git index file (.git/index, .git/worktrees/*/index) is compared as its entries
                 without git's stat cache (ctime, mtime, dev, ino, uid, gid); whether the call
                 kept or replaced it, its mode and its mtime class are compared as for any file,
                 except for a call in refresh_calls (a command name, or {cmd, unless_flag}:
                 that command without that bool flag) that refreshed it where the other side did
                 not (a replay: recorded kept, replayed replaced; two recordings: either way),
                 and the mode between two recordings
  git-history    commit and tag ids of the call's own git folders become <commit:C> (C from the
                 object with its times and the ids it names made canonical, so two runs that
                 committed the same trees with the same messages get the same C), short ids
                 <commit:C/n>; loose objects are compared by name (their name is their content's
                 hash), the fan-out folders they imply are not listed, reflog times are masked
  len-shift      JSON members with these names (byte counts, offsets) may differ by q times the
                 difference in $TMP's length between two records, q at most max_multiple and,
                 for the `exact` names (byte counts), the number of $TMP-rooted placeholders in
                 one text either record holds, for the others (offsets) at most the largest
                 such number (only between two recordings: a replay pads $TMP to the recorded
                 length); an offset that `texts` names ({file, at, text}: the JSON file and
                 dotted place it is at, the text it points into), between two recordings and in
                 a replay, also by exactly the signed sum of the width differences of the
                 real-clock durations (the duration rule's members) in that text whose line ends
                 at or before it; any other offset gets no such move
  masked-width   a JSON member with these names (`keys`) inside an object named in `under` (the
                 log folder's size in MB: the offsets' and gsd state's `watch_mb.mb`) may differ by
                 at most, for each member name of `members` (pid, ino, dev: numbers the pid and
                 file-identity rules mask), the larger side's count of such members in its files
                 times the difference between the widest and the narrowest of their values either
                 side holds: the folder's files carry pids and inodes whose widths vary between
                 runs, which those rules mask in the files but not in a byte total over them
                 (`objects`: every number that is a member of a flat object of these names
                 counts as "<object>.<name>" the same way, whatever its value: checkpoint_ms's
                 real-clock durations, the earlier total's own text in watch_mb)
  env            these environment variables are not compared
  field          these record fields are not compared
  timing         no value rule: records whose result depends on the host's speed (a real-clock
                 budget); tools/helper-replay reports a failure of one of them as TIMING, apart
                 from pass and fail, when its replay ran at least the budget the record ran with:
                 budget_ms, or the value of the env variable `seam` when the record sets it (see
                 there)
  drain-subset   a folder `folder` names (a regex of the whole normalised path) whose entries
                 a call takes a batch of in readdir order (unspecified): the two post-states may
                 differ in which entries are left and which went back to `dest` (the regex's
                 expansion), when both took as many, put back as many, and gave each entry both
                 took the same fate; an entry only one side put back must be its pre-state
                 entry moved (bytes, mode and mtime), one only one side left must be as it was
  budget-cut     a process's patterns that its real-clock budget left unrun (`markers`: a regex
                 of the whole normalised path of each one's once-marker, groups session, key,
                 position): the two sides may cut at another position, when each side's markers
                 of a key are empty files at every position from its cut to the same last one,
                 and its log (`log`, the regex's expansion) holds one `row` (with that key and
                 position) for each position only it cut, and the other side's log none; those
                 markers and rows are set aside. A cut at or below `floor` (the first pattern) on
                 one side only is a difference; `records` (whole record ids) scopes the rule
  slow-note      the note (`markers`: a regex of its whole normalised path) of a pattern that a
                 busy machine stopped once and that matched on the second try: one side of a
                 replay may have it, a file of one line `<text length> <cpu ms>` with less CPU
                 time than `cpu_share` of `limit_ms`; `records` scopes the rule
  zip-members    a zip archive at a path `paths` names (path patterns) is compared member by
                 member: names, order, header fields and bytes equal, apart from the top-level
                 JSON members `members`.<member>.duration_keys names (a real-clock duration in
                 ms: the report zip's manifest.json `ms`), each a whole number of at least 0 (in a
                 replay at most the duration bound)
  same-bytes-mtime  no value rule: for the records (`records`, regexes of the whole id) and files
                 (`paths`, path patterns) it names, a file's mtime class "written during the call"
                 on one side and "kept from before the call" on the other is not a difference when
                 on both sides the call kept it as the same file (inode) and its bytes after the
                 call are its bytes before it (a rewrite in place that changed nothing: whether
                 its mtime moves is the file system's)
Limits: "when": "no-clock" (only calls that ran without STORE_TEST_NOW); "where": a list of
stdout, stderr, content, content:git-log, paths, json; "only": "compare" (only when two
recordings are compared, tools/golden-record --compare: values that come from the fixture's own
randomness, which a replay restores as recorded and so compares exactly).

Comparison (diff_records, mode "replay" or "compare"): exit code; arguments and working folder;
stdout and stderr bytes after the rules, and when they are JSON (or JSON lines) the JSON type at
every path (typed check, on the structure with only its keys normalised: a number where a string
was expected is a difference even after masking), then the values after the rules, then the bytes
(json_form: key order, whitespace, duplicate keys, number and escape forms, blank lines and the
final newline, with only what the rules cover replaced); the post-state: the set of created,
changed and removed paths (two paths the rules make alike are a difference, never paired), each
file's kind, mode (with windows=True, a replay on Windows, only the read-only bit: Windows keeps
no other mode bit, and os.stat reports 0666 or 0444 for a file, 0777 or 0555 for a folder) and
normalised content, whether the call kept each file it found as the same file (inode) or
replaced it, and each file's mtime by its class (written during the call's
own run, kept from before the call, or other; the classes a time fits must meet); binary
content (a NUL byte) byte for byte. Each difference names the first place it shows (for JSON,
the first differing path).
"""
import calendar, difflib, hashlib, json, math, re, time, zlib

TYPE = {dict: "object", list: "array", str: "string", bool: "boolean", int: "number", float: "number", type(None): "null"}
NOT_WORD = rb"(?<![0-9A-Za-z])"
END_WORD = rb"(?![0-9A-Za-z])"


# What any rule could change has one of these shapes, or matches a rule's own pattern (masks,
# define texts): a whole hex word of 6 to 64 digits (git ids, sha256 digests, nonces and their 6-digit form,
# the hex part of anon-, uuid and alert ids, always after a non-alphanumeric byte), a run of 4
# to 20 digits (pids, inodes, epoch seconds, a time zone), a date. A big text with none of them
# is the same after every rule, on either side (inert), and is not scanned again; it defines no
# value either (define_text), and as an input pins none but a PID_LSTART pid (pinned_inputs). A rule whose values have another shape must add it here.
SHAPES = [rb"(?<![0-9A-Za-z])[0-9a-f]{6,64}(?![0-9A-Za-z])", rb"(?<![0-9])[0-9]{4,20}(?![0-9])",
          rb"[0-9]{4}-[0-9]{2}-[0-9]{2}"]
_INERT = {}
# A pid the call was given in STORE_TEST_CLAUDE_PID=<pid>:<lstart> (pinned_inputs): its 2 or 3
# digit form has none of the shapes above; every other text pinned_inputs reads (the define
# texts, HEX8, ISO, HUMAN, RFC2822, FILESTAMP, EPOCH) has one. Every match holds PID_HINT.
PID_LSTART = re.compile(rb"(?<![0-9])([0-9]{2,9})(?=:[A-Z][a-z]{2} )")
PID_HINT = re.compile(rb":[A-Z][a-z]{2} ")


class Rules(list):
    """The loaded rules, with the shape test of inert texts: shape (one pattern) and shapes (the
    same patterns one by one: a big text is searched about twice as fast one pattern at a
    time as with all of them at each byte)."""
    shape = None
    shapes = None


def _inert(b, rules, kind="shape"):
    """A text of 64 KiB or more that no rule could change (kind "shape"), or that pins no input
    value either (kind "input": no PID_LSTART too); a text's shape search is made once and kept."""
    shapes = getattr(rules, "shapes", None)
    if len(b) < 65536 or shapes is None:
        return False
    v = _INERT.get(b)
    if v is None:
        if len(_INERT) > 256:
            _INERT.clear()
        v = _INERT[b] = not any(rx.search(b) for rx in shapes)
    if v and kind == "input":
        return PID_HINT.search(b) is None or PID_LSTART.search(b) is None
    return v


def load(path):
    with open(path, encoding="utf-8") as f:
        doc = json.load(f)
    rules = Rules()
    for r in doc["rules"]:
        r = dict(r)
        if "pattern" in r:
            r["rx"] = re.compile(r["pattern"].encode("utf-8"))
        d = r.get("define")
        if d:
            r["def_text"] = [re.compile(p.encode("utf-8")) for p in d.get("text", [])]
            r["def_keys"] = set(d.get("keys", []))
            r["def_value"] = re.compile(d.get("value", r"[\s\S]+"))
        if r["kind"] == "pid-file":
            r["name_rx"] = [re.compile(_glob(n)) for n in r.get("names", [])]
        if r["kind"] == "age":
            r["date_rx"] = re.compile(r["date"].encode("utf-8"))
        if r["kind"] in ("duration", "budget-left"):
            r["text_rx"] = [(re.compile(t["pattern"].encode("utf-8")), t) for t in r.get("texts", []) + r.get("items", [])
                            if t.get("pattern")]
        rules.append(r)
    pats = list(SHAPES)
    for r in rules:
        if "pattern" in r:
            pats.append(r["pattern"].encode("utf-8"))
        pats += [rx.pattern for rx, _ in r.get("text_rx", [])]
        pats += [p.encode("utf-8") for p in (r.get("define") or {}).get("text", [])]
    rules.shape = re.compile(b"|".join(b"(?:" + p + b")" for p in pats))
    rules.shapes = [re.compile(p) for p in pats]
    return rules


def _glob(n):
    return "^" + re.escape(n).replace(r"\*", "[^/]*") + "$"


def _pathglob(g):
    """A path pattern: ** any run of path parts, * any run within one part."""
    return "^" + re.escape(g).replace(r"\*\*", "\0").replace(r"\*", "[^/]*").replace("\0", ".*") + "$"


def _applies(rule, where, clockless, mode="replay"):
    if rule.get("when") == "no-clock" and not clockless:
        return False
    if rule.get("only") == "compare" and mode != "compare":
        return False
    w = rule.get("where")
    return w is None or where in w


def _key_match(names, k):
    for pat in names:
        if pat == k or (pat.startswith("*") and k.endswith(pat[1:])):
            return True
    return False


def _path_str(e):
    p = e.get("path")
    return p if isinstance(p, str) else json.dumps(p, sort_keys=True)


class Clocked:
    """A JSON value that held real-clock times (the wall-clock rule): its text with them taken
    out, and the times (epoch, precision) value_diff checks pairwise."""
    __slots__ = ("v", "clocks")

    def __init__(self, v, clocks):
        self.v, self.clocks = v, clocks

    def __eq__(self, o):
        return isinstance(o, Clocked) and o.v == self.v and o.clocks == self.clocks

    def __repr__(self):
        return repr(self.v)


def clocks_ok(ca, cb, t0a, t0b, tol=60, far_s=180, exact=frozenset()):
    """Two lists of real-clock times agree: the same count, and each pair the same time, or the
    same time relative to its own call's start (within tol seconds, plus the coarser one's
    precision). A time from the test clock is the same in both and passes as equal; a real
    time where the other side has a test-clock time is days off and does not. A pair where
    either time is in `exact` (the instants a test-clock replay restored exactly: the pre-state
    files' recorded mtimes, see restored_instants) must be the same instant, with no fallback
    to the same offset from the call's start: a helper that prints now where it should print
    a restored file's mtime is a difference even when that file was written within the
    tolerance of its call's start."""
    if len(ca) != len(cb):
        return False
    # two calls that ran close together cannot tell a test-clock time a little off from a real
    # time: then every time must be the same (golden-record --compare wants runs minutes apart)
    far = t0a is not None and t0b is not None and abs(t0b - t0a) > far_s
    for (ea, pa), (eb, pb) in zip(ca, cb):
        if ea == eb:
            continue
        if not far or ea in exact or eb in exact or abs((ea - t0a) - (eb - t0b)) > tol + max(pa, pb):
            return False
    return True


def restored_instants(rec, mode):
    """The instants a replay restores exactly, as epoch seconds: in a replay of a call that ran
    with the test clock (callrec.restore_mtime_base: the restore writes every file back at
    clock.t0 + mtime_rel), each pre-state entry's recorded mtime, so a printed time equal to one
    is compared as that instant (clocks_ok). Empty between two recordings (each wrote its own
    fixtures at its own time) and for a call without the test clock (its restore sets mtimes
    relative to now, so they move with the replay like any real-clock reading).
    An instant that is also the mtime of a file the recorded call wrote in its own run (a
    changed entry from t0 to 1 s after its end: a copy made in the second the call started)
    is left out: a time printed there may be that new file's mtime, a fresh reading that moves
    with the replay (publish's MANIFEST.tsv mtime column, HT-JV-05 #192/4/1), so it keeps the
    tolerance."""
    if mode == "compare":
        return frozenset()
    c = rec.get("clock") or {}
    t0 = c.get("t0")
    if c.get("now") is None or not _int(t0):
        return frozenset()
    # whole seconds, as the helper prints an mtime (Perl's stat); a recording that kept the
    # fraction (flags.mtime_exact) floors it
    pre = {t0 + math.floor(e["mtime_rel"]) for e in rec.get("pre", []) if _num(e.get("mtime_rel"))}
    end = (c.get("elapsed_ms") or 0) / 1000.0 + 1
    written = {t0 + math.floor(e["mtime_rel"]) for e in (rec.get("post") or {}).get("changed", [])
               if _num(e.get("mtime_rel")) and 0 <= e["mtime_rel"] <= end}
    return frozenset(pre - written)


def clock_tol(rules, sa, sb):
    """The wall-clock tolerance of one comparison, in seconds: both calls' run times, one second
    for each call start's truncation to whole seconds, and the rule's setup_s (the time between
    the runner's last write before a call, a fixture mtime aged on the real clock, and the call's
    start); and the rule's close_s (calls closer than that compare every time exactly)."""
    r = next((x for x in rules if x["kind"] == "wall-clock"), {})
    tol = r.get("setup_s", 5) + 2 + (sa.elapsed if sa else 0) + (sb.elapsed if sb else 0)
    return tol, r.get("close_s", 180)


class PidSized:
    """A byte total the masked-width rule compares with a tolerance (value_diff): its value, the
    rule, and its side's masked members ({name: (count, narrowest width, widest width)})."""
    __slots__ = ("v", "rule", "pids")

    def __init__(self, v, rule, pids):
        self.v, self.rule, self.pids = v, rule, pids

    def __eq__(self, o):
        return isinstance(o, PidSized) and o.v == self.v

    def __repr__(self):
        return "{}".format(self.v)


def _pid_sized_ok(a, b):
    """masked-width (PidSized): the two totals, in bytes (an `mb` value times 2**20), apart by at
    most the width the masked members take more on one side than on the other: for each member
    name and file, the difference between the widths summed on side a and on side b (summed per
    file, so a wider value in one file and a narrower one in another do not cancel out). Never
    more than the sum over the names of the larger side's count times the difference between the
    widest and the narrowest value either side holds."""
    scale = 1048576 if a.rule.get("unit", "mb") == "mb" else 1
    d = abs(round(a.v * scale) - round(b.v * scale))
    if d == 0:
        return True
    spread = exact = 0
    for name in set(a.pids) | set(b.pids):
        ws = [x for x in (a.pids.get(name), b.pids.get(name)) if x]
        spread += max(x[0] for x in ws) * (max(x[2] for x in ws) - min(x[1] for x in ws))
        fa, fb = (a.pids.get(name) or (0, 0, 0, {}))[3], (b.pids.get(name) or (0, 0, 0, {}))[3]
        exact += sum(abs(fa.get(k, 0) - fb.get(k, 0)) for k in set(fa) | set(fb))
    return d <= min(spread, exact)


class Shift:
    """A number the len-shift rule compares with a tolerance (value_diff)."""
    __slots__ = ("n", "rule", "key")

    def __init__(self, n, rule, key=None):
        self.n, self.rule, self.key = n, rule, key

    def __eq__(self, o):
        return isinstance(o, Shift) and o.n == self.n

    def __repr__(self):
        return "{}".format(self.n)


# ---------------------------------------------------------------- one side of a comparison

# a repository's git folder: a work tree's .git, or a bare repository <name>.git (AD-07's
# $TMP/remote.git, which the case's pushes write)
OBJ_PATH = re.compile(r"(?:^|/)[^/]*\.git/objects/([0-9a-f]{2})/([0-9a-f]{38})$")
NUM_MEMBER = re.compile(rb'"([A-Za-z0-9_]+)"\s*:\s*([0-9]+)')
# a JSON number member, its whole text (sign, fraction, exponent): masked-width's `objects`
NUM_TEXT = re.compile(rb'"([A-Za-z0-9_]+)"\s*:\s*(-?[0-9]+(?:\.[0-9]+)?(?:[eE][-+]?[0-9]+)?)')
FANOUT = re.compile(r"(?:^|/)[^/]*\.git/objects/[0-9a-f]{2}$")
INDEX_PATH = re.compile(r"(?:^|/)\.git/(?:worktrees/[^/]+/)?index$")
LOGS_PATH = re.compile(r"(?:^|/)[^/]*\.git/(?:worktrees/[^/]+/)?logs/")
GIT_DIR = re.compile(r"(?:^|/)\.git(?:/|$)")


def _int(v):
    return isinstance(v, int) and not isinstance(v, bool)


def _num(v):
    return isinstance(v, (int, float)) and not isinstance(v, bool)


class Side:
    """What the rules need to know about one record (or one replay's actual result): its listed
    entries, the inodes they had, the runner, its own run's real-clock window, its git objects.

    Inodes and digests are known per version of a path: the version after the call (`P`) and
    the version before it that the call replaced or removed (`P@pre`), so a helper that names
    the old version where the reference names the new one is a difference. The pre-call
    versions are the record's `pre` entries, or for a replay's actual result its `restored`
    entries (what callrec.restore wrote, with the restored inodes and digests)."""

    def __init__(self, rec, store, pre=True):
        self.rec, self.store = rec, store
        self.states = _states(rec, pre)
        entries = list(rec.get("pre", [])) + list(rec.get("post", {}).get("changed", []))
        post = post_entries(rec)
        self.post_map = post
        before = rec.get("restored") if "restored" in rec else rec.get("pre", [])
        self.before = {json.dumps(e["path"], sort_keys=True): e for e in before or []}
        self.ino, self.devino = {}, {}
        self.has_dev = False
        self.digests, self.digest8 = {}, {}

        def add(e, label):
            if _int(e.get("ino")):
                self.ino.setdefault(e["ino"], set()).add(label)
                self.devino.setdefault((e.get("dev"), e["ino"]), set()).add(label)
                if e.get("dev") is not None:
                    self.has_dev = True
            d = e.get("raw256")
            if e.get("kind") == "file" and isinstance(d, str):
                self.digests.setdefault(d, set()).add(label)
        for k, e in post.items():
            add(e, _path_str(e))
        for k, e in self.before.items():
            pe = post.get(k)
            p = _path_str(e)
            same_ino = pe is not None and pe.get("ino") == e.get("ino") and pe.get("dev") == e.get("dev")
            same_sha = pe is not None and pe.get("raw256") == e.get("raw256")
            if _int(e.get("ino")):
                lab = p if same_ino else p + "@pre"
                self.ino.setdefault(e["ino"], set()).add(lab)
                self.devino.setdefault((e.get("dev"), e["ino"]), set()).add(lab)
                if e.get("dev") is not None:
                    self.has_dev = True
            d = e.get("raw256")
            if e.get("kind") == "file" and isinstance(d, str):
                self.digests.setdefault(d, set()).add(p if same_sha else p + "@pre")
        run = rec.get("runner") or {}
        self.runner_pid = run.get("pid") if isinstance(run.get("pid"), int) else None
        self.runner_start = run.get("start") if isinstance(run.get("start"), int) else _lstart_epoch(run.get("lstart"))
        c = rec.get("clock") or {}
        self.t0 = c.get("t0") if isinstance(c.get("t0"), int) else None
        self.elapsed = (c.get("elapsed_ms") or 0) / 1000.0
        self.t1 = None if self.t0 is None else self.t0 + self.elapsed
        # what t0, a whole second, leaves off the real start: a call started at .99 of a second writes
        # its files that much later than t1 says (a replay names it; mtime_class)
        f = c.get("t0_frac")
        self.t0_frac = f if isinstance(f, float) and 0 <= f < 1 else 0.0
        self.tmp_len = (rec.get("lens") or {}).get("TMP")
        import callrec
        # the TZ the call ran with (every golden record sets one; a session record keeps one
        # only if the session set it): the zone its local times are in
        tzv = (rec.get("env") or {}).get("TZ")
        try:
            self.tz = callrec.bs_decode(tzv).decode("utf-8") if tzv is not None else None
        except Exception:     # a hex TZ that is not UTF-8, a malformed value: no zone known
            self.tz = None
        self.tmp_name = callrec.bs_decode(rec["tmp_name"]) if rec.get("tmp_name") else None
        # the replay's own $TMP real path (helper-replay sets it on the actual side only)
        self.tmp_real = callrec.bs_decode(rec["tmp_real"]) if rec.get("tmp_real") else None
        self._git = None
        self._hex8 = None
        self._tmp_counts = None
        self._dur_rows = {}
        self._raw_rx = self._raw_lens = None
        self.entries = entries
        for d in self.digests:
            self.digest8.setdefault(d[:8], []).append(d)
        # the replay's own result carries its decoder (helper-replay `_decode`): its texts' raw
        # bytes are known; a recording keeps no value of an external or temp placeholder
        self.decode = rec.get("_decode") if callable(rec.get("_decode")) else None

    def raw_text(self, b):
        """The bytes the helper wrote for the placeholder-form text b, or None when this side
        cannot know them (b holds a placeholder or a `$` run and this side has no decoder)."""
        if self.decode is not None:
            try:
                return self.decode(b)
            except Exception:
                return None
        return b if b"$" not in b else None

    def rewrote(self, key):
        """True when this side's call wrote the file at key (a post_map key) anew: it is in the
        post-state and not as it was before the call (no such file before, or other bytes)."""
        e = self.post_map.get(key) if key is not None else None
        if e is None or e.get("kind") != "file":
            return False
        b = self.before.get(key)
        if b is None or b.get("kind") != "file":
            return True
        return (e.get("raw256") or e.get("sha")) != (b.get("raw256") or b.get("sha"))

    def file_raw(self, path):
        """The raw bytes of this side's post-state file at path (placeholder form, as a JSON
        member names it), or None."""
        e = self.post_map.get(json.dumps(path, sort_keys=True))
        if e is None or e.get("kind") != "file":
            return None
        b = blob(self.store, e)
        return None if b is None else self.raw_text(b)

    def masked_widths(self, members, objects=()):
        """{member name: (count, narrowest width, widest width, {path key: its widths summed})} of the numeric members of those
        names (masked-width; `*_x` patterns as the rules' keys) in the files of this side's
        post-state, numbers 2 and up only; and, as "<object>.<name>", of every number (any value,
        a float's whole text) that is a member of a flat object named in `objects` (masked-width's
        `objects`: checkpoint_ms's real-clock durations, the earlier total's own watch_mb text)."""
        memo = self.__dict__.setdefault("_mw", {})
        if (members, objects) not in memo:
            ws, fs = {}, {}

            def add(name, pk, w):
                ws.setdefault(name, []).append(w)
                f = fs.setdefault(name, {})
                f[pk] = f.get(pk, 0) + w
            for pk, e in self.post_map.items():
                if e.get("kind") != "file":
                    continue
                b = blob(self.store, e)
                if not b:
                    continue
                for m in NUM_MEMBER.finditer(b):
                    k = m.group(1).decode("ascii")
                    if _key_match(members, k) and int(m.group(2)) >= 2:
                        add(k, pk, len(m.group(2)))
                for o in objects:
                    for m in re.finditer(rb'"' + re.escape(o.encode("ascii")) + rb'"\s*:\s*\{([^{}]*)\}', b):
                        for x in NUM_TEXT.finditer(m.group(1)):
                            add("{}.{}".format(o, x.group(1).decode("ascii")), pk, len(x.group(2)))
            memo[(members, objects)] = {k: (len(v), min(v), max(v), fs[k]) for k, v in ws.items()}
        return memo[(members, objects)]

    def git(self):
        if self._git is None:
            self._git = GitMap(self.entries, self.store)
        return self._git

    def kept(self, k):
        """Whether the call kept the file at path key k as the same file (inode), True or False;
        None when that is not known (no inode, or not there before or after the call)."""
        e = self.before.get(k)
        if e is None or not _int(e.get("ino")):
            return None
        if "restored" not in self.rec:
            changed = {json.dumps(x["path"], sort_keys=True): x for x in self.rec.get("post", {}).get("changed", [])}
            if k not in changed:
                return None if k not in self.post_map else True
            pe = changed[k]
        else:
            pe = self.post_map.get(k)
        if pe is None or not _int(pe.get("ino")):
            return None
        return pe["ino"] == e["ino"] and pe.get("dev") == e.get("dev")

    def same_bytes(self, k):
        """Whether the file at path key k holds after the call the bytes it held before it (a
        recording: the pre and post entries' sha; a replay's actual side: the restored and the
        walked bytes' raw256). False when either is not known or it was no file before."""
        e, b = self.post_map.get(k), self.before.get(k)
        if e is None or b is None or e.get("kind") != "file" or b.get("kind", "file") != "file":
            return False
        key = "raw256" if "restored" in self.rec else "sha"
        return bool(e.get(key)) and e.get(key) == b.get(key)

    def mtime_class(self, k, exact=False):
        """The classes the mtime of the file at path key k after the call fits, a set of
        "written" (inside the call's own run: from 1 s before its start, clock.t0, to 1 s after
        its end), "kept" (the mtime it had before the call: the recorded pre entry's, or what
        the replay's restore set) and "other" (neither: an mtime set from elsewhere, such as a
        copy that kept its source's); None when it is not known (no mtime, not a file). A time
        can fit two classes (a file written in the second the call started) unless exact (the
        recording kept each mtime's fraction, flags.mtime_exact): then an mtime equal to the one
        before the call is "kept" only, since a write in the call would have moved it."""
        e = self.post_map.get(k)
        if e is None or e.get("kind") != "file":
            return None
        b = self.before.get(k)
        if "restored" in self.rec:
            # a replay's actual side: absolute mtimes (helper-replay's walk and restore)
            m = e.get("mtime")
            if not isinstance(m, (int, float)) or self.t0 is None:
                return None
            kept = b is not None and b.get("mtime") == m
            written = self.t0 - 1 <= m <= self.t1 + self.t0_frac + 1
        else:
            # a recording: mtime_rel, seconds from the call's start (clock.t0): whole seconds, or
            # with the fraction in a recording with flags.mtime_exact
            m = e.get("mtime_rel")
            if not isinstance(m, (int, float)) or isinstance(m, bool):
                return None
            kept = b is not None and b.get("mtime_rel") == m
            written = -1 <= m <= self.elapsed + 1
        if exact and kept:
            return {"kept"}
        if not kept and self.moved_mtime(k, e, m):
            # a rename (a load record moved aside to loads-drop/ or back, resume-pending.json
            # armed as resume-armed.json, restart.json claimed): the file keeps its source's
            # mtime to the fraction, and the source path is gone, so its mtime says which file
            # it was, not when it was written
            return {"moved"}
        if not kept and self.copied_mtime(k, e, m):
            # a copy that kept its source's mtime (migrate's copy_file, utime of the source's
            # whole-second mtime): its mtime says which file it came from, not when it was
            # written, so it is that class alone, even where it falls inside the call's run
            # (a source written by the case's setup in the second before the call)
            return {"copied"}
        out = {c for c, on in (("kept", kept), ("written", written)) if on}
        return out or {"other"}

    def moved_mtime(self, k, e, m):
        """Whether the file at path key k (entry e, mtime m in this side's form) is another file of
        the pre-state moved here (its source): the same raw256, exactly the source's mtime (a
        rename keeps it, fraction and all), the source's inode and device (a rename keeps the
        file; the pre entry's numbers in a recording, what the restore wrote in a replay; on
        Windows st_ino is the NTFS file index, which MoveFileEx keeps), and the source's path no
        longer there after the call, or another file by then (a damaged auto.json put aside as
        auto.json.bad, and a new one written). A file written fresh, a copy that left its source in place,
        and a copy that set its source's mtime and unlinked the source (a new inode) are no move:
        0.1.11 moves these files by one rename (plugver.pm's folder rename that keeps
        SessionStart's prune O(1), restart.pm's claim that only one claimer can win, the resume
        arm), and a copy is another behaviour."""
        d = e.get("raw256")
        if not isinstance(d, str) or not _int(e.get("ino")):
            return False
        field = "mtime" if "restored" in self.rec else "mtime_rel"
        for bk, b in self.before.items():
            if bk == k or b.get("kind", "file") != "file" or b.get("raw256") != d:
                continue
            if b.get("ino") != e.get("ino") or (b.get("dev") is not None and e.get("dev") is not None
                                                and b.get("dev") != e.get("dev")):
                continue
            t = b.get(field)
            if isinstance(t, (int, float)) and not isinstance(t, bool) and t == m \
                    and (bk not in self.post_map or self.kept(bk) is False):
                return True
        return False

    def copied_mtime(self, k, e, m):
        """Whether the file at path key k (entry e, mtime m in this side's form) has the bytes
        and the mtime of another file before the call (its source): the same raw256, and m that
        mtime floored to a whole second (the helper copies with CORE stat's whole seconds:
        migrate.pl's times => [$st[8], $st[9]], util.pm's utime), so a copy that kept the
        source's fraction, or any other time, is no copy of it."""
        d = e.get("raw256")
        if not isinstance(d, str):
            return False
        srcs = self.__dict__.get("_by_digest")
        if srcs is None:
            srcs = {}
            field = "mtime" if "restored" in self.rec else "mtime_rel"
            for bk, b in self.before.items():
                t = b.get(field)
                if b.get("kind") == "file" and isinstance(b.get("raw256"), str) and isinstance(t, (int, float)) \
                        and not isinstance(t, bool):
                    srcs.setdefault(b["raw256"], []).append((bk, t))
            self._by_digest = srcs
        return any(bk != k and m == math.floor(t) for bk, t in srcs.get(d, ()))

    def given_hex64(self):
        """Every 64-digit hex word in the call's own inputs (arguments, stdin, pre-state)."""
        if getattr(self, "_hex64", None) is None:
            self._hex64 = set()
            for b in input_texts(self.rec, self.store):
                self._hex64 |= set(HEX64_WORD.findall(b))
        return self._hex64

    def given_hex8(self):
        """Every 8-digit hex word in the call's own inputs (arguments, stdin, pre-state)."""
        if self._hex8 is None:
            self._hex8 = set()
            for b in input_texts(self.rec, self.store):
                self._hex8 |= set(HEX8.findall(b))
        return self._hex8

    def stdout_sha8(self):
        """The first 8 digits of the sha256 of the call's stdout as the helper printed it, or
        None when it cannot be known (the record keeps only the placeholder form, and that
        form holds a placeholder)."""
        so = self.rec.get("stdout") or {}
        if isinstance(so.get("raw256"), str):
            return so["raw256"][:8].encode()
        b = blob(self.store, so)
        if b is None or PLACEHOLDER.search(b):
            return None
        return hashlib.sha256(b).hexdigest()[:8].encode()

    def tmp_counts(self):
        """How many times a placeholder rooted at $TMP stands in each text the record holds
        (a set of counts, one per text): a byte count of such a text differs between two
        recordings by that many times the difference in $TMP's length."""
        if self._tmp_counts is None:
            vs = self.rec.get("vars") or {}
            names = {"TMP", "TMPENC"} | {n for n, x in vs.items() if isinstance(x, str) and x.startswith("$TMP")}
            rx = re.compile(rb"\$(?:" + b"|".join(re.escape(n.encode()) for n in sorted(names)) + rb")(?![A-Za-z0-9_])")
            out, seen = set(), set()
            ents = list(self.rec.get("pre", [])) + list(self.rec.get("post", {}).get("changed", []))
            for x in [self.rec.get("stdin"), self.rec.get("stdout"), self.rec.get("stderr")] + ents:
                if not isinstance(x, dict) or not x.get("sha") or x["sha"] in seen:
                    continue
                seen.add(x["sha"])
                b = blob(self.store, x)
                if b is not None:
                    out.add(len(rx.findall(b)))
            self._tmp_counts = out
        return self._tmp_counts

    def raw_len(self, b):
        """The length of the placeholder-form bytes b as the call wrote them: each placeholder
        counts as its value's length (the record's `lens`, a token's literal value), a doubled
        literal `$` run as half of it (callrec.Placeholders.decode); None when b holds a
        placeholder whose length the record does not give."""
        import callrec
        if self._raw_rx is None:
            vs = self.rec.get("vars") or {}
            lens = {k: v for k, v in (self.rec.get("lens") or {}).items() if _int(v)}
            for n, v in vs.items():
                if isinstance(v, dict) and "value" in v and n not in lens:
                    try:
                        lens[n] = len(callrec.bs_decode(v["value"]))
                    except Exception:
                        pass
                # a derived hex word has its form's length: a scope tag 8, a plan 12, a mark 64
                for rx, w in ((callrec.SCOPE_NAME, 8), (callrec.PLAN_NAME, 12), (callrec.MARK_NAME, 64)):
                    if rx.match(n) and n not in lens:
                        lens[n] = w
            # the runner's start text ($RUNNER_LSTART): the record names it (runner.lstart)
            ls = (self.rec.get("runner") or {}).get("lstart")
            if isinstance(ls, str) and ls and "RUNNER_LSTART" not in lens:
                lens["RUNNER_LSTART"] = len(ls.encode("utf-8"))
            names = sorted(set(callrec.NAMES) | set(vs) | {"RUNNER_PID"}, key=len, reverse=True)
            self._raw_rx = re.compile(b"(\\$+)((?:" + b"|".join(re.escape(n.encode()) for n in names) + b")(?![A-Za-z0-9_]))")
            self._raw_lens = lens
        n = len(b)
        for m in self._raw_rx.finditer(b):
            run, name = len(m.group(1)), m.group(2).decode()
            if run % 2 == 0:
                n += run // 2 + len(name) - len(m.group(0))
            elif name in self._raw_lens:
                n += (run - 1) // 2 + self._raw_lens[name] - len(m.group(0))
            else:
                return None
        return n

    def duration_rows(self, rule, state, key, widths=()):
        """[(end, width), ...]: the durations the duration rule `rule` sets aside in the JSON or
        JSONL text at path key `key` in the record's `state` ("pre" or "post"), in text order (a
        row's own `keys` member when its ev is one of `events`, each scalar member of an `under`
        object in such a row, in a `copied` row or in no row): each one's printed width, and
        the byte position where its line ends (past the newline) in the text as the call wrote
        it, None when that position is not known (a placeholder of unknown length before it).
        [] for a text with no duration, None for no such text. A duration is a real-clock
        reading, so two runs print it with other numbers of digits, and an offset into the same
        text past its line moves by the difference. With widths (the len-shift rule's `widths`:
        member names such as pid, *_pid, ino), every numeric member of those names in any row
        counts too: a pid of 5 digits in one run and 4 in the other moves the offset the same way.
        """
        ck = (state, key, tuple(widths))
        if ck in self._dur_rows:
            return self._dur_rows[ck]
        events, copied = set(rule.get("events", [])), set(rule.get("copied", []))
        keys, under = rule.get("keys", []), set(rule.get("under", []))

        def width(v):
            return len(json.dumps(v)) if _num(v) else 0

        def walk(v, row, ws):
            if isinstance(v, dict):
                ev = v.get("ev") if isinstance(v.get("ev"), str) else None
                if ev is not None:
                    row = ev
                # every member as written, a repeated name too (0.1.x's session row writes "pid"
                # twice: both move an offset past it)
                for k, y in getattr(v, "pairs", None) or v.items():
                    if ev in events and _key_match(keys, k) and _num(y):
                        ws.append(width(y))
                    elif k in under and isinstance(y, dict) and (row is None or row in events or row in copied):
                        ws.extend(width(x) for x in y.values() if _num(x))
                    elif widths and _key_match(widths, k) and _num(y):
                        ws.append(width(y))
                    else:
                        walk(y, row, ws)
            elif isinstance(v, list):
                for x in v:
                    walk(x, row, ws)

        e = dict(self.states).get(state, {}).get(key)
        out = None
        b = blob(self.store, e) if isinstance(e, dict) and e.get("kind") == "file" else None
        if b is not None:
            out = []
            if b[:1] in (b"{", b"["):
                try:
                    ws = []
                    walk(json.loads(b.decode("utf-8"), object_pairs_hook=_PairDict), None, ws)
                    end = self.raw_len(b)
                    out = [(end, w) for w in ws]
                except (ValueError, UnicodeDecodeError):
                    pos, lns = 0, b.split(b"\n")
                    for i, ln in enumerate(lns):
                        n = self.raw_len(ln)
                        pos = None if pos is None or n is None else pos + n + (i + 1 < len(lns))
                        if not ln.strip():
                            continue
                        ws = []
                        try:
                            walk(json.loads(ln.decode("utf-8"), object_pairs_hook=_PairDict), None, ws)
                        except (ValueError, UnicodeDecodeError):
                            out = []
                            break
                        out += [(pos, w) for w in ws]
        self._dur_rows[ck] = out
        return out


class _PairDict(dict):
    """A JSON object that also keeps its members as written (`pairs`), a repeated name included."""

    def __init__(self, pairs):
        super().__init__(pairs)
        self.pairs = pairs


HEX8 = re.compile(rb"(?<![0-9A-Za-z])[0-9a-f]{8}(?![0-9A-Za-z])")
HEX64 = re.compile(r"[0-9a-f]{64}")
HEX64_WORD = re.compile(rb"(?<![0-9A-Za-z])[0-9a-f]{64}(?![0-9A-Za-z])")
PLACEHOLDER = re.compile(rb"\$[A-Z][A-Z0-9_]*(?![A-Za-z0-9_])")


def input_texts(rec, store):
    """The byte strings a call was given: its stdin, arguments, environment values, and its
    pre-state's paths, link targets and file contents."""
    import callrec
    sd = blob(store, rec.get("stdin"))
    texts = [sd] if sd else []
    for a in rec.get("call", []):
        if not isinstance(a, dict) or "hex" in a:
            texts.append(callrec.bs_decode(a))
    for v in (rec.get("env") or {}).values():
        if not isinstance(v, dict) or "hex" in v:
            texts.append(callrec.bs_decode(v))
    for e in rec.get("pre", []):
        texts.append(_path_str(e).encode("utf-8", "surrogatepass"))
        if e.get("kind") == "link":
            texts.append(json.dumps(e.get("target")).encode())
        if e.get("kind") == "file":
            b = blob(store, e)
            if b is not None:
                texts.append(b)
    return texts


def _lstart_epoch(s):
    import callrec
    return callrec.lstart_epoch(s)


class GitMap:
    """Canonical ids for the commit and tag objects among a record's loose objects: the object
    with its author, committer and tagger times masked and the ids it names made canonical in
    turn, hashed. Two runs that made the same commits at other times get the same ids."""

    def __init__(self, entries, store):
        self.objs = {}
        for e in entries:
            if e.get("kind") != "file":
                continue
            m = OBJ_PATH.search(_path_str(e))
            if not m:
                continue
            data = blob(store, e)
            if data is None:
                continue
            try:
                raw = zlib.decompress(data)
            except zlib.error:
                continue
            hdr, _, body = raw.partition(b"\0")
            self.objs[m.group(1) + m.group(2)] = (hdr.split(b" ")[0], body)
        self.canon = {}
        for oid in sorted(self.objs):
            self._canon(oid, 0)
        self.by7 = {}
        for oid in self.canon:
            self.by7.setdefault(oid[:7], []).append(oid)

    def _canon(self, oid, depth):
        if oid in self.canon:
            return self.canon[oid]
        t = self.objs.get(oid)
        if t is None or t[0] not in (b"commit", b"tag") or depth > 2000:
            return None
        head, sep, msg = t[1].partition(b"\n\n")
        out = []
        for ln in head.split(b"\n"):
            k, sp, v = ln.partition(b" ")
            if k in (b"tree", b"parent", b"object") and re.fullmatch(rb"[0-9a-f]{40}", v):
                c = self._canon(v.decode(), depth + 1)
                v = ("<commit:" + c + ">").encode() if c else v
            elif k in (b"author", b"committer", b"tagger"):
                v = re.sub(rb"> -?\d+ [+-]\d{4}$", b"> <time>", v)
            out.append(k + sp + v)
        c = hashlib.sha1(t[0] + b"\0" + b"\n".join(out) + sep + msg).hexdigest()[:12]
        self.canon[oid] = c
        return c

    def token(self, word):
        """<commit:C> for a known commit or tag id (or <commit:C/n> for its first n hex digits)."""
        cands = [o for o in self.by7.get(word[:7], ()) if o.startswith(word)]
        if len(cands) != 1:
            return None
        c = self.canon[cands[0]]
        return "<commit:{}>".format(c) if len(word) == 40 else "<commit:{}/{}>".format(c, len(word))


# ---------------------------------------------------------------- the normaliser

# a commit id as a whole word; in a JSON text's bytes also right after an escape (`\n`, `\r`,
# `\t`: AT-DH-22's facts text holds `git rev-parse --short HEAD\n<id>`)
HEXWORD = re.compile(rb"(?:(?<![0-9A-Za-z])|(?<=\\[nrt]))[0-9a-f]{7,40}(?![0-9A-Za-z])")
OBJ_IN_PATH = re.compile(rb"(/[^/\s\"'`]*\.git/objects/)([0-9a-f]{2})/([0-9a-f]{38})(?![0-9a-f])")
REFLOG_TIME = re.compile(rb"(> )-?\d+ [+-]\d{4}(\t)")
ISO = re.compile(rb"(?<![0-9])(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(\.\d+)?(Z|[+-]\d{2}:?\d{2})(?![0-9])")
HUMAN = re.compile(rb"(?<![0-9])(\d{4})-(\d{2})-(\d{2}) (\d{2}):(\d{2})(?::(\d{2}))? ([+-]\d{4})(?![0-9])")
EPOCH = re.compile(rb"(?<![0-9])(1[0-9]{9})(?![0-9])")
# git format-patch's Date: header and other mail-style times: Sat, 24 Oct 2026 15:55:41 +0300
RFC2822 = re.compile(rb"(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun), (\d{1,2}) (Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) (\d{4}) "
                     rb"(\d{2}):(\d{2}):(\d{2}) ([+-]\d{4})")
FILESTAMP = re.compile(rb"(?<![0-9])(\d{4})-(\d{2})-(\d{2})_(\d{2})-(\d{2})-(\d{2})(?![0-9])")
# a process start time in the form the helper keeps of `ps -o lstart` (local time, no zone: Sat Nov
# 14 23:58:49 2026): ps pads a one-digit day with a space, and identity.pm _read_start (and run.pl
# lstart_in) turn every run of spaces into one, so the day of month (1 or 2 digits) follows exactly
# one space; a padded or wider-spaced text is no such time and stays as it is (the helper compares
# these texts with `eq`: identity.pm, restart.pm:354, jobrec.pm:69, postcompact.pm:60). The
# restart helper's pid record holds its detached process's start (restart-respawn.pid `lstart`)
LSTART = re.compile(rb"(?<![0-9A-Za-z])(?:Mon|Tue|Wed|Thu|Fri|Sat|Sun) (Jan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec) "
                    rb"(\d{1,2}) (\d{2}):(\d{2}):(\d{2}) (\d{4})(?![0-9])")
DIGEST = re.compile(rb"(?<![0-9A-Za-z])([0-9a-f]{64}|[0-9a-f]{8})(?![0-9A-Za-z])")
WEEKDAYS = (b"Mon", b"Tue", b"Wed", b"Thu", b"Fri", b"Sat", b"Sun")


def _weekday_ok(name, year, mon, day):
    """Whether the weekday name (bytes, `Wed`) a time text gives is the weekday of its own date
    (the date as written, whatever its zone): an lstart or RFC 2822 time with another weekday is
    no such time and stays as it is (strptime and the shape both pass over the name, but the
    helper compares lstart texts with `eq`)."""
    import calendar
    try:
        return WEEKDAYS[calendar.weekday(int(year), int(mon), int(day))] == name
    except (TypeError, ValueError, IndexError):
        return False
MONTHS = {m: i + 1 for i, m in enumerate((b"Jan", b"Feb", b"Mar", b"Apr", b"May", b"Jun", b"Jul", b"Aug", b"Sep", b"Oct",
                                          b"Nov", b"Dec"))}
NUMWORD = re.compile(rb"(?<![0-9A-Za-z.])([0-9]{4,20})(?![0-9A-Za-z])")
# JSON tokens, for the byte form (json_form): a string (its raw text in group 1), a number, a literal
JSTR = re.compile(rb'"([^"\\]*(?:\\.[^"\\]*)*)"', re.S)
JNUM = re.compile(rb"-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?")
JLIT = re.compile(rb"true|false|null")
JWS = re.compile(rb"[ \t\n\r]*")


def _ws(b, i):
    return JWS.match(b, i).end()
DEVINO = re.compile(r"^(\d+):(\d+)$")


_ZONES = {}


POSIX_ZONE = re.compile(r"(?:<[A-Za-z0-9+-]+>|[A-Za-z]{3,})([+-]?)([0-9]{1,2})(?::([0-5][0-9]))?")
FIXED_ZONE = re.compile(r"(?:Etc/)?(?:UTC|UCT|GMT|Zulu|Universal|Greenwich)(?:([+-])(1[0-4]|[0-9]))?|(?:Etc/)?(?:GMT0|UTC0)")


def zone_offset(tz, epoch):
    """The UTC offset in seconds that the zone tz (a TZ value: an IANA name such as
    Europe/Berlin or Etc/GMT-3, or UTC) has at the instant epoch; None when tz is unset or not
    a zone this machine knows (zoneinfo)."""
    if not tz or epoch is None:
        return None
    fixed = FIXED_ZONE.fullmatch(tz[1:] if tz.startswith(":") else tz)
    if fixed:
        # a fixed zone needs no zone data (Python on Windows has none without tzdata);
        # Etc/GMT-3 is UTC+3 (POSIX signs)
        return -int(fixed.group(1) + fixed.group(2)) * 3600 if fixed.group(2) else 0
    # a POSIX zone with no summer time (`<+0530>-5:30`, `JST-9`)
    posix = POSIX_ZONE.fullmatch(tz)
    if posix:
        h, m = int(posix.group(2)), int(posix.group(3) or 0)
        return (1 if posix.group(1) == "-" else -1) * (h * 3600 + m * 60)
    z = _ZONES.get(tz, False)
    if z is False:
        z = None
        try:
            import zoneinfo
            z = zoneinfo.ZoneInfo(tz[1:] if tz.startswith(":") else tz)
        except Exception:
            z = None
        _ZONES[tz] = z
    if z is None:
        return None
    import datetime
    try:
        d = datetime.datetime.fromtimestamp(epoch, datetime.timezone.utc).astimezone(z)
    except (OverflowError, OSError, ValueError):
        return None
    return int(d.utcoffset().total_seconds())


def unknown_zones(recs):
    """The TZ values of the records (each a record dict) that this machine's zoneinfo cannot load,
    {tz: count}. For those records the <tz-offset> form and the zoneless stamps read in the
    record's TZ are off (zone_offset gives None): the replay and --compare print a NOTE. Python
    from python.org on Windows has no IANA data unless the tzdata package is installed."""
    import callrec
    out = {}
    for r in recs:
        v = (r.get("env") or {}).get("TZ")
        if v is None:
            continue
        try:
            tz = callrec.bs_decode(v).decode("utf-8")
        except Exception:
            continue
        if tz and zone_offset(tz, 0) is None:
            out[tz] = out.get(tz, 0) + 1
    return out


def zones_note(recs):
    """The NOTE line for unknown_zones(recs), or None."""
    u = unknown_zones(recs)
    if not u:
        return None
    return ("NOTE: {} record{} ran under a TZ this machine's Python cannot load ({}): for {} the record's own zone is "
            "unknown, so a DST zone's offset is compared literally and a zoneless YYYY-MM-DD_HH-MM-SS stamp is read as "
            "UTC (pip install tzdata gives Python the IANA zones)").format(
                sum(u.values()), "" if sum(u.values()) == 1 else "s",
                ", ".join("{} x{}".format(k, v) for k, v in sorted(u.items())), "them" if sum(u.values()) > 1 else "it")


def _tz_secs(z):
    if z in (b"Z", b"z"):
        return 0
    z = z.replace(b":", b"")
    s = 1 if z[:1] == b"+" else -1
    return s * (int(z[1:3]) * 3600 + int(z[3:5]) * 60)


def _iso_epoch(b):
    """Epoch seconds of an ISO 8601 time with an offset (bytes), or None."""
    m = ISO.fullmatch(b.strip())
    if not m:
        return None
    try:
        e = calendar.timegm(tuple(int(m.group(i)) for i in range(1, 7)) + (0, 0, 0))
    except (ValueError, OverflowError):
        return None
    return e - _tz_secs(m.group(8))


class _Own(str):
    """A row's `ev` as its own (direct) members see it; an object nested in the row sees a
    plain str (the same text), so a rule can tell the row's own members from deeper ones."""


def _row_of(x, row):
    """The row context inside the object x: its own `ev` (a row: rc::emit, log::row) when it
    has one ("" when that is not a string), as an _Own; else the context around it as a plain
    str (an object nested in a row), None when there is no row."""
    if "ev" in x:
        return _Own(x["ev"] if isinstance(x["ev"], str) else "")
    return None if row is None else str(row)


def locate_age(s):
    """What skills/locate.pm _age prints for an age of s seconds: whole hours under a day (T1),
    whole days up to 7 days (T2) and beyond (T3); Perl's int() truncates toward zero, as here."""
    if s < 86400:
        return "{}h T1".format(int(s / 3600))
    return "{}d {}".format(int(s / 86400), "T2" if s <= 7 * 86400 else "T3")


def sid8_form(v):
    """A session id's short form (skills/ctx.pm sid8): its letters and digits, lower-cased,
    the first 8 (anon-1a2b3c4d5e6f7a8b -> anon1a2b)."""
    return re.sub(rb"[^0-9A-Za-z]", b"", v).lower()[:8]


class Normaliser:
    """Applies the rules to the byte strings and JSON values of one side of one comparison,
    keeping one rename table per rule (shared by the full and the prefix form of a value)."""

    def __init__(self, rules, clockless, used=None, mode="replay", side=None, pinned=None):
        self.rules = rules
        self.clockless = clockless
        self.mode = mode
        self.side = side
        self.tables = {}
        self.used = used if used is not None else {}
        self.defined = {}          # rule id -> set of defined values (bytes)
        self.pinned = pinned or {}  # rule id -> set of values that keep their literal
        self._rx = {}
        self._active = {}
        self._cache = {}
        self._runner_rx = None
        self._parent = None
        self._in_digest = False
        self.quiet = False
        # the duration rule's bound in a replay (ms; set by diff_records), None: no bound
        self.dur_bound = None
        # the real-clock runs of both sides of the comparison (set by diff_records): a time in
        # either is a wall-clock reading on both sides
        self.windows = [(side.t0, side.t1)] if side is not None and side.t0 is not None else []

    def on(self, r, where):
        return _applies(r, where, self.clockless, self.mode)

    def active(self, where):
        a = self._active.get(where)
        if a is None:
            a = self._active[where] = [r for r in self.rules if self.on(r, where)]
        return a

    def _hit(self, rule):
        if not self.quiet:
            self.used[rule["id"]] = self.used.get(rule["id"], 0) + 1

    # ---- definitions (rename with `define`): collected over every text of the side first
    def define_text(self, b):
        # an inert text matches no define text (the shape holds every one of them)
        if _inert(b, self.rules):
            return
        seen = self._cache.setdefault("<defined>", set())
        if b in seen:
            return
        seen.add(b)
        for r in self.active("any"):
            if r["kind"] != "rename" or "def_text" not in r:
                continue
            for rx in r["def_text"]:
                for m in rx.finditer(b):
                    self.defined.setdefault(r["id"], set()).add(m.group(1))

    def define_json(self, v):
        rs = [r for r in self.rules if r["kind"] == "rename" and r.get("def_keys") and self.on(r, "any")]

        def walk(x):
            if isinstance(x, dict):
                for k, y in x.items():
                    self.define_text(k.encode("utf-8", "surrogatepass"))
                    if isinstance(y, str):
                        for r in rs:
                            if k in r["def_keys"] and r["def_value"].fullmatch(y):
                                self.defined.setdefault(r["id"], set()).add(y.encode("utf-8", "surrogatepass"))
                    walk(y)
            elif isinstance(x, list):
                for y in x:
                    walk(y)
            elif isinstance(x, str):
                self.define_text(x.encode("utf-8", "surrogatepass"))
        if rs or any(r["kind"] == "rename" and "def_text" in r for r in self.rules):
            walk(v)

    def _value_rx(self, r):
        vals = self.defined.get(r["id"]) or set()
        key = (r["id"], len(vals))
        if key not in self._rx:
            if not vals:
                self._rx[key] = None
            else:
                alts = sorted(vals, key=lambda x: (-len(x), x))
                n = r.get("prefix")
                if n:
                    alts += sorted({v[:n] for v in vals if len(v) > n}, key=lambda x: (-len(x), x))
                if "sid8" in (r.get("forms") or ()):
                    alts += sorted({sid8_form(v) for v in vals} - set(alts), key=lambda x: (-len(x), x))
                self._rx[key] = re.compile(NOT_WORD + b"(" + b"|".join(re.escape(a) for a in alts) + b")" + END_WORD)
        return self._rx[key]

    def _full_of(self, r, w):
        vals = self.defined.get(r["id"]) or set()
        if w in vals:
            return w
        n = r.get("prefix")
        if n and len(w) == n:
            c = [v for v in vals if len(v) > n and v.startswith(w)]
            if len(c) == 1:
                return c[0]
        if "sid8" in (r.get("forms") or ()):
            c = [v for v in vals if sid8_form(v) == w]
            if len(c) == 1:
                return c[0]
        return None

    def _number(self, r, full, skel):
        if skel:
            if skel == "known":
                # known_skeleton: a value that already has its number keeps it
                num = self.tables.get(r["id"], {}).get(full)
                if num is not None:
                    return "<{}#{}".format(r["id"], num).encode()
            return b"<>"
        table = self.tables.setdefault(r["id"], {})
        if full not in table:
            table[full] = len(table) + 1
        return "<{}#{}".format(r["id"], table[full]).encode()

    # ---- text
    def text(self, b, where, skel=False):
        """b with every rule that applies to `where` applied; skel: volatile parts become <>,
        touching no table and no use count (what two values look like with them taken out).
        Results are kept per input: once a value has its number it keeps it, so the same input
        always gives the same output (the definitions are complete before the first call)."""
        return self._get(b, where, skel)[0]

    def clocks(self, b, where):
        """The real-clock times the wall-clock rule took out of b, in order: [(epoch, precision)]."""
        return self._get(b, where, False)[2]

    def _get(self, b, where, skel):
        if _inert(b, self.rules):
            return b, [], []
        key = (b, where, skel, self._in_digest)
        hit = self._cache.get(key)
        if hit is not None:
            for r in hit[1]:
                self._hit(r)
            return hit
        hit = self._cache[key] = self._text(b, where, skel)
        return hit

    def _text(self, b, where, skel):
        side = self.side
        hits, clocks = [], []
        for r in self.active(where):
            k = r["kind"]
            b2 = b
            if k == "git-history" and side is not None:
                g = side.git()
                if g.canon:
                    def sub_obj(m, g=g):
                        t = g.token((m.group(2) + m.group(3)).decode())
                        return m.group(1) + (b"<>" if skel else t.encode()) if t else m.group(0)
                    b2 = OBJ_IN_PATH.sub(sub_obj, b2)

                    def sub_id(m, g=g):
                        t = g.token(m.group(0).decode())
                        return (b"<>" if skel else t.encode()) if t else m.group(0)
                    b2 = HEXWORD.sub(sub_id, b2)
                if where == "content:git-log":
                    b2 = REFLOG_TIME.sub(lambda m: m.group(1) + b"<time>" + m.group(2), b2)
            elif k == "content-hash" and side is not None and side.digests and not self._in_digest:
                def sub_digest(m):
                    w = m.group(1)
                    t = self.digest_token(w)
                    return (b"<>" if skel else t) if t else w
                b2 = DIGEST.sub(sub_digest, b2)
            elif k == "runner" and side is not None:
                if self._runner_rx is None:
                    self._runner_rx = []
                    pid, start = side.runner_pid, side.runner_start
                    if pid and start:
                        # <pid>-<start> (a by-pid name) for any pid
                        self._runner_rx.append((re.compile(NOT_WORD + "{}-{}".format(pid, start).encode() + END_WORD),
                                                b"<runner-pid>-<runner-start>"))
                    # a pid of fewer than 4 digits (in a container, a pid counter that wrapped
                    # on the recording host, an MSYS stand-in for the runner on Windows) only
                    # where a pid stands: after `pid:`, `pid-exit:` or `pid=` (wait's
                    # `ended pid:517@1`, `done pid-exit:517`). As a whole word it would match
                    # unrelated small numbers (trace-1.log, B-1.md)
                    if pid and pid >= 1000:
                        self._runner_rx.append((re.compile(NOT_WORD + str(pid).encode() + END_WORD), b"<runner-pid>"))
                    elif pid and pid > 1:
                        for ctx in (rb"pid:", rb"pid-exit:", rb"pid="):
                            self._runner_rx.append((re.compile(rb"(?<=(?<![0-9A-Za-z_-])" + ctx + rb")" + str(pid).encode()
                                                               + END_WORD), b"<runner-pid>"))
                    if start:
                        self._runner_rx.append((re.compile(NOT_WORD + str(start).encode() + END_WORD), b"<runner-start>"))
                for rx, tok in self._runner_rx:
                    b2 = rx.sub(b"<>" if skel else tok, b2)
            elif k == "file-identity" and side is not None and side.ino and where != "paths":
                n = r.get("min_digits", 6)

                def sub_ino(m, n=n):
                    w = m.group(1)
                    if len(w) < n:
                        return w
                    t = self.ino_token(int(w))
                    return (b"<>" if skel else t.encode()) if t else w
                b2 = NUMWORD.sub(sub_ino, b2)
            elif k == "wall-clock" and self.windows:
                b2 = self._wall(b2, r, skel, clocks, where)
            elif k == "redacted-temp" and side is not None and side.tmp_name:
                b2 = r["rx"].sub(lambda m, r=r: self._redacted_temp(m, r, skel), b2)
            elif k == "plan-id" and side is not None and _call_word(side.rec, 0) in r.get("calls", []):
                given = _arg_after(side.rec, "--plan")
                # a plan the converter derived ($PLAN1: an apply's, or a dry run's from the files
                # the next apply of that plan deleted) is compared as it is: a replay recomputes it
                # from the files it restored, so a dry run that prints another plan is a difference
                derived = any(PLAN_VAR.match(n) and isinstance(e, dict) and isinstance(e.get("plan_of"), list)
                              for n, e in (side.rec.get("vars") or {}).items())

                def sub_dry(m, derived=derived):
                    if derived:
                        return m.group(0)
                    return b"<>" if skel else m.group(1) + b"<plan>" + m.group(3) + b"<plan>"

                def sub_was(m, given=given):
                    if skel:
                        return b"<>"
                    x = b"<the call's --plan>" if m.group(2) == given else m.group(2)
                    return m.group(1) + x + m.group(3) + b"<plan>"
                if where == "paths":
                    # an argument: the call's own --plan value, a 12 hex word (a stale plan a
                    # dry run printed in another step; $PLAN1 where it is the plan of the
                    # files the call deletes, which the converter derived)
                    if given is not None and b2 == given and PLAN_HEX.fullmatch(b2):
                        b2 = b"<>" if skel else b"<plan>"
                else:
                    b2 = PLAN_DRY.sub(sub_dry, b2)
                    b2 = PLAN_WAS.sub(sub_was, b2)
            elif k == "mask" and r.get("records") and not any(
                    re.fullmatch(x, ((side.rec.get("id") if side is not None else None) or "")) for x in r["records"]):
                pass        # a mask for the listed records only
            elif k == "mask" and r.get("argv_flag"):
                # the masked group 1 must be a flag (--NAME) the call itself gave: anything
                # else stays as it is
                flags = set()
                if side is not None:
                    import callrec
                    for a in side.rec.get("call") or []:
                        try:
                            w = callrec.bs_decode(a)
                        except Exception:
                            continue
                        if w.startswith(b"--") and len(w) > 2:
                            flags.add(w[2:].split(b"=", 1)[0])

                def sub_flag(m, r=r, flags=flags):
                    if m.group(1) not in flags:
                        return m.group(0)
                    return b"<>" if skel else m.expand(r["as"].encode("utf-8"))
                b2 = r["rx"].sub(sub_flag, b2)
            elif k == "mask":
                # `as` is a template: \1 keeps what group 1 matched
                b2 = r["rx"].sub(b"<>" if skel else r["as"].encode("utf-8"), b2)
            elif k == "age" and side is not None and side.t0 is not None:
                b2 = self._age(b2, r, skel)
            elif k == "rename" and "define" in r:
                rx = self._value_rx(r)
                if rx is not None:
                    pins = self.pinned.get(r["id"]) or set()

                    def sub_def(m, r=r, pins=pins):
                        w = m.group(1)
                        full = self._full_of(r, w)
                        if full is None or full in pins:
                            return w
                        tok = self._number(r, full, skel)
                        if skel:
                            return tok
                        return tok + (b">" if len(w) == len(full) else "/{}>".format(len(w)).encode())
                    b2 = rx.sub(sub_def, b2)
            elif k == "duration" and r.get("text_rx"):
                for rx, t in r["text_rx"]:
                    if t.get("where") and where not in t["where"]:
                        continue

                    def sub_dur(m):
                        n = int(m.group(1))
                        if self.dur_bound is not None and n > self.dur_bound:
                            return m.group(0)
                        return m.group(0)[:m.start(1) - m.start(0)] + (b"<>" if skel else b"<ms>") + m.group(0)[m.end(1) - m.start(0):]
                    b2 = rx.sub(sub_dur, b2)
            elif k == "budget-left" and r.get("text_rx") and self.side is not None:
                for rx, t in r["text_rx"]:
                    if t.get("where") and where not in t["where"]:
                        continue

                    def sub_left(m, t=t):
                        tok = self.budget_token(r, t, int(m.group(1)))
                        if tok is None:
                            return m.group(0)
                        return m.group(0)[:m.start(1) - m.start(0)] + (b"<>" if skel else tok.encode()) + m.group(0)[m.end(1) - m.start(0):]
                    b2 = rx.sub(sub_left, b2)
            elif k == "rename":
                def sub_pat(m, r=r):
                    v = m.group(1) if m.groups() else m.group(0)
                    tok = self._number(r, v, skel) + (b"" if skel else b">")
                    whole = m.group(0)
                    if m.groups():
                        return whole[:m.start(1) - m.start(0)] + tok + whole[m.end(1) - m.start(0):]
                    return tok
                b2 = r["rx"].sub(sub_pat, b2)
            if b2 != b and not skel:
                self._hit(r)
                hits.append(r)
            b = b2
        return b, hits, clocks

    def skeleton(self, b, where):
        return self.text(b, where, skel=True)

    def known_skeleton(self, b, where):
        """b as skeleton gives it, except that a rename value that already has its number keeps
        it (`<nonce#3`): what tells apart two volatile roots alike in everything but values an
        earlier text numbered (prime). Numbers nothing and keeps nothing in the cache."""
        return self._text(b, where, "known")[0]

    def clock_key(self, b):
        """The epochs of the times the wall-clock rule would take out of b, in order; numbers
        nothing (for ordering in prime)."""
        out = []
        for r in self.active("content"):
            if r["kind"] == "wall-clock" and self.windows:
                self._wall(b, r, True, out, "content")
        return [e for e, _ in out]

    def _age(self, b, r, skel):
        """locate's `age: <n><unit> <tier>` line -> the rule's token when it is what
        skills/locate.pm _age prints for the date line of the same text and some now in this
        side's own run (whole seconds from clock.t0 to t1 + 1); else kept as it is, so a wrong
        number, unit or tier, or an age from another clock, is a difference."""
        side = self.side
        dm = r["date_rx"].search(b)
        epoch = _iso_epoch(dm.group(1)) if dm else None
        if epoch is None:
            return b
        lo, hi = side.t0 - epoch, int(side.t1) + 1 - epoch
        if hi - lo > 7200:
            return b
        due = {locate_age(s) for s in range(lo, hi + 1)}

        def sub(m):
            if m.group(1).decode("ascii", "replace") not in due:
                return m.group(0)
            return b"<>" if skel else r["as"].encode("utf-8")
        return r["rx"].sub(sub, b)

    def _redacted_temp(self, m, r, skel):
        """[redacted:high-entropy]<rest of $TMP>/<tmp_name> -> the rule's token, the rest of the
        run after it kept as it is. The masked part must be this side's own temp-folder
        continuation: it ends with the record's tmp_name as a whole path part, and it is a
        suffix of the side's $TMP real path when that is known (a replay's actual side), else
        no longer than $TMP and with no placeholder in it. Anything else (an empty run, a run
        with no tmp_name part, text left after the marker that is not a temp path) is kept."""
        side = self.side
        run = m.group(1)
        name = b"/" + side.tmp_name
        i = 0
        while True:
            j = run.find(name, i)
            if j < 0:
                return m.group(0)
            end = j + len(name)
            if end == len(run) or run[end:end + 1] == b"/":
                break
            i = j + 1
        span = run[:end]
        if side.tmp_real is not None:
            if not side.tmp_real.endswith(span):
                return m.group(0)
        elif (isinstance(side.tmp_len, int) and len(span) > side.tmp_len) or b"$" in span:
            return m.group(0)
        return (b"<>" if skel else r["as"].encode("utf-8")) + run[end:]

    def _wall(self, b, r, skel, clocks, where):
        """Real-clock times out (<wall-clock:SHAPE>), each appended to clocks as (epoch,
        precision): a time that falls in any window of the comparison (from back_s before a
        side's call to ahead_s after it; a zoneless form is read in the record's TZ, or in a
        record with no known zone gets 14 hours more, for the zone it was written in). SHAPE is
        the time as written with each digit as D (and RFC 2822's day and month names as Xxx, its
        day of month D?D, 1 or 2 digits by the date alone), its zone kept literally, except that a zone whose offset is the one
        the side's own record TZ has at that instant becomes <tz-offset:Z> (Z its text with
        each digit as D): the format, the fraction's length and the zone's form are compared
        exactly, and a zone that is not the record's (a fixed Z, another offset) stays a
        difference, while a DST change between the recording and the replay is not one; only
        the instant is checked apart. In paths
        only the call's own run (ahead_s before and after it): a file name stamped with a
        test-clock time must keep it, or two files would look alike. In a replay a time the
        call was given (its inputs hold that exact text, see pinned_inputs) keeps its literal."""
        back, ahead = r.get("back_s", 32 * 86400), r.get("ahead_s", 900)
        if where == "paths":
            back = ahead
        wins = [(t0 - back, t1 + ahead) for t0, t1 in self.windows]
        given = (self.pinned.get("<times>") or set()) if self.mode != "compare" else set()
        # a given time inside the recorded call's own run (from its start, clock.t0, to 1 s after
        # its end; a form without seconds from the start of t0's minute) could just as well be
        # the recorded helper's own fresh reading of the real clock in the same second (an
        # earlier step's row written then): not kept literal. A given time before t0 cannot be
        # a reading of this call (t0 is taken before the helper starts, floored to whole
        # seconds), so the recorded helper copied it: it keeps its literal
        busy = self.pinned.get("<run>") or (0, -1)
        tz = self.side.tz if self.side is not None else None
        found = []

        def in_run(e, prec, zoneless):
            # the run's window for a given time: from t0 (a form without seconds: the start of
            # t0's minute, never the minute before it) to 1 s after the end. A zoneless form in
            # a record with no known TZ is local time read as UTC: compared as it is
            if zoneless:
                return busy[0] <= e <= busy[1]
            lo = busy[0] - busy[0] % prec if prec else busy[0]
            return lo <= e <= busy[1]

        def local_epoch(e):
            # a zoneless local time (read as UTC) in the record's TZ -> epoch seconds, or None
            # when the record has no zone this machine knows
            off = zone_offset(tz, e)
            if off is None:
                return None
            o2 = zone_offset(tz, e - off)
            return e - (off if o2 is None else o2)

        def take(m, e, prec, zoneless=False, zone=None):
            if e is None or not any(lo <= e <= hi + (14 * 3600 if zoneless else 0) + prec for lo, hi in wins):
                return m.group(0)
            w = m.group(0)
            if w in given and not in_run(e, prec, zoneless):
                return w
            found.append((m.start(), e, prec))
            if skel:
                return b"<>"
            head = w if zone is None else w[:m.start(zone) - m.start(0)]
            tail = b"" if zone is None else w[m.start(zone) - m.start(0):]
            shape = re.sub(rb"[0-9]", b"D", re.sub(rb"[A-Z][a-z]{2}", b"Xxx", head))
            if rx is RFC2822:
                # RFC 2822's day of month has 1 or 2 digits by the date alone (2 Nov, 24 Oct):
                # one shape for both, so a replay on another day of the month is no difference
                shape = re.sub(rb"^Xxx, D{1,2} ", b"Xxx, D?D ", shape)
            elif rx is LSTART:
                # so has an lstart's, always after one space
                shape = re.sub(rb"^Xxx Xxx D{1,2} ", b"Xxx Xxx D?D ", shape)
            if tail and zone_offset(tz, e) == _tz_secs(tail):
                # the record's own zone at that instant (a DST zone moves between recording
                # and replay): its form is kept, its digits are not
                tail = b"<tz-offset:" + re.sub(rb"[0-9]", b"D", tail) + b">"
            return b"<wall-clock:" + shape + tail + b">"

        def gm(*f):
            try:
                return calendar.timegm(tuple(int(x) for x in f) + (0, 0, 0))
            except (ValueError, OverflowError):
                return None

        def iso(m):
            e = gm(m.group(1), m.group(2), m.group(3), m.group(4), m.group(5), m.group(6))
            return take(m, None if e is None else e - _tz_secs(m.group(8)), 0, zone=8)

        def human(m):
            e = gm(m.group(1), m.group(2), m.group(3), m.group(4), m.group(5), m.group(6) or 0)
            # minute precision when it has no seconds
            return take(m, None if e is None else e - _tz_secs(m.group(7)), 0 if m.group(6) else 60, zone=7)

        def rfc(m):
            mon = MONTHS.get(m.group(2))
            if not _weekday_ok(m.group(0)[:3], m.group(3), mon, m.group(1)):
                return m.group(0)
            e = gm(m.group(3), mon, m.group(1), m.group(4), m.group(5), m.group(6)) if mon else None
            return take(m, None if e is None else e - _tz_secs(m.group(7)), 0, zone=7)

        def stamp(m):
            # a zoneless YYYY-MM-DD_HH-MM-SS is local time: its instant is read in the record's
            # TZ (so a DST change between the recording and the replay moves no stamp); with no
            # zone known it stays local time read as UTC, its window 14 hours wider
            e = gm(*m.groups())
            u = local_epoch(e) if e is not None else None
            return take(m, u, 0) if u is not None else take(m, e, 0, zoneless=True)

        def epoch(m):
            return take(m, int(m.group(1)), 0)

        def lst(m):
            # a zoneless lstart is local time, read in the record's TZ as a stamp is
            mon = MONTHS.get(m.group(1))
            if not _weekday_ok(m.group(0)[:3], m.group(6), mon, m.group(2)):
                return m.group(0)
            e = gm(m.group(6), mon, m.group(2), m.group(3), m.group(4), m.group(5)) if mon else None
            u = local_epoch(e) if e is not None else None
            return take(m, u, 0) if u is not None else take(m, e, 0, zoneless=True)
        for rx, f in ((ISO, iso), (HUMAN, human), (RFC2822, rfc), (FILESTAMP, stamp), (LSTART, lst), (EPOCH, epoch)):
            found.clear()
            b = rx.sub(f, b)
            # in the order they stand in the text: each pass keeps the earlier ones' order
            clocks.extend((e, p) for _, e, p in found)
        return b

    def digest_token(self, w):
        """<sha256:P> for the sha256 of a listed file's bytes (P its path, normalised, with the
        digest itself written <self> where the name holds it), <sha256:P/8> for its first 8
        digits; None for a digest of no listed file."""
        side = self.side
        full = w.decode() if len(w) == 64 else None
        if full is None:
            c = side.digest8.get(w.decode(), ())
            full = c[0] if len(c) == 1 else None
        paths = side.digests.get(full) if full else None
        if not paths:
            return None
        self._in_digest = True
        try:
            ps = sorted(self.text(p.replace(full, "<self>").replace(full[:8], "<self/8>").encode("utf-8", "surrogatepass"),
                                  "paths").decode("utf-8", "surrogatepass") for p in paths)
        finally:
            self._in_digest = False
        return "<sha256:{}{}>".format("|".join(ps), "" if len(w) == 64 else "/8").encode("utf-8", "surrogatepass")

    def ino_token(self, n, dev=None):
        """<ino:P> for an inode of a listed entry (P its path; P@pre for the version the call
        replaced or removed). A "dev:ino" value must match an entry's device too when the
        record's entries carry devices; only a record without them matches by inode alone."""
        side = self.side
        if side is None:
            return None
        if dev is not None and side.has_dev:
            ps = side.devino.get((dev, n))
        else:
            ps = side.ino.get(n)
        if not ps:
            return None
        # a number that a file has now and another one, gone by now, had before the call: a file system
        # that gives a number again (ext4) has made it the new file's, one that does not (NTFS) has not
        now = [p for p in ps if not p.endswith("@pre")]
        return "<ino:{}>".format("|".join(sorted(now or ps)))

    # ---- JSON
    def json_value(self, v, where="json", skel=False):
        """v with JSON keys and strings through the text rules and the member rules (keys, pid,
        file-identity, len-shift) applied; types are kept by the keys rule, and the typed check
        runs on keys_only() before this."""
        act = self.active("json")
        scalar = lambda k, y, under, row: self._member(k, y, under, skel, row)    # noqa: E731

        def walk(x, under, row):
            if isinstance(x, dict):
                row = _row_of(x, row)
                out = {}
                for k, y in self._sorted_items(x):
                    k2 = self.text(k.encode("utf-8", "surrogatepass"), where, skel).decode("utf-8", "surrogatepass")
                    self._parent = x
                    s = scalar(k, y, under, row)
                    y2 = s if s is not None else walk(y, under | {k}, row)
                    if k2 in out:      # two keys made alike: keep both, visibly
                        k2 = k
                    out[k2] = y2
                return out
            if isinstance(x, list):
                return [walk(y, under, row) for y in x]
            if isinstance(x, str):
                xb = x.encode("utf-8", "surrogatepass")
                out = self.text(xb, where, skel).decode("utf-8", "surrogatepass")
                c = None if skel else self.clocks(xb, where)
                return Clocked(out, c) if c else out
            if wall and isinstance(x, int) and not isinstance(x, bool) and 10 ** 9 <= x < 10 ** 10:
                b = str(x).encode()
                c = self.clocks(b, where)
                if c or skel:
                    t = self.text(b, where, skel).decode()
                    if t != str(x):
                        return t if skel else Clocked(t, c)
            return x
        wall = any(r["kind"] == "wall-clock" for r in act) and bool(self.windows)
        return walk(v, frozenset(), None)

    def _is_duration(self, r, k, y, under, row):
        """Whether the member k: y is a duration the duration rule r sets aside (row: the `ev`
        of the nearest object around it that has one, None when there is none; an _Own when
        the member is the row's own, not inside an object nested in it)."""
        events = r.get("events", [])
        if isinstance(row, _Own) and row in events and _key_match(r.get("keys", []), k):
            pass
        elif under and any(u in under for u in r.get("under", [])) and (
                row is None or row in events or (self.mode == "compare" and row in r.get("copied", []))):
            pass
        else:
            return False
        if self.dur_bound is None:
            return True
        # in a replay: a non-negative number no longer than the longer call, plus the time the
        # record's start seam moved the helper's start back where the row counts from that start
        # (hook.pl _start_ms: STORE_TEST_HOOK_START_AGO_MS under STORE_TEST_MODE=1; stop_timing's
        # ms and start_ms count from it)
        bound = self.dur_bound
        sa = r.get("seam_ago") or {}
        if isinstance(row, _Own) and row in sa.get("events", []) and k in sa.get("keys", []):
            bound += self.seam_value(sa.get("env")) or 0
        return isinstance(y, (int, float)) and not isinstance(y, bool) and 0 <= y <= bound

    def seam_value(self, name):
        """The record's test seam `name` (an env value of 1 to 6 digits, honoured only under
        STORE_TEST_MODE=1, as util::test_mode reads it) as an int, else None."""
        if not name or self.side is None:
            return None
        import callrec
        env = self.side.rec.get("env") or {}

        def text(v):
            try:
                return callrec.bs_decode(v).decode("utf-8") if v is not None else ""
            except Exception:
                return ""
        x = text(env.get(name))
        return int(x) if text(env.get("STORE_TEST_MODE")) == "1" and re.fullmatch(r"[0-9]{1,6}", x) else None

    def _member(self, k, y, under, skel=False, row=None):
        """The member rules (keys, duration, sha8-of, pid, file-identity, len-shift) for the JSON
        member k: y (`under`: the names of the objects it is in; row: the `ev` of the nearest
        object around it that has one, or None): its normalised value, or None when no member
        rule applies."""
        act = self.active("json")
        for r in act:
            if r["kind"] == "budget-left" and _int(y) and isinstance(row, _Own) \
                    and row in r.get("events", []) and self.side is not None:
                it = next((t for t in r.get("items", []) if t.get("key") == k), None)
                if it is not None:
                    tok = self.budget_token(r, it, y)
                    if tok is not None:
                        if not skel:
                            self._hit(r)
                        return tok
        for r in act:
            if r["kind"] == "digest-of" and isinstance(y, str) and HEX64.fullmatch(y):
                t = self._derived_digest(r, k, y)
                if t is not None:
                    if not skel:
                        self._hit(r)
                    return t
        for r in act:
            if (r["kind"] == "keys" and (_key_match(r.get("keys", []), k) or (under and any(u in under for u in r.get("under", []))))) or (
                    r["kind"] == "duration" and self._is_duration(r, k, y, under, row)):
                if isinstance(y, (dict, list)):
                    return None
                if not skel:
                    self._hit(r)
                return {str: "<{}>".format(r["as"]), bool: y, type(None): None}.get(type(y), 0)
        num = _int(y)
        for r in act:
            if r["kind"] == "sha8-of" and isinstance(y, str) and _key_match(r.get("keys", []), k):
                if not skel:
                    self._hit(r)
                yb = y.encode("utf-8", "surrogatepass")
                if self.mode != "compare":
                    if yb in (self.pinned.get("<hex8>") or ()):
                        self.kept_literal = True
                        return y        # given to the call: copied as it is
                elif self.side is not None and yb in self.side.given_hex8():
                    return "<sha8:given>"
                v = self.side.stdout_sha8() if self.side is not None else None
                return "<sha8:stdout>" if v is None or v == yb else "<sha8:other>"
        for r in act:
            if r["kind"] == "pid" and num and _key_match(r.get("keys", []), k):
                if y < 2:
                    return None     # no process (0), init (1), an error value: compared as it is
                if not skel:
                    self._hit(r)
                if self.side is not None and y == self.side.runner_pid:
                    return "<runner-pid>"
                if self.mode != "compare" and y in (self.pinned.get("<pids>") or ()):
                    self.kept_literal = True
                    return y
                return "<pid>"
        for r in act:
            if r["kind"] == "file-identity" and _key_match(r.get("keys", []), k):
                t = None
                if num:
                    t = self.ino_token(y)
                elif isinstance(y, str) and DEVINO.match(y):
                    d, i = DEVINO.match(y).groups()
                    t = self.ino_token(int(i), int(d))
                if t:
                    if not skel:
                        self._hit(r)
                    return t
        for r in act:
            if r["kind"] == "len-shift" and num and _key_match(r.get("keys", []), k):
                return Shift(y, r, k)
        for r in act:
            if (r["kind"] == "masked-width" and isinstance(y, (int, float)) and not isinstance(y, bool)
                    and _key_match(r.get("keys", []), k) and under and any(u in under for u in r.get("under", []))
                    and self.side is not None):
                if not skel:
                    self._hit(r)
                return PidSized(y, r, self.side.masked_widths(tuple(r.get("members", ())), tuple(r.get("objects", ()))))
        return None

    def budget_token(self, r, it, v):
        """budget-left: <budget-left:KEY> when v (ms) is what is left of the hook's budget for
        that phase in this side's call (hook.pl _stop_left: min(cap, budget - reserve - keep -
        the time since the helper started), at least floor), else None. The budget is
        budget_ms, or the record's seam_widen value when wider (STORE_TEST_MODE=1); the time
        since the start is at least the record's seam_ago (main.pl's mark moved back) and, in a
        replay, at most that plus the longer call's run time and slack_ms (between two
        recordings an earlier call may have written the row: no lower bound but floor)."""
        env = self.side.rec.get("env") or {}
        import callrec

        def seam(name):
            x = env.get(name) if name else None
            try:
                x = callrec.bs_decode(x).decode("utf-8") if x is not None else ""
            except Exception:
                x = ""
            tm = callrec.bs_decode(env.get("STORE_TEST_MODE")).decode("utf-8", "replace") if env.get("STORE_TEST_MODE") else ""
            return int(x) if tm == "1" and re.fullmatch(r"[0-9]{1,6}", x) else None
        budget = r.get("budget_ms", 0)
        w = seam(r.get("seam_widen"))
        if w is not None and w > budget:
            budget = w
        ago = seam(r.get("seam_ago")) or 0
        left = budget - r.get("reserve_ms", 0) - it.get("keep", 0) - ago
        hi = min(it["cap"], max(left, 0))
        lo = it.get("floor", 0)
        if self.dur_bound is not None:
            lo = max(lo, min(hi, left - int(self.dur_bound)) - 1)
        if it.get("floor") is not None and hi < it["floor"]:
            hi = it["floor"]
        if not isinstance(v, int) or not lo <= v <= hi:
            return None
        return "<budget-left:{}>".format(it.get("key"))

    def _derived_digest(self, r, k, y):
        """digest-of: the token for the member k: y of the object being walked (self._parent),
        or None when no item of r names k there."""
        par = self._parent if isinstance(self._parent, dict) else None
        if par is None:
            return None
        if not any(it.get("key") == k for it in r.get("members", [])):
            return None
        # a value the call was given (a cache it kept or rewrote with the mark it read: the
        # restore gave it the recording's own value, which hashes the recording's paths) is no
        # digest this side computed: in a replay it keeps its literal, so copying it is still
        # checked; between two recordings each side's given value is <sha256:given>. A
        # `window` mark in a cache this side's call wrote anew is checked like any other digest
        # instead, even when it equals a given literal: a fresh digest of the window the call
        # read can equal a given mark by chance, where the given cache was made over the same
        # bytes in another file. GB-05#250/7/1: the given gsd-scan.json names step 6's
        # transcript under -x, the call scans the one under C--w-repo (another path and inode,
        # so gsd.pm scan reuses no cache and reads it from the start), and the two hold the same
        # 466 bytes, so the recorded helper's fresh mark equals the given one. In a replay the
        # restore puts the replay's own paths into those bytes (the transcript's cwd), so the
        # replayed helper's fresh mark is another value, while the given literal still hashes
        # the recording's. Each side's value is then its window's digest where that side can
        # check it (the recording's value too, when the file holds no placeholder), else the
        # token; a copy of the given mark, which hashes no window this side holds, keeps its
        # literal and differs. Only a window mark: a given `of` digest (filled_sha256) copied
        # into a file written anew keeps its literal, and a cache the call kept (not written
        # anew) keeps the given literal as before, so a port that rewrites a kept cache still
        # differs.
        yb = y.encode("ascii")
        if self.mode != "compare":
            win = any(it.get("key") == k and "window" in it for it in r.get("members", []))
            wrote = win and self.side is not None and self.side.rewrote(getattr(self, "cur_file", None))
            if yb in (self.pinned.get("<hex64>") or ()) and not wrote:
                self.kept_literal = True
                return y
        elif self.side is not None and yb in self.side.given_hex64():
            return "<sha256:given>"
        # a side that can check its value (it has the raw bytes, or a decoder) and finds it is
        # not the digest keeps the literal, so two different wrong values still differ
        checkable = self.side is not None and self.side.decode is not None
        for it in r.get("members", []):
            if it.get("key") != k:
                continue
            raw = None
            if "of" in it:
                names = it["of"]
                if not all(isinstance(par.get(n), str) for n in names):
                    continue
                parts = [self.side.raw_text(par[n].encode("utf-8", "surrogatepass")) if self.side else None for n in names]
                if all(x is not None for x in parts):
                    raw = it.get("sep", "").encode("utf-8").join(parts)
                tok = "<sha256:of:{}>".format("+".join(names))
            else:
                w = it.get("window") or {}
                pth, off = par.get(w.get("path")), par.get(w.get("offset"))
                if not isinstance(pth, str) or not _int(off) or off < 0:
                    continue
                data = self.side.file_raw(pth) if self.side else None
                if data is not None:
                    if off > len(data):
                        return None     # a file only grows: no such window was read; as it is
                    n = min(off, int(w.get("max", 256)))
                    raw = data[off - n:off]
                tok = "<sha256:window:{}>".format(w.get("path"))
            if raw is None:
                # a recording that keeps no raw bytes of that text cannot be checked: its own
                # digest; a side with a decoder that still has no bytes (its decoder raised, the
                # file is missing) compares the value as it is
                return None if checkable else tok
            return tok if hashlib.sha256(raw).hexdigest() == y else None
        return None

    # ---- JSON bytes
    def json_form(self, b, kind, where="json", specs=()):
        """The JSON text b (kind "json" or "jsonl") as bytes with only what the rules cover
        replaced: every key, whitespace byte, comma, number literal and string escape stays as
        written; a string's raw text (escapes as written) goes through the text rules; a value
        a member rule covers becomes its normalised value (<shift> for a len-shift number, whose
        value value_diff checks). Members of an object whose keys hold drawn values (a nonce)
        are put in the order of their normalised keys when the side wrote them sorted by key
        (the order then follows the drawn values); a list a sorted-by spec names is put in the
        order of its rendered items. None when b does not scan as JSON here."""
        self.quiet, quiet = True, self.quiet
        try:
            if kind == "json":
                return self._form_doc(b, where, specs, at_root=True)
            out, slots = [], []
            member = [s["member"] for s in specs if "member" in s]
            for ln in b.split(b"\n"):
                if not ln.strip():
                    out.append(ln)
                    continue
                f = self._form_doc(ln, where, specs, at_root=True)
                if f is None:
                    return None
                if member:
                    try:
                        v = json.loads(ln)
                    except ValueError:
                        v = None
                    if isinstance(v, dict) and any(m in v for m in member):
                        slots.append(len(out))
                out.append(f)
            if slots:
                items = sorted(out[i] for i in slots)
                for i, x in zip(slots, items):
                    out[i] = x
            return b"\n".join(out)
        finally:
            self.quiet = quiet

    def _form_doc(self, b, where, specs, at_root=False):
        at = {s["at"] for s in specs if "at" in s}
        try:
            # the parsed value goes along: a member rule may depend on a sibling (a row's ev)
            node = json.loads(b)
        except ValueError:
            return None
        try:
            i = _ws(b, 0)
            f, j = self._form_value(b, i, where, None, frozenset(), "", at, node, None)
            k = _ws(b, j)
        except (ValueError, IndexError):
            return None
        if k != len(b):
            return None
        return b[:i] + f + b[j:]

    def _form_value(self, b, i, where, key, under, path, at, node=None, row=None, parent=None):
        c = b[i:i + 1]
        inner = under | {key} if key is not None else under
        if c == b"{":
            obj = node if isinstance(node, dict) else {}
            row = _row_of(obj, row)
            j = _ws(b, i + 1)
            parts, seps = [], [b[i + 1:j]]
            if b[j:j + 1] == b"}":
                return b"{" + seps[0] + b"}", j + 1
            while True:
                m = JSTR.match(b, j)
                if not m:
                    raise ValueError("key")
                kraw = m.group(1)
                k = json.loads(m.group(0).decode("utf-8", "surrogatepass"))
                j2 = _ws(b, m.end())
                if b[j2:j2 + 1] != b":":
                    raise ValueError(":")
                j3 = _ws(b, j2 + 1)
                kn = self.text(kraw, where)
                v, j4 = self._form_value(b, j3, where, k, inner, path + "." + k if path else k, at, obj.get(k), row, obj)
                parts.append((k, kraw, kn, b'"' + kn + b'"' + b[m.end():j3] + v))
                j5 = _ws(b, j4)
                ch = b[j5:j5 + 1]
                if ch == b",":
                    j6 = _ws(b, j5 + 1)
                    seps.append(b[j4:j6])
                    j = j6
                    continue
                if ch == b"}":
                    seps.append(b[j4:j5])
                    end = j5 + 1
                    break
                raise ValueError("}")
            keys = [p[0] for p in parts]
            if len(parts) > 1 and keys == sorted(keys) and any(self.skeleton(p[1], where) != p[1] for p in parts):
                parts = sorted(parts, key=lambda p: (p[2], p[3]))
            out = b"{" + seps[0]
            for n, p in enumerate(parts):
                out += p[3] + seps[n + 1]
            return out + b"}", end
        if c == b"[":
            j = _ws(b, i + 1)
            items, seps = [], [b[i + 1:j]]
            if b[j:j + 1] == b"]":
                return b"[" + seps[0] + b"]", j + 1
            arr = node if isinstance(node, list) else []
            while True:
                v, j2 = self._form_value(b, j, where, None, inner, path, at, arr[len(items)] if len(items) < len(arr) else None, row)
                items.append(v)
                j3 = _ws(b, j2)
                ch = b[j3:j3 + 1]
                if ch == b",":
                    j4 = _ws(b, j3 + 1)
                    seps.append(b[j2:j4])
                    j = j4
                    continue
                if ch == b"]":
                    seps.append(b[j2:j3])
                    end = j3 + 1
                    break
                raise ValueError("]")
            if path in at:
                items = sorted(items)
            out = b"[" + seps[0]
            for n, x in enumerate(items):
                out += x + seps[n + 1]
            return out + b"]", end
        # a scalar: the member rules see it as json_value does (members of objects only)
        if c == b'"':
            m = JSTR.match(b, i)
            if not m:
                raise ValueError("string")
            y = json.loads(m.group(0).decode("utf-8", "surrogatepass"))
            lit, end = m.group(0), m.end()
        else:
            m = JNUM.match(b, i) or JLIT.match(b, i)
            if not m:
                raise ValueError("value")
            lit, end = m.group(0), m.end()
            y = json.loads(lit)
        self.kept_literal = False
        self._parent = parent
        res = self._member(key, y, under, row=row) if key is not None else None
        if res is not None:
            if self.kept_literal:       # a given pid or sha8: its literal is compared
                return lit, end
            # a number keeps its form (digits as D: an integer, a fraction, an exponent)
            form = b":" + re.sub(rb"[0-9]+", b"D", lit) if c != b'"' and not JLIT.fullmatch(lit) else b""
            if isinstance(res, Shift):
                return b"<shift" + form + b">", end
            if isinstance(res, PidSized):
                return b"<pid-sized" + form + b">", end
            return b"<m:" + json.dumps(res, ensure_ascii=False).encode("utf-8", "surrogatepass") + form + b">", end
        if c == b'"':
            return b'"' + self.text(m.group(1), where) + b'"', end
        if _int(y) and 10 ** 9 <= y < 10 ** 10:
            return self.text(lit, where), end
        return lit, end

    def keys_only(self, v, where="json"):
        """v with only its object keys through the text rules: for the typed check, so a nonce in
        a key is no difference while every value keeps its own type."""
        if isinstance(v, dict):
            out = {}
            for k, y in self._sorted_items(v):
                k2 = self.text(k.encode("utf-8", "surrogatepass"), where).decode("utf-8", "surrogatepass")
                out[k2 if k2 not in out else k] = self.keys_only(y, where)
            return out
        if isinstance(v, list):
            return [self.keys_only(y, where) for y in v]
        return v

    def _sorted_items(self, d):
        """Members in an order that does not depend on the volatile parts of their keys: by key
        with those parts taken out; keys alike that way by their values with those parts taken
        out; then by the key itself (members alike in both ways)."""
        if len(d) < 2:
            return list(d.items())
        ks = [(self.skeleton(k.encode("utf-8", "surrogatepass"), "json"), k, v) for k, v in d.items()]
        count = {}
        for s, _, _ in ks:
            count[s] = count.get(s, 0) + 1

        def order(t):
            s, k, v = t
            if count[s] > 1:
                return (s, json.dumps(self.json_value(v, "json", skel=True), sort_keys=True, default=str), k)
            return (s, "", k)
        return [(k, v) for _, k, v in sorted(ks, key=order)]


def parse_json(b):
    """(kind, value): ("json", v) for a JSON document, ("jsonl", [v...]) for JSON lines, else (None, None)."""
    try:
        t = b.decode("utf-8")
    except UnicodeDecodeError:
        return None, None
    s = t.strip()
    if not s:
        return None, None
    if s[0] in "{[":
        try:
            return "json", json.loads(s)
        except ValueError:
            pass
        lines = [ln for ln in t.split("\n") if ln.strip()]
        try:
            return "jsonl", [json.loads(ln) for ln in lines]
        except ValueError:
            return None, None
    return None, None


def type_diff(a, b, path="$"):
    """The first path where the JSON types differ, or the structure does (keys, lengths)."""
    ta, tb = TYPE.get(type(a)), TYPE.get(type(b))
    if ta != tb:
        return "{}: {} vs {}".format(path, ta, tb)
    if isinstance(a, dict):
        if sorted(a) != sorted(b):
            only_a = sorted(set(a) - set(b))
            only_b = sorted(set(b) - set(a))
            return "{}: keys only in expected {} / only in actual {}".format(path, only_a[:5], only_b[:5])
        for k in sorted(a):
            d = type_diff(a[k], b[k], "{}.{}".format(path, k))
            if d:
                return d
    elif isinstance(a, list):
        if len(a) != len(b):
            return "{}: {} items vs {}".format(path, len(a), len(b))
        for i, (x, y) in enumerate(zip(a, b)):
            d = type_diff(x, y, "{}[{}]".format(path, i))
            if d:
                return d
    return None


class ShiftCtx:
    """What len-shift needs about one comparison: the difference in $TMP's length (b minus a),
    the counts of $TMP-rooted placeholders in each text of either record, who counts uses, and
    where the JSON text being compared sits (its path key on each side in the records' `state`,
    "pre" or "post"; None for stdout and the other streams), for the rule's `texts`."""

    def __init__(self, na, nb, paths=(None, None), state=None):
        a = na.side.tmp_len if na.side else None
        b = nb.side.tmp_len if nb.side else None
        # the $TMP length part holds between two recordings only: a replay pads $TMP to the
        # recorded length, so there a difference in it is no shift
        self.delta = (b - a) if isinstance(a, int) and isinstance(b, int) and na.mode == "compare" else 0
        self.na, self.nb = na, nb
        self.paths, self.state = paths, state
        self._counts = None

    def counts(self):
        if self._counts is None:
            self._counts = set()
            for n in (self.na, self.nb):
                if n.side is not None:
                    self._counts |= n.side.tmp_counts()
        return self._counts

    def text_of(self, rule, place, path):
        """The path key of the text the offset at JSON place `place` ("$.classic.off") points
        into, by the len-shift rule's `texts` ({file, at, text}: `file` a path pattern whose
        `*`s match within one path part, `text` the pointed-into path with {1}, {2}... for what
        they matched); None for an offset no entry names (a transcript's, one on stdout)."""
        if path is None:
            return None
        try:
            p = json.loads(path) if path.startswith('"') else path
        except ValueError:
            return None
        if not isinstance(p, str):
            return None
        for t in rule.get("texts", []):
            if place != "$." + t["at"]:
                continue
            rx = "^" + re.escape(t["file"]).replace(r"\*", "([^/]*)") + "$"
            m = re.match(rx, p)
            if m:
                txt = t["text"]
                for i, g in enumerate(m.groups(), 1):
                    txt = txt.replace("{%d}" % i, g)
                return json.dumps(txt, sort_keys=True)
        return None

    def dur_move(self, rule, place, n):
        """How far the real-clock durations move the offset at JSON place `place`, whose value
        in record a is n, from a to b: the signed sum of the width differences (b's width minus
        a's) of the durations in the text it points into (text_of) whose line ends at or before
        n in a's text, the texts compared in the same state. 0 when no entry names the offset,
        there is no duration rule, either side lacks the text, the two texts hold other numbers
        of durations, or a's position of a duration whose width differs is not known: the offset
        is then compared without this move."""
        dr = next((r for r in self.na.rules if r["kind"] == "duration"), None)
        widths = tuple(rule.get("widths", []))
        ka, kb = (self.text_of(rule, place, p) for p in self.paths)
        if (dr is None and not widths) or ka is None or kb is None or self.na.side is None or self.nb.side is None:
            return 0
        ra = self.na.side.duration_rows(dr or {}, self.state, ka, widths)
        rb = self.nb.side.duration_rows(dr or {}, self.state, kb, widths)
        if ra is None or rb is None or len(ra) != len(rb):
            return 0
        move = 0
        for (end, wa), (_, wb) in zip(ra, rb):
            if wa == wb:
                continue
            if end is None:
                return 0
            if end <= n:
                move += wb - wa
        return move


def _shift_ok(a, b, ctx, place=None):
    """Equal (after the durations' move below); or, between two recordings with $TMP lengths
    delta apart, apart by q * delta where q is the number of $TMP-rooted placeholders in one
    text either record holds (a byte count: `exact` keys), or at most the largest such number
    (an offset into such a text), and at most max_multiple. An offset (not an `exact` key) at a
    JSON place the rule's `texts` name also moves by the real-clock durations printed in the
    text it points into (ShiftCtx.dur_move): a row's `"ms":42` against `"ms":4` moves every
    offset past that row by minus one byte, and no offset before it; the rest of the difference
    must be 0 or the $TMP part, so an offset equal to the expected one where the durations
    before it changed width (a stale offset) is a difference. Between two recordings and in a
    replay alike; a byte count gets no such move."""
    delta = ctx.delta if isinstance(ctx, ShiftCtx) else ctx
    # an `exact` byte count moves by every width difference in its text when `texts` names the
    # text it counts (the watch cache's `len`, the length of its rows.jsonl): every row ends at
    # or before the text's own length
    move = ctx.dur_move(a.rule, place, a.n) if isinstance(ctx, ShiftCtx) else 0
    d = b.n - a.n - move
    if d == 0:
        if move:
            ctx.na._hit(a.rule)
        return True
    if not delta:
        return False
    q, r = divmod(d, delta)
    if r or not 0 < q <= a.rule.get("max_multiple", 64):
        return False
    if isinstance(ctx, ShiftCtx):
        counts = ctx.counts()
        if a.key in a.rule.get("exact", []):
            ok = q in counts
        else:
            ok = bool(counts) and q <= max(counts)
        if ok:
            ctx.na._hit(a.rule)
        return ok
    return True


def value_diff(a, b, path="$", delta=0, t0s=(None, None)):
    if isinstance(a, Clocked) or isinstance(b, Clocked):
        if isinstance(a, Clocked) and isinstance(b, Clocked) and a.v == b.v and clocks_ok(a.clocks, b.clocks, *t0s):
            return None
        return "{}: {!r} vs {!r} (real-clock times {} vs {})".format(
            path, a, b, getattr(a, "clocks", "-"), getattr(b, "clocks", "-"))
    if isinstance(a, PidSized) or isinstance(b, PidSized):
        if isinstance(a, PidSized) and isinstance(b, PidSized) and _pid_sized_ok(a, b):
            return None
        return "{}: {!r} vs {!r}".format(path, a, b)
    if isinstance(a, Shift) or isinstance(b, Shift):
        if isinstance(a, Shift) and isinstance(b, Shift) and _shift_ok(a, b, delta, path):
            return None
        return "{}: {!r} vs {!r}".format(path, a, b)
    if type(a) != type(b) and not (isinstance(a, (int, float)) and isinstance(b, (int, float)) and not isinstance(a, bool) and not isinstance(b, bool)):
        return "{}: {!r} vs {!r}".format(path, _short(a), _short(b))
    if isinstance(a, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                return "{}.{}: missing on one side".format(path, k)
            d = value_diff(a[k], b[k], "{}.{}".format(path, k), delta, t0s)
            if d:
                return d
        return None
    if isinstance(a, list):
        if len(a) != len(b):
            return "{}: {} items vs {}".format(path, len(a), len(b))
        for i, (x, y) in enumerate(zip(a, b)):
            d = value_diff(x, y, "{}[{}]".format(path, i), delta, t0s)
            if d:
                return d
        return None
    return None if a == b else "{}: {!r} vs {!r}".format(path, _short(a), _short(b))


def _short(v):
    return v[:80] + "..." if isinstance(v, str) and len(v) > 80 else v


def first_line_diff(a, b):
    la, lb = a.split(b"\n"), b.split(b"\n")
    for i, (x, y) in enumerate(zip(la, lb)):
        if x != y:
            j = 0
            while j < min(len(x), len(y)) and x[j] == y[j]:
                j += 1
            return "line {} col {}: {!r} vs {!r}".format(i + 1, j + 1, x[max(0, j - 20):j + 40], y[max(0, j - 20):j + 40])
    return "{} lines vs {}".format(len(la), len(lb))


def every_line_diff(a, b):
    """Every line that differs, `- <expected>` and `+ <actual>`, in order."""
    la, lb = ([x.decode("utf-8", "backslashreplace") for x in t.split(b"\n")] for t in (a, b))
    out = []
    for op, i, j, k, m in difflib.SequenceMatcher(None, la, lb, autojunk=False).get_opcodes():
        if op != "equal":
            out += ["- " + x for x in la[i:j]] + ["+ " + x for x in lb[k:m]]
    return out


def every_value_diff(a, b, path="$", delta=0, t0s=(None, None)):
    """Every place where two JSON values (after the rules) differ: value_diff for each leaf; a member or an item that
    one side alone has is `- <place>: <value>` or `+ <place>: <value>`; of two texts of several lines, each line."""
    def one(sign, p, v):
        return "{} {}: {}".format(sign, p, json.dumps(v, sort_keys=True, ensure_ascii=False, default=repr))
    if type(a) is dict and type(b) is dict:
        out = []
        for k in sorted(set(a) | set(b)):
            p = "{}.{}".format(path, k)
            out += [one("-", p, a[k])] if k not in b else [one("+", p, b[k])] if k not in a else \
                every_value_diff(a[k], b[k], p, delta, t0s)
        return out
    if type(a) is list and type(b) is list:
        if len(a) == len(b):
            return [d for i, (x, y) in enumerate(zip(a, b)) for d in every_value_diff(x, y, "{}[{}]".format(path, i), delta, t0s)]
        ta, tb = ([json.dumps(x, sort_keys=True, default=repr) for x in v] for v in (a, b))
        out = []
        for op, i, j, k, m in difflib.SequenceMatcher(None, ta, tb, autojunk=False).get_opcodes():
            if op == "replace" and j - i == m - k:
                out += every_value_diff(a[i:j], b[k:m], "{}[{}..]".format(path, i), delta, t0s)
            elif op != "equal":
                out += [one("-", "{}[]".format(path), x) for x in a[i:j]] + [one("+", "{}[]".format(path), x) for x in b[k:m]]
        return out
    if value_diff(a, b, path, delta, t0s) is None:
        return []
    if type(a) is str and type(b) is str and "\n" in a and "\n" in b:
        return ["{} {}: {}".format(d[0], path, d[2:])
                for d in every_line_diff(a.encode("utf-8", "surrogatepass"), b.encode("utf-8", "surrogatepass"))]
    return [one("-", path, a), one("+", path, b)]


def _delta(na, nb, paths=(None, None), state=None):
    return ShiftCtx(na, nb, paths, state)


def _offset_file(globs, path):
    """Whether the file at path key `path` matches one of the len-shift `texts` file patterns
    (`*` within one path part)."""
    try:
        p = json.loads(path) if path.startswith('"') else path
    except ValueError:
        return False
    return isinstance(p, str) and any(re.match(_glob(g), p) for g in globs)


def _sorted_lists(n, path):
    """The `sorted-by` specs that apply to a file at path."""
    if not path:
        return []
    p = json.loads(path) if path.startswith('"') else path
    if not isinstance(p, str):
        return []
    out = []
    for r in n.active("json"):
        if r["kind"] == "sorted-by":
            for spec in r.get("lists", []):
                if re.match(_pathglob(spec["path"]), p):
                    out.append(spec)
    return out


def _reorder(specs, ko, jv):
    """Put the lists the helper sorts by a drawn value in the order of their normalised values,
    in the keys-only structure (typed check) and the normalised one alike."""
    def key(x):
        return json.dumps(x, sort_keys=True, default=str)
    for spec in specs:
        if "at" in spec:
            a, b = ko, jv
            for part in spec["at"].split("."):
                if not (isinstance(a, dict) and isinstance(b, dict) and part in a and part in b):
                    a = b = None
                    break
                a, b = a[part], b[part]
            if isinstance(a, list) and isinstance(b, list) and len(a) == len(b):
                order = sorted(range(len(b)), key=lambda i: key(b[i]))
                a[:], b[:] = [a[i] for i in order], [b[i] for i in order]
        elif "member" in spec and isinstance(ko, list) and isinstance(jv, list) and len(ko) == len(jv):
            m = spec["member"]
            idx = [i for i, x in enumerate(jv) if isinstance(x, dict) and m in x]
            order = sorted(idx, key=lambda i: key(jv[i][m]))
            ka_, jb_ = [ko[i] for i in order], [jv[i] for i in order]
            for slot, i in enumerate(idx):
                ko[i], jv[i] = ka_[slot], jb_[slot]


def compare_bytes(name, a, b, na, nb, where=None, path=None, state=None, path_b=None, every=False):
    """Differences between two outputs: typed JSON first (keys normalised), then values after
    the rules, then the JSON bytes (json_form: key order, whitespace, number and escape forms,
    blank lines and the final newline); a text that is not JSON as bytes after the rules. every: each
    difference, not the first alone."""
    # the file each side's values sit in (digest-of: a given mark in a cache the call wrote
    # anew is checked like the side's own)
    na.cur_file, nb.cur_file = path, path_b or path
    try:
        return _compare_bytes(name, a, b, na, nb, where, path, state, path_b, every)
    finally:
        na.cur_file = nb.cur_file = None


def _compare_bytes(name, a, b, na, nb, where=None, path=None, state=None, path_b=None, every=False):
    where = where or name

    def lines(what, x, y):
        return ["{}{}: {}".format(name, what, d) for d in (every_line_diff(x, y) if every else [first_line_diff(x, y)])]
    if b"\0" in a or b"\0" in b:
        # binary (stored without placeholders): no text rule applies
        return [] if a == b else ["{}: binary, {} bytes vs {} (sha256 {} vs {})".format(
            name, len(a), len(b), hashlib.sha256(a).hexdigest()[:12], hashlib.sha256(b).hexdigest()[:12])]
    ka, va = parse_json(a)
    kb, vb = parse_json(b)
    if ka and ka == kb:
        oa, ob = na.keys_only(va), nb.keys_only(vb)
        ja, jb = na.json_value(va), nb.json_value(vb)
        specs = _sorted_lists(na, path)
        if specs:
            _reorder(specs, oa, ja)
            _reorder(specs, ob, jb)
        d = type_diff(oa, ob)
        shifts = _delta(na, nb, (path, path_b or path), state)
        if every:
            ds = every_value_diff(ja, jb, delta=shifts, t0s=_t0s(na, nb))
            # (a type alone can differ where the values read the same: 1 and "1" under a rule)
            if d and not ds:
                ds = ["type " + d]
            if ds:
                return ["{}: {}".format(name, x) for x in ds]
        if d:
            return ["{}: JSON type {}".format(name, d)]
        d = value_diff(ja, jb, delta=shifts, t0s=_t0s(na, nb))
        if d:
            return ["{}: JSON value {}".format(name, d)]
        if a == b:
            return []
        fa, fb = na.json_form(a, ka, "json", specs), nb.json_form(b, kb, "json", specs)
        if fa is None or fb is None:
            fa, fb = na.text(a, where), nb.text(b, where)
        return [] if fa == fb else lines(": JSON bytes", fa, fb) if every else \
            ["{}: JSON bytes {}".format(name, first_line_diff(fa, fb))]
    if ka != kb and ka and kb:
        return ["{}: JSON {} vs {}".format(name, ka, kb)]
    ta, tb = na.text(a, where), nb.text(b, where)
    if ta == tb:
        ca, cb = na.clocks(a, where), nb.clocks(b, where)
        if clocks_ok(ca, cb, *_t0s(na, nb)):
            return []
        return ["{}: real-clock times {} vs {}".format(name, ca[:4], cb[:4])]
    return lines("", ta, tb)


def _t0s(na, nb):
    """(t0 expected, t0 actual, tolerance, close_s, exact instants) for clocks_ok."""
    tol = getattr(na, "clock_tol", None) or (60, 180)
    return ((na.side.t0 if na.side else None, nb.side.t0 if nb.side else None) + tuple(tol)
            + (getattr(na, "exact_times", frozenset()),))


def _ignored_env(rules, clockless, mode):
    out = set()
    for r in rules:
        if r["kind"] == "env" and _applies(r, "env", clockless, mode):
            out |= set(r["vars"])
    return out


def _ignored_fields(rules):
    out = set()
    for r in rules:
        if r["kind"] == "field":
            out |= set(r["fields"])
    return out


def post_entries(rec):
    """{path key: entry} of the record's post-state (pre with the changes applied)."""
    out = {json.dumps(e["path"], sort_keys=True): e for e in rec.get("pre", [])}
    for k in rec.get("post", {}).get("removed", []):
        out.pop(json.dumps(k, sort_keys=True), None)
    for e in rec.get("post", {}).get("changed", []):
        out[json.dumps(e["path"], sort_keys=True)] = e
    return out


def blob(store, e):
    if e is None or not e.get("sha") or not store.has(e["sha"]):
        return None
    return store.get(e["sha"])


def _states(rec, pre):
    """The path manifests diff_records compares for rec: [(label, {path key: entry})]."""
    out = [("post", post_entries(rec))]
    if pre:
        out.insert(0, ("pre", {json.dumps(e["path"], sort_keys=True): e for e in rec.get("pre", [])}))
    return out


def _kind_of(path_key):
    """How a path's content is read: git index, git reflog or plain content."""
    p = json.loads(path_key) if path_key.startswith('"') else path_key
    p = p if isinstance(p, str) else ""
    if INDEX_PATH.search(p):
        return "git-index"
    if LOGS_PATH.search(p):
        return "content:git-log"
    if OBJ_PATH.search(p):
        return "git-object"
    return "content"


def _same_bytes_rule(rules, rec, path):
    """The same-bytes-mtime rule whose `records` (regexes, whole id) name rec and whose `paths`
    (path patterns: * within one part, ** any parts) name the file at path key path, or None."""
    try:
        p = json.loads(path) if path.startswith('"') else path
    except ValueError:
        return None
    if not isinstance(p, str):
        return None
    for r in rules:
        if r["kind"] == "same-bytes-mtime" and any(re.fullmatch(x, rec.get("id") or "") for x in r.get("records", [])) \
                and any(re.match(_pathglob(g), p) for g in r.get("paths", [])):
            return r
    return None


def _drain_unchanged(nx, kx, q, src_q, moved):
    """Why the file at normalised path q of one side (normaliser nx, kx {normalised path key:
    key}) is not the entry src_q of that side's own pre-state as it was (the same bytes, raw256,
    else the blob id; the same mode; the same inode and device; its mtime exactly: a rename
    keeps them, `moved`, as does an entry the call left alone), or None when it is. For a drain-subset entry that only one side
    put back or left, which is then not paired with the other side's."""
    post = {}
    for nk, k in kx.items():
        try:
            v = json.loads(nk.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            continue
        if isinstance(v, str):
            post[v] = k
    sd = nx.side
    if sd is None:
        return "no side"
    src = None
    for bk, b in sd.before.items():
        try:
            v = json.loads(nx.text(bk.encode(), "paths").decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            continue
        if v == src_q:
            src = b
            break
    e = sd.post_map.get(post.get(q)) if q in post else None
    if e is None or src is None or e.get("kind", "file") != "file" or src.get("kind", "file") != "file":
        return "no file"
    if isinstance(e.get("raw256"), str) or isinstance(src.get("raw256"), str):
        if e.get("raw256") != src.get("raw256"):
            return "other bytes"
    elif not e.get("sha") or e.get("sha") != src.get("sha"):
        return "other bytes"
    if e.get("mode") != src.get("mode"):
        return "mode {} vs {} before".format(e.get("mode"), src.get("mode"))
    if e.get("ino") != src.get("ino") or (e.get("dev") is not None and src.get("dev") is not None
                                          and e.get("dev") != src.get("dev")):
        # a rename keeps the file, and an entry the call left alone is the same file: another
        # inode is a copy or a rewrite (the restore info holds the replay's inodes)
        return "inode {} vs {} before ({})".format(e.get("ino"), src.get("ino"), "a rename keeps it" if moved else "left alone")
    field = "mtime" if "restored" in sd.rec else "mtime_rel"
    t, s = e.get(field), src.get(field)
    if not isinstance(t, (int, float)) or isinstance(t, bool) or t != s:
        return "mtime {} vs {} before ({})".format(t, s, "a rename keeps it" if moved else "left alone")
    return None


def _drain_aside(rules, na, nb, ra, ka, kb):
    """drain-subset: for each folder the rule's `folder` (a regex of the whole normalised path)
    matches that holds files in the expected record's pre-state, a call may take any of its
    entries (a batch in readdir order, which nothing specifies): the two sides must have taken
    as many, put back as many into `dest` (the regex's expansion of that folder) as new files of
    the same names, and given each entry both sides took the same fate (back or gone). An entry
    only one side put back must be its own pre-state entry of that name moved (the same bytes
    and mode, exactly its mtime), and an entry only one side left in the folder must be as it was
    (_drain_unchanged): those are not paired with the other side's, so nothing else compares
    them. Then the entries left in the folder and the ones put back are not paired by name: their
    keys leave ka and kb (each {normalised path key: key}, changed in place). Any other
    difference is returned, and nothing is set aside."""
    out = []
    for r in rules:
        if r["kind"] != "drain-subset" or not na.on(r, "paths"):
            continue
        frx = re.compile(r["folder"])

        def paths(m):
            o = {}
            for nk in m:
                try:
                    v = json.loads(nk.decode("utf-8"))
                except (ValueError, UnicodeDecodeError):
                    continue
                if isinstance(v, str):
                    o[v] = nk
            return o
        before = set()
        for e in ra.get("pre", []):
            if e.get("kind") == "file" and isinstance(e.get("path"), str):
                before.add(na.text(json.dumps(e["path"], sort_keys=True).encode(), "paths"))
        before = set(paths(before))
        groups = {}
        for q in before:
            d, _, name = q.rpartition("/")
            if frx.fullmatch(d):
                groups.setdefault(d, set()).add(name)
        pa, pb = paths(ka), paths(kb)
        for d, names in sorted(groups.items()):
            dest = frx.sub(r["dest"], d, count=1)

            def took(pm):
                left = {n for n in names if d + "/" + n in pm}
                back = {n for n in names - left if dest + "/" + n in pm and dest + "/" + n not in before}
                return names - left, back
            (ta, ba_), (tb, bb_) = took(pa), took(pb)
            bad = []
            if len(ta) != len(tb):
                bad.append("took {} vs {} of its {} entries".format(len(ta), len(tb), len(names)))
            if len(ba_) != len(bb_):
                bad.append("put back {} vs {}".format(len(ba_), len(bb_)))
            for n in sorted(ta & tb):
                if (n in ba_) != (n in bb_):
                    bad.append("{}: {} vs {}".format(n, *("put back" if x else "gone" for x in (n in ba_, n in bb_))))
            if not bad:
                for nm, nx, kx, t, b in (("expected", na, ka, ta, ba_), ("actual", nb, kb, tb, bb_)):
                    other_t, other_b = (tb, bb_) if nx is na else (ta, ba_)
                    for n in sorted(b - other_b):
                        why = _drain_unchanged(nx, kx, dest + "/" + n, d + "/" + n, True)
                        if why:
                            bad.append("{} put back on the {} side only, not its record moved: {}".format(n, nm, why))
                    for n in sorted((names - t) - (names - other_t)):
                        why = _drain_unchanged(nx, kx, d + "/" + n, d + "/" + n, False)
                        if why:
                            bad.append("{} left on the {} side only, not as it was: {}".format(n, nm, why))
            if bad:
                out += ["post {}: drained from that folder: {}".format(d, b) for b in bad]
                continue
            aside = [d + "/" + n for n in (names - ta) ^ (names - tb)] + [dest + "/" + n for n in ba_ ^ bb_]
            for q in aside:
                if q in pa:
                    ka.pop(pa[q], None)
                if q in pb:
                    kb.pop(pb[q], None)
            if aside:
                na._hit(r)
    return out


def _budget_cut_aside(rules, na, label, sa, sb, ka, kb, ba, bb, rid=""):
    """budget-cut: the markers of the patterns a process's real-clock budget left unrun (userre.pm
    $BUDGET_S: the patterns after the cut take their safe side unrun, each writes one empty
    once/regex_timeout.<key>.<position>.budget marker and one regex_timeout row per session).
    Where the budget ran out is the clock's: two runs may cut at another position. For each
    (session, key) whose markers differ, each side's positions must run without a gap from its
    cut to the same last position, every marker only one side holds must be an empty file, that
    side's log must hold exactly one rule `row` with that key and position for each, and the
    other side's log none. A cut at or below the rule's `floor` (the first pattern's position)
    on one side only is a difference: that pattern runs while more than 10 ms of the budget is
    left (userre.pm run), so a side that cut there finished no pattern: its budget was spent
    before this key, or that one pattern outran all of it, which no recording of the rule's
    records shows (under such load the record is a timing failure, rerun alone). The rule applies to the
    records its `records` (regexes of the whole record id rid) name. Then those markers leave ka
    and kb (changed in place) and the rows are returned for the log's comparison: ({log key:
    (rows of a, rows of b, row)}). Anything else is a difference, and nothing is set aside."""
    out, drops = [], {}
    for r in rules:
        if r["kind"] != "budget-cut" or not na.on(r, "paths"):
            continue
        if "records" in r and not any(re.fullmatch(x, rid or "") for x in r["records"]):
            continue
        mrx = re.compile(r["markers"])

        def paths(m):
            o = {}
            for nk in m:
                try:
                    v = json.loads(nk.decode("utf-8"))
                except (ValueError, UnicodeDecodeError):
                    continue
                if isinstance(v, str):
                    o[v] = nk
            return o
        pa, pb = paths(ka), paths(kb)

        def groups(pm):
            g = {}
            for q, nk in pm.items():
                m = mrx.fullmatch(q)
                if m:
                    g.setdefault((m.group(1), m.group(2)), {})[int(m.group(3))] = (q, nk)
            return g
        ga, gb = groups(pa), groups(pb)
        for (sess, key) in sorted(set(ga) | set(gb)):
            ia, ib = ga.get((sess, key), {}), gb.get((sess, key), {})
            if set(ia) == set(ib):
                continue
            where = "{} {}/once {}".format(label, sess, key)
            bad = []
            if not ia or not ib:
                bad.append("cut on one side only")
            else:
                for nm, ix in (("expected", ia), ("actual", ib)):
                    if set(ix) != set(range(min(ix), max(ix) + 1)):
                        bad.append("the {} side's positions {} have a gap".format(nm, sorted(ix)))
                if max(ia) != max(ib):
                    bad.append("last position {} vs {}".format(max(ia), max(ib)))
                fl = r.get("floor")
                if isinstance(fl, int) and (min(ia) <= fl) != (min(ib) <= fl):
                    bad.append("a cut at position {} or before on one side only: the first pattern runs while the "
                               "budget has more than 10 ms left".format(fl))
            only_a, only_b = sorted(set(ia) - set(ib)), sorted(set(ib) - set(ia))
            log = mrx.sub(r["log"], ia[next(iter(ia))][0] if ia else ib[next(iter(ib))][0], count=1)
            lnk_a, lnk_b = pa.get(log), pb.get(log)
            rows = {}
            for nm, side, km, bs, ix, mine, theirs, lnk in (("expected", sa, ka, ba, ia, only_a, only_b, lnk_a),
                                                           ("actual", sb, kb, bb, ib, only_b, only_a, lnk_b)):
                for i in mine:
                    e = side.entry(km[ix[i][1]]) if bad == [] else None
                    if bad == [] and (e is None or e.get("kind") != "file" or e.get("size") != 0):
                        bad.append("the {} side's marker {} is no empty file".format(nm, i))
                if bad:
                    continue
                data = side.entry(km[lnk]) if lnk is not None else None
                data = blob(bs, data) if data is not None and data.get("kind") == "file" else None
                if data is None:
                    bad.append("no {} log {}".format(nm, log))
                    continue
                cnt = _cut_rows(data, r["row"], key)
                for i in mine:
                    if cnt.get(i, 0) != 1:
                        bad.append("the {} log holds {} rows of position {}".format(nm, cnt.get(i, 0), i))
                for i in theirs:
                    if cnt.get(i, 0):
                        bad.append("the {} log holds a row of position {}, which it ran".format(nm, i))
                rows[nm] = {(key, i) for i in mine}
            if bad:
                out += ["{}: budget cut at {} vs {}: {}".format(where, min(ia) if ia else None, min(ib) if ib else None, x)
                        for x in bad]
                continue
            for i in only_a:
                ka.pop(ia[i][1], None)
            for i in only_b:
                kb.pop(ib[i][1], None)
            lk = lnk_a or lnk_b
            da, db, _ = drops.get(lk, (set(), set(), None))
            drops[lk] = (da | rows["expected"], db | rows["actual"], r["row"])
            na._hit(r)
    return out, drops


def _slow_note_aside(rules, na, ra, rb, ba, bb, pa, pb, ka, kb):
    """slow-note: the note of a pattern that a busy machine stopped once and that matched on the second try
    (userre.pm _record), which one side of a replay has and the other not. It leaves ka or kb when it is a file
    of one line `<text length> <cpu ms>`, the CPU time under cpu_share of limit_ms (a slow pattern uses more)
    and the length no more than the hook's input has. {path key: what it holds} of the notes that stay."""
    said = {}
    for r in rules:
        if r["kind"] != "slow-note" or not na.on(r, "paths"):
            continue
        if not any(re.fullmatch(x, ra.get("id") or "") for x in r["records"]):
            continue
        rx, given = re.compile(r["markers"]), blob(ba, ra.get("stdin")) or b""
        for mine, theirs, states, bs in ((ka, kb, pa, ba), (kb, ka, pb, bb)):
            for nk in sorted(set(mine) - set(theirs)):
                p = json.loads(nk.decode("utf-8", "replace")) if nk.startswith(b'"') else None
                e = states[mine[nk]]
                if not isinstance(p, str) or not rx.fullmatch(p) or e.get("kind") != "file":
                    continue
                text = blob(bs, e) or b""
                m = re.fullmatch(rb"([1-9][0-9]{0,11}) ([1-9][0-9]{0,8})\n", text)
                if m and int(m.group(1)) <= len(given) and int(m.group(2)) < r["limit_ms"] * r["cpu_share"]:
                    mine.pop(nk)
                    na._hit(r)
                else:
                    said[nk] = " ({!r}, and the hook's input has {} bytes)".format(text[:80], len(given))
    return said


def _silent_at_cap(rules, na, nb, ra, path_key, a, b):
    """(a, b), the two texts of the call's step trace, without the one budget-left line (an item with
    `silent_at_cap`) that the helper writes only for a value under the cap, when one side alone has it and the
    value is one the call's budget allows (budget_token). Any other text, and any other line, stays."""
    trace = (ra.get("env") or {}).get("STORE_TEST_TRACE")
    if trace is None or json.loads(path_key) != trace:
        return a, b
    for r in rules:
        if r["kind"] != "budget-left" or not na.on(r, "content"):
            continue
        for it in r.get("items", []):
            if not it.get("silent_at_cap"):
                continue
            rx = re.compile(it["pattern"].encode() + rb"\n?")
            ma, mb = list(rx.finditer(a)), list(rx.finditer(b))
            if len(ma) + len(mb) != 1:
                continue
            n, m = (na, ma[0]) if ma else (nb, mb[0])
            v = int(m.group(1))
            if v >= it["cap"] or n.budget_token(r, it, v) is None:
                continue
            if ma:
                a = a[:m.start()] + a[m.end():]
            else:
                b = b[:m.start()] + b[m.end():]
            na._hit(r)
    return a, b


def _cut_rows(data, row, key):
    """{position: how many rows of the log bytes data are the rule's `row` (its members, equal)
    with key `key` and that `index`}."""
    cnt = {}
    for line in data.split(b"\n"):
        try:
            o = json.loads(line.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            continue
        if isinstance(o, dict) and all(o.get(k) == v for k, v in row.items()) and o.get("key") == key \
                and isinstance(o.get("index"), int) and not isinstance(o.get("index"), bool):
            cnt[o["index"]] = cnt.get(o["index"], 0) + 1
    return cnt


def _drop_cut_rows(data, row, drop):
    """The log bytes data without its rows that are the rule's `row` with a (key, index) in drop."""
    keep = []
    for line in data.split(b"\n"):
        try:
            o = json.loads(line.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            o = None
        if isinstance(o, dict) and all(o.get(k) == v for k, v in row.items()) and (o.get("key"), o.get("index")) in drop:
            continue
        keep.append(line)
    return b"\n".join(keep)


def _zip_rule(rules, path):
    """The zip-members rule whose `paths` (path patterns) name the file at path key path, or None."""
    try:
        p = json.loads(path) if path.startswith('"') else path
    except ValueError:
        return None
    if not isinstance(p, str):
        return None
    return next((r for r in rules if r["kind"] == "zip-members" and any(re.match(_pathglob(g), p) for g in r.get("paths", []))),
                None)


ZIP_INFO = ("filename", "date_time", "compress_type", "external_attr", "create_system", "create_version", "extract_version",
            "internal_attr", "volume", "flag_bits", "extra", "comment")


def _zip_raw(data, info):
    """The stored (compressed) bytes of one zip member: after its local header (30 bytes, then
    the name and the extra field the local header gives), compress_size bytes; None when the
    local header does not parse."""
    import struct
    o = info.header_offset
    if o + 30 > len(data) or data[o:o + 4] != b"PK\x03\x04":
        return None
    n, x = struct.unpack("<HH", data[o + 26:o + 30])
    start = o + 30 + n + x
    return data[start:start + info.compress_size]


def zip_diff(rule, a, b, na, nb):
    """zip-members: the differences between two zip archives a and b (bytes) member by member,
    or None when either is no zip (then they are compared byte for byte). The members' names,
    order and header fields (ZIP_INFO) and the archive comment must be equal, and every member's
    bytes; only for a member `members` names, its top-level JSON members of those names
    (`duration_keys`: a real-clock duration in ms, written once in the member's text) may differ,
    each a whole number of at least 0 on both sides (in a replay at most the duration bound, as
    the durations rule's), and the rest of the member's bytes must be equal. Every other member's
    stored bytes (its compressed stream) must be equal as well: watch/bundle.pm writes them
    deterministically (STORE, or IO::Compress::RawDeflate at level 9), as the byte-for-byte
    comparison before this rule held them; a member `members` names is compared by its
    decompressed text alone, since its stream changes with the duration."""
    import io, zipfile
    try:
        za, zb = zipfile.ZipFile(io.BytesIO(a)), zipfile.ZipFile(io.BytesIO(b))
        ia, ib = za.infolist(), zb.infolist()
        ma, mb = [za.read(i) for i in ia], [zb.read(i) for i in ib]
    except Exception:
        return None
    out = []
    names = ([i.filename for i in ia], [i.filename for i in ib])
    if names[0] != names[1]:
        return ["zip members {} vs {}".format(*names)]
    if za.comment != zb.comment:
        out.append("zip comment {!r} vs {!r}".format(za.comment, zb.comment))
    bound = nb.dur_bound if nb.dur_bound is not None else na.dur_bound
    for x, y, bx, by in zip(ia, ib, ma, mb):
        for f in ZIP_INFO:
            if getattr(x, f) != getattr(y, f):
                out.append("zip member {}: {} {!r} vs {!r}".format(x.filename, f, getattr(x, f), getattr(y, f)))
        named = x.filename in (rule.get("members") or {})
        if not named:
            rx_, ry_ = _zip_raw(a, x), _zip_raw(b, y)
            if rx_ is None or ry_ is None or rx_ != ry_:
                out.append("zip member {}: stored bytes {} vs {} (sha256 {} vs {})".format(
                    x.filename, *(len(r) if r is not None else None for r in (rx_, ry_)),
                    *(hashlib.sha256(r).hexdigest()[:12] if r is not None else None for r in (rx_, ry_))))
                continue
        if bx == by:
            continue
        keys = (rule.get("members") or {}).get(x.filename, {}).get("duration_keys", [])
        ok = bool(keys)
        for k in keys:
            rx = re.compile(rb'"' + re.escape(k.encode("ascii")) + rb'":([0-9]+)(?=[,}])')
            fx, fy = rx.findall(bx), rx.findall(by)
            ka_, kb_ = parse_json(bx), parse_json(by)
            top = [v.get(k) if k_ and isinstance(v, dict) else None for k_, v in (ka_, kb_)]
            if len(fx) != 1 or len(fy) != 1 or [str(t).encode() if _int(t) else None for t in top] != [fx[0], fy[0]] \
                    or (bound is not None and any(int(t) > bound for t in (fx[0], fy[0]))):
                ok = False
                break
            bx, by = rx.sub(b'"' + k.encode("ascii") + b'":0', bx), rx.sub(b'"' + k.encode("ascii") + b'":0', by)
        if ok and bx == by:
            na._hit(rule)
            continue
        out.append("zip member {}: {} bytes vs {} (sha256 {} vs {})".format(
            x.filename, len(bx), len(by), hashlib.sha256(bx).hexdigest()[:12], hashlib.sha256(by).hexdigest()[:12]))
    return out


def _rule_on(rules, kind, n):
    return any(r["kind"] == kind and n.on(r, "content") for r in rules)


INDEX_STAT_EXT = (b"UNTR", b"FSMN", b"EOIE")
MTIME_CLASS = {"written": "written during the call", "kept": "kept from before the call", "other": "set from elsewhere",
               "copied": "copied from a file before the call", "moved": "moved from another path of the call's pre-state"}


def git_index(data):
    """A git index (DIRC v2-4) as text without its stat cache: one line per entry with mode,
    object id, flags (assume-valid, extended, stage), the v3 extended flags (skip-worktree,
    intent-to-add) and path; extensions by signature, each in full except the ones that hold
    stat data or are derived from the layout (UNTR: the untracked cache's stat data, FSMN: the
    fsmonitor token, EOIE: offsets and a hash of extension sizes) and the shared index id that
    starts a `link` extension (its bitmaps are kept); None when it does not parse."""
    import struct
    try:
        sig, ver, n = struct.unpack(">4sII", data[:12])
        if sig != b"DIRC" or ver not in (2, 3, 4):
            return None
        off, out, prev = 12, [b"DIRC v%d %d" % (ver, n)], b""
        for _ in range(n):
            f = struct.unpack(">IIIIIIIIII20sH", data[off:off + 62])
            flags = f[11]
            ext = 2 if (ver >= 3 and flags & 0x4000) else 0
            xflags = struct.unpack(">H", data[off + 62:off + 64])[0] if ext else 0
            p0 = off + 62 + ext
            if ver == 4:
                # prefix-compressed path: a varint (bytes to drop from the previous path), then NUL-ended
                q, k, shift = p0, 0, 0
                while True:
                    c = data[q]
                    q += 1
                    k = (k << 7) | (c & 0x7f) if shift else (c & 0x7f)
                    if not c & 0x80:
                        break
                    k += 1
                    shift = 1
                end = data.index(b"\0", q)
                path = prev[:len(prev) - k] + data[q:end]
                off = end + 1
            else:
                end = data.index(b"\0", p0)
                path = data[p0:end]
                off += (62 + ext + len(path) + 8) // 8 * 8
            prev = path
            out.append(b"%o %s %x %x %s" % (f[6], f[10].hex().encode(), flags & ~0x0fff, xflags, path))
        while off < len(data) - 20:
            sig, ln = struct.unpack(">4sI", data[off:off + 8])
            body = data[off + 8:off + 8 + ln]
            if sig in INDEX_STAT_EXT:
                out.append(sig + b" (stat data)")
            elif sig == b"link":
                out.append(sig + b" (shared index) " + body[20:].hex().encode())
            else:
                out.append(sig + b" " + body.hex().encode())
            off += 8 + ln
        return b"\n".join(out) + b"\n"
    except (struct.error, ValueError, IndexError):
        return None


def prime(n, side, pre=True, times=None):
    """Collect the values each `define` rule establishes, then number the rename values of one
    record before anything is compared, in an order that does not depend on the order its
    manifest lists paths in (a record lists them as recorded, a replay as its tree walk found
    them): its arguments, working folder, stdin, stdout and stderr first; then every path with
    its link target and content: first the paths with no volatile part in their name, in path
    order (a rows.jsonl that lists nonces in the order they were made fixes their numbers); then
    the paths under each volatile root (the shortest leading part of a path that holds a volatile
    value: a stage folder .staging/<sid8>-<nonce>, a file dispatch/<nonce>.json), root by root,
    in the order of what each root holds with every volatile part taken out (the paths below it
    and their contents), files before folders. Two roots that differ only in a nonce so get the
    same numbers on both sides whenever their contents or an earlier output tell them apart.
    Roots that stay alike in every way and that nothing earlier names are numbered in their
    name order. That is harmless unless a later file whose own name has a volatile part lists
    their values in a fixed order: then a false difference can still show (not seen in the
    golden records; review of e4a68d1). times (a dict), when given, gets the seconds of the
    definitions (`define`) and of the numbering (`prime`) added."""
    rec, store = side.rec, side.store
    c0 = time.monotonic()
    used, n.used = n.used, {}
    try:
        texts = []
        import callrec
        args = [callrec.bs_decode(a) for a in (rec.get("call") or []) if isinstance(a, str) or (isinstance(a, dict) and set(a) == {"hex"})]
        if args:
            texts.append(("paths", b" ".join(args)))
        if isinstance(rec.get("cwd"), str):
            texts.append(("paths", rec["cwd"].encode("utf-8", "surrogatepass")))
        for f in ("stdin", "stdout", "stderr"):
            b = blob(store, rec.get(f))
            if b:
                texts.append((f, b))
        states = side.states
        keys = []
        for _, m in states:
            for k in m:
                if k not in keys:
                    keys.append(k)

        def parts(k):
            out = []
            for _, m in states:
                e = m.get(k)
                if e is None:
                    out.append(None)
                    continue
                t = json.dumps(e.get("target")).encode() if e.get("kind") == "link" else None
                kind = _kind_of(k)
                c = None
                if e.get("kind") == "file" and not e.get("withheld") and kind in ("content", "content:git-log"):
                    c = blob(store, e)
                out.append((e.get("kind"), e.get("mode"), t, c, kind))
            return out
        # 1. definitions, over everything the side holds
        for _, b in texts:
            feed_define(n, b)
        for k in keys:
            n.define_text(k.encode())
            for p in parts(k):
                if p is None:
                    continue
                if p[2] is not None:
                    n.define_text(p[2])
                if p[3] is not None:
                    feed_define(n, p[3])
        c1 = time.monotonic()
        if times is not None:
            times["define"] = times.get("define", 0.0) + (c1 - c0)
            c0 = c1
        # 2. numbering
        for f, b in texts:
            feed(n, b, f)

        def is_dir(k):
            return all(e is None or e.get("kind") == "dir" for e in (m.get(k) for _, m in states))

        def content_skel(k):
            out = []
            for p in parts(k):
                out.append(b"" if p is None else b"\0".join([
                    (p[0] or "").encode(), (p[1] or "").encode(),
                    n.skeleton(p[2], "paths") if p[2] is not None else b"",
                    skel_bytes(n, p[3], p[4]) if p[3] is not None else b""]))
            return out

        # A path's volatile root: the shortest leading part of it that holds a volatile value
        # (a stage folder .staging/<sid8>-<nonce>, a dispatch/<nonce>.json file); paths without
        # one come first, in their own order (the same on both sides).
        def vroot(k):
            p = json.loads(k) if k.startswith('"') else None
            if not isinstance(p, str):
                return None, k
            segs = p.split("/")
            for i in range(1, len(segs) + 1):
                pre = "/".join(segs[:i]).encode("utf-8", "surrogatepass")
                if n.skeleton(pre, "paths") != pre:
                    return "/".join(segs[:i]), "/".join(segs[i:])
            return None, p
        roots, plain = {}, []
        for k in keys:
            r, rest = vroot(k)
            if r is None:
                plain.append(k)
            else:
                roots.setdefault(r, []).append((rest, k))

        def member(rk):
            rest, k = rk
            # files before folders: alike folders are told apart by the files in them
            return (b"1" if is_dir(k) else b"0", n.skeleton(rest.encode("utf-8", "surrogatepass"), "paths"), content_skel(k), k)
        # each root's group in the order of what it holds with every volatile part taken out
        # (its members' paths below the root and their contents): two stage folders that differ
        # only in their nonce are told apart by their files, whatever their names
        def clock_key(k):
            # the real-clock and test-clock times its contents hold, as they are: two alike roots
            # (two stage folders that differ only in a checked_at time) keep their order by them,
            # the same order on both sides (test-clock times are the same in both runs, real
            # ones keep their order)
            out = []
            for p in parts(k):
                if p is not None and p[3] is not None and b"\0" not in p[3]:
                    out += n.clock_key(p[3])
            return out
        groups = []
        for r, members in roots.items():
            ms = sorted(members, key=member)
            sig = [member(x)[:3] for x in ms]
            groups.append((n.skeleton(r.encode("utf-8", "surrogatepass"), "paths"), sig, [clock_key(k) for _, k in ms], r,
                           [k for _, k in ms]))
        # a file whose lists the helper sorts by a drawn value (sorted-by) comes last: the order
        # of its entries says nothing about which value is which
        late = [k for k in plain if _sorted_lists(n, k)]

        def number(k):
            n.text(k.encode(), "paths")
            for p in parts(k):
                if p is None:
                    continue
                if p[2] is not None:
                    n.text(p[2], "paths")
                if p[3] is not None:
                    feed(n, p[3], p[4])
        for k in sorted(k for k in plain if k not in late):
            number(k)

        def known(r):
            # the root's name with the values the paths above (and the arguments and outputs)
            # numbered: two roots alike in what they hold (two approval files that differ only in
            # their nonce and a drawn digest) keep the order those numbers give, the same on both
            # sides, before their name order, which is not (AT-AP-25#331/24)
            s = n.known_skeleton(r.encode("utf-8", "surrogatepass"), "paths")
            return re.sub(rb"#([0-9]+)", lambda m: b"#%09d" % int(m.group(1)), s)
        for g in sorted(groups, key=lambda g: (g[0], g[1], g[2], known(g[3]), g[3])):
            for k in g[4]:
                number(k)
        for k in sorted(late):
            number(k)
    finally:
        n.used = used
        if times is not None:
            times["prime"] = times.get("prime", 0.0) + (time.monotonic() - c0)


def feed_define(n, b):
    if b"\0" in b:
        return      # binary: compared byte for byte (compare_bytes)
    k, v = parse_json(b)
    if k:
        n.define_json(v)
    else:
        n.define_text(b)


def feed(n, b, where):
    if b"\0" in b:
        return
    k, v = parse_json(b)
    if k:
        n.json_value(v, "json")
    else:
        n.text(b, where)


def skel_bytes(n, b, where):
    if b"\0" in b:
        return hashlib.sha256(b).hexdigest().encode()
    k, v = parse_json(b)
    if k:
        return json.dumps(n.json_value(v, "json", skel=True), sort_keys=True, default=str).encode()
    return n.skeleton(b, where)


def pinned_inputs(rules, rec, store):
    """{rule id: values} a replay keeps literal: what the `define` rules with pin "inputs" find in
    the call's inputs (stdin, arguments, environment, pre-state paths, link targets and
    contents), under "<pids>" every number a `pid` member holds there (the call was given
    those processes), under "<hex8>" every 8-digit hex word there (sha8-of) and under "<times>"
    every time written there in a wall-clock form, as written."""
    sub = Rules(r for r in rules if r["kind"] == "rename" and r.get("pin") == "inputs" and "define" in r)
    # the full rule set's shapes hold the subset's: what is inert under them is inert here
    sub.shape, sub.shapes = getattr(rules, "shape", None), getattr(rules, "shapes", None)
    probe = Normaliser(sub, True, {}, "replay")
    pids = set()
    pid_keys = [k for r in rules if r["kind"] == "pid" for k in r.get("keys", [])]

    def grab_pids(v):
        if isinstance(v, dict):
            for k, y in v.items():
                if isinstance(y, int) and not isinstance(y, bool) and _key_match(pid_keys, k):
                    pids.add(y)
                grab_pids(y)
        elif isinstance(v, list):
            for y in v:
                grab_pids(y)
    texts = input_texts(rec, store)
    hex8, times = set(), set()
    for b in texts:
        k, v = parse_json(b)
        if k:
            probe.define_json(v)
            grab_pids(v)
        elif _inert(b, rules, "input"):
            # no define text, pid, sha8 or time in it (a big filler file: HT-RE-01's 11 MiB big.bin)
            continue
        else:
            probe.define_text(b)
        for m in PID_LSTART.finditer(b):    # STORE_TEST_CLAUDE_PID=<pid>:<lstart>
            pids.add(int(m.group(1)))
        hex8 |= set(HEX8.findall(b))
        for rx in (ISO, HUMAN, RFC2822, FILESTAMP, LSTART, EPOCH):
            times |= {m.group(0) for m in rx.finditer(b)}
    out = {rid: set(v) for rid, v in probe.defined.items()}
    out["<pids>"] = pids
    # sha8-of: a sha8 the call was given keeps its literal; wall-clock: so does a time
    out["<hex8>"] = hex8
    # digest-of: a digest the call was given (a kept cache's mark) keeps its literal
    out["<hex64>"] = {x for b in texts for x in HEX64_WORD.findall(b)}
    out["<times>"] = times
    return out


class _StateView:
    """entry(raw path key) of one side's state map (for _budget_cut_aside)."""

    def __init__(self, m):
        self.m = m

    def entry(self, k):
        return self.m.get(k)


def _modes_differ(a, b, windows):
    """Two recorded modes (`0644`) differ; on Windows only in the read-only bit."""
    if not windows:
        return a != b
    import replay_os
    ra, rb = replay_os.read_only(a), replay_os.read_only(b)
    return a != b if ra is None or rb is None else ra != rb


def diff_records(ra, ba, rb, bb, rules, used=None, pre=True, mode="replay", stock_refresh=None, windows=False, times=None, native=False,
                 every=False):
    """Differences between two records of the same call (expected a, actual b). mode "compare":
    two recordings (tools/golden-record --compare); "replay": a recording and a replay of it.
    stock_refresh (a replay of another helper than the reference): a callable that, given the
    path key of an index in the actual post-state, says whether the reference helper (stock
    Perl), replaying the same record, replaced that index too (True), kept it (False), or that
    this cannot be known (None, with the reason as stock_refresh.why); the git-index rule's
    refresh exemption holds only for True. None: the actual side is the reference's own replay.
    windows: the actual side ran on Windows, so of a mode only the read-only bit is compared.
    native: the actual side is a native helper's: an index that it kept and the recorded refresh call
    replaced is PF-1, no difference.
    every: each difference in a text or a JSON value, not its first alone (what a --known entry has to name).
    times (a dict), when given, gets the seconds spent added: `define` (the values the inputs
    pin and each side's definitions), `prime` (each side's numbering) and `compare` (the rest)."""
    c0 = time.monotonic()
    phases = {} if times is not None else None
    try:
        return _diff_records(ra, ba, rb, bb, rules, used, pre, mode, stock_refresh, windows, phases, native, every)
    finally:
        if times is not None:
            for k, v in phases.items():
                times[k] = times.get(k, 0.0) + v
            times["compare"] = times.get("compare", 0.0) + (time.monotonic() - c0) - sum(phases.values())


def _diff_records(ra, ba, rb, bb, rules, used, pre, mode, stock_refresh, windows, times, native=False, every=False):
    clockless = ra.get("clock", {}).get("now") is None
    c0 = time.monotonic()
    pinned = pinned_inputs(rules, ra, ba) if mode != "compare" else {}
    if times is not None:
        times["define"] = times.get("define", 0.0) + (time.monotonic() - c0)
    if mode != "compare" and ra.get("id") and not rb.get("id"):
        # a replay's actual result is the same call: the record-scoped rules read its id
        rb = dict(rb, id=ra["id"])
    sa, sb = Side(ra, ba, pre), Side(rb, bb, pre)
    na = Normaliser(rules, clockless, used, mode, sa, pinned)
    nb = Normaliser(rules, clockless, used, mode, sb, pinned)
    na.windows = nb.windows = na.windows + nb.windows
    na.clock_tol = nb.clock_tol = clock_tol(rules, sa, sb)
    na.exact_times = nb.exact_times = restored_instants(ra, mode)
    if pinned and sa.t0 is not None:
        # the recorded call's own run (see Normaliser._wall): a given time there may be a fresh
        # reading; t0 is the call's start floored to whole seconds
        pinned["<run>"] = (sa.t0, sa.t1 + 1)
    if mode != "compare":
        # a duration the call measured is at most its run time: the longer of the two, so a
        # value both sides hold (a row from before the call) is set aside on both or neither
        slack = next((r.get("slack_ms", 100) for r in rules if r["kind"] == "duration"), 100)
        na.dur_bound = nb.dur_bound = max(sa.elapsed, sb.elapsed) * 1000 + slack
    prime(na, sa, pre, times)
    prime(nb, sb, pre, times)
    ignored = _ignored_fields(rules)
    out = []
    if "exit" not in ignored and ra.get("exit") != rb.get("exit"):
        out.append("exit {} vs {}".format(ra.get("exit"), rb.get("exit")))
    for f in ("call", "cwd", "hook"):
        # arguments and the working folder can name a path with a nonce (a stage folder)
        if f not in ignored and _norm_args(na, ra.get(f)) != _norm_args(nb, rb.get(f)):
            out.append("{}: {!r} vs {!r}".format(f, ra.get(f), rb.get(f)))
    skip_env = _ignored_env(rules, clockless, mode)
    ea = {k: v for k, v in ra.get("env", {}).items() if k not in skip_env}
    eb = {k: v for k, v in rb.get("env", {}).items() if k not in skip_env}
    if "env" not in ignored and ea != eb:
        ks = sorted(k for k in set(ea) | set(eb) if ea.get(k) != eb.get(k))
        out.append("env differs in {}".format(", ".join(ks[:8])))
    if mode == "compare":
        # the derived placeholders ($SCOPE<n>, $MARK<n>) stand for a value each side derives from
        # its own inputs: the same name must come from the same derivation on both (a replay's
        # actual side copies the record's vars)
        import callrec
        va, vb = ra.get("vars") or {}, rb.get("vars") or {}
        for n in sorted(x for x in set(va) | set(vb) if callrec.DERIVED_NAME.match(x)):
            xa, xb = json.dumps(va.get(n), sort_keys=True), json.dumps(vb.get(n), sort_keys=True)
            if xa != xb:
                out.append("vars ${}: {} vs {}".format(n, xa, xb))
    for f in ("stdin", "stdout", "stderr"):
        if f in ignored:
            continue
        a, b = blob(ba, ra.get(f)), blob(bb, rb.get(f))
        if a is None and b is None:
            continue
        out += compare_bytes(f, a or b"", b or b"", na, nb, every=every)
    if "helper" not in ignored and (ra.get("helper") or {}).get("selected") != (rb.get("helper") or {}).get("selected"):
        out.append("helper {} vs {}".format(ra.get("helper"), rb.get("helper")))
    git_hist = _rule_on(rules, "git-history", na)
    git_idx = _rule_on(rules, "git-index", na)
    idx_rule = next((r for r in rules if r["kind"] == "git-index"), None) if git_idx else None
    # the calls whose git status runs without GIT_OPTIONAL_LOCKS=0 (skills::util::run) and so
    # refreshes a stale stat cache in a new index: the git-index rule's refresh_calls
    may_refresh = is_refresh_call((idx_rule or {}).get("refresh_calls") or [], ra.get("call"))
    pid_files = [r for r in rules if r["kind"] == "pid-file" and na.on(r, "content")]
    shift_files = [t["file"] for r in rules if r["kind"] == "len-shift" and na.on(r, "json") for t in r.get("texts", [])]
    link_mode = _rule_on(rules, "link-mode", na)
    stock_note = {}
    # the expected record kept each mtime's fraction: kept is told from written exactly (a
    # recording made before that, whole seconds, cannot tell them apart in the call's second)
    mtime_exact = bool((ra.get("flags") or {}).get("mtime_exact"))
    for label, pa, pb in [(la, ma, mb) for (la, ma), (_, mb) in zip(sa.states, sb.states)]:
        # paths themselves can hold volatile parts (a nonce in a file name): normalise them first
        ka, kb = {}, {}
        for n_, src, dst, side_ in ((na, pa, ka, "expected"), (nb, pb, kb, "actual")):
            for k in src:
                if git_hist and _fanout(k):
                    continue
                nk = n_.text(k.encode(), "paths")
                if nk in dst:
                    # two paths alike once normalised: compared apart would pair the wrong files
                    out.append("{} {}: {} and {} are alike after the rules ({})".format(label, nk.decode(), dst[nk], k, side_))
                    continue
                dst[nk] = k
        if label == "post":
            out += _drain_aside(rules, na, nb, ra, ka, kb)
        cut_out, cut_rows = _budget_cut_aside(rules, na, label, _StateView(pa), _StateView(pb), ka, kb, ba, bb,
                                              ra.get("id") or "")
        out += cut_out
        slow = _slow_note_aside(rules, na, ra, rb, ba, bb, pa, pb, ka, kb) if mode != "compare" else {}
        for nk in sorted(set(ka) | set(kb)):
            if nk not in ka or nk not in kb:
                out.append("{} {}: {}{}".format(label, nk.decode(), "missing" if nk not in kb else "unexpected", slow.get(nk, "")))
                continue
            x, y = pa[ka[nk]], pb[kb[nk]]
            where = "{} {}".format(label, nk.decode())
            if not clocks_ok(na.clocks(ka[nk].encode(), "paths"), nb.clocks(kb[nk].encode(), "paths"), *_t0s(na, nb)):
                out.append("{}: real-clock times in the name differ ({} vs {})".format(where, ka[nk], kb[nk]))
            kind = _kind_of(ka[nk])
            index = git_idx and kind == "git-index"
            refreshed = False
            if index and label == "post" and may_refresh:
                # a refresh call that replaced the index where the other side kept it: whether
                # git found the stat cache stale. A replay's restored files are always new, so
                # its cache is always stale (kept -> replaced only); between two recordings it
                # is racy-git timing (either way)
                ka_, kb_ = sa.kept(ka[nk]), sb.kept(kb[nk])
                refreshed = (ka_ is not None and kb_ is not None and ka_ != kb_
                             and (mode == "compare" or (ka_ and not kb_)))
                # PF-1 (cli.json port_fixes): a native helper's git never takes the index lock, so an
                # index that Perl's `git status` found stale and rewrote when recorded is left as it was;
                # whether it was stale is the recording's timing, so no list can name these records
                if not refreshed and native and mode != "compare" and ka_ is False and kb_ is True:
                    refreshed = True
                elif refreshed and mode != "compare" and stock_refresh is not None:
                    # only where the reference itself replaces it in a replay of this record: a
                    # port that takes the optional lock in a repo Perl's git status never reads
                    # (another worktree, a clone) or where Perl runs no status is a difference
                    st = stock_refresh(kb[nk])
                    refreshed = st is True
                    if not refreshed:
                        stock_note[nk] = ("a stock Perl replay of this call kept it" if st is False else
                                          "no stock Perl replay to check the refresh against: {}".format(
                                              getattr(stock_refresh, "why", None) or "unknown"))
            # between two recordings an index's mode is whoever wrote it last (run.pl's git
            # 0644, or a refresh under the helper's umask 0600), which an earlier call's racy
            # refresh decides; in a replay the pre-state is the recorded one
            mode_aside = index and (refreshed or mode == "compare")
            modes_differ = _modes_differ(x["mode"], y["mode"], windows)
            if x["kind"] != y["kind"] or (modes_differ and not (link_mode and x["kind"] == "link")
                                          and not mode_aside):
                out.append("{}: kind/mode {} {} vs {} {}{}{}".format(
                    where, x["kind"], x["mode"], y["kind"], y["mode"],
                    " (Windows: the read-only bit)" if windows and x["kind"] == y["kind"] else "",
                    " ({})".format(stock_note[nk]) if nk in stock_note else ""))
                continue
            if x["mode"] != y["mode"] and link_mode and x["kind"] == "link":
                na._hit(next(r for r in rules if r["kind"] == "link-mode"))
            if refreshed or (mode_aside and modes_differ):
                na._hit(idx_rule)
            if label == "post" and not refreshed:
                # the same file kept (same inode: appended or rewritten in place) or replaced
                # (a new file renamed over it, or removed and made again): the helper relies on
                # it (sweep.pm, cache.pm and reconcile.pm notice a replaced log by its inode).
                # A git index too: git replaces it (through index.lock) only when it takes the
                # optional lock to refresh a stale stat cache, which lib/git.pm's runner forbids
                # (GIT_OPTIONAL_LOCKS=0: hooks, checkpoint, status keep it) and the skills'
                # runner allows (the rule's refresh_calls, set aside above when only the
                # staleness differs)
                ka_, kb_ = sa.kept(ka[nk]), sb.kept(kb[nk])
                if ka_ is not None and kb_ is not None and ka_ != kb_:
                    out.append("{}: {} vs {}{}".format(where, *("kept as the same file (inode)" if v else "replaced by a new file"
                                                               for v in (ka_, kb_)),
                                                       " ({})".format(stock_note[nk]) if nk in stock_note else ""))
                # its mtime by class: written in the call's own run, kept from before the call,
                # or other (a copy that kept its source's mtime). The helper reads mtimes (the
                # newest in prune, the caps cache key path|mtime|size, a slot's mtime in rules,
                # publish's destination mtime), and a later call is replayed from the recorded
                # state, so a wrong mtime would show nowhere else
                ma_, mb_ = sa.mtime_class(ka[nk], mtime_exact), sb.mtime_class(kb[nk], mtime_exact)
                aside = None
                if ma_ and mb_ and not (ma_ & mb_) and (ma_ | mb_) <= {"written", "kept"} and ka_ and kb_:
                    # a rewrite in place that left the bytes as they were (the same file, the same
                    # bytes before and after on both sides): the file system decides whether its
                    # mtime moves (macOS moves it on a same-size truncate, NTFS keeps it), only
                    # for the records and files a same-bytes-mtime rule names
                    aside = _same_bytes_rule(rules, ra, ka[nk])
                    if aside is not None and not (sa.same_bytes(ka[nk]) and sb.same_bytes(kb[nk])):
                        aside = None
                if aside is not None:
                    na._hit(aside)
                elif ma_ and mb_ and not (ma_ & mb_):
                    out.append("{}: mtime {} vs {}".format(where, *(" or ".join(MTIME_CLASS[c] for c in sorted(v))
                                                                  for v in (ma_, mb_))))
            if x["kind"] == "link" and na.text(json.dumps(x.get("target")).encode(), "paths") != nb.text(json.dumps(y.get("target")).encode(), "paths"):
                out.append("{}: link target {} vs {}".format(where, x.get("target"), y.get("target")))
            if x["kind"] != "file":
                continue
            if x.get("sha") == y.get("sha") and x.get("sha") and not (shift_files and _offset_file(shift_files, ka[nk])):
                # the same bytes; a file holding an offset the len-shift rule's `texts` name is
                # still compared, since an offset left as it was is wrong when the durations
                # before it in the text it points into changed width
                continue
            if x.get("withheld") or y.get("withheld"):
                # recorded without its bytes on purpose (a stash, or a secret the session recorder
                # withheld): only its presence, kind and mode are compared
                continue
            if pid_files and _pid_file(ka[nk], pid_files) and _pid_texts_alike(blob(ba, x), blob(bb, y)):
                na._hit(pid_files[0])
                continue
            if git_hist and kind == "git-object":
                # a loose object's name is the hash of its content (made canonical for commits
                # by the git-history rule): equal names, equal objects
                continue
            a, b = blob(ba, x), blob(bb, y)
            if a is None or b is None:
                if x.get("size") != y.get("size"):
                    out.append("{}: size {} vs {} (no bytes kept)".format(where, x.get("size"), y.get("size")))
                continue
            if git_idx and kind == "git-index":
                ia, ib = git_index(a), git_index(b)
                if ia is not None and ib is not None:
                    a, b = ia, ib
                    na._hit(next(r for r in rules if r["kind"] == "git-index"))
            zr = _zip_rule(rules, ka[nk])
            if zr is not None and na.on(zr, "content"):
                zd = zip_diff(zr, a, b, na, nb)
                if zd is not None:
                    out += ["{}: {}".format(where, d) for d in zd]
                    continue
            if nk in cut_rows:
                da, db, crow = cut_rows[nk]
                a, b = _drop_cut_rows(a, crow, da), _drop_cut_rows(b, crow, db)
            if mode != "compare":
                a, b = _silent_at_cap(rules, na, nb, ra, ka[nk], a, b)
            out += ["{}: {}".format(where, d) for d in compare_bytes("content", a, b, na, nb,
                                                                       "content:git-log" if kind == "content:git-log" else "content",
                                                                       ka[nk], label, kb[nk], every)]
    return out


ARG_FLAG = re.compile(r"--([A-Za-z0-9][A-Za-z0-9-]*)(?:=(.*))?", re.S)


def perl_flag(args, name, bools):
    """The value lib/args.pm parse gives the flag `name` in the arguments args (after the
    command name), or None when it is not given: flags up to a `--`, a bool flag (in `bools`)
    is 1 or its `=value`, any other flag takes its `=value` or the next argument."""
    out, i = None, 0
    while i < len(args):
        x = args[i]
        i += 1
        if x == "--":
            break
        m = ARG_FLAG.fullmatch(x)
        if not m:
            continue
        k, v = m.group(1), m.group(2)
        if k in bools:
            v = "1" if v is None else v
        elif v is None:
            if i >= len(args):
                break
            v = args[i]
            i += 1
        if k == name:
            out = v
    return out


def is_refresh_call(entries, call):
    """Whether the recorded call (a record's `call`: the command name, then its arguments) is
    one of the git-index rule's refresh_calls: an entry is a command name, or {cmd, unless_flag}
    for a command with two Perl paths, the flag (a bool of lib/args.pm, true as Perl reads it:
    given, and not "" or "0") choosing the one that runs git through lib/git.pm (`measure
    --compact`: lib/measure.pm, git::measure, GIT_OPTIONAL_LOCKS=0) rather than the skills'
    runner (`measure <handoff>`)."""
    try:
        argv = [callrec_text(a) for a in call or []]
    except Exception:
        return False
    if not argv:
        return False
    for e in entries:
        if isinstance(e, str):
            if e == argv[0]:
                return True
            continue
        if not isinstance(e, dict) or e.get("cmd") != argv[0]:
            continue
        f = e.get("unless_flag")
        if f:
            v = perl_flag(argv[1:], f, {f})
            if v is not None and v not in ("", "0"):
                continue
        return True
    return False


def callrec_text(v):
    """A record's byte-string value (callrec.bs_encode form) as text."""
    import callrec
    return callrec.bs_decode(v).decode("utf-8", "surrogateescape")


PLAN_HEX = re.compile(rb"[0-9a-f]{12}")
PLAN_VAR = re.compile(r"\APLAN[0-9]+\Z")
PLAN_DRY = re.compile(rb"(plan: )([0-9a-f]{12})( \(apply: prune --apply --plan )\2(?=,)")
PLAN_WAS = re.compile(rb"(the dry run's plan was )([0-9a-f]{12})(, now )[0-9a-f]{12}(?=:)")


def _call_word(rec, i):
    """The record's call word i as text (call[0] the subcommand), or None."""
    import callrec
    c = rec.get("call") or []
    try:
        return callrec.bs_decode(c[i]).decode("utf-8", "surrogateescape") if i < len(c) else None
    except Exception:
        return None


def _arg_after(rec, flag):
    """The bytes of the call's argument after `flag` (`--plan H`), or None."""
    import callrec
    c = rec.get("call") or []
    for i, a in enumerate(c[:-1]):
        try:
            if callrec.bs_decode(a) == flag.encode():
                return callrec.bs_decode(c[i + 1])
        except Exception:
            return None
    return None


def _norm_args(n, v):
    import callrec
    if isinstance(v, list):
        return [_norm_args(n, x) for x in v]
    if isinstance(v, str) or (isinstance(v, dict) and set(v) == {"hex"}):
        return n.text(callrec.bs_decode(v), "paths")
    return v


PIDTEXT = re.compile(rb"(\s*)([0-9]+)(\s*)")


def _pid_texts_alike(a, b):
    """Two pid files' bytes that differ only in the pid: each one decimal number of 2 or more
    (0 and 1 name no process the case started), with the same whitespace around it."""
    ma, mb = PIDTEXT.fullmatch(a or b"x"), PIDTEXT.fullmatch(b or b"x")
    return bool(ma and mb and ma.group(1) == mb.group(1) and ma.group(3) == mb.group(3)
                and int(ma.group(2)) >= 2 and int(mb.group(2)) >= 2)


def _pid_file(path_key, rules):
    p = json.loads(path_key) if path_key.startswith('"') else path_key
    name = p.rsplit("/", 1)[-1] if isinstance(p, str) else ""
    return any(rx.match(name) for r in rules for rx in r["name_rx"])


def _fanout(path_key):
    p = json.loads(path_key) if path_key.startswith('"') else path_key
    return isinstance(p, str) and bool(FANOUT.search(p))
