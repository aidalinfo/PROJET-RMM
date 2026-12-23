// Inscription libre (ADR 0035, lot L3). Module sans dépendance à Nuxt, branché par `handlers.ts`,
// `server/utils/auth.ts` et le module d'entretien (server/plugins/signup.ts). Trois étapes :
//
// 1. `request` : une adresse et une preuve de travail. Aucun compte n'est créé ni lu avant la réponse ; ce qui
//    dépend de l'adresse (lien, ou « vous avez déjà un compte ») part en arrière-plan ;
// 2. `complete` : la personne qui a reçu le lien choisit son nom et son mot de passe. Le compte naît là, son
//    adresse vérifiée : il n'existe jamais de compte d'inscription non vérifié ;
// 3. `createOrganization` : connectée, elle nomme son organisation et donne ses accords.
//
// Deux rôles PostgreSQL sans transaction commune (ADR 0031) : la ligne `rmm.organization_billing` est écrite
// AVANT l'organisation, avec un identifiant dérivé du compte. Un échec entre les deux laisse une ligne sans
// effet, reprise par la tentative suivante ou retirée par l'entretien ; jamais une organisation en
// libre-service sans ligne.
//
// L'état de facturation n'autorise ni ne refuse aucune action d'une organisation : il est écrit ici, et compté
// pour fermer les NOUVELLES inscriptions au-delà du plafond de l'instance.
import { createHash, randomBytes, randomUUID } from 'node:crypto'

import type { Pool, PoolClient } from 'pg'

import { CREATOR_ROLE } from '../../../shared/access'
import { COUNTRY_CODES } from '../../../shared/foreign-company'
import { isSelfServiceOrganization, LEGAL_DOCUMENTS, ORGANIZATION_NAME_MAX, PERSON_NAME_MAX, SELF_SERVICE_ORIGIN, SIGNUP_CONSENTS, SIGNUP_LINK_HOURS, signupLinkPath } from '../../../shared/signup'
import type { AuditSink } from '../audit'
import { signupExistingMail, signupMail, type MailLocale } from '../mail-templates'
import type { Mailer } from '../mailer'
import { organizationSlug } from '../organization-slug'
import { clientRateKey } from '../rate-limit'
import type { SignupConfig } from './config'
import { sendPublicMail, type PublicMailGate } from './mail-limit'
import { LEGAL_ACCEPTANCE_TABLE, SIGNUP_LEDGER_TABLE, SIGNUP_PENDING_TABLE } from './schema'

export type SignupErrorCode =
  | 'SIGN_UP_INVALID'
  | 'SIGN_UP_CONSENT_REQUIRED'
  | 'SIGN_UP_EMAIL_REFUSED'
  | 'SIGN_UP_CAPTCHA_FAILED'
  | 'SIGN_UP_TOO_MANY'
  | 'SIGN_UP_FULL'
  | 'SIGN_UP_UNAVAILABLE'
  | 'SIGN_UP_LINK_INVALID'
  | 'SIGN_UP_ACCOUNT_EXISTS'
  | 'SIGN_UP_NOT_ELIGIBLE'

export class SignupError extends Error {
  override name = 'SignupError'
  constructor(readonly code: SignupErrorCode, message: string, readonly field?: string) {
    super(message)
  }
}

export interface NewsletterContact {
  email: string
  organizationName: string
}

/** Inscription ouverte : sa configuration et ses effets. */
export interface SignupRuntime {
  config: SignupConfig
  /** Vérifie et consomme une solution ALTCHA. */
  verifyAltcha: (payload: unknown) => boolean
  /** Inscrit aux nouvelles une personne qui l'a demandé ; absent : case non proposée. */
  subscribeNewsletter?: (contact: NewsletterContact) => Promise<void>
}

export interface SignupDeps {
  /** Schéma `auth` (rôle `rmm`). */
  pool: Pool
  /** Schéma `rmm` (rôle `rmm_console_data`). */
  dataPool: Pool
  audit: AuditSink
}

