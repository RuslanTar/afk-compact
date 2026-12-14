"""tools/lib/export_words.py: writes tools/lib/export_words.txt, the scenario runner's own copy of
what the report export writes, for the account-word need of tools/lib/scenarios.py (helper port
w-fs-7-devices). Two sections, both from the repo's own plugin/helper:

  [vocabulary]  the words the export's identity scan leaves out (identity_list's vocabulary:
                watch::export::vocabulary but the brand and the OS name and architecture, which
                the runner adds at run time).
  [scenario <id>]  for each scenario that needs account-word: the words of its reference export,
                every run of a-z, 0-9, _ and - (case-folded) of every member of the report zip and
                its name, cut to start at its first letter, of 4 characters or more and not made
                of hex digits (scenarios.text_runs), the brand as `{brand}`. The reference export
                is the scenario's own round with the repo's plugin up to its `report` call, then the
                repo's watch::export::build on that round's $WATCH (tools/lib/export_words.pl build),
                with no plugin version and the OS name and architecture read as empty: so it holds
                every field name the round's earlier calls wrote that the schema drops into the
                manifest (`chain`, `tags`), the rows' field names and word values, the README,
                manifest, config, probes and sizes words. It is built twice with two salts and
                install ids, and a word only one build holds is an error (a hash the cut and hex
                rule did not take for one).

No name the OS gives can reach the list, so the helper never decides a NOT RUN, not even when the
list is written (fail closed: on any of these the list is not written, GenError):
  - every name the OS gives the helper is a stand-in, in the round and in the build: the account
    name ($ACCOUNT and the helper's getpwuid, getpwnam and getlogin), the user database's real-name
    words and home folder, the host name (POSIX::uname's node name, Sys::Hostname, and `hostname`,
    `whoami` and `logname` stubs first on the round's PATH): tools/lib/export_names.pm, loaded by a
    `perl` first on that PATH (the launcher clears PERL5OPT) and by export_words.pl. It checks the
    stand-ins are in effect before the round, through the round's own PATH.
  - a stand-in in any member's name or text, or a vocabulary word, is a leak: an error naming the
    kind and the member.
  - so is a name this machine's OS gives (scenarios.os_names: the account name, the user
    database's real-name words and home folder, the round's HOME, the host name, its short form and
    `hostname -s`; 4 bytes or more), found case-folded, unless it is part of a word of the repo's
    own text (where the scan cannot tell it from a word the export writes anyway: the stand-ins
    cover that case), with the kind, never the name.
  - and every word of the list must be a word of the repo's own text: the files under
    plugin/helper and, for a scenario section, the scenario's fixture (its setup, vars, env, sid
    and callers; the brand as `{brand}`).
    A word only the OS or the round could have given is an error naming the word and the member.

The runner never runs this file: tools/lib/test_scenarios.py (ExportWords) reruns it, pins the
output and holds the committed list to the same rules, so a staged plugin under test never decides
what the runner predicts.

Usage: python3 -B tools/lib/export_words.py [--write | --check]
  (no option: print the list; --write: write tools/lib/export_words.txt; --check: exit 1 when the
  file differs from what this prints)
"""
import copy, glob, json, os, re, shlex, shutil, subprocess, sys, types

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
sys.path.insert(0, HERE)
import scenarios  # noqa: E402

NAMES_PM = os.path.join(HERE, "export_names.pm")
BRAND_STAND_IN = "zqbrandzq"
BUILDS = (("11" * 32, "1111111111111111"), ("c7" * 32, "c7c7c7c7c7c7c7c7"))
SYS_PATH = "/usr/bin:/bin:/usr/sbin:/sbin"
STUB_DIR = "zqnames"    # under the reference round's $TMP: the stand-in perl, hostname, whoami, logname


class GenError(Exception):
    pass


def perl_exe():
    """The perl the reference round's launcher finds behind the stand-in one (the system folders,
    as tools/lib/scenarios.py's PATH has them)."""
    exe = shutil.which("perl", path=SYS_PATH)
    if not exe:
        raise GenError("no perl in " + SYS_PATH)
    return exe


def perl(repo, argv, env=None, cwd=None):
    r = subprocess.run([perl_exe(), "-I", HERE, "-Mexport_names", os.path.join(HERE, "export_words.pl"),
                        os.path.join(repo, "plugin", "helper")] + argv,
                       stdin=subprocess.DEVNULL, capture_output=True, env=env, cwd=cwd, timeout=120)
    if r.returncode != 0:
        raise GenError("export_words.pl {}: exit {}: {}".format(argv[0], r.returncode,
                                                                r.stderr.decode("utf-8", "replace").strip()[:500]))
    return r.stdout.decode("utf-8")


