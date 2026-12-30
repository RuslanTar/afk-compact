// What a third review of automatic continues reproduced (its finding's name is in each test's), and
// the rules that answer it: one process acts for a session, the one the person used last; an operation
// goes to Claude Code once; a result that was only noted stays until a turn acted on it; a reload loses
// neither what the running turn is nor what waits. With the engine of loads.test.ts.
import { expect, test } from 'claude-code/testing'
import { SID_A, SID_B, T0 } from './harness.test'
import type { Proc } from './loads.test'
import { BLOCK, FIELDS, HOUR, MIN, PUBLISHED, RECEIPT, Sim, WORK, onBlock } from './loads.test'

const CODE = { precompact_turn: 'false' }
const FINISHED = 'Status: finished\nStep 1: none\nGate: none\n## Next steps\n1. run `bin/test` · done\n'
const BLOCKED = 'Status: hard-blocked\nStep 1: ask user: push the branch\nGate: the user\n## Next steps\n1. ask user: push the branch · waits: you · todo\n'

const sent = (n: number, first = 50) => Array.from({ length: n }, (_, i) => ({ id: `old-${i}`, kind: 'continue' as const, at: T0 - (first - i) * MIN, day: 0, open: 0 }))

function sim(options: Record<string, unknown> = CODE): Sim {
  const s = new Sim()
  s.options = options
  return s
}

async function calls(s: Sim, p: Proc, n: number): Promise<void> {
  for (let i = 0; i < n; i++) {
    void s.tool(p)
    await s.settle()
  }
}

/** A turn of a person's (or, by `kind`, one a background result opens), ended at `tokens`. */
async function turn(s: Sim, p: Proc, tokens = 410000, kind = 'composer', answer = 'Done with that step.', n = 1): Promise<void> {
  void s.prompt(p, kind === 'composer' ? 'next step please' : 'result ' + String(s.seq), kind)
  await s.settle()
  await calls(s, p, n)
  void s.endTurn(p, answer, tokens)
  await s.settle()
}

/** The turn the plugin's last submit opened ends, after `n` tool calls. */
async function own(s: Sim, p: Proc, n = 5, tokens = 60000, answer = 'Did a step.'): Promise<void> {
  await s.settle()
  expect(p.turn?.own).toBe(true)
  await calls(s, p, n)
  void s.endTurn(p, answer, tokens)
  await s.settle()
}

/** Every turn of the plugin's own that comes within `ms` does some work and ends. */
async function works(s: Sim, p: Proc, ms: number, n = 5, tokens = 60000): Promise<void> {
  const end = s.t + ms
  while (s.t < end) {
    await s.advance(Math.min(MIN, end - s.t))
    for (let i = 0; p.turn && i < 9; i++) {
      await calls(s, p, n)
      void s.endTurn(p, 'Did a step.', tokens)
      await s.settle()
    }
  }
}

async function one(s: Sim): Promise<Proc> {
  const a = s.open('A')
  await s.settle()
  return a
}

/** A is at a full hour: its compaction's continue becomes a pause of 15 minutes. */
async function paused(s: Sim): Promise<Proc> {
  s.w.setAuto({ sends: sent(6) })
  const a = await one(s)
  await turn(s, a)
  await s.advance(5000)
  expect([s.rec().halt?.reason, s.op()?.kind, s.conts().length]).toEqual(['cap', 'resume', 0])
  a.tokens = 60000
  return a
}

// ---- B1: nothing goes out over what a person has open anywhere on the session

const OPENS: [string, (s: Sim, a: Proc) => void, (s: Sim, a: Proc) => void][] = [
  ['a turn of theirs runs', (s, a) => void s.tool(a), () => undefined],
  ['a question is open', (s, a) => s.ask_(a, 'question'), (_, a) => a.asks?.(true)],
  ['a permission is asked', (s, a) => s.ask_(a, 'permission'), (_, a) => a.asks?.(true)],
]
for (const handoff of [false, true]) {
  for (const [what, opens, closes] of OPENS) {
    const how = handoff ? ' (with a handoff turn before the compaction)' : ''
    test(`B1: ${what} in A, and B was open before: a background result fills B, and nothing automatic happens there${how}`, async () => {
      const s = sim(handoff ? {} : CODE)
      const b = s.open('B')
      await s.settle()
      const a = await one(s)
      void s.prompt(a, 'next step please')
      await s.settle()
      opens(s, a)
      await s.settle()
      await turn(s, b, 410000, 'task-notification')
      await s.advance(HOUR)
      expect([s.sends.length, s.compacts.length, s.broken]).toEqual([0, 0, []])
      closes(s, a)
      await s.settle()
      void s.endTurn(a, 'Done with that step.', 410000)
      await s.advance(5000)
      expect([s.sends.map(x => x.p.name), s.broken]).toEqual([['A'], []])
    })

    test(`B1: ${what} in A, then the person opens the session in B, where a background result ends full: its continue waits for A${how}`, async () => {
      const s = sim(handoff ? {} : CODE)
      const a = await one(s)
      void s.prompt(a, 'next step please')
      await s.settle()
      opens(s, a)
      await s.settle()
      const b = s.open('B')
      await s.settle()
      await turn(s, b, 410000, 'task-notification')
      await s.advance(5 * MIN)
      expect([s.sends.length, s.broken]).toEqual([0, []])
      void s.endTurn(a, '', 60000, 'aborted')
      await works(s, a, HOUR)
      // Their Esc in A voids what waited: nothing goes on over it.
      expect([s.conts().length, s.broken]).toEqual([0, []])
    })
  }
}

test('B1: a continue waits behind a draft in A, and the person opens the session in B: it goes along, and waits there for the draft', async () => {
  const s = sim()
  const a = await one(s)
  await turn(s, a)
  s.type(a, 'half a thought')
  await s.advance(5 * MIN)
  expect([s.compacts.length, s.conts().length, s.op()?.kind]).toEqual([1, 0, 'continue'])
  const id = s.op()?.id
  const b = s.open('B')
  b.tokens = 60000
  await s.advance(HOUR)
  expect([s.conts().length, s.op()?.id]).toEqual([0, id])
  s.type(a, '')
  await s.advance(3 * MIN)
  expect([s.conts().map(x => [x.p.name, x.id]), s.broken]).toEqual([[['B', id]], []])
})

// ---- R1: the place the person used last

test('R1: a continue waits in A; the person opens the session in B: it goes out there about a minute later, and never from A', async () => {
  const s = sim()
  const a = await one(s)
  s.menu(a)
  await turn(s, a)
  s.dialog(a, 'agent-1')
  await s.advance(MIN)
  expect([s.conts().length, s.op()?.state]).toEqual([0, 'pending'])
  s.answer(a, 'agent-1')
  const b = s.open('B')
  b.tokens = 60000
  await s.settle()
  const t = s.t
  await s.advance(3 * MIN)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['B'], []])
  expect((s.conts()[0]?.at ?? 0) - t).toBeGreaterThan(50000)
  a.menu?.close()
  await works(s, b, 24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
})

test('R1: a continue waits in B; a dialog is answered in A: it is void, and the answer goes on with the work', async () => {
  const s = sim()
  const a = await one(s)
  const b = s.open('B')
  await s.settle()
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  s.ask_(a, 'question')
  await s.settle()
  await turn(s, b, 410000, 'task-notification')
  await s.advance(5 * MIN)
  expect([s.conts().length, s.op()?.kind]).toEqual([0, 'continue'])
  a.asks?.(true)
  await s.settle()
  expect([s.op(), s.rec().actor?.pid]).toEqual([null, String(a.pid)])
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(MIN)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['A'], []])
})

test('R1: a question in the passive place runs out of time: nobody answered, so the other one goes on acting', async () => {
  const s = sim()
  const a = await one(s)
  const b = s.open('B')
  await s.settle()
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  s.ask_(a, 'question')
  await s.settle()
  a.asks?.(false)
  await s.settle()
  expect(s.rec().actor?.pid).toBe(String(b.pid))
})

for (const what of ['an answer', 'a message'] as const) {
  test(`R1: ${what} in A reaches the record only after the session was opened in B: B still acts, and nothing goes out over it`, async () => {
    const s = sim()
    const a = await one(s)
    await turn(s, a)
    s.type(a, 'half a thought')
    await s.advance(MIN)
    // (Nor does the record hear of the turn it comes in: with that, A would go on acting.)
    const old = a.load
    s.fails = (_, load) => (load === old ? 'none' : undefined)
    void s.prompt(a, 'result', 'task-notification')
    await s.settle()
    s.ask_(a, 'question')
    await s.settle()
    if (what === 'an answer') a.asks?.(true)
    else void s.prompt(a, 'next step please')
    await s.advance(5000)
    const b = s.open('B')
    b.tokens = 60000
    await s.settle()
    expect(s.rec().actor?.pid).toBe(String(b.pid))
    s.fails = () => undefined
    await s.advance(3 * MIN)
    expect([s.rec().actor?.pid, s.broken]).toEqual([String(b.pid), []])
    void s.endTurn(a, 'Done with that step.', 410000)
    await s.advance(HOUR)
    expect([s.sends.filter(x => x.p === a).length, s.compacts.length, s.broken]).toEqual([0, 1, []])
  })
}

test('R1: a continue goes along to B, and only then the record hears of an earlier message in A: it is void, and B still acts', async () => {
  const s = sim()
  const a = await one(s)
  await turn(s, a)
  s.type(a, 'half a thought')
  await s.advance(MIN)
  s.fails = (_, load) => (load === a.load ? 'none' : undefined)
  void s.prompt(a, 'next step please')
  await s.advance(2000)
  const b = s.open('B')
  b.tokens = 60000
  await s.settle()
  expect([s.op()?.kind, s.rec().actor?.pid]).toEqual(['continue', String(b.pid)])
  s.fails = () => undefined
  await s.advance(59000)
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(HOUR)
  expect([s.op(), s.sends.length, s.rec().actor?.pid, s.broken]).toEqual([null, 0, String(b.pid), []])
})

test('R1: the opening of B reaches the record only after a message in A: A still acts', async () => {
  const s = sim()
  const a = await one(s)
  const b = s.open('B')
  s.fails = (_, load) => (load === b.load ? 'none' : undefined)
  await s.advance(5000)
  void s.prompt(a, 'next step please')
  await s.settle()
  s.fails = () => undefined
  await s.advance(3 * MIN)
  expect([s.rec().procs.length, s.rec().actor?.pid]).toEqual([2, String(a.pid)])
  await calls(s, a, 1)
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(5000)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['A'], []])
})

