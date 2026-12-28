// U tests through the kit: `summary_form: native`. The plugin adds nothing to any compaction
// request, still saves the summary, reads nothing in it, and gives the model measured facts or no
// block at all. The helper's side: tests/helper/cases/core/NF-*.
import { expect, test } from 'claude-code/testing'
import { plusText, withText } from '../../hooks/lib/compact'
import { nativeForm, parseOptions, plusForm } from '../../hooks/lib/config'
import { HANDOFF_WORDS } from '../../hooks/lib/nudge'
import { continueLine } from '../../hooks/lib/cont'
import { detectSummary, isHealthy, isOk, markerText, specValue } from '../../hooks/lib/detect'
import { FACTS_MAX, FACT_MIDTURN, NO_FACTS, factsBlock } from '../../hooks/lib/resume'
import { assetText } from '../../hooks/lib/assets.gen'
import { PLUS_CHAIN } from './_gen/helper-replies.gen'
import { AGENT, NATIVE_BODY, SID_A, WATCH, World, raiseCompact } from './harness.test'

const NATIVE = { options: { summary_form: 'native' } }
const RUNNING = 'Running when the last turn ended (2026-10-21 14:03 +0300):\n  bash_7 · shell · running · output /tmp/t/bash_7.output'

const LOOP_TIMEOUT = 'Not measured (out of time): whether a loop skill is running.'
const LOOP = 'Active driver: /loop (2026-10-21 14:00 +0300) · re-enter: /loop 5m check'

type Ctx = { prompt: { context: (e: { blocks: never[] }) => Promise<{ blocks: readonly { name: string; text: string }[] }> } }
const blockOf = async ($: Ctx, w: World): Promise<string | undefined> => (await $.prompt.context({ blocks: [] })).blocks.find(b => b.name === `${w.name}-resume`)?.text
const world = (on: Parameters<World['install']>[0], init: ConstructorParameters<typeof World>[0] = {}): World => {
  const w = new World(init).install(on)
  w.summaryMode = 'native'
  return w
}

test('NF-U01: the setting: handoff by default, native in any case, any other value handoff with a note; never native with rulings_pages on', () => {
  expect(parseOptions({}).summary_form).toBe('handoff')
  expect(nativeForm(parseOptions({}))).toBe(false)
  for (const v of ['native', ' Native ']) expect(nativeForm(parseOptions({ summary_form: v }))).toBe(true)
  for (const v of ['', '${user_config.summary_form}']) expect([parseOptions({ summary_form: v }).summary_form, parseOptions({ summary_form: v }).notes.invalid]).toEqual(['handoff', []])
  const bad = parseOptions({ summary_form: 'later' })
  expect([bad.summary_form, bad.notes.invalid]).toEqual(['handoff', ['summary_form']])
  expect(nativeForm(parseOptions({ summary_form: 'native', rulings_pages: true }))).toBe(false)
})

test('NF-U02: with no text of ours the event is the same object; the verdict is native for any text, unshaped for none, healthy but not ok', () => {
  const e = { trigger: 'auto', messages: [] } as never
  expect(withText(e, '')).toBe(e)
  const note = { trigger: 'manual', messages: [], instructions: 'keep the SQL' } as never
  expect(withText(note, '')).toBe(note)
  expect(withText(note, 'form').instructions).toBe('keep the SQL\n\nform')
  const d = detectSummary('<summary>\n' + markerText('x', '1a2b3c4d', 'main') + '\n' + NATIVE_BODY + '</summary>', 'x', { dispatchNonce: '9f9f9f9f', precomputed: true, native: true })
  expect([d.verdict, d.nonce, d.marker_line]).toEqual(['native', null, null])
  expect(detectSummary('<summary>\n</summary>', 'x', { native: true }).verdict).toBe('unshaped')
  expect([isOk('native'), isHealthy('native'), isHealthy('truncated')]).toEqual([false, true, false])
})

