// Routes de l'inscription libre (ADR 0035, lot L3), montées par `server/api/public/signup/**`,
// `server/api/console/signup/**` et par les tests. Inscription fermée (`service()` rend `null`) : 404, comme une
// route qui n'existe pas.
import { createError, defineEventHandler, getRequestHeader, getRequestHeaders, setResponseHeaders, setResponseStatus, type H3Event } from 'h3'

import type { SignupInfo } from '../../../shared/signup'
import { ALTCHA_CHALLENGE_GLOBAL_LIMIT, ALTCHA_CHALLENGE_RATE_LIMIT, handleAltchaChallenge } from '../altcha'
import type { Auth } from '../auth'
import { CONSOLE_JSON_MAX_BODY_BYTES, readJsonBodyWithin } from '../body-limit'
import { CLIENT_IP_HEADER } from '../ip-filter-handler'
import { localeFromHeaders } from '../mail-templates'
import { clientRateKey, createRateLimiter } from '../rate-limit'
import { SignupError, type SignupContext, type SignupErrorCode, type SignupRuntime, type SignupService } from './service'

export interface SignupHandlerDeps {
  service: () => SignupService | null
  /** Origine de la console (`BETTER_AUTH_URL`) : la seule d'où ses pages envoient une demande. */
  baseUrl: () => string
}

/** Envois par minute, par adresse IP (routes publiques) ou par compte (création de l'organisation). */
export const SIGNUP_POST_LIMIT = { max: 10, windowMs: 60_000 } as const

const STATUS: Record<SignupErrorCode, number> = {
  SIGN_UP_INVALID: 400,
  SIGN_UP_CONSENT_REQUIRED: 400,
  SIGN_UP_EMAIL_REFUSED: 400,
  SIGN_UP_CAPTCHA_FAILED: 400,
  SIGN_UP_LINK_INVALID: 400,
  SIGN_UP_NOT_ELIGIBLE: 403,
  SIGN_UP_ACCOUNT_EXISTS: 409,
  SIGN_UP_TOO_MANY: 429,
  SIGN_UP_FULL: 503,
  SIGN_UP_UNAVAILABLE: 503,
}

function open(deps: SignupHandlerDeps): SignupService {
  const service = deps.service()
  if (!service) throw createError({ statusCode: 404, statusMessage: 'Not Found' })
  return service
}

const infoOf = ({ config, subscribeNewsletter }: SignupRuntime): SignupInfo => ({ documents: { ...config.legalUrls }, newsletter: subscribeNewsletter !== undefined })
const headersOf = (event: H3Event) => new Headers(getRequestHeaders(event) as Record<string, string>)
const contextOf = (event: H3Event): SignupContext => ({ locale: localeFromHeaders(headersOf(event)), ip: getRequestHeader(event, CLIENT_IP_HEADER) || null })

function assertOwnOrigin(event: H3Event, deps: SignupHandlerDeps): void {
  if (getRequestHeader(event, 'origin') !== new URL(deps.baseUrl()).origin) throw createError({ statusCode: 403, statusMessage: 'Forbidden' })
}

function assertRate(limiter: ReturnType<typeof createRateLimiter>, event: H3Event, key: string): void {
  const wait = limiter.hit(key)
  if (wait === null) return
  setResponseHeaders(event, { 'Retry-After': String(wait) })
  throw createError({ statusCode: 429, statusMessage: 'Too Many Requests' })
}

async function bodyOf(event: H3Event): Promise<Record<string, unknown>> {
  // Corps illisible : traité comme vide, donc refusé par la validation. Trop grand : 413.
  const body = await readJsonBodyWithin(event, CONSOLE_JSON_MAX_BODY_BYTES)
  return body && typeof body === 'object' && !Array.isArray(body) ? (body as Record<string, unknown>) : {}
}

async function answer<T>(run: () => Promise<T>): Promise<T> {
  try {
    return await run()
  } catch (error) {
    if (!(error instanceof SignupError)) throw error
    throw createError({ statusCode: STATUS[error.code], statusMessage: error.code, data: { code: error.code, ...(error.field ? { field: error.field } : {}) } })
  }
}

/** `GET /api/public/signup` : ce que la page affiche. Ni plafond, ni version, ni état de l'instance. */
export function createSignupInfoHandler(deps: SignupHandlerDeps) {
  return defineEventHandler((event): SignupInfo => {
    const service = open(deps)
    setResponseHeaders(event, { 'Cache-Control': 'no-store' })
    return infoOf(service.runtime)
  })
}