def read_table(out):
    """export_names::table()'s output as ([(kind, stand-in)], {call: value})."""
    names, calls = [], {}
    for ln in out.splitlines():
        kind, _, value = ln.partition("\t")
        if kind.startswith("call "):
            calls[kind[5:]] = value
        elif kind:
            names.append((kind, value))
    return names, calls


def check_table(out, where):
    """The stand-ins (kind, lower-cased value) of export_names, after checking that each call it
    overrides gives its stand-in in that perl (where: how it was started)."""
    names, calls = read_table(out)
    by = {}
    for kind, v in names:
        by.setdefault(kind, []).append(v)
    try:
        acct, home, host, short = (by[k][0] for k in ("the account name", "the user database's home folder",
                                                      "the host name", "the short host name"))
        real = " ".join(by["a real-name word of the user database"])
    except (KeyError, IndexError):
        raise GenError("{}: export_names gives no stand-in table: {!r}".format(where, out[:300]))
    want = {"getpwuid name": acct, "getpwuid gecos": real, "getpwuid dir": home, "scalar getpwuid": acct,
            "getlogin": acct, "getpwnam": "uid", "uname node": host, "Sys::Hostname": host}
    bad = sorted(k for k, v in want.items() if calls.get(k) != v)
    if bad:
        raise GenError("{}: the stand-ins are not in effect for {} (the list is not written)".format(where, ", ".join(bad)))
    return [(k, v.lower()) for k, v in names]


def stand_ins():
    r = subprocess.run([perl_exe(), "-I", HERE, "-Mexport_names", "-e", "print export_names::table()"],
                       stdin=subprocess.DEVNULL, capture_output=True, timeout=60)
    if r.returncode != 0:
        raise GenError("export_names.pm: exit {}: {}".format(r.returncode, r.stderr.decode("utf-8", "replace")[:300]))
    return check_table(r.stdout.decode("utf-8", "replace"), "perl -Mexport_names")


def write_stubs(d, names):
    """The stand-in perl, hostname, whoami and logname in folder d (first on the round's PATH)."""
    by = dict(reversed(names))    # the first of each kind
    os.makedirs(d)
    shutil.copyfile(NAMES_PM, os.path.join(d, "export_names.pm"))
    stubs = {"perl": 'exec {} -I {} -Mexport_names "$@"\n'.format(shlex.quote(perl_exe()), shlex.quote(d)),
             "hostname": 'if [ "${{1-}}" = -s ]; then echo {}; else echo {}; fi\n'.format(
                 shlex.quote(by["the short host name"]), shlex.quote(by["the host name"])),
             "whoami": "echo {}\n".format(shlex.quote(by["the account name"])),
             "logname": "echo {}\n".format(shlex.quote(by["the account name"]))}
    for n, body in stubs.items():
        p = os.path.join(d, n)
        with open(p, "w", encoding="utf-8", newline="\n") as f:
            f.write("#!/bin/sh\n" + body)
        os.chmod(p, 0o755)


def check_round_path(env, d):
    """The round's PATH finds the stubs first, and its perl gives the stand-ins."""
    for n in ("perl", "hostname", "whoami", "logname"):
        got = shutil.which(n, path=env.get("PATH", ""))
        if not got or os.path.realpath(got) != os.path.realpath(os.path.join(d, n)):
            raise GenError("the reference round's PATH finds {} at {}, not the stand-in (the list is not written)".format(
                n, got))
    r = subprocess.run([os.path.join(d, "perl"), "-e", "print export_names::table()"], stdin=subprocess.DEVNULL,
                       capture_output=True, env=env, timeout=60)
    if r.returncode != 0:
        raise GenError("the stand-in perl: exit {}: {}".format(r.returncode, r.stderr.decode("utf-8", "replace")[:300]))
    check_table(r.stdout.decode("utf-8", "replace"), "the reference round's perl")


def fixture_text(sc):
    """What a scenario gives its round (the fixture): its setup, vars, env, sid and callers, never
    its note or expectations."""
    return json.dumps({k: sc.get(k) for k in ("setup", "vars", "env", "sid", "callers")}, ensure_ascii=False)


def repo_words(repo, texts=()):
    """The words (scenarios.text_runs) of the repo's own text: every file under plugin/helper and
    the given texts (a scenario's fixture_text)."""
    files = [os.path.join(root, f) for root, _, fs in os.walk(os.path.join(repo, "plugin", "helper")) for f in fs]
    out = set()
    for p in sorted(files):
        with open(p, "rb") as f:
            out |= scenarios.text_runs(f.read().decode("utf-8", "replace"))
    for t in texts:
        out |= scenarios.text_runs(t)
    return out


# the manifest keys the export builds from a content kind (watch/export.pm: "${k}_n",
# "${k}_withheld", 0.1.x), whose whole word is in no file: the kind before the suffix must be a
# repo word
DERIVED = re.compile(r"\A(.+)_(?:n|withheld)\Z")


