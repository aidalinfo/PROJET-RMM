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

// vendor/<paquet>/integrity.json décrit un paquet npm copié sans modification : three.js et les polices.
const VENDORED = {
  three: 'three',
  'fonts/archivo': '@fontsource-variable/archivo',
  'fonts/ibm-plex-sans': '@fontsource/ibm-plex-sans',
  'fonts/ibm-plex-mono': '@fontsource/ibm-plex-mono'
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
    assert.ok(manifest.files.LICENSE, `vendor/${sub} : licence absente`)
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
  assert.deepEqual([...new Set(faces.map((f) => f.family))].sort(), ['Archivo', 'IBM Plex Mono', 'IBM Plex Sans'])
  const used = new Set()
  for (const face of faces) {
    assert.ok(face.weights, `${face.family} : graisse absente`)
    assert.equal(face.src.length, 1, `${face.family} : une seule source attendue`)
    const { url, format } = face.src[0]
    assert.equal(format, 'woff2')
    assert.match(url, /^vendor\/fonts\/[^/]+\/files\/[^/]+\.woff2$/, `${face.family} : ${url}`)
    assert.ok(existsSync(join(ROOT, url)), `${url} introuvable`)
    assert.equal(readFileSync(join(ROOT, url)).subarray(0, 4).toString('latin1'), 'wOF2', `${url} n'est pas un woff2`)
    used.add(url)
  }
  const shipped = walk(join(ROOT, 'vendor/fonts')).filter((f) => f.endsWith('.woff2')).map((f) => `vendor/fonts/${f}`)
  assert.deepEqual(shipped.sort(), [...used].sort(), 'polices copiées et polices déclarées différentes')
  // familles des variables CSS de la page, et graisses que les écrans dessinés attendent (ecrans.js)
  for (const v of ['--f-display', '--f-text', '--f-mono']) {
    const family = html.match(new RegExp(`${v}:\\s*"([^"]+)"`))?.[1]
    assert.ok(faces.some((f) => f.family === family), `${v} : ${family} sans @font-face`)
  }
  const ecrans = readFileSync(join(ROOT, 'ecrans.js'), 'utf8')
  const loads = [...ecrans.matchAll(/document\.fonts\.load\('(\d+) \d+px "([^"]+)"'\)/g)]
  assert.ok(loads.length > 0, 'ecrans.js ne charge plus de police')
  for (const [, weight, family] of loads) {
    const w = Number(weight)
    assert.ok(faces.some((f) => f.family === family && f.weights[0] <= w && w <= f.weights[1]), `${family} ${w} : aucune règle @font-face`)
  }
  // préchargements : des polices déclarées, avec crossorigin (sinon téléchargées deux fois)
  const preloads = [...html.matchAll(/<link rel="preload"[^>]*>/g)].map((m) => m[0])
  assert.ok(preloads.length > 0, 'aucune police préchargée')
  for (const link of preloads) {
    assert.ok(used.has(link.match(/href="([^"]+)"/)[1]), link)
    assert.match(link, /as="font" type="font\/woff2" crossorigin/, link)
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
  // polices et feuilles de style de la seule image (plus de Google Fonts) : aucune origine tierce
  assert.ok(csp.split('; ').includes("font-src 'self'"), csp)
  assert.ok(csp.split('; ').includes("style-src 'self' 'unsafe-inline'"), csp)
  assert.ok(!/https?:|googleapis|gstatic/.test(csp), csp)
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
  const font = await fetch(`${base}/vendor/fonts/ibm-plex-sans/files/ibm-plex-sans-latin-400-normal.woff2`)
  assert.equal(font.status, 200)
  assert.equal(font.headers.get('content-type'), 'font/woff2')
  assert.equal(Buffer.from(await font.arrayBuffer()).subarray(0, 4).toString('latin1'), 'wOF2')
  const missing = await fetch(`${base}/absent.html`)
  assert.equal(missing.status, 404)
  assert.equal(missing.headers.get('x-frame-options'), 'DENY')
  await missing.text()
})

// build/landing/Dockerfile ne copie dans l'image que index.html, les *.js et *.svg de la racine,
// stills/, captures/ et vendor/ (three.js et polices) : une page qui référencerait un autre fichier serait
// cassée en production seulement.
test("chaque fichier relatif référencé par la page est copié dans l'image de production", () => {
  const dockerfile = readFileSync(join(ROOT, '../../build/landing/Dockerfile'), 'utf8')
  for (const copied of ['index.html', '*.js', '*.svg', 'stills', 'captures', 'vendor', 'email', 'juridique']) {
    assert.ok(dockerfile.includes(`apps/landing/${copied}`), `le Dockerfile ne copie plus apps/landing/${copied}`)
  }
  const refs = [
    ...[...html.matchAll(/\b(?:src|href)="([^"]*)"/g)].map((m) => m[1]),
    ...[...html.matchAll(/\burl\("?([^")]+)"?\)/g)].map((m) => m[1])
  ].filter(isRelative)
  assert.ok(refs.some((r) => r.startsWith('vendor/fonts/')), 'aucune police de vendor/fonts référencée')
  for (const ref of refs.map((r) => r.split(/[?#]/)[0].replace(/^\.\//, ''))) {
    assert.match(ref, /^(?:index\.html|[^/]+\.(?:js|svg)|(?:stills|captures|juridique)\/[^/]+|vendor\/[^?#]+)$/, `${ref} ne serait pas dans l'image`)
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
    assert.match(page, /<span>PALMI<\/span><\/a>/, `${slug} : nom dans l’en-tête`)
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
    assert.ok(html.includes(`href="juridique/${slug}.html"`), `${slug} absent du pied`)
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
