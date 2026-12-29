// What waits: a pause that ends by itself, and a continue whose moment met an open dialog, text in
// the prompt box or a helper that did not answer. The hourly cap, two failed summaries in a row and
// a loop without progress all start the same pause (halt mode, cont.ts): no continue goes out while
// it lasts. It ends by itself 15 minutes, an hour and four hours later, never before the hour has
// room, and three times in a rolling day at most, whatever the reasons were. Then it lasts until the
// person's next message.
//
// The pause and what waits are in the session's record (record.ts), so a plugin reload, a new
// process and a second one on the session all go by the same. Only the process the person used last
// sends it: its timer looks at it once a minute (a computer's sleep stretches a longer one). Any other
// one has no timer for it. A person's message or Esc in any of them ends what waits; one who opens the
// session in another process, or answers a dialog there, has that one act from then on.
import type { Deps, LoadState } from './deps'
import type { Auto, ContAfter, Since } from './gate'
import { isHuman } from './deps'
import { prepare } from './alive'
import { ask, genNow, release, sinceNow, still } from './gate'
import { notHeld, sendContinue, skipRow } from './cont'
import type { Fact, Op, Open, Rec } from './record'
import { ensureIdent } from './log'
import { emptyRec, known, look, passive, sends, step } from './record'

const MINUTE_MS = 60000
/** The timer's longest wait, and its next look while something holds the submit up. */
export const PAUSE_TICK_MS = MINUTE_MS
/** How often what waits past its time is noted as still looked at: a new process keeps it (autorec.pm `opened`). */
const SEEN_MS = 10 * MINUTE_MS
/**
 * The commands that leave the conversation, and how long after one, at most, its `session.end` is
 * waited for. `/clear` is told about 0.3 s before that end; until then the session's id is still the
 * old one, but a prompt already goes into the next conversation. `/resume` may first show its list.
 */
const LEAVES: Record<string, number> = { clear: 30000, exit: 30000, quit: 30000, logout: 30000, branch: 30000, resume: 10 * MINUTE_MS }
/** A continue's turn of at most this many tool calls did no work (resume-context.txt: ≤3 calls before real work). */
export const CONT_IDLE_CALLS = 3

const QUIET = JSON.stringify({ turn: 0, dialogs: [], draft: 0 } satisfies Open)

