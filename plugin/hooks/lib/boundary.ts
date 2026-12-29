// The turn-end scheduler and the self-call path, and the scheduling of the
// handoff turn and the compaction after it. The engine skips our own `session.compact`
// hook for our `$.session.compact`, so everything happens at the call site. In a headless
// session, where that call always rejects, the compaction runs as a `/compact` command instead,
// and its after-step runs in our own hook (`onOwnCompact`), which that command does reach.
import type { SessionCompactInput, SessionCompactResult } from 'claude-code'
import type { Deps, OwnCompact } from './deps'
import type { Effective } from './config'
import type { MainText, ResumePref } from './compact'
import { afterStep, cacheRows, dispatchExists, guarded, mainText, nativeTags, plusText, stepFailedLine, withText, writeDispatch } from './compact'
import { effective, nativeForm, plusForm, recheckThresholds } from './config'
import { autoContinue, countCompaction, dropEarly, lastCycleEnd, lastCycleOf, newContinue, pendEarly, thrashCheck } from './cont'
import { armDigest } from './digest'
import type { HaltReason, HandoffTurn } from './handoff-turn'
import { compactsAfter, endHandoffTurn, haltWins, isHalt, openAndSubmit, planHandoff, planPrecompact, skipped } from './handoff-turn'
import type { Checkpoint } from './helper'
import { checkpoint, prevCopy } from './helper'
import { armIdle } from './idle'
import { armKeepWarm } from './keepwarm'
import { commandClass, isHuman, pluginCompactOff, rejectClass, rejectText, userFirst } from './deps'
import { compactOff, log, markHeadless, sessionLine, skipClass } from './log'
import { ownReadings, planShares, recordDeltas, usageFields } from './limits'
import type { Limit } from './limits'
import { laneLeft } from './lane'
import { askLine, headingAsks, turnQuestion } from './question'
import type { Auto, ContAfter, Since } from './gate'
import { sinceNow, still } from './gate'
import { drawNonce, randomHex } from './nonce'
import { CONT_IDLE_CALLS, PAUSE_TICK_MS, holdContinue, stopped as ledAway, tellDone, tellOpen } from './pause'
import { look, passive, step } from './record'
import { armOwed, settleOwed, undeliveredCheck } from './resume'
import { restartMoment } from './restart'
import { shadowPrepM3, startShadow } from './shadow'

/** The nudged turn ended on a user-owned question (`?` on the last non-blank line, whatever its formatting, or right before a closing list of options). */
export function endsWithQuestion(answer: string): boolean {
  return askLine(answer.split('\n').map(l => l.trim())) >= 0
}

/** `since`: the conversation and the person's last act when the turn ended; `told`: the record is told of an Esc (`tellPerson`). */
export type TurnEnd = { reason: string; answer: string; since: Since; told: Promise<void> | undefined }

/** What one plugin compaction is exempt from, and the handoff turn it follows. */
export type BoundaryOpts = {
  /** A last cycle's compaction for `cap` or `continue-off` runs although halt is on. */
  exemptHalt?: boolean
  /** The conversation and the person's last act when it was due: its continue goes by them (gate.ts). */
  since?: Since
  /** The turn before it was told that the plugin goes on with the work (the nudge's `[continue]`): without a compaction a continue comes all the same. */
  told?: true
  /** The compaction after a handoff turn: also exempt from cooldown and the target check. */
  afterHandoff?: {
    ht: string
    path: string | undefined
    /** The turn's answer carried the report (`endHandoffTurn`): no `[handoff-ack]`. */
    reported: boolean
    stats: Record<string, string | number | null>
    /** `nativeCompactSeq` when scheduled: a native compaction since then makes it a second one. */
    seq: number
  }
  /**
   * The dispatch record already written for this compaction, when a native one started while it
   * was written: the rerun after that one's end uses it (same nonce, same text), never a second
   * record (REG-boundary-205).
   */
  prepared?: { nonce: string; text: string; native: boolean; pref: ResumePref; prodConsent?: string }
  /**
   * The checkpoint already taken for this compaction, when a native compaction that was running
   * stopped it before its dispatch record was written: the rerun after that one's end reuses it
   * (same nonce, the first sweep's evidence), never a second checkpoint with the same id6, whose
   * sweep would answer `skipped: swept` with no rows.
   */
  checked?: { nonce: string; named: string | undefined; prev: string | undefined; cp: Checkpoint | undefined }
  /**
   * The idle compaction of the 55.5-min check
   * while agents run (idle.ts), with the seconds since the last main turn end. Exempt from the
   * cooldown and the target check (the check applied Claude Code's idle floor); an idle dispatch
   * record and resume block (`[idle]`), not counted for the thrash rule, and no continue after it.
   */
  idle?: { gapS: number }
  /**
   * The plugin's own idle compaction (idle.ts): its guards asked once more after the checkpoint,
   * which can take seconds, and before the dispatch record is written. A reason (a turn started
   * or ended, a compaction other than ours started or ran, a person at the prompt) stops it
   * there, with no record behind.
   */
  idleRecheck?: () => Promise<string | undefined>
}