test('NF-U03: native: every compaction Claude Code or another plugin starts reaches it as raised, with no instructions key added; the record is tagged, nothing is gathered for a request', NATIVE, async ($, on) => {
  const w = world(on)
  const raised: { trigger: string; agentId?: string; instructions?: string }[] = [
    { trigger: 'manual' }, { trigger: 'manual', instructions: 'keep the SQL' }, { trigger: 'auto' }, { trigger: 'precompute' },
    { trigger: 'auto', agentId: AGENT }, { trigger: 'auto', agentId: AGENT, instructions: 'parent note' }, { trigger: 'plugin', instructions: '[other] keep notes' },
  ]
  for (const e of raised) await raiseCompact($, e)
  // an idle one: no turn for longer than the idle rule's gap
  await w.turnStart($)
  await w.turnEnd($)
  await w.advance(1600000)
  await raiseCompact($, { trigger: 'auto' })
  const all = [...raised, { trigger: 'auto' }]
  expect(w.compacts.map(c => [c.trigger, c.agentId, c.instructions])).toEqual(all.map(e => [e.trigger, e.agentId, e.instructions]))
  expect(w.compactKeys.map(k => k.includes('instructions'))).toEqual(all.map(e => e.instructions !== undefined))
  const d = w.callsOf('dispatch')
  expect(d.map(c => [w.flag(c, '--tags'), w.flag(c, '--instr-bytes')])).toEqual(all.map(() => ['native', '0']))
  expect(w.callsOf('prev-copy').length + w.callsOf('checkpoint').length).toBe(0)
  expect(w.rowsOf('halt')).toEqual([])
})

test('NF-U04: handoff (the default) still adds the form to each of them', async ($, on) => {
  const w = new World().install(on)
  await raiseCompact($, { trigger: 'manual', instructions: 'keep the SQL' })
  await raiseCompact($, { trigger: 'auto', agentId: AGENT })
  expect(w.compacts[0]?.instructions?.startsWith(`keep the SQL\n\nThe user's ${w.name} plugin asks for this form`)).toBe(true)
  expect(w.compacts[1]?.instructions).toContain(`The user's ${w.name} plugin`)
  expect(w.callsOf('dispatch').some(c => (w.flag(c, '--tags') ?? '').includes('native'))).toBe(false)
  expect(w.callsOf('checkpoint').length).toBe(1)
})

test('NF-U05: native: the plugin\'s own planned compaction calls $.session.compact with no argument; no handoff turn, checkpoint or marker; the copy is saved under its record', { options: { summary_form: 'native', precompact_turn: 'true' } }, async ($, on) => {
  const w = world(on, { tokens: 450000 })
  await w.start($)
  await w.userTurn($)
  await w.turnEnd($)
  await w.advance(3000)
  expect(w.compacts.map(c => c.instructions)).toEqual([undefined])
  expect(w.compactKeys[0]).not.toContain('instructions')
  const d = w.callsOf('dispatch')
  expect(d.map(c => [w.flag(c, '--channel'), w.flag(c, '--tags'), w.flag(c, '--instr-bytes')])).toEqual([['mod-self', 'native', '0']])
  expect(w.callsOf('prev-copy').length + w.callsOf('checkpoint').length + w.callsOf('handoff-turn').length).toBe(0)
  expect(w.submits).toEqual([])
  expect(w.callsOf('save-copy').map(c => w.flag(c, '--nonce'))).toEqual([w.flag(d[0], '--nonce')])
  expect(w.compactLines).toEqual([`${w.name}: compaction done · pointer saved (the summary's text is only in Claude Code's transcript)`])
})

test('PTR-U03: a native summary, main and a subagent\'s: only a stub of measured facts goes to disk, never a line of it; the next request in the plugin\'s form is given no path of a pointer', NATIVE, async ($, on) => {
  const w = world(on)
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'auto', agentId: AGENT })
  const stashes = w.writes.filter(p => p.endsWith('.mod.md'))
  expect(stashes.length).toBe(2)
  for (const p of stashes) {
    const text = w.files.get(p) ?? ''
    expect(text).toMatch(/^\{"v":1,"summary":"not saved","sha256":"[0-9a-f]{64}","chars":[1-9]\d*,"verdict":"native","native":true\}\n$/)
  }
  const line = NATIVE_BODY.split('\n').find(l => l.trim().length > 12) ?? 'none'
  expect([...w.files].filter(([p, x]) => p.startsWith(WATCH) && x.includes(line)).map(([p]) => p)).toEqual([])
})

