// Lecture bornée du corps d'une requête (issue #296). `readRawBody` de h3 et le `Request` que `toWebRequest`
// passe à Better Auth lisent tout le flux en mémoire, sans plafond : un corps en `Transfer-Encoding: chunked`,
// sans `Content-Length`, de plusieurs centaines de Mio fait tuer le conteneur de la console. Ici, un
// `Content-Length` au-delà de la borne est refusé sans rien lire, et les octets du flux sont comptés : la
// lecture s'arrête dès que la borne est dépassée (au plus `max` + un morceau en mémoire).
//
// Au dépassement, la réponse (413) doit fermer la connexion (`Connection: close`) : le reste du corps n'est
// jamais lu, et la connexion ne peut pas servir une autre requête.

import type { H3Event } from 'h3'
import { createError, getRequestHeader, readRawBody, setResponseHeader } from 'h3'

import { normalizeRequestPath } from './ip-filter'

export type BoundedBody = { ok: true; body: Buffer } | { ok: false; reason: 'too_large' }

/** Flux d'une requête Node (`IncomingMessage`), réduit à ce qui est lu ici. */
export interface BodySource {
  headers: Record<string, string | string[] | undefined>
  on(event: 'data', listener: (chunk: Buffer | string) => void): unknown
  on(event: 'end', listener: () => void): unknown
  on(event: 'error', listener: (error: Error) => void): unknown
  removeListener(event: 'data' | 'end' | 'error', listener: (...args: never[]) => void): unknown
  pause(): unknown
}

function header(source: BodySource, name: string): string | undefined {
  const value = source.headers[name]
  return Array.isArray(value) ? value[0] : value
}

/** Longueur annoncée : un nombre, `null` si absente, `Infinity` si illisible (traitée comme trop grande). */
function declaredLength(source: BodySource): number | null {
  const raw = header(source, 'content-length')
  if (raw === undefined || raw.trim() === '') return null
  return /^\d+$/.test(raw.trim()) ? Number(raw.trim()) : Number.POSITIVE_INFINITY
}

/** Lit au plus `max` octets du flux ; au-delà, arrête la lecture et rend `too_large`. */
export function readBoundedBody(source: BodySource, max: number): Promise<BoundedBody> {
  const declared = declaredLength(source)
  if (declared !== null && declared > max) return Promise.resolve({ ok: false, reason: 'too_large' })
  // Ni longueur ni corps en morceaux : pas de corps (le flux ne se terminerait pas toujours, comme dans h3).
  if (declared === null && !/\bchunked\b/i.test(header(source, 'transfer-encoding') ?? '')) return Promise.resolve({ ok: true, body: Buffer.alloc(0) })
  if (declared === 0) return Promise.resolve({ ok: true, body: Buffer.alloc(0) })
  return new Promise((resolve, reject) => {
    const chunks: Buffer[] = []
    let total = 0
    const cleanup = () => {
      source.removeListener('data', onData)
      source.removeListener('end', onEnd)
      source.removeListener('error', onError)
    }
    function onData(chunk: Buffer | string) {
      const buf = typeof chunk === 'string' ? Buffer.from(chunk) : chunk
      total += buf.length
      if (total > max) {
        cleanup()
        source.pause()
        chunks.length = 0
        resolve({ ok: false, reason: 'too_large' })
        return
      }
      chunks.push(buf)
    }
    function onEnd() {
      cleanup()
      resolve({ ok: true, body: Buffer.concat(chunks) })
    }
    function onError(error: Error) {
      cleanup()
      reject(error)
    }
    source.on('data', onData)
    source.on('end', onEnd)
    source.on('error', onError)
  })
}

const PAYLOAD_METHODS = new Set(['POST', 'PUT', 'PATCH', 'DELETE'])

/** La méthode porte-t-elle un corps (même liste que h3) ? */
export function hasPayload(method: string): boolean {
  return PAYLOAD_METHODS.has(method.toUpperCase())
}

/**
 * Corps d'un événement h3, borné. Requête servie par le serveur HTTP de Node : flux compté
 * (`readBoundedBody`). Appel interne (`$fetch` de Nitro, corps déjà en mémoire dans le processus) : lu tel
 * quel puis mesuré.
 */
export async function readEventBodyWithin(event: H3Event, max: number): Promise<BoundedBody> {
  const req = event.node.req as unknown as BodySource & Record<string | symbol, unknown>
  const inProcess = Boolean((event as { web?: { request?: unknown } }).web?.request) || Boolean((event as { _requestBody?: unknown })._requestBody) || 'rawBody' in req || 'body' in req || '__unenv__' in req
  if (inProcess) {
    const body = (await readRawBody(event, false)) ?? Buffer.alloc(0)
    return body.length > max ? { ok: false, reason: 'too_large' } : { ok: true, body }
  }
  return readBoundedBody(req, max)
}

/** Borne des routes JSON de la console (inscription, onboarding, actions sur un membre) : quelques champs de formulaire. */
export const CONSOLE_JSON_MAX_BODY_BYTES = 16 * 1024
/** Callback d'Openapi : le prestataire poste l'objet de la signature entier. */
export const ESIGN_CALLBACK_MAX_BODY_BYTES = 1024 * 1024

/** Types qu'un formulaire HTML sait envoyer : jamais lus comme du JSON. */
const NOT_JSON = /^\s*(?:text\/|multipart\/|application\/x-www-form-urlencoded)/i

/**
 * Corps JSON d'une route de la console, lu dans la borne. Au-delà : 413 et connexion fermée. Corps absent,
 * illisible ou d'un autre type : `null`, à refuser par la validation de la route.
 */
export async function readJsonBodyWithin(event: H3Event, max: number): Promise<unknown> {
  const read = await readEventBodyWithin(event, max).catch((error: unknown) => {
    console.warn('[corps] lecture interrompue', error instanceof Error ? error.message : error)
    return null
  })
  if (!read) return null
  if (!read.ok) {
    setResponseHeader(event, 'connection', 'close')
    throw createError({ statusCode: 413, statusMessage: 'Payload Too Large', data: { code: 'PAYLOAD_TOO_LARGE' } })
  }
  if (read.body.length === 0 || NOT_JSON.test(getRequestHeader(event, 'content-type') ?? '')) return null
  try {
    return JSON.parse(read.body.toString('utf8')) as unknown
  } catch {
    // JSON mal formé : même réponse qu'un corps vide.
    return null
  }
}

/** Borne des routes de Better Auth (`/api/auth/**`) : formulaires et JSON de quelques Kio. */
export const AUTH_MAX_BODY_BYTES = 64 * 1024
/** Webhook Stripe : un événement porte l'objet entier (facture, abonnement), listes tronquées par Stripe. */
export const STRIPE_WEBHOOK_MAX_BODY_BYTES = 1024 * 1024
export const STRIPE_WEBHOOK_PATH = '/api/auth/stripe/webhook'

/** Borne du corps d'une requête vers Better Auth, selon son chemin. */
export function authBodyLimit(rawPath: string): number {
  return normalizeRequestPath(rawPath) === STRIPE_WEBHOOK_PATH ? STRIPE_WEBHOOK_MAX_BODY_BYTES : AUTH_MAX_BODY_BYTES
}
