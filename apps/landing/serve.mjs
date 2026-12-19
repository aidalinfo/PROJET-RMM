// Serveur statique de la landing, en Node pur (aucune dépendance).
// Développement : `pnpm --filter @rmm/landing dev` (port 3000 par défaut, `PORT` pour en changer).
// Production : image build/landing/Dockerfile, qui sert le seul dossier public (`LANDING_ROOT`) avec un
// cache court (`LANDING_CACHE_CONTROL`).
// Adresse publique du site : `SITE_URL` ci-dessous, seule source des URL absolues des pages (canonical,
// hreflang, og:url, og:image), surchargeable par `LANDING_SITE_URL` (préproduction, autre domaine).
import { createHash } from 'node:crypto'
import { createServer } from 'node:http'
import { readFileSync } from 'node:fs'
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
  '.md': 'text/markdown; charset=utf-8',
  '.txt': 'text/plain; charset=utf-8',
  '.xml': 'application/xml; charset=utf-8'
}

/**
 * Fichiers texte dont le jeton `{{SITE_URL}}` est remplacé à chaque réponse : pages, plan du site
 * (`sitemap.xml`), `robots.txt` et `llms.txt` portent des adresses absolues (issue #178).
 */
const RENDERED = new Set(['.html', '.xml', '.txt'])

/**
 * Adresse publique de la landing, sans barre finale. Les pages HTML n'écrivent jamais le domaine : elles
 * portent le jeton `{{SITE_URL}}`, remplacé à chaque réponse par `renderPage` (issue #167).
 */
export const SITE_URL = 'https://palmi-project.org'
/** Chemin, sur la console, du point d'entrée des formulaires (apps/console/server/api/public/lead.ts). */
export const LEAD_PATH = '/api/public/lead'
/** Défi de preuve de travail ALTCHA (apps/console/server/api/public/altcha-challenge.ts). */
export const CHALLENGE_PATH = '/api/public/altcha-challenge'
export const SITE_URL_TOKEN = '{{SITE_URL}}'
/** Nom d'hôte du site (sans schéma), pour un sous-domaine écrit `app.{{SITE_HOST}}` dans un texte (issue #221). */
export const SITE_HOST_TOKEN = '{{SITE_HOST}}'

/** Valide une adresse de site (https, sans chemin ni requête) et retire la barre finale. */
export function siteUrl (value = SITE_URL) {
  const url = new URL(value)
  if (url.protocol !== 'https:' && url.hostname !== 'localhost' && url.hostname !== '127.0.0.1') {
    throw new Error(`adresse du site non chiffrée : ${value}`)
  }
  if (url.pathname !== '/' || url.search || url.hash) throw new Error(`adresse du site avec un chemin : ${value}`)
  return url.origin
}

/**
 * Version du produit (`softwareVersion` du JSON-LD, issue #201) : celle de `package.json`, posé à côté de
 * ce fichier dans l'image et monté à chaque release par tools/release/version.mjs. Lue au démarrage, jamais
 * écrite dans les pages : une montée de version ne périme pas les pages engagées.
 */
export const VERSION = JSON.parse(readFileSync(new URL('./package.json', import.meta.url), 'utf8')).version
export const VERSION_TOKEN = '{{VERSION}}'

/** Page HTML (ou `sitemap.xml`, `robots.txt`, `llms.txt`) servie : jetons `{{SITE_URL}}` et `{{VERSION}}` remplacés. */
export function renderPage (html, site = SITE_URL, version = VERSION) {
  const origin = siteUrl(site)
  return html.split(SITE_URL_TOKEN).join(origin).split(SITE_HOST_TOKEN).join(new URL(origin).host).split(VERSION_TOKEN).join(version)
}

/**
 * Empreintes CSP (`'sha256-…'`) des scripts en ligne d'une page HTML, `importmap` compris : le navigateur
 * hache le texte exact entre `<script …>` et `</script>`. Les scripts à `src` n'en ont pas besoin.
 */
export function inlineScriptHashes (html) {
  // Données structurées (`application/ld+json`, issue #178) : un bloc de données que le navigateur
  // n'exécute pas, hors de la politique `script-src`.
  return [...html.matchAll(/<script\b(?![^>]*\bsrc=)(?![^>]*\btype="application\/ld\+json")[^>]*>([\s\S]*?)<\/script>/gi)]
    .map((m) => `'sha256-${createHash('sha256').update(m[1], 'utf8').digest('base64')}'`)
}

/**
 * Politique de contenu de la landing (issue #103) : seul le code servi par l'image s'exécute, avec les
 * empreintes des scripts en ligne de la page. Polices et feuilles de style viennent aussi de l'image
 * (vendor/fonts, plus de Google Fonts) : aucune origine tierce. Les styles en ligne restent permis, la page
 * en use (`<style>`, `style=`, propriétés écrites par le script) ; `data:` sert au motif SVG de l'ouverture.
 */
