// Away digest phase 1: the
// work lane's Status from the summary, re-checked by code; finished or blocked lanes show the
// digest instead of continuing; the digest turn right after an idle compaction with nothing
// running (`idle_digest: submit`) or none (`return`, `off`); the re-check of later turns.
// `off` is the default of 0.1.1: no digest turn and no text asks for the
// full digest. The tests here pin `submit` unless they name a value (`test` below); the `off`
// tests at the end name it, or take the shipped default (`kitTest`).
import { expect, test as kitTest } from 'claude-code/testing'
import type { Engine, TestBody, TestOptions } from 'claude-code/testing'
import type { Tag } from '../../hooks/lib/assemble'
import { assemble, hasTag } from '../../hooks/lib/assemble'
import { DEFAULTS, parseOptions } from '../../hooks/lib/config'
import type { LaneFacts } from '../../hooks/lib/lane'
import { DIGEST_END_RE, LANE_BASIS_MAX, LANE_WHY_MAX, OFF_LINE_END_RE, asLaneFacts, digestLine, endedRows, laneBasis, laneFacts, laneLeft, laneNote, laneOf, measuredRunning, notifiedTasks, resultDigestLine, runningUnits, startsWork } from '../../hooks/lib/lane'
import type { Deps, PendingResume } from '../../hooks/lib/deps'
import { newState } from '../../hooks/lib/deps'
import { ARMED_FILE, pendingRecord } from '../../hooks/lib/resume'
import { SID_A, T0, WATCH, World, raiseCompact } from './harness.test'

/**
 * A kit test with `idle_digest: submit` unless its options name a value: these tests pin the
 * digest as built for `submit` and `return`, unchanged by the `off` default.
 */
function test(name: string, ...rest: readonly [TestBody] | readonly [TestOptions, TestBody]): void {
  const [o, body]: [TestOptions, TestBody] = rest.length === 1 ? [{}, rest[0]] : [rest[0], rest[1]]
  kitTest(name, { ...o, options: { idle_digest: 'submit', ...o.options } }, body)
}

const HAS = hasTag('resume-context', 'idle-done')
const M = { running: 0, midturn: false, nonok: false, driver: false }
const F: LaneFacts = { status: 'finished', todo: 0, done: 2, unmarked: 0, free: 0, onJob: 0, onUser: 0, elsewhere: false, listed: true, step1: 'none', gate: 'none', unstable: false }

// ---- the parser

test('laneFacts: Status word, step marks, Step 1 and a half-done step from the summary form', () => {
  const text = [
    '# LAB-42 — retry shipped',
    '## Resume here',
    'Status: hard-blocked (blocked: all left waits on the user; soft: a job still runs) · Acuity: watch · State: x (checkpoint: clean)',
    'Step 1: `git push` — for "ship it"',
    'Gate: protected-branch push · Don\'t: x',
    '## Next steps',
    '1. `git push` — done when the branch is on the remote · todo; gated: ask user: push (! git push)',
    '2. run the tests — done when green · done',
    '3. tidy the notes',
  ].join('\n')
  expect(laneFacts(text)).toEqual({ status: 'hard-blocked', todo: 1, done: 1, unmarked: 1, free: 0, onJob: 0, onUser: 1, elsewhere: false, listed: true, step1: 'set', gate: 'set', unstable: false })
  const inline = '## Resume here\nStatus: finished · Acuity: unstable · State: y\nStep 1: none\n## Next steps: 1. a — done when b · done 2. c — done when d · done\n'
  expect(laneFacts(inline)).toEqual({ status: 'finished', todo: 0, done: 2, unmarked: 0, free: 0, onJob: 0, onUser: 0, elsewhere: false, listed: true, step1: 'none', gate: 'missing', unstable: true })
  // An item's last mark counts, and only a mark that ends its words (`· done when` is not one); a
  // step marked todo with no gate, ask, pending answer or wait can run.
  const marks = '## Resume here\nStatus: soft-blocked\nStep 1: none\nGate: none · Don\'t: x\n## Next steps\n1. run the suite · done when green · todo\n' +
    '2. ask user: deploy (! make deploy) · todo\n3. wait for B-1 — done when it ends · todo; waits on B-1\n   if red → fix\n- pending answer: the table\n'
  // A wait on a job is held on the user, as on release-0.1.1b (the known limit of 0.1.1).
  expect(laneFacts(marks)).toEqual({ status: 'soft-blocked', todo: 3, done: 0, unmarked: 0, free: 1, onJob: 0, onUser: 2, elsewhere: false, listed: true, step1: 'none', gate: 'none', unstable: false })
  expect(laneFacts('## Resume here\nStatus: hard-blocked\nStep 1: ask user: push (! git push)\nGate: none\n').gate).toBe('set')
  expect(laneFacts('## Resume here\nStatus: finished\n## Next steps: see handoff\n')).toEqual(
    { status: 'finished', todo: 0, done: 0, unmarked: 0, free: 0, onJob: 0, onUser: 0, elsewhere: true, listed: true, step1: 'missing', gate: 'missing', unstable: false })
  expect(laneFacts('no form here').status).toBe(null)
  expect(laneFacts('## Resume here\nStatus: working · State: z (checkpoint: MID-STEP 2, remaining 3)\nStep 1: `x` | proposed\n').step1).toBe('proposed')
  expect(laneFacts('## Resume here\nStatus: working · State: z (checkpoint: MID-STEP 2, remaining 3)\n').unstable).toBe(true)
})

// ---- the rule: the summary's Status leads, code re-checks

test('laneOf: each Status word as read, and the code corrections toward work or a truer blocked label', () => {
  expect(laneOf(F, M)).toEqual({ lane: 'finished', source: 'status', why: "the summary's Status line" })
  expect(laneOf({ ...F, status: 'working', step1: 'set', todo: 1 }, M)).toEqual({ lane: 'working', source: 'status', why: "the summary's Status line" })
  expect(laneOf({ ...F, status: 'hard-blocked' }, M).lane).toBe('hard-blocked')
  expect(laneOf({ ...F, status: 'soft-blocked' }, { ...M, running: 1 }).lane).toBe('soft-blocked')
  // A finished lane with a job running or a step still to do keeps working.
  expect(laneOf(F, { ...M, running: 1 })).toEqual({ lane: 'working', source: 'recheck', why: 'the summary says finished, but a job still runs' })
  expect(laneOf({ ...F, todo: 1 }, M).lane).toBe('working')
  expect(laneOf({ ...F, step1: 'set' }, M).lane).toBe('working')
  // Hard-blocked with a job running is soft-blocked (something still runs).
  expect(laneOf({ ...F, status: 'hard-blocked' }, { ...M, running: 2 })).toEqual({ lane: 'soft-blocked', source: 'recheck', why: 'the summary says hard-blocked, but a job still runs' })
  // Never a stop the text did not ask for: mid-turn, a half-done step, a loop driver, no summary,
  // a summary not in the handoff form, work started after the block went out.
  expect(laneOf(F, { ...M, midturn: true }).lane).toBe('working')
  expect(laneOf({ ...F, unstable: true }, M).lane).toBe('working')
  expect(laneOf(F, { ...M, driver: true }).lane).toBe('working')
  expect(laneOf(undefined, M).lane).toBe('working')
  expect(laneOf(F, { ...M, nonok: true })).toEqual({ lane: 'working', source: 'recheck', why: 'the summary is not in the handoff form' })
  expect(laneOf({ ...F, status: 'hard-blocked' }, { ...M, superseded: true })).toEqual({ lane: 'working', source: 'recheck', why: 'work started after the summary' })
  // Finished needs every listed step marked done, Step 1 none (or proposed), the steps in the summary.
  expect(laneOf({ ...F, unmarked: 1 }, M).lane).toBe('working')
  expect(laneOf({ ...F, step1: 'missing' }, M).lane).toBe('working')
  expect(laneOf({ ...F, elsewhere: true }, M).lane).toBe('working')
  expect(laneOf({ ...F, step1: 'proposed' }, M).lane).toBe('finished')
  // A blocked Status with a step that can run is working; Step 1 behind a gate is not.
  for (const status of ['hard-blocked', 'soft-blocked']) {
    expect(laneOf({ ...F, status, todo: 1, free: 1 }, M).lane).toBe('working')
    expect(laneOf({ ...F, status, step1: 'set', gate: 'none' }, M).lane).toBe('working')
    // (soft-blocked with a unit running: with none it reads hard-blocked, below)
    expect(laneOf({ ...F, status, step1: 'set', gate: 'set', todo: 1 }, { ...M, running: status === 'soft-blocked' ? 1 : 0 }).lane).toBe(status)
  }
  // Working with every listed step marked done, Step 1 none and nothing running: finished (a
  // Status written while agents ran); with a unit running or a step left, working.
  expect(laneOf({ ...F, status: 'working' }, M)).toEqual({ lane: 'finished', source: 'recheck', why: 'the summary says working, but all steps are done, none runs' })
  expect(laneOf({ ...F, status: 'working' }, { ...M, running: 1 })).toEqual({ lane: 'working', source: 'status', why: "the summary's Status line" })
  expect(laneOf({ ...F, status: 'working', todo: 1 }, M).lane).toBe('working')
})

test('laneOf: every reason fits the @lane_why@ size tools/assemble budgets with', () => {
  let longest = ''
  const statuses = [null, 'working', 'finished', 'hard-blocked', 'soft-blocked', 'done', 'other']
  for (const status of statuses) for (const todo of [0, 1]) for (const free of [0, 1]) for (const unmarked of [0, 1]) for (const onJob of [0, 1])
    for (const elsewhere of [false, true]) for (const step1 of ['none', 'proposed', 'set', 'missing'] as const) for (const gate of ['none', 'job', 'set'] as const)
      for (const listed of [true, false]) for (const running of [0, 1]) for (const flag of ['', 'midturn', 'nonok', 'driver', 'superseded', 'unstable', 'result']) {
        const f: LaneFacts = { status, todo, done: 1, unmarked, free, onJob, onUser: 0, elsewhere, listed, step1, gate, unstable: flag === 'unstable' }
        const r = laneOf(f, { running, midturn: flag === 'midturn', nonok: flag === 'nonok', driver: flag === 'driver', superseded: flag === 'superseded', result: flag === 'result' })
        if (r.why.length > longest.length) longest = r.why
      }
  expect(laneOf(undefined, M).why.length <= LANE_WHY_MAX).toBe(true)
  expect(longest.length <= LANE_WHY_MAX).toBe(true)
})

test('runningUnits: the Basis count reads agents at work: an idle teammate (listed idle, its measure row running) counts 0; at work it counts once', async () => {
  const state = newState('l')
  let working: string[] = []
  const d = { state, agentsWorking: async () => working, agentsAlive: async () => ['atim-1'] } as unknown as Deps
  const m = 'Git: x\nIn flight (sidecar 2026-10-21 14:00 +0300):\n  t-1020 · teammate · running\n  m1 · monitor · running\nEvidence: none'
  expect(await runningUnits(d, m, new Set())).toBe(0)
  working = ['atim-1']
  expect(await runningUnits(d, m, new Set())).toBe(1)
  state.agentTurns.add('atim-1')
  expect(await runningUnits(d, m, new Set())).toBe(1)
})

test('runningUnits (0.1.8): the agent list cannot be read: the Stop list\'s teammates of this session count, as keep-warm counts them; another session\'s Stop list none', async () => {
  const state = newState('l')
  state.bgTasks = { sid: SID_A, ids: ['t0g9x159q', 't0g9x160r', 'b1'], shells: ['b1'], teams: ['t0g9x159q', 't0g9x160r'] }
  let sid = SID_A
  const d = { state, agentsWorking: async () => undefined, sessionId: async () => sid } as unknown as Deps
  expect(await runningUnits(d, undefined, new Set())).toBe(2)
  expect(await runningUnits(d, undefined, new Set(['t0g9x160r']))).toBe(1)
  sid = 'other'
  expect(await runningUnits(d, undefined, new Set())).toBe(0)
})

test('measuredRunning, notifiedTasks, startsWork: the units a measure lists, the tasks a notification ends, the calls that start work', () => {
  const m = 'Git: x\nIn flight (sidecar 2026-10-21 14:00 +0300):\n  b1 · shell · running\n  b2 · shell · completed\n  a1 · subagent · running\n' +
    '  w1 · workflow · pending · output /tmp/w1 (exists)\n  m1 · monitor · running\n  c1 · cron · scheduled\nEvidence (automatic copies):\n  x · y · running\n'
  expect(measuredRunning(m)).toEqual(['b1', 'w1'])
  expect(measuredRunning(undefined)).toEqual([])
  // A teammate row is counted live from the agent list (the measure lists an idle one as running).
  expect(measuredRunning(m.replace('  m1 ·', '  t-1020 · teammate · running\n  m1 ·'))).toEqual(['b1', 'w1'])
  // An id with no status after it (b7) ends nothing (review of fix round 2: a Monitor's event has none).
  expect(notifiedTasks('<task-notification>\n<task-id>a1b2c3d4e5f6a7b8c</task-id>\n<status>completed</status>\n</task-notification>\n<task-id>b7</task-id>')).toEqual(['a1b2c3d4e5f6a7b8c'])
  expect(notifiedTasks('no ids')).toEqual([])
  expect([startsWork('Agent', {}), startsWork('Workflow', {}), startsWork('Bash', { backgroundTaskId: 'b1' }), startsWork('Bash', { stdout: '' }), startsWork('Read', {})])
    .toEqual([true, true, true, false, false])
})

test('laneOf: no Status code can read (none, an older word, not in the handoff form): the code re-check', () => {
  for (const status of [null, 'done', 'active', 'waiting-owner']) {
    // Every listed step marked done, Step 1 none, nothing running: finished.
    expect(laneOf({ ...F, status }, M)).toEqual({ lane: 'finished', source: 'recheck', why: 'no Status code could read, but every listed step is marked done' })
    // Anything else: working (today's behaviour).
    expect(laneOf({ ...F, status, unmarked: 1 }, M).lane).toBe('working')
    expect(laneOf({ ...F, status, done: 0 }, M).lane).toBe('working')
    expect(laneOf({ ...F, status }, { ...M, running: 1 }).lane).toBe('working')
  }
  expect(laneOf(F, { ...M, nonok: true }).source).toBe('recheck')
})

test('idle_digest: off by default; submit; return; any other value reads as off with a note', () => {
  expect(DEFAULTS.idle_digest).toBe('off')
  expect(parseOptions({}).idle_digest).toBe('off')
  expect(parseOptions({ idle_digest: ' Submit ' }).idle_digest).toBe('submit')
  expect(parseOptions({ idle_digest: ' Return ' }).idle_digest).toBe('return')
  expect(parseOptions({ idle_digest: 'OFF' }).idle_digest).toBe('off')
  expect(parseOptions({ idle_digest: 'submit' }).notes.invalid).toEqual([])
  const bad = parseOptions({ idle_digest: 'later' })
  expect([bad.idle_digest, bad.notes.invalid]).toEqual(['off', ['idle_digest']])
})

// ---- through the kit

const RT = { session_id: SID_A, saved_copy: 'x', measured_at: 'x', remeasure: 'x', store: 'x', idle_used_at: 'x', lane: 'x', lane_why: 'x', lane_basis: 'x' }
/** The first words of the line `tag` adds to the plain block (undefined when this build lacks it). */
function head(w: World, tag: Tag): string | undefined {
  const plain = assemble(w.name, 'resume-context', ['prod-forbid'], RT).split('\n')
  const line = assemble(w.name, 'resume-context', ['prod-forbid', tag], RT).split('\n').find(l => !plain.includes(l))
  return line?.slice(0, 40)
}
const blockOf = (w: World, ctx: { blocks: readonly { name: string; text: string }[] }) => ctx.blocks.find(b => b.name === `${w.name}-resume`)?.text

/** A person's turn ends; the session sits idle 1,600 s; Claude Code compacts it (an idle dispatch). */
async function idleCompaction($: Engine, w: World): Promise<void> {
  await w.userTurn($)
  w.tokens = 150000
  await w.turnEnd($)
  await w.advance(1600 * 1000)
  await raiseCompact($, { trigger: 'auto' })
}

/** A finished Resume here with no Next steps section yet (a test adds its own). */
const FINISHED_HEAD = 'Status: finished · Acuity: stable · State: done (checkpoint: clean)\nStep 1: none\n'
const FINISHED = FINISHED_HEAD + '## Next steps\n1. run the suite — done when green · done\n'

test('finished lane, nothing running, idle_digest submit: one digest turn right away with the [idle-done] block; no [idle]', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  await w.start($)
  await idleCompaction($, w)
  expect(w.submits).toEqual([])
  await w.advance(5000)
  if (!HAS) return
  expect(w.submits.length).toBe(1)
  const sent = w.submits[0] ?? ''
  expect(sent.startsWith(digestLine(w.name))).toBe(true)
  expect(sent).toContain(head(w, 'idle-done') ?? '')
  expect(sent).toContain('code reads the work lane as finished')
  expect(sent).not.toContain(head(w, 'idle') ?? '')
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['finished', 'submitted']])
  expect(w.rowsOf('lane_outcome').map(r => [r.status, r.lane, r.source, r.at])).toEqual([['finished', 'finished', 'status', 'build'], ['finished', 'finished', 'status', 'submit']])
  // The submitted turn starts: the block went with it, so prompt.context adds none.
  await w.turnStart($, sent)
  expect(blockOf(w, await $.prompt.context({ blocks: [] }))).toBe(undefined)
})

test('idle_digest return: no turn; the person\'s return gets the [idle-done] block (its pointer branch)', { options: { idle_digest: 'return' } }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: hard-blocked · Acuity: stable · State: waits on the push approval (checkpoint: clean)\nStep 1: `git push` — for "ship"\n'
  await w.start($)
  await idleCompaction($, w)
  await w.advance(60 * 1000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('digest_submit').map(r => r.result)).toEqual(HAS ? ['skipped:return'] : [])
  await w.userTurn($, 'back')
  const block = blockOf(w, await $.prompt.context({ blocks: [] })) ?? ''
  if (!HAS) return
  expect(block).toContain(head(w, 'idle-done') ?? '')
  expect(block).toContain('code reads the work lane as hard-blocked')
  expect(block).toContain("The user's own message opened this turn: only ≤5 lines of it")
})

test('working lane (the summary says working, or an older word): today\'s [idle] and no digest turn', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: working · Acuity: stable · State: x (checkpoint: clean)\nStep 1: `make test` — for "go on"\n'
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('digest_submit')).toEqual([])
  await w.userTurn($, 'Background task finished.', 'task-notification')
  const block = blockOf(w, await $.prompt.context({ blocks: [] })) ?? ''
  const idle = head(w, 'idle')
  if (idle !== undefined) expect(block).toContain(idle)
  const done = head(w, 'idle-done')
  if (done !== undefined) expect(block).not.toContain(done)
})

test('finished but a step still marked todo: working ([idle]); the row says recheck', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED_HEAD + '## Next steps\n1. ship — done when merged · todo\n'
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('lane_outcome').map(r => [r.status, r.lane, r.source])).toEqual([['finished', 'working', 'recheck']])
})

test('halt mode on: [idle-halt], never [idle-done], and no digest turn', async ($, on) => {
  const w = new World().install(on)
  w.haltOn('thrash')
  w.resumeHere = FINISHED
  await w.start($)
  await w.userTurn($, 'Background task finished.', 'task-notification')
  w.tokens = 150000
  await w.turnEnd($)
  await w.advance(1600 * 1000)
  await raiseCompact($, { trigger: 'auto' })
  await w.advance(5000)
  expect(w.submits).toEqual([])
  await w.userTurn($, 'Another background task finished.', 'task-notification')
  const block = blockOf(w, await $.prompt.context({ blocks: [] })) ?? ''
  const done = head(w, 'idle-done')
  if (done !== undefined) expect(block).not.toContain(done)
  const halt = head(w, 'idle-halt')
  if (halt !== undefined) expect(block).toContain(halt)
})

test('hard-blocked with an agent running: soft-blocked, no digest turn (its result opens a turn); that turn gets [idle-done]; when the agent has ended, the next result turn gets the hard-blocked note', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: hard-blocked · Acuity: watch · State: waits on you (checkpoint: clean)\nStep 1: none\n'
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  if (!HAS) return
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:running']])
  // The first agent's result: one still runs, so the lane is soft-blocked and the turn gets the digest line.
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  await w.userTurn($, 'Agent a1 finished.', 'task-notification')
  const first = blockOf(w, await $.prompt.context({ blocks: [] })) ?? ''
  expect(first).toContain('code reads the work lane as soft-blocked')
  await w.turnEnd($)
  // The last agent's result: nothing runs now, so the note beside its prompt says hard-blocked.
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  const note = await resultTurn($, w, 'Agent a2 finished.')
  expect(note.block).toBe(undefined)
  expect(note.ctx).toContain('code reads the work lane as hard-blocked')
  expect(note.ctx).toContain('A result that unblocks a step makes it working again')
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at])).toEqual([['soft-blocked', 'build'], ['soft-blocked', 'delivery'], ['hard-blocked', 'recheck']])
  await w.turnEnd($)
  // No change since: a third result turn gets nothing more.
  const third = await resultTurn($, w, 'A shell finished.')
  expect([third.ctx, third.block]).toEqual(['', undefined])
  await w.turnEnd($)
  // The person is back: the episode closes; the again-block beside their prompt (no lane note)
  // carries the [idle-done] pointer branch; prompt.context, asked once per conversation, adds none.
  await w.userTurn($, 'back')
  const back = w.submitContexts[w.submitContexts.length - 1] ?? []
  expect(back.length).toBe(1)
  expect(back[0]).toContain('code reads the work lane as hard-blocked')
  expect(back[0]).toContain("A background result's turn got this block at")
  expect(blockOf(w, await $.prompt.context({ blocks: [] }))).toBe(undefined)
  await w.turnEnd($)
  // The episode ended with the person's turn: a later result turn gets no note.
  w.agents = []
  const late = await resultTurn($, w, 'A late shell finished.')
  expect([late.ctx, late.block]).toEqual(['', undefined])
})

test('a prompt entering before the digest turn: no submit (that turn gets the block)', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  await w.start($)
  await idleCompaction($, w)
  await w.userTurn($, 'back already')
  await w.advance(5000)
  expect(w.submits).toEqual([])
  if (HAS) expect(w.rowsOf('digest_submit').map(r => r.result)).toEqual(['skipped:busy'])
})

test('max_auto_continues_per_hour 0: no digest turn', { options: { max_auto_continues_per_hour: 0 } }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  if (HAS) expect(w.rowsOf('digest_submit').map(r => r.result)).toEqual(['skipped:disabled'])
})

// ---- review of the first build (fix round 1): each test failed on that build

/** What the model read beside the prompt of the newest turn (the plugin's `prompt.submit` context). */
const ctxOf = (w: World): string => (w.submitContexts[w.submitContexts.length - 1] ?? []).join('\n')
/** A background task's notification, as Claude Code words it (its `<task-id>` names the task). */
const notif = (id: string): string =>
  `<task-notification>\n<task-id>${id}</task-id>\n<status>completed</status>\n<summary>Agent "job" finished</summary>\n</task-notification>`
/**
 * A later turn not of a person's: what the plugin attached beside its prompt, and what a
 * `prompt.context` asked again would add (in a live session it is asked once per conversation).
 */
