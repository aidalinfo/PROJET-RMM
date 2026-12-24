// Routes Nitro de l'onboarding d'une structure (issue #253), construites par fabrique : les fichiers de
// `server/api/console/onboarding/**` et `server/api/public/esign/**` y branchent l'instance du serveur, les
// tests d'intégration une instance de test (c3-console.spec.ts, onboarding.spec.ts).
//
// - Toutes les routes `console/onboarding/**` exigent une session (compte à l'adresse vérifiée, hors
//   usurpation) ; un onboarding n'est lu que par l'utilisateur qui l'a ouvert (404 sinon, sans dire s'il
//   existe). Aucune organisation n'est lue dans la requête.
// - Sans prestataire de signature configuré, chaque route répond 404 (`ONBOARDING_DISABLED`), sauf l'état
//   (`GET /api/console/onboarding`), qui dit `enabled: false` à l'écran.
// - Revue des déclarations hors de France (issue #263, ADR 0037) : `console/onboarding-reviews/**`, réservées
//   à l'administrateur de l'instance (rôle global `admin`), hors usurpation : 401 sans session, 403 sinon.
// - Limites de débit par utilisateur (issue #304), en mémoire du processus (`OnboardingRateLimits`) : tout
//   chemin qui interroge un registre (aperçu ET ouverture) partage la fenêtre de `LOOKUP_LIMIT`, avec un
//   plafond pour toute l'instance ; la relecture (qui interroge Openapi pendant la signature), l'usage, l'envoi,
//   l'annulation et les documents partagent une fenêtre plus large (l'écran relit toutes les 5 secondes).
// - Le callback Openapi est public (le prestataire n'a pas de session) : secret d'en-tête vérifié en temps
//   constant, corps utilisé seulement pour désigner la demande, état relu chez le prestataire.

import { createError, defineEventHandler, getRequestHeaders, getRouterParam, setResponseHeader, setResponseStatus, type H3Event } from 'h3'

import { isInstanceAdmin } from '../../../shared/access'
import type { Auth } from '../auth'
import { CONSOLE_JSON_MAX_BODY_BYTES, ESIGN_CALLBACK_MAX_BODY_BYTES, readJsonBodyWithin } from '../body-limit'
import { inCidrs, parseIp, type Cidr } from '../ip-filter'
import { CLIENT_IP_HEADER } from '../ip-filter-handler'
import { createRateLimiter, type RateLimiter } from '../rate-limit'
import { callbackRequestId, OPENAPI_CALLBACK_SECRET_HEADER, verifyCallbackSecret } from './esign'
import { OnboardingError, type OnboardingActor, type OnboardingDocumentKind, type OnboardingService } from './service'

export interface OnboardingHandlerDeps {
  auth: () => Auth
  /** Service, ou `null` si l'onboarding n'est pas configuré. */
  service: () => OnboardingService | null
  /** Pourquoi la signature est indisponible (`disabled` : drapeau éteint ; `keys_missing`), ou `null`. */
  unavailableReason?: () => string | null
  /** Fournisseurs hors de France actifs et contrat hors France ouvert (ADR 0037), dits à l'écran. */
  foreign?: () => ForeignAvailability
  /** Limites de débit (issue #304) ; par défaut, celles du processus, communes à toutes les routes. */
  limits?: OnboardingRateLimits
}

export interface ForeignAvailability {
  vies: boolean
  companiesHouse: boolean
  contract: boolean
}

const NO_FOREIGN: ForeignAvailability = { vies: false, companiesHouse: false, contract: false }

const STATUS: Record<OnboardingError['code'], number> = {
  NOT_FOUND: 404,
  INVALID_INPUT: 400,
  INVALID_STATE: 409,
  IN_PROGRESS: 409,
  COMPANY_INVALID_NUMBER: 400,
  COMPANY_NOT_FOUND: 404,
  COMPANY_INACTIVE: 422,
  COMPANY_RATE_LIMITED: 429,
  COMPANY_UNAVAILABLE: 503,
  ESIGN_UNAVAILABLE: 502,
  ESIGN_DISABLED: 503,
  CANCEL_LIMIT: 409,
  SIGNATURE_LIMIT: 429,
  RATE_LIMITED: 429,
  CANCEL_UNSUPPORTED: 501,
  COMPANY_COUNTRY_INVALID: 400,
  COMPANY_NEEDS_DECLARATION: 422,
  VERIFICATION_PENDING: 409,
  VERIFICATION_REJECTED: 409,
  FOREIGN_CONTRACT_DISABLED: 409,
  SELF_REVIEW: 403,
}

