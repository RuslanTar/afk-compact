// Keep-warm (setting `keep_warm_hours`, default 6, 0 = off). While the
// main session is idle and one of its own background jobs is still open (an agent, a workflow, a
// background shell), the plugin keeps the session's one-hour prompt cache warm with a hidden
// `$.model.fork` ping, so the turn the job's result opens reads the conversation from the cache
// instead of writing it again. At the cutoff it hands over to the idle path (idle.ts: the handoff
// turn or the plugin's idle compaction) while the cache is still warm: the decision model's policy
// "warm to H, then compact while warm" (the cutoff, deadline and limit-band stops with an
// agent, a workflow or a working teammate open compact from `idle_handoff_min_tokens` up, idle.ts
// `handOverIdle`; 14 days of real sessions; live probe PASS: a fork at +50 min read 228,161 cached
// tokens and wrote 9, and the wake at +70 min read the same 228,161 from cache;
// no Stop, UserPromptSubmit or turn event fired for the fork).
//
// One gap at a time, armed at every main turn end beside the idle timer (`armKeepWarm`):
// - The first ping is due 50 minutes after the start of the last cache-refreshing request (the last
//   main request, then each warm ping), always within 55; a ping that would start more than
//   58 minutes after it is not sent (the cache may have lapsed, and a late ping would write it all
//   again): warming ends for the gap (`missed`).
// - 0.1.14, a gap Claude Code's own idle compaction may take (`native-window`: its idle compaction
//   `on` or unreadable, the context at its idle minimum `compactMin` or more at the turn end, the
//   one-hour cache, and a main request seen in this load to anchor it; with none, a reload during
//   the turn, the anchor is the turn end, which may be minutes late, so 50 min stays): the first
//   ping is due at 55:15 instead. Claude Code arms one timer at each
//   main turn end and compacts such a conversation 54:00 after the last main request (never later
//   than 55:00, no retry); a ping does not move that timer, so a ping at 50 was wasted whenever it
//   fired (51 of 162 such gaps on one machine). At 55:15 a compaction done since the gap began
//   sends nothing: the gap stops `compacted`; one still under way puts the ping off a minute (busy,
//   as for any ping), so a compaction that then fails still leaves the gap its ping. Otherwise the ping goes out as any other,
//   with its retries a minute apart (56:15, 57:15) inside the 58-minute bound; a failed one whose
//   retry would pass that bound stops `deadline` with the hand-over, whether or not the 55.5-min
//   check is held yet (it fires 15 s or more after the first ping, `IDLE_CHECK_MS` from the turn
//   end, and a gap that warms holds it). Later pings keep the 50-minute cadence from the last warm one.
// - Warming starts, at the first ping or at an idle timer's fire, only for a main, non-headless
//   session, while a background job of this session is open, on the one-hour cache (Claude Code's
//   own TTL switch, else a five-hour or seven-day plan window reported: the idle path's reading,
//   so never the five-minute cache, whose break-even is under 2 h), and with no usage window it
//   can read stopping it (limits.ts; none reported: the session's own entries in the shared usage
//   record, with the other sessions' beside them; no own entry there: that guard is skipped). Plain user absence never warms
//   anything (that would spend usage on every absence). Nor a gap no idle path can take
//   over (`no-idle-path`): no idle record armed or held for the session (`idle_handoff_turn` and
//   `idle_compact` both off, or no kind at this context size), or `triggers` off (every idle path
//   refuses then); warming would run to the cutoff with nothing compacting after it. Every reason
//   a gap may not warm (this one, `no-jobs`, `near-limit`, `ttl-5m`, the cutoff, …) logs one stop
//   row for a gap that never warmed (`refuse`, once per gap, `refused: true`), so a status line
//   can say why keep-warm is off.
// - While it warms, the idle timer's handoff turn (49 min), its compaction (54 min) and the
//   55.5-min check wait (one `handoff_skipped {why: keep-warm}` row; idle.ts `fire`); the record
//   comes back to the idle path when warming stops with the cache still warm (`handOverIdle`).
// - Each ping reads its usage: a cache read share of the cached prefix below 0.5 is a `fork-miss`:
//   the fork read only the prefix every session shares. It means the main cache is cold (v0.1.7
//   probes on 2.1.319, 46 of 356 pings: the next main request within 55 min of a fork-miss missed
//   too, 17 of 17, reading the same count, the API naming `previous_message_not_found`; model,
//   effort and the history's shape were the same as for warm pings): warming stops for the gap
//   (`fork-miss`) with no hand-over, the held record dropped, and the idle path skips a compaction
//   or turn on that cold cache (`fork-miss`, idle.ts `compactGuards`, `laterChecks`) until the
//   session's next main request; no gap of the session warms again until then either (a new turn
//   changes the history; `blocked` turns such a gap `off` with its refused row).
//   `nothing-to-fork` with no request of the main session out (the engine keeps no snapshot to
//   fork: a host that keeps none, a `/clear`) will not change at a retry: warming stops
//   (`nothing-to-fork`) with the hand-over. While a
//   request is out (`nothing-to-fork` then), an API error or an abort cost nothing more: the ping
//   is tried again a minute later, within the 58-minute bound and never past the held record's own
//   deadline (idle.ts `heldDeadline`: the turn's 55.5 min, the compaction's 58 from the last warm
//   request): a retry that would pass it stops first (`deadline`) with the hand-over. A fork that
//   comes back past that deadline (a slow one) hands nothing over: `missed`, the record dropped.
// - A fork that read the cache (`warm`) but took over about 2 minutes, or came back past the last
//   warm request plus 58 minutes, is `late` (its ping row's result): the cache may have lapsed
//   meanwhile, so it counts for nothing and the gap stops `missed`, the record dropped. Only a
//   warm one: a slow `fork-miss` stays `fork-miss` (the main cache is cold), and a slow failure
//   (`api-error`, `aborted`, `error`, `nothing-to-fork`) keeps its class, its retry and its
//   hand-over as above.
// - It stops when a main turn starts (`turn`), the session ends or changes, a compaction ran since
//   the gap began (`compacted`, Claude Code's own idle one included), no background job is open
//   (`no-jobs`), the cache is not the one-hour one any more (`ttl-5m`), the main model or Claude
//   Code version changed since the gap began (`prefix-changed`: `/model` sends no request, and a
//   ping on the new prefix would write it all again), a usage window's rule stops it (`near-limit`:
//   90%, or a plan window's band with a job open, limits.ts),
//   or the cutoff came (`cutoff`: `keep_warm_hours` of cache hours since the gap began; a gap past
//   it before its first ping never warms), or no idle path is left (`no-idle-path`). Those but `turn`, `session-end`, `session-changed`,
//   `compacted`, `fork-miss` (the main cache is cold), `missed` (past the 58-minute bound: a sleep,
//   or the session busy to the end; or a fork back past the held record's deadline) and
//   `held-elsewhere` (another load adopted the record) hand the deferred idle record back.
// - `keepWarmGen` counts what disturbs a gap (a turn or prompt, the session's end, a new gap, a
//   stop); the ping timer's own re-arm does not bump it. Every step that awaits takes it first and
//   returns where it changed, and a gap's stop row waits for its start row. A prompt a hook drops
//   re-arms the timer (`resumeKeepWarm`), or, while a tick runs, leaves the gap to that tick; the
//   idle timer it cancelled runs again too (idle.ts `resumeIdle`), so the record `no-idle-path`
//   reads in the store still has its fire, and the hand-over a taker.
// Rows: `keep_warm_start {jobs, gap_s, hours, windows, ping_s}` (`windows`: the usage windows Claude
// Code reports; 0: none, so the near-limit guard reads the session's own entries in the usage
// record, and is skipped with none there; `ping_s`: the ping interval, which the cache state's
// `next_due_at` follows), one `keep_warm_ping {n, result, cache_read, cache_creation,
// since_s, gap_s, ms, status?}` per ping (after one `keep_warm_send {n, gap_s, since_s}` as it goes
// out: the cache state shows the ping pending until its result row), one `keep_warm_wait {n, gap_s, next_s, windows, rule}` per
// wait for a usage window's reset (`next_s`: the seconds to the ping then), one `keep_warm_stop {why, pings, gap_s, handover, windows?}`
// per gap that warmed or that was refused before warming (`refused: true`; `windows` on a `near-limit`
// stop: each window as `kind:percent`, idle.ts `limitWindows`). The ping state lives in this load;
// the idle record it holds stays in the store (idle.ts `holdIdle`), so a load that adopts it after
// a reload ends the warming (`reload`) and fires it at the next ping's due, while the cache is
// still warm.
import type { Deps, IdleEnv, RequestUsage } from './deps'
import type { Due } from './idle'
import { compactedSince } from './compact'
import { prefixRead } from './deps'
import { IDLE_CACHE_MS, IDLE_TICK_MS, handOverIdle, heldDeadline, heldHere, holdIdle, idleArmed, isBusy, limitFields, oneHourCache, releaseHeld, scaleOf } from './idle'
import { agentIds, notifiedTasks } from './lane'
import type { LimitNote, UsageFields } from './limits'
import { judge, limitCtx, noteOf, readingsNow, tierFields } from './limits'
import { log } from './log'
import { passive } from './record'

