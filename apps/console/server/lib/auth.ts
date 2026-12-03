// Instance Better Auth de la console (CDC §4.6, §11, annexe C.4).
//
// Module sans dépendance à Nuxt : le gestionnaire Nitro, le script de migration, le script d'amorçage
// et les tests d'intégration construisent tous l'instance par `createAuth`.
//
// - Comptes locaux par défaut (§12.2), vérification d'adresse exigée.
// - Plugins `organization` (rôles owner/admin/technician/viewer, `shared/access.ts`), `admin`,
//   `twoFactor` (TOTP et codes de secours, écran de la maquette) et `jwt` (couture vers les services
//   Rust, contrat de l'ADR 0002). `@better-auth/stripe` (facturation par organisation, lot 12)
//   seulement si Stripe est configuré : voir `billing.ts`.
// - `oauthProvider` (`@better-auth/oauth-provider`) : serveur d'autorisation OAuth 2.1 du serveur MCP
//   (spec 2026-11-30-mcp-design §4.1). Jeton d'accès JWT signé par le plugin `jwt` (mêmes clés), `aud` =
//   `<baseUrl>/mcp`, 5 minutes ; gardes de l'inscription et des routes de gestion dans `mcp-oauth.ts`.
// - Pas d'inscription libre : un compte se crée par invitation à une organisation (identifiant de
//   l'invitation exigé), ou par l'amorçage.
// - Une requête ne vise que l'organisation active (liste d'IP de l'organisation, S14).
// - Toute action sensible produit une entrée d'audit (S8), réussite comme échec ; un échec visant une
//   organisation dont l'acteur n'est pas membre va au journal de l'instance (C5).

import { oauthProvider, verifyOAuthQueryParams } from '@better-auth/oauth-provider'
import { betterAuth, type BetterAuthOptions } from 'better-auth'
import { APIError, createAuthMiddleware, getSessionFromCtx, isAPIError } from 'better-auth/api'
import { admin, jwt, organization, twoFactor } from 'better-auth/plugins'
import type { Pool } from 'pg'

import { ac, assignableRoles, CREATOR_ROLE, isInstanceAdmin, roles } from '../../shared/access'
import { describeAuthAction, type AuditSink } from './audit'
import { billingPlugins, billingSchemaPlugin, noteAuthLog, noteBillingFailure, runInWebhookScope, type BillingRuntime } from './billing'
import { DEFAULT_MCP_REDIRECT_ORIGINS, mcpResourceUrl, type ConsoleConfig } from './config'
import { CLIENT_IP_HEADER } from './ip-filter-handler'
import { invitationMail, localeFromHeaders, resetPasswordMail, verifyEmailMail } from './mail-templates'
import type { Mailer } from './mailer'
import { revokeOAuthTokensOfUser } from './mcp-tokens'
import { assertMcpRegistration, isOpenOAuthPath, MCP_ACCESS_TOKEN_TTL_SECONDS, MCP_OAUTH_SCOPES, MCP_RATE_LIMITS, MCP_REFRESH_TOKEN_TTL_SECONDS, normalizeMcpRegistration } from './mcp-oauth'
import { createAiAccessReader, type AiAccessReader } from './rmm-schema'

export const APP_NAME = 'RMM'
/** Durée de validité d'une invitation : 7 jours. */
export const INVITATION_TTL_SECONDS = 7 * 24 * 3600
/** Durée de validité d'un lien de réinitialisation : 30 minutes (texte de la maquette). */
export const RESET_TTL_SECONDS = 30 * 60
/**
 * Durée de validité du JWT de la couture vers les services Rust (ADR 0002) : 5 minutes. `org_role` y est
 * figé à l'émission et les services Rust ne relisent pas `member` : un membre retiré ou rétrogradé garde
 * ses droits côté API jusqu'à l'expiration du jeton déjà émis (plus la tolérance d'horloge du
 * vérificateur). Fenêtre résiduelle documentée dans l'ADR 0002.
 */
export const API_TOKEN_TTL_SECONDS = 5 * 60

