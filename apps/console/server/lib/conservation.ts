// Conservation des données côté console (issue #234) : fin de contrat d'une organisation et purges du
// schéma `auth` (Better Auth), que rmm-server ne peut pas lire (ADR 0031).
//
// Fin de contrat, en trois temps reliés par `rmm.organization_contracts` (migration 0029) :
// 1. l'opérateur de l'instance résilie l'organisation (`rmm-console admin org end-contract`) : une ligne est
//    posée avec l'échéance `purge_due_at` = maintenant + `RMM_CONTRACT_PURGE_DAYS` (30 jours) ; l'organisation
//    est aussitôt fermée à ses membres (console : `ip-filter-handler.ts`, `auth.ts` ; API : rmm-server). Il
//    peut annuler tant que rien n'est supprimé (`org cancel-end-contract`). Les deux sont audités au journal
//    de l'instance (`organization.contract_ended`, `organization.contract_end_cancelled`) ;
// 2. à l'échéance, le planificateur de rmm-server supprime toutes ses données du parc (`data_purged_at`) ;
// 3. la console supprime ensuite l'organisation, ses membres, invitations et réglages, et les comptes qui ne
//    sont membres d'AUCUNE autre organisation (`accounts_purged_at`, `organization.purged`).
//
// Jamais supprimés par ces purges :
// - la facturation : `subscription` et `billingEvent` ne sont ni lus ni écrits ; l'identifiant client Stripe
//   de l'organisation (`organization.stripeCustomerId`) est recopié dans `rmm.organization_contracts` AVANT
//   que l'organisation soit supprimée ; un compte qui porte son propre `stripeCustomerId` est gardé (seule
//   son appartenance est retirée). Factures et preuves de contrat vivent hors de l'application ;
// - l'organisation interne (`metadata.rmm`) : elle ne peut pas être résiliée, et la purge la refuse encore ;
// - les comptes membres d'une autre organisation, et les administrateurs de l'instance ;
// - le journal de l'instance (`rmm.instance_audit_log`), soumis à la seule rétention de l'historique.
//
// Historique (`RMM_AUDIT_RETENTION_DAYS`, 365 jours) : sessions Better Auth expirées depuis plus que la
// rétention (elles gardent IP et navigateur) ; lignes `verification` expirées (jetons à usage unique, sans
// valeur une fois échus).
//
// Mode test (`RMM_RETENTION_DRY_RUN=true`, ou `rmm-console admin retention run --dry-run`) : mêmes requêtes
// de sélection, lignes comptées, rien n'est supprimé ni marqué.
//
// Un passage est idempotent et repris s'il échoue : chaque étape d'une organisation est marquée après coup,
// et une organisation déjà absente du schéma `auth` est seulement marquée.

import type { Pool, PoolClient } from 'pg'

import type { AuditSink } from './audit'
import { isInternalOrganization } from './billing'
import { LEGAL_ACCEPTANCE_TABLE, SIGNUP_LEDGER_TABLE, SIGNUP_PENDING_TABLE } from './signup/schema'

/** Rétention et échéances, lues dans l'environnement (mêmes variables que rmm-server). */
export interface RetentionConfig {
  /** Historique, en jours (`RMM_AUDIT_RETENTION_DAYS`, 365). */
  historyDays: number
  /** Délai entre la fin de contrat et la suppression, en jours (`RMM_CONTRACT_PURGE_DAYS`, 30). */
  contractPurgeDays: number
  /** Mode test (`RMM_RETENTION_DRY_RUN`). */
  dryRun: boolean
}

export class RetentionConfigError extends Error {
  override name = 'RetentionConfigError'
}

function days(env: Record<string, string | undefined>, name: string, fallback: number, min: number, max: number): number {
  const raw = env[name]?.trim()
  if (!raw) return fallback
  const value = Number(raw)
  if (!Number.isInteger(value) || value < min || value > max) throw new RetentionConfigError(`${name} : nombre entier de ${min} à ${max} attendu`)
  return value
}

