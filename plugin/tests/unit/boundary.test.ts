// U tests through the kit: turn-end scheduler, self-call, nudge, auto-continue, cap, halt,
// thrash and the trigger switches.
import { expect, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'
import { assemble, assembleIf, hasAsset } from '../../hooks/lib/assemble'
import { assetText } from '../../hooks/lib/assets.gen'
import { windowSetting } from '../../hooks/lib/config'
import { inHour } from '../../hooks/lib/record'
import { claimTurn, newState, promptEntering, promptNotEntered, promptQueued, refuseOwnSubmit, rejectClass, storeWord, userFirst as isUserFirst } from '../../hooks/lib/deps'
import { HALT_REASON_TEXT, maxCalls } from '../../hooks/lib/handoff-turn'
import { continueLine } from '../../hooks/lib/cont'
import { AGENT, SID_A, T0, WATCH, World, markerNonce, bare, raiseCompact } from './harness.test'

/** The handoff-turn asset ships in this build (else last cycles degrade to no handoff turn). */
const TURN = hasAsset('handoff-turn')
const halted = (w: World, reason: keyof typeof HALT_REASON_TEXT, tokens = '610,000') =>
  assemble(w.name, 'checkpoint-nudge', TURN ? ['halt', 'halt-handoff'] : ['halt'], { tokens, halt_reason: HALT_REASON_TEXT[reason] })
const handoffSubmit = (w: World, reason: keyof typeof HALT_REASON_TEXT) =>
  `${assembleIf(w.name, 'handoff-turn', ['submit', 'submit-halt'], { halt_reason: HALT_REASON_TEXT[reason], max_calls: String(maxCalls()), store: storeWord(w.root, w.name) ?? '' })} [${w.lastHt() ?? ''}]`

/** The continue's fixed line after its opening words. */
const CONT = continueLine('x').replace("Note from the user's x plugin: ", '')

/** A main turn that crosses the soft max (nudge), ends with `answer`, and compacts at 500 ms. */
async function nudgedTurn($: Engine, w: World, answer = 'Checkpoint: clean · Step 1: run the tests'): Promise<void> {
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, answer)
  await w.advance(500)
}

test('AT-M2-01: boundary at 410K after a clean answer: one $.session.compact with the mod-self nonce', { options: { precompact_turn: 'false' } }, async ($, on) => {
  const w = new World().install(on)
  let dispatchedBefore = false
  w.atCompact = () => {
    dispatchedBefore = w.callsOf('dispatch').length === 1
  }
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  expect(w.compacts.length).toBe(1)
  const d = w.callsOf('dispatch')[0]
  expect(dispatchedBefore).toBe(true)
  expect(w.flag(d, '--channel')).toBe('mod-self')
  expect(w.flag(d, '--trigger')).toBe('plugin')
  expect(w.flag(d, '--midturn')).toBe('false')
  expect(markerNonce(w, w.compacts[0]?.instructions)).toBe(w.flag(d, '--nonce'))
  expect(w.compacts[0]?.instructions).not.toContain('This began mid-turn')
  expect(w.callsOf('checkpoint').length).toBe(1)
  expect(w.callsOf('save-copy').length).toBe(1)
  expect(w.submits.length).toBe(1)
  expect(w.submits[0]).toContain(CONT)
})

test('AT-B-01: timer at 2000 ms; a turn.start 1 s later cancels it', { options: { precompact_turn: 'false' } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(1999)
  expect(w.compacts.length).toBe(0)
  await w.advance(1)
  expect(w.compacts.length).toBe(1)

  w.compacts = []
  await w.advance(60000)
  await w.turnStart($)
  await w.turnEnd($)
  await w.advance(1000)
  await w.turnStart($)
  await w.advance(10000)
  expect(w.compacts.length).toBe(0)
})

test('AT-B-02: a turn ending while an AskUserQuestion call is open: skip why=asks, no timer', async ($, on) => {
  const w = new World().install(on)
  let release: (() => void) | undefined
  w.toolAnswer = tool => (tool === 'AskUserQuestion' ? new Promise(r => (release = () => r({ result: {} }))) : { result: {} })
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  const open = $.tool.call({ tool: 'AskUserQuestion', questions: [] } as never)
  await w.settle()
  await w.turnEnd($)
  expect(w.rowsOf('skip').map(r => r.why)).toEqual(['asks'])
  await w.advance(5000)
  expect(w.compacts.length).toBe(0)
  release?.()
  await open
})

test('AT-B-03: an eligible turn end 10 s after a plugin compaction: skip why=cooldown', { options: { precompact_turn: 'false' } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  expect(w.compacts.length).toBe(1)
  await w.advance(8000)
  await w.userTurn($)
  await w.turnEnd($)
  expect(w.rowsOf('skip').map(r => r.why)).toEqual(['cooldown'])
  await w.advance(5000)
  expect(w.compacts.length).toBe(1)
})

test('AT-B-04: one nudge per main turn; none for a subagent call or a denied call', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 700000
  expect((await w.tool($, AGENT)).context).toBeUndefined()
  w.tokens = 620000
  w.toolAnswer = () => ({ deny: 'no' })
  expect((await w.tool($)).deny).toBe('no')
  w.toolAnswer = () => ({ result: {} })
  w.tokens = 610000
  const first = await w.tool($)
  const second = await w.tool($)
  expect(first.context?.length).toBe(1)
  expect(first.context?.[0]).toContain(`Note from the user's ${w.name} plugin: context is at 610,000 tokens.`)
  expect(first.context?.[0]).toContain('Then it resumes the work by itself')
  expect(second.context).toBeUndefined()
  expect(w.rowsOf('nudge').length).toBe(1)
})

test('AT-B-05: two consecutive unshaped main verdicts: [halt] nudge with its reason; one handoff-turn submit, no continue, no compaction', async ($, on) => {
  const w = new World().install(on)
  w.summaryMode = 'unshaped'
  await w.start($)
  await w.turnStart($)
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'auto' })
  expect(w.rowsOf('halt').length).toBe(1)
  expect(w.rowsOf('halt')[0]?.reason).toBe('2-nonok')
  // One line tells the user of the pause (pause.ts), and no toast beside it.
  await w.advance(1000)
  expect(w.uiLogs.filter(t => t.includes('automatic work is paused')).length).toBe(1)
  expect(w.toasts.filter(t => /halt|paused/.test(t))).toEqual([])
  expect(w.auto().halt).not.toBeNull()
  w.tokens = 610000
  w.compacts = []
  const r = await w.tool($)
  expect(r.context?.[0]).toBe(halted(w, '2-nonok'))
  expect(r.context?.[0]).not.toContain('Then it resumes the work by itself')
  // A [halt] nudge promises no compaction. Not guarded on the asset:
  // a build whose nudge still makes the promise (before wp/text febc3c1, or a revert) fails here.
  expect(r.context?.[0]).not.toContain('the plugin compacts the session into a handoff summary')
  expect(r.context?.[0]).toContain('It compacts afterwards only if auto-continue is off or at its hourly limit.')
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual(TURN ? [handoffSubmit(w, '2-nonok')] : [])
  expect(w.rowsOf('continue').map(r => r.result)).toEqual(['halt:2-nonok'])
  if (TURN) {
    await w.turnStart($, '')
    await w.turnEnd($, 'Handoff written.')
    await w.advance(60000)
  }
  expect(w.compacts.length).toBe(0)
  expect(w.rowsOf('halt').length).toBe(1)
})

test('a continue answered { drop }: continue skipped:submit-failed', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  w.submitDrop = 'a Stop stands'
  await nudgedTurn($, w)
  expect(w.compacts.length).toBe(1)
  expect(w.rowsOf('continue').map(r => r.result)).toEqual(['skipped:submit-failed'])
})

