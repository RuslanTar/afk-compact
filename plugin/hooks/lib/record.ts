// The one record of a session's automatic work, `<watch>/<sid>/auto.json`: the pause, the continue
// that waits or goes out, what was sent, and the generation a person's message, Esc or /clear raises.
// Every load and process on the session reads this file and changes it only through the helper's
// `auto <verb>` (helper/lib/autorec.pm holds the rules), one step at a time under its lock. What a
// load keeps of it (`LoadState.auto.rec`, `LoadState.halt`) is a copy for reading: taken from every
// answer, and read again at a turn's start and end and at each look of the timer.
import type { Deps, LoadState } from './deps'
import { COMPACT_LINE_DELAY_MS } from './compact'
import { call } from './helper'
import { ensureIdent, helperMissing, log, sessionLine, stamp } from './log'
import { randomHex } from './nonce'
import { PAUSE_TICK_MS, arm, noteOpen } from './pause'

export const HOUR_MS = 3600000

/** A load, by the Claude Code process it runs in. */
export type Who = { load: string; pid: string; start: string }
/** What is open in a load: its main turn, and its question and permission dialogs. */
export type Open = { turn: number; dialogs: string[] }
export type Kind = 'continue' | 'digest' | 'resume'
export type Reason = '2-nonok' | 'thrash' | 'cap'
export type Op = {
  id: string
  kind: Kind
  after: string | null
  gen: number
  state: 'pending' | 'reserved' | 'sending'
  due: number
  seen: number
  left: string | null
  retry: number
  /** The try before this one, whose end nobody knew: it is looked for once more before this one goes out. */
  of: string | null
  token: string | null
  by: Who | null
  at: number | null
}
export type Rec = {
  v: number
  rev: number
  gen: number
  /** When the person last acted. */
  acted: number
  owner: Who | null
  op: Op | null
  halt: { reason: Reason; since: number; spent: number; held: number; cycle: number } | null
  nonok: number
  refills: { turns: number; refilled: number | null }[]
  noted: number
  sends: { id: string; kind: Kind | 'handoff'; at: number; day: number; open: number; by?: Who }[]
  floor: number
  open: Record<string, { pid: string; start: string; at: number } & Open>
}
/** `none`: only a person's act that could not be told before (`step`). */
export type Verb = 'none' | 'interrupt' | 'lift' | 'adopt' | 'turn' | 'open' | 'seen' | 'settle' | 'pend' | 'reserve' | 'authorise' | 'sent' | 'unsent' | 'pause' | 'cycle' | 'evidence'
/** `r` says how the step went (autorec.pm `apply`); `rec` is the record after it. */
export type Reply = { r: string; rec: Rec; token?: string; due?: number | null; open?: Open; halted?: Reason; lifted?: Reason }

export function emptyRec(): Rec {
  return { v: 1, rev: 0, gen: 0, acted: 0, owner: null, op: null, halt: null, nonok: 0, refills: [], noted: 0, sends: [], floor: 0, open: {} }
}

export function whoAmI(s: LoadState): Who {
  return { load: s.loadId, pid: s.ident?.pid == null ? '' : String(s.ident.pid), start: s.ident?.pid_lstart ?? '' }
}

/** Automatic submits are on at all: not with `triggers` off, `max_auto_continues_per_hour` 0 or in a headless load. */
export function sends(d: Deps): boolean {
  return d.cfg.triggers && d.cfg.max_auto_continues_per_hour > 0 && !d.state.headless
}

/** The automatic submits that count toward the hour now (a rule of the helper's `room`, read-only). */
export function inHour(rec: Rec, now: number): number {
  return rec.sends.filter(x => x.kind !== 'handoff' && (x.open === 1 || (x.at > rec.floor && now - x.at < HOUR_MS))).length
}

function parse(text: string): Rec | undefined {
  try {
    const j = JSON.parse(text) as Partial<Rec> | null
    return typeof j === 'object' && j !== null && typeof j.gen === 'number' && typeof j.rev === 'number' && Array.isArray(j.sends) ? { ...emptyRec(), ...j } : undefined
  } catch {
    return undefined
  }
}

/** The record as this load's copy; an older one (a read that a step overtook) changes nothing. */
function take(d: Deps, sid: string, rec: Rec): void {
  const s = d.state
  if (s.auto.sid !== sid || rec.rev < s.auto.rec.rev) return
  s.auto.rec = rec
  s.halt = { active: rec.halt !== null, reason: rec.halt?.reason ?? null }
}

/**
 * The generation this load's work belongs to, now that the record could be read. When a person acted
 * in the session since the last turn began here (or since this load did, in a turn older than it),
 * that turn's work is over (generation 0).
 */
export function known(s: LoadState): void {
  const { rec } = s.auto
  s.auto.genAsk = false
  const began = s.turnSeq > 0 ? s.lastMainTurnAt : s.sessionStartAt
  s.auto.gen = began !== undefined && rec.acted >= began ? 0 : rec.gen
}

/** `take`, and the timer when something else waits now. */
async function took(d: Deps, sid: string, rec: Rec): Promise<void> {
  const a = d.state.auto
  const before = waits(a.rec)
  take(d, sid, rec)
  if (a.genAsk && a.sid === sid) known(d.state)
  if (!a.ready || waits(a.rec) === before) return
  await arm(d)
  noteOpen(d)
}

