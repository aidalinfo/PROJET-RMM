// Site multi-pages (issue #178) : pages générées à jour, liens internes sans lien mort, une balise title,
// une meta description, un h1 et une canonique uniques par page, hreflang en paires, sitemap = liste des
// pages, JSON-LD valide, robots.txt et llms.txt, vraie 404, image de production. node:test, sans dépendance.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { ordinaire } from './ordinaire.mjs'
import { existsSync, readFileSync, readdirSync, statSync } from 'node:fs'
import { dirname, join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { SITE_URL, VERSION, contentSecurityPolicy, landingServer, renderPage } from '../serve.mjs'
import { AI_BOTS, generate, indexables, legalPages } from '../site/generer.mjs'
import { MAJ_SITE, fileOf, page, pages } from '../site/pages.mjs'
import { LIENS, TEXTES, lienInstallation } from '../site/textes.mjs'
import { MENTION_MCP, TARIFS, bouton, eur, mensuelCloud, repli } from '../site/tarifs.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const LANGS = ['fr', 'en']
const lireBrut = (file) => readFileSync(join(ROOT, file), 'utf8')
const read = (file) => ordinaire(lireBrut(file))

/** Toutes les pages HTML publiques (hors vendor/, site/, tests/). */
function htmlFiles (dir = ROOT) {
  const out = []
  for (const name of readdirSync(dir)) {
    if (dir === ROOT && ['vendor', 'site', 'tests', 'node_modules'].includes(name)) continue
    if (dir === join(ROOT, 'juridique') && name === 'projet') continue // aperçu isolé du projet juridique (#221) : tests/juridique.test.mjs
    const p = join(dir, name)
    if (statSync(p).isDirectory()) out.push(...htmlFiles(p))
    else if (p.endsWith('.html')) out.push(relative(ROOT, p).split('\\').join('/'))
  }
  return out.sort()
}

/** Fichier servi pour un chemin de l'URL (`/x/` → x/index.html), ou null s'il n'existe pas. */
function served (path) {
  const file = join(ROOT, decodeURIComponent(path))
  if (path.endsWith('/')) return existsSync(join(file, 'index.html')) ? join(file, 'index.html') : null
  return existsSync(file) && statSync(file).isFile() ? file : null
}

/** Chemin absolu (depuis la racine du site) d'une référence lue dans `file`. */
function resolveRef (file, ref) {
  const clean = ref.split('#')[0].split('?')[0]
  if (clean === '') return `/${file}`
  if (clean.startsWith('/')) return clean
  const abs = join('/', dirname(file), clean).split('\\').join('/')
  return clean.endsWith('/') && !abs.endsWith('/') ? `${abs}/` : abs
}

const internal = (ref) => !/^(?:[a-z][a-z0-9+.-]*:|\/\/|\{\{SITE_URL\}\})/i.test(ref)

test('les fichiers engagés sont à jour : relancer `pnpm --filter @rmm/landing pages` après une retouche de site/', () => {
  for (const [file, content] of generate()) {
    assert.ok(existsSync(join(ROOT, file)), `${file} absent : relancer le générateur`)
    assert.equal(lireBrut(file), content, `${file} diffère de ce que produit site/generer.mjs`)
  }
})

test('aucun lien interne mort : chaque href et src mène à un fichier, chaque ancre à un id', () => {
  for (const file of htmlFiles()) {
    const html = read(file)
    const refs = [...html.matchAll(/\b(?:src|href)="([^"]*)"/g)].map((m) => m[1]).filter(internal)
    for (const ref of refs) {
      const path = resolveRef(file, ref)
      const target = served(path)
      assert.ok(target, `${file} : ${ref} ne mène à aucun fichier`)
      const hash = ref.split('#')[1]
      // ancre : un id de la page visée (les symboles d'un sprite comptent : `/icones.svg#i-menu`)
      if (hash) assert.ok(readFileSync(target, 'utf8').includes(`id="${hash}"`), `${file} : ${ref}, ancre introuvable`)
    }
  }
})

test('chaque page a une balise title, une meta description et un h1, uniques sur le site', () => {
  const seen = { title: new Map(), description: new Map(), h1: new Map() }
  for (const p of indexables()) {
    for (const l of LANGS) {
      const file = fileOf(p.key, l) ?? null
      const html = p.home ? read(l === 'fr' ? 'index.html' : 'en/index.html') : read(file)
      const name = p.home ? `${l}:accueil` : file
      const titles = [...html.matchAll(/<title>([^<]+)<\/title>/g)]
      const descriptions = [...html.matchAll(/<meta name="description" content="([^"]+)">/g)]
      const h1 = [...html.matchAll(/<h1>([\s\S]*?)<\/h1>/g)]
      assert.equal(titles.length, 1, `${name} : ${titles.length} title`)
      assert.equal(descriptions.length, 1, `${name} : ${descriptions.length} meta description`)
      assert.equal(h1.length, 1, `${name} : ${h1.length} h1`)
      // comparatifs (#212) : meta validées par la relecture juridique, jusqu'à 200 caractères
      assert.ok(descriptions[0][1].length <= (p.parent === 'comparatifs' ? 200 : 170), `${name} : meta description de ${descriptions[0][1].length} caractères`)
      for (const [kind, value] of [['title', titles[0][1]], ['description', descriptions[0][1]], ['h1', h1[0][1]]]) {
        assert.ok(!seen[kind].has(value), `${name} : ${kind} déjà utilisé par ${seen[kind].get(value)}`)
        seen[kind].set(value, name)
      }
    }
  }
})

/** Liens canonique et alternatifs d'une page, rendue pour `site`. */
function links (html) {
  return [...html.matchAll(/<link rel="(canonical|alternate)"(?: hreflang="([^"]+)")? href="([^"]+)">/g)].map((m) => [m[1], m[2] ?? '', m[3]])
}

for (const site of [SITE_URL, 'https://preprod.example.org']) {
  test(`canonique, hreflang en paires et og:url de chaque page, adresse ${site}`, () => {
    const canon = new Set()
    for (const p of indexables()) {
      for (const l of LANGS) {
        const raw = p.home ? read(l === 'fr' ? 'index.html' : 'en/index.html') : read(fileOf(p.key, l))
        const html = renderPage(raw, site)
        assert.ok(!html.includes('{{SITE_URL}}'))
        assert.match(html, new RegExp(`^<!doctype html>\\n<html lang="${l}">`), `${p.key}/${l} : html lang`)
        const want = [
          ['canonical', '', `${site}${p[l].path}`],
          ['alternate', 'fr', `${site}${p.fr.path}`],
          ['alternate', 'en', `${site}${p.en.path}`],
          ['alternate', 'x-default', `${site}${p.fr.path}`]
        ]
        assert.deepEqual(links(html), want, `${p.key}/${l} : canonique et hreflang`)
        assert.ok(!canon.has(want[0][2]), `${p.key}/${l} : canonique en double`)
        canon.add(want[0][2])
        assert.ok(html.includes(`<meta property="og:url" content="${site}${p[l].path}">`), `${p.key}/${l} : og:url`)
        assert.ok(html.includes(`<meta property="og:image" content="${site}/partage/palmi-${l}.png">`), `${p.key}/${l} : og:image`)
        // le sélecteur de langue mène à la page jumelle
        const other = l === 'fr' ? 'en' : 'fr'
        assert.ok(html.includes(`<a class="lang" href="${p[other].path}" hreflang="${other}" lang="${other}"`), `${p.key}/${l} : sélecteur de langue`)
      }
    }
  })
}

test('les pages 404 ne sont ni indexées ni canoniques, et mènent aux rubriques', () => {
  for (const file of ['404.html', 'en/404.html']) {
    const html = read(file)
    assert.match(html, /<meta name="robots" content="noindex">/)
    assert.ok(!/rel="canonical"|hreflang="x-default"/.test(html), `${file} : canonique ou hreflang`)
    for (const k of ['fonctionnalites', 'msp', 'securite', 'hebergement', 'faq']) {
      assert.ok(html.includes(`href="${page(k)[file.startsWith('en/') ? 'en' : 'fr'].path}"`), `${file} : lien vers ${k}`)
    }
  }
})

test('sitemap.xml : exactement les pages indexables (deux langues) et les pages juridiques en vigueur', () => {
  const xml = renderPage(read('sitemap.xml'), SITE_URL)
  assert.match(xml, /^<\?xml version="1.0" encoding="UTF-8"\?>/)
  const locs = [...xml.matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1].slice(SITE_URL.length))
  const want = [...indexables().flatMap((p) => LANGS.map((l) => p[l].path)), ...legalPages()]
  assert.deepEqual([...locs].sort(), [...want].sort())
  assert.equal(new Set(locs).size, locs.length, 'adresse en double')
  for (const path of locs) assert.ok(served(path), `${path} : aucun fichier`)
  // chaque page bilingue porte ses trois alternatives
  assert.equal([...xml.matchAll(/<xhtml:link rel="alternate" hreflang="(?:fr|en|x-default)"/g)].length, indexables().length * LANGS.length * 3)
  // pages exclues : la 404, les projets juridiques non indexés
  assert.ok(!/404/.test(locs.join(' ')))
  for (const f of readdirSync(join(ROOT, 'juridique')).filter((x) => x.endsWith('.html'))) {
    const draft = /noindex/.test(read(`juridique/${f}`))
    assert.equal(locs.includes(`/juridique/${f}`), !draft, `juridique/${f}`)
  }
})

/** Graphe JSON-LD d'une page (un seul bloc attendu, JSON valide). */
function graph (html, name) {
  const blocks = [...html.matchAll(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/g)]
  assert.equal(blocks.length, 1, `${name} : ${blocks.length} bloc(s) JSON-LD`)
  const data = JSON.parse(renderPage(blocks[0][1], SITE_URL))
  assert.equal(data['@context'], 'https://schema.org')
  return data['@graph']
}

test('JSON-LD valide : éditeur, site, logiciel sur chaque page ; fil d’Ariane des pages intérieures ; FAQPage', () => {
  for (const p of indexables()) {
    for (const l of LANGS) {
      const name = `${p.key}/${l}`
      const html = p.home ? read(l === 'fr' ? 'index.html' : 'en/index.html') : read(fileOf(p.key, l))
      const nodes = graph(html, name)
      const byType = (t) => nodes.filter((n) => [].concat(n['@type']).includes(t))
      assert.equal(byType('Organization').length, 1, `${name} : Organization`)
      assert.equal(byType('WebSite').length, 1, `${name} : WebSite`)
      const app = byType('SoftwareApplication')[0]
      assert.ok(app, `${name} : SoftwareApplication`)
      assert.equal(app.license, 'https://www.gnu.org/licenses/agpl-3.0.html')
      assert.equal(app.operatingSystem, 'Windows, Linux, macOS, Android')
      // aucun prix ni note inventés : seule offre, l'auto-hébergement gratuit (#201) ; la version vient de package.json
      assert.ok(!('aggregateRating' in app) && !('review' in app), `${name} : note`)
      // offres = tarifs.mjs : libre à 0, cloud au prix mensuel par appareil, en euros hors taxes
      // comparatifs sans tarif PALMI Cloud (#387) : leur JSON-LD ne porte que l'offre libre
      if (p[l].sansPrix) {
        assert.deepEqual(app.offers.map((o) => [o.price, o.priceCurrency, o.url]), [[(TARIFS.libre / 100).toFixed(2), 'EUR', `${SITE_URL}${page('tarifs')[l].path}`]], `${name} : offres`)
        assert.equal(app.offers[0].availability, 'https://schema.org/InStock')
      } else {
        assert.equal(app.offers.length, 2, `${name} : offres`)
        assert.deepEqual(app.offers.map((o) => [o.price, o.priceCurrency, o.url]), [
          [(TARIFS.libre / 100).toFixed(2), 'EUR', `${SITE_URL}${page('tarifs')[l].path}`],
          [(TARIFS.cloud.mensuel / 100).toFixed(2), 'EUR', `${SITE_URL}${page('tarifs')[l].path}`]
        ], `${name} : offres`)
        assert.equal(app.offers[1].priceSpecification.valueAddedTaxIncluded, false, `${name} : prix HT`)
        // SaaS pas encore ouvert : l'offre cloud n'est pas disponible aujourd'hui ; le libre l'est
        assert.equal(app.offers[0].availability, 'https://schema.org/InStock')
        assert.equal(app.offers[1].availability, TARIFS.saasOuvert ? 'https://schema.org/InStock' : undefined, `${name} : SaaS disponible`)
        assert.equal(app.offers[1].priceSpecification.price, app.offers[1].price)
      }
      assert.equal(app.softwareVersion, VERSION, `${name} : softwareVersion`)
      assert.match(VERSION, /^\d+\.\d+\.\d+$/)
      const org = byType('Organization')[0]
      assert.equal(org.url, LIENS.editeur)
      assert.deepEqual(org.sameAs, [LIENS.editeurGithub, LIENS.code])
      const web = byType('WebPage')[0]
      assert.equal(web.url, `${SITE_URL}${p[l].path}`, `${name} : WebPage.url`)
      assert.equal(web.inLanguage, l)
      if (p.parent) {
        const items = web.breadcrumb.itemListElement
        assert.equal(web.breadcrumb['@type'], 'BreadcrumbList')
        assert.equal(items[0].item, `${SITE_URL}${page('accueil')[l].path}`)
        assert.equal(items.at(-1).item, `${SITE_URL}${p[l].path}`)
        items.forEach((it, i) => assert.equal(it.position, i + 1))
        // fil d'Ariane visible identique
        const visible = [...html.match(/<nav class="crumbs"[\s\S]*?<\/nav>/)[0].matchAll(/<li>(?:<a [^>]*>|<span [^>]*>)([^<]+)</g)].map((m) => m[1])
        assert.deepEqual(visible, items.map((it) => it.name), `${name} : fil d’Ariane`)
      } else {
        assert.ok(!web.breadcrumb, `${name} : fil d’Ariane sur l’accueil`)
      }
      if (p[l].faq) {
        assert.deepEqual([].concat(web['@type']).sort(), ['FAQPage', 'WebPage'])
        const questions = p[l].faq.flatMap((g) => g.questions)
        // comparatifs : la question d'ouverture visible en tête de page ouvre la FAQPage (#267)
        assert.equal(web.mainEntity.length, questions.length + (p[l].geo ? 1 : 0))
        assert.equal([...html.matchAll(/<details>/g)].length, questions.length, `${name} : questions visibles`)
        for (const q of web.mainEntity) assert.ok(q.acceptedAnswer.text.length > 20 && !/</.test(q.acceptedAnswer.text))
      }
    }
  }
})

test('FAQ : « PALMI est-il un RMM ? » et « Comment installer PALMI ? » en FR/EN, dans le HTML et le JSON-LD (#232)', () => {
  const attendues = { fr: ['PALMI est-il un RMM ?', 'Comment installer PALMI ?'], en: ['Is PALMI an RMM?', 'How do you install PALMI?'] }
  for (const l of LANGS) {
    const questions = page('faq')[l].faq.flatMap((g) => g.questions)
    const html = read(fileOf('faq', l))
    const ld = JSON.parse(html.match(/<script type="application\/ld\+json">([\s\S]*?)<\/script>/)[1])['@graph']
    const web = ld.find((n) => [].concat(n['@type']).includes('FAQPage'))
    for (const q of attendues[l]) {
      const entry = questions.find((x) => x.q === q)
      assert.ok(entry, `${l} : ${q}`)
      assert.ok(html.includes(`>${q}<`), `${l} : « ${q} » absente du HTML`)
      assert.ok(web.mainEntity.some((m) => m.name === q), `${l} : « ${q} » absente du JSON-LD`)
    }
    // adresses internes dérivées des helpers, jamais une adresse absolue en dur
    const install = questions.find((x) => x.q === attendues[l][1]).a
    assert.ok(install.includes(l === 'fr' ? LIENS.installation : LIENS.installationEn))
    assert.ok(!/https?:\/\/(?!github\.com)/.test(install))
  }
})

test('chaque page intérieure a un fil d’Ariane, le menu principal et le pied complet', () => {
  const pageFiles = pages().filter((p) => !p.home && !p.noindex)
  for (const p of pages()) {
    for (const l of LANGS) {
      const html = p.home ? read(l === 'fr' ? 'index.html' : 'en/index.html') : read(fileOf(p.key, l))
      const name = `${p.key}/${l}`
      const foot = html.match(/<footer id="contact">[\s\S]*?<\/footer>/)?.[0]
      assert.ok(foot, `${name} : pied`)
      for (const q of pageFiles.filter((x) => x.key !== 'plan' && x.parent !== 'comparatifs' && (!x.doc || x.key === 'doc'))) assert.ok(foot.includes(`href="${q[l].path}"`), `${name} : ${q.key} absent du pied`)
      assert.ok(foot.includes(`href="${page('plan')[l].path}"`), `${name} : plan du site absent du pied`)
      for (const slug of ['mentions-legales', 'confidentialite', 'cgu', 'cgv', 'annexe-rgpd', 'conditions']) {
        assert.ok(foot.includes(`href="/juridique/${slug}.html"`), `${name} : ${slug} absent du pied`)
      }
      const nav = html.match(/<header class="nav on-dark(?: solid)?" id="nav">[\s\S]*?<\/header>/)?.[0]
      for (const k of LIENS.menu) assert.ok(nav.includes(`href="${page(k)[l].path}"`), `${name} : ${k} absent du menu`)
      if (p.parent) assert.match(html, /<nav class="crumbs" aria-label="[^"]+"><ol>/, `${name} : fil d’Ariane`)
    }
  }
})

test('maillage : chaque page fonction finit par trois « Autres fonctions », mène à MSP ou Sécurité, et à un appel à l’action', () => {
  const features = pages().filter((p) => p.parent === 'fonctionnalites')
  assert.ok(features.length >= 10, `${features.length} pages fonction`)
  for (const p of features) {
    assert.equal(p.voisines.length, 3, `${p.key} : ${p.voisines.length} voisines`)
    assert.ok(p.voir.some((k) => ['msp', 'securite'].includes(k)), `${p.key} : ni MSP ni Sécurité`)
    for (const l of LANGS) {
      const html = read(fileOf(p.key, l))
      for (const k of p.voisines) assert.ok(html.includes(`<div class="card lien"><svg class="ic" aria-hidden="true"><use href="/icones.svg#${page(k).icon}"/></svg><b><a href="${page(k)[l].path}">`), `${p.key}/${l} : carte vers ${k}`)
      const voir = html.match(/<p class="voir">[\s\S]*?<\/p>/)?.[0] ?? ''
      for (const k of p.voir) assert.ok(voir.includes(`href="${page(k)[l].path}"`), `${p.key}/${l} : lien vers ${k}`)
      assert.match(html, /<section class="final">[\s\S]*class="btn btn-p"/, `${p.key}/${l} : appel final`)
      // chaque page fonction est listée par le hub
      assert.ok(read(fileOf('fonctionnalites', l)).includes(`href="${p[l].path}"`), `${p.key}/${l} : absente du hub`)
    }
  }
})

test('réponse directe « En bref » sous l’en-tête de chaque page : 3 phrases et 60 mots au plus, en clair', () => {
  // les comparatifs (#212) portent un « En bref » validé par la relecture juridique, plus long : voir comparatifs.test.mjs
  for (const p of indexables().filter((x) => !x.home && x.parent !== 'comparatifs')) {
    for (const l of LANGS) {
      const lede = p[l].lede.replace(/<[^>]+>/g, '')
      const sentences = lede.split(/[.!?](?:\s|$)/).filter((s) => s.trim())
      assert.ok(sentences.length >= 1 && sentences.length <= 3, `${p.key}/${l} : ${sentences.length} phrases`)
      assert.ok(lede.split(/\s+/).length <= 60, `${p.key}/${l} : plus de 60 mots`)
      assert.ok(lede.length >= 80, `${p.key}/${l} : réponse trop courte`)
      const html = read(fileOf(p.key, l))
      // « Mis à jour le » (#270) peut clore le bloc : tests/geo.test.mjs le vérifie
      const bloc = html.match(/<div class="bref">([\s\S]*?)<\/div>/)?.[1].replace(/<p class="maj">[\s\S]*?<\/p>$/, '')
      assert.equal(bloc, `<span class="kick">${TEXTES[l].enBref}</span><p class="lede">${p[l].lede}</p>`, `${p.key}/${l} : bloc « En bref »`)
      assert.ok(html.indexOf('class="bref"') > html.indexOf('</h1>'), `${p.key}/${l} : « En bref » sous le h1`)
    }
  }
})

test('les pages anglaises sont traduites : aucun mot français courant dans le texte visible', () => {
  for (const p of pages().filter((x) => !x.home)) {
    const html = read(fileOf(p.key, 'en'))
    const visible = html.replace(/<head>[\s\S]*?<\/head>|<script[\s\S]*?<\/script>|<svg[\s\S]*?<\/svg>|<!--[\s\S]*?-->/g, ' ')
      .replace(/<[^>]*\blang="fr"[^>]*>[^<]*<\/a>/g, ' ')
      .replace(/<q lang="fr">[^<]*<\/q>/g, ' ') // citation d'une source française (détails des comparatifs)
    const attrs = [...visible.matchAll(/\b(?:alt|aria-label)="([^"]*)"/g)].map((m) => m[1]).join(' ')
    const text = `${visible.replace(/<[^>]+>/g, ' ')} ${attrs}`
    for (const word of ['le', 'la', 'les', 'des', 'du', 'une', 'et', 'est', 'pour', 'avec', 'appareils', 'organisation', 'Fonctions', 'Hébergement']) {
      assert.ok(!new RegExp(`(?:^|[\\s,.:;(])${word}(?=[\\s,.:;)])`).test(text), `${p.key}/en : mot français « ${word} »`)
    }
  }
})

test('robots.txt admet tout le site, les robots d’IA nommés, et indique le sitemap', () => {
  const txt = renderPage(read('robots.txt'), SITE_URL)
  assert.ok(!/^Disallow: \/\s*$/m.test(txt), 'Disallow: / interdit')
  for (const bot of ['GPTBot', 'ClaudeBot', 'PerplexityBot', 'Google-Extended']) assert.ok(AI_BOTS.includes(bot) && txt.includes(`User-agent: ${bot}\n`), bot)
  assert.ok(txt.includes(`Sitemap: ${SITE_URL}/sitemap.xml\n`))
})

test('llms.txt (format llmstxt.org) mène à chaque page indexable ; llms-full.txt reprend leur texte', () => {
  const txt = renderPage(read('llms.txt'), SITE_URL)
  assert.match(txt, /^# PALMI\n\n> \S/)
  for (const p of indexables()) for (const l of LANGS) assert.ok(txt.includes(`](${SITE_URL}${p[l].path})`), `${p.key}/${l} absente de llms.txt`)
  const full = renderPage(read('llms-full.txt'), SITE_URL)
  for (const p of indexables().filter((x) => !x.home && x.key !== 'plan')) {
    for (const l of LANGS) assert.ok(full.includes(`URL: ${SITE_URL}${p[l].path}\n`), `${p.key}/${l} absente de llms-full.txt`)
  }
  assert.ok(!/<[a-z]/i.test(full.replace(/<[^>]*@[^>]*>/g, '')), 'balise HTML restée dans llms-full.txt')
  // #201 : définition, faits clés et page Tarifs ; réponses de la FAQ sans mot de lien orphelin
  assert.match(txt, /\nPALMI est un RMM open source : /)
  assert.match(txt, /\n## Faits clés\n\n- Licence : AGPL-3\.0/)
  assert.ok(txt.includes('Ce que PALMI ne fait pas : ni supervision ni alertes'))
  for (const q of page('faq').fr.faq.flatMap((g) => g.questions)) {
    const answer = full.split(`### ${q.q}\n\n`)[1]?.split('\n')[0] ?? ''
    assert.ok(answer && !/\. (?:Hébergement|Sécurité|Code ouvert|L’agent|Bureau à distance|Journal d’audit|Prestataires et MSP|Agents IA|Toutes les fonctionnalités)\.$/.test(answer), `réponse « ${q.q} » : lien orphelin`)
  }
})

test('sitemap.xml : une date de modification par adresse, celle du manifeste (#201)', () => {
  const xml = read('sitemap.xml')
  for (const p of indexables()) {
    for (const l of LANGS) {
      const entry = xml.split(`<loc>{{SITE_URL}}${p[l].path}</loc>`)[1]?.split('</url>')[0] ?? ''
      assert.ok(entry.includes(`<lastmod>${p.maj ?? MAJ_SITE}</lastmod>`), `${p.key}/${l} : lastmod`)
      assert.match(p.maj ?? MAJ_SITE, /^\d{4}-\d{2}-\d{2}$/)
    }
  }
})

test('tarifs : une seule source, exemples justes, boutons configurables (#201)', () => {
  // exemples écrits dans l'issue #328 (mensuel / annuel), jamais recalculés ici
  assert.deepEqual(TARIFS.exemples.map((n) => eur(mensuelCloud(n), 'fr')), ['11,45\u00a0€', '57,25\u00a0€', '229\u00a0€', '467,50\u00a0€'])
  assert.deepEqual(TARIFS.exemples.map((n) => eur(mensuelCloud(n, true), 'fr')), ['10,45\u00a0€', '52,25\u00a0€', '209\u00a0€', '426,50\u00a0€'])
  // tranche progressive : 101e appareil au prix de la tranche
  assert.equal(mensuelCloud(101), 100 * 229 + 159)
  assert.throws(() => mensuelCloud(501), /devis/)
  assert.equal(eur(TARIFS.cloud.mensuel, 'en'), '€2.29')
  // aucun montant écrit ailleurs que dans tarifs.mjs, sauf le texte validé des comparatifs (prix des concurrents ; ceux de PALMI sont comparés à tarifs.mjs par comparatifs.test.mjs) et juridique.mjs (capital social des mentions légales, pas un prix)
  for (const f of readdirSync(join(ROOT, 'site')).filter((x) => x.endsWith('.mjs') && x !== 'tarifs.mjs' && !['vs-fr.mjs', 'vs-en.mjs', 'vs-libres-fr.mjs', 'vs-libres-en.mjs', 'juridique.mjs'].includes(x))) {
    assert.ok(!/\d\s*€|€\s*\d|\bEUR\b/.test(read(`site/${f}`)), `site/${f} écrit un prix`)
  }
  for (const l of LANGS) {
    const html = read(fileOf('tarifs', l))
    for (const n of TARIFS.exemples) assert.ok(html.includes(`<td>${eur(mensuelCloud(n), l)}</td><td>${eur(mensuelCloud(n, true), l)}</td>`), `tarifs/${l} : exemple ${n}`)
    assert.ok(html.includes(eur(TARIFS.support[1].prix, l)), `tarifs/${l} : grille`)
    // boutons : vers les sections des formulaires (#205), jamais de script tiers
    assert.ok(html.includes(`href="${bouton('listeAttente', l)}"`), `tarifs/${l} : bouton liste d’attente`)
    assert.ok(html.includes(`href="${lienInstallation(l)}"`), `tarifs/${l} : installer chez soi`)
    assert.ok(!/<script\b[^>]*\bsrc="https?:/.test(html))
  }
  assert.match(repli('listeAttente', 'fr'), new RegExp(`^mailto:${LIENS.courriel}\\?subject=`))
  const essai = TARIFS.boutons.listeAttente.formulaire
  try {
    TARIFS.boutons.listeAttente.formulaire = null
    assert.equal(bouton('listeAttente', 'fr'), repli('listeAttente', 'fr'))
    TARIFS.boutons.listeAttente.formulaire = 'javascript:alert(1)'
    assert.throws(() => bouton('listeAttente', 'fr'), /id de section/)
    TARIFS.boutons.listeAttente.formulaire = 'https://formulaires.example.org/attente'
    assert.throws(() => bouton('listeAttente', 'fr'), /id de section/)
  } finally {
    TARIFS.boutons.listeAttente.formulaire = essai
  }
})

test('support du libre : les deux niveaux, leur contenu exact et les limites, depuis tarifs.mjs (#325)', () => {
  assert.deepEqual(TARIFS.support.map((n) => n.prix), [7900, 15900])
  const attendu = {
    fr: {
      cartes: [
        ['Essentiel : 79 € HT par mois et par instance', 'Contact : E-mail', 'Première réponse visée : 2 jours ouvrés', 'Temps inclus : 1 h par mois', 'Mises à jour : Questions et diagnostic'],
        ['Pro : 159 € HT par mois et par instance', 'Contact : E-mail et visio', 'Première réponse visée : 1 jour ouvré', 'Temps inclus : 2 h par mois', 'Mises à jour : Questions et diagnostic, et une mise à jour accompagnée par trimestre (1 h maximum, prise sur le temps inclus)']
      ],
      devis: 'Pour le support de PALMI auto-hébergé ou une prestation ponctuelle, contactez-nous pour obtenir un devis, sans souscription en ligne. L’annexe « Support PALMI » jointe au devis de support précise les services inclus et leurs conditions.',
      autour: ['Le logiciel reste gratuit et complet sans support.', 'Au-delà du temps inclus : sur devis. Les délais sont des objectifs, pas des garanties.', 'Support du lundi au vendredi, de 9 h à 18 h (heure de Paris), hors jours fériés. Le temps non utilisé ne se reporte pas. Astreinte, développement et administration du serveur ou des appareils non compris. Contrat mensuel, résiliable avant chaque échéance.']
    },
    en: {
      cartes: [
        ['Essential: €79 per month per instance, excluding VAT', 'Contact: Email', 'Target first response: 2 business days', 'Included time: 1 h per month', 'Updates: Questions and diagnosis'],
        ['Pro: €159 per month per instance, excluding VAT', 'Contact: Email and video call', 'Target first response: 1 business day', 'Included time: 2 h per month', 'Updates: Questions and diagnosis, and one assisted update per quarter (1 h maximum, taken from the included time)']
      ],
      devis: 'For self-hosted PALMI support or a one-off service, contact us for a quote. Online sign-up is unavailable. The “Support PALMI” annex attached to your support quote sets out what’s included and the terms that apply.',
      autour: ['The software stays free and complete without support.', 'Beyond the included time: on quotation. Response times are targets, not guarantees.', 'Support Monday to Friday, 9 am to 6 pm (Paris time), excluding public holidays. Unused time does not carry over. On-call duty, development and administration of the server or devices are not included. Monthly contract, cancellable before each renewal date.']
    }
  }
  // texte nu : <strong> retiré sans ajouter d'espace, pour voir celle qui précède les deux-points (FR seulement)
  const nu = (html) => html.replace(/<\/?strong>/g, '').replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim()
  for (const l of LANGS) {
    const html = read(fileOf('tarifs', l))
    const section = html.match(/<section class="s[^"]*" id="support">([\s\S]*?)<\/section>/)?.[1]
    assert.ok(section, `tarifs/${l} : section support`)
    const cartes = [...section.matchAll(/<div class="choix palmi">([\s\S]*?)<\/div>/g)].map((m) => [...m[1].matchAll(/<(?:h3|li)>([\s\S]*?)<\/(?:h3|li)>/g)].map((x) => nu(x[1])))
    assert.deepEqual(cartes, attendu[l].cartes, `tarifs/${l} : contenu des niveaux`)
    for (const phrase of attendu[l].autour) assert.ok(nu(section).includes(phrase), `tarifs/${l} : ${phrase}`)
    assert.ok(html.includes('href="#support"'), `tarifs/${l} : renvoi depuis le tableau des offres`)
    // support et prestation : texte transmis, sans renvoi aux CGV (elles ne régissent que le SaaS) ni lien
    // vers l'annexe, qui n'est pas publiée
    const contact = html.match(/<section class="s[^"]*" id="nous-contacter">([\s\S]*?)<\/section>/)?.[1]
    const phrase = contact?.match(/<div class="prose">\s*<p>([\s\S]*?)<\/p>/)?.[1]
    assert.equal(nu(phrase ?? ''), attendu[l].devis, `tarifs/${l} : phrase du devis`)
    assert.ok(!/<a\b/.test(phrase) && !section.includes('cgv'), `tarifs/${l} : lien dans le texte du support`)
  }
})

test('boutons liste d’attente et contact : formulaires Brevo de la page Tarifs, courriel en repli (#205)', () => {
  for (const l of LANGS) {
    assert.equal(TARIFS.boutons.page[l], page('tarifs')[l].path, `${l} : page des formulaires`)
    const html = read(fileOf('tarifs', l))
    for (const [cle, form] of [['listeAttente', 'waitlist'], ['contact', 'contact']]) {
      const id = TARIFS.boutons[cle].formulaire
      assert.equal(bouton(cle, l), `${page('tarifs')[l].path}#${id}`, `${l} : ${cle}`)
      // la section visée porte le formulaire, suivi du courriel de repli (sans script ni console, il reste)
      const section = html.match(new RegExp(`<section class="s[^"]*" id="${id}">([\\s\\S]*?)</section>`))?.[1]
      assert.ok(section, `tarifs/${l} : section ${id}`)
      assert.equal(section.match(/<form\b/g)?.length, 1, `tarifs/${l} : un formulaire dans ${id}`)
      assert.ok(section.includes(`data-lead="${form}"`), `tarifs/${l} : formulaire ${form}`)
      assert.ok(section.includes(`<a href="${repli(cle, l).replace(/&/g, '&amp;')}">${LIENS.courriel}</a>`), `tarifs/${l} : repli ${cle}`)
      assert.ok(section.indexOf('</form>') < section.indexOf('class="lead-repli"'), `tarifs/${l} : repli sous le formulaire`)
    }
    // la console refuse un contact sans message : le champ est obligatoire dans la page
    assert.match(html, /<textarea id="lead-contact-message" name="message" required rows="5" maxlength="2000"><\/textarea>/)
    // aucun formulaire dans un paragraphe (le navigateur le fermerait) ; ids uniques
    assert.ok(!/<p\b[^>]*>(?:(?!<\/p>)[\s\S])*<form\b/.test(html), `tarifs/${l} : formulaire dans un paragraphe`)
    const ids = [...html.matchAll(/\sid="([^"]+)"/g)].map((m) => m[1])
    assert.equal(new Set(ids).size, ids.length, `tarifs/${l} : id en double`)
  }
  // plus aucun bouton de l'offre hébergée vers un courriel : accueil, Hébergement, Tarifs
  for (const l of LANGS) {
    for (const file of [l === 'fr' ? 'index.html' : 'en/index.html', fileOf('hebergement', l), fileOf('tarifs', l)]) {
      assert.ok(!/<a class="btn[^"]*" href="mailto:/.test(read(file)), `${file} : bouton vers un courriel`)
    }
  }
})

test('aucun ancien prix PALMI, prix fondateur ni « mois offerts » dans les pages ni llms*.txt (#328)', () => {
  // la devise est collée au nombre : « 1,50 $ » (NinjaOne) et « 150 $ » (Tactical RMM) sont des prix de concurrents et restent
  const anciens = {
    euroApres: /(?<![\d,.])(?<!\d )(1,50|1,25|1,00|0,85|7,50|6,25|37,50|31,25|150|125|300|252,50|1 500|49|99) ?€/,
    euroAvant: /€ ?(1\.50|1\.25|1\.00|0\.85|7\.50|6\.25|37\.50|31\.25|150|125|300|252\.50|1,500|49|99)(?![\d]|[.,]\d)/,
    fondateur: /fondateur|founder|mois offerts|months free/i
  }
  const fichiers = [...htmlFiles().filter((f) => !f.startsWith('juridique/')), 'llms.txt', 'llms-full.txt']
  for (const f of fichiers) {
    const texte = read(f)
    for (const [nom, re] of Object.entries(anciens)) assert.equal(texte.match(re)?.[0], undefined, `${f} : ${nom}`)
  }
  // témoins : les prix des concurrents sont toujours là
  assert.ok(read(fileOf('palmi-vs-ninjaone', 'fr')).includes('1,50 $'), 'prix NinjaOne')
  assert.ok(read(fileOf('palmi-vs-tactical-rmm', 'fr')).includes('150 $'), 'prix Tactical RMM')
})

test('SaaS pas encore ouvert : aucun essai promis comme disponible (#201)', () => {
  assert.equal(TARIFS.saasOuvert, false)
  // offre hébergée : liste d'attente (principal) et contact, depuis tarifs.mjs, sur l'accueil et la page Hébergement
  for (const l of LANGS) {
    for (const html of [read(l === 'fr' ? 'index.html' : 'en/index.html'), read(fileOf('hebergement', l))]) {
      assert.ok(html.includes(`<a class="btn btn-p" href="${bouton('listeAttente', l)}">${TARIFS.boutons.libelles.listeAttente[l]}</a>`), `${l} : liste d’attente`)
      assert.ok(html.includes(`href="${bouton('contact', l)}">${TARIFS.boutons.libelles.contact[l]}</a>`), `${l} : contact`)
    }
  }
  for (const f of [...htmlFiles(), 'llms.txt', 'llms-full.txt']) {
    if (/^(?:comparatifs|en\/compare)\/palmi-vs-(?:medulla|netlock-rmm|breeze)\//.test(f)) continue // #387 : essai du concurrent ; côté PALMI, voir comparatifs.test.mjs
    // comparatifs (#212) : l'essai d'un concurrent reste cité dans son tableau (lignes de source de llms-full.txt comprises) ;
    // l'absence d'essai dans les cellules et phrases PALMI est vérifiée par comparatifs.test.mjs
    if (/^(?:comparatifs|en\/compare)\//.test(f)) continue
    // #387 : les pages Medulla et consorts citent l'essai du concurrent hors d'une ligne de source ; dans llms-full.txt, leur section entière est donc écartée
    const text = f === 'llms-full.txt' ? read(f).split(/^(?=URL: )/m).filter((s) => !/^URL: \S+\/(comparatifs|compare)\/palmi-vs-(medulla|netlock-rmm|breeze)\//.test(s)).join('').split('\n').filter((l) => !/ : https?:\/\//.test(l)).join('\n') : read(f)
    assert.ok(!/Démarrer l’essai|Démarrer l'essai|Start the trial|essai gratuit de|after a free \d+-day trial|après un essai/i.test(text), `${f} : essai promis`)
  }
})

test('aucun essai gratuit de 14 jours dans les pages publiques ni dans llms*.txt (#228)', () => {
  for (const f of [...htmlFiles(), 'llms.txt', 'llms-full.txt']) {
    // comparatifs (#212) : l'essai d'un concurrent reste cité ; l'absence d'essai côté PALMI est vérifiée par comparatifs.test.mjs
    if (/^(?:comparatifs|en\/compare)\//.test(f) || f === 'llms-full.txt') continue
    assert.ok(!/14 jours|14 days|14-day|essai gratuit|free trial/i.test(read(f)), `${f} : essai de 14 jours`)
  }
})

test('« Pas un RMM complet » a disparu du site (#201)', () => {
  for (const f of [...htmlFiles(), 'llms.txt', 'llms-full.txt', 'site/contenu-fr.mjs', 'site/contenu-en.mjs']) {
    assert.ok(!/RMM complet|full RMM/i.test(read(f)), f)
  }
})

test('le serveur sert les adresses propres, redirige sans barre finale, et renvoie une vraie 404', async (t) => {
  const server = landingServer(ROOT, { site: 'https://preprod.example.org' })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  t.after(() => server.close())
  const base = `http://127.0.0.1:${server.address().port}`
  for (const p of pages().filter((x) => !x.noindex)) {
    for (const l of LANGS) {
      const r = await fetch(base + p[l].path)
      const body = await r.text()
      assert.equal(r.status, 200, p[l].path)
      assert.equal(r.headers.get('content-security-policy'), contentSecurityPolicy(body))
      assert.ok(!body.includes('{{SITE_URL}}'))
    }
  }
  const redirect = await fetch(`${base}/fonctionnalites/scripts`, { redirect: 'manual' })
  await redirect.text()
  assert.equal(redirect.status, 301)
  assert.equal(redirect.headers.get('location'), '/fonctionnalites/scripts/')
  for (const [path, lang] of [['/absent/', 'fr'], ['/fonctionnalites/absente/', 'fr'], ['/en/missing', 'en']]) {
    const r = await fetch(base + path)
    const body = await r.text()
    assert.equal(r.status, 404, path)
    assert.match(r.headers.get('content-type'), /^text\/html/)
    assert.match(body, new RegExp(`<html lang="${lang}">`), path)
    assert.match(body, /<meta name="robots" content="noindex">/)
    assert.equal(r.headers.get('content-security-policy'), contentSecurityPolicy(body))
  }
  for (const [path, type] of [['/sitemap.xml', 'application/xml'], ['/robots.txt', 'text/plain'], ['/llms.txt', 'text/plain'], ['/llms-full.txt', 'text/plain'], ['/site.css', 'text/css'], ['/site.js', 'text/javascript'], ['/icones.svg', 'image/svg+xml']]) {
    const r = await fetch(base + path)
    const body = await r.text()
    assert.equal(r.status, 200, path)
    assert.ok(r.headers.get('content-type').startsWith(type), `${path} : ${r.headers.get('content-type')}`)
    assert.ok(!body.includes('{{SITE_URL}}'), `${path} : jeton non remplacé`)
  }
  assert.ok((await (await fetch(`${base}/sitemap.xml`)).text()).includes('<loc>https://preprod.example.org/msp/</loc>'))
})

test('site.css : jetons de palmi.css seulement, et partie « Commun » identique aux styles de index.html', () => {
  const css = read('site.css')
  const palmi = Object.keys(Object.fromEntries([...read('palmi.css').matchAll(/(--[a-z0-9-]+)\s*:/g)].map((m) => [m[1], 1])))
  for (const token of palmi) assert.ok(!css.includes(`${token}:`), `site.css redéfinit ${token}`)
  for (const [, token] of css.matchAll(/var\((--[a-z0-9-]+)/g)) assert.ok(palmi.includes(token), `site.css : ${token} absent de palmi.css`)
  const home = read('index.html').match(/<style>([\s\S]*?)<\/style>/)[1]
  const common = css.slice(css.indexOf('/* ---------- Commun'), css.indexOf('/* ---------- Pages intérieures'))
  const rules = [...common.replace(/\/\*[\s\S]*?\*\//g, '').matchAll(/[^{}\n]+\{[^{}]*\}/g)].map((m) => m[0].trim())
  assert.ok(rules.length > 40, `${rules.length} règles communes`)
  for (const rule of rules) assert.ok(home.includes(rule), `règle commune absente de index.html : ${rule}`)
  // polices : mêmes fichiers que la page d'accueil
  for (const [, url] of css.matchAll(/url\("(vendor\/[^"]+)"\)/g)) assert.ok(home.includes(`url("${url}")`), url)
})

test("menu de l'accueil : les liens ne passent jamais à la ligne, burger avant que la barre ne déborde", () => {
  // « Open source » se coupait en deux lignes : nowrap sur les liens de la barre, dans site.css et dans les styles en ligne de l'accueil (FR, EN)
  for (const file of ['site.css', 'index.html', 'en/index.html']) {
    const css = read(file)
    assert.match(css, /\.nav ul a\{[^}]*white-space:nowrap[^}]*\}/, `${file} : .nav ul a sans white-space:nowrap`)
    // sans retour à la ligne, huit liens + langue + boutons ne tiennent pas sous 1240px (mesuré : 1231px en FR) : burger de l'accueil jusque-là
    assert.match(css, /@media \(min-width:1001px\) and \(max-width:1240px\)\{[^@]*body:not\(\.inner\) \.nav ul,body:not\(\.inner\) \.nav \.act\{display:none\}/, `${file} : burger de l'accueil absent entre 1001 et 1240px`)
  }
})

test('icones.svg reprend les symboles de index.html ; site.js est le seul script des pages intérieures', () => {
  const home = read('index.html')
  const sprite = read('icones.svg')
  for (const [symbol] of home.matchAll(/<symbol id="i-[^"]+"[\s\S]*?<\/symbol>/g)) assert.ok(sprite.includes(symbol))
  for (const p of pages().filter((x) => !x.home)) {
    for (const l of LANGS) {
      const html = read(fileOf(p.key, l))
      const scripts = [...html.matchAll(/<script\b([^>]*)>/g)].map((m) => m[1].trim())
      assert.deepEqual(scripts, ['src="/site.js" defer', 'type="application/ld+json"'], `${p.key}/${l} : scripts`)
    }
  }
})

test("l'image de production copie chaque fichier et dossier public de la landing", () => {
  const dockerfile = readFileSync(join(ROOT, '../../build/landing/Dockerfile'), 'utf8')
  const copied = [...dockerfile.matchAll(/^COPY (apps\/landing\/[^\n]+) \/app\/public\/?[^\s]*$/gm)].flatMap((m) => m[1].split(' ')).map((s) => s.replace('apps/landing/', ''))
  const PRIVATE = new Set(['README.md', 'package.json', 'serve.mjs', 'indexnow.mjs', 'site', 'tests', 'node_modules'])
  for (const name of readdirSync(ROOT).filter((n) => !PRIVATE.has(n) && !n.startsWith('.'))) {
    const ok = copied.includes(name) || (name.endsWith('.svg') && copied.includes('*.svg'))
    assert.ok(ok, `${name} n'est pas copié dans l'image (build/landing/Dockerfile)`)
  }
})

test('gabarit des pages intérieures : barre foncée, sous-menu des fonctions, tiroir en accordéon, page en cours', () => {
  const features = pages().filter((p) => p.parent === 'fonctionnalites')
  for (const p of pages().filter((x) => !x.home)) {
    for (const l of LANGS) {
      const html = read(fileOf(p.key, l))
      const name = `${p.key}/${l}`
      const nav = html.match(/<header class="nav on-dark solid" id="nav">[\s\S]*?<\/header>/)?.[0]
      assert.ok(nav, `${name} : barre toujours foncée`)
      // une entrée par page du menu (sept depuis Tarifs, #201), langue, lien GitHub puis bouton principal (#316)
      const act = nav.match(/<div class="act">([\s\S]*?)<\/div>/)[1]
      assert.equal(act.match(/class="btn/g).length, 2, `${name} : GitHub et bouton principal`)
      assert.ok(act.startsWith(`<a class="btn btn-s btn-sm" href="${LIENS.code}"`), `${name} : lien GitHub`)
      const top = nav.match(/<div class="wrap">[\s\S]*?<ul>([\s\S]*)<\/ul>\s*<a class="lang"/)[1]
      assert.equal(top.match(/^ {6}<li/gm).length, LIENS.menu.length, `${name} : entrées du menu`)
      assert.match(nav, /<button type="button" class="ouvre[^"]*" aria-expanded="false" aria-controls="sous-menu">/, `${name} : sous-menu`)
      const panel = nav.match(/<div class="panneau" id="sous-menu" hidden>[\s\S]*?<\/div><\/li>/)?.[0] ?? ''
      for (const f of features) assert.ok(panel.includes(`href="${f[l].path}"`), `${name} : ${f.key} absent du sous-menu`)
      assert.ok(panel.includes(`<a class="tout" href="${page('fonctionnalites')[l].path}"`), `${name} : « Toutes les fonctionnalités »`)
      // page en cours : aria-current sur son seul lien du menu
      if (LIENS.menu.includes(p.key) && p.key !== 'fonctionnalites') assert.ok(top.includes(`<a href="${p[l].path}" aria-current="page">`), `${name} : page en cours`)
      if (p.parent === 'fonctionnalites') assert.match(top, /class="ouvre courant"/, `${name} : rubrique en cours`)
      const drawer = html.match(/<nav class="drawer" id="drawer"[\s\S]*?<\/nav>/)[0]
      assert.match(drawer, /<button type="button" class="ouvre" aria-expanded="false" aria-controls="tiroir-fonctions">/, `${name} : accordéon`)
      for (const f of features) assert.ok(drawer.includes(`href="${f[l].path}"`), `${name} : ${f.key} absent du tiroir`)
      assert.match(drawer, /<a class="btn btn-p" href="[^"]+">[^<]+<\/a>\s*<\/nav>$/, `${name} : bouton principal en bas du tiroir`)
      // fil d'Ariane : séparateurs décoratifs, lien retour vers le parent pour le téléphone
      if (p.parent) {
        const c = html.match(/<nav class="crumbs"[\s\S]*?<\/nav>/)[0]
        assert.ok(!/<span class="sep"(?! aria-hidden="true")/.test(c), `${name} : séparateur lu`)
        assert.ok(c.includes(`<a class="retour" href="${page(p.parent)[l].path}">`), `${name} : lien retour`)
      }
    }
  }
})

test('404 : en-tête sans fil d’Ariane, h1 « Page introuvable », trois liens (accueil, fonctionnalités, FAQ)', () => {
  for (const [file, l, h1] of [['404.html', 'fr', 'Page introuvable'], ['en/404.html', 'en', 'Page not found']]) {
    const html = read(file)
    assert.ok(html.includes(`<h1>${h1}</h1>`), `${file} : h1`)
    assert.ok(!html.includes('class="crumbs"') && !html.includes('class="bref"'), `${file} : fil d’Ariane ou « En bref »`)
    const links = [...html.match(/<ul class="liens">[\s\S]*?<\/ul>/)[0].matchAll(/<a href="([^"]+)"/g)].map((m) => m[1])
    assert.deepEqual(links, ['accueil', 'fonctionnalites', 'faq'].map((k) => page(k)[l].path), `${file} : liens`)
  }
})

test('pied : logo et phrase, Produit, Fonctions, Communauté, Informations légales ; plan du site en bas', () => {
  for (const l of LANGS) {
    for (const file of [l === 'fr' ? 'index.html' : 'en/index.html', fileOf('msp', l)]) {
      const foot = read(file).match(/<footer id="contact">[\s\S]*?<\/footer>/)[0]
      const heads = [...foot.matchAll(/<h4>([^<]+)<\/h4>/g)].map((m) => m[1])
      const t = TEXTES[l].pied
      assert.deepEqual(heads, [t.produit, t.fonctions, t.communaute, t.legal], `${file} : colonnes`)
      assert.ok(foot.includes(`<p>${t.phrase}</p>`), `${file} : phrase`)
      assert.match(foot, new RegExp(`<div class="fbot">[\\s\\S]*href="${page('plan')[l].path}"`), `${file} : plan du site en bas`)
      assert.ok(!/<a [^>]*href="#/.test(foot), `${file} : ancre morte`)
    }
  }
})

test('chaque adresse du sitemap porte sa canonique absolue, pages juridiques comprises', () => {
  const locs = [...read('sitemap.xml').matchAll(/<loc>([^<]+)<\/loc>/g)].map((m) => m[1])
  assert.ok(locs.length > 40, `${locs.length} adresses`)
  for (const loc of locs) {
    const path = loc.replace('{{SITE_URL}}', '')
    const file = path.startsWith('/juridique/') ? path.slice(1) : `${path.slice(1)}index.html`
    assert.ok(read(file).includes(`<link rel="canonical" href="${loc}">`), `${file} : canonique ${loc}`)
  }
})

// Formulaires reliés à Brevo (issue #205) : adresse du point d'entrée tirée de la configuration du serveur.
test('/config.json publie le point d’entrée des formulaires dérivé de CONSOLE_URL, et la CSP l’autorise', async (t) => {
  for (const [consoleUrl, leadUrl, challengeUrl, connect] of [['', null, null, "connect-src 'self'"], ['https://console.exemple.test', 'https://console.exemple.test/api/public/lead', 'https://console.exemple.test/api/public/altcha-challenge', "connect-src 'self' https://console.exemple.test"]]) {
    const server = landingServer(ROOT, { consoleUrl })
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
    t.after(() => server.close())
    const base = `http://127.0.0.1:${server.address().port}`
    const cfg = await fetch(`${base}/config.json`)
    assert.equal(cfg.status, 200)
    assert.deepEqual(await cfg.json(), { leadUrl, challengeUrl })
    const csp = (await fetch(`${base}/`)).headers.get('content-security-policy')
    assert.ok(csp.includes(`${connect};`), csp)
    assert.ok(csp.includes("worker-src 'self' blob:"), csp)
  }
})

test('aucune adresse de console ni clé Brevo écrite dans les pages ou les scripts', () => {
  for (const file of ['site.js', 'index.html', 'en/index.html', 'fonctionnalites/index.html']) {
    const text = read(file)
    assert.ok(!/api\.brevo\.com|BREVO_API|xkeysib|palmi-project\.org\/api|app\.palmi/.test(text), `${file} : adresse ou clé en dur`)
  }
})

test('le widget ALTCHA est servi par le site : script du paquet vendorisé, aucun CDN', () => {
  const js = read('site.js')
  assert.ok(js.includes("import('/vendor/altcha/altcha.js')"))
  assert.ok(!/https?:\/\/(?:cdn|unpkg|cdnjs)/i.test(js))
  for (const l of LANGS) {
    const html = read(fileOf('accueil', l))
    assert.match(html, /<altcha-widget class="lead-altcha" name="altcha"/)
  }
})

// Correctif juridique #216 : l'offre hébergée n'est qu'annoncée (liste d'attente), sans fournisseur ni contrat prouvés.
// Les pages juridiques (mentions légales, confidentialité) nomment l'hébergeur actuel du site : hors périmètre.
test('offre hébergée : aucun fournisseur nommé, aucun PreOrder, libellés et ligne Contrat du correctif juridique', () => {
  const publics = [...htmlFiles().filter((f) => !f.startsWith('juridique/')), 'llms.txt', 'llms-full.txt']
  for (const f of publics) {
    const t = read(f)
    assert.ok(!/scaleway/i.test(t), `${f} : fournisseur nommé`)
    assert.ok(!/PreOrder/.test(t), `${f} : PreOrder`)
    assert.ok(!/h[ée]berg[ée]e? en France par|hosted in France by|Rejoindre la liste d’attente SaaS|Join the SaaS waitlist/.test(t), `${f} : ancienne formulation`)
  }
  const heb = { fr: read(fileOf('hebergement', 'fr')), en: read(fileOf('hebergement', 'en')) }
  assert.ok(heb.fr.includes('Hébergement en France prévu ; le fournisseur et le périmètre des données seront confirmés avant l’ouverture.'))
  assert.ok(heb.fr.includes('Conditions contractuelles et modalités de renouvellement communiquées avant l’ouverture'))
  assert.ok(!heb.fr.includes('tacitement'))
  assert.ok(heb.en.includes('Hosting in France is planned; the provider and data scope will be confirmed before launch.'))
  assert.ok(heb.en.includes('Contract terms and renewal arrangements will be provided before launch'))
  assert.ok(!heb.en.includes('renewed automatically'))
  for (const f of [fileOf('accueil', 'fr'), fileOf('tarifs', 'fr'), fileOf('hebergement', 'fr')]) assert.ok(read(f).includes('Demander à rejoindre la liste d’attente SaaS'), f)
  for (const f of [fileOf('accueil', 'en'), fileOf('tarifs', 'en'), fileOf('hebergement', 'en')]) assert.ok(read(f).includes('Request to join the SaaS waitlist'), f)
})

test('la maquette du héros affiche la version courante, jamais un numéro en dur (issue #230)', () => {
  for (const file of ['index.html', 'en/index.html']) {
    const raw = read(file)
    assert.match(raw, /agent \{\{VERSION\}\}/, `${file} : version en jeton`)
    assert.doesNotMatch(raw, /agent \d+\.\d+\.\d+/, `${file} : version en dur`)
    assert.ok(renderPage(raw).includes(`agent ${VERSION}</small>`), `${file} : version rendue`)
  }
})

test('aucun bouton « Installer PALMI » / « Install PALMI » ne mène à la page Hébergement (#240)', () => {
  const bouton = /<a\b[^>]*\bhref="([^"]*)"[^>]*>\s*(?:Installer|Install) PALMI\b/g
  for (const f of htmlFiles()) {
    const html = read(f)
    const lang = f.startsWith('en/') ? 'en' : 'fr'
    for (const m of html.matchAll(bouton)) {
      assert.ok(!/^\/(en\/hosting|hebergement)\/?$/.test(m[1]), `${f} : « Installer PALMI » vers ${m[1]}`)
      assert.equal(m[1], page('doc-installation')[lang].path, `${f} : « Installer PALMI » mène au guide d’installation`)
    }
  }
})

test('serveur MCP et agents IA inclus : mention FR/EN sur Tarifs, Agents IA et llms (#242)', () => {
  for (const l of ['fr', 'en']) {
    const m = MENTION_MCP[l]
    for (const cle of ['tarifs', 'agents-ia']) {
      const html = read(fileOf(cle, l))
      assert.ok(html.includes(m.inclus), `${cle}/${l} : mention « inclus »`)
      assert.ok(html.includes(m.fournisseur), `${cle}/${l} : précision fournisseur d'IA`)
    }
    assert.ok(read(fileOf('tarifs', l)).includes(`href="${page('agents-ia')[l].path}"`), `tarifs/${l} : lien vers Agents IA`)
    assert.ok(read(fileOf('agents-ia', l)).includes(`href="${page('tarifs')[l].path}"`), `agents-ia/${l} : lien vers Tarifs`)
  }
  assert.ok(read('llms.txt').includes(MENTION_MCP.fr.inclus), 'llms.txt : mention')
  assert.ok(read('llms-full.txt').includes(MENTION_MCP.en.inclus), 'llms-full.txt : mention EN')
})

test('les pages anglaises ne lient jamais la version française du site (issue #249)', () => {
  const FR = /^\/(?:documentation|tarifs|hebergement|fonctionnalites|faq|securite)\//
  for (const p of pages().filter((x) => !x.home)) {
    const file = fileOf(p.key, 'en')
    const html = read(file)
    // Hors <head> (canonique, hreflang) ; le sélecteur de langue porte hreflang="fr" ou lang="fr".
    const body = html.replace(/<head>[\s\S]*?<\/head>/, '')
    for (const m of body.matchAll(/<a\b[^>]*>/g)) {
      const href = /\bhref="([^"]*)"/.exec(m[0])?.[1] ?? ''
      if (!FR.test(href)) continue
      assert.ok(/\b(?:hreflang|lang)="fr"/.test(m[0]), `${file} : lien vers la version française ${href}`)
    }
  }
  assert.equal(lienInstallation('en'), '/en/docs/installation/')
  assert.equal(lienInstallation('fr'), '/documentation/installation/')
})

test('boutons : sur mobile, un libellé long passe à la ligne au lieu de dépasser (#332)', () => {
  // La liste d'attente SaaS sortait de l'écran entre 320 et 430 px : nowrap et hauteur fixe du style commun
  for (const file of ['site.css', 'index.html', 'en/index.html']) {
    const css = read(file)
    const mobile = css.match(/@media \(max-width:640px\)\{\.btn\{([^}]*)\}/)
    assert.ok(mobile, `${file} : règle mobile des boutons absente`)
    for (const decl of ['white-space:normal', 'height:auto', 'max-width:100%']) assert.ok(mobile[1].includes(decl), `${file} : ${decl}`)
    assert.ok(css.indexOf(mobile[0]) > css.indexOf('\n.btn-sm{'), `${file} : la règle mobile doit suivre .btn et .btn-sm`)
  }
})
