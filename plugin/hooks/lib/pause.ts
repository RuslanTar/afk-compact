// What waits: a pause that ends by itself, and a continue whose moment met an open dialog, text in
// the prompt box or a helper that did not answer. The hourly cap, two failed summaries in a row and
// a loop without progress all start the same pause (halt mode, cont.ts): no continue goes out while
// it lasts. It ends by itself 15 minutes, an hour and four hours later, never before the hour has
// room, and three times in a rolling day at most, whatever the reasons were. Then it lasts until the
// person's next message.
//
// The pause and what waits are in the session's record (record.ts), so a plugin reload, a new
// process and a second one on the session all go by the same. One load holds the record's work; its
// timer looks at it once a minute (a computer's sleep stretches a longer one), and so does any other
// load's, which takes the work over once the holder's process is gone. A person's message, Esc or
// `/clear` in any load ends what waits.
import type { Deps, LoadState } from './deps'
import type { Auto, ContAfter, Sending } from './gate'
import { ask, settleSent, sinceNow, still } from './gate'
import { notHeld, sendContinue, skipRow } from './cont'
import type { Op, Open, Rec } from './record'
import { ensureIdent } from './log'
import { emptyRec, known, look, sends, step, whoAmI } from './record'

const MINUTE_MS = 60000
/** The timer's longest wait, and its next look while something holds the submit up. */
export const PAUSE_TICK_MS = MINUTE_MS
/** A load that does not hold the session's work asks for it once the work is this late (its holder may be gone). */
const LATE_MS = 2 * MINUTE_MS
/** How often what waits past its time is noted as still looked at: a new process keeps it (autorec.pm `adopt`). */
const SEEN_MS = 10 * MINUTE_MS
/** A main turn read back after a reload that shows no sign of life for this long has ended. */
const RESTORED_MS = 60 * MINUTE_MS
/**
 * The commands that leave the conversation, and how long after one, at most, its `session.end` is
 * waited for. `/clear` is told about 0.3 s before that end; until then the session's id is still the
 * old one, but a prompt already goes into the next conversation. `/resume` may first show its list.
 */
const LEAVES: Record<string, number> = { clear: 30000, exit: 30000, quit: 30000, logout: 30000, branch: 30000, resume: 10 * MINUTE_MS }
/** A continue's turn of at most this many tool calls did no work (resume-context.txt: ≤3 calls before real work). */
export const CONT_IDLE_CALLS = 3

