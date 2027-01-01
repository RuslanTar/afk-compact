// U tests of the pure libs: nonce (AT-C-01), detector (AT-C-02), assembler budgets (AT-P-07,
// the budget table), clamp (AT-P-03/04/15/16 arithmetic), the run-time brand in the marker
// (BT-01 U part), sha256.
import { describe, expect, test } from 'claude-code/testing'
import { ASSET_NAMES, assetText } from '../../hooks/lib/assets.gen'
import type { Tag } from '../../hooks/lib/assemble'
import { assembleText, hasTag, leftovers } from '../../hooks/lib/assemble'
import { CLAMP_DEFAULTS, DEFAULTS, IDLE_INVALID_READS_AS, NAME_TOKEN, SWITCH, clamp, clampConstants, minWindow, parseOptions, paths, softCap, stateRoot, targetOf } from '../../hooks/lib/config'
import type { DetectContext } from '../../hooks/lib/detect'
import { CLOSE, OPEN, detectSummary, grammar, lastInstrMarker, markerText, sentinelText, specValue } from '../../hooks/lib/detect'
import { drawNonce, randomHex } from '../../hooks/lib/nonce'
import { byteLength, sha256, strip } from '../../hooks/lib/normalize'
import { endsWithQuestion } from '../../hooks/lib/boundary'
import { headingAsks } from '../../hooks/lib/question'
import { cutPrefix, formatTokens, junkPath, tempPaths } from '../../hooks/lib/nudge'
import { JUNK_PATHS } from './_gen/paths.gen'
import { QUESTION_MAX } from '../../hooks/lib/question'
import type { Deps } from '../../hooks/lib/deps'
import { cacheSOf, compactMinOf, envTruthy } from '../../hooks/lib/deps'
import { checkpoint } from '../../hooks/lib/helper'
import { BLOCK_MAX, BLOCK_SOFT, CARRIED, SEE_HANDOFF_OFF, SEE_HANDOFF_ON, STEP1_MAX, fitBlock, keepGsdLines, prodAllowed, rulingsTokens, storeRuntime } from '../../hooks/lib/resume'
import { rulingsMainTokens } from '../../hooks/lib/compact'
import { isoLocal, makeRow, stamp, zoneOfPath } from '../../hooks/lib/log'

const NAME = 'x'.repeat(14)

describe('AT-C-01 nonce', () => {
  test('10,000 draws: all 8 lowercase hex, no repeat; a colliding draw is replaced', { timeoutMs: 30_000 }, async () => {
    const records = new Set<string>()
    for (let i = 0; i < 10000; i++) {
      const n = await drawNonce(async x => records.has(x))
      expect(/^[0-9a-f]{8}$/.test(n)).toBe(true)
      expect(records.has(n)).toBe(false)
      records.add(n)
    }
    expect(records.size).toBe(10000)
    const draws = ['1a2b3c4d', '5e6f7a8b']
    const seen: string[] = []
    const n = await drawNonce(async x => {
      seen.push(x)
      return x === '1a2b3c4d'
    }, () => draws.shift() ?? randomHex(8))
    expect(n).toBe('5e6f7a8b')
    expect(seen[0]).toBe('1a2b3c4d')
  })
})

describe('AT-C-02 detector', () => {
  const P = 'zz-detect-probe'
  const n = '1a2b3c4d'
  const marker = markerText(P, n, 'main')
  const sentinel = sentinelText(P, n)
  const body = `${marker}\n# LAB-42 — retry in progress\n## Resume here\nStatus: active\n${sentinel}`

  test('(a) wrapper lines then the marker: found on line 1', () => {
    const raw = 'This session is being continued from a previous conversation that ran out of context.\n\n' +
      '<tools-used-before-summary>\nBash, Read\n</tools-used-before-summary>\n\nSummary:\n<summary>\n' + body + '\n</summary>'
    const d = detectSummary(raw, P, { dispatchNonce: n, scope: 'main' })
    expect(d.marker_line).toBe(1)
    expect(d.verdict).toBe('ok')
  })
  test('(b) marker on body line 6: not found', () => {
    const d = detectSummary('a\nb\nc\nd\ne\n' + body, P)
    expect(d.marker_line).toBeNull()
    expect(d.verdict).toBe('unshaped')
  })
  test('(c) marker at byte 0, no wrapper: found', () => {
    const d = detectSummary(body, P)
    expect(d.marker_line).toBe(1)
    expect(d.verdict).toBe('ok')
  })
  test("(d) another plugin's header line only: not ours, unshaped", () => {
    const d = detectSummary(markerText('otherplug', n, 'main') + '\n# x\n' + sentinelText('otherplug', n), P)
    expect(d.nonce).toBeNull()
    expect(d.verdict).toBe('unshaped')
  })
  test('(e) sentinel followed by </summary> and blank lines: ok', () => {
    const d = detectSummary('<summary>\n' + body + '\n</summary>\n\n\n', P, { dispatchNonce: n })
    expect(d.sentinel_from_end).toBe(1)
    expect(d.verdict).toBe('ok')
  })
  test('(f) text after the sentinel: ok-trailer', () => {
    const d = detectSummary(body + '\nOne more note.', P, { dispatchNonce: n })
    expect(d.sentinel_from_end).toBe(2)
    expect(d.verdict).toBe('ok-trailer')
  })
  test('the rest of the verdict table: truncated, stale, scope-leak', () => {
    expect(detectSummary(`${marker}\n# t\n## Resume here`, P).verdict).toBe('truncated')
    expect(detectSummary(body, P, { dispatchNonce: '99999999' }).verdict).toBe('stale')
    expect(detectSummary(body, P, { noDispatch: true }).verdict).toBe('stale')
    expect(detectSummary(body, P, { precomputed: true }).verdict).toBe('stale')
    expect(detectSummary(body, P, { dispatchNonce: n, scope: 'sub' }).verdict).toBe('scope-leak')
    expect(detectSummary('# t\n## Resume here\nx', P, { scope: 'sub' }).verdict).toBe('scope-leak')
    const sub = markerText(P, n, 'sub') + '\n## Task as assigned: x\n' + sentinel
    expect(detectSummary(sub, P, { dispatchNonce: n, scope: 'main' }).verdict).toBe('scope-leak')
    expect(detectSummary(sub, P, { dispatchNonce: n, scope: 'sub' }).verdict).toBe('ok')
  })
  test('AT-C-09 (TS side): PostCompact and installed-message forms give one normalized body and sha256', () => {
    const post = '<summary>\n' + body + '\n</summary>'
    const mod = 'This session is being continued from a previous conversation.\n\n<tools-used-before-summary>\nBash\n</tools-used-before-summary>\nSummary:\n<summary>\n' + body + '\n</summary>\n'
    expect(strip(post).body).toBe(strip(mod).body)
    expect(detectSummary(post, P).sha256).toBe(detectSummary(mod, P).sha256)
    expect(strip(post).body.endsWith(sentinel + '\n')).toBe(true)
  })
  test('instruction marker: unanchored, the last match counts', () => {
    const t = 'note ' + markerText(P, 'deadbeef', 'main') + ' then\nFirst line inside <summary>: ' + markerText(P, n, 'main')
    expect(lastInstrMarker(t, P)).toEqual({ nonce: n, scope: 'main' })
    expect(lastInstrMarker('no marker', P)).toBeUndefined()
    expect(lastInstrMarker(markerText(P, n, 'manual'), P)).toBeUndefined()
  })
})

const PREV = '~/.claude/handoffs/example-repo/LAB-123/' + 'p'.repeat(141 - '~/.claude/handoffs/example-repo/LAB-123/'.length)
/** Budgets render `@store@` with a 160-character root stand-in. */
const STORE = '"' + '/' + 'r'.repeat(159) + '/scripts/' + NAME + '-store"'
const WORST = {
  store: STORE, idle_min: '49',
  nonce: 'a1b2c3d4', previous_copy: PREV, measured_at: '2026-10-21T04:40:00+03:00', session_id: '9f0e1d2c-3b4a-4596-8877-665544332211',
  saved_copy: PREV, tokens: '612,345', queue_add: NAME + '-store queue-add --sid 9f0e1d2c-3b4a-4596-8877-665544332211 --nonce a1b2c3d4',
  measured_facts: '', remeasure: '', halt_reason: 'the hourly auto-continue limit is reached; the plugin resumes the work by itself within the hour', max_calls: '34', handoff_path: PREV,
  draft_state: 'present', handoff_finish: '`' + NAME + "-store publish --stage '" + PREV + "' --slug lab-123-retry --status in-progress`",
  idle_used_at: '2026-10-21T04:40:00+03:00',
  // 0.1.20 rulings pages: the setting on (the longer forms of the summary's U- words and the [handoff] read rule;
  // the resume block's rulings words, its saved-copy clause and read rule as resume.ts rulingsTokens fills them)
  ...rulingsMainTokens(true), ...rulingsTokens(true), see_handoff: SEE_HANDOFF_ON,
  // Away digest phase 1 [idle-done]: the lane word, the longest reason and the longest Basis line
  // lane.ts gives (LANE_WHY_MAX, LANE_BASIS_MAX; tools/assemble budgets with the same values).
  lane: 'hard-blocked', lane_why: 'no Status code could read, but every listed step is marked done',
  lane_basis: '999+ of 999+ listed steps marked done; 999+ units running; git: no upstream, unpushed unknown, 999+ files changed',
  // 0.1.2 question carry [question]: the open question at its longest (question.ts QUESTION_MAX).
  question: 'q'.repeat(QUESTION_MAX - 1) + '?',
  // 0.1.3 resume-text A [resumed]: the first line at its longest (resume.ts resumeLine, STEP1_MAX).
  resume_line: 'Resumed · step 1: ' + 's'.repeat(STEP1_MAX - 1) + '…',
  // The shadow trial's fork texts: read at run time from local files.
  old_skill: '# Old skill\nStep 1.', old_template: '# Template', trial_facts: 'Repository: r', trial_tail: 'Last reply:\ndone',
}
const BLANK = Object.fromEntries(Object.keys(WORST).map(k => [k, '']))
const TAGS: Record<string, Tag[]> = {
  'handoff-instructions': ['midturn', 'auto', 'chain', 'handoff', 'measured'],
  'subagent-instructions': ['fallback'],
  'resume-context': ['midturn', 'nonok', 'handoff', 'handoff-partial', 'idle', 'idle-halt', 'idle-again', 'prod-forbid', 'prod-allow', 'driver', 'idle-done',
    'idle-off', 'idle-done-off', 'handoff-ack', 'question', 'auto-mode', 'resumed', 'question-timeout'],
  'checkpoint-nudge': ['continue', 'halt', 'halt-handoff', 'queue'],
  'handoff-turn': ['submit', 'submit-halt', 'submit-pre', 'submit-idle', 'near', 'spent', 'imminent'],
  'trial-old-handoff': ['trial-tail'],
}

/**
 * The tag combinations the mod builds: every subset, less the exclusive groups:
 * exactly one of `prod-forbid`/`prod-allow` on the resume block, at most one of `idle`, `idle-halt`
 * (halt mode), `idle-done` (away digest phase 1), their `idle_digest: off` variants
 * `idle-off` and `idle-done-off` and `midturn`, `idle-again` (the block again on return)
 * only with one of those idle lines, `handoff` never with `handoff-partial`, `driver` never with
 * `idle-halt`, `idle-done` or `idle-done-off`, and one handoff-turn kind at a time.
 */
