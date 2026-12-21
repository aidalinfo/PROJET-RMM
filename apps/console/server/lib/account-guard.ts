// Garde des routes Nitro de la console (`/api/console/**`) pour les actions d'administration sur les membres
// (issue #315, ADR 0038), complément de la garde de Better Auth (`auth.ts`, `guardMemberAdministration`) :
// - exigence en attente sur le compte (mot de passe à changer, 2FA à activer) : 403 `ACCOUNT_SETUP_REQUIRED`,
//   lecture comprise : la personne ne fait rien d'autre que sécuriser son compte ;
// - appartenance à l'organisation active désactivée : 403 `MEMBERSHIP_DISABLED`. Ses sessions ouvertes sur
//   cette organisation sont supprimées à la désactivation ; cette garde ferme la course restante.
// Sans session, la route répond elle-même 401. Les routes publiques (`/api/public/**`) n'ont pas de session.

import { createError, defineEventHandler, getRequestHeaders } from 'h3'
import type { Pool } from 'pg'

import { pendingAccountRequirements, type RequirementFields } from '../../shared/account-requirements'
import type { Auth } from './auth'
import { normalizeRequestPath } from './ip-filter'

/** Chemin soumis à la garde : tout `/api/console/**` (chemin normalisé, casse ignorée ; indécodable : gardé). */
export function isAccountGuardedPath(rawPath: string): boolean {
  const normalized = normalizeRequestPath(rawPath)
  if (normalized === null) return true
  return normalized.toLowerCase().startsWith('/api/console/')
}

export interface AccountGuardDeps {
  auth: () => Auth
  pool: () => Pool
}

export function createAccountGuardHandler(deps: AccountGuardDeps) {
  return defineEventHandler(async (event) => {
    if (!isAccountGuardedPath(event.path)) return
    const session = await deps.auth().api.getSession({ headers: new Headers(getRequestHeaders(event) as Record<string, string>) })
    if (!session) return
    if (pendingAccountRequirements(session.user as RequirementFields).length > 0) {
      throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'ACCOUNT_SETUP_REQUIRED' } })
    }
    const organizationId = (session.session as { activeOrganizationId?: string | null }).activeOrganizationId
    if (!organizationId) return
    const disabled = await deps.pool().query(`select 1 from "member" where "userId" = $1 and "organizationId" = $2 and "disabledAt" is not null limit 1`, [session.user.id, organizationId])
    if ((disabled.rowCount ?? 0) > 0) throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'MEMBERSHIP_DISABLED' } })
  })
}
