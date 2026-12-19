// Conservation côté console (issue #234), sur PostgreSQL réel : résiliation par l'opérateur (organisation
// interne refusée, double résiliation refusée, annulation), organisation fermée à ses membres, puis
// suppression de l'organisation et des comptes qui n'appartiennent à aucune autre organisation, une fois
// les données du parc supprimées par rmm-server. La facturation (`subscription`, `billingEvent`, client
// Stripe) n'est jamais supprimée ; les comptes multi-organisations, administrateurs de l'instance et
// porteurs d'un client Stripe sont gardés. Mode test : rien n'est supprimé. Idempotence. Méta-test : chaque
// table Better Auth a un sort de conservation déclaré (AUTH_TABLE_FATES).
import { randomBytes, randomUUID } from 'node:crypto'

import pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { AUTH_TABLE_FATES, cancelContractEnd, ContractError, createClosedOrganizationReader, endContract, findContract, runConsoleRetention, type RetentionConfig } from '../../server/lib/conservation'
import { AUTH_SCHEMA, createPool } from '../../server/lib/db'
import { createMemoryMailer } from '../../server/lib/mailer'
import { migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client } from './helpers'
import { applyRmmMigrations } from './rmm-migrations'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Conserv-${randomBytes(9).toString('base64url')}!3`
const CONFIG: RetentionConfig = { historyDays: 365, contractPurgeDays: 30, dryRun: false }

let pool: pg.Pool
let dataPool: pg.Pool
let auth: Auth
const audit = createMemoryAuditSink()
const users: Record<string, string> = {}
const orgs: Record<string, string> = {}
const email = (key: string) => `${key}-${RUN}@conservation.example`
const deps = () => ({ authPool: pool, dataPool, audit })
const cli = { kind: 'system' as const, system: 'cli' }

async function ensureUser(key: string, role = 'user'): Promise<string> {
  const ctx = await auth.$context
  const created = await ctx.internalAdapter.createUser({ email: email(key), name: key, emailVerified: true, role }, { method: 'admin' })
  await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
  return created.id
}

async function count(sql: string, params: unknown[]): Promise<number> {
  const res = await pool.query<{ n: string }>(`select count(*) as n from ${sql}`, params)
  return Number(res.rows[0]?.n ?? 0)
}

/** Empreinte du contenu de chaque table du schéma `auth` et des fins de contrat : une ligne modifiée, ajoutée
 * ou supprimée change l'empreinte de sa table. */
async function fingerprint(): Promise<Record<string, string>> {
  const tables = await pool.query<{ t: string }>(`select tablename as t from pg_catalog.pg_tables where schemaname = $1 order by 1`, [AUTH_SCHEMA])
  const out: Record<string, string> = {}
  for (const { t } of tables.rows) {
    const res = await pool.query<{ h: string | null; n: string }>(`select md5(coalesce(string_agg(x::text, '|' order by x::text), '')) as h, count(*) as n from "${t.replaceAll('"', '""')}" x`)
    out[t] = `${res.rows[0]?.n}:${res.rows[0]?.h}`
  }
  const contracts = await dataPool.query<{ h: string | null }>(`select md5(coalesce(string_agg(x::text, '|' order by x::text), '')) as h from rmm.organization_contracts x`)
  out['rmm.organization_contracts'] = contracts.rows[0]?.h ?? ''
  return out
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  dataPool = new pg.Pool({ connectionString: url, max: 2 })
  await applyRmmMigrations(dataPool)
  const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
  auth = createAuth({ config, pool, dataPool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })

  users.owner = await ensureUser('owner')
  users.shared = await ensureUser('shared')
  users.instanceAdmin = await ensureUser('instance-admin', 'admin')
  users.payer = await ensureUser('payer')
  users.other = await ensureUser('other')
  const create = async (slug: string, owner: string, metadata: Record<string, unknown>) => {
    const org = await auth.api.createOrganization({ body: { name: slug, slug, userId: users[owner], metadata } })
    if (!org) throw new Error(`organisation ${slug} non créée`)
    return org.id
  }
  orgs.x = await create(`resiliee-${RUN}`, 'owner', { rmm: { kind: 'client' } })
  orgs.y = await create(`gardee-${RUN}`, 'other', { rmm: { kind: 'client' } })
  orgs.i = await create(`interne-c-${RUN}`, 'other', { rmm: { kind: 'internal', billing: 'free' } })
  for (const key of ['shared', 'instanceAdmin', 'payer']) await auth.api.addMember({ body: { userId: users[key] as string, role: 'admin', organizationId: orgs.x as string } })
  await auth.api.addMember({ body: { userId: users.shared as string, role: 'technician', organizationId: orgs.y as string } })
  await pool.query(`update "organization" set "stripeCustomerId" = $2 where "id" = $1`, [orgs.x, `cus_x_${RUN}`])
  await pool.query(`update "user" set "stripeCustomerId" = $2 where "id" = $1`, [users.payer, `cus_payer_${RUN}`])
  await pool.query(
    `insert into "subscription" ("id", "plan", "referenceId", "stripeCustomerId", "stripeSubscriptionId", "status", "seats", "cancelAtPeriodEnd")
     values ($1, 'standard', $2, $3, $4, 'canceled', 2, false)`,
    [`sub-${RUN}`, orgs.x, `cus_x_${RUN}`, `sub_stripe_${RUN}`],
  )
  await pool.query(`insert into "billingEvent" ("id", "type", "receivedAt") values ($1, 'invoice.paid', now())`, [`evt_${RUN}`])
  // Contrat signé de l'organisation résiliée (issue #253) : l'archive doit lui SURVIVRE.
  await pool.query(
    `insert into "structureContractArchive" ("id", "onboardingId", "organizationId", "siren", "companyName", "signedPdf", "signedSha256", "auditPdf", "auditSha256", "createdAt")
     values ($1, $2, $3, '552032534', 'Résiliée', 'JVBERi0=', 'aa', 'JVBERi0=', 'bb', now())`,
    [`arc_${RUN}`, `onb_${RUN}`, orgs.x],
  )
})

