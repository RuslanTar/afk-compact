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
import { HOME, SID_A, SID_B, T0, WATCH, World, raiseCompact } from './harness.test'

const MIN = 60000
const HOUR = 60 * MIN
const PUBLISHED = HOME + '/.claude/handoffs/r/LAB-42/2026-10-21_14-09-00_5e55a001_handoff.md'
const RECEIPT = 'Wrote handoff to: ' + PUBLISHED
const DUE = 'cont_due:' + SID_A
const CONT = 'cont:' + SID_A
const RETRY = 'cont_retry:' + SID_A
const HALT_FILE = `${WATCH}/${SID_A}/halt.json`
const CODE = { precompact_turn: 'false' }

/** The summary's lane lines. */
const WORK = 'Status: working\nStep 1: `bin/test`\nGate: none\n## Next steps\n1. run `bin/test` · todo\n'
const FINISHED = 'Status: finished\nStep 1: none\nGate: none\n## Next steps\n1. run `bin/test` · done\n'
const WAITS = 'Status: hard-blocked\nStep 1: push the branch\nGate: ask user: push\n## Next steps\n1. push the branch · waits: you · todo\n'

const conts = (w: World): string[] => w.submits.filter(t => t.includes('Continue from Step 1'))
const results = (w: World): unknown[] => w.rowsOf('continue').map(r => r.result)
const skips = (w: World): unknown[] => w.rowsOf('skip').map(r => r.why)
/** The lines and toasts that tell the user of a pause. */
const pauseLines = (w: World): string[] => [...w.uiLogs, ...w.toasts].filter(t => /paused|halt|capped|thrash/i.test(t))

/** One main turn of a person's that ends `answer` at `tokens`. */
async function turn($: Engine, w: World, answer = 'Done with that step.', tokens = 410000): Promise<void> {
  await w.userTurn($)
  w.tokens = tokens
  await w.turnEnd($, answer)
}

/** The pre-compaction handoff turn after `turn`, published, and its compaction. */
async function handoffAndCompact($: Engine, w: World): Promise<void> {
  await w.advance(2000)
  await w.turnStart($, w.submits[w.submits.length - 1])
  w.publish(w.lastHt() ?? '', PUBLISHED)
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
  expect(w.storeGet(CONT)).toEqual([T0 + 2500])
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
const CAPPED = { [CONT]: [T0 - 50 * MIN, T0 - 30 * MIN, T0 - 10 * MIN] }

test('AR-C1: at the cap the session pauses with one line and no request, and resumes by itself 15 minutes later, the hour having room again', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, CAPPED)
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
  expect((w.storeGet(CONT) as number[]).length).toBe(3)
  expect((w.storeGet(RETRY) as number[]).length).toBe(1)
  expect(w.storeGet(DUE)).toBeUndefined()
  await w.advance(3 * HOUR)
  expect([conts(w).length, pauseLines(w).length]).toEqual([1, 1])
})

test('AR-C2: a person\'s prompt cancels the pending resume', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, CAPPED)
  w.resumeHere = WORK
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  expect(w.storeGet(DUE)).toBeDefined()
  await turn($, w, 'Did it.', 60000)
  expect(w.storeGet(DUE)).toBeUndefined()
  await w.advance(2 * HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-C3: a background result\'s turn replaces the pending resume: still one, at the same time', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, CAPPED)
  w.resumeHere = WORK
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  const due = (w.storeGet(DUE) as { due: number }).due
  w.tokens = 60000
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, 'Handled it.')
  expect((w.storeGet(DUE) as { due: number }).due).toBe(due)
  await w.advance(due - w.clock.now() - 1000)
  expect(conts(w).length).toBe(0)
  await w.advance(2 * HOUR)
  expect([conts(w).length, pauseLines(w).length]).toEqual([1, 1])
})

test('AR-C4: a finished lane: the pause ends quietly, with no continue', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, CAPPED)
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
  await w.turnEnd($, 'Handoff written.')
  await w.advance(500)
  expect(w.compacts.length).toBe(1)
  w.tokens = 60000
  await w.advance(2 * HOUR)
  expect(w.submits.length).toBe(ht)
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([true, false])
})