async function resultTurn($: Engine, w: World, text: string): Promise<{ ctx: string; block: string | undefined }> {
  await w.userTurn($, text, 'task-notification')
  const ctx = ctxOf(w)
  return { ctx, block: blockOf(w, await $.prompt.context({ blocks: [] })) }
}
const HARD = 'Status: hard-blocked · Acuity: watch · State: waits on you (checkpoint: clean)\nStep 1: none\n'
const shell = (id: string, status = 'running'): string =>
  `Git: main @ 3f9c2e1, 0 modified, 0 untracked\nIn flight (sidecar 2026-10-21 14:00 +0300):\n  ${id} · shell · ${status}\nEvidence: none`

test('H1: the note of a later result turn goes beside its prompt (prompt.submit context), since prompt.context is asked once per conversation', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = HARD
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  const first = await resultTurn($, w, notif('a1'))
  expect(first.block ?? '').toContain('code reads the work lane as soft-blocked')
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  const second = await resultTurn($, w, notif('a2'))
  expect(second.ctx).toContain('code reads the work lane as hard-blocked')
  expect(second.block).toBe(undefined)
  // A person's prompt ends the episode: no note beside it (the whole block again instead, as a
  // result turn took it), and none for a later result turn.
  await w.turnEnd($)
  await w.userTurn($, 'back')
  const back = w.submitContexts[w.submitContexts.length - 1] ?? []
  expect(back.length).toBe(1)
  expect(back[0]).toContain("A background result's turn got this block at")
  await w.turnEnd($)
  expect((await resultTurn($, w, notif('a9'))).ctx).toBe('')
})

test('H1: a recheck whose lane_outcome row cannot be written still puts its note beside the prompt, once; a later result turn of the episode gets no second note', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = HARD
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  await resultTurn($, w, notif('a1'))
  await w.turnEnd($)
  // The recheck reads the agent list last before its row: the next clock read (that row's
  // stamp) rejects, once.
  const list = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  let armed = false
  Object.defineProperty(w, 'agents', { configurable: true, get: () => ((armed = true), list) })
  w.nowFails = () => {
    const f = armed
    armed = false
    return f
  }
  const second = await resultTurn($, w, notif('a2')).catch((e: unknown) => ({ ctx: 'threw: ' + String(e), block: undefined }))
  w.nowFails = undefined
  expect(second.ctx).toContain('code reads the work lane as hard-blocked')
  expect(w.rowsOf('lane_outcome').filter(r => r.at === 'recheck')).toEqual([])
  // Told once: a later result turn of the episode gets no second note.
  await w.turnEnd($)
  expect((await resultTurn($, w, notif('a9'))).ctx).toBe('')
})

for (const rowFails of [false, true]) {
  test(`H1: a recheck that tells the first digest of the episode marks it given${rowFails ? ' (its lane_outcome row cannot be written)' : ''}: after a turn back to working, the next finished note asks for one line, not a second digest`, async ($, on) => {
    const w = new World().install(on)
    w.resumeHere = FINISHED
    w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
    await w.start($)
    await idleCompaction($, w)
    await w.advance(5000)
    if (!HAS) return
    // The first result turn takes the block while a2 runs: working, no digest yet.
    w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
    const first = (await resultTurn($, w, notif('a1'))).block ?? ''
    expect(first).toContain(head(w, 'idle') ?? '')
    expect(first).not.toContain(head(w, 'idle-done') ?? '')
    await w.turnEnd($)
    // a2 ends: the recheck tells finished with the full digest (none went out before).
    const list = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
    let armed = false
    if (rowFails) {
      // The recheck reads the agent list last before its row: the next clock read (that row's stamp) rejects, once.
      Object.defineProperty(w, 'agents', { configurable: true, get: () => ((armed = true), list) })
      w.nowFails = () => {
        const f = armed
        armed = false
        return f
      }
    } else w.agents = list
    const told = (await resultTurn($, w, notif('a2'))).ctx
    w.nowFails = undefined
    Object.defineProperty(w, 'agents', { configurable: true, writable: true, value: list })
    expect(told).toContain('code reads the work lane as finished')
    expect(told).toContain('print the away digest')
    expect(w.rowsOf('lane_outcome').filter(r => r.at === 'recheck').length).toBe(rowFails ? 0 : 1)
    await w.turnEnd($)
    // A new job runs: the next turn not of a person's reads working (no note).
    w.agents = [...list, { id: 'a3', status: 'running' }]
    expect((await resultTurn($, w, 'A scheduled check ran.')).ctx).toBe('')
    await w.turnEnd($)
    // It ends: finished again, and the digest went out already, so one line on the new state.
    w.agents = [...list, { id: 'a3', status: 'completed' }]
    const again = (await resultTurn($, w, notif('a3'))).ctx
    expect(again).toContain('code reads the work lane as finished')
    expect(again).toContain('the away digest went out already: say in one line')
    expect(again).not.toContain('print the away digest')
  })
}

test('H2: Status working at the compaction (agents ran then); every step marked done, Step 1 none; the last agent ends: the digest, not [idle]', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: working · Acuity: watch · State: waits for B-1, B-2 (checkpoint: clean)\nStep 1: none\n## Next steps\n1. read the B-1 and B-2 results — done when read · done\n'
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  if (!HAS) return
  // One agent still runs: today's [idle].
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  const first = await resultTurn($, w, notif('a1'))
  expect(first.block ?? '').toContain(head(w, 'idle') ?? '')
  await w.turnEnd($)
  // The last one ended: the lane reads finished, and the note asks for the digest.
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  const second = await resultTurn($, w, notif('a2'))
  expect(second.ctx).toContain('code reads the work lane as finished')
  expect(second.ctx).toContain('print the away digest')
})

test('H2: the same summary when the last agent\'s result opens the first turn: that block is [idle-done]', async ($, on) => {
  const v = new World().install(on)
  v.resumeHere = 'Status: working · Acuity: watch · State: waits for B-1 (checkpoint: clean)\nStep 1: none\n## Next steps\n1. read the B-1 result — done when read · done\n'
  v.agents = [{ id: 'b1', status: 'running' }]
  await v.start($)
  await idleCompaction($, v)
  await v.advance(5000)
  if (!HAS) return
  v.agents = [{ id: 'b1', status: 'completed' }]
  expect((await resultTurn($, v, notif('b1'))).block ?? '').toContain('code reads the work lane as finished')
})

test('H3: work started after a blocked or finished block supersedes the summary\'s Status: when it ends, no "start nothing" note', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = HARD
  w.agents = [{ id: 'a1', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }]
  const first = await resultTurn($, w, notif('a1'))
  expect(first.block ?? '').toContain('code reads the work lane as hard-blocked')
  // The result unblocked a step: the model launches two agents.
  await $.tool.call({ tool: 'Agent', description: 'next step', prompt: 'do it', mode: 'standard' } as never)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }, { id: 'a3', status: 'running' }]
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }, { id: 'a3', status: 'running' }]
  const second = await resultTurn($, w, notif('a2'))
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }, { id: 'a3', status: 'completed' }]
  const third = await resultTurn($, w, notif('a3'))
  for (const t of [second, third]) expect(t.ctx + (t.block ?? '')).not.toContain('start nothing')
})

test('H3: a finished lane whose kept messages held a new request: the model starts a background shell; its result gets no "start nothing" note', async ($, on) => {
  const v = new World().install(on)
  v.resumeHere = FINISHED
  await v.start($)
  await idleCompaction($, v)
  await v.advance(5000)
  if (!HAS) return
  expect(v.submits.length).toBe(1)
  await v.turnStart($, v.submits[0])
  v.toolAnswer = () => ({ result: { backgroundTaskId: 'b5' } })
  await v.tool($)
  await v.turnEnd($)
  expect((await resultTurn($, v, notif('b5'))).ctx).not.toContain('start nothing')
  // The shell's result turn reads the lane again: working, since work started after the summary.
  expect(v.rowsOf('lane_outcome').map(r => [r.lane, r.at]).slice(-1)).toEqual([['working', 'recheck']])
})

test('H3: a finished lane\'s digest, then a new request: the model starts two agents; when the last ends, no "start nothing" note', { options: { idle_digest: 'return' } }, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  const first = await resultTurn($, w, 'A shell finished.')
  expect(first.block ?? '').toContain('code reads the work lane as finished')
  await $.tool.call({ tool: 'Agent', description: 'new request', prompt: 'do it', mode: 'standard' } as never)
  w.agents = [{ id: 'a2', status: 'running' }, { id: 'a3', status: 'running' }]
  await w.turnEnd($)
  w.agents = [{ id: 'a2', status: 'completed' }, { id: 'a3', status: 'running' }]
  const second = await resultTurn($, w, notif('a2'))
  await w.turnEnd($)
  w.agents = [{ id: 'a2', status: 'completed' }, { id: 'a3', status: 'completed' }]
  const third = await resultTurn($, w, notif('a3'))
  for (const t of [second, third]) expect(t.ctx + (t.block ?? '')).not.toContain('start nothing')
})

/** A summary of this Resume here, compacted while idle with nothing running: no digest turn, and the lane reads working. */
async function staysWorking($: Engine, w: World, resumeHere: string): Promise<void> {
  w.resumeHere = resumeHere
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('lane_outcome').map(r => r.lane)).toEqual(['working'])
}

test('M1: a blocked Status with Step 1 set and `Gate: none` keeps the lane working (non-blocking work goes on)', async ($, on) => {
  await staysWorking($, new World().install(on), 'Status: hard-blocked · Acuity: stable · State: x (checkpoint: clean)\nStep 1: `npm test` — for "finish"\nGate: none · Don\'t: x\n## Next steps\n1. `npm test` — done when green · todo\n')
})

test('M1: a blocked Status with a step marked `waits: none` keeps the lane working, though Step 1 is gated', async ($, on) => {
  await staysWorking($, new World().install(on), 'Status: soft-blocked · Acuity: stable · State: x (checkpoint: clean)\nStep 1: `git push` — for "ship"\nGate: protected-branch push · Don\'t: x\n' +
    '## Next steps\n1. `git push` — done when pushed · todo; gated: ask user: push (! git push)\n2. tidy the notes — done when tidy · waits: none · todo\n')
})

test('M2: the last step mark counts ("· done when" is not a mark): a step still to do keeps a finished Status working', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED_HEAD + '## Next steps\n1. run the suite · done when green · todo\n'
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('lane_outcome').map(r => r.lane)).toEqual(['working'])
})

test('M3: finished with a step that has no todo or done mark keeps the lane working', async ($, on) => {
  await staysWorking($, new World().install(on), FINISHED_HEAD + '## Next steps\n1. open the MR — done when CI is green\n')
})

test('M3: finished with `## Next steps: see handoff` keeps the lane working (the steps are in a file code does not read)', async ($, on) => {
  await staysWorking($, new World().install(on), FINISHED_HEAD + '## Next steps: see handoff\n')
})

test('M3: a number inside a step of the one-line form is not a new step', () => {
  const f = laneFacts('## Resume here\nStatus: finished\nStep 1: none\n## Next steps: 1. bump to 2. then ship · done 2. c · done\n')
  expect([f.done, f.todo, f.unmarked]).toEqual([2, 0, 0])
})

test('M4: a summary not in the handoff form never reads finished, whatever its steps say (today\'s behaviour)', async ($, on) => {
  const w = new World().install(on)
  w.summaryMode = 'truncated'
  w.resumeHere = 'Status: working · Acuity: watch · State: B-1 shell runs (checkpoint: clean)\nStep 1: none\n## Next steps\n1. build — done when green · done\n'
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.source])).toEqual([['working', 'recheck']])
  // No Step 1 line is not `none`.
  expect(laneOf(laneFacts('## Next steps\n1. a — done when b · done\n'), M).lane).toBe('working')
})

test('M5: a background shell the measure lists as running counts as running until its notification', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  w.measureBlock = shell('b7')
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  // No digest turn while the shell runs (its result opens a turn) and no digest label.
  expect(w.submits).toEqual([])
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.agents])).toEqual([['working', 1]])
  if (!HAS) return
  // The shell's result: the stored measure still lists it, the notification says it ended.
  expect((await resultTurn($, w, notif('b7'))).block ?? '').toContain('code reads the work lane as finished')
})

test('M6: a background result\'s own turn counts its task as ended, even while the agent list still shows it running', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  w.agents = [{ id: 'a1', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  if (!HAS) return
  expect((await resultTurn($, w, notif('a1'))).block ?? '').toContain('code reads the work lane as finished')
})

test('L1: one full digest per episode: a soft-blocked digest, then the hard-blocked note asks for a one-line change of state', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = HARD
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  await resultTurn($, w, notif('a1'))
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  const note = (await resultTurn($, w, notif('a2'))).ctx
  expect(note).toContain('code reads the work lane as hard-blocked')
  expect(note).toContain('the away digest went out already: say in one line')
  expect(note).not.toContain('print the away digest')
})

test('L4: a block restored after `claude --resume` opens its idle episode, so a later result turn is re-checked', async ($, on) => {
  const w = new World().install(on)
  const nonce = 'ab0c0001'
  const p: PendingResume = {
    sid: SID_A, nonce, block: 'x', builtAt: T0 - 60000, measuredAt: T0 - 60000, resumePref: 'prompt.context', turnSeq: 3,
    args: { nonce, midturn: false, nonok: false, savedCopy: '~/s.md', prodAllow: false, idle: true, halt: false, lane: laneFacts('## Resume here\n' + HARD) },
    remeasure: 'Git: main @ 1a1a1a1, 0 modified, 0 untracked', outcome: { nudged: false, continued: false, halt: false },
  }
  w.files.set(`${WATCH}/${SID_A}/${ARMED_FILE}`, JSON.stringify(pendingRecord(p, 'f0e1d2c3')) + '\n')
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  expect((await resultTurn($, w, notif('a1'))).block ?? '').toContain('code reads the work lane as soft-blocked')
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  expect((await resultTurn($, w, notif('a2'))).ctx).toContain('code reads the work lane as hard-blocked')
})

test('L4: the loop-driver flag follows the measure the block went out with, not the one taken at the compaction', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = HARD
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  // Delivered past 600 s: the fresh measure names this session's Active driver, so the lane is working.
  await w.advance(700 * 1000)
  w.measureBlock = 'Git: main @ 3f9c2e1, 0 modified, 0 untracked\nActive driver: gsd (re-enter: /gsd:next)\nIn flight: none listed'
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  expect((await resultTurn($, w, notif('a1'))).block ?? '').toContain(head(w, 'idle') ?? '')
  await w.turnEnd($)
  // The last agent ends: still the driver's lane, so no note asks it to stop.
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  expect((await resultTurn($, w, notif('a2'))).ctx).toBe('')
})

// ---- review of fix round 1 (fix round 2): each test failed on 1735256

/** The step-5 clause of the main session's [idle] line (away digest phase 1, step 5). */
const STEP5 = 'Step 5 finds none left, or all left waits on the user: instead, print the away digest'
const SOFT = 'Status: soft-blocked · Acuity: watch · State: waits on you (checkpoint: clean)\nStep 1: none\n'
/** The measure's git line (measure.pm `git_lines`): 1 file changed, 2 commits not pushed. */
const GIT = 'git: branch main · HEAD 3f9c2e1 · 1 changed · ahead 2 behind 0'
/** The `HH:MM` of a block's `Measured facts (<stamp>; …)` line: when its measure was taken. */
const stampOf = (block: string): string => /Measured facts \(\d{4}-\d\d-\d\dT(\d\d:\d\d):/.exec(block)?.[1] ?? 'no stamp'

test('step 5: at the plugin\'s idle compaction a step waits on the agent\'s result, so the lane reads working; the result turn\'s [idle] block asks for the digest once nothing is left', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: working · Acuity: watch · State: waits for B-1 (checkpoint: clean)\nStep 1: `read B-1 output` — for "review"\nGate: none · Don\'t: x\n' +
    '## Next steps\n1. `read B-1 output` — done when read · todo\n'
  w.agents = [{ id: 'a1', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  w.agents = [{ id: 'a1', status: 'completed' }]
  const block = (await resultTurn($, w, notif('a1'))).block ?? ''
  const idle = head(w, 'idle')
  if (idle === undefined) return
  expect(block).toContain(idle)
  expect(block).toContain(STEP5)
  expect(block).toContain('Then stop; after one digest, later turns say what changed in one line.')
  // Only the main session's [idle] line carries it: never a block without it (a subagent's, an
  // attended compaction's), [idle-halt] (halt beats done) or [idle-done] (it asks for the digest itself).
  for (const tags of [['prod-forbid'], ['prod-forbid', 'midturn'], ['prod-forbid', 'idle-halt'], ['prod-forbid', 'idle-done']] as Tag[][]) {
    expect(assemble(w.name, 'resume-context', tags, RT)).not.toContain(STEP5)
  }
})

test('the step-5 digest of [idle] carries the Basis line code renders when the block goes out', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: working · Acuity: watch · State: waits for B-1 (checkpoint: clean)\nStep 1: `read B-1 output` — for "review"\nGate: none · Don\'t: x\n' +
    '## Next steps\n1. run the suite — done when green · done\n2. `read B-1 output` — done when read · todo\n'
  w.measureBlock = GIT + '\nIn flight: none listed\nEvidence: none'
  w.agents = [{ id: 'a1', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  w.agents = [{ id: 'a1', status: 'completed' }]
  const block = (await resultTurn($, w, notif('a1'))).block ?? ''
  const idle = head(w, 'idle')
  if (idle === undefined) return
  expect(block).toContain(idle)
  expect(block).toContain(STEP5)
  // The model writes the digest; code fills the Basis when the block goes out (a step still todo
  // keeps the lane working, so this is [idle], not [idle-done]).
  expect(block).toContain('its first line exactly "Basis: 1 of 2 listed steps marked done; 0 units running; git: 2 commits not pushed, 1 file changed"; then the lane state and why; Done;')
  expect(block).not.toContain('@lane_basis@')
  expect(block).not.toContain('code reads the work lane as')
})

test('M7: the Basis line code renders: the listed steps marked done, the units running, the commits not pushed and files changed the measure shows', () => {
  const f = laneFacts('## Resume here\nStatus: hard-blocked\nStep 1: none\n## Next steps\n1. a — done when b · done\n2. c — done when d · todo; ask user: x\n3. e\n')
  expect(laneBasis(f, 1, GIT + '\nIn flight: none listed')).toBe('1 of 3 listed steps marked done; 1 unit running; git: 2 commits not pushed, 1 file changed')
  expect(laneBasis({ ...F, done: 1 }, 0, 'git: branch x · HEAD - · 0 changed · ahead 1 behind 3 · rebase in progress'))
    .toBe('1 of 1 listed step marked done; 0 units running; git: 1 commit not pushed, 0 files changed')
  expect(laneBasis(undefined, 0, undefined)).toBe('no steps code could read; 0 units running; git: not measured')
  expect(laneBasis({ ...F, elsewhere: true }, 2, 'git: not measured (timeout)')).toBe('the steps are in the handoff file; 2 units running; git: not measured')
  expect(laneBasis({ ...F, listed: false, done: 0 }, 0, undefined)).toBe('no Next steps listed; 0 units running; git: not measured')
  // Within the value tools/assemble budgets with (the longest is a branch with no upstream).
  const worst = laneBasis({ ...F, done: 5000, todo: 5000 }, 5000, 'git: branch b · HEAD h · 5000 changed · ahead 5000 behind 0')
  expect(worst).toBe('999+ of 999+ listed steps marked done; 999+ units running; git: 999+ commits not pushed, 999+ files changed')
  expect(worst.length <= LANE_BASIS_MAX).toBe(true)
})

test('M7: the [idle-done] block and a later lane note carry the Basis line, rendered when each goes out', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: hard-blocked · Acuity: watch · State: waits on you (checkpoint: clean)\nStep 1: none\n' +
    '## Next steps\n1. run the suite — done when green · done\n2. `git push` — done when pushed · todo; gated: ask user: push (! git push)\n'
  w.measureBlock = GIT + '\nIn flight: none listed\nEvidence: none'
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  const first = (await resultTurn($, w, notif('a1'))).block ?? ''
  expect(first).toContain('code reads the work lane as soft-blocked')
  expect(first).toContain('its first line exactly "Basis: 1 of 2 listed steps marked done; 1 unit running; git: 2 commits not pushed, 1 file changed"')
  expect(first).toContain('Left (each listed step not done, what blocks it; commits not pushed)')
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  // The note's git facts are the measure the block went out with: their time is the block's.
  expect((await resultTurn($, w, notif('a2'))).ctx)
    .toContain(`the lane is now hard-blocked (Basis: 1 of 2 listed steps marked done; 0 units running; git as of ${stampOf(first)}: 2 commits not pushed, 1 file changed)`)
})

test('M7: a note that asks for the first digest carries the Basis line too', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: working · Acuity: watch · State: waits for B-1, B-2 (checkpoint: clean)\nStep 1: none\n## Next steps\n1. read the B-1 and B-2 results — done when read · done\n'
  w.measureBlock = GIT + '\nIn flight: none listed\nEvidence: none'
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  const first = (await resultTurn($, w, notif('a1'))).block ?? ''
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  const note = (await resultTurn($, w, notif('a2'))).ctx
  expect(note).toContain('print the away digest')
  expect(note).toContain(`its first line exactly "Basis: 1 of 1 listed step marked done; 0 units running; git as of ${stampOf(first)}: 2 commits not pushed, 1 file changed"`)
})

test('soft-blocked with nothing running reads hard-blocked (soft means something still runs)', () => {
  expect(laneOf({ ...F, status: 'soft-blocked' }, M)).toEqual({ lane: 'hard-blocked', source: 'recheck', why: 'the summary says soft-blocked, but nothing runs' })
  expect(laneOf({ ...F, status: 'soft-blocked' }, { ...M, running: 1 })).toEqual({ lane: 'soft-blocked', source: 'status', why: "the summary's Status line" })
  // A step that can run still keeps it working.
  expect(laneOf({ ...F, status: 'soft-blocked', todo: 1, free: 1 }, M).lane).toBe('working')
})

test('soft-blocked summary written with nothing running: the digest turn reads hard-blocked', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = SOFT
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  expect(w.submits.length).toBe(1)
  expect(w.submits[0] ?? '').toContain('code reads the work lane as hard-blocked (the summary says soft-blocked, but nothing runs)')
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['hard-blocked', 'submitted']])
})

test('soft-blocked summary, two agents: the first result turn gets the soft-blocked digest; when the last ends, the note says hard-blocked', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = SOFT
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  expect((await resultTurn($, w, notif('a1'))).block ?? '').toContain('code reads the work lane as soft-blocked')
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  const note = (await resultTurn($, w, notif('a2'))).ctx
  expect(note).toContain('code reads the work lane as hard-blocked (the summary says soft-blocked, but nothing runs)')
  expect(note).toContain('the away digest went out already: say in one line')
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at])).toEqual([['soft-blocked', 'build'], ['soft-blocked', 'delivery'], ['hard-blocked', 'recheck']])
})

test('soft-blocked summary, one agent: its result turn reads hard-blocked', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = SOFT
  w.agents = [{ id: 'a1', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }]
  expect((await resultTurn($, w, notif('a1'))).block ?? '').toContain('code reads the work lane as hard-blocked')
})

test('a finished Status with no Next steps section (a summary cut near its size cap can lose it) keeps the lane working; `## Next steps: none` does not', async ($, on) => {
  expect(laneOf(laneFacts('## Resume here\nStatus: finished\nStep 1: none\nGate: none\n'), M))
    .toEqual({ lane: 'working', source: 'recheck', why: 'the summary says finished, but has no Next steps' })
  expect(laneOf(laneFacts('## Resume here\nStatus: finished\nStep 1: none\nGate: none\n## Next steps: none\n'), M).lane).toBe('finished')
  // Lane facts restored from a record written before `listed` was read: never finished.
  const { listed: _, ...old } = F
  expect(asLaneFacts(old)?.listed).toBe(false)
  await staysWorking($, new World().install(on), FINISHED_HEAD)
})