export type AutoState = {
  /** The session id this state is about; undefined between a session's end and the next one's first event. */
  sid: string | undefined
  /** The id a message was told under between those two: the next conversation's, or still the old one's. */
  stray: string | undefined
  /** When the session was opened in this load, as first asked. */
  since: number | undefined
  /** Its record is read and its work taken over (`loadAuto`); `loading` is that run. */
  ready: boolean
  loading: Promise<void> | undefined
  /** This load's copy of the record, and the generation its work now belongs to. */
  rec: Rec
  gen: number
  /** The record could not be read at the last turn's start: its generation is asked at the next answer. */
  genAsk: boolean
  /** When the person last acted here, as the record was told. */
  own: number | undefined
  /** The steps this load asked for, one after another; what could not be told yet (record.ts `FACTS`). */
  steps: Promise<unknown>
  untold: Fact[]
  /** Acts on their way to the record (`tellPerson`): until it has them, nothing goes out here either. */
  telling: number
  /**
   * A person's message joined the last main turn (the one before it, when that is a handoff turn of the
   * plugin's), and it named no work in a checkpoint block: no continue follows it (`stopped`). So it is after a
   * turn of theirs with no tool call, one they ended with Esc, and an automatic prompt's with no tool call.
   * The id of the turn it joined, which this load may hear of before that turn's start.
   */
  led: string | undefined
  /** One joined it and was taken in, whatever its end said: the next continue says so (cont.ts `continueLine`). */
  wrote: boolean
  /** Who opened the running main turn, the person or an automatic prompt, while it made no tool call: it ends as one that is `led`. */
  bare: 'person' | 'auto' | undefined
  /** The operations given to Claude Code from here: none of them is ever taken back or sent again by this load. */
  handed: Set<string>
  /** Bumped synchronously at every session end, and at every message or Esc of the person's (`Since`). */
  session: number
  person: number
  /** The person is leaving the conversation (`leaving`): nothing is sent or compacted until it ended, or did not after all (`over`). */
  leaving: { over: Promise<void>; done: () => void } | undefined
  /** The agents of the session with a permission or question dialog open (`main`: the session itself, for a permission), and each one's tool calls under way. */
  dialogs: Set<string>
  calls: Map<string, number>
  /** A person's turn runs here, or their prompt is on its way into one; text is in the prompt box, as last heard. */
  theirs: boolean
  draft: boolean
  /** What of it was read back after a reload and has shown no sign of life since: dialogs, and the main turn. */
  restored: Set<string>
  restoredTurn: boolean
  /** The running main turn is a handoff turn an earlier load began: its reason. */
  was: string | undefined
  /** What the record was last told is open here (`openNow`); empty: a new record, told nothing yet. */
  told: string
  /** What the last main compaction's summary leaves to do (lane.ts `laneLeft`), until the next main turn starts. */
  lane: { finished: boolean; free: boolean; onUser?: boolean } | undefined
  /** The last main turn that was not a handoff turn of the plugin's ended on a question to the user. */
  asks: boolean
  /** It ended on a heading with a question mark and a list under it (question.ts `headingAsks`): a question, or a report. */
  asksHead: boolean
  /** A handoff turn only noted a background result, and no turn has acted on it since. */
  noted: boolean
  /** The continue now due, after the compaction that just ended. */
  next: Auto | undefined
  /** The operation this load is sending (`sendContinue`), and the automatic submit in flight (`submitAuto`). */
  flight: string | undefined
  submitting: Auto | undefined
  /** The pending submit's turn is a continue's (`submitPending`). */
  sent: boolean
  /** The running main turn is one a continue opened, with its tool calls so far. */
  turn: { calls: number } | undefined
  /** The away digest that ended with an earlier load of this process: its block waits for the person (resume.ts `restorePending`). */
  block: string | undefined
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
    sid: undefined, stray: undefined, since: undefined, ready: false, loading: undefined, rec: emptyRec(), gen: 0, genAsk: false, own: undefined, steps: Promise.resolve(), untold: [], telling: 0, handed: new Set(),
    session: 0, person: 0, leaving: undefined, dialogs: new Set(), calls: new Map(), theirs: false, draft: false, restored: new Set(), restoredTurn: false, was: undefined, led: undefined, wrote: false, bare: undefined, told: QUIET, lane: undefined, asks: false, asksHead: false,
    noted: false, next: undefined, flight: undefined, submitting: undefined, sent: false, turn: undefined, block: undefined, local: undefined, wait: undefined,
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

/** The person led the last turn away from the work; a background result that was only noted since is work all the same. */
export function stopped(s: LoadState): boolean {
  return s.auto.led !== undefined && !s.auto.noted
}

/**
 * Synchronous, before any await in a hook: nothing of this load that was due goes out any more. `joins`:
 * their message goes into this running turn, which is theirs from now on, whatever it was told before.
 */
export function personActs(s: LoadState, how: 'message' | 'esc', joins?: string): void {
  const a = s.auto
  if (joins !== undefined) {
    a.led = joins
    a.was = undefined
  }
  a.person++
  a.next = undefined
  a.local = undefined
  if (how === 'message') a.draft = false
  a.theirs = how === 'message'
}

/**
 * The person wrote, or pressed Esc: the record's generation rises, so nothing that was due goes out
 * from any load, and a pause has no resume. This process acts for the session from now on. Their
 * prompt waits for this one call, `PROMPT_WAIT_MS` at most (register.ts); then the record is told later.
 */
export async function tellPerson(d: Deps, how: 'message' | 'esc', joins = false): Promise<void> {
  const s = d.state
  s.auto.telling++
  try {
    const sid = await d.sessionId()
    if (s.auto.sid === undefined) s.auto.stray = sid
    const at = Math.round(await d.now())
    // A load that sends nothing by itself tells only a record that is there.
    if (!sends(d) && (await look(d, sid)) === 'missing') return
    if (s.auto.told !== '') {
      const open = JSON.parse(s.auto.told) as Open
      s.auto.told = JSON.stringify({ ...open, turn: how === 'message' ? 1 : 0, draft: how === 'message' ? 0 : open.draft })
    }
    await step(d, sid, 'interrupt', () => ({ how, at, ...(joins ? { runs: 1 } : {}) }))
  } catch {
    // no session id: there is no record to tell
  } finally {
    s.auto.telling--
  }
}

/** A prompt a person sent waits this long at most for the record to know of it. */
export const PROMPT_WAIT_MS = 1000

/** Their prompt did not enter: `before`, a turn of theirs ran already (or one began meanwhile, of an earlier prompt). */
export function personStays(d: Deps, before: boolean): void {
  const s = d.state
  s.auto.theirs = before || (s.mainTurnRunning && isHuman(s.turnOrigin))
  noteOpen(d)
}

/** The prompt box holds `text` now. */
export function boxIs(d: Deps, text: unknown): void {
  const a = d.state.auto
  const draft = typeof text === 'string' && text.trim() !== ''
  if (draft === a.draft) return
  a.draft = draft
  if (a.sid === undefined) typedFirst(d)
  else noteOpen(d)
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

/** Its end is told. */
export function hasEnded(d: Deps): void {
  stays(d.state)
  typedFirst(d)
}

/** A session taken up in a running process (`/resume`) is opened by its first event here: text in the prompt box is one. */
function typedFirst(d: Deps): void {
  const { sid, leaving, draft } = d.state.auto
  if (draft && sid === undefined && leaving === undefined) void prepare(d).catch(() => undefined)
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
  s.auto.restoredTurn = false
  s.auto.was = undefined
  s.auto.led = undefined
  s.auto.wrote = false
  s.auto.theirs = false
  s.auto.told = QUIET
  stopWait(s)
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

/** A question or permission dialog of an agent (`main`: of the session itself) opened. */
export function dialogOpened(d: Deps, agent: string): void {
  const a = d.state.auto
  a.dialogs.add(agent)
  noteOpen(d)
}

/** A hook answered the permission: no dialog came. */
export function noDialog(d: Deps, agent: string): void {
  const a = d.state.auto
  if (!a.restored.has(agent) && a.dialogs.delete(agent)) noteOpen(d)
}

/**
 * A request to the model begins, of the main turn or of an agent: every call before it is over. So a
 * dialog read back after a reload, whose call this load does not see end, was answered.
 */
export function requestStarts(d: Deps, agent: string): void {
  const a = d.state.auto
  if (a.restored.delete(agent) && a.dialogs.delete(agent)) noteOpen(d, true)
}

export function callStarts(d: Deps, agent: string): void {
  const a = d.state.auto
  if (agent === 'main' && a.bare !== undefined) {
    // A reload goes by it: a turn with no call ends the work.
    tellOfTurn(d, { calls: 1 })
    a.bare = undefined
  }
  if (agent === 'main' && !d.state.mainTurnRunning) {
    // A turn runs whose start this load was never told of (a reload came right after it).
    d.state.mainTurnRunning = true
    a.restoredTurn = true
  }
  a.calls.set(agent, (a.calls.get(agent) ?? 0) + 1)
}

/**
 * A tool call of an agent ended, or its turn did (`all`). Which call a permission dialog belongs to is
 * not told, so its dialog counts as open until none of its calls is under way. Its end is the person's
 * answer (`answered` false: a question ran out of time): one given here has this process act from then on.
 * One read back after a reload is of a call this load does not see end: another call's end says nothing of it.
 */
export function callEnds(d: Deps, agent: string, all = false, answered = true): void {
  const { calls, dialogs, restored } = d.state.auto
  const left = all ? 0 : (calls.get(agent) ?? 1) - 1
  if (left > 0) return void calls.set(agent, left)
  calls.delete(agent)
  if (all) restored.delete(agent)
  if (!restored.has(agent) && dialogs.delete(agent)) noteOpen(d, answered && !all)
}

// ---- what a person has open here, for the other processes and for a reload

export function openNow(s: LoadState): Open {
  const dialogs = new Set([...s.auto.dialogs, ...(s.askOpen > 0 ? ['main'] : [])])
  return { turn: s.auto.theirs ? 1 : 0, dialogs: [...dialogs].sort(), draft: s.auto.draft ? 1 : 0 }
}

/** A turn of a person's, a dialog or a draft began or ended: the record knows of it always. */
export function noteOpen(d: Deps, answered = false): void {
  void tellOpen(d, false, answered).catch(() => undefined)
}

/** `withLeft`: also why what waits would send nothing, as this load reads it now (a new load has no summary); `answered`: a person answered a dialog here (told always: this load may not know yet that another process acts). */
export async function tellOpen(d: Deps, withLeft = false, answered = false): Promise<void> {
  const s = d.state
  // An act has its time, as a message has (`tellPerson`): one that is told late takes nothing back.
  const at = answered ? Math.round(await d.now()) : undefined
  const { sid, rec } = s.auto
  if (sid === undefined || (!sends(d) && rec.rev === 0)) return
  const open = openNow(s)
  const now = JSON.stringify(open)
  const left = nothingLeft(s) ?? null
  const news = withLeft && rec.op !== null && rec.op.left !== left && !passive(s)
  // Before the record is read here, what an earlier load knew of may be open too: `opens` tells it all.
  const { ready } = s.auto
  if (!answered && (!ready || (!news && now === s.auto.told))) return
  if (ready) s.auto.told = now
  await step(d, sid, 'there', () => ({ ...(ready ? { there: open } : {}), ...(news ? { left } : {}), ...(at !== undefined ? { answered: at, ...(s.mainTurnRunning ? { runs: 1 } : {}) } : {}) }))
}

/** A main turn starts in the acting process (`turnId`). Not waited for: every later step comes after it. */
export function tellTurn(d: Deps, sid: string, turnId: string, kind: 'continue' | 'handoff' | 'person' | 'other', why: string | null = null): void {
  if (passive(d.state) || (!sends(d) && d.state.auto.rec.rev === 0)) return
  void step(d, sid, 'turn', () => ({ kind, why, turn: turnId, led: d.state.auto.led !== undefined ? 1 : 0 })).catch(() => undefined)
}

/** What a new load has to know of the running turn: its first tool call, a continue's fourth, or that it was told that the work goes on. */
export function tellOfTurn(d: Deps, what: { calls: 1 | 4 } | { note: 1 }): void {
  const { sid } = d.state.auto
  if (sid !== undefined && sends(d)) void step(d, sid, 'turn', () => what).catch(() => undefined)
}

/** The main turn ended (`answer`: by itself; `closes`: it named work in a checkpoint block; `since`: its end): what is open here now, and what it leaves, in one step. */
export async function tellDone(d: Deps, sid: string, since: Since, answer: boolean, handoff: boolean, closes = false): Promise<void> {
  const s = d.state
  const a = s.auto
  a.theirs = false
  a.was = undefined
  // This turn had a result that a handoff turn only noted in view: it is acted on.
  if (answer && !handoff) a.noted = false
  if (!sends(d) && a.rec.rev === 0) return
  const there = openNow(s)
  const { ready } = a
  if (ready) a.told = JSON.stringify(there)
  await step(d, sid, 'done', () => ({ ...(ready ? { there } : {}), answer: answer ? 1 : 0, closes: closes ? 1 : 0, led: a.led !== undefined ? 1 : 0, gen: genNow(s, since), left: nothingLeft(s) ?? null }))
}

/** What a reload read back is checked against what the engine says now. No time ends a turn: only its end does, or a main loop at rest. */
async function checkRestored(d: Deps): Promise<void> {
  const s = d.state
  const a = s.auto
  if (a.restored.size === 0 && !a.restoredTurn) return
  const rest = (await d.mainAtRest?.()) === true
  const alive = await d.agentsAlive()
  for (const x of [...a.restored]) {
    if (x === 'main' ? !rest : alive === undefined || alive.includes(x)) continue
    a.restored.delete(x)
    a.dialogs.delete(x)
  }
  if (rest && a.restoredTurn && a.sid !== undefined) {
    // It ended while the plugin was reloaded, and nobody told.
    a.restoredTurn = false
    s.mainTurnRunning = false
    if (a.bare !== undefined) a.led ??= s.turnId ?? ''
    a.bare = undefined
    a.turn = undefined
    a.dialogs.delete('main')
    await tellDone(d, a.sid, sinceNow(s), true, a.was !== undefined)
  } else await tellOpen(d)
}

/** The running main turn showed a sign of life of its own: only its end ends it. */
export function mainAlive(s: LoadState): void {
  s.auto.restoredTurn = false
}

// ---- the timer

/** Looks again when what waits is due, at most a minute from now; no timer when nothing waits and nothing is to be found out. `least`: not before that. */
export async function arm(d: Deps, least = 0): Promise<void> {
  const s = d.state
  stopWait(s)
  const a = s.auto
  const n = a.tick
  if ((a.sid === undefined && a.untold.length === 0) || (!sends(d) && a.untold.length === 0)) return
  const due = passive(s) ? undefined : a.rec.op !== null ? a.rec.op.due : a.local?.due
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

/** Something this load has to find out or to tell though nothing waits here: another process may go by it. */
function toSettle(s: LoadState): boolean {
  return s.auto.untold.length > 0 || s.auto.restored.size > 0 || s.auto.restoredTurn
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
  const now = await d.now()
  await checkRestored(d)
  if (a.tick !== n) return PAUSE_TICK_MS
  if (passive(s)) {
    a.local = undefined
    if (!toSettle(s)) stopWait(s)
    return PAUSE_TICK_MS
  }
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
  if (op.state !== 'pending') {
    // This load gave Claude Code nothing: an answer it did not hear left the place taken. What was
    // given to Claude Code waits until its transcript has it or its process is gone: any step finds
    // that out (autorec.pm `recover`).
    if (op.by === s.loadId && !a.handed.has(op.id)) await release(d, { sid, key: op.id }, op.token ?? '', false)
    else await step(d, sid, 'seen', () => ({ id: op.id }))
    return PAUSE_TICK_MS
  }
  // A digest is no work, and nothing asks for it again: its block waits for the person.
  if (op.kind === 'digest') {
    await step(d, sid, 'settle', () => ({ id: op.id }))
    return PAUSE_TICK_MS
  }
  const due = Math.max(op.due, a.notBefore)
  if (now < due) return Math.min(due - now, PAUSE_TICK_MS)
  await fire(d, autoOf(s, sid, op), op, now)
  return PAUSE_TICK_MS
}

function autoOf(s: LoadState, sid: string, op: Op): Auto {
  const after = op.after === 'planned' || op.after === 'pause' || op.after === 'handoff' || op.after === 'restart' || op.after === 'native' ? (op.after as ContAfter) : undefined
  return { ...sinceNow(s), sid, key: op.id, kind: op.kind, after, gen: op.gen }
}

/** What waits is due: it goes out, waits another minute, or is over. */
async function fire(d: Deps, a: Auto, op: Op | undefined, now: number): Promise<void> {
  const s = d.state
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
  // Not here any more, and nobody told: the next event reads the record of the session that is.
  // (Once the next conversation is open here, the timer is that one's.)
  if (r === 'stop' && (await d.sessionId()) !== a.sid) return s.auto.sid === a.sid ? stopWait(s) : undefined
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
  const r = await step(d, a.sid, 'pend', () => ({ id: a.key, kind: a.kind, after: a.after ?? null, gen: genNow(s, a), due: at, left: nothingLeft(s) ?? null }))
  if (!still(s, a)) return
  if (r === undefined) s.auto.local = { a, due: at }
  else if (r.r !== 'ok') return notHeld(d, a, r.r)
  if (due === undefined) s.auto.notBefore = at + PAUSE_TICK_MS
  await arm(d)
}

// ---- a new load, or a new process

/**
 * The session is open in this load: a process that opened it acts from now on and takes along what
 * waits, a minute from now at the earliest; after a reload the record says what is open here and which
 * turn runs.
 */
async function opens(d: Deps, sid: string, old: Record<string, unknown> | undefined): Promise<boolean> {
  const s = d.state
  const a = s.auto
  const at = a.since
  const r = await step(d, sid, 'open', () => ({ at, ...(old !== undefined ? { import: old } : {}) }))
  if (r === undefined) return false
  const now = await d.now()
  const box = await d.promptDraft()
  if (a.sid !== sid) return true
  a.noted = r.rec.noted > 0
  // What waits here, and what may be open, was another load's or process's: a minute to see it.
  if (r.rec.op !== null || r.there !== undefined) a.notBefore = now + PAUSE_TICK_MS
  a.seenAt = now
  const there = r.there ?? { turn: 0, dialogs: [], draft: 0 }
  a.told = JSON.stringify(there)
  if (box !== undefined) a.draft = box.trim() !== ''
  const turn = r.turn ?? undefined
  // The record has the turn from this load itself: what it knows now counts (a message that did not enter).
  const theirs = a.own === undefined ? there.turn === 1 : a.theirs
  // (A turn that starts here just now is the one of that message.)
  if (s.turnSeq === 0) a.theirs = theirs
  if (s.turnSeq === 0 && !s.mainTurnRunning && (theirs || turn !== undefined || there.dialogs.includes('main'))) {
    s.mainTurnRunning = true
    a.restoredTurn = true
    // Its first call and a continue's fourth are told: between them it counts as a short one.
    if (turn?.kind === 'continue') a.turn = { calls: turn.calls ?? 0 }
    if (turn?.kind === 'handoff' && a.led === undefined) a.was = turn.why ?? 'idle'
    if (turn?.led === 1) a.led ??= turn.id ?? ''
    if (turn?.calls === null && turn.kind !== 'other') a.bare = turn.kind === 'person' ? 'person' : 'auto'
    if (turn?.id != null) s.turnId = turn.id
    if (turn?.note === 1) s.resumeAfter = true
    if (turn?.note === 1 || turn?.kind === 'handoff') s.nudgedThisTurn = true
  }
  for (const x of there.dialogs) {
    if (a.dialogs.has(x)) continue
    a.dialogs.add(x)
    a.restored.add(x)
  }
  a.ready = true
  await tellOpen(d)
  return true
}

/**
 * The record of `sid`, read into this load, and the session opened in it: once per session id. False
 * when the helper gave no answer: nothing is known yet, and it is tried again (alive.ts `prepare`). A
 * load that sends nothing by itself (triggers off) begins no record, and a headless one leaves the
 * work where it is. `legacy`: halt
 * mode and the hour's continues as versions up to 0.1.25 kept them, asked for when there is no
 * record yet.
 */
export async function loadAuto(d: Deps, sid: string, legacy: () => Promise<Record<string, unknown> | undefined>): Promise<boolean> {
  const s = d.state
  s.auto.since ??= Math.round(await d.now())
  const l = await look(d, sid)
  if (l === 'failed') return false
  if (s.headless || (l === 'missing' && !sends(d))) {
    known(s)
    return true
  }
  if (s.auto.rec.procs.length > 0) {
    // The record names each process. With no answer of the helper this one has no name: it is asked again.
    await ensureIdent(d, sid)
    if (s.ident?.watch === undefined) return false
  }
  const old = l === 'missing' ? await legacy() : undefined
  // The person left it meanwhile, and its record has heard of that.
  if (s.auto.sid !== sid) return false
  if (!(await opens(d, sid, old))) return false
  known(s)
  await arm(d)
  return true
}