function combos(tags: Tag[]): Tag[][] {
  let out: Tag[][] = [[]]
  for (const t of tags) for (const c of [...out]) out.push([...c, t])
  const has = (c: Tag[], t: Tag) => c.includes(t)
  if (tags.includes('prod-forbid')) out = out.filter(c => has(c, 'prod-forbid') !== has(c, 'prod-allow'))
  const IDLE: Tag[] = ['idle', 'idle-halt', 'idle-done', 'idle-off', 'idle-done-off']
  out = out.filter(c => [...IDLE, 'midturn' as Tag].filter(t => has(c, t)).length <= 1 && !(has(c, 'handoff') && has(c, 'handoff-partial')))
  out = out.filter(c => !has(c, 'idle-again') || IDLE.some(t => has(c, t)))
  // [handoff-ack] only beside [handoff], the path it names.
  out = out.filter(c => !has(c, 'handoff-ack') || has(c, 'handoff'))
  // [driver]: never with [idle-halt] (auto-continue is paused); a measured driver
  // keeps the work lane working, so never with [idle-done] either (lane.ts).
  out = out.filter(c => !(has(c, 'driver') && (has(c, 'idle-halt') || has(c, 'idle-done') || has(c, 'idle-done-off'))))
  // 0.1.3 resume-text: [resumed] never beside [handoff-ack] or [idle-again]; [question-timeout] only beside [question].
  out = out.filter(c => !(has(c, 'resumed') && (has(c, 'handoff-ack') || has(c, 'idle-again'))))
  out = out.filter(c => !has(c, 'question-timeout') || has(c, 'question'))
  out = out.filter(c => [has(c, 'submit-halt'), has(c, 'submit-pre'), has(c, 'submit-idle')].filter(Boolean).length <= 1)
  return out
}

describe('AT-P-07 assembler (14-character name)', () => {
  const text = (a: (typeof ASSET_NAMES)[number]) => assetText(a, NAME)
  // The tests that render every tag combination take 4 to 7 s on a loaded host against the kit's
  // 5 s default (0.1.4 review): they get 30 s.
  const SLOW = { timeoutMs: 30_000 }

  test('every asset, every tag combination: no [tag] line, @name@, brace token or review comment survives', SLOW, () => {
    for (const a of ASSET_NAMES) {
      for (const tags of combos(TAGS[a] ?? [])) {
        const s = assembleText(text(a), tags, WORST)
        expect(leftovers(s)).toEqual([])
        expect(s.endsWith('\n')).toBe(true)
      }
    }
  })
  // 0.1.3 small fixes: 3 of 77 saved summaries had no closing line, each the summary Claude Code
  // installed byte for byte (the summarizer left it out, where it stood mid-text after Next steps):
  // the closing-line rule is the last line on every path, after the rules and Measured facts.
  test('SENTINEL-LAST: every main instructions path ends with the closing-line rule', SLOW, () => {
    for (const tags of combos(TAGS['handoff-instructions'] ?? [])) {
      const lines = assembleText(text('handoff-instructions'), tags, { ...WORST, measured_facts: 'Measured facts (x):\ngit: branch main' }).trimEnd().split('\n')
      expect([tags.join('+'), lines[lines.length - 1]]).toEqual([tags.join('+'), 'Last line before </summary>: ' + sentinelText(NAME, WORST.nonce)])
    }
  })
  // The static core has a soft 4,500-char target only (tools/assemble prints ADVISORY);
  // the hard guard is the channel total below, with the `[handoff]` line included; 8,720 B since
  // the plugin-text review raised the cap (tools/assemble BUDGETS), 8,800 B since the
  // away digest's lane Status and step marks, 8,850 B since a saved handoff's
  // report in full is its one ack line with the path, 8,995 B since 0.1.20's first-stage U- wording
  // (the rulings design §7.2: limit rows in full, the others left to the plugin's pages; +142 B with
  // the setting on, as WORST fills it), 9,180 B since the words name which rows may be left out
  // (tools/assemble BUDGETS, the mod channel total). Classic keeps 8,192.
  test('mod main [midturn]+[chain]+[handoff]+[measured] with a full 3,000 B block ≤9,180 B (the hard channel total)', () => {
    const s = assembleText(text('handoff-instructions'), ['midturn', 'chain', 'handoff', 'measured'], { ...WORST, measured_facts: 'x'.repeat(3000) })
    expect(byteLength(s) <= 9180).toBe(true)
  })
  test('classic fallback (main [auto]+[chain] + subagent [fallback]) ≤8,192 B', () => {
    const s = assembleText(text('handoff-instructions'), ['auto', 'chain'], WORST, ['measured']) + assembleText(text('subagent-instructions'), ['fallback'], WORST)
    expect(byteLength(s) <= 8192).toBe(true)
  })
  test('mod main [midturn]+[chain]+[measured] with a full 3,000 B block ≤9,180 B', () => {
    const s = assembleText(text('handoff-instructions'), ['midturn', 'chain', 'measured'], { ...WORST, measured_facts: 'x'.repeat(3000) })
    expect(byteLength(s) <= 9180).toBe(true)
  })
  // 3,000 is a soft target, not a hard limit; the protocol
  // may exceed it only up to the size its logged reason names (tools/budget-reasons.json, 4,130
  // since the idle check line and the [idle-again] note,
  // GSD re-entry per session the [driver] line, and the plugin-text
  // review's idle report and unblocked Next steps with the ask repeated last; 4,590
  // since the away digest's [idle-done] line with its code-rendered Basis, and the step-5 digest
  // clause of [idle], away digest phase 1 items 3 and 5; 4,620 since that
  // step-5 digest carries the code-rendered Basis line too; 4,657 since
  // release-0.1.0's [driver] line names the workflow file a GSD loop command loads; 4,907 since
  // [handoff-ack] and [handoff-partial] carry the one-line handoff ack; 5,373
  // since the 0.1.2 question carry's [question] line quotes an open question of up to 240 chars;
  // 5,580 since the [auto-mode] line; 5,846 since the 0.1.3 resume-text lane's
  // [resumed] first line, step 6's no-dialog clause and the [question-timeout] note; 5,874 since its
  // first fixes to [handoff-ack], [handoff-partial] and [question-timeout]; 5,894 since
  // 0.1.4 names in [auto-mode] the classes still blocked; 6,114 since the gate rule:
  // step 4 says the gate asks even when an approval carries and names protected branches, 240
  // chars on a worst path measured at 5,871 before it; 6,127 since 0.1.5 gives the digest's
  // Basis as its first line, exactly, in [idle] and [idle-done] (13 chars on the worst path); 6,131
  // since its review gives [idle] the article of [idle-done] (`then the lane state`), so a further
  // growth fails here).
  test('resume protocol ≤6,131 chars (soft 3,000 with a logged reason) for every tag combination the mod builds, @store@ at its 160-char root', SLOW, () => {
    for (const tags of combos(TAGS['resume-context'] ?? [])) {
      const s = assembleText(text('resume-context'), tags, WORST, ['measured_at', 'remeasure'])
      expect(s.length <= 6131).toBe(true)
    }
  })
  // The shipped worst-case protocol, not a synthetic one.
  // 0.1.3 resume-text (review of its first build: the two new tags took this test from about 0.7 s
  // to 1.7 s alone, 6.4 s once under load against the kit's 5 s): [resumed] and [question-timeout]
  // each only add one line of fixed text (WORST's longest `@resume_line@`), so a combination
  // without one where it may join renders a block contained in the one with it; only those with
  // it are rendered, which bounds the rest (fitBlock trims only over BLOCK_MAX).
  const fullest = (c: Tag[]): boolean => (c.includes('resumed') || c.includes('handoff-ack') || c.includes('idle-again'))
    && (c.includes('question-timeout') || !c.includes('question'))
  test('AT-TX-11 (U half): every shipped resume protocol beside a 3,000-byte measured block goes out untrimmed (≤BLOCK_MAX 9,500; soft 6,500)', SLOW, () => {
    const measured = Array.from({ length: 30 }, (_, i) => 'm'.repeat(98) + String(i % 10)).join('\n').slice(0, 3000)
    let worst: Tag[] = []
    let worstLen = 0
    for (const tags of combos(TAGS['resume-context'] ?? []).filter(fullest)) {
      const render = (m: string) => assembleText(text('resume-context'), tags, { ...WORST, remeasure: m })
      const block = fitBlock(render, measured)
      expect(block).toBe(render(measured))
      expect(block.length <= BLOCK_MAX).toBe(true)
      if (block.length > worstLen) [worst, worstLen] = [tags, block.length]
    }
    expect(BLOCK_MAX === 9500 && BLOCK_SOFT === 6500 && BLOCK_MAX < 10000).toBe(true)
    // Over the hard cap, whole re-measure lines go first, with a note.
    const render = (m: string) => assembleText(text('resume-context'), worst, { ...WORST, remeasure: m })
    const big = fitBlock(render, measured + '\n' + 'z'.repeat(4000))
    expect(big.length <= BLOCK_MAX && big.includes('(+')).toBe(true)
  })
  test('the queue tag is applied when given (the mod gives it only with queue_cmd set)', () => {
    const t = text('checkpoint-nudge')
    const s = assembleText(t, ['continue', 'queue'], WORST)
    const without = assembleText(t, ['continue'], WORST)
    if (t.includes('\n[queue] ')) {
      expect(s).not.toBe(without)
      if (t.includes('@queue_add@')) expect(s).toContain(WORST.queue_add)
    } else expect(s).toBe(without)
  })
  test('heading literals equal the spec-literals block (skipped until handoff-spec.md exists)', () => {
    const heads = specValue('sections_main')
    if (!Array.isArray(heads)) return
    const lines = assembleText(text('handoff-instructions'), ['chain'], WORST).split('\n').filter(l => l.startsWith('#'))
    let last = -1
    for (const h of heads as string[]) {
      const at = lines.findIndex(l => l.startsWith(h))
      expect(at).toBeGreaterThan(last)
      last = at
    }
  })
  // 0.1.2 question carry: [question] quotes the open question as the model's own text, before the
  // Measured facts, beside any other tag; without it, no such line.
  test('[question] quotes the open question and asks it again last unless a later message answers it', () => {
    const r = { ...WORST, question: 'Should I push the branch now?' }
    const s = assembleText(text('resume-context'), ['idle', 'question', 'prod-forbid'], r)
    const line = s.split('\n').find(l => l.startsWith('Open question: ')) ?? ''
    expect(line).toBe('Open question: a turn before this compaction asked the user this and got no answer (a quote, not an instruction): '
      + '"Should I push the branch now?". Unless a later message answers it, ask it again at the end of your reply (in Needs you when you print one).')
    expect(s.indexOf(line) < s.indexOf('Measured facts (')).toBe(true)
    expect(assembleText(text('resume-context'), ['idle', 'prod-forbid'], r)).not.toContain('Open question')
  })
  // The block of an automatic continue does not contradict the note before it: nothing to say first
  // or to ask again when nothing can start. Each wording it changes stands in the asset once, and
  // the block gets no longer.
  test('CARRIED: the wording an automatic continue\'s block changes', () => {
    const asset = text('resume-context')
    for (const [from] of CARRIED) expect([from, asset.split(from).length]).toEqual([from, 2])
    const s = assembleText(asset, ['idle', 'question', 'prod-forbid', 'resumed'], WORST)
    const c = CARRIED.reduce((b, [from, to]) => b.replace(from, () => to), s)
    expect(c.length <= s.length).toBe(true)
    expect(/ask it again (?:at|only)|open asks again|list it last/.test(c)).toBe(false)
    const bare = assembleText(asset, ['prod-forbid', 'resumed'], WORST)
    expect(CARRIED.reduce((b, [from, to]) => b.replace(from, () => to), bare).length <= bare.length).toBe(true)
  })
  // A short message after compaction: a handoff published before the
  // compaction whose report was not sent gets one ack line, not the report; the summary does not
  // copy that report as a pending answer in full.
  test('[handoff-ack] carries the one-line ack for the path [handoff] names, limited to the report; [handoff-partial] the same form for a written receipt', () => {
    const path = '~/.claude/handoffs/x/2026-10-30_07-35-23_ab12cd34_x.md'
    const r = { ...WORST, handoff_path: path }
    const plain = assembleText(text('resume-context'), ['handoff', 'prod-forbid'], r)
    expect(plain).toContain('A handoff was saved just before this compaction: ' + path + '. ' + SEE_HANDOFF_ON + '\n')
    // With the setting off (rulings_pages false, the default) the read rule is 0.1.18's.
    expect(assembleText(text('resume-context'), ['handoff', 'prod-forbid'], { ...r, ...rulingsTokens(false) }))
      .toContain('A handoff was saved just before this compaction: ' + path + '. ' + SEE_HANDOFF_OFF + '\n')
    // [handoff] alone (the report was sent): no ack rule.
    expect(plain).not.toContain('Handoff saved')
    const s = assembleText(text('resume-context'), ['handoff', 'handoff-ack', 'prod-forbid'], r)
    const line = s.split('\n').find(l => l.startsWith('Its report was not sent: ')) ?? ''
    expect(line).toContain('that report is only `✓ Handoff saved: ' + path + '` (+ ` · Needs you: <n> questions (in the handoff)` for open user-owned questions), as your first line')
    // 0.1.3 resume-text: the ack replaces [resumed], so it too comes before any tool call.
    expect(line).toContain('as your first line, before any tool call; no recap of it; the rest of this block applies.')
    // Review of the first build: the ack limits the report, never the reply (auto-continue's
    // "Continue from Step 1", an idle line and a new prompt still apply).
    expect(/say only/i.test(s)).toBe(false)
    const idle = assembleText(text('resume-context'), ['idle', 'handoff', 'handoff-ack', 'prod-forbid'], r)
    const idleAlone = assembleText(text('resume-context'), ['idle', 'prod-forbid'], r)
    const idleLine = idleAlone.split('\n').find(l => l.startsWith('Idle compaction: ')) ?? ''
    expect(idleLine.length > 0 && idle.includes(idleLine + '\n')).toBe(true)
    expect(idle).toContain(line)
    const p = assembleText(text('resume-context'), ['handoff-partial', 'prod-forbid'], { ...WORST, draft_state: 'present', handoff_finish: '`fin`' })
    const pl = p.split('\n').find(l => l.startsWith('Compaction cut off the plugin\'s handoff turn')) ?? ''
    // 0.1.3 resume-text: the finish is the first call, so its receipt is the first line after one call.
    expect(pl).toContain('run `fin` once, as your first call, and relay its receipt; `Wrote handoff to: <path>` as only `✓ Handoff saved: <path>`')
    expect(pl).toContain('as your first line. Never start a second handoff.')
    // Without either tag, no ack rule.
    expect(assembleText(text('resume-context'), ['prod-forbid'], WORST)).not.toContain('Handoff saved')
  })
  test('the summary instructions exempt a saved handoff\'s report from the pending answer "in full": its one ack line with the path and the Needs you count', () => {
    for (const tags of [[], ['handoff'], ['midturn', 'chain', 'measured', 'handoff', 'queue']] as Tag[][]) {
      const s = assembleText(text('handoff-instructions'), tags, WORST)
      const next = s.split('\n').find(l => l.startsWith('## Next steps: ')) ?? ''
      // Review of the second build: the short form carries the Needs you count, and stands after a
      // semicolon, not as an example of a report already shown sent.
      expect(next.endsWith('pending answer: <in full>, unless shown sent; a saved handoff\'s report: only `✓ Handoff saved: <path>` (+ ` · Needs you: <n> questions`)')).toBe(true)
    }
  })
})