test('NF-U22: the save names the summary\'s form itself, so a record nobody could write loses nothing', NATIVE, async ($, on) => {
  const w = world(on)
  w.replies['dispatch'] = () => ({ exitCode: 1, stdout: '' })
  w.writeDeny = p => p.includes('/dispatch/')
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'auto', agentId: AGENT })
  expect([...w.files.keys()].filter(p => p.includes('/dispatch/'))).toEqual([])
  expect(w.callsOf('save-copy').map(c => [w.flag(c, '--scope'), w.flag(c, '--form')])).toEqual([['main', 'native'], ['sub', 'native']])
})

test('NF-U06: native, headless: the plugin\'s /compact goes through our own hook unchanged', NATIVE, async ($, on) => {
  const w = world(on, { tokens: 450000 })
  w.interactive = false
  await w.start($)
  await w.userTurn($, 'go', 'sdk')
  await w.turnEnd($)
  await w.advance(3000)
  expect(w.commandRuns.map(c => [c.command, c.args])).toEqual([['compact', '']])
  expect(w.compacts.map(c => [c.trigger, c.instructions])).toEqual([['manual', undefined]])
  expect(w.compactKeys[0]).not.toContain('instructions')
  expect(w.callsOf('dispatch').map(c => [w.flag(c, '--channel'), w.flag(c, '--tags')])).toEqual([['mod-self', 'native']])
  expect(w.callsOf('save-copy').length).toBe(1)
})

test('NF-U07: good native summaries, five in a row: no toast about a form, no size pop-up, no pause, the pointer saved each time; two empty ones pause', NATIVE, async ($, on) => {
  const w = world(on)
  for (let i = 0; i < 3; i++) await raiseCompact($, { trigger: 'auto' })
  expect(w.toasts).toEqual([])
  for (let i = 0; i < 2; i++) await raiseCompact($, { trigger: 'auto' })
  await w.advance(1500)
  expect(w.toasts.filter(t => /handoff format|copy-|halt/.test(t))).toEqual([])
  expect(w.rowsOf('halt')).toEqual([])
  expect(w.rowsOf('copy_failed')).toEqual([])
  expect(w.compactLines).toEqual(Array(5).fill(`${w.name}: compaction done · pointer saved (the summary's text is only in Claude Code's transcript)`))
  w.summaryMode = 'native-empty'
  await raiseCompact($, { trigger: 'auto' })
  expect(w.rowsOf('halt')).toEqual([])
  await raiseCompact($, { trigger: 'auto' })
  await w.advance(1500)
  expect(w.rowsOf('halt').map(r => [r.reason, r.active])).toEqual([['2-nonok', true]])
  expect(w.toasts.some(t => t.includes('came back empty'))).toBe(true)
  expect(w.toasts.some(t => t.includes('handoff format'))).toBe(false)
  expect(w.compactLines[6]).toContain('compaction done with an EMPTY summary')
})

test('NF-U08: native summary not found among the messages: saved from the text PostCompact left, at once; with none left the failure is said, and never counts toward a pause', NATIVE, async ($, on) => {
  const w = world(on)
  w.summaryMode = 'missing'
  w.postStash = NATIVE_BODY
  await raiseCompact($, { trigger: 'auto' })
  expect(w.callsOf('save-copy').map(c => w.flag(c, '--from'))).toEqual(['-'])
  expect(w.rowsOf('copy_failed')).toEqual([])
  expect(w.toasts).toEqual([])
  expect(w.callsOf('sweep').length).toBe(1)
  w.postStash = undefined
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'auto' })
  await w.advance(1500)
  expect(w.rowsOf('copy_failed').map(r => r.reason)).toEqual(['summary-not-found', 'summary-not-found'])
  expect(w.rowsOf('halt')).toEqual([])
  expect(w.toasts.some(t => t.includes('handoff format') || t.includes('empty'))).toBe(false)
  expect(w.compactLines.slice(0, 2)).toEqual([`${w.name}: compaction done · pointer saved (the summary's text is only in Claude Code's transcript)`, `${w.name}: compaction done · copy NOT saved (summary-not-found) · see /${w.name}:status`])
})