/** The next ping, after the start of the last cache-refreshing request (a share of the cache hour, test-seam-scaled). */
export const KEEP_WARM_PING_MS = 50 * 60000
/**
 * 0.1.14: the first ping of a `native-window` gap, after the start of the last main request:
 * 15 s past the last moment Claude Code's own idle compaction can start (54:00 plus its 60-s
 * lateness bound), so its dispatch is seen first (test-seam-scaled).
 */
export const KEEP_WARM_NATIVE_MS = (55 * 60 + 15) * 1000
/**
 * No ping starts later than this after it: 58 min, the idle path's lapse bound (idle.ts
 * IDLE_LAPSE_FRACTION of the cache hour; a literal here, as idle.ts and this module import each other).
 */
export const KEEP_WARM_LATEST_MS = 58 * 60000
/**
 * A warm fork that takes longer than this (about 2 minutes) is `late`, as is one that comes back past
 * the last warm request plus KEEP_WARM_LATEST_MS: the gap stops `missed`. Not test-seam-scaled: a
 * fork's own time is real time (under a small seam the scaled 58-minute bound comes first).
 */
export const KEEP_WARM_SLOW_MS = 2 * 60000
/** A ping that found a request in flight, an API error or an abort is tried again this much later. */
export const KEEP_WARM_RETRY_MS = 60000
/** A ping whose cache read share of the cached prefix is below this missed the main prefix (`fork-miss`). */
export const KEEP_WARM_COLD_SHARE = 0.5
/** The one user message of the fork: one word back, nothing read, every tool denied by the engine. */
export const KEEP_WARM_PROMPT = 'Reply with the single word OK.'
/**
 * Background task types not read from the Stop list: an agent or a teammate (counted live from the
 * agent list and its running loops, as lane.ts `NOT_UNIT`: the Stop list is only refreshed at the
 * next main Stop, so an agent that ended with no result turn yet would stay open there, and it
 * lists a teammate as `running` under a task id of its own while it waits idle), and the
 * kinds that only watch or wake (a Monitor, a cron).
 */
const NOT_JOB = /^(?:subagent|local_agent|teammate)$|monitor|cron/i
/** A teammate's Stop-list row: counted only when the agent list cannot be read (`openJobs`). */
const TEAMMATE = /^teammate$/i
/** A background task status that has ended. */
const ENDED = /^(?:completed|failed|killed|stopped|cancell?ed)$/i
/** A background shell: it may never end (a dev server, `tail -f`), so it opens no certain result turn. */
const SHELL = /^(?:shell|bash|local_bash)$/i