def unaccounted(word, words):
    """Is word (a list word, the brand as `{brand}`) no word of the repo's text (words)? Each part
    of it around `{brand}` must be made of repo words alone (a DERIVED key: its kind)."""
    def known(p):
        runs = scenarios.text_runs(p)
        if runs <= words:
            return True
        m = DERIVED.match(p)
        return bool(m) and scenarios.text_runs(m.group(1)) <= words
    return any(not known(p) for p in word.split("{brand}"))


def os_name_hits(text, names, words):
    """The kinds of the names the OS gives (names: (kind, lower-cased name), 4 bytes or more) found
    case-folded in text but part of no repo word (words)."""
    low = text.lower()
    lookup = dict.fromkeys(words, "")
    return [what for what, n in names if n in low and not scenarios.part_of(n, lookup)]


def machine_names(env):
    """This machine's names the OS gives (scenarios.os_names of env, its HOME the round's), 4 bytes
    or more: what no list word may hold unless the repo's own text holds it too."""
    return [(w, n) for w, n in scenarios.os_names(env) if len(n.encode("utf-8")) >= scenarios.IDENTITY_MIN]


def leak_check(sid, where, text, stand, real, words):
    """GenError for a stand-in, or a name this machine's OS gives, in text (a member's name and
    text, or a vocabulary word), then for a word of it that is no word of the repo's text."""
    low = text.lower()
    for what, s in stand:
        if s in low:
            raise GenError("{}: a leak in the export: a stand-in for {} in {}: fix it; the list is not written".format(
                sid, what, where))
    hit = os_name_hits(text, real, words)
    if hit:
        raise GenError("{}: a leak in the export: {} of this machine in {}: fix it; the list is not written".format(
            sid, hit[0], where))
    for w in sorted(scenarios.text_runs(text)):
        w = w.replace(BRAND_STAND_IN, "{brand}")
        if unaccounted(w, words):
            held = [what for what, n in real if n in w]
            raise GenError("{}: {} in {} is no word of the repo's text (plugin/helper, the scenario's fixture): a "
                           "value the OS or the round gave? fix it; the list is not written".format(
                               sid, "a word holding " + held[0] if held else "the word " + repr(w), where))


def vocabulary(repo, stand=None, real=()):
    """The [vocabulary] words; with stand (the stand-ins) each held to leak_check."""
    words = sorted(set(w for w in perl(repo, ["vocabulary"]).split("\n") if w))
    if stand is not None:
        src = repo_words(repo)
        for w in words:
            leak_check("[vocabulary]", "the vocabulary", w, stand, real, src)
    return words


def runner_args():
    return types.SimpleNamespace(files=[], helper=None, plugin=None, helper_b=None, rounds=None, all_os=False,
                                 keep=False, verbose=False, helper_kind=None, round=None, ported=None)


def reference_runs(repo, path, sc, stand=None):
    """The scenario's reference export words (the module's note) as a sorted list."""
    stand = stand if stand is not None else stand_ins()
    account = dict(reversed(stand))["the account name"]
    report = [c for c in sc.get("callers", []) if c.get("argv", [])[:1] == ["report"]]
    if len(report) != 1:
        raise GenError("{}: an account-word scenario has one `report` caller, this one {}".format(sc["id"], len(report)))
    sc2 = copy.deepcopy(sc)
    sc2["callers"] = [c for c in sc2["callers"] if c is not report[0] and c.get("name") != report[0].get("name")]
    if any(c.get("after") == report[0].get("name") for c in sc2["callers"]):
        raise GenError("{}: a caller runs after `report`".format(sc["id"]))
    per = (sc2.get("expect") or {}).get("callers") or {}
    sc2["expect"] = {"callers": {k: v for k, v in per.items() if k != report[0].get("name")}}
    sc2["path_prepend"] = ["$TMP/" + STUB_DIR] + list(sc.get("path_prepend", []))
    words = repo_words(repo, [fixture_text(sc)])
    r = scenarios.Runner(runner_args(), repo)
    real_account = scenarios.account_name
    try:
        plugin = r.stage(sc, path)
        scenarios.account_name = lambda: account
        try:
            rd = scenarios.Round(r, sc2, path, plugin)
        finally:
            scenarios.account_name = real_account
        try:
            d = os.path.join(rd.tmp, STUB_DIR)
            write_stubs(d, stand)
            v = dict(rd.values, K=1, N=0, I=1)
            env = rd.env(report[0], v, "perl")
            check_round_path(env, d)
            real = machine_names(env)
            errs = rd.run()
            if errs:
                raise GenError("{}: the reference round failed: {}".format(sc["id"], "; ".join(errs[:3])))
            cwd = scenarios.subst(report[0]["cwd"], v) if report[0].get("cwd") else rd.tmp
            sets = []
            for salt, iid in BUILDS:
                res = json.loads(perl(repo, ["build", BRAND_STAND_IN, salt, iid], env=env, cwd=cwd))
                if "refused" in res:
                    raise GenError("{}: a leak in the export: it refused its manifest under the stand-ins ({}): a name "
                                   "the OS gives in the manifest? fix it; the list is not written".format(
                                       sc["id"], res["refused"]))
                held = res.get("withheld") or []
                if len(held) != 1 or held[0].get("reason") != "identity" or not str(held[0].get("file")).startswith("rows/"):
                    raise GenError("{}: the reference export withheld {}, want the account's one rows file (a name the "
                                   "OS gives in another file? fix it; the list is not written)".format(
                                       sc["id"], json.dumps(held)))
                found = set()
                for name, text in res["entries"]:
                    leak_check(sc["id"], name, name + "\n" + text, stand, real, words)
                    found |= scenarios.text_runs(name + "\n" + text)
                sets.append(set(w.replace(BRAND_STAND_IN, "{brand}") for w in found))
            if sets[0] != sets[1]:
                raise GenError("{}: words of one build only (a hash the cut and hex rule did not take for one): {}".format(
                    sc["id"], sorted(sets[0] ^ sets[1])[:20]))
            if any(BRAND_STAND_IN[:4] in w for w in sets[0]):
                raise GenError("{}: the brand stand-in sits in a word".format(sc["id"]))
            return sorted(sets[0])
        finally:
            rd.close(False)
    finally:
        r.remove_all()


