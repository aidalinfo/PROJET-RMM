// Grille de fonctionnalités des comparatifs « PALMI vs X » (issue #267) : une ligne par fonction, une case par
// produit, lisible d'un coup d'œil, puis un bloc « Conditions » en texte et le détail de chaque ligne avec ses
// sources. Les cases viennent de vs-grille.json ; chacune (sauf « non vérifié ») porte ses extraits de sources,
// recopiés mot pour mot des captures de docs/preuves/comparatifs/ (dossiers du 18/12, du 19/12 et du 24/12/2026).
// Une case relue après la revue d'ensemble porte sa propre date (`verifie`, #388), affichée dessous ; une case
// « non vérifié » peut dire ce qu'une source établit malgré tout (`precision`, avec ses extraits).
// tools/comparatifs/grille-preuves.mjs en écrit la section « Grille » de PREUVES-LIGNE-A-LIGNE.md ;
// tests/comparatifs.test.mjs vérifie chaque extrait dans son fichier et l'accord du fichier de preuves avec ces
// données. Une case sans extrait s'affiche « Non vérifié », jamais « Non ».
//
// Présentation (consignes de design de #267) : pictos de 20 px toujours suivis d'un mot ; « Non » en gris, sans
// fond ni rouge, des deux côtés ; légende au-dessus de la grille avec la date de vérification ; quatre groupes,
// mêmes lignes dans le même ordre sur les cinq pages ; colonne PALMI sur fond lavande ; aucun score.
import { readFileSync } from 'node:fs'
import { esc } from './composants.mjs'
import { EN } from './contenu-en.mjs'
import { FR } from './contenu-fr.mjs'
import { prixDans } from './tarifs.mjs'

// Pages de fonction lues dans les contenus (pas dans pages.mjs, qui importe vs.mjs : cycle d'import).
const page = (k) => ({ fr: FR[k], en: EN[k] })

/** Données de la grille : `palmi` (colonne commune) et une entrée par comparatif (clé de la page). */
const BRUTE = JSON.parse(readFileSync(new URL('./vs-grille.json', import.meta.url), 'utf8'))
/** Grille lue du JSON, les jetons de prix PALMI remplacés par la grille de tarifs.mjs. */
export const GRILLE = Object.fromEntries(Object.entries(BRUTE).map(([cle, cases]) => [cle, Object.fromEntries(Object.entries(cases).map(([k, c]) => [k, { ...c, fr: prixDans(c.fr, 'fr'), en: prixDans(c.en, 'en') }]))]))

/** Date de vérification des sources affichée sur les pages (revue du 19/12/2026, #267). */
export const VERIFIE_LE = '19/12/2026'

/** États d'une case. `info` : case de texte (bloc Conditions), sans picto. */
export const ETATS = ['oui', 'partiel', 'non', 'nv', 'info']

/**
 * Lignes de la grille, par groupe : les 13 fonctions du menu Fonctionnalités, plus la supervision, que PALMI n'a
 * pas (une ligne où le concurrent fait mieux reste à sa place). `page` : page de fonction de PALMI (le libellé de
 * la ligne en est le nom de menu et y mène).
 */
export const GROUPES = [
  { key: 'parc', fr: 'Parc et inventaire', en: 'Fleet and inventory', lignes: [{ key: 'inventaire', page: 'inventaire' }, { key: 'agent', page: 'agent' }, { key: 'supervision', fr: 'Supervision et alertes', en: 'Monitoring and alerts' }] },
  { key: 'main', fr: 'Prise en main', en: 'Remote control', lignes: [{ key: 'bureau', page: 'bureau-a-distance' }, { key: 'terminal', page: 'terminal-a-distance' }, { key: 'fichiers', page: 'transfert-de-fichiers' }] },
  { key: 'auto', fr: 'Automatisation', en: 'Automation', lignes: [{ key: 'scripts', page: 'scripts' }, { key: 'taches', page: 'taches-planifiees' }, { key: 'deploiement', page: 'deploiement-logiciels' }, { key: 'correctifs', page: 'correctifs-windows' }, { key: 'maintenance', page: 'fenetres-de-maintenance' }, { key: 'ia', page: 'agents-ia' }] },
  { key: 'secu', fr: 'Sécurité et audit', en: 'Security and audit', lignes: [{ key: 'journaux', page: 'journaux-windows' }, { key: 'audit', page: 'journal-d-audit' }] }
]

