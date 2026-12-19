// Onboarding d'une structure (issue #253) : état, relu chez le prestataire pendant la signature. Voir server/lib/onboarding/handlers.ts.
import { createOnboardingGetHandler } from '../../../lib/onboarding/handlers'
import { serverAuth } from '../../../utils/auth'
import { serverOnboarding } from '../../../utils/onboarding'

export default createOnboardingGetHandler({ auth: serverAuth, service: serverOnboarding })
