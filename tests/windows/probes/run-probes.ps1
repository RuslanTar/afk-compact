# tests/windows/probes/run-probes.ps1: the probe kit's driver (helper port probe kit), for probes
# P-W1b to P-W10 (plan section 6A; section 6B row 4 and row 5 partly). tests/windows/probes/PROBES.md
# says what each probe asks, which session or step answers it and which output file holds the answer.
#
# Who runs it: the Windows PC kit's step probes (tests/windows/kit/steps.json, only with
# run.cmd -Probes: owner step O-9 in tests/windows/WINDOWS-PC-RUNBOOK.md), once per variant, and
# .github/workflows/windows.yml's probes job. Windows PowerShell 5.1 or PowerShell 7.
#
# Its contract (the kit step and windows.yml set these):
#   PROBE_MODEL, PROBE_EFFORT, PROBE_MAX_TURNS  every Claude Code session's model, effort and turn
#                    cap, given on each call line as they are (tools/windows-kit --check PROBES
#                    holds each call to that; this script reads them nowhere else)
#   PROBE_OUT        this variant's output folder (made if missing; read as an absolute path)
#   PROBE_VARIANT    git-bash or no-git-bash; windows.yml sets GIT_BASH (present or hidden) instead
#   PROBE_BASH_TOOL  yes: the tester opts in to the bash-tool session (git-bash variant only); any
#                    other value or none: that session is NOT RUN and spends no tokens
# No session runs unless the three bound values are all set under their exact names (the kit
# step and windows.yml refuse to start without them too), the turn cap is 1 to 99, and every
# PROBE_* value but PROBE_OUT is a plain word (letters, digits and . _ : [ ] -, 1 to 80 of them,
# not starting with -): a blank, a quote or one of cmd.exe's characters in a value would be split
# again on its way to claude (Windows PowerShell 5.1 does not escape a " in a value), and Windows
# PowerShell 5.1 drops an unset value from a call, so the next flag would take its place. This
# guard names no bound value (it matches each name in the environment's listing whole, by a
# pattern: PROBE_MODEX is not PROBE_MODEL), as PROBES allows them on the call lines alone.
#
# What it starts (allow.json, run_probes): Git for Windows' bash and perl (P-W7, git-bash variant
# only), the kit's own Windows programs in kit/bin when the kit carries any (P-W4, P-W10), and the
# installed Claude Code: once as a version check and then one session per row of the session table
# below. Each session loads one probe plugin from this folder with --plugin-dir (no plugin
# install, no settings change: the tester's normal setup) and runs in its own folder
# under PROBE_OUT, which must hold nothing the kit did not put there (work-exec: sib\powershell
# and sib\powershell.exe; the others nothing) right before its session starts, or that session is
# NOT RUN. Sessions per variant: git-bash 3 (exec, forms, bash-tool), no-git-bash 2 (exec, forms),
# so a kit run with both variants starts 5 sessions, each of at most PROBE_MAX_TURNS turns
# (4 sessions without PROBE_BASH_TOOL=yes). The probe plugins' hooks and the probe mod start
# Windows PowerShell (System32's, and the exec session's copy of it in work-exec\sib), Git Bash's
# sh and bash and ping.exe (allow.json); they start no Claude Code.
#
# What it writes, all under PROBE_OUT: facts.txt (the PC's facts, P-W7, P-W10 and the kit/bin
# timings), hooks\ (one .txt file per hook, mod or Bash-tool run of the loggers in lib\, and a
# .stdin file beside it with the stdin it read), hooks-fallback\ (what the loggers wrote during
# this run under TEMP\winprobe-hooks, if PROBE_OUT did not reach them), session-<id>.txt (each
# session's JSON reply), sessions.tsv, work-<id>\ (each session's folder; work-exec\sib holds a
# text file and a copy of powershell.exe for P-W1b; the forms session's folder name ends in two
# non-ASCII letters, for P-W3), transcript-bash-tool.jsonl (that session's transcript, P-W8), pw7\,
# pw8.txt, pw9.txt and summary.txt. What it leaves outside PROBE_OUT: Claude Code records each
# session in its own state as for any session of the tester's install (its history and its
# per-folder project entry); the kit's own writes stay in PROBE_OUT and, if PROBE_OUT does not
# reach a hook, in TEMP\winprobe-hooks (the kit step's TEMP is the kit's own w\t), which this
# script copies into PROBE_OUT but does not remove, and, for the exec session, TEMP\winprobe-d18
# (exec-d18's text file and copy of powershell.exe, P-W1b), which stays too. It exits 1 when PROBE_OUT is unset, when the
# guard above refuses the sessions, when Claude Code does not answer its version check, when a
# session's folder holds what the kit did not put there, or when a session did not end with exit
# code 0; else 0.

$ErrorActionPreference = 'Stop'
$RunStart = Get-Date

if (-not $env:PROBE_OUT) {
    throw 'run-probes.ps1: PROBE_OUT is not set (the probe step and windows.yml set it)'
}
New-Item -ItemType Directory -Force -Path $env:PROBE_OUT | Out-Null
$env:PROBE_OUT = (Resolve-Path -LiteralPath $env:PROBE_OUT).ProviderPath