/**
 * One idle gap's keep-warm: `start` is the start of the gap (the last main request's start at the
 * turn end, or the turn end), `warm` the start of the last request that refreshed the cache
 * (`start`, then each warm ping), `next` when the next ping is due. `armed` until warming starts
 * (or `off` when it never may in this gap), `warming`, then `stopped`. `deferred` is the idle
 * timer's record this gap held back (idle.ts `fire`), handed back at a stop with a warm cache.
 */
export type KeepWarm = {
  sid: string
  start: number
  warm: number
  next: number
  phase: 'armed' | 'warming' | 'off' | 'stopped'
  pings: number
  deferred: Due | undefined
  /** The Claude Code version and main model at the gap's start (null: not read; that check is skipped). */
  cc: string | null
  model: string | null
  /** The `keep_warm_start` row's write while it runs: the gap's stop row waits for it. */
  startRow?: Promise<void>
  /** A tick of this gap is under way (its clock read, a ping): a dropped prompt arms no second timer beside it. */
  running?: boolean
  /** The `keepWarmGen` a prompt a hook dropped left while a tick ran: that tick goes on with the gap. */
  resumed?: number
  /**
   * The idle timer's record while its fire asks `keepWarmHolds` (a tombstone in the store by then):
   * a ping beside that fire still finds an idle path (`blocked`).
   */
  incoming?: Due
  /**
   * The gap turned `off` before its first ping in the limit band with a job open
   * (`near-limit`, rule `band`): the idle record that fires next goes back once as a job's
   * hand-over (a warm compaction from `idle_handoff_min_tokens` up), as at a stop of a warming gap.
   */
  bandJob?: boolean
  /** The last check's limit note (a reading at the limit that did not stop the ping), for its row. */
  note?: LimitNote
  /**
   * 0.1.14: why the first ping is due when it is (`native-window`: after Claude Code's own idle
   * compaction could have started; `default`: 50 minutes), and that due (`firstAt`).
   */
  first: FirstWhy
  firstAt: number
}

/** 0.1.14: the first ping's timing, on the gap's start row and on a refused stop row (`first_why`). */
export type FirstWhy = 'default' | 'native-window'

/**
 * The background tasks of the main session's last Stop (`background_tasks`), by id; `shells` the
 * shells among them; `teams` its teammate rows not ended, which count only while the agent list
 * cannot be read.
 */
export type BgTasks = { sid: string; ids: string[]; shells: string[]; teams?: string[] }

/**
 * Main `classic.Stop` (observe only): the in-flight background work its input lists, less the
 * kinds that only watch (a Monitor, a cron) and any ended one. A subagent's Stop is not read.
 */
export function noteBackground(s: Deps['state'], e: { session_id?: unknown; agent_id?: unknown; background_tasks?: unknown }): void {
  if (e.agent_id !== undefined && e.agent_id !== null) return
  if (!Array.isArray(e.background_tasks) || typeof e.session_id !== 'string') return
  const ids: string[] = []
  const shells: string[] = []
  const teams: string[] = []
  for (const t of e.background_tasks as unknown[]) {
    if (typeof t !== 'object' || t === null) continue
    const o = t as Record<string, unknown>
    if (typeof o.id !== 'string' || o.id === '' || ENDED.test(String(o.status ?? ''))) continue
    if (TEAMMATE.test(String(o.type ?? ''))) teams.push(o.id)
    if (NOT_JOB.test(String(o.type ?? ''))) continue
    ids.push(o.id)
    if (SHELL.test(String(o.type ?? ''))) shells.push(o.id)
  }
  s.bgTasks = { sid: e.session_id, ids, shells, teams }
}

/**
 * A prompt of another's (`prompt.submit`): the tasks a background-task notification reports ended
 * (lane.ts `notifiedTasks`) no longer count as open, whatever the last Stop's list still says.
 */
export function noteEndedTasks(s: Deps['state'], kind: string, text: string): void {
  if (kind !== 'task-notification') return
  for (const id of notifiedTasks(text)) s.endedTasks.add(id)
}

/**
 * The background jobs of this session open now: agent loops running and listed agents at work
 * (counted live; an idle teammate is no job), the last main Stop's other tasks, less any a
 * notification reported ended. With no agent list to read, the Stop list's teammates count, as
 * before idle teammates stopped counting (it cannot tell an idle one from one at work).
 */
export async function openJobs(d: Deps, sid: string, shells = true): Promise<number> {
  const ids = await agentIds(d, sid)
  const bg = d.state.bgTasks
  if (bg?.sid === sid) for (const id of bg.ids) if (shells || !bg.shells.includes(id)) ids.add(id)
  for (const id of d.state.endedTasks) ids.delete(id)
  return ids.size
}

/**
 * A job whose result turn is certain is open: an agent, a workflow or a teammate at work (a
 * background shell alone may never end). A read that throws counts as none.
 */
export async function resultJobOpen(d: Deps, sid: string): Promise<boolean> {
  try {
    return (await openJobs(d, sid, false)) > 0
  } catch {
    return false
  }
}

/**
 * Cancels the ping timer and bumps `keepWarmGen` (synchronous: safe before any await in a hook):
 * a step of the gap awaiting meanwhile returns, and a tick reading the clock re-arms nothing.
 */
export function cancelKeepWarmTimer(d: Deps): void {
  clearTimer(d)
  d.state.keepWarmGen++
}

/** The ping timer only (its own re-arm): the gap is not disturbed, so `keepWarmGen` stays. */
function clearTimer(d: Deps): void {
  d.state.keepWarmTimer?.cancel()
  d.state.keepWarmTimer = undefined
}

/** A turn, a prompt entering, a plugin turn or a compaction under way: no fork beside it. */
function busyNow(s: Deps['state']): boolean {
  return isBusy(s) || s.nativeCompacting > 0 || s.ownCompact !== undefined
}

