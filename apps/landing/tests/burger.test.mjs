// Menu mobile (issue #275) : site.js est la seule source de la gestion du burger. Un second gestionnaire de clic
// dans le script en ligne de l'accueil rouvrait ce que le premier refermait : le tiroir ne s'ouvrait jamais.
// 1. Garde statique (toujours exécutée) : aucun script en ligne ne touche #burger ni #drawer.
// 2. Parcours réel à 390 px dans Chromium (si PLAYWRIGHT_CORE pointe vers playwright-core, sinon ignoré) :
//    le tiroir s'ouvre au 1er clic, se referme au 2e, sur /, /en/ et /tarifs/ (non-régression).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { landingServer } from '../serve.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const PAGES = ['/', '/en/', '/tarifs/']

for (const file of ['index.html', 'en/index.html']) {
  test(`${file} : le script en ligne ne gère pas le burger`, () => {
    const html = readFileSync(join(ROOT, file), 'utf8')
    const inline = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map((m) => m[1]).join('\n')
    assert.doesNotMatch(inline, /getElementById\(['"]burger['"]\)/)
    assert.doesNotMatch(inline, /getElementById\(['"]drawer['"]\)/)
    assert.match(html, /<script src="\/site\.js" defer><\/script>/)
  })
}

const pwCore = process.env.PLAYWRIGHT_CORE
test('burger à 390 px : s’ouvre puis se referme au 2e clic', { skip: pwCore ? false : 'PLAYWRIGHT_CORE absente' }, async () => {
  const { chromium } = await import(pathToFileURL(join(resolve(pwCore), 'index.mjs')).href)
  const server = landingServer(ROOT)
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok))
  const base = `http://127.0.0.1:${server.address().port}`
  const browser = await chromium.launch()
  try {
    const context = await browser.newContext({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, reducedMotion: 'reduce' })
    for (const path of PAGES) {
      const page = await context.newPage()
      await page.goto(base + path, { waitUntil: 'load' })
      const burger = page.locator('#burger')
      const drawer = page.locator('#drawer')
      assert.equal(await drawer.evaluate((el) => el.classList.contains('open')), false, `${path} : tiroir fermé au départ`)
      await burger.click()
      assert.equal(await drawer.evaluate((el) => el.classList.contains('open')), true, `${path} : tiroir ouvert au 1er clic`)
      assert.equal(await burger.getAttribute('aria-expanded'), 'true', `${path} : aria-expanded vrai`)
      await burger.click()
      assert.equal(await drawer.evaluate((el) => el.classList.contains('open')), false, `${path} : tiroir refermé au 2e clic`)
      assert.equal(await burger.getAttribute('aria-expanded'), 'false', `${path} : aria-expanded faux`)
      await page.close()
    }
  } finally {
    await browser.close()
    await new Promise((ok) => server.close(ok))
  }
})