export function loadRetentionConfig(env: Record<string, string | undefined> = process.env): RetentionConfig {
  const dry = env.RMM_RETENTION_DRY_RUN?.trim().toLowerCase() ?? ''
  if (!['', 'true', 'false', '1', '0', 'yes', 'no', 'on', 'off'].includes(dry)) throw new RetentionConfigError('RMM_RETENTION_DRY_RUN : true ou false attendu')
  return {
    historyDays: days(env, 'RMM_AUDIT_RETENTION_DAYS', 365, 1, 3650),
    contractPurgeDays: days(env, 'RMM_CONTRACT_PURGE_DAYS', 30, 1, 3650),
    dryRun: ['true', '1', 'yes', 'on'].includes(dry),
  }
}

/**
 * Sort de chaque table Better Auth (schéma `auth`). Une table ajoutée (plugin, montée de version) sans être
 * classée ici fait échouer `conservation.spec.ts` : aucune donnée stockée dans l'application sans durée de
 * conservation. Ce garde-fou couvre aussi la liste d'attente et les formulaires du site (#205) : aujourd'hui
 * transmis à Brevo sans être écrits en base ; une table qui les stockerait devrait être classée ici, avec sa
 * purge (au plus tard un mois après l'ouverture de l'offre).
 */
export type AuthTableFate =
  /** Supprimée avec l'organisation résiliée (colonne `organizationId`). */
  | 'organization'
  /** Supprimée avec le compte supprimé (colonne `userId` ou `inviterId`). */
  | 'account'
  /** Supprimée une fois expirée (sessions : au-delà de la rétention de l'historique). */
  | 'expired'
  /** Facturation : jamais supprimée par l'application. */
  | 'billing'
  /** Archive contractuelle : survit à l'organisation, supprimée à `retainUntil` (fin de contrat + 5 ans). */
  | 'archive'
  /** Instance : clés de signature, ressources du fournisseur OAuth ; ne porte aucune donnée personnelle. */
  | 'instance'

export const AUTH_TABLE_FATES: Readonly<Record<string, AuthTableFate>> = {
  user: 'account',
  account: 'account',
  session: 'expired',
  verification: 'expired',
  twoFactor: 'account',
  organization: 'organization',
  member: 'organization',
  invitation: 'organization',
  subscription: 'billing',
  billingEvent: 'billing',
  jwks: 'instance',
  oauthClient: 'account',
  oauthAccessToken: 'account',
  oauthRefreshToken: 'account',
  oauthConsent: 'account',
  oauthResource: 'instance',
  oauthClientResource: 'instance',
  oauthClientAssertion: 'instance',
  // Onboarding d'une structure (issue #253) : supprimé avec l'organisation activée, avec le compte, ou après
  // ONBOARDING_ABANDONED_DAYS jours sans activité s'il n'a jamais abouti.
  structureOnboarding: 'organization',
  // Contrat signé et preuve de signature (décision du 19/12/2026) : gardés 5 ans après la fin du contrat,
  // JAMAIS supprimés avec l'organisation à J+30 (exclus de `purgeOrganizationAccounts`).
  structureContractArchive: 'archive',
  // Preuve des consentements d'une inscription libre (ADR 0035 § 4.4) : preuve de contrat, gardée 5 ans après
  // la fin du contrat. Elle survit au compte et à l'organisation.
  [LEGAL_ACCEPTANCE_TABLE]: 'archive',
  // Inscription libre : adresse à vérifier (validité du lien) et registre des plafonds (24 heures).
  [SIGNUP_PENDING_TABLE]: 'expired',
  [SIGNUP_LEDGER_TABLE]: 'expired',
}

/** Conservation du contrat signé et de sa preuve, après la fin du contrat (décision du 19/12/2026). */
export const CONTRACT_ARCHIVE_YEARS = 5

/** Tables d'archive : aucune requête de purge d'organisation ne les touche, quelles que soient leurs colonnes. */
export const ARCHIVE_TABLES: ReadonlySet<string> = new Set(Object.entries(AUTH_TABLE_FATES).filter(([, fate]) => fate === 'archive').map(([t]) => t))

/** Onboarding jamais abouti (brouillon, refus, échec) : supprimé après ce nombre de jours sans activité. */
export const ONBOARDING_ABANDONED_DAYS = 90

/** Tables de facturation : aucune requête de purge ne les nomme, quelles que soient leurs colonnes. */
export const BILLING_TABLES: ReadonlySet<string> = new Set(Object.entries(AUTH_TABLE_FATES).filter(([, fate]) => fate === 'billing').map(([t]) => t))

