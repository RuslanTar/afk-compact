// U tests through the kit: keep-warm (keepwarm.ts, setting
// `keep_warm_hours`). While the main session is idle and one of its own background jobs is open,
// on the one-hour cache, a hidden fork ping about every 50 minutes keeps the prompt cache warm; the
// idle timer's turn, compaction or check waits, and at the cutoff (or another stop with the cache
// warm) the idle path runs then. Test ids AT-KW-nn. Synthetic values only.
import { expect, test } from 'claude-code/testing'
import type { Engine } from 'claude-code/testing'
import type { On } from 'claude-code'
import type { Deps } from '../../hooks/lib/deps'
import type { Due } from '../../hooks/lib/idle'
import { hasTag } from '../../hooks/lib/assemble'
import { DEFAULTS, parseOptions } from '../../hooks/lib/config'
import { newState } from '../../hooks/lib/deps'
import { IDLE_CACHE_MS, IDLE_LAPSE_FRACTION, cancelIdleTimer, resumeIdle, schedule } from '../../hooks/lib/idle'
import { KEEP_WARM_COLD_SHARE, KEEP_WARM_LATEST_MS, KEEP_WARM_NATIVE_MS, KEEP_WARM_PING_MS, forkOutcome } from '../../hooks/lib/keepwarm'
import { SID_A, SID_B, T0, World } from './harness.test'

const IDLE = hasTag('handoff-turn', 'submit-idle')
const ON = { idle_handoff_turn: 'true', precompact_turn: 'false', keep_warm_hours: 2 }
const NATIVE_OFF: Record<string, unknown> = { idleCompaction: false }
const MIN = 60000
const LIMITS = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
const RUNNING = [{ id: 'sub-1', status: 'running' }]
const WARM = { input_tokens: 11, output_tokens: 4, cache_read_input_tokens: 228161, cache_creation_input_tokens: 9 }
const KEY = `idle_due:${SID_A}`
const COLD = { input_tokens: 11, output_tokens: 4, cache_read_input_tokens: 0, cache_creation_input_tokens: 228170 }

type Answer = { isAnswered: boolean; reason?: string; text?: string; usage?: unknown; status?: number; error?: string }

/** Every `$.model.fork`, with the clock minute it came at (since `t0`), answered by `answer` (by call order). */
function forks(on: On, w: World, answer: (i: number) => Answer = () => ({ isAnswered: true, text: 'OK', usage: WARM })): { at: number[]; prompts: string[]; t0: number } {
  const out = { at: [] as number[], prompts: [] as string[], t0: 0 }
  on('model.fork', (_$, e) => {
    out.at.push(Math.round((w.clock.now() - out.t0) / MIN))
    out.prompts.push(e.prompt)
    return { value: answer(out.at.length - 1) } as never
  })
  return out
}

function world(on: On, policy: Record<string, unknown> = NATIVE_OFF): World {
  const w = new World().install(on)
  w.policy = policy
  w.rateLimits = LIMITS
  w.agents = RUNNING
  return w
}

/** A person's turn that ends at 260K; returns the clock at its end. */
async function humanTurn($: Engine, w: World, tokens = 260000): Promise<number> {
  await w.userTurn($)
  w.tokens = tokens
  await w.turnEnd($)
  return w.clock.now()
}

/** Moves the clock minute by minute to `minutes` after `t0` (each tick of the plugin's timers runs). */
async function until(w: World, t0: number, minutes: number): Promise<void> {
  while (w.clock.now() + MIN <= t0 + minutes * MIN) await w.advance(MIN)
  const rest = t0 + minutes * MIN - w.clock.now()
  if (rest > 0) await w.advance(rest)
}

const pings = (w: World) => w.rowsOf('keep_warm_ping').map(r => [r.result, r.n])
const stops = (w: World) => w.rowsOf('keep_warm_stop').map(r => [r.why, r.handover, r.pings])
const skips = (w: World) => w.rowsOf('handoff_skipped').filter(r => r.reason === 'idle').map(r => [r.why, r.kind])
const ic = (w: World) => w.rowsOf('idle_compact')
const selfCompacts = (w: World) => w.compacts.filter(c => c.trigger === undefined).length

/** Raise a classic hook event the way the engine does (the Stop's in-flight background tasks). */
async function stopHook($: Engine, e: Record<string, unknown>): Promise<void> {
  await ($ as unknown as { classic: Record<string, (e: unknown) => Promise<unknown>> }).classic['Stop']?.({ stop_hook_active: false, session_id: SID_A, ...e })
}

// ---- The setting

test('AT-KW-01 options: keep_warm_hours default 6; 0 is off; fractions as given; clamped to 0..24 with config_clamped', () => {
  expect(DEFAULTS.keep_warm_hours).toBe(6)
  expect(parseOptions({}).keep_warm_hours).toBe(6)
  expect(parseOptions({ keep_warm_hours: 0 } as never).keep_warm_hours).toBe(0)
  expect(parseOptions({ keep_warm_hours: '3' } as never).keep_warm_hours).toBe(3)
  // Not floored (review finding 3): 0.5 stays 0.5 (not off), 1.5 stays 1.5, with no clamp note.
  const half = parseOptions({ keep_warm_hours: 0.5 } as never)
  expect([half.keep_warm_hours, half.notes.clamped]).toEqual([0.5, []])
  expect(parseOptions({ keep_warm_hours: '1.5' } as never).keep_warm_hours).toBe(1.5)
  // As Number() reads a string (the helper's /status reads it alike, AT-KW-20): hex 16; a sign before 0x is no number.
  expect(parseOptions({ keep_warm_hours: '0x10' } as never).keep_warm_hours).toBe(16)
  expect(parseOptions({ keep_warm_hours: '-0x2' } as never).keep_warm_hours).toBe(6)
  const hi = parseOptions({ keep_warm_hours: 30 } as never)
  expect([hi.keep_warm_hours, hi.notes.clamped]).toEqual([24, [{ key: 'keep_warm_hours', configured: 30, effective: 24 }]])
  const lo = parseOptions({ keep_warm_hours: -1 } as never)
  expect([lo.keep_warm_hours, lo.notes.clamped]).toEqual([0, [{ key: 'keep_warm_hours', configured: -1, effective: 0 }]])
  expect(parseOptions({ keep_warm_hours: '${user_config.keep_warm_hours}' } as never).keep_warm_hours).toBe(6)
})

test('AT-KW-02 timing: the ping at 50 min (at most 55), never later than the idle path\'s 58-min lapse bound', () => {
  expect(KEEP_WARM_PING_MS).toBe(50 * MIN)
  expect(KEEP_WARM_PING_MS <= 55 * MIN).toBe(true)
  expect(KEEP_WARM_LATEST_MS).toBe(IDLE_LAPSE_FRACTION * IDLE_CACHE_MS)
  expect(KEEP_WARM_LATEST_MS).toBe(58 * MIN)
})

test('AT-KW-02 forkOutcome: warm at a cache read share of the prefix at or above the cold share; fork-miss below (the fork did not read the main prefix); no-text classes', () => {
  expect(KEEP_WARM_COLD_SHARE).toBe(0.5)
  expect(forkOutcome({ isAnswered: true, text: 'OK', usage: WARM })).toEqual({ result: 'warm', read: 228161, created: 9 })
  expect(forkOutcome({ isAnswered: true, text: 'OK', usage: COLD })).toEqual({ result: 'fork-miss', read: 0, created: 228170 })
  expect(forkOutcome({ isAnswered: false, reason: 'empty-reply', usage: WARM }).result).toBe('warm')
  expect(forkOutcome({ isAnswered: false, reason: 'nothing-to-fork' }).result).toBe('nothing-to-fork')
  expect(forkOutcome({ isAnswered: false, reason: 'api-error', status: 529, error: 'overloaded', usage: WARM })).toEqual({ result: 'api-error', read: 228161, created: 9, status: 529 })
  expect(forkOutcome({ isAnswered: false, reason: 'aborted', usage: WARM }).result).toBe('aborted')
  expect(forkOutcome(undefined).result).toBe('error')
  expect(forkOutcome({ isAnswered: true, text: 'OK' }).result).toBe('fork-miss')
})

// ---- Warming and the hand-over at the cutoff

test('AT-KW-03: vetoed, an agent running: pings at 50 and 100 min, the 54-min compaction waits (keep-warm), at the cutoff (2 h) it runs while warm', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 49)
  expect(f.at).toEqual([])
  await until(w, t0, 54)
  expect(f.at).toEqual([50])
  expect(f.prompts[0]).toBe('Reply with the single word OK.')
  expect(skips(w)).toEqual([['keep-warm', 'compact']])
  expect([ic(w).length, selfCompacts(w)]).toEqual([0, 0])
  expect(w.rowsOf('keep_warm_start').map(r => [r.jobs, r.gap_s, r.hours, r.windows])).toEqual([[1, 3000, 2, 2]])
  await until(w, t0, 149)
  expect(f.at).toEqual([50, 100])
  expect(pings(w)).toEqual([['warm', 1], ['warm', 2]])
  expect(w.rowsOf('keep_warm_ping').map(r => [r.cache_read, r.cache_creation, r.since_s, r.gap_s])).toEqual([[228161, 9, 3000, 3000], [228161, 9, 3000, 6000]])
  expect(selfCompacts(w)).toBe(0)
  await until(w, t0, 150)
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  expect(f.at).toEqual([50, 100])
  expect(ic(w).map(r => [r.at, r.gap_s, r.agents, r.late_s])).toEqual([['timer', 9000, 1, 0]])
  expect(selfCompacts(w)).toBe(1)
  expect([w.submits.length, w.rowsOf('continue').length]).toEqual([0, 0])
  // Nothing more in this gap.
  await until(w, t0, 300)
  expect([f.at.length, selfCompacts(w), stops(w).length]).toEqual([2, 1, 1])
})

test('AT-KW-04: native on, an agent running: the 55.5-min check waits; at the cutoff it compacts at the check while warm (agents 1)', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 57)
  expect(skips(w)).toEqual([['keep-warm', 'check']])
  expect(selfCompacts(w)).toBe(0)
  await until(w, t0, 150)
  expect(f.at).toEqual([50, 100])
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  expect(ic(w).map(r => [r.at, r.gap_s, r.agents])).toEqual([['check', 9000, 1]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-05: automatic compaction off, an agent running: the 49-min handoff turn waits; at the cutoff the turn runs (or no-asset), and its end starts no new warming', { options: ON }, async ($, on) => {
  const w = world(on, { autoCompactEnabled: false })
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 50)
  expect(skips(w)).toEqual([['keep-warm', 'turn']])
  expect(w.submits.length).toBe(0)
  await until(w, t0, 150)
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  if (IDLE) {
    expect(w.submits.length).toBe(1)
    // The handoff turn the hand-over submitted runs and ends: no new gap warms after it.
    await w.turnStart($, w.submits[0])
    await w.turnEnd($)
    await until(w, t0, 300)
    expect(f.at).toEqual([50, 100])
  } else expect(skips(w)).toEqual([['keep-warm', 'turn'], ['no-asset', 'turn']])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-06: a background shell from the main Stop counts as a job; a Monitor or an ended task does not', { options: ON }, async ($, on) => {
  const w = world(on)
  w.agents = []
  const f = forks(on, w)
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, {
    background_tasks: [
      { id: 'bsh1', type: 'shell', status: 'running', description: 'x' }, { id: 'm1', type: 'monitor', status: 'running', description: 'x' },
      { id: 'bsh0', type: 'shell', status: 'completed', description: 'x' }, { id: 'cr1', type: 'cron', status: 'running', description: 'x' },
    ],
  })
  await w.turnEnd($)
  f.t0 = w.clock.now()
  await until(w, f.t0, 51)
  expect(f.at).toEqual([50])
  expect(w.rowsOf('keep_warm_start').map(r => r.jobs)).toEqual([1])
})

// ---- Never warming

for (const c of [
  { name: 'no background job open (plain user absence)', why: 'no-jobs', set: (w: World) => { w.agents = [] } },
  { name: 'only a Monitor in the Stop list', why: 'no-jobs', set: (w: World) => { w.agents = [] }, stop: [{ id: 'm1', type: 'monitor', status: 'running' }] },
  { name: 'the five-minute cache: no plan window', why: 'ttl-5m', set: (w: World) => { w.rateLimits = [] } },
  { name: 'the five-minute cache: promptCacheTtl 5m', why: 'ttl-5m', set: (w: World) => { w.policy = { ...NATIVE_OFF, promptCacheTtl: '5m' } } },
  { name: 'the five-minute cache: CLAUDE_CODE_PROMPT_CACHE_TTL=5m', why: 'ttl-5m', set: (w: World) => { w.env = { CLAUDE_CODE_PROMPT_CACHE_TTL: '5m' } } },
  { name: 'a usage window at 92%', why: 'near-limit', set: (w: World) => { w.rateLimits = [{ kind: 'five_hour', percentUsed: 92 }, { kind: 'seven_day', percentUsed: 30 }] } },
]) {
  test(`AT-KW-07: ${c.name}: no fork, no start or ping row, one refused stop row (0.1.11: ${c.why}); the idle path runs as before`, { options: ON }, async ($, on) => {
    const w = world(on)
    c.set(w)
    const f = forks(on, w)
    await w.start($)
    await w.userTurn($)
    w.tokens = 260000
    if (c.stop) await stopHook($, { background_tasks: c.stop })
    await w.turnEnd($)
    f.t0 = w.clock.now()
    await until(w, f.t0, 45)
    await w.measure($)
    await until(w, f.t0, 120)
    expect(f.at).toEqual([])
    expect([w.rowsOf('keep_warm_start').length, w.rowsOf('keep_warm_ping').length]).toEqual([0, 0])
    expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.pings, r.handover, r.refused])).toEqual([[c.why, 0, false, true]])
    expect(skips(w).filter(s => s[0] === 'keep-warm')).toEqual([])
  })
}

test('AT-KW-07: keep_warm_hours 0: no fork with an agent running; the idle compaction runs at 54 min as before', { options: { ...ON, keep_warm_hours: 0 } }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 55)
  expect(f.at).toEqual([])
  expect(ic(w).map(r => r.at)).toEqual(['timer'])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-08: the explicit one-hour TTL with no usage windows readable: it warms (the limit guard is skipped)', { options: ON }, async ($, on) => {
  const w = world(on)
  w.rateLimits = []
  w.env = { CLAUDE_CODE_PROMPT_CACHE_TTL: '1h' }
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 101)
  expect(f.at).toEqual([50, 100])
  // No usage window read: the start row says so (the near-limit guard is skipped).
  expect(w.rowsOf('keep_warm_start').map(r => r.windows)).toEqual([0])
})

// ---- Stop rules

test('AT-KW-09: a main turn starts: warming stops (turn), the deferred compaction is dropped, no ping after; the next gap warms again', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 70)
  await w.userTurn($, 'Agent sub-1 finished.', 'task-notification')
  expect(stops(w)).toEqual([['turn', false, 1]])
  await w.turnEnd($)
  const t1 = w.clock.now()
  await until(w, t1, 49)
  expect(f.at).toEqual([50])
  expect(selfCompacts(w)).toBe(0)
  await until(w, t1, 51)
  expect(f.at).toEqual([50, 120])
})

test('AT-KW-10: no background job open at a ping (the agent ended, no result turn yet): stop no-jobs, the compaction runs at once while warm', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.agents = [{ id: 'sub-1', status: 'completed' }]
  await until(w, t0, 100)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['no-jobs', true, 1]])
  expect(ic(w).map(r => [r.at, r.gap_s, r.agents])).toEqual([['timer', 6000, 0]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-11: a usage window reaches 90% between pings: stop near-limit, the deferred compaction gets its own near-limit skip', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 90 }, { kind: 'seven_day', percentUsed: 30 }]
  await until(w, t0, 95)
  await w.measure($)
  await until(w, t0, 100)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['near-limit', true, 1]])
  expect(skips(w)).toEqual([['keep-warm', 'compact'], ['near-limit', 'compact']])
  expect(selfCompacts(w)).toBe(0)
})

test('D76-07: the near-limit stop row and the handed-back compaction\'s near-limit skip both name the windows read, kind:percent in the reported order; other stop and skip rows have none', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.rateLimits = [{ kind: 'seven_day', percentUsed: 92.7 }, { kind: 'five_hour', percentUsed: 30 }]
  await until(w, t0, 95)
  await w.measure($)
  await until(w, t0, 100)
  expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.windows])).toEqual([['near-limit', ['seven_day:92', 'five_hour:30']]])
  const rows = w.rowsOf('handoff_skipped').filter(r => r.reason === 'idle')
  expect(rows.map(r => [r.why, 'windows' in r ? r.windows : 'none'])).toEqual([['keep-warm', 'none'], ['near-limit', ['seven_day:92', 'five_hour:30']]])
})

test('AT-KW-12: the cache switched to five minutes between pings: stop ttl-5m with the hand-over', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.policy = { ...NATIVE_OFF, promptCacheTtl: '5m' }
  await until(w, t0, 100)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['ttl-5m', true, 1]])
  expect(skips(w)).toEqual([['keep-warm', 'compact'], ['ttl-5m', 'compact']])
})

