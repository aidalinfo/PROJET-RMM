/*
 * Écrans dessinés en canvas 2D pour la landing du produit.
 *
 * Deux usages : texture émissive des écrans de la scène 3D, et repli 2D (sans WebGL ou en mouvement
 * réduit), où le même dessin s'affiche dans un <canvas> de la page. Les interfaces suivent la console
 * (barre latérale sombre, contenu clair, accent bleu) ; les noms de postes et de personnes sont des
 * exemples. Aucun texte de ces dessins n'est porteur de sens seul : la page le dit en HTML à côté.
 *
 * Script classique (pas un module) pour rester chargeable en file://.
 */
(function () {
  'use strict';

  var C = {
    accent: '#156cdd', accentSoft: '#e8f0fc', accentInk: '#ffffff',
    bg: '#f5f6f8', surface: '#ffffff', surface2: '#eff1f4', border: '#e1e4e9',
    text: '#1b1f27', text2: '#555c67', text3: '#7d848f',
    side: '#181b21', sideActive: '#262a33', sideText: '#eef0f3', sideText2: '#a3a9b3',
    ok: '#1d7f47', okSoft: '#e3f3e9', warn: '#8a5d00', warnSoft: '#fbf0d9',
    err: '#bf2f1c', errSoft: '#fbe6e2', term: '#0f1217', termText: '#d7dce4'
  };
  var SANS = '"IBM Plex Sans", system-ui, sans-serif';
  var MONO = '"IBM Plex Mono", ui-monospace, monospace';
  var DISP = '"Archivo", "Arial Narrow", sans-serif';

  function rr(ctx, x, y, w, h, r) {
    r = Math.min(r, w / 2, h / 2);
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.arcTo(x + w, y, x + w, y + h, r);
    ctx.arcTo(x + w, y + h, x, y + h, r);
    ctx.arcTo(x, y + h, x, y, r);
    ctx.arcTo(x, y, x + w, y, r);
    ctx.closePath();
  }
  function fillRR(ctx, x, y, w, h, r, color) { rr(ctx, x, y, w, h, r); ctx.fillStyle = color; ctx.fill(); }
  function strokeRR(ctx, x, y, w, h, r, color, lw) { rr(ctx, x, y, w, h, r); ctx.strokeStyle = color; ctx.lineWidth = lw || 1; ctx.stroke(); }
  function t(ctx, s, x, y, size, color, opt) {
    opt = opt || {};
    ctx.font = (opt.weight || 400) + ' ' + size + 'px ' + (opt.font || SANS);
    ctx.fillStyle = color;
    ctx.textAlign = opt.align || 'left';
    ctx.textBaseline = opt.base || 'alphabetic';
    if (opt.max) {
      var str = s;
      while (ctx.measureText(str).width > opt.max && str.length > 2) str = str.slice(0, -2) + '…';
      s = str;
    }
    ctx.fillText(s, x, y);
    return ctx.measureText(s).width;
  }
  function line(ctx, x1, y1, x2, y2, color, lw) {
    ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2);
    ctx.strokeStyle = color; ctx.lineWidth = lw || 1; ctx.stroke();
  }
  function dot(ctx, x, y, r, color) { ctx.beginPath(); ctx.arc(x, y, r, 0, Math.PI * 2); ctx.fillStyle = color; ctx.fill(); }

  /* Pointeur du symbole, en coordonnées du symbole (0..512), pointe vers le haut gauche. */
  var POINTER = 'M213.491 200.053 L444.549 294.188 C448.613 295.844 451.183 299.891 450.954 304.273 C450.726 308.656 447.748 312.413 443.533 313.636 L342.863 342.863 L313.636 443.533 C312.413 447.748 308.656 450.726 304.273 450.954 C299.891 451.183 295.844 448.613 294.188 444.549 L200.053 213.491 C198.488 209.649 199.378 205.244 202.311 202.311 C205.244 199.378 209.649 198.488 213.491 200.053 Z';
  var FRAME = 'M40 134.259 C40 82.201 82.201 40 134.259 40 L322.778 40 C374.836 40 417.037 82.201 417.037 134.259 L417.037 247.992 L358.125 223.991 L358.125 134.259 C358.125 114.737 342.299 98.912 322.778 98.912 L134.259 98.912 C114.737 98.912 98.912 114.737 98.912 134.259 L98.912 322.778 C98.912 342.299 114.737 358.125 134.259 358.125 L223.991 358.125 L247.992 417.037 L134.259 417.037 C82.201 417.037 40 374.836 40 322.778 Z';
  var pointerPath = null, framePath = null;
  function symbolPaths() {
    if (!pointerPath && typeof Path2D !== 'undefined') { pointerPath = new Path2D(POINTER); framePath = new Path2D(FRAME); }
  }
  /* Curseur de souris : le pointeur du symbole, pointe en (x, y). */
  function cursor(ctx, x, y, size, color) {
    symbolPaths();
    if (!pointerPath) return;
    ctx.save();
    ctx.translate(x, y);
    var k = size / 250;
    ctx.scale(k, k);
    ctx.translate(-199, -199);
    ctx.shadowColor = 'rgba(0,0,0,.35)'; ctx.shadowBlur = 10 / k; ctx.shadowOffsetY = 3 / k;
    ctx.fillStyle = color || '#fff';
    ctx.fill(pointerPath);
    ctx.shadowColor = 'transparent';
    ctx.lineWidth = 14; ctx.strokeStyle = color === '#fff' || !color ? '#13161c' : '#fff';
    ctx.stroke(pointerPath);
    ctx.restore();
  }
  function symbol(ctx, x, y, size, color) {
    symbolPaths();
    if (!framePath) return;
    ctx.save(); ctx.translate(x, y); var k = size / 512; ctx.scale(k, k);
    ctx.fillStyle = color; ctx.fill(framePath); ctx.fill(pointerPath); ctx.restore();
  }

  /* Bureau d'un poste distant, générique (pas de marque) : fond, fenêtre, barre des tâches. */
  function remoteDesktop(ctx, x, y, w, h, opt) {
    opt = opt || {};
    ctx.save(); rr(ctx, x, y, w, h, 6); ctx.clip();
    var g = ctx.createLinearGradient(x, y, x + w, y + h);
    g.addColorStop(0, '#24456f'); g.addColorStop(.55, '#2f6aa8'); g.addColorStop(1, '#8fb7de');
    ctx.fillStyle = g; ctx.fillRect(x, y, w, h);
    // collines douces en fond
    ctx.fillStyle = 'rgba(255,255,255,.08)';
    ctx.beginPath(); ctx.moveTo(x, y + h * .78);
    ctx.bezierCurveTo(x + w * .3, y + h * .55, x + w * .55, y + h * .9, x + w, y + h * .62);
    ctx.lineTo(x + w, y + h); ctx.lineTo(x, y + h); ctx.fill();
    // icônes du bureau
    var labels = ['Documents', 'Corbeille', 'Compta 2026'];
    for (var i = 0; i < labels.length; i++) {
      var iy = y + 24 + i * (h * .14);
      fillRR(ctx, x + 24, iy, w * .035, w * .028, 4, i === 1 ? 'rgba(255,255,255,.55)' : '#f2c14e');
      t(ctx, labels[i], x + 24 + w * .0175, iy + w * .028 + 16, Math.max(11, w * .0095), '#fff', { align: 'center' });
    }
    // fenêtre
    var fx = x + w * .2, fy = y + h * .12, fw = w * .56, fh = h * .62;
    ctx.save(); ctx.shadowColor = 'rgba(0,0,0,.35)'; ctx.shadowBlur = 30; ctx.shadowOffsetY = 10;
    fillRR(ctx, fx, fy, fw, fh, 8, '#fbfbfc'); ctx.restore();
    var s = Math.max(12, w * .0115);
    t(ctx, opt.title || 'Imprimantes et scanners', fx + 18, fy + s * 2.1, s, C.text, { weight: 600 });
    line(ctx, fx + fw - s * 4.6, fy + s * 1.7, fx + fw - s * 3.6, fy + s * 1.7, C.text3, 1.5);
    t(ctx, '×', fx + fw - s * 1.8, fy + s * 2.1, s * 1.2, C.text3);
    line(ctx, fx, fy + s * 3.3, fx + fw, fy + s * 3.3, C.border, 1);
    var items = opt.items || [['Imprimante accueil', 'File en pause', 'warn'], ['Imprimante comptabilité', 'Prête', 'ok'], ['Imprimer vers PDF', 'Prête', 'ok']];
    for (var k = 0; k < items.length; k++) {
      var ly = fy + s * 4.4 + k * s * 3.6;
      if (k === 0 && opt.select !== false) fillRR(ctx, fx + 10, ly - 6, fw - 20, s * 3.2, 6, C.accentSoft);
      fillRR(ctx, fx + 22, ly + 2, s * 2.2, s * 2, 4, '#c9d0da');
      fillRR(ctx, fx + 22 + s * .35, ly + 2 + s * 1.3, s * 1.5, s * .45, 2, '#9aa4b2');
      t(ctx, items[k][0], fx + 22 + s * 3, ly + s * 1.1, s, C.text, { weight: 500 });
      t(ctx, items[k][1], fx + 22 + s * 3, ly + s * 2.3, s * .85, items[k][2] === 'warn' ? C.warn : C.text2);
    }
    // barre des tâches
    ctx.fillStyle = 'rgba(16,22,32,.82)'; ctx.fillRect(x, y + h - h * .075, w, h * .075);
    var bh = h * .075;
    for (var b = 0; b < 6; b++) fillRR(ctx, x + w / 2 - 3 * bh + b * bh + bh * .2, y + h - bh * .8, bh * .6, bh * .6, 5, b === 2 ? 'rgba(255,255,255,.55)' : 'rgba(255,255,255,.22)');
    t(ctx, opt.clock || '09:41', x + w - 16, y + h - bh * .38, Math.max(11, bh * .32), '#fff', { align: 'right' });
    ctx.restore();
  }

  /* ---------- Les huit écrans de fonctions : captures de la vraie console ----------
   *
   * Chaque écran est une capture de la console (captures/<clé>.webp, 2048 x 1280, données fictives),
   * produite par tools/landing-captures (workflow landing-captures.yml). Par-dessus, seule une petite
   * animation est dessinée, dans les zones relevées à la capture (captures/captures.js, unités
   * 1600 x 1000 comme le dessin) : curseur sur le bureau distant, frappe dans le terminal, halo sur
   * l'élément clé des autres écrans.
   */
  var ORDER = ['bureau', 'paquets', 'powershell', 'journaux', 'terminal', 'fichiers', 'maj', 'ia'];
  var RECTS = window.ECRANS_CAPTURES || {};
  var IMG = {};
  var listeners = [];
  var BASE = (function () {
    var s = document.currentScript && document.currentScript.src;
    return s ? s.replace(/[^/]*$/, '') + 'captures/' : 'captures/';
  })();
  /* Charge une capture ; `done` est appelé une fois, image chargée ou non. */
  function loadCapture(key, done) {
    if (IMG[key]) { if (done) done(); return; }
    var img = new Image();
    img.decoding = 'async';
    img.onload = function () {
      IMG[key] = img;
      listeners.forEach(function (fn) { fn(key); });
      if (done) done();
    };
    img.onerror = function () { if (done) done(); };
    img.src = BASE + key + '.webp';
  }
  /* Appelé à chaque capture chargée (la scène et le repli repeignent l'écran affiché). */
  function onCapture(fn) { listeners.push(fn); }

  /* Temps d'animation (secondes) pendant le dessin ; null = image fixe. */
  var TM = null;
  function blink(period) { return TM == null ? true : (TM % period) < period / 2; }
  function pad(r, p) { return [r[0] - p, r[1] - p, r[2] + 2 * p, r[3] + 2 * p]; }

  /* Halo bleu qui respire autour d'un élément (ligne, bouton). */
  function focus(ctx, r) {
    if (!r) return;
    var a = TM == null ? 0.6 : 0.35 + 0.35 * (0.5 + 0.5 * Math.sin(TM * 2.6));
    ctx.save();
    ctx.globalAlpha = a * 0.22; fillRR(ctx, r[0], r[1], r[2], r[3], 8, C.accent);
    ctx.globalAlpha = a; strokeRR(ctx, r[0] + 1, r[1] + 1, r[2] - 2, r[3] - 2, 8, C.accent, 2.5);
    ctx.restore();
  }
  /* Bureau distant : le pointeur va et vient sur l'image du poste. `cursorZone` borne sa course (seule
     cette zone est renvoyée au GPU) : les deux restent ensemble. */
  function cursorBase(r) { return [r[0] + r[2] * 0.42, r[1] + Math.min(r[3], 1000 - r[1]) * 0.3]; }
  function cursorZone(r) { var b = cursorBase(r); return [b[0] - 12, b[1] - 40, r[2] * 0.08 + 70, 160]; }
  function desktopCursor(ctx, r) {
    if (!r) return;
    var b = cursorBase(r), cx = b[0], cy = b[1];
    if (TM != null) {
      var ph = (TM % 6) / 6, e = 0.5 - 0.5 * Math.cos(ph * Math.PI * 2);
      cx += r[2] * 0.08 * e; cy += 30 * Math.sin(ph * Math.PI * 2) + 70 * e;
    }
    cursor(ctx, cx, cy, 48, '#fff');
  }
  /* Terminal : une commande se tape après la dernière invite, puis s'efface et recommence. */
  var TYPED = 'systemctl reload smbd';
  function terminalTyping(ctx, r, term) {
    if (!r || !term) return;
    var h = r[3], size = Math.round(h * 0.62);
    var n = TM == null ? 0 : Math.max(0, Math.min(TYPED.length, Math.floor((TM % 8) * 7 - 7)));
    ctx.save();
    ctx.fillStyle = C.term; ctx.fillRect(r[0], r[1], term[0] + term[2] - r[0] - 8, h);
    ctx.font = '400 ' + size + 'px ' + MONO;
    ctx.textBaseline = 'middle';
    ctx.fillStyle = '#dadee5';
    var txt = TYPED.slice(0, n);
    ctx.fillText(txt, r[0], r[1] + h / 2 + 1);
    if (blink(1)) { ctx.fillStyle = '#68d7a1'; ctx.fillRect(r[0] + ctx.measureText(txt).width, r[1], r[2], h); }
    ctx.restore();
  }
  var OVERLAY = {
    bureau: function (ctx, R) { desktopCursor(ctx, R.desktop); },
    terminal: function (ctx, R) { terminalTyping(ctx, R.cursor, R.terminal); }
  };

  /* Dessine la fonction `key` sur tout le canvas (W x H en unités de dessin 1600 x 1000). */
  function drawFunction(ctx, key, W, H, tm) {
    W = W || 1600; H = H || 1000;
    if (!IMG[key]) loadCapture(key);
    TM = tm == null ? null : tm;
    ctx.save();
    ctx.scale(W / 1600, H / 1000);
    ctx.fillStyle = C.bg; ctx.fillRect(0, 0, 1600, 1000);
    if (IMG[key]) {
      ctx.drawImage(IMG[key], 0, 0, 1600, 1000);
      var R = RECTS[key] || {};
      (OVERLAY[key] || function () { focus(ctx, R.focus && pad(R.focus, 4)); })(ctx, R);
    }
    ctx.restore();
    TM = null;
  }
  /* Zones animées de chaque écran (unités 1600 x 1000) : seules elles sont renvoyées au GPU. */
  var LIVE = {};
  ORDER.forEach(function (key) {
    var R = RECTS[key] || {}, z = [];
    if (R.desktop) z.push(cursorZone(R.desktop));
    if (R.cursor && R.terminal) z.push([R.cursor[0], R.cursor[1], R.terminal[0] + R.terminal[2] - R.cursor[0], R.cursor[3]]);
    if (R.focus) z.push(pad(R.focus, 6));
    LIVE[key] = z.map(function (r) { return r.map(Math.round); });
  });

  /* ---------- Petits écrans du parc (atlas) ---------- */
  function smallWin(ctx, x, y, w, h, variant) {
    ctx.save(); ctx.beginPath(); ctx.rect(x, y, w, h); ctx.clip();
    var g = ctx.createLinearGradient(x, y, x + w, y + h);
    var pal = [['#1e3d63', '#3c79b8'], ['#2a3a2f', '#5f8a6a'], ['#3b2f4d', '#8a6fa8'], ['#20333d', '#4b8ba3']][variant % 4];
    g.addColorStop(0, pal[0]); g.addColorStop(1, pal[1]);
    ctx.fillStyle = g; ctx.fillRect(x, y, w, h);
    // fenêtre d'application (tableur ou document)
    var fx = x + w * .08, fy = y + h * .08, fw = w * .74, fh = h * .74;
    fillRR(ctx, fx, fy, fw, fh, 4, '#fafbfc');
    ctx.fillStyle = variant % 2 ? '#2b6a3f' : '#1f5fb8'; ctx.fillRect(fx, fy, fw, h * .07);
    if (variant % 2) {
      for (var r = 0; r < 9; r++) for (var c = 0; c < 6; c++) {
        ctx.strokeStyle = '#dfe3e8'; ctx.lineWidth = 1;
        ctx.strokeRect(fx + 6 + c * (fw - 12) / 6, fy + h * .1 + r * h * .065, (fw - 12) / 6, h * .065);
        if ((r * 7 + c * 3 + variant) % 4 === 0) { ctx.fillStyle = '#9aa3ae'; ctx.fillRect(fx + 10 + c * (fw - 12) / 6, fy + h * .1 + r * h * .065 + h * .025, (fw - 12) / 6 * .6, h * .016); }
      }
    } else {
      for (var l = 0; l < 11; l++) {
        ctx.fillStyle = l === 0 ? '#3a404a' : '#aab2bd';
        ctx.fillRect(fx + fw * .12, fy + h * .13 + l * h * .052, fw * (l === 0 ? .4 : (.76 - ((l * 37) % 5) * .06)), l === 0 ? h * .028 : h * .016);
      }
    }
    ctx.fillStyle = 'rgba(14,20,30,.85)'; ctx.fillRect(x, y + h * .91, w, h * .09);
    for (var b = 0; b < 5; b++) fillRR(ctx, x + w * .38 + b * w * .05, y + h * .925, w * .035, h * .06, 2, b === 1 ? 'rgba(255,255,255,.6)' : 'rgba(255,255,255,.25)');
    ctx.restore();
  }
  function smallLinux(ctx, x, y, w, h) {
    ctx.save(); ctx.beginPath(); ctx.rect(x, y, w, h); ctx.clip();
    ctx.fillStyle = '#12161c'; ctx.fillRect(x, y, w, h);
    ctx.fillStyle = '#1e242d'; ctx.fillRect(x, y, w, h * .07);
    var s = h * .055;
    var L = ['$ systemctl status nginx', '● nginx.service - active (running)', '$ df -h /var', '/dev/sda2  98G  41G  52G  44%', '$ uptime', ' 09:41  up 12 days, 2 users', '$ _'];
    for (var i = 0; i < L.length; i++) t(ctx, L[i], x + w * .05, y + h * .17 + i * s * 1.6, s, i % 2 ? '#c9d1db' : '#7fd4a0', { font: MONO });
    ctx.restore();
  }
  function smallMac(ctx, x, y, w, h) {
    ctx.save(); ctx.beginPath(); ctx.rect(x, y, w, h); ctx.clip();
    var g = ctx.createLinearGradient(x, y, x, y + h);
    g.addColorStop(0, '#d8a27a'); g.addColorStop(.5, '#a8577b'); g.addColorStop(1, '#3d3266');
    ctx.fillStyle = g; ctx.fillRect(x, y, w, h);
    ctx.fillStyle = 'rgba(255,255,255,.55)'; ctx.fillRect(x, y, w, h * .05);
    fillRR(ctx, x + w * .14, y + h * .14, w * .66, h * .6, 6, 'rgba(250,250,252,.96)');
    for (var i = 0; i < 3; i++) dot(ctx, x + w * .17 + i * w * .025, y + h * .18, h * .012, ['#e5534b', '#e5b84b', '#4bbf6b'][i]);
    for (var l = 0; l < 7; l++) { ctx.fillStyle = '#b3bac4'; ctx.fillRect(x + w * .2, y + h * .26 + l * h * .06, w * (.48 - (l % 3) * .08), h * .018); }
    fillRR(ctx, x + w * .25, y + h * .88, w * .5, h * .09, 8, 'rgba(255,255,255,.35)');
    ctx.restore();
  }
  function smallLogin(ctx, x, y, w, h) {
    ctx.save(); ctx.beginPath(); ctx.rect(x, y, w, h); ctx.clip();
    var g = ctx.createRadialGradient(x + w * .5, y + h * .4, 10, x + w * .5, y + h * .5, w * .7);
    g.addColorStop(0, '#2c5a8f'); g.addColorStop(1, '#0d1a2b');
    ctx.fillStyle = g; ctx.fillRect(x, y, w, h);
    t(ctx, '09:41', x + w * .5, y + h * .38, h * .16, '#fff', { align: 'center', weight: 300 });
    t(ctx, 'mardi 2 décembre', x + w * .5, y + h * .48, h * .05, 'rgba(255,255,255,.8)', { align: 'center' });
    ctx.restore();
  }
  function smallConsole(ctx, x, y, w, h) {
    ctx.save(); ctx.beginPath(); ctx.rect(x, y, w, h); ctx.clip();
    ctx.translate(x, y); ctx.scale(w / 1600, h / 1000);
    drawFunction(ctx, 'bureau', 1600, 1000);
    ctx.restore();
  }
  function smallPhone(ctx, x, y, w, h) {
    ctx.save(); ctx.beginPath(); ctx.rect(x, y, w, h); ctx.clip();
    var g = ctx.createLinearGradient(x, y, x, y + h);
    g.addColorStop(0, '#1b2b45'); g.addColorStop(1, '#0b121e');
    ctx.fillStyle = g; ctx.fillRect(x, y, w, h);
    var s = w * .07;
    t(ctx, '09:41', x + w * .08, y + h * .05, s, '#fff', { weight: 600 });
    fillRR(ctx, x + w * .06, y + h * .3, w * .88, h * .36, w * .06, '#ffffff');
    symbol(ctx, x + w * .1, y + h * .32, w * .18, C.accent);
    t(ctx, 'Demande', x + w * .12, y + h * .44, s * 1.05, C.text, { weight: 700 });
    t(ctx, 'd’assistance', x + w * .12, y + h * .485, s * 1.05, C.text, { weight: 700 });
    fillRR(ctx, x + w * .12, y + h * .55, w * .76, h * .065, w * .05, C.accent);
    t(ctx, 'Accepter', x + w * .5, y + h * .594, s, '#fff', { align: 'center', weight: 600 });
    ctx.restore();
  }

  /*
   * Atlas des petits écrans : `cells` cellules de cw x ch. kinds[i] dit le contenu.
   * Renvoie le canvas.
   */
  function buildAtlas(kinds, cw, ch, cols) {
    var rows = Math.ceil(kinds.length / cols);
    var cv = document.createElement('canvas');
    cv.width = cw * cols; cv.height = ch * rows;
    var ctx = cv.getContext('2d');
    for (var i = 0; i < kinds.length; i++) {
      var x = (i % cols) * cw, y = Math.floor(i / cols) * ch, k = kinds[i];
      if (k.indexOf('win') === 0) smallWin(ctx, x, y, cw, ch, +k.slice(3) || 0);
      else if (k === 'linux') smallLinux(ctx, x, y, cw, ch);
      else if (k === 'mac') smallMac(ctx, x, y, cw, ch);
      else if (k === 'login') smallLogin(ctx, x, y, cw, ch);
      else if (k === 'console') smallConsole(ctx, x, y, cw, ch);
      else if (k === 'phone') smallPhone(ctx, x, y, cw, ch);
    }
    return cv;
  }

  /*
   * Prêt à dessiner : polices des dessins et capture du bureau (premier écran des fonctions, et
   * miniature de l'atlas), sans bloquer plus de 2,5 s. Les sept autres captures se chargent ensuite en
   * arrière-plan ; `onCapture` prévient de chacune.
   */
  function ready() {
    var fonts = !document.fonts || !document.fonts.load ? Promise.resolve() : Promise.all([
      document.fonts.load('400 16px "IBM Plex Sans"'), document.fonts.load('600 16px "IBM Plex Sans"'),
      document.fonts.load('400 16px "IBM Plex Mono"'), document.fonts.load('700 30px "Archivo"')
    ]);
    var first = new Promise(function (r) { loadCapture('bureau', r); });
    return Promise.race([Promise.all([fonts, first]), new Promise(function (r) { setTimeout(r, 2500); })]).then(function () {
      ORDER.forEach(function (key) { loadCapture(key); });
    });
  }

  window.Ecrans = {
    ORDER: ORDER, drawFunction: drawFunction, LIVE: LIVE, buildAtlas: buildAtlas, ready: ready, onCapture: onCapture,
    remoteDesktop: remoteDesktop, cursor: cursor, symbol: symbol, colors: C
  };
})();
