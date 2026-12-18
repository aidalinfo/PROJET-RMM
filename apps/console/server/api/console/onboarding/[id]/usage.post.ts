// Onboarding d'une structure (issue #253) : usage déclaré (interne ou MSP). Voir server/lib/onboarding/handlers.ts.
import { createOnboardingUsageHandler } from '../../../../lib/onboarding/handlers'
import { serverAuth } from '../../../../utils/auth'
import { serverOnboarding } from '../../../../utils/onboarding'

export default createOnboardingUsageHandler({ auth: serverAuth, service: serverOnboarding })
