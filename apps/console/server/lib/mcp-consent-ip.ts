// Listes d'IP (S14) au consentement MCP (issue #150).
//
// Le jeton MCP porte TOUTES les organisations de la personne dont l'accès des agents IA est activé
// (`customAccessTokenClaims`, auth.ts), pas seulement l'organisation active. Le filtre IP de la console
// (`00.ip-filter.ts`) n'applique que la liste de l'organisation active : depuis une adresse que la liste
// de A refuse, un membre de A et de B basculait sur B, consentait, et recevait un jeton qui lit A.
//
// Invariant : un consentement n'est accordé, et un code d'autorisation n'est émis, que si l'adresse du
// client est admise par la liste de CHAQUE organisation que le jeton portera. Même sémantique que le
// filtre : aucune entrée = libre ; toutes les entrées expirées = refus ; adresse inconnue face à une
// liste = refus. Une liste ou un réglage illisible : 503 (jamais d'ouverture par défaut).

import { APIError } from 'better-auth/api'

import { decideOrganization, parseIp, type OrgIpAllowlist } from './ip-filter'
import type { AiAccessReader } from './rmm-schema'

/** Codes des refus du contrôle (corps de l'erreur) ; audités `mcp_client.ip_denied` (audit.ts). */
export const MCP_CONSENT_IP_REFUSAL_CODES: ReadonlySet<string> = new Set(['IP_NOT_ALLOWED', 'IP_ALLOWLIST_UNAVAILABLE'])

export interface ConsentIpDeps {
  aiAccess: AiAccessReader
  orgAllowlist: OrgIpAllowlist
}

/**
 * Organisations que le jeton porterait et dont la liste refuse `clientIp` (adresse résolue par le filtre,
 * `x-rmm-client-ip` ; vide ou absente = inconnue). Lève une `APIError` 503 si une lecture échoue.
 */
export async function organizationsRefusingAddress(deps: ConsentIpDeps, userId: string, clientIp: string | null | undefined): Promise<string[]> {
  const ip = clientIp ? parseIp(clientIp) : null
  try {
    const organizations = await deps.aiAccess.enabledOrganizations(userId)
    const refused: string[] = []
    for (const org of organizations) {
      const cidrs = await deps.orgAllowlist.allowedCidrs(org.id)
      if (!decideOrganization(ip, cidrs).allowed) refused.push(org.id)
    }
    return refused
  } catch (error) {
    console.error('[mcp-consent-ip] liste d’IP ou accès des agents IA illisible', userId, error)
    throw new APIError('SERVICE_UNAVAILABLE', { code: 'IP_ALLOWLIST_UNAVAILABLE', message: 'Cannot check the IP allowlists of your organizations; try again later' })
  }
}

/**
 * Refuse (403 `IP_NOT_ALLOWED`) si la liste d'une des organisations que le jeton porterait refuse
 * l'adresse. `refusedOrganizations` (corps de l'erreur) : organisations dont la personne est membre,
 * reprises par l'audit pour écrire au journal de chacune.
 */
export async function assertConsentAddressAllowed(deps: ConsentIpDeps, userId: string, clientIp: string | null | undefined): Promise<void> {
  const refused = await organizationsRefusingAddress(deps, userId, clientIp)
  if (refused.length > 0) {
    throw new APIError('FORBIDDEN', {
      code: 'IP_NOT_ALLOWED',
      message: 'Your address is not allowed by the IP allowlist of an organization this AI agent would read',
      refusedOrganizations: refused,
    })
  }
}

/**
 * Valeur d'une ligne `verification` : `null` si ce n'est pas un code d'autorisation OAuth (format écrit
 * par `@better-auth/oauth-provider`, `redirectWithAuthorizationCode`), sinon la personne du code (`''`
 * si elle manque : l'appelant refuse).
 */
export function authorizationCodeUser(value: unknown): string | null {
  if (typeof value !== 'string' || !value.includes('authorization_code')) return null
  let parsed: { type?: unknown; userId?: unknown }
  try {
    parsed = JSON.parse(value) as { type?: unknown; userId?: unknown }
  } catch {
    // Pas du JSON : ce n'est pas une valeur écrite par le fournisseur OAuth.
    return null
  }
  if (!parsed || parsed.type !== 'authorization_code') return null
  return typeof parsed.userId === 'string' ? parsed.userId : ''
}
