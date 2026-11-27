// Membres de l'organisation active, avec l'état de la double authentification et la dernière connexion
// (colonnes du tableau « Utilisateurs » de la maquette). L'organisation vient de la session (C1).
import { createError, defineEventHandler, getRequestHeaders } from 'h3'

import { listOrganizationMembers, NotAMemberError } from '../../lib/console-queries'
import { serverAuth, serverPool } from '../../utils/auth'

export default defineEventHandler(async (event) => {
  const session = await serverAuth().api.getSession({ headers: new Headers(getRequestHeaders(event) as Record<string, string>) })
  if (!session) throw createError({ statusCode: 401, statusMessage: 'Unauthorized' })
  const organizationId = (session.session as { activeOrganizationId?: string | null }).activeOrganizationId
  if (!organizationId) throw createError({ statusCode: 409, statusMessage: 'No active organization', data: { code: 'NO_ACTIVE_ORGANIZATION' } })
  try {
    return await listOrganizationMembers(serverPool(), session.user.id, organizationId)
  } catch (error) {
    if (error instanceof NotAMemberError) throw createError({ statusCode: 403, statusMessage: 'Forbidden' })
    throw error
  }
})
