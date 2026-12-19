// Déclarations de structures hors de France à revoir (issue #263, ADR 0037) : administrateur de l'instance
// seulement. Voir server/lib/onboarding/handlers.ts.
import { createOnboardingReviewListHandler } from '../../../lib/onboarding/handlers'
import { serverAuth } from '../../../utils/auth'
import { serverOnboarding } from '../../../utils/onboarding'

export default createOnboardingReviewListHandler({ auth: serverAuth, service: serverOnboarding })
