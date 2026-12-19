// Configuration de l'onboarding d'une structure (issue #253), lue dans l'environnement. Tout ou rien, comme
// la facturation : une configuration partielle empêche le démarrage (échec fermé).
//
// - `RMM_ESIGN_OPENAPI_ENABLED=true` : DRAPEAU d'activation de la signature Openapi. DÉSACTIVÉ PAR DÉFAUT
//   (décision de Killian, 19/12/2026 : fusionné, mais éteint tant que les clés d'API ne sont pas branchées).
//   Drapeau absent ou `false` : aucun appel Openapi, aucune route de signature ; l'écran dit que la
//   signature n'est pas encore disponible. Drapeau actif SANS clés (URL et jeton) : même comportement sûr.
// - `RMM_ESIGN_OPENAPI_URL` + `RMM_ESIGN_OPENAPI_TOKEN` : Openapi eSignature (URL de base et jeton OAuth ;
//   `https://test.esignature.openapi.com` en bac à sable). Les deux ou aucune ; lus seulement si le drapeau
//   est actif.
// - `RMM_ESIGN_OPENAPI_CALLBACK_CIDRS` (facultatif) : adresses ou plages (CIDR) d'où Openapi appelle le
//   callback, séparées par des virgules. Vide (défaut) : aucun filtrage réseau, la signature d'en-tête et la
//   relecture de l'état suffisent. Renseignée : le callback venant d'ailleurs est refusé (403), EN PLUS de la
//   vérification du secret.
// - `RMM_ESIGN_OPENAPI_CALLBACK_SECRET` (32 caractères au moins, facultatif) : secret des callbacks d'état.
//   Callback demandé seulement si l'URL publique de la console est en HTTPS ; sinon l'état est relu par
//   interrogation (page du parcours).
// - `RMM_ESIGN_FAKE=true` : signature factice (développement, aperçu). Refusée en production et avec Openapi.
// - `RMM_COMPANY_REGISTRY_URL` (facultatif) : API Recherche d'entreprises, par défaut l'API publique.
//
// Entreprises hors de France (issue #263, ADR 0037), chaque fournisseur ÉTEINT par défaut :
// - `RMM_COMPANY_VIES_ENABLED=true` : VIES (TVA intracommunautaire, sans clé, donc drapeau explicite) ;
//   `RMM_COMPANY_VIES_URL` facultatif (https).
// - `RMM_COMPANY_UK_API_KEY` : Companies House, allumé seulement avec sa clé ; `RMM_COMPANY_UK_URL` facultatif.
// - `RMM_ONBOARDING_FOREIGN_CONTRACT_ENABLED=true` : envoi du contrat à une structure hors de France
//   (contrat hors France non tranché : éteint tant que Killian et la relecture juridique ne l'ont pas décidé).
// Sans fournisseur, une structure hors de France se DÉCLARE et un administrateur de l'instance la vérifie.
//
// Sans prestataire de signature, l'onboarding est désactivé (`null`) : les routes répondent 404.
// Les adresses envoyées au prestataire (callback, retour du signataire) sont dérivées de `BETTER_AUTH_URL`.

import { ConfigError } from '../config-error'
import { CidrError, parseCidrList, type Cidr } from '../ip-filter'
import { COMPANY_REGISTRY_DEFAULT_URL } from './company-registry'
import { COMPANIES_HOUSE_DEFAULT_URL, VIES_DEFAULT_URL } from './foreign-registry'

export type ESignConfig = { provider: 'openapi'; baseUrl: string; token: string; callbackSecret: string | null; callbackCidrs: Cidr[] } | { provider: 'fake' }

/** Fournisseurs hors de France et contrat hors France (ADR 0037). */
export interface ForeignOnboardingConfig {
  vies: { baseUrl: string } | null
  companiesHouse: { baseUrl: string; apiKey: string } | null
  contractEnabled: boolean
}

export interface OnboardingConfig {
  esign: ESignConfig
  companyRegistryUrl: string
  foreign: ForeignOnboardingConfig
  /** URL publique du callback Openapi, ou `null` (interrogation seule). */
  callbackUrl: string | null
  /** Page de la console où revient le signataire. */
  completeUrl: string
}

/** Chemins publics dérivés de l'URL de base. */
export const ONBOARDING_PAGE_PATH = '/onboarding'
export const OPENAPI_CALLBACK_PATH = '/api/public/esign/openapi'

/** Pourquoi la signature est indisponible : drapeau éteint (défaut), ou drapeau actif sans clés complètes. */
export type OnboardingUnavailableReason = 'disabled' | 'keys_missing'

export interface OnboardingUnavailable {
  unavailable: OnboardingUnavailableReason
}

export function isUnavailable(config: OnboardingConfig | OnboardingUnavailable | null | undefined): config is OnboardingUnavailable {
  return !!config && 'unavailable' in config
}

type Env = Record<string, string | undefined>

function httpsUrl(name: string, value: string): string {
  let url: URL
  try {
    url = new URL(value)
  } catch {
    throw new ConfigError(`${name} doit être une URL absolue`)
  }
  if (url.protocol !== 'https:') throw new ConfigError(`${name} doit être en https://`)
  return value.replace(/\/+$/, '')
}

