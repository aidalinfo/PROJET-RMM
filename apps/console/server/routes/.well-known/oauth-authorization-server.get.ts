// Métadonnées de l'émetteur (RFC 8414) à la racine, produites par le fournisseur. Voir server/lib/mcp-handlers.ts.
import { createIssuerMetadataHandler } from '../../lib/mcp-handlers'
import { serverAuth } from '../../utils/auth'

export default createIssuerMetadataHandler({ auth: serverAuth, document: 'oauth-authorization-server' })
