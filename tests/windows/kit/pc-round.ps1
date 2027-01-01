# pc-round.ps1: the port's round on the Windows PC, as one script the Mac sends and one approval
# starts. tools/windows-kit --round fills the @...@ values; the script then carries the size and
# the sha256 of the one file it fetches, so what is approved is what runs.
#
# What it does: makes the folder $Top (refused when a folder of that name is there without this
# script's marker), fetches the kit zip into it, checks it, unpacks it, runs the kit
# (run.ps1 -PcRound -Session) with a time budget, prints each step's masked row and log as soon as
# the step ends and the logs zip at the end (base64), and removes $Top. It writes nowhere else,
# installs nothing, changes no setting and asks for no elevation. One step starts the installed
# Claude Code: with a config folder and a home in $Top, no sign-in, and a stand-in model on this PC.
# Written for Windows PowerShell 5.1, ASCII only.

$ErrorActionPreference = 'Stop'
$Url = '@URL@'
$ZipBytes = @ZIP_BYTES@
$ZipSha = '@ZIP_SHA256@'
$ZipFiles = @ZIP_FILES@
$KitId = '@KIT_ID@'
$Commit = '@COMMIT@'
$BudgetS = @BUDGET_S@
$OutMax = @OUT_MAX@
$Top = 'C:\afk-port-round'
$Mark = Join-Path $Top 'made-by-pc-round.txt'
$Kit = Join-Path $Top 'winkit'
$Sys = [Environment]::GetFolderPath('System')
$Cmd = Join-Path $Sys 'cmd.exe'
$Clock = [Diagnostics.Stopwatch]::StartNew()
$Stream = Join-Path $Kit 'logs-out\stream.txt'
$StreamAt = 0

function Say([string]$Text) { [Console]::Out.WriteLine($Text) }

# What the kit added to its stream since the last look, whole lines alone (the kit masked them).
# A round that is cancelled or cut keeps what was printed.
function Show-Stream {
    if (-not (Test-Path -LiteralPath $Stream)) { return }
    $f = [IO.File]::Open($Stream, 'Open', 'Read', 'ReadWrite')
    try {
        $f.Position = $script:StreamAt
        $b = New-Object byte[] ($f.Length - $f.Position)
        $n = $f.Read($b, 0, $b.Length)
        $end = if ($n -gt 0) { [Array]::LastIndexOf($b, [byte]10, $n - 1) } else { -1 }
        if ($end -ge 0) {
            [Console]::Out.Write([Text.Encoding]::UTF8.GetString($b, 0, $end + 1))
            [Console]::Out.Flush()
            $script:StreamAt += $end + 1
        }
    } finally { $f.Dispose() }
}

