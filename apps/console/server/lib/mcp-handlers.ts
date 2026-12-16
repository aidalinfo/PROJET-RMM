// Gestionnaires h3 du serveur d'autorisation du MCP (spec 2026-11-30-mcp-design §4.1), construits par
// fabrique comme `console-handlers.ts` : les fichiers de route (`server/routes/.well-known/**`,
// `server/api/console/mcp-*`) y branchent l'instance du serveur, les tests d'intégration une instance de
// test (tests/integration/mcp-oauth.spec.ts, C3 dans c3-console.spec.ts).
//
// - Découverte (RFC 9728, RFC 8414, OpenID) servie À LA RACINE : un client MCP part du 401 de /mcp
//   (`WWW-Authenticate: …resource_metadata`), lit le document de la RESSOURCE, y trouve l'émetteur,
//   puis cherche ses métadonnées. Les documents de l'émetteur viennent du fournisseur, jamais recopiés ;
//   celui de la ressource est construit ici.
// - Écran de consentement : la description d'une demande SIGNÉE par le fournisseur.
// - « Mes connexions » : clients autorisés par la personne connectée, et leur révocation.
//
// Cloisonnement : tout ce qui suit est propre à la PERSONNE de la session (consentements, jetons) ; aucune
// organisation n'est lue dans la requête. Les organisations montrées sur l'écran de consentement sont
// celles de la session dont l'accès des agents IA est activé.

import { oauthProviderAuthServerMetadata, oauthProviderOpenIdConfigMetadata, verifyOAuthQueryParams } from '@better-auth/oauth-provider'
import { createError, defineEventHandler, getQuery, getRequestHeaders, getRouterParam, toWebRequest, type H3Event } from 'h3'
import type { Pool } from 'pg'

import type { AuditSink } from './audit'
import type { Auth } from './auth'
import type { OrgIpAllowlist } from './ip-filter'
import { CLIENT_IP_HEADER } from './ip-filter-handler'
import { organizationsRefusingAddress } from './mcp-consent-ip'
import { issuerPathSegment, protectedResourceDocument, requestedScopes, sameRedirect } from './mcp-oauth'
import { hostOf, listMcpConnections, revokeMcpConnection, stringList } from './mcp-tokens'
import type { AiAccessOrganization, AiAccessReader } from './rmm-schema'

export interface McpHandlerDeps {
  auth: () => Auth
  pool: () => Pool
}

/** Émetteur annoncé par le fournisseur (`jwt.issuer`, par défaut `BETTER_AUTH_URL`) : celui du `iss` des jetons. */
async function issuerOf(auth: Auth): Promise<string> {
  const config = (await auth.api.getOAuthServerConfig()) as { issuer: string }
  return config.issuer
}

function headersOf(event: H3Event): Headers {
  return new Headers(getRequestHeaders(event) as Record<string, string>)
}

async function requireSession(auth: Auth, event: H3Event) {
  const session = await auth.api.getSession({ headers: headersOf(event) })
  if (!session) throw createError({ statusCode: 401, statusMessage: 'Unauthorized' })
  return session
}

function notFound(code: string) {
  return createError({ statusCode: 404, statusMessage: 'Not Found', data: { code } })
}

// ---------------------------------------------------------------------------------------------------
// Découverte

/**
 * `/.well-known/oauth-protected-resource[/mcp]` (RFC 9728) : le document que désigne le
 * `WWW-Authenticate` du 401 de rmm-server. `insertedPath` : forme à chemin inséré, seul `mcp` existe.
 */
export function createProtectedResourceHandler(deps: Pick<McpHandlerDeps, 'auth'> & { enabled: () => boolean; resource: () => string; insertedPath?: boolean }) {
  return defineEventHandler(async (event) => {
    if (!deps.enabled()) throw notFound('MCP_DISABLED')
    if (deps.insertedPath && getRouterParam(event, 'path') !== 'mcp') throw notFound('NOT_A_RESOURCE')
    const body = protectedResourceDocument(deps.resource(), await issuerOf(deps.auth()))
    return new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json', 'cache-control': 'public, max-age=300' } })
  })
}

/**
 * `/.well-known/oauth-authorization-server` (RFC 8414) ou `/.well-known/openid-configuration`, à la
 * racine, ou avec le chemin de l'émetteur inséré (RFC 8414 § 3.1). L'émetteur par défaut est à la
 * racine : la forme à chemin inséré n'existe alors pas (404).
 */
export function createIssuerMetadataHandler(deps: Pick<McpHandlerDeps, 'auth'> & { enabled: () => boolean; document: 'oauth-authorization-server' | 'openid-configuration'; insertedPath?: boolean }) {
  return defineEventHandler(async (event) => {
    // MCP coupé (ADR 0018) : pas de serveur d'autorisation, donc rien à découvrir (issue #56).
    if (!deps.enabled()) throw notFound('MCP_DISABLED')
    const auth = deps.auth()
    if (deps.insertedPath) {
      const segment = issuerPathSegment(await issuerOf(auth))
      if (!segment || getRouterParam(event, 'path') !== segment) throw notFound('NOT_AN_ISSUER')
    }
    const serve = deps.document === 'oauth-authorization-server' ? oauthProviderAuthServerMetadata(auth) : oauthProviderOpenIdConfigMetadata(auth)
    return serve(toWebRequest(event))
  })
}

// ---------------------------------------------------------------------------------------------------
// Écran de consentement

interface OAuthClientRow {
  clientId: string
  name?: string | null
  redirectUris?: string[] | string | null
  disabled?: boolean | null
}