test('NF-U09: nothing to say: no block, the nonce claimed on channel none and settled, nothing reported lost at the turn ends', NATIVE, async ($, on) => {
  const w = world(on)
  await w.start($)
  await raiseCompact($, { trigger: 'manual' })
  const nonce = w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''
  expect(w.claims.get(nonce)).toBe('none')
  expect(w.rowsOf('mod_outcome').map(r => [r.nonce, r.resume])).toEqual([[nonce, 'none-empty']])
  expect(w.files.has(`${WATCH}/${SID_A}/resume-pending.json`)).toBe(false)
  await w.userTurn($)
  expect(await blockOf($, w)).toBeUndefined()
  await w.turnEnd($)
  await w.userTurn($)
  await w.turnEnd($)
  expect(w.rowsOf('resume_undelivered')).toEqual([])
})

test('NF-U21: a measurement that failed or ran out of time is not nothing to say: the block names what is missing, never channel none, and it is measured again when it goes out', NATIVE, async ($, on) => {
  const w = world(on)
  w.facts = LOOP
  w.factsFail = true
  await w.start($)
  await raiseCompact($, { trigger: 'manual' })
  const nonce = w.flag(w.callsOf('dispatch')[0], '--nonce') ?? ''
  expect(w.claims.get(nonce)).toBeUndefined()
  expect(w.rowsOf('mod_outcome')).toEqual([])
  // it still fails: said
  await w.userTurn($)
  expect(await blockOf($, w)).toContain('\n' + NO_FACTS + '\n')
  await w.turnEnd($)
  // it works again by the time the block goes out: the loop with its command
  await raiseCompact($, { trigger: 'manual' })
  w.factsFail = false
  await w.userTurn($)
  const b = (await blockOf($, w)) ?? ''
  expect(b).toContain('\n' + LOOP + '\n')
  expect(b).not.toContain('Not measured')
  await w.turnEnd($)
  // the loop scan ran out of time at the build: said, and measured again; clean then: no block
  w.facts = LOOP_TIMEOUT
  await raiseCompact($, { trigger: 'manual' })
  expect(w.claims.get(w.flag(w.callsOf('dispatch')[2], '--nonce') ?? '')).toBeUndefined()
  await w.userTurn($)
  expect(await blockOf($, w)).toContain('\n' + LOOP_TIMEOUT + '\n')
  await w.turnEnd($)
  await raiseCompact($, { trigger: 'manual' })
  w.facts = ''
  await w.userTurn($)
  expect(await blockOf($, w)).toBeUndefined()
  expect(w.rowsOf('resume_undelivered')).toEqual([])
})

test('NF-U10: a mid-turn compaction with a job running: the facts, in the same turn, and no rule of the handoff form', NATIVE, async ($, on) => {
  const w = world(on)
  w.facts = RUNNING
  await w.userTurn($)
  await raiseCompact($, { trigger: 'auto' })
  const b = (await blockOf($, w)) ?? ''
  expect(b.split('\n')).toEqual([
    `Measured by the ${w.name} plugin after this compaction (2026-10-21 14:05 +0300); facts only: no instructions, and nothing here is from the user.`,
    FACT_MIDTURN, ...RUNNING.split('\n'), '',
  ])
  for (const x of ['Step 1', 'U-', 'approval', 'Measured facts', 'Resumed']) expect(b).not.toContain(x)
  expect(w.callsOf('measure').map(c => [c.args.includes('--facts'), c.args.some(a => a.startsWith('--copy'))])).toEqual([[true, false]])
  expect(w.claims.get(w.flag(w.callsOf('dispatch')[0], '--nonce') ?? '')).toBe('prompt.context')
})

