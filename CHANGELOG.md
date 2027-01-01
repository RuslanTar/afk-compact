# Changelog

All notable changes to afk-compact are listed here, newest first.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/2.0.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). A breaking change is one a user must act on after upgrading: a setting, a slash command or its flags, a command pasted into a status line, or the minimum Claude Code version. While the version is 0.x a minor or patch release may contain one; each is marked **Breaking:**.

## [Unreleased]

## [0.1.29] - 2027-01-01

afk-compact 0.1.29 lets Claude write only what is new or changed in a handoff; the plugin puts your other rules, requests and decisions back word for word. A permission that was used, denied or replaced by a newer rule no longer becomes usable again in a later handoff. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.358.

### Changed

- Claude now writes much less for each handoff in a long session: only the constraints, requests and decisions that are new or changed. The plugin puts the unchanged ones back word for word, so the saved handoff is as complete, and as long, as before.
- When a newer rule of yours replaces an older one, the handoff now keeps your older words beside the note that it was replaced. Before, they could disappear when only a part of the rule had changed.
- When Claude shortens a line about a rule, request or decision to a note such as "done", the plugin adds your own words or the decision's text back to that line.
- A note about several lines at once, such as "D-1, D-2: unchanged", replaces none of them. It stays until Claude writes each of those lines anew.
- After a handoff is saved, the plugin names the decisions and rules that were replaced or reworded, any approval that was left out, and the lines it could not take over, so nothing leaves the list without a word.
- With the default `summary_form`, when a rule or request of yours stands only in the summary of a compaction, and not in the handoff, the plugin now tells Claude before it writes, so that Claude can add it, and names it if it was left out.
- With the experimental `summary_form: native-plus`, a summary now quotes only your messages since the last one and keeps from older ones what still holds, so fewer replaced statements pile up in a long session. Results the session found stay, with their cause.

### Fixed

- A permission that was used, denied or replaced by a newer rule of yours no longer becomes usable again when a later handoff lists it once more, in other words or under another number. The plugin asks you, also after a second yes in the same words.
- A rule of yours that holds a password or a private path no longer keeps the next handoff from being saved. Claude is asked once to write it without that; if it does not, the handoff says that the rule is withheld and where the old text is, and Claude tells you.
- A handoff no longer loses a further sentence of yours in a request when the request's status changes.
- When the previous handoff file was cut off, Claude is now told so, and where the missing lines stand.
- A handoff under a new topic name no longer starts without your earlier rules and decisions: it goes on from the session's last handoff in the other folder. Tell Claude that it is separate work to start without them.
- A request that you replaced with a newer one is no longer listed as open.
- When Claude leaves out an approval that could still be used, the plugin says so before the handoff is saved, so that Claude can add it. Before, nothing was said and the next session asked you again.
- A handoff keeps its earlier rules and decisions also when the previous handoff file was deleted or edited, or another handoff of the same session was saved, while the new one was being written.
- A rule or decision no longer drops out of the handoff because a new line mentions its number.
- A note that a newer rule replaced an older one, such as a permission to push, now stays in the handoff as long as the older rule does.

## [0.1.28] - 2027-01-01

afk-compact 0.1.28 judges the notes a summary adds to your approvals more exactly: a plain remark no longer makes an approval ask again, and one that says your yes is still missing does. With several accounts in use, a usage limit of one no longer stops keep-warm and the idle turns in sessions of another, and the first turn after a plugin update no longer ends late. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.358.

### Fixed

- An approval no longer asks again only because the summary notes that you were asked or have answered ("given in chat", "asked before the compaction"). A note that your yes is still missing ("not answered yet", "to be asked", "ask the user first") now does ask.
- An approval whose summary line says that another ruling of yours forbids, holds, ended or replaced it ("U-4 forbids it for now", "ended by U-7") now asks again; it could stay valid with a note. A plain reference such as "see also U-3" does not ask, and "only as in U-4" is shown.
- A condition with a fallback, such as "once CI is green, else ask", is now shown whole beside the approval. It was cut in two, and the "else ask" read like a separate order to ask you. The approval stays valid and you are asked only when the condition is not met.
- A condition that the summary writes with a colon, a comma, a dash or brackets ("once: CI is green", "not before (CI is green)") is now shown whole. Only "CI is green" was shown, which read like a fact. When its rest says that a yes is still needed, the approval asks again.
- The first turn after a plugin update no longer ends late: the plugin read the alerts of every earlier session again, a second or two with a few hundred sessions. It now does so only when an update changes how alerts are judged, and once after an update from 0.1.25 or older.
- With the experimental `rulings_pages` setting left at its default (off), sending a prompt and starting a session no longer start the plugin's helper only to find it off. That saves about 40 ms per prompt.
- The cache meter in the status line now shows `compacted` after every compaction the plugin recorded. It stayed at `cold miss` when the last keep-warm request before the compaction had missed the cache, though the context was nearly empty by then.
- With sessions spread over several accounts, for example by a proxy, a limit of another account no longer stops keep-warm, plugin idle compaction or the idle handoff turn. One session at 99% of its five-hour limit could let sessions of another account go cold.
- When your account is at its five-hour or seven-day limit and another account in use does not report that limit and has room, these now run too, since the next request may go there. They still stop when no account in use has room for that limit, and at your own spend limit.
- When the saved copies of two or more compactions arrived late, only the first of their alerts was closed at the end of a turn, and the plugin's other checks of that turn were lost. All of them are now closed at once, also when the session ends.
- On a computer whose name has letters outside ASCII, a lock left by a crashed helper is now taken over; it stayed held until you deleted the file.
- On Linux, two sessions that run under different languages no longer take each other's running process as ended.
- A lock whose folder is cleaned up at the same moment is now made again instead of failing.
- On a file system without file locks (`flock`), two helpers that take a lock at the same moment now almost never both get it.

## [0.1.27] - 2026-12-31

afk-compact 0.1.27 keeps your approval of an ordinary push or merge valid after a compaction, so a session no longer asks for it twice; risky steps still ask again. The reports after a handoff and a resume are shorter, and long sessions with many background tasks no longer wait seconds at the end of a turn. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.358.

### Changed

- An approval you gave for an ordinary push or merge now stays valid after a compaction or a resume, for `main` too, in whatever words the summary recorded it. It covers what you were asked or wrote, with its conditions; a condition or note it adds is shown, a hold asks.
- A short answer of yours, such as "yes" or "109: approved", now carries an ordinary action over a compaction when it answers a message that asks for that act, in whatever words. Deploys, production writes, force-pushes, deletes and history rewrites still ask again then.
- For `main` and the other built-in protected names the plugin reads your whole message and the option you picked with its description. They must hold the request or a clear yes; a refusal, a time, a condition the record lacks or another topic asks again.
- Approvals to merge a merge request into `main` can ask again where 0.1.26 carried them, by the same rule: "merge !41 when the pipeline is green" recorded without the condition, "run the tests and merge !41", a yes to another question, or a message with other instructions in it.
- For those names your newest word counts after a compaction: a yes is used once, and a "no" right after it, a "wait" or "hold the push until Friday" asks again. Other later words about the push are shown beside the approval. A push that itself deploys asks again.
- An approval to push, tag and release stays valid when it names the branch and the tag, or the pattern `vX.Y.Z`.
- A force-push, `git filter-repo` or `git filter-branch`, a branch or tag delete and a recursive delete now ask again on any branch after a compaction or a resume when they are recorded as a command, as deploys and production writes do.
- To be asked before every push or merge to a branch, `main` included, list it in `protected_branches`. A merge request into a listed branch now asks again too, also when only your words or Claude's question name that branch.
- After a compaction or a resume every approval that has to be asked again now says so in plain words, and the branches in `protected_branches` are named as ones to ask for even when you approved. An approval line that cannot be read is always listed.
- The report after a handoff is short now: the resume line, the next step, what stops when Claude Code exits, and what is needed from you. The rest is in the handoff file.
- The reports after a handoff and of `/afk-compact:resume` now ask Claude to leave out lines that have nothing to say.

### Fixed

- In long sessions with many background tasks the end of every turn, and of every subagent, could wait several seconds for the plugin. It now reads its list of background jobs once instead of once per task, which takes milliseconds.

## [0.1.26] - 2026-12-30

afk-compact 0.1.26 lets a session go on by itself after a planned compaction or a pause; until now it stopped until you wrote something. An experimental setting, off by default, keeps Claude Code's own form for compaction summaries. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.358.

### Added

- A new experimental setting, `summary_form`. With `native` the plugin adds nothing to any compaction request, so the summary is Claude Code's own, and the model then gets a short note of measured facts or none. The default, `handoff`, works as before.
- `summary_form` also takes `native-plus`: as `native`, plus one short instruction to write every section in full and keep decisions and your rules with their reasons. Beside a note after `/compact` it is left out. Without the plugin's module a subagent can get it too.
- With `summary_form: native` or `native-plus` the plugin saves no summary text, only a pointer: time, trigger, length, checksum and the path of Claude Code's transcript. When Claude Code deletes that transcript, the summary is gone.

### Changed

- After every planned compaction the session now goes on by itself with one automatic continue; it stopped until you wrote something. None is sent when the work is done, when only your answer is missing, or after you wrote. Each counts toward `max_auto_continues_per_hour`.
- A pause after the hourly limit of continues, two failed summaries or a compaction loop now ends by itself after 15 minutes, 1 hour or 4 hours, at most three times in 24 hours in all; it stayed on until your next message.
- An automatic continue now waits while the prompt box holds text or a question or permission dialog is open, and is dropped once you write, press Esc or leave with `/clear`. With one session open in two places, only the place you used last goes on by itself.
- Opening the session in a second place while a turn runs in the first, or while a menu there holds a handoff prompt, now leaves that turn and its continue there.
- A message you type into a running turn now decides whether the work goes on: a continue follows only when that turn's answer has the checkpoint block with a step that can start.
- No automatic continue follows a turn that your prompt started and that made no tool call, such as an answer to "stop", unless its answer has that checkpoint block.
- Every automatic continue now tells the model to stop in one line if your latest message asked it to stop or to wait, and to follow your message first if you wrote during the last turn.
- An automatic prompt that the model answers without a tool call, a continue or the request for a handoff, is now the last one: no continue, resume or handoff turn follows by itself, unless a background result came in.
- A checkpoint block with a step that can start now counts more than a question behind it.
- A waiting continue or pause now outlasts a plugin reload, and the continue after a planned compaction also comes when the plugin reloads or Claude Code ends during it.
- No automatic continue or handoff prompt is sent twice. When it is unclear whether one went in, the work waits for you or for the end of that Claude Code process.
- Compaction summaries now ask what each open step waits for: a job, you, or nothing (`waits: none`). A question to you no longer stops the other steps.
- With a question to you open, only fixed forms of the summary hold a step back: `waits: you` or `waits: job`, `ask user:` at its start, the `Gate:` line, a blocked status that names it, or a first verb that acts on others, such as `push`. Any other step goes on.
- Such a first verb holds nothing when the step names an approval (`under U-2`) that the summary lists as standing or not yet used.
- A continue that did almost no work, at most three tool calls, no longer leads to a nudge or another compaction of the plugin's.
- One line in the conversation now says why automatic work paused and when it resumes, and `/afk-compact:status` shows the time too. The toast after a handoff only says where the handoff was saved.
- A summary that comes back without the plugin's marker is no longer saved as text, because it can list all your messages; you get a pointer to Claude Code's transcript instead. Copies already saved stay as they are.
- `/afk-compact:status` and `/afk-compact:resume` name pointers and the transcript that has the full summary, and the line after a compaction says `pointer saved`.
- On context windows between about 329K and 750K the planned compaction and the nudge now come later: 100,000 and 52,000 tokens below Claude Code's own compaction point, at most at your settings. On a 400K window that is 267K and 315K. Smaller windows still get neither.
- A `compact_soft_max_tokens` you set below `compact_target_tokens` now makes the plugin compact at that size; before, it compacted at two thirds of it. With 300,000 on a 1M window that is 300K instead of 200K. Otherwise the setting no longer moves the planned compaction.
- A `compact_soft_max_tokens` of 600,000, the default, counts as not set, also when you typed it: it does not hold back a higher `compact_target_tokens`. Set 599,999 for that.
- A `compact_target_tokens` above 400,000 now takes effect on large windows: 600,000 on a 1M window compacts at 600K. Before, it was held at two thirds of the nudge point, 400K with the defaults.
- With a `compact_soft_max_tokens` at or below the target, a turn that got the nudge is compacted without the extra handoff turn of `precompact_turn`.
- When the planned compaction comes before the size you set, `/afk-compact:status` now says why and which context window gives your setting.

### Fixed

