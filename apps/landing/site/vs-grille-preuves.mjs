// Section « Grille de fonctionnalités » de PREUVES-LIGNE-A-LIGNE.md (issue #267), construite depuis
// vs-grille.json. Utilisée par tools/comparatifs/grille-preuves.mjs (écriture) et tests/comparatifs.test.mjs
// (le fichier de preuves engagé doit être identique à ce que produit cette fonction). N'entre pas dans le site.
import { readFileSync } from 'node:fs'
import { GEO } from './vs-geo.mjs'
import { GRILLE, langueSource, LIGNES, nomLigne, precisionEnPlus, TEXTES_GRILLE } from './vs-grille.mjs'
import { VS_FR } from './vs-fr.mjs'

export const DEBUT = '<!-- grille:debut (généré par tools/comparatifs/grille-preuves.mjs, ne pas modifier à la main) -->'
export const FIN = '<!-- grille:fin -->'
const ANCRE = '## Récapitulatif des suites données'

/** Produits de la grille : PALMI, puis les comparatifs publiés, dans l'ordre de l'index. */
export const PRODUITS = [{ cle: 'palmi', nom: 'PALMI' }, ...VS_FR.map((p) => ({ cle: p.key, nom: p.nom }))]

/** Premier numéro des lignes de la grille (les lignes déjà relues vont jusqu'à 114) : FR impair, EN pair. */
export const PREMIER = 301

/** Numéro des lignes de la réponse d'ouverture (GEO) : FR 401, EN 402. */
export const PREMIER_GEO = 401

/** Extrait tel qu'écrit dans le tableau Markdown (espaces regroupés, barres verticales protégées). */
export const extraitMd = (x) => x.replace(/\s+/g, ' ').trim().replace(/\|/g, '\\|')


/**
 * Captures du dossier jamais citées par les lignes déjà relues : chemin sur le site PALMI (l'origine est celle des
 * autres captures PALMI : l'adresse du site n'est écrite qu'une fois, dans serve.mjs), date de création du PDF
 * (métadonnée CreationDate, convertie en heure de Paris), version examinée. Seule la grille les cite.
 */
const COMPLEMENT = {
  'palmi/p02-palmi-project-org-fonctionnalites.txt': { chemin: '/fonctionnalites/', date: '2026-12-18 09:32 CET (création du PDF)', offre: 'PALMI 0.17 (version examinée)' }
}

/**
 * Captures du 24/12/2026 (#388) : adresse et date lues dans le tableau du README de leur dossier.
 */
