// Vérifie les scripts EMPAQUETÉS de l'image de la console (bundle-scripts.mjs) contre un vrai
// PostgreSQL (DATABASE_URL), sans Docker : c'est exactement le code que lance `rmm-console db:migrate`.
//
//   1. une table Better Auth supprimée est recréée par migrate.mjs (le paquet charge Better Auth, pg,
//      Kysely, et applique le schéma) ;
//   2. une seconde migration ne crée rien (idempotence) ;
//   3. seed.mjs refuse de tourner avec NODE_ENV=production (valeur de l'image) ;
//   4. en développement (mode local de test), seed.mjs amorce la base, deux fois sans erreur.
//
// Usage : node build/console/check-scripts.mjs <répertoire des scripts empaquetés>
import { spawnSync } from 'node:child_process'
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

function run(script, env) {
  // Environnement minimal : le paquet ne doit dépendre de rien d'autre que de ce qu'on lui donne.
  const result = spawnSync(process.execPath, [join(resolve(dir), script)], {
    env: { PATH: process.env.PATH, ...env },
    encoding: 'utf8',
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
await client.query('drop table if exists "verification"')
await client.end()

const first = run('migrate.mjs', { DATABASE_URL: url })
if (first.status !== 0) fail('migrate.mjs a échoué')
if (!/table\(s\) créée\(s\) \([^)]*verification/.test(first.output)) fail('la table "verification" n\'a pas été recréée')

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

console.log('scripts empaquetés de la console : OK')
