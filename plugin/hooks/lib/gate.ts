// The one way an automatic submit goes out (a continue, a pause's resume, the away digest's turn):
// it is claimed first (helper `continue-claim`: a file made exclusively, so two loads or two
// processes never send the same one, nor pass the hour's cap or the day's resumes together), then
// `submitAuto` asks the gate and submits with nothing awaited in between.
import type { Deps, LoadState } from './deps'
import { submitPending, submitSettled, userFirst } from './deps'
import type { ContinueClaim } from './helper'
import { continueClaim, continueVoid } from './helper'
import { isBusy } from './idle'

export const HOUR_MS = 3600000

/**
 * What a continue follows, for its text and its row: a planned compaction no nudge drove
 * (`planned`), a pause (`pause`), a handoff turn with no compaction after it (`handoff`), or a
 * restart (`restart`). Undefined: a nudged turn's compaction.
 */
export type ContAfter = 'planned' | 'pause' | 'handoff' | 'restart'

/** The conversation and the person's last act when an automatic submit became due. */
export type Since = { session: number; person: number }

/** One automatic submit, from the moment it is due until it is sent or dropped. */
export type Auto = Since & {
  sid: string
  /** Its name in the claims: the compaction, pause or handoff turn it follows. */
  key: string
  after: ContAfter | undefined
  /** A pause's resume: it waits for a background turn's end, where any other submit gives way to it. */
  resume?: true
  /** Due inside the compaction it follows (boundary.ts): the plugin's own busy mark is this one's. */
  inline?: true
}

export function sinceNow(s: LoadState): Since {
  return { session: s.auto.session, person: s.auto.person }
}

/** `later`: ask again in a minute. `stop`: never (another conversation, a person, or a turn that took over). */
export type Verdict = 'go' | 'later' | 'stop'

/** The gate, on what this load knows; synchronous, so nothing can change between its answer and the submit. */
export function gate(d: Deps, a: Auto, draft: string | undefined): Verdict {
  const s = d.state
  if (a.session !== s.auto.session || a.person !== s.auto.person) return 'stop'
  if (!sends(d) || (s.halt.active && !a.resume)) return 'stop'
  if (userFirst(s)) return a.resume ? 'later' : 'stop'
  if (!a.inline && (isBusy(s) || s.timer !== undefined || s.ownCompact !== undefined || s.restart !== undefined)) return 'later'
  if (s.nativeCompacting > 0) return 'later'
  // A question or permission dialog of the session or of an agent of it, or text in the prompt box
  // (unreadable: taken for text).
  if (s.askOpen > 0 || s.auto.dialogs.size > 0 || draft === undefined || draft.trim() !== '') return 'later'
  return 'go'
}

/** Automatic submits are on at all: not with `triggers` off, `max_auto_continues_per_hour` 0 or in a headless load. */
export function sends(d: Deps): boolean {
  return d.cfg.triggers && d.cfg.max_auto_continues_per_hour > 0 && !d.state.headless
}

/** The gate with what only the engine can say: the session's id now, and the prompt box. */
export async function ask(d: Deps, a: Auto): Promise<Verdict> {
  let sid: string
  try {
    sid = await d.sessionId()
  } catch {
    return 'later'
  }
  const draft = await d.promptDraft()
  return sid === a.sid ? gate(d, a, draft) : 'stop'
}

/** The claim of `a`, counted against the hour since the person last cleared it, and as a resume against the day. */
export async function claimAuto(d: Deps, a: Auto): Promise<ContinueClaim> {
  const since = await d.storeGet(sinceKey(a.sid))
  return continueClaim(d, a.sid, {
    key: a.key, owner: d.state.loadId, max: d.cfg.max_auto_continues_per_hour, since: typeof since === 'number' ? since : 0,
    now: await d.now(), resume: a.resume === true,
  })
}

/** A person's message in a pause clears the hour's count: earlier claims count toward the day only. */
export const sinceKey = (sid: string): string => `cont_since:${sid}`

/**
 * Submits `text` when the gate says so at that moment. The claim is given back when nothing was
 * sent; one that Claude Code or a hook refused stays spent (`failed`), so a hook that refuses
 * every submit is not asked without end.
 */
export async function submitAuto(d: Deps, a: Auto, text: string): Promise<Exclude<Verdict, 'go'> | 'submitted' | 'failed'> {
  const s = d.state
  let v = await ask(d, a)
  // Between here and the submit nothing is awaited but this function's own answer, so the gate is
  // asked once more, on this load's state alone, in the same step as the submit.
  if (v === 'go') v = gate(d, a, '')
  if (v === 'go') {
    submitPending(s, text, true)
    s.auto.submitting = a
    let ok = true
    try {
      await d.submit(text)
    } catch {
      ok = false
    }
    s.auto.submitting = undefined
    if (ok) return 'submitted'
    submitSettled(s)
    // Our own prompt.submit hook refused it (`refuseOwnSubmit`): a person or a turn came first.
    v = gate(d, a, '')
    if (v === 'go') return 'failed'
  }
  await continueVoid(d, a.sid, a.key, s.loadId)
  return v
}