const secs = (ms: number): number => Math.round(ms / 1000)

/**
 * Main `turn.complete`, after the idle timer is armed: a new gap. Nothing with `keep_warm_hours`
 * 0, in a headless load, or after the last gap handed over to the idle path until a turn not of
 * the plugin's own starts (the handoff turn that hand-over may submit opens no new warming).
 */
export async function armKeepWarm(d: Deps, sid: string, endAt: number): Promise<void> {
  const s = d.state
  cancelKeepWarmTimer(d)
  s.keepWarm = undefined
  if (d.cfg.keep_warm_hours <= 0 || s.headless || s.keepWarmSpent) return
  const gen = s.keepWarmGen
  const start = s.lastMainReqAt !== undefined && s.lastMainReqAt <= endAt ? s.lastMainReqAt : endAt
  const env = await d.idleEnv()
  const scale = scaleOf(env)
  // 0.1.14: no main request seen in this load (a reload during the turn): the turn end anchors the
  // gap, perhaps minutes after the request native counts from, so 55:15 may come too late.
  const anchored = s.lastMainReqAt !== undefined && s.lastMainReqAt <= endAt
  const first: FirstWhy = anchored && (await nativeWindow(d, env)) ? 'native-window' : 'default'
  const firstAt = start + (first === 'native-window' ? KEEP_WARM_NATIVE_MS : KEEP_WARM_PING_MS) * scale
  const kw: KeepWarm = {
    sid, start, warm: start, next: firstAt, phase: 'armed', pings: 0, deferred: undefined,
    cc: (await ccVersion(d)) ?? null, model: (await d.model()) ?? null, first, firstAt,
  }
  const now = await d.now()
  // A turn or prompt that came during these reads: no gap to arm.
  if (s.keepWarmGen !== gen) return
  s.keepWarm = kw
  tick(d, kw, now)
}

/**
 * 0.1.14: Claude Code's own idle compaction may take this gap at 54 minutes: it is `on` or
 * unreadable (not `vetoed`, not `compaction-off`), the context at the turn end is at its idle
 * minimum or more (`compactMin`, as native counts it; not the plugin's lower floor with a job
 * open), and the cache is the one-hour one. A context size or usage that cannot be read: no.
 */
async function nativeWindow(d: Deps, env: IdleEnv): Promise<boolean> {
  const n = await d.nativeIdle()
  if (n !== 'on' && n !== 'unknown') return false
  let u: Awaited<ReturnType<Deps['usage']>> | undefined
  try {
    u = await d.usage()
  } catch {
    return false
  }
  if (u?.tokens === undefined || u.tokens < env.compactMin) return false
  return oneHourCache(d, env, u)
}

const firstFields = (kw: KeepWarm): { first_due_s: number; first_why: FirstWhy } => ({ first_due_s: secs(kw.firstAt - kw.start), first_why: kw.first })

async function ccVersion(d: Deps): Promise<string | undefined> {
  try {
    return (await d.version()).version
  } catch {
    return undefined
  }
}

/**
 * A prompt entering that did not start a turn (dropped by a hook, or its submit threw): the ping
 * timer `prompt.submit` cancelled is armed again for the gap as it stands, at once (its tick reads
 * the clock; nothing awaited here). A tick under way (a ping out) goes on with the gap instead, so
 * no second timer, and no second fork, runs beside it.
 */
export async function resumeKeepWarm(d: Deps): Promise<void> {
  const s = d.state
  const kw = s.keepWarm
  if (!kw || (kw.phase !== 'armed' && kw.phase !== 'warming')) return
  if (kw.running) {
    kw.resumed = s.keepWarmGen
    return
  }
  if (s.keepWarmTimer !== undefined) return
  arm(d, kw, 0)
}

/** Ticks of at most a minute to the due, each re-reading the wall clock (as idle.ts `schedule`). */
function tick(d: Deps, kw: KeepWarm, now: number): void {
  arm(d, kw, Math.max(0, Math.min(kw.next - now, IDLE_TICK_MS)))
}

function arm(d: Deps, kw: KeepWarm, ms: number): void {
  const s = d.state
  clearTimer(d)
  const gen = s.keepWarmGen
  s.keepWarmTimer = d.after(ms, () => {
    s.keepWarmTimer = undefined
    if (s.keepWarmGen !== gen || s.keepWarm !== kw) return
    void step(d, kw, gen).catch(() => undefined)
  })
}

/**
 * One tick: the clock, then the ping when it is due. While it runs (`running`) a prompt a hook
 * dropped leaves the gap to it (`resumed`): the ping goes on as if undisturbed when nothing else
 * came since (`due`), and the tick arms the next one at its end if nothing armed one.
 */
async function step(d: Deps, kw: KeepWarm, gen: number): Promise<void> {
  const s = d.state
  kw.running = true
  kw.resumed = undefined
  try {
    const t = await d.now()
    if (s.keepWarmGen !== gen || s.keepWarm !== kw) return
    if (t < kw.next) return tick(d, kw, t)
    await due(d, kw, t, gen)
  } finally {
    kw.running = false
  }
  if (kw.resumed !== undefined && kw.resumed === s.keepWarmGen && s.keepWarm === kw && s.keepWarmTimer === undefined && (kw.phase === 'armed' || kw.phase === 'warming')) {
    arm(d, kw, 0)
  }
}

/**
 * No stop, the next ping waits for the usage windows that stop it to reset (`wait`, at that
 * moment); the windows, the rule and their readings go on its `keep_warm_wait` row.
 */
type Wait = { wait: number; windows: string[]; rule: string; usage: UsageFields }

/** A stop's reason, and what its row and its hand-over carry beside it (`stop`). */
type Block = { why: string; handover: boolean } & StopExtra

