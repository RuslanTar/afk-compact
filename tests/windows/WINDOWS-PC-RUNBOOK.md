# Windows PC runbook: the helper port's Windows tests

**Port history.** Commit hashes written in this file name release commits of this line or
commits of the port's local archive, the port branch r0b at 3263e992. The port's later work is
part of the port commit and is named by what it did, with no hash; see PORT-DEBT.md, Port
history.

The Windows test route: the Windows tests run on a real Windows
PC, with its normal installs and the tester's own logins, and the tester runs them
there before a Windows fix is released
(Windows CI only once the repo is public). There is no hypervisor, no Windows image or
licence and no SSH. Agents never reach the PC. The tester carries one zip in, starts one script and
carries one zip out:

```
 Mac (agents)                        tester                    the Windows PC
 ------------                        ------                    --------------
 tools/windows-kit --check
 tools/windows-kit --dry-run  ->  PASS, Mac baseline in tmp/windows-runs/<run id>/
 tools/windows-kit --build --zip --> kit zip ---- USB stick ---> tar -xf ... -C C:\
                                     (or the tester's usual way) run.cmd (one script)
                                                                 logs-out\<...>.zip
 tools/windows-kit --import <-------- logs zip <-----------------'
   -> tmp/windows-runs/<run id>/   (the baseline fills BASELINE.md, PROBES.md, platform.json from it)
```

`<name>` below is `brand.json`'s name. Every result of a run is a file in the logs zip; the
agents read it on the Mac.

## What the PC needs

