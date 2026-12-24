// Configuration type du profil candidat CSPN (deploy/compose/.env.cspn.example, issue #71) : le modèle remis
// à un installateur extérieur reste conforme à ses propres règles et aux variables que la pile lit vraiment.
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

import { inCidrs, parseCidr, parseCidrList, parseIp } from '../../server/lib/ip-filter'

const read = (path: string) => readFileSync(fileURLToPath(new URL(`../../../../${path}`, import.meta.url)), 'utf8')

const compose = read('deploy/compose/docker-compose.yml')
const entries = read('deploy/compose/.env.cspn.example')
  .split('\n')
  .filter((line) => /^[A-Z]/.test(line))
  .map((line): [string, string] => [line.slice(0, line.indexOf('=')), line.slice(line.indexOf('=') + 1)])
const env = Object.fromEntries(entries)

describe('.env.cspn.example : configuration type du profil candidat (issue #71)', () => {
  it('ne nomme chaque variable qu’une fois, et seulement des variables lues par docker-compose.yml', () => {
    expect(new Set(entries.map(([name]) => name)).size).toBe(entries.length)
    for (const [name] of entries) expect(compose, name).toMatch(new RegExp(`\\$\\{${name}[:}-]`))
  })

  it('restreint la console : liste non vide, séparée par des espaces, adresses de documentation seulement', () => {
    const raw = env.RMM_CONSOLE_ALLOWED_CIDRS ?? ''
    expect(raw).not.toContain(',') // Caddy ne lit que des espaces
    const cidrs = parseCidrList(raw)
    expect(cidrs.length).toBeGreaterThan(0)
    const documentation = ['192.0.2.0/24', '198.51.100.0/24', '203.0.113.0/24', '2001:db8::/32'].map(parseCidr)
    for (const [range, bits] of cidrs) {
      expect(bits).toBeGreaterThan(0)
      expect(inCidrs(range, documentation), range.toString()).toBe(true)
    }
    // Ni la passerelle du pont ni un conteneur ne sont des clients autorisés.
    for (const internal of ['172.30.0.1', '172.30.0.10', 'fd72:6d6d::1', 'fd72:6d6d::10']) {
      const ip = parseIp(internal)
      expect(ip && inCidrs(ip, cidrs), internal).toBe(false)
    }
  })

  it('désigne les trois images par une empreinte à remplacer, jamais par un tag', () => {
    for (const name of ['RMM_SERVER_IMAGE', 'RMM_CONSOLE_IMAGE', 'RMM_CADDY_IMAGE']) {
      expect(env[name], name).toMatch(/^[a-z0-9./-]+@sha256:A_REMPLACER$/)
    }
  })

  it('n’embarque aucun secret et laisse vides les options hors profil', () => {
    for (const [name, value] of entries) {
      if (/PASSWORD|SECRET|TOKEN|_KEY$/.test(name) || /^(RMM_MCP_|STRIPE_|RMM_BILLING_|RMM_FEEDBACK_|RMM_ESIGN_|BREVO_)/.test(name)) {
        expect(value, name).toBe('')
      }
    }
    // Secrets exigés par la pile : présents et vides, pour que generate-secrets.sh les remplisse.
    for (const [, name] of compose.matchAll(/\$\{([A-Z_]*(?:PASSWORD|SECRET)):\?/g)) expect(env[name ?? ''], name).toBe('')
    expect(env.RMM_MCP_RESOURCE).toBe('')
    expect(env.RMM_HOSTING_MODE).toBe('self-hosted')
    expect(env.RMM_SIGNUP_MODE).toBe('invitation')
  })

  it('le proxy de confiance n’est pas réglable depuis .env', () => {
    expect(env.RMM_TRUSTED_PROXIES).toBeUndefined()
    expect(compose).not.toMatch(/\$\{RMM_TRUSTED_PROXIES/)
  })
})
