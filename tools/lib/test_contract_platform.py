"""Tests of tools/contract-platform (the Windows contract): the branch passes with its pending ids listed, --write
is a no-op on it, --strict passes on it (no id R0a owes is pending), fails on a planted id R0a owes
and accepts those of a later round, each item's plan_test, rule and Windows facts (with their tags)
are pinned here, and each planted fault in a temp copy of the parts the check reads makes --check
exit 1 with its line."""
import importlib.machinery, importlib.util, io, json, os, re, shutil, sys, tempfile, unittest

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TOOL = os.path.join(REPO, "tools", "contract-platform")
with open(os.path.join(REPO, "plugin", ".claude-plugin", "plugin.json"), encoding="utf-8") as _f:
    OWN_VERSION = json.load(_f)["version"]   # the plugin's own version: a citation of it is no other version's
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import contract_cite  # noqa: E402
PARTS = ("tests/contract/platform.json", "tests/contract/platform.schema.json", "tests/scenarios", "tests/vectors",
         "plugin/helper", "plugin/hooks/lib", "src", ".gitattributes", "tests/fixtures/.gitattributes", "tools/check",
         "tools/gates", "tests/helper/run.pl", "tests/helper/cases/core/AT-TS-03-core-stamp",
         "plugin/.claude-plugin/plugin.json", "brand.json")
