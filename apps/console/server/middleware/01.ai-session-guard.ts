// Garde des sessions d'agent IA sur les routes Nitro de la console (issue #298, suite de #105, ADR 0022) :
// pendant une session de dépannage visuel d'un agent IA pour la personne, aucune écriture de
// `/api/console/**` ne s'exécute (409 `AI_SESSION_OPEN`), sauf les exceptions écrites. Voir
// server/lib/ai-session-guard.ts. Après le filtre d'IP (00.ip-filter.ts) ; la garde de `/api/auth/**` est
// dans le crochet `before` de Better Auth (auth.ts).
import { createAiSessionGuardHandler } from '../lib/ai-session-guard'
import { serverAiSessions, serverAudit, serverAuth, serverPool } from '../utils/auth'

export default createAiSessionGuardHandler({ auth: serverAuth, pool: serverPool, aiSessions: serverAiSessions, audit: serverAudit })
