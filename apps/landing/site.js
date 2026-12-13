/* Script des pages intérieures (issue #178, gabarit de la designeuse) : sous-menu « Fonctionnalités » de la
   barre, tiroir mobile pleine hauteur (page bloquée, focus piégé, fonctions en accordéon). Échap ferme ce qui
   est ouvert ; un clic hors du sous-menu le ferme ; un lien du tiroir le ferme. Sans script, le contenu reste
   lisible et le pied mène à toutes les pages. Libellés du bouton lus dans data-open / data-close (une seule
   copie du script pour les deux langues). */
(function () {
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
