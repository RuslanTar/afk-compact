// The work lane's state after an idle compaction (away digest phase 1). The model sets the to-do and done items and the
// lane's Status when it writes the summary; after an idle compaction the plugin reads that Status
// and re-checks it with code only where the text is unsure or contradicts what code measures:
// - `working`: a step can start, or a job runs whose result the work acts on: today's `[idle]`;
// - `finished`: every listed step done, nothing runs: the turn shows the digest, starts nothing;
// - `hard-blocked`: all that is left waits on the user and nothing runs (nothing can start);
// - `soft-blocked`: all that is left waits on the user and something still runs.
// Both blocked states act like `finished` (the digest), but the lane is not done. Under
// `idle_digest: off` they start nothing too, but every text asks for
// one line on the lane state with its Basis in place of the digest. A result that
// unblocks a step makes the lane `working` again (the `[idle-done]` text says so), and work the
// model starts after the block went out supersedes the summary's Status for the rest of the idle
// episode. Anything code cannot read falls back to `working`, today's
// behaviour; code never turns a summary toward a stop its own words do not ask for.
import type { Deps } from './deps'

export type Lane = 'working' | 'finished' | 'hard-blocked' | 'soft-blocked'

export const LANES: readonly Lane[] = ['working', 'finished', 'hard-blocked', 'soft-blocked']

/** The summary form's Status words before the lane states (read only; never written now). */
export const LEGACY_STATUS: readonly string[] = ['active', 'blocked', 'waiting-owner', 'waiting-job', 'done']

/** What code reads from the summary text: the model's own words, parsed, no text kept. */
export type LaneFacts = {
  /** The Status word (a lane word, a legacy word), or null when there is no Status line. */
  status: string | null
  /** Next steps marked `· todo`, marked `· done`, and listed with neither mark (an item's last mark counts). */
  todo: number
  done: number
  unmarked: number
  /**
   * Of the steps marked todo, those that can run: marked `waits: none` and held by no form of the
   * template (`readLane`), or with no wait mark and a text that names no gate, ask, pending answer or wait, and no job trigger leads.
   */
  free: number
  /**
   * Of the steps marked todo, those held on a job: a running job's result leads them as their
   * trigger (`On the timer notification, reply …`, `when CI finishes, report …`; digest
   * rule (a)), with no user-wins word, or a `waits: job` mark says so. Such a step runs
   * once that result is in (-06).
   */
  onJob: number
  /** Of the steps marked todo, those held on the user: a `waits: you` mark, a gate, an ask, a pending answer, a needed approval or any wait (release-0.1.1b's reading). */
  onUser: number
  /** Next steps says `see handoff`: the steps are in a handoff file, so code cannot count them all. */
  elsewhere: boolean
  /**
   * The summary has a Next steps section (`## Next steps: none` included). A summary cut near its
   * size cap can lose it, so a finished Status without one is not believed.
   */
  listed: boolean
  /** `Step 1:` is `none`, `proposed`, a step to run, or there is no Step 1 line. */
  step1: 'none' | 'proposed' | 'set' | 'missing'
  /**
   * The `Gate:` line holds nothing of Step 1 (`gateOf`; and Step 1 names no ask, wait or job trigger), holds nothing while
   * Step 1 is held on a job (`job`: it runs once the job's result is in), names a blocker, or is missing.
   */
  gate: 'none' | 'job' | 'set' | 'missing'
  /** Acuity `unstable` or a `MID-STEP` checkpoint: a step is half done. */
  unstable: boolean
}

/**
 * The state code settled on, how (the summary's Status, or the code re-check), and a plain reason.
 * `byResult`: working only because the job's result that came with this turn unblocks a step held
 * on that job (digest rule (a)); that turn's end reads the lane again (rule (b)).
 */
export type LaneResult = { lane: Lane; source: 'status' | 'recheck'; why: string; byResult?: true }

/** What code measured at the time of the check. */
export type LaneMeasured = {
  /** Units of this session still running: agents, and the background tasks the measure lists (`runningUnits`). */
  running: number
  /** The compaction began mid-turn: its last step is unverified. */
  midturn: boolean
  /** The summary is not in the handoff form. */
  nonok: boolean
  /** The re-measure names an Active driver (a loop skill this session runs). */
  driver: boolean
  /** The model started work (an agent, a workflow, a background shell) after a turn got the idle block. */
  superseded?: boolean
  /**
   * A job's result came with this turn's prompt (a notification that reported a task ended): a
   * step held on a job can run in this turn (digest rule (a)).
   */
  result?: boolean
}

const STATUS_RE = /^\s*Status:\s*([a-z][a-z-]*)/m
const ACUITY_UNSTABLE = /(?:^|· )Acuity: unstable\b/m
const MID_STEP = /checkpoint: MID-STEP\b/
const STEP1_RE = /^\s*Step 1:[ \t]*(.*)$/m
const GATE_RE = /^\s*Gate:[ \t]*([^·\n]*)/m
const ITEM_RE = /^\s*\d{1,4}\.\s/
/**
 * A step mark: `· todo` or `· done` that ends the item's own words (the line end, a `;`, `,`, `.`
 * or `)`, or the next item of a one-line section), so `· done when green` is not one. Since 0.1.5
 * (on 0.1.4 a summary wrote `— done`, so its Basis read 0 of 3 done): the other common
 * marks read too, after `—`, `–`, `•`, `:`, `(` or a spaced `-` or `--`, in any case, and a mark
 * may take a note in brackets (`— done (commit 1a2b3c)`). `stepMark` says which one counts.
 * A wait mark (`WAITS_SRC`) reads after the same separators (`MARK_SEP`).
 */
const MARK_SEP = '·|•|—|–|:|\\(|\\s--?'
const MARK_SRC = `(${MARK_SEP})\\s*(todo|done)(?=\\s*$|\\s*[;,.()]|\\s+\\d+\\.\\s)`
/**
 * A wait mark: `· waits: job` (the step needs a running job's result first), `· waits: you` (it
 * needs the user) or `· waits: none` (it can run, whatever is listed before it), which the
 * summary's model writes on a todo step before its `· todo` (read after it too). Code reads the
 * hold from the mark, not the wording. A
 * dash may stand for the `·` (`— waits: you · todo`: 8 of 20 probe summaries wrote one so), and
 * so may any separator a step mark takes (`MARK_SEP`: `- waits: you - todo` and `• waits: you •
 * todo` hold the step as `· waits: you · todo` does). Unlike a step mark, a wait mark inside
 * brackets counts too (`· todo (after review · waits: you)`). The form's own placeholder copied as
 * it stands (`waits: job|you|none`) is no mark: it names none of them.
 */