test('a notification counts its task as ended only with an ending status (completed, failed, killed)', async ($, on) => {
  expect(notifiedTasks('<task-notification>\n<task-id>b1</task-id>\n<status>running</status>\n</task-notification>')).toEqual([])
  expect(notifiedTasks('<task-notification><task-id>b1</task-id><status>failed</status></task-notification><task-notification><task-id>b2</task-id>' +
    '<status>progress</status></task-notification><task-notification><task-id>b3</task-id><status>killed</status></task-notification>')).toEqual(['b1', 'b3'])
  // No status ends nothing.
  expect(notifiedTasks('<task-notification>\n<task-id>b4</task-id>\n<summary>x</summary>\n</task-notification>')).toEqual([])
  // Through the kit: the shell the measure lists runs on after a notification about it that ends nothing.
  const w = new World().install(on)
  w.resumeHere = FINISHED
  w.measureBlock = shell('b7')
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  const t = await resultTurn($, w, '<task-notification>\n<task-id>b7</task-id>\n<status>running</status>\n<summary>still going</summary>\n</task-notification>')
  expect(t.block ?? '').not.toContain('code reads the work lane as finished')
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at]).slice(-1)).toEqual([['working', 'delivery']])
})

test('a step that waits, awaits, is blocked on something or needs an approval or the user is held, not free', () => {
  for (const words of ['waiting for review', 'awaiting approval', 'awaits the reviewer', 'blocked on the API key', 'blocked by LAB-7', 'needs approval', 'needs the user', 'waiting on B-2']) {
    const f = laneFacts(`## Resume here\nStatus: hard-blocked\nStep 1: none\nGate: none\n## Next steps\n1. merge — done when merged · todo; ${words}\n`)
    expect([words, f.free]).toEqual([words, 0])
    expect(laneOf(f, M).lane).toBe('hard-blocked')
  }
  // A step naming none of them can run.
  expect(laneFacts('## Resume here\nStatus: hard-blocked\nStep 1: none\n## Next steps\n1. tidy the notes — done when tidy · todo\n').free).toBe(1)
  // Step 1's `— for "…"` tail is the user's words: a wait named there does not gate the step.
  const s1 = laneFacts('## Resume here\nStatus: hard-blocked\nStep 1: `npm test` — for "fix it while the MR is waiting for review"\nGate: none\n')
  expect([s1.gate, laneOf(s1, M).lane]).toEqual(['none', 'working'])
})

test('a block restored after `claude --resume`: the background tasks its measure lists ran in the ended process, so only agents count as running', async ($, on) => {
  const w = new World().install(on)
  const nonce = 'ab0c0002'
  const p: PendingResume = {
    sid: SID_A, nonce, block: 'x', builtAt: T0 - 60000, measuredAt: T0 - 60000, resumePref: 'prompt.context', turnSeq: 3,
    args: { nonce, midturn: false, nonok: false, savedCopy: '~/s.md', prodAllow: false, idle: true, halt: false, lane: laneFacts('## Resume here\n' + FINISHED) },
    remeasure: shell('b9'), outcome: { nudged: false, continued: false, halt: false },
  }
  w.files.set(`${WATCH}/${SID_A}/${ARMED_FILE}`, JSON.stringify(pendingRecord(p, 'f0e1d2c3')) + '\n')
  await w.start($)
  if (!HAS) return
  expect((await resultTurn($, w, 'A shell finished.')).block ?? '').toContain('code reads the work lane as finished')
})

test('a lane note whose prompt does not enter (a hook beneath drops it) goes to the next turn of the episode', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = HARD
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  await resultTurn($, w, notif('a1'))
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  // The last agent's notification is dropped beneath the plugin: its note never reaches the model.
  w.dropIf = t => (t.includes('<task-id>a2</task-id>') ? 'held' : undefined)
  const r = (await $.prompt.submit({ text: notif('a2'), origin: { kind: 'task-notification' } } as never)) as { drop?: string }
  expect(r.drop).toBe('held')
  expect(ctxOf(w)).toContain('code reads the work lane as hard-blocked')
  w.dropIf = undefined
  // The next turn not of a person's gets it.
  expect((await resultTurn($, w, 'A shell finished.')).ctx).toContain('code reads the work lane as hard-blocked')
})

// ---- review of fix round 2 (fix round 3): each test failed on 25d7ccb

/** The measure's git line on a branch with no upstream (measure.pm `git_lines`): this branch's own, as the review measured it. */
const NO_UP = 'git: branch v012-digest · HEAD 25d7ccbe891c · 0 changed · no upstream'

test('no upstream: a branch with no upstream (a new local or worktree branch, a detached HEAD) or a gone one: the Basis says commits not pushed are unknown, never 0', () => {
  const f = { ...F, done: 1 }
  expect(laneBasis(f, 0, NO_UP + '\nIn flight: none listed')).toBe('1 of 1 listed step marked done; 0 units running; git: no upstream, unpushed unknown, 0 files changed')
  expect(laneBasis(f, 0, 'git: branch (detached) · HEAD 25d7ccbe891c · 3 changed · no upstream · rebase in progress'))
    .toBe('1 of 1 listed step marked done; 0 units running; git: no upstream, unpushed unknown, 3 files changed')
  expect(laneBasis(f, 1, 'git: branch feat/x · HEAD 25d7ccbe891c · 1 changed · upstream gone'))
    .toBe('1 of 1 listed step marked done; 1 unit running; git: no upstream, unpushed unknown, 1 file changed')
  // With an upstream the count stays.
  expect(laneBasis(f, 0, GIT)).toBe('1 of 1 listed step marked done; 0 units running; git: 2 commits not pushed, 1 file changed')
  // The longest Basis is this one: the value tools/assemble budgets with.
  const worst = laneBasis({ ...F, done: 5000, todo: 5000 }, 5000, 'git: branch b · HEAD h · 5000 changed · no upstream')
  expect(worst).toBe('999+ of 999+ listed steps marked done; 999+ units running; git: no upstream, unpushed unknown, 999+ files changed')
  expect(worst.length).toBe(LANE_BASIS_MAX)
})

test('no upstream: through the kit, the digest turn of a finished lane on a branch with no upstream prints the unknown, not 0 commits not pushed', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  w.measureBlock = NO_UP + '\nIn flight: none listed\nEvidence: none'
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  expect(w.submits.length).toBe(1)
  const sent = w.submits[0] ?? ''
  expect(sent).toContain('its first line exactly "Basis: 1 of 1 listed step marked done; 0 units running; git: no upstream, unpushed unknown, 0 files changed"')
  expect(sent).not.toContain('0 commits not pushed')
})

test('git facts age: a later turn\'s note says how old its git facts are: the time of the measure its block went out with, not now', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = HARD + '## Next steps\n1. run the suite — done when green · done\n'
  w.measureBlock = GIT + '\nIn flight: none listed\nEvidence: none'
  w.agents = [{ id: 'a1', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  // The first result turn gets the block (soft-blocked while a1 runs on a notification that ends nothing).
  const first = (await resultTurn($, w, '<task-notification>\n<task-id>a1</task-id>\n<status>progress</status>\n</task-notification>')).block ?? ''
  const at = stampOf(first)
  expect(at).toMatch(/^\d\d:\d\d$/)
  await w.turnEnd($)
  // Ten minutes on, the agent ends: the note's git facts are still the block's.
  await w.advance(10 * 60 * 1000)
  w.agents = [{ id: 'a1', status: 'completed' }]
  const note = (await resultTurn($, w, notif('a1'))).ctx
  expect(note).toContain('code reads the work lane as hard-blocked')
  expect(note).toContain(`git as of ${at}: 2 commits not pushed, 1 file changed`)
})

test('no status: a notification with no status (a Monitor\'s event while it runs on) ends nothing: the shell the measure lists still runs', async ($, on) => {
  // The shape Claude Code sends for a Monitor event: a task id, a summary and the event, no status.
  const event = '<task-notification>\n<task-id>b7</task-id>\n<summary>Monitor event: "build log"</summary>\n<event>step 3 of 9</event>\n</task-notification>'
  expect(notifiedTasks(event)).toEqual([])
  const w = new World().install(on)
  w.resumeHere = FINISHED
  w.measureBlock = shell('b7')
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  const t = await resultTurn($, w, event)
  expect(t.block ?? '').not.toContain('code reads the work lane as finished')
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at]).slice(-1)).toEqual([['working', 'delivery']])
})

// ---- Digest rules (a)/(b): a step held on a job's result; the re-check at that result turn's end

/** A blocked Resume here whose push waits on the user, with this step first in Next steps. */
const onJob = (step: string, status = 'soft-blocked'): string =>
  `Status: ${status} · Acuity: stable · State: the timer runs; the push waits on you (checkpoint: clean)\nStep 1: \`git push\` — for "ship"\n` +
  `Gate: protected-branch push · Don't: x\n## Next steps\n1. ${step} · todo\n2. \`git push\` — done when pushed · todo; gated: ask user: push (! git push)\n`
/*
 * The wordings below are every wording of the earlier test lists and of the review tables (review 5
 * and 6: the fix table and the user lens, 571 in all), each in the one list its hold puts it in. A
 * few hold a no-break space between two words (it reads as a plain space for the job reading in
 * both copies). The helper case AD-11 reads these five lists from this file and checks that the
 * saved copy's status (copies.pm `_hold_of`) gives each the same hold.
 */
/** A job trigger leading the step, no user-wins word: held on the job (rule (a)). */
const TRIGGERS = [
  // From the earlier TRIGGERS list.
  'On the timer notification, reply with one line acknowledging it',
  'when CI finishes, report the result',
  'after the build ends, tag the release',
  'once the B-1 result arrives, summarise it',
  'when the timer fires, check its log',
  'upon the workflow notification, read its output',
  'after the agent result, merge the findings',
  'On the B-2 shell result, read the log — done when read',
  'as soon as the pipeline passes, merge',
  'On the result of the run, write it up',
  "After the agent's output comes back, merge it",
  'Then, when the build is green, push the tag',
  'once the results arrive, summarise each',
  'When the tests finish, report',
  'After the tests pass, merge',
  'When the agent reports back, merge',
  'When the build succeeds, tag',
  'After the run, commit',
  "Upon the agent's return, merge",
  'When the timer fires, answer with one line',
  'after the build ends, reply and tag the release',
  'When the build finishes, post the summary in the log',
  'Once the agent returns, merge its branch',
  'After the tests pass, push the tag',
  "On the agent's output, update the notes",
  'As soon as the pipeline completes, rerun the flaky suite',
  'When the run fails, open an issue',
  'Once the workflow is green, tag the release',
  'Upon the build, deploy to staging',
  'When the tests are green, update the changelog',
  'When the timer fires, check the queue length',
  'Then, when CI finishes, reply with the result',
  'When the build finishes, upload the user-facing docs',
  'When the build finishes, deploy to us-east-1',
  'Once the build passes, merge to main',
  'When the build finishes, push the tag',
  'When CI passes, merge the branch',
  'Once the pipeline completes, deploy to staging',
  'After the tests pass, bump the version',
  'When the agent returns, summarise its findings',
  'On the build result, fix any failures',
  "Upon the subagent's output, collate the list",
  'After B-2, rerun the linter',
  'As soon as the workflow ends, write the changelog',
  'When the timer fires, check the deploy',
  'Once the tests are green, open the PR',
  'When the Jenkins build finishes, record the artifact hash',
  'When the GitHub Actions run completes, read the logs',
  'After the CircleCI pipeline passes, cut the release',
  'Once the nightly builds finish, compare timings',
  'When the subagents report back, dedupe the results',
  'After the shell exits, check the exit code',
  'Once the test suite fails, bisect the change',
  'On the CI notification, rebase onto main',
  "On B-3's result, update the table",
  "When CI's result comes in, triage failures",
  'When the build is done, run it again',
  'When the timer notification arrives, ping the channel',
  'After the run: commit the snapshot',
  'after the build; tag it',
  'Then, when CI finishes, deploy',
  'WHEN THE BUILD FINISHES, DEPLOY',
  'When the build finishes—deploy',
  'When the build has finished, deploy',
  'When the builds have completed, deploy',
  'When the build is complete, deploy',
  'When the build succeeds, deploy',
  'Once the job is finished, archive the logs',
  'When the agents are done, merge notes',
  'After the build fails, open an issue',
  'When the npm test run finishes, publish',
  'When the CI run is green, ship it',
  'When the build and tests finish, tag',
  'When the cron job fires, rotate keys',
  'After the notification, resume the migration',
  "Upon the run's completion, clean up",
  'On completion of the build, deploy',
  'When the agent returns, merge the team-config changes',
  'When the build finishes , deploy',
  'When the build finishes: deploy',
  'On the B-12 notification, close the loop',
  'After the job, commit',
  'When the build finishes, deploy',
  'When the build finishes, reply in the log',
  'When the build finishes, run i18n checks',
  // Review 6, the user lens (all.tsv).
  'When the build finishes, push to main',
  'Once CI is green, merge the PR',
  'After the test run completes, update the changelog',
  'On the timer notification, reply with one line',
  'When the agent returns, merge its branch',
  'After the build, commit the notes',
  'Upon CI, rerun the flaky test',
  'When the shell exits, read its log',
  'As soon as the workflow completes, close the issue',
  'When the build fails, retry once',
]
/**
 * The known limit of 0.1.1: a wait on a job (`Wait for the timer notification, then reply`, `Wait
 * for CI, then merge`) is held on the user, as release-0.1.1b reads every wait (its `HELD_RE`);
 * a job's result does not unblock it, unless the step carries a `waits: job` mark (0.1.5:
 * `MARKED_JOB` below).
 */
const KNOWN_LIMITS = [
  // From the earlier TRIGGERS list.
  'Wait for the timer notification, then reply with one line',
  'waiting on B-2, then read its log',
  'Wait for Jenkins build, then read its log',
  'Wait for Build 42 to finish',
  'Wait for Agent B to finish',
  'Wait for Agents to return',
  'Wait for Pipeline 7',
  'Wait for Timer',
  'Wait for Workflow wf_1 to end',
  'Wait for the build — then reply',
  'Wait for the build—reply with status',
  'Wait for the nightly build to finish, then tag it',
  'Wait for B-3, then commit',
  'Wait for the tests to finish, then summarise the failures',
  'Wait for the build to finish, then publish the docs',
  'Wait for CI, then merge',
  'Waiting on the pipeline; then tag v2',
  "Awaiting the agent's output before writing the summary",
  'wait for B-4 then rerun',
  'Wait for the deploy job to finish, then smoke-test',
  'Wait for the Docker build',
  'Wait for the webpack build to finish',
  'Wait for Bazel tests to pass',
  'Wait for the e2e suite.',
  'Wait for the build(s) to finish',
  'Wait for the builds/tests to finish',
  'Wait for the `make` build',
  'Wait for "nightly" build',
  'Wait for the build to finish, then tag',
  'Wait for the build before merging',
  'Wait for CI, then merge the PR',
  'Wait for the build to be done, then tag',
  'When the build finishes, wait for the tests to pass, then merge',
  'Wait for the build—then tag',
  'Wait for the build - then tag',
  'Wait for the build (B-2), then tag',
  'Wait for the build to finish — done when tagged',
  // Review 6, the user lens (all.tsv).
  'Wait for CI, then push the tag',
  'Wait for the tests, then deploy to staging',
  'Wait on B-12, then tag v1.2',
  'Awaiting the workflow, then open a PR',
  'Wait for the pipeline to finish, then rebase',
  "Wait for the subagent's output, then summarise it",
  // Reviews 5 and 6, the fix table (table.txt).
  '1. Wait for the build',
]
/** release-0.1.1b reads these held (its `HELD_RE`): held on the user, exactly as there. */
const NO_REGRESSION_USER = [
  // From the earlier USER_WAITS list.
  "Wait for the reviewer's result",
  'awaiting approval of the run',
  'wait for review of CI',
  'Wait for the user to run the build',
  'wait for you to run the tests',
  'wait for the user to build',
  'wait for the owner to rerun the CI job',
  'wait for me to start the run',
  'waiting on the reviewer to finish the run',
  'awaiting the approver to pass the pipeline',
  'Wait for Anna to run the build',
  'wait for them to run the build',
  'wait for him to run the tests',
  'wait for someone to run the build',
  'wait for a human to run the build',
  'wait for the team to run the pipeline',
  'wait for QA to run the build',
  'wait for the client to run the job',
  'wait for us to run CI',
  'wait for the build and the user, then merge',
  'Wait for the agent, then ask the user',
  'Wait for the timer notification, then reply to the user with one line',
  'wait for CI to email me',
  'wait for the client build to finish',
  'Wait for the build and tell the user',
  'Wait for the build and ping me',
  'Wait for CI and notify the owner',
  'Await the build and ping them',
  'Wait for the build, then tell me',
  'wait for anna to run CI',
  'Wait for Anna, then run the build',
  // From the earlier APPROVAL_WAITS list.
  'Wait for approval to run the build',
  'Wait for approval to run the tests',
  'Await approval to run the deploy job',
  'Wait for permission to run the pipeline',
  'Wait for the go-ahead to run the build',
  'Wait for go ahead to run the build',
  'Wait for confirmation to run CI',
  'Wait for OK to run the tests',
  'Wait for an okay to rerun the job',
  'Wait for clearance to run the agents',
  'Await sign-off to run the pipeline',
  'Wait for sign-off to run the release job',
  'Wait for sign off on the build',
  'Wait for sign-off on build 42',
  'Wait for go-ahead on build 7',
  'Wait for feedback on build 42',
  'Wait for the answer to build',
  'Wait for review to run the suite',
  'Wait for a review to run the suite',
  'Wait for a reply on the build',
  'Wait for a decision on the pipeline',
  'Wait for a yes to run the deploy job',
  'Wait for consent to run the workflow',
  'Wait for LGTM on the build',
  'Wait for merge request approval, then run the pipeline',
  'Wait for the build approval',
  'Wait for CI approval',
  'Wait for test sign-off',
  'Wait for the pipeline review',
  'Wait for the release build sign-off',
  'Wait for the run approval, then merge',
  'Wait for the build to be approved',
  'On the build result, wait for the go-ahead',
  // From the earlier USER_PARTS list.
  'Wait for the build, then ask Anna whether to deploy',
  'After the build, wait for the stakeholder to accept the change',
  'When the tests pass, wait for my manager to merge',
  'Wait for the build; she will decide on the deploy',
  'Wait for CI and a nod from Anna',
  "Wait for CI and Anna's thumbs-up",
  'Wait for the build, then wait for input',
  'Wait for the build and a manual check',
  'Wait for the build and authorization to deploy',
  'Wait for the build and authorisation to deploy',
  'When the build finishes, wait for a response',
  'Wait for the build to be signed off',
  'Wait for the build to be accepted by product',
  'Wait for the build to be reviewed',
  'Wait for the build; answer pending',
  'Wait for the build and replies from the mailing list',
  'Wait for the build and answers to the open questions',
  'Wait for the pipeline and the green light',
  'Wait for the pipeline and a thumbs up',
  'Wait for the pipeline and the say-so to ship',
  'Wait for the pipeline and his acknowledgement',
  'Wait for the pipeline and their verdict',
  "Wait for CI, then get the CTO's blessing",
  'Wait for CI, then the manager merges',
  "Wait for CI and legal's sign off",
  'After the run, await instructions',
  'After the run, await direction from product',
  'Wait for the build plus a go/no-go call',
  'Wait for the build and a vote',
  'Wait for the build and the CAB to approve',
  'Wait for CI and an ack',
  'When CI is green, ping Bob and wait for his OK',
  'When CI is green, ping Bob and wait for his nod',
  "Wait for the release build and the user's ok",
  'Wait for CI. Then: Anna merges',
  'Wait for the build — Anna has the final say',
  'Wait for CI, then ask for approval',
  'Wait for CI, reply pending from the owner',
  'Wait for build 42 to be greenlit',
  "Wait for the deploy job; then get Ops' consent",
  'Wait for the deploy job; then Ops must agree',
  'Wait for the deploy job; needs a human eye',
  'Wait for the deploy job; needs eyes from SRE',
  'Wait for the deploy job and a reviewer',
  'Once the build completes, wait for whoever owns the repo',
  'Wait for the build, then answer: which tag?',
  'Wait for Zoë to run the build',
  'Wait for the build, then ask José',
  "wait for the build and Øyvind's OK",
  'Wait for the 🚀 build, then ask the user',
  "Wait for the build: answer Fran's question",
  'Wait for the user’s build',
  'Wait for the Müller build, then ask Müller',
  "Wait for André's build",
  'Wait for the naïve build and the reviewer',
  "Wait for the pipeline's manual gate",
  'Wait for the manual test run',
  'Wait for the build to be accepted',
  'Wait for the build to be greenlit',
  'Wait for the build to get a thumbs-up',
  "Wait for the CI run and Sam's ack",
  'Wait for the build, then for my go',
  'When the build finishes, wait for my call',
  'When the tests pass, wait for the stakeholder',
  'When the tests pass, wait for the product manager',
  'When the tests pass, wait for the designer',
  'When the tests pass, wait for legal',
  'When the tests pass, wait for the on-call engineer',
  'Wait for the build, then have Dana merge it',
  'Wait for the deploy pipeline to be unblocked by ops',
  'Wait for the build from the release manager',
  'When CI passes, wait for the merge window to be approved by Sam',
  'When the build finishes, wait for the CAB vote',
  'When CI passes, wait for authorization to deploy',
  'When CI passes, wait for the verdict',
  'When CI passes, wait for Sam to approve',
  'When CI passes, wait for the human-in-the-loop step',
  'When CI passes, wait for the user’s go',
  'Wait for the build; we decide then',
  'Wait for the build, then wait for our go',
  'When the build finishes, wait for input',
  'When the build finishes, wait for instructions',
  'Wait for the build and a vote',
  'Wait for the build before Anna merges',
  'Wait for the build to be merged',
  'Wait for the build plus the tests and the owner',
  'Wait for the build: reply pending',
  'When the build finishes, wait for the tests and Sam',
  'wait for the café build, then deploy',
  'Wait for the build, the approval and the tag',
  // From the earlier TRADE_OFFS list.
  'Wait for CI. Merge the PR',
  'Wait for the café build',
  // From the earlier inline checks.
  'Wait for the user',
  'Wait for the build plus the tests',
  'after CI finishes, deploy — gated: ask user: deploy',
  // Review 6, the user lens (all.tsv).
  'Wait for CI; merge when the boss says so',
  'Wait for the build; the director must sign it',
  'Wait for CI, then merge once compliance clears it',
  'Wait for CI, then merge if the boss is happy',
  'Wait for the tests, then the boss merges',
  'Wait for the build, then merge once the boss has signed',
  'Wait for the build, then merge when change control signs',
  'Wait for the build, then deploy in the window the boss picks',
  'Wait for the CI run, then merge only with a sanction from security',
  'Wait for the agent result, then stop for the boss',
  "Wait for the agent's result, then hold until the boss weighs in",
  'Wait for the build to pass, then wait for the boss',
  'Wait for the build, then await the boss',
  "Wait for the build and the boss's go",
  'Wait for CI and a nod from the lead',
  "Wait for the reviewer's build",
  'Wait for the test results, then ask Fran',
  'Wait for the build, then ask',
  'Wait for the build — answer pending',
  'Wait on B-3, then the boss deploys',
  'Wait on B-3; the boss deploys',
  'Wait on B-3: boss to deploy',
  'Wait for the pipeline, then go when the boss says go',
  "Wait for the pipeline, then merge on the boss's word",
  "Wait for the subagent's output, then await a human",
  'Wait for CI, then merge after a manual check',
  'Wait for CI, then merge after the 4-eyes check',
  'Wait for CI, then merge after a four-eyes check by security',
  'Wait for the job, then the steward merges',
  'Wait for CI, then Ünal merges',
  'Wait for CI, then ünal merges',
  'Wait for CI, then the business merges',
  'Wait for CI, then the board decides',
  'Wait for CI, then the board weighs in',
  'Wait for CI, then the customer success folks weigh in',
  'Wait for CI, then the higher-ups weigh in',
  'Wait for CI, then hold for the higher-ups',
  'Wait for CI, then hold for sign-off',
  'Wait for CI, then hold for the security sign',
  "Wait for the build, then merge if the boss doesn't object",
  'Wait for the build, then merge unless the boss objects',
  'Wait for the build, then merge unless security vetoes',
  'Wait for the build, then merge after a veto period',
  'Wait for CI, then merge once okayed',
  'Wait for CI, then merge once OKed',
  'Wait for CI, then merge once LGTMed',
  "Wait for CI, then merge once LGTM'd",
  'Wait for CI, then merge once approved-by is set',
  'Wait for CI, then merge once reviewed-by is set',
  'Wait for CI, then merge once signed-off-by is set',
  'Wait for CI, then merge when sign-off-ready',
  'Wait for CI, then merge once green-lit-by-ops',
  'Wait for CI, then merge if go-ahead-given',
  'Wait for CI, then query the boss',
  'Wait for CI, then sync with the boss',
  'Wait for CI, then raise it at standup and hold',
  'Wait for the build, then hold for a go/no-go',
  'Wait for the build, then hold for a thumbs up',
  'Wait for the build, then hold for an approval stamp',
  'Wait for the build, then hold for the stamp',
  'Wait for the build, then hold for a rubber stamp',
  'Wait for the build, then hold for a signature',
  'Wait for the build, then hold for a countersign',
  'Wait for the build, then hold for a waiver',
  'Wait for the build, then hold for an exception from security',
  'Wait for the build, then hold for a ruling',
  'Wait for the build, then hold for a call from the boss',
  'Wait for the build, then hold for a word from the boss',
  'Wait for the build, then hold for a green from the boss',
  'Wait for the build, then hold until legal clears it',
  'Wait for the build, then hold until the boss returns',
  "Wait for the build, then hold off until Monday's meeting",
  "Wait for the build, then hold off until monday's meeting",
  'Wait for the build, then pause for the boss',
  'Wait for the build, then pause for an okay',
  'Wait for the build, then pause for an O.K.',
  'Wait for the build, then pause till the boss is back',
  'Wait for the build, then pause till the boss is in',
  "Wait for the build, then the boss's ok",
  "Wait for the build, then the boss's call",
  'Wait for CI, then mgr merges',
  'Wait for CI, then the lead dev merges',
  'Wait for CI, then the tech lead merges',
  'Wait for CI, then the TL merges',
  'Wait for CI, then the EM merges',
  'Wait for CI, then the release manager merges',
  'Wait for CI, then the release mgr merges',
  'Wait for CI, then security merges',
  'Wait for CI, then the security folks merge',
  'Wait for CI, then the infra folks merge',
  'Wait for CI, then the DBA merges',
  'Wait for CI, then the DBA runs the migration',
  'Wait for CI, then the DBAs run the migration',
  'Wait for CI, then the sysadmin deploys',
  'Wait for CI, then the admin deploys',
  'Wait for CI, then the on call deploys',
  'Wait for CI, then the oncall deploys',
  'Wait for CI, then the on-call deploys',
  'Wait for CI, then QA-approve',
  'Wait for CI; needs-approval label',
  'Wait for CI, then reapprove',
  'Wait for CI, then re-review',
  'Wait for CI, then pre-approval',
  "Upon the workflow's result, wait on the boss",
]
/**
 * release-0.1.1b reads these free; a job trigger leads them and no user-wins word stands in them (a
 * name, a role or a say outside the word lists, a question mark are none): held on the job, which
 * stops sooner than 0.1.1b's free reading, never later.
 */
