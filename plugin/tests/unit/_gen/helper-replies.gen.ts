// GEN by tools/helper-replies-gen from real helper runs (BT-05). Do not edit; run the tool.
// Strings are kept in parts split at the plugin name: join the parts with a name.
// $PLUGIN stands for the plugin folder, $TMP for the run's temp dir and ~ for its HOME.

export type RecordedReply = { name: string; argv: readonly (readonly string[])[]; exitCode: number; stdout: readonly string[]; stdin?: readonly string[] }

export const REPLY_SID = "5e55a001-0c0f-4f1e-9a00-00000000a001"
export const REPLY_NONCE = "1a2b3c4d"

/** Files the calls read, by recorded path (parts split at the name). */
export const REPLY_INPUTS: Readonly<Record<string, readonly string[]>> = {
 "$TMP/summary.txt": [
  "<summary>\n\u27ea",
  " v1 n=1a2b3c4d s=main\u27eb\n# LAB-42 \u2014 retry in progress\n## Resume here\nStatus: active\n\u27ea/",
  " n=1a2b3c4d\u27eb\n</summary>\n"
 ],
 "$TMP/summary-trailer.txt": [
  "<summary>\n\u27ea",
  " v1 n=1a2b3c4d s=main\u27eb\n# LAB-42 \u2014 retry in progress\n## Resume here\nStatus: active\n\u27ea/",
  " n=1a2b3c4d\u27eb\nA closing line the summary itself does not hold.\n</summary>\n"
 ]
}