/**
 * Why this gap may not warm now, or undefined. `handover`: the cache is still warm, so a deferred
 * idle record goes back to the idle path; `windows` and `rule`: a `near-limit` stop's (idle.ts
 * `limitWindows`, limits.ts); `job`: a job whose result turn is certain is still open (an agent, a
 * workflow or a working teammate, not a background shell alone), so the hand-over compacts from
 * `idle_handoff_min_tokens` up. `wait`: no stop, the next ping waits for the usage
 * windows that stop it to reset, at that moment.
 */
async function blocked(d: Deps, kw: KeepWarm, now: number): Promise<Block | Wait | undefined> {
  const s = d.state
  const env = await d.idleEnv()
  const scale = scaleOf(env)
  if (d.cfg.keep_warm_hours <= 0 || s.headless) return { why: 'off', handover: true }
  // The person used another process last (record.ts): nothing goes on here.
  if (passive(s)) return { why: 'other-place', handover: false }
  if ((await d.sessionId()) !== kw.sid) return { why: 'session-changed', handover: false }
  if ((await compactedSince(d, kw.sid, kw.start)) !== undefined) return { why: 'compacted', handover: false }
  if (now - kw.warm > KEEP_WARM_LATEST_MS * scale) return { why: 'missed', handover: false }
  // The record this gap holds was adopted by another load (a reload while this one runs on): that load fires it.
  if (kw.deferred !== undefined && (await heldHere(d, kw.sid)) === undefined) return { why: 'held-elsewhere', handover: false }
  // A ping on this history missed the main prefix, and no main request came since: the main cache
  // is cold, so another would miss alike and nothing goes back to the idle path.
  if (forkMissed(s, kw.sid)) return { why: 'fork-miss', handover: false }
  if ((await openJobs(d, kw.sid)) === 0) return { why: 'no-jobs', handover: true }
  // G3a's reading (idle.ts compactGuards): another version or model since the gap began; a read that throws counts as changed.
  if ((kw.cc !== null && kw.cc !== (await ccVersion(d))) || (kw.model !== null && kw.model !== (await d.model()))) {
    return { why: 'prefix-changed', handover: true }
  }
  let u: Awaited<ReturnType<Deps['usage']>> | undefined
  try {
    u = await d.usage()
  } catch {
    u = undefined
  }
  if (!(await oneHourCache(d, env, u))) return { why: 'ttl-5m', handover: true }
  // limits.ts: a window at 90% or more stops warming, the hand-over then compacting only in
  // the band (a job with a certain result open, a fresh reading, the measured compaction change
  // fits below the cap: `rule` band, with the hand-over's job flag); no more pings in the band either.
  // When every such window resets before this gap's last ping moment (and the held record's
  // deadline), the ping waits for the reset instead of spending the last points. None reported: the
  // session's own entries in the usage record (limits.ts `readingsNow`); no reading at all:
  // this guard is skipped.
  const limits = u?.rateLimits ?? []
  let wait: Wait | undefined
  kw.note = undefined
  // Every reading of the windows, the session's own and the shared record's (limits.ts `judge`).
  const rs = await readingsNow(d, kw.sid, limits)
  if (rs.length > 0) {
    const c = await limitCtx(d, await resultJobOpen(d, kw.sid), now)
    const v = judge(rs, c)
    kw.note = noteOf(v)
    if (!v.ok || v.band) {
      const reset = v.reset
      const bound = Math.min(kw.warm + KEEP_WARM_LATEST_MS * scale, kw.deferred !== undefined ? heldDeadline(kw.deferred, kw.warm, scale) : Infinity)
      if (reset !== undefined && reset + retryMs(scale) <= bound) wait = { wait: reset + retryMs(scale), windows: v.windows, rule: v.rule, usage: v.usage }
      else return { why: 'near-limit', handover: true, windows: v.windows, rule: v.rule, usage: v.usage, ...(v.band ? { job: true } : {}) }
    }
  }
  // The hand-over compacts from idle_handoff_min_tokens up only with a job whose result turn is
  // certain open (`resultJobOpen`): a background shell alone (a dev server) may never end.
  if (now - kw.start >= d.cfg.keep_warm_hours * IDLE_CACHE_MS * scale) {
    return { why: 'cutoff', handover: true, ...((await resultJobOpen(d, kw.sid)) ? { job: true } : {}) }
  }
  // No idle path would take the gap over after the pings: no idle record armed or held for the
  // session (`incoming`: the one the idle timer's fire is asking about, a tombstone in the store by
  // then; `deferred`: the one this gap holds), or `triggers` off, which every idle path refuses.
  // Pings then could run to the cutoff with no compaction or handoff turn behind them. (A ping does
  // not keep Claude Code's own idle compaction from firing: its 54-min timer counts from the last
  // main request, which a fork is not.)
  if (!d.cfg.triggers || ((kw.incoming ?? kw.deferred) === undefined && !(await idleArmed(d, kw.sid)))) {
    return { why: 'no-idle-path', handover: true }
  }
  return wait
}

/**
 * An `armed` gap may not warm, for any reason `blocked` gives: it turns `off` with one
 * `keep_warm_stop {why, pings: 0, handover, refused: true}` row (no start row before it; a
 * `near-limit` one with its windows, rule and readings), once per gap (only an `armed` gap comes
 * here, and it is `off` before the row is written). `handover` is false but in the limit band with
 * a job open, where the idle record that fires next goes back as a job's hand-over (`bandJob`, `holds`).
 */
async function refuse(d: Deps, kw: KeepWarm, b: Block, now: number): Promise<void> {
  kw.phase = 'off'
  const band = b.why === 'near-limit' && b.job === true
  if (band) kw.bandJob = true
  await log(d, kw.sid, 'keep_warm_stop', {
    why: b.why, pings: 0, gap_s: secs(now - kw.start), handover: band, refused: true, ...firstFields(kw), ...(b.windows !== undefined ? { windows: b.windows } : {}),
    ...(b.rule !== undefined ? { rule: b.rule, ...(await tierFields(d)) } : {}), ...b.usage,
  })
}

