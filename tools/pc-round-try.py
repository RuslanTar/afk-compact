"""pc-round-try.py DIR OUT: on GitHub's Windows machine, DIR\\round.ps1 as the PC's runner starts it. An account of its
own that is no administrator, Windows PowerShell 5.1 with -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass
-File, the runner's short list of variables, stdout and stderr in one file. First a run that is ended by force once the
kit has printed two steps (what a cancel does), then the whole round over the folder the first one left.
The zip is served from DIR\\pub at https://localhost with a certificate made for this machine. Exit: the round's."""
import http.server
import os
import secrets
import ssl
import subprocess
import sys
import threading
import time

D, OUT = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
SYS = os.environ["SystemRoot"]
PS5 = SYS + "\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
USER, PW = "roundtry", "Aa1!" + secrets.token_hex(12)


def ps(text, **k):
    r = subprocess.run(["pwsh", "-NoProfile", "-Command", "$ErrorActionPreference='Stop'; " + text], capture_output=True, text=True, **k)
    if r.returncode:
        sys.exit("FAILED {}: {}{}".format(text[:80], r.stdout[-800:], r.stderr[-1500:]))
    return r.stdout.strip()


def serve():
    ps("$c = New-SelfSignedCertificate -DnsName localhost -CertStoreLocation Cert:\\LocalMachine\\My -KeyExportPolicy Exportable; "
       "$p = ConvertTo-SecureString x -AsPlainText -Force; Export-PfxCertificate -Cert $c -FilePath " + D + "\\c.pfx -Password $p | Out-Null; "
       "Export-Certificate -Cert $c -FilePath " + D + "\\c.cer | Out-Null; Import-Certificate " + D + "\\c.cer -CertStoreLocation Cert:\\LocalMachine\\Root | Out-Null")
    openssl = os.environ["ProgramFiles"] + "\\Git\\usr\\bin\\openssl.exe"
    subprocess.run([openssl, "pkcs12", "-in", D + "\\c.pfx", "-passin", "pass:x", "-nodes", "-out", D + "\\c.pem"], check=True)

    class H(http.server.SimpleHTTPRequestHandler):
        def __init__(self, *a, **k):
            super().__init__(*a, directory=D + "\\pub", **k)
    s = http.server.ThreadingHTTPServer(("", 443), H)
    ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    ctx.load_cert_chain(D + "\\c.pem")
    s.socket = ctx.wrap_socket(s.socket, server_side=True)
    threading.Thread(target=s.serve_forever, daemon=True).start()


INNER = r'''
$me = [Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()
$w = Join-Path $env:PUBLIC ('round-work-' + $PID); New-Item -ItemType Directory "$w\tmp" | Out-Null
$i = New-Object Diagnostics.ProcessStartInfo
$i.FileName = "$env:SystemRoot\System32\cmd.exe"
$i.Arguments = '/d /c "' + "$env:SystemRoot\System32\WindowsPowerShell\v1.0\powershell.exe" + ' -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File @D@\round.ps1 <nul >@D@\o\@N@.txt 2>&1"'
$i.UseShellExecute = $false; $i.CreateNoWindow = $true; $i.WorkingDirectory = $w
$i.EnvironmentVariables.Clear()
$s = $env:SystemRoot
$e = @{ SystemRoot = $s; windir = $s; ComSpec = "$s\System32\cmd.exe"; PATHEXT = '.COM;.EXE;.BAT;.CMD'; TEMP = "$w\tmp"; TMP = "$w\tmp"
  PATH = "$s\System32;$s;$s\System32\Wbem;$s\System32\WindowsPowerShell\v1.0"; PSModulePath = "$s\System32\WindowsPowerShell\v1.0\Modules"; __COMPAT_LAYER = 'RunAsInvoker'
  PROCESSOR_ARCHITECTURE = 'AMD64'; NUMBER_OF_PROCESSORS = $env:NUMBER_OF_PROCESSORS; OS = 'Windows_NT'; USERNAME = [Environment]::UserName
  USERPROFILE = [Environment]::GetFolderPath('UserProfile'); APPDATA = [Environment]::GetFolderPath('ApplicationData'); LOCALAPPDATA = [Environment]::GetFolderPath('LocalApplicationData') }
foreach ($k in $e.Keys) { $i.EnvironmentVariables[$k] = [string]$e[$k] }
$p = [Diagnostics.Process]::Start($i); $p.PriorityClass = 'BelowNormal'
[IO.File]::WriteAllText('@D@\o\@N@.pid', "$($p.Id) admin=$($me.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator))")
$p.WaitForExit(); [IO.File]::WriteAllText('@D@\o\@N@.rc', "$($p.ExitCode)")
Remove-Item -Recurse -Force $w -ErrorAction SilentlyContinue
'''


