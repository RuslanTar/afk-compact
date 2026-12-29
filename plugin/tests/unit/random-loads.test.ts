// Drawn runs of two processes on one session (loads.test.ts): fixed seeds, a clock of the test's
// own, every call settled in a drawn order while people write (also into a running turn), press Esc, `/clear`,
// type a draft, open a menu, close, reopen, open the session once more elsewhere and reload, background results come, summaries fail and the helper stops
// answering.
// After every step `Sim.broken` says whether the plugin sent over a person, twice, over a cap or into
// another conversation. When the noise ends, no unfinished work may be left without a timer, unless
// the day's resumes are used up or a person is needed.
import { expect, test } from 'claude-code/testing'
import { SID_A, SID_B } from './harness.test'
import type { Proc } from './loads.test'
import { BLOCK, HOUR, MIN, PUBLISHED, RECEIPT, Sim, WORK } from './loads.test'

/** The runs, and the events of each. A hunt runs more of them from a stage copy. */
const FIRST = 1
const RUNS = 60
const EVENTS = 90
/** Runs in one test. */
const GROUP = 10

class Dice {
  constructor(private x: number) {}
  next(): number {
    // mulberry32
    this.x = (this.x + 0x6d2b79f5) | 0
    let t = Math.imul(this.x ^ (this.x >>> 15), 1 | this.x)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296
  }
  below(n: number): number {
    return Math.floor(this.next() * n)
  }
  pick<T>(xs: readonly T[]): T {
    return xs[this.below(xs.length)] as T
  }
}

const FINISHED = 'Status: finished\nStep 1: none\nGate: none\n## Next steps\n1. run `bin/test` · done\n'

