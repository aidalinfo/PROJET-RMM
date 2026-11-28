// Applique le schéma de Better Auth (tables du schéma `auth`, server/lib/db.ts) sur DATABASE_URL.
//
// 1. Crée le schéma `auth` s'il manque.
// 2. Instance existante : les tables Better Auth créées avant que le schéma soit fixé sont dans `public`
//    ou dans `rmm` selon l'ordre de démarrage de la pile ; elles sont DÉPLACÉES dans `auth`
//    (`ALTER TABLE … SET SCHEMA` : données, index, contraintes et clés étrangères suivent). Une table
//    présente à deux endroits est un état que la migration ne tranche pas : elle s'arrête sans rien
//    changer et nomme les tables en cause. Les étapes 1 et 2 forment une transaction, sous verrou.
// 3. Crée les tables et colonnes manquantes (`getMigrations`), dans `auth`.
//
// Migration programmatique (`getMigrations` de `better-auth/db/migration`), plutôt que la CLI : elle tourne avec
// les seules dépendances de la console et un rôle PostgreSQL non superutilisateur. Idempotente : seules
// les tables et colonnes manquantes sont créées.

import { randomBytes } from 'node:crypto'

import type { BetterAuthOptions } from 'better-auth'
import { getAuthTables } from 'better-auth/db'
import { getMigrations } from 'better-auth/db/migration'
import type pg from 'pg'

import { createMemoryAuditSink } from '../lib/audit'
import { buildAuthOptions } from '../lib/auth'
import { ensureBillingConstraints } from '../lib/billing'
import { AUTH_SCHEMA, checkSchemaName, createPool } from '../lib/db'
import { createMemoryMailer } from '../lib/mailer'

/** Schémas où `db:migrate` créait les tables Better Auth avant que le schéma soit fixé. */
export const LEGACY_AUTH_SCHEMAS = ['public', 'rmm'] as const

/** Verrou consultatif de la migration de la console (distinct de celui de rmm-server). */
const MIGRATION_LOCK_KEY = 0x726d_6175 // « rmau » : rmm-server prend une autre clé

export class AmbiguousAuthTablesError extends Error {
  override name = 'AmbiguousAuthTablesError'
}

export interface MigrateResult {
  created: string[]
  altered: string[]
  /** Tables déplacées dans `auth` : `{ table, from }`. */
  moved: { table: string; from: string }[]
}

/**
 * Crée le schéma `auth` et y déplace les tables Better Auth `tables` restées dans `public` ou `rmm`.
 * Transactionnel : tout ou rien.
 */
export async function relocateAuthTables(
  pool: pg.Pool,
  tables: string[],
  target: string = AUTH_SCHEMA,
  legacy: readonly string[] = LEGACY_AUTH_SCHEMAS,
): Promise<MigrateResult['moved']> {
  checkSchemaName(target)
  legacy.forEach(checkSchemaName)
  const client = await pool.connect()
  try {
    await client.query('begin')
    await client.query('select pg_advisory_xact_lock($1)', [MIGRATION_LOCK_KEY])
    await client.query(`create schema if not exists ${target}`)
    const res = await client.query<{ table: string; schema: string }>(
      `select c.relname as "table", n.nspname as "schema"
         from pg_class c join pg_namespace n on n.oid = c.relnamespace
        where c.relkind in ('r', 'p') and c.relname = any($1::text[]) and n.nspname = any($2::text[])
        order by c.relname, n.nspname`,
      [tables, [target, ...legacy]],
    )
    const where = new Map<string, string[]>()
    for (const row of res.rows) where.set(row.table, [...(where.get(row.table) ?? []), row.schema])
    const ambiguous = [...where].filter(([, schemas]) => schemas.length > 1)
    if (ambiguous.length) {
      throw new AmbiguousAuthTablesError(
        `tables Better Auth présentes dans plusieurs schémas : ${ambiguous.map(([t, s]) => `${t} (${s.join(', ')})`).join(' ; ')}. ` +
          `Rien n'a été modifié. Garder la copie qui porte les données, retirer l'autre, puis relancer db:migrate ` +
          '(docs/exploitation/installation.md, schéma des tables Better Auth).',
      )
    }
    const moved: MigrateResult['moved'] = []
    for (const [table, [schema]] of where) {
      if (!schema || schema === target) continue
      await client.query(`alter table ${schema}."${table}" set schema ${target}`)
      moved.push({ table, from: schema })
    }
    await client.query('commit')
    return moved
  } catch (error) {
    await client.query('rollback')
    throw error
  } finally {
    client.release()
  }
}

/** Noms des tables de Better Auth pour ces options (plugins compris : organisation, 2FA, jwks, facturation…). */
export function authTableNames(options: BetterAuthOptions): string[] {
  return [...new Set(Object.values(getAuthTables(options)).map((t) => t.modelName))].sort()
}

/**
 * `schemas` n'est donné que par les tests : schéma cible et anciens schémas propres à un scénario, dans la
 * base partagée du job. Par défaut : `auth`, et `public` et `rmm`.
 */
export async function migrate(databaseUrl: string, schemas: { target?: string; legacy?: readonly string[] } = {}): Promise<MigrateResult> {
  const target = schemas.target ?? AUTH_SCHEMA
  const pool = createPool(databaseUrl, 2, target)
  try {
    const options = buildAuthOptions({
      // Le schéma ne dépend ni de l'URL ni du secret : valeurs jetables, jamais utilisées pour signer.
      config: { baseUrl: 'http://localhost', secret: randomBytes(32).toString('base64url'), jwtIssuer: 'migration', jwtAudience: 'migration', production: false },
      pool,
      mailer: createMemoryMailer(),
      audit: createMemoryAuditSink(),
    })
    const moved = await relocateAuthTables(pool, authTableNames(options), target, schemas.legacy ?? LEGACY_AUTH_SCHEMAS)
    const { toBeCreated, toBeAdded, runMigrations } = await getMigrations(options)
    await runMigrations()
    await ensureBillingConstraints(pool)
    return { created: toBeCreated.map((t) => t.table), altered: toBeAdded.map((t) => t.table), moved }
  } finally {
    await pool.end()
  }
}

const isMain = import.meta.url === `file://${process.argv[1]}`
if (isMain) {
  const url = process.env.DATABASE_URL
  if (!url) {
    console.error('db:migrate : DATABASE_URL manquante')
    process.exit(1)
  }
  migrate(url)
    .then(({ created, altered, moved }) => {
      for (const m of moved) console.info(`db:migrate : table ${m.table} déplacée de ${m.from} vers ${AUTH_SCHEMA}`)
      console.info(
        `db:migrate : schéma ${AUTH_SCHEMA}, ${created.length} table(s) créée(s)${created.length ? ` (${created.join(', ')})` : ''}, ` +
          `${altered.length} table(s) complétée(s), ${moved.length} table(s) déplacée(s)`,
      )
    })
    .catch((error: unknown) => {
      console.error('db:migrate : échec', error)
      process.exit(1)
    })
}
