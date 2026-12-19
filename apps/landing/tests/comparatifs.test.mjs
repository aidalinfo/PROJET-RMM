// Comparatifs « PALMI vs X » (issue #212) : dix pages et deux index, texte validé repris tel quel, adresses,
// sitemap, llms.txt, JSON-LD (WebPage + FAQPage identique au texte visible), appels à l'action sans essai,
// liens de sources en nofollow noopener, mots interdits dans les cellules et phrases PALMI. node:test.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { SITE_URL, renderPage } from '../serve.mjs'
import { AGENTS } from '../site/agents.mjs'
import { V } from '../site/telechargements.mjs'
import { fileOf, page, pages } from '../site/pages.mjs'
import { texte } from '../site/gabarit.mjs'
import { typographieTexte } from '../site/typographie.mjs'
import { VS_EN, VS_EN_REPORTES } from '../site/vs-en.mjs'
import { VS_FR, VS_FR_REPORTES } from '../site/vs-fr.mjs'
import { TARIFS, mensuelCloud } from '../site/tarifs.mjs'
import { cibles } from '../site/vs.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const read = (file) => readFileSync(join(ROOT, file), 'utf8')
const SLUGS = ['tactical-rmm', 'teamviewer', 'meshcentral', 'rustdesk', 'ninjaone']
const BASE = { fr: '/comparatifs/', en: '/en/compare/' }
const DATA = { fr: VS_FR, en: VS_EN }
const vsPages = () => pages().filter((p) => p.parent === 'comparatifs')

test('cinq pages par langue sous /comparatifs/palmi-vs-<x>/ et /en/compare/palmi-vs-<x>/, plus un index par langue', () => {
  assert.equal(vsPages().length, 5)
  for (const l of ['fr', 'en']) {
    assert.equal(page('comparatifs')[l].path, BASE[l])
    for (const slug of SLUGS) {
      const p = page(`palmi-vs-${slug}`)
      assert.equal(p[l].path, `${BASE[l]}palmi-vs-${slug}/`)
      assert.ok(read(fileOf(p.key, l)).length > 5000, `${p.key}/${l}`)
      assert.ok(read(fileOf('comparatifs', l)).includes(`href="${p[l].path}"`), `${p.key}/${l} absente de l'index`)
    }
  }
})

// Le site français porte la typographie (#245) : les espaces insécables remplacent les espaces avant ? ! : ; et « ».
const ty = (l, t) => (l === 'fr' ? typographieTexte(t) : t)
const sansInsecable = (t) => t.replace(/[\u00a0\u202f]/g, ' ')

test('title, meta, H1 et « En bref » de chaque page sont ceux du texte validé', () => {
  for (const l of ['fr', 'en']) {
    for (const d of DATA[l]) {
      const html = read(fileOf(d.key, l))
      assert.ok(html.includes(`<title>${ty(l, d.title)}</title>`), `${d.key}/${l} : title`)
      assert.ok(html.includes(`<meta name="description" content="${ty(l, d.description).replace(/&/g, '&amp;')}">`) || html.includes(`content="${ty(l, d.description)}"`), `${d.key}/${l} : meta`)
      assert.ok(html.includes(`<h1>${ty(l, d.h1)}</h1>`), `${d.key}/${l} : h1`)
      assert.ok(sansInsecable(html).includes(sansInsecable(texte(d.enBref)).slice(0, 60)), `${d.key}/${l} : en bref`)
      assert.ok(sansInsecable(html).includes(sansInsecable(d.statut)), `${d.key}/${l} : statut`)
      assert.ok(sansInsecable(html).includes(sansInsecable(d.note).slice(0, 80)), `${d.key}/${l} : mention de bas de page`)
    }
  }
})

test('hreflang croisés, canonique absolue et JSON-LD WebPage + FAQPage aux réponses identiques au texte visible', () => {
  for (const p of vsPages()) {
    for (const l of ['fr', 'en']) {
      const html = renderPage(read(fileOf(p.key, l)), SITE_URL)
      assert.ok(html.includes(`<link rel="canonical" href="${SITE_URL}${p[l].path}">`), `${p.key}/${l} : canonique`)
      for (const [h, other] of [['fr', 'fr'], ['en', 'en'], ['x-default', 'fr']]) assert.ok(html.includes(`<link rel="alternate" hreflang="${h}" href="${SITE_URL}${p[other].path}">`), `${p.key}/${l} : hreflang ${h}`)
      const block = html.match(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/)[1]
      const web = JSON.parse(block)['@graph'].find((n) => [].concat(n['@type']).includes('WebPage'))
      assert.deepEqual([].concat(web['@type']).sort(), ['FAQPage', 'WebPage'])
      assert.equal(web.dateModified, '2026-12-17')
      const visible = [...html.matchAll(/<details><summary><h3>([\s\S]*?)<\/h3><\/summary><div>([\s\S]*?)<\/div><\/details>/g)].map((m) => [texte(m[1]), texte(m[2])])
      assert.equal(visible.length, web.mainEntity.length)
      visible.forEach(([q, a], i) => {
        assert.equal(sansInsecable(web.mainEntity[i].name), sansInsecable(q))
        assert.equal(sansInsecable(web.mainEntity[i].acceptedAnswer.text), sansInsecable(a))
      })
    }
  }
})

