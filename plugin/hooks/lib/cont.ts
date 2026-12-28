// Auto-continue, the hourly cap, halt mode and the thrash rule.
import type { Deps } from './deps'
import type { Verdict } from './detect'
import { isOk } from './detect'
import type { Auto, ContAfter } from './gate'
import { HOUR_MS, ask, claimAuto, sinceKey, sinceNow, submitAuto } from './gate'
import type { HaltReason } from './handoff-turn'
import { claimBy } from './helper'
import { helperMissing, log, stamp } from './log'
import { randomHex } from './nonce'
import { claimedElsewhere, continueBlock, logOutcome } from './resume'
import { submitDropped } from './idle'
import type { Reason } from './pause'
import { armPause, capDue, dropHeld, holdContinue, noteResume, nothingLeft, saveEvidence, startPause } from './pause'

/**
 * The continue text's fixed line (the resume block follows when the measure requires it). Its
 * opening tells the helper (gsd.pm `_note`) that the turn goes on with the work: a compaction came
 * before it, or (`pause`, `handoff`) none did. It may come in doubt (pause.ts `nothingLeft`), so it
 * says to act on nothing that waits for approval, to repeat no question and to stop in one line. In
 * live runs a session stopped at an open question though other work was free, asked for a go-ahead
 * on work already ordered, and named the open items again: the text rules out each.
 */
