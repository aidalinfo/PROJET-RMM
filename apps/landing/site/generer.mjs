// Générateur du site PALMI (issue #178). Les fichiers produits sont engagés dans le dépôt et servis tels
// quels par serve.mjs : aucune étape de construction au déploiement. Ce script n'est relancé qu'après une
// retouche de site/ (contenu, gabarit, manifeste) ; tests/site.test.mjs refuse un fichier engagé qui
// diffère de ce qu'il produit.
//
//   pnpm --filter @rmm/landing pages     (node site/generer.mjs)
//   node site/generer.mjs --check        liste les fichiers en retard sans rien écrire
//
// La montée de version (tools/release/version.mjs) le relance : les pages citent la version du serveur.
//
// Produit : les pages intérieures (fr, puis en/), les pages 404, icones.svg (symboles de index.html),
// sitemap.xml, robots.txt, le fichier de clé IndexNow (#226), llms.txt, llms-full.txt ; et réécrit, dans index.html et en/index.html, les
// seules zones balisées <!-- site:… --> (en-tête, pied, données structurées).
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { footer, header, jsonLd, renderPage, sansLienFinal, texte, TOKEN, url } from './gabarit.mjs'
import { fileOf, majRecente, MAJ_SITE, page, pages } from './pages.mjs'
import { pagesJuridiques } from './juridique.mjs'
import { LIENS, TEXTES } from './textes.mjs'
import { MENTION_MCP, TARIFS, boutonsAttente, eur } from './tarifs.mjs'
import { INDEXNOW_KEY } from './indexnow.mjs'
import { typographieHtml, typographieMarkdown, typographieTexte } from './typographie.mjs'
import { BESOINS } from './vs-geo.mjs'
import { SYMBOLES_ETATS } from './vs-grille.mjs'

export const ROOT = fileURLToPath(new URL('..', import.meta.url))
const LANGS = ['fr', 'en']

/** Pages indexables (sitemap, llms.txt) : toutes sauf la 404. */
export const indexables = () => pages().filter((p) => !p.noindex)

/** Pages juridiques en vigueur (sans `noindex`) : au sitemap, en français seulement. */
export function legalPages (root = ROOT) {
  return readdirSync(join(root, 'juridique')).filter((f) => f.endsWith('.html')).sort()
    .filter((f) => !/<meta name="robots" content="noindex">/.test(readFileSync(join(root, 'juridique', f), 'utf8')))
    .map((f) => `/juridique/${f}`)
}

const MOIS_FR = TEXTES.fr.mois.map((m) => m.toLowerCase())

/**
 * Date de mise en vigueur d'une page juridique (`YYYY-MM-DD`), lue dans la mention visible « En vigueur au
 * 11 décembre 2026 » : le `<lastmod>` du sitemap dit ce que la page affiche. `null` sans mention.
 */
export function vigueurJuridique (root, path) {
  const m = readFileSync(join(root, path), 'utf8').match(/En vigueur au (\d{1,2})(?:er)? (\p{L}+) (\d{4})/u)
  const mois = m ? MOIS_FR.indexOf(m[2].toLowerCase()) + 1 : 0
  return mois ? `${m[3]}-${String(mois).padStart(2, '0')}-${m[1].padStart(2, '0')}` : null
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
  html = replaceZone(html, 'pied', footer('accueil', lang, { logos: '', sprite: '' }))
  // boutons de l'offre hébergée : adresses tirées de tarifs.mjs (liste d'attente SaaS, contact)
  html = replaceZone(html, 'attente', `        ${boutonsAttente(lang)}`)
  return [file, lang === 'fr' ? typographieHtml(html) : html]
}

