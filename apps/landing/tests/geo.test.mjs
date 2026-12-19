// Optimisation GEO (issue #270) : fraîcheur (dates du JSON-LD, « Mis à jour le », lastmod), llms.txt (alternatives,
// questions fréquentes, date), FAQ orientée IA, entités du JSON-LD. node:test, sans dépendance.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { ordinaire } from './ordinaire.mjs'
import { SITE_URL, renderPage } from '../serve.mjs'
import { ROOT as SITE_ROOT, generate, indexables, legalPages, vigueurJuridique } from '../site/generer.mjs'
import { dateLongue, jsonLd, texte } from '../site/gabarit.mjs'
import { MAJ_SITE, datesPage, fileOf, majRecente, page } from '../site/pages.mjs'
import { LIENS } from '../site/textes.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const read = (file) => ordinaire(readFileSync(join(ROOT, file), 'utf8'))
const LANGS = ['fr', 'en']
const graph = (key, l) => JSON.parse(jsonLd(key, l).match(/>([\s\S]*)<\/script>/)[1])['@graph']

test('datesPage : date de publication ≤ date de modification, jamais dans le futur, format ISO', () => {
  const aujourdhui = new Date().toISOString().slice(0, 10)
  for (const p of indexables()) {
    const d = datesPage(p)
    for (const v of Object.values(d)) assert.match(v, /^\d{4}-\d{2}-\d{2}$/, p.key)
    assert.ok(d.publiee <= d.modifiee, `${p.key} : publiée après modifiée`)
    assert.ok(d.modifiee <= aujourdhui, `${p.key} : modifiée dans le futur`)
  }
  assert.equal(majRecente(), indexables().map((p) => p.maj ?? MAJ_SITE).sort().at(-1))
})

test('JSON-LD : datePublished et dateModified sur chaque page (hors accueil et comparatifs, qui gardent le leur)', () => {
  for (const p of indexables().filter((x) => !x.home)) {
    for (const l of LANGS) {
      const web = graph(p.key, l).find((n) => [].concat(n['@type']).includes('WebPage'))
      assert.equal(web.dateModified, datesPage(p).modifiee, `${p.key}/${l} : dateModified`)
      if (!p.vs) assert.equal(web.datePublished, datesPage(p).publiee, `${p.key}/${l} : datePublished`)
    }
  }
})

test('« Mis à jour le » visible, avec <time> égal à la date du JSON-LD ; absent des comparatifs et du plan', () => {
  for (const p of indexables().filter((x) => !x.home)) {
    for (const l of LANGS) {
      const html = read(fileOf(p.key, l))
      const m = html.match(/<p class="maj">([^<]+) <time datetime="([^"]+)">([^<]+)<\/time><\/p>/)
      if (p.vs || p.key === 'plan') { assert.equal(m, null, `${p.key}/${l} : date visible inattendue`); continue }
      assert.ok(m, `${p.key}/${l} : « Mis à jour le » absent`)
      assert.equal(m[2], datesPage(p).modifiee)
      assert.equal(m[3], dateLongue(datesPage(p).modifiee, l))
      assert.equal(m[1], l === 'fr' ? 'Mis à jour le' : 'Updated')
    }
  }
  assert.equal(dateLongue('2026-12-01', 'fr'), '1er décembre 2026')
  assert.equal(dateLongue('2026-12-17', 'en'), 'December 17, 2026')
})

test('sitemap : les six pages juridiques ont un lastmod, celui de leur mention « En vigueur au »', () => {
  const xml = read('sitemap.xml')
  const legales = legalPages(SITE_ROOT)
  assert.ok(legales.length >= 6)
  for (const path of legales) {
    const maj = vigueurJuridique(SITE_ROOT, path.slice(1))
    assert.match(maj, /^\d{4}-\d{2}-\d{2}$/, `${path} : date de vigueur`)
    assert.ok(xml.includes(`<loc>{{SITE_URL}}${path}</loc>\n    <lastmod>${maj}</lastmod>`), `${path} : lastmod`)
  }
  assert.equal(vigueurJuridique(SITE_ROOT, 'juridique/cgu.html'), '2026-12-11')
})

