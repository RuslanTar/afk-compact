// Auto-continue, the hourly cap, halt mode and the thrash rule.
import type { Deps } from './deps'
import { submitPending, submitSettled, userFirst } from './deps'
import type { Verdict } from './detect'
import { isOk } from './detect'
import type { HaltReason } from './handoff-turn'
import { claimBy } from './helper'
import { helperMissing, log, stamp } from './log'
import { claimedElsewhere, logOutcome } from './resume'
import { submitDropped } from './idle'
import type { ContAfter } from './pause'
import { dropPause, nothingLeft, startPause } from './pause'

export const HOUR_MS = 3600000

/**
 * The continue text's fixed line (the resume block follows when the measure requires it). Its
 * opening tells the helper (gsd.pm `_note`) that the turn goes on with the work: a compaction came
 * before it, or (`pause`, `handoff`) none did. A turn that finds nothing to start ends at once, so
 * it invents no work and repeats no question.
 */
export function continueLine(name: string, after?: ContAfter): string {
  const why = after === 'pause' || after === 'handoff' ? 'automatic work goes on now.' : 'the session was compacted at the checkpoint you reached.'
  return `Note from the user's ${name} plugin: ${why} Continue from Step 1 of the summary, or from the next step that can start; first act on any background result that was only noted. Questions the user owns stay open. ` +
    'If nothing can start (every step waits for a running job or for the user), make no tool call, repeat no question and invent no work: end the turn with one short line that says what the work waits for. Never ask the user to write just so that the work goes on.'
}

async function haltPath(d: Deps, sid: string): Promise<string | undefined> {
  const p = await d.paths()
  return p ? `${p.watch}/${sid}/halt.json` : undefined
}

/** Reads `<watch>/<sid>/halt.json` into the load state (a reload keeps halt mode, but for one a misread summary caused). */
export async function loadHalt(d: Deps, sid: string): Promise<void> {
  const path = await haltPath(d, sid)
  if (!path) return
  const t = await d.read(path)
  if (t === undefined) return
  try {
    const j = JSON.parse(t) as { active?: unknown; reason?: unknown; since?: unknown }
    if (j.active !== true) return
    if (j.reason === '2-nonok' && typeof j.since === 'string' && (await falseAlarm(d, `${path.slice(0, -'halt.json'.length)}compactions.jsonl`, Date.parse(j.since)))) {
      await d.write(path, JSON.stringify({ active: false, reason: null, since: await stamp(d, await d.now(), false) }) + '\n')
      await log(d, sid, 'halt', { reason: '2-nonok', active: false })
      return
    }
    d.state.halt = { active: true, reason: typeof j.reason === 'string' ? j.reason : null }
  } catch {
    // an unreadable file leaves halt mode off
  }
}

/** How long before its halt the compaction that caused it may have ended. */
const HALT_LAG_MS = 5 * 60000

/**
 * A `2-nonok` halt that rested on a misread summary: versions before 0.1.25 read a complete summary as
 * `truncated` when Claude Code (2.1.346 and later) added more lines after it than they knew. The
 * PostCompact hook read the summary without those lines, so its own verdict in the session's
 * compaction rows tells: the halt's compaction (the last main row at the halt, at most HALT_LAG_MS
 * before it) reads ok there. No such row, or any other verdict: the halt stands.
 */
async function falseAlarm(d: Deps, rows: string, since: number): Promise<boolean> {
  const t = Number.isNaN(since) ? undefined : await d.read(rows)
  let last: { verdict?: unknown; verdict_source?: unknown } | undefined
  for (const line of (t ?? '').split('\n')) {
    if (!line.includes('"compaction"')) continue
    try {
      const r = JSON.parse(line) as { ev?: unknown; actor?: unknown; ts?: unknown; verdict?: unknown; verdict_source?: unknown }
      const at = typeof r.ts === 'string' ? Date.parse(r.ts) : NaN
      // `since` has no milliseconds
      if (r.ev === 'compaction' && r.actor === 'main' && at < since + 1000 && at >= since - HALT_LAG_MS) last = r
    } catch {
      // a cut row tells nothing
    }
  }
  return last !== undefined && last.verdict_source === 'postcompact' && typeof last.verdict === 'string' && isOk(last.verdict as Verdict)
}

