// A day with nobody there (or its busy first hours), by one and by two processes on the same session (loads.test.ts): how many
// continues, handoff turns and compactions the plugin comes to at its worst. The scenarios are those of
// a review that counted up to 146 continues and eight in one hour. `Sim.broken` counts every hour and
// every day by the moment a prompt went in: at most 6 in any hour, at most 3 resumes in any day.
import { expect, test } from 'claude-code/testing'
import { T0 } from './harness.test'
import type { Proc } from './loads.test'
import { HOUR, MIN, PUBLISHED, RECEIPT, Sim } from './loads.test'

type Day = {
  options?: Record<string, unknown>
  /** What the context holds at the end of each turn of the plugin's own. */
  tokens: number
  summaries?: 'unshaped'
  /** Real work: background results fill the context again over three of their turns, once in so many minutes. */
  grows?: number
  /** An agent's dialog is open for 30 seconds whenever the hour is full as a turn ends. */
  dialogs?: true
  /** The hours of it (24): a run whose three resumes are used up earlier ends there. */
  hours?: number
  /** The first submit is held up for half a minute after its yes. */
  late?: true
}
type Count = { continues: number; handoffs: number; compactions: number; hour: number; resumes: number; spent: boolean; broken: string[] }

/** The most of these moments in any window of `ms`. */
function most(at: number[], ms: number): number {
  return Math.max(0, ...at.map(t => at.filter(x => x >= t && x - t < ms).length))
}

async function day(loads: number, o: Day): Promise<Count> {
  const s = new Sim()
  s.options = o.options ?? {}
  if (o.summaries) s.w.summaryMode = o.summaries
  if (o.late) {
    let held = false
    s.at = (_, name) => {
      if (held || name !== 'helper auto authorise answer') return
      held = true
      s.t += 30000
    }
  }
  const every = (o.grows ?? 0) * MIN / 3
  const procs = Array.from({ length: loads }, (_, i) => ({ p: s.open('AB'[i] ?? 'C'), turn: undefined as unknown, since: 0, result: every, fills: 0, compacts: 0, dialog: Infinity }))
  await s.settle()
  const end = async (p: Proc, answer: string, tokens: number): Promise<void> => {
    void s.endTurn(p, answer, tokens)
    await s.settle()
  }
  for (const x of procs) void s.prompt(x.p, 'next step please', x === procs[0] ? 'composer' : 'task-notification')
  await s.settle()
  while (s.t < T0 + (o.hours ?? 24) * HOUR) {
    let next = s.t + 30000
    for (const x of procs) {
      const { p } = x
      if (s.t >= x.dialog) {
        x.dialog = Infinity
        s.answer(p, 'agent-1')
        await s.settle()
      }
      if (p.turn) {
        if (x.turn !== p.turn) {
          x.turn = p.turn
          x.since = s.t
        }
        // A turn of the plugin's own takes a minute, a result's none.
        const result = p.turn.text.startsWith('result')
        if (!result && s.t - x.since < MIN) continue
        const handoff = p.turn.own && !p.turn.text.includes('Continue from Step 1')
        if (handoff) {
          s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
          void s.tool(p)
        } else {
          for (let i = 0; i < 5; i++) {
            if (o.grows === undefined) p.tokens = o.tokens
            void s.tool(p)
            await s.settle()
          }
        }
        if (o.dialogs && x.dialog === Infinity && s.conts().filter(c => s.t - c.at < HOUR).length >= 6) {
          s.dialog(p, 'agent-1')
          x.dialog = s.t + 30000
          await s.settle()
        }
        const n = s.compacts.filter(c => c.p === p).length
        if (result) {
          x.fills = n === x.compacts ? x.fills + 1 : 1
          x.compacts = n
        }
        await end(p, handoff ? RECEIPT : 'Did a step.', o.grows === undefined ? o.tokens : result && x.fills >= 3 ? o.tokens : handoff ? p.tokens : 100000)
      } else if (every > 0 && s.t - T0 >= x.result) {
        x.result += every
        void s.prompt(p, 'result ' + String(s.t), 'task-notification')
        await s.settle()
        next = s.t
      }
      if (every > 0) next = Math.min(next, T0 + x.result)
      next = Math.min(next, x.dialog)
    }
    if (next > s.t) await s.advance(next - s.t)
  }
  const conts = s.conts()
  return {
    continues: conts.length, handoffs: s.sends.filter(x => x.kind === 'handoff').length, compactions: s.compacts.length,
    hour: most(conts.map(x => x.at), HOUR), resumes: most(conts.filter(x => x.day).map(x => x.at), 24 * HOUR), spent: s.rec().halt?.spent === 1, broken: s.broken,
  }
}

const CODE = { precompact_turn: 'false' }
/** The most continues by one and by two processes. */
const DAYS: [string, Day, number, number][] = [
  ['every turn refills the context', { tokens: 410000 }, 8, 8],
  ['every turn refills it past the soft maximum', { tokens: 610000 }, 8, 8],
  ['every summary fails', { tokens: 410000, summaries: 'unshaped' }, 4, 4],
  ['every summary fails, past the soft maximum', { tokens: 610000, summaries: 'unshaped' }, 4, 4],
  ['real work fills it every 9.5 minutes', { tokens: 410000, grows: 9.5, hours: 10 }, 24, 24],
  ['the same with an agent\'s dialog open for a moment at every full hour', { tokens: 410000, grows: 9.5, dialogs: true, hours: 10 }, 24, 24],
  ['real work fills it every 10.02 minutes, just inside the hourly limit', { tokens: 410000, grows: 10.02, hours: 12 }, 72, 72],
  ['the same without handoff turns, the first submit half a minute late', { options: CODE, tokens: 410000, grows: 10.02, late: true, hours: 10 }, 24, 24],
]

for (const [name, o, one, two] of DAYS) {
  for (const loads of [1, 2]) {
    const max = loads === 1 ? one : two
    test(`a day with nobody there, ${loads === 1 ? 'one process' : 'two processes'}, ${name}: at most ${max} continues, 6 in an hour and 3 resumes`, { timeoutMs: 30_000 }, async () => {
      const c = await day(loads, o)
      expect(c.broken).toEqual([])
      expect(c.continues).toBeLessThanOrEqual(max)
      expect(c.hour).toBeLessThanOrEqual(6)
      expect(c.resumes).toBeLessThanOrEqual(3)
      if (o.hours !== undefined && c.resumes > 0) expect([c.resumes, c.spent]).toEqual([3, true])
    })
  }
}
