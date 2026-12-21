// Formulaires du site public (essai, prix fondateur, contact, nouvelles) reliés à Brevo (issue #205).
//
// Le site est statique : il ne peut pas porter la clé Brevo. La console expose donc `POST /api/public/lead`,
// sans authentification, qui crée ou met à jour le contact dans la liste du formulaire. Module sans
// dépendance à Nuxt ni à h3 : la route (`server/api/public/lead.ts`) ne fait que lire la requête.
//
// - `BREVO_API_KEY` : clé API restreinte (contacts), variable d'environnement seulement. Absente : la route
//   répond 503 (auto-hébergement : fonction désactivée). Jamais dans le code, jamais côté navigateur.
// - Listes : `RMM_LEAD_LIST_TRIAL`, `_FOUNDER`, `_CONTACT`, `_NEWSLETTER`, `_WAITLIST` (liste d'attente du SaaS) (identifiants Brevo). Un formulaire
//   dont la liste n'est pas posée répond 503.
// - Origines du site (CORS) : `RMM_LEAD_ALLOWED_ORIGINS`, origines exactes séparées par des virgules. Vide :
//   aucune origine de navigateur n'est admise.
// - `ALTCHA_HMAC_KEY` : clé HMAC (32 caractères au moins) des défis de preuve de travail ALTCHA (altcha.ts),
//   obligatoire avec `BREVO_API_KEY` : chaque envoi porte la solution d'un défi émis par la console.
// - Aucune donnée du visiteur dans les journaux : seuls le formulaire et le code de réponse sont tracés.

import { clientRateKey, type RateLimiter } from './rate-limit'

export type LeadForm = 'trial' | 'founder' | 'contact' | 'newsletter' | 'waitlist'

export const LEAD_FORMS: readonly LeadForm[] = ['trial', 'founder', 'contact', 'newsletter', 'waitlist']

export class LeadConfigError extends Error {
  override name = 'LeadConfigError'
}

export interface LeadConfig {
  apiKey: string
  /** Clé HMAC des défis ALTCHA. */
  altchaKey: string
  lists: Partial<Record<LeadForm, number>>
  allowedOrigins: string[]
}

type Env = Record<string, string | undefined>

const LIST_ENV: Record<LeadForm, string> = {
  trial: 'RMM_LEAD_LIST_TRIAL',
  founder: 'RMM_LEAD_LIST_FOUNDER',
  contact: 'RMM_LEAD_LIST_CONTACT',
  newsletter: 'RMM_LEAD_LIST_NEWSLETTER',
  waitlist: 'RMM_LEAD_LIST_WAITLIST',
}

/** Origine exacte : HTTPS, ou HTTP en boucle locale (développement) ; ni chemin ni barre finale. */
function parseOrigin(value: string): string {
  let url: URL
  try {
    url = new URL(value)
  } catch {
    throw new LeadConfigError(`RMM_LEAD_ALLOWED_ORIGINS : « ${value} » n'est pas une URL`)
  }
  const loopback = url.hostname === 'localhost' || url.hostname.endsWith('.localhost') || url.hostname === '127.0.0.1' || url.hostname === '[::1]'
  if (url.origin !== value || !(url.protocol === 'https:' || (url.protocol === 'http:' && loopback))) {
    throw new LeadConfigError(`RMM_LEAD_ALLOWED_ORIGINS : « ${value} » doit être une origine HTTPS exacte (ex. https://exemple.org)`)
  }
  return url.origin
}

/**
 * Lit la configuration. `null` : fonction désactivée (pas de clé Brevo). Une valeur mal écrite lève
 * `LeadConfigError` plutôt que d'ouvrir ou de fermer en silence.
 */
