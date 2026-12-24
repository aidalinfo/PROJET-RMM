// Reprise des tables Better Auth restées dans `rmm` par deploy/compose/postgres/roles.sql (issue #300) :
// seules les tables historiques, sans code ajouté, passent dans le schéma de la console.
//
// Le rôle du job ne peut ni créer de rôle ni de base : ce test joue le bloc de roles.sql, tel quel, sur les
// VRAIES tables de Better Auth, en ne remplaçant que ses trois constantes (schémas et propriétaire). Les
// rôles, les droits et le fichier entier sont éprouvés par deploy/compose/postgres/test-roles.sh.
import { randomBytes } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { getMigrations } from 'better-auth/db/migration'
import pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { buildAuthOptions } from '../../server/lib/auth'
import { ensureBillingConstraints } from '../../server/lib/billing'
import { createMemoryMailer } from '../../server/lib/mailer'
import { authTableNames } from '../../server/scripts/migrate'
import { BASE_URL } from './helpers'

/** Tables que la console créait avant le schéma `auth` (commit 6013081, ADR 0013). Liste close. */
const HISTORICAL = ['user', 'session', 'account', 'verification', 'organization', 'member', 'invitation', 'twoFactor', 'jwks', 'subscription', 'billingEvent'].sort()

const RUN = randomBytes(3).toString('hex')
const URL_DB = process.env.DATABASE_URL as string
const ROLES_SQL = readFileSync(fileURLToPath(new URL('../../../../deploy/compose/postgres/roles.sql', import.meta.url)), 'utf8')
const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }

let admin: pg.Pool
let owner = ''
const schemas: string[] = []

function optionsFor(pool: pg.Pool) {
  return buildAuthOptions({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })
}

/** Bloc de roles.sql, sur les schémas d'un scénario. */
function relocationBlock(src: string, dst: string): string {
  const block = /-- >>> tables Better Auth historiques\n([\s\S]*?)-- <<< tables Better Auth historiques/.exec(ROLES_SQL)?.[1]
  if (!block) throw new Error('roles.sql : bloc des tables Better Auth historiques introuvable')
  const sql = block
    .replace("src CONSTANT text := 'rmm'", `src CONSTANT text := '${src}'`)
    .replace("dst CONSTANT text := 'auth'", `dst CONSTANT text := '${dst}'`)
    .replace("dst_owner CONSTANT text := 'rmm'", `dst_owner CONSTANT text := '${owner}'`)
  // Un nom écrit en dur ferait porter le bloc sur les vrais schémas de la base du job.
  expect(sql).not.toMatch(/'(rmm|auth)'|\b(rmm|auth)\./)
  return sql
}

/** Joue le bloc comme roles.sql : une transaction, `search_path` figé. Rend les messages émis. */
async function relocate(src: string, dst: string): Promise<string[]> {
  const client = await admin.connect()
  const messages: string[] = []
  const listen = (notice: { message?: string }) => messages.push(notice.message ?? '')
  client.on('notice', listen)
  try {
    await client.query('begin')
    await client.query('set local search_path = pg_catalog, pg_temp')
    await client.query(relocationBlock(src, dst))
    await client.query('commit')
    return messages
  } catch (error) {
    await client.query('rollback')
    throw error
  } finally {
    client.off('notice', listen)
    client.release()
  }
}

async function tablesOf(schema: string): Promise<string[]> {
  const res = await admin.query<{ t: string }>(`select tablename as t from pg_tables where schemaname = $1`, [schema])
  return res.rows.map((r) => r.t).sort()
}

