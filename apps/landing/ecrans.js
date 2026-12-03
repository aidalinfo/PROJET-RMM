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
  function pill(ctx, s, x, y, kind, size) {
    size = size || 15;
    var map = { ok: [C.okSoft, C.ok], warn: [C.warnSoft, C.warn], err: [C.errSoft, C.err], info: [C.accentSoft, C.accent], mute: [C.surface2, C.text2] };
    var c = map[kind] || map.mute;
    ctx.font = '500 ' + size + 'px ' + SANS;
    var w = ctx.measureText(s).width + size * 1.5 + 8;
    fillRR(ctx, x, y - size * 1.05, w, size * 1.6, size * 0.8, c[0]);
    dot(ctx, x + size * 0.75, y - size * 0.25, size * 0.24, c[1]);
    t(ctx, s, x + size * 1.25, y + size * 0.1, size, c[1], { weight: 500 });
    return w;
  }
  function button(ctx, s, x, y, h, primary, size) {
    size = size || 16;
    ctx.font = '500 ' + size + 'px ' + SANS;
    var w = ctx.measureText(s).width + size * 1.8;
    if (primary) fillRR(ctx, x, y, w, h, 7, C.accent);
    else { fillRR(ctx, x, y, w, h, 7, C.surface); strokeRR(ctx, x + .5, y + .5, w - 1, h - 1, 7, C.border, 1.5); }
    t(ctx, s, x + w / 2, y + h / 2 + 1, size, primary ? C.accentInk : C.text, { weight: 500, align: 'center', base: 'middle' });
    return w;
  }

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

  /* Gabarit de la console : barre latérale sombre, barre du haut avec fil d'Ariane. */
  var NAV = ['Appareils', 'Événements', 'Scripts', 'Journaux Windows', 'Paquets', 'Déploiements',
    'Fenêtres de maintenance', 'Mises à jour de l’agent', 'Actions des agents IA', 'Utilisateurs', 'Paramètres'];
  function consoleChrome(ctx, W, H, active, crumbs, org) {
    ctx.fillStyle = C.bg; ctx.fillRect(0, 0, W, H);
    var sw = 280;
    ctx.fillStyle = C.side; ctx.fillRect(0, 0, sw, H);
    symbol(ctx, 26, 24, 34, C.accent);
    t(ctx, window.PRODUCT_NAME || '', 70, 50, 22, C.sideText, { weight: 700, font: DISP });
    fillRR(ctx, 20, 82, sw - 40, 46, 8, C.sideActive);
    t(ctx, 'Organisation', 36, 101, 12, C.sideText2, { weight: 500 });
    t(ctx, org || 'Cabinet comptable', 36, 120, 16, C.sideText, { weight: 600, max: sw - 80 });
    t(ctx, '▾', sw - 44, 112, 14, C.sideText2);
    var y = 168;
    for (var i = 0; i < NAV.length; i++) {
      var on = NAV[i] === active;
      if (on) fillRR(ctx, 14, y - 26, sw - 28, 40, 8, C.sideActive);
      if (on) fillRR(ctx, 14, y - 18, 4, 24, 2, C.accent);
      // icône stylisée : petit carré arrondi
      strokeRR(ctx, 34, y - 16, 16, 16, 4, on ? '#fff' : C.sideText2, 1.6);
      t(ctx, NAV[i], 64, y - 2, 16, on ? '#fff' : C.sideText2, { weight: on ? 600 : 400 });
      if (NAV[i] === 'Actions des agents IA') {
        fillRR(ctx, sw - 56, y - 20, 28, 22, 11, C.accent);
        t(ctx, '1', sw - 42, y - 3, 13, '#fff', { weight: 600, align: 'center' });
      }
      y += 46;
    }
    t(ctx, 'a.martin · technicien', 34, H - 30, 14, C.sideText2);
    // barre du haut
    ctx.fillStyle = C.surface; ctx.fillRect(sw, 0, W - sw, 68);
    line(ctx, sw, 68.5, W, 68.5, C.border, 1);
    var x = sw + 32;
    for (var j = 0; j < crumbs.length; j++) {
      var last = j === crumbs.length - 1;
      x += t(ctx, crumbs[j], x, 41, 17, last ? C.text : C.text3, { weight: last ? 600 : 400 });
      if (!last) { x += 12; x += t(ctx, '›', x, 41, 17, C.text3); x += 12; }
    }
    return { x: sw + 32, y: 100, w: W - sw - 64, h: H - 132, sw: sw };
  }

  function table(ctx, x, y, w, cols, rows, opt) {
    opt = opt || {};
    var rh = opt.rh || 52, size = opt.size || 16;
    fillRR(ctx, x, y, w, rh * (rows.length + 1) + 2, 10, C.surface);
    strokeRR(ctx, x + .5, y + .5, w - 1, rh * (rows.length + 1) + 1, 10, C.border, 1.5);
    ctx.save(); rr(ctx, x, y, w, rh, 10); ctx.clip(); ctx.fillStyle = C.surface2; ctx.fillRect(x, y, w, rh); ctx.restore();
    var cx = x + 20;
    for (var c = 0; c < cols.length; c++) {
      t(ctx, cols[c].label, cx, y + rh / 2 + 5, size - 2, C.text2, { weight: 600 });
      cols[c].x = cx; cx += cols[c].w * (w - 40);
    }
    for (var r = 0; r < rows.length; r++) {
      var ry = y + rh * (r + 1);
      if (opt.hl === r) { ctx.save(); ctx.globalAlpha = opt.hlA == null ? .55 : opt.hlA; ctx.fillStyle = C.accentSoft; ctx.fillRect(x + 1, ry + 1, w - 2, rh - 1); ctx.restore(); }
      line(ctx, x, ry + .5, x + w, ry + .5, C.border, 1);
      for (var k = 0; k < cols.length; k++) {
        var cell = rows[r][k];
        var maxw = cols[k].w * (w - 40) - 16;
        if (cell && typeof cell === 'object') {
          if (cell.pill) pill(ctx, cell.pill, cols[k].x, ry + rh / 2 + 5, cell.kind, size - 2);
          else if (cell.bar != null) {
            fillRR(ctx, cols[k].x, ry + rh / 2 - 4, maxw, 8, 4, C.surface2);
            fillRR(ctx, cols[k].x, ry + rh / 2 - 4, Math.max(8, maxw * cell.bar), 8, 4, cell.color || C.accent);
          } else t(ctx, cell.text, cols[k].x, ry + rh / 2 + 6, size, cell.color || C.text, { weight: cell.weight || 400, font: cell.mono ? MONO : SANS, max: maxw });
        } else if (cell != null) {
          t(ctx, String(cell), cols[k].x, ry + rh / 2 + 6, size, k === 0 ? C.text : C.text2, { weight: k === 0 ? 500 : 400, font: cols[k].mono ? MONO : SANS, max: maxw });
        }
      }
    }
    return rh * (rows.length + 1);
  }

  function heading(ctx, x, y, title, sub) {
    t(ctx, title, x, y, 30, C.text, { weight: 700, font: DISP });
    if (sub) t(ctx, sub, x, y + 30, 16, C.text2);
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

  /* ---------- Les huit écrans de fonctions (format 16:10) ---------- */
  var F = {};
  /* Temps d'animation (secondes) pendant le dessin ; null = image fixe, valeurs de référence. */
  var TM = null;
  function loop(period, a, b) { if (TM == null) return a; var f = (TM % period) / period; return a + (b - a) * f; }
  function blink(period) { return TM == null ? true : (TM % period) < period / 2; }
  function clock(base) {
    if (TM == null) return base;
    var p = base.split(':').map(Number), s = p[0] * 3600 + p[1] * 60 + p[2] + Math.floor(TM);
    return [Math.floor(s / 3600) % 24, Math.floor(s / 60) % 60, s % 60].map(function (v) { return String(v).padStart(2, '0'); }).join(':');
  }

  F.bureau = function (ctx, W, H) {
    var r = consoleChrome(ctx, W, H, 'Appareils', ['Appareils', 'PC-ACCUEIL-01', 'Bureau distant']);
    // barre de session
    pill(ctx, 'Session ouverte · ' + clock('00:04:12'), r.x, r.y + 20, 'ok', 16);
    button(ctx, 'Terminer', r.x + r.w - 118, r.y - 4, 40, true, 16);
    button(ctx, 'Raccourcis', r.x + r.w - 262, r.y - 4, 40, false, 16);
    button(ctx, 'Écran 1', r.x + r.w - 380, r.y - 4, 40, false, 16);
    var dy = r.y + 56, dh = r.h - 56;
    remoteDesktop(ctx, r.x, dy, r.w, dh, {});
    var cx = r.x + r.w * .43, cy = dy + dh * .3;
    if (TM != null) { var ph = (TM % 6) / 6, e = .5 - .5 * Math.cos(ph * Math.PI * 2); cx += r.w * .06 * e; cy += dh * .1 * Math.sin(ph * Math.PI * 2) * .5 + dh * .1 * e; }
    cursor(ctx, cx, cy, 46, '#fff');
  };

  F.paquets = function (ctx, W, H) {
    var r = consoleChrome(ctx, W, H, 'Déploiements', ['Déploiements', 'Mozilla.Firefox', 'Groupe Comptabilité']);
    heading(ctx, r.x, r.y + 20, 'Mozilla.Firefox', 'winget · portée machine · fenêtre de maintenance du groupe');
    pill(ctx, 'En cours', r.x + r.w - 130, r.y + 14, 'info', 16);
    // progression
    var py = r.y + 84;
    var pr = loop(7, .6, 1.0);
    t(ctx, Math.min(5, Math.floor(pr * 5 + 1e-6)) + ' installés sur 5', r.x, py, 16, C.text, { weight: 600 });
    fillRR(ctx, r.x + 170, py - 10, r.w - 170, 10, 5, C.surface2);
    fillRR(ctx, r.x + 170, py - 10, (r.w - 170) * pr, 10, 5, C.ok);
    table(ctx, r.x, py + 26, r.w, [
      { label: 'Poste', w: .26 }, { label: 'État', w: .2 }, { label: 'Détail', w: .54 }
    ], [
      ['PC-COMPTA-01', { pill: 'Installé', kind: 'ok' }, 'winget, code de sortie 0'],
      ['PC-COMPTA-02', { pill: 'Installé', kind: 'ok' }, 'winget, code de sortie 0'],
      ['PC-COMPTA-03', { pill: 'Installé', kind: 'ok' }, 'winget, code de sortie 0'],
      ['PC-COMPTA-04', { pill: 'Installation', kind: 'info' }, 'téléchargement, empreinte vérifiée'],
      ['PC-DIRECTION', { pill: 'Planifié', kind: 'mute' }, 'fenêtre de maintenance, 22:00'],
      ['PORTABLE-07', { pill: 'Hors ligne', kind: 'warn' }, 'reprise à la reconnexion']
    ], { rh: 60, size: 17 });
  };

  F.powershell = function (ctx, W, H) {
    var r = consoleChrome(ctx, W, H, 'Scripts', ['Scripts', 'Vider la file d’impression']);
    heading(ctx, r.x, r.y + 20, 'Vider la file d’impression', 'PowerShell · bibliothèque de l’organisation');
    button(ctx, 'Exécuter sur 4 postes', r.x + r.w - 236, r.y - 6, 44, true, 16);
    var cy = r.y + 70, ch = 210;
    fillRR(ctx, r.x, cy, r.w, ch, 10, C.term);
    var code = [
      ['Stop-Service', ' -Name Spooler -Force'],
      ['Remove-Item', ' "$env:SystemRoot\\System32\\spool\\PRINTERS\\*" -Force'],
      ['Start-Service', ' -Name Spooler'],
      ['Get-Service', ' Spooler | Select-Object Status']
    ];
    for (var i = 0; i < code.length; i++) {
      t(ctx, String(i + 1), r.x + 22, cy + 46 + i * 40, 16, '#5d6573', { font: MONO });
      var w = t(ctx, code[i][0], r.x + 60, cy + 46 + i * 40, 18, '#7fb2ff', { font: MONO });
      var w2 = t(ctx, code[i][1], r.x + 60 + w, cy + 46 + i * 40, 18, C.termText, { font: MONO });
      if (i === code.length - 1 && blink(1.1)) fillRR(ctx, r.x + 64 + w + w2, cy + 30 + i * 40, 10, 20, 1, '#d7dce4');
    }
    table(ctx, r.x, cy + ch + 24, r.w, [
      { label: 'Poste', w: .3 }, { label: 'Code', w: .14, mono: true }, { label: 'Sortie', w: .56, mono: true }
    ], [
      ['PC-COMPTA-01', { text: '0', mono: true, color: C.ok, weight: 600 }, { text: 'Running', mono: true }],
      ['PC-COMPTA-02', { text: '0', mono: true, color: C.ok, weight: 600 }, { text: 'Running', mono: true }],
      ['PC-COMPTA-03', { pill: 'en cours', kind: 'info' }, ''],
      ['PC-COMPTA-04', { pill: 'en attente', kind: 'mute' }, { text: 'poste hors ligne, expire dans 2 h', color: C.text2 }]
    ], { rh: 54, size: 17 });
  };

  F.journaux = function (ctx, W, H) {
    var r = consoleChrome(ctx, W, H, 'Journaux Windows', ['Appareils', 'PC-COMPTA-02', 'Journaux Windows', 'System']);
    var x = r.x;
    var tabs = ['System', 'Application', 'Security'];
    for (var i = 0; i < tabs.length; i++) {
      var w = button(ctx, tabs[i], x, r.y - 6, 40, i === 0, 16);
      x += w + 10;
    }
    pill(ctx, 'Erreur', r.x + r.w - 260, r.y + 20, 'err', 16);
    pill(ctx, 'Avertissement', r.x + r.w - 160, r.y + 20, 'warn', 16);
    table(ctx, r.x, r.y + 56, r.w, [
      { label: 'Heure', w: .1, mono: true }, { label: 'Niveau', w: .15 }, { label: 'Source', w: .22 }, { label: 'ID', w: .07, mono: true }, { label: 'Message', w: .46 }
    ], [
      [{ text: '08:12:44', mono: true }, { pill: 'Erreur', kind: 'err' }, 'Service Control Manager', { text: '7034', mono: true }, 'Le service Spouleur d’impression s’est arrêté de façon inattendue.'],
      [{ text: '08:12:41', mono: true }, { pill: 'Avert.', kind: 'warn' }, 'PrintService', { text: '372', mono: true }, 'Échec de l’impression du document.'],
      [{ text: '07:58:02', mono: true }, { pill: 'Info', kind: 'info' }, 'WindowsUpdateClient', { text: '19', mono: true }, 'Installation réussie d’une mise à jour.'],
      [{ text: '07:31:15', mono: true }, { pill: 'Avert.', kind: 'warn' }, 'Disk', { text: '153', mono: true }, 'Une nouvelle tentative a eu lieu sur le disque.'],
      [{ text: '07:30:58', mono: true }, { pill: 'Info', kind: 'info' }, 'Kernel-General', { text: '12', mono: true }, 'Le système d’exploitation a démarré.'],
      [{ text: '07:30:51', mono: true }, { pill: 'Info', kind: 'info' }, 'EventLog', { text: '6005', mono: true }, 'Le service Journal des événements a démarré.']
    ], { rh: 64, size: 17, hl: 0, hlA: TM == null ? .55 : .35 + .3 * (.5 + .5 * Math.sin(TM * 2.4)) });
    // détail sélectionné
    var dy = r.y + 56 + 64 * 7 + 22;
    fillRR(ctx, r.x, dy, r.w, r.y + r.h - dy, 10, C.surface);
    strokeRR(ctx, r.x + .5, dy + .5, r.w - 1, r.y + r.h - dy - 1, 10, C.border, 1.5);
    t(ctx, 'Événement 7034 · lu sans session interactive sur le poste', r.x + 20, dy + 36, 16, C.text2);
  };

  F.terminal = function (ctx, W, H) {
    var r = consoleChrome(ctx, W, H, 'Appareils', ['Appareils', 'srv-fichiers', 'Terminal bash']);
    pill(ctx, 'Enregistrement', r.x, r.y + 20, 'err', 16);
    t(ctx, 'Le contenu de la session est conservé par le serveur', r.x + 170, r.y + 21, 16, C.text2);
    button(ctx, 'Fermer', r.x + r.w - 100, r.y - 4, 40, false, 16);
    var ty = r.y + 52, th = r.h - 52 - 90;
    fillRR(ctx, r.x, ty, r.w, th, 10, C.term);
    var L = [
      ['p', 'root@srv-fichiers:~# ', 'systemctl is-active smbd'],
      ['o', 'active'],
      ['p', 'root@srv-fichiers:~# ', 'df -h /srv'],
      ['o', 'Sys. de fichiers  Taille  Utilisé  Dispo  Uti%  Monté sur'],
      ['o', '/dev/sdb1           916G     611G   259G   71%  /srv'],
      ['p', 'root@srv-fichiers:~# ', 'journalctl -u smbd --since today | tail -n 2'],
      ['o', 'déc. 02 08:01:12 srv-fichiers smbd[812]: daemon ready'],
      ['o', 'déc. 02 08:01:12 srv-fichiers systemd[1]: Started smbd.service.'],
      ['p', 'root@srv-fichiers:~# ', TM == null ? '' : 'systemctl reload smbd'.slice(0, Math.max(0, Math.floor((TM % 8) * 7 - 7)))]
    ];
    for (var i = 0; i < L.length; i++) {
      var y = ty + 44 + i * 36;
      if (L[i][0] === 'p') {
        var w = t(ctx, L[i][1], r.x + 24, y, 18, '#7fd4a0', { font: MONO });
        t(ctx, L[i][2], r.x + 24 + w, y, 18, '#ffffff', { font: MONO });
        if (i === L.length - 1 && blink(1.0)) { ctx.font = '400 18px ' + MONO; fillRR(ctx, r.x + 26 + w + ctx.measureText(L[i][2]).width, y - 16, 11, 20, 1, '#d7dce4'); }
      } else t(ctx, L[i][1], r.x + 24, y, 18, C.termText, { font: MONO });
    }
    // barre de relecture
    var by = ty + th + 22;
    fillRR(ctx, r.x, by, r.w, 64, 10, C.surface);
    strokeRR(ctx, r.x + .5, by + .5, r.w - 1, 63, 10, C.border, 1.5);
    t(ctx, 'Relecture', r.x + 20, by + 39, 16, C.text, { weight: 600 });
    fillRR(ctx, r.x + 120, by + 28, r.w - 260, 8, 4, C.surface2);
    var rp = loop(40, .62, .99);
    fillRR(ctx, r.x + 120, by + 28, (r.w - 260) * rp, 8, 4, C.accent);
    dot(ctx, r.x + 120 + (r.w - 260) * rp, by + 32, 9, C.accent);
    var rs = Math.round(260 * rp);
    t(ctx, '0' + Math.floor(rs / 60) + ':' + String(rs % 60).padStart(2, '0') + ' / 04:20', r.x + r.w - 20, by + 39, 16, C.text2, { align: 'right', font: MONO });
  };

  F.fichiers = function (ctx, W, H) {
    var r = consoleChrome(ctx, W, H, 'Appareils', ['Appareils', 'PC-DIRECTION', 'Fichiers']);
    fillRR(ctx, r.x, r.y - 6, r.w - 200, 44, 8, C.surface);
    strokeRR(ctx, r.x + .5, r.y - 5.5, r.w - 201, 43, 8, C.border, 1.5);
    t(ctx, 'C:\\Users\\Public\\Documents', r.x + 18, r.y + 22, 17, C.text, { font: MONO });
    button(ctx, 'Déposer un fichier', r.x + r.w - 186, r.y - 6, 44, true, 16);
    var h = table(ctx, r.x, r.y + 60, r.w, [
      { label: 'Nom', w: .52 }, { label: 'Taille', w: .2 }, { label: 'Modifié', w: .28 }
    ], [
      ['Factures', 'dossier', 'hier'],
      ['pilote-imprimante.zip', '48,2 Mo', 'ce matin'],
      ['export-compta.csv', '2,4 Mo', 'hier'],
      ['notes-installation.txt', '6 Ko', 'lundi'],
      ['procedure-sauvegarde.pdf', '312 Ko', '14 nov.']
    ], { rh: 60, size: 17 });
    var y = r.y + 60 + h + 26;
    fillRR(ctx, r.x, y, r.w, 112, 10, C.surface);
    strokeRR(ctx, r.x + .5, y + .5, r.w - 1, 111, 10, C.border, 1.5);
    t(ctx, 'Envoi de pilote-imprimante.zip', r.x + 22, y + 40, 17, C.text, { weight: 600 });
    var fp = loop(6, .68, 1.0);
    t(ctx, Math.round(fp * 100) + ' %', r.x + r.w - 22, y + 40, 17, C.text2, { align: 'right', font: MONO });
    fillRR(ctx, r.x + 22, y + 58, r.w - 44, 10, 5, C.surface2);
    fillRR(ctx, r.x + 22, y + 58, (r.w - 44) * fp, 10, 5, C.accent);
    t(ctx, 'Écrit à part, placé à son emplacement une fois complet. Empreinte au journal d’audit.', r.x + 22, y + 94, 15, C.text2);
  };

  F.maj = function (ctx, W, H) {
    var r = consoleChrome(ctx, W, H, 'Mises à jour de l’agent', ['Mises à jour de l’agent', 'Campagne 0.5.0']);
    heading(ctx, r.x, r.y + 20, 'Campagne 0.5.0', 'Empreinte du binaire vérifiée sur chaque poste avant la bascule');
    pill(ctx, 'En cours', r.x + r.w - 130, r.y + 14, 'info', 16);
    fillRR(ctx, r.x + r.w - 130, r.y + 30, 110, 4, 2, C.surface2);
    var mp = TM == null ? .3 : (TM % 1.6) / 1.6;
    ctx.save(); rr(ctx, r.x + r.w - 130, r.y + 30, 110, 4, 2); ctx.clip(); fillRR(ctx, r.x + r.w - 130 - 40 + 150 * mp, r.y + 30, 40, 4, 2, C.accent); ctx.restore();
    table(ctx, r.x, r.y + 70, r.w, [
      { label: 'Poste', w: .3 }, { label: 'Version', w: .3, mono: true }, { label: 'État', w: .4 }
    ], [
      ['PC-ACCUEIL-01', { text: '0.4.1 → 0.5.0', mono: true }, { pill: 'Reconnecté', kind: 'ok' }],
      ['PC-COMPTA-02', { text: '0.4.1 → 0.5.0', mono: true }, { pill: 'Reconnecté', kind: 'ok' }],
      ['MAC-STUDIO', { text: '0.4.1 → 0.5.0', mono: true }, { pill: 'Bascule', kind: 'info' }],
      ['srv-fichiers', { text: '0.4.1 → 0.5.0', mono: true }, { pill: 'Candidat lancé', kind: 'info' }],
      ['PORTABLE-03', { text: '0.4.1', mono: true }, { pill: 'Retour arrière', kind: 'warn' }]
    ], { rh: 60, size: 17 });
    var y = r.y + 70 + 60 * 6 + 24;
    fillRR(ctx, r.x, y, r.w, 70, 10, C.warnSoft);
    t(ctx, 'PORTABLE-03 : la version 0.5.0 ne s’est pas reconnectée dans le délai.', r.x + 22, y + 30, 16, C.warn, { weight: 600 });
    t(ctx, 'L’agent en place l’a arrêtée et supprimée, il est resté en 0.4.1.', r.x + 22, y + 54, 16, C.warn);
  };

  F.ia = function (ctx, W, H) {
    var r = consoleChrome(ctx, W, H, 'Actions des agents IA', ['Actions des agents IA', '1 demande en attente']);
    var cw = r.w;
    fillRR(ctx, r.x, r.y - 6, cw, 380, 12, C.surface);
    strokeRR(ctx, r.x + .5, r.y - 5.5, cw - 1, 379, 12, C.border, 1.5);
    pill(ctx, 'Agent IA via le serveur MCP', r.x + 24, r.y + 32, 'info', 15);
    t(ctx, 'Redémarrer le spouleur sur PC-COMPTA-02', r.x + 24, r.y + 92, 30, C.text, { weight: 700, font: DISP });
    t(ctx, 'Motif : événement 7034 répété depuis 08:12 dans le journal System.', r.x + 24, r.y + 130, 17, C.text2);
    fillRR(ctx, r.x + 24, r.y + 158, cw - 48, 70, 8, C.term);
    var w = t(ctx, 'Restart-Service', r.x + 46, r.y + 202, 19, '#7fb2ff', { font: MONO });
    t(ctx, ' -Name Spooler', r.x + 46 + w, r.y + 202, 19, C.termText, { font: MONO });
    if (TM != null) { var gl = .5 + .5 * Math.sin(TM * 3); ctx.save(); ctx.globalAlpha = .18 + .22 * gl; fillRR(ctx, r.x + cw - 24 - 210 - 6 - 4 * gl, r.y + 264 - 4 * gl, 222 + 8 * gl, 58 + 8 * gl, 12, C.accent); ctx.restore(); }
    button(ctx, 'Valider et exécuter', r.x + cw - 24 - 210, r.y + 270, 46, true, 17);
    button(ctx, 'Refuser', r.x + cw - 24 - 210 - 120, r.y + 270, 46, false, 17);
    t(ctx, 'Rien ne s’exécute sans la validation d’un technicien.', r.x + 24, r.y + 300, 16, C.text2);
    var y = r.y + 410;
    t(ctx, 'Outils exposés en lecture', r.x, y, 17, C.text, { weight: 600 });
    var tools = ['machines_list', 'machine_event_log', 'machine_windows_updates', 'deployments_list', 'audit_list'];
    var x = r.x;
    for (var i = 0; i < tools.length; i++) {
      ctx.font = '500 16px ' + MONO;
      var tw = ctx.measureText(tools[i]).width + 28;
      if (x + tw > r.x + r.w) { x = r.x; y += 48; }
      fillRR(ctx, x, y + 18, tw, 36, 8, C.surface);
      strokeRR(ctx, x + .5, y + 18.5, tw - 1, 35, 8, C.border, 1.5);
      t(ctx, tools[i], x + 14, y + 42, 16, C.text, { font: MONO, weight: 500 });
      x += tw + 10;
    }
    t(ctx, 'Chaque appel d’outil entre au journal d’audit (mcp.tool_call).', r.x, y + 96, 16, C.text2);
  };

  var ORDER = ['bureau', 'paquets', 'powershell', 'journaux', 'terminal', 'fichiers', 'maj', 'ia'];

  /* Dessine la fonction `key` sur tout le canvas (W x H en unités de dessin 1600 x 1000). */
  function drawFunction(ctx, key, W, H, tm) {
    W = W || 1600; H = H || 1000;
    TM = tm == null ? null : tm;
    ctx.save();
    ctx.textBaseline = 'alphabetic';
    (F[key] || F.bureau)(ctx, W, H);
    ctx.restore();
    TM = null;
  }
  /* Zones animées de chaque écran (unités 1600 x 1000) : seules elles sont renvoyées au GPU. */
  var LIVE = {
    bureau: [[300, 95, 330, 44], [770, 300, 260, 330]],
    paquets: [[300, 160, 1280, 40]],
    powershell: [[300, 300, 1280, 50]],
    journaux: [[300, 210, 1280, 76]],
    terminal: [[300, 440, 1280, 64], [300, 895, 1280, 74]],
    fichiers: [[300, 540, 1280, 124]],
    maj: [[1420, 120, 160, 30]],
    ia: [[1300, 350, 300, 100]]
  };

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
    F.bureau(ctx, 1600, 1000);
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

  /* Attend les polices utilisées par les dessins (sans bloquer plus de 2,5 s). */
  function fontsReady() {
    if (!document.fonts || !document.fonts.load) return Promise.resolve();
    var all = Promise.all([
      document.fonts.load('400 16px "IBM Plex Sans"'), document.fonts.load('600 16px "IBM Plex Sans"'),
      document.fonts.load('400 16px "IBM Plex Mono"'), document.fonts.load('700 30px "Archivo"')
    ]);
    return Promise.race([all, new Promise(function (r) { setTimeout(r, 2500); })]);
  }

  window.Ecrans = {
    ORDER: ORDER, drawFunction: drawFunction, LIVE: LIVE, buildAtlas: buildAtlas, fontsReady: fontsReady,
    remoteDesktop: remoteDesktop, cursor: cursor, symbol: symbol, colors: C
  };
})();
