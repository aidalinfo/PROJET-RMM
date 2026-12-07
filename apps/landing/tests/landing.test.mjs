// Vérifications statiques de la landing et de son serveur de développement (node:test, sans dépendance).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, extname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { landingServer } from '../serve.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const html = readFileSync(join(ROOT, 'index.html'), 'utf8')

/** Fichiers texte du paquet (html, js, mjs, md), hors node_modules. */
function textFiles (dir = ROOT) {
  const out = []
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules') continue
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

test("l'importmap épingle three.js à une version exacte", () => {
  const m = html.match(/<script type="importmap">([\s\S]*?)<\/script>/)
  assert.ok(m, 'importmap absente')
  const { imports } = JSON.parse(m[1])
  assert.ok(imports.three, 'entrée « three » absente')
  for (const [name, url] of Object.entries(imports)) {
    assert.match(url, /\/three@\d+\.\d+\.\d+\//, `${name} : version non épinglée (${url})`)
  }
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

// build/landing/Dockerfile ne copie dans l'image que index.html, les *.js et *.svg de la racine,
// stills/ et captures/ : une page qui référencerait un autre fichier serait cassée en production seulement.
test("chaque fichier relatif référencé par la page est copié dans l'image de production", () => {
  const dockerfile = readFileSync(join(ROOT, '../../build/landing/Dockerfile'), 'utf8')
  for (const copied of ['index.html', '*.js', '*.svg', 'stills', 'captures']) {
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
