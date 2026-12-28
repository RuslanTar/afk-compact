// The one way an automatic submit goes out (a continue, a pause's resume, the away digest's turn;
// a handoff turn asks the same last questions, handoff-turn.ts): the session's record (record.ts)
// gives it a place in the hour (`reserve`), and right before the submit allows exactly this
// operation (`authorise`) or refuses it: a person acted, in any load, another load holds the
// session's work, or a later try of the same operation took over. Then this load looks once more at
// what only it can see (its session, the prompt box, dialogs, a running turn) and submits with
// nothing awaited in between. A message that reaches another process between the record's yes and
// the submit cannot stop it, nor can anything done while Claude Code itself keeps the prompt: a
// menu no plugin is told of (`/config`) holds it until it closes.
import type { Deps, LoadState } from './deps'
import { submitPending, submitSettled, userFirst } from './deps'
import { isBusy } from './idle'
import type { Kind } from './record'
import { sends, step } from './record'

/**
 * What a continue follows, for its text and its row: a planned compaction no nudge drove
 * (`planned`), a pause (`pause`), a handoff turn with no compaction after it (`handoff`), or a
 * restart (`restart`). Undefined: a nudged turn's compaction.
 */
export type ContAfter = 'planned' | 'pause' | 'handoff' | 'restart'

/** The conversation and the person's last act in this load when an automatic submit became due. */
export type Since = { session: number; person: number }

/** One automatic submit, from the moment it is due until it is sent or dropped. */
export type Auto = Since & {
  sid: string
  /** Its name in the record, in its row and at the end of its text: the compaction, pause or handoff turn it follows. */
  key: string
  kind: Kind
  after: ContAfter | undefined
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
  if (!still(s, a) || !sends(d) || (s.halt.active && !resume)) return 'stop'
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

/** The generation `a` belongs to: its own once the record holds it, else the one of this load's work now. */
function genOf(s: LoadState, a: Auto): number {
  const op = s.auto.rec.op
  return op?.id === a.key ? op.gen : s.auto.gen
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

/** Gives the place of `a` back: it waits again, or (`drop`) is over. */
export async function release(d: Deps, a: Auto, token: string, drop: boolean): Promise<void> {
  await step(d, a.sid, 'unsent', () => ({ id: a.key, token, drop: drop ? 1 : 0 }))
}

/**
 * Submits `text` when the record allows it and the gate says so at
 * that moment. One that Claude Code or a hook refused counts as sent (`failed`), so a hook that
 * refuses every submit is not asked without end.
 */
export async function submitAuto(d: Deps, a: Auto, token: string, text: string): Promise<Exclude<Verdict, 'go'> | 'submitted' | 'failed'> {
  const s = d.state
  let v = await ask(d, a)
  if (v === 'go') {
    const r = await step(d, a.sid, 'authorise', () => ({ id: a.key, kind: a.kind, gen: genOf(s, a), token }))
    if (r?.r !== 'ok') v = r === undefined || r.r === 'open' ? 'later' : 'stop'
  }
  if (v === 'go') {
    v = await ask(d, a)
    // Between here and the submit nothing is awaited but `ask`'s own answer, so the gate is asked
    // once more, on this load's state alone, in the same step as the submit.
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
      // Read once it went in: the hour and the day count from no earlier than that, though a menu
      // held it or the computer slept.
      const at = await d.now().catch(() => s.auto.rec.op?.at ?? 0)
      s.auto.submitting = undefined
      if (!ok) {
        submitSettled(s)
        // Refused: over when a person or a turn came first, else it counts.
        v = gate(d, a, '')
      }
      if (ok || v === 'go') {
        await told(d, { sid: a.sid, id: a.key, token, at, failed: ok ? 0 : 1 })
        return ok ? 'submitted' : 'failed'
      }
    }
  }
  await release(d, a, token, v === 'stop')
  return v
}

/** What went out and when. Until the record has it, it counts there as on its way; the timer tells it again. */
export type Sending = { sid: string; id: string; token: string; at: number; failed: number }

async function told(d: Deps, x: Sending): Promise<void> {
  const { sid, ...args } = x
  if ((await step(d, sid, 'sent', () => args)) === undefined) d.state.auto.unsettled.push(x)
}

/** Tells the record what it does not know yet of this load's submits. */
export async function settleSent(d: Deps): Promise<void> {
  for (const x of d.state.auto.unsettled.splice(0)) await told(d, x)
}