test('AR-C5: a last cycle at the cap (nudge, handoff turn, compaction) resumes by itself with the block', { options: { max_auto_continues_per_hour: 3 } }, async ($, on) => {
  const w = new World().install(on, CAPPED)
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

const REC = { id: 'p-0a0b0c0d', due: T0 + 5 * MIN, sid: SID_A, load: 'another-load', pause: true, after: 'pause' }
/** Another load paused this session and left its record. */
function pausedBefore(w: World, reason = 'cap'): void {
  w.files.set(HALT_FILE, JSON.stringify({ active: true, reason, since: '2026-10-21T13:55:12+03:00' }) + '\n')
}

test('AR-C6: a reload keeps the pending resume: the new load sends it at its time, once', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { ...CAPPED, [CONT]: [T0 - 55 * MIN, T0 - 30 * MIN, T0 - 10 * MIN], [DUE]: REC })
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
  const w = new World().install(on, { [DUE]: { ...REC, due: T0 - 61 * MIN } })
  pausedBefore(w)
  await w.start($)
  await w.advance(2 * HOUR)
  expect([conts(w).length, w.storeGet(DUE)]).toEqual([0, undefined])
})

test('AR-C8: another load took the record over: this one sends nothing', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
  pausedBefore(w)
  await w.start($)
  await w.advance(MIN)
  w.storeSet(DUE, { ...REC, load: 'a-newer-load' })
  await w.advance(HOUR)
  expect(conts(w).length).toBe(0)
})

for (const [reason, kept] of [['clear', false], ['prompt_input_exit', false], ['other', true]] as const) {
  test(`AR-C9 (${reason}): the session's end ${kept ? 'keeps the record for the next process' : 'drops the pending resume'}; nothing is sent after it`, { options: CAP3 }, async ($, on) => {
    const w = new World().install(on, { [DUE]: REC })
    pausedBefore(w)
    await w.start($)
    await $.session.end({ sessionId: SID_A, reason } as never)
    expect(w.storeGet(DUE) !== undefined).toBe(kept)
    await w.advance(HOUR)
    expect(conts(w).length).toBe(0)
  })
}

test('AR-C10: text in the prompt box when the resume is due: it waits, however long, until the box is empty', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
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

test('AR-D1: two failed summaries: resumed after 15 min, then 1 h, then 4 h, then not again that day; one line per pause, never a request', async ($, on) => {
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
  const w = new World().install(on, { [DUE]: REC })
  pausedBefore(w)
  await w.start($)
  await clear($, w)
  w.tokens = 60000
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, 'Handled the result.')
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(0)
  expect([w.storeGet(DUE), w.storeGet('cont_due:' + SID_B)]).toEqual([undefined, undefined])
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
  const w = new World().install(on, { [DUE]: REC })
  pausedBefore(w)
  await w.start($)
  await w.advance(HOUR)
  expect([conts(w).length, w.storeGet(DUE)]).toEqual([0, REC])
  w.compactMode = 'reject'
  await turn($, w)
  await handoffAndCompact($, w)
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(0)
})

test('AR-G5: a background result enters when the resume is due: its turn runs first, then one continue', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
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
const PID = '43210 Tue Oct 21 14:00:00 2026'
const RESULT = '<task-notification>\n<task-id>a1</task-id>\n</task-notification>'

test('AR-P1: a loop found during a pause for the hourly cap is not hidden behind it, and its evidence survives the resume', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, CAPPED)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  expect(w.rowsOf('halt').map(r => r.reason)).toEqual(['cap'])
  const due = (w.storeGet(DUE) as { due: number }).due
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
  const w = new World().install(on, CAPPED)
  w.resumeHere = WORK
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  const due = (w.storeGet(DUE) as { due: number }).due
  await twoBad($, w)
  expect(w.rowsOf('halt').map(r => [r.reason, r.active])).toEqual([['cap', true], ['2-nonok', true]])
  expect(JSON.parse(w.files.get(HALT_FILE) ?? '{}')).toMatchObject({ active: true, reason: '2-nonok' })
  expect((w.storeGet(DUE) as { due: number }).due).toBe(due)
  await w.advance(HOUR)
  expect(conts(w).length).toBe(1)
  await w.turnStart($, conts(w)[0])
  await oneBad($, w)
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([true, true, false, true])
})

test('AR-P2: another process claims the same resume while this one is asking: this one sends nothing', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
  pausedBefore(w)
  w.atHelper = async (sub, args) => {
    if (sub === 'continue-claim' && args[0] === 'take' && w.contClaims.length === 0) w.contClaims.push({ key: REC.id, owner: 'other', at: w.clock.now(), resume: true, void: false })
  }
  await w.start($)
  await w.advance(3 * HOUR)
  expect(conts(w).length).toBe(0)
  expect(results(w)).toEqual(['skipped:taken'])
})

test('AR-P2: another process used the hour up, which this one\'s own count does not show: the continue is not sent, and goes out by itself later', { options: { ...CAP3 } }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  w.contClaims = [40, 30, 20].map((m, i) => ({ key: 'c-' + String(i), owner: 'other', at: T0 - m * MIN, resume: false, void: false }))
  await w.start($)
  await turn($, w)
  await w.advance(2000)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 0])
  await w.advance(14 * MIN)
  expect(conts(w).length).toBe(0)
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(1)
})