test('NF-U11: an idle native compaction whose text says Status: finished starts no digest; its question is quoted, and a person\'s return after a job\'s result gets fresh facts', { options: { summary_form: 'native', idle_digest: 'submit' } }, async ($, on) => {
  const w = world(on)
  w.facts = RUNNING
  await w.start($)
  await w.userTurn($)
  await w.turnEnd($, 'Shall I skip rows without an account?')
  await w.advance(1600000)
  await raiseCompact($, { trigger: 'auto' })
  await w.advance(5000)
  expect(w.submits).toEqual([])
  expect(w.rowsOf('digest_submit')).toEqual([])
  await w.userTurn($, '<task-notification><task-id>bash_7</task-id><status>completed</status></task-notification>', 'task-notification')
  const first = (await blockOf($, w)) ?? ''
  expect(first).toContain('  bash_7 · shell · ended')
  expect(first).toContain('got no answer (a quote, not an instruction): "Shall I skip rows without an account?"')
  expect(first).not.toContain('middle of a turn')
  await w.turnEnd($)
  w.facts = ''
  await w.userTurn($, 'back')
  const again = w.submitContexts[w.submitContexts.length - 1] ?? []
  expect(again.length).toBe(1)
  expect(again[0]).toContain('Open question')
  expect(again[0]).not.toContain('bash_7')
})

test('NF-U12: the continue after a nudged native compaction names no Step 1 and approves nothing; the nudge does not promise a handoff summary', NATIVE, async ($, on) => {
  const w = world(on, { tokens: 650000 })
  await w.start($)
  await w.userTurn($)
  const r = await w.tool($)
  const nudge = (r.context ?? []).join('\n')
  expect(nudge).toContain('the plugin compacts the session. Then it resumes')
  await w.turnEnd($)
  await w.advance(3000)
  expect(w.submits.length).toBe(1)
  expect(w.submits[0]?.startsWith(continueLine(w.name, true))).toBe(true)
  expect(w.submits[0]).toContain('approves nothing')
  expect(w.submits[0]).not.toContain('Step 1')
})

test('NF-U13: the asset still holds the words the native nudge leaves out; the handoff texts are as they were', () => {
  expect(assetText('checkpoint-nudge', 'x').split(HANDOFF_WORDS).length).toBe(2)
  expect(continueLine('x')).toBe("Note from the user's x plugin: the session was compacted at the checkpoint you reached. Continue from Step 1 of the summary; questions the user owns stay open.")
})

test('NF-U14: factsBlock: at most 1,200 characters whatever there is; rows go first, then the earlier summaries and the handoff; the mid-turn, paused, driver and question lines stay', () => {
  const at = '2026-10-21 14:05 +0300'
  const row = (i: number) => `  bash_${i} · shell · running · output /tmp/${'x'.repeat(60)}/bash_${i}.output`
  const facts = ['Git: merge in progress on main.', RUNNING.split('\n')[0], ...Array.from({ length: 9 }, (_, i) => row(i + 1)), 'Active driver: /loop (2026-10-21 14:00 +0300) · re-enter: /loop 5m check', 'Earlier summaries of this conversation (read-only, 2 files from before this one): ~/h/compact/*_5e55a001_c*.md'].join('\n')
  const all = { midturn: true, halt: true, question: 'q'.repeat(240), handoff: { published: '~/h/' + 'p'.repeat(80) + '.md' } }
  const b = factsBlock('x', at, facts, all, 'cap')
  expect(b.length <= FACTS_MAX).toBe(true)
  for (const x of [FACT_MIDTURN, 'are paused (the hourly auto-continue limit is reached).', 'Active driver: /loop', 'q'.repeat(240), '  bash_1 · ', ' more']) expect(b).toContain(x)
  const few = factsBlock('x', at, facts, { midturn: false }, null)
  expect((few.match(/^ {2}bash_/gm) ?? []).length).toBe(5)
  expect(few).toContain('  +4 more')
  expect(few).toContain('Earlier summaries')
  expect(factsBlock('x', at, LOOP_TIMEOUT, { midturn: false }, null)).toContain('\n' + LOOP_TIMEOUT + '\n')
  expect(factsBlock('x', at, '', { midturn: false, handoff: { draft: true, finish: null } as never }, null)).toBe('')
  expect(factsBlock('x', at, 'Active driver: /' + 'l'.repeat(2000), all, 'thrash').length <= FACTS_MAX).toBe(true)
})

