// mod-alive.json: plugin core, whole-file write at `session.start` and at every
// main `turn.start`, under the current session id, whatever the `watcher` setting. pid and its
// start time come from one helper call (`ident`), cached for the load.
import type { Deps } from './deps'
import { claimTurn, isHuman } from './deps'
import { cancelBoundary } from './boundary'
import { versionCanary } from './canary'
import { effective, recheckThresholds } from './config'
import { clearHalt, legacyState } from './cont'
import { onHandoffTurnStart } from './handoff-turn'
import { handoffTurnClose } from './helper'
import { cancelIdle, cancelIdleTimer, loadIdle } from './idle'
import { cancelKeepWarmTimer, stopKeepWarm } from './keepwarm'
import { PAUSE_TICK_MS, loadAuto, newAuto, noteOpen, sessionEnds, tellEnd, tellTurn } from './pause'
import { look } from './record'
import { ensureIdent, log, markHeadless, stamp } from './log'
import { claimedElsewhere, dropOwed, logOutcome, settleRecords } from './resume'
import { showNotice } from './notice'
import { shadowPluginSide } from './shadow'
import { restartClaim, restartInterrupt, restartOnEnd } from './restart'

export async function writeAlive(d: Deps, sid: string, turnId: string | null): Promise<void> {
  const p = await d.paths()
  if (!p) return
  const id = d.state.ident ?? { pid: null, pid_lstart: null }
  const rec = { pid: id.pid, pid_lstart: id.pid_lstart, load_id: d.state.loadId, turn_id: turnId, ts: await stamp(d, await d.now(), false) }
  await d.write(`${p.watch}/${sid}/mod-alive.json`, JSON.stringify(rec) + '\n')
}

/**
 * Once per load, before any handler acts: the Claude Code version, the effective thresholds
 * (`config_effective` and its rows), the session's record of automatic work (its halt mode, and what
 * waits: pause.ts) and the idle record.
 * One run for the load: every caller waits for the same run, so none acts on a load whose halt
 * mode or idle record is not read yet (the caller that started it sees its failure; the others go
 * on). The thresholds are a part of their own, read beside the loads.
 * `inContext`: called from prompt.context, which waits for the loads only, never for the
 * thresholds. Their compaction window comes from the context breakdown, and that read waits for
 * the context build, which waits for this hook: on `claude --resume` Claude Code builds the first
 * message's context at start-up, and a prompt.context that waited for that read never returned
 * (the resumed session made no request).
 */
export async function prepare(d: Deps, opts: { inContext?: boolean } = {}): Promise<string> {
  const s = d.state
  const { session } = s.auto
  const sid = await d.sessionId()
  let own: LoadInit | undefined
  if (s.init === undefined) {
    own = startInit(d, sid)
    s.init = { loads: own.loads.catch(() => undefined), thresholds: own.thresholds.catch(() => undefined) }
  }
  const init = own ?? s.init
  await init.loads
  // The person left it meanwhile: it is not opened again. The next conversation opens with its first event.
  if (s.auto.session !== session) return sid
  // Another session id in this load (a `/clear`, a resume in place): its own record. One that could
  // not be read is read again.
  if (s.auto.sid !== sid || (!s.auto.ready && s.auto.loading === undefined)) void startAuto(d, sid)
  await s.auto.loading
  if (opts.inContext !== true) await init.thresholds
  return sid
}

type LoadInit = { loads: Promise<unknown>; thresholds: Promise<unknown> }

/**
 * The session's record, read for `sid`: once per session id in this load. When a read or the helper
 * fails, the next event reads it again, and so does a timer (the session may be idle).
 */
function startAuto(d: Deps, sid: string, first: Promise<void> = Promise.resolve()): Promise<void> {
  const s = d.state
  if (s.auto.sid !== sid) {
    // A message sent in the moment of a `/clear` may have opened the session again that was left: it ends.
    const left = s.auto.sid ?? s.auto.stray
    if (left !== undefined && left !== sid) void tellEnd(d, left, 'resume').catch(() => undefined)
    // What the old session's record has not heard of is still told.
    const { session, person, leaving, steps, untold, telling, handed, dialogs, calls, theirs, draft, bare } = s.auto
    Object.assign(s.auto, newAuto(), { sid, session, person, leaving, steps, untold, telling, handed, dialogs, calls, theirs, draft, bare })
    s.halt = { active: false, reason: null }
  }
  const own = s.auto.session
  const run = first.then(() => loadAuto(d, sid, () => legacyState(d, sid))).catch(() => false).then(ok => {
    if (s.auto.session !== own || s.auto.sid !== sid) return
    s.auto.ready = ok
    s.auto.loading = undefined
    if (!ok) {
      d.after(PAUSE_TICK_MS, () => {
        if (s.auto.session === own && s.auto.sid === sid && !s.auto.ready) s.inflight = prepare(d).catch(() => undefined)
      })
    }
  })
  s.auto.loading = run
  return run
}

