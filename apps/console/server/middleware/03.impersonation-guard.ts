// Garde des routes Nitro de la console pour une session ouverte sous l'identité d'un membre : aucune écriture
// de `/api/console/**`, sauf l'exception écrite. Voir server/lib/impersonation-guard.ts ; la garde de
// `/api/auth/**` est dans le crochet `before` de Better Auth (auth.ts).
import { createImpersonationGuardHandler } from '../lib/impersonation-guard'
import { serverAudit, serverAuth, serverPool } from '../utils/auth'

export default createImpersonationGuardHandler({ auth: serverAuth, pool: serverPool, audit: serverAudit })
