// Opérations de la CLI d'amorçage (lot 7). Chacune est idempotente : elle cherche d'abord ce qui
// existe, ne crée que ce qui manque, et dit lequel des deux elle a fait.
//
// - Comptes, organisations, membres : API SERVEUR de Better Auth (`auth.api.createUser` du plugin
//   `admin`, `auth.api.createOrganization` et `auth.api.addMember` du plugin `organization`). Jamais
//   d'écriture SQL dans les tables de Better Auth ; seulement des lectures.
// - Groupes, jetons d'enrôlement, listes d'IP : tables du schéma `rmm` (migrations de rmm-server),
//   écrites ici comme le fait `crates/server-core` : chaque écriture et son entrée d'audit dans UNE
//   transaction (`WriteTx` côté Rust).
// - Acteur de l'audit : « CLI système », `actor_kind = 'system'`, `actor_id = 'system:cli'` (le
//   `Actor::System("cli")` de server-core), avec la cause donnée (`--reason`) dans les détails.
//
// La CLI parle directement à PostgreSQL : elle ne passe ni par la console, ni par le proxy, ni par
// aucune liste d'IP. C'est le chemin de reprise en cas de verrouillage (CDC E8, R11).

import { createHash, randomBytes, randomUUID } from 'node:crypto'

import type { Pool, PoolClient } from 'pg'

import { hasRole, type OrgRole } from '../../../shared/access'
import type { Auth } from '../auth'
import { CidrError, parseCidr } from '../ip-filter'
import { MAX_TOKEN_USES, MAX_TOKEN_VALID_DAYS, type ConsentMode, type UserSpec } from './bootstrap-config'
import { discardSecretFile, resolvePassword, SecretError, writeSecretFile, type SecretIo } from './secrets'

export const CLI_ACTOR_ID = 'system:cli'
/** Préfixe des jetons d'enrôlement : celui de `crates/server-core/src/repo/enrollment.rs`. */
export const ENROLLMENT_TOKEN_PREFIX = 'rmm_enr_'

export class CliError extends Error {
  override name = 'CliError'
}

export type Outcome = 'created' | 'existing'

export interface CliContext {
  /** Rôle `rmm` : schéma `auth` (comptes, organisations, membres), jamais le schéma `rmm`. */
  pool: Pool
  /**
   * Rôle `rmm_console_data` : schéma `rmm` (groupes, jetons, listes d'IP, audit), sans aucun droit sur
   * `auth` (issue #22, ADR 0031). Une écriture du parc et son audit restent dans une même transaction.
   */
  dataPool: Pool
  /** Instance Better Auth, construite à la demande (les commandes de liste d'IP n'en ont pas besoin). */
  auth(): Auth
  /** Cause des écritures, recopiée dans chaque entrée d'audit. */
  reason: string
  secrets: SecretIo
  /** Compte rendu à l'opérateur (une ligne par étape). */
  report(outcome: Outcome | 'info' | 'warning', message: string): void
}

// ---------------------------------------------------------------------------------------------------
// Schéma rmm et audit

const RMM_TABLES = ['rmm.machine_groups', 'rmm.enrollment_tokens', 'rmm.ip_allowlist_entries', 'rmm.audit_log', 'rmm.instance_audit_log'] as const

/** Le schéma `rmm` est créé par rmm-server à son démarrage : sans lui, rien n'est écrit. */
export async function requireRmmSchema(pool: Pool): Promise<void> {
  const res = await pool.query<{ name: string; present: boolean }>(
    `select t as name, to_regclass(t) is not null as present from unnest($1::text[]) as t`,
    [RMM_TABLES],
  )
  const missing = res.rows.filter((r) => !r.present).map((r) => r.name)
  if (missing.length) {
    throw new CliError(
      `schéma rmm absent ou incomplet (${missing.join(', ')}) : rmm-server crée ses tables à son démarrage. ` +
        'Démarrer la pile (docker compose up -d), attendre que rmm-server soit prêt, puis relancer.',
    )
  }
}

interface AuditInput {
  organizationId: string
  action: string
  targetKind: string
  targetId: string | null
  details: Record<string, unknown>
}