/** A nudged turn ends; `meanwhile` runs after its end, before the 500-ms compaction and its continue. */
async function userFirst($: Engine, w: World, meanwhile: () => Promise<void>): Promise<string> {
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await meanwhile()
  await w.advance(500)
  expect(w.compacts.length).toBe(1)
  return w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''
}

const PERSON = 'stop, use the staging database instead'
const isCont = (t: string) => t.includes(CONT)

test('AF-C1: a person\'s prompt entering during the compaction, before the continue: no continue, the block stays for that prompt\'s turn', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  let open!: () => void
  const nonce = await userFirst($, w, async () => {
    w.compactGate = new Promise<void>(r => { open = r })
  })
  await $.prompt.submit({ text: PERSON, origin: { kind: 'composer' } } as never)
  open()
  await w.settle()
  expect(w.submits.filter(isCont)).toEqual([])
  expect(w.rowsOf('continue').map(r => r.result)).toEqual(['skipped:user-first'])
  expect(sent(w)).toEqual([])
  expect(w.claims.get(nonce)).toBeUndefined()
  await w.turnStart($, PERSON)
  const block = (await $.prompt.context({ blocks: [] })).blocks.find(b => b.name === `${w.name}-resume`)
  expect(block?.text.startsWith(`The ${w.name} plugin adds this after compaction`)).toBe(true)
  expect(w.claims.get(nonce)).toBe('prompt.context')
})

test('AF-C1: a main turn that started during the compaction: no continue', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  let open!: () => void
  await userFirst($, w, async () => {
    w.compactGate = new Promise<void>(r => { open = r })
  })
  await w.turnStart($, PERSON)
  open()
  await w.advance(10)
  // That turn's start already turned the continue off (resumeAfter): no row.
  expect(w.submits.filter(isCont)).toEqual([])
  expect(w.rowsOf('continue').map(r => r.result)).toEqual([])
})

test('AF-C2: a person\'s prompt entering after the continue\'s claim: our prompt.submit hook drops the continue (no await between check and drop); the block goes to that prompt\'s turn, the stamp is not spent', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  // Our own prompt.submit hook drops ours in this state (refuseOwnSubmit, unit test below); a hook beneath stands in for it here.
  w.dropIf = text => (isCont(text) ? 'a user prompt came first' : undefined)
  let release: (() => void) | undefined
  w.atHelper = async (sub, args) => {
    if (sub === 'claim' && args.includes('prompt.submit')) await new Promise<void>(r => { release = r })
  }
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await w.advance(500)
  expect(release).toBeDefined()
  await $.prompt.submit({ text: PERSON, origin: { kind: 'composer' } } as never)
  release?.()
  await w.settle()
  const nonce = w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''
  expect(w.rowsOf('continue').map(r => r.result)).toEqual(['skipped:user-first'])
  expect([sent(w), w.auto().op]).toEqual([[], null])
  expect(w.claims.get(nonce)).toBe('prompt.submit')
  await w.turnStart($, PERSON)
  const block = (await $.prompt.context({ blocks: [] })).blocks.find(b => b.name === `${w.name}-resume`)
  expect(block?.text.startsWith(`The ${w.name} plugin adds this after compaction`)).toBe(true)
  expect(w.rowsOf('mod_outcome').find(r => r.nonce === nonce)?.resume).toBe('delivered:prompt.context')
})

/** When each automatic submit of the session went out. */
const sent = (w: World): number[] => w.auto().sends.filter(x => x.kind !== 'handoff').map(x => x.at)

const AUTO = { sid: SID_A, key: 'c-1', kind: 'continue' as const, after: undefined, session: 0, person: 0 }

test('AF-C2: refuseOwnSubmit covers the continue: refused while a main turn runs or a prompt of another is entering', () => {
  const s = newState('l')
  s.auto.submitting = AUTO
  expect(refuseOwnSubmit(s)).toBe(false)
  promptEntering(s, 'composer')
  expect(refuseOwnSubmit(s)).toBe(true)
  promptNotEntered(s, 'composer')
  expect(refuseOwnSubmit(s)).toBe(false)
  s.mainTurnRunning = true
  expect(refuseOwnSubmit(s)).toBe(true)
  s.auto.submitting = undefined
  expect(refuseOwnSubmit(s)).toBe(false)
})

test('AF-C3: a task notification\'s or another plugin\'s entering prompt is not a person first: the continue runs after its turn; a handoff-turn submit is still refused', () => {
  const s = newState('l')
  for (const kind of ['task-notification', 'plugin']) {
    promptEntering(s, kind)
    expect(isUserFirst(s)).toBe(false)
    s.auto.submitting = AUTO
    expect(refuseOwnSubmit(s)).toBe(false)
    s.auto.submitting = undefined
    s.handoffSubmitting = true
    expect(refuseOwnSubmit(s)).toBe(true)
    s.handoffSubmitting = false
    promptNotEntered(s, kind)
  }
  promptEntering(s, 'task-notification')
  promptEntering(s, 'composer')
  expect(isUserFirst(s)).toBe(true)
})

test('AF-C3: a task notification entering during the compaction: the continue is submitted', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  let open!: () => void
  await userFirst($, w, async () => {
    w.compactGate = new Promise<void>(r => { open = r })
  })
  await $.prompt.submit({ text: NOTE('n1'), origin: { kind: 'task-notification' } } as never)
  open()
  await w.settle()
  expect(w.rowsOf('continue').map(r => r.result)).toEqual(['submitted'])
  expect(w.submits.filter(isCont).length).toBe(1)
})

test('AF-C4: a continue dropped for a person\'s prompt whose turn never takes the held block: the turn end reports it undelivered, not delivered:prompt.submit', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  w.dropIf = text => (isCont(text) ? 'a user prompt came first' : undefined)
  let release: (() => void) | undefined
  w.atHelper = async (sub, args) => {
    if (sub === 'claim' && args.includes('prompt.submit')) await new Promise<void>(r => { release = r })
  }
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await w.advance(500)
  await $.prompt.submit({ text: PERSON, origin: { kind: 'composer' } } as never)
  release?.()
  await w.settle()
  const nonce = w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''
  expect(w.claims.get(nonce)).toBe('prompt.submit')
  await w.turnStart($, PERSON)
  await w.turnEnd($)
  expect(w.rowsOf('resume_undelivered').map(r => r.nonce)).toEqual([nonce])
  expect(w.rowsOf('mod_outcome').find(r => r.nonce === nonce)?.resume).toBe('undelivered')
})

test('AF-D2: a person\'s prompt entering before the 500-ms boundary fires, its turn not started: no compaction, no dispatch record', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await $.prompt.submit({ text: PERSON, origin: { kind: 'composer' } } as never)
  await w.advance(500)
  expect(w.compacts.length).toBe(0)
  expect(w.callsOf('dispatch').length).toBe(0)
  expect(w.callsOf('checkpoint').length).toBe(0)
})

/**
 * The boundary 500 ms after a nudged turn's end, held inside the helper call `at` (the checkpoint
 * runs before the dispatch record is written, the dispatch call writes it); `meanwhile` runs there.
 */
async function heldBoundary($: Engine, w: World, at: 'checkpoint' | 'dispatch', meanwhile: () => Promise<void>): Promise<void> {
  let release: (() => void) | undefined
  w.atHelper = async sub => {
    if (sub === at && release === undefined) await new Promise<void>(r => { release = r })
  }
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await w.advance(500)
  expect(release).toBeDefined()
  await meanwhile()
  release?.()
  await w.settle()
}

