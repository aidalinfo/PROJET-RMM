// Configuration de l'onboarding d'une structure (issue #253), lue dans l'environnement. Tout ou rien, comme
// la facturation : une configuration partielle empêche le démarrage (échec fermé).
//
// - `RMM_ESIGN_OPENAPI_URL` + `RMM_ESIGN_OPENAPI_TOKEN` : Openapi eSignature (URL de base et jeton OAuth ;
//   `https://test.esignature.openapi.com` en bac à sable). Les deux ou aucune.
// - `RMM_ESIGN_OPENAPI_CALLBACK_SECRET` (32 caractères au moins, facultatif) : secret des callbacks d'état.
//   Callback demandé seulement si l'URL publique de la console est en HTTPS ; sinon l'état est relu par
//   interrogation (page du parcours).
// - `RMM_ESIGN_FAKE=true` : signature factice (développement, aperçu). Refusée en production et avec Openapi.
// - `RMM_COMPANY_REGISTRY_URL` (facultatif) : API Recherche d'entreprises, par défaut l'API publique.
//
// Sans prestataire de signature, l'onboarding est désactivé (`null`) : les routes répondent 404.
// Les adresses envoyées au prestataire (callback, retour du signataire) sont dérivées de `BETTER_AUTH_URL`.

import { ConfigError } from '../config-error'
import { COMPANY_REGISTRY_DEFAULT_URL } from './company-registry'

export type ESignConfig = { provider: 'openapi'; baseUrl: string; token: string; callbackSecret: string | null } | { provider: 'fake' }

export interface OnboardingConfig {
  esign: ESignConfig
  companyRegistryUrl: string
  /** URL publique du callback Openapi, ou `null` (interrogation seule). */
  callbackUrl: string | null
  /** Page de la console où revient le signataire. */
  completeUrl: string
}

/** Chemins publics dérivés de l'URL de base. */
export const ONBOARDING_PAGE_PATH = '/onboarding'
export const OPENAPI_CALLBACK_PATH = '/api/public/esign/openapi'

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

export function loadOnboardingConfig(env: Env, context: { baseUrl: string; production: boolean }): OnboardingConfig | null {
  const url = env.RMM_ESIGN_OPENAPI_URL?.trim() ?? ''
  const token = env.RMM_ESIGN_OPENAPI_TOKEN?.trim() ?? ''
  const callbackSecret = env.RMM_ESIGN_OPENAPI_CALLBACK_SECRET?.trim() ?? ''
  const fakeValue = env.RMM_ESIGN_FAKE?.trim().toLowerCase() ?? ''
  if (!['', 'true', 'false'].includes(fakeValue)) throw new ConfigError('RMM_ESIGN_FAKE : true ou false attendu')
  const fake = fakeValue === 'true'

  if ((url === '') !== (token === '')) throw new ConfigError('RMM_ESIGN_OPENAPI_URL et RMM_ESIGN_OPENAPI_TOKEN vont ensemble : les deux ou aucune')
  if (callbackSecret && !url) throw new ConfigError('RMM_ESIGN_OPENAPI_CALLBACK_SECRET sans RMM_ESIGN_OPENAPI_URL')
  if (callbackSecret && callbackSecret.length < 32) throw new ConfigError('RMM_ESIGN_OPENAPI_CALLBACK_SECRET doit compter au moins 32 caractères')
  if (fake && url) throw new ConfigError('RMM_ESIGN_FAKE et RMM_ESIGN_OPENAPI_URL sont exclusives')
  if (fake && context.production) throw new ConfigError('RMM_ESIGN_FAKE est refusée en production')

  let esign: ESignConfig
  if (url) esign = { provider: 'openapi', baseUrl: httpsUrl('RMM_ESIGN_OPENAPI_URL', url), token, callbackSecret: callbackSecret || null }
  else if (fake) esign = { provider: 'fake' }
  else return null

  const registry = env.RMM_COMPANY_REGISTRY_URL?.trim()
  const baseUrl = context.baseUrl.replace(/\/+$/, '')
  const callbackPossible = esign.provider === 'openapi' && esign.callbackSecret !== null && baseUrl.startsWith('https://')
  return {
    esign,
    companyRegistryUrl: registry ? httpsUrl('RMM_COMPANY_REGISTRY_URL', registry) : COMPANY_REGISTRY_DEFAULT_URL,
    callbackUrl: callbackPossible ? `${baseUrl}${OPENAPI_CALLBACK_PATH}` : null,
    completeUrl: `${baseUrl}${ONBOARDING_PAGE_PATH}`,
  }
}
