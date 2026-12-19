// Onboarding d'une structure (issue #253) : annule la demande de signature en cours (signataire mal saisi). Voir server/lib/onboarding/handlers.ts.
import { createOnboardingCancelHandler } from '../../../../lib/onboarding/handlers'
import { serverAuth } from '../../../../utils/auth'
import { serverOnboarding } from '../../../../utils/onboarding'

export default createOnboardingCancelHandler({ auth: serverAuth, service: serverOnboarding })
