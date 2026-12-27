// Captures avant/après du site de la landing (issue #178), en 375, 768 et 1280 px (demandées par la
// designeuse), pleine page, plus le sous-menu ouvert (ordinateur) et le menu ouvert (téléphone, tablette).
// « Avant » : apps/landing d'un commit de référence (extrait par site.sh), « après » : apps/landing du
// dépôt. Chaque arbre est servi par son propre serve.mjs ; mouvement réduit (rien ne reste masqué par
// l'apparition au défilement). Sortie : <out>/{avant,apres}/<largeur>/<nom>.jpg et index.html.
//
//   node tools/landing-captures/site.mjs --avant <dossier landing> --apres apps/landing --out dist/site-captures
//
// Variable : PLAYWRIGHT_CORE (chemin du paquet playwright-core, installé hors du dépôt par site.sh).
import { mkdir, writeFile } from 'node:fs/promises'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'

const { values } = parseArgs({ options: { avant: { type: 'string' }, apres: { type: 'string' }, out: { type: 'string' } } })
if (!values.avant || !values.apres || !values.out) throw new Error('--avant, --apres et --out sont requis')
if (!process.env.PLAYWRIGHT_CORE) throw new Error('PLAYWRIGHT_CORE manquante (chemin de playwright-core)')
const { chromium } = await import(pathToFileURL(join(resolve(process.env.PLAYWRIGHT_CORE), 'index.mjs')).href)

const VIEWPORTS = {
  375: { viewport: { width: 375, height: 812 }, deviceScaleFactor: 2, isMobile: true, hasTouch: true },
  768: { viewport: { width: 768, height: 1024 }, deviceScaleFactor: 1, isMobile: true, hasTouch: true },
  1280: { viewport: { width: 1280, height: 800 }, deviceScaleFactor: 1 }
}

/** Pages capturées : l'accueil dans les deux versions, puis les pages du gabarit (après seulement). */
const PAGES = {
  avant: [['accueil-fr', '/'], ['accueil-en', '/en/'], ['tarifs', '/tarifs/'], ['en-pricing', '/en/pricing/']],
  apres: [
    ['accueil-fr', '/'], ['accueil-en', '/en/'],
    ['tarifs', '/tarifs/'], ['en-pricing', '/en/pricing/'],
    ['vs-ninjaone', '/comparatifs/palmi-vs-ninjaone/'], ['en-vs-ninjaone', '/en/compare/palmi-vs-ninjaone/'],
    ['fonctionnalites', '/fonctionnalites/'], ['bureau-a-distance', '/fonctionnalites/bureau-a-distance/'],
    ['faq', '/faq/'], ['404', '/page-absente/'], ['msp', '/msp/'], ['securite', '/securite/'],
    ['plan-du-site', '/plan-du-site/'], ['en-remote-desktop', '/en/features/remote-desktop/'],
    ['journaux-windows', '/fonctionnalites/journaux-windows/'], ['en-windows-event-logs', '/en/features/windows-event-logs/']
  ]
}

/** Menus ouverts (capture de l'écran visible) : sous-menu sur ordinateur, tiroir ailleurs. */
const MENUS = [
  ['sous-menu', '/fonctionnalites/bureau-a-distance/', ['1280'], ['.nav button.ouvre']],
  ['menu-mobile', '/fonctionnalites/bureau-a-distance/', ['375', '768'], ['#burger']],
  ['menu-mobile-fonctions', '/fonctionnalites/bureau-a-distance/', ['375'], ['#burger', '#drawer button.ouvre']]
]

/** Démarre le serveur de la landing d'un arbre (son propre serve.mjs) sur un port libre. */
async function serve (root) {
  const { landingServer } = await import(pathToFileURL(join(resolve(root), 'serve.mjs')).href)
  const server = landingServer(resolve(root))
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok))
  return { server, base: `http://127.0.0.1:${server.address().port}` }
}

const browser = await chromium.launch()
const shots = []
for (const [version, root] of [['avant', values.avant], ['apres', values.apres]]) {
  const { server, base } = await serve(root)
  for (const [device, options] of Object.entries(VIEWPORTS)) {
    const context = await browser.newContext({ ...options, reducedMotion: 'reduce', locale: 'fr-FR' })
    const page = await context.newPage()
    const errors = []
    page.on('console', (m) => { if (m.type() === 'error') errors.push(m.text()) })
    page.on('pageerror', (e) => errors.push(String(e)))
    const shoot = async (name, path, clicks, fullPage) => {
      const response = await page.goto(base + path, { waitUntil: 'networkidle' })
      await page.evaluate(() => document.fonts.ready)
      // images différées (loading="lazy") : défiler jusqu'en bas pour les charger, puis revenir en haut
      if (fullPage) {
        await page.evaluate(async () => {
          for (let y = 0; y < document.body.scrollHeight; y += innerHeight / 2) { scrollTo(0, y); await new Promise((r) => setTimeout(r, 60)) }
          scrollTo(0, 0)
        })
        await page.waitForLoadState('networkidle')
      }
      for (const selector of clicks) await page.click(selector)
      const dir = join(values.out, version, device)
      await mkdir(dir, { recursive: true })
      await page.screenshot({ path: join(dir, `${name}.jpg`), fullPage, type: 'jpeg', quality: 72 })
      // débordement horizontal : la page ne doit jamais défiler de côté
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
      // la page 404 se signale elle-même en console (« status of 404 ») : ce n'est pas une erreur de la page
      const own = (e) => name === '404' && /status of 404/.test(e)
      shots.push({ version, device, name, path, status: response.status(), overflow, errors: errors.splice(0).filter((e) => !own(e)) })
    }
    for (const [name, path] of PAGES[version]) await shoot(name, path, [], true)
    if (version === 'apres') {
      for (const [name, path, devices, clicks] of MENUS) if (devices.includes(device)) await shoot(name, path, clicks, false)
    }
    await context.close()
  }
  server.close()
}
await browser.close()

const rows = shots.map((s) => `<tr><td>${s.version}</td><td>${s.device}</td><td>${s.path}</td><td>${s.status}</td><td>${s.overflow}</td><td>${s.errors.join('<br>') || ''}</td><td><a href="${s.version}/${s.device}/${s.name}.jpg">${s.name}</a></td></tr>`).join('\n')
await writeFile(join(values.out, 'index.html'), `<!doctype html><meta charset="utf-8"><title>Captures du site</title><table border="1" cellpadding="4"><tr><th>Version</th><th>Appareil</th><th>Chemin</th><th>Statut</th><th>Débordement</th><th>Erreurs</th><th>Image</th></tr>\n${rows}\n</table>\n`)
for (const s of shots) console.log(`${s.version} ${s.device} ${s.path} ${s.status} débordement=${s.overflow}${s.errors.length ? ` ERREURS ${s.errors.join(' | ')}` : ''}`)
const bad = shots.filter((s) => s.version === 'apres' && (s.overflow > 0 || s.errors.length || s.status !== (s.name === '404' ? 404 : 200)))
if (bad.length) { console.error(`${bad.length} capture(s) en défaut`); process.exitCode = 1 }
