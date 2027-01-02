"""Throwaway: the account's home and the folder name under Git Bash on a real Windows, as Claude Code starts the
helper: from a native program. probe.py TITLE [native exe]. Runs on GitHub's machine only (it writes this account's
~/.claude/settings.json there)."""
import json, os, re, shutil, subprocess, sys
assert os.environ.get("GITHUB_ACTIONS") == "true" or os.environ.get("WINPERL_USER") == "1"
BASH = "C:/Program Files/Git/bin/bash.exe"
PLUGIN = (os.environ.get("WINPERL_PLUGIN") or os.path.abspath("plugin")).replace("\\", "/")
STORE = PLUGIN + "/scripts/afk-compact-store"
PROFILE = os.path.expandvars("%SystemDrive%") + "\\Users\\" + os.path.basename(os.environ["USERPROFILE"])
EVIL = os.environ.get("WINPERL_TMP", "C:\\wp") + "\\evil"
T = os.environ.get("WINPERL_TMP", "C:\\wp")
DROP = ("CLAUDE", "STORE", "XDG", "HOME", "USERPROFILE", "MSYS")
OPT = {"pluginConfigs": {"afk-compact@m": {"options": {"relaunch_auto": "shadow", "restart_on_update": "on"}}}}


def env(**kw):
    e = {k: v for k, v in os.environ.items() if not k.upper().startswith(DROP)}
    e.update({"HOMEDRIVE": PROFILE[:2], "HOMEPATH": PROFILE[2:], "USERPROFILE": PROFILE})
    for k, v in kw.items():
        if v is None:
            e.pop(k, None)
        else:
            e[k] = v
    return e


def run(argv, e, text=None):
    p = subprocess.run(argv, env=e, input=text, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=180)
    return p.returncode, p.stdout, p.stderr


def settings(home):
    d = os.path.join(home, ".claude")
    os.makedirs(d, exist_ok=True)
    with open(os.path.join(d, "settings.json"), "w", encoding="utf-8", newline="\n") as f:
        json.dump(OPT, f)


INC = r"""BEGIN { unshift @INC, "$ENV{WP}/helper/lib" } use util; use Time::HiRes; require "settings.pm"; my $t = Time::HiRes::time(); my @p = getpwuid($<); my $a = Time::HiRes::time();
my $h = settings::account_home(); my $b = Time::HiRes::time(); my $n = 0; for (1 .. 50) { settings::account_home() } my $c = Time::HiRes::time();
printf "  account_home %s  (first getpwuid %.2f ms, account_home %.2f ms, then %.2f ms each)  comment %s  database home %s  HOME %s\n", $h // '(none)', ($a-$t)*1000, ($b-$a)*1000, ($c-$b)*20, $p[6], $p[7], $ENV{HOME} // '(none)';"""

os.makedirs(T, exist_ok=True)
settings(PROFILE)
settings(EVIL)
print("=====", sys.argv[1], "| profile", PROFILE, "| user", os.environ.get("USERNAME"))
ways = [
    ("as Claude Code starts it: no HOME", dict(HOME=None)),
    ("HOME is the profile", dict(HOME=PROFILE)),
    ("HOME is the profile, /c/ form", dict(HOME="/" + PROFILE[0].lower() + PROFILE[2:].replace("\\", "/"))),
    ("HOME is the profile in capitals", dict(HOME=PROFILE.upper())),
    ("foreign HOME", dict(HOME=EVIL)),
    ("foreign HOME, HOMEDRIVE, HOMEPATH and USERPROFILE", dict(HOME=EVIL, HOMEDRIVE=EVIL[:2], HOMEPATH=EVIL[2:], USERPROFILE=EVIL)),
    ("no HOME, foreign USERPROFILE and HOMEPATH", dict(HOME=None, HOMEDRIVE=EVIL[:2], HOMEPATH=EVIL[2:], USERPROFILE=EVIL)),
    ("foreign HOME, other USERNAME, USERDOMAIN, LANG=C", dict(HOME=EVIL, USERNAME="x", USERDOMAIN="y", LANG="C", LC_ALL="C")),
    ("HOME is the profile, LC_ALL=C", dict(HOME=PROFILE, LANG="C", LC_ALL="C")),
    ("foreign CLAUDE_CONFIG_DIR", dict(HOME=PROFILE, CLAUDE_CONFIG_DIR=EVIL.replace("\\", "/") + "/.claude")),
]
for name, kw in ways:
    e = env(**kw)
    print("--", name)
    r = run([BASH, "-c", 'WP=$(cygpath -u "$WP"); export WP; exec /usr/bin/perl -e "$1"', "x", INC], dict(e, WP=PLUGIN))
    print(r[1].rstrip("\n") or r)
    r = run([BASH, STORE, "settings", "show", "--json"], e)
    try:
        j = json.loads(r[1])
        s = j["settings"]
        print("  settings show: config_dir_foreign", j["config_dir_foreign"], "| write_refused", j.get("write_refused"), "|", "; ".join("%s %s (%s)" % (k, s[k]["value"], s[k]["source"]) for k in ("relaunch_auto", "restart_on_update")))
    except Exception as x:
        print("  settings show:", r[0], r[1][:400], r[2][:400], x)
    sys.stdout.flush()

print("== the summary of a folder in no repository")
SID = "11111111-2222-4333-8444-5555555555"
body = "<summary>\n# LAB-1\n## Resume here\nStatus: active\n</summary>\n"
frm = os.path.join(T, "summary.md")
with open(frm, "w", encoding="utf-8", newline="\n") as f:
    f.write(body)
state = os.path.join(T, "home%d" % (os.getpid()))
n = 0
helpers = [("perl", [BASH, STORE], {})]
if len(sys.argv) > 2:
    helpers.append(("native", [sys.argv[2]], {"STORE_PLUGIN_ROOT": PLUGIN}))
for who, argv, more in helpers:
    for cwd in (T + "\\notes", (T + "\\notes").replace("\\", "/") + "/", T + "\\B\u00fcro Notizen", PROFILE + "\\AppData\\Local\\Temp", os.environ["ProgramFiles"] + "\\Git", "C:\\"):
        n += 1
        sid = SID + "%02d" % n
        if not cwd.startswith(("C:\\Prog", PROFILE)) and len(cwd) > 3:
            os.makedirs(cwd, exist_ok=True)
        h = state + "-" + who
        os.makedirs(h, exist_ok=True)
        e = env(HOME=h, USERPROFILE=h, **more)
        r = run(argv + ["save-copy", "--sid", sid, "--nonce", "a%dc0000%d" % (n % 10, n % 10), "--from", frm.replace("\\", "/"), "--writer", "mod", "--scope", "main", "--cwd", cwd], e)
        rows = []
        made = []
        for top, ds, fs in os.walk(h):
            for x in fs:
                p = os.path.join(top, x)
                if x.endswith(".jsonl") and sid in p:
                    rows += [json.loads(l).get("result") for l in open(p, encoding="utf-8") if '"ev":"copy"' in l]
                if x.endswith(".md") and os.sep + "compact" + os.sep in p and ("_" + sid[:8]) in x and sid in open(p, encoding="utf-8").read():
                    made.append(os.path.relpath(p, h))
        print("  %-6s %-45s exit %s copy %s -> %s | %s" % (who, cwd, r[0], rows, made or "(no file)", (r[1] + r[2]).strip().replace("\n", " / ")[-160:]))
        sys.stdout.flush()
