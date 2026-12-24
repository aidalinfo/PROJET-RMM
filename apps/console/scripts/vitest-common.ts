// Commun aux deux lanceurs de la CI : `vitest-files.ts` (une unité par fichier) et `vitest-code-walkers.ts`
// (les specs qui parcourent des dossiers). Ce module est dans le `harness` des étapes `test-files` : il ne
// doit lister aucun dossier (voir `vitest-code-walkers.ts`).
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'

const WALKER = /readdirSync|readdir\(|opendir|globSync|\bglob\(|tinyglobby|fast-glob/

export const walksCode = (file: string): boolean => WALKER.test(readFileSync(file, 'utf8'))

/** Lance une commande de `pnpm exec` et rend son code de sortie. */
export function pnpmExec(args: string[]): number {
  const run = spawnSync('pnpm', ['exec', ...args], { stdio: 'inherit' })
  if (run.error) {
    console.error(`vitest : lancement impossible : ${run.error.message}`)
    return 1
  }
  return run.status ?? 1
}

export const vitest = (args: string[]): number => pnpmExec(['vitest', 'run', ...args])