// Item 4 of 0.1.7 (probes on 2.1.319: after a fork-miss the next main request missed too, 17 of 17):
// a fork-miss means the main cache is cold, so nothing is handed back and the idle path does not
// compact or run its turn on it (`fork-miss` skip) until the next main request.
test('AT-KW-13: a later ping misses the main prefix (cache read near zero): stop fork-miss with no hand-over; the main cache is cold, so the held compaction is dropped', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, i => ({ isAnswered: true, text: 'OK', usage: i === 0 ? WARM : COLD }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 150)
  expect(f.at).toEqual([50, 100])
  expect(pings(w)).toEqual([['warm', 1], ['fork-miss', 1]])
  expect(w.rowsOf('keep_warm_ping')[1]?.cache_read).toBe(0)
  expect(stops(w)).toEqual([['fork-miss', false, 1]])
  expect(skips(w)).toEqual([['keep-warm', 'compact']])
  expect([ic(w).length, selfCompacts(w)]).toEqual([0, 0])
})

test('AT-KW-13 (REV2-C): the first ping misses the main prefix: nothing held yet; the idle timer\'s compaction at 54 skips fork-miss (the cache is cold)', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, () => ({ isAnswered: true, text: 'OK', usage: COLD }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 120)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['fork-miss', false, 0]])
  expect(skips(w)).toEqual([['fork-miss', 'compact']])
  expect([ic(w).length, selfCompacts(w)]).toEqual([0, 0])
})

test('AT-KW-14: nothing-to-fork while a request is out (a compaction starting beside the ping) is tried again at no cost once it ended; the next ping counts from the one that warmed', { options: ON, timeoutMs: 30_000 }, async ($, on) => {
  const w = world(on)
  let release: () => void = () => undefined
  const f = forks(on, w, i => {
    if (i > 0) return { isAnswered: true, text: 'OK', usage: WARM }
    w.compactMode = { skip: 'nothing to compact' }
    w.compactGate = new Promise<void>(r => { release = r })
    void $.session.compact({ trigger: 'auto', messages: [{ role: 'user', text: 'hello', toolUses: [] }] } as never)
    return { isAnswered: false, reason: 'nothing-to-fork' }
  })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 52.5)
  expect(f.at).toEqual([50])
  release()
  await w.settle()
  await until(w, t0, 103)
  expect(f.at).toEqual([50, 53, 103])
  expect(pings(w)).toEqual([['nothing-to-fork', 0], ['warm', 1], ['warm', 2]])
  expect(stops(w)).toEqual([])
})

const OVERLOADED: Answer = { isAnswered: false, reason: 'api-error', status: 529, error: 'overloaded', usage: { input_tokens: 0, output_tokens: 0, cache_read_input_tokens: 0, cache_creation_input_tokens: 0 } }

test('AT-KW-15 (the held record\'s deadline): retries never pass the held compaction\'s 58-min lapse bound: after the one at 58, stop deadline with the hand-over, the compaction runs then', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, () => OVERLOADED)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 70)
  expect(f.at).toEqual([50, 51, 52, 53, 54, 55, 56, 57, 58])
  expect(w.rowsOf('keep_warm_ping').map(r => r.status)).toEqual(Array(9).fill(529))
  expect(stops(w)).toEqual([['deadline', true, 0]])
  expect(ic(w).map(r => [r.at, r.gap_s])).toEqual([['timer', 3480]])
  expect(selfCompacts(w)).toBe(1)
  await until(w, t0, 200)
  expect(f.at.length).toBe(9)
})

test('AT-KW-15: the held handoff turn\'s deadline is its 55.5-min bound: after the retry at 55, stop deadline with the hand-over, the turn runs then', { options: ON }, async ($, on) => {
  const w = world(on, { autoCompactEnabled: false })
  const f = forks(on, w, () => OVERLOADED)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 70)
  expect(f.at).toEqual([50, 51, 52, 53, 54, 55])
  expect(stops(w)).toEqual([['deadline', true, 0]])
  if (IDLE) expect(w.submits.length).toBe(1)
  else expect(skips(w)).toEqual([['keep-warm', 'turn'], ['no-asset', 'turn']])
})

test('AT-KW-16: the session ends while warming: stop session-end, no ping after', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  await $.session.end({ sessionId: SID_A, reason: 'prompt_input_exit' } as never)
  await w.settle()
  expect(stops(w)).toEqual([['session-end', false, 1]])
  await until(w, t0, 200)
  expect(f.at).toEqual([50])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-17: Claude Code compacted the session during the gap: warming stops (compacted), no hand-over', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  await $.session.compact({ trigger: 'auto', messages: [{ role: 'user', text: 'hello', toolUses: [] }] } as never)
  await w.settle()
  await until(w, t0, 101)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['compacted', false, 1]])
})

// ---- Review fixes (fix round 1)

test('AT-KW-18 (finding 1): a realistic Stop lists the running subagent; it ends with no result turn: stop no-jobs at the next ping, the compaction runs while warm', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, { background_tasks: [{ id: 'sub-1', type: 'subagent', status: 'running', description: 'x', agent_type: 'general-purpose' }] })
  await w.turnEnd($)
  f.t0 = w.clock.now()
  await until(w, f.t0, 60)
  w.agents = [{ id: 'sub-1', status: 'completed' }]
  await until(w, f.t0, 160)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['no-jobs', true, 1]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-18: a task a notification reported ended does not count, though the next Stop still lists it running', { options: ON }, async ($, on) => {
  const w = world(on)
  w.agents = []
  const f = forks(on, w)
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  const shell = [{ id: 'bsh1', type: 'shell', status: 'running', description: 'x' }]
  await stopHook($, { background_tasks: shell })
  await w.turnEnd($)
  const t0 = w.clock.now()
  f.t0 = t0
  await until(w, t0, 60)
  expect(f.at).toEqual([50])
  await w.userTurn($, '<task-notification><task-id>bsh1</task-id><status>completed</status><summary>done</summary></task-notification>', 'task-notification')
  await stopHook($, { background_tasks: shell })
  await w.turnEnd($)
  const t1 = w.clock.now()
  await until(w, t1, 120)
  expect(f.at).toEqual([50])
  expect(w.rowsOf('keep_warm_start').length).toBe(1)
})

test('AT-KW-19 (finding 2): while warming the store holds the idle record (due at the next ping, anchored at the last warm one), so a reload can adopt it; a turn start clears it', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  const at60 = w.storeGet(KEY) as Record<string, unknown>
  expect([at60.cancelled, at60.kind, at60.due, at60.warm, at60.anchor, at60.held]).toEqual([undefined, 'compact', t0 + 100 * MIN, t0 + 50 * MIN, t0 + 50 * MIN, { start: t0, pings: 1 }])
  await until(w, t0, 110)
  const at110 = w.storeGet(KEY) as Record<string, unknown>
  expect([at110.due, at110.warm, at110.held]).toEqual([t0 + 150 * MIN, t0 + 100 * MIN, { start: t0, pings: 2 }])
  await w.userTurn($, 'Agent sub-1 finished.', 'task-notification')
  expect((w.storeGet(KEY) as Record<string, unknown>).cancelled).toBe(true)
  expect(stops(w)).toEqual([['turn', false, 2]])
})

test('AT-KW-19: a load that adopts a held record (a reload while warming): one keep_warm_stop reload row, then the compaction at its due while warm', { options: ON }, async ($, on) => {
  const probe = new World()
  const store = {
    [KEY]: {
      kind: 'compact', due: T0 + 40 * MIN, sid: SID_A, end: T0 - 60 * MIN, anchor: T0 - 10 * MIN, warm: T0 - 10 * MIN, load: 'old', tokens: 260000, ttl: '1h', pct: 30,
      cc: probe.version.version, model: probe.model, answer: true, published: false, episode: { since: T0 - 60 * MIN, done: false }, held: { start: T0 - 60 * MIN, pings: 1 },
    },
  }
  const w = new World().install(on, store)
  w.policy = NATIVE_OFF
  w.rateLimits = LIMITS
  w.agents = RUNNING
  w.tokens = 260000
  const f = forks(on, w)
  await w.start($)
  expect(stops(w)).toEqual([['reload', true, 1]])
  expect(w.rowsOf('keep_warm_stop')[0]?.gap_s).toBe(3600)
  expect((w.storeGet(KEY) as Record<string, unknown>).held).toBe(undefined)
  await w.advance(39 * MIN)
  expect(selfCompacts(w)).toBe(0)
  await w.advance(2 * MIN)
  expect(ic(w).map(r => [r.at, r.agents, r.adopted])).toEqual([['timer', 1, true]])
  expect(selfCompacts(w)).toBe(1)
  expect(f.at).toEqual([])
})

test('AT-KW-19: SessionEnd other while warming: stop session-end with the record kept for the next process (no held mark, due at the next ping)', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  await $.session.end({ sessionId: SID_A, reason: 'other' } as never)
  await w.settle()
  expect(stops(w)).toEqual([['session-end', true, 1]])
  const v = w.storeGet(KEY) as Record<string, unknown>
  expect([v.cancelled, v.due, v.warm, v.held]).toEqual([undefined, t0 + 100 * MIN, t0 + 50 * MIN, undefined])
  await until(w, t0, 200)
  expect(f.at).toEqual([50])
})

test('AT-KW-21 (finding 4): the main model changed since the gap began (/model sends no request): stop prefix-changed before forking; the idle path\'s G3a skips the compaction', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.model = 'claude-other-model'
  await until(w, t0, 101)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['prefix-changed', true, 1]])
  expect(skips(w)).toEqual([['keep-warm', 'compact'], ['prefix-changed', 'compact']])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-21: the Claude Code version changed since the gap began: stop prefix-changed, no fork', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.version = { version: '2.1.399' }
  await until(w, t0, 101)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['prefix-changed', true, 1]])
})

test('AT-KW-22 (finding 3): keep_warm_hours 0.5: the cutoff comes before the first ping, so the gap never warms; the idle compaction runs at 54 min', { options: { ...ON, keep_warm_hours: 0.5 } }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 56)
  expect(f.at).toEqual([])
  expect(w.rowsOf('keep_warm_start').length).toBe(0)
  expect(ic(w).map(r => r.at)).toEqual(['timer'])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-22: keep_warm_hours 1.5: one ping at 50, the cutoff at the next due (100 min), with the hand-over', { options: { ...ON, keep_warm_hours: 1.5 } }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 101)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['cutoff', true, 1]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-23 (M16): a compaction under way at the ping: no fork beside it; once it ran, the gap never warms (no start row; 0.1.11: one refused stop row, compacted)', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 49)
  let release: () => void = () => undefined
  w.compactGate = new Promise<void>(r => { release = r })
  const p = $.session.compact({ trigger: 'auto', messages: [{ role: 'user', text: 'hello', toolUses: [] }] } as never)
  await until(w, t0, 52)
  expect(f.at).toEqual([])
  release()
  await p
  await w.settle()
  await until(w, t0, 60)
  expect(f.at).toEqual([])
  expect(w.rowsOf('keep_warm_start').length).toBe(0)
  expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.pings, r.refused])).toEqual([['compacted', 0, true]])
})

test('AT-KW-24 (M17): a fork the engine refuses (a hook\'s deny): stop error with the hand-over, the compaction runs while warm', { options: ON }, async ($, on) => {
  const w = world(on)
  const at: number[] = []
  let t0 = 0
  on('model.fork', () => {
    at.push(Math.round((w.clock.now() - t0) / MIN))
    if (at.length > 1) throw new Error('denied by a hook')
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 102)
  expect(at).toEqual([50, 100])
  expect(pings(w)).toEqual([['warm', 1], ['error', 1]])
  expect(stops(w)).toEqual([['error', true, 1]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-25 (M20): the session id changed during the gap: stop session-changed, no hand-over, no fork after', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.sid = SID_B
  await until(w, t0, 101)
  expect(stops(w)).toEqual([['session-changed', false, 1]])
  expect((w.storeGet(KEY) as Record<string, unknown>).cancelled).toBe(true)
  await until(w, t0, 160)
  expect(f.at).toEqual([50])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-26 (M26): automatic compaction off and no job open: the 49-min handoff turn runs as before, keep-warm holds nothing (0.1.11: one refused stop row, no-jobs)', { options: ON }, async ($, on) => {
  const w = world(on, { autoCompactEnabled: false })
  w.agents = []
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 51)
  expect(f.at).toEqual([])
  expect(skips(w).filter(s => s[0] === 'keep-warm')).toEqual([])
  expect(w.rowsOf('keep_warm_start').length).toBe(0)
  expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.gap_s, r.refused])).toEqual([['no-jobs', 2940, true]])
  if (IDLE) expect(w.submits.length).toBe(1)
  else expect(skips(w)).toEqual([['no-asset', 'turn']])
})

test('AT-KW-27 (finding 7): a prompt entering that a peer hook drops starts no turn: the ping timer runs again, the ping comes at 50', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 49)
  w.dropIf = () => 'a peer dropped it'
  const r = await $.prompt.submit({ text: 'hello', origin: { kind: 'composer' } } as never)
  expect(r.drop).toBe('a peer dropped it')
  await until(w, t0, 101)
  expect(f.at).toEqual([50, 100])
})

// ---- Review fixes (fix round 3)

test('AT-KW-28 (REV2-A): nothing-to-fork with no request of the main session out (no snapshot to fork): stop at once, no retry; nothing held yet, so the compaction runs at 54 as armed', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, () => ({ isAnswered: false, reason: 'nothing-to-fork' }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 120)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['nothing-to-fork', false, 0]])
  expect(ic(w).map(r => r.at)).toEqual(['timer'])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-28 (REV2-A2): the same with the 49-min handoff turn held: stop nothing-to-fork with the hand-over, the turn runs at once', { options: ON }, async ($, on) => {
  const w = world(on, { autoCompactEnabled: false })
  const f = forks(on, w, () => ({ isAnswered: false, reason: 'nothing-to-fork' }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['nothing-to-fork', true, 0]])
  if (IDLE) expect(w.submits.length).toBe(1)
  else expect(skips(w)).toEqual([['keep-warm', 'turn'], ['no-asset', 'turn']])
})

test('AT-KW-29: a compaction under way from before the next ping to past the 58-min bound: no fork beside it, then stop missed with no hand-over beside the busy session', { options: ON, timeoutMs: 30_000 }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  let release: () => void = () => undefined
  w.compactGate = new Promise<void>(r => { release = r })
  const p = $.session.compact({ trigger: 'auto', messages: [{ role: 'user', text: 'hello', toolUses: [] }] } as never)
  // One advance each (a compaction under way slows every settle): the ping timer still ticks each minute.
  await w.advance(48.5 * MIN)
  expect(stops(w)).toEqual([])
  await w.advance(1.5 * MIN)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['missed', false, 1]])
  release()
  await p
  await w.settle()
})

test('AT-KW-30: after a hand-over, a person\'s turn lets the next gap warm again (the plugin\'s own handoff turn does not, AT-KW-05)', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 160)
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  expect(selfCompacts(w)).toBe(1)
  await humanTurn($, w)
  await until(w, t0, 211)
  expect(f.at).toEqual([50, 100, 210])
  expect(w.rowsOf('keep_warm_start').length).toBe(2)
})

test('AT-KW-31: another load adopted the held record (a reload while this load runs on): stop held-elsewhere at the next ping, no fork, the record left to that load', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.storeSet(KEY, { ...(w.storeGet(KEY) as Record<string, unknown>), load: 'other' })
  await until(w, t0, 160)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['held-elsewhere', false, 1]])
  const v = w.storeGet(KEY) as Record<string, unknown>
  expect([v.load, v.cancelled]).toEqual(['other', undefined])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-32: a load that adopts a held record already past its late-fire bound: one keep_warm_stop reload row with no hand-over, the lapsed skip, a tombstone', { options: ON }, async ($, on) => {
  const probe = new World()
  const store = {
    [KEY]: {
      kind: 'compact', due: T0 - 5 * MIN, sid: SID_A, end: T0 - 70 * MIN, anchor: T0 - 55 * MIN, warm: T0 - 55 * MIN, load: 'old', tokens: 260000, ttl: '1h', pct: 30,
      cc: probe.version.version, model: probe.model, answer: true, published: false, episode: { since: T0 - 70 * MIN, done: false }, held: { start: T0 - 70 * MIN, pings: 1 },
    },
  }
  const w = new World().install(on, store)
  w.policy = NATIVE_OFF
  w.rateLimits = LIMITS
  w.agents = RUNNING
  const f = forks(on, w)
  await w.start($)
  expect(stops(w)).toEqual([['reload', false, 1]])
  expect(w.rowsOf('keep_warm_stop')[0]?.gap_s).toBe(4200)
  expect(skips(w)).toEqual([['lapsed', 'compact']])
  expect((w.storeGet(KEY) as Record<string, unknown>).cancelled).toBe(true)
  await w.advance(60 * MIN)
  expect([f.at.length, selfCompacts(w)]).toEqual([0, 0])
})

/** A person's prompt that enters (cancelling the ping timer) and stays pending until `drop()`, sent at the first `send()` (from inside a read the plugin makes). */
function pendingPrompt($: Engine, w: World): { send: () => void; sent: () => boolean; drop: () => Promise<void> } {
  let open: () => void = () => undefined
  let sub: Promise<unknown> | undefined
  w.atSubmit = () => new Promise<void>(r => { open = r })
  w.dropIf = () => 'a peer dropped it'
  return {
    send: () => {
      if (sub === undefined) sub = $.prompt.submit({ text: 'hello', origin: { kind: 'composer' } } as never)
    },
    sent: () => sub !== undefined,
    drop: async () => {
      open()
      await sub
      await w.settle()
    },
  }
}

