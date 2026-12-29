// The plugin more than once on one session: a small engine for tests that need two Claude Code
// processes (or a reload) and every order of their calls. The kit runs one load of the plugin; here
// `register` is called for each load with an engine of this file's own. Every `$` call is a promise
// that `step` settles, one at a time, in call order or as `pick` says, so a test (two-loads.test.ts)
// can stop between any two of them, and a drawn order (random-loads.test.ts) meets them all.
// The files and the helper are one World's; the clock is `t`. What the plugin must never do is
// checked at the moment it does it (`broken`).
import { expect, test } from 'claude-code/testing'
import { register } from '../../hooks/register'
import type { Op, Rec } from '../../hooks/lib/record'
import { BRAND } from './_gen/brand.gen'
import { HOME, KEPT, SID_A, T0, WATCH, World, markerNonce } from './harness.test'

export const MIN = 60000
export const HOUR = 60 * MIN
export const PUBLISHED = HOME + '/.claude/handoffs/r/LAB-42/2026-10-21_14-09-00_5e55a001_handoff.md'
export const RECEIPT = 'Wrote handoff to: ' + PUBLISHED
/** What the nudge asks a turn to close on, with work left. */
export const BLOCK = 'Checkpoint: clean · Step 1: run `bin/test`'
/** Its other fields; and whether an answer has that block, whatever stands behind it. */
export const FIELDS = '\nDirty in /w/repo: none\nIn flight: nothing listed\nSaved: none\nQuestions: none'
export const onBlock = (answer: string): boolean => answer.includes(BLOCK)
export const WORK = 'Status: working\nStep 1: `bin/test`\nGate: none\n## Next steps\n1. run `bin/test` · todo\n'

type E = Record<string, unknown>
type Next = (e: E) => Promise<E>
type Handler = ($: unknown, e: E, next: Next) => Promise<E>
/** `over`: what a person had open in another process, long enough for the record to know, when it said yes. */
type Allowed = { id: string; kind: string; sid: string; seq: number; day: boolean; of: string | null; over: string[] }

/** One load of the plugin in a process. */
export type Load = {
  p: Proc
  dead: boolean
  gone: Promise<void>
  end: () => void
  hooks: Map<string, { run: Handler; rescue: Handler | undefined }>
  /** The last yes the record gave it, until it submits; when it last heard of the record, by session. */
  allowed: Allowed | undefined
  heard: Map<string, number>
  /** The sessions it opened in the record: from the answer it knows what an earlier load had open there. */
  opened: Set<string>
}
/** `at`: its place among the events; `begun`: the plugin was told of its start; `started`: its hooks are done; `theirs`: a person's prompt opened it or went into it; `joined`: a message of theirs came while it ran; `bare`: a person's prompt or one of the plugin's opened it, and it made no tool call yet (that the plugin here knows of); `unheard`: a reload came before the record had it; `cut`: the record was cut while it ran. */
type Turn = { id: string; at: number; text: string; own: boolean; begun: boolean; started: boolean; theirs: boolean; joined?: boolean; bare: boolean; unheard?: boolean; cut?: boolean }
/** One Claude Code process: its session, its prompt box, its turn. */
export type Proc = {
  name: string
  pid: number
  sid: string
  load: Load
  /** What Claude Code itself does for a load: it goes on when that one is gone. */
  core: Load
  /** `/clear` is typed and its session.end has not come: a prompt sent now lands in the next conversation. */
  leaving: boolean
  /** A menu no plugin is told of (`/config`): a prompt waits in Claude Code until it closes. */
  menu: { closed: Promise<void>; close: () => void } | undefined
  /** The running compaction: what a person types meanwhile comes after it. */
  compacting: Promise<unknown> | undefined
  alive: boolean
  draft: string
  /** The session's own question or permission dialog is open in its turn: what answers it. */
  asks: ((answered: boolean) => void) | undefined
  /** What a person has open here that the plugin had the time to tell (`open`, `look`); the verbs the helper did not answer last. */
  known: Set<string>
  deaf: Set<string>
  /** The record was cut (at this event), and the plugin here has not read the new one yet. */
  blind: number | undefined
  tokens: number
  turn: Turn | undefined
  /** Prompts that wait for the running turn's end. */
  queue: { text: string; own: boolean; theirs: boolean; started: () => void }[]
  /** Agents with an open permission dialog: what answers it. */
  dialogs: Map<string, () => void>
  agents: Set<string>
  /** Dialogs no load here can know of: a reload came before the record had them. */
  unseen: Set<string>
  /** Turns and compactions, one after another. */
  line: Promise<unknown>
  /** The last turn's start (its hooks done) and end; whether it was a handoff turn of the plugin's. */
  turnStart: number
  turnEnd: number
  wrote: boolean
  /** The main turn's tool calls: Claude Code ends no turn (but with Esc) before their hooks are done. */
  tools: Promise<unknown>
  /** The plugin here knows that no continue follows the last turn (but for a handoff turn of its own after it): a message joined it, or it was a person's with no tool call, or Esc ended it, and it had no checkpoint with work; or a prompt of the plugin's opened it and it made no tool call. */
  led: boolean
  /** After a reload the plugin here takes the running turn for one that the person led: the record had not heard of that one's end. */
  taken?: boolean
}
type Call = { load: Load; name: string; go: () => void }
type Timer = { load: Load; at: number; fn: () => void; on: boolean }
/** `at`: when Claude Code took it (Infinity before that, -Infinity: never); `seq`: when it was in the conversation; */
export type Send = { at: number; seq: number; p: Proc; sid: string; text: string; id: string; kind: string; day: boolean }
/** `moot`: the process was left, but it did not act for the session: nothing of the work ended with it (or it has no name in the record yet); `first`: it counts from the plugin's first event there; `cut`: the record had it, and was cut. */
type Act = { p: Proc; sid: string; how: string; at: number; seq: number; told: number | undefined; moot?: boolean; first?: true; cut?: true }