test('AR-P2: another process used the day\'s resumes up: this one resumes no more', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
  pausedBefore(w)
  w.contClaims = [9, 6, 3].map((h, i) => ({ key: 'p-' + String(i), owner: 'other', at: T0 - h * HOUR, resume: true, void: false }))
  await w.start($)
  await w.advance(12 * HOUR)
  expect(conts(w).length).toBe(0)
  expect((w.storeGet(DUE) as { due: unknown }).due).toBeNull()
})

test('AR-P2: the claim cannot be asked: nothing is sent until it can', { options: CODE }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = WORK
  w.replies['continue-claim'] = () => 'reject'
  await w.start($)
  await turn($, w)
  await w.advance(5 * MIN)
  expect([w.compacts.length, conts(w).length]).toEqual([1, 0])
  delete w.replies['continue-claim']
  await w.advance(MIN)
  expect(conts(w).length).toBe(1)
  expect(conts(w)[0]).toContain(`The ${w.name} plugin adds this after compaction`)
})

for (const at of ['continue-claim', 'claim', 'measure']) {
  test(`AR-P3: a /clear while the continue is made ready (${at}): nothing reaches the new conversation`, { options: CODE }, async ($, on) => {
    const w = new World().install(on)
    w.resumeHere = WORK
    await w.start($)
    await turn($, w)
    let done = false
    w.atHelper = async sub => {
      if (sub !== at || done) return
      done = true
      await clear($, w)
    }
    await w.advance(HOUR)
    expect(done).toBe(true)
    expect(w.submits).toEqual([])
    expect(w.contClaims.filter(c => !c.void).length).toBe(0)
  })
}

test('AR-P3: a /clear during a compaction at the hourly cap: the new conversation is not paused and gets no resume', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, CAPPED)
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
  expect(w.contClaims.filter(c => !c.void).length).toBe(1)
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
  expect([conts(w).length, w.storeGet(DUE)]).toEqual([0, undefined])
})

test('AR-P4: a person types into a background result\'s turn during a pause: they lead, nothing resumes', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await twoBad($, w)
  await w.userTurn($, 'result', 'task-notification')
  await $.prompt.submit({ text: 'I take it from here', origin: { kind: 'composer' }, turnId: 't2', wait: false } as never)
  await w.turnEnd($, 'All yours.')
  await w.advance(6 * HOUR)
  expect([conts(w).length, w.storeGet(DUE)]).toEqual([0, undefined])
})

test('AR-P4: an agent\'s permission dialog is open while the session is idle: the resume waits for its answer', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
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

for (const [open, pid, sent] of [[{ turn: true, dialogs: [] }, PID, 0], [{ turn: false, dialogs: ['ag1'] }, PID, 0], [{ turn: true, dialogs: ['ag1'] }, '1 long ago', 1]] as const) {
  test(`AR-P4: a reload while ${open.turn ? 'a turn runs' : 'an agent\'s dialog is open'} (${pid === PID ? 'the same process' : 'that process is gone'}): ${sent ? 'the resume goes out' : 'the resume waits'}`, { options: CAP3 }, async ($, on) => {
    const w = new World().install(on, { [DUE]: { ...REC, open: { pid, ...open } } })
    pausedBefore(w)
    await w.start($)
    await w.advance(HOUR)
    expect(conts(w).length).toBe(sent)
    if (sent) return
    if (open.turn) await w.turnEnd($, 'Handled it.')
    else await $.turn.complete({ answer: '', durationMs: 1, isAborted: false, turnId: 'x', reason: 'answer', agentId: 'ag1' } as never)
    await w.advance(2 * MIN)
    expect(conts(w).length).toBe(1)
  })
}

test('AR-P5: triggers false: two failed summaries, a record of an earlier load: nothing is sent', { options: { triggers: false } }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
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

test('AR-P7: the store cannot be read when the resume is due: it goes out a minute after it can', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
  pausedBefore(w)
  await w.start($)
  await w.advance(4 * MIN)
  w.storeGetFails = k => k === DUE
  await w.advance(10 * MIN)
  expect(conts(w).length).toBe(0)
  w.storeGetFails = undefined
  await w.advance(MIN)
  expect(conts(w).length).toBe(1)
})

test('AR-P7: a headless load beside the session leaves its pending resume alone', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { [DUE]: REC })
  pausedBefore(w)
  w.interactive = false
  await w.start($)
  await w.advance(2 * HOUR)
  await $.session.end({ sessionId: SID_A, reason: 'prompt_input_exit' } as never)
  expect([conts(w).length, w.storeGet(DUE)]).toEqual([0, REC])
})

