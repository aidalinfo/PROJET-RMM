// Actions d'administration sur un membre de l'organisation active (issue #315, ADR 0038) : désactiver ou
// réactiver son appartenance, exiger la double authentification ou la réinitialiser, exiger un nouveau
// mot de passe ou envoyer un lien de réinitialisation, déconnecter ses sessions. Le changement de rôle et
// le retrait restent les endpoints de Better Auth (`/organization/update-member-role`, `remove-member`).
//
// Règles (décision pure `decideMemberAction`, testée seule) :
// - réservé aux rôles qui gèrent les membres (`member:update` : propriétaire, administrateur), membres
//   actifs de l'organisation active ;
// - jamais sur soi-même ; seul un propriétaire agit sur un propriétaire ; jamais désactiver le dernier
//   propriétaire actif ;
// - cloisonnement (CDC §7.5) : la désactivation porte sur l'APPARTENANCE (`member.disabledAt`), pas sur le
//   compte. Les actions qui affaiblissent ou coupent le COMPTE entier (réinitialiser la 2FA, déconnecter
//   toutes les sessions) sont refusées si la personne est aussi membre d'une autre organisation, ou
//   administratrice de l'instance : l'administrateur de A n'agit pas sur l'accès de la personne à B.
//   Exiger la 2FA ou un nouveau mot de passe, ou envoyer un lien, ne fait que renforcer le compte ;
// - actions sensibles (désactiver, réactiver, réinitialiser la 2FA, exiger un nouveau mot de passe) :
//   preuve d'identité de moins de 15 minutes (`sessionAuthTime` : connexion, ou code TOTP sur la session
//   ouverte), `REAUTH_REQUIRED` sinon (issue #68) ;
// - la cible est un `memberId` résolu DANS l'organisation de la session (C1), jamais un identifiant de
//   compte venu de la requête ; les règles se vérifient sous verrou (`for update`) dans la transaction qui
//   applique l'action ;
// - liens de réinitialisation : `RESET_LINK_LIMIT` par administrateur et par personne visée (toutes
//   organisations confondues), 429 au-delà ;
// - chaque action est auditée (S8), refus compris ; la personne visée est prévenue par courriel, lien
//   construit sur l'URL de base de l'installation.

import { createError, defineEventHandler, getRequestHeaders, getRouterParam, setResponseHeader, type H3Event } from 'h3'
import type { Pool, PoolClient } from 'pg'

import { can, hasRole, isInstanceAdmin } from '../../shared/access'
import type { AuditResult, AuditSink } from './audit'
import { MEMBER_ADMIN_REAUTH_SECONDS, sessionAuthTime, type Auth, sendPasswordResetLink } from './auth'
import { CLIENT_IP_HEADER } from './ip-filter-handler'
import { accountNoticeMail, localeFromHeaders, type AccountNoticeKind } from './mail-templates'
import type { Mailer } from './mailer'
import { revokeOAuthTokensOfUser } from './mcp-tokens'
import { CONSOLE_JSON_MAX_BODY_BYTES, readJsonBodyWithin } from './body-limit'
import { createRateLimiter } from './rate-limit'

export const MEMBER_ACTIONS = ['disable', 'enable', 'require-two-factor', 'reset-two-factor', 'require-password-change', 'send-password-reset', 'revoke-sessions'] as const
export type MemberAction = (typeof MEMBER_ACTIONS)[number]

export function isMemberAction(value: unknown): value is MemberAction {
  return typeof value === 'string' && (MEMBER_ACTIONS as readonly string[]).includes(value)
}


/** Actions qui exigent une preuve d'identité récente de l'administrateur (issue #68). */
export const STEP_UP_ACTIONS: ReadonlySet<MemberAction> = new Set(['disable', 'enable', 'reset-two-factor', 'require-password-change'])

/** Actions qui affaiblissent ou coupent le compte ENTIER : refusées sur un compte partagé avec une autre organisation. */
export const ACCOUNT_WIDE_ACTIONS: ReadonlySet<MemberAction> = new Set(['reset-two-factor', 'revoke-sessions'])

