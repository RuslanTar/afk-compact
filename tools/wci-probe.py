"""Throwaway probe: runs a few calls on Windows and prints what they left."""
import glob, os, subprocess, sys, tempfile
sys.path.insert(0, "tools/lib")
import win_owner
win_owner.own_new_files()
EXE = "plugin/scripts/native/store-windows-amd64.exe"


def show(root):
    for d, _, fs in os.walk(root):
        if "plugin" in d.split(os.sep) or ".git" in d:
            continue
        for f in fs:
            p = os.path.join(d, f)
            print("FILE", p, os.path.getsize(p))
            if f.endswith((".jsonl", ".json", ".md", ".lock", "last-stop", "dbg.txt")) and os.path.getsize(p) < 60000:
                print(open(p, encoding="utf-8", errors="replace").read()[:3000])


def run(argv):
    t = tempfile.mkdtemp(prefix="probe-")
    r = subprocess.run([sys.executable, "-B"] + argv, env=dict(os.environ, TEMP=t, TMP=t), capture_output=True, text=True,
                       encoding="utf-8", errors="replace")
    print("$", argv, r.returncode)
    print(r.stdout[-6000:], r.stderr[-6000:], flush=True)
    show(t)


run(["tools/native-pc-check", "--helper", EXE, "--only", "^save-copy$|^session-gone$", "--keep"])
for sc in ("w-fs-2-replace-while-open", "lock-holder-killed", "pf-begin-pin-lock-held", "w-fs-7-devices"):
    run(["tools/helper-replay", "--scenarios", "tests/scenarios/" + sc + ".json", "--helper",
         "cmd=$PLUGIN/scripts/native/store-windows-amd64.exe", "--helper-kind", "native", "--keep", "-v"])
