// Schéma des tables Better Auth (server/lib/db.ts, server/scripts/migrate.ts) : toujours le schéma cible,
// quel que soit l'ordre de démarrage de rmm-server (qui crée le schéma `rmm`) et de `db:migrate`, et
// déplacé dans le schéma cible sur une instance existante dont les tables sont dans `public` ou `rmm`.
//
// Le rôle du job ne peut pas créer de base : chaque scénario joue dans des schémas qui lui sont propres
// (`<scénario>_auth`, `<scénario>_public`, `<scénario>_rmm`), passés à `migrate` à la place de `auth`,
// `public` et `rmm`. Le chemin réel (`auth`, avec le vrai schéma `rmm` des migrations Rust) est celui de
// toutes les autres suites d'intégration de la console.
import { randomBytes } from 'node:crypto'

import { getMigrations } from 'better-auth/db/migration'
import pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { buildAuthOptions, createAuth } from '../../server/lib/auth'
import { ensureBillingConstraints } from '../../server/lib/billing'
import { AUTH_SCHEMA, createPool } from '../../server/lib/db'
import { createMemoryMailer } from '../../server/lib/mailer'
import { AmbiguousAuthTablesError, authTableNames, LEGACY_AUTH_SCHEMAS, migrate } from '../../server/scripts/migrate'
import { BASE_URL } from './helpers'

const RUN = randomBytes(3).toString('hex')
const URL_DB = process.env.DATABASE_URL as string
const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }

let admin: pg.Pool
const schemasToDrop: string[] = []
const pools: pg.Pool[] = []
let tables: string[] = []

function optionsFor(pool: pg.Pool) {
  return buildAuthOptions({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })
}

/** Schémas d'un scénario, à la place de `auth`, `public` et `rmm`. */
function scenario(label: string) {
  const prefix = `s${RUN}_${label}`
  const names = { target: `${prefix}_auth`, pub: `${prefix}_public`, rmm: `${prefix}_rmm` }
  schemasToDrop.push(names.target, names.pub, names.rmm)
  return { ...names, run: () => migrate(URL_DB, { target: names.target, legacy: [names.pub, names.rmm] }) }
}

function poolOn(searchPath: string): pg.Pool {
  const pool = new pg.Pool({ connectionString: URL_DB, max: 2, options: `-c search_path=${searchPath}` })
  pools.push(pool)
  return pool
}

/** rmm-server démarre : il crée son schéma et ses tables. */
async function startServer(schema: string): Promise<void> {
  await admin.query(`create schema if not exists ${schema}`)
  await admin.query(`create table ${schema}.machines (id uuid primary key, organization_id text not null)`)
  await admin.query(`create table ${schema}.audit_log (id bigserial primary key, organization_id text)`)
}

/** Ancien `db:migrate` : tables créées dans le premier schéma du chemin de recherche. */
async function legacyMigrate(schema: string): Promise<void> {
  await admin.query(`create schema if not exists ${schema}`)
  const pool = poolOn(schema)
  const { runMigrations } = await getMigrations(optionsFor(pool))
  await runMigrations()
  await ensureBillingConstraints(pool)
}

/** Schéma de chaque table Better Auth parmi `schemas`. */
async function locations(schemas: string[]): Promise<Record<string, string[]>> {
  const res = await admin.query<{ table: string; schema: string }>(
    `select tablename as "table", schemaname as "schema" from pg_tables
      where tablename = any($1::text[]) and schemaname = any($2::text[]) order by 1, 2`,
    [tables, schemas],
  )
  const out: Record<string, string[]> = {}
  for (const r of res.rows) out[r.table] = [...(out[r.table] ?? []), r.schema]
  return out
}

function allIn(schema: string): Record<string, string[]> {
  return Object.fromEntries(tables.map((t) => [t, [schema]]))
}

async function tablesOf(schema: string): Promise<string[]> {
  const res = await admin.query<{ t: string }>(`select tablename as t from pg_tables where schemaname = $1 order by 1`, [schema])
  return res.rows.map((r) => r.t)
}

beforeAll(async () => {
  admin = new pg.Pool({ connectionString: URL_DB, max: 2 })
  tables = authTableNames(optionsFor(admin))
})

afterAll(async () => {
  await Promise.all(pools.map((p) => p.end()))
  for (const schema of schemasToDrop) await admin.query(`drop schema if exists ${schema} cascade`)
  await admin?.end()
})

describe('tables Better Auth', () => {
  it('la liste couvre les plugins de la console (organisation, 2FA, jwks, facturation)', () => {
    for (const t of ['user', 'session', 'account', 'verification', 'organization', 'member', 'invitation', 'twoFactor', 'jwks', 'subscription', 'billingEvent']) {
      expect(tables).toContain(t)
    }
  })
})

describe('valeurs de production', () => {
  it('schéma cible auth, anciens schémas public et rmm', () => {
    expect(AUTH_SCHEMA).toBe('auth')
    expect(LEGACY_AUTH_SCHEMAS).toEqual(['public', 'rmm'])
  })
})

