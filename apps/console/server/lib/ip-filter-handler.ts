// Gestionnaire h3 du filtrage par IP (S14), monté en middleware Nitro (`server/middleware/`).
//
// 1. Adresse du client lue à travers les seuls proxys de confiance (`resolveClientIp`).
// 2. Liste globale de l'instance (`RMM_CONSOLE_ALLOWED_CIDRS`).
// 3. Liste de l'organisation active, quand une source de listes par organisation est branchée.
// L'adresse retenue est réécrite dans `x-rmm-client-ip` (toute valeur envoyée par le client est
// écrasée) : Better Auth la lit pour ses limites de débit et ses sessions, jamais `X-Forwarded-For`.

import { createError, defineEventHandler, type H3Event } from 'h3'

import { decide, parseCidrList, resolveClientIp, type IpFilterConfig, type OrgIpAllowlist } from './ip-filter'

export const CLIENT_IP_HEADER = 'x-rmm-client-ip'

export interface IpFilterHandlerOptions {
  config: IpFilterConfig
  orgAllowlist: OrgIpAllowlist
  /** Organisation active de la requête (session), seulement si `orgAllowlist.enabled`. */
  activeOrganization?: (event: H3Event) => Promise<string | null>
  onReject?: (info: { clientIp: string | null; path: string; reason: string }) => void
  /**
   * Chemins exacts hors liste d'IP, protégés autrement : le webhook Stripe (lot 12), appelé depuis les
   * adresses de Stripe et authentifié par la signature de chaque événement.
   */
  exemptPaths?: ReadonlySet<string>
}

function forbidden() {
  return createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IP_NOT_ALLOWED' } })
}

export function createIpFilterHandler(options: IpFilterHandlerOptions) {
  return defineEventHandler(async (event) => {
    const req = event.node.req
    const xff = req.headers['x-forwarded-for']
    const forwardedFor = Array.isArray(xff) ? xff.join(',') : xff
    const clientIp = resolveClientIp(req.socket?.remoteAddress, forwardedFor, options.config.trustedProxies)

    req.headers[CLIENT_IP_HEADER] = clientIp ? clientIp.toString() : ''

    if (options.exemptPaths?.has(event.path.split('?')[0] ?? '')) return

    const global = decide(clientIp, options.config.allowed)
    if (!global.allowed) {
      options.onReject?.({ clientIp: global.clientIp, path: event.path, reason: `instance:${global.reason}` })
      throw forbidden()
    }

    if (options.orgAllowlist.enabled && options.activeOrganization) {
      const organizationId = await options.activeOrganization(event)
      if (organizationId) {
        const cidrs = await options.orgAllowlist.allowedCidrs(organizationId)
        if (cidrs) {
          const perOrg = decide(clientIp, parseCidrList(cidrs.join(',')))
          if (!perOrg.allowed) {
            options.onReject?.({ clientIp: perOrg.clientIp, path: event.path, reason: `organization:${perOrg.reason}` })
            throw forbidden()
          }
        }
      }
    }
  })
}