async function audit(db: Pool | PoolClient, reason: string, entry: AuditInput): Promise<void> {
  await db.query(
    `insert into rmm.audit_log (organization_id, actor_kind, actor_id, action, target_kind, target_id, outcome, details)
     values ($1, 'system', $2, $3, $4, $5, 'success', $6::jsonb)`,
    [entry.organizationId, CLI_ACTOR_ID, entry.action, entry.targetKind, entry.targetId, JSON.stringify({ ...entry.details, reason })],
  )
}

/**
 * Audit d'une action de COMPTE (création d'un utilisateur…), hors de toute organisation : journal de
 * l'instance `rmm.instance_audit_log` (ADR 0011), jamais `rmm.audit_log` d'une organisation.
 */
async function accountAudit(db: Pool | PoolClient, reason: string, entry: Omit<AuditInput, 'organizationId'>): Promise<void> {
  await db.query(
    `insert into rmm.instance_audit_log (actor_kind, actor_id, action, target_kind, target_id, outcome, details)
     values ('system', $1, $2, $3, $4, 'success', $5::jsonb)`,
    [CLI_ACTOR_ID, entry.action, entry.targetKind, entry.targetId, JSON.stringify({ ...entry.details, reason })],
  )
}

/** Écriture et entrée d'audit dans une même transaction. */
async function inTransaction<T>(pool: Pool, work: (client: PoolClient) => Promise<T>): Promise<T> {
  const client = await pool.connect()
  try {
    await client.query('begin')
    const result = await work(client)
    await client.query('commit')
    return result
  } catch (error) {
    await client.query('rollback').catch(() => undefined)
    throw error
  } finally {
    client.release()
  }
}

// ---------------------------------------------------------------------------------------------------
// Comptes

interface UserRow {
  id: string
  role: string | null
}

export async function findUser(pool: Pool, email: string): Promise<UserRow | null> {
  const res = await pool.query<UserRow>(`select "id", "role" from "user" where lower("email") = lower($1) limit 1`, [email])
  return res.rows[0] ?? null
}

/**
 * Compte local (adresse vérifiée : il est créé par l'exploitant, pas par une inscription). Le mot de
 * passe n'est lu que si le compte doit être créé.
 */
export async function ensureUser(ctx: CliContext, spec: UserSpec, globalRole: 'admin' | 'user'): Promise<{ id: string; outcome: Outcome }> {
  const existing = await findUser(ctx.pool, spec.email)
  if (existing) {
    if (globalRole === 'admin' && !hasRole(existing.role, 'admin')) {
      throw new CliError(`le compte ${spec.email} existe déjà mais n'est pas administrateur de l'instance (rôle « ${existing.role ?? 'user'} ») : rien n'est modifié`)
    }
    ctx.report('existing', `compte ${spec.email}${globalRole === 'admin' ? ' (administrateur de l\'instance)' : ''}`)
    return { id: existing.id, outcome: 'existing' }
  }
  if (!spec.password) {
    throw new CliError(
      `le compte ${spec.email} n'existe pas : donner la source de son mot de passe ` +
        '(--password-stdin, --password-file <fichier 0600> ou --generate-password <nouveau fichier> ; dans un fichier d\'amorçage : password.from)',
    )
  }
  const { password, generatedFile } = await resolvePassword(spec.password, ctx.secrets)
  let created: { user: { id: string } }
  try {
    created = await ctx.auth().api.createUser({
      body: { email: spec.email, name: spec.name, password, role: globalRole, data: { emailVerified: true } },
    })
  } catch (error) {
    if (generatedFile) discardSecretFile(generatedFile)
    throw new CliError(`création du compte ${spec.email} impossible : ${describeError(error)}`)
  }
  await accountAudit(ctx.dataPool, ctx.reason, {
    action: 'admin.create-user',
    targetKind: 'user',
    targetId: created.user.id,
    details: { email: spec.email, role: globalRole },
  })
  ctx.report(
    'created',
    `compte ${spec.email}${globalRole === 'admin' ? ' (administrateur de l\'instance)' : ''}${generatedFile ? ` — mot de passe généré dans ${generatedFile} (0600)` : ''}`,
  )
  return { id: created.user.id, outcome: 'created' }
}

