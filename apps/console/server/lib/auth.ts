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
// - Pas d'inscription libre : un compte se crée par invitation à une organisation (ou par l'amorçage).
// - Toute action sensible produit une entrée d'audit (S8), réussite comme échec.

import { betterAuth, type BetterAuthOptions } from 'better-auth'
import { APIError, createAuthMiddleware, getSessionFromCtx } from 'better-auth/api'
import { admin, jwt, organization, twoFactor } from 'better-auth/plugins'
import type { Pool } from 'pg'

import { ac, assignableRoles, CREATOR_ROLE, roles } from '../../shared/access'
import { describeAuthAction, type AuditSink } from './audit'
import { billingPlugins, billingSchemaPlugin, type BillingRuntime } from './billing'
import type { ConsoleConfig } from './config'
import { CLIENT_IP_HEADER } from './ip-filter-handler'
import { invitationMail, localeFromHeaders, resetPasswordMail, verifyEmailMail } from './mail-templates'
import type { Mailer } from './mailer'

export const APP_NAME = 'RMM'
/** Durée de validité d'une invitation : 7 jours. */
export const INVITATION_TTL_SECONDS = 7 * 24 * 3600
/** Durée de validité d'un lien de réinitialisation : 30 minutes (texte de la maquette). */
export const RESET_TTL_SECONDS = 30 * 60

export interface AuthDeps {
  config: Pick<ConsoleConfig, 'baseUrl' | 'secret' | 'jwtIssuer' | 'jwtAudience' | 'production'>
  pool: Pool
  mailer: Mailer
  audit: AuditSink
  /** Facturation SaaS : absente (auto-hébergement) = aucune route ni écran de facturation. */
  billing?: BillingRuntime | null
}

