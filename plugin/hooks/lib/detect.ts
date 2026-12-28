// Marker/sentinel detector, verdict table and the unanchored instruction-marker
// search. Literals come from the spec-literals block (spec.gen.ts) when it holds
// them for the run-time plugin name; otherwise (no block yet, or another name, as in tests) the
// grammar is the marker grammar with the run-time name.
import { SPEC } from './spec.gen'
import { isNoteTag, strip } from './normalize'
import { sha256 } from './normalize'

export type Verdict = 'native' | 'stale' | 'scope-leak' | 'unshaped' | 'ok-unclosed' | 'truncated' | 'ok-trailer' | 'ok'
export type Scope = 'main' | 'sub' | 'manual'

/** Reads one key of the spec-literals block, or undefined when the block or key is absent. */
export function specValue(key: string): unknown {
  return (SPEC as unknown as Record<string, unknown>)[key]
}

function specString(key: string): string | undefined {
  const v = specValue(key)
  return typeof v === 'string' && v !== '' ? v : undefined
}

function specStrings(key: string): string[] {
  const v = specValue(key)
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : []
}

function esc(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/**
 * The marker brackets, written as escapes: the source then holds no literal marker shape, so the
 * stale-name gate, which reads rendered text for `<open>X v1`, sees no name in code.
 */
export const OPEN = '\u27ea'
export const CLOSE = '\u27eb'

/** The summary marker line for a plugin name, nonce and scope. */
export function markerText(plugin: string, nonce: string, scope: Scope): string {
  return OPEN + plugin + ' v1 n=' + nonce + ' s=' + scope + CLOSE
}

/** The sentinel line. */
export function sentinelText(plugin: string, nonce: string): string {
  return OPEN + '/' + plugin + ' n=' + nonce + CLOSE
}

export type Grammar = {
  /** Anchored summary marker; group 1 nonce, group 2 scope. */
  marker: RegExp
  /**
   * Anchored summary marker whose `s=` field is missing or not a scope (MK-01); group
   * 1 nonce. Read only when `marker` matches no line of the window; the scope then comes from the caller.
   */
  scopeless: RegExp
  /** Anchored sentinel; group 1 nonce. */
  sentinel: RegExp
  /** Unanchored instruction marker source; group 1 nonce, group 2 scope. */
  instr: string
}

export function grammar(plugin: string): Grammar {
  const p = esc(plugin)
  // The spec block's regexes hold the brand they were built for; they apply only to that name.
  const forName = (key: string) => {
    const v = specString(key)
    return v !== undefined && (v.includes(plugin) || v.includes(p)) ? v : undefined
  }
  const marker = forName('marker_re') ?? '^' + OPEN + p + ' v1 n=([0-9a-f]{8}) s=(main|sub|manual)' + CLOSE + '$'
  const scopeless = forName('marker_scopeless_re') ?? '^' + OPEN + p + ' v1 n=([0-9a-f]{8})(?: s=[^\\x00-\\x20\\x7f]*)?' + CLOSE + '$'
  const sentinel = forName('sentinel_re') ?? '^' + OPEN + '/' + p + ' n=([0-9a-f]{8})' + CLOSE + '$'
  const instr = forName('instr_marker_re') ?? OPEN + p + ' v1 n=([0-9a-f]{8}) s=(main|sub)' + CLOSE
  return { marker: new RegExp(marker), scopeless: new RegExp(scopeless), sentinel: new RegExp(sentinel), instr }
}

/**
 * The main form's Resume-here heading literal: from the spec block (`sections_main`, the entry
 * after the title), else the literal until the block exists.
 */
function resumeHeading(): string {
  return specStrings('sections_main').find(h => h.startsWith('## Resume')) ?? '## Resume here'
}

export type DetectContext = {
  /** The dispatch this compaction belongs to, when known. */
  dispatchNonce?: string
  /** Proven scope of the compaction (mod path: always known). */
  scope?: 'main' | 'sub'
  /** Boundary `precomputed: true`. */
  precomputed?: boolean
  /** PostCompact with no preceding dispatch at all. */
  noDispatch?: boolean
  /** The compaction kept Claude Code's own form (`summary_form: native`): only whether there is text is read. */
  native?: boolean
}

export type Detection = {
  verdict: Verdict
  /** 1-based body line of the marker, or null. */
  marker_line: number | null
  /** 1 = last non-blank line, or null. */
  sentinel_from_end: number | null
  /** Where the sentinel the scan found sat: inside the summary, or moved in from after `</summary>`. */
  sentinel_place: 'inside' | 'after-close' | null
  nonce: string | null
  /** The marker's scope; for a marker without a valid `s=` field, the context's proven scope or null. */
  scope: Scope | null
  /** The marker found had no valid `s=` field (MK-01): `scope` is the context's, never the text's. */
  scope_missing: boolean
  normalized: string
  sha256: string
}

/** The marker/sentinel detector over one summary text. */
/** `extraTrailers`: installed-message trailers to cut besides the shipped list (fixtures only). */
export function detectSummary(raw: string, plugin: string, ctx: DetectContext = {}, extraTrailers: readonly string[] = []): Detection {
  const g = grammar(plugin)
  const { lines, body, movedSentinel } = strip(raw, [...specStrings('copy_trailers'), ...extraTrailers], g.sentinel)
  if (ctx.native === true) {
    return {
      verdict: body.trim() !== '' ? 'native' : 'unshaped', marker_line: null, sentinel_from_end: null, sentinel_place: null,
      nonce: null, scope: null, scope_missing: false, normalized: body, sha256: sha256(body),
    }
  }
  let markerLine: number | null = null
  let nonce: string | null = null
  let scope: Scope | null = null
  let scopeMissing = false
  const win = lines.slice(0, 5)
  for (let i = 0; i < win.length; i++) {
    const m = g.marker.exec(win[i] ?? '')
    if (m) {
      markerLine = i + 1
      nonce = m[1] ?? null
      scope = (m[2] as Scope | undefined) ?? null
      break
    }
  }
  // MK-01: the model left out or garbled the s= field. Read only when no line of the window holds a
  // whole marker, so a stray line without s= above the whole one never wins; the scope is the
  // proven one, if any.
  for (let i = 0; markerLine === null && i < win.length; i++) {
    const s = g.scopeless.exec(win[i] ?? '')
    if (s) {
      markerLine = i + 1
      nonce = s[1] ?? null
      scope = ctx.scope ?? null
      scopeMissing = true
    }
  }
  // The summary's own closing line (the marker's nonce) counts wherever it stands: Claude Code adds
  // lines after it, more of them with each version. Only without one is another sentinel looked
  // for, in the last 3 non-blank lines (reported, never a complete summary).
  const closedAt = nonce === null || markerLine === null ? null : closingLine(lines, nonce, markerLine, g.sentinel)
  let sentinelFromEnd: number | null = null
  let sentinelAt: number | null = null
  let k = 0
  for (let i = lines.length - 1; i >= 0 && (closedAt !== null || k < 3); i--) {
    const line = lines[i] ?? ''
    if (line.trim() === '') continue
    k++
    const m = closedAt === null ? g.sentinel.exec(line.trimEnd()) : null
    if (i === closedAt || (m && m[1] !== nonce)) {
      sentinelFromEnd = k
      sentinelAt = i
      break
    }
  }
  const verdict = judge()
  const place = sentinelAt === null ? null : sentinelAt === movedSentinel ? 'after-close' : 'inside'
  return {
    verdict,
    marker_line: markerLine,
    sentinel_from_end: sentinelFromEnd,
    sentinel_place: place,
    nonce,
    scope,
    scope_missing: scopeMissing,
    normalized: body,
    sha256: sha256(body),
  }

  function judge(): Verdict {
    if (ctx.precomputed) return 'stale'
    if (nonce !== null && ctx.noDispatch) return 'stale'
    if (nonce !== null && ctx.dispatchNonce !== undefined && nonce !== ctx.dispatchNonce) return 'stale'
    if (ctx.scope === 'sub' && (scope === 'main' || hasResumeHeading())) return 'scope-leak'
    if (ctx.scope === 'main' && scope === 'sub') return 'scope-leak'
    if (nonce === null) return 'unshaped'
    if (closedAt === null) return unclosed(lines, scope, g.sentinel) ? 'ok-unclosed' : 'truncated'
    if (sentinelFromEnd !== 1) return 'ok-trailer'
    return 'ok'
  }

  function hasResumeHeading(): boolean {
    const h = resumeHeading()
    return lines.some(l => l.startsWith(h))
  }
}

/**
 * What the after-step leaves in `pending/` in place of a summary that is not in the plugin's own form for
 * this compaction (`ours`): one JSON line of measured facts, no text of it (lib/copies.pm stub_scan reads
 * it; the keys' order counts).
 */
export function summaryStub(det: Detection, native: boolean): string {
  const facts: Record<string, string | number | boolean> = {
    v: 1, summary: 'not saved', sha256: det.sha256, chars: [...det.normalized].length, verdict: det.verdict,
  }
  if (native) facts.native = true
  if (det.normalized.trim() === '') facts.empty = true
  if (det.nonce !== null) facts.nonce = det.nonce
  if (det.scope !== null) facts.scope = det.scope
  if (det.scope_missing) facts.scope_missing = true
  if (det.marker_line !== null) facts.marker_line = det.marker_line
  if (det.sentinel_from_end !== null) facts.sentinel_from_end = det.sentinel_from_end
  if (det.sentinel_place !== null) facts.sentinel_place = det.sentinel_place
  return JSON.stringify(facts) + '\n'
}

const FENCE = /^[ \t]*(?:```|~~~)/

/**
 * The index of the summary's own closing line, or null: the last line after the marker in the
 * sentinel grammar with the marker's nonce that ends the body. What follows it is not judged, so
 * nothing Claude Code or the model adds there makes a complete summary read as cut. A copy of the
 * line quoted inside the body is not its end: a section heading of the spec follows it, or it is a
 * quote in a code fence that closes after it (quotedInFence). detect.pm `closing_line` and
 * tools/fixtures-gen read the same.
 */
export function closingLine(lines: readonly string[], nonce: string, markerLine: number, sentinel: RegExp): number | null {
  const heads = [...specStrings('sections_main'), ...specStrings('sections_subagent')]
  let fenceAfter = false
  for (let i = lines.length - 1; i >= markerLine; i--) {
    const line = lines[i] ?? ''
    if (heads.some(h => line.startsWith(h))) return null
    if (FENCE.test(line)) fenceAfter = true
    if (sentinel.exec(line.trimEnd())?.[1] !== nonce) continue
    const fences = lines.slice(markerLine, i).filter(l => FENCE.test(l)).length
    if (!fenceAfter || fences % 2 === 0 || !quotedInFence(lines, markerLine, i, heads)) return i
  }
  return null
}

/**
 * True when the closing line at `at`, in a code fence that closes after it, is only a quote: text of
 * the summary's own follows (past the fence's end; not a line Claude Code adds), or the sections
 * `unclosed_required` lists, for neither form, are complete before it. A heading in a fence is quoted
 * too and does not count; a fence opened before the first heading holds the whole summary, so its
 * headings do. Otherwise the model put its own closing line in a fence.
 */
function quotedInFence(lines: readonly string[], markerLine: number, at: number, heads: readonly string[]): boolean {
  const isHead = (l: string): boolean => heads.some(h => l.startsWith(h))
  const after = lines.slice(at + 1).filter(l => l.trim() !== '')
  const next = FENCE.test(after[0] ?? '') ? after[1] : after[0]
  if (next !== undefined && !engineLine(next)) return true
  const body = lines.slice(markerLine, at)
  const first = body.findIndex(isHead)
  if (first < 0) return true
  let fenced = false
  const own = body.slice(first).filter(l => {
    if (!FENCE.test(l)) return !fenced || !isHead(l)
    fenced = !fenced
    return false
  })
  return !sectionsComplete(own, 'main') && !sectionsComplete(own, 'sub')
}

/** A line Claude Code adds after a summary: a note's tag line or a listed trailer. */
function engineLine(line: string): boolean {
  return isNoteTag(line) || specStrings('copy_trailers').some(t => new RegExp(t).test(line))
}

/**
 * 0.1.3: true when no body line is in the sentinel grammar (any nonce) and the body holds every
 * section the spec's `unclosed_required` lists for the marker's scope (sub, else main), in that
 * order, with text of its own under the last, not a line Claude Code adds after a summary (or text
 * after a colon on its heading line, `## Next steps: 1. ...`): a
 * summary complete but for its closing line (3 of 77 saved summaries, each complete through Next
 * steps). detect.pm `unclosed` and tools/fixtures-gen read the same.
 */
export function unclosed(lines: readonly string[], scope: Scope | null, sentinel: RegExp): boolean {
  return !lines.some(l => sentinel.test(l.trimEnd())) && sectionsComplete(lines, scope)
}

/** The sections part of `unclosed`: every required one there, in order, with text of its own under the last. */
function sectionsComplete(lines: readonly string[], scope: Scope | null): boolean {
  const req = specValue('unclosed_required') as Record<string, unknown> | undefined
  const heads = req !== undefined && req !== null && typeof req === 'object' ? req[scope === 'sub' ? 'sub' : 'main'] : undefined
  if (!Array.isArray(heads) || heads.length === 0) return false
  let j = 0
  for (const h of heads) {
    if (typeof h !== 'string') return false
    while (j < lines.length && !(lines[j] ?? '').startsWith(h)) j++
    if (j >= lines.length) return false
    j++
  }
  if (/:\s*\S/.test((lines[j - 1] ?? '').slice((heads[heads.length - 1] as string).length))) return true
  const first = lines.slice(j).find(l => l.trim() !== '')
  return first !== undefined && !engineLine(first)
}

/** A verdict readers treat as ok. */
export function isOk(v: Verdict): boolean {
  return v === 'ok' || v === 'ok-trailer' || v === 'ok-unclosed'
}

/** A verdict nothing warns or pauses on: an ok one, or `native` (Claude Code's own form, not read). The spec's `healthy_verdicts`. */
export function isHealthy(v: Verdict): boolean {
  return v === 'native' || isOk(v)
}

export type InstrMarker = { nonce: string; scope: 'main' | 'sub' }

/**
 * The last unanchored marker in instruction text. Whether it is "ours for this
 * dispatch" depends on a dispatch record, which the caller checks.
 */
export function lastInstrMarker(text: string | undefined, plugin: string): InstrMarker | undefined {
  if (!text) return undefined
  const re = new RegExp(grammar(plugin).instr, 'g')
  let last: InstrMarker | undefined
  for (let m = re.exec(text); m !== null; m = re.exec(text)) {
    if (m[1] && (m[2] === 'main' || m[2] === 'sub')) last = { nonce: m[1], scope: m[2] }
    if (m[0] === '') re.lastIndex++
  }
  return last
}