export async function enterHalt(d: Deps, sid: string, reason: '2-nonok' | 'thrash' | 'cap'): Promise<void> {
  const s = d.state
  if (s.halt.active) return
  s.halt = { active: true, reason }
  const path = await haltPath(d, sid)
  const since = await stamp(d, await d.now(), false)
  if (path) await d.write(path, JSON.stringify({ active: true, reason, since }) + '\n')
  await log(d, sid, 'halt', { reason, active: true })
  const due = await startPause(d, sid, reason)
  if (path && due !== undefined && s.halt.active) await d.write(path, JSON.stringify({ active: true, reason, since, resume_at: await stamp(d, due, false) }) + '\n')
}

/** A user-originated main turn clears halt mode and resets the counters; no resume is pending any more. */
export async function clearHalt(d: Deps, sid: string): Promise<void> {
  const s = d.state
  if (!s.halt.active) return
  s.consecutiveNonOk = 0
  s.pluginCompactions = []
  await liftHalt(d, sid)
  await d.storeSet(`cont:${sid}`, [])
  await dropPause(d, sid)
}

/**
 * Halt mode off. A pause that ended by itself (pause.ts) keeps its evidence: one more failed
 * summary, or one more refill, starts the next pause, and the hour's continues still count.
 */
export async function liftHalt(d: Deps, sid: string): Promise<void> {
  const s = d.state
  const was = s.halt.reason
  s.halt = { active: false, reason: null }
  s.consecutiveNonOk = Math.min(s.consecutiveNonOk, 1)
  s.pluginCompactions = s.pluginCompactions.slice(-1)
  const path = await haltPath(d, sid)
  if (path) await d.write(path, JSON.stringify({ active: false, reason: null, since: await stamp(d, await d.now(), false) }) + '\n')
  await log(d, sid, 'halt', { reason: was, active: false })
}

/** Counts a main verdict for the 2-consecutive-non-ok rule. */
export async function countVerdict(d: Deps, sid: string, ok: boolean): Promise<void> {
  const s = d.state
  s.consecutiveNonOk = ok ? 0 : s.consecutiveNonOk + 1
  if (s.consecutiveNonOk >= 2) await enterHalt(d, sid, '2-nonok')
}

/**
 * Thrash: two consecutive plugin compactions, each followed by tokens at or above `target`
 * again within fewer than 3 main turns. Called at every main `turn.complete`.
 */
export async function thrashCheck(d: Deps, sid: string, atTarget: boolean): Promise<void> {
  const s = d.state
  const last = s.pluginCompactions[s.pluginCompactions.length - 1]
  if (last && last.refilled === null) {
    const turns = s.turnSeq - last.turnSeq
    if (turns >= 1 && turns < 3 && atTarget) last.refilled = true
    else if (turns >= 3) last.refilled = false
  }
  const n = s.pluginCompactions.length
  const a = s.pluginCompactions[n - 2]
  const b = s.pluginCompactions[n - 1]
  if (!s.halt.active && a?.refilled === true && b?.refilled === true) {
    await log(d, sid, 'thrash', { compactions: 2 })
    await enterHalt(d, sid, 'thrash')
  }
}

/** Auto-continue stamps of the last 60 min (`$.store` key `cont:<sid>`, survives reloads). */
export async function contStamps(d: Deps, sid: string, now: number): Promise<number[]> {
  const raw = await d.storeGet(`cont:${sid}`)
  return (Array.isArray(raw) ? raw : []).filter((t): t is number => typeof t === 'number' && now - t < HOUR_MS)
}

/**
 * The last cycle, computed at the nudge: halt mode (`2-nonok`, `thrash`, `cap`), the
 * hourly cap already reached (`cap`, checked now, not after the compaction), or
 * `max_auto_continues_per_hour` 0 (`continue-off`); null for a cycle that will auto-continue.
 */
