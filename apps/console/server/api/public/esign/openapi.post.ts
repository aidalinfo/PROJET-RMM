// Callback d'état d'Openapi eSignature (issue #253) : secret d'en-tête, liste d'IP facultative, état relu chez Openapi. Voir server/lib/onboarding/handlers.ts.
import { createOpenapiCallbackHandler } from '../../../lib/onboarding/handlers'
import { serverOnboarding, serverOpenapiCallbackCidrs, serverOpenapiCallbackSecret } from '../../../utils/onboarding'

export default createOpenapiCallbackHandler({ service: serverOnboarding, callbackSecret: serverOpenapiCallbackSecret, allowedCidrs: serverOpenapiCallbackCidrs })