// ---------------------------------------------------------------------------------------------------
// Organisations et membres

export interface OrgRow {
  id: string
  slug: string
  name: string
  internal: boolean
}

function isInternal(metadata: unknown): boolean {
  if (typeof metadata !== 'string' || !metadata) return false
  try {
    const parsed = JSON.parse(metadata) as { rmm?: { kind?: unknown } }
    return parsed?.rmm?.kind === 'internal'
  } catch {
    return false
  }
}

/** Organisation par identifiant court (slug) ou par identifiant Better Auth. */
export async function findOrganization(pool: Pool, slugOrId: string): Promise<OrgRow | null> {
  const res = await pool.query<{ id: string; slug: string; name: string; metadata: string | null }>(
    `select "id", "slug", "name", "metadata" from "organization" where "slug" = $1 or "id" = $1 order by ("slug" = $1) desc limit 1`,
    [slugOrId],
  )
  const row = res.rows[0]
  return row ? { id: row.id, slug: row.slug, name: row.name, internal: isInternal(row.metadata) } : null
}

export async function requireOrganization(pool: Pool, slugOrId: string): Promise<OrgRow> {
  const org = await findOrganization(pool, slugOrId)
  if (!org) throw new CliError(`organisation « ${slugOrId} » introuvable`)
  return org
}

async function internalOrganization(pool: Pool): Promise<OrgRow | null> {
  const res = await pool.query<{ id: string; slug: string; name: string; metadata: string | null }>(
    `select "id", "slug", "name", "metadata" from "organization" where "metadata" is not null`,
  )
  const row = res.rows.find((r) => isInternal(r.metadata))
  return row ? { id: row.id, slug: row.slug, name: row.name, internal: true } : null
}

/**
 * Organisation (un client, ou l'organisation interne, gratuite : CDC §10.1). Le créateur en devient
 * propriétaire. L'organisation interne est marquée dans les métadonnées (`rmm.kind = internal`,
 * `rmm.billing = free`) : unique sur l'instance, jamais facturée.
 */
export async function ensureOrganization(
  ctx: CliContext,
  spec: { slug: string; name: string; internal: boolean },
  ownerUserId: string,
): Promise<{ org: OrgRow; outcome: Outcome }> {
  const existing = await findOrganization(ctx.pool, spec.slug)
  if (existing && existing.slug === spec.slug) {
    if (existing.internal !== spec.internal) {
      ctx.report('warning', `organisation ${spec.slug} : déjà ${existing.internal ? 'interne' : 'cliente'}, ${spec.internal ? 'interne' : 'cliente'} demandé — inchangée`)
    }
    ctx.report('existing', `organisation ${spec.slug} (${existing.name})`)
    return { org: existing, outcome: 'existing' }
  }
  if (spec.internal) {
    const other = await internalOrganization(ctx.pool)
    if (other) throw new CliError(`l'organisation interne existe déjà (${other.slug}) : une seule par instance`)
  }
  const metadata = spec.internal ? { rmm: { kind: 'internal', billing: 'free' } } : { rmm: { kind: 'client' } }
  let created: { id: string } | null
  try {
    created = await ctx.auth().api.createOrganization({ body: { name: spec.name, slug: spec.slug, userId: ownerUserId, metadata } })
  } catch (error) {
    throw new CliError(`création de l'organisation ${spec.slug} impossible : ${describeError(error)}`)
  }
  if (!created) throw new CliError(`création de l'organisation ${spec.slug} impossible`)
  await audit(ctx.dataPool, ctx.reason, {
    organizationId: created.id,
    action: 'organization.create',
    targetKind: 'organization',
    targetId: created.id,
    details: { name: spec.name, slug: spec.slug, internal: spec.internal, owner: ownerUserId },
  })
  ctx.report('created', `organisation ${spec.slug} (${spec.name})${spec.internal ? ', interne, gratuite' : ''}`)
  return { org: { id: created.id, slug: spec.slug, name: spec.name, internal: spec.internal }, outcome: 'created' }
}