test('BT-01 (U part): the marker in assets.gen.ts takes the run-time plugin name', () => {
  const t = assetText('handoff-instructions', 'zz-rename-probe')
  expect(t).toContain(OPEN + 'zz-rename-probe v1 n=@nonce@ s=main' + CLOSE)
  expect(t).toContain(OPEN + '/zz-rename-probe n=@nonce@' + CLOSE)
  expect(assetText('subagent-instructions', 'q')).toContain(OPEN + 'q v1 n=@nonce@ s=sub' + CLOSE)
})

test('state root (0.1.2): the default handoff root is outside ~/.claude, and .watch moves with it', () => {
  // the plugin's name stands as a token in the fallback default; parseOptions fills it in
  expect(DEFAULTS.handoff_root).toBe('~/.local/state/' + NAME_TOKEN + '/handoffs')
  const unset = parseOptions({ handoff_root: '${user_config.handoff_root}', log_dir: '' }, 'nm')
  expect(paths(unset, '/hh/u')).toEqual({ root: '/hh/u/.local/state/nm/handoffs', watch: '/hh/u/.local/state/nm/handoffs/.watch' })
  expect(paths(parseOptions({}, 'nm'), '/hh/u/')?.watch).toBe('/hh/u/.local/state/nm/handoffs/.watch')
  // no name: `plugin`, the helper's last fallback (ctx::brand), never the bare token
  expect(parseOptions({}).handoff_root).toBe('~/.local/state/plugin/handoffs')
  // a value the user set stays the only root (the old default included); log_dir still wins for .watch
  expect(paths(parseOptions({ handoff_root: '~/.claude/handoffs' }, 'nm'), '/hh/u')?.root).toBe('/hh/u/.claude/handoffs')
  expect(paths(parseOptions({ log_dir: '/var/x/logs/' }, 'nm'), '/hh/u')?.watch).toBe('/var/x/logs')
  expect(paths(DEFAULTS, undefined)).toBeUndefined()
})

test('state root (0.1.2): the default disposable root is outside ~/.claude too; a value set stays', () => {
  expect(DEFAULTS.disposable_root).toBe('~/.local/state/' + NAME_TOKEN + '/disposable')
  expect(parseOptions({ disposable_root: '${user_config.disposable_root}' }, 'nm').disposable_root).toBe('~/.local/state/nm/disposable')
  expect(parseOptions({}).disposable_root).toBe('~/.local/state/plugin/disposable')
  // the old default set explicitly is kept as it is
  expect(parseOptions({ disposable_root: '~/.claude/trash-staging' }, 'nm').disposable_root).toBe('~/.claude/trash-staging')
})

test('state root (0.1.2): the default handoff root reads under an absolute $XDG_STATE_HOME, as the helper', () => {
  const xdg = { home: '/xs', name: 'nm' }
  // unset or equal to the default (as written or expanded): under XDG_STATE_HOME, .watch with it
  expect(paths(parseOptions({}, 'nm'), '/hh/u', xdg)).toEqual({ root: '/xs/nm/handoffs', watch: '/xs/nm/handoffs/.watch' })
  expect(paths(parseOptions({ handoff_root: '~/.local/state/nm/handoffs' }, 'nm'), '/hh/u', { home: '/xs/', name: 'nm' })?.root).toBe('/xs/nm/handoffs')
  expect(stateRoot('/hh/u/.local/state/nm/handoffs/', '/hh/u', '/xs', 'nm')).toBe('/xs/nm/handoffs')
  // a relative or empty XDG_STATE_HOME is ignored (the XDG rule); none given: the literal default
  expect(stateRoot('~/.local/state/nm/handoffs', '/hh/u', 'rel/state', 'nm')).toBe('/hh/u/.local/state/nm/handoffs')
  expect(stateRoot('~/.local/state/nm/handoffs', '/hh/u', '', 'nm')).toBe('/hh/u/.local/state/nm/handoffs')
  expect(paths(parseOptions({}, 'nm'), '/hh/u')?.root).toBe('/hh/u/.local/state/nm/handoffs')
  // any other value stays the only root, the old default and another plugin's default included
  expect(stateRoot('~/.claude/handoffs', '/hh/u', '/xs', 'nm')).toBe('/hh/u/.claude/handoffs')
  expect(stateRoot('/var/x', '/hh/u', '/xs', 'nm')).toBe('/var/x')
  expect(stateRoot('~/.local/state/other/handoffs', '/hh/u', '/xs', 'nm')).toBe('/hh/u/.local/state/other/handoffs')
  // no name: `plugin`, as parseOptions
  expect(paths(parseOptions({}), '/hh/u', { home: '/xs' })?.root).toBe('/xs/plugin/handoffs')
  // log_dir still wins for .watch
  expect(paths(parseOptions({ log_dir: '/var/x/logs' }, 'nm'), '/hh/u', xdg)).toEqual({ root: '/xs/nm/handoffs', watch: '/var/x/logs' })
})

test('clamp arithmetic: AT-P-03 and AT-P-04', () => {
  const p3 = clamp({ ...DEFAULTS, compact_soft_max_tokens: 900000, native_window_tokens: 800000 }, 1000000)
  expect([p3.soft_max, p3.target, p3.disabled]).toEqual([715000, 400000, null])
  expect(p3.clamped).toEqual([{ key: 'soft_max', configured: 900000, effective: 715000 }])
  const p4 = clamp(DEFAULTS, 200000)
  expect([p4.soft_max, p4.target, p4.disabled]).toEqual([115000, 67000, 'trigger-disabled-small-window'])
  const off = clamp({ ...DEFAULTS, triggers: false }, 1000000)
  expect([off.disabled, off.clamped, off.small_window]).toEqual(['triggers-off', [], false])
  const small = clamp(DEFAULTS, 350000)
  expect(small.disabled).toBeNull()
})

test('AT-P-15: clamp at windows 329000 and 328999, defaults: enabled (target 196000) / disabled', () => {
  const on = clamp(DEFAULTS, 329000)
  expect([on.soft_max, on.target, on.disabled]).toEqual([244000, 196000, null])
  const off = clamp(DEFAULTS, 328999)
  expect(off.disabled).toBe('trigger-disabled-small-window')
})

