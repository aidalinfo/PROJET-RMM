// Onboarding d'une structure (issue #253) : ouverture, fiche relue au registre. Voir server/lib/onboarding/handlers.ts.
import { createOnboardingStartHandler } from '../../../lib/onboarding/handlers'
import { serverAuth } from '../../../utils/auth'
import { serverOnboarding } from '../../../utils/onboarding'

export default createOnboardingStartHandler({ auth: serverAuth, service: serverOnboarding })