/** Bloc « Conditions », en texte sous la grille (mêmes lignes, même ordre sur toutes les pages). */
export const CONDITIONS = [
  { key: 'licence', fr: 'Licence', en: 'License' },
  { key: 'autoheb', fr: 'Auto-hébergement', en: 'Self-hosting' },
  { key: 'france', fr: 'Offre hébergée en France', en: 'Hosted offer in France' },
  { key: 'prix', fr: 'Prix', en: 'Price' },
  { key: 'plateformes', fr: 'Systèmes administrés', en: 'Managed systems' }
]

/** Toutes les lignes, dans l'ordre d'affichage (grille, puis conditions). */
export const LIGNES = [...GROUPES.flatMap((g) => g.lignes), ...CONDITIONS]

/** Nom d'une ligne : nom de menu de la page de fonction, sinon le libellé écrit ici. */
export const nomLigne = (l, lang) => (l.page ? page(l.page)[lang].crumb : l[lang])

const T = {
  fr: {
    titre: (x) => `PALMI et ${x}, fonction par fonction`,
    intro: 'Chaque case renvoie à une page publique de l\'éditeur ou de PALMI. Quand aucune source consultée ne l\'établit, la case indique « Non vérifié » : cela ne veut pas dire que la fonction manque.',
    fonction: 'Fonction',
    legende: 'Légende',
    verifie: `Sources vérifiées le ${VERIFIE_LE}`,
    etats: { oui: 'Oui', partiel: 'Partiel', non: 'Non', nv: 'Non vérifié', info: '' },
    note: (n) => `source ${n}`,
    relu: (d) => `Relu le ${d}`,
    sauf: (d) => `, sauf les cases datées du ${d}`,
    conditions: 'Conditions',
    prix: `Prix hors taxes quand la source le précise, consultés le ${VERIFIE_LE}.`,
    verdict: 'Lequel choisir ?',
    choisirPalmi: 'Choisir PALMI si…',
    choisirX: (x) => `Choisir ${x} si…`,
    affiliation: 'Pulse myIT n\'est affilié à aucun des éditeurs cités.',
    details: 'Détails et sources de la grille',
    detailsIntro: 'Pour chaque ligne : ce que fait chaque produit, et le passage de la source qui l\'établit.'
  },
  en: {
    titre: (x) => `PALMI and ${x}, feature by feature`,
    intro: 'Each cell points to a public page from the vendor or from PALMI. When no source checked establishes it, the cell reads "Not verified": this does not mean the feature is missing.',
    fonction: 'Feature',
    legende: 'Key',
    verifie: `Sources checked on ${VERIFIE_LE}`,
    etats: { oui: 'Yes', partiel: 'Partial', non: 'No', nv: 'Not verified', info: '' },
    note: (n) => `source ${n}`,
    relu: (d) => `Rechecked on ${d}`,
    sauf: (d) => `, except the cells dated ${d}`,
    conditions: 'Terms',
    prix: `Prices excluding tax where the source says so, checked on ${VERIFIE_LE}.`,
    verdict: 'Which one to choose?',
    choisirPalmi: 'Choose PALMI if…',
    choisirX: (x) => `Choose ${x} if…`,
    affiliation: 'Pulse myIT is not affiliated with any of the vendors mentioned.',
    details: 'Grid details and sources',
    detailsIntro: 'For each row: what each product does, and the passage of the source that establishes it.'
  }
}
export const TEXTES_GRILLE = T

/** Symboles des quatre états, ajoutés au sprite icones.svg par generer.mjs (tracés pour PALMI). */
export const SYMBOLES_ETATS = [
  '<symbol id="i-etat-oui" viewBox="0 0 24 24"><path fill="currentColor" d="M9.55 17.65 4.15 12.25l1.4-1.4 4 4 8.9-8.9 1.4 1.4z"/></symbol>',
  '<symbol id="i-etat-partiel" viewBox="0 0 24 24"><path fill="currentColor" fill-rule="evenodd" d="M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zm0 2a7 7 0 0 1 0 14z"/></symbol>',
  '<symbol id="i-etat-non" viewBox="0 0 24 24"><path fill="currentColor" d="M5 11h14v2H5z"/></symbol>',
  '<symbol id="i-etat-nv" viewBox="0 0 24 24"><path fill="currentColor" d="M11 19h2v-2h-2zm1-15a4.5 4.5 0 0 0-4.5 4.5h2a2.5 2.5 0 1 1 3.4 2.33A2.6 2.6 0 0 0 11 13.3V15h2v-1.7c0-.24.15-.46.38-.55A4.5 4.5 0 0 0 12 4z"/></symbol>'
]