export class Sim {
  readonly w = new World()
  t = T0
  /** Rises with every settled call and every event. */
  seq = 0
  calls: Call[] = []
  timers: Timer[] = []
  procs: Proc[] = []
  sends: Send[] = []
  compacts: { at: number; p: Proc; sid: string; nonce: string }[] = []
  acts: Act[] = []
  /** What the plugin did against a rule, and sends in the gap the record cannot close. */
  broken: string[] = []
  gaps = 0
  /** The record's steps, for a failure's trace. */
  steps: string[] = []
  /** The work an operation belongs to: what a person did here after `end`, or in another process after `start`, is over it. */
  born = new Map<string, { p: Proc; start: number; end: number }>()
  /** When a person's message last ended a pause: the hour's count starts again there. */
  floor = new Map<string, number>()
  /** Work a compaction stopped, by session, until something goes on with it. */
  owed = new Map<string, { nonce: string; rows: number }>()
  /** The texts of a person's prompts that the plugin where they wait was told of: it knows their turns by them. */
  private typed = new Set<string>()
  /** The operations that came of a turn that none follows (`Proc.led`). */
  private against = new Set<string>()
  /** When an operation last asked for its place. */
  private reserved = new Map<string, number>()
  /** The work a load found to have nothing left: its row comes next. */
  private over = new Map<Load, { sid: string; rows: number }>()
  /** The last step of the record for a person's act, by session. */
  private acted = new Map<string, number>()
  /** Which of the calls under way settles next; those in `held` wait. */
  pick: (calls: Call[]) => Call | undefined = calls => calls[0]
  held = new Set<Call>()
  /** Called before a call settles and when a submit or a compaction is asked for. */
  at: ((load: Load, name: string) => void) | undefined
  /** The plugin's own submit runs its own `prompt.submit` hook. */
  ownHook = false
  options: Record<string, unknown> = {}
  /** The user's settings, as `$.settings.read({ key })` answers. */
  settings: Record<string, unknown> = {}
  refuse: (text: string) => boolean = () => false
  /** A submit ends in an error of Claude Code. */
  breaks: () => boolean = () => false
  /** Every submit asked for; the call settled last. */
  submits = 0
  lastCall = ''
  readFails = false
  /** The verbs of the record's helper that give no answer now: `none`, the step is not made; `mute`, it is; `malformed`: refused by its usage. */
  fails: (verb: string, load: Load) => 'none' | 'mute' | 'malformed' | undefined = () => undefined
  private turns = 0

  constructor() {
    this.w.clock = { now: () => this.t } as never
    this.w.resumeHere = WORK
  }

  // ---- the engine under a load

  private ask<T>(load: Load, name: string, work: () => T | Promise<T>): Promise<T> {
    if (load.dead) return new Promise(() => undefined)
    return new Promise((resolve, reject) => {
      this.calls.push({
        load, name,
        go: () => {
          try {
            resolve(work())
          } catch (err) {
            reject(err)
          }
        },
      })
    })
  }

  /** What Claude Code answers a load: nothing more once that is gone. */
  private hears<T>(load: Load, work: Promise<T>): Promise<T> {
    return new Promise((resolve, reject) => {
      work.then(x => { if (!load.dead) resolve(x) }, (err: unknown) => { if (!load.dead) reject(err) })
    })
  }

  /** The helper: its effect, then its answer, each at a moment of its own. */
  private helper(load: Load, argv: string[], init: { env?: Record<string, string>; stdin?: string } | undefined): Promise<unknown> {
    const p = load.p
    const name = ['helper', argv[1], ...(argv[1] === 'auto' ? [argv[2]] : [])].join(' ')
    return this.ask(load, name, () => {
      const flag = (k: string): string => argv[argv.indexOf(k) + 1] ?? ''
      const auto = argv[1] === 'auto' ? (JSON.parse(flag('--json')) as { id?: string; kind?: string; at?: number; pid?: string }) : undefined
      for (const id of [auto?.id, argv[1] === 'handoff-turn' ? flag('--ht') : undefined]) if (id !== undefined) this.first(id, p, p.turnStart, p.turnEnd)
      const fails = auto === undefined ? undefined : this.fails(argv[2] ?? '', load)
      const real = fails === 'none' || fails === 'malformed' ? undefined : this.w.helper(argv, init?.env ?? {}, init?.stdin)
      // (An answer given in another process goes on with the work by itself, also when nobody hears that it did.)
      if (fails === 'mute' && real !== undefined && real !== 'reject' && real.stdout.includes('"r":"took"')) this.owed.delete(flag('--sid'))
      const r = real === undefined || fails === 'mute' ? { exitCode: fails === 'malformed' ? 64 : 1, stdout: '' } : real
      // The plugin asks for nothing the real command refuses.
      if (auto !== undefined && fails !== 'malformed' && r !== 'reject' && r.exitCode === 64) this.fail(`${p.name} called auto ${argv[2]} with arguments it refuses: ${flag('--json')}`)
      if (auto !== undefined) p.deaf[r === 'reject' || r.exitCode !== 0 ? 'add' : 'delete'](argv[2] ?? '')
      const seq = this.seq
      let allowed: Allowed | undefined
      if (auto !== undefined && r !== 'reject' && r.exitCode === 0) {
        const j = JSON.parse(r.stdout) as { r: string; rec: Rec; lost?: number }
        const sid = flag('--sid')
        const { load: _l, pid: _p, start: _s, born: _b, now: _n, max: _m, rnd: _r, ...own } = auto as E
        this.steps.push(`${this.t} ${seq} ${p.name} ${sid === SID_A ? '' : 'other '}${argv[2]} ${JSON.stringify(own)} -> ${j.r} gen ${j.rec.gen} op ${j.rec.op?.id ?? '-'} ${j.rec.op?.state ?? ''} acts ${j.rec.actor?.pid ?? '-'} open ${JSON.stringify(j.rec.procs.map(x => [x.pid, x.turn, x.draft, ...x.dialogs]))}`)
        // (After a cut record one continue comes, whatever the turn before it was.)
        if (j.rec.op) this.first(j.rec.op.id, p, seq, seq, j.rec.noted > 0 || j.lost === 1)
        if (argv[2] === 'interrupt' && j.r !== 'other') {
          this.owed.delete(sid)
          this.acted.set(sid, seq)
        }
        if (argv[2] === 'interrupt' && j.r !== 'other') for (const a of this.acts) if (a.p === p && a.sid === sid && a.at <= (auto.at ?? 0)) a.told ??= seq
        if (argv[2] === 'interrupt' && j.r === 'other') for (const a of this.acts) if (a.p === p && a.sid === sid && a.told === undefined && (a.how === 'exit' || a.how.startsWith('/'))) a.moot = true
        const how = argv[2] === 'open' && !['mine', 'other'].includes(j.r) ? 'opening' : j.r === 'took' ? 'answer' : undefined
        if (how !== undefined) for (const a of this.acts) {
          if (a.p !== p || a.sid !== sid || a.how !== how || a.told !== undefined) continue
          a.told = seq
          // A running process that a `/clear` or `/resume` brought to the session opens it with its first event there.
          if (a.first) a.seq = Math.max(a.seq, ...this.acts.filter(z => z !== a && z.at <= (auto.at ?? 0)).map(z => z.seq + 0.5))
        }
        // The helper never answered this process, so it has no name in the record yet: what it does counts for nobody.
        if (auto.pid === '') for (const a of this.acts) if (a.p === p && a.told === seq) a.moot = true
        // An answer given in another process goes on with the work by itself.
        if (how === 'answer') this.owed.delete(sid)
        if (j.r === 'old') this.owed.delete(sid)
        if (argv[2] === 'lift' && j.r === 'ok') this.floor.set(sid, this.t)
        if (argv[2] === 'settle' && j.r === 'ok') this.over.set(load, { sid, rows: this.w.rows.length })
        if (argv[2] === 'reserve' || (argv[2] === 'authorise' && auto.kind === 'handoff')) this.reserved.set(auto.id ?? '', seq)
        if (argv[2] === 'authorise' && j.r === 'ok') {
          const op = j.rec.op?.id === auto.id ? j.rec.op : undefined
          allowed = { id: auto.id ?? '', kind: auto.kind ?? '', sid, seq, day: op?.kind === 'resume' || op?.retry === 1, of: op?.of ?? null, over: this.elsewhere(p, sid) }
        }
      }
      return this.ask(load, name + ' answer', () => {
        if (r === 'reject') throw new Error('cannot start')
        if (allowed) load.allowed = allowed
        if (auto !== undefined && r.exitCode === 0) this.hears_(load, flag('--sid'), seq)
        if (argv[2] === 'open' && r.exitCode === 0) load.opened.add(flag('--sid'))
        let stdout = r.stdout
        if (argv[1] === 'ident') stdout = JSON.stringify({ ...(JSON.parse(stdout) as E), pid: p.pid, pid_lstart: 'start of ' + String(p.pid) }) + '\n'
        return { exitCode: r.exitCode, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false }
      })
    })
  }

