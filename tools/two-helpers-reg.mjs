// The mod's imports name no file ending, and 'claude-code' gives it types alone.
import { registerHooks } from 'node:module'
import { existsSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
registerHooks({
  resolve(s, c, next) {
    if (s === 'claude-code') return { url: 'data:text/javascript,export{}', shortCircuit: true }
    if (s.startsWith('.') && !/\.(m?js|ts|json)$/.test(s)) {
      const u = new URL(s + '.ts', c.parentURL)
      if (existsSync(fileURLToPath(u))) return { url: u.href, shortCircuit: true, format: 'module-typescript' }
    }
    return next(s, c)
  },
})
