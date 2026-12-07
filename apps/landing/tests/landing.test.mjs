// Vérifications statiques de la landing et de son serveur de développement (node:test, sans dépendance).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, extname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { contentSecurityPolicy, inlineScriptHashes, landingServer } from '../serve.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const html = readFileSync(join(ROOT, 'index.html'), 'utf8')

/** Fichiers texte du paquet (html, js, mjs, md), hors node_modules et hors code tiers copié (vendor/). */
function textFiles (dir = ROOT) {
  const out = []
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || (dir === ROOT && name === 'vendor')) continue
    const p = join(dir, name)
    if (statSync(p).isDirectory()) out.push(...textFiles(p))
    else if (['.html', '.js', '.mjs', '.md'].includes(extname(p))) out.push(p)
  }
  return out
}

function isRelative (url) {
  return !/^(?:[a-z][a-z0-9+.-]*:|\/\/|#|data:)/i.test(url) && url !== ''
}

test('chaque src et href relatif de index.html pointe vers un fichier existant', () => {
  const refs = [...html.matchAll(/\b(?:src|href)="([^"]*)"/g)].map((m) => m[1]).filter(isRelative)
  assert.ok(refs.length > 0, 'aucune référence relative trouvée')
  for (const ref of refs) {
    const file = join(ROOT, ref.split(/[?#]/)[0])
    assert.ok(existsSync(file), `${ref} introuvable`)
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

// Issue #103 : la page n'exécute que du code servi par sa propre image, plus de CDN (jsDelivr).
test("l'importmap ne pointe que vers des fichiers du dépôt (vendor/three)", () => {
  const m = html.match(/<script type="importmap">([\s\S]*?)<\/script>/)
  assert.ok(m, 'importmap absente')
  const { imports } = JSON.parse(m[1])
  assert.ok(imports.three, 'entrée « three » absente')
  for (const [name, url] of Object.entries(imports)) {
    assert.match(url, /^\.\/vendor\/three\//, `${name} : ${url} n'est pas servi par la landing`)
  }
  assert.ok(existsSync(join(ROOT, imports.three)), `${imports.three} introuvable`)
  const addons = [...html.matchAll(/import\('three\/addons\/([^']+)'\)/g)].map((x) => x[1])
  assert.ok(addons.length > 0, 'aucun module complémentaire importé')
  for (const a of addons) assert.ok(existsSync(join(ROOT, imports['three/addons/'], a)), `three/addons/${a} introuvable`)
})

test('aucune ressource tierce hors des polices Google Fonts', () => {
  for (const f of textFiles().filter((x) => /\.(html|m?js)$/.test(x) && !x.includes(`${join('tests', '')}`))) {
    const code = readFileSync(f, 'utf8')
    for (const [, url] of code.matchAll(/\b(?:src|href)\s*=\s*["'](https?:\/\/[^"']+)["']/g)) {
      assert.match(url, /^https:\/\/fonts\.(?:googleapis|gstatic)\.com(?:\/|$)/, `${relative(ROOT, f)} charge ${url}`)
    }
    assert.ok(!/cdn\.jsdelivr\.net|unpkg\.com|cdnjs\./.test(code), `${relative(ROOT, f)} référence un CDN`)
  }
})

test('les fichiers de vendor/three sont ceux du paquet npm déclaré (empreintes)', () => {
  const dir = join(ROOT, 'vendor/three')
  const manifest = JSON.parse(readFileSync(join(dir, 'integrity.json'), 'utf8'))
  assert.equal(manifest.package, 'three')
  assert.match(manifest.version, /^\d+\.\d+\.\d+$/)
  const listed = Object.keys(manifest.files).sort()
  const walk = (d) => readdirSync(d).flatMap((n) => statSync(join(d, n)).isDirectory() ? walk(join(d, n)) : [relative(dir, join(d, n))])
  const present = walk(dir).filter((f) => f !== 'integrity.json').map((f) => f.split('\\').join('/')).sort()
  assert.deepEqual(present, listed, 'fichiers de vendor/three différents de integrity.json')
  for (const [file, sha] of Object.entries(manifest.files)) {
    assert.equal(createHash('sha256').update(readFileSync(join(dir, file))).digest('hex'), sha, `${file} modifié`)
  }
})

test('la politique de contenu autorise les seuls scripts du même domaine et les scripts en ligne de la page', () => {
  const csp = contentSecurityPolicy(html)
  const scriptSrc = csp.split('; ').find((d) => d.startsWith('script-src '))
  const hashes = inlineScriptHashes(html)
  // trois scripts classiques ou modules en ligne, plus l'importmap
  assert.equal(hashes.length, 4, `scripts en ligne : ${hashes.length}`)
  assert.equal(scriptSrc, ["script-src 'self'", ...hashes].join(' '))
  assert.ok(!/unsafe-inline|unsafe-eval|https?:/.test(scriptSrc), scriptSrc)
  for (const d of ["default-src 'self'", "object-src 'none'", "base-uri 'none'", "frame-ancestors 'none'"]) {
    assert.ok(csp.split('; ').includes(d), `${d} absent`)
  }
  // empreinte telle que le navigateur la calcule : texte exact entre les balises
  const importmap = html.match(/<script type="importmap">([\s\S]*?)<\/script>/)[1]
  assert.ok(hashes.includes(`'sha256-${createHash('sha256').update(importmap).digest('base64')}'`))
})

test('aucun tiret cadratin ni demi-cadratin dans les textes', () => {
  for (const f of textFiles()) {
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

test('PRODUCT_NAME vaut « Pulse RMM »', () => {
  const m = html.match(/var PRODUCT_NAME = '([^']*)'/)
  assert.ok(m, 'PRODUCT_NAME absent')
  assert.equal(m[1], 'Pulse RMM')
})

// Sept images fixes de la scène ; l'écran des fonctions du repli montre la capture du bureau.
test('les sept images de repli référencées existent', () => {
  const stills = new Set([...html.matchAll(/src="(stills\/[^"]+\.webp)"/g)].map((m) => m[1]))
  assert.equal(stills.size, 7, `images de repli référencées : ${[...stills].join(', ')}`)
  for (const s of stills) assert.ok(existsSync(join(ROOT, s)), `${s} introuvable`)
})

test('le serveur de développement sert la page et les scripts avec le bon type', async (t) => {
  const server = landingServer(ROOT)
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const base = `http://127.0.0.1:${server.address().port}`
  const page = await fetch(`${base}/`)
  assert.equal(page.status, 200)
  assert.match(page.headers.get('content-type'), /^text\/html/)
  const scene = await fetch(`${base}/scene.js`)
  assert.equal(scene.status, 200)
  assert.match(scene.headers.get('content-type'), /^text\/javascript/)
  const still = await fetch(`${base}/stills/ouverture.webp`)
  assert.equal(still.status, 200)
  assert.equal(still.headers.get('content-type'), 'image/webp')
  await still.arrayBuffer(); await page.text(); await scene.text()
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
  const three = await fetch(`${base}/vendor/three/build/three.module.min.js`)
  assert.equal(three.status, 200)
  assert.match(three.headers.get('content-type'), /^text\/javascript/)
  assert.equal(three.headers.get('x-content-type-options'), 'nosniff')
  await three.arrayBuffer()
  const missing = await fetch(`${base}/absent.html`)
  assert.equal(missing.status, 404)
  assert.equal(missing.headers.get('x-frame-options'), 'DENY')
  await missing.text()
})

// build/landing/Dockerfile ne copie dans l'image que index.html, les *.js et *.svg de la racine,
// stills/, captures/ et vendor/ : une page qui référencerait un autre fichier serait cassée en production seulement.
test("chaque fichier relatif référencé par la page est copié dans l'image de production", () => {
  const dockerfile = readFileSync(join(ROOT, '../../build/landing/Dockerfile'), 'utf8')
  for (const copied of ['index.html', '*.js', '*.svg', 'stills', 'captures', 'vendor']) {
    assert.ok(dockerfile.includes(`apps/landing/${copied}`), `le Dockerfile ne copie plus apps/landing/${copied}`)
  }
  const refs = [...html.matchAll(/\b(?:src|href)="([^"]*)"/g)].map((m) => m[1]).filter(isRelative)
  for (const ref of refs.map((r) => r.split(/[?#]/)[0].replace(/^\.\//, ''))) {
    assert.match(ref, /^(?:index\.html|[^/]+\.(?:js|svg)|(?:stills|captures)\/[^/]+)$/, `${ref} ne serait pas dans l'image`)
  }
})

test('chaque écran des fonctions a sa capture et ses zones animées', () => {
  const ecrans = readFileSync(join(ROOT, 'ecrans.js'), 'utf8')
  const order = JSON.parse(ecrans.match(/var ORDER = (\[[^\]]*\])/)[1].replace(/'/g, '"'))
  const sandbox = {}
  new Function('window', readFileSync(join(ROOT, 'captures/captures.js'), 'utf8'))(sandbox)
  for (const key of order) {
    assert.ok(existsSync(join(ROOT, 'captures', `${key}.webp`)), `captures/${key}.webp introuvable`)
    const rects = sandbox.ECRANS_CAPTURES[key]
    assert.ok(rects && Object.keys(rects).length > 0, `aucune zone animée pour ${key}`)
    for (const r of Object.values(rects)) assert.ok(r.length === 4 && r.every((v) => v >= 0 && v <= 1600), `${key} : zone hors de l'écran`)
  }
})
