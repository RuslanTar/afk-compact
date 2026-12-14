// W-MOD: the mod's Windows branches, written and tested but off.
//   W-MOD-1  helperArgv(): 6 platform cases with a fake env, the drive-letter detection, and the
//            dormant switch (every platform runs launcherPath(), byte for byte, reading nothing)
//   W-MOD-2  isAbsolute(): the W-PATH-1 drive form only with the branches on; ident() unchanged
//   W-MOD-3  windowsHome()/underHome(): HOME else USERPROFILE in the W-PATH-1 form, the `~`
//            prefix case-insensitive on Windows; tilde() unchanged while off
// and storeWord() unchanged for every root the U tests use. Synthetic paths only.
import type { EngineInterface, PluginOptions } from 'claude-code'
import { describe, expect, test } from 'claude-code/testing'
import type { Deps } from '../../hooks/lib/deps'
import { launcherPath, newState, realDeps, storeWord } from '../../hooks/lib/deps'
import { tilde } from '../../hooks/lib/handoff-turn'
import { call, ident, windowsArgv } from '../../hooks/lib/helper'
import type { Reply } from './harness.test'
import { World } from './harness.test'
import type { Host, Route } from '../../hooks/lib/platform'
import {
  EXE_STARTS, GIT_BASH_DEFAULT, ROUTE, WINDOWS_ROUTING, gitBash, helperArgv, isAbsolute, isWindows, underHome, windowsHome, windowsPath,
} from '../../hooks/lib/platform'

const NAME = 'x'.repeat(14)

/**
 * A fake plugin `$` with what realDeps reads: the plugin's name and root, `env.get` from `env`
 * (each name read is pushed to `reads`), `fs.exists` true for `files`. The kit cannot hand a
 * test the mod's own `$` (an inline plugin is loaded from its own source), so the end-to-end
 * check through the mod is the World test below.
 */
function fakeEngine(root: string, env: Record<string, string>, files: string[], reads: string[]): EngineInterface {
  return {
    plugin: { name: NAME, root },
    env: { get: async (n: string) => (reads.push(n), env[n]) },
    fs: { exists: async (p: string) => (reads.push('exists ' + p), files.includes(p)) },
  } as unknown as EngineInterface
}
const ON: Route = { on: true, exe: false }
const ON_EXE: Route = { on: true, exe: true }

/** A fake host: `env` answers the three names, `files` is what exists; `reads` counts every call. */
function host(root: string, env: Record<string, string>, files: string[] = []): Host & { reads: string[] } {
  const reads: string[] = []
  return {
    root,
    reads,
    os: async () => (reads.push('OS'), env['OS']),
    gitBashPath: async () => (reads.push('CLAUDE_CODE_GIT_BASH_PATH'), env['CLAUDE_CODE_GIT_BASH_PATH']),
    userProfile: async () => (reads.push('USERPROFILE'), env['USERPROFILE']),
    exists: async p => (reads.push('exists ' + p), files.includes(p)),
  }
}

const MAC_ROOT = '/opt/m/.claude/plugins/cache/mk/p/1.0.0'
const LINUX_ROOT = '/srv/u/.claude/plugins/cache/mk/p/1.0.0'
const WIN_ROOT = 'C:/prof/u/.claude/plugins/cache/mk/p/1.0.0'
const BASH_ENV = 'D:/tools/Git/bin/bash.exe'

/** The 6 platform cases of W-MOD-1: the host, and the argv with the branches on. */
const SIX: { id: string; h: () => Host & { reads: string[] }; route: Route; want: readonly string[] | null }[] = [
  { id: 'macOS', h: () => host(MAC_ROOT, {}), route: ON_EXE, want: [launcherPath(MAC_ROOT, NAME)] },
  { id: 'Linux', h: () => host(LINUX_ROOT, { OS: 'Linux' }), route: ON_EXE, want: [launcherPath(LINUX_ROOT, NAME)] },
  { id: 'Windows, P-W5 yes: the .exe', h: () => host(WIN_ROOT, { OS: 'Windows_NT' }), route: ON_EXE, want: [launcherPath(WIN_ROOT, NAME) + '.exe'] },
  {
    id: 'Windows, Git Bash from CLAUDE_CODE_GIT_BASH_PATH',
    h: () => host(WIN_ROOT, { OS: 'Windows_NT', CLAUDE_CODE_GIT_BASH_PATH: BASH_ENV }, [BASH_ENV, GIT_BASH_DEFAULT]),
    route: ON,
    want: [BASH_ENV, launcherPath(WIN_ROOT, NAME)],
  },
  {
    id: 'Windows, Git Bash at the default install path',
    h: () => host(WIN_ROOT, { OS: 'Windows_NT' }, [GIT_BASH_DEFAULT]),
    route: ON,
    want: [GIT_BASH_DEFAULT, launcherPath(WIN_ROOT, NAME)],
  },
  { id: 'Windows, no .exe route and no Git Bash: helper-missing', h: () => host(WIN_ROOT, { OS: 'Windows_NT' }), route: ON, want: null },
]

