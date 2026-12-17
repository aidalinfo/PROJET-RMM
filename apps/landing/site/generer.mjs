// Générateur du site PALMI (issue #178). Les fichiers produits sont engagés dans le dépôt et servis tels
// quels par serve.mjs : aucune étape de construction au déploiement. Ce script n'est relancé qu'après une
// retouche de site/ (contenu, gabarit, manifeste) ; tests/site.test.mjs refuse un fichier engagé qui
// diffère de ce qu'il produit.
//
//   pnpm --filter @rmm/landing pages     (node site/generer.mjs)
//
// Produit : les pages intérieures (fr, puis en/), les pages 404, icones.svg (symboles de index.html),
// sitemap.xml, robots.txt, llms.txt, llms-full.txt ; et réécrit, dans index.html et en/index.html, les
// seules zones balisées <!-- site:… --> (en-tête, pied, données structurées). Produit aussi les mentions légales
// et la confidentialité, français et anglais (site/juridique.mjs, issue #221).
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { footer, header, jsonLd, renderPage, sansLienFinal, TOKEN, url } from './gabarit.mjs'
import { fileOf, MAJ_SITE, page, pages } from './pages.mjs'
import { pagesJuridiques } from './juridique.mjs'
import { LIENS, TEXTES } from './textes.mjs'
import { TARIFS, boutonsAttente, eur } from './tarifs.mjs'

export const ROOT = fileURLToPath(new URL('..', import.meta.url))
const LANGS = ['fr', 'en']

/** Pages indexables (sitemap, llms.txt) : toutes sauf la 404. */
export const indexables = () => pages().filter((p) => !p.noindex)

/** Pages juridiques en vigueur (sans `noindex`), au sitemap : `juridique/` (français) et `en/legal/` (anglais). */
export function legalPages (root = ROOT) {
  return ['juridique', 'en/legal'].flatMap((dir) => (existsSync(join(root, dir)) ? readdirSync(join(root, dir)) : []).filter((f) => f.endsWith('.html')).sort()
    .filter((f) => !/<meta name="robots" content="noindex">/.test(readFileSync(join(root, dir, f), 'utf8')))
    .map((f) => `/${dir}/${f}`))
}

/** Remplace le contenu d'une zone `<!-- site:nom -->…<!-- /site:nom -->` (erreur si elle manque). */
export function replaceZone (html, name, content) {
  const re = new RegExp(`<!-- site:${name} -->\\n[\\s\\S]*?<!-- /site:${name} -->`)
  if (!re.test(html)) throw new Error(`zone site:${name} introuvable`)
  return html.replace(re, () => `<!-- site:${name} -->\n${content}\n<!-- /site:${name} -->`)
}

/** Accueil (index.html, en/index.html) : en-tête, pied et données structurées tirés du gabarit. */
function home (lang, root) {
  const file = lang === 'fr' ? 'index.html' : 'en/index.html'
  let html = readFileSync(join(root, file), 'utf8')
  html = replaceZone(html, 'donnees', jsonLd('accueil', lang))
  html = replaceZone(html, 'en-tete', header('accueil', lang, { sprite: '', logos: '' }))
  html = replaceZone(html, 'pied', footer('accueil', lang, { logos: '' }))
  // boutons de l'offre hébergée : adresses tirées de tarifs.mjs (liste d'attente SaaS, contact)
  html = replaceZone(html, 'attente', `        ${boutonsAttente(lang)}`)
  return [file, html]
}