test('AT-KW-33: a prompt enters during a ping\'s checks and stays pending: that ping ends there and no timer runs meanwhile (no retry, no stop); once a hook drops it the gap goes on (missed by then)', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  const pp = pendingPrompt($, w)
  let armed = false
  const agents = w.agents
  Object.defineProperty(w, 'agents', { configurable: true, get() { if (armed) pp.send(); return agents }, set() {} })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 99.5)
  armed = true
  await w.advance(11.5 * MIN)
  expect(pp.sent()).toBe(true)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([])
  await pp.drop()
  expect(stops(w)).toEqual([['missed', false, 1]])
})

test('AT-KW-33: a prompt enters while a warm ping moves the held record on and stays pending: no next ping is armed meanwhile; once a hook drops it the gap goes on (missed by then)', { options: ON }, async ($, on) => {
  const w = world(on)
  let armed = false
  const f = forks(on, w, i => {
    if (i === 1) armed = true
    return { isAnswered: true, text: 'OK', usage: WARM }
  })
  const pp = pendingPrompt($, w)
  const mem = (w as unknown as { storeMem: Map<string, unknown> }).storeMem
  const get = mem.get.bind(mem)
  Object.defineProperty(mem, 'get', { configurable: true, value: (k: string) => { if (armed && k === KEY) pp.send(); return get(k) } })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 100.5)
  await w.advance(60.5 * MIN)
  expect(pp.sent()).toBe(true)
  expect(f.at).toEqual([50, 100])
  expect(stops(w)).toEqual([])
  await pp.drop()
  expect(stops(w)).toEqual([['missed', false, 2]])
})

test('AT-KW-34: the task ids a notification reported ended are forgotten at session end: after /clear a task with that id counts again', { options: ON }, async ($, on) => {
  const w = world(on)
  w.agents = []
  const f = forks(on, w)
  await w.start($)
  await w.userTurn($, '<task-notification><task-id>bsh1</task-id><status>completed</status><summary>done</summary></task-notification>', 'task-notification')
  await w.turnEnd($)
  await $.session.end({ reason: 'clear', sessionId: SID_A, resume: { id: SID_A } } as never)
  w.sid = SID_B
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, { session_id: SID_B, background_tasks: [{ id: 'bsh1', type: 'shell', status: 'running', description: 'x' }] })
  await w.turnEnd($)
  f.t0 = w.clock.now()
  await until(w, f.t0, 51)
  expect(f.at).toEqual([50])
})

const kwRows = (w: World) => w.rows.filter(r => String(r.ev).startsWith('keep_warm')).map(r => [r.ev, r.why ?? null])

test('AT-KW-35 (REV2-F): a person\'s turn starts while the first ping writes keep_warm_start: the stop row comes after the start row, and no fork', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  let turn: Promise<void> | undefined
  w.atHelper = async (sub, args) => {
    if (sub === 'log' && turn === undefined && args.some(a => a.includes('"keep_warm_start"'))) {
      turn = w.userTurn($, 'back now')
      await w.settle()
    }
  }
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 52)
  await turn
  await w.settle()
  expect(turn).toBeDefined()
  expect(kwRows(w)).toEqual([['keep_warm_start', null], ['keep_warm_stop', 'turn']])
  expect(f.at).toEqual([])
})

test('AT-KW-35 (REV2-E): a person\'s turn starts during the 49-min fire\'s keep-warm checks: nothing held, no keep-warm row, the idle path skips busy', { options: ON }, async ($, on) => {
  const w = world(on, { autoCompactEnabled: false })
  const f = forks(on, w)
  let turn: Promise<void> | undefined
  let armed = false
  const agents = w.agents
  Object.defineProperty(w, 'agents', { configurable: true, get() { if (armed && turn === undefined) turn = w.userTurn($, 'back now'); return agents }, set() {} })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 48.5)
  armed = true
  await until(w, t0, 49.5)
  await turn
  await w.settle()
  expect(turn).toBeDefined()
  expect(kwRows(w)).toEqual([])
  expect(skips(w)).toEqual([['busy', 'turn']])
  expect((w.storeGet(KEY) as Record<string, unknown>).cancelled).toBe(true)
  await until(w, t0, 75)
  expect([f.at.length, w.submits.length]).toEqual([0, 0])
})

test('AT-KW-36: a prompt enters while warming begins (its job count read) and stays pending: no start row and no fork meanwhile; once a hook drops it the first ping goes out', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  const pp = pendingPrompt($, w)
  let reads = 0
  let armed = false
  const agents = w.agents
  // The ping's checks list the agents first, then warming's start row counts the jobs: the prompt enters at that second list
  // (the harness reads `agents` twice per list).
  Object.defineProperty(w, 'agents', { configurable: true, get() { if (armed && ++reads === 3) pp.send(); return agents }, set() {} })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 49.5)
  armed = true
  await w.advance(2 * MIN)
  expect(pp.sent()).toBe(true)
  expect([f.at, w.rowsOf('keep_warm_start').length]).toEqual([[], 0])
  await pp.drop()
  expect(f.at).toEqual([52])
  expect(w.rowsOf('keep_warm_start').length).toBe(1)
})

test('AT-KW-36: a prompt enters while the start row is written and stays pending: no fork meanwhile; once a hook drops it the ping goes out', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  const pp = pendingPrompt($, w)
  w.atHelper = async (sub, args) => {
    if (sub === 'log' && args.some(a => a.includes('"keep_warm_start"'))) pp.send()
  }
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await w.advance(52 * MIN)
  expect(pp.sent()).toBe(true)
  expect([f.at, w.rowsOf('keep_warm_start').length]).toEqual([[], 1])
  await pp.drop()
  expect(f.at).toEqual([52])
  expect(pings(w)).toEqual([['warm', 1]])
})

test('AT-KW-36: a prompt enters during the idle fire\'s compaction check while warming and stays pending: the record is not held (the idle path skips it as busy)', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  const pp = pendingPrompt($, w)
  let armed = false
  const mem = (w as unknown as { storeMem: Map<string, unknown> }).storeMem
  const get = mem.get.bind(mem)
  Object.defineProperty(mem, 'get', { configurable: true, value: (k: string) => { if (armed && k.startsWith('idle_seen:')) pp.send(); return get(k) } })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 53.5)
  armed = true
  await w.advance(MIN)
  expect(pp.sent()).toBe(true)
  expect(f.at).toEqual([50])
  expect(skips(w).filter(s => s[0] === 'keep-warm')).toEqual([])
  expect((w.storeGet(KEY) as Record<string, unknown>).held).toBe(undefined)
  await pp.drop()
})

test('AT-KW-37: pings that take 15 s: each retry a minute after the last one ended, the compaction held at 54:00 as a retry ends, and the deadline counted from the last warm request (the hand-over after the retry that ends at 57:45)', { options: ON }, async ($, on) => {
  const w = world(on)
  const at: number[] = []
  let t0 = 0
  on('model.fork', async () => {
    at.push(w.clock.now() - t0)
    await w.clock.sleep(15000)
    return { value: OVERLOADED } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 70)
  expect(at.slice(0, 4)).toEqual([50 * MIN, 51.25 * MIN, 52.5 * MIN, 53.75 * MIN])
  expect(skips(w)).toEqual([['keep-warm', 'compact']])
  expect(stops(w)).toEqual([['deadline', true, 0]])
  expect(ic(w).length).toBe(1)
  expect(selfCompacts(w)).toBe(1)
})

// ---- Review fixes (fix round 4)

/** P2's world: native on (the 55.5-min check), the plugin's idle compaction off, a background shell and no agent. */
async function checkGap($: Engine, w: World): Promise<number> {
  w.agents = []
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, { background_tasks: [{ id: 'bsh1', type: 'shell', status: 'running', description: 'x' }] })
  await w.turnEnd($)
  return w.clock.now()
}

for (const c of [
  { name: 'an API error', last: () => OVERLOADED },
  { name: 'a fork the engine refuses', last: (): Answer => { throw new Error('denied by a hook') } },
  { name: 'nothing-to-fork', last: (): Answer => ({ isAnswered: false, reason: 'nothing-to-fork' }) },
]) {
  test(`AT-KW-38: the held check's last retry comes back past its deadline (a 3-min fork from 57:30 to 60:30, ${c.name}): stop missed, no hand-over, no turn on the lapsed cache`, { options: { ...ON, idle_compact: 'false' }, timeoutMs: 30_000 }, async ($, on) => {
    const w = world(on, {})
    const at: number[] = []
    let t0 = 0
    on('model.fork', async () => {
      const m = (w.clock.now() - t0) / MIN
      at.push(m)
      await w.clock.sleep(m >= 57 ? 3 * MIN : 15000)
      return { value: m >= 57 ? c.last() : OVERLOADED } as never
    })
    t0 = await checkGap($, w)
    await until(w, t0, 70)
    expect(at).toEqual([50, 51.25, 52.5, 53.75, 55, 56.25, 57.5])
    expect(stops(w)).toEqual([['missed', false, 0]])
    expect(skips(w)).toEqual([['keep-warm', 'check']])
    expect([w.submits.length, selfCompacts(w)]).toEqual([0, 0])
    // The record it held is cleared (a tombstone, deleted a minute or two later): nothing fires it.
    const v = w.storeGet(KEY) as Record<string, unknown> | undefined
    expect(v === undefined || v.cancelled === true).toBe(true)
  })
}

test('AT-KW-38: a fork-miss ping that comes back past the 58-min bound: stop fork-miss, nothing handed back (the cache is cold), no turn (0.1.11: a fork-miss stays fork-miss, never `late`)', { options: { ...ON, idle_compact: 'false' }, timeoutMs: 30_000 }, async ($, on) => {
  const w = world(on, {})
  let t0 = 0
  on('model.fork', async () => {
    const m = (w.clock.now() - t0) / MIN
    await w.clock.sleep(m >= 57 ? 3 * MIN : 15000)
    return { value: m >= 57 ? { isAnswered: true, text: 'OK', usage: COLD } : OVERLOADED } as never
  })
  t0 = await checkGap($, w)
  await until(w, t0, 70)
  expect(pings(w).at(-1)).toEqual(['fork-miss', 0])
  expect(stops(w)).toEqual([['fork-miss', false, 0]])
  expect(skips(w)).toEqual([['keep-warm', 'check']])
  expect(w.submits.length).toBe(0)
})

// The first ping and the 49-min fire meet on one gap: a gate holds one `session.usage` read (the n-th from `from` minutes on)
// until 50:30. P3: the ping first (the turn ends 61 s after the last request: the fire at 50:01); P4: the fire first (59 s: 49:59).
for (const c of [
  { name: 'the first ping first', endAfter: 61000, from: 50 },
  { name: 'the 49-min fire first', endAfter: 59000, from: 49 + 59 / 60 },
]) {
  for (const g of [1, 2, 3]) {
    test(`AT-KW-39: ${c.name}, usage read ${g} held: one start row, the turn held, the pings go on, the hand-over at the cutoff`, { options: ON, timeoutMs: 30_000 }, async ($, on0) => {
      let from = Infinity
      let n = 0
      let release: () => void = () => undefined
      const gate = new Promise<void>(r => { release = r })
      let wref: World | undefined
      const on = ((name: string, h: (...a: unknown[]) => unknown) => on0(name as never, (name === 'session.usage'
        ? async (...a: unknown[]) => {
          if (wref && wref.clock.now() >= from && ++n === g) await gate
          return h(...a)
        }
        : h) as never)) as unknown as On
      const w = world(on, { autoCompactEnabled: false })
      wref = w
      const f = forks(on0, w)
      await w.start($)
      await w.userTurn($)
      await w.step($)
      const t0 = w.clock.now()
      f.t0 = t0
      from = t0 + c.from * MIN
      await w.advance(c.endAfter)
      w.tokens = 260000
      await w.turnEnd($)
      await until(w, t0, 50.5)
      release()
      await w.settle()
      await until(w, t0, 52)
      expect(f.at.length).toBe(1)
      expect(w.rowsOf('keep_warm_start').length).toBe(1)
      expect(skips(w)).toEqual([['keep-warm', 'turn']])
      // The start row first, whichever began the gap.
      expect(w.rows.findIndex(r => r.ev === 'keep_warm_start')).toBeLessThan(w.rows.findIndex(r => r.ev === 'handoff_skipped'))
      expect(w.submits.length).toBe(0)
      expect((w.storeGet(KEY) as Record<string, unknown>).held).toEqual({ start: t0, pings: 1 })
      await until(w, t0, 160)
      expect(f.at.length).toBe(2)
      expect(stops(w)).toEqual([['cutoff', true, 2]])
      if (IDLE) expect(w.submits.length).toBe(1)
      else expect(skips(w)).toEqual([['keep-warm', 'turn'], ['no-asset', 'turn']])
    })
  }
}

// 0.1.2 merge: the 49-min turn skips near-limit only under idle_handoff_near_limit skip (default run).
test('AT-KW-40: the first ping\'s warming start finds the gap off (the 49-min fire\'s checks found a window at 92% meanwhile): no start row, no fork, one refused stop row; the fire skips near-limit', { options: { ...ON, idle_handoff_near_limit: 'skip' } }, async ($, on0) => {
  let from = Infinity
  let n = 0
  let release: () => void = () => undefined
  const gate = new Promise<void>(r => { release = r })
  let wref: World | undefined
  // The ping's checks read the usage once, warming's start once more: that second read waits, and the window reaches 92% then.
  const on = ((name: string, h: (...a: unknown[]) => unknown) => on0(name as never, (name === 'session.usage'
    ? async (...a: unknown[]) => {
      if (wref && wref.clock.now() >= from && ++n === 2) {
        wref.rateLimits = [{ kind: 'five_hour', percentUsed: 92 }, { kind: 'seven_day', percentUsed: 30 }]
        await gate
      }
      return h(...a)
    }
    : h) as never)) as unknown as On
  const w = world(on, { autoCompactEnabled: false })
  wref = w
  const f = forks(on0, w)
  await w.start($)
  await w.userTurn($)
  await w.step($)
  const t0 = w.clock.now()
  f.t0 = t0
  from = t0 + 50 * MIN
  await w.advance(61000)
  w.tokens = 260000
  await w.turnEnd($)
  await until(w, t0, 45)
  await w.measure($)
  await until(w, t0, 50.5)
  release()
  await w.settle()
  await until(w, t0, 120)
  expect(n).toBeGreaterThan(2)
  expect([f.at, w.rowsOf('keep_warm_start').length, stops(w)]).toEqual([[], 0, [['near-limit', false, 0]]])
  expect(skips(w)).toEqual([['near-limit', 'turn']])
})

test('AT-KW-41: two prompts a hook drops while the ping is out: no second timer or fork beside it; the ping counts and the next comes at 100', { options: ON }, async ($, on) => {
  const w = world(on)
  const at: number[] = []
  let t0 = 0
  let dropped: Promise<unknown> | undefined
  on('model.fork', async () => {
    at.push(Math.round((w.clock.now() - t0) / MIN))
    if (at.length === 1) {
      w.dropIf = () => 'a peer dropped it'
      dropped = (async () => {
        await $.prompt.submit({ text: 'one', origin: { kind: 'composer' } } as never)
        await $.prompt.submit({ text: 'two', origin: { kind: 'composer' } } as never)
      })()
      await dropped
    }
    await w.clock.sleep(30000)
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 52)
  expect(dropped).toBeDefined()
  expect(at).toEqual([50])
  expect(pings(w)).toEqual([['warm', 1]])
  await until(w, t0, 101)
  expect(at).toEqual([50, 100])
  expect(pings(w)).toEqual([['warm', 1], ['warm', 2]])
})

test('AT-KW-41: a prompt enters while a failed ping\'s row is written and stays pending: no retry, no stop meanwhile (no timer runs); once a hook drops it the gap goes on (missed by then)', { options: ON, timeoutMs: 30_000 }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, () => OVERLOADED)
  const pp = pendingPrompt($, w)
  w.atHelper = async (sub, args) => {
    if (sub === 'log' && args.some(a => a.includes('"keep_warm_ping"'))) pp.send()
  }
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 70)
  expect(pp.sent()).toBe(true)
  expect([f.at, stops(w)]).toEqual([[50], []])
  await pp.drop()
  expect(stops(w)).toEqual([['missed', false, 0]])
  expect(f.at).toEqual([50])
})

test('AT-KW-42: the session ends while the turn end arms the gap (its model read waits for the end): no gap is armed, so nothing pings after the end', { options: ON }, async ($, on0) => {
  let armed = false
  let ended: Promise<unknown> | undefined
  // The idle timer is armed first (its record stored), keep-warm's gap after it: the first model read after that store is the gap's.
  const on = ((name: string, h: (...a: unknown[]) => unknown) => on0(name as never, (name === 'session.model'
    ? async (...a: unknown[]) => {
      if (armed && ended === undefined) {
        ended = $.session.end({ sessionId: SID_A, reason: 'prompt_input_exit' } as never)
        await ended
      }
      return h(...a)
    }
    : h) as never)) as unknown as On
  const w = world(on)
  const f = forks(on0, w)
  const mem = (w as unknown as { storeMem: Map<string, unknown> }).storeMem
  const set = mem.set.bind(mem)
  Object.defineProperty(mem, 'set', { configurable: true, value: (k: string, v: unknown) => { if (k === KEY && w.tokens === 260000) armed = true; return set(k, v) } })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  expect(ended).toBeDefined()
  await until(w, t0, 120)
  expect(f.at).toEqual([])
  expect(w.rows.filter(r => String(r.ev).startsWith('keep_warm'))).toEqual([])
})

