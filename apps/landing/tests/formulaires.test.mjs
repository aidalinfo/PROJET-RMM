// Comportement des formulaires du site (issues #205 et #217) : `site.js` exécuté dans un contexte isolé, sur un
// DOM minimal construit à partir des attributs réels du formulaire de la page Tarifs. Couvre la confirmation après
// succès et le repli par courriel quand la console manque (CONSOLE_URL absente) ou ne répond pas (réseau, 5xx, délai
// dépassé, défi ALTCHA impossible), en français et en anglais.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import vm from 'node:vm'
import { fileOf } from '../site/pages.mjs'
import { LIENS } from '../site/textes.mjs'
import { repli } from '../site/tarifs.mjs'

const ROOT = fileURLToPath(new URL('..', import.meta.url))
const read = (file) => readFileSync(join(ROOT, file), 'utf8')
const SCRIPT = read('site.js')

const unescape = (s) => s.replace(/&quot;/g, '"').replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&amp;/g, '&')

/** Attributs `data-*` du formulaire `form` de la page Tarifs, comme `dataset` (noms en camelCase). */
function dataset (lang, form) {
  const tag = read(fileOf('tarifs', lang)).match(new RegExp(`<form class="lead" data-lead="${form}"[^>]*>`))?.[0]
  assert.ok(tag, `tarifs/${lang} : formulaire ${form}`)
  return Object.fromEntries([...tag.matchAll(/\sdata-([a-z-]+)="([^"]*)"/g)].map(([, k, v]) => [k.replace(/-([a-z])/g, (_, c) => c.toUpperCase()), unescape(v)]))
}

/** Élément du DOM minimal : texte, enfants, attributs. */
class El {
  constructor (tag) { this.tag = tag; this.kids = []; this.text = ''; this.hidden = false; this.attrs = {}; this.listeners = {} }
  get textContent () { return this.text + this.kids.map((k) => k.textContent).join('') }
  set textContent (v) { this.text = String(v); this.kids = [] }
  appendChild (n) { this.kids.push(n); return n }
  setAttribute (k, v) { this.attrs[k] = v }
  addEventListener (type, fn) { this.listeners[type] = fn }
  get classList () { return { toggle: () => {} } }
}

/**
 * Exécute site.js sur un formulaire. `config` : réponse de /config.json ; `lead(url, init)` : réponse du point
 * d'entrée. Le délai d'envoi (15 s) est raccourci à un tour de boucle.
 */
function run (lang, form, { config, lead = () => Promise.reject(new Error('inattendu')) }) {
  const status = new El('p')
  const button = { disabled: false }
  const widget = new El('altcha-widget')
  const staticFallback = new El('p')
  const posts = []
  let reset = false
  const el = {
    dataset: dataset(lang, form),
    elements: { consent: { checked: true, focus () {} } },
    parentNode: { querySelector: (s) => (s === '.lead-repli' ? staticFallback : null) },
    querySelector: (s) => ({ '.lead-s': status, 'button[type=submit]': button, 'altcha-widget': widget })[s] ?? null,
    checkValidity: () => true,
    reportValidity () {},
    reset () { reset = true },
    addEventListener (type, fn) { this[`on${type}`] = fn }
  }
  const context = {
    window: {},
    location: { pathname: lang === 'fr' ? '/tarifs/' : '/en/pricing/', search: '' },
    document: {
      documentElement: { lang },
      querySelectorAll: (s) => (s === 'form[data-lead]' ? [el] : []),
      querySelector: () => null,
      getElementById: () => null,
      createElement: (tag) => new El(tag),
      createTextNode: (s) => ({ textContent: s })
    },
    FormData: class { forEach (cb) { cb('essai@example.org', 'email'); cb('Société', 'company'); cb('12', 'devices') } },
    URLSearchParams,
    AbortController,
    Promise,
    Error,
    JSON,
    setTimeout: (fn, ms) => setTimeout(fn, ms >= 15000 ? 1 : ms),
    clearTimeout,
    fetch: (url, init) => {
      if (url === '/config.json') return Promise.resolve({ json: () => Promise.resolve(config) })
      posts.push(JSON.parse(init.body))
      return lead(url, init)
    }
  }
  vm.runInNewContext(SCRIPT, context)
  return {
    status,
    button,
    staticFallback,
    posts,
    get reset () { return reset },
    verify: () => widget.listeners.statechange({ detail: { state: 'verified', payload: 'preuve' } }),
    widgetError: () => widget.listeners.statechange({ detail: { state: 'error' } }),
    submit: async () => { el.onsubmit({ preventDefault () {} }); await new Promise((resolve) => setTimeout(resolve, 30)) }
  }
}

const CONSOLE = { leadUrl: 'https://console.exemple.test/api/public/lead', challengeUrl: null }
const response = (status, body = {}) => Promise.resolve({ ok: status >= 200 && status < 300, status, json: () => Promise.resolve(body) })

/** Le statut affiche `message`, suivi du courriel de repli (lien mailto au sujet prérempli). */
function assertFallback (h, d, message, lang, cle) {
  assert.equal(h.status.textContent, `${message} ${d.fallbackText} ${LIENS.courriel}.`)
  const link = h.status.kids.find((k) => k.tag === 'a')
  assert.ok(link, 'lien de repli absent')
  assert.equal(link.href, repli(cle, lang))
  assert.match(link.href, new RegExp(`^mailto:${LIENS.courriel}\\?subject=.+`))
}

test('site.js se charge sans erreur de syntaxe', () => {
  assert.doesNotThrow(() => new vm.Script(SCRIPT, { filename: 'site.js' }))
})

for (const lang of ['fr', 'en']) {
  for (const [form, cle] of [['waitlist', 'listeAttente'], ['contact', 'contact']]) {
    test(`${lang}/${form} : repli par courriel quand la console manque ou ne répond pas, confirmation après succès (#217)`, async () => {
      const d = dataset(lang, form)
      assert.equal(d.fallback, repli(cle, lang))
      assert.equal(d.fallbackLabel, LIENS.courriel)

      // le script prend le relais du paragraphe de repli sans script
      let h = run(lang, form, { config: CONSOLE })
      assert.equal(h.staticFallback.hidden, true)

      // CONSOLE_URL absente : /config.json sans point d'entrée, aucun envoi
      h = run(lang, form, { config: { leadUrl: null, challengeUrl: null } })
      await h.submit()
      assertFallback(h, d, d.unavailable, lang, cle)
      assert.equal(h.posts.length, 0)
      assert.equal(h.button.disabled, false)

      // /config.json illisible : même repli
      h = run(lang, form, { config: undefined })
      await h.submit()
      assertFallback(h, d, d.unavailable, lang, cle)

      // console injoignable : erreur réseau
      h = run(lang, form, { config: CONSOLE, lead: () => Promise.reject(new TypeError('Failed to fetch')) })
      h.verify()
      await h.submit()
      assertFallback(h, d, d.error, lang, cle)

      // console en erreur : 5xx
      for (const code of [500, 502, 503]) {
        h = run(lang, form, { config: CONSOLE, lead: () => response(code) })
        h.verify()
        await h.submit()
        assertFallback(h, d, d.unavailable, lang, cle)
      }

      // délai dépassé : la requête ne répond jamais
      h = run(lang, form, { config: CONSOLE, lead: () => new Promise(() => {}) })
      h.verify()
      await h.submit()
      assertFallback(h, d, d.error, lang, cle)
      assert.equal(h.button.disabled, false)

      // défi ALTCHA impossible à obtenir
      h = run(lang, form, { config: CONSOLE })
      h.widgetError()
      assertFallback(h, d, d.unavailable, lang, cle)

      // trop d'envois : message seul, pas de repli (la console répond)
      h = run(lang, form, { config: CONSOLE, lead: () => response(429) })
      h.verify()
      await h.submit()
      assert.equal(h.status.textContent, d.limit)

      // succès : confirmation, formulaire vidé, corps envoyé au point d'entrée de /config.json
      h = run(lang, form, { config: CONSOLE, lead: (url) => { assert.equal(url, CONSOLE.leadUrl); return response(201) } })
      h.verify()
      await h.submit()
      assert.equal(h.status.textContent, d.ok)
      assert.equal(h.status.kids.length, 0)
      assert.equal(h.reset, true)
      assert.equal(h.posts.length, 1)
      assert.equal(h.posts[0].form, form)
      assert.equal(h.posts[0].email, 'essai@example.org')
      assert.equal(h.posts[0].devices, 12)
      assert.equal(h.posts[0].consent, true)
      assert.equal(h.posts[0].altcha, 'preuve')
    })
  }
}
