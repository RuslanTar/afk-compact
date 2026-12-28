// What a second review of automatic continues reproduced, with the plugin loaded once or more on
// one session (loads.test.ts). Its finding's name (B, S, M) is in each test's. `s.broken` is what the
// plugin did against a rule: a send over a person, into another conversation, twice, over a cap.
import { expect, test } from 'claude-code/testing'
import { SID_A, SID_B, T0 } from './harness.test'
import type { Proc } from './loads.test'
import { HOUR, MIN, PUBLISHED, RECEIPT, Sim } from './loads.test'

const CODE = { precompact_turn: 'false' }
const FINISHED = 'Status: finished\nStep 1: none\nGate: none\n## Next steps\n1. run `bin/test` · done\n'

/** `n` continues in the last hour, the oldest `first` minutes old. */
const sent = (n: number, first = 50) => Array.from({ length: n }, (_, i) => ({ id: `old-${i}`, kind: 'continue' as const, at: T0 - (first - i) * MIN, day: 0, open: 0 }))

function sim(options: Record<string, unknown> = CODE): Sim {
  const s = new Sim()
  s.options = options
  return s
}

/** A turn of a person's (or, by `kind`, one a background result opens), ended at `tokens`. */
async function turn(s: Sim, p: Proc, tokens = 410000, kind = 'composer', calls = 0): Promise<void> {
  void s.prompt(p, kind === 'composer' ? 'next step please' : 'result ' + String(s.seq), kind)
  await s.settle()
  for (let i = 0; i < calls; i++) {
    void s.tool(p)
    await s.settle()
  }
  void s.endTurn(p, 'Done with that step.', tokens)
  await s.settle()
}

/** A (alone) is at a full hour: its compaction's continue becomes a pause of 15 minutes. */
async function paused(s: Sim): Promise<Proc> {
  s.w.setAuto({ sends: sent(6) })
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  await s.advance(5000)
  expect([s.rec().halt?.reason, s.op()?.kind, s.conts().length]).toEqual(['cap', 'resume', 0])
  return a
}

/** What waits comes due: its timer has fired, and nothing it asked for is settled yet. */
async function comesDue(s: Sim): Promise<void> {
  await s.advance((s.op()?.due ?? 0) - s.t - 1000)
  s.t += 2000
  s.fire()
}

/** The turn the plugin's last submit opened ends, after `calls` tool calls. */
async function own(s: Sim, p: Proc, calls = 5, tokens = 100000, answer = 'Did a step.'): Promise<void> {
  await s.settle()
  expect(p.turn?.own).toBe(true)
  for (let i = 0; i < calls; i++) {
    void s.tool(p)
    await s.settle()
  }
  void s.endTurn(p, answer, tokens)
  await s.settle()
}

// ---- B1: a person's act in any load ends what waits

for (const act of ['message', 'esc'] as const) {
  test(`B1: A has its place for the pause's resume; B takes the session over and gets a person's ${act}: A sends nothing, nor does B`, async () => {
    const s = sim()
    const a = await paused(s)
    void s.prompt(a, 'result', 'task-notification')
    await s.settle()
    void s.endTurn(a, 'Handled it.', 60000)
    await comesDue(s)
    await s.until(a, 'helper auto authorise')
    const b = s.open('B')
    await s.only(b)
    if (act === 'message') void s.prompt(b, 'stop now')
    else void s.prompt(b, 'a result', 'task-notification')
    await s.only(b)
    if (act === 'esc') void s.endTurn(b, '', 60000, 'aborted')
    await s.only(b)
    if (act === 'message') void s.endTurn(b, 'Stopped.', 60000)
    await s.advance(24 * HOUR)
    expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
  })
}

test('B1: B was open before the pause began in A: a message in B ends A\'s resume', async () => {
  const s = sim()
  s.w.setAuto({ sends: sent(6) })
  const b = s.open('B')
  await s.settle()
  const a = await paused(s)
  void s.prompt(b, 'stop now')
  await s.settle()
  expect([s.rec().halt, s.op()]).toEqual([null, null])
  void s.endTurn(b, 'Stopped.', 60000)
  await s.advance(24 * HOUR)
  expect([a.turn, s.conts().length, s.broken]).toEqual([undefined, 0, []])
})

test('B1: the prompt goes on only once the record knows of it: what another process asks after that is refused', async () => {
  const s = sim()
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  void s.prompt(b, 'stop now')
  await s.until(b, 'helper auto interrupt')
  expect(b.turn).toBe(undefined)
  await s.settle()
  expect([b.turn !== undefined, s.rec().gen, a.turn]).toEqual([true, 1, undefined])
})

// ---- B2: no compaction with one conversation's text in another, nor over a person

for (const [name, at] of [['checkpoint', 'helper checkpoint'], ['dispatch record', 'helper dispatch'], ['last look', 'session.usage']] as const) {
  for (const handoff of [false, true]) {
    test(`B2: a /clear at the ${name} of a planned compaction${handoff ? ' after a handoff turn' : ''}: the new conversation is not compacted`, async () => {
      const s = sim(handoff ? {} : CODE)
      const a = s.open('A')
      await s.settle()
      await turn(s, a)
      if (handoff) {
        await s.advance(2000)
        expect(s.sends.map(x => x.kind)).toEqual(['handoff'])
        s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
        await s.settle()
        void s.endTurn(a, RECEIPT)
        await s.settle()
      }
      s.t += 5000
      s.fire()
      await s.until(a, name === 'last look' ? 'helper dispatch' : at)
      if (name === 'last look') await s.until(a, 'session.usage')
      void s.clear(a, SID_B)
      await s.advance(HOUR)
      expect([s.compacts.length, s.conts().length, s.conts(SID_B).length, s.broken]).toEqual([0, 0, 0, []])
      // It is a session like any other: its own compaction comes when it is due.
      await turn(s, a)
      await s.advance(10000)
      expect([handoff ? s.sends.filter(x => x.sid === SID_B).length : s.compacts.length, s.broken]).toEqual([1, []])
    })
  }
}

