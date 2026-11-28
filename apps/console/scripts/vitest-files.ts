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
// Elles sont rendues `skipped` dans le rapport (rien d'enregistré) et tournent dans l'étape ordinaire
// `--code-walkers`, refaite dès que le paquet change.
//
//   tsx scripts/vitest-files.ts --config=<config> --reporter=default --reporter=json --outputFile=<rapport> <fichiers…>
//   tsx scripts/vitest-files.ts --code-walkers --config=<config> <dossier de specs>
//
// Les options s'écrivent `--clé=valeur` (en un seul mot) : tout argument sans tiret est un fichier de spec.
import { spawnSync } from 'node:child_process'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'

const WALKER = /readdirSync|readdir\(|opendir|globSync|\bglob\(|tinyglobby|fast-glob/

const walksCode = (file: string): boolean => WALKER.test(readFileSync(file, 'utf8'))

function vitest(args: string[]): number {
  const run = spawnSync('pnpm', ['exec', 'vitest', 'run', ...args], { stdio: 'inherit' })
  if (run.error) {
    console.error(`vitest-files : lancement de vitest impossible : ${run.error.message}`)
    return 1
  }
  return run.status ?? 1
}

function specsUnder(dir: string): string[] {
  return readdirSync(dir, { recursive: true, encoding: 'utf8' })
    .map((name) => join(dir, name))
    .filter((file) => file.endsWith('.spec.ts'))
    .sort()
}

const args = process.argv.slice(2)
const options = args.filter((a) => a.startsWith('-') && a !== '--code-walkers')
const paths = args.filter((a) => !a.startsWith('-'))

if (args.includes('--code-walkers')) {
  if (paths.length !== 1) {
    console.error('vitest-files --code-walkers : un seul dossier de specs attendu')
    process.exit(2)
  }
  const walkers = specsUnder(paths[0]!).filter(walksCode)
  if (walkers.length === 0) {
    // Jamais de vert à vide : un dossier sans spec qui parcourt le code est une erreur de configuration.
    console.error(`vitest-files --code-walkers : aucune spec qui parcourt le code sous ${paths[0]}`)
    process.exit(2)
  }
  console.log(`vitest-files : ${walkers.length} spec(s) qui parcourent le code : ${walkers.join(', ')}`)
  process.exit(vitest([...options, ...walkers]))
}

const outputFile = options.find((o) => o.startsWith('--outputFile='))?.slice('--outputFile='.length)
if (!outputFile) {
  console.error('vitest-files : --outputFile=<rapport JSON> obligatoire')
  process.exit(2)
}

const skipped = new Map<string, string>()
for (const file of paths) {
  if (walksCode(file)) skipped.set(file, 'parcourt des dossiers : étape --code-walkers')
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