/** Liens de réinitialisation envoyés : au plus `max` par fenêtre, par administrateur ET par personne visée, toutes organisations confondues. */
export const RESET_LINK_LIMIT = { max: 3, windowMs: 10 * 60 * 1000 } as const

/** Action d'audit de chaque action (famille `member`, libellés `audit.actions.member.*`). */
export const MEMBER_ACTION_AUDIT: Record<MemberAction, string> = {
  disable: 'member.disable',
  enable: 'member.enable',
  'require-two-factor': 'member.two_factor.require',
  'reset-two-factor': 'member.two_factor.reset',
  'require-password-change': 'member.password.require_change',
  'send-password-reset': 'member.password.send_reset',
  'revoke-sessions': 'member.sessions.revoke',
}

/** Courriel de notification de chaque action ; le lien de réinitialisation est le courriel de Better Auth. */
const NOTICE: Partial<Record<MemberAction, AccountNoticeKind>> = {
  disable: 'disabled',
  enable: 'enabled',
  'require-two-factor': 'twoFactorRequired',
  'reset-two-factor': 'twoFactorReset',
  'require-password-change': 'passwordChangeRequired',
}

export interface MemberActionTarget {
  userId: string
  role: string
  disabled: boolean
  twoFactorEnabled: boolean
  /** Autres organisations dont la personne est membre. */
  otherOrganizations: number
  /** Administratrice de l'instance (rôle global `admin`). */
  instanceAdmin: boolean
}

export interface MemberActionContext {
  action: MemberAction
  actorUserId: string
  /** Rôle de l'acteur dans l'organisation active, `null` s'il n'en est pas membre. */
  actorRole: string | null
  actorDisabled: boolean
  /** Membre visé, `null` s'il n'est pas membre de l'organisation active. */
  target: MemberActionTarget | null
  /** Propriétaires non désactivés de l'organisation. */
  activeOwners: number
  /** Dernière preuve d'identité de la session de l'acteur (secondes UNIX), `sessionAuthTime`. */
  authTime: number | null
  nowSeconds: number
}

export type MemberActionDecision = { ok: true } | { ok: false; status: 401 | 403 | 404 | 409; code: string }

const refuse = (status: 401 | 403 | 404 | 409, code: string): MemberActionDecision => ({ ok: false, status, code })

/** Décision, sans effet : la route l'applique sous verrou. L'ordre des contrôles fixe le code rendu. */
export function decideMemberAction(c: MemberActionContext): MemberActionDecision {
  if (!c.actorRole || c.actorDisabled || !can(c.actorRole, 'member', 'update')) return refuse(403, 'FORBIDDEN')
  const target = c.target
  if (!target) return refuse(404, 'MEMBER_NOT_FOUND')
  if (target.userId === c.actorUserId) return refuse(403, 'CANNOT_ACT_ON_SELF')
  const targetIsOwner = hasRole(target.role, 'owner')
  if (targetIsOwner && !hasRole(c.actorRole, 'owner')) return refuse(403, 'ONLY_OWNER_MANAGES_OWNERS')
  // Cloisonnement avant l'état du compte : rien n'est dit de la 2FA d'un compte géré ailleurs.
  if (ACCOUNT_WIDE_ACTIONS.has(c.action) && (target.otherOrganizations > 0 || target.instanceAdmin)) return refuse(409, 'ACCOUNT_MANAGED_ELSEWHERE')
  if (c.action === 'disable') {
    if (target.disabled) return refuse(409, 'MEMBER_ALREADY_DISABLED')
    if (targetIsOwner && c.activeOwners <= 1) return refuse(409, 'LAST_OWNER')
  }
  if (c.action === 'enable' && !target.disabled) return refuse(409, 'MEMBER_NOT_DISABLED')
  if (c.action === 'reset-two-factor' && !target.twoFactorEnabled) return refuse(409, 'TWO_FACTOR_NOT_ENABLED')
  if (STEP_UP_ACTIONS.has(c.action) && (c.authTime === null || c.nowSeconds - c.authTime > MEMBER_ADMIN_REAUTH_SECONDS)) {
    return refuse(403, 'REAUTH_REQUIRED')
  }
  return { ok: true }
}

