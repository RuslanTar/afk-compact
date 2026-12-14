// The probe mod (helper port probe kit; tests/windows/probes/PROBES.md, P-W5 and P-W6 for the mod).
// Test tooling: loaded only by run-probes.ps1's exec session through --plugin-dir, never shipped.
//
// At session.start it first writes hooks/mod-loaded-<ms>.txt under PROBE_OUT with `$.fs.write`
// (so "the mod loaded" and "no form started" are told apart), then asks `$.process.run` to start
// Windows PowerShell three ways (the path with no extension, the path with .exe, the bare name
// from PATH), the same two ways in H2's own layout (run-probes.ps1's work-exec/sib folder: an
// extensionless text file with powershell.exe beside it), and Git Bash's sh logger twice: as
// [bash.exe, log-hook.sh] (a PATH lookup) and by Git Bash's full path (W-MOD-1's fallback:
// CLAUDE_CODE_GIT_BASH_PATH, else Git for Windows' default folder), each running the probe kit's
// logger with the label mod-<form>; every logger records its own argv, environment and parent
// chain. Each call's stdin is its label and two non-ASCII letters (P-W3: what reaches a program's
// stdin). The plugin root, OS, HOME, USERPROFILE and SystemRoot as the mod reads them go along as
// arguments, with a mask-proof shape of each path (letters A or a, digits 9, other letters u: the
// kit's masker turns every spelling of the profile path into one token) and how HOME compares
// with USERPROFILE. At the end it writes hooks/mod-results-<ms>.txt with `$.fs.write` (those
// facts and how each call ended: its exit code, the start of its stdout and stderr, or the
// rejection's text), and asks each form that started to log the same as mod-results (the first
// that started is a logger form: the two last forms are no loggers). Which program a bare
// `bash.exe` names is logged by those two: `mod-bashid`, `bash.exe --version` (Git for Windows'
// bash says x86_64-pc-msys, a Linux bash under WSL's launcher says linux-gnu; a Windows run's
// no-git-bash `mod-bash` ended with exit 127 and no logger record), and `mod-where`, `where.exe
// bash.exe` (every bash.exe on PATH, in order), each by the start of its stdout in mod-results.
// It never blocks the session.
//
// `$.env.get` takes each name as a string literal (the engine refuses a name the module does not
// spell), so every read is its own literal call. structure_test.py holds this whole file, these
// comments included, line for line to allow.json ("mod_text"): any edit fails it until a reviewer
// updates that list. It also reads the `$.` members (only `$.env.get`, `$.plugin.root`,
// `$.process.run` and `$.fs.write`) and the program, argv and run-option lines ("mod_lines").
import type { Register } from 'claude-code'

const PS = '/System32/WindowsPowerShell/v1.0/powershell'
const PS_ARGS = ['-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-File']
const GIT_BASH = 'C:/Program Files/Git/bin/bash.exe'
const ODD = ' \u00e9\u4e2d'

const soft = async (read: () => Promise<string | undefined>): Promise<string> => {
  try {
    return (await read()) ?? '<unset>'
  } catch (err) {
    return '<error ' + String(err).replace(/\s+/g, ' ').slice(0, 80) + '>'
  }
}

const clip = (tag: string, v: string | undefined): string =>
  v && v.trim() ? tag + v.replace(/\s+/g, ' ').trim().slice(0, 200) : ''

const shape = (v: string): string =>
  v.replace(/[A-Z]/g, 'A').replace(/[a-z]/g, 'a').replace(/[0-9]/g, '9').replace(/[^\x00-\x7f]/g, 'u')