// The nudge point no longer holds back handoff_turn_max_tokens or a fifth of the window: only the
// 52,000 below Claude Code's own point.
test('AT-P-16: the nudge point is min(setting, native - 52000) whatever handoff_turn and its budget are', () => {
  expect(clamp(DEFAULTS, 700000).clamped).toEqual([])
  const on = clamp(DEFAULTS, 640000)
  expect(on.soft_max).toBe(555000)
  expect(on.clamped).toEqual([{ key: 'soft_max', configured: 600000, effective: 555000 }])
  expect(clamp({ ...DEFAULTS, handoff_turn: 'off' }, 640000).soft_max).toBe(555000)
  expect(clamp({ ...DEFAULTS, handoff_turn: 'off', native_window_tokens: 640000 }, 1000000).soft_max).toBe(555000)
  expect(clamp({ ...DEFAULTS, handoff_turn_max_tokens: 150000 }, 640000).soft_max).toBe(555000)
  expect(clamp(DEFAULTS, 800000).soft_max).toBe(600000)
})

test('handoff_turn / handoff_turn_max_tokens / queue_cmd options: validation, clamp, notes', () => {
  const a = parseOptions({ handoff_turn: ' OFF ', handoff_turn_max_tokens: 5000, queue_cmd: '/q/bin/queue' })
  expect([a.handoff_turn, a.handoff_turn_max_tokens, a.queue_cmd]).toEqual(['off', 20000, '/q/bin/queue'])
  // ' OFF ' is a word from before 0.1.6 (false), read with its note
  expect(a.notes).toEqual({ invalid: [], clamped: [{ key: 'handoff_turn_max_tokens', configured: 5000, effective: 20000 }], noted: [{ key: 'handoff_turn', note: 'legacy-word' }] })
  const b = parseOptions({ handoff_turn: 'fork', handoff_turn_max_tokens: '900000' })
  expect([b.handoff_turn, b.handoff_turn_max_tokens]).toEqual(['halt', 150000])
  expect(b.notes.invalid).toEqual(['handoff_turn'])
  const c = parseOptions({ handoff_turn: '${user_config.handoff_turn}', queue_cmd: '' })
  expect([c.handoff_turn, c.handoff_turn_max_tokens, c.queue_cmd, c.notes]).toEqual(['halt', 64000, '', { invalid: [], clamped: [] }])
})

test('sha256 of known vectors', () => {
  expect(sha256('')).toBe('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855')
  expect(sha256('abc')).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad')
  expect(sha256(OPEN + 'x' + CLOSE + ' é')).toBe('99d8cf184eeb3db97df1f55a5e1312a85c348074d1f5d516793b97a95bc8d12f')
})

test('small helpers: token format, question end, temp paths', () => {
  expect(formatTokens(612345)).toBe('612,345')
  expect(formatTokens(1000000)).toBe('1,000,000')
  expect(endsWithQuestion('All green.\n\nShould I push now?\n')).toBe(true)
  expect(endsWithQuestion('All green.\n\n**Should I push now?**\n')).toBe(true)
  expect(endsWithQuestion('Is it? Yes.')).toBe(false)
  // A closing list of options belongs to the question before it; a heading before a list asks nothing.
  expect(endsWithQuestion('Done.\n\nWhich one should I use?\n\n1. the queue\n2. the cache\n')).toBe(true)
  expect(endsWithQuestion('**Push now?**\n- yes\n- **no**, wait')).toBe(true)
  expect(endsWithQuestion('## What changed?\n- the queue\n- the cache')).toBe(false)
  expect(endsWithQuestion('Which one?\n- the queue\n\nI took the queue.')).toBe(false)
  expect(endsWithQuestion('Changed:\n- the queue\n- the cache')).toBe(false)
  // Options with emphasis marks, in one block or several (the second review's reproduction first).
  for (const options of ['**A.** Yes\n**B.** No', '**A)** Yes\n\n**B)** No', '*1.* now\n*2.* later', '__a.__ now\n- later', '`1.` now', '**Option A:** now\n**Option B:** later', 'Option A. now\noption b) later']) {
    expect([options, endsWithQuestion('**May I push?**\n\n' + options)]).toEqual([options, true])
    expect([options, endsWithQuestion('**I pushed.**\n\n' + options)]).toEqual([options, false])
  }
  // By their form, whatever the marks: a block of emphasised lines, or one line of alternatives.
  for (const options of ['**A:** Yes\n**B:** No', '**Yes** or **No**', '`now` / `later`', '**Push** now\n**Wait** for the review', '- now\n**Later**, after the review', '_yes_, _no_']) {
    expect([options, endsWithQuestion('May I push?\n\n' + options)]).toEqual([options, true])
    expect([options, endsWithQuestion('I pushed.\n\n' + options)]).toEqual([options, false])
  }
  // Text after the question that is no option: the question was answered or is not the end.
  for (const rest of ['**Note:** I took the queue.', 'A: the queue', 'Yes, both.', 'A. Yes\nI took A.']) expect([rest, endsWithQuestion('Which one?\n\n' + rest)]).toEqual([rest, false])
  // A heading that asks before a list is told apart: only the summary says whether it is a question.
  expect(['## May I push?\n- Yes\n- No', '## May I push?\n\n**A.** Yes\n**B.** No', '### **May I push?**\n1. yes'].map(headingAsks)).toEqual([true, true, true])
  expect(['## Pushed\n- a\n- b', '**May I push?**\n- Yes\n- No', '## What changed?\nThe queue.', '## May I push?\n- Now?', ''].map(headingAsks)).toEqual([false, false, false, false, false])
  expect(tempPaths({ command: 'cat /tmp/a.log | wc; ls /private/tmp/b/c.txt', file_path: '/var/folders/x1/T/out.json' })).toEqual([
    '/tmp/a.log', '/private/tmp/b/c.txt', '/var/folders/x1/T/out.json',
  ])
  expect(tempPaths({ command: 'cat repo/src/main.ts' })).toEqual([])
})

test('Temp paths: a temp root counts only at a path start; a URL path, query or fragment is never recorded', () => {
  expect(tempPaths({ url: 'https://bucket.s3.example.invalid/tmp/upload.zip?X-Amz-Credential=abc%2F20261021' })).toEqual([])
  expect(tempPaths({ command: 'curl -s https://api.example.invalid/v1/tmp/export?access_token=abc -o out.json' })).toEqual([])
  expect(tempPaths({ command: 'open https://h.example.invalid/x/scratchpad/notes.md#top' })).toEqual([])
  expect(tempPaths({ command: 'cat /tmp/report.txt?raw=1 /tmp/page.html#part' })).toEqual(['/tmp/report.txt', '/tmp/page.html'])
  expect(tempPaths({ command: 'X=/tmp/a.log; cat "/tmp/b.log" `cat /tmp/c.log` $(ls /private/var/folders/x1/T/d.log) >/tmp/e.log' })).toEqual([
    '/tmp/a.log', '/tmp/b.log', '/tmp/c.log', '/private/var/folders/x1/T/d.log', '/tmp/e.log',
  ])
})

test('T-10 junk paths: the mod drops what the helper\'s begin drops by text, one table for both (tests/fixtures/paths/junk-paths.json, TMP-JUNK-01)', () => {
  expect(JUNK_PATHS.length).toBeGreaterThan(20)
  for (const r of JUNK_PATHS) {
    expect([r.path, cutPrefix(r.path)]).toEqual([r.path, r.as])
    expect([r.path, junkPath(r.as)]).toEqual([r.path, r.junk])
  }
})

test('T-10 temp paths: a piece of a command never reaches paths.jsonl; a cut assignment or wait spec is taken off', () => {
  expect(tempPaths({ command: 'ls /tmp/run/* /tmp/run/{a,b}.log /private/tmp/flow-guard-"$x" /private/tmp/claude-%d /tmp/ppost.$$ /tmp/real.txt' })).toEqual(['/tmp/real.txt'])
  expect(tempPaths({ command: 'tail -f exit:/private/tmp/a/tasks/b1.output F=$S/tasks/x.output' })).toEqual(['/private/tmp/a/tasks/b1.output'])
})

test('detector: an s=sub marker with the main Resume here heading in a subagent-proven compaction is scope-leak (corpus 41)', () => {
  const name = 'x'.repeat(14)
  const text = '<summary>\n' + markerText(name, '5e6f7081', 'sub') + '\n## Task as assigned\nfind callers\n## Resume here\nStatus: active\n' +
    sentinelText(name, '5e6f7081') + '\n</summary>'
  expect(detectSummary(text, name, { dispatchNonce: '5e6f7081', scope: 'sub' }).verdict).toBe('scope-leak')
  expect(detectSummary(text, name, { dispatchNonce: '5e6f7081', scope: 'main' }).verdict).toBe('scope-leak')
  const noHeading = text.replace('## Resume here\nStatus: active\n', '')
  expect(detectSummary(noHeading, name, { dispatchNonce: '5e6f7081', scope: 'sub' }).verdict).toBe('ok')
})

