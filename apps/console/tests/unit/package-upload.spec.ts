// Dépôt du fichier d'une version (lot 5) : envoi **en flux brut** (`application/octet-stream`, le
// fichier lui-même comme corps, pas de JSON ni de formulaire), jeton porté, progression relayée, et
// refus du serveur rendus avec leur statut et leur code (413, 409).
import { describe, expect, it, vi } from 'vitest'

import { createPackageUploader, type UploadXhr } from '../../app/utils/package-upload'

const VERSION = '11111111-1111-4111-8111-111111111111'

class FakeXhr implements UploadXhr {
  static last: FakeXhr | null = null
  status = 0
  responseText = ''
  upload: UploadXhr['upload'] = { onprogress: null }
  onload: (() => void) | null = null
  onerror: (() => void) | null = null
  onabort: (() => void) | null = null
  method = ''
  url = ''
  headers: Record<string, string> = {}
  body: Blob | null = null
  constructor() {
    FakeXhr.last = this
  }
  open(method: string, url: string) {
    this.method = method
    this.url = url
  }
  setRequestHeader(name: string, value: string) {
    this.headers[name] = value
  }
  send(body: Blob) {
    this.body = body
  }
  progress(loaded: number, total: number) {
    this.upload.onprogress?.({ loaded, total, lengthComputable: true })
  }
  respond(status: number, body: unknown) {
    this.status = status
    this.responseText = JSON.stringify(body)
    this.onload?.()
  }
}

function setup(onUnauthorized = vi.fn()) {
  const upload = createPackageUploader({ baseUrl: 'https://console.rmm.test/api/v1/', getToken: async () => 'jeton', onUnauthorized, createXhr: () => new FakeXhr() })
  return { upload, onUnauthorized }
}

const file = () => new File([new Uint8Array(1000)], 'setup 7z.msi', { type: 'application/x-msi' })
const tick = () => new Promise((r) => setTimeout(r, 0))

describe('dépôt du fichier d’une version', () => {
  it('envoie le fichier brut en PUT, avec son nom en paramètre, et relaie la progression', async () => {
    const { upload } = setup()
    const progress: number[] = []
    const f = file()
    const done = upload(VERSION, f, (p) => progress.push(Math.round((p.loaded / p.total) * 100)))
    await tick()
    const xhr = FakeXhr.last!
    expect(xhr.method).toBe('PUT')
    expect(xhr.url).toBe(`https://console.rmm.test/api/v1/package-versions/${VERSION}/file?file_name=setup%207z.msi`)
    expect(xhr.headers).toEqual({ Authorization: 'Bearer jeton', 'Content-Type': 'application/octet-stream' })
    expect(xhr.body).toBe(f)
    xhr.progress(250, 1000)
    xhr.progress(1000, 1000)
    const version = { id: VERSION, size_bytes: 1000, sha256: 'ab'.repeat(32) }
    xhr.respond(200, version)
    await expect(done).resolves.toEqual({ ok: true, version })
    expect(progress).toEqual([25, 100, 100])
  })

  it.each([
    [413, 'too_large'],
    [409, 'quota_exceeded'],
    [409, 'conflict'],
    [503, 'repository_unavailable'],
  ])('refus %i %s : statut et code rendus', async (status, code) => {
    const { upload } = setup()
    const done = upload(VERSION, file(), () => {})
    await tick()
    FakeXhr.last!.respond(status, { code, message: code })
    await expect(done).resolves.toEqual({ ok: false, status, code })
  })

  it('connexion coupée en cours d’envoi : statut 0, sans code', async () => {
    const { upload } = setup()
    const done = upload(VERSION, file(), () => {})
    await tick()
    FakeXhr.last!.onerror?.()
    await expect(done).resolves.toEqual({ ok: false, status: 0 })
  })

  it('401 : le jeton est invalidé', async () => {
    const { upload, onUnauthorized } = setup()
    const done = upload(VERSION, file(), () => {})
    await tick()
    FakeXhr.last!.respond(401, { code: 'unauthenticated', message: '' })
    await expect(done).resolves.toEqual({ ok: false, status: 401, code: 'unauthenticated' })
    expect(onUnauthorized).toHaveBeenCalledOnce()
  })
})
