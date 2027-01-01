# run.ps1: the one script of the Windows PC kit (helper port Windows kit; runbook:
# tests/windows/WINDOWS-PC-RUNBOOK.md). Start it through run.cmd, which passes its options on.
#
# The kit folder ($Kit, C:\winkit) holds this script, run.cmd and README.txt, and the snapshot of
# the repo in r (a git work tree of its own: the steps run there). What a run adds goes beside r:
# w (w\t the steps' temp root; w\rt the Perl suite's case folders, those of its BH-6 self-test's
# child runs and the replay's copy of the recording's fixture tree, so they lie in no git work
# tree), logs, logs-out, gb and python-<arch>. In r a run leaves nothing (root decision D-15):
# one writer still works in r\tmp while it runs, because it must, and removes its folders there:
# the replay, for the records made in the repo's tmp folder (golden flag tmp_in_repo), whose
# temp folder must lie in a git work tree whose tmp folder git ignores, as when they were made
# (the helper runs git there).
#
# With -Extra it runs the extra run's steps (x-steps.json) instead, through the same Git search and
# gb link, so the extra checks use the kit's own Git Bash (an extra run, started by the
# handoff's go.cmd with runkit.py and a link of its own, ran Git Bash from C:\winkit-agent\xg).
#
# It installs nothing and changes nothing outside this folder, so the tests see the PC's own
# setup as it is. One run at a time: a named mutex of this Windows session (no file) refuses a
# second run there, of this kit or another one, and the kit's own w\run.lock refuses a second run
# of this kit from any session (exit 4, before gb or the facts are touched). It reads some facts about the PC
# (registry and environment reads only), finds a Python 3.9 or later (the kit's embeddable one,
# else py -3, python, python3), finds Git for Windows (-GitRoot, the kit's PortableGit folder,
# Program Files, the per-user folder), links it into this folder as gb when its path holds a
# space (the replay splits its helper command on spaces) and runs tests\windows\kit\runkit.py,
# which runs the steps and zips the logs into logs-out. The link is removed at the end with
# cmd's rmdir, which removes the link and never what it points to.
#
# Written for Windows PowerShell 5.1 (ASCII only: 5.1 reads a file without a BOM in the ANSI
# code page). It ran on Windows in three PC runs; what changed since
# the last of them
# (the -Extra switch) has not run on Windows. -PcRound, -Session and -BudgetS (the port's round) ran on
# GitHub's Windows machine alone.

param(
    [switch]$Quick,
    [switch]$Extra,
    [switch]$PcRound,
    [switch]$Session,
    [string]$BudgetS = '',
    [string]$GitRoot = '',
    [string]$Only = '',
    [string]$Skip = '',
    [switch]$AcceptTimes,
    [switch]$Probes,
    [string]$Model = '',
    [string]$Effort = '',
    [string]$MaxTurns = '3'
)

$ErrorActionPreference = 'Continue'
# Windows PowerShell 5.1 drops an empty argument to a program, so runkit.py would read
# "--model --effort ..." (the next flag as the value) and stop on an odd word: refuse here, with
# the usage line, before anything runs.
if ($Probes -and (-not $Model -or -not $Effort -or -not $MaxTurns)) {
    Write-Host 'Usage: run.cmd -Probes -Model <model> -Effort <effort> [-MaxTurns <n>] (both model and effort are required)'
    exit 2
}
$Kit = $PSScriptRoot
$Repo = Join-Path $Kit 'r'
$RunId = (Get-Date).ToUniversalTime().ToString('yyyyMMddTHHmmssZ')

if ($Kit -match '\s' -or $Kit -match '[^\x21-\x7E]') {
    Write-Host "This folder's path holds a space or a non-ASCII character: $Kit"
    Write-Host 'Move the winkit folder to C:\winkit or C:\Users\Public\winkit and start run.cmd again.'
    exit 2
}