  private hears_(load: Load, sid: string, seq: number): void {
    load.heard.set(sid, seq)
    if (sid === load.p.sid && seq > (load.p.blind ?? -1)) load.p.blind = undefined
  }

  private first(id: string, p: Proc, start: number, end: number, noted = this.rec(p.sid).noted > 0): void {
    if (this.born.has(id)) return
    this.born.set(id, { p, start, end })
    if (p.led && !noted) this.against.add(id)
  }

  private engine(load: Load): unknown {
    const p = load.p
    const w = this.w
    const ask = <T>(name: string, work: () => T | Promise<T>): Promise<T> => this.ask(load, name, work)
    const no = (why: string) => (): never => {
      throw new Error(why)
    }
    return {
      plugin: { name: BRAND.name, root: '/plug' },
      session: {
        id: () => ask('session.id', () => p.sid),
        cwd: () => ask('session.cwd', () => '/w/repo'),
        usage: () => ask('session.usage', () => ({ startedAt: T0, rateLimits: w.rateLimits, context: { tokens: p.tokens, window: 1000000 } })),
        version: () => ask('session.version', () => ({ version: '2.1.306' })),
        model: () => ask('session.model', () => 'claude-test-model'),
        surfaces: () => ask('session.surfaces', () => ['terminal']),
        messages: () => ask('session.messages', () => [{ role: p.turn ? 'user' : 'assistant', text: '', toolUses: [] }]),
        compact: (e: E) => this.compact(load, String(e.instructions ?? '')),
      },
      env: { get: (k: string) => ask('env', () => (k === 'HOME' ? HOME : undefined)) },
      settings: { read: (e: E) => ask('settings', () => ('key' in e ? this.settings[String(e.key)] : {})) },
      agent: { list: () => ask('agent.list', () => [...p.agents].map(id => ({ id, status: 'running', type: 'x', description: 'x' }))) },
      command: { run: () => ask('command.run', () => ({})) },
      model: { fork: () => ask('fork', no('no fork')) },
      turn: { abort: () => ask('turn.abort', () => undefined) },
      prompt: {
        read: () => ask('prompt.read', () => ({ text: p.draft, cursor: 0 })),
        submit: (e: E) => this.submit(load, String(e.text)),
      },
      ui: { invalidate: () => undefined, toast: (t: string) => void w.toasts.push(t), log: (t: string) => void w.uiLogs.push(t) },
      process: { run: (argv: string[], init?: { env?: Record<string, string>; stdin?: string }) => this.helper(load, [...argv], init) },
      fs: {
        read: (f: string) => ask('fs.read', () => {
          const auto = /\/([^/]+)\/auto\.json$/.exec(f)
          if (auto && this.readFails) throw new Error('unreadable')
          const t = w.files.get(f)
          // (A cut one says nothing.)
          if (auto && t?.trimEnd().endsWith('}')) this.hears_(load, auto[1] ?? '', this.seq)
          if (t === undefined) throw new Error('missing')
          return t
        }),
        write: (f: string, t: string) => ask('fs.write', () => void w.files.set(f, t)),
        exists: (f: string) => ask('fs.exists', () => w.files.has(f)),
        stat: () => ask('fs.stat', no('missing')),
      },
      store: {
        get: (k: string) => ask('store.get', () => w.storeGet(k)),
        set: (k: string, v: unknown) => ask('store.set', () => w.storeSet(k, v)),
        delete: (k: string) => ask('store.delete', () => w.storeSet(k, undefined)),
      },
      clock: {
        now: () => ask('clock.now', () => this.t),
        after: (ms: number, fn: () => void) => {
          const x: Timer = { load, at: this.t + ms, fn, on: !load.dead }
          this.timers.push(x)
          return { cancel: () => { x.on = false } }
        },
      },
    }
  }

