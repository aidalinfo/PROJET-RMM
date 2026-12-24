// Serveur d'autorisation OAuth 2.1 du serveur MCP (spec 2026-11-30-mcp-design §4.1) : ce que la console
// garde AUTOUR de `@better-auth/oauth-provider` 1.7.28. Repris du code maison de Motion Studio
// (`server/lib/mcpOAuth.ts`, `redirectUri.ts`), sans dépendance à l'environnement : la configuration
// arrive en paramètre (config.ts). Module pur : testé sans base (tests/unit/mcp-oauth.spec.ts).
//
// CE QUE LE FOURNISSEUR FAIT LUI-MÊME (1.7.28) :
//   - `/oauth2/authorize` renvoie vers `consentPage` tant qu'aucun `oauthConsent` (ce client, cette
//     personne) ne couvre les portées et la ressource demandées ; `prompt=none` sans consentement ⇒
//     `consent_required` ;
//   - l'écran reçoit la requête d'autorisation SIGNÉE (HMAC du secret Better Auth), jamais un code ;
//   - la décision (`/oauth2/consent`) est écrite pour la personne de la SESSION ;
//   - `skip_consent` est refusé à l'inscription dynamique ; PKCE S256 exigé d'un client public ;
//   - le jeton d'accès est un JWT (plugin `jwt`, mêmes clés que l'ADR 0002) dès que la ressource
//     demandée est une ressource déclarée (`resources`, table `oauthResource`).
//
// CE QUI RESTE À LA CONSOLE :
//   1. `assertMcpRegistration` : inscription PUBLIQUE bornée (URL de retour en boucle locale ou origine
//      de `RMM_MCP_REDIRECT_ORIGINS`), aucune cible de sortie réseau (`jwks_uri`, `backchannel_logout_uri`) ;
//   2. `normalizeMcpRegistration` : un client de bureau (Claude Code) inscrit `http://127.0.0.1:<port>`
//      sans se dire `native` ;
//   3. `isOpenOAuthPath` : seuls les points du PROTOCOLE restent ouverts. Le fournisseur expose aussi la
//      gestion des clients à toute personne connectée (`create-client`, `update-client`, `rotate-secret`,
//      `delete-client`, `/admin/oauth2/*`) : `update-client` remplacerait les URL de retour d'un client
//      déjà autorisé par sa victime, et le code suivant partirait chez l'attaquant SANS écran. La console
//      n'en utilise aucun (révocation : `/api/console/mcp-clients`).
import { APIError } from 'better-auth/api'
import type { Pool } from 'pg'

/**
 * Portée qui permet à un agent de PROPOSER des actions (spec 2026-11-30-mcp-v2-actions §4.4). Elle ne
 * donne aucun pouvoir d'exécution : chaque demande attend la validation d'un humain dans la console
 * (`/api/v1/ai-actions/{id}/approve`, jeton de session). rmm-server refuse les outils d'action sans elle.
 */
export const MCP_ACTIONS_SCOPE = 'rmm:actions'

/** Portées du fournisseur, en UN exemplaire (aussi `scopes_supported` des métadonnées de l'émetteur). */
export const MCP_OAUTH_SCOPES = ['openid', 'profile', 'email', 'offline_access', MCP_ACTIONS_SCOPE] as const

/** Portées d'une demande d'autorisation (`scope`, séparées par des espaces), sans doublon. */
export function requestedScopes(scope: string | null | undefined): string[] {
  return [...new Set((scope ?? '').split(/\s+/).filter(Boolean))]
}

/**
 * Durée de vie du jeton d'accès MCP : 5 minutes, même fenêtre résiduelle que l'ADR 0002. rmm-server refuse
 * un jeton plus long : relever d'abord `MAX_TOKEN_LIFETIME` (`crates/server-auth`, ADR 0040).
 */
export const MCP_ACCESS_TOKEN_TTL_SECONDS = 300

/**
 * Durée de vie d'un jeton de rafraîchissement : 14 jours, GLISSANTS (chaque rafraîchissement en émet un
 * neuf). Un agent utilisé au moins une fois tous les 14 jours reste branché ; au-delà, nouvel écran de
 * consentement. Plus court que le défaut du fournisseur (30 jours) : un jeton de rafraîchissement
 * (`offline_access`) n'est pas lié à la session, et seuls le bannissement (`customAccessTokenClaims`),
 * la révocation et les crochets de auth.ts (mot de passe changé ou réinitialisé, sessions révoquées,
 * compte banni ou supprimé) le coupent avant son échéance.
 */
export const MCP_REFRESH_TOKEN_TTL_SECONDS = 14 * 24 * 3600

