// Callback d'état d'Openapi eSignature (issue #253) : secret d'en-tête, état relu chez Openapi. Voir server/lib/onboarding/handlers.ts.
import { createOpenapiCallbackHandler } from '../../../lib/onboarding/handlers'
import { serverOnboarding, serverOpenapiCallbackSecret } from '../../../utils/onboarding'

export default createOpenapiCallbackHandler({ service: serverOnboarding, callbackSecret: serverOpenapiCallbackSecret })