def list_problems(ew, repo=REPO, env=None):
    """The committed list (ew: scenarios.export_words()) held to the generator's rules on this
    machine, without running the helper: each word must be a word of the repo's text (plugin/helper,
    and for a scenario section its fixture) and may hold no stand-in, and no name this machine's
    OS gives (machine_names of env, by default this process's) may be part of a word but where
    the repo's text holds it too. A list of problems (kinds, never a name the OS gives)."""
    stand = stand_ins()
    real = machine_names(dict(os.environ) if env is None else env)
    fixtures = {sc["id"]: fixture_text(sc) for _, sc in scenarios.load(
        sorted(glob.glob(os.path.join(repo, "tests", "scenarios", "*.json"))))}
    out = []
    for sec in sorted(ew):
        if sec == "vocabulary":
            words = repo_words(repo)
        elif sec.startswith("scenario ") and sec[len("scenario "):] in fixtures:
            words = repo_words(repo, [fixtures[sec[len("scenario "):]]])
        else:
            out.append("[{}]: no such scenario".format(sec))
            continue
        for w in sorted(ew[sec]):
            try:
                leak_check("[{}]".format(sec), "the list", w.replace("{brand}", BRAND_STAND_IN), stand, real, words)
            except GenError as e:
                out.append(str(e))
    return out


def generate(repo=REPO):
    files = sorted(glob.glob(os.path.join(repo, "tests", "scenarios", "*.json")))
    stand = stand_ins()
    out = ["# tools/lib/export_words.txt: what the report export writes, for the account-word need of",
           "# tools/lib/scenarios.py: [vocabulary], the words its identity scan leaves out (no brand, no OS",
           "# name or architecture), and per scenario that needs account-word its reference export's words.",
           "# Generated from the repo's plugin/helper, with a stand-in for every name the OS gives:",
           "# python3 -B tools/lib/export_words.py --write (pinned by tools/lib/test_scenarios.py ExportWords).",
           "[vocabulary]"]
    out += vocabulary(repo, stand, machine_names(dict(os.environ)))
    for path, sc in scenarios.load(files):
        if "account-word" in sc.get("needs", []):
            out.append("[scenario {}]".format(sc["id"]))
            out += reference_runs(repo, path, sc, stand)
    return "\n".join(out) + "\n"


def main(argv):
    if argv not in ([], ["--write"], ["--check"]):
        print("usage: python3 -B tools/lib/export_words.py [--write | --check]", file=sys.stderr)
        return 64
    try:
        text = generate()
    except (GenError, scenarios.Malformed, RuntimeError, OSError, subprocess.SubprocessError) as e:
        print("export_words: {}".format(e), file=sys.stderr)
        return 1
    if argv == ["--write"]:
        with open(scenarios.EXPORT_WORDS, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        return 0
    if argv == ["--check"]:
        with open(scenarios.EXPORT_WORDS, encoding="utf-8") as f:
            if f.read() != text:
                print("export_words: tools/lib/export_words.txt is stale: python3 -B tools/lib/export_words.py --write "
                      "(it refuses a list that a name the OS gives could reach)", file=sys.stderr)
                return 1
        return 0
    sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
