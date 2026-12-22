// Inscription libre (ADR 0035) : envoi d'un lien à une adresse. 404 tant qu'elle est fermée (défaut).
import { createSignupRequestHandler } from '../../../lib/signup/handlers'
import { serverConfig, serverSignupService } from '../../../utils/auth'

export default createSignupRequestHandler({ service: serverSignupService, baseUrl: () => serverConfig().baseUrl })
