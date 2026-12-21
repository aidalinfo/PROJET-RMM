// Preuve de travail ALTCHA (issue #205) : défi signé, expirant, à usage unique ; route de défi.
import { createHash } from 'node:crypto'

import { describe, expect, it } from 'vitest'

import { ALTCHA_MAX_NUMBER, ALTCHA_TTL_MS, createAltchaChallenge, createUsedChallenges, handleAltchaChallenge, verifyAltchaPayload, type AltchaChallenge } from '../../server/lib/altcha'
import { createRateLimiter, type LeadConfig } from '../../server/lib/lead'

const KEY = 'k'.repeat(32)
const sha = (t: string) => createHash('sha256').update(t).digest('hex')

/** Ce que fait le widget : retrouver le nombre par essais successifs, puis encoder la solution. */
const numbers = new WeakMap<AltchaChallenge, number>()
function solve(c: AltchaChallenge, over: Record<string, unknown> = {}): string {
  // Une seule recherche par défi (jusqu'à 1 000 000 de hachages) : les variantes altérées réutilisent le nombre.
  let number = numbers.get(c)
  if (number === undefined) {
    number = 0
    while (sha(`${c.salt}${number}`) !== c.challenge) number++
    numbers.set(c, number)
  }
  return Buffer.from(JSON.stringify({ algorithm: c.algorithm, challenge: c.challenge, number, salt: c.salt, signature: c.signature, ...over })).toString('base64')
}

describe('défi et vérification', () => {
  it('une solution valable est acceptée une seule fois', () => {
    const c = createAltchaChallenge(KEY, 1_000_000)
    const used = createUsedChallenges()
    const payload = solve(c)
    expect(c.maxnumber).toBe(ALTCHA_MAX_NUMBER)
    expect(verifyAltchaPayload(payload, KEY, used, 1_000_001)).toBe(true)
    expect(verifyAltchaPayload(payload, KEY, used, 1_000_002)).toBe(false)
  })
  it('un défi expiré est refusé', () => {
    const c = createAltchaChallenge(KEY, 1_000_000)
    expect(verifyAltchaPayload(solve(c), KEY, createUsedChallenges(), 1_000_000 + ALTCHA_TTL_MS + 1000)).toBe(false)
  })
  it('un défi signé avec une autre clé est refusé', () => {
    expect(verifyAltchaPayload(solve(createAltchaChallenge('x'.repeat(32), 1_000_000)), KEY, createUsedChallenges(), 1_000_001)).toBe(false)
  })
  it('un mauvais nombre, un sel ou une signature altérés, un autre algorithme : refusés', () => {
    const c = createAltchaChallenge(KEY, 1_000_000)
    const used = createUsedChallenges()
    const ok = solve(c)
    expect(verifyAltchaPayload(solve(c, { number: (numbers.get(c) ?? 0) + 1 }), KEY, used, 1_000_001)).toBe(false)
    expect(verifyAltchaPayload(solve(c, { signature: '0'.repeat(64) }), KEY, used, 1_000_001)).toBe(false)
    expect(verifyAltchaPayload(solve(c, { salt: `${c.salt}x` }), KEY, used, 1_000_001)).toBe(false)
    expect(verifyAltchaPayload(solve(c, { algorithm: 'SHA-1' }), KEY, used, 1_000_001)).toBe(false)
    // aucun de ces essais n'a consommé le défi
    expect(verifyAltchaPayload(ok, KEY, used, 1_000_001)).toBe(true)
  })
  it('un sel dont l’expiration est repoussée casse la signature', () => {
    const c = createAltchaChallenge(KEY, 1_000_000)
    const forged = { ...c, salt: c.salt.replace(/expires=\d+/, 'expires=99999999999') }
    expect(verifyAltchaPayload(Buffer.from(JSON.stringify({ ...forged, number: 1 })).toString('base64'), KEY, createUsedChallenges(), 1_000_001)).toBe(false)
  })
  it.each([undefined, null, 42, '', 'pas du base64 json', Buffer.from('[]').toString('base64'), 'x'.repeat(3000)])('charge inutilisable %#', (p) => {
    expect(verifyAltchaPayload(p, KEY, createUsedChallenges())).toBe(false)
  })
  it('la table des défis consommés est bornée sans oublier un défi valide', () => {
    const used = createUsedChallenges(2)
    expect(used.consume('a', 0)).toBe(true)
    expect(used.consume('b', 0)).toBe(true)
    expect(used.consume('c', 1)).toBe(false) // pleine de défis valides : refus plutôt que rejeu possible
    expect(used.consume('c', ALTCHA_TTL_MS + 120_000)).toBe(true)
  })
})

describe('route de défi', () => {
  const ORIGIN = 'https://site.example.test'
  const config: LeadConfig = { apiKey: 'k', altchaKey: KEY, lists: {}, allowedOrigins: [ORIGIN] }
  const ask = (over: Partial<Parameters<typeof handleAltchaChallenge>[0]> = {}, cfg: LeadConfig | null = config, limiter = createRateLimiter(30, 60_000), globalLimiter = createRateLimiter(1000, 60_000)) =>
    handleAltchaChallenge({ method: 'GET', origin: ORIGIN, ip: '203.0.113.7', ...over }, { config: cfg, limiter, globalLimiter })

  it('émet un défi sans cache, avec les en-têtes CORS de l’origine admise', () => {
    const res = ask()
    expect(res.status).toBe(200)
    expect(res.headers['Cache-Control']).toBe('no-store')
    expect(res.headers['Access-Control-Allow-Origin']).toBe(ORIGIN)
    expect(res.body).toMatchObject({ algorithm: 'SHA-256', maxnumber: ALTCHA_MAX_NUMBER })
    expect(JSON.stringify(res.body)).not.toContain(KEY)
  })
  it('sans configuration 503, origine inconnue 403, méthode 405, préflight 204', () => {
    expect(ask({}, null).status).toBe(503)
    expect(ask({ origin: 'https://pirate.example' }).status).toBe(403)
    expect(ask({ method: 'POST' }).status).toBe(405)
    expect(ask({ method: 'OPTIONS' }).status).toBe(204)
  })
  it('limite de débit par adresse', () => {
    const limiter = createRateLimiter(1, 60_000)
    expect(ask({}, config, limiter).status).toBe(200)
    expect(ask({}, config, limiter).status).toBe(429)
  })
  it('#306 : une autre adresse du même /64 IPv6 partage la limite ; un autre /64 non', () => {
    const limiter = createRateLimiter(1, 60_000)
    expect(ask({ ip: '2001:db8:1:2::1' }, config, limiter).status).toBe(200)
    expect(ask({ ip: '2001:db8:1:2:ffff:abcd:1234:5678' }, config, limiter).status).toBe(429)
    expect(ask({ ip: '2001:db8:1:3::1' }, config, limiter).status).toBe(200)
  })
  it('#306 : plafond de toute l’instance atteint depuis des adresses distinctes : 503 avec Retry-After', () => {
    const limiter = createRateLimiter(30, 60_000)
    const globalLimiter = createRateLimiter(2, 60_000)
    expect(ask({ ip: '198.51.100.1' }, config, limiter, globalLimiter).status).toBe(200)
    expect(ask({ ip: '198.51.100.2' }, config, limiter, globalLimiter).status).toBe(200)
    const capped = ask({ ip: '198.51.100.3' }, config, limiter, globalLimiter)
    expect(capped.status).toBe(503)
    expect(Number(capped.headers['Retry-After'])).toBeGreaterThan(0)
  })
})
