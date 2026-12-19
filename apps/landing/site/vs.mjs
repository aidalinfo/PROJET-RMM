// Comparatifs « PALMI vs X » (issue #212) : cinq pages en français et en anglais, plus un index par langue.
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

/** Date de la dernière modification du contenu (`<lastmod>` du sitemap) : écrite ici, jamais l'horloge. */
export const MAJ_VS = '2026-12-17'

/** Clés des pages comparatives, dans l'ordre de l'index. */
export const VS_KEYS = VS_FR.map((p) => p.key)

const BASE = { fr: '/comparatifs/', en: '/en/compare/' }
const SOURCES = { fr: FR, en: EN }
const DOCS = { fr: DOCS_FR, en: DOCS_EN }
const DATA = { fr: VS_FR, en: VS_EN }

const TEXTES_VS = {
  fr: {
    kick: 'Comparatif',
    attente: 'Demander à rejoindre la liste d\'attente SaaS',
    installer: 'Installer PALMI chez soi',
    index: {
      crumb: 'Comparatifs',
      pied: 'Comparatifs',
      menu: 'Comparatifs',
      title: 'Comparatifs PALMI : face à Tactical RMM, TeamViewer, MeshCentral, RustDesk, et NinjaOne',
      description: 'Cinq comparatifs de PALMI (AGPL-3.0) avec d\'autres outils de gestion de parc et de prise en main à distance, sources et date de vérification à l\'appui.',
      h1: 'PALMI face aux autres outils.',
      lede: 'Cinq comparatifs entre PALMI et Tactical RMM, TeamViewer, MeshCentral, RustDesk, et NinjaOne. Chaque page cite ses sources et la date de leur vérification.',
      sectionTitre: 'Quel comparatif lire ?'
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
      title: 'PALMI comparisons: Tactical RMM, TeamViewer, MeshCentral, RustDesk, and NinjaOne',
      description: 'Five comparisons of PALMI (AGPL-3.0) with other fleet management and remote control tools, with sources and verification dates.',
      h1: 'PALMI next to other tools.',
      lede: 'Five comparisons between PALMI and Tactical RMM, TeamViewer, MeshCentral, RustDesk, and NinjaOne. Each page cites its sources and the date they were checked.',
      sectionTitre: 'Which comparison to read?'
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

/** Tableau : étiquette de colonne sur chaque cellule (lue par le CSS quand le tableau s'empile au téléphone). */
function table (head, rows, caption) {
  const cell = (c, i) => `<td data-label="${esc(head[i])}">${inline(c)}</td>`
  return `<div class="tbl-scroll"><table class="tbl vs"><caption class="sr">${esc(caption)}</caption>
<thead><tr>${head.map((h) => `<th scope="col">${inline(h)}</th>`).join('')}</tr></thead>
<tbody>
${rows.map(([first, ...rest]) => `<tr><th scope="row">${inline(first)}</th>${rest.map((c, i) => cell(c, i + 1)).join('')}</tr>`).join('\n')}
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

/** Contenu d'une page comparative pour le manifeste (même forme que les autres pages du site). */
function contenu (p, lang) {
  return {
    path: `${BASE[lang]}${p.slug}/`,
    crumb: `PALMI vs ${p.nom}`,
    title: p.title,
    description: p.description,
    kick: TEXTES_VS[lang].kick,
    h1: p.h1,
    lede: inline(p.enBref),
    ledeNote: inline(`*${p.statut}*`),
    resume: p.description,
    sansSous: true,
    ctas: ctas(lang),
    body: [...p.sections.map((s) => ({ title: s.title, palmi: /^(Quand choisir PALMI|When to choose PALMI)/.test(s.title), body: blocks(s) })), agents(lang)],
    faq: [{ titre: p.faqTitle, questions: p.faq.map((q) => ({ q: q.q, a: q.a.map((l) => `<p>${inline(l)}</p>`).join('') })) }],
    note: inline(`*${p.note}*`)
  }
}

/** Index : une carte par comparatif (titre « PALMI vs X », texte = meta description validée). */
function index (lang) {
  const t = TEXTES_VS[lang].index
  const items = DATA[lang].map((p) => ({ title: `PALMI vs ${esc(p.nom)}`, text: esc(p.description), href: `${BASE[lang]}${p.slug}/` }))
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
    body: [{ title: t.sectionTitre, body: cards(items, lang) }]
  }
}

/** Contenus par langue : l'index sous la clé `comparatifs`, chaque page sous sa clé. */
export function contenuVs (lang) {
  return { comparatifs: index(lang), ...Object.fromEntries(DATA[lang].map((p) => [p.key, contenu(p, lang)])) }
}

export const VS = { fr: contenuVs('fr'), en: contenuVs('en') }
