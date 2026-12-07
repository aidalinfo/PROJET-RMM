#!/usr/bin/env node
// Captures de la vraie console pour la landing (apps/landing/captures/) : la console construite tourne
// avec sa base de développement amorcée (comptes de db:seed), Playwright s'y connecte, et chaque appel à
// l'API Rust (/api/v1) reçoit les données FICTIVES de fixtures.mjs (aucun serveur Rust, aucun agent).
// Workflow : .seve/workflows/landing-captures.yml ; mode d'emploi : README.md de ce dossier.
//
//   node tools/landing-captures/capture.mjs --base http://127.0.0.1:3000 --out dist/captures [--only ia,maj]
//
// Sortie : <clé>.webp (2048 x 1280) et captures.js (zones animées), à copier dans apps/landing/captures/.
//
// Variables : RMM_SEED_PASSWORD (mot de passe des comptes de db:seed), PLAYWRIGHT_CORE (chemin du paquet
// playwright-core installé hors du dépôt par le workflow).
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'

import { SCREENS, createApi } from './fixtures.mjs'

// Taille du dessin des écrans de la landing (ecrans.js, unités 1600 x 1000), rendue en double densité.
const VIEWPORT = { width: 1600, height: 1000 }
const SCALE = 2
// Écran du poste distant (proportions de la zone de bureau de la console à cette taille de fenêtre).
const DESKTOP = { width: 1766, height: 1000 }
// Texture de l'écran des fonctions dans la scène (scene.js, heroCanvases).
const TEXTURE = { width: 2048, height: 1280 }

const { values } = parseArgs({
  options: {
    base: { type: 'string', default: 'http://127.0.0.1:3000' },
    out: { type: 'string', default: 'dist/captures' },
    only: { type: 'string' },
    email: { type: 'string', default: 'tech@rmm.test' },
    org: { type: 'string', default: 'cabinet-morel' },
  },
})

const password = process.env.RMM_SEED_PASSWORD
if (!password) throw new Error('RMM_SEED_PASSWORD manquante (mot de passe des comptes de db:seed)')
if (!process.env.PLAYWRIGHT_CORE) throw new Error('PLAYWRIGHT_CORE manquante (chemin de playwright-core)')
const { chromium } = await import(pathToFileURL(join(resolve(process.env.PLAYWRIGHT_CORE), 'index.mjs')).href)

const only = values.only ? new Set(values.only.split(',')) : null
const screens = SCREENS.filter((s) => !only || only.has(s.key))
const out = resolve(values.out)
await mkdir(out, { recursive: true })

const browser = await chromium.launch({ args: ['--lang=fr-FR'], env: { ...process.env, LANG: 'fr_FR.UTF-8', LANGUAGE: 'fr' } })
const context = await browser.newContext({
  viewport: VIEWPORT,
  deviceScaleFactor: SCALE,
  colorScheme: 'light',
  locale: 'fr-FR',
  timezoneId: 'Europe/Paris',
})
const page = await context.newPage()
page.on('console', (msg) => { if (msg.type() === 'error') console.log(`  [console] ${msg.text()}`) })
page.on('pageerror', (err) => console.log(`  [page] ${err.message}`))

// Connexion avec un compte de db:seed, puis organisation active.
await page.goto(`${values.base}/login`)
await page.fill('input[type=email]', values.email)
await page.fill('input[type=password]', password)
await page.click('button[type=submit]')
await page.waitForURL((url) => !url.pathname.startsWith('/login'), { timeout: 30_000 })
const org = await page.evaluate(async (slug) => {
  const res = await fetch('/api/auth/organization/set-active', {
    method: 'POST', credentials: 'include', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ organizationSlug: slug }),
  })
  if (!res.ok) throw new Error(`set-active : ${res.status}`)
  return res.json()
}, values.org)
const user = await page.evaluate(async () => (await (await fetch('/api/auth/get-session', { credentials: 'include' })).json()).user)
console.log(`connecté : ${user.email}, organisation ${org.name} (${org.id})`)

// Image du poste distant pour la vue de bureau : le bureau fictif que dessine déjà la landing
// (Ecrans.remoteDesktop d'apps/landing/ecrans.js), en JPEG, au format de la zone de la console. Polices de
// la landing elle-même (apps/landing/vendor/fonts), en ligne : rien n'est demandé à Google Fonts.
const desktop = await (async () => {
  const draw = await context.newPage()
  const plexSans = await Promise.all([400, 500, 600].map(async (weight) => {
    const file = new URL(`../../apps/landing/vendor/fonts/ibm-plex-sans/files/ibm-plex-sans-latin-${weight}-normal.woff2`, import.meta.url)
    return `@font-face { font-family: "IBM Plex Sans"; font-weight: ${weight}; src: url(data:font/woff2;base64,${(await readFile(file)).toString('base64')}) format("woff2"); }`
  }))
  await draw.setContent(`<style>${plexSans.join('\n')}</style><canvas></canvas>`)
  await draw.addScriptTag({ path: fileURLToPath(new URL('../../apps/landing/ecrans.js', import.meta.url)) })
  const dataUrl = await draw.evaluate(async ([width, height]) => {
    await Promise.race([document.fonts.load('500 16px "IBM Plex Sans"'), new Promise((r) => setTimeout(r, 3000))])
    const canvas = document.querySelector('canvas')
    canvas.width = width
    canvas.height = height
    const ctx = canvas.getContext('2d')
    ctx.fillStyle = '#000'
    ctx.fillRect(0, 0, width, height)
    window.Ecrans.remoteDesktop(ctx, 0, 0, width, height, { clock: new Date().toTimeString().slice(0, 5) })
    return canvas.toDataURL('image/jpeg', 0.92)
  }, [DESKTOP.width, DESKTOP.height])
  await draw.close()
  return { ...DESKTOP, jpeg: Buffer.from(dataUrl.split(',')[1], 'base64') }
})()

