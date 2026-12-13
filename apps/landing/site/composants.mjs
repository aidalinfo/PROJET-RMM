// Composants de contenu des pages (issue #178) : cartes, points, tableaux, blocs de texte.
import { TEXTES } from './textes.mjs'

/** Échappe un texte pour un attribut ou un nœud HTML. */
export const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

/** Icône du sprite : `/icones.svg` pour les pages générées, symboles en ligne (`#…`) pour l'accueil. */
export const icon = (id, sprite = '/icones.svg') => `<svg class="ic" aria-hidden="true"><use href="${sprite}#${id}"/></svg>`

/** Lien externe : ouvert dans le même onglet, sans référent vers le dépôt. */
export const ext = (href, text, cls = '') => `<a${cls ? ` class="${cls}"` : ''} href="${esc(href)}" rel="noopener">${text}</a>`

/**
 * Cartes : `{ icon, title, text, href? }`. Une carte avec `href` a son lien sur le titre, étendu à toute la
 * carte (::after), et « Découvrir → » en bas (décoratif : le nom du lien reste le titre).
 */
export function cards (items, lang = 'fr', { two = false } = {}) {
  const go = TEXTES[lang].enSavoirPlus
  return `<div class="cards${two ? ' two' : ''}">\n${items.map((c) => c.href
    ? `<div class="card lien">${c.icon ? icon(c.icon) : ''}<b><a href="${esc(c.href)}">${c.title}</a></b><p>${c.text}</p><span class="go" aria-hidden="true">${go}${icon('i-arrow-forward')}</span></div>`
    : `<div class="card">${c.icon ? icon(c.icon) : ''}<b>${c.title}</b><p>${c.text}</p></div>`).join('\n')}\n</div>`
}

/** Points : `{ icon, title, text }`, liste à icônes de la section « Mise en route » de l'accueil. */
export function points (items) {
  return `<ul class="points">\n${items.map((p) => `<li>${icon(p.icon ?? 'i-check-circle')}<div><b>${p.title}</b><span>${p.text}</span></div></li>`).join('\n')}\n</ul>`
}

/** Tableau : en-têtes de colonnes, puis lignes dont la première cellule est l'en-tête de ligne. */
export function table (head, rows, caption = '') {
  return `<table class="tbl">${caption ? `<caption class="sr">${caption}</caption>` : ''}\n<thead><tr>${head.map((h) => `<th scope="col">${h}</th>`).join('')}</tr></thead>\n<tbody>\n${rows.map(([first, ...rest]) => `<tr><th scope="row">${first}</th>${rest.map((c) => `<td>${c}</td>`).join('')}</tr>`).join('\n')}\n</tbody></table>`
}

/** Paragraphes et listes d'un bloc de texte courant. */
export const prose = (html) => `<div class="prose">\n${html}\n</div>`

