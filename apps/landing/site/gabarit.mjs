// Gabarit des pages du site PALMI (issue #178) : en-tête, fil d'Ariane, en-tête de page, sections, pied,
// balises de partage et données structurées. Fonctions pures : `generer.mjs` les appelle, les tests aussi.
// Adresses absolues : jeton `{{SITE_URL}}`, remplacé par serve.mjs à chaque réponse (jamais de domaine écrit).
import { cards, esc, ext, formulaire, icon } from './composants.mjs'
import { MAJ_DOCS } from './docs-commun.mjs'
import { PAGES, page, pages } from './pages.mjs'
import { navigation } from './navigation.mjs'
import { LIENS, TEXTES } from './textes.mjs'
import { TARIFS } from './tarifs.mjs'

export const TOKEN = '{{SITE_URL}}'
/** Version du produit, remplacée à chaque réponse par serve.mjs (comme `{{SITE_URL}}`). */
export const VERSION_TOKEN = '{{VERSION}}'

// ---------- Pièces communes ----------

/** Adresse publique d'une page (chemin `/…/`). */
export const url = (path) => `${TOKEN}${path}`

/** Libellé d'une page pour une langue (fil d'Ariane, menus, plan). */
const label = (key, lang) => page(key)[lang].crumb

/** Chaîne des pages du fil d'Ariane, de l'accueil à la page. */
export function trail (key) {
  const chain = []
  for (let p = page(key); p; p = p.parent ? page(p.parent) : null) chain.unshift(p)
  return chain
}

/** Pages de fonction (sous-menu, pied, plan du site). */
const features = () => pages().filter((q) => q.parent === 'fonctionnalites')

/**
 * En-tête (barre fixe) et tiroir mobile, pour l'accueil comme pour les pages intérieures, en français et en
 * anglais : une seule source (`navigation.mjs`), un seul gabarit (issues #237). `sprite` : préfixe des symboles
 * (`''` pour l'accueil, en ligne). L'accueil laisse la barre transparente jusqu'au défilement ; les pages
 * intérieures la veulent toujours foncée (`solid`). Sans script, l'entrée d'un menu reste un lien vers sa page
 * d'index et le panneau s'ouvre au survol ou au focus (CSS) ; avec script (site.js), l'entrée devient un bouton
 * `aria-expanded` qui ouvre le panneau au clic ou au clavier, jamais au survol seul. Tiroir : accordéon, un seul
 * groupe ouvert, celui de la page courante d'abord. Styles : nav.css.
 */