export interface MemberActionDeps {
  auth: () => Auth
  pool: () => Pool
  audit: () => AuditSink
  mailer: () => Mailer
  /** URL de base de l'installation (`BETTER_AUTH_URL`), sans barre finale : base des liens des courriels. */
  baseUrl: () => string
}

const MEMBER_ID = /^[A-Za-z0-9_-]{1,128}$/

interface MemberRowLocked {
  id: string
  userId: string
  role: string
  disabledAt: Date | null
}

interface TargetAccount {
  email: string
  name: string
  role: string | null
  twoFactorEnabled: boolean | null
  others: number
}

function fail(status: number, code: string) {
  return createError({ statusCode: status, statusMessage: status === 403 ? 'Forbidden' : status === 404 ? 'Not Found' : status === 401 ? 'Unauthorized' : status === 429 ? 'Too Many Requests' : 'Conflict', data: { code } })
}

/**
 * Toutes les sessions, tous les appareils de confiance (« ne plus demander le code sur cet appareil » : ligne
 * de `verification` du plugin twoFactor, 30 jours) et tous les accès OAuth (MCP) du compte.
 */
async function cutAccount(client: PoolClient, userId: string): Promise<void> {
  await client.query(`delete from "session" where "userId" = $1`, [userId])
  await client.query(`delete from "verification" where "identifier" like 'trust-device-%' and "value" = $1`, [userId])
  await revokeOAuthTokensOfUser(client, userId)
}

/** Effets en base de l'action, dans la transaction qui a vérifié les règles. */
async function applyAction(client: PoolClient, action: MemberAction, organizationId: string, member: MemberRowLocked, account: TargetAccount): Promise<void> {
  // Compte de cette seule organisation, et pas administrateur de l'instance : la désactivation coupe tout.
  const accountOfThisOrganization = account.others === 0 && !isInstanceAdmin({ role: account.role })
  switch (action) {
    case 'disable':
      await client.query(`update "member" set "disabledAt" = now() where "id" = $1`, [member.id])
      if (accountOfThisOrganization) await cutAccount(client, member.userId)
      // Compte partagé : seules ses sessions ouvertes sur cette organisation tombent ; la garde refuse de la
      // rendre active à nouveau et le jeton de la couture n'y porte plus de rôle.
      else await client.query(`delete from "session" where "userId" = $1 and "activeOrganizationId" = $2`, [member.userId, organizationId])
      return
    case 'enable':
      await client.query(`update "member" set "disabledAt" = null where "id" = $1`, [member.id])
      return
    case 'require-two-factor':
      await client.query(`update "user" set "twoFactorRequired" = true where "id" = $1`, [member.userId])
      return
    case 'reset-two-factor':
      // Facteur perdu : le secret et les codes de secours disparaissent, la personne doit en enrôler un
      // nouveau à sa prochaine connexion ; ses sessions (peut-être celles d'un voleur) tombent.
      await client.query(`delete from "twoFactor" where "userId" = $1`, [member.userId])
      await client.query(`update "user" set "twoFactorEnabled" = false, "twoFactorRequired" = true where "id" = $1`, [member.userId])
      await cutAccount(client, member.userId)
      return
    case 'require-password-change':
      await client.query(`update "user" set "passwordChangeRequired" = true where "id" = $1`, [member.userId])
      return
    case 'revoke-sessions':
      await cutAccount(client, member.userId)
      return
    case 'send-password-reset':
      // Rien en base ici : le jeton naît de `requestPasswordReset`, après la transaction.
      return
  }
}

function headersOf(event: H3Event): Headers {
  return new Headers(getRequestHeaders(event) as Record<string, string>)
}