const CONTRACT_COLUMNS = `organization_id as "organizationId", ended_at as "endedAt", ended_by as "endedBy", purge_due_at as "purgeDueAt",
  data_purged_at as "dataPurgedAt", accounts_purged_at as "accountsPurgedAt", stripe_customer_id as "stripeCustomerId"`

export interface OrganizationContract {
  organizationId: string
  endedAt: Date
  endedBy: string
  purgeDueAt: Date
  dataPurgedAt: Date | null
  accountsPurgedAt: Date | null
  stripeCustomerId: string | null
}

function checkSchema(schema: string): string {
  if (!/^[a-z_][a-z0-9_]*$/.test(schema)) throw new Error(`nom de schéma invalide : ${schema}`)
  return schema
}

export type ContractErrorCode = 'NOT_FOUND' | 'INTERNAL_ORGANIZATION' | 'ALREADY_ENDED' | 'NOT_ENDED' | 'ALREADY_PURGED'

export class ContractError extends Error {
  override name = 'ContractError'
  constructor(readonly code: ContractErrorCode, message: string) {
    super(message)
  }
}

/** Acteur d'une résiliation : un utilisateur (identifiant) ou un processus (`system:cli`). */
export type ContractActor = { kind: 'user'; userId: string } | { kind: 'system'; system: string }

function actorId(actor: ContractActor): string {
  return actor.kind === 'user' ? actor.userId : `system:${actor.system}`
}

function auditActor(actor: ContractActor) {
  return actor.kind === 'user' ? { userId: actor.userId, email: null } : { userId: null, email: null, kind: 'system' as const, system: actor.system }
}

export interface ContractDeps {
  /** Schéma `auth` (rôle `rmm`). */
  authPool: Pool
  /** Schéma `rmm` (rôle `rmm_console_data`). */
  dataPool: Pool
  audit: AuditSink
  /** Schéma des tables du parc ; `rmm` sauf en test. */
  schema?: string
}

async function organizationRow(authPool: Pool | PoolClient, organizationId: string) {
  const res = await authPool.query<{ id: string; metadata: unknown; stripeCustomerId: string | null }>(
    `select "id", "metadata", "stripeCustomerId" from "organization" where "id" = $1`,
    [organizationId],
  )
  return res.rows[0] ?? null
}

/** Fins de contrat, de la plus ancienne échéance à la plus récente. */
export async function listContracts(dataPool: Pool, schema = 'rmm'): Promise<OrganizationContract[]> {
  const res = await dataPool.query<OrganizationContract>(`select ${CONTRACT_COLUMNS} from ${checkSchema(schema)}.organization_contracts order by purge_due_at, organization_id`)
  return res.rows
}

export async function findContract(dataPool: Pool, organizationId: string, schema = 'rmm'): Promise<OrganizationContract | null> {
  const res = await dataPool.query<OrganizationContract>(`select ${CONTRACT_COLUMNS} from ${checkSchema(schema)}.organization_contracts where organization_id = $1`, [organizationId])
  return res.rows[0] ?? null
}

/**
 * Résilie `organizationId` : fermée à ses membres dès maintenant, supprimée à `now + purgeDays`. Refusé pour
 * l'organisation interne et pour une organisation déjà résiliée. Audité au journal de l'instance.
 */
export async function endContract(deps: ContractDeps, input: { organizationId: string; actor: ContractActor; purgeDays: number; reason?: string; now?: Date }): Promise<OrganizationContract> {
  const schema = checkSchema(deps.schema ?? 'rmm')
  const org = await organizationRow(deps.authPool, input.organizationId)
  if (!org) throw new ContractError('NOT_FOUND', `organisation ${input.organizationId} introuvable`)
  if (isInternalOrganization(org.metadata)) throw new ContractError('INTERNAL_ORGANIZATION', "l'organisation interne de l'instance ne se résilie pas")
  const now = input.now ?? new Date()
  const due = new Date(now.getTime() + input.purgeDays * 86_400_000)
  const res = await deps.dataPool.query<OrganizationContract>(
    `insert into ${schema}.organization_contracts (organization_id, ended_at, ended_by, purge_due_at)
     values ($1, $2, $3, $4) on conflict (organization_id) do nothing returning ${CONTRACT_COLUMNS}`,
    [input.organizationId, now, actorId(input.actor), due],
  )
  const contract = res.rows[0]
  if (!contract) throw new ContractError('ALREADY_ENDED', `organisation ${input.organizationId} déjà résiliée`)
  await deps.audit.record({
    occurredAt: now.toISOString(),
    action: 'organization.contract_ended',
    result: 'success',
    actor: auditActor(input.actor),
    organizationId: null,
    target: { type: 'organization', id: input.organizationId },
    ip: null,
    details: { purgeDueAt: due.toISOString(), purgeDays: String(input.purgeDays), reason: input.reason ?? null },
  })
  return contract
}

