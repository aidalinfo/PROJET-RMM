// Inscription libre (ADR 0035) : défi de preuve de travail ALTCHA. 404 tant qu'elle est fermée (défaut).
import { createSignupChallengeHandler } from '../../../lib/signup/handlers'
import { serverConfig, serverSignupService } from '../../../utils/auth'

export default createSignupChallengeHandler({ service: serverSignupService, baseUrl: () => serverConfig().baseUrl })