function flag(env: Env, name: string): boolean {
  const value = env[name]?.trim().toLowerCase() ?? ''
  if (!['', 'true', 'false'].includes(value)) throw new ConfigError(`${name} : true ou false attendu`)
  return value === 'true'
}

/** Fournisseurs hors de France : éteints sans drapeau (VIES) ou sans clé (Companies House). */
export function loadForeignOnboardingConfig(env: Env): ForeignOnboardingConfig {
  const viesUrl = env.RMM_COMPANY_VIES_URL?.trim()
  const ukKey = env.RMM_COMPANY_UK_API_KEY?.trim() ?? ''
  const ukUrl = env.RMM_COMPANY_UK_URL?.trim()
  if (ukKey && !/^[\x21-\x7e]{8,200}$/.test(ukKey)) throw new ConfigError('RMM_COMPANY_UK_API_KEY : clé illisible')
  return {
    vies: flag(env, 'RMM_COMPANY_VIES_ENABLED') ? { baseUrl: viesUrl ? httpsUrl('RMM_COMPANY_VIES_URL', viesUrl) : VIES_DEFAULT_URL } : null,
    companiesHouse: ukKey ? { baseUrl: ukUrl ? httpsUrl('RMM_COMPANY_UK_URL', ukUrl) : COMPANIES_HOUSE_DEFAULT_URL, apiKey: ukKey } : null,
    contractEnabled: flag(env, 'RMM_ONBOARDING_FOREIGN_CONTRACT_ENABLED'),
  }
}

export function loadOnboardingConfig(env: Env, context: { baseUrl: string; production: boolean }): OnboardingConfig | OnboardingUnavailable {
  const enabledValue = env.RMM_ESIGN_OPENAPI_ENABLED?.trim().toLowerCase() ?? ''
  if (!['', 'true', 'false'].includes(enabledValue)) throw new ConfigError('RMM_ESIGN_OPENAPI_ENABLED : true ou false attendu')
  const enabled = enabledValue === 'true'
  const fakeValue = env.RMM_ESIGN_FAKE?.trim().toLowerCase() ?? ''
  if (!['', 'true', 'false'].includes(fakeValue)) throw new ConfigError('RMM_ESIGN_FAKE : true ou false attendu')
  const fake = fakeValue === 'true'
  if (fake && context.production) throw new ConfigError('RMM_ESIGN_FAKE est refusée en production')

  // Drapeau éteint : rien d'Openapi n'est lu ni validé (des clés déjà posées restent sans effet).
  const url = enabled ? (env.RMM_ESIGN_OPENAPI_URL?.trim() ?? '') : ''
  const token = enabled ? (env.RMM_ESIGN_OPENAPI_TOKEN?.trim() ?? '') : ''
  const callbackSecret = enabled ? (env.RMM_ESIGN_OPENAPI_CALLBACK_SECRET?.trim() ?? '') : ''

  if ((url === '') !== (token === '')) throw new ConfigError('RMM_ESIGN_OPENAPI_URL et RMM_ESIGN_OPENAPI_TOKEN vont ensemble : les deux ou aucune')
  if (callbackSecret && !url) throw new ConfigError('RMM_ESIGN_OPENAPI_CALLBACK_SECRET sans RMM_ESIGN_OPENAPI_URL')
  if (callbackSecret && callbackSecret.length < 32) throw new ConfigError('RMM_ESIGN_OPENAPI_CALLBACK_SECRET doit compter au moins 32 caractères')
  if (fake && url) throw new ConfigError('RMM_ESIGN_FAKE et RMM_ESIGN_OPENAPI_URL sont exclusives')

  let callbackCidrs: Cidr[] = []
  if (enabled) {
    try {
      callbackCidrs = parseCidrList(env.RMM_ESIGN_OPENAPI_CALLBACK_CIDRS)
    } catch (error) {
      if (error instanceof CidrError) throw new ConfigError(`RMM_ESIGN_OPENAPI_CALLBACK_CIDRS : ${error.message}`)
      throw error
    }
  }

  let esign: ESignConfig
  if (url) esign = { provider: 'openapi', baseUrl: httpsUrl('RMM_ESIGN_OPENAPI_URL', url), token, callbackSecret: callbackSecret || null, callbackCidrs }
  else if (fake) esign = { provider: 'fake' }
  else return { unavailable: enabled ? 'keys_missing' : 'disabled' }

  const registry = env.RMM_COMPANY_REGISTRY_URL?.trim()
  const baseUrl = context.baseUrl.replace(/\/+$/, '')
  const callbackPossible = esign.provider === 'openapi' && esign.callbackSecret !== null && baseUrl.startsWith('https://')
  return {
    esign,
    companyRegistryUrl: registry ? httpsUrl('RMM_COMPANY_REGISTRY_URL', registry) : COMPANY_REGISTRY_DEFAULT_URL,
    foreign: loadForeignOnboardingConfig(env),
    callbackUrl: callbackPossible ? `${baseUrl}${OPENAPI_CALLBACK_PATH}` : null,
    completeUrl: `${baseUrl}${ONBOARDING_PAGE_PATH}`,
  }
}
