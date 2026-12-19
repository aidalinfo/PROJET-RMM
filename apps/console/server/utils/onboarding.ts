// Onboarding d'une structure (issue #253) : service du serveur Nitro, créé au premier usage depuis la
// configuration (`serverConfig().onboarding`). Signature inactive (drapeau `RMM_ESIGN_OPENAPI_ENABLED` éteint,
// par défaut, ou clés absentes) : `null`, routes en 404, aucun appel Openapi.

import type { Cidr } from '../lib/ip-filter'
import { createCompanyRegistry } from '../lib/onboarding/company-registry'
import { isUnavailable, type OnboardingUnavailableReason } from '../lib/onboarding/config'
import { createForeignRegistry } from '../lib/onboarding/foreign-registry'
import type { ForeignAvailability } from '../lib/onboarding/handlers'
import { createOnboardingService, type OnboardingService } from '../lib/onboarding/service'
import { createESignProviderFor } from '../lib/onboarding/wiring'
import { serverAudit, serverAuth, serverConfig, serverPool } from './auth'

let service: OnboardingService | null | undefined

export function serverOnboarding(): OnboardingService | null {
  if (service !== undefined) return service
  const config = serverConfig()
  const onboarding = config.onboarding ?? null
  if (!onboarding || isUnavailable(onboarding)) {
    if (onboarding && onboarding.unavailable === 'keys_missing') console.warn('[onboarding] RMM_ESIGN_OPENAPI_ENABLED=true mais URL ou jeton Openapi absents : signature indisponible')
    service = null
    return service
  }
  const esign = createESignProviderFor(onboarding)
  service = createOnboardingService({
    pool: serverPool(),
    audit: serverAudit(),
    registry: createCompanyRegistry({ baseUrl: onboarding.companyRegistryUrl }),
    // Hors de France (issue #263) : fournisseurs éteints sauf drapeau (VIES) ou clé (Companies House).
    foreignRegistry: createForeignRegistry({ vies: onboarding.foreign.vies, companiesHouse: onboarding.foreign.companiesHouse }),
    foreignContractEnabled: onboarding.foreign.contractEnabled,
    esign,
    createOrganization: (body) => serverAuth().api.createOrganization({ body }),
    serviceUrl: config.baseUrl,
  })
  return service
}

/** Pourquoi l'onboarding est indisponible (`disabled`, `keys_missing`), ou `null` s'il est actif. */
export function serverOnboardingUnavailableReason(): OnboardingUnavailableReason | null {
  const onboarding = serverConfig().onboarding
  return onboarding && !isUnavailable(onboarding) ? null : (onboarding?.unavailable ?? 'disabled')
}

/** Secret des callbacks Openapi, ou `null` (pas de callback : interrogation seule). */
export function serverOpenapiCallbackSecret(): string | null {
  const onboarding = serverConfig().onboarding
  return onboarding && !isUnavailable(onboarding) && onboarding.esign.provider === 'openapi' && onboarding.callbackUrl ? onboarding.esign.callbackSecret : null
}

/** Adresses d'où Openapi appelle le callback (liste vide : pas de filtrage réseau). */
export function serverOpenapiCallbackCidrs(): readonly Cidr[] {
  const onboarding = serverConfig().onboarding
  return onboarding && !isUnavailable(onboarding) && onboarding.esign.provider === 'openapi' ? onboarding.esign.callbackCidrs : []
}

/** Fournisseurs hors de France actifs et contrat hors France ouvert (dits à l'écran, jamais la clé). */
export function serverOnboardingForeign(): ForeignAvailability {
  const onboarding = serverConfig().onboarding
  if (!onboarding || isUnavailable(onboarding)) return { vies: false, companiesHouse: false, contract: false }
  return { vies: onboarding.foreign.vies !== null, companiesHouse: onboarding.foreign.companiesHouse !== null, contract: onboarding.foreign.contractEnabled }
}
