// Applique le schéma de Better Auth (tables du schéma `auth`, server/lib/db.ts) sur DATABASE_URL.
//
// 1. Crée le schéma `auth` s'il manque.
// 2. Instance existante : les tables Better Auth créées avant que le schéma soit fixé sont dans `public`
//    ou dans `rmm` selon l'ordre de démarrage de la pile ; elles sont DÉPLACÉES dans `auth`
//    (`ALTER TABLE … SET SCHEMA` : données, index, contraintes et clés étrangères suivent). Seule une
//    table qui a la forme d'une table Better Auth est déplacée (`checkAuthTableShape`) : une table
//    homonyme d'un autre logiciel (base partagée) n'est pas touchée et la migration s'arrête en la
//    nommant. Une table présente à deux endroits est un état que la migration ne tranche pas non plus :
//    elle s'arrête sans rien changer et nomme les tables en cause. Les étapes 1 et 2 forment une
//    transaction, sous verrou.
// 3. Crée les tables et colonnes manquantes (`getMigrations`), dans `auth`.
// 4. Donne la portée `rmm:actions` aux clients OAuth inscrits avant elle (`ensureMcpClientScopes`).
// 5. Donne une échéance aux clés de jetons créées avant la rotation automatique (`ensureJwksExpiry`).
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
import { buildAuthOptions, JWKS_ROTATION_SECONDS } from '../lib/auth'
import { ensureBillingConstraints } from '../lib/billing'
import { AUTH_SCHEMA, checkSchemaName, createPool } from '../lib/db'
import { createMemoryMailer } from '../lib/mailer'
import { ensureMcpClientScopes } from '../lib/mcp-oauth'

/** Schémas où `db:migrate` créait les tables Better Auth avant que le schéma soit fixé. */
export const LEGACY_AUTH_SCHEMAS = ['public', 'rmm'] as const

/** Verrou consultatif de la migration de la console (distinct de celui de rmm-server). */
const MIGRATION_LOCK_KEY = 0x726d_6175 // « rmau » : rmm-server prend une autre clé

export class AmbiguousAuthTablesError extends Error {
  override name = 'AmbiguousAuthTablesError'
}

/** Écart entre une table homonyme et la forme attendue d'une table Better Auth. */
export interface AuthTableMismatch {
  table: string
  schema: string
  /** Colonnes que Better Auth exige et ne saurait pas ajouter lui-même à une table peuplée. */
  missing: string[]
  /** Colonnes Better Auth présentes avec un type incompatible : `colonne (type trouvé)`. */
  wrongType: string[]
  /** Colonnes inconnues de Better Auth, NOT NULL sans défaut : Better Auth ne pourrait pas insérer. */
  unknownRequired: string[]
}

/** Une table homonyme d'une table Better Auth n'en a pas la forme : elle n'est ni déplacée ni modifiée. */
export class ForeignAuthTableError extends Error {
  override name = 'ForeignAuthTableError'

  constructor(readonly mismatches: AuthTableMismatch[]) {
    const detail = mismatches
      .map((m) => {
        const parts = [
          m.missing.length ? `colonnes manquantes : ${m.missing.join(', ')}` : '',
          m.wrongType.length ? `types incompatibles : ${m.wrongType.join(', ')}` : '',
          m.unknownRequired.length ? `colonnes obligatoires inconnues de Better Auth : ${m.unknownRequired.join(', ')}` : '',
        ].filter(Boolean)
        return `${m.schema}."${m.table}" (${parts.join(' ; ')})`
      })
      .join(' ; ')
    super(
      `tables homonymes de tables Better Auth sans en avoir la forme : ${detail}. Rien n'a été modifié. ` +
        "Ces tables appartiennent vraisemblablement à un autre logiciel : donner à la console une base PostgreSQL dédiée, " +
        'ou renommer ces tables, puis relancer db:migrate (docs/exploitation/installation.md, schéma des tables Better Auth).',
    )
  }
}

/**
 * Types PostgreSQL (`pg_type.typname`) acceptés pour chaque type de champ Better Auth : carte `postgres` de
 * `getMigrations` (better-auth 1.7.28, `dist/db/get-migration.mjs`, `map` et `matchType`), écrite avec les
 * noms internes de PostgreSQL (`int4` pour `integer`, `float8` pour `double precision`…).
 */
const PG_FIELD_TYPES = {
  string: ['varchar', 'text', 'uuid'],
  number: ['int2', 'int4', 'int8', 'numeric', 'float4', 'float8'],
  boolean: ['bool'],
  date: ['timestamptz', 'timestamp', 'date'],
  json: ['json', 'jsonb'],
} as const satisfies Record<string, readonly string[]>