export function header (key, lang, { sprite = '/icones.svg', logos = '/palmi-logos.svg' } = {}) {
  const t = TEXTES[lang]
  const other = lang === 'fr' ? 'en' : 'fr'
  const home = page(key).home
  const inTrail = new Set(trail(key).map((p) => p.key))
  const mark = (k) => k === key ? ' aria-current="page"' : ''
  const twin = page(key)[other].path
  const logo = `<a class="logo" href="${page('accueil')[lang].path}" aria-label="${t.logoAccueil}"><svg viewBox="0 0 284.75 144.25" aria-hidden="true"><use href="${logos}#k-logo_inverse"/></svg></a>`
  const langLink = `<a class="lang" href="${twin}" hreflang="${other}" lang="${other}" aria-label="${t.autreLangue.aria}">${t.autreLangue.court}</a>`
  const burger = `<button class="burger" id="burger" type="button" aria-label="${t.menuOuvrir}" aria-expanded="false" aria-controls="drawer" data-open="${t.menuOuvrir}" data-close="${t.menuFermer}"><svg class="ic" aria-hidden="true"><use href="${sprite}#i-menu"/></svg></button>`
  const install = (cls) => `<a class="${cls}" href="${page('doc-installation')[lang].path}">${t.installer}</a>`
  const nav = navigation(lang)
  const courant = (e) => e.keys?.some((k) => inTrail.has(k))
  const arrow = `<svg class="ic" aria-hidden="true"><use href="${sprite}#i-arrow-forward"/></svg>`
  const chev = '<span class="chev" aria-hidden="true"></span>'
  const a = (l, cls = '', inner = l.label) => {
    const c = cls ? ` class="${cls}"` : ''
    return l.external ? `<a${c} href="${esc(l.href)}" rel="noopener">${inner}</a>` : `<a${c} href="${l.href}"${mark(l.key)}>${inner}</a>`
  }
  // panneaux de la barre
  const item = (l) => `<a class="item" href="${l.href}"${mark(l.key)}><i class="pic">${icon(l.icon, sprite)}</i><span class="tx"><b>${l.label}</b><span>${l.desc}</span></span></a>`
  const mega = (e) => `<div class="panneau mega" id="m-${e.id}" data-menu="${e.id}"><div class="mega-in">${e.colonnes.map((c) => `<div class="col"><h3>${c.title}</h3>${c.items.map(item).join('')}</div>`).join('')}<aside class="cote"><div class="carte"><small>${e.encart.kick}</small><p>${e.encart.texte}</p><a class="btn btn-p btn-sm" href="${e.encart.hub.href}"${mark(e.encart.hub.key)}>${e.encart.bouton}</a></div>${e.encart.links.map((l) => a(l, 'plus', `${l.label} <span aria-hidden="true">→</span>`)).join('')}</aside></div></div>`
  const simple = (e) => `<div class="panneau simple" id="m-${e.id}" data-menu="${e.id}">${e.groupes.map((g) => `<div class="groupe">${g.title ? `<p class="gt">${g.title}</p>` : ''}<ul>${g.links.map((l) => `<li>${a(l)}</li>`).join('')}</ul>${g.hub ? a(g.hub, 'tout', `${g.hub.label}${arrow}`) : ''}</div>`).join('')}</div>`
  const items = nav.map((e) => e.type === 'lien'
    ? `      <li><a href="${e.href}"${mark(e.key)}${inTrail.has(e.key) && e.key !== key ? ' class="courant"' : ''}>${e.label}</a></li>`
    : `      <li class="deroule ${e.type}"><a class="ouvre${courant(e) ? ' courant' : ''}" href="${e.href}" aria-controls="m-${e.id}">${e.label}${chev}</a>
        ${e.type === 'mega' ? mega(e) : simple(e)}</li>`).join('\n')
  // tiroir : accordéon, le groupe de la page courante est ouvert d'office
  const ouvert = nav.find((e) => e.type !== 'lien' && courant(e))?.id
  const drawerBody = (e) => e.colonnes
    ? `${a({ ...e.encart.hub, label: e.encart.kick }, 'hub')}${e.colonnes.map((c) => `<p class="gt">${c.title}</p>${c.items.map((l) => a(l)).join('')}`).join('')}<span class="sep" aria-hidden="true"></span>${e.encart.links.map((l) => a(l)).join('')}`
    : e.groupes.map((g) => `${g.title ? `<p class="gt">${g.title}</p>` : ''}${g.hub ? a(g.hub, 'hub') : ''}${g.links.map((l) => a(l)).join('')}`).join('')
  const drawer = nav.map((e) => e.type === 'lien'
    ? a(e, 'direct')
    : `<button type="button" class="ouvre${courant(e) ? ' courant' : ''}" aria-expanded="${e.id === ouvert}" aria-controls="t-${e.id}">${e.label}${chev}</button>
    <div class="sous" id="t-${e.id}"${e.id === ouvert ? '' : ' hidden'}>${drawerBody(e)}</div>`).join('\n    ')
  return `<a class="skip" href="#contenu">${t.skip}</a>
<header class="nav on-dark${home ? '' : ' solid'}" id="nav">
  <div class="wrap">
    ${logo}
    <ul>
${items}
    </ul>
    ${langLink}
    <div class="act">${ext(LIENS.code, t.voirCode, 'btn btn-s btn-sm')}${install('btn btn-p btn-sm')}</div>
    ${burger}
  </div>
</header>
<nav class="drawer" id="drawer" aria-label="${t.menu}">
  <div class="dcorps">
    ${drawer}
  </div>
  <div class="dpied">
    ${install('btn btn-p')}
    ${ext(LIENS.code, t.voirCode, 'btn btn-s')}
    <a class="langue" href="${twin}" hreflang="${other}" lang="${other}">${t.autreLangue.long}</a>
  </div>
</nav>`
}