export type AutoState = {
  /** The session id this state is about; undefined between a session's end and the next one's first event. */
  sid: string | undefined
  /** Its record is read and its work taken over (`loadAuto`); `loading` is that run. */
  ready: boolean
  loading: Promise<void> | undefined
  /** This load's copy of the record, and the generation its work now belongs to. */
  rec: Rec
  gen: number
  /** The record could not be read at the last turn's start: its generation is asked at the next answer. */
  genAsk: boolean
  /** The steps this load asked for, one after another; a person's act that could not be told yet. */
  steps: Promise<unknown>
  untold: { sid: string; args: Record<string, unknown> }[]
  /** Acts on their way to the record (`tellPerson`): until it has them, nothing goes out here either. */
  telling: number
  /** Submits whose time the record does not have yet. */
  unsettled: Sending[]
  /** Bumped synchronously at every session end, and at every message or Esc of the person's (`Since`). */
  session: number
  person: number
  /** The person is leaving the conversation (`leaving`): nothing is sent or compacted until it ended, or did not after all (`over`). */
  leaving: { over: Promise<void>; done: () => void } | undefined
  /** The agents of the session with a permission or question dialog open (`main`: the session itself), and each one's tool calls under way. */
  dialogs: Set<string>
  calls: Map<string, number>
  /** What of it was read back after a reload and has shown no sign of life since: dialogs, and the main turn (when it was read back). */
  restored: Set<string>
  restoredTurn: number | undefined
  /** What the record was last told is open here (`?`: it gave no answer), and when. */
  told: string
  toldAt: number
  /** What the last main compaction's summary leaves to do (lane.ts `laneLeft`), until the next main turn starts. */
  lane: { finished: boolean; free: boolean; onUser?: boolean } | undefined
  /** The last main turn that was not a handoff turn of the plugin's ended on a question to the user. */
  asks: boolean
  /** It ended on a heading with a question mark and a list under it (question.ts `headingAsks`): a question, or a report. */
  asksHead: boolean
  /** A handoff turn only noted a background result, and no turn has acted on it since. */
  noted: boolean
  /** Main turns started since the record last counted them (the loop rule). */
  turns: number
  /** The continue now due, after the compaction that just ended. */
  next: Auto | undefined
  /** The operation this load is sending (`sendContinue`), and the automatic submit in flight (`submitAuto`). */
  flight: string | undefined
  submitting: Auto | undefined
  /** The pending submit's turn is a continue's (`submitPending`). */
  sent: boolean
  /** The running main turn is one a continue opened, with its tool calls so far. */
  turn: { calls: number } | undefined
  /** A continue the record could not be told of (no helper answer): it is asked again from here. */
  local: { a: Auto; due: number } | undefined
  /** The timer, and its generation; nothing goes out before `notBefore` (a load that just took over). */
  wait: { cancel: () => void } | undefined
  tick: number
  notBefore: number
  /** When what waits was last noted as looked at, and the timer's last look. */
  seenAt: number
  looked: number
}

export function newAuto(): AutoState {
  return {
    sid: undefined, ready: false, loading: undefined, rec: emptyRec(), gen: 0, genAsk: false, steps: Promise.resolve(), untold: [], telling: 0, unsettled: [],
    session: 0, person: 0, leaving: undefined, dialogs: new Set(), calls: new Map(), restored: new Set(), restoredTurn: undefined, told: '', toldAt: 0, lane: undefined, asks: false, asksHead: false,
    noted: false, turns: 0, next: undefined, flight: undefined, submitting: undefined, sent: false, turn: undefined, local: undefined, wait: undefined,
    tick: 0, notBefore: 0, seenAt: 0, looked: 0,
  }
}

export type Left = 'finished' | 'asks-user'

/**
 * Why no continue is due: the lane is finished, or the work asks the user something and its summary
 * names no step that can start without the answer (a heading that asks counts as a question only
 * when the summary holds a step on the user). Undefined: work may be left; a background result
 * that was only noted always is. In doubt one continue goes out: its text says to stop in one line,
 * to act on nothing that waits for approval and to repeat no question (cont.ts `continueLine`).
 */
export function nothingLeft(s: LoadState): Left | undefined {
  if (s.auto.noted) return undefined
  if (s.auto.lane?.finished === true) return 'finished'
  const asks = s.auto.asks || (s.auto.asksHead && s.auto.lane?.onUser === true)
  return asks && s.auto.lane?.free !== true ? 'asks-user' : undefined
}

// ---- the person and the session

/** Synchronous, before any await in a hook: nothing of this load that was due goes out any more. */
export function personActs(s: LoadState): void {
  s.auto.person++
  s.auto.next = undefined
  s.auto.local = undefined
}

/**
 * The person wrote, or pressed Esc: the record's generation rises, so nothing that was due goes out
 * from any load, and a pause has no resume. Their prompt waits for this one call.
 */
export async function tellPerson(d: Deps, how: 'message' | 'esc'): Promise<void> {
  const s = d.state
  s.auto.telling++
  try {
    const sid = await d.sessionId()
    const at = await d.now()
    // A load that sends nothing by itself tells only a record that is there.
    if (!sends(d) && (await look(d, sid)) === 'missing') return
    await step(d, sid, 'interrupt', () => ({ how, at, own: s.headless ? 0 : 1 }))
  } catch {
    // no session id: there is no record to tell
  } finally {
    s.auto.telling--
  }
}