/**
 * Limites de débit du fournisseur, par adresse et par chemin. claude.ai et ChatGPT appellent `token` et
 * `register` depuis QUELQUES adresses partagées par tous leurs utilisateurs : les défauts du fournisseur
 * (20 jetons et 5 inscriptions par minute et par adresse) bloqueraient toute une instance dès quelques
 * techniciens. `token` large (un rafraîchissement toutes les 5 minutes par connexion) ; `register` borné
 * (une inscription par connexion d'un agent, pas par appel) ; `authorize` reste au défaut (navigateur de
 * la personne, adresse propre).
 */
export const MCP_RATE_LIMITS = {
  token: { window: 60, max: 600 },
  register: { window: 60, max: 30 },
  revoke: { window: 60, max: 120 },
} as const

/**
 * Points du protocole OAuth / OIDC laissés ouverts ; tout autre `/oauth2/*` ou `/admin/oauth2/*` : 404.
 * `end-session` (déconnexion OIDC initiée par le client) n'a pas d'usage pour un agent MCP : fermé.
 */
export const OPEN_OAUTH_PATHS: ReadonlySet<string> = new Set([
  '/oauth2/authorize',
  '/oauth2/token',
  '/oauth2/register',
  '/oauth2/consent',
  '/oauth2/continue',
  '/oauth2/userinfo',
  '/oauth2/revoke',
  '/oauth2/introspect',
  '/oauth2/public-client',
  '/oauth2/public-client-prelogin',
])

/** Le chemin (relatif à `/api/auth`) est-il ouvert ? Tout ce qui n'est pas OAuth l'est (autres gardes). */
export function isOpenOAuthPath(path: string): boolean {
  if (!path.startsWith('/oauth2/') && !path.startsWith('/admin/oauth2')) return true
  return OPEN_OAUTH_PATHS.has(path)
}

const LOOPBACK = new Set(['localhost', '127.0.0.1', '[::1]'])

/**
 * URL de retour acceptée à l'inscription dynamique : boucle locale en http (client natif, RFC 8252), ou
 * origine déclarée. Sans cette borne, n'importe qui inscrirait un client qui renvoie le code chez lui.
 */
export function isAllowedRedirect(uri: string, origins: readonly string[]): boolean {
  // Une URI qui porte une virgule reste un piège pour tout lecteur qui les rejoindrait.
  if (uri.includes(',')) return false
  let u: URL
  try {
    u = new URL(uri)
  } catch {
    return false
  }
  if (u.username || u.password) return false
  if (u.protocol === 'http:' && LOOPBACK.has(u.hostname)) return true
  return u.protocol === 'https:' && origins.includes(u.origin)
}

function isLoopbackHttp(uri: unknown): boolean {
  if (typeof uri !== 'string') return false
  try {
    const u = new URL(uri)
    return u.protocol === 'http:' && LOOPBACK.has(u.hostname)
  } catch {
    return false
  }
}

/**
 * Corps d'inscription à faire suivre, ou `null` s'il est inchangé. Un client de BUREAU (Claude Code)
 * inscrit `http://127.0.0.1:<port>` sans se dire `native` ; le fournisseur lui appliquerait la règle
 * d'un client `web` (https exigé). Toutes ses redirections en boucle locale et rien de déclaré ⇒
 * `native` (RFC 8252) : c'est ce qu'il est, rien d'autre n'est assoupli.
 */
export function normalizeMcpRegistration(body: unknown): Record<string, unknown> | null {
  const f = (body ?? {}) as Record<string, unknown>
  const uris = f.redirect_uris
  if (f.application_type !== undefined || !Array.isArray(uris) || !uris.length || !uris.every(isLoopbackHttp)) return null
  return { ...f, application_type: 'native' }
}

const OUTBOUND_FIELDS = ['jwks_uri', 'backchannel_logout_uri'] as const

/** Refuse (400, erreurs RFC 7591) une inscription hors des bornes ci-dessus. */
export function assertMcpRegistration(body: unknown, origins: readonly string[]): void {
  const f = (body ?? {}) as Record<string, unknown>
  for (const field of OUTBOUND_FIELDS) {
    if (f[field] !== undefined) {
      throw new APIError('BAD_REQUEST', { error: 'invalid_client_metadata', error_description: `${field} is not accepted on this server` })
    }
  }
  for (const key of ['redirect_uris', 'post_logout_redirect_uris'] as const) {
    const uris = f[key]
    if (uris === undefined && key === 'post_logout_redirect_uris') continue
    if (!Array.isArray(uris) || (key === 'redirect_uris' && !uris.length) || !uris.every((u) => typeof u === 'string' && isAllowedRedirect(u, origins))) {
      throw new APIError('BAD_REQUEST', { error: 'invalid_redirect_uri', error_description: 'Redirect URI not allowed (loopback or declared origin only)' })
    }
  }
}