/** Pied : logo et phrase, Produit, Fonctions, Communauté, Informations légales ; plan du site en bas. */
export function footer (key, lang, { logos = '/palmi-logos.svg' } = {}) {
  const t = TEXTES[lang]
  const li = (k) => `<li><a href="${page(k)[lang].path}">${label(k, lang)}</a></li>`
  const legal = t.juridique.map(([slug, text]) => `<li><a href="/juridique/${slug}.html"${lang === 'fr' ? '' : ' hreflang="fr"'}>${text}</a></li>`).join('')
  const other = lang === 'fr' ? 'en' : 'fr'
  return `<footer id="contact">
  <div class="wrap">
    <div class="fgrid">
      <div><svg class="logo" viewBox="${lang === 'fr' ? '0 0 284.75 179.989' : '0 0 284.75 144.25'}" role="img" aria-label="${t.logoSignature}"><use href="${logos}#${lang === 'fr' ? 'k-logo-signature_inverse' : 'k-logo_inverse'}"/></svg><p>${t.pied.phrase}</p></div>
      <nav aria-label="${t.pied.produit}"><h4>${t.pied.produit}</h4><ul>${LIENS.piedProduit.map(li).join('')}</ul></nav>
      <nav aria-label="${t.pied.fonctions}"><h4>${t.pied.fonctions}</h4><ul>${features().map((p) => li(p.key)).join('')}</ul></nav>
      <nav aria-label="${t.pied.communaute}"><h4>${t.pied.communaute}</h4><ul>${li('open-source')}<li>${ext(LIENS.code, t.codeSource)}</li>${li('doc')}<li>${ext(LIENS.contribuer, t.contribuer)}</li></ul></nav>
      <nav aria-label="${t.pied.legal}"><h4>${t.pied.legal}</h4><ul>${legal}</ul></nav>
    </div>
    <div class="fnews">${formulaire('newsletter', lang, { title: t.lead.newsletter.titre, button: t.lead.newsletter.bouton })}</div>
    <div class="fbot"><span>${t.porte}</span><a href="${page('plan')[lang].path}">${t.planDuSite}</a><a href="${page(key)[other].path}" hreflang="${other}" lang="${other}">${t.autreLangue.long}</a><span class="mono">${t.codeSource} · AGPL-3.0</span></div>
  </div>
</footer>`
}

/** Fil d'Ariane visible (pages intérieures), identique au BreadcrumbList ; au téléphone, un lien retour. */
export function crumbs (key, lang) {
  const chain = trail(key)
  const parent = chain[chain.length - 2]
  return `<nav class="crumbs" aria-label="${TEXTES[lang].filAriane}"><ol>${chain.map((p, i) => i === chain.length - 1
    ? `<li><span aria-current="page">${p[lang].crumb}</span></li>`
    : `<li><a href="${p[lang].path}">${p[lang].crumb}</a><span class="sep" aria-hidden="true">›</span></li>`).join('')}</ol><a class="retour" href="${parent[lang].path}"><span aria-hidden="true">‹</span><span class="sr">${TEXTES[lang].retour} </span>${parent[lang].crumb}</a></nav>`
}

// ---------- Données structurées (JSON-LD) ----------

