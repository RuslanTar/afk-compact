// U tests through the kit: the resume block of the plugin's own compaction (`$.session.compact`,
// boundary.ts) when a turn starts before that block is built. Claude Code skips our own
// session.compact hook for that call, so the after-step runs only once the call resolved, and it
// takes a few helper calls (save-copy, sweep, measure). A queued background job's notification can
// start its turn and ask prompt.context, once per conversation, inside that time: a bench pilot on
// 0.1.11 lost the block so in 3 of the 4 cuts whose first prompt after the boundary was a task
// notification (prompt.context settled with no block 23 ms after the compaction, the block was
// armed 0.7 s later, and the turn end after next logged resume_undelivered). Each test marked
// "failed on 0.1.18" failed on v0.1.18.
import { expect, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'
import { continueLine } from '../../hooks/lib/cont'
import { SID_A, SID_B, World, bare } from './harness.test'

const OPTS = { options: { precompact_turn: 'false' } }
/** No continue takes the block: these cases follow it to another prompt. */
const NO_CONT = { options: { precompact_turn: 'false', max_auto_continues_per_hour: 0 } }
/** The plugin's own idle compaction (idle-compact.test.ts): native idle vetoed, the 54-min timer. */
const IDLE_ON = { options: { idle_handoff_turn: 'true', precompact_turn: 'false', idle_digest: 'submit' } }
/** How long a prompt.context call waits for the block (resume.ts OWED_WAIT_MS). */
const WAIT_MS = 7000
const MIN = 60000

type Ctx = { blocks: readonly { name: string; text: string }[] }
const blockOf = (w: World, ctx: Ctx): string | undefined => ctx.blocks.find(b => b.name === `${w.name}-resume`)?.text
/** What the plugin put beside the last prompt that reached the bottom. */
const ctxOf = (w: World): string => (w.submitContexts[w.submitContexts.length - 1] ?? []).join('\n')
const head = (w: World): string => `The ${w.name} plugin adds this after compaction`
/** A background task's notification, as Claude Code words it (its `<task-id>` names the task). */
const notif = (id: string): string =>
  `<task-notification>\n<task-id>${id}</task-id>\n<status>completed</status>\n<summary>Background command "job" completed</summary>\n</task-notification>`
const outcomes = (w: World, nonce: string): unknown[] => w.rowsOf('mod_outcome').filter(r => r.nonce === nonce).map(r => r.resume)
const nonceOf = (w: World): string => w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''

/** Holds the next compaction's after-step inside its save-copy call until `release`. */
function holdAfterStep(w: World): { held: () => boolean; release: () => void } {
  let release: (() => void) | undefined
  let held = false
  w.atHelper = async sub => {
    if (sub !== 'save-copy' || held) return
    held = true
    await new Promise<void>(r => { release = r })
  }
  return { held: () => held, release: () => release?.() }
}

/** A clean turn end at 410K: the plugin's own compaction 2 s later, its after-step held in save-copy. */
async function ownCompaction($: Engine, w: World): Promise<{ release: () => void; nonce: string }> {
  const h = holdAfterStep(w)
  await w.turnStart($)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  expect(w.compacts.length).toBe(1)
  expect(h.held()).toBe(true)
  w.tokens = 60000
  return { release: h.release, nonce: nonceOf(w) }
}

/** `$.prompt.context` asked now; `answered()` says whether it has answered yet. */
function askContext($: Engine): { answer: Promise<Ctx>; answered: () => boolean } {
  let done = false
  const answer = $.prompt.context({ blocks: [] }).then(r => {
    done = true
    return r
  })
  return { answer, answered: () => done }
}

for (const [label, kind, text] of [
  ['a task notification', 'task-notification', notif('b1')],
  ['a person\'s typed prompt', 'composer', 'stop, use the staging database instead'],
] as const) {
  test(`RR-01: own compaction, ${label} starts its turn before the after-step ends: its prompt.context waits and carries the block, delivered once, never undelivered (failed on 0.1.18)`, OPTS, async ($, on) => {
    const w = new World().install(on)
    await w.start($)
    const { release, nonce } = await ownCompaction($, w)
    await w.userTurn($, text, kind)
    const ctx = askContext($)
    await w.settle()
    expect(ctx.answered()).toBe(false)
    release()
    await w.settle()
    const block = blockOf(w, await ctx.answer) ?? ''
    expect(block.startsWith(head(w))).toBe(true)
    expect(block).toContain(SID_A)
    expect(w.claims.get(nonce)).toBe('prompt.context')
    expect(outcomes(w, nonce)).toEqual(['delivered:prompt.context'])
    await w.turnEnd($)
    await w.userTurn($, 'next step please')
    expect(ctxOf(w)).not.toContain(SID_A)
    await w.turnEnd($)
    expect(w.rowsOf('resume_undelivered')).toEqual([])
    expect(outcomes(w, nonce)).toEqual(['delivered:prompt.context'])
  })
}

test('RR-02: the plugin\'s own idle compaction, a background job\'s result first: that turn gets the block, with the task its notification ended shown ended (failed on 0.1.18)', IDLE_ON, async ($, on) => {
  const w = new World().install(on)
  w.policy = { idleCompaction: false }
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
  w.measureBlock = 'Git: main @ 3f9c2e1, 0 modified, 0 untracked\nIn flight (sidecar 2026-10-21 14:00 +0300):\n' +
    '  ta · shell · running\n  tb · shell · running\nEvidence: none'
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await w.turnEnd($)
  const h = holdAfterStep(w)
  await w.advance(54 * MIN)
  expect(h.held()).toBe(true)
  expect(w.callsOf('dispatch')[0]?.args.includes('--idle=true')).toBe(true)
  const nonce = nonceOf(w)
  await w.userTurn($, notif('ta'), 'task-notification')
  const ctx = askContext($)
  await w.settle()
  h.release()
  await w.settle()
  const block = blockOf(w, await ctx.answer) ?? ''
  expect(block).toContain(SID_A)
  expect(block).toContain('  ta · shell · ended\n  tb · shell · running\n')
  expect(outcomes(w, nonce)).toEqual(['delivered:prompt.context'])
  await w.turnEnd($)
  await w.userTurn($, 'back')
  await w.turnEnd($)
  expect(w.rowsOf('resume_undelivered')).toEqual([])
})

for (const midClaim of [false, true]) {
  test(`RR-03: a nudged cycle, a notification's prompt.context asked before its turn starts${midClaim ? ', the continue sent while that call\'s claim is in flight' : ''}: the block goes to that call, the continue goes without it, one outcome row (failed on 0.1.18)`, async ($, on) => {
    const w = new World().install(on)
    await w.start($)
    const h = holdAfterStep(w)
    let claimGo: (() => void) | undefined
    if (midClaim) {
      const below = w.atHelper
      w.atHelper = async (sub, args) => {
        if (sub === 'claim' && args.includes('prompt.context') && claimGo === undefined) await new Promise<void>(r => { claimGo = r })
        else await below?.(sub, args)
      }
    }
    await w.userTurn($)
    w.tokens = 610000
    await w.tool($)
    await w.turnEnd($, 'Checkpoint: clean · Step 1: run the tests')
    await w.advance(500)
    expect(h.held()).toBe(true)
    w.tokens = 60000
    const nonce = nonceOf(w)
    await $.prompt.submit({ text: notif('b1'), origin: { kind: 'task-notification' } } as never)
    const ctx = askContext($)
    await w.settle()
    h.release()
    await w.settle()
    const conts = (): string[] => w.submits.filter(t => t.includes(continueLine(w.name)))
    if (midClaim) {
      // The call holds the block while its claim runs: the continue went out meanwhile, without it.
      expect(claimGo).toBeDefined()
      expect(ctx.answered()).toBe(false)
      expect(conts().map(bare)).toEqual([continueLine(w.name)])
      claimGo?.()
      await w.settle()
    }
    expect(blockOf(w, await ctx.answer) ?? '').toContain(SID_A)
    expect(conts().map(bare)).toEqual([continueLine(w.name)])
    expect(w.rowsOf('continue').map(r => r.result)).toEqual(['submitted'])
    expect(w.claims.get(nonce)).toBe('prompt.context')
    expect(outcomes(w, nonce)).toEqual(['delivered:prompt.context'])
    // A row written after the continue went out says so.
    if (midClaim) expect(w.rowsOf('mod_outcome').find(r => r.nonce === nonce)?.continued).toBe(true)
  })
}

test(`RR-04: an after-step still running ${WAIT_MS} ms after a prompt.context call: the call answers without the block, and the next main prompt carries it beside it, once (failed on 0.1.18)`, OPTS, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  const { release, nonce } = await ownCompaction($, w)
  await w.userTurn($, notif('b1'), 'task-notification')
  const ctx = askContext($)
  await w.advance(WAIT_MS - 1)
  expect(ctx.answered()).toBe(false)
  await w.advance(1)
  expect(ctx.answered()).toBe(true)
  expect(blockOf(w, await ctx.answer)).toBeUndefined()
  release()
  await w.settle()
  expect(w.claims.get(nonce)).toBeUndefined()
  await w.turnEnd($)
  await w.userTurn($, 'back')
  const beside = ctxOf(w)
  expect(beside.startsWith(head(w))).toBe(true)
  expect(beside).toContain(SID_A)
  expect(w.claims.get(nonce)).toBe('prompt.submit')
  expect(outcomes(w, nonce)).toEqual(['delivered:prompt.submit'])
  await w.turnEnd($)
  await w.userTurn($, 'and again')
  expect(ctxOf(w)).toBe('')
  await w.turnEnd($)
  expect(w.rowsOf('resume_undelivered')).toEqual([])
})

