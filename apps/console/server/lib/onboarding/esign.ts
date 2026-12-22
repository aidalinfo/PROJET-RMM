// Signature électronique du contrat d'une structure (issue #253) : un port interne, `ESignProvider`, et
// deux adaptateurs écrits pour PALMI :
// - Openapi eSignature (certificats Namirial), signature électronique simple (SES) avec code à usage unique
//   envoyé par e-mail, par appels HTTP directs ;
// - un adaptateur factice, en mémoire, pour les tests automatiques et le développement local (refusé en
//   production par la configuration).
//
// Mécanique Openapi étudiée dans powerpackages (`platform-esign-adapters-openapi`, auteur Pulse myIT, recette
// sandbox du 2026-10-23) sans en reprendre le code :
// - `POST /EU-SES` crée, active ET FACTURE la demande : jamais rejouée (une panne sur ce POST remonte telle
//   quelle, l'appelant a déjà réservé l'étape en base) ;
// - toutes les réponses sont enveloppées `{ data, success, message, error }` ;
// - `GET /signatures/{id}/detail` donne l'état (`WAIT_VALIDATION`, `WAIT_SIGN`, `WAIT_SIGNERS`, `DONE`,
//   `CANCELLED`, `ERROR`) et le lien de chaque signataire (`signers[].url`) ;
// - `GET /signatures/{id}/signedDocument` et `/audit` rendent les PDF (document signé supprimé chez Openapi
//   trois mois après la signature : l'appelant l'archive dès `DONE`) ;
// - le corps des callbacks n'est pas signé : un secret posé dans `callback.headers` revient dans l'en-tête
//   `OPENAPI_CALLBACK_SECRET_HEADER`, comparé en temps constant ; l'état est toujours RELU par l'API.

import { createHash, timingSafeEqual } from 'node:crypto'

export interface ESignSigner {
  firstName: string
  lastName: string
  email: string
  locale: 'fr' | 'en'
}

/** Position du champ de signature : page (1 = première), coin haut gauche en points depuis le haut gauche de la page. */
export interface SignaturePlacement {
  page: number
  x: number
  y: number
}

export interface ESignCreateInput {
  title: string
  document: { name: string; pdf: Uint8Array }
  signer: ESignSigner
  placement: SignaturePlacement
  /** Identifiant de l'appelant (onboarding), renvoyé dans les callbacks. */
  externalId: string
}

export interface ESignCreated {
  requestId: string
}

/** État neutre d'une demande : `pending` tant que rien n'est terminé. */
export type ESignState = 'pending' | 'signed' | 'declined' | 'failed'

export interface ESignStatus {
  state: ESignState
  /** État brut du prestataire (journalisé, jamais interprété ailleurs). */
  providerState: string
  /** Lien du signataire vers la page de signature, tant que la demande est en cours. */
  signingUrl: string | null
}

export interface ESignProvider {
  readonly name: string
  createRequest(input: ESignCreateInput): Promise<ESignCreated>
  getStatus(requestId: string): Promise<ESignStatus>
  downloadSigned(requestId: string): Promise<Uint8Array>
  downloadAudit(requestId: string): Promise<Uint8Array>
  /**
   * Annule une demande en cours (signataire mal saisi). Ne rend la main que si l'annulation est CONFIRMÉE
   * chez le prestataire (état relu) : sinon `ESignError` (`NOT_CANCELLABLE` : déjà signée ou terminée ;
   * `CANCEL_UNSUPPORTED` : le prestataire ne sait pas annuler ; panne : l'appelant relit l'état).
   */
  cancelRequest(requestId: string): Promise<void>
}

export type ESignErrorCode = 'PROVIDER_REJECTED' | 'PROVIDER_UNAVAILABLE' | 'INVALID_RESPONSE' | 'NOT_COMPLETED' | 'NOT_CANCELLABLE' | 'CANCEL_UNSUPPORTED'

export class ESignError extends Error {
  override name = 'ESignError'
  constructor(
    readonly code: ESignErrorCode,
    message: string,
    /** Demande créée (donc facturée) malgré l'erreur : son identifiant, pour ne pas la perdre. */
    readonly orphanRequestId: string | null = null,
    /** Statut HTTP de la réponse du prestataire, `null` sans réponse (réseau, délai) ou sans objet. */
    readonly httpStatus: number | null = null,
  ) {
    super(message)
  }
}

/**
 * Statuts par lesquels le prestataire refuse clairement une demande : rien n'est créé. Tout autre cas
 * (408, 409, 429, 5xx, absence de réponse, réponse illisible) laisse un doute : la demande existe peut-être.
 */
const REFUSAL_STATUSES: ReadonlySet<number> = new Set([400, 401, 402, 403, 404, 405, 413, 415, 422])