test('AR-P7: the evidence survives a reload: one more failed summary after the resume pauses again', async ($, on) => {
  const w = new World().install(on, { [DUE]: REC, ['cont_ev:' + SID_A]: { nonok: 2, refills: [], noted: false } })
  pausedBefore(w, '2-nonok')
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
  expect(w.storeGet('cont_ev:' + SID_A)).toMatchObject({ nonok: 1 })
  await oneBad($, w)
  expect(w.storeGet('cont_ev:' + SID_A)).toMatchObject({ nonok: 2 })
})

test('AR-P7: another session resumed in the same load has its own pending resume taken over', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, { ['cont_due:' + SID_B]: { ...REC, sid: SID_B, due: T0 + 20 * MIN } })
  w.files.set(`${WATCH}/${SID_B}/halt.json`, JSON.stringify({ active: true, reason: 'cap', since: '2026-10-21T13:55:12+03:00' }) + '\n')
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

test('AR-P8: Esc ends the pending resume for good: a later background result brings none back, and the status file promises none', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await twoBad($, w)
  expect(JSON.parse(w.files.get(HALT_FILE) ?? '{}').resume_at).toBeDefined()
  await w.userTurn($, 'result', 'task-notification')
  await w.turnEnd($, '', 'aborted')
  expect(JSON.parse(w.files.get(HALT_FILE) ?? '{}')).toMatchObject({ active: true, reason: '2-nonok' })
  expect(JSON.parse(w.files.get(HALT_FILE) ?? '{}').resume_at).toBeUndefined()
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
  expect(conts(w)[0]).toMatch(/one line of at most 15 words .* without the open items/)
  expect(conts(w)[0]).toMatch(/do nothing that waits for the user's answer or approval/)
  // Live runs: an open question stopped free work, and ordered work waited for a "go-ahead".
  expect(conts(w)[0]).toMatch(/blocks only the steps that depend on it/)
  expect(conts(w)[0]).toMatch(/do every other step they already asked for; only a gated step needs a new go-ahead/)
  expect(conts(w)[0]).toMatch(/repeat no question/)
})

test('AR-P10: a resume long after the compaction measures again: its block shows what is true then', { options: CAP3 }, async ($, on) => {
  const w = new World().install(on, CAPPED)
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
  const w = new World().install(on, CAPPED)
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
  expect(w.storeGet('cont_ev:' + SID_A)).toMatchObject({ noted: true })
  w.tokens = 60000
  await w.advance(HOUR)
  expect(conts(w).length).toBe(1)
  await ourTurn($, w, 5, 60000, 'Handled it.')
  expect((w.storeGet('cont_ev:' + SID_A) as { noted?: boolean } | undefined)?.noted ?? false).toBe(false)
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

const SIX = { [CONT]: [50, 40, 30, 20, 10, 1].map(m => T0 - m * MIN) }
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
  test(`AR-W1: a day with nobody there, ${name}: at most ${max} continues, 3 of them resumes`, async ($, on) => {
    const w = new World().install(on, o.atCap ? SIX : {})
    const day = await worstDay($, w, o)
    expect(day.continues).toBeLessThanOrEqual(max)
    // Its handoff turns too.
    expect(day.turns).toBeLessThanOrEqual(12)
    expect(w.contClaims.filter(c => c.resume && !c.void).length).toBeLessThanOrEqual(3)
    expect(w.contClaims.filter(c => !c.void).length).toBe(day.continues)
  })
}

test('AR-W2: a long run whose background results bring real work: it goes on for 8 hours under the hourly cap, and uses none of the day\'s resumes', async ($, on) => {
  const w = new World().install(on)
  const day = await worstDay($, w, { calls: 5, tokens: 100000, events: 4, eventTokens: 'grows', hours: 8 })
  expect(day.continues).toBeGreaterThan(30)
  expect([w.rowsOf('halt').length, w.storeGet(RETRY)]).toEqual([0, undefined])
})

test('AR-W3: the same faster than the hourly cap allows: the cap pauses it, and the day\'s three resumes bound it (its last pause comes within 10 hours)', async ($, on) => {
  const w = new World().install(on)
  const day = await worstDay($, w, { calls: 5, tokens: 100000, events: 2, eventTokens: 'grows', hours: 10 })
  expect(day.continues).toBeLessThanOrEqual(25)
  expect((w.storeGet(RETRY) as number[]).length).toBe(3)
  expect((w.storeGet(DUE) as { due: unknown }).due).toBeNull()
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
  const w = new World().install(on, { ...CAPPED, [RETRY]: [T0 - 2 * HOUR] })
  w.resumeHere = WORK
  w.policy = { idleCompaction: false }
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
  await w.start($)
  await turn($, w)
  await w.advance(2 * MIN)
  expect(w.storeGet(DUE)).toBeDefined()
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