/**
 * Limitation des requêtes de Better Auth, explicite : sans clé `rateLimit`, Better Auth ne l'active que
 * si NODE_ENV=production. Règles de Better Auth conservées : connexion, inscription, changement de mot
 * de passe ou d'adresse et double authentification à 3 requêtes par 10 s ; demande de réinitialisation
 * ou de courriel de vérification à 3 par minute ; tout autre chemin à `max` requêtes par `window`
 * secondes. Clé : adresse du client (`x-rmm-client-ip`, réécrite par le filtre IP) et chemin.
 *
 * Stockage en mémoire du processus : la console tourne en une seule instance (pile compose), et un
 * compteur perdu au redémarrage ne fait que rouvrir une fenêtre de 10 s. Plusieurs instances derrière
 * un répartiteur exigeraient un stockage partagé (`database` : table `rateLimit` à migrer).
 */
export const RATE_LIMIT = { enabled: true, storage: 'memory', window: 10, max: 100 } as const

export interface AuthDeps {
  config: Pick<ConsoleConfig, 'baseUrl' | 'secret' | 'jwtIssuer' | 'jwtAudience' | 'production'> & Partial<Pick<ConsoleConfig, 'mcpRedirectOrigins'>>
  pool: Pool
  /** Réglage « Accès des agents IA » (`rmm.org_ai_access`) ; un autre schéma n'est donné que par les tests. */
  aiAccess?: AiAccessReader
  mailer: Mailer
  audit: AuditSink
  /** Facturation SaaS : absente (auto-hébergement) = aucune route ni écran de facturation. */
  billing?: BillingRuntime | null
}

/**
 * L'invitation `invitationId` permet-elle de créer le compte `email` ? Elle doit exister, viser cette
 * adresse, être en attente et non expirée. L'identifiant (32 caractères aléatoires) n'est connu que du
 * destinataire du courriel : c'est lui, et non la seule adresse, qui prouve la possession de la boîte.
 */
export async function isValidSignUpInvitation(pool: Pool, invitationId: string, email: string): Promise<boolean> {
  const res = await pool.query(
    `select 1 from "invitation"
      where "id" = $1 and lower("email") = lower($2) and "status" = 'pending' and "expiresAt" > now() limit 1`,
    [invitationId, email],
  )
  return (res.rowCount ?? 0) > 0
}

async function memberRole(pool: Pool, userId: string, organizationId: string): Promise<string | null> {
  const res = await pool.query<{ role: string }>(
    `select "role" from "member" where "userId" = $1 and "organizationId" = $2 limit 1`,
    [userId, organizationId],
  )
  return res.rows[0]?.role ?? null
}

async function memberById(pool: Pool, memberId: string): Promise<{ role: string; organizationId: string } | null> {
  const res = await pool.query<{ role: string; organizationId: string }>(
    `select "role", "organizationId" from "member" where "id" = $1 limit 1`,
    [memberId],
  )
  return res.rows[0] ?? null
}

async function memberByEmail(pool: Pool, organizationId: string, email: string): Promise<{ role: string; organizationId: string } | null> {
  const res = await pool.query<{ role: string; organizationId: string }>(
    `select m."role", m."organizationId" from "member" m join "user" u on u."id" = m."userId"
      where m."organizationId" = $1 and lower(u."email") = lower($2) limit 1`,
    [organizationId, email],
  )
  return res.rows[0] ?? null
}

async function organizationIdBySlug(pool: Pool, slug: string): Promise<string | null> {
  const res = await pool.query<{ id: string }>(`select "id" from "organization" where "slug" = $1 limit 1`, [slug])
  return res.rows[0]?.id ?? null
}

async function invitationOrganization(pool: Pool, invitationId: string): Promise<string | null> {
  const res = await pool.query<{ organizationId: string }>(`select "organizationId" from "invitation" where "id" = $1 limit 1`, [invitationId])
  return res.rows[0]?.organizationId ?? null
}

async function firstOrganization(pool: Pool, userId: string): Promise<string | null> {
  const res = await pool.query<{ organizationId: string }>(
    `select "organizationId" from "member" where "userId" = $1 order by "createdAt" asc limit 1`,
    [userId],
  )
  return res.rows[0]?.organizationId ?? null
}

function text(value: unknown): string | null {
  return typeof value === 'string' && value.length > 0 ? value : null
}

/**
 * Chemins où une organisation autre que l'active peut être désignée : changer d'organisation, et les
 * actions du DESTINATAIRE d'une invitation (il n'est pas encore membre de l'organisation qui l'invite).
 */
const ORGANIZATION_SWITCH_PATHS = new Set(['/organization/set-active', '/organization/accept-invitation', '/organization/reject-invitation', '/organization/get-invitation'])