# One run at a time on this PC (runbook O-8): Git for Windows' MSYS runtime shares its mount
# table and its process table between every MSYS process of the user, so a second run, of this
# kit or of another one, changes the first one's results (and one in this kit would remove its
# gb link). A named mutex of this Windows session (Local\: the session's namespace, so another
# user's or another Remote Desktop session's run is not seen here), no file: it ends with this
# process.
$RunMutexNew = $false
$RunMutex = [System.Threading.Mutex]::new($true, 'Local\winkit-run', [ref]$RunMutexNew)
if (-not $RunMutexNew) {
    Write-Host 'Another winkit run is running on this PC (this kit or another one): wait until it prints DONE,'
    Write-Host 'close its window, then start run.cmd again. Runs must not overlap.'
    exit 4
}

# One run of this kit at a time, from any session: runkit.py holds byte 0 of w\run.lock while it
# runs (msvcrt.locking) and this script holds byte 1 while it lives, so a second run.ps1 stops here,
# before it rebuilds gb or writes its facts, also when the first run's runkit.py outlived its
# run.ps1. Windows lets go of both locks when their process ends: no stale lock.
$LockDir = Join-Path $Kit 'w'
New-Item -ItemType Directory -Path $LockDir -Force | Out-Null
$LockFile = Join-Path $LockDir 'run.lock'
$RunLock = $null
try {
    $RunLock = [System.IO.File]::Open($LockFile, [System.IO.FileMode]::OpenOrCreate, [System.IO.FileAccess]::ReadWrite, [System.IO.FileShare]::ReadWrite)
    $RunLock.Lock(1, 1)
    $RunLock.Lock(0, 1)
    $RunLock.Unlock(0, 1)
} catch {
    Write-Host 'Another run of this kit is running (its w\run.lock is held): wait until it prints DONE, close its'
    Write-Host ('window, then start run.cmd again. Runs must not overlap. (' + $_.Exception.Message + ')')
    exit 4
}

$F = [ordered]@{}
function Fact([string]$Name, [scriptblock]$Get) {
    try { $script:F[$Name] = & $Get } catch { $script:F[$Name] = 'error: ' + $_.Exception.Message }
}
function RegValue([string]$Key, [string]$Name) {
    $p = Get-ItemProperty -Path $Key -Name $Name -ErrorAction SilentlyContinue
    if ($p) { return $p.$Name }
    return $null
}