describe('W-MOD-1 helperArgv', () => {
  test('the 6 platform cases with the Windows branches on', async () => {
    for (const c of SIX) expect({ id: c.id, argv: await helperArgv(launcherPath(c.h().root, NAME), c.h(), c.route) }).toEqual({ id: c.id, argv: c.want })
  })

  test('Windows is OS=Windows_NT or a drive-letter root; neither is unix', async () => {
    expect([isWindows('Windows_NT', '/x'), isWindows(undefined, 'C:/x'), isWindows(undefined, 'c:\\x'), isWindows(undefined, '/c/x'), isWindows('Linux', '/x'), isWindows(undefined, 'C:x')])
      .toEqual([true, true, true, false, false, false])
    // OS unset, drive-letter root: Windows all the same.
    expect(await helperArgv(launcherPath(WIN_ROOT, NAME), host(WIN_ROOT, {}), ON_EXE)).toEqual([launcherPath(WIN_ROOT, NAME) + '.exe'])
  })

  test('Git Bash: a CLAUDE_CODE_GIT_BASH_PATH that does not exist (or is empty) falls back to the default path', async () => {
    expect(await gitBash(host(WIN_ROOT, { CLAUDE_CODE_GIT_BASH_PATH: BASH_ENV }, [GIT_BASH_DEFAULT]))).toBe(GIT_BASH_DEFAULT)
    expect(await gitBash(host(WIN_ROOT, { CLAUDE_CODE_GIT_BASH_PATH: '' }, [GIT_BASH_DEFAULT]))).toBe(GIT_BASH_DEFAULT)
    expect(await gitBash(host(WIN_ROOT, { CLAUDE_CODE_GIT_BASH_PATH: BASH_ENV }, []))).toBeUndefined()
  })

  test('dormant: both switches are off, and with them off every case runs launcherPath() and reads nothing', async () => {
    expect([WINDOWS_ROUTING, EXE_STARTS, ROUTE]).toEqual([false, false, { on: false, exe: false }])
    for (const c of SIX) {
      const h = c.h()
      const launcher = launcherPath(h.root, NAME)
      expect({ id: c.id, argv: await helperArgv(launcher, h) }).toEqual({ id: c.id, argv: [launcher] })
      expect({ id: c.id, reads: h.reads }).toEqual({ id: c.id, reads: [] })
    }
  })

  test('the macOS and Linux argv is byte-identical to launcherPath(), branches on or off', async () => {
    const roots = [MAC_ROOT, LINUX_ROOT, ...STORE_ROOTS.map(r => r[0])]
    for (const root of roots) {
      const want = JSON.stringify([launcherPath(root, NAME)])
      for (const route of [ROUTE, ON, ON_EXE]) {
        for (const env of [{}, { OS: 'Darwin' }] as Record<string, string>[]) {
          const got = await helperArgv(launcherPath(root, NAME), host(root, env), route)
          expect({ root, got: JSON.stringify(got) }).toEqual({ root, got: want })
        }
      }
    }
  })

  test('call(): the argv the helper gets is [launcherPath(), ...args], and windowsArgv() maps null to null', async () => {
    const seen: (readonly string[])[] = []
    const d = {
      helper: launcherPath('/p', NAME),
      helperArgv: async () => null,
      run: async (argv: readonly string[]) => (seen.push(argv), { ok: true, exitCode: 0, stdout: '', error: '' }),
    } as unknown as Deps
    await call(d, ['log', '--sid', 's'])
    await call(d, ['log', '--stdin'], 2000, 'x\n')
    expect(seen).toEqual([[launcherPath('/p', NAME), 'log', '--sid', 's'], [launcherPath('/p', NAME), 'log', '--stdin']])
    expect(await windowsArgv(d, ['ident'])).toBeNull()
    const bash = { helperArgv: async () => [GIT_BASH_DEFAULT, launcherPath(WIN_ROOT, NAME)] } as unknown as Deps
    expect(await windowsArgv(bash, ['ident', '--sid', 's'])).toEqual([GIT_BASH_DEFAULT, launcherPath(WIN_ROOT, NAME), 'ident', '--sid', 's'])
  })
})

