// Inscription libre (ADR 0035) : création de l'organisation de la personne connectée, avec ses accords. 404 tant qu'elle est fermée (défaut).
import { createSignupOrganizationHandler } from '../../../lib/signup/handlers'
import { serverAuth, serverConfig, serverSignupService } from '../../../utils/auth'

export default createSignupOrganizationHandler({ auth: serverAuth, service: serverSignupService, baseUrl: () => serverConfig().baseUrl })
