// Essai de fumée de l'image de la console (cible `smoke` du Dockerfile), lancé DANS l'image finale :
// le point d'entrée répond à ses commandes et `serve` démarre la console Nuxt, qui sert sa page.
// Sans base : la page d'accueil (rendu client) ne la lit pas, et Better Auth ne s'ouvre qu'au besoin.
import { spawn, spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'

const node = process.execPath
const entry = '/app/rmm-console.mjs'
const fail = (message) => {
  console.error(`ÉCHEC : ${message}`)
  process.exit(1)
}

// Licences de l'image (issue #257, AGPL-3.0) : dossier documenté, cinq fichiers non vides, texte de la licence
// complet, mention d'absence de garantie, lien vers le source de la version et notices propres à l'image.
{
  const dir = '/usr/share/licenses/palmi'
  const read = (name) => {
    try {
      return readFileSync(`${dir}/${name}`, 'utf8')
    } catch {
      return ''
    }
  }
  for (const name of ['LICENSE', 'NOTICE', 'COPYRIGHT.txt', 'SOURCE.txt', 'THIRD-PARTY-NOTICES.txt']) {
    if (read(name).trim() === '') fail(`${dir}/${name} absent ou vide`)
  }
  if (!read('LICENSE').includes('GNU AFFERO GENERAL PUBLIC LICENSE')) fail('LICENSE : texte de l\'AGPL absent')
  if (!read('COPYRIGHT.txt').includes('SANS AUCUNE GARANTIE')) fail('COPYRIGHT.txt : absence de garantie non mentionnée')
  // Source exact (issue #257) : archive du tag (release), archive du commit (dépôt configuré) ou mention explicite
  // « non configuré » ; jamais de version littérale ni de repli vers un dépôt qu'on n'a pas construit.
  const source = read('SOURCE.txt')
  if (source.includes('<version>')) fail('SOURCE.txt : version littérale')
  if (!/\/archive\/(refs\/tags\/v\d+\.\d+\.\d+|[0-9a-f]{40})\.tar\.gz/.test(source) && !/NON CONFIGUR/.test(source)) {
    fail('SOURCE.txt : ni lien vers le source exact ni mention « non configuré »')
  }
  if (!read('THIRD-PARTY-NOTICES.txt').includes('NOTICES-TIERCES (composants npm) : rmm-console')) fail('THIRD-PARTY-NOTICES.txt : notices de l\'image absentes')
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

// Contrôle du source au démarrage (AGPL § 13, apps/console/server/plugins/source-code.ts) : en production accessible
// à distance, SANS lien vers le source la console REFUSE de démarrer ; avec, elle démarre. L'image construite hors
// release sans SOURCE_REPOSITORY n'a pas de source : on vérifie le refus, puis on fournit la configuration de l'exploitant.
const baseEnv = {
  ...process.env,
  PORT: '3999',
  DATABASE_URL: 'postgres://fumee:fumee@127.0.0.1:1/fumee',
  BETTER_AUTH_URL: 'https://console.example.com',
  BETTER_AUTH_SECRET: 'secret-factice-de-fumee-jamais-en-production-000000',
}
let embarque = null
try { embarque = JSON.parse(readFileSync('/app/source.json', 'utf8')) } catch { fail('/app/source.json absent ou illisible') }
const sourceOk = /^https:\/\//.test(embarque.repository ?? '') && (/^[0-9a-f]{40}$/.test(embarque.commit ?? '') || /^refs\/tags\/v/.test(embarque.ref ?? ''))
if (sourceOk) {
  console.log('source embarqué dans l\'image : démarrage sans configuration de l\'exploitant')
} else {
  const sansSource = spawnSync(node, [entry], { encoding: 'utf8', timeout: 60000, env: { ...baseEnv, NUXT_PUBLIC_SOURCE_REPOSITORY: '', NUXT_PUBLIC_SOURCE_COMMIT: '', NUXT_PUBLIC_SOURCE_REF: '' } })
  if (sansSource.status !== 1 || !`${sansSource.stderr}${sansSource.stdout}`.includes('REFUS DE DÉMARRER')) {
    fail(`console sans source, en production à distance : elle devait refuser de démarrer (code ${sansSource.status})`)
  }
}
const server = spawn(node, [entry], {
  env: {
    ...baseEnv,
    ...(sourceOk ? {} : {
      NUXT_PUBLIC_SOURCE_REPOSITORY: 'https://git.example.test/acme/palmi',
      NUXT_PUBLIC_SOURCE_COMMIT: '0123456789abcdef0123456789abcdef01234567',
    }),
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
