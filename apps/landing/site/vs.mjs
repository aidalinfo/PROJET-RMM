// Comparatifs « PALMI vs X » (issues #212 et #387) : huit pages en français et en anglais, plus un index par langue.
// Cinq ont une grille et un verdict (vs-fr.mjs, vs-en.mjs) ; trois (vs-libres-*.mjs) n'ont ni prix PALMI ni verdict.
// Le texte (vs-fr.mjs, vs-en.mjs) est validé après relecture juridique et repris tel quel ; ce module ne
// fait que le mettre en forme (tableaux, listes, FAQ), ajouter le bloc commun des agents et les appels à
// l'action. Adresses : chemins du site seulement (le jeton {{SITE_URL}} est posé par le gabarit).
import { AGENTS, BLOC_AGENTS } from './agents.mjs'
import { cards, esc } from './composants.mjs'
import { EN } from './contenu-en.mjs'
import { FR } from './contenu-fr.mjs'
import { DOCS_EN } from './docs-en.mjs'
import { DOCS_FR } from './docs-fr.mjs'
import { VS_EN } from './vs-en.mjs'
import { VS_FR } from './vs-fr.mjs'
import { COMMUN_EN, LIBRES_EN } from './vs-libres-en.mjs'
import { COMMUN_FR, LIBRES_FR } from './vs-libres-fr.mjs'
import { readFileSync } from 'node:fs'
import { BESOINS, LIENS_GEO } from './vs-geo.mjs'
import { details, sectionGrille, TEXTES_GRILLE } from './vs-grille.mjs'
import { metaFichiers } from './vs-grille-preuves.mjs'

/** Date de la dernière modification du contenu (`<lastmod>` du sitemap) : écrite ici, jamais l'horloge. */
export const MAJ_VS = '2026-12-24'

/**
 * Adresse, date et offre de chaque fichier capturé, reprises des preuves relues (PREUVES-LIGNE-A-LIGNE.md) : les
 * détails de la grille citent l'adresse de chaque source sans l'écrire dans le code.
 */
const META = metaFichiers(readFileSync(new URL('../../../docs/preuves/comparatifs/2026-12-18/PREUVES-LIGNE-A-LIGNE.md', import.meta.url), 'utf8'))

/** Clés des pages comparatives, dans l'ordre de l'index. */
export const VS_KEYS = [...VS_FR, ...LIBRES_FR].map((p) => p.key)

const BASE = { fr: '/comparatifs/', en: '/en/compare/' }
const SOURCES = { fr: FR, en: EN }
const DOCS = { fr: DOCS_FR, en: DOCS_EN }
const DATA = { fr: VS_FR, en: VS_EN }
const LIBRES = { fr: LIBRES_FR, en: LIBRES_EN }
const COMMUN = { fr: COMMUN_FR, en: COMMUN_EN }

const TEXTES_VS = {
  fr: {
    kick: 'Comparatif',
    attente: 'Demander à rejoindre la liste d\'attente SaaS',
    installer: 'Installer PALMI chez soi',
    index: {
      crumb: 'Comparatifs',
      pied: 'Comparatifs',
      menu: 'Comparatifs',
      title: 'Comparatifs PALMI : huit outils de gestion de parc et de prise en main',
      description: 'Huit comparatifs de PALMI (AGPL-3.0) avec d\'autres outils de gestion de parc et de prise en main à distance, sources et date de vérification à l\'appui.',
      h1: 'PALMI face aux autres outils.',
      lede: 'Huit comparatifs entre PALMI et Tactical RMM, TeamViewer, MeshCentral, RustDesk, NinjaOne, Medulla, NetLock RMM et Breeze. Chaque page cite ses sources et la date de leur vérification.',
      sectionTitre: 'Quel comparatif lire ?',
      besoinsTitre: 'Quel est votre besoin ?'
    }
  },
  en: {
    kick: 'Comparison',
    attente: 'Request to join the SaaS waiting list',
    installer: 'Self-host PALMI',
    index: {
      crumb: 'Comparisons',
      pied: 'Compare',
      menu: 'Compare',
      title: 'PALMI comparisons: eight fleet management and remote control tools',
      description: 'Eight comparisons of PALMI (AGPL-3.0) with other fleet management and remote control tools, with sources and verification dates.',
      h1: 'PALMI next to other tools.',
      lede: 'Eight comparisons between PALMI and Tactical RMM, TeamViewer, MeshCentral, RustDesk, NinjaOne, Medulla, NetLock RMM and Breeze. Each page cites its sources and the date they were checked.',
      sectionTitre: 'Which comparison to read?',
      besoinsTitre: 'What do you need?'
    }
  }
}