/** Annule la résiliation tant que rien n'est supprimé : l'organisation rouvre. Audité au journal de l'instance. */
export async function cancelContractEnd(deps: ContractDeps, input: { organizationId: string; actor: ContractActor; reason?: string }): Promise<void> {
  const schema = checkSchema(deps.schema ?? 'rmm')
  const res = await deps.dataPool.query(`delete from ${schema}.organization_contracts where organization_id = $1 and data_purged_at is null`, [input.organizationId])
  if (res.rowCount === 0) {
    const existing = await findContract(deps.dataPool, input.organizationId, schema)
    if (!existing) throw new ContractError('NOT_ENDED', `organisation ${input.organizationId} non résiliée`)
    throw new ContractError('ALREADY_PURGED', `données de l'organisation ${input.organizationId} déjà supprimées : résiliation définitive`)
  }
  await deps.audit.record({
    occurredAt: new Date().toISOString(),
    action: 'organization.contract_end_cancelled',
    result: 'success',
    actor: auditActor(input.actor),
    organizationId: null,
    target: { type: 'organization', id: input.organizationId },
    ip: null,
    details: { reason: input.reason ?? null },
  })
}

/**
 * Organisation résiliée ? Lue dans `rmm.organization_contracts` ; table absente (rmm-server pas encore
 * migré) : aucune organisation n'est résiliée. Une erreur de base REMONTE (l'appelant refuse : échec fermé).
 */
export function createClosedOrganizationReader(dataPool: Pool, schema = 'rmm') {
  const table = `${checkSchema(schema)}.organization_contracts`
  let present = false
  return {
    async isClosed(organizationId: string): Promise<boolean> {
      if (!present) {
        const res = await dataPool.query<{ ok: boolean }>(`select to_regclass($1) is not null as ok`, [table])
        present = res.rows[0]?.ok === true
        if (!present) return false
      }
      const res = await dataPool.query<{ closed: boolean }>(`select exists (select 1 from ${table} where organization_id = $1) as closed`, [organizationId])
      return res.rows[0]?.closed === true
    },
  }
}

export type ClosedOrganizationReader = ReturnType<typeof createClosedOrganizationReader>

/** Colonnes d'une table du schéma `auth` courant (`search_path` du pool), par nom de colonne. */
async function tablesWithColumn(db: Pool | PoolClient, column: string): Promise<string[]> {
  const res = await db.query<{ table: string }>(
    `select c.table_name as "table" from information_schema.columns c
       join information_schema.tables t on t.table_schema = c.table_schema and t.table_name = c.table_name and t.table_type = 'BASE TABLE'
      where c.table_schema = current_schema() and c.column_name = $1 order by 1`,
    [column],
  )
  return res.rows.map((r) => r.table).filter((t) => !BILLING_TABLES.has(t) && !ARCHIVE_TABLES.has(t))
}

function quoted(identifier: string): string {
  if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(identifier)) throw new Error(`identifiant invalide : ${identifier}`)
  return `"${identifier}"`
}

/** Bilan de la suppression d'une organisation dans le schéma `auth`. */
export interface OrganizationAccountsPurge {
  organizationId: string
  /** Lignes supprimées (ou à supprimer) par table, hors comptes. */
  rows: Record<string, number>
  /** Comptes supprimés (membres d'aucune autre organisation). */
  usersDeleted: number
  /** Comptes gardés : membres d'une autre organisation, administrateurs de l'instance ou client Stripe. */
  usersKept: number
  /** Lignes des tables des comptes supprimés. */
  accountRows: Record<string, number>
  /** L'organisation n'existait déjà plus (passage repris). */
  alreadyGone: boolean
}