/** One drawn event in process `p`; what it was, for a failure's trace. */
function event(s: Sim, d: Dice, p: Proc): string {
  const busy = p.turn !== undefined
  if (busy && p.turn?.started && d.below(3) > 0) {
    if (d.below(12) === 0) {
      void s.endTurn(p, '', p.tokens, 'aborted')
      return 'Esc'
    }
    if (d.below(4) === 0) {
      void s.tool(p)
      return 'tool'
    }
    if (d.below(10) === 0) {
      // The turn takes it in, or it waits for one of its own.
      const [kind, joins] = [d.pick(['composer', 'composer', 'task-notification']), d.below(3) > 0]
      void s.prompt(p, 'message ' + String(s.seq), kind, false, joins)
      return `${kind === 'composer' ? 'message' : 'result'} into the turn${joins ? '' : ', with one of its own after it'}`
    }
    if (p.asks && d.below(2) === 0) {
      const yes = d.below(4) > 0
      p.asks(yes)
      return yes ? 'answered its question' : 'its question timed out'
    }
    if (d.below(6) === 0) {
      const what = d.pick(['question', 'permission'] as const)
      s.ask_(p, what)
      return what
    }
    const handoff = p.turn.own && !p.turn.text.includes('Continue from Step 1')
    if (handoff && d.below(5) > 0) s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
    const tokens = d.pick([60000, 100000, 410000, 410000, 410000, 610000])
    const answer = d.below(p.turn.joined ? 2 : 6) === 0 ? 'Did a step.\n' + BLOCK : handoff ? RECEIPT : d.below(12) === 0 ? 'Shall I also update the docs?' : 'Did a step.'
    for (let i = d.below(6); i > 0; i--) void s.tool(p)
    void s.endTurn(p, answer, tokens)
    return `turn ends at ${tokens}${answer.includes(BLOCK) ? ' on the block' : ''}`
  }
  switch (d.below(30)) {
    case 0:
      void s.prompt(p, 'message ' + String(s.seq))
      return 'message'
    case 1:
      if (d.below(3) === 0) {
        void s.prompt(p, 'message ' + String(s.seq), 'composer', true)
        return 'message, refused'
      }
      return ''
    case 2:
    case 3:
    case 4:
    case 5:
      void s.prompt(p, 'result ' + String(s.seq), 'task-notification')
      return 'result'
    case 6:
      // (Nor does it hear under which id the next conversation has what is typed in that moment.)
      if (p.leaving) return ''
      s.type(p, 'half a thought')
      return 'draft'
    case 7:
    case 8:
      s.type(p, '')
      return 'no draft'
    case 9:
      // (An agent comes from a turn, so the plugin knows the session.)
      if (!p.dialogs.has('agent-1') && s.rec(p.sid).procs.some(x => x.pid === String(p.pid))) s.dialog(p, 'agent-1')
      return 'dialog'
    case 10:
    case 11:
      s.answer(p, 'agent-1')
      return 'answered'
    case 12:
      if (d.below(3) > 0) return ''
      void s.clear(p, p.sid === SID_A ? SID_B : SID_A, d.pick(['clear', 'resume']))
      return 'clear'
    case 13:
      // (In the 0.3 s of a `/clear` the new load would open the session that is being left.)
      if (p.leaving) return ''
      s.reload(p)
      return 'reload'
    case 14:
      s.w.helperDown = !s.w.helperDown && d.below(3) === 0
      if (s.w.helperDown) s.owed.clear()
      return `helper ${s.w.helperDown ? 'down' : 'up'}`
    case 15:
      s.readFails = !s.readFails && d.below(3) === 0
      return `reads ${s.readFails ? 'fail' : 'work'}`
    case 16:
      s.w.summaryMode = d.pick(['ok', 'ok', 'ok', 'unshaped'])
      return 'summaries ' + s.w.summaryMode
    case 17:
      s.w.compactMode = d.pick(['ok', 'ok', 'ok', 'reject'])
      return 'compactions ' + String(s.w.compactMode)
    case 18:
      s.w.resumeHere = d.pick([WORK, WORK, WORK, FINISHED])
      return s.w.resumeHere === WORK ? 'work left' : 'work finished'
    case 19: {
      const no = d.below(4) === 0
      s.refuse = () => no
      return no ? 'our prompts refused' : 'our prompts taken'
    }
    case 20:
      if (p.menu || d.below(2) === 0) {
        p.menu?.close()
        return 'menu closes'
      }
      s.menu(p)
      return 'menu opens'
    case 21:
      if (d.below(3) > 0) return ''
      void s.command(p, d.pick(['clear', 'resume']))
      return 'a command that leaves nothing'
    case 22:
    case 23: {
      const verb = d.pick(['', '', 'interrupt', 'lift', 'open', 'there', 'turn', 'done', 'seen', 'settle', 'pend', 'reserve', 'authorise', 'sent', 'unsent', 'pause', 'cycle', 'evidence'])
      const how = d.pick(['none', 'mute'] as const)
      s.fails = v => (v === verb ? how : undefined)
      return verb === '' ? 'every step answers' : `${verb} gives no answer (${how})`
    }
    case 24:
      if (d.below(4) > 0) return ''
      s.cut(p.sid)
      return 'the record is cut'
    case 25: {
      const no = d.below(4) === 0
      s.breaks = () => no
      return no ? 'our prompts end in an error' : 'our prompts end in no error'
    }
    case 26:
      // Opened once more, while all goes on here.
      if (d.below(2) === 0 || p.leaving || s.procs.filter(x => x.alive).length > 3) return ''
      s.open(String.fromCharCode(65 + s.procs.length), p.sid)
      return `${s.procs[s.procs.length - 1]?.name} opens beside it`
    case 27:
      if (!p.dialogs.has('agent-1')) return ''
      void s.agentTool(p, 'agent-1')
      return 'another call of the agent that asks'
    default:
      return ''
  }
}

/** The clock moves a little, to the next timer, or as a computer that slept. */
function time(s: Sim, d: Dice): void {
  const next = s.nextTimer()
  const to = d.below(60) === 0 ? s.t + d.pick([10 * MIN, HOUR, 7 * HOUR]) : d.below(3) > 0 && next !== undefined ? Math.max(next, s.t) : s.t + d.below(20000)
  s.t = to
  s.fire()
}