/** Sprite des icônes des pages intérieures : symboles `i-…` du sprite en ligne de index.html. */
function icons (root) {
  const html = readFileSync(join(root, 'index.html'), 'utf8')
  const symbols = [...html.matchAll(/<symbol id="i-[^"]+"[\s\S]*?<\/symbol>/g)].map((m) => m[0])
  if (symbols.length === 0) throw new Error('aucun symbole i-… dans index.html')
  return `<svg xmlns="http://www.w3.org/2000/svg"><!-- Généré par site/generer.mjs depuis index.html (issue #178). Icônes Material Symbols, Apache-2.0 (NOTICE). -->\n${symbols.join('\n')}\n</svg>\n`
}

/** Plan du site XML : chaque page dans ses deux langues, sa date de modification (`maj`) et ses alternatives hreflang. */
function sitemap (root) {
  const alt = (p) => [
    `    <xhtml:link rel="alternate" hreflang="fr" href="${url(p.fr.path)}"/>`,
    `    <xhtml:link rel="alternate" hreflang="en" href="${url(p.en.path)}"/>`,
    `    <xhtml:link rel="alternate" hreflang="x-default" href="${url(p.fr.path)}"/>`
  ].join('\n')
  const entries = indexables().flatMap((p) => LANGS.map((l) => `  <url>\n    <loc>${url(p[l].path)}</loc>\n    <lastmod>${p.maj ?? MAJ_SITE}</lastmod>\n${alt(p)}\n  </url>`))
  const legal = legalPages(root).map((path) => `  <url>\n    <loc>${url(path)}</loc>\n  </url>`)
  return `<?xml version="1.0" encoding="UTF-8"?>
<!-- Plan du site de PALMI, généré par site/generer.mjs (issue #178). -->
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${[...entries, ...legal].join('\n')}
</urlset>
`
}

/** Robots d'indexation et d'IA explicitement admis (GEO, issue #178). */
export const AI_BOTS = ['GPTBot', 'OAI-SearchBot', 'ChatGPT-User', 'ClaudeBot', 'Claude-User', 'Claude-SearchBot', 'PerplexityBot', 'Perplexity-User', 'Google-Extended', 'Applebot-Extended', 'CCBot', 'Meta-ExternalAgent', 'MistralAI-User']

function robots () {
  return `# robots.txt de PALMI, généré par site/generer.mjs (issue #178).
# Tout le site est ouvert aux moteurs de recherche et aux robots d'IA. Les pages 404 portent une balise
# noindex et restent hors du sitemap, comme le ferait une page juridique repassée en projet.
User-agent: *
Allow: /

${AI_BOTS.map((b) => `User-agent: ${b}`).join('\n')}
Allow: /

Sitemap: ${TOKEN}/sitemap.xml
`
}

/** Fragment HTML vers du texte Markdown simple (llms-full.txt). */
export function markdown (html) {
  // blocs de code (`<pre><code>`) : mis de côté puis rendus en blocs clôturés, indentation conservée
  const blocs = []
  const decode = (s) => s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&amp;/g, '&')
  html = html.replace(/<pre[^>]*><code>([\s\S]*?)<\/code><\/pre>/g, (_, code) => `\n@@BLOC${blocs.push(decode(code)) - 1}@@\n`)
  return html
    .replace(/<tr>([\s\S]*?)<\/tr>/g, (_, row) => `\n- ${[...row.matchAll(/<t[hd][^>]*>([\s\S]*?)<\/t[hd]>/g)].map((m) => m[1]).join(' : ')}`)
    .replace(/<thead>[\s\S]*?<\/thead>|<caption[\s\S]*?<\/caption>/g, '')
    .replace(/<li>|<div class="card[^"]*">|<details>/g, '\n- ')
    .replace(/<\/b><p>|<\/b><span>|<\/h3><\/summary><div>/g, ' : ')
    .replace(/<\/p>|<\/table>|<\/ul>/g, '\n')
    .replace(/<span class="go"[^>]*>[\s\S]*?<\/span>/g, '')
    .replace(/<svg[\s\S]*?<\/svg>/g, '')
    .replace(/<[^>]+>/g, '')
    .replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"')
    .split('\n').map((l) => l.replace(/[ \t]+/g, ' ').trim()).filter((l, i, all) => l || (all[i - 1] ?? '') !== '')
    .join('\n').trim()
    .replace(/@@BLOC(\d+)@@/g, (_, i) => `\`\`\`\n${blocs[Number(i)]}\n\`\`\``)
}

