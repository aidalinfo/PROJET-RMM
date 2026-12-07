// En-têtes de sécurité HTTP de la console (issue #23) : posés par Nitro sur TOUTES les réponses
// (nuxt.config.ts, `routeRules['/**']`) et par Caddy sur tout le site de la console, API comprise, avec
// HSTS en plus. Ce test lit les VRAIS fichiers ; le comportement de Caddy est vérifié par
// deploy/compose/caddy/test-proxy.sh (cible `check` de son image).
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

const NUXT_CONFIG = readFileSync(fileURLToPath(new URL('../../nuxt.config.ts', import.meta.url)), 'utf8')
const CADDYFILE = readFileSync(fileURLToPath(new URL('../../../../deploy/compose/caddy/Caddyfile', import.meta.url)), 'utf8')

const EXPECTED: Record<string, string> = {
  'X-Frame-Options': 'DENY',
  'Content-Security-Policy': "frame-ancestors 'none'; object-src 'none'; base-uri 'self'",
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'strict-origin-when-cross-origin',
}

/** Bloc `header { … }` du site de la console dans le Caddyfile : nom → valeur. */
function caddyConsoleHeaders(): Map<string, string> {
  const lines = CADDYFILE.split('\n').map((l) => l.trim())
  const site = lines.indexOf('{$RMM_CONSOLE_HOST} {')
  expect(site, 'site de la console').toBeGreaterThanOrEqual(0)
  const start = lines.indexOf('header {', site)
  expect(start, 'bloc header du site de la console').toBeGreaterThan(site)
  const found = new Map<string, string>()
  for (let i = start + 1; i < lines.length && lines[i] !== '}'; i++) {
    const m = /^(\S+)\s+"(.*)"$/.exec(lines[i] ?? '')
    if (m?.[1] && m[2] !== undefined) found.set(m[1], m[2])
  }
  return found
}

describe('en-têtes de sécurité (issue #23)', () => {
  it('Nitro les pose sur toutes les routes, pas seulement /login et /consent', () => {
    expect(NUXT_CONFIG).toContain(`'/**': { headers: SECURITY_HEADERS }`)
    expect(NUXT_CONFIG).toContain(`const CONTENT_SECURITY_POLICY = "${EXPECTED['Content-Security-Policy']}"`)
    for (const [name, value] of Object.entries(EXPECTED)) {
      if (name === 'Content-Security-Policy') continue
      expect(NUXT_CONFIG).toContain(`'${name}': '${value}'`)
    }
  })

  it('Caddy les pose sur le site de la console (API comprise), avec HSTS, en remplaçant ceux de l’amont', () => {
    const headers = caddyConsoleHeaders()
    for (const [name, value] of Object.entries(EXPECTED)) expect(headers.get(name), name).toBe(value)
    expect(headers.get('Strict-Transport-Security')).toMatch(/^max-age=\d{8,}/)
    const block = CADDYFILE.slice(CADDYFILE.indexOf('{$RMM_CONSOLE_HOST} {'))
    expect(block.slice(block.indexOf('header {'), block.indexOf('}', block.indexOf('header {')))).toContain('defer')
  })
})
