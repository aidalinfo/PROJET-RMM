// Génère docs/preuves/comparatifs/<date>/REVUE-HUMAINE.md : le tableau que le relecteur humain parcourt, une
// case à cocher par affirmation « exacte » ou « traduction » de PREUVES-LIGNE-A-LIGNE.md (FR et EN).
//
//   node tools/comparatifs/revue-humaine.mjs [dossier-des-preuves]   (défaut : celui du 2026-12-18)
//
// Aucune adresse publique n'est écrite ici : l'adresse de chaque page se déduit des chemins de site/vs.mjs
// (relative, `{{SITE_URL}}` étant remplacé à la réponse par serve.mjs) ; les adresses des sources viennent
// de PREUVES-LIGNE-A-LIGNE.md. Le script vérifie aussi que chaque phrase figure bien dans la page générée.
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const RACINE = fileURLToPath(new URL('../..', import.meta.url))
const DOSSIER = process.argv[2] ?? join(RACINE, 'docs/preuves/comparatifs/2026-12-18')
const LANDING = join(RACINE, 'apps/landing')

const { page, fileOf } = await import(join(LANDING, 'site/pages.mjs'))

const NOMS = { 'Tactical RMM': 'palmi-vs-tactical-rmm', TeamViewer: 'palmi-vs-teamviewer', MeshCentral: 'palmi-vs-meshcentral', RustDesk: 'palmi-vs-rustdesk', NinjaOne: 'palmi-vs-ninjaone' }
const LANGUES = { française: 'fr', anglaise: 'en' }

/** Chemin public de la page (relatif, sans domaine), tel que le site le sert. */
const chemin = (cle, lang) => page(cle)[lang].path