export function isClearRefusal(error: unknown): boolean {
  return error instanceof ESignError && error.code === 'PROVIDER_REJECTED' && error.httpStatus !== null && REFUSAL_STATUSES.has(error.httpStatus)
}

// --- Openapi -----------------------------------------------------------------------------------------

export const OPENAPI_PROVIDER = 'openapi'
export const OPENAPI_CALLBACK_SECRET_HEADER = 'x-esign-callback-secret'

const OPENAPI_STATES: Readonly<Record<string, ESignState>> = {
  WAIT_VALIDATION: 'pending',
  WAIT_SIGN: 'pending',
  WAIT_SIGNERS: 'pending',
  DONE: 'signed',
  CANCELLED: 'declined',
  ERROR: 'failed',
}

export type FetchLike = (input: string, init: RequestInit) => Promise<Response>

export interface OpenapiESignOptions {
  /** URL de base de l'API (`https://test.esignature.openapi.com` en bac à sable). */
  baseUrl: string
  /** Jeton OAuth Openapi. N'apparaît dans aucun message d'erreur. */
  token: string
  /** Callback d'état, seulement si l'URL publique de la console est en HTTPS. */
  callback: { url: string; secret: string } | null
  /** Page de la console où revient le signataire (« Terminer »). */
  completeUrl: string | null
  fetch?: FetchLike
  timeoutMs?: number
  /** Reprises d'une LECTURE (jamais du POST de création). Défaut 2. */
  maxReadRetries?: number
  sleep?: (ms: number) => Promise<void>
}

interface OpenapiSigner {
  id?: string
  state?: string
  url?: string
}

interface OpenapiSignature {
  id?: string
  state?: string
  signers?: OpenapiSigner[]
}

function unwrap(json: unknown): unknown {
  return json !== null && typeof json === 'object' && 'success' in json ? (json as { data?: unknown }).data : json
}

/** Message d'erreur sans le jeton, même si le prestataire le recopiait. */
function scrub(message: string, token: string): string {
  return token ? message.split(token).join('***') : message
}

function toBase64(bytes: Uint8Array): string {
  return Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength).toString('base64')
}

/** Corps de `POST /EU-SES` : un signataire, OTP par e-mail, un champ de signature, un document. */
export function openapiCreateBody(input: ESignCreateInput, options: Pick<OpenapiESignOptions, 'callback' | 'completeUrl'>) {
  return {
    title: input.title,
    signers: [
      {
        name: input.signer.firstName,
        surname: input.signer.lastName,
        email: input.signer.email,
        authentication: ['email'],
        language: input.signer.locale,
        signatures: [{ page: input.placement.page, x: Math.round(input.placement.x), y: Math.round(input.placement.y) }],
      },
    ],
    inputDocuments: [{ sourceType: 'base64', payload: toBase64(input.document.pdf) }],
    options: {
      signatureMode: ['typed', 'drawn'],
      ui: options.completeUrl ? { completeUrl: options.completeUrl } : {},
    },
    ...(options.callback
      ? {
          callback: {
            method: 'JSON',
            url: options.callback.url,
            retry: 3,
            headers: { [OPENAPI_CALLBACK_SECRET_HEADER]: options.callback.secret },
            custom: { externalId: input.externalId },
          },
        }
      : {}),
  }
}

export function openapiStatus(payload: OpenapiSignature): ESignStatus {
  const providerState = typeof payload.state === 'string' ? payload.state : 'UNKNOWN'
  const signer = payload.signers?.[0]
  // Un signataire qui annule rend la demande refusée, même si son état global n'a pas encore suivi.
  const state = signer?.state === 'CANCELLED' ? 'declined' : (OPENAPI_STATES[providerState] ?? 'pending')
  const url = typeof signer?.url === 'string' && signer.url.startsWith('https://') ? signer.url : null
  return { state, providerState, signingUrl: state === 'pending' ? url : null }
}

