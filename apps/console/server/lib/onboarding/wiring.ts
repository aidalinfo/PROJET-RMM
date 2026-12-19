// Choix du prestataire de signature depuis la configuration (issue #253). Séparé de `server/utils` (Nitro)
// pour être testé sans serveur : signature inactive (drapeau `RMM_ESIGN_OPENAPI_ENABLED` éteint, par défaut,
// ou clés absentes) => AUCUN prestataire, donc aucun client HTTP Openapi construit ni appelé.

import { isUnavailable, type OnboardingConfig, type OnboardingUnavailable } from './config'
import { createFakeESignProvider, createOpenapiESignProvider, type ESignProvider, type FetchLike } from './esign'

/** Mode factice (développement, aperçu) : contrat « signé » 15 s après l'envoi, sans page de signature. */
export const FAKE_AUTO_SIGN_MS = 15_000

export function createESignProviderFor(config: OnboardingConfig | OnboardingUnavailable | null | undefined, options: { fetch?: FetchLike } = {}): ESignProvider | null {
  if (!config || isUnavailable(config)) return null
  if (config.esign.provider === 'fake') return createFakeESignProvider({ autoSignAfterMs: FAKE_AUTO_SIGN_MS })
  return createOpenapiESignProvider({
    baseUrl: config.esign.baseUrl,
    token: config.esign.token,
    callback: config.callbackUrl && config.esign.callbackSecret ? { url: config.callbackUrl, secret: config.esign.callbackSecret } : null,
    completeUrl: config.completeUrl,
    fetch: options.fetch,
  })
}