afterAll(async () => {
  if (pool) {
    const orgIds = Object.values(orgs)
    const userIds = Object.values(users)
    await pool.query(`delete from "structureContractArchive" where "id" = $1`, [`arc_${RUN}`])
    await pool.query(`delete from "subscription" where "id" = $1`, [`sub-${RUN}`])
    await pool.query(`delete from "billingEvent" where "id" = $1`, [`evt_${RUN}`])
    await pool.query(`delete from "invitation" where "organizationId" = any($1)`, [orgIds])
    await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [orgIds, userIds])
    await pool.query(`delete from "organization" where "id" = any($1)`, [orgIds])
    await pool.query(`delete from "session" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "account" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
    await pool.end()
  }
  if (dataPool) {
    await dataPool.query(`delete from rmm.organization_contracts where organization_id = any($1)`, [Object.values(orgs)])
    await dataPool.end()
  }
})

describe('chaque table Better Auth a une durée de conservation', () => {
  it('AUTH_TABLE_FATES couvre exactement les tables du schéma auth (garde-fou : liste d’attente, formulaires…)', async () => {
    const res = await pool.query<{ t: string }>(`select tablename as t from pg_catalog.pg_tables where schemaname = $1 order by 1`, [AUTH_SCHEMA])
    expect(res.rows.map((r) => r.t).sort()).toEqual(Object.keys(AUTH_TABLE_FATES).sort())
  })
})

describe('résiliation par l’opérateur de l’instance', () => {
  it('l’organisation interne ne se résilie pas', async () => {
    await expect(endContract(deps(), { organizationId: orgs.i as string, actor: cli, purgeDays: 30 })).rejects.toMatchObject({ code: 'INTERNAL_ORGANIZATION' })
  })

  it('résiliée : fermée tout de suite, échéance à J+30, auditée ; deux fois : refusé ; annulable', async () => {
    const now = new Date()
    const contract = await endContract(deps(), { organizationId: orgs.x as string, actor: cli, purgeDays: 30, reason: 'test', now })
    expect(contract.purgeDueAt.getTime() - contract.endedAt.getTime()).toBe(30 * 86_400_000)
    expect(contract.endedBy).toBe('system:cli')
    expect(audit.entries.at(-1)).toMatchObject({ action: 'organization.contract_ended', organizationId: null, target: { type: 'organization', id: orgs.x } })
    const reader = createClosedOrganizationReader(dataPool)
    expect(await reader.isClosed(orgs.x as string)).toBe(true)
    expect(await reader.isClosed(orgs.y as string)).toBe(false)
    await expect(endContract(deps(), { organizationId: orgs.x as string, actor: cli, purgeDays: 30 })).rejects.toBeInstanceOf(ContractError)

    await cancelContractEnd(deps(), { organizationId: orgs.x as string, actor: cli })
    expect(await reader.isClosed(orgs.x as string)).toBe(false)
    expect(audit.entries.at(-1)?.action).toBe('organization.contract_end_cancelled')
    await expect(cancelContractEnd(deps(), { organizationId: orgs.x as string, actor: cli })).rejects.toMatchObject({ code: 'NOT_ENDED' })

    await endContract(deps(), { organizationId: orgs.x as string, actor: cli, purgeDays: 30 })
  })

  it('un membre ne peut plus rendre active l’organisation résiliée ; l’autre reste ouverte', async () => {
    const shared = new Client(auth)
    await shared.signIn(email('shared'), PASSWORD)
    const refused = await shared.post('/organization/set-active', { organizationId: orgs.x })
    expect(refused.status).toBe(403)
    expect(refused.json.code).toBe('ORGANIZATION_CLOSED')
    expect((await shared.post('/organization/set-active', { organizationId: orgs.y })).status).toBe(200)
  })
})

describe('suppression à l’échéance', () => {
  it('rien n’est fait côté comptes tant que rmm-server n’a pas supprimé le parc', async () => {
    const report = await runConsoleRetention({ ...deps(), config: CONFIG })
    expect(report?.organizations.map((o) => o.organizationId) ?? []).not.toContain(orgs.x)
    expect(await count(`"organization" where "id" = $1`, [orgs.x])).toBe(1)
  })

  it('mode test : simulation pure, aucune ligne modifiée, résumé de ce qui serait supprimé au journal', async () => {
    await dataPool.query(`update rmm.organization_contracts set purge_due_at = now(), data_purged_at = now() where organization_id = $1`, [orgs.x])
    // Une session expirée depuis plus d'un an et une vérification expirée : le mode test les compte.
    const oldSession = randomUUID()
    await pool.query(
      `insert into "session" ("id", "token", "userId", "expiresAt", "createdAt", "updatedAt", "activeOrganizationId")
       values ($1, $2, $3, now() - interval '400 days', now() - interval '407 days', now(), $4)`,
      [oldSession, `tok-${oldSession}`, users.owner, orgs.x],
    )
    const oldVerification = randomUUID()
    await pool.query(`insert into "verification" ("id", "identifier", "value", "expiresAt", "createdAt", "updatedAt") values ($1, $2, 'x', now() - interval '1 hour', now(), now())`, [oldVerification, `dry-${RUN}`])

    const before = await fingerprint()
    const auditBefore = audit.entries.length
    const report = await runConsoleRetention({ ...deps(), config: { ...CONFIG, dryRun: true } })
    expect(await fingerprint()).toEqual(before)

    const x = report?.organizations.find((o) => o.organizationId === orgs.x)
    expect(x).toMatchObject({ usersDeleted: 1, usersKept: 3, alreadyGone: false })
    expect(x?.rows).toMatchObject({ organization: 1, member: 4 })
    expect(x?.accountRows).toMatchObject({ user: 1 })
    expect(x?.accountRows.account).toBeGreaterThanOrEqual(1)
    expect(report?.expiredSessions).toBeGreaterThanOrEqual(1)
    expect(report?.expiredVerifications).toBeGreaterThanOrEqual(1)
    // Résumé au journal : ce qui serait supprimé, en compteurs et identifiants.
    const summary = audit.entries.slice(auditBefore).find((e) => e.action === 'instance.retention.purge')
    expect(summary?.target.id).toBe('dry_run')
    expect(summary?.details).toMatchObject({ process: 'console', dryRun: 'true', usersDeleted: expect.stringMatching(/^[1-9]/) })
    expect(summary?.details.organizations).toContain(orgs.x)
    expect(Number(summary?.details.organizationRows)).toBeGreaterThanOrEqual(5)
    expect(audit.entries.slice(auditBefore).some((e) => e.action === 'organization.purged')).toBe(false)
    await pool.query(`delete from "session" where "id" = $1`, [oldSession])
    await pool.query(`delete from "verification" where "id" = $1`, [oldVerification])
    expect(await count(`"organization" where "id" = $1`, [orgs.x])).toBe(1)
    expect(await count(`"user" where "id" = $1`, [users.owner])).toBe(1)
    expect((await findContract(dataPool, orgs.x as string))?.accountsPurgedAt).toBeNull()
  })

  it('supprime l’organisation et ses comptes orphelins, garde la facturation et les comptes à garder', async () => {
    const report = await runConsoleRetention({ ...deps(), config: CONFIG })
    expect(report?.errors).toBe(0)
    expect(report?.organizations.find((o) => o.organizationId === orgs.x)).toMatchObject({ usersDeleted: 1, usersKept: 3, alreadyGone: false })

    expect(await count(`"organization" where "id" = $1`, [orgs.x])).toBe(0)
    expect(await count(`"member" where "organizationId" = $1`, [orgs.x])).toBe(0)
    // Membre de la seule organisation résiliée : compte, identifiants et sessions supprimés.
    expect(await count(`"user" where "id" = $1`, [users.owner])).toBe(0)
    expect(await count(`"account" where "userId" = $1`, [users.owner])).toBe(0)
    // Gardés : membre d'une autre organisation (appartenance conservée là), administrateur de l'instance,
    // porteur d'un client Stripe.
    for (const key of ['shared', 'instanceAdmin', 'payer']) expect(await count(`"user" where "id" = $1`, [users[key]]), key).toBe(1)
    expect(await count(`"member" where "userId" = $1 and "organizationId" = $2`, [users.shared, orgs.y])).toBe(1)
    expect(await count(`"session" where "activeOrganizationId" = $1`, [orgs.x])).toBe(0)
    // Facturation : jamais supprimée ; le client Stripe de l'organisation est détaché, pas perdu.
    expect(await count(`"subscription" where "id" = $1 and "referenceId" = $2`, [`sub-${RUN}`, orgs.x])).toBe(1)
    expect(await count(`"billingEvent" where "id" = $1`, [`evt_${RUN}`])).toBe(1)
    expect(await count(`"user" where "id" = $1 and "stripeCustomerId" = $2`, [users.payer, `cus_payer_${RUN}`])).toBe(1)
    const contract = await findContract(dataPool, orgs.x as string)
    expect(contract?.stripeCustomerId).toBe(`cus_x_${RUN}`)
    expect(contract?.accountsPurgedAt).not.toBeNull()
    const purged = audit.entries.filter((e) => e.action === 'organization.purged' && e.target.id === orgs.x)
    expect(purged).toHaveLength(1)
    expect(JSON.stringify(purged[0])).not.toContain('@conservation.example')
    // L'autre organisation est intacte.
    expect(await count(`"organization" where "id" = $1`, [orgs.y])).toBe(1)
  })

  it('contrat signé : l’archive survit à l’organisation (J+30), conservée 5 ans après la fin du contrat, puis supprimée', async () => {
    // Elle a survécu à la suppression de l'organisation et de ses comptes, avec sa fin de conservation posée.
    expect(await count(`"organization" where "id" = $1`, [orgs.x])).toBe(0)
    const kept = await pool.query<{ retainUntil: Date }>(`select "retainUntil" from "structureContractArchive" where "id" = $1`, [`arc_${RUN}`])
    expect(kept.rows).toHaveLength(1)
    const contract = await findContract(dataPool, orgs.x as string)
    const expected = new Date(contract?.endedAt as Date)
    expected.setUTCFullYear(expected.getUTCFullYear() + 5)
    expect(Math.abs((kept.rows[0]?.retainUntil as Date).getTime() - expected.getTime())).toBeLessThan(2 * 86_400_000)
    // Aucune route ne la sert : seule la purge de la console la supprime, à l'échéance.
    expect(AUTH_TABLE_FATES.structureContractArchive).toBe('archive')

    // Conservation non échue : le mode test et la purge la gardent.
    expect((await runConsoleRetention({ ...deps(), config: { ...CONFIG, dryRun: true } }))?.expiredArchives).toBe(0)
    expect((await runConsoleRetention({ ...deps(), config: CONFIG }))?.expiredArchives).toBe(0)
    expect(await count(`"structureContractArchive" where "id" = $1`, [`arc_${RUN}`])).toBe(1)

    // Échue : comptée en mode test (sans rien supprimer), puis supprimée.
    await pool.query(`update "structureContractArchive" set "retainUntil" = now() - interval '1 day' where "id" = $1`, [`arc_${RUN}`])
    expect((await runConsoleRetention({ ...deps(), config: { ...CONFIG, dryRun: true } }))?.expiredArchives).toBeGreaterThanOrEqual(1)
    expect(await count(`"structureContractArchive" where "id" = $1`, [`arc_${RUN}`])).toBe(1)
    expect((await runConsoleRetention({ ...deps(), config: CONFIG }))?.expiredArchives).toBeGreaterThanOrEqual(1)
    expect(await count(`"structureContractArchive" where "id" = $1`, [`arc_${RUN}`])).toBe(0)
  })

  it('idempotent : relancé, le passage ne trouve plus rien', async () => {
    const before = audit.entries.filter((e) => e.action === 'organization.purged').length
    const report = await runConsoleRetention({ ...deps(), config: CONFIG })
    expect(report?.organizations.map((o) => o.organizationId) ?? []).not.toContain(orgs.x)
    expect(audit.entries.filter((e) => e.action === 'organization.purged').length).toBe(before)
  })
})

describe('historique : sessions et vérifications expirées', () => {
  it('supprime les sessions expirées depuis plus que la rétention et les vérifications expirées, rien d’autre', async () => {
    const insertSession = async (days: number) => {
      const id = randomUUID()
      await pool.query(
        `insert into "session" ("id", "token", "userId", "expiresAt", "createdAt", "updatedAt", "ipAddress")
         values ($1, $2, $3, now() - make_interval(days => $4), now() - make_interval(days => $4 + 7), now(), '192.0.2.1')`,
        [id, `tok-${id}`, users.other, days],
      )
      return id
    }
    const old = await insertSession(400)
    const recent = await insertSession(2)
    const expired = randomUUID()
    const valid = randomUUID()
    await pool.query(
      `insert into "verification" ("id", "identifier", "value", "expiresAt", "createdAt", "updatedAt")
       values ($1, $2, 'x', now() - interval '1 hour', now(), now()), ($3, $4, 'y', now() + interval '1 hour', now(), now())`,
      [expired, `test-${RUN}-1`, valid, `test-${RUN}-2`],
    )

    await runConsoleRetention({ ...deps(), config: { ...CONFIG, dryRun: true } })
    expect(await count(`"session" where "id" = $1`, [old])).toBe(1)

    const report = await runConsoleRetention({ ...deps(), config: CONFIG })
    expect(report?.expiredSessions).toBeGreaterThanOrEqual(1)
    expect(await count(`"session" where "id" = $1`, [old])).toBe(0)
    expect(await count(`"session" where "id" = $1`, [recent])).toBe(1)
    expect(await count(`"verification" where "id" = $1`, [expired])).toBe(0)
    expect(await count(`"verification" where "id" = $1`, [valid])).toBe(1)
    await pool.query(`delete from "verification" where "id" = $1`, [valid])
    expect(audit.entries.some((e) => e.action === 'instance.retention.purge' && e.details.process === 'console')).toBe(true)
  })
})