/** `GET /api/public/signup/challenge` : défi ALTCHA, avec les mêmes limites que celui des formulaires du site. */
export function createSignupChallengeHandler(deps: SignupHandlerDeps) {
  const limiter = createRateLimiter(ALTCHA_CHALLENGE_RATE_LIMIT.max, ALTCHA_CHALLENGE_RATE_LIMIT.windowMs)
  const globalLimiter = createRateLimiter(ALTCHA_CHALLENGE_GLOBAL_LIMIT.max, ALTCHA_CHALLENGE_GLOBAL_LIMIT.windowMs)
  return defineEventHandler((event) => {
    const { config } = open(deps).runtime
    const res = handleAltchaChallenge(
      { method: event.method, origin: getRequestHeader(event, 'origin') ?? null, ip: getRequestHeader(event, CLIENT_IP_HEADER) ?? null },
      { config: { altchaKey: config.altchaKey, allowedOrigins: [new URL(deps.baseUrl()).origin] }, limiter, globalLimiter, use: 'signup' },
    )
    setResponseStatus(event, res.status)
    setResponseHeaders(event, res.headers)
    return res.body
  })
}

/** `POST /api/public/signup` `{ email, altcha }` : envoie un lien. Réponse unique pour toute demande admise. */
export function createSignupRequestHandler(deps: SignupHandlerDeps) {
  const limiter = createRateLimiter(SIGNUP_POST_LIMIT.max, SIGNUP_POST_LIMIT.windowMs)
  return defineEventHandler(async (event): Promise<{ status: true }> => {
    const service = open(deps)
    assertOwnOrigin(event, deps)
    const context = contextOf(event)
    assertRate(limiter, event, clientRateKey(context.ip))
    const body = await bodyOf(event)
    await answer(() => service.request(body, context))
    return { status: true }
  })
}

/** `POST /api/public/signup/complete` `{ token, name, password }` : crée le compte de l'adresse vérifiée. */
export function createSignupCompleteHandler(deps: SignupHandlerDeps) {
  const limiter = createRateLimiter(SIGNUP_POST_LIMIT.max, SIGNUP_POST_LIMIT.windowMs)
  return defineEventHandler(async (event): Promise<{ email: string }> => {
    const service = open(deps)
    assertOwnOrigin(event, deps)
    const context = contextOf(event)
    assertRate(limiter, event, clientRateKey(context.ip))
    const body = await bodyOf(event)
    return answer(() => service.complete(body, context))
  })
}

export interface SignupOrganizationHandlerDeps extends SignupHandlerDeps {
  auth: () => Auth
}

/** Personne de la session. Les accords sont personnels : jamais pendant une usurpation. */
async function personOf(event: H3Event, deps: SignupOrganizationHandlerDeps) {
  const session = await deps.auth().api.getSession({ headers: headersOf(event) })
  if (!session) throw createError({ statusCode: 401, statusMessage: 'Unauthorized' })
  if ((session.session as { impersonatedBy?: unknown }).impersonatedBy) throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IMPERSONATION_FORBIDDEN' } })
  return session.user
}

/** `GET /api/console/signup` : documents à accepter, si la personne peut créer son organisation ; 404 sinon. */
export function createSignupOrganizationInfoHandler(deps: SignupOrganizationHandlerDeps) {
  return defineEventHandler(async (event): Promise<SignupInfo> => {
    const user = await personOf(event, deps)
    const service = open(deps)
    if (!(await service.canCreateOrganization(user.id))) throw createError({ statusCode: 404, statusMessage: 'Not Found' })
    setResponseHeaders(event, { 'Cache-Control': 'no-store' })
    return infoOf(service.runtime)
  })
}

/** `POST /api/console/signup` `{ organizationName, country, consents }` : crée l'organisation de la personne. */
export function createSignupOrganizationHandler(deps: SignupOrganizationHandlerDeps) {
  const limiter = createRateLimiter(SIGNUP_POST_LIMIT.max, SIGNUP_POST_LIMIT.windowMs)
  return defineEventHandler(async (event): Promise<{ organizationId: string }> => {
    const user = await personOf(event, deps)
    const service = open(deps)
    assertOwnOrigin(event, deps)
    assertRate(limiter, event, user.id)
    const body = await bodyOf(event)
    return answer(() => service.createOrganization({ ...contextOf(event), userId: user.id, email: user.email }, body))
  })
}
