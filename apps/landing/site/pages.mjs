// Manifeste du site (issue #178) : seule liste des pages, de leur place dans l'arborescence et de leurs
// liens. Il alimente le gabarit (menus, fil d'Ariane, pied), le plan du site (sitemap.xml et page HTML),
// llms.txt, les tests et les captures. Contenus : contenu-fr.mjs, puis contenu-en.mjs (miroir sous /en/).
import { FR } from './contenu-fr.mjs'
import { EN } from './contenu-en.mjs'
import { STRUCTURE_DOCS } from './docs-commun.mjs'
import { DOCS_EN } from './docs-en.mjs'
import { DOCS_FR } from './docs-fr.mjs'

/**
 * Structure : clé, parent (fil d'Ariane), icône du sprite, trois fonctions voisines (« Autres fonctions ») et
 * pages liées MSP ou Sécurité (maillage),
 * `noindex` (404 : ni canonique ni sitemap), `final: false` (sans appel final), `maj` : date de la dernière
 * modification du contenu de la page (`<lastmod>` du sitemap), à relever à chaque retouche de son texte ;
 * à défaut, MAJ_SITE. Une date écrite ici, jamais l'horloge : le générateur reste reproductible.
 */
export const MAJ_SITE = '2026-12-13'

const STRUCTURE = [
  { key: 'accueil', home: true, maj: '2026-12-17' },
  { key: 'fonctionnalites', parent: 'accueil', icon: 'i-inventory-2' },
  { key: 'inventaire', parent: 'fonctionnalites', icon: 'i-inventory-2', voisines: ['agent', 'deploiement-logiciels', 'correctifs-windows'], voir: ['msp'] },
  { key: 'agent', parent: 'fonctionnalites', icon: 'i-computer', voisines: ['inventaire', 'bureau-a-distance', 'deploiement-logiciels'], voir: ['securite'] },
  { key: 'bureau-a-distance', parent: 'fonctionnalites', icon: 'i-screen-share', voisines: ['terminal-a-distance', 'transfert-de-fichiers', 'journal-d-audit'], voir: ['securite'] },
  { key: 'terminal-a-distance', parent: 'fonctionnalites', icon: 'i-terminal', voisines: ['scripts', 'bureau-a-distance', 'journal-d-audit'], voir: ['securite'] },
  { key: 'transfert-de-fichiers', parent: 'fonctionnalites', icon: 'i-folder-open', voisines: ['bureau-a-distance', 'terminal-a-distance', 'scripts'], voir: ['securite'] },
  { key: 'scripts', parent: 'fonctionnalites', icon: 'i-terminal', voisines: ['taches-planifiees', 'terminal-a-distance', 'agents-ia'], voir: ['msp'] },
  { key: 'taches-planifiees', parent: 'fonctionnalites', icon: 'i-sync', voisines: ['scripts', 'fenetres-de-maintenance', 'deploiement-logiciels'], voir: ['msp'] },
  { key: 'deploiement-logiciels', parent: 'fonctionnalites', icon: 'i-rocket-launch', voisines: ['correctifs-windows', 'fenetres-de-maintenance', 'inventaire'], voir: ['msp'] },
  { key: 'correctifs-windows', parent: 'fonctionnalites', icon: 'i-system-update-alt', voisines: ['fenetres-de-maintenance', 'deploiement-logiciels', 'journaux-windows'], voir: ['msp'] },
  { key: 'fenetres-de-maintenance', parent: 'fonctionnalites', icon: 'i-policy', voisines: ['correctifs-windows', 'deploiement-logiciels', 'taches-planifiees'], voir: ['msp'] },
  { key: 'journaux-windows', parent: 'fonctionnalites', icon: 'i-receipt-long', voisines: ['correctifs-windows', 'terminal-a-distance', 'journal-d-audit'], voir: ['securite'] },
  { key: 'journal-d-audit', parent: 'fonctionnalites', icon: 'i-history', voisines: ['terminal-a-distance', 'bureau-a-distance', 'scripts'], voir: ['securite', 'msp'] },
  { key: 'agents-ia', parent: 'fonctionnalites', icon: 'i-policy', voisines: ['scripts', 'journal-d-audit', 'inventaire'], voir: ['securite'] },
  { key: 'msp', parent: 'accueil', icon: 'i-apartment' },
  { key: 'securite', parent: 'accueil', icon: 'i-vpn-key', maj: '2026-12-17' },
  { key: 'open-source', parent: 'accueil', icon: 'i-check-circle', maj: '2026-12-17' },
  { key: 'hebergement', parent: 'accueil', icon: 'i-dns', maj: '2026-12-17' },
  { key: 'tarifs', parent: 'accueil', icon: 'i-receipt-long', maj: '2026-12-17' },
  { key: 'faq', parent: 'accueil', icon: 'i-check-circle', maj: '2026-12-17' },
  // documentation d'auto-hébergement (issue #211) : docs-commun.mjs, docs-fr.mjs, docs-en.mjs
  ...STRUCTURE_DOCS,
  { key: 'plan', parent: 'accueil', icon: 'i-check-circle', maj: '2026-12-17' },
  { key: 'introuvable', noindex: true, final: false }
]

export const PAGES = STRUCTURE.map((s) => {
  const fr = FR[s.key] ?? DOCS_FR[s.key]
  const en = EN[s.key] ?? DOCS_EN[s.key]
  if (!fr || !en) throw new Error(`page ${s.key} : contenu ${fr ? 'anglais' : 'français'} absent`)
  return { ...s, fr, en }
})

const BY_KEY = new Map(PAGES.map((p) => [p.key, p]))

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
