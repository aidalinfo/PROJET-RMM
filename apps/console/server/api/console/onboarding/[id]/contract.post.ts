// Onboarding d'une structure (issue #253) : contrat généré et envoyé à la signature. Voir server/lib/onboarding/handlers.ts.
import { createOnboardingContractHandler } from '../../../../lib/onboarding/handlers'
import { serverAuth } from '../../../../utils/auth'
import { serverOnboarding } from '../../../../utils/onboarding'

export default createOnboardingContractHandler({ auth: serverAuth, service: serverOnboarding })
