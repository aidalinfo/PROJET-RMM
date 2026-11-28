// useRmmApi (CDC C.4) : le jeton de /api/auth/token est réutilisé jusqu'à peu avant son expiration.
import { describe, expect, it, vi } from 'vitest'

import { createTokenCache, DEFAULT_TOKEN_MARGIN_MS, jwtExpiry, jwtLifetime } from '../../app/utils/token-cache'

function jwt(payload: Record<string, unknown>): string {
  const enc = (o: unknown) => Buffer.from(JSON.stringify(o)).toString('base64url')
  return `${enc({ alg: 'EdDSA' })}.${enc(payload)}.signature`
}

describe('jwtExpiry', () => {
  it('lit exp', () => expect(jwtExpiry(jwt({ exp: 1_800_000_000 }))).toBe(1_800_000_000))
  it('null si illisible', () => {
    expect(jwtExpiry('opaque')).toBeNull()
    expect(jwtExpiry('a.!!!.c')).toBeNull()
  })
})

describe('jwtLifetime', () => {
  it('exp - iat', () => expect(jwtLifetime(jwt({ iat: 1_800_000_000, exp: 1_800_000_300 }))).toBe(300))
  it('null sans iat, ou durée nulle', () => {
    expect(jwtLifetime(jwt({ exp: 1_800_000_000 }))).toBeNull()
    expect(jwtLifetime(jwt({ iat: 1_800_000_000, exp: 1_800_000_000 }))).toBeNull()
  })
})

describe('createTokenCache', () => {
  // Jeton de 5 min (ADR 0002) ; le vérificateur Rust tolère 10 s après `exp`.
  const TTL = 300

  it('jeton de 5 min : réutilisé jusqu’à 30 s avant expiration, jamais présenté expiré', async () => {
    let now = 1_000_000_000_000
    const fetchToken = vi.fn(async () => {
      const iat = Math.floor(now / 1000)
      return jwt({ iat, exp: iat + TTL })
    })
    const cache = createTokenCache(fetchToken, { now: () => now })
    expect(DEFAULT_TOKEN_MARGIN_MS).toBe(30_000)
    const issuedAt = now
    const a = await cache.get()
    now = issuedAt + (TTL * 1000 - DEFAULT_TOKEN_MARGIN_MS) - 1
    expect(await cache.get()).toBe(a)
    expect(fetchToken).toHaveBeenCalledTimes(1)
    now = issuedAt + (TTL * 1000 - DEFAULT_TOKEN_MARGIN_MS)
    const b = await cache.get()
    expect(b).not.toBe(a)
    expect(fetchToken).toHaveBeenCalledTimes(2)
    // Le jeton présenté a toujours au moins la marge devant lui : jamais expiré côté API.
    expect((jwtExpiry(a) as number) * 1000 - (issuedAt + TTL * 1000 - DEFAULT_TOKEN_MARGIN_MS - 1)).toBeGreaterThan(0)
  })

  it('horloge du poste en retard de 2 min : l’expiration est comptée depuis la réception (exp - iat)', async () => {
    const serverNow = 1_000_000_000_000
    let now = serverNow - 120_000
    const fetchToken = vi.fn(async () => jwt({ iat: serverNow / 1000, exp: serverNow / 1000 + TTL }))
    const cache = createTokenCache(fetchToken, { now: () => now })
    const received = now
    await cache.get()
    // 4 min 30 s après réception (horloge locale) : renouvelé, alors que `exp` lu localement paraîtrait loin.
    now = received + 270_000
    await cache.get()
    expect(fetchToken).toHaveBeenCalledTimes(2)
  })

  it('marge plus grande que la durée de vie : bornée à la moitié, le jeton reste réutilisé', async () => {
    let now = 1_000_000_000_000
    const fetchToken = vi.fn(async () => jwt({ iat: Math.floor(now / 1000), exp: Math.floor(now / 1000) + 40 }))
    const cache = createTokenCache(fetchToken, { now: () => now, marginMs: 60_000 })
    await cache.get()
    now += 19_000
    await cache.get()
    expect(fetchToken).toHaveBeenCalledTimes(1)
    now += 1_000
    await cache.get()
    expect(fetchToken).toHaveBeenCalledTimes(2)
  })

  it('invalidate pendant une demande en vol : le jeton de l’ancienne organisation n’est pas gardé', async () => {
    let n = 0
    let release: (() => void) | null = null
    const fetchToken = vi.fn(async () => {
      const id = ++n
      if (id === 1) await new Promise<void>((r) => (release = r))
      return jwt({ iat: 1, exp: 9_999_999_999, n: id })
    })
    const cache = createTokenCache(fetchToken)
    const first = cache.get()
    cache.invalidate()
    ;(release as unknown as () => void)()
    await first
    await cache.get()
    expect(fetchToken).toHaveBeenCalledTimes(2)
  })

  it('réutilise le jeton tant qu\'il est valide, puis en redemande un', async () => {
    let now = 1_000_000_000_000
    let n = 0
    const fetchToken = vi.fn(async () => jwt({ exp: Math.floor(now / 1000) + 900, n: ++n }))
    const cache = createTokenCache(fetchToken, { now: () => now, marginMs: 30_000 })
    const a = await cache.get()
    expect(await cache.get()).toBe(a)
    expect(fetchToken).toHaveBeenCalledTimes(1)
    now += 880_000 // à 20 s de l'expiration : dans la marge
    const b = await cache.get()
    expect(b).not.toBe(a)
    expect(fetchToken).toHaveBeenCalledTimes(2)
  })

  it('une seule demande en vol', async () => {
    const fetchToken = vi.fn(async () => jwt({ exp: 9_999_999_999 }))
    const cache = createTokenCache(fetchToken)
    await Promise.all([cache.get(), cache.get(), cache.get()])
    expect(fetchToken).toHaveBeenCalledTimes(1)
  })

  it('invalidate force une nouvelle demande (changement d\'organisation, 401)', async () => {
    const fetchToken = vi.fn(async () => jwt({ exp: 9_999_999_999 }))
    const cache = createTokenCache(fetchToken)
    await cache.get()
    cache.invalidate()
    await cache.get()
    expect(fetchToken).toHaveBeenCalledTimes(2)
  })

  it("une erreur n'est pas mise en cache", async () => {
    const fetchToken = vi.fn().mockRejectedValueOnce(new Error('401')).mockResolvedValueOnce(jwt({ exp: 9_999_999_999 }))
    const cache = createTokenCache(fetchToken)
    await expect(cache.get()).rejects.toThrow('401')
    await expect(cache.get()).resolves.toContain('.')
  })
})
