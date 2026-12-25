// Garde des sessions ouvertes sous l'identité d'un membre (`impersonatedBy`, plugin admin ; #72, #68) :
// l'administrateur de l'instance voit la console comme le membre, il n'y change rien. Toute écriture est
// refusée par défaut (403 `IMPERSONATION_FORBIDDEN`) : membres, rôles, invitations, réglages de
// l'organisation, compte du membre. Une route ajoutée plus tard est couverte sans rien écrire. Deux entrées :
// - Better Auth (`/api/auth/**`) : `refuseWhileImpersonating` dans le crochet `before` (auth.ts) ;
// - routes Nitro (`/api/console/**`) : ce middleware, même périmètre que la garde des sessions d'agent IA,
//   mais sa propre liste d'exceptions : révoquer un client MCP du membre, seule modification permise.
// Chaque refus est audité (`auth.impersonation.denied`) au nom de l'administrateur réel (`session-actor.ts`).
// Les services Rust n'ont rien à refuser : aucun jeton d'API n'est émis pour une telle session (ADR 0002).

import { createError, defineEventHandler, getRequestHeaders } from 'h3'
import type { Pool } from 'pg'

import { isConsoleRouteGuarded, type PermittedConsoleRoute } from './ai-session-guard'
import { IMPERSONATION_REFUSAL_ACTION, type AuditSink } from './audit'
import type { Auth } from './auth'
import { normalizeRequestPath } from './ip-filter'
import { CLIENT_IP_HEADER } from './ip-filter-handler'
import { impersonatorOf, sessionActor } from './session-actor'

/**
 * Seule modification permise sous l'identité d'un membre (décision du commanditaire, #72). Liste distincte de
 * celle des sessions d'agent IA : une exception ajoutée là-bas n'ouvre rien ici.
 */
export const IMPERSONATION_PERMITTED_CONSOLE_ROUTES: readonly PermittedConsoleRoute[] = [
  {
    method: 'DELETE',
    pattern: /^\/api\/console\/mcp-clients\/[^/]+$/,
    reason: 'révoque un client MCP du membre : retire un accès, audité au nom de l’administrateur réel',
  },
]

export interface ImpersonationGuardDeps {
  auth: () => Auth
  pool: () => Pool
  audit: () => AuditSink
}

/** Middleware Nitro : refuse les écritures de `/api/console/**` à une session ouverte sous l'identité d'un membre. */
export function createImpersonationGuardHandler(deps: ImpersonationGuardDeps) {
  return defineEventHandler(async (event) => {
    if (!isConsoleRouteGuarded(event.method, event.path, IMPERSONATION_PERMITTED_CONSOLE_ROUTES)) return
    const session = await deps.auth().api.getSession({ headers: new Headers(getRequestHeaders(event) as Record<string, string>) })
    // Sans session, la route répond elle-même 401.
    if (!session || !impersonatorOf(session.session)) return
    const path = (normalizeRequestPath(event.path) ?? event.path.split('?')[0] ?? '').toLowerCase()
    try {
      const by = await sessionActor(deps.pool(), session)
      // Journal de l'organisation active, si le membre représenté en est encore membre ; sinon de l'instance (C5).
      const active = (session.session as { activeOrganizationId?: string | null }).activeOrganizationId ?? null
      const member = active ? await deps.pool().query(`select 1 from "member" where "userId" = $1 and "organizationId" = $2 limit 1`, [session.user.id, active]) : null
      await deps.audit().record({
        occurredAt: new Date().toISOString(),
        action: IMPERSONATION_REFUSAL_ACTION,
        result: 'denied',
        actor: by.actor,
        organizationId: member?.rowCount ? active : null,
        target: { type: 'user', id: session.user.id },
        ip: getRequestHeaders(event)[CLIENT_IP_HEADER] || null,
        details: { requestedAction: null, path, method: event.method, error: 'IMPERSONATION_FORBIDDEN', ...by.details },
      })
    } catch (error) {
      // La requête reste refusée ; l'échec de l'audit est dit au journal du serveur.
      console.error('[impersonation-guard] audit du refus impossible', path, error)
    }
    throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IMPERSONATION_FORBIDDEN' } })
  })
}