export function loadLeadConfig(env: Env = process.env): LeadConfig | null {
  const apiKey = env.BREVO_API_KEY?.trim()
  if (!apiKey) return null
  const altchaKey = env.ALTCHA_HMAC_KEY?.trim() ?? ''
  if (altchaKey.length < 32) throw new LeadConfigError('ALTCHA_HMAC_KEY (32 caractères au moins) est obligatoire avec BREVO_API_KEY : openssl rand -hex 32')
  const lists: Partial<Record<LeadForm, number>> = {}
  for (const form of LEAD_FORMS) {
    const raw = env[LIST_ENV[form]]?.trim()
    if (!raw) continue
    if (!/^[1-9]\d{0,9}$/.test(raw)) throw new LeadConfigError(`${LIST_ENV[form]} doit être un identifiant de liste Brevo (entier positif)`)
    lists[form] = Number(raw)
  }
  const allowedOrigins = [...new Set((env.RMM_LEAD_ALLOWED_ORIGINS ?? '').split(',').map((v) => v.trim()).filter(Boolean).map(parseOrigin))]
  return { apiKey, altchaKey, lists, allowedOrigins }
}

// ---------------------------------------------------------------------------------------------------
// Limite de débit : par client (adresse IPv4, préfixe /64 en IPv6, `clientRateKey`) et pour toute l'instance
// (issue #306). Limiteur commun dans rate-limit.ts.

export { clientRateKey, createRateLimiter, type RateLimiter } from './rate-limit'

/** 5 envois par 10 minutes et par adresse : un humain en fait un ou deux. */
export const LEAD_RATE_LIMIT = { max: 5, windowMs: 10 * 60 * 1000 } as const

/**
 * Envois transmis à Brevo par toute l'instance (issue #306) : 100 par 10 minutes. Une plage d'adresses ne
 * remplit pas les listes ni le forfait de contacts sans limite ; au-delà, 503 et `Retry-After`.
 */
export const LEAD_GLOBAL_LIMIT = { max: 100, windowMs: 10 * 60 * 1000 } as const

/** Clé du limiteur de l'instance. */
export const INSTANCE_RATE_KEY = 'instance'

// ---------------------------------------------------------------------------------------------------
// Validation

export interface LeadInput {
  form: LeadForm
  email: string
  firstName?: string
  lastName?: string
  company?: string
  phone?: string
  message?: string
  devices?: number
  offer?: string
  source?: string
  utm?: string
}

export class LeadValidationError extends Error {
  constructor(readonly code: 'invalid_request' | 'consent_required', readonly field?: string) {
    super(`${code}${field ? `:${field}` : ''}`)
  }
}

/** Taille maximale du corps JSON (octets). */
export const LEAD_MAX_BODY_BYTES = 8 * 1024

const EMAIL = /^[^\s@<>"',;()[\]\\]{1,64}@[^\s@<>"',;()[\]\\]+\.[^\s@<>"',;()[\]\\]{2,}$/
const PHONE = /^[0-9+().\s-]{6,30}$/
const OFFER = /^[A-Za-z0-9 ._-]{1,60}$/
// eslint-disable-next-line no-control-regex
const CONTROL = /[\u0000-\u0008\u000B\u000C\u000E-\u001F\u007F]/

function text(body: Record<string, unknown>, key: string, max: number, pattern?: RegExp): string | undefined {
  const value = body[key]
  if (value === undefined || value === null || value === '') return undefined
  if (typeof value !== 'string') throw new LeadValidationError('invalid_request', key)
  const trimmed = value.trim()
  if (!trimmed) return undefined
  if (trimmed.length > max || CONTROL.test(trimmed) || (pattern && !pattern.test(trimmed))) throw new LeadValidationError('invalid_request', key)
  return trimmed
}