/** Main `turn.complete`: bookkeeping, then the boundary guards and timer. */
export async function onTurnComplete(d: Deps, sid: string, t: TurnEnd): Promise<void> {
  const s = d.state
  s.mainTurnRunning = false
  // Prompts entering an idle session have all started their turns or were refused (a bound).
  s.foreignPrompts = 0
  // Before any await: a native compaction from here on makes the post-handoff one a second one.
  const seq = s.nativeCompactSeq
  // The turn our own `/compact` ran in (alive.ts): its end starts no plugin compaction.
  const ownCompactTurn = s.ownCompactTurn
  s.ownCompactTurn = false
  // A dialog still open, or one closed unanswered (timed out, dismissed); an answered one does not count.
  s.lastTurnAsksUser = s.askOpen > 0 || s.askedThisTurn || endsWithQuestion(t.answer)
  turnQuestion(s, t)
  if (t.reason !== 'answer') s.resumeAfter = false
  // A handoff turn's report is no question of the work's: what the turn before it asked still counts.
  const ht = s.handoffTurn?.phase === 'running' ? s.handoffTurn : undefined
  // One that an earlier load of this process began (a reload): only its reason is known.
  const { was } = s.auto
  if (!ht && was === undefined) {
    s.auto.asks = s.lastTurnAsksUser
    s.auto.asksHead = headingAsks(t.answer)
  }
  s.auto.dialogs.delete('main')
  s.auto.restored.delete('main')
  s.auto.calls.delete('main')
  s.auto.restoredTurn = false
  const since = t.since
  // The one rule for every automatic prompt (a continue, a resume, a handoff turn): a turn that answered it with no
  // tool call found nothing to do, or was told to stop, so nothing more goes out by itself. Only a background result
  // that was noted is new work (`ledAway`). A message of the person's in the turn makes it theirs.
  const quiet = t.reason === 'answer' && s.auto.bare === 'auto' && s.auto.led !== s.turnId
  // A message of the person's joined the turn: what it was promised holds only if it names more work by itself.
  const closes = t.reason === 'answer' && !quiet && namesWork(t.answer)
  const joined = s.auto.led !== undefined && s.auto.led === s.turnId
  // So is a person's own turn that made no tool call, an answer to a question or to "stop": it cut no work off. And one they ended with Esc.
  if (closes) {
    s.auto.led = undefined
    // It counts more than a question in the same text (not than a dialog left unanswered), and than an older summary.
    s.auto.asks = s.askOpen > 0 || s.askedThisTurn
    s.auto.asksHead = false
    if (s.auto.lane !== undefined) s.auto.lane = { finished: false, free: !s.auto.asks || s.auto.lane.free }
  } else if (quiet || s.auto.bare === 'person' || t.reason === 'aborted') s.auto.led = s.turnId ?? ''
  s.auto.bare = undefined
  if (s.auto.led !== undefined) s.resumeAfter = false
  // (What the person asked for in it and it names as work is no idle continue's.)
  const idleCont = s.auto.turn !== undefined && s.auto.turn.calls <= CONT_IDLE_CALLS && !(joined && closes)
  s.auto.turn = undefined
  // The idle episode starts at a human-origin turn's end; the timer is (re)armed at every
  // main turn end, whatever its origin.
  const endAt = await d.now()
  s.lastTurnEndAt = endAt
  s.lastTurnAnswer = t.reason === 'answer'
  if (isHuman(s.turnOrigin)) s.idleEpisode = { since: endAt, done: false }
  await recheckThresholds(d)
  await armIdle(d, sid, endAt, quiet ? { compactOn: false, turnOn: false } : idleCont ? { compactOn: false } : {})
  // Keep-warm: the gap's ping timer, beside the idle timer (keepwarm.ts decides at its due).
  await armKeepWarm(d, sid, endAt)
  // A pause outlasts a turn no person started; their Esc in one ends its pending resume.
  await look(d, sid)
  await t.told
  await tellDone(d, sid, since, t.reason === 'answer', ht !== undefined ? !ht.interjected : was !== undefined, closes)
  if (closes) await tellOpen(d, true)
  await undeliveredCheck(d, sid)
  const end = await endHandoffTurn(d, sid, t.reason, t.answer)
  let nudged = s.lastCycle
  s.lastCycle = null
  // The person used another process last: that one goes on with the work.
  if (passive(s)) return
  if (end.kind === 'done') {
    if (end.goOn !== undefined) await goOn(d, sid, end.goOn, since)
    else await dropStandIn(d, sid)
    return
  }
  if (end.kind === 'compact') {
    schedule(d, 500, { exemptHalt: end.exemptHalt, since, afterHandoff: { ht: end.ht, path: end.path, reported: end.reported, stats: end.stats, seq } })
    return
  }
  if (was !== undefined) {
    // Its report is in its folder; the compaction that follows it writes the whole form.
    if (t.reason === 'answer' && was === 'precompact') schedule(d, 500, { since, told: true })
    else if (t.reason === 'answer' && s.auto.noted) await goOn(d, sid, 'handoff', since)
    return
  }
  // A message in the turn may have ended the pause it was told of, or the hour has room again: it is no last cycle then.
  if (nudged !== null) nudged = await lastCycleOf(d, sid)
  // A handoff turn they wrote into cut work off all the same: that goes on also when no compaction follows.
  if (closes && ht?.interjected === true && ht.reason !== 'idle') s.resumeAfter = true
  // Told that the plugin goes on with the work (the nudge of a cycle that is not the last one).
  const told = s.resumeAfter && nudged === null
  const next = await turnEnds(d, sid, t, { nudged, told, idleCont, ownCompactTurn })
  if (!told || next === 'set') return
  if (next === 'none' || TASK_DONE.test(t.answer)) return dropStandIn(d, sid)
  // No compaction follows, or Claude Code compacted by itself inside the turn: the work goes on all the same.
  await goOn(d, sid, s.compactedInTurn === s.turnSeq ? 'native' : 'handoff', since)
}

/** The closing block the nudge asks for says that nothing is left (gsd.pm `_kill` reads it alike). */
const TASK_DONE = /(?:^|\n)[ \t>*_-]*Checkpoint:[^\n]*?(?:\n[ \t>*_-]*)?\bStep 1:[ \t*_]*none\b[^\w\n]{0,8}task done/

/** The first line, or two, of the block the nudge asks for, up to its Step 1; and the next field behind that on the same line. */
const BLOCK_RE = /(?:^|\n)[ \t>*_-]*Checkpoint:[^\n]*?(?:\n[ \t>*_-]*)?\bStep 1:[ \t*_]*([^\n]*)/g
const NEXT_FIELD_RE = /\s\u00b7\s+[*_]*(?:Dirty in\b[^\n:]*|In flight[*_]*(?: ?\([^)\n]*\))?|Saved|Questions)[*_]*:/

