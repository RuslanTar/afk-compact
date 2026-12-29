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
   * Of the steps marked todo, those that can run now: marked `waits: none` and held by nothing a
   * mark cannot lift (`readLane`), or with no wait mark, a text that names no gate, ask, pending answer or wait, no job trigger that leads
   * it, and no held step listed before it. A later step often builds on the held one (`merge it
   * after the push`), so after one only the mark says that it does not.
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
   * The `Gate:` line says `none` (and Step 1 names no ask, wait or job trigger), says `none` while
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
const ITEM_RE = /^\s*\d+\.\s/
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
/** `gated`, but not `non-gated`, `not gated`, `never gated` (`ungated` is another word). */
const GATED = "(?<!\\bnon[- ])(?<!\\bnot )(?<!n't )(?<!n\u2019t )(?<!\\bnever )(?<!\\bno longer )\\bgated"
/** An explicit gate in the summary form's own words (`gated …: ask user: …`): no `waits: job` or `waits: none` mark lifts it. */
const GATED_RE = new RegExp(`(?:${GATED}|\\bask user)\\b`, 'i')
/**
 * A step that cannot run now, as release-0.1.1b reads it (its own `HELD_RE`, but `non-gated` and
 * `not gated` are no gate): it is gated, asks the user, holds a pending answer, waits on something (`waits for`, `waiting on`,
 * `awaiting`, `blocked on`/`by`) or needs an approval or the user. A wait on CI or a reviewer counts
 * too: under a blocked Status the model's word leads, and code moves a stop
 * toward work only on a step that names no wait at all. Such a step is held on the user, whatever
 * else it says (`holdOf`): a wait on a job (`Wait for the timer notification, then reply`) too.
 */