for (const at of ['checkpoint', 'dispatch'] as const) {
  test(`AF-D1: a person's prompt entering during the ${at} call: no compaction in front of it, no continue`, async ($, on) => {
    const w = new World().install(on)
    await w.start($)
    await heldBoundary($, w, at, async () => {
      await $.prompt.submit({ text: PERSON, origin: { kind: 'composer' } } as never)
    })
    expect(w.compacts.length).toBe(0)
    expect(w.submits.filter(isCont)).toEqual([])
    const records = w.callsOf('dispatch').map(c => w.flag(c, '--nonce'))
    // Stopped before the record when it can; a record already written is closed by its own row.
    expect(records.length).toBe(at === 'checkpoint' ? 0 : 1)
    expect(w.rowsOf('compacted').map(r => [r.nonce, r.skip])).toEqual(at === 'checkpoint' ? [] : [[records[0], 'user-first']])
  })

  test(`AF-D1: a main turn that starts during the ${at} call: no compaction`, async ($, on) => {
    const w = new World().install(on)
    await w.start($)
    await heldBoundary($, w, at, async () => {
      await w.turnStart($, PERSON)
    })
    expect(w.compacts.length).toBe(0)
    expect(w.rowsOf('compact_rejected').length).toBe(0)
  })
}

test('AT-B-06: 4 nudge-driven cycles within 50 min: 3 continues; the 4th capped at its nudged turn end, then the handoff turn, then one compaction, no continue', { options: { max_auto_continues_per_hour: 3 } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  for (let i = 0; i < 4; i++) {
    if (i === 3) {
      await w.turnStart($)
      w.tokens = 610000
      expect((await w.tool($)).context?.[0]).toBe(halted(w, 'cap'))
      await w.turnEnd($)
      expect(w.rowsOf('continue_capped').length).toBe(1)
      expect(w.compacts.length).toBe(3)
      if (TURN) {
        await w.advance(2000)
        expect(w.submits.slice(3)).toEqual([handoffSubmit(w, 'cap')])
        await w.turnStart($, '')
        await w.turnEnd($, 'LINT stop.')
      }
      await w.advance(500)
      break
    }
    await nudgedTurn($, w)
    w.tokens = 100000
    await w.turnStart($, 'continue text')
    await w.turnEnd($)
    for (let q = 0; q < 2; q++) {
      await w.turnStart($)
      await w.turnEnd($)
    }
    await w.advance(10 * 60000)
  }
  expect(w.compacts.length).toBe(4)
  expect(w.submits.length).toBe(TURN ? 4 : 3)
  expect(w.submits.slice(0, 3).every(t => t.includes(CONT))).toBe(true)
  expect(w.rowsOf('thrash').length).toBe(0)
  expect(w.rowsOf('continue_capped').length).toBe(1)
  expect(w.rowsOf('halt')[0]?.reason).toBe('cap')
})

// The default cap is 6 per rolling hour.
test('AT-CAP-01: default config, 7 nudge-driven cycles within 55 min: 6 continues; the 7th capped at its nudged turn end (halt cap, handoff turn, one compaction, no continue)', { timeoutMs: 30_000 }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  for (let i = 0; i < 7; i++) {
    if (i === 6) {
      await w.turnStart($)
      w.tokens = 610000
      expect((await w.tool($)).context?.[0]).toBe(halted(w, 'cap'))
      await w.turnEnd($)
      expect(w.rowsOf('continue_capped').length).toBe(1)
      expect(w.compacts.length).toBe(6)
      if (TURN) {
        await w.advance(2000)
        expect(w.submits.slice(6)).toEqual([handoffSubmit(w, 'cap')])
        await w.turnStart($, '')
        await w.turnEnd($, 'LINT stop.')
      }
      await w.advance(500)
      break
    }
    await nudgedTurn($, w)
    w.tokens = 100000
    await w.turnStart($, 'continue text')
    await w.turnEnd($)
    for (let q = 0; q < 2; q++) {
      await w.turnStart($)
      await w.turnEnd($)
    }
    await w.advance(8 * 60000)
  }
  expect(w.compacts.length).toBe(7)
  expect(w.submits.length).toBe(TURN ? 7 : 6)
  expect(w.submits.slice(0, 6).every(t => t.includes(CONT))).toBe(true)
  expect(w.rowsOf('thrash').length).toBe(0)
  expect(w.rowsOf('continue').filter(r => r.result === 'submitted').length).toBe(6)
  expect(w.rowsOf('halt')[0]?.reason).toBe('cap')
})

test('AT-B-07: two plugin compactions, each re-reaching target within 2 main turns: thrash + halt', { options: { precompact_turn: 'false', max_auto_continues_per_hour: 0 } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  w.tokens = 410000
  for (let i = 0; i < 2; i++) {
    await w.turnStart($)
    await w.turnEnd($)
    await w.advance(2000)
    await w.advance(60000)
  }
  expect(w.compacts.length).toBe(2)
  await w.turnStart($)
  await w.turnEnd($)
  expect(w.rowsOf('thrash').length).toBe(1)
  expect(w.rowsOf('halt')[0]?.reason).toBe('thrash')
  expect(w.rowsOf('skip').map(r => r.why)).toEqual(['halt'])
  await w.advance(5000)
  expect(w.compacts.length).toBe(2)
})

test('AT-B-08: halt, then a user-typed turn: halt cleared; the next nudge-driven compaction continues', async ($, on) => {
  const w = new World().install(on)
  w.summaryMode = 'unshaped'
  await w.start($)
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'auto' })
  expect(w.rowsOf('halt').length).toBe(1)
  w.summaryMode = 'ok'
  await nudgedTurn($, w)
  expect(w.rowsOf('halt').filter(r => r.active === false).length).toBe(1)
  expect(w.auto().halt).toBeNull()
  expect(w.submits.length).toBe(1)
})

test('AT-B-09: a nudged turn that ends aborted: no compaction and no continue for it', { options: { precompact_turn: 'false' } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 610000
  await w.tool($)
  await w.turnEnd($, '', 'aborted')
  await w.advance(5000)
  expect(w.compacts.length).toBe(0)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  // The aborted turn's own continue is gone; the planned compaction of the next one gets its own.
  expect(w.compacts.length).toBe(1)
  expect(w.rowsOf('continue').map(r => r.after)).toEqual(['planned'])
})

test('AT-B-10: continue with the claim still free: fixed line + block, ≤9,800 chars (BLOCK_MAX 9,500 + the fixed line), claim prompt.submit', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await nudgedTurn($, w)
  expect(w.submits.length).toBe(1)
  const text = w.submits[0] ?? ''
  expect(text).toContain(`[c-${w.flag(w.callsOf('dispatch')[0], '--nonce')}]`)
  expect(bare(text).startsWith(`Note from the user's ${w.name} plugin: ${CONT}\n\nThe ${w.name} plugin adds this after compaction`)).toBe(true)
  expect(text.length <= 9800).toBe(true)
  const nonce = w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''
  expect(w.claims.get(nonce)).toBe('prompt.submit')
  expect(w.rowsOf('continue')[0]?.result).toBe('submitted')
})

test('AT-B-12: a nudged turn ending on a question, or with an AskUserQuestion call: skip why=asks-user', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await nudgedTurn($, w, 'All green.\n\nShould I push now?')
  expect(w.compacts.length).toBe(1)
  await w.advance(60000)
  await w.turnStart($)
  w.tokens = 610000
  await w.tool($)
  await $.tool.call({ tool: 'AskUserQuestion', questions: [] } as never)
  await w.turnEnd($)
  await w.advance(500)
  expect(w.compacts.length).toBe(2)
  expect(w.rowsOf('skip').filter(r => r.why === 'asks-user').length).toBe(2)
  expect(w.submits.length).toBe(0)
})

/** A nudged turn that runs one AskUserQuestion call the bottom answers with `answer`; three quiet
 * turns first when a plugin compaction ran before, so two in a row never read as a thrash. */