/** Case d'un produit pour une ligne (absente = non vérifié). */
export function caseDe (produit, ligne) {
  return GRILLE[produit]?.[ligne] ?? { e: 'nv', fr: '', en: '', preuves: [] }
}

/** Preuves d'une case dans une langue (PALMI : sources anglaises pour l'anglais). */
export const preuvesDe = (produit, c, lang) => (produit === 'palmi' && lang === 'en' ? c.preuvesEn : c.preuves) ?? []

/** Libellé d'une ligne, lien vers la page de fonction quand elle existe. */
const th = (l, lang) => (l.page ? `<a href="${page(l.page)[lang].path}">${esc(nomLigne(l, lang))}</a>` : esc(nomLigne(l, lang)))

/** Picto (20 px, masqué aux lecteurs d'écran) et mot d'état, toujours ensemble. */
const pastille = (e, lang) => `<span class="etat ${e}"><svg class="ic" aria-hidden="true"><use href="/icones.svg#i-etat-${e}"/></svg>${T[lang].etats[e]}</span>`

/** Légende sur une ligne, au-dessus de la grille, avec la date de vérification des sources. */
function legende (cle, lang) {
  const t = T[lang]
  const dates = [...new Set(Object.values(GRILLE[cle] ?? {}).map((c) => c.verifie).filter(Boolean))]
  const sauf = dates.length ? t.sauf(dates.join(', ')) : ''
  return `<div class="legende"><ul aria-label="${t.legende}">${['oui', 'partiel', 'non', 'nv'].map((e) => `<li>${pastille(e, lang)}</li>`).join('')}</ul><p>${t.verifie}${sauf}</p></div>`
}

/**
 * Numéros de note : un par ligne dont la case du concurrent est « Oui » ou « Partiel » (elle renvoie à sa source,
 * dans les détails), dans l'ordre de la grille.
 */
export function notes (cle) {
  const out = new Map()
  for (const l of GROUPES.flatMap((g) => g.lignes)) {
    const c = caseDe(cle, l.key)
    if ((c.e === 'oui' || c.e === 'partiel') && c.preuves?.length) out.set(l.key, out.size + 1)
  }
  return out
}

/** Vrai si la précision d'une case apporte autre chose que son libellé (sinon on ne l'écrit pas deux fois). */
export const precisionEnPlus = (c, lang) => Boolean(c.precision) && !c[lang].toLowerCase().includes(c.precision[lang].toLowerCase())

/** Date propre d'une case relue après la revue d'ensemble. */
const relu = (c, lang) => (c.verifie ? ` <span class="relu">${T[lang].relu(c.verifie)}</span>` : '')

/** Case de la grille : picto et mot ; « Partiel » porte sa précision dessous ; nom accessible « Partiel : … ». */
function cellule (c, lang, n, cle) {
  const texte = c.e === 'partiel' ? c[lang] : c.precision?.[lang]
  const prec = texte ? `<span class="sr"> : </span><span class="prec">${esc(texte)}</span>` : ''
  const ref = n ? `<a class="ref" href="#src-${cle}-${n}" aria-label="${T[lang].note(n)}">${n}</a>` : ''
  return `<td class="g-${c.e}">${pastille(c.e, lang)}${ref}${prec}${relu(c, lang)}</td>`
}

/** Grille d'un comparatif : en-tête collant « Fonction | PALMI | X », un groupe par `tbody`. */
export function grille (cle, nom, lang) {
  const t = T[lang]
  const n = notes(cle)
  const corps = GROUPES.map((g) => `<tbody>
<tr class="groupe"><th colspan="3" scope="colgroup">${g[lang]}</th></tr>
${g.lignes.map((l) => `<tr><th scope="row">${th(l, lang)}</th>${cellule(caseDe('palmi', l.key), lang, 0, cle)}${cellule(caseDe(cle, l.key), lang, n.get(l.key), cle)}</tr>`).join('\n')}
</tbody>`).join('\n')
  return `${legende(cle, lang)}
<table class="grille"><caption class="sr">${esc(t.titre(nom))}</caption>
<colgroup><col class="c-nom"><col class="c-palmi"><col class="c-x"></colgroup>
<thead><tr><th scope="col">${t.fonction}</th><th scope="col" class="palmi"><img src="/palmi-tuile.svg" alt="" width="20" height="20">PALMI</th><th scope="col">${esc(nom)}</th></tr></thead>
${corps}
</table>`
}

