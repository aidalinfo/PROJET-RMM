// Inscription libre (ADR 0035) : la personne connectée peut-elle créer son organisation. 404 tant qu'elle est fermée (défaut).
import { createSignupOrganizationInfoHandler } from '../../../lib/signup/handlers'
import { serverAuth, serverConfig, serverSignupService } from '../../../utils/auth'

export default createSignupOrganizationInfoHandler({ auth: serverAuth, service: serverSignupService, baseUrl: () => serverConfig().baseUrl })
