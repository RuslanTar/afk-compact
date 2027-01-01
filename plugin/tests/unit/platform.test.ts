// W-MOD: the mod's Windows branches, written and tested but off.
//   W-MOD-1  helperArgv(): 3 platform cases with a fake env, the drive-letter detection, and the
//            dormant switch (every platform runs launcherPath(), byte for byte, reading nothing)
//   W-MOD-2  isAbsolute(): the W-PATH-1 drive form only with the branches on; ident() unchanged
//   W-MOD-3  windowsHome()/underHome(): HOME else USERPROFILE in the W-PATH-1 form, the `~`
//            prefix case-insensitive on Windows; tilde() unchanged while off
//   W-PATH-2 helperPath(): a path a helper tells as `/c/x` is `C:/x` from the answer on, so a load that
//            heard its folder from one helper tells its facts to the other
// and storeWord() unchanged for every root the U tests use. Synthetic paths only.
import type { EngineInterface, PluginOptions } from 'claude-code'
import { describe, expect, test } from 'claude-code/testing'
import type { Deps } from '../../hooks/lib/deps'
import { launcherPath, newState, realDeps, storeWord } from '../../hooks/lib/deps'
import { tilde } from '../../hooks/lib/handoff-turn'
import { call, handoffState, ident, prevCopy, saveCopy } from '../../hooks/lib/helper'
import { emptyRec, step } from '../../hooks/lib/record'
import type { Reply } from './harness.test'
import { World } from './harness.test'
import type { Host } from '../../hooks/lib/platform'
import { WINDOWS_ROUTING, helperArgv, helperPath, isAbsolute, isWindows, underHome, windowsHome, windowsPath } from '../../hooks/lib/platform'

const NAME = 'x'.repeat(14)

/**
 * A fake plugin `$` with what realDeps reads: the plugin's name and root, `env.get` from `env`
 * (each name read is pushed to `reads`). The kit cannot hand a
 * test the mod's own `$` (an inline plugin is loaded from its own source), so the end-to-end
 * check through the mod is the World test below.
 */
function fakeEngine(root: string, env: Record<string, string>, reads: string[], run?: Run): EngineInterface {
  return {
    plugin: { name: NAME, root },
    env: { get: async (n: string) => (reads.push(n), env[n]) },
    process: { run: async (argv: string[], init: Init) => run?.(argv, init) },
    clock: { now: async () => 1792580712000, after: () => ({ cancel: () => undefined }) },
  } as unknown as EngineInterface
}

type Init = { timeoutMs: number; env: Record<string, string>; stdin?: string }
type Run = (argv: string[], init: Init) => { exitCode: number; stdout: string; stderr: string }

/** The real Deps with the Windows branches on, over a fake engine whose `$.process.run` is `run`. */
function windowsDeps(env: Record<string, string>, run: Run): Deps {
  return realDeps(fakeEngine(WIN_ROOT, env, [], run), {} as PluginOptions, newState('l'), true)
}

/** A fake host: `env` answers the two names; `reads` counts every call. */
function host(root: string, env: Record<string, string>): Host & { reads: string[] } {
  const reads: string[] = []
  return {
    root,
    reads,
    os: async () => (reads.push('OS'), env['OS']),
    userProfile: async () => (reads.push('USERPROFILE'), env['USERPROFILE']),
  }
}

const MAC_ROOT = '/opt/m/.claude/plugins/cache/mk/p/1.0.0'
const LINUX_ROOT = '/srv/u/.claude/plugins/cache/mk/p/1.0.0'
const WIN_ROOT = 'C:/prof/u/.claude/plugins/cache/mk/p/1.0.0'

