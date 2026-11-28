// Vérifie les scripts EMPAQUETÉS de l'image de la console (bundle-scripts.mjs) contre un vrai
// PostgreSQL (DATABASE_URL), sans Docker : c'est exactement le code que lance `rmm-console db:migrate`.
//
//   1. une table Better Auth supprimée est recréée par migrate.mjs (le paquet charge Better Auth, pg,
//      Kysely, et applique le schéma) dans le schéma `auth` (ADR 0013) ;
//   2. une seconde migration ne crée rien (idempotence) ;
//   3. seed.mjs refuse de tourner avec NODE_ENV=production (valeur de l'image) ;
//   4. en développement (mode local de test), seed.mjs amorce la base, deux fois sans erreur ;
//   5. cli.mjs (CLI d'amorçage du lot 7, en NODE_ENV=production comme dans l'image) : refus d'un mot de
//      passe en argument, amorçage complet depuis un fichier YAML et un mot de passe sur l'entrée
//      standard (création du compte inscrite au journal de l'instance), puis seconde exécution qui ne
//      crée rien. Le schéma `rmm` est celui des vraies
//      migrations de crates/server-core (appliquées ici si la base ne l'a pas).
//
// Usage : node build/console/check-scripts.mjs <répertoire des scripts empaquetés>
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { createRequire } from 'node:module'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const dir = process.argv[2]
const url = process.env.DATABASE_URL
if (!dir || !url) {
  console.error('usage : DATABASE_URL=… check-scripts.mjs <répertoire des scripts empaquetés>')
  process.exit(2)
}
const root = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..')
const pg = createRequire(join(root, 'apps', 'console', 'package.json'))('pg')

function run(script, env, args = [], input = undefined) {
  // Environnement minimal : le paquet ne doit dépendre de rien d'autre que de ce qu'on lui donne.
  const result = spawnSync(process.execPath, [join(resolve(dir), script), ...args], {
    env: { PATH: process.env.PATH, ...env },
    encoding: 'utf8',
    input,
  })
  const output = `${result.stdout}${result.stderr}`
  console.log(`--- ${script} (code ${result.status})\n${output.trim()}`)
  return { status: result.status, output }
}

function fail(message) {
  console.error(`ÉCHEC : ${message}`)
  process.exit(1)
}

const client = new pg.Client({ connectionString: url })
await client.connect()
// Tables Better Auth dans le schéma `auth` (apps/console/server/lib/db.ts) : la table est désignée avec
// son schéma, le chemin de recherche de ce client n'est pas celui de la console.
await client.query('drop table if exists auth."verification"')

const first = run('migrate.mjs', { DATABASE_URL: url })
if (first.status !== 0) fail('migrate.mjs a échoué')
if (!/table\(s\) créée\(s\) \([^)]*verification/.test(first.output)) fail('la table "verification" n\'a pas été recréée')
const where = await client.query(`select schemaname from pg_tables where tablename = 'verification'`)
if (where.rows.map((r) => r.schemaname).join(',') !== 'auth') fail(`table "verification" attendue dans auth seulement, trouvée dans : ${where.rows.map((r) => r.schemaname).join(', ')}`)
await client.end()

const second = run('migrate.mjs', { DATABASE_URL: url })
if (second.status !== 0) fail('seconde migration en échec')
if (!/0 table\(s\) créée\(s\), 0 table\(s\) complétée\(s\)/.test(second.output)) fail('seconde migration non idempotente')

const seed = run('seed.mjs', { DATABASE_URL: url, NODE_ENV: 'production', RMM_SEED_PASSWORD: 'factice-de-verification' })
if (seed.status === 0 || !seed.output.includes('refusé en production')) fail('seed.mjs doit refuser NODE_ENV=production')

