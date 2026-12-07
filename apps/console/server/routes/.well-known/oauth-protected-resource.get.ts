// Découverte depuis la RESSOURCE (RFC 9728) : le document que désigne le `WWW-Authenticate` du 401 de
// rmm-server sur /mcp. Voir server/lib/mcp-handlers.ts.
import { createProtectedResourceHandler } from '../../lib/mcp-handlers'
import { serverAuth, serverConfig } from '../../utils/auth'

export default createProtectedResourceHandler({ auth: serverAuth, enabled: () => serverConfig().mcpEnabled, resource: () => serverConfig().mcpResource })