export interface SignupServiceDeps extends SignupDeps {
  runtime: SignupRuntime
  mailer: Mailer
  publicMail: PublicMailGate
  /** URL de base de la console (`BETTER_AUTH_URL`) : seule source des liens envoyés. */
  baseUrl: string
  /** Hachage des mots de passe de Better Auth. */
  hashPassword: (password: string) => Promise<string>
}

export interface SignupContext {
  locale: MailLocale
  ip: string | null
}

export interface SignupActor extends SignupContext {
  userId: string
  email: string
}

/** Acteur des lignes de facturation posées par l'inscription. */
export const SIGNUP_ACTOR = 'system:signup'

const DAY = `now() - interval '24 hours'`
/** Place d'essai gardée à une demande dont l'organisation n'existe pas encore. */
const HOLD = `now() - interval '1 hour'`
/** Verrou consultatif des plafonds : comptage et écriture se font une demande à la fois. */
const CAPACITY_LOCK_KEY = 0x524d5355 // « RMSU »
/** Bornes de Better Auth (auth.ts). */
const PASSWORD_MIN = 12
const PASSWORD_MAX = 128
const PERSON_NAME = /^[\p{L}\p{M}'’ .-]+$/u
const EMAIL = /^[^\s@<>"',;()[\]\\]{1,64}@([^\s@<>"',;()[\]\\]+\.[^\s@<>"',;()[\]\\]{2,})$/
const CONTROL = /\p{Cc}/u
const TOKEN = /^[A-Za-z0-9_-]{43}$/

const newId = () => randomBytes(16).toString('hex')
const hashToken = (token: string) => createHash('sha256').update(token).digest('hex')

/** Identifiant de l'organisation d'un compte, dérivé de celui du compte : le même à chaque tentative. */
export function reservedOrganizationId(userId: string): string {
  return createHash('sha256').update(`signup-organization:${userId}`).digest('hex').slice(0, 32)
}

function field(body: Record<string, unknown>, key: string, max: number): string {
  const value = typeof body[key] === 'string' ? (body[key] as string).trim() : ''
  if (!value || value.length > max || CONTROL.test(value)) throw new SignupError('SIGN_UP_INVALID', `Invalid field: ${key}`, key)
  return value
}

/** Étape 1 : l'adresse, en minuscules. */
export function parseSignupEmail(body: Record<string, unknown>, config: SignupConfig): string {
  const email = field(body, 'email', 254).toLowerCase()
  const domain = EMAIL.exec(email)?.[1]
  if (!domain) throw new SignupError('SIGN_UP_INVALID', 'Invalid field: email', 'email')
  if (config.blockedDomains.some((d) => domain === d || domain.endsWith(`.${d}`))) {
    throw new SignupError('SIGN_UP_EMAIL_REFUSED', 'This email domain is not accepted', 'email')
  }
  return email
}

/** Étape 2 : le nom et le mot de passe de la personne. */
export function parseSignupAccount(body: Record<string, unknown>): { name: string; password: string } {
  const name = field(body, 'name', PERSON_NAME_MAX)
  if (!PERSON_NAME.test(name)) throw new SignupError('SIGN_UP_INVALID', 'Invalid field: name', 'name')
  const password = body.password
  if (typeof password !== 'string' || password.length < PASSWORD_MIN || password.length > PASSWORD_MAX) throw new SignupError('SIGN_UP_INVALID', 'Invalid field: password', 'password')
  return { name, password }
}

