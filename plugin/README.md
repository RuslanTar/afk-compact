# afk-compact

When a Claude Code session compacts, afk-compact asks Claude Code's own summarizer for a handoff instead of a plain summary. It keeps a read-only copy of every summary, checks that the summary has the expected shape, and gives the next turn a short resume block. It also adds six skills: `/afk-compact:handoff`, `/afk-compact:resume`, `/afk-compact:status`, `/afk-compact:report`, `/afk-compact:settings` and `/afk-compact:prune`.

> [!NOTE]
> Early version (0.x). Some paths, such as a machine with managed settings, have not run live yet; see [Limits](#limits). This page describes the design and reports no measurements; the only numbers from use are the counts of the author's own sessions under Limits.

This file is the full reference. The same pages, one by one, and the comparison with Claude Code's own compaction are on the project page: https://github.com/RuslanTar/afk-compact

## Contents

- [Getting started](#getting-started)
- [Installation](#installation)
- [How it works](#how-it-works)
- [Usage](#usage)
- [Handoffs and resume](#handoffs-and-resume)
- [Configuration](#configuration)
- [Idle compaction](#idle-compaction)
- [Keeping the cache warm while jobs run](#keeping-the-cache-warm-while-jobs-run)
- [Near a usage limit](#near-a-usage-limit)
- [The cache state in your status line](#the-cache-state-in-your-status-line)
- [Background jobs](#background-jobs)
- [Safety and approvals](#safety-and-approvals)
- [Handoffs in git (repo mode)](#handoffs-in-git-repo-mode)
- [Questions for your queue](#questions-for-your-queue)
- [Restart on update (beta, opt-in)](#restart-on-update-beta-opt-in)
- [What it writes on your machine](#what-it-writes-on-your-machine)
- [Upgrading](#upgrading)
- [Privacy and logs](#privacy-and-logs)
- [Compatibility](#compatibility)
- [Limits](#limits)
- [Troubleshooting](#troubleshooting)
- [FAQ](#faq)
- [Design principles](#design-principles)

## Getting started

This page takes you from nothing to a first compaction, a handoff and a resume. It takes a few minutes; nothing here needs a setting changed.

### Before you start

You need Claude Code 2.1.287 or newer (the one-line install below needs 2.1.292 or newer) and perl 5.28 or newer (already on macOS, Debian and Ubuntu). `git` is optional. The full list is in [Requirements](#requirements).

### Install in one line

At the prompt of a terminal session:

```
/plugin install afk-compact --marketplace RuslanTar/afk-compact
```

Answer `y` to add the marketplace, pick a scope (user scope is first), then review the settings screen: every setting has a working default, so you can accept it as it is. From a shell, in the desktop app, on an older Claude Code, and for updates, see [Install](#install).

### Check that it works

Run this in a session:

```
/afk-compact:status
```

On a fresh install it starts like this (your plugin folder and times differ):

```
ok: no compactions this session, no open alerts
watcher: true · logs 2 KB in 1 sessions · share: /afk-compact:report · off: watcher = false in /config
notice: afk-compact: local compaction logs are on (content-free; nothing is sent). To share them: /afk-compact:report. To turn them off: set watcher to false in /config.
plugin: 0.1.9 · <plugin folder>
thresholds: no mod row yet (settings: target 400000 · soft max 600000 · min_window 329000)
```

- The first line is the verdict: saved copies and open alerts. After the first compaction it also shows that compaction's verdict and the copy's path.
- `min_window 329000` is the smallest context window on which the plugin starts compactions of its own with the default settings. Native auto-compaction and `/compact` are shaped on any window; see [Limits](#limits).
- `no mod row yet` is normal before the first turn: the plugin's module (see [Terms](#terms)) has not reported in this session yet.
- If status prints `REFUSED: helper-runtime`, see [Troubleshooting](#refused-helper-runtime-or-no-perl).

### Your first compaction

To see it now, run `/compact` in a session with some history. Otherwise you do not start anything: the next time Claude Code compacts, whether on its own, by your `/compact`, or by the plugin at a clean turn end past `compact_target_tokens`, this happens:

1. The plugin adds its handoff instructions to the request. Claude Code's own summarizer writes the summary; the plugin never edits it and never blocks the compaction.
2. A read-only copy of the summary is saved and checked. You see one line, for example `afk-compact: compaction ok · copy saved`, with `· handoff <file>` and `· 2 jobs running` added when they apply. If the summary is not in handoff form, the line says so and names the verdict. A summary without the plugin's marker is not saved as text: the line then says `pointer saved` (see [Pointers](#pointers-files-without-the-summary-text)).
3. The next turn gets one short [resume block](#terms), and the first reply opens with one status line before any tool call: `Resumed · step 1: <the summary's Step 1>`.

Run `/afk-compact:status` again to see the verdict and the copy's path. The detail is in [The path of one compaction](#the-path-of-one-compaction).

### Write a handoff, clear, resume

A handoff is a file that a fresh session can resume from. To use one:

1. Run `/afk-compact:handoff`. It writes the file and ends with `✓ Handoff saved: <path>`. In the default permission mode Claude Code asks before the first write; to stop the prompt add `Edit(~/.local/state/afk-compact/**)` to `permissions.allow` in your user settings ([details](#write-prompts-for-the-plugin-folders)).
2. Run `/clear`, or start a new session. After `/clear` the plugin does nothing on its own.
3. Run `/afk-compact:resume`. It finds the newest handoff for this repository and ticket or topic, checks its claims against the live state, reports drift, and continues with the next step.

See [Usage](#skills) for all six skills and [Handoffs and resume](#what-a-handoff-contains) for what a handoff holds.

### Where your files are kept

Everything stays on your machine, in a private store outside any repository:

| Where (defaults) | What |
|---|---|
| `~/.local/state/afk-compact/handoffs/<repo>/<ticket-or-topic>/compact/` | Read-only copies of summaries (`<ticket-or-topic>`: a ticket id from the branch name, else a topic the handoff names, else `general`; see Bucket in [Terms](#terms)) |
| `~/.local/state/afk-compact/handoffs/<repo>/<ticket-or-topic>/` | Handoff files and their evidence |
| `~/.local/state/afk-compact/handoffs/.watch/` | Content-free logs |
| `~/.local/state/afk-compact/disposable/<YYYY-MM-DD>/` | Evidence copies, one folder per compaction |

The full table is in [What it writes](#what-it-writes-on-your-machine). In the default permission mode, a write to these folders asks until you allow it; see [Write prompts for the plugin folders](#write-prompts-for-the-plugin-folders).

### Next pages

- [How it works](#how-it-works): what the plugin does around a compaction.
- [Idle compaction](#idle-compaction) and [keep-warm](#keeping-the-cache-warm-while-jobs-run): what happens while a session sits idle.
- [Settings](#settings): every option, with its default.
- [Troubleshooting](#troubleshooting) and the [FAQ](#faq).

## Installation

### Requirements

- Claude Code **2.1.287** or newer (mods). The one-line install below needs **2.1.292** or newer. This version was tested against **2.1.358**; the `PermissionDenied` and `StopFailure` hooks are not yet checked on older versions.
- **Perl 5.28** or newer, using only modules that ship with every perl. It is already on macOS and on Debian and Ubuntu (slim images too). On Alpine, run `apk add perl` first; on a minimal Fedora image, `dnf install perl-interpreter`.
- `git` for the git measurements. On a Mac without the Command Line Tools, the plugin skips git rather than open the install dialog.
- Claude Code in a terminal, or a local session of the desktop app (the desktop app runs Claude Code headless, where the plugin compacts by running `/compact`; not yet checked live there, see [Limits](#limits)). claude.ai is not tested. In one check in Cowork (2026-10-30, plugin 0.1.0) an uploaded copy was accepted, its hooks ran and `/afk-compact:status` worked, but no compaction was tried.

### Install

At the prompt of a terminal session:

```
/plugin install afk-compact --marketplace RuslanTar/afk-compact
```

From a shell:

```
claude plugin install afk-compact --marketplace RuslanTar/afk-compact
```

On Claude Code 2.1.287 to 2.1.291, which have no `--marketplace` flag, add the marketplace first, then install from it:

```
/plugin marketplace add RuslanTar/afk-compact
/plugin install afk-compact@afk-compact
```

In the desktop app, where `/plugin` does not run: click **+** next to the prompt box, then **Plugins**, **Add marketplace** with `RuslanTar/afk-compact`, then **Add plugin**.

Answer `y` to add the marketplace, pick a scope (user scope is first), then review the settings screen. Every setting has a working default (see [Settings](#settings)); `/afk-compact:settings` goes through them later, section by section.

### Check the install

To check the install, run `/afk-compact:status` in a session. It prints the effective thresholds and, after the first compaction, its verdict and the copy's path.

### Update

Auto-update is off for third-party marketplaces. Update by hand, then reload open sessions (or start a new one):

```
claude plugin update afk-compact
```

```
/reload-plugins
```

A session keeps the plugin copy it loaded until it reloads.

#### When sessions run different versions

When sessions started later run another version (an update, or a rollback), the session says so in one line, `this session runs 0.1.2; sessions started since 2026-11-01 14:02 +0200 run 0.1.3: /reload-plugins`: in `/afk-compact:status` (which always shows the session's version and plugin folder), in the resume block after a compaction, and in `/afk-compact:handoff`'s report.

- The other version is the one the newest session start on this machine loaded from the same install: a project pinned to another version (a project-scope install) is compared only with sessions of that project, and a `--plugin-dir` copy only with sessions of that folder.
- There is no line when that start is more than 7 days old, or when this session's copy was installed after it.
- Both sessions need 0.1.3 or later: an older session neither records its start nor shows the line, so the first notice comes with the first update after 0.1.3 while a 0.1.3 session still runs.

#### When an update replaces the copy a session runs

When an update or an uninstall replaces the copy a session runs, Claude Code marks that copy in its plugin cache (and removes it 14 days later), and from 0.1.4 on the session says so at once, with no later session start needed: `this session runs 0.1.4, replaced by an install at 2026-11-01 14:02 +0200: /reload-plugins` (beside a newer start, both parts in one line). After `/reload-plugins` the session runs the new copy, which carries no mark, and the line goes.

#### The smoke check after a Claude Code update

After a Claude Code update, `/afk-compact:status` may say a check is due and offer a user-run `! "<plugin folder>/scripts/afk-compact-store" smoke`, printed with the real folder. It validates the plugin, runs its offline tests, and checks the Claude Code binary and its type declarations against what this release recorded from an earlier Claude Code.

- In the binary it looks for the strings the plugin relies on, and fails when a rare string is gone. A rare string is one the tested binary holds at least once and at most a few times (the recorded limit is `rare_max` in `assets/canary-baseline.json`). All of them are: the compaction experiment's flag and its environment variable, `CLAUDE_CODE_EXECPATH`, the PreCompact hook's stdout notice and the two idle-compaction notices.
- How often a binary holds a string follows how Claude Code was built: 2.1.333 holds one of them once more than 2.1.325, the version the counts were recorded on, and 2.1.340 and later hold each of them once. A count that changed but is not 0 prints an `info c8` line and does not fail.
- In the type declarations it fails when one the plugin uses differs from the recorded one. The form in which Claude Code 2.1.333 and later declare the plugin store is known and passes: the calls the plugin makes are the same.
- The type declarations come from Claude Code's built-in plugin-authoring skill, which writes them to a temporary folder when it loads; Claude Code clears that folder after a few days. If smoke says none were found, type `/plugin-authoring` once in any session (it costs one model turn), then run smoke again while that session is open (or pass `--types FILE`).

### Uninstall

```
claude plugin uninstall afk-compact
```

Uninstalling removes the hooks and skills. It leaves your handoffs, copies, evidence and logs in place; see [What it writes](#what-it-writes-on-your-machine) to remove them.

#### What an uninstall leaves behind

It also leaves `~/.local/state/afk-compact/bin/afk-compact-store`, the fixed path a [status line](#the-cache-state-in-your-status-line) calls, which keeps running the old copy of the plugin:

- a copy in Claude Code's plugin cache until Claude Code deletes that folder, then it prints nothing;
- a copy read in place from a local folder marketplace for as long as that folder exists, since Claude Code never deletes it.

Delete it and remove the call from your status line.

## How it works

### Terms

The names these pages use. Each links to the page that explains it in full.

| Term | Meaning |
|---|---|
| **Native auto-compaction** | Claude Code's own compaction when the context nears its limit. The plugin never turns it off; it is the backstop. |
| **Native idle compaction** | Claude Code's own idle compaction of a long conversation you stepped away from. See [Idle compaction](#idle-compaction). |
| **Plugin idle compaction** | afk-compact's own idle compaction (`idle_compact`), where native idle compaction is off in your settings or did not run. See [Idle compaction](#idle-compaction). |
| **Idle handoff turn** | One turn the plugin gives the model to write a handoff before the cache of an idle session expires. It does not compact. See [Idle compaction](#idle-compaction). |
| **Plugin compaction** | A compaction the plugin starts itself: at a clean turn end once the context passes `compact_target_tokens` (the **planned compaction**), or one of its idle compactions. |
| **Mod** | The plugin's module that Claude Code loads. It adds the handoff instructions to each compaction, starts plugin compactions, and usually delivers the resume block. |
| **Hooks** | The plugin's classic command hooks (`PreCompact`, `PostCompact`, `SessionStart` and six more). They save the copies and take over when the mod's hook does not run. See [What it writes on your machine](#what-it-writes-on-your-machine). |
| **Helper** | One program in the plugin folder, `scripts/afk-compact-store`, that the hooks, the mod and the skills call. It needs perl 5.28 or newer. |
| **Handoff** | A note a fresh session can pick the work up from: your constraints in your words, approvals, decisions, work in flight, open questions and one exact next step (Step 1). Every compaction summary is asked for in this form, and `/afk-compact:handoff` writes one as a file. See [Handoffs and resume](#handoffs-and-resume). |
| **Saved copy** | A read-only copy of one compaction summary, with the session, branch, commit, trigger and verdict, written once and never edited. |
| **Resume block** | The short block the first turn after a compaction gets: the saved copy's path, fresh git and background-work facts, and an unanswered question if there was one. |
| **Ledger** | Numbered lines that every handoff is told to copy unchanged, and so is every summary with the experimental `rulings_pages` setting off (with it on, see [Limits](#rulings-pages-experimental)): `U-` your constraints and asks, `D-` decisions, `X-` rejected options. `B-` lines list the work in flight. See [Usage](#usage). |
| **Verdict** | One word per compaction that says whether the summary came back complete and in handoff form: `ok`, `ok-trailer`, `ok-unclosed`, `truncated`, `unshaped`, `scope-leak` or `stale`; with `summary_form: native` or `native-plus`, `native`, which says only that there is a summary. |
| **Marker and sentinel** | A one-time marker at the top of the summary and an end line at its bottom. The verdict is read from them. |
| **Nudge** | One note added to a tool result in a long turn, past `compact_soft_max_tokens`, asking the model to reach a stopping point. See [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt). |
| **Last cycle** | A nudged cycle that is not followed by an automatic continue right away: halt mode, the hourly cap, or auto-continue off. With `handoff_turn` on, the model writes a handoff first. See [Handoffs and resume](#handoffs-and-resume). |
| **Halt mode** | After two bad verdicts in a row, a compaction loop or the hourly cap: a pause with no auto-continue and no plugin compactions. It ends by itself, or at your next message. See [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt). |
| **Keep-warm** | While one of the session's own background jobs runs, a hidden one-word request about every 50 minutes keeps the one-hour prompt cache warm. See [Keeping the cache warm while jobs run](#keeping-the-cache-warm-while-jobs-run). |
| **Consent key** | One of the six settings that let the plugin act without asking. They are read from your user settings file only. See [Consent keys](#consent-keys). |
| **Protective list** | `prod_patterns`, `secret_extra_rules` and `protected_branches`: lists that can only make the plugin ask or withhold more. See [Protective lists](#protective-lists). |
| **Explicit gate** | A deploy, a change to an environment, its secrets or production data, infrastructure, a force-push or a rewrite of published history, a branch, tag or recursive delete, or a push to a branch you listed in `protected_branches`. It always asks again after a compaction. See [Safety and approvals](#safety-and-approvals). |
| **Repo mode** | An opt-in export of each published handoff into a repository, when both your settings and the repository agree. See [Handoffs in git](#handoffs-in-git-repo-mode). |
| **Bucket** | The folder for one repository and one ticket or topic: `<repo>/<ticket-or-topic>` under the handoff folder. |
| **Evidence** | Copies of temp files a session cited, kept so a later session can still read them. Automatic copies go to dated folders under the disposable folder (`disposable_root`); a handoff's own go beside it. See [Pruning old evidence](#pruning-old-evidence). |

### What it does

- **Shapes every compaction.** Native auto-compaction, a manual `/compact` (your note comes first and wins), and compactions the plugin starts itself all get the same handoff instructions. Subagent compactions get a shorter subagent form.
- **Compacts at a clean turn end.** When the context passes a target size and a turn has ended normally, the plugin can compact before native auto-compaction cuts in mid-task. Past a higher soft maximum, it adds one checkpoint nudge to a tool result.
- **Keeps a copy of every summary.** Each copy is written once, read-only, with frontmatter taken from the plugin's own records (session, branch, commit, trigger, verdict, the plugin version and folder that saved it), never from the summary text.
- **Checks the result.** A one-time marker at the top of the summary and a sentinel at the end show whether the summary is complete and in handoff form. The result is one verdict per compaction.
- **Delivers the resume block once.** After a compaction, the next turn gets one short block: the saved copy's path, a fresh git and project-state measurement, and a fallback note when the summary is not in handoff form. When the last turn ended on a question you have not answered (in its text, or in a question dialog that timed out), the block quotes that question, so it is in front of you when you return. See [Handoffs and resume](#handoffs-and-resume).
- **Copies evidence.** Temp files that the session cited are copied to a dated disposable folder, with caps and secret checks, so nothing the next window needs lives only in a temp folder.
- **Writes a handoff before a last compaction.** When a run does not go on right away (the hourly limit is reached, or auto-continue is off or halted), the plugin asks for one more turn that writes a handoff while the full context is still there. See [The handoff turn of a last cycle](#the-handoff-turn-of-a-last-cycle). By default it does the same before each planned compaction; see [The handoff turn before a planned compaction](#the-handoff-turn-before-a-planned-compaction).
- **Handles idle compactions.** With `"idleCompaction": false` in your Claude Code settings, the plugin compacts a long idle session itself (plugin idle compaction), about 54 minutes after its last request and before the prompt cache expires, so in sessions that read your `~/.claude/settings.json` idle compaction runs only where the plugin is enabled (terminal sessions; headless and Desktop: see [Limits](#limits)). When Claude Code compacts an idle session itself (native idle compaction), the summary is shaped the same way. Either way the resume block is measured again when you come back. See [Idle compaction](#idle-compaction).
- **Re-checks lost background jobs.** A background shell that is gone after the session ended is re-checked from facts the plugin recorded. A read-only job, or one you allowlisted, may start again by itself; everything else asks. See [Lost background jobs](#lost-background-jobs).
- **Exports to a repository, only if both sides agree.** The private store stays the default. A repository can also receive a portable copy of each published handoff. See [Handoffs in git](#handoffs-in-git-repo-mode).
- **Watches, never acts.** A shadow watcher writes content-free rows for every compaction, nudge, continue and resume, and raises alerts in `/afk-compact:status`. The rows stay on your machine; `/afk-compact:report` bundles them into a zip that you can send yourself. See [Watcher](#watcher).

### The path of one compaction

```mermaid
flowchart TD
  A["Compaction starts<br/>native auto, /compact, or the plugin at a turn end"] --> B["Mod adds the handoff instructions<br/>session.compact hook, or its own compact call<br/>with a one-time marker, recorded first"]
  A -.->|mod hook held by policy| C
  B --> C{"Classic PreCompact hook:<br/>our marker with a record?"}
  C -- yes --> D["prints nothing"]
  C -- no --> E["prints the fallback instructions<br/>with a marker of its own"]
  D --> F["Claude Code's own summarizer<br/>writes the summary"]
  E --> F
  F --> G["PostCompact hook and mod after-step<br/>read-only copy, verdict, evidence copies"]
  G --> H["Resume block, delivered once<br/>prompt context, SessionStart or the continue text"]
```

1. **Trigger.** Claude Code compacts on its own, you run `/compact`, or the plugin compacts at a clean turn end once the context passes `compact_target_tokens`.
2. **Shaping by the mod.** The plugin's module (a Claude Code mod) appends the handoff instructions to the compaction request; for the compactions it starts itself, it passes them in its own compact call, because Claude Code skips the caller's hook for those. They carry a marker with a fresh nonce, and the plugin records that nonce before the summarizer runs.
3. **Classic fallback.** A classic `PreCompact` command hook runs on every compaction. If it finds the marker and its record, it stays silent. Otherwise it prints the same instructions with its own nonce, so the summary is shaped even when the mod's hook did not run.
4. **Summary.** Claude Code's own summarizer writes the summary. The plugin never edits a summary and never blocks a compaction.
5. **Copy and verdict.** The `PostCompact` hook saves the copy first; the mod saves it only if that did not happen. Both use the same file name, so there is one copy. The marker and sentinel give the verdict: `ok`, `ok-trailer`, `ok-unclosed`, `truncated`, `unshaped`, `scope-leak` or `stale`. `ok-unclosed` is a summary with every required section through its last one (Next steps) but no closing line. It counts as ok: no fallback note, and it never counts toward halt mode. The copy, the log and `/afk-compact:status` show the word. A summary cut off inside its body is still `truncated`.
6. **Resume.** The first channel that claims the compaction delivers the resume block: the mod's prompt context, the classic `SessionStart` hook, or the auto-continue text. After a compaction the plugin started itself, a turn that starts before the block is ready (a background job's result, say) waits for it, up to 7 seconds; past that, the next prompt carries it. A turn-end check at `Stop` saves anything both savers missed and logs what is still open.

### With Claude Code's own summary form

With `summary_form: native` (the default is `handoff`) the plugin sends nothing with a compaction request, whoever starts it: your own `/compact` with a note goes through as you typed it, and the plugin's planned and idle compactions ask for a plain one. What changes around it:

- **Copy.** The text of the summary is not saved, because it lists all your messages. Each compaction gets a pointer instead: a file with measured facts (time, trigger, length, checksum) and the path of Claude Code's transcript, which has the full summary until Claude Code deletes it (see [Pointers](#pointers-files-without-the-summary-text)). The plugin knows the form from the record it writes just before the compaction, not from a marker in the text. When a subagent compacts at the same time and the hook's data does not say whose summary it is, the plugin waits for proof at a turn's end instead of guessing.
- **Verdict.** `native` means that there is a summary and it is not empty. It does not mean checked: nothing in the text is read. Only two empty summaries in a row pause the plugin.
- **After the compaction** the model gets a short note of measured facts, at most 1,200 characters and without any instruction: that the compaction came in the middle of a turn, that the plugin's automation is paused, a merge or rebase in progress, background tasks still listed as running, a loop skill that is clearly live with the command that starts it again, a question of the last turn nobody answered, a handoff saved just before, and where earlier summaries are. What could not be measured, on a very busy machine say, is named in it, and measured again when the note is delivered. With nothing to say there is no note.
- **Continues** come as in the plugin's form (see [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt)), with two differences. The plugin cannot read whether the work is finished, so a continue can also come when nothing is left to do; its text tells the model to stop in one line then. And after a turn that ended with a question to you none comes, because the plugin cannot see that another step could start. The text names the next step instead of Step 1 and says that it approves nothing.
- **What goes away:** the resume rules, the `Resumed · step 1` line, the `U-`, `D-` and `X-` lines, checked approvals after a compaction, the handoff turn before a planned compaction, and the away digest. `/afk-compact:handoff` and `/afk-compact:resume` work as before.

#### The added instruction

`summary_form: native-plus` is `native` with one difference: the plugin adds this text to Claude Code's own request.

> Write every section above in full. Where an earlier summary in this conversation gives a decision, a rejected or failed option, or a user rule that still holds, carry it over together with its reason, and do the same for new ones. Never drop a reason to save space. Never replace an item with a pointer or a range of ids. Leave out what was replaced or is finished.

- **When.** Every compaction of the main conversation without a note of yours: `/compact` alone, Claude Code's automatic and idle ones, one in the middle of a turn, and the plugin's own. When the hook's data does not say whose compaction it is and the plugin's module has a subagent's under way, nothing is added. Without the module (see [Terms](#terms)) only a subagent that the hook's data names is left out: another one's compaction can look like the main conversation's and gets the text too.
- **Your note.** When you type a note after `/compact`, the plugin adds nothing: the request is Claude Code's own with your note. In live tests the instruction kept reasons that a note had asked to leave out.
- **Who adds it.** The plugin's module adds it to a `/compact`, and the `PreCompact` hook to the other compactions. Claude Code writes what a hook prints during a `/compact` into the conversation, where the model would read the text again at every later turn. Without the module the hook adds it to a `/compact` too, and it stays there.
- **When the hook cannot run,** the compaction is a plain `native` one, never one in the plugin's form.
- **What it does not promise.** It is a request to the model, which can still leave something out. The summaries can be longer.

Everything else on this page about `native` holds for `native-plus` too: the copy, the verdict `native`, the note of measured facts and what goes away.

### When the plugin acts beside Claude Code's compaction

The plugin adds its own steps around Claude Code's compaction; it does not replace it. On a model with a 1M-token window and the default settings:

```
Size of one main conversation (1M-token window, default settings)

0 ─────────────── 400K ───────────── 600K ──────────────────── ~967K ──── 1M
                    │                  │                          │
                    │                  │                          └─ Claude Code's own auto-compaction:
                    │                  │                             unchanged, the backstop
                    │                  └─ a turn still running here gets one nudge
                    │                     to reach a stopping point (compact_soft_max_tokens)
                    └─ the plugin compacts at the next clean turn end (compact_target_tokens);
                       by default the model first writes a handoff (precompact_turn)
```

- Every compaction on this line, the plugin's and Claude Code's, gets the same handoff instructions, a saved copy, a verdict and a resume block.
- Claude Code compacts at about 967K tokens on models with a native 1M window ([Claude Code docs](https://code.claude.com/docs/en/model-config#default-auto-compact-thresholds)). The plugin keeps its own points below that; [How the thresholds are clamped](#how-the-thresholds-are-clamped) has the rules.
- On windows under about 329K tokens with the defaults (200K models, for example), plugin compactions and the nudge are off. Claude Code compacts as usual, and the plugin still shapes, saves, checks and resumes each compaction it runs.

### The idle timeline

What happens to a long main conversation that sits idle on the one-hour prompt cache, counted from its last request. The sizes are the defaults (200,000 tokens, the idle-compaction minimum).

```
Minutes after the last request (one-hour prompt cache)

Nothing running:
0 ───────────────────── ~49 ────────── ~54 ──────── 55.5 ───────── 60
                          │              │            │             │
                          │              │            │             └─ the cache expires
                          │              │            └─ the plugin checks: no compaction since
                          │              │               the turn ended? Plugin idle compaction now
                          │              └─ native idle compaction (Claude Code's own), shaped;
                          │                 with "idleCompaction": false, plugin idle compaction
                          └─ the idle handoff turn, only where neither compaction runs

A background job of the session still running (keep-warm):
0 ─────────────────────── ~50 ──────────── ~100 ─────────── ... up to keep_warm_hours (6 h)
                            │                │
                            └─ hidden request └─ again: the cache stays warm for the job's result
```

- **Nothing running.** With a default install, native idle compaction runs and the plugin shapes it. When it did not run by minute 55.5, plugin idle compaction compacts while the cache is still warm, also while agents run once keep-warm is off or has stopped (next item). With `"idleCompaction": false` in your Claude Code settings, the plugin compacts at about 54 minutes instead, so idle compaction runs only in terminal sessions where it is enabled. The idle handoff turn runs only where neither compaction does (for example below the idle-compaction minimum when you lower `idle_handoff_min_tokens`, or with `idle_compact: false`): about 49 minutes in with `"idleCompaction": false`, else at the 55.5-minute check.
- **A background job running.** While one of the session's own agents, workflows or background shells runs, keep-warm sends a hidden one-word request about every 50 minutes, and plugin idle compaction and the idle handoff turn wait. The turn the job's result opens then reads the conversation from a warm cache. Keep-warm does not stop Claude Code's own idle compaction: a conversation at its idle minimum (200,000 tokens by default) or more, on the one-hour cache, is still compacted at about 54 idle minutes while keep-warm is on. In such a gap the first request comes at about minute 55 instead, and only when Claude Code did not compact; the later ones follow about every 50 minutes. To have keep-warm carry those gaps instead, set `"idleCompaction": false` in your Claude Code settings. When `keep_warm_hours` runs out with an agent, a workflow or a working teammate still open, plugin idle compaction runs while the cache is warm.
- **On your return.** The first turn gets an idle resume block, measured again when it is more than 10 minutes old.
- The details, every skip rule and the cost are in [Idle compaction](#idle-compaction), [Keeping the cache warm while jobs run](#keeping-the-cache-warm-while-jobs-run) and [Near a usage limit](#near-a-usage-limit).

### Nudge, auto-continue and halt

- The nudge is added once per main turn, to a main-agent tool result, never to a subagent's or a denied call's.
- After a compaction that a nudge led to, and after every planned compaction, the plugin submits one short continue note, so the work goes on without you. The note also comes when a nudge announced a compaction that then does not come, or when Claude Code itself compacted in the middle of the nudged turn. It sends none when the turn did not end normally, when the summary says the work is finished, when the turn ended with a question to you and no other step can start (a checkpoint block in the same answer whose Step 1 can start counts more than the question), when you typed or a turn ran meanwhile, after `/clear`, or when the hourly cap is used up. A message you type into the running turn takes back what that turn was told: a continue follows only if the turn's answer has the checkpoint block the nudge asks for and its Step 1 is work that can start. Nor does one follow a turn of your own prompt that made no tool call and gives no such block. A full context is still compacted. Whether you asked to stop is for the model to judge, which has your message or its summary in view: every continue tells it to end the turn in one line if you did, and to follow your message first if you wrote during the last turn. An automatic prompt that the model answers without a tool call, a continue or the request for a handoff, is the last one: no other continue and no handoff turn follows by itself, also not when the session is idle, and a pause does not resume. Only a background result that came into such a handoff turn still brings one continue. The note says that an open question or approval blocks only the steps that depend on it, and that a recorded approval covers only the action and the targets it names. When nothing can start, the session says in one short line whether the work waits for a job or for you; a continue's turn with at most three tool calls gets no nudge and starts no compaction, also not when idle, so it brings no second continue. A question dialog you answered does not count as a question to you; one still open when the turn ends, or one that closed unanswered (it timed out while you were away, or you dismissed it), does, here and for the handoff turn and restart below.
- Two non-ok verdicts in a row, a compaction loop, or the hourly cap put the session in **halt mode**: no auto-continue, no plugin compactions, and the nudge says the work does not go on right after the turn, and that the plugin compacts afterwards only after a cap or auto-continue-off halt. If your message ends the pause, or the hour has room again, before that turn ends, the session goes on as after any other nudge.
- **Halt mode ends by itself**, whatever started it, and one line in the conversation says when (`/afk-compact:status` shows it too): after 15 minutes, the next time after 1 hour, then after 4 hours, and never before the hourly cap has room. That is at most three times in 24 hours for a session. After that the line says so, and the pause lasts until your next message. What led to the pause still counts after it: one more failed summary, or one more refill, starts the next one. It does not end by itself with `triggers: false`, with `max_auto_continues_per_hour` at `0`, or in headless sessions. Nor does a pause that begins after a turn you stopped (one that no continue follows, as above), unless a handoff turn then notes a background result: that is work left to do, so the pause ends at its time.
- **Before every continue** the plugin checks that it is still the same conversation, that you have not written or pressed Esc since, that you are not leaving it (`/clear`, `/resume`, `/branch`, `/logout`, `/exit`), that no turn runs, that no question or permission dialog it knows of is open, and that the prompt box is empty. Text in the box or an open dialog makes the continue wait.
- **One place goes on.** With one session open in two places, only the place you used last goes on by itself: where you last wrote, pressed Esc, answered a dialog or opened the session. Opening it elsewhere while a turn runs in the first place, or while an open menu there holds a handoff turn's prompt, changes nothing yet: that turn ends there and its continue comes there, until you write, press Esc or answer a dialog in the new place. The other one sends nothing and compacts nothing for the plugin, and it does not take over when the first one closes; open the session again for that. A continue or pause that waits moves along when you open the session elsewhere. A message or Esc in either place ends what waits, and so does a dialog you answer in the other place, but for a pause. While a turn of yours, a dialog or text in the prompt box is open in one place, nothing goes out in the other.
- **One record per session** in the log folder holds the pause, the continue that waits and what was sent, for every place the session is open in. What waits outlasts a plugin reload. A continue is recorded before its compaction starts, so it also comes when the plugin reloads or Claude Code ends during the compaction: at the latest about ten minutes after the compaction began, or once you open the session again. What is more than an hour late when a new process opens the session is dropped; for a pause, one line says so. When the record cannot be read, it is set aside as `auto.json.bad` and a new one begins: at most one continue may come once an hour is over, a new pause lasts a day, and `/afk-compact:status` shows the hour's count as `unknown` until then.
- **Each continue goes to Claude Code once**, and so does each handoff turn's prompt, which does not count toward the hour. When it is unclear whether one went in, for example after an error or a reload at that moment, the plugin looks for it in the transcript. If it is not there, the plugin sends nothing more by itself while that Claude Code process runs, since Claude Code may still hold the prompt. Your next message ends the wait. Once the process has ended and you open the session again, one new try follows, inside the day's three. A continue that Claude Code refused gets one more try too. What these checks cannot cover is under [Automatic continues](#automatic-continues).
- **What this limits:** when every turn fills the context again or every summary fails, a session you leave alone got at most 8 continues in 24 hours in our simulated runs, with the default settings. Work that keeps reaching the hourly cap got at most 24, because the day's three resumes are then used up. Work that stays within the cap goes on all day: 6 an hour is up to 144 a day.
- Your next message ends halt mode at once, and the pending resume with it: one you type, or send yourself from another client or through the SDK. `/clear`, leaving the session, or Esc in a turn drops the pending resume too; after Esc the pause lasts until you write. A background job's or agent's result, a scheduled prompt or another plugin's prompt does not clear it. Native auto-compaction is never touched. A cycle that does not auto-continue also gets a handoff turn; see [Handoffs and resume](#handoffs-and-resume).

## Usage

### Skills

| Skill | Use it for |
|---|---|
| `/afk-compact:handoff [ticket-or-topic] [note]` | Write a handoff file that a fresh session can resume from: before `/clear`, before a break, or when the session is getting long. The model writes intent, decisions, findings and next steps; the helper measures git state, background work and evidence, lints the draft, scans it for secrets and publishes it. |
| `/afk-compact:resume [path or ticket] [instructions]` | Resume from a handoff or a saved compaction copy. It finds the newest fitting file, checks its claims against the live state, reports drift and restarts background work only where the handoff allows it, then continues with the next step. Right after a compaction, when you have not invoked it yourself, the model follows a light path instead: at most three tool calls before real work. |
| `/afk-compact:status` | Show a one-line verdict (saved copies and open alerts), the watcher state, effective thresholds, the last five compactions (trigger, verdict, copy path, how they were shaped), open escalations and alerts, auto-continue and halt state, the handoff mode of the current repository, the state of automatic relaunch and of the question queue, and the allow rule and user-run commands with the real plugin folder. It shows no summary content. |
| `/afk-compact:settings [advanced \| all]` | Go through the plugin's settings section by section, with each value, where it comes from and its default, and change or reset the ones you pick. Only when you ask: it shows the change and asks before it writes your settings file, and it never changes a consent key (see [Changing settings from a session](#settings)). `advanced` lists the rare tuning keys, `all` both. |
| `/afk-compact:report [--since 7d]` | Bundle the plugin's content-free logs, version, settings and recorded probe results into a zip that you can send to the developer yourself. Nothing is uploaded. Use it only when you want to share; see [Sending a report](#sending-a-report). |
| `/afk-compact:prune [--days N] [--min-mb N] [--root DIR]` | Only when you ask: list the evidence folders of old handoffs and the old dated folders of temporary evidence, with their age, size, bucket and handoff, then delete them after your yes. Handoff files, summary copies and the files a newer handoff cites always stay; see [Pruning old evidence](#pruning-old-evidence). |

### When to use each skill

- **Before `/clear`, before a break, or when a session is getting long:** `/afk-compact:handoff` writes a file that a fresh session can resume from.
- **In a fresh session, to pick up where a handoff or a saved compaction copy left off:** `/afk-compact:resume` reads the newest fitting file and continues with the next step.
- **To see what the plugin is doing:** `/afk-compact:status`.
- **To change a setting:** `/afk-compact:settings`.
- **To share logs or free disk space:** `/afk-compact:report` or `/afk-compact:prune`, only when you want to.

### Mechanical fixes when a handoff is saved

From 0.1.6 the save fixes two format rules itself instead of refusing the handoff: an id range it would refuse (`D-2..D-4` where the handoff chain defines those ids) is written as its ids (`D-2, D-3, D-4`), and when Next steps has no first item, Step 1 is copied there as item 1.

- It prints one line per change. When another rule still refuses the save, the draft is kept as written and those lines say what the save will change once the rest is fixed.
- A range whose two ends differ in kind (`D-2..X-4`), one that runs backwards or one over 50 ids, a range in quotes or backticks, after `=` (`--only=D-2..D-4`) or in a file name, a range on an approval line, and a first Next steps item that differs from Step 1, are left as written, and refused while they still break the rule. So is all of a section (a `##` heading to the next) that holds a line with three or more backticks or tildes in a row anywhere in it, a quote line (`>`), an HTML line (one starting with `<` and a letter, `/`, `!` or `?` after any indent and list markers: a tag such as `<details>`, an HTML comment or a `<https://…>` link), or a line indented 4 or more columns that is not a list continuation (a break such as `* * *`, a lone list marker and a numbered item other than `1.` or `1)` right under text start no list; a line where any of its leading list markers is followed by more than 4 columns before its text counts as indented); no item 1 is added when Next steps or Resume here is such a section.
- A range in other text on a fixed line, a command written without backticks included, is listed too.
- In a restart recipe, an agent's label may end in a counter after a dash (`fix-<n>`); a model id, an output name or a path ending that way still needs the real value.

### The shared handoff format

The handoff and the compaction instructions share one format, so `/afk-compact:resume` reads both. A published handoff's frontmatter names the plugin version and folder that wrote it, as a summary copy's does (from 0.1.4).

### The ledger stays (from 0.1.5)

The `U-`, `D-` and `X-` lines (your constraints and asks, the decisions, the rejected options) carry from one handoff to the next, and so do the lines that mark one superseded or moved to `ledger.md`. When a draft drops one without marking it superseded, publish copies it back unchanged and says so. A draft that gives an existing id, or one already superseded or moved to `ledger.md`, to a different item is refused until that item takes a new id; a reworded line or a new status is only reported. A carried line with a private path or a secret is refused too. A saved compaction copy of the main conversation gets the same carry from the session's newest earlier copy that had the expected shape (not when a copy is saved late from a stash), and its frontmatter lists the added lines under `ledger_carried`.

### The helper

The skills and the plugin call one helper, `scripts/afk-compact-store` in the plugin folder, always by its full path; nothing is added to your `PATH`. Where this page shows a command for you to run, it is written `! "<plugin folder>/scripts/afk-compact-store" …`, and `/afk-compact:status` prints it with the real folder.

### After /clear

After `/clear` the plugin delivers no resume block, submits no prompt and runs no skill on its own; work resumes only when you ask for it. A continue or handoff turn that was about to start when you cleared is dropped. Background work keeps running (see [Lost background jobs](#lost-background-jobs)).

## Handoffs and resume

A **handoff** is a file that a fresh session can resume from. The plugin asks for the same form in two places: the compaction summary it shapes, and the file `/afk-compact:handoff` writes. After a compaction it gives the next turn one short **resume block**. This page covers what a handoff holds, what the first reply after a compaction looks like, and the two extra turns in which the plugin asks for a handoff.

### What a handoff contains

Each handoff is a set of short sections, in this order. A section with nothing in it is left out.

- **Resume here:** status, how stable the state is, the next step (**Step 1**: one exact command or edit), the **Gate** (what blocks it, or none), the likeliest mistake to avoid, and what is running now.
- **User constraints:** your own words and asks, each with its state (open, partly done, done, superseded). Lines carry the id `U-` and a number.
- **Approvals:** what you approved, for which targets, once or standing. An approval of an ordinary push or merge stays valid, for main too; deploys, production writes, force-pushes and branch, tag or recursive deletes are asked again.
- **Decisions and do-not-re-raise:** the choices made and why (`D-`), and the options rejected, refuted or failed (`X-`).
- **In flight:** background work still running (`B-`), with a command to check it and whether it may restart by itself, asks first or never restarts.
- **Live state:** claims about the outside world, each with when it was last seen and a command to re-check it.
- **Open questions:** questions only you can answer (`Q-`), with options and a recommendation.
- **Location, if changed:** the worktree, branch and working folder.
- **Work done and findings:** what was done, how far it went and the proof for it, plus findings and follow-ups.
- **Evidence:** the temporary files the work cites.
- **Next steps:** a numbered list that starts with Step 1.

Every item has one id, ids are never written as a range or renumbered, and a secret is never written, even quoted: the handoff says where it lives. The full format, with every rule, is in [the handoff spec](assets/handoff-spec.md); for how the ids carry from one handoff to the next, see [The ledger stays (from 0.1.5)](#the-ledger-stays-from-015).

### The first reply after a compaction

- The first reply after a compaction opens with one status line, before any tool call: `Resumed · step 1: <the summary's Step 1>`, or `Resumed after compaction` when no Step 1 can be read; after a handoff whose report was cut off, its `✓ Handoff saved: <path>` line takes that place (when the cut-off handoff can still be finished, after the one call that finishes it).
- When a script reads the reply (`claude -p`, the Agent SDK) the line is left out, so the output a script reads does not start with it; a terminal session, the desktop app, the IDE extensions and Claude Code's other apps where you read the reply (mobile, Slack, Cowork, an SSH remote) keep it.
- The plugin tells them apart by the `CLAUDE_CODE_ENTRYPOINT` value Claude Code sets and by whether the session draws on any surface; where its classic hooks deliver the block, by `CLAUDE_CODE_ENTRYPOINT` alone, or, when that is not set, by whether the mod has recorded this session as headless.
- A question whose dialog timed out is not asked again in a dialog until you write: it is listed at the end of the turn instead (after a compaction, the same holds for one whose dialog closed with no answer).



### Delivery after a restart

If the session exits or restarts before its next turn, the block waits on disk and goes to the first turn after `claude --resume` of the same session, built again by the running version and measured again when it is more than 10 minutes old. Only that first turn gets it, and only once the earlier process has ended; a newer compaction replaces it, `/clear` drops it, and a forked session never gets it.

### The handoff turn of a last cycle

A **last cycle** is a nudged cycle that is not followed by an automatic continue right away. That is the case when halt mode is on, when the hourly cap would refuse this cycle's continue, or when `max_auto_continues_per_hour` is `0`.

The nudge of a last cycle tells the model that the work does not go on right after this turn. After the hourly cap, failed verdicts or a loop the plugin resumes it by itself later (see [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt)); with `max_auto_continues_per_hour` at `0` it does not, as you chose. The nudge does not ask for a handoff in the middle of the task. With `handoff_turn` set to `true` (the default), the plugin acts when the nudged turn has ended normally:

1. It checks that the turn did not end on a question to you, that no native compaction ran meanwhile, and that the handoff turn would get at least 20,000 tokens. The plugin keeps a 15,000-token margin below the native trigger, so this needs at least 35,000 tokens of room there. If not, it skips the handoff turn. After a cap or auto-continue-off halt it then compacts as usual; after a halt for failed verdicts or a loop it runs no compaction.
2. After `boundary_delay_ms` it submits one turn of its own to the same session. That turn has the full context, runs on your model and effort, and starts from a warm prompt cache. The plugin names no model, effort or agent in any turn or compaction it starts; the watcher warns in `/afk-compact:status` when a compaction or a handoff turn read its context cold from the cache, which is the sign that it ran on another model. It asks the model to run `/afk-compact:handoff` and to end with its report, and never to ask you for a message only to make the work go on. The plugin tells you of a pause itself, in one line that says why and when the work resumes. You see this turn in the chat like any other.
3. If the handoff is published after a cap or auto-continue-off halt, the plugin runs one compaction and submits no continue. A toast says `afk-compact: handoff saved: <path>`. After a halt for failed verdicts or a loop, it runs no compaction until the pause ends: native auto-compaction stays the backstop.

**The limits are advice.** The plugin counts tool calls and tokens in the handoff turn. It adds a note to a tool result when the budget is nearly spent, when it is spent, and when native compaction is close. Each note tells the model what to do next, for example to publish the draft now or to end the turn with the report. The plugin denies no call and stops nothing.

Edge cases:

- A message you type during the delay cancels the handoff turn. If the plugin's prompt was already queued behind your message, the plugin ends that leftover turn as it starts, before anything runs in it. A message you type during the turn lifts the plugin's limits, and you lead from there.
- If native compaction fires during the turn, the summary is complete anyway. The resume block says a draft exists and gives the exact command that publishes it.
- A handoff the session wrote in the last 15 minutes is reused only when nothing has changed since: the same commit, the same working-tree state, and no new decision or background change. Then nothing new is published, and the compaction uses the full summary text. Otherwise the turn writes and publishes a new handoff.
- There are at most two handoff turns per session in a rolling hour. The turn before a planned compaction (below) and the optional idle handoff turn (see [Idle compaction](#idle-compaction)) only run when no handoff turn ran in the last hour, so the second one stays free for a last cycle.
- There is no last-cycle handoff turn on the turn-end compaction at `compact_target_tokens` (that compaction has its own turn, below), for subagents, or in a cycle that will auto-continue.
- Windows too small for plugin compactions get no nudge, so no handoff turn.

Set `handoff_turn` to `false` to turn this off. `handoff_turn_max_tokens` sets how much the turn may use.

### The handoff turn before a planned compaction

Before each planned compaction the model gets one extra turn to write a handoff (up to `handoff_turn_max_tokens`, 64K by default, and 34 tool calls). Set `precompact_turn` to `false` to save usage: code then records the checkpoint alone. The planned evaluation run measures this turn; if its cost is not worth it, the default becomes `false` and this page says why.

A planned compaction is the one at a clean turn end once the context passes `compact_target_tokens`, in a turn that had no nudge (a nudged turn follows the rules of the last cycle above). With `precompact_turn` set to `true`, the plugin submits one turn of its own before it compacts. It uses the same machinery and limits as the last-cycle handoff turn, and asks for a handoff while the context is still there; the turn ends with the skill's report and does not continue the task.

- If the handoff is published, the plugin runs one compaction that points to the handoff.
- If nothing is published, the plugin runs the usual compaction with the full summary.
- Either way one automatic continue follows, as after any planned compaction (see [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt)); also when Claude Code compacted during that turn, or when the compaction after it failed. None follows when you typed into the turn: you lead then.
- The turn is skipped, and the usual compaction runs as with `code`, when the turn ended on a question to you, when the turn would get less than 20,000 tokens, when any handoff turn ran in the last hour, or when this turn already ran since the session's last compaction. A message you type during the delay cancels both the turn and the compaction.

## Configuration

Every setting with its default, what it does and what it costs. Change them in `/config`, with `/afk-compact:settings`, or in your user settings file.

### Settings

Set on the install screen, later in `/config` (rows named `afk-compact.<key>`), or with `/afk-compact:settings`. An empty value means the default.

#### On and off words

On/off settings take `true` or `false` (from 0.1.6). The seven settings that switch one behaviour on or off (`handoff_turn`, `precompact_turn`, `watcher`, `unattended_prod_reads`, `idle_handoff_turn`, `idle_compact` and `resume_proceed`) take `true` or `false`, and `relaunch_auto`, `restart_on_update`, `idle_handoff_near_limit` and `idle_digest` take one of their words. In `/config` each of them opens a list to pick from, with the setting's description above it (a plain on/off setting flips in place there and shows none; checked on 2.1.319).

Releases before 0.1.6 saved other words for the seven, and the plugin still reads them as before: `halt`, `model`, `shadow`, `allow` and `auto` as `true`; `off`, `code`, `forbid` and `confirm` as `false` (the idle settings also take `yes`, `no`, `on`, `1`, `0` and the like); `settings set` takes them too and saves `true` or `false`. Claude Code, though, reads a saved value that is not on the setting's list as unset, so the hooks run the default (the helper steps they run get it too; only `/afk-compact:status`, `settings show` and the skills' own helper steps read your word): a behaviour you turned off would run again (`/config` still shows the saved word on its row, and its list marks no value). `/afk-compact:status` and `settings show` warn when such a value is saved. The same holds for any other value not on a setting's list: where the rules below say what "any other value" counts as, that is how `/afk-compact:status`, `settings show` and the skills' helper steps read it, while the hooks run the default, and the warning says so.

`! "<plugin folder>/scripts/afk-compact-store" settings migrate` lists what it would change (for example `idle_compact: "off" -> "false"`), and with `--apply` it saves the new form through the same writer as `settings set`, with its checks and backup (a value equal to its default is removed). It never writes a consent key: for one of those, pick the value again in `/config`. The lists need Claude Code 2.1.271 or newer, which this version's 2.1.287 covers.

#### Settings outside /config

`otel_log_path` is left out of the install screen and `/config` because it does nothing yet: the plugin reads no OpenTelemetry file.

#### Defaults you can see

Claude Code fills a setting's default into the install and configure dialogs only for on/off (boolean) settings and settings with a list of values, so every other setting's title ends with its default (the listed ones say it too), for example `[default 400,000]` or `[default: empty = inside the handoff folder]`, and a blank field means that default. (`/config` shows the title on each row, checked on Claude Code 2.1.319. A setting with a list of values opens there as a picker with the setting's description above it in recent Claude Code versions: checked in the code of 2.1.312 to 2.1.319 and seen on 2.1.319; older versions are not checked.) Leave a field blank rather than saving it empty: the plugin reads a saved empty value as the default, but Claude Code's code reads as passing the empty text to the hooks (not tested), and `/afk-compact:status` warns with the command that clears it. `/afk-compact:status` lists every value the plugin uses under `settings values:`. Each one whose value is not its default (wherever it is set) gets a line with where it comes from (`your settings.json`, `plugin option`, `flag` or `safe value`) and the default, for example `compact_target_tokens 350000 (your settings.json; default 400000)`; the rest share one or two `at default:` lines. A clamped number says what it was clamped from. The ticket pattern shows only `built-in`, `custom` or `invalid`, and a list only its entry count. `"<plugin folder>/scripts/afk-compact-store" settings show` prints all of them, one line each, with value, source and default; a value set equal to its default still names where it is set, for example `triggers true (your settings.json; default true)`.

#### Changing settings from a session

`/afk-compact:settings` and the helper's two writing commands change the plugin's saved options for you: `"<plugin folder>/scripts/afk-compact-store" settings set <key>=<value>…` and `settings reset <key>…` (or `--all`).

- What they may change: only `pluginConfigs["afk-compact@<marketplace>"].options` in `~/.claude/settings.json`, one member per key of this plugin; a missing `options`, plugin entry or `pluginConfigs` is added. Every other key of the file keeps its bytes: the commands edit the text of those members only (a value replaced, a member added after the last one with its spacing, a member removed), and before writing they check that the new text reads back as your settings with exactly those changes. Setting a key to its default, or to an empty value, removes it, so a later release's default still applies; no default is ever written.
- What they never change: the six consent keys below, from any caller, set or reset alike (the plugin cannot tell a command you typed from one the model ran); a protective list loses no entry and `resume_proceed` goes back from `false` to `true` only by your hand, as with flags; any other file.
- A value the plugin would not read as written on its own is refused with the reason (not a number, outside its minimum or maximum, not one of its values, a relative path, a pattern the plugin cannot run, over 4,096 bytes, a list over 32 entries). A number the clamp changes against your other settings (a target over the soft maximum, a soft maximum or target over what a set window allows; see [How the thresholds are clamped](#how-the-thresholds-are-clamped) below) is written as given with a note, not refused: the window is often the model's own, known only when a session runs, and `/afk-compact:status` shows the value used. Also refused: a file that is not plain JSON (comments, a trailing comma), one that names a member twice, one with two keys for the plugin, a `settings.json` with a second name (a hard link: the write puts a new file under one name only), a `--plugin-dir` run, and a `CLAUDE_CONFIG_DIR` or `HOME` that names another folder than your own `~/.claude` (a command can set both).
- Each is a dry run unless you add `--apply`: the dry run lists every change as old -> new (never a pattern's or a list's text) and the `--plan` hash of the file, and the apply refuses a file that changed since, or that another program writes while it runs. The apply first saves the whole file next to it as `settings.json.afk-compact-<date>_<time>.bak` (mode 0600, never pruned; it holds any tokens under your `env` too; a backup that fails partway is removed and nothing is written), writes the new text to a temporary file in the same folder with the file's mode and renames it over the file (through a symbolic link, the link stays), so a failed write leaves your file as it was and no partial file; then it reads the file back. It prints each change and the backup's path.

The model may run these commands for you after you say yes to the change it showed; the settings skill does. `--all` leaves the consent keys, the three protective lists and `resume_proceed`. The plugin's helper reads the new values at its next call; whether a running Claude Code picks them up for the hooks without a restart is not checked yet, so run `/reload-plugins` or restart it to be sure.

By hand: edit or delete the key under `pluginConfigs["afk-compact@<marketplace>"].options` in `~/.claude/settings.json`.

#### Consent keys

Five keys let the plugin act without asking: `repo_roots`, `relaunch_auto`, `relaunch_allow`, `unattended_prod_reads` and `restart_on_update`. A sixth, `queue_cmd`, names a program the plugin runs, so it is treated the same way. The plugin reads these six **from your settings file only**: `~/.claude/settings.json`, under the plugin's `options` in `pluginConfigs`. Flags and plugin option values are ignored for these keys, and `/afk-compact:status` prints a note when it ignores one. The plugin itself never sets or removes them, whoever runs its commands: change them in `/config`, in the file by hand, or by typing `! printf '%s' '{"<key>":"<value>"}' | claude plugin configure afk-compact@<marketplace> --values-stdin` (Claude Code's own command; the settings skill and `settings set` print that line with the value filled in, for you to type). These keys are read only from `~/.claude/settings.json`. If `CLAUDE_CONFIG_DIR` names another folder, the plugin uses their safe values (no repository accepted, automatic relaunch off, no allow patterns, production reads asked, no queue, no restart on update) and `/afk-compact:status` prints a note, so a command that sets `CLAUDE_CONFIG_DIR` cannot pick another settings file for these keys. One exception: when that folder's `settings.json` is your `~/.claude/settings.json` itself (a symbolic link to it, or a hard link), it is the same file, so these keys are read from it as usual.

#### Protective lists

`prod_patterns`, `secret_extra_rules`, `protected_branches` and `prune_protected_roots` can only make the plugin ask or withhold more. Flags and plugin option values are ignored for them too, so a command line or a plugin option cannot replace your list with a shorter one. They are read from the settings file of the folder `CLAUDE_CONFIG_DIR` names when one is set, and only from there: a `CLAUDE_CONFIG_DIR` whose settings file lacks a list runs with none of your entries from `~/.claude/settings.json` (the built-in rules of the first three still apply).

#### Your own regular expressions

Your own regular expressions (`secret_extra_rules`, `prod_patterns`, `ticket_pattern`, `relaunch_allow` and `deny_class_patterns`) run with a time limit. One that runs longer than a second on one text (less inside a hook or a quick plugin call, and a quarter second for `ticket_pattern`; a large file adds 0.3 seconds per MB) is stopped, and all your patterns together get a fixed share of each call's time, so a pattern that backtracks badly cannot hold a hook past its timeout. `ticket_pattern` has a small share of its own, so the folder a copy is filed under does not depend on what ran before it. A pattern that is stopped, or not run because that share is used up, takes the safe side. A stopped secret rule counts as a hit of its kind on the whole text: for a `HARD` rule the text is withheld, and for a `WARN` rule the plugin does what it does with any `WARN` hit (your rules after it still run). A production pattern counts as production, a ticket pattern gives no ticket, and a `relaunch_allow` or `deny_class_patterns` pattern does not match. A pattern stopped for being slow is skipped for the rest of the session on texts as long as the one it was stopped on (a text whose larger size gives it more time gets another try); shorter texts still run it. A pattern with a wildcard property such as `\p{name=/…/}` is refused when the settings are read, because Perl runs it while the pattern is compiled, before any time limit applies. `/afk-compact:status` then prints a warning with the setting and the pattern's position (never the pattern). `deny_class_patterns` takes up to 32 entries of up to 200 characters each, as `prod_patterns` does. Globs (`NAME:` rules and `protected_branches`) cannot run long; a `protected_branches` entry that mixes `*` and `**` gets the same limit and counts as protected when it is stopped.

#### Settings passed with --settings

Claude Code reads `pluginConfigs` from your user settings (`~/.claude/settings.json`, which `/config` writes) and from a `--settings` file. A `--settings` file works for every other key, but not for these nine: the plugin reads them from the settings file alone. So an opt-out such as `relaunch_auto: "off"` belongs in the user settings file; in a `--settings` file it has no effect, the default stays, and `/afk-compact:status` prints the note. Claude Code does not read `pluginConfigs` from a repository's `.claude/settings.json` or `.claude/settings.local.json`, so a value set there has no effect on any key.

### What the settings cost

Most settings cost nothing, or only disk space. These ask Claude Code for model requests, which count toward your usage limits like any turn; each has an off-switch:

| Setting | Default | What it adds | Off |
|---|---|---|---|
| `triggers`, `compact_target_tokens` | `true`, `400000` | The plugin's own compactions at a clean turn end, on windows of about 329K tokens or more | `triggers: false` |
| `precompact_turn` | `true` | One handoff turn before each planned compaction | `false` |
| `handoff_turn` | `true` | One handoff turn before a compaction the work does not go on after right away | `false` |
| `max_auto_continues_per_hour` | `6` | Up to 6 automatic continues an hour | `0` |
| `keep_warm_hours` | `6` | A hidden request about every 50 minutes while a background job runs | `0` |
| `idle_compact` | `true` | Plugin idle compaction: one summary request on a warm cache | `false` |
| `idle_handoff_turn`, `idle_handoff_near_limit` | `true`, `run` | The idle handoff turn, several times an idle compaction, also near a usage limit | `false`; `skip` |
| `idle_digest` | `off` | With `submit`, one turn per finished or blocked idle lane | `off` |

The handoff turns read the context from the cache on each tool call. The dollar figure in [Idle compaction](#idle-compaction) is an estimate, not a measurement.

### All settings

Each row is a one-line summary. The full description of each setting is in [What each setting does](#what-each-setting-does), and the exact rules in [Exact rules for each setting](#exact-rules-for-each-setting).

| Key | Default | What it does | Cost |
|---|---|---|---|
| `handoff_root` | `~/.local/state/afk-compact/handoffs` | Folder for your handoffs and the saved copy of every summary, one subfolder per repository and ticket or topic. | Disk only. |
| `log_dir` | empty = `<handoff_root>/.watch` | Folder for the content-free local logs and per-compaction records. | Disk only. |
| `disposable_root` | `~/.local/state/afk-compact/disposable` | Folder for copies of temp files the session cited, one dated folder per day. | Disk only; it grows until you prune it. |
| `disposable_keep_days` | `0` (kept until you remove them) | How long you plan to keep evidence copies; the plugin never deletes on its own. | None. |
| `evidence_quota_mb` | `500` | Size of one ticket or topic folder at which the plugin warns; it never deletes. | None (a warning). |
| `queue_cmd` | empty = off | A program of your own that collects the questions an unattended session needs to ask you. | Runs your program; no model usage. |
| `summary_form` | `handoff` | Whose form a compaction summary takes: the plugin's; with `native`, Claude Code's own, with nothing added to its request; with `native-plus`, the same with one short instruction added. | None. |
| `triggers` | `true` | Lets the plugin start compactions at a clean point, nudge toward one and continue after it. | `true`: the plugin's own compactions, each one summary request, with their handoff turns and continues; on 1M windows they come earlier, and can come more often, than Claude Code's own. `false`: none. |
| `compact_target_tokens` | `400000` (min 120000) | Context size at which the plugin compacts at the end of a turn. | Lower: more compactions, each one summary request. Higher: fewer. |
| `compact_soft_max_tokens` | `600000` (min 150000) | Context size at which the plugin asks a long turn, once, to reach a stopping point. | None beyond one note in a tool result. |
| `native_window_tokens` | `0` = the compaction window Claude Code reports | The window Claude Code compacts within; the plugin keeps its thresholds below it. | None. |
| `boundary_delay_ms` | `2000` | Wait after a turn ends before the plugin compacts or sends a turn; your message cancels it. | None (a wait). |
| `cooldown_ms` | `30000` | Shortest time between two compactions the plugin starts. | None; it limits back-to-back compactions. |
| `max_auto_continues_per_hour` | `6` (0 to 10) | How often an hour the plugin may tell a session to keep working after a compaction or a pause; at the limit the work pauses and resumes by itself later, at most three times a day. | Each continue is unattended work that counts toward your usage. `0`: none. |
| `handoff_turn` | `true` | One handoff-writing turn before a compaction the work does not go on after right away. | One extra model turn before a last compaction; each of its tool calls reads the context from the cache. `false` saves it. |
| `handoff_turn_max_tokens` | `64000` (20000 to 150000) | Token room for the handoff-writing turn. | The most that turn should use (advice, not enforced). A larger value raises the smallest window on which the plugin compacts. |
| `precompact_turn` | `true` | One handoff-writing turn, with the whole conversation, before each planned compaction. | One extra model turn before each planned compaction; each of its tool calls reads the context from the cache. `false` saves it. |
| `idle_handoff_turn` | `true` | One turn to write a handoff when an idle session would otherwise lose its warm cache. | Several times an idle compaction (each tool call reads the context again). `false` saves it. |
| `idle_compact` | `true` | Plugin idle compaction where native idle compaction is off or did not run. | One summary request on a warm cache per long idle gap; coming back then costs less than an expired cache. |
| `idle_handoff_min_tokens` | `200000` (100000 to 1000000) | Smallest conversation that gets the idle handoff turn. | Lower: more sessions get the idle handoff turn. |
| `idle_handoff_near_limit` | `run` | Whether the idle handoff turn still runs when a usage limit is at 90% or more. | `run` can use the last of an allowance, and usage past a plan limit may be billed as extra usage. `skip` and `skip-spend` save it. |
| `idle_digest` | `off` | With `submit`, one short what-happened turn for a finished or blocked idle session. | `submit`: one turn per finished or blocked idle lane. `off` and `return`: none. |
| `keep_warm_hours` | `6` (0 to 24) | Hours of hidden one-word requests that keep the cache warm while a background job runs. | One cached read of the conversation about every 50 minutes while a job runs, for up to this many hours. `0` saves it. |
| `resume_proceed` | `true` | Whether `/afk-compact:resume` goes on with the next step after its report. | None by itself; the resumed work uses usage as any work does. |
| `handoff_reuse_window_min` | `15` (0 to 60) | Reuse a handoff the model starts again within this many minutes when nothing changed. | Higher saves usage when handoffs come often. |
| `ticket_pattern` | `[A-Z][A-Z0-9]+-[0-9]+` | Regular expression that finds a ticket id in the branch name, for the handoff folder. | None. |
| `secret_extra_rules` | empty | Your own secret rules for handoffs and copied files, on top of the built-in ones. | None (time-limited checks). |
| `evidence_total_max_mb` | `50` (10 to 500) | Most data one evidence copy run copies in full; the rest is listed as withheld. | Disk: at most this much per copy run. |
| `watch_quota_mb` | `50` (0 to 10000) | Log size at which the plugin shows a storage warning; nothing is deleted. | None (a warning). |
| `measured_block` | `false` | When on, adds fresh git and job facts to the summarizer's instructions. | A few more lines for the summarizer to read. |
| `auto_evidence` | `true` | Copies temp files the session cited after each compaction. | Disk. |
| `rulings_pages` | `false` (experimental) | Experimental: turning it on can lose a ruling (see [Limitations](#limits)). Meant to show the model your rulings in force after each compaction, a resume or a fork (with its parent's), as pages rendered by code, and to check that they arrived (not a guarantee; see [Rulings pages (experimental)](#rulings-pages-experimental)). | Pages of at most 9,500 characters each in context, up to 3 at a session start and more with your next prompts, and a check of the summary of at most 2,500 characters with your next prompt, read again from the cache on every call; one hook command per prompt, which ends before the helper starts when the setting is off through the plugin's option (at the default, which Claude Code does not pass as an option, the helper starts to read it). |
| `warn_ui` | `true` | Short pop-up notices and one dim line after each compaction. | None. |
| `watcher` | `true` | Content-free local logs of how each compaction went; nothing is sent. | Disk (logs, never pruned on their own). |
| `stall_min` | `60` | Minutes before a background job with unchanged output may be flagged as stalled. | None. |
| `cache_ttl_s` | `300` | How long the local logs assume the prompt cache stays fresh. | None. |
| `deny_class_patterns` | empty = the built-in rules | Your own rules for sorting blocked tool calls into categories in the local logs. | None. |
| `repo_roots` | empty = no repository | Checkouts that may receive an export of each handoff (repo mode, opt-in on both sides). | None (untracked files in the repository). |
| `relaunch_auto` | `on` | Whether a resumed session restarts a lost read-only or allowlisted job by itself. | A job it starts again runs again on your machine. |
| `relaunch_allow` | empty | Commands that are safe to run twice, which a resumed session may restart by itself. | A matching job may run again on your machine. |
| `relaunch_quiet_s` | `120` (30 to 3600) | Seconds of silent output before a lost job counts as stopped. | None. |
| `restart_on_update` | `off` | Restart a session on a newly installed Claude Code after a compaction (not active yet). | None in this version (not active). |
| `unattended_prod_reads` | `false` | Whether a resumed session may run its own read-only production checks without asking. | None; `true` means fewer prompts. |
| `prod_patterns` | empty = the built-in rule only | Extra patterns that mark a command as touching production. | None; more prompts. |
| `protected_branches` | empty = none by name alone | Branches where a push or merge always asks again, whatever you approved. | None; more prompts. |
| `prune_protected_roots` | empty = no folder | Folders `/afk-compact:prune` never works in; a root that touches one refuses the whole run. | None; prune refuses more. |
| `driver_skills` | empty = the built-in list only | Extra skills that drive a session as a repeating work loop. | A loop started again goes on working, which counts toward your usage like any turn. |

### What each setting does

- `handoff_root`: Where the plugin keeps your handoffs (notes a fresh session can pick the work up from) and its saved copy of every compaction summary, in one subfolder per repository and ticket or topic. Default `~/.local/state/afk-compact/handoffs` (`$XDG_STATE_HOME/afk-compact/handoffs` when `XDG_STATE_HOME` is an absolute path), outside `~/.claude`, where Claude Code asks before every write in the default permission mode; while this is unset (or set to that default), handoffs an earlier version saved in `~/.claude/handoffs` are still read, never written (see [The folders moved](#the-handoff-and-evidence-folders-moved-in-012)). Change it to keep them somewhere else, such as a synced drive, but keep it outside any git repository.
- `log_dir`: Where the plugin keeps its local logs (which hold no conversation text) and its per-compaction records. Empty (the default) means the `.watch` folder inside the handoff folder; set a path only if you want the logs kept apart from the handoffs.
- `disposable_root`: Where the plugin copies temporary files the session referred to (for example test output or logs in a temp folder), in one dated folder per day, so they are still there after the system clears its temp folder. Default `~/.local/state/afk-compact/disposable` (`$XDG_STATE_HOME/afk-compact/disposable` when `XDG_STATE_HOME` is an absolute path), outside `~/.claude`, for the same reason as the handoff folder; while this is unset (or set to that default), copies an earlier version made in `~/.claude/trash-staging` are still read, never written. Nothing in it is deleted automatically; `/afk-compact:prune` lists old folders and deletes them after your yes.
- `disposable_keep_days`: How many days you plan to keep the temporary evidence copies: the handoff file names it, and `/afk-compact:prune` lists evidence older than it (14 days while it is `0`). The plugin never deletes on its own. Default `0` means "kept until you remove them".
- `evidence_quota_mb`: Size, in MB, at which the plugin warns that the saved evidence and summary copies of one ticket or topic folder have grown large. Default 500 MB; it only warns and never deletes, so raise it if the warning is noise, lower it to hear sooner, or set `0` for no warning.
- `queue_cmd`: Optional: the path of a program of your own that collects the questions an unattended session needs to ask you, so they wait in one queue as well as in the handoff (the program must follow the contract in `assets/queue-contract.md`; see [Connect your own question queue](#connect-your-own-question-queue)). Empty (the default) turns this off and the plugin calls nothing; only your settings file counts for this option, flags and environment variables are ignored.
- `summary_form`: `handoff` (the default): the plugin asks for its own summary form at every compaction and checks what comes back. The other two are experimental. `native`: the plugin adds nothing to any compaction request, so the summary is Claude Code's own; the plugin saves only a pointer to Claude Code's transcript, not the text, and afterwards the model gets a few measured facts instead of the resume rules (see [With Claude Code's own summary form](#with-claude-codes-own-summary-form)). `native-plus`: as `native`, but each compaction of a main conversation, unless you typed a note after `/compact`, also gets one short instruction (see [The added instruction](#the-added-instruction)). While `rulings_pages` is on, the form stays `handoff`.
- `triggers`: Lets the plugin start compactions itself at a clean point, nudge the model toward one, and tell the session to carry on afterwards. Default `true`; set `false` if you only want every compaction written as a handoff, saved and checked, while Claude Code alone decides when to compact.
- `compact_target_tokens`: Conversation size, in tokens, at which the plugin compacts (has Claude Code summarize the conversation and continue from the summary) as soon as the model finishes a turn, instead of waiting for Claude Code to compact in the middle of a task. Default 400,000 (minimum 120,000, a lower number counts as that); lower it to compact earlier and more often, raise it to keep more history in view; on context windows under about 533,000 the plugin compacts earlier, 100,000 tokens below Claude Code's own compaction point (see [How the thresholds are clamped](#how-the-thresholds-are-clamped)).
- `compact_soft_max_tokens`: Conversation size, in tokens, at which the plugin asks the model, once, in the middle of a long turn to reach a stopping point so the compaction can run cleanly. Default 600,000 (minimum 150,000); keep it above the compaction target (a lower value brings the target down to it, except 600,000 itself, which counts as not set), and lower it if long turns keep running into Claude Code's own mid-task compaction.
- `native_window_tokens`: The context size within which Claude Code runs its own automatic compaction; the plugin keeps its own thresholds below Claude Code's compaction point (about 33,000 tokens under this window). Default `0` means the compaction window Claude Code reports (set by `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, your `autoCompactWindow` setting or the model's default), with its own compaction point when it reports one; a Claude Code that reports none: the window your `autoCompactWindow` setting names, else the model's context window. Enter a number only if Claude Code compacts within another window (values under 100,000 count as 100,000).
- `boundary_delay_ms`: How long, in milliseconds, the plugin waits after a turn ends before it compacts or sends a turn of its own; a message you send during the wait cancels it. Default 2,000 (2 seconds; 500 ms after a nudged turn); raise it if you want more time to step in before the plugin acts.
- `cooldown_ms`: Shortest time, in milliseconds, between two compactions the plugin starts, so a session that fills up fast cannot compact over and over. Default 30,000 (30 seconds); raise it if you see plugin compactions bunched together.
- `max_auto_continues_per_hour`: How many times in any one hour the plugin may tell a session to keep working by itself after a compaction or a pause; at the limit the work pauses and resumes by itself later, at most three times a day. Default 6 (allowed 0 to 10); lower it to limit unattended usage, or set `0` so that no run goes on by itself after a compaction (by default the model is first given a turn to write a handoff, see `handoff_turn`).
- `handoff_turn`: `true` (the default): when the work will not go on right after the coming compaction (the hourly limit is reached, or automatic work is paused or off), the plugin first gives the model one extra turn to write a handoff you can resume from later; `false` skips that turn, which saves its usage but leaves only the compaction summary.
- `handoff_turn_max_tokens`: How many tokens the extra handoff-writing turn may use; it gets less when less is left below Claude Code's own compaction point. Default 64,000 (allowed 20,000 to 150,000); raise it if handoffs get cut short; a larger budget also raises the smallest context window on which the plugin compacts by itself.
- `precompact_turn`: `true` (the default): before each compaction the plugin starts at the compaction target, the model gets one extra turn to write a handoff while it still sees the whole conversation; `false`: the plugin records its own checkpoint without that turn, which uses less of your usage allowance.
- `idle_handoff_turn`: `true` (the default): if a long session sits idle and nobody will compact it before Claude Code's one-hour prompt cache (the stored conversation that keeps the next request cheap) expires, the plugin gives the model one turn, about 49 to 56 minutes in, to write a handoff (the idle handoff turn, which does not compact; see [Idle compaction](#idle-compaction)); `false` never runs that turn, which saves its usage (it costs several times as much as an idle compaction).
- `idle_compact`: `true` (the default) turns on plugin idle compaction: when a conversation at the idle-compaction minimum or more (200,000 tokens by default) has been idle for about 54 to 56 minutes and native idle compaction (Claude Code's own) has not run, the plugin compacts it itself before the one-hour prompt cache expires, so coming back costs less (terminal sessions only, for now; see [Idle compaction](#idle-compaction)); `false`: the plugin never compacts idle sessions, and the idle handoff turn runs instead where it applies.
- `idle_handoff_min_tokens`: The smallest conversation, in tokens, that gets the idle handoff turn; it is not an idle-compaction threshold, except when keep-warm stops at its cutoff, at the last moment the waiting compaction or turn can run, or in the band near a usage limit, with an agent, a workflow or a working teammate still open (see `keep_warm_hours`). That turn writes a handoff without compacting and runs only from this value up to the idle-compaction minimum (`CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS`, 200,000 by default), since native or plugin idle compaction takes the sessions above it; when the plugin does not compact (`idle_compact: false`, for example), it runs above it too. Default 200,000 (allowed 100,000 to 1,000,000), the same as that minimum, so by default no session gets the turn while the plugin compacts; lower it to cover medium-size sessions too. A work lane that reads finished after an idle compaction (until your next message) gets the turn at any known size.
- `idle_handoff_near_limit`: `run` (the default): the idle handoff turn runs even when one of your usage limits (the five-hour or seven-day plan window, or a spend limit) is at 90% or more, so you get the handoff anyway; that turn then counts toward a nearly used allowance, and with extra usage on for your plan, usage past the limit may be billed. `skip-spend`: no such turn while a spend limit (a money cap, for example a Claude gateway's) is at 90% or more; it still runs near a plan limit. `skip`: no such turn while any reported limit is at 90% or more, which saves that usage (see [Idle compaction](#idle-compaction)). Both count a reading until its limit resets and skip only when every period of a limit is at 90% or more: one with room, or no reading that counts, lets the turn run (see [Near a usage limit](#near-a-usage-limit)). Plugin idle compaction and keep-warm do not go by this value: see [Near a usage limit](#near-a-usage-limit).
- `idle_digest`: `off` (the default in this version): when a session compacted while you were away has finished its work or is only waiting on you, the plugin sends no turn of its own and asks for no summary; the next reply starts nothing new and says in one line where the work stands, then what needs you. `submit`: with nothing still running, the plugin sends one turn right away that prints a short summary (what is done, what is left, what needs you), ready when you return; `return` sends nothing and puts that summary at the top of the reply to your next message, which saves the turn (see [The away digest](#the-away-digest)).
- `keep_warm_hours`: How many hours the plugin keeps an idle session's one-hour prompt cache (the stored conversation that keeps the next request cheap) warm while one of that session's own background jobs (an agent, a workflow or a background shell; a teammate only while it works, not while it waits idle for a message) is still running: about every 50 minutes it sends one small hidden request that reads the cache and adds nothing to the conversation, so the turn the job's result opens does not read the whole conversation again at full price. When that time is up and an agent, a workflow or a working teammate is still running (a background shell alone may never end), the plugin compacts the session while the cache is still warm, from `idle_handoff_min_tokens` up, below the idle-compaction minimum too (the idle handoff turn runs there instead where plugin idle compaction is off: `idle_compact: false`, automatic compaction off, or after plugin idle compaction failed twice). It never runs while you are simply away with nothing running, nor with the five-minute cache, and stops near a usage limit (see [Near a usage limit](#near-a-usage-limit)) or when a turn starts. Default 6 (allowed 0 to 24); `0` turns it off, which saves those requests (each one counts toward your usage limits as a cached read of the conversation; see [Keeping the cache warm while jobs run](#keeping-the-cache-warm-while-jobs-run)).
- `resume_proceed`: `true` (the default): when you run `/afk-compact:resume` yourself, it reports what it found and then carries on with the next step; `false`: it stops after the report and waits for your go-ahead. Resumes after the plugin's own compactions are not affected, and when your settings file, a flag and an environment variable disagree, `false` wins.
- `handoff_reuse_window_min`: When the model starts a handoff on its own less than this many minutes after the last one, and nothing has changed since (same commit, same files, no new decisions), the plugin reuses that handoff instead of writing a new one. Default 15 (allowed 0 to 60); `0` turns this time-based reuse off (a handoff is still reused when nothing at all happened since the last one), a higher value saves usage when handoffs come often.
- `ticket_pattern`: A regular expression that finds a ticket id (such as ABC-123) in the git branch name, so that handoffs for one ticket share one folder; if the pattern has a group in parentheses, that group is the id. Default `[A-Z][A-Z0-9]+-[0-9]+` (ids like ABC-123); change it to match your tracker's ids (an invalid pattern falls back to the default, and folders made earlier are still found).
- `secret_extra_rules`: Your own rules for spotting secrets in handoffs and copied files, added to the built-in ones and separated by `;`: `HARD:pattern` blocks the handoff and withholds the file, `WARN:pattern` warns and masks the match (for `HARD` and `WARN` the pattern is a regular expression), and `NAME:wildcard` withholds files whose names match a simple wildcard such as `*.pem` (not a regular expression). Empty (the default) means the built-in rules only; add rules for your own token formats, they can only withhold more (only your settings file counts for this option, flags and environment variables are ignored).
- `evidence_total_max_mb`: The most data, in MB, that one evidence copy run (after a compaction, or for one handoff) copies in full; files beyond it are listed as withheld and left where they are, and nothing is deleted. Default 50 (allowed 10 to 500); raise it if large logs you need later are being withheld, lower it to save disk space.
- `watch_quota_mb`: When the plugin's local logs grow past this size, in MB, it shows a storage warning; nothing is deleted. Default 50 (allowed 0 to 10,000); `0` turns the warning off, raise it if you keep large logs on purpose.
- `measured_block`: When on, the plugin adds freshly measured facts (git branch, commit, changed files, background jobs) to the instructions Claude Code's summarizer gets; this applies only when the plugin's main module shapes the compaction. Default `false`, because the first turn after every compaction gets these facts, measured again, anyway; turn it on if summaries keep getting them wrong.
- `auto_evidence`: After each compaction, copy temporary files the session mentioned (such as logs or test output in a temp folder) into the temporary evidence folder, with size limits and a secret check, so they are still there when the work resumes. Default `true`; set `false` if you do not want these copies on disk.
- `rulings_pages`: Experimental, off by default: turning it on can lose a ruling (the compaction instructions then leave your rulings to these pages whenever the plugin counts none of your inputs unfiled and their last render reached the model, and that count can miss one; see [Limitations](#limits)). Meant to show the model, after each compaction, a resume or a fork, your rulings in force in this session (in a fork, its parent's too), rendered by the plugin's code from its handoffs and saved summary copies as up to 3 pages of at most 9,500 characters, with a further page going with your next prompt, and to check at the next turn's end that they arrived; what it is designed to do (not a guarantee) and the forms found so far that can lose, hide or delay a ruling are under [Rulings pages (experimental)](#rulings-pages-experimental). Default false; true (also 1, yes or on, in any case) turns it on, and any other value keeps the default; off gives the hook output, the compaction instructions and the resume block of 0.1.19, byte for byte, but for the approval line, which now names its action.
- `warn_ui`: Show the plugin's short pop-up notices in Claude Code when something needs your attention, for example when it pauses automatic work or saves a handoff, and one dim line in the conversation after each compaction saying whether it went well (the model does not see it). Default `true`; set `false` for fewer interruptions and check `/afk-compact:status` instead.
- `watcher`: `true` (the default) keeps local logs of how each compaction went, without any conversation text, and nothing is ever sent (you can share them yourself with `/afk-compact:report`); `false` stops new log entries and keeps the ones already written.
- `stall_min`: How long, in minutes, a background job must have been running before the local logs may flag it as stalled in `/afk-compact:status`; it is flagged once it has run this long and its output file has not changed for the last 15 minutes; a job whose output cannot be checked is never flagged. Default 60; lower it to hear about stuck jobs sooner, raise it if your jobs normally run for a long time with quiet stretches.
- `cache_ttl_s`: How long, in seconds, the local logs assume Claude Code's prompt cache (the stored conversation that makes the next request cheaper) stays fresh; a large compaction after a longer pause is flagged as likely costly. Default 300 (5 minutes); set `3600` if your sessions use the one-hour cache, so pauses that cost nothing are not flagged.
- `deny_class_patterns`: Your own rules for sorting blocked tool calls (permission denials) into categories in the local logs, written as `category=pattern` pairs (pattern: a regular expression) separated by `;`, where the category is `sleep-poll`, `routing`, `secret`, `write-guard`, `scope` or `other`. Empty (the default) uses the built-in rules; change it only if your own hooks block tools with messages the built-in rules put in the wrong category.
- `repo_roots`: Main checkout folders, separated by `;`, into which each published handoff may also be exported so a team can review and commit it; a repository also has to opt in with a `.claude/handoffs.json` file (see [Handoffs in git](#handoffs-in-git-repo-mode)). Empty (the default) keeps handoffs only in your private handoff folder; only your settings file counts for this option, flags and environment variables are ignored.
- `relaunch_auto`: `on` (the default): when a resumed session finds that a background job (such as a long test run) was lost when Claude Code exited, it starts the job again by itself if the job is read-only or on your allowlist and every safety check passes, otherwise it asks (see [Lost background jobs](#lost-background-jobs)); `shadow` only logs what it would have done and asks; `off` always asks (only your settings file counts for this option, flags and environment variables are ignored).
- `relaunch_allow`: Patterns (regular expressions, each starting with `^`), separated by `;`, for commands that are safe to run twice, such as a local test or build, which a resumed session may then restart by itself after a lost-job check. Empty (the default) means only read-only jobs restart by themselves; a command chained with others, one that reaches outside your machine, or a production command always asks (only your settings file counts for this option, flags and environment variables are ignored).
- `relaunch_quiet_s`: When the plugin cannot tell when a lost background job ended, the job's output must have been silent for this many seconds before the job counts as stopped and may be restarted. Default 120 (allowed 30 to 3,600); raise it for jobs that normally go quiet for longer.
- `restart_on_update`: `on`: right after a compaction, with nothing running and nobody typing, the plugin restarts the session on a newly installed Claude Code and keeps the same conversation (not active in this version yet, see [Restart on update](#restart-on-update-beta-opt-in) and `/afk-compact:status`); `shadow` only logs what it would do; `off` (the default) never restarts (any other value counts as `off`; only your settings file counts for this option, flags and environment variables are ignored).
- `unattended_prod_reads`: `false` (the default): a resumed session asks before any command that touches production and offers it for you to run, unless an approval you gave names that read-only command; `true`: a read-only production check the session writes itself may run without asking. Changes to production always ask, and so do production commands copied from a handoff unless an approval you gave names that read command (only your settings file counts for this option, flags and environment variables are ignored).
- `prod_patterns`: Extra patterns (regular expressions), separated by `;`, that mark a command as touching production, on top of the built-in rule, which looks for `prod`, `production` or `prd` as a separate word or part (as in `--context=prod-eu`). Empty (the default) means the built-in rule only; add your own environment or host names so the plugin asks before those commands too (these patterns can only make it ask more).
- `protected_branches`: Branch names or wildcard patterns, separated by `;`: a push to one, or a merge into one, always asks you again after a compaction or a resume, whatever you approved before. Empty (the default) means that no branch asks again only because of its name: your approval of an ordinary push or merge stays valid, for main too, while anything else on a branch of the built-in list asks again. Add main or your deployment branches to be asked each time, for example `main;qa-env;uat/*`. The built-in list (the remote's default branch, main, master, develop, staging, release and hotfix branches and similar) also counts for a command that comes without your approval, and entries only add to it (only your settings file counts for this option, flags and environment variables are ignored).
- `prune_protected_roots`: Absolute folders, separated by `;`, that `/afk-compact:prune` must never touch: when the handoff folder, the evidence folder, a `--root` folder or the cache state folder is one of them, lies inside one or holds one, prune refuses the whole run and deletes nothing. The same folder is recognised under another spelling too (a link, another Unicode form or letter case, a second mount of it), whole folder names are compared, and a folder that does not exist yet is protected too. Empty (the default) protects no folder; only your settings file counts for this option (the one in the `CLAUDE_CONFIG_DIR` folder when that is set), flags and plugin option values are ignored.
- `driver_skills`: Names of extra skills, separated by `;`, that drive a session as a repeating work loop, like the built-in `gsd-autonomous`, `gsd-execute-phase`, `gsd-manager`, `superpowers:executing-plans` and `superpowers:subagent-driven-development`; when such a loop is clearly still running at a compaction, the plugin starts it again afterwards so the loop goes on. Empty (the default) means the built-in list only; add your own loop skills (a paused, finished or unclear loop is shown to the model but never restarted, and a skill the session never used is never run).

### Exact rules for each setting

- `handoff_root`: Folder for handoffs and summary copies. Buckets are `<root>/<repo>/<ticket-or-topic>/`. Unset in every source (flag, environment, settings file), or set to the default path itself (Claude Code fills unset options in with their defaults), the default root is the only one written, and the old default `~/.claude/handoffs`, if it exists, is read too: its buckets, pins, `/clear` lineage, session records, successor claims and approval records count as the private store's. That default root is `$XDG_STATE_HOME/afk-compact/handoffs` when `XDG_STATE_HOME` is set to an absolute path (a relative one is ignored, as the XDG Base Directory rules say), else `~/.local/state/afk-compact/handoffs`. Any other value you set, `~/.claude/handoffs` included, is the only root read.
- `log_dir`: Watcher logs and per-compaction records.
- `disposable_root`: Automatic evidence copies, in dated folders. Unset in every source, or set to the default path itself, the default folder (`$XDG_STATE_HOME/afk-compact/disposable` when `XDG_STATE_HOME` is an absolute path, else `~/.local/state/afk-compact/disposable`) is the only one written; copies an earlier version made in the old default `~/.claude/trash-staging` stay there and are still read, because each handoff's `MANIFEST.tsv` names its copies by their full path. Any other value you set, `~/.claude/trash-staging` included, is used as it is.
- `disposable_keep_days`: Retention note in the handoff file, and `prune`'s default age (14 days while it is 0). The plugin deletes nothing on its own.
- `evidence_quota_mb`: Per-bucket evidence size that triggers a warning. Warn only.
- `queue_cmd`: An executable of your own for an optional question queue. It answers `list --json --session <sid>` with a `queue-stub/v1` object (the version tag is required), `adopt --lane <id> [--if-free] [--must-exist]` and `add --json ...` (the draft arrives on stdin); the full contract is `assets/queue-contract.md`, and `queue check` tests a program against it. **Settings file only.** See [Connect your own question queue](#connect-your-own-question-queue).
- `summary_form`: read when a compaction starts and kept with its record, so a change applies from the next compaction, after `/reload-plugins` or in a new session. Any other value reads as `handoff`, with a note in `/afk-compact:status`. With `native` and `native-plus`, `measured_block`, `precompact_turn` and `idle_digest` have no effect, and the idle handoff turn runs only from the idle-compaction minimum up, because the plugin does not read whether the work is finished.
- `triggers`: `false`: no plugin compactions, no nudge, no auto-continue. Shaping, copies and verdicts still run.
- `compact_target_tokens`: Compact at a clean turn end at or above this.
- `compact_soft_max_tokens`: Add one checkpoint nudge mid-turn at or above this.
- `native_window_tokens`: Your native auto-compact window, used for the clamp below. Unset (`0`): the compaction window Claude Code reports, read when the plugin loads, and again after a compaction, after a model change, after `/autocompact` and when the reported window differs at the start or end of a turn, from its summary context breakdown (estimated locally, no API request), and Claude Code's own auto-compact threshold as the native trigger when it reports one; from a Claude Code that reports no breakdown, or when the read fails, the `autoCompactWindow` setting when it holds a number (at most the model's window), else the model's window. The setting is read as Claude Code reads it: the highest settings file that names a window decides, and within a file the current model's value under `modelSettings`, where `/autocompact` saves, comes before the one for all models. A number you set here wins (the native trigger is then 33,000 tokens under it). The `config_effective` row records where the window came from (`window_from`) and Claude Code's `autocompact_source`.
- `boundary_delay_ms`: Wait before a turn-end compaction (500 ms after a nudge). A new turn cancels it.
- `cooldown_ms`: Minimum gap between plugin compactions.
- `max_auto_continues_per_hour`: Cap on automatic continues in a rolling hour. At the cap the session pauses and resumes by itself after 15 minutes, 1 hour or 4 hours, once the hour has room again, at most three times in 24 hours (see [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt)). `0` turns auto-continue off, the resume after a pause included, so every nudged cycle is a last cycle.
- `handoff_turn`: `true` (before 0.1.6 `halt`): before a compaction that no auto-continue follows right away, one more turn writes a handoff. `false` (`off`): no handoff turn. Case and spaces are ignored; any other value counts as `true`.
- `handoff_turn_max_tokens`: Tokens the handoff turn may use, at most what is left below Claude Code's own compaction point less 15,000; a turn after a nudge can have less room than this. A larger value raises `min_window`, the smallest window on which the plugin compacts; it does not move the target or the nudge.
- `precompact_turn`: `true` (before 0.1.6 `model`): before each planned compaction (the turn-end compaction at `compact_target_tokens`) the model gets one extra turn to write a handoff. `false` (`code`): code records the checkpoint alone, which saves usage. Case and spaces are ignored; any other value counts as `false`. See [The handoff turn before a planned compaction](#the-handoff-turn-before-a-planned-compaction).
- `idle_handoff_turn`: `true` (before 0.1.6 `auto`): while native idle compaction is off in your settings and the plugin does not compact the session either (it is below the idle-compaction minimum, `idle_compact` is `false`, `"autoCompactEnabled": false`, or plugin idle compaction failed twice), the model gets the idle handoff turn, one turn to write a handoff, about 49 minutes into an idle period, before the prompt cache expires. While your settings let Claude Code compact idle sessions, or cannot be read, the plugin checks about 55.5 minutes in and, if native idle compaction did not run, runs that turn only when it does not compact the session itself (see `idle_compact`): below the idle-compaction minimum, with `idle_compact: false`, or after plugin idle compaction failed twice. `false` (`off`): never. `yes`, `1` and the old `on` count as `true`; `no`, `none`, `disabled` and `0` count as `false`; any other value counts as `false`, and `/status` shows a note. Case and spaces are ignored. See [Idle compaction](#idle-compaction).
- `idle_compact`: `true` (before 0.1.6 `auto`): plugin idle compaction. While native idle compaction is off in your settings (`"idleCompaction": false`) and automatic compaction is on, the plugin compacts a main conversation of 200,000 tokens or more itself, about 54 minutes after its last request, before the prompt cache expires (`CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS` changes the minimum, as it does for Claude Code). While your settings let Claude Code compact idle sessions, or cannot be read, the plugin compacts such a conversation itself at its 55.5-minute check when Claude Code did not, agents running or not. `false` (`off`): never; the idle handoff turn runs in its place. `yes`, `1` and `on` count as `true`; `no`, `none`, `disabled` and `0` count as `false`; any other value counts as `false`, and `/status` shows a note. Case and spaces are ignored. See [Idle compaction](#idle-compaction).
- `idle_handoff_min_tokens`: No idle handoff turn below this context size, unless the work lane reads finished after an idle compaction (until your next message), nor at an unknown size. Not a compaction threshold, except when keep-warm stops at its cutoff, at the last moment the waiting compaction or turn can run, or in the band near a usage limit, with an agent, a workflow or a working teammate still open (see `keep_warm_hours`): native and plugin idle compaction go by `CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS` (200,000 by default, never below 100,000), and while the plugin compacts, the turn runs only from this value up to that minimum.
- `idle_handoff_near_limit`: `run`: the idle handoff turn runs at any usage share, also with a limit at 90% or more. `skip-spend`: no idle handoff turn while a spend limit (the window Claude Code reports as `spend_limit`, a money cap such as a Claude gateway's) is at 90% or more; the five-hour and seven-day plan windows do not stop it. `skip`: no idle handoff turn while any reported limit is at 90% or more. Both read the limits as plugin idle compaction does: a reading counts until its limit resets (the session's own, its status line's and your other sessions' on this machine, the latest of each period), and the turn is skipped only when every period of a limit is at 90% or more; one with room, or no reading that counts, lets it run. Plugin idle compaction and keep-warm follow their own rule whatever the value ([Near a usage limit](#near-a-usage-limit)). Each skip or stop for a limit (`handoff_skipped`, and keep-warm's `keep_warm_stop`) logs the rule that decided in `rule` (this setting's own skips: `option-skip` or `option-skip-spend`), and names each window Claude Code reported with the share of the reading that decided, in `windows` (where readings disagree, the one with room, which can be another session's) (for example `["seven_day:94", "five_hour:40"]`, or `["arm:95"]` when no window was reported yet and the reading from when the timer was set decided); Claude Code reports only the five-hour, seven-day and a gateway's spend window to plugins, no per-model weekly window. Case and spaces are ignored; any other value counts as `run`, and `/status` shows a note.
- `idle_digest`: After an idle compaction whose work is finished or blocked on you, with nothing running (no agents, background shells or workflows): `off` (the default in this version) sends nothing and asks for no digest: the next turn starts nothing and says in one line where the lane stands, with its `Basis:` line, then what needs you; `submit` sends one turn right away that prints the away digest; `return` sends nothing, and your next message opens with a short pointer before its answer. Case and spaces are ignored; any other value counts as `off`. See [The away digest](#the-away-digest).
- `keep_warm_hours`: While the main session is idle and one of its own background jobs is open (an agent, a workflow or a background shell; a teammate only while it works; a Monitor or a scheduled task does not count), on the one-hour cache and not near a usage limit (see [Near a usage limit](#near-a-usage-limit)), the plugin sends a hidden one-word request on the session's own conversation about every 50 minutes, for at most this many hours of the idle gap; then, with an agent, a workflow or a working teammate still open (not a background shell alone), plugin idle compaction runs while the cache is warm, from `idle_handoff_min_tokens` up (the idle handoff turn only where plugin idle compaction is off: `idle_compact: false`, automatic compaction off, or after plugin idle compaction failed twice). `0`: off. Allowed 0 to 24, fractions too (`1.5` is an hour and a half; below about 50 minutes nothing is ever sent, since the first request comes 50 minutes into the gap); a value outside is clamped, and `/status` shows a note. See [Keeping the cache warm while jobs run](#keeping-the-cache-warm-while-jobs-run).
- `resume_proceed`: `true` (before 0.1.6 `auto`): a resume you start goes on with the handoff's next step after its report. `false` (`confirm`): it stops after the report and waits for your go. The resume after a compaction is not affected. The stricter value of your settings file, a flag or an environment value wins.
- `handoff_reuse_window_min`: A handoff the model starts on its own less than this many minutes after its last one, with nothing changed since, reuses that one instead of writing a new one. `0`: no reuse by time; the newest handoff is still reused when nothing at all happened since it.
- `ticket_pattern`: Regular expression that finds the ticket id in a branch name, for the handoff folder (group 1 if it has one, else the whole match). The id must be letters, digits, `.`, `_` or `-`. An invalid pattern counts as the default, and folders made under the default are still found after a change.
- `secret_extra_rules`: Your own secret rules beside the shipped ones, separated by `;`: `HARD:<regex>` blocks a handoff and withholds a file, `WARN:<regex>` warns and redacts, `NAME:<glob>` withholds a file by its name. At most 32 rules, each regex at most 200 characters. They can only withhold more. **Settings file only** (see above).
- `evidence_total_max_mb`: The most evidence one sweep or handoff copies in full; a file beyond it is not copied (`withheld: over-total`, listed with its size and hash) and stays where it is. Nothing is deleted.
- `watch_quota_mb`: Size of the local compaction logs that raises a storage warning. Warn only; nothing is deleted. `0`: no warning.
- `measured_block`: Also send the measured facts block to the summarizer (mod path only). The resume block always carries a fresh measurement.
- `auto_evidence`: Copy the temp files a session cited into `disposable_root` after a compaction.
- `rulings_pages`: The feature is experimental and can lose, hide or delay a ruling in forms not listed under [Rulings pages (experimental)](#rulings-pages-experimental); the listed forms are those found so far. **What it is designed to do (not a guarantee).** The pages are meant to keep the rulings you gave in a session (your standing orders and limits) in front of the model across compactions, without relying on the summary alone. After each compaction, a resume or a fork, code is meant to render the rulings in force from the plugin's handoffs and saved summary copies into up to three pages of at most 9,500 characters, with a further page going with your next prompt; a fork is meant to get its parent session's rulings too, and after a `/clear` the plugin links, the new session is meant to get a count of the earlier session's rulings, with the command that prints them. Each ruling is meant to show your own words as the transcript holds them, with what a summary added only as a note marked unverified, and to end only by a later ruling of yours that replaces it. The compaction instructions are meant to leave rulings to the pages only while every input of yours is filed and the last pages reached the model, and to ask the summary for every ruling in full otherwise. A turn's end is meant to check that the pages arrived and to send a missing page again with your next prompt. **Forms that can lose, hide or delay a ruling.** Those found so far, and what the pages were measured to cost, are listed under [Rulings pages (experimental)](#rulings-pages-experimental). **Off.** `false`: none of the above; the hook output, the compaction instructions and the resume block are 0.1.19's, byte for byte, but for the approval line, which now names its action. The helper, the launcher and the mod read a value the same way: `true`, `1`, `yes`, `on` and `false`, `0`, `no`, `off` in any case (a JSON boolean, 1 or 0 too); any other value keeps the default. Turned off through the plugin's option (`CLAUDE_PLUGIN_OPTION_RULINGS_PAGES`), the rulings hook commands end in the launcher before the helper starts; turned off in `settings.json` alone, or left at the default, which Claude Code 2.1.334 does not pass to the hooks as an option, the helper ends them after it starts. `handoff read`, `rulings show` and the 4 MiB handoff read stay either way.
- `warn_ui`: Toasts and status-line warnings for escalations, and the `afk-compact: compaction ok · …` line (`compaction ok-unclosed · …` for a summary with no closing line, or `compaction NOT …` with a pointer to `/afk-compact:status`) after each main compaction: the summary's verdict, whether its copy was saved, a handoff it follows and the jobs still running (`compaction done · plugin step failed` when the plugin's own step after it failed). Never in a subagent, and not yet after a compaction only the classic hooks handled (`classic-only` in `/afk-compact:status`); the model does not read it.
- `watcher`: `true` (before 0.1.6 `shadow`) keeps local, content-free logs of every compaction; `false` (`off`) writes no watcher rows. Nothing is sent; share them with `/afk-compact:report`. Case and spaces are ignored. Any other value counts as `true`, with one note per session in the log and a line in `/afk-compact:status`.
- `stall_min`: Minutes without progress before the watcher calls work stalled.
- `cache_ttl_s`: Warm/cold prompt-cache estimate used by the watcher.
- `deny_class_patterns`: Patterns that sort permission denials into classes.
- `repo_roots`: Main checkouts, separated by `;`, in which you accept exports into the repository. **Settings file only.** See [Handoffs in git](#handoffs-in-git-repo-mode).
- `relaunch_auto`: `on`: a lost background job may start again by itself when every check passes. `shadow`: log the verdict, always ask. `off`: always ask. **Settings file only.** See [Lost background jobs](#lost-background-jobs).
- `relaunch_allow`: Patterns (each starts with `^`, at most 200 characters, at most 32), separated by `;`, for repeat-safe local commands that may start again by themselves after a lost-job check. A chained command, an outward step or a production command always asks. An invalid pattern is dropped and logged. **Settings file only.** See [Lost background jobs](#lost-background-jobs).
- `relaunch_quiet_s`: Seconds without output before a lost job counts as quiet, when its end time is unknown.
- `restart_on_update`: `on`: the plugin moves a session onto a newly installed Claude Code by itself, right after a compaction. `shadow`: log what it would do, restart nothing. `off`: never. Any other value counts as `off`. **Settings file only.** See [Restart on update](#restart-on-update-beta-opt-in).
- `unattended_prod_reads`: `false` (before 0.1.6 `forbid`): a resumed session asks before any production step and offers a command for you to run, unless an approval of yours that carried over names that production read command and its targets (your explicit approval wins over the setting; see Approvals below). `true` (`allow`): a read-only production check that the session builds itself, or a lost read-only production job, may run without asking. Production writes always ask, and so do production commands copied from a handoff unless an approval of yours that carried over names that read command. Case and spaces are ignored; any other value counts as `false`. **Settings file only.**
- `prod_patterns`: Extra patterns, separated by `;`, that mark a command as production, beside the shipped class (`prod`, `production` or `prd` between non-letters, as in `--context=prod-eu` or `db.prod.example.com`, but not `product`). At most 32, each at most 200 characters; an invalid one is dropped and logged. They can only make the plugin ask more.
- `protected_branches`: Branch names or globs, separated by `;`, where your approval never carries over: a push to one, or a merge into one, is an explicit gate and always asks again (see Approvals below). They also count as protected beside the shipped list (the remote's default branch, `main`, `master`, `trunk`, `develop`, `development`, `stable`, `staging`, `gh-pages`, `prod`, `production` and their `-`, `_` or `/` children, `release`, `releases` and theirs, `hotfix/…`). A name on the shipped list alone does not make your own approval of an ordinary push or merge lapse, but an approval that says more than that asks again there; the list also decides for a command taken from another session's handoff and for the automatic restart of background jobs. `*` matches any characters within one part of the name, `**` any characters across `/`, `?` one character; a leading `refs/heads/` is ignored, and case does not matter. Example: `main;qa-env;uat/*`. They can only add: there is no exclusion, so no entry can unprotect `main` or any other shipped branch. At most 32 entries, each at most 200 characters. An entry that starts with `!`, `-` or `/`, holds a space, `..`, `:` or a regular-expression character (`^ $ ( ) [ ] { } |` and `\`), or is otherwise no possible branch name is ignored: the rest of your list and the shipped list still apply, the entry is logged by its position, and `/afk-compact:status` prints a warning for it. **Settings file only** (see above).
- `prune_protected_roots`: Absolute folders, separated by `;` (`~/` is read as your home folder). Before it lists anything, `prune` compares every folder it would read or delete in (`handoff_root`, `disposable_root`, the old default folders, each `--root` and the cache state folder) with each entry, by identity: each folder that exists on either path is compared by its device and inode number, so another spelling of the same folder (a link, an NFD or NFC form of a name, other letter case on a case-insensitive volume, a macOS `/System/Volumes/Data` alias, a bind mount, and under Git for Windows' or Cygwin's Perl a junction or short name) still matches. A root also holds a protected folder when the same folder is reached under the root by its own trailing folder names (a root at a volume or mount that leads to it, such as `/System/Volumes/Data` holding a folder in your home folder), and on macOS every path is also compared through the Data volume's `/System/Volumes/Data` prefix, so `/System/Volumes` holds that folder too. An entry's `..` after a link is read as the system reads it (`a/..` with `a` a link to `x/y` is `x`). The parts of a path that do not exist yet are compared as text, by whole folder names (`/a/bc` is not inside `/a/b`), in Unicode NFC form and ignoring letter case. As an extra check, both paths are also compared as text after links are resolved (an entry's `..` also read as text), ignoring letter case on macOS and Windows, so there a folder that differs only in case refuses even on a case-sensitive volume. Where the system gives no usable inode number (a native Windows Perl, which reports 0), only that text check runs, so a junction, short name or second mount is not recognised there; on a Perl without the Unicode::Normalize module the text forms are not NFC-normalised. A folder that is an entry, lies inside one or holds one refuses the run: `REFUSED: protected-root` names each such folder and entry, nothing is listed as deletable and nothing is deleted, in the dry run and with `--apply`. An entry that is not an absolute path refuses too. With `--apply`, just before each file is deleted its folder is checked again by identity, and so is each empty folder before it is removed, so a folder that became a link into a protected path after the check is neither deleted from nor removed (the file is reported as failed); a change in the instant between that check and the delete itself is not seen. A `MANIFEST.tsv` row is marked `pruned` only after its file is deleted, so an apply that is killed between the deletes and the marking leaves those rows unmarked, and `verify` then reports those copies as `missing`, though they were pruned. `prune --protect DIR` (repeatable) adds entries for one run. **Settings file only**, a protective list (see Protective lists above for `CLAUDE_CONFIG_DIR`).
- `driver_skills`: Skill names, separated by `;`, that drive a session as a loop, beside the shipped list (`gsd-autonomous`, `gsd-execute-phase`, `gsd-manager`, `superpowers:executing-plans`, `superpowers:subagent-driven-development`). When a session invoked one and the loop is clearly live at the compaction (one of its own steps is mid-turn, or an agent, workflow or teammate it launched still runs), its measured facts carry an `Active driver:` line with the exact command, and the resume after a compaction or a handoff runs that command again (with the session's GSD workstream for a GSD loop). A skill whose own text runs gsd-tools (a GSD loop) counts without being listed; a listed skill typed after a GSD command in one message (`/gsd-resume-work --ws <name> and /<skill> <args>`) counts with its arguments. The driver is the outermost loop the session invoked: a loop that another one runs as its own step (`gsd-autonomous` running `gsd-execute-phase`) never replaces it; another kind of loop invoked after your prompt takes over. A loop that paused itself (`/gsd-pause-work`, or a new HANDOFF.json or .continue-here file of its own) shows as a `Paused driver:` line; one that ended (a finishing skill, GSD work on another workstream) has no line. In every other case a `Was driving:` hint names the command to re-enter only if the next step belongs to it, until the loop is invoked again: its turn ended with none of its agents, workflows or teammates running (a background command, a monitor, a scheduled task or a wake-up may be a server, a watch or a timer that outlives the loop, for example while it waits for you), a single-phase `gsd-execute-phase` marked its phase complete or went on to another GSD command (its own review gate too), it was invoked with arguments the command cannot repeat whole (prose that may limit the run), you interrupted it, you sent a prompt of any kind (also one typed while its turn runs, a status look, `/goal`, `/loop` or one of this plugin's skills), another session sent a message, the session was resumed in a new process, a checkpoint says `Step 1: none: task done`, or the transcript leaves it unclear. A loop that is live but quiet may show as that hint. The plugin's handoff turn never counts as the loop stopping, and neither does the checkpoint turn its nudge asks for when the plugin will resume the work by itself (not when auto-continue is paused, or that turn asks you something). Only an `Active driver:` line is ever run. A skill the session never invoked is never run.

### How the thresholds are clamped

The plugin keeps its own thresholds below the point where native auto-compaction fires, which it estimates as your window minus 33,000 tokens:

- target (the planned compaction) = the smaller of `compact_target_tokens` and that native point minus 100,000, and never above a `compact_soft_max_tokens` you set (any value but the default: 600,000 counts as not set, also when you typed it, so to hold the planned compaction there set 599,999);
- soft maximum (the nudge) = the smaller of `compact_soft_max_tokens` and that native point minus 52,000, but never below the target;
- on windows under about 329K with the defaults (313K with `handoff_turn` off), plugin compactions and the nudge are off for that session. Native auto-compaction, shaping, copies and verdicts still run.

| Window | Claude Code compacts at | Planned compaction | Nudge |
|---|---|---|---|
| under 329K | 33K below the window | off | off |
| 400K | 367K | 267K | 315K |
| 500K | 467K | 367K | 415K |
| 533K | 500K | 400K | 448K |
| 800K | 767K | 400K | 600K |
| 1M | 967K | 400K | 600K |

**Why the plugin compacts before the 400K you set.** On a window under about 533K Claude Code's own compaction would come soon after 400K tokens, or before it, and often in the middle of a task. The plugin only compacts at the end of a turn, so it leaves 100,000 tokens for that turn to finish. From a window of about 533K on, the planned compaction is at 400K. When the point is lower than your setting, `/afk-compact:status` says so and names the window that gives your setting. To compact earlier, lower `compact_target_tokens`. A `compact_soft_max_tokens` set below the target brings the planned compaction down to it: with 300,000 on a 1M window the plugin compacts at 300K. Under 180,000 it turns plugin compactions and the nudge off.

**A target above 400K.** On a window that leaves room for it, a higher `compact_target_tokens` takes effect as it is: 600,000 on a 1M window compacts at 600K. When it is above the nudge point and `compact_soft_max_tokens` is at its default, the nudge moves up to the target.

**A nudge point at or below the target.** The nudge comes with the result of a tool call of the main conversation. A turn that makes such a call after passing the point gets the nudge, and a nudged turn gets no handoff turn of the `precompact_turn` kind before its planned compaction. A turn that passes the point only with its answer, and calls no tool after it, gets no nudge and keeps that handoff turn. To keep it in every case, leave the nudge point well above the target.

- Claude Code treats windows below 100,000 as 100,000. `/afk-compact:status` ends its `thresholds:` line with `min_window <N>`, the smallest window that turns plugin compactions on with your settings (`min_window 329000` with the defaults; another number when Claude Code reports a compaction point of its own that is not 33,000 below the window), or `min_window never` when `compact_soft_max_tokens` is set too low for any window (below 180,000); the next line then says so. On a window below it, the next line reads `plugin compactions off: window <W> is below <N>, the smallest for these settings`.

Every clamped value is logged, and `/afk-compact:status` marks it with `(clamped from <configured>)`. The window is read again after a compaction, after a model change, after `/autocompact` and when Claude Code reports another one at the start or end of a turn, unless `native_window_tokens` sets it. Status never shows a negative threshold: a window too small for plugin compactions is shown as off.

## Idle compaction

With `"idleCompaction": false` in your Claude Code settings, afk-compact now compacts long idle sessions itself; before this version that setting meant no idle compaction at all. Set the plugin option `idle_compact` to `false` to keep none.

```mermaid
flowchart TD
  A["Last request<br/>context at or above the minimum"] --> B{"Native idle compaction<br/>on in your settings?"}
  B -- yes --> C["about 54 min:<br/>native idle compaction"]
  B -- no --> D["about 54 min:<br/>plugin idle compaction"]
  C -- did not run --> E["55.5-minute check:<br/>plugin idle compaction"]
  A -.->|"between idle_handoff_min_tokens<br/>and the minimum"| F["idle handoff turn<br/>(one turn, no compaction)"]
```

Illustrative: the default minimum is 200,000 tokens, and the idle handoff turn runs only where neither compaction does.

Three things can happen to a long session that sits idle, and this page keeps their names apart:

- **Native idle compaction** is Claude Code's own: about 54 minutes after the last request of a main conversation at or above the idle-compaction minimum. That minimum is `CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS`: 200,000 tokens by default, never below 100,000.
- **Plugin idle compaction** is afk-compact's (`idle_compact`): it compacts the session itself: about 54 minutes after the last request when native idle compaction is off in your settings, or at a check at 55.5 minutes when native idle compaction did not run. It uses the same minimum, read from the same variable, except when keep-warm stops at its cutoff, at the last moment the waiting compaction or turn can run, or in the band near a usage limit, with an agent, a workflow or a working teammate still open: from `idle_handoff_min_tokens` up then (see [Keeping the cache warm while jobs run](#keeping-the-cache-warm-while-jobs-run)).
- **The idle handoff turn** (`idle_handoff_turn`) does not compact. It gives the model one turn to write a handoff, and it runs only where neither compaction does: from `idle_handoff_min_tokens` up to the idle-compaction minimum. With `idle_compact: false`, automatic compaction off, or after plugin idle compaction failed twice, it also runs above the minimum. `idle_handoff_min_tokens` is not a compaction threshold, except when keep-warm stops at its cutoff, at the last moment the waiting compaction or turn can run, or in the band near a usage limit, with an agent, a workflow or a working teammate still open. At the default minimum a 265,000-token session goes to idle compaction, whatever that setting holds.

With `idle_handoff_min_tokens` at 100,000, the default minimum and a default install, an idle session gets this: 200,000 tokens or more, native idle compaction (Claude Code), else plugin idle compaction at the 55.5-minute check; 100,000 to 200,000, the idle handoff turn; below that, nothing (a work lane that reads finished gets the turn at any known size). At the default 200,000 there is no handoff band. `/afk-compact:status` prints these bands from the values your session uses.

Native idle compaction compacts the conversation before the one-hour prompt cache expires, so coming back does not mean reading the whole context again at full price. It is on by default and runs in every session of a long main conversation, with or without this plugin; Claude Code decides per account whether it actually runs. `"idleCompaction": false` in your Claude Code settings turns it off. The plugin never changes that setting.

**Who compacts an idle session.**

| Your Claude Code settings | Sessions with afk-compact enabled | Sessions without it |
|---|---|---|
| `"idleCompaction": false` | plugin idle compaction, in the terminal, about 54 minutes after the last request, with plan usage limits and 200,000 tokens or more (below); in headless and Desktop sessions see [Limits](#limits) | nobody |
| no `idleCompaction` key, or `true` (a default install) | native idle compaction; in the terminal afk-compact shapes it, checks at 55.5 minutes and runs plugin idle compaction when native idle compaction did not run; in headless and Desktop sessions it shapes it only | native idle compaction, unshaped |
| `"autoCompactEnabled": false` | nobody (the idle handoff turn may run) | nobody |

To have idle compaction only in sessions where afk-compact is enabled, set `"idleCompaction": false` in your user `settings.json` (`~/.claude/settings.json`, or the one under `CLAUDE_CONFIG_DIR`). A default install keeps native idle compaction in every session, plugin or not, and the plugin cannot stop that. A project's `.claude/settings.json` or `.claude/settings.local.json`, a `--settings` value or managed settings can turn native idle compaction back on for one session; `/afk-compact:status` shows what the current session uses and notes when native idle compaction is on. Cowork and remote sessions read their own settings and do not load the plugin from your machine, so neither your setting nor the plugin reaches them (not tested). If your organization allows managed mods only, plugin idle compaction does not run either.

**Plugin idle compaction (`idle_compact`, `true` by default).** While native idle compaction is off in your settings and automatic compaction is on, the plugin compacts an idle main conversation itself: about 54 minutes after the last request of a turn that left it at 200,000 tokens or more (`CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS` sets another minimum, as it does for Claude Code, never below 100,000), with nothing new since. It is one compaction with the plugin's instructions, shaped, copied and given a verdict like the plugin's other compactions, and its resume block is an idle one (below). The plugin sends nothing after it, except, with `idle_digest: submit`, the away digest turn when the work reads finished or blocked and nothing is running (see [The away digest](#the-away-digest)). Agents and workflows keep running through it. In a headless session (`claude -p` with streamed input, the Agent SDK, the desktop app) it does not run yet; see [Limits](#limits).

It does not run when:

- the cache has probably expired: more than 58 minutes passed since the last request, or the plugin's timer came more than a minute late (for example after the computer slept);
- the conversation's prompt cache is the five-minute one: Claude Code is set to it (`"promptCacheTtl": "5m"` in your settings, or `CLAUDE_CODE_PROMPT_CACHE_TTL=5m`, `FORCE_PROMPT_CACHING_5M` or `CLAUDE_CODE_MESSAGES_PROMPT_CACHE_TTL=5m`), or no cache length is set and Claude Code reports no five-hour or seven-day plan usage window (an API key, Bedrock, Vertex, or a Claude gateway, which reports only a spend limit); or prompt caching is turned off (`DISABLE_PROMPT_CACHING`). A one-hour cache set the same way (`"1h"`, or `ENABLE_PROMPT_CACHING_1H`) counts without a plan window;
- a turn is running, a prompt is arriving, another compaction is running or ran since the turn ended, or you typed in or recalled into the prompt box in the last minute, or you started or resumed the session in the last minute (the plugin does not see scrolling or dialogs);
- the session changed (for example after `/clear`), or another Claude Code process took it over;
- the Claude Code version or the model is not the one that set the timer (a new Claude Code process picked up the session, or you switched the model with `/model` since the last request), so its cache would be cold;
- `triggers` is `false`, the window is too small for plugin compactions, or halt mode is on after a thrash or after bad summaries (halt for the auto-continue cap does not stop it);
- a usage limit is near (see [Near a usage limit](#near-a-usage-limit));
- a keep-warm request found the conversation's cache cold, until the session's next request (`fork-miss`, see [Keeping the cache warm while jobs run](#keeping-the-cache-warm-while-jobs-run));
- the conversation is below the minimum (from `idle_handoff_min_tokens` up when keep-warm stops at its cutoff, at the last moment the waiting compaction or turn can run, or in the band near a usage limit, with an agent, a workflow or a working teammate still open, see [Keeping the cache warm while jobs run](#keeping-the-cache-warm-while-jobs-run)).

If it fails twice in a row in a session (a hook refused it, or Claude Code did not compact), it stays off until the plugin loads again, and the idle handoff turn below takes its place. `idle_compact: false` turns it off.

**Cost.** One summary call that reads the warm cache (an estimate: about $0.15–0.35 on Opus at 240,000 tokens at list prices, not measured), plus a smaller first request when you come back. Coming back uncompacted after the cache has expired reprocesses the whole context as uncached input ([docs](https://code.claude.com/docs/en/costs#why-usage-climbs-in-a-long-session)). The idle handoff turn below costs several times the summary call, so the plugin does not run it before plugin idle compaction.

What the plugin does with an idle compaction, native or plugin:

- **Shaping and copy.** It shapes it like any other automatic compaction, saves the copy and gives the verdict. It tells it apart from a mid-turn compaction by the long gap since the last turn and by Claude Code's own notice after it; the watcher records which compactions ran while idle, and warns when one ran without the plugin's shaping. Should Claude Code start naming idle compactions with a trigger of their own, the plugin treats them like automatic ones.
- **Resume on return.** The resume block goes to the first turn after the compaction. While a background agent runs, Claude Code's own side requests, such as the summary it writes of that agent, do not take it. If the block is more than 10 minutes old by then, the plugin measures git and background work again before it delivers the block. Its list of background work shows a task as ended once a notification reported it ended (the one that opens the turn, or an earlier one while the session sat idle); the list itself is written only when a turn ends. The block says the session was idle: the messages Claude Code keeps after the summary are checked first and what they show done is skipped (the summary is written without them, so its next step can be stale), and the message that opens the turn leads, so a new request of yours replaces the handoff's next step unless it asks to continue. The session tells you in at most three lines what ended, what is still running and what waits on you. A turn opened by a background result handles that result, then goes on with the next step unless that step needs you or is an explicit gate (a deploy, a change to an environment, its secrets or production data, infrastructure, a force-push, a branch, tag or recursive delete, or a push to a branch you listed in `protected_branches`); when the next step waits on you or on such a gate, the session goes on with the other next steps that do not depend on it. While halt mode is on, it handles the result and then stops; the plugin resumes the work when the pause ends. When such a turn took the block, your first message gets the whole block again, measured afresh, with a note of when it went out before.
- **Nothing on its own.** After a compaction the plugin did not start, it sends nothing on its own, except, with `idle_digest: submit`, the digest turn of a finished or blocked lane, right after the compaction or after a background result's turn did the step that result unblocked (see [The away digest](#the-away-digest)); a background result can still open a turn, and that turn gets the resume block.
- **Background work.** Background shells, agents and workflows keep running through an idle compaction. Resume checks them as after any compaction, and a background result does not clear halt mode.
- Subagents are not compacted while idle; only the main conversation is.

**The idle handoff turn (`idle_handoff_turn`, `true` by default).** It writes a handoff and does not compact; it runs only where neither idle compaction does, from `idle_handoff_min_tokens` up. While native idle compaction is off in your settings and the plugin does not compact the session either (the conversation is below the idle-compaction minimum, `idle_compact` is `false`, `"autoCompactEnabled": false`, or plugin idle compaction failed twice), about 49 minutes after a turn ends with nothing new since, the plugin submits one turn of its own that writes a handoff while the context and the cache are still there. With the default minimums (`idle_handoff_min_tokens` is also 200,000) that means: only with `idle_compact: false`, automatic compaction off, or after plugin idle compaction failed twice. While your settings let Claude Code compact idle sessions, or the plugin cannot read them, it goes by what actually happened: about 55.5 minutes after the turn ends (Claude Code compacts at about 54, and the cache lasts until 60) it looks in its own records for a compaction since that turn. If there was one, it does nothing; if there was none, for whatever reason (Claude Code can keep native idle compaction off for your account even when your settings allow it, or skip it), the plugin compacts the session itself while the cache is still warm (see **Plugin idle compaction at the 55.5-minute check** below), and submits the idle handoff turn then only when it does not compact: below the idle-compaction minimum, with `idle_compact: false`, or after plugin idle compaction failed twice. It logs how often Claude Code stayed silent, with the idle mode Claude Code last cached as a hint it never decides on. `false` turns it off. That turn uses the machinery and the limits of [the handoff turn](#the-handoff-turn-of-a-last-cycle), launches no agents or workflows, and ends with the skill's report, whose `Needs you:` list repeats any question its previous reply asked you. No compaction follows it. When a background result arrived during it, which that turn only notes, one automatic continue follows so that the session acts on the result (within `max_auto_continues_per_hour`; none with `0`, or when you typed into the turn); otherwise nothing follows. It runs at most once per absence: a background result does not start a new one, only a message you send does.

It is skipped when:

- at the 55.5-minute check: Claude Code compacted the session since the turn ended, the plugin compacts instead (at its minimum or more), its compaction there was skipped (see below for the two skips that still run this turn), or agents or workflows are running;
- `triggers` is `false`, or the window is too small for plugin compactions;
- the context size is unknown, or below `idle_handoff_min_tokens` while the work lane does not read finished (it can read finished only after an idle compaction, until your next message: see [The away digest](#the-away-digest)); the other limits here still apply;
- a turn is running, a prompt is arriving or a plugin compaction is in flight, or the last turn did not end normally;
- the cache lasts five minutes: Claude Code is set to the five-minute cache (as for plugin idle compaction above), or no cache length is set and it reports no five-hour or seven-day plan usage window (for example with an API key, Bedrock, Vertex or a Claude gateway, which reports only a spend limit); or prompt caching is turned off;
- with `idle_handoff_near_limit: skip`, any reported limit is at 90% or more; with `skip-spend`, a spend limit is at 90% or more (each by every reading that counts: see [Near a usage limit](#near-a-usage-limit));
- a handoff was published since your last message, or any handoff turn ran in the last hour;
- the session changed (for example after `/clear`);
- a keep-warm request found the conversation's cache cold, until the session's next request (`fork-miss`);
- the turn would start after minute 55.5 (for example after the computer slept).

**Cost.** Each tool call of that turn reads the context again from the cache. At 15 calls on a 250,000-token context that is about 3.75 million cached input tokens (an estimate), roughly 15 times the input of the idle compaction alone. On a subscription it counts toward your usage limits. This is why it runs only as the fallback when native idle compaction is off or did not run; set `idle_handoff_turn` to `false` to save that usage. By default (`idle_handoff_near_limit: run`) it also runs when a limit is at 90% or more, so it counts toward an allowance that is nearly used up and can take you past it; if your plan has extra usage turned on, usage past a plan limit may be billed as extra usage. Set `idle_handoff_near_limit` to `skip` to keep it out near any limit, or to `skip-spend` to keep it out near a spend limit (a money cap) while it still runs near a plan limit.

**Plugin idle compaction at the 55.5-minute check.** When your settings let Claude Code compact idle sessions (or cannot be read) and, at the 55.5-minute check, the plugin finds no compaction since the turn ended, it compacts the main session itself instead of submitting the turn above, while the cache is still warm: a conversation of 200,000 tokens or more (the idle-compaction minimum, as above), also while agents or workflows run (subagents, teammates, workflow agents), since Claude Code does not compact a session while they run. It is one compaction with the plugin's instructions, shaped, copied and given a verdict like its other compactions. The agents keep running through it. Its resume block is an idle one, so the turn their result opens, or your return, gets it as described above; the plugin sends nothing after the compaction, except, with `idle_digest: submit`, the away digest turn when the work reads finished or blocked and nothing is running. It is skipped for the same reasons as plugin idle compaction above, also when automatic compaction was turned off since the turn ended (`"autoCompactEnabled": false`), and it counts toward the same two failures in a row. A skipped compaction is not followed by the idle handoff turn, except in two cases with no agents or workflows running: halt mode after a thrash or bad summaries, which stops the plugin's compactions but not that turn (with `idle_handoff_near_limit: run` also when a limit is at 90% or more, and with `skip-spend` when that limit is not a spend limit), and automatic compaction turned off; then the check runs the idle handoff turn, as it did before it could compact. Below the minimum it runs the idle handoff turn instead, unless agents or workflows are running (it compacts from `idle_handoff_min_tokens` up when keep-warm stops at its cutoff, at the last moment the waiting compaction or turn can run, or in the band near a usage limit, with an agent, a workflow or a working teammate still open). When Claude Code refuses it (a turn started at that moment, or a headless session such as `claude -p` or the SDK, which cannot compact between turns), the plugin logs the refusal and does not try again before another turn has ended and the next check comes round. With `idle_compact: false` it does not run: the check runs the idle handoff turn, and does nothing while agents or workflows run. While native idle compaction is off in your settings, plugin idle compaction above takes its place.

### The away digest

In this version the digest is off by default (`idle_digest: off`): the lane is read as described below, but wherever the away digest would be printed, the turn starts nothing and says in one line where the lane stands, with the `Basis:` line, then last what needs you (numbered, each with what it blocks) or `Nothing needed from you`, and the plugin sends no turn of its own. Set `idle_digest` to `submit` or `return` for the full digest.

Every compaction summary carries the work lane's state on its `Status:` line, which the model sets when it writes the summary, and marks each next step `todo` or `done` (`· done`; a mark after a dash, a bullet or a colon, or in brackets of its own (`(done)`), reads the same, also with a note in brackets after it (`— done (commit 1a2b3c)`); a mark inside brackets is a note's and never counts: `— todo (review: done)` and `· todo (build · done)` stay todo): `working` (a step can start, or a job runs whose result the work acts on), `finished` (every listed step done, nothing running), `hard-blocked` (all that is left waits on you, nothing running) or `soft-blocked` (all that is left waits on you, something still running). A step still to do also says what it needs before it can start: `waits: job` (a running job's result), `waits: you` (your answer or approval) or `waits: none` (no other step and no answer; an order you already gave is enough, also for a later turn), after a dash, a bullet or a colon too (`- waits: you - todo`); unlike a step mark, a wait mark inside brackets counts. After an idle compaction the plugin reads that state and checks it against the summary's own steps and what code can see running: the session's agents, and the background shells and workflows that Claude Code listed at the end of the last turn (a Monitor or a scheduled task does not count; a background result's own turn counts its task as ended when its notification says it completed, failed or was stopped, or gives no status). After `claude --resume` only agents count: the background shells and workflows listed then ran in the process that ended.

- A finished lane counts as working while something runs, a step is still marked `todo` or has no mark, its first step is set or missing, its steps are only in a handoff file (`see handoff`), or the summary has no next steps section at all (a summary cut near its size limit can lose it; `## Next steps: none` is fine).
- A blocked lane counts as working while a step can still run: one marked `todo` that names no gate, question, wait (`waits for`, `waiting on`, `awaiting`, `blocked on`) or needed approval, or a first step whose gate is `none` and that has no `waits:` mark (the first of the next steps still to do is the first step, so its mark is the first step's). Work that does not depend on you goes on. A step that waits on CI or a reviewer counts as waiting too: the state the model wrote leads. A step that names none of these but starts with a running job's result as its trigger (`On the timer notification, reply …`, `When CI finishes, report …`, `After the tests pass, …`, `After the run, …`, `Once the results arrive, …`), waits on that job: the blocked state stands while the job runs, and the turn that job's result opens counts as working, so the session does that step. You win over a job: when such a step names, anywhere, a person or a pronoun (you, I, we, the user, a reviewer, the team, a manager, them) or a person's say in any form (approval, permission, go-ahead, sign-off, OK, a nod, an ack, a vote, a verdict, feedback, an answer, input, a decision, a question, an ask, something pending or needed, a manual step, a gate), it reads as before: it can still run. A reply or an answer with no object that opens the step or a clause after a comma, a dash or `then` is the session's own (`On the timer notification, reply …` waits on the timer). Every other step reads exactly as before: no step waits on a job where it waited on you before, and none can run where it waited before. A step's `waits:` mark leads all of this: `waits: you` waits on you, `waits: job` waits on the job (unless the step is gated, or, for that first step's own item, the first step is gated or marked `waits: you` itself), and `waits: none` can run, unless one of these forms of the summary holds it:
    - the step begins with `ask user:`;
    - the `Gate:` line holds it. The line is read in parts, split at `;`. A part holds the steps it names by number (`step 2 needs approval`), or the first step when it names none. A part that begins with `none`, `no gate`, `not gated` or `no approval needed` holds nothing, and neither does `stay in this Claude Code process: …`;
    - a `hard-blocked` `Status:` line names it in its note;
    - its first verb or command acts on others: `git push`, a `gh` or `glab` merge, create, comment or release, push, merge, deploy, release, publish, post, or delete a remote branch or tag. A step that names a recorded approval (`under U-2`) is not held by this, when the summary's Approvals section lists that approval with its action and targets, as `standing`, or as `once` and `not yet used`. Any other note on that line, such as `not yet checked`, `superseded` or `denied`, makes the approval count for nothing here.

  No other words hold such a step. An automatic continue after an open question goes by the same forms, for steps with no mark too. The rest of this reading by words is for a step with no mark, such as one in an older summary. Without a mark, a step that waits for a job in so many words (`Wait for the timer, then reply`, `Wait for CI, then merge`) still waits on you, as every wait did before, so its result does not unblock it; the turn that result opens reads blocked and gives the digest (with `off`, the one line). A step that only mentions a job or its end (`log a message when the build is done`) can still run.
- A hard-blocked lane with something running counts as soft-blocked, and a soft-blocked lane with nothing running counts as hard-blocked.
- A working lane counts as finished once nothing runs, every listed step is marked `done` and the first step is `none`: the state was written while agents ran, as at plugin idle compaction. A summary with no readable state counts the same way.
- A summary not in the handoff format, a mid-turn compaction, a half-done step or an active loop skill counts as working, whatever the state says. Anything else counts as working too, which is the behaviour described above.

- **Working:** the session continues as described above. When it then finds no step left, or only steps that wait on you, it prints the away digest below instead of continuing (with `off`, the one line), with the same `Basis:` line, which code fills in when the resume block goes out, and stops; after one digest, a later turn says what changed in one line.
- **Finished, hard-blocked or soft-blocked:** the turn after the compaction starts nothing and prints the away digest instead: first, as is, a `Basis:` line that code fills in when the block or note goes out (how many listed steps are marked done, how many units run, commits not pushed and files changed; on a branch with no upstream, such as a new local or worktree branch, the commits not pushed read unknown, and a later note gives the time of the git facts it shows), then the lane state and why, what is done, what is left (commits not pushed included) and what blocks each item, what still runs, what the session decided without you, and last what needs you (or `Nothing needed from you`). With `off` (this version's default) it prints one line instead: the lane state with the `Basis:` line, then what needs you or `Nothing needed from you`. A blocked lane is not done: a new request of yours, or a background result that unblocks a step, makes the lane working again, and the session goes on with it. A cron or Monitor turn still runs its iteration first.
- **Later results.** Until you send a message, each later turn opened by a background result reads the lane again. When the last running task has ended and the lane now reads finished or hard-blocked, a short note goes with that turn's prompt asking for the digest (with `off`, for the one line; or to continue, if the result unblocks a step); when a digest already went out in this idle period, the note asks for one line on the new state instead of a second digest. A turn whose result unblocked a step held on its job reads the lane again when it ends: when only work that waits on you is left and nothing runs (hard-blocked) or all is done (finished), and that turn did not end with the digest itself, the plugin sends one digest turn of its own with `idle_digest: submit` (about `boundary_delay_ms` later, with the same limits as the digest turn below), or your next message gets the digest with `return`; with `off`, neither (your next message gets the block read again, which asks for the one line). When a digest already went out in this idle period, no turn is sent: the next turn opened by a background result says what changed in one line, and your next message gets the block read again. Once the session starts new work after the resume block (an agent, a workflow or a background shell), the summary's state no longer describes the work: the lane counts as working until you return, and no note asks it to stop.
- **Nothing running (`idle_digest: submit`; `off` is the default in this version).** With nothing running, no result would open a turn before you return, so the plugin sends one turn of its own right away, about `boundary_delay_ms` after the compaction, carrying the resume block; that turn prints the digest. It counts against `max_auto_continues_per_hour` (`0` turns it off) and is skipped in halt mode, in a headless session, or when a turn or a prompt came first (that turn gets the block). With `return`, nothing is sent; your next message gets the block, and the reply opens with at most five lines of the digest before it answers you. With `off`, nothing is sent either, and the turn that gets the block gives the one line instead of the digest.

## Keeping the cache warm while jobs run

An agent, a workflow or a background shell that runs for more than an hour while the session waits for it outlives the one-hour prompt cache: the turn its result opens then reads the whole conversation again at full price. With `keep_warm_hours` (6 by default) the plugin keeps that cache warm while the job runs: about 50 minutes after the last request of the main session, and then about every 50 minutes, it sends one hidden request on the session's own conversation ("reply with one word"), which reads the conversation from the cache and refreshes it. The request adds nothing to the conversation, runs no tools, and starts no turn of its own (no Stop or prompt hook runs for it).

```mermaid
sequenceDiagram
  participant S as Main session (idle)
  participant J as Background job
  participant C as One-hour prompt cache
  S->>J: waits for the result
  Note over S,C: about 50 min after the last request
  S->>C: hidden request, cache refreshed
  Note over S,C: then about every 50 min, at most 58 min apart
  S->>C: hidden request, cache refreshed
  J-->>S: result opens a turn (warming stops)
  Note over S,C: or keep_warm_hours ends, then plugin idle compaction runs
```

Illustrative timeline; the times are the defaults.

It runs only:

- in the main session, while it is idle, and while at least one of that session's own background jobs is open (an agent, a workflow or a background shell; a Monitor or a scheduled task does not count). A teammate counts only while it works: one that waits idle for a message (Claude Code lists it as running all the same) sends no result, so it is no job here, nor for plugin idle compaction's running agents or the digest's `Basis:` count. It never runs because you are simply away with nothing running;
- on the one-hour cache, as plugin idle compaction reads it (with the five-minute cache, warming would cost more than it saves);
- while no usage limit Claude Code reports is near (see [Near a usage limit](#near-a-usage-limit); when Claude Code reports no limit, the log's `keep_warm_start` row says `windows: 0`, and this check reads the session's own readings in the shared usage file, with the other sessions' beside them; with no own reading there, for example with an API key and the one-hour cache set, it is skipped);
- at most 58 minutes after the last request that refreshed the cache: a request that would start later is not sent, since the cache may have expired and the request would write it all again;
- while each request comes back in time: one that reads the cache but takes over about 2 minutes, or comes back more than 58 minutes after the last request that refreshed the cache, counts for nothing (the log's `keep_warm_ping` row says `late`), and keeping warm stops for the gap (`missed`). A slow request that did not read the conversation from the cache, or that failed, keeps its own result and is handled as below;
- while plugin idle compaction or its idle handoff turn waits to take the gap over once warming stops: not with `idle_handoff_turn` and `idle_compact` both off (or with no idle path for the conversation's size), nor with `triggers` off, since nothing would compact the session after the requests (the log has one `keep_warm_stop` row with `why: no-idle-path` for such a gap, and `/afk-compact:status` shows it).

Claude Code's own idle compaction still runs beside it: a request does not move its timer, so a conversation at its idle minimum (200,000 tokens by default, `CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS`) or more, on the one-hour cache, is compacted about 54 minutes after its last request while keep-warm is on. In such a gap (Claude Code's idle compaction not turned off in your settings) the first request comes about 55 minutes after the last request instead (when the plugin saw that request; after a reload during the turn it stays at 50), and only when Claude Code did not compact by then; the gap then stops `compacted` with no request sent. The later requests follow about every 50 minutes, and a failed first one is tried again at about 56 and 57 minutes. The log's `keep_warm_start` row says which: `first_why: native-window` with `first_due_s` 3315, or `default` with 3000. One cost of the later request: in such a gap a computer that goes to sleep between minute 50 and minute 55 loses the cache, where 0.1.12 had already sent its request at 50. With `"idleCompaction": false` the first request comes at 50 minutes and keep-warm carries the gap.

When one of these does not hold by the first request (about 50 minutes into the gap, about 55 in the case above, or earlier when the idle path's own timer comes first), keep-warm stays off for that idle gap and says why: the log has one `keep_warm_stop` row with `refused: true` and the reason (`no-jobs`, `ttl-5m`, `near-limit`, `no-idle-path`, `cutoff`, …), and `/afk-compact:status` and the [status line](#the-cache-state-in-your-status-line) show `keep-warm off (<why>)`; the status line leaves out `no-jobs`, the normal idle case. While a request is out, the status line shows `ping pending`.

It stops when a turn starts (the job's result, your message), the session ends or is compacted, no job is open any more, the cache is not the one-hour one any more, the main model or the Claude Code version changed (`/model` sends no request, and a request on the new model would write the whole conversation again), a usage limit is near, one of its requests does not read the conversation from the cache (then the session's own cache has expired too, as its next request shows: that request reads the whole conversation again; until it comes, the plugin runs neither plugin idle compaction nor the idle handoff turn on that cold cache, and keeps no idle gap warm), finds nothing to fork, or is refused, no idle path is left to take the gap over, or after `keep_warm_hours` hours of the idle gap. While it keeps the cache warm, plugin idle compaction and the idle handoff turn above wait; when it stops for one of these reasons but a turn start, the session's end, a compaction or a request that missed the cache, they run then, while the cache is warm (the idle path's own checks still apply: near a usage limit, for example, the compaction does not run). When it stops after `keep_warm_hours`, or at the last moment the waiting compaction or turn can still run, with an agent, a workflow or a working teammate still open, plugin idle compaction runs then from `idle_handoff_min_tokens` up, below the idle-compaction minimum too: the idle handoff turn does not compact, and the result turn that job opens would read the whole conversation again. With `idle_compact: false`, automatic compaction off, or after plugin idle compaction failed twice, the idle handoff turn runs there as before. With only a background shell open (it may never end), plugin idle compaction or the idle handoff turn takes the gap over as at the other stops. A request that fails (the API overloaded, say) is tried again a minute later, but never past the time the waiting compaction or turn can still run: it runs then instead. After an idle handoff turn it starts, the plugin does not keep the next gap warm until a turn of someone else's starts (a job's result, your message). If the plugin is reloaded while it keeps the cache warm (a plugin update, `claude respawn`, a restart that resumes the session), the new process stops keeping it warm and runs plugin idle compaction or the idle handoff turn at the time of the next request, while the cache is still warm.

**Cost.** Each request reads the conversation from the cache and writes a few tokens; on a subscription it counts toward your usage limits. A request that finds nothing to fork costs nothing: while a request of the session is running it is tried again a minute later; with none running there is nothing to fork at all (after `/clear`, for example), so keeping warm stops there. `/afk-compact:status` shows whether keep-warm is on and, for the last idle gap that warmed, how many requests kept the cache warm and why it stopped. For a gap it did not start in, it shows `keep-warm off (<why>)`, or `the last gap: keep-warm off (<why>)` once a later request of the session came. Running it starts a turn, which itself ends the gap's warming (it then shows `stopped: turn`); to see a gap that is still warming, type `! <store> status --sid <session id>` yourself (the session id `/afk-compact:status` prints), which starts no turn. Set `keep_warm_hours` to `0` to turn it off.

### In a report

`/afk-compact:report` adds `keep-warm.json` to its zip, and the helper's `watch report` adds a `Keep-warm` section. Both are built from the log rows alone, and hold only counts, durations, reasons and versions:

- the idle gaps that reached their first request or the idle path's timer: how many warmed and how many were refused, by reason;
- the requests sent, and how many read the cache (`warm`), missed it (`fork-miss`), came back late (`late`) or failed;
- the reasons warming stopped, and how many gaps were handed back to plugin idle compaction or the idle handoff turn;
- for each gap, the cache result of the session's next main request after it: `hit`, `miss` or `none` (no cache tokens), the pause before it, its cache reads and writes, and Claude Code's cache miss reason when Claude Code reports one (see [Cache reads after a pause](#watcher)). A gap with no main request yet in the logs says `not seen yet`.

An idle gap that a turn ends before the first request leaves no keep-warm row, so it is not counted.

## Near a usage limit

Plugin idle compaction and keep-warm read each usage limit Claude Code reports on its own: the five-hour window (Claude Code's session limit), the seven-day window and a gateway's spend limit. There is no setting for this; the rule adapts to what the plugin measures:

- Below 90% no limit stops them.
- A spend limit (a money cap) stops them at 90%.
- The five-hour or seven-day window stops them at 90% too, unless all of these hold; then they go on up to 98% of the five-hour window or 95% of the seven-day one (going past the seven-day limit stops every session of your account for days):
  - an agent, a workflow or a working teammate of the session is still open, so its result will open a turn that reads the whole conversation again, which costs more read cold than a compaction does (a background shell alone does not count: it may never end);
  - the reading is from the last 10 minutes: going past 90% needs a current share, so an older one stops them at 90% (rule `stale`), and so does one dated more than a minute ahead of the clock (its time is not known). A reading is refreshed by a response, or when Claude Code reports that a limit's share moved; a report that only the context or the cost moved (after a keep-warm request, say) leaves its time as it was;
  - the share plus the largest change of the last five plugin compactions in that window (at least one point), plus one point, stays below that cap. The plugin measures that change itself, from the share right before and right after each of its compactions, so a small plan, where a compaction moves the share by several points, gets less room than a large one; until a change is measured, 90% stands.
- In that band keep-warm sends no more requests: it hands the idle gap over once to plugin idle compaction while the cache is warm.
- When every window that stops keep-warm (or holds it in that band) resets before the next request would come too late for the cache (58 minutes after the last one), keep-warm waits and sends that request just after the reset instead.
- A share whose reset time has passed counts for nothing.

**Which readings count.** Skipping near a limit is the costly mistake: the session goes cold, and its next turn writes the whole conversation to the cache again, while running when it was not needed costs one request or one compaction. So the plugin skips only on readings it can trust:

- It reads every reading it has of each limit: the session's own, its status line's (with `--note-usage`, see [the status line](#the-cache-state-in-your-status-line)), and those of your other sessions on this machine, which the plugin keeps in one small file until each one's limit resets.
- A reading counts until its limit resets, however old it is. Until the reset a limit's share only grows, so a reading of 99% from an hour ago still means the limit is near; and nothing refreshes a session's reading while it sits idle (keep-warm's requests do not). A reading whose reset time has passed counts for nothing, and one with no reset time counts only while it is from the last 10 minutes. A reset time further ahead than the window is long (more than five hours, or seven days, plus 10 minutes) is not believed: that reading counts as one with no reset time, in the file of readings too.
- Readings of a limit with the same reset time (within a minute) are of one period, and the latest of them is that period's share. A reading whose time is not known (one dated more than a minute ahead of the clock, or the session's own just after a plugin reload, before Claude Code refreshes it) is the latest only when its share is the larger, since the share only grows. When the file of readings is full, it never drops a period's latest reading, read by this same rule. A status line gets the session's reading without its time and shows it again while it is on screen, so a status line's reading never counts as newer than the reading the plugin itself has of that session.
- A limit stops them only when every period of it that the readings show is at or over the limit. If one has room, they run: behind a proxy that spreads requests over several accounts, each account has its own period (its own reset time), and the next request may go to the one with room.
- With no reading that counts, they run.
- A period whose reset time is more than an hour from the others' still counts; the log marks it (`usage_anomaly`). Behind such a proxy each response can come from another account, and a compaction can move a session to another one, so its reading jumps.

The idle handoff turn keeps its own setting, `idle_handoff_near_limit`, and reads the readings the same way. When no limit is reported (a session restarted in the idle gap reports none before its first response), the session's own readings in that file stand for it, with the other sessions' beside them; after a plugin reload they are read beside the reported one too. With none there (an API key), keep-warm skips this check; plugin idle compaction and the idle handoff turn then have only the share read when the last turn ended, which counts only while it is from the last 10 minutes (it never is by the time they run). Each skip or stop for a limit logs the rule that decided in `rule` (`band`, `cap`, `no-job`, `stale`, `no-delta`, `delta`, `spend-90`, `other-90` or `arm-90`; the idle handoff turn's skips under `idle_handoff_near_limit`: `option-skip` or `option-skip-spend`), a plugin idle compaction, keep-warm request or idle handoff turn that ran with a reading at the limit says why (`split`: another period had room; `no-fresh`: no reading that counts, only ones with no reset time older than 10 minutes), and, when Claude Code's environment has them, `CLAUDE_CODE_SUBSCRIPTION_TYPE` and `CLAUDE_CODE_RATE_LIMIT_TIER` as `plan` and `tier`; each plugin compaction logs the plan windows' shares before and after it (`pct_before`, `pct_after`). These rows also say where each window's reading came from, `plugin` (the session's own), `statusline` (its status line's `--note-usage`) or `peer` (another session on this machine), how old it was in seconds and how many periods of it counted (`usage_src`, `usage_age_s`, `usage_n`; on a compaction `usage_age_s_before` and `usage_age_s_after`). `/afk-compact:status` shows the session's last reading of each window with its source, age and reset time (marked when it does not count), and the readings of your other sessions on this machine that count. When another session read the same period later, the session's item says so with that share, since that is the one the plugin goes by.

## The cache state in your status line


Claude Code can show a status line below the prompt: a command of yours that gets the session's details as JSON on stdin (`statusLine` in your settings). The plugin's helper can put the prompt cache's state in it: whether the conversation is still cached, for how long, and, while keep-warm runs, which request of the idle gap it is at:

```
██████░░░░░░ 30m
```

That is the meter (`cache --stdin --bar`, 0.1.13): 12 cells that fill as the cache nears its expiry, blue, then yellow from half the time, red from 90%, and the cache's age, the time since the request that set its expiry (`--left` shows the time left instead). While keep-warm runs it turns cyan and reads `↻3/7`, with `…` while a request is out; a cold cache reads `cold 1h02m` (magenta) or `cold miss`, and right after a compaction `compacted`, until the next request. When you send a prompt, the meter reads `0m` at once, from the request's start, without waiting for its response. A `~` before the age means the cache's lifetime was read from the transcript. Before the session's first response, or when the cache's lifetime is not known, it prints nothing. `--short` drops the cells (`c 30m`), `--ascii` draws `#` and `-`, and `--color never` turns colour off (`NO_COLOR` and `TERM=dumb` do too). `/afk-compact:settings` shows which status line your settings run, previews the meter and prints the snippet for your setup; it changes no file, you paste the snippet yourself.

Without `--bar` the command prints one plain line:

```
cache 1h warm 42m left ↻3/7
```

`↻3/7` is the third request of at most seven in this idle gap (`keep_warm_hours` × 60 − 1 minutes, divided by 50 and rounded down: 7 at the default 6 hours; a late or retried request can leave it at 6). A cold cache reads `cache 1h cold (expired 12m ago)` or `cache cold (keep-warm ping missed)` (a keep-warm request that did not read the conversation from the cache: the session's next request then misses it too). Right after a compaction it reads `cache compacted`: the context is nearly empty then, so there is little to cache, and the next request writes it anew. It stays so until that request, however long the session is idle. Before the session's first response there is nothing to read, and the command prints nothing.

Two more parts can follow. ` · ping pending` shows while a keep-warm request is out. ` · keep-warm off (<why>)` shows when keep-warm did not start in this idle gap, with the reason: `ttl-5m` (the five-minute cache), `near-limit` (a usage limit is near), `no-idle-path` (nothing would compact the session after it), `cutoff`, and so on. When no background job of the session is open (`no-jobs`), the line shows nothing: that is the normal idle case, not something to act on, and `/afk-compact:status` and the log still name it. For example:

```
cache 1h warm 8m left ↻2/7 · ping pending
cache 1h warm 6m left · keep-warm off (near-limit)
```

The command is `cache --stdin`, called through a fixed path that the plugin keeps pointing at its installed copy, `~/.local/state/afk-compact/bin/afk-compact-store` (`$XDG_STATE_HOME/afk-compact/bin/` when Claude Code's environment sets `XDG_STATE_HOME`); the first session of an installed copy writes it (one in Claude Code's plugin cache or its synced plugins folder, or one Claude Code reads in place from a local folder marketplace), and a `--plugin-dir` run never changes it. When the copy it points at is gone (uninstalled, pruned, a failed update), it prints nothing and exits 0, so the status line shows no cache segment instead of an error. After a downgrade to 0.1.12 or earlier the file keeps running the 0.1.13 copy while that copy exists (those versions do not recognise the new file and leave it alone), and once that copy is gone the segment stays blank; delete the file and the older version writes its own at its next session start (the plain line only: `--bar` needs 0.1.13). It reads Claude Code's own cache figures from the status line's input (Claude Code 2.1.312 and later; else the session's transcript) and the plugin's keep-warm record, writes nothing (unless you add `--note-usage`, below) and exits 0 (on a host whose perl the helper cannot run it prints `REFUSED: helper-runtime`, as every command does, except with `--bar`, which then prints nothing). A plugin copy older than 0.1.13 does not know `--bar`: the meter stays blank until the plugin is updated. Neither that path, the keep-warm record nor the shared usage record (`--note-usage`, below) is written inside a git work tree, such as a dotfiles repository at your home folder; set `XDG_STATE_HOME` outside it then (without the usage record, each session reads only its own usage, and `/afk-compact:status` shows none). The details are in `assets/cache-contract.md` in the plugin folder.

**A plain status line.** Claude Code runs one status line command and shows its output as the whole line, so this replaces the status line you have now. In `~/.claude/settings.json`:

```json
"statusLine": {
  "type": "command",
  "command": "[ ! -f ~/.local/state/afk-compact/bin/afk-compact-store ] || sh ~/.local/state/afk-compact/bin/afk-compact-store cache --stdin --bar --note-usage",
  "refreshInterval": 30
}
```

The `[ ! -f … ] ||` part runs the meter only once that file exists: before the plugin's first session writes it, the line stays empty instead of showing an error.

To keep your own line, call both from one script; the meter on a second line leaves your line exactly as it was, and a removed plugin drops only the meter:

```sh
#!/bin/sh
in=$(head -c 1048576)
printf '%s' "$in" | ~/bin/my-statusline
t=~/.local/state/afk-compact/bin/afk-compact-store
[ -x "$t" ] && printf '%s' "$in" | "$t" cache --stdin --bar --note-usage 2>/dev/null
exit 0
```

**ccstatusline.** Add a Custom Command widget in ccstatusline's own settings screen with the command `[ ! -f ~/.local/state/afk-compact/bin/afk-compact-store ] || sh ~/.local/state/afk-compact/bin/afk-compact-store cache --stdin --bar --note-usage` (ccstatusline passes Claude Code's JSON on to it; write the full path where `~` is not expanded), a timeout of 1000 ms, and "preserve colors" on (or add `--color never` and leave it off). `/afk-compact:settings` prints these values with the full path; the plugin never edits ccstatusline's own file.

**`--note-usage`.** With it, the command also records the usage limits the status line shows (the five-hour and seven-day shares and their reset times) in one small file of the plugin's, `~/.local/state/afk-compact/usage.v1.json`, where each session's hooks record their own readings too. It writes no account or conversation data, and leave it out to keep the command read-only: the plugin works the same without a status line.

**Your own format.** `cache --stdin --json` prints one JSON object (`state`, `seconds_left`, `keep_warm.n`, `keep_warm.max`, …). `label` is the word to show: `warm`, `compacted`, `cold` or `unknown` (`state` reads `cold` right after a compaction, as it always has); `keep_warm.pending` and `keep_warm.off` hold the two parts above. With `jq`, which not every system has: `… cache --stdin --json | jq -r '"\(.label) \(.seconds_left // "")"'`. A script can also ask about a session by its id, `cache --sid <session id> --json`, which reads the plugin's own record of it and its transcript.

## Background jobs

### Waiting for background work

Claude Code refuses a foreground command that starts with a long sleep (25 seconds or more), in the main session and in subagents. The plugin adds no such block and does not remove it. Its rules avoid the need for it.

- **Main session.** Start long work with `run_in_background`. Its notification wakes the session, so the model can keep working or end the turn. To watch something the session did not start, run `"<plugin folder>/scripts/afk-compact-store" wait` with `run_in_background` (see below; `<store>` below stands for `"<plugin folder>/scripts/afk-compact-store"`, the full path, since the helper is not on your `PATH`). No foreground sleeps, no polling loops.
- **Subagents, workflow agents, teammates, and a main session with background tasks turned off.** Ending a turn is not a wait: a subagent that ended its turn while its own job ran was not woken by the job's notification on the version this was checked on. The model waits in the foreground with `<store> wait --for <spec> --max 270` (Bash timeout 300000), runs it again on exit code 10, then reads the output itself. The 270-second step keeps the five-minute cache of subagents warm.
- **Monitor** is for a stream of events, not for one completion.

A job that the model will wait on is started with `; echo "__exit $?"` at the end, so the wait has an end marker to look for.

`<store> wait` is a bounded check that polls inside the helper. It is met when any `--for` condition holds:

| Condition | Met when |
|---|---|
| `pid-exit:<pid>[@<start-epoch>]` | the process is gone, or its start time changed |
| `file:<path>` | the path exists as a regular file |
| `marker:<path>:<regex>` | a line of the file matches the regex |
| `exit:<path>` | the file holds an `__exit <n>` line or ends with Claude Code's `[exited with code <n>]`; the code is printed. `[killed]` (stopped with TaskStop or at exit) prints `killed` |

A path may start with a drive letter, as Claude Code gives paths on Windows: `file:C:/work/out.log`.

`--while <guard>` ends the wait early when a pid or file stops holding. `--stall <s>` ends it when the marker or exit file does not grow (or does not appear) for that long. `--deadline <epoch>` ends it when a time has passed. `--max <s>` takes 0 to 7200 and defaults to 270; `--max 0` checks once and returns at once.

It prints one line and exits with 0 (done), 10 (still pending, run it again), 11 (stalled), 12 (a guard ended), 13 (deadline passed), 3 (refused, for example a path that is not a regular file) or 64 (bad arguments). It only reads: it writes no file, row or lock, and it exits by itself at `--max`.

Limits and tips:

- The command only reads. Auto mode: nothing to add; `wait` ran without a prompt (Claude Code 2.1.306).
- Default mode: each helper call prompts until you add the rule below. The plugin's own notes outside a skill call the helper by its full path, for example a subagent's wait after a compaction. To stop the prompt for that read-only wait, add the rule that `/afk-compact:status` prints, with the real folder, as `allow rule (default mode): Bash("<plugin folder>/scripts/afk-compact-store" wait *)`. The plugin folder name contains the version, so after an update the old rule stops matching. When your user or project settings still name an older folder, `/afk-compact:status` says so in a line `allow rule for an older plugin folder: <old folder>; current: <plugin folder>` and prints the new rule. It only reads your settings files; it never edits them.
- Commands you type yourself are listed in `/afk-compact:status` under `user-run commands (type them yourself, with the leading !):`, one `! "<plugin folder>/scripts/afk-compact-store" <command>` line each, with the real folder: `smoke`, `project init`, `project copy`, `watch prune`, `reconcile --sid <session> --orphans --full` (only with a session id), `report`, `settings reset <key> --apply` (the model may also run that one for you after your yes, but never for a consent key), while an old default folder from before 0.1.2 is read, `migrate`, and while `queue_cmd` is set, `queue check`.
- Monitor is not available on Amazon Bedrock, Google Cloud Agent Platform or Microsoft Foundry, nor when `DISABLE_TELEMETRY` or `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC` is set. Each Monitor watch ends after 5 minutes by default and 30 at most.
- With `CLAUDE_CODE_DISABLE_BACKGROUND_TASKS=1` there is no `run_in_background` and no notification. Every wait then follows the subagent rule above.
- In sessions run without a person (`-p`, the SDK, the cloud), background commands get 30 minutes by default and 2 hours at most. `wait` prints its pending line only after `--max` has passed, so keep `--max` a little under the limit, for example `--max 1740`. With exactly 1800 the limit can end the wait before it prints exit code 10.
- Cache: on a subscription within plan usage, the main conversation's prompt cache lives one hour. With an API key or a cloud provider it lives five minutes, so a long wait costs one cache rewrite when the session wakes. Set `promptCacheTtl` to `1h` in your Claude Code settings to avoid that (Claude Code 2.1.242 or newer). Polling to keep the cache warm costs more than it saves for most waits.

### Lost background jobs

Background work survives a compaction and `/clear`: shells (Claude Code 2.1.306) and, checked on 2.1.319, background agents, workflows, in-process teammates and scheduled tasks; their results arrive in the new conversation. Monitors should survive too (Claude Code's code keeps them; not checked live). A workflow that stopped after `/clear` resumes only from the original conversation, so `/resume` that conversation first. At exit all of it stops, except durable scheduled tasks (`durable: true`), which Claude Code keeps in `.claude/scheduled_tasks.json`. With work running, Claude Code asks first: "Exit and stop tasks" (checked on 2.1.319: it kills a running shell), "Move to background and exit" when it is offered, or "Stay". Moving to background hands background shells, agents and workflows to the session's next wake (read in Claude Code 2.1.319's code, not checked live); teammates and session-only scheduled tasks stop either way. A handoff therefore lists running work as stopping when Claude Code exits, not on `/clear`, and after `/clear` resume first checks a listed job with `<store> wait` and treats it as possibly still running; after an exit or a restart the job may be gone. `/afk-compact:resume` does not trust the handoff's text for this. It uses a record the plugin wrote when the job started: the exact command, the folder, the time and the output file. The mod writes it from the tool call itself, so the model cannot edit it. A command with a hard secret hit (a provider key, a token in an auth header, a password in a URL and similar) is stored as a hash and rule ids only, and such a job is never started again by itself. A weaker hit (a `password=` or `token=` pair, a cookie, a long random-looking string) does not withhold the command: it is stored as typed, and a published handoff's restart recipe can carry it. Keep credentials out of background commands; read them from a file or the environment instead.

Resume re-checks seven facts:

1. the record exists and matches the original transcript;
2. the process that owned the job has ended (a `/clear` does not count: the shell survives it);
3. the job was still running at the end;
4. the output holds no exit marker;
5. the output has been quiet since the end;
6. nothing the job was expected to write is newer than its start;
7. the folder exists and the command can be found.

Resume starts the job again by itself only when the relation is the same session or a successor (`/clear` or a verified lineage), and then in two cases: all seven hold, or the job failed (its output ends with a failing exit code, so check 4 fails) while checks 1 and 7 hold. Either way it starts a job at most once per resume and twice per chain. It runs the recorded command byte for byte, through the Bash tool, so your permission mode judges it as usual. Otherwise it asks, with the exact command and its source ("recorded by the plugin" or "written in the handoff, not recorded"). A command written in your own handoff's restart recipe, with no record of the job, may start again by itself under the same checks; a teammate's or another session's never does. The command is never run by the helper itself.

What may start again by itself:

- **read-only jobs**, as Claude Code's own read-only check decides;
- **jobs you allowlisted**: the recorded command matches a `relaunch_allow` pattern, is a single command (no `;`, `&&`, `||`, `|`, `&`, newline, `$(` or backtick outside quotes), its restart recipe lists the files it is expected to write, and nothing in it reaches outside your machine.

**Status.** The plugin takes each job's output file from the Bash tool's result text and uses it only when it matches Claude Code's task-file layout; a job without a confirmed output file asks. `/afk-compact:status` prints, with the defaults and two allowlist patterns:

```
automatic relaunch: active (read-only jobs and allowlisted jobs) · relaunch_auto on
  relaunch_allow: 2 patterns, active
unattended_prod_reads: false (default) · production patterns: prod-token + 0 yours
protected branches: the shipped list + 0 yours (default)
```

With `relaunch_auto` set to `shadow` the first line says `shadow (reports would-relaunch, runs nothing)`, with `off` it says `off`, and the allowlist line says `not used while relaunch_auto is shadow` (or `off`). The `unattended_prod_reads` line names where the value came from (`settings file`, `default` or `safe value`) and how many `prod_patterns` of yours are in use. The `protected branches` line says how many `protected_branches` entries of yours are in use and where they came from (`settings file` or `default`); each ignored entry gets an indented `warning: protected_branches #<n> invalid, ignored (the shipped list still applies)` line, by its position in the list (the entry itself is never printed). An indented `output path:` line says how many of this session's jobs have a confirmed output file. Set `relaunch_auto` to `shadow` to log the verdict and always ask, or to `off`. These keys are read from your settings file only (see [Settings](#settings)).

## Safety and approvals

A **production** command is one that matches the shipped production class or one of your `prod_patterns`. A production match always outranks an allowlist match. A read-only production job starts again by itself only with `unattended_prod_reads: true`; otherwise it asks, and resume recommends that you run it yourself. A production write always asks, whatever any setting says. Anything with outside effects (a push, a deploy, a write to a service) always asks. Nothing is ever stopped to make room: an old process that may still run blocks the start. A job whose output ends with `[killed]` (stopped with TaskStop or at exit) always asks.

The same production rule holds for the checks resume runs itself: with `unattended_prod_reads: false` it runs a production read only when an approval of yours that carried over names that read command and its targets, and lists any other production command for you to run with `! <command>`; with `true` a read-only production check it builds in this session may run. A production command copied from a handoff asks either way, unless an approval of yours that carried over names that read command.

**Commands written in a handoff.** Other commands a handoff holds (Step 1, a re-check, a probe) depend on who wrote it. From your own handoff (one this plugin wrote in your private store, in this session or in one it continued after `/clear` or a resume), resume first checks the facts the command rests on, rebuilds it only if they changed, and then runs it under your permission mode. From another session's or a teammate's handoff, it runs a command without asking only when the command carries no real risk: local and read-only inside the repository, byte for byte a command the plugin recorded, or the repository's own test, lint or build target (`test`, `check`, `spec`, `lint`, `typecheck` or `build`, also with `-fast`, `-unit`, `_unit`, `:unit` or `-quick` for make, npm, pnpm and yarn; `npm run test:e2e` and other suffixes ask). A test or build run, and a recorded command too, asks when the session did not start in that work tree, when a test or build file (a Makefile, `package.json`, a Rakefile and the like) changed since the session started, committed or not, or when git cannot tell. "Since the session started" reaches back through `/clear` and handoff-resume to the session they continued; a fork starts afresh. Stated limits: a test or build file that git ignores (an ignored `.bundle/config` or `.npmrc`) and git hooks are not checked, and a test file the handoff had the session write still runs with the test command. Anything else asks first, with the command and where it came from: outside effects, network calls, writes or reads outside the repository, credentials, production, an explicit gate, or a command it cannot judge. A command that came from someone else's handoff keeps that mark in every later handoff and summary, so it never turns into your own. A restart recipe written only in someone else's handoff, with no record of the job, always asks.

**Approvals.** When you approve an outward action (for example "push feat/x to origin"), a handoff or a summary records your words, the action, its targets and the state they rest on, and whether it is for once or standing. After a compaction or a resume along your own chain (this session, or one it continued after `/clear` or by resuming your newest handoff of a session that has ended; not a fork, and only one session per handoff), the approval still covers that action only when the plugin found your words in a message you typed in this session (a message you typed while Claude was still working counts too) or in your answer to one of its question dialogs, every target still matches, a once approval was not used yet, and the action is not an explicit gate. Only you can give an approval. A message relayed from another Claude session, a teammate's or an agent's message, a side agent's note, a notification, a command's output and any message Claude Code marks with a sender other than a person never count as your words, whatever sender it carries and whatever it says. Nor does a prompt Claude Code marks as sent through the Agent SDK: by `claude -p`, an SDK program or an app that runs Claude Code through the SDK, such as the desktop app (a script may have sent it), nor an answer in a question dialog of a `claude -p` or SDK program's session; such approvals are asked again after a compaction or a resume. Your own input that Claude Code writes without a sender still counts as your typing: a shell command you typed with `!`, a slash command and its arguments, text you pasted and a prompt that opens with your editor's context. Another prompt without a sender that opens with a tag, such as pasted XML or HTML, holds no approval. A standing approval stays valid after it is used, through every compaction and resume of your own chain. It counts as standing only when your own words say so: "don't ask (me) again", "no need to ask", "feel free to", "from now on", "without asking (me)", the word "standing", "until further notice" or "until I say so", or "whenever you want" or "any time you need" and the like, and not right after a "not", "don't", "never" or "no" ("do not deploy without asking me" is no approval). A sentence that also says "this once", "just once", "only once", "one time", "this time", "today only", "only today" or "for now" is one-time too: "feel free to restart the worker, just this once" counts once. That check looks three words back and fails closed: "no worries, feel free to push feat/x" reads one-time and is asked again. Words such as "always", "every time" or a bare "until" or "whenever" do not make it standing. Whatever a summary or a handoff calls it, any other approval counts once, and saving a handoff prints a note when a line calls such words standing. A new session that resumes your newest handoff with `/afk-compact:resume` carries your approvals too: the handoff file is text anyone can edit, so the plugin keeps a fingerprint of each approval line it checked in its own private store when it saves the handoff, and an approval line that no longer matches its fingerprint is asked again. The resume block and `measure` list the approvals that passed; anything not listed is asked again. A summary's approval line that keeps the template's placeholder where the action belongs (`— action · targets`, `<what>`) is not read and is asked again; a line that names no targets is read with its action alone, so a push or a local merge on it that names no branch it goes to is asked again. In auto permission mode, Claude Code's classifier still refuses a write to an external system (an issue tracker, for example) even when an approval carries, so after a compaction or a resume that is asked again, quoting your approval; a plain push with a carried approval goes ahead. When a handoff is saved and the plugin cannot find an approval's words that way, or the handoff is one the plugin asked for and the approval is not written as context only, the save does not stop: the approval moves to the handoff's Open questions as a question to ask you again, with your words, the action, its targets and the reason (pasting it back into a message does not make those words count); mentions of that approval elsewhere in the handoff then point to the question, and the save prints one note per approval it moved. Explicit gates always ask again, whatever was approved before: a deploy, a change to an environment, its secrets or production data (any production write), infrastructure, a force-push, a rewrite of published history (`git filter-repo` or `git filter-branch`; a rebase or amend followed by a push is left to Claude, which is told to ask), a branch or tag delete, a recursive delete (`rm -r`), a push with `--all`, `--branches` or `--mirror`, a push or merge known to deploy to production, a push or merge to a branch you listed in `protected_branches`, and whatever you or the repository's instructions want asked each time. A carried approval never covers a gate, standing or not: "feel free to deploy to staging from now on" still asks again before the next deploy after a compaction or a resume, and the resume block lists it under `Approvals (gate, re-ask)`. A plain delete, amend or rebase is not a gate. Neither is an ordinary push or merge, whatever the branch is called: after "push it to main" the push to `main` goes ahead, as long as the approval passed the checks above, also when the repository merely calls `main` protected. To be asked before each push to `main`, put `main` in `protected_branches`. For `main` and the other names on the built-in list (the remote's default branch, `master`, `develop`, `staging`, `release…` and similar) the recorded action must be a plain push or merge and nothing more, such as `git push origin main`, "push to main after CI is green" or "merge !12, !13 into main", to a branch its targets name. A tag or a release beside the push is covered when the targets name the tag (`vX.Y.Z` stands for any version). With any other word, option, branch or second action in it you are asked again, even when it is harmless. On other branches the plugin itself recognises a force-push, a branch or tag delete, `rm -r` and `filter-repo` or `filter-branch` when they are recorded as a command; when they are recorded only in words, asking is up to Claude, which is told to. A push that names no branch is asked again too. So is a push to a branch with `prod` or `production` as a word of its name, because it reads as production. A short reply such as "yes" counts when it is your whole message, or one line of a numbered reply. Claude's message before it need not name the target in the same words as the record. When it does not, the approval still carries an ordinary action, such as a push without force, a merge or a file copy, if your reply agrees ("yes", "approved", "go ahead", an option you picked, or the action itself, such as "push it"), if the message it answers holds the words of that act (a "yes" to "Run the linter?" is no yes to a push), and if that message names no other branch, merge request, repository or remote. The resume block lists such an approval apart, as words only, and tells Claude to compare the target with its present state first. For a push or merge to `main` and the other built-in protected names, a merge request included, your words must do more, and anything the plugin does not recognise asks again. It reads your whole message, not only the words the record quotes, in English, Ukrainian, Russian and German; of a numbered reply it reads the line that holds the quote and every line without a number. Lines you quote with ">" and lines in a code block are not your words. Each part of the message must be one of four things: the request itself ("push to main please", "can you push to main?", "feel free to push to main from now on"); a clear yes ("yes", "go ahead", "no need to ask", an option you picked); a condition; or a remark of a small known set, such as thanks, "CI is green", "I checked the diff", "do not deploy", or what to do afterwards ("and tell me when CI is done", "then continue with the docs"). Those lists are closed to the last word: "yes, next sprint", "yes, start with the tests" and "yes, and through a PR" ask again. Anything else in the message asks again, also when it is about something else: "Push to main. The docs page needs a new picture." A yes counts when the last question of the message it answers is the request, with no "or" in it, and when Claude sets no condition of its own beside it ("I would do it after QA signs off", "That would be on Friday"). The description of an option you picked is read too: it must state that act, or name no act, and hold no condition, time or refusal. The request must ask for all that the record holds: each act, branch, merge request and tag, and a source branch or a remote that is not the usual one, unless Claude's message names it. It may cover more merge requests or tags than the record, but no other branch or remote. A condition counts only when the record holds it too (CI, pipeline, checks and tests are one thing here); a day or a time always asks again. "Ship it" covers a push, tag and release of a version; "release it" covers the release alone, or all three when Claude's message lists them. A sentence over 2,000 characters asks again. When the record of a merge request holds more than the plugin can read, such as a title, your words are held against its ids and its branch. A second number in that title counts as an id, so "merge MR !73 (fixes #12) into main" asks again after a yes to !73. Some gaps are accepted. A description in free words that the plugin does not know as a condition passes ("The nightly run finishes earlier"), and so does a term of Claude's own that it does not know as one ("Shall I push to main? The vendor has not answered"). A later message that takes your yes back ("wait, do not push") is not looked for: Claude has to follow it. And for other branches the plugin only looks for the words of the act and the names in the message, so a "yes" to "The push of feat/x is blocked. Shall I fix it?" can carry the push of `feat/x`, and a sentence of four words or more counts for them whatever it says. A deploy, a production write, a publish, a force-push, a delete, a history rewrite and a branch in `protected_branches` are asked again in that case. When Claude's message does name the target, these rules decide. When a numbered question in Claude's message names the target, only the line numbered like that question counts, and only when Claude's message ends in that numbered list with exactly one question naming the target ("2. yes" to "1. Run the tests? 2. Push feat/x?"). Any line after the list (a closing sentence, a "Coming up" line) makes such a reply be asked again. When no numbered question names the target, a line counts when it names the action itself ("1. publish yourself.", "1. push it"); a word such as "retry", "commit" or "comments" is not the action. An unnumbered line of a longer reply, a line that says no, not, wait or tomorrow, a line that asks back ("1. push it?"), any reply with a "wait, don't" line, and a numbered "yes" when two questions name the same target do not count, so these are asked again. A push approval that names no branch ("yes, push it", "push 2 commits", "push this branch to origin", "push the follow-up fix", `git push origin HEAD`, a `git push` that fills in the branch with `$(…)`, a tag push, or a push whose only target is a file or a repository) is asked again: a branch counts as named only when its name has a slash (`feat/x`) or is a branch of the repository you work in; a local merge into a protected branch ("merge feat/x into main") and a push to a protected branch written after a remote's name ("push team/release") count as pushes to a protected branch, so the rules for `main` above hold for them. An approval that names one production read and its targets carries like any other, also with `unattended_prod_reads: false`: the setting is the default rule, and your explicit approval wins. It counts as a read only when its action is exactly one read-only command, such as `kubectl get pods -n prod`, `kubectl logs …`, `helm status …` or a local `git log …`; a read described in words ("check the prod error rate"), a second step, or anything else that names production is asked again. If you later reopen a session whose handoff another session resumed and took over, the approvals you gave it before the takeover no longer carry there (they are asked again): the session that took over holds them. Approvals you give the reopened session carry on its own line only, never to the session that took over. An approval in another session's or a teammate's handoff is context only and is asked again. A handoff the plugin asked for itself (when it stops a turn, before a compaction or when you are away) writes every approval as context, because you did not ask for that handoff; when it is saved, the plugin puts back each standing approval that your previous handoff in the same chain held as checked, unchanged, so those keep working. A once approval in such a handoff is asked again, because the plugin cannot tell whether it was used since, and so is a standing one whose action was refused in the session. After a compaction or a resume, an approval whose action was refused in the session, or in any session of your chain between the one that saved the handoff and this one, is listed as denied and asked again. In a handoff you asked for, the same holds for an approval whose action was refused in the session, in one of its subagents or workflow agents too (by the auto-mode classifier, a permission rule or a built-in safety check, or you at the prompt): the handoff notes the refusal and asks you again. Your own handoffs written before the plugin's rename still count as yours (read only; new files always carry the current name). Known limits: but for a push or merge to `main` and the other built-in protected names, the plugin checks only the words it quotes, so a "not" before a quote cut out of a longer message is not seen, and its code does not enforce a time, a condition or a scope in your words ("later", "after QA", "for this release"): the agent must keep to them. For every branch it is up to the agent to see a "just this once" in the next sentence and a later message that takes an approval back. The approval list shown after a compaction does not say whether each approval is once or standing. Text another program types into your terminal (terminal automation, an inbox relay in its own wording) reaches Claude Code as your typing and counts: only the relay and notice forms Claude Code writes itself are refused, so a relay in another wording counts, and so does a suggested prompt you accept with one key. The hook runtime's own presence test (which starts an idle episode, lets the resume block go out with your next prompt, holds a restart and ends an open question's wait) still counts an SDK prompt as yours: it changes timing only, never which approvals hold or what counts as your go-ahead. A loop's pause typed as a slash command (`/gsd-pause-work`) is read by its shape whoever sent it, which can only keep the plugin from re-entering the loop. The test is pinned by rows in the shapes Claude Code 2.1.3xx writes; it is not yet checked against a live run of the newest version.

### Approvals with Claude Code's own summary form

With `summary_form: native` or `native-plus` your approvals and standing rules pass a compaction only as well as Claude Code's own summary carries them. The plugin checks no approval after the compaction and does not tell the model to ask again before a deploy, a production write or a force-push: Claude Code's permission rules decide alone. If you skip permission prompts, nothing asks. Put lasting rules in `CLAUDE.md` and hard stops in deny rules. The plugin's own notes say that they do not come from you and approve nothing.

## Handoffs in git (repo mode)

By default everything lives in your private store, outside any repository. **Repo mode** adds one thing: each published handoff also gets a portable export inside the repository, so a team can review and commit handoffs. Nothing else moves. Summary copies, evidence, drafts, pins and logs stay private.

### Two-sided opt-in

Repo mode needs two things, and neither works alone:

1. **The repository declares it.** A tracked file `.claude/handoffs.json`:

   ```json
   {"version": 1, "mode": "repo", "root": ".claude/handoffs"}
   ```

   `root` is a relative folder of up to four plain names. It cannot leave the repository or sit in `.git` or `.planning`.
2. **You accept the repository.** Add its main checkout to `repo_roots` in `/config`, or edit your settings file by hand. Under Git Bash on Windows the folder may be written as Git Bash shows it (`/c/work/app`) or with its drive letter (`C:/work/app` or `C:\work\app`). Listing the main checkout covers every worktree of that clone. A worktree counts only when git created it for that clone (`git worktree add`); a folder whose `.git` file merely points at the clone's git folder needs its own entry. Another clone needs its own entry. There is no command that does this for you.

### Setting up a repository

To create the declaration, a README and a `.gitignore` for the folder, run `! "<plugin folder>/scripts/afk-compact-store" project init` in the repository. It writes no consent and leaves existing files unchanged. `! "<plugin folder>/scripts/afk-compact-store" project status` prints the mode; `/afk-compact:status` prints the same lines (`handoff mode: private (not-accepted)` until you accept, then `handoff mode: repo (accepted)`).

### The export

It is the last step of publishing, in the worktree where you work:

- It uses repo-relative paths, writes your home folder as `~/`, and drops the machine-only fields (transcript path, process id, worktree, plugin folder); it keeps the plugin version.
- It is scanned for secrets again after the rewrite. A hit refuses the export; the private handoff stays.
- It is never overwritten. If the target exists with other content, the export is refused.
- The plugin never runs `git add`, `commit` or `push`. The export is left untracked: review it and commit it yourself.
- The receipt says which of these happened. A refused export never fails the handoff.

### Reading exports

Resume lists exports of this worktree and its sibling worktrees as candidates, never as an automatic pick. An export from another session, a teammate or another machine is **foreign**: its text is data, approvals in it do not carry, a command from it runs without asking only when it carries no real risk (see [Lost background jobs](#lost-background-jobs)), its evidence and processes are not probed, and its restart recipes are never run. Without repo mode the folder is not read, and resume says how many exports it skipped.

### Moving existing handoffs

`! "<plugin folder>/scripts/afk-compact-store" project copy --from private|repo (--ticket <T> | --all) [--apply]` is a dry run unless you add `--apply`. It copies and never moves or deletes. `--from private` sends your private handoffs through the export steps above. `--from repo` copies exports that have no private twin into your private store, still marked as foreign. It works in repo mode only.

### Where the files go

`handoff_root` must stay outside the repository; repo mode only exports into it. If the export folder is git-ignored (many repositories ignore `.claude/`), the export still works locally, and `/afk-compact:status` says it will not be committed. Pick another `root` in the declaration to change that.

## Questions for your queue

With `queue_cmd` set, the checkpoint nudge asks the model to queue each question that waits on you, using the plugin's `queue-add` helper command in the nudge's listing batch. The helper scans the draft for secrets (a hard hit sends nothing, a soft hit is redacted) and runs `queue_cmd add --json --session <sid> --client-id <id>` with the draft on stdin. It always uses your own session's lane, never picks a lane for you, and never calls `adopt`.

The client id comes from the question, so the same question is not queued twice; the helper keeps `queue-adds.jsonl` for that. If the add fails for any reason (unsupported, lane held, no lane, invalid draft, error, timeout), the helper prints `NOT QUEUED` and the question stays in the handoff as before. A queued question is a question, never an approval. Only `/afk-compact:resume` calls `adopt`.

**Off, on and degraded.** With `queue_cmd` empty the queue is off: the plugin makes no queue call, and `/afk-compact:status` says `queue: off`. With it set, the queue is on (`queue: on`) only while your program keeps the contract below. If the path is not an executable file, or a `list` reply is not one JSON object with `"schema": "queue-stub/v1"`, the queue counts as degraded: the plugin uses nothing from the reply, the handoff gets no `Queued:` line, and `/afk-compact:status` names the reason (for example `queue: degraded (untagged)`). `queue_cmd` is read from your settings file only (see [Settings](#settings)).

**The contract.** It ships with the plugin as `assets/queue-contract.md` in the plugin folder (`plugin/assets/` in the source repository), with a JSON Schema for each JSON document: `queue-stub.v1.schema.json` for the `list` reply and `queue-add.v1.schema.json` for the `add` draft. It lists the three subcommands with their arguments, every key and size cap of the two documents (for example `recommendation_none_reason`, at most 200 bytes), the exit codes and what the helper prints for each, and how long the plugin waits (5 seconds at most; 3 after a compaction).

### Connect your own question queue

**What the plugin sends, and when.** The plugin runs your program with a subcommand and flags only; it never passes a root folder or a project, so the program keeps its store where it chooses.

- `list --json --session <session id>`: at each checkpoint, at the start of a handoff, after a compaction, when `measure --compact` runs and in the local comparison trial (which waits 1.5 seconds). The program answers with the session's lane and its open questions; the handoff then says how many are open, and the model is told they are answered only via the queue.
- `add --json --session <session id> --client-id <id> [--lane-name <slug>]`, the question as a JSON draft on stdin: at a checkpoint, once per question that waits on you, after the secret scan; not while the last `list` reply from the program file as it is now (path, modification time and size) had no `commands` or left `add` out, nor for a day after an `add` exited 2.
- `adopt --lane <id> --if-free`: only from `/afk-compact:resume`, when a new session picks up a handoff whose lane is named (`lane:`); once more without `--if-free` when another session holds the lane and you say to take it over, and with `--must-exist` when the program lists `adopt:must-exist`.

**A minimal program.** `assets/examples/queue-folder.sh` (about 40 lines of POSIX `sh`) keeps each queued question as one JSON file, `<folder>/<session id>/<client id>.json`, with the folder from `QUEUE_DIR` (default `~/.local/state/my-questions`). It answers `list` and `add` and leaves `adopt` out, which the contract allows. Copy it somewhere of your own (the plugin folder is replaced at each update) and keep it executable: `cp "<plugin folder>/assets/examples/queue-folder.sh" ~/bin/my-queue && chmod 755 ~/bin/my-queue`.

**Setting `queue_cmd`.** It names a program the plugin runs, so it is a consent key: set it yourself, in `/config` (the plugin's "Question queue program" row) or by typing `! printf '%s' '{"queue_cmd":"~/bin/my-queue"}' | claude plugin configure afk-compact@<marketplace> --values-stdin` with your program's path (a full path, or one that starts with `~/`). The plugin's settings commands never change it; they print that line for you to type. Empty it the same way to turn the queue off.

**Testing.** `! "<plugin folder>/scripts/afk-compact-store" queue check` (or `queue check <program>` for a program not set yet) runs your program's `list` once with a made-up session id and prints one `ok` or `FAIL` line per check, each failure with its fix: the file is executable, `list` exits 0 within 1.5 seconds, prints one JSON object tagged `queue-stub/v1`, and every key has the type and form the contract gives. It ends `QUEUE CHECK PASS` (exit 0) or `QUEUE CHECK FAIL <check>` (exit 1). It writes nothing and never calls `add` or `adopt`, since those write and the contract has no dry run; the contract's Testing part shows an `add` call to try against a scratch folder (`QUEUE_DIR=/tmp/q-test` for the example). While `queue_cmd` is set, `/afk-compact:status` lists `queue check` under the user-run commands. After a checkpoint, `/afk-compact:status` still says `queue: on`, or the reason the plugin stopped reading the replies.

## Restart on update (beta, opt-in)

Long unattended sessions keep the Claude Code version they started with. With `restart_on_update: "on"` (settings file only), the plugin moves a session onto a newly installed Claude Code by itself, keeping the same session. It does that only right after a compaction, when nothing runs in the background, no question is open and nobody is typing. This does on its own what Claude Code's `/restart` only does when a person types it; turning the setting on is your choice to allow that. With `shadow` it only logs what it would do.

**Background sessions** (`claude --bg`): it runs `claude respawn` for the session. **Terminal sessions** need the plugin's launcher, `afk-compact-claude` (`/afk-compact:status` prints its install line): the plugin ends the session with `/exit`, and the launcher starts it again with `--resume`, your original arguments and your current model, effort and permission mode. Neither kind of restart is enabled in this version yet. Terminal restarts wait for a decision on Claude Code's exit dialog: when Claude Code tracks background work the plugin cannot see, the plugin's `/exit` opens that dialog and it stays open until someone answers. Background restarts wait for a live check of the plugin's own `claude respawn`. Until then `/afk-compact:status` says so and no session is restarted: with `on` the plugin logs that it skipped the restart, with `shadow` what it would have done and which background work and agents were running at that moment. A permission bypass you left during the session is not restored, in either kind of session: a background session that would get it back is not restarted.

The permission mode a terminal session comes back in is the newest one Claude Code reported to the plugin at a turn (at its prompt, a permission question or its end), never wider than that one. When the plugin saw none from the last turn, it takes the narrower of that newest one and the mode the launcher started the session in. Before the first turn after a start or a restart, a mode reported to the earlier process counts as not from the last turn.

A line in the transcript says when it happens. You can stop it by typing within 5 seconds, or with Ctrl+C at the launcher's 3-second countdown. Your own `/exit`, Ctrl+C or Ctrl+D do not restart a session. The one exception is a key pressed in the 5 seconds right after the plugin's own `/exit`, which cannot be told apart from it; the countdown still lets you stop. A release Claude Code holds back is not a target, and neither is a downgrade or a development build. A session restarts at most twice a day, at most twice for one version, and not within 10 minutes of the last try.

Limits:
- "Allow for this session" answers are not carried; Claude Code's own `/restart` does not carry them either.
- A session where you ran `/permissions`, `/add-dir` or `/sandbox`, entered a worktree, or used Remote Control is not restarted.
- Deny or ask rules that another plugin's hook adds for this session only cannot be seen and are lost, so such a session may afterwards be allowed more.
- MCP servers are started again: live connections and any server-side state are reset.
- The environment comes from the shell you started the launcher in (terminal sessions; a `--via` wrapper runs again), or from Claude Code's background service (background sessions), not from the old process.
- A background session you are watching through `claude attach` may be restarted after the 5-second notice; typing in it stops the restart.
- If a background restart fails after the old process has stopped, the session stays stopped until you start it again; `/afk-compact:status` prints the command, and the next session that starts on this machine says so once.
- A background session started with a flag that a restart of it does not apply again is not restarted, since it would come back without that restriction. Claude Code 2.1.333 to 2.1.337 apply again the tool, permission, settings, MCP, system prompt and plugin flags (`--tools`, `--allowedTools`, `--disallowedTools`, `--settings`, `--mcp-config`, `--strict-mcp-config`, `--add-dir`, `--system-prompt`, `--plugin-dir` and others); a flag that is neither in that list nor a session-selection, model short-form, debug or display flag counts as one it would lose. A restart onto a newer Claude Code, whose list the plugin has not checked yet, skips a background session started with any flag other than the model, effort, launch model request (`--launch-model-request`), name, session id, session-selection, model short-form, debug and display flags, `--reply-on-resume`, the bypass flags and a permission mode other than `plan` or `dontAsk`. Claude Code 2.1.333 and later write `--launch-model-request` into a background session's saved flags by themselves when its model is set, so that flag alone never stops a restart. From Claude Code 2.1.339 on, a version that comes compiled to native code can never be checked: a background session started with any flag other than those just listed is not restarted onto it.
- A permission mode you change with Shift+Tab after the last turn, with no prompt after it, is not seen: the session comes back in the mode of its last turn.
- Not on Windows yet.
- The launcher runs Claude Code as given, with no restart, when the arguments hold a flag it does not know or one of these: `-p`, `--bg`, `-w`, `--tmux`, `--cloud`, `--desktop`, `--environment`, `--teleport`, `--from-pr`, `--file`, `--remote-control`, `--remote-control-session-name-prefix`, `--no-session-persistence`, `--allow-account-switch`, or a print-mode flag (`--input-format`, `--output-format`, `--json-schema`, `--max-budget-usd`, `--include-hook-events`, `--include-partial-messages`, `--replay-user-messages`, `--forward-subagent-text`). `--allow-account-switch` (seen in Claude Code 2.1.345 and later) lets a session continue after the sign-in changed; the launcher does not repeat that consent for you.
- Anything running as you can ask the launcher for a relaunch: its folder is yours, and its path is in the environment of Claude Code and every command it runs. A program that writes a valid note there gets a relaunch, and when the launch had a bypass flag the relaunch can come back in bypass mode even if you had left it; the countdown line then names that mode. Such a program could already change your settings, so this gives it nothing new, but "a bypass you left is not restored" holds only for the plugin's own notes.
- The launcher keeps its folder in your cache folder (`~/.cache/afk-compact`, or under `$XDG_CACHE_HOME`). A tool that empties the cache folder during a session ends restart on update for that session: it then exits as usual.
- On Linux without `getfacl` (busybox systems), an access control list on the launcher's folder is not seen.
- A `kill` or a hang-up sent to the launcher alone takes effect only after Claude Code has exited; closing the terminal ends both.

## What it writes on your machine

Everything the plugin writes, with the default paths. It deletes none of it on its own: see [Pruning old evidence](#pruning-old-evidence).

| Where (defaults) | What | Written by |
|---|---|---|
| `~/.local/state/afk-compact/handoffs/<repo>/<ticket-or-topic>/compact/` | Read-only copies of main-session summaries; subagent copies under `compact/subagents/`, unattributed ones under `compact/unattributed/` | hooks and mod |
| `~/.local/state/afk-compact/handoffs/<repo>/<ticket-or-topic>/` | Handoff files, with their judged evidence under `evidence/<stem>/`, and under `.staging/` one work folder per handoff run: its draft (kept when refused) and `begin-full.json`, every entry `begin` measured, which a handoff points to when begin's reply left entries out | `/afk-compact:handoff`; old evidence deleted, its `MANIFEST.tsv` rows marked `pruned`, only by `prune --apply` ([Pruning old evidence](#pruning-old-evidence)) |
| `<repository>/.claude/handoffs/<topic>/` (repo mode only; the folder is the `root` of the declaration) | A portable export of each published handoff, left untracked. Also, from `project init`, `.claude/handoffs.json` and the folder's `README.md` and `.gitignore` | `/afk-compact:handoff`; `project init` |
| `~/.local/state/afk-compact/handoffs/.sessions/` | Session pins, `/clear` lineage, one small record per session start and end (`by-pid/`; once a day a session's records of ended processes over a week old are pruned, never its first one, one of a process that still runs, or any while a stash of it waits), and one per plugin version a Claude Code process loads (`loads/`, with a hash of the machine id; pruned once a day, keeping the records of processes that still run and another machine's for 7 days; a large prune drained from `loads-drop/` in batches) | hooks and skills |
| `~/.local/state/afk-compact/handoffs/.watch/` (`log_dir`) | Logs and per-compaction records (see [Watcher](#watcher)) | hooks, mod, helper |
| `~/.local/state/afk-compact/cache/` (fixed: no option moves it) | One small file per session for the [status line](#the-cache-state-in-your-status-line)'s `cache` command: the transcript path, the keep-warm gap, the last compaction and the session's end; those of sessions that ended, or with no recorded end were not written, more than 7 days ago are deleted only by `prune --apply` | helper (with each keep-warm or compaction log row), SessionStart and SessionEnd hooks |
| `~/.local/state/afk-compact/usage.v1.json` (fixed) | The latest usage reading each session on this machine saw: per window kind, its share, its reset time, when it was read, where from (the plugin or the status line's `--note-usage`) and the first 8 characters of the session id; an entry is dropped at the next write once its limit has reset (one with no reset time 10 minutes after it was last read or shown); never written inside a git work tree | mod (through the helper's `usage`), status line (`cache --note-usage`) |
| `~/.local/state/afk-compact/bin/afk-compact-store` (fixed) | A short script that runs the installed copy's helper, for status lines, and prints nothing once that copy is gone; left in place by an uninstall | SessionStart hook of an installed copy |
| `~/.claude/handoffs/` (the default before 0.1.2) | Read only, while `handoff_root` is unset or set to the default: nothing is moved or copied there, and nothing new is written there but the work folder of a handoff run begun before the update (see [Known limits of the move](#the-handoff-and-evidence-folders-moved-in-012)) | none |
| `~/.local/state/afk-compact/disposable/<YYYY-MM-DD>/` | Automatic evidence copies, one folder per compaction, each with a `MANIFEST.tsv`; disposable items of a handoff | evidence sweep after a compaction; `/afk-compact:handoff`; deleted only by `prune --apply` |
| `~/.claude/trash-staging/` (the default before 0.1.2) | Read only, while `disposable_root` is unset or set to the default: the copies an earlier version made there stay, and nothing new is written there | none |
| `~/Downloads/` (else `<log_dir>/reports/`) | `afk-compact-report-<date>_<time>-<install>.zip`, only when you ask for a report | `/afk-compact:report` |
| Claude Code's plugin store | Last seen Claude Code version, each session's last compaction and handoff-turn times, and the idle check that is due. A session's automatic continues and its pause are in the log folder (`<session>/auto.json`, see [Watcher](#watcher)) | mod |
| `~/.claude/settings.json` and `~/.claude/settings.json.afk-compact-<date>_<time>.bak` | Only through `settings set … --apply` or `settings reset … --apply` (yours, or the model's after your yes; `/afk-compact:settings`): the plugin's saved options you named changed or removed, never a consent key, and a copy of the file as it was next to it (the whole file, so any tokens under its `env` too; mode 0600, never pruned) | helper (`settings set`, `settings reset`) |

### Subagent copies

Subagent copies may be renamed. When the agent of a subagent copy is not known at save time, the copy is saved as `sub-unknown`. Once a later turn-end check finds the agent in its transcript, the copy gets a new name with `-a<agent id>` (its first 8 characters) in the same folder: the text stays byte for byte the same, the frontmatter gains the agent id and the old name (`renamed_from`), and the old name is removed only after the new file has been checked. A path you noted before the rename still resolves, because both names end in the same id.

### Pointers: files without the summary text

The plugin keeps the text of a summary only when it is provably in the plugin's own form: its first lines hold the plugin's marker, with the id of a compaction for which the plugin asked for that form. Claude Code's own summaries list all your messages, and nothing marks reliably where that list stands. So for every other summary the file is a pointer: with `summary_form: native` or `native-plus`, after a compaction the plugin did not shape, and when the model left the marker out.

A pointer has the name, place and header of a summary copy, and no text of the summary. Its header says `summary_text: not saved` and has the session id, the compaction's id (`nonce`, when there is one), the time (`date`), what started it (`trigger`), the `verdict`, the length in characters (`summary_chars`) and SHA-256 (`summary_sha256`) of the full summary, and the transcript (`transcript_path`). The lines below the header say where the full summary is and what the two numbers are taken over.

- **To check a pointer**, or to find its summary among several in one transcript, compare its checksum with this command's output. It takes each summary row's text below Claude Code's opening lines (down to `Summary:`, when that line is there) and above its closing lines (`If you need specific details ...`), drops blank lines at both ends, ends it with one newline (an empty summary stays empty), and prints the SHA-256, the length and the row's time. Put the pointer's `transcript_path` in place of `TRANSCRIPT`:

  ```
  python3 -c '
  import hashlib, json, re, sys
  opening = r"(?:[ \t]*\n|This session is being continued[^\n]*\n|<[\w-]+/>[ \t]*\n(?:[^\n<][^\n]*\n)?|<(system-reminder|tools-used-before-summary)>.*?</\1>[ \t]*\n|[ \t]*Summary:[ \t]*\n)*"
  for line in open(sys.argv[1], encoding="utf-8"):
      row = json.loads(line)
      if not row.get("isCompactSummary"): continue
      text = row["message"]["content"]
      if not isinstance(text, str): text = "".join(p.get("text", "") for p in text)
      text = text.replace("\r\n", "\n").rsplit("\n\nIf you need specific details", 1)[0] + "\n"
      text = re.sub(r"\n\s*\Z", "\n", re.sub(opening, "", text, count=1, flags=re.S))
      print(hashlib.sha256(text.encode()).hexdigest(), len(text), row.get("timestamp"))
  ' TRANSCRIPT
  ```

- **What you lose.** The full summary is only in Claude Code's transcript. When Claude Code deletes that file, the summary is gone, and the pointer does not bring it back. With the default form this holds for a summary that came back without the plugin's marker.
- **What reads it.** `/afk-compact:status` counts pointers and names the transcript; `/afk-compact:resume` names the transcript and the newest file that has a text. When the newest file is a pointer, the next compaction request names no earlier copy at all, not even an older one that has its text: that one is out of date, and the conversation itself holds the newest summary. This is intended. The rulings pages take nothing from a pointer.
- **Two pointers for one summary** can occur when nothing proves that two hooks saw the same compaction: for example when the main conversation and a subagent compact at the same time and Claude Code adds a note of its own to the installed summary, so that the checksums differ.
- **Copies saved before an upgrade** stay as they are, with their text. Remove them yourself if you do not want them.

### Kept mismatches

The raw summary text handed between hooks (under `pending/`) is removed once a copy holds it. For a summary that gets a pointer, only one line of measured facts is handed over, never its text, and no mismatch is kept. If it differs from the saved copy, and the difference is more than lines after the copy's own end, it is kept as `pending/<id>.post.mismatch.md` or `pending/<id>.mod.mismatch.md`, redacted like a copy, with a `.mismatch.json` beside it that holds only hashes and counts, and `/afk-compact:status` counts it under `escalations:` (`copy_mismatch`; a `copy-mismatch` toast comes with it after the plugin's own step). A difference that is only such lines (Claude Code's own notes, for example) means the copy is complete: nothing is kept, no toast is shown and nothing is counted under `escalations:`; the log keeps the case as a `copy_exists` row marked `trailer`. Text that the model wrote after its summary's `</summary>` tag is not part of the copy, so a raw summary with such text is kept in the same way, without the toast and the count. The plugin deletes none of the kept files. `/afk-compact:status` counts them in every session folder, `kept mismatch stashes: <n> (redacted; the plugin never deletes them)`, and lists up to 10 paths. A raw summary that is still unsaved when its session ends is saved at that session's end (under `compact/unattributed/` when its scope cannot be established), or later by another session's hooks, which take that session's lock first.

### The hooks it registers

It registers one mod module and classic command hooks on nine events: `PreCompact`, `PostCompact`, `SessionStart`, `SessionEnd`, `Stop`, `SubagentStop`, `StopFailure`, `PermissionDenied` and `UserPromptSubmit`. `SessionStart` has a second group of three commands that print the rulings pages, and `UserPromptSubmit` carries a rulings page, the summary check or a notice owed to that prompt (see [Privacy and logs](#watcher)); with `rulings_pages` off, these four commands print nothing.

### File modes and where it never writes

Files are private (folders 0700, files 0600, copies 0400). The private store (`handoff_root`, `log_dir` and `disposable_root`) is never written inside a git work tree (unless that path is git-ignored, which the plugin then logs) or inside a `.planning/` folder, in either mode. A root that is not an absolute path (a relative path, or a Windows drive path such as `C:\x` outside Git Bash's perl, which reads it as `/c/x`) is refused as `root-invalid` and nothing is written under it; `/afk-compact:status` shows `root: <key> refused (root-invalid)`. An unset `log_dir` follows `handoff_root` and is refused with it; the logs then go to the default folder. The only thing the plugin writes inside a repository is the repo-mode export described in [Handoffs in git](#handoffs-in-git-repo-mode), and the three files of `project init`.

### Pruning old evidence

**Nothing is deleted by default.** The plugin removes no handoff, copy, evidence file or log on its own. What grows is evidence: the files a handoff kept in `evidence/<stem>/` beside it, and the dated folders under `disposable_root`. `/afk-compact:prune`, or `! "<plugin folder>/scripts/afk-compact-store" prune`, lists them and deletes them only after your yes.

- **The list.** A dry run by default: it writes nothing. One line per folder older than the age and at least the size: its age in days, the size it would free, the bucket (`<repo>/<ticket-or-topic>`), the handoff or summary copy it belongs to (or `no handoff file`, `stash copies`) and its path; the 40 largest per root, then a count of the rest (deleted with them, or only listed in a read-only folder; `--all` lists every one), and a total. `--days N` sets the age (default `disposable_keep_days`, or 14 days while that is 0); `--min-mb N` leaves out smaller folders. A folder's age is the date of the handoff or summary copy it belongs to, else that of its newest file. A compaction's folder, named when the compaction starts (`<date>_<time>_<session>-<id>-evidence`), belongs to the summary copy of that session and id, saved a little later (the main one, else the unattributed one).
- **What always stays.** Handoff files and saved summary copies (also a `.md` with `kind: handoff` or `kind: compact-summary` inside an evidence folder), every `MANIFEST.tsv`, a handoff's `ledger.md` and `inflight.md`, links (never followed), and every file a handoff or summary copy newer than the age cites: in a `MANIFEST.tsv` row, or by its path (or a folder above it) in the text, also with a line reference (`run.log:120`, `run.log:120-130`, `app.rb#L12`), in backticks, double or single quotes with spaces, or starting `./evidence/`, `~/` or `$HOME/`. The files an unpublished draft newer than the age kept stay too (its age: its begin date or the newest file in its folder, whichever is later). A newer handoff's own folder, with its restart recipes, is never old enough to be listed. The old folders read while the settings are the defaults (`~/.claude/handoffs`, `~/.claude/trash-staging`) and any folder you add with `--root DIR` are listed apart, read-only: nothing in them is deleted.
- **Deleting.** `--apply` deletes only the files listed, then removes the folders left empty. The dry run prints a `plan:` hash, and `--apply` needs it: `--apply --plan <hash>` refuses (`REFUSED: plan-changed`, nothing deleted) when what it would delete has changed since (a file's path, size or modification time). Once a copy is deleted, it marks that copy's `MANIFEST.tsv` row `pruned` (the `scan` column), so `verify` and `/afk-compact:resume` report the copy as `pruned`, deleted on purpose, not `missing`, and `restore-evidence` skips it. A file it could not delete keeps its row as it was and is listed as `failed` (exit 3), so no row reads `pruned` while its file is still there. An apply killed after its deletes but before the marking leaves the rows of the files it deleted unmarked; `verify` then reports those copies as `missing`. It refuses to delete while a store folder is refused (for example one inside a git work tree).

Logs, summary copies, drafts under `.staging/` and the old `~/.claude/handoffs` are never pruned; remove them yourself once you no longer need them. The status line's cache state files of sessions that ended more than 7 days ago, or with no recorded end (a crashed session) were not written for 7 days, whatever `--days` says, are listed on a `cache state` line and deleted with the rest.

## Upgrading

What changed between 0.1.x releases that you may need to act on. The full notes of every release are in the [changelog](https://github.com/RuslanTar/afk-compact/blob/main/CHANGELOG.md).

### The handoff and evidence folders moved in 0.1.2

Up to 0.1.1 the default `handoff_root` was `~/.claude/handoffs` and the default `disposable_root` was `~/.claude/trash-staging`. Claude Code treats `~/.claude` as a protected folder and, in the default permission mode, asks before every write there, so each handoff, summary copy and evidence copy asked, and no allow rule stops that prompt (measured). From 0.1.2 the defaults are `~/.local/state/afk-compact/handoffs` and `~/.local/state/afk-compact/disposable` (under `$XDG_STATE_HOME/afk-compact/` when `XDG_STATE_HOME` is an absolute path), outside it, where an allow rule does stop it (below). The move is for that prompt only: in auto mode a write to the new folders still goes through Claude Code's safety checker, as any write does.

- **Nothing is moved.** Your old folder stays where it is. While `handoff_root` is unset (or set to the new default itself), the plugin reads it as well: resume weighs its handoffs with the new ones by date, a session that started before the update keeps its folder, pin and approvals, and a handoff another session claimed there stays claimed. Everything new goes to the new folder. `/afk-compact:status` shows `legacy handoff root ~/.claude/handoffs: read-only, <n> buckets`. A legacy folder inside a git work tree (not ignored) or a `.planning/` folder is skipped, and status says so.
- **The old evidence folder** `~/.claude/trash-staging` stays too, while `disposable_root` is unset (or set to the new default itself): every handoff's `MANIFEST.tsv` names its copies by full path, so `verify` and `restore-evidence` still find the copies made there, and, once you have copied them with `migrate --apply` and removed the old folder, find them by the same relative path in the new one (the same holds for a pin's folder under `~/.claude/handoffs`). New copies go to the new folder. `/afk-compact:status` shows `legacy disposable root ~/.claude/trash-staging: read-only, <n> folders`.
- **To keep the old folders**, set `handoff_root` to `~/.claude/handoffs` and `disposable_root` to `~/.claude/trash-staging`; then only those folders are used, and each write there asks again. A value you set is never changed.
- **In the default permission mode** a write to the new folders asks until you allow it. This allow rule in your user settings (`~/.claude/settings.json`, under `permissions.allow`) stops the prompt (measured): `Edit(~/.local/state/afk-compact/**)`. A `Write(…)` rule for the same folder does not match these writes. If you set `XDG_STATE_HOME`, name that folder instead.
- **If your home folder is a git work tree** (a dotfiles repository), a `.gitignore` that ignores only `.claude/` kept the old folders out of git but not the new ones, and the plugin writes nothing (no handoffs, summary copies or logs) in a folder git would show. `/afk-compact:status` then lists the folders as `in git, not ignored` with the fix: add the line `/.local/state/afk-compact/` to `~/.gitignore`, or set `handoff_root` and `disposable_root` to folders outside any git work tree.
- **To copy the old folders into the new ones**, run `! "<plugin folder>/scripts/afk-compact-store" migrate` (`/afk-compact:status` prints it with the real folder while an old folder is read). It lists what it would copy and writes nothing; add `--apply` to copy. It never deletes, moves or overwrites: a file already in the new folder is left as it is and listed when its bytes differ, links are skipped, and a folder you set yourself is left alone. Each file is written under a temporary name and only then given its own, so a copy that fails part way leaves nothing under that name and the next run copies it again; a file that changes while it is copied (a session still writing it) counts as failed too, and so does a folder it cannot read; it exits 3 when a copy failed. It leaves out what is live or unfinished in the old handoff folder: unfinished drafts (`.staging/`), the watcher's folder (`.watch/`), the per-process records (`.sessions/by-pid/`) and pin locks (`.sessions/*.lock`). It also leaves out the pin and lineage files of a session of an older version that still runs (it has a live record under `.sessions/by-pid/`), lists them by session (`left out: live session <id>: <n>`) and ends by asking you to run it again once those sessions end: a copy made now would hide what such a session writes later. Once no session of an older version runs and you have checked the copies, you may remove the old folders yourself, or keep them: they are still read while the settings are the defaults, and once they are gone, a copy or folder a handoff or pin records under them is read by the same relative path in the new folder (only while the settings are the defaults). Removing `~/.claude/handoffs` also removes the drafts and watcher history `migrate` left out. Without the plugin's command, `mkdir -p ~/.local/state/afk-compact/handoffs ~/.local/state/afk-compact/disposable` and `chmod 700 ~/.local/state/afk-compact/handoffs ~/.local/state/afk-compact/disposable` (the plugin keeps its folders private), then `cp -Rpn ~/.claude/handoffs/. ~/.local/state/afk-compact/handoffs/` and `cp -Rpn ~/.claude/trash-staging/. ~/.local/state/afk-compact/disposable/`, copy much the same way while no session runs (`-n`: no file is overwritten; `cp` may then exit with an error for the files it left; unlike `migrate`, it also copies drafts, watcher files, records and locks, and a cut-off file stays if it fails part way).
- **Known limits of the move.** A handoff run begun before the update and published after it puts the handoff, the evidence kept after the update, the pin and records in the new folder; that run's work folder under `.staging/` (its draft and stamps) and the evidence it kept before the update stay in `~/.claude/handoffs`, where they began. Publishing refuses a restart recipe whose script was kept only before the update (`LINT recipe-script`) until the script is kept again. A session still running 0.1.1 reads and writes resume claims only in the old folder, so it cannot see a claim 0.1.2 made in the new one: during the update, a `once` approval could be lent to one session of each version. `/afk-compact:report` leaves out the old folder's handoffs and summaries, and `/afk-compact:status` may list a stash of a session from before the update as one with no process record.

### Other changes from 0.1.x

- **0.1.6: on/off settings take `true` or `false`.** The words older releases saved are still read, but Claude Code runs the default for a word that is not on a setting's list. `settings migrate` rewrites them; see [On and off words](#on-and-off-words).
- **0.1.5: the ledger stays.** `U-`, `D-` and `X-` lines carry from one handoff to the next, and a saved copy gets back a line its summary dropped; see [Usage](#usage).
- **0.1.4: version records.** A published handoff names the plugin version and folder that wrote it, and a session whose plugin copy an update or an uninstall replaced says so at once; see [Usage](#usage) and [Installation](#installation).
- **0.1.3 and 0.1.4: alert rules changed.** On its first turn end after an update, the watcher closes the open alerts an older rule raised and the new one would not; see [Watcher](#watcher).

## Privacy and logs

### Privacy

- **Local only.** No telemetry, and the plugin opens no network connection of its own. The extra model requests it asks for (handoff turns, keep-warm, its own compactions) go through Claude Code like any turn. A report is a zip on your disk; whether you send it is up to you (see [Sending a report](#sending-a-report)). The comparison trial, off by default, makes its model calls through Claude Code (see [A local comparison trial](#a-local-comparison-trial-off-by-default)).
- **Content-free logs.** Log rows never store summary or handoff text, your or the model's messages, commands, file contents, permission-denial reasons, environment values or secrets. An unknown value is logged as the class `other`. The one file with command text is the job record (`jobs.jsonl`), which the plugin needs to start a lost job again byte for byte. A command with a hard secret hit is stored as a hash and rule ids only; a command with only a weaker hit (such as `password=…`) is stored as typed and can appear in a published restart recipe. See [Lost background jobs](#lost-background-jobs).
- **In-process reading.** Summaries, transcript rows and commands are read in memory to compute classes and counts, then dropped.
- **Secrets.** Summary copies with a hard secret hit are saved redacted. Evidence files that look like credentials (`.env`, keys, `.netrc` and similar) are withheld; logs and JSON with a hit are copied redacted; other files with a hard hit are withheld. Only rule ids are logged, never values. `/afk-compact:handoff` scans its draft before publishing: a hard hit blocks it, and a warning names the rule ids and the draft's line numbers, never the value.
- **Private files.** `umask 077`; the private store is never inside a git work tree (unless the path is git-ignored) or a `.planning/` folder. In repo mode the only write into a repository is the scanned export, and the plugin never stages, commits or pushes it.
- **No background actions.** Alerts never trigger an action. The plugin never stops background work. It never restarts or wakes it either: only `/afk-compact:resume` can start a lost read-only or allowlisted job again, after the checks above, and everything else asks you first.

### Watcher

With `watcher: true` (the default) the plugin keeps a local record of how compactions went. Nothing is sent anywhere. The first session after the install shows one notice:

```
afk-compact: local compaction logs are on (content-free; nothing is sent). To share them: /afk-compact:report. To turn them off: set watcher to false in /config.
```

It shows again only after an update that changes what is logged in a way you would care about. When the mod does not run (for example under a managed policy), the notice cannot show, and `/afk-compact:status` carries it instead, as a line `notice: ` followed by the same text, until a session has shown it.

The first line of `/afk-compact:status` is a verdict on this session: `ok: 5/5 compactions saved this session, no open alerts`, or `attention: 2 open alerts (A-01, A-05); 4/5 compactions saved this session` when an alert is open or a compaction has no saved copy. A [pointer](#pointers-files-without-the-summary-text) counts as saved and is named: `4/4 compactions saved this session (4 as pointers, without the summary text)`. A lost ledger line (A-09) or a rulings alert (A-30, A-31) is named first: `attention: rulings at risk (A-09); 1 open alert (A-09); 5/5 compactions saved this session`.

With a session id, `/afk-compact:status` names the rulings pages setting's state on one line (`rulings pages: off (the default; experimental)`, `rulings pages: off` when you set it off, or `rulings pages: on (experimental: it can lose a ruling; see the limitations page)`). Once a compaction of the session was checked, it also prints a `health:` line about your rulings, for example `health: rulings 53 in force · 12 in full in the last summary · pages 2/2 delivered · retired 1, said 0 times · unfiled 0 · shown only as an id 0` (`unfiled not checked` while no check of the latest compaction has finished). Its counts come from content-free rows in `<session>.classic.jsonl`, `health_compaction` (each compaction: how each ruling in force appears in the summary, stale lines by place, ranges, id reuse, sizes, your unfiled messages as a count), `rulings_pages` and `pages_delivered` (each render of the pages and its delivery check), and `retired_value_stated` and `ruling_id_only`, which name a ruling by its id (a report exports the id hashed), with the count of the last finished check (`rulings/unfiled.json`, below) in place of the row's unfiled count when there is one; `<session>.classic.jsonl` also gets `health_stop` (each turn's end), `health_publish` (each handoff publish) and `summary_check_shown` rows. No row holds ruling, summary or message text. Open alerts are the warn and critical ones; an info alert is a note. Without a session id the verdict covers every session's last 7 days. The watcher's own line comes next: `watcher: true · logs <size> in <n> sessions · share: /afk-compact:report · off: watcher = false in /config`.

Under `log_dir` (default `<handoff_root>/.watch/`):

| File | Holds |
|---|---|
| `<session>.jsonl` | Mod events: dispatches, compaction results, nudges, continues, halts, resume deliveries, settings in effect |
| `<session>.classic.jsonl` | Hook and helper events: shaped or fallback, copy results, verdicts, evidence counts, sweep counts, permission denials (tool name and class only), each Stop's timing; for a compaction in Claude Code's own form, the nonce of its record (`rec_nonce`) |
| `<session>.alerts.jsonl` | Alerts raised for this session, and an `alert_closed` row for each one closed later |
| `<session>/stamps.log` | The times the helper printed for the model (dates, times and zones only), so a time in a summary can be checked against them |
| `<session>/compactions.jsonl` | One summary row per compaction. On the plugin's own path, the sizes Claude Code reported (tokens before and after, duration) come in a separate `compaction_boundary` row that readers join by the compaction's nonce; the copy's frontmatter keeps what was known when it was saved |
| `<session>/bg/slot-0.json` … `slot-19.json` | A fixed ring of 20 background-task snapshots (ids, kinds, status, output paths) |
| `<session>/dispatch/`, `checkpoint/`, `offsets/`, `paths.jsonl` and small marker files | Per-compaction records, git and project-state measurements, transcript read offsets, and the temp paths the session cited (a piece of a command, such as `/tmp/run-$n`, `/tmp/*.log` or `/tmp/out-%d`, is not recorded) |
| `<session>/resume-pending.json`, `resume-armed.json` | The facts a resume block still waiting for its turn is built from, so a resumed session gets it; rewritten without them once it is delivered, replaced or dropped |
| `<session>/pending/` | The raw summary text in the plugin's own form handed between hooks so the copy can be written (for any other summary one line of facts, without its text), and kept mismatches (`*.mismatch.md`, redacted, with a `*.mismatch.json` of hashes) |
| `<session>/rulings/index.json` | The session's rulings index, a cache of its handoffs and saved copies (and of the handoff it resumed from, when the session's lineage links it): each ruling's id, state, the name of the file and the line it is written on, a short hash of that line, its provenance, and counts. No ruling text: the words are read back from the files. Rebuilt from those files when they change |
| `<session>/rulings/pins.json` | The quote check's results: each ruling id with a 16-hex hash of its quoted words, whether the transcript shows them as your own typing (marked when pasted, quoted or taken back in your message), a dialog answer, a relayed message, another session's line, part of a sentence or nowhere, and the time of the row it found. No ruling text; the hashes have no salt, so a short quote (`2`, `yes`) can be recovered by trying words |
| `<session>/rulings/pages.json`, `pending.json` | The rulings pages' delivery state: each page's size, a content hash of the render and of each page's rows, the pages of the render a refresh replaced that were found delivered, whether a later Stop found it in the transcript, the next prompt owes it or it was given up after two carries, a transcript offset and how many over-long transcript rows the check stepped over. No ruling text: the pages are rendered again from the files when they are shown |
| `<session>/rulings/stash.json` | The last 8 summaries of this session's compactions (each main PostCompact with `rulings_pages` on notes its own), each by the id of its stash file, a hash and a time, so the rulings index reads a summary whose copy is not saved yet from the plugin's own stash of it (under `<session>/pending/`). No text |
| `<session>/rulings/compacting.json` | From a main PreCompact with `rulings_pages` on until the next main PostCompact with it on (read for 30 minutes at most): that compaction's start time, and a hash and page count of the rulings pages shown before the summary reached the plugin. No text |
| `<session>/rulings/window` | A count of this session's compactions (each main PreCompact with `rulings_pages` on adds one, unless `handoff_root` is refused), so a page counts as already delivered only within the same compaction window. No text |
| `<session>/rulings/parent.json`, `linked.json` | A fork's parent session id and when it was noted (or that no parent was found, or that a session further back in its chain is not known), so the fork's index imports the parent's documents; for any other session, that its rows are its own (read once, at any start); after a linked `/clear`, the id of each earlier session up to four links back (through later `/clear`s, forks and handoff resumes) with the ids of its rulings in force, for the count lines, the path of the transcript each count's check read and that file's size then (so a later page can tell an input of yours there came after that check), and whether a link could not be followed. No text |
| `<session>/rulings/sumcheck.json`, `health.json`, `check-owed` | The check of the last summary: the ids of rulings it holds only through a range or pointer, worded otherwise or under another item's id, the ids of limits at risk, the place and line number of each stale line, and counts; the Stop's transcript offset, the time of your last typed message (for the "while you were away" notice) and the retired values you restated yourself (by ruling id). No ruling, summary or message text |
| `<session>/rulings/unfiled.json` | Your inputs in this session's transcript (typed and queued messages, dialog answers, a fork's copied rows) that may hold a ruling but that no ruling row quotes yet, read sentence by sentence (an input with one sentence no row quotes whole, other than thanks or assent, counts): their count, the newest 50 as pointers (the transcript row's id and time), the handoff the count reads from, and whether the transcript was read (a check that read none never lets the compaction words leave rulings to the pages), with the transcript's path, how many of its bytes the check read, when it ran and whether it was a compaction's own check (a reader takes the count only when no newer compaction boundary lies past those bytes); from a compaction's PreCompact until its check finishes, only a stale mark. Never the message text. A pointer leaves the list when filed rows quote every such sentence of that input |
| `<session>/rulings/start-owed`, `late-2.json`, `late-3.json`, `checked.json`, `copied.json` | Start pages owed to a later prompt: in `start-owed`, a compaction's start time (and `done` once that compaction finished) until a start page 1 or a prompt with `rulings_pages` on takes it; in `late-2.json` or `late-3.json`, that start page 2 or 3 missed its deadline, with the start's source and the transcript's size. In `checked.json`, the path and size of the transcript the last finished check of your inputs read, and when. In `copied.json`, for a fork whose parent is known, the marker id and a hash of each compaction summary in its copied history, how many of them the plugin holds no copy of, and whether the read reached this session's own rows. No text |
| `<session>/rulings/notice-again`, `<session>/delivered/` | Which A-30 and A-31 notices were shown (by alert id), and whether the next prompt still shows one again because you were away when it was delivered |
| `<session>/jobs.jsonl`, `jobs-pending.jsonl` | Background shells the mod recorded (time, folder, output file, and the command text unless it held a hard secret hit), and relaunches waiting for a matching job. See [Lost background jobs](#lost-background-jobs) |
| `<session>/auto.json`, `auto.lock` | The session's automatic work: the pause and when it ends, the continue that waits, the ids and times of those and of the handoff prompts sent in about the last day, the id and kind of the running turn, whether you wrote into it and whether it called a tool, counts of failed summaries and refills, which Claude Code processes the session is open in, which of them you used last and when, whether each has a turn, a dialog or text in the prompt box, and when you last wrote or pressed Esc. No text; the lock file is empty. A record that could not be read is kept once as `auto.json.bad` |
| `<session>/handoff-turn/` | One small record per handoff turn: its id, reason, budget, stage and published markers (see [The handoff turn](#the-handoff-turn-of-a-last-cycle)) |
| `<session>/queue-adds.jsonl` | One row per question sent to `queue_cmd add`: client id, result, queue id. No question text |
| `<watch>/queue-caps.json` | Whether your `queue_cmd` supports `add`, cached for a day |
| `evidence-index.tsv`, `heal/` | Evidence dedupe index, restart counters of the resume skill |
| `version.json` | The mod's version record: the Claude Code version its last session start saw, the one before, and whether a smoke check is due after an update (`/afk-compact:status` shows it) |
| `.orphans/` | Empty markers for sessions that still have raw summary text under `pending/` |
| `notice/` | One marker per notice already shown |
| `export-salt`, `install-id` | Written the first time you make a report: a random salt for the hashed ids in reports, which never leaves your machine, and a random install id |
| `reports/` | Report zips, when `~/Downloads` is missing, not writable or inside a git work tree |

One file lives outside this folder: `last-version`, the classic hooks' version record. It holds the Claude Code version the last session start ran, for the version change row in the log, and works without the mod. It is kept in this plugin's own data folder, `<config>/plugins/data/<plugin>-<marketplace>` (`<plugin>-inline` for a `--plugin-dir` run), the name Claude Code gives that folder. When `CLAUDE_PLUGIN_DATA` names another plugin's folder (another plugin can set its own in session shells), the plugin still uses its own folder beside it, so there is one record and a version change is logged once. Another plugin's folder is never read or written.

Rows hold ids, counts, sizes, times, classes and rule ids. The files under `pending/` and the copies under `compact/` hold summary text, the files under `checkpoint/` hold the measured git file list and project-state lines, a waiting resume block (`resume-pending.json`, `resume-armed.json`) holds its measured lines, the saved copy's path, the text of an open question it quotes and the summary's Step 1 (at most 100 characters), and `jobs.jsonl` holds the command text of background shells; treat them like the summaries themselves.

Alerts are listed in `/afk-compact:status` with their seven-day counts. Two critical alerts, which rest only on what a turn's end finds with `rulings_pages` on, are also shown in the chat, once each, at the end of the turn that raised them (a session a script reads, under `claude -p` or the Agent SDK, gets none): A-30, a limit ruling at risk reached the model after a compaction only as an id (not in full in the summary, and its rulings page not found delivered), and A-31, a reply or an outward call (an agent prompt, a message to another session, a question dialog, a plan, an MCP call) stated a value a ruling of yours replaced. A-31 is detection only: nothing is held, and once you restate the old value yourself it is no longer flagged. When you typed nothing in the five minutes before such a notice, your next prompt that runs with `rulings_pages` on shows it once more, then never again. The rest are not shown in the chat. The watcher raises no alert for what it could not observe.

- A compaction from before the session's first plugin row (a session that was already running at the install, or was resumed or forked after it) raises no missing-copy alert (A-01), no band alert (A-05) and no missing-hooks alert (A-15); the other checks still read it. When a session has only the rows its own Stops wrote, the first of those counts as its first plugin row, and when it has no row yet (the plugin was installed or reloaded mid-session and its first hook is a Stop), that Stop's start counts.
- A-05 also skips an idle compaction, which runs on the idle timer, not at a size; besides the plugin's own records, Claude Code's "Compacted while idle" notice right after a compaction marks it idle.
- The continue-without-nudge alert (A-27) skips a compaction from before the session's first plugin row and an idle compaction too, skips a continue whose log row says what else it follows (a planned compaction, the end of a pause, a handoff turn, a compaction of Claude Code's own inside the turn, a restart), unless one operation went out twice, and never takes the plugin's handoff-turn message for a continue, also when that turn's record is gone.
- Without the plugin's mod (only its classic hooks), the band behind A-05 follows Claude Code's `autoCompactWindow` setting when `native_window_tokens` is unset, as the mod does (the current model's own value first), with the project's settings read from the project root. The model is the one of the newest reply in the transcript. Claude Code never compacts past the model's own window, which the watcher cannot see, so a setting above 200,000 counts only once the session's context has been above 200,000; until then that band is off.
- The stalled-item alert (A-11) needs output the watcher can see. A background shell has a file even when its result did not name it: `<tmp>/claude-<uid>/<project>/<session>/tasks/<id>.output`, where `<tmp>` is `CLAUDE_CODE_TMPDIR`, else `/tmp`; for a subagent that file links to its transcript, and a background workflow writes its run journal and its agents' transcripts beside the session's transcript (`<session>/subagents/workflows/<run>/`), so A-11 checks those; a workflow counts as moving while any of them changes. A teammate or monitor has none the watcher can see, so A-11 skips them.
- After a compaction or a manual resume, the outward-call alert (A-12) takes a prompt before the call as your go-ahead only when it counts as your typing for an approval (see [Safety and approvals](#safety-and-approvals)), one you typed while Claude was still working included; another session's message, a notification or an SDK prompt is no go-ahead. An approval checked for that action still counts as before.
- The lost-rule alert (A-09) counts a ledger line as lost only when the new summary has neither its id (also when another ledger line carries it, see below) nor a line with the same text under another id (a renumbered line; case, spacing and a trailing check time do not count). Another ledger line carries an id only in the list of ids it starts with (`U-2, U-3: done`), also after a `;` or `·` that joins two entries; an id the text only cites (`per U-3`) carries nothing.

On its first Stop after an update, the watcher re-checks the open alerts that an older version wrote under a rule that changed since (A-01, A-05, A-11 and A-15 in 0.1.3; A-09 and A-27 in 0.1.4), in every session's log. It closes the ones the changed rules would not raise, by adding an `alert_closed` row with the reason `superseded: rule changed in <version>`; it deletes no row. A log is checked again when a process still running the older version adds to it. An A-11 alert stays open only when the item's output (a shell's output file; for a workflow, its run journal and its agents' transcripts) had not changed for the 15 minutes before the alert; when it changed after the alert, the watcher cannot tell whether the item was quiet then, so that alert is closed too. The verdict, the list of this session's alerts and the seven-day counts count only open alerts. For 7 days `status` also shows how many alerts were closed this way.

**Cache reads of a compaction.** For each compaction whose result reports its token counts, a `compaction_cache` row records the prefix read, the share of the cached prefix that the summary request read rather than wrote, and the uncovered input, the tokens outside the cache. Claude Code's compaction request places its one cache marker on the last summarized reply, so the context after it (for example a large batch of tool results) is uncovered input whether the cache is warm or cold, and it never makes a compaction count as cold. A main compaction of 100,000 tokens or more with a prefix read under 0.5 is cold: one `compaction_cold` row and alert A-28, a sign that the cache had expired or the request went to another model than the session's.

**Cache reads after a pause.** At the end of a turn, the watcher reads the main transcript's responses. The first response after a pause of 5 minutes or more gets one `cache_after_gap` row: the pause, the response's time, its cached reads, cache writes and uncached input, and `hit`, `miss` or `none`. A response is a `hit` when at least half of its cached prefix was read rather than written, and `none` when it had no cache tokens. The row also has Claude Code's cache miss reason, from the response's `diagnostics` in the transcript: a reason such as `previous_message_not_found` or `messages_changed`, `none` when Claude Code gave no reason, or `not-reported` when the response has no diagnostics. With a reason, it also has the missed token count that Claude Code gives. An unknown reason is logged as `other`. The row holds no text. The report pairs these rows with the keep-warm gaps before them (see [Keeping the cache warm](#in-a-report)).

**Retention.** The folder grows with use and is never pruned automatically; no hook calls prune. Prune is built and off. Running `! "<plugin folder>/scripts/afk-compact-store" watch prune --days 30` in a session removes a session's watcher files, but only when every file of that session is older than 30 days. A session here means `<session>.jsonl`, `<session>.classic.jsonl`, `<session>.alerts.jsonl` and the whole `<session>/` folder, including `jobs.jsonl`, `jobs-pending.jsonl`, `queue-adds.jsonl`, `handoff-turn/`, `pending/` (kept mismatches too), `checkpoint/`, `dispatch/`, `bg/` and `offsets/`. One newer file, or a symlink anywhere in it, keeps the whole session. Prune never touches the shared files (`queue-caps.json`, `evidence-index.tsv`, `heal/`, `version.json`, `.orphans/`, `notice/`, `export-salt`, `install-id`, `reports/` and similar), the summary copies, the handoffs or the evidence.

**Time at the end of a turn.** The Stop hook gives itself 3.5 seconds, under half of its 8-second timeout, counted from the moment its helper starts (the launcher's own start comes before that). On a busy machine it first writes what the turn needs, then reads the logs on for as long as that time allows, and leaves the rest for the next turn; a late summary copy whose evidence there is no time left to copy waits for the next turn too, so its evidence is still copied. Its missing-copy alert (A-01) waits with it until a later turn, or the session's end, saves the copy (then no alert) or cannot (then the alert is raised); an A-01 whose copy is saved later is closed with an `alert_closed` row, reason `resolved: copy saved`. The watcher writes a `sweep_partial` row when it stops early. Each turn's end also writes a `stop_timing` row to `<session>.classic.jsonl` with how long the hook took and which steps it cut short (not with `watcher: false`). The folder size behind the `watch_quota_mb` warning (A-24) is measured at most once an hour per session, so the warning can come up to an hour after the folder grows past it; a measurement that runs long gives up and is tried at the next turn. A folder with more than 20,000 entries raises the warning too (the size it names is then a lower bound). Once the folder is back under the limit, the next measurement closes the warning with the reason `resolved: below quota`; a later rise on another day raises it again. The session's end gives its final save step only the time left of its own 5-second timeout, so a session that ends on a busy machine leaves a late copy for the next session to save, as a late turn's end does.

**Turning it off.** `watcher: false` stops new watcher rows, including the permission-denial and stop-failure rows. Logs already written are kept: nothing is deleted. The records that the copies, resume and status need are still written (copy checks, the background list, restart counters, rollups and liveness), and the first line of `/afk-compact:status` says so: `watcher: false · existing logs kept (nothing deleted) · core files still written: …`.

### Sending a report

`/afk-compact:report` bundles the watcher's content-free rows into one zip on your disk and prints its path. You send the file yourself, for example as an attachment to a message; the plugin uploads nothing. The skill first runs a dry run, which writes nothing, then the report itself, and reads no log itself. The same command works without the model: `! "<plugin folder>/scripts/afk-compact-store" report`, which `/afk-compact:status` prints with the real folder.

- **Inside:** `README.txt` (what is in the zip and how to look inside), `manifest.json` (plugin and Claude Code versions, operating system, helper runtime, the time window, file hashes, and what was withheld or dropped), `config.json` (your effective settings: numbers and on/off values as they are, paths only as `default`, `custom` or `unset`, pattern lists only as a count), `probes.json` (capability facts the plugin already recorded; the report runs no probe), `sizes.json` (folder sizes and file counts, no names) and `rows/`, one file per session. It also holds `keep-warm.json`, the keep-warm statistics built from those rows (see [Keeping the cache warm](#in-a-report)). Timestamps are included as they are. A row names a handoff section by its fixed id, such as `main:next-steps` (the manifest's `spec_version` 2), never by its position.
- **Never inside:** conversation text, summaries and handoffs (unless you add them, below), commands, file paths, repository and branch names, settings paths.
- **Summaries and handoffs, only when you say yes.** When saved compaction copies or handoffs the plugin published exist in the report's time window, the skill asks once per report, one question for each of the two, whether to add them; each needs its own yes, no answer means no, and no setting adds them. With a yes, each copy goes under `summaries/` and each handoff under `handoffs/` with a hashed name, after the same two scans as the rows; any file with a hit is left out and listed as `WITHHELD`. The output lists each added file. Summaries and handoffs hold your sessions' text: your names, paths, hosts and secrets are scanned for, but business content is not masked. The manifest says `with_summaries` and `with_handoffs`, and `report verify` fails a zip whose summaries or handoffs the manifest does not declare.
- **How it stays content-free.** Rows go through an allowlist per event and field; anything not on it is dropped and counted. Session, agent and task ids and repository and bucket names become salted hashes, and paths become their kind. Then each file is searched for your home folder, account name, host name, accepted repositories, repository and bucket folder names and git remote hosts, and scanned for secrets. A file with any hit is withheld and listed as `WITHHELD <file> (<reason>)`; the strings searched for are written nowhere.
- **Where.** `~/Downloads` when it exists, is writable and is outside a git work tree, else `<log_dir>/reports/`. The file is private (0600). An existing file is never replaced: when no zip can be written the command prints `REFUSED: output folder not writable` (the folder is missing or not writable) or `REFUSED: output file exists` (a zip by that name is already there, for example from a report made in the same second) and exits 73. The output ends with a `REVEAL` line (show the file in the Finder) and a `COPY` line (put the file on the clipboard, on macOS). They are shown for you to run; the skill does not run them, because the copy line replaces your clipboard.
- **Options.** `--since 7d` or `--since <YYYY-MM-DD>`; `--out <folder>`; `--max-mb N` (default 20; over it the newest rows are kept and the manifest says so); `--dry-run` lists what would go in, with `summaries: <n> available (<size>)` and `handoffs: <n> available (<size>)`, and writes no file; `--with-summaries` adds the summaries and `--with-handoffs` the handoffs (the skill passes each only after your yes to it). `report verify --zip <file>` checks a bundle's hashes, names and scans.

Making a report deletes nothing and leaves the existing logs as they are.

### Reporting problems

Open an issue at https://github.com/RuslanTar/afk-compact/issues with what you saw and the plugin version (`/afk-compact:status` shows it); attach a report zip only if you want to share the logs.

### A local comparison trial (off by default)

A development aid for comparing handoff instructions; you do not need it to use the plugin. It is off unless the file `~/.cache/afk-compact-trial/trial.json` exists and turns it on, and there is no setting for it in `/config`; without the file the plugin only checks, at each turn end, that it is still absent. The file names two instruction texts of your own with their sha256 sums (the plugin ships neither).

While it is on, at each handoff (and at each compaction when the file says so) the plugin asks Claude Code for up to two extra replies over the same conversation, one to each text, through the session's own client and credentials, so they use the session's allowance; a call whose instruction text is missing locally is not made. Each call sends the conversation, the last reply and git and handoff facts (branch, HEAD, recent log and diff stat, a project note file, `.remember/now.md`, when the repository has one, the queue list, the previous handoff in the same bucket in full). The calls do not show in the chat, no turn waits for them, and every tool is denied to them; the plugin's own handoff turn may start up to 3 seconds later. The replies are secret-scanned and redacted, then saved under `~/.cache/afk-compact-trial/` (files 0600) with a content-free record per moment. A record holds ids, times, hashes, sizes, statuses, token counts, the model and Claude Code version, the worktree path, branch, HEAD and dirty count, the repository and ticket bucket names, and the paths of the two saved replies, never their text; nothing is written under the handoff root, and nothing leaves your machine except those calls. A moment is skipped when a usage window is at 90% or more or unknown, when the prompt cache would be cold, or when the file's version, repository or folder pins do not match.

To turn it off, delete the file or set `"on": false` in it; the change takes effect from the end of the current turn. The trial also ends by itself after its `trial_until` date.

## Compatibility

Where the plugin runs: operating systems, Claude Code surfaces, and managed setups.

### Platforms

| Platform | This version |
|---|---|
| macOS 13 or newer | Supported. The full test suite runs on macOS (Apple silicon). |
| Linux with glibc | Supported, with perl 5.28 or newer. In containers, the helper compiles and its smoke checks pass on Debian 10 and 12, Ubuntu 20.04 and a current Ubuntu, and Fedora, with perl 5.28 to 5.42, on arm64 and emulated amd64. Perl 5.28 itself is checked on two images; with perl 5.26 or no perl, the plugin falls back as described in [Limits](#limits). On Ubuntu, every CI job (unit tests, helper, watcher and launcher cases) has passed once, on 2026-12-17 with the plugin code of 0.1.23. Not yet done on Linux: a real Claude Code session. |
| Alpine and other musl systems | Expected to work, not yet tested in a session. With `apk add perl`, the helper's smoke checks pass in an Alpine container; without perl, the fallback works there. |
| WSL 2 | Expected to work like Linux, not yet tested. |
| Windows, native | Not supported yet; planned for a later release. |

The plugin has never run on native Windows. What follows is expected from the way it is built, not something that has been seen:

- **Without Git for Windows**, Claude Code runs hook commands in PowerShell, which cannot start the plugin's launcher. Each plugin hook is then expected to fail with a visible hook error at its event. These errors do not block a tool call or a compaction, but compactions are not reliably shaped, no summary or evidence copies are saved, and the skills cannot call the helper.
- **With Git for Windows**, the hooks may reach the helper through Git Bash and its perl, but nothing on that path has been tested: process start times, file locks and paths may be wrong, and the mod's own helper calls are expected to fail.

On Windows, running Claude Code inside WSL 2 is the expected route until native support lands.

### Surfaces

| Where Claude Code runs | What the plugin does there |
|---|---|
| Terminal (`claude`) | Everything these pages describe. |
| Headless: `claude -p`, the Agent SDK, and apps that run Claude Code through it, such as the desktop app | Shaping, saved copies, verdicts and the resume block. Its own compactions run as a plain `/compact` at a turn end; no nudge, handoff turn, idle handoff turn, continue or plugin idle compaction. Not yet checked in a live session. See [Limits](#limits). |
| claude.ai and Cowork | claude.ai: not tested. In one check in Cowork (2026-10-30, plugin 0.1.0) an uploaded copy was accepted, its hooks ran and `/afk-compact:status` worked, but no compaction was tried. Cowork and remote sessions read their own settings, not the ones on your machine (that status showed the defaults). |
| Subagents, on any surface | Shaped summaries and saved copies; no resume block, nudge or handoff turn. |

### Team, Enterprise and managed machines

Some managed setups hold plugin hooks on compaction and prompt context for user-installed plugins. The plugin decides per compaction whether its mod hook ran, and its classic command hooks take over when it did not:

| What | Usual case | Mod hook held |
|---|---|---|
| Shaping native, manual and subagent compactions | mod hook | classic `PreCompact` fallback (one text that selects the subagent form by itself) |
| Plugin compactions, nudge, auto-continue | yes | yes |
| Resume block | prompt context | `SessionStart`, else the continue text; after an idle compaction none: its block waits for prompt context, never goes by `SessionStart`, and `/afk-compact:status` reports it as undelivered |
| Summary copy | `PostCompact`, mod as backup | `PostCompact`, mod as backup for its own compactions |
| Evidence before a compaction | before each main manual, auto or plugin compaction | only before the plugin's own; other compactions get the sweep right after |
| Measured facts to the summarizer | when `measured_block` is on | only on the plugin's own compactions |

`/afk-compact:status` shows how each compaction was shaped and the policy flags it read at session start.

If a policy stops the mod from loading at all, the classic hooks still shape, save and resume, but plugin compactions, the nudge and auto-continue stop. If a policy allows only managed hooks, the classic hooks do not run. When the mod hook is held as well, a turn-end compaction without auto-continue has no channel left for its resume block, and `/afk-compact:status` reports it as undelivered.

Under a Team organization that seats Claude Code's security plugin first, Claude Code may show the model a note that this plugin's compaction hook was skipped, sometimes after a subagent compacted. That note comes from Claude Code. The plugin's classic hooks shaped and saved that compaction, and `/afk-compact:status` shows it as `classic-only`.

The seated path has been run live under a Team organization (Claude Code 2.1.306 and 2.1.307, Haiku, one background subagent), but not yet on a machine with managed settings.

## Limits

What this version does not do, or has not been run on yet. Each line links to the page with the details.

- **Native Windows** is not supported yet. Without Git for Windows, the plugin's hooks are expected to fail with visible hook errors rather than stay quiet; see [Platforms](#platforms).
- **claude.ai** is not tested, and no compaction has been tried in **Cowork** ([Surfaces](#surfaces)), so for now the plugin is for Claude Code sessions on your own machine.
- **No usable perl** (Alpine without `apk add perl`, a minimal Fedora image without perl, a perl older than 5.28, or one found but unable to start, such as a version manager's shim with no perl picked or one that aborts on a missing library): the hooks print nothing and exit quietly (each leaves one content-free row in the watch folder, in the default one when `handoff_root` is relative and `log_dir` unset, but none when `log_dir` is relative, or the folder or a folder above it holds `.git` or `.planning`, also where a symlink leads: without perl the plugin cannot ask git whether such a folder is ignored), and helper commands answer `REFUSED: helper-runtime`. A hook whose perl ends on a signal (it crashed or was killed) exits the same quiet way and leaves the same row. With a perl that cannot start, helper commands print its error instead; repair or remove that perl. The mod still adds its instructions, but no summary or evidence copies are saved. `/afk-compact:handoff` then prints the handoff into the chat, marked as not saved and not secret-scanned.
- **Context windows under about 329K tokens** (with the defaults): plugin compactions, the nudge, the handoff turns and plugin idle compaction are off. Claude Code compacts as usual, and each compaction is still shaped, saved, checked and resumed. See [How the thresholds are clamped](#how-the-thresholds-are-clamped).
- **Subagents** get shaped summaries and copies, but no resume block. They also get no nudge and no handoff turn.
- **Headless sessions** (`claude -p`, the Agent SDK, and apps or editors that run Claude Code through it, such as the desktop app): Claude Code rejects a plugin's compaction call there (seen under `claude -p` and the SDK). Instead, at a turn end at or above the target, the plugin runs `/compact` with no arguments and shapes that compaction through its own hook, so the same instructions, saved copy and resume block apply; the resume block goes with your next prompt. It gives no nudge, handoff turn, idle handoff turn or continue there. This path is not yet checked in a live session. When `/compact` cannot run (compaction turned off, or a one-prompt `claude -p` whose input has ended) or fails twice in a row, the plugin stops compacting on its own for the rest of that session. Plugin idle compaction does not run in headless sessions yet. A `/compact` that was skipped (for example by a PreCompact hook) or compacted without the plugin's instructions counts as a failure too: the next try waits for the cooldown and the end of a later turn, never the end of the turn that ran the `/compact`. The transcript shows the plugin's run as a plain `/compact`. Claude Code's own automatic compaction is not affected. `/afk-compact:status` says `automatic compaction: by /compact`, or `not available here` once that path is off.
- **Rulings pages** (the `rulings_pages` setting) are experimental and can lose, hide or delay a ruling: see [Rulings pages (experimental)](#rulings-pages-experimental) below.
- **Automatic continues** go out by checks that cannot see or stop everything: see [Automatic continues](#automatic-continues) below.
- **Verdicts only inform.** They add a fallback note, a toast, an escalation, or halt mode. They never block or rewrite a compaction.
- **Check times (alert `A-04`).** The watcher knows the times that the plugin's helper printed in this session. A correct time from the shell's `date`, or from an earlier session id (before `/clear` or a fork), still raises the alert, and the count in `compactions.jsonl` uses an older, simpler rule.
- **Automatic relaunch covers read-only and allowlisted jobs only.** A production job asks unless `unattended_prod_reads` allows a read-only one, and a job whose output file could not be confirmed asks.
- **Repo mode exports only.** There is no command that accepts a repository for you, and the plugin never stages or commits an export.
- **Handoff turn limits are advice.** The plugin adds notes to tool results and denies nothing, so a model that ignores a note can run past its budget. Native auto-compaction is the backstop.
- **Idle compaction outside the plugin's reach.** Native idle compaction cannot be limited to plugin sessions (Claude Code 2.1.311 has no such setting). Only `"idleCompaction": false` plus this plugin keeps it to them, and only in sessions that read your user `settings.json`: not Cowork, remote or SSH-remote sessions.
- **Five-minute cache the plugin cannot see.** Claude Code can give a subscription session the five-minute cache by a server-side setting the plugin cannot read. In such a session plugin idle compaction reads a cold cache (about the price of coming back to it uncompacted). A cache length you set yourself (`promptCacheTtl`, or Claude Code's cache variables) the plugin does follow.
- **Uncached tail of a compaction.** Claude Code's compaction request, native and plugin idle compaction alike, reads the cache only up to the last summarized reply. Context after it, such as a large batch of tool results that arrived after that reply, is billed as uncached input even when the cache is warm, so such a compaction costs more than the warm-cache estimate under [Idle compaction](#idle-compaction). The plugin logs that part as uncovered input (see [Watcher](#watcher)) and cannot change it.
- **Run live so far** (as of 2026-12-01, in the author's daily use on macOS, counted from the watcher's content-free logs; 11 plugin versions from 0.1.2 to 0.1.14, Claude Code 2.1.314 to 2.1.333, 2026-10-31 to 2026-12-01; counts of use, not a measurement of quality): 444 compactions end to end in 125 sessions (306 run by the plugin, 138 by Claude Code), 430 of them with the verdict `ok`, and the resume block delivered 373 times; 226 handoff turns before a planned compaction (`precompact_turn`) in 98 sessions, 216 of which wrote a handoff; 68 plugin idle compactions in 33 sessions, 19 of them while agents ran (0.1.2 to 0.1.14); and the watcher itself, on 29 of those 32 days in 339 sessions.
- **Not yet run live:** a machine with managed settings, the idle handoff turn (every idle check so far skipped it), the handoff turn before the last compaction of a run that stops, the away digest turn, the report skill, and versions 0.1.15 to 0.1.22, 0.1.24 and (at its release) 0.1.26 in daily use. The wait helper in a subagent and the seated path under a Team organization have been run live, and the native idle compaction path has been observed live (Claude Code compacting at about 54 idle minutes, beside keep-warm too); when Claude Code's own guards refuse it, why is not observable locally.
- **`summary_form: native` and `native-plus` are experimental** and off by default. They have run live only in short test sessions (2026-12-28, macOS, Claude Code 2.1.358, Haiku 5.5, Sonnet 5.5 and Opus 5.5), not in daily use. There the instruction stood once in the summary request of typed, automatic mid-turn and planned compactions, and in none of a subagent's; every summary had all nine of Claude Code's sections, and with pointers no summary text was in the plugin's files. Not run live: idle compaction, `claude -p`, a session without the plugin's module, and a subagent compacting at the same time as the main conversation. The plugin saves no text of a native summary, only a pointer to Claude Code's transcript; when Claude Code deletes that file, the summary is gone. Without the plugin's own hook module, the pointer is saved only when the next turn ends, and with `native-plus` a subagent's compaction can get the added instruction too.

### Automatic continues

What the plugin checks before a continue is under [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt). These cases remain:

- **The model's marks and words decide.** Whether a step can start after an open question is read from the summary. Only fixed forms of the summary hold a step back (see [The away digest](#the-away-digest)): its mark, `ask user:` at its start, the `Gate:` line, a blocked status that names it, or a first verb such as `push` or `merge`. A condition in other words, such as `only with your approval`, holds nothing, so a continue can come when nothing can start. That costs one short turn. The other way round, a step that begins with such a verb and is local work (`merge the two lists`) waits for you while a question is open, and so does a step that the `Gate:` line names only to say that it is free (`step 1 needs approval; step 2 is not gated`). A push under an approval that the summary lists as not yet used can start: the plugin does not compare the step with the approval's action and targets, but the continue's text tells the session to. That text also says to do nothing that waits for your answer or approval. Both are instructions, not blocks.
- **Small models mark more as waiting.** In live runs with a question open, Haiku marked independent work as waiting for you in 2 of 3 summaries, and the session stayed stopped until an answer. Opus went on in 2 of 2. No step that needed the user was done in these runs.
- **Menus.** Claude Code holds a prompt while a menu such as `/config` is open, and tells no plugin of the menu. The continue goes in when the menu closes, and neither a message nor Esc takes it back. No second one is sent beside it, also not after a plugin reload.
- **Your message starts the hour anew.** A message of yours that ends a pause clears the hour's count of continues on purpose, so more than `max_auto_continues_per_hour` can go out in 60 minutes when you write in between.
- **An uncertain send stops the work.** After an error of Claude Code, or a plugin reload in the few thousandths of a second between the last check and the send, nobody can tell whether Claude Code still holds the continue or the handoff turn's prompt. Nothing more goes out by itself until you write, or until that process ends and you open the session again.
- **A message in another place.** With one session open in two Claude Code processes, a message or Esc in one does not stop a continue that the other is submitting at that moment. The other one also cannot know of what you do while the plugin's helper does not answer, or of what you type in the first moment after `/resume`. Two acts in two places within a few thousandths of a second can count in the wrong order. When a background result and a prompt of yours that waits behind it have exactly the same text, your turn can count as the result's, and the other place may send during it. An act that one place could not record because the helper gave no answer counts by when the record hears of it: a continue or a handoff prompt can then follow a `/clear` or an opening of the session in the other place.
- **A message into a running turn.** The plugin does not judge whether it asked to stop. A turn whose answer has the checkpoint block, with a step that can start, gets its continue also when your message asked it to stop; the continue tells the model to end the turn in one line then. That is an instruction, not a block. A step that names an approval (`under U-2`) counts as free there, since the block lists none; the continue tells the model to check the approval first. A turn that did as you asked but gives no such block stops there. When an answer has the block twice, for example once quoted, the last one counts. A message that a hook of yours refuses still counts as written into the turn: if the answer to a handoff request then has the block, a continue follows also when that turn made no tool call. No row in the log says that a continue did not come for this reason.
- **Your own prompt, answered at once.** A turn that your prompt started and that made no tool call, such as an answer to a question or to "stop", is followed by no continue unless its answer has the checkpoint block; a full context is still compacted. After one tool call, "stop" can bring one continue, which the model has to end in one line. So it can when the plugin reloads while your prompt waits behind a running turn, but only if Claude Code does not submit that prompt again to the reloaded plugin; in the one live run we made, it did.
- **The other place waits for you.** When the process you used last ends, the work goes on in another one only once you open the session again, write or answer a dialog there. A process that left a session while the helper did not answer, and whose plugin then reloaded, can hold that session's continues up until it ends. When you answer an agent's dialog in one place while an idle handoff turn runs in the other, a background result that then comes into that turn stays a note in the handoff: no continue acts on it.
- **`/clear` during a compaction.** Claude Code runs it when the compaction ends. For the first few thousandths of a second after that the plugin is not told of it, so a continue sent then can land in the new conversation.
- **A plugin reload.** What you do in the few milliseconds before a reload, or before a reload while the plugin's helper does not answer, can go unnoticed; a continue that the record does not have yet is lost then. After a reload during a compaction the continue comes without the resume block, so the session goes by the summary alone. After a reload with a question or permission dialog open, the plugin takes the dialog for answered at that turn's next request to the model, also when the question ran out of time. A reload right after a turn's start can queue one continue behind that turn, until its first tool call shows that it runs. A prompt of yours that waits behind the running turn still counts as yours if Claude Code submits it again after the reload, as in our one live run; if not, the plugin only keeps the session's other places from sending over its turn. When an automatic turn makes its only tool call a few milliseconds before a reload, that call can go uncounted, and no continue follows the turn. After a damaged record one continue can come though you led the turn before it. If the helper gave no answer between the end of a turn you started or wrote into and the reload, the turn that runs then counts as that one.
- **No helper, no continue.** While the plugin's perl helper does not answer, nothing goes out by itself. A note to the record that the helper refuses as malformed is dropped, not sent again; no ordinary use is known to make one.
- **Waiting after a command.** After `/resume` no continue goes out for up to 10 minutes, after the other commands that leave a conversation for 30 seconds, unless the conversation ends first.

### Rulings pages (experimental)

The feature is experimental and can lose, hide or delay a ruling in forms not listed here; the listed forms are those found so far. The setting `rulings_pages` is off by default: with it on, the compaction instructions leave your rulings to the pages whenever the plugin counts none of your inputs unfiled and the session's last render of the pages since its newest compaction reached the model, so a ruling that count misses, or one a summary left out before a render that cannot deliver, can be lost; off, the hook output, the compaction instructions and the resume block are those of 0.1.19, but for the approval line, which now names its action, and `status` can still name the rulings alerts A-30 and A-31. The setting's row is under [Configuration](#all-settings).

#### What rulings pages are designed to do (not a guarantee)

The pages are meant to keep the rulings you gave in a session (your standing orders and limits) in front of the model across compactions, without relying on the summary alone. After each compaction, a resume or a fork, code is meant to render the rulings in force from the plugin's handoffs and saved summary copies into up to three pages of at most 9,500 characters, with a further page going with your next prompt; a fork is meant to get its parent session's rulings too, and after a `/clear` the plugin links, the new session is meant to get a count of the earlier session's rulings, with the command that prints them. Each ruling is meant to show your own words as the transcript holds them, with what a summary added only as a note marked unverified, and to end only by a later ruling of yours that replaces it. The compaction instructions are meant to leave rulings to the pages only while every input of yours is filed and the last pages reached the model, and to ask the summary for every ruling in full otherwise. A turn's end is meant to check that the pages arrived and to send a missing page again with your next prompt.

#### Forms found so far that can lose, hide or delay a ruling

Each form below applies with `rulings_pages` on.

- Turning the setting off at a compaction's SessionStart, and leaving it off, after that compaction's summary was made with the pages' words leaves the rulings that summary dropped out of the model's context for the rest of that window (`rulings show` still prints them).
- A ruling a summary files as yours with double-quoted words the check does not find as your typing (a summary's paraphrase of your words, say) is put out of force by a `Superseded:` pair whenever the check finds its successor as your typing, whatever that successor names and whenever you typed it, and the pages then name it by id only among the rows not in force: your message stays counted while no other row quotes it, so the next compaction keeps the earlier words, but for the rest of that window the pages tell the model it is not in force.
- A ruling a summary files as yours behind a `[from …]` tag, one naming your own session too, whose words the check does not find as your typing (in `«»` or other marks, or double-quoted words it did not find) reads as another session's row, so a `Superseded:` pair or status word filed under the same tag puts it out of force, and the pages name it by id only among another session's rows.
- A `yes` to an ask that names its own act (`Should I tag it?`) after a standing plan stated in an earlier paragraph or reply of the same turn reads as a one-time approval, neither shown nor counted, so that plan can be lost.
- Your words in a row that also holds a message from another session or agent, or that only opens with such a message's lead, are not read as yours, nor counted.
- Your words in a row that also holds a tool result, should Claude Code write such a row, are on no page and not counted.
- When no transcript beside a fork's own holds its copy (its parent's transcript moved or deleted), or none holds it within its first 64 MiB (the search for the parent reads each transcript beside the fork only that far, so, while the copy's last row stands in the fork's last 1 MiB with only the fork's own rows after it, a parent's transcript longer than 64 MiB up to the fork reads as not holding it), the session whose rows come last among the copied rows is read as the fork's parent, so its saved handoffs and summary copies are imported as the parent's and the real parent's are not, while every copied row, yours too, reads as that row's session's line, not checked (your typing there stays counted, so the compaction words stay the earlier ones; when the session read as the parent is the real one, the pages show its rulings from its own documents, but a ruling its own check put out of force can show in force there beside the one that replaced it, and the two can be listed as not linked by the owner).
- A fork made between its parent's compaction and the Stop that saves that compaction's copy loses the parent's rulings of that copy once the parent has compacted eight more times, since the plugin keeps the note that dates such a copy at its compaction for the newest eight compactions only: the fork's pages and a `/clear` from it then show none of them, and `rulings show` names them as not in the index.
- A row that a fork's copy writes under this session's id with no `forkedFrom` and a new uuid, as a copy that rewrites every row's id would, is read as yours whatever its words, a copy of another session's row or of yours with other words, since no session id or uuid ties it to the parent's row beside the fork.
- A row such a copy writes under this session's id with its parent's uuid and no `forkedFrom` is read as your own typing without being compared with the parent's row of that uuid, so a copied row whose words differ from that row's reads as yours, can end your ruling a summary pairs it with and leaves the count at 0.
- A copied row can be held, and so read as your typing, by a row that is not the one it copies: the held check first takes a row in the transcript of the session the copy was copied from whose `uuid` key, nested ones included, names an id that a `uuid` or `messageUuid` key of the copy names, nested ones included, and whose line is the copy's apart from, at any depth, their `uuid`, `sessionId` and `parentUuid` keys whose value is `null` or a string with no backslash escape, and their `forkedFrom` keys whose value is an object with no object and no backslash escape inside it, and apart from, anywhere in the line, words included, a run of commas (with or without spaces between them, read as one) and a comma just inside a brace (with or without spaces between them), and it holds the copy when the session test reads that row as that session's own typing; it looks those ids up in the order of a hash. So a copy with a nested `uuid` key that names another row can be held by that row, with that row's words, though that row is neither the one the copy's own uuid names nor the message its `forkedFrom` names, and where two rows match, the hash order decides which one is read. No Claude Code row form with a nested `uuid` key is known.
- A row with no session id at all, which Claude Code is expected to write on every row (not yet checked on a real transcript), is read as yours too, so its words can show as your ruling in force and replace one, and a reply with no session id is read as this session's, so your answer after it is checked against its question.
- A reason you give when you reject a subagent's tool call is not counted, so a ruling you type only there is on no page and not counted unless a summary files it.
- A line of yours inside nested fences (a ```` fence around a ``` line) or after a fence opener with no closing fence reads as pasted, so a summary that files it covers your message: it is not counted, and its row shows `may be pasted or taken back` and replaces nothing.
- A row of yours written after the session's last reply and before the prompt a hook carries (a courtesy, then a second prompt with no reply between, or your row before an automatic compaction's boundary) is taken as that prompt, so that page rests on a check that did not read the prompt (Claude Code's order of rows and hooks is not yet checked on a real transcript).
- With many rulings the pages cannot be built within the hooks' 2 s (measured once: about 115 rulings of about 250 characters missed it at a load of about 8 on 14 cores, and 90 at a load of 55 to 88; 200 rulings of about 150 characters took about 3.8 to 4.3 s of processor time to render at a load of about 15 to 43), so only a notice line reaches the model in their place, with the counts of rulings in force it read, per session, and the `rulings pages` command, and the next compaction keeps the earlier words; but a summary made with the pages' words just before (when the render before it still reached the model, with fewer rulings or a quieter machine) may already have left out rulings an earlier summary holds, and those reach the model only if it runs that command (`rulings show` and `rulings pages` still print them).
- A start page 2 or 3 whose render misses its deadline shows only a notice line naming it (page 3's names the pages after it too), so its rulings reach the model in that turn only if it runs the `rulings pages` command the line names, else with your next prompt.
- After an automatic compaction inside a turn, the rulings on a page owed to your next prompt reach the model for the rest of that turn only through that command, which a line at the end of the last start page names with that page and its row count.
- After you rewind the conversation past a prompt that carried a rulings page, the turn you start there runs without that page's rulings, which go with your next prompts, one page each, once a turn's end has found your newest prompt and the row it names as its parent (in a large window, tens of MB of rows after that prompt or after its reply, a few turns later: until a turn's end finishes that search, the page counts as not delivered, so the compaction words stay the earlier ones, but it is not sent again yet); Claude Code is expected to keep the abandoned rows in the transcript and to name the row a rewind goes back to in the new row's `parentUuid`, not yet checked on a real transcript.
- After you rewind past a resume or fork start to a prompt before it (whether Claude Code lets a rewind reach past such a start is not yet checked on a real transcript), a notice line a start page printed still counts as given though its row is off the live branch, so a later prompt whose render misses its deadline prints no line, and each such turn runs with neither the pages nor a line naming them until a render lands (the pages are still owed, so the compaction words stay the earlier ones).
- Should Claude Code not write the rows as one chain, each naming the row before it in `parentUuid` (a hook's row beside that chain, or a row with no `parentUuid` among rows that have one; not yet checked on a real transcript), the pages read as not delivered: each goes with your next prompts, one page each, at most twice, and is then given up, so its rulings stay out of the model's context until the next compaction while a line on the page before it may still say it comes with the next prompt.
- A ruling you type after the last check can still meet the pages' words at the next compaction, so if that summary drops it no page names it or counts it: only `status` (its `unfiled` count) and the next compaction's words do, until a later summary files it.
- A one-line paste with none of the forms the check reads as pasted (English word lists and forms: other languages and unlisted forms are not recognised), no separator and no tail in parentheses still checks as yours, so its words can replace a ruling.
- Beyond three pages and the overflow page the pages only count rulings, with the command that prints them; a ruling past the budget whose words run over 300 characters (your whole message, for one filed as a cut), or whose message was not read back, is only counted, and so is a single ruling whose own words run longer than a page's room (about 9,270 characters), even when the other pages and the overflow page go unused.
- The page budget counts characters as code points, while Claude Code may count its limit on what a hook adds in UTF-16 units, where a character outside the Basic Multilingual Plane (most emoji) counts as two, so a page heavy in such characters can pass the 9,500 budget and still run past 10,000 units; if Claude Code counts that way, that page goes to the model as a file in its place (not yet checked against a real Claude Code).
- A mid-turn automatic compaction keeps the labelled pages until your next prompt, and a compaction path that does not run the PreCompact command would show pages one compaction behind under the current header.
- A fork whose transcript names no other session (no copied row with its id, no `forkedFrom`), as Claude Code's `--fork-session` copy is (checked on 2.1.334: every copied row carries the fork's own id, with no marker), shows only its own rulings: its parent's are only in its summary, which the earlier compaction words ask to hold every `U-` row in full, and its pages say so in one line.
- A fork imports its parent's documents whatever the chain behind that parent; when the forks behind it do not reach, within four sessions back, a session whose rows are its own (a fork further back whose parent is not known, a session there with no note and no transcript beside the fork's, or a longer chain), the fork gets the earlier compaction words and one line saying the rulings of a session further back are only in the summary.
- A copy whose rows mix the copy forms, with `forkedFrom` keys left from an older fork, names an older ancestor as its parent.
- A session whose rows predate the plugin's first record of it (the plugin installed or turned on mid-session, a session resumed from before it ran, its records lost) reads as a copy whose parent is not known: the earlier compaction words for the rest of that session, and one line on its pages.
- The fork's link and its import cut keep whole seconds, so a parent's document saved in the second the fork started may be imported or not.
- On the mod path, a fork whose page commands never ran (a failed start, and a failed page after its first compaction) reads no note, so its later compactions can get the pages' words.
- A `/clear` the plugin could not link at all (no record of the earlier session's end) shows no page.
- A dialog whose result comes after 256 later dialogs is forgotten, so its answers are not counted.
- A ruling never filed before its transcript is gone is lost, and counted.

Checked on Claude Code 2.1.334 in print mode: the `--fork-session` copy, and the mod path through a manual compaction, a resume and a fork. Not yet checked against a real Claude Code: the `/branch` copy, the reject-with-feedback text and the mod path in an interactive session.

#### Rulings pages: what they cost

The times and sizes below were each measured once, at the load and on the transcripts named; no test holds them, and a busier machine or a larger transcript can be slower.

- PostCompact's rulings work took about half a second on a 100 MB synthetic transcript at a load of about 5. On the plugin's longest chain (142.8 MB, 34 compactions, both hook orders and both compaction paths) it took 1.3 to 1.5 s at the median and 3.2 s at the 95th percentile at a load of 3.5 to 4.3, and 11 of the 34 compactions missed its 3-second deadline in each run and left the count stale (the next compaction then keeps the earlier words); at a load of about 14 rising to 34 it took 1.6 to 1.9 s at the median and 13 to 15 of the 34 missed it. A quiet machine was not measured. That deadline was a fixed 3 s, and that check then built its index twice; it now builds it once and gets 3 s plus 23 ms for each of your rulings in force at the last index (what one costs on a slow machine), at most 10 s and never past the hook's 15 s timeout less 1 s, so with many rulings it is no longer cut at 3 s; a check that still runs past its time misses as before.
- On that chain, at a load of about 14 rising to 34, the pages added about 27,100 to 31,000 characters of context per compaction at the median (55,600 at the 95th percentile) when SessionStart runs first, and about 18,600 to 19,100 (37,200 to 37,500) when PostCompact runs first.
- Disk: `/afk-compact:prune` does not remove a session's `rulings/` folder (ids, hashes and counts only).

## Troubleshooting

Find the line you see, then follow its fix. Each entry names the page that has the full detail. Start with `/afk-compact:status`: it prints the verdict, open alerts, and the rule or note behind most of the entries below.

### REFUSED: helper-runtime or no perl

**You see:** the hooks print nothing, and helper commands answer `REFUSED: helper-runtime`. Or a helper command prints a perl error.

- **Cause:** no usable perl: Alpine without `apk add perl`, a minimal Fedora image without perl, a perl older than 5.28, or one found but unable to start (a version manager's shim with no perl picked, or one that aborts on a missing library).
- **Fix:** install perl 5.28 or newer (`apk add perl` on Alpine, `dnf install perl-interpreter` on a minimal Fedora image). With a perl that cannot start, helper commands print its error instead; repair or remove that perl.
- **Meanwhile:** the mod still adds its instructions, but no summary or evidence copies are saved. `/afk-compact:handoff` prints the handoff into the chat, marked as not saved and not secret-scanned.

See [Requirements](#requirements) and [Limits](#limits).

### Write prompts for the plugin folders

**You see:** a permission prompt for each helper call, or for a write under `~/.local/state/afk-compact/`.

- **Helper calls, default permission mode:** each helper call prompts until you add the rule that `/afk-compact:status` prints, with the real folder, as `allow rule (default mode): Bash("<plugin folder>/scripts/afk-compact-store" wait *)`. The plugin folder name contains the version, so after an update the old rule stops matching. When your user or project settings still name an older folder, `/afk-compact:status` says so in a line `allow rule for an older plugin folder: <old folder>; current: <plugin folder>` and prints the new rule. It only reads your settings files; it never edits them.
- **Writes to the state folders, default permission mode:** a write to the new folders asks until you allow it. This allow rule in your user settings (`~/.claude/settings.json`, under `permissions.allow`) stops the prompt (measured): `Edit(~/.local/state/afk-compact/**)`. A `Write(…)` rule for the same folder does not match these writes. If you set `XDG_STATE_HOME`, name that folder instead.

See [Upgrading](#the-handoff-and-evidence-folders-moved-in-012).

### In git, not ignored

**You see:** `/afk-compact:status` lists a folder as `in git, not ignored`, and the plugin writes no handoffs, summary copies or logs.

- **Cause:** your home folder is a git work tree (a dotfiles repository), and a `.gitignore` that ignores only `.claude/` keeps the old folders out of git but not `~/.local/state/afk-compact/`. The plugin writes nothing in a folder git would show.
- **Fix:** add the line `/.local/state/afk-compact/` to `~/.gitignore`, or set `handoff_root` and `disposable_root` to folders outside any git work tree.

See [Upgrading](#the-handoff-and-evidence-folders-moved-in-012) and [What it writes](#what-it-writes-on-your-machine).

### Smoke check due

**You see:** after a Claude Code update, `/afk-compact:status` says a check is due and offers a command to run.

- **Fix:** type the command it prints, with the real folder: `! "<plugin folder>/scripts/afk-compact-store" smoke`.
- **If smoke says no type declarations were found:** type `/plugin-authoring` once in any session (it costs one model turn), then run smoke again while that session is open (or pass `--types FILE`).

See [The smoke check after a Claude Code update](#the-smoke-check-after-a-claude-code-update).

### Saved-word warnings

**You see:** `/afk-compact:status` or `settings show` warns about a saved value, and a behaviour you turned off runs again.

- **Cause:** releases before 0.1.6 saved other words than `true` and `false` for the on/off settings. The plugin still reads them as before, but Claude Code reads a saved value that is not on the setting's list as unset, so the hooks run the default.
- **Fix:** save `true` or `false` for the setting (`settings set` takes the old words too and saves `true` or `false`).

See [Settings](#settings).

### The version-mismatch line

**You see:** a line like `this session runs 0.1.2; sessions started since 2026-11-01 14:02 +0200 run 0.1.3: /reload-plugins`, in `/afk-compact:status`, in the resume block or in a handoff's report.

- **Cause:** you updated, or rolled back, and this session still runs the copy it loaded.
- **Fix:** run `/reload-plugins`, or start a new session.

See [When sessions run different versions](#when-sessions-run-different-versions).

### root-invalid

**You see:** `root: <key> refused (root-invalid)` in `/afk-compact:status`, and nothing written under that root.

- **Cause:** a root that is not an absolute path: a relative path, or a Windows drive path such as `C:\x` outside Git Bash's perl, which reads it as `/c/x`. An unset `log_dir` follows `handoff_root` and is refused with it; the logs then go to the default folder.
- **Fix:** set `handoff_root`, `log_dir` or `disposable_root` to an absolute path outside any git work tree.

See [What it writes](#what-it-writes-on-your-machine).

### pin-locked

**You see:** `REFUSED: pin-locked` when a session resumes a handoff, or `ADVISORY pin-locked <file>` when it writes one (the handoff itself is written).

- **Cause:** the plugin could not take the lock on this session's record of its handoff folder. Usually another helper call held it for a moment. When the message also has one of the four texts below about the lock file (`held by a native Windows helper`, `left by a native Windows helper`, `taken on a computer named`, `cannot be read and written`), the plugin does not take that lock over by itself: it cannot tell whether the holder still runs, or cannot read the file. If the same text comes again when you repeat the command, or with the session's next handoff, do what it says.
- **After `ADVISORY pin-locked`:** the handoff is saved. Do not publish it again (the plugin refuses that as `already-published`). Clear the lock as below if the message has one of those texts; this session's next handoff then writes the record.
- **After `REFUSED: pin-locked` and nothing more:** run the same command again. If it keeps coming back, check that the disk is not full and that your account may write in the folder of the handoffs.
- **`held by a native Windows helper, Windows pid <n>`:** look that pid up in Task Manager (the Details tab). If no helper of this plugin runs under it, delete the lock file, only that one, then run the refused command again.
- **`left by a native Windows helper and names no pid`:** there is nothing to look up. Close every session that uses this plugin, delete the lock file, then run the refused command again.
- **`taken on a computer named <name>`:** the computer's name in the lock is not the one it has now. If it is an old name of this computer, check that nothing runs under the pid in the message (`ps -p <pid>`; for a `Windows pid`, Task Manager) and delete the lock file. If it is another computer that shares the folder, delete the lock file only when no session there uses the folder. Then run the refused command again.
- **`cannot be read and written`:** give your account both permissions on the lock file (`chmod u+rw <lock file>`), or delete it when no session uses this plugin, then run the refused command again.

See [What it writes](#what-it-writes-on-your-machine).

### queue: degraded

**You see:** `queue: degraded (<reason>)` in `/afk-compact:status`, for example `queue: degraded (untagged)`, and no `Queued:` line in the handoff.

- **Cause:** `queue_cmd` is set, but the path is not an executable file, or a `list` reply is not one JSON object with `"schema": "queue-stub/v1"`. The plugin uses nothing from the reply.
- **Fix:** make your program keep the contract; the reason in the status line says which part fails. `queue_cmd` is read from your settings file only.

See [Connect your own question queue](#connect-your-own-question-queue).

### Hook errors on Windows

**You see:** a visible hook error at each plugin hook's event, on native Windows without Git for Windows.

- **Cause:** Claude Code runs hook commands in PowerShell, which cannot start the plugin's launcher. These errors do not block a tool call or a compaction, but compactions are not reliably shaped, no summary or evidence copies are saved, and the skills cannot call the helper.
- **Fix:** native Windows is not supported yet. Running Claude Code inside WSL 2 is the expected route until native support lands.

See [Platforms](#platforms).

### Plugin compactions off: window below the minimum

**You see:** `plugin compactions off: window <W> is below <N>, the smallest for these settings` in `/afk-compact:status`.

- **Cause:** Claude Code treats windows below 100,000 as 100,000, and the plugin's own compactions need a larger window. `/afk-compact:status` ends its `thresholds:` line with `min_window <N>`, the smallest window that turns plugin compactions on with your settings (`min_window 329000` with the defaults), or `min_window never` when `compact_soft_max_tokens` is set too low for any window (below 180,000).
- **What still runs:** native auto-compaction, shaping, copies and verdicts.
- **Fix:** none is needed when the window is meant to be small: only the plugin's own compactions are off on it. Otherwise compare `compact_target_tokens` and `compact_soft_max_tokens` with `min_window`; see [Settings](#settings).

### A verdict other than ok

**You see:** a toast, a fallback note in the resume block, or a verdict word other than `ok` in the log or in `/afk-compact:status`. Verdicts only inform: they add a fallback note, a toast, an escalation, or halt mode. They never block or rewrite a compaction.

| Verdict | Meaning |
|---|---|
| `ok` | The summary is complete and in handoff form. |
| `ok-trailer` | Complete and in handoff form, with text after the closing line, such as the notes Claude Code adds there. Counts as ok. |
| `native` | With `summary_form: native` or `native-plus`: Claude Code's own summary is not empty; its text stays in Claude Code's transcript and the plugin saves a pointer to it. Its form is not checked. It counts neither as ok nor as a failure. |
| `ok-unclosed` | A summary with every required section through its last one (Next steps) but no closing line. It counts as ok: no fallback note, and it never counts toward halt mode. |
| `truncated` | A summary cut off inside its body. |
| `unshaped` | The summary carries none of the plugin's marker: it is not in handoff form. |
| `scope-leak` | The summary is of the other scope: a main conversation's in a subagent compaction, or the reverse. |
| `stale` | The summary does not belong to the compaction the plugin recorded. |

See [The path of one compaction](#the-path-of-one-compaction).

### Filing a bug

Open an issue at https://github.com/RuslanTar/afk-compact/issues with what you saw and the plugin version (`/afk-compact:status` shows it); attach a report zip only if you want to share the logs. To make the zip, see [Sending a report](#sending-a-report).

## FAQ

Short answers, each with a link to the page that has the detail.

### Is this just a lower auto-compact threshold?

No. Claude Code's `/autocompact` can lower the point at which it compacts, but the compaction itself is still the plain one. The plugin changes what happens around a compaction:

- Every compaction, native auto-compaction and your own `/compact` included, gets the same handoff instructions. A note you type with `/compact` comes first and wins.
- Every summary is saved as a read-only copy and checked, and the next turn gets one resume block.
- On a large enough window the plugin can also compact at a clean turn end, before native auto-compaction cuts in mid-task.

See [How it works](#what-it-does) and [The path of one compaction](#the-path-of-one-compaction).

### Does it use more of my usage?

It can, in these ways, and each one has an off switch:

- **Earlier, more frequent compactions** on very large windows, because the plugin compacts at a target size. See `compact_target_tokens` in [Settings](#settings).
- **A handoff turn** before a planned compaction and in a last cycle: an extra turn on your model with the full context, which counts toward your usage. Turn it off with `precompact_turn` or `handoff_turn` set to `false`; see [Handoffs and resume](#the-handoff-turn-of-a-last-cycle).
- **Keep-warm requests** while your background jobs run. Set `keep_warm_hours` to `0` to turn it off; see [keep-warm](#keeping-the-cache-warm-while-jobs-run).
- **Plugin idle compaction** and the **idle handoff turn** when a session sits idle. Set `idle_compact` to `false` to turn plugin idle compaction off. By default the idle handoff turn also runs when a limit is at 90% or more. Set `idle_handoff_turn` to `false`, or `idle_handoff_near_limit` to `skip`, to keep it out; see [Idle compaction](#idle-compaction).

### Does it send data anywhere?

No. There are no network calls and no telemetry from the plugin. Logs are content-free and stay on your disk, and a report is a zip on your disk that you send yourself, or not. The model requests the plugin causes (a handoff turn, keep-warm, plugin idle compaction, the optional comparison trial) go through Claude Code to your usual model provider, like any other turn. See [Privacy](#privacy).

### Does it change or block native compaction?

It never edits a summary and never blocks a compaction. It adds its handoff instructions to the request, and afterwards it saves a copy and gives a verdict. A verdict only informs: it adds a fallback note, a toast, an escalation, or halt mode. Native auto-compaction stays the backstop. See [Design principles](#design-principles).

### Can the model change my settings?

Not the ones that matter. `/afk-compact:settings` changes the plugin's saved options only when you ask, shows the change and asks before it writes. The six consent keys (`repo_roots`, `relaunch_auto`, `relaunch_allow`, `unattended_prod_reads`, `restart_on_update` and `queue_cmd`) are read from your settings file only, and the plugin never sets or removes them, whoever runs its commands. See [Settings](#settings).

### What happens after /clear?

After `/clear` the plugin delivers no resume block, submits no prompt and runs no skill on its own; work resumes only when you ask for it. Background work keeps running. See [After /clear](#after-clear).

### Do I need the status line?

No. The status line shows the cache state, and `--note-usage` records the usage limits it shows; leave that out to keep the command read-only. The plugin works the same without a status line. See [The cache state in your status line](#the-cache-state-in-your-status-line).

## Design principles

The rules afk-compact holds itself to. Each one points to the page that states it in full.

### It never edits a summary or blocks a compaction

Claude Code's own summarizer writes every summary. The plugin adds instructions, saves a read-only copy and gives a verdict. A verdict only informs: it adds a fallback note, a toast, an escalation or halt mode, and never blocks or rewrites a compaction. Claude Code's own auto-compaction is never turned off; it stays the backstop. See [How it works](#the-path-of-one-compaction) and [Limits](#limits).

### Your instructions come first

The plugin uses Claude Code's own hooks. A note you type with `/compact` comes first and wins over its instructions, and your settings decide when it acts. See [How it works](#what-it-does).

### Local only

No telemetry, and no network connection of its own. The model requests it asks for (handoff turns, keep-warm, its own compactions) go through Claude Code and count toward your usage like any turn. A report is a zip on your disk that you send yourself, if you want to. See [Privacy](#privacy).

### It removes nothing on its own

No handoff, saved copy, evidence file or log is deleted by the plugin on its own. `/afk-compact:prune` lists old evidence and deletes it only after your yes. See [Pruning old evidence](#pruning-old-evidence).

### Your repository stays yours

The private store is never written inside a git work tree unless that path is git-ignored. In repo mode, which both your settings and the repository must turn on, the only write is a scanned export, and the plugin never stages, commits or pushes it. See [What it writes on your machine](#what-it-writes-on-your-machine) and [Handoffs in git](#handoffs-in-git-repo-mode).

### Outward steps need your words

- A lost background job starts again by itself only when it is read-only or on your allowlist; production writes and anything with outside effects always ask. See [Lost background jobs](#lost-background-jobs).
- An approval carries across a compaction only when your words are found in a message you typed and its targets still match. It lapses only for risky or production-affecting actions: deploys, production writes, force-pushes, branch, tag or recursive deletes and the branches you listed always ask again. See [Safety and approvals](#safety-and-approvals).
- The six settings that let the plugin act without asking are read from your own settings file only, and the plugin never changes them. See [Consent keys](#consent-keys).

### Every default is listed with its cost

Each setting is listed with its default, what it does and what it costs, and the settings that send model requests each have an off-switch. See [What the settings cost](#what-the-settings-cost).

### Numbers only with a method

These pages give no recall, retention, speed or cost-saving number. The benchmark method is fixed in advance ([bench/METHOD.md](https://github.com/RuslanTar/afk-compact/blob/main/bench/METHOD.md)). The one dollar figure, the cost of plugin idle compaction's own summary call, is a labelled estimate and is not set against a cost without the plugin. What has not been run live yet is listed in [Limits](#limits).

## License

Apache License 2.0. See [LICENSE](LICENSE) and [NOTICE](NOTICE).
