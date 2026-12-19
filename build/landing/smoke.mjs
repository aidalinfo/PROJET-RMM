// Essai de fumée de l'image de la landing (cible `smoke` du Dockerfile), lancé DANS l'image finale :
// le point d'entrée démarre et sert la page, le favicon, une image et chaque police déclarée par la page
// avec leur type ; les fichiers du paquet qui ne sont pas publics (serveur, README, tests) ne sont pas servis.
import { spawn } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { SITE_URL } from '/app/serve.mjs'

const server = spawn(process.execPath, ['/app/serve.mjs'], {
  env: { ...process.env, PORT: '3999' },
  stdio: 'inherit',
})
const fail = (message) => {
  console.error(`ÉCHEC : ${message}`)
  server.kill('SIGTERM')
  process.exit(1)
}
// Licences de l'image (issue #257, AGPL-3.0) : dossier documenté, cinq fichiers non vides, texte de la licence
// complet, mention d'absence de garantie, lien vers le source de la version et notices propres à l'image.
{
  const dir = '/usr/share/licenses/palmi'
  const read = (name) => {
    try {
      return readFileSync(`${dir}/${name}`, 'utf8')
    } catch {
      return ''
    }
  }
  for (const name of ['LICENSE', 'NOTICE', 'COPYRIGHT.txt', 'SOURCE.txt', 'THIRD-PARTY-NOTICES.txt']) {
    if (read(name).trim() === '') fail(`${dir}/${name} absent ou vide`)
  }
  if (!read('LICENSE').includes('GNU AFFERO GENERAL PUBLIC LICENSE')) fail('LICENSE : texte de l\'AGPL absent')
  if (!read('COPYRIGHT.txt').includes('SANS AUCUNE GARANTIE')) fail('COPYRIGHT.txt : absence de garantie non mentionnée')
  // Source exact (issue #257) : archive du tag (release), archive du commit (dépôt configuré) ou mention explicite
  // « non configuré » ; jamais de version littérale ni de repli vers un dépôt qu'on n'a pas construit.
  const source = read('SOURCE.txt')
  if (source.includes('<version>')) fail('SOURCE.txt : version littérale')
  if (!/\/archive\/(refs\/tags\/v\d+\.\d+\.\d+|[0-9a-f]{40})\.tar\.gz/.test(source) && !/NON CONFIGUR/.test(source)) {
    fail('SOURCE.txt : ni lien vers le source exact ni mention « non configuré »')
  }
  for (const page of ['/app/public/open-source/index.html', '/app/public/en/open-source/index.html']) {
    let html = ''
    try { html = readFileSync(page, 'utf8') } catch { fail(`${page} absente`) }
    if (!html.includes('class="source-deploye"')) fail(`${page} : mention de la version déployée absente (figer-source.mjs)`)
  }
  if (!read('THIRD-PARTY-NOTICES.txt').includes('ALTCHA')) fail('THIRD-PARTY-NOTICES.txt : notices de l\'image absentes')
}