/** Étape 3 : l'organisation et les accords. */
export function parseSignupOrganization(body: Record<string, unknown>): { organizationName: string; country: string; newsletter: boolean } {
  const organizationName = field(body, 'organizationName', ORGANIZATION_NAME_MAX)
  if (/[<>]|:\/\//.test(organizationName)) throw new SignupError('SIGN_UP_INVALID', 'Invalid field: organizationName', 'organizationName')
  const country = field(body, 'country', 2)
  if (!COUNTRY_CODES.includes(country)) throw new SignupError('SIGN_UP_INVALID', 'Invalid field: country', 'country')
  // Chaque case est exigée séparément, et seul `true` vaut accord.
  const consents = (body.consents && typeof body.consents === 'object' ? body.consents : {}) as Record<string, unknown>
  for (const consent of Object.keys(SIGNUP_CONSENTS)) {
    if (consents[consent] !== true) throw new SignupError('SIGN_UP_CONSENT_REQUIRED', `Missing consent: ${consent}`, consent)
  }
  return { organizationName, country, newsletter: consents.newsletter === true }
}

/**
 * Places d'essai occupées : organisations en essai qui existent encore, et demandes admises depuis moins d'une
 * heure. Une même organisation prévue ne compte qu'une fois ; `except` n'est pas comptée.
 */
export async function occupiedTrials(deps: Pick<SignupDeps, 'dataPool'>, client: Pool | PoolClient, except?: string): Promise<number> {
  const waiting = await client.query<{ id: string }>(`select "reference" as id from "${SIGNUP_LEDGER_TABLE}" where "kind" = 'signup' and "reference" is not null and "createdAt" > ${HOLD}`)
  const trials = await deps.dataPool.query<{ id: string }>(`select organization_id as id from rmm.organization_billing where status = 'trial'`)
  const existing = await client.query<{ id: string }>(`select "id" from "organization" where "id" = any($1::text[])`, [trials.rows.map((r) => r.id)])
  const occupied = new Set([...waiting.rows, ...existing.rows].map((r) => r.id))
  if (except) occupied.delete(except)
  return occupied.size
}

/** Transaction du rôle `rmm` ; sous le verrou des plafonds si `capacity`. */
async function transaction<T>(pool: Pool, capacity: boolean, run: (client: PoolClient) => Promise<T>): Promise<T> {
  const client = await pool.connect()
  try {
    await client.query('begin')
    if (capacity) {
      await client.query(`set local lock_timeout = '5s'`)
      await client.query('select pg_advisory_xact_lock($1)', [CAPACITY_LOCK_KEY])
    }
    const result = await run(client)
    await client.query('commit')
    return result
  } catch (error) {
    await client.query('rollback').catch((rollbackError: unknown) => console.error('[inscription] annulation impossible', rollbackError))
    throw error
  } finally {
    client.release()
  }
}

/** Groupe de machines créé avec l'organisation : le premier appareil a où se ranger. */
const DEFAULT_GROUP: Record<MailLocale, string> = { fr: 'Général', en: 'General' }

/** Compte né de l'inscription libre, qui n'a jamais obtenu d'organisation par ce moyen. */
const ELIGIBLE = `"emailVerified" and "signupAt" is not null and "banned" is not true`

export type SignupService = ReturnType<typeof createSignupService>

export function createSignupService(deps: SignupServiceDeps) {
  const { config } = deps.runtime
  let capacityReportedAt = 0

  /** Plafond atteint : l'exploitant le voit au journal de l'instance, une fois par heure au plus. */
  async function reportCapacity(limit: string): Promise<void> {
    if (Date.now() - capacityReportedAt < 3_600_000) return
    capacityReportedAt = Date.now()
    console.warn(`[inscription] plafond ${limit} atteint : nouvelles inscriptions refusées`)
    await deps.audit.record({
      occurredAt: new Date().toISOString(),
      action: 'instance.signup.capacity_reached',
      result: 'failure',
      actor: { userId: null, email: null, kind: 'system', system: 'signup' },
      organizationId: null,
      target: { type: 'instance', id: limit },
      ip: null,
      details: { limit },
    })
  }

  /** L'action a eu lieu : un audit impossible ne la remet pas en cause, mais se voit. */
  async function audited(action: string, actor: { userId: string; email: string }, target: { type: string; id: string }, ip: string | null, details: Record<string, string | null>): Promise<void> {
    try {
      await deps.audit.record({ occurredAt: new Date().toISOString(), action, result: 'success', actor, organizationId: null, target, ip, details })
    } catch (error) {
      console.error('[audit] écriture impossible', action, target.id, error)
    }
  }

  /** Suite d'une demande admise, après la réponse : lien d'inscription, ou rappel qu'un compte existe. */
  async function deliver(id: string, email: string, token: string, locale: MailLocale): Promise<void> {
    const known = ((await deps.pool.query(`select 1 from "user" where lower("email") = $1 limit 1`, [email])).rowCount ?? 0) > 0
    const drop = () => deps.pool.query(`delete from "${SIGNUP_PENDING_TABLE}" where "id" = $1`, [id])
    if (known) await drop()
    // Un envoi retenu n'invalide aucun lien déjà envoyé : seule cette demande-ci est retirée.
    if (!(await deps.publicMail(email, 'signup'))) {
      await drop()
      return
    }
    await deps.mailer.send(known ? signupExistingMail(locale, email, `${deps.baseUrl}/login`) : signupMail(locale, email, `${deps.baseUrl}${signupLinkPath(token)}`))
  }

  return {
    runtime: deps.runtime,

    /**
     * Étape 1. Même travail, même réponse et même décompte que l'adresse ait un compte ou non : le compte
     * n'est lu qu'après la réponse. Le défi n'est consommé qu'une fois le formulaire valide.
     */
    async request(body: Record<string, unknown>, context: SignupContext): Promise<void> {
      const email = parseSignupEmail(body, config)
      if (!deps.runtime.verifyAltcha(body.altcha)) throw new SignupError('SIGN_UP_CAPTCHA_FAILED', 'Invalid, expired or reused challenge')
      const id = newId()
      const token = randomBytes(32).toString('base64url')
      let refusal: 'address' | 'RMM_SIGNUP_MAX_PER_DAY' | 'RMM_SIGNUP_MAX_TRIAL_ORGS' | null
      try {
        refusal = await transaction(deps.pool, true, async (client) => {
          const key = clientRateKey(context.ip)
          const res = await client.query<{ ip: string; day: string }>(
            `select count(*) filter (where "key" = $1) as ip, count(*) as day from "${SIGNUP_LEDGER_TABLE}" where "kind" = 'signup' and "createdAt" > ${DAY}`,
            [key],
          )
          if (Number(res.rows[0]?.ip ?? 0) >= config.maxPerIpPerDay) return 'address'
          if (Number(res.rows[0]?.day ?? 0) >= config.maxPerDay) return 'RMM_SIGNUP_MAX_PER_DAY'
          if ((await occupiedTrials(deps, client)) >= config.maxTrialOrgs) return 'RMM_SIGNUP_MAX_TRIAL_ORGS'
          await client.query(`insert into "${SIGNUP_LEDGER_TABLE}" ("id", "kind", "key", "reference", "createdAt") values ($1, 'signup', $2, $3, now())`, [newId(), key, reservedOrganizationId(id)])
          await client.query(
            `insert into "${SIGNUP_PENDING_TABLE}" ("id", "email", "tokenHash", "createdAt", "expiresAt") values ($1, $2, $3, now(), now() + make_interval(hours => $4))`,
            [id, email, hashToken(token), SIGNUP_LINK_HOURS],
          )
          return null
        })
      } catch (error) {
        console.error('[inscription] plafonds illisibles : inscription refusée', error)
        throw new SignupError('SIGN_UP_UNAVAILABLE', 'Sign-up is temporarily unavailable')
      }
      if (refusal === 'address') throw new SignupError('SIGN_UP_TOO_MANY', 'Too many sign-ups from this address')
      if (refusal) {
        await reportCapacity(refusal)
        throw new SignupError('SIGN_UP_FULL', 'Sign-up is momentarily full')
      }
      void deliver(id, email, token, context.locale).catch((error: unknown) => console.error('[inscription] courriel non envoyé', id, error))
    },

    /**
     * Étape 2. Le lien ouvert ne change rien : seul cet envoi crée le compte, avec le nom et le mot de passe
     * choisis ici. Un lien ne sert qu'une fois ; une adresse qui a déjà un compte est refusée, compte intact.
     */
    async complete(body: Record<string, unknown>, context: SignupContext): Promise<{ email: string }> {
      const { name, password } = parseSignupAccount(body)
      const invalid = () => new SignupError('SIGN_UP_LINK_INVALID', 'Invalid, expired or already used link')
      if (typeof body.token !== 'string' || !TOKEN.test(body.token)) throw invalid()
      const tokenHash = hashToken(body.token)
      const live = `from "${SIGNUP_PENDING_TABLE}" where "tokenHash" = $1 and "expiresAt" > now()`
      // Avant le hachage, coûteux : un lien inconnu s'arrête ici.
      if ((await deps.pool.query(`select 1 ${live}`, [tokenHash])).rowCount === 0) throw invalid()
      const hash = await deps.hashPassword(password)
      const outcome = await transaction(deps.pool, false, async (client) => {
        const pending = (await client.query<{ id: string; email: string }>(`select "id", "email" ${live} for update`, [tokenHash])).rows[0]
        if (!pending) return null
        const { id, email } = pending
        const now = new Date()
        const created = await client.query(
          `insert into "user" ("id", "name", "email", "emailVerified", "createdAt", "updatedAt", "role", "banned", "twoFactorEnabled", "signupAt")
           select $1, $2, $3, true, $4, $4, 'user', false, false, $4 where not exists (select 1 from "user" where lower("email") = $3)
           on conflict do nothing`,
          [id, name, email, now],
        )
        const exists = (created.rowCount ?? 0) === 0
        if (!exists) {
          await client.query(`insert into "account" ("id", "accountId", "providerId", "userId", "password", "createdAt", "updatedAt") values ($1, $2, 'credential', $2, $3, $4, $4)`, [newId(), id, hash, now])
        }
        await client.query(`delete from "${SIGNUP_PENDING_TABLE}" where "email" = $1`, [email])
        return { id, email, exists }
      })
      if (!outcome) throw invalid()
      if (outcome.exists) throw new SignupError('SIGN_UP_ACCOUNT_EXISTS', 'An account already exists for this address')
      await audited('auth.sign-up', { userId: outcome.id, email: outcome.email }, { type: 'user', id: outcome.id }, context.ip, { email: outcome.email })
      return { email: outcome.email }
    },

    /** Ce compte peut-il créer son organisation ? */
    async canCreateOrganization(userId: string): Promise<boolean> {
      const res = await deps.pool.query(`select 1 from "user" where "id" = $1 and ${ELIGIBLE} and not exists (select 1 from "${LEGAL_ACCEPTANCE_TABLE}" where "acceptedBy" = $1)`, [userId])
      return (res.rowCount ?? 0) > 0
    },

    /**
     * Étape 3, en session : crée l'organisation et enregistre les accords donnés à cet instant. Une seule par
     * compte ; un second envoi rend la même. L'organisation, son propriétaire et la preuve sont écrits dans
     * une même transaction, sous le verrou des plafonds.
     */
    async createOrganization(actor: SignupActor, body: Record<string, unknown>): Promise<{ organizationId: string }> {
      const { organizationName, country, newsletter } = parseSignupOrganization(body)
      const id = reservedOrganizationId(actor.userId)
      const slug = organizationSlug(organizationName, id)
      const documents = { ...config.legalVersions }
      let outcome: 'created' | 'existing' | 'refused' | 'full'
      try {
        outcome = await transaction(deps.pool, true, async (client) => {
          const user = await client.query(`select 1 from "user" where "id" = $1 and ${ELIGIBLE} for update`, [actor.userId])
          if ((user.rowCount ?? 0) === 0) return 'refused'
          const accepted = await client.query(`select 1 from "${LEGAL_ACCEPTANCE_TABLE}" where "acceptedBy" = $1 limit 1`, [actor.userId])
          if ((accepted.rowCount ?? 0) > 0) {
            const kept = await client.query(`select 1 from "organization" where "id" = $1`, [id])
            return (kept.rowCount ?? 0) > 0 ? 'existing' : 'refused'
          }
          if ((await occupiedTrials(deps, client, id)) >= config.maxTrialOrgs) return 'full'
          // 1. Avant l'organisation : elle ne doit jamais exister sans sa ligne.
          await insertTrial(deps.dataPool, id)
          // 2. L'organisation et son propriétaire.
          const now = new Date()
          await client.query(`insert into "organization" ("id", "name", "slug", "createdAt", "metadata") values ($1, $2, $3, $4, $5)`, [
            id,
            organizationName,
            slug,
            now,
            JSON.stringify({ rmm: { kind: 'client', origin: SELF_SERVICE_ORIGIN, country } }),
          ])
          await client.query(`insert into "member" ("id", "organizationId", "userId", "role", "createdAt") values ($1, $2, $3, $4, $5)`, [newId(), id, actor.userId, CREATOR_ROLE, now])
          // 3. La preuve des accords.
          for (const document of LEGAL_DOCUMENTS) {
            await client.query(
              `insert into "${LEGAL_ACCEPTANCE_TABLE}" ("id", "acceptedBy", "acceptedFor", "document", "version", "acceptedAt", "ip") values ($1, $2, $3, $4, $5, $6, $7)`,
              [newId(), actor.userId, id, document, documents[document], now, actor.ip],
            )
          }
          // 4. Le groupe par défaut, repris sans doublon.
          await deps.dataPool.query(`insert into rmm.machine_groups (id, organization_id, name) values ($1, $2, $3) on conflict (organization_id, name) do nothing`, [randomUUID(), id, DEFAULT_GROUP[actor.locale]])
          return 'created'
        })
      } catch (error) {
        console.error('[inscription] organisation non créée', actor.userId, error)
        throw new SignupError('SIGN_UP_UNAVAILABLE', 'Sign-up is temporarily unavailable')
      }
      if (outcome === 'refused') throw new SignupError('SIGN_UP_NOT_ELIGIBLE', 'This account cannot create an organization')
      if (outcome === 'full') {
        await reportCapacity('RMM_SIGNUP_MAX_TRIAL_ORGS')
        throw new SignupError('SIGN_UP_FULL', 'Sign-up is momentarily full')
      }
      if (outcome === 'existing') return { organizationId: id }
      await audited('organization.self_service_created', { userId: actor.userId, email: actor.email }, { type: 'organization', id }, actor.ip, {
        slug,
        country,
        ...Object.fromEntries(LEGAL_DOCUMENTS.map((d) => [`accepted_${d}`, documents[d]])),
      })
      if (newsletter && deps.runtime.subscribeNewsletter) {
        // Sans attendre : un service tiers lent ne retarde pas la création.
        void deps.runtime.subscribeNewsletter({ email: actor.email, organizationName }).catch((error: unknown) => {
          console.error('[inscription] abonnement aux nouvelles en échec', error instanceof Error ? error.message : 'inconnue')
        })
      }
      return { organizationId: id }
    },
  }
}

/** Ligne d'essai ; vrai si elle vient d'être posée. Aucune échéance (ADR 0035 § 9, Q7). */
async function insertTrial(dataPool: Pool, organizationId: string): Promise<boolean> {
  const res = await dataPool.query(
    `insert into rmm.organization_billing (organization_id, status, updated_by) values ($1, 'trial', $2) on conflict (organization_id) do nothing`,
    [organizationId, SIGNUP_ACTOR],
  )
  return (res.rowCount ?? 0) > 0
}

export interface SignupMaintenanceReport {
  /** Lignes de facturation recréées. */
  restored: number
  /** Lignes de facturation sans organisation supprimées. */
  orphans: number
  errors: number
}

/**
 * Entretien, en mode hébergé (ADR 0035 § 5), que l'inscription soit ouverte ou non :
 * - une organisation en libre-service SANS ligne de facturation la retrouve, à l'état `trial` ;
 * - une ligne dont l'organisation n'existe pas (jamais créée, ou supprimée par son propriétaire) est retirée,
 *   sauf si des appareils y ont été relevés : ce relevé n'est jamais supprimé par effet de bord (ADR 0035 § 5).
 * Il ne crée ni organisation ni accord : seule la personne connectée le fait.
 */
export async function runSignupMaintenance(deps: SignupDeps): Promise<SignupMaintenanceReport> {
  const report: SignupMaintenanceReport = { restored: 0, orphans: 0, errors: 0 }
  const step = async (what: string, id: string, run: () => Promise<void>) => {
    try {
      await run()
    } catch (error) {
      report.errors += 1
      console.error(`[inscription] ${what} en échec`, id, error)
    }
  }

  const selfService = (await deps.pool.query<{ id: string; metadata: string | null }>(`select "id", "metadata" from "organization" where "metadata" like $1`, [`%${SELF_SERVICE_ORIGIN}%`])).rows.filter((o) => isSelfServiceOrganization(o.metadata))
  // Une organisation résiliée a pu perdre sa ligne à la purge de fin de contrat : elle ne la retrouve pas.
  const missing = await deps.dataPool.query<{ id: string }>(
    `select wanted.org as id from unnest($1::text[]) as wanted(org)
      where not exists (select 1 from rmm.organization_billing b where b.organization_id = wanted.org)
        and not exists (select 1 from rmm.organization_contracts c where c.organization_id = wanted.org)`,
    [selfService.map((o) => o.id)],
  )
  for (const { id } of missing.rows) {
    await step('reprise de la ligne de facturation', id, async () => {
      if (!(await insertTrial(deps.dataPool, id))) return
      report.restored += 1
      await deps.audit.record({
        occurredAt: new Date().toISOString(),
        action: 'organization.billing_state_restored',
        result: 'success',
        actor: { userId: null, email: null, kind: 'system', system: 'signup' },
        organizationId: null,
        target: { type: 'organization', id },
        ip: null,
        details: { status: 'trial' },
      })
    })
  }

  // Sous le verrou des plafonds : aucune organisation ne se crée pendant que sa ligne est jugée orpheline.
  await transaction(deps.pool, true, async (auth) => {
    const rows = await deps.dataPool.query<{ id: string }>(`select organization_id as id from rmm.organization_billing b
        where updated_by = $1 and created_at < now() - interval '1 hour'
          and not exists (select 1 from rmm.device_usage_daily d where d.organization_id = b.organization_id and d.devices > 0)`, [SIGNUP_ACTOR])
    const orphans = await auth.query<{ id: string }>(
      `select wanted.org as id from unnest($1::text[]) as wanted(org) where not exists (select 1 from "organization" o where o."id" = wanted.org)`,
      [rows.rows.map((r) => r.id)],
    )
    for (const { id } of orphans.rows) {
      await step('retrait d’une ligne de facturation sans organisation', id, async () => {
        await removeOrphan(deps.dataPool, id)
        report.orphans += 1
      })
    }
  })
  return report
}

/** Clé étrangère qui retient la ligne visée : `restrict_violation` depuis PostgreSQL 18, `foreign_key_violation` avant. */
const isStillReferenced = (error: unknown) => ['23001', '23503'].includes(String((error as { code?: unknown } | null)?.code))

/**
 * Retire la ligne d'essai et ses relevés vides, puis le groupe par défaut s'il ne sert plus. Un groupe encore
 * lié à une machine retirée ou à une tâche planifiée est gardé, comme pour toute organisation supprimée : la
 * ligne est partie, l'entretien n'y revient pas.
 */
async function removeOrphan(dataPool: Pool, id: string): Promise<void> {
  await transaction(dataPool, false, async (client) => {
    await client.query(`delete from rmm.device_usage_daily where organization_id = $1 and devices = 0`, [id])
    await client.query(`delete from rmm.organization_billing where organization_id = $1`, [id])
    await client.query('savepoint groups')
    try {
      await client.query(`delete from rmm.machine_groups where organization_id = $1`, [id])
    } catch (error) {
      if (!isStillReferenced(error)) throw error
      await client.query('rollback to savepoint groups')
      console.warn('[inscription] groupe de machines gardé : encore référencé', id)
    }
  })
}