/** llms.txt (format llmstxt.org) : résumé du produit et liens vers les pages clés, dans les deux langues. */
function llms () {
  const line = (p, l) => `- [${p[l].crumb}](${url(p[l].path)}): ${p[l].resume}`
  const group = (l, filter) => indexables().filter(filter).map((p) => line(p, l)).join('\n')
  const isFeature = (p) => p.parent === 'fonctionnalites'
  const isDoc = (p) => Boolean(p.doc)
  return `# PALMI

> ${TEXTES.fr.logiciel.description} ${TEXTES.en.logiciel.description}

PALMI est un RMM open source : une console web d'administration et de prise en main à distance des postes et serveurs, pour les prestataires informatiques (MSP) et les services informatiques. Le texte complet des pages est dans ${url('/llms-full.txt')}.

## Faits clés

- Licence : AGPL-3.0, agent compris, édité par Pulse myIT ; code public : ${LIENS.code}
- État : bêta (accès anticipé, versions 0.x)
- Prix (HT) : libre auto-hébergé gratuit et illimité, disponible dès maintenant ; SaaS pas encore ouvert (liste d'attente), tarifs prévus de ${eur(TARIFS.cloud.mensuel, 'fr')} par appareil et par mois dès 1 appareil (${eur(TARIFS.cloud.annuel, 'fr')} en paiement annuel, puis ${eur(TARIFS.cloud.palier.mensuel, 'fr')} (${eur(TARIFS.cloud.palier.annuel, 'fr')} en annuel) pour chaque appareil du ${TARIFS.cloud.palier.de}e au ${TARIFS.cloud.palier.a}e, devis au-delà), essai de ${TARIFS.essai.jours} jours prévu à l'ouverture ; toutes les fonctions incluses, utilisateurs et agents IA illimités (${url(page('tarifs').fr.path)})
- Hébergement : sur votre propre serveur Linux (Docker Compose), sans compte tiers, disponible dès maintenant ; offre hébergée par Pulse myIT, hébergement en France prévu, pas encore ouverte, liste d'attente
- Systèmes de l'agent : Windows, Linux, macOS, Android ; l'agent ouvre une connexion sortante chiffrée vers le serveur, aucun port n'est ouvert chez le client
- Organisations : une organisation par client, cloisonnées, avec un journal d'audit par organisation
- Ce que PALMI ne fait pas : ni supervision ni alertes, ni ticketing, ni CMDB, ni sauvegarde ou antivirus managés

## Pages

${group('fr', (p) => !isFeature(p) && !isDoc(p))}

## Fonctionnalités

${group('fr', isFeature)}

## Documentation d'auto-hébergement

${group('fr', isDoc)}

## English

${group('en', (p) => !isFeature(p) && !isDoc(p))}
${group('en', isFeature)}
${group('en', isDoc)}

## Code et documentation

- [Code source](${LIENS.code}): dépôt public, licence AGPL-3.0
- [Documentation](${LIENS.docs}): cahier des charges, exploitation, sécurité, décisions d'architecture
- [Installation pas à pas](${url(LIENS.installation)}): installer PALMI sur votre serveur avec Docker Compose
- [Guide d'installation du dépôt](${LIENS.installationDepot}): référence détaillée de l'installation et de l'exploitation
- [Politique de sécurité](${LIENS.securite}): signaler une vulnérabilité

## Optional

- [Plan du site](${url('/sitemap.xml')}): toutes les adresses du site
`
}

/** llms-full.txt : le texte de chaque page, en Markdown, français puis anglais. */
function llmsFull () {
  const pageText = (p, l) => {
    const c = p[l]
    const parts = [`# ${markdown(c.h1 ?? c.title)}`, `URL: ${url(c.path)}`, '', markdown(c.lede ?? c.description)]
    for (const s of c.body ?? []) parts.push('', ...(s.title ? [`## ${markdown(s.title)}`, ''] : []), markdown(s.body))
    for (const g of c.faq ?? []) {
      parts.push('', `## ${g.titre}`)
      for (const q of g.questions) parts.push('', `### ${q.q}`, '', markdown(sansLienFinal(q.a)))
    }
    return parts.join('\n')
  }
  const docs = LANGS.flatMap((l) => indexables().filter((p) => !p.home && p.key !== 'plan').map((p) => pageText(p, l)))
  return `# PALMI : texte complet du site

> ${TEXTES.fr.logiciel.description}

${docs.join('\n\n---\n\n')}
`
}

/** Tous les fichiers produits : chemin relatif à la racine publique → contenu. */
export function generate (root = ROOT) {
  const out = new Map()
  for (const l of LANGS) {
    for (const p of pages()) if (!p.home) out.set(fileOf(p.key, l), renderPage(p.key, l))
    const [file, html] = home(l, root)
    out.set(file, html)
  }
  for (const [file, html] of pagesJuridiques()) out.set(file, html)
  out.set('icones.svg', icons(root))
  out.set('sitemap.xml', sitemap(root))
  out.set('robots.txt', robots())
  out.set('llms.txt', llms())
  out.set('llms-full.txt', llmsFull())
  return out
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  for (const [file, content] of generate()) {
    mkdirSync(dirname(join(ROOT, file)), { recursive: true })
    writeFileSync(join(ROOT, file), content)
  }
  console.log(`site généré : ${generate().size} fichiers`)
}

export { page }
