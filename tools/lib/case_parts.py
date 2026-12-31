"""tools/lib/case_parts.py: which helper cases must be on tests/helper/mac-cases.txt, read from their files.

`tests/helper/run.pl --part pc` refuses a case that starts a child another machine must not have, but it says
so only when that part runs. problems(root) reads the same from the case files, so tools/fixtures-gen --check
names a new case at once. Read for every case that is not on the list:
  - an environment name of the case, a step or a setup run that starts with CLAUDE (a plugin option aside),
    ANTHROPIC_ or TC_;
  - `claude` or `anthropic` in a word of a step's argv or exec, a setup's run, git or repo folder, with the
    runner's names ($HOME, $ROOT, $LEGACY, ...) and the case's vars filled in; and in the plugin's own path,
    which starts every helper call ("plugin_at");
  - a lib step that starts runs of the runner itself (the blocks of run.pl's builtin() that name run.pl);
  - a file it names or holds that a copy for another machine leaves out: a *.jsonl file, a file in a folder
    called transcripts, a path that holds `claude`.
Not read, since the files do not say it: what the helper or a script starts by itself, a word a step captures
from an earlier output, and what a lib step's own code starts. A log of every process shows those (strace of
--part pc on Linux); run.pl refuses the last two when the part runs."""
import json, os, re

LIST = "tests/helper/mac-cases.txt"
WORD = re.compile(r"claude|anthropic", re.I)
NAME = re.compile(r"(?!CLAUDE_PLUGIN_OPTION_)(?:CLAUDE|ANTHROPIC_|TC_)")
LEFT_OUT = re.compile(r"\.jsonl$|(?:^|/)transcripts/|claude", re.I)
OPTION = "CLAUDE_PLUGIN_OPTION_"


def _json(path):
    with open(path, encoding="utf-8") as f:
        return json.load(f)


def case_folders(top):
    """The case folders under top, as run.pl's find_cases finds them (absolute)."""
    if os.path.isfile(os.path.join(top, "case.json")):
        return [top]
    out = []
    for e in sorted(os.listdir(top)):
        if e[0] not in "_." and os.path.isdir(os.path.join(top, e)):
            out += case_folders(os.path.join(top, e))
    return out


def runner_libs(root):
    """The names of run.pl's builtins that start runs of run.pl."""
    with open(os.path.join(root, "tests", "helper", "run.pl"), encoding="utf-8") as f:
        text = f.read()
    parts = re.split(r"(?m)^    if \(\$name eq '(\w+)'\) \{$", text)
    return {n for n, body in zip(parts[1::2], parts[2::2]) if '"$HERE/run.pl"' in re.split(r"(?m)^sub ", body)[0]}


def _words(x):
    """Every string in x."""
    if isinstance(x, str):
        yield x
    elif isinstance(x, dict):
        for v in x.values():
            yield from _words(v)
    elif isinstance(x, list):
        for v in x:
            yield from _words(v)


def _fill(text, names):
    for _ in range(4):
        new = re.sub(r"\$([A-Z][A-Z0-9_]*)", lambda m: names.get(m.group(1), ""), text)
        if new == text:
            break
        text = new
    return text


def _left_out(root, folder, case):
    """The first file the case names, or its folder holds, that a copy for another machine leaves out."""
    rel = os.path.relpath(folder, root).replace(os.sep, "/")
    if WORD.search(rel):
        return rel
    for base, _, files in os.walk(folder):
        for f in sorted(files):
            p = os.path.relpath(os.path.join(base, f), root).replace(os.sep, "/")
            if LEFT_OUT.search(p):
                return p
    for w in _words(case):
        if len(w) > 300 or not LEFT_OUT.search(w):
            continue
        w = re.sub(r"^fixture:", "", w)
        w = re.sub(r"^\$(?:FIX|FIXTURES)/", "tests/fixtures/", w)
        for p in (w, "tests/fixtures/" + w):
            if "$" not in p and not p.startswith("/") and LEFT_OUT.search(p) and os.path.isfile(os.path.join(root, *p.split("/"))):
                return p
    return None