export async function lastCycleOf(d: Deps, sid: string): Promise<HaltReason | null> {
  const s = d.state
  if (s.halt.active) return s.halt.reason === 'thrash' || s.halt.reason === 'cap' ? s.halt.reason : '2-nonok'
  const max = d.cfg.max_auto_continues_per_hour
  if (max === 0) return 'continue-off'
  return (await contStamps(d, sid, await d.now())).length >= max ? 'cap' : null
}

/**
 * The nudged turn of a last cycle ended with `answer`: no auto-continue follows. A capped cycle
 * enters halt `cap` now, before its handoff turn and compaction; the `continue` row says
 * why this cycle does not continue.
 */
export async function lastCycleEnd(d: Deps, sid: string, last: HaltReason): Promise<void> {
  d.state.resumeAfter = false
  if (last === 'cap') {
    await log(d, sid, 'continue_capped', { continues_last_hour: (await contStamps(d, sid, await d.now())).length })
    await enterHalt(d, sid, 'cap')
  }
  await log(d, sid, 'continue', { result: last === 'continue-off' ? 'skipped:disabled' : `halt:${last}`, continues_last_hour: null })
}

/**
 * autoContinue's own checks, with no row and no change: whether the
 * continue after this compaction would be submitted (`go`), else why not: `not-after` (no
 * planned compaction), `halt`, `finished` or `asks-user` (pause.ts `nothingLeft`), `disabled`
 * (`max_auto_continues_per_hour` 0) or
 * `cap` (the hour's continues used up: autoContinue would enter halt, so no restart runs there).
 */
export async function continueDecision(d: Deps, sid: string): Promise<{ go: boolean; why?: 'not-after' | 'halt' | 'finished' | 'asks-user' | 'disabled' | 'cap' }> {
  const s = d.state
  if (!s.resumeAfter) return { go: false, why: 'not-after' }
  if (s.halt.active) return { go: false, why: 'halt' }
  const left = nothingLeft(s)
  if (left !== undefined) return { go: false, why: left }
  const max = d.cfg.max_auto_continues_per_hour
  if (max === 0) return { go: false, why: 'disabled' }
  if ((await contStamps(d, sid, await d.now())).length >= max) return { go: false, why: 'cap' }
  return { go: true }
}

/**
 * The continue a restart carried, submitted in the new load: the `cont:<sid>`
 * stamp, `continue {result: submitted, after: restart}` and the bare continue line (the resume
 * block arrives by `prompt.context` from the armed record). False when the cap is used up or the
 * submit failed (`skipped:submit-failed`).
 */
export async function submitContinue(d: Deps, sid: string): Promise<boolean> {
  const s = d.state
  const max = d.cfg.max_auto_continues_per_hour
  const now = await d.now()
  const stamps = await contStamps(d, sid, now)
  if (s.halt.active || max === 0 || stamps.length >= max) return false
  const text = continueLine(d.name)
  stamps.push(now)
  await d.storeSet(`cont:${sid}`, stamps)
  await log(d, sid, 'continue', { result: 'submitted', continues_last_hour: stamps.length, after: 'restart' })
  submitPending(s, text, true)
  try {
    await d.submit(text)
    return true
  } catch {
    submitSettled(s)
    await log(d, sid, 'continue', { result: 'skipped:submit-failed', continues_last_hour: stamps.length, after: 'restart' })
    return false
  }
}

/**
 * After a planned compaction (a nudge drove it, or the turn-end target did) or when a pause ends:
 * one continue, not in halt mode, not when nothing is left to do (pause.ts `nothingLeft`), under
 * the hourly cap. The resume block rides along when the `prompt.submit` claim is still free.
 * `failed`: Claude Code or a hook refused the submit, and no person's prompt was the reason.
 */
