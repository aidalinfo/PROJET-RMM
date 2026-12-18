// Navigation du site (issue #237) : SOURCE UNIQUE de l'en-tête et du tiroir mobile, en français et en anglais.
// Spécification de la designeuse (Moussette, 18/12/2026, « nouvelle barre de navigation v1 ») : cinq entrées,
// Produit en méga-menu à trois colonnes avec encart, trois menus simples, un lien direct. Les chemins viennent du
// manifeste (`pages.mjs`), les liens sortants de `LIENS` : aucune adresse écrite en dur ici.
//
//   Produit      méga-menu : Accès à distance, Automatiser, Voir et tracer + encart (vue d'ensemble, Sécurité,
//                Fenêtres de maintenance) ; l'entrée reste un lien vers /fonctionnalites/ sans script
//   Solutions    menu simple : MSP, auto-hébergement, PALMI Cloud (liste d'attente), open source
//   Comparer     menu simple ; MASQUÉ tant que les comparatifs (#215, issue #212) ne sont pas au manifeste
//   Ressources   menu simple : documentation (quatre étapes), FAQ, code source, contribuer, plan du site
//   Tarifs       lien direct
// Les sous-titres d'une ligne sont ceux de la maquette : des faits déjà publiés sur les pages concernées.
import { PAGES, page } from './pages.mjs'
import { LIENS, TEXTES } from './textes.mjs'

const has = (key) => PAGES.some((p) => p.key === key)
const children = (key) => PAGES.filter((p) => p.parent === key)

/** Textes propres aux menus ; les libellés de page viennent du manifeste. */
const TX = {
  fr: {
    produit: 'Produit', solutions: 'Solutions', comparer: 'Comparer', ressources: 'Ressources',
    colonnes: ['Accès à distance', 'Automatiser', 'Voir et tracer'],
    encart: { kick: 'Vue d’ensemble', texte: 'Toutes les fonctions, incluses, sans option payante.', bouton: 'Voir les fonctionnalités' },
    securite: 'Sécurité et cloisonnement', maintenance: 'Fenêtres de maintenance',
    descs: {
      'bureau-a-distance': 'Prendre la main sur un poste', 'terminal-a-distance': 'PowerShell, Bash, sans VPN', 'transfert-de-fichiers': 'Envoyer et récupérer', agent: 'Windows, Linux, macOS, Android',
      scripts: 'Sur un poste ou tout un groupe', 'taches-planifiees': 'Avec rattrapage', 'deploiement-logiciels': 'MSI, EXE, winget, .deb, .rpm', 'correctifs-windows': 'Avec fenêtres de maintenance',
      inventaire: 'Matériel et logiciels', 'journaux-windows': 'Sans se connecter au poste', 'journal-d-audit': 'Qui, quoi, sur quel appareil', 'agents-ia': 'Connecteur MCP'
    },
    solutionsItems: { msp: 'Prestataires et MSP', hebergement: 'Auto-hébergement (gratuit)', cloud: 'PALMI Cloud (liste d’attente)', 'open-source': 'Open source' },
    docTitre: 'Documentation', toutDoc: 'Toute la documentation', docs: { 'doc-installation': 'Installer', 'doc-appareil': 'Ajouter un appareil', 'doc-masse': 'Déploiement en masse', 'doc-depannage': 'Dépannage' },
    tousComparatifs: 'Tous les comparatifs'
  },
  en: {
    produit: 'Product', solutions: 'Solutions', comparer: 'Compare', ressources: 'Resources',
    colonnes: ['Remote access', 'Automate', 'See and trace'],
    encart: { kick: 'Overview', texte: 'Every feature included, no paid add-ons.', bouton: 'See the features' },
    securite: 'Security and isolation', maintenance: 'Maintenance windows',
    descs: {
      'bureau-a-distance': 'Take control of a device', 'terminal-a-distance': 'PowerShell, Bash, no VPN', 'transfert-de-fichiers': 'Send and retrieve', agent: 'Windows, Linux, macOS, Android',
      scripts: 'On one device or a whole group', 'taches-planifiees': 'With catch-up', 'deploiement-logiciels': 'MSI, EXE, winget, .deb, .rpm', 'correctifs-windows': 'With maintenance windows',
      inventaire: 'Hardware and software', 'journaux-windows': 'Without connecting to the device', 'journal-d-audit': 'Who, what, on which device', 'agents-ia': 'MCP connector'
    },
    solutionsItems: { msp: 'Service providers and MSPs', hebergement: 'Self-hosting (free)', cloud: 'PALMI Cloud (waiting list)', 'open-source': 'Open source' },
    docTitre: 'Documentation', toutDoc: 'All the documentation', docs: { 'doc-installation': 'Install', 'doc-appareil': 'Add a device', 'doc-masse': 'Bulk deployment', 'doc-depannage': 'Troubleshooting' },
    tousComparatifs: 'All comparisons'
  }
}