test('AT-KW-43: a prompt a hook drops at once while warming begins (its job count read): that tick goes on with the gap, the first ping goes out', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  let reads = 0
  let armed = false
  let dropped: Promise<unknown> | undefined
  w.dropIf = () => 'a peer dropped it'
  const agents = w.agents
  // As AT-KW-36: the second agent list of the ping is warming's job count.
  Object.defineProperty(w, 'agents', {
    configurable: true,
    get() {
      if (armed && ++reads === 3) dropped = $.prompt.submit({ text: 'hello', origin: { kind: 'composer' } } as never)
      return agents
    },
    set() {},
  })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 49.5)
  armed = true
  await until(w, t0, 52)
  await dropped
  expect(dropped).toBeDefined()
  expect(f.at).toEqual([50])
  expect(w.rowsOf('keep_warm_start').length).toBe(1)
  expect(pings(w)).toEqual([['warm', 1]])
})

test('AT-KW-44: the 49-min fire\'s checks find a window at 92% while the first ping began warming beside them: the fire holds nothing, the gap stays warming and ends with its stop row', { options: ON }, async ($, on0) => {
  let from = Infinity
  let n = 0
  let release: () => void = () => undefined
  const gate = new Promise<void>(r => { release = r })
  let wref: World | undefined
  // The fire's first usage read (49:59) waits past the first ping (50:00) and then reads the window at 92%; every other read 12%.
  const on = ((name: string, h: (...a: unknown[]) => unknown) => on0(name as never, (name === 'session.usage'
    ? async (...a: unknown[]) => {
      if (wref && wref.clock.now() >= from && ++n === 1) {
        await gate
        const r = (await h(...a)) as { value: Record<string, unknown> }
        return { value: { ...r.value, rateLimits: [{ kind: 'five_hour', percentUsed: 92 }] } }
      }
      return h(...a)
    }
    : h) as never)) as unknown as On
  const w = world(on, { autoCompactEnabled: false })
  wref = w
  const f = forks(on0, w)
  await w.start($)
  await w.userTurn($)
  await w.step($)
  const t0 = w.clock.now()
  f.t0 = t0
  from = t0 + (49 + 59 / 60) * MIN
  await w.advance(59000)
  w.tokens = 260000
  await w.turnEnd($)
  await until(w, t0, 45)
  await w.measure($)
  await until(w, t0, 50.5)
  expect(f.at).toEqual([50])
  release()
  await w.settle()
  await until(w, t0, 160)
  expect(skips(w).filter(s => s[0] === 'keep-warm')).toEqual([])
  expect(w.rowsOf('keep_warm_start').length).toBe(1)
  expect(stops(w).length).toBe(1)
  // One submit, the 49-min fire's own handoff turn: the fire held nothing (keep-warm's read found the window near the limit), so
  // the idle path ran as it does with keep-warm off, its own reads at 12%. That turn's start would end the gap (`turn`); in this
  // world the submitted prompt starts no turn, so the gap ends at its stop row as above. Without the asset: no-asset, no submit.
  if (IDLE) expect([skips(w), w.submits.length]).toEqual([[], 1])
  else expect([skips(w), w.submits.length]).toEqual([[['no-asset', 'turn']], 0])
})

// ---- Review fixes (fix round 5)

test('AT-KW-45: a prompt a hook drops while the ping is out, then a second that enters and stays pending: no timer runs while it waits (no retry, no stop); once a hook drops it the gap goes on (missed by then)', { options: ON, timeoutMs: 30_000 }, async ($, on) => {
  const w = world(on)
  const at: number[] = []
  let t0 = 0
  let open: () => void = () => undefined
  let second: Promise<unknown> | undefined
  on('model.fork', async () => {
    at.push(Math.round((w.clock.now() - t0) / MIN))
    if (at.length === 1) {
      w.dropIf = () => 'a peer dropped it'
      // The first is dropped at once (the tick goes on with the gap), the second waits in a hook beneath.
      await $.prompt.submit({ text: 'one', origin: { kind: 'composer' } } as never)
      w.atSubmit = () => new Promise<void>(r => { open = r })
      second = $.prompt.submit({ text: 'two', origin: { kind: 'composer' } } as never)
    }
    await w.clock.sleep(30000)
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 70)
  expect(second).toBeDefined()
  expect(at).toEqual([50])
  // The ping came back while the second prompt waited: not counted, and the tick arms nothing after it.
  expect([pings(w), stops(w)]).toEqual([[['warm', 0]], []])
  open()
  await second
  await w.settle()
  expect(stops(w)).toEqual([['missed', false, 0]])
  expect(at).toEqual([50])
})

// The held check's deadline is the 58-min lapse bound of the last warm request: the last retry (57:30) comes back a few seconds
// either side of it. Before it the check goes back to the idle path and still gets its turn (the 55.5-min turn bound does not
// apply to a check); past it the gap stops missed with no hand-over.
for (const c of [
  { name: 'just before it (57:55): stop deadline with the hand-over, the check runs', ms: 25000, stop: ['deadline', true, 0], back: true },
  { name: 'just past it (58:05): stop missed, no hand-over, nothing runs', ms: 35000, stop: ['missed', false, 0], back: false },
]) {
  test(`AT-KW-46: the held check's last retry comes back ${c.name}`, { options: { ...ON, idle_compact: 'false' } }, async ($, on) => {
    const w = world(on, {})
    const at: number[] = []
    let t0 = 0
    on('model.fork', async () => {
      const m = (w.clock.now() - t0) / MIN
      at.push(m)
      await w.clock.sleep(m >= 57 ? c.ms : 15000)
      return { value: OVERLOADED } as never
    })
    t0 = await checkGap($, w)
    await until(w, t0, 70)
    expect(at).toEqual([50, 51.25, 52.5, 53.75, 55, 56.25, 57.5])
    expect(stops(w)).toEqual([c.stop])
    expect(selfCompacts(w)).toBe(0)
    if (!c.back) {
      expect([skips(w), w.submits.length]).toEqual([[['keep-warm', 'check']], 0])
      // The record it held is cleared (a tombstone): nothing fires it later.
      const v = w.storeGet(KEY) as Record<string, unknown> | undefined
      expect(v === undefined || v.cancelled === true).toBe(true)
    } else if (IDLE) expect([skips(w), w.submits.length]).toEqual([[['keep-warm', 'check']], 1])
    else expect(skips(w)).toEqual([['keep-warm', 'check'], ['no-asset', 'check']])
  })
}

test('AT-KW-46: a fork-miss ping at 56:30: stop fork-miss with no hand-over (the cache is cold), so the check gets no turn', { options: { ...ON, idle_compact: 'false' } }, async ($, on) => {
  const w = world(on, {})
  let t0 = 0
  on('model.fork', async () => {
    const m = (w.clock.now() - t0) / MIN
    await w.clock.sleep(15000)
    return { value: m >= 56 ? { isAnswered: true, text: 'OK', usage: COLD } : OVERLOADED } as never
  })
  t0 = await checkGap($, w)
  await until(w, t0, 70)
  expect(stops(w)).toEqual([['fork-miss', false, 0]])
  expect([skips(w), w.submits.length]).toEqual([[['keep-warm', 'check']], 0])
})

// ---- A fork-miss: the fork read only the prefix every session shares, so the main cache is cold
// (0.1.7 probes); no gap pings again until the session's next main request, which writes it again.

/** A person's turn with one main request (`turn.step`), ending at 260K; returns the clock at its end. */
async function requestTurn($: Engine, w: World): Promise<number> {
  await w.userTurn($)
  await w.step($)
  w.tokens = 260000
  await w.turnEnd($)
  return w.clock.now()
}

test('AT-KW-47: after a fork-miss no ping in that gap, none in a later gap a turn with no main request opens, and pings resume after the next main request', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, i => ({ isAnswered: true, text: 'OK', usage: i === 0 ? COLD : WARM }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 53)
  expect(f.at).toEqual([50])
  expect(pings(w)).toEqual([['fork-miss', 0]])
  expect(stops(w)).toEqual([['fork-miss', false, 0]])
  // A turn that sends no main request: the history is the same, so its gap does not warm (no start
  // row, no fork; 0.1.11: one refused stop row names the reason).
  const t1 = await humanTurn($, w)
  await until(w, t1, 53)
  expect(f.at).toEqual([50])
  expect(w.rowsOf('keep_warm_start').length).toBe(1)
  expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.pings, r.refused ?? false])).toEqual([['fork-miss', 0, false], ['fork-miss', 0, true]])
  // A turn with a main request: the next gap pings at 50 again and warms.
  const t2 = await requestTurn($, w)
  await until(w, t2, 51)
  expect(f.at.length).toBe(2)
  expect(pings(w)).toEqual([['fork-miss', 0], ['warm', 1]])
  expect(w.rowsOf('keep_warm_start').length).toBe(2)
  // One fork-miss ping row, its gap's stop row and the later gap's refused row.
  expect([w.rowsOf('keep_warm_ping').filter(r => r.result === 'fork-miss').length, w.rowsOf('keep_warm_stop').filter(r => r.why === 'fork-miss').length]).toEqual([1, 2])
})

test('AT-KW-47: a later ping\'s fork-miss stops the gap with no hand-over: no further ping in it, and the idle compaction it held is dropped', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, i => ({ isAnswered: true, text: 'OK', usage: i === 1 ? COLD : WARM }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 240)
  expect(f.at).toEqual([50, 100])
  expect(stops(w)).toEqual([['fork-miss', false, 1]])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-48: a main request while the fork is out (a person\'s turn): that fork-miss does not hold back the turn\'s own gap, which pings at 50', { options: ON }, async ($, on) => {
  const w = world(on)
  let t0 = 0
  const at: number[] = []
  let release: () => void = () => undefined
  const gate = new Promise<void>(r => { release = r })
  on('model.fork', async () => {
    at.push(Math.round((w.clock.now() - t0) / MIN))
    if (at.length === 1) {
      await gate
      return { value: { isAnswered: true, text: 'OK', usage: COLD } } as never
    }
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 50.5)
  expect(at).toEqual([50])
  const t1 = await requestTurn($, w)
  release()
  await w.settle()
  expect(pings(w)).toEqual([['fork-miss', 0]])
  await until(w, t1, 51)
  expect(at.length).toBe(2)
  expect(pings(w)).toEqual([['fork-miss', 0], ['warm', 1]])
})

test('AT-KW-49: a prompt enters while a fork-miss ping is out and stays pending; once a hook drops it the gap stops fork-miss with no second fork', { options: ON }, async ($, on) => {
  const w = world(on)
  let t0 = 0
  const at: number[] = []
  let open: () => void = () => undefined
  let pending: Promise<unknown> | undefined
  on('model.fork', async () => {
    at.push(Math.round((w.clock.now() - t0) / MIN))
    w.dropIf = () => 'a peer dropped it'
    w.atSubmit = () => new Promise<void>(r => { open = r })
    pending = $.prompt.submit({ text: 'one', origin: { kind: 'composer' } } as never)
    await w.clock.sleep(15000)
    return { value: { isAnswered: true, text: 'OK', usage: COLD } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 51)
  expect(pending).toBeDefined()
  expect([pings(w), stops(w)]).toEqual([[['fork-miss', 0]], []])
  open()
  await pending
  await w.settle()
  await until(w, t0, 53)
  expect(at).toEqual([50])
  expect(stops(w)).toEqual([['fork-miss', false, 0]])
})

test('AT-KW-49: the same with a held compaction (a warm ping at 50, the fork-miss at 100): the gap stops fork-miss with no hand-over, and the compaction is dropped', { options: ON }, async ($, on) => {
  const w = world(on)
  let t0 = 0
  const at: number[] = []
  let open: () => void = () => undefined
  let pending: Promise<unknown> | undefined
  on('model.fork', async () => {
    at.push(Math.round((w.clock.now() - t0) / MIN))
    if (at.length === 2) {
      w.dropIf = () => 'a peer dropped it'
      w.atSubmit = () => new Promise<void>(r => { open = r })
      pending = $.prompt.submit({ text: 'one', origin: { kind: 'composer' } } as never)
    }
    await w.clock.sleep(15000)
    return { value: { isAnswered: true, text: 'OK', usage: at.length === 2 ? COLD : WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 101)
  expect(pending).toBeDefined()
  expect([pings(w), stops(w)]).toEqual([[['warm', 1], ['fork-miss', 1]], []])
  open()
  await pending
  await w.settle()
  await until(w, t0, 110)
  expect(at).toEqual([50, 100])
  expect(stops(w)).toEqual([['fork-miss', false, 1]])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-47: a fork-miss holds back only its own session: after /clear the new session\'s gap pings at 50 with no request of its own yet', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, i => ({ isAnswered: true, text: 'OK', usage: i === 0 ? COLD : WARM }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 51)
  expect(pings(w)).toEqual([['fork-miss', 0]])
  await $.session.end({ reason: 'clear', sessionId: SID_A, resume: { id: SID_A } } as never)
  w.sid = SID_B
  const t1 = await humanTurn($, w)
  await until(w, t1, 51)
  expect(f.at.length).toBe(2)
  expect(pings(w)).toEqual([['fork-miss', 0], ['warm', 1]])
})

// ---- No idle path (round 7): keep-warm only warms a gap an idle path can take over after it (the
// handoff turn, the plugin's compaction, the 55.5-min check); else pings could run to the cutoff
// with nothing compacting after them.

const refusals = (w: World) => w.rowsOf('keep_warm_stop').filter(r => r.why === 'no-idle-path').map(r => [r.pings, r.gap_s, r.handover])

test('AT-KW-51: native on, both idle paths off, an agent running: no idle record, so no fork and no ping row; one no-idle-path row per gap', { options: { ...ON, idle_handoff_turn: 'false', idle_compact: 'false' } }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 240)
  expect(f.at).toEqual([])
  expect([w.rowsOf('keep_warm_start').length, w.rowsOf('keep_warm_ping').length]).toEqual([0, 0])
  expect(stops(w)).toEqual([['no-idle-path', false, 0]])
  expect(refusals(w)).toEqual([[0, 3000, false]])
  expect([ic(w).length, selfCompacts(w), w.submits.length]).toEqual([0, 0, 0])
  // The next gap logs its own one row.
  const t1 = await humanTurn($, w)
  await until(w, t1, 120)
  expect([f.at.length, refusals(w).length, w.rowsOf('keep_warm_start').length]).toEqual([0, 2, 0])
})

test('AT-KW-51: native on, triggers off: the check record is armed, but every idle path refuses: no fork, one no-idle-path row; the check skips triggers-off', { options: { ...ON, triggers: false } }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 120)
  expect(f.at).toEqual([])
  expect(stops(w)).toEqual([['no-idle-path', false, 0]])
  expect(w.rowsOf('keep_warm_ping').length).toBe(0)
  expect(skips(w)).toEqual([['triggers-off', 'check']])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-51: automatic compaction off, triggers off: the 49-min fire refuses first and the 50-min ping writes no second row', { options: { ...ON, triggers: false } }, async ($, on) => {
  const w = world(on, { autoCompactEnabled: false })
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 49.5)
  expect(refusals(w)).toEqual([[0, 2940, false]])
  expect(skips(w)).toEqual([['triggers-off', 'turn']])
  await until(w, t0, 120)
  expect(f.at).toEqual([])
  expect(stops(w)).toEqual([['no-idle-path', false, 0]])
  expect(w.submits.length).toBe(0)
})

test('AT-KW-51: only the handoff turn on (native on): the check record is armed, so the gap warms as before', { options: { ...ON, idle_compact: 'false' } }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 101)
  expect(f.at).toEqual([50, 100])
  expect(refusals(w)).toEqual([])
})

// ---- Native idle on: after keep-warm stops, the 55.5-min check takes over (round 7).

test('AT-KW-52: native on, the first ping misses the main prefix: nothing held; the 55.5-min check logs idle_silent and skips fork-miss (the cache is cold), agents 1', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w, () => ({ isAnswered: true, text: 'OK', usage: COLD }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 120)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['fork-miss', false, 0]])
  expect(skips(w)).toEqual([['fork-miss', 'check']])
  expect(w.rowsOf('idle_silent').map(r => [r.gap_s, r.tokens, r.agents])).toEqual([[3330, 260000, 1]])
  expect([ic(w).length, selfCompacts(w)]).toEqual([0, 0])
})

test('AT-KW-52: native on, a later ping misses the main prefix: the held check is dropped (the cache is cold), no compaction', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w, i => ({ isAnswered: true, text: 'OK', usage: i === 1 ? COLD : WARM }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 240)
  expect(f.at).toEqual([50, 100])
  expect(stops(w)).toEqual([['fork-miss', false, 1]])
  expect(skips(w)).toEqual([['keep-warm', 'check']])
  expect([w.rowsOf('idle_silent').length, ic(w).length, selfCompacts(w)]).toEqual([0, 0, 0])
})

test('AT-KW-52: native on, no job open at a ping (260K): stop no-jobs, the held check compacts at once with agents 0', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.agents = [{ id: 'sub-1', status: 'completed' }]
  await until(w, t0, 240)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['no-jobs', true, 1]])
  expect(ic(w).map(r => [r.at, r.gap_s, r.agents, r.tokens])).toEqual([['check', 6000, 0, 260000]])
  expect(selfCompacts(w)).toBe(1)
  expect(w.submits.length).toBe(0)
})