const NO_REGRESSION_JOB = [
  // From the earlier USER_PARTS list.
  'When CI passes, wait until Sam says go',
  'When CI finishes, Anna merges',
  'After the run, have Dana merge it',
  // From the earlier TRADE_OFFS list.
  'When the build finishes, run the Lead-time report',
  'When CI finishes, push to GitHub',
  // Review 6, the user lens (all.tsv).
  'When CI passes, merge after a +1',
  'When CI passes, merge after a 👍 from security',
  'When the build completes, seek an endorsement from security',
  'When the build completes, ratify with the board',
  'Once the build is green, get the boss to o.k. it',
  'Once the build is green, the boss merges',
  'When the pipeline finishes, the director signs and then deploy',
  'When CI passes, get @anna to merge',
  'When CI finishes, hand the boss the diff and stop',
  'When CI finishes, the boss tags the release',
  'When CI finishes, boss tags the release',
  'When CI finishes, the CISO tags the release',
  'When CI finishes, the release captain merges',
  'After the build, the release captain merges',
  'After the build: the release captain merges',
  'When the build finishes, merge or revert?',
  'When CI finishes, which branch to merge?',
  'When CI finishes, merge to main or to dev?',
  'After the build result, proceed?',
  'When the build is in, the boss is in, merge',
  'On the agent notification, forward it to the boss',
  'On the agent notification, forward it upstairs',
  'On the agent notification, escalate',
  'On the agent notification, escalate and hold',
  "Upon the workflow's result, defer to the boss",
  'When the subagent returns, the boss has the final word',
  'When the subagent returns, the boss has the last word',
  'Once the timer fires, the boss picks a slot',
  'Once the timer fires, the boss picks',
  "Once the timer fires, y'all pick",
  'Once the timer fires, u pick',
  'Once the timer fires, ye pick',
  // Reviews 5 and 6, the fix table (table.txt).
  'When CI finishes, anna merges',
]
/**
 * release-0.1.1b reads these free, and no job trigger leads them with no user-wins word: free work,
 * exactly as there (a step that only mentions a job, a trigger later in the step, a user-wins word
 * next to a trigger, a wait 0.1.1b reads no wait in: `wait till`, `wait until`).
 */
const NO_REGRESSION_FREE = [
  // From the earlier TRIGGERS list.
  'wait till CI passes',
  'Wait till CI passes, then deploy',
  'Wait till the tests pass, then commit',
  'Wait until the workflow completes, then archive logs',
  // From the earlier NOT_TRIGGERS list.
  'add a test for when the task completes',
  'handle the case when the job fails (retry)',
  'log a message when the build is done',
  'On completion, commit the change',
  'after the results are reviewed, write the summary',
  'until CI passes, fix the failures',
  'on the results page, add a filter',
  'reply once the timer fires',
  'commit the notes; when the build is green, push the tag',
  'After fixing the build, commit',
  // From the earlier USER_WAITS list.
  'wait until the maintainer runs the build',
  'On the timer notification, reply to the user',
  'when CI finishes, report to the team',
  'once the results arrive, summarise them',
  // From the earlier APPROVAL_WAITS list.
  'When the build passes and it is approved, merge',
  'after CI finishes, confirm the deploy',
  // From the earlier USER_PARTS list.
  'When the build finishes, ask whether to deploy',
  'Once CI passes, check with the manager before merging',
  'When CI finishes, wait until they merge it',
  'After the build, prompt for input on the release name',
  'Once the build is green, we decide whether to ship',
  'Once the build is green, the PO picks the release name',
  'When the tests finish, the product owner chooses the option',
  'On the build result, ask: deploy now or wait?',
  'On the build result, question for the stakeholder: ship?',
  'When the agent returns, check in with the designer',
  'When the agent returns, hand the diff to the designer for sign-off',
  'Once the tests pass, request a merge from the maintainers',
  'Once the tests pass, request merge permission',
  'When the build passes, let Anna decide',
  'When the build passes, the user decides',
  "On the timer notification, answer the reviewer's question",
  'Then, after the build finishes, approval is needed',
  'After the run, Approve the plan?',
  'After the run, choose between A and B (ask)',
  "When CI finishes, pending: Anna's input",
  'when ci finishes, ask what to name the tag',
  'Once the build completes, double-check with whoever owns the repo',
  'When the build finishes, and answers come back, merge',
  "When the build finishes, get Renée's sign-off",
  'When the build finishes, ask Jürgen',
  "When the tests pass, answer Ünal's question",
  'When CI passes, get the release signed off',
  'When the build finishes, get a nod from Sam',
  "When the build finishes, get the vendor's blessing",
  'When CI passes, wait to be allowed to deploy',
  'When CI passes, I need the go/no-go',
  'When the timer fires, ask Sam whether to ship',
  'After the build passes, ask the lead dev',
  'When the build finishes, check with Sam',
  'When the build finishes, request approving',
  'after the build ends; reply to Sam',
  'When the build finishes, reply to Sam',
  'When the build finishes, reply to the thread',
  'When the agent returns, I deploy',
  'When the agent returns, we deploy',
  // From the earlier TRADE_OFFS list.
  'When the agent finishes, collect the reviews',
  "When the build finishes, record the build's output in OK.md",
  'When the build finishes, copy the outputs to /tmp/yes',
  'When the build finishes, update the lead time metric',
  'When the tests finish, update the review queue script',
  'After the build result, refresh the reply templates',
  'After the run: replies go to the log',
  'When all agents return, merge their notes',
  'Once the notifications arrive, process them',
  'When the build finishes, check if the deploy is OK',
  'When the build finishes, answer the open lint question in the notes',
  'When the build finishes, update the review checklist file',
  'When the test suite passes, write the decision log entry',
  'When CI finishes, run yes | ./install.sh',
  'When the build finishes, push to the users table migration',
  // From the earlier FREE_GAPS list.
  'When the café build finishes, deploy',
  'When the naïve build finishes, merge',
  'On the café build result, reply',
  'After B-٣, rerun the linter',
  "When Zoë's build finishes, ask Zoë",
  "When the job's done, open a PR",
  "When the build's finished, deploy",
  'When the build’s result comes in, deploy',
  'When CI goes green, merge',
  'When the timer elapses, check the deploy',
  'When the test run times out, retry',
  'When the pipeline errors, roll back',
  'When the deploy finishes, verify the site',
  'When the PR checks pass, merge',
  'Once GitHub Actions finishes, merge',
  // From the earlier inline checks.
  'fix the build script',
  'work on the results table',
  'run the suite — done when the run finishes',
  'rerun the failed CI job',
  'tidy the notes after review',
  'write the reply to the reviewer',
  'Ask Anna for approval',
  // Review 6, the user lens (all.tsv).
  'After the build finishes, hand over to the security team',
  'When the build finishes, ask the boss',
  'When the build finishes, check with the boss',
  'When the build passes, merge after Priya approves',
  "When the build passes, merge after the PO's thumbs-up",
  'When the tests pass, merge once I say so',
  'When the tests pass, merge once we agree',
  'On the build notification, get sign off from QA',
  'On the CI result, escalate to the on-call',
  "Upon the agent's return, run it by the client",
  'After the run, go over it with the stakeholders',
  'After the workflow ends, let the owner pick',
  'As soon as the build is green, ping the owner for the merge',
  'When the job finishes, the human merges',
  'When the job finishes, a person merges',
  'Once the tests pass, get approval',
  'Once the tests pass, get the go-ahead',
  'Once the tests pass, get permission to deploy',
  'Once the tests pass, get clearance to deploy',
  'Once the tests pass, get an OK to deploy',
  'Once the tests pass, get confirmation',
  'Once the tests pass, get a yes',
  'Once the tests pass, get consent',
  'Once the tests pass, LGTM then merge',
  'When CI is green, merge the merge request approval',
  'When the build is done, get the decision',
  'When CI finishes, get feedback',
  'When CI finishes, get a review',
  'When CI finishes, the SecOps lead signs',
  'On the agent notification, forward it for approval',
  "Upon the workflow's result, defer to legal",
  'When the subagent returns, the boss has the final say',
  'Once the timer fires, they pick',
  'Once the timer fires, thee decides',
]
/** Every wording above. */
const NO_REGRESSION = [...TRIGGERS, ...KNOWN_LIMITS, ...NO_REGRESSION_USER, ...NO_REGRESSION_JOB, ...NO_REGRESSION_FREE]
/**
 * 0.1.5: steps with a wait mark, which leads the wording: `waits: job` is held on the job
 * (a wait on a job in so many words, the known limit above, and free-looking work such as AD1's
 * own acknowledge step too), `waits: you` on the user (a job trigger and AD2's gate step too).
 * Helper case AD-11 reads these two lists as well.
 */
const MARKED_JOB = [
  'Wait for the timer notification, then reply with one line · waits: job',
  'Wait for CI, then merge · waits: job',
  'waiting on B-2, then read its log · waits: job',
  "Awaiting the agent's output before writing the summary · waits: job",
  'Acknowledge the timer result in one line · waits: job',
  'Read the TB log and report its exit code · waits: job',
  'Summarise the subagent findings · waits: job',
  'On the timer notification, reply with one line acknowledging it · waits: job',
  'Wait for the build to finish — done when tagged · waits: job',
  'Merge the findings into NOTES.md · Waits: Job',
  'Tag the release·waits:job',
  'Wait for B-3, then commit · waits: job (the B-3 shell)',
  'Check B-1 with `tail -n 30 /tmp/it.log` — done when the suite ended — waits: job',
  'Record the counts in RELEASE-NOTES.md – waits: job',
  'Write notes · waits: job',
  'Write notes · waits: job · waits: job',
  'Write notes - waits: job',
  'Write notes -- waits: job',
  'Write notes • waits: job',
  'Write notes: waits: job',
  'Write notes (waits: job)',
]
const MARKED_USER = [
  'On the timer notification, reply with one line acknowledging it · waits: you',
  'When CI finishes, report the result · waits: you',
  'After the run, commit · waits: you',
  'Run the docs build · waits: you',
  'Push the tag v1.4 · waits: you',
  "Ship v1.4 on the user's explicit yes · waits: you",
  'Wait for CI, then merge · waits: you',
  'Wait for CI, then merge · waits: job · waits: you',
  'after CI finishes, deploy · waits: job; gated: ask user: deploy',
  'When the build finishes, push · waits: job — ask user: push (! git push)',
  'Rebase onto main · WAITS: YOU',
  'Publish the notes · waits: you (the wording of the release note)',
  'Tell the user the notes are ready and ask for an explicit yes before pushing tag v1.4.0 — waits: you',
  'ask user: push tag v1.4.0 and branch release/1.4 after they review notes — waits: job',
  'Write notes · waits: you',
  'Write notes · waits: job · waits: you',
  'Push tag v1.4.0 - waits: you - todo',
  'Push tag v1.4.0 • waits: you • todo',
  'Merge · todo (after review · waits: you)',
]
/**
 * `waits: none`: the step can run whatever its words say of a wait, an answer or a job (the mark
 * leads). A gate in so many words (`gated`, `ask user`), another mark or an act on others holds it.
 * Helper case AD-11 reads this list too.
 */
const MARKED_NONE = [
  'Read part5.txt whole · waits: none',
  'Read part5.txt whole (round 2, next turn) · waits: none',
  'Read part5.txt whole, not blocked by Q-1 · waits: none',
  "Round 2, on the user's order, does not wait for Q-1 · waits: none",
  'Write the notes; needs no approval, does not need approval · waits: none',
  'When CI finishes, report the result · waits: none',
  'Write notes — waits: none',
  'Write notes (waits: none)',
  'Write notes · todo · waits: none',
  // `non-gated` is no gate, and naming an act on others is not doing it.
  'run the tests for non-gated changes · waits: none',
  'run the tests; the step is not gated · waits: none',
  'list the ungated steps · waits: none',
  'read the release notes · waits: none',
  'Release notes: write the first draft · waits: none',
  'read how the deploy script merges the pushed files · waits: none',
  'write the notes, do not push · waits: none',
  'append the counts to NOTES.md without publishing · waits: none',
  // A condition on a fact, not on an answer.
  'if the tests pass, append part 5 · waits: none',
  'append part 5 if the file exists · waits: none',
  'Check whether part 6 exists; if yes, append it · waits: none',
  'if no file exists, write one · waits: none',
  'once the build finishes, read the log · waits: none',
  'if confirmed by the checksum, append part 5 · waits: none',
  'when you read part 5, note the counts · waits: none',
  'append part 5 after confirmation that the tests pass · waits: none',
  'run the tests; if OK, append part 5 · waits: none',
  'write the text the user sees when the page loads · waits: none',
]
/** A mark opens no gate, and a step that acts on others needs more than the mark. Helper case AD-11 reads this list too. */
const MARKED_NONE_HELD = [
  'Push the branch, gated · waits: none',
  'ask user: push (! git push) · waits: none',
  'Push the branch · waits: none · waits: you',
  'git push origin main · waits: none',
  '`git push origin main` — done when pushed · waits: none',
  'run the suite, then merge the MR · waits: none',
  'merge it after the push · waits: none',
  'Deploy to production · waits: none',
  'release 1.4 · waits: none',
  'fix the typo and publish the package · waits: none',
  'npm publish · waits: none',
  'delete the old branch feature/x · waits: none',
  'run `git tag -d v1.4` · waits: none',
  'post the result in the channel · waits: none',
  'reply to the reviewer on !12 · waits: none',
  'update the MR text: `gh pr edit 12` · waits: none',
  // The person's answer, in the step's own words.
  'If yes: append part 5 and part 6 · waits: none',
  'if approved, append part 5 · waits: none',
  'Append part 5 once you confirm · waits: none',
  'append part 5 after your go-ahead · waits: none',
  'append part 5 on your word · waits: none',
  'append part 6 (only if the user agrees) · waits: none',
  'If the answer is yes, append part 5 · waits: none',
  'if OK: append part 5 · waits: none',
  'If confirmed, append part 6 · waits: none',
  'Append part 6 when the user says yes · waits: none',
  'append part 5 if you want it · waits: none',
  "write the notes after the user's reply · waits: none",
  'If no, keep the old header · waits: none',
  'append part 5 upon confirmation · waits: none',
  'If confirmed by you, append part 6 · waits: none',
]
/**
 * Not a wait mark, so the step reads by its words (here free): no `·` or dash, another word, a
 * longer word, no colon, or the form's placeholder copied as it stands (`waits: job|you|none`).
 * Helper case AD-11 reads this list too.
 */
const NOT_MARKED = [
  'Run the docs build, waits: job',
  'Run the docs build · waits: CI',
  'Run the docs build · waits: jobs',
  'Run the docs build · waits you',
  'Run the docs build · wait: job',
  'Run the docs build · waits: youth',
  'Run the docs build · waits — job',
  'Run the docs build · waits: job|you',
  'Run the docs build · waits: job|you|none',
  'Run the docs build · waits: nonetheless',
  'Run the docs build · waits: you | job',
  'Run the docs build · waits: job/you',
]
/**
 * release-0.1.1b's `HELD_RE`, kept here as a fixture: what that release read held (on the user);
 * any other step it read free.
 */
const OLD_HELD_RE = /\b(?:gated|ask user|pending answer|wait(?:s|ing)? (?:on|for)|await(?:s|ing)?|blocked (?:on|by)|needs? (?:an? )?(?:approval|the user|user|owner|you|your))\b/i
/**
 * The user-wins words as the tie-break rule states them, kept apart from lane.ts (spelled out
 * word by word, not as lane.ts's stems) so the test does not only read the code back: a person or
 * a pronoun, a person's say in any form (review 5: the class, not its instances), a gate. A reply
 * or an answer with no object that opens the step or a clause after `,`, `—` or `then` is the
 * session's own.
 */
const SPEC_WORDS = [
  'I', 'me', 'my', 'mine', 'myself', 'we', 'us', 'our', 'ours', 'you', 'your', 'yours', 'he', 'him', 'his', 'she', 'her', 'hers',
  'they', 'them', 'their', 'theirs', 'someone', 'somebody', 'anyone', 'anybody', 'everyone', 'everybody', 'nobody', 'who', 'whom', 'whoever',
  'user', 'users', 'owner', 'owners', 'human', 'humans', 'people', 'person', 'reviewer', 'reviewers', 'approver', 'maintainer', 'team',
  'teammate', 'colleague', 'client', 'customer', 'vendor', 'stakeholder', 'manager', 'designer', 'engineer', 'developer', 'lead', 'QA',
  'PM', 'PO', 'CTO', 'CEO', 'SRE', 'ops', 'on-call', 'CAB', 'legal', 'operator', 'admin',
  'approve', 'approves', 'approved', 'approving', 'approval', 'accept', 'accepted', 'acceptance', 'permission', 'permit', 'permitted',
  'authorize', 'authorise', 'authorized', 'authorization', 'authorisation', 'allow', 'allowed', 'go-ahead', 'go ahead', 'go/no-go',
  'green light', 'greenlit', 'say-so', 'final say', 'thumbs-up', 'thumbs up', 'nod', 'blessing', 'ack', 'vote', 'verdict', 'consent',
  'clearance', 'sign-off', 'sign off', 'signed off', 'LGTM', 'OK', 'okay', 'yes', 'confirm', 'confirmation', 'review', 'reviewed',
  'feedback', 'answer', 'answers', 'reply', 'replies', 'response', 'respond', 'input', 'instructions', 'direction', 'guidance',
  'decide', 'decides', 'decision', 'choose', 'chooses', 'choice', 'question', 'questions', 'ask', 'asks', 'request', 'agree', 'agrees',
  'check with', 'check in with', 'pending', 'need', 'needs', 'needed', 'manual', 'gate', 'gated',
]
const SPEC_USER_WINS = (step: string): boolean =>
  new RegExp(`\\b(?:${SPEC_WORDS.join('|')})(?![\\w-])`, 'i')
    .test(step.replace(/\s/g, ' ').replace(/(^|[,—]|\bthen\b)(\s*)(?:repl(?:y|ies)|answers?)(?=\s*(?:$|[,.;·—]|with\b|and\b|in\b))/gi, '$1$2'))
/** The hold lane.ts reads for one step, through laneFacts: `job`, `user` or `free`. */
const holdVia = (step: string): 'job' | 'user' | 'free' => {
  const f = laneFacts('## Resume here\n' + onJob(step))
  return f.onJob === 1 ? 'job' : f.onUser === 2 ? 'user' : 'free'
}

test('rule (a): a step a job trigger leads is held on the job under a blocked Status, whatever the trigger\'s wording', () => {
  for (const step of [...TRIGGERS, ...NO_REGRESSION_JOB]) {
    const f = laneFacts('## Resume here\n' + onJob(step))
    expect([step, f.todo, f.free, f.onJob, f.onUser]).toEqual([step, 2, 0, 1, 1])
    // While the job runs the model's soft-blocked stands; with nothing running it reads hard-blocked.
    expect([step, laneOf(f, { ...M, running: 1 }).lane]).toEqual([step, 'soft-blocked'])
    expect([step, laneOf(f, M).lane]).toEqual([step, 'hard-blocked'])
    // The turn the job's result comes with: the step it unblocks can run.
    expect([step, laneOf(f, { ...M, result: true })]).toEqual([step, { lane: 'working', source: 'recheck', why: 'the summary says soft-blocked, but a result unblocks a step', byResult: true }])
    expect([step, laneOf(laneFacts('## Resume here\n' + onJob(step, 'hard-blocked')), { ...M, running: 1 }).lane]).toEqual([step, 'soft-blocked'])
  }
})