export async function autoContinue(d: Deps, sid: string): Promise<'submitted' | 'failed' | 'none'> {
  const s = d.state
  const after = s.auto.after
  s.auto.after = undefined
  if (!s.resumeAfter) return 'none'
  s.resumeAfter = false
  if (s.halt.active) {
    await log(d, sid, 'continue', { result: `halt:${s.halt.reason ?? 'unknown'}`, continues_last_hour: null })
    return 'none'
  }
  const left = nothingLeft(s)
  if (left !== undefined) {
    await log(d, sid, 'skip', { why: left })
    return 'none'
  }
  const max = d.cfg.max_auto_continues_per_hour
  if (max === 0) {
    await log(d, sid, 'continue', { result: 'skipped:disabled', continues_last_hour: null })
    return 'none'
  }
  const now = await d.now()
  const key = `cont:${sid}`
  const stamps = await contStamps(d, sid, now)
  // The nudge already called a capped cycle a last cycle (lastCycleOf); this is the backstop.
  if (stamps.length >= max) {
    await log(d, sid, 'continue_capped', { continues_last_hour: stamps.length })
    await enterHalt(d, sid, 'cap')
    return 'none'
  }
  let text = continueLine(d.name, after)
  // A main prompt.context call waits for this block or is taking it (resume.ts contextBlock): it
  // goes to the turn that call serves, the first after the compaction, and the continue goes
  // without it; that delivery writes the block's outcome row.
  const held = s.pending !== undefined && s.pending.nonce === s.ctxTaking ? s.pending : undefined
  const pend = s.pending && s.pending.sid === sid && held === undefined ? s.pending : undefined
  // A `/clear` since the compaction: the old session's continue (and its block)
  // never reaches the new conversation. Checked before the `prompt.submit` claim: the rollup
  // reads the claim file first, so a claim for a block this continue then drops would report
  // it delivered. A block another channel already claimed keeps that channel.
  if ((await d.sessionId()) !== sid) {
    if (pend) s.pending = undefined
    await submitDropped(d, sid, 'continue')
    if (pend) {
      const where = await claimedElsewhere(d, pend)
      await logOutcome(d, sid, pend.nonce, pend.outcome, where === 'undelivered' ? 'dropped:session-end' : where)
    }
    return 'none'
  }
  // A person's turn runs or their prompt is entering: a continue would run after it and take the
  // block that turn should get. Our prompt.submit hook checks again, with no await before the drop.
  if (userFirst(s)) {
    await log(d, sid, 'continue', { result: 'skipped:user-first', continues_last_hour: null })
    // prompt.context may have been read already (after the compaction, before that turn).
    if (pend) d.invalidateContext()
    return 'none'
  }
  /** Where this continue leaves the pending block (`resume`). */
  let resume: string | undefined
  if (pend) {
    const c = await claimBy(d, sid, pend.nonce, 'prompt.submit')
    if (c.result === 'failed') await helperMissing(d, sid, 'claim')
    if (c.result !== 'TAKEN') {
      text += '\n\n' + pend.block
      resume = 'delivered:prompt.submit'
    } else resume = 'delivered:' + (c.by ?? 'unknown')
    s.pending = undefined
  }
  stamps.push(now)
  await d.storeSet(key, stamps)
  await log(d, sid, 'continue', { result: 'submitted', continues_last_hour: stamps.length, ...(after !== undefined ? { after } : {}) })
  submitPending(s, text, true)
  s.contSubmitting = true
  let submitted = true
  try {
    await d.submit(text)
  } catch {
    submitted = false
    submitSettled(s)
    if (userFirst(s)) {
      // Our prompt.submit hook dropped it: a user prompt came first. The stamp is not spent, and a
      // block this continue claimed goes to that prompt's turn by prompt.context.
      s.contSubmitting = false
      await d.storeSet(key, (await contStamps(d, sid, now)).filter(t => t !== now))
      await log(d, sid, 'continue', { result: 'skipped:user-first', continues_last_hour: null })
      if (pend && resume === 'delivered:prompt.submit' && s.pending === undefined) {
        pend.heldClaim = true
        s.pending = pend
        d.invalidateContext()
      }
      return 'none'
    }
    await log(d, sid, 'continue', { result: 'skipped:submit-failed', continues_last_hour: stamps.length })
  }
  s.contSubmitting = false
  // Read by that row when it is written after this point.
  if (held) held.outcome.continued = submitted
  if (pend && resume !== undefined) {
    pend.outcome.continued = submitted
    pend.outcome.halt = s.halt.active
    await logOutcome(d, sid, pend.nonce, pend.outcome, submitted || resume !== 'delivered:prompt.submit' ? resume : 'undelivered')
  }
  return submitted ? 'submitted' : 'failed'
}
