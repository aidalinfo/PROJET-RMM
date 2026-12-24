// Lanceur des étapes `test-files` de la CI Sève (.seve/workflows/checks.yml, job `console`).
//
// Sève passe à la commande les seuls fichiers de spec non prouvés (`{files}`) et lit le rapport JSON de
// Vitest (`--outputFile=$SEVE_TEST_REPORT`) : chaque fichier réussi est enregistré sous sa propre empreinte
// (le fichier, ce que ses imports atteignent, le `harness` de l'étape) et n'est plus relancé tant qu'elle ne
// change pas. Un fichier lancé mais absent du rapport est rouge.
//
// Ce lanceur met de côté les specs qui PARCOURENT des dossiers (`readdirSync`, glob : textes en dur,
// auto-imports, icônes, clés i18n). Leur empreinte ne couvre que les fichiers qu'elles ont lus la dernière
// fois : un fichier AJOUTÉ dans le dossier parcouru ne la changerait pas, et la spec serait prouvée à tort.
// Elles sont rendues `skipped` dans le rapport (rien d'enregistré) et tournent dans une étape ordinaire
// (`vitest-code-walkers.ts`), refaite dès que le paquet change.
//
//   tsx scripts/vitest-files.ts --config=<config> --reporter=default --reporter=json --outputFile=<rapport> <fichiers…>
//   tsx scripts/vitest-code-walkers.ts --config=<config> <dossier de specs>
//
// Les options s'écrivent `--clé=valeur` (en un seul mot) : tout argument sans tiret est un fichier de spec.
import { existsSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'

import { pnpmExec, vitest, walksCode } from './vitest-common'

const args = process.argv.slice(2)

// Ancienne forme, que lit encore un `checks.yml` antérieur (celui de la branche cible à la gate) : renvoyée au
// script à part, lancé par son chemin et non importé, pour qu'il reste hors des entrées des specs.
if (args[0] === '--code-walkers') process.exit(pnpmExec(['tsx', 'scripts/vitest-code-walkers.ts', ...args]))

const options = args.filter((a) => a.startsWith('-'))
const paths = args.filter((a) => !a.startsWith('-'))

const outputFile = options.find((o) => o.startsWith('--outputFile='))?.slice('--outputFile='.length)
if (!outputFile) {
  console.error('vitest-files : --outputFile=<rapport JSON> obligatoire')
  process.exit(2)
}

const skipped = new Map<string, string>()
for (const file of paths) {
  if (walksCode(file)) skipped.set(file, 'parcourt des dossiers : étape vitest-code-walkers')
}
const kept = paths.filter((file) => !skipped.has(file))
const code = kept.length > 0 ? vitest([...options, ...kept]) : 0
// Pas de rapport : Sève rend tout le lancement rouge, on transmet le code de vitest tel quel.
if (kept.length > 0 && !existsSync(outputFile)) process.exit(code)

interface Report {
  success: boolean
  testResults: { name: string; status: string; assertionResults: unknown[]; message: string }[]
}
const report: Report =
  kept.length > 0 ? (JSON.parse(readFileSync(outputFile, 'utf8')) as Report) : { success: true, testResults: [] }
for (const [file, message] of skipped) {
  report.testResults.push({ name: resolve(file), status: 'skipped', assertionResults: [], message })
}
writeFileSync(outputFile, JSON.stringify(report))
process.exit(code)