type SessionLike = { user: { id: string; email: string }; session: Record<string, unknown> }

function activeOrganizationOf(session: SessionLike | null): string | null {
  const value = session?.session.activeOrganizationId
  return typeof value === 'string' && value ? value : null
}

function requestedRoles(role: unknown): string[] {
  if (Array.isArray(role)) return role.filter((r): r is string => typeof r === 'string')
  if (typeof role === 'string') return role.split(',').map((r) => r.trim())
  return []
}

/**
 * Secondes UNIX d'un instant de la session (`createdAt`, `stepUpAt`) : `Date` de l'adaptateur, ou chaîne
 * ISO d'une session relue d'un cache : les deux sont acceptées. Valeur illisible : `null`.
 */
export function authTimeOf(createdAt: unknown): number | null {
  if (createdAt == null) return null
  const date = createdAt instanceof Date ? createdAt : new Date(typeof createdAt === 'number' ? createdAt : String(createdAt))
  const ms = date.getTime()
  return Number.isFinite(ms) ? Math.floor(ms / 1000) : null
}

/**
 * Revendication `auth_time` du jeton de la couture (spec 2026-11-30-mcp-v2-actions §4.6) : secondes UNIX
 * de la dernière preuve d'identité de la session, c'est-à-dire sa CRÉATION (mot de passe et second
 * facteur) ou, plus récente, sa dernière confirmation par un code TOTP (`stepUpAt`, « mode sudo » :
 * `/two-factor/verify-totp` sur une session ouverte). rmm-server exige une preuve de moins de 15 minutes
 * pour valider une action d'un agent IA ; un jeton gardé en cache ne la rajeunit pas. Aucune valeur
 * lisible : `null`, et rmm-server refuse la validation (`reauth_required`).
 */
export function sessionAuthTime(session: { createdAt?: unknown; stepUpAt?: unknown }): number | null {
  const times = [authTimeOf(session.createdAt), authTimeOf(session.stepUpAt)].filter((t): t is number => t !== null)
  return times.length ? Math.max(...times) : null
}

/**
 * Codes TOTP faux tolérés sur une même session ouverte avant de la fermer. Better Auth ne verrouille le
 * second facteur qu'à la connexion ; sans ce plafond, un cookie de session volé permettrait d'essayer
 * des codes sans fin (3 par 10 s) jusqu'à rouvrir la validation des actions d'agent IA.
 */
export const STEP_UP_MAX_FAILURES = 5

/** Compte banni (plugin admin), bannissement non échu. */
export function isBanned(user: { banned?: unknown; banExpires?: unknown }): boolean {
  if (user.banned !== true) return false
  if (user.banExpires == null) return true
  const until = user.banExpires instanceof Date ? user.banExpires : new Date(String(user.banExpires))
  return Number.isNaN(until.getTime()) || until > new Date()
}

/**
 * Actions après lesquelles TOUS les accès OAuth (MCP) d'un compte sont coupés : un jeton de
 * rafraîchissement (`offline_access`) n'est pas lié à la session et survivrait sinon au changement de
 * mot de passe, au bannissement ou à la révocation des sessions. Valeur : où lire le compte visé.
 */
const OAUTH_REVOKING_PATHS: Record<string, 'body.userId' | 'session' | 'reset-token'> = {
  '/reset-password': 'reset-token',
  '/change-password': 'session',
  '/admin/ban-user': 'body.userId',
  '/admin/revoke-user-sessions': 'body.userId',
  '/admin/remove-user': 'body.userId',
  '/admin/set-user-password': 'body.userId',
}