export interface ConsentDescription {
  clientName: string
  redirectHost: string
  /** Organisations que l'agent pourra lire : celles de la personne dont l'accès des agents IA est activé. */
  organizations: AiAccessOrganization[]
  /**
   * Portées demandées (`scope` de la demande SIGNÉE) : l'écran annonce les propositions d'actions
   * seulement si `rmm:actions` en fait partie (spec 2026-11-30-mcp-v2-actions §4.4).
   */
  scopes: string[]
}

/**
 * GET /api/console/mcp-consent?oauth_query=… : ce que montre l'écran de consentement. Rien n'est cru avant
 * d'avoir vérifié la signature et l'échéance de la demande (sinon n'importe qui fabriquerait un écran
 * « Claude » vers un hôte rassurant), puis que l'URL de retour est INSCRITE pour ce client : c'est elle qui
 * recevra le code. Toute cause de refus rend le MÊME 404.
 */
export function createMcpConsentHandler(deps: Pick<McpHandlerDeps, 'auth'> & { aiAccess: () => AiAccessReader; orgAllowlist: () => OrgIpAllowlist }) {
  return defineEventHandler(async (event): Promise<ConsentDescription> => {
    const auth = deps.auth()
    const session = await requireSession(auth, event)
    const raw = getQuery(event).oauth_query
    const query = typeof raw === 'string' ? raw.replace(/^\?/, '') : ''
    const ctx = await auth.$context
    if (!query || !(await verifyOAuthQueryParams(query, ctx.secret))) throw notFound('REQUEST_NOT_FOUND')
    const params = new URLSearchParams(query)
    const clientId = params.get('client_id')
    const redirectUri = params.get('redirect_uri')
    if (!clientId || !redirectUri) throw notFound('REQUEST_NOT_FOUND')
    const client = await ctx.adapter.findOne<OAuthClientRow>({ model: 'oauthClient', where: [{ field: 'clientId', value: clientId }] })
    const registered = stringList(client?.redirectUris)
    const redirectHost = hostOf(redirectUri)
    if (!client || client.disabled || !redirectHost || !registered.some((r) => sameRedirect(r, redirectUri))) throw notFound('REQUEST_NOT_FOUND')
    // Issue #150 : la liste d'IP de CHAQUE organisation que le jeton portera doit admettre l'adresse, pas
    // seulement celle de l'organisation active (seule appliquée par le filtre). Même contrôle que la
    // garde de `/oauth2/consent` (auth.ts) : l'écran ne propose pas un consentement qui serait refusé.
    let refused: string[]
    try {
      refused = await organizationsRefusingAddress({ aiAccess: deps.aiAccess(), orgAllowlist: deps.orgAllowlist() }, session.user.id, getRequestHeaders(event)[CLIENT_IP_HEADER])
    } catch (error) {
      console.error('[mcp-consent] listes d’IP illisibles', error)
      throw createError({ statusCode: 503, statusMessage: 'Service Unavailable', data: { code: 'IP_ALLOWLIST_UNAVAILABLE' } })
    }
    if (refused.length > 0) throw createError({ statusCode: 403, statusMessage: 'Forbidden', data: { code: 'IP_NOT_ALLOWED' } })
    return {
      clientName: client.name || clientId,
      redirectHost,
      organizations: await deps.aiAccess().enabledOrganizations(session.user.id),
      scopes: requestedScopes(params.get('scope')),
    }
  })
}

// ---------------------------------------------------------------------------------------------------
// Mes connexions


/** GET /api/console/mcp-clients : connexions de la personne de la session. */
export function createMcpClientsListHandler(deps: McpHandlerDeps) {
  return defineEventHandler(async (event) => {
    const session = await requireSession(deps.auth(), event)
    return listMcpConnections(deps.pool(), session.user.id)
  })
}

const CLIENT_ID = /^[A-Za-z0-9_-]{1,128}$/

/**
 * DELETE /api/console/mcp-clients/:clientId : révoque SA connexion à ce client. Rien à révoquer (client
 * inconnu, ou autorisé par une autre personne seulement) : 404, sans dire si le client existe. Audité
 * (S8), réussite comme refus.
 */
export function createMcpClientRevokeHandler(deps: McpHandlerDeps & { audit: () => AuditSink }) {
  return defineEventHandler(async (event) => {
    const session = await requireSession(deps.auth(), event)
    const clientId = getRouterParam(event, 'clientId') ?? ''
    const removed = CLIENT_ID.test(clientId) ? await revokeMcpConnection(deps.pool(), session.user.id, clientId) : 0
    const ip = getRequestHeaders(event)[CLIENT_IP_HEADER] || null
    const impersonated = (session.session as { impersonatedBy?: unknown }).impersonatedBy
    const impersonatedBy = typeof impersonated === 'string' && impersonated ? impersonated : null
    try {
      await deps.audit().record({
        occurredAt: new Date().toISOString(),
        action: 'mcp_client.revoke',
        result: removed > 0 ? 'success' : 'failure',
        actor: { userId: session.user.id, email: session.user.email },
        organizationId: null,
        target: { type: 'oauth_client', id: CLIENT_ID.test(clientId) ? clientId : null },
        ip,
        details: {
          ...(removed > 0 ? {} : { error: 'NOT_FOUND' }),
          // Action faite en se faisant passer pour l'utilisateur (plugin admin) : l'administrateur réel.
          ...(impersonatedBy ? { impersonatedBy } : {}),
        },
      })
    } catch (error) {
      // La révocation a eu lieu : l'échec d'écriture de l'audit doit se voir dans le journal du serveur.
      console.error('[audit] écriture impossible', 'mcp_client.revoke', error)
    }
    if (removed === 0) throw notFound('CONNECTION_NOT_FOUND')
    return { ok: true }
  })
}
