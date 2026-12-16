// Description d'une demande d'autorisation SIGNÉE, pour l'écran de consentement. Voir server/lib/mcp-handlers.ts.
import { createMcpConsentHandler } from '../../lib/mcp-handlers'
import { serverAiAccess, serverAuth, serverOrgIpAllowlist } from '../../utils/auth'

export default createMcpConsentHandler({ auth: serverAuth, aiAccess: serverAiAccess, orgAllowlist: serverOrgIpAllowlist })