async function askedTurn($: Engine, w: World, answer: unknown): Promise<void> {
  if (w.compacts.length > 0) {
    await w.advance(60000)
    for (let i = 0; i < 3; i++) {
      await w.userTurn($)
      w.tokens = 50000
      await w.turnEnd($, 'ok')
    }
  }
  w.toolAnswer = tool => (tool === 'AskUserQuestion' ? answer : { result: {} })
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await $.tool.call({ tool: 'AskUserQuestion', questions: [] } as never)
  await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
  await w.advance(500)
}

test('AT-B-12a: an answered AskUserQuestion call does not block auto-continue (a choice, typed text, or a follow-up request)', async ($, on) => {
  const answers: unknown[] = [
    { result: { questions: [], answers: { 'Which one?': 'Bold' } } },
    { result: { questions: [], answers: {}, response: 'the second, please' } },
    { result: { questions: [], answers: {}, followUp: true } },
  ]
  const w = new World().install(on)
  await w.start($)
  for (const [i, a] of answers.entries()) {
    await askedTurn($, w, a)
    expect(w.compacts.length).toBe(i + 1)
    expect(w.submits.length).toBe(i + 1)
  }
  expect(w.rowsOf('skip').filter(r => r.why === 'asks-user').length).toBe(0)
  expect(w.rowsOf('continue').map(r => r.result)).toEqual(['submitted', 'submitted', 'submitted'])
})

test('AT-B-12b: a dialog that closed unanswered still blocks auto-continue: timed out, empty, rejected, denied', async ($, on) => {
  const unanswered: unknown[] = [
    { result: { questions: [], answers: { 'Which one?': 'Bold' }, afkTimeoutMs: 600000 } },
    { result: { questions: [], answers: {} } },
    { isError: true, result: 'The user doesn\'t want to proceed with this tool use.', text: 'rejected' },
    { deny: 'not now' },
  ]
  const w = new World().install(on)
  await w.start($)
  for (const [i, a] of unanswered.entries()) {
    await askedTurn($, w, a)
    expect(w.compacts.length).toBe(i + 1)
  }
  expect(w.rowsOf('skip').filter(r => r.why === 'asks-user').length).toBe(4)
  expect(w.submits.length).toBe(0)
})

test('AT-B-12c: an answered dialog does not hide a reply that ends on a question', async ($, on) => {
  const w = new World().install(on)
  w.toolAnswer = tool => (tool === 'AskUserQuestion' ? { result: { questions: [], answers: { 'Which one?': 'Bold' } } } : { result: {} })
  await w.start($)
  await w.userTurn($)
  w.tokens = 610000
  await w.tool($)
  await $.tool.call({ tool: 'AskUserQuestion', questions: [] } as never)
  await w.turnEnd($, 'Done with Bold.\n\nShould I push now?')
  await w.advance(500)
  expect(w.compacts.length).toBe(1)
  expect(w.rowsOf('skip').map(r => r.why)).toEqual(['asks-user'])
  expect(w.submits.length).toBe(0)
})

test('AT-B-13: halt mode: a turn end at 450K skips (halt); a tool call at 610K gets [halt]; that turn end starts a handoff turn', async ($, on) => {
  const w = new World().install(on)
  w.summaryMode = 'unshaped'
  await w.start($)
  await w.turnStart($)
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'auto' })
  w.tokens = 450000
  await w.turnEnd($)
  expect(w.rowsOf('skip').map(r => r.why)).toEqual(['halt'])
  await w.advance(5000)
  expect(w.compacts.length).toBe(2)
  // A user turn clears halt; two more non-ok verdicts in it halt again, and its nudge is [halt].
  await w.turnStart($)
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'auto' })
  w.tokens = 610000
  expect((await w.tool($)).context?.[0]).toBe(halted(w, '2-nonok'))
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual(TURN ? [handoffSubmit(w, '2-nonok')] : [])
  expect(w.rowsOf('skip').map(r => r.why)).toEqual(TURN ? ['halt'] : ['halt', 'halt'])
  expect(w.compacts.length).toBe(4)
})

test('halt mode of a version before the record (halt.json) becomes a pause, until a user-typed turn clears it', async ($, on) => {
  const w = new World().install(on)
  w.files.set(`${WATCH}/${SID_A}/halt.json`, JSON.stringify({ active: true, reason: 'thrash' }))
  await w.start($)
  w.tokens = 410000
  await raiseCompact($, { trigger: 'auto', agentId: undefined })
  await $.turn.complete({ answer: 'x', durationMs: 1, isAborted: false, turnId: 't0', reason: 'answer' })
  expect(w.rowsOf('skip').map(r => r.why)).toEqual(['halt'])
  await w.userTurn($)
  expect(w.rowsOf('halt').map(r => r.active)).toEqual([true, false])
})

// Before 0.1.25 a complete summary read truncated when Claude Code added more lines after it than the
// plugin knew; two in a row halted the session, and an unattended one had nobody to clear it.
const HALT_SINCE = '2026-10-21T14:00:10+03:00'
const roll = (ts: string, verdict: string, more: Record<string, unknown> = {}) =>
  JSON.stringify({ ev: 'compaction', ts, actor: 'main', verdict, verdict_source: 'postcompact', ...more }) + '\n'
const HALTED: { name: string; reason?: string; since?: string; rows?: string; lifted: boolean }[] = [
  { name: 'the PostCompact hook read the halt\'s summary as ok', rows: roll('2026-10-21T13:30:00.000+03:00', 'truncated') + roll('2026-10-21T14:00:10.400+03:00', 'ok'), lifted: true },
  { name: 'the hook read it as truncated too', rows: roll('2026-10-21T13:30:00.000+03:00', 'ok') + roll('2026-10-21T14:00:05.000+03:00', 'truncated'), lifted: false },
  { name: 'a good summary after a real halt', rows: roll('2026-10-21T14:00:05.000+03:00', 'truncated') + roll('2026-10-21T15:00:00.000+03:00', 'ok'), lifted: false },
  { name: 'only an older compaction\'s row', rows: roll('2026-10-21T13:30:00.000+03:00', 'ok'), lifted: false },
  { name: 'a subagent\'s row', rows: roll('2026-10-21T14:00:05.000+03:00', 'ok', { actor: 'a1b2c3d4e5f600001' }), lifted: false },
  { name: 'no row', lifted: false },
  { name: 'another reason', reason: 'thrash', rows: roll('2026-10-21T14:00:05.000+03:00', 'ok'), lifted: false },
]
for (const c of HALTED) {
  test(`CC346-03: a saved halt (${c.reason ?? '2-nonok'}), ${c.name}: ${c.lifted ? 'lifted at load, with its row' : 'stays'}`, async ($, on) => {
    const w = new World().install(on)
    w.files.set(`${WATCH}/${SID_A}/halt.json`, JSON.stringify({ active: true, reason: c.reason ?? '2-nonok', since: HALT_SINCE }))
    if (c.rows !== undefined) w.files.set(`${WATCH}/${SID_A}/compactions.jsonl`, c.rows + '{"ev":"compaction","cut')
    await w.start($)
    expect(w.rowsOf('halt').map(r => [r.reason, r.active])).toEqual([[c.reason ?? '2-nonok', !c.lifted]])
    expect(w.auto().halt !== null).toBe(!c.lifted)
    w.tokens = 410000
    await w.userTurn($, 'Background task finished.', 'task-notification')
    await w.turnEnd($)
    expect(w.rowsOf('skip').filter(r => r.why === 'halt').length).toBe(c.lifted ? 0 : 1)
  })
}

/**
 * Halt on, a task notification's turn running: a prompt of `origin` is queued over it (typed
 * mid-turn, `turnId` set) and starts its own turn after it ends (seen in a real session).
 */