/**
 * Supprime l'organisation `organizationId` et ce qui lui appartient dans le schéma `auth`, en une
 * transaction. Les tables sont trouvées par leurs colonnes (`organizationId`, `userId`, `inviterId`),
 * facturation exclue : un plugin ajouté ne laisse rien derrière lui.
 *
 * Mode test (`dryRun`) : simulation pure. Transaction `READ ONLY` (PostgreSQL refuse toute écriture), des
 * `select count(*)` seulement, avec les mêmes prédicats que les suppressions : aucun verrou de ligne,
 * aucune écriture, et les compteurs disent ce qui serait supprimé.
 */
export async function purgeOrganizationAccounts(authPool: Pool, organizationId: string, dryRun: boolean): Promise<OrganizationAccountsPurge> {
  const client = await authPool.connect()
  const purge: OrganizationAccountsPurge = { organizationId, rows: {}, usersDeleted: 0, usersKept: 0, accountRows: {}, alreadyGone: false }
  // Supprime (ou compte, en mode test) les lignes `from … where …` ; rend leur nombre.
  const apply = async (where: string, params: unknown[]): Promise<number> => {
    if (dryRun) return Number((await client.query<{ n: string }>(`select count(*) as n ${where}`, params)).rows[0]?.n ?? 0)
    return (await client.query(`delete ${where}`, params)).rowCount ?? 0
  }
  try {
    await client.query(dryRun ? 'begin transaction isolation level repeatable read, read only' : 'begin')
    const org = await organizationRow(client, organizationId)
    if (!org) {
      purge.alreadyGone = true
      await client.query('rollback')
      return purge
    }
    if (isInternalOrganization(org.metadata)) throw new ContractError('INTERNAL_ORGANIZATION', "l'organisation interne de l'instance n'est jamais supprimée")

    // Comptes à supprimer : membres de cette seule organisation, ni administrateurs de l'instance, ni
    // porteurs d'un client Stripe (donnée de facturation).
    const members = await client.query<{ userId: string; deletable: boolean }>(
      `select m."userId",
              not exists (select 1 from "member" o where o."userId" = m."userId" and o."organizationId" <> $1)
              and not ('admin' = any(string_to_array(replace(coalesce(u."role", ''), ' ', ''), ',')))
              and u."stripeCustomerId" is null as "deletable"
         from "member" m join "user" u on u."id" = m."userId"
        where m."organizationId" = $1`,
      [organizationId],
    )
    const doomed = members.rows.filter((m) => m.deletable).map((m) => m.userId)
    purge.usersDeleted = doomed.length
    purge.usersKept = members.rows.length - doomed.length

    // 1. Ce qui appartient à l'organisation.
    const orgTables = await tablesWithColumn(client, 'organizationId')
    for (const table of orgTables) {
      if (table === 'session') continue
      purge.rows[table] = await apply(`from ${quoted(table)} where "organizationId" = $1`, [organizationId])
    }
    if (!dryRun) {
      for (const table of await tablesWithColumn(client, 'activeOrganizationId')) {
        await client.query(`update ${quoted(table)} set "activeOrganizationId" = null where "activeOrganizationId" = $1`, [organizationId])
      }
    }

    // 2. Les comptes qui n'appartiennent à aucune autre organisation. Les lignes déjà comptées à l'étape 1
    // (même organisation) sont exclues : en suppression elles n'existent plus, en simulation elles ne sont
    // pas comptées deux fois.
    if (doomed.length > 0) {
      for (const column of ['inviterId', 'userId']) {
        for (const table of await tablesWithColumn(client, column)) {
          const sameOrg = orgTables.includes(table) && table !== 'session' ? ` and "organizationId" is distinct from $2` : ''
          const n = await apply(`from ${quoted(table)} where ${quoted(column)} = any($1::text[])${sameOrg}`, sameOrg ? [doomed, organizationId] : [doomed])
          purge.accountRows[table] = (purge.accountRows[table] ?? 0) + n
        }
      }
      purge.accountRows.user = await apply(`from "user" where "id" = any($1::text[])`, [doomed])
    }

    // 3. L'organisation elle-même.
    purge.rows.organization = await apply(`from "organization" where "id" = $1`, [organizationId])

    await client.query(dryRun ? 'rollback' : 'commit')
    return purge
  } catch (error) {
    await client.query('rollback').catch((rollbackError: unknown) => console.error('[conservation] annulation impossible', rollbackError))
    throw error
  } finally {
    client.release()
  }
}

