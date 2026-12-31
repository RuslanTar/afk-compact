# tests/windows/kit/stand-in.py: stands for Claude Code in tools/native-pc-check. It prints its pid,
# then runs each call its input names (one JSON line each) as its own child and answers with a JSON line.
# It ends when its input closes.
import base64, json, os, subprocess, sys
print(json.dumps({"pid": os.getpid()}), flush=True)
for line in sys.stdin:
    q = json.loads(line)
    try:
        r = subprocess.run(q["argv"], input=base64.b64decode(q["stdin"]), env=q["env"], cwd=q["cwd"], capture_output=True,
                           timeout=q["limit"])
        a = {"rc": r.returncode, "out": base64.b64encode(r.stdout).decode(), "err": base64.b64encode(r.stderr).decode()}
    except Exception as e:
        a = {"why": "{}: {}".format(type(e).__name__, e)}
    print(json.dumps(a), flush=True)
