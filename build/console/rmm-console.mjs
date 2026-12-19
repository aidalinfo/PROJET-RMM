// Point d'entrée de l'image de la console (image distroless : ni shell ni npm). Rien n'est installé ni
// migré au démarrage (E1) : la migration Better Auth est une commande explicite, lancée avant `serve`
// (docs/exploitation/installation.md).
//
//   serve        console Nuxt (défaut), port $PORT (3000)
//   db:migrate   schéma Better Auth (tables du schéma `public`), idempotent
//   db:seed      amorçage de DÉVELOPPEMENT : refusé si NODE_ENV=production (valeur de l'image)
//   admin …      CLI d'amorçage et d'administration (lot 7) : bootstrap, admin create, org …,
//                enrollment …, ip-allowlist … (reprise E8). `admin --help` pour le détail.
//
// Le module choisi est chargé dans ce processus (signaux d'arrêt reçus directement). Les scripts
// empaquetés ne s'exécutent que s'ils sont le script principal (import.meta.url comparé à
// process.argv[1]) : argv[1] est donc réécrit avant leur chargement.
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

const COMMANDS = {
  serve: '/app/.output/server/index.mjs',
  'db:migrate': '/app/scripts/migrate.mjs',
  'db:seed': '/app/scripts/seed.mjs',
  admin: '/app/scripts/cli.mjs',
}

const command = process.argv[2] ?? 'serve'
const target = COMMANDS[command]
if (!target) {
  console.error(`commande inconnue : ${command} (${Object.keys(COMMANDS).join(', ')})`)
  process.exit(2)
}
// Source exact de cette image (calculé à la construction, build/licences/assembler.sh) : posé comme configuration
// publique SAUF si l'exploitant l'a déjà fixée (NUXT_PUBLIC_SOURCE_*), par exemple pour une image qu'il a reconstruite.
if (command === 'serve') {
  try {
    const source = JSON.parse(readFileSync('/app/source.json', 'utf8'))
    for (const [key, name] of [['repository', 'NUXT_PUBLIC_SOURCE_REPOSITORY'], ['commit', 'NUXT_PUBLIC_SOURCE_COMMIT'], ['ref', 'NUXT_PUBLIC_SOURCE_REF']]) {
      if (!process.env[name]?.trim() && typeof source[key] === 'string') process.env[name] = source[key]
    }
  } catch (error) {
    console.error(`[source] /app/source.json illisible (${error.message}) : le source exact n'est pas configuré`)
  }
}
process.argv.splice(1, 2, target)
await import(pathToFileURL(target).href)