# The base text's `Test:` lines (the base text is not in the tree, so the tool cannot
# read it): backticks and the final period dropped, a second sentence joined with "; ", arrows
# written ->. W-LOCK-4 and W-PROC-4 hold the lines as re-decided at integration (R0b ports
# no subcommand). W-PROC-4's ends as the base text's line reads once the later spec updates are applied
# (the executable clause, then the child environment); they go in together. Every other item has no `Test:` line in the base text, so its plan_test is null.
PLAN_TESTS = {
    "W-LOCK-1": "a second process reads the record while the first holds the lock; contention between 2 and 8 callers",
    "W-LOCK-2": "N writers × M rows give no torn or merged rows",
    "W-LOCK-3": "TerminateProcess on a holder; a contender takes over within wait_ms or gets lock-timeout; record the "
                "delay distribution",
    "W-LOCK-4": "rule (c) against a Perl record, native helper alone: in R0b through the native lock test surface with a fixture record, and from R2 (slice B ports save-copy) end to end with scenario w-lock-4-native-meets-perl-record (tools/helper-replay --scenarios --helper cmd=<the .exe> --helper-kind native); the rest in RW: the two killed-holder scenarios need a live MSYS Perl beside the native helper, the reverse needs the R1 Perl rule, and foreign-age waits on RW's review of the age rule",
    "W-PROC-1": "vectors (creation time to string) in 3 time zones with DST edges, and the round trip through lstart_epoch",
    "W-PROC-2": "P-W6 logs the real chain for each hook form (claude.exe -> bash.exe -> sh -> helper; claude.exe -> "
                "powershell.exe -> helper; claude.exe -> helper), which becomes test vectors",
    "W-PROC-4": "in R0b through the native process test surface (__test proc_run: a timeout kills the job, and a kill of store __test proc_run running a slow child leaves no child; on Windows through the R0b __test kit step on the PC); from R2 (slice B ports save-copy and checkpoint), scenarios slow-child-term and checkpoint-queue-term, on Windows once the Windows sleeper stub exists; the executable clause through tests/vectors/w_proc_4.jsonl; the child environment through __test proc_run's planted-name line on Windows",
    "W-PROC-5": "compare with hostname.exe",
    "W-PATH-1": "vectors from C:\\x, c:/x, \\\\?\\C:\\x, \\\\srv\\share\\x, and /c/x, kept as given (W-PATH-2 reads no MSYS /c/: decided)",
    "W-PATH-3": "C:/Users/X/.claude against c:/users/x/.CLAUDE/x",
    "W-PATH-6": "a 300-character path",
    "W-FS-1": "icacls output on the route for a fresh root inside and outside the profile",
    "W-FS-2": "replace while a reader holds the file open",
    "W-FS-3": "on NTFS, and on a FAT-formatted virtual disk on the route",
    "W-FS-4": "a junction under the handoff root is refused where a symlink is refused today",
    "W-FS-5": "vectors",
    "W-MOD-1": "U-layer cases with fake env for 6 platform cases; the macOS and Linux argv stay byte-identical to "
               "launcherPath",
    "W-TIME": "the 3 zones plus DST edges on the route",
    "W-ENC": "non-ASCII and emoji argv; a non-ASCII hook payload",
}
# Each item's rule and its Windows facts with their evidence tags, pinned so that a changed rule or a
# fact re-tagged (say as M, measured) fails here and not only in review: RW relies on the contract
# in place of the base text. The rules are the base text's rule lines as condensed here; RULE_OWN names the items
# whose rule holds text of this file's own (each says which in origin.rule): W-LOCK-1's failure
# split, W-LOCK-2's blocking append and W-PROC-4's exit codes are decided in this file.
# A deliberate change edits the contract and this copy together.
PLAN_RULES = {
    "W-LOCK-1": "lock one byte at a fixed offset far past any record (for example 2^62), with fail-immediately and the "
                "same polling; open with read, write and delete sharing, so other processes can still read the record "
                "and rename or delete files. A failed lock call means held only when another process holds the byte: "
                "keep polling up to wait_ms, then lock-timeout; any other failure switches to records-only mode, where "
                "the record loop alone keeps callers apart, as lock.pm:281 does today",
    "W-LOCK-2": "open for read+append, lock as in W-LOCK-1 except that the lock call blocks with no timeout "
                "(LockFileEx without LOCKFILE_FAIL_IMMEDIATELY), as flock does today, and the row is written without "
                "the lock when locking fails, as util.pm:493-495 does; one write per row",
    "W-LOCK-3": "keep the pid plus start-time stale check on the record; never assume immediate release",
    "W-LOCK-4": "(a) Windows routing is all-or-nothing, never per slice. (b) Each native Windows record carries "
                "\"impl\":\"native-win\"; a Perl change, shipped with R1 through the ledger and so at least one "
                "release before RW flips routing, makes Perl never break a record that carries it. (c) The native "
                "helper treats a record without impl on Windows as cannot-check, as it treats another host's record "
                "today: it waits, then gives lock-timeout; a record whose own ts is older than 15 minutes is stale, "
                "reason foreign-age. The age rule reads the record's ts, not a file time (AT-ST-06 holds), and needs "
                "the security and correctness review in RW",
    "W-PROC-1": "format it in the same shape (%a %b %e %H:%M:%S %Y, C locale, local time, collapsed spaces), so every "
                "consumer and the mod, which treats pid_lstart as an opaque string, keep one format; collisions need "
                "the same pid reused within the same second, as on unix",
    "W-PROC-2": "match claude.exe and the versions path with either separator",
    "W-PROC-3": "OpenProcess with limited query rights, plus the exit code still active, plus the start-time "
                "comparison; access denied counts as alive (as EPERM does today)",
    "W-PROC-4": "each run child goes into a Job Object with kill-on-close, created suspended, assigned, then resumed; "
                "a timeout kills the job; the console events give these exit codes: while util::run (lib/util.pm) waits on a child, "
                "Ctrl-C, Ctrl-Break and close all give 143, as TERM, HUP and INT do there on unix; in wait, Ctrl-C "
                "gives 130 as INT does today, and Ctrl-Break or close 143 (the base text's choice: today's wait has no HUP "
                "handler); anywhere else, Ctrl-C gives 130 and Ctrl-Break or close 143, as death by INT or TERM reads "
                "on unix; a console shutdown counts as Ctrl-Break (143), and a logoff is left to the system's default "
                "handler (it reaches only services and does not say which user logs off); each util::run child also "
                "starts in a console process group of its own (CREATE_NEW_PROCESS_GROUP, as setpgrp), and a "
                "console-wide event (keyboard Ctrl-Break, close) that ends the child first still gives 143 while "
                "util::run waits; when the helper itself is killed, the closed job handle kills its children; skills::util::run, "
                "the skills' own run routine, counts as anywhere else: on Windows its child goes into a Job Object too, "
                "and on unix the native helper keeps today's run there, with no process group and no handler; "
                "on Windows every child the helper starts, whatever routine starts it (util::run's, queue_cmd's "
                "included, skills::util::run's and watch::export's _run_capture, which runs git remote -v and "
                "hostname -s), starts with NoDefaultCurrentDirectoryInExePath=1 in its environment, whatever the "
                "helper's own environment holds or a caller gives for that name (in any letter case) in the routine's "
                "env option, and with the cwd it has today, so neither the child nor a program it "
                "starts, where that program reads the variable when it looks up a bare name (above all cmd.exe running "
                "a .bat or .cmd queue_cmd), takes a program it names by a bare name from the current folder, which is "
                "the project folder: a powershell.exe, bash.exe or .bat file a repository planted there does not run in "
                "place of the one on PATH; "
                "a program the helper starts from a configured path (queue_cmd) is executable on Windows only when "
                "the path, after ~ expansion, is absolute as W-PATH-3 reads it (X:/ or //, the verbatim forms "
                "included) and names a regular file whose last extension, in any letter case, is .exe or .com "
                "(started directly) or .bat or .cmd (started through cmd.exe with the runtime's batch-argument "
                "quoting, and a % in the script's own path protected as that quoting protects one in an argument, "
                "so cmd.exe expands no variable in the path and starts the file that was checked); a relative path, a bare name, a drive-relative path (C:queue.exe) and a rooted path with "
                "no drive are not executable (not-executable), whatever the cwd or PATH holds, so neither the "
                "project folder nor a PATH folder picks the program; no extension is added and nothing is searched: "
                "the file checked is the file started, never <path>.exe beside it or a file of that name on PATH; "
                "an argument the batch quoting refuses (a CR or LF) ends that call as a start that failed, as "
                "util::run's exit 127 for a failed exec, with nothing started and no quoting of the helper's own; "
                "any other file is not executable (not-executable), whatever its content (#!, MZ) or PATHEXT says; "
                "on unix it stays a regular file with execute permission for the caller (queue.pm -f and -x)",
    "W-PROC-5": "the computer name as hostname.exe prints it",
    "W-PATH-1": "absolute Windows paths are written with forward slashes and an upper-case drive letter "
                "(C:/work/proj/handoffs), never with a \\\\?\\ prefix; UNC paths are written as //server/share/...; "
                "this applies to stdout, records, rows and every model-visible string",
    "W-PATH-2": "accept all of the W-PATH-1 forms, plus relative paths against the call's cwd; P-W3 records what "
                "arrives through each route (hook, mod, Bash tool)",
    "W-PATH-3": "absolute means /... on unix, and X:/... or //... on Windows after W-PATH-1; prefix checks (unsafe "
                "roots, inside-repo, private-path classes) compare case-insensitively on Windows",
    "W-PATH-4": "Windows home = HOME if set and not empty (normalised), else USERPROFILE, as the mod's windowsHome "
                "does (plugin/hooks/lib/platform.ts:88-91) and tests/contract/env.json's HOME notes say; the account "
                "home for settings = the profile folder from the OS, not an environment variable, keeping today's "
                "intent; the mod follows the same rule (W-MOD-3)",
    "W-PATH-5": "the base of the task output files on Windows follows P-W8's answer",
    "W-PATH-6": "paths over 260 characters must work: use the runtime's long-path support or \\\\?\\ internally, never "
                "in output",
    "W-PATH-7": "Windows equivalents change the spec, which is model-visible and under F-c; handled with W-TEXT",
    "W-FS-1": "once per root, check that the effective ACL of .watch and the evidence folders gives nothing to "
              "Everyone, Users or Authenticated Users; if it does, set an inheritable owner-only ACL and write one "
              "row. Security-relevant (evidence copies hold redacted session data): it gets the security review in RW",
    "W-FS-2": "replace with MoveFileEx(REPLACE_EXISTING) or the POSIX-semantics rename; retry on a sharing violation "
              "for up to 500 ms; readers open with delete sharing",
    "W-FS-3": "keep each site's existing fallback when the link fails",
    "W-FS-4": "the link checks behind the 46 lstat/-l sites treat both symlinks and junctions (reparse points) as links",
    "W-FS-5": "every site that builds a file name from user data (ticket, branch, lane, bucket, handoff stem) escapes "
              "these on Windows only, using a reversible percent form (%3A), so unix names do not change",
    "W-FS-6": "the helper writes LF only; CRLF inputs (handoff files edited on Windows) behave as the Perl helper does "
              "with the CRLF fixtures; add *.exe binary to .gitattributes",
    "W-FS-7": "/dev/null and /dev/urandom become NUL and the OS random source; getpwuid becomes the account name from "
              "the OS",
    "W-HOOK-1": "exit 0 and empty stderr on every event, whatever the helper does; covered by the shim (Git Bash) or "
                "the Windows entry",
    "W-HOOK-2": "stdin payload bytes reach the helper unchanged, including non-ASCII and payloads up to the largest "
                "seen in recordings; a PowerShell form must not pipe the payload",
    "W-HOOK-3": "start-up within each hook's budget; on the route, measure cold start (first run after install, with "
                "Defender) and warm start for each form, PowerShell's own start included",
    "W-HOOK-4": "no form may run twice on any platform",
    "W-HOOK-5": "the helper accepts it (W-PATH-2)",
    "W-MOD-1": "unix unchanged; Windows: [<root>/scripts/<name>-store.exe, ...] once P-W5 shows $.process.run starts "
               "it, else [bash.exe, <shim>, ...] when Git Bash is found (CLAUDE_CODE_GIT_BASH_PATH, then the default "
               "install path), else the existing helper-missing path; Windows is detected from $.env.get('OS') === "
               "'Windows_NT' or a drive-letter $.plugin.root",
    "W-MOD-2": "accept the W-PATH-1 Windows form too",
    "W-MOD-3": "W-PATH-4 (HOME when set and not empty, else USERPROFILE), with the ~ prefix compared "
               "case-insensitively on Windows",
    "W-TEXT": "a Windows form such as & \"<root>/scripts/<name>-store.exe\" ..., plus a way for the text to say which "
              "form to use for the tool the model has; W-PATH-7's path patterns belong to the same change. Until the "
              "timing call, Windows without Git Bash gets working hooks and mod calls after RW, but skill "
              "commands that work only through the Bash tool",
    "W-TIME": "the native helper honours an IANA TZ on every OS, with time-zone data built in on Windows; otherwise it "
              "uses the OS zone",
    "W-ENC": "Windows: argv and the environment are read as OS strings and converted to UTF-8 lossily, a lone "
             "surrogate becoming U+FFFD; no argument or variable ever makes the helper fail; stdout is written as "
             "bytes: no CRLF translation, no console code page. unix: argv and environment values are bytes and are "
             "never converted lossily, per parser as tests/contract/cli.json gives it: a getopt-parser subcommand "
             "decodes an argument as UTF-8 where it is valid (laxly, as Perl's decoder is) and keeps its bytes where "
             "it is not (cli.json's parser getopt decode fact); an args-, event- or manual-parser subcommand keeps "
             "every argument as its bytes, with no decode (cli.json gives parser args no decode fact), as the Perl "
             "helper does today; a path from the environment (HOME, TMPDIR, STORE_*) is used as the bytes it is",
    "W-DIST": "targets windows-amd64 and windows-arm64 (store-windows-<arch>.exe), plus the Windows entry "
              "scripts/<name>-store.exe",
}
PLAN_WINDOWS = {
    "W-LOCK-1": [
        ("LockFileEx locks byte ranges, and the lock is mandatory: a range locked by one process cannot be read by "
         "another", "D"),
    ],
    "W-LOCK-2": [
        ("Rust's lock fails on a handle opened for append only", "D"),
    ],
    "W-LOCK-3": [
        ("Windows releases a dead holder's locks, but the delay depends upon available system resources (Microsoft's "
         "LockFileEx documentation, quoted from memory, not re-checked)", "D"),
    ],
    "W-LOCK-4": [
        ("under Git Bash the Perl helper's flock is the MSYS runtime's emulation, which probably does not see "
         "LockFileEx locks, and the other way round", "I"),
        ("MSYS $$ is an MSYS pid, not the Windows pid", "I"),
        ("MSYS ps probably has no -o lstart, so the Perl helper writes no start time there", "I"),
        ("after a plugin update an older session can keep running the old version for up to 14 days of cache life, so "
         "an old Perl and a new native helper can overlap", "I"),
    ],
    "W-PROC-1": [
        ("GetProcessTimes gives the creation time in 100 ns UTC units", "D"),
    ],
    "W-PROC-2": [
        ("the parent walk uses a Toolhelp32 snapshot; a parent pid can be stale, because Windows reuses pids, so each "
         "parent must have been created before its child", "D"),
    ],
    "W-PROC-3": [],
    "W-PROC-4": [
        ("there are no process groups and no TERM or HUP; console Ctrl-C and Ctrl-Break events exist", "none"),
        ("a process killed from outside gets no handler, and the mod sees a killed child read as an exit code", "none"),
        ("how Claude Code kills a hook on timeout on Windows", "U"),
    ],
    "W-PROC-5": [],
    "W-PATH-1": [
        ("forward slashes with a drive letter is the form Claude Code uses for ${CLAUDE_PLUGIN_ROOT} in hooks", "D"),
        ("Bash, PowerShell and native programs accept that form", "D"),
    ],
    "W-PATH-2": [
        ("Git Bash's MSYS layer rewrites arguments that look like paths when it starts a native program", "D"),
    ],
    "W-PATH-3": [
        ("NTFS is case-insensitive by default", "none"),
    ],
    "W-PATH-4": [],
    "W-PATH-5": [
        ("Claude Code saves temporary files under %TEMP% on Windows", "D"),
        ("where task output files land on Windows", "U"),
    ],
    "W-PATH-6": [],
    "W-PATH-7": [],
    "W-FS-1": [
        ("modes mean nothing there; access comes from ACLs", "none"),
        ("files under the user profile normally inherit an ACL for the owner, SYSTEM and Administrators only", "D"),
    ],
    "W-FS-2": [
        ("renaming over a file fails while another process has it open without delete sharing", "D"),
        ("Go's os.Rename uses MoveFileEx(REPLACE_EXISTING)", "D"),
        ("a POSIX-semantics rename exists on Windows 10 1607+ NTFS", "D"),
    ],
    "W-FS-3": [
        ("NTFS supports hard links within one volume; FAT, exFAT and some network shares do not", "D"),
    ],
    "W-FS-4": [
        ("making symlinks needs Developer Mode or admin rights", "none"),
        ("Go's Lstat does not resolve reparse points", "D"),
    ],
    "W-FS-5": [
        ("Windows forbids < > : \" / \\ | ? *, control characters, a trailing dot or space, and the device names CON, "
         "PRN, AUX, NUL, COM1-9 and LPT1-9, with or without an extension", "D"),
    ],
    "W-FS-6": [
        ("the repo's * text=auto eol=lf keeps plugin files LF in a Windows clone, and tools/check tests a "
         "core.autocrlf=true clone", "M"),
    ],
    "W-FS-7": [],
    "W-HOOK-1": [],
    "W-HOOK-2": [
        ("Windows PowerShell 5.1 re-encodes text piped into native programs", "D"),
    ],
    "W-HOOK-3": [],
    "W-HOOK-4": [],
    "W-HOOK-5": [
        ("hooks receive ${CLAUDE_PLUGIN_ROOT} in the C:/... form", "D"),
    ],
    "W-MOD-1": [
        ("the mod API types have no platform field", "none"),
    ],
    "W-MOD-2": [],
    "W-MOD-3": [],
    "W-TEXT": [
        ("without Git Bash the model has only the PowerShell tool, where this line is a parse error (PowerShell needs "
         "& \"...\"), and the sh shim cannot run", "I"),
    ],
    "W-TIME": [
        ("Windows' own TZ format differs", "none"),
        ("Go embeds the time-zone data for about 450 KB", "D"),
        ("jiff bundles the time-zone data on Windows", "D"),
    ],
    "W-ENC": [
        ("Windows argv and environment are UTF-16, and the runtime converts them to UTF-8", "none"),
    ],
    "W-DIST": [
        ("Smart App Control may block unsigned programs, with no way to bypass it for individual apps", "D"),
        ("whether files from a git clone, which carry no Mark-of-the-Web, are checked", "U"),
        ("Windows antivirus flagging Go binaries is a common occurrence and almost always a false positive, per Go's "
         "FAQ", "D"),
    ],
}
RULE_OWN = {"W-LOCK-1", "W-LOCK-2", "W-PROC-4", "W-PATH-4", "W-PATH-5", "W-MOD-3", "W-ENC"}
# The probe session: the clauses that its probe rows and the decisions after them add after
# the rule texts above, and the Windows facts its probe run measured (tag M, each `from` naming its record).
# P-W1a's Mac answer is in the W-HOOK-1 and W-HOOK-4 clauses.
# They are not in the base text; this copy holds them.
PROBE_SESSION_RULES = {
    "W-LOCK-1": "; on Windows a fail-immediately lock call that another holder's lock refuses returns "
                "ERROR_LOCK_VIOLATION (33), which means held (the P-W7 row of PROBES.md: a second handle "
                "on a held byte at 2^62 was refused with inner HRESULT 0x80070021 (ERROR_LOCK_VIOLATION; the outer "
                "one 0x80131501); two handles of one process through .NET's "
                "FileStream.Lock, so LockFileEx's own code there is inferred); which other codes mean held stays "
                "R0b's",
    "W-LOCK-4": ". (a), (b) and (c) hold together, or an install runs one helper kind only: MSYS Perl's flock and a "
                "native lock do not exclude each other in either order (the P-W7 row of PROBES.md), so no "
                "clause alone keeps a mixed install apart, and a hold that has no record yet is covered by none of "
                "them (lock-held-no-record stays an expected failure under MSYS Perl). A record that a Perl helper "
                "wrote under MSYS holds an MSYS pid (lock.pm:296) and, before 0.1.4, no start time (P-W7), so the native helper never"
                " reads that pid as a Windows pid: (c) treats the record as cannot-check",
    "W-PROC-2": "; on Windows the walk finds claude.exe 1, 2 or 3 parents above the hook form's own program (exec, "
                "powershell and mod forms: its direct parent; a powershell form that starts powershell: two; a shell "
                "form under Git Bash: three, claude.exe, Git's bin\\bash.exe, usr\\bin\\bash.exe, measured for a native"
                " program that bash -c starts; the sh shim's chain, with an MSYS sh between bash and the helper, and "
                "the Bash-tool chain that skill commands use are not measured), plus the Windows "
                "entry where it sits between (CMD-2), within today's 12 parents (the P-W6 row of PROBES.md"
                "); it reads Windows parent pids only, never MSYS $$ or $PPID (an MSYS logger saw ppid 1 and no"
                " Windows parent); CLAUDE_PID (E-5, as the release's 0.1.11 identity.pm _walk rules it): Claude Code sets it to its "
                "own pid for hooks (the release's E-5 record: a Git Bash hook's CLAUDE_PID named the claude.EXE "
                "process; absent from mod-started programs); a walk that starts at pid 1 or below anchors on it only "
                "where util::os is msys or cygwin (Git Bash's perl sees getppid() = 1 in a hook, so it has no parent "
                "chain to read), and anywhere else stays degraded as before (a unix orphan's CLAUDE_PID may name a "
                "process that has ended); the native helper's util::os is MSWin32, darwin or linux, so it reads the "
                "Windows parent chain and never anchors on CLAUDE_PID (w_proc_2's e5-* lines check both sides of the "
                "OS test)",
    "W-PROC-4": "; the helper and its entry are built on the assumption that no handler of theirs runs when Claude "
                "Code ends a hook at its timeout (the P-W9 row of PROBES.md: each held hook ended about at"
                " its timeout and the kill method is not shown), so the kill-on-close Job Object is what ends their "
                "children; no hook entry or mod call starts the helper through Git Bash (a shell-form hook or a "
                "bash.exe argv), because a shell-form hook's MSYS grandchild outlived claude.exe there (P-W9) and "
                "could keep a lock or a file open",
    "W-PATH-2": "; C:\\ and C:/ both arrive in one session (the P-W3 row of PROBES.md: the shell form's "
                "CLAUDE_PLUGIN_ROOT and CLAUDE_PROJECT_DIR as C:/..., exec-form args and env, the powershell form's "
                "env, the mod's root and the payload's cwd as C:\\...), and the helper writes one form (W-PATH-1); "
                "one exception: the path operands of a command line are read as /c/x too, since a call may come from Git "
                "Bash's side (tests/launcher/SPEC.md, CMD-3; native/src/entry/border.rs); no "
                "MSYS /c/ spelling reached a native program in the logged values (a native child of Git Bash got HOME"
                " and TEMP in Windows form), which supports the decision that W-PATH-2 reads no "
                "/c/ (a later probe run logged /c/ only in the MSYS shells' own values, "
                "never in a native program's)",
    "W-PATH-3": "; a root check (root-in-git, inside-repo) reads the root in its W-PATH-2 form first: a drive-form "
                "root is never joined to the cwd, and a root that W-PATH-2 cannot read (/c/x, \\x, /x, C:x) makes the "
                "check refuse with root-invalid, never pass, and asks no git (seen in AT-E-03#14/3/1, where the Perl helper failed "
                "open on a drive-form disposable root inside a work tree)",
    "W-HOOK-1": "; the hook form is one exec-form entry per event (H2): command "
                "${CLAUDE_PLUGIN_ROOT}/scripts/<name>-store with args [hook, <Event>], the Windows entry "
                "<name>-store.exe beside the sh shim: on Windows an extensionless "
                "exec command resolved to the .exe beside it, with and without Git on PATH, and no shell sat between "
                "claude.exe and the program (the P-W1b row of PROBES.md); on macOS the same entry ran the "
                "extensionless sh shim through its #! line as an exec command, with ${CLAUDE_PLUGIN_ROOT} replaced "
                "inside command and both args intact (P-W1a, tests/windows/probes/PROBES.md"
                "); still open, for the Windows entry's run: a check that Claude "
                "Code on Windows replaces ${CLAUDE_PLUGIN_ROOT} inside an exec command (P-W1b showed it replaced in "
                "args, and ${CLAUDE_PROJECT_DIR} inside the command)",
    "W-HOOK-4": "; H4's pair (a shell-form and a powershell-form entry per event) is refused: on Windows with Git for"
                " Windows in its default folder both entries ran, with Git on PATH and off it, so the helper would "
                "run twice per event (the P-W2 row of PROBES.md); no PATH change and no $env:OS -eq "
                "'Windows_NT' guard can be the stand-down, because Claude Code ran the shell form under Git Bash with"
                " Git off PATH and $env:OS is Windows_NT on every Windows run; the one entry per event is H2 "
                "(W-HOOK-1, which P-W1a confirmed on macOS"
                ")",
    "W-HOOK-5": "; a powershell-form hook line (only a fallback form, W-HOOK-1) names the root "
                "as $env:CLAUDE_PLUGIN_ROOT outside single quotes (bare or in double quotes), never "
                "'${CLAUDE_PLUGIN_ROOT}' inside single quotes: Claude Code rewrote ${CLAUDE_PLUGIN_ROOT} in a "
                "powershell-form hook command to ${env:CLAUDE_PLUGIN_ROOT}, which single quotes kept literal, while a"
                " double-quoted $env: value expanded (the P-W3 row of PROBES.md; hook records only, so it "
                "says nothing of skill text, W-TEXT)",
    "W-TEXT": "; two things a Windows form of these texts rests on are not probed: how ${CLAUDE_PLUGIN_ROOT} reaches"
              " skill text on Windows (Claude Code substitutes it there, tests/contract/env.json; no skill or "
              "Bash-tool session ran in the probe session, the bashtool row of P-W3 is open) and whether the model's "
              "PowerShell tool has CLAUDE_PLUGIN_ROOT in its environment at all, so W-TEXT names no PowerShell "
              "spelling of the root yet (pending P-W3's bashtool row and a PowerShell-tool session, which the probe "
              "list does not hold yet); the $env: rule of W-HOOK-5 comes from hook records and does not carry over "
              "to model-visible text",
    "W-ENC": "; on Windows the command line is split by the MSVC 2008-and-later rules, as Rust's std splits "
             "GetCommandLineW (tests/vectors/w_enc.jsonl), argv[0] with no escapes, and argv[0] is the command as "
             "the caller wrote it, which under H2 has no .exe (the P-W1b row of PROBES.md): a program "
             "takes its own path from the OS, never from argv[0]",
    "W-DIST": "; a machine runs its own arch's helper: on the x64 PC the arm64 build failed at once (not a valid "
              "application for this OS platform) while the amd64 build started in 12-15 ms (the P-W4 and P-W10 rows"
              " of PROBES.md); an amd64 build on ARM64 Windows would run under emulation (slower, not "
              "measured: no ARM64 PC was probed), so a wrong pick is not always a start failure, and the kit, a test"
              " build and a release carry the machine's native arch, which the entry picks (TGT-1)",
}
for _k, _v in PROBE_SESSION_RULES.items():
    PLAN_RULES[_k] += _v