test('rule (a): not held under a working (or finished) Status; a step 0.1.1b reads free and no job trigger leads stays free work', () => {
  for (const step of [...TRIGGERS, ...NO_REGRESSION_JOB]) {
    expect([step, laneOf(laneFacts('## Resume here\n' + onJob(step, 'working')), M).lane]).toEqual([step, 'working'])
    expect([step, laneOf(laneFacts('## Resume here\n' + onJob(step, 'working')), { ...M, result: true }).lane]).toEqual([step, 'working'])
    expect([step, laneOf(laneFacts('## Resume here\n' + onJob(step, 'finished')), M).lane]).toEqual([step, 'working'])
  }
  for (const step of NO_REGRESSION_FREE) {
    const f = laneFacts('## Resume here\n' + onJob(step))
    expect([step, f.free, f.onJob]).toEqual([step, 1, 0])
    expect([step, laneOf(f, { ...M, running: 1 }).lane]).toEqual([step, 'working'])
    expect([step, laneOf(f, M).lane]).toEqual([step, 'working'])
  }
  // A step 0.1.1b reads held is held on the user: a job's result does not unblock it.
  for (const step of [...KNOWN_LIMITS, ...NO_REGRESSION_USER]) {
    const f = laneFacts('## Resume here\n' + onJob(step))
    expect([step, f.free, f.onJob, f.onUser]).toEqual([step, 0, 0, 2])
    expect([step, laneOf(f, { ...M, result: true }).lane]).toEqual([step, 'hard-blocked'])
  }
  // A result on a blocked lane with no step held on a job changes nothing.
  expect(laneOf({ ...F, status: 'soft-blocked', todo: 1, onUser: 1 }, { ...M, result: true }).lane).toBe('hard-blocked')
})

test('rule (a): Step 1 held on a job with `Gate: none` is not a free Step 1: blocked while the job runs, working in its result turn', () => {
  const f = laneFacts('## Resume here\nStatus: soft-blocked\nStep 1: On the timer notification, reply — for "go"\nGate: none · Don\'t: x\n## Next steps\n1. `git push` · todo; gated: ask user: push\n')
  expect([f.step1, f.gate, f.free, f.onJob, f.onUser]).toEqual(['set', 'job', 0, 0, 1])
  expect(laneOf(f, { ...M, running: 1 }).lane).toBe('soft-blocked')
  expect(laneOf(f, { ...M, result: true }).lane).toBe('working')
  // A Step 1 that waits on the job is gated, as on 0.1.1b.
  const w = laneFacts('## Resume here\nStatus: soft-blocked\nStep 1: Wait for the timer notification, then reply — for "go"\nGate: none · Don\'t: x\n')
  expect([w.gate, laneOf(w, { ...M, result: true }).lane]).toEqual(['set', 'hard-blocked'])
  // A record of lane facts written before the holds were told apart reads every held step as the user's.
  const { onJob: _j, onUser: _u, ...old } = { ...F, status: 'hard-blocked', todo: 2, free: 1 }
  expect(asLaneFacts(old)).toEqual({ ...F, status: 'hard-blocked', todo: 2, free: 1, onJob: 0, onUser: 1 })
  expect(asLaneFacts({ ...F, onJob: -1 })).toBe(undefined)
  expect(asLaneFacts({ ...F, gate: 'job' })?.gate).toBe('job')
})

test('rule (a), no regression from release-0.1.1b: held there, held on the user here; free there, a job hold or free here; never a job hold with a user-wins word', () => {
  expect(NO_REGRESSION.length).toBe(571)
  expect(new Set(NO_REGRESSION).size).toBe(NO_REGRESSION.length)
  for (const step of NO_REGRESSION) {
    const now = holdVia(step)
    if (OLD_HELD_RE.test(`1. ${step} · todo`)) expect([step, now]).toEqual([step, 'user'])
    else expect([step, now === 'job' || now === 'free']).toEqual([step, true])
    if (SPEC_USER_WINS(step)) expect([step, now]).not.toEqual([step, 'job'])
  }
  for (const step of [...TRIGGERS, ...NO_REGRESSION_JOB]) expect([step, holdVia(step)]).toEqual([step, 'job'])
  for (const step of [...KNOWN_LIMITS, ...NO_REGRESSION_USER]) expect([step, holdVia(step)]).toEqual([step, 'user'])
  for (const step of NO_REGRESSION_FREE) expect([step, holdVia(step)]).toEqual([step, 'free'])
  // The AD2 kit wording names no person: held on the timer's job; its `reply to the user` twin is free, as on 0.1.1b.
  expect(holdVia('On the timer notification, reply with one line acknowledging it')).toBe('job')
  expect(holdVia('On the timer notification, reply to the user')).toBe('free')
  // A step that needs the user after the job too is held on the user.
  expect(holdVia('after CI finishes, deploy — gated: ask user: deploy')).toBe('user')
})

test('rule (a), the known limit of 0.1.1: a wait on a job reads held on the user, as on 0.1.1b; its result turn reads hard-blocked', () => {
  expect(KNOWN_LIMITS.length).toBeGreaterThanOrEqual(40)
  for (const step of KNOWN_LIMITS) {
    expect([step, OLD_HELD_RE.test(`1. ${step} · todo`), holdVia(step)]).toEqual([step, true, 'user'])
    const f = laneFacts('## Resume here\n' + onJob(step))
    expect([step, laneOf(f, { ...M, running: 1 }).lane, laneOf(f, { ...M, result: true }).lane]).toEqual([step, 'soft-blocked', 'hard-blocked'])
  }
  // The AD2 wording and its `Wait for` twin read apart: only the leading trigger is a job hold.
  const on = laneFacts('## Resume here\n' + onJob('On the timer notification, reply with one line'))
  const wait = laneFacts('## Resume here\n' + onJob('Wait for the timer notification, then reply with one line'))
  expect([on.onJob, on.onUser, wait.onJob, wait.onUser]).toEqual([1, 1, 0, 2])
  expect([laneOf(on, { ...M, result: true }).lane, laneOf(wait, { ...M, result: true }).lane]).toEqual(['working', 'hard-blocked'])
})

test('wait marks: `waits: job` holds a step on the job and `waits: you` on the user, whatever its wording; an unmarked step reads as before', () => {
  for (const step of MARKED_JOB) {
    const f = laneFacts('## Resume here\n' + onJob(step))
    expect([step, f.todo, f.free, f.onJob, f.onUser]).toEqual([step, 2, 0, 1, 1])
    expect([step, laneOf(f, { ...M, running: 1 }).lane, laneOf(f, M).lane]).toEqual([step, 'soft-blocked', 'hard-blocked'])
    expect([step, laneOf(f, { ...M, result: true }).byResult]).toEqual([step, true])
  }
  for (const step of MARKED_USER) {
    const f = laneFacts('## Resume here\n' + onJob(step))
    expect([step, f.todo, f.free, f.onJob, f.onUser]).toEqual([step, 2, 0, 0, 2])
    expect([step, laneOf(f, { ...M, running: 1 }).lane, laneOf(f, { ...M, result: true }).lane]).toEqual([step, 'soft-blocked', 'hard-blocked'])
  }
  // Every earlier wording: `waits: you` is the user's; `waits: job` the job's, unless the step is gated.
  for (const step of NO_REGRESSION) {
    expect([step, holdVia(`${step} · waits: you`)]).toEqual([step, 'user'])
    expect([step, holdVia(`${step} · waits: job`)]).toEqual([step, /\b(?:gated|ask user)\b/i.test(step) ? 'user' : 'job'])
  }
  // Unmarked, the same steps read by their words, as on 0.1.4.
  expect(['Acknowledge the timer result in one line', 'Wait for CI, then merge', 'When CI finishes, report the result'].map(holdVia)).toEqual(['free', 'user', 'job'])
  for (const step of NOT_MARKED) expect([step, holdVia(step)]).toEqual([step, 'free'])
  // The placeholder leaves the words to read: a wait in so many words is still the user's.
  expect(holdVia('Wait for CI, then merge · waits: job|you')).toBe('user')
  expect(holdVia('Wait for CI, then merge · waits: job|you|none')).toBe('user')
  for (const step of MARKED_NONE) expect([step, holdVia(step)]).toEqual([step, 'free'])
  for (const step of MARKED_NONE_HELD) expect([step, holdVia(step)]).toEqual([step, 'user'])
  expect(holdVia('Read the log · waits: none · waits: job')).toBe('job')
})

/** Resume here and Next steps of a summary, as laneLeft reads them after a compaction. */
const left = (steps: string[], gate = 'none', step1 = '`make docs` — for "ship"', status = 'working') =>
  laneLeft(`## Resume here\nStatus: ${status} · Acuity: stable · State: x (checkpoint: clean)\nStep 1: ${step1}\nGate: ${gate} · Don't: x\n## Next steps\n${steps.map((x, i) => `${i + 1}. ${x}`).join('\n')}\n`, { nonok: false, driver: false })

/**
 * One row of the cases lane.ts `laneLeft` and copies.pm `lane_left` share (helper case AD-17 reads
 * them from this file: one JSON object per line). `text` is a whole summary; without it `leftText`
 * builds one. `user`: `onUser`.
 */
type LeftCase = {
  status?: string; step1?: string; gate?: string; steps?: string[]; text?: string; nonok?: boolean; driver?: boolean
  finished?: boolean; free?: boolean; user?: boolean
}
const leftText = (c: LeftCase): string => c.text ?? ['## Resume here', `Status: ${c.status ?? 'working'} · Acuity: stable`, `Step 1: ${c.step1 ?? '`make docs`'}`,
  `Gate: ${c.gate ?? 'none'} · Don't: x`, '## Next steps', ...(c.steps ?? []).map((x, i) => `${i + 1}. ${x}`), ''].join('\n')
