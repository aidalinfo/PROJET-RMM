// Vérifications statiques de la landing et de son serveur de développement (node:test, sans dépendance).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { ordinaire } from './ordinaire.mjs'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, extname, join, relative, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import { SITE_URL, contentSecurityPolicy, inlineScriptHashes, landingServer, renderPage, siteUrl } from '../serve.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const html = ordinaire(readFileSync(join(ROOT, 'index.html'), 'utf8'))
// Version anglaise (issue #167), servie à /en/.
const htmlEn = readFileSync(join(ROOT, 'en/index.html'), 'utf8')
const PAGES = { 'index.html': html, 'en/index.html': htmlEn }

/** Fichiers texte du paquet (html, js, mjs, md, txt, xml, css), hors node_modules et hors code tiers copié (vendor/). */
function textFiles (dir = ROOT) {
  const out = []
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || (dir === ROOT && name === 'vendor')) continue
    const p = join(dir, name)
    if (statSync(p).isDirectory()) out.push(...textFiles(p))
    else if (['.html', '.js', '.mjs', '.md', '.txt', '.xml', '.css'].includes(extname(p))) out.push(p)
  }
  return out
}

/** Fichier visé par une référence relative (ou absolue depuis la racine du site) lue dans la page `name`. */
function refFile (name, ref) {
  const path = ref.split(/[?#]/)[0]
  return path.startsWith('/') ? join(ROOT, path) : join(ROOT, dirname(name), path)
}

function isRelative (url) {
  // `{{SITE_URL}}/…` : adresse absolue, jeton remplacé par serve.mjs (issue #167).
  return !/^(?:[a-z][a-z0-9+.-]*:|\/\/|#|data:|\{\{SITE_URL\}\})/i.test(url) && url !== ''
}

test('chaque src, href et url() relatif des deux pages pointe vers un fichier existant', () => {
  for (const [name, page] of Object.entries(PAGES)) {
    const refs = [
      ...[...page.matchAll(/\b(?:src|href)="([^"]*)"/g)].map((m) => m[1]),
      ...[...page.matchAll(/\burl\("?([^")]+)"?\)/g)].map((m) => m[1])
    ].filter(isRelative)
    assert.ok(refs.length > 0, `${name} : aucune référence relative trouvée`)
    // `en/`, `../` : un dossier, servi par son index.html ; `/…` : depuis la racine du site (issue #178)
    for (const ref of refs) {
      const file = refFile(name, ref)
      assert.ok(existsSync(file), `${name} : ${ref} introuvable`)
      assert.ok(!relative(ROOT, file).startsWith('..'), `${name} : ${ref} sort du dossier servi`)
    }
  }
})

test('chaque import relatif des scripts pointe vers un fichier existant', () => {
  const sources = textFiles().filter((f) => /\.(m?js|html)$/.test(f))
  for (const f of sources) {
    const code = readFileSync(f, 'utf8')
    const specs = [
      ...code.matchAll(/\bimport\s[^'"]*?from\s*['"](\.{1,2}\/[^'"]+)['"]/g),
      ...code.matchAll(/\bimport\(\s*['"](\.{1,2}\/[^'"]+)['"]\s*\)/g)
    ].map((m) => m[1])
    for (const s of specs) assert.ok(existsSync(join(dirname(f), s)), `${relative(ROOT, f)} : ${s} introuvable`)
  }
})

// La landing PALMI n'a plus de scène 3D : ni three.js, ni importmap, ni module, ni script externe.
test('la page ne charge ni scène 3D ni script externe', () => {
  for (const page of Object.values(PAGES)) {
    assert.ok(!/<script type="importmap">/.test(page), 'importmap présente')
    // Seul `/site.js` (même origine, formulaires du pied, issue #205) est chargé par `src`.
    assert.deepEqual([...page.matchAll(/<script\b[^>]*\bsrc="([^"]*)"/g)].map((m) => m[1]), ['/site.js'], 'script externe chargé')
    assert.ok(!/\bthree\b|scene\.js|ecrans\.js|WebGL/i.test(page), 'trace de la scène 3D')
  }
  assert.ok(!existsSync(join(ROOT, 'vendor/three')), 'vendor/three encore présent')
})

// Issue #103 : polices comprises, la page ne charge rien d'un tiers (plus de Google Fonts).
test('aucune ressource tierce : ni URL absolue chargée, ni CDN, ni Google Fonts', () => {
  for (const f of textFiles().filter((x) => /\.(html|m?js)$/.test(x) && !x.includes(`${join('tests', '')}`))) {
    // Un lien de navigation (`<a href>`, ex. la CNIL dans la page de confidentialité) ne charge rien :
    // seuls `src`, `<link href>` et les feuilles de style comptent.
    const code = readFileSync(f, 'utf8').replace(/<a\b[^>]*>/g, '<a>')
    for (const [, url] of code.matchAll(/\b(?:src|href)\s*=\s*["']((?:https?:)?\/\/[^"']+)["']/g)) {
      assert.fail(`${relative(ROOT, f)} charge ${url}`)
    }
    for (const [, url] of code.matchAll(/\burl\(\s*["']?((?:https?:)?\/\/[^"')]+)/g)) {
      assert.fail(`${relative(ROOT, f)} charge ${url} depuis une feuille de style`)
    }
    assert.ok(!/@import\b/.test(code), `${relative(ROOT, f)} importe une feuille de style`)
    assert.ok(!/fonts\.googleapis\.com|fonts\.gstatic\.com/.test(code), `${relative(ROOT, f)} référence Google Fonts`)
    assert.ok(!/cdn\.jsdelivr\.net|unpkg\.com|cdnjs\./.test(code), `${relative(ROOT, f)} référence un CDN`)
  }
})

/** Fichiers sous `dir`, chemins relatifs à `dir` avec des `/`. */
function walk (dir, d = dir) {
  return readdirSync(d).flatMap((n) => statSync(join(d, n)).isDirectory() ? walk(dir, join(d, n)) : [relative(dir, join(d, n)).split('\\').join('/')])
}

// vendor/<paquet>/integrity.json décrit un paquet npm copié sans modification : les polices Geist et le widget ALTCHA.
const VENDORED = {
  'fonts/geist': 'geist',
  // Widget ALTCHA (issue #205), MIT, servi par le site : aucun CDN.
  altcha: 'altcha'
}

test('chaque fichier de vendor/ vient du paquet npm déclaré (empreintes)', () => {
  const vendor = join(ROOT, 'vendor')
  const declared = walk(vendor).filter((f) => f.endsWith('/integrity.json')).map((f) => f.slice(0, -'/integrity.json'.length)).sort()
  assert.deepEqual(declared, Object.keys(VENDORED).sort(), 'paquets de vendor/ différents de la liste attendue')
  for (const unowned of walk(vendor).filter((f) => !declared.some((d) => f.startsWith(`${d}/`)))) {
    assert.fail(`vendor/${unowned} n'appartient à aucun paquet déclaré`)
  }
  for (const [sub, name] of Object.entries(VENDORED)) {
    const dir = join(vendor, sub)
    const manifest = JSON.parse(readFileSync(join(dir, 'integrity.json'), 'utf8'))
    assert.equal(manifest.package, name)
    assert.match(manifest.version, /^\d+\.\d+\.\d+$/)
    assert.match(manifest.tarballIntegrity, /^sha512-/)
    assert.ok(Object.keys(manifest.files).some((f) => /^LICENSE(\.txt)?$/.test(f)), `vendor/${sub} : licence absente`)
    if (sub.startsWith('fonts/')) assert.equal(manifest.license, 'OFL-1.1', `vendor/${sub} : licence ${manifest.license}`)
    const present = walk(dir).filter((f) => f !== 'integrity.json').sort()
    assert.deepEqual(present, Object.keys(manifest.files).sort(), `fichiers de vendor/${sub} différents de integrity.json`)
    for (const [file, sha] of Object.entries(manifest.files)) {
      assert.equal(createHash('sha256').update(readFileSync(join(dir, file))).digest('hex'), sha, `vendor/${sub}/${file} modifié`)
    }
  }
})

/** Règles @font-face de la page : famille, graisses [min, max] et fichier. */
function fontFaces () {
  return [...html.matchAll(/@font-face\s*\{([^}]*)\}/g)].map(([, body]) => {
    const family = body.match(/font-family:\s*"([^"]+)"/)?.[1]
    const weight = body.match(/font-weight:\s*(\d+)(?:\s+(\d+))?/)
    const src = [...body.matchAll(/url\("?([^")]+)"?\)\s*format\("([^"]+)"\)/g)].map((m) => ({ url: m[1], format: m[2] }))
    return { family, weights: weight ? [Number(weight[1]), Number(weight[2] ?? weight[1])] : null, src }
  })
}

test('les polices sont déclarées en local et servies depuis vendor/fonts', () => {
  const faces = fontFaces()
  assert.deepEqual([...new Set(faces.map((f) => f.family))].sort(), ['Geist', 'Geist Mono'])
  const used = new Set()
  for (const face of faces) {
    assert.ok(face.weights, `${face.family} : graisse absente`)
    assert.equal(face.src.length, 1, `${face.family} : une seule source attendue`)
    const { url, format } = face.src[0]
    assert.equal(format, 'woff2')
    assert.match(url, /^vendor\/fonts\/[^/]+\/[^?#]+\.woff2$/, `${face.family} : ${url}`)
    assert.ok(existsSync(join(ROOT, url)), `${url} introuvable`)
    assert.equal(readFileSync(join(ROOT, url)).subarray(0, 4).toString('latin1'), 'wOF2', `${url} n'est pas un woff2`)
    used.add(url)
  }
  const shipped = walk(join(ROOT, 'vendor/fonts')).filter((f) => f.endsWith('.woff2')).map((f) => `vendor/fonts/${f}`)
  assert.deepEqual(shipped.sort(), [...used].sort(), 'polices copiées et polices déclarées différentes')
  // familles des variables CSS de la page
  for (const v of ['--sans', '--mono']) {
    const family = readFileSync(join(ROOT, 'palmi.css'), 'utf8').match(new RegExp(`${v}:\\s*"([^"]+)"`))?.[1]
    assert.ok(faces.some((f) => f.family === family), `${v} : ${family} sans @font-face`)
  }
  // pages juridiques : polices déclarées par la page d'accueil
  const legalCss = readFileSync(join(ROOT, 'juridique/juridique.css'), 'utf8')
  for (const [, url] of legalCss.matchAll(/url\("\.\.\/([^"]+)"\)/g)) assert.ok(used.has(url), `juridique.css : ${url} non déclarée par index.html`)
  // préchargements : des polices déclarées, avec crossorigin (sinon téléchargées deux fois)
  const preloads = [...html.matchAll(/<link rel="preload"[^>]*>/g)].map((m) => m[0])
  assert.ok(preloads.length > 0, 'aucune police préchargée')
  for (const link of preloads) {
    assert.ok(used.has(link.match(/href="([^"]+)"/)[1]), link)
    assert.match(link, /as="font" type="font\/woff2" crossorigin/, link)
  }
})

test('la politique de contenu autorise les seuls scripts du même domaine et les scripts en ligne de la page', () => {
  assert.equal(inlineScriptHashes(htmlEn).length, 2, 'en/index.html : scripts en ligne')
  const csp = contentSecurityPolicy(html)
  const scriptSrc = csp.split('; ').find((d) => d.startsWith('script-src '))
  const hashes = inlineScriptHashes(html)
  // deux scripts en ligne : la classe `js` posée dans l'en-tête, et le script de page
  assert.equal(hashes.length, 2, `scripts en ligne : ${hashes.length}`)
  assert.equal(scriptSrc, ["script-src 'self'", ...hashes].join(' '))
  assert.ok(!/unsafe-inline|unsafe-eval|https?:/.test(scriptSrc), scriptSrc)
  for (const d of ["default-src 'self'", "object-src 'none'", "base-uri 'none'", "frame-ancestors 'none'"]) {
    assert.ok(csp.split('; ').includes(d), `${d} absent`)
  }
  // polices et feuilles de style de la seule image (plus de Google Fonts) : aucune origine tierce
  assert.ok(csp.split('; ').includes("font-src 'self'"), csp)
  assert.ok(csp.split('; ').includes("style-src 'self' 'unsafe-inline'"), csp)
  assert.ok(!/https?:|googleapis|gstatic/.test(csp), csp)
  // empreinte telle que le navigateur la calcule : texte exact entre les balises
  const first = html.match(/<script>([\s\S]*?)<\/script>/)[1]
  assert.ok(hashes.includes(`'sha256-${createHash('sha256').update(first).digest('base64')}'`))
})

// Exception : projet de mentions légales et de confidentialité (issue #221), texte juridique repris tel quel, qui emploie le
// cadratin (avant « après activation seulement ») et le demi-cadratin (entre UE et États-Unis).
const TIRETS_JURIDIQUES = ['juridique/projet/mentions-legales.html', 'juridique/projet/confidentialite.html', 'juridique/projet/legal-notice.en.html', 'juridique/projet/privacy.en.html', 'site/juridique.mjs', 'tests/juridique.test.mjs']

test('aucun tiret cadratin ni demi-cadratin dans les textes', () => {
  for (const f of textFiles().filter((x) => !TIRETS_JURIDIQUES.includes(relative(ROOT, x).split(sep).join('/')))) {
    const lines = readFileSync(f, 'utf8').split('\n')
    lines.forEach((line, i) => {
      assert.ok(!/[\u2013\u2014]/.test(line), `${relative(ROOT, f)}:${i + 1} contient un tiret long`)
    })
  }
})

test("aucune occurrence de l'ancien nom de travail", () => {
  for (const f of textFiles()) {
    assert.ok(!/luc[a]rne/i.test(readFileSync(f, 'utf8')), `${relative(ROOT, f)} contient l'ancien nom`)
  }
})

test('la page porte le nom PALMI et plus « Pulse RMM »', () => {
  for (const page of Object.values(PAGES)) {
    assert.match(page, /<title>PALMI · /)
    assert.ok(!/Pulse RMM/.test(page), 'ancien nom « Pulse RMM » dans la page')
  }
})

// Écrans de la console (maquette, données fictives) : celui de l'ouverture et un par onglet des fonctions.
test('chaque écran référencé existe, et chaque onglet des fonctions a le sien', () => {
  const imgs = [...html.matchAll(/src="(ecrans\/[^"]+\.webp)"/g)].map((m) => m[1])
  assert.ok(imgs.length >= 2, `écrans référencés : ${imgs.join(', ')}`)
  for (const s of imgs) assert.ok(existsSync(join(ROOT, s)), `${s} introuvable`)
  const tabs = [...html.matchAll(/data-scr="([^"]+)"/g)].map((m) => m[1])
  assert.equal(tabs.length, 4, `onglets : ${tabs.join(', ')}`)
  for (const k of tabs) assert.ok(existsSync(join(ROOT, 'ecrans', `${k}-clair.webp`)), `ecrans/${k}-clair.webp introuvable`)
  for (const f of readdirSync(join(ROOT, 'ecrans'))) {
    assert.equal(readFileSync(join(ROOT, 'ecrans', f)).subarray(8, 12).toString('latin1'), 'WEBP', `${f} n'est pas un WebP`)
  }
})

test('le serveur de développement sert la page et les scripts avec le bon type', async (t) => {
  const server = landingServer(ROOT)
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const base = `http://127.0.0.1:${server.address().port}`
  const page = await fetch(`${base}/`)
  assert.equal(page.status, 200)
  assert.match(page.headers.get('content-type'), /^text\/html/)
  const icon = await fetch(`${base}/palmi-tuile.svg`)
  assert.equal(icon.status, 200)
  assert.equal(icon.headers.get('content-type'), 'image/svg+xml')
  const screen = await fetch(`${base}/ecrans/02-parc-sombre.webp`)
  assert.equal(screen.status, 200)
  assert.equal(screen.headers.get('content-type'), 'image/webp')
  await screen.arrayBuffer(); await page.text(); await icon.text()
  const outside = await fetch(`${base}/..%2F..%2Fpackage.json`)
  assert.notEqual(outside.status, 200)
  await outside.text()
})

test("le serveur applique l'en-tête de cache demandé (image de production)", async (t) => {
  const server = landingServer(ROOT, { cacheControl: 'public, max-age=300' })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const page = await fetch(`http://127.0.0.1:${server.address().port}/`)
  assert.equal(page.headers.get('cache-control'), 'public, max-age=300')
  assert.equal(page.headers.get('x-content-type-options'), 'nosniff')
  await page.text()
})

test('le serveur pose la politique de contenu et les en-têtes de sécurité (issue #103)', async (t) => {
  const server = landingServer(ROOT)
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const base = `http://127.0.0.1:${server.address().port}`
  const page = await fetch(`${base}/`)
  assert.equal(page.headers.get('content-security-policy'), contentSecurityPolicy(await page.text()))
  assert.equal(page.headers.get('x-frame-options'), 'DENY')
  assert.equal(page.headers.get('referrer-policy'), 'strict-origin-when-cross-origin')
  // HSTS (issue #230) : un an exactement, ni sous-domaines ni preload, sur les pages comme sur les 404.
  assert.equal(page.headers.get('strict-transport-security'), 'max-age=31536000')
  const font = await fetch(`${base}/vendor/fonts/geist/fonts/geist-sans/Geist-Regular.woff2`)
  assert.equal(font.status, 200)
  assert.equal(font.headers.get('content-type'), 'font/woff2')
  assert.equal(font.headers.get('x-content-type-options'), 'nosniff')
  assert.equal(Buffer.from(await font.arrayBuffer()).subarray(0, 4).toString('latin1'), 'wOF2')
  const missing = await fetch(`${base}/absent.html`)
  assert.equal(missing.status, 404)
  assert.equal(missing.headers.get('x-frame-options'), 'DENY')
  assert.equal(missing.headers.get('strict-transport-security'), 'max-age=31536000')
  await missing.text()
})

// build/landing/Dockerfile ne copie dans l'image que index.html, les *.svg de la racine, ecrans/, vendor/
// (polices), juridique/ et email/ : une page qui référencerait un autre fichier serait cassée en production
// seulement.
test("chaque fichier relatif référencé par la page est copié dans l'image de production", () => {
  const dockerfile = readFileSync(join(ROOT, '../../build/landing/Dockerfile'), 'utf8')
  for (const copied of ['index.html', 'palmi.css', '*.svg', 'ecrans', 'vendor', 'email', 'juridique']) {
    assert.ok(dockerfile.includes(`apps/landing/${copied}`), `le Dockerfile ne copie plus apps/landing/${copied}`)
  }
  for (const copied of ['en', 'partage']) {
    assert.ok(dockerfile.includes(`COPY apps/landing/${copied} /app/public/${copied}`), `le Dockerfile ne copie pas apps/landing/${copied}`)
  }
  for (const [name, page] of Object.entries(PAGES)) {
    const refs = [
      ...[...page.matchAll(/\b(?:src|href)="([^"]*)"/g)].map((m) => m[1]),
      ...[...page.matchAll(/\burl\("?([^")]+)"?\)/g)].map((m) => m[1])
    ].filter(isRelative)
    assert.ok(refs.some((r) => /^(?:\.\.\/)?vendor\/fonts\//.test(r)), `${name} : aucune police de vendor/fonts référencée`)
    for (const ref of refs) {
      // chemin depuis la racine publique, `en/`, `../` et `/…` résolus : son premier segment doit être copié
      // (un fichier de la racine, ou un dossier copié en entier ; issue #178 : pages du site multi-pages)
      const path = relative(ROOT, refFile(name, ref)).split('\\').join('/')
      const top = path.split('/')[0] || 'index.html'
      const copied = dockerfile.includes(`apps/landing/${top} `) || dockerfile.includes(`apps/landing/${top}\n`) || (top.endsWith('.svg') && dockerfile.includes('apps/landing/*.svg'))
      assert.ok(copied, `${name} : ${ref} ne serait pas dans l'image`)
    }
  }
  // images de partage : adresses absolues, chemins de partage/
  for (const page of Object.values(PAGES)) {
    for (const [, path] of page.matchAll(/content="\{\{SITE_URL\}\}\/([^"]+\.png)"/g)) assert.match(path, /^partage\/[^/]+\.png$/)
  }
})

// Signe des courriels de la console (#138) : cité par https://rmm.pulsemyit.fr/email/rmm-hub.png dans les
// courriels envoyés avant que la console ne le serve elle-même (apps/console/public/email/rmm-hub.png,
// à son URL de base). Gardé pour ces courriels déjà reçus. Il doit rester servi en PNG, sans politique qui
// empêcherait un webmail ou un proxy d'images de l'afficher depuis une autre origine.
test('le signe des courriels de la console est servi en PNG, chargeable depuis une autre origine (#138)', async (t) => {
  const bytes = readFileSync(join(ROOT, 'email/rmm-hub.png'))
  assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a')
  assert.deepEqual([bytes.readUInt32BE(16), bytes.readUInt32BE(20)], [60, 60])
  const server = landingServer(ROOT, { cacheControl: 'public, max-age=300' })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const mark = await fetch(`http://127.0.0.1:${server.address().port}/email/rmm-hub.png`)
  assert.equal(mark.status, 200)
  assert.equal(mark.headers.get('content-type'), 'image/png')
  assert.equal(mark.headers.get('cross-origin-resource-policy'), null)
  assert.ok(Buffer.from(await mark.arrayBuffer()).equals(bytes))
  const dockerfile = readFileSync(join(ROOT, '../../build/landing/Dockerfile'), 'utf8')
  assert.ok(dockerfile.includes('COPY apps/landing/email /app/public/email'), "le Dockerfile ne copie plus le signe des courriels")
})

// Pages juridiques (issues #142 à #146), servies par la landing sous juridique/.
const LEGAL_DIR = join(ROOT, 'juridique')
const LEGAL_PAGES = ['mentions-legales', 'confidentialite', 'cgu', 'cgv', 'annexe-rgpd', 'conditions']
const legalHtml = (slug) => readFileSync(join(LEGAL_DIR, `${slug}.html`), 'utf8')

test('les six pages juridiques existent, et elles seules', () => {
  const pages = readdirSync(LEGAL_DIR).filter((f) => f.endsWith('.html')).map((f) => f.slice(0, -5)).sort()
  assert.deepEqual(pages, [...LEGAL_PAGES].sort())
})

test('une page juridique en projet porte son bandeau et n’est pas indexée ; une page validée ne garde aucun repère [À VALIDER]', () => {
  for (const slug of LEGAL_PAGES) {
    const page = legalHtml(slug)
    const draft = /<div class="draft" role="note" data-draft>/.test(page)
    if (draft) {
      assert.match(page, /<strong>Projet, non en vigueur\.<\/strong>/, `${slug} : texte du bandeau`)
      assert.match(page, /<meta name="robots" content="noindex">/, `${slug} : un projet ne doit pas être indexé`)
    } else {
      assert.ok(!/À[\s\u00a0]VALIDER|class="todo"/.test(page), `${slug} : validé mais garde un repère [À VALIDER]`)
      assert.ok(!/noindex/.test(page), `${slug} : une page en vigueur doit pouvoir être indexée`)
      assert.match(page, /<p class="meta">En vigueur au \d{1,2}(er)? [a-zéû]+ \d{4}\./, `${slug} : date d’entrée en vigueur`)
    }
  }
})

test('les pages juridiques en vigueur portent la même date que docs/exploitation/pages-juridiques.md', () => {
  const doc = readFileSync(join(ROOT, '../../docs/exploitation/pages-juridiques.md'), 'utf8')
  const status = doc.match(/^## Statut : en vigueur au (\d{1,2}(?:er)? [a-zéû]+ \d{4})$/m)
  assert.ok(status, 'pages-juridiques.md : statut « en vigueur au … » introuvable')
  for (const slug of LEGAL_PAGES) {
    const page = legalHtml(slug)
    if (/data-draft/.test(page)) continue
    assert.ok(page.includes(`<p class="meta">En vigueur au ${status[1]}.`), `${slug} : la date d’entrée en vigueur n’est pas « ${status[1]} »`)
  }
})

test('les pages juridiques nomment le produit PALMI, édité par Pulse myIT', () => {
  for (const slug of LEGAL_PAGES) {
    const page = legalHtml(slug)
    assert.ok(!/Pulse RMM/.test(page), `${slug} : ancien nom « Pulse RMM »`)
    assert.match(page, /<title>[^<]* · PALMI<\/title>/, `${slug} : titre de l’onglet`)
    assert.ok(page.includes('<a class="brand" href="../" aria-label="PALMI, accueil"><svg viewBox="0 0 284.75 144.25" aria-hidden="true"><use href="../palmi-logos.svg#k-logo_inverse"/></svg></a>'), `${slug} : logo PALMI dans l’en-tête`)
    assert.ok(page.includes('<p>PALMI est un logiciel libre sous AGPL-3.0, édité par Pulse myIT.</p>'), `${slug} : pied de page`)
    assert.ok(page.includes('PULSE MYIT, SAS'), `${slug} : éditeur`)
  }
  assert.ok(legalHtml('mentions-legales').includes('les marques de l’éditeur, dont PALMI,'), 'mentions légales : la marque PALMI')
})

test('les pages juridiques ne contiennent ni script ni adresse du site écrite en dur', () => {
  for (const slug of LEGAL_PAGES) {
    const page = legalHtml(slug)
    assert.ok(!/<script\b/i.test(page), `${slug} : script`)
    assert.ok(!/style="/.test(page), `${slug} : style en ligne`)
    // URL de base : liens relatifs seulement vers le site lui-même (servi à l'adresse configurée).
    assert.ok(!/rmm\.pulsemyit\.fr/.test(page), `${slug} : adresse du site écrite en dur`)
    for (const [, url] of page.matchAll(/<a\b[^>]*\bhref="(https?:[^"]+)"/g)) {
      assert.match(url, /^https:\/\//, `${slug} : lien non chiffré ${url}`)
    }
  }
})

test('chaque lien relatif des pages juridiques pointe vers un fichier existant, et chaque page est au sommaire', () => {
  for (const slug of LEGAL_PAGES) {
    const page = legalHtml(slug)
    const refs = [...page.matchAll(/\b(?:src|href)="([^"]*)"/g)].map((m) => m[1]).filter(isRelative)
    for (const ref of refs) {
      const target = join(LEGAL_DIR, ref.split(/[?#]/)[0])
      assert.ok(existsSync(target), `${slug} : ${ref} introuvable`)
    }
    const toc = page.match(/<nav class="toc"[\s\S]*?<\/nav>/)?.[0] ?? ''
    for (const other of LEGAL_PAGES) assert.ok(toc.includes(`href="${other}.html"`), `${slug} : ${other} absent du sommaire`)
    assert.ok(toc.includes(`href="${slug}.html" aria-current="page"`), `${slug} : page courante non signalée`)
  }
  // Polices de la feuille de style : celles de vendor/fonts.
  const css = readFileSync(join(LEGAL_DIR, 'juridique.css'), 'utf8')
  const fonts = [...css.matchAll(/url\("([^"]+)"\)/g)].map((m) => m[1])
  assert.ok(fonts.length > 0, 'aucune police')
  for (const url of fonts) assert.ok(existsSync(join(LEGAL_DIR, url)), `${url} introuvable`)
})

test('le pied de la landing mène aux pages juridiques', () => {
  for (const slug of LEGAL_PAGES) {
    assert.ok(html.includes(`href="/juridique/${slug}.html"`), `${slug} absent du pied`)
  }
})

test('le serveur sert les pages juridiques avec la politique de contenu', async (t) => {
  const server = landingServer(ROOT)
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const base = `http://127.0.0.1:${server.address().port}`
  const page = await fetch(`${base}/juridique/cgv.html`)
  assert.equal(page.status, 200)
  assert.match(page.headers.get('content-type'), /^text\/html/)
  assert.equal(page.headers.get('content-security-policy'), contentSecurityPolicy(await page.text()))
  const css = await fetch(`${base}/juridique/juridique.css`)
  assert.equal(css.status, 200)
  assert.match(css.headers.get('content-type'), /^text\/css/)
  await css.text()
})

test('relecture design (#153) : repères insécables, sommaire des sections des CGV et de l’annexe', () => {
  for (const slug of LEGAL_PAGES) {
    const page = legalHtml(slug)
    // « [À VALIDER : » ne se coupe jamais en fin de ligne.
    assert.ok(!/\[À VALIDER|VALIDER :/.test(page), `${slug} : espace sécable dans un repère`)
  }
  for (const slug of ['cgv', 'annexe-rgpd']) {
    const page = legalHtml(slug)
    const targets = [...page.matchAll(/<a href="#(s\d+)">/g)].map((m) => m[1])
    const ids = [...page.matchAll(/<h2 id="(s\d+)">/g)].map((m) => m[1])
    assert.ok(targets.length >= 5, `${slug} : sommaire des sections absent`)
    assert.deepEqual(targets, ids, `${slug} : sommaire et titres désaccordés`)
  }
})

// Issue #169 : pages juridiques au thème PALMI de la page d'accueil, jetons tirés d'une seule feuille.
const palmiCss = readFileSync(join(ROOT, 'palmi.css'), 'utf8')
/** Jetons `--nom: valeur` d'une feuille (bloc :root). */
const tokens = (css) => Object.fromEntries([...css.matchAll(/(--[a-z0-9-]+)\s*:\s*([^;}\n]+)/g)].map((m) => [m[1], m[2].trim()]))

test('#169 : palmi.css est la seule source des jetons de la landing et des pages juridiques', () => {
  const palmi = tokens(palmiCss)
  for (const name of ['--aub', '--vis', '--fond', '--t1', '--t2', '--sans', '--mono']) assert.ok(palmi[name], `palmi.css : ${name} absent`)
  for (const [name, page] of Object.entries(PAGES)) {
    const href = name === 'index.html' ? 'palmi.css' : '../palmi.css'
    assert.ok(page.includes(`<link rel="stylesheet" href="${href}">\n<style>`), `${name} : palmi.css non liée avant les styles de la page`)
    for (const token of Object.keys(palmi)) assert.ok(!page.includes(`${token}:`), `${name} : ${token} redéfini dans la page`)
  }
  const legalCss = readFileSync(join(LEGAL_DIR, 'juridique.css'), 'utf8').replace(/\/\*[\s\S]*?\*\//g, '')
  // aucune couleur écrite : ni hexadécimal, ni rgb()/hsl(), ni les anciens jetons (#156cdd, #0a0f17)
  assert.ok(!/#[0-9a-f]{3,8}\b|\brgba?\(|\bhsla?\(/i.test(legalCss), 'juridique.css écrit une couleur au lieu d’un jeton')
  const own = tokens(legalCss)
  for (const token of Object.keys(own)) assert.ok(!(token in palmi), `juridique.css redéfinit ${token}`)
  for (const [, token] of legalCss.matchAll(/var\((--[a-z0-9-]+)\)/g)) {
    assert.ok(token in palmi || token in own, `juridique.css : ${token} n’est défini ni dans palmi.css ni dans la feuille`)
  }
})

test('#169 : les pages juridiques reprennent theme-color, favicon, feuilles et logos de la landing', () => {
  const themeColor = html.match(/<meta name="theme-color" content="([^"]+)">/)[1]
  const favicon = html.match(/<link rel="icon" href="([^"]+)" type="image\/svg\+xml">/)[1]
  assert.equal(themeColor, tokens(palmiCss)['--aub'], 'theme-color de la landing différent de --aub')
  for (const slug of LEGAL_PAGES) {
    const page = legalHtml(slug)
    assert.ok(page.includes(`<meta name="theme-color" content="${themeColor}">`), `${slug} : theme-color`)
    assert.ok(page.includes(`<link rel="icon" href="../${favicon}" type="image/svg+xml">`), `${slug} : favicon`)
    assert.ok(page.includes('<link rel="stylesheet" href="../palmi.css">\n<link rel="stylesheet" href="juridique.css">'), `${slug} : feuilles de style`)
    assert.ok(!/#156cdd|#0a0f17|icone-petite/i.test(page), `${slug} : ancienne identité`)
    assert.ok(page.includes('<use href="../palmi-logos.svg#k-logo-signature_inverse"/>'), `${slug} : logo du pied`)
  }
  // logos : symboles du sprite identiques à ceux de la page d'accueil
  const sprite = readFileSync(join(ROOT, 'palmi-logos.svg'), 'utf8')
  for (const id of ['k-logo_inverse', 'k-logo-signature_inverse']) {
    const symbol = (text) => text.match(new RegExp(`<symbol id="${id}"[\\s\\S]*?</symbol>`))?.[0]
    assert.ok(symbol(sprite), `palmi-logos.svg : ${id} absent`)
    assert.equal(symbol(sprite), symbol(html), `palmi-logos.svg : ${id} différent de index.html`)
  }
})

test('#169 : contrastes WCAG AA des couleurs des pages juridiques', () => {
  const t = tokens(palmiCss)
  const hex = (name) => {
    const v = t[name].replace('#', '')
    return (v.length === 3 ? [...v].map((c) => c + c).join('') : v).match(/../g).map((c) => parseInt(c, 16) / 255)
  }
  const lum = (name) => {
    const [r, g, b] = hex(name).map((c) => c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)
    return 0.2126 * r + 0.7152 * g + 0.0722 * b
  }
  const ratio = (a, b) => { const [x, y] = [lum(a), lum(b)].sort((p, q) => q - p); return (x + 0.05) / (y + 0.05) }
  // [texte, fond] : texte courant, liens, sommaire, repères, en-tête et pied
  const pairs = [['--t1', '--fond'], ['--t2', '--fond'], ['--t2', '--surface'], ['--vis', '--fond'], ['--vis', '--surface'], ['--vis', '--lav'],
    ['--t1', '--lav'], ['--warn', '--warn-s'], ['--lav', '--aub'], ['--brume', '--aub'], ['--vis-c', '--aub']]
  for (const [fg, bg] of pairs) assert.ok(ratio(fg, bg) >= 4.5, `${fg} sur ${bg} : ${ratio(fg, bg).toFixed(2)} < 4,5`)
})

// Issue #167 : aperçus de partage (Open Graph, Twitter), version anglaise, adresse du site en un seul endroit.
const SHARE = {
  'index.html': {
    lang: 'fr',
    url: '/',
    locale: 'fr_FR',
    alternate: 'en_US',
    title: 'PALMI · RMM open source, prise en main à distance pour MSP',
    description: 'PALMI, RMM open source sous AGPL-3.0 : prise en main à distance, scripts, déploiements et journaux Windows, pour MSP et services informatiques.',
    image: '/partage/palmi-fr.png',
    alt: 'PALMI, Vos infrastructures, en main. Logiciel libre sous AGPL-3.0.'
  },
  'en/index.html': {
    lang: 'en',
    url: '/en/',
    locale: 'en_US',
    alternate: 'fr_FR',
    title: 'PALMI · Open source RMM with remote control for MSPs',
    description: 'PALMI, an open source RMM under AGPL-3.0: remote control, scripts, deployments and Windows event logs, for MSPs and IT departments.',
    image: '/partage/palmi-en.png',
    alt: 'PALMI, Your infrastructure, in hand. Open-source software under AGPL-3.0.'
  }
}

/** Valeur d'une balise `<meta property|name="…" content="…">` (une seule attendue). */
function meta (page, key) {
  const found = [...page.matchAll(/<meta (?:property|name)="([^"]+)" content="([^"]*)">/g)].filter((m) => m[1] === key)
  assert.equal(found.length, 1, `${key} : ${found.length} balise(s)`)
  return found[0][2]
}

const unescape = (s) => s.replace(/&amp;/g, '&').replace(/&quot;/g, '"')

for (const site of [SITE_URL, 'https://preprod.example.org/']) {
  test(`balises de partage, canonical et hreflang des deux pages, adresse ${site}`, () => {
    const origin = siteUrl(site)
    for (const [name, want] of Object.entries(SHARE)) {
      const page = renderPage(PAGES[name], site)
      assert.ok(!page.includes('{{SITE_URL}}'), `${name} : jeton non remplacé`)
      assert.match(page, new RegExp(`^<!doctype html>\\n<html lang="${want.lang}">`), `${name} : html lang`)
      assert.equal(unescape(page.match(/<title>([^<]+)<\/title>/)[1]), want.title, `${name} : title`)
      assert.equal(meta(page, 'description'), want.description, `${name} : meta description`)
      const links = [...page.matchAll(/<link rel="(canonical|alternate)"(?: hreflang="([^"]+)")? href="([^"]+)">/g)].map((m) => [m[1], m[2] ?? '', m[3]])
      assert.deepEqual(links, [
        ['canonical', '', `${origin}${want.url}`],
        ['alternate', 'fr', `${origin}/`],
        ['alternate', 'en', `${origin}/en/`],
        ['alternate', 'x-default', `${origin}/`]
      ], `${name} : canonical et hreflang`)
      const expected = {
        'og:type': 'website',
        'og:site_name': 'PALMI',
        'og:locale': want.locale,
        'og:locale:alternate': want.alternate,
        'og:url': `${origin}${want.url}`,
        'og:title': want.title,
        'og:description': want.description,
        'og:image': `${origin}${want.image}`,
        'og:image:type': 'image/png',
        'og:image:width': '1200',
        'og:image:height': '630',
        'og:image:alt': want.alt,
        'twitter:card': 'summary_large_image',
        'twitter:title': want.title,
        'twitter:description': want.description,
        'twitter:image': `${origin}${want.image}`,
        'twitter:image:alt': want.alt
      }
      for (const [key, value] of Object.entries(expected)) assert.equal(meta(page, key), value, `${name} : ${key}`)
    }
  })
}

test("l'adresse du site n'est écrite qu'une fois : SITE_URL de serve.mjs", () => {
  assert.equal(SITE_URL, 'https://palmi-project.org')
  for (const f of textFiles().filter((x) => !x.includes(join('tests', '')))) {
    if (relative(ROOT, f) === 'serve.mjs' || relative(ROOT, f) === 'README.md') continue
    assert.ok(!/palmi-project\.org/.test(readFileSync(f, 'utf8')), `${relative(ROOT, f)} écrit l'adresse du site en dur`)
  }
  assert.throws(() => siteUrl('http://palmi-project.org'), /non chiffrée/)
  assert.throws(() => siteUrl('https://palmi-project.org/fr/'), /chemin/)
  assert.equal(siteUrl('https://palmi-project.org/'), 'https://palmi-project.org')
})

test('les images de partage existent : PNG 1200 × 630 de moins de 300 Ko, une par langue', () => {
  const images = new Set(Object.values(SHARE).map((s) => s.image))
  assert.equal(images.size, 2)
  for (const image of images) {
    const bytes = readFileSync(join(ROOT, image))
    assert.equal(bytes.subarray(0, 8).toString('hex'), '89504e470d0a1a0a', `${image} n'est pas un PNG`)
    assert.equal(bytes.subarray(12, 16).toString('latin1'), 'IHDR')
    assert.deepEqual([bytes.readUInt32BE(16), bytes.readUInt32BE(20)], [1200, 630], `${image} : dimensions`)
    assert.ok(bytes.length < 300 * 1024, `${image} : ${bytes.length} octets`)
  }
  assert.deepEqual(readdirSync(join(ROOT, 'partage')).sort(), ['palmi-en.png', 'palmi-fr.png'])
})

test('sélecteur de langue visible dans la barre et le menu mobile des deux pages', () => {
  assert.ok(html.includes('<a class="lang" href="/en/" hreflang="en" lang="en" aria-label="EN, English version">EN</a>'))
  assert.ok(html.includes('<a href="/en/" hreflang="en" lang="en">English</a>'))
  assert.ok(htmlEn.includes('<a class="lang" href="/" hreflang="fr" lang="fr" aria-label="FR, version française">FR</a>'))
  assert.ok(htmlEn.includes('<a href="/" hreflang="fr" lang="fr">Français</a>'))
})

test('la version anglaise reprend les styles et les symboles de la page française, et ses textes sont traduits', () => {
  const style = (page) => page.match(/<style>([\s\S]*?)<\/style>/)[1]
  assert.equal(style(htmlEn).replaceAll('url("../vendor/', 'url("vendor/'), style(html), 'styles de en/index.html différents de index.html')
  const sprite = (page) => page.match(/<svg width="0" height="0"[^\n]*/)[0]
  assert.equal(sprite(htmlEn), sprite(html), 'symboles de en/index.html différents de index.html')
  const script = (page) => page.match(/<script>\n([\s\S]*?)<\/script>/)[1]
  // même script de page, aux chaînes près (chemins des écrans, libellés du menu, textes de remplacement)
  const shape = (code) => code.replace(/\/\*[^*]*\*\//g, '').replace(/'[^']*'/g, "''")
  assert.equal(shape(script(htmlEn)), shape(script(html)), 'script de page de en/index.html différent de index.html')
  assert.ok(script(htmlEn).includes("'../ecrans/'+k+'-clair.webp'"))
  // texte visible de la page anglaise, hors noms propres des données fictives : aucun mot français courant
  const visible = htmlEn.replace(/<style>[\s\S]*?<\/style>|<script>[\s\S]*?<\/script>|<svg[\s\S]*?<\/svg>|<!--[\s\S]*?-->/g, ' ')
    .replace(/<[^>]*\blang="fr"[^>]*>[^<]*<\/a>/g, ' ')
  const attrs = [...visible.matchAll(/\b(?:alt|aria-label)="([^"]*)"/g)].map((m) => m[1]).join(' ')
  const text = `${visible.replace(/<[^>]+>/g, ' ')} ${attrs}`
  for (const word of ['le', 'la', 'les', 'des', 'du', 'une', 'et', 'est', 'pour', 'avec', 'appareils', 'organisation', 'Fonctions', 'Hébergement']) {
    assert.ok(!new RegExp(`(?:^|[\\s,.:;(])${word}(?=[\\s,.:;)])`).test(text), `en/index.html : mot français « ${word} »`)
  }
})

test('le serveur sert les deux langues avec les adresses de SITE_URL, et /en redirige vers /en/', async (t) => {
  const server = landingServer(ROOT, { site: 'https://preprod.example.org' })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const base = `http://127.0.0.1:${server.address().port}`
  for (const [path, want] of [['/', SHARE['index.html']], ['/en/', SHARE['en/index.html']]]) {
    const page = await fetch(base + path)
    const body = await page.text()
    assert.equal(page.status, 200, path)
    assert.equal(meta(body, 'og:url'), `https://preprod.example.org${want.url}`)
    assert.ok(!body.includes('{{SITE_URL}}'), `${path} : jeton non remplacé`)
    // la CSP porte les empreintes de la page servie
    assert.equal(page.headers.get('content-security-policy'), contentSecurityPolicy(body))
    const image = await fetch(base + want.image)
    assert.equal(image.status, 200, want.image)
    assert.equal(image.headers.get('content-type'), 'image/png')
    await image.arrayBuffer()
  }
  const redirect = await fetch(`${base}/en`, { redirect: 'manual' })
  assert.equal(redirect.status, 301)
  assert.equal(redirect.headers.get('location'), '/en/')
  await redirect.text()
  // redirection ouverte : un chemin qui se normalise vers en/ ne renvoie jamais vers un autre hôte
  for (const path of ['/%2Fevil.example/..%2Fen', '//evil.example/../en', '/x/../en']) {
    const r = await fetch(base + path, { redirect: 'manual' })
    await r.text()
    if (r.status === 301) assert.equal(r.headers.get('location'), '/en/', path)
  }
})

// Issue #201 : corrections avant la communication publique.
test('l’accueil annonce la bêta près du titre, en français et en anglais', () => {
  assert.match(html, /<span class="pill"><i><\/i>Bêta · /)
  assert.match(htmlEn, /<span class="pill"><i><\/i>Beta · /)
})

test('la maquette du terminal nomme le vrai service Windows de l’agent', () => {
  const service = readFileSync(join(ROOT, '../../crates/agent-windows/src/service/mod.rs'), 'utf8')
  const name = service.match(/pub const SERVICE_NAME: &str = "([^"]+)";/)?.[1]
  const display = service.match(/pub const DISPLAY_NAME: &str = "([^"]+)";/)?.[1]
  assert.ok(name && display, 'constantes du service introuvables dans crates/agent-windows')
  for (const page of Object.values(PAGES)) {
    assert.ok(page.includes(`Get-Service -Name ${name}\n`), `Get-Service -Name ${name}`)
    assert.match(page, new RegExp(`<span class="g">Running</span> +${name} +${display}\\n`))
    assert.ok(!page.includes('palmi-agent'))
  }
})

test('le site ne dit plus l’agent Windows non signé', () => {
  for (const file of ['site/contenu-fr.mjs', 'site/contenu-en.mjs', 'llms.txt', 'llms-full.txt', 'securite/index.html', 'en/security/index.html']) {
    const text = readFileSync(join(ROOT, file), 'utf8')
    assert.ok(!/Pas encore signé|Not signed yet|signature est prévue|signing is planned/.test(text), file)
  }
})
