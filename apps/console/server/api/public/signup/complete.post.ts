// Inscription libre (ADR 0035) : création du compte depuis le lien reçu. 404 tant qu'elle est fermée (défaut).
import { createSignupCompleteHandler } from '../../../lib/signup/handlers'
import { serverConfig, serverSignupService } from '../../../utils/auth'

export default createSignupCompleteHandler({ service: serverSignupService, baseUrl: () => serverConfig().baseUrl })
