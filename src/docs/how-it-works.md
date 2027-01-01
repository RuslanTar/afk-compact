# How it works <!-- Source of docs/how-it-works.md and part of plugin/README.md. Compare only with Claude Code's own behaviour, never name another plugin or tool. No recall, retention, speed or cost-saving number until the benchmark publishes one. No user-local paths beyond the configurable defaults. Cross-page links: page.md#anchor. -->

## Terms

The names these pages use. Each links to the page that explains it in full.

| Term | Meaning |
|---|---|
| **Native auto-compaction** | Claude Code's own compaction when the context nears its limit. The plugin never turns it off; it is the backstop. |
| **Native idle compaction** | Claude Code's own idle compaction of a long conversation you stepped away from. See [Idle compaction](idle-compaction.md#idle-compaction). |
| **Plugin idle compaction** | {{plugin}}'s own idle compaction (`idle_compact`), where native idle compaction is off in your settings or did not run. See [Idle compaction](idle-compaction.md#idle-compaction). |
| **Idle handoff turn** | One turn the plugin gives the model to write a handoff before the cache of an idle session expires. It does not compact. See [Idle compaction](idle-compaction.md#idle-compaction). |
| **Plugin compaction** | A compaction the plugin starts itself: at a clean turn end once the context passes `compact_target_tokens` (the **planned compaction**), or one of its idle compactions. |
| **Mod** | The plugin's module that Claude Code loads. It adds the handoff instructions to each compaction, starts plugin compactions, and usually delivers the resume block. |
| **Hooks** | The plugin's classic command hooks (`PreCompact`, `PostCompact`, `SessionStart` and six more). They save the copies and take over when the mod's hook does not run. See [What it writes on your machine](files-and-storage.md#what-it-writes-on-your-machine). |
| **Helper** | One program in the plugin folder, `scripts/{{plugin}}-store`, that the hooks, the mod and the skills call. It needs perl 5.28 or newer. |
| **Handoff** | A note a fresh session can pick the work up from: your constraints in your words, approvals, decisions, work in flight, open questions and one exact next step (Step 1). Every compaction summary is asked for in this form, and `/{{plugin}}:handoff` writes one as a file. See [Handoffs and resume](handoffs-and-resume.md). |
| **Saved copy** | A read-only copy of one compaction summary, with the session, branch, commit, trigger and verdict, written once and never edited. |
| **Resume block** | The short block the first turn after a compaction gets: the saved copy's path, fresh git and background-work facts, and an unanswered question if there was one. |
| **Ledger** | Numbered lines that stay in every handoff unchanged (publish puts back the ones Claude does not rewrite), and that every summary is told to copy with the experimental `rulings_pages` setting off (with it on, see [Limits](limitations.md#rulings-pages-experimental)): `U-` your constraints and asks, `D-` decisions, `X-` rejected options. `B-` lines list the work in flight. See [Usage](usage.md). |
| **Verdict** | One word per compaction that says whether the summary came back complete and in handoff form: `ok`, `ok-trailer`, `ok-unclosed`, `truncated`, `unshaped`, `scope-leak` or `stale`; with `summary_form: native` or `native-plus`, `native`, which says only that there is a summary. |
| **Marker and sentinel** | A one-time marker at the top of the summary and an end line at its bottom. The verdict is read from them. |
| **Nudge** | One note added to a tool result in a long turn, past `compact_soft_max_tokens`, asking the model to reach a stopping point. See [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt). |
| **Last cycle** | A nudged cycle that is not followed by an automatic continue right away: halt mode, the hourly cap, or auto-continue off. With `handoff_turn` on, the model writes a handoff first. See [Handoffs and resume](handoffs-and-resume.md). |
| **Halt mode** | After two bad verdicts in a row, a compaction loop or the hourly cap: a pause with no auto-continue and no plugin compactions. It ends by itself, or at your next message. See [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt). |
| **Keep-warm** | While one of the session's own background jobs runs, a hidden one-word request about every 50 minutes keeps the one-hour prompt cache warm. See [Keeping the cache warm while jobs run](keep-warm.md#keeping-the-cache-warm-while-jobs-run). |
| **Consent key** | One of the six settings that let the plugin act without asking. They are read from your user settings file only. See [Consent keys](configuration.md#consent-keys). |
| **Protective list** | `prod_patterns`, `secret_extra_rules` and `protected_branches`: lists that can only make the plugin ask or withhold more. See [Protective lists](configuration.md#protective-lists). |
| **Explicit gate** | A deploy, a change to an environment, its secrets or production data, infrastructure, a force-push or a rewrite of published history, a branch, tag or recursive delete, or a push to a branch you listed in `protected_branches`. It always asks again after a compaction. See [Safety and approvals](safety-and-approvals.md). |
| **Repo mode** | An opt-in export of each published handoff into a repository, when both your settings and the repository agree. See [Handoffs in git](repo-mode.md#handoffs-in-git-repo-mode). |
| **Bucket** | The folder for one repository and one ticket or topic: `<repo>/<ticket-or-topic>` under the handoff folder. |
| **Evidence** | Copies of temp files a session cited, kept so a later session can still read them. Automatic copies go to dated folders under the disposable folder (`disposable_root`); a handoff's own go beside it. See [Pruning old evidence](files-and-storage.md#pruning-old-evidence). |

## What it does

- **Shapes every compaction.** Native auto-compaction, a manual `/compact` (your note comes first and wins), and compactions the plugin starts itself all get the same handoff instructions. Subagent compactions get a shorter subagent form.
- **Compacts at a clean turn end.** When the context passes a target size and a turn has ended normally, the plugin can compact before native auto-compaction cuts in mid-task. Past a higher soft maximum, it adds one checkpoint nudge to a tool result.
- **Keeps a copy of every summary.** Each copy is written once, read-only, with frontmatter taken from the plugin's own records (session, branch, commit, trigger, verdict, the plugin version and folder that saved it), never from the summary text.
- **Checks the result.** A one-time marker at the top of the summary and a sentinel at the end show whether the summary is complete and in handoff form. The result is one verdict per compaction.
- **Delivers the resume block once.** After a compaction, the next turn gets one short block: the saved copy's path, a fresh git and project-state measurement, and a fallback note when the summary is not in handoff form. When the last turn ended on a question you have not answered (in its text, or in a question dialog that timed out), the block quotes that question, so it is in front of you when you return. See [Handoffs and resume](handoffs-and-resume.md). <!-- 0.1.2 question carry: at most 240 characters on one line; a message of yours, or your answer in a question dialog, closes it -->
- **Copies evidence.** Temp files that the session cited are copied to a dated disposable folder, with caps and secret checks, so nothing the next window needs lives only in a temp folder.
- **Writes a handoff before a last compaction.** When a run does not go on right away (the hourly limit is reached, or auto-continue is off or halted), the plugin asks for one more turn that writes a handoff while the full context is still there. See [The handoff turn of a last cycle](handoffs-and-resume.md#the-handoff-turn-of-a-last-cycle). By default it does the same before each planned compaction; see [The handoff turn before a planned compaction](handoffs-and-resume.md#the-handoff-turn-before-a-planned-compaction).
- **Handles idle compactions.** With `"idleCompaction": false` in your Claude Code settings, the plugin compacts a long idle session itself (plugin idle compaction), about 54 minutes after its last request and before the prompt cache expires, so in sessions that read your `~/.claude/settings.json` idle compaction runs only where the plugin is enabled (terminal sessions; headless and Desktop: see [Limits](limitations.md#limits)). When Claude Code compacts an idle session itself (native idle compaction), the summary is shaped the same way. Either way the resume block is measured again when you come back. See [Idle compaction](idle-compaction.md#idle-compaction).
- **Re-checks lost background jobs.** A background shell that is gone after the session ended is re-checked from facts the plugin recorded. A read-only job, or one you allowlisted, may start again by itself; everything else asks. See [Lost background jobs](background-jobs.md#lost-background-jobs).
- **Exports to a repository, only if both sides agree.** The private store stays the default. A repository can also receive a portable copy of each published handoff. See [Handoffs in git](repo-mode.md#handoffs-in-git-repo-mode).
- **Watches, never acts.** A shadow watcher writes content-free rows for every compaction, nudge, continue and resume, and raises alerts in `/{{plugin}}:status`. The rows stay on your machine; `/{{plugin}}:report` bundles them into a zip that you can send yourself. See [Watcher](privacy-and-logs.md#watcher).

## The path of one compaction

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
5. **Copy and verdict.** The `PostCompact` hook saves the copy first; the mod saves it only if that did not happen. Both use the same file name, so there is one copy. The marker and sentinel give the verdict: `ok`, `ok-trailer`, `ok-unclosed`, `truncated`, `unshaped`, `scope-leak` or `stale`. `ok-unclosed` is a summary with every required section through its last one (Next steps) but no closing line. It counts as ok: no fallback note, and it never counts toward halt mode. The copy, the log and `/{{plugin}}:status` show the word. A summary cut off inside its body is still `truncated`.
6. **Resume.** The first channel that claims the compaction delivers the resume block: the mod's prompt context, the classic `SessionStart` hook, or the auto-continue text. After a compaction the plugin started itself, a turn that starts before the block is ready (a background job's result, say) waits for it, up to 7 seconds; past that, the next prompt carries it. A turn-end check at `Stop` saves anything both savers missed and logs what is still open.

## With Claude Code's own summary form

With `summary_form: native` (the default is `handoff`) the plugin sends nothing with a compaction request, whoever starts it: your own `/compact` with a note goes through as you typed it, and the plugin's planned and idle compactions ask for a plain one. What changes around it:

- **Copy.** The text of the summary is not saved, because it lists all your messages. Each compaction gets a pointer instead: a file with measured facts (time, trigger, length, checksum) and the path of Claude Code's transcript, which has the full summary until Claude Code deletes it (see [Pointers](files-and-storage.md#pointers-files-without-the-summary-text)). The plugin knows the form from the record it writes just before the compaction, not from a marker in the text. When a subagent compacts at the same time and the hook's data does not say whose summary it is, the plugin waits for proof at a turn's end instead of guessing.
- **Verdict.** `native` means that there is a summary and it is not empty. It does not mean checked: nothing in the text is read. Only two empty summaries in a row pause the plugin.
- **After the compaction** the model gets a short note of measured facts, at most 1,200 characters and without any instruction: that the compaction came in the middle of a turn, that the plugin's automation is paused, a merge or rebase in progress, background tasks still listed as running, a loop skill that is clearly live with the command that starts it again, a question of the last turn nobody answered, a handoff saved just before, and where earlier summaries are. What could not be measured, on a very busy machine say, is named in it, and measured again when the note is delivered. With nothing to say there is no note.
- **Continues** come as in the plugin's form (see [Nudge, auto-continue and halt](#nudge-auto-continue-and-halt)), with two differences. The plugin cannot read whether the work is finished, so a continue can also come when nothing is left to do; its text tells the model to stop in one line then. And after a turn that ended with a question to you none comes, because the plugin cannot see that another step could start. The text names the next step instead of Step 1 and says that it approves nothing.
- **What goes away:** the resume rules, the `Resumed · step 1` line, the `U-`, `D-` and `X-` lines, checked approvals after a compaction, the handoff turn before a planned compaction, and the away digest. `/{{plugin}}:handoff` and `/{{plugin}}:resume` work as before.

### The added instruction

`summary_form: native-plus` is `native` with one difference: the plugin adds this text to Claude Code's own request.

> Write every section above in full. Where an earlier summary in this conversation gives a decision, a rejected or failed option, or a user rule that still holds, carry it over together with its reason, and do the same for new ones. Never drop a reason to save space. Never replace an item with a pointer or a range of ids. Leave out what was replaced or is finished. A result that was found stays, with its cause, also when the question behind it is answered. In the list of user messages, quote only the messages sent since the last summary. From the older ones carry over only what still holds or is still open, each statement on its own line, in the user's words and with its reason. Where a quoted message says something that no longer holds, note that and what holds now on the same line.

- **When.** Every compaction of the main conversation without a note of yours: `/compact` alone, Claude Code's automatic and idle ones, one in the middle of a turn, and the plugin's own. When the hook's data does not say whose compaction it is and the plugin's module has a subagent's under way, nothing is added. Without the module (see [Terms](#terms)) only a subagent that the hook's data names is left out: another one's compaction can look like the main conversation's and gets the text too.
- **Your note.** When you type a note after `/compact`, the plugin adds nothing: the request is Claude Code's own with your note. In live tests the instruction kept reasons that a note had asked to leave out.
- **Who adds it.** The plugin's module adds it to a `/compact`, and the `PreCompact` hook to the other compactions. Claude Code writes what a hook prints during a `/compact` into the conversation, where the model would read the text again at every later turn. Without the module the hook adds it to a `/compact` too, and it stays there.
- **When the hook cannot run,** the compaction is a plain `native` one, never one in the plugin's form.
- **Your messages.** Claude Code asks for a list of all your messages, those of earlier summaries included, and then an old message can stand there as if it still held. With the added text the list quotes only your messages since the last summary. From older ones it keeps what still holds or is still open; the full wording stays in Claude Code's transcript.
- **What it does not promise.** It is a request to the model, which can still leave something out or keep a line that is out of date. The summaries can be longer.

Everything else on this page about `native` holds for `native-plus` too: the copy, the verdict `native`, the note of measured facts and what goes away.

## When the plugin acts beside Claude Code's compaction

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
- Claude Code compacts at about 967K tokens on models with a native 1M window ([Claude Code docs](https://code.claude.com/docs/en/model-config#default-auto-compact-thresholds)). The plugin keeps its own points below that; [How the thresholds are clamped](configuration.md#how-the-thresholds-are-clamped) has the rules.
- On windows under about 329K tokens with the defaults (200K models, for example), plugin compactions and the nudge are off. Claude Code compacts as usual, and the plugin still shapes, saves, checks and resumes each compaction it runs.

## The idle timeline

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
- The details, every skip rule and the cost are in [Idle compaction](idle-compaction.md#idle-compaction), [Keeping the cache warm while jobs run](keep-warm.md#keeping-the-cache-warm-while-jobs-run) and [Near a usage limit](usage-limits.md#near-a-usage-limit).

## Nudge, auto-continue and halt

- The nudge is added once per main turn, to a main-agent tool result, never to a subagent's or a denied call's.
- After a compaction that a nudge led to, and after every planned compaction, the plugin submits one short continue note, so the work goes on without you. The note also comes when a nudge announced a compaction that then does not come, or when Claude Code itself compacted in the middle of the nudged turn. It sends none when the turn did not end normally, when the summary says the work is finished, when the turn ended with a question to you and no other step can start (a checkpoint block in the same answer whose Step 1 can start counts more than the question), when you typed or a turn ran meanwhile, after `/clear`, or when the hourly cap is used up. A message you type into the running turn takes back what that turn was told: a continue follows only if the turn's answer has the checkpoint block the nudge asks for and its Step 1 is work that can start. Nor does one follow a turn of your own prompt that made no tool call and gives no such block. A full context is still compacted. Whether you asked to stop is for the model to judge, which has your message or its summary in view: every continue tells it to end the turn in one line if you did, and to follow your message first if you wrote during the last turn. An automatic prompt that the model answers without a tool call, a continue or the request for a handoff, is the last one: no other continue and no handoff turn follows by itself, also not when the session is idle, and a pause does not resume. Only a background result that came into such a handoff turn still brings one continue. The note says that an open question or approval blocks only the steps that depend on it, and that a recorded approval covers only the action and the targets it names. When nothing can start, the session says in one short line whether the work waits for a job or for you; a continue's turn with at most three tool calls gets no nudge and starts no compaction, also not when idle, so it brings no second continue. A question dialog you answered does not count as a question to you; one still open when the turn ends, or one that closed unanswered (it timed out while you were away, or you dismissed it), does, here and for the handoff turn and restart below.
- Two non-ok verdicts in a row, a compaction loop, or the hourly cap put the session in **halt mode**: no auto-continue, no plugin compactions, and the nudge says the work does not go on right after the turn, and that the plugin compacts afterwards only after a cap or auto-continue-off halt. If your message ends the pause, or the hour has room again, before that turn ends, the session goes on as after any other nudge.
- **Halt mode ends by itself**, whatever started it, and one line in the conversation says when (`/{{plugin}}:status` shows it too): after 15 minutes, the next time after 1 hour, then after 4 hours, and never before the hourly cap has room. That is at most three times in 24 hours for a session. After that the line says so, and the pause lasts until your next message. What led to the pause still counts after it: one more failed summary, or one more refill, starts the next one. It does not end by itself with `triggers: false`, with `max_auto_continues_per_hour` at `0`, or in headless sessions. Nor does a pause that begins after a turn you stopped (one that no continue follows, as above), unless a handoff turn then notes a background result: that is work left to do, so the pause ends at its time.
- **Before every continue** the plugin checks that it is still the same conversation, that you have not written or pressed Esc since, that you are not leaving it (`/clear`, `/resume`, `/branch`, `/logout`, `/exit`), that no turn runs, that no question or permission dialog it knows of is open, and that the prompt box is empty. Text in the box or an open dialog makes the continue wait.
- **One place goes on.** With one session open in two places, only the place you used last goes on by itself: where you last wrote, pressed Esc, answered a dialog or opened the session. Opening it elsewhere while a turn runs in the first place, or while an open menu there holds a handoff turn's prompt, changes nothing yet: that turn ends there and its continue comes there, until you write, press Esc or answer a dialog in the new place. The other one sends nothing and compacts nothing for the plugin, and it does not take over when the first one closes; open the session again for that. A continue or pause that waits moves along when you open the session elsewhere. A message or Esc in either place ends what waits, and so does a dialog you answer in the other place, but for a pause. While a turn of yours, a dialog or text in the prompt box is open in one place, nothing goes out in the other.
- **One record per session** in the log folder holds the pause, the continue that waits and what was sent, for every place the session is open in. What waits outlasts a plugin reload. A continue is recorded before its compaction starts, so it also comes when the plugin reloads or Claude Code ends during the compaction: at the latest about ten minutes after the compaction began, or once you open the session again. What is more than an hour late when a new process opens the session is dropped; for a pause, one line says so. When the record cannot be read, it is set aside as `auto.json.bad` and a new one begins: at most one continue may come once an hour is over, a new pause lasts a day, and `/{{plugin}}:status` shows the hour's count as `unknown` until then.
- **Each continue goes to Claude Code once**, and so does each handoff turn's prompt, which does not count toward the hour. When it is unclear whether one went in, for example after an error or a reload at that moment, the plugin looks for it in the transcript. If it is not there, the plugin sends nothing more by itself while that Claude Code process runs, since Claude Code may still hold the prompt. Your next message ends the wait. Once the process has ended and you open the session again, one new try follows, inside the day's three. A continue that Claude Code refused gets one more try too. What these checks cannot cover is under [Automatic continues](limitations.md#automatic-continues).
- **What this limits:** when every turn fills the context again or every summary fails, a session you leave alone got at most 8 continues in 24 hours in our simulated runs, with the default settings. Work that keeps reaching the hourly cap got at most 24, because the day's three resumes are then used up. Work that stays within the cap goes on all day: 6 an hour is up to 144 a day.
- Your next message ends halt mode at once, and the pending resume with it: one you type, or send yourself from another client or through the SDK. `/clear`, leaving the session, or Esc in a turn drops the pending resume too; after Esc the pause lasts until you write. A background job's or agent's result, a scheduled prompt or another plugin's prompt does not clear it. Native auto-compaction is never touched. A cycle that does not auto-continue also gets a handoff turn; see [Handoffs and resume](handoffs-and-resume.md).