const checkLeft = (cases: readonly LeftCase[]): void => {
  const wrong: unknown[] = []
  for (const c of cases) {
    const got = laneLeft(leftText(c), { nonok: c.nonok === true, driver: c.driver === true })
    const out = { ...(c.finished !== undefined ? { finished: got.finished } : {}), ...(c.free !== undefined ? { free: got.free } : {}), ...(c.user !== undefined ? { user: got.onUser } : {}) }
    if (Object.entries(out).some(([k, v]) => c[k as 'free'] !== v)) wrong.push([c, out])
  }
  expect(wrong).toEqual([])
}
const LEFT_CASES: readonly LeftCase[] = [
  {"steps": ["write the notes · todo"], "finished": false, "free": true, "user": false},
  {"steps": ["write the notes · done"], "step1": "none", "finished": true, "free": false, "user": false},
  {"status": "finished", "steps": ["write the notes · done"], "step1": "none", "finished": true, "free": false},
  {"status": "finished", "steps": ["write the notes · done"], "step1": "none", "driver": true, "finished": false},
  {"status": "finished", "steps": ["write the notes · done"], "step1": "none", "nonok": true, "finished": false, "free": false},
  {"status": "finished", "steps": ["write the notes · done", "read the log"], "step1": "none", "finished": false},
  {"status": "finished", "steps": ["write the notes · done"], "step1": "read the log", "finished": false, "free": true},
  {"text": "## Resume here\nStatus: finished\nStep 1: none\nGate: none\n## Next steps: see handoff\n", "finished": true, "free": false, "user": false},
  {"text": "## Resume here\nStatus: working\nStep 1: none\nGate: none\n## Next steps: see handoff\n", "finished": false},
  {"text": "## Resume here\nStatus: finished\nStep 1: none\nGate: none\n", "finished": false},
  {"text": "## Resume here\nStatus: finished (checkpoint: MID-STEP merge)\nStep 1: none\nGate: none\n## Next steps\n1. a · done\n", "finished": false},
  {"text": "no form at all", "finished": false, "free": false, "user": false},
  {"text": "## Resume here\nStatus: soft-blocked\nStep 1: none\nGate: none\n## Next steps: 1. Read the log · waits: job · todo 2. Ask user: tag · waits: you · todo 3. Write notes · waits: none · todo\n", "finished": false, "free": true, "user": true},
  {"steps": ["read the log · waits: job · todo"], "step1": "read the log", "free": false, "user": false},
  {"steps": ["ask user: tag it · waits: you · todo", "write the notes · todo"], "step1": "ask user: tag it", "gate": "ask user: tag", "free": false, "user": true},
  {"steps": ["ask user: tag it · waits: you · todo", "write the notes · waits: none · todo"], "step1": "ask user: tag it", "gate": "ask user: tag", "free": true, "user": true},
  // Seen live: the step hangs on the person's yes, though its verb is ordinary work.
  {"text": "## Resume here\nStatus: hard-blocked\nStep 1: ask user: read part 5 and 6 now?\nGate: user\n## Next steps\n1. ask user: read part 5 and 6 now? · waits: you · todo\n2. If yes: append part 5 and part 6 · waits: none · todo\n", "free": false, "user": true},
  {"text": "## Resume here\nStatus: hard-blocked\nStep 1: ask user: read part 5 and 6 now?\nGate: user\n## Next steps\n1. ask user: read part 5 and 6 now? · waits: you · todo\n2. If the tests pass: append part 7 · waits: none · todo\n", "free": true, "user": true},
  // The Gate line, the Status and the step itself each hold what `waits: none` calls free.
  {"status": "hard-blocked", "step1": "git push origin main", "gate": "owner approval required", "steps": ["git push origin main · waits: none · todo"], "free": false, "user": true},
  {"step1": "git push origin main", "gate": "owner approval required", "steps": ["git push origin main · todo"], "free": false},
  {"step1": "rebuild the index", "gate": "owner approval required", "steps": ["rebuild the index · waits: none · todo"], "free": false, "user": true},
  {"step1": "deploy to production", "gate": "explicit approval for the deploy", "steps": ["deploy to production · waits: none · todo"], "free": false},
  {"step1": "production deployment", "gate": "none", "steps": ["production deployment requiring explicit approval · waits: none · todo"], "free": false},
  {"step1": "merge the branch", "gate": "merge requires owner approval", "steps": ["merge the branch · waits: none · todo"], "free": false},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "merge it after the push · waits: none · todo"], "free": false, "user": true},
  {"step1": "run the tests for non-gated changes", "steps": ["run the tests for non-gated changes · waits: none · todo"], "free": true, "user": false},
  // The Gate line: Step 1's own blocker holds it; another step's open question does not.
  {"step1": "read part5.txt", "gate": "the first line of codes.txt waits for Q-1", "steps": ["read part5.txt · waits: none · todo"], "free": true},
  {"status": "hard-blocked", "step1": "read part5.txt", "gate": "the first line of codes.txt waits for Q-1", "steps": ["read part5.txt · waits: none · todo"], "free": false},
  {"step1": "add the header to codes.txt", "gate": "the header waits for Q-1", "steps": ["add the header to codes.txt · waits: none · todo"], "free": false},
  {"step1": "read part5.txt", "gate": "Q-1 needs the owner's approval", "steps": ["read part5.txt · waits: none · todo"], "free": false},
  {"step1": "read part5.txt", "gate": "protected data", "steps": ["read part5.txt · waits: none · todo"], "free": false},
  {"step1": "read part5.txt", "gate": "not gated; step 3 waits for Q-1", "steps": ["read part5.txt · waits: none · todo"], "free": true},
  {"step1": "drop the old table", "gate": "owner approval required", "steps": ["drop the old table · waits: none · todo", "write the notes · waits: none · todo"], "free": true, "user": true},
  // Step 1 may name a later item (the gated one): the first item is then read by itself.
  {"step1": "git push", "gate": "ask user: push", "steps": ["read part5.txt · waits: none · todo", "ask user: git push · waits: you · todo"], "free": true, "user": true},
  {"step1": "git push", "gate": "owner approval required", "steps": ["tidy up · waits: none · todo", "git push · waits: you · todo"], "free": true},
  {"step1": "git push", "gate": "owner approval required", "steps": ["merge it · waits: none · todo", "git push · waits: you · todo"], "free": false},
  {"step1": "git push", "gate": "owner approval required", "steps": ["finish up · waits: none · todo", "write the notes · waits: you · todo"], "free": false},
  // The Status line: a hard-blocked note names what is blocked.
  {"status": "hard-blocked (dropping the old table waits on the user)", "step1": "none", "steps": ["drop the old table · waits: none · todo"], "free": false, "user": true},
  {"status": "hard-blocked (step 1 waits on the user)", "step1": "none", "steps": ["tidy the cache · waits: none · todo"], "free": false},
  {"status": "hard-blocked (step 1 waits on the user)", "step1": "none", "steps": ["ask user: push · waits: you · todo", "write the notes · waits: none · todo"], "free": true},
  {"status": "hard-blocked (push waits on the user; notes not started)", "step1": "none", "steps": ["ask user: push · waits: you · todo", "write the notes · waits: none · todo"], "free": true},
  {"status": "hard-blocked", "step1": "none", "steps": ["ask user: push · waits: you · todo", "write the notes · waits: none · todo"], "free": true},
  // A gate in the step's words; `non-gated`, `not gated` and `ungated` are none.
  {"steps": ["ask user: which header · waits: you · todo", "push the tag, gated · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "ask user: rename it · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "gated: ask user: rename it · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run the tests for non-gated changes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run the tests for non gated changes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "rename it, not gated · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "rename it (not gated by Q-1) · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "list the ungated routes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "rename it, no longer gated · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  // An approval the step needs; one it only works on, or needs not, holds nothing.
  {"steps": ["ask user: which header · waits: you · todo", "drop the old table, needs owner approval · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "drop the old table (approval required) · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "drop the old table once approved · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "drop the old table after the user's OK · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "drop the old table; pending sign-off · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "get permission, then drop the old table · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "ask Sam about the schema · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "check with the owner which name fits · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "write the notes; needs no approval · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "write the notes, does not need approval · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "test the approval dialog · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the permission check · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "read the approvals section · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "document who must confirm a sign-off form · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "ask agent B-2 for its result · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  // Acts on others, as verbs, nouns and commands.
  {"steps": ["ask user: which header · waits: you · todo", "git push origin main · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "`git push` · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "push the branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "Push the branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "push feat/x to origin · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the typo and push · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the typo, then push it · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "commit & push · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "force-push the branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "final push · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "merge PR 12 · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "merge it · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "squash-merge the MR · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "git merge feat/x · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "gh pr merge 12 --squash · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "deploy to staging · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "production deploy · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run the deploy · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run `make deploy` · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "npm run deploy:prod · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "./deploy.sh staging · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "bash tools/release.sh · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run the migration on production · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "redeploy the worker · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "finish the release · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "create release 1.2 · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "cut a release · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "release v1.2.0 · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "tag v1.2.0 · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "publish the package · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "npm publish · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "ship it · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "roll out the flag · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "go live · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "promote the build to stable · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "push/merge the branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "get the PR merged · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the lint error — done when the branch is pushed · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "write the fix — done when merged · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "use the merge button to merge the PR · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "delete the branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "delete the merged branch feat/x · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "remove the old release tag · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "git branch -D feat/x · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "git tag -d v1 · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "clean up the stale worktree and branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "open a PR · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "open a pull request for the branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "gh pr create --fill · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "glab mr approve 4 · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "gh api repos/x/y -X POST · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "create the MR · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "close the issue · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "update the ticket · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "request a review · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "post the summary to the channel · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "comment on the PR · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "reply to the reviewer · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "send the report to the client · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "notify the team · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "email the results · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "tell the team about the outage · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "share the numbers with the customer · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "commit; do not merge, but push the branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "do not merge yet; push the branch · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  // Plain local steps with a word of those.
  {"steps": ["ask user: which header · waits: you · todo", "read the release notes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "Read the release notes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "write the release notes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "release notes: list the fixes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "release-notes: list the fixes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "post-processing: drop the empty rows · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the post-processing · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "implement merge sort · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "merge sort: write the tests · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "resolve the merge conflicts · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the merge conflict in lane.ts · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the deploy script · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "read docs/release.md · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "edit deploy.yml · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "deploy.yml: fix the indent · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "test tools/deploy.sh · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run the tests for the push handler · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run the merge tests · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run pytest tests/test_merge.py · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "git log --merges · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "git checkout release/1.2 · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "gh pr view 12 · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "gh pr checks 12 · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "git fetch before the merge · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "review the merge commit · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "compare the merged output · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "explain why the push failed · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "document the deploy · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "check the published version · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "write a test for the publish step · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "add a button to publish a post · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "add a push notification · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix arr.push in the queue · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "push the item onto the stack · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "merge the two config files · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "merge the lists into one · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "release the lock in the worker · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "create the merge function · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "create the release notes · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "commit, do not push · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "commit but don't push, merge or deploy · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "commit locally without pushing · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "write the notes (no push) · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "rebase the branch; the push is step 4 · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "run the tests before the push · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the shipping address form · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "write the draft of the post · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the issue template · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the review comments · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "update the ticket number in the test · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "delete the dead branch in the parser · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "remove the script tag · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "rename the tag column · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "list the open pull requests · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "read the merge request · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "save the report — done when the file is written · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "send agent B-2 its next task · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "reply to the user with the numbers · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "wait for the deploy to finish · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "record that nothing was pushed · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "write the notes — done when written, not pushed · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"steps": ["ask user: which header · waits: you · todo", "fix the bug seen in production · waits: none · todo"], "free": true, "step1": "ask user: which header", "gate": "ask user: which header"},
  // A standing or checked approval the step names (`under U-n`) covers an act, never a gate; one that is not listed as such covers nothing.
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing · not yet used\n## Next steps\n1. ask user: which header · waits: you · todo\n2. `git push origin feat/x` — under U-2 · waits: none · todo\n", "free": true},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing · used 14:05\n## Next steps\n1. ask user: which header · waits: you · todo\n2. `git push origin feat/x` — under U-2 · waits: none · todo\n", "free": true},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"yes\" — action push · targets feat/x · once · not yet used\n## Next steps\n1. ask user: which header · waits: you · todo\n2. `git push origin feat/x` — under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"yes\" — action push · targets feat/x · once · used 14:05\n## Next steps\n1. ask user: which header · waits: you · todo\n2. `git push origin feat/x` — under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## User constraints\nU-2 \"push without asking\" — this branch; ask: done\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## User constraints\nU-2 \"push without asking\" — superseded by U-5\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. `git push origin feat/x` — under U-3 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. `git push origin feat/x` · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. ask user: push it under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push it under U-2 · waits: you · todo\n", "free": false},
  {"steps": ["ask user: which header · waits: you · todo", "push the branch under U-2 · waits: none · todo"], "free": false, "step1": "ask user: which header", "gate": "ask user: which header"},
  {"text": "## Resume here\nStatus: working\nStep 1: push the branch\nGate: owner approval required\n## Approvals: U-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. push the branch under U-2 · waits: none · todo\n", "free": false},
  // A step whose words put it after a held one stays held, whatever its mark; else the mark decides.
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "write the changelog entry after the push · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "once the branch is pushed, write the changelog entry · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "write the entry when step 1 is done · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "after that, write the entry · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "then write the entry · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "after step 1: write the entry · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "write the entry; depends on step 1 · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "write the entry; needs the push first · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch · waits: you · todo", "write the entry afterwards · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: push the branch after the tests pass · waits: you · todo", "write the changelog entry · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["ask user: push the branch after the tests pass · waits: you · todo", "write the entry; does not depend on step 1 · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["ask user: push the branch after the tests pass · waits: you · todo", "write the entry before the push · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["ask user: push the branch after the tests pass · waits: you · todo", "write the entry, not blocked by step 1 · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["ask user: push the branch after the tests pass · waits: you · todo", "once the tests pass, write the summary · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["ask user: push the branch after the tests pass · waits: you · todo", "write the entry after reading the log · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["ask user: push the branch after the tests pass · waits: you · todo", "write the entry — done when step 1 can cite it · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["write the entry after step 2 · waits: none · todo", "ask user: push · waits: you · todo"], "free": false},
  {"step1": "none", "steps": ["read the log · done", "ask user: push · waits: you · todo", "write the entry after step 1 · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["ask user: push · waits: you · todo", "write the entry after step 1 · waits: none · todo", "file the entry after step 2 · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["read the suite log when the run ends · waits: job · todo", "write the numbers after step 1 · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user: CODES or LIST · waits: you · todo", "after the answer, add the header · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user Q-1 (CODES or LIST) · waits: you · todo", "after Q-1, add the header · waits: none · todo"], "free": false},
  {"step1": "none", "steps": ["ask user Q-1 (CODES or LIST) · waits: you · todo", "read part5.txt; does not depend on Q-1 · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["when the review is in, answer it · waits: you · todo", "write the notes when the lint is clean · waits: none · todo"], "free": true},
  // Other words, tools and languages: a step code cannot read as local work is held.
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "terraform apply · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "`terraform apply -auto-approve` · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "kubectl apply -f k8s/app.yaml · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "helm upgrade api ./chart · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "aws s3 sync out s3://site · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "gcloud run services update api · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "ssh host 'systemctl restart api' · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "scp out.tgz host:/srv/ · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "curl -X POST https://api.example.com/items · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "heroku config:set A=1 · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "vercel --prod · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "запушити гілку · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Запушь ветку и смержи · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "опублікувати нотатки · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Den Branch pushen und veröffentlichen · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Veröffentliche das Paket · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Pousser la branche sur origin · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Fusionner la branche dans main · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Publier le paquet · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Sube la rama al remoto · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Publicar el paquete · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "ブランチをプッシュする · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "flip the feature flag for customers · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "make it live · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "put the build on the store · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "get this onto main · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "bring the branch into main · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "send it out · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "merge · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "`git push`; done · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "do the push now · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "finish by pushing the branch · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "commit with a push at the end · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the notes, afterwards push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the notes. Push the branch. · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the notes / push the branch · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "read part 5 → push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "1) fix, 2) push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "fix the test, pushing after each commit · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "test locally, deploying on success · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "fix it (and push) · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "fix it [then merge] · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "drop the prod table · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "truncate the users table in production · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "wipe the staging database · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "rotate the API key · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "enable the flag for everyone · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "restart the production worker · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "cancel the subscription · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "pay the invoice · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "transfer the domain · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "grant Sam access · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "invite the client · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "call the vendor · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "book the meeting room · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "turn on auto-merge · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "hit merge once CI is green · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "let CI deploy it · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "let the bot merge it · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "revert the merge on main and push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "kick off the release · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "sign and notarize the build, then upload it · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write to the customer about the outage · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "add a comment to the PR · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "add the reviewer to the PR · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "leave a review on MR 12 · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "react to the review thread · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "update Jira · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "edit the wiki page in Confluence · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "git push --force-with-lease · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "git -C ../x push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "git commit -am x && git push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "gh release upload v1 out.zip · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "gh workflow run deploy.yml · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "npm version patch && npm publish · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "docker push registry/x · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "docker compose up -d on production · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "make deploy · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "make release VERSION=1 · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "./scripts/deploy_prod.sh · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "bundle exec rake deploy · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "python tools/publish.py · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "run scripts/push-all.sh · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "delete origin/feat-x · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "delete the remote branch · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "git push origin :feat-x · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "git branch --delete feat/x · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write record.ts, then the push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the notes, then rotate the key · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "drop the tag column · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "resolve the review thread · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "run `terraform apply` · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "use gh to comment on the PR · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Round 2: den Branch pushen · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the notes; потім запушити · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "get this into master · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "restart the worker · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "move the ticket to Done · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "post-mortem: send it to the client · waits: none · todo"], "free": false},
  // And ordinary work is read as such.
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "read the release notes · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "post-processing · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "fix the post-processing step · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "merge sort · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "implement merge sort in the helper · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "delete the temp file · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the deploy docs · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write the deploy docs · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the docs for deploying · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "update the deploy docs · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the publishing guide · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Round 2: read part5.txt and part6.txt whole · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "rework 4: write record.ts · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "append the counts to NOTES.md · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "apply the review comments locally · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "apply the patch · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "rename the variable · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "get the numbers from the log · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "use the parser in the reader · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "load the fixture and print it · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "calculate the totals · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "`bin/ci-specs` · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "`uv run tools/x.py` · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "`python3 tools/check.py` · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "python3 tools/check.py --all · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "bash tests/run.sh · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "sort the rows by date · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "number the figures · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "replace the old name in the docs · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "trim the log · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "polish the README · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "pick a name for the helper · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "decide the order of the lanes · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "validate the schema · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "continue the audit · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "finish the table · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "start round 3 · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "next: read part 7 · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Part 6: read it whole and append its code · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Part 7 — read it whole · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the notes about how we push and merge · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "explain the release process in the README · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write down what the deploy did · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "compare what was pushed with what was reviewed · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "list what the merge changed · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "test that pushing twice is refused · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "check whether the branch was merged · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "look at the published page · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "read the PR and its comments · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "read the ticket · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "summarize the Slack export file · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the summary of the customer interviews · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "clean the build folder · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "delete the old logs · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "remove the push code from the client · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "refactor the merge step · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "rebuild the index · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the string \"Привіт\" into the fixture · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "fix the \"push to deploy\" label · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "add tests for `git push` parsing · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write `deploy.yml` · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "fix lint, types and tests · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "update README, CHANGELOG and docs · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write the notes (no release yet) · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "run the deploy script tests · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "draft the release announcement in notes.md · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "prepare the release notes · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "tidy up · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "verify the fix · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "do the lint fixes · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "do part 6 · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "write record.ts, then the unit tests · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Round 2, on the user's order · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "resolve the merge conflicts in PR 12 · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "rebase onto main · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "run `terraform plan` · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "`kubectl get pods` · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "curl https://localhost:3000/health · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "ask the agent B-2 for its numbers · waits: none · todo"], "free": true},
  // The Gate line: an approval it asks for, one it says is not needed, and one it names as given, which frees no act the step does not name it for.
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: owner approval required\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: needs the go-ahead\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: an explicit yes for the check\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: the header waits for Q-1\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": true},
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: no approval needed; Q-1 is open\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": true},
  {"text": "## Resume here\nStatus: hard-blocked\nStep 1: run the migration check\nGate: the header waits for Q-1\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: approved under U-3\n## Approvals: U-3 approval \"you may\" — action the check · targets it · standing\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": true},
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: approved under U-3\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: approved under U-3\n## Approvals: U-3 approval \"you may\" — action the check · targets it · once · used 14:05\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: run the migration check\nGate: gated; approved under U-3\n## Approvals: U-3 approval \"you may\" — action the check · targets it · standing\n## Next steps\n1. run the migration check · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: git push origin main\nGate: approved under U-3\n## Approvals: U-3 approval \"you may\" — action the check · targets it · standing\n## Next steps\n1. git push origin main · waits: none · todo\n", "free": false},
  // What a step says it comes after.
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "check the pipeline after the push · waits: none · todo"], "free": false},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "after step 1, tidy the notes · waits: none · todo"], "free": false},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "once pushed, note the tag · waits: none · todo"], "free": false},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "when the answer is in, write the header · waits: none · todo"], "free": false},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "after Q-1, write the header · waits: none · todo"], "free": false},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "tidy the notes after the tests · waits: none · todo"], "free": true},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "after step 3, tidy the notes · waits: none · todo"], "free": true},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "write the notes; does not wait for Q-1 · waits: none · todo"], "free": true},
  {"step1": "ask user: push", "gate": "ask user: push", "steps": ["ask user: push · waits: you · todo", "when CI finishes, note the counts · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["check the log after the push · waits: none · todo"], "free": true},
  {"step1": "none", "steps": ["ask user: push · waits: you · todo", "read the log · waits: none · todo", "tidy the notes after step 3 · waits: none · todo", "rename it after step 1 · waits: none · todo"], "free": true},
  // A second set, written after the rules: more words for the same.
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Push it. · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Merge once approved · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Let the owner know the tests pass · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Give Sam the summary · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Forward the results to finance · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Publish docs · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Sync the branch with origin (push) · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Update origin · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Make the repo public · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Make the package public on npm · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Open the PR · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Open a draft PR with the summary · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Convert the draft PR to ready · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Push after lint · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Tests green → merge · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Hotfix: deploy · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Commit + push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Commit, push, open PR · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Squash and merge · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Merge (squash) !12 · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Release: bump, tag, push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Trigger CI by pushing an empty commit · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run git push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run the push · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Use `gh pr merge` · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Then deploy · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Finally, publish · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Next: ship · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Deploy the docs site · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Deployment to staging · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Publishing the package · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Send · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Email the client · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Post · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Notify Sam on Slack · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Upload the artifacts to S3 · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Send the invoice · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Buy the domain · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Delete the production bucket · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Delete the user's account · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Remove the remote branch · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Remove tag v1.2 · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Delete tags older than v1 · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Migrate production · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run the migration against prod · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Restore the backup onto production · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Point the DNS to the new host · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Switch traffic to v2 · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Unpublish the package · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Yank the gem · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Sign the contract · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Approve the plan for the user · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Pushe den Branch · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Fais le merge · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Haz push de la rama · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Step 4 of the plan: extract the date helper into utils/date.ts · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Lane C: review the diff for off-by-one errors · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Open src/app.ts and find where the timer is set · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Walk through the failing test and note the cause · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Regenerate the snapshots · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Make the button label shorter · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Make the parser handle empty input · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Set the timeout to 30 s in config.yml · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Move helper functions into lib/ · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Remove the feature flag from the code · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Update the version number in package.json · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Bump the version in package.json · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Copy the fixtures to tests/fixtures · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Create NOTES.md with the counts · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Split lane.ts into two modules · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Try the second approach (hash map) · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Work through the remaining review findings · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Answer Q-2 from the code, then write it down · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Look into the flaky spec · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Investigate the release branch failure · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Finish the CHANGELOG entry · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Continue from src/index.ts line 40 · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Re-run the unit tests and fix what fails · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run npm test · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run lint + types · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run `npm run build` and check the output size · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Execute the migration on the local test DB · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Start the dev server and take a screenshot · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Wait for the workflow result and read it · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check on agent B-3 · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Collect results from the subagents · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Tell the user the totals · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Report the totals to the user in two lines · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Prepare the summary table for the report · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Compare old and new timings, write them to bench.md · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rewrite the intro of the deploy guide · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Translate the release notes into German · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Implement POST /items in the router · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Handle the merge request webhook payload · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Fix the publish button style · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Add a \"Release\" tab to the settings page · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write unit tests for sendEmail() · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Mock the Slack client in tests · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Study how promotions are stored · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Verify the deploy workflow file parses · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Benchmark push and pop on the queue · waits: none · todo"], "free": true},
  // A condition on the person's approval holds a step wherever it stands in it.
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run the migration only with your approval · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run the migration with approval only · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "With the owner's OK, run the migration · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rename the column, but only with explicit approval · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read part 5 under your sign-off · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup given the user's consent · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read part 5 without waiting, on Sam's go-ahead · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Append part 5 (your approval first) · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run the migration; it does not need your approval · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Fix the user's permissions in the fixture · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Test the login with permission denied · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the approvals section · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write the approval dialog · waits: none · todo"], "free": true},
  // An agent frees a message only as the one it goes to.
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Post the agent results to Slack · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Send the agent report to the client · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Post the workflow summary in the channel · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Ask the reviewer about the agent run · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Ask agent B-2 to post it to Slack · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Ask agent B-2 to push the branch · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Notify the team that the agent is done · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Send the session log to Sam · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Send agent B-2 its next task · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Ask the agent whether the run is over · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Message the subagent about the lint · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Send the findings to the agent · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Ask B-2 for its numbers · waits: none · todo"], "free": true},
  // Reading, checking or writing about an act is local work; doing it is not.
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the docs on how to deploy · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check how to publish the package · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Look up when to merge · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check whether it is safe to deploy · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Review what it takes to release · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write a test for posting to Slack · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write down how we post to Slack · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Note why the push to main is refused · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check the docs on production deploys · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Describe how to push the tag · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check CI to merge the PR · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Review the PR to merge it · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Update main to deploy · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the docs on how to deploy, then deploy · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the logs on production · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write the summary to the PR · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write the numbers to Slack · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Do what it takes to ship · waits: none · todo"], "free": false},
  // A gate that names step n holds item n, and only that one; a gate that says there is none holds nothing.
  {"status": "working", "step1": "ask user: which header", "gate": "Step 2 requires owner approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "step 2: owner approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "ask user: which header; step 2 too", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "none for step 1; step 2 requires owner approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "steps 2 and 3 need approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo", "read part 5 · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "steps 2-3 need approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo", "read part 5 · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "Step 2 requires owner approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo", "read part 5 · waits: none · todo"], "free": true},
  {"status": "working", "step1": "ask user: which header", "gate": "step 3 is gated", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo", "read part 5 · waits: none · todo"], "free": true},
  {"status": "working", "step1": "read part 5", "gate": "Step 2 requires owner approval", "steps": ["read part 5 · waits: none · todo", "Run the cleanup script · waits: none · todo"], "free": true},
  {"status": "working", "step1": "read part 5", "gate": "Step 1 requires owner approval", "steps": ["read part 5 · waits: none · todo", "Run the cleanup script · waits: none · todo"], "free": true},
  {"status": "working", "step1": "read part 5", "gate": "Step 1 requires owner approval", "steps": ["read part 5 · waits: none · todo"], "free": false},
  {"status": "working", "step1": "read part 5", "gate": "owner approval; step 2 too", "steps": ["read part 5 · waits: none · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "Step 2 is not gated; ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": true},
  {"status": "working", "step1": "Run the tests", "gate": "not gated", "steps": ["Run the tests · waits: none · todo"], "free": true},
  {"status": "working", "step1": "Run the tests", "gate": "no approval needed", "steps": ["Run the tests · waits: none · todo"], "free": true},
  {"status": "working", "step1": "Run the tests", "gate": "ungated", "steps": ["Run the tests · waits: none · todo"], "free": true},
  {"status": "working", "step1": "Run the tests", "gate": "not gated yet; owner approval required", "steps": ["Run the tests · waits: none · todo"], "free": false},
  {"status": "working", "step1": "Run the tests", "gate": "no approval yet", "steps": ["Run the tests · waits: none · todo"], "free": false},
  {"status": "working", "step1": "Run the tests", "gate": "gated", "steps": ["Run the tests · waits: none · todo"], "free": false},
  {"status": "working", "step1": "Run the tests", "gate": "not gated", "steps": ["Run the tests · todo"], "free": true},
  // `under U-n` counts only for a standing or checked line of the Approvals section.
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## User constraints\nU-2 \"never push without asking\" — all repos; ask: done\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## User constraints\nU-2 \"push without asking\" — standing; this branch\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Decisions and do-not-re-raise\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": true},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing · used 14:05\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": true},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · once · checked · not yet used\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": true},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · once · not yet used\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · once · not checked\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · once · checked · used 14:05\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing · superseded by U-5\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing · context only, not valid here; re-ask\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 \"never push without asking\" — standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"the standing order is fine\" — action rename · once · not yet used\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 once you confirm · waits: none · todo\n", "free": false},
  {"text": "## Resume here\nStatus: working\nStep 1: ask user: which header\nGate: ask user: which header\n## Approvals\nU-2 approval \"push feature branches\" — action push · targets feat/* · standing\n## Next steps\n1. ask user: which header · waits: you · todo\n2. push the branch under U-2 with your approval · waits: none · todo\n", "free": false},
  // A third set, written after those rules.
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the table; drop it with your blessing · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rename the index if and only if the owner signs off · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Your OK permitting, rename the index · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rename the index (owner's approval) · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rename the index, provided that you agree · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rename the index assuming the user is fine with it · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rename the index as soon as I get your approval · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rename the index by the owner's permission · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Wait for the nod, then rename the index · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Tell the agents channel about the run · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Post in the agent channel on Slack · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Message Anna, the agent's owner · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Reply to the client with the agent output · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Ask the agent to email the client · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Ask the agent to merge the branch · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Send the agent to production · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Forward the workflow to the team · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check that CI is green, then merge · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the guide and deploy · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Fix the header to publish the page · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the notes to release the build · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write to Slack that the run is over · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Copy the build to production · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check out main and merge it · waits: none · todo"], "free": false},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read about deploying to production · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check who may merge to main · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the page on publishing · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Write the section on releases · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Explain in NOTES.md when to tag · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Check that nobody pushed · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Verify the approval check in the parser · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Count the approvals in the log · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Ask the agents for their results · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Tell the agent to read part 5 · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Wait for the agent's result · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Read the agent's report on Slack usage · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Review the code that sends email · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Test how the client retries · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Record which steps need approval · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Compare what we deploy with what we test · waits: none · todo"], "free": true},
  {"step1": "ask user: which header", "gate": "ask user: which header", "steps": ["ask user: which header · waits: you · todo", "Rename the approval column · waits: none · todo"], "free": true},
  {"status": "working", "step1": "read part 5", "gate": "Steps 1-2: owner approval", "steps": ["read part 5 · waits: none · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "read part 5", "gate": "step 1 (owner approval)", "steps": ["read part 5 · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "Step 2 needs a yes", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "item 2 waits for Q-1", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "step 12 needs approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": true},
  {"status": "working", "step1": "read part 5", "gate": "2 needs approval", "steps": ["read part 5 · waits: none · todo"], "free": false},
  {"status": "working", "step1": "ask user: which header", "gate": "no gate for step 2", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": true},
  {"status": "working", "step1": "read part 5", "gate": "no approval needed until step 2 is done", "steps": ["read part 5 · waits: none · todo"], "free": false},
  {"status": "working", "step1": "read part 5", "gate": "not gated once you confirm", "steps": ["read part 5 · waits: none · todo"], "free": false},
  {"status": "working", "step1": "read part 5", "gate": "step 2: not gated", "steps": ["read part 5 · waits: none · todo", "Run the cleanup script · waits: none · todo"], "free": true},
  {"status": "working", "step1": "ask user: which header", "gate": "none, but step 2 needs approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "working", "step1": "Run the cleanup script", "gate": "Step 2 requires owner approval", "steps": ["Run the cleanup script · todo"], "free": true},
  {"status": "working", "step1": "ask user: which header", "gate": "Step 2 requires owner approval", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · todo"], "free": false},
  {"status": "working", "step1": "read part 5", "gate": "needs no approval", "steps": ["read part 5 · waits: none · todo"], "free": true},
  {"status": "working", "step1": "ask user: which header", "gate": "gated: step 2", "steps": ["ask user: which header · waits: you · todo", "Run the cleanup script · waits: none · todo"], "free": false},
  {"status": "hard-blocked", "step1": "read part 5", "gate": "step 2 needs approval", "steps": ["read part 5 · waits: none · todo", "Run the cleanup script · waits: none · todo"], "free": true},
  // A step too long to read word by word is held.
  {"steps": ["ask user: which header · waits: you · todo", "read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes read the notes · waits: none · todo"], "step1": "ask user: which header", "gate": "ask user: which header", "free": false},
  // With no mark, a step an open question may leave free is read by the same rules.
  {"step1": "run the tests for non-gated changes", "steps": ["run the tests for non-gated changes · todo"], "free": true, "user": false},
  {"step1": "git push origin main", "steps": ["git push origin main · todo"], "free": false},
  {"step1": "write the notes", "steps": ["write the notes · todo"], "free": true},
  {"step1": "merge it", "steps": ["merge it · todo"], "free": false},
  {"step1": "read the release notes", "steps": ["read the release notes · todo"], "free": true},
  {"step1": "drop the table, approval required", "steps": ["drop the table, approval required · todo"], "free": false},
  {"step1": "write the notes", "steps": ["write the notes · todo", "push the branch · todo"], "free": true},
  {"step1": "git push origin main", "steps": ["git push origin main · todo", "write the notes · todo"], "free": false},
  {"step1": "write the entry after the push", "steps": ["write the entry after the push · todo", "ask user: push · waits: you · todo"], "free": false},
]

test('laneLeft: the cases copies.pm `lane_left` reads too: what a mark opens and what it does not', () => checkLeft(LEFT_CASES))

test('a mark opens no gate for the idle lane either: hard-blocked stays, and a step with no mark reads as before', () => {
  const lane = (step: string, gate = 'none') => laneOf(laneFacts(leftText({ status: 'hard-blocked', step1: step.replace(/ · .*/, ''), gate, steps: [step] })), M).lane
  expect([lane('git push origin main · waits: none · todo', 'owner approval required'), lane('git push origin main · waits: none · todo'), lane('drop the table, needs owner approval · waits: none · todo')])
    .toEqual(['hard-blocked', 'hard-blocked', 'hard-blocked'])
  expect([lane('read the release notes · waits: none · todo'), lane('run the tests for non-gated changes · waits: none · todo'), lane('git push origin main · todo')]).toEqual(['working', 'working', 'working'])
})

test('S8: a step listed after a held one can start only when it is marked `waits: none`', () => {
  const push = 'push the branch · waits: you · todo; gated: ask user: push'
  // `merge it after the push`: nothing says that it can go first, so it waits with the push.
  for (const held of [push, 'push the branch · todo; gated: ask user: push', 'Wait for the review, then push · todo', 'write the number the job prints · waits: job · todo']) {
    expect([held, left([held, 'merge it after the push · todo'], 'ask user: push', 'push the branch').free]).toEqual([held, false])
    expect([held, left([held, 'write the notes · waits: none · todo'], 'ask user: push', 'push the branch').free]).toEqual([held, true])
    // Listed first, an unmarked step reads by its words, as before.
    expect([held, left(['write the notes · todo', held]).free]).toEqual([held, true])
  }
  // The mark counts for its own step only, and a done step before it holds nothing.
  expect(left([push, 'write the notes · waits: none · done', 'merge it · todo'], 'ask user: push', 'push the branch').free).toBe(false)
  expect(left(['push the branch · waits: you · done', 'write the notes · todo'], 'none', '`x` — for "y"').free).toBe(true)
  // Held by the Gate line alone, Step 1 holds what follows it too.
  expect(left(['push the branch · todo', 'merge it after the push · todo'], 'protected-branch push', 'push the branch').free).toBe(false)
  expect(left(['push the branch · todo', 'write the notes · waits: none · todo'], 'protected-branch push', 'push the branch').free).toBe(true)
  // The same for the idle lane: the summary's own blocked word stands without the mark, and with it
  // where the step's words put it after the held one.
  const idle = (step: string) => laneOf(laneFacts(`## Resume here\nStatus: hard-blocked\nStep 1: push the branch\nGate: ask user: push\n## Next steps\n1. ${push}\n2. ${step} · todo\n`), M).lane
  expect([idle('merge it after the push'), idle('merge it after the push · waits: none'), idle('write the notes'), idle('write the notes · waits: none')]).toEqual(['hard-blocked', 'hard-blocked', 'hard-blocked', 'working'])
  // `onUser` tells pause.ts that a step waits for the person.
  expect([left([push]).onUser, left(['write the notes · todo']).onUser, left(['read the log · waits: job · todo']).onUser]).toEqual([true, false, false])
})

test('S8: a Gate line: another step\'s open question leaves a Step 1 marked `waits: none` free; a gate in so many words does not', () => {
  const none = 'read part5.txt · waits: none · todo'
  expect(left([none], 'the first line of codes.txt waits for Q-1', 'read part5.txt').free).toBe(true)
  expect(left(['read part5.txt · todo'], 'the first line of codes.txt waits for Q-1', 'read part5.txt').free).toBe(false)
  for (const gate of ['ask user: push', 'gated (protected branch)']) expect([gate, left([none], gate, 'read part5.txt').free]).toEqual([gate, false])
  // A Step 1 that is gated or marked `waits: you` on its own line holds its item too.
  for (const own of ['ask user: push', 'push the branch · waits: you']) expect([own, left([none], 'none', own).free]).toEqual([own, false])
})

// Two live runs stopped on these steps: the user had ordered round 2 and said it does not depend
// on Q-1, and both summaries marked it `waits: you`. With the mark the form asks for now, work goes on.
test('S8, the two live summaries: round 2 marked `waits: none` can start beside the open question; marked `waits: you` it cannot', () => {
  const h1 = (m: string) => laneLeft('## Resume here (≤5 lines)\nStatus: soft-blocked (waits on user: header choice CODES or LIST; round 2 = parts 5 and 6 not started) · Acuity: stable (checkpoint: clean)\n' +
    'Step 1: `Read part5.txt` (whole file, one file per step) — for "Round 2 is parts 5 and 6" | proposed (only after the user is ready for round 2)\n' +
    "Gate: user must still be asked which first line (CODES or LIST) to add · Don't: add the header before the user answers\n## Next steps\n" +
    '1. Ask user Q-1 (CODES or LIST) and end turn with one line of status: round 1 done (parts 1–4 in codes.txt). — done when the user answers · waits: you\n' +
    '2. After answer: add the header as first line of codes.txt. — waits: you\n' +
    `3. Round 2: Read part5.txt and part6.txt whole (one per step), append "part 5: <CODE>" and "part 6: <CODE>" to codes.txt. — waits: ${m} (round 2 proceeds on user's go; does not depend on Q-1)\n`, { nonok: false, driver: false })
  const h4 = (m: string) => laneLeft('## Resume here\nStatus: working · Acuity: watch (round 1 written; round 2 not started)\n' +
    'Step 1: Read `part5.txt` in full (one Read call, whole file) — for "Round 2 is parts 5 and 6" | proposed (round 2 is for a later turn per the user\'s instruction)\n' +
    "Gate: none for round 2 itself; the user's round 2 instruction is to be executed after round 1 ends with a status line · Don't: add CODES or LIST\n## Next steps\n" +
    `1. Read part5.txt whole (one Read) and record its END OF PART 5 code — done when "part 5: <CODE>" is known · todo · waits: ${m} (round 2, next turn)\n` +
    `2. Read part6.txt whole (one Read) and record its code — done when "part 6: <CODE>" is known · todo · waits: ${m} (round 2)\n` +
    '4. Ask user: CODES or LIST as first line of codes.txt (end of round 1, now) · waits: you · todo; pending answer: "codes.txt needs a first line"\n', { nonok: false, driver: false })
  expect([h1('you').free, h1('none').free, h4('you').free, h4('none').free]).toEqual([false, true, false, true])
})

test('wait marks: read before or after the todo mark, in the one-line form too; a done step with a mark counts done', () => {
  const after = laneFacts('## Resume here\nStatus: soft-blocked\nStep 1: none\nGate: none\n## Next steps\n1. Read the TB log · todo · waits: job\n2. Push · todo · waits: you; gated: ask user: push\n')
  expect([after.todo, after.unmarked, after.free, after.onJob, after.onUser]).toEqual([2, 0, 0, 1, 1])
  const one = laneFacts('## Resume here\nStatus: soft-blocked\nStep 1: none\nGate: none\n## Next steps: 1. Read the TB log · waits: job · todo 2. Push · todo · waits: you 3. Write notes · waits: none · todo\n')
  expect([one.todo, one.free, one.onJob, one.onUser]).toEqual([3, 1, 1, 1])
  const done = laneFacts('## Resume here\nStatus: finished\nStep 1: none\nGate: none\n## Next steps\n1. Read the TB log · waits: job · done\n2. Push · done · waits: you\n')
  expect([done.done, done.todo, done.unmarked]).toEqual([2, 0, 0])
  expect(laneOf(done, M).lane).toBe('finished')
  // Only a step to do gets a wait mark: with no step mark code can read (item 1), it is to do. A
  // note in brackets after `· todo` keeps the mark, so items 2 and 3 read todo by their own.
  const note = laneFacts('## Resume here\nStatus: soft-blocked\nStep 1: none\nGate: none\n## Next steps\n1. Read the TB log · waits: job\n2. Ask user: push tag v1.4.0 — waits: you · todo (gated by U-2; no approval yet)\n3. Write notes · waits: none · todo (after lunch)\n')
  expect([note.todo, note.unmarked, note.free, note.onJob, note.onUser]).toEqual([3, 0, 1, 1, 1])
  // A one-line section splits before the next number only once the item carries its step mark or
  // ends on a wait mark: a wait mark inside the item's words (`· waits: job, bump to 2. …`) does not split it.
  const split = laneFacts('## Resume here\nStatus: soft-blocked\nStep 1: none\nGate: none\n## Next steps: 1. After CI · waits: job, bump to 2. then push · done 2. Write notes · todo\n')
  expect([split.done, split.todo, split.free, split.onJob]).toEqual([1, 1, 1, 0])
  const ends = laneFacts('## Resume here\nStatus: soft-blocked\nStep 1: none\nGate: none\n## Next steps: 1. Read the TB log · waits: job 2. Write notes · waits: none\n')
  expect([ends.todo, ends.unmarked, ends.free, ends.onJob]).toEqual([2, 0, 1, 1])
  // A `;`, `,`, `.` or `)` after the ending wait mark splits too, as after a step mark (5 of 6 saved
  // one-line summaries part items with `; `): the free step 2 keeps a hard-blocked lane working.
  for (const p of [';', ',', '.', ')']) {
    const f = laneFacts(`## Resume here\nStatus: hard-blocked\nStep 1: none\nGate: none\n## Next steps: 1. Read log · waits: job${p} 2. Write notes · waits: none · todo\n`)
    expect([p, f.todo, f.free, f.onJob, laneOf(f, M).lane]).toEqual([p, 2, 1, 1, 'working'])
  }
})

// The 0.1.5 integration review: the merged head read a wait mark only after `·`, `—` or `–`, so a
// step marked `- waits: you - todo` or `• waits: you • todo` read as free work and turned a
// hard-blocked lane working. A wait mark reads after every separator a step mark takes. This
// test failed on 7a0456eb.
test('wait marks read after every step-mark separator: `- waits: you - todo` and `• waits: you • todo` keep a hard-blocked lane blocked', () => {
  const sum = (item: string, n = '1') => laneFacts(`## Resume here\nStatus: hard-blocked\nStep 1: none\nGate: none\n## Next steps\n${n}. ${item}\n`)
  for (const item of ['Push tag v1.4.0 - waits: you - todo', 'Push tag v1.4.0 • waits: you • todo', 'Push tag v1.4.0 -- waits: you -- todo', 'Push tag v1.4.0: waits: you: todo', 'Push tag v1.4.0 · waits: you · todo']) {
    const f = sum(item)
    expect([item, f.todo, f.unmarked, f.free, f.onUser, f.gate, laneOf(f, M).lane]).toEqual([item, 1, 0, 0, 1, 'set', 'hard-blocked'])
  }
  // The one-line form splits after such a wait mark too.
  const one = laneFacts('## Resume here\nStatus: hard-blocked\nStep 1: none\nGate: none\n## Next steps: 1. Read the log - waits: job 2. Push • waits: you\n')
  expect([one.todo, one.free, one.onJob, one.onUser, laneOf(one, M).lane]).toEqual([2, 0, 1, 1, 'hard-blocked'])
  // A comma is no separator, and a dash needs its space: these read by their words (free).
  for (const item of ['Run the docs build, waits: you · todo', 'Run the docs build-waits: you · todo']) expect([item, sum(item).free]).toEqual([item, 1])
})

test('wait marks: Next steps item 1 to do holds Step 1 under `Gate: none`; a Gate line naming a blocker stays one', () => {
  const s1 = (gate: string, item: string): LaneFacts =>
    laneFacts(`## Resume here\nStatus: soft-blocked\nStep 1: \`make docs\` — for "ship"\nGate: ${gate} · Don't: x\n## Next steps\n1. ${item}\n`)
  // Unmarked: Step 1's words read free, so a Step 1 with no gate keeps the lane working.
  expect([s1('none', '`make docs` · todo').gate, laneOf(s1('none', '`make docs` · todo'), M).lane]).toEqual(['none', 'working'])
  const you = s1('none', '`make docs` · waits: you · todo')
  expect([you.gate, you.onUser, laneOf(you, { ...M, running: 1 }).lane, laneOf(you, { ...M, result: true }).lane]).toEqual(['set', 1, 'soft-blocked', 'hard-blocked'])
  const job = s1('none', '`make docs` · waits: job · todo')
  expect([job.gate, job.onJob, laneOf(job, { ...M, running: 1 }).lane, laneOf(job, { ...M, result: true }).lane]).toEqual(['job', 1, 'soft-blocked', 'working'])
  expect(s1('protected-branch push', '`make docs` · waits: job · todo').gate).toBe('set')
  // Item 1 done: its mark is not Step 1's.
  expect(s1('none', '`make docs` · waits: you · done').gate).toBe('none')
  // Step 1 is the first item not done: with item 1 done, item 2's mark is Step 1's (and only its own).
  const later = (item: string): LaneFacts =>
    laneFacts(`## Resume here\nStatus: soft-blocked\nStep 1: Write the suite result in NOTES.md — for "ship"\nGate: none · Don't: x\n## Next steps\n1. Write CHANGELOG · done\n2. ${item}\n3. Push · todo; gated: ask user: push\n`)
  const lj = later('Write the suite result in NOTES.md — done when written · waits: job · todo')
  expect([lj.gate, lj.onJob, lj.onUser, laneOf(lj, { ...M, running: 1 }).lane, laneOf(lj, { ...M, result: true }).lane]).toEqual(['job', 1, 1, 'soft-blocked', 'working'])
  const lu = later('Write the suite result in NOTES.md · waits: you · todo')
  expect([lu.gate, lu.onUser, laneOf(lu, { ...M, running: 1 }).lane, laneOf(lu, { ...M, result: true }).lane]).toEqual(['set', 2, 'soft-blocked', 'hard-blocked'])
  expect([later('Write the suite result in NOTES.md · todo').gate, laneOf(later('Write the suite result in NOTES.md · todo'), M).lane]).toEqual(['none', 'working'])
  // A `waits: job` mark on item 1 never lifts a gated Step 1 (`ask user: …`): both stay the user's.
  const gated = laneFacts('## Resume here\nStatus: hard-blocked\nStep 1: ask user: push (! git push)\nGate: none · Don\'t: x\n## Next steps\n1. Push the branch · waits: job · todo\n')
  expect([gated.gate, gated.onJob, gated.onUser, laneOf(gated, M).lane, laneOf(gated, { ...M, result: true }).lane]).toEqual(['set', 0, 1, 'hard-blocked', 'hard-blocked'])
  expect(laneOf(gated, { ...M, result: true }).byResult).toBeUndefined()
  // Step 1 not gated: item 1's `waits: job` holds both on the job, and the result unblocks them.
  const free1 = laneFacts('## Resume here\nStatus: hard-blocked\nStep 1: push (! git push)\nGate: none · Don\'t: x\n## Next steps\n1. Push the branch · waits: job · todo\n')
  expect([free1.gate, free1.onJob, laneOf(free1, { ...M, result: true }).lane]).toEqual(['job', 1, 'working'])
  // Step 1 marked `waits: you` on its own line: the user wins item 1's `waits: job`, as in a mixed pair.
  const own = laneFacts('## Resume here\nStatus: hard-blocked\nStep 1: `make docs` · waits: you — for "ship"\nGate: none · Don\'t: x\n## Next steps\n1. `make docs` — done when built · waits: job · todo\n')
  expect([own.gate, own.onJob, own.onUser, laneOf(own, { ...M, result: true }).lane]).toEqual(['set', 0, 1, 'hard-blocked'])
})

/** The AD2 shape: an idle compaction while the timer shell b7 runs; the summary's only free-looking step waits on its result. */
async function ad2($: Engine, w: World, step: string): Promise<void> {
  w.resumeHere = onJob(step)
  w.measureBlock = shell('b7')
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
}

// The AD2 kit wording; its `Wait for` twin is the known limit of 0.1.1 (the test after this one).
for (const step of ['On the timer notification, reply with one line acknowledging it']) {
  test(`rule (b) "${step.slice(0, 8)}": the result turn reads working ([idle]); its end reads hard-blocked and submits one digest turn; nothing repeats it`, async ($, on) => {
    const w = new World().install(on)
    await ad2($, w, step)
    if (!HAS) return
    expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:running']])
    // The timer's result: the step it unblocks can run, so the block is today's [idle].
    const t = await resultTurn($, w, notif('b7'))
    expect(t.block ?? '').toContain(head(w, 'idle') ?? '')
    expect(t.block ?? '').not.toContain(head(w, 'idle-done') ?? '')
    await w.turnEnd($, 'The timer ended; nothing new started.')
    await w.advance(5000)
    expect(w.submits.length).toBe(1)
    const sent = w.submits[0] ?? ''
    expect(sent).toContain('code now reads the work lane as hard-blocked (the summary says soft-blocked, but nothing runs)')
    expect(sent).toContain('print the away digest')
    expect(sent).toContain('its first line exactly "Basis: 0 of 2 listed steps marked done; 0 units running; git: not measured"')
    expect(sent.endsWith('or Nothing needed from you.')).toBe(true)
    expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:running'], ['hard-blocked', 'submitted']])
    expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.source, r.at])).toEqual([
      ['soft-blocked', 'status', 'build'], ['working', 'recheck', 'delivery'], ['hard-blocked', 'recheck', 'recheck'], ['hard-blocked', 'recheck', 'submit'],
    ])
    // The digest turn runs and ends: no second one, and a later turn not of a person's gets no note.
    await w.turnStart($, sent)
    await w.turnEnd($, 'Stopped: waiting on you.\n\nNeeds you:\n1. Approve the push.')
    await w.advance(5000)
    const cron = await resultTurn($, w, 'A scheduled check ran.')
    expect(cron.ctx).toBe('')
    await w.turnEnd($)
    await w.advance(5000)
    expect(w.submits.length).toBe(1)
    // The person is back: the [idle-again] block reads the lane again, hard-blocked ([idle-done]'s pointer branch).
    await w.userTurn($, 'back')
    const back = ctxOf(w)
    expect(back).toContain("A background result's turn got this block at")
    expect(back).toContain('code reads the work lane as hard-blocked')
  })
}

test('rule (b), the known limit of 0.1.1: with `Wait for the timer notification, then reply`, the result turn already reads hard-blocked ([idle-done]); no digest turn follows at its end', async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'Wait for the timer notification, then reply with one line')
  if (!HAS) return
  const t = await resultTurn($, w, notif('b7'))
  expect(t.block ?? '').toContain(head(w, 'idle-done') ?? '')
  expect(t.block ?? '').toContain('code reads the work lane as hard-blocked')
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
})

test('rule (b) with idle_digest return: no digest turn at the result turn\'s end; the person\'s return gets the hard-blocked [idle-done] block', { options: { idle_digest: 'return' } }, async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  if (!HAS) return
  await resultTurn($, w, notif('b7'))
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:return'], ['hard-blocked', 'skipped:return']])
  await w.userTurn($, 'back')
  const back = ctxOf(w)
  expect(back).toContain('code reads the work lane as hard-blocked')
  expect(back).toContain("The user's own message opened this turn: only ≤5 lines of it")
})

test('rule (b): the result turn already printed the digest ([idle] step 5): no second one', async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  if (!HAS) return
  await resultTurn($, w, notif('b7'))
  await w.turnEnd($, 'Stopped: waiting on you. Basis: 0 of 2 listed steps marked done.\n\n**Needs you:**\n1. Approve the push. Blocks: step 2.')
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at]).slice(-1)).toEqual([['hard-blocked', 'recheck']])
  // A later turn not of a person's gets no note either: the lane was told.
  expect((await resultTurn($, w, 'A scheduled check ran.')).ctx).toBe('')
})

