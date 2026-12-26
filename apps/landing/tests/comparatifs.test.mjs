// Comparatifs « PALMI vs X » (issue #212) : dix pages et deux index, texte validé repris tel quel, adresses,
// sitemap, llms.txt, JSON-LD (WebPage + FAQPage identique au texte visible), appels à l'action sans essai,
// liens de sources en nofollow noopener, mots interdits dans les cellules et phrases PALMI. node:test.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { SITE_URL, renderPage } from '../serve.mjs'
import { AGENTS } from '../site/agents.mjs'
import { V_AGENTS, V_SERVEUR } from '../site/telechargements.mjs'
import { fileOf, page, pages } from '../site/pages.mjs'
import { texte } from '../site/gabarit.mjs'
import { typographieTexte } from '../site/typographie.mjs'
import { VS_EN, VS_EN_REPORTES } from '../site/vs-en.mjs'
import { VS_FR, VS_FR_REPORTES } from '../site/vs-fr.mjs'
import { LIBRES_EN, COMMUN_EN } from '../site/vs-libres-en.mjs'
import { LIBRES_FR, COMMUN_FR } from '../site/vs-libres-fr.mjs'
import { TARIFS, mensuelCloud } from '../site/tarifs.mjs'
import { cibles, MAJ_VS } from '../site/vs.mjs'
import { esc } from '../site/composants.mjs'
import { GRILLE, GROUPES, LIGNES, CONDITIONS, ETATS, VERIFIE_LE, caseDe, nomLigne, notes } from '../site/vs-grille.mjs'
import { BESOINS, GEO } from '../site/vs-geo.mjs'
import { DEBUT, PRODUITS, extraitMd, metaFichiers, preuvesDe, sectionPreuves } from '../site/vs-grille-preuves.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const read = (file) => readFileSync(join(ROOT, file), 'utf8')
const SLUGS = ['tactical-rmm', 'teamviewer', 'meshcentral', 'rustdesk', 'ninjaone']
const BASE = { fr: '/comparatifs/', en: '/en/compare/' }
const DATA = { fr: VS_FR, en: VS_EN }
const vsPages = () => pages().filter((p) => p.parent === 'comparatifs')
const SLUGS_LIBRES = ['medulla', 'netlock-rmm', 'breeze']
const LIBRES = { fr: LIBRES_FR, en: LIBRES_EN }
const COMMUN = { fr: COMMUN_FR, en: COMMUN_EN }

test('huit pages par langue sous /comparatifs/palmi-vs-<x>/ et /en/compare/palmi-vs-<x>/, plus un index par langue', () => {
  assert.equal(vsPages().length, 8)
  for (const l of ['fr', 'en']) {
    assert.equal(page('comparatifs')[l].path, BASE[l])
    for (const slug of [...SLUGS, ...SLUGS_LIBRES]) {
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
      assert.equal(web.dateModified, MAJ_VS)
      // la question d'ouverture (GEO, #267) ouvre la FAQPage : visible en tête de page, réponse identique (pas sur les trois pages sans verdict, #387)
      const libre = LIBRES[l].some((d) => d.key === p.key)
      const geo = html.match(/<h2 class="bref-q">([\s\S]*?)<\/h2><p class="lede">([\s\S]*?)<\/p>/)
      assert.equal(Boolean(geo), !libre, `${p.key}/${l} : question d'ouverture`)
      const visible = [...(geo ? [[texte(geo[1]), texte(geo[2])]] : []), ...[...html.matchAll(/<details><summary><h3>([\s\S]*?)<\/h3><\/summary><div>([\s\S]*?)<\/div><\/details>/g)].map((m) => [texte(m[1]), texte(m[2])])]
      assert.equal(visible.length, web.mainEntity.length)
      visible.forEach(([q, a], i) => {
        assert.equal(sansInsecable(web.mainEntity[i].name), sansInsecable(q))
        assert.equal(sansInsecable(web.mainEntity[i].acceptedAnswer.text), sansInsecable(a))
      })
    }
  }
})