# The names of this PC and its account, out of every line this script prints itself. The logs in
# the zip are masked by the kit (runkit.py), which holds a file back that it cannot clean.
function Hide([string]$Text) {
    $t = $Text
    foreach ($p in @(@($env:USERPROFILE, '<PROFILE>'), @($env:USERNAME, '<USER>'), @([Environment]::MachineName, '<HOST>'))) {
        if ($p[0] -and $p[0].Length -ge 2) {
            $t = $t -replace [regex]::Escape($p[0]), $p[1]
            $t = $t -replace [regex]::Escape($p[0].Replace('\', '/')), $p[1]
        }
    }
    return $t
}

# rd removes a link itself and never what it points to; the \\?\ form takes the long paths a
# test may leave. Only $Top, and only with this script's marker in it.
function Remove-Top {
    if (-not (Test-Path -LiteralPath $Top)) { return 'removed' }
    if (-not (Test-Path -LiteralPath $Mark -PathType Leaf)) { return 'left: it has no marker of this script' }
    if (Test-Path -LiteralPath (Join-Path $Kit 'gb')) { & $Cmd /c rmdir (Join-Path $Kit 'gb') | Out-Null }
    foreach ($try in 1..5) {
        & $Cmd /c "rd /s /q \\?\$Top 2>nul" | Out-Null
        if (-not (Test-Path -LiteralPath $Top)) { return 'removed' }
        Start-Sleep -Seconds 3
    }
    return ('left: ' + $Top + ' could not be removed whole')
}

$Code = 1
$Mine = $false
$Lock = $null
Say ('PC-ROUND BEGIN 1 kit ' + $KitId + ' commit ' + $Commit)
try {
    # The runner gives a short list of variables. The kit looks for Git, Python and node through
    # the usual ones, read here from the PC's own settings into this process alone.
    $env:SystemDrive = $Top.Substring(0, 2)
    $env:ProgramFiles = [Environment]::GetFolderPath('ProgramFiles')
    ${env:ProgramFiles(x86)} = [Environment]::GetFolderPath('ProgramFilesX86')
    $env:ProgramW6432 = $env:ProgramFiles
    $env:CommonProgramFiles = [Environment]::GetFolderPath('CommonProgramFiles')
    $env:ProgramData = [Environment]::GetFolderPath('CommonApplicationData')
    $env:ALLUSERSPROFILE = $env:ProgramData
    $env:COMPUTERNAME = [Environment]::MachineName
    $env:USERDOMAIN = [Environment]::UserDomainName
    foreach ($n in @('OneDrive', 'OneDriveCommercial', 'OneDriveConsumer')) {
        $v = [Environment]::GetEnvironmentVariable($n, 'User')
        if ($v) { [Environment]::SetEnvironmentVariable($n, $v, 'Process') }
    }
    $path = @($env:PATH, [Environment]::GetEnvironmentVariable('Path', 'Machine'), [Environment]::GetEnvironmentVariable('Path', 'User'))
    $env:PATH = ($path | Where-Object { $_ }) -join ';'

    $new = $false
    $Lock = [System.Threading.Mutex]::new($true, 'Local\afk-port-round', [ref]$new)
    if (-not $new) { throw 'another round is running on this PC' }
    $old = Remove-Top
    if ($old -ne 'removed') { throw ('the folder of an earlier round is in the way, ' + $old) }
    $free = [math]::Round((New-Object IO.DriveInfo $Top.Substring(0, 1)).AvailableFreeSpace / 1GB, 1)
    if ($free -lt 5) { throw ('only ' + $free + ' GB free on ' + $env:SystemDrive) }
    New-Item -ItemType Directory -Path $Top | Out-Null
    [IO.File]::WriteAllText($Mark, 'made by pc-round.ps1; the whole folder may be deleted')
    $Mine = $true

    $busy = @(Get-Process -Name bash, sh, mintty, claude -ErrorAction SilentlyContinue).Count
    Say ('Git Bash and Claude Code programs running at the start: ' + $busy)
    $zip = Join-Path $Top 'kit.zip'
    # a program's own error lines must not end this script (5.1 turns them into errors here)
    $ErrorActionPreference = 'Continue'
    & (Join-Path $Sys 'curl.exe') --fail --silent --show-error --location --proto '=https' --retry 3 --max-time 900 --output $zip $Url 2>&1 | ForEach-Object { Say (Hide ('curl: ' + $_)) }
    $ErrorActionPreference = 'Stop'
    if (-not (Test-Path -LiteralPath $zip)) { throw 'the kit zip did not arrive' }
    $size = (Get-Item -LiteralPath $zip).Length
    $sha = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLower()
    if ($size -ne $ZipBytes -or $sha -ne $ZipSha) { throw ('the kit zip is not the one approved: ' + $size + ' bytes, sha256 ' + $sha) }
    & (Join-Path $Sys 'tar.exe') -xf $zip -C $Top
    $n = @(Get-ChildItem -LiteralPath $Kit -Recurse -File -Force).Count
    if ($n -ne $ZipFiles) { throw ('the unpack gave ' + $n + ' files, want ' + $ZipFiles) }
    Remove-Item -LiteralPath $zip
    Say ('fetched, checked and unpacked: ' + $n + ' files; ' + $free + ' GB were free; ' + [int]$Clock.Elapsed.TotalSeconds + ' s')

    # the kit's console text stays on the PC (it is not masked): only its last lines are shown,
    # through Hide, and only when no logs zip came out
    $log = Join-Path $Top 'console.txt'
    $left = $BudgetS - [int]$Clock.Elapsed.TotalSeconds
    $run = 'powershell.exe -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File ' + (Join-Path $Kit 'run.ps1') + ' -PcRound -Session -BudgetS ' + $left
    $p = Start-Process -FilePath $Cmd -ArgumentList ('/d /c "' + $run + ' <nul >' + $log + ' 2>&1"') -WorkingDirectory $Top -NoNewWindow -PassThru
    $h = $p.Handle
    $until = $Clock.Elapsed.TotalSeconds + $left + 300
    while (-not $p.WaitForExit(3000) -and $Clock.Elapsed.TotalSeconds -lt $until) { Show-Stream }
    if (-not $p.HasExited) {
        Say 'the kit ran past its budget by five minutes: ended'
        & $Cmd /c ('taskkill /T /F /PID ' + $p.Id + ' >nul 2>nul')
        $p.WaitForExit(30000) | Out-Null
    }
    Show-Stream
    if ($p.HasExited) { $Code = $p.ExitCode }
    Say ('the kit ended with exit ' + $Code + ' after ' + [int]$Clock.Elapsed.TotalMinutes + ' min')

    $zips = @(Get-ChildItem -LiteralPath (Join-Path $Kit 'logs-out') -Filter '*.zip' -File -ErrorAction SilentlyContinue)
    if ($zips.Count -ne 1) {
        Say ('no single logs zip (' + $zips.Count + '); the last lines of the kit:')
        if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 60 | ForEach-Object { Say (Hide $_) } }
        if ($Code -eq 0) { $Code = 1 }
    } else {
        $data = [IO.File]::ReadAllBytes($zips[0].FullName)
        $text = [Convert]::ToBase64String($data)
        if ($text.Length * 1.03 + 65536 -gt $OutMax) { throw ('the logs zip is too large for the output: ' + $data.Length + ' bytes') }
        Say ('PC-ROUND ZIP ' + $zips[0].Name + ' ' + $data.Length + ' ' + (Get-FileHash -LiteralPath $zips[0].FullName -Algorithm SHA256).Hash.ToLower())
        for ($i = 0; $i -lt $text.Length; $i += 100) { Say $text.Substring($i, [math]::Min(100, $text.Length - $i)) }
        Say 'PC-ROUND ZIP-END'
    }
} catch {
    $Code = 1
    Say (Hide ('STOPPED: ' + $_.Exception.Message + ' (line ' + $_.InvocationInfo.ScriptLineNumber + ')'))
} finally {
    $gone = 'not made'
    if ($Mine) { try { $gone = Remove-Top } catch { $gone = 'left: ' + (Hide $_.Exception.Message) } }
    if ($Lock) { $Lock.Dispose() }
    Say ('PC-ROUND END exit ' + $Code + '; folder ' + $gone + '; ' + [int]$Clock.Elapsed.TotalMinutes + ' min')
}
exit $Code
