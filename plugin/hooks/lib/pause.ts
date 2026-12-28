// A pause of the plugin's own continues ends by itself: nobody has to write "continue".
// Halt mode (cont.ts) stops the continues, and after failed summaries or a loop the plugin's
// compactions too. While it is on, one resume is pending for the session:
// - `cap` (the hourly cap is used up): when the oldest continue leaves the hour;
// - `2-nonok` and `thrash` (runaway usage): after RETRY_WAITS_MS, longer each time, and at most as
//   many retries a day as that list is long; then once the oldest retry is a day old.
// The record is persisted (`cont_due:<sid>`) with the load that holds it, as the idle timer's is
// (idle.ts), so a plugin reload or a supervisor move keeps it, and the timer re-reads the wall
// clock once a minute, so a computer's sleep does not lose it. A turn's start stops the timer and
// its end arms it again for the same time; a person's prompt ends the pause and drops the record
// (cont.ts clearHalt), and so do their Esc and a session end other than `other`.
import type { Deps, LoadState } from './deps'
import { COMPACT_LINE_DELAY_MS } from './compact'
import { HOUR_MS, autoContinue, contStamps, enterHalt, liftHalt } from './cont'
import { IDLE_PRESENT_MS, isBusy, submitDropped } from './idle'
import type { LaneFacts } from './lane'
import { laneOf } from './lane'
import { log, stamp } from './log'

const MINUTE_MS = 60000
export const DAY_MS = 24 * 60 * MINUTE_MS
/**
 * The wait before each retry after failed summaries or a loop, by the retries of the last day.
 * 15 minutes outlasts a short API or model trouble; an hour and four hours are for trouble that
 * lasts. A retry that fails again costs one continue turn and one compaction before the next pause
 * (`liftHalt` keeps the evidence), so a session that stays broken costs three of each a day.
 */
export const RETRY_WAITS_MS: readonly number[] = [15 * MINUTE_MS, 60 * MINUTE_MS, 240 * MINUTE_MS]
/** The timer's longest wait, and its next look while something runs or a person is at the prompt. */
export const PAUSE_TICK_MS = MINUTE_MS
/** A new load drops a record this far past its time: a person has just opened an old session. */
export const PAUSE_LATE_MS = 60 * MINUTE_MS
/** A continue turn of at most this many tool calls did no work (resume-context.txt: ≤3 calls before real work). */
export const CONT_IDLE_CALLS = 3

/**
 * What a continue follows, for its text and its row: a planned compaction no nudge drove
 * (`planned`), a pause (`pause`), or a handoff turn with no compaction after it (`handoff`: its
 * compaction failed, or a pre-idle turn noted a background result).
 */
export type ContAfter = 'planned' | 'pause' | 'handoff'

/** What the continues and pauses keep in a load (`LoadState.auto`). */
export type AutoState = {
  /** The last main compaction's lane facts, until the next main turn starts. */
  lane: { facts: LaneFacts | undefined; nonok: boolean; driver: boolean } | undefined
  /** The last main turn that was not a handoff turn of the plugin's ended on a question to the user. */
  asks: boolean
  /** What the continue now due follows; undefined: a nudged turn's compaction. */
  after: ContAfter | undefined
  /** The pending submit is a continue (`submitPending`). */
  sent: boolean
  /** The running main turn is one a continue opened, with its tool calls so far. */
  turn: { calls: number } | undefined
  /** The pending resume's timer, and its generation (bumped by every cancel, as `idleGen`). */
  timer: { cancel: () => void } | undefined
  gen: number
}

export function newAuto(): AutoState {
  return { lane: undefined, asks: false, after: undefined, sent: false, turn: undefined, timer: undefined, gen: 0 }
}

type Left = 'finished' | 'asks-user'

/**
 * Why no continue is due after the last compaction: the lane is finished (its Status, re-checked
 * by lane.ts), or the work asks the user something and its summary names no step that can start
 * without the answer. Undefined: work may be left. Jobs still running change nothing here: their
 * results open turns of their own.
 */
export function nothingLeft(s: LoadState): Left | undefined {
  const l = s.auto.lane
  if (l !== undefined && laneOf(l.facts, { running: 0, midturn: false, nonok: l.nonok, driver: l.driver }).lane === 'finished') return 'finished'
  const f = l?.nonok === false ? l.facts : undefined
  const free = f !== undefined && (f.free > 0 || (f.step1 === 'set' && f.gate === 'none'))
  return s.auto.asks && !free ? 'asks-user' : undefined
}