test('sitemap.xml (avec lastmod), llms.txt et llms-full.txt listent les seize pages et les deux index', () => {
  const sitemap = read('sitemap.xml')
  const llms = read('llms.txt')
  const full = read('llms-full.txt')
  for (const p of [page('comparatifs'), ...vsPages()]) {
    for (const l of ['fr', 'en']) {
      const loc = `<loc>{{SITE_URL}}${p[l].path}</loc>\n    <lastmod>${MAJ_VS}</lastmod>`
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
      // chaque balise est contrôlée elle-même : une adresse peut être le début d'une autre, plus longue (#388)
      for (const [balise, href] of html.matchAll(/<a [^>]*?href="(https?:\/\/[^"]+)"[^>]*>/g)) {
        if (AGENTS.some((a) => a.href === href)) continue
        assert.ok(balise.includes('rel="nofollow noopener"'), `${p.key}/${l} : ${href}`)
      }
      for (const a of AGENTS) assert.ok(html.includes(`href="${a.href}"`), `${p.key}/${l} : ${a[l]}`)
      assert.ok(html.includes('id="telecharger-agents"'))
    }
  }
  assert.equal(AGENTS.length, 7)
  // les liens suivent la version publique (telechargements.mjs), comme la version citée dans le texte
  for (const a of AGENTS) assert.ok(a.href.endsWith(`/releases/${V_AGENTS}`), a.href)
})

