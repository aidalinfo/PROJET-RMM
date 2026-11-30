// Découverte OpenID Connect à la racine : repli de certains clients MCP. Voir server/lib/mcp-handlers.ts.
import { createIssuerMetadataHandler } from '../../lib/mcp-handlers'
import { serverAuth } from '../../utils/auth'

export default createIssuerMetadataHandler({ auth: serverAuth, document: 'openid-configuration' })
