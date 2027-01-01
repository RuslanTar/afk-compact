// GEN by tools/build from the ```json spec-literals block of src/assets/handoff-spec.md. Do not edit; edit the source and run tools/build.
export const SPEC_PRESENT = true as const

export const SPEC = {
  "spec_version": 2,
  "title_prefix": "# ",
  "sections_main": [
    "## Resume here",
    "## User constraints",
    "## Approvals",
    "## Decisions and do-not-re-raise",
    "## In flight",
    "## Live state",
    "## Open questions",
    "## Location",
    "## Work done and findings",
    "## Evidence",
    "## Next steps"
  ],
  "sections_location": [
    "### GSD",
    "### Environment",
    "### Guards in force",
    "### Ownership"
  ],
  "sections_subagent": [
    "## Task as assigned",
    "## Constraints from the parent",
    "## Report",
    "## Done",
    "## Findings",
    "## Produced but not yet delivered",
    "## Own background tasks",
    "## Next action"
  ],
  "section_ids": {
    "## Resume here": "main:resume-here",
    "## User constraints": "main:user-constraints",
    "## Approvals": "main:approvals",
    "## Decisions and do-not-re-raise": "main:decisions",
    "## In flight": "main:in-flight",
    "## Live state": "main:live-state",
    "## Open questions": "main:open-questions",
    "## Location": "main:location",
    "## Work done and findings": "main:work-done",
    "## Evidence": "main:evidence",
    "## Next steps": "main:next-steps",
    "## Task as assigned": "sub:task",
    "## Constraints from the parent": "sub:parent-constraints",
    "## Report": "sub:report",
    "## Done": "sub:done",
    "## Findings": "sub:findings",
    "## Produced but not yet delivered": "sub:undelivered",
    "## Own background tasks": "sub:background-tasks",
    "## Next action": "sub:next-action"
  },
  "marker_re": "^⟪afk-compact v1 n=([0-9a-f]{8}) s=(main|sub|manual)⟫$",
  "marker_scopeless_re": "^⟪afk-compact v1 n=([0-9a-f]{8})(?: s=[^\\x00-\\x20\\x7f]*)?⟫$",
  "sentinel_re": "^⟪/afk-compact n=([0-9a-f]{8})⟫$",
  "instr_marker_re": "⟪afk-compact v1 n=([0-9a-f]{8}) s=(main|sub)⟫",
  "marker_window_lines": 5,
  "sentinel_window_nonblank_lines": 3,
  "wrappers": {
    "head_line_prefix": "This session is being continued",
    "tools_block_open": "<tools-used-before-summary>",
    "tools_block_close": "</tools-used-before-summary>",
    "reminder_block_open": "<system-reminder>",
    "reminder_block_close": "</system-reminder>",
    "summary_line": "Summary:",
    "summary_open": "<summary>",
    "summary_close": "</summary>"
  },
  "copy_trailers": [
    "^If you need specific details from before compaction \\(",
    "^Continue the conversation from where it left off without asking",
    "^The messages after this summary are the most recent messages from before compaction"
  ],
  "verdicts": [
    "native",
    "stale",
    "scope-leak",
    "unshaped",
    "ok-unclosed",
    "truncated",
    "ok-trailer",
    "ok"
  ],
  "ok_verdicts": [
    "ok",
    "ok-trailer",
    "ok-unclosed"
  ],
  "healthy_verdicts": [
    "ok",
    "ok-trailer",
    "ok-unclosed",
    "native"
  ],
  "unclosed_required": {
    "main": [
      "## Resume here",
      "## User constraints",
      "## In flight",
      "## Live state",
      "## Open questions",
      "## Next steps"
    ],
    "sub": [
      "## Task as assigned",
      "## Constraints from the parent",
      "## Report",
      "## Done",
      "## Findings",
      "## Produced but not yet delivered",
      "## Own background tasks",
      "## Next action"
    ]
  },
  "scopes": [
    "main",
    "sub",
    "manual"
  ],
  "status_words": [
    "working",
    "finished",
    "hard-blocked",
    "soft-blocked",
    "active",
    "blocked",
    "waiting-owner",
    "waiting-job",
    "done"
  ],
  "acuity_words": [
    "stable",
    "watch",
    "unstable"
  ],
  "acuity_re": "(?:^|· )Acuity: (stable|watch|unstable)\\b",
  "ladder": [
    "proposed",
    "queued",
    "implemented",
    "tested",
    "committed",
    "pushed",
    "in review",
    "merged",
    "deployed",
    "published",
    "installed"
  ],
  "claim_tags": {
    "verified_re": "\\[verified [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}: [^\\]]+\\]",
    "unverified": "[unverified]",
    "inherited_re": "\\[inherited: [^\\]]+\\]",
    "superseded_re": "Superseded: [UDXQB]-[0-9]+ by [UDXQB]-[0-9]+ \\([0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}\\)"
  },
  "live_state_tags": [
    "measured",
    "verified",
    "unverified",
    "inherited"
  ],
  "time_re": "[0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}",
  "time_legacy_re": "([0-9]{2}-[0-9]{2} )?[0-9]{2}:[0-9]{2}",
  "id_prefixes": {
    "U": "user constraint, approval or ask",
    "D": "decision",
    "X": "rejected, refuted or failed",
    "Q": "question",
    "B": "in-flight row"
  },
  "id_range_re": "\\b[UDXQB]-[0-9]+(\\.\\.|–|—)([UDXQB]-)?[0-9]+\\b",
  "question_owners_re": "^(next-agent|user|external:.+|bg:B-[0-9]+)$",
  "question_raised_by": [
    "user",
    "agent",
    "external"
  ],
  "question_status_re": "^(unasked|asked [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}|timed out|no answer \\(.+\\)|answered: .+)$",
  "restart_classes": [
    "auto",
    "ask",
    "never"
  ],
  "kinds": [
    "agent",
    "teammate",
    "workflow",
    "monitor",
    "cron",
    "shell",
    "server",
    "peer",
    "external"
  ],
  "dies_on": [
    "exit",
    "7-day expiry",
    "nothing"
  ],
  "frontmatter_status": [
    "in-progress",
    "blocked",
    "completed"
  ],
  "lineage_reasons": [
    "clear",
    "fork",
    "bg-copy",
    "handoff-resume",
    "none"
  ],
  "relations": [
    "same-session",
    "successor",
    "other",
    "unselected"
  ],
  "integrity": [
    "ok",
    "possibly truncated",
    "legacy",
    "unshaped",
    "s=sub"
  ],
  "lane_re": "^(lane|auto):[A-Za-z0-9._/-]+$",
  "lane_adopt_re": "^lane:[A-Za-z0-9._/-]+$",
  "none_forms_handoff": {
    "## User constraints": [
      "^none stated$"
    ],
    "## In flight": [
      "^Nothing in flight — checked [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4} via .+$",
      "^Nothing in flight known \\(not checked\\)$"
    ],
    "## Live state": [
      "^none beyond git — checked [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4}$"
    ],
    "## Open questions": [
      "^none$"
    ]
  },
  "none_forms_compaction": {
    "## User constraints": [
      "^none stated$"
    ],
    "## In flight": [
      "^Nothing in flight as of the last message \\(not checked\\)$"
    ],
    "## Live state": [
      "^none beyond git \\(not checked\\)$"
    ],
    "## Open questions": [
      "^none$"
    ],
    "## Own background tasks": [
      "^none \\(not checked\\)$"
    ]
  },
  "inflight_table_columns": [
    "B-n · runtime id",
    "kind · what · owner",
    "due · watched (last probe)",
    "probe",
    "on finish",
    "dies on",
    "restart"
  ],
  "inflight_compact_row_re": "^-? ?B-[0-9]+ \\S+ · ",
  "inflight_max_rows": 8,
  "more_handoff_re": "^\\+[0-9]+ more: B-[0-9]+(, B-[0-9]+)*; see evidence/[^ ]+/inflight\\.md$",
  "more_compaction_re": "\\+[0-9]+ more: B-[0-9]+(, B-[0-9]+)*",
  "recipe_path": "<bucket>/evidence/<stem>/restart/<B-n>.md",
  "fold_line_re": "^(- )?([DX]-[0-9]+(, [DX]-[0-9]+)*) settled; full text in (\\S+)$",
  "frontmatter_keys_handoff": [
    "kind",
    "writer",
    "nonce",
    "date",
    "session_id",
    "actor",
    "previous_session_id",
    "lineage_reason",
    "transcript_path",
    "claude_pid",
    "cc_version",
    "plugin_version",
    "plugin_root",
    "repository",
    "bucket",
    "worktree",
    "branch",
    "git_commit",
    "status",
    "ticket",
    "queue_lane",
    "previous_handoff",
    "previous_kind",
    "own_previous_handoff",
    "imported_from",
    "approvals_checked",
    "requested_by",
    "gsd"
  ],
  "frontmatter_keys_copy": [
    "kind",
    "writer",
    "nonce",
    "date",
    "session_id",
    "actor",
    "previous_session_id",
    "lineage_reason",
    "transcript_path",
    "claude_pid",
    "cc_version",
    "plugin_version",
    "plugin_root",
    "repository",
    "bucket",
    "bucket_source",
    "worktree",
    "branch",
    "git_commit",
    "status",
    "queue_lane",
    "previous_handoff",
    "trigger",
    "compaction_seq",
    "tokens_before",
    "tokens_after",
    "verdict",
    "channel",
    "seat_state",
    "evidence",
    "redacted",
    "ledger_carried"
  ],
  "frontmatter_keys_export": [
    "kind",
    "writer",
    "nonce",
    "date",
    "session_id",
    "actor",
    "previous_session_id",
    "lineage_reason",
    "cc_version",
    "plugin_version",
    "repository",
    "bucket",
    "branch",
    "git_commit",
    "status",
    "ticket",
    "queue_lane",
    "previous_handoff",
    "gsd",
    "export"
  ],
  "export_value": "repo",
  "previous_kinds": [
    "own",
    "chain",
    "foreign"
  ],
  "carry": {
    "tag_re": "\\[from [0-9a-f]{8} · ([UDX]-[0-9]+|-) · [^\\]]+\\]",
    "foreign_approval_note": "context only, not valid here; re-ask"
  },
  "call_cap": 25,
  "recipe_cap": 8,
  "section_caps": {
    "## Resume here": 1500,
    "## User constraints": 2200,
    "## Approvals": 1000,
    "## Decisions and do-not-re-raise": 2200,
    "## In flight": 2000,
    "## Live state": 1400,
    "## Open questions": 2000,
    "## Location": 1700,
    "## Work done and findings": 1800,
    "## Evidence": 800,
    "## Next steps": 1200
  },
  "lint_texts": {
    "headings": {
      "why": "readers find sections by their literal heading, in this order",
      "fix": "use the template §4 headings unchanged and in order; omit only an empty section without a none-form"
    },
    "meta-in-draft": {
      "why": "frontmatter, marker and sentinel come from code; typed ones break detection",
      "fix": "delete them from body.md; start at the # title"
    },
    "update-heading": {
      "why": "a handoff is rewritten, never appended",
      "fix": "fold the update into the sections and drop the heading"
    },
    "resume-lines": {
      "why": "the next session reads Resume here first; more lines bury Step 1",
      "fix": "keep the four §4.1 lines; move detail to its section"
    },
    "step1-mismatch": {
      "why": "two versions of the next action make the next session guess",
      "fix": "make Next steps item 1 the same command or edit as Step 1, character for character; put any extra detail after ` — ` in words, with no second backticked command"
    },
    "none-form": {
      "why": "an empty section must say it was checked, not forgotten",
      "fix": "write the section's none-form from template §4"
    },
    "ephemeral-path": {
      "why": "temp paths vanish before a resume",
      "fix": "evidence --keep <path> and cite the durable path, or put it on Volatile: with a reason"
    },
    "live-asof": {
      "why": "a state claim without a time cannot be judged for age",
      "fix": "give the row an as-of from checked_at or a stamp"
    },
    "unprinted-time": {
      "why": "only a helper-printed time proves a check ran in this session",
      "fix": "use checked_at or a stamp time, or tag the line [unverified]"
    },
    "time-format": {
      "why": "readers compare stamps; a partial time is ambiguous",
      "fix": "write the whole stamp YYYY-MM-DD HH:MM +hhmm as printed"
    },
    "id-range": {
      "why": "a range hides which ids exist, so carried ids get lost",
      "fix": "list each id"
    },
    "carry-provenance": {
      "why": "another session's line is not this session's word",
      "fix": "add [from <sid8> · <their id> · <their stamp>] with the values from begin"
    },
    "carry-approval": {
      "why": "an approval carries only along your own chain, where its use is tracked; another session's approval is context",
      "fix": "write: context only, not valid here; re-ask, and drop used / not yet used"
    },
    "ledger-id-reuse": {
      "why": "an id names one item across the chain; a reused id makes the next session read one item as another",
      "fix": "give the new item the free id named here and keep the earlier line, or write Superseded: <old id> by <new id> (<stamp>)"
    },
    "approval-shape": {
      "why": "the next session can act on an approval only when it can check its scope",
      "fix": "write the user's words, any (answer to \"<question>\"), the action, each target with its state, once or standing, and not yet used or used <stamp>"
    },
    "approval-quote": {
      "why": "only the user's own words approve: a quote under 4 words must be their whole message, answer or numbered line, for a gate one to a message naming its target",
      "fix": "add ## Open questions: publish then moves the line there as a re-ask; to keep an approval, quote the user's words exactly"
    },
    "approval-plugin-turn": {
      "why": "the plugin asked for this handoff, not the user, so an approval in it must not read as usable",
      "fix": "write each as U-n: approval \"<words>\" — action … · targets … ; context only, not valid here; re-ask (no once, state, question or note); Next step: ask user:"
    },
    "approval-denied": {
      "why": "this session was refused that action, so a usable approval for it would steer the next session back to a denied step",
      "fix": "write it as … · targets … ; context only, not valid here; re-ask · denied <by whom> <stamp>, and its Next step as ask user:"
    },
    "private-path": {
      "why": "in repo mode the path would reach git",
      "fix": "use a durable bucket path or a pointer; Volatile: does not help here"
    },
    "recipe-placeholder": {
      "why": "a recipe with <…> cannot run as written",
      "fix": "write the literal path, id or command, not a pointer such as <the path above>; class ask does not exempt it"
    },
    "recipe-script": {
      "why": "a restart runs only a script whose sha256 is in this handoff's manifest",
      "fix": "evidence --keep <script> in this run, also for a copy an earlier handoff kept (no second copy is made), and cite the path it prints"
    },
    "recipe-spawn": {
      "why": "a spawn without model and effort runs on defaults nobody chose",
      "fix": "add model <id>, effort <level>"
    },
    "secret-hard": {
      "why": "the file would hold a live credential",
      "fix": "remove the value and say where it lives; the rule ids name the pattern"
    },
    "queue-off": {
      "why": "no queue is configured, so nothing was queued",
      "fix": "keep the question in full and drop the Queued: line and the · queued mark"
    },
    "size": {
      "why": "past 20 KB the next session reads less of what matters",
      "fix": "cut in the template §2 order"
    },
    "section-cap": {
      "why": "one section crowds out the others",
      "fix": "list it in the report; alone it starts no round; in a round another line starts, cut that section toward its template §2 cap if §2 allows"
    },
    "code-block": {
      "why": "code is recoverable from the repository",
      "fix": "point to path#Symbol; keep ≤5 lines only mid-edit"
    },
    "log-lines": {
      "why": "pasted logs push out decisions",
      "fix": "write the conclusion and a reproducer command"
    },
    "hash-lines": {
      "why": "hash lists are recoverable from git",
      "fix": "write the commit range <base>..<head>"
    },
    "changes": {
      "why": "past 15 the list stops ranking",
      "fix": "keep the top 15 by importance; the commit range covers the rest"
    },
    "must-read": {
      "why": "more than 3 must-reads means none is",
      "fix": "keep the 3 that Step 1 needs"
    },
    "overlap": {
      "why": "a copied previous file carries stale state",
      "fix": "rewrite non-ledger lines with the latest values; carry only ledger lines unchanged"
    },
    "ledger-changed": {
      "why": "ledger lines carry unchanged, so the chain keeps one wording per id",
      "fix": "none needed when your line says all that still holds; else name the lost part in the report"
    },
    "ledger-carried": {
      "why": "a ledger line leaves the chain only through a Superseded line",
      "fix": "none needed: publish copies them into the written file"
    },
    "ledger-in-copy": {
      "why": "the user said this before the last compaction, and only its saved copy has it",
      "fix": "none needed for rows that no longer bind; name the others in the report"
    },
    "ledger-withheld": {
      "why": "the old text holds a secret or a private path, so the handoff has only a note that says where it is",
      "fix": "name each id and that place in the report: the user's words are not in this handoff; in the next one write the line out again without the value"
    },
    "ledger-unnumbered": {
      "why": "publish puts back no line without an id, and no note over several ids once the draft wrote each of them anew",
      "fix": "none needed when they no longer matter; next time write the point as a U- or D- line"
    },
    "ledger-restored": {
      "why": "these were still missing from the finished text, so publish put the old lines back",
      "fix": "none needed: read them beside your own lines"
    },
    "ledger-newer": {
      "why": "this session saved another handoff after begin, so its lines are the newest",
      "fix": "none needed: publish puts its lines back too"
    },
    "ledger-missing": {
      "why": "the previous handoff had these ids and the draft, written as the whole ledger, does not",
      "fix": "name them in the report, with the previous handoff's path"
    },
    "ledger-words": {
      "why": "your line for this id lacks the user's words or the decision's text, and those stay in the chain",
      "fix": "none needed: publish adds them to your line after words kept: or earlier text:"
    },
    "ledger-retired": {
      "why": "the text of these ids leaves the ledger through the draft's own line",
      "fix": "none needed when the whole item is replaced; else name the part that still holds in the report"
    },
    "approval-dropped": {
      "why": "publish never puts an approval back, so the next session asks for it again",
      "fix": "none needed when used or ended; else write it with its present state, or, once saved, say in the report that the next session asks"
    },
    "recipe-mismatch": {
      "why": "a recorded job is relaunched only byte for byte",
      "fix": "copy command: from the job record, or class the row ask"
    },
    "secret-warn": {
      "why": "a value that looks secret may leak",
      "fix": "take it out and say where it lives, or report the rule ids"
    },
    "acuity": {
      "why": "the next session sets its check depth from Acuity; a rating below the measured facts under-checks",
      "fix": "add Acuity: to the Status line, at least the floor shown (merge or rebase in progress: unstable; a running job: watch)"
    },
    "store-path": {
      "why": "the helper path changes with each plugin update and names your home folder",
      "fix": "write <store> instead of the path"
    },
    "approval-standing-words": {
      "why": "the line says standing but the user's words do not (such as don't ask again, no need to ask, from now on), so it reads as once",
      "fix": "write once, or keep standing only for words that say so; the next session re-asks after use"
    },
    "approval-unchecked": {
      "why": "an unchecked approval cannot carry",
      "fix": "nothing to do; the next session re-asks"
    }
  },
  "lint_ids": {
    "blocking": [
      "headings",
      "meta-in-draft",
      "update-heading",
      "resume-lines",
      "step1-mismatch",
      "none-form",
      "ephemeral-path",
      "live-asof",
      "unprinted-time",
      "time-format",
      "id-range",
      "carry-provenance",
      "carry-approval",
      "ledger-id-reuse",
      "private-path",
      "recipe-placeholder",
      "recipe-script",
      "recipe-spawn",
      "secret-hard",
      "queue-off",
      "approval-shape",
      "approval-quote",
      "approval-plugin-turn",
      "approval-denied"
    ],
    "advisory": [
      "size",
      "section-cap",
      "code-block",
      "log-lines",
      "hash-lines",
      "must-read",
      "changes",
      "overlap",
      "recipe-mismatch",
      "secret-warn",
      "acuity",
      "store-path",
      "approval-standing-words",
      "approval-unchecked",
      "ledger-changed",
      "ledger-carried",
      "ledger-in-copy",
      "ledger-words",
      "ledger-retired",
      "ledger-withheld",
      "ledger-unnumbered",
      "ledger-restored",
      "ledger-newer",
      "ledger-missing",
      "approval-dropped"
    ],
    "repo_mode_only": [
      "private-path"
    ]
  },
  "private_path_classes": [
    {
      "id": "claude-projects",
      "re": "(~|\\$HOME|\\$\\{HOME\\})/\\.claude/projects/"
    },
    {
      "id": "claude-jsonl",
      "re": "(~|\\$HOME|\\$\\{HOME\\})/\\.claude/[^\\s'\"`]*\\.jsonl"
    },
    {
      "id": "other-home",
      "re": "(/[U]sers/[^/\\s'\"`]+/|/[h]ome/[^/\\s'\"`]+/|[A-Za-z]:\\\\{1,2}[U]sers\\\\{1,2}[^\\\\\\s'\"`]+\\\\)"
    },
    {
      "id": "probe-tmp",
      "re": "(/private/tmp/claude-|/tmp/claude-|\\$TMPDIR/claude-|\\$\\{TMPDIR\\}/claude-)"
    }
  ],
  "wait": {
    "cond_res": {
      "pid-exit": "^pid-exit:([0-9]+)(@([0-9]+))?$",
      "file": "^file:((?:\\\\\\\\\\?\\\\)?[A-Za-z]:[\\\\/][^:]*|[^:]+)$",
      "marker": "^marker:((?:\\\\\\\\\\?\\\\)?[A-Za-z]:[\\\\/][^:]*|[^:]+):(.+)$",
      "exit": "^exit:((?:\\\\\\\\\\?\\\\)?[A-Za-z]:[\\\\/][^:]*|[^:]+)$"
    },
    "guard_res": {
      "pid": "^pid:([0-9]+)(@([0-9]+))?$",
      "file": "^file:((?:\\\\\\\\\\?\\\\)?[A-Za-z]:[\\\\/][^:]*|[^:]+)$"
    },
    "max_default_s": 270,
    "max_range_s": [
      0,
      7200
    ],
    "main_max_s": 1740,
    "subagent_bash_timeout_ms": 300000,
    "marker_regex_max_chars": 200,
    "marker_regex_forbidden": [
      "(?{",
      "(??{",
      "(*"
    ],
    "alarm_slack_s": 5,
    "match_text_max_chars": 120,
    "first_scan_max_bytes": 268435456,
    "exit_codes": {
      "done": 0,
      "refused": 3,
      "pending": 10,
      "stalled": 11,
      "ended": 12,
      "overdue": 13,
      "usage": 64,
      "internal": 70
    },
    "exit_markers": [
      {
        "id": "echo",
        "re": "^__exit (-?[0-9]+)$",
        "active": true
      },
      {
        "id": "runtime",
        "re": "^\\[exited with code (-?[0-9]+)\\]$",
        "active": true
      },
      {
        "id": "killed",
        "re": "^\\[killed\\]$",
        "active": true,
        "means": "killed"
      }
    ],
    "end_suffix": "; echo \"__exit $?\"",
    "inflight_probe_cmd": "<store> wait --for <spec> --max 0"
  },
  "frontmatter_kinds": [
    "handoff",
    "compact-summary",
    "subagent-summary"
  ],
  "writers": [
    "handoff",
    "mod",
    "postcompact",
    "postcompact-fallback"
  ],
  "evidence_statuses": [
    "copied",
    "dup",
    "ref-only",
    "redacted",
    "withheld",
    "missing"
  ],
  "manifest_columns": [
    "copy_path",
    "origin",
    "bytes",
    "sha256",
    "mtime",
    "copied_at",
    "mode",
    "scan",
    "regen_cmd",
    "meaning"
  ],
  "manifest_scan": [
    "full",
    "excerpt",
    "ref-only",
    "withheld",
    "redacted"
  ],
  "receipts": {
    "wrote": "Wrote handoff to: ",
    "refused_lint_re": "^REFUSED: lint \\([0-9]+ blocking\\); draft kept at .+$",
    "refused_re": "^REFUSED: .+$"
  },
  "secret_rules": [
    {
      "id": "pem",
      "class": "HARD",
      "re": "-----BEGIN ([A-Z0-9 ]+)-----(?:(?:(?!-----BEGIN )[\\s\\S])*?-----END \\1-----|(?:(?:\\r?\\n|(?:\\\\r)?\\\\n)[ \\t]*(?:[A-Za-z0-9+/=]+|(?:Proc-Type|DEK-Info|Version|Comment|Hash|Charset): [^\\r\\n\\\\\"]*)?(?=[\\r\\n\\\\\"']|$))*)"
    },
    {
      "id": "aws-key-id",
      "class": "HARD",
      "re": "\\b(AKIA|ASIA)[0-9A-Z]{16}\\b"
    },
    {
      "id": "github-token",
      "class": "HARD",
      "re": "\\bgh[pousr]_[A-Za-z0-9]{36,}"
    },
    {
      "id": "github-pat",
      "class": "HARD",
      "re": "\\bgithub_pat_[A-Za-z0-9_]{50,}"
    },
    {
      "id": "gitlab-token",
      "class": "HARD",
      "re": "\\bglpat-[A-Za-z0-9_-]{20,}"
    },
    {
      "id": "slack-token",
      "class": "HARD",
      "re": "\\bxox[abposr]-[A-Za-z0-9-]{10,}"
    },
    {
      "id": "anthropic-key",
      "class": "HARD",
      "re": "\\bsk-ant-[A-Za-z0-9_-]{20,}"
    },
    {
      "id": "openai-key",
      "class": "HARD",
      "re": "\\bsk-(proj-)?[A-Za-z0-9]{20,}"
    },
    {
      "id": "google-api-key",
      "class": "HARD",
      "re": "\\bAIza[0-9A-Za-z_-]{35}"
    },
    {
      "id": "stripe-key",
      "class": "HARD",
      "re": "\\b[rs]k_live_[A-Za-z0-9]{20,}"
    },
    {
      "id": "npm-token",
      "class": "HARD",
      "re": "\\bnpm_[A-Za-z0-9]{36}\\b"
    },
    {
      "id": "jwt",
      "class": "HARD",
      "re": "\\beyJ[A-Za-z0-9_-]{8,}\\.eyJ[A-Za-z0-9_-]{8,}\\.[A-Za-z0-9_-]{8,}"
    },
    {
      "id": "auth-header",
      "class": "HARD",
      "re": "\\b([Bb]earer|[Bb]asic)[ \\t]+[A-Za-z0-9._~+/-]{16,}=*"
    },
    {
      "id": "url-userinfo",
      "class": "HARD",
      "re": "\\b[A-Za-z][A-Za-z0-9+.-]*://[^/\\s:@]*:[^/\\s@]+@[^/\\s]+"
    },
    {
      "id": "key-value",
      "class": "WARN",
      "re": "([Pp][Aa][Ss][Ss]([Ww][Oo][Rr][Dd]|[Ww][Dd])?|[Ss][Ee][Cc][Rr][Ee][Tt]|[Tt][Oo][Kk][Ee][Nn]|[Kk][Ee][Yy])[\"']?[ \\t]*[=:][ \\t]*[\"']?[^\\s\"',;]{6,}"
    },
    {
      "id": "cloud-key-bare",
      "class": "WARN",
      "re": "(^|[^A-Za-z0-9/+])(?=[A-Za-z0-9/+]{0,39}[A-Z])(?=[A-Za-z0-9/+]{0,39}[a-z])(?=[A-Za-z0-9/+]{0,39}[0-9])[A-Za-z0-9/+]{40}($|[^A-Za-z0-9/+=])",
      "skip_paths": true
    },
    {
      "id": "high-entropy",
      "class": "WARN",
      "re": "(^|[^A-Za-z0-9+/])(?=[A-Za-z0-9+/]{0,200}[0-9])(?=[A-Za-z0-9+/]{0,200}[A-Z])(?=[A-Za-z0-9+/]{0,200}[a-z])[A-Za-z0-9+/]{32,}={0,2}",
      "min_entropy": 4.0,
      "skip_paths": true
    },
    {
      "id": "cookie",
      "class": "WARN",
      "re": "([Ss]et-)?[Cc]ookie\\\\?[\"']?[ \\t]*:[ \\t]*(\\\\?[\"'\\[][ \\t]*)*([^=\\s;\"'\\\\]+=\\\\?\"?[^;\\s\"'\\\\]*(\\\\?\")?;[ \\t]*)*[^=\\s;\"'\\\\]+=\\\\?\"?[^;\\s\"'\\\\]{8,}((\\\\?\")?;[ \\t]*[^=\\s;\"'\\\\]+=\\\\?\"?[^;\\s\"'\\\\]*)*"
    }
  ],
  "deny_names": {
    "globs": [
      ".env*",
      "*.pem",
      "*.key",
      "*.p12",
      "*.pfx",
      "id_rsa*",
      "id_dsa*",
      "id_ecdsa*",
      "id_ed25519*",
      ".netrc",
      ".npmrc",
      ".claude.json",
      ".credentials.json",
      ".bash_history",
      ".zsh_history",
      ".sh_history",
      "fish_history",
      "history.jsonl",
      "*.har",
      "*.sqlite",
      "*.sqlite3",
      "*.heapsnapshot"
    ],
    "except_globs": [
      ".env.example",
      ".env.sample",
      ".env.template",
      ".env.dist",
      ".env.*.example",
      ".env.*.sample",
      ".env.*.template",
      ".env.*.dist"
    ]
  },
  "log_like_globs": [
    "*.log",
    "*.json",
    "*.jsonl",
    "*.ndjson",
    "*.output"
  ],
  "clutter_classes": [
    {
      "id": "abs-path-line",
      "re": "^[ \\t]*([-*][ \\t]+)?(/|~/)[^ \\t]+[ \\t]*$"
    },
    {
      "id": "code-block",
      "re": "^[ \\t]*(```|~~~)",
      "max_lines": 5
    },
    {
      "id": "log-line",
      "re": "^[ \\t]*(\\[?[0-9]{4}-[0-9]{2}-[0-9]{2}[T ][0-9]{2}:[0-9]{2}|\\[?(TRACE|DEBUG|INFO|WARN|WARNING|ERROR|FATAL|CRITICAL)\\]?[ :])"
    },
    {
      "id": "stack-line",
      "re": "^([ \\t]+at [^ ]+.*[(:][0-9]+|[ \\t]*File \"[^\"]+\", line [0-9]+|Traceback \\(most recent call last\\)|[ \\t]*(from )?[^ \\t]+\\.[a-z]+:[0-9]+:in )"
    },
    {
      "id": "arithmetic-line",
      "re": "^[ \\t]*([-*][ \\t]+)?[0-9][0-9.,_]*([ \\t]*[-+*/×x÷][ \\t]*[0-9][0-9.,_]*)+[ \\t]*=[ \\t]*[-+]?[0-9]"
    },
    {
      "id": "hash-run",
      "re": "^[ \\t]*([-*][ \\t]+)?`?[0-9a-f]{7,64}`?([ \\t]|$)",
      "min_run": 4
    },
    {
      "id": "tmp-path",
      "re": "(^|[\\s'\"(=:`])(/tmp/|/private/tmp/|/var/folders/|/private/var/folders/|\\$TMPDIR/|\\$\\{TMPDIR\\}/|[^\\s'\"`]*/scratchpad/|[^\\s'\"`]*/tasks/[^/\\s'\"`]+\\.output)"
    }
  ],
  "outward_classes": [
    {
      "id": "env-write",
      "re": "\\b(gh|glab)[ \\t]+(secret|variable)[ \\t]+(set|delete|remove)\\b|\\bheroku[ \\t]+config:(set|unset)\\b|\\bvercel[ \\t]+env[ \\t]+(add|rm)\\b|\\bfly(ctl)?[ \\t]+secrets[ \\t]+(set|unset|import)\\b|\\bkubectl[ \\t]+(create|delete)[ \\t]+(secret|configmap)\\b|\\baws[ \\t]+(ssm[ \\t]+(put|delete)-parameter|secretsmanager[ \\t]+(create|put|update|delete)-secret(-value)?)\\b"
    },
    {
      "id": "infra-write",
      "re": "\\b(terraform|tofu)[ \\t]+(apply|destroy|import|state[ \\t]+(rm|mv|push))\\b|\\bpulumi[ \\t]+(up|destroy)\\b|\\bkubectl[ \\t]+(apply|create|delete|patch|replace|scale|rollout|set|edit|drain|cordon|uncordon|taint)\\b|\\bhelm[ \\t]+(install|upgrade|uninstall|rollback)\\b|\\baws[ \\t]+cloudformation[ \\t]+(deploy|create-stack|update-stack|delete-stack)\\b"
    },
    {
      "id": "push",
      "re": "\\bgit\\b.*\\bpush\\b"
    },
    {
      "id": "force-push",
      "re": "\\bgit\\b.*\\bpush\\b.*(--force|--force-with-lease|[ \\t]-[A-Za-z]*f\\b|[ \\t]\\+[^ \\t]+)"
    },
    {
      "id": "mr-write",
      "re": "\\b(gh[ \\t]+(pr|issue)[ \\t]+(create|merge|close|reopen|comment|edit|review|ready)|glab[ \\t]+(mr|issue)[ \\t]+(create|merge|close|reopen|note|update|approve))\\b"
    },
    {
      "id": "http-write",
      "re": "\\b(curl\\b.*([ \\t](-X|--request)[ \\t]*(POST|PUT|PATCH|DELETE)\\b|[ \\t](-d|--data[a-z-]*|-F|--form|-T|--upload-file)\\b)|wget\\b.*--(post|method)|gh[ \\t]+api\\b.*([ \\t](-X|--method)[ \\t]*(POST|PUT|PATCH|DELETE)|[ \\t](-f|-F|--field|--raw-field|--input)\\b))"
    },
    {
      "id": "deploy",
      "re": "\\b(deploy|kubectl[ \\t]+(apply|create|delete|patch|replace|rollout|scale|set|edit)|helm[ \\t]+(install|upgrade|uninstall|rollback)|terraform[ \\t]+(apply|destroy|import)|tofu[ \\t]+(apply|destroy))\\b"
    },
    {
      "id": "publish",
      "re": "\\b((npm|yarn|pnpm)[ \\t]+publish|gem[ \\t]+push|twine[ \\t]+upload|cargo[ \\t]+publish|docker[ \\t]+push|gh[ \\t]+release[ \\t]+(create|upload|edit))\\b"
    },
    {
      "id": "history-rewrite",
      "re": "\\bgit\\b.*\\b(rebase|filter-branch|filter-repo|commit[ \\t]+.*--amend|reset[ \\t]+.*--hard|update-ref[ \\t]+-d)\\b"
    },
    {
      "id": "recursive-delete",
      "re": "\\b(rm[ \\t]+(-[A-Za-z]*[rR][A-Za-z]*|--recursive)\\b|find\\b.*[ \\t]-delete\\b|git[ \\t]+(.*[ \\t])?clean\\b|rsync\\b.*--delete)"
    },
    {
      "id": "mcp-write",
      "re": "^mcp__.+__([A-Za-z]+_)?([Cc]reate|[Uu]pdate|[Dd]elete|[Rr]emove|[Pp]ost|[Ss]end|[Mm]erge|[Pp]ublish|[Ww]rite|[Aa]dd|[Ee]dit|[Cc]omment|[Tt]ransition|[Aa]pprove|[Cc]lose)"
    }
  ],
  "prod_classes": [
    {
      "id": "prod-token",
      "re": "(^|[^A-Za-z0-9])([Pp][Rr][Oo][Dd]|[Pp][Rr][Oo][Dd][Uu][Cc][Tt][Ii][Oo][Nn]|[Pp][Rr][Dd])([^A-Za-z0-9]|$)"
    }
  ],
  "explicit_gate_classes": [
    "deploy",
    "env-write",
    "infra-write",
    "prod-write",
    "protected-push"
  ],
  "protected_branch_re": "^(main|master|trunk|develop|development|stable|staging|gh-pages|prod|production|(prod|production)[/_-].+|releases?([/_-].+)?|hotfix/.+)$",
  "approval_re": "^[-*]?[ \\t]*U-([0-9]+): approval \"(.+?)\"(?: \\(answer to \".+\"\\))? — action (.+?) · targets (.+?) · (once|standing( \\([^)]*\\))?) · (not yet used|used [0-9]{4}-[0-9]{2}-[0-9]{2} [0-9]{2}:[0-9]{2} [+-][0-9]{4})( · given .+)?$",
  "approval_context_re": "^[-*]?[ \\t]*U-([0-9]+): approval \"(.+?)\"( \\(answer to \".+\"\\))? — action (.+?) · targets (.+?) ; context only, not valid here; re-ask( · denied [^·]+?)?( · given .+)?$",
  "standing_words_re": "(?:^|[^a-z'-])(?:(?:don'?t|do not) ask(?: me)? again|no need to ask|(?:don'?t|do not) need to ask|feel free to|from now on|without asking(?: me)?|standing|until (?:further notice|i say (?:so|otherwise|stop)|i tell you otherwise|revoked)|(?:whenever|any ?time) (?:you (?:want|like|need)|needed|necessary))(?=$|[^a-z'-])",
  "risk_classes": [
    {
      "id": "gate",
      "from": "explicit_gate_classes"
    },
    {
      "id": "outward",
      "from": "outward_classes"
    },
    {
      "id": "production",
      "from": "prod_classes"
    },
    {
      "id": "credential-value",
      "from": "secret_rules"
    },
    {
      "id": "credential-read",
      "re": "(~|\\$HOME|\\$\\{HOME\\})/\\.(ssh|aws|kube|docker|gnupg|config/gh)(/|\\b)|(^|[\\s/'\\\"=])\\.env(?!\\.(example|sample|template|dist)\\b)[A-Za-z0-9_.-]*($|[\\s'\\\";|&)])|\\.(netrc|npmrc|pypirc|pgpass|git-credentials)\\b|\\b(id_rsa|id_dsa|id_ecdsa|id_ed25519)\\b|\\.(pem|key|p12|pfx|keystore|jks|p8|ppk)($|[\\s'\\\";|&)])|\\bcredentials(\\.json)?\\b|(^|[\\s/'\\\"=])\\.?[A-Za-z_]*_history\\b|\\bhistory\\.jsonl\\b|/proc/|\\.git/config\\b|\\b(security[ \\t]+find-(generic|internet)-password|op[ \\t]+(read|item[ \\t]+get)|pass[ \\t]+show)\\b"
    },
    {
      "id": "network",
      "re": "[A-Za-z][A-Za-z0-9+.-]*://|(^|[;&|(][ \\t]*)(sudo[ \\t]+)?([A-Za-z_][A-Za-z0-9_]*=[^ \\t]*[ \\t]+)*(curl|wget|ssh|scp|sftp|ftp|telnet|nc|ncat|socat|aws|gcloud|gsutil|az|kubectl|helm|terraform|tofu|pulumi|gh|glab|heroku|vercel|fly|flyctl|doctl|npx)\\b|\\brsync\\b[^|;&]*[ \\t][^ \\t:/]+:|\\bgit\\b[^|;&]*[ \\t](fetch|pull|push|clone|ls-remote|submodule[ \\t]+update|remote[ \\t]+update)\\b|\\bdocker[ \\t]+(pull|push|login|run|build|compose[ \\t]+(pull|up|build))\\b|\\b(npm|pnpm)[ \\t]+(install|i|ci|add|update|publish|view|info|audit|outdated)\\b|\\byarn([ \\t]+(install|add|upgrade|publish|info|audit)\\b|[ \\t]*$)|\\bpip[0-9.]*[ \\t]+(install|download)\\b|\\b(gem|bundle|bundler)[ \\t]+(install|update|push|fetch|outdated)\\b|\\bcargo[ \\t]+(install|update|publish|fetch|search)\\b|\\bgo[ \\t]+(get|install|mod[ \\t]+download)\\b|\\bbrew[ \\t]+(install|upgrade|update|fetch)\\b"
    },
    {
      "id": "opaque",
      "re": "'|\\$\\(|`|<\\(|>\\(|(^|[;&|(][ \\t]*)(eval|source|exec|\\.)[ \\t]|\\b(sh|bash|zsh|dash|ksh|fish)[ \\t]+-[a-z]*[cs]\\b|\\|[ \\t]*(sudo[ \\t]+)?(env[ \\t]+)?(sh|bash|zsh|dash|ksh|fish|python[0-9.]*|perl|ruby|node|php|osascript|xargs)\\b|\\bbase64[ \\t]+(-d|--decode|-D)\\b|\\bxxd[ \\t]+-r\\b|\\b(python[0-9.]*|perl|ruby|node|php)[ \\t]+-[a-zA-Z]*[ce]\\b"
    },
    {
      "id": "write-outside",
      "from": "code"
    },
    {
      "id": "read-outside",
      "from": "code"
    },
    {
      "id": "not-read-only",
      "from": "code"
    }
  ],
  "readonly_cmd_re": "^(?![^\\n]*[<>$`*?\\[])(?![^\\n]*(\\\\|[^ \\t\\n=]\\\"[^ \\t\\n]|\\\"-))(?![^\\n]*\\{[^}]*(,|\\.\\.))(?![^\\n]*(^|[ \\t=\\\"'])(~|/|\\.\\.(/|$|[ \\t\\\"'])))(git([ \\t]+-C[ \\t]+[^ \\t]+)?[ \\t]+((status|log|diff|show|blame|rev-parse|ls-files|ls-tree|describe|shortlog|grep|cat-file|show-ref|merge-base|rev-list|worktree[ \\t]+list|stash[ \\t]+list)(?![^\\n]*[ \\t][\\\"']?(-[A-Za-z0-9]*O|--output|--op|--ext-diff|--textconv|--filters|--no-index))([ \\t]|$)|reflog(?![ \\t]+(?!show\\b)[a-z])([ \\t]|$)|(branch([ \\t]+(-a|-r|-v|-vv|--list|--all|--show-current|--contains|--merged|--no-merged))*|tag([ \\t]+(-l|--list))*|remote([ \\t]+-v)?)[ \\t]*$)|(rg|grep|egrep|fgrep)(?![^\\n]*[ \\t][\\\"']?(--pre|--hostname-bin|--follow|--der|-[A-Za-z0-9]*[LRS]))([ \\t]|$)|sort(?![^\\n]*[ \\t][\\\"']?(-[A-Za-z]*o|--o|--co|--fil))([ \\t]|$)|tree(?![^\\n]*[ \\t][\\\"']?(-[A-Za-z]*[oRl]|--fromfile))([ \\t]|$)|uniq([ \\t]+-[A-Za-z0-9-]+)*([ \\t]+[^- \\t][^ \\t]*)?[ \\t]*$|file(?![^\\n]*[ \\t][\\\"']?-[A-Za-z]*C)([ \\t]|$)|date(?![^\\n]*[ \\t][\\\"']?(-[A-Za-z]*s|--s))([ \\t]|$)|(ls|du)(?![^\\n]*[ \\t][\\\"']?(-[A-Za-z0-9]*L|--der))([ \\t]|$)|diff(?![^\\n]*[ \\t][\\\"']?(-[A-Za-z0-9]*r|--rec))([ \\t]|$)|(cat|head|tail|wc|stat|pwd|which|type|df|sha256sum|shasum|md5|md5sum|cut|cmp|basename|dirname|realpath|readlink)([ \\t]|$))",
  "test_build_re": "^make[ \\t]+(?![^ \\t]*([Dd]eploy|[Rr]elease|[Pp]ublish|[Pp]ush|[Ii]nstall|[Pp]rod|[Uu]pload))(test|check|spec|lint|typecheck|build)(-fast|-unit|_unit|:unit|-quick)?([ \\t]+(-j[0-9]*|-[kqsv]+|--(keep-going|silent|quiet|verbose|trace|info|stacktrace|offline|no-daemon|continue)|V=1|VERBOSE=1))*[ \\t]*$|^((npm|pnpm|yarn)[ \\t]+run|yarn|pnpm)[ \\t]+(?![^ \\t]*([Dd]eploy|[Rr]elease|[Pp]ublish|[Pp]ush|[Ii]nstall|[Pp]rod|[Uu]pload))(test|check|spec|lint|typecheck|build)(-fast|-unit|_unit|:unit|-quick)?([ \\t]+(-j[0-9]*|-[kqsv]+|--(keep-going|silent|quiet|verbose|trace|info|stacktrace|offline|no-daemon|continue)))*[ \\t]*$|^(rake|bundle[ \\t]+exec[ \\t]+rake|gradle|\\./gradlew)[ \\t]+(?![^ \\t]*([Dd]eploy|[Rr]elease|[Pp]ublish|[Pp]ush|[Ii]nstall|[Pp]rod|[Uu]pload))(test|check|spec|lint|typecheck|build)([ \\t]+(-j[0-9]*|-[kqsv]+|--(keep-going|silent|quiet|verbose|trace|info|stacktrace|offline|no-daemon|continue)))*[ \\t]*$|^(npm|pnpm)[ \\t]+test([ \\t]+(-j[0-9]*|-[kqsv]+|--(keep-going|silent|quiet|verbose|trace|info|stacktrace|offline|no-daemon|continue)))*[ \\t]*$|^cargo[ \\t]+(test|build|check)(?![^\\n]*(^|[ \\t=/])\\.\\.(/|[ \\t]|$))([ \\t]+(-q|-v|-vv|--(quiet|verbose|release|all-targets|workspace|all|lib|bins|tests|locked|offline|frozen|no-fail-fast|all-features|no-default-features)|(-p|--package|--features|-F|--test|--bin|--example)[ \\t=]+[A-Za-z0-9_][A-Za-z0-9_,-]*|(-j|--jobs)[ \\t=]*[0-9]+|[A-Za-z0-9_][A-Za-z0-9_:]*))*([ \\t]+--([ \\t]+(--(nocapture|ignored|include-ignored|exact|quiet|show-output)|--test-threads=[0-9]+|-q|[A-Za-z0-9_][A-Za-z0-9_:]*))*)?[ \\t]*$|^go[ \\t]+(test|vet|build)(?![^\\n]*(^|[ \\t=/])\\.\\.(/|[ \\t]|$))([ \\t]+(--?(v|race|short|cover|failfast|json|x|n|a)|--?(count|timeout|parallel|cpu|p)[ \\t=]+[0-9][0-9a-z.,]*|--?(run|skip|bench)[ \\t=]+[A-Za-z0-9_^/.-]+|--?tags[ \\t=]+[A-Za-z0-9_,.]+|\\./\\.\\.\\.|(\\./)?[A-Za-z0-9_][A-Za-z0-9_./-]*))*[ \\t]*$|^(pytest|python3?[ \\t]+-m[ \\t]+pytest)(?![^\\n]*(^|[ \\t=/])\\.\\.(/|[ \\t]|$))([ \\t]+(-[qvxsl]+|-r[A-Za-z]+|--(lf|ff|nf|sw|last-failed|failed-first|new-first|stepwise|exitfirst|quiet|verbose|showlocals|no-header|strict-markers|collect-only|co)|--(tb|maxfail|durations)=[A-Za-z0-9]+|-n[ \\t]*([0-9]+|auto)|-[km][ \\t]+([A-Za-z0-9_]+|\\\"[A-Za-z0-9_ ]*\\\")|[A-Za-z0-9_.][A-Za-z0-9_./-]*(::[A-Za-z0-9_.\\[\\]-]+)*))*[ \\t]*$",
  "notice": {
    "id": "watcher-1",
    "version": 1,
    "text": "afk-compact: local compaction logs are on (content-free; nothing is sent). To share them: /afk-compact:report. To turn them off: set watcher to false in /config."
  },
  "clamp": {
    "native_offset": 33000,
    "min_target": 120000,
    "reserve_base": 52000,
    "reserve_no_handoff": 100000,
    "window_floor": 100000,
    "soft_ratio": 0.8,
    "target_num": 2,
    "target_den": 3,
    "handoff_tokens_min": 20000,
    "handoff_tokens_max": 150000,
    "target_room": 100000,
    "nudge_room": 52000
  },
  "alert_texts": {
    "A-01": "summary copy missing",
    "A-02": "unshaped or truncated shaped compaction",
    "A-03": "scope leak",
    "A-04": "fabricated check lines",
    "A-05": "compaction outside the band",
    "A-06": "cold large compaction",
    "A-07": "thrash",
    "A-08": "nudge unresolved",
    "A-09": "ledger loss",
    "A-10": "summary growth",
    "A-11": "stalled background item",
    "A-12": "outward action without consent",
    "A-13": "session-id canary",
    "A-14": "slow resume",
    "A-15": "version, arm or hook-surface change",
    "A-16": "afk-compact: the plugin's compaction hook was skipped by a managed plugin (possibly in a subagent); the classic hooks shaped and saved it.",
    "A-17": "failed or blocked compaction",
    "A-18": "auto-continue stopped",
    "A-19": "auto-continue cap breached",
    "A-20": "workflow stopped after compaction",
    "A-21": "secret-shaped content in a summary or copy",
    "A-22": "heal on an unproven relation",
    "A-23": "resume block missing, doubled or degraded",
    "A-24": "storage growth",
    "A-25": "watcher unhealthy",
    "A-26": "plugin layers not running",
    "A-27": "auto-continue without a nudge",
    "A-28": "compaction or handoff turn read cold",
    "A-29": "idle compaction not shaped",
    "A-30": "a limit ruling at risk reached the model only as an id",
    "A-31": "a reply or an outward call stated a ruling value the owner replaced"
  }
} as const