test('RR-05: another loop\'s prompt.context call while the block is being built does not wait; the next main prompt carries the block beside it (failed on 0.1.18)', NO_CONT, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  await $.turn.start({ text: 'work', turnId: 'a1-t1', agentId: 'a1' } as never)
  const { release, nonce } = await ownCompaction($, w)
  const ctx = askContext($)
  await w.settle()
  expect(ctx.answered()).toBe(true)
  expect(blockOf(w, await ctx.answer)).toBeUndefined()
  release()
  await w.settle()
  await $.turn.complete({ answer: 'done', durationMs: 1000, isAborted: false, turnId: 'a1-t1', reason: 'answer', agentId: 'a1' } as never)
  await w.userTurn($, notif('a1'), 'task-notification')
  expect(ctxOf(w)).toContain(SID_A)
  expect(outcomes(w, nonce)).toEqual(['delivered:prompt.submit'])
})

for (const mode of [{ skip: 'nothing to compact' }, 'reject'] as const) {
  test(`RR-06: a compaction ${mode === 'reject' ? 'rejected' : 'skipped'} while a prompt.context call is asked: the call answers with no block and nothing is claimed`, OPTS, async ($, on) => {
    const w = new World().install(on)
    w.compactMode = mode
    // The after-step's place: the row the call's outcome logs, held.
    let release: (() => void) | undefined
    w.atHelper = async (sub, args) => {
      if (release === undefined && sub === 'log' && /"ev":"(?:compacted|compact_rejected)"/.test(args.join(' '))) await new Promise<void>(r => { release = r })
    }
    await w.start($)
    await w.turnStart($)
    w.tokens = 410000
    await w.turnEnd($)
    await w.advance(2000)
    expect(release).toBeDefined()
    w.tokens = 60000
    await w.userTurn($, notif('b1'), 'task-notification')
    const ctx = askContext($)
    await w.settle()
    release?.()
    await w.settle()
    expect(blockOf(w, await ctx.answer)).toBeUndefined()
    expect(w.claims.size).toBe(0)
    expect(w.rowsOf('mod_outcome')).toEqual([])
  })
}