/**
 * À l'identique, ou pour une boucle locale en http au port près (RFC 8252 § 7.3, comme le fournisseur) :
 * l'URL de retour d'une demande est-elle une URL INSCRITE pour ce client ?
 */
export function sameRedirect(registered: string, requested: string): boolean {
  if (registered === requested) return true
  try {
    const a = new URL(registered)
    const b = new URL(requested)
    return a.protocol === 'http:' && b.protocol === 'http:' && LOOPBACK.has(a.hostname) && a.hostname === b.hostname && a.pathname === b.pathname && a.search === b.search
  } catch {
    return false
  }
}

/** Document RFC 9728 de la ressource `/mcp` : l'émetteur qui la protège, jeton dans l'en-tête seulement. */
export function protectedResourceDocument(resource: string, issuer: string) {
  // `scopes_supported` (RFC 9728 § 2) : un client MCP qui suit la révision 2025-11-25 y choisit les portées
  // de sa demande d'autorisation ; sans elles, il n'en demande aucune et reçoit celles de son inscription.
  return { resource, authorization_servers: [issuer], scopes_supported: [...MCP_OAUTH_SCOPES], bearer_methods_supported: ['header'] }
}

/**
 * Donne `rmm:actions` aux clients OAuth inscrits avant son introduction (0.3.0). Le fournisseur borne une
 * demande aux portées de l'INSCRIPTION du client, et une demande sans `scope` reçoit exactement celles-ci
 * (`@better-auth/oauth-provider`, autorisation) : un client inscrit en lecture seule ne pouvait donc jamais
 * l'obtenir, même rebranché (claude.ai garde son inscription). La portée reste montrée à l'écran de
 * consentement et ne sert à rien sans le réglage d'organisation et la validation humaine (ADR 0022).
 * Idempotent ; appelé par `db:migrate`. Rend le nombre de clients complétés.
 */
export async function ensureMcpClientScopes(pool: Pool): Promise<number> {
  const result = await pool.query(
    `update "oauthClient"
        set "scopes" = ("scopes"::jsonb || $1::jsonb)
      where "scopes" is not null
        and jsonb_typeof("scopes"::jsonb) = 'array'
        and not ("scopes"::jsonb ? $2)`,
    [JSON.stringify([MCP_ACTIONS_SCOPE]), MCP_ACTIONS_SCOPE],
  )
  return result.rowCount ?? 0
}

/**
 * Segment de chemin de l'émetteur, tel qu'un client l'insère après `/.well-known/<document>` (RFC 8414
 * § 3.1) : vide pour un émetteur à la racine (`https://console.example`, cas par défaut :
 * `RMM_JWT_ISSUER` = `BETTER_AUTH_URL`). Seul ce segment est servi ; tout autre chemin donne 404.
 */
export function issuerPathSegment(issuer: string): string {
  try {
    return new URL(issuer).pathname.replace(/^\/+|\/+$/g, '')
  } catch {
    return ''
  }
}

/**
 * Chemins de la console exemptés de la liste d'IP de l'instance et de celle de l'organisation (spec
 * §4.4, décision du commanditaire du 2026-11-30) : ceux qu'appellent les SERVEURS des clients MCP
 * (claude.ai, ChatGPT), et eux seuls. L'écran de connexion, l'écran de consentement, `authorize` et
 * `consent` (ouverts dans le navigateur de la personne) restent filtrés. Même liste dans le Caddyfile.
 */
export const MCP_IP_EXEMPT_PATHS: ReadonlySet<string> = new Set(['/api/auth/oauth2/register', '/api/auth/oauth2/token', '/api/auth/oauth2/revoke', '/api/auth/jwks'])

/** Préfixes exemptés : le document lui-même et ses formes à chemin inséré (`…/mcp`, `…/<émetteur>`). */
export const MCP_IP_EXEMPT_PREFIXES: readonly string[] = ['/.well-known/oauth-protected-resource', '/.well-known/oauth-authorization-server', '/.well-known/openid-configuration']

/**
 * Exemptions MCP de la liste d'IP, seulement quand le serveur MCP est SERVI (`RMM_MCP_RESOURCE` posée,
 * comme pour Caddy : `RMM_MCP_PUBLIC_PATHS` du compose, ADR 0018). MCP coupé : aucun de ces chemins
 * n'échappe à la liste.
 */
export function mcpIpExemptions(env: Record<string, string | undefined> = process.env): { paths: ReadonlySet<string>; prefixes: readonly string[] } {
  return env.RMM_MCP_RESOURCE?.trim() ? { paths: MCP_IP_EXEMPT_PATHS, prefixes: MCP_IP_EXEMPT_PREFIXES } : { paths: new Set(), prefixes: [] }
}
