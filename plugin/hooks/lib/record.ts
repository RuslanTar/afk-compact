// The one record of a session's automatic work, `<watch>/<sid>/auto.json`: the pause, the continue
// that waits or goes out, what was sent, what a person has open where, and the generation a person's
// message or Esc raises. Every load and process on the session reads this file and changes it only
// through the helper's `auto <verb>` (helper/lib/autorec.pm holds the rules), one step at a time under
// its lock. One process acts for the session: the one the person used last (`passive` says whether it
// is another one). What a load keeps of the record (`LoadState.auto.rec`, `LoadState.halt`) is a copy
// for reading: taken from every answer, and read again at a turn's start and end and at each look of
// the timer.
import type { Deps, LoadState } from './deps'
import { COMPACT_LINE_DELAY_MS } from './compact'
import { call, failClass } from './helper'
import { ensureIdent, helperMissing, log, sessionLine, stamp } from './log'
import { randomHex } from './nonce'
import { PAUSE_TICK_MS, arm, noteOpen } from './pause'

export const HOUR_MS = 3600000

/** A load, by the Claude Code process it runs in; `born`: when the load began. */
export type Who = { load: string; pid: string; start: string; born: number }
/** What a person has open in a process: a turn of theirs, question and permission dialogs (the agents' too), text in the prompt box. */
export type Open = { turn: number; dialogs: string[]; draft: number }
/** The acting process's running main turn; `why`: a handoff turn's reason; `calls`: 4 once it made four tool calls, 1 once a person's made its first, else not known; `note`: it was told that the plugin goes on with the work; `id`: Claude Code's name of it; `led`: a person's message joined it (or the turn that this handoff turn follows), so the work goes on after it only if it closes on the checkpoint block; `queued`: a prompt of theirs still waited behind it when it began. */
export type Turn = { kind: 'continue' | 'handoff' | 'person' | 'other'; why: string | null; calls: number | null; note: number; id: string | null; led: number; queued: number }
export type Kind = 'continue' | 'digest' | 'resume'
export type Reason = '2-nonok' | 'thrash' | 'cap'
export type Op = {
  id: string
  kind: Kind
  after: string | null
  gen: number
  /** `sending`: handed to Claude Code, and what became of it is not known yet. */
  state: 'pending' | 'reserved' | 'sending'
  due: number
  seen: number
  left: string | null
  retry: number
  /** The try before this one, which did not go in: it is looked for once more before this one goes out. */
  of: string | null
  /** It stands in for work a reload might lose, and gives way to the load's own next step. */
  early: number
  /** The turn before it asked the person: 1, or 2 on a heading that asks. */
  asks: number
  token: string | null
  /** The load that has its place. */
  by: string | null
  at: number | null
}
export type Rec = {
  v: number
  rev: number
  gen: number
  /** When the person last wrote or pressed Esc. */
  acted: number
  actor: Who | null
  /** `at`: when the person last used that process: opened the session there, wrote, pressed Esc or answered. */
  procs: (Who & { at: number; opened: number } & Open)[]
  op: Op | null
  turn: Turn | null
  halt: { reason: Reason; since: number; spent: number; held: number; cycle: number } | null
  nonok: number
  refills: { turns: number; refilled: number | null }[]
  noted: number
  sends: { id: string; kind: Kind | 'handoff'; at: number; day: number; open: number; by?: Who; why?: string | null; led?: number }[]
  floor: number
  lost: number
}
/** `none`: only what could not be told before (`step`). */
export type Verb = 'none' | 'interrupt' | 'lift' | 'open' | 'there' | 'turn' | 'done' | 'seen' | 'settle' | 'pend' | 'reserve' | 'authorise' | 'sent' | 'unsent' | 'pause' | 'cycle' | 'evidence'
/** `r` says how the step went (autorec.pm `apply`); `rec` is the record after it. */
export type Reply = {
  r: string
  rec: Rec
  token?: string
  due?: number | null
  /** `open` after a reload: what was open here, and the turn that ran. */
  there?: Open
  turn?: Turn | null
  /** Submits of an earlier load that turned out to have gone in; a digest that was dropped. */
  in?: { id: string; kind: Kind | 'handoff'; after: string | null }[]
  digest?: string
  halted?: Reason
  lifted?: Reason
  lost?: number
}

/**
 * What happened, and not a question: the record has to learn of it whatever the helper answers now.
 * It is told again, in order and before anything else, until it was heard.
 */
const FACTS: readonly Verb[] = ['interrupt', 'lift', 'there', 'turn', 'done', 'sent', 'evidence']
/** A person's acts are all kept; of the rest the oldest go when nothing was heard for so many. */
const FACTS_MAX = 60
export type Fact = { sid: string; verb: Verb; args: Record<string, unknown> }

