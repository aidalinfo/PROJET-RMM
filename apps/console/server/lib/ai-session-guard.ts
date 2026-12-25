// Garde des sessions d'agent IA sur les routes Nitro de la console (issue #298, suite de #105 ; ADR 0022).
//
// Tant qu'un agent IA tient le clavier et la souris d'un poste pour la personne, sa console ne modifie rien :
// le poste piloté est peut-être celui où la console est ouverte. La garde de Better Auth (`auth.ts`,
// `refuseWhileAiSession`) ne voit que `/api/auth/**` ; celle-ci couvre `/api/console/**`, par défaut : toute
// requête autre qu'une lecture (`GET`, `HEAD`, `OPTIONS`) est refusée pendant la session (409
// `AI_SESSION_OPEN`), et une route ajoutée plus tard est couverte sans rien écrire. État illisible : 503
// `AI_SESSION_STATE_UNAVAILABLE` (échec fermé). Chaque refus est audité (`auth.ai_session.denied`, issue #49).
//
// Exceptions écrites (`AI_SESSION_PERMITTED_CONSOLE_ROUTES`) : seulement ce qui retire un accès.
// Les routes publiques (`/api/public/**`) n'ont pas de session : hors de cette garde.

import { createError, defineEventHandler, getRequestHeaders, type H3Event } from 'h3'
import type { Pool } from 'pg'

import { AI_SESSION_REFUSAL_ACTION, type AuditSink } from './audit'
import type { Auth } from './auth'
import { normalizeRequestPath } from './ip-filter'
import { CLIENT_IP_HEADER } from './ip-filter-handler'
import type { AiSessionReader } from './rmm-schema'
import { type ActorSession, sessionActor } from './session-actor'

/** Route d'écriture de `/api/console/**` permise malgré une garde, avec son motif. */
export interface PermittedConsoleRoute {
  method: string
  pattern: RegExp
  reason: string
}

/** Routes d'écriture de `/api/console/**` permises pendant une session d'agent IA. */
export const AI_SESSION_PERMITTED_CONSOLE_ROUTES: readonly PermittedConsoleRoute[] = [
  {
    method: 'DELETE',
    pattern: /^\/api\/console\/mcp-clients\/[^/]+$/,
    reason: 'révoque un client MCP : retire un accès (ADR 0022, complément du 8 décembre 2026)',
  },
]

const READ_METHODS = new Set(['GET', 'HEAD', 'OPTIONS'])

/**
 * La requête est-elle soumise à la garde ? Toute écriture sous `/api/console/` (chemin normalisé, casse
 * ignorée : `/%61pi/console/…` ou `//api/console/…` ne la contournent pas), sauf les exceptions écrites de la
 * garde qui appelle (`permitted`). Un chemin indécodable est gardé (échec fermé).
 */
export function isConsoleRouteGuarded(method: string, rawPath: string, permitted: readonly PermittedConsoleRoute[] = AI_SESSION_PERMITTED_CONSOLE_ROUTES): boolean {
  const verb = method.toUpperCase()
  if (READ_METHODS.has(verb)) return false
  const normalized = normalizeRequestPath(rawPath)
  if (normalized === null) return true
  const path = normalized.toLowerCase()
  if (!path.startsWith('/api/console/')) return false
  return !permitted.some((route) => route.method === verb && route.pattern.test(path))
}

export interface AiSessionGuardDeps {
  auth: () => Auth
  pool: () => Pool
  aiSessions: () => AiSessionReader
  audit: () => AuditSink
}

async function recordRefusal(deps: AiSessionGuardDeps, event: H3Event, session: ActorSession, path: string, code: string): Promise<void> {
  try {
    const by = await sessionActor(deps.pool(), session)
    await deps.audit().record({
      occurredAt: new Date().toISOString(),
      action: AI_SESSION_REFUSAL_ACTION,
      result: code === 'AI_SESSION_OPEN' ? 'denied' : 'failure',
      actor: by.actor,
      organizationId: null,
      target: { type: 'user', id: null },
      ip: getRequestHeaders(event)[CLIENT_IP_HEADER] || null,
      details: { requestedAction: null, path, method: event.method, error: code, ...by.details },
    })
  } catch (error) {
    // La requête reste refusée ; l'échec de l'audit est dit au journal du serveur.
    console.error('[ai-session-guard] audit du refus impossible', path, error instanceof Error ? error.message : error)
  }
}

/** Middleware Nitro : refuse les écritures de `/api/console/**` pendant une session d'agent IA de la personne. */
export function createAiSessionGuardHandler(deps: AiSessionGuardDeps) {
  return defineEventHandler(async (event) => {
    if (!isConsoleRouteGuarded(event.method, event.path)) return
    const session = await deps.auth().api.getSession({ headers: new Headers(getRequestHeaders(event) as Record<string, string>) })
    // Sans session, la route répond elle-même 401.
    if (!session) return
    const path = (normalizeRequestPath(event.path) ?? event.path.split('?')[0] ?? '').toLowerCase()
    let open: boolean
    try {
      open = await deps.aiSessions().openFor(session.user.id)
    } catch (error) {
      console.error('[ai-session-guard] état des sessions d’agent IA illisible', path, error instanceof Error ? error.message : error)
      await recordRefusal(deps, event, session, path, 'AI_SESSION_STATE_UNAVAILABLE')
      throw createError({ statusCode: 503, statusMessage: 'AI_SESSION_STATE_UNAVAILABLE', data: { code: 'AI_SESSION_STATE_UNAVAILABLE' } })
    }
    if (!open) return
    await recordRefusal(deps, event, session, path, 'AI_SESSION_OPEN')
    throw createError({ statusCode: 409, statusMessage: 'AI_SESSION_OPEN', data: { code: 'AI_SESSION_OPEN' } })
  })
}