test('B2: a person writes in another process during the checkpoint: nothing is compacted over them', async () => {
  const s = sim()
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  await turn(s, a)
  s.t += 5000
  s.fire()
  await s.until(a, 'helper checkpoint')
  void s.prompt(b, 'wait, look at this first')
  await s.advance(HOUR)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([0, 0, []])
})

// `/clear` tells of itself 0.3 s before the conversation ends, and until then its id is still the old one.

/** A's planned compaction has ended, and its continue stands at the call `name`. */
async function continueAt(s: Sim, name: string): Promise<Proc> {
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 5000
  s.fire()
  await s.until(a, name)
  expect([s.compacts.length, s.sends.length]).toEqual([1, 0])
  return a
}

for (const at of ['session.compact', 'helper auto reserve', 'helper auto authorise', 'helper auto authorise answer'] as const) {
  test(`B2: /clear typed when the continue is at ${at}: nothing goes into the new conversation`, async () => {
    const s = sim()
    const a = await continueAt(s, at)
    void s.clear(a, SID_B)
    await s.advance(HOUR)
    expect([a.sid, s.sends.length, s.op(), s.op(SID_B), s.broken]).toEqual([SID_B, 0, null, null, []])
  })
}

test('B2: /clear typed when the continue\'s last look has begun: nothing goes into the new conversation', async () => {
  const s = sim()
  const a = await continueAt(s, 'helper auto authorise answer')
  await s.until(a, 'prompt.read')
  void s.clear(a, SID_B)
  await s.advance(HOUR)
  expect([s.sends.length, s.broken]).toEqual([0, []])
})

test('B2: /clear typed while a handoff turn is prepared: it is not sent', async () => {
  const s = sim({})
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 2000
  s.fire()
  await s.until(a, 'helper auto authorise')
  void s.clear(a, SID_B)
  await s.advance(HOUR)
  expect([s.sends.length, s.compacts.length, s.broken]).toEqual([0, 0, []])
})

for (const at of ['helper checkpoint', 'helper auto reserve'] as const) {
  test(`B2: a /clear that ends no conversation, typed at ${at}: the work waits half a minute and goes on`, async () => {
    const s = sim()
    const a = s.open('A')
    await s.settle()
    await turn(s, a)
    s.t += 5000
    s.fire()
    await s.until(a, at)
    void s.command(a, 'clear')
    await s.advance(25000)
    expect([s.compacts.length, s.conts().length]).toEqual([at === 'helper checkpoint' ? 0 : 1, 0])
    await s.advance(3 * MIN)
    expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
  })
}

