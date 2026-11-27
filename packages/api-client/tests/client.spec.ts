import { describe, expect, it, vi } from 'vitest'
import { createRmmApiClient } from '../src/index'

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } })
}

describe('createRmmApiClient', () => {
  it('envoie le jeton et vise la base donnée', async () => {
    const seen: Request[] = []
    const client = createRmmApiClient({
      baseUrl: 'https://console.rmm.test/api/v1',
      getToken: async () => 'jeton-de-test',
      fetch: async (request) => {
        seen.push(request)
        return jsonResponse(200, { items: [], next_offset: null, total: 0 })
      },
    })
    const { data, error } = await client.GET('/machines', { params: { query: { status: 'online', limit: 25 } } })
    expect(error).toBeUndefined()
    expect(data?.total).toBe(0)
    expect(seen).toHaveLength(1)
    const url = new URL(seen[0]!.url)
    expect(url.pathname).toBe('/api/v1/machines')
    expect(url.searchParams.get('status')).toBe('online')
    expect(seen[0]!.headers.get('Authorization')).toBe('Bearer jeton-de-test')
  })

  it("signale un 401 et rend l'erreur typée", async () => {
    const onUnauthorized = vi.fn()
    const client = createRmmApiClient({
      baseUrl: 'https://console.rmm.test/api/v1',
      getToken: () => 'expiré',
      onUnauthorized,
      fetch: async () => jsonResponse(401, { code: 'unauthenticated', message: 'jeton absent, invalide ou expiré' }),
    })
    const { error } = await client.GET('/me')
    expect(onUnauthorized).toHaveBeenCalledOnce()
    expect(error?.code).toBe('unauthenticated')
  })
})