export function buildAuthOptions(deps: AuthDeps) {
  const { config, pool, mailer, audit } = deps
  const mcpResource = mcpResourceUrl(config.baseUrl)
  const mcpRedirectOrigins = config.mcpRedirectOrigins ?? [...DEFAULT_MCP_REDIRECT_ORIGINS]
  const aiAccess = deps.aiAccess ?? createAiAccessReader(pool)
  /**
   * Compte visé par une réinitialisation de mot de passe, lu AVANT (le jeton est consommé par l'endpoint),
   * par jeton : repris par le crochet `after` pour couper ses accès OAuth.
   */
  const resetTargets = new Map<string, string>()
  // Le schéma de la facturation existe toujours (migration stable) ; ses routes, seulement si configurée.
  const billing = deps.billing
    ? billingPlugins({ billing: deps.billing, pool, audit, recordAudit: (ctx, returned) => recordAudit(ctx as HookCtx, returned) })
    : [billingSchemaPlugin()]

  // Contexte d'un crochet (celui que reçoit `getSessionFromCtx`).
  type HookCtx = Parameters<typeof getSessionFromCtx>[0]

  async function sessionOf(ctx: HookCtx): Promise<SessionLike | null> {
    if (ctx.context.session) return ctx.context.session as unknown as SessionLike
    try {
      return ((await getSessionFromCtx(ctx)) as unknown as SessionLike | null) ?? null
    } catch (error) {
      console.warn('[auth] session illisible', ctx.path, error)
      return null
    }
  }

  /** Organisations désignées explicitement par la requête (corps ou paramètres). */
  async function designatedOrganizations(ctx: HookCtx, input: Record<string, unknown>): Promise<string[]> {
    const ids = new Set<string>()
    const id = text(input.organizationId)
    if (id) ids.add(id)
    const slug = text(input.organizationSlug)
    // Un identifiant introuvable n'est égal à aucune organisation active : refusé plus bas.
    if (slug) ids.add((await organizationIdBySlug(pool, slug)) ?? `slug:${slug}`)
    // Facturation (lot 12) : l'organisation est le `referenceId`.
    const reference = ctx.path?.startsWith('/subscription/') ? text(input.referenceId) : null
    if (reference) ids.add(reference)
    // Annuler une invitation agit sur l'organisation de l'invitation.
    const invitationId = ctx.path === '/organization/cancel-invitation' ? text(input.invitationId) : null
    if (invitationId) ids.add((await invitationOrganization(pool, invitationId)) ?? `invitation:${invitationId}`)
    return [...ids]
  }

  async function guard(ctx: HookCtx): Promise<{ context: { body: Record<string, unknown> } } | undefined> {
    const body = (ctx.body && typeof ctx.body === 'object' ? ctx.body : {}) as Record<string, unknown>
    const query = (ctx.query && typeof ctx.query === 'object' ? ctx.query : {}) as Record<string, unknown>

    // Réinitialisation du mot de passe : le compte visé, pour couper ses accès OAuth après (crochet `after`).
    if (ctx.path === '/reset-password') {
      const token = text(body.token) ?? text(query.token)
      const verification = token ? await ctx.context.internalAdapter.findVerificationValue(`reset-password:${token}`) : null
      if (token && verification && typeof verification.value === 'string') resetTargets.set(token, verification.value)
      return undefined
    }

    // Fournisseur OAuth du MCP : seuls les points du protocole existent ; la gestion des clients
    // (création, changement des URL de retour, secrets, `/admin/oauth2/*`) n'existe pas (404).
    if (!isOpenOAuthPath(ctx.path ?? '')) throw new APIError('NOT_FOUND', { message: 'Not Found' })
    // Inscription dynamique publique, bornée : URL de retour en boucle locale ou origine déclarée.
    if (ctx.path === '/oauth2/register') {
      assertMcpRegistration(ctx.body, mcpRedirectOrigins)
      const normalized = normalizeMcpRegistration(ctx.body)
      return normalized ? { context: { body: normalized } } : undefined
    }

    // Pas d'inscription libre : seulement avec l'identifiant d'une invitation en attente, non expirée,
    // adressée à cette adresse (connaître l'adresse d'un invité ne suffit pas).
    if (ctx.path === '/sign-up/email') {
      const email = text(body.email)
      const invitationId = text(body.invitationId)
      if (!email || !invitationId || !(await isValidSignUpInvitation(pool, invitationId, email))) {
        throw new APIError('FORBIDDEN', { code: 'SIGN_UP_REQUIRES_INVITATION', message: 'Sign-up requires a pending invitation' })
      }
      return undefined
    }

    // Une requête n'agit que sur l'organisation ACTIVE (S14, C1) : la liste d'IP appliquée par le
    // middleware est celle de l'organisation active ; désigner une autre organisation par
    // `organizationId`, `organizationSlug` ou `referenceId` la contournerait. Changer d'organisation
    // passe par `set-active`, qui exige d'en être membre ; la requête suivante subit sa liste.
    if (!ORGANIZATION_SWITCH_PATHS.has(ctx.path ?? '')) {
      const designated = await designatedOrganizations(ctx, { ...query, ...body })
      if (designated.length > 0) {
        const session = await sessionOf(ctx)
        // Sans session (appels internes `auth.api.*` de l'amorçage et de la CLI), rien à comparer :
        // les endpoints de Better Auth exigent eux-mêmes une session pour une requête HTTP.
        if (session) {
          const active = activeOrganizationOf(session)
          if (designated.some((id) => id !== active)) {
            throw new APIError('FORBIDDEN', { code: 'ORGANIZATION_NOT_ACTIVE', message: 'Only the active organization can be targeted; switch organization first' })
          }
        }
      }
    }

    // Seul un propriétaire nomme un propriétaire, et seul un propriétaire modifie ou retire un
    // propriétaire (Better Auth laisse un administrateur attribuer n'importe quel rôle).
    if (ctx.path === '/organization/invite-member' || ctx.path === '/organization/update-member-role' || ctx.path === '/organization/remove-member') {
      const session = await sessionOf(ctx)
      if (!session) return undefined
      let organizationId = text(body.organizationId) ?? activeOrganizationOf(session)
      let targetRole: string | null = null
      if (ctx.path !== '/organization/invite-member') {
        const ref = text(body.memberId) ?? text(body.memberIdOrEmail)
        if (ref) {
          // La cible se résout par identifiant OU par adresse (insensible à la casse) dans
          // l'organisation visée ; une référence fournie mais introuvable est refusée.
          const target = ref.includes('@') ? (organizationId ? await memberByEmail(pool, organizationId, ref) : null) : await memberById(pool, ref)
          if (!target || (organizationId && target.organizationId !== organizationId)) {
            throw new APIError('BAD_REQUEST', { code: 'MEMBER_NOT_FOUND', message: 'Member not found' })
          }
          targetRole = target.role
          organizationId = organizationId ?? target.organizationId
        }
      }
      if (!organizationId) return undefined
      const actorRole = await memberRole(pool, session.user.id, organizationId)
      const allowed = assignableRoles(actorRole)
      const wanted = requestedRoles(body.role)
      const touchesOwner = wanted.includes('owner') || requestedRoles(targetRole).includes('owner')
      if (touchesOwner && !allowed.includes('owner')) {
        throw new APIError('FORBIDDEN', { code: 'ONLY_OWNER_MANAGES_OWNERS', message: 'Only an owner can grant, change or remove the owner role' })
      }
    }
    return undefined
  }

  /**
   * Entrée d'audit (S8) d'un appel à l'API de Better Auth, réussi ou refusé. `returned` est la réponse
   * de l'endpoint, ou l'`APIError` du refus.
   */
  async function recordAudit(ctx: HookCtx, returned: unknown) {
    const body = (ctx.body ?? undefined) as Record<string, unknown> | undefined
    // `isAPIError`, pas `instanceof APIError` : les plugins lèvent aussi l'`APIError` de better-call
    // (`ctx.error(...)`, dont le plugin Stripe), classe parente de celle de Better Auth. Avec
    // `instanceof`, ces échecs (ex. refus de Stripe, 400) étaient audités comme des réussites.
    const error = isAPIError(returned) ? returned : null
    const description = describeAuthAction(ctx.path ?? '', body, error ? undefined : returned)
    if (!description) return
    // Consentement : le client n'est cru que d'une demande dont la signature est vérifiée.
    if (ctx.path === '/oauth2/consent') {
      const oauthQuery = text(body?.oauth_query)
      const verified = oauthQuery ? await verifyOAuthQueryParams(oauthQuery, ctx.context.secret).catch(() => false) : false
      description.targetId = verified && oauthQuery ? new URLSearchParams(oauthQuery).get('client_id') : null
    }
    const failed = error !== null || returned === undefined
    const session = await sessionOf(ctx)
    const returnedUser = !failed && returned && typeof returned === 'object' ? (returned as { user?: { id?: string; email?: string } }).user : undefined
    const ip = ctx.headers?.get(CLIENT_IP_HEADER) || ctx.request?.headers.get(CLIENT_IP_HEADER) || null
    const actorId = session?.user.id ?? returnedUser?.id ?? null
    const details: Record<string, string | null> = {
      ...description.details,
      ...(error ? { error: String((error.body as { code?: string } | undefined)?.code ?? error.status) } : {}),
    }
    // Action faite en se faisant passer pour l'utilisateur (plugin admin) : l'administrateur réel.
    const impersonatedBy = text(session?.session.impersonatedBy)
    if (impersonatedBy) details.impersonatedBy = impersonatedBy
    try {
      let organizationId = description.organizationId ?? activeOrganizationOf(session)
      // C5 : un ÉCHEC n'entre dans le journal d'une organisation que si l'acteur en est membre ; sinon
      // il va au journal de l'instance (organisation nulle), l'organisation visée en détail. Une réussite
      // vaut appartenance (ou vient de la quitter : `leave`, retrait de soi-même).
      if (failed && organizationId && (!actorId || !(await memberRole(pool, actorId, organizationId)))) {
        details.requestedOrganizationId = organizationId
        organizationId = null
      }
      await audit.record({
        occurredAt: new Date().toISOString(),
        action: description.action,
        result: failed ? 'failure' : 'success',
        actor: {
          userId: actorId,
          email: session?.user.email ?? returnedUser?.email ?? null,
        },
        organizationId,
        target: { type: description.targetType, id: description.targetId ?? session?.user.id ?? null },
        ip,
        details,
      })
    } catch (error) {
      // L'action a eu lieu : l'échec d'écriture de l'audit doit se voir dans le journal du serveur.
      console.error('[audit] écriture impossible', description.action, error)
    }
  }

  /**
   * Coupe les accès OAuth du compte visé après une action RÉUSSIE de `OAUTH_REVOKING_PATHS`. Un changement
   * de mot de passe ne coupe que si l'utilisateur déconnecte aussi ses autres sessions. Un échec de
   * suppression est journalisé et remonte : l'action a eu lieu, mais l'appelant doit le voir.
   */
  async function revokeOAuthAfter(ctx: HookCtx, returned: unknown) {
    const where = OAUTH_REVOKING_PATHS[ctx.path ?? '']
    if (!where) return
    const body = (ctx.body && typeof ctx.body === 'object' ? ctx.body : {}) as Record<string, unknown>
    const token = text(body.token) ?? text((ctx.query as Record<string, unknown> | undefined)?.token)
    const resetUser = where === 'reset-token' && token ? resetTargets.get(token) : undefined
    if (token) resetTargets.delete(token)
    if (returned === undefined || isAPIError(returned)) return
    let userId: string | null = null
    if (where === 'body.userId') userId = text(body.userId)
    else if (where === 'reset-token') userId = resetUser ?? null
    else if (body.revokeOtherSessions === true) userId = (await sessionOf(ctx))?.user.id ?? null
    if (!userId) return
    try {
      await revokeOAuthTokensOfUser(pool, userId)
    } catch (error) {
      console.error('[auth] accès OAuth non coupés', ctx.path, userId, error)
      throw error
    }
  }

  /** Codes TOTP faux par session ouverte (mémoire du processus, une seule instance : voir `RATE_LIMIT`). */
  const stepUpFailures = new Map<string, number>()

  /**
   * « Mode sudo » : un code TOTP vérifié sur une session OUVERTE (pas l'étape de connexion) la reconfirme
   * (`stepUpAt`, repris par `auth_time`). Seulement pour un compte dont la double authentification est
   * déjà active : à l'activation, Better Auth remplace la session. Au `STEP_UP_MAX_FAILURES`-ième code
   * faux, la session est fermée : il faut se reconnecter.
   */
  async function stepUpAfter(ctx: HookCtx, returned: unknown) {
    if (ctx.path !== '/two-factor/verify-totp' || returned === undefined) return
    const session = await sessionOf(ctx)
    if (!session || (session.user as { twoFactorEnabled?: unknown }).twoFactorEnabled !== true) return
    const id = text(session.session.id)
    const token = text(session.session.token)
    if (!id || !token) return
    if (!isAPIError(returned)) {
      stepUpFailures.delete(id)
      await ctx.context.internalAdapter.updateSession(token, { stepUpAt: new Date() })
      return
    }
    if ((returned.body as { code?: unknown } | undefined)?.code !== 'INVALID_CODE') return
    const failures = (stepUpFailures.get(id) ?? 0) + 1
    if (failures < STEP_UP_MAX_FAILURES) {
      stepUpFailures.set(id, failures)
      return
    }
    stepUpFailures.delete(id)
    await ctx.context.internalAdapter.deleteSession(token)
  }

  return {
    appName: APP_NAME,
    baseURL: config.baseUrl,
    secret: config.secret,
    database: pool,
    trustedOrigins: [config.baseUrl],
    telemetry: { enabled: false },
    rateLimit: { ...RATE_LIMIT },
    // Journal de Better Auth : affiché comme le journal par défaut (avertissements et erreurs), et
    // noté dans la portée de la requête — le webhook Stripe y lit les erreurs que le plugin avale
    // (billing.ts, `onEvent`). `info` est noté (motif d'un événement sans effet) mais pas affiché.
    logger: {
      level: 'info',
      log: (level, message, ...args) => {
        noteAuthLog(level, message)
        if (level === 'error') console.error(`[Better Auth] ${message}`, ...args)
        else if (level === 'warn') console.warn(`[Better Auth] ${message}`, ...args)
      },
    },
    advanced: {
      // L'adresse du client est résolue par le filtre IP (proxys de confiance seulement) : Better Auth
      // ne lit jamais X-Forwarded-For lui-même.
      ipAddress: { ipAddressHeaders: [CLIENT_IP_HEADER] },
      useSecureCookies: config.baseUrl.startsWith('https://'),
    },
    emailAndPassword: {
      enabled: true,
      requireEmailVerification: true,
      minPasswordLength: 12,
      resetPasswordTokenExpiresIn: RESET_TTL_SECONDS,
      revokeSessionsOnPasswordReset: true,
      sendResetPassword: async ({ user, url }, request) => {
        await mailer.send(resetPasswordMail(localeFromHeaders(request?.headers), user.email, user.name, url))
      },
    },
    emailVerification: {
      // Les comptes naissent d'une invitation (adresse déjà prouvée) ou de l'amorçage (adresse vérifiée).
      sendOnSignUp: false,
      sendOnSignIn: true,
      autoSignInAfterVerification: true,
      sendVerificationEmail: async ({ user, url }, request) => {
        await mailer.send(verifyEmailMail(localeFromHeaders(request?.headers), user.email, user.name, url))
      },
    },
    session: {
      // Dernière confirmation de la session par un code TOTP (`stepUpAfter`) ; jamais saisie par le client.
      additionalFields: { stepUpAt: { type: 'date', required: false, input: false } },
    },
    databaseHooks: {
      user: {
        create: {
          // Un compte créé depuis une invitation : l'identifiant de l'invitation, reçu par courriel à
          // cette adresse, vaut vérification de l'adresse (revérifié ici, pas seulement dans `before`).
          before: async (user, ctx) => {
            const invitationId = text((ctx?.body as Record<string, unknown> | undefined)?.invitationId)
            if (ctx?.path === '/sign-up/email' && invitationId && (await isValidSignUpInvitation(pool, invitationId, user.email))) {
              return { data: { ...user, emailVerified: true } }
            }
            return { data: user }
          },
        },
      },
      session: {
        create: {
          // Toute session porte une organisation active dès la connexion (le jeton de la couture en
          // dépend, C1) : la première organisation dont l'utilisateur est membre.
          before: async (session) => {
            const current = (session as { activeOrganizationId?: string | null }).activeOrganizationId
            if (current) return { data: session }
            const organizationId = await firstOrganization(pool, session.userId)
            return { data: { ...session, activeOrganizationId: organizationId } }
          },
        },
      },
    },
    hooks: {
      before: createAuthMiddleware(async (ctx) => {
        try {
          // Corps d'inscription normalisé (client natif) : rendu au fournisseur par le contexte.
          return await guard(ctx)
        } catch (error) {
          // Un refus d'un crochet `before` court-circuite le crochet `after` (Better Auth) : audité ici.
          if (isAPIError(error)) await recordAudit(ctx, error)
          throw error
        }
      }),
      after: createAuthMiddleware(async (ctx) => {
        // Erreur de Stripe relayée par le plugin : code de la console et journal (avant l'audit, qui
        // reprend ce code).
        noteBillingFailure(ctx.path, ctx.context.returned)
        await recordAudit(ctx, ctx.context.returned)
        await revokeOAuthAfter(ctx, ctx.context.returned)
        await stepUpAfter(ctx, ctx.context.returned)
      }),
    },
    plugins: [
      organization({
        ac,
        roles,
        creatorRole: CREATOR_ROLE,
        // Créer une organisation (un client) est un acte d'administration de l'instance.
        // Rôles multiples (« user,admin ») acceptés, comme le fait le plugin `admin`.
        allowUserToCreateOrganization: async (user) => isInstanceAdmin(user as { role?: string | null }),
        invitationExpiresIn: INVITATION_TTL_SECONDS,
        cancelPendingInvitationsOnReInvite: true,
        sendInvitationEmail: async (data, request) => {
          const url = `${config.baseUrl}/invitation/${data.id}`
          await mailer.send(
            invitationMail(localeFromHeaders(request?.headers), data.email, data.inviter.user.name, data.organization.name, data.role, url),
          )
        },
      }),
      admin(),
      twoFactor({ issuer: APP_NAME }),
      jwt({
        jwt: {
          issuer: config.jwtIssuer,
          audience: config.jwtAudience,
          expirationTime: `${API_TOKEN_TTL_SECONDS}s`,
          // Contrat de l'ADR 0002 : `sub` (ajouté par le plugin), `email`, `role` (rôle global du plugin
          // admin), `org_id` (organisation active) et `org_role` (rôle dans cette organisation) ; plus
          // `auth_time` (MCP v2, ajout compatible) : âge de la connexion, exigé par rmm-server pour
          // valider une action d'un agent IA.
          definePayload: async ({ user, session }) => {
            const organizationId = (session as { activeOrganizationId?: string | null }).activeOrganizationId ?? null
            return {
              email: user.email,
              role: (user as { role?: string | null }).role ?? null,
              org_id: organizationId,
              org_role: organizationId ? await memberRole(pool, user.id, organizationId) : null,
              auth_time: sessionAuthTime(session as { createdAt?: unknown; stepUpAt?: unknown }),
            }
          },
        },
      }),
      // Serveur d'autorisation du MCP (spec MCP §4.1). La ressource est déclarée (table `oauthResource`,
      // réécrite à chaque démarrage depuis la configuration) : sans elle, le fournisseur émettrait un jeton
      // opaque, que rmm-server refuse. Une seule ressource : le lien client → ressource n'apporte rien
      // (`enforcePerClientResources: false`, figé par tests/integration/mcp-oauth.spec.ts).
      oauthProvider({
        loginPage: '/login',
        consentPage: '/consent',
        scopes: [...MCP_OAUTH_SCOPES],
        grantTypes: ['authorization_code', 'refresh_token'],
        resources: [{ identifier: mcpResource, name: `${APP_NAME} MCP`, accessTokenTtl: MCP_ACCESS_TOKEN_TTL_SECONDS }],
        resourceSeedMode: 'overwrite',
        clientRegistrationDefaultResources: [mcpResource],
        enforcePerClientResources: false,
        allowDynamicClientRegistration: true,
        allowUnauthenticatedClientRegistration: true,
        accessTokenExpiresIn: MCP_ACCESS_TOKEN_TTL_SECONDS,
        refreshTokenExpiresIn: MCP_REFRESH_TOKEN_TTL_SECONDS,
        rateLimit: { ...MCP_RATE_LIMITS },
        // Contrat avec rmm-server : `email`, `role` (rôle global du plugin admin) et `orgs`, les
        // organisations de la personne dont l'accès des agents IA est activé, relues à chaque émission
        // (rafraîchissement compris). rmm-server revérifie l'accès en base à chaque appel d'outil.
        customAccessTokenClaims: async ({ user }) => {
          if (!user) return { orgs: [] }
          // Compte banni : aucun jeton, ni à l'échange du code ni au rafraîchissement (le fournisseur ne
          // regarde pas `banned`). Erreur OAuth `invalid_grant` : le client doit refaire l'autorisation.
          if (isBanned(user as { banned?: unknown; banExpires?: unknown })) throw new APIError('BAD_REQUEST', { error: 'invalid_grant', error_description: 'user is banned' })
          const orgs = await aiAccess.enabledOrganizations(user.id)
          return {
            email: user.email,
            role: (user as { role?: string | null }).role ?? null,
            orgs: orgs.map((o) => ({ id: o.id, role: o.role })),
          }
        },
      }),
      ...billing,
    ],
  } satisfies BetterAuthOptions
}

export function createAuth(deps: AuthDeps) {
  const auth = betterAuth(buildAuthOptions(deps))
  // Chaque requête HTTP dans sa portée : ce que Better Auth journalise pendant un webhook Stripe est
  // rattaché à CETTE livraison (billing.ts, `runInWebhookScope`).
  const handler = auth.handler
  auth.handler = (request: Request) => runInWebhookScope(() => handler(request))
  return auth
}

export type Auth = ReturnType<typeof createAuth>
