// One kind of pause, and what the plugin's own continues keep. The hourly cap, two failed
// summaries in a row and a loop without progress all start the same pause (halt mode, cont.ts): no
// continue goes out while it lasts, and after failed summaries or a loop no plugin compaction runs.
// It ends by itself after RESUME_WAITS_MS, longer each time, never before the hour has room, and at
// most as many times in a rolling day as that list is long, whatever the reasons were. Then it
// lasts until the person's next message.
//
// What waits is one record in the store (`cont_due:<sid>`): a pause's resume, or a continue whose
// moment met an open dialog or text in the prompt box. The load that holds it looks once a minute
// (a computer's sleep stretches a longer timer), so a plugin reload or a supervisor move keeps it.
// Sending goes through the claim and the gate (gate.ts); a person's message or their Esc ends it
// for good.
import type { Deps, LoadState } from './deps'
import type { Auto, ContAfter, Since } from './gate'
import { ask, sends, sinceNow } from './gate'
import { COMPACT_LINE_DELAY_MS } from './compact'
import { clearHalt, contStamps, enterHalt, liftHalt, noResume, sendContinue } from './cont'
import { log, stamp } from './log'
import { randomHex } from './nonce'

const MINUTE_MS = 60000
const HOUR_MS = 60 * MINUTE_MS
export const DAY_MS = 24 * HOUR_MS
/**
 * The wait before each resume, by the resumes of the last day; the helper's claim holds the same
 * number (`continue-claim.pl` $RESUMES). 15 minutes outlasts a short API or model trouble, an hour
 * and four hours are for trouble that lasts.
 */
export const RESUME_WAITS_MS: readonly number[] = [15 * MINUTE_MS, HOUR_MS, 4 * HOUR_MS]
/** The timer's longest wait, and its next look while something holds the submit up. */
export const PAUSE_TICK_MS = MINUTE_MS
/** A new load drops a record this far past its time: a person has just opened an old session. */
export const PAUSE_LATE_MS = HOUR_MS
/** A continue's turn of at most this many tool calls did no work (resume-context.txt: ≤3 calls before real work). */
export const CONT_IDLE_CALLS = 3

export type AutoState = {
  /** The session id this state is about; undefined between a session's end and the next one's first event. */
  sid: string | undefined
  /** Its read from disk and the store (`loadAuto`), once per session id. */
  loading: Promise<void> | undefined
  /** Bumped synchronously at every session end, and at every message or Esc of the person's (`Since`). */
  session: number
  person: number
  /** The agents of the session with a permission or question dialog open (`main`: the session itself), and each one's tool calls under way. */
  dialogs: Set<string>
  calls: Map<string, number>
  /** What the last main compaction's summary leaves to do (lane.ts `laneLeft`), until the next main turn starts. */
  lane: { finished: boolean; free: boolean } | undefined
  /** The last main turn that was not a handoff turn of the plugin's ended on a question to the user. */
  asks: boolean
  /** A handoff turn only noted a background result, and no turn has acted on it since. */
  noted: boolean
  /** The continue now due, after the compaction or handoff turn that just ended. */
  next: Auto | undefined
  /** The automatic submit in flight (`submitAuto`): our prompt.submit hook refuses it once the gate would. */
  submitting: Auto | undefined
  /** The pending submit's turn is a continue's (`submitPending`). */
  sent: boolean
  /** The running main turn is one a continue opened, with its tool calls so far. */
  turn: { calls: number } | undefined
  /** What waits in the store, as this load holds it, its timer, and the timer's generation. */
  held: Held | undefined
  wait: { cancel: () => void } | undefined
  gen: number
}

export function newAuto(): AutoState {
  return {
    sid: undefined, loading: undefined, session: 0, person: 0, dialogs: new Set(), calls: new Map(), lane: undefined, asks: false, noted: false,
    next: undefined, submitting: undefined, sent: false, turn: undefined, held: undefined, wait: undefined, gen: 0,
  }
}

export type Left = 'finished' | 'asks-user'