/** The command about to run leaves the conversation: from this moment on everything waits. Synchronous. */
export function leaving(d: Deps, command: string): void {
  const ms = LEAVES[command]
  const a = d.state.auto
  if (ms === undefined) return
  stays(d.state)
  let over = (): void => undefined
  const mark = { over: new Promise<void>(r => { over = r }), done: () => { a.leaving = undefined; over() } }
  a.leaving = mark
  d.after(ms, () => { if (a.leaving === mark) mark.done() })
}

function stays(s: LoadState): void {
  s.auto.leaving?.done()
}

/** The session ended (`/clear` too): nothing of it reaches the next conversation, and no turn of it runs any more. Synchronous. */
export function sessionEnds(s: LoadState): void {
  s.mainTurnRunning = false
  s.auto.session++
  s.auto.sid = undefined
  s.auto.ready = false
  s.auto.next = undefined
  s.auto.local = undefined
  s.auto.dialogs.clear()
  s.auto.restored.clear()
  stopWait(s)
  stays(s)
}

/** Its record at any end but `other` (the next process goes on with the work then). */
export async function tellEnd(d: Deps, sid: string, reason: string | undefined): Promise<void> {
  if (reason === 'other' || (d.state.headless && reason !== 'clear')) return
  const at = await d.now()
  await step(d, sid, 'interrupt', () => ({ how: reason === 'clear' ? 'clear' : 'exit', at }))
}

export function stopWait(s: LoadState): void {
  s.auto.wait?.cancel()
  s.auto.wait = undefined
  s.auto.tick++
}

/** An agent's question or permission dialog opened. */
export function dialogOpened(d: Deps, agent: string): void {
  const a = d.state.auto
  a.restored.delete(agent)
  a.dialogs.add(agent)
  noteOpen(d)
}

export function agentCallStarts(d: Deps, agent: string): void {
  const a = d.state.auto
  a.calls.set(agent, (a.calls.get(agent) ?? 0) + 1)
  // It works again: the dialog read back after a reload is answered.
  if (a.restored.delete(agent) && a.dialogs.delete(agent)) noteOpen(d)
}

/**
 * An agent's tool call ended, or its turn did (`all`). Which call a permission dialog belongs to is
 * not told, so its dialog counts as open until none of its calls is under way.
 */
export function agentCallEnds(d: Deps, agent: string, all = false): void {
  const { calls, dialogs, restored } = d.state.auto
  const left = all ? 0 : (calls.get(agent) ?? 1) - 1
  if (left > 0) return void calls.set(agent, left)
  calls.delete(agent)
  restored.delete(agent)
  if (dialogs.delete(agent)) noteOpen(d)
}

// ---- what is open here, for the other loads and for a reload

export function openNow(s: LoadState): Open {
  return { turn: s.mainTurnRunning ? 1 : 0, dialogs: [...s.auto.dialogs, ...(s.askOpen > 0 ? ['main'] : [])].sort() }
}

/** As `AutoState.told` keeps it: '' for nothing open. */
function quietOr(open: Open): string {
  return open.turn === 0 && open.dialogs.length === 0 ? '' : JSON.stringify(open)
}

/** A turn or a dialog opened or closed: the record knows of a dialog always (a reload would forget it), of a turn while something waits. */
export function noteOpen(d: Deps): void {
  void tellOpen(d).catch(() => undefined)
}