const base = 'http://127.0.0.1:3999'
let page = null
for (let attempt = 0; attempt < 40 && !page; attempt += 1) {
  await new Promise((done) => setTimeout(done, 250))
  try {
    page = await fetch(`${base}/`)
  } catch {
    // pas encore à l'écoute
  }
}
if (!page) fail('la landing ne répond pas')
const body = await page.text()
if (page.status !== 200 || !body.includes('<title>PALMI')) fail(`page d'accueil : ${page.status}`)
if (page.headers.get('cache-control') !== 'public, max-age=300') fail(`cache : ${page.headers.get('cache-control')}`)
// Issue #103 : politique de contenu posée, polices servies par l'image elle-même.
const csp = page.headers.get('content-security-policy') ?? ''
if (!/script-src 'self' 'sha256-/.test(csp)) fail(`CSP : ${csp}`)
if (!csp.split('; ').includes("font-src 'self'") || /https?:/.test(csp)) fail(`CSP, origine tierce : ${csp}`)
if (/fonts\.googleapis|fonts\.gstatic/.test(body)) fail('la page charge encore Google Fonts')
// Polices : chaque fichier des @font-face de la page est dans l'image, en woff2, pour les deux familles.
const fonts = [...new Set([...body.matchAll(/url\("?(vendor\/fonts\/[^")]+\.woff2)"?\)/g)].map((m) => `/${m[1]}`))]
for (const family of ['geist-sans/Geist-', 'geist-mono/GeistMono-']) {
  if (!fonts.some((path) => path.includes(`/${family}`))) fail(`police ${family} absente de la page`)
}
for (const path of fonts) {
  const response = await fetch(base + path)
  const bytes = Buffer.from(await response.arrayBuffer())
  if (response.status !== 200 || response.headers.get('content-type') !== 'font/woff2') fail(`${path} : ${response.status} ${response.headers.get('content-type')}`)
  if (bytes.subarray(0, 4).toString('latin1') !== 'wOF2') fail(`${path} : pas un fichier woff2`)
}
// Issue #167 : adresses absolues remplacées (jeton absent), version anglaise et images de partage servies.
if (body.includes('{{SITE_URL}}') || !body.includes(`<link rel="canonical" href="${SITE_URL}/">`)) fail('adresse du site non remplacée')
if (!body.includes(`<meta property="og:image" content="${SITE_URL}/partage/palmi-fr.png">`)) fail('og:image absente')
const en = await fetch(`${base}/en/`)
const enBody = await en.text()
if (en.status !== 200 || !enBody.includes('<html lang="en">') || !enBody.includes(`${SITE_URL}/partage/palmi-en.png`)) fail(`version anglaise : ${en.status}`)
const enRedirect = await fetch(`${base}/en`, { redirect: 'manual' })
await enRedirect.text()
if (enRedirect.status !== 301 || enRedirect.headers.get('location') !== '/en/') fail(`/en : ${enRedirect.status}`)
// Issue #178 : site multi-pages. Pages intérieures (fr, en), redirection sans barre finale, vraie 404 en
// HTML, plan du site et robots.txt avec les adresses de SITE_URL.
for (const path of ['/fonctionnalites/', '/fonctionnalites/bureau-a-distance/', '/msp/', '/securite/', '/open-source/', '/hebergement/', '/tarifs/', '/faq/', '/documentation/', '/documentation/installation/', '/plan-du-site/', '/en/features/', '/en/msp/', '/en/docs/']) {
  const response = await fetch(base + path)
  const text = await response.text()
  if (response.status !== 200 || !text.includes(`<link rel="canonical" href="${SITE_URL}${path}">`)) fail(`${path} : ${response.status}`)
}
const noSlash = await fetch(`${base}/msp`, { redirect: 'manual' })
await noSlash.text()
if (noSlash.status !== 301 || noSlash.headers.get('location') !== '/msp/') fail(`/msp : ${noSlash.status}`)
const missing = await fetch(`${base}/page-absente/`)
const missingBody = await missing.text()
if (missing.status !== 404 || !missingBody.includes('<meta name="robots" content="noindex">')) fail(`404 : ${missing.status}`)
const sitemap = await (await fetch(`${base}/sitemap.xml`)).text()
if (!sitemap.includes(`<loc>${SITE_URL}/msp/</loc>`)) fail('sitemap.xml sans les pages du site')
const robots = await (await fetch(`${base}/robots.txt`)).text()
if (!robots.includes(`Sitemap: ${SITE_URL}/sitemap.xml`)) fail('robots.txt sans le plan du site')
const expected = { '/partage/palmi-fr.png': 'image/png', '/partage/palmi-en.png': 'image/png', '/palmi-tuile.svg': 'image/svg+xml', '/ecrans/02-parc-sombre.webp': 'image/webp', '/ecrans/05-confirmation-clair.webp': 'image/webp', '/email/rmm-hub.png': 'image/png', '/juridique/cgu.html': 'text/html', '/juridique/juridique.css': 'text/css', '/palmi.css': 'text/css', '/palmi-logos.svg': 'image/svg+xml', '/site.css': 'text/css', '/site.js': 'text/javascript', '/icones.svg': 'image/svg+xml', '/llms.txt': 'text/plain', '/llms-full.txt': 'text/plain' }
for (const [path, type] of Object.entries(expected)) {
  const response = await fetch(base + path)
  await response.arrayBuffer()
  if (response.status !== 200 || !response.headers.get('content-type').startsWith(type)) fail(`${path} : ${response.status}`)
}
// Issue #169 : pages juridiques au thème PALMI (theme-color et jetons de la landing).
const legal = await (await fetch(`${base}/juridique/annexe-rgpd.html`)).text()
if (!legal.includes('<meta name="theme-color" content="#2b0e34">') || !legal.includes('href="../palmi.css"')) fail('pages juridiques : thème PALMI absent')
for (const path of ['/serve.mjs', '/README.md', '/package.json', '/tests/landing.test.mjs']) {
  const response = await fetch(base + path)
  await response.text()
  if (response.status !== 404) fail(`${path} servi (${response.status})`)
}
server.kill('SIGTERM')
console.log(`image de la landing : fumée OK (${fonts.length} polices)`)
