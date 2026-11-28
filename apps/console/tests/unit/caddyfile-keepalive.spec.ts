// Connexions amont de Caddy (deploy/compose/caddy/Caddyfile) : chaque `reverse_proxy` doit abandonner une
// connexion inactive AVANT que l'amont ne la ferme, sinon une requête envoyée au moment de la fermeture
// finit en 502. Ce test lit le VRAI Caddyfile ; la configuration elle-même est validée par Caddy dans la
// cible `check` de son image (workflow images.yml).
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

const CADDYFILE = fileURLToPath(new URL('../../../../deploy/compose/caddy/Caddyfile', import.meta.url))

// Délai d'inactivité de chaque amont, en secondes :
// - rmm-server:8080 : OperatorLimits::header_read_timeout (crates/server/src/operator.rs), 30 s ;
// - console:3000 : keepAliveTimeout par défaut du serveur HTTP de Node (Nitro), 5 s.
const UPSTREAM_IDLE_SECONDS: Record<string, number> = {
  '{$RMM_SERVER_UPSTREAM:rmm-server}:8080': 30,
  '{$RMM_CONSOLE_UPSTREAM:console:3000}': 5,
}

function seconds(value: string): number {
  const match = /^(\d+)(ms|s|m)$/.exec(value)
  if (!match) throw new Error(`durée illisible : ${value}`)
  const n = Number(match[1])
  return match[2] === 'ms' ? n / 1000 : match[2] === 'm' ? n * 60 : n
}

// Bloc `reverse_proxy <amont> { … }` → keepalive de son `transport http`, ou null s'il n'en a pas.
function proxies(): Map<string, number | null> {
  const lines = readFileSync(CADDYFILE, 'utf8').split('\n').map((l) => l.trim())
  const found = new Map<string, number | null>()
  for (let i = 0; i < lines.length; i++) {
    const head = /^reverse_proxy (\S+) \{$/.exec(lines[i] ?? '')
    if (!head) continue
    let depth = 1
    let keepalive: number | null = null
    for (let j = i + 1; j < lines.length && depth > 0; j++) {
      const line = lines[j] ?? ''
      if (line.startsWith('#')) continue
      const ka = /^keepalive (\S+)$/.exec(line)
      if (ka?.[1]) keepalive = seconds(ka[1])
      depth += (line.match(/\{/g) ?? []).length - (line.match(/\}/g) ?? []).length
    }
    found.set(head[1] ?? '', keepalive)
  }
  return found
}

describe('Caddyfile : connexions amont inactives', () => {
  const found = proxies()

  it('trouve chaque reverse_proxy connu, et aucun autre', () => {
    expect([...found.keys()].sort()).toEqual(Object.keys(UPSTREAM_IDLE_SECONDS).sort())
  })

  it.each(Object.entries(UPSTREAM_IDLE_SECONDS))('%s : keepalive sous le délai de l’amont', (upstream, idle) => {
    const keepalive = found.get(upstream) ?? null
    expect(keepalive, `${upstream} : transport http { keepalive … } absent`).not.toBeNull()
    expect(keepalive).toBeGreaterThan(0)
    // Marge d'au moins 1 s : l'horloge de Caddy et celle de l'amont ne partent pas au même instant.
    expect(keepalive as number).toBeLessThanOrEqual(idle - 1)
  })

  it('lit les durées de Caddy', () => {
    expect(seconds('20s')).toBe(20)
    expect(seconds('2m')).toBe(120)
    expect(seconds('500ms')).toBe(0.5)
  })
})