/** Membre d'une organisation. Un membre déjà présent garde son rôle (signalé s'il diffère). */
export async function ensureMember(ctx: CliContext, org: OrgRow, user: { id: string; email: string }, role: OrgRole): Promise<Outcome> {
  const res = await ctx.pool.query<{ role: string }>(`select "role" from "member" where "organizationId" = $1 and "userId" = $2 limit 1`, [org.id, user.id])
  const current = res.rows[0]
  if (current) {
    if (current.role !== role) {
      ctx.report('warning', `membre ${user.email} dans ${org.slug} : rôle actuel « ${current.role} », « ${role} » demandé — inchangé (le modifier depuis la console)`)
    }
    ctx.report('existing', `membre ${user.email} dans ${org.slug} (${current.role})`)
    return 'existing'
  }
  try {
    await ctx.auth().api.addMember({ body: { userId: user.id, role, organizationId: org.id } })
  } catch (error) {
    throw new CliError(`ajout de ${user.email} à ${org.slug} impossible : ${describeError(error)}`)
  }
  await audit(ctx.dataPool, ctx.reason, {
    organizationId: org.id,
    action: 'member.add',
    targetKind: 'user',
    targetId: user.id,
    details: { email: user.email, role },
  })
  ctx.report('created', `membre ${user.email} dans ${org.slug} (${role})`)
  return 'created'
}

// ---------------------------------------------------------------------------------------------------
// Groupes de machines

export interface GroupRow {
  id: string
  name: string
  consent_mode: string
}

export async function findGroup(pool: Pool, org: OrgRow, name: string): Promise<GroupRow | null> {
  const res = await pool.query<GroupRow>(`select id, name, consent_mode from rmm.machine_groups where organization_id = $1 and name = $2`, [org.id, name])
  return res.rows[0] ?? null
}

export async function requireGroup(pool: Pool, org: OrgRow, name: string): Promise<GroupRow> {
  const group = await findGroup(pool, org, name)
  if (!group) throw new CliError(`groupe « ${name} » introuvable dans ${org.slug}`)
  return group
}

export async function ensureGroup(ctx: CliContext, org: OrgRow, name: string, consentMode: ConsentMode): Promise<{ group: GroupRow; outcome: Outcome }> {
  const existing = await findGroup(ctx.dataPool, org, name)
  if (existing) {
    if (existing.consent_mode !== consentMode) {
      ctx.report('warning', `groupe « ${name} » de ${org.slug} : consentement « ${existing.consent_mode} », « ${consentMode} » demandé — inchangé`)
    }
    ctx.report('existing', `groupe « ${name} » dans ${org.slug}`)
    return { group: existing, outcome: 'existing' }
  }
  const group = await inTransaction(ctx.dataPool, async (client) => {
    const res = await client.query<GroupRow>(
      `insert into rmm.machine_groups (id, organization_id, name, consent_mode) values ($1, $2, $3, $4) returning id, name, consent_mode`,
      [randomUUID(), org.id, name, consentMode],
    )
    const row = res.rows[0] as GroupRow
    await audit(client, ctx.reason, { organizationId: org.id, action: 'group.create', targetKind: 'group', targetId: row.id, details: { name, consent_mode: consentMode } })
    return row
  })
  ctx.report('created', `groupe « ${name} » dans ${org.slug} (consentement ${consentMode})`)
  return { group, outcome: 'created' }
}

// ---------------------------------------------------------------------------------------------------
// Jetons d'enrôlement

export interface TokenRow {
  id: string
  group_id: string
  group_name: string
  label: string
  created_by: string
  created_at: Date
  expires_at: Date
  max_uses: number
  use_count: number
  revoked_at: Date | null
}

/** Jeton au format de server-core : `rmm_enr_` + 256 bits aléatoires en base64url, sans remplissage. */
export function generateEnrollmentToken(): string {
  return `${ENROLLMENT_TOKEN_PREFIX}${randomBytes(32).toString('base64url')}`
}

/** Empreinte stockée en base : SHA-256 du jeton complet (préfixe compris). */
export function enrollmentTokenHash(token: string): Buffer {
  return createHash('sha256').update(token, 'utf8').digest()
}

