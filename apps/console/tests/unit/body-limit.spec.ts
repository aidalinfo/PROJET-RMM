// Lecture bornée du corps (issue #296) : sur un vrai serveur HTTP de Node, un corps en `Transfer-Encoding:
// chunked`, sans `Content-Length`, au-delà de la borne répond 413 et la lecture s'arrête à la borne ; la route
// publique des formulaires répond 503 sans lire le corps quand la fonction est désactivée, et 413 sans
// accumuler le corps quand elle est active. Aucun appel réseau sortant.
//
// Mesure côté serveur : octets lus sur la socket au moment de répondre (`socket.bytesRead`). Sans borne, tout
// le corps envoyé (1 Mio) est lu avant la réponse ; avec la borne, au plus la borne et quelques tampons
// (16 Kio du flux de la requête, 64 Kio par lecture de socket, en-têtes).
import { once } from 'node:events'
import { createServer, request as httpRequest, type Server } from 'node:http'
import type { AddressInfo } from 'node:net'

import { createApp, defineEventHandler, setResponseHeader, setResponseStatus, toNodeListener, type EventHandler } from 'h3'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { AUTH_MAX_BODY_BYTES, authBodyLimit, readBoundedBody, readEventBodyWithin, STRIPE_WEBHOOK_MAX_BODY_BYTES } from '../../server/lib/body-limit'

const MIB = 1024 * 1024
/** Octets lus sur la socket au-delà de la borne, tampons compris : bien en dessous du Mio envoyé. */
const SOCKET_SLACK = 192 * 1024

const servers: Server[] = []
afterEach(async () => {
  for (const s of servers.splice(0)) {
    s.closeAllConnections()
    await new Promise((r) => s.close(r))
  }
  vi.unstubAllEnvs()
  vi.restoreAllMocks()
  vi.resetModules()
})

interface Served {
  port: number
  /** Réponses du serveur : statut et octets lus sur la socket au moment de répondre. */
  responses: { status: number; bytesRead: number }[]
}

async function serve(handler: EventHandler): Promise<Served> {
  const responses: Served['responses'] = []
  const app = createApp({
    onBeforeResponse(event) {
      responses.push({ status: event.node.res.statusCode, bytesRead: event.node.req.socket.bytesRead })
    },
  })
  app.use(handler)
  const server = createServer(toNodeListener(app))
  servers.push(server)
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  return { port: (server.address() as AddressInfo).port, responses }
}

/**
 * POST en chunked, sans Content-Length : envoie jusqu'à `total` octets par morceaux de 16 Kio, et s'arrête dès
 * que la réponse arrive ou que la connexion est fermée (une remise à zéro par le serveur est une issue admise :
 * le serveur ne lit plus).
 */
function postChunked(port: number, path: string, total: number, headers: Record<string, string> = {}): Promise<{ status: number | null; body: string }> {
  return new Promise((resolve) => {
    const req = httpRequest({ host: '127.0.0.1', port, path, method: 'POST', headers: { 'content-type': 'application/json', ...headers } })
    let done = false
    const finish = (status: number | null, body: string) => {
      if (done) return
      done = true
      resolve({ status, body })
    }
    req.on('response', (res) => {
      let body = ''
      res.setEncoding('utf8')
      res.on('data', (c: string) => (body += c))
      res.on('end', () => finish(res.statusCode ?? null, body))
      res.on('error', () => finish(res.statusCode ?? null, body))
    })
    req.on('error', () => finish(null, ''))
    req.on('close', () => setTimeout(() => finish(null, ''), 50))
    const chunk = Buffer.alloc(16 * 1024, 0x61)
    let sent = 0
    const pump = () => {
      while (!done && sent < total) {
        sent += chunk.length
        if (!req.write(chunk)) return void req.once('drain', pump)
      }
      if (!done) req.end()
    }
    pump()
  })
}

/** Petit corps en deux morceaux (chunked), requête terminée : la réponse arrive toujours. */
function postSmall(port: number, path: string, parts: string[], headers: Record<string, string> = {}): Promise<{ status: number; body: string; connection: string | undefined }> {
  return new Promise((resolve, reject) => {
    const req = httpRequest({ host: '127.0.0.1', port, path, method: 'POST', headers: { 'content-type': 'application/json', ...headers } })
    req.on('response', (res) => {
      let body = ''
      res.setEncoding('utf8')
      res.on('data', (c: string) => (body += c))
      res.on('end', () => resolve({ status: res.statusCode ?? 0, body, connection: res.headers.connection }))
    })
    req.on('error', reject)
    for (const part of parts.slice(0, -1)) req.write(part)
    req.end(parts.at(-1))
  })
}

