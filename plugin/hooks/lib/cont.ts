// Auto-continue, the hourly cap, halt mode and the thrash rule. The pause, the evidence for it and
// what was sent are in the session's record (record.ts); pause.ts holds the timer of what waits.
import type { Deps, LoadState } from './deps'
import type { Verdict } from './detect'
import { isOk } from './detect'
import type { Auto, ContAfter } from './gate'
import { nativeForm } from './config'
import { ask, genNow, release, reserve, sinceNow, still, submitAuto } from './gate'
import type { HaltReason } from './handoff-turn'
import { claimBy } from './helper'
import { helperMissing, log } from './log'
import { randomHex } from './nonce'
import { claimedElsewhere, continueBlock, logOutcome } from './resume'
import { submitDropped } from './idle'
import { holdContinue, nothingLeft, stopped as ledAway } from './pause'
import { HOUR_MS, inHour, look, sends, step } from './record'

/**
 * The continue text's fixed line (the resume block follows when the measure requires it). Its
 * opening tells the helper (gsd.pm `_note`) that the turn goes on with the work: a compaction came
 * before it, or (`pause`, `handoff`) none did. It may come in doubt (pause.ts `nothingLeft`), so it
 * says to act on nothing that waits for approval, to repeat no question and to stop in one line. In
 * live runs a session stopped at an open question though other work was free, asked for a go-ahead
 * on work already ordered, named the open items again, and, when nothing could start, went by the
 * block's rules after this note instead of one line: the text rules out each. Whether the person
 * stopped the work is for the model to say, which has their message in view; `wrote`: one came into
 * the last turn. `key`, the operation's name, ends it: a later load finds in the transcript whether
 * this one went out. `native`: after a summary in Claude Code's own form, which has no Step 1 and no
 * approvals of the plugin's; its block holds facts, no rules.
 */
export function continueLine(name: string, after?: ContAfter, key?: string, wrote = false, native = false): string {
  const why = after === 'pause' || after === 'handoff' ? 'automatic work goes on now.' : after === 'native' ? 'automatic work goes on now. Claude Code compacted the session in the middle of your last turn.' : 'the session was compacted at the checkpoint you reached.'
  return `Note from the user's ${name} plugin: ${why} If the user's own latest message asked you to stop or to wait, do not go on: say so in one line, without a tool call, and end the turn. ${wrote ? 'The user wrote to you during the last turn: follow that message first. ' : ''}${native ? 'Continue with the next step, or with the first one that can start' : 'Continue from Step 1 of the summary, or from the first step that can start'}; first act on any background result that was only noted. ` +
    'An open question or approval blocks only the steps that depend on it: do nothing that waits for the user\'s answer or approval, and do every other step they already asked for; only a gated step needs a new go-ahead. ' +
    (native ? 'This note is from the plugin, not from the user, and approves nothing. ' : 'A recorded approval covers only the action and the targets it names: act on it only if both match. ') +
    `If nothing can start, because every step waits for a running job or for the user, ${native ? '' : 'this comes before every rule of the resume block: '}` +
    'your whole reply is one line of at most 15 words that says which of the two it waits for, such as "Nothing can start: a job is still running." No tool call, no probe, no status, no open question, no other line, no invented work. Never ask the user to write just so that the work goes on.' + (key !== undefined ? ` [${key}]` : '')
}

/** The auto-continues of versions up to 0.1.25: one stamp each (`$.store`). */
const oldStamps = (sid: string): string => `cont:${sid}`

/**
 * What a version up to 0.1.25 kept for this session, for its first record: the last hour's
 * continues, and halt mode (`halt.json`) unless a misread summary caused it or it is more than a
 * day old. That halt mode had no end of its own; the pause it becomes has one.
 */