/** The load's one init run: the version first, then the thresholds beside the two records. */
function startInit(d: Deps, sid: string): LoadInit {
  const s = d.state
  const version = d.version().then(
    v => {
      s.ccVersion = v.version
    },
    () => {
      s.ccVersion = null
    },
  )
  return {
    thresholds: version.then(() => effective(d, sid)),
    loads: startAuto(d, sid, version).then(() => loadIdle(d, sid)),
  }
}

/**
 * Mod `session.start`: pid cache, liveness, C1, the policy and session rows.
 * `interactive` is the event's `isInteractive`: false (`claude -p`, the Agent SDK) marks the load
 * headless before anything is armed, with its `headless` row after the `session` row.
 */
export async function onSessionStart(d: Deps, interactive?: boolean): Promise<void> {
  if (interactive === false) d.state.headless = true
  await ensureIdent(d, await d.sessionId())
  const sid = await prepare(d)
  await writeAlive(d, sid, null)
  await versionCanary(d, sid)
  const pol = await d.policy()
  await log(d, sid, 'policy', { mods_managed_only: pol.mods_managed_only, hooks_managed_only: pol.hooks_managed_only })
  // The first-run notice, once per install (the helper's O_EXCL marker).
  await showNotice(d, sid)
  // The `session` row's fields; unknown values are null, never omitted.
  await log(d, sid, 'session', {
    phase: 'start', source: null, reason: null, mod_loaded: true, previous_session_id: null, lineage_reason: null,
    pid_lstart: d.state.ident?.pid_lstart ?? null,
  })
  if (d.state.headless) await markHeadless(d, sid, 'session-start')
  // The carry note of a restart this session made, and the reports.
  try {
    await restartClaim(d, sid)
  } catch {
    // no claim: the note stays for a later load (or ages into not-confirmed)
  }
}

/**
 * Main `turn.start`: cancels the boundary and pre-idle timers, clears halt on a human-origin
 * turn, starts or cancels the handoff turn, writes liveness.
 */
export async function onTurnStart(d: Deps, turnId: string, text = ''): Promise<void> {
  const s = d.state
  // Before any await: a handoff-turn timer that is awaiting the helper must see this turn, and
  // our pending submit is claimed by its own turn (a user prompt that
  // entered beside it starts a turn of the user's, which leaves our submit pending).
  cancelBoundary(d)
  cancelIdleTimer(d)
  cancelKeepWarmTimer(d)
  s.mainTurnRunning = true
  // Claude Code may run our headless `/compact` inside a turn: that turn's end is not a turn end
  // to compact at (boundary.ts), or a /compact that did not compact would repeat on its own.
  s.ownCompactTurn = s.ownCompact !== undefined && /^\/compact\b/.test(text.trim())
  // With another prompt entering beside ours, a turn whose text is
  // more than ours may carry that prompt too; such a turn is never aborted.
  const otherEntering = s.foreignPrompts > 0
  const sent = s.ourSubmitText
  const cont = s.auto.sent
  const ours = claimTurn(s, text)
  const alone = ours && (!otherEntering || text.trim() === (sent ?? '').trim())
  const human = !ours && isHuman(s.turnOrigin)
  s.auto.turn = ours && cont ? { calls: 0 } : undefined
  s.auto.was = undefined
  // A handoff turn of the plugin's changes nothing of what the person made of the turn before it.
  const { led } = s.auto
  if ((!ours || cont) && led !== turnId) {
    s.auto.led = undefined
    s.auto.wrote = false
  }
  s.auto.restoredTurn = false
  if (human) s.auto.theirs = true
  s.auto.bare = human ? 'person' : ours ? 'auto' : undefined
  s.auto.lane = undefined
  s.auto.next = undefined
  s.auto.local = undefined
  // A turn took over; an in-flight respawn is cancelled first.
  if (s.restart !== undefined) await restartInterrupt(d)
  await ensureIdent(d, await d.sessionId())
  const sid = await prepare(d)
  // A prompt that an earlier load gave to Claude Code, which held it (a menu): its name tells.
  const named = ours || human ? undefined : s.auto.rec.sends.find(x => text.includes(`[${x.id}]`))
  // A new session id in a headless load (after a `/clear`): its own `headless` row.
  if (s.headless && s.headlessSid !== sid) await markHeadless(d, sid, 'same-load')
  // This turn's work belongs to the generation of now: a person's act in another load since is known.
  // One that cannot be read now is judged when it can (record.ts `known`).
  s.auto.genAsk = (await look(d, sid)) === 'failed'
  if (!s.auto.genAsk) s.auto.gen = s.auto.rec.gen
  s.turnSeq++
  s.turnId = turnId
  s.nudgedThisTurn = false
  s.askedThisTurn = false
  s.askTimedOut = undefined
  s.askPersonSince = false
  s.resumeAfter = false
  s.lastCycle = null
  // A published handoff names only a compaction before the next main turn.
  s.published = undefined
  await cancelIdle(d, sid)
  // Keep-warm: a main turn ends the gap's warming; one not of the plugin's own lets the next gap warm.
  await stopKeepWarm(d, 'turn', ours)
  if (!ours) s.nudgeNonce = undefined
  // Only a person's prompt clears halt; a task notification, a scheduled trigger, a
  // peer or another plugin does not (our own submits never did). It also ends the idle episode.
  if (human) {
    // Question carry: a person's prompt is their answer, or replaces the question.
    s.openQuestion = undefined
    await clearHalt(d, sid)
    s.idleEpisode = undefined
    s.publishedSinceHuman = false
  }
  const came = human ? undefined : named ?? s.auto.rec.sends.find(x => !ours && text.includes(`[${x.id}]`))
  if (came !== undefined) s.auto.bare = 'auto'
  // Whose turn this is nobody can say (a reload came while its prompt waited): no other process sends over it.
  else if (!ours && s.turnOrigin === undefined) s.auto.theirs = true
  if (came?.kind === 'handoff') {
    s.auto.was = came.why ?? 'idle'
    s.auto.led ??= led ?? (came.led === 1 ? came.id : undefined)
    s.nudgedThisTurn = true
  } else if (came !== undefined) s.auto.turn = { calls: 0 }
  // A continue that waited gives way to any turn; a pause outlasts one no person started.
  if (s.auto.turn !== undefined) tellTurn(d, sid, turnId, 'continue')
  else if (ours || s.auto.was !== undefined) tellTurn(d, sid, turnId, 'handoff', s.auto.was ?? s.handoffTurn?.reason ?? null)
  else tellTurn(d, sid, turnId, human ? 'person' : 'other')
  noteOpen(d)
  await onHandoffTurnStart(d, sid, ours, turnId, alone)
  // Before this turn's first nudge check: a model switched since the last turn has its own window.
  await recheckThresholds(d)
  await writeAlive(d, sid, turnId)
}

