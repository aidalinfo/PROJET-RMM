// Décision sur une déclaration hors de France (issue #263, ADR 0037) : approuvée ou refusée, par
// l'administrateur de l'instance. Voir server/lib/onboarding/handlers.ts.
import { createOnboardingReviewHandler } from '../../../lib/onboarding/handlers'
import { serverAuth } from '../../../utils/auth'
import { serverOnboarding } from '../../../utils/onboarding'

export default createOnboardingReviewHandler({ auth: serverAuth, service: serverOnboarding })
