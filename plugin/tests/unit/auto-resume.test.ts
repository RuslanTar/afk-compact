// U tests through the kit: the session goes on by itself (nobody has to write "continue").
// AR-B: a planned compaction is followed by one continue while work may be left.
// AR-C: the hourly cap pauses the session, and the pause ends by itself, across a plugin reload.
// AR-D: so does a pause for failed summaries or a loop: later each time, three times a day in all.
// AR-E: `max_auto_continues_per_hour: 0` gets no continue and no request.
// AR-F: a continue that does no work leads to no second one.
// AR-G: no continue in another conversation or over a person. AR-H: a result a handoff turn noted.
// AR-P: what a review of the first build reproduced. AR-W: the worst day of one session.
import { expect, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'
import { assetText } from '../../hooks/lib/assets.gen'
import { BRAND } from './_gen/brand.gen'
import type { Op, Rec } from '../../hooks/lib/record'
import { HOME, SID_A, SID_B, T0, WATCH, World, raiseCompact } from './harness.test'

const MIN = 60000
const HOUR = 60 * MIN
const PUBLISHED = HOME + '/.claude/handoffs/r/LAB-42/2026-10-21_14-09-00_5e55a001_handoff.md'
const RECEIPT = 'Wrote handoff to: ' + PUBLISHED
const HALT_FILE = `${WATCH}/${SID_A}/halt.json`
const CODE = { precompact_turn: 'false' }

/** The summary's lane lines. */
const WORK = 'Status: working\nStep 1: `bin/test`\nGate: none\n## Next steps\n1. run `bin/test` · todo\n'
const FINISHED = 'Status: finished\nStep 1: none\nGate: none\n## Next steps\n1. run `bin/test` · done\n'
const WAITS = 'Status: hard-blocked\nStep 1: push the branch\nGate: ask user: push\n## Next steps\n1. push the branch · waits: you · todo\n'

/** Continues sent this many minutes before the test. */
const sentAt = (...min: number[]): Rec['sends'] => min.map((m, i) => ({ id: `old-${i}`, kind: 'continue', at: T0 - m * MIN, day: 0, open: 0 }))
function capped(w: World, ...min: number[]): World {
  w.setAuto({ sends: sentAt(...(min.length > 0 ? min : [50, 30, 10])) })
  return w
}
/** The day's resumes so far, and the submits that count toward the hour now. */
const resumed = (w: World): number => w.auto().sends.filter(x => x.day === 1).length
const inHour = (w: World): number => w.auto().sends.filter(x => x.kind !== 'handoff' && w.clock.now() - x.at < HOUR).length
const waiting = (w: World, sid = SID_A): Op | null => w.auto(sid).op

const conts = (w: World): string[] => w.submits.filter(t => t.includes('Continue from Step 1'))
const results = (w: World): unknown[] => w.rowsOf('continue').map(r => r.result)
const skips = (w: World): unknown[] => w.rowsOf('skip').map(r => r.why)
/** The lines and toasts that tell the user of a pause. */
const pauseLines = (w: World): string[] => [...w.uiLogs, ...w.toasts].filter(t => /paused|halt|capped|thrash/i.test(t))

/** One main turn of a person's, with a tool call, that ends `answer` at `tokens`. */
async function turn($: Engine, w: World, answer = 'Done with that step.', tokens = 410000): Promise<void> {
  await w.userTurn($)
  await w.tool($)
  w.tokens = tokens
  await w.turnEnd($, answer)
}

/** The pre-compaction handoff turn after `turn`, published, and its compaction. */
async function handoffAndCompact($: Engine, w: World): Promise<void> {
  await w.advance(2000)
  await w.turnStart($, w.submits[w.submits.length - 1])
  w.publish(w.lastHt() ?? '', PUBLISHED)
  await w.tool($)
  await w.turnEnd($, RECEIPT)
  await w.advance(500)
}

/** The turn our last submit opens; `calls` tool calls, then its end at `tokens`. */
async function ourTurn($: Engine, w: World, calls: number, tokens: number, answer = 'Nothing can start: it waits on you.'): Promise<void> {
  await w.turnStart($, w.submits[w.submits.length - 1])
  for (let i = 0; i < calls; i++) await w.tool($)
  w.tokens = tokens
  await w.turnEnd($, answer)
}

/** Two unshaped summaries in a turn a background result opened: the session pauses for `2-nonok`. */
async function twoBad($: Engine, w: World): Promise<void> {
  w.summaryMode = 'unshaped'
  await w.userTurn($, 'result', 'task-notification')
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'auto' })
  w.tokens = 100000
  await w.turnEnd($, 'Handled the result.')
}

// ---- A: no text asks for a bare message

test('AR-A1: no text the model reads tells it to ask for a message, and each pause text says the work resumes by itself', () => {
  for (const name of ['handoff-turn', 'checkpoint-nudge', 'resume-context', 'handoff-instructions', 'subagent-instructions'] as const) {
    const t = assetText(name, BRAND.name)
    expect(/\b(?:any|a) message to resume|send any message|write anything|wait for the user \(auto-continue|the user's next message leads/i.test(t)).toBe(false)
  }
  const line = (asset: 'handoff-turn' | 'checkpoint-nudge' | 'resume-context', tag: string): string =>
    assetText(asset, BRAND.name).split('\n').filter(l => l.startsWith(`[${tag}] `)).join('\n')
  for (const t of [line('handoff-turn', 'submit-halt'), line('handoff-turn', 'submit-pre'), line('checkpoint-nudge', 'halt'), line('resume-context', 'idle-halt')]) {
    expect(t).toMatch(/never (?:ask|a request)/i)
  }
})

// ---- B: after a planned compaction

test('AR-B1: a published pre-compaction handoff turn, its compaction, then one continue with the resume block', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await handoffAndCompact($, w)
  expect(w.compacts.length).toBe(1)
  expect(conts(w).length).toBe(1)
  expect(conts(w)[0]).toContain(`The ${w.name} plugin adds this after compaction`)
  expect(conts(w)[0]).toMatch(/nothing can start/i)
  expect(w.rowsOf('continue').map(r => [r.result, r.after])).toEqual([['submitted', 'planned']])
  expect(w.auto().sends.filter(x => x.kind === 'continue').map(x => x.at)).toEqual([T0 + 2500])
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(1)
})

test('AR-B2: a planned compaction with no handoff turn (precompact_turn false) gets the continue too', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 1])
})