test('R1: a message right after a reload, before the record is read again: an agent\'s dialog that was open stays in it', async () => {
  const s = sim()
  const a = await one(s)
  s.dialog(a, 'agent-1')
  await s.settle()
  s.reload(a)
  void s.prompt(a, 'next step please', 'composer', true)
  await s.settle()
  expect(s.rec().procs.map(x => [x.turn, x.dialogs])).toEqual([[0, ['agent-1']]])
  await turn(s, a)
  await s.advance(5 * MIN)
  expect([s.conts().length, s.broken]).toEqual([0, []])
  s.answer(a, 'agent-1')
  await s.advance(3 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('R1: A takes up the session of B (`/resume` in place) and the person types there: that opens it, and what waited in B waits for the draft', async () => {
  const s = sim()
  const b = s.open('B', SID_B)
  const a = await one(s)
  await turn(s, b)
  s.dialog(b, 'agent-1')
  await s.advance(MIN)
  void s.clear(a, SID_B, 'resume')
  await s.advance(1000)
  s.type(a, 'half a thought')
  await s.settle()
  expect([s.rec(SID_B).actor?.pid, s.op(SID_B)?.kind]).toEqual([String(a.pid), 'continue'])
  s.answer(b, 'agent-1')
  await s.advance(HOUR)
  expect([s.conts(SID_B).length, s.broken]).toEqual([0, []])
})

test('R1: a pause goes along with its time when the session is opened elsewhere; the place it came from sends nothing', async () => {
  const s = sim()
  const a = await paused(s)
  const due = s.op()?.due ?? 0
  const b = s.open('B')
  b.tokens = 60000
  await s.settle()
  expect([s.op()?.kind, s.op()?.due]).toEqual(['resume', due])
  await s.advance(HOUR)
  expect([s.conts().map(x => x.p.name), a.turn, s.rec().halt, s.broken]).toEqual([['B'], undefined, null, []])
})

test('S8: B took the pause along and its plugin reloads twice: the newest load of B sends it, once', async () => {
  const s = sim()
  await paused(s)
  const b = s.open('B')
  b.tokens = 60000
  await s.settle()
  s.reload(b)
  await s.advance(MIN)
  s.reload(b)
  await works(s, b, 24 * HOUR)
  expect([s.conts().map(x => x.p.name), s.rec().halt, s.broken]).toEqual([['B'], null, []])
})

test('S8: the acting process is gone: the other one, open since before, does nothing by itself; opened again, the work goes on there', async () => {
  const s = sim()
  const a = await paused(s)
  const b = s.open('B')
  b.tokens = 60000
  await s.settle()
  s.kill(b)
  await s.advance(40 * MIN)
  expect(s.conts().length).toBe(0)
  s.kill(a)
  const c = s.open('C')
  c.tokens = 60000
  await works(s, c, 24 * HOUR)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['C'], []])
})

// ---- B2: a noted result outlasts whatever happens to the handoff turn

/** A's idle handoff turn runs, and a background result went into it. */
async function noted(s: Sim): Promise<Proc> {
  s.options = { ...CODE, idle_handoff_turn: 'true', idle_compact: 'false' }
  s.settings = { idleCompaction: false }
  s.w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
  const a = await one(s)
  await turn(s, a, 260000)
  await s.advance(49 * MIN + 1000)
  expect(s.sends.map(x => x.kind)).toEqual(['handoff'])
  void s.prompt(a, '<task-notification>\n<task-id>a1</task-id>\n</task-notification>', 'task-notification')
  await s.settle()
  a.queue.length = 0
  expect(s.rec().noted).toBeGreaterThan(0)
  return a
}

for (const when of ['before its end', 'right after its end', 'before the record is told what follows'] as const) {
  test(`B2: a background result came inside an idle handoff turn, and the plugin reloads ${when}: one continue acts on it`, async () => {
    const s = sim()
    const a = await noted(s)
    s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
    if (when === 'before its end') s.reload(a)
    await s.settle()
    void s.endTurn(a, RECEIPT)
    if (when === 'right after its end') await s.until(a, 'helper handoff-state')
    if (when === 'before the record is told what follows') await s.until(a, 'helper auto pend')
    if (when !== 'before its end') s.reload(a)
    await works(s, a, 24 * HOUR)
    expect([s.conts().length, s.rec().noted, s.op(), s.broken]).toEqual([1, 0, null, []])
  })
}

test('B2: Esc ends the handoff turn that noted the result, then the plugin reloads: nothing goes on over the person', async () => {
  const s = sim()
  const a = await noted(s)
  void s.endTurn(a, '', 260000, 'aborted')
  await s.settle()
  s.reload(a)
  await works(s, a, 24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
})

// ---- S1, S2: an operation is given to Claude Code once

for (const how of ['none', 'mute'] as const) {
  for (const two of [false, true]) {
    test(`S1: every \`sent\` fails (${how === 'none' ? 'the step is not made' : 'only its answer is lost'}), ${two ? 'two processes' : 'one process'}, a day: no operation goes out twice`, async () => {
      const s = sim()
      s.fails = verb => (verb === 'sent' ? how : undefined)
      const a = await one(s)
      if (two) {
        s.open('B')
        await s.settle()
      }
      await turn(s, a)
      await s.advance(MIN)
      await works(s, a, 24 * HOUR, 1)
      expect([s.conts().length, new Set(s.conts().map(x => x.id)).size, s.broken]).toEqual([1, 1, []])
    })
  }
}

test('S1: `sent` fails twice, then the helper answers: the send has its own time, and nothing is asked again', async () => {
  const s = sim()
  let n = 0
  s.fails = verb => (verb === 'sent' && ++n <= 2 ? 'none' : undefined)
  const a = await one(s)
  await turn(s, a)
  await works(s, a, 3 * HOUR)
  const x = s.rec().sends.find(y => y.id === s.conts()[0]?.id)
  expect([s.conts().length, x?.open, Math.abs((x?.at ?? 0) - (s.conts()[0]?.at ?? 0)) < 100, s.broken]).toEqual([1, 0, true, []])
})

for (const verb of ['pend', 'reserve', 'authorise', 'unsent', 'settle', 'seen', 'there', 'turn', 'done', 'evidence', 'open'] as const) {
  for (const how of ['none', 'mute'] as const) {
    test(`a single \`${verb}\` ${how === 'none' ? 'is not made' : 'is made, its answer lost'}: the planned continue still goes out once`, async () => {
      const s = sim()
      let n = 0
      s.fails = v => (v === verb && ++n === 1 ? how : undefined)
      const a = await one(s)
      await turn(s, a)
      await works(s, a, 24 * HOUR)
      expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
    })
  }
}

for (const held of [2, 14, 20, 180]) {
  for (const reloads of [0, 1, 3]) {
    test(`S2: a menu holds the continue for ${held} minutes, with ${reloads} reloads meanwhile: it goes in once, and counts from then`, async () => {
      const s = sim()
      const a = await one(s)
      await turn(s, a)
      s.menu(a)
      await s.advance(MIN)
      for (let i = 0; i < reloads; i++) {
        s.reload(a)
        await s.advance(held * MIN / 3)
      }
      await s.advance(held * MIN)
      expect(s.conts().length).toBe(1)
      a.menu?.close()
      await s.settle()
      expect(a.queue.length).toBe(0)
      const at = s.conts()[0]?.at ?? 0
      await works(s, a, 24 * HOUR)
      expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
      const x = s.rec().sends.find(y => y.id === s.conts()[0]?.id)
      expect([x?.open, Math.abs((x?.at ?? 0) - at) < 100]).toEqual([0, true])
    })
  }
}

test('S2: six continues in the hour, one of them held by a menu across a reload: a seventh waits for the hour from its entry', async () => {
  const s = sim()
  s.w.setAuto({ sends: sent(5, 4) })
  const a = await one(s)
  await turn(s, a)
  s.menu(a)
  await s.advance(MIN)
  s.reload(a)
  await s.advance(65 * MIN)
  a.menu?.close()
  await own(s, a, 5, 410000)
  await works(s, a, 6 * HOUR, 5, 410000)
  expect(s.broken).toEqual([])
})

test('S2: the submit ends in an error of Claude Code: it is not asked again while that process lives; the person\'s next message goes on as ever', async () => {
  const s = sim()
  const a = await one(s)
  let n = 0
  s.breaks = () => ++n === 1
  await turn(s, a)
  await works(s, a, 24 * HOUR)
  expect([s.submits, s.op()?.state]).toEqual([1, 'sending'])
  await turn(s, a)
  await works(s, a, HOUR)
  expect([s.submits, s.conts().map(x => x.at < Infinity), s.broken]).toEqual([2, [false, true], []])
})

test('S2: a menu in A holds a continue, and the person answers a dialog in B: the work goes on there, but nothing goes out while A may still take that one in', async () => {
  const s = sim()
  const b = s.open('B')
  await s.settle()
  void s.prompt(b, 'result', 'task-notification')
  await s.settle()
  const a = await one(s)
  s.menu(a)
  await turn(s, a)
  await s.advance(MIN)
  expect([s.conts().length, s.op()?.state]).toEqual([1, 'sending'])
  s.ask_(b, 'question')
  await s.settle()
  b.asks?.(true)
  await s.settle()
  expect([s.rec().actor?.pid, s.op()]).toEqual([String(b.pid), null])
  void s.endTurn(b, 'Done with that step.', 410000)
  await s.advance(HOUR)
  expect([s.compacts.length, s.conts().length, s.op()?.state, s.broken]).toEqual([2, 1, 'pending', []])
  a.menu?.close()
  await s.settle()
  await own(s, a)
  await s.advance(5 * MIN)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['A', 'B'], []])
})

test('S2: the process that took the prompt is gone and its transcript does not have it: one new try, with a name of its own', async () => {
  const s = sim()
  const a = await one(s)
  await turn(s, a)
  s.menu(a)
  await s.advance(MIN)
  const id = s.op()?.id
  s.kill(a)
  const b = s.open('B')
  b.tokens = 60000
  await works(s, b, 24 * HOUR)
  expect([s.conts().map(x => [x.p.name, x.id === id]), s.broken]).toEqual([[['A', true], ['B', false]], []])
})