/** Valide le corps déjà décodé. Le champ piège et le consentement sont traités par l'appelant. */
export function validateLead(body: Record<string, unknown>): LeadInput {
  const form = body.form
  if (typeof form !== 'string' || !(LEAD_FORMS as readonly string[]).includes(form)) throw new LeadValidationError('invalid_request', 'form')
  if (body.consent !== true) throw new LeadValidationError('consent_required', 'consent')
  const email = typeof body.email === 'string' ? body.email.trim().toLowerCase() : ''
  if (!email || email.length > 254 || !EMAIL.test(email)) throw new LeadValidationError('invalid_request', 'email')

  const input: LeadInput = { form: form as LeadForm, email }
  input.firstName = text(body, 'firstName', 100)
  input.lastName = text(body, 'lastName', 100)
  input.company = text(body, 'company', 150)
  input.phone = text(body, 'phone', 30, PHONE)
  input.message = text(body, 'message', 2000)
  input.offer = text(body, 'offer', 60, OFFER)
  input.source = text(body, 'source', 100)
  input.utm = text(body, 'utm', 300)
  const devices = body.devices
  if (devices !== undefined && devices !== null && devices !== '') {
    if (typeof devices !== 'number' || !Number.isInteger(devices) || devices < 1 || devices > 1_000_000) throw new LeadValidationError('invalid_request', 'devices')
    input.devices = devices
  }
  if (input.form === 'contact' && !input.message) throw new LeadValidationError('invalid_request', 'message')
  return input
}

// ---------------------------------------------------------------------------------------------------
// Brevo

export type FetchLike = (url: string, init: { method: string; headers: Record<string, string>; body: string; signal?: AbortSignal }) => Promise<{ status: number }>

export const BREVO_CONTACTS_URL = 'https://api.brevo.com/v3/contacts'

/** Corps de `POST /v3/contacts` : contact créé ou mis à jour (`updateEnabled`) dans la liste du formulaire. */
export function brevoContactBody(input: LeadInput, listId: number): Record<string, unknown> {
  const attributes: Record<string, string | number | boolean> = { OPT_IN: true, SOURCE: input.source ?? 'site' }
  if (input.firstName) attributes.FIRSTNAME = input.firstName
  if (input.lastName) attributes.NAME = input.lastName
  if (input.company) attributes.ENTREPRISE = input.company
  if (input.phone) attributes.TELEPHONE = input.phone
  if (input.message) attributes.MESSAGE = input.message
  if (input.devices !== undefined) attributes.NB_APPAREILS = input.devices
  if (input.utm) attributes.UTM = input.utm
  const offer = input.offer ?? (input.form === 'trial' || input.form === 'founder' || input.form === 'waitlist' ? input.form : undefined)
  if (offer) attributes.OFFRE = offer
  return { email: input.email, attributes, listIds: [listId], updateEnabled: true }
}

// ---------------------------------------------------------------------------------------------------
// Traitement d'une requête

export interface LeadRequest {
  method: string
  origin: string | null
  contentType: string | null
  /** Adresse du client résolue par le filtre IP ; vide ou `null` : inconnue (un seul compteur partagé). */
  ip: string | null
  /**
   * Lit le corps brut, borné à `LEAD_MAX_BODY_BYTES` (issue #296) : `null` s'il est absent ou trop grand.
   * Appelé seulement après les contrôles qui n'en ont pas besoin (fonction désactivée, origine, méthode, type
   * de contenu, limite de débit).
   */
  readBody: () => Promise<string | null>
}

export interface LeadResponse {
  status: number
  headers: Record<string, string>
  body: Record<string, unknown> | null
}

export interface LeadDeps {
  config: LeadConfig | null
  /** Limite par client (`clientRateKey`). */
  limiter: RateLimiter
  /** Limite de toute l'instance sur les envois transmis à Brevo (`LEAD_GLOBAL_LIMIT`). */
  globalLimiter: RateLimiter
  /** Vérifie (et consomme) la solution ALTCHA du corps ; voir altcha.ts. */
  verifyAltcha: (payload: unknown, now?: number) => boolean
  fetch: FetchLike
  /** Trace sans donnée du visiteur. */
  log?: (entry: { form: string | null; status: number; reason: string }) => void
  now?: () => number
  /** Délai d'attente de Brevo (ms). */
  timeoutMs?: number
}

function corsHeaders(origin: string): Record<string, string> {
  return {
    'Access-Control-Allow-Origin': origin,
    'Access-Control-Allow-Methods': 'POST, OPTIONS',
    'Access-Control-Allow-Headers': 'Content-Type',
    'Access-Control-Max-Age': '600',
    Vary: 'Origin',
  }
}