async function queuedTurn($: Engine, w: World, origin: { kind: string; name?: string }): Promise<void> {
  w.files.set(`${WATCH}/${SID_A}/halt.json`, JSON.stringify({ active: true, reason: '2-nonok' }))
  w.storeSet(`cont:${SID_A}`, [T0 - 1000, T0 - 500])
  await w.start($)
  await w.userTurn($, 'Background task finished.', 'task-notification')
  await $.prompt.submit({ text: 'look at the failing spec', origin, turnId: 't1', wait: false } as never)
  await w.turnEnd($)
  await w.turnStart($, 'look at the failing spec')
}

test('AF-B1: halt on; a person\'s prompt queued while a turn runs starts its own turn after it: halt clears and the continue stamps reset', async ($, on) => {
  const w = new World().install(on)
  await queuedTurn($, w, { kind: 'composer' })
  expect(w.rowsOf('halt').map(r => [r.reason, r.active])).toEqual([['2-nonok', true], ['2-nonok', false]])
  expect(w.auto().halt).toBeNull()
  expect(inHour(w.auto(), w.clock.now())).toBe(0)
})

for (const origin of [{ kind: 'task-notification' }, { kind: 'plugin', name: 'other' }]) {
  test(`AF-B2: halt on; a ${origin.kind} prompt queued mid-turn that starts its own turn leaves halt on`, async ($, on) => {
    const w = new World().install(on)
    await queuedTurn($, w, origin)
    expect(w.rowsOf('halt').map(r => r.active)).toEqual([true])
    expect(w.auto().halt).not.toBeNull()
    expect(inHour(w.auto(), w.clock.now())).toBe(2)
  })
}

const NOTE = (id: string) => `<task-notification>\n<task-id>${id}</task-id>\n<summary>Monitor done, 3 entries: y</summary>\n</task-notification>`

/** Turn `id` starts for an entering prompt of `kind` with `text`, then ends (the count reset). */
function enteredTurn(s: ReturnType<typeof newState>, id: string, kind: string, text: string): void {
  s.foreignPrompts = 0
  promptEntering(s, kind)
  claimTurn(s, text)
  s.turnId = id
  s.foreignPrompts = 0
}

test('AF-B3: a short prompt queued over turn A went into it; a task notification\'s turn whose text holds that string is not taken for it: halt is not cleared, and the next person\'s turn gets its own origin', () => {
  const s = newState('l')
  s.turnId = 'A'
  promptQueued(s, 'composer', 'y', 'A')
  enteredTurn(s, 'B', 'task-notification', NOTE('b1'))
  expect(s.turnOrigin).toBe('task-notification')
  enteredTurn(s, 'C', 'composer', 'next step please')
  expect(s.turnOrigin).toBe('composer')
})

for (const between of [1, 2]) {
  test(`AF-B4: a person's prompt queued over turn A starts its own turn after ${between} task notification turn(s): origin composer`, () => {
    const s = newState('l')
    s.turnId = 'A'
    promptQueued(s, 'composer', 'look at the failing spec', 'A')
    for (let i = 0; i < between; i++) {
      enteredTurn(s, `B${i}`, 'task-notification', NOTE(`b${i}`))
      expect(s.turnOrigin).toBe('task-notification')
    }
    claimTurn(s, 'look at the failing spec')
    expect(s.turnOrigin).toBe('composer')
    expect(s.queuedKinds).toEqual([])
  })
}

test('AF-B5: a queued prompt is kept for MAX_ENTERING later turns, one of a person for ten times as many, then dropped; one entering idle with the same text takes the entering kind', () => {
  const s = newState('l')
  s.turnId = 'A'
  promptQueued(s, 'composer', 'ok', 'A')
  promptQueued(s, 'peer', 'hello', 'A')
  for (let i = 0; i < 4; i++) enteredTurn(s, `B${i}`, 'task-notification', NOTE(`b${i}`))
  expect(s.queuedKinds.map(k => k.kind)).toEqual(['composer', 'peer'])
  for (let i = 4; i < 40; i++) enteredTurn(s, `B${i}`, 'task-notification', NOTE(`b${i}`))
  expect(s.queuedKinds.map(k => k.kind)).toEqual(['composer'])
  enteredTurn(s, 'B40', 'task-notification', NOTE('b40'))
  expect(s.queuedKinds).toEqual([])
  promptQueued(s, 'plugin', 'ok', 'B40')
  s.foreignPrompts = 0
  promptEntering(s, 'composer', 'ok')
  expect(s.queuedKinds).toEqual([])
  claimTurn(s, 'ok')
  expect(s.turnOrigin).toBe('composer')
  expect(s.enteringKinds).toEqual([])
})

test('AT-M2-03: $.session.compact rejects: compact_rejected, busy released, no timer; the next turn end schedules again', { options: { precompact_turn: 'false' } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  w.compactMode = 'reject'
  await w.turnEnd($)
  await w.advance(2000)
  // The row carries the rejection's text as the engine gave it (one line, ≤160 chars) and its class.
  const rej = w.rowsOf('compact_rejected')[0]
  const error = typeof rej?.error === 'string' ? rej.error : ''
  expect([error.length > 0, error.length <= 160, error.includes('\n'), rej?.error_class]).toEqual([true, true, false, rejectClass(error)])
  expect(w.rowsOf('headless').length).toBe(0)
  await w.advance(30000)
  expect(w.compacts.length).toBe(1)
  w.compactMode = 'ok'
  await w.turnStart($)
  await w.turnEnd($)
  await w.advance(2000)
  expect(w.compacts.length).toBe(2)
  expect(w.callsOf('save-copy').length).toBe(1)
})

test('AT-M2-04: $.session.compact resolves {skip:"vetoed"}: no save, no block, no continue', async ($, on) => {
  const w = new World().install(on)
  w.compactMode = { skip: 'vetoed' }
  await w.start($)
  await nudgedTurn($, w)
  expect(w.compacts.length).toBe(1)
  expect(w.rowsOf('compacted').map(r => r.skip)).toEqual(['vetoed'])
  expect(w.callsOf('save-copy').length).toBe(0)
  expect(w.callsOf('measure').length).toBe(0)
  expect(w.submits.length).toBe(0)
})

test('AT-P-09: triggers false: one triggers_off row; no nudge, compaction or submit; shaping still appends', { options: { triggers: false } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 610000
  expect((await w.tool($)).context).toBeUndefined()
  w.tokens = 450000
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.rowsOf('triggers_off').length).toBe(1)
  expect(w.rowsOf('nudge').length).toBe(0)
  expect(w.compacts.length).toBe(0)
  expect(w.submits.length).toBe(0)
  await raiseCompact($, { trigger: 'auto' })
  expect(markerNonce(w, w.compacts[0]?.instructions)).toBeDefined()
})

test('AT-P-04: window 200000: trigger_disabled_small_window; no nudge or plugin compaction; shaping appends', async ($, on) => {
  const w = new World({ window: 200000 }).install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 150000
  expect((await w.tool($)).context).toBeUndefined()
  await w.turnEnd($)
  await w.advance(5000)
  const eff = w.rowsOf('config_effective')[0]
  // Disabled, so the thresholds are null and the computed values are the raw fields.
  expect([eff?.soft_max, eff?.target, eff?.soft_max_raw, eff?.target_raw]).toEqual([null, null, 115000, 67000])
  expect([eff?.disabled, eff?.small_window, eff?.min_window]).toEqual(['trigger-disabled-small-window', true, 329000])
  expect(w.rowsOf('trigger_disabled_small_window').length).toBe(1)
  expect(w.compacts.length).toBe(0)
  await raiseCompact($, { trigger: 'auto' })
  expect(markerNonce(w, w.compacts[0]?.instructions)).toBeDefined()
})

test('AT-P-03: soft max 900000 over window 800000: soft_max 715000, target 400000, one config_clamped', {
  options: { compact_soft_max_tokens: 900000, native_window_tokens: 800000 },
}, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  const eff = w.rowsOf('config_effective')[0]
  expect(eff?.soft_max).toBe(715000)
  expect(eff?.target).toBe(400000)
  expect(w.rowsOf('config_clamped').map(r => [r.key, r.configured, r.effective])).toEqual([['soft_max', 900000, 715000]])
})