/** Nœuds communs : éditeur, site, logiciel. Faits tirés du dépôt (LICENSE, mentions légales, CDC). */
export function graphBase (lang) {
  const t = TEXTES[lang]
  return [
    {
      '@type': 'Organization',
      '@id': `${TOKEN}/#editeur`,
      name: 'Pulse myIT',
      legalName: 'PULSE MYIT',
      url: LIENS.editeur,
      email: LIENS.courriel,
      sameAs: [LIENS.editeurGithub],
      address: { '@type': 'PostalAddress', streetAddress: '38 route de Saint-Hilaire', postalCode: '44190', addressLocality: 'Clisson', addressCountry: 'FR' }
    },
    {
      '@type': 'WebSite',
      '@id': `${TOKEN}/#site`,
      url: `${TOKEN}/`,
      name: 'PALMI',
      inLanguage: ['fr', 'en'],
      publisher: { '@id': `${TOKEN}/#editeur` }
    },
    {
      '@type': 'SoftwareApplication',
      '@id': `${TOKEN}/#palmi`,
      name: 'PALMI',
      url: `${TOKEN}/`,
      description: t.logiciel.description,
      applicationCategory: 'BusinessApplication',
      applicationSubCategory: t.logiciel.categorie,
      operatingSystem: t.logiciel.systemes,
      license: 'https://www.gnu.org/licenses/agpl-3.0.html',
      isAccessibleForFree: true,
      // version du produit : jeton remplacé par serve.mjs (apps/landing/package.json, suivi par version.mjs)
      softwareVersion: VERSION_TOKEN,
      // offres tirées de tarifs.mjs (seule source des prix) : le libre gratuit, le cloud par appareil et par mois
      offers: offres(lang),
      featureList: pages().filter((p) => p.parent === 'fonctionnalites').map((p) => p[lang].crumb),
      publisher: { '@id': `${TOKEN}/#editeur` },
      sameAs: [LIENS.code]
    }
  ]
}

/** Offres du JSON-LD (prix hors taxes, en euros), lues dans tarifs.mjs. */
export function offres (lang) {
  const t = TEXTES[lang].logiciel.offres
  const prix = (c) => (c / 100).toFixed(2)
  const tarifs = url(page('tarifs')[lang].path)
  return [
    { '@type': 'Offer', name: t.libre, price: prix(TARIFS.libre), priceCurrency: TARIFS.devise, url: tarifs, availability: 'https://schema.org/InStock' },
    {
      '@type': 'Offer',
      name: t.cloud,
      price: prix(TARIFS.cloud.mensuel),
      priceCurrency: TARIFS.devise,
      url: tarifs,
      // SaaS pas encore ouvert : prix annoncé, aucun `availability` (jamais PreOrder : ce n'est qu'une liste d'attente)
      ...(TARIFS.saasOuvert ? { availability: 'https://schema.org/InStock' } : {}),
      priceSpecification: {
        '@type': 'UnitPriceSpecification',
        price: prix(TARIFS.cloud.mensuel),
        priceCurrency: TARIFS.devise,
        valueAddedTaxIncluded: !TARIFS.ht,
        unitText: t.unite
      }
    }
  ]
}

/** Graphe JSON-LD d'une page : nœuds communs, la page, son fil d'Ariane, ses questions (FAQPage). */
export function jsonLd (key, lang) {
  const p = page(key)
  const c = p[lang]
  const graph = graphBase(lang)
  const isFaq = Boolean(c.faq)
  const node = {
    '@type': isFaq ? ['WebPage', 'FAQPage'] : 'WebPage',
    '@id': url(c.path),
    url: url(c.path),
    name: c.title,
    description: c.description,
    inLanguage: lang,
    isPartOf: { '@id': `${TOKEN}/#site` },
    about: { '@id': `${TOKEN}/#palmi` }
  }
  if (p.parent) {
    node.breadcrumb = {
      '@type': 'BreadcrumbList',
      itemListElement: trail(key).map((q, i) => ({ '@type': 'ListItem', position: i + 1, name: q[lang].crumb, item: url(q[lang].path) }))
    }
  }
  if (isFaq) {
    node.mainEntity = c.faq.flatMap((g) => g.questions).map((q) => ({
      '@type': 'Question',
      name: q.q,
      acceptedAnswer: { '@type': 'Answer', text: texte(sansLienFinal(q.a)) }
    }))
  }
  graph.push(node)
  if (p.doc) graph.push(...docNodes(p, lang))
  // `<` échappé : le texte ne peut pas fermer la balise script.
  return `<script type="application/ld+json">${JSON.stringify({ '@context': 'https://schema.org', '@graph': graph }).replace(/</g, '\\u003c')}</script>`
}

