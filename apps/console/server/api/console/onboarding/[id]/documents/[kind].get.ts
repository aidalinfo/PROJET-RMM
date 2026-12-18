// Onboarding d'une structure (issue #253) : PDF du contrat envoyé, signé, ou piste d'audit. Voir server/lib/onboarding/handlers.ts.
import { createOnboardingDocumentHandler } from '../../../../../lib/onboarding/handlers'
import { serverAuth } from '../../../../../utils/auth'
import { serverOnboarding } from '../../../../../utils/onboarding'

export default createOnboardingDocumentHandler({ auth: serverAuth, service: serverOnboarding })
