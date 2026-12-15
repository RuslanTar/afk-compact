// U tests through the kit: the 0.1.20 rulings pages (owner-rulings design §4.2, OD-1 (a)).
// The helper prints the pages through SessionStart (`hook SessionStart --page N`, one page per
// command) on both hook paths; the mod's own part is the resume block's words that name them:
// step 1's `U- binds` becomes `U- binds (words: the rulings pages)` and step 6 no longer says to
// skip the saved copy. With `rulings_pages` false the block keeps the 0.1.18 words byte for byte
// (the helper's RP-05 case pins its classic block the same way).
import { describe, expect, test } from 'claude-code/testing'
import { assembleText } from '../../hooks/lib/assemble'
import { assetText } from '../../hooks/lib/assets.gen'
import { onOff, parseOptions } from '../../hooks/lib/config'
import { RULINGS_PAGES_VALUES } from './_gen/settings.gen'
import { RULINGS_WORDS, SAVED_COPY_RULE, SEE_HANDOFF_OFF, SEE_HANDOFF_ON, rulingsTokens } from '../../hooks/lib/resume'
import { U_RULE, rulingsMainTokens } from '../../hooks/lib/compact'
import { WATCH, World, raiseCompact } from './harness.test'

const ON_STEP1 = 'U- binds (words: the rulings pages); D-/X- are settled'
const OFF_STEP1 = 'U- binds; D-/X- are settled'
const ON_STEP6 = 'or turn-holding prompts. Drift or heals: one line.'
const OFF_STEP6 = 'or turn-holding prompts; skip the saved copy. Drift or heals: one line.'

type Ctx = { blocks: readonly { name: string; text: string }[] }
async function nextBlock($: { prompt: { context: (e: never) => Promise<Ctx> } }, w: World): Promise<string | undefined> {
  return (await $.prompt.context({ blocks: [] } as never)).blocks.find(b => b.name === `${w.name}-resume`)?.text
}

describe('rulings pages: the resume block words', () => {
  test('the tokens: on names the pages, off gives the 0.1.18 words', () => {
    expect(rulingsTokens(true)).toEqual({ rulings_words: ' (words: the rulings pages)', saved_copy_rule: '', see_handoff: SEE_HANDOFF_ON })
    expect(rulingsTokens(false)).toEqual({ rulings_words: '', saved_copy_rule: '; skip the saved copy', see_handoff: SEE_HANDOFF_OFF })
    expect(SEE_HANDOFF_OFF).toBe('Where the summary says `see handoff`, read that part there before you act on it.')
    expect(rulingsMainTokens(false)).toEqual({ u_rows: 'U-', u_rule: '' })
    expect(rulingsMainTokens(true).u_rows).toBe('U- limit rows')
    expect(RULINGS_WORDS).toBe(' (words: the rulings pages)')
    expect(SAVED_COPY_RULE).toBe('; skip the saved copy')
  })
  test('verdict 4 rule 10: a fork whose parent is not known keeps the 0.1.18 words (the read rule follows the setting)', () => {
    expect(rulingsTokens(true, true)).toEqual({ rulings_words: '', saved_copy_rule: '; skip the saved copy', see_handoff: SEE_HANDOFF_ON })
    expect(rulingsTokens(false, true)).toEqual(rulingsTokens(false))
  })

  test('off: the asset with the off tokens is the 0.1.18 text of both lines', () => {
    const t = assembleText(assetText('resume-context', 'demo-plugin'), ['prod-forbid'], { ...rulingsTokens(false), store: '"/p/s"', session_id: 's', saved_copy: 'c', measured_at: 'm', remeasure: 'r' })
    expect(t).toContain(OFF_STEP1)
    expect(t).toContain(OFF_STEP6)
    expect(t).not.toContain('rulings pages')
    expect(t).not.toMatch(/@[a-z_]+@/)
  })

  test('the setting: default false (experimental, verdict 8 §9), true read as on, false read as off', () => {
    expect(parseOptions({}).rulings_pages).toBe(false)
    expect(parseOptions({ rulings_pages: true }).rulings_pages).toBe(true)
    expect(parseOptions({ rulings_pages: 'true' }).rulings_pages).toBe(true)
    expect(parseOptions({ rulings_pages: false }).rulings_pages).toBe(false)
    expect(parseOptions({ rulings_pages: 'false' }).rulings_pages).toBe(false)
  })

  test('the setting: one table of values for the mod, the helper and the launcher (tests/fixtures/settings/rulings-pages-values.json; RP-18 holds the helper and the launcher to it)', () => {
    expect(RULINGS_PAGES_VALUES.length > 20).toBe(true)
    for (const r of RULINGS_PAGES_VALUES) {
      const want = r.reads === 'default' ? false : r.reads
      expect([r.why, parseOptions({ rulings_pages: r.value as string | number | boolean }).rulings_pages]).toEqual([r.why, want])
      expect([r.why, onOff(r.value, false)]).toEqual([r.why, r.reads === 'default' ? false : r.reads])
    }
  })

  test('on (turned on; experimental): the mod block names the pages and drops the saved-copy clause', { options: { rulings_pages: true } }, async ($, on) => {
    const w = new World().install(on)
    await w.start($)
    await w.userTurn($)
    await raiseCompact($, { trigger: 'auto' })
    const b = await nextBlock($, w)
    expect(b).toBeDefined()
    expect(b).toContain(ON_STEP1)
    expect(b).toContain(ON_STEP6)
    expect(b).not.toContain('skip the saved copy')
  })

  test('the default (off): the mod block keeps the 0.1.18 words', async ($, on) => {
    const w = new World().install(on)
    await w.start($)
    await w.userTurn($)
    await raiseCompact($, { trigger: 'auto' })
    const b = await nextBlock($, w)
    expect(b).toBeDefined()
    expect(b).toContain(OFF_STEP1)
    expect(b).toContain(OFF_STEP6)
    expect(b).not.toContain('rulings pages')
  })

  test('off: the mod block keeps the 0.1.18 words', { options: { rulings_pages: false } }, async ($, on) => {
    const w = new World().install(on)
    await w.start($)
    await w.userTurn($)
    await raiseCompact($, { trigger: 'auto' })
    const b = await nextBlock($, w)
    expect(b).toBeDefined()
    expect(b).toContain(OFF_STEP1)
    expect(b).toContain(OFF_STEP6)
    expect(b).not.toContain('rulings pages')
  })
})