test('AR-B3: the summary says the lane is finished: no continue', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  await w.start($)
  await turn($, w)
  await w.advance(10 * MIN)
  expect([w.compacts.length, w.submits.length]).toEqual([1, 0])
  expect(skips(w)).toEqual(['finished'])
})

test('AR-B4: the turn ended on a question and nothing else can start: no continue; another step can start: one', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WAITS
  await w.start($)
  await turn($, w, 'All green. Should I push now?')
  await w.advance(2000)
  expect([w.compacts.length, w.submits.length]).toEqual([1, 0])
  expect(skips(w)).toEqual(['asks-user'])
  w.resumeHere = WORK
  await w.advance(MIN)
  await turn($, w, 'All green. Should I push now?')
  await w.advance(2000)
  expect([w.compacts.length, conts(w).length]).toEqual([2, 1])
})

test('AR-B5: blocked steps but no question asked: the continue goes out (a result the handoff turn only noted may free one)', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WAITS
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  expect(conts(w).length).toBe(1)
})

test('AR-B6: a person\'s prompt during the compaction leads: no continue', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  let open!: () => void
  w.compactGate = new Promise<void>(r => { open = r })
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  await w.userTurn($, 'do something else')
  await w.turnEnd($, 'Did it.')
  open()
  await w.advance(MIN)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 0])
})

test('AR-B7: a person who typed into the handoff turn leads: compaction, no continue', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  await w.turnStart($, w.submits[0])
  await $.prompt.submit({ text: 'wait, I will take it', origin: { kind: 'composer' }, turnId: 't2', wait: false } as never)
  const before = w.submits.length
  await w.turnEnd($, 'All yours.')
  await w.advance(MIN)
  expect([w.compacts.length, w.submits.length - before]).toEqual([1, 0])
})

test('AR-B8: a /clear during the compaction: the new conversation gets no continue', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  w.atCompact = () => { w.sid = SID_B }
  await w.start($)
  await turn($, w)
  await w.advance(MIN)
  expect(w.submits).toEqual([])
})

test('AR-B9: a native compaction inside the pre-compaction handoff turn: the work goes on after it all the same', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  await w.turnStart($, w.submits[0])
  await raiseCompact($, { trigger: 'auto' })
  w.publish(w.lastHt() ?? '', PUBLISHED)
  w.tokens = 60000
  await w.tool($)
  await w.turnEnd($, RECEIPT)
  await w.advance(MIN)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 1])
})

test('AR-B10: the compaction after a published handoff fails: the work goes on, once, and the text claims no compaction', async ($, on) => {
  const w = new World().install(on)
  w.compactMode = 'reject'
  await w.start($)
  await turn($, w)
  await handoffAndCompact($, w)
  await w.advance(500)
  expect(conts(w).length).toBe(1)
  expect(conts(w)[0]).not.toContain('was compacted')
  await ourTurn($, w, 0, 420000)
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(1)
})

// ---- C: the hourly cap

const CAP3 = { max_auto_continues_per_hour: 3, ...CODE }

test('AR-C1: at the cap the session pauses with one line and no request, and resumes by itself 15 minutes later, the hour having room again', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 0])
  expect(w.rowsOf('halt').map(r => [r.reason, r.active])).toEqual([['cap', true]])
  await w.advance(1000)
  expect(pauseLines(w).length).toBe(1)
  expect(pauseLines(w)[0]).toMatch(/resumes by itself about \d\d:\d\d/)
  w.tokens = 60000
  await w.advance(15 * MIN - 4000)
  expect(conts(w).length).toBe(0)
  await w.advance(MIN)
  expect(conts(w).length).toBe(1)
  expect(conts(w)[0]).toContain(`The ${w.name} plugin adds this after compaction`)
  expect(w.rowsOf('halt').map(r => [r.reason, r.active])).toEqual([['cap', true], ['cap', false]])
  expect(w.rowsOf('continue').map(r => [r.result, r.after])).toEqual([['submitted', 'pause']])
  // The stamps stay: three in the hour again, so the cap holds; and one resume of the day is used.
  expect([inHour(w), resumed(w), waiting(w)]).toEqual([3, 1, null])
  await w.advance(3 * HOUR)
  expect([conts(w).length, pauseLines(w).length]).toEqual([1, 1])
})

test('AR-C2: a person\'s prompt cancels the pending resume', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  expect(waiting(w)).not.toBeNull()
  await turn($, w, 'Did it.', 60000)
  expect(waiting(w)).toBeNull()
  await w.advance(2 * HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-C3: a background result\'s turn replaces the pending resume: still one, at the same time', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  const due = (waiting(w)?.due ?? 0)
  w.tokens = 60000
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, 'Handled it.')
  expect((waiting(w)?.due ?? 0)).toBe(due)
  await w.advance(due - w.clock.now() - 1000)
  expect(conts(w).length).toBe(0)
  await w.advance(2 * HOUR)
  expect([conts(w).length, pauseLines(w).length]).toEqual([1, 1])
})

test('AR-C4: a finished lane: the pause ends quietly, with no continue', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = FINISHED
  await w.start($)
  // Nudged at the cap: the last cycle, so the pause starts before its compaction.
  await w.turnStart($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: none: task done')
  await w.advance(2000)
  const ht = w.submits.length
  await w.turnStart($, w.submits[0])
  await w.tool($)
  await w.turnEnd($, 'Handoff written.')
  await w.advance(500)
  expect(w.compacts.length).toBe(1)
  w.tokens = 60000
  await w.advance(2 * HOUR)
  expect(w.submits.length).toBe(ht)
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([true, false])
})

test('AR-C5: a last cycle at the cap (nudge, handoff turn, compaction) resumes by itself with the block', { options: { max_auto_continues_per_hour: 3 } }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  await w.start($)
  await w.turnStart($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await handoffAndCompact($, w)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 0])
  w.tokens = 60000
  await w.advance(HOUR)
  expect(conts(w).length).toBe(1)
  expect(conts(w)[0]).toContain(`The ${w.name} plugin adds this after compaction`)
  expect(pauseLines(w).length).toBe(1)
})

test('AR-C5b: that handoff turn ends in an error, before any tool call: the pause ends by itself all the same', { options: { max_auto_continues_per_hour: 3 } }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  await w.start($)
  await w.turnStart($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await w.advance(2000)
  await w.turnStart($, w.submits[0])
  await w.turnEnd($, '', 'error')
  w.tokens = 60000
  await w.advance(HOUR)
  expect(conts(w).length).toBe(1)
})

