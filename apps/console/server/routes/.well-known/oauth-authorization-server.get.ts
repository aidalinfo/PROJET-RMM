// Métadonnées de l'émetteur (RFC 8414) à la racine, produites par le fournisseur. Voir server/lib/mcp-handlers.ts.
import { createIssuerMetadataHandler } from '../../lib/mcp-handlers'
import { serverAuth, serverConfig } from '../../utils/auth'

export default createIssuerMetadataHandler({ auth: serverAuth, enabled: () => serverConfig().mcpEnabled, document: 'oauth-authorization-server' })