/** Somme des compteurs d'un bilan, pour le journal. */
function total(counts: Record<string, number>): number {
  return Object.values(counts).reduce((a, b) => a + b, 0)
}

/** Bilan d'un passage de la console. */
export interface ConsoleRetentionReport {
  dryRun: boolean
  expiredSessions: number
  expiredVerifications: number
  /** Demandes d'inscription dont le lien a expiré, supprimées (ADR 0035). */
  expiredSignups: number
  /** Lignes du registre des plafonds d'inscription, supprimées après 24 heures. */
  signupLedger: number
  /** Preuves de consentement dont la conservation (5 ans après la fin du contrat) est échue. */
  expiredAcceptances: number
  /** Onboardings de structure jamais aboutis supprimés (issue #253). */
  abandonedOnboardings: number
  /** Archives de contrat signé dont la conservation (5 ans après la fin du contrat) est échue. */
  expiredArchives: number
  organizations: OrganizationAccountsPurge[]
  errors: number
}

export interface RetentionDeps extends ContractDeps {
  config: RetentionConfig
}

async function hasAcceptances(authPool: Pool): Promise<boolean> {
  return (await authPool.query<{ ok: boolean }>(`select to_regclass($1) is not null as ok`, [`"${LEGAL_ACCEPTANCE_TABLE}"`])).rows[0]?.ok === true
}

/** Verrou consultatif du passage de la console (une seule réplique à la fois). */
const RETENTION_LOCK_KEY = 0x726d_7270 // « rmrp »

/**
 * Un passage des purges de la console : sessions et vérifications expirées, puis organisations dont les
 * données du parc sont supprimées (rmm-server) et dont le schéma `auth` ne l'est pas encore. Bilan au
 * journal de l'instance (`instance.retention.purge`) s'il y a quelque chose. Si une autre réplique tient le
 * verrou, rien n'est fait (`null`).
 */