/** `withLeft`: also why what waits would send nothing, as this load reads it now (a new load has no summary); `again`: though nothing changed. */
export async function tellOpen(d: Deps, withLeft = false, again = false): Promise<void> {
  const s = d.state
  const { sid, rec } = s.auto
  if (sid === undefined || s.headless) return
  const open = openNow(s)
  const now = quietOr(open)
  const left = nothingLeft(s) ?? null
  const mine = rec.op !== null && rec.owner?.load === s.loadId
  const news = withLeft && mine && rec.op?.left !== left
  // With nothing waiting a turn alone is not told, but what was told before is taken back.
  const turnOnly = now !== '' && open.dialogs.length === 0 && !s.auto.told.includes('"dialogs":["')
  if (!news && !again && (now === s.auto.told || (turnOnly && rec.op === null))) return
  s.auto.told = now
  s.auto.toldAt = await d.now()
  if ((await step(d, sid, 'open', () => ({ open, ...(news ? { left } : {}) }))) === undefined) s.auto.told = '?'
  if (s.auto.told !== '' && s.auto.wait === undefined) await arm(d, PAUSE_TICK_MS)
}

/** A main turn that is not one of ours starts: a continue that waited gives way, and the work in the record is this load's now. */
export async function tellTurn(d: Deps, sid: string): Promise<void> {
  const s = d.state
  const open = openNow(s)
  if (await step(d, sid, 'turn', () => ({ open }))) s.auto.told = quietOr(open)
}

/** What a reload read back is checked against what the engine says now. */
async function checkRestored(d: Deps, now: number): Promise<void> {
  const s = d.state
  const a = s.auto
  if (a.restored.size > 0) {
    const alive = await d.agentsAlive()
    for (const x of alive === undefined ? [] : [...a.restored]) {
      if (alive?.includes(x) === true) continue
      a.restored.delete(x)
      a.dialogs.delete(x)
    }
  }
  if (a.restoredTurn !== undefined && ((await d.mainAtRest?.()) === true || now - a.restoredTurn > RESTORED_MS) && a.restoredTurn !== undefined) {
    a.restoredTurn = undefined
    s.mainTurnRunning = false
    a.dialogs.delete('main')
  }
  await tellOpen(d)
}

/** The running main turn showed a sign of life of its own: it is no guess of a reload any more. */
export function mainAlive(s: LoadState): void {
  s.auto.restoredTurn = undefined
}

// ---- the timer

/** Looks again when what waits is due, at most a minute from now; no timer when nothing waits and nothing is to be found out. `least`: not before that. */
export async function arm(d: Deps, least = 0): Promise<void> {
  const s = d.state
  stopWait(s)
  const a = s.auto
  const n = a.tick
  if ((a.sid === undefined && a.untold.length === 0) || !sends(d)) return
  const due = a.rec.op !== null ? a.rec.op.due : a.local?.due
  if (due === undefined && !toSettle(s)) return
  let ms = PAUSE_TICK_MS
  try {
    const now = await d.now()
    a.looked = now
    if (due !== undefined) ms = Math.max(due, a.notBefore) - now
  } catch {
    // the clock could not be read: a minute
  }
  if (a.tick !== n) return
  again(d, n, Math.min(Math.max(ms, least), PAUSE_TICK_MS))
}

/** Something this load has to find out or to tell though nothing waits: another process may wait for it. */
function toSettle(s: LoadState): boolean {
  return s.auto.untold.length > 0 || s.auto.unsettled.length > 0 || s.auto.restored.size > 0 || s.auto.restoredTurn !== undefined || s.auto.told !== ''
}

function again(d: Deps, n: number, ms: number): void {
  const a = d.state.auto
  a.wait = d.after(ms, () => {
    a.wait = undefined
    d.state.inflight = (async () => {
      let next = PAUSE_TICK_MS
      try {
        next = await onTick(d, n)
      } catch {
        // the clock, the session or the file could not be read: the next minute looks again
      }
      if (a.tick === n) again(d, n, next)
    })()
  })
}

