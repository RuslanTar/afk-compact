# tests/windows/probes/lib/log-hook.ps1: the probe kit's logger for Windows PowerShell 5.1 (helper
# port probe kit; tests/windows/probes/PROBES.md says which probe reads which line).
#
# Who starts it: the probe plugins' hooks (exec form; the "shell": "powershell" form, in process
# and, for the psn entries, as a native child powershell.exe -File with no pipe, H4's shape; and
# the shell form's shps entry through powershell.exe -File) and the probe mod's $.process.run, all
# inside a Claude Code session that run-probes.ps1 started. It starts no shell and no Claude
# Code; with a hold it starts ping.exe alone (allow.json).
#
# Usage: log-hook.ps1 <label> <event> [hold seconds | t<seconds>] [word ...]
#   Writes <PROBE_OUT>\hooks\<label>-<event>-<pid>.txt (no PROBE_OUT: under TEMP, in
#   winprobe-hooks, which run-probes.ps1 copies into PROBE_OUT\hooks-fallback), of name=value
#   lines, and beside it <label>-<event>-<pid>.stdin, the first 4 KiB of stdin as read (P-W3; raw,
#   so the kit's masker reads the profile path in it as in any file; no file when stdin is empty).
#   The head comes first, in one write: its argv, cwd, chosen environment variables (each path's
#   mask-proof shape too, below), its pid and start times (P-W4: how long PowerShell took before
#   this line ran); then stdin_bytes; then its parent chain (P-W6: pid, name, creation time and
#   command line; its own command line whole, as Claude Code built it, the others cut at 400
#   characters), one line at a time, so a logger ended early still leaves its head. With a hold
#   over 0 (P-W9) it writes the head, starts ping.exe for hold + 1 seconds as its child through
#   ShellExecute (so the child inherits none of the hook's handles: no pipe of the hook stays open
#   through it), then writes a tick line each second of the hold and hold_end at its end: the last
#   tick says when a logger was ended, and a file with no hold_end line is a logger ended before
#   its hold was up. It exits 0 and writes nothing to stdout or stderr: a hook's stdout is how a
#   hook approves a tool call or stops a session, so structure_test.py holds every statement here
#   to forms that write nothing (assignments, | Out-Null, [void], Set-Content, Add-Content,
#   New-Item | Out-Null, Start-Sleep, control keywords and exit 0), and every write to the exact
#   lines allow.json lists.
#
# With t<seconds> (1 to 99) in place of a hold (the SessionEnd timing probes: is a SessionEnd hook
# cut at a cap from its spawn or when Claude Code exits?) it writes a short head first (label,
# event, form, pid, t_body, t_process), then a tick line every 0.5 s for that long and timed_end
# at its end, and exits 0: it reads no stdin and walks no chain, so the ticks start at once.
#
# The parent chain (P-W6) gives each process's image (exe=, Win32_Process.ExecutablePath: which
# powershell.exe a sib or an extensionless form started) and stops at a parent created after its
# child (parentN=<pid> reused: Windows reuses a pid whose process has ended, so a later process
# under that pid is no parent; a walk once went on through a conhost.exe that way). Its last lines
# say whether this process has a console of its own: children= (the processes it started, a
# conhost.exe among them meaning Windows made it a console) and own_conhost=, and whether its
# stdout and stderr were redirected.
#
# Environment values are logged for a fixed list of names and for names that hold PLUGIN_ROOT,
# PROJECT_DIR, GIT_BASH or ENTRYPOINT; a name that holds KEY, TOKEN, SECRET or PASSWORD is never
# logged with its value. Every other variable is logged by name alone. HOME, USERPROFILE, TEMP,
# TMP and the plugin-root and project-dir names also get shape_<name> (each letter A or a, each
# digit 9, any other non-ASCII character u, the rest as it is: the kit's masker turns every
# spelling of the profile path into one token, the shape keeps which spelling arrived) and
# same_<name> (against USERPROFILE: yes, case-only, slashes for / against \ or no).

$ErrorActionPreference = 'Continue'
$t0 = Get-Date
$label = 'unlabelled'
$evt = 'none'
$hold = 0
if ($args.Count -gt 0) { $label = [string]$args[0] }
if ($args.Count -gt 1) { $evt = [string]$args[1] }
$timed = 0
if ($args.Count -gt 2 -and [string]$args[2] -match '^[0-9]{1,4}$') { $hold = [int]$args[2] }
if ($args.Count -gt 2 -and [string]$args[2] -match '^t([1-9][0-9]?)$') { $timed = [int]$Matches[1] }

if ($env:PROBE_OUT) {
    $dir = Join-Path $env:PROBE_OUT 'hooks'
} else {
    $dir = Join-Path $env:TEMP 'winprobe-hooks'
}
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$name = ('{0}-{1}-{2}' -f $label, $evt, $PID) -replace '[^A-Za-z0-9_.-]', '_'
$file = Join-Path $dir ($name + '.txt')
$raw = Join-Path $dir ($name + '.stdin')

