// Preuve de travail ALTCHA des formulaires publics (issue #205), auto-hébergée : aucun service tiers.
//
// Protocole du widget `altcha` 2.x (SHA-256) : le serveur émet un défi `{ algorithm, challenge, maxnumber,
// salt, signature }` avec `challenge = SHA-256(salt + nombre)` et `signature = HMAC-SHA-256(clé, challenge)` ;
// le navigateur retrouve le nombre par essais successifs et renvoie la solution (base64 d'un JSON). Le serveur
// ne garde aucun état pour émettre : la signature atteste que le défi est de lui, la date d'expiration est dans
// le sel. Un défi n'est accepté qu'une fois (`createUsedChallenges`). Sans dépendance : `node:crypto` seulement.
//
// Clé : `ALTCHA_HMAC_KEY` (32 caractères au moins), variable d'environnement, jamais dans le code.

import { createHash, createHmac, randomBytes, randomInt, timingSafeEqual } from 'node:crypto'

import type { LeadConfig, LeadResponse } from './lead'
import { clientRateKey, type RateLimiter } from './rate-limit'

export const ALTCHA_MAX_NUMBER = 1_000_000
/**
 * Défi de l'inscription libre (ADR 0035) : plus court, le calcul se fait dans la page (altcha-solver.ts), sur
 * un téléphone aussi. Mesure : docs/exploitation/inscription-libre.md. Il porte son usage dans le sel signé :
 * il ne vaut pas pour les formulaires du site, ni l'inverse.
 */
export const ALTCHA_SIGNUP_MAX_NUMBER = 100_000
export type AltchaUse = 'form' | 'signup'
const maxNumber = (use: AltchaUse) => (use === 'signup' ? ALTCHA_SIGNUP_MAX_NUMBER : ALTCHA_MAX_NUMBER)
/** Durée de validité d'un défi. */
export const ALTCHA_TTL_MS = 2 * 60 * 1000
export const ALTCHA_MIN_KEY_LENGTH = 32

export interface AltchaChallenge {
  algorithm: 'SHA-256'
  challenge: string
  maxnumber: number
  salt: string
  signature: string
}

const sha256 = (text: string) => createHash('sha256').update(text, 'utf8').digest('hex')
const hmac = (key: string, text: string) => createHmac('sha256', key).update(text, 'utf8').digest('hex')

/**
 * Émet un défi signé, valable `ALTCHA_TTL_MS`. `secret` est le nombre à retrouver, tiré au hasard entre 0 et
 * le maximum de l'usage ; les tests le fixent pour connaître la solution sans la chercher.
 */
export function createAltchaChallenge(key: string, now = Date.now(), use: AltchaUse = 'form', secret = randomInt(0, maxNumber(use) + 1)): AltchaChallenge {
  if (!Number.isInteger(secret) || secret < 0 || secret > maxNumber(use)) throw new RangeError(`secret ALTCHA hors de [0, ${maxNumber(use)}]`)
  const expires = Math.floor((now + ALTCHA_TTL_MS) / 1000)
  const salt = `${randomBytes(12).toString('hex')}?expires=${expires}&${use === 'form' ? '' : `use=${use}&`}`
  const challenge = sha256(`${salt}${secret}`)
  return { algorithm: 'SHA-256', challenge, maxnumber: maxNumber(use), salt, signature: hmac(key, challenge) }
}

/** Défis déjà consommés (mémoire du processus, une seule instance de console), gardés jusqu'à leur expiration. */
export interface UsedChallenges {
  /** Marque le défi consommé ; faux s'il l'était déjà. */
  consume(challenge: string, now?: number): boolean
}

export function createUsedChallenges(maxEntries = 50_000): UsedChallenges {
  const used = new Map<string, number>()
  return {
    consume(challenge, now = Date.now()) {
      const until = used.get(challenge)
      if (until !== undefined && until > now) return false
      if (used.size >= maxEntries) {
        for (const [c, t] of used) if (t <= now) used.delete(c)
        // Table pleine de défis encore valides : refuser plutôt que d'oublier un défi consommé (rejeu).
        if (used.size >= maxEntries) return false
      }
      used.set(challenge, now + ALTCHA_TTL_MS + 60_000)
      return true
    },
  }
}

function decode(payload: string): Record<string, unknown> | null {
  try {
    const value: unknown = JSON.parse(Buffer.from(payload, 'base64').toString('utf8'))
    return value && typeof value === 'object' && !Array.isArray(value) ? (value as Record<string, unknown>) : null
  } catch {
    return null
  }
}