test('AT-KW-52: native on, no job open at a ping (150K, below Claude Code\'s idle minimum): stop no-jobs, the held check runs the handoff turn (or no-asset), no compaction', { options: { ...ON, idle_handoff_min_tokens: 100000 } }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  f.t0 = t0
  await until(w, t0, 60)
  w.agents = [{ id: 'sub-1', status: 'completed' }]
  await until(w, t0, 240)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['no-jobs', true, 1]])
  expect([ic(w).length, selfCompacts(w), w.rowsOf('idle_silent').length]).toEqual([0, 0, 0])
  if (IDLE) expect([skips(w), w.submits.length]).toEqual([[['keep-warm', 'check']], 1])
  else expect(skips(w)).toEqual([['keep-warm', 'check'], ['no-asset', 'check']])
})

// The 49-min fire and the first ping decide one gap at once (a gate holds the first `session.usage` read from `from` on until 50:30).
for (const c of [
  { name: 'the first ping first', endAfter: 61000, from: 50 },
  { name: 'the 49-min fire first', endAfter: 59000, from: 49 + 59 / 60 },
]) {
  test(`AT-KW-51: triggers off, ${c.name}, both refusing beside each other: one no-idle-path row for the gap, no fork; the fire skips triggers-off`, { options: { ...ON, triggers: false } }, async ($, on0) => {
    let from = Infinity
    let n = 0
    let release: () => void = () => undefined
    const gate = new Promise<void>(r => { release = r })
    let wref: World | undefined
    const on = ((name: string, h: (...a: unknown[]) => unknown) => on0(name as never, (name === 'session.usage'
      ? async (...a: unknown[]) => {
        if (wref && wref.clock.now() >= from && ++n === 1) await gate
        return h(...a)
      }
      : h) as never)) as unknown as On
    const w = world(on, { autoCompactEnabled: false })
    wref = w
    const f = forks(on0, w)
    await w.start($)
    await w.userTurn($)
    await w.step($)
    const t0 = w.clock.now()
    f.t0 = t0
    from = t0 + c.from * MIN
    await w.advance(c.endAfter)
    w.tokens = 260000
    await w.turnEnd($)
    await until(w, t0, 50.5)
    release()
    await w.settle()
    await until(w, t0, 160)
    expect(f.at).toEqual([])
    expect([w.rowsOf('keep_warm_start').length, w.rowsOf('keep_warm_ping').length]).toEqual([0, 0])
    expect(stops(w)).toEqual([['no-idle-path', false, 0]])
    expect(skips(w)).toEqual([['triggers-off', 'turn']])
    expect(w.submits.length).toBe(0)
  })
}

test('AT-KW-51: native on, warming, the check record cleared by another process before it fires (its tombstone): the next ping stops no-idle-path, no fork after it', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 52)
  expect(f.at).toEqual([50])
  const rec = w.storeGet(KEY) as Record<string, unknown>
  w.storeSet(KEY, { cancelled: true, sid: SID_A, load: 'other', due: rec.due, at: w.clock.now() })
  await until(w, t0, 240)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['no-idle-path', false, 1]])
  expect([skips(w), ic(w).length, selfCompacts(w)]).toEqual([[], 0, 0])
})

// ---- A prompt that enters and starts no turn leaves the idle timer running (round 7, fix 2).

// The idle timer the entering prompt cancelled runs again for the record still in the store, so
// keep-warm's no-idle-path check never reads a record with no fire behind it, and its hand-over
// has a taker.
for (const c of [
  { name: 'a hook drops it', at: 30, how: (w: World) => { w.dropIf = () => 'a peer dropped it' } },
  { name: 'its submit throws', at: 30, how: (w: World) => { w.atSubmit = async () => { throw new Error('submit failed') } } },
  { name: 'a hook drops it while the compaction is held', at: 70, how: (w: World) => { w.dropIf = () => 'a peer dropped it' } },
]) {
  test(`AT-KW-54: vetoed, a prompt at ${c.at} min that starts no turn (${c.name}): the 54-min compaction waits once, pings at 50 and 100, at the cutoff it runs while warm`, { options: ON }, async ($, on) => {
    const w = world(on)
    const f = forks(on, w)
    await w.start($)
    const t0 = await humanTurn($, w)
    f.t0 = t0
    await until(w, t0, c.at)
    c.how(w)
    await $.prompt.submit({ text: 'hello', origin: { kind: 'composer' } } as never).catch(() => undefined)
    await w.settle()
    w.dropIf = undefined
    w.atSubmit = undefined
    await until(w, t0, 149)
    expect(f.at).toEqual([50, 100])
    expect(skips(w)).toEqual([['keep-warm', 'compact']])
    expect(selfCompacts(w)).toBe(0)
    await until(w, t0, 150)
    expect(stops(w)).toEqual([['cutoff', true, 2]])
    expect(ic(w).map(r => r.at)).toEqual(['timer'])
    expect(selfCompacts(w)).toBe(1)
    expect(refusals(w)).toEqual([])
  })
}

// The drop path guards both resumes as the throw path does: a store read in resumeIdle that
// rejects leaves keep-warm's ping timer to resume all the same. The failure is armed at the
// bottom, so only the reads after it (resumeIdle's) reject, once; the prompt is not replayed.
for (const c of [
  { name: 'a prompt a hook drops', how: (w: World, arm: () => void) => { w.dropIf = () => { arm(); return 'a peer dropped it' } } },
  { name: 'a prompt whose submit throws', how: (w: World, arm: () => void) => { w.atSubmit = async () => { arm(); throw new Error('submit failed') } } },
]) {
  test(`AT-KW-54: ${c.name} at 70 min while the compaction is held, and resumeIdle's store read rejects: keep-warm still resumes, pings at 100, at the cutoff it runs while warm`, { options: ON }, async ($, on) => {
    const w = world(on)
    const f = forks(on, w)
    await w.start($)
    const t0 = await humanTurn($, w)
    f.t0 = t0
    await until(w, t0, 70)
    // `reads` counts every read of the idle record once armed, `rejected` the rejections.
    const n = { reads: 0, rejected: 0 }
    c.how(w, () => {
      w.storeGetFails = k => {
        if (k !== KEY || n.reads++ > 0) return false
        n.rejected++
        return true
      }
    })
    await $.prompt.submit({ text: 'hello', origin: { kind: 'composer' } } as never).catch(() => undefined)
    await w.settle()
    w.dropIf = undefined
    w.atSubmit = undefined
    w.storeGetFails = undefined
    expect(n.rejected).toBe(1)
    expect(w.submits.length).toBe(1)
    await until(w, t0, 149)
    expect(f.at).toEqual([50, 100])
    expect(skips(w)).toEqual([['keep-warm', 'compact']])
    expect(selfCompacts(w)).toBe(0)
    await until(w, t0, 150)
    expect(stops(w)).toEqual([['cutoff', true, 2]])
    expect(ic(w).map(r => r.at)).toEqual(['timer'])
    expect(selfCompacts(w)).toBe(1)
    expect(refusals(w)).toEqual([])
  })
}

// The awaits before `next` that may reject are guarded (round 9): the lane recheck of an open
// idle episode reads the session id first. One that rejects adds no note; the prompt still goes
// on once, and when a hook drops it both timers run again and no prompt stays counted entering
// (the idle fire would read busy).
test('AT-KW-54: a later gap of an idle episode, a prompt a hook drops at 30 min while the lane recheck\'s session id read rejects: it goes on once, pings at 50 and 100, at the cutoff it runs while warm', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 151)
  expect(selfCompacts(w)).toBe(1)
  // A minute later a background result's turn takes the idle block (the episode stays open) and
  // ends at 260K.
  await w.userTurn($, 'A shell finished.', 'task-notification')
  await $.prompt.context({ blocks: [] } as never)
  w.tokens = 260000
  await w.turnEnd($)
  const t1 = w.clock.now()
  f.t0 = t1
  f.at.length = 0
  await until(w, t1, 30)
  // The recheck's read is the first of the submit; `reads` counts every read from here.
  const n = { reads: 0, rejected: 0 }
  w.sessionIdFails = () => {
    if (n.reads++ > 0) return false
    n.rejected++
    return true
  }
  w.dropIf = () => 'a peer dropped it'
  const r = await $.prompt.submit({ text: 'hello', origin: { kind: 'composer' } } as never)
  w.sessionIdFails = undefined
  w.dropIf = undefined
  expect(r.drop).toBe('a peer dropped it')
  expect(n.rejected).toBe(1)
  expect(w.submits.length).toBe(1)
  await until(w, t1, 149)
  expect(f.at).toEqual([50, 100])
  expect(skips(w)).toEqual([['keep-warm', 'compact'], ['keep-warm', 'compact']])
  expect(selfCompacts(w)).toBe(1)
  await until(w, t1, 150)
  expect(stops(w)).toEqual([['cutoff', true, 2], ['cutoff', true, 2]])
  expect(ic(w).map(r => r.at)).toEqual(['timer', 'timer'])
  expect(selfCompacts(w)).toBe(2)
  expect(refusals(w)).toEqual([])
})

test('AT-KW-54: native on, a prompt a hook drops at 30 min: the 55.5-min check is held, and at the cutoff it compacts while warm (agents 1)', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 30)
  w.dropIf = () => 'a peer dropped it'
  const r = await $.prompt.submit({ text: 'hello', origin: { kind: 'composer' } } as never)
  expect(r.drop).toBe('a peer dropped it')
  w.dropIf = undefined
  await until(w, t0, 240)
  expect(f.at).toEqual([50, 100])
  expect(skips(w)).toEqual([['keep-warm', 'check']])
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  expect(ic(w).map(r => [r.at, r.agents])).toEqual([['check', 1]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-54: a prompt that starts no turn while the idle fire reads its record arms no second timer beside that fire (resumeIdle)', async () => {
  const waits: number[] = []
  const fns: (() => void)[] = []
  let hold: (() => void) | undefined
  let reads = 0
  const state = newState('load-1')
  const rec: Due = {
    due: T0 + 54 * MIN, sid: SID_A, episode: null, kind: 'compact', end: T0, answer: true, published: false, load: 'load-1',
    anchor: T0, tokens: 260000, ttl: '1h', pct: 30, spct: null, cc: null, model: null,
  }
  const d = {
    state, cfg: DEFAULTS,
    after: (ms: number, fn: () => void) => {
      waits.push(ms)
      fns.push(fn)
      return { cancel: () => undefined }
    },
    now: async () => T0 + 54 * MIN,
    storeGet: async () => {
      reads++
      if (reads > 1) return rec
      await new Promise<void>(r => { hold = r })
      return undefined
    },
  } as unknown as Deps
  state.idleDueSid = SID_A
  schedule(d, rec, T0 + 54 * MIN)
  expect(waits).toEqual([0])
  fns[0]?.()
  for (let i = 0; i < 50 && hold === undefined; i++) await Promise.resolve()
  // The fire's own read of the record is out: a prompt dropped now re-arms nothing and reads nothing.
  expect([state.idleFiring, reads]).toEqual([1, 1])
  await resumeIdle(d)
  expect([waits, reads, state.idleTimer]).toEqual([[0], 1, undefined])
  hold?.()
  await state.inflight
  expect([state.idleFiring, waits]).toEqual([0, [0]])
})

for (const c of [
  { name: 'a record keep-warm holds (no timer of this load runs for it)', stored: { held: { start: T0, pings: 1 } } },
  { name: 'a record another load adopted', stored: { load: 'load-2' } },
  { name: 'a tombstone', stored: { cancelled: true } },
  { name: 'a turn starting while it reads the store', stored: {}, cancel: true },
]) {
  test(`AT-KW-54: resumeIdle arms no timer for ${c.name}`, async () => {
    const waits: number[] = []
    const state = newState('load-1')
    const rec = {
      due: T0 + 54 * MIN, sid: SID_A, episode: null, kind: 'compact', end: T0, answer: true, published: false, load: 'load-1',
      anchor: T0, tokens: 260000, ttl: '1h', pct: 30, cc: null, model: null, ...c.stored,
    }
    const d = {
      state, cfg: DEFAULTS,
      after: (ms: number) => {
        waits.push(ms)
        return { cancel: () => undefined }
      },
      now: async () => T0 + 40 * MIN,
      storeGet: async () => {
        if (c.cancel === true) cancelIdleTimer(d)
        return rec
      },
    } as unknown as Deps
    state.idleDueSid = SID_A
    await resumeIdle(d)
    expect([waits, state.idleTimer]).toEqual([[], undefined])
    // The control: a plain record of this load, undisturbed, is armed again at its due.
    if (c.cancel === true) return
    Object.assign(rec, { load: 'load-1', held: undefined, cancelled: undefined })
    await resumeIdle(d)
    expect(waits).toEqual([60000])
  })
}

// The idle fire's record counts as an idle path only while that fire asks keep-warm (`incoming`):
// once a prompt arriving during that check moved the gap and the fire skipped busy (a tombstone in
// the store), the gap a hook's drop resumes has no idle path, and its first ping refuses.
test('AT-KW-55: the 49-min fire\'s check meets a prompt that enters (busy skip) and a hook then drops: the resumed gap refuses no-idle-path at 50, no fork', { options: ON }, async ($, on) => {
  const w = world(on, { autoCompactEnabled: false })
  const f = forks(on, w)
  const pp = pendingPrompt($, w)
  let armed = false
  const agents = w.agents
  Object.defineProperty(w, 'agents', { configurable: true, get() { if (armed) pp.send(); return agents }, set() {} })
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 48.9)
  armed = true
  await until(w, t0, 49.5)
  armed = false
  expect(pp.sent()).toBe(true)
  expect(skips(w)).toEqual([['busy', 'turn']])
  expect((w.storeGet(KEY) as Record<string, unknown>).cancelled).toBe(true)
  await pp.drop()
  await until(w, t0, 240)
  expect(f.at).toEqual([])
  expect([w.rowsOf('keep_warm_start').length, w.rowsOf('keep_warm_ping').length]).toEqual([0, 0])
  expect(refusals(w)).toEqual([[0, 3000, false]])
  expect(w.submits).toEqual(['hello'])
  expect(skips(w)).toEqual([['busy', 'turn']])
})

// ---- An idle teammate is no open job (in one real session 22 idle teammates and 2 Monitors
// logged jobs 44, and every idle gap warmed instead of compacting). The agent
// list says `idle` (Claude Code 2.1.319, at each TeammateIdle); the Stop list keeps it `running`
// under a task id of its own, so it is not read from there (no double count either).

const TEAMMATE_ROWS = [
  { id: 't0g9x159q', type: 'teammate', status: 'running', description: 'teammate tim' },
  { id: 't0g9x160r', type: 'teammate', status: 'running', description: 'teammate ann' },
  { id: 'm1', type: 'monitor', status: 'running', description: 'x' }, { id: 'm2', type: 'monitor', status: 'running', description: 'x' },
]

test('AT-KW-56: idle teammates (agent list `idle`, the Stop list `running`) and Monitors only: no fork, no start row (0.1.11: one refused stop row, no-jobs); the 54-min compaction runs with agents 0', { options: ON }, async ($, on) => {
  const w = world(on)
  w.agents = [{ id: 'atim-1', status: 'idle', type: 'teammate' }, { id: 'aann-2', status: 'idle', type: 'teammate' }]
  const f = forks(on, w)
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, { background_tasks: TEAMMATE_ROWS })
  await w.turnEnd($)
  f.t0 = w.clock.now()
  await until(w, f.t0, 120)
  expect(f.at).toEqual([])
  expect(w.rowsOf('keep_warm_start').length).toBe(0)
  expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.refused])).toEqual([['no-jobs', true]])
  expect(ic(w).map(r => [r.at, r.agents])).toEqual([['timer', 0]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-56: a teammate at work counts once (agent list and Stop row); once it goes idle the next ping stops no-jobs and the compaction runs while warm', { options: ON }, async ($, on) => {
  const w = world(on)
  w.agents = [{ id: 'atim-1', status: 'running', type: 'teammate' }]
  const f = forks(on, w)
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, { background_tasks: TEAMMATE_ROWS.slice(0, 1) })
  await w.turnEnd($)
  f.t0 = w.clock.now()
  await until(w, f.t0, 60)
  expect(f.at).toEqual([50])
  expect(w.rowsOf('keep_warm_start').map(r => r.jobs)).toEqual([1])
  w.agents = [{ id: 'atim-1', status: 'idle', type: 'teammate' }]
  await until(w, f.t0, 160)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['no-jobs', true, 1]])
  expect(ic(w).map(r => [r.at, r.agents])).toEqual([['timer', 0]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-56: native on, an idle teammate (`idle`): the 55.5-min check reads no agent running (idle_silent agents 0) and compacts at 260K', { options: ON }, async ($, on) => {
  const w = world(on, {})
  w.agents = [{ id: 'atim-1', status: 'idle', type: 'teammate' }]
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  expect(f.at).toEqual([])
  expect(w.rowsOf('idle_silent').map(r => r.agents)).toEqual([0])
  expect(ic(w).map(r => [r.at, r.agents])).toEqual([['check', 0]])
})