test('tableaux lisibles au téléphone : chaque cellule porte l’étiquette de sa colonne, défilement sur tablette', () => {
  const css = read('site.css')
  assert.match(css, /\.tbl\.vs td\[data-label\]::before\{content:attr\(data-label\)/)
  assert.match(css, /\.tbl-scroll\{overflow-x:auto/)
  for (const p of vsPages()) for (const l of ['fr', 'en']) {
    const html = read(fileOf(p.key, l))
    assert.match(html, /<div class="tbl-scroll"><table class="tbl vs( libre)?">/)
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
  const fr = { faq: `Pour Tactical RMM (https://docs.tacticalrmm.com/license/, vérifié le 19/12/2026) : la licence autorise l'hébergement et l'usage pour gérer des réseaux internes ou clients, mais exige l'accord écrit préalable d'AmidaWare pour tout usage commercial ou à but lucratif (« all commercial use and/or for-profit service use ») et n'autorise pas son usage dans un autre service commercial ou à but lucratif, notamment le SaaS, l'hébergement géré, les services d'installation ou de configuration et la vente de services ou de produits ; vérifiez ses conditions directement auprès du concédant.` }
  const en = { faq: `For Tactical RMM (https://docs.tacticalrmm.com/license/, checked 19/12/2026): the license permits hosting and use to manage in-house or customer networks, but requires AmidaWare's prior written approval for "all commercial use and/or for-profit service use" and does not allow its use as part of any other commercial or for-profit service, including SaaS, managed hosting, installation or configuration services and the sale of services or products; check its terms directly with the licensor.` }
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
    assert.match(table.head.at(-1), /19\/12\/2026/, `${d.key}/${l} : sources non datées`)
    assert.match(d.note, /19\/12\/2026|19 December 2026/)
    // version de PALMI : jamais figée dans le texte, le statut porte le jeton remplacé à chaque réponse
    assert.ok(d.statut.includes('{{VERSION}}'), `${d.key}/${l} : statut`)
    for (const v of [V_AGENTS, V_SERVEUR]) assert.ok(!JSON.stringify(d).includes(v), `${d.key}/${l} : version figée`)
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

// ---------- Grille de fonctionnalités (#267) ----------

const PREUVES = join(ROOT, '../../docs/preuves/comparatifs/2026-12-18')
const espaces = (s) => s.replace(/\s+/g, ' ').trim()
// ordre de la grille : quatre groupes (parc, prise en main, automatisation, sécurité et audit)
const FONCTIONS = ['inventaire', 'agent', 'bureau-a-distance', 'terminal-a-distance', 'transfert-de-fichiers', 'scripts', 'taches-planifiees', 'deploiement-logiciels', 'correctifs-windows', 'fenetres-de-maintenance', 'agents-ia', 'journaux-windows', 'journal-d-audit']

test('grille : les 13 fonctions du menu, la supervision et les 5 conditions, une case par produit', () => {
  assert.deepEqual(LIGNES.filter((l) => l.page).map((l) => l.page), FONCTIONS)
  for (const k of ['supervision', 'licence', 'autoheb', 'france', 'prix', 'plateformes']) assert.ok(LIGNES.some((l) => l.key === k), k)
  assert.deepEqual(Object.keys(GRILLE).sort(), PRODUITS.map((p) => p.cle).sort())
  for (const p of PRODUITS) {
    assert.deepEqual(Object.keys(GRILLE[p.cle]).sort(), LIGNES.map((l) => l.key).sort(), p.nom)
    for (const l of LIGNES) assert.ok(ETATS.includes(GRILLE[p.cle][l.key].e), `${p.nom}/${l.key}`)
  }
})

test('grille : chaque case autre que « non vérifié » a un libellé FR et EN et des extraits retrouvés mot pour mot dans leur capture', () => {
  let n = 0
  for (const p of PRODUITS) {
    for (const l of LIGNES) {
      const c = GRILLE[p.cle][l.key]
      const lieu = `${p.nom}/${l.key}`
      if (c.e === 'nv') { assert.equal(c.fr + c.en, '', `${lieu} : une case non vérifiée n'a pas de libellé`); continue }
      const max = CONDITIONS.includes(l) ? 240 : 90 // conditions : texte sous la grille
      assert.ok(c.fr && c.en && c.fr.length <= max && c.en.length <= max, `${lieu} : libellé`)
      assert.ok(!/[\u2013\u2014]/.test(c.fr + c.en), `${lieu} : tiret long`)
      if (['licence', 'prix', 'plateformes'].includes(l.key)) assert.ok(['info', 'nv'].includes(c.e), `${lieu} : case de texte`)
      else if (!CONDITIONS.includes(l)) assert.notEqual(c.e, 'info', `${lieu} : picto attendu`)
      for (const lang of ['fr', 'en']) {
        const ps = preuvesDe(p.cle, c, lang)
        assert.ok(ps.length >= 1, `${lieu}/${lang} : aucune preuve`)
        for (const x of ps) {
          assert.ok(p.cle === 'palmi' ? (lang === 'fr' ? /^palmi\// : /^palmi-en\//).test(x.f) : /^(\.\.\/2026-12-(19|24)\/)?concurrents\//.test(x.f), `${lieu} : ${x.f}`) // captures du 18/12, du 19/12 (revue, #267) ou du 24/12 (#388)
          assert.ok(espaces(readFileSync(join(PREUVES, x.f), 'utf8')).includes(espaces(x.x)), `${lieu} : extrait absent de ${x.f} : « ${x.x.slice(0, 60)} »`)
          n++
        }
      }
    }
  }
  assert.ok(n > 100, `${n} extraits`)
})

test('grille : une case datée ou précisée (#388) garde ses extraits, sa date affichée et son adresse', () => {
  const meta = metaFichiers(readFileSync(join(PREUVES, 'PREUVES-LIGNE-A-LIGNE.md'), 'utf8'))
  for (const d of VS_FR) for (const l of LIGNES) {
    const c = GRILLE[d.key][l.key]
    if (!c.verifie) continue
    for (const x of c.preuves) {
      assert.ok(espaces(readFileSync(join(PREUVES, x.f), 'utf8')).includes(espaces(x.x)), `${d.key}/${l.key} : ${x.x.slice(0, 60)}`)
      for (const lang of ['fr', 'en']) assert.ok(read(fileOf(d.key, lang)).includes(`href="${esc(meta[x.f].url)}"`), `${d.key}/${lang} : ${meta[x.f].url}`)
    }
    for (const [lang, mot] of [['fr', 'Relu le'], ['en', 'Rechecked on']]) assert.ok(sansInsecable(read(fileOf(d.key, lang))).includes(`${mot} ${c.verifie}`), `${d.key}/${lang} : date`)
  }
  // la phrase retirée le 24/12 ne revient pas
  for (const lang of ['fr', 'en']) assert.ok(!/monitoring » seulement|"monitoring" scope|monitoring scope/.test(read(fileOf('palmi-vs-ninjaone', lang))), lang)
})

test('grille : PREUVES-LIGNE-A-LIGNE.md porte une ligne par case, à jour (tools/comparatifs/grille-preuves.mjs)', () => {
  const md = readFileSync(join(PREUVES, 'PREUVES-LIGNE-A-LIGNE.md'), 'utf8')
  assert.ok(md.includes(DEBUT), 'section de la grille absente')
  assert.equal(sectionPreuves(md), md, 'section de la grille périmée : relancer tools/comparatifs/grille-preuves.mjs puis revue-humaine.mjs')
  for (const p of PRODUITS) for (const l of LIGNES) {
    const c = GRILLE[p.cle][l.key]
    if (c.e !== 'nv') for (const x of c.preuves) assert.ok(md.includes(`« ${extraitMd(x.x)} »`), `${p.nom}/${l.key}`)
  }
  const revue = readFileSync(join(PREUVES, 'REVUE-HUMAINE.md'), 'utf8')
  assert.ok(revue.startsWith('# Revue humaine'), 'REVUE-HUMAINE.md commence par son titre')
  assert.ok(revue.includes('| grille |'), 'REVUE-HUMAINE.md à régénérer (lignes de la grille absentes)')
})

test('page comparative : ouverture, grille, conditions, verdict, détails, dans cet ordre', () => {
  const choisir = /^(Quand choisir|When to choose)/
  for (const l of ['fr', 'en']) {
    for (const d of DATA[l]) {
      const html = sansInsecable(read(fileOf(d.key, l)))
      const iQ = html.indexOf('<h2 class="bref-q">')
      const iG = html.indexOf('id="grille"')
      const iC = html.indexOf('<table class="tbl vs cond">')
      const iV = html.indexOf('id="verdict"')
      const iD = html.indexOf('id="details"')
      const iT = html.indexOf('<table class="tbl vs">')
      assert.ok(iQ > 0 && iQ < iG && iG < iC && iC < iV && iV < iD && iD < iT, `${d.key}/${l} : ordre ouverture, grille, conditions, verdict, détails, tableau`)
      // ouverture : la question et la réponse de vs-geo.mjs, liens vers fonctionnalités, MSP, open source, installation
      const g = GEO[d.key][l]
      assert.equal(d.title, g.title)
      assert.ok(html.includes(sansInsecable(ty(l, esc(g.q)))), `${d.key}/${l} : question`)
      const bref = html.slice(iQ, iG)
      for (const k of ['fonctionnalites', 'msp', 'open-source', 'doc-installation']) assert.ok(bref.includes(`href="${page(k)[l].path}"`), `${d.key}/${l} : lien ${k}`)
      // verdict : deux cartes, PALMI d'abord ; chaque point des listes « Quand choisir » une seule fois ; non-affiliation dessous
      const verdict = html.slice(iV, iD)
      assert.equal((verdict.match(/<div class="choix/g) ?? []).length, 2)
      assert.ok(verdict.indexOf('class="choix palmi"') < verdict.indexOf('class="choix"'))
      assert.ok(verdict.includes(l === 'fr' ? `Choisir ${d.nom} si…` : `Choose ${d.nom} if…`))
      assert.ok(verdict.includes(l === 'fr' ? 'Pulse myIT n\'est affilié à aucun des éditeurs cités.' : 'Pulse myIT is not affiliated with any of the vendors mentioned.'))
      for (const s of d.sections.filter((x) => choisir.test(x.title))) {
        for (const i of s.blocks.flatMap((b) => b.items ?? [b.text])) assert.equal(texte(verdict).split(sansInsecable(texte(i.replace(/\*\*/g, ''))).slice(0, 50)).length - 1, 1, `${d.key}/${l} : ${i.slice(0, 40)}`)
      }
    }
  }
})

test('grille : légende datée au-dessus, en-tête PALMI | concurrent, quatre groupes, toutes les lignes', () => {
  for (const l of ['fr', 'en']) {
    for (const d of DATA[l]) {
      const html = sansInsecable(read(fileOf(d.key, l)))
      const iG = html.indexOf('id="grille"')
      const sec = html.slice(iG, html.indexOf('id="verdict"'))
      const iL = sec.indexOf('<div class="legende">')
      assert.ok(iL > 0 && iL < sec.indexOf('<table class="grille">'), `${d.key}/${l} : légende au-dessus`)
      assert.ok(sec.includes(l === 'fr' ? `Sources vérifiées le ${VERIFIE_LE}` : `Sources checked on ${VERIFIE_LE}`))
      for (const e of ['oui', 'partiel', 'non', 'nv']) assert.ok(sec.includes(`<span class="etat ${e}"><svg class="ic" aria-hidden="true"><use href="/icones.svg#i-etat-${e}"/></svg>`), `${d.key}/${l} : légende ${e}`)
      const grid = sec.slice(sec.indexOf('<table class="grille">'), sec.indexOf('</table>'))
      assert.match(grid, /<thead><tr><th scope="col">[^<]+<\/th><th scope="col" class="palmi"><img src="\/palmi-tuile.svg" alt="" width="20" height="20">PALMI<\/th>/)
      assert.ok(grid.includes(`>${d.nom}</th></tr></thead>`), `${d.key}/${l} : colonne ${d.nom}`)
      assert.equal((grid.match(/<tbody>/g) ?? []).length, GROUPES.length)
      for (const g of GROUPES) assert.ok(grid.includes(`<tr class="groupe"><th colspan="3" scope="colgroup">${g[l]}</th></tr>`))
      const tds = [...grid.matchAll(/<td class="g-(\w+)">/g)].map((m) => m[1])
      assert.deepEqual(tds, GROUPES.flatMap((g) => g.lignes).flatMap((x) => [caseDe('palmi', x.key).e, caseDe(d.key, x.key).e]), `${d.key}/${l} : états`)
      for (const ligne of GROUPES.flatMap((g) => g.lignes)) {
        assert.ok(grid.includes(sansInsecable(esc(nomLigne(ligne, l)))), `${d.key}/${l} : ligne ${ligne.key}`)
        // « Partiel » porte sa précision dans la case ; les autres libellés sont dans les détails
        for (const cle of ['palmi', d.key]) {
          const c = caseDe(cle, ligne.key)
          if (c.e === 'partiel') assert.ok(grid.includes(`<span class="sr"> : </span><span class="prec">${sansInsecable(esc(c[l]))}</span>`), `${d.key}/${l} : ${cle}/${ligne.key}`)
          if (c[l]) assert.ok(html.slice(html.indexOf('id="details"')).includes(sansInsecable(esc(c[l]))), `${d.key}/${l} : détail ${cle}/${ligne.key}`)
        }
      }
      // conditions : en texte, mêmes lignes et même ordre sur toutes les pages
      const cond = sec.slice(sec.indexOf('<table class="tbl vs cond">'))
      assert.deepEqual([...cond.matchAll(/<tr><th scope="row">([^<]+)<\/th>/g)].map((m) => m[1]), CONDITIONS.map((c) => esc(c[l])))
    }
  }
})

test('grille : chaque Oui ou Partiel du concurrent renvoie par une note numérotée à sa source dans les détails', () => {
  for (const l of ['fr', 'en']) for (const d of DATA[l]) {
    const html = read(fileOf(d.key, l))
    const n = notes(d.key)
    assert.ok(n.size > 0, d.key)
    for (const [, num] of n) {
      assert.ok(html.includes(`<a class="ref" href="#src-${d.key}-${num}"`), `${d.key}/${l} : note ${num}`)
      const cible = html.indexOf(`<div class="det-case" id="src-${d.key}-${num}">`)
      assert.ok(cible > html.indexOf('id="details"'), `${d.key}/${l} : cible ${num}`)
      assert.ok(html.slice(cible, html.indexOf('</div>', cible)).includes('<ul class="sources"><li><a href="http'), `${d.key}/${l} : source ${num}`)
    }
    // détails lisibles sans clic : groupes ouverts
    assert.equal((html.match(/<details open><summary><h3>/g) ?? []).length, GROUPES.length)
  }
})

test('grille : « Non » gris sans fond ni rouge, aucun défilement horizontal, en-tête collant sous la barre', () => {
  const css = read('site.css')
  const regle = (sel) => (css.match(new RegExp(`${sel.replace(/[.]/g, '\\.')}\\{([^}]*)\\}`)) ?? [])[1] ?? ''
  assert.match(regle('.etat.non'), /color:var\(--t3\)/)
  assert.doesNotMatch(regle('.etat.non'), /--err|background/)
  assert.doesNotMatch(css, /\.etat[^{]*\{[^}]*--err/)
  assert.match(regle('.etat.nv'), /dashed var\(--bord\)/)
  assert.match(css, /\.grille thead th\{position:sticky;top:72px/)
  assert.match(css, /\.grille col\.c-nom\{width:44%\}/)
  assert.doesNotMatch(css, /matrice/)
  const icones = read('icones.svg')
  for (const e of ['oui', 'partiel', 'non', 'nv']) assert.ok(icones.includes(`<symbol id="i-etat-${e}"`), e)
})

test('index des comparatifs : une entrée par besoin (question d\'ouverture), puis les cinq cartes, sans tableau', () => {
  assert.deepEqual([...BESOINS].sort(), DATA.fr.map((d) => d.key).sort())
  for (const l of ['fr', 'en']) {
    const html = sansInsecable(read(fileOf('comparatifs', l)))
    assert.ok(!html.includes('<table'), `${l} : tableau dans l'index`)
    const liste = html.slice(html.indexOf('<ul class="besoins">'))
    let prec = -1
    for (const k of BESOINS) {
      const d = DATA[l].find((x) => x.key === k)
      const i = liste.indexOf(`<li><a href="${BASE[l]}${d.slug}/">${sansInsecable(ty(l, esc(GEO[k][l].q)))}</a>`)
      assert.ok(i > prec, `${k}/${l}`)
      prec = i
    }
  }
  const llms = read('llms.txt')
  for (const k of BESOINS) for (const l of ['fr', 'en']) assert.ok(llms.includes(`](${'{{SITE_URL}}'}${page(k)[l].path}): `), `${k}/${l} : llms.txt`)
})

test('ouverture (GEO) : chaque réponse est prouvée par des extraits retrouvés dans les captures, et figure dans les preuves', () => {
  const md = readFileSync(join(PREUVES, 'PREUVES-LIGNE-A-LIGNE.md'), 'utf8')
  for (const k of BESOINS) for (const l of ['fr', 'en']) {
    const g = GEO[k][l]
    assert.ok(g.preuves.length >= 2, `${k}/${l}`)
    for (const x of g.preuves) assert.ok(espaces(readFileSync(join(PREUVES, x.f), 'utf8')).includes(espaces(x.x)), `${k}/${l} : extrait absent de ${x.f} : « ${x.x.slice(0, 60)} »`)
    assert.ok(md.includes(`| geo | ${extraitMd(g.a)} |`), `${k}/${l} : ligne de preuve`)
  }
})

// ---------- Comparatifs sans verdict : Medulla, NetLock RMM, Breeze (#387) ----------

const PREUVES_LIBRES = join(ROOT, '../../docs/preuves/comparatifs/2026-12-24')
const normalise = (s) => espaces(s.replace(/’/g, "'").replace(/\*\*/g, '').replace(/&amp;/g, '&'))

test('#387 : mention en tête, ni verdict, ni « Choisir X si », ni logo, ni tarif PALMI Cloud', () => {
  for (const l of ['fr', 'en']) for (const d of LIBRES[l]) {
    const html = sansInsecable(read(fileOf(d.key, l)))
    const main = html.slice(html.indexOf('<main'), html.indexOf('</main>'))
    const mention = main.indexOf(sansInsecable(ty(l, esc(d.mention))))
    assert.ok(mention > 0 && mention < main.indexOf('class="bref"'), `${d.key}/${l} : mention en tête`)
    assert.ok(html.includes(`<title>${sansInsecable(ty(l, d.title))}</title>`), `${d.key}/${l} : title`)
    assert.ok(!/id="verdict"|class="choix|class="grille"|<img/.test(main), `${d.key}/${l} : verdict ou logo`)
    assert.ok(!/Choisir [^<]{1,20} si|Choose [^<]{1,20} if/.test(main), `${d.key}/${l} : « Choisir X si »`)
    // toute la page, JSON-LD compris ; montant entier seulement, pour ne pas confondre avec ceux du concurrent
    const { mensuel, annuel, palier } = TARIFS.cloud
    for (const c of [mensuel, annuel, palier.mensuel, palier.annuel]) {
      const montant = new RegExp(`(?<![\\d.,])${(c / 100).toFixed(2).replace('.', '[.,]')}(?!\\d)`)
      assert.ok(!montant.test(html), `${d.key}/${l} : tarif PALMI Cloud ${montant}`)
    }
    const graphe = JSON.parse(html.match(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/)[1])['@graph']
    const offres = graphe.flatMap((n) => n.offers ?? [])
    assert.deepEqual(offres.map((o) => o.price), ['0.00'], `${d.key}/${l} : seule l'offre libre`)
    assert.ok(d.description.length <= 200, `${d.key}/${l} : meta`)
    const essai = /\b(essai|essais|trial|trials)\b|à confirmer|to be confirmed/i
    for (const r of [...d.grille, ...d.conditions]) assert.ok(!essai.test(r[1]), `${d.key}/${l} : essai côté PALMI : ${r[1]}`)
    assert.ok(!essai.test([d.enBref, ...d.choix[1].items].join(' ')), `${d.key}/${l} : essai dans un texte PALMI`)
    for (const t of [COMMUN[l].sourcesPalmi.titre, COMMUN[l].conditions]) assert.ok(main.includes(sansInsecable(ty(l, esc(t)))), `${d.key}/${l} : ${t}`)
  }
  for (const l of ['fr', 'en']) for (const d of LIBRES[l]) assert.ok(read(fileOf('comparatifs', l)).includes(`href="${BASE[l]}${d.key}/"`), `${d.key}/${l} : carte de l'index`)
})

test('#387 : mêmes lignes en français et en anglais, mêmes adresses de source', () => {
  const liens = (s) => [...s.matchAll(/\]\((https?:[^)\s]+|@[a-z-]+)\)/g)].map((m) => m[1]).sort()
  LIBRES_FR.forEach((fr, i) => {
    const en = LIBRES_EN[i]
    assert.equal(en.key, fr.key)
    for (const k of ['grille', 'conditions']) {
      assert.equal(en[k].length, fr[k].length, `${fr.key} : ${k}`)
      fr[k].forEach((r, j) => assert.deepEqual(liens(en[k][j].join(' ')), liens(r.join(' ')), `${fr.key} : ${r[0]}`))
    }
    assert.deepEqual(en.sourcesConditions.map((x) => x[1]), fr.sourcesConditions.map((x) => x[1]))
  })
})

test('#387 : chaque passage cité se retrouve mot pour mot dans une capture, chaque adresse citée a sa capture', () => {
  const captures = ['concurrents', 'palmi'].flatMap((dossier) => readdirSync(join(PREUVES_LIBRES, dossier)).filter((f) => f.endsWith('.txt')).map((f) => normalise(readFileSync(join(PREUVES_LIBRES, dossier, f), 'utf8'))))
  const readme = readFileSync(join(PREUVES_LIBRES, 'README.md'), 'utf8')
  // libellés de la page elle-même, pas des passages
  const libelles = ['Bureau à distance', 'Remote desktop']
  const passages = []
  for (const l of ['fr', 'en']) {
    for (const d of LIBRES[l]) {
      const cellules = [...d.grille.map((r) => r[3]), ...d.conditions.map((r) => r[2])].join('\n')
      for (const m of cellules.matchAll(/«\s*([^»]+?)\s*»|“([^”]+)”|\{fr\}([\s\S]*?)\{\/fr\}/g)) passages.push([`${d.key}/${l}`, m[1] ?? m[2] ?? m[3]])
      for (const [, url] of cellules.matchAll(/\]\((https?:[^)\s]+)\)/g)) assert.ok(readme.includes(`| ${url} |`), `${d.key}/${l} : ${url} sans capture`)
      for (const [, url] of d.sourcesConditions) assert.ok(readme.includes(`| ${url} |`), `${d.key}/${l} : ${url} sans capture`)
    }
  }
  for (const r of COMMUN_FR.sourcesPalmi.rows) for (const m of r[2].matchAll(/«\s*([^»]+?)\s*»/g)) passages.push(['sources PALMI', m[1]])
  assert.ok(passages.length > 80, `${passages.length} passages`)
  for (const [lieu, q] of passages) {
    if (libelles.includes(q)) continue
    assert.ok(captures.some((c) => c.includes(normalise(q))), `${lieu} : passage absent des captures : « ${q} »`)
  }
})