$Variant = $env:PROBE_VARIANT
if (-not $Variant) {
    if ($env:GIT_BASH -eq 'hidden') {
        $Variant = 'no-git-bash'
    } elseif ($env:GIT_BASH -eq 'present') {
        $Variant = 'git-bash'
    } else {
        $Variant = 'other'
    }
    $env:PROBE_VARIANT = $Variant
}

$HookDir = Join-Path $env:PROBE_OUT 'hooks'
New-Item -ItemType Directory -Force -Path $HookDir | Out-Null
$Facts = Join-Path $env:PROBE_OUT 'facts.txt'
$SessionsTsv = Join-Path $env:PROBE_OUT 'sessions.tsv'
$Pw8 = Join-Path $env:PROBE_OUT 'pw8.txt'
$Pw9 = Join-Path $env:PROBE_OUT 'pw9.txt'
$Summary = Join-Path $env:PROBE_OUT 'summary.txt'
Set-Content -Path $Facts -Value ('run_start=' + $RunStart.ToString('o')) -Encoding UTF8
$Tab = [string][char]9
Set-Content -Path $SessionsTsv -Value (@('id', 'plugin', 'start', 'seconds', 'exit') -join $Tab) -Encoding UTF8
Set-Content -Path $Pw9 -Value 'after_session label pid_kind pid alive process parent_pid parent_alive parent_process' -Encoding UTF8

$Allow = Get-Content -Raw -Path (Join-Path $PSScriptRoot 'allow.json') | ConvertFrom-Json
$Plan = @($Allow.run_probes.sessions.other)
if ($Variant -eq 'git-bash') { $Plan = @($Allow.run_probes.sessions.git_bash_variant) }
if ($Variant -eq 'no-git-bash') { $Plan = @($Allow.run_probes.sessions.no_git_bash_variant) }
$Failed = New-Object System.Collections.Generic.List[string]
$Held = @{}
$FallbackDir = Join-Path $env:TEMP 'winprobe-hooks'
$Pw8Run = $false

function Note([string]$Key, $Value) {
    $text = ($Value | ForEach-Object { [string]$_ }) -join ' | '
    Add-Content -Path $Facts -Value ($Key + '=' + $text) -Encoding UTF8
}

# an error's message with its HRESULT and its inner exception's (a refused lock: 0x80070021,
# ERROR_LOCK_VIOLATION), for W-LOCK-1's split
function Err($E) {
    $inner = '-'
    if ($E.Exception.InnerException) { $inner = '0x{0:X8}' -f $E.Exception.InnerException.HResult }
    return ('{0} (hresult 0x{1:X8}, inner {2})' -f $E.Exception.Message, $E.Exception.HResult, $inner)
}

# the loggers' fallback folder, this run's files only (the folder is shared by both variants and
# by earlier kit runs)
function Get-Fallback([string]$Filter) {
    return @(Get-ChildItem -LiteralPath $FallbackDir -Filter $Filter -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -ge $RunStart })
}

# P-W9: every pid a held logger wrote (its own and its child's), alive or not right after a
# session, with its Windows parent (for sh-hold: the Git Bash process Claude Code started) and
# whether that parent is alive
function Test-Held([string]$After) {
    $files = @(Get-ChildItem -LiteralPath $HookDir -Filter '*hold*.txt' -ErrorAction SilentlyContinue) + (Get-Fallback '*hold*.txt')
    foreach ($f in $files) {
        if ($f.Name -like 'mark-*') { continue }
        $label = $f.BaseName
        foreach ($ln in @(Get-Content -LiteralPath $f.FullName -ErrorAction SilentlyContinue)) {
            if ($ln -match '^(pid|win_pid|child_pid|child_win_pid)=([0-9]+)$') {
                $kind = $Matches[1]
                $num = [int]$Matches[2]
                $p = Get-Process -Id $num -ErrorAction SilentlyContinue
                $alive = 'no'
                $what = '-'
                $pp = '-'
                $ppAlive = '-'
                $ppName = '-'
                if ($p) {
                    $alive = 'yes'
                    $what = $p.ProcessName
                    $Held[[string]$num] = $label
                    $c = Get-CimInstance -ClassName Win32_Process -Filter ('ProcessId=' + $num) -ErrorAction SilentlyContinue
                    if ($c) {
                        $pp = [string]$c.ParentProcessId
                        $q = Get-Process -Id ([int]$c.ParentProcessId) -ErrorAction SilentlyContinue
                        $ppAlive = 'no'
                        if ($q) {
                            $ppAlive = 'yes'
                            $ppName = $q.ProcessName
                        }
                    }
                }
                Add-Content -Path $Pw9 -Value ('{0} {1} {2} {3} {4} {5} {6} {7} {8}' -f $After, $label, $kind, $num, $alive, $what, $pp, $ppAlive, $ppName) -Encoding UTF8
            }
        }
    }
}