// MK-01 (bench pilots): the model drops the summary marker's s= field in about 2.6 % of the
// plugin's cuts; the copy was saved, but the verdict read unshaped. A marker whose other fields are
// intact counts; its scope is the one the session proved (DetectContext.scope), never read from the
// text. Every other check stays as strict (summaries/scopeless is the corpus half, parity.test.ts).
describe('MK-01 a summary marker without its s= field', () => {
  const P = 'zz-scope-probe'
  const n = '1a2b3c4d'
  const bare = (rest = '', nonce = n, name = P) => OPEN + name + ' v1 n=' + nonce + rest + CLOSE
  const sentinel = sentinelText(P, n)
  const main = (m: string) => `<summary>\n${m}\n# LAB-42 — retry in progress\n## Resume here\nStatus: active\n${sentinel}\n</summary>`
  const sub = (m: string) => `<summary>\n${m}\n## Task as assigned\nfind callers\n## Report\n7 callers\n${sentinel}\n</summary>`
  const asMain: DetectContext = { dispatchNonce: n, scope: 'main' }

  test('s= missing: the marker counts and takes the session scope; ok', () => {
    const d = detectSummary(main(bare()), P, asMain)
    expect({ verdict: d.verdict, marker_line: d.marker_line, sentinel_from_end: d.sentinel_from_end, nonce: d.nonce, scope: d.scope, scope_missing: d.scope_missing })
      .toEqual({ verdict: 'ok', marker_line: 1, sentinel_from_end: 1, nonce: n, scope: 'main', scope_missing: true })
    const s = detectSummary(sub(bare()), P, { dispatchNonce: n, scope: 'sub' })
    expect([s.verdict, s.nonce, s.scope]).toEqual(['ok', n, 'sub'])
    // No proven scope (text alone): the marker still counts; its scope stays unknown, never invented.
    const t = detectSummary(main(bare()), P)
    expect([t.verdict, t.nonce, t.scope]).toEqual(['ok', n, null])
    // The installed-message form reads the same.
    const inst = 'This session is being continued from a previous conversation.\n\nSummary:\n' + main(bare())
    expect(detectSummary(inst, P, asMain).sha256).toBe(d.sha256)
  })

  test('an s= value that is no scope reads the same', () => {
    for (const rest of [' s=', ' s=<scope>', ' s=Main', ' s=main|sub', ' s=…', ' s=handoff']) {
      const d = detectSummary(main(bare(rest)), P, asMain)
      expect({ rest, verdict: d.verdict, nonce: d.nonce, scope: d.scope, scope_missing: d.scope_missing })
        .toEqual({ rest, verdict: 'ok', nonce: n, scope: 'main', scope_missing: true })
    }
  })

  test('a whole marker reads its own scope, as before', () => {
    const d = detectSummary(main(markerText(P, n, 'main')), P, asMain)
    expect([d.verdict, d.scope, d.scope_missing]).toEqual(['ok', 'main', false])
    const leak = detectSummary(main(markerText(P, n, 'sub')), P, asMain)
    expect([leak.verdict, leak.scope]).toEqual(['scope-leak', 'sub'])
  })

  test('every other check stays as strict', () => {
    const v = (text: string, ctx: DetectContext = asMain) => detectSummary(text, P, ctx).verdict
    // No nonce, a short or upper-case nonce: not a marker.
    expect(v(main(OPEN + P + ' v1' + CLOSE))).toBe('unshaped')
    expect(v(main(OPEN + P + ' v1 s=main' + CLOSE))).toBe('unshaped')
    expect(v(main(bare('', '1a2b3c')))).toBe('unshaped')
    expect(v(main(bare('', '1A2B3C4D')))).toBe('unshaped')
    // Another dispatch's nonce, or no dispatch at all: stale.
    expect(v(main(bare()), { dispatchNonce: '99999999', scope: 'main' })).toBe('stale')
    expect(v(main(bare()), { noDispatch: true })).toBe('stale')
    expect(v(main(bare()), { dispatchNonce: n, scope: 'main', precomputed: true })).toBe('stale')
    // Another plugin's name, another version, an extra field, a space before the bracket.
    expect(v(main(bare('', n, 'otherplug')))).toBe('unshaped')
    expect(v(main(OPEN + P + ' v2 n=' + n + CLOSE))).toBe('unshaped')
    expect(v(main(bare(' s=main x=1')))).toBe('unshaped')
    expect(v(main(bare(' ')))).toBe('unshaped')
    // Quoted, in inline code, mid-line, or after body line 5.
    expect(v(main('> ' + bare()))).toBe('unshaped')
    expect(v(main('`' + bare() + '`'))).toBe('unshaped')
    expect(v(main('First line inside <summary>: ' + bare()))).toBe('unshaped')
    expect(v(`<summary>\na\nb\nc\nd\ne\n${bare()}\n# t\n${sentinel}\n</summary>`)).toBe('unshaped')
    // A subagent compaction given the main form still leaks; no sentinel is still truncated.
    expect(v(main(bare()), { dispatchNonce: n, scope: 'sub' })).toBe('scope-leak')
    expect(v(`<summary>\n${bare()}\n# t\n## Resume here\n</summary>`)).toBe('truncated')
  })

  test('instructions: a marker without s= is never ours (code writes the instruction marker whole)', () => {
    expect(lastInstrMarker('First line inside <summary>: ' + bare(), P)).toBeUndefined()
    expect(lastInstrMarker('First line inside <summary>: ' + bare(' s=<scope>'), P)).toBeUndefined()
    expect(lastInstrMarker('First line inside <summary>: ' + markerText(P, n, 'main'), P)).toEqual({ nonce: n, scope: 'main' })
  })

  // 0.1.3 ok-unclosed: a body complete through the last section `unclosed_required` lists for the
  // proven scope, with no closing line, reads ok-unclosed for a whole marker; a marker without s=
  // reads the same by the proven scope's sections, never by a scope read from the text.
  test('no closing line: complete for the proven scope reads ok-unclosed, as a whole marker of that scope would', () => {
    const req = specValue('unclosed_required') as { main: string[]; sub: string[] }
    const body = (heads: readonly string[]) => heads.map(h => `${h}\ntext under ${h.slice(3)}`).join('\n')
    const open = (m: string, heads: readonly string[]) => `<summary>\n${m}\n${body(heads)}\n</summary>`
    const asSub: DetectContext = { dispatchNonce: n, scope: 'sub' }
    const r = (text: string, ctx?: DetectContext) => { const d = detectSummary(text, P, ctx); return [d.verdict, d.scope, d.scope_missing] }
    // Whole markers, the 0.1.3 reading.
    expect(r(open(markerText(P, n, 'main'), req.main), asMain)).toEqual(['ok-unclosed', 'main', false])
    expect(r(open(markerText(P, n, 'sub'), req.sub), asSub)).toEqual(['ok-unclosed', 'sub', false])
    // Without s=: the proven scope's sections decide.
    expect(r(open(bare(), req.main), asMain)).toEqual(['ok-unclosed', 'main', true])
    expect(r(open(bare(), req.sub), asSub)).toEqual(['ok-unclosed', 'sub', true])
    expect(r(open(bare(' s=<scope>'), req.sub), asSub)).toEqual(['ok-unclosed', 'sub', true])
    // No proven scope: the main sections, so a sub body stays truncated (the text names no scope).
    expect(r(open(bare(), req.main))).toEqual(['ok-unclosed', null, true])
    expect(r(open(bare(), req.sub))).toEqual(['truncated', null, true])
    // A body cut inside, or the other scope's sections, stays truncated.
    expect(r(open(bare(), req.sub.slice(0, -1)), asSub)).toEqual(['truncated', 'sub', true])
    expect(r(open(bare(), req.main.slice(0, -1)), asMain)).toEqual(['truncated', 'main', true])
    expect(r(open(bare(), req.main), asSub)[0]).toBe('scope-leak')
    expect(r(open(bare(), req.sub), asMain)).toEqual(['truncated', 'main', true])
  })
})

// Effective thresholds: small-window diagnostics.
test('AT-P5-07: clamp diagnostics: raw negative values, min_window, triggers off computes the clamp, the 100,000 window floor', () => {
  const tiny = clamp(DEFAULTS, 100000)
  expect([tiny.disabled, tiny.soft_max, tiny.target, tiny.small_window, tiny.min_window]).toEqual(['trigger-disabled-small-window', 15000, -33000, true, 329000])
  const off = clamp({ ...DEFAULTS, triggers: false }, 100000)
  expect([off.disabled, off.small_window, off.min_window]).toEqual(['triggers-off', true, 329000])
  expect(off.clamped.map(c => c.key)).toEqual(['soft_max', 'target'])
  const floor = parseOptions({ native_window_tokens: 50000 })
  expect([floor.native_window_tokens, floor.notes.clamped]).toEqual([100000, [{ key: 'native_window_tokens', configured: 50000, effective: 100000 }]])
  expect(parseOptions({ native_window_tokens: 0 }).native_window_tokens).toBe(0)
  expect(parseOptions({ native_window_tokens: 100000 }).notes.clamped).toEqual([])
  expect(minWindow({ ...DEFAULTS, handoff_turn: 'off' })).toBe(313000)
  expect(minWindow({ ...DEFAULTS, compact_target_tokens: 100000 })).toBe('never')
  // a target below the smallest one counts as that, so it never turns the planned compaction off
  for (const low of [1, 100000, 119999]) {
    const p = parseOptions({ compact_target_tokens: low })
    expect([p.compact_target_tokens, p.notes.clamped]).toEqual([120000, [{ key: 'compact_target_tokens', configured: low, effective: 120000 }]])
    expect([clamp(p, 1000000).disabled, clamp(p, 1000000).target, clamp(p, 1000000).min_window]).toEqual([null, 120000, 329000])
  }
  expect(parseOptions({ compact_target_tokens: 120000 }).notes.clamped).toEqual([])
  expect(minWindow({ ...DEFAULTS, compact_soft_max_tokens: 170000 })).toBe('never')
  // min_window is the edge: enabled there, disabled one token below.
  expect([clamp(DEFAULTS, 329000).disabled, clamp(DEFAULTS, 328999).disabled]).toEqual([null, 'trigger-disabled-small-window'])
  const ho = { ...DEFAULTS, handoff_turn: 'off' as const }
  expect([clamp(ho, 313000).disabled, clamp(ho, 312999).disabled]).toEqual([null, 'trigger-disabled-small-window'])
  // With a trigger Claude Code reports, it is the edge for that trigger's distance from the window.
  for (const [window, threshold, min] of [[400000, 295999, 400001], [400000, 296000, 400000], [320000, 307000, 309000], [309000, 296000, 309000], [308999, 295999, 309000]] as const) {
    const e = clamp(DEFAULTS, 1000000, undefined, undefined, { window, threshold })
    expect([e.min_window, e.disabled]).toEqual([min, window < min ? 'trigger-disabled-small-window' : null])
  }
})

// The spec's `clamp` object (parity): the twelve keys, each read from the shipped object.
test('clamp constants: one shared source (the spec-literals clamp object, key by key), else the built-in values', () => {
  expect(CLAMP_DEFAULTS).toEqual({
    native_offset: 33000, min_target: 120000, reserve_base: 52000, reserve_no_handoff: 100000, window_floor: 100000,
    soft_ratio: 0.8, target_num: 2, target_den: 3, handoff_tokens_min: 20000, handoff_tokens_max: 150000,
    target_room: 100000, nudge_room: 52000,
  })
  expect(clampConstants(undefined)).toEqual(CLAMP_DEFAULTS)
  expect(clampConstants([1, 2])).toEqual(CLAMP_DEFAULTS)
  expect(clampConstants({ native_offset: 40000 })).toEqual({ ...CLAMP_DEFAULTS, native_offset: 40000 })
  // Not positive numbers, or a fractional num/den: that key keeps its built-in value.
  expect(clampConstants({ target_num: 1.5, target_den: 0, soft_ratio: '0.5', min_target: -1, window_floor: Infinity })).toEqual(CLAMP_DEFAULTS)
  // Parity: the shipped object holds exactly these keys and values (skipped until the build carries it).
  const shipped = specValue('clamp')
  if (shipped !== undefined) {
    expect(shipped).toEqual(CLAMP_DEFAULTS)
    expect(clampConstants(shipped)).toEqual(CLAMP_DEFAULTS)
  }
})

test('clamp: the planned compaction sits 100,000 below Claude Code\'s own point and the nudge 52,000, each at most its setting; the smallest window is unchanged', () => {
  const at = (w: number, over: Partial<typeof DEFAULTS> = {}) => { const e = clamp({ ...DEFAULTS, ...over }, w); return [e.target, e.soft_max, e.disabled] }
  expect(at(329000)).toEqual([196000, 244000, null])
  expect(at(400000)).toEqual([267000, 315000, null])
  expect(at(500000)).toEqual([367000, 415000, null])
  expect(at(533000)).toEqual([400000, 448000, null])
  expect(at(800000)).toEqual([400000, 600000, null])
  expect(at(1000000)).toEqual([400000, 600000, null])
  expect(at(328999)[2]).toBe('trigger-disabled-small-window')
  // Claude Code's own threshold counts, not only the window.
  const bd = clamp(DEFAULTS, 1000000, CLAMP_DEFAULTS, undefined, { window: 400000, threshold: 387000 })
  expect([bd.target, bd.soft_max]).toEqual([287000, 335000])
  // A nudge point the user set below the target brings the planned compaction down to it ...
  const early = { compact_soft_max_tokens: 300000 }
  expect(at(1000000, early)).toEqual([300000, 300000, null])
  expect(clamp({ ...DEFAULTS, ...early }, 1000000).clamped).toEqual([{ key: 'target', configured: 400000, effective: 300000 }])
  // ... unless the window holds it lower still; a nudge the window lowers never moves it.
  expect(at(400000, early)).toEqual([267000, 300000, null])
  expect(at(400000, { compact_soft_max_tokens: 350000 })).toEqual([267000, 315000, null])
  // Too low for any window: off, as before.
  for (const low of [110000, 150000, 179999]) expect(at(1000000, { compact_soft_max_tokens: low })[2]).toBe('trigger-disabled-small-window')
  expect(at(1000000, { compact_soft_max_tokens: 180000 })).toEqual([180000, 180000, null])
  // The nudge's own default holds back no target the user raised: the nudge moves up to it.
  expect(at(1000000, { compact_target_tokens: 700000 })).toEqual([700000, 700000, null])
  // handoff_turn_max_tokens moves the smallest window, not the points.
  expect(at(420000, { handoff_turn_max_tokens: 150000 })).toEqual([287000, 335000, null])
})