/** One look; gives the wait until the next one. It re-arms by itself (`arm`) when what waits changed. */
async function onTick(d: Deps, n: number): Promise<number> {
  const s = d.state
  const a = s.auto
  const sid = a.sid
  const start = await d.now()
  // The computer slept: the other processes on the session get their turn to say what is open there.
  if (start - a.looked > 5 * PAUSE_TICK_MS) a.notBefore = Math.max(a.notBefore, start + 2 * PAUSE_TICK_MS)
  a.looked = start
  if (a.untold.length > 0) await step(d, '', 'none')
  if (a.tick !== n) return PAUSE_TICK_MS
  if (sid === undefined) {
    if (a.untold.length === 0) stopWait(s)
    return PAUSE_TICK_MS
  }
  if ((await look(d, sid)) === 'failed' || a.tick !== n) return PAUSE_TICK_MS
  if (a.flight !== undefined) return PAUSE_TICK_MS
  await settleSent(d)
  const now = await d.now()
  await checkRestored(d, now)
  // What is open here is told again now and then: what nobody confirms holds up no other process for ever.
  if (a.told !== '' && now - a.toldAt >= SEEN_MS) await tellOpen(d, false, true)
  if (a.tick !== n) return PAUSE_TICK_MS
  const op = a.rec.op
  if (op !== null && a.local?.a.key === op.id) a.local = undefined
  if (op === null) {
    if (a.local === undefined) {
      if (!toSettle(s)) stopWait(s)
      return PAUSE_TICK_MS
    }
    if (now < a.local.due) return Math.min(a.local.due - now, PAUSE_TICK_MS)
    await fire(d, a.local.a, undefined, now)
    return PAUSE_TICK_MS
  }
  if (a.rec.owner?.load !== s.loadId) {
    // Another load's: only when it is late may that load be gone.
    if (now >= Math.max(op.due, op.seen) + LATE_MS) await adopt(d, sid, false)
    return PAUSE_TICK_MS
  }
  if (op.state !== 'pending') {
    // This load sends nothing now: an answer it did not hear left the place taken.
    if (op.by?.load === s.loadId) await step(d, sid, 'unsent', () => ({ id: op.id, token: op.token ?? '', drop: 0 }))
    // Another load was sending it when this one took over, and has not said how it went: should its
    // process be gone, any step finds that out (autorec.pm `recover`).
    else if (now >= (op.at ?? 0) + LATE_MS) await step(d, sid, 'adopt', () => ({ take: 0 }))
    return PAUSE_TICK_MS
  }
  const due = Math.max(op.due, a.notBefore)
  if (now < due) return Math.min(due - now, PAUSE_TICK_MS)
  await fire(d, autoOf(s, sid, op), op, now)
  return PAUSE_TICK_MS
}

function autoOf(s: LoadState, sid: string, op: Op): Auto {
  const after = op.after === 'planned' || op.after === 'pause' || op.after === 'handoff' || op.after === 'restart' ? (op.after as ContAfter) : undefined
  return { ...sinceNow(s), sid, key: op.id, kind: op.kind, after }
}

/** What waits is due: it goes out, waits another minute, or is over. */
async function fire(d: Deps, a: Auto, op: Op | undefined, now: number): Promise<void> {
  const s = d.state
  await checkRestored(d, now)
  if (!still(s, a)) return
  const left = s.auto.lane !== undefined || s.auto.noted || op === undefined ? nothingLeft(s) : op.left === 'finished' || op.left === 'asks-user' ? op.left : undefined
  if (left !== undefined) {
    if ((await ask(d, a)) === 'later') return seen(d, a, now)
    if (!still(s, a)) return
    s.auto.local = undefined
    if (op !== undefined && (await step(d, a.sid, 'settle', () => ({ id: a.key })))?.r !== 'ok') return
    return skipRow(d, a, left)
  }
  const r = await sendContinue(d, a)
  if (r === 'later') await seen(d, a, now)
  else if (s.auto.local?.a.key === a.key) s.auto.local = undefined
}

