// The one way an automatic submit goes out (a continue, a pause's resume, the away digest's turn;
// a handoff turn asks the same last questions, handoff-turn.ts): the session's record (record.ts)
// gives it a place in the hour (`reserve`), and right before the submit allows exactly this
// operation (`authorise`) or refuses it: a person acted, in any process, has something open in one, or
// used another one last. Then this load looks once more at
// what only it can see (its session, the prompt box, dialogs, a running turn) and submits with
// nothing awaited in between. A message that reaches another process between the record's yes and
// the submit cannot stop it, nor can anything done while Claude Code itself keeps the prompt: a
// menu no plugin is told of (`/config`) holds it until it closes. From the record's yes on the
// operation counts as sent, and once Claude Code has it, it is never sent again while that process
// lives, whatever became of the answer: Claude Code may still hold it.
import type { Deps, LoadState } from './deps'
import { submitPending, submitSettled, userFirst } from './deps'
import { isBusy } from './idle'
import type { Kind } from './record'
import { passive, sends, step } from './record'

/**
 * What a continue follows, for its text and its row: a planned compaction no nudge drove
 * (`planned`), a pause (`pause`), a handoff turn or a nudged one with no compaction after it
 * (`handoff`), a nudged turn that Claude Code itself compacted the session in (`native`), or a
 * restart (`restart`). Undefined: a nudged turn's compaction.
 */
export type ContAfter = 'planned' | 'pause' | 'handoff' | 'restart' | 'native'

/** The conversation and the person's last act in this load when an automatic submit became due. */
export type Since = { session: number; person: number }

/** One automatic submit, from the moment it is due until it is sent or dropped. */
export type Auto = Since & {
  sid: string
  /** Its name in the record, in its row and at the end of its text: the compaction, pause or handoff turn it follows. */
  key: string
  kind: Kind
  after: ContAfter | undefined
  /** Read from the record: the generation it had there (it is over when a person's act comes between). */
  gen?: number
  /** Due inside the compaction it follows (boundary.ts): the plugin's own busy mark is this one's. */
  inline?: true
}

export function sinceNow(s: LoadState): Since {
  return { session: s.auto.session, person: s.auto.person }
}

/** The session and the person are where they were (`Since`), as this load knows. */
export function still(s: LoadState, a: Since): boolean {
  return a.session === s.auto.session && a.person === s.auto.person
}

/** `later`: ask again in a minute. `stop`: never (another conversation, a person, or a turn that took over). */
export type Verdict = 'go' | 'later' | 'stop'

/** The person is leaving the conversation; a question or permission dialog of the session or of an agent of it is open (what an earlier load knew of them is not read yet: taken for open), or text is in the prompt box (unreadable: taken for text). */
export function personAtWork(s: LoadState, draft: string | undefined): boolean {
  return s.auto.leaving !== undefined || !s.auto.ready || s.askOpen > 0 || s.auto.dialogs.size > 0 || draft === undefined || draft.trim() !== ''
}