/**
 * Warming starts for this gap: one `keep_warm_start` row (`windows` 0: Claude Code reports no usage
 * window, so the near-limit guard reads the usage record alone; `ping_s`: the ping interval, test-seam-scaled). True when nothing disturbed the gap meanwhile; false, with
 * nothing more to do, when a turn, a prompt or a stop came during its reads (the gap stays `armed`
 * with no row) or during its row's write (a stop then writes its row after this one). The first
 * ping and the idle timer's fire can begin the same gap at once: the one that finds it begun
 * already writes no second row, waits for that one's row and goes on as it does; one that finds
 * it `off` (the other's checks failed) writes nothing, and its caller, reading the phase, stops.
 */
async function begin(d: Deps, kw: KeepWarm, now: number): Promise<boolean> {
  const s = d.state
  const gen = s.keepWarmGen
  const moved = (): boolean => s.keepWarmGen !== gen || s.keepWarm !== kw
  let windows = 0
  try {
    windows = (await d.usage())?.rateLimits?.length ?? 0
  } catch {
    windows = 0
  }
  const pingS = secs(KEEP_WARM_PING_MS * scaleOf(await d.idleEnv()))
  if (moved()) return false
  const jobs = await openJobs(d, kw.sid)
  if (moved()) return false
  if (kw.phase === 'armed') {
    kw.phase = 'warming'
    kw.startRow = log(d, kw.sid, 'keep_warm_start', { jobs, gap_s: secs(now - kw.start), hours: d.cfg.keep_warm_hours, windows, ping_s: pingS, ...firstFields(kw) })
  }
  // Begun here, or by the other caller meanwhile: after its start row, while undisturbed (a gap
  // found `off`, the other's checks failing, writes nothing: the callers go on only while it warms).
  await kw.startRow?.catch(() => undefined)
  return !moved()
}

/**
 * idle.ts `fire`, after G1 and G2: true when this gap warms, so the idle timer's turn, compaction
 * or check waits (its record is kept here for the hand-over). An `armed` gap decides here when the
 * idle timer comes before the first ping (the 49-min turn). A compaction since the gap began ends
 * warming, and the idle path reads it as it does today (`native-fired`, `compacted`).
 */
export async function keepWarmHolds(d: Deps, rec: Due, now: number): Promise<boolean> {
  const kw = d.state.keepWarm
  if (!kw || kw.sid !== rec.sid) return false
  // While this decides, the record is an idle path a ping beside it sees (`no-idle-path` reads it);
  // once it returns the record is held here (`deferred`) or the idle path runs it now.
  kw.incoming = rec
  try {
    return await holds(d, kw, rec, now)
  } finally {
    if (kw.incoming === rec) kw.incoming = undefined
  }
}

async function holds(d: Deps, kw: KeepWarm, rec: Due, now: number): Promise<boolean> {
  const s = d.state
  const gen = s.keepWarmGen
  // A turn or prompt that came during a check (or a stop): nothing is held, and the idle path reads the session as it is (busy).
  const moved = (): boolean => s.keepWarmGen !== gen || s.keepWarm !== kw
  if (kw.phase === 'armed') {
    const b0 = await blocked(d, kw, now)
    // Waiting for a reset is no stop: the gap warms and holds the record meanwhile.
    const b = b0 !== undefined && 'wait' in b0 ? undefined : b0
    if (moved()) return false
    if (b !== undefined) {
      // The first ping may have begun warming meanwhile: its own next checks stop it, with its row.
      if (kw.phase === 'armed') await refuse(d, kw, b, now)
      if (kw.bandJob !== true) return false
    } else if (!(await begin(d, kw, now))) return false
    // Begun by the first ping meanwhile: held as well (begin waits for its start row).
  }
  // The band before the first ping (here or at that ping): one hand-over, with the job flag.
  if (kw.phase === 'off' && kw.bandJob === true) {
    kw.bandJob = false
    if (moved()) return false
    await handOverIdle(d, rec, kw.warm, now, true)
    return true
  }
  if (kw.phase !== 'warming') return false
  const c = await compactedSince(d, kw.sid, kw.start)
  if (moved()) return false
  if (c !== undefined) {
    await stop(d, kw, 'compacted', false, now)
    return false
  }
  kw.deferred = rec
  await holdIdle(d, rec, { due: kw.next, warm: kw.warm, start: kw.start, pings: kw.pings })
  return true
}

/**
 * A stop row's extra fields (`windows`, `rule`: a near-limit stop's; `usage`: its
 * windows' source and age) and a hand-over's job flag.
 */
type StopExtra = { windows?: string[]; rule?: string; usage?: UsageFields; job?: boolean }

/**
 * Warming ends for this gap: one `keep_warm_stop` row (only for a gap that warmed), and, with
 * `handover` and a deferred idle record, that record goes back to the idle path at once, anchored
 * at the last warm request (idle.ts `handOverIdle`; `job`: a job whose result turn is certain still open); the next gap then warms only after a turn
 * not of the plugin's own. With no hand-over the record it held is cleared, or with `keep`
 * (SessionEnd `other`) left in the store for the process that resumes the session.
 */
async function stop(d: Deps, kw: KeepWarm, why: string, handover: boolean, now: number, keep = false, x: StopExtra = {}): Promise<void> {
  const s = d.state
  if (s.keepWarm === kw) cancelKeepWarmTimer(d)
  const was = kw.phase
  kw.phase = 'stopped'
  if (was !== 'warming') return
  const rec = kw.deferred
  kw.deferred = undefined
  const back = handover && rec !== undefined
  // A stop that came while the start row is written (a turn starting then): its row comes after that one.
  if (kw.startRow) await kw.startRow.catch(() => undefined)
  await log(d, kw.sid, 'keep_warm_stop', {
    why, pings: kw.pings, gap_s: secs(now - kw.start), handover: back || (keep && rec !== undefined), ...(x.windows !== undefined ? { windows: x.windows } : {}),
    ...(x.rule !== undefined ? { rule: x.rule, ...(await tierFields(d)) } : {}), ...x.usage,
  })
  if (back && rec) {
    s.keepWarmSpent = true
    await handOverIdle(d, rec, kw.warm, now, x.job === true)
  } else if (rec) await releaseHeld(d, kw.sid, keep)
}