# W-MOD-1's Windows clause is rewritten, not added to: P-W5 showed the .exe starts, and W-PROC-4 starts no
# helper through Git Bash, so the base text's "once P-W5 shows ..., else [bash.exe, <shim>, ...]" goes
# (the rule is rewritten, not added to).
PLAN_RULES["W-MOD-1"] = (
    "unix unchanged; Windows: [<root>/scripts/<name>-store.exe, ...]: P-W5 showed $.process.run starting a program "
    "named with and without .exe (the P-W5 row of PROBES.md), and the mod names the .exe; the mod never "
    "starts the helper through Git Bash (no [bash.exe, <shim>, ...] argv: W-PROC-4), so on Windows a start is the "
    ".exe or the existing helper-missing path; Windows is detected from $.env.get('OS') === 'Windows_NT' or a "
    "drive-letter $.plugin.root; a start that fails throws a HooksError, which the mod catches and reads as the "
    "helper-missing path")
ROOT_FACT = ("Claude Code 2.1.316 gave ${CLAUDE_PLUGIN_ROOT} as C:/... to shell-form hooks under Git Bash, and as "
             "C:\\... in exec-form args and env, in the powershell form's env and as the mod's root (the plugin folder"
             " was given as C:\\...; whether a folder given as C:/ stays C:/ is not probed); the payload's cwd is "
             "C:\\...")