export function createOpenapiESignProvider(options: OpenapiESignOptions): ESignProvider {
  const baseUrl = options.baseUrl.replace(/\/+$/, '')
  const doFetch: FetchLike = options.fetch ?? ((input, init) => fetch(input, init))
  const timeoutMs = options.timeoutMs ?? 30_000
  const maxReadRetries = options.maxReadRetries ?? 2
  const sleep = options.sleep ?? ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)))

  async function call(method: 'GET' | 'POST' | 'DELETE', path: string, accept: string, body?: unknown): Promise<Response> {
    const operation = `${method} ${path}`
    for (let attempt = 0; ; attempt++) {
      const canRetry = method === 'GET' && attempt < maxReadRetries
      let res: Response
      try {
        res = await doFetch(`${baseUrl}${path}`, {
          method,
          headers: { authorization: `Bearer ${options.token}`, accept, ...(body === undefined ? {} : { 'content-type': 'application/json' }) },
          body: body === undefined ? undefined : JSON.stringify(body),
          signal: AbortSignal.timeout(timeoutMs),
        })
      } catch (error) {
        if (canRetry) {
          await sleep(500 * 2 ** attempt)
          continue
        }
        throw new ESignError('PROVIDER_UNAVAILABLE', scrub(`${operation} : ${error instanceof Error ? error.message : 'erreur réseau'}`, options.token))
      }
      if (res.ok) return res
      const transient = res.status === 429 || res.status >= 500
      if (canRetry && transient) {
        await sleep(500 * 2 ** attempt)
        continue
      }
      const detail = scrub((await res.text().catch(() => '')).slice(0, 300), options.token)
      throw new ESignError(transient ? 'PROVIDER_UNAVAILABLE' : 'PROVIDER_REJECTED', `${operation} : HTTP ${res.status} ${detail}`, null, res.status)
    }
  }

  async function detail(requestId: string): Promise<OpenapiSignature> {
    const path = `/signatures/${encodeURIComponent(requestId)}/detail`
    const res = await call('GET', path, 'application/json')
    let json: unknown
    try {
      json = await res.json()
    } catch {
      throw new ESignError('INVALID_RESPONSE', `GET ${path} : corps illisible`)
    }
    const data = unwrap(json) as OpenapiSignature | null
    if (!data || data.id !== requestId) throw new ESignError('INVALID_RESPONSE', `GET ${path} : signature relue incomplète`)
    return data
  }

  async function cancel(requestId: string): Promise<void> {
    const current = await detail(requestId)
    if (current.state === 'CANCELLED') return
    if (OPENAPI_STATES[current.state ?? ''] !== 'pending') throw new ESignError('NOT_CANCELLABLE', `demande ${requestId} : « ${current.state ?? '?'} », annulation impossible`)
    try {
      await call('DELETE', `/signatures/${encodeURIComponent(requestId)}`, 'application/json')
    } catch (error) {
      // 404/405 : le prestataire ne propose pas cette opération ; toute autre erreur est relue ci-dessous.
      if (error instanceof ESignError && error.code === 'PROVIDER_REJECTED' && /HTTP (404|405|501)/.test(error.message)) {
        throw new ESignError('CANCEL_UNSUPPORTED', error.message)
      }
      throw error
    }
    // L'annulation n'est tenue pour faite que si l'état relu le dit : jamais sur la seule réponse du DELETE.
    const after = await detail(requestId)
    if (after.state !== 'CANCELLED') throw new ESignError('NOT_CANCELLABLE', `demande ${requestId} : « ${after.state ?? '?'} » après l'annulation`)
  }

  async function download(requestId: string, action: 'signedDocument' | 'audit'): Promise<Uint8Array> {
    const current = await detail(requestId)
    if (current.state !== 'DONE') throw new ESignError('NOT_COMPLETED', `demande ${requestId} : « ${current.state ?? '?'} », documents indisponibles`)
    const res = await call('GET', `/signatures/${encodeURIComponent(requestId)}/${action}`, 'application/pdf')
    const bytes = new Uint8Array(await res.arrayBuffer())
    if (bytes.length < 5 || Buffer.from(bytes.subarray(0, 5)).toString('latin1') !== '%PDF-') {
      throw new ESignError('INVALID_RESPONSE', `GET /signatures/${requestId}/${action} : ce n'est pas un PDF`)
    }
    return bytes
  }

  return {
    name: OPENAPI_PROVIDER,
    async createRequest(input) {
      const res = await call('POST', '/EU-SES', 'application/json', openapiCreateBody(input, options))
      let json: unknown
      try {
        json = await res.json()
      } catch {
        throw new ESignError('INVALID_RESPONSE', 'POST /EU-SES : corps illisible ; demande peut-être créée')
      }
      const data = unwrap(json) as OpenapiSignature | null
      const requestId = data?.id
      if (typeof requestId !== 'string' || requestId.length === 0) throw new ESignError('INVALID_RESPONSE', 'POST /EU-SES : identifiant absent ; demande peut-être créée')
      return { requestId }
    },
    async getStatus(requestId) {
      return openapiStatus(await detail(requestId))
    },
    cancelRequest: cancel,
    downloadSigned: (requestId) => download(requestId, 'signedDocument'),
    downloadAudit: (requestId) => download(requestId, 'audit'),
  }
}

/** Le secret présenté par un callback est-il le bon ? Comparaison en temps constant ; secret vide : faux. */
export function verifyCallbackSecret(presented: string | null | undefined, secret: string): boolean {
  if (!secret || !presented) return false
  const a = createHash('sha256').update(presented).digest()
  const b = createHash('sha256').update(secret).digest()
  return timingSafeEqual(a, b)
}