type Reason = '2-nonok' | 'thrash' | 'cap'
/** The pending resume. `left`: why it would send nothing, as its load last read it (a new load has no lane facts). */
type Pause = { due: number; sid: string; load: string; reason: Reason; left: Left | null }

const dueKey = (sid: string): string => `cont_due:${sid}`
const retryKey = (sid: string): string => `cont_retry:${sid}`
const reasonOf = (r: string | null): Reason => (r === 'cap' || r === 'thrash' ? r : '2-nonok')

function readPause(v: unknown, sid: string): Pause | undefined {
  if (typeof v !== 'object' || v === null) return undefined
  const o = v as Record<string, unknown>
  if (typeof o.due !== 'number' || o.sid !== sid) return undefined
  return {
    due: o.due, sid, load: String(o.load ?? ''), reason: reasonOf(typeof o.reason === 'string' ? o.reason : null),
    left: o.left === 'finished' || o.left === 'asks-user' ? o.left : null,
  }
}

/** The retries of the last day, oldest first. */
async function retries(d: Deps, sid: string, now: number): Promise<number[]> {
  const raw = await d.storeGet(retryKey(sid))
  return (Array.isArray(raw) ? raw : []).filter((t): t is number => typeof t === 'number' && now - t < DAY_MS).sort((a, b) => a - b)
}

/** When the hourly cap has room again: now, or when enough of the oldest continues left the hour. */
async function capDue(d: Deps, sid: string, now: number): Promise<number> {
  const stamps = (await contStamps(d, sid, now)).sort((a, b) => a - b)
  const last = stamps[stamps.length - d.cfg.max_auto_continues_per_hour]
  return last === undefined ? now : last + HOUR_MS
}

async function dueOf(d: Deps, sid: string, reason: Reason, now: number): Promise<number> {
  if (reason === 'cap') return capDue(d, sid, now)
  const done = await retries(d, sid, now)
  const oldest = done[done.length - RETRY_WAITS_MS.length]
  return oldest !== undefined ? oldest + DAY_MS : now + (RETRY_WAITS_MS[done.length] ?? 0)
}

/** A pause ends by itself: not with continues off (the user's choice), nor in a headless load (no turn of the plugin's there). */
function resumes(d: Deps): boolean {
  return d.cfg.max_auto_continues_per_hour > 0 && !d.state.headless
}

/** Stops the timer (synchronous: safe before any await in a hook); the record stays. */
export function cancelPauseTimer(d: Deps): void {
  const a = d.state.auto
  a.timer?.cancel()
  a.timer = undefined
  a.gen++
}

/** The pause ended, or a person leads: no resume is pending. */
export async function dropPause(d: Deps, sid: string): Promise<void> {
  cancelPauseTimer(d)
  if ((await d.storeGet(dueKey(sid))) !== undefined) await d.storeDelete(dueKey(sid))
}

/**
 * The one pending resume of a paused session, written and scheduled: at a pause's start (`fresh`),
 * and again at every main turn end and compaction while it lasts, for the time it already has.
 * Gives its time, or undefined when this pause does not end by itself.
 */
export async function armPause(d: Deps, sid: string, fresh = false): Promise<number | undefined> {
  const s = d.state
  cancelPauseTimer(d)
  if (!s.halt.active || !resumes(d)) return undefined
  const gen = s.auto.gen
  const reason = reasonOf(s.halt.reason)
  const now = await d.now()
  const old = fresh ? undefined : readPause(await d.storeGet(dueKey(sid)), sid)
  const due = old !== undefined && old.reason === reason ? old.due : await dueOf(d, sid, reason, now)
  const rec: Pause = { due, sid, load: s.loadId, reason, left: nothingLeft(s) ?? null }
  if (s.auto.gen !== gen || !s.halt.active) return due
  await d.storeSet(dueKey(sid), rec)
  if (s.auto.gen === gen && s.halt.active) schedulePause(d, rec, now)
  return due
}