/** Invitation en attente et non expirée pour cette adresse ? */
export async function hasPendingInvitation(pool: Pool, email: string): Promise<boolean> {
  const res = await pool.query(
    `select 1 from "invitation" where lower("email") = lower($1) and "status" = 'pending' and "expiresAt" > now() limit 1`,
    [email],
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

async function firstOrganization(pool: Pool, userId: string): Promise<string | null> {
  const res = await pool.query<{ organizationId: string }>(
    `select "organizationId" from "member" where "userId" = $1 order by "createdAt" asc limit 1`,
    [userId],
  )
  return res.rows[0]?.organizationId ?? null
}

function requestedRoles(role: unknown): string[] {
  if (Array.isArray(role)) return role.filter((r): r is string => typeof r === 'string')
  if (typeof role === 'string') return role.split(',').map((r) => r.trim())
  return []
}

export function buildAuthOptions(deps: AuthDeps) {
  const { config, pool, mailer, audit } = deps
  // Le schéma de la facturation existe toujours (migration stable) ; ses routes, seulement si configurée.
  const billing = deps.billing ? billingPlugins({ billing: deps.billing, pool, audit }) : [billingSchemaPlugin()]

  return {
    appName: APP_NAME,
    baseURL: config.baseUrl,
    secret: config.secret,
    database: pool,
    trustedOrigins: [config.baseUrl],
    telemetry: { enabled: false },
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
    databaseHooks: {
      user: {
        create: {
          // Un compte créé depuis une invitation : le lien de l'invitation, reçu à cette adresse, vaut
          // vérification de l'adresse.
          before: async (user, ctx) => {
            if (ctx?.path === '/sign-up/email' && (await hasPendingInvitation(pool, user.email))) {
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
        // Pas d'inscription libre : seulement avec une invitation en attente pour cette adresse.
        if (ctx.path === '/sign-up/email') {
          const email = typeof ctx.body?.email === 'string' ? ctx.body.email : ''
          if (!email || !(await hasPendingInvitation(pool, email))) {
            throw new APIError('FORBIDDEN', { code: 'SIGN_UP_REQUIRES_INVITATION', message: 'Sign-up requires a pending invitation' })
          }
          return
        }
        // Seul un propriétaire nomme un propriétaire, et seul un propriétaire modifie ou retire un
        // propriétaire (Better Auth laisse un administrateur attribuer n'importe quel rôle).
        if (ctx.path === '/organization/invite-member' || ctx.path === '/organization/update-member-role' || ctx.path === '/organization/remove-member') {
          const session = await getSessionFromCtx(ctx)
          if (!session) return
          const body = (ctx.body ?? {}) as Record<string, unknown>
          let organizationId = typeof body.organizationId === 'string' ? body.organizationId : (session.session as { activeOrganizationId?: string | null }).activeOrganizationId ?? null
          let targetRole: string | null = null
          if (ctx.path !== '/organization/invite-member') {
            const ref = typeof body.memberId === 'string' ? body.memberId : typeof body.memberIdOrEmail === 'string' ? body.memberIdOrEmail : null
            const target = ref && !ref.includes('@') ? await memberById(pool, ref) : null
            if (target) {
              targetRole = target.role
              organizationId = organizationId ?? target.organizationId
            }
          }
          if (!organizationId) return
          const actorRole = await memberRole(pool, session.user.id, organizationId)
          const allowed = assignableRoles(actorRole)
          const wanted = requestedRoles(body.role)
          const touchesOwner = wanted.includes('owner') || requestedRoles(targetRole).includes('owner')
          if (touchesOwner && !allowed.includes('owner')) {
            throw new APIError('FORBIDDEN', { code: 'ONLY_OWNER_MANAGES_OWNERS', message: 'Only an owner can grant, change or remove the owner role' })
          }
        }
      }),
      after: createAuthMiddleware(async (ctx) => {
        const body = (ctx.body ?? undefined) as Record<string, unknown> | undefined
        const returned = ctx.context.returned
        const description = describeAuthAction(ctx.path, body, returned instanceof APIError ? undefined : returned)
        if (!description) return
        const failed = returned instanceof APIError || returned === undefined
        let session = ctx.context.session ?? null
        if (!session) {
          try {
            session = await getSessionFromCtx(ctx)
          } catch {
            session = null
          }
        }
        const returnedUser = !failed && returned && typeof returned === 'object' ? (returned as { user?: { id?: string; email?: string } }).user : undefined
        const ip = ctx.headers?.get(CLIENT_IP_HEADER) || ctx.request?.headers.get(CLIENT_IP_HEADER) || null
        try {
          await audit.record({
            occurredAt: new Date().toISOString(),
            action: description.action,
            result: failed ? 'failure' : 'success',
            actor: {
              userId: session?.user.id ?? returnedUser?.id ?? null,
              email: session?.user.email ?? returnedUser?.email ?? null,
            },
            organizationId: description.organizationId ?? (session?.session as { activeOrganizationId?: string | null } | undefined)?.activeOrganizationId ?? null,
            target: { type: description.targetType, id: description.targetId ?? session?.user.id ?? null },
            ip,
            details: {
              ...description.details,
              ...(returned instanceof APIError ? { error: String((returned.body as { code?: string } | undefined)?.code ?? returned.status) } : {}),
            },
          })
        } catch (error) {
          // L'action a eu lieu : l'échec d'écriture de l'audit doit se voir dans le journal du serveur.
          console.error('[audit] écriture impossible', description.action, error)
        }
      }),
    },
    plugins: [
      organization({
        ac,
        roles,
        creatorRole: CREATOR_ROLE,
        // Créer une organisation (un client) est un acte d'administration de l'instance.
        allowUserToCreateOrganization: async (user) => (user as { role?: string | null }).role === 'admin',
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
          expirationTime: '15m',
          // Contrat de l'ADR 0002 : `sub` (ajouté par le plugin), `email`, `role` (rôle global du plugin
          // admin), `org_id` (organisation active) et `org_role` (rôle dans cette organisation).
          definePayload: async ({ user, session }) => {
            const organizationId = (session as { activeOrganizationId?: string | null }).activeOrganizationId ?? null
            return {
              email: user.email,
              role: (user as { role?: string | null }).role ?? null,
              org_id: organizationId,
              org_role: organizationId ? await memberRole(pool, user.id, organizationId) : null,
            }
          },
        },
      }),
      ...billing,
    ],
  } satisfies BetterAuthOptions
}

export function createAuth(deps: AuthDeps) {
  return betterAuth(buildAuthOptions(deps))
}

export type Auth = ReturnType<typeof createAuth>
