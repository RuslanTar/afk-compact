"""Throwaway: who can move the home that Git Bash's user database gives? Runs after probe.py's setup (GitHub only)."""
import os
import sys
here = os.path.dirname(os.path.abspath(__file__))
exec(open(os.path.join(here, "probe.py"), encoding="utf-8").read().split("os.makedirs(T, exist_ok=True)")[0])
settings(PROFILE)
settings(EVIL)
show = os.path.join(T, "show.sh")
with open(show, "w", newline="\n") as f:
    f.write("perl -e 'print \"database home \", (getpwuid($<))[7], \"  HOME $ENV{HOME}\\n\"'\n\"$ST\" settings show --json\n")
hop = os.path.join(T, "hop.py")
with open(hop, "w") as f:
    f.write("import subprocess, sys\nsys.exit(subprocess.call([%r, %r]))\n" % (BASH, show))
e = env(HOME=PROFILE, EV=EVIL.replace("\\", "/"), ST=STORE, SH=show.replace("\\", "/"), HOP=hop, PYEXE=sys.executable.replace("\\", "/"))
print("===== chain,", sys.argv[1])
for name, argv in (
    ("a native program starts bash with the profile's HOME", [BASH, show]),
    ("in that bash: HOME=other, then the helper", [BASH, "-c", 'HOME=$(cygpath -u "$EV") bash "$SH"']),
    ("in that bash: HOME=other, a native program, bash, then the helper", [BASH, "-c", 'HOME=$(cygpath -u "$EV") "$PYEXE" "$HOP"']),
):
    r = run(argv, e)
    i = r[1].find("{")
    try:
        j = json.loads(r[1][i:])
        s = j["settings"]["relaunch_auto"]
        print("--", name, "\n  ", r[1][:i].strip(), "| config_dir_foreign", j["config_dir_foreign"], "| relaunch_auto", s["value"], "(%s)" % s["source"])
    except Exception as x:
        print("--", name, r[0], r[1][:500], r[2][:500], x)
    sys.stdout.flush()
