// Gestionnaire h3 du filtrage par IP (S14), monté en middleware Nitro (`server/middleware/`).
//
// 1. Adresse du client lue à travers les seuls proxys de confiance (`resolveClientIp`).
// 2. Liste globale de l'instance (`RMM_CONSOLE_ALLOWED_CIDRS`).
// 3. Liste de l'organisation active, quand une source de listes par organisation est branchée. Les
//    endpoints qui désignent une organisation explicitement n'acceptent que l'organisation active
//    (crochet `before` de auth.ts) : la liste de l'organisation active est donc celle de la requête.
//    Exception : l'autorisation d'un client MCP, dont le jeton porte TOUTES les organisations à accès IA
//    activé de la personne ; leurs listes sont contrôlées par auth.ts (`mcp-consent-ip.ts`, issue #150).
// Un `X-Forwarded-For` illisible venant d'un proxy de confiance est rejeté (400) ; une liste
// d'organisation illisible (base en erreur) donne 503 : jamais d'ouverture par défaut.
// L'adresse retenue est réécrite dans `x-rmm-client-ip` (toute valeur envoyée par le client est
// écrasée) : Better Auth la lit pour ses limites de débit et ses sessions, jamais `X-Forwarded-For`.

import { createError, defineEventHandler, type H3Event } from 'h3'

import { decide, decideOrganization, MalformedForwardedForError, normalizeRequestPath, pathForLog, resolveClientIp, type IpFilterConfig, type OrgIpAllowlist } from './ip-filter'

export const CLIENT_IP_HEADER = 'x-rmm-client-ip'

export interface IpFilterHandlerOptions {
  config: IpFilterConfig
  orgAllowlist: OrgIpAllowlist
  /** Organisation active de la requête (session), seulement si `orgAllowlist.enabled`. */
  activeOrganization?: (event: H3Event) => Promise<string | null>
  /**
   * Organisation résiliée (issue #234) : fermée à ses membres dès la fin de contrat (403
   * `ORGANIZATION_CLOSED`). Lecture illisible : 503, jamais d'ouverture par défaut.
   */
  closedOrganization?: (organizationId: string) => Promise<boolean>
  /** `path` est déjà nettoyé pour le journal (`pathForLog` : ni requête, ni jeton dans le chemin). */
  onReject?: (info: { clientIp: string | null; path: string; reason: string }) => void
  /**
   * Chemins exacts hors liste d'IP, protégés autrement : le webhook Stripe (lot 12), appelé depuis les
   * adresses de Stripe et authentifié par la signature de chaque événement.
   */
  exemptPaths?: ReadonlySet<string>
  /**
   * Préfixes exemptés : le préfixe lui-même et tout chemin qui le prolonge par `/`. Seulement pour un
   * chemin déjà normal (`raw === normalized`) : `<préfixe>/../../api/…` reste filtré.
   */
  exemptPrefixes?: readonly string[]
  /**
   * Motifs exemptés (expressions ancrées) : chemins à segment variable, comme la page publique de
   * téléchargement `/d/<identifiant>`. Même règle que les préfixes : chemin déjà normal seulement.
   */
  exemptPatterns?: readonly RegExp[]
}

/** Le chemin brut de la requête est-il exempté de toute liste d'IP ? */
export function isExemptPath(rawPath: string, exact: ReadonlySet<string> | undefined, prefixes: readonly string[] | undefined, patterns?: readonly RegExp[]): boolean {
  const raw = rawPath.split('?')[0] ?? ''
  if (exact?.has(raw)) return true
  if ((!prefixes?.length && !patterns?.length) || normalizeRequestPath(rawPath) !== raw) return false
  return (prefixes ?? []).some((p) => raw === p || raw.startsWith(`${p}/`)) || (patterns ?? []).some((re) => re.test(raw))
}

function forbidden() {
  return createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IP_NOT_ALLOWED' } })
}

export function createIpFilterHandler(options: IpFilterHandlerOptions) {
  return defineEventHandler(async (event) => {
    const req = event.node.req
    const xff = req.headers['x-forwarded-for']
    const forwardedFor = Array.isArray(xff) ? xff.join(',') : xff
    let clientIp: ReturnType<typeof resolveClientIp>
    try {
      clientIp = resolveClientIp(req.socket?.remoteAddress, forwardedFor, options.config.trustedProxies)
    } catch (error) {
      if (!(error instanceof MalformedForwardedForError)) throw error
      req.headers[CLIENT_IP_HEADER] = ''
      options.onReject?.({ clientIp: null, path: pathForLog(event.path), reason: 'malformed-forwarded-for' })
      throw createError({ statusCode: 400, statusMessage: 'Bad Request', data: { code: 'MALFORMED_FORWARDED_FOR' } })
    }

    req.headers[CLIENT_IP_HEADER] = clientIp ? clientIp.toString() : ''

    if (isExemptPath(event.path, options.exemptPaths, options.exemptPrefixes, options.exemptPatterns)) return

    const global = decide(clientIp, options.config.allowed)
    if (!global.allowed) {
      options.onReject?.({ clientIp: global.clientIp, path: pathForLog(event.path), reason: `instance:${global.reason}` })
      throw forbidden()
    }

    if (options.orgAllowlist.enabled && options.activeOrganization) {
      const organizationId = await options.activeOrganization(event)
      if (organizationId) {
        let cidrs: string[] | null
        try {
          cidrs = await options.orgAllowlist.allowedCidrs(organizationId)
        } catch (error) {
          // Liste illisible : on ne sait pas si l'organisation est restreinte, donc on refuse.
          console.error('[ip-filter] liste de l\'organisation illisible', organizationId, error)
          options.onReject?.({ clientIp: clientIp ? clientIp.toString() : null, path: pathForLog(event.path), reason: 'organization:unavailable' })
          throw createError({ statusCode: 503, statusMessage: 'Service Unavailable', data: { code: 'IP_ALLOWLIST_UNAVAILABLE' } })
        }
        const perOrg = decideOrganization(clientIp, cidrs)
        if (!perOrg.allowed) {
          options.onReject?.({ clientIp: perOrg.clientIp, path: pathForLog(event.path), reason: `organization:${perOrg.reason}` })
          throw forbidden()
        }
        if (options.closedOrganization) {
          let closed: boolean
          try {
            closed = await options.closedOrganization(organizationId)
          } catch (error) {
            console.error('[ip-filter] fin de contrat de l\'organisation illisible', organizationId, error)
            throw createError({ statusCode: 503, statusMessage: 'Service Unavailable', data: { code: 'ORGANIZATION_STATE_UNAVAILABLE' } })
          }
          if (closed) {
            options.onReject?.({ clientIp: clientIp ? clientIp.toString() : null, path: pathForLog(event.path), reason: 'organization:closed' })
            throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'ORGANIZATION_CLOSED' } })
          }
        }
      }
    }
  })
}