/**
 * A main turn starts (alive.ts `onTurnStart`) or the session ends (`session-end`): the gap's
 * warming stops with no hand-over (the idle timer is cancelled there too). A turn not of the
 * plugin's own lets the next gap warm again. `keep`: SessionEnd `other`, which keeps the idle
 * record for the next process (onSessionEnd), keeps the one this gap held too.
 */
export async function stopKeepWarm(d: Deps, why: 'turn' | 'session-end', ours = false, keep = false): Promise<void> {
  const s = d.state
  const kw = s.keepWarm
  cancelKeepWarmTimer(d)
  s.keepWarm = undefined
  if (why === 'session-end' || !ours) s.keepWarmSpent = false
  if (kw) await stop(d, kw, why, false, await d.now(), keep)
}

/** A ping's outcome from the fork's result (content-free: counts, a class, an HTTP status). */
type Outcome = { result: 'warm' | 'fork-miss' | 'nothing-to-fork' | 'api-error' | 'aborted' | 'error' | 'late'; read: number | null; created: number | null; status?: number }

const count = (x: unknown): number | null => (typeof x === 'number' && Number.isFinite(x) && x >= 0 ? x : null)

export function forkOutcome(r: unknown): Outcome {
  if (typeof r !== 'object' || r === null) return { result: 'error', read: null, created: null }
  const o = r as { isAnswered?: unknown; reason?: unknown; usage?: unknown; status?: unknown }
  const u = (typeof o.usage === 'object' && o.usage !== null ? o.usage : undefined) as Partial<RequestUsage> | undefined
  const read = count(u?.cache_read_input_tokens)
  const created = count(u?.cache_creation_input_tokens)
  if (o.isAnswered !== true) {
    if (o.reason === 'nothing-to-fork') return { result: 'nothing-to-fork', read, created }
    if (o.reason === 'aborted') return { result: 'aborted', read, created }
    if (o.reason === 'api-error') return { result: 'api-error', read, created, ...(typeof o.status === 'number' ? { status: o.status } : {}) }
    if (o.reason !== 'empty-reply') return { result: 'error', read, created }
  }
  const share = prefixRead(u as RequestUsage | undefined)
  return { result: share !== null && share >= KEEP_WARM_COLD_SHARE ? 'warm' : 'fork-miss', read, created }
}

/**
 * A ping is due: the checks, then one fork, its row, and the next due or the stop. `ours`: still
 * this gap's tick, undisturbed, or disturbed only by prompts a hook dropped meanwhile (step).
 */
