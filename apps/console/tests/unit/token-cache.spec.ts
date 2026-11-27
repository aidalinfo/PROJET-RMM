// useRmmApi (CDC C.4) : le jeton de /api/auth/token est réutilisé jusqu'à peu avant son expiration.
import { describe, expect, it, vi } from 'vitest'

import { createTokenCache, jwtExpiry } from '../../app/utils/token-cache'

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

describe('createTokenCache', () => {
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
