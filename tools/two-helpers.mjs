// node --import ./two-helpers-reg.mjs two-helpers.mjs PLUGIN WORK: the mod's own code (plugin/hooks/lib) over a fake
// engine whose $.process.run and $.fs are real, on Windows, with a routed plugin copy that holds the entry, the native
// helper and the Perl one. One load's state; `ident` by one helper, the facts by the other, both ways round.
// Prints PASS or FAIL lines, exit 1 on a FAIL.
import { spawnSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { pathToFileURL } from 'node:url'

const [plugin, work] = process.argv.slice(2)
const lib = f => import(pathToFileURL(path.join(plugin, 'hooks', 'lib', f)).href)
const { newState, realDeps } = await lib('deps.ts')
const { ident, prevCopy } = await lib('helper.ts')
const { look, step } = await lib('record.ts')
const name = JSON.parse(fs.readFileSync(path.join(plugin, '.claude-plugin', 'plugin.json'), 'utf8')).name
const SID = '5e55a001-0c0f-4f1e-9a00-00000000a001'
let bad = 0
const check = (what, ok, got) => { bad += ok ? 0 : 1; console.log(`${ok ? 'PASS' : 'FAIL'} ${what}${ok ? '' : ': ' + JSON.stringify(got)}`) }
const files = d => fs.readdirSync(d, { recursive: true }).map(String)

for (const [first, second] of [['perl', 'native'], ['native', 'perl']]) {
  const what = `ident by ${first}, facts by ${second}`
  const home = path.join(work, 'home-' + first)
  fs.mkdirSync(home, { recursive: true })
  const sys = process.env.SystemRoot
  const base = {
    SystemRoot: sys, SystemDrive: 'C:', ProgramFiles: process.env.ProgramFiles, USERPROFILE: home, HOME: home, OS: 'Windows_NT',
    TEMP: path.join(work, 't'), TMP: path.join(work, 't'), PATH: `${sys}\\System32;${sys}`, PROCESSOR_ARCHITECTURE: process.env.PROCESSOR_ARCHITECTURE,
  }
  fs.mkdirSync(base.TEMP, { recursive: true })
  let who = first
  const codes = []
  const $ = {
    plugin: { name, root: plugin },
    env: { get: async n => base[n] },
    clock: { now: async () => Date.now(), after: () => ({ cancel() {} }) },
    fs: {
      read: async p => fs.readFileSync(p, 'utf8'),
      exists: async p => fs.existsSync(p),
      write: async (p, t) => { fs.mkdirSync(path.dirname(p), { recursive: true }); fs.writeFileSync(p, t) },
      stat: async () => { throw new Error('none') },
    },
    process: {
      run: async (argv, init) => {
        const r = spawnSync(argv[0], argv.slice(1), { env: { ...base, ...init.env, ...(who === 'perl' ? { STORE_HELPER: 'perl' } : {}) }, cwd: work, input: init.stdin ?? '', encoding: 'utf8', timeout: 60000 })
        codes.push([who, argv[1], argv[2], r.status, (r.stderr ?? '').trim().slice(0, 200)])
        if (r.error) throw r.error
        return { exitCode: r.status, stdout: r.stdout, stderr: r.stderr }
      },
    },
  }
  const d = realDeps($, {}, newState('load-1'), true)
  d.state.auto.sid = SID
  d.state.ident = await ident(d, SID)
  const watch = d.state.ident?.watch
  check(`${what}: the folder as the mod keeps it`, typeof watch === 'string' && /^C:\//.test(watch), d.state.ident)
  who = second
  const at = Date.now()
  const one = await step(d, SID, 'interrupt', () => ({ how: 'esc', at }))
  check(`${what}: the interrupt is told`, one?.rec?.acted === at && d.state.auto.untold.length === 0, { one, codes })
  const two = await step(d, SID, 'lift', () => ({ at: at + 1 }))
  check(`${what}: the next fact is told`, two !== undefined && d.state.auto.untold.length === 0, { two, codes })
  const file = `${watch}/${SID}/auto.json`
  check(`${what}: the mod reads the record the helper wrote`, fs.existsSync(file) && (await look(d, SID)) === 'ok', file)
  who = first
  const three = await step(d, SID, 'seen', () => ({ id: 'none' }))
  check(`${what}: the first helper goes on with the same record`, three?.rec?.acted === at && three.rec.rev >= (two?.rec?.rev ?? 1e9), { two, three, codes })
  check(`${what}: one record below the home`, files(home).filter(f => f.endsWith('auto.json')).length === 1, files(home).filter(f => f.endsWith('.json')))
  // a saved copy: written by the one helper, its path told by the other and opened by the mod
  const pend = `${watch}/${SID}/pending/1a2b3c4d.mod.md`
  await d.write(pend, 'text of a summary\n')
  who = second
  const sub = ['save-copy', '--sid', SID, '--nonce', '1a2b3c4d', '--from', pend, '--writer', 'mod', '--scope', 'main', '--form', 'native']
  const r = await d.run([...(await d.helperArgv()), ...sub], 20000)
  who = first
  const copy = await prevCopy(d, SID)
  const raw = copy === undefined ? undefined : await d.read(copy.replace(/^~/, home))
  check(`${what}: the saved copy is found and opened`, raw !== undefined && /^summary_text: "?not saved/m.test(raw), { r, copy, codes })
  check(`${what}: the stash is gone`, !fs.existsSync(pend), pend)
  check(`${what}: no call was refused for its words`, codes.every(c => c[3] !== 64 && c[3] !== null), codes)
}
process.exit(bad ? 1 : 0)