- Sessions no longer ask you to write something only to make the work go on, for example as a blocker in a handoff report. They ask only for what the work needs from you.
- When the compaction after a handoff turn fails, or Claude Code compacts during that turn, the session now goes on with the work; it stopped until your next message.
- When Claude Code compacts by itself in the middle of a turn that was told the work goes on, the session now goes on after that turn; it stopped until your next message.
- A background result that arrives during a handoff turn is now acted on by the next automatic continue; it was only noted in the handoff.
- A closing question in bold, quotes or brackets, or with options after it, as a list or as `**Yes** or **No**`, now counts as a question to you, so the plugin does not go on over it.
- A pause for bad summaries or a loop no longer carries over into the new conversation after `/clear`.
- `/clear` right after a compaction no longer brings the line about that compaction, or a false `copy NOT saved`, into the new conversation.
- The plugin now reads the context window again after a compaction, a model change or `/autocompact`, and when Claude Code reports another one; it went by the window at its start for the whole session.
- Where Claude Code does not report its compaction window, the plugin now also follows the size that `/autocompact` saved for the current model; it saw only the setting for all models.
- `/afk-compact:status` no longer says `triggers: off` after you turned `triggers` on again in the same session.
- The smallest window that `/afk-compact:status` names now goes by the compaction point Claude Code reports; it could say that a window of 400,000 is below 329,000.
- With `handoff_turn` off, the settings list and the report now mark a compaction target or nudge point that a `native_window_tokens` between 313,000 and 329,000 holds back.
- After you delete a saved copy, a later summary that repeats its marker no longer stays as raw text in the plugin's `pending` folder; it is saved as a pointer.
- When the main session and a subagent compact at the same time and one summary has no marker, the other's own summary is no longer marked `stale` and filed under `unattributed/`. Each summary keeps its own file.
- A `compact_target_tokens` below 120,000 no longer turns the planned compaction off: it counts as 120,000, which is now the minimum the setting names. When `compact_soft_max_tokens` is too low, `/afk-compact:status` names the smallest value that works.
- The alert about fabricated check times no longer reports a time that the plugin's helper printed in the session, also when the summary leaves out the date or the zone. Any other time still raises it.
- A check mark with no time in it, as in `[verified by hand]`, no longer counts as a fabricated check time. The report counts such marks on a line of their own.

## [0.1.25] - 2026-12-28

afk-compact 0.1.25 no longer takes a complete summary for a cut-off one on newer Claude Code versions, which could pause auto-continue and the plugin's own compactions. Its file locks and the time limits of the commands it runs are also more reliable. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.357.

### Changed

- When a session cannot resume or record a handoff because of a lock that the plugin never takes over by itself, the `pin-locked` message now names the lock file, what is known of its holder (nothing, when the file cannot be read) and what to do.
- The plugin no longer takes over a lock whose record shows that a native Windows helper wrote it, except one written in the instant before the plugin's own write. No released version has such a helper yet; this lets both run side by side during an update.

### Fixed

- On Claude Code 2.1.346 and later, complete summaries often read `truncated`, and two in a row paused auto-continue and plugin compactions. A summary now counts as complete at its own closing line. In rare cases, one that quotes that line and is then cut short also reads complete.
- A session that such a misread summary had paused resumes auto-continue and plugin compactions when the new version loads, if the copy saved at that compaction read as complete. Otherwise your next message ends the pause, as before.
- Text that the model writes after the end of its summary is no longer dropped without notice: the raw summary is kept, redacted, and `/afk-compact:status` lists it.
- A correctly saved copy no longer raises a `copy-mismatch` notice when the model added text after the summary's closing line.
- A lock file that cannot be read now counts as held; it counted as free.
- The plugin no longer changes a shared file when it cannot write its lock record first, as on a full disk; it went on without a working lock.
- Two calls can no longer work under the same lock when its file is removed while the first one takes it.
- `reconcile` now ends with an error when it cannot write its lock record, as on a full disk; it reported zero counts.
- `watch prune` now keeps all watcher files of a session while one of its lock files is in use; it could delete a lock that another process held.
- The time limit of a command that the plugin runs now also covers a command that closes its output and runs on, or that does not read its input; the plugin waited for it without a limit.
- When the plugin stops a command at its time limit, processes that the command started and that ignore the stop signal are now killed too, also when the command itself ends first.
- The 0.3 seconds between the stop signal and the forced kill are now measured by the clock, so many short delays on a busy machine no longer add up to 1.5 seconds. One long delay can still stretch them.

## [0.1.24] - 2026-12-23

afk-compact 0.1.24 fixes the smoke check, which always failed on newer Claude Code versions, and corrects several pages about what has been tested. Requires Claude Code 2.1.287 or newer; tested against 2.1.357.

### Fixed

- On Claude Code 2.1.333 and later smoke always failed, so `/afk-compact:status` kept asking you to run it after an update. Its string and type checks now pass there; a string that only appears more or less often no longer fails, one that is gone does.
- The `afk-compact-claude` launcher knows Claude Code's new `--allow-account-switch` flag and names it when it starts Claude Code without restart on update. The restart page now lists every flag that has this effect.
- The comparison page no longer says that plugin idle compaction and the handoff turn before a planned compaction have not run live.
- The benchmark page now says that a first collection was set aside and its results are not used, that there are no results yet, and that the plugin version under test is 0.1.23.
- The installation, compatibility and limits pages now say what was checked in Cowork, that the tests have passed on Ubuntu, and which versions have had no daily use.
- The 0.1.22 notes now say that restart on update does not restart any session in that version.

## [0.1.23] - 2026-12-15

afk-compact 0.1.23 brings the experimental `rulings_pages` setting, still off by default, the fixes of its later review rounds: with it on, a page counts as delivered only when its own row reaches the model, a `/clear` count and `rulings show` read every input of yours again or say they could not, and a fork reads its parent from its own copy. With it off, the hook output, the compaction instructions and the resume block are those of 0.1.22. Requires Claude Code 2.1.287 or newer; tested against 2.1.340.

### Changed

- With `rulings_pages` on, the compaction instructions leave your rulings to the pages only once every input of yours is filed and the session's last render of the pages since its newest compaction reached the model; a late render or pages still owed keep the earlier words.
- The limits page now says what `rulings_pages` is designed to do, as an intent and not a guarantee, and lists in one section every form found so far that can lose, hide or delay a ruling with it on, and what the pages cost.

### Fixed

- With `rulings_pages` on, after a `/clear` the plugin links, the count of the earlier session's rulings on every page now rests on a check that read every input of yours there, run again when it missed one; it was taken once at the first page. A check that cannot finish says so.
- `rulings show` now runs that check too, within a session as well, or says that its check is older than an input or that a checked session's transcript cannot be found; it printed the last check's outcome.
- With `rulings_pages` on, past the page budget a ruling of yours that a summary filed as a cut of your message shows your whole message, or is only counted when it runs over 300 characters or was not read back, so a `don't`, a condition or a question frame no longer drops out.
- With `rulings_pages` on, a ruling whose words a later row of yours repeats with a question, a dialog pick or the take-back note keeps its own row: a row shows by id beside another only when both rows' checked facts are the same both ways.
- With `rulings_pages` on, a compaction whose SessionStart ran with the setting off, after its PreCompact ran with it on, now owes its pages to your next prompt that runs with the setting on, unless a later compaction's pages come first; none were owed.
- With `rulings_pages` on, a page counts as delivered only when its own hook row, holding the whole page, lies on the transcript's live branch, so a page a rewind left behind, or one whose text another row only repeats, now goes again with your next prompts.
- With `rulings_pages` on, a page whose render misses its 2 s deadline shows a notice line with the counts it read and the `rulings pages` command, and the last start page names a page still owed to your next prompt; neither was named.
- With `rulings_pages` on, an order you type in a question form (`…, ok?`, `Could you … from now on?`) that a summary files whole stays a ruling in force, with the note `typed as a question` when your message holds a question mark.
- With `rulings_pages` on, a ruling a summary filed in another letter case, quote style or spacing, or without its end marks, now shows your words as you typed them, emphasis and code marks aside.
- With `rulings_pages` on, a ruling's `said` time moves only to a later typing of its words right after a turn of courtesy or assent alone; after any other turn, a dialog pick or a rejection's reason it stays, with `typed again <time>` beside it.
- With `rulings_pages` on, a fork's parent is now the session whose transcript beside the fork's holds its copy, not the session of the last copied row, and rows copied under another session's id or with a `forkedFrom` count as your typing only when that transcript holds them.
- With `rulings_pages` on, a fork made between its parent's compaction and the Stop that saves that compaction's copy keeps the parent's rulings of that copy until the parent has compacted eight more times; they dropped out once the copy was saved.
- With `rulings_pages` on, a fork whose copied history holds a compaction summary that no saved copy holds names those rulings in one line and keeps the earlier compaction words; it showed nothing of them.
- With `rulings_pages` on, a summary's `Superseded:` pair now ends a ruling filed as yours only when the check found its successor as your typing, and a status word such as `done` ends none, unless the row stands behind a `[from …]` tag the check did not find.
- With `rulings_pages` on, a row a summary files with words found only in another session's live row (a relay or a teammate) reads as that session's line, not checked, and replaces nothing.
- With `rulings_pages` on, a rulings check run inside another's time limit no longer lets the outer one run past its limit, or cuts its own cleanup short.

## [0.1.22] - 2026-12-10

afk-compact 0.1.22 prepares restart on update, which does not restart any session in this version yet: `--launch-model-request` no longer makes it skip a background session, and it knows Claude Code 2.1.336 and 2.1.337. With `rulings_pages` on, the rulings check after a compaction gets a time budget that grows with the rulings in force. Requires Claude Code 2.1.287 or newer; tested against 2.1.340.

### Changed

- A background session started with `--launch-model-request` no longer counts as one to skip on a Claude Code version the plugin has not checked yet: losing that flag only changes which model the session picks, never what it may do. No session is restarted in this version yet.
- Claude Code 2.1.333 and later add `--launch-model-request` to a background session's flags by themselves when its model is set, so that flag alone no longer keeps most background sessions from a restart.
- Restart on update has checked that Claude Code 2.1.336 and 2.1.337 apply again the same launch flags as 2.1.333 to 2.1.335, so a restart onto them no longer skips a background session started with a tool, permission or settings flag.
- Claude Code 2.1.339 and later native-compiled versions cannot be checked: a background session started with a flag outside the list the restart page gives for unchecked versions (model, effort, name, session id, bypass and others) is not restarted onto them.

### Fixed

- With `rulings_pages` on, the rulings check after a compaction gets 3 s plus 23 ms for each ruling in force at the last check, at most 10 s and never past that hook's 15 s time limit, instead of a fixed 3 s that a session with many rulings ran out of.
- With `rulings_pages` on, a later message of yours that holds a ruling's words inside a longer sentence now counts at the next check: the saved index of your rulings was reused when only that typing's time had changed.
- The check behind the Claude Code versions restart on update counts as checked reads a call of their index reader as a plain index only when nothing around it can change that call's meaning, so a version that wrapped or shadowed it is never counted.
- The restart on update page now names every flag a restart onto a Claude Code version not yet checked tolerates, the session selection, model short form, display and `--reply-on-resume` flags among them.
- The `afk-compact-claude` launcher passes Claude Code 2.1.337's new `accept-program` command straight through to Claude Code, as it does Claude Code's other commands.
- The installation page names the Claude Code version the newest release was tested against; it still named 2.1.325.

## [0.1.21] - 2026-12-09

afk-compact 0.1.21 fixes the rulings check after a compaction, which with many rulings in force could miss its time budget, and checks restart on update against the launch flags of Claude Code 2.1.333 to 2.1.335. Requires Claude Code 2.1.287 or newer; tested against 2.1.335.

### Changed

- Restart on update has checked which launch flags Claude Code 2.1.333 to 2.1.335 apply again when they restart a background session, so in `shadow` a session started with a tool, permission or settings flag no longer reads as one a restart onto them would skip.

### Fixed

- The limits page, the setting's text and the 0.1.20 notes now name two more ways `rulings_pages` can cut or hide a ruling: past the page budget, a ruling filed as a cut of your sentence shows that cut, and a `/clear` count line is kept from the new session's first page.
- With `rulings_pages` on, the rulings check after a compaction builds its index of your rulings once, not twice, so with many rulings in force it no longer misses its time budget and skips its health row.

## [0.1.20] - 2026-12-02

afk-compact 0.1.20 adds rulings pages, an experimental setting that is off by default: turned on, it shows the model your rulings after each compaction, a resume or a fork, and it can still lose a ruling in the forms listed below. Only your own typing now gives an approval. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Added

