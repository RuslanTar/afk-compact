# Windows probes P-W1b to P-W10 (helper port probe kit)

The probe kit answers the Windows probes (the Windows items; Windows test row 4 and row 5 partly) on the Windows PC, in one run of the kit's `probes` step (owner step O-9 in
`tests/windows/WINDOWS-PC-RUNBOOK.md`, `run.cmd -Probes`), once per variant: `git-bash` and
`no-git-bash` (Git off PATH only; Git for Windows stays on disk, so Claude Code may still find
Git Bash at its default folder). The kit has run on Windows twice, on the Windows PC: an earlier probe run (built from commit `5bebe640`; Windows 11
Pro 25H2 x64, Windows PowerShell 5.1, Claude Code 2.1.316) and a later one (built from `3ab9c006`; Windows 11 26H2, Windows
PowerShell 5.1, Claude Code 2.1.322), both variants each time, the `exec` and `forms`
sessions only (no `PROBE_BASH_TOOL=yes`, so no `bash-tool` session). Each Result line below is the earlier run, from its verified triage, with the triage's own confidence (proved, likely or
open), then the later run's, from its verified triage, citing that run's `probes/<variant>/` files
by line (`git-bash/...`, `no-git-bash/...`). The kit has changed since the later run (the `exec-d18`, `exec-end` and `sh-end` entries; the logger's image, creation-time stop and console
lines), and no later commit has run on Windows. Each probe is marked [route]: it needs a Windows machine.

## The kit