test('sitemap.xml (avec lastmod), llms.txt et llms-full.txt listent les dix pages et les deux index', () => {
  const sitemap = read('sitemap.xml')
  const llms = read('llms.txt')
  const full = read('llms-full.txt')
  for (const p of [page('comparatifs'), ...vsPages()]) {
    for (const l of ['fr', 'en']) {
      const loc = `<loc>{{SITE_URL}}${p[l].path}</loc>\n    <lastmod>2026-12-17</lastmod>`
      assert.ok(sitemap.includes(loc), `${p.key}/${l} : sitemap`)
      assert.ok(llms.includes(`]({{SITE_URL}}${p[l].path})`), `${p.key}/${l} : llms.txt`)
      assert.ok(full.includes(`URL: {{SITE_URL}}${p[l].path}\n`), `${p.key}/${l} : llms-full.txt`)
    }
  }
})

test('appels à l’action : liste d’attente SaaS et installation chez soi, aucun bouton d’essai ni d’inscription', () => {
  const texts = { fr: ['Demander à rejoindre la liste d\'attente SaaS', 'Installer PALMI chez soi'], en: ['Request to join the SaaS waiting list', 'Self-host PALMI'] }
  for (const p of vsPages()) {
    for (const l of ['fr', 'en']) {
      const html = read(fileOf(p.key, l))
      const buttons = [...html.matchAll(/<a class="btn[^"]*" href="([^"]*)">([^<]*)<\/a>/g)].map((m) => [m[1], m[2]])
      for (const t of texts[l]) assert.ok(buttons.some(([, x]) => x === t), `${p.key}/${l} : bouton « ${t} »`)
      const c = cibles(l)
      assert.ok(buttons.some(([h, x]) => x === texts[l][0] && h === c.attente))
      assert.ok(buttons.some(([h, x]) => x === texts[l][1] && h === c.installer))
      assert.ok(!buttons.some(([, x]) => /essai|trial|inscri|sign ?up|register|free/i.test(x)), `${p.key}/${l} : bouton d’essai ou d’inscription`)
    }
  }
})

test('liens de sources externes en nofollow noopener ; liens des agents définis dans agents.mjs seulement', () => {
  for (const p of vsPages()) {
    for (const l of ['fr', 'en']) {
      const html = read(fileOf(p.key, l)).replace(/<head>[\s\S]*?<\/head>|<footer[\s\S]*?<\/footer>|<header[\s\S]*?<\/header>|<nav[\s\S]*?<\/nav>|<div class="act">[\s\S]*?<\/div>/g, '')
      for (const [, attrs, href] of [...html.matchAll(/<a ([^>]*?)href="(https?:\/\/[^"]+)"/g)].map((m) => [m[0], m[0], m[2]])) {
        if (AGENTS.some((a) => a.href === href)) continue
        assert.ok(/rel="nofollow noopener"/.test(html.slice(html.indexOf(href), html.indexOf(href) + href.length + 60)), `${p.key}/${l} : ${href}`)
        assert.ok(attrs)
      }
      for (const a of AGENTS) assert.ok(html.includes(`href="${a.href}"`), `${p.key}/${l} : ${a[l]}`)
      assert.ok(html.includes('id="telecharger-agents"'))
    }
  }
  assert.equal(AGENTS.length, 7)
  // les liens suivent la version publique (telechargements.mjs), comme la version citée dans le texte
  for (const a of AGENTS) assert.ok(a.href.endsWith(`/releases/${V}`), a.href)
})

test('tableaux lisibles au téléphone : chaque cellule porte l’étiquette de sa colonne, défilement sur tablette', () => {
  const css = read('site.css')
  assert.match(css, /\.tbl\.vs td\[data-label\]::before\{content:attr\(data-label\)/)
  assert.match(css, /\.tbl-scroll\{overflow-x:auto/)
  for (const p of vsPages()) for (const l of ['fr', 'en']) {
    const html = read(fileOf(p.key, l))
    assert.match(html, /<div class="tbl-scroll"><table class="tbl vs">/)
    const tds = [...html.matchAll(/<td( data-label="[^"]+")?>/g)]
    assert.ok(tds.length > 20 && tds.every((m) => m[1]), `${p.key}/${l} : cellule sans étiquette`)
  }
})

test('aucun essai ni « à confirmer » dans les cellules et phrases PALMI (les essais des concurrents restent)', () => {
  const banned = /\b(essai|essais|trial|trials)\b|à confirmer|to be confirmed/i
  for (const l of ['fr', 'en']) {
    for (const d of DATA[l]) {
      const palmi = [d.enBref, d.statut, d.note]
      for (const s of d.sections) {
        for (const b of s.blocks) {
          if (b.t === 'table') for (const r of b.rows) palmi.push(r[0], r[1])
          else if (/^(Quand choisir PALMI|When to choose PALMI|Comment passer|How to move)/.test(s.title)) palmi.push(...(b.items ?? [b.text]))
        }
      }
      for (const q of d.faq) if (/PALMI/.test(q.q)) palmi.push(...q.a)
      for (const x of palmi) assert.ok(!banned.test(x), `${d.key}/${l} : « ${x.slice(0, 60)}… »`)
    }
  }
  // pages d'index et bloc commun
  for (const l of ['fr', 'en']) assert.ok(!banned.test(texte(read(fileOf('comparatifs', l)).replace(/<head>[\s\S]*?<\/head>/, ''))))
})

test('prix PALMI : la grille des dix pages est celle de tarifs.mjs, sans la modifier', () => {
  const frais = (c, l) => { const n = (c / 100).toFixed(2); return l === 'fr' ? n.replace('.', ',') : n }
  for (const l of ['fr', 'en']) {
    const { cloud } = TARIFS
    const want = [cloud.mensuel, cloud.annuel, cloud.palier.mensuel, cloud.palier.annuel, mensuelCloud(250), mensuelCloud(250, true)].map((c) => frais(c, l))
    assert.equal(cloud.palier.de, 101)
    assert.equal(cloud.devisAuDela, 500)
    for (const d of DATA[l]) {
      const price = d.sections.flatMap((s) => s.blocks).filter((b) => b.t === 'table').flatMap((b) => b.rows).find((r) => /^(Prix|Price)$/.test(r[0]))
      if (!price) continue
      for (const n of want.map((x) => x.replace(/,00$|\.00$/, ''))) assert.ok(price[1].includes(n), `${d.key}/${l} : ${n}`)
    }
  }
})

test('liens internes : accueil, MSP, fonctionnalités concernées et pied mènent aux comparatifs ; les comparatifs mènent à Hébergement et Fonctionnalités', () => {
  for (const l of ['fr', 'en']) {
    const hub = page('comparatifs')[l].path
    for (const k of ['accueil', 'msp', 'scripts', 'bureau-a-distance', 'deploiement-logiciels', 'correctifs-windows', 'agents-ia']) {
      const html = k === 'accueil' ? read(l === 'fr' ? 'index.html' : 'en/index.html') : read(fileOf(k, l))
      assert.ok(html.includes(`href="${hub}"`), `${k}/${l} : lien vers les comparatifs`)
    }
    for (const p of vsPages()) {
      const html = read(fileOf(p.key, l))
      for (const k of ['hebergement', 'fonctionnalites']) assert.ok(html.includes(`<p class="voir">`) && html.includes(`href="${page(k)[l].path}">`), `${p.key}/${l} : ${k}`)
    }
  }
})

test('licence Tactical RMM (revue du 19/12, #267), carte et meta Atera, sources datées', () => {
  const files = ['llms.txt', 'llms-full.txt', 'sitemap.xml']
  const all = []
  for (const l of ['fr', 'en']) for (const k of ['comparatifs', ...SLUGS.map((x) => `palmi-vs-${x}`)]) all.push(read(fileOf(k, l)))
  const text = [...all, ...files.map(read), read('site/vs-fr.mjs'), read('site/vs-en.mjs')].join('\n')
  assert.ok(!/>(?:Join the SaaS waiting list|Rejoindre la liste d'attente SaaS)</.test(all.join('\n')), 'ancien libellé du bouton')
  // La revue du 19/12 (#267) rétablit l'accord écrit préalable de la licence Tactical RMM, que la relecture du
  // 17/12 soir avait retiré : décision à confirmer par la relecture juridique avant l'intégration.
  for (const bad of ['PALMI par appareil', 'PALMI per device', 'Rejoindre la liste d\'attente SaaS']) {
    assert.ok(!text.includes(bad), `« ${bad} » ne doit plus figurer`)
  }
  const fr = { faq: `Pour Tactical RMM (https://docs.tacticalrmm.com/license/, vérifié le 18/12/2026) : la licence autorise l'hébergement et l'usage pour gérer des réseaux internes ou clients, mais exige l'accord écrit préalable d'AmidaWare pour tout usage commercial ou à but lucratif (« all commercial use and/or for-profit service use ») et n'autorise pas son usage dans un autre service commercial ou à but lucratif, notamment le SaaS, l'hébergement géré, les services d'installation ou de configuration et la vente de services ou de produits ; vérifiez ses conditions directement auprès du concédant.` }
  const en = { faq: `For Tactical RMM (https://docs.tacticalrmm.com/license/, checked 18/12/2026): the license permits hosting and use to manage in-house or customer networks, but requires AmidaWare's prior written approval for "all commercial use and/or for-profit service use" and does not allow its use as part of any other commercial or for-profit service, including SaaS, managed hosting, installation or configuration services and the sale of services or products; check its terms directly with the licensor.` }
  const frT = VS_FR.find((d) => d.key === 'palmi-vs-tactical-rmm')
  const enT = VS_EN.find((d) => d.key === 'palmi-vs-tactical-rmm')
  assert.ok(frT.faq.some((q) => q.a.join(' ').includes(fr.faq)))
  assert.ok(enT.faq.some((q) => q.a.join(' ').includes(en.faq)))
  const licence = (d) => d.sections.flatMap((x) => x.blocks).filter((b) => b.t === 'table').flatMap((b) => b.rows).find((r) => /^(Licence|License)$/.test(r[0]))[2]
  assert.equal(licence(frT), `Tactical RMM License Version 1.0 : « not an open-source software license » ; la licence autorise l'hébergement et l'usage pour gérer des réseaux internes ou clients, mais exige l'accord écrit préalable d'AmidaWare pour tout usage commercial ou à but lucratif (« all commercial use and/or for-profit service use ») et n'autorise pas son usage dans un autre service commercial ou à but lucratif, notamment le SaaS, l'hébergement géré, les services d'installation ou de configuration et la vente de services ou de produits ; vérifiez ses conditions directement auprès du concédant`)
  assert.equal(licence(enT), `Tactical RMM License Version 1.0: "not an open-source software license"; the license permits hosting and use to manage in-house or customer networks, but requires AmidaWare's prior written approval for "all commercial use and/or for-profit service use" and does not allow its use as part of any other commercial or for-profit service, including SaaS, managed hosting, installation or configuration services and the sale of services or products; check its terms directly with the licensor`)
  assert.ok(VS_FR_REPORTES.find((d) => d.key === 'palmi-vs-atera').description.startsWith('Atera facture par technicien ; une tarification PALMI Cloud par appareil est prévue à l\'ouverture. '))
  assert.ok(VS_EN_REPORTES.find((d) => d.key === 'palmi-vs-atera').description.startsWith('Atera charges per technician; per-device pricing is planned when PALMI Cloud opens. '))
  // « sources datées » : chaque page affiche une colonne de sources portant la date de vérification
  for (const l of ['fr', 'en']) for (const d of DATA[l]) {
    const table = d.sections.flatMap((x) => x.blocks).find((b) => b.t === 'table')
    assert.match(table.head.at(-1), /18\/12\/2026/, `${d.key}/${l} : sources non datées`)
    assert.match(d.note, /18\/12\/2026|18 December 2026/)
  }
})

test('Atera reporté (décision du 18/12) : aucune page, aucune entrée dans les index, le sitemap ni llms', () => {
  for (const f of ['comparatifs/index.html', 'en/compare/index.html', 'sitemap.xml', 'llms.txt', 'llms-full.txt']) {
    assert.ok(!/atera/i.test(readFileSync(join(ROOT, f), 'utf8')), `${f} cite Atera`)
  }
  assert.ok(!existsSync(join(ROOT, 'comparatifs/palmi-vs-atera')))
  assert.ok(!existsSync(join(ROOT, 'en/compare/palmi-vs-atera')))
})

test('en-tête, menu mobile et pied de page de toutes les pages : lien « Comparatifs » (FR) vers /comparatifs/ et « Compare » (EN) vers /en/compare/', () => {
  const tous = pages()
  let n = 0
  for (const p of tous) {
    for (const l of ['fr', 'en']) {
      const f = fileOf(p.key, l)
      if (!f) continue
      const html = read(f)
      const pied = html.slice(html.indexOf('<footer'))
      const lien = l === 'fr' ? /<a href="\/comparatifs\/"[^>]*>Comparatifs<\/a>/ : /<a href="\/en\/compare\/"[^>]*>Compare<\/a>/ // sur les comparatifs, le lien porte aria-current
      assert.ok(lien.test(pied), `${f} : lien de pied de page`)
      const entete = /<header[\s\S]*?<\/header>/.exec(html)[0]
      assert.ok(lien.test(entete), `${f} : lien dans l'en-tête`)
      const tiroir = /<nav class="drawer"[\s\S]*?<\/nav>/.exec(html)[0]
      assert.ok(lien.test(tiroir), `${f} : lien dans le menu mobile`)
      n++
    }
  }
  assert.ok(n >= tous.length, `${n} pages contrôlées sur ${tous.length}`)
})
