// The mod on Windows (W-MOD): how a helper call starts (W-MOD-1), which
// paths count as absolute (W-MOD-2) and where the home folder comes from (W-MOD-3, W-PATH-4).
// Dormant: WINDOWS_ROUTING stays false until round RW turns it on after probe P-W5, so on every
// platform the mod starts `launcherPath()` itself, reads HOME only, keeps a watch folder only when
// it starts with `/` and abbreviates `~` case-sensitively, as before this file existed.

/** RW turns this on after P-W5; while false no Windows branch runs anywhere. */
export const WINDOWS_ROUTING: boolean = false
/** P-W5's answer: `$.process.run` starts the Windows entry (`launcherPath()` + `.exe`) directly. Unknown until the probe runs. */
export const EXE_STARTS: boolean = false

/** The two switches: `on` is WINDOWS_ROUTING, `exe` is EXE_STARTS (tests pass their own). */
export type Route = { on: boolean; exe: boolean }
export const ROUTE: Route = { on: WINDOWS_ROUTING, exe: EXE_STARTS }

/** Git for Windows' default bash, in the W-PATH-1 form. */
export const GIT_BASH_DEFAULT = 'C:/Program Files/Git/bin/bash.exe'

/**
 * What the Windows branches read from the engine. Every read answers undefined (or false) when
 * it fails; the real one is `hostOf($)` in deps.ts, tests pass a fake.
 */
export type Host = {
  /** `$.plugin.root`. */
  root: string
  /** `$.env.get('OS')`. */
  os(): Promise<string | undefined>
  /** `$.env.get('CLAUDE_CODE_GIT_BASH_PATH')`. */
  gitBashPath(): Promise<string | undefined>
  /** `$.env.get('USERPROFILE')`. */
  userProfile(): Promise<string | undefined>
  /** `$.fs.exists(path)`. */
  exists(path: string): Promise<boolean>
}

/**
 * Windows, from what the mod API gives (its types have no platform field): `OS` is `Windows_NT`,
 * or the plugin root starts with a drive letter.
 */
export function isWindows(os: string | undefined, root: string): boolean {
  return os === 'Windows_NT' || /^[A-Za-z]:[\\/]/.test(root)
}

/**
 * A Windows path in the one output form (W-PATH-1, the vectors of tests/vectors/w_path_1.jsonl):
 * no `\\?\` prefix, `\\?\UNC\srv\share` and `\\srv\share` as `//srv/share`, each backslash one
 * slash, an upper-case drive letter; nothing else changes. The MSYS form `/c/x` is left as it is:
 * W-PATH-2 reads no `/c/` (a settled choice).
 */
export function windowsPath(p: string): string {
  let s = p
  if (s.startsWith('\\\\?\\UNC\\')) s = '\\\\' + s.slice(8)
  else if (s.startsWith('\\\\?\\')) s = s.slice(4)
  s = s.split('\\').join('/')
  return /^[a-z]:/.test(s) ? s.charAt(0).toUpperCase() + s.slice(1) : s
}

/** A drive-letter or UNC path in the W-PATH-1 form (`C:/…`, `//…`). */
function windowsForm(p: string): boolean {
  return /^[A-Za-z]:\//.test(p) || p.startsWith('//')
}

/**
 * W-MOD-2: an absolute path as the helper writes it: `/…` (a UNC `//…` too), and with the Windows
 * branches on also the W-PATH-1 drive form `X:/…`.
 */
export function isAbsolute(p: string, on: boolean = WINDOWS_ROUTING): boolean {
  return p.startsWith('/') || (on && /^[A-Z]:\//.test(p))
}

/**
 * Whether `path` is `home` or under it (`~` abbreviation, W-MOD-3). With the Windows branches on
 * and a home in the Windows form, the prefix is compared case-insensitively (NTFS is, by default).
 * The prefix is `path`'s own first `home.length` characters, so `'~' + path.slice(home.length)`
 * stays right.
 */
export function underHome(path: string, home: string, on: boolean = WINDOWS_ROUTING): boolean {
  if (path === home || path.startsWith(home + '/')) return true
  if (!on || !windowsForm(home) || path.length < home.length) return false
  const next = path.charAt(home.length)
  return path.slice(0, home.length).toLowerCase() === home.toLowerCase() && (next === '' || next === '/')
}

/** W-PATH-4 on Windows: HOME when set and not empty, else USERPROFILE; in the W-PATH-1 form. */
export function windowsHome(home: string | undefined, userProfile: string | undefined): string | undefined {
  const h = home !== undefined && home !== '' ? home : userProfile
  return h === undefined || h === '' ? undefined : windowsPath(h)
}

/** Git Bash: CLAUDE_CODE_GIT_BASH_PATH when it names a file that exists, else the default install path when it exists. */
export async function gitBash(host: Host): Promise<string | undefined> {
  const env = await host.gitBashPath()
  if (env !== undefined && env !== '' && (await host.exists(env))) return env
  return (await host.exists(GIT_BASH_DEFAULT)) ? GIT_BASH_DEFAULT : undefined
}

/**
 * W-MOD-1: the argv that starts the helper, before the subcommand. `launcher` is
 * `launcherPath(root, name)`. With the Windows branches off, or off Windows, `[launcher]` (the
 * argv the mod has always run; the host is not read when they are off). On Windows:
 * `[<launcher>.exe]` when P-W5 showed `$.process.run` starts it, else `[<bash>, <launcher>]` when
 * Git Bash is found, else null: no way to start the helper (the helper-missing path).
 */
export async function helperArgv(launcher: string, host: Host, route: Route = ROUTE): Promise<readonly string[] | null> {
  if (!route.on || !isWindows(await host.os(), host.root)) return [launcher]
  if (route.exe) return [launcher + '.exe']
  const bash = await gitBash(host)
  return bash === undefined ? null : [bash, launcher]
}