const OTHER = { load: 'another-load', pid: '1', start: 'long ago', born: 0 }
/** Another load, whose process is gone, paused this session: its resume is due in 5 minutes. */
function pausedBefore(w: World, reason: 'cap' | '2-nonok' = 'cap', op: Partial<Op> = {}, sid = SID_A): World {
  w.deadPids.add(OTHER.pid)
  const due = op.due ?? T0 + 5 * MIN
  w.setAuto({
    actor: OTHER, halt: { reason, since: T0 - 10 * MIN, spent: 0, held: 0, cycle: 0 },
    op: { id: 'p-0a0b0c0d', kind: 'resume', after: 'pause', gen: 0, state: 'pending', due, seen: due, left: null, retry: 0, of: null, early: 0, asks: 0, token: null, by: null, at: null, ...op },
    ...(op.state === 'sending' ? { sends: [...w.auto(sid).sends, { id: 'p-0a0b0c0d', kind: 'resume', at: T0, day: 1, open: 1, by: OTHER }] } : {}),
  }, sid)
  return w
}

test('AR-C6: a reload keeps the pending resume: the new load sends it at its time, once', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on), 55, 30, 10)
  pausedBefore(w)
  await w.start($)
  w.tokens = 60000
  await w.advance(5 * MIN - 1000)
  expect(conts(w).length).toBe(0)
  await w.advance(2 * MIN)
  expect(conts(w).length).toBe(1)
  await w.advance(2 * HOUR)
  expect(conts(w).length).toBe(1)
})

test('AR-C7: a record more than an hour past its time at load is dropped (the person just opened an old session)', { options: CAP3 }, async ($, on) => {
  const w = pausedBefore(new World().install(on), 'cap', { due: T0 - 61 * MIN })
  await w.start($)
  await w.advance(2 * HOUR)
  expect([conts(w).length, waiting(w), w.auto().halt]).toEqual([0, null, null])
})

test('AR-C8: the person used another process since: this one sends nothing', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  await w.start($)
  await w.advance(MIN)
  w.setAuto({ actor: { load: 'a-newer-load', pid: '2', start: 'just now', born: T0 } })
  await w.advance(HOUR)
  expect(conts(w).length).toBe(0)
})

for (const [reason, kept] of [['clear', false], ['prompt_input_exit', false], ['other', true]] as const) {
  test(`AR-C9 (${reason}): the session's end ${kept ? 'keeps the record for the next process' : 'drops the pending resume'}; nothing is sent after it`, { options: CAP3 }, async ($, on) => {
    const w = new World().install(on)
    pausedBefore(w)
    await w.start($)
    await $.session.end({ sessionId: SID_A, reason } as never)
    expect(waiting(w) !== null).toBe(kept)
    await w.advance(HOUR)
    expect(conts(w).length).toBe(0)
  })
}

test('AR-C10: text in the prompt box when the resume is due: it waits, however long, until the box is empty', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  await w.start($)
  w.tokens = 60000
  w.draft = 'half a thought'
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(0)
  w.draft = ''
  await w.advance(2 * MIN)
  expect(conts(w).length).toBe(1)
})

// ---- D: failed summaries and loops

test('AR-D1: two failed summaries: resumed after 15 min, then 1 h, then 4 h, then not again that day; one line per pause, never a request', { timeoutMs: 30_000 }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  const starts: number[] = []
  for (const wait of [15 * MIN, HOUR, 4 * HOUR]) {
    const n = conts(w).length
    await twoBad($, w)
    starts.push(w.clock.now())
    expect(w.rowsOf('halt').filter(r => r.active === true).length).toBe(n + 1)
    await w.advance(wait - 2 * MIN)
    expect(conts(w).length).toBe(n)
    await w.advance(4 * MIN)
    expect(conts(w).length).toBe(n + 1)
    await ourTurn($, w, 5, 100000, 'Did the step.')
  }
  await twoBad($, w)
  await w.advance(30 * HOUR)
  expect(conts(w).length).toBe(3)
  expect(pauseLines(w).map(t => /resumes by itself about|already resumed by itself 3 times/.exec(t)?.[0])).toEqual([
    'resumes by itself about', 'resumes by itself about', 'resumes by itself about', 'already resumed by itself 3 times',
  ])
  for (const t of pauseLines(w)) expect(t).not.toMatch(/message|write|send|type/i)
  // The person's next message lifts it, a day later with resumes again.
  await turn($, w, 'Did it.', 100000)
  expect(w.rowsOf('halt').map(r => r.active).pop()).toBe(false)
  await twoBad($, w)
  await w.advance(16 * MIN)
  expect(conts(w).length).toBe(4)
})

test('AR-D2: one more failed summary after a retry pauses again at once (no second chance of two)', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await twoBad($, w)
  await w.advance(17 * MIN)
  expect(conts(w).length).toBe(1)
  await w.turnStart($, w.submits[w.submits.length - 1])
  await raiseCompact($, { trigger: 'auto' })
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([true, false, true])
})

test('AR-D3: a retry whose compaction works ends the pause for good', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await twoBad($, w)
  w.summaryMode = 'ok'
  w.resumeHere = WORK
  await w.advance(17 * MIN)
  w.compacts = []
  await ourTurn($, w, 5, 410000, 'Did the step.')
  await w.advance(MIN)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 2])
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([true, false])
})

test('AR-D4: a loop without progress pauses; its retry leaves one refill to the next pause', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  await w.start($)
  // Each compaction is followed by a turn that is at the target again.
  await turn($, w)
  for (let i = 0; i < 2; i++) {
    await w.advance(MIN)
    await ourTurn($, w, 5, 410000, 'Did a step.')
  }
  await w.advance(MIN)
  expect(w.rowsOf('halt').map(r => [r.reason, r.active])).toEqual([['thrash', true]])
  const [n, c] = [conts(w).length, w.compacts.length]
  expect([n, c]).toEqual([2, 2])
  await w.advance(16 * MIN)
  expect(conts(w).length).toBe(n + 1)
  await ourTurn($, w, 5, 410000, 'Did a step.')
  await w.advance(MIN)
  expect(w.compacts.length).toBe(c + 1)
  await ourTurn($, w, 5, 410000, 'Did a step.')
  await w.advance(30 * MIN)
  expect(w.compacts.length).toBe(c + 1)
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([true, false, true])
  expect(pauseLines(w).length).toBe(2)
})

test('AR-D5: Esc in a background result\'s turn while paused: the person is there, so nothing resumes over them', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await twoBad($, w)
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, '', 'aborted')
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(0)
})