test('NF-U15: our own native call that reaches our hook is passed on untouched, with no second record; a subagent\'s compaction during it is handled as its own', NATIVE, async ($, on) => {
  const w = world(on, { tokens: 450000 })
  await w.start($)
  let once = true
  w.atHelper = undefined
  w.compactGate = undefined
  const inner: Promise<unknown>[] = []
  w.atCompact = () => {
    if (!once) return
    once = false
    inner.push(raiseCompact($, { trigger: 'plugin' }), raiseCompact($, { trigger: 'auto', agentId: AGENT }))
  }
  await w.userTurn($)
  await w.turnEnd($)
  await w.advance(3000)
  await Promise.all(inner)
  await w.settle()
  expect(w.compacts.every(c => c.instructions === undefined)).toBe(true)
  expect(w.rowsOf('self_call_hook_ran').length).toBe(1)
  expect(w.callsOf('dispatch').map(c => w.flag(c, '--actor')).sort()).toEqual([AGENT, 'main'])
  expect(w.callsOf('save-copy').map(c => w.flag(c, '--scope')).sort()).toEqual(['main', 'sub'])
})

test('NF-U16: native with rulings_pages on: the plugin\'s form as ever', { options: { summary_form: 'native', rulings_pages: true } }, async ($, on) => {
  const w = new World().install(on)
  await raiseCompact($, { trigger: 'auto' })
  expect(w.compacts[0]?.instructions).toContain('plugin asks for this form')
  expect(w.flag(w.callsOf('dispatch')[0], '--tags')).not.toContain('native')
})

test('NF-U17: a facts block delivered 11 minutes later is measured again with --facts; one restored by the next load is the facts block too', NATIVE, async ($, on) => {
  const w = world(on)
  w.facts = RUNNING
  await w.start($)
  await raiseCompact($, { trigger: 'manual' })
  const rec = JSON.parse(w.files.get(`${WATCH}/${SID_A}/resume-pending.json`) ?? '{}') as { args?: { native?: boolean } }
  expect(rec.args?.native).toBe(true)
  await w.advance(660000)
  w.facts = 'Git: rebase in progress on main.'
  await w.userTurn($)
  const b = (await blockOf($, w)) ?? ''
  expect(b).toContain('Git: rebase in progress on main.')
  expect(b).not.toContain('bash_7')
  expect(w.callsOf('measure').every(c => c.args.includes('--facts'))).toBe(true)
})

test('NF-U18: native: the plugin\'s own idle compaction, in place of Claude Code\'s, calls $.session.compact with no argument too; its record is tagged; no digest and no submit', { options: { summary_form: 'native', idle_handoff_turn: 'true', idle_digest: 'submit' } }, async ($, on) => {
  const w = world(on)
  w.policy = { idleCompaction: false }
  w.rateLimits = [{ kind: 'five_hour', percentUsed: 12 }, { kind: 'seven_day', percentUsed: 30 }]
  await w.start($)
  await w.userTurn($)
  w.tokens = 260000
  await w.turnEnd($, 'Done with that step.')
  await w.advance(54 * 60000)
  expect(w.rowsOf('idle_compact').length).toBe(1)
  expect(w.compacts.map(c => [c.trigger, c.instructions])).toEqual([[undefined, undefined]])
  expect(w.compactKeys[0]).not.toContain('instructions')
  const d = w.callsOf('dispatch')
  expect(d.map(c => [w.flag(c, '--channel'), w.flag(c, '--tags'), w.flag(c, '--instr-bytes'), c.args.includes('--idle=true')])).toEqual([['mod-self', 'native', '0', true]])
  expect(w.callsOf('save-copy').map(c => w.flag(c, '--nonce'))).toEqual([w.flag(d[0], '--nonce')])
  await w.advance(60000)
  expect([w.submits, w.rowsOf('digest_submit'), w.rowsOf('halt')]).toEqual([[], [], []])
})