const HELD_RE = new RegExp(`${GATED}\\b|` + /\b(?:ask user|pending answer|wait(?:s|ing)? (?:on|for)|await(?:s|ing)?|blocked (?:on|by)|needs? (?:an? )?(?:approval|the user|user|owner|you|your))\b/.source, 'i')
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
 * What holds a step (Step 1's text, or a Next steps item): the user, a running job's result (digest
 * rule (a): it runs once the result is in), or nothing (it can run). No step
 * with no wait mark reads more held on a job, or freer, than on release-0.1.1b:
 * - a step release-0.1.1b reads held (`HELD_RE`, on the step as it is) is held on the user, as
 *   there; so is a wait on a job (`Wait for the timer notification, then reply`: a known limit of
 *   0.1.1, which reads no job in a wait's words);
 * - a step it reads free is held on a job only when a job trigger leads it (`JOB_RE`) and no
 *   user-wins word stands anywhere in it (`USER_WINS_RE`); else it is free, as there.
 * A wait mark (`waitsOf`) leads the wording: `waits: you` is held on the user, `waits: job` on
 * the job (`Wait for CI, then merge · waits: job` too, the known limit of the wording, and a step
 * whose words wait on a person, `Merge, needs owner approval · waits: job`: the model's mark
 * leads), `waits: none` on nothing (`Read part 5, not blocked by Q-1 · waits: none`), each unless
 * the step is gated. `waits: none` says only that the step waits on no other step and no answer: it
 * opens no gate, so a step whose own words need an approval or act on others stays the user's
 * (`needsPerson`; `rows`: the summary's lines on U-n). The wording is the fallback for a step with no mark (an older summary, a
 * step the model left unmarked). The job reading takes every space (a no-break space too) as a
 * plain one, as copies.pm `_hold_of` does.
 */
function holdOf(raw: string, rows: ReadonlySet<string> = NO_ROWS): 'user' | 'job' | undefined {
  const w = waitsOf(raw, rows)
  if (w !== undefined) return w === 'none' ? undefined : w
  if (HELD_RE.test(raw)) return 'user'
  const text = raw.replace(/\s/g, ' ')
  return JOB_RE.test(text) && !USER_WINS_RE.test(text.replace(OWN_REPLY_RE, '$1$2')) ? 'job' : undefined
}
/**
 * What a step's wait marks say: `user` when one says `you` (the user wins a mixed pair) or the
 * step is gated (`GATED_RE`), else `job` when one says `job`, else `none`, or `user` where the step
 * needs the person whatever its mark (`needsPerson`); undefined without a mark.
 */
function waitsOf(item: string, rows: ReadonlySet<string> = NO_ROWS): 'user' | 'job' | 'none' | undefined {
  const marks = [...item.matchAll(new RegExp(WAITS_SRC, 'gi'))].map(m => m[1]?.toLowerCase())
  if (marks.length === 0) return undefined
  if (marks.includes('you') || GATED_RE.test(item)) return 'user'
  return marks.includes('job') ? 'job' : needsPerson(item, rows) ? 'user' : 'none'
}

// ---- what a step does, read from its words: copies.pm has the same rules, word
// for word; lane.test.ts LEFT_CASES checks both. A step that names an act on others (a push, a
// merge, a deploy, a release, a message, a pull request, a deleted branch or tag) is the user's,
// unless it is read safely as local work: the clause opens with a verb of local work (`LOCAL`), the
// word is part of a name (`release notes`, `merge sort`, a path), or the act is negated or only
// referred to (`do not push`, `after the merge`). What cannot be read so is held.

const NO_ROWS: ReadonlySet<string> = new Set()
/** The acts, as a verb or a noun. `NOUN_END`: the word is no modifier of a noun after it. */
const ACT = '(?:(?:force|squash|auto|fast-forward|re)[- ]?)?(?:push(?:es|ing)?|merg(?:e|es|ing)|deploy(?:s|ing|ments?)?|releas(?:e|es|ing)|publish(?:es|ing)?|ships?|promot(?:e|es|ing)|roll(?:s|ing)?[- ]?outs?|go(?:es|ing)? live)'
const ACT_DONE = '(?:pushed|merged|deployed|released|published|shipped|promoted|rolled out|posted|sent|live)'
const NOUN_END = '(?=\\s*(?:$|[\\d#!,;:.)])|\\s+(?:v\\d|(?:to|on|in|into|onto|for|of|from|with|at|by|after|before|when|once|as|via|through|without|again|now|today|first|is|are|was|done|ready|titled|called|named|that|which|and|or|then|only|x)\\b))'
const NOT = "(?<!\\bnot )(?<!n't )(?<!\\bno )(?<!\\bnever )(?<!\\bno longer )(?<!\\bwithout )(?<!\\bnor )"
/** An approval a step or a Gate line names. */
const SAY = '(?:approvals?|permissions?|authori[sz]ations?|sign-?offs?|go-aheads?|go ahead|green light|consent|clearance|blessing|nod|OK|okay)'
/** The step needs an approval: `needs owner approval`, `after the user's OK`, `approval required`, `once approved`. */
const SAY_NEEDED_RE = new RegExp(
  `${NOT}\\b(?:needs?|needing|requir(?:es?|ed|ing)|await(?:s|ing)?|wait(?:s|ing)? (?:on|for)|pending|subject to|after|once|upon|until|ask(?:s|ing)? for|get|request(?:s|ing)?)\\s+(?:(?!no\\b|not\\b|any\\b)[\\w'-]+\\s+){0,4}?${SAY}\\b${NOUN_END}` +
  `|${NOT}\\b${SAY}\\s+(?:(?:is|was|still|explicitly)\\s+)*(?:required|needed|pending|missing|outstanding|first)\\b` +
  `|\\b(?:once|if|when|until|after|unless)\\s+(?:[\\w'-]+\\s+){0,3}?approve[ds]\\b|\\b(?:must|has to|have to)\\s+(?:first\\s+)?approve\\b`, 'i')
/**
 * The step waits for the person's answer by its own words: `if yes`, `once you confirm`, `on your word`.
 * A condition on a fact is none (`if the tests pass`, `check whether it exists; if yes, …`: `FACT_RE`
 * before it).
 */
const YES_RE = new RegExp(String.raw`\b(?:if|once|when|on|unless)\s+(?:(?:the\s+)?(?:(?:user|owner)'s\s+|your\s+)?(?:answer|reply)\s+is\s+|(?:it|that|this)\s+(?:is|was)\s+)?(?:an?\s+)?["']?(?:yes\b|(?:no|ok|okay)(?=["']?\s*(?:$|[:;,.)-]|then\b))|(?:confirmed|agreed|accepted|wanted|desired)\b(?!\s+(?:by|in|with|from|as|that)\s+(?!(?:you|the\s+(?:user|owner))\b)))`, 'i')
const FACT_RE = new RegExp(String.raw`\b(?:check|verif|test|whether|compar|see if|look|search|inspect|grep|count|is there|does)`, 'i')
const PERSON_SAYS_RE = new RegExp(
  String.raw`\b(?:if|once|when|after|as soon as|unless|until|provided|assuming)\s+(?:that\s+)?(?:you(?:'ve|'re)?\s+(?:(?:have|has|had|do|does|are|is|also|explicitly|first|then|still|would)\s+)*(?:confirm|approv|agree|accept|decid|answer|repl(?:y|ied)|respond|sign(?:ed)? off|say|said|give|gave|allow|permit|authori[sz]|choos|chose|pick|want|like|prefer|wish|ok\b|okay|fine|happy|tell|told|ask|order|request|let)` +
  String.raw`|the\s+(?:user|owner|person)(?:'s)?\s+(?:(?:have|has|had|do|does|are|is|also|explicitly|first|then|still|would)\s+)*(?:fine|happy|confirm|approv|agree|accept|decid|answer|repl(?:y|ie)|respond|sign(?:s|ed)? off|sa(?:ys?|id) (?:yes|so|go|ok)|g(?:ive|ave)\w* (?:the|an?|their) (?:ok|go|yes|word|nod|approval|green)|wants?\b|allow|permit|authori[sz]|ok'?s))` +
  String.raw`|\b(?:after|on|upon|pending|once|until|following)\s+(?:(?:your|(?:the\s+)?(?:user|owner)(?:'s)?)\s+(?:(?:explicit|final|next|own|clear)\s+)?(?:word|yes|nod|say-so|signal|answer|reply|response|decision|choice|verdict|feedback)|(?:(?:your|(?:the\s+)?(?:user|owner)(?:'s)?|explicit)\s+)?confirmation(?!\s+that\b))\b` + NOUN_END, 'i')
/** A person's approval as a condition, wherever it stands: `only with your approval`, `on the owner's go-ahead`; `it does not need your approval` is cut before. */
const SAY_BY_RE = new RegExp(`\\byour\\s+(?:[\\w-]+\\s+){0,2}?(?:approval|permission|authori[sz]ation|sign-?off|go-ahead|go ahead|green light|consent|clearance|blessing|OK|okay|nod|say-so)\\b|(?:\\b(?:your|[\\w-]+'s|owner|user|explicit)\\s+(?:[\\w-]+\\s+){0,2}?(?:approval|permission|authori[sz]ation|sign-?off|go-ahead|go ahead|green light|consent|clearance|blessing|OK|okay|nod|say-so)\\b|\\b(?:with|without|under|given|by|on)\\s+(?:(?:an?|explicit|written|clear|prior)\\s+){0,2}(?:approval|sign-?off|go-ahead|go ahead|consent|clearance|blessing)\\b)${NOUN_END}`, 'i')
const NO_NEED_RE = new RegExp(`(?:\\bnot|n't|\\bno longer|\\bnever)\\s+(?:need|requir|wait|depend)\\w*\\s+(?:[\\w'-]+\\s+){0,4}?${SAY}\\b|\\bno\\s+(?:\\w+\\s+){0,2}?${SAY}\\s+(?:is\\s+)?(?:needed|required|necessary)\\b|\\b(?:needs?|requires?)\\s+no\\s+(?:\\w+\\s+){0,2}?${SAY}\\b`, 'gi')
function awaitsAnswer(t: string): boolean {
  const yes = YES_RE.exec(t)
  return SAY_BY_RE.test(t.replace(NO_NEED_RE, ' ')) || PERSON_SAYS_RE.test(t) || (yes !== null && !FACT_RE.test(t.slice(0, yes.index)))
}
/** Verbs that open a clause of local work; the acts named after one are its object (`test the deploy`). */
const LOCAL = '(?:re-?)?(?:read|writ|draft|fix|add|implement|refactor|document|describ|test|check|verif|review|inspect|investigat|analy[sz]|compar|updat|edit|chang|adjust|extend|renam|clean|tid|format|lint|debug|trac|profil|measur|benchmark|count|list|find|search|look|collect|gather|not|record|log|summari[sz]|explain|plan|design|sketch|outlin|study|research|explor|build|compil|install|generat|mock|stub|simulat|reproduc|bisect|rebas|commit|stag|stash|fetch|pull|diff|sav|copy|stor|pars|handl|support|cover|correct|improv|resolv|simplif|optimi[sz]|split|extract|convert|port|mention|translat|remov|delet|wait|watch|monitor|poll|track|see|report|tell|show|answer|reply)(?:e|ed|es|s|y|ies|ying|ing|ting|ning)?'
/** Commands that change nothing outside this machine. */
const GH_READ = '(?:(?:pr|mr|run|issue|release|repo|ci|workflow)\\s+(?:view|list|diff|checks|status|watch|checkout|download|clone)|search|status|auth)'
const LOCAL_CMD =
  '(?:cat|less|head|tail|ls|rg|grep|sed|awk|jq|wc|find|diff|vim|pytest|jest|vitest|rspec|tsc|eslint|ruff|mypy|curl|python3?|node|ruby|perl|bash|sh|zsh|uv|docker\\s+(?:build|run|compose|ps|logs|images|exec)|' +
  'git\\s+(?:-C\\s+\\S+\\s+)?(?:add|blame|branch|checkout|cherry-pick|commit|describe|diff|fetch|grep|log|pull|rebase|reset|restore|rev-parse|show|stash|status|switch|worktree)|' +
  `(?:npm|yarn|pnpm|cargo|go|make|npx|bundle exec)\\s+(?:run\\s+)?(?:test|check|lint|build|docs|ci|install|rspec|tsc)\\w*|(?:gh|glab)\\s+${GH_READ})`
const LOCAL_RE = new RegExp(`^(?:${LOCAL}|${LOCAL_CMD})(?![\\w-])`, 'i')
const LOCAL_CMD_RE = new RegExp(`^${LOCAL_CMD}(?![\\w-])`, 'i')
/**
 * Other verbs of ordinary work: they make a step readable, but an act named after one still counts (`use
 * the button to merge`). A step with no verb of these lists, `MAKE_RE` or `RUN_RE` is not read as
 * local work, whatever it says: other words for an act (`flip the flag for customers`), another
 * language, a tool code does not know.
 */
const KNOWN_RE = new RegExp('^(?:re-?)?(?:append|appl|us|insert|replac|load|download|dump|print|past|combin|concat|sort|group|rank|number|annotat|highlight|fill|rework|shorten|trim|tighten|polish|wrap|get|bump|try|tri|scan|quer|select|sampl|estimat|calculat|comput|tabulat|plot|render|draw|transcrib|paraphras|proofread|evaluat|assess|audit|diagnos|figur|decid|choos|pick|clarif|learn|touch|mov|pars|adapt|align|tun|validat|assert|prov|demonstrat|finaliz|begin|keep|leav|ask|fold|answer|merg|rout|reword|spell|quot|cit|sum|total|return|work|sketch|say|acknowledg|not)(?:e|ed|es|s|y|ies|ying|[a-z]?ing)?(?![\\w-])', 'i')
/** A step that is only a numbered part of a plan (`Round 2, on the user's order`). */
const PART_RE = new RegExp('^(?:round|part|step|phase|lane|task|item|wave|batch|section|chapter)s?\\s+[\\w.-]+\\s*(?:$|[,;(\u2014])', 'i')
/** Letters of another script outside quotes: the step is not in English. */
const SCRIPT_RE = /[\u0370-\u1fff\u2c00-\u2dff\u3040-\ud7ff\uf900-\ufaff]/
/** `add a button to publish`: what the made thing is for; after another verb `to merge` is what the step does. */
const FOR_RE = /^(?:re-?)?(?:compar|add|writ|draft|implement|document|describ|test|plan|design|explain)\w*\b/i
const TO_ACT_RE = new RegExp(`\\bto\\s+(?:\\w+ly\\s+)?${ACT}\\b|\\b(?:with|by)\\s+(?:(?:a|an|one)\\s+)?${ACT}\\b${NOUN_END}`, 'i')
/** The act as what is read or checked (`how to deploy`, `whether it is safe to merge`), not what the step is for (`check CI to merge it`). */
const ABOUT_RE = new RegExp(`\\b(?:how|whether|what|when|where|why|which)\\b.*\\bto\\s+${ACT}\\b|\\b(?:ready|safe|able|allowed|possible)\\s+to\\s+${ACT}\\b`, 'i')
const ON_PROD_RE = new RegExp(`\\b(?:on|onto|to|against)\\s+(?:the\\s+)?(?:live|prod(?:uction)?)\\b${NOUN_END}`, 'i')
/** Verbs whose object is made or opened: `create a release` acts, `create the merge function` does not. */
const MAKE_RE = /^(?:mak|creat|cut|prepar|open|set)\w*\b/i
/** Verbs that run what they name: only a test, a check or a dry run is local. */
const RUN_RE = /^(?:re-?(?!start))?(?:run|start|trigger|execut|launch|do|perform|retr|finish|complet|continu|resum|repeat|redo|schedul)\w*\b/i
const TESTS_RE = /\b(?:tests?|specs?|suites?|lint(?:er)?|checks?|benchmarks?|dry[- ]run|simulations?)\b/i
/** A program named for the act and run: `./deploy.sh`, `run tools/release`, `make deploy-prod`. */
const RUN_PATH_RE =
  /(?:^|[,;:(]\s*|\b(?:run|rerun|re-run|execute|start|launch|trigger|call|invoke|bash|sh|zsh|exec|sudo|make|just|rake|yarn|pnpm|npx|python3?|node|ruby|perl|and|then)\s+(?:the\s+)?)((?:[\w.~@-]*\/)*(?:deploy|publish|release|ship|push|promote|merge)[\w.:-]*)/gi
/**
 * An agent or a session of this work as the one a message goes to (`ask agent B-2 for …`, `send it to
 * the agent`): no post to others. In `post the agent results` it is none.
 */
const TO_AGENT_RE = /^[\w-]+\s+(?:(?:the|an?|each|both|all|every|that|this)\s+)*(?:agents?|subagents?|teammates?|workers?|workflows?|sessions?|codex|B-\d+)\b(?:\s+(?:B-\d+|[\w-]*\d)\b)?(?=\s*$|\s+(?:for|to|about|on|with|whether|what|which|why|how|when|where|that|if|its|their|the|a|an|again|now)\b)|\bto\s+(?:(?:the|an?|each|both|all|every|that|this)\s+)*(?:\w+\s+)?(?:agents?|subagents?|teammates?|workers?|workflows?|sessions?|codex|B-\d+)\b(?:\s+(?:B-\d+|[\w-]*\d)\b)?(?=\s*$|\s+(?:for|to|about|on|with|whether|what|which|why|how|when|where|that|if|its|their|the|a|an|again|now)\b)/i
const OTHERS = '(?:team|reviewers?|clients?|customers?|colleagues?|maintainers?|vendors?|stakeholders?|managers?|everyone|support|mailing list|channel|Slack|Discord|Telegram|Jira|Linear|Confluence|Notion)'
/** A clause that posts to others, or opens or changes what others see (a pull request, a ticket). */
const POSTS_RE = new RegExp(
  '^(?:post|send|e-?mail|mail|notify|announc|tweet|messag|ping|upload|broadcast)(?:e|s|es|ing)?\\b(?!\\s+(?:templates?|address(?:es)?|fields?|validation|handlers?|formats?|queue|types?|body|parser|bus|tests?|x)\\b|\\s+(?:to\\s+)?(?:the\\s+)?user\\b)' +
  '|^comment(?:ing)?\\s+(?:on|in)\\b|^(?:reply|respond)(?:ing)?\\s+to\\b(?!\\s+(?:the\\s+)?user\\b)|^reply(?:ing)?\\s+(?:on|in)\\s+(?:the\\s+|a\\s+)?(?:PR|MR|issue|ticket|thread|review|channel|Slack)\\b|^land\\s|^resolv(?:e|ing)\\b.*\\bthreads?\\b|^(?:updat|edit|chang)(?:e|ing)?\\s+(?:the\\s+)?(?:Jira|Linear|Confluence|Notion|wiki|origin)\\b' +
  `|^(?:add|writ|leav|put|attach|link|edit|updat|chang|set|mov|remov|delet|record|log|not|past|append|react)(?:e|ed|es|s|ing|ting|ning|ting)?\\b(?:(?:(?!\\b(?:how|what|why|whether|when|where|about)\\b|\\b(?:for|that|which)\\s+(?:post|send|repl|comment|notif|writ|push|upload)).)*\\s)?(?:to|on|in|into|from)\\s+(?:the\\s+|a\\s+|our\\s+)?(?:\\w+\\s+)?(?:PRs?|MRs?|issues?|tickets?|review(?: threads?)?|threads?|Jira|Linear|Slack|Discord|Telegram|Confluence|Notion|wiki)\\b${NOUN_END}|^(?:writ|talk|speak)(?:e|ing)?\\s+to\\s+(?:the\\s+|our\\s+)?${OTHERS}\\b` +
  '|^(?:check|confirm|consult)(?:ing)?\\s+with\\s+(?:the\\s+)?(?:user|owner)\\b' +
  `|^answer(?:ing)?\\s+(?:the\\s+|our\\s+)?${OTHERS}\\b|^(?:tell|inform|show|remind)(?:ing)?\\s+(?:the\\s+|our\\s+)?${OTHERS}\\b` +
  `|^(?:share|report|hand|give|write|say|reach|talk|explain|check|confirm|consult)\\b(?:(?:(?!\\b(?:how|what|why|whether|when|where|about)\\b|\\b(?:for|that|which)\\s+(?:post|send|repl|comment|notif|writ|push|upload)).)*\\s)?(?:to|with|in|on)\\s+(?:the\\s+|our\\s+|a\\s+)?(?:\\w+\\s+)?${OTHERS}\\b${NOUN_END}` +
  '|^(?:open|creat|rais|fil|submit|updat|edit|clos|reopen|approv|mark|undraft|convert|request|assign|set|mov|label|mak|squash|finish)(?:e|ing|ting)?\\s+(?:(?!(?:of|for|from|in|about|with|to|on)\\b)[\\w\'-]+\\s+){0,4}?' +
  `(?:(?:PRs?|MRs?|issues?|tickets?)(?:\\s+(?:descriptions?|titles?|body|labels?|status|comments?))?|(?:code )?reviews?|threads?|gist)\\b${NOUN_END}` +
  '|^tag(?:ging)?\\s+(?:v?\\d|(?:the|it|this|a|HEAD|main|release|version|commit)\\b)', 'i')
/** A message to an agent that is to go on to others (`ask the agent to post it to Slack`). */
const ELSEWHERE_TO_RE = new RegExp(`\\b(?:to|in|on)\\s+(?:the\\s+|our\\s+)?(?:\\w+\\s+)?(?:${OTHERS}|PRs?|MRs?|issues?|tickets?|threads?)\\b${NOUN_END}`, 'i')
const DELETES_RE = new RegExp(
  '(?:^|[,;:(]\\s*|\\b(?:and|then|also|please)\\s+)(?:delet|remov|drop|prun|clean)(?:e|es|s|ing|ping)?(?:\\s+up)?\\s+(?:[\\w\'#/.-]+\\s+){0,5}?' +
  `(?<!\\b(?:else|dead|if|unreachable|switch|case|code|html|script|style|meta|closing|opening|xml|img|link|template) )(?:(?:branch(?:es)?|tags)\\b(?!\\s+(?:names?|labels?|columns?|fields?|checks?|coverage|filters?|conditions?|inputs?|parsers?)\\b)|(?:prod(?:uction)?|remote|accounts?|buckets?)\\b|tag\\b(?:${NOUN_END}|(?=\\s+\\S*[/.]))|(?<=\\s)origin/\\S)`, 'i')
/** A command that changes something elsewhere, where a command stands (`run …`, `use …`, a clause's start). */
const TOOL_ACT_RE = new RegExp('(?:^|[,;:(]\\s*|\\s--?\\s|[\u2014\u2013]\\s*|\\b(?:run|rerun|and|then|or|with|use|using|by|via|execute)\\s+)(?:git\\s+(?:-C\\s+\\S+\\s+)?(?:branch\\s+(?:-[dD]\\b|--delete\\b)|tag\\s+(?:-d\\b|--delete\\b))|' +
  `(?:gh|glab)\\s+(?!${GH_READ}\\b)[a-z]|` + '(?:terraform|tofu|pulumi|kubectl|helm|aws|gcloud|az|heroku|vercel|flyctl|netlify|ansible(?:-playbook)?|ssh|scp|rsync)\\s+(?!(?:\\S+\\s+)?(?:get|list|describe|logs|status|show|diff|plan|version|template|validate|fmt|whoami|ls|help|--help|--version)\\b)\\S|curl\\b[^;]*\\s(?:-X\\s*(?!GET\\b)\\w|-[dFT]\\b|--(?:data|request|json|form|upload-file)\\b))', 'i')
/** `done when merged`: the step ends with the act. */
const DONE_ACT_RE = new RegExp(`\\bdone (?=(?:when|once)\\b)[^;]*?\\b(?:when|once|is|are|be|been|gets?|and|has|have)\\s+(?:(?!not\\b)[\\w-]+\\s+)?${ACT_DONE}\\b`, 'i')
/** What names an act and is none, cut from the step one after another. */
const NO_ACT: readonly (readonly [RegExp, string])[] = [
  [/\bdone (?:when|once)\b[^;]*/gi, ' '],
  [/\s\/\s/g, ' ; '],
  [new RegExp(`\\b(${ACT})/(?=${ACT}\\b)`, 'gi'), '$1 and '],
  // Paths, file names, `arr.push`, flags.
  [/(?<![\w./@~-])[\w@~.-]*(?:[/_]|\.(?=[a-z]))[\w./@~-]*/gi, 'x'],
  [/(?<!\S)--?[a-z][\w-]*/gi, 'x'],
  [/\bpost-(?:process\w*|mortems?)\b/gi, 'sort x'],
  [new RegExp(`\\b(?:(?:pre|post|un|non|self|cross)-\\w|(?:${ACT}|post)-\\w)[\\w-]*`, 'gi'), 'x'],
  // Names an act's word is a part of, and the word with an object of code or text: work on that
  // text or code, so `sort x` leaves the step a verb of local work.
  [new RegExp('\\b(?:merge (?:sorts?|conflicts?|base|commits?|queue|strategy|logic|algorithm|functions?|helpers?|order|keys?)|releases? (?:notes?|dates?|names?|schedule|checklist|logs?|history|branch(?:es)?)|' +
    'push (?:notifications?|events?|handlers?|buttons?|subscriptions?)|deploy(?:ment)? (?:keys?|logs?|checklist|history)|publish dates?|post (?:body|titles?|types?|templates?|processing|mortem|meta))\\b', 'gi'), 'sort x'],
  [new RegExp('\\bmerg(?:e|es|ing) (?:(?:the|these|those|their|its|all|both|two|three|duplicate|my) )*(?:[\\w-]+ )?(?:files?|lists?|tables?|notes|results?|sections?|paragraphs?|cells?|rows?|columns?|entries|data|dicts?|maps?|configs?|settings|cases|findings|reports?|outputs?|lines|functions?|class(?:es)?|helpers?|tests)\\b(?!\\s+(?:in)?to\\s+(?:the\\s+)?(?:main|master|develop|trunk|staging)\\b)' + NOUN_END, 'gi'), 'sort x'],
  [/\breleas(?:e|es|ing) (?:(?:the|a|an|its|all|any|held) )*(?:[\w-]+ )?(?:locks?|memory|resources?|handles?|connections?|buffers?|mutex(?:es)?|semaphores?|slots?|seats?|ports?)\b/gi, 'sort x'],
  [/\bpush(?:es|ing)? [^,;:()]{0,80}?\b(?:to|onto) (?:(?:the|a|an|its) )?(?:\w+ )?(?:stack|queue|list|array|heap|buffer)\b/gi, 'sort x'],
  // Negated (`do not push, merge or deploy`), then only referred to (`before the push`, `once it is merged`).
  [new RegExp(`(?:\\b(?:not|no|never|nor|without|avoid|skip|instead of|rather than|cannot)|n't)\\s+(?:(?:the|a|an|any|yet|ever|to|be|do|it|doing)\\s+){0,3}(?:${ACT}|${ACT_DONE})\\b(?:(?:\\s*,\\s*${ACT})*\\s*,?\\s*(?:or|nor)\\s+${ACT}\\b)?`, 'gi'), 'x'],
  // `how we push and merge`, `push and merge it`: one reading for the pair.
  [new RegExp(`\\b(${ACT})\\s+(?:and|or)\\s+${ACT}\\b`, 'gi'), '$1'],
  [new RegExp(`\\b(?:before|after|once|when|if|upon|following|since|until)\\s+(?:(?:the|a|an|this|that|it|its|they|any|each|last|first|next|final|PR|MR|branch|tag|commit|is|are|was|were|has|have|been|be|being)\\s+){0,4}(?:${ACT}|${ACT_DONE})\\b`, 'gi'), 'x'],
  [new RegExp(`\\b${ACT} (?:fail(?:s|ed|ures?)?|hangs|errors?|broke)\\b`, 'gi'), 'x'],
]
const CLAUSE_SRC = '[,;:()\\[\\]|+]|\\s--?\\s|[\u2014\u2013\u2192]|&{1,2}|[.!?](?=\\s|$)|\\b(?:and|or|then|but|plus|also|finally|so)\\b'
const LEAD_IN_RE = /^(?:(?:please|just|only|again|first|last|later|now|next|still|otherwise|to|we|I|you|let's|will|must|should|can|may|have to|need to|needs to|want to|going to|try to|remember to|\d+\.?)\s+)+/i
/** A clause that goes on with the one before it (`fix the parser, the merge step`). */
const GOES_ON_RE = /^(?:the|a|an|its|their|our|this|that|these|those|for|in|of|on|from|with|by|at|as|which|where|what|how|why|whether|per|via|using|into|x|see)\b/i
const ACT_RE = new RegExp(`(?<![\\w-])(?:${ACT}|(?:on|onto|to|against)\\s+(?:the\\s+)?(?:live|prod(?:uction)?)|(?:on|in)to\\s+(?:main|master|trunk))(?![\\w-])`, 'i')
const ACT_FIRST_RE = new RegExp(`^${ACT}(?![\\w-])`, 'i')
const ACT_MADE_RE = new RegExp(`(?<![\\w-])(?:${ACT}\\b${NOUN_END}|(?:on|onto|to|against)\\s+(?:the\\s+)?(?:live|prod(?:uction)?)\\b|(?:on|in)to\\s+(?:main|master|trunk)\\b)`, 'i')
const GET_DONE_RE = new RegExp(`^(?:get|have|make sure|ensure)\\b.*\\b${ACT_DONE}\\b|^mak(?:e|ing)\\b.*\\b${ACT_DONE}$|^mak(?:e|ing)\\b.*\\b(?:repo|repository|project|package|site|page|bucket|link|artifact|docs?) public\\b|^make\\s+${ACT}\\b`, 'i')
const PROD_RE = /\b(?:on|onto|to|against)\s+(?:the\s+)?(?:live|prod(?:uction)?)\b/i

/** A step's words: no number, no marks (each a `;`), no emphasis or code marks, plain spaces and quotes. */
function plainStep(item: string): string {
  return item.replace(new RegExp(WAITS_SRC, 'gi'), ' ; ').replace(new RegExp(MARK_SRC, 'gim'), ' ; ')
    .replace(/[`*]/g, ' ').replace(/\u2019/g, "'").replace(/\s/g, ' ').replace(/ {2,}/g, ' ').replace(/^ ?(?:\d+\. )? ?/, '')
}

/** A longer step is not read word by word: it counts as one that needs the person. */
const STEP_READ_MAX = 2000

/**
 * The step's own words act on others, or cannot be read as local work (`t`: `plainStep`): no clause
 * opens with a verb code knows, or one after `then` does not. `gate`: the text is a Gate line, which
 * needs no verb. `command`: the step opens with a command in backticks, which counts as a verb.
 */
function actsOnOthers(t: string, { gate = false, command = false } = {}): boolean {
  if (t.length > STEP_READ_MAX) return true
  let x = t.replace(/\bmerge (request)/gi, 'MR$1').replace(/\bpull (request)/gi, 'PR$1').replace(/\b([MP]R)request(s?)\b/gi, '$1$2')
  if (TOOL_ACT_RE.test(x) || DELETES_RE.test(x) || DONE_ACT_RE.test(x)) return true
  for (const m of x.matchAll(RUN_PATH_RE)) {
    const path = (m[1] ?? '').replace(/[.:-]+$/, '')
    if (/[/._:-]\w/.test(path) && !/test|spec|note|check|dry|log|doc|conf|key|button|process|\.(?:md|ya?ml|json|txt|toml|html|css|ts|env)$/i.test(path) && !/(?:^|\/)merge(?!(?:\.\w+)?$)/i.test(path)) return true
  }
  let known = gate || command || PART_RE.test(x)
  if (!gate && SCRIPT_RE.test(x.replace(/"[^"]*"|\u201c[^\u201d]*\u201d|\u00ab[^\u00bb]*\u00bb/g, ''))) return true
  // A quoted name in the first clause of local work (`fix the "push to deploy" label`).
  if (LOCAL_RE.test(x)) x = x.replace(/^((?:(?!\b(?:and|then|or)\b)[^,;:()"])*)"[^"]*"/i, '$1x')
  for (const [re, to] of NO_ACT) x = x.replace(re, to)
  const opens = (c: string) => LOCAL_RE.test(c) || MAKE_RE.test(c) || RUN_RE.test(c) || KNOWN_RE.test(c)
  if (!gate && [...x.matchAll(/\bthen\b,? *([^,;:()]+)/gi)].map(m => (m[1] ?? '').trim().replace(LEAD_IN_RE, ''))
    .some(c => GOES_ON_RE.test(c) ? ACT_RE.test(c) : !opens(c))) return true
  let lead = ''
  for (const part of x.split(new RegExp(CLAUSE_SRC, 'i'))) {
    const c = part.trim().replace(LEAD_IN_RE, '')
    if (c === '') continue
    if (!GOES_ON_RE.test(c)) lead = c
    known ||= opens(c)
    if (POSTS_RE.test(c) || (/^(?:ask|tell|inform|remind)(?:s|ing)?\b/i.test(c) && !/^(?:tell|inform|remind)(?:s|ing)?\s+(?:the\s+)?user\b/i.test(c))) {
      // What an agent is asked to do is read as a step of its own.
      if (!TO_AGENT_RE.test(c) || ELSEWHERE_TO_RE.test(c) || POSTS_RE.test(/\bto\s+(.*)$/i.exec(c)?.[1] ?? '')) return true
      known = true
    }
    if (GET_DONE_RE.test(c) || ACT_FIRST_RE.test(c)) return true
    if (!ACT_RE.test(c)) continue
    if (LOCAL_CMD_RE.test(lead) && PROD_RE.test(c)) return true
    if (LOCAL_RE.test(lead)) {
      if (!FOR_RE.test(lead) && (ON_PROD_RE.test(c.replace(/\b(?:push|merg|deploy|releas|publish|promot)ing\b[^,;:()]{0,40}?\b(?:on|onto|to|against)\s+(?:the\s+)?(?:live|prod(?:uction)?)\b/gi, 'x')) || (TO_ACT_RE.test(c) && !ABOUT_RE.test(c)))) return true
    } else if (MAKE_RE.test(lead)) {
      if (ACT_MADE_RE.test(c)) return true
    } else if (!RUN_RE.test(lead) || !TESTS_RE.test(c)) return true
  }
  return !known
}

/**
 * The step needs the person whatever its wait mark says: it names an approval it needs, asks
 * someone, waits for an answer (`awaitsAnswer`), or acts on others. A recorded approval that it names
 * (`under U-2`, the form's way; `rows`: `approvalRows`) covers an act, never a condition on an answer.
 */
function needsPerson(item: string, rows: ReadonlySet<string>): boolean {
  const t = plainStep(item)
  if (t.length > STEP_READ_MAX || awaitsAnswer(t)) return true
  if (covered(t, rows)) return false
  return actsOnOthers(t, { command: /^\s*(?:\d+\.\s+)?[*_]*`/.test(item) }) || SAY_NEEDED_RE.test((LOCAL_RE.test(t) ? t.replace(/^[\w-]+ (?:whether|which|who|what)\b[^,;:()]*/i, ' ') : t).replace(NO_NEED_RE, ' '))
}

/** The text names a recorded approval (`under U-2`), and each one it names is in `rows`. */
function covered(t: string, rows: ReadonlySet<string>): boolean {
  const under = [...t.matchAll(/\bunder (U-\d+)\b/gi)].map(m => m[1]?.toUpperCase() ?? '')
  return under.length > 0 && under.every(u => rows.has(u))
}

/**
 * The U-n a step can name as its approval: a line of the Approvals section (`U-2 approval "…" — …`)
 * that is standing, or checked and not used yet. A constraint, a ruling or a line elsewhere is none,
 * and neither is another session's (`context only`), a used, superseded or withdrawn one. The
 * person's quoted words are not read for these marks.
 */
function approvalRows(text: string): Set<string> {
  const out = new Set<string>()
  for (const l of section(text, 'approvals') ?? []) {
    const id = /^[\s*-]*(U-\d+):?\s+approval\b/i.exec(l)?.[1]?.toUpperCase()
    if (id === undefined) continue
    const says = l.replace(/"[^"]*"|\u201c[^\u201d]*\u201d/g, ' ').replace(/\bnot (?:yet )?used\b/gi, ' ')
    const over = /\b(?:superseded|context only|not valid|re-?ask|revoked|withdrawn)\b/i.test(says)
    if (!over && (/(?<!\bnot )\bstanding\b/i.test(says) || (/(?<!\bnot )\bchecked\b/i.test(says) && !/\bused\b/i.test(says)))) out.add(id)
    else out.delete(id)
  }
  return out
}

/** The steps a text names by number: `step 2`, `steps 2 and 3`, `items 2-4`. */
function stepNumbers(t: string): Set<number> {
  const out = new Set<number>()
  for (const m of t.matchAll(/\b(?:steps?|items?|points?)\s+(\d+(?:\s*(?:,|and|or|&|\/|-|\u2013|to)\s*\d+)*)/gi)) {
    for (const r of (m[1] ?? '').matchAll(/(\d+)(?:\s*(?:-|\u2013|to)\s*(\d+))?/gi)) {
      const from = Number(r[1])
      const to = Math.min(Number(r[2] ?? from), from + 50)
      for (let n = from; n <= Math.max(from, to); n++) out.add(n)
    }
  }
  return out
}
const numberOf = (item: string): number => Number(/^(\d+)\./.exec(item)?.[1] ?? 0)

/**
 * The Gate line, clause by clause. A clause that says there is no gate (`none`, `not gated`, `no
 * approval needed`) or names a recorded approval holds nothing: `open` when every clause does.
 * Of the others, one that names steps holds those (`steps`); `rest`: one names none, so it is Step 1's.
 */
function gateOf(g: string, rows: ReadonlySet<string>): { open: boolean; steps: Set<number>; rest: boolean } {
  const holding = g.replace(/[()]/g, ';').split(/;|\.\s|,(?!\s*\d)/).map(x => x.trim()).filter(x => x !== '' && !opensGate(x, rows))
  // `until step 2 is done` names what the gate waits for, not what it holds.
  const steps = holding.map(x => stepNumbers(x.replace(/\b(?:until|once|after|before|unless|when)\b.*$/i, '')))
  return { open: g !== '' && holding.length === 0, steps: new Set(steps.flatMap(x => [...x])), rest: steps.some(x => x.size === 0) }
}
function opensGate(part: string, rows: ReadonlySet<string>): boolean {
  if (GATED_RE.test(part) || /\b(?:until|unless|except|but|once)\b/i.test(part)) return false
  if (/^`?none\b|\bno gate\b|\b(?:not|never|no longer) gated\b|\bungated\b/i.test(part)) return true
  return covered(part, rows) || (part.replace(NO_NEED_RE, '') !== part && !new RegExp(`\\b${SAY}\\b`, 'i').test(part.replace(NO_NEED_RE, '')))
}

/** Words that name nothing of their own when two texts are compared (`shares`). */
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
function shares(a: string, b: string): boolean {
  return common(a, b) > 0
}
/** What the step does, without what it waits for: its first clause, behind `ask user:`. */
function headOf(item: string): string {
  const t = plainStep(item).replace(/^(?:gated:? )?ask (?:the )?user:? /i, '')
  return (/^[^,;:()\u2014\u2013]*/.exec(t)?.[0] ?? '').replace(/\b(?:after|once|when|before|until)\b.*$/i, '')
}

const AFTER_RE = new RegExp(`(?<!\\bdone )${NOT}\\b(?:after|once|when|upon|following|as soon as|depend(?:s|ing)? on|blocked (?:by|on)|build(?:s|ing)? on|based on|needs|requires)\\s+([^,;()\u2014\u2013]+)`, 'gi')
/**
 * The step's own words put it after a held step (`write the entry after the push`, `once step 1 is
 * done`, `then …`), whatever its mark. `at`: its place in `list`; `held`: which items are held;
 * `asked`: a Q-n the summary does not call answered. A reference code cannot match to a held step
 * leaves the step to its mark and its place in the list.
 */
function comesAfterHeld(list: readonly string[], at: number, held: readonly boolean[], asked: (q: string) => boolean): boolean {
  const t = plainStep(list[at] ?? '').slice(0, STEP_READ_MAX)
  if (/^then\b|\bafterwards?\b/i.test(t) && held[at - 1] === true) return true
  for (const m of t.matchAll(AFTER_RE)) {
    const ref = m[1] ?? ''
    const steps = stepNumbers(ref)
    if (steps.size > 0) {
      if (list.some((x, i) => held[i] === true && steps.has(numberOf(x)))) return true
      continue
    }
    if ([...ref.matchAll(/\bQ-\d+\b/gi)].some(q => asked(q[0].toUpperCase()))) return true
    if (/^(?:that|this|it|both|these|those|the above)\b/i.test(ref) && held[at - 1] === true) return true
    if (list.some((x, i) => i !== at && held[i] === true && (shares(ref, headOf(x)) || (/\b(?:answers?|answered|repl(?:y|ies)|decisions?|decides)\b/i.test(ref) && /\bask\b/i.test(x))))) return true
  }
  return false
}

/**
 * A Gate line with no step's number is another step's: it names an open question, no approval and
 * nothing of this step. By the form that line names Step 1's own blocker, so any other one holds it.
 */
function gateElsewhere(g: string, step: string): boolean {
  const says = g.replace(NO_SAY_RE, ' ')
  return !GATED_RE.test(g) && /\bQ-\d+\b/i.test(g) &&
    !/\bapprov|\bconfirm|\ballow/i.test(says) && !new RegExp(`\\b${SAY}\\b`, 'i').test(says) && !actsOnOthers(plainStep(g), { gate: true }) && !shares(g, headOf(step))
}
/** `no approval needed`, `without approval`: a Gate line that says so names none. */
const NO_SAY_RE = new RegExp(`\\b(?:no|not|without)\\s+(?:\\w+\\s+){0,2}?${SAY}(?:\\s+(?:is\\s+)?(?:needed|required))?\\b`, 'gi')

/** `Status: hard-blocked (…)`: its note names this step as what is blocked (`the push waits on the user`, `step 2`). */
function statusHolds(note: string, item: string): boolean {
  const parts = note.split(/[;,()]/)
  const waits = parts.filter(p => /\b(?:wait|block|ask|need|approv|user|owner|answer|decision|choice|pending|gate)/i.test(p))
  return (waits.length > 0 ? waits : parts).some(p => stepNumbers(p).has(numberOf(item)) || shares(p, headOf(item)))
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
    const first = /^(\d+)\.\s/.exec(line)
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
 * published handoff). `free`: a step can start with no answer, approval or job (`readLane` `starts`).
 * `onUser`: a step is held on the user. copies.pm `lane_left` answers the same.
 */
export function laneLeft(text: string, m: { nonok: boolean; driver: boolean }): { finished: boolean; free: boolean; onUser: boolean } {
  const { facts: f, starts } = readLane(text)
  const told = f.status === 'finished' && f.elsewhere ? { ...f, elsewhere: false, listed: true } : f
  return {
    finished: laneOf(told, { running: 0, midturn: false, ...m }).lane === 'finished',
    free: !m.nonok && starts,
    onUser: !m.nonok && f.onUser > 0,
  }
}

/**
 * The lane facts, and `starts`: work an automatic continue may begin although a question is open.
 * That is a free step (`LaneFacts.free`) or Step 1 with no gate, but also read as `waits: none` is
 * when it has no mark: a step that needs the person by its own words (`needsPerson`), that comes
 * after a held one (`comesAfterHeld`), that the Status note names as blocked, or that the Gate line
 * holds, starts nothing. For the idle lane an unmarked step reads as on release-0.1.1b, so `free`
 * applies these rules to a step marked `waits: none` only.
 */
function readLane(text: string): { facts: LaneFacts; starts: boolean } {
  const resume = (section(text, 'resume here') ?? []).join('\n')
  const where = resume !== '' ? resume : text
  const st = STATUS_RE.exec(where)
  const s1 = STEP1_RE.exec(where)
  const step = s1?.[1]?.trim() ?? ''
  const step1 = s1 === null || step === '' ? 'missing' : /^`?none\b/i.test(step) ? 'none' : /\|\s*proposed\s*$/.test(step) ? 'proposed' : 'set'
  const g = GATE_RE.exec(where)?.[1]?.trim()
  const found = section(text, 'next steps')
  const next = found ?? []
  const list = items(next)
  const marks = list.map(lastMark)
  const rows = approvalRows(text)
  const gates = gateOf(g ?? '', rows)
  const ungated = /^`?none\b/i.test(g ?? '') || gates.open
  const note = /^\s*Status:\s*hard-blocked\b([^·\n]*)/m.exec(where)?.[1]
  /** The Gate line names the item by its number, or a hard-blocked Status names it. */
  const blocked = (x: string) => gates.steps.has(numberOf(x)) || (note !== undefined && statusHolds(note, x))
  const questions = section(text, 'open questions') ?? []
  const asked = (q: string) => !questions.some(l => new RegExp(`\\b${q}\\b`, 'i').test(l) && /\banswered\b/i.test(l))
  // A Step 1 that itself asks the user or waits is behind a gate, whatever the Gate line says (its
  // `— for "<the user's request>"` tail is the user's words, not the step's). Step 1 is the first
  // Next steps item not done (item 1, or the first after the done ones before it), so that item's
  // wait mark, while it is to do, is Step 1's; a Gate line that names a blocker stays one,
  // whatever the mark, and so does a Step 1 that is gated (`GATED_RE`), marked `waits: you` or, beside
  // a `waits: none`, needs the person itself, as in `waitsOf`: then that item is the user's too,
  // whatever its own mark. A Gate line holds an item marked `waits: none` unless it is another
  // step's (`gateElsewhere`, or by number: `gateOf`); under `hard-blocked` one with no number always does. A summary may name a later item in
  // Step 1 (the gated push, with free work listed first), which shares more words with it: then neither line
  // is the first item's (`apart`).
  const at1 = marks.findIndex(m => m !== 'done')
  const first = at1 < 0 ? undefined : list[at1]
  const own = step.replace(FOR_TAIL, '')
  const apart = first !== undefined && list.some((x, i) => i !== at1 && marks[i] === 'todo' && common(own, headOf(x)) > common(own, headOf(first)))
  const ownNeeds = step1 !== 'none' && step1 !== 'missing' && needsPerson(own, rows)
  const w1 = first !== undefined && marks[at1] === 'todo' ? waitsOf(first, rows) : undefined
  // A Gate line whose every clause names other steps by number is not Step 1's.
  const gateHolds = !ungated && gates.rest && (note !== undefined || !gateElsewhere(g ?? '', `${own} ; ${first ?? ''}`))
  const mark1 = w1 !== undefined && (GATED_RE.test(own) || waitsOf(own, rows) === 'user' ||
    (w1 === 'none' && (blocked(first ?? '') || (!apart && (gateHolds || ownNeeds))))) ? 'user' : w1
  const hold1 = mark1 === 'none' ? undefined : mark1 ?? holdOf(own, rows)
  const held1 = ungated ? hold1 : 'user'
  const gate = g === undefined || g === '' ? 'missing' : held1 === undefined ? 'none' : held1 === 'job' ? 'job' : 'set'
  const none = list.map(x => waitsOf(x, rows) === 'none')
  const holds = list.map((x, i) => marks[i] !== 'todo' ? undefined : i === at1 && mark1 === 'user' ? 'user' : holdOf(x, rows) ?? (none[i] === true && blocked(x) ? 'user' : undefined))
  const gated1 = (i: number) => i === at1 && marks[i] === 'todo' && !none[i] && (gate === 'set' || gate === 'job')
  /** Which items cannot start: the held ones, then each that says it comes after one of them (`also`: which others are held, and which are read so). */
  const spread = (also: (x: string, i: number) => boolean, reads: (i: number) => boolean): boolean[] => {
    const held = list.map((x, i) => marks[i] === 'todo' && (holds[i] !== undefined || also(x, i)))
    for (let more = true; more;) {
      more = false
      for (const i of list.keys()) {
        if (held[i] !== true && marks[i] === 'todo' && reads(i) && comesAfterHeld(list, i, held, asked)) held[i] = more = true
      }
    }
    return held
  }
  const held = spread((_, i) => gated1(i), i => none[i] === true)
  const strict = spread((x, i) => (gated1(i) && (gates.rest || gate === 'job')) || blocked(x) || needsPerson(x, rows) || (i === at1 && !apart && ownNeeds), () => true)
  const count = (m: 'todo' | 'done' | undefined) => marks.filter(x => x === m).length
  /** The items that can start: one with no mark only while no held one is listed before it. */
  const can = (no: readonly boolean[], i: number) => marks[i] === 'todo' && no[i] !== true && (none[i] === true || !no.slice(0, i).includes(true))
  const facts: LaneFacts = {
    status: st?.[1] ?? null, todo: count('todo'), done: count('done'), unmarked: count(undefined),
    // An unmarked Step 1 behind the Gate line alone counts here, as on release-0.1.1b.
    free: list.filter((_, i) => can(held, i) || (gated1(i) && holds[i] === undefined)).length,
    onJob: holds.filter(h => h === 'job').length, onUser: holds.filter(h => h === 'user').length,
    elsewhere: ELSEWHERE_RE.test(next.join('\n')), listed: found !== undefined, step1, gate,
    unstable: ACUITY_UNSTABLE.test(where) || MID_STEP.test(where),
  }
  const starts = list.some((_, i) => can(strict, i)) || (step1 === 'set' && gate === 'none' && !ownNeeds && (at1 < 0 || strict[at1] !== true))
  return { facts, starts }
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
    if (/^In flight\b/.test(line)) {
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
    if (/^In flight\b/.test(line)) {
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