// ---- E: the user's own choice

test('AR-E1: max_auto_continues_per_hour 0: a planned compaction, no continue, no line about it', { options: { ...CODE, max_auto_continues_per_hour: 0 } }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2 * HOUR)
  expect([w.compacts.length, w.submits.length, pauseLines(w).length]).toEqual([1, 0, 0])
  expect(results(w)).toEqual([])
})

test('AR-E2: max_auto_continues_per_hour 0 and two failed summaries: no retry, no request', { options: { max_auto_continues_per_hour: 0 } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await twoBad($, w)
  await w.advance(30 * HOUR)
  expect(conts(w).length).toBe(0)
  for (const t of pauseLines(w)) expect(t).not.toMatch(/message|write|send|resumes/i)
})

// ---- F: no loop

for (const calls of [0, 3]) {
  test(`AR-F1: an idle session: the continue does nothing (${calls} calls) and ends above the target: no second compaction, no second continue`, { options: CODE }, async ($, on) => {
    const w = new World().install(on)
    w.resumeHere = WAITS
    await w.start($)
    await turn($, w)
    await w.advance(2000)
    expect([w.compacts.length, conts(w).length]).toEqual([1, 1])
    // Even a context that stays above the target (a large base) starts nothing.
    await w.advance(MIN)
    await ourTurn($, w, calls, 410000)
    await w.advance(40 * MIN)
    expect([w.compacts.length, conts(w).length]).toEqual([1, 1])
    expect(skips(w)).toContain('idle-continue')
  })
}

test('AR-F2: a continue that worked may lead to the next compaction and its continue', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  await w.advance(MIN)
  await ourTurn($, w, 12, 410000, 'Did a step.')
  await w.advance(2000)
  expect([w.compacts.length, conts(w).length]).toEqual([2, 2])
})

// ---- G: no continue reaches another conversation or runs over a person

/** `/clear`: the old session ends and the same load goes on under a new id. */
async function clear($: Engine, w: World): Promise<void> {
  await $.session.end({ sessionId: w.sid, reason: 'clear' } as never)
  w.sid = SID_B
}

test('AR-G1: a /clear ends the pause: a background result in the new conversation arms no resume there', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  await w.start($)
  await clear($, w)
  w.tokens = 60000
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, 'Handled the result.')
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(0)
  expect([waiting(w), waiting(w, SID_B)]).toEqual([null, null])
})

test('AR-G2: the compaction after a handoff turn fails because of a /clear: nothing is sent into the new conversation', async ($, on) => {
  const w = new World().install(on)
  w.compactMode = 'reject'
  let open!: () => void
  w.compactGate = new Promise<void>(r => { open = r })
  await w.start($)
  await turn($, w)
  await handoffAndCompact($, w)
  await clear($, w)
  open()
  await w.advance(MIN)
  expect(conts(w).length).toBe(0)
})

test('AR-G3: a person\'s turn ran while that compaction was failing: they lead, no continue after it', async ($, on) => {
  const w = new World().install(on)
  w.compactMode = 'reject'
  let open!: () => void
  w.compactGate = new Promise<void>(r => { open = r })
  await w.start($)
  await turn($, w)
  await handoffAndCompact($, w)
  await w.userTurn($, 'do something else')
  w.tokens = 60000
  await w.turnEnd($, 'Did it.')
  open()
  await w.advance(MIN)
  expect(conts(w).length).toBe(0)
})

test('AR-G4: max_auto_continues_per_hour 0: no continue after a handoff turn whose compaction failed, nor from a record an earlier load left', { options: { max_auto_continues_per_hour: 0 } }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  await w.start($)
  await w.advance(HOUR)
  expect([conts(w).length, waiting(w)?.id]).toEqual([0, 'p-0a0b0c0d'])
  w.compactMode = 'reject'
  await turn($, w)
  await handoffAndCompact($, w)
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-G5: a background result enters when the resume is due: its turn runs first, then one continue', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  await w.start($)
  w.tokens = 60000
  await w.advance(5 * MIN - 1000)
  await w.userTurn($, 'result', 'task-notification')
  await w.advance(3 * MIN)
  expect(conts(w).length).toBe(0)
  await w.turnEnd($, 'Handled it.')
  await w.advance(2 * MIN)
  expect(conts(w).length).toBe(1)
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(1)
})

test('AR-G6: an idle session: one planned compaction, one continue that finds nothing, and nothing more for a day', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WAITS
  await w.start($)
  await turn($, w)
  await handoffAndCompact($, w)
  expect(conts(w).length).toBe(1)
  await w.advance(1000)
  await ourTurn($, w, 0, 60000)
  await w.advance(24 * HOUR)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 1])
})

// ---- H: a background result that the idle handoff turn only noted (no compaction follows that turn)

const IDLE_TURN = { ...CODE, idle_handoff_turn: 'true', idle_compact: 'false' }

/** An idle session's handoff turn, running: a person's turn that ended with `answer`, 49 minutes before. */
async function idleHandoff($: Engine, w: World, answer = 'The agents are at work.'): Promise<void> {
  w.policy = { idleCompaction: false }
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
  await w.start($)
  await turn($, w, answer, 260000)
  await w.advance(49 * MIN)
  expect(w.submits.length).toBe(1)
  await w.turnStart($, w.submits[0])
}
const arrive = ($: Engine, kind: string): Promise<unknown> =>
  $.prompt.submit({ text: '<task-notification>\n<task-id>a1</task-id>\n</task-notification>', origin: { kind }, turnId: 't2', wait: false } as never)

for (const answer of ['The agents are at work.', 'Shall I also update the docs?']) {
  test(`AR-H1: a background result arrives in the idle handoff turn (the turn before ended "${answer}"): one continue right after it`, { options: IDLE_TURN }, async ($, on) => {
    const w = new World().install(on)
    await idleHandoff($, w, answer)
    await arrive($, 'task-notification')
    w.publish(w.lastHt() ?? '', PUBLISHED)
    await w.turnEnd($, RECEIPT)
    await w.advance(1000)
    expect([w.compacts.length, conts(w).length]).toEqual([0, 1])
    expect(conts(w)[0]).toContain('first act on any background result that was only noted')
    expect(conts(w)[0]).not.toContain('was compacted')
    expect(w.rowsOf('continue').map(r => [r.result, r.after])).toEqual([['submitted', 'handoff']])
    await ourTurn($, w, 5, 260000, 'Handled the result.')
    await w.advance(5 * HOUR)
    expect(conts(w).length).toBe(1)
  })
}

