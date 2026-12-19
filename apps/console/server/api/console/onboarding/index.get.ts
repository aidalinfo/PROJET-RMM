// Onboarding d'une structure (issue #253) : état et onboardings de l'utilisateur. Voir server/lib/onboarding/handlers.ts.
import { createOnboardingListHandler } from '../../../lib/onboarding/handlers'
import { serverAuth } from '../../../utils/auth'
import { serverOnboarding, serverOnboardingUnavailableReason } from '../../../utils/onboarding'

export default createOnboardingListHandler({ auth: serverAuth, service: serverOnboarding, unavailableReason: serverOnboardingUnavailableReason })