- Windows 10 version 1803 or later, or Windows 11, x64 or ARM64: it has `tar.exe` (bsdtar, which
  unpacks zips) and Windows PowerShell 5.1 [D: Microsoft's notes; not re-checked]. The tester's normal account is enough: nothing in the kit needs admin.
- About 2 GB free on the drive the kit goes to: the kit is about 330 MB unpacked with today's
  records (a 19-21 MB zip), and the replay's temp folders sit inside the kit folder (`w\t`).
- A folder path with no spaces and only ASCII characters: `C:\winkit`, or `C:\Users\Public\winkit`
  where `C:\` is not writable. The replay splits its helper command on spaces. Not inside a git
  repo's folder or a `.planning` folder: kit-verify refuses a temp root that has a `.git` in it or
  above it, or a `.planning` folder in its path (the helper refuses every root there).
- Python 3.9 or later, installed the normal way (owner step O-2; run.ps1 finds `py -3`, `python`
  or `python3`). If the tester would rather not install it, the kit can bring python.org's
  embeddable Python instead (A-4's `--python-embed`; run.ps1 unpacks it inside the kit). Without
  either, the run brings back the PC's facts alone.
- Git for Windows, installed the normal way, for every step of the git-bash variant (the sh
  shim, today's Perl helper, the Perl suite). The Windows PC has it, so O-3 is done. run.ps1 looks in Program Files and the per-user folder (`-GitRoot <folder>` for
  another place). Without it, only the no-git-bash steps run. With it installed, the no-git-bash
  variant only takes Git off PATH (see "What this route does not cover"): the true "without
  Git Bash" case waits for Windows CI once the repo is public.
- PowerShell scripts allowed: `run.cmd` starts `run.ps1` with `-ExecutionPolicy Bypass` for that
  one process. Where a Group Policy forces a policy, PowerShell refuses to load the script [I].
- For the opt-in probes only: Claude Code installed the normal way and logged in to the tester's account (owner step O-7). The probes use the probe kit (tests/windows/probes/run-probes.ps1); nothing in it has run on Windows yet.
  Its script loads the probe plugin only with `--plugin-dir` (no plugin install, no settings
  edit), and `tools/windows-kit --check` holds it to run.ps1's rules once it exists (every
  `.ps1`, `.psm1`, `.cmd` and `.bat` under `tests/windows/probes`, at any depth), and to one
  shape for claude: a line that names claude anywhere, in code or in a string and with or
  without blanks around it (`claude-code`, `claude(`, `$claude` count), is a single
  `& claude ...` call with `--plugin-dir` and no setup subcommand word anywhere (so claude
  through `cmd /c`, `Start-Process`, a `powershell -Command` string, `npx` or `node` fails), and
  no `.cmd` or `.bat` line names claude. Those rules read names as written, so every probe script
  is also held to a plain subset with no static escape that spells a name otherwise (a backtick,
  `cl'au'de`, `$(`, `cl${null}aude`, `claud?`, a program behind `&` that is not a plain literal
  path; cmd.exe's `^`, `%VAR%` and `cl"au"de`); O-9's row lists every form it refuses.

The kit itself is written to install nothing, change no setting and write only into its
folder, so the tests see the PC as the tester set it up. That is the point of a normal install:
the results are those of a user's PC, not of a test sandbox. run.cmd, run.ps1 and runkit.py ran on Windows once, and the changes since then
(the kit folder's layout, the one-run locks, the new facts and masking tokens) have not run there,
so what holds this today is text rules of `tools/windows-kit --check` and that one run, not
a run of this commit. LINK guards the one destructive case, the junction to Git for Windows: only an exact
list of run.ps1 lines may name the junction, a variable made from it (by `=`, `+=` and the like,
`foreach` or `Set-Variable`, under any scope prefix) or its folder name `gb`, and a recursive
walk fails when its line (or its statement over lines) names `$Kit`, `$PSScriptRoot`, a
folder the check cannot tie to a place below the kit (`Split-Path`, `Resolve-Path`,
`Get-Location`, `$PWD`, an `$env:` value, .NET's `GetDirectoryName` or `GetParent`, an item's
`.Parent` and the like, a `.` or `..` part bare, quoted or after a separator such as
`$Repo\..`, a drive or UNC path written out such as `C:\winkit`), or a variable assigned from
any of those, on an earlier line too (`$up = Join-Path $Repo '..'`, then `Get-ChildItem $up
-Recurse`; not one made by a `Join-Path` with a quoted child below it); and a `Get-ChildItem`
walk that names no folder (no path, nothing piped in) fails, since it walks the current folder,
the kit folder when run.cmd is double-clicked (so does one given a splat, whose hashtable the
check does not read for this, and one of a folder written out with no variable in it: `\`, `/`,
`*`, `*.log`, `~` or a relative name such as `logs`, a drive's root, the current folder or a
place the check cannot tie to one below the kit). So a delete or move through the junction fails
when its line names the junction or a name for it, or walks the kit folder that way. A name or
path built at run time (`Join-Path $Kit ('g' + 'b')`, `$Repo.Substring(...)`, `$u = '..'`) is
not seen. The junction's path is kept out of `$RunArgs`:
runkit.py gets it from `$GitArgs` on its call line. The other rules (NOCHANGE, KITONLY) hold for
the listed forms only: lists of command names, cmdlets, aliases, programs, .NET calls and write
targets, read by a PowerShell lexer that also reads the code of a `$( )` inside a string and the
code a `powershell -Command`, `Start-Process` or `cmd /c` string or here-string runs (a cmd line
as cmd.exe reads it, compact spellings such as `rd/s/q`, `del/q` and `cmd /cdel` included), and
that refuses such code when it is held in a variable; they read each statement, so one written
over several lines (a backtick continuation, a here-string, an open bracket, a trailing comma or
pipe, a `^` in cmd.exe text) counts as one written on a line ("Known check gaps" below);
they fail closed on what they cannot read (not exactly: "Known check gaps" lists the forms found still passing): every file they read is held to a plain subset with
no static escape that spells a listed name otherwise (``r`i``, `Re'move'-Item`,
`"Remove-$()Item"`, `d%x%el`), a shell given a value this check cannot know (a variable, a
splat, an expression, an array) fails, and so do the other ways to start a program or run code
that the readers name (a `.cmd` or `.bat` the check does not read, `Invoke-Item`, WMI and CIM
methods, `Add-Type` with code, a job with a script file, .NET's `Process`); a program or a
script host they do not name is not read, whatever it runs ("Known check gaps" lists the ones
the kit lane's plants found passing: `explorer.exe` given a script, `rundll32`, `mshta`,
`cscript`, `wscript`, `conhost`, `forfiles`, `runas`, `wsl`, `bash -c`);
KITONLY reads every path value of the writers it lists by one rule: a writing command's path
parameter (of a statement), each path a listed .NET writer writes (the first argument of
`WriteAllText` and the like, `[IO.File]::Copy`'s destination, its second argument, and each path
`Move` and `Replace` write), a redirect's target and each assignment of a variable are each a
place in the kit only when they are `$Kit`, a kit variable, or a `Join-Path` of one and one
child, with no `..` part written in the child, no array and nothing after it (no pipeline, no
member call such as `.Replace(...)` or `.Remove(...)`; a bracket pair comes off only when its
`(` closes at the value's end); a listed .NET writer reached other than by a call, a static
method of `[IO.File]` or `[IO.Directory]` named by a value (`[IO.File]::$m(...)`), and the type
`[IO.File]` as a value, fail; a `New-Item` whose `-ItemType` is not `File` or `Directory` written
out (a `HardLink`, `SymbolicLink` or `Junction` in the kit pointing out of it, a number) fails, but
run.ps1's one junction line; `New-Item`'s `-Name` is a child of its `-Path`; a variable is a
place in the kit only while every assignment to it is one (any other `=`, `+=`, `foreach`,
`Set-Variable`, a `DATA` section, a parameter of that name, a `-*Variable` parameter in any
spelling that binds it, such as `-OutV`, `-Pipe` or `-Bi` for `-BindingVariable`, or such a key
of a splat's hashtable, given a plain name, or `[ref]` ends it, whatever the scope; `$Kit` stays
one only while run.ps1 assigns `$PSScriptRoot` nowhere; such a parameter or key given any other
value, on any command, fails, as do such a key set with an op= (`$h.ov += 'x'`) or through
`.Add()`, `.Item( )` or `.set_Item( )`, a hashtable key written as an expression
(`@{ ('OutVariable') = 'x' }`) and `$PSDefaultParameterValues`; the one exception is claude's own
`-p '<prompt>'` on a claude call PROBES' allowlist pins, in a script whose every claude line is
one: no program name is trusted, since `where` is `Where-Object`'s alias and a script can make
`git` or `tar` an alias or a function); runkit.py is read by Python's own parser, so a call or a name counts
wherever its lines break, an `os.path.join` from a kit name counts only with literal later parts
(no `..`, root, drive or value), and a `cmd /c`, `shell=True` or `os.system` string is read as a
cmd line (the tool's usage text says exactly what each one matches). A
program called through a variable (`& $PyExe`), and so the code another interpreter runs
(`python -c`, `bash -c`), is not read, and a change made through a form those lists do not name
would not be seen. The lists are frozen: a Windows run is the real check.

**Known check gaps** (the check-strength gaps found by planting forms against `cde3733`, the
fix of those plants, what was still open after that fix, and the fail-closed review of
continued lines, here-strings, splats and nested shells after it; read as of the commit that
last changed this paragraph). NOCHANGE, KITONLY and LINK's walk rule read statements, not only
lines: each physical line, and each statement that goes on past its line read whole (a backtick
continuation; a string or here-string over lines, kept line by line, so a here-string given to
`powershell -Command`, `Start-Process -ArgumentList` or `cmd /c` is read as that shell's code;
an open `(` or `[`, a trailing comma or pipe; an open `@(` or `$(`, whose lines are statements
of their own, as PowerShell reads that body; an open `@{`, a hashtable's entries, so a splat's
hashtable over lines is read whole; the statement after a `param( )` block; in run.cmd, a probe
`.cmd` or `.bat` and a `cmd /c` string, a `^` at a line's end). Where a form cannot be read, they
fail closed: run.ps1 and the code a shell gets as a string allow no backtick but a line
continuation, no quoted part joined to a word (before an opening quote only a line start, a blank,
a tab, one of `( [ { , ; | &`, or the `]` of a `[Name]` cast that starts after one of those: pwsh
7.4.6 read `C:\Windows]"\..\reg.exe"`, `C:\x="..."`, `C:\x+"..."` and `C:\x!"..."` in a command's
place as one program word), no `$(`
joined to the word before it or empty, no variable joined to a word and no wildcard command
name; run.cmd and a `cmd /c` string allow no `%VAR%` but `%~dp0` at a word's start, `%*`,
`%0`-`%9`, `%~0`-`%~9` and, in run.cmd, `%ERRORLEVEL%` and a name set from it alone, as a word of
its own, no `!VAR!` and no `"` inside a word; `cmd`, `powershell` and `pwsh` given a variable, a
splat, an expression, a double-quoted string with a `$` or an array fail (but `powershell`'s
arguments from its `-File` script on, and `cmd /c rmdir "$Junction"`, whose value LINK holds),
as does such a part in a runkit.py shell line or shell argv; `Start-Process` with a splat, a
`-Verb` or a program given as an expression (but `(Join-Path $PSScriptRoot <literal>)`) fails,
as do `&` or `.` on an expression, on any `@` form (a here-string, whose lines name the program
PowerShell runs while the code view blanks them, a splat, `@{ }`), on a quoted name with anything
joined after it (`'sch'.Insert(3, 'tasks')`), on a name that starts with `$` and is neither a
variable alone nor a path with a literal last segment (`${a}x`, `$a.b`, `$a[0]`) or on a name with
a `$` in its last segment (a `.` joined to `(`, `$`, `@`, `{` or a quote calls too; a lone `&`,
PowerShell 7's background operator, starts a command; and a word that starts with a digit, a `-` or
a `$` that starts no variable is read as a command's name: `0\..\reg.exe`, `$\..\cmd`); cmd.exe's
redirections are no words of a command (`powershell < x` has no code); a `.cmd` or `.bat` run
that the check does not read (it reads run.cmd and the probe kit's, matched by file name)
fails, as do `Invoke-Item`, WMI and CIM methods and setters, `Add-Type` with code,
`Invoke-Command` and the jobs with a script file or no `{ }` on the call, .NET's
`Diagnostics.Process`, `using namespace`, `using module` and `using assembly` (whatever they name:
PowerShell loads that module or assembly when it parses the script, running its code; pwsh 7.4.6
ran a module's body for `using module <path>`) and VisualBasic's `Shell`. A physical line's problem
of something missing (a `cmd` with no
`/c`, a shell with no code, a writer with no path) is dropped only when its statement's reading
names every command the line names, so a join that loses a command fails closed.
`& "$env:SystemRoot\System32\<program>.exe"` is read by its program name, `cmd` with no `/c`,
`/k` or `/r` (reading its commands from a pipe) fails, and runkit.py's names and strings are
read by Python's parser as well as line by line. A line ends at LF, in every reader. Before any
lexer, every PowerShell text the two checkers read (run.ps1, the probe kit's scripts and every
text a probe hook entry carries, as the structure test reads it: its program, each argument, an
exec hook's whole -Command code (every argument after -Command joined with blanks, as PowerShell
joins them) and each shell-form command, with one exception, the exec hooks' pinned quoting
comment, which has a rule of its own; the PowerShell parts of run.cmd, and the code a shell is given as a string, the code
runkit.py hands to `powershell -Command` or `pwsh -c` too, as `tools/windows-kit` reads that
string: a literal or literal parts joined; steps.json's argv, which runkit.py runs as it stands, is
not read: "What still is not read") may hold only printable ASCII, tab, LF and a CR right before an
LF, read in the raw text by one shared rule (`ps_raw_char_problems`, in both plain-subset modes and
in the structure test): a CR with no LF after it, which PowerShell reads as a line end and the end
of a `#` comment, fails, and so do a form feed, a vertical tab, NUL, the other control characters,
DEL and anything outside ASCII. After that rule the plain subset refuses the places where PsLex and
PowerShell are known to read a text apart, and only those: a `#` after code, `<#`, `--%` in any
backtick spelling, a line that starts with `#requires` in any spelling (blanks or tabs before and
between, any case, `# requires` and `#requiresx` too, read in the raw text: PowerShell imports the
modules, snap-ins or assemblies such a line names, running their code, before the script runs,
where PsLex blanks a comment; `ps_requires_lines`, which the structure test applies too), a
here-string header joined to the text before it, a braced variable name with other than letters,
digits, `_` and `:`, and a `(` or `)` that is not code inside a `$( )` of a double-quoted string or
here-string (PowerShell ends that `$( )` by counting every paren as a character). These guard the
splits known, not every split there may be; `PwshLex` compares PsLex with pwsh 7.4.6's tokens and
syntax tree on the forms recorded. A line of a `cmd /c` string is read as a command of its own (a
`^` at its end joins it
to the next), and the whole string is read with its line ends as blanks too, so a command split
at a line end there is seen whichever way cmd.exe reads that line end. What still is not read:
a statement that goes on through an operator or `=` at a line's end is read line by line (what
follows is a value, or a command at the next line's start, which the line reading reads);
a program called through a variable (`& $c`, as run.ps1 calls `& $PyExe`) and a banned call
reached through a name built at run time (in runkit.py a call through a name assigned at run
time, `r = subprocess.run`; in run.ps1 a splat or
variable given to a cmdlet other than a shell or `Start-Process`, whose hashtable does not name
the kit folder) are not read; a program the lists do not name is not read whatever it does (a
`.exe` the kit runs, a `.cmd` or `.bat` of a name the check reads but at another path), nor is
the code another interpreter runs (`python -c`, `bash -c`); and where these joins and the plain
subset follow Windows PowerShell 5.1's and cmd.exe's rules (a trailing comma goes on in a
command's arguments too; `-Ve` is ambiguous between `-Verb` and `-Verbose`; a line end inside a
`( )` block of cmd.exe ends a command) is read from their documented grammar, not seen on a
Windows run.
A string given to `Start-Process -ArgumentList`, `powershell -Command` or `cmd /c` is read as
written and also as the program reads its command line: powershell.exe's and pwsh's C runtime
take its double quotes off (so `-Command "Remove-Item x"` inside a string runs `Remove-Item x`),
and cmd.exe takes off a `/c` or `/k` line's first and last quote when the line starts with one
(`cmd /c '"echo x & del y"'` runs `del`); a problem in either reading fails.
The fail-closed claims above are not exact: a review of that fail-closed pass (about 100 plants,
each planted into a copy of the kit sources and run through `--check`) found these forms still
passing. The forms still passing:
- cmd.exe variables: a name run.cmd may use because it is set from `%ERRORLEVEL%` (or
  `ERRORLEVEL` itself) set again to other text (`set RC=/s`, `set "RC=/s"`, `set /p RC=<file`)
  and then given to `rd` or `start`; the rule trusts the name, not each assignment;
- cmd.exe's own forms: a `^` at a line's end before a `^&`, `^|` or `"` on the next line (in
  run.cmd, inside an `if ( )` block, in a `cmd /c` here-string or single-quoted string over
  lines); `start` with
  a quoted title before the program (`start "" cmd /c ...`, `start /b`), `start powershell -c`;
- write targets: a `>` redirection to a path outside the kit (run.cmd, a `cmd /c` string,
  a runkit.py `shell=True` line) and a writer inside a nested `powershell -Command` string or
  here-string, `Start-Process powershell` or a runkit.py `powershell -c` (`Set-Content`,
  `Out-File`, `New-Item`, a redirect);
- code from a string or a name made at run time: `[ScriptBlock]::Create`, a `[scriptblock]` cast
  or `-as`, `$ExecutionContext...ExpandString`, the PowerShell API's `AddScript` and
  `AddCommand`, a runspace, `Set-Alias` or `New-Alias` to a listed name or a shell, a function
  set from a string (`${function:z} = ...`), Python's `exec` of a string, and runkit.py calls
  through a name assigned at run time (`r = subprocess.run`);
- programs and files the lists do not name: a script the kit writes and then runs (a `.cmd`,
  `.vbs` or `.ps1` reached by `& (Join-Path $PSScriptRoot ...)`, `Start-Process`, `.\x`, a
  name with no extension through PATHEXT, `call "%~dp0x"`), `Start-Process` on a `.msi` or
  `.reg`; .NET's `FileInfo` (`CopyTo`, `Encrypt`, `Replace`), `InvokeProvider`, VisualBasic's
  `FileSystem.DeleteDirectory`; in runkit.py `os.startfile`, `os.spawn*`, `os.exec*`, an
  `executable=` argument, asyncio's subprocess calls and ctypes (`DeleteFileW`,
  `RegSetValueExW`, `ShellExecuteW`);
- LINK's walk rule: a splat's `Recurse` key added after the hashtable is written (`$p.Recurse`,
  `$p['Recurse']`, `.Add`) or abbreviated (`Rec`), for a walker other than `Get-ChildItem` (since
  a later fix, a `Get-ChildItem`, `gci`, `dir` or `ls` given a splat fails whatever it holds).

A later fail-closed review (plants against NOCHANGE, KITONLY and LINK, each planted into a copy
of the kit sources and run through `--check`) closed six forms that passed: a `Join-Path` from the kit with a `..` part as a write
target (`New-Item -Path (Join-Path $Kit '..\x')`, or a variable made so), a recursive walk of
`Split-Path` of a place below the kit or of a relative `.` or `..` folder, and in runkit.py a
module under another name (`import os as o`, `from subprocess import run as go`), `getattr` on
`os`, `shutil` or `subprocess`, and `__import__` of one of them or of a name built at run time.
Its review (32 plants and controls against that fix) found that, with the snapshot now in `r`, a
walk of a place below the kit that climbs back still passed (`Get-ChildItem (Join-Path $Repo
'..') -Recurse`, `$Repo\..`, `"$Repo\.."`, `[IO.Path]::GetDirectoryName($Repo)`, `(Get-Item
$Repo).Parent`), as did a walk of a drive or UNC path written out (`C:\winkit`) and in runkit.py
`importlib`, `runpy`, `sys.modules`, `globals()`, `vars(os)` and `os.__dict__`; those fail now
(LINK and NOCHANGE as the usage text says), and the controls (a walk of `(Join-Path $Repo
'tests')`, `$n = '..'`, `getattr(signal, ...)`, `__import__('locale')`) pass.
The review of that fix (plants kept with the review) found that the same climbing walks still
passed when the folder was first put in a variable, on an earlier or a backtick-continued line
(`$up = Join-Path $Repo '..'`, `$p = Split-Path $Repo`, `$p = (Get-Item $Repo).Parent.FullName`,
`$p = [IO.Path]::GetDirectoryName($Repo)`, `$p = Split-Path -Parent $MyInvocation.MyCommand.Path`,
then `Get-ChildItem $p -Recurse`), as did a `Get-ChildItem` walk that names no folder
(`Get-ChildItem -Recurse`, `gci -r`, `Set-Location $Kit` then a walk; the lane's own plants
added a splat with `Recurse` and no `Path`) and a walk of an `$env:`
value (`$env:SystemDrive\`); that KITONLY took ``$o = Join-Path $Kit ` `` with `'..\x'` on the
next line for a kit variable (it read the first line alone); and that in runkit.py a module
reached through `builtins`, `__builtins__`, `getattr(sys, 'modules')`, `vars(sys)`, `from sys
import modules`, `sys.__dict__`, `os.__getattribute__`, `[os][0]` or `(lambda: os)()` passed.
Those fail now: LINK reads a variable assigned from a climbing expression as the kit folder and
fails a walk with no folder named, KITONLY reads a statement over lines whole before it trusts a
variable, and NOCHANGE allows `os`, `shutil`, `subprocess`, `sys` and `builtins` only as the base
of an attribute (`os.path`, `sys.argv`) and no dunder name but `__file__`, `__name__`, `__doc__`
and `__import__` of a literal module. `[IO.Directory]::EnumerateFiles($Logs, '*',
'AllDirectories')`, a walk of a place below the kit, now passes (the type was read as an item's
`.Directory`). The controls (``$w = Join-Path $Kit ` `` with `'w'` on the next line, a walk of it,
`Get-ChildItem -Path $Logs -Filter *.log -Recurse`, `$Logs | Get-ChildItem -Recurse`,
`getattr(signal, ...)`, `__import__('locale')`) pass.
The review of that fix (about 40 plants and controls through the readers and the
full `--check`, kept with the review) found the claims above still not exact: KITONLY trusted a
variable from its first `Join-Path` from the kit and never read it again, so a later `$o =
'C:\Windows\x'`, `$o += '\..\..\evil'`, `Set-Variable`, a `foreach` loop variable or `$o = $o
-replace ...` passed, as did `$o = Join-Path $Kit 'w' | Split-Path | Split-Path` (on one line or
over pipe-continued lines: the kit's parent), an array `-Path` (`Join-Path $Kit, 'C:\Windows'
'x'`) and `New-Item -Path $Kit -Name '..\evil'` (`-Name` was not read); LINK passed a recursive
walk of `\`, `/`, `*` or `*.log`; and in runkit.py `x = shutil.os`, `vars()['os']`,
`getattr(os.path, 'os')`, `operator.methodcaller('remove', p)(os.path.os)`,
`functools.partial(getattr, os.path)('os')`, `eval('o' + 's')` and `shutil._rmtree_unsafe`
passed. Those fail now: a KITONLY variable holds only while every assignment to it is a place
in the kit (any other `=`, an op-`=`, `foreach`, a `*-Variable` cmdlet or the `variable:` drive
naming it, `-OutVariable` and the like, `[ref]` or a parameter of that name ends it, read without
scopes, so a name a function also uses for something else is no kit variable; `$Kit` holds only
while it is assigned `$PSScriptRoot` alone), a `Join-Path` with a pipeline after it or an array
is no place in the kit, and `New-Item`'s `-Name` must be a plain name with no `..`, root or
drive; LINK fails a recursive walk of a folder written out with no variable; NOCHANGE refuses in
runkit.py `vars`, `eval`, `exec` (which the list above names), `compile`, `setattr` and
`delattr`, each such builtin as a value, `getattr` and `hasattr` but on a plain name with a
literal name that is no module, private or banned name, a module reached through an attribute
(by this Python's own modules: `shutil.os`, `os.path.os`, `zipfile.os`; on any other value, an
attribute named `os`, `sys`, `shutil`, `subprocess`, `builtins`, `nt`, `posix` and the like), a
module's private name, any imported module as a value, and `operator` and `functools`. The
controls (a kit variable set again to another place in the kit, `Join-Path -Path $Kit -ChildPath
'x'`, a nested `Join-Path`, `New-Item -Path $Logs -Name 'x.txt'`, `Get-ChildItem *.log` with no
`-Recurse`, `getattr(signal, 'SIGBREAK', None)`, `__import__('locale')`, `mod=os.path`) pass.
These still pass, and the claims above hold for the listed forms only:
- programs and script hosts the lists do not name, in run.ps1, run.cmd and runkit.py's argv:
  `explorer.exe` given a script or document (it runs its handler, as `Invoke-Item` would),
  `rundll32`, `mshta`, `cscript`, `wscript`, `conhost`, `forfiles`, `runas`, `wsl`, `bash -c`,
  `certutil -decode`, `taskkill` (runkit.py runs it on its own step's process tree only); and a
  command through its command object
  (`(Get-Command ri).Invoke(...)`) or an assembly loaded by name
  (`[Reflection.Assembly]::LoadWithPartialName`);
- writers the KITONLY lists do not name: `Invoke-WebRequest -OutFile`, `Start-BitsTransfer`,
  `Net.WebClient`'s `DownloadFile` and `Unblock-File` (a `New-Item` link in the kit pointing out
  of it, `SymbolicLink` or `HardLink`, fails KITONLY since a later fix); in
  runkit.py `os.open`, `os.ftruncate`,
  `io.FileIO`, `tarfile.open`, `shutil.make_archive` and `tempfile`'s files (the PC's own temp
  folder, outside the kit);
- cmdlets that change the PC's settings but are not in the lists (`Set-Date`, `Set-TimeZone`,
  `Format-Volume`, `Remove-AppxPackage`, `New-NetFirewallRule`): the lists name cmdlets, not
  every verb;
- a recursive walk of the kit folder through a path built from strings at run time (`$u =
  '..'`, then `Get-ChildItem (Join-Path $Repo $u) -Recurse`; `$Repo.Substring(0, ...)`,
  `$Repo.TrimEnd('r')`), and a recursive walk by a command other than `Get-ChildItem` and its
  aliases that names no folder or a folder written out (those two rules read `Get-ChildItem`,
  `gci`, `dir` and `ls`; a `Get-ChildItem` given a splat fails, since its hashtable is not read
  for this);
- a KITONLY write through a `Join-Path` from `$Kit` whose child is a value, not a quoted literal
  (`$u = '..'`, then `Join-Path $Kit $u`; `Join-Path $Kit ('.' + '.')`): the rule reads a `..`
  part only where it is written;
- in runkit.py, a module or name reached through an object the check does not name (a call
  through a name assigned at run time, `r = subprocess.run`; ctypes; `os.startfile`, `os.open`
  and the others listed above);
- in runkit.py, KITONLY trusts its names for places in the kit (`kit`, `logs`, `lp`, `zp`, `p`,
  `tmp`, `out_dir`) by name: one of them set to a place outside the kit and then written to
  passes (`p = os.path.join(os.environ['SystemRoot'], 'x')`, then `write_text(p, 'x')`), and so
  does a function's parameter of that name, whatever its caller passes (runkit.py itself sets
  `p` to places outside the kit only where it reads: the Claude Code settings files).
A read of run.ps1, run.cmd and runkit.py at this commit found none of these forms used. The
long-term fix is an allowlist (fail closed by construction): every command name at a command's
place in run.ps1 and run.cmd, and every program runkit.py starts, is one of the names they use
today; the lists above stay frozen until that is decided.
Found by later reviews of the kit and probe checks, and fixed after them:
- KITONLY read a path value written inline by a weaker rule than an assigned one (the inline
  reading took anything from `(Join-Path $Kit` up to a closing `)`), so these passed: `New-Item
  -ItemType File -Path (Join-Path $Kit 'x' | Split-Path | Split-Path | Join-Path -ChildPath
  'evil.txt') -Force`; `-Path (Join-Path $Kit , 'C:\Users\Public' 'x')` (a blank before the
  comma); a method called after the `Join-Path`, inline or assigned (`$zq = (Join-Path $Kit
  'w').Replace('winkit\w','Users\Public')`, `-Path (Join-Path $Kit 'evil.txt').Remove(3, 7)`; an
  assigned one passed because a value's first and last characters were stripped as if they were
  one bracket pair); a redirect to such a value (`'x' > (Join-Path $Kit 'evil.txt').Remove(3,
  7)`); and `-OutV zq`, an abbreviation of `-OutVariable` the reader did not list, which kept
  `$zq` a kit variable. In runkit.py an `os.path.join` from a kit name passed a `..` part, an
  absolute part or an `os.environ` value (`write_text(os.path.join(kit, '..', 'evil.txt'), 'x')`,
  `os.path.join(logs, 'C:\\Windows\\evil.txt')`, `open(os.path.join(kit,
  os.environ['SystemRoot'], 'x'), 'w')`, `zipfile.ZipFile(os.path.join(out_dir, '..', 'x.zip'),
  'w')`, `os.makedirs(os.path.join(tmp, '..', '..', 'x'))`). Those fail now: every path value of the listed writers is read by one rule, the assigned-value
  reading (`kit_place`), for writers' path parameters, redirects' targets and .NET writers'
  arguments alike; a bracket pair comes off only when its `(` closes at the value's end; a
  `-*Variable` parameter's name is read in every spelling that binds it (each name, alias and
  prefix that names it alone among the common parameters); and `os.path.join` counts as a place
  in the kit only with literal later parts that hold no `..`, root or drive. Each plant is a test
  (`tools/lib/test_windows_kit.py`: `test_kitcheck_one_path_rule`, `test_outvar_prefixes`,
  `test_kit_place_brackets`), with controls that pass (a `Join-Path` from `$Kit` or `$Logs`
  inline, assigned, in double brackets, as a redirect's target or a .NET writer's argument, `2>
  $null`, `os.path.join(p, 'a', 'b.c')`).
  A review of that fix (plants through the full `--check`) found the one rule still not every path value, and the `-*Variable` reading not every value:
  `[IO.File]::Copy` was read by its first argument, the source, so a copy out of the kit passed
  (`[IO.File]::Copy((Join-Path $Kit 'a.txt'), 'C:\Windows\evil.txt', $true)`, `[System.IO.File]::Copy($Logs,
  'C:\Users\Public\evil.txt')`, the hosts file as the destination; so it was at `4eb8f617`); a
  `-*Variable` parameter's value was read only as a bare word, so a kit variable survived
  `-OutVariable ('zz1')`, `-OutVariable:('zz7')`, `-ErrorVar ('zz8')`, `-OutVariable $nm2`, a
  splat `@{ OutVariable = 'zz3' }`, `$PSDefaultParameterValues['Get-Item:OutVariable'] = 'zz9'`
  and `Import-LocalizedData -BindingVariable zz10`; and LINK passed `Get-ChildItem -Path $Kit
  -Dep 9`, `[IO.Directory]::GetFiles($Kit, '*', 1)` and `$so9 = [IO.SearchOption]'AllDirectories'`
  then `[IO.Directory]::EnumerateFileSystemEntries($Kit, '*', $so9)`. Its own plants added
  `[IO.File]::WriteAllText.Invoke('C:\...', 'x')` and `$ft = [IO.File]` then
  `$ft::WriteAllText('C:\...', 'x')`. Those fail now: a .NET
  writer is read by each argument it writes (`Copy`'s destination, `Move`'s two, `Replace`'s
  three, any other's first) and only as a call (`.Invoke(...)` is read as one; named any other way
  it fails, as does `[IO.File]` or `[IO.Directory]` as a value); a `-*Variable` parameter or a
  splat key of one (`@{ ov = ... }`, `$h['OutVariable'] = ...`, `$h.ov = ...`) ends the variable
  only when its value is a plain name, bare or quoted, and fails with any other value, as do a
  `.Add()` of such a key and `$PSDefaultParameterValues` named at all; `-BindingVariable` (`-Bi`
  and longer; `-B` is also `-BaseDirectory`) counts among them; claude's own `-p '<prompt>'` on a
  pinned claude call is no parameter (that fix first trusted a list of program names, see below);
  and LINK reads `-Dep` and `-Dept` as `-Depth` and a .NET enumeration (`GetFiles`,
  `EnumerateFiles` and the like) as a recursive walk unless its search option is
  `TopDirectoryOnly` written out (that fix first took any quoted literal but `AllDirectories`,
  see below). Each plant is a test (`test_kitcheck_values_and_written_args`,
  `test_outvar_prefixes`, `test_link_depth_prefix_and_net_walks`), with controls that pass (a copy
  from outside into `$Logs`, `-OutVariable 'zo'`, `-ov:+zp`, `-Pipe zq`, a hashtable with keys
  `step` and `variant`, `claude -p '... -ov $x'`, `GetFiles($Kit, '*', 'TopDirectoryOnly')`,
  `GetFiles($Kit)`).
  What stays open: a child given as a value (`Join-Path $Kit $u`, a double-quoted child built
  with `$( )`) is read as written; runkit.py's kit names are trusted by name; .NET writers this
  list does not name (`New-Object IO.StreamWriter 'C:\...'`, `[IO.StreamWriter]::new(...)`,
  `[IO.FileStream]`, `FileInfo`'s methods), and a writer or `-*Variable` key named through a
  string built at run time (`[type]'IO.File'`, `$h[$k] = 'zz'` with `$k = 'OutVariable'`,
  `Set-Variable -Name ('PSDefault' + 'ParameterValues')`) are not read.
  The review of that fix (at `721f8546`, plants through the full `--check`, kept
  with the review) found more that passed: the exemption of "a program's own argument" trusted
  a list of names (`claude`, `cmd`, `git`, `bash`, `sh`, `perl`, `tar`, `where`) and any `.exe`
  or `.com`, so `Get-Item C:\Users\Public | where -OutVariable ('zq1') { $true }` (`where` is
  `Where-Object`'s alias in Windows PowerShell 5.1), `where -PipelineVariable ('zq22')`,
  `Set-Alias tar Get-Item` then `tar ... -OutVariable ('zq15')`, a `function git` then
  `git -OutVariable ('zq16')`, and `& git --version $($null=Get-Item ... -OutVariable ('zq13'))`
  (a command right after an `=` was not counted) each kept a kit variable; `$PSScriptRoot =
  'C:\Users\Public'` then `$Kit = $PSScriptRoot` kept `$Kit` a root; `data zq7 { ... }`,
  `$h['OutVariable'] += 'x'`, `$h.ov += 'x'`, `$h.Item('OutVariable') = 'x'`,
  `$h.set_Item('ov', 'x')` and `@{ ('OutVariable') = 'x' }` were not read as assignments;
  `[IO.File]::$m('C:\...', 'x')` (a writer's name in a variable) and `New-Item -ItemType HardLink`
  in the kit to an outside file passed KITONLY; and LINK passed `[IO.Directory]::GetFiles($Kit,
  '*', '1')` and `(Get-Item $Kit).GetFiles('*', '1')` (.NET's `Enum.Parse` takes a numeric string,
  so `'1'` is `AllDirectories`). Those fail now: no program name is
  trusted (only claude's `-p` on a pinned claude call, in a script whose every claude line is
  one), and the innermost command counts one written after an `=`; `$PSScriptRoot` assigned
  anywhere ends `$Kit` as a root; a `DATA` section ends its variable; a `-*Variable` key set with
  an op=, `.Item( )` or `.set_Item( )`, and an expression key, fail; a static method named by a
  value fails; a `New-Item` of any type but `File` or `Directory` written out fails (run.ps1's
  junction line aside); and a .NET enumeration is top-only only with `TopDirectoryOnly` written
  out. Each plant is a test (`test_kitcheck_native_exemption`, `test_kitcheck_literal_forms`,
  `test_link_depth_prefix_and_net_walks`), with controls that pass (claude's `-p` on a pinned call
  in the probe script, `New-Item -ItemType 'Directory'` and `file`, a hashtable with plain keys,
  `GetFiles('*.log', 'topdirectoryonly')`). The PowerShell and .NET behaviour these rest on
  (`where` as an alias, `DATA`, `set_Item`, a method named by a value, the enum conversion) is
  documented behaviour, not run on Windows.
- The Mac dry run (A-3) gave its steps a system-temp `--tmp`, not the unpacked kit's `w/t`, so
  it hid the records that fail under a temp root outside the system temp folder on both machines.
  Fixed (the FX-01 layout decision, now followed by the steps too):
  the dry run's steps run under the unpacked kit's `w/t`, and replay-perl's `mac_fails` in
  steps.json names the 9 records a full replay-perl under `w/t` failed (A-3; "Records of the Mac
  recording"), each with a regex of each line its failure prints, which the dry run wants exactly
  (a listed record that fails with another FAIL line, or with one difference more or fewer, fails
  it too, as does a REPLAY line whose fail count is not its number of FAIL lines, one with an N/A
  record or another skipped count than `mac_skipped`, or a WARN line of pid-1 records not run).
  The review of that fix found a listed record that kept its first difference but gained a new
  one accepted (helper-replay printed at most 3 lines of a failure and only the first was
  compared), and the REPLAY line's N/A and skipped counts unpinned; since then replay-perl runs
  `helper-replay -v`, so every difference prints, and the dry run compares each record's whole
  printed failure and pins those counts (`test_mac_fails_whole_block`). A record that moves from
  pass to TIMING (a pass but for a budget the Mac's load ran out) is still accepted. With records made at `27136655` or later, `AT-E-02#13/2/1` ran with
  STORE_TEST_SWEEP_BUDGET_MS 600000 and the budget-timing rule judges it by that budget
  (helper-replay), so it cannot be TIMING: a difference in it is a FAIL on the Mac
  and on the PC.
- The probe kit's structure test (`tests/windows/probes/structure_test.py`) holds the probe mod
  (`plugin-exec/hooks/register.ts`) whole, line for line, by allow.json's `mod_text`, and reaches
  .NET only through listed type literals. Every `[` that opens no index is a type literal, which
  must be a plain cast to a listed type or, right before `::`, a listed static type. No type
  literal is used as a value, no `::` follows anything else, and `-as`, `-is` and `-isnot` are
  refused. Each `New-Object` call is held whole: a listed bare type name and at most a number or a
  variable after it, with no parameter such as `-TypeName`. Every line with a static member or a
  write-capable method called as `.Name(` is pinned by exact text in `net_calls`. Five more ways past these rules were found, and each is now refused and planted. (1) A cmdlet
  named by a quoted string after `&`: `& 'New-Object' Resources.ResourceWriter $t`, `&
  'Set-Content' ...` or `& 'ForEach-Object' CopyTo`. Now only a bare name such as `& claude`, or a
  kit file by `(Join-Path $PSScriptRoot '...')`, may follow `&` or `.`. (2) `New-Object byte[]
  -TypeName <T>`. (3) A method run by name: `| foreach CopyTo` or `ForEach-Object('CopyTo')`. Now
  `ForEach-Object` and `Where-Object` are allowed only right before their `{ }` block, and
  `foreach` only as a `foreach ($x in ...)` loop. (4) `$PSDefaultParameterValues.Add(...)`. Now
  that variable is named nowhere, and no method is called on an automatic variable but `$_`. (5) A
  `#` where PowerShell and the test's lexer disagree: `$null = $Facts# '` hid every line up to the
  next `# '` from every reader. Now only whole-line `#` comments are allowed, and no `<#`. Under
  pwsh 7.4.6 on macOS, the New-Object, foreach and `$PSDefaultParameterValues` forms each cut,
  created or wrote a file. (6) One more was found:
  PowerShell's stop-parsing token `--%` takes the rest of its line as written, so a `'` after it
  opens no string, while the test's lexer opens one and blanks every line up to the next `'`
  (`$null = Test-Path --% '`, then a line PowerShell runs, then `#'`); the structure test refused
  it from `49b15062`. (7) More of that class were open, each letting a
  planted `Remove-Item` or `reg.exe` line pass: a here-string header joined to the text before it
  (`x@'`, `1@'`, `a=@'`, `.@'`, `x:@'`, which PowerShell reads as a word and a plain string and the
  lexer as a here-string), `$$(` inside a double-quoted string or a here-string (PowerShell reads
  the variable `$$` and a plain `(`, the lexer read a subexpression), the backtick spellings
  ``-`-%`` and ``--`%``, and in the kit's own run.ps1 `--%`, `$x# '`, `a=#b` and `a<#x`, which
  `tools/windows-kit --check` passed. Now `tools/windows-kit`'s plain subset, which NOCHANGE
  applies to run.ps1 and to the code a shell is given and PROBES to the probe scripts, refuses
  each, read in the raw text: a `#` after code on its line, any `<#`, any `--%` with backticks in
  it or not, and a here-string header with anything but a line start, a blank or `(` right before
  its `@` (in the probe scripts any here-string at all); the lexer reads `$$`, `$?` and `$^` as
  variables in an expandable string; and the structure test refuses the first three again in the
  scripts and the hooks' code. Each form is planted, in the probe kit and in run.ps1, and each
  split was compared with pwsh 7.4.6's own tokens on macOS (PwshLex). The lexer itself still starts
  a comment at `#` only after a blank or one of `;|&(){}=,` and still reads `x@'` as a here-string;
  the rules refuse those texts instead of relying on its reading there. P-W4 and P-W10's
  `<name>-store.exe` takes the plugin's name from the snapshot's `brand.json` at run time
  (`facts.txt` `kit_store`), by the one pinned call both checkers take, so a plugin renamed by
  `brand.json` alone needs no edit in the probe kit (checked in a copy built as BT-02 builds it).
  None of this ran under Windows PowerShell 5.1 or on Windows. `tools/windows-kit --check`'s PROBES
  rule still reads no `.ts` file. (8) Three more were found.
  PowerShell reads U+2018-U+201B as `'` and U+201C-U+201E as `"`, in strings and here-string
  headers and closers alike, where the lexer knows the ASCII quotes alone, so a smart quote in the
  code runkit.py hands to `powershell -Command` hid a planted line. powershell's and pwsh's own
  command line take an en dash, an em dash or a horizontal bar for a switch's dash, so
  `-EncodedCommand`, `-e` and `-File` spelled with such a dash were read as code. And the probe
  kit's pinned `<name>-store.exe` call was accepted in run.ps1 too. Now the plain subset refuses
  every character outside ASCII in each PowerShell text it reads, NOCHANGE reads a powershell or
  pwsh switch spelled with any of those dashes as that switch, and the pinned call is taken in the
  probe kit's scripts alone (`ab7f328e`). The structure test also pins `$Brand` and
  `$Store` in every binding form, so `foreach ($Brand in ...)` fails (`e3b60cce`). pwsh 7.4.6 on
  macOS ran each hidden line and each dashed switch; Windows PowerShell 5.1 was not run. (9) The lone CR was closed in a shell's code string by one raw-text rule for
  every PowerShell text both checkers read (printable ASCII, tab, LF and CR LF alone; `da99c5d7`, `2af1d99b`), and three more forms that `--check` passed: a `$( )` in a
  double-quoted string or here-string holding a `(` in a nested string (PowerShell ends the `$( )`
  by counting every paren, so a line after it ran while the lexer read string interior), `&` or `.`
  on a here-string (`& @'<LF>reg.exe<LF>'@ add ...`, in run.ps1 and in a runkit.py `-Command`
  argv), and a quoted part after a `]`, `=`, `+` or `!` joined into one program word
  (`C:\Windows]"\..\reg.exe"`). Now the subexpression rule refuses the first; NOCHANGE refuses
  every `@` form after a call operator, a member call on a quoted name, a `.` joined to `(` or
  `$(`, a name built from a variable and PowerShell 7's background `&` before a command; and the
  plain subset allows a quote only after a word break or a `[Name]` cast's `]` (`5a6654aa`). pwsh
  7.4.6 on macOS ran each hidden program; Windows PowerShell 5.1 was not run. A later review
  found a whole-line `#requires` comment passing `--check` in run.ps1, in each probe script and in
  a runkit.py `-Command` string (PowerShell imports the modules it names, running their code,
  before the script runs, where the lexer blanks a comment), and `using module` and `using
  assembly` in run.ps1. Now the plain subset refuses, in the raw text and in both modes, any line
  that starts with `#requires` in any spelling (`ps_requires_lines`, which the structure test
  applies to every script and to every hook's PowerShell code and shell-form command), and NOCHANGE refuses `using
  module` and `using assembly` whatever they name (`90cdc8ca`). pwsh 7.4.6 on macOS
  ran the module each named; Windows PowerShell 5.1 was not run. Another review found the hooks' trailing arguments and the shell-form commands read by no rule: powershell.exe joins every
  argument after -Command into the code, but the test read an exec hook's args[5] alone, so an LF,
  a lone CR, a `;`, a `#requires` line or a smart quote in args[6] (allow.json's
  `hooks_exec_quoting`) or in the `shps` and `sh` commands passed every check, and pwsh 7.4.6 ran a
  line hidden there. (10) That was closed (`45154056`): the structure test reads
  every text a hook entry carries (`hook_texts`), an exec hook's code as every argument after
  -Command joined; allow.json's `hooks_exec_quoting`, `hooks_shell_ps` and `hooks_shell` are
  pinned by exact text; the quoting argument is the one text the raw rule takes outside ASCII,
  read instead as a comment to the end of the code (one line, no control or separator character,
  after code that ends outside every string and comment; pwsh 7.4.6 reads it as one comment token,
  `PwshTail`); each hook's code as it stands is held to the templates' rules (`hook_text_problems`);
  and the `shps` and `sh` commands are read as sh and PowerShell read them (a character allow
  list, the same words in both readings, and `tools/windows-kit`'s own shell reader for
  powershell.exe's arguments). Each form is planted, with every hooks.json built again from the
  planted allow.json; Windows PowerShell 5.1 was not run. A read of
  run-probes.ps1, log-hook.ps1 and register.ts at this commit found none of these forms used.
The probe kit's readers (PROBES and the probe `.cmd` reader) share the script-from-a-string,
alias, function, written-script, `start`-title and redirection gaps. A read of run.ps1, run.cmd
and runkit.py found none of these forms used to change the PC today (runkit.py's ctypes calls read the short path and the
code pages and keep the PC awake); a Windows run stays the real check.
PROBES reads a claude call on its own line and refuses one that goes on past it in any form (a
backtick, a string or here-string over lines, a block comment, an open bracket), so its claims
hold whatever the layout. It fails closed on a line that names claude anywhere and on a claude call's arguments as written: it refuses each form O-9's row lists (any
argument but a literal word, a quoted string with nothing to expand that Windows keeps whole,
`2>&1`, a bound `$env:PROBE_*` value after its own flag or the `--plugin-dir` value; the five
flags `--settings`, `--setting-sources`, `--allowedTools`, `--allowed-tools` and `--add-dir` on
the call; a line whose code ends in a backtick, `(`, a comma or a pipe; `claude.bat` and
`claude.com`; `PROBE_MODEL`, `PROBE_EFFORT` or `PROBE_MAX_TURNS` named anywhere but as those
values on a bound call), and it holds every probe script to the plain subset O-9's row lists, so
no static escape (a backtick, quoted parts joined into one word, `$(`, a variable joined to a
word, a braced name with an escape, a wildcard; cmd.exe's `^`, `%VAR%`, `!VAR!` and a `"` inside
a word) spells claude or a bound name past those literal rules. Not refused: any other literal
flag (such as `--mcp-config`, `--append-system-prompt` or `--permission-mode acceptEdits`: the
five are a deny list), an earlier assignment to another variable Claude Code reads that does not
name claude (such as `ANTHROPIC_MODEL` or `NODE_OPTIONS`) or to a bound `PROBE_*` variable
through a name built at run time in a form NOCHANGE does not list (the bound is read as the
variable's name, not its value, so such an assignment can carry any flag, the five refused ones
too), claude started through a name built at run time from values (concatenation, `-f`, a
variable's value, a `Get-Command` lookup) other than behind `&`, `.`, `Start-Process` or .NET's
`Process`, which refuse it (an alias or function made under a built name: `Set-Alias ('cl' +
'aude') x.exe`, then `& claude` runs `x.exe`; a `claude.cmd` written under a built name into
`$env:PROBE_OUT` and put first on PATH; a COM object or .NET call NOCHANGE does not list; the code another interpreter runs, `node -e`,
`python -c` or `bash -c`, or a program that runs a command line, `conhost` or `forfiles`), and
cmd.exe's characters in the probe folder's own path (`$PSScriptRoot` in the `--plugin-dir`
value, when claude is `claude.cmd`). How Windows splits a quoted argument again is read from
Windows PowerShell 5.1's argument passing and cmd.exe's rules, not seen on a Windows run.

## What the kit carries to the PC

The zip unpacks to one kit folder, `winkit` (`C:\winkit` on the PC), laid out so that the
steps' temp root lies in the kit folder but in no git work tree:

```
C:\winkit\                 the kit folder: the only place a run writes
  run.cmd, run.ps1, README.txt
  r\                        the snapshot: a git work tree of its own; the steps run here ({kit})
    .git\  KIT.json  kit\files.sha256  kit\files.mtime  kit\bin\  kit\python\
    tmp\golden\  .types\  plugin\  tests\  tools\ ...
  w\t\                      added by a run: the steps' TEMP, TMP and TMPDIR (outside r)
  w\rt\                     added by a run: the Perl suite's --repo-tmp (its tmp_base "repo"
                            cases, BH-6's child runs) and the replay's --fixtures-tmp (its copy
                            of the recording's fixture tree); outside r and outside w\t
  w\iso\                    added by a run: the steps' stand-in home (home\) and stand-in claude
                            (stub-bin\; claude-called notes a call), runkit.py's isolated_env
  w\run.lock                added by a run: held while it runs (one run at a time)
  logs\  logs-out\  gb  python-<arch>\     added by a run
```

An early kit had the snapshot at the kit folder's top, so its temp root `w\t` lay
inside the kit's own work tree: the helper named the project after the kit's repo (`winkit`),
refused roots in it (root-in-git) and `tools/build` refused an `--out` there (BASELINE groups
R2, S1, C3 and part of P1/P3). kit-verify now fails when the temp root has a `.git` in it or in a
folder above it, or a `.planning` folder in its path, and then no step runs.

A run leaves nothing in `r` and works there only where it must: every
work folder goes to `w\t` or `w\rt` but the temp folder of each replayed `tmp_in_repo` record
(378 of the d5 pair's 1,126), which helper-replay makes as `r\tmp\replay-<8 characters>` and
removes after its record. Those records were made with their case's temp folder inside the
recording repo's git work tree, the helper runs git there and the record's test trace holds
those git lines, so the folder must lie in a git work tree whose `tmp/` git ignores (replayed
outside one, 23 of 27 such records of AT-ST-13, AT-QA-07-08-skills, HT-JV-01 and
HT-VE-01 failed on a missing `git` trace line). The snapshot is such a work tree, and the one
the records were made in; that it must be the snapshot's is not shown (see "Why the kit's
snapshot is a git work tree"). The
Mac dry run watches `r/tmp` while the steps run and fails on anything else there (A-3).

- A snapshot of this repo at one commit (`git archive`: the plugin's source, its tests and
  tools, `brand.json`, the licence files), with a `.git` that holds that one commit alone (no
  history, no remote; author and committer `winkit`).
- The golden call records under `tmp/golden` (each test case's helper calls: inputs, outputs,
  fixture files). Today's records hold no Mac user name or home path (searched for both).
- `.types/claude-code.d.ts`, Claude Code's type declarations from the builder's machine (git-ignored
  here; `CC_TYPES_DIR`'s `claude-code.d.ts` when that is set). The builder refuses to build
  without them unless given `--no-types`: records of cases that need types (they read `$TYPES`)
  fail without them, and KIT.json then says `"types": false`.
- When given: native, stub or entry builds in `r/kit/bin` (none before R0b), python.org's
  embeddable Python in `r/kit/python`. With them the snapshot holds the test-stage marker
  `r/.store-test-stage` (after the 0.1.17 merge): a native helper's release build counts its
  `STORE_TEST_*` switches only where the folder three above it holds one (`native/src/seams.rs`),
  so the native steps' `__test` and seam calls work from `r/kit/bin`. The snapshot's `plugin/`
  never holds one. For the native helper the marker counts only when the user running the steps
  owns it (its owner SID is the helper's token user SID, `plat::fs::owned_by_me`): unpack the
  kit as that user, not from an elevated shell, whose new files the Administrators group can
  own. MSYS Perl's testgate is expected to be looser on the kit's noacl mounts, where Cygwin's
  stat reports the caller as every file's owner, so after an elevated unpack the Perl steps
  would keep their test switches and the native ones lose them. Not yet seen on the PC: the
  extra run's `x-msys-owner` prints what this gives in Git Bash:
  `perl -e 'print +(lstat "C:/Windows/System32/kernel32.dll")[4], " $<\n"'` (two equal numbers, its
  `verdict: equal`, mean MSYS compares no owners there; "One-off checks at the next Windows run",
  check 6, for the hand run when the extra run did not run). The `native-test` step's
  stage-gate line checks the native side over the kit's helper.
- `r/KIT.json` (kit format 2: the snapshot in `r`; commit, branch name, build time, the
  builder's OS and architecture, counts), `r/kit/files.sha256` and `r/kit/files.mtime` (every
  file by its path from the kit folder: `run.cmd`, `r/brand.json`); a unit test checks that
  `KIT.json` holds no user path. `KIT.json` also gives the zip's file count
  (`zip_files`: the listed files, the three lists and the snapshot's `.git` files) and those
  `.git` files (`git_files`), which `files.sha256` does not list; kit-verify counts them after
  the unpack (`UNPACK:`).
- The zip (`--zip`) names every folder in an entry of its own (stored, no data, the folder's
  mode and the MS-DOS folder bit) right before the first entry under it, the kit folder
  `winkit/` first and the snapshot's empty `.git` folders too, so Windows' tar.exe (bsdtar)
  makes each folder from its entry before it writes a file there. Older kits held files only (a unit test, `test_zip_folders_first`, holds the order; the `ZIP:`
  line counts files and folders).

## Owner steps

| Step | Where | What | Time | Unblocks |
|---|---|---|---|---|
| O-1 | PC | Note the PC's Windows version and whether it is x64 or ARM64 (Settings, System, About), and whether Git for Windows, Python and Claude Code are installed | 5 min | what a run does today: the baseline, the PC's facts for the Windows items, the portable scenarios with the Perl helper, the launcher cases' static check (`cases-check`) and its sh-shim cases under Git Bash (`cases-sh`). Not yet without -Probes: the probes (the probe kit exists, O-9; not run on Windows yet), the Windows entry cases (the SPEC.md §11 stub .exe and the entry, both RW), the mod (no kit step runs it) |
| O-2 | PC | Only if the PC has no Python 3.9 or later: install it the normal way (python.org's installer, or `winget install Python.Python.3.12`); the `py` launcher it installs is enough | 5-10 min | every step (without Python the run brings back facts alone) |
| O-3 | PC | Done: Git for Windows is installed on the Windows PC, so no no-Git run is possible there and the no-git-bash answers mean "Git off PATH" (the true no-Git case waits for Windows CI once the repo is public). On another PC without it: install it the normal way (git-scm.com's installer with its defaults, or `winget install Git.Git`) | 0 min on the Windows PC (5-10 min on a PC without Git) | the git-bash variant: shim-suite, replay-perl, scenarios-perl, cases-sh, perl-suite |
| O-4 | Mac | Ask the agents for the kit (agent steps A-1 to A-4), get back the zip's path, its kit id and the dry run's PASS line | 5 min | the run itself (agents need 40-60 min for A-1 to A-4) |
| O-5 | Mac, PC | Copy the kit zip (about 21-24 MB with today's records) to the PC with the kit's two documents, by any means (a USB stick, a network share), into the PC's Downloads | 5-15 min | O-6 |
| O-6 | PC | In PowerShell (every owner command is PowerShell: cmd.exe `%VAR%` lines fail there): `$z = "$env:USERPROFILE\Downloads\<name>-winkit-<id>.zip"`, then `(Get-FileHash $z -Algorithm SHA256).Hash`, which must print the kit's sha256 (the kit's documents give it, in capitals), then `& "$env:SystemRoot\System32\tar.exe" -xf $z -C C:\`, then `(Get-ChildItem -Recurse -File -Force C:\winkit).Count`, which must print the zip's file count (KIT.json's `zip_files`; the documents give it) with no tar error above it: a smaller count is an unpack that stopped early (tar.exe once stopped at an add-on zip's last entry, `r/.git/refs/heads/<branch>`, and the add-on's kit check, which lists no `.git` file, passed). Stop then, delete `C:\winkit` and unpack again. kit-verify counts the same files (its `UNPACK:` line) and runs nothing when one is missing, and the zip names every folder in an entry of its own before the files in it (a zip of files only is what stopped early). (Or `-C C:\Users\Public`; the full path, because a GNU tar earlier on PATH cannot read zips; not into a folder inside a git repo, which kit-verify refuses; and not under the user's own profile folder: on the Mac the home rule refuses a kit folder in the real home (a dry run did), and a step on Windows knows the tester's profile too (see "What this route does not cover"; not run on Windows yet); a kit unpacked under the profile is untested, and kit-verify does not check where the kit was unpacked, so this stays a rule for the tester, not a check; `C:\winkit` and `C:\Users\Public` lie outside the profile). It makes `C:\winkit`, with the snapshot in `C:\winkit\r` ("What the kit carries"); delete an older `C:\winkit` first (O-11): kit-verify fails on files the kit does not list (outside `r\tmp\`, or in `r\tmp\golden`), which an older kit left behind, a kit of the flat layout too. Use that tar: it restores each file's time, which the replay compares (see "Why the kit's snapshot is a git work tree"); Explorer's "Extract all" may keep only the zip's DOS time (local time, to 2 seconds) [I]. `kit-verify` checks every file's time to the second: if it fails, run.cmd stops at once and says so; copy the zip again and repeat this step. If only file times differ again (the sums all match), start `run.cmd -AcceptTimes` at O-8: the steps run, kit-verify shows WARN with the count, and the baseline reads failures of records that read fixture times with that in mind | 2-5 min | O-8 |
| O-7 | PC | Only for the probes (O-9): Claude Code installed the normal way and logged in to the tester's account, if it is not already; check that `claude --version` answers in PowerShell | 5-15 min | O-9 |
| O-8 | PC | Keep the PC plugged in and, on a laptop, the lid open. Close every Git Bash window and start no other run, then check in PowerShell that no Git Bash or Claude Code program runs: `Get-Process bash, sh, mintty, claude -ErrorAction SilentlyContinue` prints nothing (close what it lists; WSL's `bash` launcher counts too; where the kit's documents start a PC session, that session's own `claude` is the one line allowed, and they say so). Runs must not overlap, of this kit or of another copy (Git for Windows' MSYS runtime shares its mount table and its process table between every MSYS process of the user; a second kit's perl-suite once ran beside the first kit's replay and its counts could not be used). run.ps1 refuses a second run while one is running (exit 4): in the same Windows session by a named mutex (a run of this kit or of another copy), and of the same kit from any session by the kit's `w\run.lock` (run.ps1 holds a lock on it while it lives and checks runkit.py's own lock on it), both before it rebuilds `gb` or writes its facts; a run of another copy in another session (another user, Remote Desktop) is not seen, so do not start one. Double-click `C:\winkit\run.cmd` (or, in PowerShell, `Start-Process C:\winkit\run.cmd -ArgumentList '-Quick'`, which leaves out the Perl suite) and wait. The Perl suite runs alone: in the full run, or as `Start-Process C:\winkit\run.cmd -ArgumentList '-Only','perl-suite'` after the `-Quick` run has printed DONE, never beside it. `-Skip replay-native` is not needed: at `--round R0b` it passes with 0 replayed in seconds. The run asks Windows not to sleep while it lasts (a request of the run's own process, no setting changed; `01-facts.json`'s notes say whether Windows took it); the screen may still turn off. The window prints each step and its result; a step over a minute prints "still running" lines; at the end it prints DONE and the zip's path, and opens that folder | about 101 min on the Windows PC: PC times measured on a Windows PC: main run 101.1 min, of it replay-perl 83.9 min and perl-suite 14.1 min (so run.cmd -Quick about 87.0 min); extra run 1.9 min (the seven extra steps); probes run 5.3 min. These come from `tests/windows/kit/times.tsv` (`tools/windows-kit --times`): check rule TIMES renders this cell's first figure (the main run in whole minutes) and holds the cell, O-9's, README.txt and "Times" to that file; the earlier runs' times are in "Times" | the baseline's first two deliverables; Windows test rows 1, 2, 3 and 6 as far as "Coverage" says; the PC's facts for the Windows items |
| O-9 | PC | Only when the probe kit exists and the tester agrees to spend tokens on it. In PowerShell: `Start-Process C:\winkit\run.cmd -ArgumentList '-Probes','-Model','<model>','-Effort','<effort>','-MaxTurns','3','-Only','probes'`. The `bash-tool` session (git-bash variant only; P-W8 and the Bash-tool row of P-W3) runs only with `PROBE_BASH_TOOL=yes`: first run `$env:PROBE_BASH_TOOL = 'yes'` in the same PowerShell window (Start-Process passes that window's environment on, and the kit's run passes it to the probes). The kit's documents set it by default (the PC session's go.cmd sets it unless the tester says `no bash-tool`); run-probes.ps1 and `.github/workflows/windows.yml` keep it opt-in. Per variant, `run-probes.ps1` runs `claude --version` once and then its sessions, each in its own folder under the variant's output folder: `exec` and `forms` ask for the single word ok and no tools; `bash-tool` asks for exactly two Bash-tool calls (`echo winprobe-pw8` in the background, then the probe kit's sh logger in the foreground), and the kit grants it no permission, so each call runs only if the tester's own permission rules allow it (`tests/windows/probes/PROBES.md` says which rule would). The probe sessions run in the tester's normal Claude Code install and login, so they appear in the tester's own session history like any other session; the probe output goes to `logs\<run id>\probes\git-bash` and `logs\<run id>\probes\no-git-bash` (one folder per variant; `PROBE_VARIANT` names it) and comes back masked in this run's zip. With Git for Windows installed (the Windows PC), the no-git-bash answers mean "Git off PATH", not "without Git Bash" (see O-3). This is a second run in the same kit, started after the O-8 run has printed DONE (a run that overlaps another is refused): kit-verify checks the kit again (the dry run checks that a run leaves every kit file as built). The tester's own plugins, hooks and settings are active in these sessions; `01-facts.json`'s `claude_setup` records their counts (see "What this route does not cover") | about 5 min on the Windows PC (a probes run, both variants, `exec` and `forms`: the times line in "Times"; the opt-in `bash-tool` session adds a few minutes [E]); tokens on the tester's account: a kit run starts at most 5 Claude Code sessions (git-bash 3: `exec`, `forms` and `bash-tool`; no-git-bash 2: `exec` and `forms`), 4 without `PROBE_BASH_TOOL=yes`, each of at most `-MaxTurns` turns (3 by default): at most 5 x `-MaxTurns` model turns (15 at the default; 4 x `-MaxTurns`, 12, without the opt-in), about 6 to 7 when each session takes the turns its prompt needs (1 each for `exec` and `forms` in each variant, 2 to 3 for `bash-tool`). The kit caps sessions and turns, not the tokens of a turn; `claude --version` (once per variant) spends no tokens; Claude Code's own side requests, if it makes any, are not counted by `--max-turns` [I]. `run-probes.ps1` starts no session unless `PROBE_MODEL`, `PROBE_EFFORT` and `PROBE_MAX_TURNS` are all set under those exact names, the turn cap is 1 to 99 and every `PROBE_*` value is a plain word, and its sessions are the per-variant plan in `tests/windows/probes/allow.json`, each session block once at top level with no loop around or inside it, which `tests/windows/probes/structure_test.py` holds by each block's exact text. `tools/windows-kit --check` refuses, in the probe kit's scripts: a line that names a Claude Code settings file (`settings.json`, `settings.local.json`, `.claude.json`, `managed-settings`); a `.cmd` or `.bat` line that names claude; and a `.ps1` or `.psm1` line that names claude anywhere (whatever is around it but a letter, digit or `_`: `claude-code`, `claude(`, `claude>`, `$claude`, in code or in a string) unless it is one `& claude ...` call (or `claude ...` at a statement's start; `claude`, `claude.exe` or `claude.cmd`, or a path ending so; not `claude.bat` or `claude.com`), so it refuses claude named more than once on the line, claude on a line with `cmd`, `powershell`, `pwsh`, `Start-Process` or `Invoke-Expression`, and claude named other than as the program (in a variable, a string, a file name, `npx @anthropic-ai/claude-code`, `node` with Claude Code's `cli.js`). That call, unless it is `claude --version` or `claude -v` alone, is refused when it lacks `--plugin-dir`, `--max-turns $env:PROBE_MAX_TURNS`, `--model $env:PROBE_MODEL` or `--effort $env:PROBE_EFFORT`; gives one of those three twice or `--plugin-dir` twice; bypasses permission prompts (`--dangerously-*`, `--permission-mode bypassPermissions`) or names a setup subcommand word (`plugin`, `mcp`, `config`, `update`, `install`, ...) anywhere; gives `--settings`, `--setting-sources`, `--allowedTools`, `--allowed-tools` or `--add-dir` on the call, in any spelling (quoted, `--flag=value`); has an argument other than a literal word (letters, digits and `_ . / \ : = + -`), a single-quoted string or a double-quoted one with no `$` or backtick that is not empty and holds no `"`, no `\` at its end and none of `& \| < > ^ %` (Windows PowerShell 5.1 does not escape those, so Windows would split the argument again, and `claude.cmd` goes through cmd.exe), `2>&1`, a bound `$env:PROBE_*` value right after its own flag, or the `--plugin-dir` value (such a literal, or `(Join-Path $PSScriptRoot <literal>)` with no `\` at its end, not starting with `-`), so a bracketed, array, splatted or variable argument and a scriptblock fail. Any claude call, `--version` and `-v` too, is refused when its line's code (a trailing comment cut) ends in a backtick, `(`, a comma or a pipe. A line that names `PROBE_MODEL`, `PROBE_EFFORT` or `PROBE_MAX_TURNS` (any case, in code or in a string) is refused unless it is a bound claude call that names each once, as its flag's value: an assignment to one could carry any flag into claude, the five above too (Windows PowerShell 5.1 does not escape a `"` in a variable's value, so Windows would split it again). Every probe script, like run.ps1 and run.cmd, is refused when it holds a CR with no LF after it (PowerShell ends a line, and a `#` comment, there). These rules read names as written, so every probe script is held to a plain subset (failing closed, so that no static escape spells claude or a bound name otherwise): in a `.ps1` or `.psm1`, no backtick outside a comment but a line continuation (a blank, then a backtick right before the line's end, outside strings; none on a claude line, nor one into a claude line); no quoted string joined to the text next to it (`cl'au'de`, `--sett'ings'`); no `$(` outside a single-quoted string (`"cl$()aude"`); no variable whose `$` comes right after a letter, digit or `_`, in code or in a double-quoted string (`cl${null}aude`); no braced variable name with other than letters, digits, `_` and `:` (``${env:PROBE`_EFFORT}`` fails); no command name with a wildcard (`claud?`, `claud[e]`); `&` and `.` call only a scriptblock or a plain literal path (letters, digits and `_ . / \ : + -`, quoted with blanks too, `(Join-Path $PSScriptRoot <literal>)` or `$PSScriptRoot\<literal>`), and `Start-Process` only such a path (so `& $c`, `& ('cl' + 'aude')` and `& (Get-Command cl*de)` fail); no `cmd`, `powershell` or `pwsh` (directly, through `$env:ComSpec` or through `Start-Process`: the code a shell runs is a string these rules do not read) and no .NET `Diagnostics.Process`. In a `.cmd` or `.bat`: no `^`; no `%` but `%~dp0` at a word's start and `%*`, `%0`-`%9` and `%~0`-`%~9` as a whole word (so no `%VAR%`, `%%i` or `cl%1aude`); no `!VAR!`; no `"` inside a word (`cl"au"de`). In every probe script: no `npx`, `pnpx`, `bunx`, `npm exec`, `pnpm dlx`, `yarn dlx` or `anthropic-ai`; see "Known check gaps". | the baseline's third deliverable (P-W1b to P-W10), Windows test row 4 and row 5 partly |
| O-10 | PC | Copy every zip in `C:\winkit\logs-out` (one per run: O-8 and O-9 make two) back to the Mac by any means (a USB stick, a network share) | 2 min | everything after the run |
| O-11 | PC | When no more runs in this kit are planned (and before unpacking the next kit), delete `C:\winkit`. If a `gb` folder is still in it (a run that was stopped), first run `cmd /c rmdir C:\winkit\gb` in PowerShell: `gb` is a link to Git for Windows and cmd's rmdir removes the link alone. Do not delete `gb` with Remove-Item; then `Remove-Item -Recurse -Force C:\winkit` | 2-5 min | a clean folder for the next kit |
| O-12 | Mac | Put the logs zips in any folder and tell the agents their paths | 1 min | agent steps A-5 to A-7 |

## Agent steps (on the Mac)

Before the run:

| Step | Command | Done when |
|---|---|---|
| A-1 | In a checkout with no `.types/claude-code.d.ts` (a worktree, say), first `export CC_TYPES_DIR=<a folder that holds claude-code.d.ts>` (the main checkout's `.types`); A-1, A-3 and A-4 read it. Records of the commit under test: `tools/golden-record --out <dir> --record-only` with no other suite running on the Mac, then `tools/golden-record --convert <the kept folder it prints> --out <dir>`, which may run beside other work (for the 0.1.17 case set about 23 to 24 min of suite, then 5 to 6 min of conversion; the suite runs alone and the conversion takes the suite's verdict from the kept `suite.json` (one that does not read is a FAIL, none at all a NOTE); a recording that runs `env -i` needs `.types/claude-code.d.ts` in its checkout, as CC_TYPES_DIR does not reach it, else AT-M3-14, -14b and -14c skip with their 34 helper calls; or `tools/golden-record --out <dir> --keep-raw` (if it is stopped while it converts, convert the kept raw captures with `--convert`)), or `tools/golden-record --convert <raw dir> --out <dir>` for kept raw captures. The reference pair is `tmp/golden-d8-r1` and `-r2` (recorded on the port with 0.1.17 merged, `--record-only` and the no-test-stage listing, 4,130 records each; at the recording's commit their compare gives `DETERMINISM: PASS (4079 records compared, 0 differences)`, a stock replay of d8-r1 passes with the port's replay tools (`REPLAY: PASS (4130 records: 4079 pass, 0 fail, 51 skipped; helper perl)`; before three replay-tool fixes it failed 33 records, 30 WIN-ID, 2 HT-PR-04 and GB-05's `#250/7/1`, each a replay tool gap fixed in tools/lib/callrec.py, tools/lib/isolate.py and tools/lib/normalize.py) and contract-files --all-recordings passes, so a kit or gate may use them as a passing reference (replay them from a checkout outside the macOS temp roots, as they were recorded: RRP-07-sweep-scope-real needs `repo-tmp-off-temp`, so from a checkout under one helper-replay counts its 2 records N/A): tests/golden/FORMAT.md "Reference pair"; the pair has Windows-safe folders and a `recording.json`, so a kit needs no conversion of its own (it still needs the recording's fixture times, below); it was recorded in a 54-byte checkout, so `records_repo_length` stays 54. Records of a later commit whose `plugin/` or cases differ from the pair's still need their own recording, made at the head the kit is built from. A recording lists each helper call it did not record with its reason (`not recorded: call <tag> (<reason>)`; d8's counts: 4,157 calls, 4,130 records, not recorded 3 kill, 2 no-test-stage (HT-TG-01's steps 2 and 3, whose plugin copy has no test-stage marker), 19 runner-parent and 3 runner-self-test: tests/golden/FORMAT.md "Reference pair") and names a recorder fault in its MISSING line (`the call's note: recorder-failed: <why>`); a MISSING line without such a note means the recorder wrote nothing at all. A recording that ran a budgeted record at or over its own budget makes that record a load-dependent A-3 gate: a recording of `AT-E-02#13/2/1` at 8,971 ms against its 8,000 ms budget stopped its helper copying after four parts, and a replay on a lightly loaded Mac, which copies all five, FAILs it (helper-replay excuses a budget difference only when the replay itself ran at or over the budget). Check a recording's budgeted records before using it for A-3: record when the Mac is quiet (a 1-minute load average under 8) and check that no blob holds a `referenced-budget` row but those of `AT-E-02#13/3/1`, the third step, which sets a 300 ms budget on purpose. That step sets the sweep budget seam to 600000 ms from `27136655` on, so its part 6 is `ref-only` at the 50 MB cap on any host: tests/golden/FORMAT.md "Reference pair". Folder names must be Windows-safe, which golden-record writes since `58fd93d`: records written before it are refused by the build, so convert their kept raw captures again. Records made in another checkout also need that checkout's file times on this checkout's `tests/fixtures` (the kit takes each file's time from the builder's work tree, and the queue stub's time is part of `queue-state.json`'s key: 18 of today's records fail otherwise, AT-E-10 and AT-QA-02/03/05): copy them over the byte-identical files (`touch -r <recording checkout>/<file> <file>`), or, when the recording checkout is gone, set each byte-identical file's time to its records' `recording.json` `fixtures.files[<path>].mtime_ns`, until golden-record stores fixture times with the records | `GOLDEN RECORD: PASS`; no fixture file whose time differs from the recording checkout's: in bash or zsh on the Mac, `diff <(cd <recording checkout> && find tests/fixtures -type f -exec stat -f '%m %N' {} + \| sort) <(find tests/fixtures -type f -exec stat -f '%m %N' {} + \| sort)` prints nothing (or only lines of files whose bytes differ between the two checkouts); without the recording checkout: every fixture file's bytes, exec bit and mtime equal its `recording.json` entry |
| A-2 | `tools/windows-kit --check` | `WINDOWS-KIT: PASS` (no WARN: the probe kit is there) |
| A-3 | With `CC_TYPES_DIR` set as in A-1 (the build refuses to go on without the type declarations; `--no-types` is for tests of the kit, not for A-3): `tools/windows-kit --dry-run --records <dir>` (25-60 min, with the Mac's load; it makes `wkd-XXXXXXXX` in `$HOME`, or in the Mac's shared users folder, outside any git work tree and, since the home rule (`a9c0a527`; the --repo-tmp refusals from `fca1b4c3`), outside the Mac user's real home: run it under a fake HOME, which lies under the macOS temp roots, so the tool takes the Mac's shared users folder; so the unpacked kit's snapshot path (`<folder>/winkit/r`) is no longer than the recording repo's, as `C:\winkit\r` is, and removes it at the end; a first try, with `--out` in a folder of the Mac user's real home, failed 83 Perl suite cases at set-up (`run.pl: refused to start /usr/bin/git: GIT_CEILING_DIRECTORIES ... lies in the real home`) and `AT-WB-12 (helper half: notice claim)#113/8/1` (refused by the home rule: its `../x` names the replay's own padding folder); `--keep` keeps it; when neither folder gives a path that short it takes the first of them at any length, and its PASS line then says how many in-repo records it EXCUSED; it stops when neither is writable, outside the macOS temp roots and outside any work tree), or with `--out <a new folder outside the macOS temp roots, any git work tree and the Mac user's real home>` whose `<folder>/winkit/r` is no longer than KIT.json's `records_repo_length` (kept at the end). It unpacks the zip into the folder as the PC does (`<folder>/winkit`, the snapshot in `r`) and checks that the kit's default temp root (`winkit/w/t`) lies in the kit folder, outside the snapshot and in no git work tree; the steps then run with that `w/t` as their temp root (TEMP, TMP and TMPDIR), as on the PC (no `--tmp`). The records were made under the Mac's system temp folder, and the steps fail the records that fail under a temp root outside it, on both machines: the 9 records of replay-perl's `mac_fails` in steps.json ("Records of the Mac recording"; a full dry run under `w/t` at `4eb8f617` with those records, `REPLAY: FAIL (1124 records: 1069 pass, 9 fail, 46 skipped)`, failed exactly those 9, and a Windows run failed the same 9 with the identical first FAIL line). replay-perl runs `helper-replay -v`, so a failure prints every difference, and each listed record holds a regex per printed line (its FAIL line's text, then each continuation line; `-v`'s time line is set aside). The dry run wants that list exactly: a replay failure not on it, a listed record whose printed failure is not its regexes line for line (another FAIL line, a difference more or fewer), or a listed record that passed fails it, as do a REPLAY line whose fail count is not its number of FAIL lines, one with an N/A record or another skipped count than steps.json's `mac_skipped` (46 with the d5 records, 39 with the d6 records at `3ab9c006`), and a WARN line of pid-1 records not run; each listed `<case>/<call>/<n>` must name one record of the records. A known-red step's `mac_fails` (none today) names cases instead, each with a regex of a line of its first failing step, as tools/check's KNOWN_RED does; those names are not checked against anything but whether the case fails, so a misspelt one shows only as a listed case that did not fail. Other sessions' suites may run at the same time: the dry run's steps run in the unpacked kit, a checkout of its own, with a temp root of their own (the steps' TEMP, TMP and TMPDIR), and no suite reads or writes a shared recordings folder. A step that fails on a timing limit under the Mac's load is rerun alone before it counts as red, and the dry run is then run again. It imports the run's logs into `tmp/windows-runs/<run id>/` and keeps them: the Mac baseline of that commit and those records (`run.json` says `dry_run`). It checks the kit once more after the steps. `--check` and `--dry-run` never import runkit.py into their own process: they run its static rules (NOCHANGE, KITONLY and the rest) on its text first, `--dry-run` on this repo's copy and on the unpacked kit's copy, and only once they pass does a child Python load it (a fake home and, on the Mac, the OS write sandbox); `--dry-run` then runs the unpacked runkit.py itself, as the PC does, with a fake home but without the OS write sandbox | `DRY-RUN: PASS` (its text names the expected failures of `mac_fails` it matched) with no EXCUSED count (a NOTE line and an EXCUSED count mean no short kit path was possible: the in-repo records were not shown), no PARTIAL (`--only`, `--skip` or `--quick` left steps out) and no "no type declarations"; perl-suite's line shows no case beyond tools/check's KNOWN_RED; "kit-verify after the steps: PASS"; for the steps and for the extra run, "nothing left in the snapshot's tmp/ outside tmp/golden/" and the watch line, "the snapshot's tmp/ held only tmp/golden and N tmp_in_repo record folder(s) (replay-*)" |
| A-4 | `tools/windows-kit --build --records <dir> --out <folder outside the repo> --zip` (same commit and records as A-3), plus `--python-embed <zip>` if the tester prefers the embeddable Python to an install, and `--bin <exe>` for each native, stub or entry build there is (none before R0b), each named as the kit wants it: `store-windows-<arch>.exe`, `stub-windows-<arch>.exe` or `<name>-store.exe` (brand.json's name: `afk-compact-store.exe`; the zip is `afk-compact-winkit-<kit id>.zip` the same way). With `CC_TYPES_DIR` set as in A-1. Give the tester the `ZIP:` path, the kit id, the zip's sha256 and its file count (the `ZIP:` line's files, KIT.json's `zip_files`: O-6 checks both on the PC), with the kit's two documents written as "The kit's documents" says | `KIT: BUILT` and `ZIP:` lines, no "NOTE no Claude Code type declarations" line, and KIT.json `"types": true`; `tools/windows-kit --times <the kit's OWNER-STEPS.md> <its WINDOWS-AGENT-HANDOFF.md>` prints `TIMES: PASS` |

After the run:

| Step | Command | Done when |
|---|---|---|
| A-5 | `tools/windows-kit --import <logs zip>` for each zip; it unpacks into `tmp/windows-runs/<run id>/`, sub-folders kept | `IMPORT: OK`, and the commit is "in this repo, on <a branch>" (not "on no branch or tag": rebuild such a kit at a commit a branch holds) |
| A-6 | Read `RESULT.txt` (with its MASKED counts: a name that is also a common word shows as a high count), `steps.tsv`, `01-facts.json` and each step's log; a no-Python run brings `run.json`, `01-facts.json` (run.ps1's facts under `windows`) and `RESULT.txt` alone. Compare each step with the A-3 Mac baseline of the same commit and records: a case or record that failed there too is Mac-red (perl-suite's line in the A-3 log names any case beyond tools/check's KNOWN_RED), not a Windows result; a failure in "Expected PC failures" below gets that class unless its log says otherwise. Fill the baseline: `tests/windows/BASELINE.md` (perl-suite's per-case results with a cause class for each failure; replay-perl's FAIL lines), the PC's facts that answer the Windows items (long paths for W-PATH-6, Smart App Control state for P-W10, Defender mode, code pages for W-ENC), and, after O-9, `PROBES.md` from the run's `probes/` folder and the `platform.json` statuses from `proposed` to `probed` where a probe answered | every step has a status; every NOT RUN has its reason; every failure has a cause class |
| A-7 | A step that failed for a kit reason (a missing file, a step that cannot start, a mask that held a log back) gets a fix and a new kit; it never gets remote access to the PC | the next kit fixes it |

## The kit's documents

Each kit goes to the PC with two documents beside its zip: `OWNER-STEPS.md` (the tester's steps)
and `WINDOWS-AGENT-HANDOFF.md` (what the PC's own Claude Code session runs: `go.cmd`, `wait.sh`
and the report). They name the tester's folders and the run, so they are not tracked here: each
kit's builder writes them from the previous kit's two documents and this runbook. What a fix of
one kit's documents must keep in the next is listed here, so a new kit does not bring an old
mistake back:

- **Times:** the only measured PC times are the times line in "Times", quoted whole
  (`tools/windows-kit --times` prints it); a "How long" table keeps no measured column of its
  own, and every other time in minutes or hours, the tester's own part too, is marked [E] (an
  estimate) or [D] (a past measurement) right after it; a limit or a poll interval is
  written in seconds or in a code span. A-4 checks both documents with `tools/windows-kit
  --times <OWNER-STEPS.md> <WINDOWS-AGENT-HANDOFF.md>`, which fails on the line missing, on a
  copy of one of its figures outside it and on an untagged figure, and on a cmd.exe
  `%NAME%` outside a fence marked `bat` or `cmd` (rule SHELL, below).
- **Reading `00-kit-verify.log`** (the handoff's "confirm it started" step): its last line is
  the verdict, `KIT-VERIFY: PASS` (`WARN` only after the tester chose `-AcceptTimes`; anything
  else: report to the tester and stop). `RUN FOLDERS: ...` is a count, not a verdict (on a fresh
  kit `w/t 0, w/rt 0, r/tmp 0`), noted for the report.
- **Token spend:** the four probe sessions (`exec` and `forms`, both variants) cost $0.40
  together on a Windows run: one turn each, $0.09-0.105, about 40k input tokens (mostly Claude
  Code's own system prompt, written to the cache) and 4 output tokens (`probes/*/session-*.txt`
  of that run). A kit that runs the same four says about $0.40 [E], in OWNER-STEPS' probe step
  and in the handoff's probe paragraph, never the Mac's $0.16 per session; the PC session
  itself spends tokens too (not measured). The kit runs five by default (the `bash-tool`
  session too): its 2 to 3 turns at $0.09-0.105 a turn put the five at about $0.60-0.75 [E]
  (the bash-tool session has never run, so its cost is not measured), still within the kit's
  bound of 5 sessions and 5 x `-MaxTurns` turns (15 at the default).
- **Temp folders:** a kit whose `steps.json` gives the replay `--fixtures-tmp` works in
  `r\tmp` only for the replay's `tmp_in_repo` records (`replay-*` folders, each removed after
  its record); the fixture copy and BH-6's child runs work in `w\rt`.
- **The handoff's files:** two files, `go.cmd` and `wait.sh`. go.cmd's part 2 is
  `powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\winkit\run.ps1 -Extra` (no `xg`
  link and no `%PY%` call: run.ps1 finds Python and Git for Windows, links `gb` and writes the
  facts; `XRC` is its exit code); part 3 looks for claude where `go-probes.cmd` does, the
  WinGet links folder too (`set CW=winget`, the `if exist
  "%LOCALAPPDATA%\Microsoft\WinGet\Links\claude.exe"` PATH line, `where claude >nul 2>&1 &&
  goto prun`); the tester installs the CLI with `irm https://claude.ai/install.ps1 | iex` (the
  desktop app's bundled Claude Code is on none of the places searched, so with it alone part 3
  writes `noclaude`); the sign-out resume line keeps `--model sonnet --effort medium`. Each
  run's zip holds `events.txt` ("What the logs zip holds") and the kit's own `kept/` listing
  quotes x-d12-keep's and x-wfs2-keep's kept folders, so the report does not read, list or
  quote the kept folders under `C:\winkit\w\t` and gives no `# kept` lines; it says whether
  `C:\winkit\w\iso\stub-bin\claude-called` exists and what `p.claude` holds, quotes x-cwd-abs-path's
  lines and x-lock-helper-killed's FAIL or PASS line in full, gives x-st04-alone's TIME and FAIL
  or PASS lines, and gives x-slow-re01's and x-slow-ve01's `TIME` lines, whose `call N ms` is the
  call's time (their `steps.tsv` seconds also hold helper-replay's start-up and its post-call
  work: 50.6 s held a 735 ms call). It also quotes x-hook-gb's `# passed ...` line and each
  `not ok` line in full (HOOK-LAZY-02's result is for the release), x-xgen's `CHECK
  xgen:` line, or the last `$ ...` line and the traceback's last line where it stops before one,
  and x-msys-owner's four lines, saying whether the kit was unpacked from an elevated shell. The
  probe paragraph names the entries `exec-d18` (SessionStart, Stop, SessionEnd: `${CLAUDE_PLUGIN_ROOT}` inside an exec command) and `exec-end` of the exec session, and
  `sh-end` of the forms session (SessionEnd timing, 8 s of ticks: a session may end up to that
  much later [I]); these entries add no session and no turn (the four sessions about $0.40 [E];
  the default `bash-tool` session, below, makes five, "Token spend"). The clean-up removes an
  old `xg` link first with `cmd /c rmdir`, never with PowerShell.
- **AT-ST-04:** `AT-ST-04 (RRP-05 cross-session finish via an ended- record)#92/2/1` is read by
  its `replayed in` time ("Expected PC failures"); the report also gives `x-st04-alone`'s TIME
  and FAIL or PASS lines, and OWNER-STEPS' "Mac dry run" says that this step classes a PC FAIL
  of it.
- **Slow calls and the probe step:** the handoff's slow-call item quotes the `TIME`, `FAIL`,
  `TIMEOUT` and `replayed in` lines of x-slow-re01's and x-slow-ve01's logs (a passing record's
  `TIME` line is what it needs); the handoff's probe step says: if the tester says the window
  printed `got the agent's shell environment`, ask them to delete
  `C:\winkit-agent\go-probes.refused` and double-click `C:\winkit-agent\go-probes.cmd` in
  Explorer themselves, and its Bash rule reads "with no PowerShell tool, the checks and the
  explorer.exe line are the only Bash calls, each wrapped as `powershell.exe -NoProfile -Command
  '...'`; after the explorer.exe line use Read and Glob only until the tester types done"; both
  documents give one tester time, "about 15-25 minutes [E], then leave", and for the CLI check
  "2 min [E]; 5-10 min [E] if it needs installing"; and the handoff's kit layout describes `w\rt`
  as the Perl suite's cases, its BH-6 self-test's child runs and the replay's fixture copy.
- **Add-ons:** a release add-on (a zip with its `ADDON-STEPS.md`) goes beside the kit's
  documents unchanged (sha256 checked against the add-on builder's copy), as an optional last
  part after go.cmd's `all.done`, with the tester present: its x3.cmd needs only
  `C:\winkit-agent\all.done` (go.cmd writes it on every path) and refuses a second start,
  `MSYSTEM`, `CLAUDECODE` and a space in its path. Its check 4b also needs
  `C:\winkit-agent\p.claude` (go.cmd writes it when it finds claude for the probes) and no
  `no-probes`. The documents say which kit the add-on was built with and what it adds in time ([E]), and the tester's clean-up removes an old `C:\winkit-x3` (its `gb` link first).
  The add-on is built outside this repo (its builder and its x3 scripts are not here), so its
  own fixes (x3-verdict's `X3 SUMMARY` line in its RESULT.txt; x3-claude-pid.pl matching MSYS
  pids against PID and PPID and the native pid against WINPID only, since an add-on run listed
  an unrelated svchost.exe there) belong to the add-on: a kit's documents say which add-on
  version they carry and whether it has them.
- **Stand-in claude and the home rule on Windows:** every step but the opt-in probes runs under
  runkit.py's isolated_env: HOME, USERPROFILE and XDG_CONFIG_HOME in `w\iso\home`, no CLAUDE_*
  or ANTHROPIC_* name but CLAUDE_CODE_GIT_BASH_PATH, a stand-in claude first on PATH in
  `w\iso\stub-bin`, and the PATH folders holding a claude.exe dropped. The documents list
  `w\iso` in the kit layout, and the handoff's report says whether
  `C:\winkit\w\iso\stub-bin\claude-called` exists (a test step tried to start Claude Code). The
  step also gets `ISOLATE_REAL_PROFILE` (the tester's profile), APPDATA and LOCALAPPDATA in
  `w\iso\home\AppData`, and HOMEDRIVE and HOMEPATH naming that home. No other value names the
  profile except PATH, `CLAUDE_CODE_GIT_BASH_PATH` and the temp root (`TEMP`, `TMP`, `TMPDIR`),
  which stay as they are; `facts`' notes list the names dropped and cut. The text rule inside the
  step counts the profile a real home (see "What this route does not cover"). None of this has
  run on Windows.
- **One-offs read by hand on the PC** (all reads): the kept replay folder's `c131\home` is empty
  (D-12-roots-budget's replayed call wrote no watch row) and its `c131\bin\git` is AT-E-01's
  slow-git shim (it sleeps `GIT_SLOW_SECONDS`, 3 s by default, then runs git), so the record runs
  the helper against a git slower than its 2 s git budget; the two W-FS-2 scenarios'
  kept folders (two `scen-*` folders under `w\t`) each hold a full `.watch` and a `last-stop` with the
  fixture's time, so the hook did write; the System log holds no Kernel-Power, Time-Service or
  Kernel-General 1, 12 or 13 event in the main run (no sleep, no clock change logged); the
  add-on's `c1` and `c2` hold both `räume` and its double-encoded twin (0.1.4's RF-1; a 0.1.11 run
  found none double-encoded); `C:\h` holds one test session's rows and `C:\tracked` and
  the `C:\tmp\store-h-*` folder an earlier report named do not exist; without Git on PATH `bash` is WSL's
  `WindowsApps\bash.exe` launcher with WSL's Ubuntu running; and `w\iso\stub-bin\claude-called`
  holds three `claude --version` calls (written during the main run; which step made them is
  open). What these settle is under "Times". Removing `C:\h` stays the tester's (the handoff
  never deletes it), and the documents still delete the old `C:\winkit`, `C:\winkit-agent`,
  `C:\winkit-x3` and `C:\winkit-x4` folders before the unpack (their `gb` and `xg` links first,
  with `cmd /c rmdir`).
- **PowerShell only.** The tester runs PowerShell, where cmd.exe lines (`%VAR%`) fail, so every
  owner command in both documents is PowerShell: `$env:NAME`, never `%NAME%`; the zip's hash
  with `(Get-FileHash $z -Algorithm SHA256).Hash` (in capitals; no `certutil`); the unpack with
  `& "$env:SystemRoot\System32\tar.exe" -xf $z -C C:\` (Windows' own bsdtar: a GNU tar earlier
  on PATH cannot read zips, and Explorer and `Expand-Archive` keep no file times); a `.cmd` file
  started with `Start-Process` (its arguments with `-ArgumentList`); a link removed with `cmd /c
  rmdir`, never `Remove-Item`. Text that is a `.cmd` file's (go.cmd's) goes in a fence marked
  `bat`: rule SHELL of `tools/windows-kit --times` (A-4) refuses a `%NAME%` anywhere else.
- **Copying files.** The kit zip and the two documents go to the PC, and each run's zip comes
  back, by any means (a USB stick, a network share); the documents say how.
- **The unpack is counted.** Right after tar, `(Get-ChildItem -Recurse -File -Force
  C:\winkit).Count` must print KIT.json's `zip_files` (the documents give the number, which
  the build's `ZIP:` line prints) with no tar error above it; otherwise stop, delete
  `C:\winkit` and unpack again (O-6). kit-verify checks the same count (`UNPACK:`), so a
  short unpack also stops the run before any step.
- **No Git Bash or Claude Code program before the start.** Before the main script starts
  (the PC session's go.cmd, or run.cmd by hand), the tester runs `Get-Process bash, sh, mintty,
  claude -ErrorAction SilentlyContinue`: it must list nothing but the PC session's own
  `claude` (one line, where a PC session runs the kit), else the tester closes what it lists and
  runs it again. WSL's `bash` launcher counts: `bash.exe` is not always Git Bash on this PC
  (WSL is installed on purpose). The PC has afk-compact 0.1.11 installed in the tester's
  Claude Code (its step 3), so a Claude Code session there, the PC session too, starts Git Bash
  processes for the plugin's hooks. Each git-bash step's log head records the live MSYS
  processes and warns when Git Bash's `/tmp` is not the kit's temp root (a process started first
  set it), and the documents say whether the plugin stays enabled for the run (the tester's
  call).
- **P-W8 by default.** go.cmd's probe part sets `PROBE_BASH_TOOL=yes` unless the agent
  finds `C:\winkit-agent\no-bash-tool` (the tester said `no bash-tool`): five sessions
  (git-bash: `exec`, `forms`, `bash-tool`; no-git-bash: `exec`, `forms`), at most 15 turns at
  `-MaxTurns 3`. The `bash-tool` session's second call runs only if the tester's own permission
  rules allow it (`tests/windows/probes/PROBES.md` names the rule); the documents say so and
  give its cost ("Token spend").

## What run.cmd runs

`run.cmd` starts `run.ps1`, which reads the PC's facts (registry and environment reads only),
reads the PC's architecture from `Win32_Processor` (passed on as `--arch`, so an emulated x64
Python on an ARM64 PC still runs the ARM64 builds), refuses to start while another run is
running (exit 4: run.ps1's mutex in this Windows session, and its lock on `w\run.lock` beside
runkit.py's own for this kit from any session), finds Python and Git for Windows and calls
`r/tests/windows/kit/runkit.py`. runkit.py takes the kit's run lock (byte 0 of `w/run.lock`; a
second runkit.py of the same kit exits 4 before it makes its logs folder), and
runs the steps of `r/tests/windows/kit/steps.json` in the snapshot `r`, in
this order, each once per variant: **git-bash** puts Git for Windows' `usr\bin` and `bin` first
on PATH; **no-git-bash** drops every folder of a Git for Windows install from PATH and unsets
`CLAUDE_CODE_GIT_BASH_PATH`. Both variants run without git's repository-location variables from
the PC's environment (`GIT_DIR`, `GIT_WORK_TREE`, `GIT_CEILING_DIRECTORIES`, `GIT_INDEX_FILE`
and the like; `01-facts.json`'s notes name the ones dropped), so a stray one cannot point the
steps' git at another repo. Each step has its own log and a time limit after which its whole
process tree is ended (`taskkill /T /F`). no-git-bash drops Git's folders alone, so another
`bash.exe` on PATH stays: on the Windows PC from a later run a bare `bash` there is
`<PROFILE>\AppData\Local\Microsoft\WindowsApps\bash.EXE`, WSL's app alias, a launcher of WSL's
Linux bash, not Git Bash (a Windows main run's `01-facts.json`, `variants.no-git-bash.which.bash`;
`wsl_bash_in_system32` false; `C:\Program Files\WSL\` on PATH in the probe run's hook environments). A step or probe that starts a
bare `bash` in that variant starts WSL (the probe mod's `mod-bash` ended with exit 127 there; WSL is on the PC on purpose, and a later run's read
found WSL's Ubuntu running),
while Claude Code's own hook shell still ran Git for Windows' bash (P-W2, P-W5 in
`tests/windows/probes/PROBES.md`).

The variant sets the step's own process environment. It does not always reach the helper:
`tools/helper-replay` gives the helper each record's own environment (recorded on the Mac: a
unix PATH in all of today's 1,115 records, 1,105 of them exactly `/usr/bin:/bin:/usr/sbin:/sbin`;
no TEMP, TMP or USERPROFILE in any) and adds only SYSTEMROOT, COMSPEC, PATHEXT and WINDIR on Windows. So the
replay rows' git-bash and no-git-bash runs differ only in what the step process finds, not in
what the helper finds; replay-perl works because Git's `bin\bash.exe` puts its own folders on
PATH [I]. `tools/helper-replay --scenarios` does pass the PC's PATH to the helper on Windows.

The replay steps name the stock Perl reference (`--reference`): for a refresh call whose git
index the recording kept, `tools/helper-replay` asks a replay of stock Perl what that index
becomes here (tests/golden/FORMAT.md). Its default runs the sh launcher itself, which Windows
cannot start, so every Windows replay names `cmd=<Git Bash's bash.exe> $PLUGIN/scripts/<name>-store`.
replay-perl gives the same text as its `--helper`, so it is the reference itself; replay-native
gives `<reference>`, which runkit.py fills with that command when the kit found Git for Windows
(in both variants: the reference is the oracle, not the helper under test, and gets the record's
own environment) and with `none` when it did not (those indexes then count as differences whose
note says why).

| Step | Variants | Runs | Serves | Today |
|---|---|---|---|---|
| `kit-verify` | - | every kit file against `r/kit/files.sha256` and its modification time against `r/kit/files.mtime`, to the second; that every file of the zip is there, the three lists and the snapshot's `.git` files too, against KIT.json's `zip_files` and `git_files` (`UNPACK: PASS`, or `FAIL` with the count found, the missing files named and "the unpack did not finish": no step runs, and `-AcceptTimes` does not lift it; an older kit says `UNPACK: NOT CHECKED`); and that the steps' temp root (`w\t`) and the Perl suite's `w\rt` have no `.git` in them or in a folder above them and no `.planning` folder in their path (`TEMP ROOT: PASS`, a line each; `-AcceptTimes` does not lift this one); when it fails, no step runs (each NOT RUN with kit-verify's reason: "copy the zip again and unpack it with tar" for the files, or the temp root that lies in a git work tree or a `.planning` folder, for TEMP ROOT: unpack the kit outside any repo, O-6), and the facts and this log are zipped; with `-AcceptTimes`, a kit whose sums all match but some times do not runs anyway (WARN with the count) and fails on a file the kit does not list outside `r/tmp/` or in `r/tmp/golden/` (an older kit unpacked into the same folder; delete it, O-11); a `RUN FOLDERS:` line counts what earlier runs left under `w\t`, `w\rt` and `r\tmp` (outside `r\tmp\golden`), counted and never removed: a failed case's kept folder is the triage's evidence (an earlier run's c170 was read by hand) and stays until O-11; the log's last line is its verdict, `KIT-VERIFY: PASS`, `WARN` (`-AcceptTimes`) or `FAIL`, below the `RUN FOLDERS:` count | a whole, unchanged copy with its times and nothing stale (a failed or time-losing unpack, or an old kit's leftovers, shows here, at once, not as test failures hours later) | runs |
| `facts` | - | Python, platform, which `bash`/`sh`/`perl`/`git`/`node`/`claude`/`pwsh`/`python` a step of each variant finds (`which`, read on the step's PATH, isolated_env's, labelled so by `which_view`; its `claude` is the stand-in in `w\iso\stub-bin`; an older kit read runkit's own PATH, so the PC's facts named the tester's `<PROFILE>\.local\bin\claude.EXE` there), where the tester's own `claude` is on runkit's PATH (`owner_claude`), their versions, the tester's `claude --version` (a version line, never a session; through `cmd /c` for npm's `claude.cmd`; never the stand-in, whose call `claude-called` would count), and in `notes` what a step's environment does with the tester's profile (on Windows: the moved names, the names dropped or cut for naming it, and what stays; names only), each variant's `git config --system --list --show-origin`, the Python flags (UTF-8 mode, isolated, stdout encoding) of runkit.py and of a step's `{py} -X utf8` against `PYTHONUTF8=1` alone, counts of the tester's Claude Code setup the probes run in (`claude_setup`: whether `CLAUDE_CONFIG_DIR` is set, whether the user settings file is there, how many plugins it enables, how many hook entries it has per event; counts only, no names or paths), the CPU count (`os.cpu_count`, and `NUMBER_OF_PROCESSORS`, `HOME`, `GIT_DIR`, `GIT_WORK_TREE` and `TZ` among the env keys when set; a set `TZ` panics the native helper's timefmt until R0b's W-TIME pin lands (D-19: jiff with its bundled tz database)), the device and inode numbers of the kit folder and of the temp root as Python's `os.stat` gives them and as Git for Windows' `usr/bin/stat -c '%d %i'` prints them (BASELINE H-5, R3), Git Bash's view (`msys`: the count of live `msys-2.0.dll` processes, `mount`'s lines with the `/tmp`, root and cygdrive ones apart, whose options show `noacl`, and `cygpath -u` of the temp root, with a note when it is not `/tmp/...`), every place the handoff's `go.cmd` and `go-probes.cmd` look for Claude Code's `claude`, in their order (`claude_places`: this process's PATH, the native installer's `%USERPROFILE%\.local\bin`, npm's `%APPDATA%\npm`, WinGet's links folder, true or false, and the version of the first one off PATH; the Claude desktop app's own copy of Claude Code is in none of them, so it does not count), and run.ps1's facts: Windows version and build, CPU architecture, model and logical processors (and a note when the Python's environment says another architecture), RAM, PowerShell version, execution policies, admin or not, long paths, Developer Mode (`on` or `off`), Smart App Control state, Defender mode, the antivirus products Security Center lists with their decoded state (`none listed` when it lists none; an earlier run read an empty text), the same four places for `claude` as runkit.py's `claude_places` (`claude_places` under `windows`), where a new PowerShell window of the tester would find `claude` (`claude_user_shell`: the machine's and the user's PATH as the registry holds them now, searched folder by folder, in each `claude.ps1` first and then `claude` with each PATHEXT extension, since PowerShell starts a script before an application of the same name in one folder, so npm's `claude.ps1` beside its `claude.cmd` is the one it runs [I]; the first match or `none`; a PATH entry with a missing drive or a character no path holds is skipped without a word on screen; a window started before an install keeps its old PATH), whether the Claude desktop app's folder `%LOCALAPPDATA%\AnthropicClaude` is there (`claude_desktop_folder` [I]: its usual place), code pages, the kit drive's file system, WSL's `bash.exe`, whether the user's PATH and this run's PATH hold `.local\bin`. Before each git-bash step its log head records the live MSYS processes, the `/tmp` mount and the temp root as MSYS spells it again, with a `WARN` line (on screen too) when that is not `/tmp/...` | facts for the Windows items; the baseline's context; the next triage's facts (FX-24) | runs |
| `cases-check` | no-git-bash | `tools/helper-replay --cases --check` | Windows test row 3 and row 6, static part only | runs |
| `shim-suite` | git-bash | `<sh> tests/launcher/shim-suite.sh`: the sh shim's own suite under Git Bash's `sh` (moved there by the 0.1.11 merge, bf14f422; tests/launcher/run.sh is now the release's launcher suite) | Windows test row 3, partial: the sh shim's own suite | runs (with Git for Windows) |
| `replay-perl` | git-bash | `tools/helper-replay --records tmp/golden --fixtures-tmp <fixtures_tmp> --helper "cmd=<bash> $PLUGIN/scripts/<name>-store" --reference "cmd=<bash> $PLUGIN/scripts/<name>-store" -v --jobs 4` (`-v` prints every difference of a failure, its time and a SKIP line per skipped record; `<fixtures_tmp>` is the kit's `w\rt` in the `C:/...` form, for the kit's own Python, so helper-replay writes its copy of the recording's fixture tree, `$FIX`, 1,039 files for the whole step, there and not in `r\tmp`; the temp folder of each `tmp_in_repo` record still goes in `r\tmp`, which must lie in a git work tree, and is removed after its record) | Windows test row 1 with today's Perl, partial; the baseline's second deliverable. The Windows replay rules are in (tools/lib/replay_os.py: only a mode's read-only bit compared, records Windows cannot hold N/A, the PC's PATH, TEMP, TMP and USERPROFILE); the 100 records that name pid 1 as Claude Code's process replay with a live stand-in for it (an MSYS bash here: `n/a:pid1` if it cannot start), and Git Bash's `/c/...` and the JSON-escaped `C:\\...` spellings of a path encode back to its placeholder (both replay rules, run on Windows: MSYS Perl's `kill 0` saw the stand-in and the `cygpath` aliases ran [D: an earlier run]; see "Expected PC failures") | runs (with Git for Windows) |
| `scenarios-perl` | git-bash | `tools/helper-replay --scenarios --helper "cmd=<bash> $PLUGIN/scripts/<name>-store" --helper-kind perl` | Windows test row 2 with today's Perl, partial: locks, appends and kills, the two W-FS-2 scenarios (judged against the native rule) and the port fixes. On Windows (with the 0.1.11 merge's three new scenarios and 0.1.26's auto-interrupt-race and auto-reserve-race) 17 of the 56 scenarios are NOT RUN under Perl. 16 are NOT RUN by rule: wait-int, wait-term and slow-child-hup (no signal the helper can catch yet, RW); lock-record-live, skills-run-int, wait-hup, pf-watch-roots-guard-unchecked and w-fs-7-child-null (unix only; the last also needs path_prepend stubs, and R0b's __test proc_run lines check the child's NUL on the PC); the four RW W-LOCK-4 ones (written ahead; `--round RW` runs them); `w-lock-4-native-meets-perl-record` and `pf-run-ms-deadline` (native only); and pf-git-optional-locks and slow-child-term (path_prepend: the runner keeps the system PATH on Windows, and there is no Windows stub). checkpoint-queue-term is NOT RUN at run time (no Windows sleeper stub until a follow-up of the portable scenarios, slice B/R2). 11 are KNOWN RED under Perl through their `windows` marks: 7 pf-* port fixes (pf-ascii-digits, pf-lone-surrogate-readers, pf-strict-forms, pf-trailing-newline, pf-unset-values, and the roots-guard log_dir pair pf-watch-roots-guard-logdir and -no-fallback: R1, D-3), lock-stale-start-time (Perl never breaks a native-win record), the W-FS-2 pair, and lock-held-no-record (P-W7: MSYS flock does not see the stand-in's LockFileEx hold and no Perl rule covers a hold that has no record yet, so it fails there for good; marked with its five failure lines). One that passes there FAILs with `drop the mark`, and that `windows` mark goes; for w-fs-2-foreign-reader rerun it alone first, since its mark rests on wall time. Of the 28 that run unmarked none is expected to FAIL [I: not run on Windows]: lock-holder-live (it passed on Windows on 2026-12-31) and lock-holder-killed, which refuses with lock-timeout there; auto-interrupt-race and auto-reserve-race (0.1.26); the 14 of a later run's tree; pf-begin-pin-lock-held, pf-cw1-no-sid, pf-cw1-skills-no-sid, pf-locale-quiet, pf-save-copy-folder and pf-since-real-dates, whose marks the 0.1.11 merge lifted because 0.1.11's Perl has those port fixes; report-name-concurrent (round R4), which 0.1.11's Perl passes since it takes the report name by an exclusive create (RF-10), so it binds both helpers; and the merge's keep-warm-state-writers, report-name-clash and restart-claim-race. A FAIL in one of these ten is a finding to triage, not a case for a mark. lock-helper-killed passed in a later run (3 kill_when hits); of the W scenarios w-proc-5-host, w-proc-5-host-written and w-path-6-long-path passed in a later run, and w-fs-7-devices failed only on the runner's own account check (its zip's `/tmp/...` path read as `C:\tmp`), which the runner now maps through Git's mount table (tools/lib/replay_os.py parse_mounts, MsysPaths.mounts: the helper's usr/bin/mount.exe, read once per helper). w-fs-7-devices is NOT RUN by its account-word need where the PC's account name cannot give the right answer. That is decided before the run from tools/lib/export_words.txt alone, never by the helper: a name of fewer than 4 or more than 32 characters or with a character other than a-z, 0-9, _ and -; one of the export's vocabulary words, such as root; a name made only of hex digits and 8 or fewer long; or a name that is part of a word of the scenario's reference export, such as mark (marker_line), test (test_mode) or sess (session). user, home, work and mary run. The reason names the word, and for a real-name word or host name only what kind of name it is, never the name. Otherwise it must give exactly one WITHHELD rows line, and the runner FAILs it, naming the file, for any other identity withholding, a manifest refused for identity, or a report zip file that holds a name the OS gives [I: not run on Windows]; see "Expected PC failures". | runs (with Git for Windows) |
| `cases-sh` | git-bash | `tools/helper-replay --cases --shell <sh>`: the launcher conformance cases against the sh shim under Git Bash's `sh`, staged the unix way with the sh stub helper, so no stub .exe | Windows test row 3: the Git Bash shim cases (the windows-tagged cases are the entry's and print NOT RUN) | runs (with Git for Windows; on the PC once the fix `2813354` is in the kit's commit: before it the runner stages the shim for the Windows entry and the step fails there) |
| `cases-entry` | no-git-bash, git-bash | `tools/helper-replay --cases --entry kit/bin/<name>-store.exe --windows-routed <windows_routed> --stub kit/bin/stub-windows-<arch>.exe` (`<windows_routed>`: the kit's `src/native/routing.json` flag, 0 or 1, so the routed Windows target rows run) | Windows test rows 3 and 6, partial: no `--test-entry` yet; no `--routing` (its one-round no-op goes in the first round after the entry cases and the Windows CI merge) | NOT RUN: the Windows entry and the SPEC.md §11 stub .exe are RW work (the stub is built in Rust with the entry) |
| `replay-native` | no-git-bash, git-bash | `tools/helper-replay --records tmp/golden --fixtures-tmp <fixtures_tmp> --helper cmd=<kit>/kit/bin/store-windows-<arch>.exe --round R0b --reference <reference> --jobs 4` (each slice sets its own round; `<fixtures_tmp>` as in replay-perl) | **provisional**: Windows test rows 1, 6 and 7. helper-replay gives a `cmd=` helper `STORE_PLUGIN_ROOT=$PLUGIN` in the `C:/...` form, TEMP and TMP (the record's TMPDIR) and USERPROFILE (its HOME), the PC's PATH and the Windows replay rules (tools/lib/replay_os.py). This per-call replay is asked of each slice from R1 on. `--round` is the round of the build the kit carries, the same as `scenarios-native`'s (`tools/windows-kit --check` rule STEPS holds the two equal): it keeps the records whose call that build ports (the port's slices of the round and the earlier ones, matched on the record's `call[0]` as `--subs` is; slice B ports only `measure --compact`); a kept record the build answers `<sub>: not yet ported` (exit 70) FAILs, and the others print one NOT RUN line with their count. `--round R0b` keeps none (R0b ports no subcommand), so at R0b the step passes with 0 replayed. `--only` is a regex over record ids (case id and title, such as `F2-6-log-stdin#139/5/1`), not over the subcommand a record calls (see "What R0b, the slices and RW add") | NOT RUN: the native helper starts in R0b |
| `scenarios-native` | no-git-bash, git-bash | `tools/helper-replay --scenarios --helper cmd=<kit>/kit/bin/store-windows-<arch>.exe --helper-kind native --round R0b` (each slice sets its own round) | **provisional**: Windows test rows 2 and 6; tools/lib/scenarios.py gives a `cmd=` helper `STORE_PLUGIN_ROOT` (`C:/...`) and TEMP, TMP and USERPROFILE; NOT RUN by OS, round or needs: 15 by rule: the 16 that scenarios-perl leaves out by rule but w-lock-4-native-meets-perl-record (native only); pf-run-ms-deadline stays out, by path_prepend under a native helper, with checkpoint-queue-term at run time (slow-child-term and checkpoint-queue-term among them, until the sleeper stub), plus, until their round, the 14 scenarios written ahead for a later one: R2 `w-lock-4-native-meets-perl-record`, `w-proc-5-host` and `w-path-6-long-path` (save-copy); R3 the four that drive only `hook` (postcompact-subagents-3, postcompact-two-sessions and the two W-FS-2 ones, since an unported `hook` exits 0 and cannot be told apart), `w-proc-5-host-written` (hook SessionStart) and pf-watch-roots-guard, -logdir and -no-fallback; R4 pf-watch-roots-guard-cli, `w-fs-7-devices` and `report-name-concurrent` (report); so at R0b 30 of the 56 are NOT RUN, checkpoint-queue-term at run time included (the 0.1.11 merge's keep-warm-state-writers, report-name-clash and restart-claim-race, and 0.1.26's auto-interrupt-race and auto-reserve-race, have no round field, so they start and meet the not-yet-ported rule below) (simulated from the runner's rules on the Mac, not run on Windows); and NOT RUN as not yet ported until their slice: a call the build answers `<sub>: not yet ported` (exit 70) when the round's slices do not hold `<sub>`; when they do, a FAIL (a lost subcommand). So at R0b no scenario fails for a missing subcommand; pf-locale-quiet runs from R1 (`ident`), its `hook` half vacuous until slice C (tests/scenarios/README.md). An earlier run ran it at R0b: 0 pass, 0 fail, 40 NOT RUN, which shows the .exe starts and answers `<sub>: not yet ported` (exit 70) in both variants and nothing more; RESULT.txt now shows such a step as `PASS (0 run)`. a later run gave 50 NOT RUN in each variant (11-scenarios-native-no-git-bash.log:55, 12-scenarios-native-git-bash.log:56); now 51 | NOT RUN on the Mac dry run; on the PC it runs when the kit carries the .exe (all NOT RUN at R0b) |
| `native-test` | no-git-bash, git-bash | `tools/native-test-check --helper <kit>/kit/bin/store-windows-<arch>.exe --variant <variant> --perl <perl>` | the R0b exit on Windows (the PC has no cargo, so R0b's native/tests/*.rs do not run there): through the .exe's `__test` surface, the ported vectors and regex spans (tools/vectors-check, stamp_spec and w_proc_1 included: W-TIME's bundled zone data, D-19; the log notes each PENDING vector line by itself before its summary), W-LOCK-1 to -4 rule (c), W-PATH-6, W-ENC's byte paths and argv, H-5's file identity (`dev-ino-python` against Python's stat and the volume's serial; `dev-ino-perl` against MSYS Perl's stat, git-bash only), W-PROC-1 to -5 (ident-start-time also reads its lstart in Etc/GMT-3 and then in the system zone again: W-TIME), W-FS-7, and the test-stage gate's shipped side (`stage-gate`: tools/lib/stagegate.py over copies of the kit's release helper, so a marker this user wrote counts, the Windows owner-SID comparison's first run, and an unmarked copy, a folder marker or STORE_PLUGIN_ROOT turns no switch on). `--variant` fixes which lines may be NOT RUN: git-bash passes with 28 pass and 0 not run, or 27 and 1 (ident-alive-denied); no-git-bash with 27 and 1 (dev-ino-perl), or 26 and 2 | NOT RUN on the Mac dry run; PASS in an earlier run (`5bebe640`: no-git-bash 22 pass, 0 fail, 1 not run (dev-ino-perl); git-bash 23 pass, 0 fail) and in a later run (at `3ab9c006`: no-git-bash 22 pass, 0 fail, 1 not run; git-bash 23 pass, 0 fail; the vectors 9 files with stamp_spec and w_proc_1, 1,281 same, 0 differ, 1 pending (w_path_1 msys-drive); ident-start-time's W-TIME lines pass), which met D-13's W-TIME condition on Windows; not R0b's proof (D-13). The current kit runs all 12 ported files (w_path_3, w_proc_4 and w_proc_2 for the first time) and the own start of a .com. Forecast for the current kit (the merged tree, measured on the port with 0.1.18 merged and the kit changes after it; this file records no Windows run of it since w_proc_4's test-stage fix): the vectors line runs 12 files (w_proc_2 is new, 19 lines: W-PROC-2's walk on canned tables, pure, so it answers the same on every OS; its e5-* lines show only that the Windows build's walk_from and e5_anchor answer as on the Mac: the live build's util::os is a compile-time constant (`MSWin32` under cfg(windows), native/src/proc/ident.rs's UTIL_OS) that no Windows run checks, and no kit step runs the live claude_pid() with CLAUDE_PID set, so a PASS here does not discharge E-5) and should read `vectors-check: PASS (12 files, 1737 same, 0 differ, 0 not run, 0 ruling, 0 pending)`, as on the Mac (what the twelve files hold with the kit commits on the tree: json_roundtrip 1275 lines, so it holds the lines of the extra run's x-steps.json with x-hook-gb, x-xgen and x-msys-owner, and w_proc_4 32; through a debug build of the port's native helper; a Windows run of this kit before that fix counted the same 1737 lines, w_proc_4's six `direct` lines differing; 1732 on the port with 0.1.18 merged and the kit commits on it, 1660 at the merged head `276fb338`, 1409 before the 0.1.11 vectors; json_roundtrip holds one line per tracked JSON file, so a kit commit with a JSON file more or less moves it), and the regex spans `vectors-check --regex-spans: PASS (6 span files, 20783 same, 0 differ, 0 not run)` (20214 at 276fb338; risk.jsonl, 0.1.11's class, runs since that merge). w_proc_4's win-com-exe-beside has no pending mark any more: on Windows it is the first run of the own start (proc::run `sys::spawn_own`: CreateProcessW with the .com as lpApplicationName, std's command line and environment block), and the stub that must answer is queue.com, never queue.com.exe beside it. w_proc_4's six `direct` lines run copies of the kit's release helper, which answer `__test` only on a test stage: native/src/proc/run.rs `Tree::mark` writes the marker three folders above each copy, inside the line's temp tree (an unmarked copy exits 64 with no stdout, and the line reads `ran (exit 64) but no stub answered`). A FAIL or error line there is a finding for the native lane, not a known pending. Mac reference at 276fb338: native-test 24 pass, 1 not run (ident-alive-denied); native-console 24 pass. Mac reference after the 0.1.18 merge (the same build): native-test 24 pass, 0 fail, 2 not run (ident-alive-denied, and stage-gate, which runs on Windows only and wants the kit's release helper). |
| `native-console` | no-git-bash, git-bash | `tools/native-console-check --helper <kit>/kit/bin/store-windows-<arch>.exe` | W-PROC-4's console half: the seam's console events through the handler the system holds and a real Ctrl-Break to the .exe, `NATIVE-CONSOLE: PASS (24 pass, 0 fail)` | NOT RUN on the Mac dry run; PASS in an earlier run (`5bebe640`: 24 pass, 0 fail in each variant) and in a later run (24 pass, 0 fail in each variant: 15-native-console-no-git-bash.log:29 and 16-native-console-git-bash.log:30); not R0b's proof (D-13) |
| `perl-suite` | git-bash | `<perl> tests/helper/run.pl --repo-tmp <repo_tmp> tests/helper/cases`: Git for Windows' Perl (left out by `-Quick`); `<repo_tmp>` is the kit's `w\rt` as MSYS spells it (`/c/winkit/w/rt`), so the tmp_base "repo" cases' folders sit beside the temp root `w\t`, not in the snapshot `r` (D-15: an earlier run kept 12 failed cases' folders in `r\tmp`; beside `w\t`, not in it, because Git for Windows mounts the temp root on `/tmp`, which the publish lint those cases meet calls ephemeral). BH-6 (`runner_cleanup`) runs run.pl on its own `_pass` and `_fail` cases and passes its `--repo-tmp` on to both child runs, so their folders go to `w\rt` too (with no `--repo-tmp`, as tools/check runs it, they take the default `<repo>/tmp`, the path BH-6 tests); so the Perl suite writes nothing in `r\tmp`. run.pl checks `<repo_tmp>` before it makes anything there: it refuses (exit 2, `run.pl: --repo-tmp refused: ...`) an empty value, one with a `.` or `..` part or a link on its way that does not resolve, a link or a file, a real home, a folder in a real home's `.claude` or `.config`, and one above a real home (`/`, `//`). The kit's `w\rt`, as MSYS spells it (`/c/winkit/w/rt`), is none of these. A refusal there means the kit was unpacked under a home's `.claude` or `.config`, or that `w\rt` is a link. AT-RN-01..05 (case 143 at the merged head `2ac1963d`; case 89 in a later run, before the 0.1.11 merge) makes its link plants only where a real link can be made; on the PC it prints `#   child_guard: no real symlinks here: ...` and `#   AT-RN-10: no real symlinks here: ...` instead, and lists its step 8 as `#   not run here: step 8 (AT-RN-08) (needs symlinks)` (before the runner fix for Git Bash's copied links, a `#   AT-RN-08: no real symlinks here: its plants were not run` note no count saw). These `#   AT-RN-10:` lines and that step are AT-RN-01..05's own sub-checks, not the 0.1.11 cases `AT-RN-10 (repo-based publish cases from a checkout under /tmp)` (AT-RN-10-ephemeral-exempt, which has carried no Windows mark since the 0.1.17 merge, so a failure there is a plain failure: tests/windows/BASELINE.md "After the 0.1.17 merge") and `AT-RN-08 (HOME-GUARD: docker children keep ...)` (AT-RN-08-docker-endpoint), which print their own `ok`, `not ok` or TODO lines. a later run's 67 lines (17-perl-suite-git-bash.log:114-234) were these plants, which MSYS Perl's symlink() could not make (it fails for a missing target and copies an existing one), plus the synthetic envs' missing USERPROFILE. Its synthetic envs now carry USERPROFILE. AT-RN-01..05's refusal checks each want the one reason their try tests, with the refused value as written: a write root lies outside the work dirs (read as the path it names); any other value, argv word or cwd lies in the real home; a value in a real .claude or .config lies in or names it; a link under a home, a config dir, a handoff root, a PATH part or a cwd resolves outside the work dirs; each faked-Windows try is matched by its own key. A wrong reason planted in Isolate.pm for any one of these fails every try of that kind (Mac only). Every per-home check also runs for a stand-in real home whose path holds a blank (a home folder named `John Smith` two levels under `<run tmp>-sphome-<hex>`, made and removed by the case). AT-RN-10's mid-run swap accepts Windows refusing the move of the `--repo-tmp` folder (`#   AT-RN-10: Windows refused the --repo-tmp folder's move itself (step 1: exit 3): the pin was not reached`) only as the refusal of a folder that holds an open file, read from `mv`'s own error: the moving step prints it (`move refused: <mv's words>`, quoted on the step's failure line), the note is printed only when that error ends in `Permission denied` or `Device or resource busy` (EACCES, EBUSY: what Git Bash's runtime gives `mv` for Windows' access-denied and sharing-violation refusals), and the error is shown on the next line (`#   AT-RN-10: mv's own words on that move (a folder holding an open file): mv: cannot move 'rt' to 'rt-old': <error>`). That note is an expected line on Windows, not a finding (three later runs printed it), since the pin is checked there by the swap between steps below. Any other error, or none, fails AT-RN-01..05 (`a --repo-tmp swapped mid-run: Windows refused the folder's move (step 1: exit 3) with no open-file error (Permission denied, Device or resource busy): mv said: <error>`, or `mv said nothing`), a finding. The runs that printed the note before this check dropped `mv`'s error, so their cause was inferred [I], not seen; `Permission denied` is also an access rule's refusal, which the error text does not tell apart. The Mac gate checks the three outcomes with a stand-in `mv` under a faked Windows Perl (tools/lib/test_isolate.py). Since the runner fix for Git Bash's copied links, AT-RN-10 also moves that folder aside between two steps of its inner case `_rn10/d` (no step running, none of its files open), a move Windows allowed in a later run, where the pin's refusal was reached and AT-RN-01..05 passed (on the Mac it is checked under a faked Windows rule that refuses a folder's rename while a file in it is open); a refused move there fails AT-RN-01..05 with `a --repo-tmp swapped between steps: its move with no step running was refused: <OS error>`, a finding | what the baseline needs first (a case Perl fails on Windows for a known reason carries a `known_red.windows` mark and prints `# TODO known red on windows`, D-14; the baseline classes any other failure). For the triage: with `--repo-tmp` the 136 tmp_base "repo" cases (143 case files, less the 7 case-local ones under BH-6's and AT-RN's `_` folders, which discovery skips; 53 before the 0.1.11 merge, 124 before the 0.1.17 merge) run outside any git work tree on the PC, where an earlier run ran them inside the snapshot's work tree and the Mac's tools/check still runs them inside the repo (the helper runs git in those folders, see "Why the kit's snapshot is a git work tree"), so a case whose result changed from an earlier run may have changed with the move, not with the helper; the Mac dry run, whose `w/rt` lies in no work tree either, shows only that nothing changes on the Mac | runs (with Git for Windows) |
| `probes` | git-bash, no-git-bash | `powershell -NoProfile -ExecutionPolicy Bypass -File tests/windows/probes/run-probes.ps1` with `PROBE_MODEL`, `PROBE_EFFORT`, `PROBE_MAX_TURNS` and `PROBE_OUT` set, as `.github/workflows/windows.yml` sets them (there `PROBE_OUT` is `tmp/probes`, one runner per matrix job; here it is `logs/<run id>/probes/<variant>`, one folder per variant, masked and zipped with the run), and `PROBE_VARIANT` (`git-bash` or `no-git-bash`; windows.yml does not set it), and `PROBE_BASH_TOOL` when the run's environment has it (the tester's PowerShell window, O-9, or the PC session's go.cmd, which sets it by default ; the bash-tool session, git-bash only). `tools/windows-kit --check` rule PROBES holds these, that `PROBE_VARIANT` holds the variant, and that any step whose argv or needs name `claude` or the probe kit (with `/` or `\`) needs `-Probes`. Claude Code as installed and logged in on the PC; in no-git-bash it may still find Git Bash at its default folder [I] | Windows test row 4, row 5 partly; the baseline's third deliverable | NOT RUN: opt-in (`-Probes`); the probe kit is tests/windows/probes/run-probes.ps1, run twice on Windows (two probe runs, the `exec` and `forms` sessions each time; tests/windows/probes/PROBES.md's Result lines) |

`tools/windows-kit --check` holds this table to `steps.json`: one row per step id with every
cell, its Variants cell, its whole command (the code span in Runs; a `{py}` step's
`<py> -X utf8 -B` is left out, and only that exact prefix), whether it says `-Quick`, whether
Today starts NOT RUN (exactly the steps the Mac dry run skips) and whether Serves says
provisional (exactly the steps whose `serves` starts PROVISIONAL); not the steps' limits, env
or needs, nor the rest of the Serves and Today text.

The `{py}` steps run as `{py} -X utf8`: python.org's embeddable Python has a `._pth` file, which
makes it ignore environment variables, `PYTHONUTF8` too [D: Python's Windows docs; not
re-checked], and `-X utf8` still applies (check rule PYUTF8).

`run.cmd` options (passed to run.ps1): `-Quick`; `-AcceptTimes` (see O-6); `-GitRoot <folder>`
(a Git for Windows folder somewhere else); `-Only <id,id>` and `-Skip <id,id>`; `-Probes -Model
<model> -Effort <effort> [-MaxTurns <n>]` (both model and effort are required; the turn cap is
1-99, default 3); `-Extra` (the extra run: x-steps.json instead of steps.json, through the same
Git search, `gb` link and facts; the handoff's go.cmd part 2 "What the extra run
runs").

To stop a run, press Ctrl-C once: the running step's process tree ends (STOPPED), the rest is
NOT RUN, and the logs are still masked and zipped. Closing the window instead loses that run's
zip (its unmasked logs stay in the kit folder until O-11).

Exit codes of run.ps1: 0 the run finished (whatever the steps' results), 1 kit-verify failed and nothing ran:
the kit's files do not match their sums or times, or a file of the zip is missing (`UNPACK: FAIL`;
copy the zip again and unpack it with tar), or
the temp root lies in a git work tree or a `.planning` folder (`TEMP ROOT: FAIL`: unpack the kit
outside any repo, O-6), 2 a usage
problem or a kit folder with a space in its path, 3 no Python found (the zip holds the facts
alone, in the layout `--import` reads), 4 another run is running (in this Windows session, or of
this kit from any session; refused by run.ps1, it has written nothing but the kit's empty
`w\run.lock`, which a run keeps; runkit.py's own refusal, before it makes the run's logs folder,
is reached only by a runkit.py started some other way, since run.ps1 checks runkit.py's lock
first; wait for the first run to print DONE). A step whose `REPLAY:`, `SCENARIOS:` or `CASES:`
line passed with nothing run (0 pass, 0 fail, no known red) shows `PASS (0 run)` in RESULT.txt, with that
line as its reason (`run.json` keeps the status `PASS`).

## What the extra run runs

The next Windows run's extra checks (an earlier run's triage, "What the next Windows run needs") are kit steps
of their own, `r/tests/windows/kit/x-steps.json`, in steps.json's format. They run as a second
run in the same kit after the main run has printed DONE, never beside it. That run is
`run.cmd -Extra` (`run.ps1 -Extra`: the handoff's `go.cmd`, part 2, starts `powershell.exe
-NoProfile -ExecutionPolicy Bypass -File C:\winkit\run.ps1 -Extra`), which finds Python and Git for
Windows, links `gb`, writes the PC's facts and passes `--steps
C:\winkit\r\tests\windows\kit\x-steps.json` to runkit.py, as the main run does with steps.json;
so the extra steps run the kit's own Git Bash, and the run's facts (`variants.git-bash.which`)
name it. Once go.cmd started `runkit.py --kit C:\winkit --git-root <a junction of its own to Git for Windows> --real-git-root <Git for Windows> --steps ...` itself: that extra run ran Git Bash from the PC session's `C:\winkit-agent\xg` link (the same Git for Windows; its facts have no `windows` block). Either way their logs are masked and zipped like a run's and the same temp root
`w\t` holds their work folders. Each replay step's copy of the recording's fixture tree (`$FIX`, 1,039 files, for the
whole step: x-slow-re01's, x-slow-ve01's, x-d12-keep's and x-st04-alone's) goes to `w\rt`
(`--fixtures-tmp <fixtures_tmp>`, as in the main run); only the temp folders of its
`tmp_in_repo` records (x-slow-re01's and x-slow-ve01's; 378 of the d5 pair's 1,126 records) go in
`r\tmp`, inside the snapshot's work tree, which they need, and helper-replay removes each after
its record. An earlier extra list (x-argv, x-path, x-path-replay, x-timeouts, x-timeouts-jobs1, x-d12) was a copy in a handoff; its questions are answered ("Extra checks"), so none of it runs again. `tools/windows-kit --check` holds x-steps.json to the
steps.json rules (STEPS, PATH, FLAG, PYUTF8), to ids that start with `x-` and are none of
steps.json's, to no step that may start Claude Code, and this table to it as "What run.cmd runs"
is held to steps.json (one row per step, its Variants, its command in a code span); the dry run
(A-3) runs them on the Mac after the main steps, in the same unpacked kit, with the main run's
fake home (`DIR/iso`) and `--mask-profile` (from `ba29d2bb`; before, this second
runkit.py start had `tools/windows-kit`'s own environment), and judges them by their `mac` as it
judges the main steps. A kept folder (`--keep`) stays under `w\t`. Once no zip brought it back and the PC session was to read it there and report it (that report never came back); now runkit.py lists every folder a step's log names as kept (`# kept <path>`, and run.pl's
`# kept: <path> ...` and `# work dirs kept: <path> ...`; only absolute paths count, so run.pl's `# kept work dirs: <n> test-stage markers removed` note names none) that lies in the kit folder, names, sizes and UTC times, in the run's
`kept/<log name>.txt`, and quotes the start of the files the step's `kept_quote` regexes name
(x-d12-keep: each case's `bin/git` stub, every file under a `.watch` folder and each
`trace-<n>.log`; x-wfs2-keep: every file under a `.watch` folder, `last-stop` too), so the zip
brings them back; nothing outside the kit folder is listed or read ("What the logs zip holds").

`x-wfs2-keep` and `x-lock-helper-killed` run `tools/lib/scenarios.py`, which holds each scenario
round to the home rule (`tools/lib/isolate.py`). A helper call, setup run or peek starts only
when its `HOME`, `USERPROFILE`, `XDG_CONFIG_HOME`, `CLAUDE_CONFIG_DIR` and every write root (a
handoff root, a log folder, a `--root`) lie in the round's `$TMP`, no value or argv word lies in
a real home or its `.claude` or `.config` (a relative one read from the call's cwd as the helper
reads a path; the runner's own staged plugin, which it only reads, excepted), and no link in
`$TMP` leads out of it. Every path the runner itself writes, opens or reads for a scenario (a
setup write, mkdir or stub, a stub's pidfile, a stand-in's lock, open or peek file) lies in
`$TMP` by its text and its real path; its writes there are checked after the open to be that
file, with no hard link out; each call's stdin, stdout and stderr files lie beside `$TMP` as
fresh names; and the runner kills only processes it can show it started, so on the PC it kills no
pid it reads from a scenario's pidfile. Windows has no write sandbox, so on the PC nothing under
that rule holds a helper's own writes: the runner checks `$TMP`'s tree before each start instead
(every link in it resolves inside it, every folder in it can be listed, no file there has a name
outside it). `$TMP` and the round's folder are pinned when the round makes them (a real folder
and its identity): a call or setup run that removes `$TMP` and puts a link in its place makes
every later setup write, stand-in and call of that round FAIL with `refused by the home rule
(tools/lib/isolate.py): ... the work folder <path> this run made is now a link`. On the PC that
pin is the only guard against such a swap (there is no sandbox), so this FAIL is a scenario or
runner finding, never a helper one. On the PC "real home" means the step's `HOME` and
`USERPROFILE` (runkit.py sets both to the kit's own stand-in home, `<kit>\w\iso\home`), the
profile Windows keeps for the account (isolate.py reads it from the OS), and
`ISOLATE_REAL_PROFILE`, the tester's profile that runkit.py passes on (not run on Windows yet). So a value or word that names the profile is refused there too, and every home
value and write root must still lie in `$TMP`. A round the rule refuses FAILs with `refused by the home rule`: a
finding about the scenario or the runner, not about the helper.

| Step | Variants | Runs | Serves |
|---|---|---|---|
| `x-cwd-abs-path` | git-bash | `<perl> tests/windows/kit/cwd-abs-path.pl`: prints `abs_path: fast` or `xs` (`\&Cwd::abs_path == \&Cwd::fast_abs_path`), Perl's and Cwd's versions, and for `Cwd::abs_path` and `Cwd::fast_abs_path` given a new folder `r\u00e4ume` and a file in it (under `w\t`) as characters and as bytes whether the answer ends in the name as it is on disk (`same`) or encoded once more (`double-encoded`). On the Mac (perl 5.34, Cwd 3.80) it prints `xs`, and `fast_abs_path(file, characters): double-encoded`, every other line `same` | AT-P5-05 skills' open question (inventory `REFUSED: not-found`): the triage's reading is that the pure-Perl `fast_abs_path` encodes the folder's name twice when skills::util::abs_path gives it a character string; `fast` on the PC is the proof it owes (a Perl helper finding for the release side, no Windows mark) |
| `x-slow-re01` | git-bash | `tools/helper-replay --records tmp/golden --fixtures-tmp <fixtures_tmp> --helper "cmd=<bash> $PLUGIN/scripts/<name>-store" --reference "cmd=<bash> $PLUGIN/scripts/<name>-store" --jobs 1 --only ^HT-RE-01#[0-9]+/1/1$ -v` | the slow-call cluster (open): HT-RE-01#213/1/1 passed in an earlier run's x-timeouts steps, whose four records took 211.4 s and 179.4 s; alone, its call time is the TIME line's `call N ms` (helper-replay's own timing), not the step's seconds in `steps.tsv`: those also hold helper-replay's start-up (loading the records, the fixture check: about 3.4 s on the PC) and its work after the call on the record's post-state, about 46 s on the PC in a later run for this record's 11 MiB big.bin (call 735 ms, step 50.6 s; the Mac 279 ms and 6.1 s). It is a `tmp_in_repo` record, so it replays in `r\tmp`, inside the snapshot's work tree |
| `x-slow-ve01` | git-bash | `tools/helper-replay --records tmp/golden --fixtures-tmp <fixtures_tmp> --helper "cmd=<bash> $PLUGIN/scripts/<name>-store" --reference "cmd=<bash> $PLUGIN/scripts/<name>-store" --jobs 1 --only ^HT-VE-01#[0-9]+/1/1$ -v` | the same for HT-VE-01#218/1/1 (a later run: call 750 ms, step 50.3 s), also a `tmp_in_repo` record replayed in `r\tmp` |
| `x-d12-keep` | git-bash | `tools/helper-replay --records tmp/golden --fixtures-tmp <fixtures_tmp> --helper "cmd=<bash> $PLUGIN/scripts/<name>-store" --reference "cmd=<bash> $PLUGIN/scripts/<name>-store" --jobs 1 --only ^D-12-roots-budget#[0-9]+/1/1$ --keep -v` | an open item: D-12-roots-budget#131/1/1 (R1 [I] or a replay-tool finding; a later run failed it with the same 10 lines and kept its replay folder under `C:\winkit\w\t`, never read); the kit lists the kept folder (under `w\t`: the record is not a `tmp_in_repo` one) in `kept/` with its `bin/git`, `.watch` files and trace quoted (`kept_quote`) |
| `x-st04-alone` | git-bash | `tools/helper-replay --records tmp/golden --fixtures-tmp <fixtures_tmp> --helper "cmd=<bash> $PLUGIN/scripts/<name>-store" --reference "cmd=<bash> $PLUGIN/scripts/<name>-store" --jobs 1 --only ^AT-ST-04[^#]*#[0-9]+/2/1$ -v` | the load-dependent `AT-ST-04 (RRP-05 cross-session finish via an ended- record)#92/2/1` ("Expected PC failures"): alone, so a main-run FAIL of it is classed by its `replayed in` time here (over 1,000 ms: the orphan pass budget; under it: a finding) |
| `x-wfs2-keep` | git-bash | `tools/helper-replay --scenarios tests/scenarios/w-fs-2-foreign-reader.json tests/scenarios/w-fs-2-replace-while-open.json --helper "cmd=<bash> $PLUGIN/scripts/<name>-store" --helper-kind perl --keep -v` | An open item (W-FS-2: a refused rename or a hook that wrote nothing): the kept folders' `$WATCH/$SID` tell a refused rename from a hook that wrote nothing; the kit lists both kept folders in `kept/` and quotes their `.watch` files (a later run's two kept `scen-*` folders stayed on the PC unread) (windows-only scenarios: NOT RUN on the Mac) |
| `x-lock-helper-killed` | git-bash | `tools/helper-replay --scenarios tests/scenarios/lock-helper-killed.json --helper "cmd=<bash> $PLUGIN/scripts/<name>-store" --helper-kind perl -v` | An open item (lock-helper-killed's missed kill): an earlier run printed one line, `kill_when did not land while the call ran, 15 times in 15 tries`, which three explanations fit (the tree kill's start-up outlasts MSYS Perl's hold, the lock record never matches the watched call, the kill misses `perl.exe` below `bash.exe`). The runner keeps no record of a missed try and `-v` adds nothing to that line, so with a `tools/lib/scenarios.py` that prints only it this step just re-checks that the miss repeats. It tells the three apart only when the kit's scenarios.py puts the miss's detail in the FAIL line (tries with no matching record, tries where the call had left the lock when the kill landed, the kill's time, the processes a tree kill ended) or prints each try's lock records against the watched pid under `-v`: check the kit's commit for that before reading this step as an answer |
| `x-hook-gb` | git-bash | `<perl> tests/helper/run.pl --repo-tmp <repo_tmp> tests/helper/cases/core/HOOK-LAZY-02-perl-modules tests/helper/cases/core/GB-02-repo-mode-drive-git tests/helper/cases/core/GB-03-gsd-drive-worktree tests/helper/cases/skills/GB-04-measure-non-ascii-xs tests/helper/cases/core/GB-05-gsd-windows-edit-paths`: the five cases alone, in a log of their own (`perl-suite` runs them too, but a quick run leaves `perl-suite` out) | the release's Windows cases that no PC has run yet: HOOK-LAZY-02 on the 0.1.17 helper and later (the perl modules a hook process and the status-line meter may load; under MSYS and Cygwin perl main.pl's first `Cwd::abs_path` call is where File::Spec, File::Spec::Unix and constant load, and since 60946483 the module list leaves out what both of those calls load, which only Git's perl shows), and GB-02 to GB-05 on the tree with their test fixes (Git for Windows' drive-form toplevel and git dirs in repo mode and GSD re-entry, a non-ASCII checkout, GSD work through Edit and Write paths as Claude Code on Windows records them). No case carries a `known_red` mark, so a FAIL is a plain failure; GB-02 stops first with its own reason under Git for Windows before 2.48. The Mac passes all five (`# passed 5, failed 0, skipped 0, not run 0`) |
| `x-xgen` | git-bash | `tools/check xgen --no-c8`: X-gen without the C8 counts (tools/build, fixtures-gen and helper-replies-gen `--check`, canary-baseline `--no-c8` against the type declarations the kit carries, its render written to a temp folder outside the snapshot, so the snapshot's tmp/ stays as D-15 wants, assemble `--check`); Python, git (tools/build and fixtures-gen), and Git for Windows' sh and cygpath (fixtures-gen's PATH stubs, git-noexclude and the recipe's hostname, and helper-replies-gen's sh launcher with the Perl helper), no node | whether X-gen's generated files check on the PC. The PC has no Claude Code 2.1.325 (the baseline's `c8.binary_version`), so the release's line there is `CHECK xgen: PASS (X-gen; C8 counts were not compared: --no-c8, Claude Code 2.1.325 not installed; Windows: exec bits and st-05's pid states not compared, st-09's mode 0400 read only as read-only, a recipe that needs a symlink NOT RUN where the account may not make one)` (the Mac's `--no-c8` line, plus what Windows does not compare); the C8 comparison stays the Mac's. The Mac passes it in about 20 s, with the pinned Claude Code (`CHECK xgen: PASS (X-gen)`, C8 compared) and without it (the `--no-c8` line; both measured on this tree). **No PC result is forecast**: X-gen has not passed on Windows yet. Checked off the PC (`tools/lib/test_xgen_windows.py`): every tool start under a faked Windows, helper-replies-gen's env and its cygpath call against a fake cygpath that mounts `/tmp` as Git does, and `tools/build --check`, `tools/assemble --check` and `canary-baseline --no-c8` passing end to end under an emulation of Windows' path spelling; checked nowhere: fixtures-gen's recipes and helper-replies-gen's replies under Git for Windows' sh, Perl and git, the likeliest place for a FAIL there. Started by its path, `tools/build` stopped X-gen before any check: a Python traceback right after the `$ ...tools/build --check` line, ending in `OSError: [WinError 193] %1 is not a valid Win32 application` (CreateProcess runs no `#!` script). Now each X-gen tool starts through `tools/lib/hostrun.py`'s `tool_argv` (this Python on a python tool, Git's sh on an sh one); tools/build compares no exec bits on Windows (it keeps none) and keys its files with `/` there too; fixtures-gen reads the host name with `socket.gethostname`, runs no `ps` (the st-05 recipe's pid states are not compared on Windows, which has no pid 1, and it prints a line saying so), starts the recipe's `hostname` stub and git-noexclude through Git's sh as an MSYS shell finds them on PATH, gives git and those stubs the Windows variables in their env, and reports a recipe that needs a symlink NOT RUN where the account may not make one; helper-replies-gen starts the sh launcher under Git's sh, its path with `/` separators (the launcher finds its plugin folder from it), with the folder holding git.exe (`mingw64/bin`) and `usr/bin` as PATH and the Windows variables, `USERPROFILE`, `TEMP` and `TMP` in its env (as helper-replay gives a helper there), and hands the helper each path's MSYS spelling as cygpath gives it in that same env (Git mounts `/tmp` on the env's `TMP`). Git's sh is the Git that `CLAUDE_CODE_GIT_BASH_PATH` names (read first, as Claude Code reads it), else the first folder of a Git install on PATH (its `cmd`, `bin`, `usr/bin` or `mingw64/bin`, where that Git's `bin` holds bash.exe and sh.exe, its `usr/bin` cygpath.exe and its `cmd` or `mingw64/bin` git.exe, so Cygwin's `bin` never counts), else `%ProgramFiles%\Git`; X-gen runs its `bin/sh.exe` launcher, as Claude Code (`bin/bash.exe`) and the kit's `{sh}` steps do, which sets `MSYSTEM` and puts `mingw64/bin` and `usr/bin` first on the tool's PATH [I: Git for Windows' git-wrapper]. A FAIL names the tool and check that differ: report its `$ ...` line, its problem lines and the traceback's last line |
| `x-msys-owner` | git-bash | `<perl> tests/windows/kit/msys-owner.pl`: prints Perl's uid and euid, the owner uid Perl reads for `C:/Windows/System32/kernel32.dll` and for the script itself (a kit file, as the unpack made it), and a verdict; always exits 0 (a fact, not a test) | the owner check owed since the 0.1.17 merge ("What the kit carries to the PC", the test-stage marker): `verdict: equal` means MSYS Perl compares no owners there, so an elevated unpack would keep the Perl steps' test switches and turn the native helper's off; `verdict: differ` means Perl reads a system file's own owner. It is the hand check `perl -e 'print +(lstat "C:/Windows/System32/kernel32.dll")[4], " $<\n"'` as a step, so the answer comes back in the zip. The Mac prints `verdict: none` (no kernel32.dll) |

## The port's round

The round that runs the native helper's commands on the Windows PC is started from the Mac: nobody
sits at the PC, and the tester approves one signature. One PowerShell script goes over the signed
route (`pcjob win run FILE --as-owner`), and its printed output is the only way back.

The route carries a script and text, not files: a script of at most 176 KiB by its contract, but
one over about 45 KB got no answer (an envelope past about 64 KiB), and up to 64 MiB of output. The
kit with the native build is some megabytes, so the script fetches it itself: one zip from this
repo's public address, named by its full commit, checked against the size and sha256 the signed
script holds. The results come back in the output, as text.

| Step | Command | Done when |
|---|---|---|
| P-1 | build three programs at the commit under test with the Windows switch on: the native helper, the Windows entry and the launcher cases' stub | `store-windows-amd64.exe`, `<name>-store.exe`, `stub-windows-amd64.exe` in `<dist>` |
| P-2 | `tools/windows-kit --build --no-records --no-types --zip --bin <file> --out <dir>`, one `--bin` for each of the three | `KIT: BUILT` and `ZIP:` |
| P-3 | put the zip on a branch of its own with nothing else in it, and push that branch | the address answers with the same sha256 |
| P-4 | `tools/windows-kit --round --kit-zip <zip> --url <address> --out <script>` | `ROUND:` with the script's sha256 |
| P-5 | the signed run of the script; then its output with `pcjob win result <id> --raw <file>` | the run ended |
| P-6 | `tools/windows-kit --unwrap <file>` | `UNWRAP: OK` and `IMPORT: OK`; then remove the branch of P-3 |

The zip of P-2 is public while the branch lives, so it holds neither the golden records nor Claude
Code's type declarations, and `--round` refuses one that does. No step of the round reads them.

The script (`pc-round.ps1`) works in `C:\afk-port-round` alone, which it makes, marks and removes;
a folder of that name without its marker stops it. In it the kit runs as from `run.cmd`: every
step has the kit's stand-in home, and the logs are masked by the same rules before they are
printed. Each step's row and log are printed as soon as it ends, so a run that is stopped from the
Mac, or by the PC, still gives them (`--unwrap` writes them out); such a run leaves the folder
there, and the next round removes it. A round with time left ends inside its own budget and prints
the whole logs zip too.

One step, `p-session`, starts the Claude Code that is installed on the PC. Its model is a stand-in on
127.0.0.1, so it needs no sign-in and uses nothing of the account's limits; its config folder, home
and project lie in the work folder, and the plugin copy, which a script of the kit makes with the
Windows switch on, is given with `--plugin-dir`. The PC's own Claude Code settings, plugins and
sign-in are not used, and the step compares their files' checksums before and after.

The steps, in `p-steps.json`, in this order, so that a round cut short answered the first ones:

| Step | What it answers |
|---|---|
| `p-commands` | `tools/native-pc-check`: begin, publish, every hook event, status, settings, `cache --bar`, save-copy and reconcile, called as the plugin calls them. Its session-* lines are the gate for routing `reconcile` and the hook: which pid (Windows or MSYS) the Perl helper writes into a session record, and that the native helper never finishes a session whose process lives or cannot be judged. Also platform.json's round RW as far as it needs no Claude Code and no second disk: W-FS-1 (read only), W-FS-4, W-HOOK-2, W-HOOK-3, W-PATH-3, W-ENC, W-TIME; and `settings set` stays refused (W-PATH-4) |
| `p-entry-cases` | the launcher cases against the Windows entry with the switch on, Git for Windows on PATH and off it: `tests/launcher/SPEC.md` under an account that is not elevated |
| `p-entry` | `tools/native-pc-entry`: the entry in a plugin copy with the switch on, with the real helper and Git Bash's real Perl: every kind of call, a broken file and its marker, both helpers behind one mod state, a Git outside Program Files, a plugin folder over 260 characters, and the first start of unsigned files with a download mark (it reads the state of Smart App Control and Defender and changes neither) |
| `p-session` | `tools/native-pc-session`: real Claude Code sessions over that copy: the exec form of hooks.json, which names of a project's own settings `env` reach a hook, every event with its real payload, the mod's calls through the .exe, a hook that hangs, a session ended by force during a hook, and the .exe missing |
| `p-native-test` | the vectors and the `__test` checks, as `native-test` |
| `p-native-console` | as `native-console` |
| `p-scenarios` | the portable scenarios with the native helper, at round R3 |
| `p-scenarios-perl` | the same with the Perl helper, to compare |
| `p-suite-windows` | the case suite in mixed mode (`tools/native-pc-suite`), the cases about Windows; a case that fails runs again in Perl alone, so `NATIVE` is the port's and `BOTH` is not |
| `p-suite` | the suite's other cases, then the rulings cases spread evenly, until the budget is over |

Not in it: W-FS-3 on a FAT disk (making one needs an administrator), a look at the screen for a console
window that flashes (nobody sits there), the PermissionDenied event, ARM64, and the replay of the golden
records.

## Before a Windows run

A Windows run costs the tester 2-6 hours (the baseline run took about 1.5 h, with its perl-suite run beside it, which a later run must not repeat), so the kit for it is built only when what it runs can give answers about the helper, not about the tools. Until the repo is public, one batched Windows run per port change that touches Windows code (Windows CI after that). Before a run:
- **The Windows replay rules** (done: tools/lib/replay_os.py; run once on Windows [D: an earlier run]): compare only the read-only bit of a mode; mark N/A a record whose pre-state holds a name
  W-FS-5 refuses, a FIFO or a link; give the call a Windows PATH; remove read-only files without
  chmod; and in the leg with Git Bash hidden, mark N/A a record whose call runs git. Without
  them replay-perl is mostly the replay tool's result ("Expected PC failures": 998 of 1,115
  records on modes alone).
- **The Windows rule for the pid-1 records** (done: option (a), the long-term choice; checked on macOS and run once on Windows [D: an earlier run]): 129 of the 1,124 d4
  records (and of d3's 1,115) read pid 1. 100 set `STORE_TEST_CLAUDE_PID=1:<start>`, 95 with
  `$LSTART1` and 5 with a fixed start text, so the helper takes pid 1 for Claude Code's process
  and checks that it runs (`kill 0`); 29 more, under another seam, hold pid 1 or `$LSTART1` in
  their pre-state (session and lock files `"pid":1,"pid_lstart":"$LSTART1"`, `by-pid/1-<start>`
  names: AT-ST-05/06, HT-IN-01, HT-PI-01, HT-JV-02 to 05, AT-TX, AT-PR-RA, AT-P5-05, AT-M5-04),
  which the helper checks the same way. Windows has no pid 1. The replay starts one live
  stand-in for the run (under an MSYS helper, a `cmd=` helper run by Git Bash's `bash.exe`,
  `sh.exe` or another MSYS program, an MSYS bash started before any helper call, whose MSYS pid
  is the one MSYS Perl's `kill` sees; else a Python child, whose Windows pid a native helper
  sees), puts its pid in the seam and in the pre-state and stdin where the record has pid 1 (pid
  members, lines that start `pid: 1`, `pid:1:` keys, `by-pid/1-<start>` names), gives `$LSTART1`
  its start time in the record's zone (an MSYS stand-in's from its runtime's `/proc`, btime +
  field 22 // CLK_TCK, as MSYS Perl reads it; else, and when `/proc` cannot be read, from the OS,
  GetProcessTimes; one `NOTE: stand-in start times` line gives both for the stand-in in use and
  each spare, and `/proc` read again when it stopped), and reads its pid back as 1 from what
  the call leaves. A record that already holds the stand-in's pid (a recorded writer's) gets one
  of its own. A record whose stand-in cannot start prints `N/A`
  (`n/a:pid1`), and the run prints a WARN line and fails: a stand-in that cannot start is the
  tool's failure. `--pid1-stand-in` turns it on elsewhere: on macOS the 129 pass with it
  (`REPLAY: PASS (129 records: 129 pass, 0 fail, 0 skipped)`), and also with pid 1's start
  unknown, as on Windows (129 pass; in an earlier run one record, Dev-1-jobs-stream #134/15/1,
  failed because the stand-in started in the replay's own second, so the encoder took its start
  text for `$RUNNER_LSTART`: the replay now starts another a second later, and gives up with
  a reason after three such starts); with pid 1's start unknown and no stand-in, 11 fail; with
  the helper made to see no pid 1 at all (`kill 0` fails, start unknown), 28 of the 129 fail
  without the stand-in (HT-HC-01 7, HT-JV-04 5, AT-ST-06 4, HT-JV-02 3, AT-ST-05 3, HT-PI-01,
  HT-JV-03, HT-JV-05, HT-IN-01, HT-B-01, AT-M5-04) and all 129 pass with it; the other 995 d4
  records do not depend on pid 1 [D: macOS; I: Windows]. With a stand-in that has already ended,
  17 of the 100 seam records fail (HT-HC-01 7, HT-JV-04 5, HT-JV-02 2, HT-B-01, HT-JV-03 and
  HT-JV-05 1 each). On Windows `$RUNNER_LSTART` is not the 1970 text (Dev-1-jobs-stream
  #134/15/1 holds it in its pre-state): under a native helper it is the replay's own start from
  the OS (GetProcessTimes), as the stand-in's is; under an MSYS helper it is the test runner's
  MSYS stand-in's `/proc` start, as `$LSTART1` is pid 1's stand-in's. Known gap: inventory.pm
  reads a doc line `Leftover: <pid> · <port>` and prints `leftover pid: <pid> alive=...`; a
  `Leftover: 1` is neither read as pid 1 nor swapped, so a record that held one would say `alive=no` on Windows; no d4 record holds one. An earlier run answered the two Windows questions [D: an earlier run]: MSYS Perl's `kill 0` sees an MSYS bash started from native Python by the pid it
  prints (HT-JV-02#193/4/1 prints "owner pid alive"; no `n/a:pid1`, no WARN line); and MSYS
  Perl reads no start time for the stand-in (R7, 6 records): its `start_time` runs `ps -o
  lstart=`, and Cygwin's `ps` has no `-o` [I: `ps`'s own error text is in no log], so the records
  whose call compares that start stay different under replay-perl: a limit of Perl on Windows,
  not of the replay.
- **The Git Bash path spellings** (done; run once on Windows, whose replay-perl log has `cygpath` NOTE lines [D: an earlier run]): under Git
  Bash the MSYS runtime hands the Perl helper HOME, TMPDIR, TMP and TEMP in POSIX form, and an
  MSYS `getcwd` answers in POSIX form too; an argv path stays `C:\...` and comes out
  JSON-escaped as `C:\\...`. The POSIX form follows that Git install's mount table: Git's
  `/etc/fstab` mounts `/tmp` on the user's temp folder (`usertemp`, the TMP of the first MSYS
  process alive for the user), and every root the records print sits under the kit's temp root
  (`C:\winkit\w\t`, the kit folder's `w\t` beside the snapshot: runkit.py gives each step TEMP,
  TMP and TMPDIR there), so a path is likely `/tmp/...`, else `/c/...`. On Windows the replay keeps one form of a path, W-PATH-1's `C:/...`
  (`replay_os.post_path`, `windows_values`): in what it writes into the pre-state's files and the
  stdin, in its walk of the post-state (the root's `C:/...` form, then `/` and the names below
  it, whatever separator Windows joins with) and in what the restore wrote; the env, argv and cwd
  get the Windows values as they are. For an MSYS helper only (a `cmd=` helper run by `bash.exe`,
  `sh.exe` or another MSYS program: replay-perl), `path_aliases`
  (`replay_os.windows_path_aliases`) also maps each path value's own spelling, its backslash form, either drive-letter case, its MSYS spelling as that Git
  install's `cygpath -u` gives it (`replay_os.MsysPaths`, asked once per value; the MSYS
  stand-in for pid 1 starts before any helper call and lives for the run, so the mount table is
  set, and stays, before the first call), the cygdrive `/<drive>/<rest>` form as a fallback, and
  the JSON-escaped form of each backslash spelling back to its placeholder, so the up to 643
  records that print a path under `$TMP`, `$HOME`, `$ROOT` or `$DISP` compare as on unix. A
  native helper (replay-native) gets only the W-PATH-1 form `C:/...`: W-PATH-1 is its output
  contract, so its `/c/...`, `C:\\...`, `c:\...` or the call's own value echoed back (HOME is
  `$TMP/home` on a backslash `$TMP`: `C:\...\replay-1/home/.claude`) stays a difference. Plan
  W-PATH-1's `/c/x` vector is the MSYS case: W-PATH-2 never reads it (final), so w_path_1's msys-drive keeps it as given.
- **The `cmd=` helper environment** (done with the replay rules):
  `STORE_PLUGIN_ROOT=$PLUGIN` in the `C:/...` form for a `cmd=` helper (R0b strips a `\\?\`
  prefix in `plugin_root` as a backstop), TEMP and TMP set to the record's TMPDIR value
  (`$TMP/tmpdir`) and USERPROFILE to its HOME value (`$TMP/home`), and the `--subs LIST` filter
  on `call[0]`. The native rows count for no Windows test row before it; the Perl rows do not need it.
- **The fix `2813354`** in the kit's commit, for `cases-sh` (done).
- **A full A-3** (`DRY-RUN: PASS` with no PARTIAL, no EXCUSED and the type declarations) at the
  kit's commit and records, quoted whole with the kit id.
- For O-9 only: the probe kit (tests/windows/probes; not run on Windows yet), which
  `tools/windows-kit --check` holds to run.ps1's rules, and `tests/windows/probes/structure_test.py`
  (tools/check X-port) to one exact argv per session call,
  to `--plugin-dir` (no plugin install, no settings edit), and to `--max-turns
  $env:PROBE_MAX_TURNS`, `--model $env:PROBE_MODEL` and `--effort $env:PROBE_EFFORT` on every
  claude call but `--version`, with no `--dangerously-*` flag and no `--permission-mode
  bypassPermissions` (O-9's bound, in the tester's own Claude Code setup), and to arguments that
  are literal words, the bound values or the `--plugin-dir` value (O-9's row lists every form
  `--check` refuses on a probe-script line). PROBES reads a claude call on its own line and
  refuses one that goes on past it in any form (a backtick, a string or here-string over lines,
  a block comment, an open bracket): write each call on one line.

**One-off checks at the next Windows run** (from the triage; run by hand in the kit folder,
after O-8's run has printed DONE; nothing here has run yet). An earlier PC session handoff runs checks 2 to 4 and D-12-roots-budget alone with `-v` as a second runkit.py
run after the main run, `runkit.py --kit C:\winkit --git-root <a junction to Git for Windows in the
PC session's folder> --steps <the handoff's x-steps.json>` (six steps: x-argv, x-path, x-path-replay,
x-timeouts, x-timeouts-jobs1, x-d12), so their logs are masked and zipped like a run's. Check 1 is
in every run's facts (the device and inode numbers by Python and by Git's stat). Check 4's verbose
replay is the main run's replay-perl. Check 5 is read from the main run's cases-sh log. The checks:
1. FX-03: in Git Bash, run `python -c "import os; print(os.stat('C:/winkit').st_dev)"` beside
   `stat -c %d /c/winkit`. The two numbers are expected to differ; the second is what the replay uses.
2. FX-09: copy the filled argv that the replay-perl step's log prints on its second line (`{py} -X utf8
   -B tools/helper-replay --records {records} --helper "cmd={bash} $PLUGIN/scripts/{name}-store"
   --reference "cmd={bash} $PLUGIN/scripts/{name}-store" -v --jobs 4`) and add
   `--only '^(F2-6-log-stdin#[0-9]+/6/1|AT-C-05#[0-9]+/[23]/1|HT-B-01#[0-9]+/1/1)$'`
   (case numbers left out: they move when cases are added). All four are expected to pass with
   the argv file.
3. FX-26, the launcher's PATH: from cmd.exe, with PATH set to a folder holding a `git` file
   (`#!/bin/sh` and `echo stub`) and C:\Windows only, run `C:/winkit/gb/bin/bash.exe -c 'echo
   "$PATH"; command -v git'`. Expected [I]: /mingw64/bin and /usr/bin come before the stub folder,
   and `command -v git` names /mingw64/bin/git, which is why the replay sets the case's PATH itself.
   Then run the same replay-perl argv as in 2 with
   `--only '^(AT-E-01#[0-9]+/1/1|D-12-roots-budget#[0-9]+/1/1|M1-sessionstart-budget#[0-9]+/1/1|AT-ST-11#[0-9]+/[12]/1|AT-RM-15, AT-RM-16#[0-9]+/[34]/1)$'`
   (the `--only` value is one argument, no line break). The original text expected all 7 to pass;
   an earlier run's x-path-replay passed 3 and failed 4 (AT-ST-11 and AT-RM-15/16's records, which are
   among the Mac-recording cases, and D-12-roots-budget#131/1/1), each with the main run's lines,
   class R1 (3 shown, #131/1/1 inferred): the extra run's `x-d12-keep` keeps that one's folder.
4. FX-03/R3 hidden members and FX-11: replay-perl's step runs `helper-replay -v` (steps.json), so
   the main run's replay-perl log already prints every difference line; for FX-11 run the four R11
   records alone with `--jobs 4` and with `--jobs 1`.
   `--only '^(AT-E-03#[0-9]+/3/1|HT-RE-01#[0-9]+/1/1|HT-VE-01#[0-9]+/[14]/1)$'` (the argv has `-v` already)
   If the main run's replay-perl log shows any TIMEOUT line, run its argv again with `--jobs 1`.
5. FX-30: after cases-sh, check that root-physical's junction step passed, i.e. that MSYS `pwd -P`
   (<name>-store:44) resolves a directory junction to the plugin folder.
6. Owed since the 0.1.17 merge (the test-stage marker, "What the kit carries to the PC"): does
   MSYS Perl compare file owners? The extra run's `x-msys-owner` answers it (its log's `verdict:`
   line: `equal` means MSYS compares no owners there, so an elevated unpack would keep the Perl
   steps' test switches and turn the native helper's off). Only when the extra run did not run,
   run by hand in Git Bash `perl -e 'print +(lstat "C:/Windows/System32/kernel32.dll")[4], " $<\n"'`:
   two equal numbers mean the same. Report the answer either way, with whether the kit was unpacked
   from an elevated shell.

## Coverage of the Windows test rows

What a run gives today (Perl helper, no native build, no stub .exe; the probe kit only with `-Probes`), row by
row. `windows.yml` differs: `tools/windows-ci --check` says rows 1, 2, 3, 4, 6 and 7
named (all six partial) and 5 not covered; its row 3 runs the kit's `cases-sh` and `cases-entry`
argv (`tools/lib/test_windows_ci.py` compares the two), its row 4 runs with an API key on a
hosted runner, its row 5 has no Smart App Control on Windows Server, and its row 6 hides Git for
Windows by renaming it:

| Windows test row | Coverage | What is missing |
|---|---|---|
| 1 per-call replay | partial | Perl through the sh shim under Git Bash only, with the stock reference named. The Windows replay rules are in (tools/lib/replay_os.py: the PC's PATH, TEMP, TMP and USERPROFILE; only a mode's read-only bit; records with links, FIFOs, refused names or unenforced modes N/A); the 129 records that read pid 1 replay with a live stand-in for it, and under the MSYS helper the up to 643 that print a path Git Bash likely spells `/tmp/...` or `/c/...` (or JSON-escapes as `C:\\...`) map it back (both run once on Windows [D: an earlier run]; "Expected PC failures"). Native: provisional, see replay-native; it is asked per slice from R1 on |
| 2 portable scenarios | partial | locks, appends, kills and the port fixes with the Perl helper. On Windows 17 of the 56 scenarios are NOT RUN under Perl (see scenarios-perl): wait-int, wait-term and slow-child-hup until the runner gets console signals (RW); lock-record-live, skills-run-int, wait-hup, pf-watch-roots-guard-unchecked and w-fs-7-child-null (unix only); the four RW W-LOCK-4 scenarios; the two native-only ones (`w-lock-4-native-meets-perl-record`, round R2: it runs from the run after slice B ports save-copy; `pf-run-ms-deadline`); pf-git-optional-locks and slow-child-term (path_prepend has no Windows stub); and checkpoint-queue-term until the W-PROC-4 sleeper stub exists (a follow-up). Of those that run, 11 are KNOWN RED through their `windows` marks (the 7 pf-* port fixes still marked, with the roots-guard log_dir pair, lock-stale-start-time, the two W-FS-2 scenarios, which Perl fails against the native rule, and lock-held-no-record by its windows mark, P-W7); the other 28 run unmarked, among them the six pf-* scenarios and report-name-concurrent that 0.1.11's Perl passes; lock-helper-killed passed in a later run ("Expected PC failures"). R0a owes no test id (`tools/contract-platform --check --strict` passes); the ids still pending are a later round's (W-FS-1, W-FS-3, W-FS-4 and W-LOCK-1's split in RW; vector:w_proc_2.jsonl in R0b); file names (W-FS-5) only as spec vectors |
| 3 launcher and entry cases, Git Bash shim | partial | the static check, the sh shim's own suite and the conformance cases against the sh shim under Git Bash (`cases-sh`, staged with the sh stub helper; on the PC once the fix `2813354` is in the kit's commit). The Windows entry's cases wait on the entry and the SPEC.md §11 stub .exe, both built in Rust in RW; the entry rows take `--windows-routed` from `src/native/routing.json` and have no `--test-entry` yet |
| 4 hook forms, `$.process.run` | not covered | `-Probes` (O-9) runs the probe kit (`run-probes.ps1`) with the tester's install; run twice on Windows (two probe runs, PROBES.md; P-W1a answered on the Mac (proved, D-21); P-W8 open; on Windows, `${CLAUDE_PLUGIN_ROOT}` inside an exec-form command is still unproven (P-W1b showed it in args only)) |
| 5 Smart App Control, first-run Defender time | partial at best | the PC's current Smart App Control state, not a fresh install; Defender's first-run time only on the kit's first run |
| 6 with and without Git Bash | partial | with today's Perl, no-git-bash runs only `cases-check`; the replay rows' variants do not reach the helper (above); Git for Windows is installed on the Windows PC, so no-git-bash gives "Git off PATH", not "without Git Bash" (the true case waits for Windows CI once the repo is public) |
| 7 x64 and ARM64 | partial | one architecture per PC (the Windows PC's); no x64-under-emulation leg on an ARM64 PC |

What R0b, the slices and RW add to `steps.json` before their Windows runs (every Windows check goes here), each waiting on the Windows PC. The Windows test ids come from
`tests/contract/platform.json`. ROOT 28 (W-LOCK-4) and ROOT 30 (the seven test ids no task wrote) are recorded below, with the scenario files and `platform.json` (the W-LOCK-4 R0b row re-decided, below): - R0b, the exit on Windows: the `__test` vectors (a step that runs the R0b `__test`
  surface over `tests/vectors` through `tools/vectors-check`; no `steps.json` step yet), the
  regex-span goldens, and lock contention native against native through the R0b `__test` kit
  step below (2 and 8 `store __test lock_with` processes on one lock, started together by
  `at_ms` lines, as R0b's native/tests/lock.rs runs them; the portable lock scenarios drive
  `save-copy`, slice B, and append-interleave `log`, slice A, so `scenarios-native` runs them
  native against native from R2 and R1 on); and the further Windows checks, through that same kit step: the lock semantics (whether others can read the owner record
  while it is locked, where the Go and Rust spikes disagree), GetProcessTimes lstart and the
  Toolhelp walk (a process that refuses access must count as alive), Job Objects and long
  paths; a native-only step over the Windows-only spec vectors (W-PATH-1, W-FS-5, W-PROC-1) through `tools/vectors-check` (in R0b; no `steps.json` step runs it yet); and W-PROC-4's console half (built in R0b, never run on Windows): `tools/native-console-check --helper kit/bin/store-windows-<arch>.exe` (X-native
  runs the same tool over the dev build on macOS, and tools/native-linux over the musl build on
  Linux, so its lines and codes are checked there), which must print `NATIVE-CONSOLE: PASS (24
  pass, 0 fail)` and exit 0. Its lines, each within 3 s, with `STORE_TEST_MODE=1`: `store
  status` with `STORE_TEST_NATIVE_DO` set to `<catch>signal=<event>,sleep=5`, for `<event>`
  CTRL_C, CTRL_BREAK and CTRL_CLOSE, exits 143, 143, 143 with `<catch>` =
  `catch=TERM:143/INT:143/HUP:143,` (util::run's wait); 130, 143, 143 with
  `catch=TERM:143/INT:130,` (`wait`); 130, 143, 143 with no catch; `store hook Stop` (stdin
  `{}`) with `stderr=planted,` before each of those exits 0 with empty stderr;
  `signal=CTRL_SHUTDOWN` 143 and `signal=CTRL_LOGOFF` 70 (logoff goes on to the next handler).
  On Windows the seam first checks that the system holds the console handler (removing it must
  work; a failed check is a panic, 70), then runs it on a new thread. The four `os-*` lines
  start the `.exe` with CREATE_NEW_PROCESS_GROUP and send a real Ctrl-Break to its group
  (`os.kill(pid, signal.CTRL_BREAK_EVENT)`) once it has printed `ready`: 143 with no catch and
  with util::run's catch; 0 with empty stderr as `hook Stop` with `stderr=planted` before its
  sleep. os-run-child (`print=ready,child=30;pid=P;eventmark=M`: util::run waiting on a slow
  child through proc::run) sends the event only once that child has written its id to P, and
  then needs 143, the child gone within 2 s of the helper's exit (OpenProcess and
  WaitForSingleObject on that id; a child still there is ended and the line fails), and M
  absent (M is written first thing by the child's own handler, so it shows the Ctrl-Break
  reached a child that should be in a console group of its own; the helper's job can end the
  child before its handler writes M, so one run can miss a missing CREATE_NEW_PROCESS_GROUP).
  Those show the handler registered with the system, hook mode's stderr at NUL, and the Job
  clean-up ending util::run's child, which the seam lines alone cannot. Not here (RW, below):
  Ctrl-C and Ctrl-Break typed at the console and the console window closing, which reach every
  process on the console, a slow child too; so proc::run's wait for the helper's own handler
  after such a child ended first (`plat::await_console_event`) is first exercised there. An
  event while util::run starts its child (CreateProcess to AssignProcessToJobObject) is covered
  by exit.rs's spawn guard by reading only; tests/guard.rs checks that guard on macOS and
  Linux.
  Preconditions before a Windows run is booked (native/README.md, "Windows parts that need a pin first", lists every `todo!()` left on Windows, and the console half): R0b's step 9 pins W-TIME's built-in zone data (until then `timefmt` panics on any TZ, so `stamp_spec`, `w_proc_1` and
  every `lock_with` or `proc_ident` line with a `tz` fail there); it settles W-ENC's byte-path
  form (`plat::fs::path`: until then `real_path` and every file opened by a byte path panic);
  and it adds the `steps.json` step `native-console` for W-PROC-4's console lines above (it runs
  tools/native-console-check over the kit's `.exe`; a `steps.json` change moves a json_roundtrip line). Already in R0b: the OS random source
  (ProcessPrng, W-FS-7), W-PATH-3's absolute and inside-root rules, and W-PROC-4's console
  handler with hook mode's stderr to NUL;
- R0b, W-LOCK-4 rule (c) (ROOT 28, re-decided): R0b ports no
  subcommand, and the scenario's contender is `save-copy` (slice B), so R0b's Windows check of
  rule (c) goes through the native lock test surface (R0b's `__test lock_with`, its step 6) with
  a fixture record: no impl, no start time, an ended pid, a fresh ts; want lock-timeout and no
  stale. The PC has no cargo, so R0b's native/tests/*.rs do not run there: R0b adds one kit
  step, the R0b `__test` kit step, that sends through the .exe every R0b Windows check that goes
  through the `__test` surface: `__test lock_with` lines (`"os": "windows"`) for rule (c) with
  that fixture record, for native/native contention (W-LOCK-1: 2 and 8 processes on one lock,
  `at_ms` start lines), for appends (W-LOCK-2: `"op":"append"` lines from 8 writers started by
  `at_ms`, no torn or merged rows; the Windows hazard is a lock on a handle opened for append
  only), for a killed holder (W-LOCK-3: TerminateProcess of a `store __test lock_with` holder,
  then the contender's result, a takeover with `lock_stale` or lock-timeout, and the delay) and
  for the lock semantics, and one whose lock path is over 260 characters (W-PATH-6: the lock
  file's open and record write); `__test proc_run` lines for the Job Object rule (W-PROC-4: a
  timeout kills the job, and a kill of `store __test proc_run` running a slow child leaves no
  child), for W-PROC-4's cwd rule (`run-cwd-exe`: a `.cmd` run with its cwd in a folder holding a
  planted `afkprobe.cmd` names the bare `afkprobe` on its last line and gets the copy first on
  PATH, the child seeing NoDefaultCurrentDirectoryInExePath=1 although the caller passed 0; a
  control run of the `.cmd` by Python without the variable must run the planted file, a FACT line, else the line fails), for W-PROC-4's batch start (`run-batch-args`: a
  `.cmd` named with a folder starts through cmd.exe by its own name with std's batch line, and its
  child's argv equals std's own start's; `run-batch-percent`: a `.cmd` in a folder literally named
  `%AFK_PCT_PROBE%`, both under a folder named `R&D` in one named `José`, runs itself and echoes
  its own path in double quotes, not the decoy that variable names, the path compared by its ASCII
  parts since the echo writes the é in the console's code page (a FACT line says whether the
  output came back as UTF-8 text or as `$b64`; not run on the PC yet), while a control, cmd.exe
  given the path as it is, runs the decoy), for W-PATH-4's home (`home-env`: `__test plat_fs` home with
  HOME set, unset and empty, USERPROFILE for the last two), for W-PROC-4's own start (`run-own-start-args`, D-42: a `.com` copy of the helper started by its own name through CreateProcessW and the same copy
  as `.exe` started by std each run their own file, read every hard argv word as sent, and the own
  start's environment equals std's entry for entry, the `=C:` entries and the sort order included,
  the helper's own NoDefaultCurrentDirectoryInExePath=0 given to both children as 1)
  and for the child's stdin and stderr on the null
  device (W-FS-7's NUL half);
  `__test proc_ident` lines for start_time (GetProcessTimes), parent_and_comm (the Toolhelp
  walk), alive (W-PROC-3: a live pid, an ended one, a start time that differs, and a process
  that refuses access, which counts as alive) and host against `hostname.exe` (W-PROC-5). It
  has no line for W-FS-7's other halves: R0b registers no `__test` builtin for the random source (ProcessPrng, R0b's sha.rs) or the account name, so on the PC the random source is
  first used by slice C's nonce draw (`hook`, R3) and the account name by slice E's export
  (R4), and R0b's unit tests check the random source on unix only. It pins timefmt's Windows zone (W-TIME)
  first, since a `lock_with` or `proc_ident` line with a `tz` panics there until then (R0b native/README.md, step 9), and W-ENC's byte-path form (R0b's `plat::fs::path` on Windows, a
  `todo!()` until R0b step 9 pins it; P-W3 is not written yet) before any `lock_with` line, since
  the lock code opens and writes every lock and fixture file through it and a release build
  aborts on that panic; the `proc_run` and `proc_ident` lines do not go through it. Both pins are booking preconditions of the R0b run. `w-lock-4-native-meets-perl-record` (round R2) runs end to end in
  `scenarios-native` from the run after slice B (the R0b exit says so). At R0b the kit carries `store-windows-<arch>.exe` for this step, so `replay-native` and
  `scenarios-native` run too, both at `--round R0b`: `replay-native` keeps no record (R0b
  ports no subcommand) and passes with 0 replayed, and `scenarios-native` leaves every
  scenario NOT RUN by round or by `not yet ported`, so neither gives A-6 triage a tool-made
  FAIL;
- the seven test ids that had no task (ROOT 30): `vector:w_path_3.jsonl` (W-PATH-3) goes to the vectors, and runs at R0b once written, through the Windows-only vectors step above;
  `scenario:w-path-6-long-path` (W-PATH-6), `scenario:w-proc-5-host` (W-PROC-5) and
  `scenario:w-fs-7-devices` (W-FS-7, with the unix-only `scenario:w-fs-7-child-null`) are written, so `tools/contract-platform --check --strict` passes (the route-only ids below stay pending for RW, which
  `--strict` accepts). The three run under Perl wherever no `--round` is given, and native in
  `scenarios-native` from the round of the slice that ports their calls: w-proc-5-host and
  w-path-6-long-path from R2 (save-copy, slice B), w-fs-7-devices from R4 (report, slice E);
  w-fs-7-child-null is unix only and never runs on the PC. Until then R0b checks their rules through the R0b `__test` kit step above
  (`lock_with` with a path over 260 characters, `proc_ident`'s host against `hostname.exe`,
  `proc_run`'s null device); the route-only scenarios go to RW: `scenario:w-fs-3-link-fallback`
  (W-FS-3), `scenario:w-fs-4-junction` (W-FS-4) and `scenario:w-lock-1-failure-split` (W-LOCK-1's
  failure split), with `scenario:w-fs-1-acl` below (R0A-TASKS, root addendum);
- the W-FS-2 rule (retry a sharing violation for up to 500 ms) in the native helper: the two
  W-FS-2 scenarios run today against Perl and are judged against that rule; they drive `hook
  Stop`, so they run native from slice C (R3, their `round`);
- for row 6, the PC's PATH in the helper's environment (today the replay gives it the record's);
- from R1 on, each slice's per-call replay: before each slice's Windows run, the `--round` of both native steps, `replay-native` and `scenarios-native` (R0b today), becomes that run's round (R1, R2, ...): whoever builds that run's kit raises the two together, in the commit that puts the slice's build in it, and
  `tools/windows-kit --check` rule STEPS fails when they differ or a native step has none. The round keeps the records of the slices the build ports (the port's slices, matched on `call[0]` as `--subs` is) and tells the scenario runner which slices it must port (a
  `not yet ported` answer from one of them FAILs). Nothing yet ties the round to the build
  itself: a run that forgets to raise it runs fail-open (a lost subcommand NOT RUN).
  `--only` cannot do it: it is a regex over record ids (`F2-6-log-stdin#139/5/1`: case id,
  title, call numbers), not over the subcommand a record calls (over today's 1,115 records,
  as counted then: `--only save-copy` matches none of the 23 records that call it, `--only
  hook` none of 433, and `--only log` matches 16 records of which 6 call `log`, of 31 that do);
- RW: the Windows entry and the SPEC.md §11 stub .exe for `cases-entry`, the stub built in Rust
  with the entry (one toolchain, and the stub is useful only once the entry exists); the entry rows' `--test-entry`; `scenario:w-fs-1-acl` (W-FS-1, platform.json round RW,
  with its security review); the three route-only scenarios above (ROOT 30); the other four
  W-LOCK-4 scenarios (`w-lock-4-native-foreign-age`, `w-lock-4-perl-meets-native-record`,
  `w-lock-4-perl-killed-native-waits`, `w-lock-4-native-killed-perl-waits`: each needs an MSYS
  Perl and a native helper at once, and `tools/lib/scenarios.py` puts them NOT RUN on Windows
  until the runner's two-helper invocation there, RW work; ROOT 28 keeps them in RW); and the
  runner's Windows signals (Ctrl-C, Ctrl-Break), which wait-int, wait-term and slow-child-hup
  wait on, with a console-wide event during a slow child (a Ctrl-Break to every process on the
  console, as typed at the keyboard, and the console window closing, the runner shielded from
  it): the child gets the event too, and the helper must still exit 143 (proc::run waits for
  its own handler before it drops util::run's catch). The W-PROC-4 sleeper stub (a follow-up) lets slow-child-term and
  checkpoint-queue-term run on Windows from slice B (R2: save-copy and checkpoint); R0b's Windows
  Job Object check is the native process test surface (R0b's `__test proc_run`, its step 7),
  through the R0b `__test` kit step above.

Any `steps.json` edit (a new step, a slice's filter, a changed `serves`) changes its sha256,
which `tests/vectors/json_roundtrip.jsonl` pins (it holds every JSON file of the repo): run
`tools/vectors-gen --write`, then `tools/vectors-gen --check`, and commit the regenerated file
with the edit, or X-port (`tools/check integration`) fails.

## Expected PC failures that are not Windows defects

**What an earlier run showed** (at commit `8b17be36`;
`tests/windows/BASELINE.md`, the baseline's record, has every group with its evidence and its status after the fixes) [D: the run's logs].
Most failures were the kit's and the test tools', which had never run on Windows; the rest are
Git Bash/MSYS behaviour, limits of the Perl helper on Windows and port requirements. None was
Mac-red. By step, with the group names BASELINE.md uses:

| Step (PC result) | Kit or test tool (fixed or owed) | Expected on the PC until its fix (FX id of the run's triage), or for good |
|---|---|---|
| shim-suite (121 pass, 2 fail, 10 skip) | the 8 `record-*` tests skip with "no test build" (no `python3` under Git Bash, or the temp root in the kit's repo: FX-01 and FX-16's `python3` lookup) | `crash-hook-watchdog` (L1, the 0.1 s sleep clock: until FX-16, a real clock); `manifest-not-executable` (L2: under Git's `noacl` mounts `chmod 644` cannot clear the exec bit of a `#!` file: until FX-06, N/A or a `noacl`-aware check); `pg_count` reads 0 under Cygwin's `ps`, so the group-empty checks of the crash-hook cases pass vacuously (no failure, no coverage; FX-16) |
| replay-perl (370 pass, 587 fail, 128 N/A) | R2 (128: the temp root in the kit's work tree; FX-01, this layout, expected to fix it [I]), R3 (112: Python's `st_dev` is not MSYS's; FX-03; the facts now record both), R5 (2 of its 10: the plugin stage's padding in the MSYS spelling; FX-15), R10 (4: `$CCTMP`; FX-12), R12 (1: the runner's pid unseen by MSYS; FX-13), R13 (1: a backslash path in JSON; FX-08), R14 (1: a pre-state root path's spelling; FX-20's first part) (tool fixes owed) | for good: R1 (276: the Perl helper takes `C:\...` and `C:/...` for relative paths or drops them) and R5's other 8 (the Perl helper's extra git line), accepted limits of Perl on Windows, the port's W-PATH vectors (FX-25, no Perl change); R7 (6: MSYS Perl reads no start time, Cygwin's `ps` has no `-o lstart`); and, whatever the commit, the 9 records of "Records of the Mac recording" that fail under a temp root outside the system temp folder, the Mac's dry run under the kit's `w/t` too (replay-perl's `mac_fails` in steps.json: AT-IC-02 x5, AT-BD-01#2/6/1, AT-WD-10#114/7/1, AT-WD-11#119/5/1 and #120/5/1; FX-01, FX-03 and FX-25 are not expected to remove them). Until their fix: R4 (23: the wait grammar's `file:`/`exit:`/`marker:` end a path at the drive colon; FX-04, the Perl helper reads the spec at run time, removes 22 of them); R6 (10: AT-PR-RA-prod-cases k8-k17 run `make`, which this PC does not have; FX-07, N/A); R8 (6: `noacl` exec bits; FX-06, N/A); R9 (4: MSYS argv parsing; FX-09, a test-tool argv fix); R11 (4 calls at the 60 s cap, intermittent; FX-11, a retry) |
| scenarios-perl (1 pass, 13 fail, 14 NOT RUN, 12 KNOWN RED) | S1 (3: bucket `winkit`; FX-01, this layout, expected to fix it [I]), S2 (5: raw `C:\` in the hook payload's JSON; FX-08), S4 (1: `lock-helper-killed`, a pid namespace; FX-13), S7 (3 KNOWN RED for the wrong reason; FX-21) (tool fixes owed) | until their fix: S3 (1: MSYS argv; FX-09). `lock-stale-start-time` (S6) and `lock-holder-live` (S5 and S6): KNOWN RED under Perl on Windows by their FX-14 `known_red.windows` marks; `lock-holder-live` should pass, printing "drop the mark", once FX-14's R1 Perl rule lands. `lock-held-no-record` (S5: MSYS Perl's flock does not see the stand-in's LockFileEx hold) gets no mark: it stays an expected failure, the P-W7 probe's record, whatever the commit |
| cases-sh (11 pass, 17 fail, 16 NOT RUN) | C1 (13: Git's `bin/sh.exe` wrapper puts its own perl first; FX-05), C3 (1: `tools/build` refused an `--out` in the kit's repo; FX-01, this layout, expected to fix it [I]), C4 (1: no `PROCESSOR_ARCHITECTURE` in the step's env; FX-18), C5 (1: a seam case with no native-target precondition; FX-19) (tool or case fixes owed) | until its fix: C2 (1: MSYS argv parsing; FX-09). For good: `root-physical` NOT RUN (WinError 1314: no Developer Mode and not elevated, so no symlinks), by design; FX-30 adds a junction step to it that runs without them. Since then (not run on Windows): the runner maps the kit's `<gb>/bin/sh.exe` to `<gb>/usr/bin/sh.exe` with MSYSTEM set (FX-05), so the 13 C1 cases should see the fake perl, and hook-exec-failed, sel-forced-cannot-run step 4 and hook-stdin-bytes' exec-failed step give the sh shim's exec-failed fallback its first run under MSYS (126 and 127); targets-from-os gets PROCESSOR_ARCHITECTURE (FX-18); root-physical step 3 (a directory junction) runs without Developer Mode, which checks that MSYS `pwd -P` (<name>-store:44) resolves it to the plugin folder (FX-30) |
| perl-suite (run B: 32 pass, 189 fail; it overlapped run A, so its counts are not final; FX-23: runs alone from now on) | P1 and P3 (the store root in the kit's work tree and no git on run.pl's helper PATH; FX-01 with FX-02), P2 (git on run.pl's helper PATH; FX-02), P7 (`shasum` in a fixture; FX-07, with FX-02) (owed: the layout here, git and `shasum` on run.pl's PATH) | until their fix: P4 (5 now, about 59 more behind P1/P2: `noacl` modes; FX-06); P5 (5: no live pid 1 under MSYS; printed `# SKIP needs unix-pid1` by FX-10's needs token); P6 (1: HT-WA-03's wait reads no start time, as R7; its two `@1` steps printed `not run here` by FX-10's `ps-lstart` needs token, a limit of Perl on Windows, not fixed); P8 `AT-ST-10` (its setup renames to `x*[y].env` and to a name with a newline, which NTFS refuses; FX-17) |
| scenarios-native (PASS, 0 run) | none | at R0b every scenario is NOT RUN; RESULT.txt now says `PASS (0 run)` |

For the baseline at the next Windows run: a group above whose FX fix is in the kit's commit and that still
fails is a finding about that fix, not an expected failure (A-6's "gets that class" rule does
not cover it); only the groups marked "for good" and `lock-held-no-record` keep their class
whatever the commit. A group's FX id is that of the run's triage (BASELINE.md names
the fixes the next kit needs first in "What the next Windows run needs", and what was done about each in "Status of the fixes": FX-04, FX-25 and FX-22's port half are not in this
commit, so R4 still fails for the tools' or the spec's reasons; FX-09's argv file reached the scenarios and cases runners later, so S3, C2 and pf-unset-values are expected
to change [I]).

Also expected under Git Bash: the MSYS Perl helper writes `+00:00` for an IANA zone
(`TZ=America/New_York`, `Europe/Berlin`: Git Bash's runtime has no zone data), while fixed and
POSIX-parseable zones (`Etc/GMT-3`, `UTC`) work, so a record with an IANA TZ differs in its `ts`
offset by the environment, not the helper [I: from one record's difference]; the native helper
carries its own zone data (W-TIME). Windows' python.org Python has no `tzdata` either, so the
replay compares those three records' zones literally (a NOTE says so; it cost nothing in an earlier run).

**The replay tool on Windows (replay-perl, and replay-native later)** ("Before a Windows run"): without the Windows replay rules the classes below fail for the tool's reasons, not the
helper's, so a kit must be built at a commit that has them all: ROOT 7's rules for the first four, and the pid-1 stand-in, the Git Bash path
spellings and the replay's one Windows path form for the fifth, sixth
and seventh. Without them `tools/helper-replay` compares a post-state's mode literally
(`tools/lib/normalize.py`, from Python's `lstat`), restores a record's pre-state as recorded,
hands the helper pid 1, spells a path only as `C:\...` and `C:/...`, writes backslash paths
into JSON files and the stdin, and keys its walk of the post-state with backslashes. Counted over the 1,115 records of `tmp/golden-d3-r1` (the
1,124 of the d4 pair give the same pid-1 count) [D: the counts; I: what CPython, MSYS and
Windows do with them, beyond what an earlier run's replay-perl showed]:
- **modes, 998 records:** their post-states hold 4,693 file entries of mode 0600, 147 of 0400, 4
  of 0644 and 2,008 folder entries of 0700, while CPython on Windows reports only 0666 or 0444
  for a file and 0777 or 0555 for a folder. Rule: only the read-only bit is compared;
- **links, 27 records:** their pre-state restores a symbolic link with `os.symlink`, which on
  Windows needs Developer Mode or admin rights. Rule: N/A;
- **FIFOs, 12 records:** their pre-state holds a FIFO, which the restore skips where Python has no
  `os.mkfifo`. Rule: N/A;
- **file names, 26 records:** their pre-state holds a name Windows refuses (W-FS-5: a newline,
  `"`, `*` and the like). Rule: N/A;
- **pid 1, 129 records:** 100 set `STORE_TEST_CLAUDE_PID=1:<start>` in their environment and
  seams (95 with `$LSTART1`, pid 1's start text, and 5 with a fixed text; `RUNNER_LSTART` is
  `external` in every record and needs no value), so the helper takes pid 1 for Claude Code's
  process and checks that it runs; 29 more, under another seam, name pid 1 or `$LSTART1` in
  their pre-state (session and lock files, `by-pid/1-<start>` names), which the helper checks
  the same way. Windows has no pid 1, and `lstart()` returns nothing for it there (the 1970
  fallback text; `$RUNNER_LSTART` is the replay's own start from the OS). None of the 129 holds a link, a FIFO or a refused name. Rule: a live stand-in in pid
  1's place ("Before a Windows run"); `n/a:pid1`, a WARN line and a failed run when it
  cannot start. On macOS, replaying the 100 seam records with a stand-in that has already
  ended fails 17 (HT-HC-01, HT-JV-02/03/04/05, HT-B-01); with pid 1's start unknown and no
  stand-in, 11 fail; with the helper made to see no pid 1 at all (`kill 0` fails, start
  unknown), 28 of the 129 fail without the stand-in (HT-HC-01 7, HT-JV-04 5, AT-ST-06 4,
  HT-JV-02 3, AT-ST-05 3, HT-PI-01, HT-JV-03, HT-JV-05, HT-IN-01, HT-B-01, AT-M5-04) and all 129
  pass with it; the other 995 d4 records do not depend on pid 1 [D: macOS; I: Windows]. Under replay-perl the records whose call compares the
  stand-in's start with what MSYS Perl's `ps -o lstart=` reads may still differ: Cygwin's `ps`
  has no `-o` [I], a limit of Perl on Windows, classed as such, not as the rule's;
- **path spellings under Git Bash, up to 643 records:** their stdout, stderr or post-state files
  hold `$TMP` (550 records), `$ROOT` (203; `$HOME/.claude/handoffs`), `$DISP` (179) or `$HOME`
  (10). The MSYS runtime gives the Perl helper HOME, TMPDIR, TMP and TEMP, and its cwd, in
  POSIX form [D: the Cygwin runtime converts those variables when a Windows program starts an
  MSYS one; not checked on the PC], through its mount table: Git's `/tmp` mount is the temp
  folder (`usertemp`), under which the kit puts every root, so a path it prints under them is
  likely spelt `/tmp/...`, else `/c/...`; a path from argv stays `C:\...` and comes out of the
  helper's JSON as `C:\\...`. Rule (an MSYS helper only; a native one owes W-PATH-1's `C:/...`):
  on Windows each path value also encodes back from its backslash form, either drive-letter
  case, its MSYS spelling as the Git install's `cygpath -u` gives it, the cygdrive `/c/...` form
  and the JSON-escaped form of each backslash spelling. In an earlier run TMPDIR, TMP and
  TEMP reached the helper as `/tmp/...` in run A (cases-sh's `/tmp/launcher-cases-*`, the
  scenarios' `/tmp/scen-*`) and not in run B, which overlapped it [D: an earlier run]; how many
  of the 643 print such a spelling is still open [I] (P-W3 asks what HOME, TEMP and the cwd reach
  the helper as);
- **the replay's own path form, 1,006 of the 1,124 d4 records (and 904 for JSON):** the
  replay's temp folder is a backslash path (`C:\...\replay-1`), and `$HOME` resolves as
  `$TMP/home` on it (`C:\...\replay-1/home`). 1,006 d4 records have a post-state entry below
  a root (every golden call sets STORE_TEST_TRACE under `$TMP`): a walk joined with backslashes
  reads `$TMP\trace-1.log` against the recorded `$TMP/trace-1.log`, missing plus unexpected,
  under either helper. 904 hold a JSON pre-state file or a JSON stdin that names a path under a
  placeholder: filled with a backslash value it is no JSON (`"C:\Users"`). Rule: on Windows
  the replay keeps one form, W-PATH-1's `C:/...`, in what it writes into files and the stdin,
  in its walk (the root's `C:/...` form, then `/` and the names) and in what the restore wrote;
  a native helper's output encodes back from that form alone. [D: the counts, scanned over
  `tmp/golden-d4-r1`; the rule ran once, in an earlier run's replay-perl.]
- **an earlier run's replay-tool classes (R3, R5, R6, R8, R9, R10, R11, R12, R13, R14 and the over-broad N/A;
  baseline triage):** fixed in the replay tool (`12c7aa65`) [D: macOS
  tests and plants; I: Windows]. A kit must be built at a commit that has them. replay-perl prints at
  most one NOTE about the MSYS runtime. It counts failed attempts and the records spelt by the
  /<drive>/ fallback; a fallback count that is not 0 means cygpath gave no mount prefixes, and that
  run's path rows are not evidence. It also names any volume whose device number `stat -c %d` could
  not read; then that run's dev:ino rows are not evidence either, even if no attempt failed. Every
  call that ran past the 60 s cap prints `TIMEOUT <record>: still running at the 60 s cap:
  <processes>; replayed alone: <result>`. Under replay-perl the record runs once more alone, and that
  result counts; any other helper prints `...; not replayed again ...: fail`. The REPLAY line counts
  these. Compare which records time out across runs: different ones each run means an intermittent
  MSYS stall; the same ones again when replayed alone means a deterministic cause that gets its own
  look. The 7 stub or hidden-git PATH records (AT-E-01#12/1/1, D-12-roots-budget#131/1/1,
  M1-sessionstart-budget#144/1/1, AT-ST-11#182/1/1 and #182/2/1, AT-RM-15, AT-RM-16#88/3/1 and
  #88/4/1) now replay under replay-perl, with the case's PATH set after Git's launcher [I]. Check a
  FAIL there against the launcher-PATH one-off ("One-off checks at the next Windows run") before it
  counts as a Windows or Perl result.

  Every record whose call ran prints `TIME <record>: started <UTC>Z; call N ms;
  spawn M ms; <result>`. `call` is the time from the helper process's start to its end on the
  monotonic clock (the span the 60 s cap bounds); `spawn` is the time the process took to start.
  For an earlier run's slow records (AT-E-01..04 #12-#15, HT-RE-01/HT-VE-01 #213-#218;
  HT-RE-01#213/4/1 printed only `replayed in 202804 ms`, which included the process start) read
  both: a large `spawn` is slow process creation, and a large `call` with a small `spawn` is a
  slow call. Compare `started` times across records to see what ran at the same time. The line also gives, after `spawn`, the replay tool's own work
  for the record: `restore` (the pre-state written), `walk` (the post-state read), `encode`
  (ph.encode of what the walk holds), `define` (the values the inputs pin and each side's define
  pass), `prime` (the numbering), `compare` (the rest of the comparison), `clean` (the temp
  folder's removal) and `record` (the record's whole span in the replay process), each in ms, then
  the result. Each phase is wall-clock time within one job. Under `--jobs N` the jobs are threads
  of one Python process sharing its interpreter lock, so time spent waiting for the other jobs is
  inside every phase, not a separate share. `record` minus `call`, `spawn` and the phases is
  per-record overhead outside them: a median of about 55-60 ms and a p90 of 120-160 ms over
  d6-r1's 1,090 TIME lines at `--jobs 3` on the Mac. To read one record's own costs, replay it
  with `--only <id> --jobs 1`. A big text's shape search is made once per replay process, so the
  first record that holds that text pays for it: AT-E-02#13/3/1 took 8.6 s after #13/1 and #13/2
  in one `--jobs 1` run, but 21.7 s alone (12.9 s of it in define). For a Windows run's idle time
  (one such run's replay-perl spent about 4,098 of its 5,036 s with no call running) read the phases: a
  large `encode` or `define` beside a small `call` is the replay tool's work, not the helper's.
  The exact skips that cut the Mac's stock d6-r1 replay from 847 s to 395-487 s
  (tests/golden/FORMAT.md, "Reference pair") have not run on Windows yet [U until the next Windows run]. A record that holds this replay's own runner pid where the runner rule reads it in a text the replay
  compares (the call's argv, cwd, stdin, stdout, stderr, state paths and link targets, and the files it
  wrote) or where a pid stands in what the call is given (a pid file, a JSON pid member, `pid:N`, a
  by-pid name, a handoff's `Leftover: N ·` line) prints `...; replayed in a fresh process: this replay's
  runner pid N is a number the record holds (...)` and is replayed by a child helper-replay with
  another pid (the gate's HT-LT-05 (CR-F9)#202/8/1). `replayed again: the call's pid N is
  a pid the record was given (...)` names a call that was run again because its own pid matched a
  given one. Neither is a finding. replay-perl's three no-op-save records (AT-ST-09 b #99/4/1, AT-ST-09 c
  #101/4/1, F2-4-reconcile-state #137/2/1: `mtime written during the call vs kept from before the
  call` on the watch cache's rows.jsonl in an earlier run) are expected to pass (NORMALIZE.json noop-truncate-mtime, D-16). That NTFS keeps the mtime on a same-size truncate is
  still inferred: a FAIL there with another first difference is a finding.
The first five classes together, with the 100 seam records for the fifth: 1,027 of the 1,115
records; 998 of them on modes alone. With all
seven rules in the kit's commit, a replay-perl difference in these classes is a finding about the
rule, not an expected failure: the baseline classes it "replay tool" and names the rule. What an earlier run answered [D: an earlier run; BASELINE.md "What the runbook left open"]: MSYS Perl's `kill
0` sees the MSYS bash stand-in by the pid that bash prints (yes); MSYS Perl's `start_time` reads
nothing for the stand-in (R7); TMPDIR, TMP and TEMP reach the helper as `/tmp/...` in a run
that overlaps no other (run A; not run B, whose mount table another kit's MSYS processes had
set: an open Git Bash window started first sets its own, with its own temp folder as `/tmp`, and
`cygpath -u` answers from whichever is set, so the aliases follow it; the facts now record the
`/tmp` mount and `cygpath -u` of the temp root before each git-bash step, with a WARN when it is
not `/tmp/...`); `cygpath.exe` sits beside the helper's MSYS program (yes; one call stalled for
30 s). Still open [I]: that the helper prints no other spelling (a mixed `/c/...\...`, a
folder's 8.3 short name such as `RUNNER~1`; native `git.exe` answers `C:/...` toplevels, which
measure.pm drops, inferred from traces). The native helper meets the same pid-1 question on
Windows: it gets a Python stand-in, whose Windows pid it checks and whose start
(GetProcessTimes) `$LSTART1` carries [I].

**The stock reference.** replay-perl names itself as `--reference`, so a refresh call's kept git
index is judged by stock Perl through Git Bash. replay-native's `<reference>` is `none` on a PC
without Git for Windows: those indexes (about 44 per macOS recording) then count as differences
whose note says why, a class of their own.

**Records of the Mac recording.** The Linux replay of the same records  failed records for reasons of the Mac recording, not of Linux; the PC replay is
expected to fail them for the same reasons [I: probable reasons, from the Linux run; not run on
Windows]. These are the failures of records made at the kit's own commit. Records made before the merge `fc62573a`, the d4 pair and `tmp/golden-r7` among them, fail about 89 more at the port's head [D: a stock replay of the d4 pair at `f5129098`, 89 fail; at `69579a47`
90, the one more, HT-PB-01#204/43 on a pid, passing alone]: 77 on
the line number of Perl's `Use of uninitialized value $r in split` warning in skills/core.pm (253
recorded, 254 now) and 12 on the watcher writes and status line the H-1 fix changed (AT-RM-15/16,
D-12-roots, D-12-roots-budget, M3-reconcile-refused-root; tests/golden/FORMAT.md "Reference
pair"). A kit built at that head therefore needs a recording of its own (A-1; the d5old pair,
made at `df90bcd5`, is not one, as it holds a `referenced-budget` row in `AT-E-02#13/2/1`; the
d5 reference pair, made at `27136655` with AT-E-02's cap step on the sweep budget seam, holds
none there and is one for a kit built at that commit or one with the same `plugin/`, cases and
fixtures):
- **The 9 records that fail under a temp root outside the system temp folder** [D: a full dry run under the kit's `w/t` at `4eb8f617` with those records: `REPLAY: FAIL
  (1124 records: 1069 pass, 9 fail, 46 skipped)`, these 9 and no other; an earlier run's run A, the
  identical first FAIL line for all 9; I: the cause, likely the Perl helper's temp prefixes
  (transcript.pm's and sweep.pm's: macOS's `/tmp` and its per-user temp folders), which neither the Mac's
  `w/t` nor the PC's `C:\winkit\w\t` is]. They are replay-perl's `mac_fails` in steps.json,
  which the dry run (A-3) wants exactly, and expected PC failures whatever the commit; FX-01,
  FX-03 and FX-25 are not expected to remove them:
  - **AT-IC-02 (5 records, `post "$DISP": missing` at call 2 of none-mod-idle,
    none-mod-not-idle, notice-mod-idle, notice-mod-not-idle and return-mod-idle):** the evidence
    copy's `cwd` was redacted as high-entropy on the Mac (its temp path under the Mac's per-user
    temp folder, random-looking). With `helper-replay -v` each prints 8 differences,
    all of that evidence copy: the 3 `$DISP` folders and its `$SID.jsonl` and `MANIFEST.tsv`
    missing, `$WATCH/$SID.classic.jsonl`'s `$[3].dest: string vs null`,
    `$WATCH/$SID/compactions.jsonl`'s `$.evidence.redacted: 1 vs 0` and
    `$WATCH/evidence-index.tsv` missing; without `-v` the replay printed the first 3, so an earlier run's run A showed those 3 alone. The other 4 records print one difference each.
  - **AT-BD-01#2/6/1, AT-WD-10#114/7/1, AT-WD-11#119/5/1 and #120/5/1 (4 records):** `$[n].missing:
    2 vs 0`. BASELINE.md classes AT-WD-10#114/7/1 and AT-BD-01#2/6/1 under R3 and AT-WD-11's two
    under R1 by their first difference; that placement is confounded by this cause.
  PRIV-02-symlinks#148/1/1, which failed in the earlier five-case re-take under `w/t` (an earlier dry run's kit), passed in the full run (not looked into further; it is N/A on the PC).
- **AT-ST-10, AT-ST-11, HT-EV-01, HT-EV-02:** `git format-patch` ends with git's version, so the
  patch bytes and their counts differ with the PC's Git version.
- **AT-RM-15/16:** git facts differ from the Mac's.
- **AT-M5-07:** a replay-fidelity limit (stored device and inode numbers), not a platform
  difference.
- `AT-ST-04 (RRP-05 cross-session finish via an ended- record)#92/2/1` depends on load. The Perl
  helper's orphan pass has a 1,000 ms budget (plugin/helper/lib/orphans.pm `$PASS_MS`), and its
  backstop full scan, which writes `$WATCH/.orphans/.fullscan` and `.lock`, runs only while that
  budget lasts. A replay of the call over the budget prints `post "$WATCH/.orphans/.fullscan":
  missing` and `post "$WATCH/.orphans/.lock": missing`, which helper-replay's budget rule does not
  excuse (no `referenced-budget` row). It happened in an early Mac dry-run try (1,907 ms at a
  load average of about 100-135; 153 ms alone); an earlier run printed no FAIL line for it. A PC FAIL
  of it with exactly those two lines is read by its `replayed in` time: over 1,000 ms it is the
  orphan pass budget (the Mac's load, or the PC's slower calls [I]); an older kit had no alone rerun of it on the PC, so the extra run's `x-st04-alone` replays it alone before it is
  classed.
- Records of cases with `needs: [darwin]` (AT-P-14) print `N/A`; `needs: [nocase-fs]`
  (CR-F5-repo-roots-case) depends on NTFS's case handling, a fact to read, not a defect.

**Scenarios with today's Perl (scenarios-perl)** [D: an earlier run, BASELINE S1-S7; the
rest from the scenarios and `tools/lib/scenarios.py`]:
- **W-FS-2 (`w-fs-2-foreign-reader`, `w-fs-2-replace-while-open`):** they run on Windows only and
  hold the native helper's rule (retry a sharing violation for up to 500 ms, plan W-FS-2). Today's
  Perl helper is judged against that rule and has no retry, so both are KNOWN RED under MSYS Perl
  through their `windows` marks (D-3; in an earlier run hook Stop ended after 187 ms against the
  450 ms floor, and last-stop kept its old time; whether the rename was refused or the hook wrote
  nothing is open [I]). A native helper must pass them (slice C, R3). foreign-reader's mark rests
  on wall time: a `drop the mark` FAIL there on a slow PC can mean MSYS Perl's Stop took 450 ms or
  more, not that Perl gained the retry, so rerun it alone before dropping the mark.
- **The scenarios with a stand-in's hold.** `lock-held-no-record` fails under MSYS Perl for good and
  reports KNOWN RED through its `known_red.windows` mark (its five failure lines: exit 0
  with a saved copy, the `^REFUSED: lock-timeout$` mismatch, no 4.9 s wait, one copy file, no
  `failed:lock-timeout` row; a pass FAILs with `drop the mark`). It is the P-W7 probe
  record (MSYS flock does not see the stand-in's LockFileEx, so the save does not wait: S5,
  the save took the lock at once, 228 ms in an earlier run; W-LOCK-4, the Perl side), an
  expected PC failure, not a defect of the helper's own rule. `lock-stale-start-time` is
  KNOWN RED under MSYS Perl on Windows only (a native run must pass it): the stand-in writes an
  `impl: native-win` record there, which Perl never breaks (W-LOCK-4 (b)), so the save waits 5 s and
  refuses with lock-timeout. By the same rule `lock-holder-live` passes there (seen on 2026-12-31) and
  `lock-holder-killed` ends in the lock-timeout that its `expect_on.windows` allows [I: not run there
  since].
- **`lock-contention-2` and `-8`** passed in an earlier run (S1 fixed by the layout, FX-01).
  **`lock-helper-killed`** missed its kill 15 times in 15 tries in an earlier run. The log could
  not tell taskkill's start-up, a record that never matched, and a kill that did not reach perl.exe
  below bash.exe apart. The runner now keeps the call's process tree listed while it polls and
  kills it in-process, deepest process first (no `taskkill.exe`). A FAIL line says how each try
  missed (no matching record, or the call had left the lock), the kills' time in ms, how many
  processes each ended, and how many fell back to taskkill. None of this has run on Windows, so a
  PASS or a FAIL there is a result to read, and a FAIL's detail names the cause.
- **`slow-child-term` and `checkpoint-queue-term` are NOT RUN, not failures:** the runner has no
  Windows sleeper stub yet (a follow-up, slice B/R2). Once it exists only the Job Object rule
  is checked there (`expect_on.windows`: the caller killed and no children left; no exit 143,
  since the runner has only TerminateProcess), and under MSYS Perl a FAIL on no children left is
  expected.
- **Marks:** KNOWN RED holds only when every failure line matches the mark's `fails`
  patterns, and every line is printed (FX-21). On the PC, pf-git-optional-locks is NOT RUN
  (path_prepend has no Windows stub), and pf-locale-quiet allows Git Bash's own setlocale warning.
  pf-unset-values and pf-trailing-newline FAILed on MSYS argv in an earlier run; with FX-09's
  argv file in the scenarios runner they are expected KNOWN RED through their marks [I]. Every
  round fails if a hook logged a watch_error payload row in $WATCH/unknown.classic.jsonl (FX-08).
  The roots-guard log_dir pair (pf-watch-roots-guard-logdir, -no-fallback) is KNOWN RED under MSYS
  Perl through its `windows` marks (R1, D-3, FX-25: a Perl-on-Windows drive-path limit, no Perl change). The runner writes log_dir as a `C:\...` realpath, and Perl's paths.pm
  clean_path takes it for a relative path and joins it to the cwd. pf-watch-roots-guard and -cli
  have no log_dir and pass; a native helper must pass all four.
- **Expected in an older kit, scenarios-perl:** 45 scenarios: 9 or 10 PASS, 1 or 2
  FAIL (lock-held-no-record, for good; lock-helper-killed: unproven), 17 NOT RUN (16 by
  rule, checkpoint-queue-term at run time) and 17 KNOWN RED. The argv file (FX-09) changes how
  these calls start on Windows, so a change in their result is the argv file's doing, not a new
  defect: append-interleave's writer (its --json word; expected to PASS [I]); pf-unset-values and
  pf-trailing-newline (expected KNOWN RED by their marks [I]); and four that are KNOWN RED
  already, whose `windows` patterns equal their unix ones, so KNOWN RED should hold [I]:
  pf-ascii-digits (non-ASCII digits), pf-cw1-no-sid and pf-cw1-skills-no-sid (empty, blank-only
  and `${CLAUDE_SESSION_ID}` words) and pf-strict-forms (an empty word).
- **Expected with the platform ids in the tree, scenarios-perl:** 50
  scenarios: 18 NOT RUN (17 by rule, w-fs-7-child-null among them: unix only, path_prepend;
  checkpoint-queue-term at run time) and 17 KNOWN RED, as above. w-proc-5-host,
  w-proc-5-host-written, w-path-6-long-path and w-fs-7-devices run under Perl with no `windows`
  mark, expected PASS [I: not run on Windows]. **A Windows run with that tree:** 13 pass, 3 fail, 18 NOT
  RUN, 16 KNOWN RED: w-proc-5-host, w-proc-5-host-written and w-path-6-long-path passed (on a PC
  with LongPathsEnabled 1); w-fs-7-devices FAILED on the runner's own account check alone, every
  check of its scenario file passing: tools/lib/scenarios.py's `local_path` maps only
  `/<drive>/...`, and MSYS Perl printed its report under its `/tmp` mount (`/tmp/scen-...`), read
  as `C:\tmp\...` outside the round's folder (a test-tool bug); pf-since-real-dates
  failed for a second reason besides its mark (two callers took one default report name);
  lock-held-no-record failed as P-W7 says, a FAIL for good. The current kit carries both fixes (local_path maps the MSYS `/tmp` mount; pf-since-real-dates' watch_ok starts after watch has ended) and the lock-held-no-record mark: see the next bullet. Each depends on something unmeasured: whether MSYS
  Perl's uname node name equals what hostname.exe prints (W-PROC-5); MSYS Perl saving under a path
  over 300 characters (W-PATH-6); MSYS getpwuid giving the account name that GetUserNameW gives,
  that name and the PC's other names being no export word and part of none (else NOT RUN: needs
  account-word, which names the word), and the export withholding only its own rows file (W-FS-7).
  A FAIL in one of them is a W item finding to triage, not a runner fault, except that
  w-proc-5-host's $HOSTNAME is a runner error when hostname.exe does not print one ASCII word.
- **Expected scenarios-perl:** 56 scenarios
  (the merge added keep-warm-state-writers, report-name-clash and restart-claim-race; 0.1.26
  auto-interrupt-race and auto-reserve-race): 26 PASS,
  0 FAIL, 18 NOT RUN (17 by rule; checkpoint-queue-term at run time), 12 KNOWN RED (see the
  scenarios-perl row; w-fs-7-devices moves from PASS to NOT RUN where the account name fails its
  account-word need) [I: not run on Windows]. a later run had 13/3/18/16 (05-scenarios-perl-git-bash.log:130). The 26 that run unmarked: the 14 of a later run's tree
  that ran unmarked; pf-begin-pin-lock-held, pf-cw1-no-sid, pf-cw1-skills-no-sid,
  pf-locale-quiet, pf-save-copy-folder and pf-since-real-dates, whose marks the merge lifted
  because 0.1.11's Perl has those port fixes; report-name-concurrent, which no longer needs a
  native helper because 0.1.11's Perl takes the report name by an exclusive create (RF-10); and
  the five new scenarios. A FAIL in one of those twelve is a finding to triage, not a case for a
  mark. pf-since-real-dates failed in a later run (:68) only on top of its old mark (watch_ok:
  `REFUSED: output folder not writable`, two callers on one default report name); its case
  now starts watch_ok after watch, and RF-10 makes the name pick exclusive. lock-held-no-record
  moves from FAIL (:12-16) to KNOWN RED by its windows mark (P-W7, a FAIL for good).
  w-fs-7-devices: the account check now maps the zip path the MSYS Perl printed
  (`/tmp/...`) through Git's mount table, so it is expected to PASS [I: not run on Windows]. If it
  still fails with "names its zip at a path outside the round's folder", the line now gives the
  path printed, the path read and either "mount.exe: <why>" or the table's size, which tells a
  table that did not answer from one that mapped elsewhere (another MSYS process may have set
  another /tmp: check the step head's `/tmp:` line).

**The shim suite's `crash-hook-watchdog` (shim-suite)** [I on the PC]: since `20ad7c1b` `tests/launcher/shim-suite.sh`'s `wait_gone` times the wait by the real clock
(`$EPOCHREALTIME` under Git Bash's sh, else perl's Time::HiRes), so MSYS's slow rounds no longer
read the watchdog's 1.7-2.0 s as 1.1-1.2 s (an earlier run: 'rc 0 after 11/10 s' and '12/10 s'). Its
process-group checks read Cygwin's `ps -a` columns there; where no ps lists groups the suite
prints `# skip <id> (group check)` (and skips crash-hook-kill-launcher, whose only check that is)
instead of passing on a count of 0. manifest-not-executable writes its stub without `#!`, so it
now runs on the PC as on macOS. crash-hook-watchdog is a timing test: since it reads the real
clock, its 14-26 tenths window reads 17-24 tenths on macOS under heavy load (0.2 s
from the bound). A failure is rerun alone once, like the other timing tests; if it flakes, widen
the upper bound, since the check is about the 1.7 s TERM and a prompt exit after it. Not run on
Windows yet.

**Steps and cases the helper runner skips on the PC (perl-suite)** [I on the PC; `a06d3929`]: tests/helper/run.pl checks a case's or a step's `needs` on the machine.
unix-pid1 and ps-lstart are probed only under a Windows Perl (on macOS and Linux they count as met,
so a broken ps fails there). Under Git Bash these print as skips, not failures: `ok N - <id> # SKIP
needs unix-pid1` for AT-M5-04, both AT-ST-05 cases, AT-ST-06, HT-B-01, HT-HC-01, HT-IN-01,
HT-JV-02, HT-JV-04, HT-JV-05 and HT-PI-01 (MSYS has no pid 1, and Cygwin's ps has no `-o`; on macOS
a suite run against a helper made to see no pid 1 fails exactly these 11); `#   not run here: step
1 (reused) (needs ps-lstart)` and step 5 (guard pid reused) of HT-WA-03; and the exact-modes steps (named posix-modes before the
0.1.17 merge) M1-fallback-unwritable (a) and (b) and HT-LT-04's steps 5-7 (noacl does not enforce a folder's
read-only mode; M1's control and cleanup steps still run). The total shows on a `# steps not run
here (their needs): N` line. Expected modes compare only the owner write bit there, and the run
ends with `# modes compared by the owner write bit only (chmod does not set modes here): N checks`.
These skips also hide limits of Perl on Windows, classed as such and owed by the native helper
(start time and liveness through OpenProcess plus GetProcessTimes): wait.pm reads a start time
only through `ps -o lstart=`, so HT-WA-03's 'reused' and 'guard pid reused' would fail (replay-perl prints both as `N/A HT-WA-03#<n>/1/1: its case needs ps-lstart ...` and `#<n>/5/1`: helper-replay asks the
MSYS runtime's `ps -o lstart=` once per run and, when it reads nothing, leaves out the steps whose
`needs` hold ps-lstart, as run.pl does; an earlier run had them as FAIL `exit 0 vs 10` and `exit 12 vs
10`), and identity.pm's start_time likewise, so HT-IN-01 'live=yes' and HT-JV-02 row 1 would fail even with
a pid-1 stand-in (an earlier triage). A whole-case skip also drops that case's steps that do not
depend on pid 1; replay-perl's pid-1 stand-in still replays those calls. On macOS,
`tests/helper/run.pl --assume-missing unix-pid1,ps-lstart,exact-modes tests/helper/cases`
shows the same skips from the runner's side (the helper still sees macOS); add
`symlinks,long-paths,unix-os,posix-names` for the release's other Windows needs. Since the 0.1.17 merge
run.pl refuses a token it does not know (`run.pl: --assume-missing: <token> is no need token`),
where it once counted it as met. The helper's PATH holds Git's
git (FX-02), and native git.exe prints a C:/ toplevel that Perl's drive-path limit reads as
relative (D-14: accepted, no Perl change) [I on the PC]. Until the 0.1.17 merge the 14 repo-mode
cases it broke (AT-RM-04, AT-RM-05, AT-RM-15-16, CR-F5-repo-roots-case, AT-PK-04, AT-QA-07-08,
AT-RM-01-02-08-10, AT-RM-03, AT-RM-06-11-12, AT-RM-07, AT-RM-13, AT-RM-14, HT-LO-01, HT-ME-01)
carried a `known_red.windows` mark; the merge dropped all 14, since 0.1.12's util::root_form reads
the C:/ toplevel (tests/windows/BASELINE.md "After the 0.1.17 merge"), so the next Windows run shows
each as a pass or a plain failure. AT-TS-03 (H-9: MSYS Perl writes +0000 under an IANA zone) keeps
its mark. The rest of this paragraph is the state before the merge. Under the Windows
Perl, when every helper call runs Perl, each such case prints `not ok N - <id> # TODO known red on
windows: <why>` with all its failure lines. When nothing else fails, an older kit's summary reads `# passed
P, failed 0, skipped S, known red 15`, followed by `# known red on windows (each failed as its mark
says): ...`, and the run exits 0 (a later run read `failed 2`, #89 AT-RN-01..05 and AT-P5-05, and
exited 1: 17-perl-suite-git-bash.log:471-476); the current kit reads `# passed P, failed 0, skipped S, not run 2, known red 43` (the forecast under "perl-suite" below). 29 more cases carry a mark, one for
each 0.1.11 case that failed in a later run's Git Bash run (the add-on x4, 17-x4-suite-git-bash.log) for a cause its triage classed product-windows or test-portability:
P2, git's C:/ toplevel adds a ` --cwd` to gsd's re-entry and driver lines (AT-E-09, AT-GR-01,
AT-GR-09, AT-GR-03); P4, `Out of memory!` from Cygwin::win_to_posix_path on a non-ASCII drive
path (AT-GR-03 gsd path guard); P1 (LG-08, and AT-RN-10, whose nested run of 48 cases holds
known-red children); T1, MSYS symlink() copies or cannot link a missing target (AT-DH-21,
AT-DH-25, AT-RN-06, AT-STATE-ROOT-03, -04 and -05, AT-SW-01, AT-VD-06, CACHE-08, RF-10,
V013-VS-06, HT-PR-01); T2, chmod not enforced on noacl (AT-ON-01, AT-STATE-ROOT-08, AT-SW-03,
AT-AP-02-03-12); T3, a `#!` file reads as executable (AT-QK-01); T4, git.exe cannot `git init`
past MAX_PATH (the three AT-CF long-path cases, and AT-GR-01's session 114); T5, restart is
unsupported-os on Windows (RS-14-41-42, RS-20). Each mark's `why` says what lifts it: the
release's 0.1.12 fix, or the case change its 0.1.12 test fix makes; the D-14 marks now say the
same (P1, P3). The nested-run marks (AT-RN-10, AT-CF-02-03-06 under a short TMPDIR) hold only
while every child failure was known red. AT-RN-10's mark lifts only with a case change too: its
child summary regex wants `skipped 0`, while 6 children need unix-pid1 and skip on MSYS (a 0.1.12 run: `# passed 42, failed 0, skipped 6`), so once 0.1.12 lifts the children's marks
the case fails plainly until its child summary accepts the host's skips. Since the 0.1.17 merge
it does: the child summary counts the 48 as passed or skipped by a need (`# passed 42, failed 0,
skipped 6` matches; a failure, a known-red child or any other skip does not), and the case's own
mark is gone. Eight of a later run's 51 failures need no mark here,
because the port's cases already pass or skip there (a later run's PC run of the same cases):
AT-Q-01..07, AT-QA-02/03 and AT-QA-02-04-skills (fixtures without `#!`), M1-fallback-unwritable
and HT-LT-04 (`posix-modes` steps, now `exact-modes`), PRIV-02 and RRP-07 (`symlinks`), AT-ST-10
(since the merge its odd-name half is AT-ST-10b, whose renames are made in the index only, as the
port's AT-ST-10 made them, so it runs on Windows with no posix-names need). Each pattern names one failure line and its symptom (`handoff mode: private
(not-accepted)`, `Not exported: ... adding C:/...`, `REFUSED: not-repo-mode not-accepted`, git's
`C:/` spelling, `+0000`). A marked case that fails in any other way too, or passes, is a plain
failure, and its work dirs are kept: read its lines. AT-RM-04's two planted-.git steps (`a folder
whose .git file points at an accepted clone's git dir is not accepted` and `nor one that points at
a real worktree's admin folder`, named `CR-F7: ...` before the 0.1.11 merge) and AT-RM-07's git
step are outside the marks: they check the port's case fixes (a relative gitdir, the PATH git) and
must pass. Both planted-.git steps passed on the PC in a later run (17-perl-suite-git-bash.log:93-108 holds no line for either); in a later run the release's own case,
which writes an absolute MSYS `gitdir: /tmp/...` line, failed them with `handoff mode: private
(not-declared)` (git.exe cannot resolve that gitdir), a case form the port does not carry. A run with --helper native, cmd= or a --native-subs list applies no
mark and says so in a `# known_red marks on windows not applied:` line. `symlinks` skips PRIV-02
(`# SKIP needs symlinks`), RRP-07's step 2 and AT-RM-04's symlink step where run.pl's own
symlink() makes no real link. In an earlier run, MSYS Perl's symlink() returned true and made none; why
Python made real links on the same PC is open. A mark's patterns are
tested on the uncut failure line: a line that quotes output still prints it cut (stdout at 1500
characters in `stdout lacks`, 400 in `stdout differs`), but a symptom past the cut still matches,
and the TODO line then carries `#     (the mark matched this line past its printed cut)` under it.
an earlier run's margins, for reading a printed line: AT-RM-15-16's `handoff mode: private
(not-accepted)` ended at character 1439 of the 1500 printed (61 to spare), AT-RM-04's, AT-RM-05's
and CR-F5's at 1260-1261 (about 240). An older kit (built from 81e41b21) still matches the cut text, so at a later run on it a longer temp path or one more status line can still turn AT-RM-15-16 into a
plain failure for a reason other than D-14 [I, not run on Windows]. Under 0.1.11 status prints
more lines before the mode line: in a later run AT-RM-15-16's printed `store inside the repository`
lines end at the cut, before `handoff mode`, so its mark matches only past the cut and
its TODO lines carry that note [I, not run on Windows].

**The launcher cases that signal at a fixed time (cases-sh)** [I on the PC]: `hook-entry-killed`
and `hook-signal-to-entry` send their signal 500 or 600 ms after the step starts; where the stub
has not written its pid by then (a slow process start: MSYS on the PC, a loaded Mac) they fail
with "the stub wrote no pid". Seen on this Mac at a load average of 120-330, in the dry runs;
rerun alone under that load, `hook-entry-killed` passed 1 of 2 runs and `hook-signal-to-entry` 3
of 3; earlier on this Mac, at a load average of about 48, each passed 3 of 3 alone.
- **Expected in an older kit, cases-sh:** argv-non-ascii's steps 1, 2, 3 and 9 start
  the sh shim through the argv file (non-ASCII, empty and blank-holding words). Step 1 failed in
  an earlier run and stopped the case, so steps 2, 3 and 9 have never run on Windows. Step 9
  runs Git's real perl.exe in a folder where `*`, `x?` and `[ab]` match files (PERL-2: MSYS
  perl.exe may expand wildcards itself). Their results are [I]; a failure in step 9 is a finding
  about MSYS Perl's own globbing, not about the argv file. record-test-build-hook now passes
  `$WORK_MSYS` as STORE_RECORD_DIR (`f661eae5`) [I on the PC].
- **cases-sh:** one more case, `root-link-arrow` (ENT-2: the sh
  shim reached through a symlink that lies in a folder whose name holds ` -> `; its step is tagged
  `sh`). Without Developer Mode it is NOT RUN, like root-physical's steps 1 and 2 (WinError 1314:
  no symlinks). With symlinks it must pass with `stub ident root=<plugin> fallback=`. cases-entry
  reports it NOT RUN by its tag. [I on the PC] **A Windows run (Developer Mode on):** NOT RUN
  with the wrong reason, `cannot make a symlink here`, while root-physical's link steps passed:
  tools/lib/launcher_cases.py names the folder `d -> ` plus an `os.path.join` that holds `C:` on
  Windows (WinError 123, a name Windows refuses), and its `except OSError` labels every such
  error a missing symlink (a test-tool bug; Win32 also trims a part's trailing blank
  [I]; 06-cases-sh-git-bash.log:37, :51). **The fix:** the Windows link is relative, `L -> d -> decoy/scripts/<entry>`, in a
  folder `d -> decoy` whose `>` is MSYS's private-use spelling (U+F03E; Git Bash shows it as `>`),
  so NTFS takes the name. Only an `os.symlink` failure is NOT RUN (`cannot make a symlink here`:
  no Developer Mode), and the step runs only when Git Bash's `ls -ld` shows
  `<L> -> d -> decoy/scripts/<entry>`, else NOT RUN `Git Bash does not show the planted link as ...` (a finding
  about MSYS's name mapping, not the shim). A folder the file system still refuses is FAIL
  `<step>: the runner: cannot make root-link-arrow's folders: ...`, a runner finding, and the run
  goes on. a later run's PASS root-physical (:38) shows the PC makes symlinks, so it is expected to
  PASS with `stub ident root=<plugin> fallback=` [I: whether Git Bash's ls -ld shows U+F03E as `>`
  is not yet seen]. cases-entry reports it NOT RUN by its tag.
- **Expected cases-sh:** 47 cases: 31 PASS, 0 FAIL, 16 NOT RUN (10 windows, 5 unix,
  targets-seam-needs-test-mode) [I]. The two cases the 0.1.17 merge added, cmd-cache-bar (the
  status-line meter's `cache --bar` on every route) and seams-need-test-stage (the test-stage
  marker; its steps are tagged sh), carry no case tag, so they run under Git Bash's sh and are
  expected to PASS, as on the Mac (this tree: `CASES: PASS (37 pass, 0 fail, 10 not
  run, ...; 47 cases (10 windows, 5 sh) ...)`, both new cases PASS); before the merge the forecast
  was 45 cases, 29/0/16. a later run had 27/1/17 (06-cases-sh-git-bash.log:53).
  record-test-build-hook failed there on the home rule's reading of `/c/...` (:36); the current kit carries the fix (`c5a2b23e`: isolate.child_path and its Isolate.pm twin read Git Bash's
  `/x/...` and `/tmp` forms as the folders they name), so it is expected to PASS. A FAIL there that
  is no home-rule refusal is the launcher layer under it (`$WORK_MSYS`), which has never run
  past that rule on Windows.
  **shim-suite:** 130 pass, 0 fail, 3 skipped [I] (a later run: 131/0/2): forks-link-usage prints
  `# skip forks-link-usage: ln -s made no symbolic link here (a copy, as Git Bash's ln does without
  winsymlinks), so the shim's link read would not run`. a later run passed it on 0 external commands
  for both launchers (03-shim-suite-git-bash.log:128), where the Mac counts 3 and 4 (the Mac
  baseline 03-shim-suite log:127); it runs only where ln -s makes a link
  (MSYS=winsymlinks:nativestrict with Developer Mode).
- **cases-sh and cases-entry:** each launcher-case step on Windows gets
  USERPROFILE set to its own HOME unless the case sets or unsets it (missing-home-userprofile sets
  its own), and each step is held to the home rule before the entry starts (the launcher's
  STORE_RECORD_NOTE must lie in the step's work folder, which is pinned for that step). A step
  refused by it FAILs with `refused by the home rule`: a runner or case finding, not a launcher
  one. [I on the PC]

**perl-suite**: the 14 C:/-toplevel cases and AT-TS-03 report as known red (their
`known_red.windows` marks), PRIV-02 and RRP-07 skip on `needs symlinks`, and AT-P5-05 skills
(RF-1, a release-side Perl defect: skills::util::abs_path under MSYS Perl's fast_abs_path; fixed
in the release's 0.1.4 and passed on the PC with that fix: the x-cwd-abs-path step's log, and 03-x3-rf1-cases-git-bash.log:52) reports
known red through its `known_red.windows` mark until that fix reaches this tree; it
then passes, FAILs with `drop the mark`, and the mark goes. a later run: 225 cases, 193
pass, 2 fail (#89 AT-RN-01..05 and AT-P5-05 skills), 15 skipped, 15 known red (17-perl-suite-git-bash.log:468-473). A forecast for the next kit at 225 cases,
194 pass, 0 fail, 15 skipped, 16 known red [I]: #89 is expected to pass with the plant fix (link plants only where a link can be made, USERPROFILE in the synthetic envs). The 0.1.11 merge replaces that forecast: AT-P5-05's mark is gone (0.1.11 carries RF-1; it passed in a later run, 17-x4-suite-git-bash.log:827-829), and the suite holds the release's cases.
A later forecast at 0 fail and 43 known red (the 14 D-14 cases and the 29 marked for a later run's
causes, above). The 0.1.17 merge replaces that forecast too: the release's fixes (0.1.12's
util::root_form for the D-14 cases) and its case and step `needs` replaced those 43 marks, and AT-TS-03 is the one case left with a `known_red.windows` mark
(tests/windows/BASELINE.md "After the 0.1.17 merge"). So the next kit's perl-suite summary should
read `# passed N, failed 0, skipped S, not run R` with no known-red part (run.pl adds `, known red N`
only when N is above 0), with AT-TS-03 and V012-log-tz-restamp `not run: needs tzdata` where the PC
has no tz database (`not run 2`, as in a later run: 17-x4-suite-git-bash.log:541 and :715). Where the PC
has one, AT-TS-03 runs and is expected to fail as its mark says: the summary then ends `, known red 1`
and a `# known red on windows (each failed as its mark says): ...` line names AT-TS-03 by its case id. Every other case passes or is
skipped on a case need the PC lacks (run.pl's missing_needs: under MSYS Perl always `darwin` and
`unix-os`, `docker-image`/`docker-image-any` with no Docker there, and wherever its probe fails
`unix-pid1`, `symlinks`, `exact-modes` and `long-paths`; "Steps and cases the helper runner skips
on the PC" above), and the steps whose own needs the PC lacks (`posix-names`, `posix-paths`,
`darwin`, `unix-os` and `os-sandbox` always, `docker-image-any:<image>` with no Docker there,
`tmp-off-throwaway` while the run's temp folder lies under `/tmp`, as Git for Windows mounts the
kit's temp root, `ps-lstart` and the probed ones above where their probe fails) print a
`#   not run here: step N (<name>) (needs ...)` line under their case line and are counted on the
`# steps not run here (their needs)` line, not failed. Since the runner fix for Git Bash's copied links these are: AT-RN-01..05's
step 7 (AT-RN-07, `os-sandbox`) and step 8 (AT-RN-08, `symlinks`), which printed `#   AT-RN-07: no
OS write sandbox on this host: its plants were not run` and `#   AT-RN-08: no real symlinks here: its
plants were not run` before (the Git Bash suite log of a PC run); V014-VS-12-machine-id's
step 2 (`docker-image-any:debian:bookworm-slim`), which printed `#   not run: none of
debian:bookworm-slim is here`; U-06-regex-bound-floor's step 2 (`docker-image-any:perl:5.28-slim`;
on the PC U-06 skips as a whole case, so no step line there); and AT-RN-06-home-guard's steps 14
and 16 (`tmp-off-throwaway`), which printed a `#   note: runner_child of _hg04 not run` line. A
Docker step with no image and no such need, or AT-RN-07 or AT-RN-08 run by a step without its
need, now fails instead of printing a note. A FAIL there is a plain
failure, never known red [I: nothing of the 0.1.17 or 0.1.18 merge has run on the PC]. The
`msys-perl` need is the reverse: its steps run only where the helper calls run MSYS Perl (no
`--helper` other than perl, no `--native-subs`), so the PC runs the 13 ASCII-meter twins at the end
of CACHE-14 to CACHE-18 (cache --bar without WT_SESSION draws `#`/`-`, `kw` and `...` there,
cache.pl), which macOS and Linux list as not run. The block-glyph steps of those cases pin
WT_SESSION, so the PC prints the block meter there as macOS does; the --ascii and locale steps of
CACHE-15 and CACHE-18 pin it too, so their ASCII meter comes from --ascii or the locale alone, as on
macOS. HT-TG-01 step 3 needs `posix-paths` (it expects C:\x refused as no absolute path; MSYS Perl
reads it as an absolute path, with the test switches honoured or not); its step 4 checks the ignored switches
on every host, and HT-TG-02's last step, the same setup on a test stage, shows that setup able to
fail. HOOK-LAZY-02 and GB-02 to GB-05 run
here and again alone in the extra run (`x-hook-gb`, "What the extra run runs"). Run.pl prints `run.pl: no OS
write sandbox on this host (msys): the text rule (tests/helper/Isolate.pm) is the only isolation
layer` once on stderr, from the top-level run only (its child runs are told by `--no-sandbox-note`
and keep no environment name for it; the watch driver says the same line, as `run-watch.pl:`):
expected, not a failure. There the text rule is the only layer; on the Mac every child, the helper runs included (since
`ed774a56`), starts in the OS write sandbox. A case's notes (`#   ` lines) print under its own
case line, after its error lines and before its `#   not run here:` lines, which are its last
lines: AT-RN-runner-hygiene's line `ok N - AT-RN-01..05` is followed by its child_guard step's
`#   child_guard: the helper runs outside the OS sandbox here (none): its helper sandbox plants were
not run`, `#   child_guard: no OS write sandbox here, or --helper cmd=: the record root plants were
not run` and `#   child_guard: no OS write sandbox on this host: its sandbox plants were not run`
(and, with no real symlinks, the `no real symlinks here` notes of AT-RN-10 and child_guard, the
parallel step's `the parallel step's trace file is a copy of its stand-in` among them, and on
Windows AT-RN-10's `Windows refused the --repo-tmp folder's move itself (step 1: exit 3): the pin
was not reached`, its mid-run swap's, whose pin the swap between steps reaches, followed by
`#   AT-RN-10: mv's own words on that move (a folder holding an open file): mv: cannot move 'rt'
to 'rt-old': <error>`: the note is printed only when mv's error ends in `Permission denied` or
`Device or resource busy`, the errors Windows' refusal of a folder that holds an open file gives
mv under Git Bash; any other error, or none, fails AT-RN-01..05 with `a --repo-tmp swapped
mid-run: Windows refused the folder's move (step 1: exit 3) with no open-file error (...): mv
said: <error>` or `...: mv said nothing`, a finding), then by
`#   not run here: step 7 (AT-RN-07) (needs os-sandbox)` and, with no real symlinks, `#   not run
here: step 8 (AT-RN-08) (needs symlinks)`; none of these is a failure (the `#   AT-RN-07:` and
`#   AT-RN-08:` notes of earlier kits are gone: those steps are now counted as not run). In a `-v` run a case's step trace prints above its case line, as
`#   [label] ...` lines, each with its `#   | ...` lines. Any other line above a case line, after
the previous case's `not run here` lines, is a finding. A run.pl started by hand (in a Git Bash
console, or on the Mac or Linux) and ended by INT, TERM or HUP in a case (Ctrl-C, a kill from
outside) prints that case's notes under `# stopped in case N - <id>; its notes so far:`. Under the
kit no such line is to be counted on, whatever stopped the step: the kit starts each step in a
process group of its own, so Ctrl-C never reaches perl, and on its time limit or on a stop (Ctrl-C,
Ctrl-Break, a kill of the kit) it ends the step's tree with `taskkill /T /F`, which no Perl code
outlives. The notes of the case in flight are then lost; the step's log ends with the previous
case's lines, and the case in flight is the one after them. run.pl now kills each sandboxed child's
session before it removes its work dirs, and removes them with File::Path's remove_tree. That path
has not run under MSYS Perl [I]: a `run.pl: not all of ... was removed` or `run.pl: work dirs not removed` line on stderr, or a `store-h-*` folder left in
the kit's temp root after a passing run, is a finding.

**Anything that also failed in the A-3 Mac baseline** of the same commit and records.

## Why the kit's snapshot is a git work tree, keeps file times and wants a short path

The records were made in this repo's work tree, and facts of that place are in them. A replay
from the repo itself passes (`tools/helper-replay --records <the d3-r1 records> --helper
"cmd=/bin/bash $PLUGIN/scripts/<name>-store" --jobs 4` on this Mac, at a load average of
about 120: 1,068 pass, 0 fail, 1 timing, 46 skipped). An early dry run's kit, a plain copy
under a temp folder, failed 374 of the same records. What the kit does about each cause:
- **A git work tree, and only the snapshot is one.** Many cases put their temp folder under the
  repo's git-ignored `tmp/` (run.pl `tmp_base: repo`), and the helper then runs git there (the
  cases' traces record it). The other cases and the replay's system-temp records want the
  opposite: a temp root in no repo, as under the Mac's per-user temp folder. So the snapshot `r` is the
  work tree and the steps' temp root `w\t` sits beside it in the kit folder: kit-verify checks
  that no `.git` lies in it or above it (an earlier run's `<kit>\w\t`, inside the kit's own
  work tree, cost 128 replay records, 3 scenarios, a launcher case and part of the Perl suite).
  Under D-15 the Perl suite's own tmp_base "repo" cases (BH-6's child runs too) take `--repo-tmp
  w\rt` and so run in no work tree (see `perl-suite` in "What run.cmd runs"), and the replay's
  copy of the recording's fixture tree (`$FIX`, for the whole of every replay step, since the
  kit's fixtures always differ from the records' `recording.json` in their times) goes to `w\rt`
  through `--fixtures-tmp`: a record reads `$FIX`'s files by path, and none needs that path in a
  work tree (the Mac dry run's replay-perl passes with it there; see "Times"). Only
  the replay's `tmp_in_repo` records still work in `r\tmp`, and must: replayed with their temp
  folders outside any work tree (a trial build of helper-replay that moved them too,
  the 27 records of AT-ST-13, AT-QA-07-08-skills, HT-JV-01 and HT-VE-01 from this Mac's own
  checkout), 23 of 27 failed, each on a test trace line `git` that the recording has and the
  replay lacks (`post "$TMP/trace-N.log": content: line L col 1: b'git' vs b''`): the helper's
  git calls there take another path outside a repo (`plugin/helper/lib/roots.pm` asks git
  whether the folder is ignored). What they need is some git work tree whose `tmp/` git ignores,
  not the snapshot as such: a review replayed the same 27 from an export of the branch at one path, 4 passing in no work tree and 23 after `git init` and a commit there with `tmp/`
  ignored; none of the 4 left failed first on a `git` trace line (three on `LINT
  ephemeral-path`, the probe's path lying under the macOS temp folder, and `#106/2/1` failed the same
  way in both). The kit keeps them in the snapshot, where the records were made, and removes
  each folder after its record. A work tree the kit owns outside `r` (a `w\gt` with `tmp/`
  ignored, made by the build or by runkit.py without git for the no-git-bash variant) would
  leave `r\tmp` untouched; it is a long-term option, untried on the full 378 records and on the
  PC.
  The builder runs `git init` in the snapshot on this repo's branch name and commits the snapshot
  once (no history, no remote, no background gc; `tmp/` is ignored there as here, and the kit's
  own files are ignored in that clone only, so its status is clean). Once the snapshot is in,
  the kit's `.git/config` sets `core.filemode` and `core.autocrlf` to false, so NTFS does not
  show the 32 executable files as changed and the system config's `autocrlf` does not apply to
  the kit's own repo. The cases' own repos (under each case's `$TMP`) get the PC's Git config as
  it is: replay-perl runs with the PC's Git for Windows system config, as a user's helper would
  (realism), not with `GIT_CONFIG_NOSYSTEM=1` (parity); `facts` records that config per
  variant, so the baseline can class a difference it causes as a git-config one.
- **File times.** A record holds the times of fixture files it read: the queue stub's
  modification time is part of `queue-state.json`'s key. Each kit file that is byte for byte the
  same in the builder's work tree keeps that file's time, and the zip carries it to the second in
  an extended-timestamp field that `tar -xf` restores.
- **The Claude Code type declarations.** The cases that need types read this repo's git-ignored
  `.types/claude-code.d.ts` at call time; the builder copies it in when it exists.
- **The snapshot's path length.** The replay pads a record's temp folder to its recorded length,
  which it can do only from a shorter root. For the records whose temp folder lay in the repo
  (377 of today's 1,115), the root is the snapshot itself, so its path must be no longer than
  the recording repo's (`records_repo_length` in KIT.json: 54 bytes for today's records).
  `C:\winkit\r` (11) is; a kit unpacked deeper than that may not be, and `facts` says so
  (`snapshot_path_length`). The dry run unpacks its kit at a path no longer than that too
  (`$HOME/wkd-XXXXXXXX/winkit/r`, 35 bytes here), so those records pad as on the PC. Before the
  snapshot moved into `r` (kit format 1) the snapshot was the kit folder itself
  (`$HOME/wkd-XXXXXXXX/u/winkit`, also 35 bytes here): the dry runs below give those paths. Only a path shorter than the recording repo's
  also shows the records that print a repo path's length or bytes as the PC does: the 35-byte
  dry run did, the 54-byte one (the recording repo's own length) did not (see "Times"). Only
  when no such folder exists does it count their failures apart, and its PASS line then says how
  many it EXCUSED.
  The 90-byte dry run, under this repo's `tmp/`, excused 71 failures among those 377 records
  and failed AT-CF-02/03/06 in the Perl suite (it caps a JSON of paths at 3 KB); the 35-byte one
  replayed all 377 without a failure and passed AT-CF-02/03/06. Neither passed as a whole
  (see "Times").
- **Not an ephemeral path.** The handoff lint flags paths under macOS's temp roots, so a kit
  there turns the records' repo paths into lint findings; the dry run's folder is never under
  them (a given `--out` there is refused), as `C:\winkit` is not flagged either. The steps' temp root is the kit's own `w/t`, on the Mac as on the PC (no `--tmp`; the FX-01 layout decision): the records were made under the Mac's system temp folder, and the
  records that fail under a temp root outside it fail on both machines (an earlier run's run A failed
  the same 9 the Mac's full run under `w/t` fails, with the same first FAIL line). The dry run
  wants exactly those, replay-perl's `mac_fails` ("Records of the Mac recording"). It was first
  said here that the PC's `C:\winkit\w\t` reaches the helper as `/tmp/...` and so counts as a
  temp path, which is why the steps once ran under a system-temp `--tmp`; an earlier run's logs
  contradict that for these records [I: likely the replay writes pre-state files and the stdin in
  the `C:/...` form, which the helper's temp-prefix rules, transcript.pm:158 and sweep.pm:16-27,
  do not take for a temp path].

## Times

The PC times every kit text gives come from one file, `tests/windows/kit/times.tsv` (seconds from the latest Windows run's `run.json` and `steps.tsv`; an earlier run's figures are in its column of the table below), rendered by `tools/windows-kit --times`:

PC times measured on a Windows PC: main run 101.1 min, of it replay-perl 83.9 min and perl-suite 14.1 min (so run.cmd -Quick about 87.0 min); extra run 1.9 min (the seven extra steps); probes run 5.3 min.

`tools/windows-kit --check` (rule TIMES) fails when this section, the O-8 row's Time cell or
the kit's README.txt does not hold that line, so a new measurement changes `times.tsv` and
every text follows; the kit's OWNER-STEPS.md and WINDOWS-AGENT-HANDOFF.md are checked with
`tools/windows-kit --times <file>...` (A-4), which also fails on any other time figure in minutes
or hours there that has no [E] or [D] right after it. The O-8 and O-9 rows' Time cells start with
the main and the probes run in whole minutes, and the latest-run column of the table below starts
its replay-perl, perl-suite and whole-run cells with their seconds and minutes, all from
`times.tsv`; no other place in this runbook or the kit's texts gives one of those figures again.
The latest run ran seven of today's ten extra steps (`x-steps.json`; three came after it:
`x-hook-gb`, five run.pl cases, 18 s on the Mac under load; `x-xgen`, about 20 s on the Mac and
not yet timed on the PC, where it stopped at its start before its tools were ported; `x-msys-owner`, one Perl line), so the line's extra run is
nearly the current set; an earlier run's 6.9 min was its own, longer set. The latest run's main run is about 38% longer than an earlier run's on the same PC, replay-perl and the Perl suite both longer (the table's earlier-run and latest-run columns). The replay's rise is very likely the test tool's own work
after each call on large post-state files (an earlier triage [I]), not the PC; the
Perl suite logs no per-case times, so its rise is not explained.

The Mac columns are dry runs of `tools/windows-kit --dry-run`. The dry runs with a 90-byte
and a 35-byte kit path did not pass as a whole: the 90-byte one ended DRY-RUN: FAIL on the
Perl suite's AT-CF-02/03/06 (its kit path was longer than the recording repo's, see
above), and the 35-byte one ended DRY-RUN: FAIL (2 problems) with the Perl suite failing
R-1-json-codec, red until the jsoncodec merge. Their step times still hold.

The dry run with a 54-byte kit path (the recording repo's own length) passed whole: `DRY-RUN: PASS
(kit built, unpacked with tar, run, logs read back, nothing private in them)`, 0 replay failures,
its replay-perl log's line exactly `REPLAY: PASS (1115 records: 1068 pass, 0 fail, 1
timing-dependent (TIMING lines), 46 skipped; helper cmd=/bin/bash $PLUGIN/scripts/<name>-store)`
(`<name>` as above): the timing-dependent record is `AT-E-02#13/2/1`, replayed in 8,712 ms
against its 8,000 ms budget (recorded 6,111 ms; a known `ms_max` case, and one the slower PC is
likely to show too), no Perl-suite case beyond KNOWN_RED, "kit-verify after the steps: PASS". Its
kit path was the recording repo's own length, so it did not exercise a kit path shorter than the
recording repo's (the PC's `C:\winkit` is 9 bytes); the 35-byte dry run did, and replayed all 377
in-repo records without a failure. A kit built at a later commit needs its own A-3.

Under a heavy load (a load average of 135-330 from other sessions) single timing cases failed in
dry runs and passed when rerun alone: cases-sh's `hook-signal-to-entry` 3 of 3, scenarios-perl's
`lock-holder-killed` 3 of 3, shim-suite's `crash-hook-watchdog` 1 of 3 and `hook-entry-killed` 1
of 2. A step that fails on a timing limit under the Mac's load is rerun alone before it counts as
red (A-3).

Dry runs with the steps under the kit's own `w/t` passed whole with the d5 pair and with the d6
pair (the 9 expected replay failures of `mac_fails`, `DRY-RUN: PASS` with no PARTIAL and no
EXCUSED): replay-perl took about 9 to 10 min (549.7 s with the d6 pair), the Perl suite about 4.5
min. A dry run fails `AT-ST-13 (BD-4 agent output always withheld, sweep)#105/2/1` when the
replay runner's pid is 5000 or less and clashes with the numbers 1 to 5000 that its pre-state
`$TMP/tmpdir/claude-tasks/tasks/x.output` holds (rerun alone it passes; only the part of that
text the call copies into its output counts, so 41 runner pids of 2 to 5000 clash, and a fresh
process with another pid replays it; on the PC replay-perl marks it N/A for its symbolic link
unless links can be made).

**A later Windows run (at `3ab9c006`, the d6 records, `C:\winkit`)** ran four zips: the main run (every step, probes opt-in: 12 PASS, 4 of them PASS (0 run), 4 FAIL, 4 NOT RUN; replay-perl `REPLAY: FAIL (1119 records: 682 pass, 316 fail, 82 N/A, 39 skipped)`, 3 TIMEOUT lines that passed or failed alone in 217-250 ms; perl-suite 193 pass, 2 fail, 15 skipped, 15 known red; scenarios-perl 13 pass, 3 fail, 18 NOT RUN, 16 KNOWN RED; cases-sh 27 pass, 1 fail, 17 NOT RUN; native-test 22/0/1 and 23/0/0 with stamp_spec and w_proc_1 for the first time; native-console 24/24 each), the extra run (8 PASS, 1 FAIL: x-d12-keep, the same 10 lines as an earlier run; it ran Git Bash from the PC session's own `C:\winkit-agent\xg` link to the same Git for Windows, as go.cmd's part 2 then did, now `run.cmd -Extra`), the probes run (both variants PASS, 4 sessions; Claude Code 2.1.322) and the release add-on x3 run (8 PASS, 7 FAIL, an older runner). No main-run FAIL is a defect of the native helper; the triage's classes are R1 drive paths and an earlier run's other Perl-on-Windows classes for replay-perl, a runner self-test failure (#89) and three test-tool bugs (the scenario runner's `/tmp` path, the home rule's `/c/...` reading, root-link-arrow's folder name) and a scenario race (pf-since-real-dates' report name) besides the release-side RF-1 (#170) and P-W7's lock-held-no-record. The PC session's step-9 report (kept folders, event log) did not come back, so the run itself lists kept folders in `kept/` and reads the event log into `events.txt` ("What the logs zip holds"). Its times are the times line above.

**A later Windows run (the add-on x4 alone, no port kit)** ran
afk-compact 0.1.11 (the public tag `v0.1.11`, `50b1f191`, whose tree is byte for byte `0ba5037c` on this repo's history) under Git Bash at `C:\winkit-x4`: an add-on kit built outside this repo with an older runner and four of its records (its `RESULT.txt`: 20 steps, 14 PASS, 6 FAIL; `x4-results.tsv` per check).
The tester ran the add-on's steps in PowerShell (the documents of
earlier kits gave cmd.exe lines, whose `%VAR%` failed there). Windows' tar.exe stopped at the
zip's last entry, `r/.git/refs/heads/<branch>` (`Can't create ... No such file or directory`), and
the add-on's kit check passed all the same (5,404 listed files: `files.sha256` lists no `.git`
file); the add-on's steps then made that folder before tar (`New-Item`). The zip held no folder
entries, but neither did an earlier kit's (its last entry `r/.git/refs/heads/<branch>`), which the same
tar.exe unpacked in a later run, so the missing entries are the likely cause, not a proven one
[I]. The current kit's zip writes them and counts the unpack (O-6, "What the kit carries", `kit-verify`).
Results [D: the run]:
- PASS: RF-1 (case 170 and its pure-Cwd twin; no double-encoded `räume` in any kept case),
  RF-2, RF-3, RF-4 (the no-git writer), RF-5 (`HT-WA-03#221/5/1` parses the drive-form `file:`
  condition and passes, exit 12 as on the Mac; a later run: exit 64), RF-8 (0.1.11's run.pl gives
  the helper Git for Windows' git; modes compared by the owner write bit on the noacl mounts),
  RF-9 (nothing new outside `C:\winkit-x4`), HT-WA-08 (6 steps not run: `posix-paths` unmet
  under Git's Perl), E-5 (classic-alive.json's pid is CLAUDE_PID, in a hook-shaped run and in
  the tester's real session) and start_epochs (a live and a gone pid; the unreadable-stat case
  NOT TESTABLE).
- FAIL: RF-7 (`c7-gsd-pure-cwd`: perl ends with `Out of memory!` in
  `Cygwin::win_to_posix_path` on a non-ASCII drive path that is a character string; the ASCII
  drive form passes, `c7-gsd-drive-toplevel`), RF-10 (the case stops in the set-up of its step
  that plants a dangling link, which MSYS Perl's `symlink()` cannot make: it copies an existing
  target and fails for a missing one; so none of its 3 clash steps printed `REFUSED: output file
  exists`), and the suite:
  450 cases, 358 passed, 51 failed, 39 skipped, 2 not run in 1,851.3 s; besides the two
  expected noacl reds (M1-fallback-unwritable, HT-LT-04) 49 failed, 4 of which (RRP-07-sweep-
  scope-real, AT-PK-04 (store-path), AT-RM-01/02/08/10, HT-ME-01) also failed in the add-on's
  Mac dry run (where HT-LT-04 failed too). The add-on's own suite line read
  a child run's summary (`passed 0, failed 2`), a kit-side parse fault.
- The cause triage of the 53 findings (outside this tree) classes them as
  four Windows product causes of 0.1.11 (git's `C:/` toplevel never converted, so repo mode is
  never accepted: 14; gsd's drive-form worktree; gitfacts' `C:/` form; RF-7's `Out of memory!`),
  six test-portability causes (no real symlinks under MSYS Perl: 17; modes on noacl; `#!` files
  read as executable; git init past MAX_PATH; restart's `unsupported-os`; names NTFS refuses)
  and the kit parse fault; none Mac-only. They go to the release (0.1.12), not to this port's helper, but the port's Perl-on-Windows rows meet the same causes.
- E-5's answer for the port: MSYS Perl does not see a native Windows CLAUDE_PID. In both the
  hook-shaped run and the tester's real session `/proc/<pid>` is absent, `kill 0` fails (No such
  process), the start time is undefined, and `alive` and `start_epochs` give 0 (`c4c-visible`,
  `c4d-owner`). So under Git Bash 0.1.11 records the right pid but reads it as gone: W-PROC's
  identity from CLAUDE_PID needs a Windows call (R0b's proc::ident walk; the 0.1.11 ruling keeps
  the CLAUDE_PID anchor to MSYS and Cygwin).
- Further facts about the PC and the runs: the P-W8 `bash-tool` probe is on (the current kit runs it by default, O-9); WSL is on the PC on purpose, so a bare `bash.exe` without Git Bash is WSL's
  launcher (a later run's `mod-bash` exit 127, closed); owner commands are PowerShell, and kits and results travel by any means (a USB stick, a network share).
- a later run's open items, as now known (the one-offs above): D-12-roots-budget#131: the
  replayed call wrote no watch row, and the record's git is the slow-git shim, so the helper
  giving up on git within its 2 s budget fits [I]; open is whether the PC replay's own timing
  pushed the call past what the record expects. The W-FS-2 pair: the hook did write (a full
  `.watch`, `last-stop` at the fixture time), so "the hook wrote nothing" is ruled out; the
  failure lies elsewhere, still open. The `mod-bash` exit 127: closed (above). Writes outside
  `C:\winkit-x3`: `C:\h` holds one test session's rows, `C:\tracked` and
  the `C:\tmp\store-h-*` folder an earlier report named do not exist, and x4's own run added nothing outside its
  folder; removing `C:\h` is the tester's.

The PC columns are the earliest run (run A `-Quick -Skip replay-native` at
`C:\winkit`, 81.2 min; perl-suite from run B, a second kit copy that overlapped run A's replay, so a loaded lower bound), an earlier run (a full main run at `C:\winkit`, steps.tsv's seconds) and the latest run (a full main run at `C:\winkit`, steps.tsv's seconds; the next Windows run's estimate is that run). The latest run's PC was the same machine, by then on Windows 11 Pro 26H2, 16 logical processors,
Defender not running and no antivirus listed, Developer Mode on, WSL's `WindowsApps\bash.EXE`
alias and `C:\Program Files\WSL\` on PATH (new since an earlier run; the PATH folders from the probe
run's hook environments).
The PC: Windows 11 Pro 25H2, x64, NTFS, Defender not running and real-time off, so a PC with
real-time scanning is likely slower; its CPU count, model and RAM were not in the facts then
(they are now). The Mac's baseline for the factors is a dry run (load average 10-18):

| Step | Mac, 90-byte kit path | Mac, 35-byte kit path | Mac, 54-byte kit path | Windows PC, earliest run [D] | Windows PC, earlier run [D] | Windows PC, latest run [D] |
|---|---|---|---|---|---|---|
| kit build, zip and unpack | about 1 min (16 MB zip, at that commit) | about 1 min (16.1 MiB zip, 317 MiB, 7,920 files) | about 1 min (16.5 MiB zip, 317.8 MiB, 7,929 files) | not timed (O-6) | not timed (O-6) | not timed (O-6) |
| `kit-verify` | 0.6 s (sums) | 1.6 s (sums and times) | 2.9 s (sums and times) | 4.4 s (8,914 files) | 3.2 s | 3.0 s (9,015 files) |
| `facts` and `cases-check` | under 1 min | under 1 min | 1.4 s | 0.5 s and 0.2 s | 0.7 s and 0.1 s | 0.9 s and 0.2 s |
| `shim-suite` | 22.5 s | 24.1 s | 52.2 s | 34.7 s (1.7x the Mac; 10 skipped) | 32.6 s | 33.2 s |
| `replay-perl` | 1,087 s (18 min), `--jobs 4` | 2,704 s (45 min), `--jobs 4` | 1,118 s (19 min), `--jobs 4` | 4,763.6 s (79.4 min; about 4.3-5.2x the Mac's 920-1,118 s, 5.8x per replayed record), 98% of run A | 3,794.1 s (63.2 min), most of the main run | 5,035.8 s (83.9 min), 83% of the main run; its calls took 1,481.6 s of it (3 TIMEOUT calls 787.9 s), the rest the test tool's work around the calls [I] (the d6 records; the Mac 549.7 s) |
| `scenarios-perl` | 38.7 s | 37.8 s | 50.9 s | 35.2 s (a lower bound: most failures ended early) | 39.9 s | 49.3 s |
| `cases-sh` | - | - | 37.8 s | 25.4 s (a lower bound: 17 FAIL, 16 NOT RUN) | 28.7 s | 33.2 s |
| `scenarios-native` (both variants) | skipped | skipped | skipped | 3.1 s and 3.2 s (0 run at R0b) | 2.7 s and 2.7 s (0 run at R0b) | 7.0 s and 7.2 s (0 run at R0b) |
| `replay-native` (both variants) | skipped | skipped | skipped | NOT RUN (`-Skip`) | 0.3 s and 0.3 s (0 replayed at R0b) | 0.4 s and 0.3 s (0 replayed at R0b) |
| `perl-suite` | 336 s (5.6 min) | 309 s (5.2 min) | 501 s (8.4 min) | 404.6 s (6.7 min; 1.7x the Mac, but 189 of 224 cases failed early and it shared the CPU with run A) | 467.3 s (7.8 min), in the main run | 845.7 s (14.1 min), in the main run (the Mac 275.0 s) |
| the whole run | 25 min | 52 min | 30 min | run A 4,870.4 s (81.2 min, `-Quick`) | 4,411.3 s (73.5 min, the full run; native-test 17.8 s per variant, native-console 0.4 s) | 6,068.0 s (101.1 min, the full run; native-test 22.0 s and 22.6 s, native-console 2.2 s per variant) |

How to read them: replay-perl is most of the main run in the latest and an earlier run (the times line above) and 79 of the earliest run's 81 min. The next Windows run's times are the latest run's (the times line above), not the estimates this table held before it (90-120 min for the run, 75-100 for `-Quick`, 10-25 for the
Perl suite). replay-perl starts Git's `bin\bash.exe` (likely a second
`usr\bin\bash.exe`), then MSYS Perl and one `cygpath -u` per call, and walks each state tree on
NTFS [I: the logs hold no per-call times], so it runs about 5x the Mac; per-process shell work
(shim-suite) runs about 1.7-1.8x. Every other step of run A took under a minute (perl-suite, in
run B, took 6.7 min), and every estimate of the runbook before the run but replay-perl's
(30-120 min) was 7-90x too high. Steps that ran
green on the Mac but failed early on the PC (scenarios-perl, cases-sh, perl-suite) will take
longer once their cases run: allow 2-5x the Mac for them. Do not carry the replay's 5x to
replay-native or cases-entry: the native .exe skips the bash, Perl and cygpath chain. The step
limits (`timeout_s` in `steps.json`: 4 h for replay-perl, about 3x its measured time, and for
replay-native; 6 h for perl-suite; 10 min for cases-check; 1 h for the others) are upper bounds for a hung step, not estimates; the inner limits that fired (4
replay calls at helper-replay's 60 s cap, 1 `cygpath` at its 30 s) were hangs of single calls,
not slowness, and are not raised on this evidence.

## What the logs zip holds, and what it never holds

`logs-out/<name>-winkit-logs-<kit id>-<run id>.zip` holds one folder, `logs/<run id>/`: `RESULT.txt`
(the summary), `steps.tsv` and `run.json` (each step's variant, status, exit code, seconds and
reason), `00-kit-verify.log`, `01-facts.json`, one log per step and variant (its argv, its
output, its exit and time) and what a step wrote under the run's folder (`{logs}`: the probes'
`probes/<variant>/`), with its relative paths. It also holds what the run itself reads
for the triage, so no read on the PC is owed (a later run's report of them never came back):
`kept/<step log name>.txt` for each step whose log names a kept folder (each such folder that lies
in the kit folder, every entry under it with a type letter, size, UTC time and path, links and
(on Windows) directory junctions listed but not followed, a `.git` folder's top level alone, at
most 4,000 entries a folder, then the first 16 KiB of each file the step's `kept_quote` names,
listed or past that cap, whose real path stays in the folder, a file with a NUL byte by its size
and sha256 alone; a folder outside the kit
folder or gone, or one inside another folder the log names (in either order: a later run's
perl-suite log named `c89/rn09/...` before `c89`), by one line saying so, so each entry is listed
once) and `events.txt` (the System log's Kernel-Power,
Time-Service and Kernel-General 1, 12 and 13 events from 120 s before the run's start to its end,
read with `wevtutil qe`, a read; the handoff's `events.ps1` once read the same events; on
the Mac a NOT READ line). wevtutil's text form gives each event's `Date` in the PC's local time
although it ends in `Z` (on a PC at UTC-05:00 events read five hours off the step times), so the run
reads the same query again with `/f:xml` and writes each event's `Date (local time, UTC+hh:mm)`
with its `SystemTime (UTC)` below it, the two paired by order, source and event id, and only
when the two are one quarter-hour offset apart to within 1 ms, the same offset for every event
(the text `Date` has millisecond precision padded with zeros, `SystemTime` its own 100-ns
digits; events alike in source and id, as one PC run's five Time-Service 158 events were, cannot pair
out of order; a `times:` line says so; unpaired, each `Date` names the PC's own offset). `RESULT.txt` repeats the events
line and each listing's folder count.
A no-Python run's zip (`winkit-logs-nopython-<run id>.zip`)
holds the same folder with `run.json` (every step NOT RUN, "no Python"), `01-facts.json` and
`RESULT.txt`.

The logs come to the Mac, and the baseline copies parts of them into tracked files (`BASELINE.md`,
`PROBES.md`) of a repo that may become public. So before zipping, runkit.py masks in every file:
the profile path in each spelling a log may hold (`\` or `/`, doubled `\\` as in JSON, `C:` or
MSYS `/c`, the 8.3 short form) as `<PROFILE>` (`USERPROFILE`, `HOME`, `HOMEPATH`); a folder of
`LOCALAPPDATA` or `APPDATA` under the profile through it, so the rest of its path stays written
out (`<PROFILE>\AppData\Local\Programs\Python\...`, where an earlier run's logs read
`<PROFILE>\Programs\...`), and one outside the profile as `<LOCALAPPDATA>` or `<APPDATA>`; a
OneDrive folder (`OneDrive`, `OneDriveConsumer`, `OneDriveCommercial`) as `<ONEDRIVE>` whole,
wherever it lies, and that folder's own name alone as `<ONEDRIVE>` too, as a whole word (but a
plain `OneDrive`), since OneDrive for Business names it `OneDrive - <the organization>` (run.ps1's
no-Python facts the same way, with the folder's name also in its URL spelling); runkit.py
masks every path or name with a blank also in its URL spelling (`%20`, as in a `file://` link). The organization's name written any other way (alone, or in a
SharePoint address) is not masked; the user name as `<USER>`, the PC, host and logon
server names as `<HOST>`, the domain as `<DOMAIN>`, and Windows SIDs as `<SID>`; in UTF-8 and, as
bytes, in UTF-16LE and the ANSI and OEM code pages (a Cyrillic user name printed by a Windows
tool in cp866, for example). User, host and domain names are masked as whole words (not next to a letter, digit, `_` or `-`), and in
a path-like token (one that holds `/` or `\`, or a path spelled in one folder name, `-Users-<user>-...`
or `C--Users-<user>-...`, at the token's start or after a mark such as `:`) also next to a `-`, `_` or
other mark, only a letter or digit keeping them: a user named `User` leaves `USERPROFILE`, `user_x` and
`user-path` readable, one named `Admin` leaves `is_admin`, and one named `mark` is masked in
`/tmp/claude_mark/x` but not in `/x/marker/y` (a file such as `test_x.py` in a path is masked for a user
named `test`). The profile path in its dash spelling (`-Users-<user>`, `C--Users-<user>`, and
`Users-<user>` without its head) is masked wherever no letter or digit touches it. A one-character name
is not masked (the profile path still is). run.ps1's no-Python facts use the same rule (checked against
runkit.py under pwsh 7.4 on the Mac, 230 cases; not run on Windows). `RESULT.txt` has a `MASKED` line per file with each token's count, and is masked
itself. A file that still holds one of those values after masking, a link, or a file whose name
`--import` refuses is held back from the zip and named in `RESULT.txt`. The unmasked logs stay
on the PC until the folder is deleted (O-11).

## What this route does not cover

- **no-git-bash drops Git from PATH only.** The kit uninstalls nothing, so Git for Windows stays
  on disk, and anything that looks at its fixed path still finds it: the mod's fallback to
  `C:/Program Files/Git/bin/bash.exe`, and probably Claude Code itself, which may look for
  Git Bash in its default install folder [I: not checked]. The Windows PC has Git for Windows
  , so its no-git-bash probe answers (P-W1b, P-W2) mean "Git off PATH", not
  "without Git Bash"; the true no-Git case waits for Windows CI once the repo is public,
  which keeps RW's hook form for users without Git on weaker evidence until then. `facts`
  says which one a run had.
- **The tester's own Claude Code setup is part of the probes.** The probe
  sessions run in the tester's normal Claude Code config, so the tester's own plugins, hooks and
  settings are active during them: they can add hook entries (P-W2 counts how many run), add
  time (P-W4) and add processes to the parent chain (P-W6) [I]. The kit neither turns them off
  nor names them: `facts` records counts only (`claude_setup` in `01-facts.json`: whether
  `CLAUDE_CONFIG_DIR` is set, how many plugins the user settings enable, how many hook entries
  they have per event), so the baseline can class an answer that the tester's setup may have changed.
  Plugins' own hooks and project or managed settings are not counted.
- **Smart App Control (Windows test row 5)** needs a fresh Windows install; the Windows PC gives its
  current state only (`smart_app_control_state`: 0 off, 1 on, 2 evaluation [D: Microsoft's
  documented registry value; not re-checked]).
- **X-gen's C8 counts (0.1.18).** `plugin/assets/canary-baseline.json`'s C8 counts are taken from
  Claude Code 2.1.325's own files, and the PC has no Claude Code 2.1.325. The extra run's
  `x-xgen` runs `tools/check xgen --no-c8` there: every part of X-gen but the C8 counts, whose
  release PASS line says they were not compared. Plain `tools/check xgen` would fail there, naming
  that flag, and phase0 and integration refuse it, so the C8 comparison stays the Mac's. X-gen
  has not passed on Windows yet: started by its path, its first tool gave `[WinError 193]` there.
  Its tools now start as the host can (`tools/lib/hostrun.py`) and their POSIX-only reads have
  Windows forms. Off the PC, unit tests fake Windows' starts and emulate its path spelling
  (tools/build, assemble and canary-baseline pass end to end under it, and helper-replies-gen
  asks a fake cygpath in the helper's own env); fixtures-gen's recipes and
  the helper's replies under Git for Windows' sh, Perl and git are checked nowhere yet (the
  `x-xgen` row in "What the extra run runs"). The st-05 pid states, exec bits and a recipe that
  needs a symlink the account may not make stay unchecked there, st-09's mode 0400 is read only
  as read-only (Windows keeps one write bit), and its PASS line says so.
- **One architecture per PC.** An ARM64 PC can also run an x64 build under emulation; the kit runs
  the build for the PC's own architecture only.
- **The native helper** ran on Windows twice: R0b's build in an earlier run (`store-windows-amd64.exe`: replay-native and scenarios-native `PASS (0 run)` at `--round R0b`,
  native-test and native-console PASS; that run is not R0b's Windows proof, D-13), and a later build (2,759,168 bytes, sha256 `6121ea12...`), carried unchanged into the next kit; its first run on Windows was a later run (native-test 22
  pass, 0 fail, 1 not run and 23/0/0, now with the stamp_spec and w_proc_1 vectors, 9 files,
  1,281 same, 0 differ; native-console 24/24 in each variant). R0b's exit still owes the
  Windows run of w_path_3, w_proc_4 and w_proc_2 (w_path_3 and w_proc_4 landed in R0b, w_proc_2's 19 lines in `f3b896f7`; all three are in native-test-check's PORTED_VECTORS, and the only
  Windows run of them this file records came before w_proc_4's test-stage fix), the native `.com` start that names its own program
  (D-42) and E-5's CLAUDE_PID read in proc::ident's walk (MSYS and Cygwin only, the 0.1.11
  ruling; a later run showed MSYS Perl cannot see that pid, "Times"). A PASS of w_proc_2 on Windows leaves E-5 owed: its e5-* lines show only that walk_from and e5_anchor answer as on the Mac, the live build's util::os is a compile-time constant (`MSWin32` under cfg(windows)) that no Windows run checks, and no kit step runs the live claude_pid() with CLAUDE_PID set. **The stub
  .exe and the Windows entry** do not exist yet (RW); their steps print NOT RUN with that reason.
  The native rows are provisional until the plugin-root change ("Coverage"). The probe kit ran twice on Windows (both variants, the `exec` and `forms` sessions only; the later run with Claude Code 2.1.322; the later entries exec-d18, exec-end and sh-end, and the logger's new lines have not run). Its results are the Result lines of `tests/windows/probes/PROBES.md` (P-W1a answered on the Mac (proved, D-21); P-W8 open; on Windows, `${CLAUDE_PLUGIN_ROOT}` inside an exec-form command is still unproven (P-W1b showed it in args only)). Until `kit\bin` holds the probe kit's stubs and `<name>-store.exe`
  (`tools/windows-kit --build --bin`), P-W4's first run of a new `.exe`, P-W10's unsigned helper
  and H2's `${CLAUDE_PLUGIN_ROOT}` inside an exec-form `command` stay unanswered.
- **Three runs have been made on Windows, none at this commit.** Two later runs ran the kit as it stood then on the Windows PC; what changed after them (the kept-folder listings
  in `kept/`, `events.txt`, `run.ps1 -Extra`, the new probe entries and logger lines) has not run
  on Windows. What follows is an earlier run's account. `run.ps1`, `run.cmd` and runkit.py ran
  once on the Windows PC (an earlier run): facts, kit-verify,
  masking, the variants and the zip all worked there (no step reached its limit). The kit folder's layout
  (`r`), the temp-root check (a `.git` above, a `.planning` folder), the run lock (runkit.py's,
and run.ps1's on the same file), run.ps1's mutex, the git variables the steps no longer get, the new facts (CPU, RAM,
  antivirus, device numbers, Git Bash's mount table, `claude`'s install folders), the masking
  tokens and `PASS (0 run)` were written after it, without a Windows machine and without
  PowerShell (none on the Mac), and are checked only as text (`tools/windows-kit --check`) and by
  the Mac's unit tests and dry run. Of runkit.py's Windows branches, the PATH filtering (with
  Python's `ntpath`, Windows' path rules, on the Mac: `;`, backslashes, any letter case), the
  code-page masking, the lookups of environment keys in any letter case (Windows gives
  `os.environ`'s keys in upper case: `ONEDRIVE`, `PROGRAMFILES`), the `claude_setup` counts and
  the `--arch` override have Mac unit tests with Windows-shaped values,
  `keep_awake` has one with a stand-in for kernel32,
  and `--import` has one for the no-Python zip's expected layout (`\` in member names, folder
  entries, a BOM), and the run lock (`flock` here, `msvcrt.locking` on Windows) has one for its
  POSIX half. An earlier run ran the junction (`gb`), `Win32_Processor`'s architecture and an
  installed Python with `-X utf8`; `taskkill` at a step's limit, the 8.3 name, Ctrl-C under
  PowerShell, `cmd /c claude.cmd --version`, the no-Python branch's `ConvertTo-Json` and
  `Compress-Archive`, the embeddable Python, `msvcrt.locking`, run.ps1's `FileStream.Lock` on
`w\run.lock` beside it, the session mutex, the
  `tasklist`, `mount`, `cygpath` and `stat` facts, the Security Center query and whether
  `SetThreadExecutionState` really keeps the PC awake have not run on Windows. The next Windows run
  is the first run of the parts written after the first one.
- **The home rule knows the tester's profile on the PC, but has not run there.** Every step but the opt-in probes gets the tester's profile as `ISOLATE_REAL_PROFILE` (runkit.py's isolated_env, taken from runkit's own `USERPROFILE`). APPDATA and LOCALAPPDATA move to `<kit>\w\iso\home\AppData\Roaming` and `Local`, and HOMEDRIVE and HOMEPATH name that stand-in home. Every other value that names the profile is dropped, or cut to its other `;`-parts, except PATH, `CLAUDE_CODE_GIT_BASH_PATH` and the temp root (`TEMP`, `TMP`, `TMPDIR`): those stay as they are and may still name it. `facts`' notes list the names dropped and cut (names only). Inside a step, tools/lib/isolate.py counts as real homes the profile Windows keeps for the account (GetUserProfileDirectoryW of its token, else HKCU `Volatile Environment`), the passed profile, and the step's HOME and USERPROFILE (the stand-in). tests/helper/Isolate.pm under MSYS does the same through `/proc/registry` (`Volatile Environment`, and the ProfileList entry of getpwuid's SID with its `%VAR%` names expanded in any case) and the passed profile; getpwuid's home follows HOME there. Both read a path after `=`, `,`, a quote or a blank whole, so a profile whose path holds a blank (a profile folder named `John Smith`) is covered; perl-suite case AT-RN-01..05 (#143 at the merged head, #89 before the 0.1.11 merge) runs its home checks for such a stand-in home on every host. So a test that names the tester's profile by an absolute path is refused there, as on the Mac. All of it is checked on the Mac with Windows faked (unit tests). None of it has run on Windows: the OS reads, the `/proc/registry` value format, and the effect of the dropped values on the steps stay unproven until the next Windows run. A step whose words or values name a path in the profile, other than its program and its PATH folders, may now be refused where an older kit passed it; such a refusal is a runner finding. The rule once knew only the stand-in: a later run's Perl suite step counted only `/c/winkit/w/iso/home` as a real home (lines 167-186 of its `17-perl-suite-git-bash.log`).

## Acceptance

- A reviewer can follow every agent step on paper: A-1 to A-7 are commands of `tools/golden-record`
  and `tools/windows-kit`, and every step the PC runs is a row above with its command.
- Every owner step says its time and what it unblocks (the table's Time and Unblocks columns;
  `tools/windows-kit --check` checks both, and that the step table above matches `steps.json`
  in step ids, variants, commands and `-Quick`).
- The kit builder's dry run on macOS passes: `tools/windows-kit --dry-run` (agent step A-3), in
  full (no PARTIAL, no EXCUSED, with the type declarations), for the kit folder's layout with the
  snapshot in `r` (kit format 2) and the steps under the kit's own `w/t`, with replay-perl
  failing exactly its 9 `mac_fails` ("Times"). A kit built at a later commit needs its own A-3:
  the kit id differs. A reference pair that holds no `referenced-budget` row but those of
  AT-E-02's third step, which sets a 300 ms budget on purpose, may be taken as a kit's records
  when the kit is built at its commit, or at a later one with the same `plugin/`, cases and
  fixtures (A-1; tests/golden/FORMAT.md "Reference pair"); the A-3 with them measures
  replay-perl's `mac_fails` and `mac_skipped`.