/** Colonne attendue d'une table Better Auth. */
export interface AuthColumnShape {
  column: string
  /** Types PostgreSQL acceptés ; `null` : type de champ inconnu, non vérifié. */
  types: readonly string[] | null
  /** Doit être présente : obligatoire, sans défaut que `getMigrations` saurait poser seul. */
  mandatory: boolean
}

/** Forme attendue de chaque table Better Auth, par nom de table. */
export type AuthTableShapes = ReadonlyMap<string, readonly AuthColumnShape[]>

type AuthField = ReturnType<typeof getAuthTables>[string]['fields'][string]

function fieldTypes(type: AuthField['type']): readonly string[] | null {
  if (Array.isArray(type)) return PG_FIELD_TYPES.string // énumération de chaînes
  if (type === 'string[]' || type === 'number[]') return PG_FIELD_TYPES.json
  return type in PG_FIELD_TYPES ? PG_FIELD_TYPES[type as keyof typeof PG_FIELD_TYPES] : null
}

/**
 * `getMigrations` ajoute lui-même, même à une table peuplée, une colonne obligatoire qui a un défaut qu'il
 * sait poser en SQL (`hasTimestampColumnDefault` et `hasStaticColumnDefault` de better-auth 1.7.28) : une
 * telle colonne peut manquer à une table d'une version antérieure.
 */
function backfilledByBetterAuth(field: AuthField): boolean {
  const value: unknown = field.defaultValue
  if (field.type === 'date' && typeof value === 'function') return true
  return (
    !(field.unique && field.required === false) &&
    (field.type === 'string' || field.type === 'number' || field.type === 'boolean') &&
    value !== undefined &&
    value !== null &&
    typeof value !== 'function'
  )
}

/** Forme attendue des tables Better Auth pour ces options (plugins compris), depuis `getAuthTables`. */
export function authTableShapes(options: BetterAuthOptions): AuthTableShapes {
  const idTypes = options.advanced?.database?.generateId === 'serial' ? PG_FIELD_TYPES.number : PG_FIELD_TYPES.string
  const shapes = new Map<string, Map<string, AuthColumnShape>>()
  for (const table of Object.values(getAuthTables(options))) {
    const columns = shapes.get(table.modelName) ?? new Map<string, AuthColumnShape>([['id', { column: 'id', types: idTypes, mandatory: true }]])
    for (const [key, field] of Object.entries(table.fields)) {
      const column = field.fieldName ?? key
      columns.set(column, {
        column,
        types: field.references?.field === 'id' ? idTypes : fieldTypes(field.type),
        mandatory: field.required !== false && !backfilledByBetterAuth(field),
      })
    }
    shapes.set(table.modelName, columns)
  }
  return new Map([...shapes].map(([table, columns]) => [table, [...columns.values()]]))
}

/** Colonne d'une table existante, lue dans le catalogue. */
export interface ExistingColumn {
  column: string
  /** `pg_type.typname` */
  type: string
  notNull: boolean
  hasDefault: boolean
}

/**
 * Écart entre une table existante et la forme Better Auth attendue, ou `null` si elle a cette forme :
 * - chaque colonne obligatoire que `getMigrations` ne saurait pas ajouter seul est présente (`id` compris) ;
 * - chaque colonne Better Auth présente a un type compatible (plus strict que Better Auth, qui avertit) ;
 * - aucune colonne inconnue de Better Auth n'est NOT NULL sans défaut.
 * Une colonne Better Auth absente mais facultative, ou munie d'un défaut, est tolérée (table d'une
 * version antérieure, plugin ajouté depuis) : `getMigrations` l'ajoute ensuite.
 */
export function checkAuthTableShape(
  table: string,
  schema: string,
  expected: readonly AuthColumnShape[],
  existing: readonly ExistingColumn[],
): AuthTableMismatch | null {
  const found = new Map(existing.map((c) => [c.column, c]))
  const known = new Set(expected.map((c) => c.column))
  const missing = expected.filter((c) => c.mandatory && !found.has(c.column)).map((c) => c.column)
  const wrongType = expected.flatMap((c) => {
    const col = found.get(c.column)
    return col && c.types && !c.types.includes(col.type) ? [`${c.column} (${col.type})`] : []
  })
  const unknownRequired = existing.filter((c) => !known.has(c.column) && c.notNull && !c.hasDefault).map((c) => c.column)
  return missing.length || wrongType.length || unknownRequired.length ? { table, schema, missing, wrongType, unknownRequired } : null
}