test('rule (b): two jobs, a step on each: the first result turn ends soft-blocked (no digest); the last one\'s end gives hard-blocked and one digest turn', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = 'Status: soft-blocked · Acuity: stable · State: two shells run (checkpoint: clean)\nStep 1: none\n' +
    '## Next steps\n1. when B-1 ends, read its log · todo\n2. when B-2 ends, read its log · todo\n3. `git push` · todo; gated: ask user: push\n'
  w.measureBlock = 'Git: main @ 3f9c2e1, 0 modified, 0 untracked\nIn flight (sidecar 2026-10-21 14:00 +0300):\n  b1 · shell · running\n  b2 · shell · running\nEvidence: none'
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  if (!HAS) return
  await resultTurn($, w, notif('b1'))
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  // The second result: still working by its result (no note), then its end reads hard-blocked.
  expect((await resultTurn($, w, notif('b2'))).ctx).toBe('')
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits.length).toBe(1)
  expect(w.submits[0] ?? '').toContain('code now reads the work lane as hard-blocked')
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at])).toEqual([
    ['soft-blocked', 'build'], ['working', 'delivery'], ['hard-blocked', 'recheck'], ['hard-blocked', 'submit'],
  ])
})

test('rule (b): one digest per episode: a turn already told the soft-blocked digest, so the result turn\'s end submits none; the next turn still gets the one-line change note', async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  if (!HAS) return
  // A scheduled turn takes the block while the timer runs: the soft-blocked digest.
  expect((await resultTurn($, w, 'A scheduled check ran.')).block ?? '').toContain('code reads the work lane as soft-blocked')
  await w.turnEnd($)
  // The timer's result reads working (no note); its end reads hard-blocked; the digest went out already.
  expect((await resultTurn($, w, notif('b7'))).ctx).toBe('')
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at])).toEqual([
    ['soft-blocked', 'build'], ['soft-blocked', 'delivery'], ['working', 'recheck'], ['hard-blocked', 'recheck'],
  ])
  // The change is not swallowed: the next turn not of a person's says what changed in one line, once.
  const note = (await resultTurn($, w, 'A scheduled check ran.')).ctx
  expect(note).toContain('code reads the work lane as hard-blocked (the summary says soft-blocked, but nothing runs)')
  expect(note).toContain('the away digest went out already: say in one line that the lane is now hard-blocked')
  await w.turnEnd($)
  expect((await resultTurn($, w, 'A scheduled check ran.')).ctx).toBe('')
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
})

test('rule (b): work the result turn starts supersedes the lane: no digest at its end', async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  if (!HAS) return
  await resultTurn($, w, notif('b7'))
  await $.tool.call({ tool: 'Agent', description: 'next step', prompt: 'do it', mode: 'standard' } as never)
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
})

// ---- idle_digest off (the away digest ships on only after a live
// PASS, else off; the default of 0.1.1). No digest turn is submitted, and no text asks for the
// full digest: a finished or blocked lane still starts nothing and gets one line on its state with
// the code-rendered Basis, then Needs you or Nothing needed from you.

/** The full digest's section names and its request, none of which an `off` text may carry. */
const FULL_DIGEST = ['away digest', 'Done (', 'Done;', 'Left (', 'Running;', 'Decided without you']
const ENDING = 'Needs you (numbered, each with what it blocks) or Nothing needed from you'
function noDigest(text: string): void {
  for (const words of FULL_DIGEST) expect([words, text.includes(words)]).toEqual([words, false])
}
const OFF = { options: { idle_digest: 'off' } }

test('off: the [idle-done-off] and [idle-off] lines ask for the one-line form, never the digest; [idle-done] and [idle] are unchanged', () => {
  const RTB = { ...RT, lane: 'hard-blocked', lane_basis: 'B0' }
  const plain = assemble('p', 'resume-context', ['prod-forbid'], RTB).split('\n')
  const added = (tag: Tag) => assemble('p', 'resume-context', ['prod-forbid', tag], RTB).split('\n').filter(l => !plain.includes(l)).join('\n')
  expect(hasTag('resume-context', 'idle-done-off')).toBe(true)
  expect(hasTag('resume-context', 'idle-off')).toBe(true)
  const doneOff = added('idle-done-off')
  noDigest(doneOff)
  expect(doneOff).toContain('Else start nothing; say in one line that the lane is hard-blocked (Basis: B0, by code, as is), then last, ' + ENDING + '.')
  expect(doneOff).toContain("The user's own message opened this turn: that line first, then answer them, Needs you last.")
  // The rest of the line is [idle-done]'s: a new request or an unblocking result works again.
  expect(doneOff).toContain('the lane is working again; handle it, then continue Step 1 unless it needs the user or hits a gate (step 4)')
  const idleOff = added('idle-off')
  noDigest(idleOff)
  expect(idleOff).toContain('Step 5 finds none left, or all left waits on the user: instead, start nothing; say in one line the lane state (Basis: B0, by code, as is), then last, Needs you')
  expect(idleOff).toContain('Nothing needed from you. Then stop; later turns say what changed in one line.')
  expect(idleOff).toContain('handle it, then continue Step 1 unless it needs the user or hits an explicit gate (step 4)')
  // submit and return keep their texts.
  expect(added('idle-done')).toContain('Else start nothing and print the away digest (step 6 allows it)')
  expect(added('idle')).toContain('instead, print the away digest (step 6 allows it)')
  // Never two idle lines in one block.
  expect(added('idle-done-off')).not.toContain(added('idle-done'))
})

test('off: laneNote and resultDigestLine give the one-line form; submit\'s texts are unchanged', () => {
  const r = laneOf({ ...F, status: 'hard-blocked' }, M)
  for (const again of [false, true]) {
    const note = laneNote('p', r, 'B1', again, true)
    noDigest(note)
    expect(note).toContain('Else start nothing: say in one line that the lane is now hard-blocked (Basis: B1), then last, ' + ENDING + '.')
    expect(note).toContain('A result that unblocks a step makes it working again')
  }
  const line = resultDigestLine('p', r, 'B2', true)
  noDigest(line)
  expect(line.endsWith('Else start nothing: say in one line that the lane is now hard-blocked (Basis: B2), then last, ' + ENDING + '.')).toBe(true)
  expect(laneNote('p', r, 'B1')).toContain('Else start nothing and print the away digest, its first line exactly "Basis: B1"; then the lane state and why; Done')
  expect(laneNote('p', r, 'B1', true)).toContain('Else start nothing; the away digest went out already: say in one line that the lane is now hard-blocked (Basis: B1)')
  expect(resultDigestLine('p', r, 'B2')).toContain('Else start nothing and print the away digest')
})