export const HELPER_REPLIES: readonly RecordedReply[] = [
 {
  "name": "ident",
  "argv": [
   [
    "ident"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "{\"pid\":424242,\"pid_lstart\":\"Tue Oct 21 09:00:00 2026\",\"execpath_version\":null,\"watch\":\"~/.local/state/",
   "/handoffs/.watch\",\"restart\":\"off\",\"restart_reports\":[]}\n"
  ]
 },
 {
  "name": "prev-copy-none",
  "argv": [
   [
    "prev-copy"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--actor"
   ],
   [
    "main"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "none\n"
  ]
 },
 {
  "name": "dispatch-ok",
  "argv": [
   [
    "dispatch"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ],
   [
    "--actor"
   ],
   [
    "main"
   ],
   [
    "--trigger"
   ],
   [
    "auto"
   ],
   [
    "--channel"
   ],
   [
    "mod-hook"
   ],
   [
    "--resume-pref"
   ],
   [
    "prompt.context"
   ],
   [
    "--tags"
   ],
   [
    "midturn"
   ],
   [
    "--midturn"
   ],
   [
    "true"
   ],
   [
    "--instr-sha8"
   ],
   [
    "9f2c01ab"
   ],
   [
    "--instr-bytes"
   ],
   [
    "3994"
   ],
   [
    "--cc-version"
   ],
   [
    "2.1.306"
   ],
   [
    "--load-id"
   ],
   [
    "l0ad0001"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "ok\n"
  ]
 },
 {
  "name": "dispatch-exists",
  "argv": [
   [
    "dispatch"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ],
   [
    "--actor"
   ],
   [
    "main"
   ],
   [
    "--trigger"
   ],
   [
    "auto"
   ],
   [
    "--channel"
   ],
   [
    "mod-hook"
   ],
   [
    "--resume-pref"
   ],
   [
    "prompt.context"
   ],
   [
    "--tags"
   ],
   [
    "midturn"
   ],
   [
    "--midturn"
   ],
   [
    "true"
   ],
   [
    "--instr-sha8"
   ],
   [
    "9f2c01ab"
   ],
   [
    "--instr-bytes"
   ],
   [
    "3994"
   ],
   [
    "--cc-version"
   ],
   [
    "2.1.306"
   ],
   [
    "--load-id"
   ],
   [
    "l0ad0001"
   ]
  ],
  "exitCode": 3,
  "stdout": [
   "REFUSED: nonce-exists\n"
  ]
 },
 {
  "name": "checkpoint",
  "argv": [
   [
    "checkpoint"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ],
   [
    "--budget-ms"
   ],
   [
    "10000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "{\"checkpoint_ms\":{\"inventory\":0,\"git\":0,\"gsd\":0,\"lane\":0,\"evidence\":0,\"total\":0},\"consent\":{\"unattended_prod_reads\":\"forbid\"},\"evidence_map\":[],\"git\":\"not-git\",\"gsd\":[],\"inventory\":[],\"lane\":null,\"measured_block\":null,\"queued_line\":null,\"timeouts\":[]}\n"
  ]
 },
 {
  "name": "save-copy-saved",
  "argv": [
   [
    "save-copy"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ],
   [
    "--from"
   ],
   [
    "$TMP/summary.txt"
   ],
   [
    "--writer"
   ],
   [
    "mod"
   ],
   [
    "--scope"
   ],
   [
    "main"
   ],
   [
    "--tokens"
   ],
   [
    "612345,41000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "VERDICT ok marker_line=1 sentinel_from_end=1\nSaved copy: ~/.local/state/",
   "/handoffs/work/general/compact/2026-10-21_14-05-12_5e55a001_c1-1a2b3c.md\n"
  ]
 },
 {
  "name": "save-copy-exists",
  "argv": [
   [
    "save-copy"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ],
   [
    "--from"
   ],
   [
    "$TMP/summary.txt"
   ],
   [
    "--writer"
   ],
   [
    "mod"
   ],
   [
    "--scope"
   ],
   [
    "main"
   ],
   [
    "--tokens"
   ],
   [
    "612345,41000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "VERDICT ok marker_line=1 sentinel_from_end=1\nEXISTS: ~/.local/state/",
   "/handoffs/work/general/compact/2026-10-21_14-05-12_5e55a001_c1-1a2b3c.md sha-match\n"
  ]
 },
 {
  "name": "save-copy-exists-trailer",
  "argv": [
   [
    "save-copy"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ],
   [
    "--from"
   ],
   [
    "$TMP/summary-trailer.txt"
   ],
   [
    "--writer"
   ],
   [
    "mod"
   ],
   [
    "--scope"
   ],
   [
    "main"
   ],
   [
    "--tokens"
   ],
   [
    "612345,41000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "VERDICT ok-trailer marker_line=1 sentinel_from_end=2\nEXISTS: ~/.local/state/",
   "/handoffs/work/general/compact/2026-10-21_14-05-12_5e55a001_c1-1a2b3c.md sha-differs-trailer\n"
  ]
 },
 {
  "name": "prev-copy-path",
  "argv": [
   [
    "prev-copy"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--actor"
   ],
   [
    "main"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "~/.local/state/",
   "/handoffs/work/general/compact/2026-10-21_14-05-12_5e55a001_c1-1a2b3c.md\n"
  ]
 },
 {
  "name": "sweep",
  "argv": [
   [
    "sweep"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "TOTAL copied=0 dup=0 ref_only=0 redacted=0 withheld=0 referenced_budget=0\n"
  ]
 },
 {
  "name": "claim-claimed",
  "argv": [
   [
    "claim"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ],
   [
    "--channel"
   ],
   [
    "prompt.context"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "CLAIMED\n"
  ]
 },
 {
  "name": "claim-taken",
  "argv": [
   [
    "claim"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ],
   [
    "--channel"
   ],
   [
    "prompt.submit"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "TAKEN prompt.context\n"
  ]
 },
 {
  "name": "measure",
  "argv": [
   [
    "measure"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--compact"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "git: not a repository\nIn flight: not listed (no sidecar yet)\n"
  ]
 },
 {
  "name": "log",
  "argv": [
   [
    "log"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--json"
   ],
   [
    "{\"v\":1,\"ev\":\"nudge\",\"sid\":\"5e55a001-0c0f-4f1e-9a00-00000000a001\",\"actor\":\"main\",\"writer\":\"mod\"}"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   ""
  ]
 },
 {
  "name": "log-paths",
  "argv": [
   [
    "log"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--stream"
   ],
   [
    "paths"
   ],
   [
    "--json"
   ],
   [
    "{\"v\":1,\"ev\":\"temp_path\",\"path\":\"$TMP/out.log\"}"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   ""
  ]
 },
 {
  "name": "handoff-turn-open",
  "argv": [
   [
    "handoff-turn"
   ],
   [
    "open"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c01"
   ],
   [
    "--reason"
   ],
   [
    "cap"
   ],
   [
    "--max-calls"
   ],
   [
    "34"
   ],
   [
    "--max-tokens"
   ],
   [
    "64000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "ok\n"
  ]
 },
 {
  "name": "handoff-turn-open-exists",
  "argv": [
   [
    "handoff-turn"
   ],
   [
    "open"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c01"
   ],
   [
    "--reason"
   ],
   [
    "cap"
   ],
   [
    "--max-calls"
   ],
   [
    "34"
   ],
   [
    "--max-tokens"
   ],
   [
    "64000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "EXISTS\n"
  ]
 },
 {
  "name": "handoff-turn-supersede",
  "argv": [
   [
    "handoff-turn"
   ],
   [
    "supersede"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c01"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "ok\n"
  ]
 },
 {
  "name": "handoff-turn-supersede-exists",
  "argv": [
   [
    "handoff-turn"
   ],
   [
    "supersede"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c01"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "EXISTS\n"
  ]
 },
 {
  "name": "handoff-turn-supersede-no-ht",
  "argv": [
   [
    "handoff-turn"
   ],
   [
    "supersede"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c09"
   ],
   [
    "--nonce"
   ],
   [
    "1a2b3c4d"
   ]
  ],
  "exitCode": 3,
  "stdout": [
   "REFUSED: no-ht\n"
  ]
 },
 {
  "name": "handoff-state-none",
  "argv": [
   [
    "handoff-state"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c02"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "none\n"
  ]
 },
 {
  "name": "handoff-state-staged",
  "argv": [
   [
    "handoff-state"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c03"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "staged ~/.local/state/",
   "/handoffs/repo/LAB-42/.staging/5e55a001-0a0b0c03 draft=1 finish=<store> publish --stage '~/.local/state/",
   "/handoffs/repo/LAB-42/.staging/5e55a001-0a0b0c03' --slug lab-42 --status in-progress\n"
  ]
 },
 {
  "name": "handoff-state-staged-no-finish",
  "argv": [
   [
    "handoff-state"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c04"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "staged ~/.local/state/",
   "/handoffs/repo/LAB-42/.staging/it's-0a0b0c04 draft=0 finish=none\n"
  ]
 },
 {
  "name": "handoff-state-published",
  "argv": [
   [
    "handoff-state"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c05"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "published ~/.local/state/",
   "/handoffs/repo/LAB-42/2026-10-21_14-05-12_5e55a001_retry.md\n"
  ]
 },
 {
  "name": "handoff-state-publish-failed",
  "argv": [
   [
    "handoff-state"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c06"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "publish-failed ~/.local/state/",
   "/handoffs/repo/LAB-42/2026-10-21_14-05-12_5e55a001_retry-2.md\n"
  ]
 },
 {
  "name": "handoff-state-superseded",
  "argv": [
   [
    "handoff-state"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--ht"
   ],
   [
    "0a0b0c01"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "superseded 1a2b3c4d\n"
  ]
 },
 {
  "name": "log-jobs-caller",
  "argv": [
   [
    "log"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--stream"
   ],
   [
    "jobs"
   ],
   [
    "--stdin"
   ]
  ],
  "exitCode": 3,
  "stdout": [
   "REFUSED: jobs-caller\n"
  ],
  "stdin": [
   "{\"kind\":\"job\",\"task_id\":\"b1x2y3\",\"command\":\"rg -n retry src\",\"cwd\":\"$TMP/work\",\"is_read_only\":true,\"backgrounded\":\"flag\"}\n"
  ]
 },
 {
  "name": "dispatch-handoff-ht",
  "argv": [
   [
    "dispatch"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "2b3c4d5e"
   ],
   [
    "--actor"
   ],
   [
    "main"
   ],
   [
    "--trigger"
   ],
   [
    "auto"
   ],
   [
    "--channel"
   ],
   [
    "mod-hook"
   ],
   [
    "--resume-pref"
   ],
   [
    "prompt.context"
   ],
   [
    "--tags"
   ],
   [
    "midturn"
   ],
   [
    "--midturn"
   ],
   [
    "true"
   ],
   [
    "--instr-sha8"
   ],
   [
    "9f2c01ab"
   ],
   [
    "--instr-bytes"
   ],
   [
    "3994"
   ],
   [
    "--cc-version"
   ],
   [
    "2.1.306"
   ],
   [
    "--load-id"
   ],
   [
    "l0ad0001"
   ],
   [
    "--handoff-ht"
   ],
   [
    "0a0b0c01"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "ok\n"
  ]
 },
 {
  "name": "trial-measure-absent",
  "argv": [
   [
    "trial-measure"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--budget-ms"
   ],
   [
    "7500"
   ],
   [
    "--cc-version"
   ],
   [
    "2.1.306"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "{\"state\":\"absent\",\"why\":null}\n"
  ]
 },
 {
  "name": "trial-save-absent",
  "argv": [
   [
    "trial-save"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "{\"why\":\"absent\",\"written\":false}\n"
  ],
  "stdin": [
   "{\"kind\":\"skip\",\"moment_id\":\"5e55a001-1a2b3c4d\",\"moment\":{\"kind\":\"m3-auto\",\"status\":\"skipped:cold\"}}\n"
  ]
 },
 {
  "name": "restart-gate-off",
  "argv": [
   [
    "restart"
   ],
   [
    "gate"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--route"
   ],
   [
    "fg"
   ],
   [
    "--from"
   ],
   [
    "2.1.311"
   ],
   [
    "--to"
   ],
   [
    "2.1.312"
   ],
   [
    "--model"
   ],
   [
    ""
   ],
   [
    "--seen-mode"
   ],
   [
    "default"
   ],
   [
    "--seen-at"
   ],
   [
    "1792580712000"
   ],
   [
    "--turn-at"
   ],
   [
    "1792580700000"
   ],
   [
    "--now-ms"
   ],
   [
    "1792580712000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "{\"ok\":false,\"why\":\"off\",\"setting\":\"off\",\"route\":\"fg\",\"mode\":null,\"effort\":null,\"job_short\":null,\"token\":null,\"types\":[],\"items\":[],\"launcher\":null}\n"
  ]
 },
 {
  "name": "restart-claim-none",
  "argv": [
   [
    "restart"
   ],
   [
    "claim"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--load-id"
   ],
   [
    "l0ad0001"
   ],
   [
    "--now-ms"
   ],
   [
    "1792580712000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "{\"claimed\":false,\"why\":\"none\",\"route\":null,\"from\":null,\"to\":null,\"continue\":false,\"nonce\":null,\"at\":null,\"refused\":[]}\n"
  ]
 },
 {
  "name": "restart-set-absent",
  "argv": [
   [
    "restart"
   ],
   [
    "set"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "0123456789abcdef"
   ],
   [
    "--state"
   ],
   [
    "cancelled"
   ],
   [
    "--now-ms"
   ],
   [
    "1792580712000"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "{\"ok\":true,\"l\":\"absent\",\"c\":\"absent\",\"why\":null}\n"
  ]
 },
 {
  "name": "restart-respawn-cancel-none",
  "argv": [
   [
    "restart"
   ],
   [
    "respawn-cancel"
   ],
   [
    "--sid"
   ],
   [
    "5e55a001-0c0f-4f1e-9a00-00000000a001"
   ],
   [
    "--nonce"
   ],
   [
    "0123456789abcdef"
   ]
  ],
  "exitCode": 0,
  "stdout": [
   "{\"ok\":true,\"killed\":false,\"note\":false}\n"
  ]
 }
]

/** `auto` steps on one record each: the verb, its --json, the reply. In this order, on one record a walk. */
export const AUTO_WALKS: readonly (readonly (readonly [string, string, string])[])[] = [
 [
  ["sent", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792581112000,\"max\":2,\"rnd\":\"00000000\",\"id\":\"c-0\",\"token\":\"00000000\",\"at\":1792581112000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792581512000,\"max\":2,\"rnd\":\"00000001\",\"id\":\"c-0\",\"token\":\"00000001\",\"at\":1792581512000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["settle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792581572000,\"max\":2,\"rnd\":\"00000002\",\"id\":\"c-0\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792585272000,\"max\":2,\"rnd\":\"00000003\",\"id\":\"c-3\",\"kind\":\"continue\",\"gen\":1,\"after\":null}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792585332000,\"max\":2,\"rnd\":\"00000004\",\"id\":\"c-3\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00000003\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792585392000,\"max\":2,\"rnd\":\"00000005\",\"id\":\"c-3\",\"token\":\"00000003\",\"at\":1792585392000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["turn", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792585792000,\"max\":2,\"rnd\":\"00000006\",\"open\":{\"turn\":0,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792586692000,\"max\":2,\"rnd\":\"00000007\",\"id\":\"c-3\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586692000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586692000,\"gen\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586692000,\"state\":\"reserved\",\"token\":\"00000007\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1},\"token\":\"00000007\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792587592000,\"max\":2,\"rnd\":\"00000008\",\"id\":\"c-3\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00000007\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792587592000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586692000,\"gen\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586692000,\"state\":\"sending\",\"token\":\"00000007\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792588492000,\"max\":2,\"rnd\":\"00000009\",\"id\":\"c-3\",\"token\":\"00000007\",\"at\":1792588492000,\"failed\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792603492000,\"max\":2,\"rnd\":\"0000000a\",\"reason\":\"thrash\",\"gen\":0,\"left\":null}", "{\"due\":1792604392000,\"halted\":\"thrash\",\"r\":\"paused\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792618492000,\"max\":2,\"rnd\":\"0000000b\",\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792618892000,\"max\":2,\"rnd\":\"0000000c\",\"id\":\"p-0000000a\",\"token\":\"0000000c\",\"drop\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792619292000,\"max\":2,\"rnd\":\"0000000d\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":6,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792619692000,\"max\":2,\"rnd\":\"0000000e\",\"gen\":0,\"turns\":2,\"noted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":7,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792623392000,\"max\":2,\"rnd\":\"0000000f\",\"id\":\"c-3\",\"token\":\"00000007\",\"at\":1792623392000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":7,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792623393000,\"max\":2,\"rnd\":\"00000010\",\"gen\":1,\"turns\":0,\"verdict\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":8,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792623793000,\"max\":2,\"rnd\":\"00000011\",\"gen\":0,\"turns\":1,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":8,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792627493000,\"max\":2,\"rnd\":\"00000012\",\"id\":\"p-0000000a\",\"token\":\"00000012\",\"at\":1792627493000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":8,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792627494000,\"max\":2,\"rnd\":\"00000013\",\"take\":0}", "{\"open\":{\"dialogs\":[],\"turn\":1},\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":9,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792627495000,\"max\":2,\"rnd\":\"00000014\",\"reason\":\"thrash\",\"gen\":0,\"left\":null}", "{\"r\":\"on\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":9,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792627895000,\"max\":2,\"rnd\":\"00000015\",\"reason\":\"2-nonok\",\"gen\":0,\"left\":null}", "{\"r\":\"on\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":9,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["turn", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792627896000,\"max\":2,\"rnd\":\"00000016\",\"open\":{\"turn\":0,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":10,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792628296000,\"max\":2,\"rnd\":\"00000017\",\"id\":\"c-3\",\"token\":\"00000007\",\"at\":1792628296000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":10,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792631996000,\"max\":2,\"rnd\":\"00000018\",\"open\":{\"turn\":0,\"dialogs\":[\"ag1\"]},\"left\":\"finished\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":11,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792632396000,\"max\":2,\"rnd\":\"00000019\",\"gen\":0,\"turns\":2,\"noted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":11,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792636096000,\"max\":2,\"rnd\":\"0000001a\",\"id\":\"p-0000000a\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":11,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792636156000,\"max\":2,\"rnd\":\"0000001b\",\"reason\":\"thrash\",\"gen\":0,\"left\":null}", "{\"r\":\"on\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":11,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792639856000,\"max\":2,\"rnd\":\"0000001c\",\"id\":\"p-0000000a\",\"kind\":\"resume\",\"gen\":0,\"after\":\"planned\",\"due\":1792639856500,\"open\":{\"turn\":1,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":11,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792639916000,\"max\":2,\"rnd\":\"0000001d\",\"gen\":0,\"turns\":1,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792640816000,\"max\":2,\"rnd\":\"0000001e\",\"id\":\"p-0000000a\",\"kind\":\"resume\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792655816000,\"max\":2,\"rnd\":\"0000001f\",\"id\":\"p-0000000a\",\"gen\":0,\"kind\":\"continue\",\"token\":\"0000001e\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792656216000,\"max\":2,\"rnd\":\"00000020\",\"id\":\"p-0000000a\",\"token\":\"0000001e\",\"at\":1792656216000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["turn", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792656616000,\"max\":2,\"rnd\":\"00000021\",\"open\":{\"turn\":1,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792656617000,\"max\":2,\"rnd\":\"00000022\",\"id\":\"p-0000000a\",\"kind\":\"resume\",\"gen\":1,\"after\":\"planned\",\"due\":1792656617500,\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792603492000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792604392000,\"gen\":0,\"id\":\"p-0000000a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792604392000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["lift", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792657017000,\"max\":2,\"rnd\":\"00000023\"}", "{\"lifted\":\"thrash\",\"r\":\"ok\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792660717000,\"max\":2,\"rnd\":\"00000024\",\"id\":\"c-36\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":null,\"at\":1792660717000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792660717000,\"gen\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792660717000,\"state\":\"reserved\",\"token\":\"00000024\"},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1},\"token\":\"00000024\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792660777000,\"max\":2,\"rnd\":\"00000025\",\"id\":\"c-36\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00000024\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":null,\"at\":1792660777000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792660717000,\"gen\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792660717000,\"state\":\"sending\",\"token\":\"00000024\"},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792660778000,\"max\":2,\"rnd\":\"00000026\",\"id\":\"c-36\",\"token\":\"00000024\",\"at\":1792660778000,\"failed\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0},{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792660838000,\"max\":2,\"rnd\":\"00000027\",\"gen\":0,\"turns\":2,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0},{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792660898000,\"max\":2,\"rnd\":\"00000028\",\"gen\":0,\"turns\":2,\"noted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0},{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792675898000,\"max\":2,\"rnd\":\"00000029\",\"reason\":\"cap\",\"gen\":0,\"left\":null}", "{\"due\":1792676798000,\"halted\":\"cap\",\"r\":\"paused\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"cap\",\"since\":1792675898000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792676798000,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792676798000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0},{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["turn", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792676298000,\"max\":2,\"rnd\":\"0000002a\",\"open\":{\"turn\":0,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"cap\",\"since\":1792675898000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792676798000,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792676798000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":19,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0},{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["settle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792677198000,\"max\":2,\"rnd\":\"0000002b\",\"id\":\"p-00000029\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792657017000,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"cap\",\"since\":1792675898000,\"spent\":0},\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792676798000,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792676798000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":19,\"sends\":[{\"at\":1792588492000,\"day\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"open\":0},{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["lift", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792692198000,\"max\":2,\"rnd\":\"0000002c\"}", "{\"lifted\":\"cap\",\"r\":\"ok\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":20,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792707198000,\"max\":2,\"rnd\":\"0000002d\",\"id\":\"p-00000029\",\"gen\":1,\"kind\":\"continue\",\"token\":\"0000002d\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":20,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792722198000,\"max\":2,\"rnd\":\"0000002e\",\"id\":\"p-00000029\",\"token\":\"0000002e\",\"at\":1792722198000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":20,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792725898000,\"max\":2,\"rnd\":\"0000002f\",\"id\":\"p-00000029\",\"kind\":\"resume\",\"gen\":0,\"after\":\"planned\",\"due\":1792725898500,\"open\":{\"turn\":1,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792740898000,\"max\":2,\"rnd\":\"00000030\",\"take\":1}", "{\"r\":\"mine\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792741798000,\"max\":2,\"rnd\":\"00000031\",\"take\":1}", "{\"r\":\"mine\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792745498000,\"max\":2,\"rnd\":\"00000032\",\"gen\":0,\"turns\":2,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792745558000,\"max\":2,\"rnd\":\"00000033\",\"id\":\"p-00000029\",\"kind\":\"resume\",\"gen\":0,\"after\":null,\"due\":1792745558000,\"open\":{\"turn\":0,\"dialogs\":[]}}", "{\"r\":\"taken\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792745958000,\"max\":2,\"rnd\":\"00000034\",\"id\":\"p-00000029\",\"kind\":\"resume\",\"gen\":1,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792745959000,\"max\":2,\"rnd\":\"00000035\",\"id\":\"p-00000029\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00000034\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792746359000,\"max\":2,\"rnd\":\"00000036\",\"id\":\"p-00000029\",\"token\":\"00000034\",\"at\":1792746359000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792746759000,\"max\":2,\"rnd\":\"00000037\",\"take\":1}", "{\"r\":\"mine\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792747659000,\"max\":2,\"rnd\":\"00000038\",\"take\":1}", "{\"open\":{\"dialogs\":[\"ag1\"],\"turn\":1},\"r\":\"ok\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":22,\"sends\":[{\"at\":1792660778000,\"day\":0,\"id\":\"c-36\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792751359000,\"max\":2,\"rnd\":\"00000039\",\"gen\":0,\"turns\":2,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":23,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792751419000,\"max\":2,\"rnd\":\"0000003a\",\"gen\":0,\"turns\":2,\"verdict\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":24,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792755119000,\"max\":2,\"rnd\":\"0000003b\",\"gen\":0,\"turns\":1,\"compacted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792692198000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792725898500,\"gen\":0,\"id\":\"p-00000029\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792725898500,\"state\":\"pending\",\"token\":null},\"open\":{\"l2\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":25,\"sends\":[],\"v\":1}}"],
 ],
 [
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792581112000,\"max\":2,\"rnd\":\"00001000\",\"id\":\"c-0\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792581112000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792581112000,\"gen\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792581112000,\"state\":\"reserved\",\"token\":\"00001000\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1},\"token\":\"00001000\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792581113000,\"max\":2,\"rnd\":\"00001001\",\"id\":\"c-0\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00001000\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792581113000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792581112000,\"gen\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792581112000,\"state\":\"sending\",\"token\":\"00001000\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792596113000,\"max\":2,\"rnd\":\"00001002\",\"id\":\"c-0\",\"token\":\"00001000\",\"at\":1792596113000,\"failed\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792596173000,\"max\":2,\"rnd\":\"00001003\",\"id\":\"c-0\",\"token\":\"00001000\",\"drop\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792599873000,\"max\":2,\"rnd\":\"00001004\",\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792599874000,\"max\":2,\"rnd\":\"00001005\",\"id\":\"c-0\",\"token\":\"00001000\",\"at\":1792599874000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792599934000,\"max\":2,\"rnd\":\"00001006\",\"id\":\"c-0\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"taken\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792614934000,\"max\":2,\"rnd\":\"00001007\",\"reason\":\"cap\",\"gen\":1,\"left\":null}", "{\"due\":null,\"halted\":\"cap\",\"r\":\"paused\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792615334000,\"max\":2,\"rnd\":\"00001008\",\"id\":\"c-0\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792619034000,\"max\":2,\"rnd\":\"00001009\",\"take\":0}", "{\"open\":{\"dialogs\":[],\"turn\":1},\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":6,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["settle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792619035000,\"max\":2,\"rnd\":\"0000100a\",\"id\":\"c-0\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":6,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792619036000,\"max\":2,\"rnd\":\"0000100b\",\"gen\":0,\"turns\":1,\"compacted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792634036000,\"max\":2,\"rnd\":\"0000100c\",\"id\":\"c-0\",\"kind\":\"continue\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"taken\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792634096000,\"max\":2,\"rnd\":\"0000100d\",\"id\":\"c-0\",\"gen\":0,\"kind\":\"continue\",\"token\":\"0000100c\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792634156000,\"max\":2,\"rnd\":\"0000100e\",\"id\":\"c-0\",\"token\":\"0000100c\",\"drop\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792635056000,\"max\":2,\"rnd\":\"0000100f\",\"id\":\"c-0\",\"kind\":\"continue\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"taken\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792638756000,\"max\":2,\"rnd\":\"00001010\",\"id\":\"c-0\",\"gen\":0,\"kind\":\"continue\",\"token\":\"0000100f\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792639156000,\"max\":2,\"rnd\":\"00001011\",\"id\":\"c-0\",\"token\":\"0000100f\",\"at\":1792639156000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792639556000,\"max\":2,\"rnd\":\"00001012\",\"id\":\"c-0\",\"token\":\"0000100f\",\"at\":1792639556000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792639557000,\"max\":2,\"rnd\":\"00001013\",\"id\":\"c-0\",\"kind\":\"continue\",\"gen\":1,\"after\":null,\"due\":1792640457000,\"open\":{\"turn\":1,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792639957000,\"max\":2,\"rnd\":\"00001014\",\"id\":\"c-20\",\"kind\":\"continue\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792643657000,\"max\":2,\"rnd\":\"00001015\",\"id\":\"c-20\",\"token\":\"00001014\",\"at\":1792643657000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792643658000,\"max\":2,\"rnd\":\"00001016\",\"id\":\"c-20\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"cap\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":7,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792647358000,\"max\":2,\"rnd\":\"00001017\",\"reason\":\"2-nonok\",\"gen\":0,\"left\":null}", "{\"halted\":\"2-nonok\",\"r\":\"graver\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792614934000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":8,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["lift", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792647758000,\"max\":2,\"rnd\":\"00001018\"}", "{\"lifted\":\"2-nonok\",\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":9,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792647759000,\"max\":2,\"rnd\":\"00001019\",\"id\":\"c-20\",\"kind\":\"continue\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":1792647759000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792647759000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792647759000,\"state\":\"reserved\",\"token\":\"00001019\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":10,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1},\"token\":\"00001019\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792651459000,\"max\":2,\"rnd\":\"0000101a\",\"id\":\"h-26\",\"gen\":0,\"kind\":\"handoff\",\"token\":\"00001019\"}", "{\"r\":\"taken\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":1792647759000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792647759000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792647759000,\"state\":\"reserved\",\"token\":\"00001019\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":10,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792651460000,\"max\":2,\"rnd\":\"0000101b\",\"id\":\"c-20\",\"token\":\"00001019\",\"at\":1792651460000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":1792647759000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792647759000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792647759000,\"state\":\"reserved\",\"token\":\"00001019\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":10,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792666460000,\"max\":2,\"rnd\":\"0000101c\",\"id\":\"c-20\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00001019\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":1792666460000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792647759000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792647759000,\"state\":\"sending\",\"token\":\"00001019\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":11,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792681460000,\"max\":2,\"rnd\":\"0000101d\",\"id\":\"c-20\",\"token\":\"00001019\",\"at\":1792681460000,\"failed\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0},{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792682360000,\"max\":2,\"rnd\":\"0000101e\",\"id\":\"c-20\",\"token\":\"00001019\",\"at\":1792682360000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792596113000,\"day\":0,\"id\":\"c-0\",\"kind\":\"continue\",\"open\":0},{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792697360000,\"max\":2,\"rnd\":\"0000101f\",\"take\":0}", "{\"r\":\"mine\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792697420000,\"max\":2,\"rnd\":\"00001020\"}", "{\"r\":\"none\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["settle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792712420000,\"max\":2,\"rnd\":\"00001021\",\"id\":\"c-20\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792727420000,\"max\":2,\"rnd\":\"00001022\",\"id\":\"c-20\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00001019\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792727421000,\"max\":2,\"rnd\":\"00001023\",\"id\":\"c-20\",\"kind\":\"digest\",\"gen\":0,\"after\":null,\"due\":1792727421000,\"open\":{\"turn\":1,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792728321000,\"max\":2,\"rnd\":\"00001024\",\"id\":\"c-20\",\"kind\":\"digest\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"taken\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792728721000,\"max\":2,\"rnd\":\"00001025\",\"id\":\"c-20\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00001024\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792743721000,\"max\":2,\"rnd\":\"00001026\",\"id\":\"c-20\",\"token\":\"00001024\",\"at\":1792743721000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792744621000,\"max\":2,\"rnd\":\"00001027\",\"id\":\"c-39\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"taken\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792748321000,\"max\":2,\"rnd\":\"00001028\",\"id\":\"c-39\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00001027\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792748322000,\"max\":2,\"rnd\":\"00001029\",\"gen\":0,\"turns\":0,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792749222000,\"max\":2,\"rnd\":\"0000102a\",\"id\":\"c-39\",\"token\":\"00001027\",\"drop\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792764222000,\"max\":2,\"rnd\":\"0000102b\"}", "{\"r\":\"none\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["lift", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792765122000,\"max\":2,\"rnd\":\"0000102c\"}", "{\"r\":\"none\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792768822000,\"max\":2,\"rnd\":\"0000102d\",\"gen\":0,\"turns\":1,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792768882000,\"max\":2,\"rnd\":\"0000102e\",\"gen\":0,\"turns\":2,\"target\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792768942000,\"max\":2,\"rnd\":\"0000102f\",\"gen\":0,\"turns\":2,\"verdict\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792681460000,\"day\":0,\"id\":\"c-20\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792772642000,\"max\":2,\"rnd\":\"00001030\"}", "{\"r\":\"none\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792773042000,\"max\":2,\"rnd\":\"00001031\",\"id\":\"c-39\",\"token\":\"00001027\",\"drop\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792773102000,\"max\":2,\"rnd\":\"00001032\",\"take\":0}", "{\"r\":\"mine\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792773162000,\"max\":2,\"rnd\":\"00001033\",\"id\":\"c-39\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00001027\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[],\"v\":1}}"],
  ["settle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792773163000,\"max\":2,\"rnd\":\"00001034\",\"id\":\"c-39\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792788163000,\"max\":2,\"rnd\":\"00001035\",\"gen\":0,\"turns\":2,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792727421000,\"gen\":0,\"id\":\"c-20\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792727421000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792788563000,\"max\":2,\"rnd\":\"00001036\",\"id\":\"c-39\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792788563000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792788563000,\"gen\":0,\"id\":\"c-39\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792788563000,\"state\":\"reserved\",\"token\":\"00001036\"},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[],\"v\":1},\"token\":\"00001036\"}"],
  ["settle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792803563000,\"max\":2,\"rnd\":\"00001037\",\"id\":\"c-39\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792788563000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792788563000,\"gen\":0,\"id\":\"c-39\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792788563000,\"state\":\"reserved\",\"token\":\"00001036\"},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[],\"v\":1}}"],
  ["turn", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792818563000,\"max\":2,\"rnd\":\"00001038\",\"open\":{\"turn\":0,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l3\":{\"dialogs\":[\"ag1\"],\"pid\":\"999999991\",\"start\":\"long ago\",\"turn\":0}},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":18,\"sends\":[],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792818564000,\"max\":2,\"rnd\":\"00001039\",\"take\":0}", "{\"open\":{\"dialogs\":[\"ag1\"],\"turn\":1},\"r\":\"ok\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l3\":{\"dialogs\":[\"ag1\"],\"pid\":\"999999991\",\"start\":\"long ago\",\"turn\":0}},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":18,\"sends\":[],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792818565000,\"max\":2,\"rnd\":\"0000103a\",\"id\":\"c-39\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l3\":{\"dialogs\":[\"ag1\"],\"pid\":\"999999991\",\"start\":\"long ago\",\"turn\":0}},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":18,\"sends\":[],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792822265000,\"max\":2,\"rnd\":\"0000103b\",\"id\":\"c-20\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":1792647758000,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l3\":{\"dialogs\":[\"ag1\"],\"pid\":\"999999991\",\"start\":\"long ago\",\"turn\":0}},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":18,\"sends\":[],\"v\":1}}"],
 ],
 [
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792584412000,\"max\":2,\"rnd\":\"00002000\",\"gen\":0,\"turns\":0,\"noted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792584812000,\"max\":0,\"rnd\":\"00002001\",\"id\":\"c-0\",\"token\":\"00002001\",\"at\":1792584812000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792584813000,\"max\":0,\"rnd\":\"00002002\",\"gen\":0,\"turns\":2,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792599813000,\"max\":2,\"rnd\":\"00002003\",\"gen\":0,\"turns\":2,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792600713000,\"max\":3,\"rnd\":\"00002004\",\"gen\":0,\"turns\":2,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792601613000,\"max\":2,\"rnd\":\"00002005\",\"id\":\"c-5\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":null,\"at\":1792601613000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792601613000,\"gen\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792601613000,\"state\":\"reserved\",\"token\":\"00002005\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1},\"token\":\"00002005\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792602513000,\"max\":3,\"rnd\":\"00002006\",\"id\":\"c-5\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00002005\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":null,\"at\":1792602513000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792601613000,\"gen\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792601613000,\"state\":\"sending\",\"token\":\"00002005\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792602514000,\"max\":2,\"rnd\":\"00002007\",\"id\":\"c-5\",\"token\":\"00002005\",\"at\":1792602514000,\"failed\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792602574000,\"max\":3,\"rnd\":\"00002008\",\"id\":\"c-5\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00002005\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792602575000,\"max\":2,\"rnd\":\"00002009\",\"id\":\"c-5\",\"token\":\"00002005\",\"at\":1792602575000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792602635000,\"max\":2,\"rnd\":\"0000200a\",\"id\":\"c-5\",\"token\":\"00002005\",\"at\":1792602635000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792617635000,\"max\":3,\"rnd\":\"0000200b\",\"gen\":0,\"turns\":2,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792617636000,\"max\":2,\"rnd\":\"0000200c\",\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792617637000,\"max\":2,\"rnd\":\"0000200d\",\"gen\":0,\"turns\":0,\"noted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792621337000,\"max\":0,\"rnd\":\"0000200e\",\"id\":\"c-5\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00002005\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792621397000,\"max\":0,\"rnd\":\"0000200f\",\"id\":\"c-5\",\"token\":\"00002005\",\"at\":1792621397000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["settle", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792625097000,\"max\":2,\"rnd\":\"00002010\",\"id\":\"c-5\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792628797000,\"max\":0,\"rnd\":\"00002011\",\"take\":1}", "{\"r\":\"mine\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792643797000,\"max\":3,\"rnd\":\"00002012\",\"id\":\"c-18\",\"kind\":\"continue\",\"gen\":0,\"after\":\"planned\",\"due\":1792643797500,\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792643797500,\"gen\":0,\"id\":\"c-18\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792643797500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":6,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792644697000,\"max\":2,\"rnd\":\"00002013\",\"id\":\"c-19\",\"kind\":\"digest\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":1792644697000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792644697000,\"gen\":0,\"id\":\"c-19\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792644697000,\"state\":\"reserved\",\"token\":\"00002013\"},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":7,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1},\"token\":\"00002013\"}"],
  ["evidence", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792659697000,\"max\":0,\"rnd\":\"00002014\",\"gen\":0,\"turns\":0,\"verdict\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":1792644697000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792644697000,\"gen\":0,\"id\":\"c-19\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792644697000,\"state\":\"reserved\",\"token\":\"00002013\"},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":8,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["turn", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792663397000,\"max\":0,\"rnd\":\"00002015\",\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1},\"l3\":{\"dialogs\":[],\"pid\":\"999999991\",\"start\":\"long ago\",\"turn\":1}},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":9,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792678397000,\"max\":2,\"rnd\":\"00002016\",\"id\":\"c-19\",\"kind\":\"continue\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":1792678397000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792678397000,\"gen\":0,\"id\":\"c-19\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792678397000,\"state\":\"reserved\",\"token\":\"00002016\"},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":10,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1},\"token\":\"00002016\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792679297000,\"max\":0,\"rnd\":\"00002017\",\"id\":\"c-19\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00002016\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":1792679297000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792678397000,\"gen\":0,\"id\":\"c-19\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792678397000,\"state\":\"sending\",\"token\":\"00002016\"},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":11,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792680197000,\"max\":0,\"rnd\":\"00002018\",\"id\":\"c-19\",\"token\":\"00002016\",\"drop\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792678397000,\"gen\":0,\"id\":\"c-19\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792678397000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792680597000,\"max\":2,\"rnd\":\"00002019\",\"id\":\"c-19\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792678397000,\"gen\":0,\"id\":\"c-19\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792678397000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792602514000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792695597000,\"max\":3,\"rnd\":\"0000201a\",\"reason\":\"thrash\",\"gen\":0,\"left\":null}", "{\"due\":1792696497000,\"halted\":\"thrash\",\"r\":\"paused\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792696497000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792699297000,\"max\":0,\"rnd\":\"0000201b\",\"id\":\"c-0\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792696497000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792699298000,\"max\":0,\"rnd\":\"0000201c\",\"id\":\"h-28\",\"gen\":0,\"kind\":\"handoff\",\"token\":\"0000201b\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792696497000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792699358000,\"max\":2,\"rnd\":\"0000201d\",\"id\":\"c-0\",\"token\":\"0000201b\",\"at\":1792699358000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792696497000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792699758000,\"max\":2,\"rnd\":\"0000201e\",\"id\":\"p-0000201a\",\"gen\":0,\"kind\":\"continue\",\"token\":\"0000201e\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792696497000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792699818000,\"max\":2,\"rnd\":\"0000201f\",\"id\":\"p-0000201a\",\"token\":\"0000201f\",\"drop\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792696497000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792699819000,\"max\":0,\"rnd\":\"00002020\",\"id\":\"p-0000201a\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792699819000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792699820000,\"max\":2,\"rnd\":\"00002021\",\"id\":\"p-0000201a\",\"token\":\"00002021\",\"at\":1792699820000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792699819000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792699880000,\"max\":2,\"rnd\":\"00002022\",\"id\":\"c-5\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00002005\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792699819000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792714880000,\"max\":2,\"rnd\":\"00002023\",\"id\":\"c-5\",\"token\":\"00002005\",\"at\":1792714880000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792699819000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792714940000,\"max\":2,\"rnd\":\"00002024\",\"gen\":0,\"turns\":2,\"noted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792699819000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792715000000,\"max\":2,\"rnd\":\"00002025\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792699819000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792715900000,\"max\":3,\"rnd\":\"00002026\",\"take\":0}", "{\"r\":\"other\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792696497000,\"gen\":0,\"id\":\"p-0000201a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792699819000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792716300000,\"max\":0,\"rnd\":\"00002027\",\"how\":\"message\",\"own\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792716360000,\"max\":0,\"rnd\":\"00002028\",\"id\":\"p-0000201a\",\"kind\":\"resume\",\"gen\":1,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792716420000,\"max\":0,\"rnd\":\"00002029\",\"id\":\"p-0000201a\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00002028\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792720120000,\"max\":0,\"rnd\":\"0000202a\",\"id\":\"p-0000201a\",\"token\":\"00002028\",\"at\":1792720120000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792735120000,\"max\":0,\"rnd\":\"0000202b\",\"id\":\"p-0000201a\",\"kind\":\"resume\",\"gen\":2,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792738820000,\"max\":2,\"rnd\":\"0000202c\",\"id\":\"p-0000201a\",\"gen\":1,\"kind\":\"continue\",\"token\":\"0000202b\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792742520000,\"max\":2,\"rnd\":\"0000202d\",\"id\":\"p-0000201a\",\"token\":\"0000202b\",\"at\":1792742520000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792742521000,\"max\":2,\"rnd\":\"0000202e\",\"how\":\"clear\",\"own\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792742522000,\"max\":2,\"rnd\":\"0000202f\",\"id\":\"p-0000201a\",\"token\":\"0000202b\",\"drop\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792742582000,\"max\":3,\"rnd\":\"00002030\",\"id\":\"p-0000201a\",\"kind\":\"resume\",\"gen\":2,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792742583000,\"max\":2,\"rnd\":\"00002031\",\"id\":\"p-0000201a\",\"gen\":3,\"kind\":\"continue\",\"token\":\"00002030\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792746283000,\"max\":0,\"rnd\":\"00002032\",\"id\":\"p-0000201a\",\"token\":\"00002030\",\"drop\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792746683000,\"max\":0,\"rnd\":\"00002033\",\"gen\":3,\"turns\":1,\"target\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792746743000,\"max\":2,\"rnd\":\"00002034\",\"id\":\"p-0000201a\",\"kind\":\"resume\",\"gen\":2,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792746744000,\"max\":2,\"rnd\":\"00002035\",\"id\":\"h-53\",\"gen\":2,\"kind\":\"handoff\",\"token\":\"00002034\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":19,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792746744000,\"day\":0,\"id\":\"h-53\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792750444000,\"max\":2,\"rnd\":\"00002036\",\"id\":\"p-0000201a\",\"token\":\"00002034\",\"at\":1792750444000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":19,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792746744000,\"day\":0,\"id\":\"h-53\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792754144000,\"max\":2,\"rnd\":\"00002037\",\"id\":\"p-0000201a\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"thrash\",\"since\":1792695597000,\"spent\":0},\"nonok\":1,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":19,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792746744000,\"day\":0,\"id\":\"h-53\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792754204000,\"max\":2,\"rnd\":\"00002038\",\"how\":\"exit\",\"own\":1}", "{\"lifted\":\"thrash\",\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":20,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792746744000,\"day\":0,\"id\":\"h-53\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792754264000,\"max\":3,\"rnd\":\"00002039\",\"how\":\"message\",\"own\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792746744000,\"day\":0,\"id\":\"h-53\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792757964000,\"max\":3,\"rnd\":\"0000203a\",\"reason\":\"2-nonok\",\"gen\":4,\"left\":null}", "{\"due\":1792758864000,\"halted\":\"2-nonok\",\"r\":\"paused\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792757964000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792758864000,\"gen\":4,\"id\":\"p-0000203a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792758864000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":22,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792746744000,\"day\":0,\"id\":\"h-53\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792757965000,\"max\":0,\"rnd\":\"0000203b\",\"id\":\"c-59\",\"kind\":\"continue\",\"gen\":4,\"after\":\"planned\",\"due\":1792758865000,\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792757964000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792758864000,\"gen\":4,\"id\":\"p-0000203a\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792758864000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":22,\"sends\":[{\"at\":1792699298000,\"day\":0,\"id\":\"h-28\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792746744000,\"day\":0,\"id\":\"h-53\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
 ],
 [
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792595712000,\"max\":2,\"rnd\":\"00003000\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["lift", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792596112000,\"max\":2,\"rnd\":\"00003001\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792596512000,\"max\":2,\"rnd\":\"00003002\",\"gen\":0,\"turns\":2,\"verdict\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792600212000,\"max\":2,\"rnd\":\"00003003\",\"reason\":\"2-nonok\",\"gen\":0,\"left\":null}", "{\"due\":1792601112000,\"halted\":\"2-nonok\",\"r\":\"paused\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":1,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792600272000,\"max\":2,\"rnd\":\"00003004\",\"gen\":0,\"turns\":0,\"verdict\":0}", "{\"r\":\"on\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792600273000,\"max\":2,\"rnd\":\"00003005\",\"id\":\"p-00003003\",\"token\":\"00003005\",\"at\":1792600273000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792615273000,\"max\":2,\"rnd\":\"00003006\",\"open\":{\"turn\":0,\"dialogs\":[]},\"left\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792615333000,\"max\":2,\"rnd\":\"00003007\",\"reason\":\"cap\",\"gen\":0,\"left\":null}", "{\"r\":\"on\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792619033000,\"max\":2,\"rnd\":\"00003008\",\"id\":\"p-00003003\",\"kind\":\"resume\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792619033000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"reserved\",\"token\":\"00003008\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[],\"v\":1},\"token\":\"00003008\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792619093000,\"max\":2,\"rnd\":\"00003009\",\"id\":\"p-00003003\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00003008\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792619033000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"reserved\",\"token\":\"00003008\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792634093000,\"max\":2,\"rnd\":\"0000300a\",\"id\":\"p-00003003\",\"token\":\"00003008\",\"at\":1792634093000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792619033000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"reserved\",\"token\":\"00003008\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792634094000,\"max\":2,\"rnd\":\"0000300b\",\"gen\":0,\"turns\":2,\"target\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792619033000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"reserved\",\"token\":\"00003008\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792637794000,\"max\":2,\"rnd\":\"0000300c\",\"gen\":1,\"turns\":2,\"target\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":2,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792619033000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"reserved\",\"token\":\"00003008\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792638694000,\"max\":2,\"rnd\":\"0000300d\",\"gen\":1,\"turns\":1,\"verdict\":0}", "{\"r\":\"on\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":3,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792619033000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"reserved\",\"token\":\"00003008\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792639594000,\"max\":2,\"rnd\":\"0000300e\",\"gen\":0,\"turns\":0,\"compacted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792600212000,\"spent\":0},\"nonok\":3,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792601112000,\"gen\":0,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792601112000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":6,\"sends\":[],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792640494000,\"max\":2,\"rnd\":\"0000300f\",\"how\":\"exit\",\"own\":1}", "{\"lifted\":\"2-nonok\",\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":7,\"sends\":[],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792644194000,\"max\":2,\"rnd\":\"00003010\",\"id\":\"p-00003003\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":7,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792644254000,\"max\":2,\"rnd\":\"00003011\",\"gen\":1,\"turns\":0,\"noted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":8,\"sends\":[],\"v\":1}}"],
  ["lift", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792647954000,\"max\":2,\"rnd\":\"00003012\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":8,\"sends\":[],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792648854000,\"max\":2,\"rnd\":\"00003013\",\"open\":{\"turn\":1,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":null,\"refills\":[],\"rev\":9,\"sends\":[],\"v\":1}}"],
  ["adopt", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792648914000,\"max\":2,\"rnd\":\"00003014\",\"take\":0}", "{\"open\":{\"dialogs\":[\"ag1\"],\"turn\":1},\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":1,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":10,\"sends\":[],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792648915000,\"max\":2,\"rnd\":\"00003015\",\"how\":\"clear\",\"own\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":11,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792649315000,\"max\":2,\"rnd\":\"00003016\",\"id\":\"p-00003003\",\"kind\":\"resume\",\"gen\":3,\"after\":null}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":11,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792649316000,\"max\":2,\"rnd\":\"00003017\",\"id\":\"p-00003003\",\"gen\":2,\"kind\":\"continue\",\"token\":\"00003016\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":11,\"sends\":[],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792653016000,\"max\":2,\"rnd\":\"00003018\",\"id\":\"p-00003003\",\"token\":\"00003016\",\"drop\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":11,\"sends\":[],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792653076000,\"max\":2,\"rnd\":\"00003019\",\"how\":\"esc\",\"own\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":12,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792653476000,\"max\":2,\"rnd\":\"0000301a\",\"id\":\"p-00003003\",\"token\":\"00003016\",\"at\":1792653476000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":12,\"sends\":[],\"v\":1}}"],
  ["adopt", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792653876000,\"max\":2,\"rnd\":\"0000301b\",\"take\":0}", "{\"open\":{\"dialogs\":[],\"turn\":0},\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":12,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792654276000,\"max\":2,\"rnd\":\"0000301c\",\"gen\":4,\"turns\":0,\"target\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":12,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792654277000,\"max\":2,\"rnd\":\"0000301d\",\"id\":\"p-00003003\",\"token\":\"00003016\",\"at\":1792654277000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":12,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792657977000,\"max\":2,\"rnd\":\"0000301e\",\"id\":\"p-00003003\",\"kind\":\"resume\",\"gen\":3,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":12,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792661677000,\"max\":2,\"rnd\":\"0000301f\",\"id\":\"p-00003003\",\"gen\":3,\"kind\":\"continue\",\"token\":\"0000301e\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":12,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792661737000,\"max\":2,\"rnd\":\"00003020\",\"id\":\"p-00003003\",\"token\":\"0000301e\",\"at\":1792661737000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":12,\"sends\":[],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792661797000,\"max\":2,\"rnd\":\"00003021\",\"how\":\"exit\",\"own\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":13,\"sends\":[],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792665497000,\"max\":2,\"rnd\":\"00003022\",\"how\":\"exit\",\"own\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":14,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792669197000,\"max\":2,\"rnd\":\"00003023\",\"id\":\"p-00003003\",\"kind\":\"resume\",\"gen\":5,\"after\":null}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":14,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792669597000,\"max\":2,\"rnd\":\"00003024\",\"id\":\"h-36\",\"gen\":5,\"kind\":\"handoff\",\"token\":\"00003023\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792669657000,\"max\":2,\"rnd\":\"00003025\",\"id\":\"p-00003003\",\"token\":\"00003023\",\"drop\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792670557000,\"max\":2,\"rnd\":\"00003026\",\"id\":\"p-00003003\",\"gen\":5,\"kind\":\"continue\",\"token\":\"00003023\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792674257000,\"max\":2,\"rnd\":\"00003027\",\"id\":\"p-00003003\",\"token\":\"00003023\",\"at\":1792674257000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792689257000,\"max\":2,\"rnd\":\"00003028\",\"take\":1}", "{\"open\":{\"dialogs\":[],\"turn\":0},\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792689317000,\"max\":2,\"rnd\":\"00003029\",\"id\":\"p-00003003\",\"kind\":\"resume\",\"gen\":5,\"after\":null,\"due\":1792689317000,\"open\":{\"turn\":0,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792689317000,\"gen\":5,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792689317000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792689717000,\"max\":2,\"rnd\":\"0000302a\",\"id\":\"p-00003003\",\"kind\":\"resume\",\"gen\":5,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792689717000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792689317000,\"gen\":5,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792689317000,\"state\":\"reserved\",\"token\":\"0000302a\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1},\"token\":\"0000302a\"}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792693417000,\"max\":2,\"rnd\":\"0000302b\",\"take\":1}", "{\"r\":\"mine\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792689717000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792689317000,\"gen\":5,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792689317000,\"state\":\"reserved\",\"token\":\"0000302a\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792693418000,\"max\":2,\"rnd\":\"0000302c\",\"id\":\"p-00003003\",\"kind\":\"resume\",\"gen\":5,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792693418000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792689317000,\"gen\":5,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792689317000,\"state\":\"reserved\",\"token\":\"0000302c\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1},\"token\":\"0000302c\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792697118000,\"max\":2,\"rnd\":\"0000302d\",\"id\":\"p-00003003\",\"gen\":5,\"kind\":\"continue\",\"token\":\"0000302c\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792697118000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792689317000,\"gen\":5,\"id\":\"p-00003003\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792689317000,\"state\":\"sending\",\"token\":\"0000302c\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":19,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792712118000,\"max\":2,\"rnd\":\"0000302e\",\"id\":\"p-00003003\",\"token\":\"0000302c\",\"at\":1792712118000,\"failed\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":20,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792712518000,\"max\":2,\"rnd\":\"0000302f\",\"gen\":5,\"turns\":1,\"compacted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":21,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792713418000,\"max\":2,\"rnd\":\"00003030\",\"id\":\"p-00003003\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":21,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792714318000,\"max\":2,\"rnd\":\"00003031\",\"take\":0}", "{\"open\":{\"dialogs\":[],\"turn\":0},\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":21,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792714378000,\"max\":2,\"rnd\":\"00003032\",\"gen\":5,\"turns\":0,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":21,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792714778000,\"max\":2,\"rnd\":\"00003033\",\"id\":\"p-00003003\",\"token\":\"0000302c\",\"at\":1792714778000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":21,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792729778000,\"max\":2,\"rnd\":\"00003034\",\"id\":\"c-0\",\"gen\":5,\"kind\":\"continue\",\"token\":\"00003034\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":21,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792729838000,\"max\":2,\"rnd\":\"00003035\",\"id\":\"c-0\",\"token\":\"00003035\",\"at\":1792729838000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":21,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792744838000,\"max\":2,\"rnd\":\"00003036\",\"gen\":5,\"turns\":0,\"verdict\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":22,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["turn", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792748538000,\"max\":2,\"rnd\":\"00003037\",\"open\":{\"turn\":0,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":23,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792748539000,\"max\":2,\"rnd\":\"00003038\",\"id\":\"p-00003003\",\"gen\":6,\"kind\":\"continue\",\"token\":\"0000302c\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":23,\"sends\":[{\"at\":1792669597000,\"day\":0,\"id\":\"h-36\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792763539000,\"max\":2,\"rnd\":\"00003039\",\"id\":\"p-00003003\",\"token\":\"0000302c\",\"at\":1792763539000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":24,\"sends\":[{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792763599000,\"max\":2,\"rnd\":\"0000303a\",\"id\":\"c-0\",\"kind\":\"digest\",\"gen\":5,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792763599000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792763599000,\"gen\":5,\"id\":\"c-0\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792763599000,\"state\":\"reserved\",\"token\":\"0000303a\"},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":25,\"sends\":[{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1},\"token\":\"0000303a\"}"],
  ["adopt", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792767299000,\"max\":2,\"rnd\":\"0000303b\",\"take\":1}", "{\"open\":{\"dialogs\":[],\"turn\":0},\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792763599000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792763599000,\"gen\":5,\"id\":\"c-0\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792763599000,\"state\":\"reserved\",\"token\":\"0000303a\"},\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":26,\"sends\":[{\"at\":1792712118000,\"day\":1,\"id\":\"p-00003003\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
 ],
 [
  ["interrupt", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792580772000,\"max\":2,\"rnd\":\"00004000\",\"how\":\"message\",\"own\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["seen", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792584472000,\"max\":2,\"rnd\":\"00004001\",\"id\":\"c-0\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792585372000,\"max\":2,\"rnd\":\"00004002\",\"take\":1,\"import\":{\"stamps\":[1792585312000],\"halt\":{\"reason\":\"thrash\"}}}", "{\"open\":{\"dialogs\":[],\"turn\":0},\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792585373000,\"max\":2,\"rnd\":\"00004003\",\"id\":\"c-0\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00004003\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792585374000,\"max\":2,\"rnd\":\"00004004\",\"id\":\"c-0\",\"kind\":\"digest\",\"gen\":1,\"after\":null,\"due\":1792586274000,\"open\":{\"turn\":0,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792586274000,\"gen\":1,\"id\":\"c-0\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792586274000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792586274000,\"max\":2,\"rnd\":\"00004005\",\"id\":\"c-5\",\"kind\":\"continue\",\"gen\":1,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586274000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586274000,\"gen\":1,\"id\":\"c-5\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586274000,\"state\":\"reserved\",\"token\":\"00004005\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1},\"token\":\"00004005\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792589974000,\"max\":2,\"rnd\":\"00004006\",\"id\":\"c-5\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00004005\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792589974000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586274000,\"gen\":1,\"id\":\"c-5\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586274000,\"state\":\"sending\",\"token\":\"00004005\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":4,\"sends\":[],\"v\":1}}"],
  ["lift", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792604974000,\"max\":2,\"rnd\":\"00004007\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792605874000,\"gen\":1,\"id\":\"a-00004007\",\"kind\":\"continue\",\"left\":null,\"retry\":1,\"seen\":1792605874000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792604975000,\"max\":2,\"rnd\":\"00004008\",\"id\":\"a-00004007\",\"token\":\"00004008\",\"drop\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792605874000,\"gen\":1,\"id\":\"a-00004007\",\"kind\":\"continue\",\"left\":null,\"retry\":1,\"seen\":1792605874000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":5,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792608675000,\"max\":2,\"rnd\":\"00004009\",\"reason\":\"2-nonok\",\"gen\":1,\"left\":null}", "{\"due\":1792609575000,\"halted\":\"2-nonok\",\"r\":\"paused\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":6,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792609075000,\"max\":2,\"rnd\":\"0000400a\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":1,\"after\":\"planned\",\"due\":1792609075500,\"open\":{\"turn\":0,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":6,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792609076000,\"max\":2,\"rnd\":\"0000400b\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":1,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792609076000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"reserved\",\"token\":\"0000400b\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":7,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1},\"token\":\"0000400b\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792624076000,\"max\":2,\"rnd\":\"0000400c\",\"id\":\"p-00004009\",\"gen\":1,\"kind\":\"continue\",\"token\":\"0000400b\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792624076000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"sending\",\"token\":\"0000400b\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":8,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792624976000,\"max\":2,\"rnd\":\"0000400d\",\"id\":\"p-00004009\",\"token\":\"0000400b\",\"drop\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":9,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792624977000,\"max\":2,\"rnd\":\"0000400e\",\"id\":\"p-00004009\",\"token\":\"0000400b\",\"at\":1792624977000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":9,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792625037000,\"max\":2,\"rnd\":\"0000400f\",\"open\":{\"turn\":0,\"dialogs\":[]},\"left\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":9,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792625937000,\"max\":2,\"rnd\":\"00004010\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":1,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792625937000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"reserved\",\"token\":\"00004010\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":10,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1},\"token\":\"00004010\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792626337000,\"max\":2,\"rnd\":\"00004011\",\"id\":\"p-00004009\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00004010\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":1,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792626337000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792609575000,\"gen\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792609575000,\"state\":\"sending\",\"token\":\"00004010\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":11,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0}],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792630037000,\"max\":2,\"rnd\":\"00004012\",\"how\":\"message\",\"own\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":1}],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792645037000,\"max\":2,\"rnd\":\"00004013\",\"reason\":\"cap\",\"gen\":2,\"left\":null}", "{\"r\":\"on\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":12,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":1}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792660037000,\"max\":2,\"rnd\":\"00004014\",\"gen\":2,\"turns\":2,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792660097000,\"max\":2,\"rnd\":\"00004015\",\"gen\":3,\"turns\":1,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":2,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":13,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792660997000,\"max\":2,\"rnd\":\"00004016\",\"how\":\"message\",\"own\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792661057000,\"max\":2,\"rnd\":\"00004017\",\"id\":\"p-00004009\",\"gen\":3,\"kind\":\"continue\",\"token\":\"00004010\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792661117000,\"max\":2,\"rnd\":\"00004018\",\"id\":\"p-00004009\",\"token\":\"00004010\",\"at\":1792661117000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792661118000,\"max\":2,\"rnd\":\"00004019\",\"id\":\"p-00004009\",\"token\":\"00004010\",\"at\":1792661118000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792662018000,\"max\":2,\"rnd\":\"0000401a\",\"id\":\"p-00004009\",\"token\":\"00004010\",\"drop\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792677018000,\"max\":2,\"rnd\":\"0000401b\",\"gen\":3,\"turns\":1,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792677918000,\"max\":2,\"rnd\":\"0000401c\",\"id\":\"p-00004009\",\"token\":\"00004010\",\"at\":1792677918000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":14,\"sends\":[{\"at\":1792589974000,\"day\":0,\"id\":\"c-5\",\"kind\":\"continue\",\"open\":0},{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792681618000,\"max\":2,\"rnd\":\"0000401d\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":3,\"after\":null}", "{\"r\":\"taken\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":15,\"sends\":[{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792696618000,\"max\":2,\"rnd\":\"0000401e\",\"id\":\"h-30\",\"gen\":3,\"kind\":\"handoff\",\"token\":\"0000401d\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0},{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792697018000,\"max\":2,\"rnd\":\"0000401f\",\"id\":\"p-00004009\",\"token\":\"0000401d\",\"at\":1792697018000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":3,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":16,\"sends\":[{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0},{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792712018000,\"max\":2,\"rnd\":\"00004020\",\"how\":\"message\",\"own\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0},{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792712418000,\"max\":2,\"rnd\":\"00004021\",\"id\":\"p-00004009\",\"token\":\"0000401d\",\"at\":1792712418000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":17,\"sends\":[{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0},{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["turn", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792716118000,\"max\":2,\"rnd\":\"00004022\",\"open\":{\"turn\":0,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":18,\"sends\":[{\"at\":1792626337000,\"day\":1,\"id\":\"p-00004009\",\"kind\":\"resume\",\"open\":0},{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792731118000,\"max\":2,\"rnd\":\"00004023\",\"id\":\"c-5\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":19,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792731518000,\"max\":2,\"rnd\":\"00004024\",\"id\":\"a-00004007\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":0,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":19,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792731519000,\"max\":2,\"rnd\":\"00004025\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":20,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792735219000,\"max\":2,\"rnd\":\"00004026\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":4,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":20,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792750219000,\"max\":2,\"rnd\":\"00004027\",\"id\":\"p-00004009\",\"token\":\"00004026\",\"at\":1792750219000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":4,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":20,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792753919000,\"max\":2,\"rnd\":\"00004028\",\"how\":\"message\",\"own\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792753920000,\"max\":2,\"rnd\":\"00004029\",\"id\":\"c-5\",\"kind\":\"digest\",\"gen\":5,\"after\":null}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792754820000,\"max\":2,\"rnd\":\"0000402a\",\"id\":\"c-5\",\"gen\":5,\"kind\":\"continue\",\"token\":\"00004029\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792755720000,\"max\":2,\"rnd\":\"0000402b\",\"id\":\"c-5\",\"token\":\"00004029\",\"at\":1792755720000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792759420000,\"max\":2,\"rnd\":\"0000402c\",\"id\":\"c-5\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792759820000,\"max\":2,\"rnd\":\"0000402d\",\"id\":\"p-00004009\",\"token\":\"00004026\",\"at\":1792759820000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792759880000,\"max\":2,\"rnd\":\"0000402e\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":5,\"after\":\"planned\",\"due\":1792759880000,\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792760780000,\"max\":2,\"rnd\":\"0000402f\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":6,\"after\":null}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792775780000,\"max\":2,\"rnd\":\"00004030\",\"id\":\"p-00004009\",\"gen\":5,\"kind\":\"continue\",\"token\":\"0000402f\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792775840000,\"max\":2,\"rnd\":\"00004031\",\"id\":\"p-00004009\",\"token\":\"0000402f\",\"at\":1792775840000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":21,\"sends\":[{\"at\":1792696618000,\"day\":0,\"id\":\"h-30\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792790840000,\"max\":2,\"rnd\":\"00004032\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":5,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792790841000,\"max\":2,\"rnd\":\"00004033\",\"id\":\"p-00004009\",\"gen\":5,\"kind\":\"continue\",\"token\":\"00004032\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792790842000,\"max\":2,\"rnd\":\"00004034\",\"id\":\"p-00004009\",\"token\":\"00004032\",\"drop\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792791742000,\"max\":2,\"rnd\":\"00004035\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":5,\"after\":\"planned\",\"due\":1792791742500,\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792792642000,\"max\":2,\"rnd\":\"00004036\",\"id\":\"p-00004009\",\"kind\":\"resume\",\"gen\":5,\"after\":\"planned\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792792643000,\"max\":2,\"rnd\":\"00004037\",\"id\":\"p-00004009\",\"gen\":5,\"kind\":\"continue\",\"token\":\"00004036\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792796343000,\"max\":2,\"rnd\":\"00004038\",\"id\":\"p-00004009\",\"token\":\"00004036\",\"at\":1792796343000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["interrupt", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792797243000,\"max\":2,\"rnd\":\"00004039\",\"how\":\"exit\",\"own\":1}", "{\"r\":\"other\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792797303000,\"max\":2,\"rnd\":\"0000403a\",\"id\":\"a-00004007\",\"kind\":\"continue\",\"gen\":5,\"after\":\"planned\"}", "{\"r\":\"halted\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792797304000,\"max\":2,\"rnd\":\"0000403b\",\"id\":\"a-00004007\",\"gen\":5,\"kind\":\"continue\",\"token\":\"0000403a\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":5,\"halt\":{\"cycle\":1,\"held\":1,\"reason\":\"2-nonok\",\"since\":1792608675000,\"spent\":0},\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\"},\"refills\":[],\"rev\":22,\"sends\":[],\"v\":1}}"],
 ],
 [
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792581112000,\"max\":2,\"rnd\":\"00005000\",\"id\":\"c-0\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792582012000,\"max\":0,\"rnd\":\"00005001\",\"id\":\"c-0\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00005001\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792582072000,\"max\":0,\"rnd\":\"00005002\",\"id\":\"c-0\",\"token\":\"00005002\",\"at\":1792582072000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":null,\"refills\":[],\"rev\":0,\"sends\":[],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792582972000,\"max\":2,\"rnd\":\"00005003\",\"id\":\"c-3\",\"kind\":\"continue\",\"gen\":0,\"after\":\"planned\",\"due\":1792582972500,\"open\":{\"turn\":0,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792582972500,\"gen\":0,\"id\":\"c-3\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792582972500,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":1,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792586672000,\"max\":2,\"rnd\":\"00005004\",\"id\":\"c-4\",\"kind\":\"continue\",\"gen\":0,\"after\":null}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1},\"token\":\"00005004\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792601672000,\"max\":3,\"rnd\":\"00005005\",\"id\":\"c-4\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00005004\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792616672000,\"max\":2,\"rnd\":\"00005006\",\"id\":\"c-4\",\"token\":\"00005004\",\"at\":1792616672000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792616673000,\"max\":2,\"rnd\":\"00005007\",\"gen\":0,\"turns\":2,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792616674000,\"max\":2,\"rnd\":\"00005008\",\"id\":\"c-4\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00005004\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792631674000,\"max\":2,\"rnd\":\"00005009\",\"id\":\"c-4\",\"token\":\"00005004\",\"at\":1792631674000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792631675000,\"max\":2,\"rnd\":\"0000500a\",\"take\":0}", "{\"r\":\"mine\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792632575000,\"max\":3,\"rnd\":\"0000500b\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792633475000,\"max\":0,\"rnd\":\"0000500c\",\"gen\":0,\"turns\":2,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":2,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792633535000,\"max\":3,\"rnd\":\"0000500d\",\"gen\":0,\"turns\":2,\"verdict\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792637235000,\"max\":2,\"rnd\":\"0000500e\",\"id\":\"c-0\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792652235000,\"max\":2,\"rnd\":\"0000500f\",\"id\":\"c-4\",\"token\":\"00005004\",\"at\":1792652235000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792652236000,\"max\":3,\"rnd\":\"00005010\",\"id\":\"c-3\",\"kind\":\"continue\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"taken\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792667236000,\"max\":2,\"rnd\":\"00005011\",\"id\":\"c-3\",\"gen\":1,\"kind\":\"continue\",\"token\":\"00005010\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792668136000,\"max\":3,\"rnd\":\"00005012\",\"id\":\"c-3\",\"token\":\"00005010\",\"at\":1792668136000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":1792586672000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"reserved\",\"token\":\"00005004\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[],\"rev\":3,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l2\",\"pid\":\"1\",\"start\":\"\",\"now\":1792671836000,\"max\":2,\"rnd\":\"00005013\",\"gen\":0,\"turns\":2,\"compacted\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":null,\"turns\":0}],\"rev\":4,\"sends\":[],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792672736000,\"max\":2,\"rnd\":\"00005014\",\"gen\":1,\"turns\":1,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":5,\"sends\":[],\"v\":1}}"],
  ["lift", "{\"load\":\"l3\",\"pid\":\"999999991\",\"start\":\"long ago\",\"now\":1792672737000,\"max\":2,\"rnd\":\"00005015\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":{\"after\":null,\"at\":null,\"by\":null,\"due\":1792586672000,\"gen\":0,\"id\":\"c-4\",\"kind\":\"continue\",\"left\":null,\"retry\":0,\"seen\":1792586672000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":5,\"sends\":[],\"v\":1}}"],
  ["turn", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792672738000,\"max\":0,\"rnd\":\"00005016\",\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":6,\"sends\":[],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792687738000,\"max\":2,\"rnd\":\"00005017\",\"take\":0}", "{\"r\":\"mine\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":6,\"sends\":[],\"v\":1}}"],
  ["pause", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792687798000,\"max\":3,\"rnd\":\"00005018\",\"reason\":\"cap\",\"gen\":0,\"left\":null}", "{\"due\":1792688698000,\"halted\":\"cap\",\"r\":\"paused\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":0,\"held\":0,\"reason\":\"cap\",\"since\":1792687798000,\"spent\":0},\"nonok\":1,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792688698000,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792688698000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":7,\"sends\":[],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792688198000,\"max\":3,\"rnd\":\"00005019\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"cap\",\"since\":1792687798000,\"spent\":0},\"nonok\":1,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":null,\"by\":null,\"due\":1792688698000,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792688698000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":8,\"sends\":[],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792691898000,\"max\":3,\"rnd\":\"0000501a\",\"id\":\"p-00005018\",\"kind\":\"resume\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"cap\",\"since\":1792687798000,\"spent\":0},\"nonok\":1,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792691898000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792688698000,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792688698000,\"state\":\"reserved\",\"token\":\"0000501a\"},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":9,\"sends\":[],\"v\":1},\"token\":\"0000501a\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792706898000,\"max\":2,\"rnd\":\"0000501b\",\"id\":\"p-00005018\",\"gen\":0,\"kind\":\"continue\",\"token\":\"0000501a\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":{\"cycle\":1,\"held\":0,\"reason\":\"cap\",\"since\":1792687798000,\"spent\":0},\"nonok\":1,\"noted\":0,\"op\":{\"after\":\"pause\",\"at\":1792706898000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792688698000,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792688698000,\"state\":\"sending\",\"token\":\"0000501a\"},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":10,\"sends\":[],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792707298000,\"max\":0,\"rnd\":\"0000501c\",\"id\":\"p-00005018\",\"token\":\"0000501a\",\"at\":1792707298000,\"failed\":0}", "{\"lifted\":\"cap\",\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":11,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792708198000,\"max\":2,\"rnd\":\"0000501d\",\"id\":\"p-00005018\",\"kind\":\"resume\",\"gen\":0,\"after\":null}", "{\"r\":\"taken\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":11,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792723198000,\"max\":0,\"rnd\":\"0000501e\",\"id\":\"p-00005018\",\"gen\":0,\"kind\":\"continue\",\"token\":\"0000501d\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":11,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792724098000,\"max\":2,\"rnd\":\"0000501f\",\"id\":\"p-00005018\",\"token\":\"0000501d\",\"at\":1792724098000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":11,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792724158000,\"max\":2,\"rnd\":\"00005020\",\"id\":\"c-4\",\"token\":\"00005004\",\"at\":1792724158000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":11,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792724218000,\"max\":0,\"rnd\":\"00005021\",\"gen\":1,\"turns\":1,\"target\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":1,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":11,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792725118000,\"max\":2,\"rnd\":\"00005022\",\"gen\":0,\"turns\":2,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":12,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792728818000,\"max\":2,\"rnd\":\"00005023\",\"id\":\"p-00005018\",\"kind\":\"resume\",\"gen\":1,\"after\":null,\"due\":1792728818500,\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":12,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792743818000,\"max\":3,\"rnd\":\"00005024\",\"id\":\"p-00005018\",\"kind\":\"resume\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"taken\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":12,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792747518000,\"max\":0,\"rnd\":\"00005025\",\"take\":0}", "{\"r\":\"mine\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":12,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792747519000,\"max\":3,\"rnd\":\"00005026\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":12,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792762519000,\"max\":0,\"rnd\":\"00005027\",\"open\":{\"turn\":0,\"dialogs\":[\"ag1\"]},\"left\":\"finished\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":13,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["lift", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792763419000,\"max\":2,\"rnd\":\"00005028\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":13,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792764319000,\"max\":2,\"rnd\":\"00005029\",\"open\":{\"turn\":0,\"dialogs\":[\"ag1\"]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":13,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["unsent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792765219000,\"max\":2,\"rnd\":\"0000502a\",\"id\":\"p-00005018\",\"token\":\"00005024\",\"drop\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":13,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792765220000,\"max\":3,\"rnd\":\"0000502b\",\"take\":1}", "{\"r\":\"mine\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{\"l1\":{\"dialogs\":[\"ag1\"],\"pid\":\"1\",\"start\":\"\",\"turn\":0}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":13,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["pend", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792766120000,\"max\":2,\"rnd\":\"0000502c\",\"id\":\"p-00005018\",\"kind\":\"resume\",\"gen\":0,\"after\":\"planned\",\"due\":1792766120500,\"open\":{\"turn\":0,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792766120500,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":14,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792766121000,\"max\":0,\"rnd\":\"0000502d\",\"open\":{\"turn\":1,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792766120500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":15,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792781121000,\"max\":2,\"rnd\":\"0000502e\",\"id\":\"h-46\",\"gen\":0,\"kind\":\"handoff\",\"token\":\"00005024\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792766120500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":16,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792781122000,\"max\":2,\"rnd\":\"0000502f\",\"id\":\"p-00005018\",\"token\":\"00005024\",\"at\":1792781122000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792766120500,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":16,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["seen", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792782022000,\"max\":0,\"rnd\":\"00005030\",\"id\":\"p-00005018\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792782022000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":17,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["cycle", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792782023000,\"max\":2,\"rnd\":\"00005031\"}", "{\"r\":\"none\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792782022000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":17,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792782083000,\"max\":2,\"rnd\":\"00005032\",\"id\":\"p-00005018\",\"kind\":\"resume\",\"gen\":0,\"after\":null}", "{\"r\":\"taken\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792782022000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":17,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792782143000,\"max\":3,\"rnd\":\"00005033\",\"id\":\"p-00005018\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00005032\"}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792782022000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":17,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792785843000,\"max\":2,\"rnd\":\"00005034\",\"id\":\"p-00005018\",\"token\":\"00005032\",\"at\":1792785843000,\"failed\":1}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792782022000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":17,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792789543000,\"max\":2,\"rnd\":\"00005035\",\"id\":\"p-00005018\",\"token\":\"00005032\",\"at\":1792789543000,\"failed\":0}", "{\"r\":\"stale\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792782022000,\"state\":\"pending\",\"token\":null},\"open\":{\"l1\":{\"dialogs\":[],\"pid\":\"1\",\"start\":\"\",\"turn\":1}},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":17,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["open", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792789544000,\"max\":2,\"rnd\":\"00005036\",\"open\":{\"turn\":0,\"dialogs\":[]}}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":null,\"by\":null,\"due\":1792766120500,\"gen\":0,\"id\":\"p-00005018\",\"kind\":\"resume\",\"left\":null,\"retry\":0,\"seen\":1792782022000,\"state\":\"pending\",\"token\":null},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":18,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["reserve", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792789545000,\"max\":3,\"rnd\":\"00005037\",\"id\":\"c-55\",\"kind\":\"digest\",\"gen\":0,\"after\":\"planned\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":1792789545000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792789545000,\"gen\":0,\"id\":\"c-55\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792789545000,\"state\":\"reserved\",\"token\":\"00005037\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":19,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1},\"token\":\"00005037\"}"],
  ["authorise", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792789945000,\"max\":2,\"rnd\":\"00005038\",\"id\":\"c-55\",\"gen\":0,\"kind\":\"continue\",\"token\":\"00005037\"}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":{\"after\":\"planned\",\"at\":1792789945000,\"by\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"due\":1792789545000,\"gen\":0,\"id\":\"c-55\",\"kind\":\"digest\",\"left\":null,\"retry\":0,\"seen\":1792789545000,\"state\":\"sending\",\"token\":\"00005037\"},\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":20,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0}],\"v\":1}}"],
  ["sent", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792789946000,\"max\":2,\"rnd\":\"00005039\",\"id\":\"c-55\",\"token\":\"00005037\",\"at\":1792789946000,\"failed\":0}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":21,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792789946000,\"day\":0,\"id\":\"c-55\",\"kind\":\"digest\",\"open\":0}],\"v\":1}}"],
  ["evidence", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792793646000,\"max\":0,\"rnd\":\"0000503a\",\"gen\":0,\"turns\":2,\"verdict\":1}", "{\"r\":\"ok\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":21,\"sends\":[{\"at\":1792707298000,\"day\":1,\"id\":\"p-00005018\",\"kind\":\"resume\",\"open\":0},{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792789946000,\"day\":0,\"id\":\"c-55\",\"kind\":\"digest\",\"open\":0}],\"v\":1}}"],
  ["adopt", "{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\",\"now\":1792808646000,\"max\":3,\"rnd\":\"0000503b\",\"take\":1}", "{\"r\":\"mine\",\"rec\":{\"floor\":0,\"gen\":0,\"halt\":null,\"nonok\":0,\"noted\":0,\"op\":null,\"open\":{},\"owner\":{\"load\":\"l1\",\"pid\":\"1\",\"start\":\"\"},\"refills\":[{\"refilled\":1,\"turns\":1}],\"rev\":22,\"sends\":[{\"at\":1792781121000,\"day\":0,\"id\":\"h-46\",\"kind\":\"handoff\",\"open\":0},{\"at\":1792789946000,\"day\":0,\"id\":\"c-55\",\"kind\":\"digest\",\"open\":0}],\"v\":1}}"],
 ],
]