/**
 * Mod `session.end`, any reason: cancels the boundary and pre-idle timers, takes
 * the pending resume block out of the load, turns off the auto-continue and closes an open
 * handoff turn, so nothing the ended session scheduled is submitted into the next conversation
 * after a `/clear`. The block is dropped (`mod_outcome resume: dropped:session-end`) on a `/clear`
 * or when it has no record on disk, and a `/clear` drops a record an earlier process left for
 * the ended session id too; any other end keeps its record for a `claude --resume` of the same
 * session id (AT-RP-01: no row yet, the block has not settled) unless another channel already
 * delivered it (its `delivered:<channel>` row settles the record). The persisted idle due is
 * forgotten too, except at reason `other` (a `claude respawn`, a signal, a `-p` run done, as a
 * probe showed): no `/exit`, `/clear`, resume or logout ended it, so a process that resumes it
 * under its id before the due re-arms it (loadIdle), as after a supervisor move.
 */
export async function onSessionEnd(d: Deps, endedSid: string, reason?: string): Promise<void> {
  const s = d.state
  sessionEnds(s)
  cancelBoundary(d)
  cancelIdleTimer(d)
  cancelKeepWarmTimer(d)
  // A prompt.context call that waits for our own compaction's block answers with none.
  dropOwed(s)
  // The launch note's `go` (or cancel) is the first awaited action.
  await restartOnEnd(d, reason)
  // What waits, its pause and its evidence end with the session, but at `other`: the next process
  // goes on with them (pause.ts `loadAuto`). A process the person did not use last ends alone.
  await tellEnd(d, endedSid, reason)
  s.resumeAfter = false
  s.lastCycle = null
  s.idleAgain = undefined
  // Question carry: the next conversation never gets this one's open question.
  s.openQuestion = undefined
  s.askTimedOut = undefined
  s.askPersonSince = false
  const h = s.handoffTurn
  s.handoffTurn = undefined
  if (h && h.phase !== 'running') shadowPluginSide(d, h, 'cancelled')
  const pend = s.pending
  s.pending = undefined
  // A later `/resume` of a session id in this process looks for its armed record again.
  s.restoreChecked = undefined
  s.restoreClosed = undefined
  if (reason === 'other') d.state.idleDueSid = undefined
  else await cancelIdle(d, endedSid)
  // The next conversation in this load reads its own record (`startAuto`).
  s.halt = { active: false, reason: null }
  s.auto.lane = undefined
  s.auto.asks = false
  s.auto.asksHead = false
  s.auto.noted = false
  // SessionEnd `other` keeps the idle record for the next process, the one a warming gap holds too.
  await stopKeepWarm(d, 'session-end', false, reason === 'other')
  s.bgTasks = undefined
  s.endedTasks.clear()
  if (h && h.ht !== null && h.phase !== 'running') await handoffTurnClose(d, endedSid, h.ht, 'cancelled')
  if (pend && (reason === 'clear' || pend.persisted !== true)) await logOutcome(d, pend.sid, pend.nonce, pend.outcome, 'dropped:session-end')
  else if (pend) {
    // Kept for a resume unless another channel (the classic SessionStart) already delivered it.
    const where = await claimedElsewhere(d, pend)
    if (where !== 'undelivered') await logOutcome(d, pend.sid, pend.nonce, pend.outcome, where)
  }
  // A `/clear` also drops a block an earlier process left for this session id (armed, not yet taken).
  if (reason === 'clear') await settleRecords(d, endedSid, async () => 'dropped:session-end')
}