test('RR-07: a /clear while a prompt.context call waits for the block: the call answers with none, and nothing of the old session reaches the new one', OPTS, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  const { release, nonce } = await ownCompaction($, w)
  await w.userTurn($, notif('b1'), 'task-notification')
  const ctx = askContext($)
  await w.settle()
  await $.session.end({ reason: 'clear', sessionId: SID_A, resume: { id: SID_A } } as never)
  w.sid = SID_B
  await w.settle()
  expect(ctx.answered()).toBe(true)
  expect(blockOf(w, await ctx.answer)).toBeUndefined()
  release()
  await w.settle()
  await w.userTurn($, 'a new task')
  expect(ctxOf(w)).not.toContain(SID_A)
  expect(blockOf(w, await $.prompt.context({ blocks: [] }))).toBeUndefined()
  expect(w.claims.get(nonce)).toBeUndefined()
})

test('RR-09: an own compaction whose prompt.context ran out of time, then a second one before any other prompt: the first prompt after the second carries only the second block, the first is settled as replaced (failed on 22fb99a61)', OPTS, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  const r1 = await ownCompaction($, w)
  await w.userTurn($, notif('b1'), 'task-notification')
  const c1 = askContext($)
  await w.advance(WAIT_MS)
  expect(blockOf(w, await c1.answer)).toBeUndefined()
  r1.release()
  await w.settle()
  // That turn ends at 410K: the second own compaction, its after-step held.
  await w.advance(31000)
  const h2 = holdAfterStep(w)
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  expect(w.compacts.length).toBe(2)
  expect(h2.held()).toBe(true)
  w.tokens = 60000
  const n1 = r1.nonce
  const n2 = w.flag(w.callsOf('dispatch')[1], '--nonce') ?? ''
  expect(n2).not.toBe(n1)
  /** Each block names its own save copy. */
  const copy = (n: string): string => `_c1-${n.slice(0, 6)}.md`
  await $.prompt.submit({ text: notif('b2'), origin: { kind: 'task-notification' } } as never)
  const beside = ctxOf(w)
  await w.turnStart($, notif('b2'))
  const ctx = askContext($)
  await w.settle()
  h2.release()
  await w.settle()
  const block = blockOf(w, await ctx.answer) ?? ''
  expect(beside).not.toContain(head(w))
  expect(block).toContain(copy(n2))
  expect(block).not.toContain(copy(n1))
  expect(outcomes(w, n1)).toEqual(['undelivered'])
  expect(outcomes(w, n2)).toEqual(['delivered:prompt.context'])
  await w.turnEnd($)
  await w.userTurn($, 'next step please')
  expect(ctxOf(w)).not.toContain(head(w))
  await w.turnEnd($)
  expect(w.rowsOf('resume_undelivered')).toEqual([])
})