/**
 * Cibles des deux appels à l'action. Liste d'attente : section de la page Tarifs quand elle existe, sinon
 * l'offre hébergée de la page Hébergement. Installation : le guide d'installation de la documentation (#211, #240).
 */
export function cibles (lang) {
  const src = SOURCES[lang]
  return {
    attente: src.tarifs ? `${src.tarifs.path}#liste-attente` : `${src.hebergement.path}#offre-hebergee`,
    installer: DOCS[lang]['doc-installation'].path
  }
}

/** Boutons des deux appels à l'action (jamais d'essai ni d'inscription : le SaaS n'est pas ouvert). */
export function ctas (lang) {
  const c = cibles(lang)
  return [{ href: c.attente, text: TEXTES_VS[lang].attente, primary: true }, { href: c.installer, text: TEXTES_VS[lang].installer }]
}

/** Markdown léger du texte validé → HTML : gras, italique, adresses nues (sources : nofollow noopener). */
export function inline (text) {
  return esc(text)
    .replace(/\u2014/g, '&mdash;') // le tiret long est écrit en entité : la politique du site n'en admet pas dans les sources
    .replace(/\u2013/g, '&ndash;')
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/\*([^*]+)\*/g, '<em>$1</em>')
    .replace(/https?:\/\/[^\s<,;)]+/g, (u) => {
      const href = u.replace(/[.]+$/, '')
      return `<a href="${href}" rel="nofollow noopener">${href}</a>${u.slice(href.length)}`
    })
}

/**
 * Balisage des comparatifs de vs-libres-*.mjs, en plus de celui d'`inline` : `[libellé](adresse)`, `@clé` (page du
 * site), `code` et `{fr}citation{/fr}`. Les morceaux mis en forme sont mis de côté avant `inline`, qui
 * transformerait sinon les adresses des liens.
 */
export function riche (text, lang) {
  const pages = { ...SOURCES[lang], ...DOCS[lang] }
  const mis = []
  const garder = (html) => `\u0000${mis.push(html) - 1}\u0000`
  const brut = text
    .replace(/\{fr\}([\s\S]*?)\{\/fr\}/g, (_, q) => garder(`<q lang="fr">${esc(q)}</q>`))
    .replace(/`([^`]+)`/g, (_, c) => garder(`<code>${esc(c)}</code>`))
    .replace(/\[([^\]]+)\]\(([^)\s]+)\)/g, (_, libelle, cible) => {
      if (!cible.startsWith('@')) return garder(`<a href="${esc(cible)}" rel="nofollow noopener">${esc(libelle)}</a>`)
      const page = pages[cible.slice(1)]
      if (!page) throw new Error(`comparatifs : page ${cible} inconnue`)
      return garder(`<a href="${page.path}">${esc(libelle)}</a>`)
    })
  return inline(brut).replace(/\u0000(\d+)\u0000/g, (_, i) => mis[Number(i)])
}

/** Tableau : étiquette de colonne sur chaque cellule (lue par le CSS quand le tableau s'empile au téléphone). */
function table (head, rows, caption, { texte = inline, classe = '' } = {}) {
  const cell = (c, i) => `<td data-label="${esc(head[i])}">${texte(c)}</td>`
  return `<div class="tbl-scroll"><table class="tbl vs${classe}"><caption class="sr">${esc(caption)}</caption>