/**
 * Why no continue is due: the lane is finished, or the work asks the user something and its summary
 * names no step that can start without the answer. Undefined: work may be left; a background result
 * that was only noted always is. In doubt one continue goes out: its text says to stop in one line,
 * to act on nothing that waits for approval and to repeat no question (cont.ts `continueLine`).
 */
export function nothingLeft(s: LoadState): Left | undefined {
  if (s.auto.noted) return undefined
  if (s.auto.lane?.finished === true) return 'finished'
  return s.auto.asks && s.auto.lane?.free !== true ? 'asks-user' : undefined
}

// ---- the person and the session (synchronous: called before any await in a hook)

/** A person wrote or pressed Esc: nothing that was due before goes out any more. */
export function personActs(s: LoadState): void {
  s.auto.person++
  s.auto.next = undefined
  stopWait(s)
}

/** The session ended (`/clear` too): nothing of it reaches the next conversation. */
export function sessionEnds(s: LoadState): void {
  s.auto.session++
  s.auto.sid = undefined
  s.auto.next = undefined
  stopWait(s)
}

/** Stops the timer; the record stays. */
export function stopWait(s: LoadState): void {
  s.auto.wait?.cancel()
  s.auto.wait = undefined
  s.auto.gen++
}

/**
 * A person's message that opens no turn of its own. One typed into a running turn ends a pause, as
 * any other message; one a hook refused leaves the pause on, and as with Esc nothing resumes over them.
 */
export async function personWrote(d: Deps, refused: boolean): Promise<void> {
  const sid = await d.sessionId()
  await (refused ? escPressed(d, sid) : clearHalt(d, sid))
}

/** An agent's question or permission dialog opened. */
export function dialogOpened(d: Deps, agent: string): void {
  d.state.auto.dialogs.add(agent)
  noteOpen(d)
}

export function agentCallStarts(s: LoadState, agent: string): void {
  s.auto.calls.set(agent, (s.auto.calls.get(agent) ?? 0) + 1)
}

/**
 * An agent's tool call ended, or its turn did (`all`). Which call a permission dialog belongs to is
 * not told, so its dialog counts as open until none of its calls is under way.
 */
export function agentCallEnds(d: Deps, agent: string, all = false): void {
  const { calls, dialogs } = d.state.auto
  const left = all ? 0 : (calls.get(agent) ?? 1) - 1
  if (left > 0) return void calls.set(agent, left)
  calls.delete(agent)
  if (dialogs.delete(agent)) noteOpen(d)
}

// ---- the record

/** `due` null: it does not end by itself (the day's resumes are used up, or the person pressed Esc). */
type Held = {
  id: string
  sid: string
  load: string
  due: number | null
  /** A pause's resume; else a continue that waits for the prompt box or a dialog. */
  pause: boolean
  after: ContAfter | undefined
  /** Why it would send nothing, as its load last read it (a new load has no summary). */
  left: Left | undefined
  /** What was open when it was written, and in which process: a reload in that process cannot see it. */
  open: { pid: string; turn: boolean; dialogs: string[] }
  since: Since
}

const heldKey = (sid: string): string => `cont_due:${sid}`
const resumesKey = (sid: string): string => `cont_retry:${sid}`
const evidenceKey = (sid: string): string => `cont_ev:${sid}`

function pidOf(s: LoadState): string {
  return s.ident?.pid == null ? '' : `${s.ident.pid} ${s.ident.pid_lstart ?? ''}`
}

function openNow(s: LoadState): Held['open'] {
  return { pid: pidOf(s), turn: s.mainTurnRunning, dialogs: [...s.auto.dialogs, ...(s.askOpen > 0 ? ['main'] : [])] }
}

async function readHeld(d: Deps, sid: string): Promise<Held | undefined> {
  const o = (await d.storeGet(heldKey(sid))) as Partial<Record<keyof Held, unknown>> | null | undefined
  if (typeof o !== 'object' || o === null || o.sid !== sid || typeof o.id !== 'string') return undefined
  const open = (o.open ?? {}) as Partial<Held['open']>
  return {
    id: o.id, sid, load: String(o.load ?? ''), due: typeof o.due === 'number' ? o.due : null, pause: o.pause === true,
    after: o.after === 'planned' || o.after === 'pause' || o.after === 'handoff' || o.after === 'restart' ? o.after : undefined,
    left: o.left === 'finished' || o.left === 'asks-user' ? o.left : undefined,
    open: { pid: String(open.pid ?? ''), turn: open.turn === true, dialogs: Array.isArray(open.dialogs) ? open.dialogs.map(String) : [] },
    since: sinceNow(d.state),
  }
}

