// Empaquette les scripts de la console (migration Better Auth, amorçage de développement, CLI d'amorçage
// du lot 7) en un fichier ESM autonome chacun, pour l'image : l'image ne contient ni tsx, ni les sources
// TypeScript, ni les dépendances de développement. esbuild est celui que tsx installe déjà (aucune dépendance ajoutée).
//
// Usage : node build/console/bundle-scripts.mjs <répertoire de sortie>
//   (depuis la racine du dépôt, dépendances installées)
//
// Les fichiers produits se lancent par `node <sortie>/migrate.mjs`, `node <sortie>/seed.mjs` et
// `node <sortie>/cli.mjs <commande>` : la garde « script principal » de chaque source compare
// import.meta.url à process.argv[1], ce qui reste vrai pour le fichier empaqueté.
import { mkdirSync, statSync } from 'node:fs'
import { createRequire } from 'node:module'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const outDir = process.argv[2]
if (!outDir) {
  console.error('usage : bundle-scripts.mjs <répertoire de sortie>')
  process.exit(2)
}

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..', '..')
const consoleDir = join(root, 'apps', 'console')
// esbuild n'est pas une dépendance directe de la console : on le résout depuis tsx, qui en dépend.
const fromConsole = createRequire(join(consoleDir, 'package.json'))
const fromTsx = createRequire(fromConsole.resolve('tsx/package.json'))
const esbuild = fromTsx('esbuild')

const scripts = ['migrate', 'seed', 'cli']
mkdirSync(outDir, { recursive: true })
for (const name of scripts) {
  const outfile = join(outDir, `${name}.mjs`)
  await esbuild.build({
    entryPoints: [join(consoleDir, 'server', 'scripts', `${name}.ts`)],
    outfile,
    bundle: true,
    platform: 'node',
    format: 'esm',
    target: 'node24',
    // Dépendances CommonJS (pg…) : leurs `require` de modules Node doivent marcher depuis de l'ESM.
    banner: { js: "import { createRequire as __rmmCreateRequire } from 'node:module'; const require = __rmmCreateRequire(import.meta.url);" },
    // Liaison native facultative de pg, jamais installée : pg la charge seulement si on la demande.
    external: ['pg-native'],
    logLevel: 'warning',
    legalComments: 'none',
  })
  console.log(`${outfile} : ${statSync(outfile).size} octets`)
}
