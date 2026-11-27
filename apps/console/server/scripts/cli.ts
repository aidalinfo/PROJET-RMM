// Point d'entrée de la CLI d'amorçage (lot 7) : `pnpm --filter @rmm/console cli <commande>` en
// développement, `rmm-console.mjs admin <commande>` dans l'image (empaqueté en scripts/cli.mjs).
// Toute la logique est dans server/lib/cli/ (testée en intégration sans lancer de processus).

import { runCli } from '../lib/cli/main'

async function readStdin(): Promise<string | null> {
  if (process.stdin.isTTY) return null
  const chunks: Buffer[] = []
  for await (const chunk of process.stdin) chunks.push(typeof chunk === 'string' ? Buffer.from(chunk) : (chunk as Buffer))
  return Buffer.concat(chunks).toString('utf8')
}

const isMain = import.meta.url === `file://${process.argv[1]}`
if (isMain) {
  runCli(process.argv.slice(2), {
    env: process.env,
    stdout: (line) => process.stdout.write(`${line}\n`),
    stderr: (line) => process.stderr.write(`${line}\n`),
    readStdin,
  })
    .then((code) => {
      process.exitCode = code
    })
    .catch((error: unknown) => {
      // runCli ne lève pas ; ce chemin ne sert qu'à ne jamais finir en silence.
      process.stderr.write(`échec inattendu : ${error instanceof Error ? error.message : String(error)}\n`)
      process.exitCode = 1
    })
}