/** Writes the record as this load's and starts its timer, `wait` from now at the earliest. */
async function hold(d: Deps, rec: Held, now: number, wait = 0): Promise<void> {
  const s = d.state
  stopWait(s)
  const gen = s.auto.gen
  s.auto.held = rec
  const { since: _since, ...plain } = { ...rec, load: s.loadId, open: openNow(s) }
  await d.storeSet(heldKey(rec.sid), plain)
  if (s.auto.gen === gen) tick(d, rec, now, wait)
}

/** Nothing waits any more. */
export async function dropHeld(d: Deps, sid: string): Promise<void> {
  stopWait(d.state)
  d.state.auto.held = undefined
  if ((await d.storeGet(heldKey(sid))) !== undefined) await d.storeDelete(heldKey(sid))
}

/** A turn or a dialog opened or closed while something waits: the record says so, for a reload. */
export function noteOpen(d: Deps): void {
  const rec = d.state.auto.held
  if (rec === undefined) return
  const { since: _since, ...plain } = { ...rec, load: d.state.loadId, open: openNow(d.state) }
  void d.storeSet(heldKey(rec.sid), plain).catch(() => undefined)
}

function tick(d: Deps, rec: Held, now: number, wait = 0): void {
  if (rec.due === null) return
  const due = rec.due
  const a = d.state.auto
  stopWait(d.state)
  const gen = a.gen
  a.wait = d.after(Math.max(wait, Math.min(due - now, PAUSE_TICK_MS), 0), () => {
    a.wait = undefined
    d.state.inflight = (async () => {
      const t = await d.now()
      if (a.gen !== gen) return
      if (t < due) tick(d, rec, t)
      else await fire(d, rec, t, gen)
    })().catch(() => {
      // The clock or the store could not be read: the next minute looks again.
      if (a.gen === gen && a.held === rec) tick(d, rec, due, PAUSE_TICK_MS)
    })
  })
}

/** What waits is due: it goes out, waits another minute, or is over. */
async function fire(d: Deps, rec: Held, now: number, gen: number): Promise<void> {
  const s = d.state
  const { sid } = rec
  const stored = await readHeld(d, sid)
  if (s.auto.gen !== gen) return
  // Another load holds it now, or it ended there.
  if (stored?.load !== s.loadId || stored.id !== rec.id || stored.due === null || (rec.pause && !s.halt.active)) {
    s.auto.held = undefined
    return
  }
  const a: Auto = { ...rec.since, sid, key: rec.id, after: rec.after, ...(rec.pause ? { resume: true as const } : {}) }
  const left = s.auto.lane !== undefined || s.auto.noted ? nothingLeft(s) : rec.left
  if (left !== undefined) {
    if ((await ask(d, a)) === 'later') return s.auto.gen === gen ? tick(d, rec, now, PAUSE_TICK_MS) : undefined
    if (s.auto.gen !== gen) return
    await dropHeld(d, sid)
    if (rec.pause) await liftHalt(d, sid)
    return log(d, sid, 'skip', { why: left, ...(rec.after !== undefined ? { after: rec.after } : {}) })
  }
  const reason = reasonOf(s.halt.reason)
  const r = await sendContinue(d, a)
  if (r.result === 'later') {
    if (s.auto.gen === gen) tick(d, rec, now, PAUSE_TICK_MS)
  } else if (r.result === 'cap' && s.auto.held === rec) await hold(d, { ...rec, due: r.due }, now)
  else if (r.result === 'spent' && s.auto.held === rec) await hold(d, { ...rec, due: null }, now)
  else if (r.result === 'submitted' || r.result === 'failed') {
    await dropHeld(d, sid)
    if (!rec.pause) return
    await liftHalt(d, sid)
    // Claude Code or another plugin's hook refused it: the next pause, with the next wait.
    if (r.result === 'failed') await enterHalt(d, sid, reason)
  } else if (r.result === 'taken' || (r.result === 'stop' && !rec.pause)) await dropHeld(d, sid)
  // A pause's resume that the person's message stopped: that message's turn ends the pause (clearHalt).
}

