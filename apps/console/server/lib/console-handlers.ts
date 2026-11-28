// Gestionnaires h3 des routes propres à la console (`server/api/console/**`), construits par fabrique :
// les fichiers de route y branchent l'instance du serveur (`server/utils/auth.ts`), les tests
// d'intégration une instance de test (tests/integration/c3-console.spec.ts, C3 côté console).
//
// Cloisonnement (CDC §7.5, C1/C2) : l'organisation n'est jamais lue dans la requête HTTP ; elle vient de
// la session (organisation active) et l'appartenance est revérifiée dans la requête SQL.

import { createError, defineEventHandler, getRequestHeaders, getRouterParam } from 'h3'
import type { Pool } from 'pg'

import type { Auth } from './auth'
import { findPendingInvitation, listOrganizationMembers, NotAMemberError } from './console-queries'

export interface ConsoleHandlerDeps {
  auth: () => Auth
  pool: () => Pool
}

/** GET /api/console/members : membres de l'organisation ACTIVE de la session. */
export function createMembersHandler(deps: ConsoleHandlerDeps) {
  return defineEventHandler(async (event) => {
    const session = await deps.auth().api.getSession({ headers: new Headers(getRequestHeaders(event) as Record<string, string>) })
    if (!session) throw createError({ statusCode: 401, statusMessage: 'Unauthorized' })
    const organizationId = (session.session as { activeOrganizationId?: string | null }).activeOrganizationId
    if (!organizationId) throw createError({ statusCode: 409, statusMessage: 'No active organization', data: { code: 'NO_ACTIVE_ORGANIZATION' } })
    try {
      return await listOrganizationMembers(deps.pool(), session.user.id, organizationId)
    } catch (error) {
      if (error instanceof NotAMemberError) throw createError({ statusCode: 403, statusMessage: 'Forbidden' })
      throw error
    }
  })
}

/**
 * GET /api/console/invitations/:id : ce que la page d'acceptation affiche au destinataire, pas encore
 * connecté. Lien à capacité : l'identifiant (32 caractères aléatoires) n'est connu que du destinataire du
 * courriel ; une invitation inconnue, close ou expirée donne 404 sans distinguer ces cas.
 */
export function createInvitationHandler(deps: Pick<ConsoleHandlerDeps, 'pool'>) {
  return defineEventHandler(async (event) => {
    const id = getRouterParam(event, 'id') ?? ''
    const invitation = /^[A-Za-z0-9_-]{8,64}$/.test(id) ? await findPendingInvitation(deps.pool(), id) : null
    if (!invitation) throw createError({ statusCode: 404, statusMessage: 'Not Found', data: { code: 'INVITATION_NOT_FOUND' } })
    return invitation
  })
}
