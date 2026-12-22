// Configuration de l'inscription libre (ADR 0035, lot L3 ; docs/exploitation/inscription-libre.md).
//
// Fermée par défaut : sans `RMM_SIGNUP_MODE=self-service`, `null`, et la console se comporte comme avant
// (un compte se crée sur invitation, routes d'inscription en 404, aucun écran). Ouverte, chaque réglage qui
// engage l'exploitant (versions des textes acceptés, plafonds) est EXIGÉ : aucune valeur n'est choisie ici.
import { ALTCHA_MIN_KEY_LENGTH } from '../altcha'
import { ConfigError } from '../config-error'
import { LEGAL_DOCUMENTS, type LegalDocument } from '../../../shared/signup'
import { legalDocumentLinks } from '../../../shared/legal-links'

type Env = Record<string, string | undefined>

export type SignupMode = 'invitation' | 'self-service'

export interface SignupConfig {
  /** Clé HMAC des défis ALTCHA (`ALTCHA_HMAC_KEY`), la même que celle des formulaires du site. */
  altchaKey: string
  /** Version acceptée de chaque document (`RMM_LEGAL_VERSIONS`), écrite dans la preuve de consentement. */
  legalVersions: Readonly<Record<LegalDocument, string>>
  /** Adresse publique de chaque document, sous `NUXT_PUBLIC_LEGAL_BASE_URL`. */
  legalUrls: Readonly<Record<LegalDocument, string>>
  /** Inscriptions par adresse (préfixe /64 en IPv6) sur 24 heures. */
  maxPerIpPerDay: number
  /** Inscriptions de toute l'instance sur 24 heures. */
  maxPerDay: number
  /** Organisations en essai simultanées sur l'instance, inscriptions en attente comprises. */
  maxTrialOrgs: number
  /** Domaines d'adresse refusés (adresses jetables), sous-domaines compris ; vide : aucun. */
  blockedDomains: readonly string[]
}

/** `RMM_SIGNUP_MODE` : `invitation` par défaut. Une valeur inconnue est une erreur, jamais le défaut. */
export function loadSignupMode(env: Env = process.env): SignupMode {
  const mode = env.RMM_SIGNUP_MODE?.trim() || 'invitation'
  if (mode !== 'invitation' && mode !== 'self-service') throw new ConfigError('RMM_SIGNUP_MODE doit valoir invitation ou self-service')
  return mode
}

function cap(env: Env, name: string): number {
  const raw = env[name]?.trim()
  if (!raw) throw new ConfigError(`RMM_SIGNUP_MODE=self-service : ${name} manquante (aucun plafond par défaut)`)
  if (!/^[1-9]\d{0,6}$/.test(raw)) throw new ConfigError(`${name} doit être un entier de 1 à 9999999`)
  return Number(raw)
}

const VERSION = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/

/** Versions des documents : objet JSON qui porte exactement les documents de `LEGAL_DOCUMENTS`. */
export function parseLegalVersions(raw: string | undefined): Record<LegalDocument, string> {
  const expected = LEGAL_DOCUMENTS.join(', ')
  if (!raw?.trim()) throw new ConfigError(`RMM_SIGNUP_MODE=self-service : RMM_LEGAL_VERSIONS manquante (objet JSON : ${expected})`)
  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    throw new ConfigError('RMM_LEGAL_VERSIONS doit être un objet JSON')
  }
  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new ConfigError('RMM_LEGAL_VERSIONS doit être un objet JSON')
  const values = parsed as Record<string, unknown>
  const unknown = Object.keys(values).filter((k) => !(LEGAL_DOCUMENTS as readonly string[]).includes(k))
  if (unknown.length) throw new ConfigError(`RMM_LEGAL_VERSIONS : document(s) inconnu(s) ${unknown.join(', ')} (attendus : ${expected})`)
  const versions = {} as Record<LegalDocument, string>
  for (const document of LEGAL_DOCUMENTS) {
    const version = values[document]
    if (typeof version !== 'string' || !VERSION.test(version)) throw new ConfigError(`RMM_LEGAL_VERSIONS : version de « ${document} » manquante ou invalide`)
    versions[document] = version
  }
  return versions
}

const DOMAIN = /^(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z0-9-]{2,63}$/

export function parseBlockedDomains(raw: string | undefined): string[] {
  const domains = (raw ?? '').split(',').map((v) => v.trim().toLowerCase()).filter(Boolean)
  for (const domain of domains) if (!DOMAIN.test(domain)) throw new ConfigError(`RMM_SIGNUP_BLOCKED_DOMAINS : « ${domain} » n'est pas un nom de domaine`)
  return [...new Set(domains)]
}

/**
 * Inscription libre, ou `null` si elle est fermée. Elle n'existe qu'en mode hébergé (ADR 0035 § 7) : la
 * demander sur une instance auto-hébergée, ou sans l'un de ses réglages, empêche le démarrage plutôt que
 * d'ouvrir à moitié ou de fermer en silence.
 */
export function loadSignupConfig(env: Env, context: { hosted: boolean; production: boolean; smtp: boolean }): SignupConfig | null {
  if (loadSignupMode(env) === 'invitation') return null
  if (!context.hosted) throw new ConfigError('RMM_SIGNUP_MODE=self-service exige RMM_HOSTING_MODE=hosted')
  // Sans courriel, aucune adresse ne se vérifie : chaque inscription resterait sans suite.
  if (context.production && !context.smtp) throw new ConfigError('RMM_SIGNUP_MODE=self-service exige SMTP_HOST et SMTP_PORT')
  const altchaKey = env.ALTCHA_HMAC_KEY?.trim() ?? ''
  if (altchaKey.length < ALTCHA_MIN_KEY_LENGTH) throw new ConfigError(`RMM_SIGNUP_MODE=self-service : ALTCHA_HMAC_KEY manquante ou trop courte (${ALTCHA_MIN_KEY_LENGTH} caractères au moins)`)
  const legalUrls = legalDocumentLinks(env.NUXT_PUBLIC_LEGAL_BASE_URL)
  if (!legalUrls) throw new ConfigError('RMM_SIGNUP_MODE=self-service exige NUXT_PUBLIC_LEGAL_BASE_URL (documents à accepter)')
  return {
    altchaKey,
    legalVersions: parseLegalVersions(env.RMM_LEGAL_VERSIONS),
    legalUrls,
    maxPerIpPerDay: cap(env, 'RMM_SIGNUP_MAX_PER_IP_PER_DAY'),
    maxPerDay: cap(env, 'RMM_SIGNUP_MAX_PER_DAY'),
    maxTrialOrgs: cap(env, 'RMM_SIGNUP_MAX_TRIAL_ORGS'),
    blockedDomains: parseBlockedDomains(env.RMM_SIGNUP_BLOCKED_DOMAINS),
  }
}