/**
 * The answer has that block, and its Step 1 is work that can start: not `none`, and held by no form a
 * summary's steps are held by (lane.ts `laneLeft`). What stands around the block says nothing here:
 * whether the person stopped the work is for the model that gets the continue (cont.ts `continueLine`).
 */
function namesWork(answer: string): boolean {
  const line = ' ' + ([...answer.matchAll(BLOCK_RE)].pop()?.[1] ?? '')
  const step = line.slice(0, NEXT_FIELD_RE.exec(line)?.index).trim()
  // The block has no Approvals section: one that the step names counts, and the continue has the model check it.
  const rows = (step.match(/\bU-\d{1,4}\b/gi) ?? []).map(u => `- ${u} approval \u2014 action a \u00b7 targets b \u00b7 standing\n`).join('')
  return /[\p{L}\p{N}]/u.test(step) && !/^[\W_]*none\b/i.test(step) &&
    laneLeft(`Status: working\nStep 1: ${step}\nGate: none\n## Next steps\n1. ${step} \u00b7 todo\n## Approvals\n${rows}`, { nonok: false, driver: false }).free
}

/** What stood in the record for the work after this turn (autorec.pm `done`) is not due after all. */
async function dropStandIn(d: Deps, sid: string): Promise<void> {
  const { op } = d.state.auto.rec
  if (op?.early === 1 && op.state === 'pending') await step(d, sid, 'settle', () => ({ id: op.id, early: 1 }))
}

type Ended = { nudged: HaltReason | null; told: boolean; idleCont: boolean; ownCompactTurn: boolean }

/**
 * What the end of a turn that was no handoff turn leads to: `set`, a compaction or a handoff turn is on
 * its way; `none`, nothing follows; `goes-on`, no compaction comes, so a turn that was told that the
 * work goes on gets its continue without one.
 */
async function turnEnds(d: Deps, sid: string, t: TurnEnd, { nudged, told, idleCont, ownCompactTurn }: Ended): Promise<'set' | 'none' | 'goes-on'> {
  const s = d.state
  const { since } = t
  // A headless session with no `/compact` path left: no plugin compaction (Claude Code rejects
  // the call there). With the path, no nudge came, so `last` is null: no handoff turn below.
  // Nor at the end of the turn our own `/compact` ran in: never a repeat without a prompt.
  if (pluginCompactOff(s) || ownCompactTurn || t.reason !== 'answer') return 'none'
  const eff: Effective = await effective(d, sid)
  if (eff.disabled) return 'goes-on'
  let tokens: number | undefined
  try {
    tokens = (await d.usage()).tokens
  } catch {
    tokens = undefined
  }
  if (tokens === undefined) return 'goes-on'
  // A continue's turn that did no work starts no compaction, on any path below, nor a pause for the
  // context it found full: each would only bring the next continue (the nudge and the idle
  // compaction keep the same rule).
  if (idleCont) {
    if (tokens >= eff.target) await log(d, sid, 'skip', { why: 'idle-continue' })
    return 'none'
  }
  await thrashCheck(d, sid, tokens >= eff.target)
  // A pause that begins here takes over what the turn leaves (`tellDone` came before it).
  await tellOpen(d, true)
  // A thrash halt found just now outranks the cap or continue-off the nudge saw.
  const last = nudged === null ? null : haltWins(d, nudged)
  let exemptHalt = false
  if (last !== null) {
    // A last cycle: no continue; its handoff turn comes before the compaction.
    if (!(await lastCycleEnd(d, sid, last))) {
      if (tokens >= eff.target) await log(d, sid, 'skip', { why: 'halt' })
      return 'none'
    }
    const h = await planHandoff(d, sid, last, eff, tokens)
    if (h) {
      startHandoffTimer(d, sid, h, since)
      return 'set'
    }
    exemptHalt = compactsAfter(last)
  }
  if (tokens < eff.target) return 'goes-on'
  if (s.askOpen > 0) {
    await log(d, sid, 'skip', { why: 'asks' })
    return 'goes-on'
  }
  if (s.halt.active && !exemptHalt) {
    await log(d, sid, 'skip', { why: 'halt' })
    return 'none'
  }
  const now = await d.now()
  if (s.lastPluginCompactAt !== undefined && now - s.lastPluginCompactAt < d.cfg.cooldown_ms) {
    await log(d, sid, 'skip', { why: 'cooldown' })
    return 'goes-on'
  }
  if (s.busy) return 'set'
  // With `precompact_turn: model`, an eligible turn end that was not nudged gets its
  // pre-compaction handoff turn first; a skip leaves the normal compaction, as with `code`.
  // A headless session gets no pre-compaction turn: the plugin submits no model turn there.
  if (!s.nudgedThisTurn && last === null && !s.halt.active && !s.headless) {
    const p = await planPrecompact(d, sid, eff, tokens)
    if (p) {
      startHandoffTimer(d, sid, p, since)
      return 'set'
    }
  }
  schedule(d, s.nudgedThisTurn || tokens >= eff.soft_max ? 500 : d.cfg.boundary_delay_ms, { exemptHalt, since, ...(told ? { told: true as const } : {}) })
  return 'set'
}

/** The continue of a turn that no plugin compaction follows though the work was to go on after it, for session `sid` only; none after one that the person led away from the work. */
async function goOn(d: Deps, sid: string, after: ContAfter, since: Since): Promise<void> {
  if (ledAway(d.state)) return
  // In the record before its short delay, so a reload in between keeps it.
  if (d.cfg.max_auto_continues_per_hour > 0) await holdContinue(d, { ...newContinue(d.state, sid, 'h-' + randomHex(8), after), ...since }, (await d.now()) + 500)
}