/** A continue that met a dialog or text in the prompt box: it goes out once both are gone. */
export async function holdContinue(d: Deps, a: Auto): Promise<void> {
  const now = await d.now()
  const { session, person } = a
  if (session !== d.state.auto.session || person !== d.state.auto.person) return
  await hold(d, {
    id: a.key, sid: a.sid, load: d.state.loadId, due: now, pause: false, after: a.after, left: undefined, open: openNow(d.state), since: { session, person },
  }, now, PAUSE_TICK_MS)
}

// ---- the pause

export type Reason = '2-nonok' | 'thrash' | 'cap'
const reasonOf = (r: string | null): Reason => (r === 'cap' || r === 'thrash' ? r : '2-nonok')

/** The resumes of the last day, oldest first (the store's view; the claims decide). */
async function resumes(d: Deps, sid: string, now: number): Promise<number[]> {
  const raw = await d.storeGet(resumesKey(sid))
  return (Array.isArray(raw) ? raw : []).filter((t): t is number => typeof t === 'number' && now - t < DAY_MS).sort((x, y) => x - y)
}

export async function noteResume(d: Deps, sid: string, at: number): Promise<void> {
  await d.storeSet(resumesKey(sid), [...(await resumes(d, sid, at)), at])
}

/** When the hourly cap has room again: now, or when enough of the oldest continues left the hour. */
export async function capDue(d: Deps, sid: string, now: number): Promise<number> {
  const stamps = (await contStamps(d, sid, now)).sort((x, y) => x - y)
  const last = stamps[stamps.length - d.cfg.max_auto_continues_per_hour]
  return last === undefined ? now : last + HOUR_MS
}

/**
 * The paused session's record: made at the pause's start (`fresh`), and written again, with the
 * time it has, at every main turn end and compaction while it lasts. Gives that time, or undefined
 * when the pause does not end by itself: automatic submits are off, the plugin's triggers are off
 * for this window, the day's resumes are used up, or the person pressed Esc.
 */
export async function armPause(d: Deps, sid: string, fresh = false): Promise<number | undefined> {
  const s = d.state
  stopWait(s)
  if (!s.halt.active || s.auto.sid !== sid || !sends(d) || (s.eff?.disabled ?? null) !== null) return undefined
  const since = sinceNow(s)
  const gen = s.auto.gen
  const now = await d.now()
  const old = fresh ? undefined : await readHeld(d, sid)
  let due: number | null
  if (old?.pause === true) due = old.due
  else {
    const wait = RESUME_WAITS_MS[(await resumes(d, sid, now)).length]
    due = wait === undefined ? null : Math.max(now + wait, await capDue(d, sid, now))
  }
  if (s.auto.gen !== gen || !s.halt.active) return undefined
  await hold(d, {
    id: old?.pause === true ? old.id : 'p-' + randomHex(8), sid, load: s.loadId, due, pause: true, after: 'pause',
    left: nothingLeft(s), open: openNow(s), since,
  }, now)
  return due ?? undefined
}

/** The person pressed Esc: a pause lasts until they write; a continue that waited is over. */
export async function escPressed(d: Deps, sid: string): Promise<void> {
  const rec = d.state.auto.held
  if (rec === undefined) return
  if (!rec.pause || !d.state.halt.active) return dropHeld(d, sid)
  await hold(d, { ...rec, due: null }, 0)
  await noResume(d, sid)
}

/** The plain words of the pause's one line. */
const PAUSE_TEXT: Record<Reason, string> = {
  cap: 'the hourly limit of automatic continues is reached',
  '2-nonok': 'two summaries in a row failed',
  thrash: 'compactions repeat without progress',
}