PLAN_WINDOWS["W-LOCK-4"] = [
    ("under Git Bash the MSYS Perl's flock and a native byte-range lock do not exclude each other, in "
     "either order, at offset 2^62 and at byte 0, while Perl against Perl blocks (EAGAIN); the native side"
     " was .NET's FileStream.Lock, so LockFileEx itself is inferred", "M"),
    ("MSYS $$ is an MSYS pid, not the Windows pid", "M"),
    ("MSYS ps has no -o (ps -o lstart exits 1, unknown option -- o), so the Perl helper writes no start "
     "time there (before 0.1.4, which takes it from /proc/<pid>/stat)", "M"),
    ("after a plugin update an older session can keep running the old version for up to 14 days of cache "
     "life, so an old Perl and a new native helper can overlap", "I"),
]
PLAN_WINDOWS["W-PROC-4"] = [
    ("there are no process groups and no TERM or HUP; console Ctrl-C and Ctrl-Break events exist", "none"),
    ("a process killed from outside gets no handler, and the mod sees a killed child read as an exit code", "none"),
    ("how Claude Code kills a hook on timeout on Windows", "U"),
    ("a hook held past its 5 s timeout ended about at the timeout in every form, with no handler of its "
     "own; the powershell forms' children were gone by the session's end, while a shell-form hook's MSYS "
     "grandchild outlived claude.exe", "M"),
]
PLAN_WINDOWS["W-PATH-1"] = [
    (ROOT_FACT, "M"),
    ("Bash, PowerShell and native programs accept that form", "D"),
]
PLAN_WINDOWS["W-HOOK-5"] = [
    (ROOT_FACT, "M"),
]
RULE_OWN |= {"W-DIST", "W-HOOK-1", "W-HOOK-4", "W-HOOK-5", "W-LOCK-4", "W-MOD-1", "W-PATH-2", "W-PATH-3", "W-PROC-2",
             "W-TEXT"}

# Prune's protected-path compare (W-PATH-3) and cache --bar's ASCII choice
# (W-ENC) keep the Perl helper's platform split; each fact is a Windows fact of the item.
OS_SPLIT_RULES = {
    "W-PATH-3": "; prune's protected-path compare decides by the platform as the Perl helper does: letter case folded on Windows and macOS, bytes elsewhere, and on Windows the text compare where no folder identity is read (the identity source for the native helper on Windows is RW's call, with its security review)",
    "W-ENC": "; cache --bar on Windows draws ASCII unless WT_SESSION is set, as MSYS Perl decides it, the --ascii and locale rules as on unix",
}
for _k, _v in OS_SPLIT_RULES.items():
    PLAN_RULES[_k] += _v
PLAN_WINDOWS["W-PATH-3"] = PLAN_WINDOWS["W-PATH-3"] + [
    ("a native Windows perl's stat reports inode 0, so prune has no folder identity there and compares the protected paths by text; MSYS and Cygwin perls report a file id as the inode", "D"),
]
PLAN_WINDOWS["W-ENC"] = PLAN_WINDOWS["W-ENC"] + [
    ("Windows Terminal sets WT_SESSION in the shells it starts; the console host sets nothing, and its default fonts may lack the meter's block characters", "D"),
]


def load_tool():
    loader = importlib.machinery.SourceFileLoader("contract_platform", TOOL)
    mod = importlib.util.module_from_spec(importlib.util.spec_from_loader("contract_platform", loader))
    loader.exec_module(mod)
    return mod


CP = load_tool()


def run(argv, root):
    out = io.StringIO()
    code = CP.main(argv, root=root, out=out)
    return code, out.getvalue()