  private bare(p: Proc): Load {
    let end = (): void => undefined
    const gone = new Promise<void>(r => { end = r })
    return { p, dead: false, gone, end, hooks: new Map(), allowed: undefined, heard: new Map(), opened: new Set() }
  }

  private newLoad(p: Proc): Load {
    const load = this.bare(p)
    const on = (ev: string, ...rest: unknown[]) => {
      const x = { run: rest[rest.length - 1] as Handler, rescue: undefined as Handler | undefined }
      load.hooks.set(ev, x)
      return { catch: (h: Handler) => { x.rescue = h } }
    }
    register(on as never, this.options as never)
    p.load = load
    return load
  }

  /** The event runs the load's hook over `bottom`; a load that ends in it leaves the rest to `bottom`. */
  private async raise(p: Proc, ev: string, e: E, bottom: (e: E) => E | Promise<E>): Promise<E> {
    const load = p.load
    const h = load.hooks.get(ev)
    if (!h || load.dead) return bottom(e)
    this.seq++
    let got: Promise<E> | undefined
    const next: Next = x => (got ??= Promise.resolve(bottom(x)))
    const $ = this.engine(load)
    const run = h.run($, e, next).catch((err: unknown) => {
      this.broken.push(`${ev}: the hook failed: ${String(err)}`)
      return h.rescue ? h.rescue($, e, next) : next(e)
    })
    return Promise.race([run, load.gone.then(() => next(e))])
  }

  // ---- what the plugin asks for, checked at that moment

  private fail(what: string): void {
    this.broken.push(`${what} (at ${Math.round((this.t - T0) / 1000)} s, step ${this.seq})`)
  }

  private async submit(load: Load, text: string): Promise<E> {
    const p = load.p
    if (load.dead) return new Promise(() => undefined)
    this.seq++
    this.at?.(load, 'submit')
    this.submits++
    const a = load.allowed
    load.allowed = undefined
    const what = `${p.name} sent ${a?.id ?? 'a prompt'} (${a?.kind ?? '?'})`
    const send: Send = { at: Infinity, seq: Infinity, p, sid: a?.sid ?? p.sid, text, id: a?.id ?? '', kind: a?.kind ?? '', day: a?.day ?? false }
    if (p.leaving) this.fail(what + ' while the conversation was being left')
    if (!a) this.fail(what + ' without a yes of the record')
    else {
      if (a.sid !== p.sid) this.fail(what + ' into another conversation')
      if (this.sends.some(x => x.id === a.id)) this.fail(what + ' twice')
      this.person(p, a.sid, a.id, a.seq, what)
      if (this.sends.some(x => x.id === a.of && x.seq < (this.reserved.get(a.id) ?? 0))) this.fail(what + ' though its first try had gone out')
      // Claude Code still holds one, and may take both in: whatever this one is called, it is a second.
      const held = this.sends.find(x => x.at === Infinity && x.p.alive && x.sid === a.sid && !this.taken(x))
      if (held) this.fail(`${what} while ${held.p.name} still held ${held.id}`)
      for (const x of a.over) this.fail(`${what} over ${x}`)
      if (this.against.has(a.id) && (a.kind === 'continue' || a.kind === 'resume')) this.fail(what + ' though none follows the turn before it')
      this.sends.push(send)
      const same = this.sends.filter(x => x.sid === a.sid && x.kind !== 'handoff')
      const max = (this.options.max_auto_continues_per_hour as number | undefined) ?? 6
      if (same.filter(x => !(this.t - x.at >= HOUR) && x.at > (this.floor.get(a.sid) ?? 0)).length > max) this.fail(what + ' over the hour\'s cap')
      if (same.filter(x => !(this.t - x.at >= 24 * HOUR) && x.day).length > 3) this.fail(what + ' over the day\'s resumes')
      if (a.kind !== 'digest') this.owed.delete(a.sid)
    }
    if (p.draft !== '') this.fail(what + ' over a draft')
    if (p.asks) this.fail(what + ' over the session\'s own dialog')
    if ([...p.dialogs.keys()].some(x => !p.unseen.has(x))) this.fail(what + ' over an open dialog')
    if (p.turn?.begun && !p.turn.unheard) this.fail(what + ' into a running turn')
    // Whether Claude Code has it nobody can tell: it may come any time while the process lives.
    if (this.breaks()) throw new Error('the engine failed')
    return this.hears(load, this.deliver(p, text, send))
  }

  private async deliver(p: Proc, text: string, send: Send): Promise<E> {
    while (p.menu) await p.menu.closed
    const r = (await this.ask(p.core, 'prompt.submit', () => {
      // A refused prompt never was in the conversation: it counts toward nothing.
      const no = this.refuse(text)
      send.at = no ? -Infinity : this.t
      if (no) return { drop: 'refused' }
      if (!this.ownHook) return { text }
      return this.raise(p, 'prompt.submit', { text, origin: { kind: 'plugin', name: BRAND.name }, ...(p.turn ? { turnId: p.turn.id } : {}) }, e => e)
    })) as E
    if (r.drop !== undefined) return r
    send.seq = this.seq
    this.w.transcript += text + '\n'
    this.w.saidAt.set(send.id, send.at)
    await this.enter(p, text, true)
    return { text }
  }

  /** What a person has open in a process: a turn of theirs, a draft, a dialog. */
  private open_(p: Proc): string[] {
    return [...(p.turn?.begun && p.turn.theirs ? [`turn ${p.turn.id}`] : []), ...(p.draft !== '' ? ['draft'] : []), ...(p.asks ? ['dialog'] : []), ...[...p.dialogs.keys()].filter(x => !p.unseen.has(x)).map(x => `dialog ${x}`)]
  }