function schedule(d: Deps, delay: number, opts: BoundaryOpts): void {
  const s = d.state
  s.timer?.cancel()
  s.timer = d.after(delay, () => {
    s.timer = undefined
    const turns = s.turnSeq
    const since = opts.since ?? sinceNow(s)
    s.inflight = (async () => {
      const sid = await d.sessionId()
      const r = await boundary(d, opts)
      // The turn stopped the work for a compaction that then did not come: it goes on without one,
      // unless a turn ran meanwhile (it went on, or a person leads), or a native one's end is waited for.
      const goes = (opts.afterHandoff !== undefined || opts.told === true) && !opts.exemptHalt && !s.halt.active && s.turnSeq === turns
      if (goes && (r.ran ? !r.ok : s.afterNative === undefined)) await goOn(d, sid, !r.ran && r.why === 'compacted' ? 'planned' : 'handoff', since)
    })().catch(() => undefined)
  })
}

/** A handoff turn that a dialog or a draft holds up is looked at this often, a minute apart. */
const HELD_MAX = 10

/**
 * After `boundary_delay_ms` the handoff turn is opened and submitted; a main
 * `turn.start` first cancels the timer (alive.ts). If it cannot start, a `cap` or
 * `continue-off` cycle gets its normal compaction now, with the full text.
 */
function startHandoffTimer(d: Deps, sid: string, h: HandoffTurn, since: Since, delay = d.cfg.boundary_delay_ms): void {
  const s = d.state
  // Its conversation ended while its turn's end was still worked through: it is not for the next one,
  // and nothing there would ever end its timer.
  if (since.session !== s.auto.session) {
    if (s.handoffTurn === h) s.handoffTurn = undefined
    return
  }
  s.handoffTurn = h
  h.since = since
  s.timer?.cancel()
  s.timer = d.after(delay, () => {
    s.timer = undefined
    s.inflight = (async () => {
      if (s.handoffTurn !== h || h.phase !== 'delay' || s.mainTurnRunning) return
      const went = await openAndSubmit(d, sid, h, n => dispatchExists(d, sid, n))
      if (went === 'held') {
        // A dialog or text in the prompt box: a minute later again. After HELD_MAX looks the cycle
        // goes on without its handoff turn, with the compaction that has the full text.
        h.held = (h.held ?? 0) + 1
        if (h.held < HELD_MAX) {
          if (s.handoffTurn === h && !s.mainTurnRunning) startHandoffTimer(d, sid, h, since, PAUSE_TICK_MS)
          return
        }
        await skipped(d, sid, 'person', h.ht, h.reason)
      } else if (went) {
        // Deferred for a prompt that entered and has not started its turn. That turn
        // cancels the handoff turn; a prompt dropped on its way in (now, or already while the
        // close above ran) lets the delay run again.
        if (s.handoffTurn === h && h.phase === 'delay' && !s.mainTurnRunning) {
          if (s.foreignPrompts > 0) s.afterForeign = () => startHandoffTimer(d, sid, h, since)
          else startHandoffTimer(d, sid, h, since)
        }
        return
      }
      s.handoffTurn = undefined
      // The turn cannot start: a last cycle for `cap`/`continue-off` and a pre-compaction turn
      // get their normal compaction now, with the full text.
      if (isHalt(h.reason)) {
        if (compactsAfter(haltWins(d, h.reason))) await boundary(d, { exemptHalt: true, since })
      } else if (h.reason === 'precompact') await boundary(d, { since })
    })().catch(() => undefined)
  })
}

/** A main `turn.start` cancels a pending boundary or handoff-turn timer. */
export function cancelBoundary(d: Deps): void {
  d.state.timer?.cancel()
  d.state.timer = undefined
  d.state.afterNative = undefined
  d.state.afterForeign = undefined
}

/**
 * `prompt.context` once it ran in this load, else the classic SessionStart(compact)
 * when its hooks run, else the continue text. An idle compaction's block always waits for
 * `prompt.context`: only that channel adds `[idle]` and
 * re-measures it on the person's return, and only an unclaimed block on disk reaches the next
 * process (resume-persist). A load that adopted the idle record (a supervisor move, `claude
 * respawn`, `--resume`) has had no prompt yet, so the classic channel would otherwise take the
 * block at compaction time, without `[idle]` (P4 p4-20261028-005619).
 */
async function resumePref(d: Deps, sid: string, idle: boolean): Promise<ResumePref> {
  if (d.state.ctxSeen || idle) return 'prompt.context'
  const p = await d.paths()
  if (p && (await d.exists(`${p.watch}/${sid}/classic-alive.json`))) return 'sessionstart'
  return 'prompt.submit'
}

/**
 * One compaction after the handoff turn. While a native main compaction runs
 * it waits for that one's end and is then scheduled again (500 ms): `wait`. A native one that
 * compacted since the turn ended was it: `ran`. Synchronous, so a caller can check right
 * before an await-free call of `d.compact`.
 */
function nativeCheck(d: Deps, opts: BoundaryOpts): 'wait' | 'ran' | undefined {
  const ah = opts.afterHandoff
  if (!ah) return undefined
  if (d.state.nativeCompacting > 0) {
    d.state.afterNative = () => schedule(d, 500, opts)
    return 'wait'
  }
  return d.state.nativeCompactSeq !== ah.seq ? 'ran' : undefined
}

/**
 * The rows for a post-handoff compaction a native one made a second one: `skip why=compacted`,
 * and, when its dispatch record is already written (`prepared`), `compacted` with
 * `skip: native-ran` and that nonce, which closes the record: reconcile and the watcher then do
 * not report it unresolved (DP-29). `user-first`: a compaction dropped after its record
 * was written because a person came first, in any load (`skip why=user-first`).
 */
async function nativeRan(d: Deps, sid: string, opts: BoundaryOpts, skip: 'native-ran' | 'user-first' = 'native-ran'): Promise<void> {
  const ht = opts.afterHandoff?.ht ?? null
  await log(d, sid, 'skip', { why: skip === 'native-ran' ? 'compacted' : skip, ht })
  const p = opts.prepared
  if (p === undefined) return
  await log(d, sid, 'compacted', {
    nonce: p.nonce, skip, tokens_before: null, tokens_after: null, usage_present: false, ms: null,
    ...(ht !== null ? { handoff_ht: ht } : {}),
  })
}