test('M1: Claude Code refuses every continue: one more try, then none', async () => {
  const s = sim()
  s.refuse = () => true
  const a = await one(s)
  await turn(s, a)
  await works(s, a, 48 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([2, null, []])
})

// ---- S3: a person's message ends the pause, whatever the helper answers

for (const how of ['none', 'mute'] as const) {
  test(`S3: a message in a pause, and its \`lift\` ${how === 'none' ? 'is not made' : 'gets no answer'}: it is told again, and the next compaction's continue comes`, async () => {
    const s = sim()
    const a = await paused(s)
    let n = 0
    s.fails = verb => (verb === 'lift' && ++n === 1 ? how : undefined)
    await s.advance(4 * MIN)
    await turn(s, a)
    await works(s, a, 2 * HOUR)
    expect([s.conts().length, s.rec().halt, s.broken]).toEqual([1, null, []])
  })
}

// ---- S4: a record that cannot be used is put aside once

const CUT: [string, (raw: string) => string][] = [
  ['cut', raw => raw.slice(0, 40)],
  ['without its count', raw => raw.replace(/"rev":\d+/, '"rev":null')],
  ['of another version', raw => raw.replace('"v":2', '"v":3')],
  ['empty', () => ''],
]
for (const [what, damage] of CUT) {
  for (const reload of [false, true]) {
    test(`S4: the record is ${what} while a continue waits behind a draft${reload ? ', and the plugin reloads' : ''}: a new one begins, and one continue comes when the hour is over`, async () => {
      const s = sim()
      const a = await one(s)
      await turn(s, a)
      s.type(a, 'half a thought')
      await s.advance(5 * MIN)
      expect(s.op()?.kind).toBe('continue')
      const path = [...s.w.files.keys()].find(f => f.endsWith(`/${SID_A}/auto.json`)) ?? ''
      s.w.files.set(path, damage(s.w.files.get(path) ?? ''))
      if (reload) s.reload(a)
      await s.advance(3 * MIN)
      expect([s.w.files.has(path + '.bad'), s.rec().lost > 0]).toEqual([true, true])
      s.type(a, '')
      await s.advance(50 * MIN)
      expect(s.conts().length).toBe(0)
      await works(s, a, 48 * HOUR)
      expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
    })
  }
}

// ---- S6, S9: the running turn after a reload

test('S6: the plugin reloads during the second continue, which then ends full after one tool call: no third compaction', async () => {
  const s = sim()
  const a = await one(s)
  await turn(s, a)
  await s.advance(MIN)
  await own(s, a, 5, 410000)
  await s.advance(MIN)
  expect([s.compacts.length, s.conts().length]).toEqual([2, 2])
  s.reload(a)
  await own(s, a, 1, 410000, 'Nothing can start.')
  await s.advance(24 * HOUR)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([2, 2, []])
})

test('S6: a reload in every continue, each filling the context again: the loop rule still stops it', async () => {
  const s = sim()
  const a = await one(s)
  await turn(s, a)
  const end = s.t + 24 * HOUR
  while (s.t < end) {
    await s.advance(MIN)
    if (!a.turn) continue
    await calls(s, a, 5)
    s.reload(a)
    await s.settle()
    void s.endTurn(a, 'Did a step.', 410000)
    await s.settle()
  }
  expect(s.conts().length).toBeLessThanOrEqual(8)
  expect(s.broken).toEqual([])
})

test('S9: a background turn that began in a pause runs for five hours across a reload: nothing goes into it, and the resume comes after its end', async () => {
  const s = sim()
  const a = await paused(s)
  void s.prompt(a, 'a result', 'task-notification')
  await s.settle()
  s.reload(a)
  await s.advance(5 * HOUR)
  expect(s.conts().length).toBe(0)
  void s.endTurn(a, 'Handled it.', 60000)
  await s.advance(3 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('S9: that turn ended while the plugin was reloaded, and nobody told: the main loop at rest says so', async () => {
  const s = sim()
  const a = await paused(s)
  void s.prompt(a, 'a result', 'task-notification')
  await s.settle()
  s.reload(a)
  a.turn = undefined
  await s.advance(30 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

// ---- S7: a digest is no work

/** A native idle compaction of a finished lane, and its digest at the call `name`. */
async function digest(s: Sim, name: string): Promise<Proc> {
  s.options = { ...CODE, idle_digest: 'submit' }
  s.w.resumeHere = FINISHED
  const a = await one(s)
  await turn(s, a, 150000)
  await s.advance(1600 * 1000)
  void s.native(a)
  await s.settle()
  s.t += 5000
  s.fire()
  await s.until(a, name)
  return a
}

for (const at of ['helper auto reserve answer', 'helper claim', 'helper claim answer', 'helper auto authorise'] as const) {
  test(`S7: the plugin reloads with a digest at ${at}: nothing is submitted, no continue comes of it, and the person's next turn has its block`, async () => {
    const s = sim()
    const a = await digest(s, at)
    s.reload(a)
    await s.advance(24 * HOUR)
    expect([s.sends.length, s.op(), s.w.rowsOf('continue').length]).toEqual([0, null, 0])
    void s.prompt(a, 'I am back')
    await s.settle()
    expect([s.w.rowsOf('mod_outcome').map(r => r.resume), s.broken]).toEqual([['delivered:prompt.context'], []])
  })
}

test('S7: Claude Code refuses the digest: the person\'s next turn has its block', async () => {
  const s = sim()
  s.refuse = () => true
  const a = await digest(s, 'helper auto reserve')
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.w.rowsOf('mod_outcome')]).toEqual([1, null, []])
  void s.prompt(a, 'I am back')
  await s.settle()
  expect([s.w.rowsOf('mod_outcome').map(r => r.resume), s.broken]).toEqual([['delivered:prompt.context'], []])
})

// ---- M2, M3, M4

for (const [what, here, answer] of [['finished', FINISHED, 'Done with that step.'], ['only waits for the user', BLOCKED, 'All in. May I push?']] as const) {
  test(`M2: the plugin reloads during a planned compaction whose summary says that the work is ${what}: no continue`, async () => {
    const s = sim()
    s.w.resumeHere = here
    const a = await one(s)
    await turn(s, a, 410000, 'composer', answer)
    s.t += 5000
    s.fire()
    await s.until(a, 'session.compact')
    s.reload(a)
    await works(s, a, 24 * HOUR)
    expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([1, 0, null, []])
  })
}

test('M3: a resume whose load is gone before it wrote its row gets that row from the load that finds the prompt', async () => {
  const s = sim()
  const a = await paused(s)
  await s.advance((s.op()?.due ?? 0) - s.t - 1000)
  s.t += 2000
  s.fire()
  await s.until(a, 'prompt.submit')
  const id = s.conts()[0]?.id
  s.reload(a)
  await works(s, a, HOUR)
  expect(s.w.rowsOf('continue').filter(r => r.op === id).map(r => [r.result, r.after])).toEqual([['submitted', 'pause']])
})

test('M3: twelve nudged background turns in one pause whose resumes are used up: one row says that no continue follows', async () => {
  const s = sim({})
  const a = await one(s)
  s.w.setAuto({ sends: [...sent(6), ...[5, 6, 7].map(h => ({ id: `r-${h}`, kind: 'resume' as const, at: T0 - h * HOUR, day: 1, open: 0 }))] })
  for (let i = 0; i < 12; i++) {
    a.tokens = 610000
    await turn(s, a, 610000, 'task-notification', 'Handled it.', 1)
    await s.advance(3000)
    if (a.turn) {
      s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
      void s.endTurn(a, RECEIPT)
    }
    await s.advance(5 * MIN)
  }
  expect([s.w.rowsOf('continue').filter(r => String(r.result).startsWith('halt:')).length, s.broken]).toEqual([1, []])
})

test('M4: the helper hangs: a person\'s prompt goes on after a second, and the record is told later', async () => {
  const s = sim()
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.until(a, 'helper auto interrupt')
  const t = s.t
  s.hold()
  await s.settle()
  expect(a.turn).toBe(undefined)
  s.t += 1000
  s.fire()
  for (let i = 0; i < 400 && !a.turn; i++) await s.step()
  expect(a.turn).not.toBe(undefined)
  expect(s.t - t).toBeLessThan(1100)
  s.held.clear()
  await s.settle()
  expect(s.rec().gen).toBe(1)
})

// ---- a turn told that the work goes on gets its continue, compaction or not

/** A's turn is past the soft maximum and was told that the plugin compacts and goes on. */
async function nudged(s: Sim): Promise<Proc> {
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  a.tokens = 610000
  await calls(s, a, 1)
  expect(s.w.rowsOf('nudge').length).toBe(1)
  return a
}
const CLOSING = BLOCK + FIELDS

test('the stall: Claude Code compacts by itself in the middle of a nudged turn, which then ends small: the continue comes, and says so', async () => {
  const s = sim()
  const a = await nudged(s)
  void s.native(a)
  await s.settle()
  await calls(s, a, 1)
  void s.endTurn(a, CLOSING, 60000)
  await s.advance(5000)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([0, 1, []])
  expect(s.conts()[0]?.text).toContain('Claude Code compacted the session in the middle of your last turn')
  expect(s.w.rowsOf('continue').map(r => [r.result, r.after])).toEqual([['submitted', 'native']])
  await works(s, a, 24 * HOUR)
  expect(s.conts().length).toBe(1)
})

test('a nudged turn ends full, and the plugin reloads before its compaction: the continue comes all the same', async () => {
  const s = sim()
  const a = await nudged(s)
  await calls(s, a, 1)
  void s.endTurn(a, CLOSING, 410000)
  await s.settle()
  expect([s.compacts.length, s.op()?.early]).toEqual([0, 1])
  s.reload(a)
  await works(s, a, HOUR)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('the same with a reload after that compaction: the continue comes within a few minutes', async () => {
  const s = sim()
  const a = await nudged(s)
  void s.native(a)
  await s.settle()
  s.reload(a)
  await s.settle()
  void s.endTurn(a, CLOSING, 60000)
  await works(s, a, 24 * HOUR)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

for (const [what, answer, reason] of [['says that nothing is left', 'Checkpoint: clean · Step 1: none: task done', 'answer'], ['is stopped with Esc', '', 'aborted']] as const) {
  test(`no continue when that turn ${what}`, async () => {
    const s = sim()
    const a = await nudged(s)
    void s.native(a)
    await s.settle()
    void s.endTurn(a, answer, 60000, reason)
    await s.advance(24 * HOUR)
    expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
  })
}

test('a native compaction in a turn that had no nudge leads to nothing', async () => {
  const s = sim()
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  void s.native(a)
  await s.settle()
  void s.endTurn(a, 'Done with that step.', 60000)
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
})

test('nor does one of a cycle whose nudge said that no continue follows', async () => {
  const s = sim()
  s.w.setAuto({ sends: [...sent(6), ...[5, 6, 7].map(h => ({ id: `r-${h}`, kind: 'resume' as const, at: T0 - h * HOUR, day: 1, open: 0 }))] })
  const a = await nudged(s)
  void s.native(a)
  await s.settle()
  void s.endTurn(a, CLOSING, 60000)
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.broken]).toEqual([0, []])
})

test('the compaction a nudged turn was told of fails: the work goes on without one', async () => {
  const s = sim()
  s.w.compactMode = 'reject'
  const a = await nudged(s)
  void s.endTurn(a, CLOSING, 610000)
  await s.advance(5000)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
})

test('the compaction a nudged turn was told of would come too soon after the last one: the work goes on without one', async () => {
  const s = sim({ ...CODE, cooldown_ms: 3600000 })
  const a = await one(s)
  await turn(s, a)
  await s.advance(5000)
  await calls(s, a, 4)
  a.tokens = 610000
  await calls(s, a, 1)
  expect(s.w.rowsOf('nudge').length).toBe(1)
  void s.endTurn(a, CLOSING, 610000)
  await s.advance(5000)
  expect([s.compacts.length, s.conts().length, s.w.rowsOf('skip').map(r => r.why), s.broken]).toEqual([1, 2, ['cooldown'], []])
})

// ---- what the drawn runs found

test('S4: the record is cut while a draft is open in A: the new one is told of it as soon as A reads it', async () => {
  const s = sim()
  const a = await one(s)
  s.type(a, 'half a thought')
  await s.settle()
  const b = s.open('B')
  await s.settle()
  s.cut(SID_A)
  await turn(s, b, 60000, 'task-notification')
  expect(s.rec().procs.map(x => x.pid)).toEqual([String(b.pid)])
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  expect(s.rec().procs.filter(x => x.draft === 1).map(x => x.pid)).toEqual([String(a.pid)])
})

test('a message and a background result enter at once, and the result\'s turn starts first: the message\'s own turn is still the person\'s', async () => {
  const s = sim()
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.until(a, 'helper auto interrupt')
  s.hold()
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  expect(a.turn?.text).toBe('result')
  s.held.clear()
  await s.settle()
  void s.endTurn(a, 'Noted.', 60000)
  await s.settle()
  expect([a.turn?.text, s.rec().turn?.kind, s.rec().procs.map(x => x.turn)]).toEqual(['next step please', 'person', [1]])
})

test('a message that a hook refuses, at every step of the look that would send a waiting continue: it is over', { timeoutMs: 30_000 }, async () => {
  const got: unknown[] = []
  for (let k = 0; k < 30; k++) for (let j = 0; j < 4; j++) {
    const s = sim()
    const a = await one(s)
    s.dialog(a, 'agent-1')
    await turn(s, a)
    await s.advance(MIN)
    s.answer(a, 'agent-1')
    await s.settle()
    s.t = s.nextTimer() ?? s.t
    s.fire()
    for (let i = 0; i < k; i++) await s.step()
    const before = s.submits
    void s.prompt(a, 'next step please', 'composer', true)
    // The look goes on for `j` calls more before the record hears of the message.
    for (let i = 0; i < j; i++) await s.step()
    const pick = s.pick
    s.pick = calls => calls[calls.length - 1]
    await s.settle()
    s.pick = pick
    await s.advance(HOUR)
    if (s.submits > before || s.broken.length > 0) got.push([k, j, s.submits, s.broken])
  }
  expect(got).toEqual([])
})

// ---- a reload at every step of a cycle

/** Each test looks at every so many steps. */
const PARTS = 8
for (const [name, options, summary] of [['a planned compaction and its continue', CODE, WORK], ['the same with a handoff turn', {}, WORK]] as const) for (let part = 1; part <= PARTS; part++) {
  test(`a reload at every step of ${name} (${part} of ${PARTS}): the work goes on once; only between the record's yes and the submit is it left to the person`, { timeoutMs: 30_000 }, async () => {
    const lost = new Map<string, number>()
    const twice: unknown[] = []
    for (let k = part; k < 2000; k += PARTS) {
      const s = sim(options)
      s.w.resumeHere = summary
      const a = await one(s)
      void s.prompt(a, 'next step please')
      await s.settle()
      void s.tool(a)
      await s.settle()
      void s.endTurn(a, 'Done with that step.', 410000)
      let n = 0
      let at = ''
      let done = false
      while (!done) {
        while (n < k && (await s.step())) n++
        if (n >= k) break
        // The handoff turn that comes ends well; the cycle is over with the continue's own turn.
        if (a.turn?.started) {
          if (a.turn.text.includes('Continue from Step 1')) { done = true; break }
          // (The model answers a call's result later than the record hears of the call.)
          if (a.turn.bare) {
            s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
            void s.tool(a)
          } else void s.endTurn(a, RECEIPT)
          continue
        }
        const next = s.nextTimer()
        if (next === undefined) break
        s.t = Math.max(s.t, next)
        s.fire()
        await s.rest()
      }
      if (done) break
      at = s.lastCall
      const yes = s.op()?.state === 'sending'
      const handed = s.conts().length
      s.reload(a)
      const end = s.t + 24 * HOUR
      while (s.t < end) {
        await s.advance(MIN)
        for (let i = 0; a.turn && i < 9; i++) {
          if (a.turn.own && !a.turn.text.includes('Continue from Step 1')) s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
          await calls(s, a, 5)
          void s.endTurn(a, 'Did a step.', 60000)
          await s.settle()
        }
      }
      if (s.conts().length > 1 || s.broken.length > 0) twice.push([k, at, handed, s.conts().length, s.broken])
      // Before the compaction was asked for, nothing had been promised yet: what is left is an ordinary full session.
      if (s.conts().length === 0 && s.compacts.length > 0) lost.set(yes ? 'between the yes and the submit' : at, k)
    }
    expect(twice).toEqual([])
    expect([...lost.keys()].filter(x => x !== 'between the yes and the submit')).toEqual([])
  })
}

// ---- the fourth review: a person's message that joins a running turn withdraws what the turn was promised

/** A message goes into the running turn, which takes it in: no turn of its own follows. */
async function joins(s: Sim, p: Proc, text: string): Promise<void> {
  void s.prompt(p, text, 'composer', false, true)
  await s.settle()
}
const STOP = 'Stop here. Do not continue.'
const STOPPED = 'Stopped.'
/** What every continue and resume says for a person who stopped the work, and for one who wrote during the last turn. */
const ASKED = 'If the user\'s own latest message asked you to stop or to wait, do not go on: say so in one line, without a tool call, and end the turn.'
const WROTE = 'The user wrote to you during the last turn: follow that message first.'

for (const native of [false, true]) {
  for (const [end, tokens] of [['small', 60000], ['full', 610000]] as const) {
    const how = `${native ? 'that Claude Code compacted ' : ''}and ends ${end}`
    test(`a message joins a nudged turn ${how} on "Stopped.": no continue`, async () => {
      const s = sim()
      const a = await nudged(s)
      if (native) void s.native(a)
      await s.settle()
      await joins(s, a, STOP)
      void s.endTurn(a, STOPPED, tokens)
      await s.advance(24 * HOUR)
      // The planned compaction is no continue: a full context still gets it.
      expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([end === 'full' ? 1 : 0, 0, null, []])
    })

    test(`a message joins a nudged turn ${how} on the checkpoint block: one continue`, async () => {
      const s = sim()
      const a = await nudged(s)
      if (native) void s.native(a)
      await s.settle()
      await joins(s, a, 'also look at the log')
      void s.endTurn(a, 'The log is clean.\n\n' + CLOSING, tokens)
      await works(s, a, MIN)
      expect(s.conts().length).toBe(1)
      await works(s, a, 24 * HOUR)
      expect([s.conts().length, s.broken]).toEqual([1, []])
    })
  }
}

const NO_WORK: [string, string][] = [
  ['says that nothing is left', 'Checkpoint: clean · Step 1: none: task done'],
  ['waits for the person', 'Checkpoint: clean · Step 1: ask user: push the branch'],
  ['names a push that nobody approved', 'Checkpoint: clean · Step 1: git push origin main'],
  ['has no step', 'Checkpoint: clean · Step 1:'],
  ['has only marks for a step', 'Checkpoint: clean · Step 1: **—** 。'],
]
for (const [what, answer] of NO_WORK) {
  test(`a message joins a nudged turn, whose checkpoint block ${what}: no continue`, async () => {
    const s = sim()
    const a = await nudged(s)
    await joins(s, a, STOP)
    void s.endTurn(a, answer, 60000)
    await s.advance(24 * HOUR)
    expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
  })
}
for (const [what, answer] of [
  ['in one line', BLOCK + ' · Dirty in /w/repo: none · In flight: nothing listed · Questions: none'],
  ['with Step 1 on a line of its own', '**Checkpoint:** MID-STEP rebase, remaining two commits\n**Step 1:** `git rebase --continue`'],
  ['with files of odd names and blank lines', BLOCK + '\n\n**Dirty in C:\\work\\repo:**\n\n- Dockerfile: add node build stage\n- документ.md: перший розділ\n\n\n- src: 12 files, the move'],
  ['with tables, one without outer pipes', '```\n' + BLOCK + '\n**In flight:**\nJob | State\n--- | ---\nB-1 | running\n\n| id | what |\n|---|---|\n| B-2 | agent |\n```'],
  ['with a closing sentence', BLOCK + '\n\n**Questions:** _none_\n- Stopped as requested.\n\nThe log is clean.'],
  ['with a step in Ukrainian', 'Checkpoint: clean · Step 1: Виправити помилку'],
  ['with a step in Chinese', 'Checkpoint: clean · Step 1: 修复错误'],
  ['with a push under an approval', 'Checkpoint: clean · Step 1: git push origin feat/a under U-2'],
  ['with a question behind it', CLOSING + '\n\nShall I also update the docs?'],
  ['after other text', 'Stopped the server first.\n\n- One more note.\n\n' + CLOSING],
] as const) {
  test(`a message joins a nudged turn, which has the block ${what}: the work goes on`, async () => {
    const s = sim()
    const a = await nudged(s)
    await joins(s, a, 'also look at the log')
    if (a.turn && !onBlock(answer)) a.turn.joined = false
    void s.endTurn(a, answer, 60000)
    await works(s, a, HOUR)
    expect([s.conts().length, s.broken]).toEqual([1, []])
    expect(s.conts()[0]?.text).toContain(WROTE)
  })
}

test('a message joins a turn, the nudge comes after it, and the turn ends on "Stopped.": no continue', async () => {
  const s = sim()
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  await joins(s, a, STOP)
  a.tokens = 610000
  await calls(s, a, 1)
  expect(s.w.rowsOf('nudge').length).toBe(1)
  void s.endTurn(a, STOPPED, 610000)
  await s.advance(24 * HOUR)
  expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([1, 0, null, []])
})

for (const options of [CODE, {}]) {
  const how = 'precompact_turn' in options ? '' : ', a handoff turn before it'
  test(`a message joins a turn with no nudge, which ends full on "Stopped.": it is compacted${how}, and no continue follows`, async () => {
    const s = sim(options)
    const a = await one(s)
    void s.prompt(a, 'next step please')
    await s.settle()
    await joins(s, a, STOP)
    void s.endTurn(a, STOPPED, 410000)
    await s.advance(5000)
    if (a.turn) void s.endTurn(a, RECEIPT, 410000)
    await s.advance(24 * HOUR)
    expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([1, 0, null, []])
  })
}

test('the same, and the plugin reloads in that handoff turn: no continue', async () => {
  const s = sim({})
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  await joins(s, a, STOP)
  void s.endTurn(a, STOPPED, 410000)
  await s.advance(5000)
  expect(a.turn?.own).toBe(true)
  s.reload(a)
  await s.settle()
  void s.endTurn(a, RECEIPT, 410000)
  await s.advance(24 * HOUR)
  expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([1, 0, null, []])
})

for (const when of ['before the message', 'after the message'] as const) {
  for (const [answer, n] of [[STOPPED, 0], [CLOSING, 1]] as const) {
    test(`a message joins a nudged turn, and the plugin reloads ${when}: ${n} continue after "${answer.slice(0, 10)}"`, async () => {
      const s = sim()
      const a = await nudged(s)
      if (when === 'before the message') s.reload(a)
      await s.settle()
      await joins(s, a, STOP)
      if (when === 'after the message') s.reload(a)
      await s.settle()
      void s.endTurn(a, answer, 60000)
      await works(s, a, 24 * HOUR)
      expect([s.conts().length, s.op(), s.broken]).toEqual([n, null, []])
    })
  }
}

for (const [answer, n] of [[STOPPED, 0], [CLOSING, 1]] as const) {
  test(`a message joins a nudged turn, and the plugin reloads right after its end: ${n} continue after "${answer.slice(0, 10)}"`, async () => {
    const s = sim()
    const a = await nudged(s)
    await joins(s, a, STOP)
    void s.endTurn(a, answer, 60000)
    await s.until(a, 'helper auto done answer')
    s.reload(a)
    await works(s, a, 24 * HOUR)
    expect([s.conts().length, s.op(), s.broken]).toEqual([n, null, []])
  })
}

for (const reload of [false, true]) {
  test(`a message joins the handoff turn before a compaction${reload ? ', which a reload read back' : ''}: "Stopped." is followed by no continue`, async () => {
    const s = sim({})
    const a = await one(s)
    void s.prompt(a, 'next step please')
    await s.settle()
    void s.tool(a)
    await s.settle()
    void s.endTurn(a, 'Done with that step.', 410000)
    await s.advance(5000)
    expect(a.turn?.own).toBe(true)
    if (reload) s.reload(a)
    await s.settle()
    await joins(s, a, STOP)
    void s.endTurn(a, STOPPED, 410000)
    await s.advance(24 * HOUR)
    expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([1, 0, null, []])
  })
}

test('a message joins a nudged turn of a full hour, which ends on "Stopped.": the pause has no resume', async () => {
  const s = sim()
  s.w.setAuto({ sends: sent(6) })
  const a = await nudged(s)
  await joins(s, a, STOP)
  void s.endTurn(a, STOPPED, 610000)
  await s.advance(5000)
  if (a.turn) void s.endTurn(a, RECEIPT, 610000)
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
})

/** The session's idle time brings a handoff turn. */
function idleTurns(s: Sim): void {
  s.options = { ...CODE, idle_handoff_turn: 'true', idle_compact: 'false' }
  s.settings = { idleCompaction: false }
  s.w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
}

/** A's idle handoff turn runs after a turn that `first` made. */
async function idles(s: Sim, first: (a: Proc) => Promise<void>): Promise<Proc> {
  idleTurns(s)
  const a = await one(s)
  await first(a)
  await s.advance(49 * MIN + 1000)
  expect(s.sends.map(x => x.kind)).toEqual(['handoff'])
  return a
}

test('a person stopped the work; a background result then comes into the idle handoff turn: one continue acts on it', async () => {
  const s = sim()
  const a = await idles(s, async p => {
    void s.prompt(p, 'next step please')
    await s.settle()
    await joins(s, p, STOP)
    void s.endTurn(p, STOPPED, 260000)
  })
  void s.prompt(a, 'result', 'task-notification', false, true)
  await s.settle()
  void s.endTurn(a, RECEIPT)
  await works(s, a, MIN)
  expect(s.conts().length).toBe(1)
  await works(s, a, 24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
})

// ---- opening the session elsewhere while a turn runs in the place that acts

for (const native of [false, true]) {
  test(`the session is opened in B during a nudged turn of A${native ? ' that Claude Code compacted' : ''}: A goes on acting, and its continue comes there`, async () => {
    const s = sim()
    const a = await nudged(s)
    if (native) void s.native(a)
    await s.settle()
    s.open('B')
    await s.settle()
    void s.endTurn(a, CLOSING, 60000)
    await works(s, a, 24 * HOUR)
    expect([s.conts().map(x => x.p.name), s.op(), s.broken]).toEqual([['A'], null, []])
  })
}

test('the session is opened in B during the handoff turn before A\'s compaction: that compaction and its continue come in A', async () => {
  const s = sim({})
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  void s.tool(a)
  await s.settle()
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(5000)
  expect(a.turn?.own).toBe(true)
  s.open('B')
  await s.settle()
  void s.tool(a)
  void s.endTurn(a, RECEIPT, 410000)
  await works(s, a, 24 * HOUR)
  expect([s.compacts.map(x => x.p.name), s.conts().map(x => x.p.name), s.broken]).toEqual([['A'], ['A'], []])
})

for (const act of ['nothing', 'an answer', 'a reload after an answer'] as const) {
  test(`A's continue acts on a noted result while the session is opened in B (${act} there): it is acted on once`, async () => {
    const s = sim()
    const a = await noted(s)
    void s.endTurn(a, RECEIPT)
    await s.advance(5000)
    expect([s.conts().length, a.turn?.own]).toEqual([1, true])
    await calls(s, a, 5)
    const b = s.open('B')
    await s.settle()
    if (act !== 'nothing') {
      s.dialog(b, 'agent-1')
      await s.settle()
      s.answer(b, 'agent-1')
      await s.settle()
      expect(s.rec().actor?.pid).toBe(String(b.pid))
      if (act !== 'an answer') s.reload(b)
      await s.settle()
    }
    void s.endTurn(a, 'Did a step.', 60000)
    await works(s, b, HOUR)
    await works(s, a, 24 * HOUR)
    expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
  })
}

test('B opened the session during a turn of A, and A is gone in it: the next opening takes the work over', async () => {
  const s = sim()
  const a = await noted(s)
  s.open('B')
  await s.settle()
  expect(s.rec().actor?.pid).toBe(String(a.pid))
  s.kill(a)
  await s.advance(MIN)
  const c = s.open('C')
  await works(s, c, 24 * HOUR)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['C'], []])
})

test('a message in B takes over from a running turn of A: that turn\'s end leaves nothing to do', async () => {
  const s = sim()
  const a = await nudged(s)
  const b = s.open('B')
  await s.settle()
  await turn(s, b, 60000)
  expect(s.rec().actor?.pid).toBe(String(b.pid))
  void s.endTurn(a, CLOSING, 610000)
  await s.advance(24 * HOUR)
  expect([s.sends.length, s.compacts.length, s.op(), s.broken]).toEqual([0, 0, null, []])
})

test('the person goes on in B while A looks whether its cycle is the last one: A gets no nudge', async () => {
  const s = sim()
  const a = await one(s)
  const b = s.open('B')
  await s.settle()
  void s.prompt(a, 'next step please')
  await s.settle()
  a.tokens = 610000
  void s.tool(a)
  // The last answer before that look: the context's size.
  let usage = 0
  s.at = (l, name) => { if (l === a.load && name === 'session.usage') usage = s.seq }
  while (usage === 0 && (await s.step()));
  s.at = undefined
  await s.rest()
  void s.prompt(b, 'I go on here')
  await s.only(b)
  await s.settle()
  expect([s.rec().actor?.pid, s.w.rowsOf('nudge').length]).toEqual([String(b.pid), 0])
})

// ---- a handoff prompt that Claude Code may hold

test('a menu holds the handoff prompt of a full hour across a reload: the pause\'s resume waits for it', async () => {
  const s = sim({})
  s.w.setAuto({ sends: sent(6) })
  const a = await nudged(s)
  s.menu(a)
  void s.endTurn(a, CLOSING, 610000)
  await s.advance(5000)
  expect(s.sends.map(x => [x.kind, x.at])).toEqual([['handoff', Infinity]])
  s.reload(a)
  a.tokens = 60000
  await s.advance(HOUR)
  expect([s.sends.length, s.broken]).toEqual([1, []])
  a.menu?.close()
  await works(s, a, 24 * HOUR)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('the handoff prompt before a compaction ends in an error of Claude Code: no continue beside it, until the person writes', async () => {
  const s = sim({})
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  s.breaks = () => true
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(5000)
  s.breaks = () => false
  await s.advance(24 * HOUR)
  expect([s.sends.map(x => x.kind), s.compacts.length, s.broken]).toEqual([['handoff'], 1, []])
  await turn(s, a)
  await works(s, a, HOUR)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('Claude Code refuses the handoff prompt: nothing is held, and the continue comes after the compaction', async () => {
  const s = sim({})
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  await calls(s, a, 1)
  s.refuse = text => !text.includes('Continue from Step 1')
  void s.endTurn(a, 'Done with that step.', 410000)
  await works(s, a, HOUR)
  expect([s.sends.map(x => x.kind), s.compacts.length, s.broken]).toEqual([['handoff', 'continue'], 1, []])
})

test('a handoff prompt that went in counts toward no hour', async () => {
  const s = sim({ max_auto_continues_per_hour: 1 })
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  void s.tool(a)
  await s.settle()
  void s.endTurn(a, 'Done with that step.', 410000)
  await works(s, a, 10 * MIN)
  expect([s.sends.map(x => x.kind), s.rec().halt, s.broken]).toEqual([['handoff', 'continue'], null, []])
})

// ---- what arrives after a reload

test('a menu holds a continue across a reload: its turn is a continue\'s, so a short one that ends full starts no compaction', async () => {
  const s = sim()
  const a = await one(s)
  await turn(s, a)
  s.menu(a)
  await s.advance(5000)
  expect(s.conts().map(x => x.at)).toEqual([Infinity])
  s.reload(a)
  await s.settle()
  a.menu?.close()
  await s.settle()
  expect([a.turn?.own, s.rec().turn?.kind]).toEqual([true, 'continue'])
  await calls(s, a, 1)
  void s.endTurn(a, 'Nothing can start: a job is still running.', 610000)
  await s.advance(24 * HOUR)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
})

test('a menu holds the handoff prompt before a compaction across a reload: its turn is that handoff turn, and the compaction and one continue follow', async () => {
  const s = sim({})
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  await calls(s, a, 1)
  s.menu(a)
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(5000)
  s.reload(a)
  await s.settle()
  a.menu?.close()
  await s.settle()
  expect([a.turn?.own, s.rec().turn?.kind, s.rec().turn?.why]).toEqual([true, 'handoff', 'precompact'])
  void s.tool(a)
  void s.endTurn(a, RECEIPT, 410000)
  await works(s, a, 24 * HOUR)
  expect([s.sends.map(x => x.kind), s.compacts.length, s.broken]).toEqual([['handoff', 'continue'], 1, []])
})

test('the plugin reloads during the idle handoff turn, and only then a background result comes into it: one continue acts on it', async () => {
  const s = sim()
  const a = await idles(s, p => turn(s, p, 260000))
  s.reload(a)
  await s.advance(MIN)
  void s.prompt(a, 'result', 'task-notification', false, true)
  await s.settle()
  expect(s.rec().noted).toBeGreaterThan(0)
  s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
  void s.endTurn(a, RECEIPT)
  await works(s, a, 24 * HOUR)
  expect([s.conts().length, s.rec().noted, s.op(), s.broken]).toEqual([1, 0, null, []])
})

// ---- a dialog read back after a reload

/** A dialog is open in a background turn of A, and a continue waits in B, which the person used last; then A's plugin reloads. */
async function askedInA(s: Sim, agent: boolean): Promise<{ a: Proc; b: Proc }> {
  const a = await one(s)
  const b = s.open('B')
  await s.settle()
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  if (agent) s.dialog(a, 'agent-1')
  else s.ask_(a, 'question')
  await s.settle()
  await turn(s, b)
  await s.advance(5000)
  expect([s.rec().actor?.pid, s.op()?.state, s.conts().length]).toEqual([String(b.pid), 'pending', 0])
  s.reload(a)
  await s.settle()
  return { a, b }
}

for (const agent of [false, true]) {
  const whose = agent ? 'an agent\'s' : 'the session\'s own'
  test(`${whose} dialog is open in A across a reload, and another tool call starts and ends there: it stays open, and B sends nothing over it`, async () => {
    const s = sim()
    const { a, b } = await askedInA(s, agent)
    if (agent) void s.agentTool(a, 'agent-1')
    else void s.tool(a)
    await s.settle()
    expect([s.rec().actor?.pid, s.rec().procs.flatMap(x => x.dialogs)]).toEqual([String(b.pid), [agent ? 'agent-1' : 'main']])
    await s.advance(HOUR)
    expect([s.conts().length, s.broken]).toEqual([0, []])
  })

  test(`${whose} dialog is open in A across a reload, and the person answers it: A acts from then on`, async () => {
    const s = sim()
    const { a } = await askedInA(s, agent)
    if (agent) s.answer(a, 'agent-1')
    else a.asks?.(true)
    await s.settle()
    expect([s.rec().actor?.pid, s.op(), s.rec().procs.flatMap(x => x.dialogs)]).toEqual([String(a.pid), null, []])
    await s.advance(HOUR)
    expect([s.conts().length, s.broken]).toEqual([0, []])
  })
}

test('a dialog of the session\'s own is open in A across a reload, and its turn ends with it: B goes on', async () => {
  const s = sim()
  const { a, b } = await askedInA(s, false)
  a.asks = undefined
  void s.endTurn(a, 'Done.', 60000)
  await works(s, b, HOUR)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['B'], []])
})

test('an answer given in A before its record is read again takes no other agent\'s dialog out of it', async () => {
  const s = sim()
  const { a } = await askedInA(s, true)
  // The new load does not get to open the session in the record before another agent's dialog is answered.
  s.fails = verb => (verb === 'open' ? 'none' : undefined)
  s.reload(a)
  await s.settle()
  s.dialog(a, 'agent-2')
  await s.settle()
  s.answer(a, 'agent-2')
  await s.settle()
  expect(s.rec().procs.find(x => x.pid === String(a.pid))?.dialogs).toContain('agent-1')
  await s.advance(HOUR)
  expect([s.conts().length, s.broken]).toEqual([0, []])
})

// ---- a message right as the work that follows a turn goes into the record

test('a message that a hook refuses, at every step from a nudged turn\'s end to its compaction: no continue comes of that turn', { timeoutMs: 30_000 }, async () => {
  for (let n = 0; n < 400; n++) {
    const s = sim()
    const a = await nudged(s)
    void s.endTurn(a, CLOSING, 610000)
    await s.rest()
    let i = 0
    while (s.compacts.length === 0) {
      if (i++ === n) void s.prompt(a, 'wait', 'composer', true)
      if (await s.step()) continue
      const next = s.nextTimer()
      if (next === undefined || i > n + 400) break
      s.t = Math.max(s.t, next)
      s.fire()
    }
    if (i <= n) return
    await s.advance(HOUR)
    expect([n, s.conts().length, s.op(), s.broken]).toEqual([n, 0, null, []])
  }
})

test('a message starts its turn while a second one is refused by a hook, at every step: the record has the turn as the person\'s', { timeoutMs: 30_000 }, async () => {
  for (let n = 0; n < 400; n++) {
    const s = sim()
    const a = await one(s)
    void s.prompt(a, 'result', 'task-notification')
    await s.settle()
    void s.prompt(a, 'next step please')
    await s.settle()
    void s.tool(a)
    await s.settle()
    void s.endTurn(a, 'Done with that step.', 60000)
    let i = 0
    for (; i === n || (await s.step()); i++) if (i === n) void s.prompt(a, 'wait', 'composer', true)
    if (i <= n) return
    expect([n, a.turn?.text, s.rec().procs[0]?.turn, s.broken]).toEqual([n, 'next step please', 1, []])
  }
})

for (const what of ['a draft typed right after the record\'s yes', 'the record\'s yes that nobody hears'] as const) {
  test(`the handoff prompt before a compaction is not given to Claude Code (${what}): it goes out a minute later, and the continue after it`, async () => {
    const s = sim({})
    const a = await one(s)
    void s.prompt(a, 'next step please')
    await s.settle()
    await calls(s, a, 1)
    let once = true
    if (what.startsWith('a draft')) s.at = (_, name) => {
      if (name !== 'helper auto authorise answer' || !once) return
      once = false
      s.type(a, 'half a thought')
    }
    else s.fails = verb => (verb === 'authorise' ? 'mute' : undefined)
    void s.endTurn(a, 'Done with that step.', 410000)
    await s.advance(5000)
    expect(s.sends.length).toBe(0)
    s.type(a, '')
    s.fails = () => undefined
    await works(s, a, HOUR)
    expect([s.sends.map(x => x.kind), s.compacts.length, s.broken]).toEqual([['handoff', 'continue'], 1, []])
  })
}

// ---- a person's own turn that made no tool call

/** The person's prompt `text` opens a turn of A, which makes `n` calls and ends full on `answer`; a handoff turn before the compaction ends too. */
async function asked(s: Sim, text: string, answer: string, n = 0, reload = false): Promise<Proc> {
  const a = await one(s)
  void s.prompt(a, text)
  await s.settle()
  await calls(s, a, n)
  if (reload) s.reload(a)
  await s.settle()
  void s.endTurn(a, answer, 410000)
  await s.advance(5000)
  if (a.turn?.own && !a.turn.text.includes('Continue from Step 1')) {
    void s.tool(a)
    void s.endTurn(a, RECEIPT, 410000)
  }
  await s.advance(5000)
  return a
}

for (const options of [CODE, {}]) {
  const how = 'precompact_turn' in options ? '' : ' (with a handoff turn before the compaction)'
  for (const [text, answer] of [['stop', STOPPED], ['What does bin/test do?', 'It runs the unit tests.']] as const) {
    test(`"${text}" as a prompt of its own, answered with no tool call at a full context: compacted, and no continue${how}`, async () => {
      const s = sim(options)
      await asked(s, text, answer)
      await s.advance(24 * HOUR)
      expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([1, 0, null, []])
    })
  }

  test(`a person's turn that made one tool call and has no block: the continue comes after its compaction${how}`, async () => {
    const s = sim(options)
    await asked(s, 'next step please', 'Did a step.', 1)
    expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
  })

  test(`a person's turn with no tool call that closes on the block: the continue comes${how}`, async () => {
    const s = sim(options)
    await asked(s, 'where are you?', CLOSING)
    expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
  })

  test(`"stop" as a prompt of its own, and the plugin reloads in that turn: no continue${how}`, async () => {
    const s = sim(options)
    await asked(s, 'stop', STOPPED, 0, true)
    await s.advance(24 * HOUR)
    expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 0, []])
  })
}

test('a background result\'s turn with no tool call: the continue comes after its compaction', async () => {
  const s = sim()
  const a = await one(s)
  await turn(s, a, 410000, 'task-notification', 'Noted.', 0)
  await s.advance(5000)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
})

test('"stop" as a prompt of its own; a background result then comes into the idle handoff turn: one continue acts on it', async () => {
  const s = sim()
  const a = await idles(s, p => turn(s, p, 260000, 'composer', STOPPED, 0))
  void s.prompt(a, 'result', 'task-notification', false, true)
  await s.settle()
  void s.endTurn(a, RECEIPT)
  await works(s, a, MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('a menu holds the handoff prompt before a compaction across a reload, and its turn starts only after an Esc of the person: no continue', async () => {
  const s = sim({})
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  await calls(s, a, 1)
  s.menu(a)
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(5000)
  expect(s.sends.map(x => [x.kind, x.at])).toEqual([['handoff', Infinity]])
  s.reload(a)
  await s.settle()
  void s.prompt(a, 'next step please')
  await s.settle()
  await calls(s, a, 1)
  a.menu?.close()
  await s.settle()
  void s.endTurn(a, '', 410000, 'aborted')
  await s.settle()
  expect(a.turn?.own).toBe(true)
  void s.endTurn(a, RECEIPT, 410000)
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
})

test('a message arrives at every step of a nudged turn\'s end: the record hears of all that follows, and the next turn\'s continue comes', { timeoutMs: 30_000 }, async () => {
  for (let n = 0; n < 14; n++) {
    const s = sim()
    const a = await one(s)
    void s.prompt(a, 'next step please')
    await s.settle()
    await calls(s, a, 1)
    void s.endTurn(a, 'Done with that step.', 410000)
    for (let i = 0; i < n; i++) await s.step()
    void s.prompt(a, 'also look at the log')
    await s.settle()
    await calls(s, a, 1)
    void s.endTurn(a, 'Done with that step.', 410000)
    await s.advance(5000)
    expect([n, s.compacts.length, s.conts().length, s.broken]).toEqual([n, 1, 1, []])
  }
})

for (const verb of ['turn', 'done', 'there'] as const) {
  test(`the helper refuses a fact as malformed (${verb}): it is dropped with a row, and what comes behind it is told`, async () => {
    const s = sim()
    const a = await one(s)
    let n = 0
    s.fails = v => (v === verb && n++ === 0 ? 'malformed' : undefined)
    if (verb === 'there') {
      s.type(a, 'dra')
      await s.settle()
      s.type(a, '')
    }
    await turn(s, a, 60000)
    await turn(s, a)
    await s.advance(5000)
    expect([n > 0, s.compacts.length, s.conts().length, s.broken]).toEqual([true, 1, 1, []])
    expect(s.w.rowsOf('helper_missing').map(r => [r.stage, r.error_class])).toEqual([['auto', 'exit-64']])
  })
}

for (const reloads of [0, 1, 2]) {
  test(`"stop" waits behind a running turn, and the plugin reloads ${reloads} times in that one: ${reloads === 0 ? 'its turn is the person\'s, so no continue comes' : 'whose it is nobody can tell, so one continue comes, and no second one'}`, async () => {
    const s = sim()
    const a = await one(s)
    void s.prompt(a, 'next step please')
    await s.settle()
    await calls(s, a, 1)
    void s.prompt(a, 'stop')
    await s.settle()
    for (let i = 0; i < reloads; i++) {
      s.reload(a)
      await s.settle()
    }
    void s.endTurn(a, 'Done with that step.', 60000)
    await s.settle()
    expect([a.turn?.text, s.rec().turn?.kind]).toEqual(['stop', reloads === 0 ? 'person' : 'other'])
    void s.endTurn(a, 'Stopped.', 410000)
    await works(s, a, 24 * HOUR, 0, 410000)
    expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([1, reloads === 0 ? 0 : 1, null, []])
  })
}

for (const reloads of [0, 1, 2]) {
  test(`a turn a message led ends on "Stopped.", a menu holds the handoff prompt after it, and the plugin reloads ${reloads} times: no continue`, async () => {
    const s = sim({})
    const a = await one(s)
    void s.prompt(a, 'next step please')
    await s.settle()
    await calls(s, a, 1)
    void s.prompt(a, 'Stop here. Do not continue.', 'composer', false, true)
    await s.settle()
    s.menu(a)
    void s.endTurn(a, 'Stopped.', 410000)
    await s.advance(5000)
    for (let i = 0; i < reloads; i++) {
      s.reload(a)
      await s.settle()
    }
    a.menu?.close()
    await s.settle()
    expect([a.turn?.own, s.rec().turn?.kind, s.rec().turn?.led]).toEqual([true, 'handoff', 1])
    void s.endTurn(a, RECEIPT, 410000)
    await s.advance(24 * HOUR)
    expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([1, 0, null, []])
  })
}

test('the plugin reloads in a person\'s turn after its first tool call: the continue comes', async () => {
  const s = sim()
  const a = await one(s)
  void s.prompt(a, 'next step please')
  await s.settle()
  await calls(s, a, 1)
  s.reload(a)
  await s.settle()
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(5000)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
})

test('a question joins a nudged turn of a full hour, and a background result comes into the handoff turn after it: the pause resumes at its time and acts on it, once', async () => {
  const s = sim({})
  s.w.setAuto({ sends: sent(6) })
  const a = await nudged(s)
  void s.prompt(a, 'Where are we?', 'composer', false, true)
  await s.settle()
  void s.endTurn(a, 'Two of five parts are done.', 610000)
  await s.advance(5000)
  expect([a.turn?.own, s.rec().turn?.kind, s.rec().halt?.held, s.op()]).toEqual([true, 'handoff', 1, null])
  void s.prompt(a, 'result', 'task-notification', false, true)
  await s.settle()
  const t0 = s.t
  void s.endTurn(a, RECEIPT, 610000)
  await works(s, a, 25 * HOUR)
  expect([s.rec().noted, s.rec().halt, s.conts().filter(x => x.id !== '').map(x => x.kind), s.broken]).toEqual([0, null, ['resume'], []])
  expect((s.conts()[0]?.at ?? 0) - t0 >= 15 * MIN).toBe(true)
})

for (const what of ['compaction', 'idle'] as const) {
  test(`the session is opened in B while a menu in A holds the handoff prompt (${what}): A goes on acting, and one continue comes there`, async () => {
    const s = sim({})
    if (what === 'idle') idleTurns(s)
    const a = await one(s)
    await turn(s, a, what === 'idle' ? 260000 : 60000)
    if (what === 'compaction') {
      void s.prompt(a, 'next step please')
      await s.settle()
      await calls(s, a, 1)
    }
    s.menu(a)
    if (what === 'compaction') void s.endTurn(a, 'Done with that step.', 410000)
    await s.advance(what === 'idle' ? 49 * MIN + 1000 : 5000)
    expect(s.sends.map(x => [x.kind, x.at])).toEqual([['handoff', Infinity]])
    s.open('B')
    await s.advance(MIN)
    a.menu?.close()
    await s.settle()
    expect([a.turn?.own, s.rec().turn?.kind]).toEqual([true, 'handoff'])
    if (what === 'idle') {
      void s.prompt(a, 'result', 'task-notification', false, true)
      await s.settle()
    }
    void s.tool(a)
    void s.endTurn(a, RECEIPT)
    await works(s, a, 24 * HOUR)
    expect([s.compacts.length, s.conts().map(x => x.p.name), s.broken]).toEqual([what === 'idle' ? 0 : 1, ['A'], []])
  })
}

test('the session is opened in B while a menu in A holds the handoff prompt, and A is then gone, or the person writes in B: the session goes on there', async () => {
  for (const gone of [true, false]) {
    const s = sim({})
    const a = await one(s)
    void s.prompt(a, 'next step please')
    await s.settle()
    await calls(s, a, 1)
    s.menu(a)
    void s.endTurn(a, 'Done with that step.', 410000)
    await s.advance(5000)
    const b = s.open('B')
    await s.advance(MIN)
    if (gone) s.kill(a)
    await turn(s, b, 410000)
    if (!gone) a.menu?.close()
    await s.advance(5000)
    if (b.turn) void s.endTurn(b, RECEIPT)
    await works(s, b, HOUR)
    expect([gone, s.rec().actor?.pid, s.conts().map(x => x.p.name), s.broken]).toEqual([gone, String(b.pid), ['B'], []])
  }
})

test('the person leaves with /clear at every step of a load\'s start: the session they left is not opened after its end', { timeoutMs: 30_000 }, async () => {
  const wrong: unknown[] = []
  for (let n = 0; ; n++) {
    const s = sim()
    const a = s.open('A')
    let ran = 0
    while (ran < n && (await s.step())) ran++
    if (ran < n) break
    // The start's call under way is slow: the end of the conversation overtakes it.
    s.hold()
    void s.clear(a, SID_B)
    await s.advance(1000)
    void s.prompt(a, 'next step please')
    await s.settle()
    s.held.clear()
    await s.advance(5 * MIN)
    const left = s.rec().procs.length
    if (left > 0 || s.rec(SID_B).actor?.pid !== String(a.pid) || s.broken.length > 0) wrong.push([n, left, s.broken])
  }
  expect(wrong).toEqual([])
})

test('Esc in the handoff turn before a compaction, and the plugin reloads at every step after it: nothing goes on once the record has the Esc', { timeoutMs: 30_000 }, async () => {
  const wrong: unknown[] = []
  for (let n = 0; ; n++) {
    const s = sim({})
    const a = await one(s)
    await turn(s, a, 410000)
    await s.advance(5000)
    expect([a.turn?.own, s.rec().turn?.kind]).toEqual([true, 'handoff'])
    void s.endTurn(a, '', a.tokens, 'aborted')
    let ran = 0
    while (ran < n && (await s.step())) ran++
    if (ran < n) break
    const told = s.rec().acted === T0 ? false : s.acts.some(x => x.how === 'Esc' && x.told !== undefined)
    s.reload(a)
    await s.advance(3 * HOUR)
    if ((told && s.conts().length > 0) || s.broken.length > 0) wrong.push([n, s.conts().length, s.broken])
  }
  expect(wrong).toEqual([])
})

test('the helper gives no answer at the end of a turn that starts a pause, and "stop" comes at every step of that end: the pause does not resume over it', { timeoutMs: 30_000 }, async () => {
  const wrong: unknown[] = []
  for (let n = 0; ; n++) {
    const s = sim()
    const a = await one(s)
    s.w.setAuto({ refills: [{ turns: 1, refilled: 1 }, { turns: 0, refilled: null }] })
    void s.prompt(a, 'result', 'task-notification')
    await s.settle()
    await calls(s, a, 1)
    s.w.helperDown = true
    void s.endTurn(a, 'Handled it.', 410000)
    let ran = 0
    while (ran < n && (await s.step())) ran++
    if (ran < n) break
    void s.prompt(a, 'stop')
    await s.settle()
    s.w.helperDown = false
    await s.advance(2 * MIN)
    void s.endTurn(a, 'Stopped.', 410000)
    await s.advance(24 * HOUR)
    if (s.conts().length > 0 || s.broken.length > 0) wrong.push([n, s.rec().halt?.reason, s.conts().length, s.broken])
  }
  expect(wrong).toEqual([])
})

test('a person\'s message goes into a turn, a background result waits behind it, and the plugin reloads there: the result\'s turn is not taken for theirs, so its continue comes', async () => {
  const s = sim()
  const a = await nudged(s)
  void s.prompt(a, 'also look at the log', 'composer', false, true)
  await s.settle()
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  s.reload(a)
  await s.settle()
  void s.endTurn(a, 'The log is clean.', 60000)
  await s.settle()
  expect([a.turn?.text, s.rec().turn?.kind]).toEqual(['result', 'other'])
  void s.endTurn(a, 'Noted.', 410000)
  await s.advance(5000)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
})

test('a message waits behind a running turn while more results than the plugin keeps come: its turn is the person\'s, so no other place sends over it', async () => {
  const s = sim()
  const a = await one(s)
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  await calls(s, a, 1)
  void s.prompt(a, 'stop')
  await s.settle()
  for (let i = 0; i < 6; i++) {
    void s.prompt(a, 'result ' + String(i), 'task-notification', false, i % 2 === 0)
    await s.settle()
  }
  void s.endTurn(a, 'Done with that step.', 60000)
  await s.settle()
  expect([a.turn?.text, s.rec().turn?.kind, s.rec().procs.map(x => x.turn)]).toEqual(['stop', 'person', [1]])
})

test('five turns of background results start before a message that waits: its turn is still the person\'s', async () => {
  const s = sim()
  const a = await one(s)
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  for (let i = 0; i < 5; i++) {
    void s.prompt(a, 'result ' + String(i), 'task-notification')
    await s.settle()
  }
  void s.prompt(a, 'stop')
  await s.settle()
  for (let i = 0; i < 6; i++) {
    void s.endTurn(a, 'Noted.', 60000)
    await s.settle()
  }
  expect([a.turn?.text, s.rec().turn?.kind]).toEqual(['stop', 'person'])
})

// ---- what an automatic prompt says, and what follows its turn

test('every continue and resume says near its start to stop when the person asked for that; one after a message into the last turn says that too', async () => {
  const s = sim()
  const a = await nudged(s)
  await joins(s, a, 'also look at the log')
  void s.endTurn(a, CLOSING, 610000)
  await s.advance(5000)
  expect(s.conts().map(x => [x.text.includes(ASKED), x.text.indexOf(ASKED) < x.text.indexOf('Continue from Step 1'), x.text.includes(WROTE)])).toEqual([[true, true, true]])
  // The turn after that has no message in it.
  await own(s, a)
  await s.advance(HOUR)
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  await calls(s, a, 1)
  void s.endTurn(a, 'Handled it.', 410000)
  await s.advance(5000)
  expect(s.conts().map(x => x.text.includes(WROTE))).toEqual([true, false])
  const p = sim()
  await paused(p)
  await p.advance(20 * MIN)
  expect([p.conts().map(x => [x.kind, x.text.includes(ASKED), x.text.includes(WROTE)]), p.broken]).toEqual([[['resume', true, false]], []])
})

for (const [what, n, resumes] of [['no tool call', 0, 0], ['no tool call and has the block', 0, 0], ['one tool call', 1, 1], ['one tool call, before a reload', 1, 1], ['no tool call, takes in a message and has the block', 0, 1]] as const) {
  test(`a pause begins inside a continue's turn that makes ${what}: ${resumes} resume`, async () => {
    const s = sim()
    const a = await one(s)
    await turn(s, a)
    await s.advance(5000)
    expect([a.turn?.own, s.conts().length]).toEqual([true, 1])
    s.w.setAuto({ ...s.rec(), nonok: 1 })
    s.w.summaryMode = 'unshaped'
    if (what.includes('message')) await joins(s, a, 'also look at the log')
    void s.native(a)
    await s.settle()
    s.w.summaryMode = 'ok'
    await calls(s, a, n)
    if (what.includes('reload')) s.reload(a)
    await s.settle()
    void s.endTurn(a, what.includes('block') ? CLOSING : 'Nothing can start: a job is still running.', 60000)
    await works(s, a, 24 * HOUR)
    expect([s.conts().length - 1, s.op(), s.broken]).toEqual([resumes, null, []])
  })
}

test('a continue\'s turn with no tool call that has the block, at a full context: nothing follows it', async () => {
  for (const reload of [false, true]) {
    const s = sim()
    const a = await one(s)
    await turn(s, a)
    await s.advance(5000)
    if (reload) s.reload(a)
    await s.settle()
    void s.endTurn(a, 'You asked me to stop.\n' + CLOSING, 610000)
    await s.advance(24 * HOUR)
    expect([reload, s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([reload, 1, 1, null, []])
  }
})

/** An automatic prompt that is not answered with work is the last one, whatever kind it is. */
for (const [what, n, conts] of [
  ['with no tool call', 0, 0], ['with no tool call but the block', 0, 0], ['with no tool call, after a reload in it', 0, 0], ['with no tool call, and Claude Code compacts in it', 0, 0],
  ['with no tool call, and a menu had held its prompt over a reload', 0, 0], ['after one tool call, and a menu had held its prompt over a reload', 1, 1],
  ['with no tool call, and it noted a background result', 0, 1], ['after one tool call', 1, 1], ['after one tool call and a reload', 1, 1],
] as const) {
  test(`the handoff turn before a compaction ends ${what}: the compaction runs, and ${conts} continue follows`, async () => {
    const s = sim({})
    const a = await one(s)
    if (what.includes('menu')) s.menu(a)
    await turn(s, a)
    await s.advance(5000)
    expect(s.sends.map(x => x.kind)).toEqual(['handoff'])
    if (what.includes('menu')) {
      s.reload(a)
      await s.settle()
      a.menu?.close()
      await s.settle()
    } else if (what.includes('reload') && n === 0) s.reload(a)
    await s.settle()
    await calls(s, a, n)
    if (what.includes('noted')) void s.prompt(a, 'result', 'task-notification', false, true)
    if (what.endsWith('a reload') && n > 0) s.reload(a)
    if (what.includes('compacts in')) void s.native(a)
    await s.settle()
    void s.endTurn(a, what.includes('block') ? CLOSING : STOPPED, what.includes('compacts in') ? 60000 : 410000)
    await works(s, a, 24 * HOUR)
    expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([what.includes('compacts in') ? 0 : 1, conts, null, []])
  })
}

for (const n of [0, 1]) {
  test(`the plugin reloads right at the end of the handoff turn before a compaction, which made ${n} tool calls: ${n} continue`, async () => {
    const s = sim({})
    const a = await one(s)
    await turn(s, a)
    await s.advance(5000)
    await calls(s, a, n)
    void s.endTurn(a, STOPPED, 60000)
    await s.rest()
    s.reload(a)
    await works(s, a, 24 * HOUR)
    expect([s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([0, n, null, []])
  })
}

for (const [n, handoffs] of [[0, 0], [1, 1]] as const) {
  test(`idle compaction is off, and a continue's turn makes ${n} tool calls: ${handoffs} idle handoff turn after it`, async () => {
    const s = sim()
    idleTurns(s)
    const a = await one(s)
    await turn(s, a)
    await s.advance(5000)
    expect(s.conts().length).toBe(1)
    await own(s, a, n, 300000, 'Nothing can start: a job is still running.')
    await s.advance(24 * HOUR)
    expect([s.sends.filter(x => x.kind === 'handoff').length, s.broken]).toEqual([handoffs, []])
  })
}

test('a reload in a continue\'s turn: the calls after it are counted from those before it, so the fourth one is the first that brings a nudge', async () => {
  for (const [before, after] of [[0, 3], [0, 4], [1, 2], [4, 0]] as const) {
    const s = sim()
    const a = await one(s)
    await turn(s, a)
    await s.advance(5000)
    await calls(s, a, before)
    s.reload(a)
    await s.settle()
    a.tokens = 610000
    await calls(s, a, after)
    expect([before, after, s.rec().turn?.calls, s.w.rowsOf('nudge').length]).toEqual([before, after, before + after > 3 ? 4 : 1, after > 3 ? 1 : 0])
  }
})

// ---- the checkpoint, and what is older than it

test('a turn ends full on the block and a heading that asks, and the summary after it waits for the person: the work goes on', async () => {
  const s = sim()
  const a = await one(s)
  s.w.resumeHere = BLOCKED
  await turn(s, a, 410000, 'composer', CLOSING + '\n\n## Which of these next?\n- the docs\n- the push')
  await works(s, a, HOUR)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
})

for (const [what, answer, after] of [['a full stop', CLOSING, 1], ['a question', CLOSING + '\n\nShall I also update the docs?', 1], ['a question and no block', 'Shall I also update the docs?', 0]] as const) {
  test(`a turn that was told that the work goes on is not compacted, and ends on ${what}: ${after} continue`, async () => {
    for (const native of [false, true]) {
      const s = sim()
      const a = await nudged(s)
      if (native) {
        // The summary is from before the message: it says that all is done.
        s.w.resumeHere = FINISHED
        void s.native(a)
        await s.settle()
        s.w.resumeHere = WORK
      }
      await joins(s, a, 'also run the tests')
      void s.endTurn(a, answer, 60000)
      await works(s, a, 24 * HOUR)
      expect([native, s.conts().length, s.op(), s.broken]).toEqual([native, after, null, []])
    }
  })
}

test('a pause waits after a summary that says finished, and a background result\'s turn then ends on the block and a question: the resume comes, after a reload too', async () => {
  for (const reload of [false, true]) {
    const s = sim()
    s.w.setAuto({ sends: sent(6) })
    s.w.resumeHere = FINISHED
    const a = await nudged(s)
    void s.endTurn(a, CLOSING, 610000)
    await s.advance(5000)
    await own(s, a, 1, 610000)
    await s.advance(5000)
    expect([s.compacts.length, s.op()?.kind, s.op()?.left]).toEqual([1, 'resume', 'finished'])
    await turn(s, a, 60000, 'task-notification', CLOSING + '\n\nShall I also update the docs?')
    if (reload) s.reload(a)
    await works(s, a, 24 * HOUR)
    expect([reload, s.conts().length, s.op(), s.broken]).toEqual([reload, 1, null, []])
  }
})

for (const [end, tokens, compacts] of [['full', 610000, 1], ['small', 60000, 0]] as const) {
  for (const [stop, conts] of [[false, 1], [true, 0]] as const) {
    test(`a turn is nudged in a pause, a message ends that pause, and the turn ends ${end} on ${stop ? '"Stopped."' : 'the block'}: ${conts} continue, and no handoff turn`, async () => {
      const s = sim({})
      const a = await one(s)
      s.w.setAuto({ ...s.rec(), halt: { reason: 'thrash', since: s.t, spent: 0, held: 0, cycle: 0 } })
      void s.prompt(a, 'result', 'task-notification')
      await s.settle()
      a.tokens = 610000
      await calls(s, a, 1)
      expect(s.w.rowsOf('nudge').map(r => r.last_cycle)).toEqual(['thrash'])
      await joins(s, a, stop ? STOP : 'also look at the log')
      expect(s.rec().halt).toBe(null)
      void s.endTurn(a, stop ? STOPPED : CLOSING, tokens)
      await works(s, a, 24 * HOUR)
      expect([s.sends.filter(x => x.kind === 'handoff').length, s.compacts.length, s.conts().length, s.op(), s.broken]).toEqual([0, compacts, conts, null, []])
    })
  }
}

test('a message that a hook refuses joins a nudged turn: the continue does not tell of it', async () => {
  const s = sim()
  const a = await nudged(s)
  void s.prompt(a, 'also look at the log', 'composer', true, true)
  await s.settle()
  void s.endTurn(a, CLOSING, 60000)
  await works(s, a, MIN)
  expect([s.conts().map(x => x.text.includes(WROTE)), s.broken]).toEqual([[false], []])
})

for (const [what, summary, conts] of [['waits for the person', BLOCKED, 0], ['has a free step', WORK, 1]] as const) {
  test(`Claude Code compacts in a nudged turn and its summary ${what}; then a question runs out of time, and the turn ends on the block: ${conts} continue`, async () => {
    const s = sim()
    const a = await nudged(s)
    s.w.resumeHere = summary
    void s.native(a)
    await s.settle()
    s.ask_(a, 'question')
    await s.settle()
    a.asks?.(false)
    await s.settle()
    void s.endTurn(a, CLOSING, 60000)
    await works(s, a, 24 * HOUR)
    expect([s.conts().length, s.op(), s.broken]).toEqual([conts, null, []])
  })
}

/** Its next full turn is the second one in a row: the session pauses for a loop. */
async function looping(s: Sim): Promise<Proc> {
  const a = await one(s)
  s.w.setAuto({ refills: [{ turns: 1, refilled: 1 }, { turns: 0, refilled: null }] })
  return a
}

for (const n of [1, 3]) {
  test(`a message joins the turn of the resume after a loop, which makes ${n} tool calls and ends full on the block: the work goes on; without the message it does not`, async () => {
    for (const joined of [true, false]) {
      const s = sim()
      const a = await looping(s)
      await turn(s, a, 610000, 'task-notification')
      expect(s.rec().halt?.reason).toBe('thrash')
      await s.advance(17 * MIN)
      expect(s.conts().map(x => x.kind)).toEqual(['resume'])
      await calls(s, a, n)
      if (joined) await joins(s, a, 'also check the logs')
      void s.endTurn(a, CLOSING, 615000)
      await works(s, a, 24 * HOUR)
      expect([joined, s.conts().length > 1, s.broken]).toEqual([joined, joined, []])
    }
  })
}

for (const [what, native] of [['the compaction after it fails', false], ['Claude Code compacts in it', true]] as const) {
  test(`a message joins the handoff turn before a compaction, which ends on the block, and ${what}: one continue`, async () => {
    const s = sim({})
    const a = await one(s)
    await turn(s, a)
    await s.advance(5000)
    expect(s.sends.map(x => x.kind)).toEqual(['handoff'])
    await joins(s, a, 'also look at the log')
    await calls(s, a, 2)
    if (native) void s.native(a)
    else s.w.compactMode = 'reject'
    await s.settle()
    void s.endTurn(a, CLOSING, native ? 60000 : 410000)
    await works(s, a, 24 * HOUR)
    expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
  })
}

test('a message joins an idle handoff turn, which ends on the block: it was told of no more work, so no continue comes, as after any turn of theirs', async () => {
  const s = sim()
  const a = await idles(s, p => turn(s, p, 260000))
  await joins(s, a, 'also look at the log')
  await calls(s, a, 2)
  void s.endTurn(a, CLOSING, 100000)
  await works(s, a, 12 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
})

test('a question runs out of time in the turn that starts a pause for a loop: the pause does not resume over it, though the turn ends on the block', async () => {
  const s = sim()
  const a = await looping(s)
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  s.ask_(a, 'question')
  await s.settle()
  a.asks?.(false)
  await s.settle()
  void s.endTurn(a, CLOSING, 410000)
  await s.settle()
  expect([s.rec().halt?.reason, s.op()?.left]).toEqual(['thrash', 'asks-user'])
  await works(s, a, 24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
})

// ---- whose turn it is, and whose timer

test('the plugin reloads in B while a person\'s prompt waits there: nothing goes out in A over its turn', async () => {
  const s = sim({})
  const a = await one(s)
  const b = s.open('B')
  await s.settle()
  void s.prompt(b, 'result', 'task-notification')
  await s.settle()
  await calls(s, b, 1)
  void s.prompt(b, 'next step please')
  await s.settle()
  s.reload(b)
  await s.settle()
  void s.endTurn(b, 'Noted.', 60000)
  await s.settle()
  expect([b.turn?.text, s.rec().turn?.kind, s.rec().procs.find(x => x.pid === String(b.pid))?.turn]).toEqual(['next step please', 'other', 1])
  // They go on in A.
  await turn(s, a, 410000)
  await s.advance(HOUR)
  expect([s.sends.length, s.broken]).toEqual([0, []])
  await calls(s, b, 1)
  void s.endTurn(b, 'Done with that step.', 60000)
  await s.settle()
  expect(s.rec().procs.map(x => x.turn)).toEqual([0, 0])
})

test('a person writes right after /resume, and an agent\'s dialog closes: the record still has their turn', async () => {
  const s = sim()
  const a = await one(s)
  await turn(s, a, 60000)
  void s.clear(a, SID_B, 'resume')
  await s.advance(1000)
  void s.prompt(a, 'next step please')
  await s.settle()
  s.dialog(a, 'agent-1')
  await s.settle()
  s.answer(a, 'agent-1')
  await s.settle()
  expect(s.rec(SID_B).procs.map(x => [x.turn, x.dialogs])).toEqual([[1, []]])
})

test('/resume while a resume is on its way out, whose calls answer late: what waits in the next conversation still comes', { timeoutMs: 30_000 }, async () => {
  const lost: unknown[] = []
  for (let n = 0; ; n++) {
    const s = sim()
    s.w.setAuto({ sends: sent(6) }, SID_B)
    const b = s.open('B', SID_B)
    await s.settle()
    await turn(s, b)
    await s.advance(5000)
    s.kill(b)
    const a = await paused(s)
    s.t = s.op()?.due ?? s.t
    for (let ran = 0; ran < n && s.submits === 0;) {
      if (await s.step()) ran++
      else {
        s.t = Math.max(s.t, s.nextTimer() ?? s.t)
        s.fire()
        await s.rest()
      }
    }
    if (s.submits > 0) break
    s.hold()
    void s.clear(a, SID_B, 'resume')
    const types = (): void => {
      s.type(a, 'half a thought')
      s.type(a, '')
    }
    // The next conversation opens with its first event; then the old one's call answers at last. (Its end may have waited for that.)
    await s.advance(1000)
    types()
    await s.advance(10000)
    s.held.clear()
    await s.settle()
    types()
    await works(s, a, HOUR)
    if (s.conts(SID_B).length !== 1 || s.broken.length > 0) lost.push([n, s.conts(SID_B).length, s.broken])
  }
  expect(lost).toEqual([])
})

// ---- a session that was left, and facts told late

test('the person leaves B with /clear at every step of its start, and writes nothing after it: the session they left is not opened, and its pause goes on in A', { timeoutMs: 30_000 }, async () => {
  const wrong: unknown[] = []
  for (let n = 0; ; n++) {
    const s = sim()
    const a = await paused(s)
    const b = s.open('B')
    let ran = 0
    while (ran < n && (await s.step())) ran++
    if (ran < n) break
    s.hold()
    void s.clear(b, SID_B)
    await s.advance(1000)
    s.held.clear()
    await s.settle()
    const [rows, stays] = [s.w.rows.length, s.rec().procs.some(x => x.pid === String(b.pid))]
    await works(s, a, 24 * HOUR)
    const opened = s.steps.some(x => x.includes(' B open ') && x.includes('acts 1001'))
    const dropped = s.w.rows.slice(rows).filter(r => String(r.result).startsWith('skipped:') || r.ev === 'skip').length
    // (Opened there before it was left, the session's work ended with it.)
    if (stays || (!opened && s.conts().length === 0) || dropped > 1 || s.broken.length > 0) wrong.push([n, stays, opened, s.conts().length, dropped, s.broken])
  }
  expect(wrong).toEqual([])
})

test('the conversation changes and nobody tells the plugin: what waits is tried once, not every minute', async () => {
  const s = sim()
  const a = await paused(s)
  a.sid = SID_B
  const rows = s.w.rows.length
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.w.rows.slice(rows).filter(r => r.ev === 'submit_dropped').length]).toEqual([0, 1])
})

test('the record hears of a pause only with the message that came after it: the message ends the pause, and the work goes on after its turn', async () => {
  const s = sim()
  const a = await one(s)
  s.w.setAuto({ refills: [{ turns: 1, refilled: 1 }, { turns: 0, refilled: null }] })
  void s.prompt(a, 'result', 'task-notification')
  await s.settle()
  await calls(s, a, 1)
  s.w.helperDown = true
  void s.endTurn(a, 'Handled it.', 410000)
  await s.advance(5000)
  void s.prompt(a, 'next step please')
  await s.settle()
  s.w.helperDown = false
  await s.advance(2 * MIN)
  expect([s.rec().halt, s.rec().refills]).toEqual([null, []])
  await calls(s, a, 1)
  void s.endTurn(a, CLOSING, 410000)
  await s.advance(5000)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})