def read(p):
    try:
        with open(p, encoding="utf-8", errors="replace") as f:
            return f.read()
    except OSError:
        return ""


def start(n):
    with open("{}\\{}.ps1".format(D, n), "w") as f:
        f.write(INNER.replace("@D@", D).replace("@N@", n))
    ps("$c = New-Object Management.Automation.PSCredential('{}', (ConvertTo-SecureString '{}' -AsPlainText -Force)); "
       "Start-Process -FilePath {} -Credential $c -LoadUserProfile -WorkingDirectory {} -WindowStyle Hidden "
       "-ArgumentList '-NoProfile -ExecutionPolicy Bypass -File {}\\{}.ps1'".format(USER, PW, PS5, D, D, n))
    for _ in range(60):
        if read("{}\\o\\{}.pid".format(D, n)):
            break
        time.sleep(1)
    print("{}: pid and account: {}".format(n, read("{}\\o\\{}.pid".format(D, n)) or "did not start"), flush=True)


def left():
    return ps("Get-CimInstance Win32_Process | Where-Object { (Invoke-CimMethod $_ GetOwner).User -eq '" + USER + "' } | "
              "ForEach-Object { \"$($_.ProcessId) $($_.Name) $($_.CommandLine)\" }")


os.makedirs(D + "\\o", exist_ok=True)
ps("New-LocalUser {0} -Password (ConvertTo-SecureString '{1}' -AsPlainText -Force) | Out-Null; Add-LocalGroupMember Users {0} -ErrorAction SilentlyContinue; "
   "icacls {2} /grant '{0}:(OI)(CI)M' | Out-Null".format(USER, PW, D))
serve()
start("cut")
t = time.time()
while read(D + "\\o\\cut.txt").count("PC-ROUND STEP-END") < 2 and time.time() - t < 600 and not read(D + "\\o\\cut.rc"):
    time.sleep(1)
time.sleep(3)
pid = (read(D + "\\o\\cut.pid") or "0").split()[0]
subprocess.run(["taskkill", "/T", "/F", "/PID", pid], stdout=subprocess.DEVNULL)
print("cut after {} s; the folder stays: {}".format(int(time.time() - t), os.path.isdir("C:\\afk-port-round")), flush=True)
time.sleep(5)
start("whole")
t, at = time.time(), 0
while not read(D + "\\o\\whole.rc") and time.time() - t < 100 * 60:
    time.sleep(5)
    text = read(D + "\\o\\whole.txt")
    for ln in text[at:].splitlines():
        if ln.startswith("PC-ROUND ROW") or ln and not ln.startswith("PC-ROUND") and len(ln) != 100 and " " in ln:
            print("{:>5} s  {}".format(int(time.time() - t), ln[:300]), flush=True)
    at = len(text)
rc = read(D + "\\o\\whole.rc") or "no end"
print("the round ended with {} after {} s; its folder stays: {}".format(rc, int(time.time() - t), os.path.isdir("C:\\afk-port-round")), flush=True)
time.sleep(5)
print("programs of its account still running:\n" + (left() or "none"), flush=True)
print("left in its home:\n" + ps("Get-ChildItem -Force C:\\Users\\" + USER + "*, C:\\Users\\Public | Where-Object { $_.LastWriteTime -gt (Get-Date).AddHours(-3) } | ForEach-Object { $_.FullName }"), flush=True)
for n in ("cut", "whole"):
    text = read("{}\\o\\{}.txt".format(D, n))
    with open("{}\\{}.txt".format(OUT, n), "w", encoding="utf-8", newline="") as f:
        f.write(text)
sys.exit(0 if rc == "0" else 1)
