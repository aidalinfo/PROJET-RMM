// Inscription libre (ADR 0035) : documents à accepter. 404 tant qu'elle est fermée (défaut).
import { createSignupInfoHandler } from '../../../lib/signup/handlers'
import { serverConfig, serverSignupService } from '../../../utils/auth'

export default createSignupInfoHandler({ service: serverSignupService, baseUrl: () => serverConfig().baseUrl })