/** The platform cases of W-MOD-1: the host, and the argv with the branches on. On Windows never a shell. */
const CASES: { id: string; h: () => Host & { reads: string[] }; want: readonly string[] }[] = [
  { id: 'macOS', h: () => host(MAC_ROOT, {}), want: [launcherPath(MAC_ROOT, NAME)] },
  { id: 'Linux', h: () => host(LINUX_ROOT, { OS: 'Linux' }), want: [launcherPath(LINUX_ROOT, NAME)] },
  { id: 'Windows: the .exe', h: () => host(WIN_ROOT, { OS: 'Windows_NT' }), want: [launcherPath(WIN_ROOT, NAME) + '.exe'] },
]

describe('W-MOD-1 helperArgv', () => {
  test('the platform cases with the Windows branches on', async () => {
    for (const c of CASES) expect({ id: c.id, argv: await helperArgv(launcherPath(c.h().root, NAME), c.h(), true) }).toEqual({ id: c.id, argv: c.want })
  })

  test('Windows is OS=Windows_NT or a drive-letter root; neither is unix', async () => {
    expect([isWindows('Windows_NT', '/x'), isWindows(undefined, 'C:/x'), isWindows(undefined, 'c:\\x'), isWindows(undefined, '/c/x'), isWindows('Linux', '/x'), isWindows(undefined, 'C:x')])
      .toEqual([true, true, true, false, false, false])
    // OS unset, drive-letter root: Windows all the same.
    expect(await helperArgv(launcherPath(WIN_ROOT, NAME), host(WIN_ROOT, {}), true)).toEqual([launcherPath(WIN_ROOT, NAME) + '.exe'])
  })

  test('dormant: the switch is off, and with it off every case runs launcherPath() and reads nothing', async () => {
    expect(WINDOWS_ROUTING).toBe(false)
    for (const c of CASES) {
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
      for (const on of [false, true]) {
        for (const env of [{}, { OS: 'Darwin' }] as Record<string, string>[]) {
          const got = await helperArgv(launcherPath(root, NAME), host(root, env), on)
          expect({ root, got: JSON.stringify(got) }).toEqual({ root, got: want })
        }
      }
    }
  })

  test('call() with the Windows branches on: the .exe, every argument, the text on stdin, and a start that fails is a failed call', async () => {
    const seen: unknown[] = []
    const env = { OS: 'Windows_NT', USERPROFILE: 'C:\\prof\\u' }
    const exe = launcherPath(WIN_ROOT, NAME) + '.exe'
    const d = windowsDeps(env, (argv, init) => {
      seen.push([argv, init.timeoutMs, init.stdin])
      if (argv[1] === 'sweep') throw new Error('no such file')
      return { exitCode: 3, stdout: 'x\n', stderr: '' }
    })
    expect(await call(d, ['log', '--sid', 's', 'a b'])).toEqual({ ok: false, exitCode: 3, stdout: 'x\n', error: '' })
    await call(d, ['log', '--stdin'], 700, 'C:/x\n')
    expect((await call(d, ['sweep'])).exitCode).toBe(null)
    expect(seen).toEqual([[[exe, 'log', '--sid', 's', 'a b'], 2000, undefined], [[exe, 'log', '--stdin'], 700, 'C:/x\n'], [[exe, 'sweep'], 2000, undefined]])
    // on unix the same switch starts the launcher itself
    const unix: (readonly string[])[] = []
    const u = realDeps(fakeEngine(LINUX_ROOT, { HOME: '/hh/u' }, [], argv => (unix.push(argv), { exitCode: 0, stdout: '', stderr: '' })), {} as PluginOptions, newState('l'), true)
    await call(u, ['ident'])
    expect(unix).toEqual([[launcherPath(LINUX_ROOT, NAME), 'ident']])
  })

  test('call(): the argv the helper gets is [launcherPath(), ...args]', async () => {
    const seen: (readonly string[])[] = []
    const d = {
      helper: launcherPath('/p', NAME),
      run: async (argv: readonly string[]) => (seen.push(argv), { ok: true, exitCode: 0, stdout: '', error: '' }),
    } as unknown as Deps
    await call(d, ['log', '--sid', 's'])
    await call(d, ['log', '--stdin'], 2000, 'x\n')
    expect(seen).toEqual([[launcherPath('/p', NAME), 'log', '--sid', 's'], [launcherPath('/p', NAME), 'log', '--stdin']])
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
      const d = realDeps(fakeEngine(root, { HOME: '/hh/u', OS: 'Windows_NT', USERPROFILE: 'C:\\prof\\u' }, reads), {} as PluginOptions, newState('l'))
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

  test('realDeps with the branches on (a test route): on Windows HOME else USERPROFILE, and the .exe; unix unchanged', async () => {
    const reads: string[] = []
    const env: Record<string, string> = { OS: 'Windows_NT', USERPROFILE: 'C:\\prof\\u' }
    const d = realDeps(fakeEngine(WIN_ROOT, env, reads), {} as PluginOptions, newState('l'), true)
    expect([await d.home(), (await d.paths())?.root, await d.helperArgv()])
      .toEqual(['C:/prof/u', 'C:/prof/u/.local/state/' + NAME + '/handoffs', [launcherPath(WIN_ROOT, NAME) + '.exe']])
    env['HOME'] = 'c:\\h'
    expect(await realDeps(fakeEngine(WIN_ROOT, env, reads), {} as PluginOptions, newState('l'), true).home()).toBe('C:/h')
    // A unix root with OS unset is unix: HOME as read (USERPROFILE ignored), the launcher itself.
    const u = realDeps(fakeEngine(LINUX_ROOT, { HOME: '/hh/u', USERPROFILE: 'C:\\prof\\u' }, []), {} as PluginOptions, newState('l'), true)
    expect([await u.home(), await u.helperArgv()]).toEqual(['/hh/u', [launcherPath(LINUX_ROOT, NAME)]])
    expect(await realDeps(fakeEngine(LINUX_ROOT, { USERPROFILE: 'C:\\prof\\u' }, []), {} as PluginOptions, newState('l'), true).home()).toBeUndefined()
  })
})

describe('W-PATH-2 paths a helper tells', () => {
  test('helperPath(): `/c/x` and every Windows spelling as `C:/x`; a folder of Git Bash has none', () => {
    const ps: [string, string | undefined][] = [
      ['/c/x y/z', 'C:/x y/z'], ['/D/x', 'D:/x'], ['/c', 'C:/'], ['/c/', 'C:/'], ['C:/x', 'C:/x'], ['c:\\x', 'C:/x'], ['//srv/s/x', '//srv/s/x'],
      ['\\\\srv\\s', '//srv/s'], ['/tmp/x', undefined], ['/home/u', undefined], ['/', undefined], ['/cc/x', undefined], ['none', 'none'], ['-', '-'],
    ]
    for (const [from, to] of ps) expect({ from, to: helperPath(from) }).toEqual({ from, to })
  })

  const SID = '5e55a001-0c0f-4f1e-9a00-00000000a001'
  const env = { OS: 'Windows_NT', USERPROFILE: 'C:\\prof\\u' }
  const reply = (stdout: string) => ({ exitCode: 0, stdout: stdout + '\n', stderr: '' })

  test('one load, `ident` by one helper and the facts by the other, both ways round: one folder, told once each, nothing lost', async () => {
    for (const watch of ['/c/s p/.watch', 'C:/s p/.watch']) {
      const dirs: (string | undefined)[] = []
      const told: (string | undefined)[] = []
      let down = true
      const d = windowsDeps(env, argv => {
        if (argv[1] === 'ident') return reply(JSON.stringify({ pid: 7, pid_lstart: 'x', watch }))
        if (argv[1] !== 'auto') return reply('')
        const dir = argv[argv.indexOf('--dir') + 1]
        // either helper's own rule, the entry having turned the path for Perl: anything but a whole Windows path is 64
        if (dir === undefined || !/^[A-Z]:\//.test(dir)) return { exitCode: 64, stdout: '', stderr: 'usage' }
        if (down) return { exitCode: 1, stdout: '', stderr: '' }
        dirs.push(dir)
        told.push(argv[2])
        return reply(JSON.stringify({ r: 'took', rec: { ...emptyRec(), rev: told.length } }))
      })
      d.state.auto.sid = SID
      // the first is not heard: it stays, and goes before the next
      expect(await step(d, SID, 'interrupt', () => ({ how: 'esc', at: 5 }))).toBe(undefined)
      expect(d.state.auto.untold.map(x => x.verb)).toEqual(['interrupt'])
      down = false
      expect((await step(d, SID, 'sent', () => ({ id: 'a', at: 6 })))?.r).toBe('took')
      expect({ told, dirs, left: d.state.auto.untold }).toEqual({ told: ['interrupt', 'sent'], dirs: ['C:/s p/.watch', 'C:/s p/.watch'], left: [] })
      expect((await d.paths())?.watch).toBe('C:/s p/.watch')
    }
  })

  test('a folder with no Windows name is no folder of the mod: nothing is written there', async () => {
    const d = windowsDeps(env, () => reply(JSON.stringify({ pid: 7, pid_lstart: 'x', watch: '/tmp/w/.watch' })))
    d.state.ident = await ident(d, SID)
    expect([d.state.ident?.watch, await d.paths()]).toEqual([null, undefined])
  })

  test('the other answers that name a path', async () => {
    const say = (text: string) => windowsDeps(env, () => reply(text))
    expect(await prevCopy(say('/c/w/a.md'), SID)).toBe('C:/w/a.md')
    expect(await prevCopy(say('/tmp/a.md'), SID)).toBe(undefined)
    expect(await handoffState(say('published /c/w/h.md'), SID, 'h')).toEqual({ state: 'published', path: 'C:/w/h.md' })
    expect(await handoffState(say('staged /c/w/s draft=1 finish=x /c/w'), SID, 'h')).toEqual({ state: 'staged', stage: 'C:/w/s', draft: true, finish: 'x /c/w' })
    const a = { sid: SID, nonce: 'n', from: 'C:/w/p', writer: 'mod', scope: 'main', form: 'native' } as const
    const s = await saveCopy(say('VERDICT ok marker_line=1 sentinel_from_end=1\nSaved copy: /c/w/c.md\nSummary text: not saved; transcript /c/t.jsonl'), a)
    expect([s.path, s.transcript]).toEqual(['C:/w/c.md', 'C:/t.jsonl'])
    // off, and on unix, every text stays as the helper wrote it
    const unix = realDeps(fakeEngine(LINUX_ROOT, {}, [], () => reply('/c/w/a.md')), {} as PluginOptions, newState('l'), true)
    const off = realDeps(fakeEngine(WIN_ROOT, env, [], () => reply('/c/w/a.md')), {} as PluginOptions, newState('l'))
    expect([await prevCopy(unix, SID), await prevCopy(off, SID)]).toEqual(['/c/w/a.md', '/c/w/a.md'])
  })

  test('the folders of the options while no helper has answered: whole Windows paths, and no state home without one', async () => {
    const at = async (more: Record<string, string>, options: Record<string, string> = {}) =>
      (await realDeps(fakeEngine(WIN_ROOT, { ...env, ...more }, []), options as unknown as PluginOptions, newState('l'), true).paths())?.watch
    const below = '/' + NAME + '/handoffs/.watch'
    expect(await at({})).toBe('C:/prof/u/.local/state' + below)
    expect(await at({ XDG_STATE_HOME: '/d/s' })).toBe('D:/s' + below)
    for (const none of ['/tmp/s', 'D:/s']) expect(await at({ XDG_STATE_HOME: none })).toBe('C:/prof/u/.local/state' + below)
    expect(await at({}, { log_dir: 'D:\\l\\w' })).toBe('D:/l/w')
  })
})