/** The gate, on what this load knows; synchronous, so nothing can change between its answer and the submit. */
export function gate(d: Deps, a: Auto, draft: string | undefined): Verdict {
  const s = d.state
  const resume = a.kind === 'resume'
  if (!still(s, a) || !sends(d) || passive(s) || (s.halt.active && !resume)) return 'stop'
  if (s.auto.telling > 0) return 'later'
  // A pause's resume waits for a background turn's end, where any other submit gives way to it.
  if (userFirst(s)) return resume ? 'later' : 'stop'
  if (!a.inline && (isBusy(s) || s.timer !== undefined || s.ownCompact !== undefined || s.restart !== undefined)) return 'later'
  if (s.nativeCompacting > 0) return 'later'
  return personAtWork(s, draft) ? 'later' : 'go'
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

/**
 * A prompt of the plugin's own was given to Claude Code: `took` says whether it went in, undefined when the
 * call ended in an error and nobody knows. Read once it went in: the hour and the day count from no
 * earlier than that, though a menu held it or the computer slept.
 */
export async function tellSent(d: Deps, sid: string, id: string, took: boolean | undefined, over = false): Promise<void> {
  const at = Math.round(await d.now().catch(() => d.state.auto.rec.sends.find(x => x.id === id)?.at ?? 0))
  await step(d, sid, 'sent', () => ({ id, at, ...(took === undefined ? { unsure: 1 } : took ? {} : { refused: 1, drop: over ? 1 : 0 }) }))
}

/** The generation `a` belongs to: its own once the record holds it, else the one of this load's work now (`genNow`). */
function genOf(s: LoadState, a: Auto): number {
  if (a.gen !== undefined) return a.gen
  const op = s.auto.rec.op
  return op?.id === a.key ? op.gen : genNow(s, a)
}

/** The generation of this load's work, for a step that is made after others: none (-1) once a person acted here since `a` was due. */
export function genNow(s: LoadState, a: Since): number {
  return still(s, a) ? s.auto.gen : -1
}

/** A place in the hour for `a`, or why there is none (autorec.pm `reserve`). */
export type Place = { token: string } | 'later' | 'stop' | 'taken' | 'cap' | 'paused' | 'spent'

export async function reserve(d: Deps, a: Auto): Promise<Place> {
  const s = d.state
  // A person's act that is on its way to the record goes first (record.ts `step`).
  const r = await step(d, a.sid, 'reserve', () => ({ id: a.key, kind: a.kind, after: a.after ?? null, gen: genOf(s, a) }))
  if (r === undefined || r.r === 'open') return 'later'
  if (r.r === 'ok' && r.token !== undefined) return { token: r.token }
  if (r.r === 'taken' || r.r === 'cap' || r.r === 'paused' || r.r === 'spent') return r.r
  return 'stop'
}

/**
 * Gives the place of `a` back, which was never given to Claude Code: it waits again, or (`drop`) is over. When
 * the session ended here meanwhile, its end says what is over: at `other` the next process goes on with it.
 */
export async function release(d: Deps, a: { sid: string; key: string; session?: number }, token: string, drop: boolean): Promise<void> {
  const over = drop && a.session === d.state.auto.session
  await step(d, a.sid, 'unsent', () => ({ id: a.key, token, drop: over ? 1 : 0 }))
}

/**
 * Submits `text` when the record allows it and the gate says so at that moment. `failed`: Claude Code
 * or a hook refused it, which counts as sent, so a hook that refuses every submit is not asked without
 * end; or the call ended in an error, and Claude Code may have it all the same.
 */
export async function submitAuto(d: Deps, a: Auto, token: string, text: string): Promise<Exclude<Verdict, 'go'> | 'submitted' | 'failed'> {
  const s = d.state
  let v = await ask(d, a)
  if (v === 'go') {
    const r = await step(d, a.sid, 'authorise', () => ({ id: a.key, kind: a.kind, gen: genOf(s, a), token }))
    if (r?.r !== 'ok') v = r === undefined || r.r === 'open' ? 'later' : 'stop'
  }
  if (v === 'go') v = await ask(d, a)
  // Between here and the submit nothing is awaited but `ask`'s own answer, so the gate is asked
  // once more, on this load's state alone, in the same step as the submit.
  if (v === 'go') v = gate(d, a, '')
  if (v !== 'go') {
    await release(d, a, token, v === 'stop')
    return v
  }
  s.auto.handed.add(a.key)
  submitPending(s, text, true)
  s.auto.submitting = a
  let took: boolean | undefined
  try {
    took = await d.submit(text)
  } catch {
    // Nobody knows.
  }
  s.auto.submitting = undefined
  if (took !== true) submitSettled(s)
  // A refusal is over when a person or a turn came first; else one more try follows it.
  const over = took === false && gate(d, a, '') === 'stop'
  await tellSent(d, a.sid, a.key, took, over)
  return over ? 'stop' : took === true ? 'submitted' : 'failed'
}