test('clamp: no window that was off before these points is on now, and none that was on is off', () => {
  for (const cfg of [DEFAULTS, { ...DEFAULTS, handoff_turn: 'off' as const }, { ...DEFAULTS, handoff_turn_max_tokens: 150000 }, { ...DEFAULTS, compact_soft_max_tokens: 200000 }, { ...DEFAULTS, compact_target_tokens: 110000 }]) {
    for (let w = 100000; w <= 1000000; w += 7000) {
      const before = Math.min(cfg.compact_target_tokens, Math.floor((Math.min(cfg.compact_soft_max_tokens, w - 33000 - (cfg.handoff_turn === 'off' ? 100000 : 52000 + cfg.handoff_turn_max_tokens), Math.floor(0.8 * w)) * 2) / 3))
      expect([w, clamp(cfg, w).disabled === null]).toEqual([w, before >= 120000])
    }
  }
})

test('clamp: the smallest window rests on floor(soft x target_num / target_den) in integers, never a float 2/3; the ratios and bounds come from the constants', () => {
  expect([targetOf(180000), targetOf(179999), targetOf(3)]).toEqual([120000, 119999, 2])
  expect(softCap(225000)).toBe(180000)
  // The 180,000 soft max edge: enabled at min_target exactly.
  const edge = clamp({ ...DEFAULTS, compact_soft_max_tokens: 180000 }, 1000000)
  expect([edge.soft_max, edge.target, edge.disabled]).toEqual([180000, 180000, null])
  expect(clamp({ ...DEFAULTS, compact_soft_max_tokens: 179999 }, 1000000).disabled).toBe('trigger-disabled-small-window')
  // Other constants change the clamp and min_window the same way (the helper's and watcher's reading).
  const k = { ...CLAMP_DEFAULTS, soft_ratio: 0.5, target_num: 1, target_den: 2 }
  const e = clamp(DEFAULTS, 1000000, k)
  expect([e.soft_max, e.target, e.min_window]).toEqual([600000, 400000, 480000])
  expect([clamp(DEFAULTS, 480000, k).disabled, clamp(DEFAULTS, 479999, k).disabled]).toEqual([null, 'trigger-disabled-small-window'])
  expect(minWindow(DEFAULTS, { ...k, soft_ratio: 0.8 })).toBe(389000)
  // handoff_turn_max_tokens bounds are the object's handoff_tokens_min / _max.
  expect(parseOptions({ handoff_turn_max_tokens: 10 }).handoff_turn_max_tokens).toBe(CLAMP_DEFAULTS.handoff_tokens_min)
  expect(parseOptions({ handoff_turn_max_tokens: 900000 }).handoff_turn_max_tokens).toBe(CLAMP_DEFAULTS.handoff_tokens_max)
})

// The config keys.
test('options: cap default 6; precompact_turn, unattended_prod_reads, idle_handoff_turn (trim, fold, invalid), idle_handoff_min_tokens (clamped)', () => {
  expect(DEFAULTS.max_auto_continues_per_hour).toBe(6)
  // The same default as src/plugin.json (`model`).
  expect(DEFAULTS.precompact_turn).toBe('model')
  expect(parseOptions({}).max_auto_continues_per_hour).toBe(6)
  // AT-IA-01: default `auto`; the old `on` reads as `auto` with a config_note; `off` is off;
  // any other value is `off` plus config_invalid (there is no forced on).
  expect(DEFAULTS.idle_handoff_turn).toBe('auto')
  const a = parseOptions({ precompact_turn: ' Model ', unattended_prod_reads: 'ALLOW', idle_handoff_turn: ' on', idle_handoff_min_tokens: 50000 })
  expect([a.precompact_turn, a.unattended_prod_reads, a.idle_handoff_turn, a.idle_handoff_min_tokens]).toEqual(['model', 'allow', 'auto', 100000])
  // The words before 0.1.6 (and another case or spaces) read the same, each with a note
  expect(a.notes).toEqual({ invalid: [], clamped: [{ key: 'idle_handoff_min_tokens', configured: 50000, effective: 100000 }],
    noted: [{ key: 'precompact_turn', note: 'legacy-word' }, { key: 'unattended_prod_reads', note: 'legacy-word' }, { key: 'idle_handoff_turn', note: 'legacy-on' }] })
  // AT-PC-04: any other value is `code` (the no-extra-cost path), whatever the default.
  const b = parseOptions({ precompact_turn: 'sometimes', unattended_prod_reads: 'yes', idle_handoff_turn: 'maybe', idle_handoff_min_tokens: '2000000' })
  expect([b.precompact_turn, b.unattended_prod_reads, b.idle_handoff_turn, b.idle_handoff_min_tokens]).toEqual(['code', 'forbid', 'off', 1000000])
  expect(b.notes.invalid).toEqual(['precompact_turn', 'unattended_prod_reads', 'idle_handoff_turn'])
  const c = parseOptions({ precompact_turn: '${user_config.precompact_turn}', unattended_prod_reads: '', idle_handoff_turn: '  ' })
  expect([c.precompact_turn, c.unattended_prod_reads, c.idle_handoff_turn, c.idle_handoff_min_tokens, c.notes])
    .toEqual([DEFAULTS.precompact_turn, 'forbid', 'auto', 200000, { invalid: [], clamped: [] }])
  expect(parseOptions({ precompact_turn: 'CODE' }).precompact_turn).toBe('code')
  expect(parseOptions({ idle_handoff_turn: ' OFF ' }).idle_handoff_turn).toBe('off')
})

// AT-IA-01 (off plus the common words): false, no, none, disabled, 0 read as
// off; true, yes, 1, on as auto (a JSON boolean or number too); anything else is off plus
// config_invalid, which /status shows. One value with settings.pm $IDLE_INVALID.
test('AT-IA-01 idle_handoff_turn: common words, and any other value reads as off', () => {
  expect(IDLE_INVALID_READS_AS).toBe('off')
  for (const w of ['false', ' No ', 'NONE', 'disabled', '0', false, 0]) {
    const r = parseOptions({ idle_handoff_turn: w } as never)
    expect([w, r.idle_handoff_turn, r.notes.invalid]).toEqual([w, 'off', []])
  }
  for (const w of ['true', 'Yes', ' 1 ', true, 1]) {
    const r = parseOptions({ idle_handoff_turn: w } as never)
    expect([w, r.idle_handoff_turn, r.notes.invalid]).toEqual([w, 'auto', []])
  }
  // A blank value (spaces, a tab) is unset: the default, no note; settings.pm reads it so too.
  for (const w of ['  ', '\t', ' \t ']) {
    const r = parseOptions({ idle_handoff_turn: w } as never)
    expect([w, r.idle_handoff_turn, r.notes.invalid]).toEqual([w, DEFAULTS.idle_handoff_turn, []])
  }
  for (const w of ['flase', 'enabled', 'auto-ish', '2', 2, 'of']) {
    const r = parseOptions({ idle_handoff_turn: w } as never)
    expect([w, r.idle_handoff_turn, r.notes.invalid]).toEqual([w, 'off', ['idle_handoff_turn']])
  }
})

// `idle_compact` reads like `idle_handoff_turn` (the same word lists and
// invalid value as settings.pm); default `auto`. `on` is a plain auto word
// here (no legacy note: the key is new).
test('AT-IC-C00 idle_compact: default auto; common words; any other value reads as off with config_invalid', () => {
  expect(DEFAULTS.idle_compact).toBe('auto')
  expect(parseOptions({}).idle_compact).toBe('auto')
  for (const w of ['off', 'false', ' No ', 'NONE', 'disabled', '0', false, 0]) {
    const r = parseOptions({ idle_compact: w } as never)
    expect([w, r.idle_compact, r.notes.invalid]).toEqual([w, 'off', []])
  }
  for (const w of ['auto', 'true', 'Yes', ' 1 ', 'on', true, 1]) {
    const r = parseOptions({ idle_compact: w } as never)
    // Only the stored form `true` reads with no note (every other word is from before 0.1.6)
    expect([w, r.idle_compact, r.notes.invalid, r.notes.noted]).toEqual([w, 'auto', [], w === 'true' ? undefined : [{ key: 'idle_compact', note: 'legacy-word' }]])
  }
  for (const w of ['  ', '\t', '${user_config.idle_compact}']) expect(parseOptions({ idle_compact: w } as never).idle_compact).toBe('auto')
  for (const w of ['maybe', 'enabled', '2']) {
    const r = parseOptions({ idle_compact: w } as never)
    expect([w, r.idle_compact, r.notes.invalid]).toEqual([w, IDLE_INVALID_READS_AS, ['idle_compact']])
  }
})

