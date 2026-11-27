// Essai de fumée de l'image de la console (cible `smoke` du Dockerfile), lancé DANS l'image finale :
// le point d'entrée répond à ses commandes et `serve` démarre la console Nuxt, qui sert sa page.
// Sans base : la page d'accueil (rendu client) ne la lit pas, et Better Auth ne s'ouvre qu'au besoin.
import { spawn, spawnSync } from 'node:child_process'

const node = process.execPath
const entry = '/app/rmm-console.mjs'
const fail = (message) => {
  console.error(`ÉCHEC : ${message}`)
  process.exit(1)
}

const unknown = spawnSync(node, [entry, 'inconnue'], { encoding: 'utf8' })
if (unknown.status !== 2 || !unknown.stderr.includes('commande inconnue')) fail('commande inconnue acceptée')

const migrate = spawnSync(node, [entry, 'db:migrate'], { encoding: 'utf8', env: { PATH: process.env.PATH } })
if (migrate.status !== 1 || !migrate.stderr.includes('DATABASE_URL manquante')) fail(`db:migrate sans base : ${migrate.stderr}`)

const seed = spawnSync(node, [entry, 'db:seed'], { encoding: 'utf8', env: { PATH: process.env.PATH, NODE_ENV: 'production' } })
if (seed.status !== 1 || !seed.stderr.includes('refusé en production')) fail(`db:seed en production : ${seed.stderr}`)

// CLI d'amorçage (lot 7) : aide, et refus d'un mot de passe en argument avant toute connexion (S11).
const help = spawnSync(node, [entry, 'admin', '--help'], { encoding: 'utf8', env: { PATH: process.env.PATH } })
if (help.status !== 0 || !help.stdout.includes('bootstrap --config')) fail(`admin --help : ${help.stderr}`)
const secret = spawnSync(node, [entry, 'admin', 'admin', 'create', '--email', 'a@example.com', '--password', 'x'], { encoding: 'utf8', env: { PATH: process.env.PATH } })
if (secret.status !== 2 || !secret.stderr.includes('refusé')) fail(`admin create --password accepté : ${secret.stderr}`)

const server = spawn(node, [entry], {
  env: {
    ...process.env,
    PORT: '3999',
    DATABASE_URL: 'postgres://fumee:fumee@127.0.0.1:1/fumee',
    BETTER_AUTH_URL: 'https://console.example.com',
    BETTER_AUTH_SECRET: 'secret-factice-de-fumee-jamais-en-production-000000',
  },
  stdio: 'inherit',
})
let ok = false
for (let attempt = 0; attempt < 60 && !ok; attempt += 1) {
  await new Promise((done) => setTimeout(done, 500))
  try {
    const response = await fetch('http://127.0.0.1:3999/')
    const body = await response.text()
    ok = response.status === 200 && body.includes('<div id="__nuxt"')
    if (!ok) console.log(`réponse ${response.status}`)
  } catch {
    // pas encore à l'écoute
  }
}
server.kill('SIGTERM')
if (!ok) fail('la console ne sert pas sa page')
console.log('image de la console : fumée OK')