/** Reads the record again: `missing` when there is none, `failed` when it is there and cannot be read. */
export async function look(d: Deps, sid: string): Promise<'ok' | 'missing' | 'failed'> {
  const p = await d.paths()
  if (!p) return 'missing'
  const path = `${p.watch}/${sid}/auto.json`
  const text = await d.read(path)
  if (text === undefined) return (await d.exists(path)) ? 'failed' : 'missing'
  const rec = parse(text)
  if (rec === undefined) return 'failed'
  await took(d, sid, rec)
  return 'ok'
}

/**
 * One step on the record, after the ones this load asked for before. `args` is read when its turn
 * comes. Undefined: the helper gave no answer; the step may have been made all the same, and each
 * may be asked again. A person's act that could not be told goes first: nothing automatic is
 * allowed before the record knows of it. What this load does after such an act belongs to the
 * generation it began.
 */
export function step(d: Deps, sid: string, verb: Verb, args: () => Record<string, unknown> = () => ({})): Promise<Reply | undefined> {
  const a = d.state.auto
  const run = a.steps.then(async () => {
    if (verb === 'interrupt') {
      const x = { sid, args: args() }
      const last = a.untold[a.untold.length - 1]
      if (last?.sid === sid && last.args.how === x.args.how) a.untold.pop()
      a.untold.push(x)
    }
    let told: Reply | undefined
    for (let x = a.untold[0]; x !== undefined; x = a.untold[0]) {
      told = await ask(d, x.sid, 'interrupt', x.args)
      if (told === undefined) {
        // Told again in a minute, though nothing else happens here: another process may be waiting.
        // With no folder for a record there is nothing to tell.
        if ((await d.paths()) === undefined) a.untold = []
        else if (a.wait === undefined) await arm(d, PAUSE_TICK_MS)
        return undefined
      }
      a.untold.shift()
      if (a.sid === x.sid && told.r !== 'other') a.gen = told.r === 'late' ? 0 : told.rec.gen
    }
    if (verb === 'interrupt' || verb === 'none') return told
    // The generation of this load's work is not known yet (`genAsk`): any answer tells it first.
    if (a.genAsk && a.sid === sid && args().gen !== undefined && (await ask(d, sid, 'seen', { id: 'none' })) === undefined) return undefined
    return ask(d, sid, verb, args())
  })
  a.steps = run.catch(() => undefined)
  return run
}

async function ask(d: Deps, sid: string, verb: Verb, args: Record<string, unknown>): Promise<Reply | undefined> {
  const s = d.state
  // By its process other loads tell whether this one still runs.
  await ensureIdent(d, sid)
  const p = await d.paths()
  if (!p) return undefined
  const now = await d.now()
  const json = JSON.stringify({ ...whoAmI(s), now: Math.max(0, Math.round(now)), max: sends(d) ? d.cfg.max_auto_continues_per_hour : 0, rnd: randomHex(8), ...args })
  const r = await call(d, ['auto', verb, '--sid', sid, '--dir', p.watch, '--json', json])
  let reply: Reply | undefined
  try {
    const j = r.ok ? (JSON.parse(r.stdout.trim()) as Reply) : undefined
    const rec = j === undefined ? undefined : parse(JSON.stringify(j.rec))
    if (j !== undefined && typeof j.r === 'string' && rec !== undefined) reply = { ...j, rec }
  } catch {
    reply = undefined
  }
  if (reply === undefined) {
    await helperMissing(d, sid, 'auto')
    return undefined
  }
  if (s.auto.sid !== sid) return reply
  await took(d, sid, reply.rec)
  await pauseRows(d, sid, reply, now)
  return reply
}

/** What waits, for whom and until when: the timer goes by it. */
function waits(rec: Rec): string {
  return rec.op === null ? '' : `${rec.op.id} ${rec.op.due} ${rec.owner?.load ?? ''}`
}

/** The plain words of a pause's one line. */
const PAUSE_TEXT: Record<Reason, string> = {
  cap: 'the hourly limit of automatic continues is reached',
  '2-nonok': 'two summaries in a row failed',
  thrash: 'compactions repeat without progress',
}
/**
 * A step started, changed or ended the pause: its `halt` row, and one line for the user that says why
 * and when the work goes on, or that it resumed as often as it may in a day. It asks for nothing. It
 * waits as the compaction line does: logged inside a compaction's hook it would land among the rows
 * that compaction hides.
 */
async function pauseRows(d: Deps, sid: string, r: Reply, now: number): Promise<void> {
  if (r.halted === 'thrash') await log(d, sid, 'thrash', { compactions: 2 })
  if (r.halted !== undefined) await log(d, sid, 'halt', { reason: r.halted, active: true })
  if (r.lifted !== undefined) await log(d, sid, 'halt', { reason: r.lifted, active: false })
  if (r.r === 'old' && r.lifted !== undefined && d.cfg.warn_ui && !d.state.headless) {
    d.uiLog(`${d.name}: automatic work was paused when this session was last open (${PAUSE_TEXT[r.lifted]}). That pause is over.`)
  }
  const spent = r.r === 'spent'
  if ((r.r !== 'paused' && !spent) || r.rec.halt === null || !d.cfg.warn_ui || d.state.headless) return
  let when = ''
  if (typeof r.due === 'number') {
    const at = await stamp(d, r.due, false)
    const today = (await stamp(d, now, false)).slice(0, 10)
    when = `; it resumes by itself about ${at.startsWith(today) ? '' : at.slice(0, 10) + ' '}${at.slice(11, 16)}`
  } else if (r.rec.halt.spent === 1) when = '; it already resumed by itself 3 times in the last 24 hours'
  const text = `${d.name}: automatic work is paused: ${PAUSE_TEXT[r.rec.halt.reason]}${when}.`
  d.after(COMPACT_LINE_DELAY_MS, () => sessionLine(d, sid, text))
}