test('AR-H2: no result arrived in the idle handoff turn: no continue', { options: IDLE_TURN }, async ($, on) => {
  const w = new World().install(on)
  await idleHandoff($, w)
  await w.turnEnd($, RECEIPT)
  await w.advance(5 * HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-H3: a person typed into the idle handoff turn that noted a result: they lead, no continue', { options: IDLE_TURN }, async ($, on) => {
  const w = new World().install(on)
  await idleHandoff($, w)
  await arrive($, 'task-notification')
  await arrive($, 'composer')
  await w.turnEnd($, 'All yours.')
  await w.advance(HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-H4: Esc in the idle handoff turn that noted a result: no continue', { options: IDLE_TURN }, async ($, on) => {
  const w = new World().install(on)
  await idleHandoff($, w)
  await arrive($, 'task-notification')
  await w.turnEnd($, '', 'aborted')
  await w.advance(HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-H5: the result was queued and starts its own turn right after: that turn handles it, no continue', { options: IDLE_TURN }, async ($, on) => {
  const w = new World().install(on)
  await idleHandoff($, w)
  await arrive($, 'task-notification')
  await w.turnEnd($, RECEIPT)
  await w.turnStart($, '<task-notification>\n<task-id>a1</task-id>\n</task-notification>')
  await w.turnEnd($, 'Handled the result.')
  await w.advance(HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-H6: max_auto_continues_per_hour 0: the noted result waits for the person', { options: { ...IDLE_TURN, max_auto_continues_per_hour: 0 } }, async ($, on) => {
  const w = new World().install(on)
  await idleHandoff($, w)
  await arrive($, 'task-notification')
  await w.turnEnd($, RECEIPT)
  await w.advance(HOUR)
  expect(conts(w).length).toBe(0)
})

// ---- P: what the review of the first build reproduced

/** One failed summary in the running turn (Claude Code's own compaction). */
async function oneBad($: Engine, w: World): Promise<void> {
  w.summaryMode = 'unshaped'
  await raiseCompact($, { trigger: 'auto' })
}
const HERE = { pid: '43210', start: 'Tue Oct 21 14:00:00 2026' }
const RESULT = '<task-notification>\n<task-id>a1</task-id>\n</task-notification>'

test('AR-P1: a loop found during a pause for the hourly cap is not hidden behind it, and its evidence survives the resume', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  expect(w.rowsOf('halt').map(r => r.reason)).toEqual(['cap'])
  const due = (waiting(w)?.due ?? 0)
  // Two refills, one before and one after the resume.
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, 'Handled it.')
  await w.advance(due - w.clock.now() + MIN)
  expect(conts(w).length).toBe(1)
  await ourTurn($, w, 5, 410000, 'Did a step.')
  await w.advance(MIN)
  await ourTurn($, w, 5, 410000, 'Did a step.')
  await w.advance(MIN)
  expect(w.rowsOf('halt').filter(r => r.active === true).map(r => r.reason)).toContain('thrash')
})

test('AR-P1: two failed summaries during a pause for the cap: the pause takes that reason over and keeps its time', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  const due = (waiting(w)?.due ?? 0)
  await twoBad($, w)
  expect(w.rowsOf('halt').map(r => [r.reason, r.active])).toEqual([['cap', true], ['2-nonok', true]])
  expect(w.auto().halt?.reason).toBe('2-nonok')
  expect((waiting(w)?.due ?? 0)).toBe(due)
  await w.advance(HOUR)
  expect(conts(w).length).toBe(1)
  await w.turnStart($, conts(w)[0])
  await oneBad($, w)
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([true, true, false, true])
})

test('AR-P2: another process sends the same resume while this one is asking: this one sends nothing', { options: CAP3 }, async ($, on) => {
  const w = pausedBefore(new World().install(on))
  w.atHelper = async (sub, args) => {
    if (sub !== 'auto' || args[0] !== 'reserve' || resumed(w) > 0) return
    w.setAuto({ op: null, halt: null, sends: [{ id: 'p-0a0b0c0d', kind: 'resume', at: w.clock.now(), day: 1, open: 0 }] })
  }
  await w.start($)
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(0)
  expect(results(w)).toEqual(['skipped:taken'])
})

for (const state of ['reserved', 'sending'] as const) {
  test(`AR-P2: another process was ${state === 'reserved' ? 'about to send' : 'sending'} the resume when this one took over, and ended without a word: ${state === 'reserved' ? 'it goes out from here' : 'it counts as sent, and the next wait follows'}`, { options: CAP3 }, async ($, on) => {
    const w = pausedBefore(new World().install(on), 'cap', { state, token: '0a0b0c0d', by: OTHER.load, at: T0 })
    w.deadPids.clear()
    await w.start($)
    await w.advance(4 * MIN)
    expect([conts(w).length, waiting(w)?.state]).toEqual([0, state === 'reserved' ? 'pending' : 'sending'])
    w.deadPids.add(OTHER.pid)
    await w.advance(10 * MIN)
    expect(conts(w).length).toBe(state === 'reserved' ? 1 : 0)
    await w.advance(2 * HOUR)
    expect([conts(w).length, resumed(w), waiting(w), w.auto().halt]).toEqual([1, state === 'reserved' ? 1 : 2, null, null])
  })
}

test('AR-P2: another process used the hour up, which this one\'s copy does not show: the continue is not sent, and goes out by itself later', { options: { ...CAP3 } }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  w.atHelper = async (sub, args) => {
    if (sub === 'auto' && args[0] === 'reserve' && w.auto().sends.length === 0) capped(w, 40, 30, 20)
  }
  await w.advance(2000)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 0])
  await w.advance(14 * MIN)
  expect(conts(w).length).toBe(0)
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(1)
})

test('AR-P2: another process used the day\'s resumes up: this one resumes no more, and says so', { options: CAP3 }, async ($, on) => {
  const w = pausedBefore(new World().install(on))
  w.setAuto({ sends: [9, 6, 3].map(h => ({ id: `u-${h}`, kind: 'resume', at: T0 - h * HOUR, day: 1, open: 0 })) })
  await w.start($)
  await w.advance(12 * HOUR)
  expect([conts(w).length, waiting(w), w.auto().halt?.spent]).toEqual([0, null, 1])
  expect(pauseLines(w).length).toBe(1)
  expect(pauseLines(w)[0]).toMatch(/already resumed by itself 3 times/)
})