# the SessionEnd timing probes: a short head, then a tick every 0.5 s, before anything slow
if ($timed -gt 0) {
    $head = New-Object System.Collections.Generic.List[string]
    [void]$head.Add('label=' + $label)
    [void]$head.Add('event=' + $evt)
    [void]$head.Add('form=powershell')
    [void]$head.Add('pid=' + $PID)
    [void]$head.Add('t_body=' + $t0.ToString('o'))
    try {
        [void]$head.Add('t_process=' + (Get-Process -Id $PID).StartTime.ToString('o'))
    } catch {
        [void]$head.Add('t_process=error ' + $_.Exception.Message)
    }
    [void]$head.Add('timed_s=' + $timed)
    Set-Content -Path $file -Value $head -Encoding UTF8
    for ($k = 1; $k -le 2 * $timed; $k++) {
        Start-Sleep -Milliseconds 500
        Add-Content -Path $file -Value ('tick=' + ($k / 2) + ' ' + (Get-Date).ToString('o')) -Encoding UTF8
    }
    Add-Content -Path $file -Value ('timed_end=' + (Get-Date).ToString('o')) -Encoding UTF8
    exit 0
}

$lines = New-Object System.Collections.Generic.List[string]
[void]$lines.Add('label=' + $label)
[void]$lines.Add('event=' + $evt)
[void]$lines.Add('form=powershell')
[void]$lines.Add('pid=' + $PID)
[void]$lines.Add('ps_version=' + $PSVersionTable.PSVersion)
[void]$lines.Add('ps_edition=' + $PSVersionTable.PSEdition)
[void]$lines.Add('language_mode=' + $ExecutionContext.SessionState.LanguageMode)
[void]$lines.Add('t_body=' + $t0.ToString('o'))
try {
    $me = Get-Process -Id $PID
    [void]$lines.Add('t_process=' + $me.StartTime.ToString('o'))
    [void]$lines.Add('startup_ms=' + [int]($t0 - $me.StartTime).TotalMilliseconds)
} catch {
    [void]$lines.Add('t_process=error ' + $_.Exception.Message)
}
for ($k = 0; $k -lt $args.Count; $k++) {
    [void]$lines.Add(('argv{0}={1}' -f $k, $args[$k]))
}
[void]$lines.Add('cwd=' + (Get-Location).ProviderPath)
[void]$lines.Add('cwd_process=' + [Environment]::CurrentDirectory)
[void]$lines.Add('execution_policy=' + (Get-ExecutionPolicy))