test('AT-Q-08 (mod part): queue_cmd set: the nudge keeps [queue] with @queue_add@ naming this cycle\'s compaction nonce; unset: dropped', { options: { queue_cmd: '/q/bin/queue' } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 610000
  const r = await w.tool($)
  await w.turnEnd($)
  await w.advance(500)
  const nonce = w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''
  const queueAdd = storeWord(w.root, w.name) + ` queue-add --sid ${SID_A} --nonce ${nonce}`
  expect(r.context?.[0]).toBe(assemble(w.name, 'checkpoint-nudge', ['continue', 'queue'], { tokens: '610,000', queue_add: queueAdd }))
  if (assetText('checkpoint-nudge', w.name).includes('@queue_add@')) expect(r.context?.[0]).toContain(queueAdd)
  // The mod itself never runs the queue tool or queue-add.
  expect(w.callsOf('queue-add').length).toBe(0)
})

test('AT-Q-08 (mod part): queue_cmd unset: the nudge has no [queue] line', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.turnStart($)
  w.tokens = 610000
  expect((await w.tool($)).context?.[0]).toBe(assemble(w.name, 'checkpoint-nudge', ['continue'], { tokens: '610,000' }))
})

test('AT-P5-07 (row): window 100000: config_effective has null thresholds, raw 15000 / -33000, min_window 329000; triggers off still computes them', async ($, on) => {
  const w = new World({ window: 100000 }).install(on)
  await w.start($)
  const eff = w.rowsOf('config_effective')[0]
  expect([eff?.soft_max, eff?.target, eff?.soft_max_raw, eff?.target_raw, eff?.disabled, eff?.small_window, eff?.min_window])
    .toEqual([null, null, 15000, -33000, 'trigger-disabled-small-window', true, 329000])
  expect(eff?.clamped).toEqual(['soft_max', 'target'])
})

test('AT-P5-07 (row, triggers off): small_window, min_window and the clamped list are computed as with triggers on', { options: { triggers: false } }, async ($, on) => {
  const w = new World({ window: 100000 }).install(on)
  await w.start($)
  const eff = w.rowsOf('config_effective')[0]
  expect([eff?.disabled, eff?.small_window, eff?.min_window, eff?.soft_max, eff?.soft_max_raw]).toEqual(['triggers-off', true, 329000, null, 15000])
  expect(eff?.clamped).toEqual(['soft_max', 'target'])
  expect(w.rowsOf('triggers_off').length).toBe(1)
})

test('AT-P5-07 (row): native_window_tokens 50000 counts as 100000, with one config_clamped', { options: { native_window_tokens: 50000 } }, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  expect(w.rowsOf('config_effective')[0]?.window).toBe(100000)
  expect(w.rowsOf('config_clamped').filter(r => r.key === 'native_window_tokens').map(r => [r.configured, r.effective])).toEqual([[50000, 100000]])
})

// 0.1.3 small fixes: an unset native_window_tokens follows Claude Code's own autoCompactWindow
// setting (before, a user had to repeat 800000 in the option by hand); an option set still wins.
const NW_ROWS: { name: string; options?: Record<string, number>; set?: unknown; window: number }[] = [
  { name: 'autoCompactWindow 800000, option unset: window 800000', set: 800000, window: 800000 },
  { name: 'option 900000 over autoCompactWindow 800000: window 900000', options: { native_window_tokens: 900000 }, set: 800000, window: 900000 },
  { name: 'autoCompactWindow 2000000 over a 1,000,000 model window: window 1000000', set: 2000000, window: 1000000 },
  { name: 'autoCompactWindow 50000: counts as the 100,000 floor', set: 50000, window: 100000 },
  { name: 'autoCompactWindow "800000" (not a number): the model window', set: '800000', window: 1000000 },
  { name: 'no autoCompactWindow: the model window', window: 1000000 },
]
for (const r of NW_ROWS) {
  test(`NW-SET (0.1.3): ${r.name}`, { options: r.options ?? {} }, async ($, on) => {
    const w = new World().install(on)
    if (r.set !== undefined) w.policy = { autoCompactWindow: r.set }
    await w.start($)
    const eff = w.rowsOf('config_effective')[0]
    expect([eff?.window, eff?.native_trigger]).toEqual([r.window, r.window - 33000])
  })
}

test('NW-SET (0.1.3): autoCompactWindow 800000: soft max 900000 is clamped to 715000, as with the option set to 800000', { options: { compact_soft_max_tokens: 900000 } }, async ($, on) => {
  const w = new World().install(on)
  w.policy = { autoCompactWindow: 800000 }
  await w.start($)
  const eff = w.rowsOf('config_effective')[0]
  expect([eff?.soft_max, eff?.target]).toEqual([715000, 400000])
  expect(w.rowsOf('config_clamped').map(r => [r.key, r.configured, r.effective])).toEqual([['soft_max', 900000, 715000]])
})

test('NW-SET (0.1.3): settings unreadable: the model window', async ($, on) => {
  const w = new World().install(on)
  w.settingsThrow = true
  await w.start($)
  expect(w.rowsOf('config_effective')[0]?.window).toBe(1000000)
})

// 0.1.4: an unset native_window_tokens follows the compaction window Claude Code settled, read
// once per load from the summary context breakdown (no token-count request): its rawMaxTokens is
// the window and its autoCompactThreshold, when present, the native trigger; config_effective logs
// where the window came from and the breakdown's autocompactSource. No breakdown, or a failed
// call: the autoCompactWindow setting as in 0.1.3.
type BdRow = { name: string; options?: Record<string, number>; bd?: { rawMaxTokens: number; autocompactSource: string; autoCompactThreshold?: number }
  throws?: boolean; set?: number; want: [number, number, string, string | null] }
const BD_ROWS: BdRow[] = [
  { name: 'source env (CLAUDE_CODE_AUTO_COMPACT_WINDOW): window and trigger from the breakdown',
    bd: { rawMaxTokens: 500000, autocompactSource: 'env', autoCompactThreshold: 480000 }, want: [500000, 480000, 'breakdown', 'env'] },
  { name: 'source settings: the breakdown wins over the autoCompactWindow read',
    bd: { rawMaxTokens: 800000, autocompactSource: 'settings', autoCompactThreshold: 770000 }, set: 600000, want: [800000, 770000, 'breakdown', 'settings'] },
  { name: 'source model-default: the model default window',
    bd: { rawMaxTokens: 400000, autocompactSource: 'model-default', autoCompactThreshold: 387000 }, want: [400000, 387000, 'breakdown', 'model-default'] },
  { name: 'auto-compaction off (no threshold): trigger window - 33000',
    bd: { rawMaxTokens: 1000000, autocompactSource: 'auto' }, want: [1000000, 967000, 'breakdown', 'auto'] },
  { name: 'a threshold past the window is not the trigger',
    bd: { rawMaxTokens: 600000, autocompactSource: 'auto', autoCompactThreshold: 700000 }, want: [600000, 567000, 'breakdown', 'auto'] },
  { name: 'the breakdown call fails: the autoCompactWindow setting', throws: true, set: 800000, want: [800000, 767000, 'setting', null] },
  { name: 'no breakdown in the reply (an older Claude Code), no setting: the model window', want: [1000000, 967000, 'context', null] },
  { name: 'option 900000 set: the option, no breakdown asked for', options: { native_window_tokens: 900000 },
    bd: { rawMaxTokens: 500000, autocompactSource: 'env', autoCompactThreshold: 480000 }, want: [900000, 867000, 'option', null] },
]
for (const r of BD_ROWS) {
  test(`NW-BD (0.1.4): ${r.name}`, { options: r.options ?? {} }, async ($, on) => {
    const w = new World().install(on)
    w.breakdown = r.bd
    w.breakdownThrow = r.throws === true
    if (r.set !== undefined) w.policy = { autoCompactWindow: r.set }
    await w.start($)
    const eff = w.rowsOf('config_effective')[0]
    expect([eff?.window, eff?.native_trigger, eff?.window_from, eff?.autocompact_source]).toEqual(r.want)
    const asked = w.usageArgs.filter(a => typeof a === 'object' && a !== null && 'breakdown' in a)
    expect(asked).toEqual(r.options?.native_window_tokens ? [] : [{ breakdown: 'summary' }])
  })
}