test('B2: the list of /resume stays open for minutes: nothing goes out behind it; it is left without a choice: the work goes on', async () => {
  const s = sim()
  const a = await continueAt(s, 'helper auto reserve')
  void s.command(a, 'resume')
  await s.advance(9 * MIN)
  expect(s.conts().length).toBe(0)
  await s.advance(3 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('B2: any other command holds nothing up', async () => {
  const s = sim()
  const a = await continueAt(s, 'helper auto reserve')
  void s.command(a, 'status')
  await s.advance(5000)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

// ---- B3: a handoff turn waits for the person like any other automatic submit

for (const what of ['text in the prompt box', 'an agent\'s permission dialog'] as const) {
  test(`B3: ${what} during the delay of the handoff turn: it waits, and goes out when that is gone`, async () => {
    const s = sim({})
    const a = s.open('A')
    await s.settle()
    await turn(s, a)
    if (what === 'text in the prompt box') a.draft = 'do not proceed'
    else s.dialog(a, 'agent-1')
    await s.advance(3 * MIN)
    expect([s.sends.length, s.compacts.length, s.broken]).toEqual([0, 0, []])
    // No record of a handoff turn stays open for it.
    expect(s.w.rowsOf('handoff_turn_start').length).toBe(0)
    a.draft = ''
    s.answer(a, 'agent-1')
    await s.advance(2 * MIN)
    expect([s.sends.map(x => x.kind), s.broken]).toEqual([['handoff'], []])
  })
}

test('B3: text appears in the prompt box while the handoff turn\'s record is opened: nothing is sent over it', async () => {
  const s = sim({})
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 2000
  s.fire()
  await s.until(a, 'helper auto authorise')
  a.draft = 'do not proceed'
  await s.settle()
  expect([s.sends.length, s.broken]).toEqual([0, []])
})

test('B3: the prompt box stays full: after ten looks the plain compaction comes, and its continue waits', async () => {
  const s = sim({})
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  a.draft = 'half a thought'
  await s.advance(30 * MIN)
  expect([s.sends.length, s.compacts.length, s.op()?.kind]).toEqual([0, 1, 'continue'])
  a.draft = ''
  await s.advance(2 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('B3: a person writes in another process during the delay: the handoff turn is not sent, and nothing is compacted', async () => {
  const s = sim({})
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  await turn(s, a)
  void s.prompt(b, 'stop now')
  await s.advance(HOUR)
  expect([s.sends.length, s.compacts.length, s.broken]).toEqual([0, 0, []])
})

// ---- B4: a reload loses nothing that waits

test('B4: a pause\'s resume that a draft held for more than an hour is still there after a reload', async () => {
  const s = sim()
  const a = await paused(s)
  a.tokens = 60000
  a.draft = 'half a thought'
  await s.advance(80 * MIN)
  s.reload(a)
  await s.advance(5 * MIN)
  expect([s.conts().length, s.op()?.kind]).toEqual([0, 'resume'])
  a.draft = ''
  await s.advance(2 * MIN)
  expect([s.conts().length, s.rec().halt, s.broken]).toEqual([1, null, []])
})

test('B4: the same after a reload whose computer slept for seven hours', async () => {
  const s = sim()
  const a = await paused(s)
  a.tokens = 60000
  s.t += 7 * HOUR
  s.reload(a)
  await s.advance(3 * MIN)
  expect([s.conts().length, s.rec().halt, s.broken]).toEqual([1, null, []])
})

test('B4: a planned continue behind an unreadable prompt box for 61 minutes, then a reload: it goes out once the box is empty', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  a.draft = 'x'
  await s.advance(61 * MIN)
  expect([s.compacts.length, s.op()?.kind]).toEqual([1, 'continue'])
  s.reload(a)
  await s.advance(2 * MIN)
  a.draft = ''
  await s.advance(2 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('B4: a new process an hour and more after the last one ended: the person opened an old session, nothing resumes by itself, and one line says so', async () => {
  const s = sim()
  const a = await paused(s)
  s.kill(a)
  s.t += 90 * MIN
  s.w.uiLogs.length = 0
  s.open('B')
  await s.advance(5 * HOUR)
  expect([s.conts().length, s.op(), s.rec().halt, s.broken]).toEqual([0, null, null, []])
  const lines = s.w.uiLogs.filter(t => /paused/.test(t))
  expect(lines.length).toBe(1)
  expect(/\b(?:write|send|type|enter|message)\b/i.test(lines[0] ?? 'write')).toBe(false)
})

test('B4: a new process soon after the last one ended goes on with the pause', async () => {
  const s = sim()
  const a = await paused(s)
  s.kill(a)
  s.t += 30 * MIN
  const b = s.open('B')
  b.tokens = 60000
  await s.advance(3 * MIN)
  expect([s.conts().map(x => x.p.name), s.rec().halt, s.broken]).toEqual([['B'], null, []])
})

test('B4: a new process soon after one that was looking at a held resume for hours: the pause goes on', async () => {
  const s = sim()
  const a = await paused(s)
  a.draft = 'half a thought'
  await s.advance(5 * HOUR)
  s.kill(a)
  s.t += 30 * MIN
  const b = s.open('B')
  b.tokens = 60000
  await s.advance(3 * MIN)
  expect([s.conts().map(x => x.p.name), s.rec().halt, s.broken]).toEqual([['B'], null, []])
})

// ---- S1 to S3: one budget, real send times, one firing

test('S1: a dialog is open when a planned continue finds the hour full: the same pause at once, with its line and its budget', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  s.w.setAuto({ sends: [...sent(6, 59), ...[5, 6, 7].map(h => ({ id: `r-${h}`, kind: 'resume' as const, at: T0 - h * HOUR, day: 1, open: 0 }))] })
  await turn(s, a)
  s.dialog(a, 'agent-1')
  await s.advance(20000)
  expect([s.compacts.length, s.rec().halt?.reason, s.op()]).toEqual([1, 'cap', null])
  s.answer(a, 'agent-1')
  await s.advance(12 * HOUR)
  expect([s.conts().length, s.rec().halt?.spent, s.w.uiLogs.filter(t => t.includes('already resumed by itself 3 times')).length, s.broken]).toEqual([0, 1, 1, []])
})

test('S2: a submit held up for half a minute after its yes counts from the moment it went out', async () => {
  const s = sim({ ...CODE, max_auto_continues_per_hour: 1 })
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 2000
  s.fire()
  await s.until(a, 'helper auto authorise answer')
  s.t += 30000
  await s.settle()
  expect(s.conts().length).toBe(1)
  expect(Math.abs((s.rec().sends[0]?.at ?? 0) - (s.conts()[0]?.at ?? 0))).toBeLessThan(100)
})

test('S2: the computer sleeps for half an hour right before the submit: it counts from after that', async () => {
  const s = sim({ ...CODE, max_auto_continues_per_hour: 1 })
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 2000
  s.fire()
  await s.until(a, 'helper auto authorise answer')
  await s.step()
  await s.until(a, 'prompt.read')
  s.t += 30 * MIN
  await s.settle()
  expect(Math.abs((s.rec().sends[0]?.at ?? 0) - (s.conts()[0]?.at ?? 0))).toBeLessThan(100)
})

test('S3: the due resume has its place and is held up; a background turn comes and goes, and the timer fires again: one resume', async () => {
  const s = sim()
  const a = await paused(s)
  a.tokens = 60000
  await comesDue(s)
  await s.until(a, 'helper auto reserve answer')
  await s.step()
  s.hold()
  void s.prompt(a, 'a result', 'task-notification')
  await s.settle()
  void s.endTurn(a, 'Handled it.', 60000)
  await s.advance(3 * MIN)
  s.held.clear()
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.rec().sends.filter(x => x.day === 1).length, s.broken]).toEqual([1, 1, []])
})

// ---- S4: one record for every load

test('S4: B took A\'s pause over and resumed it: a later result in A starts no second pause and no second resume', async () => {
  const s = sim()
  const a = await paused(s)
  const b = s.open('B')
  b.tokens = 60000
  await s.advance(30 * MIN)
  expect(s.conts().map(x => x.p.name)).toEqual(['B'])
  await own(s, b, 5, 60000)
  await turn(s, a, 60000, 'task-notification')
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.rec().halt, s.broken]).toEqual([1, null, []])
})

test('S4: the day\'s resumes are used up in A: B, open since before, sends no continue either', async () => {
  const s = sim()
  const b = s.open('B')
  await s.settle()
  s.w.setAuto({ sends: [...sent(6), ...[5, 6, 7].map(h => ({ id: `r-${h}`, kind: 'resume' as const, at: T0 - h * HOUR, day: 1, open: 0 }))] })
  const a = s.open('A')
  await s.settle()
  await turn(s, a, 410000, 'task-notification')
  await s.advance(5000)
  expect(s.rec().halt?.spent).toBe(1)
  await s.advance(2 * HOUR)
  await turn(s, b, 410000, 'task-notification')
  await s.advance(HOUR)
  expect([s.conts().length, s.broken]).toEqual([0, []])
})

test('S4: A exits after B took the pause over: B still resumes it', async () => {
  const s = sim()
  const a = await paused(s)
  const b = s.open('B')
  b.tokens = 60000
  await s.settle()
  void s.exit(a)
  await s.settle()
  expect([s.rec().halt?.reason, s.op()?.kind]).toEqual(['cap', 'resume'])
  await s.advance(30 * MIN)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['B'], []])
})

// ---- S5: a process that disappears in the middle of a send

for (const [name, at, twice] of [['got its place', 'helper auto authorise', false], ['was allowed to send', 'helper auto authorise answer', true]] as const) {
  test(`S5: A ${name} and is gone: B goes on with the pause`, async () => {
    const s = sim()
    const a = await paused(s)
    await comesDue(s)
    await s.until(a, at)
    s.kill(a)
    const b = s.open('B')
    b.tokens = 60000
    await s.advance(10 * MIN)
    // Whether the second went out nobody knows: it counts, and the day's next resume follows.
    expect([s.conts().length, s.rec().sends.filter(x => x.day === 1).length]).toEqual(twice ? [0, 1] : [1, 1])
    await s.advance(2 * HOUR)
    expect([s.conts().map(x => x.p.name), s.rec().halt, s.broken]).toEqual([['B'], null, []])
  })
}

test('S5: its prompt is in the transcript: it was sent, and no second one follows', async () => {
  const s = sim()
  const a = await paused(s)
  await comesDue(s)
  await s.until(a, 'helper auto authorise answer')
  s.w.transcript = `[${s.op()?.id}]`
  s.kill(a)
  s.open('B')
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.rec().halt, s.broken]).toEqual([0, null, []])
})

test('S5: the plugin reloads right after its submit, and the prompt goes in only after the new load has looked for it: no second one that day', async () => {
  const s = sim()
  const a = await paused(s)
  a.tokens = 60000
  await comesDue(s)
  await s.until(a, 'prompt.submit')
  s.hold()
  s.reload(a)
  await s.settle()
  expect([s.conts().length, a.turn, s.op()?.kind, s.op()?.of]).toEqual([1, undefined, 'resume', s.conts()[0]?.id])
  s.held.clear()
  await s.settle()
  expect(a.turn?.own).toBe(true)
  await own(s, a, 5, 60000)
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.rec().halt, s.broken]).toEqual([1, null, null, []])
})