export function emptyRec(): Rec {
  return { v: 2, rev: 0, gen: 0, acted: 0, actor: null, procs: [], op: null, turn: null, halt: null, nonok: 0, refills: [], noted: 0, sends: [], floor: 0, lost: 0 }
}

export function whoAmI(s: LoadState): Who {
  return { load: s.loadId, pid: s.ident?.pid == null ? '' : String(s.ident.pid), start: s.ident?.pid_lstart ?? '', born: s.born ?? 0 }
}

/** The session is open in another process, and the person used that one last: nothing automatic happens here. (A headless run is used as long as it lasts, and sends nothing by itself.) */
export function passive(s: LoadState): boolean {
  const { rev, actor } = s.auto.rec
  if (rev === 0 || s.headless) return false
  const me = whoAmI(s)
  return actor === null || (actor.pid === '' ? actor.load !== me.load : actor.pid !== me.pid || actor.start !== me.start)
}

/** Automatic submits are on at all: not with `triggers` off, `max_auto_continues_per_hour` 0 or in a headless load. */
export function sends(d: Deps): boolean {
  return d.cfg.triggers && d.cfg.max_auto_continues_per_hour > 0 && !d.state.headless
}

/** The automatic submits that count toward the hour now (a rule of the helper's `in_hour`, read-only); null: not known, for an hour after a record that could not be read. */
export function inHour(rec: Rec, now: number): number | null {
  if (rec.lost > 0 && now - rec.lost < HOUR_MS && rec.floor < rec.lost) return null
  return rec.sends.filter(x => x.kind !== 'handoff' && (x.open === 1 || (x.at > rec.floor && now - x.at < HOUR_MS))).length
}