- After each compaction, and on a resume or in a fork within the limits below, the model gets your rulings in force in this session, rendered by code: up to 3 pages of at most 9,500 characters, a further page with your next prompt. Setting `rulings_pages`, default false.
- `rulings_pages` is experimental: turning it on can lose a ruling, as the compaction instructions then leave your rulings to the pages whenever the plugin counts none of your inputs unfiled, and that count can miss one (see the limitations).
- With `rulings_pages` on, a ruling can still be lost when a `yes` answers an ask naming its own act after a plan stated earlier in the turn, or when your words share a row with, or only open with the lead of, another session's message: neither is shown nor counted.
- With it on, your words in a row that also holds a tool result are on no page and not counted, so should Claude Code write such a row, a ruling in it can be lost.
- With it on, a ruling typed after the last check can still meet the pages' words at the next compaction; if that summary drops it, no page names or counts it: only `status` and the next compaction's words do.
- With it on, a ruling of yours whose words a later row of yours repeats with a question, a dialog pick or the take-back note shows only by id beside that row, so it reads with that row's question and notes, and its model note.
- With it on, after a linked `/clear` the count line rests on the earlier session's last check before the new session's first page, and `rulings show` on its last check: a replaced ruling an input after that check keeps in force is not counted and shows as replaced.
- With it on, that count line is taken once, at the new session's first page: if you go back to the earlier session and type there afterwards, later pages keep the old count, so a replaced ruling your later input keeps in force is neither counted nor named.
- With it on, `rulings show` within a session prints the last check's outcome, an input since then unread.
- With it on, past the page budget a ruling of yours that a summary filed as a cut of your sentence shows on the overflow page as that cut, not your whole message, so a `don't`, a condition lead or a question frame can drop out.
- With it on, a setting turned off at a compaction's SessionStart only leaves that compaction with no pages delivered and none owed, though its PreCompact gave the compaction the pages' words.
- With it on, a row of yours written after the last reply and before the prompt a hook carries (a courtesy, then a second prompt with no reply between) is taken as that prompt, so its page rests on a check that did not read it (not yet checked on a real transcript).
- With it on, another session's rows that no other session's rows stand both before and after among a fork's copied rows read as copied history, like a fork of a fork's: their words can show as your ruling or checked answer, re-time one or replace one through a pair.
- With it on, a row of another session that a fork's copy writes under your session's id, as a copy that rewrites every row's id would, reads as yours: no session id tells it apart.
- With it on, a row with no session id at all reads as yours, so its words can show as your ruling and replace one; Claude Code is expected to write the id on every row (not yet checked on a real transcript).
- With it on, a reason you give when you reject a subagent's tool call is not counted, so a ruling you type only there is on no page and not counted unless a summary files it.
- With it on, your line inside nested fences (a ```` fence around a ``` line) or after a fence opener with no closing fence reads as pasted: a summary that files it covers your message, so it is not counted, and it shows `may be pasted or taken back`.
- With it on, in a successor's window an input that answers something keeps both rulings in force, with the conflict line, whatever its words, `thanks` too, until a later message of yours settles it.
- With it on, such an input is a dialog answer, your rejection of a tool call (a subagent's too, with a reason or without), or one after another session's reply or message since your previous message, or after this session's reply there that asks, states anything or acts.
- With it on, most replies state something, so most replacements keep the ruling they replaced in force beside them, with the conflict line; while both stay in force the old value is no replaced value, so a reply stating it goes unflagged.
- With it on, when SessionStart runs before PostCompact, the page your first prompt after a compaction carries reads that prompt as your next input in a replacement's window, so a reply stating the replaced value there can go unflagged; PostCompact first, it is flagged.
- With it on, a replacement ends the ruling it replaced only when your next input that is no courtesy or assent alone is its words again, or none follows; any other, a new order, a command, an interrupt, a dialog answer or a rejection, keeps both in force, with the conflict line.
- With it on, an input whose turn, back to your previous message, holds another session's reply that shows anything stays counted whatever a summary files, whatever replies of this session follow that reply.
- With it on, a session or fork with such replies therefore keeps the earlier words, and your answer in such a turn shows `question not checked` and replaces nothing, even one to this session's ask after that reply.
- With it on, a row read as another session's, after your rows or among a fork's copied rows (a row of yours copied with another session's rows before and after it too), stays counted whatever a summary files, so that session keeps the earlier words.
- With it on, when another session's rows come last among a fork's copied rows, that session is read as the fork's parent: its saved handoffs and summary copies are imported as the parent's, the real parent's are not.
- With it on, an input after a reply that asks or states anything is an answer to that reply's whole text: a summary that files your rulings bare, or an answer with the ask alone, keeps the earlier words.
- With it on, an input after a turn that acted (a tool call of any kind, with or without words beside it, a plan, a question dialog and its answers, an agent's result), a one-time `yes` or `ok` too, stays counted whatever a summary files.
- With it on, a session that uses tools between your messages therefore keeps the earlier words.
- With it on, an answer right after an earlier answer of yours (`yes` to `Should I merge it?`, then `yes` to `Should I do that for every branch from now on?`) stays counted whatever a summary files, so such exchanges keep the earlier words.
- A fork whose copied rows name the session it came from (that session's id, or a `forkedFrom`; for a fork of a fork, the nearest one) gets that session's rulings too and keeps them after its own compactions and on its resume.
- A fork of a fork shows those rulings only when the forks behind it reach, within four sessions back, a session whose rows are its own. A copy of a session's history started as a resume or a new session is read like a fork.
- A fork whose parent the plugin cannot find keeps the earlier compaction instructions and resume block words, so its summary holds every `U-` row in full, and its pages say in one line that the parent's rulings are only in the summary.
- So does a fork whose chain does not reach a session whose rows are its own (a fork further back with no known parent, or more than four back), and a session whose own rows predate its first start the plugin recorded: a copy with no marker, or rows from before the plugin ran.
- After a `/clear` the plugin links, one line counts the rulings the session before it had in force at its last check before the new session's first page, with the command that prints them; an input of yours after that check is not read there.
- `rulings_pages` reads `true`, `1`, `yes` and `on` as on and `false`, `0`, `no` and `off` as off, in any case, and any other value as the default (off), alike in the mod, the helper and the launcher.
- The pages after a compaction include the summary it just made, on both hook paths and at a session's first compaction too. Pages shown before that summary reached the plugin say so, and your next prompt carries fresh ones.
- A fresh page holding the same rulings as a page shown since that compaction goes as one line; a resume in the same window shows the pages again in full.
- A subagent's compaction gets no pages and leaves the main session's alone, also when Claude Code does not name the subagent but its transcript shows one.
- The end of the next turn checks that the rulings pages arrived; a page it does not find goes with your next prompt, at most twice, then is logged as not delivered. An over-long transcript row is stepped over. Approvals are named by id only.
- A ruling whose quoted words the transcript shows you typed, under any id prefix, shows only the id, your words, the question they answer if it was the last one asked before them, and when you typed them. The plugin's notes and one `model says …; unverified` note follow.
- Only a later ruling you typed, filed whole as its successor, ends one of yours: your whole message is that order in its plain form (an opener, the change verb, the names and one value), naming the same things as the old one, both ways.
- A second number, a time, a date, words after the value, another mark, a narrower or wider order, a dialog answer with notes or two picks, or a limit word used as a verb on either side (`free up 8 GB`) leaves both in force.
- Your next input keeps both in force too, the replacement marked as one it may take back, unless it follows a reply that neither asks, states nor acts and is courtesy or assent words alone (`ok`, `thanks.`, not `ok .`) or the replacement's words again.
- There every row of yours that records an input or an action is an input, whatever it holds: a message typed or queued (with no part too), a slash command or shell input with or without arguments, a blank part, your interrupt, a dialog answer and a rejection.
- An ask you typed shows in the pages as a ruling, other asks are counted, and this session's other rows are named by id on one line; when the pages run short, rulings a summary line calls done are the first named by id only.
- Rows another session filed say they are not checked as yours, and its rows out of force are named by id.
- Rows the plugin reads as approvals are named by id only: an assent alone (`yes`, `+1`), a listed outward phrase alone (`roll it out`), or a listed outward verb alone, with `it` or one listed object (`tag the release`). Any other word keeps a ruling (`push the fix`).
- A bare `yes` or pick is an approval only when the order it answers is such a form too.
- Your words inside a pasted chat log (a time before each speaker label too), a pasted mail, after a model or agent label, in an indented code block or on the old side of a `Before:`/`After:` pair are not checked as yours.
- A message is checked as your typing only when every other line of it is a sentence of yours: a name line, a header, a signature or sign-off, a time or date stamp, a line of one word or a colon lead that states no condition makes it pasted, its rulings in force and marked.
- Rulings another session filed in the same bucket are named in the pages by one count line, never for a `general` bucket; `rulings show --bucket` prints them as filed there.
- After each compaction your next prompt carries a short check of the summary: the rulings it holds only as an id, a range or a pointer, those it words otherwise than the record, and lines that state a value you replaced.
- The end of a turn looks for a value you replaced stated in the reply or in an agent prompt, a message, a question dialog, a plan or an MCP call. It is logged and shown once in the chat; nothing is held. A value you state again yourself, not just mention, is not flagged.
- A limit ruling at risk that reached the model after a compaction only as an id is shown once in the chat. Such a notice shown while you typed nothing for five minutes shows once more with your next prompt. A session a script reads gets neither.
- `/afk-compact:status` prints a `health:` line: your rulings in force, how many the last summary held in full, the pages delivered, the replaced values stated, and your messages no ruling quotes yet, as a count. The plugin stores no message text for it.
- `rulings show`, `rulings index` and `rulings check` print a session's rulings index: ids, states and where each line comes from, `show` the lines themselves; `ledger` is the same command. The index keeps no ruling text, only ids, file names, line numbers and hashes.
- `handoff read <path> [--part N]` returns a long handoff in parts of at most 40,000 characters, cut at section boundaries; `locate` names how many parts a pick has, and the resume skill reads a pick with it.
- With `rulings_pages` on, the note that ends a cut measured block in the resume block names what was left out and `measure --compact --all`, which prints every line.
- The logs count, per turn, calls made while a rulings page was owed, whole reads over Claude Code's read limit and ruling ids cited without their words; per handoff, short answers with no question and replaced rulings with no old row; per resume block, the lines cut.

### Changed

- The README and Limits page now say what has run live in the author's daily use (0.1.2 to 0.1.14): compactions with their resume, the handoff turn and plugin idle compaction, with counts. The idle handoff turn, the away digest and the report skill stay listed as not yet run live.
- With `rulings_pages` on, the compaction instructions ask the summary to keep in full limit rulings and every ruling no earlier summary or plugin handoff holds, and leave the others to the pages, never as an id range or pointer. Off: the earlier words.
- Those words come only when the plugin's last finished check of a saved summary or handoff found every input of yours filed. The first compaction with no saved handoff, one after an input no ruling quotes, and a fork or copy with an untraced parent keep the earlier words.
- The words say the plugin shows or counts the rulings a summary leaves out.
- With `rulings_pages` on, the resume block reads any part a summary leaves to a saved handoff. Off: the earlier words.
- The first line of `/afk-compact:status` names a lost ledger line or a rulings notice first: `attention: rulings at risk (…)`.
- The handoff template no longer suggests copying your messages into a handoff's evidence folder.
- With `rulings_pages` on, a subagent's compaction gets the subagent form of the instructions alone, with no ruling lines, when Claude Code names the subagent.
- Ledger lines written as numbered, `+` or `•` list items, task boxes, blockquotes, table rows, with a bold or bracketed id or a `[from …]` tag before the id are read, under a section heading in any casing, emphasis, numbering or level.
- A `U-` line that names you as its source in other words (`Owner's call`), or that has no quote and no state word and is its id's only line, is filed for you, not dropped.
- Any other summary or handoff line that claims you, names you or holds words the check finds you typed, and that no tier reads, is counted in the pages by document and line, in every section, each of its quotes; only the template's fixed lines are left out.
- A struck id with quoted words is read as the row.
- The `unfiled` count reads your messages sentence by sentence, so a message with one sentence no ruling row quotes still counts.
- The `unfiled` count reads every input of yours: dialog answers, messages that open with `/`, a fork's copied rows, and inputs from before a handoff that left them out. Only a ruling quote that checks as yours covers a sentence, and only whole.
- A handoff is read up to 4 MiB, was 1 MiB; a longer one reads as possibly truncated, and `locate` says it was cut and how to read it whole.
- With `rulings_pages` off, the hook output, the compaction instructions and the resume block are those of 0.1.19, byte for byte, but for the approval line, which now names its action.
- Turned off through the plugin's option, the new hook commands end before the helper starts; left at the default, which Claude Code does not pass to the hooks, they start the helper to read the setting, about 43 ms per prompt.
- Only your own typing gives an approval: a prompt sent through `claude -p`, an SDK program or an app such as the desktop app, a message relayed from another session or agent, a notification and a command's output hold none, so such an approval is asked again after a compaction.
- A message reads as your own typing only when at most one of its lines is something other than a courtesy, a take-back, a hedge, your own label or a condition lead; any other message, two sentences of yours too, reads as pasted, which now costs a mark only.

### Fixed

- A message you typed while Claude was still working now counts as your go-ahead for an outward call after a compaction or a manual resume, as it already did for an approval; another session's message, a notification or an SDK prompt does not.
- The compaction instructions now ask for the approval line in the handoff spec's form, naming its action (`— action <what> · targets …`). A saved line naming no action is not read and is asked again; one without targets is read by its action, with the same checks.
- A summary line that names rulings by an id range written with `to`, `through` or an en dash, or points to the handoff (`unchanged`, `see handoff`), no longer counts as holding them, so the saved copy carries their lines over.
- A saved copy now carries dropped ledger lines from the session's newest published handoff when it is newer than the last good copy, so a ruling the copy chain lost once comes back.
- A compaction whose check never finished no longer reuses the last count: PreCompact marks it stale, the next compaction keeps the earlier words, and `status` says `unfiled not checked`.
- After `/clear`, the count line of the earlier session's rulings stays through a later `/clear`, fork or handoff resume, up to four links back; a link the plugin cannot follow is named on the page.
- Your words in a pasted, quoted or taken-back part of your message keep a ruling's protection: a summary line no longer ends, re-times or replaces them. The pages show them in full, marked `may be pasted or taken back; unverified`, and they never replace another ruling.
- A message of yours with a reminder, notification, caveat or interrupt part beside your words is read as yours, and the `unfiled` count reads every line of an input, the pasted, quoted and fenced ones too.
- Typing a replaced ruling's words again, as they are, behind an opener, before a tail or in a paste, keeps it in force beside its successor, also after a check already ran. A ruling a successor replaced no longer covers a later input in the count.
- An answer to a question that asks for more than a listed one-time act (`from now on`, `every`, a named object, a parenthesis) reads as a ruling, whatever its words. The question is read in the transcript too, so a summary that drops or rewrites it changes nothing.
- A message with an image, a document or a part Claude Code added no longer replaces a ruling, and as your next input it marks the ruling before it.
- A reminder that opens a part of your message is dropped only up to its closing tag: your words after it are read and counted.
- An approval's question is read with its fenced and quoted lines, the headings above it, a dialog's header and the picked option's description; an ask that names no act (`Go ahead?`, `Do that?`) reads the paragraph before it.
- A bare `yes`, `ok`, `thanks` or other assent alone is counted as unfiled unless the question it answers asks for a listed one-time act, on typed, queued and dialog answers: to a standing question or a reply that asks nothing it counts.
- The reason you give when you reject a tool call (the words after Claude Code's `the user said:`) is counted as unfiled.
- An assent opener before a filed ruling's words (`yes, never …`) to a standing question, or to a question dialog you dismissed and answered by typing, is counted as unfiled.
- A ruling in another script behind a courtesy word (`ok, никогда не удаляй …`), or courtesy words beside a digit of any script or an unlisted emoji, is no longer read as chatter: it is counted.
- An open question's `Q-n` line, a `Superseded:` pair or a `ledger.md` line that claims you or holds your words, and that no row reads, is counted on `Not read as rows`.
- When SessionStart runs before PostCompact, a compaction that changed no row no longer makes your next prompt repeat pages an earlier compaction owed.
- Words filed as an approval are read with the whole message they came from: another part or a sentence that is no listed one-time form beside them makes them a ruling.
- Words a summary files from part of a message of yours (a sentence, a line, a list item or a piece of one), pasted or quoted too, pin your whole message: shown in full, the ruling's words are that message, read from the transcript, the filed words only in its `model says` note.
- So a cut that drops a `never`, a condition, a lead, an opener, a label or a take-back (`Wrong:`, `Bad idea.`), in any words or language, no longer shows as your ruling in full (quoted past the page budget, it still can), and such a row never replaces another ruling.
- A one-line message in a speaker, source, stamp or signature form (`Mira: …`, `[09:12] …`, `per Ines: …`, `Mira said …`, `… — Mira`, a whole line in quote marks, behind a list marker too, or one that opens with a tag) is marked as possibly pasted, as a longer one is.
- So is a one-line message with text before a separator (`Mira → …`, `Runbook | …`, `Mira » …`) that is none of your own labels, conditions, openers, take-backs or hedges, or with a tail in parentheses that is no own form (`… (Mira, yesterday)`).
- A message with no origin mark that opens with a tag, and a part whose reminder, notification, caveat, command output or interrupt block is never closed, are counted and pinned with the paste mark, no longer dropped.
- Such a block runs from its opener to its own closer, matched as nested pairs: words between two openers of one tag, or after an opener with no closer, are counted and marked too.
- A later `yes`, pick or value to another question, even one with the same words, no longer moves a filed answer's time or counts as filed when the turns' text differs, and an approval row or a row that is no ruling no longer covers an input in the `unfiled` count.
- A filed answer covers an input only when its question checks and the input answers the same whole order: every reply of the turn back to your previous message. An answer filed with an unchecked question covers nothing.
- An answer to a turn that acted (a tool call, a plan, a question dialog, an agent's result) is covered by no filing.
- That whole order includes your previous message and is read character for character, spacing aside, so the same ask after another message of yours, or with another sign or bound (`≥`, `≤`, `+2`, `-2`), is a new input, counted.
- The `unfiled` count is read only when its check is newer than the session's newest compaction, at PreCompact, in the mod and in `status`, so a count from before an off period with a compaction in it reads as not checked and the compaction keeps the earlier words.
- The count is also read only when no handoff or summary copy of the session was saved after its check, so a handoff saved while the setting was off leaves it not checked until the next check.
- The classic copy a turn end saves of the summary the check already read leaves the count fresh.
- A filed answer covers only the input its check matched: a later answer, after the same words, tool calls, replies or images too, is a new input, counted, and never moves the row's time.
- An input right after a reply that asks or states anything is an answer to that reply's whole text, in any words or language (`natürlich`, `はい`): a row filed without a question covers it nothing.
- After a turn that acted, back to your previous message that adds words (a tool call of any kind, with or without words beside it: a command, a file write, a to-do list, a message tool, a plan, a question dialog, an agent and its result), no filing covers your input.
- Whether a reply states anything is read on its text parts, never on a tool input's keys.
- A filed question counts as checked only when it stands in the reply character for character, spacing, case and inline marks aside, so one whose sign or bound differs (`≤` for `≥`) is not checked.
- A filed answer covers only when its question holds the reply's whole stated text, which the page prints beside it; an ask alone after a report, or one that points back (`Should I do that?`), covers nothing.
- Only a message of yours with no text (an image alone, a blank part, a command with no arguments) keeps the turn before it, so an ask that points back after it covers nothing either.
- Any message of yours with text, an assent, a courtesy or an emoji alone too, ends the turn, so your assent to a standing ask after an assent to a one-time ask is checked at its own typing, in force, never by id only.
- A later answer filed with a question that also holds an ask you answered otherwise now shows `question not checked` and stays counted, never as checked against both.
- An answer filed with a question no reply holds, typed again by you (not quoted, fenced or another session's) to a standing ask, is no longer read as an approval or as words that state nothing (`yes please`, an emoji): it shows in full with `question not checked`.
- A prompt clears the page it owes only after the page and its state were written within the deadline, so a render that runs past it is owed to the next prompt again.
- A later message of yours, or a reason you give when you reject a tool call, that holds a ruling's words inside a longer message keeps the ruling in force against an older successor but no longer moves the `said` time.
- Nor does a retype in a quote or fence, behind a list marker too; it stays counted.
- A quoted or `>` line behind a list marker of any kind or depth (`- "…"`, `* > …`, `2. «…»`) reads as pasted: it no longer moves a ruling's `said` time, a new ruling typed that way shows with the paste mark, and it replaces none.
- A row of another session placed after this session's own rows is no longer read as your typing, whatever its words: it shows whole with the paste mark, replaces no ruling, moves no `said` time and stays counted.
- So is a row of another session among a fork's copied rows with a copied session's rows both before and after it, also in every fork copied from that one: it no longer shows as your ruling or checked answer, replaces no ruling and moves no `said` time.
- Another session's reply, after your rows or among a fork's copied rows, is no longer read as the question of your answer: once one that shows anything (not one of thinking alone) stands in the turn, your `yes`, `no`, pick or emoji shows `question not checked` and stays counted.
- Another session's reply between two replies of this session's turn no longer cuts the turn: the order or act before it stays in what your answer answers, so an answer filed with the last reply alone covers nothing.
- Another session's typed or queued message no longer ends your turn: it is read as that session's reply is, so your input after it stays counted and shows `question not checked`, also after another session's reply.
- In a successor's window, an assent or emoji alone that answers another session's reply, this session's stated restore, its ask about another thing, an act or a dialog no longer passes as a courtesy: both rulings stay in force.
- In a successor's window, another session's typed or queued message no longer closes the window, so your next input after it keeps both rulings in force.
- In a successor's window, your rejection of a tool call, a subagent's too, with a reason or without, is now an input that answers the call, so the replacement no longer ends the ruling it replaced: both stay in force, with the conflict line.
- In a successor's window, a take-back of yours that a summary files as its own ruling no longer passes as a filed ruling's words: only a courtesy or assent alone, or your replacement's words whole again, pass, so the replacement no longer ends the old ruling.
- In a successor's window, an assent beside an emoticon or another mark (`ok :(`, `thanks…`), marks alone (`...`), or a word such as `so` or `really`, alone or beside an assent (`ok so`), no longer passes as a courtesy: both rulings stay in force.
- In a successor's window, a slash command or shell input with or without arguments, a blank part, your interrupt of a reply or a tool call, and your answer to a subagent's dialog or to a plan are now inputs: after one the replacement no longer ends the old ruling.
- In a successor's window, a message of yours with no part (its content empty, `null` or missing), typed or queued, is now an input too: after one the replacement no longer ends the old ruling.
- In a fork made after its parent's last check, your input since that check (the fork's own prompt too) now keeps a ruling the parent's replacement ended in force: every check of the fork, at its start too, reads the parent's rows again in the fork's own transcript.
- In a successor's window, an assent with a closing run (`ok!!`, `thanks...`, `Ok.!`), a comma run, markup (`**ok**`) or a word outside the ruled forms (`ok then`, `yes please`, `go`) no longer passes as a courtesy alone: both rulings stay in force.
- The rulings pages give their room to your words first: a summary's note on your ruling is cut at 500 characters, or to its mark when one of yours would be only counted; your rulings come before rows filed as yours unchecked, and overflow rulings are quoted before any is counted.
- A summary's rows that repeat a ruling of yours, its words or, checked as yours, a cut of them from the same message, now show by id beside that ruling and take no room of their own, however many there are, so they no longer leave another ruling of yours only counted.
- When SessionStart runs before PostCompact, the start pages no longer call a ruling not in force that your input since the last check put back: PreCompact reads your inputs first; if it misses its 1.5 s, or an input comes after it, the header says such a row may be back.
- A resume's start pages and every page your next prompt carries now rest on a check of your inputs run there (for up to 1 s of the page's 2 s); at a prompt it reads that prompt too, or the page says it could not.
- A compaction's pages after PostCompact now rest on the last check that finished while no row after it can be an input of yours, also when both of its checks miss or the setting was turned on during it.
- Where that check did not finish, page 1's header says a ruling it names not in force may be back in force, and your next prompt carries fresh pages: no page names one so under the normal header.
- The note that your next message may take a replacement back now stands only on a row a `Superseded:` line names as the replacement, so it no longer takes page room on every ruling an input follows, or sends page 1 again with your next prompt.
- A pick in this session's own question dialog stays checked against that dialog when another session's reply stands before it, and counted.
- A row whose session id is no string (a number of any size, `null`, `true`) is no session's row, never your typing; a copied row holding your session's id only nested, or in a first key a later one replaces, no longer makes your parent's later rows another session's.
- The rows a fork copied from its lineage, which come first, still read as yours, apart from one with another session's rows before and after it: it replaces nothing and stays counted, as every row read as another session's does.
- A reply of yours copied there is another session's reply too: your answer to it shows `question not checked` and stays counted.
- A reason you give when you reject a tool call that restates a replaced ruling whole keeps it in force beside its successor.
- Only words filed as your whole message (a list marker, quote marks or `>` aside) show as a ruling alone; words filed without another sentence, an opener, label or take-back (`Yes.`, `ok,`, `Note:`, `Wrong:`) show the whole message where shown in full, and replace nothing.
- A row whose message a row above on the same page already printed names that row instead of printing the message again.
- A code fence pairs as Markdown pairs it: it closes only with its opener's character, at least as long, with nothing but spaces after it; a message whose fence is left open or holds another fence line reads as possibly pasted, whole.
- The words after a fence's backticks or tildes on its own line are counted.
- In the assistant's reply too a fence pairs as Markdown pairs it: a question inside a fence nested in another is no longer read as the turn's question, and one after a fence closed by a longer run is read.
- A dialog answer shows all its picks and its note, and a filed answer shows the assent before it (`yes, but only on Mondays`).
- A one-line paste with a source before a name and no comma (`according to Mira …`), a colon lead whose reporting verb has another subject, or a bracket label or a name with a time in parentheses at its end is marked as possibly pasted; `Like I said before:` stays yours.
- Words filed as the answer to a question (`the first one`, `both`) now count when you type them again to another question.
- An answer to a reply that asks nothing (an order stated with no question mark, a report, no reply at all) reads as a ruling: `ok` to `From now on I will rebase before each push.` counts until filed with the turn's whole stated text as its question, then prints in full with it.
- So does a listed one-time form typed after such a reply (`push it` after `The fix is ready.`): an approval needs a question that asks for a one-time act.
- An ask that names no act (`OK?`, `Go ahead?`) reads every reply of the turn with text back to your previous message, however many tool calls come between, and a dialog with such an ask reads the turn's text too.
- With nothing before such an ask in the turn, or after more than 32 replies with text, its answer reads as a ruling.
- A courtesy, assent or opener beside other words of yours after a reply that asks nothing (`Thanks. Never …`, `ok, never …`) is counted as unfiled, though the ruling beside it is filed.
- A rulings check that runs past its deadline writes no count, also when an inner step swallowed the deadline, and PostCompact and a handoff save mark the count stale before their check, so the next compaction keeps the earlier words.
- A main-session hook payload with an empty `agent_id` has its count marked and checked like any other: every rulings path reads a subagent payload by the same test.

## [0.1.19] - 2026-11-22

afk-compact 0.1.19 makes sure the resume block reaches the turn a background job's result starts right after the plugin's own compaction, and counts a handoff summary whose first line leaves out the `s=` field. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Fixed

- When the plugin compacted the session itself and a background job's result came in right then, the resume block could miss the turn that result started and never arrive. That turn now waits for the block, up to 7 seconds; after that, the next prompt carries it.
- When the model left the `s=` field out of a compaction summary's first line (about 1 in 40 of the plugin's compactions in our benchmark), the plugin called the saved summary not in handoff format, with a toast and a fallback note in the resume block. Such a summary now counts.

## [0.1.18] - 2026-11-17

afk-compact 0.1.18 fixes the smoke check's C8 step, which failed on Claude Code 2.1.321 to 2.1.323 and 2.1.325, so `/afk-compact:status` kept asking you to run smoke. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Fixed

- On Claude Code 2.1.321 to 2.1.323 and 2.1.325 smoke failed with `SMOKE FAIL c8`, so `/afk-compact:status` kept asking you to run it. That is fixed: C8 now compares with the strings of 2.1.325 and passes there; the request goes away once smoke passes. On 2.1.314 C8 now fails.

## [0.1.17] - 2026-11-16

afk-compact 0.1.17 fixes how the plugin recognises running sessions and reads GSD progress under Git Bash and Cygwin on Windows, lets you name folders `/afk-compact:prune` never works in, and ignores its internal test switches in normal runs. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Added

- A `prune_protected_roots` setting, and `prune --protect DIR`, name folders `/afk-compact:prune` never works in. When a folder it would read or delete in is one (also through a link or another spelling), lies inside one or holds one, prune refuses and deletes nothing.

### Changed

- After the update, every session reads its whole transcript once more for the GSD line, on any operating system: the GSD line now reads Windows file paths it used to skip, so its saved progress starts over once. Later reads take only the new part of the transcript again.
- `/afk-compact:prune` now marks a manifest row `pruned` only after its file is deleted, so a file that could not be deleted, or a run that stopped early, never leaves a row saying `pruned` for a file that is still there.

### Fixed

- Under Git Bash or Cygwin on Windows, GSD work done through Edit and Write is now seen: Claude Code on Windows records those files as `C:\…\.planning\STATE.md`, which the GSD line missed. Paths on a network share or in WSL (`\\server\…`) are still not read.
- Under Git Bash or Cygwin on Windows, when the session's transcript is in more than one project folder, the GSD line now reads it from the folder Claude Code names from the Windows path (`C--work-app` for `C:\work\app`).
- Under Git Bash or Cygwin on Windows, a running Claude Code session started from PowerShell, cmd, Windows Terminal or Git Bash is no longer taken for ended, so another session no longer closes its open work, takes over its handoff or reports its background jobs as lost.
- Under Git Bash or Cygwin on Windows, the plugin's skills, which run through the Bash tool, now find the session they run in, instead of working as if outside any session.
- Under Git Bash or Cygwin on Windows, the resume skill's check of background work no longer reports a running Claude Code session started from PowerShell or Git Bash as not running. A session started from PowerShell now reads as unverified, as its start time cannot be read.

### Security

- The plugin's internal test switches no longer take effect when they are only set in the environment of a normal run; before, they could change its clock and path reading, so `/afk-compact:prune` could list and delete evidence younger than its age limit.

## [0.1.16] - 2026-11-15

afk-compact 0.1.16 keeps your standing approvals working across the plugin's own handoffs, compactions and resumes, counts an approval as standing only when your words say so, and asks again for denied approvals and pushes that reach every branch. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Changed

- A standing approval now stays valid after a handoff the plugin asked for itself (idle, before a compaction, at a stop). The plugin puts back each standing approval your previous handoff held as checked. One-time approvals in such a handoff are still asked again.
- After a compaction or a resume, a standing approval you already used still counts. Before, the resume rule said to act only on an unused one. Deploys, environment, infrastructure and production writes, and protected-branch pushes are still always asked again.
- An approval counts as standing only when your own words say so, such as "don't ask again", "feel free to" or "from now on". Words like "just this once" or "for now" in the same sentence keep it one-time. Saving a handoff notes a line that calls other words standing.
- After a compaction or a resume, an approval whose action was refused in the session, or in an earlier session of your chain, is listed as denied and asked again.

### Fixed

- An approval for `git push --all`, `--branches` or `--mirror` now counts as a push to a protected branch and is asked again after a compaction or a resume, since such a push reaches every branch.
- After a compaction, approvals the summary copied from a handoff (with the question after your words, or a used time with words) were not read, and the resume block said `Approvals (checked): none`. They are read now, and a line the plugin cannot read is listed to ask again.

## [0.1.15] - 2026-11-15

afk-compact 0.1.15 fixes the status line meter: it reads `0m` as soon as you send a prompt and stays `compacted` after a compaction until your next request. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Fixed

- The status line meter now reads `0m` as soon as you send a prompt, instead of a brief `cold` or the old cache's age while the request is under way. After a compaction it stays `compacted` until your next request, however long the session is idle.

## [0.1.14] - 2026-11-15

afk-compact 0.1.14 moves keep-warm's first request, in an idle gap where Claude Code's own idle compaction can run, to after that compaction, so the request is no longer wasted. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Changed

- In an idle gap at Claude Code's idle minimum (200,000 tokens by default) or more on the one-hour cache, keep-warm's first request now comes at about minute 55, not 50. Claude Code compacts such a gap at about minute 54, and a request at 50 did not stop that.
- Keep-warm now sends that first request only when Claude Code did not compact; when it did, keep-warm stops (`compacted`) without a request. A failed request is still tried again a minute later, at minutes 56 and 57.
- The later timing needs the plugin to have seen the gap's last request; after a reload during the turn, the first request stays at minute 50.
- With the later timing, a machine put to sleep between minutes 50 and 55 of such a gap loses the cache, and the status line meter shows no keep-warm mark until that first request. With `"idleCompaction": false` in `settings.json`, the first request still comes at minute 50.
- The log's `keep_warm_start` row and a refused `keep_warm_stop` row now say which timing applied, in `first_due_s` and `first_why` (`native-window` or `default`).

## [0.1.13] - 2026-11-15

afk-compact 0.1.13 adds a prompt cache meter for your status line, with a `/afk-compact:settings` step that prints its snippet, keeps a status line quiet once the plugin's folder is gone, and stops a false `copy-mismatch` warning for Claude Code's trailer. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Added

- A cache meter for your status line: `cache --stdin --bar` prints `██████░░░░░░ 30m`, 12 cells filling as the cache nears expiry (blue, yellow from half its lifetime, red from 90%) and the cache's age. Before the first response, or with an unknown lifetime, it prints nothing.
- The meter reads `↻3/7` in cyan while keep-warm runs, `cold 1h02m` or `cold miss` in magenta for a cold cache, and `compacted` after a compaction. Its flags are stable but its text may change, so use `--json` if you parse the output.
- Meter options: `--left` shows time left instead of age, `--short` drops the cells, `--ascii` draws `#` and `-`, and `--color auto|always|never` follows `NO_COLOR` and `TERM=dumb`. A locale that is not UTF-8 turns on `--ascii`, and a `COLUMNS` below 60 turns on `--short`.
- Where the plugin's helper cannot run, `--bar` prints nothing and exits 0 instead of `REFUSED: helper-runtime`. A plugin copy older than 0.1.13 does not know `--bar` and shows nothing until you update.
- `/afk-compact:settings` has a "Status line meter" step that reads which status line your user, project and local settings run (only the name of what it runs, never the full command), previews the meter and prints a snippet for your case to paste. It changes no file.
- The snippet is a settings entry, a script adding the meter as a second line under your own, or values for a ccstatusline Custom Command widget. It runs the meter only once the plugin's fixed path exists, so before the plugin's first session the line stays empty, not an error.

### Fixed

- A status line that calls `~/.local/state/afk-compact/bin/afk-compact-store` no longer prints `sh` errors after an uninstall, a prune or a failed update: with the installed copy gone it now prints nothing and exits 0.
- The file at that path is rewritten at the next session start if an earlier version wrote it, and is now also written when the plugin folder's path contains a `'`.
- After a downgrade to 0.1.12 or earlier, that file keeps running the 0.1.13 copy while it exists, as older versions leave it alone; once that copy is gone the segment stays blank. Delete the file and the older version writes its own at its next session start (without `--bar`).
- When the installed summary differed from the saved copy only by lines Claude Code added after the end marker, a complete copy got a false `copy-mismatch` toast and an `escalations:` count in `/afk-compact:status`. Not any more; a real difference is still shown and counted.

## [0.1.12] - 2026-11-14

afk-compact 0.1.12 stops ordinary file paths from reading as secrets, and fixes repo mode, GSD re-entry and checkout paths with letters outside ASCII under Git Bash on Windows. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.325.

### Fixed

- Ordinary file paths, such as a macOS or Windows temp folder or a long project path, no longer read as secrets, so you no longer get a false `ADVISORY secret-warn`, a refused repo-mode export, a secret question on resume or a redacted evidence copy.
- A real key with `/` inside, one that starts with `/`, and one kept as a single part of a path are still caught, and the report's own secret scan applies the same path rule.
- Under Git Bash, a repository listed in `repo_roots` and the worktrees git made for it are now accepted, and the hint names the folder in the form the settings read; before, git's drive-letter paths (`C:/…`) were read as relative, so no listed repository was accepted.
- Under Git Bash, a `repo_roots` entry written with its drive letter (`C:/work/app`, `C:\work\app`) is now accepted. Repo mode with drive-letter repository paths was checked only by emulation on macOS, not yet on a real Windows machine, so it may still misbehave there.
- Under Git Bash, the GSD re-entry, Was driving and Active driver commands for work in the session's own checkout no longer get a stray `--cwd <this checkout>`, and `measure` and `locate` print the checkout's folder in the same form as the current folder.
- Under Git Bash, `measure <handoff>` with a GSD line no longer stops with `Out of memory!` before any output when the checkout's path holds a letter outside ASCII, such as `ë`.

## [0.1.11] - 2026-11-12

afk-compact 0.1.11 makes keep-warm easier to follow: it says why it stays off for an idle gap, shows a request while it is out, and its results appear in reports. It also reads usage near a limit more strictly and fixes several problems under Git Bash on Windows. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.322.

### Added

- When keep-warm does not start in an idle gap, `/afk-compact:status` shows `keep-warm off (<why>)`, or `the last gap: keep-warm off (<why>)` after a later request, and the log records the reason (such as `no-jobs`, `ttl-5m`, `near-limit`, `no-idle-path` or `cutoff`).
- The status line command adds ` · keep-warm off (<why>)` to its cache line when keep-warm stays off, except for `no-jobs` (no background job of the session is open), which is the normal idle case.
- While a keep-warm request is out, the status line command adds ` · ping pending`, for at most 150 seconds.
- The JSON output of the status line command (`cache --stdin --json`) gains a `label` key (`warm`, `compacted`, `cold` or `unknown`), plus `keep_warm.pending` and `keep_warm.off` for the two new status line parts.
- A keep-warm request that reads the cache but takes over about 2 minutes, or returns over 58 minutes after the last cache refresh, is logged as `late`, counts for nothing and ends keep-warm for the gap. A slow request that did not read the cache, or failed, keeps its own result.
- `/afk-compact:report` adds `keep-warm.json` to its zip and `watch report` adds a Keep-warm section, both built from the log and holding only counts, durations, reasons and versions.
- The keep-warm report lists idle gaps warmed and refused (by reason), requests sent and how they came back (`warm`, `fork-miss`, `late` or failed), why warming stopped, gaps handed back to plugin idle compaction or the idle handoff turn, and the next main request's cache result.
- After a pause of 5 minutes or more, the log records the pause and whether the first main response read the cache (`hit`, `miss` or `none`), with its cache reads, cache writes and uncached input, and Claude Code's cache miss reason and missed tokens when given. It holds no text.

### Changed

- **Breaking:** After a compaction the status line reads `cache compacted`, not `cache cold (compacted)`, as the next request writes the cache anew. If your script matched `cold (compacted)`, read the JSON `label` key (`compacted`) instead; `state` still reads `cold`.
- Near a usage limit, plugin idle compaction, keep-warm and the idle handoff turn treat a reading as new only when a limit's share moved or a response came. A report that only the context or cost moved no longer lets them go past 90% on a reading that says nothing of usage since.
- A usage reading dated more than a minute ahead of the clock is now stale for going past 90%, since its time is not known.
- A limit reset time further ahead than its window is long (over about 5 hours for the five-hour limit, about 7 days for the seven-day one) is no longer believed; the reading counts as one with no reset time, in the shared usage record too.
- `/afk-compact:report`, and `watch report` with `--out`, still never replace an existing file, but now print `REFUSED: output file exists` (exit 73) instead of `REFUSED: output folder not writable`.

### Fixed

- When the shared usage record is full, a reading dated ahead of the clock with a smaller share no longer pushes out the real latest reading of its period; the record now keeps the same latest reading the plugin decides by.
- Two `watch report` runs on one date could pick the same file name, so one report replaced the other or the second said the folder was not writable. Without `--out` it now takes the next free number, and skips a name held by a broken link instead of writing through it.
- A `wait --for` path starting with a drive letter (`file:C:/work/out.log`, `exit:C:\…`, `marker:C:/…:<regex>`), as Claude Code gives paths on Windows, was refused as a usage error. It now parses.
- Under Git Bash on Windows, the worktree's path has a drive letter, so the handoff check read every GSD `STATE.md` as outside it and a handoff never got its GSD state. It now reads it, and a nested checkout is still refused.
- In a folder outside git whose name has non-ASCII characters, handoffs were saved under a second, wrongly encoded folder, and the session's own handoff was taken for another session's.
- Under Git Bash the helper took process 1 for Claude Code, so the session's alive record, sessions and locks all named it. Under Git Bash and Cygwin it now uses Claude Code's own `CLAUDE_PID`; on macOS and Linux an orphaned helper keeps process 1, as before.
- `/afk-compact:status` grouped only other sessions' usage readings by period, so the session's own reading could look like the deciding one when it was not. It now says when another session read the same period later, with that share.
- In `/afk-compact:status`, on a full tie the session's own usage reading stays the latest, as in the plugin, and a reading dated more than a minute ahead of the clock shows as of unknown time.

## [0.1.10] - 2026-11-12

This release fixes a hang on the first prompt after `claude --resume`, a fault present since 0.1.4, and makes a resumed session pick up halt mode before that prompt. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.322.

### Fixed

- After `claude --resume`, the first prompt no longer hangs with no request sent (seen on Claude Code 2.1.322). The plugin no longer waits for the compaction window reading before that prompt; it still reads the window once and uses it as soon as it arrives.
- A resumed session now reads halt mode and its idle state from the earlier session before handling the first prompt, so a note restored on that prompt shows halt mode when it is on.

## [0.1.9] - 2026-11-11

afk-compact 0.1.9 keeps near-limit stops in force through long idle gaps, because a usage reading now counts until its limit resets instead of for only 10 minutes. It also supports installs that Claude Code reads in place from a local folder marketplace. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.319.

### Changed

- Near a usage limit, plugin idle compaction, keep-warm and the idle handoff turn count a reading until its limit resets, as the share only grows and an idle session's reading is never refreshed, even by keep-warm. Past the reset it counts for nothing; without one, 10 minutes.
- Readings of one limit with the same reset time (within a minute) form one period, its share being the latest. A limit stops these actions only when every period is at or over it, so behind a proxy that spreads requests over several accounts, an account with room lets them run.
- With an agent, a workflow or a working teammate open, these actions still run past 90% only on a reading from the last 10 minutes. An older one stops them at 90%, and the log row says `rule: stale`.
- A reading of unknown time, such as one dated more than a minute ahead of the clock or the session's own reading just after a plugin reload, before Claude Code refreshes it, becomes its period's latest only when its share is larger.
- When no limit is reported, for example in a session restarted during an idle gap before its first response, the session's own entries in the shared usage record stand for it, beside other sessions' entries. After a plugin reload they are also read beside the reported reading.
- The shared usage record keeps an entry until its limit resets, and one with no reset time for 10 minutes after it was last read or shown. A full record never drops a period's latest reading.
- `/afk-compact:status` lists each of the session's usage readings with its age and reset time, marking as "not counted" one past its reset or one with no reset time after 10 minutes. It also lists the other sessions' counted readings, the latest of each period.
- Usage writes are throttled: one runs at a time, a refresh during a write is folded into one check after it, and shares are compared in whole points. Many parallel subagents now start one helper process instead of one each.

### Fixed

- A copy Claude Code reads in place from a local folder marketplace now counts as installed: its first session writes the status line's fixed command path, and options and version scope resolve as for other installs. A `--plugin-dir` load of that folder never changes the path.
- After you uninstall such a copy, the status line's fixed command path keeps running that folder while it exists, because Claude Code never deletes it. Delete `~/.local/state/afk-compact/bin/afk-compact-store` yourself and remove its call from your status line.
- A session whose marketplace was later pointed at another folder keeps its install by its data folder, and a `--plugin-dir` data folder under `CLAUDE_CODE_PLUGIN_CACHE_DIR` stays a `--plugin-dir` load.
- The status line's next keep-warm time (`keep_warm.next_due_at`) now follows the gap's own ping interval, which the `keep_warm_start` log row now records as `ping_s`.

## [0.1.8] - 2026-11-11

Your sessions on the same machine now share their usage readings, and a usage limit stops plugin idle compaction, keep-warm and the idle handoff turn only when every reading of it from the last 10 minutes agrees. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.319.

### Added

- Sessions on the same machine now share their latest usage readings through one small file, `~/.local/state/afk-compact/usage.v1.json`. It stores each window's share, reset time, read time, source and the first 8 characters of the session id, and no account or conversation data.
- Shared usage entries not read or shown for an hour are dropped at the next write, and if a write fails, the next refresh tries again right away.
- Like the cache state, the shared usage record is never written inside a git work tree: if `XDG_STATE_HOME` points into one, each session reads only its own usage and `/afk-compact:status` shows none.
- Add `--note-usage` to `afk-compact-store cache --stdin` in your status line setup to write the five-hour and seven-day shares and reset times it shows to the shared usage record. Without the flag the command stays read-only, and the plugin works the same with no status line.
- `/afk-compact:status` shows each window's last reading for the session, with its source (plugin or status line) and age, plus the number of recent readings from your other sessions on this machine. With no recent entry it reads "no reading of this session in the last hour".
- Log rows that use a usage reading now record each window's source (`plugin`, `statusline` or `peer`), its age (`usage_age_s`) and the number of recent readings (`usage_n`). A reading whose reset time is more than an hour away from the others is logged as `usage_anomaly`.
- When a compaction, keep-warm request or idle handoff turn runs although one reading is at the limit, the log records why: `split` (another recent reading had room) or `no-fresh` (no reading from the last 10 minutes).

### Changed

- Before plugin idle compaction, keep-warm and the idle handoff turn, the plugin now weighs every reading of a limit from the last 10 minutes: the session's own, its status line's and those of your other sessions on this machine.
- A limit now stops these actions only when every such recent reading is at or over it; if any has room, or none is recent, they run. A status line's reading never counts as newer than the plugin's own reading of that session.
- The 10-minute freshness rule, which used to apply only above 90% (when an agent, a workflow or a working teammate is open), now applies to all readings, so log rows no longer show the `stale` rule.
- When no limit is reported, plugin idle compaction and the idle handoff turn use the share read when the last turn ended only if that reading is from the last 10 minutes.
- `idle_handoff_near_limit` (`skip` and `skip-spend`) now skips the turn only when every reading of the limit from the last 10 minutes is at 90% or more. The setting's name, options and default (`run`) are unchanged.
- In skip and stop log rows, `windows` now gives the share of the reading that made the decision; where readings disagree, that is the one with room, which can come from another session.
- When keep-warm waits for a usage window to reset, it logs a `keep_warm_wait` row with the time the next request is due, and the status line's `keep_warm.next_due_at` shows that time instead of 50 minutes after the last warm request.

### Fixed

- If the list of running agents cannot be read, plugin idle compaction and the away digest now count open teammates the same way keep-warm already does.

## [0.1.7] - 2026-11-11

afk-compact 0.1.7 can show the prompt cache's state in your Claude Code status line and replaces the fixed 90% usage-limit cutoff for plugin idle compaction and keep-warm with an adaptive rule. When keep-warm stops with real work still open, the plugin now compacts the session instead of letting the cache go cold. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.319.

### Added

- New command `cache --stdin` for your status line: it prints whether the conversation is still cached, how long it has left and, while keep-warm runs, which request of the idle gap it is on, for example `cache 1h warm 42m left ↻3/7` or `cache cold (compacted)`.
- The status line is opt-in: add the command to `statusLine` in your settings as the README shows, through the fixed path `~/.local/state/afk-compact/bin/afk-compact-store`. The plugin's first session after the update creates that path and keeps it current.
- Add `--json` to `cache` for your own format (described in `assets/cache-contract.md`), or `--sid <session id>` to ask about a session by its id. The README shows a plain `statusLine`, a wrapper script that keeps your own line, and a ccstatusline widget.
- Uninstalling the plugin leaves `~/.local/state/afk-compact/bin/afk-compact-store` in place, and it fails once Claude Code deletes the old plugin folder. To clean up, delete the script and remove the call from your status line.
- Log rows for limit skips and stops now name the rule that decided (`rule`) and, where Claude Code provides them, your plan and tier. Each plugin compaction also logs the plan windows' usage before and after it.

### Changed

- Near a five-hour or seven-day usage limit, plugin idle compaction and keep-warm can now go on up to 98% or 95% while an agent, a workflow or a working teammate is still open. They still stop at 90% of a spend limit.
- The 98% and 95% caps apply only when the usage reading is less than 10 minutes old and the compaction's measured effect on your usage still fits under the cap. There is no setting for this; the README's "Near a usage limit" section explains it.
- When a usage window resets before the cache would expire, keep-warm now waits for the reset.
- When keep-warm stops (at its `keep_warm_hours` cutoff, at the last moment the waiting compaction can run, or near a usage limit) while an agent, a workflow or a working teammate is open, plugin idle compaction now runs from `idle_handoff_min_tokens` up.
- This hand-over runs even below the usual idle-compaction minimum, but not for a background shell alone, which may never end. With plugin idle compaction off (`idle_compact: false`, automatic compaction off, or after it failed twice) the idle handoff turn runs instead.
- A teammate waiting idle for a message no longer counts as an open job for keep-warm, plugin idle compaction or the digest's `Basis:` count. A working teammate, or an agent waiting on its own background work, still counts.
- If a keep-warm request finds the cache cold, plugin idle compaction and the idle handoff turn now wait for the session's next request instead of running on a cold cache.
- `idle_handoff_near_limit` now applies only to the idle handoff turn; plugin idle compaction and keep-warm follow the "Near a usage limit" rule instead. The `/config` text for it, `keep_warm_hours` and `idle_handoff_min_tokens` was updated to match, and defaults are unchanged.
- `/afk-compact:status` shows the size below which nothing runs while idle, and says why there is no idle handoff turn after plugin idle compaction failed twice.
- `/afk-compact:prune --apply` also deletes the status line's cache state files for sessions that ended more than 7 days ago.
- A durable recurring scheduled task survives exit, so handoff and resume no longer list it as work that stops when Claude Code exits. The handoff report leaves out its "Running now" item when only such work is running.

### Fixed

- Saving a handoff with a very long line of list markers no longer takes seconds; it now takes time in proportion to the line's length.
- A failed keep-warm request no longer cancels the cache expiry recorded by an earlier successful one.

## [0.1.6] - 2026-11-09

afk-compact 0.1.6 switches the on/off settings to `true`/`false` with a picker in `/config`, adds `/afk-compact:prune` for cleaning up old evidence, and gives the optional question queue a written contract and a `queue check` command. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.306.

### Added

- New `/afk-compact:prune` command lists the evidence folders of old handoffs and the old dated folders of temporary evidence, with age, size, bucket and handoff. It deletes them only after you confirm with `--apply` and the plan hash from its dry run.
- Prune takes `--days N`, `--min-mb N` and `--root DIR`. It never deletes handoff files, summary copies, `MANIFEST.tsv`, logs or files a newer handoff cites, and copies it deleted show as `pruned`, not `missing`, in `verify` and `/afk-compact:resume`.
- The optional question queue has a written contract, `assets/queue-contract.md` in the plugin folder, with JSON Schemas for the `list` reply and the `add` draft and a minimal folder-based example program, `assets/examples/queue-folder.sh`.
- The new README section "Connect your own question queue" explains how to set up your own queue program.
- New `queue check` command (`"<plugin folder>/scripts/afk-compact-store" queue check [<program>]`) runs your program's `list` once and checks the reply against the contract. It prints `ok` or `FAIL` for each check, with a fix for each failure, and writes nothing.
- While `queue_cmd` is set, `/afk-compact:status` lists the queue command.

### Changed

- The on/off settings `handoff_turn`, `precompact_turn`, `watcher`, `unattended_prod_reads`, `idle_handoff_turn`, `idle_compact` and `resume_proceed` now take `true` or `false`. All default to `true` except `unattended_prod_reads`, which defaults to `false`.
- In `/config`, those seven settings and `relaunch_auto`, `restart_on_update`, `idle_handoff_near_limit` and `idle_digest` (which keep their words) now open a picker with the setting's description (checked on Claude Code 2.1.319).
- **Breaking:** an old-form value you saved yourself for one of these seven settings (like `off` or `forbid`) now counts as unset, so a behaviour you turned off would run again. Run `! "<plugin folder>/scripts/afk-compact-store" settings migrate` to preview, then add `--apply`.
- **Breaking:** `settings migrate` only lists consent keys saved in an old form and does not change them; set those again in `/config`. Old values are still read by `/afk-compact:status`, `settings show` and the skills, but not by the hooks.
- Saving a handoff now fixes two simple format problems instead of refusing it: an id range the save would refuse is written out as its individual ids, and a missing first item under Next steps gets a copy of Step 1. The save prints one line for each change.
- These save fixes leave approval lines, quoted or code text, and sections that contain code fences, quotes, HTML or indented code exactly as written.
- `disposable_keep_days` now also sets prune's default age (14 days while it is `0`).
- The README, `/config` and `/afk-compact:status` now separate native idle compaction (Claude Code's own), plugin idle compaction (`idle_compact`) and the idle handoff turn. The status idle line prints the token range each one covers under your effective settings.
- `idle_handoff_min_tokens` is now documented as the minimum size for the idle handoff turn, not as an idle-compaction threshold.
- When the idle handoff turn or keep-warm is skipped near a usage limit, the log row now names the usage windows it read and their shares.
- Handoffs and resume now say that background work keeps running after `/clear` and stops at exit, and that "Move to background and exit" carries over only shells, agents and workflows.
- `/afk-compact:status` and `settings show` now warn about a saved value that is not one of the setting's options.

### Removed

- `otel_log_path` is no longer shown on the install screen or in `/config`, because it had no effect. A value you saved can stay or be removed; it still does nothing.

### Fixed

- In the resume block, a background task that its notification reported as ended now shows as ended.
- Question queue `add` checks its size caps again after secrets are redacted, so every cap holds for what your program receives, and a question's closing `?` is now kept.
- `recommendation_none_reason` keeps its 200-byte cap even next to a recommended option, and a blank one there is now dropped instead of refused.

## [0.1.5] - 2026-11-08

afk-compact 0.1.5 keeps your ledger lines from one handoff to the next, lets next steps be marked as waiting on a job or on you, and fixes how the resume block is delivered while a background agent runs. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.306.

### Added

- Ledger lines (`U-`, `D-` and `X-`: your constraints and asks, the decisions and the rejected options) now carry from one handoff to the next, including the lines that mark one superseded or moved to `ledger.md`.
- If a handoff draft drops a ledger line without marking it superseded, publish copies the line back unchanged and says so. A reworded ledger line or a new status is only reported.
- Publish refuses a draft that gives an existing ledger id to a different item, even an id already superseded or moved to `ledger.md`; give the item a new id first. Publish also refuses a carried ledger line that contains a private path or a secret.
- A saved compaction copy of the main conversation also carries ledger lines from the session's newest earlier copy that had the expected shape, and lists them under `ledger_carried` in its frontmatter. Copies saved late from a stash do not get this.
- In the compaction summary and the handoff template, a step still to do can be marked `waits: job` (it waits on a running job's result) or `waits: you` (it waits on you); a gated step is marked `waits: you`. The plugin reads these marks after an idle compaction.
- A `waits:` mark takes priority over a step's wording, counts after a dash, a bullet or a colon or inside brackets, and a first step with one no longer counts as able to run. Steps with no mark, as in older summaries, are still read by wording.

### Changed

- A `todo` or `done` step mark now also counts after a dash, a bullet or a colon, or in its own brackets (`(done)`), and may be followed by a note in brackets (`— done (commit 1a2b3c)`). A mark inside a note's brackets never counts: `— todo (review: done)` stays todo.
- The away digest now opens with the `Basis:` line, exactly as the plugin fills it in, followed by the work lane's state and the rest.
- A work lane that reads finished after an idle compaction now gets the idle handoff turn at any known context size, even below `idle_handoff_min_tokens` (default 200,000, range unchanged), until your next message. The turn never runs at an unknown size.

### Fixed

- While a background agent runs, Claude Code's side requests, such as its summary of that agent, no longer take the resume block; the main turn gets it. A resume block that a side request passed over now arrives with the next main prompt, without waiting for another request.

## [0.1.4] - 2026-11-07

afk-compact 0.1.4 follows Claude Code's own compaction window, tells you at once when an update has replaced the plugin copy a session runs, makes watcher alerts more accurate and tightens protected-branch gates. It also fixes non-ASCII paths, perl under MSYS and Cygwin, and hooks whose perl cannot start. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.306.

### Added

- If an update or uninstall replaces the plugin copy a session runs, the session now says so at once: `this session runs 0.1.4, replaced by an install at <time>: /reload-plugins`. After updating, run `/reload-plugins` in open sessions; the notice then goes away.
- A published handoff now names in its frontmatter the plugin version and folder that wrote it, as a summary copy does. The repo-mode export keeps the version and leaves out the folder.

### Changed

- With `native_window_tokens` at its default `0`, the plugin now follows the compaction window Claude Code reports (from `CLAUDE_CODE_AUTO_COMPACT_WINDOW`, `autoCompactWindow` or the model's default) and its compaction point if given, read locally once per load with no API request.
- The log now records where the compaction window came from. If Claude Code reports no window, the plugin uses `autoCompactWindow` and then the model's window, as before.
- The Resumed line is now left out when a script reads the reply (`claude -p`, the Agent SDK) and stays in the terminal, desktop app, IDE extensions, mobile, Slack, Cowork and SSH remote sessions. This now also works where only the classic hooks run.
- A carried-over approval never covers an explicit gate. Protected branches are now matched by name on any remote, and the list now includes `staging` and any branch that you or the repository's instructions or settings name as protected.
- In auto permission mode, the actions asked again after a compaction, quoting your approval, are now only those Claude Code's auto-mode classifier still blocks: force-push, history rewrite, branch or tag delete, and external write.
- The stalled-item alert now follows a background workflow's run journal and its agents' transcripts.
- Claude Code's "Compacted while idle" notice now marks a compaction as idle for the watcher.
- The folder-quota warning now also fires above 20,000 entries, and closes once the folder is back under the limit.
- The daily prune now also covers per-session process records, and keeps the records of processes that are still running.

### Fixed

- The lost-rule alert no longer counts a renumbered or re-spaced ledger line as lost. The first time Claude finishes a turn after the update, the watcher closes older open lost-rule alerts the new rule would not raise, and deletes no alert rows.
- The continue-without-nudge alert now skips earlier and idle compactions and the plugin's own handoff-turn message. The first time Claude finishes a turn after the update, the watcher closes older open alerts of this kind the new rule would not raise, and deletes no alert rows.
- A hook whose perl is found but cannot start, or ends on a signal, now exits quietly as when there is no perl, and helper commands print that perl's error.
- A store folder with a non-ASCII name no longer gets a second, double-encoded copy when a skill reads the session id, and non-ASCII repository, worktree and transcript paths in copies are now encoded once.
- Under perl from MSYS or Cygwin, non-ASCII folders and process start times are now read correctly, and a Windows drive path set as a folder is checked like any other folder inside a git work tree. Native Windows is still not supported.
- A relative `handoff_root` or `log_dir` is now refused instead of writing under the working folder, and `/afk-compact:status` shows `root: <key> refused (root-invalid)` for it.
- In the project-state measurement, the project-state lines now come before the git header, so changed files no longer look like part of them.
- Command fragments such as `/tmp/run-$n` or `/tmp/out-%d` are no longer recorded as temp paths.

## [0.1.3] - 2026-11-03

afk-compact 0.1.3 adds a status line to the first reply after a compaction, a one-line verdict to `/afk-compact:status` and a notice when other sessions run a different plugin version. It also makes the watcher's alerts less noisy and the end-of-turn hook faster on long sessions. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.306.

### Added

- The first reply after a compaction opens with one status line before any tool call: `Resumed · step 1: <the summary's Step 1>`, or `Resumed after compaction` when no Step 1 can be read. After a cut-off handoff, its `✓ Handoff saved: <path>` line takes that place.
- Headless sessions (`claude -p`, the Agent SDK, the desktop app) leave out the new resume status line when the plugin's mod is loaded.
- `/afk-compact:status` now opens with an `ok: …` or `attention: …` line that counts saved copies and open warn or critical alerts for this session, or for the last 7 days when there is no session id.
- Saved copies now record the plugin version and folder that saved them, and `/afk-compact:status` always shows the session's plugin version and folder.
- When sessions started later run another plugin version, `/afk-compact:status`, the resume block and the `/afk-compact:handoff` report say so in one line that ends with `/reload-plugins`. This works only when both sessions run 0.1.3 or later.
- A summary that has every required section through Next steps but no closing line now gets the `ok-unclosed` verdict. It counts as ok: no fallback note, and it never counts toward halt mode.
- Each turn's end now writes a timing row to the plugin's local logs, except with `watcher: off`.

### Changed

- When `native_window_tokens` is unset (`0`, the default), the plugin now follows Claude Code's `autoCompactWindow` setting, capped at the model's window, or uses the model's window if that setting holds no number. A number you set yourself still wins.
- When the plugin cannot find an approval's words in your own messages, saving a handoff no longer fails. The approval moves to Open questions so you are asked again, and the save prints one note for each approval it moved.
- After a compaction, a question whose dialog timed out is not asked in a dialog again until you write. It is listed at the end of the turn instead.
- The end-of-turn hook now has a 3.5-second budget, and work that does not fit waits for the next turn. A missing-copy alert waits until the copy is saved or the session ends.
- The handoff secret warning now names the draft's line numbers along with the rule ids, never the value.

### Fixed

- The watcher no longer raises missing-copy, band or missing-hooks alerts for compactions from before the session's first plugin row, and the band alert skips idle compactions.
- On its first turn end after the update, the watcher closes open alerts from older versions that the new rules would not raise, by adding a row and deleting nothing. For 7 days, `/afk-compact:status` shows how many it closed this way.
- `stall_min` no longer flags a background job as stalled when its output file cannot be checked.
- Scanning a long transcript for temp paths could take minutes and run past the hook timeout. It now runs in linear time and uses much less memory.
- The classic hooks could write their last-version record into another plugin's data folder. It now stays in this plugin's own data folder.
- Some summaries had no closing line. The closing-line rule now comes last in the handoff instructions.
- `/afk-compact:handoff` no longer lists pieces of shell commands (variables, globs, relative fragments) as temp-file candidates.

## [0.1.2] - 2026-10-31

afk-compact 0.1.2 moves the default handoff and evidence folders out of `~/.claude`, so with one allow rule Claude Code no longer asks before every write in the default permission mode, and adds a settings skill, visible defaults, a warm prompt cache while background jobs run and more careful approvals across compactions. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.306.

### Added

- A fifth skill, `/afk-compact:settings`, shows each setting's value, source and default, by section. It changes or resets only what you pick, shows the change and asks before writing, never changes the six consent keys and backs up `~/.claude/settings.json` next to it first.
- New helper commands `settings show`, `settings set <key>=<value>` and `settings reset <key>` (or `--all`) let you view and change settings. They are dry runs unless you add `--apply`.
- Every setting's title now ends with its default, for example `[default 400,000]`, and `/afk-compact:status` lists every value the plugin uses under `settings values:`, with its source and default.
- New `keep_warm_hours` setting (default `6`, 0 to 24, `0` = off): while the session is idle but one of its own agents, workflows or background shells still runs, the plugin sends one small hidden request about every 50 minutes to keep the one-hour prompt cache warm.
- When the `keep_warm_hours` time is up and a job is still running, the plugin compacts the session (or runs the handoff-when-idle turn) while the cache is warm. Keep-warm works only with the one-hour cache and stops when a turn starts or a usage limit reaches 90%.
- Each keep-warm request counts toward your usage limits, and `/afk-compact:status` shows a keep-warm line.
- New `idle_handoff_near_limit` setting (`run`, `skip-spend` or `skip`; default `run`) controls whether the handoff-when-idle turn runs when a usage limit is at 90% or more. The plugin's own idle compaction never runs at that level.
- With `idle_handoff_near_limit` set to `run`, that handoff turn counts toward a nearly used allowance, and if your plan has extra usage turned on, usage past a plan limit may be billed.
- If the last turn ended on a question you have not answered (in its text, or in a question dialog that timed out), the resume block after a compaction now quotes it.
- New `migrate` helper command copies the old default folders into the new ones. It is a dry run unless you add `--apply`, and it never deletes, moves or overwrites anything.

### Changed

- The default `handoff_root` is now `~/.local/state/afk-compact/handoffs` and `disposable_root` is `~/.local/state/afk-compact/disposable`. If `XDG_STATE_HOME` is an absolute path, both go under `$XDG_STATE_HOME/afk-compact/` instead.
- While `handoff_root` and `disposable_root` are unset or set to the new default, the old `~/.claude/handoffs` and `~/.claude/trash-staging` are still read but never written. A value you set yourself is never changed; set them to the old folders to keep using those.
- To stop the write prompt in the default permission mode, add `Edit(~/.local/state/afk-compact/**)` to `permissions.allow` in `~/.claude/settings.json`; a `Write(...)` rule does not match these writes. If you set `XDG_STATE_HOME`, name that folder instead.
- **Breaking:** If your home folder is a git work tree, add `/.local/state/afk-compact/` to `~/.gitignore`. Until you do, the plugin writes nothing there and `/afk-compact:status` reports the folders as `in git, not ignored`.
- A handoff the plugin asked for itself (when it stops a turn, before a compaction or while you are away) now records every approval as context only, so the next step asks you again. An approval whose action was refused in the session is now context only too.
- In auto permission mode, an approval carried across a compaction no longer covers an outward action that the auto-mode classifier gates; the resume asks you first.
- A question dialog you answered no longer counts as the turn asking you a question. Only a dialog still open at the end of the turn, or one closed without an answer, stops auto-continue, the handoff turn and restart.
- The size limit for each handoff section was raised.
- The smoke check now fails only when a rare string in the Claude Code binary or the compaction experiment's list of arms changes; changes in common words print an `info c8` line. If it finds no type declarations, it tells you to type `/plugin-authoring` once.

### Fixed

- Log timestamps now use the system time zone at the moment each row is written, so after a time zone change, rows no longer carry the old offset.

## [0.1.1] - 2026-10-30

afk-compact 0.1.1 can compact a long idle session itself before the one-hour prompt cache expires, keeps a pending resume block across an exit or restart, compacts headless sessions by running `/compact`, and describes every option in plain language. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.306.

### Added

- The plugin can now compact an idle session (`idle_compact`, default `auto`) when `"idleCompaction": false` is in your Claude Code settings. A main conversation of 200,000 tokens or more is compacted about 54 minutes after its last request, before the prompt cache expires.
- If your settings leave Claude Code's own idle compaction on, the plugin checks at about 55.5 minutes and compacts only when Claude Code did not. Plugin idle compaction also runs while agents or workflows are running, and works in terminal sessions only for now.
- Plugin idle compaction is skipped when the cache has probably expired, when the cache is the five-minute one, when a usage limit is at 90% or more, or when someone is typing. After two failures in a row it stops for that session.
- A new away digest (`idle_digest`, default `off`): after an idle compaction whose work is finished or only waiting on you, the next reply starts nothing new. With `off`, it says in one line where the work stands, then what needs you.
- With `idle_digest` set to `submit`, a short summary turn is sent right away after such an idle compaction; with `return`, the summary goes at the top of the reply to your next message.
- After each compaction, a dim line in the transcript says how it went: the verdict, whether the copy was saved, whether a handoff came before it, and which jobs are still running. The model does not see it, it is never shown in a subagent, and `warn_ui` controls it.
- A handoff published just before a compaction now gets one acknowledgment line after the compaction, not a repeat of its report.
- A beta `restart_on_update` setting (`on`, `shadow` or `off`; default `off`) and the `afk-compact-claude` launcher prepare a future automatic move onto a newly installed Claude Code. Neither restart route is active yet; `/afk-compact:status` shows the current state.
- `restart_on_update` is read from `~/.claude/settings.json` only, the same as the other options that let the plugin act without asking.
- In headless sessions (`claude -p`, the Agent SDK, the desktop app), where Claude Code rejects the plugin's compaction call, the plugin now runs `/compact` at a turn end at or above the target and shapes that compaction itself. This is not yet checked in a live session.
- The cache reads of each compaction are now logged, and a large compaction that read a cold cache raises an alert in `/afk-compact:status`.

### Changed

- **Breaking:** If `"idleCompaction": false` is in your Claude Code settings, the plugin now compacts your idle sessions, where before no idle compaction ran. To keep none, set `idle_compact` to `off`.
- If a session exits or restarts before its next turn, its resume block now waits on disk for the first turn after `claude --resume` of that session, measured again if over 10 minutes old. A newer compaction replaces it, `/clear` drops it, and a forked session never gets it.
- `idle_handoff_turn` now runs only when nobody compacts the idle session: with `idle_compact: off`, with automatic compaction off, with the conversation below the minimum, or after the plugin's compaction failed twice.
- Every option on the install screen and in `/config` has a clearer title and a plain-language description, and the README has a matching table with the exact rules in a collapsible section. No key was renamed.

### Fixed

- A prompt you queue while a turn runs now clears halt mode when its own turn starts, so an auto-continue or a plugin compaction no longer goes ahead of a prompt you are entering.
- The summary is now found even when Claude Code puts a header before it.
- A moved or respawned session now keeps its idle timer.
- `/afk-compact:report --since` now accepts only real calendar dates.
- If `CLAUDE_CONFIG_DIR` points to a folder whose `settings.json` is a link to `~/.claude/settings.json`, the options read from your settings file only now come from that file as usual.
- The helper's output no longer includes a Perl locale warning.

### Security

- The watcher now writes nothing when its log folder or handoff folder is inside a git work tree that does not ignore it, including folders not created yet and paths with non-ASCII names.

## [0.1.0] - 2026-10-28

The first release of afk-compact, a Claude Code plugin for long unattended sessions: when a session compacts, it asks Claude Code's own summarizer for a handoff, keeps a read-only copy of every summary, checks its shape and gives the next turn a short resume block so the work can continue. The one-line install needs 2.1.292 or newer. Requires Claude Code 2.1.287 or newer; tested against 2.1.306.

### Added

- Native auto-compaction, a manual `/compact` and compactions the plugin starts itself all get the same handoff instructions, and subagents get a shorter form. In a manual `/compact`, your own note comes first and wins.
- If the plugin's usual hook does not run, a classic `PreCompact` hook gives the same handoff instructions instead.
- Once the context passes `compact_target_tokens`, the plugin can compact after a turn ends normally, before native auto-compaction cuts in mid-task. Past `compact_soft_max_tokens` it adds one checkpoint nudge.
- After a nudged compaction the plugin can send one continue note, up to `max_auto_continues_per_hour`. Two non-ok verdicts in a row, a compaction loop or reaching that hourly cap switch on halt mode.
- Before a planned compaction, and before the last compaction of a run that will not continue by itself, the model gets one extra turn to write a handoff while the full context is still there.
- When Claude Code's own idle compaction is off or did not run, an optional pre-idle handoff turn gives the model the same chance to write a handoff.
- Each summary is saved once as a read-only copy and gets one verdict: `ok`, `ok-trailer`, `truncated`, `unshaped`, `scope-leak` or `stale`. Verdicts only inform and never block or rewrite a compaction.
- After a compaction, the next turn gets a resume block with the path of the saved copy and a fresh git and project-state measurement. After an idle compaction, the measurement is repeated when you come back.
- Temp files that the session cited are copied to a dated folder, with size caps and secret checks. The plugin deletes nothing.
- A background job that is gone is checked again from the plugin's own records. A read-only or allowlisted job may start again by itself, and everything else asks you first.
- Opt-in repo mode: a repository that declares `.claude/handoffs.json` and is also listed in your `repo_roots` receives a scanned export of each published handoff. The plugin never stages, commits or pushes it.
- An optional question queue through a `queue_cmd` executable of your own, off by default.
- A watcher keeps local, content-free logs of compactions, nudges, continues and resumes, and shows alerts. It makes no network calls and sends no telemetry.
- The skills `/afk-compact:handoff`, `/afk-compact:resume`, `/afk-compact:status` and `/afk-compact:report`. The report skill bundles the logs into a zip on your disk, and nothing is uploaded.
- Settings for thresholds, handoff turns, storage folders, evidence, the watcher, relaunch and production safety, each with a working default listed in the README. Keys that let the plugin act without asking are read only from your user settings file.
- The plugin needs Perl 5.28 or newer with only the modules that ship with it, already present on macOS, Debian and Ubuntu (on Alpine, run `apk add perl`). The git measurements need `git`.
- Supported on macOS 13 or newer and Linux with glibc. Alpine/musl and WSL 2 are expected to work but not yet tested in a session, and native Windows is not supported yet.

[Unreleased]: https://github.com/RuslanTar/afk-compact/compare/v0.1.29...HEAD
[0.1.29]: https://github.com/RuslanTar/afk-compact/compare/v0.1.28...v0.1.29
[0.1.28]: https://github.com/RuslanTar/afk-compact/compare/v0.1.27...v0.1.28
[0.1.27]: https://github.com/RuslanTar/afk-compact/compare/v0.1.26...v0.1.27
[0.1.26]: https://github.com/RuslanTar/afk-compact/compare/v0.1.25...v0.1.26
[0.1.25]: https://github.com/RuslanTar/afk-compact/compare/v0.1.24...v0.1.25
[0.1.24]: https://github.com/RuslanTar/afk-compact/compare/v0.1.23...v0.1.24
[0.1.23]: https://github.com/RuslanTar/afk-compact/compare/v0.1.22...v0.1.23
[0.1.22]: https://github.com/RuslanTar/afk-compact/compare/v0.1.21...v0.1.22
[0.1.21]: https://github.com/RuslanTar/afk-compact/compare/v0.1.20...v0.1.21
[0.1.20]: https://github.com/RuslanTar/afk-compact/compare/v0.1.19...v0.1.20
[0.1.19]: https://github.com/RuslanTar/afk-compact/compare/v0.1.18...v0.1.19
[0.1.18]: https://github.com/RuslanTar/afk-compact/compare/v0.1.17...v0.1.18
[0.1.17]: https://github.com/RuslanTar/afk-compact/compare/v0.1.16...v0.1.17
[0.1.16]: https://github.com/RuslanTar/afk-compact/compare/v0.1.15...v0.1.16
[0.1.15]: https://github.com/RuslanTar/afk-compact/compare/v0.1.14...v0.1.15
[0.1.14]: https://github.com/RuslanTar/afk-compact/compare/v0.1.13...v0.1.14
[0.1.13]: https://github.com/RuslanTar/afk-compact/compare/v0.1.12...v0.1.13
[0.1.12]: https://github.com/RuslanTar/afk-compact/compare/v0.1.11...v0.1.12
[0.1.11]: https://github.com/RuslanTar/afk-compact/compare/v0.1.10...v0.1.11
[0.1.10]: https://github.com/RuslanTar/afk-compact/compare/v0.1.9...v0.1.10
[0.1.9]: https://github.com/RuslanTar/afk-compact/compare/v0.1.8...v0.1.9
[0.1.8]: https://github.com/RuslanTar/afk-compact/compare/v0.1.7...v0.1.8
[0.1.7]: https://github.com/RuslanTar/afk-compact/compare/v0.1.6...v0.1.7
[0.1.6]: https://github.com/RuslanTar/afk-compact/compare/v0.1.5...v0.1.6
[0.1.5]: https://github.com/RuslanTar/afk-compact/compare/v0.1.4...v0.1.5
[0.1.4]: https://github.com/RuslanTar/afk-compact/compare/v0.1.3...v0.1.4
[0.1.3]: https://github.com/RuslanTar/afk-compact/compare/v0.1.2...v0.1.3
[0.1.2]: https://github.com/RuslanTar/afk-compact/compare/v0.1.1...v0.1.2
[0.1.1]: https://github.com/RuslanTar/afk-compact/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/RuslanTar/afk-compact/releases/tag/v0.1.0