test('RR-09: an own compaction whose prompt.context ran out of time, then a second one Claude Code skipped: the prompt while that one settles still carries the first block, once', OPTS, async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  const r1 = await ownCompaction($, w)
  await w.userTurn($, notif('b1'), 'task-notification')
  const c1 = askContext($)
  await w.advance(WAIT_MS)
  expect(blockOf(w, await c1.answer)).toBeUndefined()
  r1.release()
  await w.settle()
  await w.advance(31000)
  // The second compaction is skipped; the row its outcome logs is held, so it is still owed.
  w.compactMode = { skip: 'nothing to compact' }
  let release: (() => void) | undefined
  w.atHelper = async (sub, args) => {
    if (release === undefined && sub === 'log' && /"ev":"compacted"/.test(args.join(' '))) await new Promise<void>(r => { release = r })
  }
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  expect(release).toBeDefined()
  w.tokens = 60000
  await w.userTurn($, notif('b2'), 'task-notification')
  expect(ctxOf(w)).toContain(`_c1-${r1.nonce.slice(0, 6)}.md`)
  release?.()
  await w.settle()
  expect(outcomes(w, r1.nonce)).toEqual(['delivered:prompt.submit'])
  await w.turnEnd($)
  await w.userTurn($, 'next step please')
  expect(ctxOf(w)).toBe('')
  await w.turnEnd($)
  expect(w.rowsOf('resume_undelivered')).toEqual([])
})

for (const before of [false, true]) {
  test(`RR-08: own compaction, a notification while the after-step writes the block's record${before ? ', another one before it' : ''}: the block shows each task it ended ended (failed on 36e9893d0)`, NO_CONT, async ($, on) => {
    const w = new World().install(on)
    w.measureBlock = 'Git: main @ 3f9c2e1, 0 modified, 0 untracked\nIn flight (sidecar 2026-10-21 14:00 +0300):\n' +
      '  ta · shell · running\n  tb · shell · running\n  tc · shell · running\nEvidence: none'
    await w.start($)
    const { release, nonce } = await ownCompaction($, w)
    // The after-step's record write (resume.ts persistPending), held until `go`.
    let go: (() => void) | undefined
    w.atWrite = async path => {
      if (go === undefined && path.endsWith('/resume-pending.json')) await new Promise<void>(r => { go = r })
    }
    if (before) await $.prompt.submit({ text: notif('tb'), origin: { kind: 'task-notification' } } as never)
    release()
    await w.settle()
    expect(go).toBeDefined()
    await $.prompt.submit({ text: notif('ta'), origin: { kind: 'task-notification' } } as never)
    go?.()
    await w.settle()
    const block = blockOf(w, await $.prompt.context({ blocks: [] })) ?? ''
    expect(block).toContain(SID_A)
    expect(block).toContain(`  ta · shell · ended\n  tb · shell · ${before ? 'ended' : 'running'}\n  tc · shell · running\n`)
    expect(outcomes(w, nonce)).toEqual(['delivered:prompt.context'])
  })
}