/** Sprite des icônes des pages intérieures : symboles `i-…` du sprite en ligne de index.html. */
function icons (root) {
  const html = readFileSync(join(root, 'index.html'), 'utf8')
  const symbols = [...html.matchAll(/<symbol id="i-[^"]+"[\s\S]*?<\/symbol>/g)].map((m) => m[0])
  if (symbols.length === 0) throw new Error('aucun symbole i-… dans index.html')
  return `<svg xmlns="http://www.w3.org/2000/svg"><!-- Généré par site/generer.mjs depuis index.html (issue #178). Icônes Material Symbols, Apache-2.0 (NOTICE) ; i-etat-… : pictos de la grille des comparatifs (site/vs-grille.mjs). -->\n${[...symbols, ...SYMBOLES_ETATS].join('\n')}\n</svg>\n`
}

/** Plan du site XML : chaque page dans ses deux langues, sa date de modification (`maj`) et ses alternatives hreflang. */
function sitemap (root) {
  const alt = (p) => [
    `    <xhtml:link rel="alternate" hreflang="fr" href="${url(p.fr.path)}"/>`,
    `    <xhtml:link rel="alternate" hreflang="en" href="${url(p.en.path)}"/>`,
    `    <xhtml:link rel="alternate" hreflang="x-default" href="${url(p.fr.path)}"/>`
  ].join('\n')
  const entries = indexables().flatMap((p) => LANGS.map((l) => `  <url>\n    <loc>${url(p[l].path)}</loc>\n    <lastmod>${p.maj ?? MAJ_SITE}</lastmod>\n${alt(p)}\n  </url>`))
  const legal = legalPages(root).map((path) => {
    const maj = vigueurJuridique(root, path.slice(1))
    return `  <url>\n    <loc>${url(path)}</loc>\n${maj ? `    <lastmod>${maj}</lastmod>\n` : ''}  </url>`
  })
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
    .replace(/&mdash;|&ndash;/g, '-').replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"')
    .split('\n').map((l) => l.replace(/[ \t]+/g, ' ').trim()).filter((l, i, all) => l || (all[i - 1] ?? '') !== '')
    .join('\n').trim()
    .replace(/@@BLOC(\d+)@@/g, (_, i) => `\`\`\`\n${blocs[Number(i)]}\n\`\`\``)
}

/** llms.txt (format llmstxt.org) : résumé du produit et liens vers les pages clés, dans les deux langues. */
function llms () {
  const [fr, ...en] = llmsBrut().split('\n## English\n')
  return [typographieMarkdown(fr), ...en].join('\n## English\n')
}

function llmsBrut () {
  const line = (p, l) => `- [${p[l].crumb}](${url(p[l].path)}): ${p[l].resume}`
  const group = (l, filter) => indexables().filter(filter).map((p) => line(p, l)).join('\n')
  const isFeature = (p) => p.parent === 'fonctionnalites'
  const isDoc = (p) => Boolean(p.doc)
  const isVs = (p) => p.parent === 'comparatifs'
  // comparatifs par besoin (GEO, #267) : la question d'ouverture de chaque page et sa réponse courte
  const besoins = (l) => BESOINS.map((k) => page(k)[l]).map((c) => `- [${texte(c.geo.q)}](${url(c.path)}): ${texte(c.geo.a)}`).join('\n')
  // « Alternatives » : une ligne par comparatif, nom du concurrent tiré de « PALMI vs X » ; description = celle de la page
  const alt = (l) => indexables().filter(isVs).map((p) => {
    const nom = p[l].crumb.replace(/^PALMI vs /, '')
    return `- [${l === 'fr' ? 'Alternative à' : 'Alternative to'} ${nom} : PALMI vs ${nom}](${url(p[l].path)}): ${p[l].resume}`
  }).join('\n')
  // courte FAQ : le premier groupe de la page FAQ, mêmes réponses que la page (texte brut, sans lien de renvoi)
  const faq = (l) => page('faq')[l].faq[0].questions.map((q) => `### ${q.q}\n\n${markdown(sansLienFinal(q.a))}`).join('\n\n')
  const maj = majRecente()
  return `# PALMI

> ${TEXTES.fr.logiciel.description} ${TEXTES.en.logiciel.description}

PALMI est un RMM open source : une console web d'administration et de prise en main à distance des postes et serveurs, pour les prestataires informatiques (MSP) et les services informatiques. Le texte complet des pages est dans ${url('/llms-full.txt')}. Contenu mis à jour le ${maj}.

## Faits clés

- Licence : AGPL-3.0, agent compris, édité par Pulse myIT ; code public : ${LIENS.code}
- État : bêta (accès anticipé, versions 0.x)
- Prix (HT) : libre auto-hébergé gratuit et illimité, disponible dès maintenant ; SaaS pas encore ouvert (liste d'attente), tarifs prévus de ${eur(TARIFS.cloud.mensuel, 'fr')} par appareil et par mois dès 1 appareil (${eur(TARIFS.cloud.annuel, 'fr')} en paiement annuel, puis ${eur(TARIFS.cloud.palier.mensuel, 'fr')} (${eur(TARIFS.cloud.palier.annuel, 'fr')} en annuel) pour chaque appareil du ${TARIFS.cloud.palier.de}e au ${TARIFS.cloud.palier.a}e, devis au-delà) ; toutes les fonctions incluses, utilisateurs et agents IA illimités ; ${MENTION_MCP.fr.inclus} ${MENTION_MCP.fr.fournisseur} (${url(page('tarifs').fr.path)})
- Hébergement : sur votre propre serveur Linux (Docker Compose), sans compte tiers, disponible dès maintenant ; offre hébergée par Pulse myIT, hébergement en France prévu, pas encore ouverte, liste d'attente
- Systèmes de l'agent : Windows, Linux, macOS, Android ; l'agent ouvre une connexion sortante chiffrée vers le serveur, aucun port n'est ouvert chez le client
- Organisations : une organisation par client, cloisonnées, avec un journal d'audit par organisation
- Ce que PALMI ne fait pas : ni supervision ni alertes, ni ticketing, ni CMDB, ni sauvegarde ou antivirus managés

## Pages

${group('fr', (p) => !isFeature(p) && !isDoc(p) && !isVs(p))}

## Fonctionnalités

${group('fr', isFeature)}

## Documentation d'auto-hébergement

${group('fr', isDoc)}

## Alternatives et comparatifs

Les tableaux de chaque page citent leurs sources et la date de leur vérification.

${alt('fr')}

### Comparatifs par besoin

${besoins('fr')}

## Questions fréquentes

${faq('fr')}

## English

${group('en', (p) => !isFeature(p) && !isDoc(p) && !isVs(p))}
${group('en', isFeature)}
${group('en', isDoc)}

## Alternatives and comparisons

Each page cites its sources and the date they were checked. Content updated on ${maj}.

${alt('en')}

### Comparisons by need

${besoins('en')}

## Frequently asked questions

${faq('en')}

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
    const geo = c.geo ? [`## ${markdown(c.geo.q)}`, '', markdown(c.geo.a), '', markdown(c.geo.liens), ''] : []
    const parts = [`# ${markdown(c.h1 ?? c.title)}`, `URL: ${url(c.path)}`, '', ...geo, ...(c.tete ? [markdown(c.tete), ''] : []), markdown(c.lede ?? c.description), ...(c.ledeNote ? ['', markdown(c.ledeNote)] : [])]
    for (const s of c.body ?? []) parts.push('', ...(s.title ? [`## ${markdown(s.title)}`, ''] : []), markdown(s.body))
    for (const g of c.faq ?? []) {
      parts.push('', `## ${g.titre}`)
      for (const q of g.questions) parts.push('', `### ${q.q}`, '', markdown(sansLienFinal(q.a)))
    }
    if (c.note) parts.push('', markdown(c.note))
    return l === 'fr' ? typographieMarkdown(parts.join('\n')) : parts.join('\n')
  }
  const docs = LANGS.flatMap((l) => indexables().filter((p) => !p.home && p.key !== 'plan').map((p) => pageText(p, l)))
  return `# PALMI\u00a0: texte complet du site

> ${typographieTexte(TEXTES.fr.logiciel.description)}

${docs.join('\n\n---\n\n')}
`
}