test('AT-KW-56: the agent list cannot be read: the Stop list\'s teammate rows count (one job each, Monitors none), as before idle teammates stopped counting; keep-warm pings at 50', { options: ON }, async ($, on) => {
  const w = world(on)
  w.agents = undefined
  const f = forks(on, w)
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, { background_tasks: TEAMMATE_ROWS })
  await w.turnEnd($)
  f.t0 = w.clock.now()
  await until(w, f.t0, 60)
  expect(f.at).toEqual([50])
  expect(w.rowsOf('keep_warm_start').map(r => r.jobs)).toEqual([2])
})

test('AT-KW-56 (0.1.8): the agent list cannot be read, keep-warm off, native on: the 55.5-min check counts the Stop list\'s teammates as running agents too (idle_silent and idle_compact agents 2), as keep-warm does', { options: { ...ON, keep_warm_hours: 0 } }, async ($, on) => {
  const w = world(on, {})
  w.agents = undefined
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, { background_tasks: TEAMMATE_ROWS })
  await w.turnEnd($)
  await until(w, w.clock.now(), 60)
  expect(w.rowsOf('idle_silent').map(r => r.agents)).toEqual([2])
  expect(ic(w).map(r => [r.at, r.agents])).toEqual([['check', 2]])
})

// `waiting` (Claude Code 2.1.319) is an agent held by background work it owns (its own shell,
// Monitor or Agent call), whose result is still to come, or a teammate on a plan approval: at work.
for (const type of ['general-purpose', 'teammate']) {
  test(`AT-KW-56: a ${type} agent \`waiting\` on background work it owns is an open job: keep-warm pings at 50`, { options: ON }, async ($, on) => {
    const w = world(on)
    w.agents = [{ id: 'sub-1', status: 'waiting', type }]
    const f = forks(on, w)
    await w.start($)
    const t0 = await humanTurn($, w)
    f.t0 = t0
    await until(w, t0, 60)
    expect(f.at).toEqual([50])
    expect(w.rowsOf('keep_warm_start').map(r => r.jobs)).toEqual([1])
  })
}

test('AT-KW-56: native on, keep-warm off, 150K (idle_handoff_min_tokens 100K), a subagent `waiting` on its own background work: the 55.5-min check counts it, skips small and submits no idle handoff turn', { options: { ...ON, keep_warm_hours: 0, idle_handoff_min_tokens: 100000 } }, async ($, on) => {
  const w = world(on, {})
  w.agents = [{ id: 'sub-1', status: 'waiting' }]
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  await until(w, t0, 60)
  expect(skips(w)).toEqual([['small', 'check']])
  expect(w.submits.length).toBe(0)
})

// ---- After the last keep-warm ping the plugin compacts, so the job's result does not re-read a
// cold cache: a stop with a job still open (the cutoff, the deadline) hands the gap
// to plugin idle compaction from idle_handoff_min_tokens up, below Claude Code's idle minimum too,
// since the idle handoff turn does not compact and the job's result turn would read a cold cache.

const MIN100K = { ...ON, idle_handoff_min_tokens: 100000 }

test('AT-KW-57: vetoed, 150K (below the idle minimum), an agent running: the 49-min turn waits; at the cutoff plugin idle compaction runs while warm, no handoff turn', { options: MIN100K }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  f.t0 = t0
  await until(w, t0, 50)
  expect(skips(w)).toEqual([['keep-warm', 'turn']])
  await until(w, t0, 150)
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  expect(ic(w).map(r => [r.at, r.tokens, r.agents])).toEqual([['timer', 150000, 1]])
  expect([selfCompacts(w), w.submits.length]).toEqual([1, 0])
})

test('AT-KW-57: native on, 150K, an agent running: at the cutoff the held check compacts while warm (not the `small` skip)', { options: MIN100K }, async ($, on) => {
  const w = world(on, {})
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  f.t0 = t0
  await until(w, t0, 150)
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  expect(ic(w).map(r => [r.at, r.tokens, r.agents])).toEqual([['check', 150000, 1]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-57: vetoed, 150K, the pings fail to the held turn\'s deadline: stop deadline, plugin idle compaction runs then', { options: MIN100K }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, () => OVERLOADED)
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  f.t0 = t0
  await until(w, t0, 70)
  expect(f.at).toEqual([50, 51, 52, 53, 54, 55])
  expect(stops(w)).toEqual([['deadline', true, 0]])
  expect(ic(w).map(r => [r.at, r.tokens])).toEqual([['timer', 150000]])
  expect([selfCompacts(w), w.submits.length]).toEqual([1, 0])
})

for (const c of [
  { name: 'below idle_handoff_min_tokens (90K)', opts: MIN100K, policy: NATIVE_OFF, tokens: 90000, skip: ['small', 'compact'] },
  { name: '"autoCompactEnabled": false', opts: MIN100K, policy: { autoCompactEnabled: false }, tokens: 150000, skip: null },
  { name: 'idle_compact false', opts: { ...MIN100K, idle_compact: 'false' }, policy: NATIVE_OFF, tokens: 150000, skip: null },
]) {
  test(`AT-KW-57: at the cutoff with a job open, ${c.name}: no compaction`, { options: c.opts }, async ($, on) => {
    const w = world(on, c.policy)
    const f = forks(on, w)
    await w.start($)
    const t0 = await humanTurn($, w, c.tokens)
    f.t0 = t0
    await until(w, t0, 150)
    expect(stops(w)).toEqual([['cutoff', true, 2]])
    expect(selfCompacts(w)).toBe(0)
    if (c.skip) expect(skips(w).slice(-1)).toEqual([c.skip])
    // The idle handoff turn runs there instead (or no-asset without its text).
    else if (IDLE) expect(w.submits.length).toBe(1)
  })
}

test('AT-KW-57: no job open at a ping (no-jobs) at 150K: the hand-over keeps the idle minimum, so the held turn runs (or no-asset), no compaction', { options: MIN100K }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  f.t0 = t0
  await until(w, t0, 60)
  w.agents = []
  await until(w, t0, 101)
  expect(stops(w)).toEqual([['no-jobs', true, 1]])
  expect(selfCompacts(w)).toBe(0)
  if (IDLE) expect(w.submits.length).toBe(1)
})

// A background shell alone (a dev server, say) may never end, so no result turn is certain
// (`resultJobOpen`): the cutoff and the deadline hand over without the job flag, at the idle minimum.
for (const c of [
  { name: 'the cutoff', answer: undefined, at: 150, stop: ['cutoff', true, 2] },
  { name: 'the held turn\'s deadline', answer: () => OVERLOADED, at: 70, stop: ['deadline', true, 0] },
]) {
  test(`AT-KW-57: vetoed, 150K, only a background shell open, ${c.name}: no compaction, the held turn runs`, { options: MIN100K }, async ($, on) => {
    const w = world(on)
    w.agents = []
    const f = c.answer ? forks(on, w, c.answer) : forks(on, w)
    await w.start($)
    await w.userTurn($)
    w.tokens = 150000
    await stopHook($, { background_tasks: [{ id: 'bsh1', type: 'shell', status: 'running', description: 'x' }] })
    await w.turnEnd($)
    const t0 = w.clock.now()
    f.t0 = t0
    await until(w, t0, c.at)
    expect(stops(w)).toEqual([c.stop])
    expect(selfCompacts(w)).toBe(0)
    if (IDLE) expect(w.submits.length).toBe(1)
  })
}

// ---- The adaptive limit rule (never a fixed share; limits.ts): above 90% a plan window lets
// keep-warm hand over to one warm compaction,
// and that compaction run, only with a job whose result is certain open, a fresh reading (10 min)
// and a measured compaction change that fits below the cap (98 five_hour, 95 seven_day); a
// spend limit stops at 90; a window that resets before the ping's last moment is waited for.

/** The engine measured the session now (after a turn, or a window moved a point): the reading is fresh. */
async function measured($: Engine, w: World): Promise<void> {
  await $.session.measure({ context: { tokens: w.tokens, window: 1000000 }, rateLimits: w.rateLimits, changed: ['rateLimits'] } as never)
  await w.settle()
}

const nearStops = (w: World) => w.rowsOf('keep_warm_stop').map(r => [r.why, r.handover, r.rule])
const nearSkips = (w: World) => w.rowsOf('handoff_skipped').filter(r => r.why === 'near-limit').map(r => [r.kind, r.rule])

/** A gap that warms at 50; at 60 the windows read `limits`, fresh from `freshAt` (minutes); the next ping is due at 100. */
async function bandGap($: Engine, on: On, w: World, limits: World['rateLimits'], freshAt = 95): Promise<ReturnType<typeof forks>> {
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.rateLimits = limits
  await until(w, t0, freshAt)
  await measured($, w)
  await until(w, t0, 101)
  return f
}

test('AT-KW-58: an agent open, five_hour at 93 (fresh, measured change 2): no ping in the band, stop near-limit with the hand-over (rule band), the compaction runs while warm', { options: ON }, async ($, on) => {
  const w = world(on)
  w.storeSet('limit_deltas', { five_hour: [2] })
  w.env = { CLAUDE_CODE_SUBSCRIPTION_TYPE: 'max', CLAUDE_CODE_RATE_LIMIT_TIER: 'default_claude_max_5x' }
  const f = await bandGap($, on, w, [{ kind: 'five_hour', percentUsed: 93 }, { kind: 'seven_day', percentUsed: 30 }])
  expect(f.at).toEqual([50])
  expect(nearStops(w)).toEqual([['near-limit', true, 'band']])
  expect(w.rowsOf('keep_warm_stop').map(r => [r.windows, r.plan, r.tier])).toEqual([[['five_hour:93', 'seven_day:30'], 'max', 'default_claude_max_5x']])
  expect(ic(w).map(r => [r.at, r.rule])).toEqual([['timer', 'band']])
  expect(selfCompacts(w)).toBe(1)
})

test('D83-01: the band stop row, the idle_compact row and the compacted row name each window\'s source and age (the own reading, measured 5 min before)', { options: ON }, async ($, on) => {
  const w = world(on)
  w.storeSet('limit_deltas', { five_hour: [2] })
  await bandGap($, on, w, [{ kind: 'five_hour', percentUsed: 93 }, { kind: 'seven_day', percentUsed: 30 }])
  const src = ['five_hour:plugin', 'seven_day:plugin']
  const age = { five_hour: 300, seven_day: 300 }
  expect(w.rowsOf('keep_warm_stop').map(r => [r.rule, r.usage_src, r.usage_age_s])).toEqual([['band', src, age]])
  expect(ic(w).map(r => [r.rule, r.usage_src, r.usage_age_s])).toEqual([['band', src, age]])
  expect(w.rowsOf('compacted').map(r => [r.pct_before, r.usage_src, r.usage_age_s_before])).toEqual([[{ five_hour: 93, seven_day: 30 }, src, age]])
  expect(Object.keys(w.rowsOf('compacted')[0]?.usage_age_s_after as object)).toEqual(['five_hour', 'seven_day'])
})

for (const c of [
  { name: 'no compaction change measured yet', rule: 'no-delta', limits: [{ kind: 'five_hour', percentUsed: 93 }], deltas: {} },
  { name: 'a change of 4 points at 95', rule: 'delta', limits: [{ kind: 'five_hour', percentUsed: 95 }], deltas: { five_hour: [4] } },
  { name: 'seven_day at 96 (its cap is 95)', rule: 'cap', limits: [{ kind: 'five_hour', percentUsed: 20 }, { kind: 'seven_day', percentUsed: 96 }], deltas: { seven_day: [0] } },
  { name: 'a spend limit at 93', rule: 'spend-90', limits: [{ kind: 'five_hour', percentUsed: 20 }, { kind: 'spend_limit', percentUsed: 93 }], deltas: { five_hour: [0] } },
]) {
  test(`AT-KW-58: an agent open, ${c.name}: stop near-limit (rule ${c.rule}), the handed-back compaction skips near-limit with it`, { options: ON }, async ($, on) => {
    const w = world(on)
    w.storeSet('limit_deltas', c.deltas)
    const f = await bandGap($, on, w, c.limits)
    expect(f.at).toEqual([50])
    expect(nearStops(w)).toEqual([['near-limit', true, c.rule]])
    expect(nearSkips(w)).toEqual([['compact', c.rule]])
    expect(selfCompacts(w)).toBe(0)
  })
}

test('D83-08: an agent open, five_hour at 93 read 40 min before the ping (nothing refreshed it): no fresh reading, no stop: the ping goes, its row names the rule no-fresh and the reading\'s age', { options: ON }, async ($, on) => {
  const w = world(on)
  w.storeSet('limit_deltas', { five_hour: [2] })
  const f = await bandGap($, on, w, [{ kind: 'five_hour', percentUsed: 93 }], 60)
  expect(f.at).toEqual([50, 100])
  expect(nearStops(w)).toEqual([])
  expect(w.rowsOf('keep_warm_ping').map(r => [r.result, r.rule, r.windows, (r.usage_age_s as Record<string, number> | undefined)?.five_hour])).toEqual([['warm', undefined, undefined, undefined], ['warm', 'no-fresh', ['five_hour:93'], 2400]])
})

test('AT-KW-58: vetoed, 150K, an agent open, five_hour at 93 fresh before the 49-min turn (change 2): no ping; the turn goes back as a job\'s hand-over, plugin idle compaction runs (rule band), no idle handoff turn', { options: MIN100K }, async ($, on) => {
  const w = world(on)
  w.storeSet('limit_deltas', { five_hour: [2] })
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  f.t0 = t0
  await until(w, t0, 45)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 93 }, { kind: 'seven_day', percentUsed: 30 }]
  await measured($, w)
  await until(w, t0, 60)
  expect(f.at).toEqual([])
  expect(w.rowsOf('keep_warm_start').length).toBe(0)
  expect(ic(w).map(r => [r.at, r.tokens, r.rule])).toEqual([['timer', 150000, 'band']])
  expect([selfCompacts(w), w.submits.length]).toEqual([1, 0])
})

test('AT-KW-58: native on, 150K, an agent open, five_hour at 93 fresh at the first ping (change 2): no fork at 50; the 55.5-min check goes back as a job\'s hand-over and compacts (not the `small` skip)', { options: MIN100K }, async ($, on) => {
  const w = world(on, {})
  w.storeSet('limit_deltas', { five_hour: [2] })
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  f.t0 = t0
  await until(w, t0, 49)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 93 }, { kind: 'seven_day', percentUsed: 30 }]
  await measured($, w)
  await until(w, t0, 60)
  expect(f.at).toEqual([])
  expect(ic(w).map(r => [r.at, r.tokens, r.rule])).toEqual([['check', 150000, 'band']])
  expect(skips(w).filter(s => s[0] === 'small')).toEqual([])
  expect([selfCompacts(w), w.submits.length]).toEqual([1, 0])
})

test('AT-KW-58: only a background shell open, five_hour at 93 (fresh, change 0): rule no-job, no compaction', { options: ON }, async ($, on) => {
  const w = world(on)
  w.agents = []
  w.storeSet('limit_deltas', { five_hour: [0] })
  const f = forks(on, w)
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await stopHook($, { background_tasks: [{ id: 'bsh1', type: 'shell', status: 'running', description: 'x' }] })
  await w.turnEnd($)
  const t0 = w.clock.now()
  f.t0 = t0
  await until(w, t0, 60)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 93 }]
  await until(w, t0, 95)
  await measured($, w)
  await until(w, t0, 101)
  expect(f.at).toEqual([50])
  expect(nearStops(w)).toEqual([['near-limit', true, 'no-job']])
  expect(nearSkips(w)).toEqual([['compact', 'no-job']])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-59: five_hour at 93 resets at 105 min, before the ping\'s 58-min bound: the ping waits for the reset (106), then warms on; the cutoff later hands over', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 93, resetsAt: new Date(t0 + 105 * MIN).toISOString() } as never, { kind: 'seven_day', percentUsed: 30 }]
  await until(w, t0, 95)
  await w.measure($)
  await until(w, t0, 105)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([])
  // 0.1.8: the wait's row says when the ping is due (the cache state's next_due_at reads it).
  expect(w.rowsOf('keep_warm_wait').map(r => [r.n, r.gap_s, r.next_s, r.windows, r.rule])).toEqual([[1, 6000, 360, ['five_hour:93', 'seven_day:30'], 'no-delta']])
  await until(w, t0, 107)
  expect(f.at).toEqual([50, 106])
  expect(pings(w)).toEqual([['warm', 1], ['warm', 2]])
  await until(w, t0, 160)
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-59: five_hour at 93 resets at 110 min, past the held compaction\'s 58-min bound (108): stop near-limit at 100 (rule no-delta: no compaction change measured), no wait', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 93, resetsAt: new Date(t0 + 110 * MIN).toISOString() } as never]
  await until(w, t0, 95)
  await w.measure($)
  await until(w, t0, 120)
  expect(f.at).toEqual([50])
  expect(nearStops(w)).toEqual([['near-limit', true, 'no-delta']])
})

test('AT-KW-60: native on, keep-warm off, agents running, five_hour at 95, fresh at the 55.5-min check, change 1: plugin idle compaction runs in the band', { options: { ...ON, keep_warm_hours: 0 } }, async ($, on) => {
  const w = world(on, {})
  w.storeSet('limit_deltas', { five_hour: [1] })
  await w.start($)
  const t0 = await humanTurn($, w)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 95 }, { kind: 'seven_day', percentUsed: 30 }]
  await until(w, t0, 50)
  await measured($, w)
  await until(w, t0, 57)
  expect(ic(w).map(r => [r.at, r.agents, r.rule])).toEqual([['check', 1, 'band']])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-60: no job open, five_hour at 92, fresh, change 0: plugin idle compaction skips near-limit (rule no-job)', { options: { ...ON, keep_warm_hours: 0 } }, async ($, on) => {
  const w = world(on)
  w.agents = []
  w.storeSet('limit_deltas', { five_hour: [0] })
  await w.start($)
  const t0 = await humanTurn($, w)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 92 }]
  await until(w, t0, 50)
  await measured($, w)
  await until(w, t0, 57)
  expect(nearSkips(w)).toEqual([['compact', 'no-job']])
  expect(selfCompacts(w)).toBe(0)
})