/**
 * A pause starts (cont.ts enterHalt): its resume is armed, and the user gets one line that says why
 * and when the work goes on, or that it resumed as often as it may in a day. The line asks for
 * nothing. It waits as the compaction line does: logged inside a compaction's hook it would land
 * among the rows that compaction hides.
 */
export async function startPause(d: Deps, sid: string, reason: Reason): Promise<number | undefined> {
  const due = await armPause(d, sid, true)
  if (!d.cfg.warn_ui || d.state.headless) return due
  const now = await d.now()
  let when = ''
  if (due !== undefined) {
    const at = await stamp(d, due, false)
    const today = (await stamp(d, now, false)).slice(0, 10)
    when = `; it resumes by itself about ${at.startsWith(today) ? '' : at.slice(0, 10) + ' '}${at.slice(11, 16)}`
  } else if (d.state.auto.held?.due === null) when = `; it already resumed by itself ${RESUME_WAITS_MS.length} times in the last 24 hours`
  d.after(COMPACT_LINE_DELAY_MS, () => d.uiLog(`${d.name}: automatic work is paused: ${PAUSE_TEXT[reason]}${when}.`))
  return due
}

// ---- what a reload or the next process reads back

/** The failures and refills counted so far, and a noted result: kept for a reload at every change. */
export async function saveEvidence(d: Deps, sid: string): Promise<void> {
  const s = d.state
  if (s.auto.sid !== sid) return
  s.pluginCompactions = s.pluginCompactions.slice(-2)
  const refills = s.pluginCompactions.map(c => ({ turns: s.turnSeq - c.turnSeq, refilled: c.refilled }))
  if (s.consecutiveNonOk === 0 && refills.length === 0 && !s.auto.noted) {
    if ((await d.storeGet(evidenceKey(sid))) !== undefined) await d.storeDelete(evidenceKey(sid))
  } else await d.storeSet(evidenceKey(sid), { nonok: s.consecutiveNonOk, refills, noted: s.auto.noted })
}

export async function loadEvidence(d: Deps, sid: string): Promise<void> {
  const s = d.state
  const o = (await d.storeGet(evidenceKey(sid))) as { nonok?: unknown; refills?: unknown; noted?: unknown } | null | undefined
  if (typeof o !== 'object' || o === null) return
  if (typeof o.nonok === 'number') s.consecutiveNonOk = o.nonok
  if (Array.isArray(o.refills)) {
    s.pluginCompactions = (o.refills as { turns?: unknown; refilled?: unknown }[]).map(c => ({
      turnSeq: s.turnSeq - (typeof c.turns === 'number' ? c.turns : 0), refilled: typeof c.refilled === 'boolean' ? c.refilled : null,
    }))
  }
  s.auto.noted = o.noted === true
}

export async function dropEvidence(d: Deps, sid: string): Promise<void> {
  if ((await d.storeGet(evidenceKey(sid))) !== undefined) await d.storeDelete(evidenceKey(sid))
}

/**
 * Once per session id in this load, after halt mode is read (alive.ts prepare): what another load
 * left waiting is taken over, at its time or a minute from now, or dropped when its pause is over
 * or it is more than PAUSE_LATE_MS late. A load that sends nothing by itself (headless, triggers
 * off) leaves it alone.
 */
export async function loadHeld(d: Deps, sid: string): Promise<void> {
  const s = d.state
  const rec = await readHeld(d, sid)
  if (rec === undefined || !sends(d)) return
  const now = await d.now()
  if ((rec.pause && !s.halt.active) || (rec.due !== null && now - rec.due > PAUSE_LATE_MS)) return dropHeld(d, sid)
  // A reload in the same process: the turn and the dialogs open then are still open.
  if (rec.open.pid !== '' && rec.open.pid === pidOf(s)) {
    if (rec.open.turn) s.mainTurnRunning = true
    for (const x of rec.open.dialogs) s.auto.dialogs.add(x)
  }
  await hold(d, rec, now, rec.due !== null && rec.due <= now ? PAUSE_TICK_MS : 0)
}