  /** The plugin in `p` has nothing under way: the record knows what is open there, unless the helper did not answer, or this load has not opened the session in it yet (it asks once a minute). */
  private look(): void {
    for (const p of this.procs) {
      if (!p.alive) continue
      const now = this.open_(p)
      if (p.blind === undefined && p.load.opened.has(p.sid) && p.deaf.size === 0 && !this.w.helperDown && !this.calls.some(c => c.load === p.load)) p.known = new Set(now)
      else for (const x of p.known) if (!now.includes(x)) p.known.delete(x)
    }
  }

  private elsewhere(p: Proc, sid: string): string[] {
    return this.procs.filter(q => q !== p && q.alive && q.sid === sid && !q.leaving).flatMap(q => this.open_(q).filter(x => q.known.has(x)).map(x => `${q.name}'s ${x}`))
  }

  /** A person's Esc or message cannot take it back, but nothing more is due for it. */
  private taken(x: Send): boolean {
    return this.acts.some(a => a.sid === x.sid && a.told !== undefined && a.seq > (this.reserved.get(x.id) ?? 0) && ['message', 'Esc'].includes(a.how))
  }

  /** A person acted after this work began: here at once, in another process once the record knew it before its yes. */
  private person(p: Proc, sid: string, id: string, yes: number, what: string): void {
    const { p: from, start, end } = this.born.get(id) ?? { p, start: 0, end: 0 }
    const leaves = (x: Act): boolean => x.how === 'exit' || x.how.startsWith('/')
    const brings = (x: Act): boolean => ['opening', 'answer'].includes(x.how)
    for (const x of this.acts) {
      // What they did last, and where (here, or where this work began), counts; but opening the session does not undo a message or Esc. (Of two
      // openings at once, the one the record heard of last.)
      if (x.sid !== sid || (x.p !== p && this.acts.some(y => (y.p === p || (y.p === from && y.how !== 'opening')) && y.sid === sid && y.seq > start && (y.seq > x.seq ? brings(x) || y.how !== 'opening' : x.how === 'opening' && y.how === 'opening' && (y.told ?? 0) > (x.told ?? Infinity))))) continue
      // What another process left with is over; an act here that the record heard of after that is not.
      const left = this.acts.find(z => z.p === x.p && z.sid === sid && leaves(z) && z.seq >= x.seq)
      if (x.moot || (x.cut && (x.p !== p || x.how === 'opening')) || (x.p !== p && from === p && leaves(x))) continue
      if (x.p !== p && left && this.acts.some(y => y.p === p && y.sid === sid && y.how !== 'opening' && (y.told ?? 0) > (left.told ?? Infinity))) continue
      // Opening the session and an answer in this process only bring the work here.
      if (x.p === p && brings(x)) continue
      if (x.p === p ? x.seq > end : x.told !== undefined && x.seq > (x.p === from ? end : start) && x.told < yes) this.fail(`${what} after ${x.p.name}'s ${x.how}`)
      else if (x.p !== p && x.seq > start) this.gaps++
    }
  }

  private async compact(load: Load, text: string): Promise<E> {
    const p = load.p
    if (load.dead) return new Promise(() => undefined)
    this.seq++
    this.at?.(load, 'compact')
    const nonce = markerNonce(this.w, text) ?? ''
    const sid = p.sid
    const what = `${p.name} compacted with ${nonce}`
    if (p.leaving) this.fail(what + ' while the conversation was being left')
    if (!this.w.files.has(`${WATCH}/${sid}/dispatch/${nonce}.json`)) this.fail(what + ' made for another conversation')
    this.first(nonce, p, p.turnStart, p.turnEnd)
    this.person(p, sid, nonce, load.heard.get(sid) ?? 0, what)
    if (p.turn) {
      return this.ask(load, 'session.compact', () => {
        throw new Error('a turn is running')
      })
    }
    this.compacts.push({ at: this.t, p, sid, nonce })
    const start = this.seq
    const done: Promise<E> = this.ask(p.core, 'session.compact', () => {
      if (this.w.compactMode === 'reject') throw new Error('compaction failed')
      const before = p.tokens
      p.tokens = 40000
      // With no helper nothing can be written down (a reload then loses what this load alone knows).
      if (!p.led && !this.w.helperDown && p.deaf.size === 0 && (this.acted.get(sid) ?? 0) < start) this.owed.set(sid, { nonce, rows: this.w.rows.length })
      return { messages: this.w.summaryMessages(text), tokensBefore: before, tokensAfter: 40000 }
    // The helper's own hook runs before the call is answered, whatever became of the load that made it.
    }).then(r => this.ask(p.core, 'hook PostCompact', () => {
      if (!this.w.helperDown) this.w.postCompact(sid, nonce, this.t)
      return r
    }))
    this.compacting(p, () => Promise.race([done.catch(() => undefined), p.core.gone]))
    return this.hears(load, done)
  }

  /** A compaction in its place among the turns. */
  private compacting(p: Proc, job: () => Promise<unknown>): void {
    const run = this.inLine(p, job)
    p.compacting = run
    void run.then(() => { if (p.compacting === run) p.compacting = undefined })
  }

  private inLine(p: Proc, job: () => Promise<unknown>): Promise<unknown> {
    p.line = p.line.then(job)
    return p.line
  }

  /** A prompt enters: its turn starts now, or after the running one. */
  private enter(p: Proc, text: string, own: boolean, theirs = false): Promise<void> {
    return new Promise(started => {
      if (p.turn) p.queue.push({ text, own, theirs, started })
      else this.begin(p, text, own, started, theirs)
    })
  }

  private begin(p: Proc, text: string, own: boolean, started: () => void, theirs = false): void {
    const turn: Turn = { id: 't' + String(++this.turns), at: this.seq, text, own, begun: false, started: false, theirs, bare: own || this.typed.has(text) }
    p.turn = turn
    void this.inLine(p, async () => {
      if (!p.alive || p.turn !== turn) return started()
      this.owed.delete(p.sid)
      turn.begun = true
      if (!turn.own || turn.text.includes('Continue from Step 1')) p.led = p.taken = false
      await this.raise(p, 'turn.start', { text, turnId: turn.id }, e => e)
      p.turnStart = ++this.seq
      await this.raise(p, 'prompt.context', { blocks: [] }, e => e)
      turn.started = true
      started()
    })
  }

