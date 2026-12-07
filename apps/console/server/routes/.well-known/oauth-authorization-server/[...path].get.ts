// RFC 8414 § 3.1, chemin de l'émetteur inséré. L'émetteur par défaut est à la racine : 404 dans ce cas.
import { createIssuerMetadataHandler } from '../../../lib/mcp-handlers'
import { serverAuth, serverConfig } from '../../../utils/auth'

export default createIssuerMetadataHandler({ auth: serverAuth, enabled: () => serverConfig().mcpEnabled, document: 'oauth-authorization-server', insertedPath: true })