test('AR-P2: the record cannot be asked: nothing is sent until it can', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  w.replies['auto'] = () => 'reject'
  await w.start($)
  await turn($, w)
  await w.advance(5 * MIN)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 0])
  delete w.replies['auto']
  await w.advance(3 * MIN)
  expect(conts(w).length).toBe(1)
  expect(conts(w)[0]).toContain(`The ${w.name} plugin adds this after compaction`)
})

for (const at of ['auto reserve', 'claim', 'auto authorise', 'measure']) {
  test(`AR-P3: a /clear while the continue is made ready (${at}): nothing reaches the new conversation`, { options: CODE }, async ($, on) => {
    const w = new World().install(on)
    w.resumeHere = WORK
    await w.start($)
    await turn($, w)
    let done = false
    w.atHelper = async (sub, args) => {
      if ((sub === 'auto' ? `auto ${args[0]}` : sub) !== at || done) return
      done = true
      await clear($, w)
    }
    await w.advance(HOUR)
    expect(done).toBe(true)
    expect(w.submits).toEqual([])
    expect(inHour(w)).toBe(0)
  })
}

test('AR-P3: a /clear during a compaction at the hourly cap: the new conversation is not paused and gets no resume', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  let open!: () => void
  w.compactGate = new Promise<void>(r => { open = r })
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  await clear($, w)
  open()
  await w.advance(MIN)
  w.tokens = 60000
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, 'Handled the result.')
  await w.advance(6 * HOUR)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('halt').filter(r => r.active === true).length).toBe(0)
})

test('AR-P4: text in the prompt box holds a planned continue back; it goes out once the box is empty', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  w.draft = 'wait, I'
  await w.start($)
  await turn($, w)
  await w.advance(40 * MIN)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 0])
  w.draft = ''
  await w.advance(MIN)
  expect(conts(w).length).toBe(1)
  expect(inHour(w)).toBe(1)
})

test('AR-P4: the person sends what they typed: the held continue is dropped for good', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  w.draft = 'wait, I'
  await w.start($)
  await turn($, w)
  await w.advance(5 * MIN)
  w.draft = ''
  await turn($, w, 'Did it.', 60000)
  await w.advance(6 * HOUR)
  expect([conts(w).length, waiting(w)]).toEqual([0, null])
})

test('AR-P4: a person types into a background result\'s turn during a pause: they lead, nothing resumes', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await twoBad($, w)
  await w.userTurn($, 'result', 'task-notification')
  await $.prompt.submit({ text: 'I take it from here', origin: { kind: 'composer' }, turnId: 't2', wait: false } as never)
  await w.turnEnd($, 'All yours.')
  await w.advance(6 * HOUR)
  expect([conts(w).length, waiting(w)]).toEqual([0, null])
})

test('AR-P4: an agent\'s permission dialog is open while the session is idle: the resume waits for its answer', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  await w.start($)
  let answer!: () => void
  const dialog = new Promise<void>(r => { answer = r })
  w.toolAnswer = async () => {
    await ($ as unknown as { classic: { PermissionRequest(e: unknown): Promise<unknown> } }).classic.PermissionRequest({
      hook_event_name: 'PermissionRequest', session_id: SID_A, agent_id: 'ag1', tool_name: 'Bash', tool_input: {}, transcript_path: '/t', cwd: '/w',
    })
    await dialog
    return { result: {} }
  }
  const call = w.tool($, 'ag1')
  await w.advance(HOUR)
  expect(conts(w).length).toBe(0)
  answer()
  await call
  await w.advance(MIN)
  expect(conts(w).length).toBe(1)
})

for (const [open, who, sent] of [[{ turn: 1, dialogs: [] }, HERE, 0], [{ turn: 0, dialogs: ['ag1'] }, HERE, 0], [{ turn: 1, dialogs: ['ag1'] }, OTHER, 1]] as const) {
  test(`AR-P4: a reload while ${open.turn ? 'a turn runs' : 'an agent\'s dialog is open'} (${who === HERE ? 'the same process' : 'that process is gone'}): ${sent ? 'the resume goes out' : 'the resume waits'}`, { options: CAP3 }, async ($, on) => {
    const w = pausedBefore(new World().install(on))
    w.agents = [{ id: 'ag1', status: 'running' }]
    const actor = { load: 'another-load', pid: who.pid, start: who.start, born: 0 }
    w.setAuto({ actor, procs: [{ ...actor, at: T0, opened: 1, turn: 0, dialogs: [...open.dialogs], draft: 0 }], turn: open.turn ? { kind: 'other', why: null, calls: null, note: 0, id: null, led: 0 } : null })
    await w.start($)
    await w.advance(50 * MIN)
    expect(conts(w).length).toBe(sent)
    if (sent) return
    if (open.turn) await w.turnEnd($, 'Handled it.')
    else await $.turn.complete({ answer: '', durationMs: 1, isAborted: false, turnId: 'x', reason: 'answer', agentId: 'ag1' } as never)
    await w.advance(2 * MIN)
    expect(conts(w).length).toBe(1)
  })
}

test('AR-P5: triggers false: two failed summaries, a record of an earlier load: nothing is sent', { options: { triggers: false } }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  await w.start($)
  await twoBad($, w)
  await w.advance(30 * HOUR)
  expect(w.submits).toEqual([])
})

test('AR-P6: a continue\'s first three calls get no nudge above the soft maximum, and its end starts no compaction', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WAITS
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  await w.turnStart($, conts(w)[0])
  w.tokens = 610000
  for (let i = 0; i < 3; i++) expect((await w.tool($)).context).toBeUndefined()
  await w.turnEnd($, 'It waits on you.')
  await w.advance(6 * HOUR)
  expect([w.compacts.length, conts(w).length, w.rowsOf('nudge').length]).toEqual([1, 1, 0])
  expect(skips(w)).toEqual(['idle-continue'])
})

test('AR-P6: nor does the idle timer compact after it', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WAITS
  w.policy = { idleCompaction: false }
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
  await w.start($)
  await turn($, w)
  await w.advance(2 * MIN)
  await ourTurn($, w, 0, 410000)
  await w.advance(8 * HOUR)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 1])
})

test('AR-P7: neither the record nor the helper answers when the resume is due: it goes out a minute after they do', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  await w.start($)
  await w.advance(4 * MIN)
  w.readFails = p => p.endsWith('/auto.json')
  w.helperDown = true
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(0)
  w.readFails = undefined
  w.helperDown = false
  await w.advance(MIN)
  expect(conts(w).length).toBe(1)
})

