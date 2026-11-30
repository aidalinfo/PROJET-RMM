// Clients MCP autorisés par la personne connectée (écran « Agents IA »). Voir server/lib/mcp-handlers.ts.
import { createMcpClientsListHandler } from '../../../lib/mcp-handlers'
import { serverAuth, serverPool } from '../../../utils/auth'

export default createMcpClientsListHandler({ auth: serverAuth, pool: serverPool })