/** It is still waited for: noted now and then, so a new process does not take it for an old session's. */
async function seen(d: Deps, a: Auto, now: number): Promise<void> {
  const s = d.state
  if (now - s.auto.seenAt < SEEN_MS || s.auto.rec.op?.id !== a.key) return
  s.auto.seenAt = now
  await step(d, a.sid, 'seen', () => ({ id: a.key }))
}

/**
 * A continue waits in the record, from `due` on. When the record cannot be told, this load keeps it
 * by itself and asks again.
 */
export async function holdContinue(d: Deps, a: Auto, due?: number): Promise<void> {
  const s = d.state
  if (!still(s, a)) return
  const at = due ?? (await d.now())
  const r = await step(d, a.sid, 'pend', () => ({ id: a.key, kind: a.kind, after: a.after ?? null, gen: s.auto.gen, due: at, open: openNow(s), left: nothingLeft(s) ?? null }))
  if (!still(s, a)) return
  if (r === undefined) s.auto.local = { a, due: at }
  else if (r.r !== 'ok') return notHeld(d, a, r.r)
  else s.auto.told = quietOr(openNow(s))
  if (due === undefined) s.auto.notBefore = at + PAUSE_TICK_MS
  await arm(d)
}

// ---- a new load, or a new process

/**
 * Takes over what another load left waiting, at its time or a minute from now; `take`: from a load
 * that still runs too (the person opened the session here). What was open in this process before a
 * reload is open still, until the engine says otherwise.
 */
async function adopt(d: Deps, sid: string, take: boolean, more: Record<string, unknown> = {}): Promise<boolean> {
  const s = d.state
  const r = await step(d, sid, 'adopt', () => ({ take: take ? 1 : 0, ...more }))
  if (r === undefined) return false
  if (r.r === 'other') return true
  const now = await d.now()
  if (s.auto.sid !== sid) return true
  s.auto.noted ||= r.rec.noted === 1
  s.auto.notBefore = now + PAUSE_TICK_MS
  s.auto.seenAt = now
  if (r.open?.turn === 1 && !s.mainTurnRunning && s.turnSeq === 0) {
    s.mainTurnRunning = true
    s.auto.restoredTurn = now
  }
  for (const x of r.open?.dialogs ?? []) {
    if (x === 'main' || s.auto.dialogs.has(x)) continue
    s.auto.dialogs.add(x)
    s.auto.restored.add(x)
  }
  s.auto.told = quietOr(r.open ?? { turn: 0, dialogs: [] })
  return true
}

/**
 * The record of `sid`, read into this load, and its work taken over: once per session id. False when
 * a read or the helper failed: nothing is known yet, and it is tried again (alive.ts `prepare`). A
 * load that sends nothing by itself (headless, triggers off) leaves the work alone. `legacy`: halt
 * mode and the hour's continues as versions up to 0.1.25 kept them, asked for when there is no
 * record yet.
 */
export async function loadAuto(d: Deps, sid: string, legacy: () => Promise<Record<string, unknown> | undefined>): Promise<boolean> {
  const s = d.state
  const l = await look(d, sid)
  if (l === 'failed') return false
  known(s)
  s.auto.noted = s.auto.rec.noted === 1
  const old = l === 'missing' ? await legacy() : undefined
  const { op, halt } = s.auto.rec
  if (Object.keys(s.auto.rec.open).length > 0) {
    // The record names what is open by the process. With no answer of the helper this one has no name: it is asked again.
    await ensureIdent(d, sid)
    if (s.ident?.watch === undefined) return false
  }
  const mine = whoAmI(s)
  // A dialog open in this process before a reload is open still.
  const kept = Object.values(s.auto.rec.open).some(x => x.pid === mine.pid && x.start === mine.start)
  if (sends(d) && (old !== undefined || op !== null || halt !== null || kept)) {
    if (!(await adopt(d, sid, true, old !== undefined ? { import: old } : {}))) return false
    known(s)
  }
  await arm(d)
  return true
}