const COLONNES = [
  ['bureau-a-distance', 'terminal-a-distance', 'transfert-de-fichiers', 'agent'],
  ['scripts', 'taches-planifiees', 'deploiement-logiciels', 'correctifs-windows'],
  ['inventaire', 'journaux-windows', 'journal-d-audit', 'agents-ia']
]

/**
 * Entrées de la barre pour une langue.
 *  - `{ id, type: 'lien', key, label, href }` : lien direct ;
 *  - `{ id, type: 'mega' | 'menu', label, href, keys, colonnes?, encart?, groupes? }` : menu ; `href` est la page
 *    d'index (lien sans script) ; `keys` : pages que le menu propose (l'entrée est « courante » sur elles et leurs
 *    descendantes) ; `colonnes` : `{ title, items }` ; `groupes` : `{ title?, links, hub? }`.
 * Un lien : `{ label, href, key?, desc?, icon?, external? }`.
 */
export function navigation (lang) {
  const x = TX[lang]
  const t = TEXTES[lang]
  const p = (k) => page(k)[lang]
  const lien = (key, label = p(key).crumb, extra = {}) => ({ key, label, href: p(key).path, ...extra })
  const sortant = (href, label) => ({ label, href, external: true })
  const items = []

  items.push({
    id: 'produit',
    type: 'mega',
    label: x.produit,
    href: p('fonctionnalites').path,
    keys: ['fonctionnalites', ...COLONNES.flat(), 'securite', 'fenetres-de-maintenance'],
    colonnes: COLONNES.map((keys, i) => ({ title: x.colonnes[i], items: keys.map((k) => lien(k, undefined, { desc: x.descs[k], icon: page(k).icon })) })),
    encart: { ...x.encart, hub: lien('fonctionnalites', x.encart.bouton), links: [lien('securite', x.securite), lien('fenetres-de-maintenance', x.maintenance)] }
  })

  items.push({
    id: 'solutions',
    type: 'menu',
    label: x.solutions,
    href: p('msp').path,
    keys: ['msp', 'hebergement', 'open-source'],
    groupes: [{
      links: [
        lien('msp', x.solutionsItems.msp),
        lien('hebergement', x.solutionsItems.hebergement),
        { label: x.solutionsItems.cloud, href: `${p('tarifs').path}#liste-attente` },
        lien('open-source', x.solutionsItems['open-source'])
      ]
    }]
  })

  // « Comparer » : masqué tant que les pages comparatives n'existent pas au manifeste (PR #215, issue #212)
  if (has('comparatifs')) {
    items.push({
      id: 'comparer',
      type: 'menu',
      label: x.comparer,
      href: p('comparatifs').path,
      keys: ['comparatifs', ...children('comparatifs').map((q) => q.key)],
      groupes: [{ links: children('comparatifs').map((q) => lien(q.key)), hub: lien('comparatifs', x.tousComparatifs) }]
    })
  }

  items.push({
    id: 'ressources',
    type: 'menu',
    label: x.ressources,
    href: p('doc').path,
    keys: ['doc', ...Object.keys(x.docs), 'faq', 'plan'],
    groupes: [
      { title: x.docTitre, links: Object.entries(x.docs).map(([k, label]) => lien(k, label)), hub: lien('doc', x.toutDoc) },
      { links: [lien('faq'), sortant(LIENS.code, t.codeSource), sortant(LIENS.contribuer, t.contribuer), lien('plan')] }
    ]
  })

  items.push({ id: 'tarifs', type: 'lien', ...lien('tarifs') })
  return items
}

/** Pages internes que la navigation propose (tests : rien d'orphelin). */
export function pagesDeLaNavigation () {
  const keys = new Set(['doc-installation'])
  const ajoute = (l) => { if (l?.key) keys.add(l.key) }
  for (const lang of ['fr', 'en']) {
    for (const e of navigation(lang)) {
      ajoute(e)
      for (const c of e.colonnes ?? []) c.items.forEach(ajoute)
      if (e.encart) { ajoute(e.encart.hub); e.encart.links.forEach(ajoute) }
      for (const g of e.groupes ?? []) { g.links.forEach(ajoute); ajoute(g.hub) }
    }
  }
  return keys
}
