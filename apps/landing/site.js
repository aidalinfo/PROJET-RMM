/* Script des pages (issue #178, gabarit de la designeuse) : sous-menu « Fonctionnalités » de la
   barre, tiroir mobile pleine hauteur (page bloquée, focus piégé, fonctions en accordéon). Échap ferme ce qui
   est ouvert ; un clic hors du sous-menu le ferme ; un lien du tiroir le ferme. Sans script, le contenu reste
   lisible et le pied mène à toutes les pages. Libellés du bouton lus dans data-open / data-close (une seule
   copie du script pour les deux langues).
   Formulaires `form[data-lead]` (issue #205) : envoi en JSON à la console, qui les relaie à Brevo. L'adresse du
   point d'entrée vient de `/config.json` (CONSOLE_URL du serveur du site), jamais de la page. */
(function () {
  var configPromise
  /** Configuration publique du serveur du site (`/config.json`) : adresses du point d'entrée et du défi, ou `null`. */
  function siteConfig () {
    if (!configPromise) {
      configPromise = fetch('/config.json', { cache: 'no-store' }).then(function (r) { return r.json() }).then(function (c) { return c }, function () { return {} })
    }
    return configPromise
  }
  var widgetLoaded
  /** Charge le widget ALTCHA servi par le site (vendor/altcha, aucun CDN), une fois ; la langue française en plus. */
  function loadWidget () {
    if (!widgetLoaded) {
      widgetLoaded = import('/vendor/altcha/altcha.js').then(function () {
        return /^fr/i.test(document.documentElement.lang) ? import('/vendor/altcha/fr-fr.js') : null
      })
    }
    return widgetLoaded
  }
  /** Corps JSON du formulaire : champs nommés, nombre pour `devices`, formulaire, source, UTM, preuve de travail. */
  function leadBody (form, altcha) {
    var body = { form: form.dataset.lead, source: location.pathname.slice(0, 100) }
    if (form.dataset.offer) body.offer = form.dataset.offer
    var keep = []
    new URLSearchParams(location.search).forEach(function (v, k) { if (/^utm_/.test(k)) keep.push(k + '=' + v) })
    if (keep.length) body.utm = keep.join('&').slice(0, 300)
    new FormData(form).forEach(function (v, k) { if (k !== 'consent' && k !== 'altcha' && v !== '') body[k] = k === 'devices' ? Number(v) : v })
    body.consent = !!form.elements.consent.checked
    body.altcha = altcha
    return body
  }
  document.querySelectorAll('form[data-lead]').forEach(function (form) {
    var status = form.querySelector('.lead-s')
    var button = form.querySelector('button[type=submit]')
    var widget = form.querySelector('altcha-widget')
    var payload = ''
    function say (key, ok) { status.textContent = form.dataset[key]; status.classList.toggle('lead-ok', !!ok) }
    function resetWidget () { payload = ''; if (widget && widget.reset) widget.reset() }
    if (widget) widget.addEventListener('statechange', function (e) { payload = e.detail && e.detail.state === 'verified' ? e.detail.payload || '' : '' })
    // Le widget n'est chargé (et le défi demandé) que lorsque le formulaire approche de l'écran.
    function start () {
      siteConfig().then(function (c) {
        if (!widget) return
        if (!c.challengeUrl) { widget.hidden = true; return }
        widget.setAttribute('challengeurl', c.challengeUrl)
        return loadWidget()
      }).catch(function () { say('error') })
    }
    if ('IntersectionObserver' in window) {
      var io = new IntersectionObserver(function (entries) { if (entries.some(function (en) { return en.isIntersecting })) { io.disconnect(); start() } }, { rootMargin: '300px' })
      io.observe(form)
    } else start()
    form.addEventListener('submit', function (e) {
      e.preventDefault()
      if (!form.elements.consent.checked) { say('consent'); form.elements.consent.focus(); return }
      if (!form.checkValidity()) { say('invalid'); form.reportValidity(); return }
      if (!payload) { say('captcha'); return }
      button.disabled = true
      say('wait')
      siteConfig().then(function (c) {
        if (!c.leadUrl) { say('unavailable'); return }
        return fetch(c.leadUrl, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(leadBody(form, payload)) }).then(function (r) {
          // un défi ne sert qu'une fois : le widget repart vierge après chaque envoi
          resetWidget()
          if (r.ok) { form.reset(); say('ok', true) } else if (r.status === 429) say('limit') else if (r.status === 503) say('unavailable') else if (r.status === 400) {
            return r.json().then(function (j) { say(j && j.error === 'captcha_failed' ? 'captcha' : 'invalid') }, function () { say('invalid') })
          } else say('error')
        })
      }).catch(function () { say('error') }).then(function () { button.disabled = false })
    })
  })

  var bg = document.getElementById('burger')
  var dr = document.getElementById('drawer')
  var sub = document.querySelector('.nav .ouvre')
  if (!bg || !dr) return

  /** Ouvre ou ferme le bloc que commande un bouton `aria-controls`. */
  function toggle (btn, open) {
    btn.setAttribute('aria-expanded', open)
    document.getElementById(btn.getAttribute('aria-controls')).hidden = !open
  }
  document.querySelectorAll('button.ouvre').forEach(function (b) {
    b.addEventListener('click', function () { toggle(b, b.getAttribute('aria-expanded') !== 'true') })
  })
  document.addEventListener('click', function (e) {
    if (sub && sub.getAttribute('aria-expanded') === 'true' && !sub.parentNode.contains(e.target)) toggle(sub, false)
  })

  function isOpen () { return dr.classList.contains('open') }
  function set (open) {
    dr.classList.toggle('open', open)
    document.body.classList.toggle('verrou', open)
    bg.setAttribute('aria-expanded', open)
    bg.setAttribute('aria-label', open ? bg.dataset.close : bg.dataset.open)
    bg.querySelector('use').setAttribute('href', open ? '/icones.svg#i-close' : '/icones.svg#i-menu')
  }
  bg.addEventListener('click', function () { set(!isOpen()) })
  dr.querySelectorAll('a').forEach(function (a) { a.addEventListener('click', function () { set(false) }) })
  // le tiroir n'existe qu'en dessous de 1100px : il se referme si la fenêtre s'élargit
  matchMedia('(min-width:1101px)').addEventListener('change', function (m) { if (m.matches && isOpen()) set(false) })

  /** Éléments atteignables au clavier quand le tiroir est ouvert : le bouton, puis le tiroir. */
  function focusables () {
    return [bg].concat([].slice.call(dr.querySelectorAll('a,button')).filter(function (el) { return el.offsetParent !== null }))
  }
  addEventListener('keydown', function (e) {
    if (e.key === 'Escape') {
      if (sub && sub.getAttribute('aria-expanded') === 'true') { toggle(sub, false); sub.focus() } else if (isOpen()) { set(false); bg.focus() }
      return
    }
    if (e.key !== 'Tab' || !isOpen()) return
    var f = focusables()
    var first = f[0]
    var last = f[f.length - 1]
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus() } else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus() } else if (f.indexOf(document.activeElement) < 0) { e.preventDefault(); first.focus() }
  })
})()