test('AR-P7: a headless load beside the session leaves its pending resume alone', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on)
  pausedBefore(w)
  w.interactive = false
  await w.start($)
  await w.advance(2 * HOUR)
  await $.session.end({ sessionId: SID_A, reason: 'prompt_input_exit' } as never)
  expect([conts(w).length, w.auto().actor, waiting(w)?.id]).toEqual([0, OTHER, 'p-0a0b0c0d'])
})

test('AR-P7: the evidence survives a reload: one more failed summary after the resume pauses again', async ($, on) => {
  const w = pausedBefore(new World().install(on), '2-nonok')
  w.setAuto({ nonok: 2 })
  await w.start($)
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(1)
  await w.turnStart($, conts(w)[0])
  await oneBad($, w)
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([false, true])
})

test('AR-P7: what a reload reads back is written when it happens', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.userTurn($, 'result', 'task-notification')
  await oneBad($, w)
  expect(w.auto().nonok).toBe(1)
  await oneBad($, w)
  expect(w.auto().nonok).toBe(2)
})

test('AR-P7: another session resumed in the same load has its own pending resume taken over', { options: CAP3 }, async ($, on) => {
  const w = pausedBefore(new World().install(on), 'cap', { due: T0 + 20 * MIN }, SID_B)
  await w.start($)
  await $.session.end({ sessionId: SID_A, reason: 'resume' } as never)
  w.sid = SID_B
  await w.userTurn($, 'result', 'task-notification')
  w.tokens = 60000
  await w.turnEnd($, 'Handled it.')
  await w.advance(15 * MIN)
  expect(conts(w).length).toBe(0)
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(1)
})

test('AR-P8: Esc ends the pending resume for good: a later background result brings none back, and the record promises none', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await twoBad($, w)
  expect(waiting(w)?.kind).toBe('resume')
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, '', 'aborted')
  expect([w.auto().halt?.reason, w.auto().halt?.held, waiting(w)]).toEqual(['2-nonok', 1, null])
  await w.userTurn($, 'another result', 'task-notification')
  await w.turnEnd($, 'Handled it.')
  await w.advance(30 * HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-P9: finished work whose Next steps say only see handoff: no continue', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: finished\nStep 1: none\nGate: none\n## Next steps: see handoff\n'
  await w.start($)
  await turn($, w)
  await w.advance(10 * MIN)
  expect([w.compacts.length, w.submits.length]).toEqual([1, 0])
  expect(skips(w)).toEqual(['finished'])
})

for (const answer of ['May I push?', '**May I push?**', 'Say which one:\n\n_"May I push?"_', '(May I push?)']) {
  test(`AR-P9: the one step left is held by the Gate line and the turn ended ${JSON.stringify(answer)}: no continue`, { options: CODE }, async ($, on) => {
    const w = new World().install(on)
    w.resumeHere = 'Status: hard-blocked\nStep 1: push the branch\nGate: ask user: push\n## Next steps\n1. push branch · todo\n'
    await w.start($)
    await turn($, w, answer)
    await w.advance(10 * MIN)
    expect([w.compacts.length, w.submits.length]).toEqual([1, 0])
    expect(skips(w)).toEqual(['asks-user'])
  })
}

test('AR-P9: the continue\'s text: stop in one line, act on nothing that waits for approval, repeat no question', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WAITS
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  // And the resume block after it asked for more than the one line.
  expect(conts(w)[0]).toMatch(/If nothing can start, .* this comes before every rule of the resume block: your whole reply is one line of at most 15 words/)
  expect(conts(w)[0]).toMatch(/do nothing that waits for the user's answer or approval/)
  // Live runs: an open question stopped free work, and ordered work waited for a "go-ahead".
  expect(conts(w)[0]).toMatch(/blocks only the steps that depend on it/)
  expect(conts(w)[0]).toMatch(/do every other step they already asked for; only a gated step needs a new go-ahead/)
  // A step under U-n is free to go on by its line in the summary: the turn checks that it is the same step.
  expect(conts(w)[0]).toMatch(/A recorded approval covers only the action and the targets it names: act on it only if both match\./)
  expect(conts(w)[0]).toMatch(/No tool call, no probe, no status, no open question, no other line, no invented work\./)
})

test('AR-P10: a resume long after the compaction measures again: its block shows what is true then', { options: CAP3 }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  const before = w.callsOf('measure').length
  w.measureBlock = 'Git: main @ 0a1b2c3, 4 modified, 0 untracked\nIn flight: none listed\nEvidence: none'
  await w.advance(20 * MIN)
  expect(conts(w).length).toBe(1)
  expect(w.callsOf('measure').length).toBe(before + 1)
  expect(conts(w)[0]).toContain('0a1b2c3')
})

test('AR-P11: a background result after a native compaction in the idle handoff turn, whose summary said finished: one continue', { options: IDLE_TURN }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  await idleHandoff($, w)
  await raiseCompact($, { trigger: 'auto' })
  await arrive($, 'task-notification')
  await w.turnEnd($, RECEIPT)
  await w.advance(MIN)
  expect(conts(w).length).toBe(1)
})

test('AR-P11: a pause, an unanswered question, and a result that only a handoff turn noted: the resume acts on it', { options: { max_auto_continues_per_hour: 3 } }, async ($, on) => {
  const w = capped(new World().install(on))
  w.resumeHere = WAITS
  await w.start($)
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await w.advance(2000)
  await w.turnStart($, w.submits[0])
  await $.prompt.submit({ text: RESULT, origin: { kind: 'task-notification' }, turnId: 't2', wait: false } as never)
  await w.turnEnd($, RECEIPT)
  await w.advance(500)
  expect(w.compacts.length).toBe(1)
  expect(w.auto().noted).toBeGreaterThan(0)
  w.tokens = 60000
  await w.advance(HOUR)
  expect(conts(w).length).toBe(1)
  await ourTurn($, w, 5, 60000, 'Handled it.')
  expect(w.auto().noted).toBe(0)
})

// ---- W: the worst day of one session

type Day = { calls: number; tokens: number; summary?: 'ok' | 'unshaped'; reject?: boolean; atCap?: boolean; every?: number; events?: number; eventTokens?: number | 'grows'; hours?: number }

/**
 * 24 hours (`hours`) with nobody there: a person's turn ends at the target, then every turn the plugin opens
 * does `calls` tool calls, refills the context to `tokens` and ends `every` minutes later; `events`:
 * a background result opens a turn of its own every so many minutes, ending at `eventTokens`
 * (`grows`: real work that fills the context again over three of them).
 */
