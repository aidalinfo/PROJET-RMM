// Composants de contenu des pages (issue #178) : cartes, points, tableaux, blocs de texte.
import { LIENS, TEXTES } from './textes.mjs'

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


/**
 * Formulaire relié à Brevo par la console (issue #205), activé par le script `/site.js` (`form[data-lead]`).
 * `form` : `trial`, `founder`, `contact` ou `newsletter` (liste Brevo choisie côté console). `fields` : champs
 * de plus que l'adresse, `{ name, label, type?, required?, autocomplete?, rows? }` ; `name` parmi `firstName`,
 * `lastName`, `company`, `phone`, `message` (textarea si `rows`), `devices`, `offer`. Le widget ALTCHA (preuve de travail,
 * vendor/altcha, chargé par site.js) protège l'envoi. Le champ piège `website` est
 * invisible, le consentement est obligatoire et renvoie à la politique de confidentialité. L'adresse du point
 * d'entrée n'est pas dans la page : le script la lit dans `/config.json` (CONSOLE_URL du serveur du site).
 * `fallback` : courriel de repli (`mailto:` de l'adresse de contact, sujet prérempli) que le script propose, à la
 * suite du message, quand la console manque ou ne répond pas (réseau, 5xx, délai dépassé).
 */
export function formulaire (form, lang, { fields = [], button, title, id = form, offer, fallback } = {}) {
  const t = TEXTES[lang].lead
  const priv = `/juridique/confidentialite.html`
  const consent = lang === 'fr'
    ? `J’accepte que mon adresse e-mail soit utilisée pour me répondre. <a href="${priv}">Politique de confidentialité</a>.`
    : `I agree that my email address may be used to reply to me. <a href="${priv}" hreflang="fr">Privacy policy (in French)</a>.`
  const field = (f) => {
    const fid = `lead-${id}-${f.name}`
    const attrs = `id="${fid}" name="${f.name}"${f.required ? ' required' : ''}${f.autocomplete ? ` autocomplete="${f.autocomplete}"` : ''}`
    const control = f.rows ? `<textarea ${attrs} rows="${f.rows}" maxlength="2000"></textarea>` : `<input ${attrs} type="${f.type ?? 'text'}"${f.type === 'number' ? ' min="1" step="1"' : ''}>`
    return `<div class="lead-f"><label for="${fid}">${f.label}</label>${control}</div>`
  }
  const data = `data-lead="${esc(form)}" data-ok="${esc(t.ok)}" data-error="${esc(t.erreur)}" data-invalid="${esc(t.invalide)}" data-consent="${esc(t.consentement)}" data-limit="${esc(t.limite)}" data-unavailable="${esc(t.indisponible)}" data-wait="${esc(t.attente)}" data-captcha="${esc(t.captcha)}"${offer ? ` data-offer="${esc(offer)}"` : ''}${fallback ? ` data-fallback="${esc(fallback)}" data-fallback-text="${esc(t.ecrire)}" data-fallback-label="${esc(LIENS.courriel)}"` : ''}`
  return `<form class="lead" ${data} novalidate${title ? ` aria-labelledby="lead-${id}-t"` : ''}>
${title ? `<h4 id="lead-${id}-t">${title}</h4>\n` : ''}<div class="lead-f"><label for="lead-${id}-email">${t.email}</label><input id="lead-${id}-email" name="email" type="email" required autocomplete="email" maxlength="254"></div>
${fields.map(field).join('\n')}
<div class="lead-pot" aria-hidden="true"><label>${t.ne_pas_remplir}<input name="website" type="text" tabindex="-1" autocomplete="off"></label></div>
<altcha-widget class="lead-altcha" name="altcha"${lang === 'fr' ? ' language="fr-fr"' : ''} hidefooter></altcha-widget>
<label class="lead-c"><input type="checkbox" name="consent" required> <span>${consent}</span></label>
<button class="btn btn-p" type="submit">${button ?? t.envoyer}</button>
<p class="lead-s" role="status" aria-live="polite"></p>
</form>`
}

/**
 * Formulaire « liste d'attente SaaS » (issue #205) : le SaaS n'est pas ouvert, l'essai est suspendu. Adresse,
 * société et nombre d'appareils, dans la liste Brevo `RMM_LEAD_LIST_WAITLIST` de la console. À placer dans les
 * appels à l'action à la place de l'essai (page Tarifs).
 */
export const formulaireListeAttente = (lang, options = {}) => {
  const t = TEXTES[lang].lead.listeAttente
  return formulaire('waitlist', lang, {
    id: 'waitlist',
    title: t.titre,
    button: t.bouton,
    fields: [
      { name: 'company', label: t.societe, autocomplete: 'organization' },
      { name: 'devices', label: t.appareils, type: 'number' }
    ],
    ...options
  })
}