const WAITS_SRC = `(?:${MARK_SEP})\\s*waits:\\s*(job|you|none)\\b(?!\\s*[|/])`
/** An explicit gate in the summary form's own words (`gated …: ask user: …`): for the idle lane a `waits: job` mark does not lift it. */
const GATED_RE = /\b(?:gated|ask user)\b/i
/**
 * A step that cannot run now, as release-0.1.1b reads it (its own `HELD_RE`, unchanged): it is
 * gated, asks the user, holds a pending answer, waits on something (`waits for`, `waiting on`,
 * `awaiting`, `blocked on`/`by`) or needs an approval or the user. A wait on CI or a reviewer counts
 * too: under a blocked Status the model's word leads, and code moves a stop
 * toward work only on a step that names no wait at all. Such a step is held on the user, whatever
 * else it says (`holdOf`): a wait on a job (`Wait for the timer notification, then reply`) too.
 */
const HELD_RE = /\b(?:gated|ask user|pending answer|wait(?:s|ing)? (?:on|for)|await(?:s|ing)?|blocked (?:on|by)|needs? (?:an? )?(?:approval|the user|user|owner|you|your))\b/i
/**
 * One word between a trigger and what it names: never a possessive (`the reviewer's result` is
 * not a job's) nor `of`, `from`, `by` or `for` (`approval of the run` is not the run).
 */
const WORD = "(?:(?!(?:of|from|by|for)\\s)[\\w.#/\"`-]+\\s+)"
/**
 * A running job as a step names it: `B-n` is the summary form's id of a background job; a test
 * run (`the tests`, `the suite`) is one too.
 */
const JOB = '(?:jobs?|builds?|CI|pipelines?|timers?|agents?|subagents?|workflows?|shells?|runs?|tasks?|tests?|suites?|B-\\d+)'
/** What a job gives back. */
const RESULT = '(?:results?|outputs?|completion|returns?|notifications?)'
/**
 * A job's result as a step names it: a notification (only a job's opens a turn), or a result,
 * output, completion or return that names its job (`the build result`, `the agent's output`,
 * `the agent's return`, `the result of the run`); a bare `the results` or `completion` names none.
 */
const JOB_RESULT = `(?:notifications?|${JOB}(?:'s)?\\s+${RESULT}|(?:results?|outputs?|completion|returns?)\\s+(?:of|from)\\s+(?:(?:the|that|this|its)\\s+)?${WORD}?${JOB})`
/** A job that ends or a result that comes in. */
const FINISH =
  '(?:finish(?:es|ed)?|ends?|ended|completes?|completed|arrives?|arrived|returns?|returned|comes? (?:in|back)|reports? back|reported back|' +
  'fires?|fired|exits?|exited|pass(?:es|ed)?|fail(?:s|ed)?|succeed(?:s|ed)?|is (?:done|in|back|green|red|over)|are (?:done|in|back|green|red|over))'
/** The start of the step (after its number; `then` may lead): only a trigger there holds the step. */
const LEAD = '^(?:\\d+\\.\\s+)?(?:then,?\\s+)?'
/**
 * A step whose trigger is a running job's result, leading the step (digest
 * rule (a)):
 * - `On the timer notification, reply …`, `after the agent result, merge …`, `upon the agent's
 *   return`: on, upon or after, then a job's result (`JOB_RESULT`);
 * - `After the run, commit …`, `upon CI, …`: upon or after, then a job alone (an article or a
 *   `B-n` id may come first) and a `,`, `;` or `:`;
 * - `when CI finishes, report …`, `after the build ends`, `once the result arrives`: when, after,
 *   once or as soon as, then a job or a result, then its end (`FINISH`).
 * A step that only mentions a job or a result (`fix the build script`, `log a message when the
 * build is done`, `On completion, commit`, `After fixing the build, commit`), or names its trigger
 * later (`reply once the timer fires`), reads as on release-0.1.1b: free work.
 */
const JOB_RE = new RegExp(
  `${LEAD}(?:on|upon|after)\\s+${WORD}{0,4}?${JOB_RESULT}\\b` +
  `|${LEAD}(?:upon|after)\\s+(?:(?:the|that|this|its)\\s+)?(?:B-\\d+\\s+)?${JOB}\\s*[,;:]` +
  `|${LEAD}(?:when|after|once|as soon as)\\s+${WORD}{0,4}?(?:${JOB}(?:'s)?\\s+)?(?:${JOB}|${RESULT})\\s+${WORD}{0,2}?${FINISH}\\b`,
  'i')
/** A person by a pronoun (`I`, `my`, `we`, `you`, `his`, `she`, `their`, `someone`, `whoever`). */
const PRONOUN =
  '(?:I|me|my|mine|myself|we|us|our|ours|you|your|yours|he|him|his|she|her|hers|they|them|their|theirs|' +
  'someone|somebody|anyone|anybody|everyone|everybody|nobody|who|whom|whoever)'
/**
 * A person by a noun: the user, the owner, a human, or a role or group (a reviewer, approver,
 * maintainer, the team, a colleague, the client, a customer, a vendor, a stakeholder, a manager, a
 * designer, an engineer, a developer, the lead, QA, the PM or PO, the CTO or CEO, SRE, ops, on-call,
 * the CAB, legal, an operator, an admin).
 */
const PERSON =
  '(?:users?|owners?|humans?|people|persons?|reviewers?|approvers?|maintainers?|teams?|teammates?|colleagues?|clients?|customers?|' +
  'vendors?|stakeholders?|managers?|designers?|engineers?|developers?|leads?|QA|PMs?|POs?|CTO|CEO|SREs?|ops|on-call|CAB|legal|operators?|admins?)'
/**
 * A person's say on the work, in any form: an approval, an acceptance, a permission, an
 * authorization, an allowance, a go-ahead, a go/no-go, a green light, a say-so or the final say, a
 * thumbs-up, a nod, a blessing, an ack, a vote, a verdict, consent, a clearance, a sign-off, an
 * LGTM, an OK, a yes, a confirmation, a review, feedback, an answer, a reply, a response, input,
 * instructions, direction, guidance, a decision, a choice, a question, an ask, a request, an
 * agreement, a check with someone, what is pending or needed, a manual step, a gate. (`ack` but
 * not `acknowledging`: the AD2 kit wording's own reply acknowledges the notification.)
 */
const APPROVAL =
  '(?:approv\\w*|accept(?:s|ed|ing|ance)?|permi(?:ssions?|ts?|tted)|authori[sz](?:e|es|ed|ing|ation)|allow(?:s|ed)?|' +
  'go[- ]ahead|go/no-go|no-go|green[- ]?(?:light(?:s|ed)?|lit)|say-so|final say|thumbs?[- ]?ups?|nods?|bless(?:ing|ed)?|' +
  'acks?|acked|votes?|voted|verdicts?|consent\\w*|clearance|sign(?:s|ed|ing)?[- ]?offs?|LGTM|OK|okay|yes|' +
  'confirm\\w*|review\\w*|feedback|answer\\w*|repl(?:y|ies|ied)|respon(?:se|ses|d|ds|ded)|input|instructions?|directions?|' +
  'guidance|decid(?:e|es|ed|ing)|decisions?|choose|chooses|chose|choices?|questions?|ask(?:s|ed|ing)?|request\\w*|agree\\w*|' +
  'check(?:s|ed|ing)?\\s+(?:in\\s+)?with|pending|needs?|needed|manual(?:ly)?|gat(?:e|es|ed|ing))'