test('entités JSON-LD : Organization.sameAs, SoftwareApplication (licence, systèmes), SoftwareSourceCode (dépôt)', () => {
  for (const l of LANGS) {
    const g = graph('accueil', l)
    const byId = (id) => g.find((n) => n['@id'] === `{{SITE_URL}}/#${id}`)
    assert.deepEqual(byId('editeur').sameAs, [LIENS.editeurGithub, LIENS.code])
    const app = byId('palmi')
    assert.equal(app.license, 'https://www.gnu.org/licenses/agpl-3.0.html')
    assert.equal(app.operatingSystem, 'Windows, Linux, macOS, Android')
    const code = byId('code')
    assert.equal(code['@type'], 'SoftwareSourceCode')
    assert.equal(code.codeRepository, LIENS.code)
    assert.equal(code.license, app.license)
    assert.equal(code.targetProduct['@id'], app['@id'])
  }
})

test('FAQ orientée IA : questions FR et EN dans la page et dans le FAQPage, réponses honnêtes sur les limites', () => {
  const attendues = {
    fr: ['Quel RMM open source pour un MSP ?', 'Existe-t-il une alternative auto-hébergée à TeamViewer ?', 'Existe-t-il un RMM libre français, hébergé en France ?', 'PALMI est-il gratuit ?', 'Qu’est-ce que PALMI ne fait pas ?'],
    en: ['Which open source RMM for an MSP?', 'Is there a self-hosted alternative to TeamViewer?', 'Is there a French open-source RMM, hosted in France?', 'Is PALMI free?', 'What does PALMI not do?']
  }
  for (const l of LANGS) {
    const questions = page('faq')[l].faq.flatMap((g) => g.questions)
    const web = graph('faq', l).find((n) => [].concat(n['@type']).includes('FAQPage'))
    for (const q of attendues[l]) {
      const item = questions.find((x) => x.q === q)
      assert.ok(item, `${l} : « ${q} » absente`)
      assert.ok(web.mainEntity.some((e) => e.name === q), `${l} : « ${q} » absente du FAQPage`)
    }
    const msp = texte(questions.find((x) => x.q === attendues[l][0]).a)
    assert.match(msp, l === 'fr' ? /ni supervision ni alertes/ : /no monitoring or alerting/, `${l} : limite de supervision`)
    // réponses courtes : au plus 90 mots
    for (const q of attendues[l].slice(0, 3)) assert.ok(texte(questions.find((x) => x.q === q).a).split(/\s+/).length <= 90, `${l} : « ${q} » trop longue`)
  }
})

test('llms.txt : date de mise à jour, section Alternatives (une ligne par comparatif), courte FAQ, équivalent anglais', () => {
  const txt = read('llms.txt')
  assert.ok(txt.includes(`Contenu mis à jour le ${majRecente()}.`))
  assert.ok(txt.includes(`Content updated on ${majRecente()}.`))
  const [fr, en] = txt.split('\n## English\n')
  assert.match(fr, /\n## Alternatives et comparatifs\n/)
  assert.match(en, /\n## Alternatives and comparisons\n/)
  assert.match(fr, /\n## Questions fréquentes\n/)
  assert.match(en, /\n## Frequently asked questions\n/)
  const vs = indexables().filter((p) => p.parent === 'comparatifs')
  assert.equal(vs.length, 5)
  for (const p of vs) {
    const nom = p.fr.crumb.replace(/^PALMI vs /, '')
    assert.ok(fr.includes(`- [Alternative à ${nom} : PALMI vs ${nom}]({{SITE_URL}}${p.fr.path})`), `${p.key} : ligne FR`)
    assert.ok(en.includes(`- [Alternative to ${nom} : PALMI vs ${nom}]({{SITE_URL}}${p.en.path})`), `${p.key} : ligne EN`)
  }
  for (const l of LANGS) for (const q of page('faq')[l].faq[0].questions) assert.ok((l === 'fr' ? fr : en).includes(`### ${q.q}\n\n`), `${l} : « ${q.q} » absente de llms.txt`)
  assert.ok(!/<[a-z]/i.test(txt.replace(/<[^>]*@[^>]*>/g, '')), 'balise HTML dans llms.txt')
})

test('aucune adresse écrite en dur : le générateur ne produit que le jeton {{SITE_URL}}', () => {
  for (const [file, content] of generate(SITE_ROOT)) {
    if (!/\.(html|txt|xml)$/.test(file) || file.startsWith('juridique/')) continue
    assert.ok(!/https?:\/\/(?:palmi-project\.org|rmm\.pulsemyit\.fr)/.test(content), `${file} : domaine en dur`)
  }
  assert.ok(renderPage(read('llms.txt'), SITE_URL).includes(`${SITE_URL}/llms-full.txt`))
})