/**
 * Recherches au registre par utilisateur (ADR 0036 §7 point 4) : au plus `LOOKUP_LIMIT` par fenêtre de
 * `LOOKUP_WINDOW_MS`, aperçu (`lookup`) et ouverture d'un onboarding confondus (issue #304).
 */
export const LOOKUP_LIMIT = 30
export const LOOKUP_WINDOW_MS = 10 * 60 * 1000
/**
 * Recherches au registre pour toute l'instance : sous les quotas des fournisseurs (7 requêtes par seconde pour
 * l'API Recherche d'entreprises, 600 par 5 minutes pour Companies House, ADR 0037), partagés par tous les comptes.
 */
export const REGISTRY_INSTANCE_LIMIT = { max: 600, windowMs: 10 * 60 * 1000 } as const
/** Relectures et actions sur un onboarding par utilisateur : l'écran relit toutes les 5 secondes (120 par 10 minutes). */
export const ONBOARDING_ACTION_LIMIT = { max: 300, windowMs: 10 * 60 * 1000 } as const

export interface OnboardingRateLimits {
  /** Recherches au registre, par utilisateur. */
  registry: RateLimiter
  /** Recherches au registre, toute l'instance. */
  registryInstance: RateLimiter
  /** Relecture, usage, envoi, annulation, documents : par utilisateur. */
  actions: RateLimiter
  now: () => number
}

export function createOnboardingRateLimits(options: { now?: () => number } = {}): OnboardingRateLimits {
  return {
    registry: createRateLimiter(LOOKUP_LIMIT, LOOKUP_WINDOW_MS),
    registryInstance: createRateLimiter(REGISTRY_INSTANCE_LIMIT.max, REGISTRY_INSTANCE_LIMIT.windowMs),
    actions: createRateLimiter(ONBOARDING_ACTION_LIMIT.max, ONBOARDING_ACTION_LIMIT.windowMs),
    now: options.now ?? Date.now,
  }
}

/** Limites communes aux routes du serveur (une seule instance de console). */
const processLimits = createOnboardingRateLimits()

type Bucket = 'registry' | 'actions'

/** Compte une requête de l'utilisateur dans sa fenêtre ; au-delà, 429 avec `Retry-After`. */
function enforceLimit(deps: OnboardingHandlerDeps, actor: OnboardingActor, bucket: Bucket): void {
  const limits = deps.limits ?? processLimits
  const at = limits.now()
  if (bucket === 'actions') {
    const wait = limits.actions.hit(actor.userId, at)
    if (wait !== null) throw new OnboardingError('RATE_LIMITED', 'trop de requêtes', wait)
    return
  }
  const wait = limits.registry.hit(actor.userId, at) ?? limits.registryInstance.hit('instance', at)
  if (wait !== null) throw new OnboardingError('COMPANY_RATE_LIMITED', 'trop de recherches', wait)
}

function headersOf(event: H3Event): Headers {
  return new Headers(getRequestHeaders(event) as Record<string, string>)
}

function disabled() {
  return createError({ statusCode: 404, statusMessage: 'Not Found', data: { code: 'ONBOARDING_DISABLED' } })
}

function toHttp(event: H3Event, error: unknown): never {
  if (error instanceof OnboardingError) {
    if (error.retryAfterSeconds !== null) setResponseHeader(event, 'retry-after', error.retryAfterSeconds)
    throw createError({ statusCode: STATUS[error.code], statusMessage: error.code, data: { code: error.code } })
  }
  throw error
}

async function actorOf(deps: OnboardingHandlerDeps, event: H3Event): Promise<OnboardingActor> {
  const session = await deps.auth().api.getSession({ headers: headersOf(event) })
  if (!session) throw createError({ statusCode: 401, statusMessage: 'Unauthorized' })
  // Engager une structure est un acte personnel : ni compte non vérifié, ni session d'usurpation.
  if (!session.user.emailVerified) throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'EMAIL_NOT_VERIFIED' } })
  const impersonated = (session.session as { impersonatedBy?: unknown }).impersonatedBy
  if (typeof impersonated === 'string' && impersonated) throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IMPERSONATION_FORBIDDEN' } })
  return { userId: session.user.id, email: session.user.email, ip: getRequestHeaders(event)[CLIENT_IP_HEADER] || null }
}