// Conversion des captures en WebP à la taille de la texture de la scène (2048 x 1280), par le navigateur.
const converter = await context.newPage()
async function toWebp (png) {
  const dataUrl = await converter.evaluate(async ([b64, width, height]) => {
    const img = new Image()
    img.src = `data:image/png;base64,${b64}`
    await img.decode()
    const canvas = document.createElement('canvas')
    canvas.width = width
    canvas.height = height
    const ctx = canvas.getContext('2d')
    ctx.imageSmoothingQuality = 'high'
    ctx.drawImage(img, 0, 0, width, height)
    return canvas.toDataURL('image/webp', 0.86)
  }, [png.toString('base64'), TEXTURE.width, TEXTURE.height])
  return Buffer.from(dataUrl.split(',')[1], 'base64')
}

// API Rust fictive. Un chemin sans donnée est journalisé (à ajouter à fixtures.mjs) et répond 404.
const api = createApi({ organizationId: org.id, userId: user.id, email: user.email, desktop })
const missing = new Set()
await context.route('**/api/v1/**', async (route) => {
  const request = route.request()
  const url = new URL(request.url())
  const path = url.pathname.replace(/^\/api\/v1/, '')
  const answer = api.http(request.method(), path, url.searchParams)
  if (!answer) {
    missing.add(`${request.method()} ${path}${url.search}`)
    await route.fulfill({ status: 404, contentType: 'application/json', body: JSON.stringify({ error: 'fixture absente' }) })
    return
  }
  if (answer.raw !== undefined) await route.fulfill({ status: answer.status ?? 200, contentType: answer.contentType, body: answer.raw })
  else await route.fulfill({ status: answer.status ?? 200, contentType: 'application/json', body: JSON.stringify(answer.body) })
})
// Jambes spectateur du relais (terminal, bureau) : au premier message (`RelayHello`), la fixture répond
// par la sortie du terminal ou l'image du poste. Rien n'est relayé vers un serveur.
await context.routeWebSocket(/\/relay\//, (ws) => {
  const path = new URL(ws.url()).pathname
  const reply = api.ws(path, (data) => ws.send(data))
  if (!reply) {
    missing.add(`WS ${path}`)
    ws.close()
    return
  }
  let greeted = false
  ws.onMessage(() => {
    if (greeted) return
    greeted = true
    reply()
  })
})

const layout = {}
for (const screen of screens) {
  missing.clear()
  console.log(`— ${screen.key} : ${screen.path}`)
  await page.goto(`${values.base}${screen.path}`)
  await page.evaluate(() => document.fonts.ready)
  if (screen.waitFor) await page.waitForSelector(screen.waitFor, { timeout: 20_000 }).catch((err) => console.log(`  attente : ${err.message.split('\n')[0]}`))
  if (screen.prepare) await screen.prepare(page)
  await page.waitForTimeout(screen.settle ?? 800)
  // Rectangles des zones que la landing anime (unités 1600 x 1000, comme ecrans.js). `row:<texte>` : la
  // ligne de tableau ou de liste qui contient ce texte (premier ancêtre assez large).
  const rects = {}
  for (const [name, selector] of Object.entries(screen.rects ?? {})) {
    const box = selector.startsWith('row:')
      ? await page.evaluate((text) => {
        const leaf = [...document.querySelectorAll('main *')].find((el) => el.children.length === 0 && el.textContent.trim() === text)
        let el = leaf
        while (el && el.getBoundingClientRect().width < 1100) el = el.parentElement
        if (!el) return null
        const r = el.getBoundingClientRect()
        return { x: r.x, y: r.y, width: r.width, height: r.height }
      }, selector.slice(4))
      : await page.locator(selector).first().boundingBox().catch(() => null)
    if (box) rects[name] = [box.x, box.y, box.width, box.height].map((v) => Math.round(v))
    else console.log(`  rectangle « ${name} » introuvable (${selector})`)
  }
  layout[screen.key] = rects
  const png = await page.screenshot()
  await writeFile(join(out, `${screen.key}.webp`), await toWebp(png))
  for (const m of missing) console.log(`  sans fixture : ${m}`)
}
await writeFile(join(out, 'captures.js'), [
  '// Zones animées des captures de la console (unités 1600 x 1000), lues par ecrans.js.',
  '// Généré par tools/landing-captures/capture.mjs : ne pas modifier à la main.',
  `window.ECRANS_CAPTURES = ${JSON.stringify(layout)};`,
  '',
].join('\n'))
await browser.close()
console.log(`captures : ${out}`)