def why_mac(root, folder, libs):
    """Why the case of folder cannot run in --part pc, or None."""
    case = _json(os.path.join(folder, "case.json"))
    fixtures = os.path.join(root, "tests", "fixtures")
    docs = [case]
    if case.get("sequence"):
        d = os.path.join(fixtures, "sequences", case["sequence"])
        docs += [_json(os.path.join(d, f)) for f in ("input.json", "expected.json") if os.path.isfile(os.path.join(d, f))]
    steps = []
    for d in docs:
        steps += [d] + [s for s in (d.get("steps") or []) + (d.get("then") or []) if isinstance(s, dict)]
    read = [case]    # what _left_out looks through: the setups files a step names too
    setups, todo = [], [x for s in steps for x in (s.get("setup") or []) + (s.get("teardown") or [])] + steps
    todo += [x for d in docs for x in d.get("seed") or []]
    while todo:
        x = todo.pop()
        if not isinstance(x, dict):
            continue
        setups.append(x)
        f = x.get("fixture_setup")
        if isinstance(f, str) and "$" not in f:
            p = os.path.join(fixtures, "setups", f)
            if os.path.isfile(p):
                more = _json(p)
                read.append(more)
                todo += more if isinstance(more, list) else more.get("setup") or []
    env = {}
    for x in steps + setups:
        if isinstance(x.get("env"), dict):
            env.update({k: v for k, v in x["env"].items() if v is not None})
    for k in sorted(env):
        if NAME.match(k):
            return "its environment has " + k
    names = {"LEGACY": "/.claude/handoffs", "LEGACY_DISP": "/.claude/trash-staging", "CLAUDE_BIN": "claude"}
    root_dir = str(env.get(OPTION + "HANDOFF_ROOT", ""))
    names.update(ROOT=root_dir, WATCH=str(env.get(OPTION + "LOG_DIR", root_dir)), DISP=str(env.get(OPTION + "DISPOSABLE_ROOT", "")))
    at = case.get("plugin_at") if isinstance(case.get("plugin_at"), str) else ""
    names.update(PLUGIN=at, STORE=at, PLUGIN_PARENT=at)
    for k, v in (case.get("vars") or {}).items():
        if isinstance(v, str):
            names.setdefault(k, v)
    calls = []
    for s in steps:
        for x in [s] + [y for y in s.get("parallel_inputs") or [] if isinstance(y, dict)]:
            if isinstance(x.get("argv"), list):
                calls.append(["$STORE"] + x["argv"])
        if isinstance(s.get("exec"), list):
            calls.append(s["exec"])
    for x in setups:
        run = x.get("run")
        if isinstance(run, list):
            calls.append(["$STORE"] + run)
        elif isinstance(run, dict) and isinstance(run.get("argv"), list):
            calls.append(["$STORE"] + run["argv"])
        if isinstance(x.get("git"), list):
            calls.append(["git", x.get("cwd") or ""] + x["git"])
        if "repo" in x or "repo_fixture" in x:
            calls.append(["git", x.get("at") or (x["repo"] if isinstance(x.get("repo"), str) else "")])
    for words in calls:
        for w in words:
            m = WORD.search(_fill(w, names)) if isinstance(w, str) else None
            if m:
                return "an argument holds `{}`: {}".format(m.group(0), w if len(w) < 120 else w[:117] + "...")
    for s in steps:
        if s.get("lib") in libs:
            return "its lib step {} starts runs of run.pl".format(s["lib"])
    p = _left_out(root, folder, docs[1:] + read)
    return "it reads {}, which a copy for another machine leaves out".format(p) if p else None


def listed(root):
    """(the case folders of the list, relative to tests/helper, problems of the list itself)."""
    out, bad = [], []
    with open(os.path.join(root, *LIST.split("/")), encoding="utf-8") as f:
        for ln in f.read().split("\n"):
            if ln.strip() and not ln.startswith("#"):
                out.append(ln.split()[0])
    for p in out:
        if not os.path.isfile(os.path.join(root, "tests", "helper", *p.split("/"), "case.json")):
            bad.append("{} names {}, which is no case".format(LIST, p))
    return set(out), bad


def problems(root):
    """(problems, cases read): each case that must be on the list and is not, each line of it that names none."""
    helper = os.path.join(root, "tests", "helper")
    on, bad = listed(root)
    libs = runner_libs(root)
    folders = case_folders(os.path.join(helper, "cases"))
    for d in folders:
        rel = os.path.relpath(d, helper).replace(os.sep, "/")
        if rel in on:
            continue
        why = why_mac(root, d, libs)
        if why:
            bad.append("{} belongs in {} (run.pl --part pc cannot run it): {}. Add the line `{}  # <why>`".format(rel, LIST, why, rel))
    return bad, len(folders)