/** Everything that held work up is gone, and time passes: what is still waiting, or was lost. */
async function rest(s: Sim): Promise<string[]> {
  s.pick = calls => calls[0]
  s.w.helperDown = false
  s.readFails = false
  s.fails = () => undefined
  s.breaks = () => false
  s.w.compactMode = 'ok'
  s.w.summaryMode = 'ok'
  s.refuse = () => false
  const left: string[] = []
  for (let hour = 0; hour < 40; hour++) {
    // A process that never heard that something waits looks at the record with its next event.
    if (hour === 20) {
      for (const p of s.procs) {
        if (!p.alive || s.op(p.sid) === null) continue
        void s.prompt(p, 'a late result', 'task-notification')
        await s.settle()
      }
    }
    for (const p of s.procs) {
      if (!p.alive) continue
      s.type(p, '')
      p.menu?.close()
      p.asks?.(true)
      s.answer(p, 'agent-1')
      await s.settle()
      for (let i = 0; p.turn && i < 5; i++) {
        for (let c = 0; c < 4; c++) {
          void s.tool(p)
          await s.settle()
        }
        void s.endTurn(p, 'Did a step.', 60000)
        await s.settle()
      }
    }
    await s.advance(HOUR)
  }
  for (const sid of [SID_A, SID_B]) {
    const live = s.procs.filter(p => p.alive && p.sid === sid)
    if (live.length === 0) continue
    // Nor does one follow a yes whose load was gone before it submitted: nobody can tell that it did not.
    if (s.stuck(sid) || s.op(sid)?.state === 'sending') continue
    const rec = s.rec(sid)
    // The process that acted is gone, and nobody opened the session or did anything in it since: the work waits for that.
    if (rec.actor && !live.some(p => String(p.pid) === rec.actor?.pid)) continue
    // A process that left the session with no word (the helper down, and then a reload) has things open there until it ends.
    if (s.procs.some(p => p.alive && p.sid !== sid && rec.procs.some(x => x.pid === String(p.pid)))) continue
    if (rec.op) left.push(`${rec.op.id} still waits in ${sid}`)
    if (rec.halt && !rec.halt.spent && !rec.halt.held) left.push(`a pause without an end in ${sid}`)
    const o = s.owed.get(sid)
    const why = s.w.rows.slice(o?.rows ?? 0).some(r => (r.ev === 'skip' && (r.why === 'finished' || r.why === 'asks-user')) || (r.ev === 'continue' && String(r.result).startsWith('halt:')))
    if (o && !why && !rec.halt) left.push(`the work after compaction ${o.nonce} was dropped in ${sid}`)
  }
  return left
}

async function run(seed: number): Promise<{ s: Sim; trace: string[] }> {
  const d = new Dice(seed)
  const s = new Sim()
  s.options = { precompact_turn: seed % 2 === 0 ? 'false' : 'model', max_auto_continues_per_hour: seed % 3 === 0 ? 2 : 6 }
  s.ownHook = seed % 5 === 0
  const trace: string[] = []
  s.open('A')
  s.open('B')
  s.pick = calls => calls[d.below(calls.length)]
  for (let i = 0; i < EVENTS && s.broken.length === 0; i++) {
    let p = d.pick(s.procs.filter(x => x.alive))
    if (d.below(40) === 0) {
      const how = d.pick(['kill', 'exit', 'other'])
      trace.push(`${Math.round(s.t / 1000) % 1000000} ${p.name} ${how}`)
      if (how === 'kill') s.kill(p)
      else void s.exit(p, how === 'exit' ? 'prompt_input_exit' : 'other')
      const sid = p.sid
      if (d.below(3) === 0) s.t += d.pick([MIN, 20 * MIN, 2 * HOUR])
      p = s.open(String.fromCharCode(65 + s.procs.length), sid)
      trace.push(`${p.name} opens`)
    } else {
      const what = event(s, d, p)
      if (what !== '') trace.push(`${Math.round(s.t / 1000) % 1000000} ${s.seq} ${p.name} ${what}`)
    }
    await s.rest()
    // Some of what is under way goes on, or all of it.
    for (let n = d.below(4) === 0 ? 2000 : d.below(60); n > 0 && s.broken.length === 0; n--) if (!(await s.step())) break
    if (d.below(3) > 0) time(s, d)
  }
  trace.push('the noise ends')
  if (s.broken.length === 0) for (const x of await rest(s)) s.broken.push(x)
  const words = (r: Record<string, unknown>): string => ['ev', 'why', 'result', 'reason', 'active', 'after', 'op', 'nonce', 'skip'].map(k => r[k]).filter(x => x !== undefined && x !== null).join(' ')
  trace.push(...s.w.rows.filter(r => !/^(?:session|policy|config|idle_mode|usage|limit|prompt_ctx|keep)/.test(r.ev)).slice(-16).map(words))
  trace.push(JSON.stringify([s.rec().op, s.rec().actor, s.rec().procs]), JSON.stringify(s.procs.filter(p => p.alive).map(p => [p.name, p.pid, p.sid === SID_A, p.turn?.text.slice(0, 20), p.turn?.started, p.dialogs.size, s.timers.filter(x => x.on && x.load === p.load).map(x => Math.round((x.at - s.t) / 1000))])))
  return { s, trace }
}

for (let seed = FIRST; seed < FIRST + RUNS; seed += GROUP) {
  test(`drawn runs ${seed} to ${seed + GROUP - 1}: nothing is sent against a rule, nothing is lost`, { timeoutMs: 30_000 }, async () => {
    for (let n = seed; n < seed + GROUP; n++) {
      const { s, trace } = await run(n)
      expect([n, s.broken, s.broken.length > 0 ? trace.slice(-40) : []]).toEqual([n, [], []])
    }
  })
}