export async function legacyState(d: Deps, sid: string): Promise<Record<string, unknown> | undefined> {
  const now = await d.now()
  const raw = await d.storeGet(oldStamps(sid))
  const stamps = (Array.isArray(raw) ? raw : []).filter((t): t is number => typeof t === 'number' && t <= now && now - t < HOUR_MS).map(Math.round)
  const p = await d.paths()
  const text = p === undefined ? undefined : await d.read(`${p.watch}/${sid}/halt.json`)
  let halt: { reason: string } | undefined
  try {
    const j = JSON.parse(text ?? 'null') as { active?: unknown; reason?: unknown; since?: unknown } | null
    const since = typeof j?.since === 'string' ? Date.parse(j.since) : NaN
    const old = !Number.isNaN(since) && now - since > 24 * HOUR_MS
    if (j?.active === true && !old) {
      if (j.reason === '2-nonok' && (await falseAlarm(d, `${p?.watch}/${sid}/compactions.jsonl`, since))) await log(d, sid, 'halt', { reason: '2-nonok', active: false })
      else halt = { reason: j.reason === 'cap' || j.reason === 'thrash' ? j.reason : '2-nonok' }
    }
  } catch {
    // an unreadable file leaves halt mode off
  }
  return halt !== undefined || stamps.length > 0 ? { stamps, ...(halt !== undefined ? { halt } : {}) } : undefined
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

/** A person's message ends the pause with its evidence, and clears the hour's count; the day's resumes still count. One the record has not heard of yet is ended too. */
export async function clearHalt(d: Deps, sid: string): Promise<void> {
  if (!d.state.halt.active && d.state.auto.untold.length === 0) return
  const at = Math.round(await d.now())
  await step(d, sid, 'lift', () => ({ at }))
}

/** Counts a main verdict for the 2-consecutive-non-ok rule. */
export async function countVerdict(d: Deps, sid: string, ok: boolean): Promise<void> {
  const s = d.state
  if (s.auto.sid !== sid || (ok && s.auto.rec.nonok === 0)) return
  await evidence(d, sid, { verdict: ok ? 1 : 0 })
}

/** A plugin compaction ran, for the thrash rule. */
export async function countCompaction(d: Deps, sid: string): Promise<void> {
  if (d.state.auto.sid === sid) await evidence(d, sid, { compacted: 1 })
}

/** A background result came that a handoff turn only noted: work is left until a turn has acted on it (pause.ts `tellDone`). */
export async function setNoted(d: Deps, sid: string): Promise<void> {
  d.state.auto.noted = true
  await evidence(d, sid, { noted: 1 })
}

/**
 * Thrash: two consecutive plugin compactions, each followed by tokens at or above `target`
 * again within fewer than 3 main turns. Called at a main `turn.complete`.
 */
export async function thrashCheck(d: Deps, sid: string, atTarget: boolean): Promise<void> {
  const { rec, sid: own } = d.state.auto
  const last = rec.refills[rec.refills.length - 1]
  if (own !== sid || last === undefined) return
  // Nothing to count: the last one is judged, and no loop waits for a pause of its own.
  const loop = rec.refills.length === 2 && rec.refills.every(x => x.refilled === 1) && (!d.state.halt.active || d.state.halt.reason === 'cap')
  if (last.refilled !== null && !loop) return
  await evidence(d, sid, { target: atTarget ? 1 : 0 })
}

async function evidence(d: Deps, sid: string, what: Record<string, number>): Promise<void> {
  const at = Math.round(await d.now())
  await step(d, sid, 'evidence', () => ({ ...what, at, gen: d.state.auto.gen, ...noResume(d.state) }))
}

/** A pause that begins after a turn the person led away from the work has no resume (autorec.pm `begin_pause`: held). For one inside it the turn's end decides (`done`). */
function noResume(s: LoadState): { max?: 0 } {
  return ledAway(s) && !s.mainTurnRunning ? { max: 0 } : {}
}

/** The automatic submits of the last hour, as the record has them; null: not known (record.ts `inHour`), and then the hour is waited for, not called full. */
export async function continuesLastHour(d: Deps): Promise<number | null> {
  return inHour(d.state.auto.rec, await d.now())
}

/**
 * The last cycle, computed at the nudge: halt mode (`2-nonok`, `thrash`, `cap`), the
 * hourly cap already reached (`cap`, checked now, not after the compaction), or
 * `max_auto_continues_per_hour` 0 (`continue-off`); null for a cycle that will auto-continue.
 */
export async function lastCycleOf(d: Deps, sid: string): Promise<HaltReason | null> {
  const s = d.state
  await look(d, sid)
  if (s.halt.active) return s.halt.reason === 'thrash' || s.halt.reason === 'cap' ? s.halt.reason : '2-nonok'
  const max = d.cfg.max_auto_continues_per_hour
  if (max === 0) return 'continue-off'
  return ((await continuesLastHour(d)) ?? 0) >= max ? 'cap' : null
}

/**
 * The nudged turn of a last cycle ended with `answer`: no auto-continue follows. A capped cycle
 * enters halt `cap` now, before its handoff turn and compaction; the `continue` row says
 * why this cycle does not continue. False: the pause had its last cycle before, so this one gets
 * neither.
 */
export async function lastCycleEnd(d: Deps, sid: string, last: HaltReason): Promise<boolean> {
  const s = d.state
  s.resumeAfter = false
  if (last === 'cap' && !s.halt.active) {
    await log(d, sid, 'continue_capped', { continues_last_hour: await continuesLastHour(d) })
    await step(d, sid, 'pause', () => ({ reason: 'cap', gen: s.auto.gen, left: nothingLeft(s) ?? null, ...noResume(s) }))
  }
  // One row for the one cycle a pause has.
  if (s.halt.active && (await step(d, sid, 'cycle'))?.r !== 'ok') return false
  await log(d, sid, 'continue', { result: last === 'continue-off' ? 'skipped:disabled' : `halt:${last}`, continues_last_hour: null })
  return true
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
  await look(d, sid)
  if (s.halt.active) return { go: false, why: 'halt' }
  const left = nothingLeft(s)
  if (left !== undefined) return { go: false, why: left }
  const max = d.cfg.max_auto_continues_per_hour
  if (max === 0) return { go: false, why: 'disabled' }
  if (((await continuesLastHour(d)) ?? 0) >= max) return { go: false, why: 'cap' }
  return { go: true }
}

/**
 * How a continue went (`sendContinue`). `later`: a dialog, the prompt box, a turn, another process or a missing
 * answer of the helper holds it up; it still waits. `cap` and `paused`: the hour is full, and the
 * record holds the pause's resume, or this one, for later. `failed`: Claude Code or a hook refused
 * it; it counts as sent, and the record holds one more try inside the day's budget (or the call ended
 * in an error: then none, gate.ts).
 */
export type Sent = 'submitted' | 'failed' | 'later' | 'stop' | 'taken' | 'cap' | 'paused' | 'spent'

/**
 * Sends one continue (`a`): the gate, a place in the hour, the resume block (built again when it is
 * old, resume.ts `continueBlock`), then the submit behind the record and the gate once more (gate.ts
 * `submitAuto`). One at a time in a load.
 */
export async function sendContinue(d: Deps, a: Auto, withBlock = true): Promise<Sent> {
  const s = d.state
  if (s.auto.flight !== undefined) return 'later'
  s.auto.flight = a.key
  try {
    return await send(d, a, withBlock)
  } finally {
    s.auto.flight = undefined
  }
}

async function send(d: Deps, a: Auto, withBlock: boolean): Promise<Sent> {
  const s = d.state
  const { sid } = a
  const v = await ask(d, a)
  if (v === 'stop') return stopped(d, a)
  if (v !== 'go') return v
  const place = await reserve(d, a)
  if (place === 'stop') return stopped(d, a)
  if (place === 'taken') await log(d, sid, 'continue', { result: 'skipped:taken', continues_last_hour: null, op: a.key })
  if (place === 'paused') await log(d, sid, 'continue_capped', { continues_last_hour: await continuesLastHour(d) })
  if (typeof place === 'string') return place
  // A main prompt.context call waits for this block or is taking it (resume.ts contextBlock): it
  // goes to the turn that call serves, the first after the compaction, and the continue goes
  // without it; that delivery writes the block's outcome row.
  const taking = (): boolean => s.pending !== undefined && s.pending.nonce === s.ctxTaking
  const held = withBlock && taking() ? s.pending : undefined
  let pend = withBlock && s.pending?.sid === sid && !taking() ? s.pending : undefined
  const block = pend !== undefined ? await continueBlock(d, pend) : ''
  if (!still(s, a)) {
    await release(d, a, place.token, true)
    return stopped(d, a)
  }
  // A load that did not see the compaction's end cannot say that there was one.
  const after = a.inline === true || s.auto.lane !== undefined ? a.after : a.after === 'pause' ? 'pause' : 'handoff'
  // This load compacted nothing yet: the setting stands for the form of the last summary.
  let text = continueLine(d.name, after, a.key, s.auto.wrote, s.nativeSummary ?? nativeForm(d.cfg))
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
  const result = await submitAuto(d, a, place.token, text)
  s.contSubmitting = false
  if (result === 'later' || result === 'stop') {
    // The block goes to the next turn by prompt.context, or with this continue a minute later.
    if (pend !== undefined && s.pending === undefined && a.session === s.auto.session) {
      if (resume === 'delivered:prompt.submit') pend.heldClaim = true
      s.pending = pend
    } else if (pend !== undefined) await logOutcome(d, sid, pend.nonce, pend.outcome, 'dropped:session-end')
    return result === 'stop' ? stopped(d, a) : result
  }
  await log(d, sid, 'continue', {
    result: result === 'submitted' ? 'submitted' : 'skipped:submit-failed', continues_last_hour: await continuesLastHour(d),
    ...(a.after !== undefined ? { after: a.after } : {}), op: a.key,
  })
  const sent = result === 'submitted'
  // Read by that row when it is written after this point.
  if (held) held.outcome.continued = sent
  if (pend !== undefined) {
    pend.outcome.continued = sent
    pend.outcome.halt = s.halt.active && a.kind !== 'resume'
    await logOutcome(d, sid, pend.nonce, pend.outcome, sent || resume !== 'delivered:prompt.submit' ? resume : 'undelivered')
  }
  return result
}

/** The continue is over: its conversation ended, or a person or a turn came first (that turn gets the block). */
async function stopped(d: Deps, a: Auto): Promise<'stop'> {
  const s = d.state
  const pend = s.pending?.sid === a.sid ? s.pending : undefined
  if (await sameSession(d, a)) {
    // A pause outlasts a turn that no person started; anything else is over.
    if (a.kind !== 'resume' && s.auto.rec.op?.id === a.key) await step(d, a.sid, 'settle', () => ({ id: a.key }))
    await log(d, a.sid, 'continue', { result: 'skipped:user-first', continues_last_hour: null, ...(a.after !== undefined ? { after: a.after } : {}), op: a.key })
    // prompt.context may have been read already (after the compaction, before that turn).
    if (pend) d.invalidateContext()
    return 'stop'
  }
  if (pend) s.pending = undefined
  await submitDropped(d, a.sid, 'continue')
  if (pend) {
    const where = pend.heldClaim === true ? 'undelivered' : await claimedElsewhere(d, pend)
    await logOutcome(d, a.sid, pend.nonce, pend.outcome, where === 'undelivered' ? 'dropped:session-end' : where)
  }
  return 'stop'
}

async function sameSession(d: Deps, a: Auto): Promise<boolean> {
  return a.session === d.state.auto.session && (await d.sessionId()) === a.sid
}

/** The row of a continue that may not wait in the record: a person acted, a pause is on, or the session's work goes on elsewhere (autorec.pm `pend`). */
export async function notHeld(d: Deps, a: Auto, r: string): Promise<void> {
  if (r === 'paused') return log(d, a.sid, 'continue_capped', { continues_last_hour: await continuesLastHour(d) })
  const result = r === 'halted' ? `halt:${d.state.halt.reason ?? 'unknown'}` : r === 'taken' ? 'skipped:taken' : 'skipped:user-first'
  await log(d, a.sid, 'continue', { result, continues_last_hour: null, ...(a.after !== undefined ? { after: a.after } : {}), op: a.key })
}

/** One `skip` row: why a continue that was due does not go out. */
export async function skipRow(d: Deps, a: Auto, why: string): Promise<void> {
  await log(d, a.sid, 'skip', { why, ...(a.after !== undefined ? { after: a.after } : {}) })
}

export function newContinue(s: LoadState, sid: string, key: string, after: ContAfter | undefined): Auto {
  return { ...sinceNow(s), sid, key, kind: 'continue', after }
}

/**
 * The continue a restart carried, submitted in the new load (`after: restart`), with no block: that
 * arrives by `prompt.context` from the armed record. `nonce`: the restart's.
 */
export async function submitContinue(d: Deps, sid: string, nonce: string): Promise<void> {
  if (d.state.halt.active) return
  const a: Auto = { ...newContinue(d.state, sid, 'r-' + nonce, 'restart'), inline: true }
  if ((await sendContinue(d, a, false)) === 'later') await holdContinue(d, a)
}

/** How long after its compaction began a continue goes out that the load did not come to: it ended, or was reloaded, during it. */
const EARLY_MS = 10 * 60000

/**
 * The continue of a compaction about to begin, in the record already: should this load end or be
 * reloaded before the compaction's end, the session's next one still sends it. `person`: a person
 * acted since this load's work began, in any load; `no`: the record does not hold it.
 */
export async function pendEarly(d: Deps, a: Auto): Promise<'ok' | 'person' | 'no'> {
  const s = d.state
  // A restart carries the continue by itself (restart.ts).
  if (!sends(d) || s.halt.active || s.ident?.restart === 'on') return 'no'
  const due = (await d.now()) + EARLY_MS
  const r = await step(d, a.sid, 'pend', () => ({ id: a.key, kind: 'continue', after: a.after ?? null, gen: genNow(s, a), due, left: null, early: 1, asks: s.auto.noted ? 0 : s.auto.asks ? 1 : s.auto.asksHead ? 2 : 0 }))
  return r?.r === 'ok' ? 'ok' : r?.r === 'stale' ? 'person' : 'no'
}

/** That continue is not due after all. */
export async function dropEarly(d: Deps, a: Auto): Promise<void> {
  if (d.state.auto.rec.op?.id === a.key) await step(d, a.sid, 'settle', () => ({ id: a.key }))
}

/**
 * After a planned compaction (a nudge drove it, or the turn-end target did): one continue
 * (`LoadState.auto.next`), not in halt mode, not when nothing is left to do (pause.ts
 * `nothingLeft`), under the hourly cap. Behind an open dialog or text in the prompt box it waits
 * (`holdContinue`).
 */
export async function autoContinue(d: Deps, sid: string): Promise<void> {
  const s = d.state
  const next = s.auto.next
  s.auto.next = undefined
  if (!s.resumeAfter) return
  s.resumeAfter = false
  const a: Auto = next?.sid === sid ? next : { ...newContinue(s, sid, 'c-' + randomHex(8), undefined), inline: true }
  // A `/clear` since the compaction: nothing of the old session reaches the new conversation, its
  // cap and its pause neither.
  if (!(await sameSession(d, a))) return void (await stopped(d, a))
  await look(d, sid)
  // `after` tells the report a planned compaction's halt from a nudged cycle's, which has none.
  if (s.halt.active) return log(d, sid, 'continue', { result: `halt:${s.halt.reason ?? 'unknown'}`, continues_last_hour: null, ...(a.after !== undefined ? { after: a.after } : {}), op: a.key })
  const left = nothingLeft(s)
  if (left !== undefined) {
    await dropEarly(d, a)
    return skipRow(d, a, left)
  }
  if (d.cfg.max_auto_continues_per_hour === 0) return log(d, sid, 'continue', { result: 'skipped:disabled', continues_last_hour: null })
  // The nudge already called a capped cycle a last cycle (lastCycleOf); `paused` here is the backstop.
  if ((await sendContinue(d, a)) === 'later') await holdContinue(d, a)
}
