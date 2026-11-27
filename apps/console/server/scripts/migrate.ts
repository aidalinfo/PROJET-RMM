// Applique le schéma de Better Auth (tables du schéma `public`) sur DATABASE_URL.
//
// Migration programmatique (`getMigrations` de `better-auth/db/migration`), plutôt que la CLI : elle tourne avec
// les seules dépendances de la console et un rôle PostgreSQL non superutilisateur. Idempotente : seules
// les tables et colonnes manquantes sont créées.

import { randomBytes } from 'node:crypto'

import { getMigrations } from 'better-auth/db/migration'
import pg from 'pg'

import { createMemoryAuditSink } from '../lib/audit'
import { buildAuthOptions } from '../lib/auth'
import { ensureBillingConstraints } from '../lib/billing'
import { createMemoryMailer } from '../lib/mailer'

export async function migrate(databaseUrl: string): Promise<{ created: string[]; altered: string[] }> {
  const pool = new pg.Pool({ connectionString: databaseUrl, max: 2 })
  try {
    const options = buildAuthOptions({
      // Le schéma ne dépend ni de l'URL ni du secret : valeurs jetables, jamais utilisées pour signer.
      config: { baseUrl: 'http://localhost', secret: randomBytes(32).toString('base64url'), jwtIssuer: 'migration', jwtAudience: 'migration', production: false },
      pool,
      mailer: createMemoryMailer(),
      audit: createMemoryAuditSink(),
    })
    const { toBeCreated, toBeAdded, runMigrations } = await getMigrations(options)
    await runMigrations()
    await ensureBillingConstraints(pool)
    return { created: toBeCreated.map((t) => t.table), altered: toBeAdded.map((t) => t.table) }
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
    .then(({ created, altered }) => {
      console.info(`db:migrate : ${created.length} table(s) créée(s)${created.length ? ` (${created.join(', ')})` : ''}, ${altered.length} table(s) complétée(s)`)
    })
    .catch((error: unknown) => {
      console.error('db:migrate : échec', error)
      process.exit(1)
    })
}
