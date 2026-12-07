// RFC 9728 § 3.1, chemin de la ressource inséré : `/.well-known/oauth-protected-resource/mcp`. Tout autre
// chemin n'est pas une ressource d'ici : 404.
import { createProtectedResourceHandler } from '../../../lib/mcp-handlers'
import { serverAuth, serverConfig } from '../../../utils/auth'

export default createProtectedResourceHandler({ auth: serverAuth, enabled: () => serverConfig().mcpEnabled, resource: () => serverConfig().mcpResource, insertedPath: true })