<thead><tr>${head.map((h) => `<th scope="col">${inline(h)}</th>`).join('')}</tr></thead>
<tbody>
${rows.map(([first, ...rest]) => `<tr><th scope="row">${texte(first)}</th>${rest.map((c, i) => cell(c, i + 1)).join('')}</tr>`).join('\n')}
</tbody></table></div>`
}

/** Blocs d'une section : tableaux, puis paragraphes et listes dans un bloc de texte courant. */
function blocks (section) {
  const out = []
  let prose = []
  const flush = () => { if (prose.length) out.push(`<div class="prose">\n${prose.join('\n')}\n</div>`); prose = [] }
  for (const b of section.blocks) {
    if (b.t === 'table') { flush(); out.push(table(b.head, b.rows, section.title)) } else if (b.t === 'p') prose.push(`<p>${inline(b.text)}</p>`)
    else prose.push(`<${b.t}>${b.items.map((i) => `<li>${inline(i)}</li>`).join('')}</${b.t}>`)
  }
  flush()
  return out.join('\n')
}

/** Section « Télécharger les agents PALMI » (bloc commun, avant la FAQ). */
function agents (lang) {
  const t = BLOC_AGENTS[lang]
  const li = AGENTS.map((a) => `<li>${a[lang]}${lang === 'fr' ? ' ' : ''}: <a href="${a.href}" rel="noopener">${a.href}</a></li>`).join('')
  return { title: t.titre, id: 'telecharger-agents', body: `<div class="prose">\n<p>${t.texte}</p>\n<ul>${li}</ul>\n</div>` }
}

/** Sections « Quand choisir… » du texte validé : reprises dans le verdict, texte inchangé. */
const CHOISIR = /^(Quand choisir|When to choose)/
const POUR_PALMI = /^(Quand choisir|When to choose) PALMI/

/**
 * Verdict sous la grille (#267) : deux cartes de même taille, « Choisir PALMI si… » puis « Choisir X si… ». Les
 * points sont ceux des listes « Quand choisir » du texte validé (au moins une vraie force du concurrent), sans
 * mot ajouté ; la mention de non-affiliation suit.
 */
function verdict (p, lang) {
  const t = TEXTES_GRILLE[lang]
  const choix = p.sections.filter((s) => CHOISIR.test(s.title))
  const palmi = choix.find((s) => POUR_PALMI.test(s.title))
  const autre = choix.find((s) => !POUR_PALMI.test(s.title))
  const carte = (s, titre, cls) => `<div class="choix${cls}"><h3>${titre}</h3>\n${blocks(s)}</div>`
  return {
    title: t.verdict,
    id: 'verdict',
    body: `<div class="verdict">\n${carte(palmi, t.choisirPalmi, ' palmi')}\n${carte(autre, t.choisirX(esc(p.nom)), '')}\n</div>\n<p class="affil">${t.affiliation}</p>`
  }
}

/** Liens « preuves » sous la réponse d'ouverture : fonctionnalités, MSP, licence, installation. */
function liensGeo (lang) {
  const l = LIENS_GEO[lang]
  const all = { ...SOURCES[lang], ...DOCS[lang] }
  return `${l.titre} ${l.pages.map(([k, txt]) => `<a href="${all[k].path}">${txt}</a>`).join(', ')}.`
}

/** Contenu d'une page comparative pour le manifeste (même forme que les autres pages du site). */
function contenu (p, lang) {
  return {
    path: `${BASE[lang]}${p.slug}/`,
    crumb: `PALMI vs ${p.nom}`,
    title: p.title,
    description: p.description,
    kick: TEXTES_VS[lang].kick,
    h1: p.h1,
    // ouverture (GEO) : la question d'un lecteur, la réponse courte avec ses limites, les pages qui la prouvent
    geo: { q: esc(p.geo.q), a: inline(p.geo.a), liens: liensGeo(lang) },
    lede: inline(p.enBref),
    ledeNote: inline(`*${p.statut}*`),
    resume: p.description,
    sansSous: true,
    ctas: ctas(lang),
    body: [
      sectionGrille(p.key, p.nom, lang, META),
      verdict(p, lang),
      details(p.key, p.nom, lang, META),
      ...p.sections.filter((s) => !CHOISIR.test(s.title)).map((s) => ({ title: s.title, body: blocks(s) })),
      agents(lang)
    ],
    faq: [{ titre: p.faqTitle, questions: p.faq.map((q) => ({ q: q.q, a: q.a.map((l) => `<p>${inline(l)}</p>`).join('') })) }],
    note: inline(`*${p.note}*`)
  }
}

/**
 * Comparatif sans verdict ni tarif PALMI (#387) : mention en tête, grille sourcée, conditions, listes « selon vos
 * besoins », sources des deux colonnes, agents et FAQ. Aucun « Choisir X si… », aucun logo.
 */
function contenuLibre (p, lang) {
  const t = COMMUN[lang]
  const texte = (s) => riche(s, lang)
  const nom = esc(p.nom)
  const liste = (c) => ({ title: c.titre, body: `<div class="prose">\n<ul>${c.items.map((i) => `<li>${texte(i)}</li>`).join('')}</ul>\n</div>` })
  const sources = p.sourcesConditions.map(([libelle, url]) => `<a href="${url}" rel="nofollow noopener">${nom}, ${esc(libelle)}</a>`).join(lang === 'fr' ? ' ; ' : '; ')
  const s = t.sourcesPalmi
  return {
    path: `${BASE[lang]}${p.key}/`,
    crumb: `PALMI vs ${p.nom}`,
    title: p.title,
    description: p.description,
    kick: TEXTES_VS[lang].kick,
    h1: p.title,
    tete: esc(p.mention),
    sansPrix: true,
    lede: texte(p.enBref),
    resume: p.description,
    sansSous: true,
    ctas: ctas(lang),
    body: [
      { title: `PALMI ${lang === 'fr' ? 'et' : 'and'} ${nom}`, id: 'grille', body: `${table([t.fonction, 'PALMI', p.nom, t.sourceDe(p.nom)], p.grille, `PALMI, ${p.nom}`, { texte, classe: ' libre' })}\n<p class="vsnote">${esc(t.nonVerifie)}</p>` },
      { title: t.conditions, id: 'conditions', body: `${table([t.critere, 'PALMI', p.nom], p.conditions, t.conditions, { texte, classe: ' cond' })}\n<p class="vsnote">${t.sourcesConditions} ${sources}.</p>` },
      ...p.choix.map(liste),
      { title: s.titre, id: 'sources-palmi', body: `<p class="sub">${s.intro}</p>\n${table(s.head, s.rows, s.titre, { texte, classe: ' cond' })}` },
      agents(lang)
    ],
    faq: [{ titre: t.faqTitre, questions: p.faq.map((q) => ({ q: q.q, a: `<p>${texte(q.a)}</p>` })) }]
  }
}

/**
 * Index : une entrée par besoin (la question d'ouverture de la page qui y répond), puis une carte par comparatif
 * (titre « PALMI vs X », texte = meta description validée). Pas de page quasi identique par besoin.
 */
function index (lang) {
  const t = TEXTES_VS[lang].index
  const items = [...DATA[lang], ...LIBRES[lang]].map((p) => ({ title: `PALMI vs ${esc(p.nom)}`, text: esc(p.description), href: `${BASE[lang]}${p.slug ?? p.key}/` }))
  const besoins = BESOINS.map((k) => DATA[lang].find((p) => p.key === k))
  const liste = `<ul class="besoins">${besoins.map((p) => `<li><a href="${BASE[lang]}${p.slug}/">${esc(p.geo.q)}</a><span>PALMI vs ${esc(p.nom)}</span></li>`).join('')}</ul>`
  return {
    path: BASE[lang],
    crumb: t.crumb,
    pied: t.pied,
    menu: t.menu,
    title: t.title,
    description: t.description,
    kick: t.crumb,
    h1: t.h1,
    lede: t.lede,
    resume: t.description,
    body: [
      { title: t.besoinsTitre, id: 'besoins', body: liste },
      { title: t.sectionTitre, body: cards(items, lang) }
    ]
  }
}

/** Contenus par langue : l'index sous la clé `comparatifs`, chaque page sous sa clé. */
export function contenuVs (lang) {
  return {
    comparatifs: index(lang),
    ...Object.fromEntries(DATA[lang].map((p) => [p.key, contenu(p, lang)])),
    ...Object.fromEntries(LIBRES[lang].map((p) => [p.key, contenuLibre(p, lang)]))
  }
}

export const VS = { fr: contenuVs('fr'), en: contenuVs('en') }