  // ---- what happens to a process

  open(name: string, sid = SID_A, pid = 1000 + this.procs.length): Proc {
    const p = {
      name, pid, sid, alive: true, draft: '', tokens: 100000, turn: undefined, queue: [], dialogs: new Map(), agents: new Set(), unseen: new Set(),
      line: Promise.resolve(), turnStart: ++this.seq, turnEnd: this.seq, leaving: false, menu: undefined, compacting: undefined,
      asks: undefined, known: new Set(), deaf: new Set(), blind: undefined, wrote: false, led: false, tools: Promise.resolve(),
    } as unknown as Proc
    p.core = this.bare(p)
    this.procs.push(p)
    this.newLoad(p)
    this.acts.push({ p, sid, how: 'opening', at: this.t, seq: this.seq, told: undefined })
    this.begins(p)
    return p
  }

  private begins(p: Proc): void {
    void this.raise(p, 'session.start', { cwd: '/w', surface: 'terminal', isInteractive: true }, e => e)
  }

  /** The plugin reloads in the running process: nothing of the old load goes on. */
  reload(p: Proc): void {
    const told = this.rec(p.sid).procs.filter(x => x.pid === String(p.pid))
    // An act the record had not heard of goes with the load.
    if (this.acts.some(x => x.p === p && x.how === 'Esc' && x.told === undefined)) p.led = false
    this.acts = this.acts.filter(x => x.p !== p || x.told !== undefined || x.how === 'opening')
    // A record that was cut since has forgotten this process: it takes the reload for an opening.
    if (!told.some(x => x.opened)) this.acts.push({ p, sid: p.sid, how: 'opening', at: this.t, seq: this.seq, told: undefined })
    // Nor does it know of a message in the running turn, or before it, that the record had not heard of.
    const rec = this.rec(p.sid)
    const mine = rec.actor?.pid === String(p.pid) && p.turn?.cut !== true
    if (p.turn) p.turn.joined = p.turn.joined === true && mine && this.acts.some(x => x.p === p && x.how === 'message' && x.seq > (p.turn?.at ?? 0) && x.told !== undefined)
    // Nor that a turn of theirs, or one that a message joined, has ended, when the helper gave no answer to that: the one that ends next is taken for it.
    p.taken = mine && p.deaf.size > 0 && (rec.turn?.led === 1 || (rec.turn !== null && rec.turn.kind !== 'other' && rec.turn.calls === null))
    // Nor whether that turn made a tool call, but for one that the record has; nor whose the prompts behind it are (no other process sends over their turns all the same).
    if (p.turn) p.turn.bare &&= mine && rec.turn?.id === p.turn.id && rec.turn.kind !== 'other'
    p.turnStart = this.seq
    for (const x of p.queue) this.typed.delete(x.text)
    for (const x of p.dialogs.keys()) if (!told.some(y => y.dialogs.includes(x))) p.unseen.add(x)
    // A turn that the record does not have as a person's is one of nobody's for the new load.
    if (p.turn && !told.some(y => y.turn === 1)) {
      p.turn.theirs = false
      const { actor, turn } = this.rec(p.sid)
      p.turn.unheard = turn === null || actor?.pid !== String(p.pid)
    }
    if (p.asks && !told.some(y => y.dialogs.includes('main'))) p.asks(false)
    this.drop(p.load)
    p.deaf.clear()
    this.newLoad(p)
    this.begins(p)
  }

  /** The process is gone with no word. */
  kill(p: Proc): void {
    p.alive = false
    this.w.deadPids.add(String(p.pid))
    this.drop(p.load)
    this.drop(p.core)
    // What it had not taken in yet never comes: it counts toward nothing.
    for (const x of this.sends) if (x.p === p && x.at === Infinity) x.at = -Infinity
  }

  private drop(load: Load): void {
    load.dead = true
    load.end()
    // Gone before its row, which says why nothing goes on.
    const over = this.over.get(load)
    if (over && !this.w.rows.slice(over.rows).some(r => r.ev === 'skip')) this.owed.delete(over.sid)
    this.calls = this.calls.filter(c => c.load !== load)
    for (const x of this.timers) if (x.load === load) x.on = false
  }

  private act(p: Proc, how: string): void {
    this.acts.push({ p, sid: p.sid, how, at: this.t, seq: ++this.seq, told: undefined })
    this.owed.delete(p.sid)
  }

  /**
   * A prompt of a person's (or, by `kind`, of a background task) enters; `dropped`: a hook beneath refuses it;
   * `joins`: the running turn takes it in, and none of its own follows.
   */
  async prompt(p: Proc, text: string, kind = 'composer', dropped = false, joins = false): Promise<void> {
    // Sent in the moment a conversation is left (or right before), it is told under the old one's id, but its turn runs in the next.
    const { sid, leaving } = p
    if (kind === 'composer') {
      this.act(p, 'message')
      p.draft = ''
      this.typed.add(text)
    }
    // Typed before the plugin heard of the turn's start, it is taken for one that opens its own.
    const into = p.turn?.begun ? p.turn : undefined
    if (p.turn && kind === 'composer') p.turn.joined = true
    const r = await this.raise(p, 'prompt.submit', { text, origin: { kind }, ...(p.turn ? { turnId: p.turn.id } : {}) }, e => (dropped ? { drop: 'refused' } : e))
    if (kind === 'composer' && r.drop === undefined && into && into === p.turn) into.theirs = true
    if (joins && into && into === p.turn) return
    if (r.drop === undefined && p.alive) await this.enter(p, text, false, kind === 'composer' && !leaving && !p.leaving && p.sid === sid)
  }

