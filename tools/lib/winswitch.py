#!/usr/bin/python3
"""The switch that sends Windows to the native helper: all of its parts are on, or all are off.

One part alone breaks Windows without a word: a mod that starts a program no release holds, a launcher that
routes while the mod drops the native helper's paths, hooks that start the sh launcher beside the mod's
.exe. The parts (tests/launcher/SPEC.md, "With the `windows_routed` flip"):
  of the source tree (tools/build, before it writes): src/native/routing.json's `windows_routed`,
    WINDOWS_ROUTING in plugin/hooks/lib/platform.ts, the form of src/hooks.json;
  of a plugin folder (tools/gates, so tools/release and tools/bundle over what they made): the launcher's
    `store_windows_routed`, WINDOWS_ROUTING, the form of hooks/hooks.json, the Windows entry
    scripts/<name>-store.exe and the table compiled into it, and both Windows lines of a manifest.
Hooks start the launcher through a shell while it is off (`"${CLAUDE_PLUGIN_ROOT}/scripts/<name>-store"
hook <Event>`), and without one when it is on (`command` and `args`, which Windows resolves to the .exe).

  tools/lib/winswitch.py --flip DIR    turns the source parts on in the checkout DIR; then run its tools/build
"""
import hashlib, json, os, re, sys

MOD = "hooks/lib/platform.ts"
MOD_LINE = re.compile(r"(?m)^(export const WINDOWS_ROUTING: boolean = )(true|false)$")
HOOK_SHELL = re.compile(r'^"(\$\{CLAUDE_PLUGIN_ROOT\}/[^"]+)" (hook [A-Za-z]+(?: --page [0-9]+)?)$')
TARGETS = ("windows-amd64", "windows-arm64")
MANIFEST_KINDS = {"exe": 1, "interp": 3}    # the fields after the kind that each kind uses (MAN-2, MAN-3)
DRIVE = re.compile(r"^[A-Za-z]:")
MARK = "store-entry-table routed={} {}"
MARK_BYTES = re.compile(rb"store-entry-table routed=([01]) ([0-9a-f]{16})")


def word(on):
    return "on" if on else "off"


# ---------------------------------------------------------------- one part each

def mod_on(text):
    """WINDOWS_ROUTING's value; None when platform.ts has no such line."""
    m = MOD_LINE.findall(text or "")
    return m[0][1] == "true" if len(m) == 1 else None


def hook_commands(doc):
    """[(event, hook)] of a hooks.json's command hooks."""
    return [(ev, h) for ev, groups in sorted((doc.get("hooks") or {}).items()) for g in groups
            for h in g.get("hooks") or [] if h.get("type") == "command"]


def hooks_on(doc):
    """Whether the command hooks start the launcher without a shell; None: some do and some do not."""
    forms = {"args" in h for _, h in hook_commands(doc)}
    return forms.pop() if len(forms) == 1 else None


def launcher_table(text):
    """(routed, the table's digest) of a generated launcher."""
    flag = re.search(r"(?m)^store_windows_routed=([01])$", text)
    subs = re.search(r"(?m)^store_native='([^']*)'$", text)
    if not flag or not subs:
        raise ValueError("the launcher has no store_windows_routed or store_native line")
    return flag.group(1) == "1", digest(flag.group(1) == "1", subs.group(1), re.findall(r"(?m)^ *(\w+|\*)\) store_wd=([0-9.]+) ;;$", text))


def digest(routed, subs, rows):
    """16 hex digits over what the two launchers must share: the flag, the routed subcommands, each event's
    watchdog seconds."""
    text = "\n".join([word(routed), subs] + ["{} {}".format(ev, s) for ev, s in sorted(rows)])
    return hashlib.sha256(text.encode("utf-8")).hexdigest()[:16]


def mark(launcher):
    """The text that the Windows entry holds of the table it was compiled with (native/src/entry/table.rs)."""
    routed, d = launcher_table(launcher)
    return MARK.format(int(routed), d)


def file_problem(f, kind):
    """Why the launchers refuse this file field of a Windows line (None: they read it), as
    tests/launcher/SPEC.md says: MAN-4 (relative to the manifest's folder: not absolute, no drive, no `..`
    part, with `\\` a separator as well as `/`) and, for an `exe` line, MAN-2 (the Windows entry runs only a
    name that ends in `.exe`)."""
    if f.startswith(("/", "\\")):
        return "an absolute path (MAN-4)"
    if DRIVE.match(f):
        return "a path with a drive (MAN-4)"
    if ".." in re.split(r"[/\\]", f):
        return "a path with a `..` part (MAN-4)"
    if kind == "exe" and not f.lower().endswith(".exe"):
        return "a name that does not end in .exe (MAN-2)"
    return None


def manifest_line(text, target):
    """The fields of the line the launchers take for the target (MAN-1), or None."""
    for raw in text.split("\n"):
        f = [x for x in re.split(r"[ \t]+", raw) if x]    # the sh `read` with the default IFS
        if f and not f[0].startswith("#") and f[0] in (target, "*"):
            return f
    return None