test('S5: the same for a planned continue', async () => {
  const s = sim()
  const a = await continueAt(s, 'helper auto authorise answer')
  await s.until(a, 'prompt.submit')
  s.reload(a)
  await s.settle()
  await own(s, a, 5, 60000)
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
})

// ---- a menu no plugin is told of (`/config`) is open: Claude Code keeps the prompt until it closes

/** A's continue waits in Claude Code behind a menu, ten minutes long. */
async function behindMenu(s: Sim): Promise<Proc> {
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.menu(a)
  await s.advance(10 * MIN)
  expect([s.conts().length, s.conts()[0]?.at, s.op()?.state]).toEqual([1, Infinity, 'sending'])
  return a
}

test('a continue behind a menu goes in once, when the menu closes, and counts from then on', async () => {
  const s = sim({ ...CODE, max_auto_continues_per_hour: 1 })
  const a = await behindMenu(s)
  a.menu?.close()
  await s.settle()
  const at = s.conts()[0]?.at ?? 0
  expect(at - T0).toBeGreaterThan(10 * MIN)
  expect(Math.abs((s.rec().sends[0]?.at ?? 0) - at)).toBeLessThan(100)
  await own(s, a, 5, 410000)
  await s.advance(at + HOUR - s.t - 1000)
  expect([s.compacts.length, s.conts().length]).toEqual([2, 1])
  await s.advance(2 * HOUR)
  expect([s.conts().length, s.broken]).toEqual([2, []])
})

for (const act of ['message', 'esc'] as const) {
  test(`a ${act} right after the menu closed: the prompt that waited is in already, and nothing follows it`, async () => {
    const s = sim()
    const a = await behindMenu(s)
    a.menu?.close()
    if (act === 'message') void s.prompt(a, 'stop now')
    await s.settle()
    if (act === 'message') void s.endTurn(a, 'Stopped.', 60000)
    await s.settle()
    if (a.turn) void s.endTurn(a, '', 60000, 'aborted')
    await s.advance(24 * HOUR)
    expect([s.conts().length, s.op(), s.rec().halt, s.broken]).toEqual([1, null, null, []])
  })
}

test('a message in another process while the prompt waits behind the menu: it cannot be taken back, and nothing follows it', async () => {
  const s = sim()
  const b = s.open('B')
  const a = await behindMenu(s)
  void s.prompt(b, 'stop now')
  await s.settle()
  void s.endTurn(b, 'Stopped.', 60000)
  await s.advance(HOUR)
  a.menu?.close()
  await s.settle()
  await own(s, a, 5, 60000)
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
})

test('an option changed in the menu reloads the plugin while the prompt waits: it goes in when the menu closes, and no second one follows', async () => {
  const s = sim()
  const a = await behindMenu(s)
  s.reload(a)
  await s.advance(5 * MIN)
  a.menu?.close()
  await s.settle()
  await own(s, a, 5, 60000)
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([1, null, []])
})

// ---- S6: a failed start, and what a reload read back

for (const what of ['the record cannot be read', 'the helper does not answer'] as const) {
  test(`S6: ${what} once at a reload: the pause is resumed all the same, with no further event`, async () => {
    const s = sim()
    const a = await paused(s)
    a.tokens = 60000
    if (what === 'the record cannot be read') s.readFails = true
    else s.w.helperDown = true
    s.reload(a)
    await s.settle()
    s.readFails = false
    s.w.helperDown = false
    await s.advance(30 * MIN)
    expect([s.conts().length, s.rec().halt, s.broken]).toEqual([1, null, []])
  })
}

