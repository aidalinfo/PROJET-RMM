// Informations affichées sur la page d'acceptation d'une invitation (destinataire non connecté).
import { createError, defineEventHandler, getRouterParam } from 'h3'

import { findPendingInvitation } from '../../../lib/console-queries'
import { serverPool } from '../../../utils/auth'

export default defineEventHandler(async (event) => {
  const id = getRouterParam(event, 'id') ?? ''
  const invitation = /^[A-Za-z0-9_-]{8,64}$/.test(id) ? await findPendingInvitation(serverPool(), id) : null
  if (!invitation) throw createError({ statusCode: 404, statusMessage: 'Not Found', data: { code: 'INVITATION_NOT_FOUND' } })
  return invitation
})