export interface MigrateResult {
  created: string[]
  altered: string[]
  /** Tables déplacées dans `auth` : `{ table, from }`. */
  moved: { table: string; from: string }[]
}

/**
 * Crée le schéma `auth` et y déplace les tables Better Auth restées dans `public` ou `rmm`, si elles ont la
 * forme attendue (`shapes`). Transactionnel : tout ou rien. Refus, sans rien modifier, si une table homonyme
 * n'a pas cette forme (`ForeignAuthTableError`) ou si une table est présente dans plusieurs schémas
 * (`AmbiguousAuthTablesError`).
 */
export async function relocateAuthTables(
  pool: pg.Pool,
  shapes: AuthTableShapes,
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
    // Une ligne par colonne ; une table sans colonne donne une ligne à `column` nul.
    const res = await client.query<{ table: string; schema: string; column: string | null; type: string | null; notNull: boolean | null; hasDefault: boolean | null }>(
      `select c.relname as "table", n.nspname as "schema", a.attname as "column", t.typname as "type",
              a.attnotnull as "notNull", (a.atthasdef or a.attidentity <> '' or a.attgenerated <> '') as "hasDefault"
         from pg_class c join pg_namespace n on n.oid = c.relnamespace
         left join pg_attribute a on a.attrelid = c.oid and a.attnum > 0 and not a.attisdropped
         left join pg_type t on t.oid = a.atttypid
        where c.relkind in ('r', 'p') and c.relname = any($1::text[]) and n.nspname = any($2::text[])
        order by c.relname, n.nspname, a.attnum`,
      [[...shapes.keys()], [target, ...legacy]],
    )
    const columns = new Map<string, ExistingColumn[]>()
    const where = new Map<string, string[]>()
    for (const row of res.rows) {
      const key = `${row.schema}.${row.table}`
      if (!columns.has(key)) {
        columns.set(key, [])
        where.set(row.table, [...(where.get(row.table) ?? []), row.schema])
      }
      if (row.column !== null && row.type !== null) {
        columns.get(key)?.push({ column: row.column, type: row.type, notNull: row.notNull === true, hasDefault: row.hasDefault === true })
      }
    }
    // Forme d'abord : une table étrangère est signalée comme telle, même si elle a aussi une homonyme ailleurs.
    const foreign = [...where].flatMap(([table, schemas]) =>
      schemas
        .filter((schema) => schema !== target)
        .flatMap((schema) => {
          const mismatch = checkAuthTableShape(table, schema, shapes.get(table) ?? [], columns.get(`${schema}.${table}`) ?? [])
          return mismatch ? [mismatch] : []
        }),
    )
    if (foreign.length) throw new ForeignAuthTableError(foreign)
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
 * Échéance des clés de jetons qui n'en ont pas (ADR 0040). Better Auth tient une clé sans `expiresAt` pour
 * valable indéfiniment : sans ce rattrapage, activer la rotation ne remplacerait jamais la clé d'une
 * instance existante. Échéance = création + 90 jours, et au moins dans une heure : pendant la mise à jour,
 * l'ancienne console tourne encore et remplacerait une clé déjà échue par une nouvelle clé sans échéance.
 */
export async function ensureJwksExpiry(pool: pg.Pool): Promise<number> {
  const result = await pool.query(
    `update "jwks"
        set "expiresAt" = greatest("createdAt" + make_interval(secs => $1), now() + interval '1 hour')
      where "expiresAt" is null`,
    [JWKS_ROTATION_SECONDS],
  )
  return result.rowCount ?? 0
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
      // Le schéma ne dépend ni de l'URL ni du secret : valeurs jetables, jamais utilisées pour signer
      // (l'émetteur doit seulement être une URL : le fournisseur OAuth la vérifie à l'initialisation).
      config: { baseUrl: 'http://localhost', secret: randomBytes(32).toString('base64url'), jwtIssuer: 'http://localhost', jwtAudience: 'migration', production: false },
      pool,
      mailer: createMemoryMailer(),
      audit: createMemoryAuditSink(),
    })
    const moved = await relocateAuthTables(pool, authTableShapes(options), target, schemas.legacy ?? LEGACY_AUTH_SCHEMAS)
    const { toBeCreated, toBeAdded, runMigrations } = await getMigrations(options)
    await runMigrations()
    await ensureBillingConstraints(pool)
    await ensureMcpClientScopes(pool)
    await ensureJwksExpiry(pool)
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