export async function runConsoleRetention(deps: RetentionDeps): Promise<ConsoleRetentionReport | null> {
  const schema = checkSchema(deps.schema ?? 'rmm')
  const { dryRun, historyDays } = deps.config
  const lock = await deps.authPool.connect()
  try {
    const got = await lock.query<{ ok: boolean }>('select pg_try_advisory_lock($1) as ok', [RETENTION_LOCK_KEY])
    if (!got.rows[0]?.ok) return null
    try {
      const report: ConsoleRetentionReport = { dryRun, expiredSessions: 0, expiredVerifications: 0, expiredSignups: 0, signupLedger: 0, expiredAcceptances: 0, abandonedOnboardings: 0, expiredArchives: 0, organizations: [], errors: 0 }

      const sessions = `from "session" where "expiresAt" < now() - make_interval(days => $1)`
      const verifications = `from "verification" where "expiresAt" < now()`
      if (dryRun) {
        report.expiredSessions = Number((await deps.authPool.query<{ n: string }>(`select count(*) as n ${sessions}`, [historyDays])).rows[0]?.n ?? 0)
        report.expiredVerifications = Number((await deps.authPool.query<{ n: string }>(`select count(*) as n ${verifications}`)).rows[0]?.n ?? 0)
      } else {
        report.expiredSessions = (await deps.authPool.query(`delete ${sessions}`, [historyDays])).rowCount ?? 0
        report.expiredVerifications = (await deps.authPool.query(`delete ${verifications}`)).rowCount ?? 0
      }
      // Onboardings jamais aboutis (issue #253) : un onboarding en cours de signature ou d'activation est
      // gardé ; la table n'existe pas avant la migration qui la crée.
      const onboardings = `from "structureOnboarding" where "status" in ('draft', 'declined', 'failed') and "updatedAt" < now() - make_interval(days => $1)`
      const hasOnboardings = (await deps.authPool.query<{ ok: boolean }>(`select to_regclass('"structureOnboarding"') is not null as ok`)).rows[0]?.ok
      if (hasOnboardings) {
        report.abandonedOnboardings = dryRun
          ? Number((await deps.authPool.query<{ n: string }>(`select count(*) as n ${onboardings}`, [ONBOARDING_ABANDONED_DAYS])).rows[0]?.n ?? 0)
          : ((await deps.authPool.query(`delete ${onboardings}`, [ONBOARDING_ABANDONED_DAYS])).rowCount ?? 0)
      }

      // Archives de contrat signé : supprimées une fois échue la conservation de 5 ans après la fin du contrat.
      const archives = `from "structureContractArchive" where "retainUntil" is not null and "retainUntil" < now()`
      const hasArchives = (await deps.authPool.query<{ ok: boolean }>(`select to_regclass('"structureContractArchive"') is not null as ok`)).rows[0]?.ok
      if (hasArchives) {
        report.expiredArchives = dryRun
          ? Number((await deps.authPool.query<{ n: string }>(`select count(*) as n ${archives}`)).rows[0]?.n ?? 0)
          : ((await deps.authPool.query(`delete ${archives}`)).rowCount ?? 0)
      }

      // Inscription libre (ADR 0035), même fermée depuis. La table n'existe pas avant sa migration.
      if (await hasAcceptances(deps.authPool)) {
        const pending = `from "${SIGNUP_PENDING_TABLE}" where "expiresAt" < now()`
        report.expiredSignups = dryRun
          ? Number((await deps.authPool.query<{ n: string }>(`select count(*) as n ${pending}`)).rows[0]?.n ?? 0)
          : ((await deps.authPool.query(`delete ${pending}`)).rowCount ?? 0)
        // Le registre ne sert qu'aux plafonds sur 24 heures.
        const ledger = `from "${SIGNUP_LEDGER_TABLE}" where "createdAt" < now() - interval '24 hours'`
        report.signupLedger = dryRun
          ? Number((await deps.authPool.query<{ n: string }>(`select count(*) as n ${ledger}`)).rows[0]?.n ?? 0)
          : ((await deps.authPool.query(`delete ${ledger}`)).rowCount ?? 0)
        // Organisation supprimée sans fin de contrat (par son propriétaire) : la conservation court dès maintenant.
        if (!dryRun) {
          await deps.authPool.query(
            `update "${LEGAL_ACCEPTANCE_TABLE}" a set "retainUntil" = now() + make_interval(years => ${CONTRACT_ARCHIVE_YEARS})
              where a."retainUntil" is null and not exists (select 1 from "organization" o where o."id" = a."acceptedFor")`,
          )
        }
        const acceptances = `from "${LEGAL_ACCEPTANCE_TABLE}" where "retainUntil" is not null and "retainUntil" < now()`
        report.expiredAcceptances = dryRun
          ? Number((await deps.authPool.query<{ n: string }>(`select count(*) as n ${acceptances}`)).rows[0]?.n ?? 0)
          : ((await deps.authPool.query(`delete ${acceptances}`)).rowCount ?? 0)
      }

      const present = await deps.dataPool.query<{ ok: boolean }>(`select to_regclass($1) is not null as ok`, [`${schema}.organization_contracts`])
      const pending = present.rows[0]?.ok
        ? (await deps.dataPool.query<{ id: string }>(`select organization_id as id from ${schema}.organization_contracts where data_purged_at is not null and accounts_purged_at is null order by data_purged_at`)).rows
        : []
      for (const { id } of pending) {
        try {
          report.organizations.push(await purgeEndedOrganization(deps, id, dryRun))
        } catch (error) {
          report.errors += 1
          console.error('[conservation] suppression de l’organisation résiliée en échec', id, error)
        }
      }

      if (report.expiredSessions > 0 || report.expiredVerifications > 0 || report.expiredSignups > 0 || report.signupLedger > 0 || report.expiredAcceptances > 0 || report.abandonedOnboardings > 0 || report.expiredArchives > 0 || report.organizations.length > 0 || report.errors > 0) {
        await deps.audit.record({
          occurredAt: new Date().toISOString(),
          action: 'instance.retention.purge',
          result: report.errors > 0 ? 'failure' : 'success',
          actor: { userId: null, email: null, kind: 'system', system: 'retention' },
          organizationId: null,
          target: { type: 'retention', id: dryRun ? 'dry_run' : 'apply' },
          ip: null,
          details: {
            process: 'console',
            dryRun: String(dryRun),
            expiredSessions: String(report.expiredSessions),
            expiredVerifications: String(report.expiredVerifications),
            expiredSignups: String(report.expiredSignups),
            signupLedger: String(report.signupLedger),
            expiredAcceptances: String(report.expiredAcceptances),
            abandonedOnboardings: String(report.abandonedOnboardings),
            expiredArchives: String(report.expiredArchives),
            organizations: report.organizations.map((o) => o.organizationId).join(',') || null,
            // Ce qui est supprimé (ou le serait, en mode test) côté comptes : identifiants et compteurs seulement.
            usersDeleted: String(report.organizations.reduce((n, o) => n + o.usersDeleted, 0)),
            usersKept: String(report.organizations.reduce((n, o) => n + o.usersKept, 0)),
            organizationRows: String(report.organizations.reduce((n, o) => n + total(o.rows), 0)),
            accountRows: String(report.organizations.reduce((n, o) => n + total(o.accountRows), 0)),
            errors: String(report.errors),
          },
        })
      }
      return report
    } finally {
      await lock.query('select pg_advisory_unlock($1)', [RETENTION_LOCK_KEY])
    }
  } finally {
    lock.release()
  }
}