function metaCorrections () {
  const readme = readFileSync(new URL('../../../docs/preuves/comparatifs/2026-12-24/README.md', import.meta.url), 'utf8')
  return Object.fromEntries([...readme.matchAll(/^\| `(concurrents\/[^`]+)` \| (\S+) \| ([^|]+?) \|/gm)].map((m) => [`../2026-12-24/${m[1]}`, { url: m[2], date: m[3], offre: '' }]))
}

/** URL, date de capture et offre de chaque fichier, reprises des lignes déjà relues (hors section de la grille). */
export function metaFichiers (md) {
  const hors = md.replace(new RegExp(`${DEBUT.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}[\\s\\S]*?${FIN}\\n*`), '')
  const meta = {}
  for (const m of hors.matchAll(/» \u2014 `([^`]+)` ; ([^;<|]+?) ; ([^;<|]+?)(?: ; ([^<|]*?))?(?=<br>| \|)/g)) {
    if (!meta[m[1]]?.offre) meta[m[1]] = { url: m[2].trim(), date: m[3].trim(), offre: (m[4] ?? '').trim() }
  }
  const origine = new URL(Object.entries(meta).find(([f]) => f.startsWith('palmi/'))[1].url).origin
  for (const [f, { chemin, ...m }] of Object.entries(COMPLEMENT)) if (!meta[f]?.offre) meta[f] = { url: origine + chemin, ...m }
  return { ...meta, ...metaCorrections() }
}

/** Preuves d'une case dans une langue (PALMI : sources anglaises pour l'anglais). */
export const preuvesDe = (produit, c, lang) => (produit === 'palmi' && lang === 'en' ? c.preuvesEn : c.preuves) ?? []

/** Lignes de preuve d'un produit dans une langue. */
function lignes (p, lang, meta) {
  const etats = TEXTES_GRILLE[lang].etats
  const out = []
  LIGNES.forEach((l, i) => {
    const c = GRILLE[p.cle]?.[l.key]
    if (!c || (c.e === 'nv' && !c.precision)) return
    const n = PREMIER + 2 * i + (lang === 'en' ? 1 : 0)
    const col = lang === 'fr' ? `colonne ${p.nom}` : `${p.nom} column`
    const phrase = `${nomLigne(l, lang)} (${col}${c.e === 'info' ? '' : `, ${etats[c.e]}`}) : ${precisionEnPlus(c, lang) ? c.precision[lang] : c[lang]}`
    const ps = preuvesDe(p.cle, c, lang)
    const ext = ps.map((x) => {
      const m = meta[x.f]
      if (!m) throw new Error(`${p.nom}/${l.key} : fichier jamais cité dans les preuves relues (${x.f})`)
      return `« ${extraitMd(x.x)} » \u2014 \`${x.f}\` ; ${m.url} ; ${m.date}${m.offre ? ` ; ${m.offre}` : ''}`
    }).join('<br>')
    const verdict = ps.every((x) => langueSource(x.f) === lang) ? 'exact' : 'traduction'
    const suite = `grille (${c.verifie ? '#388' : '#267'}), relevé par un agent d'IA le ${c.verifie ?? '19/12/2026'}, à relire${c.remarque ? `<br>${extraitMd(c.remarque)}` : ''}`
    out.push(`| ${n} | grille | ${extraitMd(phrase)} | ${verdict} | ${ext} | ${suite} |`)
  })
  // question-réponse d'ouverture (GEO) : la réponse entière, prouvée par ses extraits
  const g = GEO[p.cle]?.[lang]
  if (g) {
    const ext = g.preuves.map((x) => {
      const m = meta[x.f]
      if (!m) throw new Error(`${p.nom}/geo : fichier jamais cité dans les preuves relues (${x.f})`)
      return `« ${extraitMd(x.x)} » \u2014 \`${x.f}\` ; ${m.url} ; ${m.date}${m.offre ? ` ; ${m.offre}` : ''}`
    }).join('<br>')
    const verdict = g.preuves.every((x) => langueSource(x.f) === lang) ? 'exact' : 'traduction'
    out.push(`| ${PREMIER_GEO + (lang === 'en' ? 1 : 0)} | geo | ${extraitMd(g.a)} | ${verdict} | ${ext} | ouverture GEO (#267), rédigée le 19/12/2026 d'après les pages du site, à relire |`)
  }
  return out
}

/** Texte complet de la section (balises comprises). */
export function texteSection (md) {
  const meta = metaFichiers(md)
  const s = [DEBUT, '## Grille de fonctionnalités (#267)', '',
    'Une ligne par case de la grille de chaque page comparative (et par réponse d\'ouverture, n° 401 et 402), sauf les cases « non vérifié » sans précision (aucune source consultée ne les établit : la page l\'écrit). Données : `apps/landing/site/vs-grille.json` ; extraits relevés le 19/12/2026 par des agents d\'IA dans les captures du 18/12/2026 de ce dossier, contrôlés par recherche de sous-chaîne (`tests/comparatifs.test.mjs`), **non relus par un juriste** ; les cases corrigées le 24/12/2026 (#388) viennent de `../2026-12-24/`. Une case « Non » n\'est admise que si la source écrit l\'absence. La colonne PALMI est la même sur les cinq pages : ses lignes sont vérifiées sur chacune. Phrase : « Fonction (colonne, état) : libellé affiché dans la case ».', '']
  for (const p of PRODUITS) {
    for (const [lang, mot] of [['fr', 'française'], ['en', 'anglaise']]) {
      s.push(`### ${p.nom} \u2014 grille, version ${mot}`, '', '| N° | Zone | Affirmation | Verdict | Extrait(s) exact(s) (fichier ; URL ; consultation ; offre/version) | Suite donnée |', '|---|---|---|---|---|---|', ...lignes(p, lang, meta), '')
    }
  }
  s.push(FIN)
  return s.join('\n')
}

/** Fichier de preuves avec la section de la grille à jour (insérée avant le récapitulatif la première fois). */
export function sectionPreuves (md) {
  const section = texteSection(md)
  const i = md.indexOf(DEBUT)
  if (i >= 0) {
    const j = md.indexOf(FIN, i)
    return md.slice(0, i) + section + md.slice(j + FIN.length)
  }
  const k = md.indexOf(ANCRE)
  if (k < 0) throw new Error(`« ${ANCRE} » introuvable`)
  return `${md.slice(0, k)}${section}\n\n${md.slice(k)}`
}