/** Identifiant de demande désigné par le corps d'un callback Openapi (`{ data: { id } }`), sans le croire pour l'état. */
export function callbackRequestId(body: unknown): string | null {
  // Openapi poste la signature dans `data` (avec ou sans `success`) ; un corps à plat est aussi lu.
  const root = body !== null && typeof body === 'object' ? (body as { data?: unknown; id?: unknown }) : null
  const data = root?.data !== null && typeof root?.data === 'object' ? (root.data as { id?: unknown }) : root
  const id = data?.id
  return typeof id === 'string' && /^[A-Za-z0-9_-]{1,128}$/.test(id) ? id : null
}

// --- Adaptateur factice -----------------------------------------------------------------------------

export const FAKE_PROVIDER = 'fake'

export interface FakeESignProvider extends ESignProvider {
  /** Demandes créées (contenu envoyé compris), pour les assertions des tests. */
  readonly requests: Map<string, { input: ESignCreateInput; state: ESignState }>
  /** Fait avancer une demande, comme le ferait le signataire. */
  settle(requestId: string, state: ESignState): void
  /** La prochaine création échoue (panne du prestataire). */
  failNextCreate(error: ESignError): void
  /** La prochaine annulation échoue avec cette erreur. */
  failNextCancel(error: ESignError): void
}

/** PDF minimal valide, rendu comme « document signé » et « audit » par l'adaptateur factice. */
function fakePdf(label: string): Uint8Array {
  return new TextEncoder().encode(`%PDF-1.4\n% ${label}\n%%EOF\n`)
}

/**
 * `autoSignAfterMs` (développement et aperçu, `RMM_ESIGN_FAKE=true`) : une demande est signée d'elle-même
 * ce délai après sa création, sans page de signature (`signingUrl` nul) ; une demande inconnue (console
 * redémarrée, état en mémoire perdu) est tenue pour signée. Sans cette option (tests), seul `settle` la
 * fait avancer.
 */
export function createFakeESignProvider(options: { signingBaseUrl?: string; autoSignAfterMs?: number; now?: () => number } = {}): FakeESignProvider {
  const requests = new Map<string, { input: ESignCreateInput; state: ESignState; createdAt?: number }>()
  let counter = 0
  let nextError: ESignError | null = null
  let nextCancelError: ESignError | null = null
  const signingBase = (options.signingBaseUrl ?? 'https://esign.invalid').replace(/\/+$/, '')
  const auto = options.autoSignAfterMs
  const now = options.now ?? Date.now
  const get = (requestId: string) => {
    const found = requests.get(requestId)
    if (!found && auto !== undefined) {
      const restored = { input: null as unknown as ESignCreateInput, state: 'signed' as ESignState }
      requests.set(requestId, restored)
      return restored
    }
    if (!found) throw new ESignError('PROVIDER_REJECTED', `demande ${requestId} inconnue`)
    if (auto !== undefined && found.state === 'pending' && found.createdAt !== undefined && now() - found.createdAt >= auto) found.state = 'signed'
    return found
  }
  return {
    name: FAKE_PROVIDER,
    requests,
    settle(requestId, state) {
      get(requestId).state = state
    },
    failNextCreate(error) {
      nextError = error
    },
    failNextCancel(error) {
      nextCancelError = error
    },
    async cancelRequest(requestId) {
      if (nextCancelError) {
        const error = nextCancelError
        nextCancelError = null
        throw error
      }
      const found = get(requestId)
      if (found.state === 'declined') return
      if (found.state !== 'pending') throw new ESignError('NOT_CANCELLABLE', `demande ${requestId} : « ${found.state} », annulation impossible`)
      found.state = 'declined'
    },
    async createRequest(input) {
      if (nextError) {
        const error = nextError
        nextError = null
        throw error
      }
      counter += 1
      const requestId = `fake-${Date.now().toString(36)}-${counter}`
      requests.set(requestId, { input, state: 'pending', createdAt: now() })
      return { requestId }
    },
    async getStatus(requestId) {
      const { state } = get(requestId)
      const link = state === 'pending' && auto === undefined ? `${signingBase}/sign/${requestId}` : null
      return { state, providerState: `FAKE_${state.toUpperCase()}`, signingUrl: link }
    },
    async downloadSigned(requestId) {
      if (get(requestId).state !== 'signed') throw new ESignError('NOT_COMPLETED', `demande ${requestId} non signée`)
      return fakePdf(`signed ${requestId}`)
    },
    async downloadAudit(requestId) {
      if (get(requestId).state !== 'signed') throw new ESignError('NOT_COMPLETED', `demande ${requestId} non signée`)
      return fakePdf(`audit ${requestId}`)
    },
  }
}