test('AT-KW-60: a plugin compaction logs the plan windows before and after it (pct_before, pct_after) and stores their change per kind', { options: { ...ON, keep_warm_hours: 0 } }, async ($, on) => {
  const w = world(on)
  w.agents = []
  const before = [{ kind: 'five_hour', percentUsed: 40 }, { kind: 'seven_day', percentUsed: 10 }, { kind: 'spend_limit', percentUsed: 5 }]
  const after = [{ kind: 'five_hour', percentUsed: 43 }, { kind: 'seven_day', percentUsed: 10 }, { kind: 'spend_limit', percentUsed: 6 }]
  Object.defineProperty(w, 'rateLimits', { configurable: true, get() { return w.compacts.length > 0 ? after : before }, set() {} })
  await w.start($)
  const t0 = await humanTurn($, w)
  await until(w, t0, 56)
  expect(selfCompacts(w)).toBe(1)
  const row = w.rowsOf('compacted').find(r => r.skip === null)
  expect([row?.pct_before, row?.pct_after]).toEqual([{ five_hour: 40, seven_day: 10 }, { five_hour: 43, seven_day: 10 }])
  expect(w.storeGet('limit_deltas')).toEqual({ five_hour: [3], seven_day: [0] })
})

test('AT-KW-61 (0.1.7 item 4): after a first-ping fork-miss the cache is cold until the next main request: the compaction skips fork-miss; the next gap, after a main request, compacts as armed', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w, i => ({ isAnswered: true, text: 'OK', usage: i === 0 ? COLD : WARM }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 60)
  expect(skips(w)).toEqual([['fork-miss', 'compact']])
  const t1 = await requestTurn($, w)
  w.agents = []
  await until(w, t1, 60)
  expect(ic(w).map(r => r.at)).toEqual(['timer'])
  expect(selfCompacts(w)).toBe(1)
})

test('AT-KW-61 (0.1.7 item 4): a fork-miss beside a window in the band (five_hour 95, fresh, change 1, agents running): the check skips fork-miss, not compacting a cold cache', { options: ON }, async ($, on) => {
  const w = world(on, {})
  w.storeSet('limit_deltas', { five_hour: [1] })
  const f = forks(on, w, () => ({ isAnswered: true, text: 'OK', usage: COLD }))
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 51)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 95 }, { kind: 'seven_day', percentUsed: 30 }]
  await measured($, w)
  await until(w, t0, 57)
  expect(f.at).toEqual([50])
  expect(stops(w)).toEqual([['fork-miss', false, 0]])
  expect(skips(w)).toEqual([['fork-miss', 'check']])
  expect(selfCompacts(w)).toBe(0)
})

// ---- A reading counts until its window resets (the share only grows until then), however
// old: an idle gap refreshes nothing (a keep-warm fork does not update the reading).
const DAY = 24 * 60 * MIN

test('D88-06: the live scenario: an agent open, seven_day at 99 resetting in 3 days, read 20 min before the second ping: it still counts: stop near-limit (rule cap) with the hand-over, its age logged; the handed-back compaction skips near-limit with it', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = await bandGap($, on, w, [{ kind: 'five_hour', percentUsed: 20 }, { kind: 'seven_day', percentUsed: 99, resetsAt: new Date(w.clock.now() + 3 * DAY).toISOString() } as never], 80)
  expect(f.at).toEqual([50])
  expect(nearStops(w)).toEqual([['near-limit', true, 'cap']])
  expect(w.rowsOf('keep_warm_stop').map(r => [r.windows, (r.usage_age_s as Record<string, number>).seven_day])).toEqual([[['five_hour:20', 'seven_day:99'], 1200]])
  expect(nearSkips(w)).toEqual([['compact', 'cap']])
  expect(selfCompacts(w)).toBe(0)
})

test('D88-07: a reading past its reset counts for nothing: an agent open, five_hour at 99 read 20 min before the ping, resetting at 105 min: the ping waits for the reset (106), then warms', { options: ON }, async ($, on) => {
  const w = world(on)
  const at = w.clock.now()
  const f = await bandGap($, on, w, [{ kind: 'five_hour', percentUsed: 99, resetsAt: new Date(at + 105 * MIN).toISOString() } as never, { kind: 'seven_day', percentUsed: 30 }], 80)
  expect(f.at).toEqual([50])
  expect(w.rowsOf('keep_warm_wait').map(r => [r.n, r.next_s, r.windows, r.rule])).toEqual([[1, 360, ['five_hour:99', 'seven_day:30'], 'cap']])
  await until(w, f.t0, 107)
  expect(f.at).toEqual([50, 106])
  expect(pings(w)).toEqual([['warm', 1], ['warm', 2]])
  expect(nearStops(w)).toEqual([])
})

test('D88-08 (the earlier rule kept): going above 90 still needs a fresh reading: an agent open, five_hour at 93 (change 2) resetting in 4 h, read 20 min before the ping: no band: stop near-limit (rule stale) with the hand-over; the compaction skips with it', { options: ON }, async ($, on) => {
  const w = world(on)
  w.storeSet('limit_deltas', { five_hour: [2] })
  const f = await bandGap($, on, w, [{ kind: 'five_hour', percentUsed: 93, resetsAt: new Date(w.clock.now() + 240 * MIN).toISOString() } as never], 80)
  expect(f.at).toEqual([50])
  expect(nearStops(w)).toEqual([['near-limit', true, 'stale']])
  expect(nearSkips(w)).toEqual([['compact', 'stale']])
  expect(selfCompacts(w)).toBe(0)
})

for (const c of [
  { name: 'the context fill', changed: ['context'] },
  { name: 'the cost', changed: ['cost'] },
  { name: 'the context fill and the cost', changed: ['context', 'cost'] },
  { name: 'the rate limits beside the context fill (a window moved a point)', changed: ['context', 'rateLimits'], move: true, rule: 'band', compacts: 1 },
]) {
  test(`AT-KW-62: an agent open, five_hour at 93 (change 2, resetting in 4 h) refreshed at 60 min; at 95 a measure names ${c.name}: ${c.rule === 'band' ? 'the reading is fresh, the band holds' : 'the reading keeps its time (41 min old at the ping): no band, stop near-limit (rule stale)'}`, { options: ON }, async ($, on) => {
    const w = world(on)
    w.storeSet('limit_deltas', { five_hour: [2] })
    const f = forks(on, w)
    await w.start($)
    const t0 = await humanTurn($, w)
    f.t0 = t0
    await until(w, t0, 60)
    const R = new Date(w.clock.now() + 240 * MIN).toISOString()
    w.rateLimits = [{ kind: 'five_hour', percentUsed: 93, resetsAt: R } as never, { kind: 'seven_day', percentUsed: 30 }]
    await measured($, w)
    await until(w, t0, 95)
    w.tokens = (w.tokens ?? 0) + 1000
    if (c.move) w.rateLimits = [{ kind: 'five_hour', percentUsed: 94, resetsAt: R } as never, { kind: 'seven_day', percentUsed: 30 }]
    await $.session.measure({ context: { tokens: w.tokens, window: 1000000 }, rateLimits: w.rateLimits, changed: c.changed } as never)
    await w.settle()
    await until(w, t0, 101)
    expect(f.at).toEqual([50])
    expect(nearStops(w)).toEqual([['near-limit', true, c.rule ?? 'stale']])
    expect(selfCompacts(w)).toBe(c.compacts ?? 0)
  })
}

test('KW-PING-S (0.1.9): the start row names the gap\'s ping interval (ping_s, 3000 s), which the cache state\'s next_due_at follows', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 51)
  expect(f.at).toEqual([50])
  expect(w.rowsOf('keep_warm_start').map(r => [r.gap_s, r.ping_s])).toEqual([[3000, 3000]])
})

test('KW-PING-S (0.1.9): under STORE_TEST_IDLE_CACHE_S=600 the first ping comes 500 s into the gap, and the start row says ping_s 500', { options: ON }, async ($, on) => {
  const w = world(on)
  w.env = { STORE_TEST_MODE: '1', STORE_TEST_IDLE_CACHE_S: '600' }
  w.stage = 'file'
  const f = forks(on, w)
  await w.start($)
  await humanTurn($, w)
  await w.advance(501 * 1000)
  expect(f.at.length).toBe(1)
  expect(w.rowsOf('keep_warm_start').map(r => [r.gap_s, r.ping_s])).toEqual([[500, 500]])
})

// ---- 0.1.11: what keep-warm did, readable from the log and the cache state. Every reason an
// armed gap does not warm writes one refused stop row; a slow or late fork is `late` and stops
// the gap `missed`; a `keep_warm_send` row goes out before each fork, so a status line can show
// a ping in flight.

/** The refused stop rows: [why, pings, gap_s, handover, refused]. */
const offRows = (w: World) => w.rowsOf('keep_warm_stop').filter(r => r.refused === true).map(r => [r.why, r.pings, r.gap_s, r.handover, r.refused])

test('KW-OFF-01 (0.1.11): no job open: the 50-min ping refuses keep-warm (no-jobs) with one refused stop row, no start row or fork; nothing more in the gap', { options: ON }, async ($, on) => {
  const w = world(on)
  w.agents = []
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 51)
  expect(f.at).toEqual([])
  expect(offRows(w)).toEqual([['no-jobs', 0, 3000, false, true]])
  expect(w.rowsOf('keep_warm_start').length).toBe(0)
  await until(w, t0, 120)
  expect([f.at, offRows(w).length, w.rowsOf('keep_warm_send').length]).toEqual([[], 1, 0])
  expect(selfCompacts(w)).toBe(1)
})

test('KW-OFF-02 (0.1.11): the cache is the five-minute one: the gap refuses ttl-5m with one refused stop row, no fork', { options: ON }, async ($, on) => {
  const w = world(on, { ...NATIVE_OFF, promptCacheTtl: '5m' })
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 120)
  expect(f.at).toEqual([])
  expect(offRows(w).map(r => [r[0], r[1], r[3]])).toEqual([['ttl-5m', 0, false]])
})

test('KW-OFF-03 (0.1.11): a usage window at 95% before the first ping: the refused stop row names near-limit, the windows and the rule', { options: ON }, async ($, on) => {
  const w = world(on)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 95 }, { kind: 'seven_day', percentUsed: 30 }]
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 45)
  await w.measure($)
  await until(w, t0, 120)
  expect(f.at).toEqual([])
  const r = w.rowsOf('keep_warm_stop')
  expect(r.map(x => [x.why, x.pings, x.refused, x.windows])).toEqual([['near-limit', 0, true, ['five_hour:95', 'seven_day:30']]])
  expect(typeof r[0]?.rule).toBe('string')
})

test('KW-OFF-04 (0.1.11): keep_warm_hours 0.5: the cutoff before the first ping is a refused stop row too', { options: { ...ON, keep_warm_hours: 0.5 } }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 56)
  expect(f.at).toEqual([])
  expect(offRows(w)).toEqual([['cutoff', 0, 3000, false, true]])
})

test('KW-OFF-05 (0.1.11): a gap that warmed and then stops writes its stop row without the refused mark', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 150)
  expect(w.rowsOf('keep_warm_stop').map(r => [r.why, 'refused' in r])).toEqual([['cutoff', false]])
})

test('KW-SEND-01 (0.1.11): each ping writes keep_warm_send {n, gap_s, since_s} before its fork, then its result row', { options: ON }, async ($, on) => {
  const w = world(on)
  const seen: number[] = []
  let t0 = 0
  on('model.fork', () => {
    seen.push(w.rowsOf('keep_warm_send').length)
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 101)
  expect(seen).toEqual([1, 2])
  expect(w.rowsOf('keep_warm_send').map(r => [r.n, r.gap_s, r.since_s])).toEqual([[0, 3000, 3000], [1, 6000, 3000]])
  const order = w.rows.filter(r => r.ev === 'keep_warm_send' || r.ev === 'keep_warm_ping').map(r => r.ev)
  expect(order).toEqual(['keep_warm_send', 'keep_warm_ping', 'keep_warm_send', 'keep_warm_ping'])
})

test('KW-LATE-01 (0.1.11): a fork that takes 3 min (100:00 to 103:00) and reads the cache: result late, not counted, stop missed with no hand-over; the held compaction is dropped', { options: ON }, async ($, on) => {
  const w = world(on)
  let t0 = 0
  on('model.fork', async () => {
    const m = (w.clock.now() - t0) / MIN
    if (m >= 99) await w.clock.sleep(3 * MIN)
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 150)
  expect(pings(w)).toEqual([['warm', 1], ['late', 1]])
  expect(w.rowsOf('keep_warm_ping')[1]?.ms).toBe(3 * MIN)
  expect(stops(w)).toEqual([['missed', false, 1]])
  expect(skips(w)).toEqual([['keep-warm', 'compact']])
  expect([ic(w).length, selfCompacts(w)]).toEqual([0, 0])
})

test('KW-LATE-02 (0.1.11): a fork under 2 min that ends past the last warm request plus 58 min (a retry from 57:30 to 59:00): result late, stop missed', { options: { ...ON, idle_compact: 'false' } }, async ($, on) => {
  const w = world(on, {})
  let t0 = 0
  on('model.fork', async () => {
    const m = (w.clock.now() - t0) / MIN
    await w.clock.sleep(m >= 57 ? 90000 : 15000)
    return { value: m >= 57 ? { isAnswered: true, text: 'OK', usage: WARM } : OVERLOADED } as never
  })
  t0 = await checkGap($, w)
  await until(w, t0, 70)
  expect(pings(w).at(-1)).toEqual(['late', 0])
  expect(stops(w)).toEqual([['missed', false, 0]])
  expect(w.submits.length).toBe(0)
})

test('KW-LATE-03 (0.1.11): a 90-s fork well inside the bound stays warm', { options: ON }, async ($, on) => {
  const w = world(on)
  let t0 = 0
  on('model.fork', async () => {
    await w.clock.sleep(90000)
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 52)
  expect(pings(w)).toEqual([['warm', 1]])
  expect(stops(w)).toEqual([])
})

test('KW-LATE-04 (0.1.11): the 2-min bound is real time, not test-seam-scaled: under STORE_TEST_IDLE_CACHE_S=600 a 30-s fork stays warm', { options: ON }, async ($, on) => {
  const w = world(on)
  w.env = { STORE_TEST_MODE: '1', STORE_TEST_IDLE_CACHE_S: '600' }
  w.stage = 'file'
  on('model.fork', async () => {
    await w.clock.sleep(30000)
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  await humanTurn($, w)
  await w.advance(540 * 1000)
  expect(pings(w)).toEqual([['warm', 1]])
  expect(stops(w)).toEqual([])
})

test('KW-LATE-05 (0.1.11): a slow api-error (150 s at the first ping) keeps its class and is tried again a minute later; the gap warms on, not `missed`', { options: ON }, async ($, on) => {
  const w = world(on)
  let t0 = 0
  let n = 0
  on('model.fork', async () => {
    if (n++ === 0) {
      await w.clock.sleep(150000)
      return { value: OVERLOADED } as never
    }
    return { value: { isAnswered: true, text: 'OK', usage: WARM } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 105)
  expect(pings(w)).toEqual([['api-error', 0], ['warm', 1], ['warm', 2]])
  expect(w.rowsOf('keep_warm_ping')[0]?.ms).toBe(150000)
  expect(stops(w)).toEqual([])
})

test('KW-LATE-06 (0.1.11): a slow fork that missed the main prefix (3 min, cold read) stays fork-miss, not late: stop fork-miss with no hand-over', { options: ON }, async ($, on) => {
  const w = world(on)
  let t0 = 0
  on('model.fork', async () => {
    await w.clock.sleep(3 * MIN)
    return { value: { isAnswered: true, text: 'OK', usage: COLD } } as never
  })
  await w.start($)
  t0 = await humanTurn($, w)
  await until(w, t0, 60)
  expect(pings(w)).toEqual([['fork-miss', 0]])
  expect(stops(w)).toEqual([['fork-miss', false, 0]])
  expect(selfCompacts(w)).toBe(0)
})

test('KW-OFF-06 (0.1.11): in the limit band with a job open before the first ping, the refused stop row says the record goes back (handover true)', { options: MIN100K }, async ($, on) => {
  const w = world(on)
  w.storeSet('limit_deltas', { five_hour: [2] })
  const f = forks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w, 150000)
  f.t0 = t0
  await until(w, t0, 45)
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 93 }, { kind: 'seven_day', percentUsed: 30 }]
  await measured($, w)
  await until(w, t0, 60)
  expect(f.at).toEqual([])
  expect(offRows(w).map(r => [r[0], r[1], r[3]])).toEqual([['near-limit', 0, true]])
  expect(ic(w).map(r => [r.at, r.rule])).toEqual([['timer', 'band']])
})

// ---- 0.1.13: the native window. Claude Code compacts a 200K+ conversation on the one-hour cache
// 54:00 after its last main request (never later than 55:00, no retry), and a ping does not move
// that timer: with its idle compaction on or unreadable and the context at its idle minimum or
// more, the first ping comes at 55:15, and only when nothing compacted.

/** Every fork's clock minute since `t0` (exact), answered by `answer` (by call order). */
function exactForks(on: On, w: World, answer: (i: number) => Answer = () => ({ isAnswered: true, text: 'OK', usage: WARM })): { at: number[]; t0: number } {
  const out = { at: [] as number[], t0: 0 }
  on('model.fork', () => {
    out.at.push((w.clock.now() - out.t0) / MIN)
    return { value: answer(out.at.length - 1) } as never
  })
  return out
}

const firsts = (w: World, ev: string) => w.rowsOf(ev).map(r => [r.first_due_s, r.first_why])

/** A person's turn with one main request (`turn.step`, the anchor native counts from), ending at `tokens`; the clock at its end. */
async function n55Turn($: Engine, w: World, tokens: number): Promise<number> {
  await w.userTurn($)
  await w.step($)
  w.tokens = tokens
  await w.turnEnd($)
  return w.clock.now()
}

test('KW-N55-01 (0.1.13): native on, 203K, an agent running: no fork before 55:15; one at 55:15 comes back warm; the check waits; the next ping 50 min after it', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = exactForks(on, w)
  await w.start($)
  const t0 = await n55Turn($, w, 203000)
  f.t0 = t0
  await until(w, t0, 55.2)
  expect(f.at).toEqual([])
  expect(w.rowsOf('keep_warm_send').length).toBe(0)
  await until(w, t0, 57)
  expect(f.at).toEqual([55.25])
  expect(pings(w)).toEqual([['warm', 1]])
  expect(w.rowsOf('keep_warm_start').map(r => [r.gap_s, r.ping_s, r.first_due_s, r.first_why])).toEqual([[3315, 3000, 3315, 'native-window']])
  expect(skips(w)).toEqual([['keep-warm', 'check']])
  expect(selfCompacts(w)).toBe(0)
  await until(w, t0, 106)
  expect(f.at).toEqual([55.25, 105.25])
})

for (const c of [
  // Done before 55:15: refused, no start row.
  { name: 'done at 54:40', doneAt: 54 + 40 / 60, stop: [['compacted', 0, false, true, 3315, 'native-window']] },
  // Under way at 55:15: the ping waits a minute (busy); the check at 55:30 begins the gap and is held; the retry at 56:15 finds it done.
  { name: 'still running at 55:15 (done at 55:50)', doneAt: 55 + 50 / 60, stop: [['compacted', 0, false, undefined, undefined, undefined]] },
  // Under way to past the 58-min bound: no fork ever, the gap stops missed there.
  { name: 'still running past the 58-min bound (done at 58:30)', doneAt: 58.5, stop: [['missed', 0, false, undefined, undefined, undefined]] },
]) {
  test(`KW-N55-02 (0.1.13): native on, 203K: Claude Code's idle compaction dispatched at 54:00, ${c.name}: no fork while it runs or after it`, { options: ON }, async ($, on) => {
    const w = world(on, {})
    const f = exactForks(on, w)
    await w.start($)
    const t0 = await n55Turn($, w, 203000)
    f.t0 = t0
    await until(w, t0, 54)
    let release: () => void = () => undefined
    w.compactGate = new Promise<void>(r => { release = r })
    const p = $.session.compact({ trigger: 'auto', messages: [{ role: 'user', text: 'hello', toolUses: [] }] } as never)
    await until(w, t0, c.doneAt)
    release()
    await p
    await w.settle()
    await until(w, t0, 70)
    expect(f.at).toEqual([])
    expect(w.rowsOf('keep_warm_send').length).toBe(0)
    expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.pings, r.handover, r.refused, r.first_due_s, r.first_why])).toEqual(c.stop)
    expect([ic(w).length, selfCompacts(w)]).toEqual([0, 0])
  })
}

