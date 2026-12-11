// Serveur statique de la landing, en Node pur (aucune dépendance).
// Développement : `pnpm --filter @rmm/landing dev` (port 3000 par défaut, `PORT` pour en changer).
// Production : image build/landing/Dockerfile, qui sert le seul dossier public (`LANDING_ROOT`) avec un
// cache court (`LANDING_CACHE_CONTROL`).
// Adresse publique du site : `SITE_URL` ci-dessous, seule source des URL absolues des pages (canonical,
// hreflang, og:url, og:image), surchargeable par `LANDING_SITE_URL` (préproduction, autre domaine).
import { createHash } from 'node:crypto'
import { createServer } from 'node:http'
import { readFile, stat } from 'node:fs/promises'
import { extname, join, normalize, relative, resolve, sep } from 'node:path'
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
  '.woff2': 'font/woff2',
  '.md': 'text/markdown; charset=utf-8'
}

/**
 * Adresse publique de la landing, sans barre finale. Les pages HTML n'écrivent jamais le domaine : elles
 * portent le jeton `{{SITE_URL}}`, remplacé à chaque réponse par `renderPage` (issue #167).
 */
export const SITE_URL = 'https://palmi-project.org'
export const SITE_URL_TOKEN = '{{SITE_URL}}'

/** Valide une adresse de site (https, sans chemin ni requête) et retire la barre finale. */
export function siteUrl (value = SITE_URL) {
  const url = new URL(value)
  if (url.protocol !== 'https:' && url.hostname !== 'localhost' && url.hostname !== '127.0.0.1') {
    throw new Error(`adresse du site non chiffrée : ${value}`)
  }
  if (url.pathname !== '/' || url.search || url.hash) throw new Error(`adresse du site avec un chemin : ${value}`)
  return url.origin
}

/** Page HTML servie : le jeton `{{SITE_URL}}` remplacé par l'adresse du site. */
export function renderPage (html, site = SITE_URL) {
  return html.split(SITE_URL_TOKEN).join(siteUrl(site))
}

/**
 * Empreintes CSP (`'sha256-…'`) des scripts en ligne d'une page HTML, `importmap` compris : le navigateur
 * hache le texte exact entre `<script …>` et `</script>`. Les scripts à `src` n'en ont pas besoin.
 */
export function inlineScriptHashes (html) {
  return [...html.matchAll(/<script\b(?![^>]*\bsrc=)[^>]*>([\s\S]*?)<\/script>/gi)]
    .map((m) => `'sha256-${createHash('sha256').update(m[1], 'utf8').digest('base64')}'`)
}

/**
 * Politique de contenu de la landing (issue #103) : seul le code servi par l'image s'exécute, avec les
 * empreintes des scripts en ligne de la page. Polices et feuilles de style viennent aussi de l'image
 * (vendor/fonts, plus de Google Fonts) : aucune origine tierce. Les styles en ligne restent permis, la page
 * en use (`<style>`, `style=`, propriétés écrites par le script) ; `data:` sert au motif SVG de l'ouverture.
 */
export function contentSecurityPolicy (html = '') {
  return [
    "default-src 'self'",
    ["script-src 'self'", ...inlineScriptHashes(html)].join(' '),
    "style-src 'self' 'unsafe-inline'",
    "font-src 'self'",
    "img-src 'self' data: blob:",
    "connect-src 'self'",
    "object-src 'none'",
    "base-uri 'none'",
    "form-action 'none'",
    "frame-ancestors 'none'"
  ].join('; ')
}

/** En-têtes de sécurité de toutes les réponses ; la CSP s'ajoute aux pages HTML. */
export const SECURITY_HEADERS = {
  'X-Content-Type-Options': 'nosniff',
  'Referrer-Policy': 'strict-origin-when-cross-origin',
  'X-Frame-Options': 'DENY',
  'Cross-Origin-Opener-Policy': 'same-origin',
  'Permissions-Policy': 'camera=(), microphone=(), geolocation=(), payment=()'
}

/** Crée le serveur (sans l'écouter) qui sert le dossier `root`. */
export function landingServer (root = ROOT, { cacheControl = 'no-store', site = SITE_URL } = {}) {
  const base = resolve(root)
  const origin = siteUrl(site)
  return createServer(async (req, res) => {
    try {
      const path = decodeURIComponent(new URL(req.url ?? '/', 'http://localhost').pathname)
      let file = normalize(join(base, path))
      // pas de sortie du dossier servi
      if (file !== base && !file.startsWith(base + sep)) {
        res.writeHead(403, SECURITY_HEADERS).end('Interdit')
        return
      }
      if ((await stat(file).catch(() => null))?.isDirectory()) {
        // `/en` → `/en/` : les chemins relatifs de la page (`../vendor/…`) se résolvent depuis le dossier.
        if (!path.endsWith('/')) {
          // cible tirée du dossier résolu (jamais du chemin reçu : `//hôte/..` mènerait ailleurs)
          const target = `/${relative(base, file).split(sep).map(encodeURIComponent).join('/')}/`.replace(/^\/+/, '/')
          res.writeHead(301, { Location: target, ...SECURITY_HEADERS }).end()
          return
        }
        file = join(file, 'index.html')
      }
      const type = TYPES[extname(file)] ?? 'application/octet-stream'
      const html = type.startsWith('text/html')
      const raw = await readFile(file)
      const body = html ? Buffer.from(renderPage(raw.toString('utf8'), origin), 'utf8') : raw
      const csp = html ? { 'Content-Security-Policy': contentSecurityPolicy(body.toString('utf8')) } : {}
      res.writeHead(200, {
        'Content-Type': type,
        'Cache-Control': cacheControl,
        ...SECURITY_HEADERS,
        ...csp
      })
      res.end(req.method === 'HEAD' ? undefined : body)
    } catch (err) {
      const missing = err && (err.code === 'ENOENT' || err.code === 'EISDIR')
      res.writeHead(missing ? 404 : 500, { 'Content-Type': 'text/plain; charset=utf-8', ...SECURITY_HEADERS })
      res.end(missing ? 'Introuvable' : 'Erreur du serveur')
      if (!missing) console.error(err)
    }
  })
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const port = Number(process.env.PORT) || 3000
  const root = process.env.LANDING_ROOT || ROOT
  const cacheControl = process.env.LANDING_CACHE_CONTROL || 'no-store'
  const site = process.env.LANDING_SITE_URL || SITE_URL
  const server = landingServer(root, { cacheControl, site })
  server.listen(port, () => console.log(`Landing servie sur http://localhost:${port}/`))
  // Arrêt propre sous Kubernetes (SIGTERM) : Node, PID 1 du conteneur, n'a pas de gestionnaire par défaut.
  for (const signal of ['SIGTERM', 'SIGINT']) process.on(signal, () => server.close(() => process.exit(0)))
}