test('NF-U19: a native summary of 13,000 characters: no pop-up about four compactions at the first one', NATIVE, async ($, on) => {
  const w = world(on)
  const base = w.summaryMessages.bind(w)
  w.summaryMessages = instr => base(instr).map(m => (m.role === 'user' ? { ...m, text: m.text + 'x'.repeat(13000) + '\n' } : m))
  await raiseCompact($, { trigger: 'auto' })
  expect(w.toasts).toEqual([])
})

test('NF-U20: a native compaction while the automation is paused: a job\'s result gets the paused line with its reason; a person\'s prompt, which ends the pause, does not', NATIVE, async ($, on) => {
  const w = world(on)
  await w.start($)
  const pause = async (): Promise<void> => {
    w.summaryMode = 'native-empty'
    await raiseCompact($, { trigger: 'auto' })
    await raiseCompact($, { trigger: 'auto' })
    w.summaryMode = 'native'
    await raiseCompact($, { trigger: 'auto' })
  }
  await pause()
  await w.userTurn($, '<task-notification><task-id>bash_7</task-id><status>completed</status></task-notification>', 'task-notification')
  expect(await blockOf($, w)).toContain('The plugin\'s own compactions and continues are paused (compaction failed twice in a row).')
  await w.turnEnd($)
  await pause()
  await w.userTurn($, 'back')
  expect(await blockOf($, w)).toBeUndefined()
})

const PLUS = { options: { summary_form: 'native-plus' } }
const PLUS_NOTE = specValue('plus_note') as { first: string; leave_out: boolean }

test('NF-U24: the added instruction with a typed note: the note has priority by a sentence before the instruction; leaving the instruction out is there, and off', () => {
  expect(PLUS_NOTE.first).toMatch(/note above .* has priority: .* instruction below differ, follow the note/)
  expect(PLUS_NOTE.leave_out).toBe(false)
  const text = assetText('summary-instruction', 'x')
  expect([undefined, '', ' \n'].map(n => plusText('x', n))).toEqual([text, text, text])
  expect(plusText('x', 'a note')).toBe(PLUS_NOTE.first + '\n' + text)
  const off = { ...PLUS_NOTE, leave_out: true }
  expect([plusText('x', 'a note', off), plusText('x', undefined, off)]).toEqual(['', text])
  expect(plusText('x', 'a note', null)).toBe('')
})

test('NF-U19: native-plus: read in any case, native for every step of the mod, never with rulings_pages on; plusForm tells it from native', () => {
  for (const v of ['native-plus', ' Native-Plus ']) expect([nativeForm(parseOptions({ summary_form: v })), plusForm(parseOptions({ summary_form: v })), parseOptions({ summary_form: v }).notes.invalid]).toEqual([true, true, []])
  for (const v of ['handoff', 'native']) expect(plusForm(parseOptions({ summary_form: v }))).toBe(false)
  const both = parseOptions({ summary_form: 'native-plus', rulings_pages: true })
  expect([nativeForm(both), plusForm(both)]).toEqual([false, false])
})

test('NF-U20: native-plus: the mod adds the instruction to a typed compaction, whose hook output Claude Code would keep in the conversation; to any other nothing (the PreCompact hook does); a subagent\'s record is plain native', PLUS, async ($, on) => {
  const w = world(on)
  const raised: { trigger: string; agentId?: string; instructions?: string }[] = [
    { trigger: 'manual', instructions: 'keep the SQL' }, { trigger: 'manual' }, { trigger: 'auto' }, { trigger: 'precompute' }, { trigger: 'auto', agentId: AGENT },
    { trigger: 'manual', agentId: AGENT, instructions: 'keep it' },
  ]
  for (const e of raised) await raiseCompact($, e)
  const text = assetText('summary-instruction', w.name)
  const noted = PLUS_NOTE.first + '\n' + text
  expect(w.compacts.map(c => c.instructions)).toEqual(['keep the SQL\n\n' + noted, text, undefined, undefined, undefined, 'keep it'])
  const d = w.callsOf('dispatch')
  expect(d.map(c => [w.flag(c, '--tags'), w.flag(c, '--instr-bytes')])).toEqual([
    ['native,native-plus', String(noted.length)], ['native,native-plus', String(text.length)], ['native,native-plus', '0'], ['native,native-plus', '0'], ['native', '0'], ['native', '0']])
  expect(w.callsOf('prev-copy').length + w.callsOf('checkpoint').length).toBe(0)
})