/**
 * `$.session.compact` rejected: `compact_rejected` with Claude Code's own error text (no session
 * content; the export drops it) and its class. A headless rejection (`claude -p`, the Agent SDK)
 * also marks the load headless: no nudge or plugin compaction follows in it. Reconcile and the
 * watcher's A-17 take such a row as the dispatch's outcome: not unresolved, not `no-after`.
 */
export async function compactRejected(d: Deps, sid: string, nonce: string, err: unknown): Promise<ReturnType<typeof rejectClass>> {
  const error = rejectText(err)
  const errorClass = rejectClass(error)
  await log(d, sid, 'compact_rejected', { nonce, attempt: 1, error_class: errorClass, error })
  if (errorClass === 'headless') await markHeadless(d, sid, 'compact-rejected')
  return errorClass
}

/**
 * A person acted since the compaction was due: in this load (`since`), or in another process, which the
 * record's generation tells (one that cannot be read tells nothing); or the session is another one now.
 * While they are leaving it (pause.ts `leaving`) the answer waits.
 */
async function personFirst(d: Deps, sid: string, since: Since): Promise<boolean> {
  const s = d.state
  let now: string | undefined
  try {
    do {
      await s.auto.leaving?.over
      await look(d, sid)
      now = await d.sessionId()
    } while (s.auto.leaving !== undefined)
  } catch {
    return true
  }
  return now !== sid || !still(s, since) || s.auto.rec.gen !== s.auto.gen || passive(s)
}

/** `nativeCheck` with its rows: `ran` (a native compaction ran since), `wait`, or undefined (go on). */
async function stopForNative(d: Deps, sid: string, opts: BoundaryOpts): Promise<'wait' | 'ran' | undefined> {
  const c = nativeCheck(d, opts)
  if (c === 'ran') await nativeRan(d, sid, opts)
  return c
}

/**
 * How one `boundary()` call went. `ran: false` with the reason when it stopped before a
 * compaction was asked for (`compact-off`, `busy`, `asks-user`, `halted`, `compacted` when a
 * native one ran instead, `small-window`, `cooldown`, `small`, or what `idleRecheck` answered:
 * `busy`, `newer-turn`, `compacted`, `present`); `ran: true` once
 * `$.session.compact` or the `/compact` command was called, `ok` when it compacted through the
 * plugin, else a `failClass`: `skipped`, a rejection class (`turn-running`, `headless`, `other`)
 * or the `compact_command` result (`failed`, `unclaimed`, `rejected`). The idle timer logs a
 * refusal and counts failures from it (idle.ts); the other callers ignore it.
 */
export type BoundaryResult = { ran: false; why: string } | { ran: true; ok: boolean; failClass?: string }

const stopped = (c: 'wait' | 'ran'): BoundaryResult => ({ ran: false, why: c === 'ran' ? 'compacted' : 'busy' })

/**
 * One plugin compaction at a clean turn end, then the after-step and continue.
 * After a handoff turn it runs despite halt and cooldown, with `[handoff]` when the
 * handoff was published, and no continue follows. An idle compaction (the 55.5-min check's, and the
 * plugin's own idle compaction, idle.ts) skips the cooldown and the target, and no continue
 * follows either. Says how it went (BoundaryResult).
 */