test('KW-N55-09 (0.1.13): native on, 203K, an agent running: Claude Code\'s idle compaction dispatched at 54:00 fails at 55:40: no fork while it runs, the ping at 56:15 warms the gap, the check is held, the next ping at 106:15', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = exactForks(on, w)
  await w.start($)
  const t0 = await n55Turn($, w, 203000)
  f.t0 = t0
  await until(w, t0, 54)
  let release: () => void = () => undefined
  w.compactGate = new Promise<void>(r => { release = r })
  w.compactMode = 'reject'
  const p = $.session.compact({ trigger: 'auto', messages: [{ role: 'user', text: 'hello', toolUses: [] }] } as never).catch(() => undefined)
  await until(w, t0, 55 + 40 / 60)
  expect(f.at).toEqual([])
  release()
  await p
  w.compactMode = 'ok'
  await w.settle()
  await until(w, t0, 130)
  expect(f.at).toEqual([56.25, 106.25])
  expect(pings(w)).toEqual([['warm', 1], ['warm', 2]])
  expect(w.rowsOf('keep_warm_start').length).toBe(1)
  expect(stops(w)).toEqual([])
  expect(skips(w)).toEqual([['keep-warm', 'check']])
})

test('KW-N55-10 (0.1.13): native on, 203K, no main request seen in this load (a reload during the turn): the turn end anchors the gap, so the first ping stays at 50 (default)', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = exactForks(on, w)
  await w.start($)
  const t0 = await humanTurn($, w, 203000)
  f.t0 = t0
  await until(w, t0, 57)
  expect(f.at).toEqual([50])
  expect(firsts(w, 'keep_warm_start')).toEqual([[3000, 'default']])
})

test('KW-N55-03 (0.1.13): native on, 203K: the first ping fails (an API error each time): retries at 56:15 and 57:15, then the deadline path (stop deadline, the held check compacts while warm)', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = exactForks(on, w, () => OVERLOADED)
  await w.start($)
  const t0 = await n55Turn($, w, 203000)
  f.t0 = t0
  await until(w, t0, 70)
  expect(f.at).toEqual([55.25, 56.25, 57.25])
  expect(pings(w)).toEqual([['api-error', 0], ['api-error', 0], ['api-error', 0]])
  expect(stops(w)).toEqual([['deadline', true, 0]])
  expect(skips(w)).toEqual([['keep-warm', 'check']])
  expect(ic(w).map(r => [r.at, r.agents])).toEqual([['check', 1]])
  expect(selfCompacts(w)).toBe(1)
})

test('KW-N55-04 (0.1.13): native on, 203K, the turn ends 110 s after its last request (the check at 57:20): the last retry at 57:15 fails with no record held yet: stop deadline, and the check then runs on its own', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = exactForks(on, w, () => OVERLOADED)
  await w.start($)
  await w.userTurn($)
  await w.step($)
  const t0 = w.clock.now()
  f.t0 = t0
  await w.advance(110000)
  w.tokens = 203000
  await w.turnEnd($)
  await until(w, t0, 70)
  expect(f.at).toEqual([55.25, 56.25, 57.25])
  expect(stops(w)).toEqual([['deadline', false, 0]])
  expect(skips(w)).toEqual([])
  expect(ic(w).map(r => [r.at, r.agents])).toEqual([['check', 1]])
  expect(selfCompacts(w)).toBe(1)
})

const n55Defaults: { name: string; policy: Record<string, unknown>; tokens: number; env: Record<string, string> }[] = [
  { name: '197K (below Claude Code\'s idle minimum)', policy: {}, tokens: 197000, env: {} },
  { name: 'CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS 300000 at 260K', policy: {}, tokens: 260000, env: { CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS: '300000' } },
  { name: 'native vetoed ("idleCompaction": false) at 260K', policy: NATIVE_OFF, tokens: 260000, env: {} },
  { name: 'automatic compaction off at 260K', policy: { autoCompactEnabled: false }, tokens: 260000, env: {} },
]
for (const c of n55Defaults) {
  test(`KW-N55-05 (0.1.13): ${c.name}: the first ping at 50 as before (first_why default)`, { options: { ...ON, idle_handoff_min_tokens: 100000 } }, async ($, on) => {
    const w = world(on, c.policy)
    w.env = { ...w.env, ...c.env }
    const f = exactForks(on, w)
    await w.start($)
    const t0 = await n55Turn($, w, c.tokens)
    f.t0 = t0
    await until(w, t0, 101)
    expect(f.at).toEqual([50, 100])
    expect(firsts(w, 'keep_warm_start')).toEqual([[3000, 'default']])
  })
}

test('KW-N55-06 (0.1.13): native unreadable (settings reads fail) at 203K: the first ping at 55:15 too', { options: ON }, async ($, on) => {
  const w = world(on, {})
  w.settingsThrow = true
  const f = exactForks(on, w)
  await w.start($)
  const t0 = await n55Turn($, w, 203000)
  f.t0 = t0
  await until(w, t0, 57)
  expect(f.at).toEqual([55.25])
  expect(firsts(w, 'keep_warm_start')).toEqual([[3315, 'native-window']])
})

test('KW-N55-07 (0.1.13): native on, 203K, the five-minute cache (promptCacheTtl 5m): unchanged, refused ttl-5m at 50', { options: ON }, async ($, on) => {
  const w = world(on, { promptCacheTtl: '5m' })
  const f = exactForks(on, w)
  await w.start($)
  const t0 = await n55Turn($, w, 203000)
  f.t0 = t0
  await until(w, t0, 60)
  expect(f.at).toEqual([])
  expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.gap_s, r.refused, r.first_due_s, r.first_why])).toEqual([['ttl-5m', 3000, true, 3000, 'default']])
})

test('KW-N55-08 (0.1.13): the native-window first ping is after native\'s last start (55:00) and leaves two retries inside the 58-min bound', () => {
  expect(KEEP_WARM_NATIVE_MS).toBe(55.25 * MIN)
  expect(KEEP_WARM_NATIVE_MS > 55 * MIN).toBe(true)
  expect(KEEP_WARM_NATIVE_MS + 2 * MIN < KEEP_WARM_LATEST_MS).toBe(true)
})

for (const c of [
  { name: 'during the start row (begin)', row: 'keep_warm_start', sends: 0 },
  { name: 'during the send row', row: 'keep_warm_send', sends: 1 },
]) {
  test(`KW-N55-11 (0.1.13): native on, 203K: Claude Code's idle compaction dispatched ${c.name} of the 55:15 ping: no fork beside it; done at 55:50, the retry at 56:15 stops compacted`, { options: ON }, async ($, on) => {
    const w = world(on, {})
    const f = exactForks(on, w)
    let release: () => void = () => undefined
    let p: Promise<unknown> | undefined
    w.atHelper = async (sub, args) => {
      if (sub !== 'log' || p !== undefined || !args.some(a => a.includes(`"ev":"${c.row}"`))) return
      w.compactGate = new Promise<void>(r => { release = r })
      p = $.session.compact({ trigger: 'auto', messages: [{ role: 'user', text: 'hello', toolUses: [] }] } as never).catch(() => undefined)
      for (let i = 0; i < 10; i++) await Promise.resolve()
    }
    await w.start($)
    const t0 = await n55Turn($, w, 203000)
    f.t0 = t0
    await until(w, t0, 55 + 50 / 60)
    expect(p).toBeDefined()
    release()
    await p
    await w.settle()
    await until(w, t0, 70)
    expect(f.at).toEqual([])
    expect(w.rowsOf('keep_warm_send').length).toBe(c.sends)
    expect(w.rowsOf('keep_warm_stop').map(r => [r.why, r.pings])).toEqual([['compacted', 0]])
  })
}

test('KW-N55-12 (0.1.13): native on, 203K, an agent running, keep_warm_hours 2 (AT-KW-04 on the native window): pings at 55:15 and 105:15, the cutoff at the next due (155:15), the check compacts while warm', { options: ON }, async ($, on) => {
  const w = world(on, {})
  const f = exactForks(on, w)
  await w.start($)
  const t0 = await n55Turn($, w, 203000)
  f.t0 = t0
  await until(w, t0, 57)
  expect(skips(w)).toEqual([['keep-warm', 'check']])
  await until(w, t0, 155)
  expect(f.at).toEqual([55.25, 105.25])
  expect(stops(w)).toEqual([])
  expect(selfCompacts(w)).toBe(0)
  await until(w, t0, 156)
  expect(stops(w)).toEqual([['cutoff', true, 2]])
  expect(w.rowsOf('keep_warm_stop').map(r => r.gap_s)).toEqual([9315])
  expect(ic(w).map(r => [r.at, r.gap_s, r.agents])).toEqual([['check', 9315, 1]])
  expect(selfCompacts(w)).toBe(1)
})

// ---- Another account's limit (a proxy that spreads requests over accounts): a session's readings of
// one refresh are one account's, and a kind the own one does not report never stops it (limits.ts).

/** Another session's readings of one refresh, `ago` seconds before now; a reset in seconds from now. */
const other = (w: World, sid8: string, ago: number, ...ws: [string, number, number][]) => {
  const now = Math.floor(w.clock.now() / 1000)
  return ws.map(([kind, pct, resets]) => ({ kind, pct, resets_at: now + resets, at: now - ago, src: 'plugin', sid8 }))
}
const DAY_S = 86400
/** Own windows that reset `s` seconds from now. */
const own = (w: World, ...ws: [string, number, number][]) => ws.map(([kind, percentUsed, s]) => ({ kind, percentUsed, resetsAt: new Date(w.clock.now() + s * 1000).toISOString() })) as never as World['rateLimits']

test('AT-KW-63: the live scenario: the own account reports seven_day 7 alone, another account\'s session five_hour 99: keep-warm starts and goes on (rule split on its rows), no near-limit stop', { options: ON }, async ($, on) => {
  const w = world(on)
  const f = forks(on, w)
  w.rateLimits = own(w, ['seven_day', 7, 6 * DAY_S])
  w.usageEntries = [...other(w, '5e55a002', 7200, ['five_hour', 99, 4 * 3600], ['seven_day', 89, 4 * DAY_S]), ...other(w, '5e55a003', 60, ['seven_day', 12, 6 * DAY_S])]
  await w.start($)
  const t0 = await humanTurn($, w)
  f.t0 = t0
  await until(w, t0, 101)
  expect(f.at).toEqual([50, 100])
  expect(w.rowsOf('keep_warm_start').length).toBe(1)
  expect(stops(w)).toEqual([])
  expect(w.rowsOf('keep_warm_ping').map(r => [r.result, r.rule, r.windows])).toEqual([['warm', 'split', ['seven_day:12', 'five_hour:99']], ['warm', 'split', ['seven_day:12', 'five_hour:99']]])
})

for (const c of [
  { name: 'another account that does not report five_hour has room: no wait for the reset, the ping goes', week: 6 * DAY_S, at: [50, 100], waits: 0 },
  { name: 'the other session is on the same account (the same seven_day reset): the ping waits for the reset', week: 3 * DAY_S, at: [50], waits: 1 },
]) {
  test(`AT-KW-64: an agent open, the own five_hour at 99 resetting at 105 min; ${c.name}`, { options: ON }, async ($, on) => {
    const w = world(on)
    w.usageEntries = other(w, '5e55a002', 60, ['seven_day', 14, c.week])
    const f = await bandGap($, on, w, own(w, ['five_hour', 99, 105 * 60], ['seven_day', 20, 3 * DAY_S]), 80)
    expect(f.at).toEqual(c.at)
    expect(w.rowsOf('keep_warm_wait').length).toBe(c.waits)
    expect(nearStops(w)).toEqual([])
  })
}

test('AT-KW-65: the own five_hour at 99 resetting in 5 h and every other account that reports it at the limit: stop near-limit (rule cap), as before', { options: ON }, async ($, on) => {
  const w = world(on)
  w.rateLimits = own(w, ['five_hour', 20, 5 * 3600], ['seven_day', 20, 3 * DAY_S])
  w.usageEntries = other(w, '5e55a002', 60, ['five_hour', 98, 5 * 3600 - 600], ['seven_day', 14, 6 * DAY_S])
  const f = await bandGap($, on, w, own(w, ['five_hour', 99, 5 * 3600], ['seven_day', 20, 3 * DAY_S]), 80)
  expect(f.at).toEqual([50])
  expect(nearStops(w)).toEqual([['near-limit', true, 'cap']])
})

for (const c of [
  { name: 'another account', week: 4 * DAY_S, at: [50, 100], stops: [] },
  { name: 'the own account (the same seven_day reset)', week: 6 * DAY_S, at: [50], stops: [['near-limit', true, 'cap']] },
]) {
  test(`AT-KW-66: the own five_hour resets at 60 min; from 80 min a session of ${c.name} reads the new five_hour at 99: ${c.stops.length > 0 ? 'stop near-limit (rule cap)' : 'the next ping goes'}`, { options: ON }, async ($, on) => {
    const w = world(on)
    const f = forks(on, w)
    w.rateLimits = own(w, ['five_hour', 60, 3600], ['seven_day', 14, 6 * DAY_S])
    const now = Math.floor(w.clock.now() / 1000)
    await w.start($)
    const t0 = await humanTurn($, w)
    f.t0 = t0
    await until(w, t0, 80)
    w.usageEntries = other(w, '5e55a002', 60, ['five_hour', 99, 4 * 3600], ['seven_day', 20, 0]).map(e => (e.kind === 'seven_day' ? { ...e, resets_at: now + c.week } : e))
    await until(w, t0, 101)
    expect(f.at).toEqual(c.at)
    expect(nearStops(w)).toEqual(c.stops)
  })
}