/**
 * Réponse de la FAQ sans son lien de renvoi final (« … <a href="/hebergement/">Hébergement</a>. ») : utile
 * dans la page, il resterait en texte brut un mot orphelin (JSON-LD, llms-full.txt).
 */
export function sansLienFinal (html) {
  return html.replace(/([.!?])\s*<a [^>]*>[^<]*<\/a>\.(<\/p>)\s*$/, '$1$2')
}

/** Étapes d'une page de documentation : les mêmes que la liste numérotée visible (docs-commun.mjs). */
export const etapesDoc = (c) => (c.body ?? []).flatMap((s) => s.steps ?? [])

/**
 * Données structurées de la documentation d'auto-hébergement (issue #211) : `TechArticle` pour chaque page,
 * `HowTo` pour les pages procédurales, dont les étapes sont celles de la liste visible. Les dates sont
 * celles de MAJ_DOCS (jamais l'horloge : le générateur reste reproductible).
 */
export function docNodes (p, lang) {
  const c = p[lang]
  const nodes = [{
    '@type': 'TechArticle',
    '@id': `${url(c.path)}#article`,
    headline: c.title,
    description: c.description,
    url: url(c.path),
    inLanguage: lang,
    datePublished: MAJ_DOCS,
    dateModified: MAJ_DOCS,
    mainEntityOfPage: { '@id': url(c.path) },
    isPartOf: { '@id': `${TOKEN}/#site` },
    about: { '@id': `${TOKEN}/#palmi` },
    author: { '@id': `${TOKEN}/#editeur` },
    publisher: { '@id': `${TOKEN}/#editeur` }
  }]
  if (p.howto) {
    nodes.push({
      '@type': 'HowTo',
      '@id': `${url(c.path)}#procedure`,
      name: texte(c.h1),
      description: c.description,
      inLanguage: lang,
      step: etapesDoc(c).map((s, i) => ({ '@type': 'HowToStep', position: i + 1, name: texte(s.t), text: texte(s.h), url: `${url(c.path)}#etape-${i + 1}` }))
    })
  }
  return nodes
}

/** Texte brut d'un fragment HTML (réponses de la FAQ, llms-full.txt). */
export function texte (html) {
  return html.replace(/<br\s*\/?>/g, ' ').replace(/<[^>]+>/g, '').replace(/&nbsp;/g, '\u00a0').replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/\s+/g, ' ').trim()
}

// ---------- En-tête HTML ----------

/** Balises `<head>` de référencement et de partage d'une page. */
export function seoHead (key, lang) {
  const c = page(key)[lang]
  const t = TEXTES[lang]
  const p = page(key)
  const og = `${TOKEN}/partage/palmi-${lang}.png`
  const index = p.noindex ? '<meta name="robots" content="noindex">\n' : ''
  const links = p.noindex
    ? ''
    : `<link rel="canonical" href="${url(c.path)}">
<link rel="alternate" hreflang="fr" href="${url(p.fr.path)}">
<link rel="alternate" hreflang="en" href="${url(p.en.path)}">
<link rel="alternate" hreflang="x-default" href="${url(p.fr.path)}">
`
  return `${index}${links}<meta property="og:type" content="website">
<meta property="og:site_name" content="PALMI">
<meta property="og:locale" content="${t.locale}">
<meta property="og:locale:alternate" content="${TEXTES[lang === 'fr' ? 'en' : 'fr'].locale}">
${p.noindex ? '' : `<meta property="og:url" content="${url(c.path)}">\n`}<meta property="og:title" content="${esc(c.title)}">
<meta property="og:description" content="${esc(c.description)}">
<meta property="og:image" content="${og}">
<meta property="og:image:type" content="image/png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="${esc(t.ogAlt)}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="${esc(c.title)}">
<meta name="twitter:description" content="${esc(c.description)}">
<meta name="twitter:image" content="${og}">
<meta name="twitter:image:alt" content="${esc(t.ogAlt)}">`
}