# each session's folder is work-<id> under PROBE_OUT; the forms one ends in e-acute and U+4E2D,
# built from their codes (this file stays ASCII), so its hooks' cwd and transcript_path carry
# non-ASCII (P-W3). Right before a session: its folder holds nothing the kit did not put there
# (work-exec: the sib entries; the others nothing), or the session is taken off the plan, NOT RUN
function Test-Work([string]$Id) {
    if ($script:Plan -notcontains $Id) { return }
    $wn = 'work-' + $Id
    if ($Id -eq 'forms') { $wn = $wn + '-' + [char]0x00e9 + [char]0x4e2d }
    $w = Join-Path $env:PROBE_OUT $wn
    New-Item -ItemType Directory -Force -Path $w | Out-Null
    $want = @()
    if ($Id -eq 'exec') { $want = @('sib', 'sib\powershell', 'sib\powershell.exe') }
    $base = (Get-Item -LiteralPath $w).FullName.TrimEnd('\')
    $odd = @(Get-ChildItem -LiteralPath $w -Force -Recurse | ForEach-Object { $_.FullName.Substring($base.Length + 1).Replace('/', '\') } | Where-Object { $want -notcontains $_ })
    Note ('work_' + $Id + '_odd') $odd.Count
    if ($odd.Count -gt 0) {
        Note ('session_' + $Id) ('NOT RUN: its folder holds ' + ($odd -join ', '))
        $Failed.Add($Id + ': its folder holds what the kit did not put there')
        $script:Plan = @($script:Plan | Where-Object { $_ -ne $Id })
    }
}

function Open-Session([string]$Id) {
    $wn = 'work-' + $Id
    if ($Id -eq 'forms') { $wn = $wn + '-' + [char]0x00e9 + [char]0x4e2d }
    $w = Join-Path $env:PROBE_OUT $wn
    New-Item -ItemType Directory -Force -Path $w | Out-Null
    Push-Location -LiteralPath $w
    $script:SessionStart = Get-Date
    Note ('session_' + $Id + '_start') $script:SessionStart.ToString('o')
}

function Close-Session([string]$Id, [string]$Plugin, $Output, $Code) {
    Note ('session_' + $Id + '_end') (Get-Date).ToString('o')
    Pop-Location
    $secs = [int]((Get-Date) - $script:SessionStart).TotalSeconds
    $sf = Join-Path $env:PROBE_OUT ('session-' + $Id + '.txt')
    Set-Content -Path $sf -Value @($Output | ForEach-Object { [string]$_ }) -Encoding UTF8
    Add-Content -Path $SessionsTsv -Value (@($Id, $Plugin, $script:SessionStart.ToString('o'), $secs, $Code) -join $Tab) -Encoding UTF8
    if ($Code -ne 0) { $Failed.Add($Id + ' exit ' + $Code) }
    Test-Held $Id
}

# ---------------------------------------------------------------- facts (no session, no tokens)
Note 'variant' $Variant
Note 'sessions_planned' ($Plan -join ',')
Note 'ps_version' $PSVersionTable.PSVersion
Note 'ps_edition' $PSVersionTable.PSEdition
Note 'os_version' ([Environment]::OSVersion.VersionString)
Note 'arch' $env:PROCESSOR_ARCHITECTURE
Note 'arch_wow' $env:PROCESSOR_ARCHITEW6432
try {
    $cv = Get-ItemProperty -Path 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
    Note 'windows_product' $cv.ProductName
    Note 'windows_edition' $cv.EditionID
    Note 'windows_display_version' $cv.DisplayVersion
    Note 'windows_build' ([string]$cv.CurrentBuild + '.' + [string]$cv.UBR)
} catch {
    Note 'windows_product' ('unread: ' + $_.Exception.Message)
}
Note 'execution_policy' (Get-ExecutionPolicy -List | ForEach-Object { [string]$_.Scope + ':' + [string]$_.ExecutionPolicy })
foreach ($prog in @($Allow.run_probes.native) + @('node', 'sh', 'git')) {
    $c = @(Get-Command $prog -CommandType Application -ErrorAction SilentlyContinue)
    if ($c.Count -gt 0) {
        Note ('program_' + $prog) ($c | ForEach-Object { $_.Source })
    } else {
        Note ('program_' + $prog) 'not on PATH'
    }
}

# P-W10: Smart App Control's state (0 off, 1 on, 2 evaluation), Defender's mode, and every
# antivirus product Windows Security Center knows (which one, if any, would scan the helper)
try {
    $sac = Get-ItemProperty -Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy' -ErrorAction Stop
    Note 'pw10_sac_state' $sac.VerifiedAndReputablePolicyState
} catch {
    Note 'pw10_sac_state' ('unread: ' + $_.Exception.Message)
}
try {
    $mp = Get-MpComputerStatus -ErrorAction Stop
    Note 'pw10_defender_AMRunningMode' $mp.AMRunningMode
    Note 'pw10_defender_AntivirusEnabled' $mp.AntivirusEnabled
    Note 'pw10_defender_RealTimeProtectionEnabled' $mp.RealTimeProtectionEnabled
    Note 'pw10_defender_IsTamperProtected' $mp.IsTamperProtected
    Note 'pw10_defender_AMProductVersion' $mp.AMProductVersion
} catch {
    Note 'pw10_defender' ('unread: ' + $_.Exception.Message)
}
try {
    $av = @(Get-CimInstance -Namespace 'root/SecurityCenter2' -ClassName AntiVirusProduct -ErrorAction Stop)
    Note 'pw10_av_count' $av.Count
    for ($k = 0; $k -lt $av.Count; $k++) {
        Note ('pw10_av_' + $k) ('{0} state 0x{1:X6}' -f $av[$k].displayName, [int]$av[$k].productState)
    }
} catch {
    Note 'pw10_av' ('unread: ' + $_.Exception.Message)
}

# P-W4 and P-W10 with the kit's own unsigned programs, when the kit carries them (kit\bin, from
# tools/windows-kit --build --bin): Mark of the Web, then a first run and three more, each timed,
# with how it ended (a Smart App Control or Defender block ends it with an error). kit\bin is
# reached by a literal path from this folder (PROBES' plain subset calls only literal paths), so
# the resolved path goes into facts.txt with whether it is there. <name>-store.exe, the program H2
# ships, takes the plugin's own name from the snapshot's brand.json, read here, so a renamed
# plugin needs no edit in this file: its one call is the pinned form both checkers take, which
# keeps only a-z, 0-9 and - of that name, so it names a file right in kit\bin, ending
# -store.exe, whatever brand.json holds (structure_test.py checks that the name passes that
# unchanged and is the one tools/windows-kit --bin takes)
$Brand = ''
try {
    $Brand = (Get-Content -Raw -Path (Join-Path $PSScriptRoot '..\..\..\brand.json') | ConvertFrom-Json).name
} catch {
    Note 'kit_brand' ('unread: ' + $_.Exception.Message)
}
$Store = ((-join $Brand) -creplace '[^a-z0-9-]', '') + '-store.exe'
Note 'kit_store' $Store
$Bin = Join-Path $PSScriptRoot '..\..\..\kit\bin'
Note 'kit_bin' (Test-Path -LiteralPath $Bin)
$BinFull = $Bin
if (Test-Path -LiteralPath $Bin) { $BinFull = (Resolve-Path -LiteralPath $Bin).ProviderPath }
Note 'kit_bin_path' $BinFull
$BinNames = @('stub-windows-amd64.exe', 'stub-windows-arm64.exe', 'store-windows-amd64.exe', 'store-windows-arm64.exe', $Store)
foreach ($b in $BinNames) {
    $path = Join-Path $Bin $b
    if (-not (Test-Path -LiteralPath $path)) {
        Note ('pw4_' + $b) 'not in the kit'
        continue
    }
    $zone = Get-Item -LiteralPath $path -Stream 'Zone.Identifier' -ErrorAction SilentlyContinue
    Note ('pw10_motw_' + $b) ([bool]$zone)
    for ($k = 0; $k -lt 4; $k++) {
        $ErrorActionPreference = 'Continue'
        $t = Get-Date
        $how = ''
        $global:LASTEXITCODE = 1
        try {
            if ($b -eq 'stub-windows-amd64.exe') { $null = & (Join-Path $PSScriptRoot '..\..\..\kit\bin\stub-windows-amd64.exe') 2>&1 }
            if ($b -eq 'stub-windows-arm64.exe') { $null = & (Join-Path $PSScriptRoot '..\..\..\kit\bin\stub-windows-arm64.exe') 2>&1 }
            if ($b -eq 'store-windows-amd64.exe') { $null = & (Join-Path $PSScriptRoot '..\..\..\kit\bin\store-windows-amd64.exe') 2>&1 }
            if ($b -eq 'store-windows-arm64.exe') { $null = & (Join-Path $PSScriptRoot '..\..\..\kit\bin\store-windows-arm64.exe') 2>&1 }
            if ($b -ceq $Store) { $null = & (Join-Path $PSScriptRoot ('..\..\..\kit\bin\' + ((-join $Brand) -creplace '[^a-z0-9-]', '') + '-store.exe')) 2>&1 }
            $how = 'exit ' + $LASTEXITCODE
        } catch {
            $how = 'error ' + (Err $_)
        }
        $ms = [int]((Get-Date) - $t).TotalMilliseconds
        $ErrorActionPreference = 'Stop'
        Note ('pw4_' + $b + '_run' + $k) ('{0} ms, {1}' -f $ms, $how)
    }
}

# P-W7 (git-bash variant): MSYS pids, MSYS ps -o lstart, and MSYS Perl's flock against a native
# LockFileEx-style lock (.NET's FileStream.Lock: LockFile, exclusive, failing at once) on the one
# byte at 2^62 that W-LOCK-1 names and on byte 0, both ways, with each side against itself as the
# control; the native side opens with read, write and delete sharing, as W-LOCK-1's rule does,
# and a refused lock is noted with its HRESULTs (Err)
$Bash = @(Get-Command bash -CommandType Application -ErrorAction SilentlyContinue)
$PerlExe = @(Get-Command perl -CommandType Application -ErrorAction SilentlyContinue)
if ($Variant -ne 'git-bash') {
    Note 'pw7' ('NOT RUN: the ' + $Variant + ' variant (P-W7 runs with Git Bash on PATH)')
} elseif ($Bash.Count -eq 0 -or $PerlExe.Count -eq 0) {
    Note 'pw7' 'NOT RUN: no bash or perl on PATH'
    $Failed.Add('pw7: no bash or perl on PATH')
} else {
    $P7 = Join-Path $env:PROBE_OUT 'pw7'
    New-Item -ItemType Directory -Force -Path $P7 | Out-Null
    $Pl = (Join-Path $PSScriptRoot 'lib\pw7-flock.pl').Replace('\', '/')
    $Sh = (Join-Path $PSScriptRoot 'lib\pw7.sh').Replace('\', '/')
    $PidOut = Join-Path $P7 'pids.txt'
    $PidErr = Join-Path $P7 'pids-err.txt'
    $bp = Start-Process -FilePath 'bash' -ArgumentList @($Sh, $Pl) -NoNewWindow -PassThru -Wait -RedirectStandardOutput $PidOut -RedirectStandardError $PidErr
    Note 'pw7_start_process_pid' $bp.Id
    Note 'pw7_msys' (Get-Content -LiteralPath $PidOut -ErrorAction SilentlyContinue)

    $LockFile = Join-Path $P7 'lock.dat'
    $LockFwd = $LockFile.Replace('\', '/')
    $Ready = Join-Path $P7 'ready.txt'
    $ReadyFwd = $Ready.Replace('\', '/')
    $Off = [long]4611686018427387904
    $ErrorActionPreference = 'Continue'

    # a: the native lock held here, MSYS Perl's flock tries (each open inside its try: a refused
    # open is an answer of its own, and no later step uses an earlier step's handle)
    try {
        $fs = [IO.File]::Open($LockFile, 'OpenOrCreate', 'ReadWrite', 'ReadWrite, Delete')
        try {
            $fs.Lock($Off, 1)
            Note 'pw7_a_native_2e62_held_perl_flock' (& perl $Pl try $LockFwd 2>&1)
            $fs.Unlock($Off, 1)
            $fs.Lock(0, 1)
            Note 'pw7_a_native_byte0_held_perl_flock' (& perl $Pl try $LockFwd 2>&1)
            $fs.Unlock(0, 1)
        } finally {
            $fs.Close()
        }
    } catch {
        Note 'pw7_a' ('error: ' + (Err $_))
    }

    # b: MSYS Perl holds flock for 8 s, the native lock tries; c: Perl's flock tries too (control)
    $HoldOut = Join-Path $P7 'hold-out.txt'
    $HoldErr = Join-Path $P7 'hold-err.txt'
    $hp = Start-Process -FilePath 'perl' -ArgumentList @($Pl, 'hold', $LockFwd, '8', $ReadyFwd) -NoNewWindow -PassThru -RedirectStandardOutput $HoldOut -RedirectStandardError $HoldErr
    for ($k = 0; $k -lt 100; $k++) {
        if (Test-Path -LiteralPath $Ready) { break }
        Start-Sleep -Milliseconds 100
    }
    Note 'pw7_b_perl_holds' (Test-Path -LiteralPath $Ready)
    try {
        $fs = [IO.File]::Open($LockFile, 'OpenOrCreate', 'ReadWrite', 'ReadWrite, Delete')
        try {
            try {
                $fs.Lock($Off, 1)
                Note 'pw7_b_perl_flock_held_native_2e62' 'got'
                $fs.Unlock($Off, 1)
            } catch {
                Note 'pw7_b_perl_flock_held_native_2e62' ('blocked: ' + (Err $_))
            }
            try {
                $fs.Lock(0, 1)
                Note 'pw7_b_perl_flock_held_native_byte0' 'got'
                $fs.Unlock(0, 1)
            } catch {
                Note 'pw7_b_perl_flock_held_native_byte0' ('blocked: ' + (Err $_))
            }
        } finally {
            $fs.Close()
        }
    } catch {
        Note 'pw7_b_native_open' ('refused: ' + (Err $_))
    }
    Note 'pw7_c_perl_flock_held_perl_flock' (& perl $Pl try $LockFwd 2>&1)
    Note 'pw7_b_hold_ended' $hp.WaitForExit(20000)
    Note 'pw7_b_hold_out' (Get-Content -LiteralPath $HoldOut -ErrorAction SilentlyContinue)
    Note 'pw7_b_hold_err' (Get-Content -LiteralPath $HoldErr -ErrorAction SilentlyContinue)

    # d: the native lock against itself through a second handle (control)
    try {
        $f1 = [IO.File]::Open($LockFile, 'OpenOrCreate', 'ReadWrite', 'ReadWrite, Delete')
        try {
            $f2 = [IO.File]::Open($LockFile, 'OpenOrCreate', 'ReadWrite', 'ReadWrite, Delete')
            try {
                $f1.Lock($Off, 1)
                try {
                    $f2.Lock($Off, 1)
                    Note 'pw7_d_native_held_native' 'got'
                } catch {
                    Note 'pw7_d_native_held_native' ('blocked: ' + (Err $_))
                }
            } finally {
                $f2.Close()
            }
        } finally {
            $f1.Close()
        }
    } catch {
        Note 'pw7_d' ('error: ' + (Err $_))
    }
    $ErrorActionPreference = 'Stop'
}

# ---------------------------------------------------------------- Claude Code sessions (tokens)
# the guard (the header says why; structure_test.py holds these lines as allow.json lists them):
# the three bound values set, each matched by its whole name (a pattern, so no line here names
# one: PROBE_MODEX is not PROBE_MODEL) and not empty; the turn cap 1 to 99; every PROBE_* value
# but PROBE_OUT a plain word; else no session runs
$Plain = '^[A-Za-z0-9._:\[\]][A-Za-z0-9._:\[\]-]{0,79}$'
$Probe = @(Get-ChildItem -Path Env: | Where-Object { $_.Name -like 'PROBE_*' -and $_.Name -ne 'PROBE_OUT' })
$Unplain = @($Probe | Where-Object { $_.Value -notmatch $Plain } | ForEach-Object { $_.Name })
$Bound = @($Probe | Where-Object { $_.Name -match '^PROBE_(MODEL|EFFORT|MAX_TURN[S])$' -and $_.Value })
$Turns = @($Probe | Where-Object { $_.Name -match '^PROBE_MAX_TURN[S]$' -and $_.Value -notmatch '^[1-9][0-9]?$' } | ForEach-Object { $_.Name })
if ($Unplain.Count -gt 0 -or $Bound.Count -ne 3 -or $Turns.Count -gt 0) {
    Note 'sessions' ('NOT RUN: bound values set ' + $Bound.Count + ' of 3; not a plain word: ' + ($Unplain -join ',') + '; turn cap not 1-99: ' + ($Turns -join ','))
    $Failed.Add('the session guard refused: bound ' + $Bound.Count + ' of 3, unplain ' + ($Unplain -join ',') + ', turns ' + ($Turns -join ','))
    $Plan = @()
}
# bash-tool runs only when the tester opts in (it spends a session's tokens on P-W8 and the
# Bash-tool row of P-W3)
if (($Plan -contains 'bash-tool') -and ($env:PROBE_BASH_TOOL -ne 'yes')) {
    Note 'bash_tool' 'NOT RUN: no opt-in (PROBE_BASH_TOOL=yes)'
    $Plan = @($Plan | Where-Object { $_ -ne 'bash-tool' })
}
$Ver = ''
$VerExit = 1
try {
    $ErrorActionPreference = 'Continue'
    # a call that never started leaves this 1, not the last program's code
    $global:LASTEXITCODE = 1
    $Ver = & claude --version
    $VerExit = $LASTEXITCODE
} catch {
    $Ver = 'error: ' + $_.Exception.Message
} finally {
    $ErrorActionPreference = 'Stop'
}
Note 'cc_version' $Ver
Note 'cc_version_exit' $VerExit
if ($VerExit -ne 0) {
    Note 'sessions' 'NOT RUN: the installed program did not answer its version check (cc_version)'
    $Failed.Add('version check exit ' + $VerExit)
    $Plan = @()
}
$env:WINPROBE_SH = (Join-Path $PSScriptRoot 'lib\log-hook.sh').Replace('\', '/')
Note 'sessions_run' ($Plan -join ',')

# P-W1b in H2's own layout, for the exec session: in its work folder (its project dir), sib\powershell
# is an extensionless text file (log-hook.sh's text, as H2's sh shim) and sib\powershell.exe a copy
# of Windows PowerShell beside it; plugin-exec's exec-sib* entries and the mod's mod-sib* forms
# name the extensionless path and the .exe path (the control)
$SibRun = $Plan -contains 'exec'
if ($SibRun) {
    $Sib = Join-Path $env:PROBE_OUT 'work-exec\sib'
    New-Item -ItemType Directory -Force -Path $Sib | Out-Null
    Set-Content -Path (Join-Path $Sib 'powershell') -Value (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'lib\log-hook.sh')) -Encoding ASCII -NoNewline
    try {
        $PsExe = Join-Path $env:SystemRoot 'System32\WindowsPowerShell\v1.0\powershell.exe'
        [IO.File]::WriteAllBytes((Join-Path $Sib 'powershell.exe'), [IO.File]::ReadAllBytes($PsExe))
        Note 'sib' (Get-ChildItem -LiteralPath $Sib | ForEach-Object { $_.Name + ':' + $_.Length })
    } catch {
        Note 'sib' ('powershell.exe not copied: ' + $_.Exception.Message)
    }
    # D-18 in the plugin root's own terms: plugin-exec's exec-d18 entries name
    # ${CLAUDE_PLUGIN_ROOT}/../../../../../w/t/winprobe-d18/powershell, which in the kit is the kit
    # step's TEMP (<kit>\w\t, beside the snapshot r, which a run leaves alone: D-15) plus
    # winprobe-d18, holding the same pair as sib: an extensionless text file (H2's sh shim) and a
    # copy of Windows PowerShell beside it, as H2 ships scripts/<name>-store and
    # scripts/<name>-store.exe. Elsewhere (windows.yml) TEMP is no such folder, d18_path says so,
    # and exec-d18 cannot start there (PROBES.md, D-18 row)
    $D18 = Join-Path $env:TEMP 'winprobe-d18'
    New-Item -ItemType Directory -Force -Path $D18 | Out-Null
    Note 'd18_path' (Resolve-Path -LiteralPath $D18).ProviderPath
    Set-Content -Path (Join-Path $D18 'powershell') -Value (Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'lib\log-hook.sh')) -Encoding ASCII -NoNewline
    try {
        [IO.File]::WriteAllBytes((Join-Path $D18 'powershell.exe'), [IO.File]::ReadAllBytes($PsExe))
        Note 'd18' (Get-ChildItem -LiteralPath $D18 | ForEach-Object { $_.Name + ':' + $_.Length })
    } catch {
        Note 'd18' ('powershell.exe not copied: ' + $_.Exception.Message)
    }
}

# exec: plugin-exec's exec-form hooks (P-W1b, P-W3, P-W4, P-W6, P-W9) and the probe mod (P-W5, P-W6)
Test-Work 'exec'
if ($Plan -contains 'exec') {
    Open-Session 'exec'
    $out = @()
    $code = 1
    try {
        $ErrorActionPreference = 'Continue'
        $global:LASTEXITCODE = 1
        $out = & claude -p 'This is a short hook probe. Reply with the single word ok and use no tools.' --output-format json --plugin-dir (Join-Path $PSScriptRoot 'plugin-exec') --model $env:PROBE_MODEL --effort $env:PROBE_EFFORT --max-turns $env:PROBE_MAX_TURNS 2>&1
        $code = $LASTEXITCODE
    } catch {
        $out = @('error: ' + $_.Exception.Message)
    } finally {
        $ErrorActionPreference = 'Stop'
    }
    Close-Session 'exec' 'plugin-exec' $out $code
}

# forms: plugin-forms' shell-form and powershell-form entries (P-W2, P-W3, P-W4, P-W6, P-W9), in
# the folder whose name ends in non-ASCII letters
Test-Work 'forms'
if ($Plan -contains 'forms') {
    Open-Session 'forms'
    $out = @()
    $code = 1
    try {
        $ErrorActionPreference = 'Continue'
        $global:LASTEXITCODE = 1
        $out = & claude -p 'This is a short hook probe. Reply with the single word ok and use no tools.' --output-format json --plugin-dir (Join-Path $PSScriptRoot 'plugin-forms') --model $env:PROBE_MODEL --effort $env:PROBE_EFFORT --max-turns $env:PROBE_MAX_TURNS 2>&1
        $code = $LASTEXITCODE
    } catch {
        $out = @('error: ' + $_.Exception.Message)
    } finally {
        $ErrorActionPreference = 'Stop'
    }
    Close-Session 'forms' 'plugin-forms' $out $code
}

# bash-tool (git-bash variant, with the tester's opt-in), with plugin-tool (its own exec-form
# entries, labelled tool-exe, so no exec-session label repeats): two Bash-tool calls. The first,
# in the background, only prints the marker (P-W8: where the task's output file goes); the second
# runs the sh logger (P-W3's Bash-tool row). The kit grants no permission: each runs only if the
# tester's own Claude Code rules allow it (PROBES.md says which rules would), and hooks\ shows
# whether the second ran. Afterwards the session's transcript (its path is in the hooks' stdin)
# is copied into PROBE_OUT, so the Bash tool result's output-file path is kept even if the
# reply drops it
Test-Work 'bash-tool'
if ($Plan -contains 'bash-tool') {
    $TempBefore = Get-Date
    Open-Session 'bash-tool'
    $out = @()
    $code = 1
    try {
        $ErrorActionPreference = 'Continue'
        $global:LASTEXITCODE = 1
        $out = & claude -p 'This is a short tool probe. Make exactly two Bash tool calls. First, with run_in_background set to true, run this command: echo winprobe-pw8 . Second, in the foreground, run this command: sh $WINPROBE_SH bashtool Bash 0 . Do not wait for the first and do not read its output. Then reply with the path of the output file that the first Bash tool result names, or with the single word done if it names none.' --output-format json --plugin-dir (Join-Path $PSScriptRoot 'plugin-tool') --model $env:PROBE_MODEL --effort $env:PROBE_EFFORT --max-turns $env:PROBE_MAX_TURNS 2>&1
        $code = $LASTEXITCODE
    } catch {
        $out = @('error: ' + $_.Exception.Message)
    } finally {
        $ErrorActionPreference = 'Stop'
    }
    Close-Session 'bash-tool' 'plugin-tool' $out $code
    $Pw8Run = $true
}

if ($Pw8Run) {
    $Tp = ''
    foreach ($f in @(Get-ChildItem -LiteralPath $HookDir -Filter 'tool-exe-*.stdin' -ErrorAction SilentlyContinue)) {
        try {
            $j = Get-Content -Raw -Encoding UTF8 -LiteralPath $f.FullName | ConvertFrom-Json
            if ($j.transcript_path -and (Test-Path -LiteralPath ([string]$j.transcript_path))) { $Tp = [string]$j.transcript_path }
        } catch {
            Note 'pw8_payload_unread' $f.Name
        }
    }
    Note 'pw8_transcript_found' ([bool]$Tp)
    if ($Tp) {
        [IO.File]::WriteAllBytes((Join-Path $env:PROBE_OUT 'transcript-bash-tool.jsonl'), [IO.File]::ReadAllBytes($Tp))
    }

    # P-W8: what appeared or changed under TEMP during the session (the kit step's TEMP, w\t), to
    # 8 path parts below it (the macOS task-output file sits 5 deep). Full paths only for entries
    # whose path holds winprobe or whose text (under 64 KiB) holds the command's marker,
    # winprobe-pw8 (the background task's output file); every other entry is counted per
    # top-level folder, with no name below it
    $TempRoot = (Get-Item -LiteralPath $env:TEMP).FullName.TrimEnd('\')
    Set-Content -Path $Pw8 -Value ('temp=' + $TempRoot) -Encoding UTF8
    $new = @(Get-ChildItem -LiteralPath $TempRoot -Force -Recurse -Depth 7 -ErrorAction SilentlyContinue | Where-Object { $_.LastWriteTime -ge $TempBefore })
    $counts = @{}
    $shown = 0
    foreach ($i in $new) {
        $hit = $i.FullName -match 'winprobe'
        if (-not $hit -and -not $i.PSIsContainer -and $i.Length -lt 65536) {
            $hit = [bool](Select-String -LiteralPath $i.FullName -SimpleMatch -Quiet -Pattern 'winprobe-pw8' -ErrorAction SilentlyContinue)
        }
        if ($hit -and $shown -lt 100) {
            Add-Content -Path $Pw8 -Value ('{0} {1} {2}' -f $i.LastWriteTime.ToString('o'), $i.Length, $i.FullName) -Encoding UTF8
            $shown++
        } else {
            $parts = $i.FullName.Substring($TempRoot.Length).TrimStart('\').Split('\')
            $top = '(a file at the top)'
            if ($parts.Count -gt 1 -or $i.PSIsContainer) { $top = $parts[0] }
            $counts[$top] = 1 + [int]$counts[$top]
        }
    }
    foreach ($k in @($counts.Keys | Sort-Object)) {
        Add-Content -Path $Pw8 -Value ('count {0} {1}' -f $counts[$k], $k) -Encoding UTF8
    }
    Add-Content -Path $Pw8 -Value ('entries=' + $new.Count + ' shown=' + $shown) -Encoding UTF8
}

# P-W9's end: every held process still alive ends by itself within its hold (120 s at most);
# wait for that, bounded, so the step leaves nothing behind it, and say what was still there
$deadline = (Get-Date).AddSeconds(150)
while ($Held.Count -gt 0 -and (Get-Date) -lt $deadline) {
    foreach ($hk in @($Held.Keys)) {
        if (-not (Get-Process -Id ([int]$hk) -ErrorAction SilentlyContinue)) { $Held.Remove($hk) }
    }
    if ($Held.Count -gt 0) { Start-Sleep -Seconds 5 }
}
Note 'pw9_still_alive_at_end' (@($Held.Keys) -join ',')

# the loggers' fallback folder (TEMP\winprobe-hooks: PROBE_OUT did not reach a hook): this run's
# files (written since run_start) are copied into PROBE_OUT, so that answer comes home with the
# zip; older ones are counted; the folder itself is left as it is
$FbAll = @(Get-ChildItem -LiteralPath $FallbackDir -ErrorAction SilentlyContinue)
$FbNew = @(Get-Fallback '*')
Note 'hooks_fallback_files' ('{0} from this run, {1} older' -f $FbNew.Count, ($FbAll.Count - $FbNew.Count))
if ($FbNew.Count -gt 0) {
    $FbOut = Join-Path $env:PROBE_OUT 'hooks-fallback'
    New-Item -ItemType Directory -Force -Path $FbOut | Out-Null
    foreach ($fb in $FbNew) {
        [IO.File]::WriteAllBytes((Join-Path $FbOut $fb.Name), [IO.File]::ReadAllBytes($fb.FullName))
    }
}

$hookFiles = @(Get-ChildItem -LiteralPath $HookDir -Filter '*.txt' -ErrorAction SilentlyContinue)
$lines = @(
    ('variant=' + $Variant),
    ('sessions_planned=' + ($Plan -join ',')),
    ('sessions_started=' + (@(Get-Content -LiteralPath $SessionsTsv).Count - 1)),
    ('hook_files=' + $hookFiles.Count),
    ('hooks_fallback=' + $FbNew.Count),
    ('failed=' + ($Failed -join '; ')),
    ('run_seconds=' + [int]((Get-Date) - $RunStart).TotalSeconds)
)
Set-Content -Path $Summary -Value $lines -Encoding UTF8
if ($Failed.Count -gt 0) { exit 1 }
exit 0