/** Étape 3 de la fin de contrat pour une organisation : client Stripe détaché d'abord, puis suppression, puis marque. */
async function purgeEndedOrganization(deps: RetentionDeps, organizationId: string, dryRun: boolean): Promise<OrganizationAccountsPurge> {
  const schema = checkSchema(deps.schema ?? 'rmm')
  if (!dryRun) {
    // Avant toute suppression : l'identifiant client Stripe survit à l'organisation (donnée de facturation).
    const org = await organizationRow(deps.authPool, organizationId)
    if (org?.stripeCustomerId) {
      await deps.dataPool.query(`update ${schema}.organization_contracts set stripe_customer_id = coalesce(stripe_customer_id, $2) where organization_id = $1`, [organizationId, org.stripeCustomerId])
    }
  }
  if (!dryRun) {
    // Fin de conservation de l'archive du contrat signé : fin du contrat + 5 ans, posée AVANT la suppression
    // de l'organisation (l'archive lui survit). Table absente avant sa migration : rien à faire.
    // Même règle pour la preuve des consentements d'une inscription libre (ADR 0035).
    const archives: string[] = []
    if ((await deps.authPool.query<{ ok: boolean }>(`select to_regclass('"structureContractArchive"') is not null as ok`)).rows[0]?.ok) archives.push('structureContractArchive')
    if (await hasAcceptances(deps.authPool)) archives.push(LEGAL_ACCEPTANCE_TABLE)
    if (archives.length > 0) {
      const ended = await deps.dataPool.query<{ endedAt: Date }>(`select ended_at as "endedAt" from ${schema}.organization_contracts where organization_id = $1`, [organizationId])
      const endedAt = ended.rows[0]?.endedAt
        for (const table of endedAt ? archives : []) {
        const owner = table === LEGAL_ACCEPTANCE_TABLE ? 'acceptedFor' : 'organizationId'
        await deps.authPool.query(
          `update ${quoted(table)} set "retainUntil" = $2::timestamptz + make_interval(years => ${CONTRACT_ARCHIVE_YEARS}) where ${quoted(owner)} = $1 and "retainUntil" is null`,
          [organizationId, endedAt],
        )
      }
    }
  }
  const purge = await purgeOrganizationAccounts(deps.authPool, organizationId, dryRun)
  if (dryRun) return purge
  await deps.dataPool.query(`update ${schema}.organization_contracts set accounts_purged_at = now() where organization_id = $1 and accounts_purged_at is null`, [organizationId])
  await deps.audit.record({
    occurredAt: new Date().toISOString(),
    action: 'organization.purged',
    result: 'success',
    actor: { userId: null, email: null, kind: 'system', system: 'retention' },
    organizationId: null,
    target: { type: 'organization', id: organizationId },
    ip: null,
    details: {
      usersDeleted: String(purge.usersDeleted),
      usersKept: String(purge.usersKept),
      members: String(purge.rows.member ?? 0),
      invitations: String(purge.rows.invitation ?? 0),
      alreadyGone: String(purge.alreadyGone),
    },
  })
  return purge
}