/**
 * A word that keeps a step with a job trigger off the job (`holdOf`): a person, a pronoun or a
 * person's say (`APPROVAL`), anywhere in the step (not inside a longer word: `user-facing`,
 * `us-east-1` are none).
 */
const USER_WINS_RE = new RegExp(`\\b(?:${PRONOUN}|${PERSON}|${APPROVAL})(?![\\w-])`, 'i')
/**
 * `reply` or `answer` opening the step or a clause after `,`, `—` or `then`, with no object (the
 * step's end or mark, a clause break, `with`, `and`, `in`): the session's own reply (`On the timer
 * notification, reply with one line`), not a person's, so `USER_WINS_RE` reads the step without it.
 * After `;`, `:` or `and`, or with an object (`answer Fran's question`), it counts.
 */
const OWN_REPLY_RE = /(^|[,—]|\bthen\b)(\s*(?:\d+\.\s+)?)(?:repl(?:y|ies)|answers?)(?=\s*(?:$|[,.;·—]|(?:with|and|in)\b))/gi
/**
 * What holds a step for the idle lane (Step 1's text, or a Next steps item): the user, a running job's
 * result (digest rule (a): it runs once the result is in), or nothing (it can run). No step
 * with no wait mark reads more held on a job, or freer, than on release-0.1.1b:
 * - a step release-0.1.1b reads held (`HELD_RE`, on the step as it is) is held on the user, as
 *   there; so is a wait on a job (`Wait for the timer notification, then reply`: a known limit of
 *   0.1.1, which reads no job in a wait's words);
 * - a step it reads free is held on a job only when a job trigger leads it (`JOB_RE`) and no
 *   user-wins word stands anywhere in it (`USER_WINS_RE`); else it is free, as there.
 * A wait mark (`waitsOf`) leads the wording: `waits: you` is held on the user, `waits: job` on
 * the job (`Wait for CI, then merge · waits: job` too, the known limit of the wording, and a step
 * whose words wait on a person, `Merge, needs owner approval · waits: job`: the model's mark
 * leads), unless the step is gated; `waits: none` leaves the step to the template's forms
 * (`formHold`). The wording is the fallback for a step with no mark (an older summary, a
 * step the model left unmarked). The job reading takes every space (a no-break space too) as a
 * plain one, as copies.pm `_hold_of` does. An automatic continue reads none of these words.
 */
function holdOf(raw: string, rows: ReadonlySet<string> = NO_ROWS): Hold {
  const w = waitsOf(raw)
  if (w !== undefined) return w === 'none' ? formHold(raw, rows) : w
  if (HELD_RE.test(raw)) return 'user'
  const text = raw.replace(/\s/g, ' ')
  return JOB_RE.test(text) && !USER_WINS_RE.test(text.replace(OWN_REPLY_RE, '$1$2')) ? 'job' : undefined
}
type Hold = 'user' | 'job' | undefined
/** The step's wait marks, in lower case. */
function waitMarks(item: string): string[] {
  return [...item.matchAll(new RegExp(WAITS_SRC, 'gi'))].map(m => m[1]?.toLowerCase() ?? '')
}
/**
 * What a step's wait marks say for the idle lane: `user` when one says `you` (the user wins a mixed
 * pair), `job` when one says `job` (`user` when the step is gated: `GATED_RE`), else `none`; undefined without a mark.
 */
function waitsOf(item: string): 'user' | 'job' | 'none' | undefined {
  const marks = waitMarks(item)
  if (marks.length === 0) return undefined
  return marks.includes('you') ? 'user' : !marks.includes('job') ? 'none' : GATED_RE.test(item) ? 'user' : 'job'
}

// ---- what holds a step back from an automatic continue: forms of the template, and nothing else.
// A continue is no approval: the model has the approvals and the permission system, so a step wrongly
// read as free costs one short turn, and one wrongly held stops the work until the person writes. What
// fits no form is free. copies.pm has the same rules, word for word; lane.test.ts LEFT_CASES checks both.

const NO_ROWS: ReadonlySet<string> = new Set()
/** The template's form of a step that is the person's. */
const ASK_RE = /^(?:gated: )?ask user:/i
/**
 * The step's first verb or command acts on others: a short, fixed list. A word with more to it
 * (`release-notes`, `push.ts`) is another word, and one with a second word and a colon a title (`Release notes: …`).
 */
const ACT_RE = new RegExp('^(?:git (?:-C \\S+ )?push|(?:gh|glab) (?:[a-z]+ (?:merge|create|comment)|release (?!view|list|download)[a-z]+)|' +
  'push|merge|deploy|release|publish|post|delete (?:the )?remote (?:branch|branches|tags?))(?![\\w/-]|\\.\\w)(?! [a-z-]+: )', 'i')

