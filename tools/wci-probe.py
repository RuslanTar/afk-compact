"""Throwaway probe: which reason `risk` gives for a read in the work tree on Windows, by where the repository lies."""
import os, subprocess, sys
sys.path.insert(0, "tools/lib")
import win_owner
win_owner.own_new_files()
GIT = "C:/gitbash/usr/bin/"
PLUGIN = os.path.abspath("plugin").replace("\\", "/")
EXE = PLUGIN + "/scripts/native/store-windows-amd64.exe"
SID = "11111111-2222-4333-8444-555555555555"
os.makedirs("C:/t", exist_ok=True)


def run(argv, cwd=None, **env):
    e = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "STORE", "XDG"))}
    e.update(HOME=home, USERPROFILE=home, TEMP="C:\\t", TMP="C:\\t", STORE_PLUGIN_ROOT=PLUGIN, PATH=GIT.replace("/", "\\") + ";" + e["PATH"], **env)
    p = subprocess.run(argv, env=e, cwd=cwd, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=120)
    return (p.returncode, (p.stdout + p.stderr).strip())


for base, label in (("C:/t/x", "below the folder that Git Bash calls /tmp"), ("C:/other/x", "elsewhere")):
    home = base + "/home"
    repo = base + "/repo"
    os.makedirs(home)
    os.makedirs(repo + "/src")
    for n, v in (("repo/src/app.rb", "x = 1\n"), ("inside.txt", "cat src/app.rb"), ("none.txt", "cat C:/Users/me/notes.txt")):
        with open(base + "/" + n, "w", newline="") as f:
            f.write(v)
    for a in (["init", "-q"], ["add", "."], ["-c", "user.name=a", "-c", "user.email=a@b", "commit", "-qm", "seed"]):
        run(["git"] + a, cwd=repo)
    print("==", label)
    c = "/c" + repo[2:]
    print("git's toplevel", run(["git", "rev-parse", "--show-toplevel"], cwd=repo))
    for p in (c, "/tmp" + repo[4:]) if base.startswith("C:/t/") else (c,):
        print("perl", p, run([GIT + "perl.exe", "-I" + PLUGIN + "/helper/lib", "-MCwd", "-Mutil", "-e",
                              'print "abs_path ", Cwd::abs_path($ARGV[0]), " ; posix_form of the toplevel ", util::posix_form($ARGV[1])', p, repo]))
        f = p[:-len("repo")] + "inside.txt"
        print("   perl risk --cwd so:", run([GIT + "sh.exe", PLUGIN + "/scripts/afk-compact-store", "risk", "--cmd-file", f, "--cwd", p], STORE_HELPER="perl"))
    for w in (repo, repo.replace("/", "\\")):
        print("native risk --cwd", w, run([EXE, "risk", "--cmd-file", base + "/inside.txt", "--cwd", w]))
    print("native risk in it, no --cwd", run([EXE, "risk", "--cmd-file", base + "/inside.txt"], cwd=repo))
    sys.stdout.flush()