async function withService<T>(deps: OnboardingHandlerDeps, event: H3Event, bucket: Bucket, fn: (service: OnboardingService, actor: OnboardingActor) => Promise<T>): Promise<T> {
  const actor = await actorOf(deps, event)
  const service = deps.service()
  if (!service) throw disabled()
  try {
    enforceLimit(deps, actor, bucket)
    return await fn(service, actor)
  } catch (error) {
    return toHttp(event, error)
  }
}

async function bodyOf(event: H3Event): Promise<Record<string, unknown>> {
  const body = await readJsonBodyWithin(event, CONSOLE_JSON_MAX_BODY_BYTES)
  return body && typeof body === 'object' ? (body as Record<string, unknown>) : {}
}

/** GET /api/console/onboarding : activé ou non, et les onboardings de l'utilisateur. */
export function createOnboardingListHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler(async (event) => {
    const actor = await actorOf(deps, event)
    const service = deps.service()
    if (!service) {
      const reason = deps.unavailableReason?.() ?? null
      return { enabled: false, onboardings: [], ...(reason ? { reason } : {}) }
    }
    return { enabled: true, onboardings: await service.list(actor), foreign: deps.foreign?.() ?? NO_FOREIGN }
  })
}

/** POST /api/console/onboarding/lookup `{ number }` : fiche du registre, sans rien enregistrer. */
export function createOnboardingLookupHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler((event) =>
    withService(deps, event, 'registry', async (service) => {
      const body = await bodyOf(event)
      return service.lookup(body.number, body.country)
    }),
  )
}

/** POST /api/console/onboarding `{ number, locale }` : ouvre un onboarding (fiche relue au registre). */
export function createOnboardingStartHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler((event) =>
    withService(deps, event, 'registry', async (service, actor) => {
      const body = await bodyOf(event)
      const view = await service.start(actor, body.number, body.locale, { country: body.country, declared: body.declared })
      setResponseStatus(event, 201)
      return view
    }),
  )
}

/** GET /api/console/onboarding/:id : état (relu chez le prestataire pendant la signature). */
export function createOnboardingGetHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler((event) => withService(deps, event, 'actions', (service, actor) => service.get(actor, getRouterParam(event, 'id') ?? '')))
}

/** POST /api/console/onboarding/:id/usage `{ usage: 'internal' | 'msp' }`. */
export function createOnboardingUsageHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler((event) => withService(deps, event, 'actions', async (service, actor) => service.setUsage(actor, getRouterParam(event, 'id') ?? '', (await bodyOf(event)).usage)))
}

/** POST /api/console/onboarding/:id/contract `{ signer, locale }` : génère le contrat et l'envoie à la signature. */
export function createOnboardingContractHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler((event) =>
    withService(deps, event, 'actions', async (service, actor) => {
      const body = await bodyOf(event)
      return service.sendContract(actor, getRouterParam(event, 'id') ?? '', body.signer, body.locale)
    }),
  )
}

/** POST /api/console/onboarding/:id/cancel : annule la demande de signature en cours (signataire mal saisi). */
export function createOnboardingCancelHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler((event) => withService(deps, event, 'actions', (service, actor) => service.cancelContract(actor, getRouterParam(event, 'id') ?? '')))
}

/** Administrateur de l'instance, hors usurpation : la revue engage l'instance, pas une organisation. */
async function adminOf(deps: OnboardingHandlerDeps, event: H3Event): Promise<OnboardingActor> {
  const session = await deps.auth().api.getSession({ headers: headersOf(event) })
  if (!session) throw createError({ statusCode: 401, statusMessage: 'Unauthorized' })
  const impersonated = (session.session as { impersonatedBy?: unknown }).impersonatedBy
  if (typeof impersonated === 'string' && impersonated) throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IMPERSONATION_FORBIDDEN' } })
  if (!isInstanceAdmin(session.user as { role?: string | null })) throw createError({ statusCode: 403, statusMessage: 'Forbidden' })
  return { userId: session.user.id, email: session.user.email, ip: getRequestHeaders(event)[CLIENT_IP_HEADER] || null }
}