test('S6: an agent\'s dialog read back after a reload, whose end nobody tells: the agent is gone, so the resume goes out', async () => {
  const s = sim()
  const a = await paused(s)
  a.tokens = 60000
  s.dialog(a, 'agent-1')
  await s.settle()
  s.reload(a)
  await s.advance(20 * MIN)
  expect(s.conts().length).toBe(0)
  s.answer(a, 'agent-1')
  await s.advance(2 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('S6: a second process sends nothing while the first one\'s turn runs or its dialog is open', async () => {
  const s = sim()
  const a = await paused(s)
  void s.prompt(a, 'a result', 'task-notification')
  await s.settle()
  const b = s.open('B')
  b.tokens = 60000
  await s.advance(30 * MIN)
  expect(s.conts().length).toBe(0)
  s.dialog(a, 'agent-1')
  await s.settle()
  void s.endTurn(a, 'Handled it.', 60000)
  await s.advance(10 * MIN)
  expect(s.conts().length).toBe(0)
  s.answer(a, 'agent-1')
  await s.advance(5 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('S6: the first process is gone with its turn: the second one goes on', async () => {
  const s = sim()
  const a = await paused(s)
  void s.prompt(a, 'a result', 'task-notification')
  await s.settle()
  const b = s.open('B')
  b.tokens = 60000
  await s.advance(30 * MIN)
  s.kill(a)
  await s.advance(5 * MIN)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['B'], []])
})

// ---- S7: a continue that did no work leads to nothing

test('S7: the second of two continues ends full with one tool call: no pause and no third continue', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  await s.advance(MIN)
  await own(s, a, 5, 410000)
  await s.advance(MIN)
  expect([s.compacts.length, s.conts().length]).toEqual([2, 2])
  await own(s, a, 1, 410000, 'Nothing can start.')
  await s.advance(24 * HOUR)
  expect([s.compacts.length, s.conts().length, s.rec().halt, s.broken]).toEqual([2, 2, null, []])
})

// ---- S9: a digest that is held up leaves its block for the person's return

for (const what of ['text in the prompt box', 'an hour another process filled'] as const) {
  test(`S9: ${what} at the away digest's submit: no digest and no pause; the person's next turn gets the block`, async () => {
    const s = sim({ ...CODE, idle_digest: 'submit' })
    s.w.resumeHere = FINISHED
    const a = s.open('A')
    await s.settle()
    await turn(s, a, 150000)
    await s.advance(1600 * 1000)
    void s.native(a)
    await s.settle()
    if (what === 'text in the prompt box') a.draft = 'half a thought'
    s.t += 5000
    s.fire()
    if (what !== 'text in the prompt box') {
      await s.until(a, 'helper auto reserve')
      s.w.setAuto({ sends: sent(6, 20) })
    }
    await s.advance(HOUR)
    expect([s.sends.length, s.w.rowsOf('halt').length, s.op()]).toEqual([0, 0, null])
    expect(s.w.rowsOf('mod_outcome').map(r => r.resume)).toEqual([])
    void s.prompt(a, 'I am back')
    await s.settle()
    expect(s.w.rowsOf('mod_outcome').map(r => r.resume)).toEqual(['delivered:prompt.context'])
    expect(s.broken).toEqual([])
  })
}

// ---- S10: one last cycle a pause

test('S10: a pause whose resumes are used up, and a background result past the soft maximum every five minutes: one handoff turn and one compaction, then none', async () => {
  const s = sim({})
  const a = s.open('A')
  await s.settle()
  s.w.setAuto({ sends: [...sent(6), ...[5, 6, 7].map(h => ({ id: `r-${h}`, kind: 'resume' as const, at: T0 - h * HOUR, day: 1, open: 0 }))] })
  a.tokens = 610000
  await turn(s, a, 610000, 'task-notification', 1)
  await s.advance(3000)
  expect([s.rec().halt?.spent, s.sends.map(x => x.kind)]).toEqual([1, ['handoff']])
  s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
  void s.endTurn(a, RECEIPT)
  await s.advance(5000)
  expect(s.compacts.length).toBe(1)
  for (let i = 0; i < 12; i++) {
    a.tokens = 610000
    await turn(s, a, 610000, 'task-notification', 1)
    await s.advance(5 * MIN)
  }
  expect([s.sends.length, s.compacts.length, s.broken]).toEqual([1, 1, []])
})

// ---- M1: the short delay between a handoff turn and its continue

test('M1: a reload in the half second after an idle handoff turn that noted a result: the continue still comes', async () => {
  const s = sim({ ...CODE, idle_handoff_turn: 'true', idle_compact: 'false' })
  s.settings = { idleCompaction: false }
  s.w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
  const a = s.open('A')
  await s.settle()
  await turn(s, a, 260000)
  await s.advance(49 * MIN + 1000)
  expect(s.sends.map(x => x.kind)).toEqual(['handoff'])
  void s.prompt(a, '<task-notification>\n<task-id>a1</task-id>\n</task-notification>', 'task-notification')
  await s.settle()
  a.queue.length = 0
  s.w.publish(s.w.lastHt() ?? '', PUBLISHED)
  void s.endTurn(a, RECEIPT)
  await s.settle()
  expect([s.conts().length, s.op()?.after]).toEqual([0, 'handoff'])
  s.reload(a)
  await s.advance(3 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

// ---- a load that ends during a planned compaction

for (const how of ['reload', 'crash'] as const) {
  for (const when of ['asked for', 'over, its bookkeeping not'] as const) {
    test(`a ${how} when a planned compaction is ${when}: the work goes on by itself, once`, async () => {
      const s = sim()
      let a = s.open('A')
      await s.settle()
      await turn(s, a)
      s.t += 5000
      s.fire()
      await s.until(a, 'session.compact')
      if (when !== 'asked for') await s.step()
      expect([s.compacts.length, s.op()?.kind]).toEqual([1, 'continue'])
      if (how === 'reload') s.reload(a)
      else {
        s.kill(a)
        a = s.open('B')
      }
      a.tokens = 40000
      await s.advance(12 * MIN)
      expect([s.conts().length, s.broken]).toEqual([1, []])
      expect(s.conts()[0]?.text).not.toContain('was compacted')
      await own(s, a, 5, 60000)
      await s.advance(24 * HOUR)
      expect([s.conts().length, s.op()]).toEqual([1, null])
    })
  }
}

test('a reload during a planned compaction: the continue comes within three minutes of its end, not before it', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 5000
  s.fire()
  await s.until(a, 'session.compact')
  const summary = s.calls.find(c => c.name === 'session.compact')
  if (summary) s.held.add(summary)
  s.reload(a)
  await s.advance(5 * MIN)
  expect([s.compacts.length, s.conts().length, s.op()?.kind]).toEqual([1, 0, 'continue'])
  s.held.clear()
  await s.advance(3 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('a planned compaction that fails leaves no continue behind; one of a finished lane neither', async () => {
  for (const what of ['reject', 'finished'] as const) {
    const s = sim()
    if (what === 'reject') s.w.compactMode = 'reject'
    else s.w.resumeHere = FINISHED
    const a = s.open('A')
    await s.settle()
    await turn(s, a)
    await s.advance(5000)
    expect([s.compacts.length, s.op()]).toEqual([1, null])
    await s.advance(2 * HOUR)
    expect([s.conts().length, s.broken]).toEqual([0, []])
  }
})

// ---- what the drawn runs (random-loads.test.ts) met, each on its own

test('two processes whose helper gave no answer at their start: one of them sends what waits, once', async () => {
  const s = sim()
  s.w.helperDown = true
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  s.w.helperDown = false
  void s.prompt(b, 'a result', 'task-notification')
  await turn(s, a)
  a.draft = 'half a thought'
  b.draft = 'another one'
  await s.advance(5000)
  void s.endTurn(b, 'Handled it.', 60000)
  await s.advance(20 * MIN)
  expect([s.conts().length, s.op()?.kind]).toEqual([0, 'continue'])
  a.draft = ''
  b.draft = ''
  await s.advance(10 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('the helper does not answer when a person acts in B: it is told a minute later with no further event, and A\'s resume ends', async () => {
  const s = sim()
  const b = s.open('B')
  await s.settle()
  await paused(s)
  s.w.helperDown = true
  void s.prompt(b, 'stop now', 'composer', true)
  await s.settle()
  s.w.helperDown = false
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.rec().halt?.held, s.broken]).toEqual([0, null, 1, []])
})

test('a continue the record could not be told of gives way to a background turn, as one in the record does', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  void s.prompt(a, 'next step please')
  await s.settle()
  s.w.helperDown = true
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(5000)
  expect([s.compacts.length, s.conts().length]).toEqual([1, 0])
  await turn(s, a, 60000, 'task-notification')
  s.w.helperDown = false
  await s.advance(3 * HOUR)
  expect([s.conts().length, s.broken]).toEqual([0, []])
})

test('a background turn comes and goes while a compaction is prepared: the compaction\'s continue still comes', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 5000
  s.fire()
  await s.until(a, 'helper checkpoint')
  s.hold()
  await turn(s, a, 410000, 'task-notification')
  s.held.clear()
  await s.advance(MIN)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
})

test('Esc in a background turn after the resume came due: nothing goes out before the record knows of it', async () => {
  const s = sim()
  const a = await paused(s)
  void s.prompt(a, 'a result', 'task-notification')
  await s.advance(20 * MIN)
  void s.endTurn(a, '', 60000, 'aborted')
  await s.rest()
  // The first call is the one that tells the record.
  s.held.add(s.calls[0] as never)
  await s.settle()
  await s.advance(3 * MIN)
  expect(s.conts().length).toBe(0)
  s.held.clear()
  await s.advance(24 * HOUR)
  expect([s.conts().length, s.op(), s.broken]).toEqual([0, null, []])
})

test('B opens the session while A has its place for a planned continue: B sends it', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 5000
  s.fire()
  await s.until(a, 'helper auto authorise')
  s.hold()
  const b = s.open('B')
  b.tokens = 60000
  await s.settle()
  s.held.clear()
  await s.advance(5 * MIN)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['B'], []])
})

test('a /clear while the turn\'s end is still worked through: no handoff turn is planned for the new conversation, and no timer looks for one', async () => {
  const s = sim({})
  const a = s.open('A')
  await s.settle()
  void s.prompt(a, 'next step please')
  await s.settle()
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.rest()
  await s.until(a, 'session.usage')
  await s.step()
  // The plan of the handoff turn reads its last hour's first.
  await s.until(a, 'store.get')
  s.hold()
  void s.clear(a, SID_B)
  await s.settle()
  s.held.clear()
  await s.advance(MIN)
  let looks = 0
  s.at = (_, name) => { if (name === 'prompt.read') looks++ }
  await s.advance(10 * MIN)
  expect([looks, s.sends.length, s.compacts.length, s.broken]).toEqual([0, 0, 0, []])
})

test('a person writes in B as A\'s compaction is about to start, then A\'s own background turn comes and goes: nothing is compacted over them', async () => {
  const s = sim()
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  await turn(s, a)
  s.t += 5000
  s.fire()
  await s.until(a, 'helper auto pend')
  s.hold()
  void s.prompt(b, 'wait, look at this first')
  await s.settle()
  // A command that ends no conversation holds the compaction up for half a minute.
  void s.command(a, 'clear')
  s.held.clear()
  await s.settle()
  await turn(s, a, 60000, 'task-notification')
  await s.advance(HOUR)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([0, 0, []])
})

test('the record cannot be read from the start of a turn to its compaction, then the plugin reloads: the continue still comes', async () => {
  const s = sim()
  const b = s.open('B')
  await s.settle()
  await turn(s, b, 60000)
  s.readFails = true
  const a = s.open('A')
  await s.settle()
  void s.prompt(a, 'a result', 'task-notification')
  await s.settle()
  void s.endTurn(a, 'Handled it.', 410000)
  await s.settle()
  s.t += 5000
  s.fire()
  await s.until(a, 'session.compact')
  s.readFails = false
  s.reload(a)
  await s.advance(5 * MIN)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 1, []])
})

test('a continue waits, another process takes it over with a turn of its own, and the compaction after that turn fails: the continue still goes out', async () => {
  const s = sim()
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  void s.prompt(a, 'a result', 'task-notification')
  await s.settle()
  await turn(s, b)
  b.draft = 'half a thought'
  await s.advance(MIN)
  expect([s.compacts.length, s.conts().length, s.op()?.kind]).toEqual([1, 0, 'continue'])
  // The reload in A takes the session's work over, with its turn still running.
  s.reload(a)
  await s.settle()
  s.w.compactMode = 'reject'
  void s.endTurn(a, 'Handled it.', 410000)
  await s.advance(5 * MIN)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([2, 1, []])
})

test('a prompt held behind a menu, a message in another process, and its own process is gone before it could tell: it counts from the moment it went in', async () => {
  const s = sim()
  const b = s.open('B')
  const a = await behindMenu(s)
  void s.prompt(b, 'stop now')
  await s.settle()
  void s.endTurn(b, 'Stopped.', 60000)
  await s.advance(20 * MIN)
  a.menu?.close()
  await s.until(a, 'prompt.submit')
  await s.step()
  s.kill(a)
  void s.prompt(b, 'go on')
  await s.settle()
  const x = s.rec().sends[0]
  expect([x?.open, x?.at]).toEqual([0, s.conts()[0]?.at])
})

test('a person\'s message right after a turn\'s end, refused by a hook: what that end began goes by the person as they were before it, so nothing is compacted', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  void s.prompt(a, 'next step please')
  await s.settle()
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.rest()
  void s.prompt(a, 'stop now', 'composer', true)
  await s.advance(HOUR)
  expect([s.compacts.length, s.sends.length, s.broken]).toEqual([0, 0, []])
})

test('an agent\'s dialog opens while nothing waits, then the plugin reloads: a later continue waits for its answer', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  s.dialog(a, 'agent-1')
  await s.settle()
  s.reload(a)
  await s.settle()
  await turn(s, a, 410000, 'task-notification')
  await s.advance(5 * MIN)
  expect([s.compacts.length, s.conts().length, s.op()?.kind]).toEqual([1, 0, 'continue'])
  s.answer(a, 'agent-1')
  await s.advance(3 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('the same when the record cannot be read after the reload: nothing goes out before it is known what is open', async () => {
  const s = sim()
  const a = s.open('A')
  await s.settle()
  s.dialog(a, 'agent-1')
  await s.settle()
  s.readFails = true
  s.reload(a)
  await s.settle()
  await turn(s, a, 410000, 'task-notification')
  await s.advance(20000)
  expect([s.compacts.length, s.conts().length, s.broken]).toEqual([1, 0, []])
  s.readFails = false
  await s.advance(5 * MIN)
  expect([s.conts().length, s.op()?.kind]).toEqual([0, 'continue'])
  s.answer(a, 'agent-1')
  await s.advance(3 * MIN)
  expect([s.conts().length, s.broken]).toEqual([1, []])
})

test('A\'s message is told late, after a later one in B: the work A began with its own is over too', async () => {
  const s = sim()
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  s.w.helperDown = true
  void s.prompt(a, 'next step please')
  await s.settle()
  s.w.helperDown = false
  void s.prompt(b, 'stop now')
  await s.only(b)
  void s.endTurn(b, 'Stopped.', 60000)
  await s.only(b)
  // Within a minute the record is told of A's.
  await s.advance(2 * MIN)
  void s.endTurn(a, 'Done with that step.', 410000)
  await s.advance(HOUR)
  expect([s.rec().gen, s.compacts.length, s.sends.length, s.broken]).toEqual([2, 0, 0, []])
})

test('the record cannot be read when A\'s turn starts, and a person writes in B during it: that turn\'s work is over', async () => {
  const s = sim()
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  await turn(s, b, 60000)
  s.readFails = true
  void s.prompt(a, 'a result', 'task-notification')
  await s.settle()
  void s.prompt(b, 'stop now')
  await s.settle()
  void s.endTurn(b, 'Stopped.', 60000)
  await s.settle()
  s.readFails = false
  void s.endTurn(a, 'Handled it.', 410000)
  await s.advance(HOUR)
  expect([s.compacts.length, s.sends.length, s.broken]).toEqual([0, 0, []])
})

test('A reloads with an agent\'s dialog open, and nothing waits there: once it is answered A says so, and B\'s continue goes out', async () => {
  const s = sim()
  const a = s.open('A')
  const b = s.open('B')
  await s.settle()
  s.dialog(a, 'agent-1')
  await s.settle()
  s.reload(a)
  await s.settle()
  s.answer(a, 'agent-1')
  await turn(s, b)
  await s.advance(5 * MIN)
  expect([s.conts().map(x => x.p.name), s.broken]).toEqual([['B'], []])
})

test('a background turn starts as the continue\'s last look is answered: the continue gives way', async () => {
  const s = sim()
  const a = await continueAt(s, 'helper auto authorise answer')
  await s.until(a, 'prompt.read')
  const last = s.calls[0]
  s.hold()
  void s.prompt(a, 'a result', 'task-notification')
  for (let i = 0; i < 200 && !a.turn?.begun; i++) await s.step()
  expect(a.turn?.begun).toBe(true)
  // The turn's start waits for its first answer of the engine; the look is answered before it.
  s.held.clear()
  s.pick = calls => calls.find(c => c === last)
  await s.step()
  s.pick = calls => calls[0]
  await s.settle()
  expect([s.conts().length, s.broken]).toEqual([0, []])
})

for (const nudged of [false, true]) {
  test(`the second failed summary in a row pauses the work: the row of the continue that does not come ${nudged ? 'names no kind after a nudged turn' : 'says that its compaction was planned'}`, async () => {
    const s = sim()
    s.w.summaryMode = 'unshaped'
    const a = s.open('A')
    await s.settle()
    await turn(s, a)
    await s.advance(MIN)
    if (nudged) a.tokens = 610000
    await own(s, a, 5, nudged ? 610000 : 410000)
    await s.advance(MIN)
    const rows = s.w.rowsOf('continue').filter(r => String(r.result).startsWith('halt:'))
    expect(rows.map(r => [r.result, r.after, r.op])).toEqual([['halt:2-nonok', nudged ? undefined : 'planned', 'c-' + String(s.compacts[1]?.nonce)]])
    expect(s.broken).toEqual([])
  })
}

// ---- a /clear typed during a compaction runs right after it (live run clear1)

/** A's planned compaction is over and its summary is about to be saved. */
async function saving(s: Sim): Promise<{ a: Proc; stash: string; nonce: string }> {
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 5000
  s.fire()
  await s.until(a, 'helper save-copy')
  const nonce = s.compacts[0]?.nonce ?? ''
  const stash = [...s.w.files.keys()].find(f => f.endsWith(`/pending/${nonce}.mod.md`)) ?? ''
  expect(stash).not.toBe('')
  return { a, stash, nonce }
}
const lines = (s: Sim): string[] => s.w.uiLogs.filter(t => t.includes('compaction '))

test('/clear right after a compaction: the session\'s end settled the summary that the plugin was about to save: no failure is noted, and the new conversation gets no line of the old one', async () => {
  const s = sim()
  const { a, stash, nonce } = await saving(s)
  // The hooks side has the copy, and its end of the session drops the stash that says the same.
  const copy = '/copies/c1.md'
  s.w.prevCopy = copy
  s.w.files.set(copy, `---\nnonce: ${nonce}\nverdict: ok\n---\n` + String(s.w.files.get(stash)))
  s.w.files.delete(stash)
  void s.clear(a, SID_B)
  await s.advance(HOUR)
  expect([s.w.rowsOf('copy_failed').length, s.w.rowsOf('helper_missing').length, s.w.rowsOf('copy_exists').map(r => r.nonce)]).toEqual([0, 0, [nonce]])
  expect([lines(s), s.w.toasts.filter(t => t.includes('copy')), s.sends.length, s.broken]).toEqual([[], [], 0, []])
})

test('the same with no copy there: the failure is noted in the old session\'s rows, and the new conversation still gets no line', async () => {
  const s = sim()
  const { a, stash } = await saving(s)
  s.w.files.delete(stash)
  void s.clear(a, SID_B)
  await s.advance(HOUR)
  expect(s.w.rowsOf('copy_failed').map(r => [r.sid, r.reason])).toEqual([[SID_A, 'helper-exit-64']])
  expect([lines(s), s.broken]).toEqual([[], []])
})

test('a /clear that ends no conversation: the compaction\'s line comes once it is clear that the person stays', async () => {
  const s = sim()
  const { a } = await saving(s)
  void s.command(a, 'clear')
  await s.advance(20000)
  expect(lines(s)).toEqual([])
  await s.advance(20000)
  expect(lines(s).length).toBe(1)
})

test('the line of a pause that began right before a /clear does not come in the new conversation', async () => {
  const s = sim()
  s.w.setAuto({ sends: sent(6) })
  const a = s.open('A')
  await s.settle()
  await turn(s, a)
  s.t += 5000
  s.fire()
  await s.until(a, 'helper auto reserve answer')
  void s.clear(a, SID_B)
  await s.advance(HOUR)
  expect([s.w.rowsOf('halt').length > 0, s.w.uiLogs.filter(t => t.includes('paused')), s.broken]).toEqual([true, [], []])
})

// ---- a heading that asks, before a list: a question only when the summary holds a step on the user

const HEADED = 'Part one is in.\n\n## Shall I push it?\n- yes, now\n- no, later'
for (const [what, next, comes] of [
  ['a step held on the user, and nothing else to do', '1. ask user: push the branch · waits: you · todo\n2. tell the team once it is pushed · waits: you · todo\n', 0],
  ['a step held on the user, and one that needs nothing', '1. run `bin/test` · waits: none · todo\n2. ask user: push the branch · waits: you · todo\n', 1],
  ['no step on the user: it was a report', '1. run `bin/test` · todo\n', 1],
] as const) {
  test(`a turn ends on a heading that asks and its options; the summary has ${what}: ${comes === 0 ? 'no continue' : 'the continue comes'}`, async () => {
    const s = sim()
    s.w.resumeHere = `Status: working\nStep 1: \`bin/test\`\nGate: none\n## Next steps\n${next}`
    const a = s.open('A')
    await s.settle()
    void s.prompt(a, 'next step please')
    await s.settle()
    void s.endTurn(a, HEADED, 410000)
    await s.advance(MIN)
    expect([s.compacts.length, s.conts().length, s.w.rowsOf('skip').map(r => r.why), s.broken]).toEqual([1, comes, comes === 0 ? ['asks-user'] : [], []])
  })
}