// Mode local de test (docker-compose.local.yml, service console-seed) : l'amorçage tourne sur cette base
// jetable du job, deux fois (idempotent).
const devEnv = {
  DATABASE_URL: url,
  NODE_ENV: 'development',
  BETTER_AUTH_URL: 'https://console.rmm.localhost',
  BETTER_AUTH_SECRET: 'secret-factice-de-verification-jamais-en-production-0000',
  RMM_SEED_PASSWORD: 'Factice-de-verification-2026!',
}
for (const attempt of [1, 2]) {
  const dev = run('seed.mjs', devEnv)
  if (dev.status !== 0 || !dev.output.includes('comptes et')) fail(`amorçage de développement en échec (passage ${attempt})`)
}

// CLI d'amorçage (lot 7).
const rmm = new pg.Client({ connectionString: url })
await rmm.connect()
await rmm.query('create schema if not exists rmm')
for (const [file, table] of [
  ['0001_parc.up.sql', 'rmm.machine_groups'],
  ['0002_enrolement.up.sql', 'rmm.enrollment_tokens'],
  ['0004_ip_audit.up.sql', 'rmm.ip_allowlist_entries'],
  ['0009_audit_instance.up.sql', 'rmm.instance_audit_log'],
]) {
  const present = await rmm.query('select to_regclass($1) is not null as ok', [table])
  if (!present.rows[0].ok) await rmm.query(readFileSync(join(root, 'crates', 'server-core', 'migrations', file), 'utf8'))
}

const cliEnv = { ...devEnv, NODE_ENV: 'production' }
const refused = run('cli.mjs', cliEnv, ['admin', 'create', '--email', 'x@verification.test', '--name', 'X', '--password', 'Mot-de-passe-1'])
if (refused.status !== 2 || !refused.output.includes('refusé')) fail('cli.mjs doit refuser un mot de passe en argument')

const work = mkdtempSync(join(tmpdir(), 'rmm-cli-'))
const suffix = Date.now().toString(36)
writeFileSync(
  join(work, 'amorcage.yml'),
  [
    'admin:',
    `  email: admin-${suffix}@verification.test`,
    '  name: Administratrice',
    '  password: { from: stdin }',
    'organizations:',
    `  - slug: interne-${suffix}`,
    '    name: Interne',
    '    internal: true',
    '    groups: [{ name: Postes }]',
    `    enrollmentTokens: [{ group: Postes, label: Initial, output: ${join(work, 'jeton')} }]`,
    `  - slug: client-${suffix}`,
    '    name: Client',
    '',
  ].join('\n'),
)
const bootstrapArgs = ['bootstrap', '--config', join(work, 'amorcage.yml')]
const firstBoot = run('cli.mjs', cliEnv, bootstrapArgs, 'Verification-Amorcage-2026\n')
if (firstBoot.status !== 0 || !firstBoot.output.includes('5 élément(s) créé(s), 0 déjà présent(s)')) fail('amorçage par cli.mjs en échec')
if (firstBoot.output.includes('Verification-Amorcage-2026')) fail('le mot de passe apparaît dans la sortie')
if ((statSync(join(work, 'jeton')).mode & 0o777) !== 0o600) fail('fichier du jeton pas en 0600')
// Création du compte (hors organisation) : journal de l'instance (ADR 0011), jamais celui d'une organisation.
const accountAudit = await rmm.query(
  `select (select count(*) from rmm.instance_audit_log where action = 'admin.create-user' and details->>'email' = $1)::int as instance,
          (select count(*) from rmm.audit_log where details->>'email' = $1)::int as org`,
  [`admin-${suffix}@verification.test`],
)
if (accountAudit.rows[0].instance !== 1 || accountAudit.rows[0].org !== 0) fail('création de compte absente du journal de l\'instance')
const secondBoot = run('cli.mjs', cliEnv, bootstrapArgs, 'Verification-Amorcage-2026\n')
if (secondBoot.status !== 0 || !secondBoot.output.includes('0 élément(s) créé(s), 5 déjà présent(s)')) fail('seconde exécution de cli.mjs non idempotente')
await rmm.end()

console.log('scripts empaquetés de la console : OK')
