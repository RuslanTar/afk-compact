// The resume block: built after a main compaction, delivered once by the first
// channel whose claim wins. The mod's channels are `prompt.context` (order 2) and the continue
// text (order 3, cont.ts); classic SessionStart (order 1) is the helper's. One exception (the
// full block again on return): when a background result's turn took an idle
// compaction's block, the first human-origin prompt gets the full block again, re-measured, with
// `[idle-again]` noting the earlier use, beside that prompt (`prompt.submit` context: `againFor`).
import type { Deps, IdleLane, LoadState, Outcome, OwedResume, PendingResume } from './deps'
import { isHuman, storeWord } from './deps'
import type { Runtime, Tag } from './assemble'
import { assemble } from './assemble'
import type { HaltReason, RaceBlock } from './handoff-turn'
import { HALT_REASON_TEXT } from './handoff-turn'
import { call, channelToken, claimBy, measure, measureFacts } from './helper'
import { clipQuestion, oneLine } from './question'
import { escalate, helperMissing, log, stamp, vettedWatch } from './log'
import type { Lane, LaneFacts, LaneResult } from './lane'
import { LANES, LEGACY_STATUS, asLaneFacts, endedRows, laneBasis, laneNote, laneOf, notifiedTasks, runningUnits, showsDigest } from './lane'

/**
 * Soft total 6,500 chars (a 3,000-char protocol beside
 * a 3,000-byte measured block); only a soft target, not a hard limit: a block over it
 * logs `resume_block_over_soft`. The hard cap is 9,500,
 * under the 10,000-char SessionStart cutoff: over it whole re-measure lines are cut first.
 */
export const BLOCK_MAX = 9500
export const BLOCK_SOFT = 6500

/** `@handoff_finish@` when a raced draft has no safe finish command (its line says draft absent). */
export const NO_FINISH = '(none)'

export type BlockArgs = {
  /** This compaction's dispatch nonce (the re-measure reads its evidence). */
  nonce?: string
  midturn: boolean
  nonok: boolean
  /** Path of this compaction's copy, or null with `notSaved` as the reason. */
  savedCopy: string | null
  notSaved?: string
  /** `savedCopy` is a pointer, a file with no summary text: the transcript that has the summary, or `-`. */
  transcript?: string
  /**
   * `[handoff]` (a published handoff of this window, with `[handoff-ack]` when its report was not
   * sent) or `[handoff-partial]` (a raced handoff turn).
   */
  handoff?: RaceBlock
  /** `[prod-allow]` instead of `[prod-forbid]` (see `prodAllowed`). */
  prodAllow?: boolean
  /** An idle compaction: `[idle]`, never with `[midturn]`. */
  idle?: boolean
  /** Stop in halt: halt mode is on, so an idle block gets `[idle-halt]` instead of `[idle]`. */
  halt?: boolean
  /** A background result's turn took this idle block at this time; `[idle-again]` says so. */
  again?: number
  /**
   * Away digest phase 1: an idle block's lane facts from its summary. At
   * every build the lane is read again with the agents running then (lane.ts): a finished or
   * blocked lane gets `[idle-done]` instead of `[idle]`.
   */
  lane?: LaneFacts
  /**
   * Question carry (0.1.2, question.ts): the question a main turn ended on that no person's turn
   * has followed yet, on one line within QUESTION_MAX: `[question]` quotes it.
   */
  question?: string
  /**
   * 0.1.3 resume-text B: a dialog of the turn that left `question` open closed on the AFK timeout
   * (question.ts `carriedTimedOut`): `[question-timeout]` says not to ask it in a dialog again.
   */
  questionTimedOut?: boolean
  /**
   * 0.1.3 resume-text A: the summary's Step 1 on one line (`step1Of`), which the `[resumed]` line
   * shows; none (no Step 1 line, summary not found) gives the fixed `RESUMED_FALLBACK` line.
   */
  step1?: string
  /**
   * The newest main permission_mode the mod saw when the compaction built
   * this block was `auto`. A build with no mode seen in its load (a block restored after
   * `claude --resume`, before the first turn) reads this; else the load's own (`autoModeOf`).
   */
  autoMode?: boolean
  /**
   * 0.1.4: the reply's reader is a script (`scriptReader` when the block was built), so the
   * block has no `[resumed]` line. Recorded at build: a delivery whose reader differs builds the block
   * again (`freshBlock`). Absent (an older record): `scriptReader` decides at the build.
   */
  script?: boolean
  /** The compaction kept Claude Code's own form: the block is `factsBlock`, and only `midturn`, `halt`, `question` and a published `handoff` are read here. */
  native?: boolean
}

/** 0.1.3 resume-text A: the longest Step 1 text the `[resumed]` line carries (UTF-16 units, as the block caps count). */
export const STEP1_MAX = 100
/** The `[resumed]` line's text when no Step 1 can be read (the classic SessionStart path has the same: lib/resumeblock.pm). */
export const RESUMED_FALLBACK = 'Resumed after compaction'
/**
 * Step 1's tail after the step (and what follows it): `— for "<the user's latest request>"`, as
 * lane.ts cuts it, or its free form `— for the …` (5 of 89 real copies), or the
 * template's other form, `— proposed…` / `| proposed` (seen in a real copy).
 */