  /** The running turn ends; what waited behind it starts next. */
  async endTurn(p: Proc, answer = 'Done with that step.', tokens = p.tokens, reason: 'answer' | 'aborted' = 'answer'): Promise<void> {
    const turn = p.turn
    if (!turn) return
    p.asks?.(reason !== 'aborted')
    p.tokens = tokens
    p.turn = undefined
    p.wrote = turn.own && !turn.text.includes('Continue from Step 1')
    const led = (turn.joined === true || turn.bare || reason === 'aborted' || p.led) && !(reason === 'answer' && onBlock(answer) && !(turn.own && turn.bare && turn.joined !== true))
    const next = p.queue.shift()
    const { tools } = p
    const over = this.inLine(p, async () => {
      if (reason !== 'aborted') await Promise.race([tools, p.core.gone])
      if (reason === 'aborted') this.act(p, 'Esc')
      p.turnEnd = ++this.seq
      p.led = led || (p.taken === true && !(reason === 'answer' && onBlock(answer)))
      p.taken = false
      return this.raise(p, 'turn.complete', { answer, durationMs: 1000, isAborted: reason === 'aborted', turnId: turn.id, reason }, e => e)
    })
    if (next) this.begin(p, next.text, next.own, next.started, next.theirs)
    await over
  }

  /** A tool call of the main turn: a new request of the model's asks for it, or, while a dialog of the session's own is open, the same one beside it. */
  async tool(p: Proc): Promise<void> {
    if (p.turn) Object.assign(p.turn, { unheard: false, bare: false })
    if (!p.asks) this.request(p)
    const run = this.raise(p, 'tool.call', { tool: 'Bash', command: 'ls' }, () => ({ result: {} }))
    p.tools = Promise.all([p.tools, run])
    await run
  }

  /** A request to the model begins, of the main turn or of an agent: whatever it waited for before is over. */
  request(p: Proc, agentId?: string): void {
    const h = p.load.hooks.get('turn.step')
    if (!h || p.load.dead) return
    this.seq++
    const next = async function* (): AsyncGenerator<never, E> {
      return {}
    }
    const steps = h.run(this.engine(p.load), { turnId: p.turn?.id ?? 'of-agent', index: 1, ...(agentId !== undefined ? { agentId } : {}) }, next as never) as unknown as AsyncGenerator<unknown, E>
    void (async () => {
      while (!(await steps.next()).done);
    })().catch((err: unknown) => this.broken.push(`turn.step: the hook failed: ${String(err)}`))
  }

  /** The session's own question, or the permission it needs for a call, inside its turn; `p.asks` answers it. */
  ask_(p: Proc, what: 'question' | 'permission'): void {
    if (p.asks || !p.turn) return
    p.turn.bare = false
    const { load } = p
    const answered = new Promise<E>(r => {
      p.asks = yes => {
        p.asks = undefined
        // A permission is answered either way; after a reload the plugin takes a question that ran out of time for answered too.
        if (yes || what === 'permission' || p.load !== load) this.answers(p)
        r({ result: yes ? { answers: { q: 'yes' } } : {} })
        // The turn goes on with the answer.
        void this.rest().then(() => { if (p.turn && !p.asks) this.request(p) })
      }
    })
    void this.raise(p, 'tool.call', what === 'question' ? { tool: 'AskUserQuestion', questions: [{ question: 'Which one?' }] } : { tool: 'Bash', command: 'ls' }, () => answered)
    if (what === 'permission') void this.raise(p, 'classic.PermissionRequest', {}, () => ({}))
  }

  private answers(p: Proc): void {
    this.acts.push({ p, sid: p.sid, how: 'answer', at: this.t, seq: ++this.seq, told: undefined })
  }

  /** A person changes what is in the prompt box. */
  type(p: Proc, text: string): void {
    if (p.draft === text) return
    p.draft = text
    void this.raise(p, 'prompt.change', { text, cursor: text.length, origin: { kind: 'composer' } }, e => e)
  }

  /** Claude Code compacts the session by itself. */
  async native(p: Proc): Promise<void> {
    const before = p.tokens
    this.compacting(p, () => this.raise(p, 'session.compact', { trigger: 'auto', messages: [KEPT] }, e => {
      p.tokens = 40000
      return { messages: this.w.summaryMessages(String(e.instructions ?? '')), tokensBefore: before, tokensAfter: 40000 }
    }))
    await p.compacting
  }

  /** A person types a command; the plugin hears of it as it starts. */
  async command(p: Proc, command: string): Promise<void> {
    await this.raise(p, 'command.run', { command, args: '', origin: { kind: 'composer' }, presentation: { isFullscreen: false, columns: 80 } }, () => ({}))
  }

  /**
   * `/clear`, or another end the process outlives; then the conversation is `to`. Typed during a
   * compaction it runs after it. The conversation's end is told 0.3 s after the command, and until
   * then its id is still the old one, though a prompt already lands in the next.
   */
  async clear(p: Proc, to: string, reason = 'clear'): Promise<void> {
    while (p.compacting) await p.compacting
    if (!p.alive || p.leaving) return
    p.leaving = true
    // The command took the place of what was in the box.
    this.type(p, '')
    this.act(p, '/' + reason)
    p.asks?.(false)
    p.turn = undefined
    p.queue = []
    void this.command(p, reason)
    await new Promise<void>(fn => this.timers.push({ load: p.core, at: this.t + 300, fn, on: true }))
    // Its agents end with the conversation.
    for (const x of [...p.dialogs.keys()]) this.answer(p, x)
    await this.raise(p, 'session.end', { sessionId: p.sid, reason }, e => e)
    p.sid = to
    // (A turn that a message opened in that moment runs in the next conversation: it takes the work over there.)
    if (p.turn) this.owed.delete(to)
    p.known.clear()
    this.acts.push({ p, sid: to, how: 'opening', at: this.t, seq: ++this.seq, told: undefined, first: true })
    p.tokens = 20000
    p.leaving = false
  }

  /** `/config` opens; its `close` closes it. */
  menu(p: Proc): void {
    if (p.menu) return
    let close = (): void => undefined
    const closed = new Promise<void>(r => { close = r })
    p.menu = { closed, close: () => { p.menu = undefined; close() } }
  }