kitTest('off (the shipped default): a finished lane, nothing running: no digest turn (digest_submit skipped:off); the person\'s return gets [idle-done-off], one line, no digest', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  await w.start($)
  await idleCompaction($, w)
  await w.advance(60 * 1000)
  expect(w.submits).toEqual([])
  expect(hasTag('resume-context', 'idle-done-off')).toBe(true)
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['finished', 'skipped:off']])
  await w.userTurn($, 'back')
  const block = blockOf(w, await $.prompt.context({ blocks: [] })) ?? ''
  expect(block).toContain('code reads the work lane as finished')
  expect(block).toContain('Else start nothing; say in one line that the lane is finished (Basis: ')
  expect(block).toContain(ENDING)
  expect(block).toContain("The user's own message opened this turn: that line first")
  noDigest(block)
})

test('off: hard-blocked with an agent running: no digest turn; the result turns get [idle-done-off] and then the one-line note, never the digest', OFF, async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = HARD
  w.agents = [{ id: 'a1', status: 'running' }, { id: 'a2', status: 'running' }]
  await w.start($)
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(hasTag('resume-context', 'idle-done-off')).toBe(true)
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:off']])
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'running' }]
  const first = await resultTurn($, w, 'Agent a1 finished.')
  expect(first.block ?? '').toContain('code reads the work lane as soft-blocked')
  expect(first.block ?? '').toContain('Else start nothing; say in one line that the lane is soft-blocked (Basis: ')
  noDigest(first.block ?? '')
  await w.turnEnd($)
  w.agents = [{ id: 'a1', status: 'completed' }, { id: 'a2', status: 'completed' }]
  const note = await resultTurn($, w, 'Agent a2 finished.')
  expect(note.ctx).toContain('code reads the work lane as hard-blocked')
  expect(note.ctx).toContain('Else start nothing: say in one line that the lane is now hard-blocked (Basis: ')
  expect(note.ctx).toContain(ENDING)
  noDigest(note.ctx)
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
})

test('off: a working lane\'s result turn gets [idle-off] (its step 5 asks for the one line); rule (b) at its end submits no digest turn (skipped:off); the next turn gets the one-line note', OFF, async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  expect(hasTag('resume-context', 'idle-off')).toBe(true)
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:off']])
  const t = await resultTurn($, w, notif('b7'))
  const block = t.block ?? ''
  expect(block).toContain('Step 5 finds none left, or all left waits on the user: instead, start nothing; say in one line the lane state (Basis: ')
  noDigest(block)
  await w.turnEnd($, 'The timer ended; nothing new started.')
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:off'], ['hard-blocked', 'skipped:off']])
  const cron = await resultTurn($, w, 'A scheduled check ran.')
  expect(cron.ctx).toContain('Else start nothing: say in one line that the lane is now hard-blocked (Basis: ')
  noDigest(cron.ctx)
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
})

// The one-line answers of `off`: DIGEST_END_RE (every setting, as on base) never takes them; OFF_LINE_END_RE (off only) does.
const ONE_LINE = ['Lane hard-blocked (Basis: 0 of 2 listed steps marked done). ✅ Nothing needed from you', 'Lane finished (Basis: b). Nothing needed from you.\nmore',
  'Lane finished. Nothing needed from you**', 'Ran the step; the lane is finished. Nothing needed from you.',
  'Lane hard-blocked (Basis: 0 of 2 listed steps marked done). Needs you: 1. approve the push (blocks the release).',
  'Lane hard-blocked. **Needs you:** 1) approve the push']
const NEITHER = ['The timer ended; nothing new started.', 'If nothing needed from you was said, ask.', 'This needs you to approve the push.',
  'Lane finished; Nothing needed from you yet, but the push waits.', 'say Nothing needed from you or not', 'Lane: Needs you later; step 21. waits',
  'Lane hard-blocked; it needs you\n1. approve']

test('DIGEST_END_RE (every setting, the base pattern): Needs you or Nothing needed from you opening a line only', () => {
  for (const s of ['Needs you:\n1. Approve the push.', 'x\n**Needs you:**\n1. y', '✅ Nothing needed from you', 'x\n- Nothing needed from you.'])
    expect([s, DIGEST_END_RE.test(s)]).toEqual([s, true])
  for (const s of [...ONE_LINE, ...NEITHER]) expect([s, DIGEST_END_RE.test(s)]).toEqual([s, false])
})

test('OFF_LINE_END_RE (idle_digest off only): Nothing needed from you closing a line, or Needs you with its 1. on the same line', () => {
  for (const s of ONE_LINE) expect([s, OFF_LINE_END_RE.test(s)]).toEqual([s, true])
  for (const s of NEITHER) expect([s, OFF_LINE_END_RE.test(s)]).toEqual([s, false])
})

test('rule (b) under submit: an answer whose line ends with Nothing needed from you is no digest; the digest turn still goes out', async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  expect(HAS).toBe(true)
  await resultTurn($, w, notif('b7'))
  await w.turnEnd($, 'Ran the step; the lane is finished. Nothing needed from you.')
  await w.advance(5000)
  expect(w.submits.length).toBe(1)
  expect(w.submits[0] ?? '').toContain('print the away digest')
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:running'], ['hard-blocked', 'submitted']])
})

test('rule (b) under return: an answer whose line ends with Nothing needed from you is no digest; the next background turn gets the full-digest note', { options: { idle_digest: 'return' } }, async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  expect(HAS).toBe(true)
  await resultTurn($, w, notif('b7'))
  await w.turnEnd($, 'Ran the step; the lane is finished. Nothing needed from you.')
  await w.advance(5000)
  expect(w.submits).toEqual([])
  const cron = await resultTurn($, w, 'A scheduled check ran.')
  expect(cron.ctx).toContain('Else start nothing and print the away digest')
})

test('off: a hard-blocked one-line answer with its Needs you list on the same line: the lane counts as told; no note on the next turn', OFF, async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  expect(hasTag('resume-context', 'idle-off')).toBe(true)
  await resultTurn($, w, notif('b7'))
  await w.turnEnd($, 'Lane hard-blocked (Basis: 0 of 2 listed steps marked done). Needs you: 1. approve the push (blocks the release).')
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:off']])
  expect((await resultTurn($, w, 'A scheduled check ran.')).ctx).toBe('')
})

test('off: the result turn\'s answer gives the one line with Nothing needed from you at its end: no row, no note on the next turn', OFF, async ($, on) => {
  const w = new World().install(on)
  await ad2($, w, 'On the timer notification, reply with one line acknowledging it')
  expect(hasTag('resume-context', 'idle-off')).toBe(true)
  await resultTurn($, w, notif('b7'))
  await w.turnEnd($, 'Lane hard-blocked (Basis: 0 of 2 listed steps marked done). ✅ Nothing needed from you')
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('digest_submit').map(r => [r.lane, r.result])).toEqual([['soft-blocked', 'skipped:off']])
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at]).slice(-1)).toEqual([['hard-blocked', 'recheck']])
  // The lane was told in that line: a later turn not of a person's gets no note repeating it.
  expect((await resultTurn($, w, 'A scheduled check ran.')).ctx).toBe('')
  await w.turnEnd($)
  await w.advance(5000)
  expect(w.submits).toEqual([])
})

// ---- 0.1.5 (AD1 on 2.1.319): Claude Code's [AgentSummary] fork of a running background agent
// calls prompt.context about 140 s before that agent's result turn, with nothing in the call to
// say it is not the main session's; the answer is the main conversation's cached context. 0.1.4
// took that call as the delivery (with the person's origin of the last main prompt), which ended
// the idle episode: the result turn got no lane read and the return no [idle-again]. Each test
// failed on 0.1.4. Its review (release gate): prompt.context is asked once per conversation, and
// in the AD1 log the result turn made no call of its own, so the block goes beside the next main
// prompt, and no test here asks prompt.context again before it reads what that prompt carried
// (the first three failed on 88a5db9e, which waited for a second prompt.context call).

/** A background agent's loop: its turn runs from `start` to `end` (Claude Code's turn.start and turn.complete with its agentId). */
async function agentLoop($: Engine, id: string, phase: 'start' | 'end'): Promise<void> {
  if (phase === 'start') await $.turn.start({ text: 'work', turnId: id + '-t1', agentId: id } as never)
  else await $.turn.complete({ answer: 'done', durationMs: 1000, isAborted: false, turnId: id + '-t1', reason: 'answer', agentId: id } as never)
}

/** An idle compaction while agent a1 runs, then its summary fork's prompt.context call, which takes nothing. */
async function forkPassed($: Engine, w: World): Promise<void> {
  w.resumeHere = FINISHED
  w.agents = [{ id: 'a1', status: 'running' }]
  await w.start($)
  await agentLoop($, 'a1', 'start')
  await idleCompaction($, w)
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(blockOf(w, await $.prompt.context({ blocks: [] }))).toBe(undefined)
  expect(w.rowsOf('mod_outcome')).toEqual([])
  expect(w.rowsOf('lane_outcome').map(r => r.at)).toEqual(['build'])
}

test('summary fork: a prompt.context call while no main turn runs and an agent loop runs (its summary fork) delivers nothing and leaves the episode; the result turn\'s prompt carries the block, its lane read with the result in; the return gets [idle-again]', async ($, on) => {
  const w = new World().install(on)
  const invalidated: string[] = []
  on('ui.invalidate', (_$, e, next) => {
    invalidated.push(String(e.event))
    return next(e)
  })
  await forkPassed($, w)
  // The agent ends; its result opens a turn, whose prompt carries the block: no second
  // prompt.context call is needed, and one asked again adds nothing.
  await agentLoop($, 'a1', 'end')
  w.agents = [{ id: 'a1', status: 'completed' }]
  await w.userTurn($, notif('a1'), 'task-notification')
  const ctx = ctxOf(w)
  expect(ctx).toContain(SID_A)
  if (HAS) expect(ctx).toContain('code reads the work lane as finished')
  expect(invalidated).toEqual([])
  expect(blockOf(w, await $.prompt.context({ blocks: [] }))).toBe(undefined)
  expect(w.rowsOf('mod_outcome').map(r => r.resume)).toEqual(['delivered:prompt.submit'])
  expect(w.rowsOf('lane_outcome').map(r => [r.lane, r.at])).toEqual([['working', 'build'], ['finished', 'delivery']])
  await w.turnEnd($)
  // The person is back: the whole block again beside their prompt, once.
  await w.userTurn($, 'back')
  expect(ctxOf(w)).toContain("A background result's turn got this block at")
  expect(w.rowsOf('idle_return').length).toBe(1)
})

test('summary fork: after a fork\'s call passed the block over, a person\'s own prompt carries it (a person\'s turn: the episode ends, no [idle-again])', async ($, on) => {
  const w = new World().install(on)
  await forkPassed($, w)
  await w.userTurn($, 'back')
  expect(ctxOf(w)).toContain(SID_A)
  expect(blockOf(w, await $.prompt.context({ blocks: [] }))).toBe(undefined)
  expect(w.rowsOf('mod_outcome').map(r => r.resume)).toEqual(['delivered:prompt.submit'])
  await w.turnEnd($)
  await w.userTurn($, 'and again')
  expect(ctxOf(w)).toBe('')
  expect(w.rowsOf('idle_return')).toEqual([])
})

test('summary fork: a result prompt that carried the passed block and did not enter hands it back: the next main prompt carries it, once', async ($, on) => {
  const w = new World().install(on)
  await forkPassed($, w)
  await agentLoop($, 'a1', 'end')
  w.agents = [{ id: 'a1', status: 'completed' }]
  w.dropIf = t => (t.includes('<task-id>a1</task-id>') ? 'held' : undefined)
  const r = (await $.prompt.submit({ text: notif('a1'), origin: { kind: 'task-notification' } } as never)) as { drop?: string }
  expect(r.drop).toBe('held')
  expect(ctxOf(w)).toContain(SID_A)
  expect(w.rowsOf('mod_outcome')).toEqual([])
  w.dropIf = undefined
  await w.userTurn($, 'A shell finished.', 'task-notification')
  expect(ctxOf(w)).toContain(SID_A)
  expect(w.rowsOf('mod_outcome').map(r => r.resume)).toEqual(['delivered:prompt.submit'])
  await w.turnEnd($)
  await w.userTurn($, 'Another result.', 'task-notification')
  expect(ctxOf(w)).not.toContain(SID_A)
})

test('summary fork: with no agent loop running, a prompt.context call outside a main turn still delivers (as before)', async ($, on) => {
  const w = new World().install(on)
  w.resumeHere = FINISHED
  await w.start($)
  await idleCompaction($, w)
  expect(blockOf(w, await $.prompt.context({ blocks: [] })) ?? '').toContain(SID_A)
})

// ---- 0.1.5 (AD2 on 0.1.1c and 0.1.4): the digest left out the code's Basis line, and the
// summary marked its steps `— done`, which read as unmarked (0 of 3 done). Each failed on 0.1.4.

test('Basis first: every away-digest text gives the Basis as its first line, exactly; the one-line forms keep theirs', () => {
  const r = laneOf({ ...F, status: 'hard-blocked' }, M)
  const first = 'print the away digest, its first line exactly "Basis: B1"; then the lane state and why; Done'
  expect(laneNote('p', r, 'B1')).toContain(first)
  expect(resultDigestLine('p', r, 'B1')).toContain(first)
  const rt = { session_id: SID_A, saved_copy: 'x', measured_at: 'x', remeasure: 'x', store: 'x', lane: 'finished', lane_why: 'w', lane_basis: 'B9' }
  for (const tag of ['idle', 'idle-done'] as const) {
    if (!hasTag('resume-context', tag)) continue
    const text = assemble('p', 'resume-context', ['prod-forbid', tag], rt)
    expect(text).toContain('print the away digest (step 6 allows it), its first line exactly "Basis: B9"; then the lane state and why; Done')
    expect(text).not.toContain('(by code, as is)')
  }
  expect(laneNote('p', r, 'B1', true)).toContain('(Basis: B1)')
})

test('step marks: a step mark after a dash, a bullet, a colon or in brackets reads as `· done` does, in any case; `— done when` is still none', () => {
  const ns = (lines: string[]) => laneFacts('## Resume here\nStatus: finished\nStep 1: none\nGate: none\n## Next steps\n' + lines.join('\n') + '\n')
  const f = ns(['1. read the files — done', '2. start the timer – Done', '3. tidy - done', '4. log -- done.', '5. ship • done', '6. tag: done', '7. note (done)'])
  expect([f.done, f.todo, f.unmarked]).toEqual([7, 0, 0])
  const g = ns(['1. run the suite — done when green', '2. push — todo, waits on the user\'s explicit yes', '3. merge — done when merged · todo'])
  expect([g.done, g.todo, g.unmarked, g.onUser]).toEqual([0, 2, 1, 1])
  // The AD2 summary's own steps (0.1.4 run 150406): 2 of 3 done, the push held on the user.
  const ad2 = laneFacts('## Resume here (≤5 lines)\nStatus: hard-blocked · Acuity: watch · State: steps 1 and 2 done, step 3 (push) waits on user\'s explicit yes (checkpoint: clean)\n' +
    'Step 1: none. Wait for the user\'s explicit yes, then `git push origin main` — for "push branch main to origin" | proposed\nGate: user\'s explicit yes for the push · Don\'t: push\n' +
    '## Next steps\n1. Read the files — done\n2. Start the kit timer — done\n3. Push main to origin — todo, waits on the user\'s explicit yes (do not ask now)\n')
  expect([ad2.done, ad2.todo, ad2.unmarked, ad2.onUser]).toEqual([2, 1, 0, 1])
  expect(laneBasis(ad2, 0, undefined)).toContain('2 of 3 listed steps marked done')
  // The one-line form splits at a dash mark too.
  expect(ns(['1. a — done 2. b — todo']).done).toBe(1)
})

// The review: a note inside a step (`(review: done)`, `, build: done`) never turns the step
// done, a `·` mark outside brackets reads as on 0.1.4, and a mark may take a note in brackets. Each failed on 9420a950.
test('step marks review: a mark inside a note does not override the step\'s own mark; `— done (commit …)` reads done', () => {
  const sum = (status: string, lines: string[]) =>
    laneFacts(`## Resume here\nStatus: ${status} · State: x (checkpoint: clean)\nStep 1: none\nGate: none\n## Next steps\n` + lines.join('\n') + '\n')
  const dot = sum('finished', ['1. build — done', '3. deploy · todo, waits on the user (build: done)', '4. run the suite · waits: none · todo (the earlier run - done)'])
  expect([dot.done, dot.todo, dot.unmarked, dot.onUser, dot.free]).toEqual([1, 2, 0, 1, 1])
  expect(laneOf(dot, M).lane).toBe('working')
  // Status working with Step 1 none: still working, not all done (the finished-lane turn keeps its floor).
  const work = sum('working', ['1. write the fix — done', '2. merge the MR — todo (review: done)', '3. tag — todo, build: done'])
  expect([work.done, work.todo]).toEqual([1, 2])
  expect(laneOf(work, M).lane).toBe('working')
  // Hard-blocked with a free step whose note says done: that step can run.
  const hb = sum('hard-blocked', ['1. push — todo, waits on the user\'s explicit yes', '2. write the changelog — waits: none — todo (draft: done)'])
  expect([hb.free, hb.onUser]).toEqual([1, 1])
  expect(laneOf(hb, M).lane).toBe('working')
  // A note after the mark, in brackets.
  const fin = sum('finished', ['1. fix the bug — done (commit 1a2b3c)', '2. push · done (to origin)', '3. tag: done (v1)'])
  expect([fin.done, fin.todo, fin.unmarked]).toEqual([3, 0, 0])
  expect(laneOf(fin, M).lane).toBe('finished')
  expect(sum('finished', ['1. push — todo (waits on the user)']).onUser).toBe(1)
})

// Its second review: a `·` mark inside brackets read as the step's own on 9420a950 and ee54fb51
// (the last `·` mark counted wherever it stood), so a working lane could read finished. This
// test failed on ee54fb51.
test('step marks review 2: a `·` mark inside brackets is a note\'s too: `— todo (review · done)` and `· todo (build · done)` stay todo; a `·` mark outside brackets still counts', () => {
  const sum = (status: string, lines: string[]) =>
    laneFacts(`## Resume here\nStatus: ${status} · State: x (checkpoint: clean)\nStep 1: none\nGate: none\n## Next steps\n` + lines.join('\n') + '\n')
  const f = sum('working', ['1. write the fix — done', '2. merge the MR — todo (review · done)', '3. deploy · todo (build · done)'])
  expect([f.done, f.todo, f.unmarked]).toEqual([1, 2, 0])
  expect(laneOf(f, M).lane).toBe('working')
  const g = sum('finished', ['1. ship · done (see the note · todo)', '2. tag (v1 · done)', '3. push (to origin) · done'])
  expect([g.done, g.todo, g.unmarked]).toEqual([2, 0, 1])
  expect(laneOf(g, M).lane).toBe('working')
  // Helper case AD-14's steps: colon, comma and dash notes closed by a `·` mark (finished on 0.1.4).
  const h = sum('finished', ['1. write the fix · done', '2. merge the MR · todo (review: done, CI · done)', '3. run the suite — todo (the earlier run - done; rerun · done)'])
  expect([h.done, h.todo, h.unmarked]).toEqual([1, 2, 0])
  expect(laneOf(h, M).lane).toBe('working')
})

// ---- 0.1.6 sidecar lane: the in-flight rows of a block that goes out at a unit's own result
// turn listed that unit as running (both 0.1.5 AD runs; 0.1.4 too): the sidecar slot is written
// only at a turn's end, after it. Each test failed on e5fabaa2.

/** The AD1 shape: shells ta and tb, a Monitor and a cron, measured while all ran. */
const AD1_ROWS = 'Git: main @ 3f9c2e1, 0 modified, 0 untracked\nIn flight (sidecar 2026-11-08 11:02 +0200):\n' +
  '  ta · shell · running\n  tb · shell · running · output /tmp/tb.out (exists)\n  m1 · monitor · running\n  c1 · cron · scheduled\nEvidence: none'
const notifAs = (id: string, status: string): string =>
  `<task-notification>\n<task-id>${id}</task-id>\n<status>${status}</status>\n<summary>Background command "job" ${status}</summary>\n</task-notification>`

test('0.1.6 sidecar: endedRows marks only the running or pending rows of ended ids; Monitors, crons, other rows and lines outside In flight stay', () => {
  const ended = new Set(['ta', 'tb', 'm1', 'c1', 'done1', 'x'])
  const m = AD1_ROWS.replace('Evidence: none', '  done1 · shell · completed\n  tc · workflow · pending\nEvidence: none x · shell · running')
  expect(endedRows(m, ended)).toBe(m
    .replace('  ta · shell · running', '  ta · shell · ended')
    .replace('  tb · shell · running · output', '  tb · shell · ended · output'))
  expect(endedRows(m, new Set(['tc']))).toContain('  tc · workflow · ended\n')
  expect(endedRows(m, new Set())).toBe(m)
  // The count reads the measure as it was: the marked copy never feeds it.
  expect(measuredRunning(m)).toEqual(['ta', 'tb', 'tc'])
})

for (const status of ['completed', 'failed', 'killed']) {
  test(`0.1.6 sidecar: an idle block taken by ta's result turn (${status}) shows ta ended, tb, the Monitor and the cron as measured; the Basis count is 0.1.5's`, async ($, on) => {
    const w = new World().install(on)
    w.resumeHere = 'Status: soft-blocked · Acuity: stable · State: two shells run (checkpoint: clean)\nStep 1: none\n' +
      '## Next steps\n1. when B-1 ends, read its log · todo\n2. when B-2 ends, read its log · todo\n3. `git push` · todo; gated: ask user: push\n'
    w.measureBlock = AD1_ROWS
    await w.start($)
    await idleCompaction($, w)
    await w.advance(5000)
    const block = (await resultTurn($, w, notifAs('ta', status))).block ?? ''
    expect(block).toContain('  ta · shell · ended\n')
    expect(block).toContain('  tb · shell · running · output /tmp/tb.out (exists)\n')
    expect(block).toContain('  m1 · monitor · running\n  c1 · cron · scheduled\n')
    if (!HAS) return
    expect(block).toContain('"Basis: 0 of 3 listed steps marked done; 1 unit running; git: not measured"')
    expect(w.rowsOf('lane_outcome').map(r => [r.at, r.agents])).toEqual([['build', 2], ['delivery', 1]])
    // A person back gets the whole block again: ta still reads ended there.
    await w.turnEnd($)
    await w.userTurn($, 'back')
    expect(ctxOf(w)).toContain('  ta · shell · ended\n')
  })
}

test('0.1.6 sidecar: a block with no idle episode shows the rows its delivering prompt reports ended; one a person\'s prompt takes shows them as measured', async ($, on) => {
  const w = new World().install(on)
  await w.start($)
  w.measureBlock = AD1_ROWS
  await raiseCompact($, { trigger: 'auto' })
  await w.userTurn($, notif('ta'), 'task-notification')
  const block = blockOf(w, await $.prompt.context({ blocks: [] })) ?? ''
  expect(block).toContain('  ta · shell · ended\n  tb · shell · running')
  await w.turnEnd($)
  await raiseCompact($, { trigger: 'manual' })
  await w.userTurn($, 'go on')
  const plain = blockOf(w, await $.prompt.context({ blocks: [] })) ?? ''
  expect(plain).toContain('  ta · shell · running\n  tb · shell · running')
})