test('NW-BD (0.1.4): the breakdown is read once while nothing changes, not again at later turns', async ($, on) => {
  const w = new World().install(on)
  w.breakdown = { rawMaxTokens: 500000, autocompactSource: 'env', autoCompactThreshold: 480000 }
  await w.start($)
  await w.userTurn($)
  await w.turnEnd($)
  await w.userTurn($)
  await w.turnEnd($)
  expect(w.usageArgs.filter(a => typeof a === 'object' && a !== null && 'breakdown' in a).length).toBe(1)
  expect(w.rowsOf('config_effective').length).toBe(1)
})

test('a nudge point of 300000 on a 1M window: the planned compaction runs at 300000', { options: { precompact_turn: 'false', compact_soft_max_tokens: 300000 } }, async ($, on) => {
  const w = new World({ tokens: 299000 }).install(on)
  await w.start($)
  await w.userTurn($)
  await w.turnEnd($)
  await w.advance(3000)
  expect(w.compacts.length).toBe(0)
  await w.turnStart($)
  w.tokens = 301000
  await w.turnEnd($)
  await w.advance(3000)
  expect(w.compacts.length).toBe(1)
})

test('a nudge point of 300000, passed by an answer with no tool result after it: no nudge, the handoff turn', { options: { compact_soft_max_tokens: 300000 } }, async ($, on) => {
  const w = new World({ tokens: 299000 }).install(on)
  await w.start($)
  await w.userTurn($)
  w.tokens = 300001
  await w.turnEnd($)
  await w.advance(3000)
  expect([w.rowsOf('nudge').length, w.callsOf('handoff-turn').length, w.compacts.length]).toEqual([0, 1, 0])
})

test('a nudge point of 300000, passed with a tool result after it: the nudge, no handoff turn, the planned compaction', { options: { compact_soft_max_tokens: 300000 } }, async ($, on) => {
  const w = new World({ tokens: 299000 }).install(on)
  await w.start($)
  await w.userTurn($)
  w.tokens = 300001
  expect((await w.tool($)).context?.[0]).toContain('300,001')
  await w.turnEnd($)
  await w.advance(3000)
  expect([w.rowsOf('nudge').length, w.callsOf('handoff-turn').length, w.compacts.length]).toEqual([1, 0, 1])
})

const breakdowns = (w: World): number => w.usageArgs.filter(a => typeof a === 'object' && a !== null && 'breakdown' in a).length

test('WIN-01: the reported window changes in a load: the next turn end reads the thresholds again and compacts by the new ones', { options: { precompact_turn: 'false' } }, async ($, on) => {
  const w = new World({ tokens: 300000 }).install(on)
  await w.start($)
  await w.userTurn($)
  await w.turnEnd($)
  await w.advance(3000)
  expect(w.compacts.length).toBe(0)
  await w.turnStart($)
  w.window = 400000
  await w.turnEnd($)
  await w.advance(3000)
  expect(w.rowsOf('config_effective').map(r => [r.window, r.target, r.soft_max])).toEqual([[1000000, 400000, 600000], [400000, 267000, 315000]])
  expect(w.rowsOf('config_clamped').map(r => [r.key, r.configured, r.effective])).toEqual([['soft_max', 600000, 315000], ['target', 400000, 267000]])
  expect(w.compacts.length).toBe(1)
})

test('WIN-02: another model: read again at the next turn start, so the nudge of that turn goes by its window', async ($, on) => {
  const w = new World().install(on)
  w.breakdown = { rawMaxTokens: 1000000, autocompactSource: 'auto', autoCompactThreshold: 967000 }
  await w.start($)
  await w.userTurn($)
  await w.turnEnd($)
  expect(breakdowns(w)).toBe(1)
  w.model = 'claude-other-model'
  w.breakdown = { rawMaxTokens: 400000, autocompactSource: 'model-default', autoCompactThreshold: 367000 }
  await w.turnStart($)
  w.tokens = 316000
  expect((await w.tool($)).context?.[0]).toContain('316,000')
  expect([breakdowns(w), w.rowsOf('config_effective').map(r => r.window)]).toEqual([2, [1000000, 400000]])
  await w.turnEnd($)
  expect(breakdowns(w)).toBe(2)
})

test('WIN-03: a compaction: read again after it; the same thresholds are logged once', async ($, on) => {
  const w = new World().install(on)
  w.breakdown = { rawMaxTokens: 800000, autocompactSource: 'settings', autoCompactThreshold: 767000 }
  await w.start($)
  await raiseCompact($, { trigger: 'auto' })
  await w.userTurn($)
  await w.turnEnd($)
  expect([breakdowns(w), w.rowsOf('config_effective').length]).toEqual([2, 1])
  w.breakdown = { rawMaxTokens: 500000, autocompactSource: 'settings', autoCompactThreshold: 467000 }
  await raiseCompact($, { trigger: 'manual' })
  await w.userTurn($)
  await w.turnEnd($)
  expect(w.rowsOf('config_effective').map(r => [r.window, r.target])).toEqual([[800000, 400000], [500000, 367000]])
  // a subagent's compaction changes nothing here
  const n = breakdowns(w)
  await raiseCompact($, { trigger: 'auto', agentId: 'a5c0ffee0a1b2c3d4' })
  await w.userTurn($)
  await w.turnEnd($)
  expect(breakdowns(w)).toBe(n)
})

test('WIN-04: a usage, model or settings call that fails is no change', async ($, on) => {
  const w = new World().install(on)
  w.policy = { autoCompactWindow: 800000 }
  await w.start($)
  const fails: ((on: boolean) => void)[] = [
    x => { w.model = x ? undefined : 'claude-test-model' },
    x => { w.usageThrow = x },
    x => { w.settingsThrow = x },
  ]
  for (const fail of fails) {
    fail(true)
    await w.userTurn($)
    await w.turnEnd($)
    fail(false)
    await w.userTurn($)
    await w.turnEnd($)
    expect([breakdowns(w), w.rowsOf('config_effective').map(r => r.window)]).toEqual([1, [800000]])
  }
})

test('WIN-05: autoCompactWindow taken away: the thresholds are read again and planned compactions are on again', async ($, on) => {
  const w = new World().install(on)
  w.policy = { autoCompactWindow: 200000 }
  await w.start($)
  w.policy = {}
  await w.userTurn($)
  await w.turnEnd($)
  expect(w.rowsOf('config_effective').map(r => [r.window, r.target, r.soft_max])).toEqual([[200000, null, null], [1000000, 400000, 600000]])
  // unset is a value of its own: no read at every turn
  const n = breakdowns(w)
  await w.userTurn($)
  await w.turnEnd($)
  expect(breakdowns(w)).toBe(n)
})

const own = (v: unknown, model = 'claude-test-model'): Record<string, unknown> => ({ modelSettings: { [model]: { autoCompactWindow: v } } })