const equalHex = (a: string, b: string) => a.length === b.length && timingSafeEqual(Buffer.from(a), Buffer.from(b))

/**
 * Vérifie une solution : défi signé par nous, non expiré, nombre correct, jamais utilisé. Le défi n'est
 * consommé que si tout le reste est bon.
 */
export function verifyAltchaPayload(payload: unknown, key: string, used: UsedChallenges, now = Date.now(), use: AltchaUse = 'form'): boolean {
  if (typeof payload !== 'string' || payload === '' || payload.length > 2048) return false
  const p = decode(payload)
  if (!p) return false
  const { algorithm, challenge, salt, signature, number } = p
  if (algorithm !== 'SHA-256' || typeof challenge !== 'string' || typeof salt !== 'string' || typeof signature !== 'string') return false
  if (typeof number !== 'number' || !Number.isInteger(number) || number < 0 || number > maxNumber(use)) return false
  const params = new URLSearchParams(salt.split('?')[1] ?? '')
  if ((params.get('use') ?? 'form') !== use) return false
  const expires = Number(params.get('expires'))
  if (!Number.isFinite(expires) || expires * 1000 <= now) return false
  if (!equalHex(signature, hmac(key, challenge))) return false
  if (!equalHex(challenge, sha256(`${salt}${number}`))) return false
  return used.consume(challenge, now)
}

// ---------------------------------------------------------------------------------------------------
// Route de défi : GET /api/public/altcha-challenge

export const ALTCHA_CHALLENGE_RATE_LIMIT = { max: 30, windowMs: 10 * 60 * 1000 } as const

/**
 * Défis émis par toute l'instance (issue #306) : 1 000 par 10 minutes. Une plage IPv6 n'émet pas de défis
 * sans limite ; la table des défis consommés (50 000 entrées gardées 3 minutes) ne peut plus se remplir et
 * refuser les vrais visiteurs.
 */
export const ALTCHA_CHALLENGE_GLOBAL_LIMIT = { max: 1000, windowMs: 10 * 60 * 1000 } as const

export interface ChallengeRequest {
  method: string
  origin: string | null
  ip: string | null
}

export interface ChallengeDeps {
  /** Usage du défi ; `form` (formulaires du site) par défaut. */
  use?: AltchaUse
  /** Clé et origines admises : formulaires du site (`LeadConfig`) ou inscription libre (ADR 0035). */
  config: Pick<LeadConfig, 'altchaKey' | 'allowedOrigins'> | null
  /** Limite par client (`clientRateKey` : adresse IPv4, préfixe /64 en IPv6). */
  limiter: RateLimiter
  /** Limite de toute l'instance (`ALTCHA_CHALLENGE_GLOBAL_LIMIT`). */
  globalLimiter: RateLimiter
  now?: () => number
}

export function handleAltchaChallenge(req: ChallengeRequest, deps: ChallengeDeps): LeadResponse {
  const { config } = deps
  const headers: Record<string, string> = { 'Cache-Control': 'no-store' }
  if (!config) return { status: 503, headers, body: { error: 'unavailable' } }
  if (req.origin !== null) {
    if (!config.allowedOrigins.includes(req.origin)) return { status: 403, headers, body: { error: 'origin_not_allowed' } }
    Object.assign(headers, { 'Access-Control-Allow-Origin': req.origin, 'Access-Control-Allow-Methods': 'GET, OPTIONS', 'Access-Control-Max-Age': '600', Vary: 'Origin' })
  }
  if (req.method === 'OPTIONS') return { status: 204, headers, body: null }
  if (req.method !== 'GET') return { status: 405, headers: { ...headers, Allow: 'GET, OPTIONS' }, body: { error: 'method_not_allowed' } }
  const wait = deps.limiter.hit(clientRateKey(req.ip), deps.now?.())
  if (wait !== null) return { status: 429, headers: { ...headers, 'Retry-After': String(wait) }, body: { error: 'rate_limited' } }
  const globalWait = deps.globalLimiter.hit('instance', deps.now?.())
  if (globalWait !== null) return { status: 503, headers: { ...headers, 'Retry-After': String(globalWait) }, body: { error: 'unavailable' } }
  return { status: 200, headers, body: { ...createAltchaChallenge(config.altchaKey, deps.now?.(), deps.use) } }
}