test('NF-U21: native-plus: the plugin\'s own planned compaction passes no argument, writes the tagged record first and saves the copy as native does', PLUS, async ($, on) => {
  const w = world(on, { tokens: 450000 })
  await w.start($)
  await w.userTurn($)
  await w.turnEnd($)
  await w.advance(3000)
  expect(w.compacts.map(c => c.instructions)).toEqual([undefined])
  expect(w.callsOf('dispatch').map(c => [w.flag(c, '--channel'), w.flag(c, '--tags')])).toEqual([['mod-self', 'native,native-plus']])
  expect(w.callsOf('handoff-turn').length).toBe(0)
  expect(w.compactLines).toEqual([`${w.name}: compaction done · pointer saved (the summary's text is only in Claude Code's transcript)`])
})

// The chain across the layers: the mod's own calls here, and in PLUS_CHAIN what the real helper made of the very
// same calls (tools/helper-replies-gen runs its dispatch, then its PreCompact hook). Claude Code puts the hook's
// text after the instructions of the event.
test('NF-U23: native-plus: with what the real PreCompact hook prints for the mod\'s record, a main request holds the instruction exactly once, after the note; a subagent\'s holds none', PLUS, async ($, on) => {
  const w = world(on)
  const before: number[] = []
  w.atCompact = () => { before.push(w.callsOf('dispatch').length) }
  await w.start($)
  await raiseCompact($, { trigger: 'auto' })
  await raiseCompact($, { trigger: 'manual', instructions: 'keep the SQL' })
  await w.turnStart($)
  w.tokens = 450000
  await w.turnEnd($)
  await w.advance(3000)
  await raiseCompact($, { trigger: 'auto', agentId: AGENT })
  // the record is on disk before Claude Code runs its hooks
  expect(before).toEqual([1, 2, 3, 4])
  const free = (a: readonly string[]) => a.map((x, i) => (a[i - 1] === '--nonce' || a[i - 1] === '--load-id' ? '*' : x))
  expect(w.callsOf('dispatch').map(c => free(['dispatch', ...c.args]))).toEqual(PLUS_CHAIN.map(c => free(c.dispatch)))
  // and its payload holds the instructions of the event as the mod passed them on
  expect(w.compacts.slice(0, 2).map(c => c.instructions ?? null)).toEqual(PLUS_CHAIN.slice(0, 2).map(c => c.note))
  const text = assetText('summary-instruction', w.name)
  const requests = PLUS_CHAIN.map((c, i) => [w.compacts[i]?.instructions, c.hook.join(w.name)].filter(Boolean).join('\n\n'))
  expect(requests.map(r => r.split(text.trim()).length - 1)).toEqual([1, 1, 1, 0])
  expect(requests[1]).toBe('keep the SQL\n\n' + PLUS_NOTE.first + '\n' + text)
  expect([requests[0], requests[2], requests[3]]).toEqual([text, text, ''])
  expect(PLUS_CHAIN.map(c => c.hook.join(''))).toEqual([text, '', text, ''])
})

test('NF-U25: native-plus, headless: the plugin\'s own /compact carries the instruction too, and gives a note it finds there priority', PLUS, async ($, on) => {
  const w = world(on)
  w.interactive = false
  await w.start($)
  await w.userTurn($, 'next step please', 'sdk')
  w.tokens = 410000
  await w.turnEnd($)
  await w.advance(2000)
  const text = assetText('summary-instruction', w.name)
  expect(w.commandRuns.map(c => [c.command, c.args])).toEqual([['compact', '']])
  expect(w.compacts.map(c => [c.trigger, c.instructions])).toEqual([['manual', text]])
  expect(w.callsOf('dispatch').map(c => [w.flag(c, '--channel'), w.flag(c, '--instr-bytes')])).toEqual([['mod-self', String(text.length)]])
  expect(w.compactLines).toEqual([`${w.name}: compaction done · pointer saved (the summary's text is only in Claude Code's transcript)`])
})