/** POST /api/console/members/:memberId/actions, corps `{ action }` : une action sur un membre de l'organisation active. */
export function createMemberActionHandler(deps: MemberActionDeps) {
  // En mémoire du processus, comme les autres limites de la console (une seule instance, rate-limit.ts).
  const resetsByActor = createRateLimiter(RESET_LINK_LIMIT.max, RESET_LINK_LIMIT.windowMs)
  const resetsByTarget = createRateLimiter(RESET_LINK_LIMIT.max, RESET_LINK_LIMIT.windowMs)
  /** Compte un envoi dans les deux fenêtres ; rend les secondes à attendre si l'une est pleine, sans rien compter. */
  const resetLinkWait = (actorUserId: string, targetUserId: string): number | null => {
    const at = Date.now()
    const actorWait = resetsByActor.hit(actorUserId, at)
    if (actorWait !== null) return actorWait
    const targetWait = resetsByTarget.hit(targetUserId, at)
    if (targetWait !== null) resetsByActor.release(actorUserId, at)
    return targetWait
  }
  return defineEventHandler(async (event) => {
    const headers = headersOf(event)
    const session = await deps.auth().api.getSession({ headers })
    if (!session) throw fail(401, 'UNAUTHORIZED')
    const organizationId = (session.session as { activeOrganizationId?: string | null }).activeOrganizationId
    if (!organizationId) throw fail(409, 'NO_ACTIVE_ORGANIZATION')
    const body = (await readJsonBodyWithin(event, CONSOLE_JSON_MAX_BODY_BYTES)) as { action?: unknown } | null
    const action = body?.action
    if (!isMemberAction(action)) throw createError({ statusCode: 400, statusMessage: 'Bad Request', data: { code: 'INVALID_ACTION' } })
    const rawMemberId = getRouterParam(event, 'memberId') ?? ''
    const memberId = MEMBER_ID.test(rawMemberId) ? rawMemberId : null
    const impersonated = (session.session as { impersonatedBy?: unknown }).impersonatedBy
    const impersonatedBy = typeof impersonated === 'string' && impersonated ? impersonated : null

    const audit = async (result: AuditResult, organization: string | null, details: Record<string, string | null>) => {
      await deps.audit().record({
        occurredAt: new Date().toISOString(),
        action: MEMBER_ACTION_AUDIT[action],
        result,
        actor: { userId: session.user.id, email: session.user.email },
        organizationId: organization,
        target: { type: 'member', id: memberId },
        ip: getRequestHeaders(event)[CLIENT_IP_HEADER] || null,
        details: { ...details, ...(impersonatedBy ? { impersonatedBy } : {}) },
      })
    }

    const client = await deps.pool().connect()
    let member: MemberRowLocked | undefined
    let account: TargetAccount | undefined
    let organizationName = ''
    try {
      await client.query('begin')
      // Verrou sur les membres de l'organisation : deux administrateurs ne désactivent pas en même temps
      // les deux derniers propriétaires.
      const members = (
        await client.query<MemberRowLocked>(
          `select "id", "userId", "role", "disabledAt" from "member" where "organizationId" = $1 order by "id" for update`,
          [organizationId],
        )
      ).rows
      const actor = members.find((m) => m.userId === session.user.id)
      member = memberId ? members.find((m) => m.id === memberId) : undefined
      if (member) {
        account = (
          await client.query<TargetAccount>(
            `select u."email", u."name", u."role", u."twoFactorEnabled",
                    (select count(*)::int from "member" x where x."userId" = u."id" and x."organizationId" <> $2) as "others"
               from "user" u where u."id" = $1`,
            [member.userId, organizationId],
          )
        ).rows[0]
      }
      organizationName = (await client.query<{ name: string }>(`select "name" from "organization" where "id" = $1`, [organizationId])).rows[0]?.name ?? ''
      const decision = decideMemberAction({
        action,
        actorUserId: session.user.id,
        actorRole: actor?.role ?? null,
        actorDisabled: actor?.disabledAt != null,
        target:
          member && account
            ? {
                userId: member.userId,
                role: member.role,
                disabled: member.disabledAt != null,
                twoFactorEnabled: account.twoFactorEnabled === true,
                otherOrganizations: account.others,
                instanceAdmin: isInstanceAdmin({ role: account.role }),
              }
            : null,
        activeOwners: members.filter((m) => hasRole(m.role, 'owner') && m.disabledAt == null).length,
        authTime: sessionAuthTime(session.session as { createdAt?: unknown; stepUpAt?: unknown }),
        nowSeconds: Math.floor(Date.now() / 1000),
      })
      if (!decision.ok) {
        await client.query('rollback')
        // Refus au journal de l'organisation si l'acteur en est membre, sinon à celui de l'instance (C5).
        try {
          await audit(decision.status === 403 || decision.status === 401 ? 'denied' : 'failure', actor ? organizationId : null, { error: decision.code })
        } catch (error) {
          console.error('[audit] écriture impossible', MEMBER_ACTION_AUDIT[action], error)
        }
        throw fail(decision.status, decision.code)
      }
      const wait = action === 'send-password-reset' ? resetLinkWait(session.user.id, (member as MemberRowLocked).userId) : null
      if (wait !== null) {
        await client.query('rollback')
        try {
          await audit('failure', organizationId, { error: 'RESET_LINK_RATE_LIMITED' })
        } catch (error) {
          console.error('[audit] écriture impossible', MEMBER_ACTION_AUDIT[action], error)
        }
        setResponseHeader(event, 'retry-after', wait)
        throw fail(429, 'RESET_LINK_RATE_LIMITED')
      }
      await applyAction(client, action, organizationId, member as MemberRowLocked, account as TargetAccount)
      await client.query('commit')
    } catch (error) {
      await client.query('rollback').catch((rollbackError: unknown) => console.error('[member-admin] annulation impossible', rollbackError))
      throw error
    } finally {
      client.release()
    }

    const target = { member: member as MemberRowLocked, account: account as TargetAccount }
    // `null` : aucun courriel n'est prévu pour cette action ; `false` : l'envoi a échoué.
    let notified: boolean | null = null
    if (action === 'send-password-reset') {
      // Le lien et sa durée (30 min) sont ceux de « Mot de passe oublié » : jeton à usage unique de Better
      // Auth, construit sur son `baseURL` (l'URL de base de l'installation). L'administrateur ne voit
      // jamais le lien. Better Auth avale l'échec d'envoi : `sendPasswordResetLink` rend le vrai résultat.
      notified = false
      try {
        notified = await sendPasswordResetLink(deps.auth(), target.account.email, headers)
      } catch (error) {
        console.error('[member-admin] lien de réinitialisation non envoyé', target.member.id, error)
      }
    } else {
      const kind = NOTICE[action]
      if (kind) {
        notified = false
        // Langue : celle de la console de l'administrateur (même organisation) ; la langue de la personne
        // visée n'est pas connue du serveur.
        try {
          await deps.mailer().send(accountNoticeMail(localeFromHeaders(headers), kind, target.account.email, target.account.name, organizationName, session.user.name, `${deps.baseUrl()}/login`))
          notified = true
        } catch (error) {
          // L'action a eu lieu : la personne n'est simplement pas prévenue ; dit au journal et à l'appelant.
          console.error('[member-admin] notification non envoyée', action, target.member.id, error)
        }
      }
    }

    try {
      await audit(action === 'send-password-reset' && !notified ? 'failure' : 'success', organizationId, {
        userId: target.member.userId,
        email: target.account.email,
        notified: notified === null ? null : String(notified),
        ...(action === 'send-password-reset' && !notified ? { error: 'RESET_LINK_NOT_SENT' } : {}),
      })
    } catch (error) {
      console.error('[audit] écriture impossible', MEMBER_ACTION_AUDIT[action], error)
      throw createError({ statusCode: 500, statusMessage: 'Audit write failed', data: { code: 'AUDIT_WRITE_FAILED' } })
    }
    if (action === 'send-password-reset' && !notified) throw createError({ statusCode: 502, statusMessage: 'Bad Gateway', data: { code: 'RESET_LINK_NOT_SENT' } })
    return { ok: true, notified }
  })
}
