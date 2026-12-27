// Manifeste du site (issue #178) : seule liste des pages, de leur place dans l'arborescence et de leurs
// liens. Il alimente le gabarit (menus, fil d'Ariane, pied), le plan du site (sitemap.xml et page HTML),
// llms.txt, les tests et les captures. Contenus : contenu-fr.mjs, puis contenu-en.mjs (miroir sous /en/).
import { FR } from './contenu-fr.mjs'
import { EN } from './contenu-en.mjs'
import { MAJ_DOCS, STRUCTURE_DOCS } from './docs-commun.mjs'
import { DOCS_EN } from './docs-en.mjs'
import { DOCS_FR } from './docs-fr.mjs'
import { MAJ_VS, VS, VS_KEYS } from './vs.mjs'

/**
 * Structure : clé, parent (fil d'Ariane), icône du sprite, trois fonctions voisines (« Autres fonctions ») et
 * pages liées MSP ou Sécurité (maillage),
 * `noindex` (404 : ni canonique ni sitemap), `final: false` (sans appel final), `maj` : date de la dernière
 * modification du contenu de la page (`<lastmod>` du sitemap), à relever à chaque retouche de son texte ;
 * à défaut, MAJ_SITE. Une date écrite ici, jamais l'horloge : le générateur reste reproductible.
 */
export const MAJ_SITE = '2026-12-13'

/** Mise en ligne du site (la date « en vigueur » de ses pages juridiques) : `datePublished` des pages sans date propre. */
export const PUBLIE_SITE = '2026-12-11'

/** Comparatifs (issue #212) : sous l'index `comparatifs`, avec les pages Tarifs (si elle existe), Hébergement et Fonctionnalités en « À lire aussi ». */
const VOIR_VS = [...(FR.tarifs ? ['tarifs'] : []), 'hebergement', 'fonctionnalites']
const COMPARATIFS = [
  { key: 'comparatifs', parent: 'accueil', icon: 'i-check-circle', vs: true, maj: MAJ_VS },
  ...VS_KEYS.map((key) => ({ key, parent: 'comparatifs', icon: 'i-check-circle', vs: true, maj: MAJ_VS, voir: VOIR_VS }))
]

