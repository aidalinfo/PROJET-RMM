// Serveur statique de la landing, en Node pur (aucune dépendance).
// Développement : `pnpm --filter @rmm/landing dev` (port 3000 par défaut, `PORT` pour en changer).
// Production : image build/landing/Dockerfile, qui sert le seul dossier public (`LANDING_ROOT`) avec un
// cache court (`LANDING_CACHE_CONTROL`).
import { createServer } from 'node:http'
import { readFile, stat } from 'node:fs/promises'
import { extname, join, normalize, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = fileURLToPath(new URL('.', import.meta.url))

export const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.webp': 'image/webp',
  '.png': 'image/png',
  '.md': 'text/markdown; charset=utf-8'
}

/** Crée le serveur (sans l'écouter) qui sert le dossier `root`. */
export function landingServer (root = ROOT, { cacheControl = 'no-store' } = {}) {
  const base = resolve(root)
  return createServer(async (req, res) => {
    try {
      const path = decodeURIComponent(new URL(req.url ?? '/', 'http://localhost').pathname)
      let file = normalize(join(base, path))
      // pas de sortie du dossier servi
      if (file !== base && !file.startsWith(base + sep)) {
        res.writeHead(403).end('Interdit')
        return
      }
      if ((await stat(file).catch(() => null))?.isDirectory()) file = join(file, 'index.html')
      const body = await readFile(file)
      res.writeHead(200, {
        'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream',
        'Cache-Control': cacheControl,
        'X-Content-Type-Options': 'nosniff'
      })
      res.end(req.method === 'HEAD' ? undefined : body)
    } catch (err) {
      const missing = err && (err.code === 'ENOENT' || err.code === 'EISDIR')
      res.writeHead(missing ? 404 : 500, { 'Content-Type': 'text/plain; charset=utf-8' })
      res.end(missing ? 'Introuvable' : 'Erreur du serveur')
      if (!missing) console.error(err)
    }
  })
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const port = Number(process.env.PORT) || 3000
  const root = process.env.LANDING_ROOT || ROOT
  const cacheControl = process.env.LANDING_CACHE_CONTROL || 'no-store'
  const server = landingServer(root, { cacheControl })
  server.listen(port, () => console.log(`Landing servie sur http://localhost:${port}/`))
  // Arrêt propre sous Kubernetes (SIGTERM) : Node, PID 1 du conteneur, n'a pas de gestionnaire par défaut.
  for (const signal of ['SIGTERM', 'SIGINT']) process.on(signal, () => server.close(() => process.exit(0)))
}