describe('rulings pages: the compaction words (verdict 5 rule 5)', () => {
  const OLD_COPY = "Copy an earlier summary's U-, D-, X- and settled lines"
  test('the words let the summary leave out only rows an earlier summary or the plugin handoff holds', () => {
    expect(rulingsMainTokens(true)).toEqual({ u_rows: 'U- limit rows', u_rule: U_RULE })
    expect(U_RULE).toBe(' Limit rows, and rows no earlier summary or plugin handoff holds, in full; others may be left out (the plugin shows or counts them), never an id range or pointer.')
  })
  test('the setting on, no checked summary or handoff yet (the first compaction): the mod text keeps the 0.1.18 words', { options: { rulings_pages: true } }, async ($, on) => {
    const w = new World().install(on)
    await w.start($)
    await w.userTurn($)
    await raiseCompact($, { trigger: 'auto' })
    const t = w.compacts[0]?.instructions ?? ''
    expect(t).toContain(OLD_COPY)
    expect(t).not.toContain('plugin handoff holds')
  })
  for (const [count, pages] of [[0, true], [1, false]] as const) {
    test(`the setting on, the last check counted ${count} unfiled owner messages: the ${pages ? 'pages' : '0.1.18'} words`, { options: { rulings_pages: true } }, async ($, on) => {
      const w = new World().install(on)
      // The mod asks the helper's `rulings filed` (the count's freshness, which only the helper reads)
      // after unfiled.json; the fake helper answers as the helper prints it.
      w.replies['rulings'] = (args) => args[0] === 'filed'
        ? { exitCode: 0, stdout: (count === 0 ? 'filed' : `unfiled ${count}`) + '\n' } : { exitCode: 64, stdout: '' }
      await w.start($)
      const pending = count === 0 ? [] : [{ uuid: 'u-9', at: '2026-10-21T09:01:00+03:00' }]
      w.files.set(`${WATCH}/${w.sid}/rulings/unfiled.json`, JSON.stringify({ v: 1, sid: w.sid, since: null, count, read: true, pending }) + '\n')
      await w.userTurn($)
      await raiseCompact($, { trigger: 'auto' })
      const t = w.compacts[0]?.instructions ?? ''
      expect(t.includes(U_RULE.trim())).toBe(pages)
      expect(t.includes(OLD_COPY)).toBe(!pages)
    })
  }
})
