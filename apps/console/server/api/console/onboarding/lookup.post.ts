// Onboarding d'une structure (issue #253) : aperçu de la fiche du registre (SIREN/SIRET). Voir server/lib/onboarding/handlers.ts.
import { createOnboardingLookupHandler } from '../../../lib/onboarding/handlers'
import { serverAuth } from '../../../utils/auth'
import { serverOnboarding } from '../../../utils/onboarding'

export default createOnboardingLookupHandler({ auth: serverAuth, service: serverOnboarding })
