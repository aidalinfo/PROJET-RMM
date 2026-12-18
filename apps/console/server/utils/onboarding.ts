// Onboarding d'une structure (issue #253) : service du serveur Nitro, créé au premier usage depuis la
// configuration (`serverConfig().onboarding`). `null` sans prestataire de signature : routes en 404.

import { createCompanyRegistry } from '../lib/onboarding/company-registry'
import { createFakeESignProvider, createOpenapiESignProvider, type ESignProvider } from '../lib/onboarding/esign'
import { createOnboardingService, type OnboardingService } from '../lib/onboarding/service'
import { serverAudit, serverAuth, serverConfig, serverPool } from './auth'

/** Mode factice (développement, aperçu) : contrat « signé » 15 s après l'envoi, sans page de signature. */
const FAKE_AUTO_SIGN_MS = 15_000

let service: OnboardingService | null | undefined

export function serverOnboarding(): OnboardingService | null {
  if (service !== undefined) return service
  const config = serverConfig()
  const onboarding = config.onboarding ?? null
  if (!onboarding) {
    service = null
    return service
  }
  const esign: ESignProvider =
    onboarding.esign.provider === 'openapi'
      ? createOpenapiESignProvider({
          baseUrl: onboarding.esign.baseUrl,
          token: onboarding.esign.token,
          callback: onboarding.callbackUrl && onboarding.esign.callbackSecret ? { url: onboarding.callbackUrl, secret: onboarding.esign.callbackSecret } : null,
          completeUrl: onboarding.completeUrl,
        })
      : createFakeESignProvider({ autoSignAfterMs: FAKE_AUTO_SIGN_MS })
  service = createOnboardingService({
    pool: serverPool(),
    audit: serverAudit(),
    registry: createCompanyRegistry({ baseUrl: onboarding.companyRegistryUrl }),
    esign,
    createOrganization: (body) => serverAuth().api.createOrganization({ body }),
    serviceUrl: config.baseUrl,
  })
  return service
}

/** Secret des callbacks Openapi, ou `null` (pas de callback : interrogation seule). */
export function serverOpenapiCallbackSecret(): string | null {
  const onboarding = serverConfig().onboarding
  return onboarding?.esign.provider === 'openapi' && onboarding.callbackUrl ? onboarding.esign.callbackSecret : null
}