export function contentSecurityPolicy (html = '', { consoleOrigin = '' } = {}) {
  return [
    "default-src 'self'",
    ["script-src 'self'", ...inlineScriptHashes(html)].join(' '),
    "style-src 'self' 'unsafe-inline'",
    "font-src 'self'",
    "img-src 'self' data: blob:",
    // Formulaires (issue #205) : appel à la console, dont l'origine vient de la configuration (CONSOLE_URL).
    ["connect-src 'self'", consoleOrigin].filter(Boolean).join(' '),
    // Widget ALTCHA (issue #205) : sa preuve de travail tourne dans un Worker créé depuis un blob.
    "worker-src 'self' blob:",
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
  'Permissions-Policy': 'camera=(), microphone=(), geolocation=(), payment=()',
  // HSTS (issue #230) : un an, sans `includeSubDomains` ni `preload` (engagements irréversibles pour tout le domaine).
  'Strict-Transport-Security': 'max-age=31536000'
}

/** Crée le serveur (sans l'écouter) qui sert le dossier `root`. */
export function landingServer (root = ROOT, { cacheControl = 'no-store', site = SITE_URL, consoleUrl = '' } = {}) {
  const base = resolve(root)
  const origin = siteUrl(site)
  // Console qui reçoit les formulaires (issue #205) : URL de base configurée, jamais écrite dans les pages.
  const consoleOrigin = consoleUrl ? siteUrl(consoleUrl) : ''
  const leadUrl = consoleOrigin ? `${consoleOrigin}${LEAD_PATH}` : null
  const challengeUrl = consoleOrigin ? `${consoleOrigin}${CHALLENGE_PATH}` : null
  /** Envoie un fichier : jeton `{{SITE_URL}}` remplacé dans les textes, CSP sur les pages HTML. */
  async function send (res, req, file, status) {
    const ext = extname(file)
    const type = TYPES[ext] ?? 'application/octet-stream'
    const html = type.startsWith('text/html')
    const raw = await readFile(file)
    const body = RENDERED.has(ext) ? Buffer.from(renderPage(raw.toString('utf8'), origin), 'utf8') : raw
    const csp = html ? { 'Content-Security-Policy': contentSecurityPolicy(body.toString('utf8'), { consoleOrigin }) } : {}
    res.writeHead(status, {
      'Content-Type': type,
      'Cache-Control': cacheControl,
      ...SECURITY_HEADERS,
      ...csp
    })
    res.end(req.method === 'HEAD' ? undefined : body)
  }
  return createServer(async (req, res) => {
    try {
      const path = decodeURIComponent(new URL(req.url ?? '/', 'http://localhost').pathname)
      // Configuration publique lue par le script des formulaires : adresse du point d'entrée, ou `null`.
      if (path === '/config.json') {
        res.writeHead(200, { 'Content-Type': TYPES['.json'], 'Cache-Control': 'no-store', ...SECURITY_HEADERS })
        res.end(req.method === 'HEAD' ? undefined : JSON.stringify({ leadUrl, challengeUrl }))
        return
      }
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
      await send(res, req, file, 200)
    } catch (err) {
      const missing = err && (err.code === 'ENOENT' || err.code === 'EISDIR' || err.code === 'ENOTDIR')
      if (!missing) {
        console.error(err)
        res.writeHead(500, { 'Content-Type': 'text/plain; charset=utf-8', ...SECURITY_HEADERS }).end('Erreur du serveur')
        return
      }
      // Vraie page 404 (issue #178), dans la langue du chemin demandé ; texte brut si elle manque.
      const english = /^\/en(?:\/|$)/.test(new URL(req.url ?? '/', 'http://localhost').pathname)
      try {
        await send(res, req, join(base, english ? 'en/404.html' : '404.html'), 404)
      } catch {
        res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8', ...SECURITY_HEADERS }).end('Introuvable')
      }
    }
  })
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const port = Number(process.env.PORT) || 3000
  const root = process.env.LANDING_ROOT || ROOT
  const cacheControl = process.env.LANDING_CACHE_CONTROL || 'no-store'
  const site = process.env.LANDING_SITE_URL || SITE_URL
  // CONSOLE_URL : URL de base de la console (https://app.palmi-project.org) ; absente, les formulaires restent inertes.
  const server = landingServer(root, { cacheControl, site, consoleUrl: process.env.CONSOLE_URL || '' })
  server.listen(port, () => console.log(`Landing servie sur http://localhost:${port}/`))
  // Arrêt propre sous Kubernetes (SIGTERM) : Node, PID 1 du conteneur, n'a pas de gestionnaire par défaut.
  for (const signal of ['SIGTERM', 'SIGINT']) process.on(signal, () => server.close(() => process.exit(0)))
}