$fixed = @('HOME', 'USERPROFILE', 'TEMP', 'TMP', 'OS', 'PATH', 'PATHEXT', 'ComSpec', 'SystemRoot', 'MSYSTEM', 'SHELL', 'PROBE_OUT', 'PROBE_VARIANT', 'PROCESSOR_ARCHITECTURE')
$secret = 'KEY|TOKEN|SECRET|PASSWORD|CREDENTIAL'
$pick = 'PLUGIN_ROOT|PROJECT_DIR|GIT_BASH|ENTRYPOINT'
$shaped = '^(HOME|USERPROFILE|TEMP|TMP|.+_PLUGIN_ROOT|.+_PROJECT_DIR)$'
$up = [string]$env:USERPROFILE
foreach ($v in Get-ChildItem -Path Env: | Sort-Object Name) {
    if ($v.Name -match $secret) {
        [void]$lines.Add('env_name=' + $v.Name)
    } elseif (($fixed -contains $v.Name) -or ($v.Name -match $pick)) {
        [void]$lines.Add(('env_{0}={1}' -f $v.Name, $v.Value))
        if ($v.Name -match $shaped) {
            $s = [string]$v.Value
            $same = 'no'
            if ($s -ceq $up) { $same = 'yes' } elseif ($s -eq $up) { $same = 'case-only' } elseif ($s.Replace('/', '\') -eq $up.Replace('/', '\')) { $same = 'slashes' }
            $shape = ((($s -creplace '[A-Z]', 'A') -creplace '[a-z]', 'a') -replace '[0-9]', '9') -replace '[^\x00-\x7f]', 'u'
            [void]$lines.Add(('shape_{0}={1}' -f $v.Name, $shape))
            [void]$lines.Add(('same_{0}={1}' -f $v.Name, $same))
        }
    } else {
        [void]$lines.Add('env_name=' + $v.Name)
    }
}

# P-W9 first: a hold writes what it is and what it started before anything slow, so a hook that
# is ended at its timeout still leaves its pids behind
if ($hold -gt 0) {
    [void]$lines.Add('hold_s=' + $hold)
    Set-Content -Path $file -Value $lines -Encoding UTF8
    try {
        # ShellExecute (no -NoNewWindow, no redirection): the child inherits no handle of this
        # process, so it holds none of the hook's pipes, and it is still this process's child
        $child = Start-Process -FilePath 'ping.exe' -ArgumentList @('-n', [string]($hold + 1), '127.0.0.1') -WindowStyle Hidden -PassThru
        Add-Content -Path $file -Value ('child_pid=' + $child.Id) -Encoding UTF8
    } catch {
        Add-Content -Path $file -Value ('child_pid=error ' + $_.Exception.Message) -Encoding UTF8
    }
    for ($k = 1; $k -le $hold; $k++) {
        Start-Sleep -Seconds 1
        Add-Content -Path $file -Value ('tick=' + $k + ' ' + (Get-Date).ToString('o')) -Encoding UTF8
    }
    Add-Content -Path $file -Value ('hold_end=' + (Get-Date).ToString('o')) -Encoding UTF8
    exit 0
}

# the head first, so a logger ended early (SessionEnd at exit, a timeout) still leaves it
Set-Content -Path $file -Value $lines -Encoding UTF8

$got = 'not redirected'
try {
    if ([Console]::IsInputRedirected) {
        $in = [Console]::OpenStandardInput()
        $buf = New-Object byte[] 4096
        $n = 0
        while ($n -lt 4096) {
            $m = $in.Read($buf, $n, 4096 - $n)
            if ($m -le 0) { break }
            $n += $m
        }
        if ($n -gt 0) {
            $bytes = New-Object byte[] $n
            [void][Array]::Copy($buf, $bytes, $n)
            [void][IO.File]::WriteAllBytes($raw, $bytes)
        }
        $got = [string]$n
    }
} catch {
    $got = 'error ' + $_.Exception.Message
}
Add-Content -Path $file -Value ('stdin_bytes=' + $got) -Encoding UTF8

# P-W6: the chain; parent0 is this process, the one Claude Code (or the shell it used) started,
# so its command line is kept whole (Windows' own limit, 32767 characters): with an exec-form
# hook it is the only record of how Claude Code turned args into a Windows command line (P-W3).
# Each line names the process's image (exe=); a parent created after its child is a reused pid,
# not the parent, and ends the walk
$id = $PID
$prev = $null
for ($k = 0; $k -lt 12; $k++) {
    $p = Get-CimInstance -ClassName Win32_Process -Filter ('ProcessId=' + $id) -ErrorAction SilentlyContinue
    if (-not $p) {
        Add-Content -Path $file -Value ('parent{0}={1} gone' -f $k, $id) -Encoding UTF8
        break
    }
    $made = '-'
    if ($p.CreationDate) { $made = ([datetime]$p.CreationDate).ToString('o') }
    if ($prev -and $p.CreationDate -and ([datetime]$p.CreationDate) -gt $prev) {
        Add-Content -Path $file -Value ('parent{0}={1} reused {2} created={3}' -f $k, $p.ProcessId, $p.Name, $made) -Encoding UTF8
        break
    }
    $exe = [string]$p.ExecutablePath
    if (-not $exe) { $exe = '-' }
    $cl = [string]$p.CommandLine
    if ($k -gt 0 -and $cl.Length -gt 400) { $cl = $cl.Substring(0, 400) + ' [cut]' }
    Add-Content -Path $file -Value ('parent{0}={1} {2} created={3} exe={4} {5}' -f $k, $p.ProcessId, $p.Name, $made, $exe, $cl) -Encoding UTF8
    $prev = $null
    if ($p.CreationDate) { $prev = [datetime]$p.CreationDate }
    if (-not $p.ParentProcessId -or $p.ParentProcessId -eq $id) { break }
    $id = $p.ParentProcessId
}

# a console of its own: Windows starts a conhost.exe as the child of a console program that got
# no console from its parent (one was seen 2-3 ms after hook powershell processes)
$kids = @(Get-CimInstance -ClassName Win32_Process -Filter ('ParentProcessId=' + $PID) -ErrorAction SilentlyContinue | ForEach-Object { '{0} {1} created={2}' -f $_.ProcessId, $_.Name, ([datetime]$_.CreationDate).ToString('o') })
Add-Content -Path $file -Value ('children=' + ($kids -join '; ')) -Encoding UTF8
Add-Content -Path $file -Value ('own_conhost=' + [bool]($kids -match ' conhost\.exe ')) -Encoding UTF8
Add-Content -Path $file -Value ('stdout_redirected=' + [Console]::IsOutputRedirected + ' stderr_redirected=' + [Console]::IsErrorRedirected) -Encoding UTF8
Add-Content -Path $file -Value ('t_done=' + (Get-Date).ToString('o')) -Encoding UTF8
exit 0