const STRUCTURE = [
  { key: 'accueil', home: true, maj: '2026-12-17' },
  { key: 'fonctionnalites', parent: 'accueil', icon: 'i-inventory-2' },
  { key: 'inventaire', parent: 'fonctionnalites', icon: 'i-inventory-2', voisines: ['agent', 'deploiement-logiciels', 'correctifs-windows'], voir: ['msp'] },
  { key: 'agent', parent: 'fonctionnalites', icon: 'i-computer', voisines: ['inventaire', 'bureau-a-distance', 'deploiement-logiciels'], voir: ['securite'] },
  { key: 'bureau-a-distance', parent: 'fonctionnalites', icon: 'i-screen-share', voisines: ['terminal-a-distance', 'transfert-de-fichiers', 'journal-d-audit'], voir: ['securite', 'comparatifs'] },
  { key: 'terminal-a-distance', parent: 'fonctionnalites', icon: 'i-terminal', voisines: ['scripts', 'bureau-a-distance', 'journal-d-audit'], voir: ['securite'] },
  { key: 'transfert-de-fichiers', parent: 'fonctionnalites', icon: 'i-folder-open', voisines: ['bureau-a-distance', 'terminal-a-distance', 'scripts'], voir: ['securite'] },
  { key: 'scripts', parent: 'fonctionnalites', icon: 'i-terminal', voisines: ['taches-planifiees', 'terminal-a-distance', 'agents-ia'], voir: ['msp', 'comparatifs'] },
  { key: 'taches-planifiees', parent: 'fonctionnalites', icon: 'i-sync', voisines: ['scripts', 'fenetres-de-maintenance', 'deploiement-logiciels'], voir: ['msp'] },
  { key: 'deploiement-logiciels', parent: 'fonctionnalites', icon: 'i-rocket-launch', voisines: ['correctifs-windows', 'fenetres-de-maintenance', 'inventaire'], voir: ['msp', 'comparatifs'] },
  { key: 'correctifs-windows', parent: 'fonctionnalites', icon: 'i-system-update-alt', voisines: ['fenetres-de-maintenance', 'deploiement-logiciels', 'journaux-windows'], voir: ['msp', 'comparatifs'] },
  { key: 'fenetres-de-maintenance', parent: 'fonctionnalites', icon: 'i-policy', voisines: ['correctifs-windows', 'deploiement-logiciels', 'taches-planifiees'], voir: ['msp'] },
  { key: 'journaux-windows', parent: 'fonctionnalites', icon: 'i-receipt-long', voisines: ['correctifs-windows', 'terminal-a-distance', 'journal-d-audit'], voir: ['securite'] , maj: '2026-12-26' },
  { key: 'journal-d-audit', parent: 'fonctionnalites', icon: 'i-history', voisines: ['terminal-a-distance', 'bureau-a-distance', 'scripts'], voir: ['securite', 'msp'], maj: '2026-12-27' },
  { key: 'agents-ia', parent: 'fonctionnalites', icon: 'i-policy', voisines: ['scripts', 'journal-d-audit', 'inventaire'], voir: ['securite', 'comparatifs'] },
  { key: 'msp', parent: 'accueil', icon: 'i-apartment', voir: ['comparatifs'] },
  { key: 'securite', parent: 'accueil', icon: 'i-vpn-key', maj: '2026-12-17' },
  { key: 'open-source', parent: 'accueil', icon: 'i-check-circle', maj: '2026-12-17' },
  { key: 'hebergement', parent: 'accueil', icon: 'i-dns', maj: '2026-12-22' },
  { key: 'tarifs', parent: 'accueil', icon: 'i-receipt-long', maj: '2026-12-22', voir: ['comparatifs'] },
  { key: 'faq', parent: 'accueil', icon: 'i-check-circle', maj: '2026-12-22' },
  // documentation d'auto-hébergement (issue #211) : docs-commun.mjs, docs-fr.mjs, docs-en.mjs
  ...STRUCTURE_DOCS,
  ...COMPARATIFS,
  { key: 'plan', parent: 'accueil', icon: 'i-check-circle', maj: '2026-12-17' },
  { key: 'introuvable', noindex: true, final: false }
]

export const PAGES = STRUCTURE.map((s) => {
  const fr = FR[s.key] ?? DOCS_FR[s.key] ?? VS.fr[s.key]
  const en = EN[s.key] ?? DOCS_EN[s.key] ?? VS.en[s.key]
  if (!fr || !en) throw new Error(`page ${s.key} : contenu ${fr ? 'anglais' : 'français'} absent`)
  return { ...s, fr, en }
})

const BY_KEY = new Map(PAGES.map((p) => [p.key, p]))

/**
 * Dates d'une page (fraîcheur, GEO #270) : `modifiee` est sa date de dernière modification (`maj`, à défaut
 * MAJ_SITE), `publiee` celle de sa mise en ligne (documentation : MAJ_DOCS ; sinon PUBLIE_SITE), ramenée à
 * `modifiee` si celle-ci est antérieure. Écrites dans le manifeste, jamais lues sur l'horloge : le générateur reste reproductible.
 */
export function datesPage (p) {
  const modifiee = p.maj ?? MAJ_SITE
  const publiee = p.doc ? MAJ_DOCS : PUBLIE_SITE
  return { publiee: publiee < modifiee ? publiee : modifiee, modifiee }
}

/** Date de modification la plus récente du site : « mis à jour le » de llms.txt. */
export const majRecente = () => PAGES.filter((p) => !p.noindex).map((p) => p.maj ?? MAJ_SITE).sort().at(-1)

/** Page par clé (erreur si la clé n'existe pas : un lien interne mort ne passe pas la génération). */
export function page (key) {
  const p = BY_KEY.get(key)
  if (!p) throw new Error(`page inconnue : ${key}`)
  return p
}

/** Toutes les pages, dans l'ordre du manifeste. */
export const pages = () => PAGES

/** Fichier HTML d'une page, relatif à la racine publique. */
export function fileOf (key, lang) {
  if (key === 'introuvable') return lang === 'fr' ? '404.html' : 'en/404.html'
  return `${page(key)[lang].path.slice(1)}index.html`
}