/** GET /api/console/onboarding-reviews : déclarations hors de France à revoir (administrateur de l'instance). */
export function createOnboardingReviewListHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler(async (event) => {
    await adminOf(deps, event)
    const service = deps.service()
    if (!service) return { enabled: false, reviews: [] }
    return { enabled: true, reviews: await service.listReviews() }
  })
}

/** POST /api/console/onboarding-reviews/:id `{ decision: 'approve' | 'reject', note }` (administrateur de l'instance). */
export function createOnboardingReviewHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler(async (event) => {
    const admin = await adminOf(deps, event)
    const service = deps.service()
    if (!service) throw disabled()
    try {
      const body = await bodyOf(event)
      return await service.review(admin, getRouterParam(event, 'id') ?? '', body.decision, body.note)
    } catch (error) {
      return toHttp(event, error)
    }
  })
}

const DOCUMENT_KINDS: readonly OnboardingDocumentKind[] = ['contract', 'signed', 'audit']

/** GET /api/console/onboarding/:id/documents/:kind : PDF du contrat envoyé, signé, ou piste d'audit. */
export function createOnboardingDocumentHandler(deps: OnboardingHandlerDeps) {
  return defineEventHandler((event) =>
    withService(deps, event, 'actions', async (service, actor) => {
      const kind = getRouterParam(event, 'kind') ?? ''
      if (!(DOCUMENT_KINDS as readonly string[]).includes(kind)) throw new OnboardingError('NOT_FOUND', 'document inconnu')
      const doc = await service.document(actor, getRouterParam(event, 'id') ?? '', kind as OnboardingDocumentKind)
      setResponseHeader(event, 'content-type', 'application/pdf')
      setResponseHeader(event, 'content-disposition', `attachment; filename="${doc.filename}"`)
      setResponseHeader(event, 'cache-control', 'private, no-store')
      setResponseHeader(event, 'x-content-sha256', doc.sha256)
      return doc.pdf
    }),
  )
}

/**
 * POST /api/public/esign/openapi : callback d'état d'Openapi. Secret faux ou absent : 401 (rien n'est lu).
 * Demande inconnue : 200 (le prestataire n'a pas à apprendre ce qui existe ici). Une panne pendant la
 * relecture : 503, le prestataire réessaie (`retry`).
 */
export function createOpenapiCallbackHandler(deps: {
  service: () => OnboardingService | null
  callbackSecret: () => string | null
  /**
   * Adresses ou plages publiées par Openapi pour ses callbacks (`RMM_ESIGN_OPENAPI_CALLBACK_CIDRS`). Vide :
   * pas de filtrage réseau (signature d'en-tête et relecture de l'état seulement). Renseignée : un appel venant
   * d'une autre adresse est refusé (403) AVANT toute lecture du secret ou du corps, EN PLUS du secret.
   */
  allowedCidrs?: () => readonly Cidr[]
}) {
  return defineEventHandler(async (event) => {
    const service = deps.service()
    const secret = deps.callbackSecret()
    if (!service || !secret) throw disabled()
    const cidrs = deps.allowedCidrs?.() ?? []
    if (cidrs.length > 0) {
      // Adresse posée par le filtre d'IP de l'instance (proxys de confiance seulement), jamais `X-Forwarded-For`.
      const raw = getRequestHeaders(event)[CLIENT_IP_HEADER]
      const ip = raw ? parseIp(raw) : null
      if (!ip || !inCidrs(ip, cidrs)) throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IP_NOT_ALLOWED' } })
    }
    const presented = getRequestHeaders(event)[OPENAPI_CALLBACK_SECRET_HEADER]
    if (!verifyCallbackSecret(presented, secret)) throw createError({ statusCode: 401, statusMessage: 'Unauthorized' })
    const requestId = callbackRequestId(await readJsonBodyWithin(event, ESIGN_CALLBACK_MAX_BODY_BYTES))
    if (!requestId) throw createError({ statusCode: 400, statusMessage: 'Bad Request' })
    try {
      await service.onProviderCallback(requestId)
    } catch (error) {
      console.error('[onboarding] callback Openapi : relecture en échec', requestId, error instanceof Error ? error.message : error)
      throw createError({ statusCode: 503, statusMessage: 'Service Unavailable' })
    }
    return { ok: true }
  })
}