const norm = (s) => s
  .replace(/<\/(p|li|td|th|h\d|div|tr|dt|dd|summary|details|section)>/g, ' ').replace(/<br\s*\/?>/g, ' ').replace(/<[^>]+>/g, '')
  .replace(/&nbsp;|&#160;|&#xa0;|[\u00a0\u202f]/g, ' ').replace(/&mdash;|&#8212;/g, '—').replace(/&hellip;|&#8230;/g, '…')
  .replace(/&amp;/g, '&').replace(/&#39;|&#x27;|&apos;/g, "'").replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>')
  .replace(/\*\*/g, '').replace(/[’‘]/g, "'").replace(/[«»"“”]/g, '"').replace(/\s+/g, ' ').replace(/ ([,.;:!?)])/g, '$1').trim().toLowerCase()

/** Une phrase tronquée par « … » ou « ... » est retrouvée si chacun de ses tronçons figure dans la page. */
const contenue = (page, phrase) => norm(phrase).split(/\s*(?:…|\.{3})\s*/).filter(Boolean).every((t) => page.includes(t))

// Classement : prix, périmètres, traductions, puis le reste (priorité de relecture demandée par l'avocat).
const RE_PRIX = /(\d[\d  ,.]*\s?(€|\$|eur|usd|us\$))|\bprix\b|\bprice|\bpricing\b|\bgratuit|\bfree\b|tarif|\/ ?(mois|month|an|year)|per (device|agent|user|month)|par (appareil|utilisateur|mois)|sans frais|no licen[cs]e fee|supplément|additional charge/i
const RE_PERIMETRE = /\b(windows|linux|macos|android|ios|arm64|x64|x86_64|aarch64)\b|\b(appareils?|devices?|agents?|endpoints?|utilisateurs?|users?|clients?|sites?|organi[sz]ations?)\b.{0,40}\b(max|maximum|jusqu|up to|minimum|limite|limit|au moins|at least|\d+)|plateformes?|platforms?|périmètre|scope|hébergement|hosting|self-host|auto-héberg|cloud|saas|licen[cs]e|licence|open.source|AGPL|supported|pris en charge|prend en charge|compatible/i

function classe (r) {
  if (RE_PRIX.test(r.phrase)) return 1
  if (r.verdict === 'traduction') return 3
  if (RE_PERIMETRE.test(r.phrase)) return 2
  return 4
}
const LIBELLES = { 1: 'Prix et tarifs', 2: 'Périmètres (plateformes, hébergement, licence, limites)', 3: 'Traductions', 4: 'Autres affirmations' }

const brut = readFileSync(join(DOSSIER, 'PREUVES-LIGNE-A-LIGNE.md'), 'utf8').split('\n')
const lignes = []
let concurrent = null
let lang = null
for (const l of brut) {
  let m
  if ((m = /^## (.+)$/.exec(l)) && NOMS[m[1]]) { concurrent = m[1]; continue }
  if ((m = /^### .+ — version (française|anglaise)$/.exec(l))) { lang = LANGUES[m[1]]; continue }
  m = /^\| (\d+) \| (\w+) \| (.*?) \| (exact|traduction|partiel|absent) \| (.*) \| (.*) \|$/.exec(l)
  if (!m || !concurrent || !lang) continue
  if (m[4] !== 'exact' && m[4] !== 'traduction') continue
  const extraits = m[5].split('<br>').filter((e) => e.trim() !== '—').map((e) => {
    const x = /^« ?([\s\S]*?) ?» — `([^`]+)` ; ([^;]+?) ; ([^;]+?)(?: ; (.*))?$/.exec(e.trim())
    if (!x) throw new Error(`extrait illisible (${concurrent} ${lang} n° ${m[1]}) : ${e.slice(0, 80)}`)
    return { texte: x[1], fichier: x[2], url: x[3].trim(), date: x[4].trim(), offre: (x[5] ?? '').trim() }
  })
  lignes.push({ concurrent, lang, n: Number(m[1]), zone: m[2], phrase: m[3].trim(), verdict: m[4], extraits, suite: m[6] })
}

// Contrôle : la phrase est dans la page générée (sinon le texte a bougé depuis la relecture).
const hors = []
for (const r of lignes) {
  const cle = NOMS[r.concurrent]
  r.page = chemin(cle, r.lang)
  const html = readFileSync(join(LANDING, fileOf(cle, r.lang)), 'utf8')
  r.presente = contenue(norm(html), r.phrase)
  if (!r.presente) hors.push(r)
}

const esc = (s) => s.replace(/\|/g, '\\|').replace(/\n/g, ' ')
const ordre = [...lignes].sort((a, b) => classe(a) - classe(b) || a.concurrent.localeCompare(b.concurrent) || a.lang.localeCompare(b.lang) || a.n - b.n)

const compte = (f) => ordre.filter(f).length
const sortie = []
sortie.push('# Revue humaine des affirmations des comparatifs « PALMI vs X »')
sortie.push('')
sortie.push(`Fichier **généré** par \`tools/comparatifs/revue-humaine.mjs\` à partir de \`PREUVES-LIGNE-A-LIGNE.md\` : ne pas le modifier à la main, relancer le script. **${ordre.length} affirmations** (FR et EN) jugées « exact » (${compte((r) => r.verdict === 'exact')}) ou « traduction » (${compte((r) => r.verdict === 'traduction')}) par un agent d'IA : **aucune n'a été relue par un juriste**. Les affirmations « partiel », « absent », corrigées ou retirées ont fait l'objet d'une relecture à part (INDEX.md § 1).`)
sortie.push('')
sortie.push('**Comment relire.** Pour chaque ligne : lire la phrase telle qu\'elle est publiée, lire l\'extrait de la source, ouvrir l\'adresse et vérifier que l\'extrait **établit à lui seul** la phrase (et pas seulement un mot commun). Cocher `[x]` si c\'est le cas ; sinon laisser `[ ]` et noter le problème dans la colonne « Remarque ». Une traduction se juge sur le sens (aucun ajout, aucune promesse nouvelle), pas mot à mot.')
sortie.push('')
sortie.push('Colonnes : **Page** = chemin public (le domaine est celui du site servi : `{{SITE_URL}}` à la réponse) ; **Date** = date de capture de la source (création du PDF) ; **Offre** = offre ou version visée par la source. Les adresses des sources sont celles consultées le 18/12/2026.')
sortie.push('')
sortie.push('Ordre : prix, périmètres, traductions, puis le reste. Dans un groupe : concurrent, langue, numéro de ligne de `PREUVES-LIGNE-A-LIGNE.md` (colonne **N°**).')
sortie.push('')
sortie.push('| Groupe | Lignes |')
sortie.push('|---|---|')
for (const g of [1, 2, 3, 4]) sortie.push(`| ${LIBELLES[g]} | ${compte((r) => classe(r) === g)} |`)
sortie.push('')
if (hors.length) {
  sortie.push(`> ⚠ **${hors.length} phrase(s) ne sont pas retrouvées telles quelles dans la page générée** (phrase tronquée ou recomposée dans le tableau de preuves, ou texte modifié depuis la relecture : retrouver la phrase dans la page) : elles sont marquées « ⚠ non retrouvée telle quelle dans la page » ; les relire en priorité.`)
  sortie.push('')
}
let g = 0
let i = 0
for (const r of ordre) {
  const c = classe(r)
  if (c !== g) {
    g = c
    sortie.push(`## ${g}. ${LIBELLES[g]}`)
    sortie.push('')
    sortie.push('| Relu | N° | Page | Zone | Phrase | Extrait de la preuve | URL | Date | Offre | Remarque |')
    sortie.push('|---|---|---|---|---|---|---|---|---|---|')
  }
  i += 1
  const phrase = esc(r.phrase) + (r.presente ? '' : ' ⚠ non retrouvée telle quelle dans la page')
  const ext = r.extraits.map((e) => `« ${esc(e.texte)} » (\`${e.fichier}\`)`).join('<br>')
  const urls = [...new Set(r.extraits.map((e) => e.url))].join('<br>')
  const dates = [...new Set(r.extraits.map((e) => e.date))].join('<br>')
  const offres = [...new Set(r.extraits.map((e) => e.offre))].join('<br>')
  sortie.push(`| [ ] | ${r.n} | \`${r.page}\` (${r.lang.toUpperCase()}) | ${r.zone} | ${phrase}${r.verdict === 'traduction' ? ' *(traduction)*' : ''} | ${ext} | ${urls} | ${dates} | ${esc(offres)} |  |`)
}
sortie.push('')
sortie.push(`Total : ${i} lignes à relire.`)
sortie.push('')
writeFileSync(join(DOSSIER, 'REVUE-HUMAINE.md'), sortie.join('\n'))
console.error(`${ordre.length} lignes ; groupes : ${[1, 2, 3, 4].map((k) => compte((r) => classe(r) === k)).join(' / ')} ; ${hors.length} phrase(s) absente(s) de la page`)
