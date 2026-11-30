// Téléchargement d'un installeur de l'agent (ADR 0015) : requête authentifiée par le jeton de la console,
// refus rendus par une raison traduite, et fichier refusé si son SHA-256 diffère de celui du catalogue.
import { describe, expect, it, vi } from 'vitest'

import { createReleaseDownloader, releaseFileUrl } from '../../app/utils/agent-download'
import { sha256Hex } from '../../app/utils/sha256'

const BYTES = new TextEncoder().encode('binaire de l’agent')

async function release() {
  return { id: '6f1c0000-0000-4000-8000-000000000001', file_name: 'rmm-agent.exe', sha256: sha256Hex(BYTES) }
}

describe('téléchargement d’un installeur', () => {
  it('URL du fichier d’une version', () => {
    expect(releaseFileUrl('https://c.test/api/v1/', 'abc')).toBe('https://c.test/api/v1/agent-releases/abc/file')
  })

  it('envoie le jeton de la console et rend le fichier dont l’empreinte correspond', async () => {
    const fetch = vi.fn(async () => new Response(BYTES, { status: 200 }))
    const download = createReleaseDownloader({ baseUrl: 'https://c.test/api/v1', getToken: () => 'jeton', fetch })
    const r = await release()
    const result = await download(r)
    expect(fetch).toHaveBeenCalledWith(`https://c.test/api/v1/agent-releases/${r.id}/file`, { headers: { Authorization: 'Bearer jeton' }, cache: 'no-store' })
    expect(result.ok).toBe(true)
    if (result.ok) expect(new Uint8Array(await result.blob.arrayBuffer())).toEqual(BYTES)
  })

  it('empreinte différente : refusé, rien à enregistrer', async () => {
    const download = createReleaseDownloader({ baseUrl: 'https://c.test/api/v1', getToken: () => 'jeton', fetch: async () => new Response('autre contenu') })
    expect(await download(await release())).toEqual({ ok: false, reason: 'integrity' })
  })

  it.each([
    [401, 'forbidden'],
    [403, 'forbidden'],
    [404, 'not_found'],
    [503, 'unavailable'],
    [500, 'generic'],
  ] as const)('statut %i : %s', async (status, reason) => {
    const onUnauthorized = vi.fn()
    const download = createReleaseDownloader({ baseUrl: 'https://c.test/api/v1', getToken: () => 'jeton', onUnauthorized, fetch: async () => new Response(null, { status }) })
    expect(await download(await release())).toEqual({ ok: false, reason })
    expect(onUnauthorized).toHaveBeenCalledTimes(status === 401 ? 1 : 0)
  })

  it('connexion coupée : network', async () => {
    const download = createReleaseDownloader({ baseUrl: 'https://c.test/api/v1', getToken: () => 'jeton', fetch: async () => { throw new TypeError('réseau') } })
    expect(await download(await release())).toEqual({ ok: false, reason: 'network' })
  })
})