export function continueLine(name: string, after?: ContAfter): string {
  const why = after === 'pause' || after === 'handoff' ? 'automatic work goes on now.' : 'the session was compacted at the checkpoint you reached.'
  return `Note from the user's ${name} plugin: ${why} Continue from Step 1 of the summary, or from the first step that can start; first act on any background result that was only noted. ` +
    'An open question or approval blocks only the steps that depend on it: do nothing that waits for the user\'s answer or approval, and do every other step they already asked for; only a gated step needs a new go-ahead. ' +
    'If nothing can start (every step waits for a running job or for the user), make no tool call, repeat no question and invent no work: reply with one line of at most 15 words that says whether it waits for a job or the user, without the open items, even where the resume block asks for them. Never ask the user to write just so that the work goes on.'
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

/**
 * The session pauses (pause.ts). A pause that is on takes a graver reason over (failed summaries or
 * a loop after the hourly cap) and keeps its time; another one changes nothing. Nothing when `sid`
 * is not this load's conversation any more: a compaction it started may end after a `/clear`.
 */
export async function enterHalt(d: Deps, sid: string, reason: Reason): Promise<void> {
  const s = d.state
  if (s.auto.sid !== sid) return
  const on = s.halt.active
  if (on && (reason === 'cap' || s.halt.reason !== 'cap')) return
  s.halt = { active: true, reason }
  const path = await haltPath(d, sid)
  const since = await stamp(d, await d.now(), false)
  if (path) await d.write(path, JSON.stringify({ active: true, reason, since }) + '\n')
  await log(d, sid, 'halt', { reason, active: true })
  const due = on ? await armPause(d, sid) : await startPause(d, sid, reason)
  if (path && due !== undefined && s.halt.active) await d.write(path, JSON.stringify({ active: true, reason, since, resume_at: await stamp(d, due, false) }) + '\n')
}

/** `halt.json` promises no resume any more (the person pressed Esc). */
export async function noResume(d: Deps, sid: string): Promise<void> {
  const path = await haltPath(d, sid)
  const t = path === undefined ? undefined : await d.read(path)
  if (path === undefined || t === undefined) return
  try {
    const { resume_at: at, ...rest } = JSON.parse(t) as Record<string, unknown>
    if (at !== undefined) await d.write(path, JSON.stringify(rest) + '\n')
  } catch {
    // an unreadable file promises nothing
  }
}

/** A message of the person's: halt mode ends with its counters, and nothing waits any more. The day's resumes still count. */
export async function clearHalt(d: Deps, sid: string): Promise<void> {
  const s = d.state
  if (s.auto.held !== undefined || s.halt.active) await dropHeld(d, sid)
  if (!s.halt.active) return
  s.consecutiveNonOk = 0
  s.pluginCompactions = []
  await liftHalt(d, sid)
  await d.storeSet(`cont:${sid}`, [])
  await d.storeSet(sinceKey(sid), await d.now())
}

/**
 * Halt mode off. A pause that ended by itself (pause.ts) keeps its evidence, one short of the next
 * pause: one more failed summary, or one more refill, starts it.
 */
export async function liftHalt(d: Deps, sid: string): Promise<void> {
  const s = d.state
  const was = s.halt.reason
  s.halt = { active: false, reason: null }
  s.consecutiveNonOk = Math.min(s.consecutiveNonOk, 1)
  if (looped(s.pluginCompactions)) s.pluginCompactions = s.pluginCompactions.slice(-1)
  await saveEvidence(d, sid)
  const path = await haltPath(d, sid)
  if (path) await d.write(path, JSON.stringify({ active: false, reason: null, since: await stamp(d, await d.now(), false) }) + '\n')
  await log(d, sid, 'halt', { reason: was, active: false })
}

/** Counts a main verdict for the 2-consecutive-non-ok rule. */
export async function countVerdict(d: Deps, sid: string, ok: boolean): Promise<void> {
  const s = d.state
  if (s.auto.sid !== sid) return
  s.consecutiveNonOk = ok ? 0 : s.consecutiveNonOk + 1
  await saveEvidence(d, sid)
  if (s.consecutiveNonOk >= 2) await enterHalt(d, sid, '2-nonok')
}

function looped(c: Deps['state']['pluginCompactions']): boolean {
  return c[c.length - 2]?.refilled === true && c[c.length - 1]?.refilled === true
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
    await saveEvidence(d, sid)
  }
  if ((!s.halt.active || s.halt.reason === 'cap') && looped(s.pluginCompactions)) {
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

/** How a continue went (`sendContinue`). */
export type Sent = { result: 'submitted' | 'failed' | 'later' | 'stop' | 'taken' | 'spent' } | { result: 'cap'; due: number }

/**
 * Sends one continue (`a`): the gate, the hourly cap, the resume block (built again when it is old,
 * resume.ts `continueBlock`), the claims, then the submit behind the gate once more (gate.ts
 * `submitAuto`). `later`: a dialog, the prompt box or a turn holds it up, or the claim could not be
 * asked; nothing is spent and the block waits. `failed`: Claude Code or a hook refused it (spent).
 */
export async function sendContinue(d: Deps, a: Auto, withBlock = true): Promise<Sent> {
  const s = d.state
  const { sid } = a
  const v = await ask(d, a)
  if (v === 'stop') return stopped(d, a)
  if (v !== 'go') return { result: v }
  const now = await d.now()
  const room = await capDue(d, sid, now)
  if (room > now) return { result: 'cap', due: room }
  // A main prompt.context call waits for this block or is taking it (resume.ts contextBlock): it
  // goes to the turn that call serves, the first after the compaction, and the continue goes
  // without it; that delivery writes the block's outcome row.
  const taking = (): boolean => s.pending !== undefined && s.pending.nonce === s.ctxTaking
  const held = withBlock && taking() ? s.pending : undefined
  let pend = withBlock && s.pending?.sid === sid && !taking() ? s.pending : undefined
  const block = pend !== undefined ? await continueBlock(d, pend) : ''
  const c = await claimAuto(d, a)
  if (c.result === 'failed') {
    await helperMissing(d, sid, 'continue-claim')
    return { result: 'later' }
  }
  if (c.result === 'CAP') return { result: 'cap', due: c.due }
  if (c.result === 'BUDGET') return { result: 'spent' }
  if (c.result === 'TAKEN') {
    await log(d, sid, 'continue', { result: 'skipped:taken', continues_last_hour: null })
    return { result: 'taken' }
  }
  let text = continueLine(d.name, a.after)
  /** Where this continue leaves the pending block (`resume`). */
  let resume = ''
  // Another channel may have taken it meanwhile.
  if (pend !== undefined && (s.pending !== pend || taking())) pend = undefined
  if (pend !== undefined) {
    const b = pend.heldClaim === true ? undefined : await claimBy(d, sid, pend.nonce, 'prompt.submit')
    if (b?.result === 'failed') await helperMissing(d, sid, 'claim')
    resume = b?.result === 'TAKEN' ? 'delivered:' + (b.by ?? 'unknown') : 'delivered:prompt.submit'
    if (b?.result !== 'TAKEN') text += '\n\n' + block
    s.pending = undefined
  }
  s.contSubmitting = true
  const result = await submitAuto(d, a, text)
  s.contSubmitting = false
  if (result === 'later' || result === 'stop') {
    // The block goes to the next turn by prompt.context, or with this continue a minute later.
    if (pend !== undefined && s.pending === undefined && a.session === s.auto.session) {
      if (resume === 'delivered:prompt.submit') pend.heldClaim = true
      s.pending = pend
    } else if (pend !== undefined) await logOutcome(d, sid, pend.nonce, pend.outcome, 'dropped:session-end')
    return result === 'stop' ? stopped(d, a) : { result }
  }
  const stamps = [...(await contStamps(d, sid, now)), now]
  await d.storeSet(`cont:${sid}`, stamps)
  if (a.resume) await noteResume(d, sid, now)
  await log(d, sid, 'continue', {
    result: result === 'submitted' ? 'submitted' : 'skipped:submit-failed', continues_last_hour: stamps.length, ...(a.after !== undefined ? { after: a.after } : {}),
  })
  const sent = result === 'submitted'
  // Read by that row when it is written after this point.
  if (held) held.outcome.continued = sent
  if (pend !== undefined) {
    pend.outcome.continued = sent
    pend.outcome.halt = s.halt.active && !a.resume
    await logOutcome(d, sid, pend.nonce, pend.outcome, sent || resume !== 'delivered:prompt.submit' ? resume : 'undelivered')
  }
  return { result }
}

/** The continue is over: its conversation ended, or a person or a turn came first (that turn gets the block). */
async function stopped(d: Deps, a: Auto): Promise<Sent> {
  const s = d.state
  const pend = s.pending?.sid === a.sid ? s.pending : undefined
  if (await sameSession(d, a)) {
    await log(d, a.sid, 'continue', { result: 'skipped:user-first', continues_last_hour: null, ...(a.after !== undefined ? { after: a.after } : {}) })
    // prompt.context may have been read already (after the compaction, before that turn).
    if (pend) d.invalidateContext()
    return { result: 'stop' }
  }
  if (pend) s.pending = undefined
  await submitDropped(d, a.sid, 'continue')
  if (pend) {
    const where = pend.heldClaim === true ? 'undelivered' : await claimedElsewhere(d, pend)
    await logOutcome(d, a.sid, pend.nonce, pend.outcome, where === 'undelivered' ? 'dropped:session-end' : where)
  }
  return { result: 'stop' }
}

async function sameSession(d: Deps, a: Auto): Promise<boolean> {
  return a.session === d.state.auto.session && (await d.sessionId()) === a.sid
}

/**
 * The continue a restart carried, submitted in the new load (`after: restart`), with no block: that
 * arrives by `prompt.context` from the armed record. `nonce`: the restart's.
 */
export async function submitContinue(d: Deps, sid: string, nonce: string): Promise<void> {
  if (d.state.halt.active) return
  const a: Auto = { ...sinceNow(d.state), sid, key: 'r-' + nonce, after: 'restart', inline: true }
  if ((await sendContinue(d, a, false)).result === 'later') await holdContinue(d, a)
}

/**
 * After a planned compaction (a nudge drove it, or the turn-end target did), or a handoff turn that
 * no compaction follows: one continue (`LoadState.auto.next`), not in halt mode, not when nothing
 * is left to do (pause.ts `nothingLeft`), under the hourly cap. Behind an open dialog or text in
 * the prompt box it waits (`holdContinue`).
 */
export async function autoContinue(d: Deps, sid: string): Promise<void> {
  const s = d.state
  const next = s.auto.next
  s.auto.next = undefined
  if (!s.resumeAfter) return
  s.resumeAfter = false
  const a: Auto = next?.sid === sid ? next : { ...sinceNow(s), sid, key: 'c-' + randomHex(8), after: undefined, inline: true }
  // A `/clear` since the compaction: nothing of the old session reaches the new conversation, its
  // cap and its pause neither.
  if (!(await sameSession(d, a))) return void (await stopped(d, a))
  if (s.halt.active) return log(d, sid, 'continue', { result: `halt:${s.halt.reason ?? 'unknown'}`, continues_last_hour: null })
  const left = nothingLeft(s)
  if (left !== undefined) return log(d, sid, 'skip', { why: left, ...(a.after !== undefined ? { after: a.after } : {}) })
  if (d.cfg.max_auto_continues_per_hour === 0) return log(d, sid, 'continue', { result: 'skipped:disabled', continues_last_hour: null })
  const r = await sendContinue(d, a)
  if (r.result === 'later') await holdContinue(d, a)
  else if (r.result === 'cap') {
    // The nudge already called a capped cycle a last cycle (lastCycleOf); this is the backstop.
    await log(d, sid, 'continue_capped', { continues_last_hour: (await contStamps(d, sid, await d.now())).length })
    await enterHalt(d, sid, 'cap')
  }
}