describe("ordre de démarrage : le schéma ne dépend plus de qui passe en premier", () => {
  it('db:migrate AVANT rmm-server : tables dans le schéma cible, schéma de rmm-server intact', async () => {
    const sc = scenario('console_first')
    const first = await sc.run()
    expect(first.moved).toEqual([])
    expect(first.created.sort()).toEqual(tables)
    await startServer(sc.rmm) // rmm-server démarre ensuite
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.target))
    expect(await tablesOf(sc.rmm)).toEqual(['audit_log', 'machines'])
    // Relancé (chaque `docker compose up`) : rien à créer ni à déplacer.
    expect(await sc.run()).toEqual({ created: [], altered: [], moved: [] })
  })

  it('rmm-server AVANT db:migrate : tables dans le schéma cible, aucune dans rmm', async () => {
    const sc = scenario('server_first')
    await startServer(sc.rmm)
    const first = await sc.run()
    expect(first.moved).toEqual([])
    expect(first.created.sort()).toEqual(tables)
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.target))
    expect(await tablesOf(sc.rmm)).toEqual(['audit_log', 'machines'])
    expect(await sc.run()).toEqual({ created: [], altered: [], moved: [] })

    // À l'exécution, Better Auth lit et écrit dans le schéma cible (chemin de recherche de createPool).
    const runtime = createPool(URL_DB, 2, sc.target)
    pools.push(runtime)
    const auth = createAuth({ config, pool: runtime, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })
    const ctx = await auth.$context
    await ctx.internalAdapter.createUser({ email: `ordre-${RUN}@schema.example`, name: 'Ordre', emailVerified: true }, { method: 'admin' })
    const row = await admin.query(`select 1 from ${sc.target}."user" where "email" = $1`, [`ordre-${RUN}@schema.example`])
    expect(row.rowCount).toBe(1)
  })
})

describe('instance existante', () => {
  it('tables dans public (db:migrate passé avant rmm-server) : déplacées, données, clés et index conservés', async () => {
    const sc = scenario('legacy_public')
    await legacyMigrate(sc.pub)
    await admin.query(
      `insert into ${sc.pub}."user" ("id", "name", "email", "emailVerified", "createdAt", "updatedAt") values ('u-legacy', 'Ancien', 'ancien@schema.example', true, now(), now())`,
    )
    await admin.query(`insert into ${sc.pub}."organization" ("id", "name", "slug", "createdAt") values ('o-legacy', 'Ancienne', 'ancienne-${RUN}', now())`)
    await admin.query(`insert into ${sc.pub}."member" ("id", "organizationId", "userId", "role", "createdAt") values ('m-legacy', 'o-legacy', 'u-legacy', 'owner', now())`)
    await startServer(sc.rmm) // rmm-server a démarré ensuite
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.pub))

    const result = await sc.run()
    expect(result.moved.map((m) => m.table).sort()).toEqual(tables)
    expect(result.moved.every((m) => m.from === sc.pub)).toBe(true)
    expect(result.created).toEqual([])
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.target))
    const member = await admin.query(
      `select u."email", o."slug" from ${sc.target}."member" m
         join ${sc.target}."user" u on u."id" = m."userId" join ${sc.target}."organization" o on o."id" = m."organizationId"`,
    )
    expect(member.rows).toEqual([{ email: 'ancien@schema.example', slug: `ancienne-${RUN}` }])
    const fk = await admin.query(
      `select 1 from pg_constraint where contype = 'f' and conrelid = '${sc.target}."member"'::regclass and confrelid = '${sc.target}."organization"'::regclass`,
    )
    expect(fk.rowCount).toBeGreaterThan(0)
    // Index unique de la facturation (§11.3) déplacé avec sa table.
    const index = await admin.query(`select schemaname from pg_indexes where indexname = 'subscription_one_active_per_reference' and schemaname = any($1::text[])`, [
      [sc.target, sc.pub],
    ])
    expect(index.rows).toEqual([{ schemaname: sc.target }])
    expect(await sc.run()).toEqual({ created: [], altered: [], moved: [] })
  })

  it('tables dans rmm (rmm-server passé avant db:migrate, cas de la recette) : déplacées, tables de rmm-server en place', async () => {
    const sc = scenario('legacy_rmm')
    await startServer(sc.rmm)
    await legacyMigrate(sc.rmm)
    await admin.query(
      `insert into ${sc.rmm}."user" ("id", "name", "email", "emailVerified", "createdAt", "updatedAt") values ('u-rmm', 'Recette', 'recette@schema.example', true, now(), now())`,
    )
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.rmm))

    const result = await sc.run()
    expect(result.moved.map((m) => m.table).sort()).toEqual(tables)
    expect(result.moved.every((m) => m.from === sc.rmm)).toBe(true)
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.target))
    expect(await tablesOf(sc.rmm)).toEqual(['audit_log', 'machines'])
    expect((await admin.query(`select "email" from ${sc.target}."user"`)).rows).toEqual([{ email: 'recette@schema.example' }])
  })

  it('une table présente dans deux schémas : refus, rien de modifié', async () => {
    const sc = scenario('ambiguous')
    await legacyMigrate(sc.pub)
    await admin.query(`create schema ${sc.rmm}`)
    await admin.query(`create table ${sc.rmm}."user" ("id" text primary key)`)

    await expect(sc.run()).rejects.toBeInstanceOf(AmbiguousAuthTablesError)
    await expect(sc.run()).rejects.toThrow(`user (${sc.pub}, ${sc.rmm})`)
    const after = await locations([sc.target, sc.pub, sc.rmm])
    expect(after.user).toEqual([sc.pub, sc.rmm])
    expect(after.session).toEqual([sc.pub])
    // Transaction annulée : le schéma cible n'a même pas été créé.
    const schema = await admin.query(`select 1 from pg_namespace where nspname = $1`, [sc.target])
    expect(schema.rowCount).toBe(0)
  })
})
