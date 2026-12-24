// Lance les specs qui PARCOURENT des dossiers, mises de côté par `vitest-files.ts` : une étape ordinaire de la
// CI (.seve/workflows/checks.yml), refaite dès que ses `inputs:` changent.
//
//   tsx scripts/vitest-code-walkers.ts --config=<config> <dossier de specs>
//
// À part, HORS du `harness` des étapes `test-files` : Sève garde dans l'empreinte d'un fichier de test les noms
// de tous ses voisins dès qu'une de ses entrées liste des dossiers. Ce listage dans le lanceur par fichier
// relançait toutes les specs à chaque fichier ajouté.
import { readdirSync } from 'node:fs'
import { join } from 'node:path'

import { vitest, walksCode } from './vitest-common'

function specsUnder(dir: string): string[] {
  return readdirSync(dir, { recursive: true, encoding: 'utf8' })
    .map((name) => join(dir, name))
    .filter((file) => file.endsWith('.spec.ts'))
    .sort()
}

const args = process.argv.slice(2)
const options = args.filter((a) => a.startsWith('-') && a !== '--code-walkers')
const paths = args.filter((a) => !a.startsWith('-'))

if (paths.length !== 1) {
  console.error('vitest-code-walkers : un seul dossier de specs attendu')
  process.exit(2)
}
const walkers = specsUnder(paths[0]!).filter(walksCode)
if (walkers.length === 0) {
  // Jamais de vert à vide : un dossier sans spec qui parcourt le code est une erreur de configuration.
  console.error(`vitest-code-walkers : aucune spec qui parcourt le code sous ${paths[0]}`)
  process.exit(2)
}
console.log(`vitest-code-walkers : ${walkers.length} spec(s) qui parcourent le code : ${walkers.join(', ')}`)
process.exit(vitest([...options, ...walkers]))