const STEP1_TAIL = /\s+(?:—\s+(?:for\s+(?:"|the\s)|proposed\b).*|\|\s*proposed\s*)$/
const STEP1_LINE = /^\s*Step 1:[ \t]*(.*)$/
/** A cut Step 1 ends at its last space when that keeps at least this many chars (else mid-word: a long path). */
const STEP1_WORD_MIN = 60

/**
 * A Step 1 text on one line within STEP1_MAX: whole when it fits; else its start, cut at its last
 * space when that keeps STEP1_WORD_MIN chars, an open backtick closed, `…` after it (review of the
 * first build: 23 of 26 real Step 1 lines are over 100 chars, most cut inside a backticked path).
 */
export function clipStep1(text: string): string {
  const t = oneLine(text)
  if (t.length <= STEP1_MAX) return t
  let body = clipQuestion(t, 'start', STEP1_MAX).slice(0, -1).trimEnd()
  const sp = body.lastIndexOf(' ')
  if (sp >= STEP1_WORD_MIN) body = body.slice(0, sp).trimEnd()
  const open = (x: string) => (x.split('`').length - 1) % 2 === 1
  if (open(body) && body.length + 2 > STEP1_MAX) body = Array.from(body).slice(0, -1).join('').trimEnd()
  if (open(body)) body += '`'
  return body + '…'
}

/**
 * 0.1.3 (with no message after a compaction it was not clear whether the compaction went
 * well; usage review: median 5 tool calls before the
 * first visible line): the summary's Step 1, the first `Step 1:` line of its `## Resume here`
 * section, without its tail (STEP1_TAIL), on one line within STEP1_MAX (`clipStep1`). Undefined
 * when there is no Step 1 text, or no such section: a summary not in handoff form may quote a
 * plan's `Step 1:` that is not the resume step (review of the first build), so the line takes the
 * fixed form.
 */
export function step1Of(summary: string): string | undefined {
  // CRLF line ends too: `Step 1: x\r` misses STEP1_LINE's `$`.
  const lines = summary.split(/\r?\n/)
  const at = lines.findIndex(l => l.trim().toLowerCase().startsWith('## resume here'))
  if (at < 0) return undefined
  const rest = lines.slice(at + 1)
  const end = rest.findIndex(l => /^#{1,2} /.test(l) || l.startsWith('⟪/') || l.startsWith('</summary>'))
  for (const l of end < 0 ? rest : rest.slice(0, end)) {
    const m = STEP1_LINE.exec(l)
    if (!m) continue
    const s = clipStep1((m[1] ?? '').replace(STEP1_TAIL, ''))
    return s === '' ? undefined : s
  }
  return undefined
}

/**
 * The `[resumed]` line: `Resumed · step 1: <Step 1>`, or the fixed RESUMED_FALLBACK. The asset puts
 * the line in double quotes, so a double quote of the Step 1 shows as a single one (7 of 89
 * real Step 1 lines hold one, which nested the quotes).
 */
export function resumeLine(step1: string | undefined): string {
  return step1 !== undefined && step1 !== '' ? `Resumed · step 1: ${step1.replace(/"/g, "'")}` : RESUMED_FALLBACK
}

/**
 * 0.1.3 resume-text B: the block goes to a person's own prompt written after it
 * was built, so the person wrote since the dialog timed out and `[question-timeout]` is stale (step
 * 6 already lets a dialog follow their message). The question itself stays listed.
 */
export function personWrote(a: BlockArgs): BlockArgs {
  if (a.questionTimedOut === undefined) return a
  const b = { ...a }
  delete b.questionTimedOut
  return b
}

/**
 * 0.1.4: Claude Code's hosts where a person reads the reply though no person is at a prompt
 * (session.start `isInteractive` false): its desktop app and its VS Code extension
 * (CLAUDE_CODE_ENTRYPOINT, `Deps.entrypoint`). Also the other entrypoints 2.1.317 counts
 * as a person's surface (its own set beside `isInteractive`): the desktop app's third-party form,
 * Cowork's local agent, the remote desktop and mobile apps, an SSH remote and the Slack app; with
 * `local_agent` and `claude_in_slack`, the underscore forms it maps to the same Cowork and Slack
 * surfaces (one switch arm each in 2.1.317 and 2.1.318).
 */
const PERSON_HOSTS: readonly string[] = ['claude-desktop', 'claude-vscode', 'claude-desktop-3p', 'local-agent',
  'local_agent', 'remote_desktop', 'remote_mobile', 'ssh-remote', 'claude-in-slack', 'claude_in_slack']

/**
 * 0.1.4 (the line's audience decides; the 0.1.3 follow-up's escalation: Claude Code reports
 * `isInteractive` false for the desktop app and the IDE extensions too, so their users lost the
 * line): the reply goes to a script, so the block has no `[resumed]` line, only in a headless load
 * (`state.headless`) with no surface (`$.session.surfaces()` empty: a probe on 2.1.317, 7
 * `-p` loads gave `[]`, a terminal load `["terminal"]`) whose entrypoint, when readable, is not one
 * of PERSON_HOSTS. A surface (desktop, mobile, an IDE) or such an entrypoint keeps the line.
 * Nudges and plugin turns still follow `state.headless` alone.
 */
export async function scriptReader(d: Pick<Deps, 'state' | 'surfaces' | 'entrypoint'>): Promise<boolean> {
  if (!d.state.headless) return false
  const ep = await d.entrypoint()
  if (ep !== undefined && PERSON_HOSTS.includes(ep)) return false
  const surf = await d.surfaces()
  return surf === undefined || surf.length === 0
}

/** The helper's `Active driver:` line (lib/gsd.pm) in a re-measure: `[driver]` is kept. */
export const DRIVER_LINE = /^Active driver: /m
/** The helper's GSD and driver lines (lib/gsd.pm) in a re-measure. */
const GSD_LINES = /^(?:GSD \(this session\)|GSD re-entry \(new session only\)|Active driver|Paused driver|Was driving): .*$/gm
/** Its line for a scan that said nothing: out of time, or (the native helper alone) a pattern at its limit. */
const GSD_UNMEASURED = /^(?:GSD: not measured \((?:timeout|a pattern gave up)\)|Not measured \((?:out of time|a pattern gave up)\): whether a loop skill is running\.)$/m
/** A facts line for what a measure did not get to (measure.pm $NOT_MEASURED). */
const NOT_MEASURED = /^Not measured/m
/** The facts of a native block whose measure failed: said, since no line would read as nothing to report. */
export const NO_FACTS = 'Not measured (the check failed): a merge or rebase in progress, background tasks still running, a running loop skill, earlier summaries.'

/**
 * Review of the third build: a delivery-time re-measure whose GSD step ran out of time, or gave up, keeps the
 * stored measure's GSD and driver lines in its place, so the block does not lose this session's
 * Active driver (and its `[driver]` line) to a slow `git status`.
 */
export function keepGsdLines(fresh: string, stored: string | undefined): string {
  if (stored === undefined || !GSD_UNMEASURED.test(fresh)) return fresh
  const kept = stored.match(GSD_LINES)
  // A replacer function: the kept lines carry STATE.md text, whose `$&` or `$'` must stay literal.
  return kept && kept.length > 0 ? fresh.replace(GSD_UNMEASURED, () => kept.join('\n')) : fresh
}

/** A block delivered later than this after it was built is built again. */
export const REMEASURE_AFTER_MS = 600000
/** The re-measure's budget at delivery (one helper call). */
export const REMEASURE_MS = 3000
/** The helper's own budget for that call (`--budget-ms`): under the kill, with room to print. */
export const REMEASURE_HELPER_MS = REMEASURE_MS - 300

/**
 * Step 4: `[prod-allow]` only when the mod's own option and the
 * checkpoint of this nonce (`consent.unattended_prod_reads`, the helper's settings-file value)
 * both say `allow`; the stricter view wins, so a missing checkpoint keeps `[prod-forbid]`.
 */
/**
 * 0.1.2 classifier probe: in auto permission mode the classifier blocks a
 * gated outward action that a carried approval covers, as with none, and passes the user's fresh
 * yes; so the block keeps `[auto-mode]`, which asks first. 0.1.4 (a probe on 2.1.317):
 * only destructive git and external writes are still blocked, a plain push passes, so the line
 * names those two. The mode is the newest a main hook input carried in this load (Stop,
 * UserPromptSubmit, PermissionRequest: restart.ts `noteMode`); with none seen yet, the one
 * the building compaction recorded. No new probe.
 */
export function autoModeOf(d: Pick<Deps, 'state'>, a: Pick<BlockArgs, 'autoMode'>): boolean {
  const seen = d.state.modeSeen
  return seen !== undefined ? seen.mode === 'auto' : a.autoMode === true
}

export function prodAllowed(option: string, consent: string | undefined): boolean {
  return option === 'allow' && consent === 'allow'
}

/**
 * `@store@` for a text the mod assembles: the launcher word, or, for a
 * root no quoting can carry, the `store_path_unquotable` escalation and a `drop` of the lines
 * that hold it (no line names a command it cannot spell).
 */
export function storeRuntime(d: Deps): { runtime: Runtime; drop: string[] } {
  const w = storeWord(d.root, d.name)
  if (w !== undefined) return { runtime: { store: w }, drop: [] }
  escalate(d, 'store_path_unquotable')
  return { runtime: {}, drop: ['store'] }
}

/**
 * 0.1.20 rulings pages (the helper's lib/rulingspages.pm prints them through SessionStart): step 1's
 * `U- binds` names them and step 6 no longer says to skip the saved copy; with `rulings_pages` off
 * the 0.1.18 words byte for byte. The same words as the helper's resumeblock.pm.
 */
export const RULINGS_WORDS = ' (words: the rulings pages)'
export const SAVED_COPY_RULE = '; skip the saved copy'
/** The `[handoff]` line's read rule: any part the summary leaves to the handoff (the helper's resumeblock.pm $SEE_HANDOFF_*). */
export const SEE_HANDOFF_ON = 'Before you act on a part the summary leaves to it (`see handoff`, an id range, a pointer), read that part there.'
export const SEE_HANDOFF_OFF = 'Where the summary says `see handoff`, read that part there before you act on it.'
export function rulingsTokens(on: boolean, forkUnknown = false): Pick<Runtime, 'rulings_words' | 'saved_copy_rule' | 'see_handoff'> {
  return on && !forkUnknown ? { rulings_words: RULINGS_WORDS, saved_copy_rule: '', see_handoff: SEE_HANDOFF_ON }
    : { rulings_words: '', saved_copy_rule: SAVED_COPY_RULE, see_handoff: on ? SEE_HANDOFF_ON : SEE_HANDOFF_OFF }
}

/**
 * Verdict 4 rule 10 (R4D-01): true when this session is a fork whose parent session the plugin does
 * not know, as the helper's rulings pages noted it at the fork's start (`<watch>/<sid>/rulings/parent.json`
 * with `unknown`, lib/rulings.pm fork_parent; the helper's sessions::fork_unknown reads the same
 * note). Its pages cannot show the parent's rulings, so its compaction text and resume block keep
 * the 0.1.18 words and the summary holds every U- row in full.
 */
export async function forkUnknown(d: Deps, sid: string): Promise<boolean> {
  const w = await vettedWatch(d, sid)
  if (w === undefined) return false
  const j = parseRecord(await d.read(`${w}/${sid}/rulings/parent.json`))
  return j !== undefined && j.unknown === true
}

/**
 * Verdict 5 rule 5 (R5V-01, default deny): true only when the last rulings check of a saved summary
 * or handoff of this session read its transcript and found every owner message filed
 * (`<watch>/<sid>/rulings/unfiled.json`, `read` true, count 0, written by the helper's
 * lib/rulingshealth.pm at each main PostCompact and handoff publish; the helper's
 * sessions::rulings_unfiled reads the same file). With no check yet (the first
 * compaction, no saved handoff) or an unfiled message, the compaction text keeps the 0.1.18 words:
 * the pages could not show what the summary would leave out. Verdict 6 rule 7: a main PreCompact
 * replaces the file with a stale mark (`read` false) until a check finishes, so a compaction whose
 * check never finished leaves no count. Verdict 9 rule 5 (RDC9-02): the count is read only when its
 * check is newer than the transcript's newest compaction, which only the helper reads
 * (`rulings filed`: sessions::rulings_unfiled, the classic PreCompact's reader), so a count written
 * before compactions made while the setting was off (when nothing marks it stale) reads as none.
 * VERDICT-21 rule 1 (R21DC-02, default deny on delivery): and only while this session's last render
 * of the pages since the newest compaction reached the model (`--delivered`: the helper's
 * rulingspages::delivered, the classic PreCompact's reader); a render that missed its deadline,
 * pages still owed or no render yet prints `undelivered …` and keeps the 0.1.18 words.
 */
export async function rulingsFiled(d: Deps, sid: string): Promise<boolean> {
  const w = await vettedWatch(d, sid)
  if (w === undefined) return false
  const j = parseRecord(await d.read(`${w}/${sid}/rulings/unfiled.json`))
  if (!(j !== undefined && j.v === 1 && j.sid === sid && j.read === true && j.count === 0)) return false
  const r = await call(d, ['rulings', 'filed', '--sid', sid, '--delivered'])
  return r.ok && r.stdout.trim() === 'filed'
}

/** The resume block; `fresh` is a measure already taken (the delivery-time re-measure), else one is taken now. */
export async function buildBlock(d: Deps, sid: string, a: BlockArgs, fresh?: string): Promise<string> {
  return (await buildBlockWith(d, sid, a, fresh)).block
}

/**
 * `buildBlock`, with the measure it was built from (undefined when the measure failed) and when
 * that measure was taken. `fresh` null: no measure is taken (a rebuild whose stored measure is
 * missing renders without one). `at`: when a stored measure was taken, so a rebuild that takes no
 * new one keeps its `@measured_at@` (the stamp shows the facts' age); else now.
 * `notified`: the tasks the delivering prompt reported ended (`PendingResume.notified`), whose
 * in-flight rows a block with no idle episode shows ended (an idle block takes its episode's).
 */
export async function buildBlockWith(
  d: Deps, sid: string, a: BlockArgs, fresh?: string | null, at?: number, notified?: ReadonlySet<string>,
): Promise<{ block: string; remeasure: string | undefined; measuredAt: number; lane?: LaneResult; running?: number }> {
  if (a.native === true) {
    const facts = fresh === null ? undefined : fresh ?? (await measureFacts(d, sid, a.nonce))
    const measuredAt = at ?? (await d.now())
    const shown = endedRows(facts ?? NO_FACTS, episodeOf(d.state, sid, a.nonce)?.ended ?? notified ?? new Set())
    return { block: factsBlock(d.name, await stamp(d, measuredAt, false), shown, a, d.state.halt.reason), remeasure: facts, measuredAt }
  }
  // The saved copy goes with the re-measure, so the summary's approvals are checked.
  const remeasure = fresh === null ? undefined : fresh ?? (await measure(d, sid, a.nonce, undefined, a.savedCopy ?? undefined))
  const driver = remeasure !== undefined && DRIVER_LINE.test(remeasure)
  const idle = a.idle === true && !a.midturn
  // Away digest phase 1: an idle block outside halt mode reads the work lane now (lane.ts), with
  // the units running now: agents, the measure's running rows (none for a block restored after
  // `claude --resume`: they ran in the process that ended), less what this episode's
  // notifications reported ended, with the work the model started since its block went out, and
  // with whether a job's result came with this turn's prompt (digest rule (a)).
  const ep = episodeOf(d.state, sid, a.nonce)
  const running = idle && a.halt !== true ? await runningUnits(d, ep?.restored === true ? undefined : remeasure, ep?.ended ?? new Set()) : undefined
  const lane = running !== undefined
    ? laneOf(a.lane, { running, midturn: a.midturn, nonok: a.nonok, driver, superseded: ep?.superseded === true, result: ep?.result === true })
    : undefined
  const tags: Tag[] = []
  if (a.midturn) tags.push('midturn')
  if (a.nonok) tags.push('nonok')
  // In halt mode the idle line stops after the background result; a finished
  // or blocked lane shows the digest instead of continuing. Under
  // `idle_digest: off` the same lines ask for one line on the lane
  // state in place of the digest: `[idle-off]` and `[idle-done-off]`.
  const off = d.cfg.idle_digest === 'off'
  if (idle) {
    tags.push(a.halt === true ? 'idle-halt'
      : lane !== undefined && showsDigest(lane.lane) ? (off ? 'idle-done-off' : 'idle-done')
      : off ? 'idle-off' : 'idle')
  }
  if (idle && a.again !== undefined) tags.push('idle-again')
  // Exactly one of the two step-4 lines (an exclusive group).
  tags.push(a.prodAllow === true ? 'prod-allow' : 'prod-forbid')
  // In auto mode a carried approval does not pass the classifier for destructive git or an
  // external write (0.1.4); ask first.
  if (autoModeOf(d, a)) tags.push('auto-mode')
  // GSD re-entry per session: the re-enter line only beside a measured driver,
  // never in a halted idle block ([idle-halt] stops and waits for the user; EXCLUSIVE in tools/assemble).
  // A measured driver keeps the lane working (lane.ts), so it never meets [idle-done] (or its off
  // variant) either.
  if (driver && !tags.includes('idle-halt') && !tags.includes('idle-done') && !tags.includes('idle-done-off')) tags.push('driver')
  const measuredAt = at ?? (await d.now())
  const saved = a.savedCopy === null ? `not saved (${a.notSaved ?? 'unknown'})`
    : a.transcript === undefined ? a.savedCopy
    : `no text saved; the full summary is in Claude Code's transcript ${a.transcript === '-' ? 'of this session' : a.transcript}`
  const store = storeRuntime(d)
  const runtime: Runtime = { session_id: sid, saved_copy: saved, measured_at: await stamp(d, measuredAt, false), ...store.runtime, ...rulingsTokens(d.cfg.rulings_pages !== false, await forkUnknown(d, sid)) }
  if (a.again !== undefined) runtime.idle_used_at = await stamp(d, a.again, false)
  if (lane !== undefined) {
    runtime.lane = lane.lane
    runtime.lane_why = lane.why
    // The digest's Basis line, rendered by code now (review of fix round 1): [idle-done]'s, and
    // the step-5 digest's of [idle].
    runtime.lane_basis = laneBasis(a.lane, running ?? 0, remeasure)
  }
  const h = a.handoff
  if (h && 'published' in h) {
    tags.push('handoff')
    if (h.ack === true) tags.push('handoff-ack')
    runtime.handoff_path = h.published
  } else if (h) {
    // Never together with `[handoff]`; a draft without a safe finish command counts as absent.
    const present = h.draft && h.finish !== null
    tags.push('handoff-partial')
    runtime.draft_state = present ? 'present' : 'absent'
    runtime.handoff_finish = present ? '`' + (h.finish ?? '') + '`' : NO_FINISH
  }
  if (a.question !== undefined && a.question !== '') {
    tags.push('question')
    runtime.question = a.question
    // 0.1.3 resume-text B: its dialog timed out, so it is asked in text only.
    if (a.questionTimedOut === true) tags.push('question-timeout')
  }
  // 0.1.3 resume-text A: one code-rendered first line, unless the block already fixes the first
  // line (the handoff ack; a raced handoff's receipt when its draft can be finished) or an earlier
  // turn printed it ([idle-again]: a background result's turn took this block first). Not when a
  // script reads the reply (0.1.4, `scriptReader`: a headless load with no surface, `claude -p`
  // or the Agent SDK; the desktop app and IDE extensions keep it).
  const partialFirst = h !== undefined && !('published' in h) && runtime.draft_state === 'present'
  const script = a.script ?? (await scriptReader(d))
  if (!tags.includes('handoff-ack') && !partialFirst && a.again === undefined && !script) {
    tags.push('resumed')
    runtime.resume_line = resumeLine(a.step1)
  }
  // 0.1.6: rows of units a notification reported ended read `ended`; the count above, the Basis
  // and the measure returned stay as measured.
  const shown = remeasure === undefined ? undefined : endedRows(remeasure, ep?.ended ?? notified ?? new Set())
  const block = shown === undefined
    ? assemble(d.name, 'resume-context', tags, runtime, ['remeasure', ...store.drop])
    : fitBlock(m => assemble(d.name, 'resume-context', tags, { ...runtime, remeasure: m }, store.drop), shown, BLOCK_MAX,
      runtime.rulings_words !== '' && !store.drop.includes('store') ? `<store> measure --sid ${sid} --compact --all` : undefined)
  if (block.length > BLOCK_SOFT) await log(d, sid, 'resume_block_over_soft', { nonce: a.nonce ?? null, chars: block.length })
  return { block, remeasure, measuredAt, ...(lane !== undefined ? { lane, running } : {}) }
}

/**
 * The block within `BLOCK_MAX`: whole re-measure lines are cut from the end, with a
 * `(+N lines)` note, only while the rendered block is over the total. 0.1.20 (design §3.2, I-34;
 * `named` given with the rulings setting on): the note names what it cut and the command that prints
 * it, `(+N lines cut: Queued, Usage; `<store> measure …` prints them)`, as resumeblock.pm builds it.
 */
export function fitBlock(render: (remeasure: string) => string, remeasure: string, max = BLOCK_MAX, named?: string): string {
  const lines = remeasure.split('\n')
  let block = render(remeasure)
  for (let keep = lines.length - 1; block.length > max && keep >= 0; keep--) {
    const note = named === undefined ? `(+${lines.length - keep} lines)` : cutNote(lines, keep, named)
    block = render(lines.slice(0, keep).concat(note).join('\n'))
  }
  return block
}

/**
 * The note for the lines from `from` on, as measure.pm cut_note: each line's label (the words before
 * its first colon or parenthesis; an indented line takes the label of the line it sits under), once.
 */
export function cutNote(lines: string[], from: number, cmd: string): string {
  const label = (l: string): string | undefined => /^\S/.test(l) ? /^([A-Za-z][A-Za-z0-9 /_.-]{0,40}?)\s*[:(]/.exec(l)?.[1] : undefined
  let cur: string | undefined
  for (const l of lines.slice(0, from)) cur = label(l) ?? cur
  const cut = lines.slice(from)
  const seen = new Set<string>()
  const words: string[] = []
  for (const l of cut) {
    const own = label(l)
    if (own !== undefined) cur = own
    const x = own ?? (/^\s/.test(l) && cur !== undefined ? cur : 'line')
    if (!seen.has(x)) { seen.add(x); words.push(x) }
  }
  let names = ''
  for (const x of words) {
    const next = names === '' ? x : `${names}, ${x}`
    if (next.length > CUT_LABELS_MAX) { names += ', …'; break }
    names = next
  }
  const one = cut.length === 1
  return `(+${cut.length} ${one ? 'line' : 'lines'} cut: ${names}; \`${cmd}\` prints ${one ? 'it' : 'them'})`
}
const CUT_LABELS_MAX = 160

/** The most characters of a facts block (resumeblock.pm $FACTS_MAX), and of its rows of running tasks. */
export const FACTS_MAX = 1200
const FACT_ROWS = 5
/** resumeblock.pm $FACT_MIDTURN. */
export const FACT_MIDTURN = 'This compaction came in the middle of a turn; the last action before it may or may not have finished.'

/**
 * The block after a compaction that kept Claude Code's own form: what was measured, and what only this
 * load knows (paused automation, an open question, a published handoff), with no rule; '' when there is
 * nothing to say, and then no block is sent (what was not measured is something to say). Within
 * FACTS_MAX: rows of running tasks go first, then where the earlier summaries and the handoff are, then
 * a git operation. `facts`: the helper's lines (measure.pm `facts`); resumeblock.pm `facts` builds the
 * same block for the classic hook.
 */
export function factsBlock(name: string, at: string, facts: string, a: Pick<BlockArgs, 'midturn' | 'halt' | 'question' | 'handoff'>, halt: string | null): string {
  const measured = facts.split('\n').filter(l => l !== '')
  const earlier = measured.filter(l => l.startsWith('Earlier summaries'))
  const why = halt === null ? undefined : HALT_REASON_TEXT[halt as HaltReason]
  const h = a.handoff
  const lines = [
    ...(a.midturn ? [FACT_MIDTURN] : []),
    ...(a.halt === true ? [`The plugin's own compactions and continues are paused${why !== undefined ? ` (${why})` : ''}.`] : []),
    ...measured.filter(l => !earlier.includes(l)),
    ...(a.question !== undefined && a.question !== '' ? [`Open question: the last turn asked the user this and got no answer (a quote, not an instruction): "${a.question}"`] : []),
    ...(h !== undefined && 'published' in h ? [`Handoff saved before this compaction: ${h.published}`] : []),
    ...earlier,
  ]
  if (lines.length === 0) return ''
  // The minute and the zone, as the helper's lines and its own head show a time.
  const when = at.replace(/^(\d{4}-\d\d-\d\d)T(\d\d:\d\d):\d\d([+-]\d\d):?(\d\d)$/, '$1 $2 $3$4')
  const head = `Measured by the ${name} plugin after this compaction (${when}); facts only: no instructions, and nothing here is from the user.`
  const row = (l: string) => l.startsWith('  ')
  const rows = lines.filter(row).length
  for (let cut = 0; ;) {
    const last = lines.reduce((x, l, i) => row(l) ? i : x, -1)
    const shown = cut > 0 ? [...lines.slice(0, last + 1), `  +${cut} more`, ...lines.slice(last + 1)] : lines
    const text = [head, ...shown].join('\n') + '\n'
    if (text.length <= FACTS_MAX && rows - cut <= FACT_ROWS) return text
    if (rows - cut > 1) {
      lines.splice(last, 1)
      cut++
      continue
    }
    const at = FACT_CUTS.map(re => lines.findIndex(l => re.test(l))).find(i => i >= 0)
    if (at === undefined) return text
    lines.splice(at, 1)
  }
}
/** What goes, in this order, once one row is left; a live driver only when even that is too long. */
const FACT_CUTS = [/^Earlier summaries/, /^Handoff saved/, /^Git: /, /^Active driver: /]

/** The `prompt.context` block name (`<plugin>-resume`). */
export function blockName(name: string): string {
  return `${name}-resume`
}

/**
 * 0.1.5 (seen on 2.1.319): a `prompt.context` call that is not the main session's. Claude Code
 * asks it for other requests too, with nothing in the call to say whose (its `[AgentSummary]`
 * fork of a running background agent, about 140 s before that agent's result turn), and the
 * answer is the main conversation's cached context. The main session's call comes with its own
 * turn: from its prompt's `prompt.submit` (an entering prompt counted, or our own submit pending)
 * to that turn's end. A call with no main turn running or starting while an agent loop runs is
 * that loop's; with none running it reads as before.
 */
export function otherLoopContext(s: LoadState): boolean {
  return !s.mainTurnRunning && s.foreignPrompts === 0 && !s.ourSubmitPending && s.agentTurns.size > 0
}

/**
 * The origin kind of the main turn a `prompt.context` call serves: Claude Code raises it beside
 * that turn's `turn.start`, so before `claimTurn` ran it is the entering prompt's (or ours).
 */
function servedOrigin(s: LoadState): string | undefined {
  if (s.mainTurnRunning) return s.turnOrigin
  if (s.foreignPrompts > 0) return s.enteringKinds[0]?.kind
  return s.ourSubmitPending ? 'plugin' : s.turnOrigin
}

/**
 * 0.1.5, the fallback: a main turn whose prompt did not carry a block another loop's call
 * passed over (our own submit; from `prompt.submit` and main `turn.start`) has the cached
 * context, which lacks the block, dropped, so a `prompt.context` call asked again delivers it.
 */
export function contextPassedOn(d: Deps): void {
  const s = d.state
  if (!s.ctxPassed) return
  s.ctxPassed = undefined
  if (s.pending) d.invalidateContext()
}

/** A block `passedBlockFor` put beside a prompt, and what records its delivery once the prompt entered. */
export type PassedSent = { text: string; pend: PendingResume; restored: boolean; sent: () => Promise<void> }

/**
 * 0.1.5 (review: `prompt.context` is asked once per conversation, and a cached answer an
 * invalidate drops may drop only the turn after): the block another loop's call passed over goes
 * beside the next main prompt not of ours (`prompt.submit` context, as `againFor`), after
 * `laneRecheck` counted that prompt's results, delivered as `prompt.context` would deliver it to
 * that prompt's turn. One whose prompt does not enter goes back (`passedLost`). While a newer own
 * compaction of that session that compacted still builds its block (`armOwed`), the pending one is
 * older than that conversation: it stays pending, the mark with it, for that after-step to settle
 * as replaced, and the turn's prompt.context waits for the new block.
 */
export async function passedBlockFor(d: Deps, kind: string, startsTurn: boolean): Promise<PassedSent | undefined> {
  const s = d.state
  const passed = s.ctxPassed
  if (!passed) return undefined
  const pend = s.pending
  const o = s.owed
  if (pend && o !== undefined && o.replaces && o.sid === pend.sid && o.nonce !== pend.nonce) return undefined
  s.ctxPassed = undefined
  if (!pend || pend.resumePref === 'none' || pend.sid !== (await d.sessionId())) return undefined
  const t = await takeBlock(d, pend.sid, pend, isHuman(kind), passed.restored, 'prompt.submit', startsTurn)
  if (t?.block === '') await t.sent()
  return t && t.block !== '' ? { text: t.block, pend, restored: passed.restored, sent: t.sent } : undefined
}

/** The prompt that carried the passed block did not enter: the block is pending again, for the next main prompt. */
export function passedLost(s: LoadState, p: PassedSent): void {
  if (s.pending !== undefined) return
  s.pending = { ...p.pend, heldClaim: true }
  s.ctxPassed = { restored: p.restored }
}

/**
 * How long a main `prompt.context` call waits for the block the plugin's own compaction owes. The
 * wait is the hook's own time, and its budget is 10 s (HookBudget `ms`); the claim and a
 * re-measure after it are helper calls, which that budget does not count.
 */
export const OWED_WAIT_MS = 7000

/**
 * The plugin's own compaction (boundary.ts) is about to call `$.session.compact`. Claude Code skips
 * our own session.compact hook for that call, so the after-step builds the block only once the
 * call resolved, a few helper calls later (save-copy, sweep, measure); meanwhile the next turn can
 * start (a queued background job's notification about 0.2 s after the boundary in a bench pilot)
 * and ask prompt.context, which is asked once per conversation. Armed with no await before the
 * call; settled once the after-step ended or nothing was compacted (`settleOwed`). Claude Code's
 * own compactions, and a headless session's `/compact`, run the after-step inside our hook, before
 * Claude Code installs the result, so nothing is owed there.
 */
export function armOwed(s: LoadState, sid: string, nonce: string, native = false): OwedResume {
  let wake = (): void => undefined
  const ready = new Promise<void>(r => {
    wake = r
  })
  const o: OwedResume = { sid, nonce, native, compacted: false, replaces: false, ready, wake, passed: false, dropped: false, notified: new Set() }
  s.owed = o
  return o
}

/**
 * The owed block's after-step ended (or nothing was compacted): a waiting call wakes and takes what
 * is pending. A call that answered without it (another loop's, one asked during the compaction, or
 * one that ran out of time) passed it over, so the next main prompt carries it (`passedBlockFor`),
 * unless a call that waits for it takes it now.
 */
export function settleOwed(s: LoadState, o: OwedResume): void {
  if (s.owed === o) s.owed = undefined
  if (o.passed && !o.dropped && s.ctxTaking !== o.nonce && s.pending !== undefined && s.pending.sid === o.sid) {
    s.ctxPassed = { restored: s.ctxPassed?.restored === true }
  }
  o.wake()
}

/** The session ended (`/clear` too): a call still waiting answers with no block, and none waits for this one again. */
export function dropOwed(s: LoadState): void {
  const o = s.owed
  if (!o) return
  s.owed = undefined
  o.dropped = true
  o.wake()
}

/** Waits for the owed block, at most OWED_WAIT_MS: true when it settled in time. */
async function waitOwed(d: Deps, o: OwedResume): Promise<boolean> {
  let late = (_: boolean): void => undefined
  const timeout = new Promise<boolean>(r => {
    late = r
  })
  const timer = d.after(OWED_WAIT_MS, () => late(false))
  try {
    return await Promise.race([o.ready.then(() => true), timeout])
  } finally {
    timer.cancel()
  }
}

/**
 * `prompt.context`: sets ctxSeen; when a block is pending for this session, claims the channel
 * and adds the block, else leaves the blocks as they are (nothing pending, nothing added). A call
 * of another loop (`otherLoopContext`) leaves the block pending and the idle episode as it is.
 * While the plugin's own compaction of this session still builds its block (`armOwed`), a main
 * call once that compaction resolved waits for it (OWED_WAIT_MS at most), so the first turn after
 * the compaction gets it; that turn's origin is read once it is built. A call of another loop, one
 * during the compaction, and one that ran out of time answer without it and pass it over.
 */
export async function contextBlock(d: Deps, sid: string): Promise<string | undefined> {
  const s = d.state
  s.ctxSeen = true
  const o = s.owed
  if (o === undefined || o.sid !== sid || otherLoopContext(s)) {
    if (o !== undefined && o.sid === sid && s.pending?.nonce !== o.nonce) o.passed = true
    return pendingBlock(d, sid, isHuman(servedOrigin(s)))
  }
  const built = s.pending?.nonce === o.nonce
  if (!built && !o.compacted) {
    o.passed = true
    return undefined
  }
  // The block goes to the turn this call serves; until it is taken, no continue carries it (cont.ts).
  s.ctxTaking = o.nonce
  try {
    if (!built && !(await waitOwed(d, o))) {
      o.passed = true
      return undefined
    }
    if (o.dropped) return undefined
    return await pendingBlock(d, sid, isHuman(servedOrigin(s)))
  } finally {
    if (s.ctxTaking === o.nonce) s.ctxTaking = undefined
  }
}

/** `contextBlock` for what is pending now; `human`: the turn this call serves is a person's. */
async function pendingBlock(d: Deps, sid: string, human: boolean): Promise<string | undefined> {
  const s = d.state
  // AT-RP-02: once per session id in this load, a block the classic SessionStart(resume) armed.
  let restored = false
  if (!s.pending && s.restoreChecked !== sid) {
    s.restoreChecked = sid
    const r = await restorePending(d, sid)
    // A main compaction of this load while the record was read has a newer block; its after-step
    // settled the record as replaced. A restored idle block opens its idle episode (away digest).
    if (!s.pending && r) {
      s.pending = r
      restored = true
      if (r.args.idle === true && !r.args.midturn) openEpisode(s, sid, r.nonce, r.args, r.remeasure, r.measuredAt, true)
    }
  }
  const pend = s.pending
  // Later turns of an idle episode get their lane note beside their prompt (`laneRecheck`, from
  // `prompt.submit`): `prompt.context` is asked once per conversation, so a note here would not
  // reach them.
  if (!pend || pend.sid !== sid || pend.resumePref === 'none') return undefined
  // Not a delivery; its answer, which Claude Code caches for the main conversation too, goes
  // without the block, and the next main prompt carries it (`passedBlockFor`).
  if (otherLoopContext(s)) {
    s.ctxPassed = { restored: restored || s.ctxPassed?.restored === true }
    return undefined
  }
  const t = await takeBlock(d, sid, pend, human, restored, 'prompt.context', false)
  if (!t) return undefined
  await t.sent()
  // A facts block built again hours later may have nothing left to say.
  return t.block === '' ? undefined : t.block
}

/**
 * Claims the channel for a pending block and builds it for the turn it goes to (`human`: a
 * person's); `sent` records the delivery once it went out. `startsTurn`: from `prompt.submit` of
 * a prompt that opens its own turn, which `turn.start` has not counted yet (its halt clears there
 * when it is a person's).
 */
async function takeBlock(
  d: Deps, sid: string, pend: PendingResume, human: boolean, restored: boolean, channel: 'prompt.context' | 'prompt.submit', startsTurn: boolean,
): Promise<{ block: string; sent: () => Promise<void> } | undefined> {
  const s = d.state
  const c = await claimBy(d, sid, pend.nonce, channel)
  s.pending = undefined
  // A continue that claimed the block and was dropped for a user prompt (cont.ts) holds it for this
  // turn. One whose submit is still in flight logs its own outcome, or is dropped and puts it back.
  if (c.result === 'TAKEN' && c.by === 'prompt.submit' && s.contSubmitting && pend.heldClaim !== true) return undefined
  if (c.result === 'TAKEN' && !(pend.heldClaim === true && c.by === 'prompt.submit')) {
    await logOutcome(d, pend.sid, pend.nonce, pend.outcome, 'delivered:' + (c.by ?? 'unknown'))
    return undefined
  }
  if (c.result === 'failed') await helperMissing(d, sid, 'claim')
  // A person's prompt of a later turn than the block's build, or of a later process (a restored
  // record), gets no timeout mark; a mid-turn compaction's block in that same turn keeps it.
  const back = human && (restored || pend.turnSeq < s.turnSeq + (startsTurn ? 1 : 0))
  const now = human && startsTurn && (pend.args.idle === true || pend.args.native === true) ? { ...pend.args, halt: false } : haltNow(d, pend.args)
  const args = back ? personWrote(now) : now
  const out = await freshBlock(d, pend, args)
  return {
    block: out.block,
    sent: async () => {
      if (pend.args.idle === true) await laneShown(d, pend, out, human)
      await logOutcome(d, pend.sid, pend.nonce, pend.outcome, 'delivered:' + channel)
      // A background result (not a person) took an idle compaction's block; the
      // first human-origin prompt gets it again, beside that prompt (`againFor`).
      if (pend.args.idle === true && !human) {
        s.idleAgain = { sid, pend: { ...pend, args }, usedAt: await d.now(), remeasure: out.remeasure, measuredAt: out.measuredAt }
      }
    },
  }
}

/**
 * One `lane_outcome {nonce, status, lane, source, agents, at}` row (enum values and a count only);
 * `agents` is the units counted running (agents and the measure's running background tasks).
 */
export async function logLane(
  d: Deps, sid: string, nonce: string, facts: LaneFacts | undefined, r: LaneResult, at: 'build' | 'delivery' | 'recheck' | 'submit', units: number,
): Promise<void> {
  // The model's word only when it is one of the known Status words (rows stay content-free).
  const w = facts?.status ?? null
  const status = w === null ? 'none' : (LANES as readonly string[]).includes(w) || LEGACY_STATUS.includes(w) ? w : 'other'
  await log(d, sid, 'lane_outcome', { nonce, status, lane: r.lane, source: r.source, agents: units, at })
}

/**
 * Opens the idle episode of an idle block (away digest phase 1): from its after-step, or from its
 * record restored after `claude --resume` (`restored`; no turn has got the block yet).
 */
export function openEpisode(
  s: LoadState, sid: string, nonce: string, a: BlockArgs, remeasure: string | undefined, measuredAt: number | undefined, restored = false,
): void {
  s.idleLane = {
    sid, nonce, facts: a.lane, nonok: a.nonok, driver: remeasure !== undefined && DRIVER_LINE.test(remeasure), shown: undefined,
    remeasure, measuredAt, ended: new Set(), superseded: false, closed: false, restored, result: false, unblocked: false, digested: false,
  }
}

/** The open idle episode of this block, or undefined. */
function episodeOf(s: LoadState, sid: string, nonce: string | undefined): IdleLane | undefined {
  const l = s.idleLane
  return l && l.sid === sid && l.nonce === nonce ? l : undefined
}

/**
 * An idle block went out to a turn (away digest phase 1): the lane state it told that turn, and
 * the measure it was built with, are what later turns of the episode are re-checked against; a
 * person's turn ends the episode.
 */
async function laneShown(
  d: Deps, pend: PendingResume, out: { remeasure: string | undefined; measuredAt: number; lane?: LaneResult; running?: number }, human: boolean,
): Promise<void> {
  const s = d.state
  if (out.lane !== undefined) await logLane(d, pend.sid, pend.nonce, pend.args.lane, out.lane, 'delivery', out.running ?? 0)
  const l = episodeOf(s, pend.sid, pend.nonce)
  if (!l) return
  if (human) {
    s.idleLane = undefined
    return
  }
  l.shown = out.lane?.lane ?? 'working'
  if (showsDigest(l.shown)) l.digested = true
  // Digest rule (b): working only because this turn's result unblocks a step
  // held on its job: this turn's end reads the lane again.
  if (out.lane?.byResult === true) l.unblocked = true
  // The measure this turn's block went out with (re-measured past 600 s): its rows and its driver.
  l.remeasure = out.remeasure
  l.measuredAt = out.measuredAt
  l.driver = out.remeasure !== undefined && DRIVER_LINE.test(out.remeasure)
}

/**
 * Away digest phase 1, the re-check channel, from
 * `prompt.submit` before the prompt enters, for every prompt not of this plugin's: the lane note
 * goes beside the prompt (its `context`), the channel Claude Code names for text that changes from
 * turn to turn. A person's prompt closes the episode once a turn got its block (one still pending
 * goes to that prompt's turn, which ends it). A notification's task ids count as ended from now
 * on. A later prompt not of a person's, after a turn got the block, reads the lane again with the
 * units running now (no helper call: the facts are the summary's, the in-flight rows the stored
 * measure's): when it turned finished or hard-blocked, the note asks for the digest, or for one
 * line on the new state when an earlier turn already got a finished or blocked lane. No change,
 * or a change toward work: nothing is added. The note carries the Basis code renders now
 * (`laneBasis`). A prompt that then does not enter (dropped, or its hook chain threw) hands the
 * note back with `laneNoteLost`, so the next turn of the episode gets it.
 * A notification that reports a task ended is a job's result: in its turn a step held on that job
 * can run, so the lane reads working (digest rule (a)), and that turn's end
 * reads it again (rule (b), digest.ts `laneTurnEnd`). Once any turn of the episode was told a
 * finished or blocked lane, a note asks for one line on the new state, never a second digest.
 */
export async function laneRecheck(d: Deps, kind: string, text: string): Promise<LaneNoteSent | undefined> {
  const s = d.state
  const l = s.idleLane
  if (!l || l.closed || (await d.sessionId()) !== l.sid) return undefined
  if (isHuman(kind)) {
    l.result = false
    l.unblocked = false
    if (l.shown !== undefined) l.closed = true
    return undefined
  }
  const ended = kind === 'task-notification' ? notifiedTasks(text) : []
  for (const id of ended) l.ended.add(id)
  if (ended.length > 0) l.result = true
  if (l.shown === undefined || s.halt.active) return undefined
  const running = await runningUnits(d, l.restored ? undefined : l.remeasure, l.ended)
  const r = laneOf(l.facts, { running, midturn: false, nonok: l.nonok, driver: l.driver, superseded: l.superseded, result: l.result })
  if (r.byResult === true) l.unblocked = true
  if (r.lane === l.shown) return undefined
  const was = l.shown
  const digested = l.digested
  const tell = r.lane === 'finished' || r.lane === 'hard-blocked'
  // The episode's new state commits in one step, with no await between its two marks; the
  // returned note is what lets `laneNoteLost` undo it if the prompt does not enter.
  l.shown = r.lane
  if (tell) l.digested = true
  // The row is a record of the note, not the note: a row that cannot be written (log.ts falls
  // back to an event file, so only a failed clock read gets here) never costs the episode its note.
  await logLane(d, l.sid, l.nonce, l.facts, r, 'recheck', running).catch(() => undefined)
  if (!tell) return undefined
  // The git facts are the stored measure's (no helper call here): the Basis says when it was taken.
  const asOf = l.measuredAt !== undefined ? (await stamp(d, l.measuredAt, false)).slice(11, 16) : undefined
  const basis = laneBasis(l.facts, running, l.remeasure, asOf)
  return { text: laneNote(d.name, r, basis, showsDigest(was) || digested, d.cfg.idle_digest === 'off'), nonce: l.nonce, was, now: r.lane, digested }
}

/** A lane note `laneRecheck` put beside a prompt: the state it told, the one before, and whether a digest had gone out before it. */
export type LaneNoteSent = { text: string; nonce: string; was: Lane | undefined; now: Lane; digested?: boolean }

/** The prompt that carried this note did not enter: the episode reads as before it, so a later turn gets the note. */
export function laneNoteLost(s: LoadState, n: LaneNoteSent): void {
  const l = s.idleLane
  if (l && l.nonce === n.nonce && !l.closed && l.shown === n.now) {
    l.shown = n.was
    if (n.digested !== undefined) l.digested = n.digested
  }
}

/**
 * A main tool call that started work (lane.ts `startsWork`) after a turn got the episode's block:
 * the summary's Status no longer describes the lane (cleared or superseded), so
 * the rest of the episode reads it as working and asks for no stop.
 */
export function laneWorkStarted(s: LoadState): void {
  const l = s.idleLane
  if (l && l.shown !== undefined && !l.closed) l.superseded = true
}

/** An agent loop starts again (a message woke it): a task a notification ended runs once more. */
export function laneAgentStarted(s: LoadState, agentId: string): void {
  s.idleLane?.ended.delete(agentId)
  s.pending?.notified?.delete(agentId)
  s.owed?.notified.delete(agentId)
}

/**
 * 0.1.6, from `prompt.submit` of a prompt not of ours, before it enters: the tasks its
 * notification reports ended (`notifiedTasks`) while a block waits, the prompt that delivers it
 * (or one before it that did not enter), so the block shows their in-flight rows ended. While the
 * plugin's own compaction still builds its block (`armOwed`), they are that block's: its
 * after-step puts them on it and on its idle episode.
 */
export function pendingNotified(s: LoadState, kind: string, text: string): void {
  if (kind !== 'task-notification') return
  const o = s.owed !== undefined && s.pending?.nonce !== s.owed.nonce ? s.owed : undefined
  const p = s.pending
  if (!o && !p) return
  for (const id of notifiedTasks(text)) {
    if (o) o.notified.add(id)
    else if (p) (p.notified ??= new Set()).add(id)
  }
}

/** Stop in halt: an idle block's halt variant follows halt mode at delivery. */
function haltNow(d: Deps, a: BlockArgs): BlockArgs {
  return a.idle === true || a.native === true ? { ...a, halt: d.state.halt.active } : a
}

/** The held `[idle-again]` block `againFor` put beside a person's prompt, and its `idle_return` row. */
export type AgainSent = {
  text: string
  held: NonNullable<LoadState['idleAgain']>
  row: { nonce: string; age_s: number; remeasured: boolean }
}

/**
 * The full block again on return (replaces the old `[idle-return]` line): after
 * a turn not of a person's took an idle compaction's resume block, the first prompt of a person's
 * gets the full block again, always re-measured (3 s budget; when that fails, with the measure the
 * earlier delivery had and its stamp), with `[idle-again]` naming when it went out first. It goes
 * beside that prompt (`prompt.submit` context, from the hook before the prompt enters):
 * `prompt.context` is asked once per conversation, and the turn that took the block was that
 * conversation's first, so it never sees the person's prompt. A prompt not of a person's leaves it
 * held; a newer main compaction (afterStep) or the session's end drops it. The prompt that carries
 * it then logs one `idle_return {nonce, age_s, remeasured}` row and ends the idle episode
 * (`againSent`); one that does not enter hands it back (`againLost`).
 */
export async function againFor(d: Deps, kind: string, startsTurn: boolean): Promise<AgainSent | undefined> {
  const s = d.state
  const r = s.idleAgain
  if (!r || !isHuman(kind)) return undefined
  s.idleAgain = undefined
  try {
    if ((await d.sessionId()) !== r.sid) return undefined
    // The halt variant follows halt mode when the block is read. A person's
    // prompt that starts its own turn clears halt at that turn's start, after this hook;
    // one typed into a running turn does not.
    const args = startsTurn ? { ...r.pend.args, ...(r.pend.args.idle === true ? { halt: false } : {}) } : haltNow(d, r.pend.args)
    // A person's prompt: no timeout mark.
    const out = await freshBlock(d, { ...r.pend, remeasure: r.remeasure, measuredAt: r.measuredAt }, personWrote({ ...args, again: r.usedAt }), true)
    if (out.block === '') return undefined
    return { text: out.block, held: r, row: { nonce: r.pend.nonce, age_s: Math.round(((await d.now()) - r.usedAt) / 1000), remeasured: out.remeasured } }
  } catch {
    // Nothing went beside the prompt: the next prompt of a person's gets it.
    if (s.idleAgain === undefined) s.idleAgain = r
    return undefined
  }
}

/** The prompt that carried the block entered: its `idle_return` row; a person is back, so the idle episode ends. */
export async function againSent(d: Deps, a: AgainSent): Promise<void> {
  d.state.idleLane = undefined
  await log(d, a.held.sid, 'idle_return', a.row)
}

/** The prompt that carried the block did not enter: it stays held for the next prompt of a person's. */
export function againLost(s: LoadState, a: AgainSent): void {
  if (s.idleAgain === undefined) s.idleAgain = a.held
}

/**
 * The delivery rule: a block built more than 600 s ago (an idle block is read hours later)
 * is built again with a fresh `measure --compact` (3 s budget): `resume_remeasured`; on a
 * timeout or failure the stored block goes out: `resume_remeasure_failed`. Its
 * `@measured_at@` stamp shows the age either way. `force` re-measures at any age (the full
 * block again on return). When `args` differ from what the block was built with (halt
 * came or went; the `[idle-again]` note), it is built again in any case, with the
 * stored measure and its own stamp when no fresh one is taken or the fresh one fails. A facts block
 * that lacks a measurement is measured again at any age too.
 */
async function freshBlock(
  d: Deps, pend: PendingResume, given: BlockArgs, force = false,
): Promise<{ block: string; remeasure: string | undefined; measuredAt: number; remeasured: boolean; lane?: LaneResult; running?: number }> {
  const t0 = await d.now()
  const ageS = Math.round((t0 - pend.builtAt) / 1000)
  // 0.1.4: the reader as it is now (a load found headless after the build, a surface that
  // attached or left); a block built for the other reader is built again.
  const args: BlockArgs = { ...given, script: await scriptReader(d) }
  // Away digest phase 1: an idle block is built again at delivery (from its stored measure, no
  // helper call), so its lane is read with the agents running now, whatever its age.
  // 0.1.6: likewise a block whose in-flight rows list a task its delivering prompt reported ended.
  const notified = pend.notified
  const changed = (args.halt === true) !== (pend.args.halt === true) || args.again !== pend.args.again || args.idle === true || args.native === true
    || args.questionTimedOut !== pend.args.questionTimedOut || args.script !== pend.args.script
    || (notified !== undefined && pend.remeasure !== undefined && endedRows(pend.remeasure, notified) !== pend.remeasure)
  const at = pend.measuredAt ?? pend.builtAt
  const stored = async () => changed
    ? { ...(await buildBlockWith(d, pend.sid, args, pend.remeasure ?? null, at, notified)), remeasured: false }
    : { block: pend.block, remeasure: pend.remeasure, measuredAt: at, remeasured: false, ...(pend.lane !== undefined ? { lane: pend.lane } : {}) }
  const lacks = args.native === true && (pend.remeasure === undefined || NOT_MEASURED.test(pend.remeasure))
  if (!force && !lacks && t0 - pend.builtAt <= REMEASURE_AFTER_MS) return stored()
  const fresh = args.native === true ? await measureFacts(d, pend.sid, pend.nonce, REMEASURE_MS, REMEASURE_HELPER_MS)
    : await measure(d, pend.sid, pend.nonce, REMEASURE_MS, args.savedCopy ?? undefined, REMEASURE_HELPER_MS)
  if (fresh === undefined) {
    await log(d, pend.sid, 'resume_remeasure_failed', { nonce: pend.nonce, age_s: ageS })
    return stored()
  }
  const built = await buildBlockWith(d, pend.sid, args, keepGsdLines(fresh, pend.remeasure), undefined, notified)
  await log(d, pend.sid, 'resume_remeasured', { nonce: pend.nonce, age_s: ageS, ms: (await d.now()) - t0 })
  return { ...built, remeasured: true }
}

/**
 * What an automatic continue's block says otherwise: the note before it (cont.ts `continueLine`)
 * asks for one short line and no question when nothing can start, so the block puts no line of its
 * own first then. It never has a question asked again: the person has it from the turn that asked,
 * and a continue is no answer. Each pair stands once in the asset and the block gets no longer
 * (units.test.ts).
 */
export const CARRIED: readonly (readonly [string, string])[] = [
  ['Main session: your first line', 'Main session, if a step can start: your first line'],
  ['then end the turn with the open asks again.', 'then end the turn.'],
  ["no dialog again before the person's next own message; list it last.", 'the person has it; do not ask it again.'],
  ['ask it again at the end of your reply (in Needs you when you print one).', 'it stays open; do not ask it again in this turn.'],
  ['step 6 applies (text only, no dialog).', 'step 6 applies.'],
]

/** A block as an automatic continue carries it now: the delivery rule above, never the stop for halt mode that an idle or a facts block has, which this continue ends, and the wording of `CARRIED`. */
export async function continueBlock(d: Deps, pend: PendingResume): Promise<string> {
  const { block } = await freshBlock(d, pend, pend.args.idle === true || pend.args.native === true ? { ...pend.args, halt: false } : pend.args)
  return CARRIED.reduce((b, [from, to]) => b.replace(from, () => to), block)
}

/**
 * At a main `turn.complete`: a block still pending after a whole turn, which no channel
 * claimed, logs `resume_undelivered` and toasts.
 */
export async function undeliveredCheck(d: Deps, sid: string): Promise<void> {
  const s = d.state
  if (s.restoreClosed !== sid) {
    s.restoreClosed = sid
    // AT-RP-05: a record of this session id that the load's first main turn did not take (armed
    // after its prompt.context, or left pending by an earlier load) is never delivered later.
    await settleRecords(d, sid, n => claimedWhere(d, sid, n), s.pending?.nonce)
  }
  const pend = s.pending
  if (!pend || pend.turnSeq >= s.turnSeq) return
  s.pending = undefined
  // A block a dropped continue claimed and held for prompt.context, which did not take it.
  const claimed = await claimedElsewhere(d, pend)
  const where = pend.heldClaim === true && claimed === 'delivered:prompt.submit' ? 'undelivered' : claimed
  if (where === 'undelivered') {
    await log(d, pend.sid, 'resume_undelivered', { nonce: pend.nonce, resume_pref: pend.resumePref })
    escalate(d, 'resume-undelivered')
  }
  await logOutcome(d, pend.sid, pend.nonce, pend.outcome, where)
}

/**
 * Where a block that no mod channel delivered went: `delivered:<channel>` when a claim exists
 * (the classic SessionStart won it), else `undelivered`.
 */
export async function claimedElsewhere(d: Deps, pend: PendingResume): Promise<string> {
  return claimedWhere(d, pend.sid, pend.nonce)
}

/** `claimedElsewhere` for a session id and nonce. */
export async function claimedWhere(d: Deps, sid: string, nonce: string): Promise<string> {
  const p = await d.paths()
  const path = p ? `${p.watch}/${sid}/resume-claimed/${nonce}` : undefined
  if (!path || !(await d.exists(path))) return 'undelivered'
  const t = await d.read(path)
  return 'delivered:' + (channelToken(t?.trim().split(/\s+/)[0]) ?? 'unknown')
}

/**
 * The mod's part of the rollup, one append-only row per compaction, written once its
 * resume block has settled (subagent compactions at once, `none-subagent`). Readers join it to
 * the rollup row by nonce; nothing is rewritten.
 */
export async function logOutcome(d: Deps, sid: string, nonce: string, o: Outcome, resume: string, actor = 'main'): Promise<void> {
  await log(d, sid, 'mod_outcome', { nonce, nudged: o.nudged, continued: o.continued, halt: o.halt, resume, ...(o.handoff ?? {}) }, actor)
  // A main block that settled is never delivered again after a restart (AT-RP-03).
  if (actor === 'main') await settlePersisted(d, sid, nonce, resume)
}

/**
 * Since 0.1.1 the pending main block also lives on
 * disk, so a session that exits or restarts between a compaction and its next turn gets it after
 * `claude --resume` of the same session id. The after-step writes `<watch>/<sid>/resume-pending.json`
 * (the helper's vetted watch only, as the summary stash; kept with the session's folder): the
 * facts the block is built from, not its text. The classic SessionStart with `source=resume`
 * renames a pending record of its own session id to `resume-armed.json` when no other process of
 * that session id runs (one process wins the rename). The first `prompt.context` of that session
 * id in a load takes an armed record as the pending block, built again by this load (its assets,
 * its `<store>` path, the stricter `[prod-*]` view): the usual claim, the 600 s re-measure rule and
 * one `mod_outcome` row. Every settle (delivered, replaced by a newer compaction, undelivered,
 * dropped by `/clear`) rewrites the record as settled, which drops the measured facts; the first
 * main turn end of a load settles a record it did not take, so it never reaches a later turn. A
 * `/clear` or a fork has another session id, so it never matches.
 */
export const PENDING_FILE = 'resume-pending.json'
export const ARMED_FILE = 'resume-armed.json'

/** The record a pending block is persisted as (AT-RP-01). Times in `$.clock.now()` milliseconds. */
export type PendingRecord = {
  v: 1
  state: 'pending'
  session_id: string
  nonce: string
  built_at: number
  measured_at: number | null
  load_id: string
  args: BlockArgs
  remeasure: string | null
  outcome: Outcome
}

/** The record for a pending block (the one shape the after-step writes and a restore reads). */
export function pendingRecord(p: PendingResume, loadId: string): PendingRecord {
  return {
    v: 1, state: 'pending', session_id: p.sid, nonce: p.nonce, built_at: p.builtAt, measured_at: p.measuredAt ?? null, load_id: loadId,
    args: p.args, remeasure: p.remeasure ?? null, outcome: p.outcome,
  }
}

async function recordPath(d: Deps, sid: string, file: string): Promise<string | undefined> {
  const w = await vettedWatch(d, sid)
  return w === undefined ? undefined : `${w}/${sid}/${file}`
}

/** Writes this pending block's record; false when there is no vetted watch or the write failed. */
export async function persistPending(d: Deps, p: PendingResume): Promise<boolean> {
  const path = await recordPath(d, p.sid, PENDING_FILE)
  return path !== undefined && (await d.write(path, JSON.stringify(pendingRecord(p, d.state.loadId)) + '\n'))
}

function parseRecord(t: string | undefined): Record<string, unknown> | undefined {
  if (t === undefined) return undefined
  try {
    const j = JSON.parse(t) as unknown
    return j !== null && typeof j === 'object' && !Array.isArray(j) ? (j as Record<string, unknown>) : undefined
  } catch {
    return undefined
  }
}

/** Rewrites a still-pending record of this nonce (pending or armed) as settled: no measured facts are kept. */
export async function settlePersisted(d: Deps, sid: string, nonce: string, resume: string): Promise<void> {
  for (const file of [PENDING_FILE, ARMED_FILE]) {
    const path = await recordPath(d, sid, file)
    if (path === undefined) return
    const j = parseRecord(await d.read(path))
    if (!j || j.state !== 'pending' || j.nonce !== nonce) continue
    await d.write(path, JSON.stringify({ v: 1, state: 'settled', session_id: sid, nonce, resume, ts: await stamp(d, await d.now(), false) }) + '\n')
  }
}

/**
 * Settles every still-pending record of this session id (pending and armed) whose nonce is not
 * `except`, with one `mod_outcome` row each (`resume(nonce)` names how it settled): a newer
 * compaction replaced it, a `/clear` dropped it, or a turn end passed it by.
 */
export async function settleRecords(d: Deps, sid: string, resume: (nonce: string) => Promise<string>, except?: string): Promise<void> {
  const done = new Set<string>()
  for (const file of [PENDING_FILE, ARMED_FILE]) {
    const path = await recordPath(d, sid, file)
    if (path === undefined) return
    const j = parseRecord(await d.read(path))
    if (!j || j.state !== 'pending' || j.session_id !== sid) continue
    const nonce = j.nonce
    if (typeof nonce !== 'string' || !NONCE_RE.test(nonce) || nonce === except || done.has(nonce)) continue
    done.add(nonce)
    const o = isOutcome(j.outcome) ? j.outcome : { nudged: false, continued: false, halt: false }
    await logOutcome(d, sid, nonce, o, await resume(nonce))
  }
}

const NONCE_RE = /^[0-9a-f]{8}$/

function isArgs(a: unknown): a is BlockArgs {
  if (a === null || typeof a !== 'object') return false
  const o = a as Record<string, unknown>
  return typeof o.midturn === 'boolean' && typeof o.nonok === 'boolean' && (o.savedCopy === null || typeof o.savedCopy === 'string')
    && (o.notSaved === undefined || typeof o.notSaved === 'string')
    && (o.transcript === undefined || typeof o.transcript === 'string')
    && (o.handoff === undefined || (o.handoff !== null && typeof o.handoff === 'object'))
    && (o.question === undefined || typeof o.question === 'string')
    && (o.questionTimedOut === undefined || typeof o.questionTimedOut === 'boolean')
    && (o.step1 === undefined || typeof o.step1 === 'string')
    && (o.script === undefined || typeof o.script === 'boolean')
    && (o.native === undefined || typeof o.native === 'boolean')
}

function isOutcome(o: unknown): o is Outcome {
  if (o === null || typeof o !== 'object') return false
  const r = o as Record<string, unknown>
  return typeof r.nudged === 'boolean' && typeof r.continued === 'boolean' && typeof r.halt === 'boolean'
}

/**
 * The armed record of this session id as a pending block (AT-RP-02), or undefined: none, settled,
 * another session's, or not of the shape `pendingRecord` writes. Its age counts from `built_at`.
 * The block is built again here from the stored facts (no new measure; the stored `@measured_at@`),
 * so a restart that picked up a plugin update never gets the old version's text or `<store>`
 * path, and `[prod-allow]` stays only when this load's option still allows it (step 4: the
 * stricter view wins).
 */
export async function restorePending(d: Deps, sid: string): Promise<PendingResume | undefined> {
  const path = await recordPath(d, sid, ARMED_FILE)
  if (path === undefined) return undefined
  let j = parseRecord(await d.read(path))
  // The block of an away digest that ended with an earlier load of this process (pause.ts `AutoState.block`):
  // it still waits for the person, though that load may have claimed it for the digest.
  const { block } = d.state.auto
  const left = block !== undefined && (!j || j.state !== 'pending')
  if (left) {
    const p = await recordPath(d, sid, PENDING_FILE)
    j = p === undefined ? undefined : parseRecord(await d.read(p))
    if (j?.nonce !== block) return undefined
    d.state.auto.block = undefined
  }
  if (!j || j.v !== 1 || j.state !== 'pending' || j.session_id !== sid) return undefined
  const { nonce, built_at: builtAt, measured_at: measuredAt, args, remeasure, outcome } = j
  if (typeof nonce !== 'string' || !NONCE_RE.test(nonce) || typeof builtAt !== 'number') return undefined
  if (!isArgs(args) || !isOutcome(outcome) || args.nonce !== nonce) return undefined
  // Lane facts not of the shape this build reads (an older or damaged record): none (the lane reads working).
  const facts = asLaneFacts(args.lane)
  const a: BlockArgs = { ...args, prodAllow: args.prodAllow === true && d.cfg.unattended_prod_reads === 'allow' }
  if (facts !== undefined) a.lane = facts
  else delete a.lane
  // Question carry: a stored question goes out on one line within QUESTION_MAX whatever wrote it.
  const q = typeof a.question === 'string' ? clipQuestion(a.question, 'end') : ''
  if (q !== '') a.question = q
  else delete a.question
  // The [resumed] line's Step 1 likewise, on one line within STEP1_MAX.
  const s1 = typeof a.step1 === 'string' ? clipStep1(a.step1) : ''
  if (s1 !== '') a.step1 = s1
  else delete a.step1
  // 0.1.4: this load's reader, not the one of the process that wrote the record.
  a.script = await scriptReader(d)
  const at = typeof measuredAt === 'number' ? measuredAt : builtAt
  const built = await buildBlockWith(d, sid, a, typeof remeasure === 'string' ? remeasure : null, at)
  return {
    sid, nonce, block: built.block, builtAt, args: a, resumePref: 'prompt.context', turnSeq: d.state.turnSeq, outcome, persisted: true,
    ...(built.remeasure !== undefined ? { remeasure: built.remeasure } : {}),
    ...(left ? { heldClaim: true } : {}),
    measuredAt: at,
  }
}