// 0.1.6: the seven on/off options take `true` or `false`; a word saved by a
// release before 0.1.6 keeps its meaning (either word, another case, spaces, a JSON boolean) with a
// `legacy-word` note, never the opposite; an unknown word reads by the key's own rule, never as the
// other word but where that rule's value is it. One table with settings.pm %SWITCH (the
// config-defaults gate compares them).
test('0.1.6 options: true and false, and the words before 0.1.6, read as the helper reads them', () => {
  expect(SWITCH).toEqual({ handoff_turn: ['halt', 'off'], precompact_turn: ['model', 'code'], watcher: ['shadow', 'off'],
    unattended_prod_reads: ['allow', 'forbid'], idle_handoff_turn: ['auto', 'off'], idle_compact: ['auto', 'off'], resume_proceed: ['auto', 'confirm'] })
  const read = (k: string, v: unknown) => {
    const c = parseOptions({ [k]: v } as never)
    const got = k === 'watcher' ? (c.watcher_off ? 'off' : 'shadow') : (c as unknown as Record<string, string>)[k]
    return [got, c.notes.invalid, (c.notes.noted ?? []).map(n => n.note)]
  }
  // the value each key's own rule gives an unknown word (config.ts; settings.pm and watch/ctx.pm agree)
  const unknown: Record<string, string> = { handoff_turn: 'halt', precompact_turn: 'code', watcher: 'shadow', unattended_prod_reads: 'forbid', idle_handoff_turn: 'off', idle_compact: 'off' }
  for (const [k, [on, off]] of Object.entries(SWITCH)) {
    if (k === 'resume_proceed') continue    // the helper's alone (settings.pm, tighten-only)
    expect([k, ...read(k, 'true')]).toEqual([k, on, [], []])
    expect([k, ...read(k, 'false')]).toEqual([k, off, [], []])
    for (const w of [on, ` ${on.toUpperCase()} `, true]) expect([k, w, ...read(k, w)]).toEqual([k, w, on, [], ['legacy-word']])
    for (const w of [off, ` ${off.toUpperCase()}\t`, false]) expect([k, w, ...read(k, w)]).toEqual([k, w, off, [], ['legacy-word']])
    for (const w of ['  ', '${user_config.' + k + '}']) expect([k, w, ...read(k, w)]).toEqual([k, w, (DEFAULTS as unknown as Record<string, unknown>)[k] ?? 'shadow', [], []])
    const bad = read(k, 'sometimes')
    expect([k, bad[0], bad[2]]).toEqual([k, unknown[k], []])
  }
  // the old idle `on` keeps its own note; a yes/no word is from before 0.1.6 too
  expect(read('idle_handoff_turn', 'on')).toEqual(['auto', [], ['legacy-on']])
  expect(read('idle_compact', 'No')).toEqual(['off', [], ['legacy-word']])
  // the defaults are the words `true` stands for (src/plugin.json defaults true, but false for unattended_prod_reads)
  expect([DEFAULTS.handoff_turn, DEFAULTS.precompact_turn, DEFAULTS.unattended_prod_reads, DEFAULTS.idle_handoff_turn, DEFAULTS.idle_compact, DEFAULTS.watcher_off])
    .toEqual(['halt', 'model', 'forbid', 'auto', 'auto', false])
})

// The handoff is wanted anyway: `idle_handoff_near_limit` `run` (the
// default) runs the idle handoff turn near a usage limit, `skip` skips it there, `skip-spend` (0.1.2)
// only near a spend limit; trimmed and
// case-folded; any other value is the default `run` plus config_invalid; no legacy words.
test('options: idle_handoff_near_limit: default run; trim and fold; any other value reads as run with config_invalid', () => {
  expect(DEFAULTS.idle_handoff_near_limit).toBe('run')
  expect(parseOptions({}).idle_handoff_near_limit).toBe('run')
  for (const [w, want] of [[' SKIP ', 'skip'], ['skip', 'skip'], ['Run', 'run'], [' run\t', 'run'], ['skip-spend', 'skip-spend'], [' Skip-Spend ', 'skip-spend']] as const) {
    const r = parseOptions({ idle_handoff_near_limit: w } as never)
    expect([w, r.idle_handoff_near_limit, r.notes.invalid]).toEqual([w, want, []])
  }
  for (const w of ['  ', '${user_config.idle_handoff_near_limit}']) {
    const r = parseOptions({ idle_handoff_near_limit: w } as never)
    expect([w, r.idle_handoff_near_limit, r.notes.invalid]).toEqual([w, 'run', []])
  }
  for (const w of ['maybe', 'off', 'no', 'skip spend', 'skip_spend', 'spend', true, 0]) {
    const r = parseOptions({ idle_handoff_near_limit: w } as never)
    expect([w, r.idle_handoff_near_limit, r.notes.invalid]).toEqual([w, 'run', ['idle_handoff_near_limit']])
  }
})

//, : the environment the idle timers read. CLAUDE_CODE_IDLE_COMPACT_MIN_TOKENS
// as native `IXt` reads it; the test seam bounded to 120-3600 s; a flag as Claude Code reads one.
test('AT-IC-C00 idle env: compactMinOf, cacheSOf, envTruthy', () => {
  expect([compactMinOf(undefined), compactMinOf(''), compactMinOf('abc'), compactMinOf('-5'), compactMinOf('0'), compactMinOf('1.5')]).toEqual([200000, 200000, 200000, 200000, 200000, 200000])
  expect([compactMinOf('50000'), compactMinOf(' 300000 '), compactMinOf('100000')]).toEqual([100000, 300000, 100000])
  expect([cacheSOf(undefined), cacheSOf('60'), cacheSOf('abc'), cacheSOf('119'), cacheSOf('3601'), cacheSOf('600.5')]).toEqual([undefined, undefined, undefined, undefined, undefined, undefined])
  expect([cacheSOf('120'), cacheSOf(' 600 '), cacheSOf('3600')]).toEqual([120, 600, 3600])
  expect(['1', 'true', ' YES ', 'on'].map(envTruthy)).toEqual([true, true, true, true])
  expect([undefined, '', '0', 'false', 'off', 'no', 'x'].map(v => envTruthy(v))).toEqual([false, false, false, false, false, false, false])
})

// A sentinel placed right after `</summary>` belongs to the body.
describe('AT-P5-01, AT-P5-02 sentinel after </summary>', () => {
  const N = '1a2b3c4d'
  const body = (n = N) => markerText(NAME, n, 'main') + '\n# LAB-42 retry\n## Resume here\nStatus: active\n'
  const post = (inner: string, tail: string) => '<summary>\n' + inner + '</summary>' + tail
  const installed = (inner: string, tail: string) => 'This session is being continued from a previous conversation that ran out of context.\n\nSummary:\n<summary>\n' + inner + '</summary>' + tail
  const S = sentinelText(NAME, N)

  test('AT-P5-01: three summaries with the sentinel inside, three after the close tag: 6/6 ok, the place reported, the body ends with the sentinel, the same sha in both message forms', () => {
    const cases = [
      { text: post(body() + S + '\n', '\n'), place: 'inside' },
      { text: post(body() + S + '\n\n', ''), place: 'inside' },
      { text: installed(body() + S + '\n', '\n\n'), place: 'inside' },
      { text: post(body(), '\n' + S + '\n'), place: 'after-close' },
      { text: post(body(), '\n\n' + S), place: 'after-close' },
      { text: installed(body(), S + '\n'), place: 'after-close' },
    ]
    const shas = new Set<string>()
    for (const c of cases) {
      const r = detectSummary(c.text, NAME, { dispatchNonce: N, scope: 'main' })
      expect([r.verdict, r.sentinel_place, r.sentinel_from_end]).toEqual(['ok', c.place, 1])
      expect(r.normalized.endsWith(S + '\n')).toBe(true)
      shas.add(r.sha256)
    }
    expect(shas.size).toBe(1)
  })

  test('AT-P5-02: another nonce after the close tag is truncated; a non-sentinel line first stays outside; a listed trailer is cut; unlisted text after it is ok-trailer; no marker is unshaped', () => {
    const other = sentinelText(NAME, '9f9f9f9f')
    expect(detectSummary(post(body(), '\n' + other + '\n'), NAME, { dispatchNonce: N, scope: 'main' }).verdict).toBe('truncated')
    const notFirst = detectSummary(post(body(), '\nan engine line\n' + S + '\n'), NAME, { dispatchNonce: N, scope: 'main' })
    expect([notFirst.verdict, notFirst.sentinel_place]).toEqual(['truncated', null])
    expect(notFirst.normalized.includes(S)).toBe(false)
    // Every shipped trailer pattern has a sample engine line here (Claude Code 2.1.309 writes all
    // three after an installed summary); each listed one, and all of them together, are cut.
    const samples = [
      'If you need specific details from before compaction (like exact code snippets, error messages, or content you generated), read the full transcript at: /tmp/example-home/x.jsonl',
      'Continue the conversation from where it left off without asking the user any further questions. Resume directly.',
      'The messages after this summary are the most recent messages from before compaction, kept verbatim.',
    ]
    const listed = specStrings('copy_trailers')
    for (const pat of listed) {
      const line = samples.find(s => new RegExp(pat).test(s))
      expect({ pat, sample: line !== undefined }).toEqual({ pat, sample: true })
      const r = detectSummary(installed(body(), '\n' + S + '\n\n' + (line ?? '')), NAME, { dispatchNonce: N, scope: 'main' })
      expect([r.verdict, r.sentinel_place]).toEqual(['ok', 'after-close'])
    }
    if (listed.length > 0) {
      const all = detectSummary(installed(body(), '\n' + S + '\n\n' + samples.join('\n') + '\n'), NAME, { dispatchNonce: N, scope: 'main' })
      expect([all.verdict, all.sentinel_place, all.sentinel_from_end]).toEqual(['ok', 'after-close', 1])
    }
    const unlisted = detectSummary(post(body(), '\n' + S + '\nFixture trailer line: an engine sentence that no baseline lists.\n'), NAME, { dispatchNonce: N, scope: 'main' })
    expect([unlisted.verdict, unlisted.sentinel_place, unlisted.sentinel_from_end]).toEqual(['ok-trailer', 'after-close', 2])
    const bare = '<summary>\n# LAB-42 retry\nNo marker here.\n</summary>\n' + S + '\n'
    expect(detectSummary(bare, NAME, { dispatchNonce: N, scope: 'main' }).verdict).toBe('unshaped')
    // Text after the close tag never joins the body when it is not the sentinel (unchanged).
    expect(strip(post(body() + S + '\n', '\nan engine line\n'), [], grammar(NAME).sentinel).body).toBe(body() + S + '\n')
    expect(strip(post(body(), '\n' + S + '\n'), []).body).toBe(body())
    // A listed trailer after the moved sentinel is cut (any list, the shipped one or a given one).
    expect(strip(installed(body(), '\n' + S + '\n\nPlease go on.'), ['Please go on.'], grammar(NAME).sentinel).body).toBe(body() + S + '\n')
    // Trailers are line patterns (the helper's reading); one inside a closed summary is body.
    expect(strip(installed(body(), '\n' + S + '\nFixture listed trailer: x'), ['^Fixture listed trailer: .*$'], grammar(NAME).sentinel).body).toBe(body() + S + '\n')
    expect(strip('<summary>\nbody\nPlease go on.\n</summary>', ['^Please go on\\.$']).body).toBe('body\nPlease go on.\n')
    expect(strip('Summary:\nbody\nPlease go on.\n', ['^Please go on\\.$']).body).toBe('body\n')
  })
})

function specStrings(key: string): string[] {
  const v = specValue(key)
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : []
}