async function due(d: Deps, kw: KeepWarm, now: number, gen0: number): Promise<void> {
  const s = d.state
  let gen = gen0
  const ours = (): boolean => {
    if (s.keepWarm !== kw) return false
    if (s.keepWarmGen !== gen && kw.resumed === s.keepWarmGen) gen = s.keepWarmGen
    return s.keepWarmGen === gen
  }
  const b = await blocked(d, kw, now)
  const scale = scaleOf(await d.idleEnv())
  // A turn that started meanwhile ends the gap as `turn` (alive.ts): no stop row or hand-over here.
  if (!ours()) return
  // A turn, a prompt arriving, a plugin turn or compaction under way: no fork, and no stop that
  // hands the record back beside it (the idle path would skip it as busy); a minute later. A stop
  // without a hand-over (`missed` at the 58-minute bound, among others) still ends the gap.
  const busy = busyNow(s)
  if (busy && (b === undefined || 'wait' in b || b.handover)) return again(d, kw, now, scale)
  if (b !== undefined && 'wait' in b) {
    // The usage windows that stop the ping reset before its last moment: the gap warms (or
    // goes on warming) and the ping comes then, the held record due with it.
    if (kw.phase === 'armed' && !(await begin(d, kw, now))) return
    if (kw.phase !== 'warming' || !ours()) return
    kw.next = b.wait
    // 0.1.8: the row says when the next ping is due, so the cache state (`cache`, helper
    // lib/cachestate.pm) shows the reset wait, not 50 minutes after the last warm request.
    await log(d, kw.sid, 'keep_warm_wait', {
      n: kw.pings, gap_s: secs(now - kw.start), next_s: secs(kw.next - now), windows: b.windows, rule: b.rule, ...(await tierFields(d)), ...b.usage,
    })
    if (!ours()) return
    if (kw.deferred !== undefined && (await heldHere(d, kw.sid)) !== undefined && ours()) {
      await holdIdle(d, kw.deferred, { due: kw.next, warm: kw.warm, start: kw.start, pings: kw.pings })
    }
    if (ours()) tick(d, kw, now)
    return
  }
  if (kw.phase === 'armed') {
    if (b !== undefined) return refuse(d, kw, b, now)
    // False when the gap moved meanwhile: nothing more here.
    if (!(await begin(d, kw, now))) return
  } else if (b !== undefined) return stop(d, kw, b.why, b.handover, now, false, b)
  if (kw.phase !== 'warming') return
  // 0.1.14: a compaction (Claude Code's own 54-min one, in a `native-window` gap) or a turn that
  // began during the reads above: no fork beside it, a minute later as above (one that then
  // completes stops the gap `compacted`; one that fails leaves the ping to go out).
  if (busyNow(s)) return again(d, kw, now, scale)
  // 0.1.11: the ping goes out (a status line shows it pending until its result row); a turn or a
  // prompt that came during this row's write: no fork.
  await log(d, kw.sid, 'keep_warm_send', { n: kw.pings, gap_s: secs(now - kw.start), since_s: secs(now - kw.warm) })
  if (!ours() || kw.phase !== 'warming') return
  // The main requests before the fork: one that comes while it runs already changed the history.
  const reqs = s.mainReqs
  // The fork's own time, for the 2-minute bound: from just before it (the checks above take time too).
  const tf = await d.now()
  // 0.1.14: a compaction or a turn that began during the send row or the clock read: no fork beside
  // it (no await between this check and the fork), a minute later.
  if (busyNow(s)) return again(d, kw, now, scale)
  let r: unknown
  try {
    r = await d.fork(KEEP_WARM_PROMPT)
  } catch {
    r = undefined
  }
  const t1 = await d.now()
  const o0 = forkOutcome(r)
  // Set even when the gap moved meanwhile (a prompt a hook then drops resumes this gap): its next check stops it.
  if (o0.result === 'fork-miss') s.keepWarmForkMiss = { sid: kw.sid, reqs }
  // 0.1.11: a warm fork that took over about 2 minutes, or came back past the 58-minute bound of
  // the last warm request, is `late`: its cache may have lapsed meanwhile, so it counts for nothing.
  // Any other class stays as it is: a fork-miss is cold whatever its time, and a failure keeps its
  // retry and hand-over below.
  const slow = t1 - tf > KEEP_WARM_SLOW_MS || t1 > kw.warm + KEEP_WARM_LATEST_MS * scale
  const o: Outcome = o0.result === 'warm' && slow ? { ...o0, result: 'late' } : o0
  const live = ours() && kw.phase === 'warming'
  const since = now - kw.warm
  // A warm ping into the gap undisturbed: the gap counts from it at once (a turn starting during
  // its row stops the gap with it counted).
  if (o.result === 'warm' && live) {
    kw.pings++
    kw.warm = now
    kw.next = now + KEEP_WARM_PING_MS * scale
  }
  await log(d, kw.sid, 'keep_warm_ping', {
    n: kw.pings, result: o.result, cache_read: o.read, cache_creation: o.created,
    since_s: secs(since), gap_s: secs(now - kw.start), ms: t1 - now, ...(o.status !== undefined ? { status: o.status } : {}),
    ...(await limitFields(d, kw.note)),
  })
  // Disturbed during the row (a prompt entering and still pending): no next step here, nor a retry
  // or a stop; the prompt's turn, or `resumeKeepWarm` once a hook drops it, takes the gap on.
  if (!live || !ours()) return
  if (o.result === 'warm') {
    // The held record follows: due at the next ping, anchored at this one (a reload fires it then).
    if (kw.deferred !== undefined && (await heldHere(d, kw.sid)) !== undefined && ours()) {
      await holdIdle(d, kw.deferred, { due: kw.next, warm: kw.warm, start: kw.start, pings: kw.pings })
    }
    if (!ours()) return
    tick(d, kw, t1)
    return
  }
  // A hand-over only while the held record can still fire on a warm cache: a fork that came back
  // past its deadline (a slow one) ends the gap `missed`, with the record dropped.
  // A late fork ends the gap `missed`, with no hand-over and the held record dropped.
  if (o.result === 'late') return stop(d, kw, 'missed', false, t1)
  const pastDeadline = kw.deferred !== undefined && t1 > heldDeadline(kw.deferred, kw.warm, scale)
  const handOver = (why: string, job = false): Promise<void> => (pastDeadline ? stop(d, kw, 'missed', false, t1) : stop(d, kw, why, true, t1, false, { job }))
  // No more pings in this gap: `fork-miss`, the main cache is cold (the fork read only the shared
  // prefix), so nothing goes back to the idle path, whose compaction or turn would read it cold too
  // (it skips `fork-miss` until the next main request, `forkMissed`); `error`, a fork the engine
  // refused (a hook's deny), with the hand-over.
  if (o.result === 'fork-miss') return stop(d, kw, 'fork-miss', false, t1)
  if (o.result === 'error') return handOver('error')
  if (!busyNow(s)) {
    // No request of the main session out: there is no snapshot to fork, and a retry finds none either.
    if (o.result === 'nothing-to-fork') return handOver('nothing-to-fork')
    // The held record goes back while it can still fire, rather than be dropped at `missed`; the
    // job flag only with a job whose result turn is certain open, as at the cutoff.
    // 0.1.14: in a `native-window` gap the 55.5-min check may not be held yet when the last retry
    // inside the 58-minute bound fails (it fires 55.5 min after the turn end, which can come later
    // than the last request's start): the gap stops `deadline` all the same, so that check, when it
    // fires, runs on its own instead of being held and dropped at `missed`.
    const last = kw.deferred !== undefined
      ? t1 + retryMs(scale) > heldDeadline(kw.deferred, kw.warm, scale)
      : kw.first === 'native-window' && t1 + retryMs(scale) > kw.warm + KEEP_WARM_LATEST_MS * scale
    if (last) {
      const job = await resultJobOpen(d, kw.sid)
      if (!ours()) return
      return handOver('deadline', job)
    }
  }
  return again(d, kw, t1, scale)
}

/**
 * A fork-miss of this session with no main request since (`mainReqs` unchanged from before that
 * fork): the main cache is cold until the next main request writes it again.
 */
export function forkMissed(s: Deps['state'], sid: string): boolean {
  const m = s.keepWarmForkMiss
  return m !== undefined && m.sid === sid && m.reqs === s.mainReqs
}

const retryMs = (scale: number): number => Math.max(1000, KEEP_WARM_RETRY_MS * scale)

/** Try the ping again a minute later (test-seam-scaled); past the 58-minute bound the next tick stops `missed`. */
function again(d: Deps, kw: KeepWarm, now: number, scale: number): void {
  kw.next = now + retryMs(scale)
  tick(d, kw, now)
}
