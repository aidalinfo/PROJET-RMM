// Compilation des courriels (Maizzle) : `pnpm --filter @rmm/console email:build`.
//
// Rend chaque `templates/*.vue` en HTML prêt pour les clients de messagerie et fige le résultat dans
// `server/lib/email/compiled.generated.ts`, engagé dans le dépôt : la construction de l'image (sans
// réseau) et le serveur n'ont pas besoin de Maizzle. À relancer après toute modification d'un gabarit
// ou d'un composant, puis engager le fichier généré. `--check` (`pnpm email:check`, CI) compare sans
// écrire et échoue si le fichier engagé n'est plus à jour.

import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { render } from '@maizzle/framework'

import config from './maizzle.config'

const here = dirname(fileURLToPath(import.meta.url))
// Composants et tsconfig (emails/tsconfig.json) résolus depuis le projet des courriels.
process.chdir(here)

const DEST = join(here, '..', 'server', 'lib', 'email', 'compiled.generated.ts')

const templatesDir = join(here, 'templates')
const files = readdirSync(templatesDir)
  .filter((f) => f.endsWith('.vue'))
  .sort()

const compiled: Record<string, string> = {}
for (const file of files) {
  const name = basename(file, '.vue')
  const { html } = await render(readFileSync(join(templatesDir, file), 'utf8'), { config })
  // Langue du document : celle du destinataire, posée au remplissage (Maizzle écrit `lang="en"`).
  compiled[name] = html.replace(/<html lang="[^"]*"/, '<html lang="[[lang]]"')
  console.log(`✓ ${name} (${compiled[name].length} o)`)
}

const entries = Object.entries(compiled)
  .map(([name, html]) => `  ${JSON.stringify(name)}: ${JSON.stringify(html)},`)
  .join('\n')

const generated = `// GÉNÉRÉ par \`pnpm email:build\` (apps/console/emails) : ne pas éditer à la main.
export const COMPILED_EMAILS = {
${entries}
} as const

export type CompiledEmailName = keyof typeof COMPILED_EMAILS
`

if (process.argv.includes('--check')) {
  if (!existsSync(DEST) || readFileSync(DEST, 'utf8') !== generated) {
    console.error(`${DEST} n'est plus à jour : lancer \`pnpm --filter @rmm/console email:build\` et engager le résultat.`)
    process.exit(1)
  }
  console.log(`→ ${files.length} courriel(s) : ${DEST} est à jour`)
} else {
  writeFileSync(DEST, generated)
  console.log(`→ ${files.length} courriel(s) compilé(s) dans ${DEST}`)
}