def manifest_problem(text):
    """What keeps a manifest from serving both Windows targets once Windows routes (TGT-1: two launchers on
    one machine may see two processors, so one line alone sends every Windows call to Perl), or None.
    Whether a named file is there and starts is the launchers' check at run time."""
    for target in TARGETS:
        line = manifest_line(text, target)
        if line is None:
            return "no line for {} (TGT-1: both Windows rows or neither)".format(target)
        if len(line) < 2 or line[1] not in MANIFEST_KINDS or len(line) < 2 + MANIFEST_KINDS[line[1]]:
            return "the line for {} is not `exe <file>` or `interp <command> <min-version> <script>`: {}".format(target, " ".join(line))
        f = line[2] if line[1] == "exe" else line[4]
        why = file_problem(f, line[1])
        if why:
            return "the line for {} names {}: {}, so every Windows call would run in Perl (TGT-1)".format(target, f, why)
    return None


# ---------------------------------------------------------------- all of them

def disagree(routed, parts):
    """A problem line for each part, a (name, on/off/None) pair, that is not as the launcher's flag is."""
    return ["{} is {}, and windows_routed is {}: all parts are on or all are off".format(
        what, "neither on nor off" if on is None else word(on), word(routed)) for what, on in parts if on is not routed]


def source_problems(routed, mod_text, hooks_text):
    """The source tree's parts against src/native/routing.json's flag."""
    return disagree(routed, [("WINDOWS_ROUTING in plugin/" + MOD, mod_on(mod_text)),
                             ("the form of src/hooks.json without a shell", hooks_on(json.loads(hooks_text)))])


def _text(*path):
    try:
        with open(os.path.join(*path), encoding="utf-8") as f:
            return f.read()
    except OSError:
        return None


def plugin_problems(plugin, brand):
    """The parts of a built plugin folder. One with no scripts/native/, or whose manifest names no Windows
    file (the checkout's own, an install folder for a Mac), holds no Windows entry yet."""
    launcher = _text(plugin, "scripts", brand + "-store")
    if launcher is None:
        return []    # (its own gate)
    try:
        routed, _ = launcher_table(launcher)
    except ValueError as e:
        return [str(e)]
    parts = []
    if os.path.isdir(os.path.join(plugin, "hooks")):    # the skills-only variant ships none
        parts.append(("WINDOWS_ROUTING in " + MOD, mod_on(_text(plugin, *MOD.split("/")))))
        try:
            parts.append(("the form of hooks/hooks.json without a shell", hooks_on(json.loads(_text(plugin, "hooks", "hooks.json") or ""))))
        except ValueError:
            pass    # (its own gate)
    out = disagree(routed, parts)
    exe = os.path.join(plugin, "scripts", brand + "-store.exe")
    manifest = _text(plugin, "scripts", "native", "MANIFEST")
    windows = manifest is not None and any(manifest_line(manifest, t) for t in TARGETS)
    if os.path.lexists(exe) != (routed and windows):
        if os.path.lexists(exe) or windows and routed:
            out.append("scripts/{}-store.exe is {}, and windows_routed is {}{}".format(
                brand, "there" if os.path.lexists(exe) else "missing", word(routed), "" if windows else ", with no manifest line for Windows"))
    if os.path.lexists(exe) and routed:
        with open(exe, "rb") as f:
            held = {m.group(0).decode() for m in MARK_BYTES.finditer(f.read())}
        if held != {mark(launcher)}:
            out.append("scripts/{}-store.exe was compiled with another table ({}) than the launcher's ({})".format(
                brand, ", ".join(sorted(held)) or "none", mark(launcher)))
    if routed and windows and manifest_problem(manifest):
        out.append("scripts/native/MANIFEST: " + manifest_problem(manifest))
    return out


# ---------------------------------------------------------------- the flip

def without_shell(text):
    """hooks.json's text with each command hook in the form that starts the launcher itself."""
    def one(m):
        h = HOOK_SHELL.match(json.loads(m.group(1)))
        if not h:
            raise ValueError("hooks.json: {} is not the form with a shell".format(m.group(1)))
        return '"command": {}, "args": {}'.format(json.dumps(h.group(1)), json.dumps(h.group(2).split()))
    return re.sub(r'"command": ("(?:[^"\\]|\\.)*")', one, text)


def flip(root):
    """Turns the source parts on; what tools/build renders follows from them."""
    def edit(rel, change):
        path = os.path.join(root, *rel.split("/"))
        with open(path, encoding="utf-8", newline="") as f:
            old = f.read()
        new = change(old)
        if new == old:
            raise ValueError("{}: nothing to turn on".format(rel))
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(new)
    edit("src/native/routing.json", lambda t: t.replace('"windows_routed": false', '"windows_routed": true'))
    edit("plugin/" + MOD, lambda t: MOD_LINE.sub(r"\1true", t))
    edit("src/hooks.json", without_shell)


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] != "--flip":
        sys.exit(__doc__)
    flip(sys.argv[2])