async function worstDay($: Engine, w: World, o: Day): Promise<{ continues: number; turns: number; compactions: number }> {
  w.resumeHere = WORK
  w.summaryMode = o.summary ?? 'ok'
  if (o.reject) w.compactMode = 'reject'
  await w.start($)
  await w.userTurn($)
  for (let i = 0; i < o.calls; i++) await w.tool($)
  w.tokens = o.tokens
  await w.tool($)
  await w.turnEnd($, 'Did a step.')
  let seen = 0
  let last = w.clock.now()
  let since = 0
  let compacted = 0
  while (w.clock.now() < T0 + (o.hours ?? 24) * HOUR) {
    const next = w.submits[seen]
    if (next !== undefined) {
      seen++
      await w.turnStart($, next)
      const cont = next.includes('Continue from Step 1')
      w.tokens = o.tokens
      if (cont) for (let i = 0; i < o.calls; i++) await w.tool($)
      else w.publish(w.lastHt() ?? '', PUBLISHED)
      await w.advance((o.every ?? 1) * MIN)
      await w.turnEnd($, cont ? 'Did a step.' : RECEIPT)
    } else if (o.events !== undefined && w.clock.now() - last >= o.events * MIN) {
      last = w.clock.now()
      await w.userTurn($, 'result ' + String(last), 'task-notification')
      since = compacted === w.compacts.length ? since + 1 : 1
      compacted = w.compacts.length
      w.tokens = o.eventTokens !== 'grows' ? o.eventTokens ?? 100000 : since < 3 ? 100000 : 410000
      await w.turnEnd($, 'Handled the result.')
    } else await w.advance(o.events !== undefined ? Math.min(o.events, 5) * MIN : 5 * MIN)
  }
  return { continues: conts(w).length, turns: w.submits.length, compactions: w.compacts.length }
}

const DAYS: [string, Day, number][] = [
  ['every turn refills the context', { calls: 5, tokens: 410000 }, 8],
  ['every turn refills it past the soft maximum', { calls: 5, tokens: 610000 }, 8],
  ['the same from a full hour on, ten minutes a turn (192 turns in the first build)', { calls: 5, tokens: 610000, atCap: true, every: 10 }, 8],
  ['and every summary fails', { calls: 5, tokens: 610000, atCap: true, every: 10, summary: 'unshaped' }, 8],
  ['every summary fails', { calls: 5, tokens: 410000, summary: 'unshaped' }, 8],
  ['every compaction is refused', { calls: 5, tokens: 410000, reject: true }, 8],
  ['every turn refills it, and a background result comes every quarter of an hour', { calls: 5, tokens: 410000, events: 15, eventTokens: 410000 }, 8],
]
for (const [name, o, max] of DAYS) {
  test(`AR-W1: a day with nobody there, ${name}: at most ${max} continues, 3 of them resumes`, { timeoutMs: 30_000 }, async ($, on) => {
    const w = new World().install(on)
    if (o.atCap) capped(w, 50, 40, 30, 20, 10, 1)
    const old = w.auto().sends.length
    const day = await worstDay($, w, o)
    expect(day.continues).toBeLessThanOrEqual(max)
    // Its handoff turns too.
    expect(day.turns).toBeLessThanOrEqual(12)
    expect(resumed(w)).toBeLessThanOrEqual(3)
    expect(w.auto().sends.filter(x => x.kind !== 'handoff').length).toBe(day.continues + old)
  })
}

test('AR-W2: a long run whose background results bring real work: it goes on for 5 hours under the hourly cap, and uses none of the day\'s resumes', { timeoutMs: 30_000 }, async ($, on) => {
  const w = new World().install(on)
  const day = await worstDay($, w, { calls: 5, tokens: 100000, events: 4, eventTokens: 'grows', hours: 5 })
  expect(day.continues).toBeGreaterThan(20)
  expect([w.rowsOf('halt').length, resumed(w)]).toEqual([0, 0])
})

test('AR-W3: the same faster than the hourly cap allows: the cap pauses it, and the day\'s three resumes bound it (its last pause comes within 8 hours; the whole day: day-loads.test.ts)', { options: CAP3, timeoutMs: 30_000 }, async ($, on) => {
  const w = new World().install(on)
  const day = await worstDay($, w, { calls: 5, tokens: 100000, events: 4, eventTokens: 'grows', hours: 8 })
  expect(day.continues).toBeLessThanOrEqual(12)
  expect([resumed(w), waiting(w)]).toEqual([3, null])
})

test('AR-P9: the summary read from the hooks side\'s copy (this step did not find it) says finished: no continue', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  w.summaryMode = 'missing'
  w.atCompact = () => {
    const nonce = w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''
    w.prevCopy = HOME + '/.claude/handoffs/r/LAB-42/compact/c1.md'
    w.summaryMode = 'ok'
    w.files.set(w.prevCopy, `---\nnonce: ${nonce}\nverdict: ok\n---\n` + w.summaryBody(nonce, 'main'))
    w.summaryMode = 'missing'
  }
  await w.start($)
  await turn($, w)
  await w.advance(10 * MIN)
  expect([w.compacts.length, w.submits.length]).toEqual([1, 0])
  expect(skips(w)).toEqual(['finished'])
})

test('AR-P10: a pause\'s resume after an idle compaction: its block does not say that work is paused', { options: { ...CAP3, idle_handoff_turn: 'false' } }, async ($, on) => {
  const w = capped(new World().install(on))
  w.setAuto({ sends: [{ id: 'u-1', kind: 'resume', at: T0 - 2 * HOUR, day: 1, open: 0 }, ...w.auto().sends] })
  w.resumeHere = WORK
  w.policy = { idleCompaction: false }
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
  await w.start($)
  await turn($, w)
  await w.advance(2 * MIN)
  expect(waiting(w)).not.toBeNull()
  await w.userTurn($, 'result', 'task-notification')
  w.tokens = 260000
  await w.turnEnd($, 'Handled it.')
  await w.advance(56 * MIN)
  expect([w.compacts.length, conts(w).length]).toEqual([2, 0])
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(1)
  expect(conts(w)[0]).toContain(`The ${w.name} plugin adds this after compaction`)
  expect(assetText('resume-context', BRAND.name)).toContain('the plugin resumes the work later')
  expect(conts(w)[0]).not.toContain('the plugin resumes the work later')
})