// ---------- Page intérieure ----------

/** Section de contenu : sur-titre, titre (souvent une question), introduction, corps. */
function section (s) {
  const head = s.title ? `<div class="head"><div>${s.kick ? `<span class="kick">${s.kick}</span>` : ''}<h2>${s.title}</h2></div>${s.intro ? `<p class="sub">${s.intro}</p>` : ''}</div>\n` : ''
  return `<section class="s${s.alt ? ' alt' : ''}"${s.id ? ` id="${s.id}"` : ''}>
  <div class="wrap">
${head}${s.body}
  </div>
</section>`
}

/** « Autres fonctions » d'une page fonction : trois cartes, puis les pages liées (MSP, Sécurité). */
function related (key, lang) {
  const p = page(key)
  if (!p.voisines) return null
  const t = TEXTES[lang]
  const items = p.voisines.map((k) => {
    const q = page(k)
    return { icon: q.icon, title: q[lang].crumb, text: q[lang].resume, href: q[lang].path }
  })
  const voir = (p.voir ?? []).map((k) => `<a href="${page(k)[lang].path}">${label(k, lang)}</a>`).join(', ')
  return { kick: t.voisines.kick, title: t.voisines.titre, body: `${cards(items, lang)}${voir ? `\n<p class="voir">${t.voirAussi} ${voir}</p>` : ''}` }
}

/** Appel final : lire le code, installer. */
function final (lang) {
  const t = TEXTES[lang]
  return `<section class="final">
  <div class="wrap">
    <div class="cadre bleu"><h2>${t.final.titre}</h2></div>
    <p class="sub">${t.final.texte}</p>
    <div class="ctas">${ext(LIENS.code, t.final.code, 'btn btn-p')}<a class="btn btn-s" href="${page('doc-installation')[lang].path}">${t.installer}</a></div>
  </div>
</section>`
}

/** Questions de la FAQ : un groupe par section, une question par bloc dépliable (titre h3). */
function faqSections (c) {
  return c.faq.map((g, i) => ({
    title: g.titre,
    alt: i % 2 === 1,
    body: `<div class="qa">\n${g.questions.map((q) => `<details><summary><h3>${q.q}</h3></summary><div>${q.a}</div></details>`).join('\n')}\n</div>`
  }))
}

/** Plan du site (page HTML) : toutes les pages par rubrique, pages juridiques comprises. */
function planSections (lang) {
  const t = TEXTES[lang]
  const li = (q) => `<li><a href="${q[lang].path}">${q[lang].crumb}</a></li>`
  const top = pages().filter((q) => q.home || (q.parent === 'accueil'))
  const feats = pages().filter((q) => q.parent === 'fonctionnalites')
  const docs = pages().filter((q) => q.doc)
  const legal = t.juridique.map(([slug, text]) => `<li><a href="/juridique/${slug}.html"${lang === 'fr' ? '' : ' hreflang="fr"'}>${text}</a></li>`).join('')
  return [{
    body: `<div class="plan">
<nav aria-label="${t.pied.produit}"><h2>${t.pied.produit}</h2><ul>${top.map(li).join('')}</ul></nav>
<nav aria-label="${t.pied.fonctions}"><h2>${t.pied.fonctions}</h2><ul>${feats.map(li).join('')}</ul></nav>
<nav aria-label="${page('doc')[lang].crumb}"><h2>${page('doc')[lang].crumb}</h2><ul>${docs.map(li).join('')}</ul></nav>
<nav aria-label="${t.pied.legal}"><h2>${t.pied.legal}</h2><ul>${legal}</ul></nav>
</div>`
  }]
}

