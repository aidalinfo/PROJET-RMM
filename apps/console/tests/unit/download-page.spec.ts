// Page publique de téléchargement de l'agent Android (ADR 0027) : appels sans compte ni cookie, mot de passe
// seulement en corps POST, codes d'erreur du serveur rendus en états, lien de téléchargement absolu.
import { describe, expect, it, vi } from 'vitest'

import { createPublicDownloadClient, plausibleSlug } from '../../app/utils/download-page'

const SLUG = 'AbCdEfGhIjKlMnOpQrStUvWxYz012-_9'
const APK = { version: '0.5.0', file_name: 'rmm-agent-0.5.0.apk', size_bytes: 1234, sha256: 'ab'.repeat(32) }

const json = (body: unknown, status = 200, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json', ...headers } })

describe('page publique de téléchargement', () => {
  it('identifiant : 32 caractères base64url, sinon aucune requête', async () => {
    expect(plausibleSlug(SLUG)).toBe(true)
    expect(plausibleSlug(SLUG.slice(1))).toBe(false)
    expect(plausibleSlug(`${SLUG.slice(1)}/`)).toBe(false)
    const fetch = vi.fn()
    const client = createPublicDownloadClient({ baseUrl: 'https://c.test/api/v1', fetch })
    expect(await client.page('../machines')).toEqual({ kind: 'not_found' })
    expect(await client.link('x', 'secret')).toEqual({ kind: 'not_found' })
    expect(fetch).not.toHaveBeenCalled()
  })

  it('lit la page sans cookie ni jeton', async () => {
    const fetch = vi.fn(async () => json({ password_required: false, apk: APK }))
    const client = createPublicDownloadClient({ baseUrl: 'https://c.test/api/v1/', fetch })
    expect(await client.page(SLUG)).toEqual({ kind: 'ok', passwordRequired: false, apk: APK })
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe(`https://c.test/api/v1/download-pages/${SLUG}`)
    expect(init.credentials).toBe('omit')
    expect(new Headers(init.headers).has('Authorization')).toBe(false)
  })

  it('page inconnue ou désactivée : introuvable ; serveur en panne : erreur', async () => {
    const notFound = createPublicDownloadClient({ baseUrl: 'https://c.test/api/v1', fetch: async () => json({ code: 'not_found' }, 404) })
    expect(await notFound.page(SLUG)).toEqual({ kind: 'not_found' })
    const down = createPublicDownloadClient({ baseUrl: 'https://c.test/api/v1', fetch: async () => { throw new TypeError('réseau') } })
    expect(await down.page(SLUG)).toEqual({ kind: 'error' })
  })

  it('téléchargement : mot de passe en corps POST, lien absolu sur l’origine de l’API', async () => {
    const fetch = vi.fn(async () => json({ apk: APK, path: '/api/v1/agent-downloads/rmm_apk_x', expires_at: '2026-12-02T10:10:00Z' }, 201))
    const client = createPublicDownloadClient({ baseUrl: 'https://c.test/api/v1', fetch })
    expect(await client.link(SLUG, 'mot de passe')).toEqual({ kind: 'ok', apk: APK, url: 'https://c.test/api/v1/agent-downloads/rmm_apk_x' })
    const [url, init] = fetch.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe(`https://c.test/api/v1/download-pages/${SLUG}/link`)
    expect(url).not.toContain('mot')
    expect(init.method).toBe('POST')
    expect(JSON.parse(String(init.body))).toEqual({ password: 'mot de passe' })
    await client.link(SLUG)
    expect(JSON.parse(String((fetch.mock.calls[1] as unknown as [string, RequestInit])[1].body))).toEqual({})
  })

  it('refus rendus en états : mot de passe faux ou absent, essais épuisés, aucun APK', async () => {
    const answer = (response: Response) => createPublicDownloadClient({ baseUrl: 'https://c.test/api/v1', fetch: async () => response })
    expect(await answer(json({ code: 'invalid_password' }, 403)).link(SLUG, 'x')).toEqual({ kind: 'invalid_password' })
    expect(await answer(json({ code: 'password_required' }, 401)).link(SLUG)).toEqual({ kind: 'password_required' })
    expect(await answer(json({ code: 'no_apk' }, 404)).link(SLUG)).toEqual({ kind: 'no_apk' })
    expect(await answer(json({ code: 'not_found' }, 404)).link(SLUG)).toEqual({ kind: 'not_found' })
    expect(await answer(json({ code: 'too_many_attempts' }, 429, { 'Retry-After': '420' })).link(SLUG, 'x')).toEqual({ kind: 'locked', retryAfterSecs: 420 })
    expect(await answer(json({ code: 'internal' }, 500)).link(SLUG)).toEqual({ kind: 'error' })
  })
})