/** Bloc « Conditions » : licence, auto-hébergement, hébergement en France, prix, systèmes, en texte. */
export function conditions (cle, nom, lang, meta) {
  const t = T[lang]
  const texte = (c) => (c[lang] ? esc(c[lang]) : t.etats.nv)
  // le bloc n'a pas de détails : une case relue (#388) porte ici sa date et ses sources
  const relue = (c) => (c.verifie ? `${relu(c, lang)}<ul class="sources">${c.preuves.map((s) => source(s, meta, lang)).join('')}</ul>` : '')
  const lignes = CONDITIONS.map((l) => `<tr><th scope="row">${esc(l[lang])}</th><td data-label="PALMI">${texte(caseDe('palmi', l.key))}</td><td data-label="${esc(nom)}">${texte(caseDe(cle, l.key))}${relue(caseDe(cle, l.key))}</td></tr>`).join('\n')
  return `<h3 class="cond-titre">${t.conditions}</h3>
<table class="tbl vs cond"><caption class="sr">${t.conditions}</caption>
<thead><tr><th scope="col">${t.conditions}</th><th scope="col">PALMI</th><th scope="col">${esc(nom)}</th></tr></thead>
<tbody>
${lignes}
</tbody></table>
<p class="vsnote">${t.prix}</p>`
}

/** Section « grille » d'une page comparative : légende, grille, conditions. */
export function sectionGrille (cle, nom, lang, meta) {
  return { title: esc(T[lang].titre(nom)), intro: T[lang].intro, id: 'grille', body: `${grille(cle, nom, lang)}\n${conditions(cle, nom, lang, meta)}` }
}

/** Langue d'une source : pages PALMI en français (palmi/), pages TeamViewer en français (c05, c06), sinon anglais. */
export const langueSource = (f) => (/^palmi\/|^concurrents\/c0[56]-/.test(f) ? 'fr' : 'en')

/**
 * Une source et le passage cité. Page d'un concurrent : son adresse, lien sortant. Page de PALMI : son chemin sur
 * ce site (l'adresse du site n'est jamais écrite, le chemin suffit). Une citation dans l'autre langue le dit
 * (`lang`).
 */
function source (x, meta, lang) {
  const u = meta[x.f]?.url ?? ''
  const palmi = /^palmi(-en)?\//.test(x.f)
  const chemin = u && palmi ? new URL(u).pathname : ''
  const lien = !u ? '' : palmi ? `<a href="${chemin}">${chemin}</a> : ` : `<a href="${esc(u)}" rel="nofollow noopener">${esc(u)}</a> : `
  const l = langueSource(x.f)
  return `<li>${lien}<q${l !== lang ? ` lang="${l}"` : ''}>${esc(x.x.replace(/\s+/g, ' ').trim())}</q></li>`
}

/**
 * Détails de la grille, un `<details>` ouvert par groupe (style des questions du site) : pour chaque ligne, la
 * case de PALMI et celle du concurrent, chacune avec les passages de ses sources. Les notes numérotées de la
 * grille pointent ici. Tout est dans le HTML servi, lisible sans script ni clic.
 */
export function details (cle, nom, lang, meta) {
  const t = T[lang]
  const n = notes(cle)
  const bloc = (prod, produit, c, id) => {
    const ps = preuvesDe(produit, c, lang)
    return `<div class="det-case"${id ? ` id="${id}"` : ''}><p><strong>${prod}</strong> ${pastille(c.e, lang)}${c[lang] ? ` ${esc(c[lang])}` : ''}${precisionEnPlus(c, lang) ? ` ${esc(c.precision[lang])}` : ''}${relu(c, lang)}</p>${ps.length ? `<ul class="sources">${ps.map((s) => source(s, meta, lang)).join('')}</ul>` : ''}</div>`
  }
  const ligne = (l) => {
    const num = n.get(l.key)
    return `<div class="det-ligne"><h4>${num ? `<span class="num">${num}</span> ` : ''}${esc(nomLigne(l, lang))}</h4>
${bloc('PALMI', 'palmi', caseDe('palmi', l.key))}
${bloc(esc(nom), cle, caseDe(cle, l.key), num ? `src-${cle}-${num}` : '')}</div>`
  }
  const groupes = GROUPES.map((g) => `<details open><summary><h3>${g[lang]}</h3></summary><div>
${g.lignes.map(ligne).join('\n')}
</div></details>`).join('\n')
  return { title: t.details, intro: t.detailsIntro, id: 'details', body: `<div class="qa det">\n${groupes}\n</div>` }
}
