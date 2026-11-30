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
import {
  AmbiguousAuthTablesError,
  authTableNames,
  authTableShapes,
  checkAuthTableShape,
  ForeignAuthTableError,
  LEGACY_AUTH_SCHEMAS,
  migrate,
} from '../../server/scripts/migrate'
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

async function columnsOf(schema: string, table: string): Promise<string[]> {
  const res = await admin.query<{ c: string }>(
    `select column_name as c from information_schema.columns where table_schema = $1 and table_name = $2 order by ordinal_position`,
    [schema, table],
  )
  return res.rows.map((r) => r.c)
}

async function schemaExists(schema: string): Promise<boolean> {
  return ((await admin.query(`select 1 from pg_namespace where nspname = $1`, [schema])).rowCount ?? 0) > 0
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
  it('la liste couvre les plugins de la console (organisation, 2FA, jwks, facturation, fournisseur OAuth du MCP)', () => {
    const oauthProvider = ['oauthClient', 'oauthAccessToken', 'oauthRefreshToken', 'oauthConsent', 'oauthResource', 'oauthClientResource', 'oauthClientAssertion']
    for (const t of ['user', 'session', 'account', 'verification', 'organization', 'member', 'invitation', 'twoFactor', 'jwks', 'subscription', 'billingEvent', ...oauthProvider]) {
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
    // Seconde copie de même forme (une copie étrangère serait refusée comme telle, voir plus bas).
    await admin.query(`create table ${sc.rmm}."user" (like ${sc.pub}."user" including all)`)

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

describe('forme des tables Better Auth', () => {
  it('colonnes exigées : celles que getMigrations ne saurait pas ajouter seul à une table peuplée', () => {
    const shapes = authTableShapes(optionsFor(admin))
    const mandatory = (table: string) => (shapes.get(table) ?? []).filter((c) => c.mandatory).map((c) => c.column)
    expect(mandatory('user').sort()).toEqual(['email', 'id', 'name'])
    // `role` a un défaut (« member ») ; `createdAt` n'en a pas : exigée.
    expect(mandatory('member').sort()).toEqual(['createdAt', 'id', 'organizationId', 'userId'])
    // Facultatives ou à défaut que Better Auth pose seul : peuvent manquer à une ancienne table.
    for (const column of ['emailVerified', 'createdAt', 'image', 'role']) expect(mandatory('user')).not.toContain(column)
    expect(shapes.get('user')?.find((c) => c.column === 'emailVerified')?.types).toEqual(['bool'])
  })

  it('colonne inconnue NOT NULL sans défaut : écart ; avec défaut ou facultative : tolérée', () => {
    const expected = authTableShapes(optionsFor(admin)).get('verification') ?? []
    const base = [
      { column: 'id', type: 'text', notNull: true, hasDefault: false },
      { column: 'identifier', type: 'text', notNull: true, hasDefault: false },
      { column: 'value', type: 'text', notNull: true, hasDefault: false },
      { column: 'expiresAt', type: 'timestamptz', notNull: true, hasDefault: false },
    ]
    expect(checkAuthTableShape('verification', 'public', expected, base)).toBeNull()
    const tolerated = [...base, { column: 'note', type: 'text', notNull: false, hasDefault: false }, { column: 'n', type: 'int4', notNull: true, hasDefault: true }]
    expect(checkAuthTableShape('verification', 'public', expected, tolerated)).toBeNull()
    expect(checkAuthTableShape('verification', 'public', expected, [...base, { column: 'owner', type: 'text', notNull: true, hasDefault: false }])).toEqual({
      table: 'verification',
      schema: 'public',
      missing: [],
      wrongType: [],
      unknownRequired: ['owner'],
    })
  })
})

describe('base partagée : table homonyme d\'un autre logiciel', () => {
  it('table « user » étrangère dans public : refus nommant table, schéma et colonnes, rien de modifié', async () => {
    const sc = scenario('foreign_user')
    await admin.query(`create schema ${sc.pub}`)
    await admin.query(`create table ${sc.pub}."user" ("id" serial primary key, "login" text not null, "password_hash" text not null)`)
    await admin.query(`insert into ${sc.pub}."user" ("login", "password_hash") values ('autre-logiciel', 'x')`)

    const error = await sc.run().then(
      () => null,
      (e: unknown) => e,
    )
    expect(error).toBeInstanceOf(ForeignAuthTableError)
    const foreign = error as ForeignAuthTableError
    expect(foreign.mismatches).toEqual([
      { table: 'user', schema: sc.pub, missing: ['name', 'email'], wrongType: ['id (int4)'], unknownRequired: ['login', 'password_hash'] },
    ])
    expect(foreign.message).toContain(`${sc.pub}."user"`)
    expect(foreign.message).toContain('colonnes manquantes : name, email')
    expect(foreign.message).toContain('base PostgreSQL dédiée')
    // Rien de touché : la table étrangère est en place, intacte ; ni schéma cible ni table Better Auth.
    expect(await columnsOf(sc.pub, 'user')).toEqual(['id', 'login', 'password_hash'])
    expect((await admin.query(`select "login" from ${sc.pub}."user"`)).rows).toEqual([{ login: 'autre-logiciel' }])
    expect(await tablesOf(sc.pub)).toEqual(['user'])
    expect(await schemaExists(sc.target)).toBe(false)
  })

  it('une seule table étrangère parmi de vraies tables Better Auth : aucune n\'est déplacée', async () => {
    const sc = scenario('foreign_mixed')
    await legacyMigrate(sc.pub)
    // « member » remplacée par celle d'un autre logiciel : bons noms de colonnes, mauvais types.
    await admin.query(`drop table ${sc.pub}."member" cascade`)
    await admin.query(
      `create table ${sc.pub}."member" ("id" integer primary key, "organizationId" integer not null, "userId" integer not null, "role" text not null, "createdAt" timestamptz not null)`,
    )

    await expect(sc.run()).rejects.toThrow(`${sc.pub}."member" (types incompatibles : id (int4), organizationId (int4), userId (int4))`)
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.pub))
    expect(await columnsOf(sc.pub, 'member')).toEqual(['id', 'organizationId', 'userId', 'role', 'createdAt'])
    expect(await schemaExists(sc.target)).toBe(false)
  })

  it('vraies tables avec des colonnes en plus (autre version, ajout local) : déplacées comme avant', async () => {
    const sc = scenario('extra_columns')
    await legacyMigrate(sc.pub)
    await admin.query(`alter table ${sc.pub}."user" add column "nickname" text`)
    await admin.query(`alter table ${sc.pub}."session" add column "legacyFlag" boolean not null default false`)

    const result = await sc.run()
    expect(result.moved.map((m) => m.table).sort()).toEqual(tables)
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.target))
    expect(await columnsOf(sc.target, 'user')).toContain('nickname')
    expect(await columnsOf(sc.target, 'session')).toContain('legacyFlag')
  })

  it('vraies tables d\'une version antérieure (colonnes ajoutées depuis par Better Auth) : déplacées puis complétées', async () => {
    const sc = scenario('older_version')
    await legacyMigrate(sc.pub)
    await admin.query(
      `insert into ${sc.pub}."user" ("id", "name", "email", "emailVerified", "createdAt", "updatedAt") values ('u-old', 'Ancienne', 'ancienne@schema.example', true, now(), now())`,
    )
    // Colonnes absentes d'une ancienne table : facultatives (image, plugin admin, plugin organisation) ou
    // obligatoires à défaut que getMigrations pose seul (emailVerified).
    await admin.query(`alter table ${sc.pub}."user" drop column "image", drop column "role", drop column "emailVerified"`)
    await admin.query(`alter table ${sc.pub}."session" drop column "activeOrganizationId"`)

    const result = await sc.run()
    expect(result.moved.map((m) => m.table).sort()).toEqual(tables)
    expect(result.altered.sort()).toEqual(['session', 'user'])
    expect(await locations([sc.target, sc.pub, sc.rmm])).toEqual(allIn(sc.target))
    expect(await columnsOf(sc.target, 'user')).toEqual(expect.arrayContaining(['image', 'role', 'emailVerified']))
    expect(await columnsOf(sc.target, 'session')).toContain('activeOrganizationId')
    expect((await admin.query(`select "email", "emailVerified" from ${sc.target}."user"`)).rows).toEqual([
      { email: 'ancienne@schema.example', emailVerified: false },
    ])
    expect(await sc.run()).toEqual({ created: [], altered: [], moved: [] })
  })
})