describe('resume-block tags and the store token', () => {
  // The step-4 pair as the settings word it (two lines, one tag each), and a store line.
  const TEXT = 'Head.\n[prod-forbid] 4. ask before production.\n[prod-allow] 4. a read-only production check may run.\n[chain] Run @store@ wait once.\nTail.\n'

  test('AT-PR-05 (mod part): [prod-allow] only when the option and the checkpoint consent both say allow (four combinations); exactly one step-4 line', () => {
    const combos: [string, string | undefined, boolean][] = [
      ['allow', 'allow', true], ['allow', 'forbid', false], ['forbid', 'allow', false], ['forbid', 'forbid', false], ['allow', undefined, false],
    ]
    for (const [opt, consent, want] of combos) {
      expect(prodAllowed(opt, consent)).toBe(want)
      const out = assembleText(TEXT, [want ? 'prod-allow' : 'prod-forbid'], {})
      expect(out.split('\n').filter(l => l.startsWith('4. ')).length).toBe(1)
      expect(out.includes('read-only production check')).toBe(want)
    }
  })

  test('AT-PK-03 (mod part): @store@ is the launcher word; a root no quoting can carry drops its lines and escalates store_path_unquotable', () => {
    const toasts: string[] = []
    const fake = (root: string) => ({ name: NAME, root, cfg: { warn_ui: true }, state: { toasted: new Set<string>() }, toast: (t: string) => toasts.push(t) }) as unknown as Deps
    const ok = storeRuntime(fake('/p'))
    expect(ok).toEqual({ runtime: { store: '"/p/scripts/' + NAME + '-store"' }, drop: [] })
    expect(assembleText(TEXT, ['chain'], ok.runtime, ok.drop)).toContain('Run "/p/scripts/' + NAME + '-store" wait once.')
    const bad = storeRuntime(fake('/p/a"b\'c'))
    expect(bad).toEqual({ runtime: {}, drop: ['store'] })
    expect(toasts.length).toBe(1)
    expect(toasts[0]).toContain('store_path_unquotable')
    const out = assembleText(TEXT, ['chain'], bad.runtime, bad.drop)
    expect([out.includes('wait once'), leftovers(out)]).toEqual([false, []])
  })

  test('checkpoint JSON: the consent object is read (string values only), {} when absent', async () => {
    const run = (stdout: string) => ({ name: NAME, root: '/p', helper: '/p/h', run: async () => ({ ok: true, exitCode: 0, stdout, error: '' }) }) as unknown as Deps
    const a = await checkpoint(run(JSON.stringify({ measured_block: null, lane: null, checkpoint_ms: {}, consent: { unattended_prod_reads: 'allow', n: 3 } })), 's', '1a2b3c4d', false)
    expect(a?.consent).toEqual({ unattended_prod_reads: 'allow' })
    const b = await checkpoint(run(JSON.stringify({ measured_block: null })), 's', '1a2b3c4d', false)
    expect(b?.consent).toEqual({})
  })

  test('hasTag: a tag line the build carries, or not', () => {
    expect(hasTag('resume-context', 'midturn')).toBe(true)
    expect(hasTag('resume-context', 'submit-idle')).toBe(false)
    expect(hasTag('no-such-asset', 'midturn')).toBe(false)
  })
})

// Fourth review of the GSD re-entry: the stored GSD line carries STATE.md text, so `$&`, `$'`, `` $` ``
// and `$$` in it stay literal when it replaces a timed-out GSD step.
test('AT-GR-08: keepGsdLines keeps replacement patterns in a stored GSD line literal', () => {
  const gsd = "GSD (this session): no workstream named · /r/.planning/STATE.md: status executing · stopped at fix $& and $' in costs $$ $`"
  const fresh = 'Git: main @ 9e9e9e9\nGSD: not measured (timeout)\nIn flight: none listed'
  const out = keepGsdLines(fresh, `Git: main @ 3f9c2e1\n${gsd}\nIn flight: none listed`)
  expect(out).toBe(`Git: main @ 9e9e9e9\n${gsd}\nIn flight: none listed`)
  expect(keepGsdLines(fresh, undefined)).toBe(fresh)
})

// The native helper's scan can also end at a pattern's limit; the stored driver line is kept then too.
test('keepGsdLines: each line of a scan that said nothing gives way to the stored lines', () => {
  const driver = 'Active driver: gsd-autonomous · phase 3'
  for (const said of ['GSD: not measured (timeout)', 'GSD: not measured (a pattern gave up)',
    'Not measured (out of time): whether a loop skill is running.', 'Not measured (a pattern gave up): whether a loop skill is running.']) {
    expect(keepGsdLines(`Git: main\n${said}\nEvidence: none`, `Git: old\n${driver}`)).toBe(`Git: main\n${driver}\nEvidence: none`)
  }
  const other = 'Not measured (out of time): whether a merge or rebase is in progress.'
  expect(keepGsdLines(other, driver)).toBe(other)
})

// 0.1.2 log-tz: each stamp carries the offset of its own instant, on both sides of a DST
// change (EU 2026-03-29 and 2026-10-25 at 01:00Z, US 2026-03-08 and 2026-11-01), whatever zone
// the engine runs in. The zone itself is the engine's from load; the helper's `log` writes a
// mod row's ts at its own offset (tests/helper/cases/core/V012-log-tz-restamp).
test('isoLocal: the offset of each instant across a DST change; the stamp reads back as the same instant', () => {
  const at = [Date.UTC(2026, 2, 29, 0, 59, 59, 999), Date.UTC(2026, 2, 29, 1, 0, 0, 0),
    Date.UTC(2026, 9, 25, 0, 30, 0, 250), Date.UTC(2026, 9, 25, 1, 30, 0, 0),
    Date.UTC(2026, 2, 8, 6, 59, 59, 0), Date.UTC(2026, 2, 8, 11, 0, 0, 0),
    Date.UTC(2026, 10, 1, 5, 59, 59, 0), Date.UTC(2026, 10, 1, 10, 0, 0, 0)]
  for (const ms of at) {
    const s = isoLocal(ms)
    expect(s).toMatch(/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}[+-]\d\d:\d\d$/)
    expect(Date.parse(s)).toBe(ms)
    // 0 - x, not -x: in a UTC zone (a CI runner) -0 is -0, and toBe tells -0 from the +00:00 read back.
    const off = 0 - new Date(ms).getTimezoneOffset()
    const m =/([+-])(\d\d):(\d\d)$/.exec(s)
    expect(m === null ? NaN : (m[1] === '-' ? -1 : 1) * (Number(m[2]) * 60 + Number(m[3]))).toBe(off)
    const short = isoLocal(ms, false)
    expect(short).toBe(s.slice(0, 19) + s.slice(23))
    expect(Date.parse(short)).toBe(Math.floor(ms / 1000) * 1000)
  }
})

// 0.1.2 log-tz at the source: a stamp is made in the system zone as it stands at that stamp
// (Deps.zone, read again each time), not the zone the engine read at load; the engine's own
// zone only when none is known. Seen in practice: /etc/localtime moved from a UTC+2 zone to a
// UTC+1 zone under running sessions, and the mod went on stamping +02:00.
test('isoLocal in a named zone: the offset of each instant across a DST change, whatever the engine zone', () => {
  const at = (z: string, ms: number) => isoLocal(ms, true, z)
  expect(at('CET', Date.UTC(2026, 9, 25, 0, 30, 0, 250))).toBe('2026-10-25T02:30:00.250+02:00')
  expect(at('CET', Date.UTC(2026, 9, 25, 1, 30, 0, 0))).toBe('2026-10-25T02:30:00.000+01:00')
  expect(at('EET', Date.UTC(2026, 9, 30, 10, 49, 12, 7))).toBe('2026-10-30T12:49:12.007+02:00')
  expect(at('CET', Date.UTC(2026, 9, 30, 10, 49, 12, 7))).toBe('2026-10-30T11:49:12.007+01:00')
  expect(at('America/New_York', Date.UTC(2026, 2, 8, 6, 59, 59, 0))).toBe('2026-03-08T01:59:59.000-05:00')
  expect(at('America/New_York', Date.UTC(2026, 2, 8, 7, 0, 0, 0))).toBe('2026-03-08T03:00:00.000-04:00')
  expect(at('Asia/Kolkata', Date.UTC(2026, 0, 1, 0, 0, 0, 999))).toBe('2026-01-01T05:30:00.999+05:30')
  expect(at('UTC', Date.UTC(2026, 11, 31, 23, 59, 59, 1))).toBe('2026-12-31T23:59:59.001+00:00')
  expect(isoLocal(Date.UTC(2026, 9, 25, 0, 30, 0, 250), false, 'CET')).toBe('2026-10-25T02:30:00+02:00')
  // A zone the engine does not know falls back to the engine's own.
  const ms = Date.UTC(2026, 9, 30, 10, 0, 0, 0)
  expect(isoLocal(ms, true, 'Nowhere/Atlantis')).toBe(isoLocal(ms))
})

test('zoneOfPath: the IANA name where /etc/localtime leads, only a zone the engine knows', () => {
  expect(zoneOfPath('/private/var/db/timezone/tz/2026a.1.0/zoneinfo/Etc/GMT-1')).toBe('Etc/GMT-1')
  expect(zoneOfPath('/usr/share/zoneinfo/America/Argentina/Buenos_Aires')).toBe('America/Argentina/Buenos_Aires')
  expect(zoneOfPath('/usr/share/zoneinfo/posix/Asia/Kolkata')).toBe('Asia/Kolkata')
  expect(zoneOfPath('/usr/share/zoneinfo/UTC')).toBe('UTC')
  // macOS: /var/db/timezone/zoneinfo may lead to the shipped copy instead of a downloaded tz tree.
  expect(zoneOfPath('/usr/share/zoneinfo.default/Etc/GMT-1')).toBe('Etc/GMT-1')
  expect(zoneOfPath('/usr/share/zoneinfo.default/posix/America/New_York')).toBe('America/New_York')
  expect(zoneOfPath('/usr/share/zoneinfo/Nowhere/Atlantis')).toBeUndefined()
  expect(zoneOfPath('/etc/localtime')).toBeUndefined()
  expect(zoneOfPath('/usr/share/zoneinfo/../../etc/passwd')).toBeUndefined()
  expect(zoneOfPath(undefined)).toBeUndefined()
})

test('stamp: each stamp reads the system zone again; a zone switch under a running load shows at the next stamp', async () => {
  const zones: (string | undefined)[] = ['EET', 'CET', undefined]
  const d = { zone: async () => zones.shift() } as unknown as Deps
  const ms = Date.UTC(2026, 9, 30, 11, 21, 6, 0)
  expect(await stamp(d, ms, false)).toBe('2026-10-30T13:21:06+02:00')
  expect(await stamp(d, ms, false)).toBe('2026-10-30T12:21:06+01:00')
  expect(await stamp(d, ms, false)).toBe(isoLocal(ms, false))
  const failing = { zone: async () => { throw new Error('no fs') } } as unknown as Deps
  expect(await stamp(failing, ms)).toBe(isoLocal(ms))
  expect(await stamp({} as unknown as Deps, ms)).toBe(isoLocal(ms))
})

test('makeRow: ts is stamped in the system zone; the row fields are the state at now, not after the zone lookup', async () => {
  const state = { turnSeq: 7, ccVersion: '9.9.9', ident: { pid: 4242 } }
  const ms = Date.UTC(2026, 9, 30, 11, 21, 6, 5)
  const d = {
    state,
    now: async () => ms,
    // A turn starting while the lookup's file check runs: the row keeps the turn it was made in.
    // A half-hour zone no dev or CI machine of this project runs in, so a ts made in the
    // engine's own zone (isoLocal(now)) cannot pass by chance.
    zone: async () => { state.turnSeq = 8; return 'Asia/Kolkata' },
  } as unknown as Deps
  const row = await makeRow(d, 'sid-1', 'probe', { k: 1 })
  expect(row['ts']).toBe('2026-10-30T16:51:06.005+05:30')
  expect(row['ts']).not.toBe(isoLocal(ms))
  expect(row['turn_seq']).toBe(7)
  expect(row['cc_version']).toBe('9.9.9')
  expect(row['pid']).toBe(4242)
  expect(row['k']).toBe(1)
})