function schedulePause(d: Deps, rec: Pause, now: number, wait = 0): void {
  cancelPauseTimer(d)
  const a = d.state.auto
  const gen = a.gen
  a.timer = d.after(Math.max(wait, Math.min(rec.due - now, PAUSE_TICK_MS), 0), () => {
    a.timer = undefined
    d.state.inflight = (async () => {
      const t = await d.now()
      if (a.gen !== gen) return
      if (t < rec.due) schedulePause(d, rec, t)
      else await firePause(d, rec, t, gen)
    })().catch(() => undefined)
  })
}

/**
 * The resume is due. Nothing when the pause ended or another load took the record over; a minute
 * later while something runs or a person is at the prompt; at the cap's own time while the hour is
 * full. Else the pause ends, with one continue unless nothing is left to do (`nothingLeft`).
 */
async function firePause(d: Deps, rec: Pause, now: number, gen: number): Promise<void> {
  const s = d.state
  const { sid, reason } = rec
  const stored = readPause(await d.storeGet(dueKey(sid)), sid)
  if (stored?.load !== s.loadId) return
  if ((await d.sessionId()) !== sid) {
    await dropPause(d, sid)
    return submitDropped(d, sid, 'continue')
  }
  const room = await capDue(d, sid, now)
  if (s.auto.gen !== gen || !s.halt.active) return
  const present = s.lastInputAt !== undefined && now - s.lastInputAt < IDLE_PRESENT_MS
  if (isBusy(s) || s.timer !== undefined || s.nativeCompacting > 0 || s.ownCompact !== undefined || s.restart !== undefined || s.askOpen > 0 || present) {
    return schedulePause(d, rec, now, PAUSE_TICK_MS)
  }
  if (room > now) return schedulePause(d, { ...rec, due: room }, now)
  const left = s.auto.lane !== undefined ? nothingLeft(s) : rec.left ?? undefined
  if (left === undefined && reason !== 'cap') await d.storeSet(retryKey(sid), [...(await retries(d, sid, now)), now])
  await dropPause(d, sid)
  await liftHalt(d, sid)
  if (left !== undefined) {
    await log(d, sid, 'skip', { why: left })
    return
  }
  s.resumeAfter = true
  s.auto.after = 'pause'
  // A refused submit (another plugin's hook) starts the pause again; the cap and the day's retries count it.
  if ((await autoContinue(d, sid)) === 'failed') await enterHalt(d, sid, reason)
}

/** The plain words of the pause's one line. */
const PAUSE_TEXT: Record<Reason, string> = {
  cap: 'the hourly limit of automatic continues is reached',
  '2-nonok': 'two summaries in a row failed',
  thrash: 'compactions repeat without progress',
}

/**
 * A pause starts (cont.ts enterHalt): its resume is armed, and the user gets one line that says why
 * and when the work goes on. The line asks for nothing. It waits as the compaction line does: logged
 * inside a compaction's hook it would land among the rows that compaction hides.
 */
export async function startPause(d: Deps, sid: string, reason: Reason): Promise<number | undefined> {
  const due = await armPause(d, sid, true)
  if (!d.cfg.warn_ui || d.state.headless) return due
  const at = due === undefined ? undefined : await stamp(d, due, false)
  const today = (await stamp(d, await d.now(), false)).slice(0, 10)
  const when = at === undefined ? '' : `; it resumes by itself about ${at.startsWith(today) ? '' : at.slice(0, 10) + ' '}${at.slice(11, 16)}`
  d.after(COMPACT_LINE_DELAY_MS, () => d.uiLog(`${d.name}: automatic work is paused: ${PAUSE_TEXT[reason]}${when}.`))
  return due
}

/**
 * Once per load, after halt mode is read (alive.ts prepare): the pending resume another load left
 * is taken over, at its time or a minute from now, or dropped when the pause is over or its time is
 * more than PAUSE_LATE_MS ago.
 */
export async function loadPause(d: Deps, sid: string): Promise<void> {
  const rec = readPause(await d.storeGet(dueKey(sid)), sid)
  if (rec === undefined) return
  const now = await d.now()
  if (!d.state.halt.active || !resumes(d) || now - rec.due > PAUSE_LATE_MS) return dropPause(d, sid)
  const own: Pause = { ...rec, load: d.state.loadId }
  await d.storeSet(dueKey(sid), own)
  schedulePause(d, own, now, rec.due <= now ? PAUSE_TICK_MS : 0)
}
