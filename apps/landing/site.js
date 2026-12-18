/* Script du site (issues #178 et #237) : menus de la barre (entrée-lien changée en bouton, au clic ou au clavier,
   un seul ouvert, flèche bas pour entrer, Échap et clic ailleurs ferment, le focus qui sort ferme), tiroir mobile
   pleine hauteur (page bloquée, focus piégé, accordéon à un seul groupe ouvert), barre de l'accueil qui se fonce au défilement ; un lien du tiroir le ferme. Sans script, le contenu reste
   lisible et le pied mène à toutes les pages. Libellés du bouton lus dans data-open / data-close (une seule
   copie du script pour les deux langues).
   Formulaires `form[data-lead]` (issue #205) : envoi en JSON à la console, qui les relaie à Brevo. L'adresse du
   point d'entrée vient de `/config.json` (CONSOLE_URL du serveur du site), jamais de la page. Console absente ou
   injoignable (réseau, 5xx, délai dépassé, défi ALTCHA impossible) : message et courriel de repli (`data-fallback`,
   issue #217) ; succès : message de confirmation. */
(function () {
  var configPromise
  /** Configuration publique du serveur du site (`/config.json`) : adresses du point d'entrée et du défi, ou `null`. */
  function siteConfig () {
    if (!configPromise) {
      configPromise = fetch('/config.json', { cache: 'no-store' }).then(function (r) { return r.json() }).then(function (c) { return c || {} }, function () { return {} })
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
  /** Délai d'envoi au-delà duquel la console est tenue pour injoignable (repli par courriel). */
  var LEAD_TIMEOUT_MS = 15000
  document.querySelectorAll('form[data-lead]').forEach(function (form) {
    var status = form.querySelector('.lead-s')
    var button = form.querySelector('button[type=submit]')
    var widget = form.querySelector('altcha-widget')
    var payload = ''
    // repli sans script (paragraphe sous le formulaire) : le script prend le relais, lien proposé en cas d'échec
    var staticFallback = form.dataset.fallback && form.parentNode ? form.parentNode.querySelector('.lead-repli') : null
    if (staticFallback) staticFallback.hidden = true
    /** Message de l'attribut `data-<key>` ; `fallback` : suivi du courriel de repli (console absente ou injoignable). */
    function say (key, ok, fallback) {
      status.textContent = form.dataset[key]
      status.classList.toggle('lead-ok', !!ok)
      if (fallback && form.dataset.fallback) {
        var a = document.createElement('a')
        a.href = form.dataset.fallback
        a.textContent = form.dataset.fallbackLabel
        status.appendChild(document.createTextNode(' ' + form.dataset.fallbackText + ' '))
        status.appendChild(a)
        status.appendChild(document.createTextNode('.'))
      }
    }
    function resetWidget () { payload = ''; if (widget && widget.reset) widget.reset() }
    if (widget) {
      widget.addEventListener('statechange', function (e) {
        var state = e.detail && e.detail.state
        payload = state === 'verified' ? e.detail.payload || '' : ''
        // défi impossible à obtenir : la console ne répond pas
        if (state === 'error') say('unavailable', false, true)
      })
    }
    // Le widget n'est chargé (et le défi demandé) que lorsque le formulaire approche de l'écran.
    function start () {
      siteConfig().then(function (c) {
        if (!widget) return
        if (!c.challengeUrl) { widget.hidden = true; return }
        widget.setAttribute('challengeurl', c.challengeUrl)
        return loadWidget()
      }).catch(function () { say('error', false, true) })
    }
    if ('IntersectionObserver' in window) {
      var io = new IntersectionObserver(function (entries) { if (entries.some(function (en) { return en.isIntersecting })) { io.disconnect(); start() } }, { rootMargin: '300px' })
      io.observe(form)
    } else start()
    /** POST JSON borné par LEAD_TIMEOUT_MS : au-delà, la promesse est rejetée (repli). */
    function post (url, body) {
      var ctrl = typeof AbortController === 'function' ? new AbortController() : null
      var timer = setTimeout(function () { if (ctrl) ctrl.abort() }, LEAD_TIMEOUT_MS)
      var sent = fetch(url, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body), signal: ctrl ? ctrl.signal : undefined })
      var late = new Promise(function (resolve, reject) { setTimeout(function () { reject(new Error('timeout')) }, LEAD_TIMEOUT_MS) })
      return Promise.race([sent, late]).then(function (r) { clearTimeout(timer); return r }, function (e) { clearTimeout(timer); throw e })
    }
    form.addEventListener('submit', function (e) {
      e.preventDefault()
      if (!form.elements.consent.checked) { say('consent'); form.elements.consent.focus(); return }
      if (!form.checkValidity()) { say('invalid'); form.reportValidity(); return }
      button.disabled = true
      siteConfig().then(function (c) {
        // console non configurée (CONSOLE_URL absente) : message clair et courriel de repli
        if (!c.leadUrl) { say('unavailable', false, true); return }
        if (!payload) { say('captcha'); return }
        say('wait')
        return post(c.leadUrl, leadBody(form, payload)).then(function (r) {
          // un défi ne sert qu'une fois : le widget repart vierge après chaque envoi
          resetWidget()
          if (r.ok) {
            form.reset()
            say('ok', true)
          } else if (r.status === 429) {
            say('limit')
          } else if (r.status === 400) {
            return r.json().then(function (j) { say(j && j.error === 'captcha_failed' ? 'captcha' : 'invalid') }, function () { say('invalid') })
          } else if (r.status >= 500) {
            say('unavailable', false, true)
          } else {
            say('error', false, true)
          }
        })
      }).catch(function () { say('error', false, true) }).then(function () { button.disabled = false })
    })
  })

  // ---------- Navigation (issue #237) : menus de la barre, tiroir mobile ----------
  var nav = document.getElementById('nav')
  var bg = document.getElementById('burger')
  var dr = document.getElementById('drawer')
  if (!nav) return
  document.documentElement.classList.add('js')

  /** Ouvre ou ferme le bloc que commande un bouton `aria-controls`. */
  function toggle (btn, open) {
    btn.setAttribute('aria-expanded', open)
    document.getElementById(btn.getAttribute('aria-controls')).hidden = !open
  }
  // barre : l'entrée-lien d'un menu (repli sans script) devient un bouton de menu (motif « disclosure »)
  var menus = [].slice.call(nav.querySelectorAll('a.ouvre')).map(function (link) {
    var b = document.createElement('button')
    b.type = 'button'
    b.className = link.className
    b.innerHTML = link.innerHTML
    b.setAttribute('aria-controls', link.getAttribute('aria-controls'))
    b.setAttribute('aria-expanded', 'false')
    link.parentNode.replaceChild(b, link)
    document.getElementById(b.getAttribute('aria-controls')).hidden = true
    return b
  })
  /** Bouton de menu de la barre dont le panneau est ouvert, s'il y en a un. */
  function opened () { return menus.filter(function (b) { return b.getAttribute('aria-expanded') === 'true' })[0] }
  function closeMenus () { menus.forEach(function (b) { toggle(b, false) }) }
  // un seul menu ouvert à la fois, au clic ou au clavier (Entrée, Espace), jamais au survol seul
  menus.forEach(function (b) {
    b.addEventListener('click', function () {
      var open = b.getAttribute('aria-expanded') !== 'true'
      closeMenus()
      toggle(b, open)
      paint()
    })
    // flèche vers le bas : ouvre et place le focus sur le premier lien
    b.addEventListener('keydown', function (e) {
      if (e.key !== 'ArrowDown') return
      e.preventDefault()
      closeMenus()
      toggle(b, true)
      paint()
      var first = document.getElementById(b.getAttribute('aria-controls')).querySelector('a')
      if (first) first.focus()
    })
  })
  // un clic ailleurs, ou le focus qui quitte le menu (Tab), le ferme
  document.addEventListener('click', function (e) {
    var o = opened()
    if (o && !o.parentNode.contains(e.target)) { toggle(o, false); paint() }
  })
  nav.addEventListener('focusin', function (e) {
    var o = opened()
    if (o && !o.parentNode.contains(e.target)) { toggle(o, false); paint() }
  })
  // tiroir : accordéon, un seul groupe ouvert à la fois
  var accords = dr ? [].slice.call(dr.querySelectorAll('button.ouvre')) : []
  accords.forEach(function (b) {
    b.addEventListener('click', function () {
      var open = b.getAttribute('aria-expanded') !== 'true'
      accords.forEach(function (o) { toggle(o, false) })
      toggle(b, open)
    })
  })

  // accueil : barre transparente en haut de page, foncée dès le défilement (ou menu ouvert) ; pages intérieures : toujours foncée
  var always = nav.classList.contains('solid')
  function paint () { nav.classList.toggle('solid', always || scrollY > 24 || !!opened() || (dr && dr.classList.contains('open'))) }
  addEventListener('scroll', paint, { passive: true })
  paint()

  if (!bg || !dr) return
  function isOpen () { return dr.classList.contains('open') }
  function set (open) {
    dr.classList.toggle('open', open)
    document.body.classList.toggle('verrou', open)
    bg.setAttribute('aria-expanded', open)
    bg.setAttribute('aria-label', open ? bg.dataset.close : bg.dataset.open)
    // le symbole garde son préfixe (symboles en ligne de l'accueil ou /icones.svg)
    var use = bg.querySelector('use')
    use.setAttribute('href', use.getAttribute('href').replace(open ? '#i-menu' : '#i-close', open ? '#i-close' : '#i-menu'))
    if (open) closeMenus()
    paint()
  }
  bg.addEventListener('click', function () { set(!isOpen()) })
  dr.querySelectorAll('a').forEach(function (a) { a.addEventListener('click', function () { set(false) }) })
  // le tiroir n'existe qu'en dessous de 960px : il se referme si la fenêtre s'élargit
  matchMedia('(min-width:961px)').addEventListener('change', function (m) { if (m.matches && isOpen()) set(false) })

  /** Éléments atteignables au clavier quand le tiroir est ouvert : le bouton, puis le tiroir. */
  function focusables () {
    return [bg].concat([].slice.call(dr.querySelectorAll('a,button')).filter(function (el) { return el.offsetParent !== null }))
  }
  addEventListener('keydown', function (e) {
    if (e.key === 'Escape') {
      var o = opened()
      if (o) { toggle(o, false); paint(); o.focus() } else if (isOpen()) { set(false); bg.focus() }
      return
    }
    if (e.key !== 'Tab' || !isOpen()) return
    var f = focusables()
    var first = f[0]
    var last = f[f.length - 1]
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus() } else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus() } else if (f.indexOf(document.activeElement) < 0) { e.preventDefault(); first.focus() }
  })
})()