  async exit(p: Proc, reason = 'prompt_input_exit'): Promise<void> {
    if (reason !== 'other') this.act(p, 'exit')
    p.leaving = true
    await this.raise(p, 'session.end', { sessionId: p.sid, reason }, e => e)
    this.kill(p)
  }

  /** An agent asks for a permission; `answer` closes its dialog. */
  dialog(p: Proc, agent: string): void {
    if (p.leaving) return
    p.agents.add(agent)
    const answered = new Promise<E>(r => p.dialogs.set(agent, () => r({ result: {} })))
    void this.raise(p, 'tool.call', { tool: 'Bash', command: 'ls', agentId: agent }, () => answered)
    void this.raise(p, 'classic.PermissionRequest', { agent_id: agent }, () => ({}))
  }

  /** Another tool call of an agent's, beside the one its dialog is about. */
  async agentTool(p: Proc, agent: string): Promise<void> {
    await this.raise(p, 'tool.call', { tool: 'Bash', command: 'ls', agentId: agent }, () => ({ result: {} }))
  }

  answer(p: Proc, agent: string): void {
    if (p.dialogs.has(agent) && !p.leaving) this.answers(p)
    if (p.dialogs.has(agent)) {
      p.dialogs.get(agent)?.()
      this.request(p, agent)
    }
    p.dialogs.delete(agent)
    p.unseen.delete(agent)
    p.agents.delete(agent)
  }

  // ---- time

  /** Lets the plugin's own code run until it waits for the engine again. */
  async rest(): Promise<void> {
    for (let i = 0, n = this.calls.length; i < 40; i++) {
      await null
      if (this.calls.length !== n) [i, n] = [0, this.calls.length]
    }
  }

  /** Settles one call; false when none is under way. `rested`: nothing happened since the last one. */
  async step(rested = false): Promise<boolean> {
    if (!rested) await this.rest()
    const c = this.pick(this.calls.filter(x => !this.held.has(x)))
    if (!c) return false
    this.calls.splice(this.calls.indexOf(c), 1)
    this.seq++
    this.t++
    this.at?.(c.load, c.name)
    this.lastCall = c.name
    if (!c.load.dead) c.go()
    await this.rest()
    this.look()
    return true
  }

  async settle(): Promise<void> {
    for (let i = 0; await this.step(i > 0); i++) if (i > 20000) throw new Error('the calls do not end')
  }

  /** Settles the calls of one process; the others' stay under way. */
  async only(p: Proc): Promise<void> {
    const pick = this.pick
    this.pick = calls => calls.find(c => c.load.p === p)
    try {
      await this.settle()
    } finally {
      this.pick = pick
    }
  }

  /** What is under way now waits, while everything after it goes on. */
  hold(): void {
    for (const c of this.calls) this.held.add(c)
  }

  /** Settles calls until one of this name is next in the process: it has not been made yet. */
  async until(p: Proc, name: string): Promise<void> {
    for (let i = 0; i < 20000; i++) {
      await this.rest()
      const c = this.calls[0]
      if (c?.name === name && c.load.p === p) return
      if (!(await this.step())) break
    }
    throw new Error(`${p.name} never came to ${name}`)
  }

  /** The timers due by now run. */
  fire(): void {
    const due = this.timers.filter(x => x.on && x.at <= this.t).sort((a, b) => a.at - b.at)
    for (const x of due) {
      if (!x.on) continue
      x.on = false
      x.fn()
    }
    this.timers = this.timers.filter(x => x.on)
  }

  nextTimer(): number | undefined {
    const on = this.timers.filter(x => x.on).map(x => x.at)
    return on.length > 0 ? Math.min(...on) : undefined
  }

  /** The clock moves on, each timer at its time, every call settled before the next. */
  async advance(ms: number): Promise<void> {
    const end = this.t + ms
    await this.settle()
    for (;;) {
      const at = this.nextTimer()
      if (at === undefined || at > end) break
      this.t = Math.max(this.t, at)
      this.fire()
      await this.settle()
    }
    this.t = end
  }

  /** The record is cut short: nothing of what it held is known any more. */
  cut(sid: string): void {
    const path = `${WATCH}/${sid}/auto.json`
    const text = this.w.files.get(path)
    if (text === undefined) return
    this.w.files.set(path, text.slice(0, 20))
    this.owed.delete(sid)
    // A prompt that Claude Code may still hold is forgotten too: one more continue may come after the hour. And what a person did in which process.
    for (const x of this.sends) if (x.sid === sid && x.at === Infinity) x.at = -Infinity
    for (const x of this.acts) if (x.sid === sid && x.told !== undefined) x.cut = true
    for (const p of this.procs) {
      if (p.sid !== sid) continue
      p.blind = this.seq
      p.known.clear()
      if (p.turn) p.turn.cut = true
      // A load that has not opened the session in it yet (it just began) never learns what an earlier one had written there.
      if (p.load.opened.has(sid)) continue
      for (const x of p.dialogs.keys()) p.unseen.add(x)
      p.led = false
      if (p.turn) Object.assign(p.turn, { unheard: true, theirs: false, joined: false })
    }
  }

  /** Claude Code may hold a prompt of ours here, and will never say: what follows waits for a person. */
  stuck(sid: string): boolean {
    return this.sends.some(x => x.sid === sid && x.at === Infinity && x.p.alive)
  }

  // ---- reads

  rec(sid = SID_A): Rec {
    return this.w.auto(sid)
  }

  op(sid = SID_A): Op | null {
    return this.rec(sid).op
  }

  /** The continues, resumes and digests that went out. */
  conts(sid = SID_A): Send[] {
    return this.sends.filter(x => x.sid === sid && x.kind !== 'handoff')
  }
}

test('the engine of the two-load tests: one load, a planned compaction, one continue', async () => {
  const s = new Sim()
  s.options = { precompact_turn: 'false' }
  const a = s.open('A')
  await s.settle()
  void s.prompt(a, 'next step please')
  await s.settle()
  void s.tool(a)
  await s.settle()
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(5000)
  expect([s.compacts.length, s.conts().length, a.turn?.own, s.broken]).toEqual([1, 1, true, []])
})