Fact 'os' { $o = Get-CimInstance Win32_OperatingSystem; '{0} {1} build {2} {3}' -f $o.Caption, $o.Version, $o.BuildNumber, $o.OSArchitecture }
Fact 'display_version' { RegValue 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' 'DisplayVersion' }
Fact 'ubr' { RegValue 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' 'UBR' }
Fact 'edition' { RegValue 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion' 'EditionID' }
Fact 'cpu_architecture' { $c = Get-CimInstance Win32_Processor | Select-Object -First 1; '{0} (9 x64, 12 ARM64)' -f $c.Architecture }
Fact 'cpu_name' { $c = Get-CimInstance Win32_Processor | Select-Object -First 1; "$($c.Name)".Trim() }
Fact 'logical_processors' { (Get-CimInstance Win32_Processor | Measure-Object -Property NumberOfLogicalProcessors -Sum).Sum }
Fact 'physical_memory_gib' { [math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory / 1GB, 1) }
Fact 'processor_architecture' { ('{0} {1}' -f $env:PROCESSOR_ARCHITECTURE, $env:PROCESSOR_ARCHITEW6432).Trim() }
Fact 'powershell' { '{0} {1}' -f $PSVersionTable.PSVersion, $PSVersionTable.PSEdition }
Fact 'execution_policy' { (Get-ExecutionPolicy -List | ForEach-Object { '{0}={1}' -f $_.Scope, $_.ExecutionPolicy }) -join '; ' }
Fact 'is_admin' { ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) }
Fact 'long_paths_enabled' { RegValue 'HKLM:\SYSTEM\CurrentControlSet\Control\FileSystem' 'LongPathsEnabled' }
Fact 'developer_mode' {
    $v = RegValue 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\AppModelUnlock' 'AllowDevelopmentWithoutDevLicense'
    if ($v -eq 1) { 'on' } elseif ($null -eq $v) { 'off (not set)' } else { 'off' }
}
Fact 'smart_app_control_state' { RegValue 'HKLM:\SYSTEM\CurrentControlSet\Control\CI\Policy' 'VerifiedAndReputablePolicyState' }
Fact 'defender' { $m = Get-MpComputerStatus; 'mode {0}, real-time {1}, product {2}' -f $m.AMRunningMode, $m.RealTimeProtectionEnabled, $m.AMProductVersion }
# The antivirus products Windows Security Center knows (client Windows only), with productState's
# middle byte (real-time on when it starts with 1) and low byte (00: signatures up to date); the
# decoding is the commonly used one, not a documented API [I]
Fact 'antivirus' {
    $rows = @()
    foreach ($p in @(Get-CimInstance -Namespace 'root/SecurityCenter2' -ClassName AntiVirusProduct -ErrorAction Stop)) {
        $h = '{0:X6}' -f [int]$p.productState
        $on = 'off'
        if ($h.Substring(2, 2) -match '^1') { $on = 'on' }
        $fresh = 'out of date'
        if ($h.Substring(4, 2) -eq '00') { $fresh = 'up to date' }
        $rows += ('{0} (productState 0x{1}: real-time {2}, signatures {3})' -f $p.displayName, $h, $on, $fresh)
    }
    # an empty text was once read here: say so in words, so it reads as a list read and empty
    if ($rows.Count -eq 0) { 'none listed' } else { $rows -join '; ' }
}
Fact 'code_pages' { 'ACP {0}, OEMCP {1}, console {2}' -f (RegValue 'HKLM:\SYSTEM\CurrentControlSet\Control\Nls\CodePage' 'ACP'), (RegValue 'HKLM:\SYSTEM\CurrentControlSet\Control\Nls\CodePage' 'OEMCP'), [Console]::OutputEncoding.CodePage }
Fact 'culture' { '{0} / UI {1}' -f (Get-Culture).Name, (Get-UICulture).Name }
Fact 'kit_drive_format' { (New-Object System.IO.DriveInfo ($Kit.Substring(0, 1))).DriveFormat }
Fact 'kit_path_length' { $Kit.Length }
Fact 'wsl_bash_in_system32' { Test-Path (Join-Path $env:SystemRoot 'System32\bash.exe') }
Fact 'claude_on_path' { $c = Get-Command claude -ErrorAction SilentlyContinue; if ($c) { $c.Source } else { $null } }
# Claude Code's native installer puts claude in %USERPROFILE%\.local\bin and adds that folder to
# the user's PATH (the registry's, read here); a window started before that misses it
Fact 'user_path_has_local_bin' { $p = RegValue 'HKCU:\Environment' 'Path'; [bool]($p -and ($p -like '*\.local\bin*')) }
Fact 'this_path_has_local_bin' { [bool]($env:PATH -like '*\.local\bin*') }
# Every place the handoff's go.cmd and go-probes.cmd look for claude, in their order: this
# process's PATH (go.cmd's where claude), the native installer's .local\bin, npm's folder and
# WinGet's links folder. A claude in none of them is not found there (its noclaude fact). The
# Claude desktop app's own copy of Claude Code is in none of them.
Fact 'claude_places' {
    $o = [ordered]@{}
    $o['path'] = [bool](Get-Command claude -ErrorAction SilentlyContinue)
    $o['localbin'] = Test-Path (Join-Path $env:USERPROFILE '.local\bin\claude.exe')
    $o['npm'] = [bool]($env:APPDATA -and (Test-Path (Join-Path $env:APPDATA 'npm\claude.cmd')))
    $o['winget'] = [bool]($env:LOCALAPPDATA -and (Test-Path (Join-Path $env:LOCALAPPDATA 'Microsoft\WinGet\Links\claude.exe')))
    $o
}
# Where a new PowerShell window of the tester finds claude: the folders of the machine's and the
# user's PATH as the registry holds them now (a window started before an install, such as the
# one go.cmd runs in, still has the old PATH), searched folder by folder in order, in each one
# claude.ps1 first and then claude with each PATHEXT extension: PowerShell runs a script before
# an application of the same name in one folder, so npm's claude.ps1 beside its claude.cmd is the
# one a PowerShell window starts [I]. The first match's path (masked in the logs), or none. A
# PATH entry that names a missing drive or holds a character a path cannot hold is skipped
# without a word on screen (its own try; Join-Path would print an error there).
Fact 'claude_user_shell' {
    $m = RegValue 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment' 'Path'
    $u = RegValue 'HKCU:\Environment' 'Path'
    $exts = @('.ps1') + @(('' + $env:PATHEXT) -split ';' | Where-Object { $_ -and $_ -ne '.ps1' })
    foreach ($d in @(('' + $m + ';' + $u) -split ';' | Where-Object { $_ })) {
        foreach ($x in $exts) {
            try {
                $c = [IO.Path]::Combine([Environment]::ExpandEnvironmentVariables($d), 'claude' + $x)
                if (Test-Path -LiteralPath $c -PathType Leaf -ErrorAction SilentlyContinue) { return $c }
            } catch { }
        }
    }
    'none'
}
# The Claude desktop app's install folder (its usual per-user place [I]): present or not. Its
# bundled Claude Code is no claude on any PATH, so the probes cannot use it.
Fact 'claude_desktop_folder' { [bool]($env:LOCALAPPDATA -and (Test-Path (Join-Path $env:LOCALAPPDATA 'AnthropicClaude'))) }
Fact 'claude_config_folder_exists' { Test-Path (Join-Path $env:USERPROFILE '.claude') }

# The PC's own architecture: Win32_Processor's (9 x64, 12 ARM64) does not depend on this
# process; the environment's names the native one for a 32-bit process only.
$Arch = $env:PROCESSOR_ARCHITECTURE
if ($env:PROCESSOR_ARCHITEW6432) { $Arch = $env:PROCESSOR_ARCHITEW6432 }
$Arch = $Arch.ToLower()
try {
    $CpuArch = (Get-CimInstance Win32_Processor | Select-Object -First 1).Architecture
    if ($CpuArch -eq 12) { $Arch = 'arm64' } elseif ($CpuArch -eq 9) { $Arch = 'amd64' }
} catch { }
$F['arch_used'] = $Arch

# Python: the kit's embeddable one for this machine, else one installed here.
$PyDir = Join-Path $Kit ('python-' + $Arch)
$Embed = Get-ChildItem -Path (Join-Path $Repo 'kit\python') -Filter ('python-*-embed-' + $Arch + '.zip') -ErrorAction SilentlyContinue | Select-Object -First 1
if ($Embed -and -not (Test-Path (Join-Path $PyDir 'python.exe'))) {
    Write-Host ('Unpacking ' + $Embed.Name + ' into the kit folder')
    Expand-Archive -Path $Embed.FullName -DestinationPath $PyDir
}

function Test-Py([string]$Exe, [string[]]$Pre) {
    try {
        # no quotes in the code: Windows PowerShell 5.1 passes them to a program unescaped
        $ver = & $Exe @Pre -c 'import sys; print(sys.version_info[0] * 100 + sys.version_info[1])' 2>$null
        if ($LASTEXITCODE -eq 0 -and "$ver" -match '^\d+$' -and [int]"$ver" -ge 309 -and [int]"$ver" -lt 400) { return $true }
    } catch { }
    return $false
}

$PyExe = $null
$PyPre = @()
$Tried = @()
foreach ($c in @((Join-Path $PyDir 'python.exe'), 'py -3', 'python', 'python3')) {
    $parts = @($c -split ' ')
    $exe = $parts[0]
    $pre = @()
    if ($parts.Count -gt 1) { $pre = $parts[1..($parts.Count - 1)] }
    $Tried += $c
    if ((Split-Path -IsAbsolute $exe) -and -not (Test-Path $exe)) { continue }
    if (Test-Py $exe $pre) { $PyExe = $exe; $PyPre = $pre; break }
}
$F['python_tried'] = $Tried -join '; '

# Git for Windows, for the git-bash variant.
$Cands = @()
if ($GitRoot) { $Cands += $GitRoot }
$Cands += (Join-Path $Kit 'PortableGit')
$Cands += (Join-Path $env:ProgramFiles 'Git')
if (${env:ProgramFiles(x86)}) { $Cands += (Join-Path ${env:ProgramFiles(x86)} 'Git') }
if ($env:LOCALAPPDATA) { $Cands += (Join-Path $env:LOCALAPPDATA 'Programs\Git') }
$RealGit = ''
foreach ($c in $Cands) {
    if (Test-Path (Join-Path $c 'bin\bash.exe')) { $RealGit = $c; break }
}
$F['git_root_found'] = ($RealGit -ne '')
# The junction's path is held by $Junction and $GitArgs alone (tools/windows-kit rule LINK):
# runkit.py gets it from $GitArgs on the call line, never through $RunArgs.
$GitArgs = @()
if ($RealGit) { $GitArgs = @('--git-root', $RealGit, '--real-git-root', $RealGit) }
$Junction = Join-Path $Kit 'gb'
$MadeJunction = $false
if ($RealGit -and ($RealGit -match '\s' -or $RealGit -match '[^\x21-\x7E]')) {
    if (Test-Path $Junction) {
        $item = Get-Item $Junction -Force
        if (-not ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            Write-Host "$Junction is a folder, not the kit's link: move it away and start again."
            exit 2
        }
        cmd /c rmdir "$Junction" | Out-Null
    }
    New-Item -ItemType Junction -Path $Junction -Target $RealGit | Out-Null
    $MadeJunction = $true
    $GitArgs = @('--git-root', $Junction, '--real-git-root', $RealGit)
}

# The steps: the main run's steps.json, or with -Extra the extra run's x-steps.json (the PC session's
# go.cmd part 2), so the extra run finds Git for Windows, links gb and writes these facts as the
# main run does
$StepsJson = Join-Path $Repo 'tests\windows\kit\steps.json'
if ($Extra) { $StepsJson = Join-Path $Repo 'tests\windows\kit\x-steps.json' }
# -PcRound: the port's round, started from the Mac (pc-round.ps1): p-steps.json, and no Explorer
# window at the end, since nobody sits at the PC
if ($PcRound) { $StepsJson = Join-Path $Repo 'tests\windows\kit\p-steps.json' }

$Logs = Join-Path $Kit 'logs'
New-Item -ItemType Directory -Path $Logs -Force | Out-Null
$FactsFile = Join-Path $Logs ('ps-facts-' + $RunId + '.json')
$F | ConvertTo-Json -Depth 4 | Out-File -FilePath $FactsFile -Encoding utf8

if (-not $PyExe) {
    # No Python: bring back the facts alone, masked here, in the layout tools/windows-kit --import
    # reads (logs/<run id>/ with run.json, 01-facts.json and RESULT.txt). Names are masked by
    # runkit.py's boundary rule, as runkit.py does.
    $Stage = Join-Path $Logs ('nopython-' + $RunId)
    $StageLogs = Join-Path $Stage 'logs'
    $Dir = Join-Path $StageLogs $RunId
    New-Item -ItemType Directory -Path $Dir -Force | Out-Null
    function Hide([string]$Text) {
        $t = $Text
        # a OneDrive folder is <ONEDRIVE> whole wherever it lies (OneDrive for Business names it
        # 'OneDrive - <the organization>'); a LOCALAPPDATA or APPDATA under the profile is masked
        # through it (<PROFILE>\AppData\Local\...), one outside it gets its own token, as
        # runkit.py's masker does
        foreach ($pair in @(@($env:OneDriveCommercial, '<ONEDRIVE>'), @($env:OneDriveConsumer, '<ONEDRIVE>'), @($env:OneDrive, '<ONEDRIVE>'))) {
            if ($pair[0] -and $pair[0].Length -ge 4) {
                $t = $t -replace [regex]::Escape($pair[0].Replace('\', '\\')), $pair[1]
                $t = $t -replace [regex]::Escape($pair[0]), $pair[1]
            }
        }
        # and that folder's own name alone, also with its blanks as %20 (a file:// link), as a whole
        # word ('OneDrive - <the organization>'; a plain 'OneDrive' is not masked so)
        foreach ($od in @($env:OneDriveCommercial, $env:OneDriveConsumer, $env:OneDrive)) {
            if ($od) {
                $leaf = Split-Path -Path $od -Leaf
                if ($leaf -and $leaf -notmatch '^onedrive(consumer|commercial)?$') {
                    foreach ($w in @($leaf, $leaf.Replace('%', '%25').Replace(' ', '%20'))) {
                        $t = $t -replace ('(?<![\w-])' + [regex]::Escape($w) + '(?![\w-])'), '<ONEDRIVE>'
                    }
                }
            }
        }
        foreach ($pair in @(@($env:LOCALAPPDATA, '<LOCALAPPDATA>'), @($env:APPDATA, '<APPDATA>'))) {
            if ($pair[0] -and $pair[0].Length -ge 4 -and -not ($env:USERPROFILE -and $pair[0].StartsWith($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase))) {
                $t = $t -replace [regex]::Escape($pair[0].Replace('\', '\\')), $pair[1]
                $t = $t -replace [regex]::Escape($pair[0]), $pair[1]
            }
        }
        if ($env:USERPROFILE -and $env:USERPROFILE.Length -ge 4) {
            $t = $t -replace [regex]::Escape($env:USERPROFILE.Replace('\', '\\')), '<PROFILE>'
            $t = $t -replace [regex]::Escape($env:USERPROFILE), '<PROFILE>'
        }
        # names by runkit.py's boundary rule (the comment above its Masker): a whole word, and in a
        # path-like token (one that holds a / or \, or a path spelled in one folder name, - or C--
        # at its start or after a mark that is not _ or -: -Users-<user>-x, x:C--Users-<user>-x)
        # also next to any mark but a letter or digit (a -, a _); the profile's dash spelling
        # (every character but an ASCII letter or digit as -), with and without its head
        # (Users-<user>), first and wherever no letter or digit touches it; each name also in its
        # dash spelling
        $Tk = '[^\s"''\x60<>|,;()\[\]{}=]'
        $Lb = '[^\W_]'
        $Hd = '(?<![\w-])(?:[A-Za-z]-)?-(?!-)'
        $Names = @()
        $Wide = @()
        if ($env:USERPROFILE -and $env:USERPROFILE.Length -ge 4 -and (Split-Path -Path $env:USERPROFILE -Leaf) -match '[A-Za-z0-9]') {
            $pd = $env:USERPROFILE.TrimEnd('\', '/') -replace '[^A-Za-z0-9]', '-'
            $Wide += ,@($pd, '<PROFILE>')
            $ph = $pd -replace '^(?:[A-Za-z]-)?-+', ''
            if ($ph -cne $pd -and $ph.Length -ge 4 -and $ph -match '[A-Za-z0-9]-+[A-Za-z0-9]') { $Wide += ,@($ph, '<PROFILE>') }
        }
        foreach ($pair in $Wide) {
            $t = $t -replace ('(?<!' + $Lb + ')' + [regex]::Escape($pair[0]) + '(?!' + $Lb + ')'), $pair[1]
        }
        foreach ($pair in @(@($env:USERNAME, '<USER>'), @($env:COMPUTERNAME, '<HOST>'), @($env:USERDOMAIN, '<DOMAIN>'))) {
            if ($pair[0] -and $pair[0].Length -ge 2) {
                $Names += ,@($pair[0], $pair[1])
                $dv = $pair[0] -replace '[^A-Za-z0-9]', '-'
                if ($dv -cne $pair[0] -and $pair[0] -match '[A-Za-z0-9]') { $Names += ,@($dv, $pair[1]) }
            }
        }
        foreach ($pair in $Names) {
            $e = [regex]::Escape($pair[0])
            $rx = '(?<![\w-])' + $e + '(?![\w-])'
            if ($pair[0] -notmatch '[\s"''\x60<>|,;()\[\]{}=]') {
                $rx += '|(?<!' + $Lb + ')(?:(?<=[\\/]' + $Tk + '*)|(?=' + $e + $Tk + '*[\\/])|(?<=' + $Hd + $Tk + '*)|(?=' + $Hd + ')|(?=' + $e + $Tk + '*' + $Hd + '))' + $e + '(?!' + $Lb + ')'
            }
            $t = $t -replace $rx, $pair[1]
        }
        return $t
    }
    $Why = 'no Python 3.9 or later (tried: ' + ($Tried -join '; ') + ')'
    $KitInfo = $null
    try { $KitInfo = Get-Content -Path (Join-Path $Repo 'KIT.json') -Raw | ConvertFrom-Json } catch { }
    $Rows = @()
    $Rows += [ordered]@{ step = 'kit-verify'; variant = '-'; status = 'NOT RUN'; 'exit' = $null; seconds = 0; reason = $Why }
    $Rows += [ordered]@{ step = 'facts'; variant = '-'; status = 'PASS'; 'exit' = 0; seconds = 0; reason = 'run.ps1 facts only' }
    try {
        $StepList = Get-Content -Path $StepsJson -Raw | ConvertFrom-Json
        foreach ($s in $StepList.steps) {
            foreach ($v in $s.variants) {
                $Rows += [ordered]@{ step = $s.id; variant = $v; status = 'NOT RUN'; 'exit' = $null; seconds = 0; reason = $Why }
            }
        }
    } catch { }
    $Run = [ordered]@{ kit_format = 1; run_id = $RunId; kit_id = $KitInfo.kit_id; commit = $KitInfo.commit; name = $KitInfo.name;
        host_os = 'windows'; arch = $Arch; dry_run = $false; no_python = $true; quick = [bool]$Quick; probes = [bool]$Probes;
        stopped = $false; seconds = 0; steps = $Rows }
    $Facts = [ordered]@{ kit_format = 1; run_id = $RunId; kit_id = $KitInfo.kit_id; commit = $KitInfo.commit; host_os = 'windows';
        python = $null; notes = @($Why); windows = $F }
    (Hide (ConvertTo-Json -InputObject $Run -Depth 6)) | Out-File -FilePath (Join-Path $Dir 'run.json') -Encoding utf8
    (Hide (ConvertTo-Json -InputObject $Facts -Depth 6)) | Out-File -FilePath (Join-Path $Dir '01-facts.json') -Encoding utf8
    (Hide ('NOT RUN: ' + $Why + '. Install Python 3.9 or later (runbook step O-2) and start run.cmd again, or bring back this zip and ask for a kit with an embeddable Python.')) | Out-File -FilePath (Join-Path $Dir 'RESULT.txt') -Encoding utf8
    $Out = Join-Path $Kit 'logs-out'
    New-Item -ItemType Directory -Path $Out -Force | Out-Null
    $Zip = Join-Path $Out ('winkit-logs-nopython-' + $RunId + '.zip')
    # the folder itself, so the zip holds logs\<run id>\... (Windows PowerShell 5.1 may write \ in
    # member names; --import takes either separator)
    Compress-Archive -Path $StageLogs -DestinationPath $Zip
    if ($MadeJunction -and (Test-Path $Junction)) { cmd /c rmdir "$Junction" | Out-Null }
    Write-Host 'No Python 3.9 or later was found. Bring back this one file:'
    Write-Host "  $Zip"
    exit 3
}

$RunArgs = @((Join-Path $Repo 'tests\windows\kit\runkit.py'), '--kit', $Kit, '--ps-facts', $FactsFile)
if ($Arch -eq 'amd64' -or $Arch -eq 'arm64') { $RunArgs += @('--arch', $Arch) }
if ($Extra -or $PcRound) { $RunArgs += @('--steps', $StepsJson) }
if ($BudgetS) { $RunArgs += @('--budget-s', $BudgetS) }
# -Session: the steps that start real Claude Code sessions with a stand-in model and a stand-in home
if ($Session) { $RunArgs += '--session' }
if ($Quick) { $RunArgs += '--quick' }
if ($AcceptTimes) { $RunArgs += '--accept-times' }
if ($Only) { $RunArgs += @('--only', $Only) }
if ($Skip) { $RunArgs += @('--skip', $Skip) }
if ($Probes) { $RunArgs += @('--probes', '--model', $Model, '--effort', $Effort, '--max-turns', $MaxTurns) }

$code = 1
try {
    # -X utf8: an embeddable Python ignores PYTHONUTF8 (its ._pth file turns the environment off)
    & $PyExe @PyPre -X utf8 -B @RunArgs @GitArgs
    $code = $LASTEXITCODE
} finally {
    if ($MadeJunction -and (Test-Path $Junction)) { cmd /c rmdir "$Junction" | Out-Null }
}
$OutDir = Join-Path $Kit 'logs-out'
if ((Test-Path $OutDir) -and -not $PcRound) { Start-Process -FilePath explorer.exe -ArgumentList $OutDir }
exit $code