export async function findActiveToken(pool: Pool, org: OrgRow, group: GroupRow, label: string): Promise<TokenRow | null> {
  const res = await pool.query<TokenRow>(
    `select t.id, t.group_id, g.name as group_name, t.label, t.created_by, t.created_at, t.expires_at, t.max_uses, t.use_count, t.revoked_at
       from rmm.enrollment_tokens t join rmm.machine_groups g on g.organization_id = t.organization_id and g.id = t.group_id
      where t.organization_id = $1 and t.group_id = $2 and t.label = $3 and t.revoked_at is null and t.expires_at > now()
      order by t.created_at desc limit 1`,
    [org.id, group.id, label],
  )
  return res.rows[0] ?? null
}

export interface NewToken {
  label: string
  validDays: number
  maxUses: number
}

function checkTokenBounds(spec: NewToken): void {
  if (!Number.isInteger(spec.validDays) || spec.validDays < 1 || spec.validDays > MAX_TOKEN_VALID_DAYS) {
    throw new CliError(`durée de validité : de 1 à ${MAX_TOKEN_VALID_DAYS} jours`)
  }
  if (!Number.isInteger(spec.maxUses) || spec.maxUses < 1 || spec.maxUses > MAX_TOKEN_USES) {
    throw new CliError(`nombre d'usages : de 1 à ${MAX_TOKEN_USES}`)
  }
  const label = spec.label.trim()
  if (!label || [...label].length > 200 || /\p{Cc}/u.test(label)) throw new CliError('libellé du jeton : 1 à 200 caractères imprimables')
}

/**
 * Crée un jeton. Avec `output`, le jeton est écrit dans ce NOUVEAU fichier (0600) avant l'insertion,
 * et le fichier est supprimé si l'insertion échoue. Sans `output`, l'appelant l'affiche une fois.
 */
export async function createEnrollmentToken(
  ctx: CliContext,
  org: OrgRow,
  group: GroupRow,
  spec: NewToken,
  output: string | null,
): Promise<{ row: TokenRow; token: string }> {
  checkTokenBounds(spec)
  const token = generateEnrollmentToken()
  if (output) writeSecretFile(output, token)
  try {
    const row = await inTransaction(ctx.dataPool, async (client) => {
      const res = await client.query<TokenRow>(
        `insert into rmm.enrollment_tokens (id, organization_id, group_id, token_hash, label, created_by, expires_at, max_uses)
         values ($1, $2, $3, $4, $5, $6, now() + make_interval(days => $7), $8)
         returning id, group_id, $9::text as group_name, label, created_by, created_at, expires_at, max_uses, use_count, revoked_at`,
        [randomUUID(), org.id, group.id, enrollmentTokenHash(token), spec.label.trim(), CLI_ACTOR_ID, spec.validDays, spec.maxUses, group.name],
      )
      const created = res.rows[0] as TokenRow
      await audit(client, ctx.reason, {
        organizationId: org.id,
        action: 'enrollment_token.create',
        targetKind: 'enrollment_token',
        targetId: created.id,
        details: { group_id: group.id, label: created.label, max_uses: created.max_uses, expires_at: Math.floor(created.expires_at.getTime() / 1000) },
      })
      return created
    })
    return { row, token }
  } catch (error) {
    if (output) discardSecretFile(output)
    throw error
  }
}

/** Jeton du fichier d'amorçage : identifié par (organisation, groupe, libellé) tant qu'il est actif. */
export async function ensureEnrollmentToken(ctx: CliContext, org: OrgRow, group: GroupRow, spec: NewToken & { output: string }): Promise<Outcome> {
  const existing = await findActiveToken(ctx.dataPool, org, group, spec.label)
  if (existing) {
    ctx.report('existing', `jeton « ${spec.label} » (${org.slug} / ${group.name}), actif jusqu'au ${existing.expires_at.toISOString()} — son secret n'est plus affichable`)
    return 'existing'
  }
  const { row } = await createEnrollmentToken(ctx, org, group, spec, spec.output)
  ctx.report('created', `jeton « ${spec.label} » (${org.slug} / ${group.name}), ${row.max_uses} usage(s) jusqu'au ${row.expires_at.toISOString()} — écrit dans ${spec.output} (0600)`)
  return 'created'
}