const same = (v: string, p: string): string => {
  if (v === p) return 'yes'
  if (v.toLowerCase() === p.toLowerCase()) return 'case-only'
  if (v.replace(/\//g, '\\').toLowerCase() === p.replace(/\//g, '\\').toLowerCase()) return 'slashes'
  return 'no'
}

export const register: Register = (on) => {
  on('session.start', async ($, e, next) => {
    const r = await next(e)
    const stamp = String(Date.now())
    const root = $.plugin.root
    const os = await soft(() => $.env.get('OS'))
    const home = await soft(() => $.env.get('HOME'))
    const profile = await soft(() => $.env.get('USERPROFILE'))
    const sysRoot = await soft(() => $.env.get('SystemRoot'))
    const probeOut = await soft(() => $.env.get('PROBE_OUT'))
    const bashPath = await soft(() => $.env.get('CLAUDE_CODE_GIT_BASH_PATH'))
    const out = probeOut.startsWith('<') ? '' : probeOut.replace(/\\/g, '/')
    const sys = (sysRoot.startsWith('<') ? 'C:/Windows' : sysRoot).replace(/\\/g, '/')
    const sib = out + '/work-exec/sib/powershell'
    const gitBash = bashPath.startsWith('<') ? GIT_BASH : bashPath
    const psLog = root + '/../lib/log-hook.ps1'
    const shLog = root + '/../lib/log-hook.sh'
    const facts = ['root=' + root, 'OS=' + os, 'HOME=' + home, 'USERPROFILE=' + profile, 'SystemRoot=' + sysRoot,
      'gitbash=' + gitBash, 'shape_root=' + shape(root), 'shape_HOME=' + shape(home), 'shape_USERPROFILE=' + shape(profile),
      'same_HOME=' + same(home, profile)]
    const notes: string[] = []
    if (out) {
      try {
        await $.fs.write(out + '/hooks/mod-loaded-' + stamp + '.txt', facts.join('\n') + '\n')
      } catch (err) {
        notes.push('mod-loaded-write=rejected:' + String(err).replace(/\s+/g, ' ').slice(0, 300))
      }
    }
    const forms: Array<[string, (label: string, words: string[]) => string[]]> = [
      ['mod-noext', (l, w) => [sys + PS, ...PS_ARGS, psLog, l, 'session.start', '0', ...w]],
      ['mod-exe', (l, w) => [sys + PS + '.exe', ...PS_ARGS, psLog, l, 'session.start', '0', ...w]],
      ['mod-bare', (l, w) => ['powershell', ...PS_ARGS, psLog, l, 'session.start', '0', ...w]],
      ['mod-sib', (l, w) => [sib, ...PS_ARGS, psLog, l, 'session.start', '0', ...w]],
      ['mod-sibexe', (l, w) => [sib + '.exe', ...PS_ARGS, psLog, l, 'session.start', '0', ...w]],
      ['mod-bash', (l, w) => ['bash.exe', shLog, l, 'session.start', '0', ...w]],
      ['mod-gitbash', (l, w) => [gitBash, shLog, l, 'session.start', '0', ...w]],
      ['mod-bashid', (l, w) => ['bash.exe', '--version']],
      ['mod-where', (l, w) => ['where.exe', 'bash.exe']],
    ]
    const results: string[] = []
    const started: Array<(label: string, words: string[]) => string[]> = []
    for (const [label, argv] of forms) {
      try {
        const x = await $.process.run(argv(label, facts), { stdin: label + ODD, timeoutMs: 30000 })
        results.push(label + '=exit:' + x.exitCode + clip(' out:', x.stdout) + clip(' err:', x.stderr))
        if (x.exitCode === 0) started.push(argv)
      } catch (err) {
        results.push(label + '=rejected:' + String(err).replace(/\s+/g, ' ').slice(0, 300))
      }
    }
    if (out) {
      try {
        await $.fs.write(out + '/hooks/mod-results-' + stamp + '.txt', facts.concat(notes, results).join('\n') + '\n')
      } catch (err) {
        results.push('mod-results-write=rejected:' + String(err).replace(/\s+/g, ' ').slice(0, 300))
      }
    }
    for (const argv of started) {
      try {
        const x = await $.process.run(argv('mod-results', notes.concat(results)), { stdin: 'mod-results' + ODD, timeoutMs: 30000 })
        if (x.exitCode === 0) break
      } catch {
        // the next form that started may write them
      }
    }
    return r
  }).catch(($, e, next) => next(e))
}