| File | What it is |
|---|---|
| `run-probes.ps1` | The driver: the PC's facts, P-W7, the kit/bin timings, then the Claude Code sessions, then P-W8 and P-W9's checks. Its header gives the contract (`PROBE_MODEL`, `PROBE_EFFORT`, `PROBE_MAX_TURNS`, `PROBE_OUT`, `PROBE_VARIANT`, and the opt-in `PROBE_BASH_TOOL`). No session runs unless the three bound values are all set, the turn cap is 1 to 99 and every `PROBE_*` value but `PROBE_OUT` is a plain word (letters, digits and `. _ : [ ] -`, 1 to 80, not starting with `-`); and a session runs only if its folder holds nothing the kit did not put there (`work-exec`: `sib\powershell` and `sib\powershell.exe`; the others nothing). For the exec session it also makes `winprobe-d18` under the step's TEMP (in the kit `<kit>\w\t`) with the same pair (`exec-d18`, P-W1b), notes `d18_path`, and notes each session's end time (`session_<id>_end`) for the SessionEnd timing probes (P-W9). |
| `plugin-exec/` | Probe plugin for the `exec` session: exec-form hooks (H2's form, with Windows PowerShell as the program: the path with no extension, with `.exe`, the bare name, and H2's own layout in the session's folder, `sib/powershell` beside `sib/powershell.exe`, by the project-dir path and by a relative path), the same pair named through `${CLAUDE_PLUGIN_ROOT}` on SessionStart, Stop and SessionEnd (`exec-d18`: D-18's spelling, P-W1b), a P-W9 hold entry, a SessionEnd timing entry (`exec-end`, P-W9), and the probe mod `hooks/register.ts` (P-W5). Each exec entry's last argument, `#quoting a b"c` with two non-ASCII letters and a trailing `\`, shows in the logger's own command line how Claude Code quoted it. |
| `plugin-forms/` | Probe plugin for the `forms` session: on SessionStart and UserPromptSubmit one shell-form entry (today's quoting, `"<root>/../lib/log-hook.sh" sh <Event>`), one `"shell": "powershell"` entry (`ps`, H4, the logger in the form's own process), one `"shell": "powershell"` entry that starts a native child the way H4 starts its helper, with no pipe (`psn`: Windows PowerShell by its full path, `-File` on the logger), and one shell-form entry that runs `powershell.exe -File` on the logger (`shps`: the shell form's Windows parent chain); UserPromptSubmit also has a P-W9 hold entry of the first two forms; Stop runs `ps` alone and SessionEnd `sh` (P-W4's solo sample) and the shell-form SessionEnd timing entry `sh-end` (P-W9). |
| `plugin-tool/` | Probe plugin for the `bash-tool` session: exec-form SessionStart, PreToolUse and PostToolUse entries for the Bash tool (label `tool-exe`), so that session repeats no label of the exec session. |
| `lib/log-hook.ps1`, `lib/log-hook.sh` | The loggers every hook, the mod and the Bash-tool command run: `hooks/<label>-<event>-<pid>.txt` of `name=value` lines (argv, cwd, chosen environment variables with a mask-proof shape of each path, pids, start times, `stdin_bytes`, the parent chain), and beside it `<label>-<event>-<pid>.stdin`, the first 4 KiB of stdin as read. The PowerShell logger writes its head first and the chain one line at a time, so a logger ended early still leaves its head; each chain line names the process's image (`exe=`), the walk stops at a parent created after its child (`parentN=<pid> reused`), and its last lines say whether the logger has a console of its own (`children=`, `own_conhost=`, `stdout_redirected=`). Given `t<seconds>` in place of a hold, either logger writes a short head and then a `tick` line every 0.5 s for that long and `timed_end` (the SessionEnd timing probes, P-W9). The PowerShell hook entries also write a `mark-<label>-<event>-<pid>.txt` file before they start the logger, so "PowerShell ran" and "the logger ran" are told apart. |
| `lib/pw7.sh`, `lib/pw7-flock.pl` | P-W7's MSYS side. |
| `allow.json` | Every program each part may start, the session plan per variant, the prompts, the guards, each session block and each function whole, every write statement, every binding (in any form) of a variable a write's or a session folder's path is built from, every location move, `$env:` write and mod line by its exact text, the probe mod `register.ts` whole, line for line (`mod_text`), every line of the PowerShell scripts that names a .NET static member, holds a `::` with no name after it on its line, or calls a write-capable .NET method, by its exact text (`net_calls`), the .NET types they may cast to, call statically and create (`ps_types`: a `[` opens an index only right after a variable, a `)`, an index's `]` or a member; every other `[` opens a type literal, after an operator word such as `-not`, `-join`, `-f` or `-band` too, which must be a plain `[Name]`, `[Name[]]` or `[A.B[c]]` of a listed type, so `[T, mscorlib]`, `[A+B]` and a type used as a value are refused, as are `-as`, `-is` and `-isnot` with or without a blank before them; each `New-Object` call whole, a listed bare type name and at most a number or a variable after it, no parameter such as `-TypeName`), every variable name each script binds and every method it calls (no method run by name: `ForEach-Object` and `Where-Object` only before their `{ }` block, `foreach` only as a `foreach ($x in ...)` loop; no method called on an automatic variable but `$_`, and `$PSDefaultParameterValues` named nowhere), and the plan each plugin's `hooks.json` is built from. |
| `structure_test.py` | The Mac-side test: `python3 tests/windows/probes/structure_test.py`; `tools/check`'s X-port runs it. Every process it starts gets `tools/lib/isolate.py`'s fake home (HOME, USERPROFILE and XDG_CONFIG_HOME in its temp folder, no CLAUDE_CONFIG_DIR or other `CLAUDE_*` or `ANTHROPIC_*` name, no value or PATH folder in a real home's .claude or .config (a relative value is read from the call's cwd as a path too), no link under that home that resolves outside the temp folder, a stub claude first on PATH). Where the host has an OS write sandbox (sandbox-exec on macOS, bwrap on Linux), every start also runs inside one: it may write files only in its test's temp folder (and /dev/null, /dev/fd/*, a terminal's output), may not ioctl a terminal (no TIOCSTI into the tester's shell), opens no socket by IP or unix path (so no Docker daemon, terminal multiplexer or session bus acts for it), runs none of the programs that ask another process to run code for it (launchctl, osascript, open, at, crontab and the like) and, on macOS, makes neither of their requests itself (no LaunchServices open, no AppleEvent sent) and runs nothing from that folder but the stub claude (whose folder is read-only) and no real Claude Code binary it knows of. It does not hold reads, nor a write that a process outside the sandbox makes for it through a channel left open (macOS mach services such as launchd's), and on Linux a binary copied into the folder still runs. The `PROBE_PWSH` docker client gets a profile of its own: the Docker socket alone, for `docker run` with allow-listed options only (--rm, -i, -t, --network none, -e, --entrypoint, -w, --platform; no mount, volume, device, host network or privilege word in any spelling), so the kit code in the container gets no host folder. isolate's guard is a text rule: it reads env values and whole argv words, not shell code or a script's body, so the sandbox is the layer for those. It refuses any start it sees that breaks these rules: subprocess, os.posix_spawn, os.exec*, os.spawn*, and multiprocessing's spawn and forkserver starts through _posixsubprocess.fork_exec; os.system, os.fork, os.forkpty, pty.spawn and os.startfile are refused outright. A start made through ctypes or a C extension is not seen; the sandbox is the layer for it. `RunsHere`, `PwshRun` and `PwshGuard` run the kit's own scripts only after every static check passes on their tree, and are skipped on a host with no sandbox. Its `RunsHere` tests run the sh logger, the P-W7 script and the Perl lock helper with a home of their own in a temporary folder and no `CLAUDE_*` or `ANTHROPIC_*` variable but the plugin root. With pwsh (or `PROBE_PWSH`, a throwaway container) it also runs PowerShell 7's parser over every PowerShell text here (checking its static binding and type readers against PowerShell's own syntax tree, and the lexer, PsLex, against PowerShell's tokens: PwshLex), runs `log-hook.ps1` once, and runs a script with a `#requires` line in each spelling recorded, or a `using module`, as a script file, to show the module it names runs (PwshRequires; `tools/windows-kit` refuses each: `using module` and `using assembly` by its command rules, whatever they name). It also refuses a command named by a string, a variable or an expression after `&` or `.` (only a bare name such as `& claude`, a kit file by `(Join-Path $PSScriptRoot '...')` and the one pinned call of the kit's `<name>-store.exe`); a `kit\bin` program called by a literal name other than one of the names `tools/windows-kit --bin` takes with no plugin name in it (`store-windows-<arch>.exe`, `stub-windows-<arch>.exe`), or in a subfolder; and any `<name>-store.exe` written by hand. `run-probes.ps1` reads the plugin's own name from the snapshot's `brand.json` at run time and calls `<name>-store.exe` once, by `tools/windows-kit`'s pinned form (`PROBE_STORE_CALL_TEXT`, which keeps only a-z, 0-9 and - of the name, so it names a file right in `kit\bin` whatever `brand.json` holds); `tools/windows-kit` takes that form in the probe kit's scripts alone (in `run.ps1` or a shell's code, where `$PSScriptRoot` is another folder, it is refused as an expression); the test checks that form, the two bindings it comes from (in every binding form, so a `foreach ($Brand in ...)` fails too), and that `brand.json`'s name (read at test time, so the test holds no product name) is one the form keeps whole and `--bin` takes, so a copy renamed by `brand.json` alone (`tools/check`'s BT-02) needs no edit here. Every PowerShell text either checker reads (the probe scripts, every text a hook entry carries, `run.ps1`, the PowerShell parts of `run.cmd` and the code a shell is given as a string, `runkit.py`'s too, as `tools/windows-kit` reads that string: a literal, or literal parts joined; in `runkit.py` a part it cannot know, bytes, an unreadable argv or program word and a variable argv but at its named step-runner sites fail `NOCHANGE` instead) may hold only printable ASCII, tab, LF and a CR right before an LF, read in the raw text before any lexer: `tools/windows-kit`'s `ps_raw_char_problems` is the one definition, which its plain subset applies in both modes and `raw_char_problems` here applies to every script, read as its bytes hold it, and to every text a hook entry carries (`hook_texts`: its program, each argument, its PowerShell code and a shell-form command; an exec entry's code is every argument after `-Command` joined with blanks, as powershell.exe and pwsh join them). The one exception is each exec entry's last argument, allow.json's `hooks_exec_quoting`, pinned in the test as `HOOK_QUOTING` (`#quoting a b"c`, U+00E9 and U+4E2D, a trailing `\`): `quoting_problems` reads it instead, as a `#` comment to the end of the code that must be that exact text, one line with no control or separator character, after code that ends outside every string and comment (`PwshTail` shows pwsh 7.4.6 reads it as one comment token). That refuses a CR with no LF after it (PowerShell ends a line, and a whole-line `#` comment, there, where PsLex ends them at LF alone), any character outside ASCII (PowerShell reads U+2018-U+201B as `'` and U+201C-U+201E as `"`, in strings and here-string headers and closers alike, where PsLex knows the ASCII quotes alone) and every other control character (NUL, form feed, vertical tab, ESC, 0x1C-0x1F, DEL). Then the places where PsLex's code view and PowerShell's own reading are known to part are refused, and only those (nothing here proves PsLex reads every other text as PowerShell does; `PwshLex` compares the two on the forms recorded). In the scripts, by `tools/windows-kit`'s plain subset (`kit_problems`; `NOCHANGE` holds `run.ps1` and the code a shell is given as a string, `runkit.py`'s too, to the same rule): read in the raw text, a `#` after code on its line, any `<#`, any `--%` (PowerShell's stop-parsing token, with backticks in it or not: ``-`-%``, ``--`%``), a line that starts with `#requires` in any spelling (`# requires` and `#requiresx` too, fail-closed: PowerShell imports the modules, snap-ins or assemblies it names, running their code, before the script runs, where PsLex blanks a comment; `ps_requires_lines`, which `ps_bind_problems` here calls too) and a here-string header joined to the text before it (`x@'`, `1@'`, `a=@'`, `.@'`, `x:@'`: a word and a plain string to PowerShell, a here-string to PsLex), and in the probe scripts any here-string at all; and a braced variable such as `${a"{b}` (PowerShell reads `${a'b}` in code and `${a"}` in a double-quoted string as a variable's name, where PsLex opens or closes a string), a `(` or `)` inside a `$( )` of a double-quoted string or here-string that is not code (PowerShell ends that `$( )` by counting every paren as a character, a nested string's and a comment's too, where PsLex counts the code's alone), a quoted string joined to the word before it (only a line start, a blank, a tab, `( [ { , ; | &` or, in `NOCHANGE`'s mode, a `[Name]` cast's `]` may come right before its quote: pwsh 7.4.6 read `C:\x]"..."`, `C:\x="..."` and `C:\x+"..."` in a command's place as one program word) and a backtick other than a line continuation. `tools/windows-kit` reads no `hooks.json`: in the hooks, `hook_problems` holds the `HOOK_CODE` templates to that plain subset in `NOCHANGE`'s mode, pins every `hooks.json` to what the templates and allow.json make, and pins allow.json's three values no template makes (`hooks_exec_quoting`, `hooks_shell_ps`, `hooks_shell`) to the exact text the test holds; `hook_text_problems` reads each hook's PowerShell code as it stands (an exec entry's whole `-Command` code, the pinned quoting comment left out) by the templates' rules (the plain subset in `NOCHANGE`'s mode, no program but the logger's, nothing on stdout), and each shell-form command (`sh`, `shps`) as Git Bash's sh and as PowerShell read it (only letters, digits, blanks, `. _ / - "` and `${CLAUDE_PLUGIN_ROOT}`, the same words in both readings, and its program the sh logger or `powershell.exe -File` on the PowerShell logger, by `tools/windows-kit`'s own shell reader). `raw_char_problems` and `lex_problems` (`lex_bad`: the `#`, `<#`, `--%` and `#requires` rules, read in the raw text) read the same hook texts, and are a second layer in the scripts. Plants put an LF, a lone CR, a form feed, U+2028, a `;`, a plain statement, a `#requires` line and U+2019 in the quoting argument, an argument after it, a `-Command`, `-EncodedCommand`, a `;`, an LF and a smart quote in the `shps` command, and a `;`, a `$( )`, backticks, a lone CR and another program in the `sh` command, each with every `hooks.json` built again from the planted allow.json; the pin and the rule that reads that text refuse each. PsLex itself ends a here-string where PowerShell does (a backtick right before the closing line keeps `@"..."@` open; a header may end in any blank PowerShell takes, a form feed too) and reads `$$`, `$?` and `$^` in an expandable string as variables, so `"$$("` opens no subexpression. |

**Isolation** (after an earlier incident). Every process `structure_test.py` starts gets
`tools/lib/isolate.py`'s environment: HOME, USERPROFILE and XDG_CONFIG_HOME in a fake home under
the test's temp folder, no CLAUDE_CONFIG_DIR and no other `CLAUDE_*` or `ANTHROPIC_*` name
(CLAUDE_PLUGIN_ROOT only as a test gives it), and a stub claude first on PATH. While the file
runs, an audit hook (isolate.guard) refuses a process before it starts when any of these holds.
(1) Its env is missing. (2) Its HOME, USERPROFILE or XDG_CONFIG_HOME has a . or .. part, or lies
outside the folders the test made in any form: as written, against the cwd, or by its real path
with every link followed. (3) It is a real home, or lies in a real home's .claude or .config,
compared by file identity. (4) A link under such a home resolves outside those folders. (5) An
env value, PATH part, argv word or cwd lies in those folders by its text but resolves outside
them. (6) Its argv starts or names the real Claude Code binary. (7) Its cwd or an argv word names
a path in a planted copy. (8) A regular file with more than one name (a hard link) is, or lies
under, its HOME, USERPROFILE, XDG_CONFIG_HOME, CLAUDE_CONFIG_DIR or a write root, and a name of
it lies outside the folders the test made (its names are counted in them:
isolate.hardlink_problems); a file whose names all lie inside them passes. A hard link passes
every link check, so a write through it would change the file outside. (9) An env value, PATH
part or argv word names a path in a real home or its .claude or .config, read as the helper reads
a path: a relative one against the call's cwd, `.` and `..` by text (so
`../../<home>/./.claude/x` counts), from any cwd. The launcher's STORE_RECORD_NOTE, a file it
makes in test mode, is a write root and must lie in the folders the test made. On Windows a
directory junction counts as a link: its real path is checked and it is never walked. (10) A
writable root itself (a case's `$TMP`, a scenario round's `$TMP`, the `--record` folder, a
launcher-case work folder, the watch driver's case folder) is removed and a link put in its
place: every later check of a path in it would follow the link. Each runner pins the roots it
makes (Isolate.pm and isolate.py `pin_root`: a real folder, its dev:ino and real path), and every
check given a pinned root, a path in it or a folder above it refuses once the root is no longer
that folder. macOS's sandbox profiles also deny a write to each writable folder's own entry, so a
sandboxed child cannot remove it. On Windows (no sandbox) the pin is the guard; a junction counts
as a link there. `tests/helper/Isolate.pm` is the same rule in Perl for run.pl and the watch
driver. There, every path a setup step writes, makes, copies to, appends to, touches or links,
and a link's target, must also lie in the run's work dirs by text and by real path. A file with
more than one name is written through, by a setup step or as a child's write root, only when all
its names lie in the work dirs. On macOS every process a sandboxed step leaves, including one
that left its session (setsid, posix_spawn with a new session or group), is killed when the step
ends: each sandbox profile holds the run's mark, and Isolate.pm's reap_marked finds the processes
whose sandbox has it (isolate.py --reap-loop, sandbox_check by pid). And run.pl refuses, on every
OS, a parallel step that starts a helper call (which runs outside the sandbox under bwrap and where there is none) beside a sandboxed
child, which could otherwise put a link where the helper writes after the helper's start-time
checks. Starts made outside the interpreter's own calls (ctypes, a C extension) are not seen. The
plants are only read: each is applied and checked under isolate.no_processes. `RunsHere`,
`PwshRun` and `PwshGuard`, which run the kit's own scripts, first run every static check on their
tree and fail, starting nothing, while any check finds a problem.

**Sessions** (each `& claude <prompt> --output-format json --plugin-dir <probe plugin> --model
$env:PROBE_MODEL --effort $env:PROBE_EFFORT --max-turns $env:PROBE_MAX_TURNS`, prompt and plugin
as `allow.json` lists them, in its own folder `work-<id>` under `PROBE_OUT`, in the tester's normal
Claude Code install and login):

| Id | Variants | Plugin | Prompt asks for | Turns it needs |
|---|---|---|---|---|
| `exec` | both | `plugin-exec` | the word ok, no tools | 1 |
| `forms` | both | `plugin-forms` | the word ok, no tools (its folder is `work-forms-` and the letters U+00E9 and U+4E2D) | 1 |
| `bash-tool` | git-bash, only with `PROBE_BASH_TOOL=yes` | `plugin-tool` | two Bash-tool calls: `echo winprobe-pw8` in the background, then `sh $WINPROBE_SH bashtool Bash 0` in the foreground; then the path of the output file the first call's result names, or the word done | 2 to 3 |

So a kit run starts at most 5 sessions (git-bash 3, no-git-bash 2), each of at most
`PROBE_MAX_TURNS` turns (`-MaxTurns`, 3 by default): at most 5 x `-MaxTurns` model turns, 15 at
the default, about 7 when each session takes the turns its prompt needs. Without
`PROBE_BASH_TOOL=yes` (set in cmd.exe before `run.cmd`; the kit's run passes its environment on)
the `bash-tool` session is NOT RUN: 4 sessions, at most 4 x `-MaxTurns` turns (12 at the
default). The kit grants the `bash-tool` session no permission: each command runs only if the tester's permission rules allow it (a `-p` session refuses a command that would ask). The
first, `echo winprobe-pw8`, may run unasked as a read-only command [I: not checked]; the second
needs an allow rule of the tester's own, for example `Bash(sh $WINPROBE_SH bashtool Bash 0)` in
the tester's user settings [I: the rule's exact match is not checked]. `hooks/` shows whether the
second ran.

**Output** (`logs\<run id>\probes\<variant>\`, masked and zipped with the run): `facts.txt`,
`hooks\` (`.txt` and `.stdin` files), `hooks-fallback\` (what the loggers wrote during this run
under `TEMP\winprobe-hooks` when `PROBE_OUT` did not reach them; the `TEMP` folder itself is left
as it is), `session-<id>.txt` (each session's JSON reply, with its turn count and token use),
`sessions.tsv`, `transcript-bash-tool.jsonl` (that session's transcript, found through the
`transcript_path` of its hooks' stdin), `pw7\`, `pw8.txt`, `pw9.txt`, `summary.txt`, and the
sessions' `work-<id>\` folders (`work-exec\sib` holds the extensionless text file and the copy of
`powershell.exe` for P-W1b; the forms folder stays empty, as the kit holds back any file under a
non-ASCII folder name). The kit's own writes stay in `PROBE_OUT` and `TEMP\winprobe-hooks`.
Outside them, Claude Code records each session in its own state as for any session of the tester's install (its history and its per-folder project entry).

**What it does not cover:** H1 (one string valid in sh and PowerShell: probed only if H2 and H4
both fail, plan section 3.6) and H5 (`"command": "node"`: the Node candidate was not picked).
Exec form with the real Windows entry's own path (`<root>/scripts/<name>-store`, resolved to
`.exe`) waits for that entry (RW); this kit asks the same question of Windows PowerShell's path.
P-W1a (macOS) is not part of this kit: its section below says how it is answered on the Mac.

## P-W1a: does an extensionless exec-form `command` run on macOS? (this Mac, not the kit)

- **How:** On the Mac, in a real Claude Code session under the nested-run rules: a plugin with one exec-form hook whose `command` is the extensionless sh shim's
  path, and the hook's log shows whether it ran. Not part of the kit run; it spends a session's
  tokens on the Mac.
- **Answer in:** this section (no kit file).
- **Method (one run):** one `claude -p` session on this Mac
  (Claude Code 2.1.316, model sonnet, effort low, `--max-turns 3`, `--plugin-dir` a scratch probe
  plugin, the prompt asking for the word ok and no tools; it took 1 turn, replied `ok` and cost
  $0.16). The plugin used H2's own layout: `scripts/probe-store`, an extensionless `#!/bin/sh`
  file with execute permission that logs its arguments, `$0`, its parent, the two root variables
  and its stdin byte count to one file per run, with a non-program `probe-store.exe` (a line of
  text) beside it. SessionStart and UserPromptSubmit each ran three entries: the exec form by
  absolute path (`exec-abs`), the exec form as H2 writes it, `"command":
  "${CLAUDE_PLUGIN_ROOT}/scripts/probe-store"` with `"args": ["exec-root", "<Event>"]`
  (`exec-root`), and a shell-form control, `sh "${CLAUDE_PLUGIN_ROOT}/scripts/probe-store" ...`
  (`shell-control`); Stop ran `exec-root` alone. The tester's settings file was the same before and
  after the run. The records (the plugin, the run script, `out/` and the session's JSON reply)
  are kept with the triage notes, outside the repository, as `pw1a-mac/`.
- **Result:** **proved** on macOS (D-21 records it; it confirms D-18's H2
  entry on macOS). All 7 records are there: `exec-abs` and `shell-control` on SessionStart and
  UserPromptSubmit, `exec-root` on SessionStart, UserPromptSubmit and Stop. Each `exec-root` record
  has `argc=2` with both args as written, `$0` the plugin's own `scripts/probe-store` path (so
  `${CLAUDE_PLUGIN_ROOT}` was replaced inside `command`), `CLAUDE_PLUGIN_ROOT` and
  `CLAUDE_PROJECT_DIR` set, the payload on stdin (458, 606 and 628 bytes on the three events, the
  same counts as the other entries of that event) and `claude` as its parent process
  (`out/exec-root-SessionStart-86729.txt`). So macOS runs an extensionless exec-form `command`
  through its `#!` line, and the `.exe` beside it does no harm. Not shown: whether a shell sat
  between claude and the program (the shell-form control's parent was `claude` too, so the parent
  line alone cannot tell); Linux (not run; the same kernel `#!` start is inferred); the other hook
  events; an interactive session. The Windows run does not answer it: there the extensionless file
  beside the `.exe` resolved to the `.exe` (P-W1b), so its `#!` line was never used. Still open, for the Windows entry's run (RW): whether Claude Code on Windows replaces
  `${CLAUDE_PLUGIN_ROOT}` inside an exec `command` (P-W1b's Limit below; platform.json W-HOOK-1).

## P-W1b: does an extensionless exec-form `command` resolve to `<path>.exe`? [route]

- **How:** `exec` session. SessionStart and UserPromptSubmit each run three exec-form entries:
  `C:/Windows/System32/WindowsPowerShell/v1.0/powershell` (no extension, label `exec-noext`),
  the same path with `.exe` (`exec-exe`, the control) and `powershell` (bare, `exec-bare`, a PATH
  lookup). SessionStart also runs H2's own layout: in the session's folder (its project dir),
  `sib/powershell` is an extensionless text file (the sh logger's text, as H2's sh shim) with a
  copy of `powershell.exe` beside it, named by `${CLAUDE_PROJECT_DIR}/sib/powershell`
  (`exec-sib`), the same with `.exe` (`exec-sibexe`), and by the relative paths `sib/powershell`
  (`exec-sibrel`) and `sib/powershell.exe` (`exec-sibrelexe`). Stop and SessionEnd run `exec-exe`
  (and the SessionEnd timing entry `exec-end`, P-W9). SessionStart, Stop and SessionEnd also run `exec-d18`, D-18's own spelling: `command`
  `${CLAUDE_PLUGIN_ROOT}/../../../../../w/t/winprobe-d18/powershell`, which in the kit is
  `<kit>\w\t\winprobe-d18\powershell`: run-probes.ps1 puts the same pair there (the text file and
  a copy of `powershell.exe`) under the step's TEMP, which is the kit's `w\t` (`facts.txt`
  `d18_path`; the probe kit writes only under PROBE_OUT, TEMP or TMP, and the plugin root lies in
  the snapshot, which a run leaves alone). Both variants (with and without Git on PATH).
- **Answer in:** `hooks/mark-exec-*-<event>-*.txt` and `hooks/exec-*-<event>-*.txt`. `exec-noext`
  files present = resolved; absent while `exec-exe` is present = not resolved; both absent = the
  exec form did not run (read the session's JSON reply and `facts.txt`). The same for `exec-sib`
  against `exec-sibexe`: present = the text file beside the `.exe` did not stop the `.exe` from
  being found (H2's question).
- **Also:** each logger's `argv` shows whether `${CLAUDE_PLUGIN_ROOT}` is replaced inside `args`
  (`root_arg=`), and the mark file's `root_env=` whether the variable is in the hook's environment.
- **Limit:** H2's exact spelling, `${CLAUDE_PLUGIN_ROOT}` substituted inside an
  exec-form `command`, was not probed by the first runs: substitution was shown inside `args` only, as the plugin root holds no program to run. `exec-d18` now probes it (D-18's direct Windows proof):
  `hooks/mark-exec-d18-<event>-*.txt` and `hooks/exec-d18-<event>-*.txt` present on an event =
  the root was replaced inside `command` and the extensionless path beside its text file
  resolved to the `.exe` (the logger's `parent0` `exe=` names the image: the `winprobe-d18` copy
  or System32's); absent while `exec-exe` is present on the same event = not run (read the
  session's JSON reply). Its path climbs out of the plugin root into the kit's `w\t`, so it holds
  only where the plugin root is `<kit>\r\tests\windows\probes\plugin-exec` and TEMP is
  `<kit>\w\t` (the kit; in windows.yml `d18_path` is elsewhere and `exec-d18` cannot start), and
  it shows the climb, not a folder under the root as H2's `scripts/<name>-store` is [I: the same
  substitution]. Not run on Windows yet.
- **Result:** **proved** for (a), (b) and (c), both variants (the earlier probe run, its `probes/<variant>/` folders). (a) `exec-noext`, `exec-exe` and `exec-bare` each ran as Windows PowerShell (`form=powershell`): the extensionless path resolved to `powershell.exe`, and the bare name was found on a PATH with no Git folder too (no-git-bash). (b) H2's layout: `exec-sib`, `exec-sibexe`, `exec-sibrel` and `exec-sibrelexe` each ran as PowerShell with its mark file, so the text file beside the `.exe` did not stop the `.exe` from being found; no `form=sh` record carries their arguments. (c) `${CLAUDE_PLUGIN_ROOT}` is replaced inside `args` (`argv3=root_arg=C:\winkit\r\tests\windows\probes\plugin-exec`), every mark file's `root_env=` and `root_sub=` hold that path, and `${CLAUDE_PROJECT_DIR}` is replaced inside `command`. No shell sat between claude.exe and the hook. Inferred only: which `powershell.exe` image the sib forms ran (the logger logs the name only). Not shown: whether Claude Code or CreateProcess adds `.exe`; `${CLAUDE_PLUGIN_ROOT}` inside `command` (Limit above); a relative `command`'s base (the CLI's folder, the hook's and the project dir were all `work-exec`); a PC with no Git Bash at all. **The later run:** the same in both variants: every exec form, the sib forms too, wrote its record and its mark file on each event it is on; which `powershell.exe` image ran is still not logged (the current logger adds `exe=`).

## P-W2: with two entries per event (H4), how many run? [route]

- **How:** `forms` session, both variants: on SessionStart and UserPromptSubmit the shell-form
  entry (label `sh`), the powershell-form entries (labels `ps` and `psn`) and the shell-form
  `powershell.exe -File` entry (label `shps`).
- **Answer in:** `hooks/`: count the `sh-<event>-*` and `ps-<event>-*` / `psn-<event>-*` (or
  `mark-ps-<event>-*`, `mark-psn-<event>-*`) files per event. With Git Bash both may run (H4's
  double run); without it the shell form goes to PowerShell, where today's quoting is a parse
  error, so expect the powershell-form entries alone. The macOS half (with and without `pwsh`)
  is not part of this kit.
- **Read with care:** the forms session runs in a folder whose name ends in two non-ASCII
  letters (for P-W3's bytes), so a form missing there may be a form that failed to start in a
  non-ASCII working folder, not H4's behaviour. Before reading a missing form as H4, check: its
  `mark-<label>-<event>-*` file (PowerShell ran, the logger did not); the other loggers' `cwd`
  and `cwd_windows` lines (the folder name as each form saw it); and the exec session's
  `exec-*` files, which run the same logger from an ASCII folder (`work-exec`).
- **Result:** **proved** for the counts on this PC (Claude Code 2.1.316, Git for Windows in its default folder): every entry ran, in both variants (the earlier probe run, its `probes/<variant>/` folders). SessionStart and UserPromptSubmit each ran `sh`, `ps`, `psn` and `shps` once, and UserPromptSubmit also `sh-hold` and `ps-hold`. The shell form went through `"C:\Program Files\Git\bin\bash.exe" -c`, with Git off PATH too (MINGW64). So H4's pair runs the helper twice per event while Git for Windows sits in its default folder, on PATH or not: both copies got the same `stdin_bytes` and started within about 60 ms, and the ps side's guard `$env:OS -eq 'Windows_NT'` is true on every Windows run (Git Bash sees `env_OS=Windows_NT` too). Not recorded: how Claude Code finds Git Bash (a default-folder lookup and the inherited SHELL both fit); Git installed elsewhere and off PATH is untested. **The later run:** the same counts in both variants (the hook-file set, pids aside, is the earlier run's: 84 and 82 files). In no-git-bash the only `bash.exe` on PATH was WSL's launcher `WindowsApps\bash.exe` (`no-git-bash/facts.txt:14`), and the shell form still ran Git for Windows' `bin\bash.exe` and `usr\bin\bash.exe` (`no-git-bash/hooks/shps-SessionStart-2972.txt:108-109`): Claude Code's hook shell does not take a PATH `bash.exe`; `SHELL` was Git's `bin\bash.exe` in every hook's environment (`/bin/bash.exe` as MSYS spells it inside the shell forms), and the kit sets none.

## P-W3: what reaches the helper for each form? [route]

- **How:** every logger file: `argv*`, `cwd` (and `cwd_windows`/`cwd_process`), `env_HOME`,
  `env_USERPROFILE`, `env_TEMP`, `env_TMP`, `env_PATH`, the plugin-root and project-dir
  variables, `stdin_bytes`, and the `.stdin` file beside it (stdin as read). Forms: exec
  (`exec-*`), shell (`sh-*`), powershell in process (`ps-*`), powershell starting a native child
  with no pipe (`psn-*`: H4's helper hop, `& "<root>/scripts/<name>-store.exe" hook <Event>`, with
  Windows PowerShell standing in for the helper), `shps-*`, the mod's `$.process.run` (`mod-*`),
  and a Bash-tool call under Git Bash (`bashtool-*`, `bash-tool` session, git-bash variant, only
  with the opt-in and if the tester's permission rules allow its command). The PowerShell logger's
  `parent0` line is its own command line whole, as Claude Code built it: for the exec form it
  shows how each argument was quoted (the last one, `#quoting ...`, holds a blank, a `"`,
  non-ASCII letters and a trailing `\`).
- **Bytes to compare (W-HOOK-2):** the `forms` session's folder ends in U+00E9 and U+4E2D, so its
  hooks' payloads carry them in `cwd` and `transcript_path`: as sent, UTF-8 `c3 a9` and `e4 b8 ad`
  (with JSON's doubled backslashes around them). In a `.stdin` file, those bytes = passed on
  unchanged; `e9` = re-encoded to the ANSI code page (1252 on this PC, which has no U+4E2D: `3f`,
  `?`); `82` = the OEM code page (437). Compare `ps` (read in the form's own process) with `psn`
  (what a native child gets from Windows PowerShell 5.1). The mod sends each call's label, a
  blank and the same two letters (`20 c3 a9 e4 b8 ad` at the end, as sent). If a helper's reply
  holds non-ASCII, Windows PowerShell 5.1 decodes a native program's stdout with the console
  code page (437 here) [I: not checked here].
- **Path spellings (W-PATH-1, W-PATH-4, W-MOD-3; FX-25's "no `/c/` spellings", final):** the
  kit's masker turns every spelling of the profile path (with `\`, with `/`, or MSYS's `/c/...`)
  into one token, so read `shape_<name>` beside each of HOME, USERPROFILE, TEMP, TMP (and TMPDIR
  in sh) and the plugin-root and project-dir variables: each letter `A` or `a`, each digit `9`,
  any other non-ASCII character `u` (each byte, in sh), the rest as it is (`A:\Aaaaa\aaaaaa`,
  `A:/Aaaaa/aaaaaa`, `/a/Aaaaa/aaaaaa`); and `same_<name>`, against USERPROFILE: `yes`,
  `case-only`, `slashes` (`/` for `\`, any case) or `no`. The mod sends the same for its root,
  HOME and USERPROFILE (`shape_root=`, `shape_HOME=`, `shape_USERPROFILE=`, `same_HOME=`).
- **Result:** **proved** for the logged fields; **open**: the `bashtool` row (the `bash-tool` session did not run) (the earlier probe run, its `probes/<variant>/` folders). exec: the root is replaced in `args` with backslashes; `parent0` shows MSVC quoting of the last argument (`\"`, a trailing `\\`); no HOME line; USERPROFILE `A:\...`; TEMP and TMP the kit's temp root (`C:\winkit\w\t`). ps and psn: `argv3` is the literal `root_arg=${env:CLAUDE_PLUGIN_ROOT}`, kept by its single quotes; a double-quoted `$env:` expands. sh: a `/c/...` cwd, `/tmp`, an `/a/...` HOME. shps: HOME = USERPROFILE, the Windows TEMP, the root and project dir as `C:/...`. mod: `HOME=<unset>`, `shape_root=A:\...`. no-git-bash: the same, but exec, ps, psn and the mod's PowerShell children have no Git entry on PATH while the shell form still puts Git's folders first, and the mod's bare `bash.exe` is refused (P-W5). stdin (W-HOOK-2): read as raw UTF-8 in every form; all 59 `.stdin` files (30 + 29) are valid UTF-8 with no `3f`, every forms and mod file holds `c3 a9 e4 b8 ad` once, and ps and psn are byte-identical, so the bytes are passed on unchanged. "No `/c/` reaches a native helper" holds for the logged values only (PWD, TMPDIR, `_` and EXEPATH were logged by name only). **The later run:** the same fields in both variants; the `bashtool` row is still open (no `bash-tool` session, `git-bash/facts.txt:63`).

## P-W4: start time per form [route]

- **How:** each PowerShell logger's `startup_ms` (process start to the script's first line) for
  each event; the sh logger's `t_body`, with its own `/proc` stat line (`proc_stat`, start time
  in clock ticks since boot) and the boot time (`proc_btime`). Claude Code runs an event's hooks
  together, so most samples start beside others: per `allow.json`'s `hooks_plan`, the exec
  session's SessionStart starts 7 Windows PowerShell processes while the mod starts its 7, its
  UserPromptSubmit 4; the forms session's SessionStart 4 and UserPromptSubmit 6 (`t_process`
  shows how they overlap). **Solo samples:** `exec-exe` on Stop and SessionEnd (exec session), `ps`
  on Stop and `sh` on SessionEnd (forms session), `tool-exe` on PreToolUse and PostToolUse
  (bash-tool session). No sample is a first run after install: the kit has started Windows
  PowerShell before (run.ps1, run-probes.ps1, the earlier steps), and that first run is not
  reproducible in a kit run. The kit's own unsigned programs, when the kit carries them in
  `kit\bin` (`tools/windows-kit --build --bin`; none before R0b/RW): `facts.txt`
  `pw4_<file>_run0` (the first run with Defender on) to `_run3`; `kit_bin_path` is where the
  script looked; `kit_store` is the `<name>-store.exe` it looked for, the plugin's name read from
  the snapshot's `brand.json` (`kit_brand` says why when that file is unread).
- **Result:** **likely** (the earlier probe run, its `probes/<variant>/` folders). Windows PowerShell `-File` solo (the mod): 116-125 ms to the script's first line; `-Command` with the probe preamble, solo (`exec-exe` on Stop and SessionEnd, `ps` on Stop): 153-186 ms; 6-7 hooks together 183-210 ms, 4 together 162-169 ms; the psn chain 266-313 ms; the shps chain 161-186 ms. `store-windows-amd64.exe`: 12-15 ms a run (exit 64, its own usage exit); the arm64 build is refused on this x64 PC. The sh times carry a boot-time rounding error of about 0.48-0.53 s (corrected, about 0-67 ms). Missing: the `tool-exe` samples (no `bash-tool` session). The preamble's work and `-Command` itself cannot be told apart. These are a fast PC's floor with antivirus, Smart App Control and Mark of the Web off, and no sample was a first run. **The later run:** `store-windows-amd64.exe` took 16, 16, 16 and 16 ms in git-bash (`git-bash/facts.txt:32-35`) and 32, 11, 16 and 0 ms in no-git-bash (`no-git-bash/facts.txt:32-35`), exit 64 each; at PowerShell's tick of about 16 ms that bounds a run at about 0-32 ms and does not show one under a tick. The arm64 build was refused again; still no `tool-exe` samples.

## P-W5: can `$.process.run` start an `.exe` with and without its extension? [route]

- **How:** `exec` session, the probe mod at session.start: `$.process.run` of Windows PowerShell's
  path with no extension (`mod-noext`), with `.exe` (`mod-exe`), the bare name (`mod-bare`), H2's
  layout in `work-exec/sib` with no extension (`mod-sib`) and with `.exe` (`mod-sibexe`),
  `[bash.exe, log-hook.sh]` (`mod-bash`, a PATH lookup) and Git Bash by its full path
  (`mod-gitbash`: `CLAUDE_CODE_GIT_BASH_PATH`, else `C:/Program Files/Git/bin/bash.exe`, W-MOD-1's
  fallback; in no-git-bash this is the form that can still find Git Bash). Each carries `root=`
  (`$.plugin.root`), `OS=` (`$.env.get('OS')`), `HOME=`, `USERPROFILE=`, `SystemRoot=`,
  `gitbash=` and the shape lines (P-W3) as arguments; each call's stdin is its label and two
  non-ASCII letters. Two more calls name the program a bare `bash.exe` starts:
  `mod-bashid` (`bash.exe --version`: Git for Windows' bash prints `x86_64-pc-msys`, a Linux
  bash behind WSL's `WindowsApps\bash.exe` launcher prints `linux-gnu`, or the launcher's own
  message) and `mod-where` (`where.exe bash.exe`: every bash.exe on PATH, in order); every call's
  result line in `mod-results` carries the start of its stdout and stderr (`out:`, `err:`; the later run's no-git-bash `mod-bash` ended with exit 127 and left no other trace).
- **Answer in:** `hooks/mod-loaded-*` (written with `$.fs.write` first: the mod loaded even if no
  form started), `hooks/mod-*` files, and `hooks/mod-results-*` (each call's exit code or
  rejection text, written with `$.fs.write` and again by the first form that started).
- **Result:** **proved** for start, exits, command-line shapes, stdin and the rejection; **likely** only: which image the extensionless sib form ran (the earlier probe run, its `probes/<variant>/` folders). git-bash: all 7 forms `exit:0`; a path stays as written, and the bare name was rewritten to an absolute `C:\Windows\...\powershell.exe`; `mod-bash` ran Git's `usr/bin/bash` directly (MSYS_NT, MSYSTEM unset) and `mod-gitbash` Git's `bin\bash.exe` wrapper (MINGW64): one install, two entry points. no-git-bash: the 5 PowerShell forms and `mod-gitbash` ran; `mod-bash` was rejected: `HooksError: winprobe-exec: $.process.run(bash.exe) failed to start: ENOENT: Command 'bash.exe' not found or is in an unsafe location (current directory)`. `CLAUDE_CODE_GIT_BASH_PATH` was unset. The calls run one after another (about 8.0 s and 5.3 s of mod time at session.start). Not tested: the current-folder rule for bare names (`work-exec` held no `bash.exe`). **The later run:** git-bash the same. no-git-bash: `mod-bash` ended `exit:127` and wrote no record (`no-git-bash/hooks/mod-results-1794445451826.txt:16`) where the earlier run had the ENOENT rejection: WSL's launcher `WindowsApps\bash.exe` was on the PC's PATH this time (`no-git-bash/facts.txt:14`), so the bare name found it, and it exited 127 [I: the launcher, not Git Bash]. A bare `bash.exe` in `$.process.run` takes whatever PATH holds (W-MOD-1).

## P-W6: the real parent chain per hook form and for the mod [route]

- **How:** the PowerShell logger's `parent0`..`parentN` lines (pid, name, creation time, image
  (`exe=`) and command line from Win32_Process; the walk stops at a parent
  created after its child, `parentN=<pid> reused <name> created=<time>`: the later run's
  `exec-sib-SessionStart-28528.txt:106-107` walked from cmd.exe on into a newer conhost.exe that
  had taken an ended process's pid, and back to the hook itself; the logger's `children=` and
  `own_conhost=` lines say whether Windows gave the hook a console of its own; `shps-*` gives the shell form's Windows chain, and `psn-*`
  the last hop of H4's chain, claude.exe -> powershell.exe -> the native child); the sh logger's
  MSYS chain with each process's Windows pid, and its parent's and grandparent's Windows pids.
- **Result:** **proved** for every chain a PowerShell logger walked; **likely** only: the Windows parents of the sh logger and of `mod-bash` and `mod-gitbash` (the earlier probe run, its `probes/<variant>/` folders). exec, ps and the mod's PowerShell forms: claude.exe is the direct parent. psn: claude.exe -> `powershell -Command` -> `powershell -File` (+148-166 ms). shps: claude.exe -> `Git\bin\bash.exe` -> `Git\usr\bin\bash.exe` -> powershell.exe. The sh logger: `msys_ppid=1`, no Windows parent. The same shapes in both variants (`mod-bash` fails in no-git-bash). So a chain walk must allow 1, 2 or 3 hops, and MSYS `$$` and `$PPID` are no use for it. `CLAUDE_PID` is in the hook forms' environment by name (its value was not logged) and absent from the mod's processes. **The later run:** the same shapes. New: past the `cmd.exe` that started the kit, the walk followed a reused pid, a `conhost.exe` created after its child, and looped back to the hook (`git-bash/hooks/exec-sib-SessionStart-28528.txt:105-107`: `cmd.exe` has as "parent" a `conhost.exe` created about 1 h 43 min after it, whose parent is the hook's own `powershell.exe`), so a hop to a process created after its child is no parent (a probe-logger fault; the current logger stops there). That conhost also shows that a hook's PowerShell got its own `conhost.exe` [I] (2.6 ms after it; the current logger checks the console).

## P-W7: MSYS Perl flock against native LockFileEx; MSYS `$$`; `ps -o lstart` [route]

- **How:** git-bash variant, no session. `pw7/pids.txt`: bash's `$$` and `/proc/$$/winpid`, perl's
  the same, against `facts.txt` `pw7_start_process_pid` (the Windows pid Start-Process gave bash);
  `ps -o lstart=` in two spellings and `ps -W`, with exit codes. Locks (`facts.txt` `pw7_*`), the
  native side being .NET's `FileStream.Lock` (LockFile: exclusive, failing at once) on the byte at
  2^62 that W-LOCK-1 names and on byte 0: (a) native held, Perl's `flock(LOCK_EX|LOCK_NB)` tries;
  (b) Perl holds `flock` for 8 s, the native lock tries; (c) Perl against Perl and (d) native
  against native, the controls. A refused native lock is noted with its message and HRESULTs
  (`hresult 0x...`, `inner 0x...`; `0x80070021` is ERROR_LOCK_VIOLATION), for W-LOCK-1's split.
- **Result:** **proved** for git-bash; not run in no-git-bash, by design (the earlier probe run, its `probes/<variant>/` folders). `$$` is the MSYS pid, not the Windows pid, for bash and for perl alike (Start-Process returned the Windows pid). `ps -o lstart=` exits 1 in both spellings (`unknown option -- o`); `ps -W` exits 0 with WINPID and a dateless STIME. Locks: native held, Perl's `flock` got the lock, at 2^62 and at byte 0; Perl held, the native lock got it at both; Perl against Perl blocked (EAGAIN); native against native refused (hresult 0x80131501, inner 0x80070021, ERROR_LOCK_VIOLATION). So MSYS Perl's `flock` and native byte-range locks do not keep each other out (W-LOCK-1). The Perl tested is Git for Windows' own. Gaps: native against native ran as two handles in one PowerShell process, at 2^62 only; the native side is .NET's `FileStream.Lock`, so LockFileEx is covered by inference. **The later run:** the same in git-bash (`git-bash/facts.txt:50-61`): Perl's `flock` got the lock against a native hold at 2^62 and at byte 0 and the reverse, Perl against Perl blocked, native against native refused (inner 0x80070021); `ps -o lstart=` exits 1 (`:51`).

## P-W8: where Claude Code on Windows writes background-task output files [route]

- **How:** `bash-tool` session (git-bash variant, opt-in): the first Bash-tool call,
  `echo winprobe-pw8` with `run_in_background`. `pw8.txt` lists what appeared or changed under
  `TEMP` during the session (8 path parts deep; the macOS task-output file sits 5 deep): time,
  size and full path only for an entry whose path holds `winprobe` or whose text (under 64 KiB)
  holds the marker (at most 100; the background task's output file), and a count per top-level
  folder for every other entry, with no name below it. The session's reply names the output file
  the tool's result gave, and `transcript-bash-tool.jsonl` keeps the tool result itself.
- **Limit:** only with `PROBE_BASH_TOOL=yes`, and only if the tester's permission rules let
  `echo winprobe-pw8` run (as a read-only command it may run unasked [I: not checked]).
- **Result:** **open**: not answered (the earlier probe run, its `probes/<variant>/` folders). The `bash-tool` session did not run: in git-bash it was planned and then dropped (`bash_tool=NOT RUN: no opt-in (PROBE_BASH_TOOL=yes)`), in no-git-bash it is not planned by design. No `pw8.txt`, `session-bash-tool.txt` or `transcript-bash-tool.jsonl`. A rerun needs `PROBE_BASH_TOOL=yes`, an allow rule for the bashtool call and the tester's go-ahead (tokens); the same session feeds P-W3's bashtool row and P-W4's `tool-exe` samples. **The later run:** still open: no opt-in again (`git-bash/facts.txt:63`).

## P-W9: how Claude Code ends a hook that times out [route]

- **How:** UserPromptSubmit carries hold entries (timeout 5 s, hold 120 s): `exec-hold` (exec
  form), `sh-hold` and `ps-hold` (`forms` session). Each logger writes its pid and starts a child
  (`ping.exe`, or `sleep` under sh) that holds none of the hook's pipes, then writes a `tick` line
  each second. `pw9.txt`: right after each session, each pid alive or not, and for a live one its
  Windows parent's pid, whether that parent is alive and its name (for `sh-hold`, the logger's
  parent is the Git Bash process Claude Code started, which the logger cannot see from MSYS);
  the last `tick` says when a logger was ended, and a logger file with no `hold_end` line was
  ended before its hold was up. A logger gone with its child alive = the pid alone was ended;
  both gone = the tree; for `sh-hold`, a live logger whose parent is gone = Claude Code ended
  the process it started and nothing below it. `facts.txt` `pw9_still_alive_at_end`: what still
  ran after the bounded wait. Only this run's files in `TEMP\winprobe-hooks` are read.
- **SessionEnd timing (an open item of the later run):** a Git Bash shell-form SessionEnd
  hook is cut off far inside its 30 s timeout (both runs, 4 of 4 sessions: its record
  stops in the head), while an exec-form PowerShell SessionEnd completes. Two entries, timeout
  30 s, run the loggers with `t8`: a short head, then a `tick` line every 0.5 s for 8 s and
  `timed_end`: `sh-end` (shell form, `forms` session) and `exec-end` (exec form, Windows
  PowerShell, `exec` session). `facts.txt`'s `session_<id>_end` is when claude.exe returned. The
  last tick against the logger's start (`t_body`, and `t_process` for PowerShell) and against the
  session's end tells the two readings apart: ticks that stop at about the same time after the
  hook's start in every session, well before claude.exe ends, = a cap from spawn; ticks that run
  until about the session's end = a cancel at exit; `timed_end` written = no cut within 8 s.
  Not run on Windows yet.
- **Result:** **proved** for what was seen; **open**: whether the ping children died at the timeout or at claude.exe's exit, the kill method, and what the `sh-hold` logger's dead parent was (the earlier probe run, its `probes/<variant>/` folders). `exec-hold` and `ps-hold`: last tick 4, no `hold_end`; each logger ended about 4.3-5.3 s after it started, and their ping children were gone after the session. `sh-hold`: last tick 3; the logger dead, its `sleep` alive with its Windows parent dead, so an MSYS grandchild of a shell-form hook outlived claude.exe; it ended on its own within the 150 s wait (`pw9_still_alive_at_end=` empty). The same in both variants. A timed-out hook is ended at about its timeout; the records do not show how. **The later run:** the same (`git-bash/pw9.txt:2-9`; `exec-hold` and `ps-hold` last tick 4, `git-bash/hooks/exec-hold-UserPromptSubmit-18584.txt:102`; `pw9_still_alive_at_end=` empty, `git-bash/facts.txt:72`). The ping children died and the MSYS `sleep` with its parent gone lived, which fits a kill that follows Windows parent links rather than a kill-on-close Job Object [I]. Also: the shell-form `sh` SessionEnd entry was cancelled in both variants (`session-forms.txt:2`, `Hook cancelled`), its record stopping at line 46 (`git-bash/hooks/sh-SessionEnd-22872.txt`, `no-git-bash/hooks/sh-SessionEnd-23693.txt`) where a whole run of the same logger writes 51 lines in 1.77 s (`git-bash/hooks/sh-SessionStart-22349.txt:4`, `:51`), while claude.exe stayed up 3.0-4.2 s after the hook's body began: far inside its 30 s timeout, in 4 of 4 sessions over both runs, and an exec-form PowerShell SessionEnd entry finished. Whether that is a SessionEnd cap from the hook's start or a cancel at claude.exe's exit is open; the current `exec-end` and `sh-end` entries time it.

## P-W10: Smart App Control and Defender with the unsigned helper [route]

- **How:** `facts.txt`: `pw10_sac_state` (0 off, 1 on, 2 evaluation; the PC's current state, not a
  fresh install's), `pw10_defender_*`, `pw10_av_*` (every antivirus product Windows Security
  Center lists, with its productState; which one, if any, would scan the helper), and for each
  program in `kit\bin`: `pw10_motw_<file>` (Mark of the Web) and whether its runs ended with an
  error (`pw4_<file>_run*`).
- **Limit:** the kit carries no unsigned program of its own before R0b/RW, so until then this
  probe gives the PC's state alone.
- **Result:** the PC's state only: **proved** for the state as read and for 8 of 8 amd64 starts; **likely** only: that nothing scans the helper; **open**: the question itself (the earlier probe run, its `probes/<variant>/` folders). Smart App Control 0 (off, by the runbook's unchecked reading), Defender not running (AntivirusEnabled and RealTimeProtection False), `pw10_av_count=0`, Mark of the Web False for both store programs; `store-windows-amd64.exe` ran 4 of 4 in each variant (exit 64, its own usage exit); the arm64 build failed `not a valid application for this OS platform` (the wrong architecture). No run0 was a first run (the main run had already started the amd64 helper from the same kit). Not read: WDAC or AppLocker, SmartScreen, security software Windows Security Center does not list. A PC with Smart App Control on, real-time protection on, a fresh kit with the stubs and `<name>-store.exe`, and one copy tagged with Mark of the Web still needs a run. **The later run:** the same state in both variants (`git-bash/facts.txt:19-25`, `no-git-bash/facts.txt:19-25`; Mark of the Web False for both store programs, `:31`, `:36`); `store-windows-amd64.exe` ran 4 of 4 in each variant (exit 64, `:32-35`).