/** Every root the U tests give storeWord() (parity AT-PK-03, the 160-character stand-in of units.test.ts), with its word before the Windows branches. */
const STORE_ROOTS: [string, string | undefined][] = [
  ['/p', '"/p/scripts/' + NAME + '-store"'],
  ['/opt/a b/.claude/plugins/cache/m/x/1.0.0', '"/opt/a b/.claude/plugins/cache/m/x/1.0.0/scripts/' + NAME + '-store"'],
  ["/p/it's", '"/p/it\'s/scripts/' + NAME + '-store"'],
  ['/p/$HOME', "'/p/$HOME/scripts/" + NAME + "-store'"],
  ['/p/a"b', "'/p/a\"b/scripts/" + NAME + "-store'"],
  ['/p/a`b', "'/p/a`b/scripts/" + NAME + "-store'"],
  ['/p/a\\b', "'/p/a\\b/scripts/" + NAME + "-store'"],
  ['/p/a"b\'c', undefined],
  ["/p/$it's", undefined],
  ['/' + 'r'.repeat(159), '"/' + 'r'.repeat(159) + '/scripts/' + NAME + '-store"'],
]

describe('storeWord() unchanged', () => {
  test('every existing test root gives the word it gave before the Windows branches', () => {
    for (const [root, word] of STORE_ROOTS) expect({ root, word: storeWord(root, NAME) }).toEqual({ root, word })
  })

  test('realDeps with the switches as shipped: argv launcherPath(), HOME and XDG_STATE_HOME read and nothing else', async () => {
    for (const root of [MAC_ROOT, LINUX_ROOT, WIN_ROOT]) {
      const reads: string[] = []
      const d = realDeps(fakeEngine(root, { HOME: '/hh/u', OS: 'Windows_NT', USERPROFILE: 'C:\\prof\\u' }, [GIT_BASH_DEFAULT], reads), {} as PluginOptions, newState('l'))
      expect({ root, got: [d.helper, await d.helperArgv(), await d.home(), (await d.paths())?.root] })
        .toEqual({ root, got: [launcherPath(root, NAME), [launcherPath(root, NAME)], '/hh/u', '/hh/u/.local/state/' + NAME + '/handoffs'] })
      // 0.1.2: paths() also reads XDG_STATE_HOME (the state root's base, deps.ts paths)
      expect({ root, reads }).toEqual({ root, reads: ['HOME', 'HOME', 'XDG_STATE_HOME'] })
    }
  })

  test("through the mod: every helper call's argv[0] is launcherPath() of the kit's root, and the resume word is its storeWord()", async ($, on) => {
    class Seen extends World {
      bins: string[] = []
      override helper(argv: string[], env: Record<string, string>, stdin?: string): Reply {
        this.bins.push(argv[0] ?? '')
        return super.helper(argv, env, stdin)
      }
    }
    const w = new Seen().install(on)
    await w.start($)
    await w.turnStart($)
    expect(w.bins.length).toBeGreaterThan(1)
    const p = launcherPath(w.root, w.name)
    expect([...new Set(w.bins)]).toEqual([p])
    expect(storeWord(w.root, w.name)).toBe(/["$`\\]/.test(p) ? "'" + p + "'" : '"' + p + '"')
  })
})

describe('W-MOD-2 isAbsolute', () => {
  test('off: only `/…` (UNC `//…` included); on: the W-PATH-1 drive form too, never another spelling', () => {
    const ps = ['/x', '//srv/share/x', 'C:/x', 'c:/x', 'C:\\x', 'C:x', 'x', '']
    expect(ps.map(p => isAbsolute(p))).toEqual([true, true, false, false, false, false, false, false])
    expect(ps.map(p => isAbsolute(p, true))).toEqual([true, true, true, false, false, false, false, false])
  })

  test('ident(): with the branches off a drive-form watch is dropped, a unix one kept, as before', async () => {
    const reply = (watch: string) => ({
      helper: '/p/h',
      run: async () => ({ ok: true, exitCode: 0, stdout: JSON.stringify({ pid: 1, pid_lstart: 'x', watch }) + '\n', error: '' }),
    }) as unknown as Deps
    expect((await ident(reply('/w/.watch'), 's'))?.watch).toBe('/w/.watch')
    expect('watch' in ((await ident(reply('C:/w/.watch'), 's')) ?? {})).toBe(false)
  })
})

describe('W-MOD-3 home', () => {
  // tests/vectors/w_path_1.jsonl's windows cases, copied; msys-drive (/c/x kept as given, never read) is the
  // separate check below.
  const W_PATH_1: [string, string][] = [
    ['C:\\x', 'C:/x'], ['c:/x', 'C:/x'], ['c:\\work\\proj\\handoffs', 'C:/work/proj/handoffs'], ['C:\\prof\\u\\proj', 'C:/prof/u/proj'],
    ['\\\\?\\C:\\x', 'C:/x'], ['\\\\?\\c:\\x\\y', 'C:/x/y'], ['\\\\srv\\share\\x', '//srv/share/x'], ['\\\\?\\UNC\\srv\\share\\x', '//srv/share/x'],
    ['//srv/share/x', '//srv/share/x'], ['C:\\', 'C:/'], ['C:\\a/b\\c', 'C:/a/b/c'], ['C:\\a\\\\b', 'C:/a//b'], ['C:\\a\\', 'C:/a/'],
    ['C:\\Задачи\\x', 'C:/Задачи/x'],
  ]

  test('windowsPath(): the W-PATH-1 output form', () => {
    for (const [from, to] of W_PATH_1) expect({ from, to: windowsPath(from) }).toEqual({ from, to })
    expect(windowsPath('/c/x')).toBe('/c/x')
  })

  test('windowsHome(): HOME when set and not empty, else USERPROFILE, normalised', () => {
    expect([
      windowsHome('C:\\prof\\u', 'D:\\other'), windowsHome(undefined, 'C:\\prof\\u'), windowsHome('', 'c:\\prof\\u'), windowsHome(undefined, undefined), windowsHome('', ''),
    ]).toEqual(['C:/prof/u', 'C:/prof/u', 'C:/prof/u', undefined, undefined])
  })

  test('underHome(): case-sensitive off and on unix homes; case-insensitive for a Windows home with the branches on', () => {
    expect([underHome('/hh/u/x', '/hh/u'), underHome('/hh/u', '/hh/u'), underHome('/hh/ux', '/hh/u'), underHome('/HH/u/x', '/hh/u')]).toEqual([true, true, false, false])
    expect([underHome('/HH/u/x', '/hh/u', true), underHome('c:/PROF/u/x', 'C:/prof/u'), underHome('c:/PROF/u/x', 'C:/prof/u', true)]).toEqual([false, false, true])
    expect([underHome('C:/PROF/U', 'C:/prof/u', true), underHome('C:/prof/ux', 'C:/prof/u', true), underHome('C:/pr', 'C:/prof/u', true)]).toEqual([true, false, false])
    expect([underHome('//SRV/share/u/x', '//srv/share/u', true)]).toEqual([true])
  })

  test('tilde() with the branches off: a Windows home is abbreviated only case for case, as before', async () => {
    const d = { home: async () => 'C:/prof/u/' } as unknown as Deps
    expect([await tilde(d, 'C:/prof/u/.claude/handoffs/a.md'), await tilde(d, 'c:/PROF/u/.claude/handoffs/a.md')])
      .toEqual(['~/.claude/handoffs/a.md', 'c:/PROF/u/.claude/handoffs/a.md'])
  })

  test('realDeps with the branches on (a test route): on Windows HOME else USERPROFILE; the argv from Git Bash; unix unchanged', async () => {
    const reads: string[] = []
    const env: Record<string, string> = { OS: 'Windows_NT', USERPROFILE: 'C:\\prof\\u' }
    const d = realDeps(fakeEngine(WIN_ROOT, env, [GIT_BASH_DEFAULT], reads), {} as PluginOptions, newState('l'), ON)
    expect([await d.home(), (await d.paths())?.root, await d.helperArgv()])
      .toEqual(['C:/prof/u', 'C:/prof/u/.local/state/' + NAME + '/handoffs', [GIT_BASH_DEFAULT, launcherPath(WIN_ROOT, NAME)]])
    env['HOME'] = 'c:\\h'
    expect(await realDeps(fakeEngine(WIN_ROOT, env, [], reads), {} as PluginOptions, newState('l'), ON).home()).toBe('C:/h')
    // A unix root with OS unset is unix: HOME as read (USERPROFILE ignored), the launcher itself.
    const u = realDeps(fakeEngine(LINUX_ROOT, { HOME: '/hh/u', USERPROFILE: 'C:\\prof\\u' }, [GIT_BASH_DEFAULT], []), {} as PluginOptions, newState('l'), ON)
    expect([await u.home(), await u.helperArgv()]).toEqual(['/hh/u', [launcherPath(LINUX_ROOT, NAME)]])
    expect(await realDeps(fakeEngine(LINUX_ROOT, { USERPROFILE: 'C:\\prof\\u' }, [], []), {} as PluginOptions, newState('l'), ON).home()).toBeUndefined()
  })
})