/** Tous les fichiers produits : chemin relatif à la racine publique → contenu. */
export function generate (root = ROOT) {
  const out = new Map()
  for (const l of LANGS) {
    for (const p of pages()) if (!p.home) out.set(fileOf(p.key, l), l === 'fr' ? typographieHtml(renderPage(p.key, l)) : renderPage(p.key, l))
    const [file, html] = home(l, root)
    out.set(file, html)
  }
  // pages juridiques (écrites à la main, en français) : même typographie que le reste du texte FR (#245)
  for (const f of readdirSync(join(root, 'juridique')).filter((n) => n.endsWith('.html')).sort()) {
    out.set(`juridique/${f}`, typographieHtml(readFileSync(join(root, 'juridique', f), 'utf8')))
  }
  // projet des mentions légales et de la confidentialité (issue #221) : aperçu isolé, jamais au sitemap (site/juridique.mjs)
  for (const [file, html] of pagesJuridiques()) out.set(file, file.endsWith('.en.html') ? html : typographieHtml(html))
  out.set('icones.svg', icons(root))
  out.set('sitemap.xml', sitemap(root))
  out.set('robots.txt', robots())
  out.set(`${INDEXNOW_KEY}.txt`, INDEXNOW_KEY) // fichier de clé IndexNow (#226) : contient la clé, rien d'autre
  out.set('llms.txt', llms())
  out.set('llms-full.txt', llmsFull())
  return out
}

/** Fichiers engagés absents ou différents de ce que produit le générateur. */
export function stale (root = ROOT) {
  return [...generate(root)]
    .filter(([file, content]) => !existsSync(join(root, file)) || readFileSync(join(root, file), 'utf8') !== content)
    .map(([file]) => file)
}

/** Code de sortie de `--check` quand des pages sont en retard (lu par tools/release/version.mjs). */
export const STALE_EXIT = 3

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  if (process.argv.includes('--check')) {
    const files = stale()
    for (const file of files) console.log(file)
    process.exitCode = files.length > 0 ? STALE_EXIT : 0
  } else {
    for (const [file, content] of generate()) {
      mkdirSync(dirname(join(ROOT, file)), { recursive: true })
      writeFileSync(join(ROOT, file), content)
    }
    console.log(`site généré : ${generate().size} fichiers`)
  }
}

export { page }