function parse(text: string): Rec | undefined {
  try {
    const j = JSON.parse(text) as Partial<Rec> | null
    return typeof j === 'object' && j !== null && j.v === emptyRec().v && typeof j.gen === 'number' && typeof j.rev === 'number' && Array.isArray(j.sends) && Array.isArray(j.procs)
      ? { ...emptyRec(), ...j } : undefined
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
 * and not here, that turn's work is over (generation 0).
 */
export function known(s: LoadState): void {
  const { rec } = s.auto
  s.auto.genAsk = false
  const began = s.turnSeq > 0 ? s.lastMainTurnAt : s.sessionStartAt
  s.auto.gen = began !== undefined && rec.acted >= began && rec.acted !== s.auto.own ? 0 : rec.gen
}

/** `take`, and the timer when something else waits now. */
async function took(d: Deps, sid: string, rec: Rec): Promise<void> {
  const a = d.state.auto
  const before = waits(a.rec)
  const { lost } = a.rec
  take(d, sid, rec)
  if (a.ready && a.sid === sid && a.rec.lost !== lost) {
    // A new record, in place of one that could not be used: it has not heard what is open here.
    a.told = ''
    noteOpen(d)
  }
  if (a.genAsk && a.sid === sid) known(d.state)
  if (!a.ready || waits(a.rec) === before) return
  await arm(d)
}

/**
 * Reads the record again: `missing` when there is none. One that cannot be read here is asked of the
 * helper, which puts a cut one aside and begins a new one (autorec.pm `load`); `failed`: it gave no
 * answer.
 */
export async function look(d: Deps, sid: string): Promise<'ok' | 'missing' | 'failed'> {
  const p = await d.paths()
  if (!p) return 'missing'
  const path = `${p.watch}/${sid}/auto.json`
  const text = await d.read(path)
  if (text === undefined && !(await d.exists(path))) return 'missing'
  const rec = text === undefined ? undefined : parse(text)
  if (rec === undefined) return (await step(d, sid, 'seen', () => ({ id: 'none' }))) === undefined ? 'failed' : 'ok'
  await took(d, sid, rec)
  return 'ok'
}

/**
 * One step on the record, after the ones this load asked for before. `args` is read when its turn
 * comes. Undefined: the helper gave no answer; the step may have been made all the same, and each
 * may be asked again. What could not be told before (`FACTS`) goes first: nothing automatic is
 * allowed before the record knows of a person's act. What this load does after such an act belongs
 * to the generation it began.
 */
export function step(d: Deps, sid: string, verb: Verb, args: () => Record<string, unknown> = () => ({})): Promise<Reply | undefined> {
  const a = d.state.auto
  const run = a.steps.then(async () => {
    const fact = FACTS.includes(verb)
    if (fact) keep(a.untold, { sid, verb, args: args() })
    let told: Reply | 'malformed' | undefined
    for (let x = a.untold[0]; x !== undefined; x = a.untold[0]) {
      told = await ask(d, x.sid, x.verb, x.args.gen !== undefined && x.args.gen !== -1 && a.sid === x.sid ? { ...x.args, gen: a.gen } : x.args)
      if (told === undefined) {
        // Told again in a minute, though nothing else happens here: another process may go by it.
        // With no folder for a record there is nothing to tell.
        if ((await d.paths()) === undefined) a.untold = []
        else if (a.wait === undefined) await arm(d, PAUSE_TICK_MS)
        return undefined
      }
      a.untold.shift()
      // Asked again it would be refused again, and hold up all that comes behind it.
      if (told === 'malformed') continue
      if (x.verb === 'interrupt' && a.sid === x.sid && told.r !== 'other') {
        a.gen = told.r === 'late' ? 0 : told.rec.gen
        a.own = x.args.at as number
      }
      if (told.r === 'took' && a.sid === x.sid) a.gen = told.rec.gen
    }
    if (fact || verb === 'none') return heard(told)
    // The generation of this load's work is not known yet (`genAsk`): any answer tells it first.
    if (a.genAsk && a.sid === sid && args().gen !== undefined && heard(await ask(d, sid, 'seen', { id: 'none' })) === undefined) return undefined
    return heard(await ask(d, sid, verb, args()))
  })
  a.steps = run.catch(() => undefined)
  return run
}

/** Of two acts or two states alike, told right after each other, the later one says it all. */
function keep(untold: Fact[], x: Fact): void {
  const last = untold[untold.length - 1]
  if (last?.sid === x.sid && last.verb === x.verb && ((x.verb === 'interrupt' && last.args.how === x.args.how) || (x.verb === 'there' && last.args.answered === undefined))) untold.pop()
  untold.push(x)
  if (untold.length > FACTS_MAX) {
    const i = untold.findIndex(y => y.verb !== 'interrupt')
    if (i >= 0) untold.splice(i, 1)
  }
}

function heard(r: Reply | 'malformed' | undefined): Reply | undefined {
  return r === 'malformed' ? undefined : r
}

/** The exit code of a call whose arguments the helper refuses (args.pm `main`): nothing was done. */
const USAGE = 64

async function ask(d: Deps, sid: string, verb: Verb, args: Record<string, unknown>): Promise<Reply | 'malformed' | undefined> {
  const s = d.state
  // By its process other loads tell whether this one still runs.
  await ensureIdent(d, sid)
  const p = await d.paths()
  if (!p) return undefined
  const now = Math.max(0, Math.round(await d.now()))
  s.born ??= now
  const json = JSON.stringify({ ...whoAmI(s), now, max: sends(d) ? d.cfg.max_auto_continues_per_hour : 0, rnd: randomHex(8), ...args })
  const r = await call(d, ['auto', verb, '--sid', sid, '--dir', p.watch, '--json', json])
  if (r.exitCode === USAGE) {
    void log(d, sid, 'helper_missing', { stage: 'auto', error_class: failClass(r) }).catch(() => undefined)
    return 'malformed'
  }
  let reply: Reply | undefined
  try {
    const j = r.ok ? (JSON.parse(r.stdout.trim()) as Reply) : undefined
    const rec = j === undefined ? undefined : parse(JSON.stringify(j.rec))
    if (j !== undefined && typeof j.r === 'string' && rec !== undefined) reply = { ...j, rec }
  } catch {
    reply = undefined
  }
  if (reply === undefined) {
    // Its row is one more call that may hang: a person's prompt may wait for this one, not for that.
    void helperMissing(d, sid, 'auto').catch(() => undefined)
    return undefined
  }
  if (s.auto.sid !== sid) return reply
  await took(d, sid, reply.rec)
  if (reply.digest?.startsWith('d-') === true) s.auto.block = reply.digest.slice(2)
  if (reply.in !== undefined || reply.halted !== undefined || reply.lifted !== undefined || reply.r === 'paused' || reply.r === 'spent') await rows(d, sid, reply, now)
  return reply
}

/** What a step found out, for the log: submits that went in under a load that is gone, and a pause (`pauseRows`). */
async function rows(d: Deps, sid: string, r: Reply, now: number): Promise<void> {
  for (const x of r.in ?? []) {
    if (x.kind === 'continue' || x.kind === 'resume') await log(d, sid, 'continue', { result: 'submitted', continues_last_hour: inHour(r.rec, now), ...(x.after !== null ? { after: x.after } : {}), op: x.id })
  }
  await pauseRows(d, sid, r, now)
}

/** What waits, for whom and until when: the timer goes by it. */
function waits(rec: Rec): string {
  return rec.op === null ? '' : `${rec.op.id} ${rec.op.state} ${rec.op.due} ${rec.actor?.load ?? ''}`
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
