// Onboarding d'une structure (issue #253) : état et onboardings de l'utilisateur ; fournisseurs hors de
// France actifs (issue #263). Voir server/lib/onboarding/handlers.ts.
import { createOnboardingListHandler } from '../../../lib/onboarding/handlers'
import { serverAuth } from '../../../utils/auth'
import { serverOnboarding, serverOnboardingForeign, serverOnboardingUnavailableReason } from '../../../utils/onboarding'

export default createOnboardingListHandler({ auth: serverAuth, service: serverOnboarding, unavailableReason: serverOnboardingUnavailableReason, foreign: serverOnboardingForeign })
