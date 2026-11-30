// Révocation d'un client MCP par la personne connectée (jetons et consentement). Voir server/lib/mcp-handlers.ts.
import { createMcpClientRevokeHandler } from '../../../lib/mcp-handlers'
import { serverAudit, serverAuth, serverPool } from '../../../utils/auth'

export default createMcpClientRevokeHandler({ auth: serverAuth, pool: serverPool, audit: serverAudit })
