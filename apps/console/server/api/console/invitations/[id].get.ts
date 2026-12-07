// Informations affichées sur la page d'acceptation d'une invitation (destinataire non connecté).
import { createInvitationHandler } from '../../../lib/console-handlers'
import { serverConfig, serverPool } from '../../../utils/auth'

export default createInvitationHandler({ pool: serverPool, secret: () => serverConfig().secret })