/** A step's words: no number, no marks (each a `;`), no emphasis or code marks, plain spaces. */
function plainStep(item: string): string {
  return item.replace(new RegExp(WAITS_SRC, 'gi'), ' ; ').replace(new RegExp(MARK_SRC, 'gim'), ' ; ')
    .replace(/[`*]/g, ' ').replace(/\s+/g, ' ').replace(/^ ?(?:\d{1,4}\. )? ?/, '')
}

/**
 * What the step itself says: the person's by its mark (`waits: you`), by `ask user:` at its start, or by
 * a first verb that acts on others with no recorded approval named (`under U-2`; `rows`: `approvalRows`);
 * a job's by `waits: job`.
 */
function formHold(item: string, rows: ReadonlySet<string>): Hold {
  const marks = waitMarks(item)
  const t = plainStep(item)
  if (marks.includes('you') || ASK_RE.test(t)) return 'user'
  if (marks.includes('job')) return 'job'
  return ACT_RE.test(t) && !covered(t, rows) ? 'user' : undefined
}

/** The text names a recorded approval (`under U-2`), and each one it names is in `rows`. */
function covered(t: string, rows: ReadonlySet<string>): boolean {
  const under = [...t.matchAll(/\bunder (U-\d{1,4})\b/gi)].map(m => m[1]?.toUpperCase() ?? '')
  return under.length > 0 && under.every(u => rows.has(u))
}

/** The fields an approval line may have behind its action and targets, each whole. */
const FIELD_RE = /^(?:once|standing(?: \(until [^)]*\))?|checked[\d :+-]*|not yet used|used [\d :+-]+|given .*)$/i
/** Its targets, without the note that makes the line context only. */
const TARGETS_RE = /^targets \S(?!.*; ?context only\b)/i
/**
 * The U-n a step can name as its approval: a line of the Approvals section in the template's form
 * (`U-2 approval "…" — action … · targets … · once · not yet used`) that is standing, or one-time and not
 * used. Read from its fields, never from the person's quoted words; a line without an action or targets, or
 * with any other field (`not yet checked`, `superseded by U-5`, `context only, …`, `denied …`), is none.
 */
function approvalRows(text: string): Set<string> {
  const out = new Set<string>()
  for (const l of section(text, 'approvals') ?? []) {
    const id = /^[ *-]*(U-\d{1,4}):? approval\b/i.exec(l)?.[1]?.toUpperCase()
    if (id === undefined) continue
    const [head = '', ...all] = l.replace(/"[^"]*"|\u201c[^\u201d]*\u201d/g, ' ').split('\u00b7').map(f => f.trim())
    const fields = all.filter(f => !TARGETS_RE.test(f))
    const has = (re: RegExp) => fields.some(f => re.test(f))
    if (/\baction \S/i.test(head) && fields.length < all.length && fields.every(f => FIELD_RE.test(f)) &&
      (has(/^standing/i) || (has(/^once/i) && has(/^not yet used/i) && !has(/^used/i)))) out.add(id)
    else out.delete(id)
  }
  return out
}

/** The steps a text names by number: `step 2`, `steps 2 and 3`, `items 2-4`. Longer numbers than four digits name none. */
function stepNumbers(t: string): Set<number> {
  const out = new Set<number>()
  for (const m of t.matchAll(/\b(?:steps?|items?) (\d{1,4}(?!\d)(?: ?(?:,|and|or|&|\/|-|\u2013|to) ?\d{1,4}(?!\d))*)/gi)) {
    for (const r of (m[1] ?? '').matchAll(/(\d+)(?: ?(?:-|\u2013|to) ?(\d+))?/gi)) {
      for (let n = Number(r[1]); n <= Number(r[2] ?? r[1]); n++) out.add(n)
    }
  }
  return out
}
const numberOf = (item: string): number => Number(/^(\d{1,4})\./.exec(item)?.[1] ?? 0)

/** The Gate line's forms for no gate, and the one the plugin's own handoff asks for, which holds no step. */
const NO_GATE_RE = /^(?:none|no gate|not gated|no approval needed)\b/i
const STAY_RE = /^stay in this Claude Code process\b/i
/**
 * The Gate line, split at `;` only. A part holds the steps it names by number (`steps`), or Step 1 when
 * it names none (`step1`), unless it begins with a form for no gate; so does the line for its Step 1.
 */
function gateOf(g: string): { steps: Set<number>; step1: boolean } {
  const parts = g.replace(/`/g, '').split(';').map(x => x.trim()).filter(x => x !== '' && !NO_GATE_RE.test(x) && !STAY_RE.test(x)).map(stepNumbers)
  return { steps: new Set(parts.flatMap(x => [...x])), step1: !NO_GATE_RE.test(g.replace(/`/g, '')) && parts.some(x => x.size === 0) }
}

/** Words that name nothing of their own when two texts are compared (`common`). */
const STOP = new Set(('the and for from into with that this these those its are was been has have had will when after once before until user owner ask asks wait waits waiting ' +
  'blocked need needs approval answer question step steps then first last next all any new one two not none yet done todo only also still out off').split(' '))
/** A text's own words, cut to a stem (`pushed`, `pushing` and `push` are one); a path or file name whole. */
function stems(t: string): Set<string> {
  const out = new Set<string>()
  for (const m of t.toLowerCase().matchAll(/[a-z0-9][a-z0-9_./-]*[a-z0-9]/g)) {
    const w = m[0]
    if (w.length < 3 || STOP.has(w)) continue
    out.add(/^[a-z]+$/.test(w) ? w.replace(/(?:ments?|ing|ed|es|s|e)$/, '').slice(0, 5) : w)
  }
  return out
}
/** How many words two texts share. */
function common(a: string, b: string): number {
  const x = stems(a)
  return [...stems(b)].filter(w => x.has(w)).length
}
/** What the step does, without what it waits for: its first clause, behind `ask user:`. */
function headOf(item: string): string {
  const t = plainStep(item).replace(/^(?:gated:? )?ask (?:the )?user:? /i, '')
  return (/^[^,;:()\u2014\u2013]*/.exec(t)?.[0] ?? '').replace(/\b(?:after|once|when|before|until)\b.*$/i, '')
}

/** `Status: hard-blocked (…)`: its note names this step as what is blocked (`the push waits on the user`, `step 2`). */
function statusHolds(note: string, item: string): boolean {
  const parts = note.split(/[;,()]/)
  const waits = parts.filter(p => /\b(?:wait|block|ask|need|approv|user|owner|answer|decision|choice|pending|gate)/i.test(p))
  return (waits.length > 0 ? waits : parts).some(p => stepNumbers(p).has(numberOf(item)) || common(p, headOf(item)) > 0)
}
const ELSEWHERE_RE = /\bsee handoff\b/i
/** Step 1's `— for "<the user's latest request>"` tail (and what follows it). */
const FOR_TAIL = /\s+—\s+for\s+".*$/

/** The body of one `## <heading>` section (up to the next `## ` heading or the end marker); undefined when there is none. */
function section(text: string, heading: string): string[] | undefined {
  const lines = text.split('\n')
  const at = lines.findIndex(l => l.trim().toLowerCase().startsWith('## ' + heading))
  if (at < 0) return undefined
  const out: string[] = []
  // The heading line may carry the first item inline (`## Next steps: 1. …`).
  const head = lines[at] ?? ''
  const colon = head.indexOf(':')
  if (colon >= 0 && head.slice(colon + 1).trim() !== '') out.push(head.slice(colon + 1).trim())
  for (const l of lines.slice(at + 1)) {
    if (/^#{1,2} /.test(l) || l.startsWith('⟪/') || l.startsWith('</summary>')) break
    out.push(l)
  }
  return out
}

/**
 * The item's step mark, or undefined; a mark inside brackets is a note's and never counts (0.1.5
 * review: `— todo (review: done)` and `2. merge — todo (review · done)` stay todo). Of the
 * marks outside brackets: the last `·` mark, as on 0.1.4; else the others, `todo` if any is
 * (`— todo, build: done` stays todo). A wait mark after it (`· todo · waits: job`) does not hide
 * it. copies.pm `_step_mark`.
 */
function stepMark(item: string): 'todo' | 'done' | undefined {
  const text = item.replace(new RegExp(WAITS_SRC, 'gi'), '')
  let dot: 'todo' | 'done' | undefined
  let other: 'todo' | 'done' | undefined
  for (const m of text.matchAll(new RegExp(MARK_SRC, 'gim'))) {
    if (depthAt(text, m.index ?? 0) > 0) continue
    const mark = m[2]?.toLowerCase() === 'done' ? 'done' : 'todo'
    if (m[1] === '·') dot = mark
    else if (other !== 'todo') other = mark
  }
  return dot ?? other
}

/** How many brackets are open before `at` (a `)` with none open counts none). */
function depthAt(text: string, at: number): number {
  let depth = 0
  for (const c of text.slice(0, at)) {
    if (c === '(') depth++
    else if (c === ')' && depth > 0) depth--
  }
  return depth
}

/**
 * The item's step mark (`stepMark`); an item with a wait mark and no step mark code can read
 * (`1. Read the log · waits: job`) is to do: only a step to do is given one. (`· waits: you ·
 * todo (gated by the review)`, 3 of 24 probe summaries, reads todo by its own mark since 0.1.5.)
 */
function lastMark(item: string): 'todo' | 'done' | undefined {
  return stepMark(item) ?? (new RegExp(WAITS_SRC, 'i').test(item) ? 'todo' : undefined)
}

/**
 * The items of a Next steps section: one per line that starts with `N. `; a line holding several
 * (the one-line form, `1. a · done 2. b · todo`) is split before the next number in sequence, and
 * only once the item before it carries its step mark or ends on a wait mark (a `;`, `,`, `.` or
 * `)` after it too, as after a step mark: `· waits: job; 2. …`), so `bump to 2. then ship` stays
 * one item (`· waits: job, bump to 2. then ship` too).
 * Continuation lines (`if … → …`, `- pending answer: …`) belong to no item.
 */
function items(lines: string[]): string[] {
  const out: string[] = []
  for (const raw of lines) {
    const line = raw.trim()
    const first = /^(\d{1,4})\.\s/.exec(line)
    if (!first) continue
    let next = Number(first[1]) + 1
    let start = 0
    for (const m of line.matchAll(/\s(\d+)\.\s/g)) {
      if (Number(m[1]) !== next || m.index === undefined) continue
      const cur = line.slice(start, m.index)
      if (stepMark(cur) === undefined && !new RegExp(WAITS_SRC + '\\s*[;,.)]?\\s*$', 'i').test(cur)) continue
      out.push(cur.trim())
      start = m.index + 1
      next++
    }
    out.push(line.slice(start).trim())
  }
  return out.filter(x => ITEM_RE.test(x))
}

/** Reads the lane facts from a summary's text (the installed summary message or a saved copy). */
export function laneFacts(text: string): LaneFacts {
  return readLane(text).facts
}

/**
 * What a summary leaves to an automatic continue (pause.ts `nothingLeft`). `finished`: its lane is
 * (`laneOf`), also when its Next steps say only `see handoff` beside Step 1 none (the form after a
 * published handoff). `free`: a step no form of the template holds is to do (`readLane`).
 * `onUser`: one is held on the user. copies.pm `lane_left` answers the same.
 */
export function laneLeft(text: string, m: { nonok: boolean; driver: boolean }): { finished: boolean; free: boolean; onUser: boolean } {
  const { facts: f, starts, onUser } = readLane(text)
  const told = f.status === 'finished' && f.elsewhere ? { ...f, elsewhere: false, listed: true } : f
  return {
    finished: laneOf(told, { running: 0, midturn: false, ...m }).lane === 'finished',
    free: !m.nonok && starts,
    onUser: !m.nonok && onUser,
  }
}

/**
 * The lane facts, and what an automatic continue goes by: `starts`, a step to do that no form holds, or
 * such a Step 1; `onUser`, a step a form holds on the user. The forms: the step's own (`formHold`), the
 * Gate line (`gateOf`) and the note of a hard-blocked Status that names it. The idle lane reads a step
 * marked `waits: none` by them too, and any other step by its words and marks (`holdOf`).
 */
function readLane(raw: string): { facts: LaneFacts; starts: boolean; onUser: boolean } {
  const text = raw.replace(/[^\S\n]+/g, ' ')
  const resume = (section(text, 'resume here') ?? []).join('\n')
  const where = resume !== '' ? resume : text
  const st = STATUS_RE.exec(where)
  const s1 = STEP1_RE.exec(where)
  const step = s1?.[1]?.trim() ?? ''
  const step1 = s1 === null || step === '' ? 'missing' : /^`?none\b/i.test(step) ? 'none' : /\|\s*proposed\s*$/.test(step) ? 'proposed' : 'set'
  const g = GATE_RE.exec(where)?.[1]?.trim() ?? ''
  const found = section(text, 'next steps')
  const next = found ?? []
  const list = items(next)
  const marks = list.map(lastMark)
  const rows = approvalRows(text)
  const gate = gateOf(g)
  const note = /^\s*Status:\s*hard-blocked\b([^\u00b7\n]*)/m.exec(where)?.[1]
  // Step 1 is the first Next steps item not done (item 1, or the first after the done ones before
  // it), so what holds one of the two holds both; its `— for "<the user's request>"` tail is the
  // user's words, not the step's. A summary may name a later item in Step 1 (the gated push, with
  // free work listed first), which shares more words with it: then neither line is the first item's (`apart`).
  const at1 = marks.findIndex(m => m !== 'done')
  const first = at1 < 0 ? undefined : list[at1]
  const own = step.replace(FOR_TAIL, '')
  const apart = first !== undefined && list.some((x, i) => i !== at1 && marks[i] === 'todo' && common(own, headOf(x)) > common(own, headOf(first)))
  const own1 = step1 === 'none' ? undefined : formHold(own, rows)
  const gated1 = gate.step1 || gate.steps.has(first === undefined ? 1 : numberOf(first))
  const form = (x: string, i: number): Hold =>
    gate.steps.has(numberOf(x)) || (note !== undefined && statusHolds(note, x)) || (i === at1 && !apart && (gate.step1 || own1 === 'user')) ? 'user' : formHold(x, rows)
  const forms = list.map((x, i) => marks[i] === 'todo' ? form(x, i) : undefined)
  const starts = list.some((_, i) => marks[i] === 'todo' && forms[i] === undefined) ||
    (step1 === 'set' && g !== '' && !gated1 && own1 === undefined && (at1 < 0 || forms[at1] === undefined))

  // The idle lane. The first item's wait mark, while it is to do, is Step 1's; a Gate line that names a
  // blocker stays one, whatever the mark, and so does a Step 1 that is gated (`GATED_RE`) or marked
  // `waits: you` itself, as in `waitsOf`: then that item's `waits: job` is the user's too, so its result
  // does not unblock it.
  const w1 = first !== undefined && marks[at1] === 'todo' ? waitsOf(first) : undefined
  const mark1 = w1 === 'job' && (GATED_RE.test(own) || waitsOf(own) === 'user') ? 'user' : w1
  const held1 = gated1 ? 'user' : mark1 === 'none' ? forms[at1] : mark1 ?? holdOf(own, rows)
  const holds = list.map((x, i) => marks[i] !== 'todo' ? undefined : waitsOf(x) === 'none' ? forms[i] : i === at1 && mark1 === 'user' ? 'user' : holdOf(x))
  const count = (m: 'todo' | 'done' | undefined) => marks.filter(x => x === m).length
  const facts: LaneFacts = {
    status: st?.[1] ?? null, todo: count('todo'), done: count('done'), unmarked: count(undefined),
    free: count('todo') - holds.filter(h => h !== undefined).length,
    onJob: holds.filter(h => h === 'job').length, onUser: holds.filter(h => h === 'user').length,
    elsewhere: ELSEWHERE_RE.test(next.join('\n')), listed: found !== undefined, step1,
    gate: g === '' ? 'missing' : held1 === undefined ? 'none' : held1 === 'job' ? 'job' : 'set',
    unstable: ACUITY_UNSTABLE.test(where) || MID_STEP.test(where),
  }
  return { facts, starts, onUser: forms.includes('user') }
}

/** Lane facts read back from a record on disk (a restored block): the shape `laneFacts` gives, else undefined. */
export function asLaneFacts(x: unknown): LaneFacts | undefined {
  if (x === null || typeof x !== 'object') return undefined
  const o = x as Record<string, unknown>
  const n = (k: string) => typeof o[k] === 'number' && Number.isInteger(o[k]) && (o[k] as number) >= 0
  if (!(o.status === null || typeof o.status === 'string') || !['todo', 'done', 'unmarked', 'free'].every(n)) return undefined
  if (typeof o.elsewhere !== 'boolean' || typeof o.unstable !== 'boolean') return undefined
  if (!['none', 'proposed', 'set', 'missing'].includes(o.step1 as string) || !['none', 'job', 'set', 'missing'].includes(o.gate as string)) return undefined
  // A record written before the holds were told apart has no `onJob` or `onUser`: every held step
  // counts as held on the user (it was read so then).
  if ((o.onJob !== undefined && !n('onJob')) || (o.onUser !== undefined && !n('onUser'))) return undefined
  const todo = o.todo as number
  const free = o.free as number
  const onJob = o.onJob === undefined ? 0 : (o.onJob as number)
  // A record without `listed` (written before it was read) counts as one with no Next steps: never finished.
  return {
    status: o.status as string | null, todo, done: o.done as number, unmarked: o.unmarked as number, free,
    onJob, onUser: o.onUser === undefined ? Math.max(0, todo - free - onJob) : (o.onUser as number),
    elsewhere: o.elsewhere, listed: o.listed === true, step1: o.step1 as LaneFacts['step1'], gate: o.gate as LaneFacts['gate'], unstable: o.unstable,
  }
}

/** Every `why` below is at most this long: tools/assemble fills `@lane_why@` with one this long for the budgets. */
export const LANE_WHY_MAX = 63

/**
 * The longest Basis `laneBasis` gives without a time (the block's): tools/assemble fills
 * `@lane_basis@` with one this long for the budgets. A note's Basis adds its `as of HH:MM`.
 */
export const LANE_BASIS_MAX = 113

/**
 * The measure's git line (measure.pm `git_lines`): files changed, then commits ahead of the
 * upstream, or `no upstream` / `upstream gone` when there is none to count against.
 */
const GIT_RE = /^git: branch .*? · HEAD \S+ · (\d+) changed · (?:ahead (\d+) behind \d+|no upstream|upstream gone)/m

function count(n: number, one: string, many: string): string {
  return `${n > 999 ? '999+' : String(n)} ${n === 1 ? one : many}`
}

/**
 * The digest's Basis line, rendered by code when its block or note goes out (so the digest
 * holds no invented or stale facts): how many of the listed steps the
 * summary marks done, the units running now, and the commits not pushed and files changed the
 * measure shows. The model prints it as it is; the rest of the digest is the model's (the model
 * sets the done and to-do items).
 * A branch with no upstream (a new local or worktree branch, a detached HEAD) or a gone one has
 * its commits not pushed unknown, never 0 (review of fix round 2). `asOf` (a note's, `HH:MM`) is
 * when the measure was taken: a later turn's note reuses the one its block went out with.
 */
export function laneBasis(f: LaneFacts | undefined, running: number, remeasure: string | undefined, asOf?: string): string {
  const steps = f === undefined ? 'no steps code could read'
    : f.elsewhere ? 'the steps are in the handoff file'
    : !f.listed ? 'no Next steps listed'
    : `${f.done > 999 ? '999+' : String(f.done)} of ${count(f.done + f.todo + f.unmarked, 'listed step', 'listed steps')} marked done`
  const g = GIT_RE.exec(remeasure ?? '')
  const files = g ? count(Number(g[1]), 'file', 'files') + ' changed' : ''
  const git = !g ? 'git: not measured'
    : `git${asOf !== undefined ? ` as of ${asOf}` : ''}: ` +
      (g[2] === undefined ? `no upstream, unpushed unknown, ${files}` : `${count(Number(g[2]), 'commit', 'commits')} not pushed, ${files}`)
  return `${steps}; ${count(running, 'unit', 'units')} running; ${git}`
}

function recheck(lane: Lane, why: string): LaneResult {
  return { lane, source: 'recheck', why }
}

/**
 * The lane state. The summary's Status leads; code overrides it where the
 * text is unsure or contradicts it, toward more work or a truer blocked label, and toward a stop
 * only when the summary's own marks ask for one:
 * - working, whatever the Status: a mid-turn compaction, a summary not in the handoff form, a
 *   half-done step, a measured loop driver, or work started after the block went out;
 * - `finished` is working while a unit runs, a step is marked todo or has no mark, Step 1 is set
 *   or missing, the steps are in a handoff file (`see handoff`), or there is no Next steps
 *   section (a summary cut near its size cap can lose it);
 * - a blocked Status is working while a step can run (marked todo, naming no gate or wait; or
 *   Step 1 set with `Gate: none`: non-blocking work keeps the lane going);
 *   a step held on a job is not such a step: the model's blocked word stands while the job runs,
 *   and only the turn its result comes with reads working (`byResult`; digest
 *   rule (a): the result unblocks that step); that turn's end reads the lane again
 *   without the result (rule (b), digest.ts `laneTurnEnd`), so the step it did no longer counts;
 *   `hard-blocked` with a unit running is `soft-blocked`, and `soft-blocked` with none is
 *   `hard-blocked` (soft means something still runs);
 * - `working`, an older word or none: `finished` once nothing runs, every listed step is marked
 *   done and Step 1 is none (a Status written while agents ran, as at the plugin's idle
 *   compaction); else working.
 */
export function laneOf(f: LaneFacts | undefined, m: LaneMeasured): LaneResult {
  if (m.midturn) return recheck('working', 'the last step before the compaction is unverified')
  if (f === undefined) return recheck('working', 'no summary code could read')
  if (m.nonok) return recheck('working', 'the summary is not in the handoff form')
  if (f.unstable) return recheck('working', 'a step is half done')
  if (m.driver) return recheck('working', 'a loop driver is active')
  if (m.superseded === true) return recheck('working', 'work started after the summary')
  const w = f.status
  if (w === 'finished') {
    if (m.running > 0) return recheck('working', 'the summary says finished, but a job still runs')
    if (f.todo > 0 || f.step1 === 'set') return recheck('working', 'the summary says finished, but a step is still to do')
    if (f.unmarked > 0) return recheck('working', 'the summary says finished, but a step has no done mark')
    if (f.step1 === 'missing') return recheck('working', 'the summary says finished, but has no Step 1 line')
    if (f.elsewhere) return recheck('working', 'the summary says finished, but its steps are in a handoff')
    if (!f.listed) return recheck('working', 'the summary says finished, but has no Next steps')
    return { lane: 'finished', source: 'status', why: "the summary's Status line" }
  }
  if (w === 'hard-blocked' || w === 'soft-blocked') {
    if (f.free > 0) return recheck('working', `the summary says ${w}, but a step with no gate is to do`)
    if (f.step1 === 'set' && f.gate === 'none') return recheck('working', `the summary says ${w}, but Step 1 has no gate`)
    if (m.result === true && (f.onJob > 0 || (f.step1 === 'set' && f.gate === 'job'))) {
      return { ...recheck('working', `the summary says ${w}, but a result unblocks a step`), byResult: true }
    }
    if (w === 'hard-blocked' && m.running > 0) return recheck('soft-blocked', 'the summary says hard-blocked, but a job still runs')
    if (w === 'soft-blocked' && m.running === 0) return recheck('hard-blocked', 'the summary says soft-blocked, but nothing runs')
    return { lane: w, source: 'status', why: "the summary's Status line" }
  }
  const allDone = f.done > 0 && f.todo === 0 && f.unmarked === 0 && !f.elsewhere && f.step1 === 'none'
  if (w === 'working') {
    if (m.running === 0 && allDone) return recheck('finished', 'the summary says working, but all steps are done, none runs')
    return { lane: 'working', source: 'status', why: "the summary's Status line" }
  }
  if (m.running > 0) return recheck('working', 'no Status code could read, and a job still runs')
  if (allDone) return recheck('finished', 'no Status code could read, but every listed step is marked done')
  return recheck('working', 'no Status code could read')
}

/** The lane states that show the digest instead of continuing. */
export function showsDigest(l: Lane): boolean {
  return l !== 'working'
}

/** The heading of a measure's in-flight rows (measure.pm `inflight_lines`; `facts`, after a native summary). */
const INFLIGHT_HEAD = /^(?:In flight|Running when the last turn ended)\b/
/** The in-flight rows of a measure (`In flight (sidecar …):`, measure.pm `inflight_lines`): id, type, status. */
const INFLIGHT_ROW = /^\s+(\S+) · ([^·]+?) · (\S+)/
/**
 * Types that are not a unit of work here: agents and teammates are counted live (the measure
 * lists an idle teammate as running), a Monitor or a cron only watches.
 */
const NOT_UNIT = /^(?:subagent|local_agent|teammate|cron)$|monitor/i

/**
 * The background tasks (shells, workflows, other kinds) a measure lists as running or pending:
 * the newest sidecar slot, written at the last turn's end, which the agent list does not show.
 */
export function measuredRunning(remeasure: string | undefined): string[] {
  const out: string[] = []
  let inside = false
  for (const line of (remeasure ?? '').split('\n')) {
    if (INFLIGHT_HEAD.test(line)) {
      inside = true
      continue
    }
    if (!inside) continue
    const m = INFLIGHT_ROW.exec(line)
    if (!m) {
      if (!/^\s/.test(line)) inside = false
      continue
    }
    const [, id = '', type = '', status = ''] = m
    if (/^(?:running|pending)$/i.test(status) && !NOT_UNIT.test(type.trim())) out.push(id)
  }
  return out
}

/** The rows `endedRows` leaves as measured: a cron is scheduled, not run, and a Monitor only watches. */
const KEEP_ROW = /^cron$|monitor/i

/**
 * 0.1.6: `remeasure` as a block shows it, with each running or pending in-flight row whose id is
 * in `ended` (what a notification reported ended, `notifiedTasks`) marked `ended`. The sidecar
 * slot is written only at a turn's end (Stop, SubagentStop), so the turn a unit's result opens
 * still finds it listed as running. Other rows, crons and Monitors stay as measured.
 */
export function endedRows(remeasure: string, ended: ReadonlySet<string>): string {
  if (ended.size === 0) return remeasure
  let inside = false
  return remeasure.split('\n').map(line => {
    if (INFLIGHT_HEAD.test(line)) {
      inside = true
      return line
    }
    if (!inside) return line
    const m = INFLIGHT_ROW.exec(line)
    if (!m) {
      if (!/^\s/.test(line)) inside = false
      return line
    }
    const [row, id = '', type = '', status = ''] = m
    if (!ended.has(id) || KEEP_ROW.test(type.trim()) || !/^(?:running|pending)$/i.test(status)) return line
    return row.slice(0, row.length - status.length) + 'ended' + line.slice(row.length)
  }).join('\n')
}

/**
 * The agents of this session at work, one set for keep-warm's open jobs (keepwarm.ts `openJobs`),
 * plugin idle compaction's running agents (idle.ts `agentsRunning`) and the digest's units
 * (`runningUnits`): the agent loops whose turn runs in this load and the listed subagents and
 * teammates at work (an idle teammate, which waits for a message, is none). When the agent
 * list cannot be read (`$.agent.list()` throws), the teammates the last main Stop of this session
 * listed count, as before (an idle one cannot be told from one at work then); `sid` the
 * session's id, read when not given.
 */
export async function agentIds(d: Deps, sid?: string): Promise<Set<string>> {
  const ids = new Set<string>(d.state.agentTurns)
  const working = await d.agentsWorking()
  for (const id of working ?? []) ids.add(id)
  const bg = d.state.bgTasks
  if (working === undefined && bg?.teams !== undefined && bg.teams.length > 0) {
    let s = sid
    if (s === undefined) {
      try {
        s = await d.sessionId()
      } catch {
        s = undefined
      }
    }
    if (bg.sid === s) for (const id of bg.teams) ids.add(id)
  }
  return ids
}

/**
 * The units of this session running now: its agents (`agentIds`, as idle.ts `agentsRunning` and
 * keep-warm read them) and the background tasks `remeasure` lists as running, less every task a
 * notification of this idle episode reported ended (an interim rule until a probe settles it:
 * a background result's own turn counts its task as ended, whatever the agent list or the
 * sidecar still says).
 */
export async function runningUnits(d: Deps, remeasure: string | undefined, ended: ReadonlySet<string>): Promise<number> {
  const ids = await agentIds(d)
  for (const id of measuredRunning(remeasure)) ids.add(id)
  for (const id of ended) ids.delete(id)
  return ids.size
}

/**
 * 0.1.5: the work lane at the idle check, as this session's open
 * idle episode reads it now: its summary's facts, with the units running now and no result in.
 * Undefined with no episode open (none since the last idle compaction, or a person's message closed
 * it): no lane is read between compactions, so none counts as finished.
 */
export async function laneAtCheck(d: Deps, sid: string): Promise<Lane | undefined> {
  const l = d.state.idleLane
  if (!l || l.closed || l.sid !== sid) return undefined
  const running = await runningUnits(d, l.restored ? undefined : l.remeasure, l.ended)
  return laneOf(l.facts, { running, midturn: false, nonok: l.nonok, driver: l.driver, superseded: l.superseded }).lane
}

/**
 * The statuses a notification ends its task with (Claude Code's UserMessageTask: `completed`,
 * `failed` or `killed`; `stopped` and `cancelled` read the same).
 */
const ENDED_RE = /^(?:completed|failed|killed|stopped|cancell?ed)$/i

/**
 * The task ids a background-task notification reports ended (`<task-id>…</task-id>`; several in a
 * batch). Each id takes the `<status>` that follows it inside its own notification, before the
 * next id: only an ending word counts the task as ended. No status, or another word, leaves it
 * running: a Monitor's event comes as a notification with a task id, a summary and an event but
 * no status while the monitor runs on, and every ended task's notification seen in the session
 * records carries its status (review of fix round 2). Missing an end keeps the lane working,
 * the safe side.
 */
export function notifiedTasks(text: string): string[] {
  const out: string[] = []
  for (const part of text.split(/<\/?task-notification>/)) {
    const ids = [...part.matchAll(/<task-id>\s*([A-Za-z0-9._:/-]{1,128})\s*<\/task-id>/g)]
    ids.forEach((m, i) => {
      const end = ids[i + 1]?.index ?? part.length
      const status = /<status>\s*([^<]*?)\s*<\/status>/.exec(part.slice((m.index ?? 0) + m[0].length, end))?.[1]
      if (m[1] && status !== undefined && ENDED_RE.test(status)) out.push(m[1])
    })
  }
  return out
}

/** A main-session tool call that started work: an agent, a workflow, or a shell sent to the background. */
export function startsWork(tool: string, result: unknown): boolean {
  if (tool === 'Agent' || tool === 'Task' || tool === 'Workflow') return true
  if (tool !== 'Bash' || result === null || typeof result !== 'object') return false
  const id = (result as Record<string, unknown>)['backgroundTaskId']
  return typeof id === 'string' && id !== ''
}

/**
 * The text of the digest turn the plugin submits right after an idle compaction with nothing
 * running (`idle_digest: submit`; `off` is the default of this version). The resume block follows it.
 */
export function digestLine(name: string): string {
  return `Note from the user's ${name} plugin: the session was compacted while the user was away, and the work lane reads finished or blocked. Follow the resume block below: it asks for the away digest.`
}

/**
 * The one-line form of a finished or blocked lane, in place of the away digest: a note after the
 * digest went out, and every text under `idle_digest: off`.
 */
function laneLine(r: LaneResult, basis: string): string {
  return `say in one line that the lane is now ${r.lane} (Basis: ${basis}), then last, Needs you (numbered, each with what it blocks) or Nothing needed from you.`
}

/**
 * The note of a later turn not of a person's in the same idle episode, when code now reads the
 * lane as finished or hard-blocked though the turn before was told otherwise (a job ended). When
 * an earlier turn of the episode already got a finished or blocked lane (its digest went out),
 * the note asks for one line on the new state, not a second digest. `off` (`idle_digest: off`):
 * that one line always, and no digest is named. `basis` is `laneBasis` now.
 */
export function laneNote(name: string, r: LaneResult, basis: string, again = false, off = false): string {
  return `Note from the user's ${name} plugin: after this result code reads the work lane as ${r.lane} (${r.why}). ` +
    'A result that unblocks a step makes it working again: handle it, then continue Step 1 unless it needs the user or hits a gate. ' +
    'A cron or Monitor turn: do its iteration first. ' +
    (off
      ? 'Else start nothing: ' + laneLine(r, basis)
      : again
      ? 'Else start nothing; the away digest went out already: ' + laneLine(r, basis)
      : `Else start nothing and print the away digest, its first line exactly "Basis: ${basis}"; then the lane state and why; Done (listed steps marked done); ` +
        'Left (each listed step not done, what blocks it; commits not pushed); Running; Decided without you; ' +
        'last, Needs you (numbered, each with what it blocks) or Nothing needed from you.')
}

/**
 * The text of the digest turn the plugin submits after a result's turn did the step that result
 * unblocked and the lane now reads finished or hard-blocked (digest rule (b);
 * digest.ts `laneTurnEnd`). `basis` is `laneBasis` now. `off`: the one-line form, no digest. No
 * production caller passes it: `submitResultDigest` returns before this text under any setting
 * but `idle_digest: submit`; it stays so the texts of both forms are tested side by side.
 */
export function resultDigestLine(name: string, r: LaneResult, basis: string, off = false): string {
  return `Note from the user's ${name} plugin: the user is still away. The last turn handled a background result; code now reads the work lane as ${r.lane} (${r.why}). ` +
    'A step that can still run without the user: continue it, unless it hits a gate. ' +
    (off
      ? 'Else start nothing: ' + laneLine(r, basis)
      : `Else start nothing and print the away digest, its first line exactly "Basis: ${basis}"; then the lane state and why; Done (listed steps marked done, and what the last turn did); ` +
        'Left (each listed step not done, what blocks it; commits not pushed); Running; Decided without you; ' +
        'last, Needs you (numbered, each with what it blocks) or Nothing needed from you.')
}

/**
 * A turn's answer that already ends with the digest's last section (`Needs you` or `Nothing
 * needed from you` opening a line): the `[idle]` block's step 5 asks for the digest when all
 * that is left waits on the user, so a result's turn may have printed it; no second one follows.
 * The same under every `idle_digest` setting (submit and return as before `off` existed).
 */
export const DIGEST_END_RE = /^[^\w\n]*(?:Needs you\b|Nothing needed from you\b)/m

/**
 * With `idle_digest: off` only (digest.ts `laneTurnEnd`, after `DIGEST_END_RE`): the one-line form
 * may end its only line with `Nothing needed from you`, or carry its numbered `Needs you` list on
 * that same line (`... Needs you: 1. approve the push`). Either counts as the lane told. Under off a
 * false match only drops a repeated one-line note, never a turn, so the wider match is safe there;
 * submit and return never use it.
 */
export const OFF_LINE_END_RE = /\bNothing needed from you\b[^\w\n]*$|\bNeeds you\b[^\n]*?\b1[.)]/m