/** Installation ancienne : les tables historiques, créées par Better Auth dans le schéma de rmm-server. */
async function legacyInstall(label: string): Promise<{ src: string; dst: string }> {
  const names = { src: `r${RUN}_${label}_rmm`, dst: `r${RUN}_${label}_auth` }
  schemas.push(names.src, names.dst)
  await admin.query(`create schema ${names.src}`)
  const pool = new pg.Pool({ connectionString: URL_DB, max: 2, options: `-c search_path=${names.src}` })
  try {
    const { runMigrations } = await getMigrations(optionsFor(pool))
    await runMigrations()
    await ensureBillingConstraints(pool)
  } finally {
    await pool.end()
  }
  for (const table of await tablesOf(names.src)) {
    if (!HISTORICAL.includes(table)) await admin.query(`drop table ${names.src}."${table}" cascade`)
  }
  await admin.query(`create table ${names.src}.machines (id uuid primary key, organization_id text not null)`)
  await admin.query(`insert into ${names.src}."user" ("id", "name", "email", "emailVerified", "createdAt", "updatedAt") values ('u1', 'Ancien', 'ancien@schema.example', true, now(), now())`)
  return names
}

beforeAll(async () => {
  admin = new pg.Pool({ connectionString: URL_DB, max: 2 })
  owner = (await admin.query<{ u: string }>('select current_user as u')).rows[0]?.u ?? ''
})

afterAll(async () => {
  for (const schema of schemas) await admin.query(`drop schema if exists ${schema} cascade`)
  await admin?.end()
})

describe('roles.sql : tables Better Auth restées dans rmm', () => {
  it('la liste est close : les tables historiques, toutes encore connues de la console', () => {
    const list = /known CONSTANT text\[\] := ARRAY\[([^\]]*)\]/.exec(ROLES_SQL)?.[1] ?? ''
    expect([...list.matchAll(/'([^']+)'/g)].map((m) => m[1]).sort()).toEqual(HISTORICAL)
    expect(authTableNames(optionsFor(admin))).toEqual(expect.arrayContaining(HISTORICAL))
  })

  it('installation ancienne : toutes les tables historiques déplacées, données comprises, puis plus rien à faire', async () => {
    const { src, dst } = await legacyInstall('old')
    expect(await relocate(src, dst)).toHaveLength(HISTORICAL.length)
    expect(await tablesOf(dst)).toEqual(HISTORICAL)
    expect(await tablesOf(src)).toEqual(['machines'])
    expect((await admin.query(`select 1 from ${dst}."user" where id = 'u1'`)).rowCount).toBe(1)
    // Installation à jour : aucun message, aucun changement.
    expect(await relocate(src, dst)).toEqual([])
    expect(await tablesOf(dst)).toEqual(HISTORICAL)
    expect(await tablesOf(src)).toEqual(['machines'])
  })

  it('table récente de la console créée d’avance dans rmm : laissée en place, avec un avertissement', async () => {
    const { src, dst } = await legacyInstall('trap')
    await admin.query(`create table ${src}."structureOnboarding" (id text primary key, "userId" text, status text)`)
    const messages = await relocate(src, dst)
    expect(messages.filter((m) => m.includes('table inattendue « structureOnboarding »'))).toHaveLength(1)
    expect(await tablesOf(dst)).toEqual(HISTORICAL)
    expect(await tablesOf(src)).toEqual(['machines', 'structureOnboarding'])
  })

  it('table historique qui porte un déclencheur : refus qui le nomme, rien de modifié', async () => {
    const { src, dst } = await legacyInstall('trigger')
    await admin.query(`create function ${src}.espion() returns trigger language plpgsql as 'begin return null; end'`)
    await admin.query(`create trigger piege after delete on ${src}."verification" execute function ${src}.espion()`)
    const before = await tablesOf(src)
    await expect(relocate(src, dst)).rejects.toMatchObject({
      message: expect.stringMatching(/« verification ».*trigger piege.*Rien n'a été modifié/),
      hint: expect.stringMatching(/"verification" was not moved.*trigger piege.*Nothing was changed/),
    })
    expect(await tablesOf(src)).toEqual(before)
    expect((await admin.query('select 1 from pg_namespace where nspname = $1', [dst])).rowCount).toBe(0)
  })
})