describe('readBoundedBody', () => {
  it('Content-Length annoncé au-delà de la borne : refusé sans rien lire', async () => {
    const source = { headers: { 'content-length': '9000' }, on: vi.fn(), removeListener: vi.fn(), pause: vi.fn() }
    expect(await readBoundedBody(source, 8192)).toEqual({ ok: false, reason: 'too_large' })
    expect(source.on).not.toHaveBeenCalled()
  })
  it('Content-Length illisible : traité comme trop grand', async () => {
    const source = { headers: { 'content-length': '12abc' }, on: vi.fn(), removeListener: vi.fn(), pause: vi.fn() }
    expect(await readBoundedBody(source, 8192)).toEqual({ ok: false, reason: 'too_large' })
  })
  it('ni longueur ni morceaux : corps vide, sans attendre le flux', async () => {
    const source = { headers: {}, on: vi.fn(), removeListener: vi.fn(), pause: vi.fn() }
    expect(await readBoundedBody(source, 10)).toEqual({ ok: true, body: Buffer.alloc(0) })
    expect(source.on).not.toHaveBeenCalled()
  })
  it('bornes par chemin de Better Auth : webhook Stripe plus large, le reste à 64 Kio', () => {
    expect(authBodyLimit('/api/auth/stripe/webhook')).toBe(STRIPE_WEBHOOK_MAX_BODY_BYTES)
    expect(authBodyLimit('/api/auth/sign-in/email')).toBe(AUTH_MAX_BODY_BYTES)
    expect(authBodyLimit('/api/auth/oauth2/register?x=1')).toBe(AUTH_MAX_BODY_BYTES)
    expect(authBodyLimit('/api/auth/stripe/webhook/../../oauth2/token')).toBe(AUTH_MAX_BODY_BYTES)
  })
})

describe('#296 : serveur HTTP réel, corps en chunked sans Content-Length', () => {
  const MAX = 8 * 1024

  function bounded(): EventHandler {
    return defineEventHandler(async (event) => {
      const read = await readEventBodyWithin(event, MAX)
      if (!read.ok) {
        setResponseHeader(event, 'connection', 'close')
        setResponseStatus(event, 413)
        return { error: 'payload_too_large' }
      }
      return { bytes: read.body.length }
    })
  }

  it('1 Mio en chunked : 413 et lecture arrêtée à la borne', async () => {
    const served = await serve(bounded())
    const res = await postChunked(served.port, '/', MIB)
    expect(served.responses).toHaveLength(1)
    expect(served.responses[0]?.status).toBe(413)
    expect(served.responses[0]?.bytesRead).toBeLessThan(MAX + SOCKET_SLACK)
    if (res.status !== null) expect(res.status).toBe(413)
  })

  it('un octet de plus que la borne, requête terminée : 413 et connexion fermée', async () => {
    const served = await serve(bounded())
    const res = await postSmall(served.port, '/', ['a'.repeat(MAX), 'b'])
    expect([res.status, res.connection]).toEqual([413, 'close'])
  })

  it('corps sous la borne en chunked : lu en entier', async () => {
    const served = await serve(bounded())
    const res = await postSmall(served.port, '/', ['{"a":', '1}'])
    expect([res.status, res.body]).toEqual([200, JSON.stringify({ bytes: 7 })])
    const exact = await postSmall(served.port, '/', ['a'.repeat(MAX - 1), 'b'])
    expect([exact.status, exact.body]).toEqual([200, JSON.stringify({ bytes: MAX })])
  })

  it('route des formulaires désactivée (pas de BREVO_API_KEY) : 503 sans lire le corps', async () => {
    vi.stubEnv('BREVO_API_KEY', '')
    const { default: lead } = await import('../../server/api/public/lead')
    const served = await serve(lead)
    await postChunked(served.port, '/api/public/lead', MIB, { origin: 'https://site.example.test' })
    expect(served.responses[0]?.status).toBe(503)
    expect(served.responses[0]?.bytesRead).toBeLessThan(SOCKET_SLACK)
    const small = await postSmall(served.port, '/api/public/lead', ['{}'], { origin: 'https://site.example.test' })
    expect([small.status, JSON.parse(small.body)]).toEqual([503, { error: 'unavailable' }])
  })

  it('route des formulaires active : 1 Mio en chunked, 413 et lecture arrêtée à la borne, rien vers Brevo', async () => {
    vi.stubEnv('BREVO_API_KEY', 'cle-factice')
    vi.stubEnv('ALTCHA_HMAC_KEY', 'k'.repeat(32))
    vi.stubEnv('RMM_LEAD_LIST_NEWSLETTER', '42')
    vi.stubEnv('RMM_LEAD_ALLOWED_ORIGINS', 'https://site.example.test')
    const fetchSpy = vi.spyOn(globalThis, 'fetch')
    const { default: lead } = await import('../../server/api/public/lead')
    const served = await serve(lead)
    const headers = { origin: 'https://site.example.test', 'x-rmm-client-ip': '203.0.113.9' }
    await postChunked(served.port, '/api/public/lead', MIB, headers)
    expect(served.responses[0]?.status).toBe(413)
    expect(served.responses[0]?.bytesRead).toBeLessThan(8 * 1024 + SOCKET_SLACK)
    const over = await postSmall(served.port, '/api/public/lead', ['x'.repeat(8 * 1024), 'y'], { ...headers, 'x-rmm-client-ip': '203.0.113.10' })
    expect([over.status, JSON.parse(over.body), over.connection]).toEqual([413, { error: 'payload_too_large' }, 'close'])
    expect(fetchSpy).not.toHaveBeenCalled()
  })
})