export async function boundary(d: Deps, opts: BoundaryOpts = {}): Promise<BoundaryResult> {
  const s = d.state
  const ah = opts.afterHandoff
  const idle = opts.idle
  const since = opts.since ?? sinceNow(s)
  opts = { ...opts, since }
  if (pluginCompactOff(s)) return { ran: false, why: 'compact-off' }
  if (s.busy || userFirst(s) || passive(s)) return { ran: false, why: 'busy' }
  if (s.askOpen > 0) return { ran: false, why: 'asks-user' }
  if (s.halt.active && !opts.exemptHalt) return { ran: false, why: 'halted' }
  // No await before this check, so a native compaction's end cannot slip past unseen.
  if (nativeCheck(d, opts) === 'wait') return stopped('wait')
  const sid = await d.sessionId()
  const first = await stopForNative(d, sid, opts)
  if (first !== undefined) return stopped(first)
  const eff = await effective(d, sid)
  if (eff.disabled) return { ran: false, why: 'small-window' }
  const now = await d.now()
  if (!ah && !idle && s.lastPluginCompactAt !== undefined && now - s.lastPluginCompactAt < d.cfg.cooldown_ms) return { ran: false, why: 'cooldown' }
  const tokens = (await d.usage()).tokens
  if (!ah && !idle && (tokens === undefined || tokens < eff.target)) return { ran: false, why: 'small' }
  s.busy = true
  /** This compaction's continue, while the record holds it ahead of the compaction's end (`pendEarly`). */
  let early: Auto | undefined
  let restarting = false
  try {
    let nonce: string
    let text: string
    // `summary_form: native`: no text of ours, so no checkpoint or earlier copy for one either (a
    // headless `/compact` carries native-plus's instruction: plusText).
    let native: boolean
    let pref: ResumePref
    let prodConsent: string | undefined
    if (opts.prepared) {
      ({ nonce, text, native, pref, prodConsent } = opts.prepared)
    } else {
      native = nativeForm(d.cfg)
      let named: string | undefined
      let prev: string | undefined
      let cp: Checkpoint | undefined
      if (opts.checked) {
        // The rerun after a wait stop: the first checkpoint's nonce and evidence.
        ({ nonce, named, prev, cp } = opts.checked)
        if (s.nudgeNonce === nonce) s.nudgeNonce = undefined
      } else {
        // The nonce the nudge named in `@queue_add@` belongs to this cycle's compaction.
        named = s.nudgeNonce
        s.nudgeNonce = undefined
        nonce = named !== undefined && !(await dispatchExists(d, sid, named)) ? named : await drawNonce(n => dispatchExists(d, sid, n))
        if (!native) {
          prev = await prevCopy(d, sid, true)
          cp = await checkpoint(d, sid, nonce, d.cfg.measured_block)
        }
      }
      const measured = d.cfg.measured_block && cp ? cp.measured_block : null
      prodConsent = cp?.consent['unattended_prod_reads']
      const main: MainText = native ? { text: s.headless && plusForm(d.cfg) ? plusText(d.name, undefined) : '', tags: nativeTags(d, true) } : await mainText(d, nonce, false, prev, measured, ah?.path, sid)
      text = main.text
      pref = await resumePref(d, sid, idle !== undefined)
      // The checkpoint above can take seconds: a person may have come back since (idle only).
      const changed = opts.idleRecheck ? await opts.idleRecheck() : undefined
      if (changed !== undefined) {
        s.nudgeNonce = named
        return { ran: false, why: changed }
      }
      // The checkpoint above can take seconds: a native compaction may have started or run since.
      // Checked before the dispatch record is written, so a stop leaves no record behind,
      // and the nudge's nonce stays this cycle's for the rerun (REG-boundary-205), which
      // reuses this checkpoint.
      const again = await stopForNative(d, sid, { ...opts, checked: { nonce, named, prev, cp } })
      if (again !== undefined) {
        s.nudgeNonce = named
        return stopped(again)
      }
      // A person's turn started or their prompt entered during the checkpoint, in any load, or
      // they went to another conversation (`/clear`): nothing is compacted in front of it, and no
      // record is left behind.
      const theirs = await personFirst(d, sid, since)
      if (theirs || userFirst(s)) {
        if (since.session === s.auto.session) s.nudgeNonce = named
        return { ran: false, why: 'busy' }
      }
      s.selfNonces.add(nonce)
      await writeDispatch(d, {
        sid, nonce, agentId: null, trigger: 'plugin', channel: 'mod-self', resumePref: pref, midturn: false, tags: main.tags, text,
        ...(ah ? { handoffHt: ah.ht } : {}),
        ...(idle ? { idle } : {}),
      })
    }
    // The shadow trial's M3 moment for a plugin compaction with no handoff turn before it (off
    // without its local config); its forks start right before the call below, not awaited. The
    // plugin's own idle compaction (the 54-min timer, the 55.5-min check) is the idle moment
    // `m3-idle`, as Claude Code's idle compaction is: under "idleCompaction": false it takes
    // native's place at the same moment, so the idle arm stays one stratum (trigger `plugin` tells
    // who started it); `m3-plugin` stays the turn-end compactions of an active session.
    const shadow = ah ? undefined : await shadowPrepM3(d, sid, { kind: idle ? 'm3-idle' : 'm3-plugin', nonce, trigger: 'plugin' })
    // The usage windows before the compaction, for its change (limits.ts `recordDeltas`).
    const before = await limitsNow(d)
    const beforeAt = s.usageAt
    // `ms` on every path (as on the mod-hook path, compact.ts): from the dispatch record written
    // (or reused) to the compaction's answer. Read before the check below, so no
    // await sits between that check and the call.
    const t0 = await d.now()
    // Once more after the dispatch write, with no await between this check and the call. A
    // native compaction that started during the write: the rerun after its end reuses this
    // record (`prepared`), so a skipped native one leaves no orphan and no second record.
    const withRecord: BoundaryOpts = { ...opts, prepared: { nonce, text, native, pref, ...(prodConsent !== undefined ? { prodConsent } : {}) } }
    const goesOn = !idle && !opts.exemptHalt && (s.resumeAfter || !ledAway(s)) && d.cfg.max_auto_continues_per_hour > 0
    let person = false
    if (goesOn) {
      const a: Auto = { ...newContinue(s, sid, 'c-' + nonce, s.resumeAfter ? undefined : 'planned'), ...since }
      const held = await pendEarly(d, a)
      if (held === 'ok') early = a
      // Kept from here: a background turn that comes and goes below moves this load to the generation of now.
      person = held === 'person'
    }
    // The text above is this conversation's alone: the session's id and its record are read last.
    const theirs = (await personFirst(d, sid, since)) || person
    const late = nativeCheck(d, withRecord)
    if (late !== undefined) {
      if (late === 'ran') await nativeRan(d, sid, withRecord)
      return stopped(late)
    }
    // So for a person's turn or prompt that came since the checkpoint: the record is closed
    // (`skip: user-first`), nothing is compacted in front of it, nor in another conversation.
    if (theirs || since.session !== s.auto.session || s.auto.leaving !== undefined || userFirst(s)) {
      await nativeRan(d, sid, withRecord, 'user-first')
      return { ran: false, why: 'busy' }
    }
    const run: SelfRun = { nonce, pref, t0, before, beforeAt, native, ...(prodConsent !== undefined ? { prodConsent } : {}), ...(ah ? { ah } : {}), ...(idle ? { idle } : {}) }
    // Headless: `$.session.compact` always rejects there; the compaction runs as `/compact`.
    if (s.headless) {
      const result = await commandCompact(d, sid, run, text)
      return result === 'compacted' ? { ran: true, ok: true } : { ran: true, ok: false, failClass: result }
    }
    startShadow(d, shadow)
    // Our own session.compact hook does not run for this call, so the block is built only after it
    // resolved, while the next turn may already start: a prompt.context call then waits for it.
    const owed = armOwed(s, sid, nonce, native)
    // A background result's turn that ran while this was prepared is compacted too: it is over, and
    // nothing else goes on with the work.
    const turn0 = s.turnSeq
    try {
      let r
      try {
        r = await (native ? d.compact() : d.compact(text))
      } catch (err) {
        return { ran: true, ok: false, failClass: await compactRejected(d, sid, nonce, err) }
      }
      owed.compacted = true
      owed.replaces = r.skip === undefined
      let settled: boolean
      try {
        settled = await settleSelf(d, sid, run, r)
      } catch {
        // Only the bookkeeping after the call failed: it compacted unless Claude Code skipped it,
        // which is what the idle failure count goes by. Nothing follows either way.
        return r.skip === undefined ? { ran: true, ok: true } : { ran: true, ok: false, failClass: 'skipped' }
      }
      if (!settled) return { ran: true, ok: false, failClass: 'skipped' }
    } finally {
      settleOwed(s, owed)
    }
    // A planned compaction continues too, but not a last cycle's (its pause or the setting decides),
    // nor after a turn that the person led away from the work, nor when a turn ran since.
    const planned = !idle && !opts.exemptHalt && !ledAway(s) && !s.resumeAfter && s.turnSeq === turn0 && d.cfg.max_auto_continues_per_hour > 0
    if (planned) s.resumeAfter = true
    if (s.resumeAfter) s.auto.next = { ...newContinue(s, sid, 'c-' + nonce, planned ? 'planned' : undefined), ...since, inline: true }
    // The restart moment, before the continue; an armed restart owns the
    // continue (it runs it once if the restart fails before the process ends).
    await guarded(d, sid, 'restart', async () => {
      restarting = await restartMoment(d, sid, { cont: !idle })
    })
    // Like Claude Code's own idle compaction, the plugin's sends nothing after it: the resume
    // block waits for the next turn (a background result or the person's return).
    if (!idle && !restarting) {
      if (s.auto.next !== undefined) early = undefined
      await guarded(d, sid, 'continue', () => autoContinue(d, sid))
    }
    // The block not carried by a continue waits for prompt.context; the cap may have entered halt.
    if (s.pending && s.pending.nonce === nonce) s.pending.outcome.halt = s.halt.active
    // A pause's pending resume reads what this compaction's summary leaves to do.
    await tellOpen(d, true)
    return { ran: true, ok: true }
  } finally {
    // The compaction did not come about, or nothing goes on after it. (One that a turn was told of is
    // replaced by the continue that comes without a compaction, `schedule`.)
    if (early !== undefined && (restarting || (opts.told !== true && ah === undefined))) await dropEarly(d, early).catch(() => undefined)
    s.busy = false
  }
}