class Branch(unittest.TestCase):
    def test_check_passes(self):
        code, out = run(["--check"], REPO)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^CONTRACT-PLATFORM: PASS \(35 items, 11 probes, \d+ test ids: .*; \d+ pending"
                              r"(, \d+ of them for a later round)?\)$")
        if re.search(r"(?m)^PENDING \S+ \S+: (?!(R0b|R1|RW):)", out):
            self.assertRegex(out, r"(?m)^WARN \d+ test ids pending in R0a .*: acceptance 2 holds only with --strict$")
            # every pending id has an owner
            self.assertRegex(out, r"(?m)^WARN .*; 0 with no task that writes them \(none\);")
        # the launcher cases are built (tests/launcher/cases/): no case id is pending any more
        self.assertNotRegex(out, r"(?m)^PENDING \S+ case:")

    def test_item_count_is_the_plans(self):
        self.assertEqual(len(CP.PLAN_ITEMS), CP.PLAN_ITEM_COUNT)
        self.assertEqual(CP.PLAN_ITEM_COUNT, 35)
        self.assertEqual(len(CP.PLAN_PROBES), 11)
        with open(os.path.join(REPO, CP.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        self.assertEqual([i["id"] for i in doc["items"]], CP.PLAN_ITEMS)
        for it in doc["items"]:
            self.assertTrue(it["tests"], it["id"])
            self.assertIn(it["status"], ("proposed", "probed", "decided"))

    def test_write_is_a_no_op(self):
        with open(os.path.join(REPO, CP.CONTRACT), encoding="utf-8") as f:
            text = f.read()
        self.assertEqual(CP.canonical(json.loads(text)), text)

    def test_strict_passes(self):
        """Acceptance 2, the R0a exit check: R0a owes no test id (the scenarios wrote w-proc-5-host,
        w-path-6-long-path and w-fs-7-devices), so --strict passes and every id still pending is a
        later round's (Planted.test_strict_accepts_later_rounds_only plants the owed ones)."""
        code, out = run(["--check", "--strict"], REPO)
        self.assertEqual(code, 0, out)
        self.assertNotRegex(out, r"(?m)^PENDING \(strict\) ")
        self.assertNotIn("WARN", out)
        m = re.search(r"(?m)^CONTRACT-PLATFORM: PASS \(.*; (\d+) pending(?:, (\d+) of them for a later round)?\)$", out)
        self.assertTrue(m, out)
        self.assertEqual(m.group(1), m.group(2) or "0", out)

    def test_usage(self):
        self.assertEqual(run(["--bogus"], REPO)[0], 2)
        self.assertEqual(run([], REPO)[0], 2)


class Planted(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="contract-platform-")
        self.root = os.path.join(self.tmp, "r")
        for p in PARTS:
            src = os.path.join(REPO, *p.split("/"))
            dst = os.path.join(self.root, *p.split("/"))
            os.makedirs(os.path.dirname(dst), exist_ok=True)
            if os.path.isdir(src):
                shutil.copytree(src, dst)
            else:
                shutil.copy2(src, dst)
        # the copy has no tests/windows/probes/PROBES.md or tests/launcher/cases/ (their homes are
        # planted by the tests that need them), and a probed or decided status needs PROBES.md: the
        # copy's statuses go back to proposed (the probe session's answers); Branch checks the real ones
        doc = self.doc()
        for it in doc["items"]:
            if it["status"] != "proposed":
                it["status"] = "proposed"
                it.pop("decided_by", None)
        self.save(doc)
        with open(self.path(CP.CONTRACT), encoding="utf-8") as f:
            self.orig = f.read()

    def reset(self):
        with open(self.path(CP.CONTRACT), "w", encoding="utf-8") as f:
            f.write(self.orig)

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def path(self, rel):
        return os.path.join(self.root, *rel.split("/"))

    def doc(self):
        with open(self.path(CP.CONTRACT), encoding="utf-8") as f:
            return json.load(f)

    def save(self, doc):
        with open(self.path(CP.CONTRACT), "w", encoding="utf-8") as f:
            f.write(CP.canonical(doc))

    def item(self, doc, iid):
        return next(i for i in doc["items"] if i["id"] == iid)

    def pend(self, doc, iid, tid, why):
        """Plant a pending test id on an item: listed in its tests, marked in its pending."""
        it = self.item(doc, iid)
        if tid not in it["tests"]:
            it["tests"].append(tid)
        it.setdefault("pending", {})[tid] = why

    def fails(self, *pats):
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 1, out)
        for p in pats:
            self.assertRegex(out, "(?m)" + p)
        self.assertRegex(out, r"(?m)^CONTRACT-PLATFORM: FAIL \(")
        return out

    def test_copy_passes(self):
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_item_dropped(self):
        d = self.doc()
        d["items"] = [i for i in d["items"] if i["id"] != "W-FS-6"]
        self.save(d)
        self.fails(r"^COUNT items: 34, the list says 35$", r"^ITEM MISSING W-FS-6: in the Windows items")

    def test_item_extra_and_order(self):
        d = self.doc()
        d["items"][0], d["items"][1] = d["items"][1], d["items"][0]
        self.save(d)
        self.fails(r"^ITEM ORDER: not the list's order$")
        self.reset()
        d = self.doc()
        d["items"].append(dict(self.item(d, "W-TIME"), id="W-FS-8"))
        self.save(d)
        self.fails(r"^COUNT items: 36, the list says 35$", r"^ITEM EXTRA W-FS-8: not a Windows item$")

    def test_schema(self):
        d = self.doc()
        self.item(d, "W-LOCK-1")["status"] = "maybe"
        self.item(d, "W-LOCK-2")["tests"] = []
        self.item(d, "W-LOCK-3")["windows"][0]["tag"] = "Q"
        self.save(d)
        self.fails(r"^SCHEMA \$\.items\[0\]\.status: 'maybe' not in", r"^SCHEMA \$\.items\[1\]\.tests: fewer than 1 items$",
                   r"^SCHEMA \$\.items\[2\]\.windows\[0\]\.tag: 'Q' not in")

    def test_missing_scenario_and_vector(self):
        d = self.doc()
        self.item(d, "W-LOCK-2")["tests"].append("scenario:no-such-scenario")
        self.item(d, "W-PATH-6")["tests"][0] = "vector:w_path_1.jsonl#no-such-line"
        self.item(d, "W-TIME")["tests"].append("vector:../contract/cli.json.jsonl")
        self.save(d)
        self.fails(r"^TEST MISSING W-LOCK-2 scenario:no-such-scenario: no tests/scenarios/no-such-scenario\.json$",
                   r"^TEST MISSING W-PATH-6 vector:w_path_1\.jsonl#no-such-line: tests/vectors/w_path_1\.jsonl has no line",
                   r"^TEST MISSING W-TIME vector:\.\./contract/cli\.json\.jsonl: \.\./contract/cli\.json\.jsonl leaves")

    def test_scenario_must_cover_the_item(self):
        d = self.doc()
        self.item(d, "W-LOCK-2")["tests"].append("scenario:wait-term")
        self.save(d)
        self.fails(r"^SCENARIO COVERS W-LOCK-2 scenario:wait-term: its covers list \['W-PROC-4'\] does not name the item$")

    def test_new_scenario_unlisted(self):
        with open(self.path("tests/scenarios/w-fs-2-planted.json"), "w", encoding="utf-8") as f:
            json.dump({"id": "w-fs-2-planted", "covers": ["W-FS-2", "W-FS-9"]}, f)
        self.fails(r"^SCENARIO UNLISTED w-fs-2-planted: covers W-FS-2, which does not list scenario:w-fs-2-planted$",
                   r"^SCENARIO COVERS w-fs-2-planted: covers W-FS-9, not a platform\.json item$")

    def test_spec_vector_unlisted(self):
        d = self.doc()
        self.item(d, "W-FS-5")["tests"] = ["scenario:w-fs-5-planted"]
        self.item(d, "W-FS-5")["pending"] = {"scenario:w-fs-5-planted": "T10: planted"}
        self.save(d)
        self.fails(r"^VECTOR UNLISTED w_fs_5\.jsonl: its lines are W-FS-5 vectors, which does not list")

    def test_pending_marks(self):
        d = self.doc()
        it = self.item(d, "W-LOCK-2")
        it["pending"] = {"scenario:append-interleave": "T10: planted", "scenario:not-a-test": "T10: planted"}
        self.item(d, "W-HOOK-4")["pending"] = {"probe:P-W2": "T17: planted"}
        self.save(d)
        self.fails(r"^PENDING EXISTS W-LOCK-2 scenario:append-interleave: it exists now; drop the pending mark$",
                   r"^PENDING STRAY W-LOCK-2 scenario:not-a-test: not one of its tests$",
                   r"^PENDING KIND W-HOOK-4 probe:P-W2: only scenario and vector ids")

    def test_cases_and_probes_once_their_homes_exist(self):
        os.makedirs(self.path(CP.CASES))
        with open(self.path(CP.CASES + "/hook-stdin-bytes.json"), "w", encoding="utf-8") as f:
            f.write("{}\n")
        os.makedirs(os.path.dirname(self.path(CP.PROBES_MD)))
        with open(self.path(CP.PROBES_MD), "w", encoding="utf-8") as f:
            f.write("# Probes\n\n" + "".join("## {} question\n\nResult: \n\n".format(p) for p in CP.PLAN_PROBES if p != "P-W9"))
        out = self.fails(r"^TEST MISSING W-HOOK-1 case:hook-exit-0-empty-stderr: no tests/launcher/cases/hook-exit-0-empty-stderr\.json$",
                         r"^TEST MISSING W-PROC-4 probe:P-W9: tests/windows/probes/PROBES\.md has no heading for P-W9$")
        self.assertNotIn("case:hook-stdin-bytes", out)
        self.assertNotIn("probe:P-W3", out)

    def test_probes(self):
        d = self.doc()
        self.item(d, "W-LOCK-1")["waits_for"] = ["P-W99"]
        self.item(d, "W-LOCK-2")["tests"].append("probe:P-W7")
        d["probes"][0]["where"] = "windows-route"
        self.save(d)
        self.fails(r"^PROBE UNKNOWN W-LOCK-1: waits_for P-W99, not in the probes list$",
                   r"^PROBE NOT WAITED W-LOCK-2 probe:P-W7: a probe test the item does not wait for$",
                   r"^PROBE WHERE P-W1a: windows-route, the list says this-mac$")
        self.reset()
        d = self.doc()
        d["probes"] = d["probes"][:-1]
        for it in d["items"]:
            it["waits_for"] = [p for p in it["waits_for"] if p != "P-W10"]
            it["tests"] = [t for t in it["tests"] if t != "probe:P-W10"]
        self.save(d)
        self.fails(r"^COUNT probes: 10 \(.*\), the list says 11 \(")
        self.reset()
        d = self.doc()
        for it in d["items"]:
            if it["id"] != "W-DIST":
                continue
            it["waits_for"] = ["P-W4"]
            it["tests"] = ["probe:P-W4"]
        self.save(d)
        self.fails(r"^PROBE UNUSED P-W10: no item waits for it$")

    def test_status(self):
        d = self.doc()
        self.item(d, "W-LOCK-1")["status"] = "decided"
        self.item(d, "W-LOCK-2")["decided_by"] = "a ruling"
        self.item(d, "W-LOCK-4")["status"] = "probed"
        self.save(d)
        self.fails(r"^STATUS W-LOCK-1: decided without decided_by$", r"^STATUS W-LOCK-2: decided_by on a proposed item$",
                   r"^STATUS W-LOCK-4: probed needs a waits_for probe and tests/windows/probes/PROBES\.md$")

    def test_decided_needs_its_probes_and_review(self):
        d = self.doc()
        it = self.item(d, "W-PATH-5")
        it["status"], it["decided_by"] = "decided", "x"
        it = self.item(d, "W-FS-1")
        it["status"], it["decided_by"] = "decided", "x"
        self.item(d, "W-LOCK-2")["review"] = "a review"
        self.save(d)
        self.fails(r"^STATUS W-PATH-5: decided while P-W8 has no probe section in tests/windows/probes/PROBES\.md$",
                   r"^STATUS W-FS-1: decided without review \(its gate: the security review in RW",
                   r"^STATUS W-LOCK-2: review on a proposed item$", r"^STATUS W-LOCK-2: review without review_gate$")
        self.reset()
        d = self.doc()
        it = self.item(d, "W-FS-1")
        it["status"], it["decided_by"], it["review"] = "decided", "x", "the RW security review"
        self.save(d)
        self.assertEqual(run(["--check"], self.root)[0], 0)

    def test_src(self):
        d = self.doc()
        self.item(d, "W-PROC-5")["src"] = [{"at": "plugin/helper/lib/identity.pm:9999", "has": ["x"]},
                                           {"at": "plugin/helper/lib/nosuch.pm:1", "has": ["x"]}]
        self.save(d)
        self.fails(r"^SRC W-PROC-5 plugin/helper/lib/identity\.pm:9999: lines 9999 outside plugin/helper/lib/identity\.pm",
                   r"^SRC W-PROC-5 plugin/helper/lib/nosuch\.pm:1: no file plugin/helper/lib/nosuch\.pm$")

    def test_src_line_past_the_end(self):
        with open(self.path("plugin/helper/lib/identity.pm"), encoding="utf-8") as f:
            n = len(f.read().splitlines())
        d = self.doc()
        self.item(d, "W-PROC-5")["src"] = [{"at": "plugin/helper/lib/identity.pm:{}".format(n + 1), "has": ["1;"]}]
        self.save(d)
        self.fails(r"^SRC W-PROC-5 plugin/helper/lib/identity\.pm:{0}: lines {0} outside .* \({1} lines\)$".format(n + 1, n))

    def test_src_anchor(self):
        d = self.doc()
        self.item(d, "W-MOD-2")["src"] = [{"at": "plugin/hooks/lib/helper.ts:1", "has": ["startsWith('/')"]}]
        self.item(d, "W-PROC-1")["src"] = [{"at": "plugin/helper/lib/identity.pm:1-6,201", "has": ["field 22", "$ticks", "nowhere"]}]
        self.item(d, "W-PROC-4")["src"] = [{"at": "plugin/helper/lib/util.pm:645,1", "has": ["setpgrp"]}]
        self.save(d)
        self.fails(r"^SRC W-MOD-2 plugin/hooks/lib/helper\.ts:1: lines 1 hold none of \[\"startsWith\('/'\)\"\]$",
                   r"^SRC W-PROC-1 plugin/helper/lib/identity\.pm:1-6,201: \['nowhere'\] not in the lines cited$",
                   r"^SRC W-PROC-4 plugin/helper/lib/util\.pm:645,1: lines 1 hold none of \['setpgrp'\]$")
        self.reset()
        with open(self.path("plugin/hooks/lib/helper.ts"), encoding="utf-8") as f:
            t = f.read()
        with open(self.path("plugin/hooks/lib/helper.ts"), "w", encoding="utf-8") as f:
            f.write("// planted\n" + t)
        self.fails(r"^SRC W-MOD-2 plugin/hooks/lib/helper\.ts:82: lines 82 hold none of ")

    def test_brand_rule_and_tokens(self):
        """BRAND: a line of the contract naming the plugin (brand.json's name) literally fails; a
        {{brand}} token is filled from brand.json before the rules run, so a token path that
        resolves passes and one that names no file fails with the filled name"""
        name = contract_cite.brand_name(self.root)
        for suffix in (" (%s-x.ts:1-3)" % name, " (%s-x.ts:1-3)" % name.upper().replace("-", "_")):
            with self.subTest(literal=suffix):
                d = self.doc()
                self.item(d, "W-MOD-2")["rule"] += suffix
                self.save(d)
                self.fails(r"^BRAND tests/contract/platform\.json:\d+: `" + re.escape(suffix[2:].split("-x")[0])
                           + r"` names the plugin \(brand\.json's name\) literally")
                self.reset()
        d = self.doc()
        self.item(d, "W-MOD-2")["rule"] += " ({{brand}}-x.ts:1-3)"
        self.save(d)
        out = self.fails(r"^CITE NOFILE W-MOD-2 rule: " + re.escape(name) + r"-x\.ts:1-3 names no file")
        self.assertNotIn("BRAND", out)
        self.assertNotIn("{{brand}}", out)
        os.makedirs(self.path("src"), exist_ok=True)
        with open(self.path("src/" + name + "-x.ts"), "w", encoding="utf-8") as f:
            f.write("a\nb\nc\n")
        # a src entry written with the token makes the token path a range of the item's src
        d = self.doc()
        self.item(d, "W-MOD-2")["src"].insert(0, {"at": "src/{{brand}}-x.ts:1-3", "has": ["a"]})
        self.save(d)
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_cite_reads_the_mod_and_the_launcher(self):
        """An item's citations of the mod's code, its spec and the launcher template are held
        to its src like the helper's (W-HOOK-1, W-PATH-7 and W-MOD-2 were stale), and a code name
        that resolves to no file fails"""
        # W-HOOK-1's lines move with the launcher: read from its today text
        with open(os.path.join(REPO, CP.CONTRACT), encoding="utf-8") as f:
            today = next(i for i in json.load(f)["items"] if i["id"] == "W-HOOK-1")["today"]
        perl = re.search(r"\(src/launcher\.tmpl:\d+-\d+,", today).group(0)
        native = re.search(r"\(:\d+(, :\d+, :\d+\))", today)
        for iid, field, old, new, want in (
                ("W-HOOK-1", "today", perl, "(src/launcher.tmpl:127-139,",
                 r"^CITE W-HOOK-1 today: src/launcher\.tmpl:127-139 is no range of the item's src"),
                ("W-HOOK-1", "today", native.group(0), "(:240-241" + native.group(1),
                 r"^CITE W-HOOK-1 today: :240-241 \(read as src/launcher\.tmpl:240-241, "),
                ("W-PATH-7", "today", "(spec.gen.ts:603-615:", "(spec.gen.ts:495-507:",
                 r"^CITE W-PATH-7 today: spec\.gen\.ts:495-507 is no range of the item's src"),
                ("W-MOD-2", "rule", "", " (platforms.ts:3)", r"^CITE NOFILE W-MOD-2 rule: platforms\.ts:3 names no file")):
            with self.subTest(item=iid, new=new):
                d = self.doc()
                it = self.item(d, iid)
                if old:
                    self.assertIn(old, it[field])
                    it[field] = it[field].replace(old, new, 1)
                else:
                    it[field] += new
                self.save(d)
                self.fails(want)
                self.reset()

    def test_cite_needs_a_src_range(self):
        """CITE: a helper line citation in an item's text must be a range of the item's src."""
        d = self.doc()
        it = self.item(d, "W-PROC-4")
        # a stale line (the reaper moved from :419-424 to :620-623), a bare lib name, a skills
        # name, a cmd file, an ` and :N` and a `, :N` continuation, and a text outside today
        it["today"] += " (util.pm:460-465)"
        it["also"][0] += "; wait.pm:73-74; smoke.pl:182; queue.pm:28 and :215; settings.pm:200, :31"
        it["origin"]["today"] += " (lock.pm:44)"
        # a commit's possessive is no version (a review): write the version
        it["rule"] += " (651c10b1's util.pm:9)"
        self.save(d)
        out = self.fails(r"^CITE W-PROC-4 today: util\.pm:460-465 is no range of the item's src for "
                         r"plugin/helper/lib/util\.pm ",
                         r"^CITE W-PROC-4 also\[0\]: wait\.pm:73-74 is no range .* for plugin/helper/lib/skills/wait\.pm ",
                         r"^CITE W-PROC-4 also\[0\]: smoke\.pl:182 is no range .* for plugin/helper/cmd/smoke\.pl ",
                         r"^CITE W-PROC-4 also\[0\]: queue\.pm:215 is no range ",
                         r"^CITE W-PROC-4 also\[0\]: settings\.pm:31 is no range ",
                         r"^CITE W-PROC-4 origin\.today: lock\.pm:44 is no range .* for plugin/helper/lib/lock\.pm ",
                         r"^CITE W-PROC-4 rule: util\.pm:9 is no range ")
        # the ranges the item's src gives pass: util.pm:664-667, queue.pm:28, settings.pm:200
        self.assertNotRegex(out, r"CITE W-PROC-4 \S+: (util\.pm:664|queue\.pm:28 |settings\.pm:200 )")
        self.reset()
        # another version's lines are not read; a .pl name that is no helper file fails (CITE
        # NOFILE), and the same file named with its folder is read (and held to the item's src)
        d = self.doc()
        it = self.item(d, "W-PROC-4")
        it["also"][0] += "; BASELINE's util.pm:419-424, 0.1.11's lock.pm:44"
        self.save(d)
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)
        for name, want in (("run.pl:2386", r"^CITE NOFILE W-PROC-4 also\[0\]: run\.pl:2386 names no file of the checkout"),
                           ("tests/helper/run.pl:2386", r"^CITE W-PROC-4 also\[0\]: tests/helper/run\.pl:2386 is no range of "
                                                        r"the item's src for tests/helper/run\.pl ")):
            with self.subTest(name=name):
                self.reset()
                d = self.doc()
                self.item(d, "W-PROC-4")["also"][0] += "; " + name
                self.save(d)
                self.fails(want)
        # a src that moves with its citation still passes; one left behind fails at SRC
        self.reset()
        d = self.doc()
        it = self.item(d, "W-PROC-4")
        it["today"] += " (util.pm:656)"
        it["src"].append({"at": "plugin/helper/lib/util.pm:656", "has": ["exec { $argv->[0] } @$argv;"]})
        self.save(d)
        self.fails(r"^SRC W-PROC-4 plugin/helper/lib/util\.pm:656: lines 656 hold none of ")
        # an ambiguous file name (lib/sweep.pm is first, watch/sweep.pm is not read for `sweep.pm`)
        self.assertEqual(CP.helper_file(self.root, "sweep.pm"), "plugin/helper/lib/sweep.pm")
        self.assertEqual(CP.helper_file(self.root, "wait.pm"), "plugin/helper/lib/skills/wait.pm")
        self.assertEqual(CP.helper_file(self.root, "hook.pl"), "plugin/helper/cmd/hook.pl")
        self.assertIsNone(CP.helper_file(self.root, "run.pl"))

    def test_cite_reads_full_paths_and_the_own_version(self):
        """A full repo path is read, the plugin's own version is no other version, and a bare
        name two helper files end in is reported; another version's lines are still not read"""
        own = OWN_VERSION   # read from plugin/.claude-plugin/plugin.json, which the check reads too
        for text, want in (("plugin/helper/lib/lock.pm:999", r"plugin/helper/lib/lock\.pm:999"),
                           (own + "'s lock.pm:999", r"lock\.pm:999"), ("v" + own + "'s lock.pm:999", r"lock\.pm:999")):
            with self.subTest(text=text):
                d = self.doc()
                self.item(d, "W-PROC-4")["today"] += " (" + text + ")"
                self.save(d)
                self.fails(r"^CITE W-PROC-4 today: " + want + r" is no range of the item's src for plugin/helper/lib/lock\.pm ")
                self.reset()
        d = self.doc()
        self.item(d, "W-PROC-4")["today"] += " (export.pm:1)"
        self.save(d)
        self.fails(r"^CITE W-PROC-4 today: export\.pm is the name of 2 helper files \(plugin/helper/lib/skills/export\.pm, "
                   r"plugin/helper/lib/watch/export\.pm\); write it with its folder$")
        self.reset()
        d = self.doc()
        self.item(d, "W-PROC-4")["today"] += " (0.1.11's lock.pm:999, v0.1.17's lock.pm:999)"
        self.save(d)
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_cite_reads_a_bare_line(self):
        """Review: a bare `:N` is read against the file citation before it in its text (so
        `wait.pm:67-68 ... :999` is wait.pm's line 999), one after another file's citation is that
        file's and not read, and one with no file citation before it fails (CITE BARE)"""
        d = self.doc()
        self.item(d, "W-PROC-4")["today"] += " (skills/wait.pm:67-68, then :999)"
        self.save(d)
        self.fails(r"^CITE W-PROC-4 today: :999 \(read as skills/wait\.pm:999, after skills/wait\.pm:67-68\) is no range "
                   r"of the item's src ")
        self.reset()
        d = self.doc()
        self.item(d, "W-PROC-4")["origin"]["today"] += " (lines at :72-73)"
        self.save(d)
        self.fails(r"^CITE BARE W-PROC-4 origin\.today: :72-73 follows no file citation in its text")
        self.reset()
        # the mod's code is read like the helper's, so its lines are held to the item's src too;
        # an outside document's (`go.md:1 and :999`, a Claude Code doc page) is not read
        d = self.doc()
        self.item(d, "W-PROC-4")["today"] += " (plugin/hooks/lib/platform.ts:1 and :999)"
        self.save(d)
        self.fails(r"^CITE W-PROC-4 today: plugin/hooks/lib/platform\.ts:1 is no range of the item's src",
                   r"^CITE W-PROC-4 today: plugin/hooks/lib/platform\.ts:999 is no range of the item's src")
        self.reset()
        d = self.doc()
        self.item(d, "W-PROC-4")["today"] += " (go.md:1 and :999)"
        self.save(d)
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_cite_holds_the_sections_that_are_no_item(self):
        """a citation in about is held by the contract's top-level `cites` list, one in a probe's
        question by the probe's own `cites`, not by the top-level list (a review)"""
        d = self.doc()
        d["about"] += " (lock.pm:281)"
        self.save(d)
        self.fails(r"^CITE about: lock\.pm:281 is held by no \{src, anchor\} pair, checked citation or `cites` entry of "
                   r"the contract ")
        d["cites"] = [{"at": "plugin/helper/lib/lock.pm:281", "has": ["flock"]}]
        self.save(d)
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)
        d["cites"] = [{"at": "plugin/helper/lib/lock.pm:281", "has": ["no such text"]}]
        self.save(d)
        self.fails(r"^CITE the contract cites plugin/helper/lib/lock\.pm:281: lines 281 hold none of ")
        self.reset()
        d = self.doc()
        d["probes"][0]["question"] += " (lock.pm:281)"
        d["cites"] = [{"at": "plugin/helper/lib/lock.pm:281", "has": ["flock"]}]
        self.save(d)
        self.fails(r"^CITE probes\[0\] question: lock\.pm:281 is held by no \{src, anchor\} pair, checked citation or "
                   r"`cites` entry of probes\[0\] ",
                   r"^CITE UNUSED the contract cites plugin/helper/lib/lock\.pm:281: ")
        del d["cites"]
        d["probes"][0]["cites"] = [{"at": "plugin/helper/lib/lock.pm:281", "has": ["flock"]}]
        self.save(d)
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)

    def test_os_branches_are_items(self):
        """prune's case folding and MSWin32 identity fallback (W-PATH-3) and cache --bar's MSYS ASCII
        fallback (W-ENC) are pinned by src entries and a later-round test each"""
        d = self.doc()
        w, e = self.item(d, "W-PATH-3"), self.item(d, "W-ENC")
        at = {x["at"] for x in w["src"]}
        self.assertLessEqual({"plugin/helper/lib/skills/prune.pm:398", "plugin/helper/lib/skills/prune.pm:434"}, at)
        self.assertIn("plugin/helper/cmd/cache.pl:51-52", {x["at"] for x in e["src"]})
        self.assertTrue(w["pending"]["scenario:w-path-3-prune-protected"].startswith("RW:"))
        self.assertTrue(e["pending"]["scenario:w-enc-cache-bar-ascii"].startswith("RW:"))
        # a moved branch fails at SRC; dropping its src fails at CITE
        with open(self.path("plugin/helper/lib/skills/prune.pm"), encoding="utf-8") as f:
            t = f.read()
        with open(self.path("plugin/helper/lib/skills/prune.pm"), "w", encoding="utf-8") as f:
            f.write(t.replace("sub _fold_os {", "# planted\nsub _fold_os {", 1))
        self.fails(r"^SRC W-PATH-3 plugin/helper/lib/skills/prune\.pm:398: lines 398 hold none of ")
        self.reset()
        d = self.doc()
        e = self.item(d, "W-ENC")
        e["src"] = [x for x in e["src"] if x["at"] != "plugin/helper/cmd/cache.pl:51-52"]
        self.save(d)
        self.fails(r"^CITE W-ENC today: cache\.pl:51-52 is no range of the item's src ")

    def test_pending_owner(self):
        d = self.doc()
        self.pend(d, "W-PROC-5", "scenario:w-proc-5-planted", "T99: a task that does not exist")
        self.pend(d, "W-PATH-6", "scenario:w-path-6-planted", "T11: vectors, not scenarios")
        self.save(d)
        self.fails(r"^PENDING OWNER W-PROC-5 scenario:w-proc-5-planted: T99 is not an R0a task \(T01\.\.T25\)$",
                   r"^PENDING OWNER W-PATH-6 scenario:w-path-6-planted: T11 does not write scenario tests \(T10 do\)$")
        self.reset()
        d = self.doc()
        self.item(d, "W-FS-1")["pending"]["scenario:w-fs-1-acl"] = "T10 follow-up: an owner with text after it"
        self.save(d)
        self.fails(r"^SCHEMA \$\.items\[\d+\]\.pending\.scenario:w-fs-1-acl: 'T10 follow-up")
        self.reset()
        code, out = run(["--check"], self.root)
        self.assertEqual(code, 0, out)
        self.assertRegex(out, r"(?m)^WARN \d+ test ids pending in R0a .*; 0 with no task that writes them \(none\); ")
        self.assertRegex(out, r"(?m)^NOTE 6 test ids pending for a later round, which --strict accepts "
                              r"\(scenario:w-lock-1-failure-split RW, scenario:w-path-3-prune-protected RW, "
                              r"scenario:w-fs-1-acl RW, ")
        d = self.doc()
        self.pend(d, "W-FS-7", "scenario:w-fs-7-planted", "unassigned: planted")
        self.save(d)
        code, out = run(["--check"], self.root)
        self.assertRegex(out, r"(?m)^WARN .*; 1 with no task that writes them \(scenario:w-fs-7-planted\); ")

    def test_strict_accepts_later_rounds_only(self):
        """--strict fails on an id R0a owes (an R0a task's or unassigned) and accepts an id whose
        pending mark names a later round; with the probe homes built and every remaining id given to
        a later round, --strict passes. The planted ids are the item's own extra tests: R0a's own
        three (w-proc-5-host, w-path-6-long-path, w-fs-7-devices) exist."""
        shutil.copytree(os.path.join(REPO, *CP.CASES.split("/")), self.path(CP.CASES))
        os.makedirs(os.path.dirname(self.path(CP.PROBES_MD)))
        with open(self.path(CP.PROBES_MD), "w", encoding="utf-8") as f:
            f.write("# Probes\n\n" + "".join("## {}\n\n".format(p) for p in CP.PLAN_PROBES))
        d = self.doc()
        for iid, tid in (("W-PATH-6", "scenario:w-path-6-planted"),
                         ("W-PROC-5", "scenario:w-proc-5-planted"), ("W-FS-7", "scenario:w-fs-7-planted")):
            self.pend(d, iid, tid, "R0b: planted")
        self.save(d)
        code, out = run(["--check", "--strict"], self.root)
        self.assertEqual(code, 0, out)
        self.assertNotIn("WARN", out)
        self.assertRegex(out, r"(?m)^NOTE 9 test ids pending for a later round, which --strict accepts \(")
        self.assertRegex(out, r"(?m)^CONTRACT-PLATFORM: PASS \(.*; 9 pending, 9 of them for a later round\)$")
        self.pend(d, "W-PATH-6", "scenario:w-path-6-planted", "T10: planted")
        self.pend(d, "W-FS-7", "scenario:w-fs-7-planted", "unassigned: planted")
        self.save(d)
        code, out = run(["--check", "--strict"], self.root)
        self.assertEqual(code, 1, out)
        self.assertRegex(out, r"(?m)^PENDING \(strict\) W-PATH-6 scenario:w-path-6-planted$")
        self.assertRegex(out, r"(?m)^PENDING \(strict\) W-FS-7 scenario:w-fs-7-planted$")
        self.assertNotRegex(out, r"(?m)^PENDING \(strict\) W-(PATH-3|PROC-5|FS-1|FS-3|FS-4|LOCK-1) ")

    def test_pending_round_must_be_the_items(self):
        """A mark for a later round names a round the item's round field names: W-PROC-5 (round R0b)
        put off to RW fails; W-FS-3 (R0b, checked in RW) and W-LOCK-1 (the split checked in RW) pass."""
        d = self.doc()
        self.pend(d, "W-PROC-5", "scenario:w-proc-5-planted", "RW: planted")
        self.pend(d, "W-FS-7", "scenario:w-fs-7-planted", "R1: planted")
        self.save(d)
        self.fails(r"^PENDING ROUND W-PROC-5 scenario:w-proc-5-planted: marked for RW, which the item's round \('R0b'\) "
                   r"does not name; ",
                   r"^PENDING ROUND W-FS-7 scenario:w-fs-7-planted: marked for R1, ")
        code, out = run(["--check"], self.root)
        self.assertNotRegex(out, r"(?m)^PENDING ROUND W-(FS-1|FS-3|FS-4|LOCK-1) ")
        self.reset()
        d = self.doc()
        self.item(d, "W-LOCK-1")["round"] = "R0b"
        self.save(d)
        self.fails(r"^PENDING ROUND W-LOCK-1 scenario:w-lock-1-failure-split: marked for RW, ")

    def test_tag_m_needs_a_windows_run(self):
        """while windows_runs says none yet, a Windows fact tagged M fails unless it was read in the
        repo; once windows_runs names a run, an M fact passes when its from names that run"""
        d = self.doc()
        runs = d["windows_runs"]
        d["windows_runs"] = "none yet: planted"
        self.item(d, "W-LOCK-1")["windows"][0]["tag"] = "M"
        self.item(d, "W-FS-2")["windows"][2]["tag"] = "M"
        self.save(d)
        out = self.fails(r"^TAG M W-LOCK-1: a Windows fact tagged M \(measured\) while windows_runs says none yet; ",
                         r"^TAG M W-FS-2: .*: a POSIX-semantics rename exists",
                         r"^TAG M W-LOCK-4: .*: MSYS \$\$ is an MSYS pid")
        self.assertNotIn("TAG M W-FS-6", out)
        d["windows_runs"] = runs
        self.save(d)
        out = self.fails(r"^TAG M FROM W-LOCK-1: a Windows fact tagged M \(measured\) whose from names no run of "
                         r"windows_runs \(20261101T013126Z, 20261101T024458Z, 20261101T120035Z\): LockFileEx locks")
        self.assertNotIn("TAG M FROM W-LOCK-4", out)
        self.assertNotIn("TAG M FROM W-FS-6", out)
        self.item(d, "W-LOCK-1")["windows"][0]["from"] = "the main run 20261101T013126Z (planted)"
        self.item(d, "W-FS-2")["windows"][2]["from"] = "20261101T120035Z (planted)"
        self.save(d)
        self.assertEqual(run(["--check"], self.root)[0], 0)
        # a date alone is no run id (RUN_ID wants the date and the time): a synthetic one
        d["windows_runs"] = "a PC session of 2000-01-01 (planted, no run id)"
        self.save(d)
        self.fails(r"^TAG M FROM W-LOCK-1: .*\(none named\)")

    def test_notes_and_origin_name_the_items_own(self):
        d = self.doc()
        self.item(d, "W-LOCK-2")["test_notes"] = {"scenario:wait-term": "not one of its tests"}
        self.item(d, "W-LOCK-2")["origin"] = {"owner": "W-LOCK-2 has no owner field"}
        self.save(d)
        self.fails(r"^TEST NOTE STRAY W-LOCK-2 scenario:wait-term: not one of its tests$",
                   r"^ORIGIN STRAY W-LOCK-2 owner: not a field of the item$")

    def test_origin_has_a_reason_and_covers_also(self):
        d = self.doc()
        self.item(d, "W-HOOK-1")["origin"]["today"] = "this file's, not the base text's: "
        self.item(d, "W-HOOK-3")["origin"]["today"] = "this file's, not the base text's: ."
        self.item(d, "W-PROC-5")["origin"]["round"] = "x"
        del self.item(d, "W-PROC-4")["origin"]["also"]
        self.save(d)
        self.fails(r"^ORIGIN FORM W-HOOK-1 today: not `this file's, not the base text's\.\.\.: <reason>` or `the base text's\.\.\.: <reason>`$",
                   r"^ORIGIN FORM W-HOOK-3 today: not `this file's", r"^ORIGIN FORM W-PROC-5 round: not `this file's",
                   r"^ORIGIN ALSO W-PROC-4: `also` has no origin\.also saying which of its entries")

    def test_origin_also_counts_the_entries(self):
        d = self.doc()
        self.item(d, "W-LOCK-1")["origin"]["also"] = "x"
        self.item(d, "W-LOCK-2")["origin"]["also"] = "this file's, not the base text's: ."
        self.item(d, "W-PATH-3")["also"].append("a note of this file's added under a mark that says none is this file's")
        self.item(d, "W-FS-3")["origin"]["also"] = "this file's, not the base text's: entries 1 and 3 of 2 (planted)"
        self.item(d, "W-FS-6")["origin"]["also"] = "this file's, not the base text's: no entry of 2 (planted)"
        self.item(d, "W-MOD-2")["origin"]["also"] = "this file's, not the base text's: entry 1 of 1"
        self.item(d, "W-MOD-3")["origin"]["also"] = "this file's, not the base text's: the link, with no entry numbers"
        self.save(d)
        self.fails(r"^ORIGIN FORM W-LOCK-1 also: not `this file's",
                   r"^ORIGIN FORM W-LOCK-2 also: not `this file's",
                   r"^ORIGIN FORM W-PATH-3 also: says of 3, `also` has 4 entries$",
                   r"^ORIGIN FORM W-FS-3 also: entry numbers \[3\] outside 1\.\.2 or repeated$",
                   r"^ORIGIN FORM W-FS-6 also: a this-file's mark that names no entry$",
                   r"^ORIGIN FORM W-MOD-2 also: no reason after the entry numbers$",
                   r"^ORIGIN FORM W-MOD-3 also: the reason does not start with `entry N of M`")
        self.reset()
        d = self.doc()
        self.item(d, "W-PATH-3")["origin"]["also"] = "the base text's own line: entry 1 of 1 (planted)"
        self.save(d)
        self.fails(r"^ORIGIN FORM W-PATH-3 also: a base-text mark that names this-file entries$")

    def test_rule_and_windows_facts_are_pinned(self):
        with open(os.path.join(REPO, CP.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        self.assertEqual(sorted(PLAN_RULES), sorted(CP.PLAN_ITEMS))
        self.assertEqual(sorted(PLAN_WINDOWS), sorted(CP.PLAN_ITEMS))
        for it in doc["items"]:
            self.assertEqual(it["rule"], PLAN_RULES[it["id"]], it["id"])
            self.assertEqual([(f["fact"], f["tag"]) for f in it["windows"]], PLAN_WINDOWS[it["id"]], it["id"])
        self.assertEqual({it["id"] for it in doc["items"] if "rule" in it.get("origin", {})}, RULE_OWN)
        # the probe session named its runs; a measured fact names one of them (TAG M FROM)
        self.assertEqual(CP.RUN_ID.findall(doc["windows_runs"]), ["20261101T013126Z", "20261101T024458Z", "20261101T120035Z"])

    def test_plan_test_is_the_base_test_text(self):
        with open(os.path.join(REPO, CP.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        self.assertEqual(len(doc["items"]), 35)
        for it in doc["items"]:
            self.assertEqual(it["plan_test"], PLAN_TESTS.get(it["id"]), it["id"])
        self.assertEqual(len(PLAN_TESTS), 19)

    def test_src_pins_the_facts(self):
        """Each change makes a fact of `today` false; the has-texts carry the fact, so --check fails."""
        plants = [("plugin/helper/lib/skills/wait.pm", "local $SIG{INT}  = sub { POSIX::_exit(128 + 2) };",
                   "local $SIG{INT}  = sub { POSIX::_exit(128 + 15) };"),
                  ("plugin/helper/lib/util.pm", "kill 'TERM', $pid; POSIX::_exit(128 + 15) };",
                   "kill 'TERM', $pid; POSIX::_exit(128 + 2) };"),
                  ("plugin/helper/lib/skills/publish.pm", "    my $fh;\n    if (!sysopen($fh, $path, O_WRONLY",
                   "    die \"planted\\n\";\n    my $fh;\n    if (!sysopen($fh, $path, O_WRONLY"),
                  ("src/hooks.json", 'hook PreCompact", "timeout": 5', 'hook PreCompact", "timeout": 1'),
                  ("src/launcher.tmpl", "-e 'END { $? = 0 } my $main", "-e 'my $main")]
        for rel, old, new in plants:
            with open(self.path(rel), encoding="utf-8") as f:
                t = f.read()
            self.assertIn(old, t, rel)
            with open(self.path(rel), "w", encoding="utf-8") as f:
                f.write(t.replace(old, new, 1))
        self.fails(r"^SRC W-PROC-4 plugin/helper/lib/skills/wait\.pm:67-68: \[.*POSIX::_exit\(128 \+ 2\).*\] not in the lines",
                   r"^SRC W-PROC-4 plugin/helper/lib/util\.pm:645,664-667: \['POSIX::_exit\(128 \+ 15\)'\] not in the lines",
                   r"^SRC W-FS-3 plugin/helper/lib/skills/publish\.pm:550,557: ",
                   r"^SRC W-HOOK-3 src/hooks\.json:7,14,22,28-30,37,44,51,58,65,72: lines 7 hold none of ",
                   r"^SRC W-HOOK-1 src/launcher\.tmpl:\d+-\d+: \['END \{ \$\? = 0 \}'\] not in the lines cited$")

    def test_plan_test_is_required(self):
        d = self.doc()
        del self.item(d, "W-ENC")["plan_test"]
        self.item(d, "W-PROC-3")["plan_test"] = ""
        self.save(d)
        self.fails(r"^SCHEMA \$\.items\[\d+\]: lacks plan_test$",
                   r"^SCHEMA \$\.items\[\d+\]\.plan_test: shorter than 1$")
        with open(os.path.join(REPO, CP.CONTRACT), encoding="utf-8") as f:
            doc = json.load(f)
        self.assertEqual(self.item(doc, "W-ENC")["plan_test"], "non-ASCII and emoji argv; a non-ASCII hook payload")
        self.assertIsNone(self.item(doc, "W-PROC-3")["plan_test"])

    def test_src_in_the_repo_root_and_shim(self):
        with open(self.path("src/hooks.json"), encoding="utf-8") as f:
            t = f.read()
        with open(self.path("src/hooks.json"), "w", encoding="utf-8") as f:
            f.write(t.replace('hook SubagentStop", "timeout": 3', 'hook SubagentStop", "timeout": 1'))
        with open(self.path(".gitattributes"), "w", encoding="utf-8") as f:
            f.write("# planted: no eol line\n")
        self.fails(r"^SRC W-HOOK-3 src/hooks\.json:7,14,22,28-30,37,44,51,58,65,72: lines 58 hold none of \[.hook PreCompact\", ",
                   r"^SRC W-FS-6 \.gitattributes:4,6: lines 4 outside \.gitattributes \(1 lines\)$")

    def test_probe_heading_with_two_ids(self):
        os.makedirs(os.path.dirname(self.path(CP.PROBES_MD)))
        with open(self.path(CP.PROBES_MD), "w", encoding="utf-8") as f:
            f.write("# Probes\n\n## P-W1a and P-W1b\n\n" + "".join("## {}\n\n".format(p) for p in CP.PLAN_PROBES[2:]))
        code, out = run(["--check"], self.root)
        self.assertNotIn("TEST MISSING", out)
        self.assertNotIn("probe:P-W1b: tests/windows", out)
        self.assertEqual(CP.probe_headings(self.root), set(CP.PLAN_PROBES))

    def test_stale_form(self):
        doc = self.doc()
        with open(self.path(CP.CONTRACT), "w", encoding="utf-8") as f:
            json.dump(doc, f, indent=2, ensure_ascii=False)
        self.fails(r"^STALE tests/contract/platform\.json: not in --write form$")
        self.assertEqual(run(["--write"], self.root)[0], 0)
        self.assertEqual(run(["--check"], self.root)[0], 0)

    def test_unreadable(self):
        with open(self.path(CP.CONTRACT), "w", encoding="utf-8") as f:
            f.write("{not json")
        self.fails(r"^UNREADABLE: ")


PERL_OS_BRANCHES = r"""
use strict; use warnings;
my ($repo, $dir) = @ARGV;
unshift @INC, "$repo/plugin/helper/lib";
require skills::prune;
# cache.pl runs itself when loaded, so its bar_opts is read from the file and compiled alone
my $src = do { local (@ARGV, $/) = ("$repo/plugin/helper/cmd/cache.pl"); <> };
my ($sub) = $src =~ /^(sub bar_opts \{.*?^\})/ms or die "no bar_opts in cmd/cache.pl\n";
eval "package cmd_cache; $sub; 1" or die $@;
for my $os (qw(darwin msys cygwin MSWin32 linux)) {
    local $^O = $os;
    my %plain = do { local $ENV{WT_SESSION}; local $ENV{LC_ALL} = 'en_US.UTF-8'; cmd_cache::bar_opts({}) };
    my %wt = do { local $ENV{WT_SESSION} = '1'; local $ENV{LC_ALL} = 'en_US.UTF-8'; cmd_cache::bar_opts({}) };
    my $id = skills::prune::_id($dir);
    printf "%s fold=%d parts=%s id=%s ascii=%d ascii_wt=%d\n", $os, skills::prune::_fold_os(),
        join('/', @{ skills::prune::_text_parts('/C/Data') }), defined $id ? 'yes' : 'none', $plain{ascii}, $wt{ascii};
}
"""


class PerlOsBranches(unittest.TestCase):
    """Review: the three OS branches of W-PATH-3 and W-ENC had only tests pending for RW. Perl's
    own code runs here under each $^O (a plain variable Perl lets a process set): prune's case
    folding (_fold_os, skills/prune.pm:398, used by _text_parts at :413) and MSWin32 identity
    fallback (_id, :434), and cache --bar's MSYS ASCII fallback (bar_opts, cmd/cache.pl:51-52), so a
    change to any branch fails here on this Mac; the Windows route's scenarios stay RW's."""

    def test_each_platform_branch(self):
        import subprocess
        tmp = tempfile.mkdtemp(prefix="perl-os-")
        try:
            script = os.path.join(tmp, "branches.pl")
            with open(script, "w", encoding="utf-8") as f:
                f.write(PERL_OS_BRANCHES)
            r = subprocess.run(["/usr/bin/perl", script, REPO, tmp], capture_output=True, text=True, timeout=60,
                               env={"PATH": "/usr/bin:/bin", "HOME": tmp})
        finally:
            shutil.rmtree(tmp, ignore_errors=True)
        self.assertEqual(r.returncode, 0, r.stderr)
        got = {ln.split()[0]: dict(x.split("=", 1) for x in ln.split()[1:]) for ln in r.stdout.splitlines()}
        want = {"darwin": ("1", "c/data", "yes", "0"), "msys": ("1", "c/data", "yes", "1"),
                "cygwin": ("1", "c/data", "yes", "0"), "MSWin32": ("1", "c/data", "none", "0"),
                "linux": ("0", "C/Data", "yes", "0")}
        for os_name, (fold, parts, ident, ascii) in want.items():
            with self.subTest(os=os_name):
                g = got[os_name]
                self.assertEqual((g["fold"], g["parts"], g["id"], g["ascii"], g["ascii_wt"]),
                                 (fold, parts, ident, ascii, "0"))
        # the items name this test, and their src pins the lines it runs
        with open(os.path.join(REPO, "tests", "contract", "platform.json"), encoding="utf-8") as f:
            items = {i["id"]: i for i in json.load(f)["items"]}
        for iid in ("W-PATH-3", "W-ENC"):
            self.assertTrue(any("PerlOsBranches" in a for a in items[iid]["also"]), iid)


if __name__ == "__main__":
    unittest.main()