export async function listEnrollmentTokens(pool: Pool, org: OrgRow): Promise<TokenRow[]> {
  const res = await pool.query<TokenRow>(
    `select t.id, t.group_id, g.name as group_name, t.label, t.created_by, t.created_at, t.expires_at, t.max_uses, t.use_count, t.revoked_at
       from rmm.enrollment_tokens t join rmm.machine_groups g on g.organization_id = t.organization_id and g.id = t.group_id
      where t.organization_id = $1 order by t.created_at desc`,
    [org.id],
  )
  return res.rows
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

/** Révoque un jeton de l'organisation. Déjà révoqué : rien n'est écrit. */
export async function revokeEnrollmentToken(ctx: CliContext, org: OrgRow, id: string): Promise<Outcome> {
  if (!UUID.test(id)) throw new CliError(`identifiant de jeton invalide « ${id} » (voir « enrollment list »)`)
  return inTransaction(ctx.dataPool, async (client) => {
    const before = await client.query<{ revoked: boolean; label: string }>(
      `select revoked_at is not null as revoked, label from rmm.enrollment_tokens where organization_id = $1 and id = $2 for update`,
      [org.id, id],
    )
    const row = before.rows[0]
    if (!row) throw new CliError(`jeton ${id} introuvable dans ${org.slug}`)
    if (row.revoked) {
      ctx.report('existing', `jeton ${id} (« ${row.label} ») déjà révoqué`)
      return 'existing' as const
    }
    await client.query(`update rmm.enrollment_tokens set revoked_at = now() where organization_id = $1 and id = $2`, [org.id, id])
    await audit(client, ctx.reason, { organizationId: org.id, action: 'enrollment_token.revoke', targetKind: 'enrollment_token', targetId: id, details: { label: row.label } })
    ctx.report('created', `jeton ${id} (« ${row.label} ») révoqué`)
    return 'created' as const
  })
}

// ---------------------------------------------------------------------------------------------------
// Listes d'IP par organisation (S14) — chemin de reprise E8

export interface IpEntryRow {
  id: string
  cidr: string
  label: string
  expires_at: Date | null
  created_by: string
  created_at: Date
}

/** Normalise une plage (adresse seule → /32 ou /128). Les bits d'hôte non nuls sont refusés par PostgreSQL. */
export function normalizeCidr(value: string): string {
  try {
    const [addr, bits] = parseCidr(value)
    return `${addr.toString()}/${bits}`
  } catch (error) {
    if (error instanceof CidrError) throw new CliError(error.message)
    throw error
  }
}

export async function listIpEntries(pool: Pool, org: OrgRow): Promise<IpEntryRow[]> {
  const res = await pool.query<IpEntryRow>(
    `select id, cidr::text as cidr, label, expires_at, created_by, created_at from rmm.ip_allowlist_entries where organization_id = $1 order by cidr, id`,
    [org.id],
  )
  return res.rows
}

export async function addIpEntry(ctx: CliContext, org: OrgRow, cidrText: string, label: string, expiresInDays: number | null): Promise<Outcome> {
  const cidr = normalizeCidr(cidrText)
  const cleanLabel = label.trim()
  if (!cleanLabel || [...cleanLabel].length > 200 || /\p{Cc}/u.test(cleanLabel)) throw new CliError("libellé de l'entrée : 1 à 200 caractères imprimables")
  if (expiresInDays !== null && (!Number.isInteger(expiresInDays) || expiresInDays < 1 || expiresInDays > 3650)) throw new CliError('expiration : de 1 à 3650 jours')
  return inTransaction(ctx.dataPool, async (client) => {
    let existing
    try {
      existing = await client.query<{ id: string }>(`select id from rmm.ip_allowlist_entries where organization_id = $1 and cidr = $2::cidr`, [org.id, cidr])
    } catch (error) {
      if ((error as { code?: string }).code === '22P02') throw new CliError(`plage CIDR invalide « ${cidrText} » (bits d'hôte non nuls ? ex. 192.0.2.0/24)`)
      throw error
    }
    if (existing.rows[0]) {
      ctx.report('existing', `entrée ${cidr} déjà dans la liste de ${org.slug}`)
      return 'existing' as const
    }
    const count = await client.query<{ n: string }>(`select count(*) as n from rmm.ip_allowlist_entries where organization_id = $1`, [org.id])
    if (Number(count.rows[0]?.n ?? 0) >= 1000) throw new CliError('au plus 1000 entrées par organisation')
    const res = await client.query<IpEntryRow>(
      `insert into rmm.ip_allowlist_entries (id, organization_id, cidr, label, expires_at, created_by)
       values ($1, $2, $3::cidr, $4, case when $5::int is null then null else now() + make_interval(days => $5::int) end, $6)
       returning id, cidr::text as cidr, label, expires_at, created_by, created_at`,
      [randomUUID(), org.id, cidr, cleanLabel, expiresInDays, CLI_ACTOR_ID],
    )
    const row = res.rows[0] as IpEntryRow
    const catchAll = cidr.endsWith('/0')
    await audit(client, ctx.reason, {
      organizationId: org.id,
      action: 'ip_allowlist.add',
      targetKind: 'ip_entry',
      targetId: row.id,
      details: { cidr: row.cidr, label: row.label, expires_at: row.expires_at ? Math.floor(row.expires_at.getTime() / 1000) : null, catch_all: catchAll },
    })
    if (catchAll) ctx.report('warning', `${cidr} ouvre la console de ${org.slug} à toute adresse (R11) : entrée auditée, à retirer dès que possible`)
    ctx.report('created', `entrée ${row.cidr} (« ${row.label} ») ajoutée à la liste de ${org.slug}`)
    return 'created' as const
  })
}

export async function removeIpEntry(ctx: CliContext, org: OrgRow, cidrText: string): Promise<Outcome> {
  const cidr = normalizeCidr(cidrText)
  return inTransaction(ctx.dataPool, async (client) => {
    const res = await client.query<{ id: string; cidr: string }>(
      `delete from rmm.ip_allowlist_entries where organization_id = $1 and cidr = $2::cidr returning id, cidr::text as cidr`,
      [org.id, cidr],
    )
    const row = res.rows[0]
    if (!row) {
      ctx.report('existing', `aucune entrée ${cidr} dans la liste de ${org.slug}`)
      return 'existing' as const
    }
    await audit(client, ctx.reason, { organizationId: org.id, action: 'ip_allowlist.delete', targetKind: 'ip_entry', targetId: row.id, details: { cidr: row.cidr } })
    ctx.report('created', `entrée ${row.cidr} retirée de la liste de ${org.slug}`)
    return 'created' as const
  })
}

/** Vide la liste de l'organisation : elle redevient non restreinte (reprise E8). */
export async function clearIpEntries(ctx: CliContext, org: OrgRow): Promise<number> {
  return inTransaction(ctx.dataPool, async (client) => {
    const res = await client.query<{ cidr: string }>(`delete from rmm.ip_allowlist_entries where organization_id = $1 returning cidr::text as cidr`, [org.id])
    if (res.rows.length === 0) {
      ctx.report('existing', `la liste de ${org.slug} est déjà vide (organisation non restreinte)`)
      return 0
    }
    const removed = res.rows.map((r) => r.cidr).sort()
    await audit(client, ctx.reason, { organizationId: org.id, action: 'ip_allowlist.clear', targetKind: 'organization', targetId: org.id, details: { removed } })
    ctx.report('created', `liste de ${org.slug} vidée (${removed.length} entrée(s) : ${removed.join(', ')}) — organisation non restreinte`)
    return removed.length
  })
}

// ---------------------------------------------------------------------------------------------------

export function describeError(error: unknown): string {
  if (error instanceof CliError || error instanceof SecretError) return error.message
  const body = (error as { body?: { code?: string; message?: string } } | null)?.body
  if (body?.code || body?.message) return `${body.code ?? ''}${body.code && body.message ? ' — ' : ''}${body.message ?? ''}`
  return error instanceof Error ? error.message : String(error)
}