/** One plugin compaction's dispatch, as the boundary prepared it, for the steps after its result. */
type SelfRun = {
  nonce: string
  /** Its record is tagged `native` (compact.ts AfterArgs). */
  native?: boolean
  pref: ResumePref
  t0: number
  prodConsent?: string
  ah?: NonNullable<BoundaryOpts['afterHandoff']>
  /** An idle compaction (`BoundaryOpts.idle`): no thrash entry, an idle after-step. */
  idle?: NonNullable<BoundaryOpts['idle']>
  /** The usage windows read right before the compaction (none: not read, as on the headless path). */
  before?: Limit[]
  /** When that reading was last refreshed (`LoadState.usageAt` then), for its age. */
  beforeAt?: number
}

/** The usage windows now, or undefined when the reading fails. */
async function limitsNow(d: Deps): Promise<Limit[] | undefined> {
  try {
    return (await d.usage()).rateLimits
  } catch {
    return undefined
  }
}

/**
 * A plugin compaction's result: its `compacted` row, the cache rows, the cooldown and thrash
 * bookkeeping and the after-step. False when the compaction was skipped.
 * Shared by the self-call and, inside our own hook, by a headless session's `/compact`.
 */
async function settleSelf(d: Deps, sid: string, run: SelfRun, r: SessionCompactResult): Promise<boolean> {
  const s = d.state
  const { nonce, ah } = run
  const ht: Record<string, string> = ah ? { handoff_ht: ah.ht } : {}
  if (r.skip !== undefined) {
    await log(d, sid, 'compacted', { nonce, skip: skipClass(r.skip), tokens_before: null, tokens_after: null, usage_present: false, ms: (await d.now()) - run.t0, ...ht })
    return false
  }
  // The plan windows before and after it (the compaction's own response refreshes them); their
  // change is the measure the limit band goes by.
  const limitsAfter = run.before !== undefined ? await limitsNow(d) : undefined
  const pb = planShares(run.before)
  const pa = planShares(limitsAfter)
  const t1 = await d.now()
  // The source of both readings (the session's own) and their ages, by plan window kind.
  const plan = (l: Limit[] | undefined): Limit[] => (l ?? []).filter(x => x.kind in pb || x.kind in pa)
  const ub = usageFields(ownReadings(plan(run.before), run.beforeAt), run.t0)
  const ua = usageFields(ownReadings(plan(limitsAfter), s.usageAt), t1)
  await log(d, sid, 'compacted', {
    nonce, skip: null, tokens_before: r.tokensBefore ?? null, tokens_after: r.tokensAfter ?? null,
    usage_present: r.usage !== undefined, ms: t1 - run.t0, ...ht,
    ...(Object.keys(pb).length > 0 || Object.keys(pa).length > 0
      ? { pct_before: pb, pct_after: pa, usage_src: [...new Set([...ub.usage_src, ...ua.usage_src])], usage_age_s_before: ub.usage_age_s, usage_age_s_after: ua.usage_age_s }
      : {}),
  })
  if (run.before !== undefined) await recordDeltas(d, run.before, limitsAfter)
  await cacheRows(d, sid, nonce, r, true, 'main')
  s.lastPluginCompactAt = await d.now()
  // An idle compaction ends no nudged cycle: the thrash rule does not count it.
  if (!run.idle) await countCompaction(d, sid)
  const msgs = r.messages
  const before = r.tokensBefore
  const after = r.tokensAfter
  // The tasks a notification reported ended while this block was owed (resume.ts pendingNotified).
  const owed = s.owed?.nonce === nonce && s.owed.sid === sid ? s.owed : undefined
  const failed = await guarded(d, sid, 'after-step', () => afterStep(d, {
    sid, nonce, agentId: null, midturn: false, resumePref: run.pref, messages: msgs, tokensBefore: before, tokensAfter: after,
    ...(ah?.path !== undefined ? { handoff: { published: ah.path, ...(ah.reported ? {} : { ack: true }) } } : {}),
    ...(ah ? { stats: ah.stats } : {}),
    ...(run.prodConsent !== undefined ? { prodConsent: run.prodConsent } : {}),
    ...(run.idle ? { idle: true } : {}),
    ...(run.native === true ? { native: true } : {}),
    ...(owed ? { notified: owed.notified } : {}),
  }))
  if (failed !== undefined) stepFailedLine(d, failed, t => sessionLine(d, sid, t))
  // The plugin's own idle compaction arms the away digest as Claude Code's does
  // (compact.ts onCompact): under `"idleCompaction": false` it is the only idle compaction there is.
  // armDigest skips while anything runs; submitDigest skips a headless session.
  if (run.idle) await guarded(d, sid, 'digest', () => armDigest(d, sid, nonce))
  return true
}