export async function handleLead(req: LeadRequest, deps: LeadDeps): Promise<LeadResponse> {
  const { config } = deps
  const origin = req.origin
  let form: string | null = null
  const respond = (status: number, reason: string, body: Record<string, unknown> | null, extra: Record<string, string> = {}): LeadResponse => {
    deps.log?.({ form, status, reason })
    const headers: Record<string, string> = { 'Cache-Control': 'no-store', ...extra }
    if (origin && config?.allowedOrigins.includes(origin)) Object.assign(headers, corsHeaders(origin))
    return { status, headers, body }
  }

  if (!config) return respond(503, 'disabled', { error: 'unavailable' })
  if (origin !== null && !config.allowedOrigins.includes(origin)) return respond(403, 'origin', { error: 'origin_not_allowed' })
  if (req.method === 'OPTIONS') return respond(204, 'preflight', null)
  if (req.method !== 'POST') return respond(405, 'method', { error: 'method_not_allowed' }, { Allow: 'POST, OPTIONS' })
  // Seul `application/json` déclenche une pré-requête CORS : un formulaire HTML d'un autre site ne peut pas poster ici.
  if (!/^application\/json\s*(;|$)/i.test(req.contentType ?? '')) return respond(415, 'content-type', { error: 'unsupported_media_type' })

  const wait = deps.limiter.hit(clientRateKey(req.ip), deps.now?.())
  if (wait !== null) return respond(429, 'rate-limit', { error: 'rate_limited' }, { 'Retry-After': String(wait) })

  // Corps lu seulement ici, borné par l'appelant (issue #296).
  const raw = await req.readBody()
  if (raw === null || Buffer.byteLength(raw, 'utf8') > LEAD_MAX_BODY_BYTES) return respond(413, 'size', { error: 'payload_too_large' })
  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    return respond(400, 'json', { error: 'invalid_request' })
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return respond(400, 'json', { error: 'invalid_request' })
  const body = parsed as Record<string, unknown>
  if (typeof body.form === 'string') form = body.form.slice(0, 20)

  // Champ piège : invisible pour une personne, rempli par un robot. Réponse de succès identique, rien n'est envoyé.
  if (typeof body.website === 'string' && body.website !== '') return respond(200, 'honeypot', { ok: true })

  let input: LeadInput
  try {
    input = validateLead(body)
  } catch (error) {
    if (!(error instanceof LeadValidationError)) throw error
    return respond(400, error.code, { error: error.code, field: error.field })
  }
  form = input.form

  // Preuve de travail : défi émis par la console, signé, non expiré, à usage unique (après la validation :
  // une faute de saisie ne brûle pas le défi).
  if (!deps.verifyAltcha(body.altcha, deps.now?.())) return respond(400, 'altcha', { error: 'captcha_failed' })

  const listId = config.lists[input.form]
  if (listId === undefined) return respond(503, 'list-missing', { error: 'unavailable' })

  // Plafond de toute l'instance, juste avant Brevo (issue #306) : compté seulement pour un envoi complet.
  const globalWait = deps.globalLimiter.hit(INSTANCE_RATE_KEY, deps.now?.())
  if (globalWait !== null) return respond(503, 'global-limit', { error: 'unavailable' }, { 'Retry-After': String(globalWait) })

  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), deps.timeoutMs ?? 8000)
  try {
    const res = await deps.fetch(BREVO_CONTACTS_URL, {
      method: 'POST',
      headers: { 'api-key': config.apiKey, 'content-type': 'application/json', accept: 'application/json' },
      body: JSON.stringify(brevoContactBody(input, listId)),
      signal: controller.signal,
    })
    // 201 : contact créé ; 204 : contact existant mis à jour (`updateEnabled`).
    if (res.status === 201 || res.status === 204 || res.status === 200) return respond(200, 'ok', { ok: true })
    return respond(502, `brevo-${res.status}`, { error: 'upstream_error' })
  } catch {
    // Ni le message d'erreur (il peut citer la requête) ni le corps ne sont journalisés.
    return respond(502, 'brevo-unreachable', { error: 'upstream_error' })
  } finally {
    clearTimeout(timer)
  }
}