/** Page 404 : trois liens (accueil, fonctionnalités, FAQ). */
function notFoundSections (lang) {
  const links = LIENS.introuvable.map((k) => `<li><a href="${page(k)[lang].path}">${label(k, lang)}<svg class="ic" aria-hidden="true"><use href="/icones.svg#i-arrow-forward"/></svg></a></li>`).join('')
  return [{ body: `<ul class="liens">${links}</ul>` }]
}

/** Sections construites depuis le manifeste (FAQ, plan du site, 404). */
function special (key, lang) {
  const c = page(key)[lang]
  if (c.faq) return faqSections(c)
  if (key === 'plan') return planSections(lang)
  if (key === 'introuvable') return notFoundSections(lang)
  return []
}

/** Page intérieure complète (fichier HTML). */
export function renderPage (key, lang) {
  const p = page(key)
  const c = p[lang]
  const t = TEXTES[lang]
  // une ou deux actions, en petits boutons sur le bandeau
  const ctas = (c.ctas ?? []).slice(0, 2).map((a) => a.href.startsWith('http')
    ? ext(a.href, a.text, `btn ${a.primary ? 'btn-p' : 'btn-s'} btn-sm`)
    : `<a class="btn ${a.primary ? 'btn-p' : 'btn-s'} btn-sm" href="${esc(a.href)}">${a.text}</a>`).join('')
  const body = [...(c.body ?? []), ...special(key, lang), related(key, lang)].filter(Boolean)
  // fonds alternés ; une section de cartes est toujours sur fond lavande (comme les fonctions de l'accueil)
  let alt = true
  const sections = body.map((s) => {
    alt = s.body.includes('<div class="cards') || !alt
    return section({ ...s, alt })
  })
  // réponse directe : bloc « En bref » sous l'en-tête, texte en clair (la 404 garde un simple sous-titre)
  const sub = p.noindex ? c.lede : c.resume
  const bref = p.noindex ? '' : `<div class="wrap"><div class="bref"><span class="kick">${t.enBref}</span><p class="lede">${c.lede}</p></div></div>\n`
  return `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(c.title)}</title>
<meta name="description" content="${esc(c.description)}">
<meta name="theme-color" content="#2b0e34">
<!-- Page générée par site/generer.mjs (issue #178) : se modifie dans site/, jamais ici. -->
${seoHead(key, lang)}
<link rel="icon" href="/palmi-tuile.svg" type="image/svg+xml">
<link rel="preload" href="/vendor/fonts/geist/fonts/geist-sans/Geist-Regular.woff2" as="font" type="font/woff2" crossorigin>
<link rel="preload" href="/vendor/fonts/geist/fonts/geist-sans/Geist-Medium.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="/palmi.css">
<link rel="stylesheet" href="/site.css">
<link rel="stylesheet" href="/nav.css">
<script src="/site.js" defer></script>
${jsonLd(key, lang)}
</head>
<body class="inner">
${header(key, lang)}

<main id="contenu">
<section class="phead on-dark">
  <div class="wrap">
    ${p.parent ? crumbs(key, lang) : ''}
    <span class="kick">${c.kick}</span>
    <h1>${c.h1}</h1>
${sub ? `    <p class="sub">${sub}</p>\n` : ''}${ctas ? `    <div class="ctas">${ctas}</div>\n` : ''}  </div>
</section>
${bref}
${sections.join('\n\n')}
${p.final === false || c.final === false ? '' : final(lang)}
</main>

${footer(key, lang)}
</body>
</html>
`
}

export { PAGES, esc, section }