/** The `/compact` runs that may fail in a row before the path is off for the load. */
export const COMMAND_FAILS_MAX = 2

/**
 * A headless session's plugin compaction: a bare `/compact` (`$.command.run`; no arguments, so
 * the transcript's command row carries none of our text), which our own `session.compact` hook
 * claims and shapes with `text` (`onOwnCompact`). No continue follows: the session waits for its
 * next prompt, which gets the resume block (prompt.context). One `compact_command` row says how
 * it went. Anything but a compaction our hook shaped is a failure (skipped, no result, unclaimed,
 * Claude Code's reason, a rejected call): it starts the cooldown, so the next turn end does not
 * retry at once; one that cannot work later in the load (`no-command`, `input-ended`), or the
 * second in a row, turns the path off (`compactOff`).
 */
async function commandCompact(d: Deps, sid: string, run: SelfRun, text: string): Promise<string> {
  const s = d.state
  const own: OwnCompact = {
    nonce: run.nonce, text, pref: run.pref, t0: run.t0, claimed: false,
    ...(run.prodConsent !== undefined ? { prodConsent: run.prodConsent } : {}),
    ...(run.ah ? { ht: run.ah.ht } : {}),
  }
  ownRuns.set(own, run)
  s.ownCompact = own
  let out: CommandOut
  try {
    out = await d.compactCommand()
  } catch (err) {
    out = { rejected: err }
  } finally {
    if (s.ownCompact === own) s.ownCompact = undefined
    ownRuns.delete(own)
  }
  return commandOutcome(d, sid, own, out)
}

/**
 * How our `/compact` went, as one `compact_command` row. Only `compacted` (our hook claimed it
 * and it compacted) resets the failure count. Every other outcome is a failure: it starts the
 * cooldown and counts toward `COMMAND_FAILS_MAX`, so a /compact that did not do its job is never
 * repeated at once (the end of the turn Claude Code ran it in comes right after it). They are
 * `skipped` (claimed, the compaction skipped), `failed` with a class (claimed with no result,
 * as when the compaction beneath our hook threw; or Claude Code's reason as the output),
 * `unclaimed` (it compacted without reaching our hook as ours: unshaped, no after-step), and
 * `rejected` (the call rejected) with the class and the text.
 */
export async function commandOutcome(d: Deps, sid: string, own: OwnCompact, out: CommandOut): Promise<string> {
  const s = d.state
  if (own.claimed && own.result !== undefined && own.result.skip === undefined) {
    s.commandFails = 0
    await log(d, sid, 'compact_command', { nonce: own.nonce, result: 'compacted', error_class: null, error: null })
    return 'compacted'
  }
  const rejected = 'rejected' in out
  const failText = rejected ? rejectText(out.rejected) : out.text !== undefined ? rejectText(out.text) : undefined
  let row: { result: string; error_class: ReturnType<typeof commandClass> | null; error: string | null }
  if (own.claimed && own.result !== undefined) {
    row = { result: 'skipped', error_class: null, error: null }
  } else if (own.claimed) {
    row = { result: 'failed', error_class: commandClass(failText ?? ''), error: failText ?? null }
  } else if (failText === undefined) {
    // It compacted, but not through our hook as ours: the dispatch gets no after-step (reconcile
    // and the watcher report it). It also counts for the thrash rule.
    await countCompaction(d, sid)
    row = { result: 'unclaimed', error_class: null, error: null }
  } else {
    row = { result: rejected ? 'rejected' : 'failed', error_class: commandClass(failText), error: failText }
  }
  await log(d, sid, 'compact_command', { nonce: own.nonce, ...row })
  s.lastPluginCompactAt = await d.now()
  s.commandFails++
  const cls = row.error_class
  if (cls === 'no-command' || cls === 'input-ended' || s.commandFails >= COMMAND_FAILS_MAX) await compactOff(d, sid)
  return row.result
}

/** What `$.command.run` answered: the command's output text, or the call's rejection. */
export type CommandOut = { text: string | undefined } | { rejected: unknown }

/** The boundary's run for each `/compact` in flight (read by our hook). */
const ownRuns = new WeakMap<OwnCompact, SelfRun>()

type CompactNext = (e: SessionCompactInput) => Promise<SessionCompactResult>

/**
 * Our `session.compact` hook for our own `/compact` (claimed by `claimOwnCompact`): our text
 * after any instructions already there, then the after-step here, where the summary messages
 * are (`$.command.run` returns only text). Nothing after `next` may throw: the hook's `.catch`
 * would replay the result, but the steps after it are ours to finish or log.
 */
export async function onOwnCompact(d: Deps, sid: string, e: SessionCompactInput, own: OwnCompact, next: CompactNext): Promise<SessionCompactResult> {
  const run = ownRuns.get(own) ?? { nonce: own.nonce, pref: own.pref, t0: own.t0, ...(own.prodConsent !== undefined ? { prodConsent: own.prodConsent } : {}) }
  // a person's `/compact` with a note, taken for ours, gets no instruction beside it either
  const r = await next(withText(e, run.native === true && own.text !== '' ? plusText(d.name, e.instructions) : own.text))
  own.result = r
  await guarded(d, sid, 'own-compact', () => settleSelf(d, sid, run, r))
  return r
}