test('WIN-08: /autocompact saves its value under the running model: set, changed, set to auto and removed, it is followed at the next turn; another model\'s is no change', async ($, on) => {
  const w = new World().install(on)
  w.sources = {}
  await w.start($)
  const step = async (user: Record<string, unknown>): Promise<unknown> => {
    w.sources = { user }
    await w.userTurn($)
    await w.turnEnd($)
    return w.rowsOf('config_effective').map(r => r.window)
  }
  expect(await step(own(400000))).toEqual([1000000, 400000])
  expect(await step(own(700000))).toEqual([1000000, 400000, 700000])
  expect(await step({ ...own('auto'), autoCompactWindow: 500000 })).toEqual([1000000, 400000, 700000, 1000000])
  expect(await step({ autoCompactWindow: 500000 })).toEqual([1000000, 400000, 700000, 1000000, 500000])
  const n = breakdowns(w)
  expect(await step({ ...own(300000, 'claude-other-model'), autoCompactWindow: 500000 })).toEqual([1000000, 400000, 700000, 1000000, 500000])
  expect(breakdowns(w)).toBe(n)
})

test('WIN-09: the settings order: the highest file that names a window decides, in one file the model\'s own value before the top-level one', () => {
  const M = 'claude-opus-5-5'
  const at = (layers: Record<string, unknown>[], model: string | undefined = M) => windowSetting(layers, model)
  expect(at([{}, {}])).toBeNull()
  expect(at([{ autoCompactWindow: 200000 }, own(400000, M)])).toBe(200000)
  expect(at([{}, { ...own(400000, M), autoCompactWindow: 200000 }])).toBe(400000)
  expect(at([own('auto', M), { autoCompactWindow: 200000 }])).toBeNull()
  expect(at([own(300000, 'claude-haiku-5-5'), { autoCompactWindow: 200000 }])).toBe(200000)
  expect(at([{ modelSettings: { [M]: { effortLevel: 'high' } }, autoCompactWindow: 200000 }])).toBe(200000)
  expect(at([{ modelSettings: null }, { modelSettings: { [M]: 7 } }])).toBeNull()
  // the canonical name as key matches the other spellings of the model
  for (const id of [M, M + '[1m]', M + '-20270101', 'us.anthropic.' + M + '-20270101-v1:0', M + '@20270101', 'arn:aws:bedrock:us-east-1:1:inference-profile/eu.anthropic.' + M + '-v1:0']) {
    expect([id, at([own(400000, M)], id)]).toEqual([id, 400000])
  }
  expect(at([own(400000, M)], 'claude-opus-5')).toBeNull()
  // no model known: a value of some model cannot be told from none
  expect(windowSetting([own(400000, M), { autoCompactWindow: 200000 }], undefined)).toBeUndefined()
  expect(windowSetting([{ autoCompactWindow: 200000 }, own(400000, M)], undefined)).toBe(200000)
})

test('WIN-06: a model that could not be read with the thresholds: they are read again once it can be', async ($, on) => {
  const w = new World().install(on)
  w.model = undefined
  w.breakdown = { rawMaxTokens: 200000, autocompactSource: 'model-default', autoCompactThreshold: 167000 }
  await w.start($)
  expect(w.rowsOf('config_effective').map(r => r.window)).toEqual([200000])
  w.model = 'claude-test-model'
  w.breakdown = { rawMaxTokens: 1000000, autocompactSource: 'model-default', autoCompactThreshold: 967000 }
  await w.userTurn($)
  await w.turnEnd($)
  expect(w.rowsOf('config_effective').map(r => r.window)).toEqual([200000, 1000000])
  const n = breakdowns(w)
  await w.userTurn($)
  await w.turnEnd($)
  expect(breakdowns(w)).toBe(n)
})

test('WIN-07: a read of the thresholds that a newer one overtook is neither logged nor used', async ($, on) => {
  const w = new World().install(on)
  let release = (): void => {}
  const held = new Promise<void>(r => { release = r })
  let calls = 0
  w.atBreakdown = () => (++calls === 2 ? held : Promise.resolve())
  w.breakdown = { rawMaxTokens: 1000000, autocompactSource: 'model-default', autoCompactThreshold: 967000 }
  await w.start($)
  await raiseCompact($, { trigger: 'auto' })
  await w.turnStart($)
  const waiting = w.tool($)
  await w.settle()
  await raiseCompact($, { trigger: 'auto' })
  await w.tool($)
  expect([calls, w.rowsOf('config_effective').map(r => r.window)]).toEqual([3, [1000000]])
  // the second read answers only now, with a window of its own
  w.breakdown = { rawMaxTokens: 200000, autocompactSource: 'model-default', autoCompactThreshold: 167000 }
  release()
  await waiting
  expect([calls, w.rowsOf('config_effective').map(r => r.window), w.rowsOf('trigger_disabled_small_window').length]).toEqual([3, [1000000], 0])
})

test('WIN-10: thresholds overtaken while they are logged: the rows stay in order, and the caller that waited goes by the new ones', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  w.policy = { autoCompactWindow: 400000 }
  await w.turnStart($)
  let release = (): void => {}
  const held = new Promise<void>(r => { release = r })
  let holds = 0
  w.atHelper = async (sub, args) => {
    if (sub === 'log' && args.some(a => a.includes('"config_effective"') && a.includes('"window":400000'))) {
      holds++
      await held
    }
  }
  w.tokens = 320000
  const first = w.tool($)
  await w.settle()
  expect(holds).toBe(1)
  w.policy = {}
  await raiseCompact($, { trigger: 'auto' })
  w.tokens = 320000
  const second = w.tool($)
  await w.settle()
  release()
  expect([(await first).context, (await second).context]).toEqual([undefined, undefined])
  await w.settle()
  expect(w.rowsOf('config_effective').map(r => r.window)).toEqual([1000000, 400000, 1000000])
})

test('WIN-11: a value the check at the turn start has read is used when the refresh cannot read it, and is no change at the next check', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  const fails: [() => void, (x: boolean) => void, number][] = [
    [() => { w.policy = { autoCompactWindow: 400000 } }, x => { w.settingsThrow = x }, 400000],
    [() => { w.model = 'claude-other-model'; w.policy = own(500000, 'claude-other-model') }, x => { w.model = x ? undefined : 'claude-other-model' }, 500000],
    [() => { w.policy = {}; w.window = 800000 }, x => { w.usageThrow = x }, 800000],
  ]
  for (const [change, fail, window] of fails) {
    change()
    await w.turnStart($)
    fail(true)
    await w.tool($)
    expect(w.rowsOf('config_effective').at(-1)?.window).toBe(window)
    fail(false)
    const n = breakdowns(w)
    await w.turnEnd($)
    await w.turnStart($)
    await w.turnEnd($)
    expect(breakdowns(w)).toBe(n)
  }
})

// `compacted.ms` has one definition on every path: from the dispatch record written
// (or reused) to the compaction's answer, as on the mod-hook path.
test('A dispatch write that takes 250 ms is not in compacted.ms, on the mod-self path as on the mod-hook path', { options: { precompact_turn: 'false' } }, async ($, on) => {
  const w = new World().install(on)
  w.atHelper = async (sub) => {
    if (sub === 'dispatch') await w.clock.set(w.clock.now() + 250)
  }
  await w.start($)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  await raiseCompact($, { trigger: 'manual' })
  const rows = w.rowsOf('compacted')
  expect(rows.length).toBe(2)
  expect(rows.map(r => r.ms)).toEqual([0, 0])
})

// AT-ID-04: after a compaction the
// plugin did not start (native auto, manual, or a future idle trigger) it submits nothing on its own;
// only a nudge-driven cycle sets resumeAfter. A background result can still open a turn of its own.
test('AT-ID-04: after a native auto, manual or idle compaction the plugin submits nothing and logs no continue', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await w.userTurn($)
  await w.turnEnd($)
  for (const trigger of ['auto', 'manual', 'idle']) {
    await raiseCompact($, { trigger })
    await w.advance(60000)
  }
  expect(w.compacts.length).toBe(3)
  expect(w.submits.length).toBe(0)
  expect(w.rowsOf('continue').length).toBe(0)
})
