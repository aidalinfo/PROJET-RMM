/*
 * Scène 3D de la page « relais-3d » (three.js, chargé par le module en ligne de index.html).
 *
 * Le parc en maquette : trois organisations sur des îlots séparés par des cloisons vitrées, leurs
 * postes, le serveur et ses baies, les deux écouteurs (agents, console), le relais, le poste du
 * technicien. Les connexions sortantes partent des postes vers l'écouteur des agents. La caméra suit
 * le défilement par images clés (KEYS), chaque repère [data-cam] de la page en désigne une.
 *
 * Tout est construit ici : géométrie, textures procédurales (canvas), environnement lumineux. Aucun
 * modèle ni texture tiers. Trois niveaux de qualité (bas, moyen, haut), choisis selon le GPU et
 * abaissés en direct si le temps d'image dépasse le budget.
 *
 * Script classique, pour rester chargeable en file:// : il reçoit THREE et les modules
 * complémentaires par LucarneScene.start().
 */
(function () {
  'use strict';

  /* Symbole du logo (docs/identite/logo/symbole-bleu.svg), coordonnées 0..512. */
  var FRAME_D = 'M40 134.259 C40 82.201 82.201 40 134.259 40 L322.778 40 C374.836 40 417.037 82.201 417.037 134.259 L417.037 247.992 L358.125 223.991 L358.125 134.259 C358.125 114.737 342.299 98.912 322.778 98.912 L134.259 98.912 C114.737 98.912 98.912 114.737 98.912 134.259 L98.912 322.778 C98.912 342.299 114.737 358.125 134.259 358.125 L223.991 358.125 L247.992 417.037 L134.259 417.037 C82.201 417.037 40 374.836 40 322.778 Z';
  var POINTER_D = 'M213.491 200.053 L444.549 294.188 C448.613 295.844 451.183 299.891 450.954 304.273 C450.726 308.656 447.748 312.413 443.533 313.636 L342.863 342.863 L313.636 443.533 C312.413 447.748 308.656 450.726 304.273 450.954 C299.891 451.183 295.844 448.613 294.188 444.549 L200.053 213.491 C198.488 209.649 199.378 205.244 202.311 202.311 C205.244 199.378 209.649 198.488 213.491 200.053 Z';

  /* Logo de l'éditeur, Pulse myIT (pulse-myit.svg), texte passé en clair pour la scène de nuit. */
  var PULSE_SVG = "<svg width=\"366\" height=\"119\" viewBox=\"0 0 366 119\" fill=\"none\" xmlns=\"http://www.w3.org/2000/svg\"><path d=\"M105 22.1921H130.989C142.168 22.1921 150.543 30.3148 150.543 41.2286C150.543 52.1424 142.168 60.1901 130.989 60.1901H115.078V81.6514H105V22.1921ZM115.078 31.6666V50.7031H130.826C136.159 50.7031 140.228 46.6355 140.228 41.2286C140.228 35.8218 136.159 31.6666 130.826 31.6666H115.078Z\" fill=\"#F4F7FB\"></path><path d=\"M157.654 64.9336V37.4238H167.13V62.13C167.13 68.3128 171.111 72.4556 177.208 72.4556C183.643 72.4556 187.962 68.2252 187.962 61.9673V37.4238H197.438V80.5783H187.962V75.2466C184.657 79.3893 179.925 81.5921 174.166 81.5921C164.264 81.5921 157.654 74.9963 157.654 64.921V64.9336Z\" fill=\"#F4F7FB\"></path><path d=\"M209 21.6514H218V81.6514H209V21.6514Z\" fill=\"#F4F7FB\"></path><path d=\"M227.058 67.8873H236.71C236.71 71.1915 239.839 73.3942 244.409 73.3942C248.64 73.3942 251.432 71.4418 251.432 68.7384C251.432 60.9535 227.734 65.2715 227.734 49.9521C227.734 41.5791 234.419 36.41 243.983 36.41C253.547 36.41 260.408 41.7418 260.408 49.5266H250.756C250.756 46.5604 247.964 44.5328 243.895 44.5328C239.827 44.5328 237.298 46.31 237.298 48.9384C237.298 56.4729 261.084 52.3176 261.084 67.7246C261.084 76.0977 254.399 81.6046 244.321 81.6046C234.244 81.6046 227.058 76.0226 227.058 67.8998V67.8873Z\" fill=\"#F4F7FB\"></path><path d=\"M266.93 59.0011C266.93 46.1348 276.832 36.41 289.952 36.41C303.072 36.41 313.061 46.1473 313.061 59.0887C313.061 60.2777 312.974 61.5418 312.811 62.6432H277.095C278.535 68.9011 283.617 73.0563 290.39 73.0563C295.385 73.0563 299.704 70.8535 301.907 67.5494H312.398C308.93 75.9224 300.468 81.5921 290.215 81.5921C276.845 81.5921 266.942 71.8548 266.942 59.0011H266.93ZM277.17 54.8583H302.909C301.469 48.9384 296.387 44.9583 289.952 44.9583C283.517 44.9583 278.698 48.8507 277.17 54.8583Z\" fill=\"#F4F7FB\"></path><path d=\"M255 89.2151H259.661V91.6616C261.235 89.7437 263.485 88.711 266.227 88.711C269.424 88.711 271.884 90.1617 273.126 92.5714C274.749 90.0757 277.319 88.711 280.614 88.711C285.312 88.711 288.435 91.8706 288.435 96.653V110.41H283.775V98.0299C283.775 95.1162 281.943 93.2107 279.077 93.2107C276.212 93.2107 274.048 95.1654 274.048 98.116V110.422H269.387V98.0422C269.387 95.1285 267.555 93.223 264.69 93.223C261.825 93.223 259.661 95.1777 259.661 98.1283V110.435H255V89.2397V89.2151Z\" fill=\"#F4F7FB\"></path><path d=\"M299.232 110.25L290.292 89.2151H295.617L301.814 104.681L307.963 89.2151H313.165L300.818 118.303H295.789L299.244 110.238L299.232 110.25Z\" fill=\"#F4F7FB\"></path><path d=\"M318.223 67.6514H325.638V110.668H318.223V67.6514Z\" fill=\"#6FE692\"></path><path d=\"M344.218 74.6344H331.934V67.6514H363.869V74.6344H351.646V110.668H344.231V74.6344H344.218Z\" fill=\"#6FE692\"></path><mask id=\"mask0_22_28\" style=\"mask-type:luminance\" maskUnits=\"userSpaceOnUse\" x=\"318\" y=\"82\" width=\"36\" height=\"29\"><path d=\"M351.646 110.668C352.015 109.574 355.519 91.3297 351.646 86.8546C351.449 86.6211 351.228 86.3998 351.006 86.1908C345.915 81.3346 337.283 81.2609 327.765 85.0843C324.642 86.3383 321.432 88.0103 318.21 90.0634V110.668H351.633H351.646Z\" fill=\"white\"></path></mask><g mask=\"url(#mask0_22_28)\"><path d=\"M318.223 67.6514H325.638V110.668H318.223V67.6514Z\" fill=\"#239C77\"></path><path d=\"M344.218 74.6344H331.934V67.6514H363.869V74.6344H351.646V110.668H344.231V74.6344H344.218Z\" fill=\"#239C77\"></path></g><path d=\"M76.9519 6.65138H13.0695C5.85148 6.65138 0.00012207 12.5014 0.00012207 19.7177V83.5851C0.00012207 90.8014 5.85148 96.6514 13.0695 96.6514H76.9519C84.1699 96.6514 90.0213 90.8014 90.0213 83.5851V19.7177C90.0213 12.5014 84.1699 6.65138 76.9519 6.65138Z\" fill=\"#6FE692\"></path><path d=\"M31.4113 24.961C21.7452 25.2677 10.4752 33.6486 0.00012207 43.0056V83.9197C0.00012207 90.9479 5.94202 96.6514 13.2648 96.6514H49.0556C59.5307 86.1788 68.1646 75.6365 69.113 64.7037C70.187 52.1813 71.2611 38.85 65.8771 29.8695C60.1723 20.3452 48.1072 24.431 31.4252 24.9749L31.4113 24.961Z\" fill=\"#239C77\"></path><path d=\"M36.9629 23.7756C32.5692 23.7756 28.5801 25.6721 25.6789 28.7121C22.7916 31.766 20.9923 35.9774 20.9923 40.6071V82.4695C20.9923 83.1249 21.4944 83.6687 22.1221 83.6687H35.3031C35.9307 83.6687 36.4329 83.1388 36.4329 82.4695V76.6405C36.4329 75.9851 36.935 75.4413 37.5627 75.4413H54.0772C58.4709 75.4413 62.474 73.5587 65.3613 70.5048C68.2625 67.4509 70.0478 63.2395 70.0478 58.6099V24.9749C70.0478 24.3195 69.5457 23.7756 68.918 23.7756H36.9629ZM65.4589 58.6238C65.4589 61.9148 64.1757 64.9129 62.1114 67.0883C60.047 69.2637 57.2016 70.6164 54.0772 70.6164H33.0016C32.374 70.6024 31.8718 71.1184 31.8718 71.7738C31.8718 73.5308 31.83 76.7939 31.816 78.551C31.816 79.2064 31.3 79.7363 30.6863 79.7363H26.725C26.0973 79.7363 25.5952 79.2064 25.5952 78.537V40.5931C25.5952 37.2882 26.8784 34.2901 28.9288 32.1147C30.9931 29.9393 33.8385 28.6006 36.9769 28.6006H64.3291C64.9568 28.6006 65.4589 29.1305 65.4589 29.7998V58.6238ZM41.1194 39.2684C41.1194 38.613 41.6216 38.0691 42.2492 38.0691H55.3884C56.016 38.0691 56.5182 38.599 56.5182 39.2684V53.1016C56.5182 53.757 56.016 54.3009 55.3884 54.3009H53.0451C52.4174 54.3009 51.9153 53.771 51.9153 53.1016V44.1212C51.9153 43.4658 51.4132 42.9219 50.7855 42.9219H42.2632C41.6355 42.9219 41.1334 42.392 41.1334 41.7227V39.2544L41.1194 39.2684ZM31.9276 48.9461C31.9276 48.2907 32.4298 47.7468 33.0574 47.7468H46.1966C46.8242 47.7468 47.3264 48.2767 47.3264 48.9461V62.7794C47.3264 63.4348 46.8242 63.9786 46.1966 63.9786H43.8533C43.2256 63.9786 42.7235 63.4487 42.7235 62.7794V53.7989C42.7235 53.1435 42.2213 52.5996 41.5937 52.5996H33.0714C32.4437 52.5996 31.9416 52.0697 31.9416 51.4004V48.9321L31.9276 48.9461Z\" fill=\"white\"></path></svg>";

  var BLUE = 0x156cdd;
  var NIGHT = 0x0a0f17;

  /*
   * Images clés de la caméra. t : cible, d : distance, yaw/pitch en degrés, s : décalage du sujet
   * dans le cadre (fraction de la largeur, de la hauteur ; positif = vers la droite, vers le bas).
   * f : focale (champ vertical, degrés). b : flou de profondeur hors du sujet (0 à 1), w : rayon net.
   * hold : la caméra s'y arrête (tangente nulle). m : valeurs pour un écran en portrait.
   */
  var HERO_Z = 22, HERO_Y = 4.2;
  var KEYS = [
    /* 0 ouverture */      { t: [0, HERO_Y, HERO_Z], d: 15.5, yaw: 0, pitch: 0, s: [0.2, 0], f: 35, b: 0, hold: 1, m: { d: 31, s: [0, 0.34] } },
    /* 1 pointeur entré */ { t: [0, HERO_Y, HERO_Z], d: 13.5, yaw: 0, pitch: 0, s: [0.19, 0], f: 35, b: 0, m: { d: 25, s: [0, 0.32] } },
    /* 2 devant le cadre */{ t: [0, HERO_Y, 8], d: 14.7, yaw: 0, pitch: 0, s: [0, 0], f: 46, b: 0, m: { d: 14.7, s: [0, 0] } },
    /* 3 le parc, bas */   { t: [0, 1.4, 2], d: 16, yaw: -6, pitch: 9, s: [0.16, 0], f: 40, b: 0.45, w: 0.2, m: { d: 24, s: [0, -0.16] } },
    /* 4 vue d'ensemble */ { t: [0, 0.4, 0], d: 31, yaw: 16, pitch: 35, s: [0.17, 0], f: 34, b: 0.8, w: 0.2, m: { d: 50, s: [0, -0.15] } },
    /* 5 réseau */         { t: [-5.5, 1.8, -9], d: 17, yaw: -58, pitch: 24, s: [0.18, 0], f: 36, b: 0.6, w: 0.22, m: { d: 30, s: [0, -0.15] } },
    /* 6 session */        { t: [-4, 2.4, -1.5], d: 25, yaw: -24, pitch: 31, s: [0.17, 0], f: 36, b: 0.65, w: 0.24, m: { d: 42, s: [0, -0.15] } },
    /* 7 approche écran */ { t: 'hero', d: 3.6, yaw: 10, pitch: 7, s: [0.18, 0], f: 35, b: 0.5, w: 0.3, m: { d: 6.5, s: [0, -0.18] } },
    /* 8 fonctions */      { t: 'hero', d: 2.05, yaw: 0, pitch: 2, s: [0.2, 0], f: 35, b: 0.6, w: 0.36, hold: 1, m: { d: 3.9, s: [0, -0.21] } },
    /* 9 cloison, début */ { t: [-5, 1.25, 7.4], d: 8.5, yaw: -24, pitch: 11, s: [0.15, 0], f: 40, b: 0.5, w: 0.22, m: { d: 15, s: [0, -0.15] } },
    /* 10 cloison, fin */  { t: [-5, 1.25, 3.2], d: 10, yaw: 32, pitch: 20, s: [0.15, 0], f: 38, b: 0.55, w: 0.24, m: { d: 17, s: [0, -0.15] } },
    /* 11 journal */       { t: [0, 0.4, 3.5], d: 27, yaw: -20, pitch: 50, s: [0.2, 0], f: 34, b: 0.8, w: 0.22, m: { d: 46, s: [0, -0.17] } },
    /* 12 mises à jour */  { t: [2, 0.4, 4], d: 21, yaw: 28, pitch: 38, s: [0.17, 0], f: 36, b: 0.7, w: 0.22, m: { d: 38, s: [0, -0.15] } },
    /* 13 sortie */        { t: [0, 0.4, 0], d: 40, yaw: 0, pitch: 62, s: [0, 0], f: 34, b: 0.8, w: 0.2, hold: 1, m: { d: 62, s: [0, 0] } }
  ];

  /* Niveaux de qualité. dpr : plafond du pixel ratio ; msaa : échantillons ; refl : reflets du sol ;
     dof : flou de profondeur ; dust : particules en suspension ; atlas : définition d'un petit écran. */
  var TIERS = [
    { name: 'bas', dpr: 1, minDpr: 0.75, msaa: 0, bloomDiv: 4, refl: false, dof: false, dust: 0, fxaa: true, atlas: 512, keys: false, shadow: 1024, live: false },
    { name: 'moyen', dpr: 1.25, minDpr: 0.75, msaa: 2, bloomDiv: 2, refl: false, dof: true, dust: 180, fxaa: false, atlas: 768, keys: true, shadow: 2048, live: true },
    { name: 'haut', dpr: 1.5, minDpr: 1, msaa: 4, bloomDiv: 2, refl: true, dof: true, dust: 420, fxaa: false, atlas: 1024, keys: true, shadow: 2048, live: true }
  ];

  /* Organisations et postes. Noms d'exemple. carpet : teinte de la moquette de l'îlot. */
  var ORGS = [
    { name: 'Cabinet comptable', x: -10, z: 5, carpet: 0x8d9097 },
    { name: 'Mairie', x: 0, z: 5, carpet: 0x7f8b99 },
    { name: 'Atelier', x: 10, z: 5, carpet: 0x8f8a82 }
  ];
  /* lx, lz : position du bureau sur l'îlot. kind : desk | laptop | phone | tower. scr : contenu. */
  var POSTES = [
    { o: 0, n: 'PC-COMPTA-01', lx: -2.7, lz: -1.5, kind: 'desk', scr: 'win1' },
    { o: 0, n: 'PC-COMPTA-02', lx: 0, lz: -1.5, kind: 'desk', scr: 'win0' },
    { o: 0, n: 'PC-COMPTA-03', lx: 2.7, lz: -1.5, kind: 'desk', scr: 'win3' },
    { o: 0, n: 'PORTABLE-07', lx: -2.7, lz: 1.5, kind: 'laptop', scr: 'login' },
    { o: 0, n: 'PC-ACCUEIL-01', lx: 0, lz: 1.5, kind: 'desk', scr: 'hero', hero: true },
    { o: 0, n: 'PC-DIRECTION', lx: 2.7, lz: 1.5, kind: 'desk', scr: 'win2' },
    { o: 1, n: 'MAI-PC01', lx: -2.7, lz: -1.5, kind: 'desk', scr: 'win0' },
    { o: 1, n: 'MAI-PC02', lx: 0, lz: -1.5, kind: 'desk', scr: 'win1' },
    { o: 1, n: 'MAI-URBA', lx: 2.7, lz: -1.5, kind: 'desk', scr: 'linux' },
    { o: 1, n: 'MAI-ACCUEIL', lx: -2.7, lz: 1.5, kind: 'desk', scr: 'win2' },
    { o: 1, n: 'MAI-ELUS', lx: 0, lz: 1.5, kind: 'laptop', scr: 'mac' },
    { o: 1, n: 'TEL-ASTREINTE', lx: 2.7, lz: 1.5, kind: 'phone', scr: 'phone' },
    { o: 2, n: 'ATL-PC01', lx: -1.4, lz: -1.5, kind: 'desk', scr: 'win3' },
    { o: 2, n: 'ATL-PC02', lx: 1.4, lz: -1.5, kind: 'desk', scr: 'win1' },
    { o: 2, n: 'MAC-STUDIO', lx: -1.4, lz: 1.5, kind: 'laptop', scr: 'mac' },
    { o: 2, n: 'srv-fichiers', lx: 1.4, lz: 1.5, kind: 'tower', scr: 'linux' }
  ];
  var ATLAS_KINDS = ['win0', 'win1', 'win2', 'win3', 'linux', 'mac', 'login', 'console'];

  var SERVER = { x: 0, z: -7.2 };
  var AGENTS_DOOR = { x: 0, y: 0.88, z: -4.86 };    // fente d'entrée, face +z, vers les îlots
  var CONSOLE_DOOR = { x: -3.62, y: 0.88, z: -7.2 }; // fente d'entrée, face -x, vers le technicien
  var RELAY = { x: 0, y: 5.0, z: -7.2 };
  var TECH = { x: -12.5, z: -8.4 };
  var STRANGER = { x: -12, z: -15.5 };
  var ISLAND_TOP = 0.36;
  var DESK_TOP = ISLAND_TOP + 0.74;

  function clamp(v, a, b) { return v < a ? a : v > b ? b : v; }
  function sstep(a, b, v) { var x = clamp((v - a) / (b - a), 0, 1); return x * x * (3 - 2 * x); }
  function smoother(x) { return x * x * x * (x * (x * 6 - 15) + 10); }
  function lerp(a, b, f) { return a + (b - a) * f; }
  function band(v, a, b, f) { return Math.min(sstep(a - f, a, v), 1 - sstep(b, b + f, v)); }
  function hash(n) { var x = Math.sin(n * 127.1 + 311.7) * 43758.5453; return x - Math.floor(x); }
  function rng(seed) { var s = seed % 2147483647; if (s <= 0) s += 2147483646; return function () { s = s * 16807 % 2147483647; return (s - 1) / 2147483646; }; }

  /* Bruit de valeur périodique (raccord parfait), size x size, valeurs 0..1. */
  function tileNoise(size, period, octaves, seed) {
    var r = rng(seed), out = new Float32Array(size * size), amp = 1, tot = 0;
    for (var o = 0; o < octaves; o++) {
      var p = period << o, lat = new Float32Array(p * p);
      for (var i = 0; i < p * p; i++) lat[i] = r();
      for (var y = 0; y < size; y++) {
        var fy = y / size * p, y0 = Math.floor(fy), ty = fy - y0; ty = ty * ty * (3 - 2 * ty); var y1 = (y0 + 1) % p;
        for (var x = 0; x < size; x++) {
          var fx = x / size * p, x0 = Math.floor(fx), tx = fx - x0; tx = tx * tx * (3 - 2 * tx); var x1 = (x0 + 1) % p;
          var a = lat[y0 * p + x0], b = lat[y0 * p + x1], c = lat[y1 * p + x0], d = lat[y1 * p + x1];
          var top = a + (b - a) * tx, bot = c + (d - c) * tx;
          out[y * size + x] += amp * (top + (bot - top) * ty);
        }
      }
      tot += amp; amp *= 0.5;
    }
    for (var k = 0; k < out.length; k++) out[k] /= tot;
    return out;
  }

  function start(THREE, A, opts) {
    var RoundedBox = A.RoundedBoxGeometry;
    var canvas = opts.canvas;
    var still = opts.still || null;
    var qs = location.search;

    var renderer = new THREE.WebGLRenderer({ canvas: canvas, antialias: false, powerPreference: 'high-performance', preserveDrawingBuffer: !!still });
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    renderer.toneMappingExposure = 1.0;
    renderer.shadowMap.enabled = true;
    renderer.shadowMap.type = THREE.PCFSoftShadowMap;
    renderer.shadowMap.autoUpdate = false;
    var maxAniso = renderer.capabilities.getMaxAnisotropy();

    /* ---------- Niveau de qualité ---------- */
    var gpuName = '';
    try {
      var glc = renderer.getContext(), dri = glc.getExtension('WEBGL_debug_renderer_info');
      gpuName = dri ? String(glc.getParameter(dri.UNMASKED_RENDERER_WEBGL) || '') : '';
    } catch (err) { gpuName = ''; }
    var forcedQ = /[?&]q=(haut|moyen|bas)\b/.exec(qs);
    var tierIdx;
    if (forcedQ) tierIdx = { bas: 0, moyen: 1, haut: 2 }[forcedQ[1]];
    else if (still) tierIdx = 2;
    else if (/SwiftShader|llvmpipe|Software|Basic Render/i.test(gpuName)) tierIdx = 0;
    else if (window.matchMedia('(pointer: coarse)').matches) tierIdx = /Apple GPU|Adreno \(TM\) (7[3-9]|[89])/i.test(gpuName) ? 1 : 0;
    else if (/NVIDIA|GeForce|Quadro|RTX|Radeon RX|Radeon Pro|Radeon \(TM\) RX/i.test(gpuName)) tierIdx = 2;
    else tierIdx = 1;
    var TIER = TIERS[tierIdx];
    var Q = { tier: TIER.name, refl: TIER.refl, dof: TIER.dof, live: TIER.live, gpu: gpuName };

    var scene = new THREE.Scene();
    scene.background = new THREE.Color(NIGHT);
    scene.fog = new THREE.Fog(0x0a1120, 34, 96);
    /* Ciel : nuit en dégradé, plus claire à l'horizon et derrière le serveur, pour que la scène ne
       flotte pas dans le noir. La sphère suit la caméra. */
    var sky = new THREE.Mesh(new THREE.SphereGeometry(150, 48, 24), new THREE.ShaderMaterial({
      side: THREE.BackSide, depthWrite: false, fog: false, toneMapped: false,
      vertexShader: 'varying vec3 vD; void main(){ vD = normalize(position); gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
      fragmentShader: [
        'varying vec3 vD;',
        'void main(){',
        '  float h = vD.y;',
        '  vec3 zen = vec3(0.004, 0.006, 0.012), hor = vec3(0.012, 0.022, 0.045);',
        '  vec3 c = mix(hor, zen, smoothstep(-0.02, 0.45, h));',
        '  float back = pow(max(0.0, -vD.z), 3.0) * exp(-abs(h - 0.06) * 7.0);',
        '  c += vec3(0.008, 0.022, 0.055) * back;',
        '  c = mix(vec3(0.006, 0.009, 0.016), c, smoothstep(-0.08, 0.0, h));',
        '  gl_FragColor = vec4(c, 1.0);',
        '}'
      ].join('\n')
    }));
    sky.renderOrder = -10; sky.frustumCulled = false;
    scene.add(sky);

    /* ---------- Environnement lumineux : un studio construit ici, filtré par PMREM ---------- */
    var pmrem = new THREE.PMREMGenerator(renderer);
    function studioScene() {
      var s = new THREE.Scene();
      s.add(new THREE.Mesh(new THREE.SphereGeometry(30, 32, 16), new THREE.ShaderMaterial({
        side: THREE.BackSide,
        vertexShader: 'varying vec3 vP; void main(){ vP = position; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
        fragmentShader: 'varying vec3 vP; void main(){ float h = normalize(vP).y; vec3 c = mix(vec3(0.012, 0.016, 0.026), vec3(0.08, 0.12, 0.2), smoothstep(-0.1, 0.9, h)); gl_FragColor = vec4(c, 1.0); }'
      })));
      function panel(w, h, color, k, x, y, z) {
        var m = new THREE.Mesh(new THREE.PlaneGeometry(w, h), new THREE.MeshBasicMaterial({ color: new THREE.Color(color).multiplyScalar(k), side: THREE.DoubleSide }));
        m.position.set(x, y, z); m.lookAt(0, 0, 0); s.add(m);
      }
      panel(16, 5, 0xe2ecff, 2.6, 0, 14, 2);      // plafonnier diffus
      panel(3.5, 12, 0xfff0dc, 4.2, -15, 7, 10);  // bande chaude, côté de la lumière principale
      panel(3, 9, 0x4f8dff, 3.4, 16, 4, -12);     // contre-jour bleu
      panel(12, 2.2, 0x9fc2ff, 1.4, 0, 3, -18);   // bande froide au fond
      var spot = new THREE.Mesh(new THREE.CircleGeometry(1.6, 32), new THREE.MeshBasicMaterial({ color: new THREE.Color(0xffffff).multiplyScalar(2.2), side: THREE.DoubleSide }));
      spot.position.set(8, 10, 14); spot.lookAt(0, 0, 0); s.add(spot);  // petite source ronde, pour les reflets nets
      return s;
    }
    var envTex = pmrem.fromScene(studioScene(), 0.02).texture;
    scene.environment = envTex;
    scene.environmentIntensity = 0.42;

    var camera = new THREE.PerspectiveCamera(35, 1, 0.05, 260);

    /* ---------- Lumières ---------- */
    scene.add(new THREE.HemisphereLight(0xc4d6f5, 0x0b0f16, 0.3));
    var key = new THREE.DirectionalLight(0xfff1e2, 1.3);
    key.position.set(-16, 28, 20);
    key.target.position.set(0, 0, -1);
    key.castShadow = true;
    key.shadow.mapSize.set(TIER.shadow, TIER.shadow);
    var sc = key.shadow.camera;
    sc.left = -24; sc.right = 24; sc.top = 21; sc.bottom = -21; sc.near = 5; sc.far = 80;
    key.shadow.bias = -0.0004; key.shadow.normalBias = 0.022; key.shadow.radius = 3;
    scene.add(key, key.target);
    var rim = new THREE.DirectionalLight(0x6fa4ff, 0.5);
    rim.position.set(18, 10, -22);
    scene.add(rim);
    var relayLight = new THREE.PointLight(0x3d8bff, 6, 14, 1.6);
    relayLight.position.set(RELAY.x, RELAY.y, RELAY.z);
    scene.add(relayLight);

    /* ---------- Textures procédurales ---------- */
    function canvasOf(w, h, draw) { var cv = document.createElement('canvas'); cv.width = w; cv.height = h; draw(cv.getContext('2d'), w, h); return cv; }
    function tex(cv, srgb, rx, ry) {
      var t = new THREE.CanvasTexture(cv);
      t.colorSpace = srgb === false ? THREE.NoColorSpace : THREE.SRGBColorSpace;
      t.wrapS = t.wrapT = THREE.RepeatWrapping; t.anisotropy = maxAniso;
      if (rx) t.repeat.set(rx, ry || rx);
      return t;
    }
    function pixels(size, fn) {
      return canvasOf(size, size, function (g) {
        var id = g.createImageData(size, size), d = id.data, c = [0, 0, 0];
        for (var y = 0; y < size; y++) for (var x = 0; x < size; x++) {
          fn(x, y, c); var i = (y * size + x) * 4;
          d[i] = c[0]; d[i + 1] = c[1]; d[i + 2] = c[2]; d[i + 3] = 255;
        }
        g.putImageData(id, 0, 0);
      });
    }
    function normalOf(h, size, k) {
      return pixels(size, function (x, y, c) {
        var l = h[y * size + (x - 1 + size) % size], r = h[y * size + (x + 1) % size];
        var u = h[((y - 1 + size) % size) * size + x], dn = h[((y + 1) % size) * size + x];
        var nx = (l - r) * k, ny = (dn - u) * k, nz = 1, n = Math.sqrt(nx * nx + ny * ny + 1);
        c[0] = (nx / n * 0.5 + 0.5) * 255; c[1] = (ny / n * 0.5 + 0.5) * 255; c[2] = (nz / n * 0.5 + 0.5) * 255;
      });
    }
    var N256 = 256;
    var nGrainH = (function () { var a = tileNoise(N256, 32, 3, 11), r = rng(5); for (var i = 0; i < a.length; i++) a[i] = a[i] * 0.6 + r() * 0.4; return a; })();
    var nBrushH = (function () {
      var a = new Float32Array(N256 * N256), r = rng(23), lo = tileNoise(N256, 8, 2, 3), row = [];
      for (var y = 0; y < N256; y++) row.push(r());
      for (var yy = 0; yy < N256; yy++) for (var x = 0; x < N256; x++) a[yy * N256 + x] = row[yy] * 0.8 + lo[yy * N256 + x] * 0.2 + r() * 0.06;
      return a;
    })();
    var nFabricH = (function () {
      var a = tileNoise(N256, 64, 2, 7), r = rng(9);
      for (var y = 0; y < N256; y++) for (var x = 0; x < N256; x++) {
        var w = Math.sin(x * Math.PI / 2) * Math.sin(y * Math.PI / 2);
        a[y * N256 + x] = a[y * N256 + x] * 0.35 + (w * 0.5 + 0.5) * 0.5 + r() * 0.15;
      }
      return a;
    })();
    var tGrainN = tex(normalOf(nGrainH, N256, 1.6), false, 6);
    var tBrushN = tex(normalOf(nBrushH, N256, 2.4), false, 2, 8);
    var tFabricN = tex(normalOf(nFabricH, N256, 1.8), false, 10);
    /* Moquette : variations de teinte en plaques douces, mouchetis fin. */
    var carpetN = tileNoise(512, 16, 4, 31);
    var tCarpet = tex(pixels(512, function (x, y, c) {
      var r = hash(x * 13.7 + y * 791.3);
      var v = 200 + (carpetN[y * 512 + x] - 0.5) * 70 + (r - 0.5) * 46;
      c[0] = c[1] = c[2] = clamp(v, 0, 255);
    }), true, 3);
    var tCarpetN = tex(normalOf((function () { var a = new Float32Array(N256 * N256), r = rng(41); for (var i = 0; i < a.length; i++) a[i] = r(); return a; })(), N256, 0.9), false, 18);
    /* Stratifié des bureaux : très léger, pour casser l'aplat. */
    var lamN = tileNoise(N256, 8, 3, 17);
    var tLaminate = tex(pixels(N256, function (x, y, c) { var v = 244 + (lamN[y * N256 + x] - 0.5) * 16; c[0] = v; c[1] = v - 2; c[2] = v - 6; }), true, 2);
    /* Sol laqué : flaque froide au centre, nuances, rugosité variable. */
    var floorN = tileNoise(512, 8, 5, 99);
    var tGround = tex(canvasOf(1024, 1024, function (g) {
      var rg = g.createRadialGradient(512, 540, 30, 512, 512, 512);
      rg.addColorStop(0, '#2b3546'); rg.addColorStop(0.45, '#151c27'); rg.addColorStop(1, '#0a0f17');
      g.fillStyle = rg; g.fillRect(0, 0, 1024, 1024);
      g.globalAlpha = 0.18; g.globalCompositeOperation = 'overlay';
      g.drawImage(pixels(512, function (x, y, c) { var v = floorN[y * 512 + x] * 255; c[0] = c[1] = c[2] = v; }), 0, 0, 1024, 1024);
    }), true);
    tGround.wrapS = tGround.wrapT = THREE.ClampToEdgeWrapping;
    var tGroundR = tex(pixels(512, function (x, y, c) { var v = 70 + floorN[y * 512 + x] * 120; c[0] = c[1] = c[2] = v; }), false, 4);
    /* Taches douces : ombre de contact et halo lumineux. */
    var tBlob = new THREE.CanvasTexture(canvasOf(128, 128, function (g) {
      var rg = g.createRadialGradient(64, 64, 0, 64, 64, 64);
      rg.addColorStop(0, 'rgba(255,255,255,1)'); rg.addColorStop(0.45, 'rgba(255,255,255,.55)'); rg.addColorStop(1, 'rgba(255,255,255,0)');
      g.fillStyle = rg; g.fillRect(0, 0, 128, 128);
    }));

    /* ---------- Matériaux ---------- */
    function std(color, rough, metal, extra) {
      var m = new THREE.MeshStandardMaterial({ color: color, roughness: rough, metalness: metal || 0 });
      if (extra) Object.assign(m, extra);
      return m;
    }
    function ns(k) { return new THREE.Vector2(k, k); }
    var M = {
      white: std(0xe8ecf1, 0.42, 0, { normalMap: tGrainN, normalScale: ns(0.12) }),
      islandSide: std(0x1a2029, 0.55, 0.3, { normalMap: tBrushN, normalScale: ns(0.2) }),
      plinth: std(0x232a34, 0.6, 0.25, { normalMap: tGrainN, normalScale: ns(0.25) }),
      graphite: std(0x1f232a, 0.4, 0.3, { normalMap: tGrainN, normalScale: ns(0.22) }),
      bezel: std(0x0e1014, 0.28, 0.15),
      alu: std(0xc6ccd4, 0.26, 0.9, { normalMap: tBrushN, normalScale: ns(0.22) }),
      aluDark: std(0x5a626d, 0.32, 0.85, { normalMap: tBrushN, normalScale: ns(0.22) }),
      chrome: std(0xe8ebf0, 0.1, 1),
      rubber: std(0x0e1013, 0.75),
      desk: std(0xffffff, 0.4, 0, { map: tLaminate }),
      deskEdge: std(0xcbc3b6, 0.5),
      fabric: std(0x2c394b, 0.95, 0, { normalMap: tFabricN, normalScale: ns(0.6) }),
      fabric2: std(0x3e4a3c, 0.95, 0, { normalMap: tFabricN, normalScale: ns(0.6) }),
      chairFrame: std(0x16191e, 0.45, 0.1, { normalMap: tGrainN, normalScale: ns(0.2) }),
      keycap: std(0x2a2e35, 0.5, 0, { normalMap: tGrainN, normalScale: ns(0.1) }),
      felt: std(0xb9c2cc, 0.97, 0, { normalMap: tFabricN, normalScale: ns(0.5) }),
      glass: new THREE.MeshPhysicalMaterial({ color: 0xcfe0f5, roughness: 0.08, metalness: 0, transparent: true, opacity: 0.2, depthWrite: false, side: THREE.DoubleSide, envMapIntensity: 1.6 }),
      leaf: std(0x2d6a45, 0.6, 0, { side: THREE.DoubleSide }),
      leaf2: std(0x3f8a55, 0.6, 0, { side: THREE.DoubleSide }),
      pot: std(0xd9d3c9, 0.55, 0, { normalMap: tGrainN, normalScale: ns(0.15) }),
      soil: std(0x2a2119, 1),
      paper: std(0xf6f6f2, 0.9),
      cabinet: std(0xe6e9ed, 0.45, 0, { normalMap: tGrainN, normalScale: ns(0.1) }),
      wood: std(0xa57d56, 0.55, 0, { normalMap: tGrainN, normalScale: ns(0.15) }),
      seam: std(0x9aa3ae, 0.6),
      note: std(0xf3d25c, 0.85),
      binderA: std(0x2f5fa8, 0.6), binderB: std(0xb8433a, 0.6), binderC: std(0x3c3f46, 0.6),
      cableA: std(0x2d6fd6, 0.5), cableB: std(0xe0b43a, 0.5), cableC: std(0x8b939e, 0.5)
    };
    var carpets = ORGS.map(function (o) { return std(o.carpet, 0.96, 0, { map: tCarpet, normalMap: tCarpetN, normalScale: ns(0.5) }); });
    var ledMat = new THREE.MeshBasicMaterial({ toneMapped: false });
    function glowMat(hex, k) { return new THREE.MeshBasicMaterial({ color: new THREE.Color(hex).multiplyScalar(k), toneMapped: false }); }

    /* Sol laqué */
    var groundMat = std(0xffffff, 0.78, 0, { map: tGround, envMapIntensity: 0.12 });
    var ground = new THREE.Mesh(new THREE.PlaneGeometry(120, 120), groundMat);
    ground.rotation.x = -Math.PI / 2; ground.position.set(0, 0, -2);
    ground.receiveShadow = true;
    scene.add(ground);

    /* ---------- Géométrie statique fusionnée par matériau ---------- */
    var buckets = new Map();
    var tmpQ = new THREE.Quaternion(), tmpE = new THREE.Euler(0, 0, 0, 'YXZ'), tmpS = new THREE.Vector3(1, 1, 1), tmpP = new THREE.Vector3();
    function mat4(x, y, z, ry, rx, rz, sx, sy, sz) {
      tmpE.set(rx || 0, ry || 0, rz || 0, 'YXZ');
      tmpQ.setFromEuler(tmpE);
      tmpP.set(x, y, z); tmpS.set(sx || 1, sy || 1, sz || 1);
      return new THREE.Matrix4().compose(tmpP, tmpQ, tmpS);
    }
    function add(geo, mat, m, opt) {
      var g = geo.index ? geo.toNonIndexed() : geo.clone();
      Object.keys(g.attributes).forEach(function (k) { if (k !== 'position' && k !== 'normal' && k !== 'uv') g.deleteAttribute(k); });
      if (!g.attributes.uv) g.setAttribute('uv', new THREE.Float32BufferAttribute(new Float32Array(g.attributes.position.count * 2), 2));
      if (!g.attributes.normal) g.computeVertexNormals();
      g.applyMatrix4(m);
      var keyName = mat.uuid + (opt && opt.noShadow ? '-n' : '');
      if (!buckets.has(keyName)) buckets.set(keyName, { mat: mat, geos: [], noShadow: opt && opt.noShadow });
      buckets.get(keyName).geos.push(g);
    }
    function flush() {
      buckets.forEach(function (b) {
        var merged = A.mergeGeometries(b.geos, false);
        var mesh = new THREE.Mesh(merged, b.mat);
        mesh.castShadow = !b.noShadow; mesh.receiveShadow = !b.mat.transparent;
        mesh.matrixAutoUpdate = false;
        if (b.mat.transparent) mesh.renderOrder = 2;
        scene.add(mesh);
        b.geos.forEach(function (g) { g.dispose(); });
      });
      buckets.clear();
    }
    /* Courbes : un tube fusionné par matériau. */
    function cable(points, r, mat, segs) {
      var c = new THREE.CatmullRomCurve3(points, false, 'centripetal');
      add(new THREE.TubeGeometry(c, segs || 28, r, 5, false), mat, new THREE.Matrix4(), { noShadow: true });
    }
    /* Taches au sol (ombres de contact) et halos additifs, une géométrie chacun. */
    var aoGeos = [], glowGeos = [];
    function quad(list, x, y, z, w, d, ry, alpha, color) {
      var g = new THREE.PlaneGeometry(w, d); g.rotateX(-Math.PI / 2); if (ry) g.rotateY(ry); g.translate(x, y, z);
      var n = g.attributes.position.count, col = new Float32Array(n * 4);
      var c = new THREE.Color(color == null ? 0xffffff : color);
      for (var i = 0; i < n; i++) { col[i * 4] = c.r; col[i * 4 + 1] = c.g; col[i * 4 + 2] = c.b; col[i * 4 + 3] = alpha; }
      g.setAttribute('color', new THREE.BufferAttribute(col, 4));
      g.deleteAttribute('normal');
      list.push(g);
    }
    function ao(x, z, w, d, a, y, ry) { quad(aoGeos, x, (y == null ? ISLAND_TOP : y) + 0.004, z, w, d, ry, a == null ? 0.55 : a, 0x000000); }
    function glow(x, y, z, w, d, color, a, ry) { quad(glowGeos, x, y, z, w, d, ry, a, color); }

    /* Géométries partagées */
    function bent(geo, k) {
      var g = geo.toNonIndexed(), p = g.attributes.position;
      for (var i = 0; i < p.count; i++) p.setZ(i, p.getZ(i) - k * p.getX(i) * p.getX(i));
      g.computeVertexNormals(); return g;
    }
    var G = {
      deskTop: new RoundedBox(1.62, 0.036, 0.8, 2, 0.014),
      post: new RoundedBox(0.055, 0.66, 0.06, 1, 0.01),
      footBar: new RoundedBox(0.07, 0.03, 0.74, 1, 0.012),
      arm: new RoundedBox(0.05, 0.03, 0.7, 1, 0.01),
      beam: new RoundedBox(1.4, 0.04, 0.04, 1, 0.01),
      modesty: new RoundedBox(1.3, 0.26, 0.012, 1, 0.004),
      tray: new RoundedBox(1.1, 0.05, 0.11, 1, 0.008),
      glide: new THREE.CylinderGeometry(0.02, 0.022, 0.012, 10),
      grommet: new THREE.CylinderGeometry(0.03, 0.03, 0.006, 16),
      bezel: new RoundedBox(1.045, 0.69, 0.026, 3, 0.012),
      back: new RoundedBox(0.9, 0.5, 0.05, 4, 0.022),
      vesa: new RoundedBox(0.16, 0.16, 0.03, 2, 0.008),
      hinge: new THREE.CylinderGeometry(0.022, 0.022, 0.11, 16),
      neck: new RoundedBox(0.075, 0.42, 0.024, 2, 0.01),
      foot: new RoundedBox(0.3, 0.014, 0.22, 3, 0.006),
      kbd: new RoundedBox(0.455, 0.014, 0.148, 2, 0.006),
      key: new RoundedBox(0.026, 0.011, 0.023, 1, 0.003),
      keysPlane: new THREE.BoxGeometry(0.42, 0.008, 0.12),
      mouse: (function () { var g = new THREE.SphereGeometry(1, 20, 12, 0, Math.PI * 2, 0, Math.PI / 2); g.scale(0.032, 0.02, 0.054); return g; })(),
      pad: new RoundedBox(0.26, 0.004, 0.21, 1, 0.002),
      seat: new RoundedBox(0.5, 0.075, 0.48, 3, 0.03),
      chairBack: bent(new RoundedBox(0.47, 0.52, 0.05, 6, 0.024), 0.55),
      spine: new RoundedBox(0.06, 0.38, 0.03, 1, 0.01),
      armPost: new RoundedBox(0.03, 0.2, 0.05, 1, 0.01),
      armPad: new RoundedBox(0.06, 0.025, 0.24, 2, 0.01),
      mech: new RoundedBox(0.2, 0.045, 0.2, 1, 0.012),
      gas: new THREE.CylinderGeometry(0.017, 0.017, 0.2, 12),
      gasCover: new THREE.CylinderGeometry(0.028, 0.03, 0.12, 12),
      chairLeg: new RoundedBox(0.3, 0.026, 0.038, 1, 0.01),
      caster: new THREE.SphereGeometry(0.022, 10, 8),
      lapBase: new RoundedBox(0.62, 0.018, 0.42, 3, 0.01),
      lapLid: new RoundedBox(0.62, 0.41, 0.01, 3, 0.007),
      lapPad: new THREE.BoxGeometry(0.17, 0.002, 0.1),
      phone: new RoundedBox(0.165, 0.34, 0.014, 3, 0.02),
      phoneStand: new RoundedBox(0.12, 0.02, 0.1, 2, 0.006),
      tower: new RoundedBox(0.22, 0.48, 0.48, 3, 0.02),
      mug: new THREE.CylinderGeometry(0.035, 0.032, 0.09, 20),
      mugHandle: new THREE.TorusGeometry(0.022, 0.006, 8, 16, Math.PI),
      paper: new THREE.BoxGeometry(0.21, 0.003, 0.297),
      notebook: new RoundedBox(0.15, 0.014, 0.21, 1, 0.004),
      penCup: new THREE.CylinderGeometry(0.03, 0.03, 0.1, 16, 1, true),
      pen: new THREE.CylinderGeometry(0.004, 0.004, 0.14, 6),
      note: new THREE.BoxGeometry(0.07, 0.07, 0.002),
      pot: new THREE.CylinderGeometry(0.17, 0.13, 0.34, 28),
      soil: new THREE.CylinderGeometry(0.155, 0.155, 0.01, 24),
      smallPot: new THREE.CylinderGeometry(0.045, 0.038, 0.07, 16),
      leaf: (function () { var g = new THREE.SphereGeometry(1, 10, 6); g.scale(0.045, 0.006, 0.13); g.translate(0, 0, 0.12); return g; })(),
      bud: new THREE.IcosahedronGeometry(0.05, 1),
      led: new THREE.SphereGeometry(0.009, 10, 8),
      lampBase: new THREE.CylinderGeometry(0.07, 0.08, 0.02, 20),
      lampArm: new THREE.CylinderGeometry(0.008, 0.008, 0.32, 8),
      lampHead: new THREE.CylinderGeometry(0.04, 0.075, 0.09, 20, 1, true),
      lampBulb: new THREE.CircleGeometry(0.068, 20)
    };

    /* Touches : une instance par touche (moyen et haut), sinon une texture. */
    var KEY_LAYOUT = (function () {
      var rows = [[1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1], [1.5, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1.5], [1.75, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2.25], [2.25, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2.75], [1.25, 1.25, 1.25, 6.25, 1.25, 1.25, 1.25, 1.25]];
      var u = 0.0295, out = [];
      rows.forEach(function (r, ri) {
        var tot = r.reduce(function (a, b) { return a + b; }, 0), x = -tot * u / 2;
        r.forEach(function (w) { out.push([x + w * u / 2, (ri - 2) * 0.0255, w]); x += w * u; });
      });
      return out;
    })();
    var keyMats = [];
    function keys(cx, cy, cz, sx, rx) {
      if (!TIER.keys) return false;
      KEY_LAYOUT.forEach(function (k) {
        var m = mat4(cx + k[0] * sx, cy + Math.sin(rx || 0) * -k[1], cz + k[1] * Math.cos(rx || 0), 0, rx || 0, 0, k[2] * sx * 0.96 + (k[2] > 1 ? 0.02 : 0), 1, 1);
        keyMats.push(m);
      });
      return true;
    }
    var keysTex = tex(canvasOf(512, 160, function (g) {
      g.fillStyle = '#1a1d22'; g.fillRect(0, 0, 512, 160);
      for (var r = 0; r < 5; r++) for (var c = 0; c < 14; c++) {
        var w = 31, x = 6 + c * 36, y = 6 + r * 30;
        if (r === 4 && c > 3 && c < 10) { if (c === 4) { g.fillStyle = '#3a3f47'; g.fillRect(x, y, 36 * 6 - 5, 25); } continue; }
        g.fillStyle = '#3a3f47'; g.fillRect(x, y, w, 25);
        g.fillStyle = '#4a5058'; g.fillRect(x + 2, y + 2, w - 4, 4);
      }
    }));
    keysTex.wrapS = keysTex.wrapT = THREE.ClampToEdgeWrapping;
    var keysTexMat = std(0xffffff, 0.6, 0, { map: keysTex });

    /* ---------- Écrans ---------- */
    var CW = TIER.atlas, CH = Math.round(CW * 0.625);
    var atlas = window.Ecrans.buildAtlas(ATLAS_KINDS, CW, CH, 4);
    var atlasTex = new THREE.CanvasTexture(atlas);
    atlasTex.colorSpace = THREE.SRGBColorSpace; atlasTex.anisotropy = maxAniso;
    var screenMat = new THREE.MeshBasicMaterial({ map: atlasTex, toneMapped: false, color: 0xc9ced6 });
    /* Écran des fonctions : deux toiles et deux textures qui alternent. Le changement d'onglet peint
       la suivante une fois, l'envoie une fois au GPU, et l'ouverture en cercle se fait dans le shader. */
    var heroCanvases = [0, 1].map(function () { var c = document.createElement('canvas'); c.width = 2048; c.height = 1280; return c; });
    var heroTexs = heroCanvases.map(function (c) { var t = new THREE.CanvasTexture(c); t.colorSpace = THREE.SRGBColorSpace; t.anisotropy = maxAniso; return t; });
    var heroCur = 0;
    var heroCanvas = heroCanvases[0], heroCtx = heroCanvas.getContext('2d'), heroTex = heroTexs[0];
    var heroMat = new THREE.MeshBasicMaterial({ map: heroTex, toneMapped: false, color: 0xf6f8fa });
    var heroU = { uPrev: { value: heroTexs[1] }, uR: { value: 3 }, uO: { value: new THREE.Vector2(0.43, 0.7) } };
    heroMat.onBeforeCompile = function (sh) {
      Object.assign(sh.uniforms, heroU);
      sh.fragmentShader = 'uniform sampler2D uPrev; uniform float uR; uniform vec2 uO;\n' + sh.fragmentShader.replace('#include <map_fragment>', [
        'vec4 sampledDiffuseColor = texture2D( map, vMapUv );',
        'if (uR < 2.5) { float dr = length((vMapUv - uO) * vec2(1.6, 1.0)); sampledDiffuseColor = mix(texture2D( uPrev, vMapUv ), sampledDiffuseColor, smoothstep(uR, uR - 0.004, dr)); }',
        'diffuseColor *= sampledDiffuseColor;'
      ].join('\n'));
    };
    var phoneCanvas = window.Ecrans.buildAtlas(['phone'], 256, 528, 1);
    var phoneTex = new THREE.CanvasTexture(phoneCanvas); phoneTex.colorSpace = THREE.SRGBColorSpace;
    var phoneMat = new THREE.MeshBasicMaterial({ map: phoneTex, toneMapped: false, color: 0xd8dde4 });
    var strangerTex = new THREE.CanvasTexture(canvasOf(512, 320, function (g) {
      g.fillStyle = '#1a0f10'; g.fillRect(0, 0, 512, 320);
      g.font = '500 30px "IBM Plex Mono", monospace'; g.fillStyle = '#ff8a7a';
      g.fillText('203.0.113.47', 40, 90);
      g.font = '400 22px "IBM Plex Mono", monospace'; g.fillStyle = '#c99a94';
      g.fillText('X-Forwarded-For: 10.0.0.8', 40, 150);
      g.fillText('GET console.<domaine>', 40, 190);
    }));
    strangerTex.colorSpace = THREE.SRGBColorSpace;
    var strangerMat = new THREE.MeshBasicMaterial({ map: strangerTex, toneMapped: false });

    /* Verre des écrans : un reflet diagonal qui glisse avec la caméra. Une seule géométrie. */
    var glassGeos = [];
    var glassMat = new THREE.ShaderMaterial({
      transparent: true, depthWrite: false, toneMapped: false,
      polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2,
      vertexShader: 'varying vec2 vUv; varying vec3 vW; void main(){ vUv = uv; vec4 w = modelMatrix * vec4(position, 1.0); vW = w.xyz; gl_Position = projectionMatrix * viewMatrix * w; }',
      fragmentShader: [
        'varying vec2 vUv; varying vec3 vW;',
        'void main(){',
        '  vec3 v = normalize(cameraPosition - vW);',
        '  float s = vUv.x * 0.8 + vUv.y * 1.1 + v.x * 0.9 - v.y * 0.6 + vW.x * 0.05;',
        '  float f = fract(s * 0.55);',
        '  float bandA = smoothstep(0.0, 0.06, f) * (1.0 - smoothstep(0.06, 0.34, f));',
        '  float edge = 1.0 - smoothstep(0.0, 0.035, min(min(vUv.x, 1.0 - vUv.x), min(vUv.y, 1.0 - vUv.y)));',
        '  float a = bandA * 0.07 + 0.012 + edge * 0.05;',
        '  gl_FragColor = vec4(vec3(0.86, 0.92, 1.0), a);',
        '}'
      ].join('\n')
    });

    function screenPlane(w, h, kind) {
      var geo = new THREE.PlaneGeometry(w, h);
      var mat = screenMat;
      if (kind === 'hero') mat = heroMat;
      else if (kind === 'phone') mat = phoneMat;
      else if (kind === 'stranger') mat = strangerMat;
      else {
        var i = ATLAS_KINDS.indexOf(kind), col = i % 4, row = Math.floor(i / 4);
        var u0 = col / 4, u1 = (col + 1) / 4, v1 = 1 - row / 2, v0 = 1 - (row + 1) / 2;
        var inset = 0.002;
        var uv = geo.attributes.uv;
        for (var k = 0; k < uv.count; k++) uv.setXY(k, uv.getX(k) ? u1 - inset : u0 + inset, uv.getY(k) ? v1 - inset : v0 + inset);
      }
      var mesh = new THREE.Mesh(geo, mat);
      return mesh;
    }
    function glassOn(mesh, w, h) {
      mesh.updateMatrixWorld(true);
      var g = new THREE.PlaneGeometry(w, h); g.translate(0, 0, 0.0015); g.applyMatrix4(mesh.matrixWorld);
      g.deleteAttribute('normal'); glassGeos.push(g);
    }

    var ledPositions = [];
    var heroScreen = null;
    var posteTops = [];

    /* Bureau : plateau stratifié, piètement en T, poutre, voile de fond, goulotte, passe-câble. */
    function deskFrame(x, z) {
      var y0 = ISLAND_TOP;
      add(G.deskTop, M.desk, mat4(x, y0 + 0.722, z));
      [-0.72, 0.72].forEach(function (dx) {
        add(G.post, M.aluDark, mat4(x + dx, y0 + 0.36, z - 0.04));
        add(G.footBar, M.aluDark, mat4(x + dx, y0 + 0.03, z));
        add(G.arm, M.aluDark, mat4(x + dx, y0 + 0.69, z));
        add(G.glide, M.rubber, mat4(x + dx, y0 + 0.006, z - 0.34));
        add(G.glide, M.rubber, mat4(x + dx, y0 + 0.006, z + 0.34));
      });
      add(G.beam, M.aluDark, mat4(x, y0 + 0.64, z - 0.04));
      add(G.modesty, M.aluDark, mat4(x, y0 + 0.47, z - 0.37));
      add(G.tray, M.graphite, mat4(x, y0 + 0.655, z - 0.27));
      add(G.grommet, M.rubber, mat4(x + 0.28, y0 + 0.741, z - 0.3), { noShadow: true });
      ao(x, z, 1.95, 1.15, 0.5);
    }

    /* Chaise de bureau : piètement à 5 branches et roulettes, vérin, assise, dossier galbé, accoudoirs. */
    function chair(x, z, rot, mat) {
      var y0 = ISLAND_TOP, c = Math.cos(rot), s = Math.sin(rot);
      function P(lx, lz) { return [x + lx * c + lz * s, z - lx * s + lz * c]; }
      for (var f = 0; f < 5; f++) {
        var a = f * 1.2566 + rot;
        add(G.chairLeg, M.chairFrame, mat4(x + Math.cos(a) * 0.15, y0 + 0.075, z - Math.sin(a) * 0.15, a, 0, 0.12));
        add(G.caster, M.rubber, mat4(x + Math.cos(a) * 0.29, y0 + 0.024, z - Math.sin(a) * 0.29));
      }
      add(G.gasCover, M.chairFrame, mat4(x, y0 + 0.15, z));
      add(G.gas, M.chrome, mat4(x, y0 + 0.27, z));
      add(G.mech, M.chairFrame, mat4(x, y0 + 0.37, z, rot));
      add(G.seat, mat, mat4(x, y0 + 0.42, z, rot));
      var b = P(0, 0.25); add(G.spine, M.chairFrame, mat4(b[0], y0 + 0.56, b[1], rot, 0.1));
      var bk = P(0, 0.27); add(G.chairBack, mat, mat4(bk[0], y0 + 0.82, bk[1], rot, 0.12));
      [-0.27, 0.27].forEach(function (lx) {
        var p = P(lx, 0.02); add(G.armPost, M.chairFrame, mat4(p[0], y0 + 0.52, p[1], rot));
        var q = P(lx, -0.02); add(G.armPad, M.chairFrame, mat4(q[0], y0 + 0.63, q[1], rot));
      });
      ao(x, z, 0.75, 0.75, 0.42);
    }

    /* Un bureau avec son poste, posé à (x, z), orienté vers +z (l'écran regarde +z). */
    function desk(x, z, p, idx) {
      var y0 = ISLAND_TOP;
      deskFrame(x, z);
      var top = DESK_TOP;
      var sz = z - 0.12;
      var h = hash(idx * 3.17 + 1.3);
      if (p.kind === 'desk' || p.kind === 'tower') {
        var sy = top + 0.2 + 0.3475;
        add(G.foot, M.alu, mat4(x, top + 0.007, sz - 0.06));
        add(G.neck, M.alu, mat4(x, top + 0.22, sz - 0.1, 0, -0.06));
        add(G.hinge, M.aluDark, mat4(x, sy - 0.03, sz - 0.088, 0, 0, Math.PI / 2));
        add(G.vesa, M.graphite, mat4(x, sy - 0.02, sz - 0.07));
        add(G.back, M.graphite, mat4(x, sy, sz - 0.04));
        add(G.bezel, M.bezel, mat4(x, sy - 0.008, sz));
        var scr = screenPlane(1.0, 0.625, p.scr);
        scr.position.set(x, sy + 0.012, sz + 0.0135);
        scene.add(scr); glassOn(scr, 1.0, 0.625);
        if (p.hero) heroScreen = scr;
        ledPositions.push([x + 0.47, sy - 0.335, sz + 0.0135]);
        posteTops.push(new THREE.Vector3(x, sy + 0.36, sz - 0.08));
        /* lumière de l'écran sur le plateau */
        glow(x, top + 0.003, z + 0.02, 1.3, 0.62, 0x9ec4ff, 0.32);
        if (h > 0.55) add(G.note, M.note, mat4(x + 0.42, sy + 0.25, sz + 0.0145, 0, 0, 0.12 - h * 0.2), { noShadow: true });
        /* câble : dos de l'écran, passe-câble, goulotte, pied */
        cable([new THREE.Vector3(x + 0.04, sy - 0.1, sz - 0.07), new THREE.Vector3(x + 0.05, top + 0.2, sz - 0.12), new THREE.Vector3(x + 0.2, top + 0.03, z - 0.3),
          new THREE.Vector3(x + 0.28, top - 0.02, z - 0.3), new THREE.Vector3(x + 0.5, y0 + 0.66, z - 0.27), new THREE.Vector3(x + 0.7, y0 + 0.45, z - 0.2),
          new THREE.Vector3(x + 0.72, y0 + 0.03, z - 0.22), new THREE.Vector3(x + 0.9, y0 + 0.008, z - 0.5)], 0.006, M.rubber, 48);
        var dark = h < 0.5;
        add(G.kbd, dark ? M.graphite : M.alu, mat4(x - 0.04, top + 0.009, z + 0.17, 0, 0.05));
        if (!keys(x - 0.04, top + 0.022, z + 0.17, 1, 0.05)) add(G.keysPlane, keysTexMat, mat4(x - 0.04, top + 0.019, z + 0.17), { noShadow: true });
        add(G.pad, M.fabric, mat4(x + 0.38, top + 0.002, z + 0.18), { noShadow: true });
        add(G.mouse, dark ? M.graphite : M.white, mat4(x + 0.38, top + 0.006, z + 0.18));
        if (p.kind === 'tower') {
          add(G.tower, M.graphite, mat4(x + 0.62, y0 + 0.24, z - 0.1));
          add(towerFrontGeo, towerFrontMat, mat4(x + 0.62, y0 + 0.24, z + 0.1405), { noShadow: true });
          ledPositions[ledPositions.length - 1] = [x + 0.62, y0 + 0.43, z + 0.142];
          ao(x + 0.62, z - 0.1, 0.4, 0.62, 0.6);
        }
      } else if (p.kind === 'laptop') {
        add(G.lapBase, M.alu, mat4(x, top + 0.01, z + 0.02));
        if (!keys(x, top + 0.021, z - 0.035, 1.18, 0)) add(G.keysPlane, keysTexMat, mat4(x, top + 0.021, z - 0.03, 0, 0, 0, 1.25, 1, 1.45), { noShadow: true });
        add(G.lapPad, M.aluDark, mat4(x, top + 0.0195, z + 0.15), { noShadow: true });
        add(G.hinge, M.aluDark, mat4(x, top + 0.02, z - 0.19, 0, 0, Math.PI / 2, 1, 4.5, 1));
        var lid = new THREE.Group();
        lid.position.set(x, top + 0.02, z - 0.19);
        lid.rotation.x = -0.32;
        var lidMesh = new THREE.Mesh(G.lapLid, M.alu); lidMesh.position.set(0, 0.205, -0.006); lidMesh.castShadow = true;
        var bez = new THREE.Mesh(new THREE.PlaneGeometry(0.6, 0.39), M.bezel); bez.position.set(0, 0.205, 0.0005);
        var scr2 = screenPlane(0.56, 0.35, p.scr); scr2.position.set(0, 0.212, 0.001);
        lid.add(lidMesh, bez, scr2); scene.add(lid);
        lid.updateMatrixWorld(true); glassOn(scr2, 0.56, 0.35);
        var ledW = new THREE.Vector3(0.27, 0.02, 0.002).applyMatrix4(lid.matrixWorld);
        ledPositions.push([ledW.x, ledW.y, ledW.z]);
        posteTops.push(new THREE.Vector3(0, 0.42, -0.02).applyMatrix4(lid.matrixWorld));
        glow(x, top + 0.003, z + 0.1, 0.8, 0.45, 0x9ec4ff, 0.26);
        cable([new THREE.Vector3(x - 0.31, top + 0.01, z - 0.1), new THREE.Vector3(x - 0.45, top + 0.004, z - 0.2), new THREE.Vector3(x - 0.3, top + 0.004, z - 0.32), new THREE.Vector3(x + 0.28, top + 0.004, z - 0.3)], 0.005, M.white, 24);
        add(G.mouse, M.white, mat4(x + 0.45, top + 0.006, z + 0.12));
      } else if (p.kind === 'phone') {
        add(G.phoneStand, M.aluDark, mat4(x, top + 0.01, z));
        var ph = new THREE.Group(); ph.position.set(x, top + 0.19, z - 0.02); ph.rotation.x = -0.28;
        var body = new THREE.Mesh(G.phone, M.bezel); body.castShadow = true;
        var scr3 = screenPlane(0.15, 0.315, 'phone'); scr3.position.z = 0.0075;
        ph.add(body, scr3); scene.add(ph);
        ph.updateMatrixWorld(true); glassOn(scr3, 0.15, 0.315);
        ledPositions.push(new THREE.Vector3(0.06, 0.155, 0.008).applyMatrix4(ph.matrixWorld).toArray());
        posteTops.push(new THREE.Vector3(0, 0.2, 0).applyMatrix4(ph.matrixWorld));
        add(G.paper, M.paper, mat4(x - 0.45, top + 0.002, z + 0.05, 0.3), { noShadow: true });
        add(G.notebook, M.binderA, mat4(x + 0.35, top + 0.008, z + 0.12, -0.2));
        glow(x, top + 0.003, z + 0.05, 0.4, 0.3, 0x9ec4ff, 0.2);
      }
      /* objets du bureau, différents d'un poste à l'autre */
      if (h > 0.3) {
        add(G.mug, M.white, mat4(x - 0.62, top + 0.045, z + 0.1 + h * 0.15));
        add(G.mugHandle, M.white, mat4(x - 0.585, top + 0.05, z + 0.1 + h * 0.15, 0, 0, -Math.PI / 2));
      }
      if (h < 0.7) add(G.paper, M.paper, mat4(x + 0.62, top + 0.002, z - 0.12, -0.2 + h), { noShadow: true });
      if (h > 0.2 && h < 0.6) {
        add(G.penCup, M.graphite, mat4(x - 0.66, top + 0.05, z - 0.22));
        add(G.pen, M.cableA, mat4(x - 0.67, top + 0.09, z - 0.22, 0, 0.12, 0.1), { noShadow: true });
        add(G.pen, M.binderC, mat4(x - 0.65, top + 0.09, z - 0.21, 0, -0.1, -0.12), { noShadow: true });
      }
      if (h > 0.65) add(G.notebook, h > 0.85 ? M.binderB : M.binderC, mat4(x + 0.6, top + 0.009, z + 0.12, 0.3));
      if (h > 0.75 && p.kind !== 'tower') {
        add(G.smallPot, M.pot, mat4(x + 0.68, top + 0.035, z - 0.26));
        for (var l = 0; l < 7; l++) add(G.leaf, M.leaf2, mat4(x + 0.68, top + 0.07, z - 0.26, l * 0.9, -0.7 - (l % 2) * 0.3, 0, 0.6, 1, 0.55));
      }
      if (idx % 6 === 2) lamp(x - 0.62, top, z - 0.2);
      if (!p.hero && p.kind !== 'none') chair(x + (h - 0.5) * 0.12, z + 0.72 + h * 0.1, (h - 0.5) * 0.5, idx % 3 === 2 ? M.fabric2 : M.fabric);
    }
    var lampMat = glowMat(0xffe2b0, 2.2);
    function lamp(x, top, z) {
      add(G.lampBase, M.graphite, mat4(x, top + 0.01, z));
      add(G.lampArm, M.aluDark, mat4(x, top + 0.17, z - 0.03, 0, -0.25));
      add(G.lampArm, M.aluDark, mat4(x + 0.0, top + 0.34, z + 0.07, 0, 1.0));
      add(G.lampHead, M.graphite, mat4(x, top + 0.36, z + 0.2, 0, 0.35));
      add(G.lampBulb, lampMat, mat4(x, top + 0.32, z + 0.215, 0, Math.PI / 2 + 0.35), { noShadow: true });
      glow(x, top + 0.004, z + 0.25, 0.7, 0.7, 0xffc98a, 0.45);
    }
    /* Face avant d'une tour : grille d'aération, baie, bouton. */
    var towerFrontGeo = new THREE.PlaneGeometry(0.2, 0.46);
    var towerFrontMat = std(0xffffff, 0.5, 0.4, { map: tex(canvasOf(128, 256, function (g) {
      g.fillStyle = '#20242b'; g.fillRect(0, 0, 128, 256);
      g.fillStyle = '#121419'; for (var y = 70; y < 240; y += 7) for (var x = 14; x < 114; x += 7) { g.beginPath(); g.arc(x, y, 2.2, 0, 7); g.fill(); }
      g.fillStyle = '#2c313a'; g.fillRect(14, 16, 100, 30); g.fillStyle = '#15181d'; g.fillRect(20, 28, 88, 5);
      g.strokeStyle = '#7d8590'; g.lineWidth = 2; g.beginPath(); g.arc(98, 58, 5, 0, 7); g.stroke();
    })) });
    towerFrontMat.map.wrapS = towerFrontMat.map.wrapT = THREE.ClampToEdgeWrapping; towerFrontMat.map.repeat.set(1, 1);

    /* ---------- Îlots : moquette, bordure aluminium, filet lumineux au pied ---------- */
    var islandGeo = new RoundedBox(8.4, 0.3, 7, 4, 0.1);
    var islandBase = new RoundedBox(8.5, 0.12, 7.1, 3, 0.05);
    var stripMat = glowMat(0x4f95ff, 2.2);
    var baseStripMat = glowMat(0x3d84f0, 1.25);
    ORGS.forEach(function (o, i) {
      add(islandBase, M.islandSide, mat4(o.x, 0.06, o.z));
      add(islandGeo, carpets[i], mat4(o.x, 0.21, o.z));
      add(new THREE.BoxGeometry(8.46, 0.035, 0.03), M.alu, mat4(o.x, ISLAND_TOP - 0.004, o.z + 3.5), { noShadow: true });
      add(new THREE.BoxGeometry(8.46, 0.035, 0.03), M.alu, mat4(o.x, ISLAND_TOP - 0.004, o.z - 3.5), { noShadow: true });
      add(new THREE.BoxGeometry(0.03, 0.035, 7.0), M.alu, mat4(o.x - 4.215, ISLAND_TOP - 0.004, o.z), { noShadow: true });
      add(new THREE.BoxGeometry(0.03, 0.035, 7.0), M.alu, mat4(o.x + 4.215, ISLAND_TOP - 0.004, o.z), { noShadow: true });
      add(new THREE.BoxGeometry(8.3, 0.012, 0.012), baseStripMat, mat4(o.x, 0.125, o.z + 3.56), { noShadow: true });
      add(new THREE.BoxGeometry(8.3, 0.012, 0.012), baseStripMat, mat4(o.x, 0.125, o.z - 3.56), { noShadow: true });
      ao(o.x, o.z, 10.2, 8.8, 0.7, 0.0);
      /* plante d'angle : pot, terre, feuillage en feuilles */
      var px = o.x + 3.7, pz = o.z - 3.0;
      add(G.pot, M.pot, mat4(px, ISLAND_TOP + 0.17, pz));
      add(G.soil, M.soil, mat4(px, ISLAND_TOP + 0.335, pz), { noShadow: true });
      var r = rng(100 + i);
      for (var l = 0; l < 46; l++) {
        var ay = r() * Math.PI * 2, h = 0.45 + r() * 0.85, tilt = -0.25 - r() * 0.9;
        add(G.leaf, r() > 0.4 ? M.leaf : M.leaf2, mat4(px + Math.cos(ay) * 0.05, ISLAND_TOP + 0.3 + h * 0.55, pz + Math.sin(ay) * 0.05, ay, tilt, 0, 1.4, 1, 1.6));
      }
      add(new THREE.CylinderGeometry(0.012, 0.016, 0.7, 6), M.wood, mat4(px, ISLAND_TOP + 0.65, pz));
      ao(px, pz, 0.7, 0.7, 0.6);
      /* rangement bas : caisson, plateau bois, joints, poignées, classeurs, petite plante */
      var cx = o.x - 2.5, cz = o.z - 3.12;
      add(new RoundedBox(2.1, 0.7, 0.44, 2, 0.015), M.cabinet, mat4(cx, ISLAND_TOP + 0.35, cz));
      add(new RoundedBox(2.16, 0.03, 0.48, 2, 0.01), M.wood, mat4(cx, ISLAND_TOP + 0.715, cz));
      for (var k = -1; k <= 1; k++) add(new THREE.BoxGeometry(0.006, 0.64, 0.004), M.seam, mat4(cx + k * 0.52, ISLAND_TOP + 0.35, cz + 0.221), { noShadow: true });
      for (var hd = 0; hd < 4; hd++) add(new RoundedBox(0.012, 0.12, 0.018, 1, 0.005), M.alu, mat4(cx - 0.78 + hd * 0.52 + (hd % 2 ? -0.04 : 0.04), ISLAND_TOP + 0.5, cz + 0.232));
      for (var bdr = 0; bdr < 7; bdr++) add(new RoundedBox(0.055, 0.3, 0.24, 1, 0.006), [M.binderA, M.binderB, M.binderC][(bdr + i) % 3], mat4(cx - 0.85 + bdr * 0.062, ISLAND_TOP + 0.88, cz, 0, 0, bdr === 6 ? -0.25 : 0));
      add(G.smallPot, M.pot, mat4(cx + 0.7, ISLAND_TOP + 0.765, cz));
      for (var sl = 0; sl < 8; sl++) add(G.leaf, M.leaf2, mat4(cx + 0.7, ISLAND_TOP + 0.8, cz, sl * 0.8, -0.6 - (sl % 3) * 0.25, 0, 0.7, 1, 0.65));
      ao(cx, cz, 2.5, 0.8, 0.6);
      /* imprimante sur son meuble */
      var ix = o.x + 1.2, iz = o.z - 3.05;
      add(new RoundedBox(0.66, 0.42, 0.52, 2, 0.015), M.graphite, mat4(ix, ISLAND_TOP + 0.21, iz));
      add(new RoundedBox(0.6, 0.3, 0.48, 3, 0.03), M.cabinet, mat4(ix, ISLAND_TOP + 0.57, iz));
      add(new RoundedBox(0.5, 0.03, 0.3, 2, 0.01), M.graphite, mat4(ix, ISLAND_TOP + 0.735, iz - 0.04));
      add(G.paper, M.paper, mat4(ix, ISLAND_TOP + 0.755, iz - 0.02, 0, 0, 0, 1.6, 1, 0.9), { noShadow: true });
      add(new THREE.PlaneGeometry(0.12, 0.07), glowMat(0x6fb2ff, 0.9), mat4(ix + 0.18, ISLAND_TOP + 0.66, iz + 0.241), { noShadow: true });
      ao(ix, iz, 0.9, 0.75, 0.6);
    });
    POSTES.forEach(function (p, i) {
      var o = ORGS[p.o];
      p.x = o.x + p.lx; p.z = o.z + p.lz;
      desk(p.x, p.z, p, i);
    });

    /* ---------- Cloisons : montants aluminium, soubassement en feutre, vitrage dépoli ---------- */
    [-5, 5].forEach(function (wx) {
      add(new RoundedBox(0.3, 0.06, 7.5, 2, 0.02), M.aluDark, mat4(wx, 0.03, 5));
      add(new RoundedBox(0.1, 1.0, 7.3, 2, 0.02), M.felt, mat4(wx, 0.56, 5));
      for (var k = 0; k < 5; k++) add(new RoundedBox(0.075, 2.6, 0.075, 1, 0.012), M.alu, mat4(wx, 1.3, 5 - 3.66 + k * 1.83));
      add(new RoundedBox(0.12, 0.05, 7.4, 1, 0.012), M.alu, mat4(wx, 1.08, 5));
      add(new RoundedBox(0.12, 0.06, 7.4, 1, 0.012), M.alu, mat4(wx, 2.57, 5));
      add(new THREE.BoxGeometry(0.02, 1.44, 7.3), M.glass, mat4(wx, 1.82, 5), { noShadow: true });
      add(new THREE.BoxGeometry(0.05, 0.03, 7.3), stripMat, mat4(wx, 2.615, 5), { noShadow: true });
      ao(wx, 5, 0.9, 8.0, 0.6, 0.0);
    });

    /* ---------- Serveur : socle, deux baies équipées, deux écouteurs en modules réseau ---------- */
    add(new RoundedBox(7.4, 0.5, 4.8, 4, 0.08), M.plinth, mat4(SERVER.x, 0.25, SERVER.z));
    add(new THREE.BoxGeometry(7.42, 0.03, 0.03), M.alu, mat4(SERVER.x, 0.5, SERVER.z + 2.4), { noShadow: true });
    add(new THREE.BoxGeometry(7.2, 0.012, 0.012), baseStripMat, mat4(SERVER.x, 0.04, SERVER.z + 2.42), { noShadow: true });
    ao(SERVER.x, SERVER.z, 8.6, 6.0, 0.75, 0.0);
    var edgeGlow = glowMat(0x3d84f0, 1.6);
    add(new THREE.BoxGeometry(7.2, 0.01, 0.01), edgeGlow, mat4(SERVER.x, 0.505, SERVER.z + 2.33), { noShadow: true });
    add(new THREE.BoxGeometry(7.2, 0.01, 0.01), edgeGlow, mat4(SERVER.x, 0.505, SERVER.z - 2.33), { noShadow: true });
    add(new THREE.BoxGeometry(0.01, 0.01, 4.6), edgeGlow, mat4(SERVER.x - 3.63, 0.505, SERVER.z), { noShadow: true });
    add(new THREE.BoxGeometry(0.01, 0.01, 4.6), edgeGlow, mat4(SERVER.x + 3.63, 0.505, SERVER.z), { noShadow: true });
    /* Plaque de l'éditeur sur la face avant du socle : panneau laqué, logo Pulse myIT rétroéclairé */
    var pulseCanvas = canvasOf(1024, 334, function () {});
    var pulseTex = new THREE.CanvasTexture(pulseCanvas);
    pulseTex.colorSpace = THREE.SRGBColorSpace; pulseTex.anisotropy = maxAniso;
    var pulseImg = new Image();
    pulseImg.onload = function () {
      var g = pulseCanvas.getContext('2d');
      g.clearRect(0, 0, 1024, 334); g.drawImage(pulseImg, 0, 0, 1024, 334);
      pulseTex.needsUpdate = true;
    };
    pulseImg.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(PULSE_SVG);
    /* Totem de l'éditeur, à droite du serveur, tourné vers le parc : stèle laquée, logo rétroéclairé */
    var totem = new THREE.Group(); totem.position.set(SERVER.x + 5.4, 0, SERVER.z + 1.6); totem.rotation.y = -0.32;
    var stele = new THREE.Mesh(new RoundedBox(3.0, 1.2, 0.2, 3, 0.05), new THREE.MeshPhysicalMaterial({ color: 0x0b0f15, roughness: 0.22, metalness: 0.35, clearcoat: 1, clearcoatRoughness: 0.05, envMapIntensity: 1.3 }));
    stele.position.y = 0.86; stele.castShadow = true;
    var foot = new THREE.Mesh(new RoundedBox(3.2, 0.26, 0.6, 3, 0.05), M.plinth); foot.position.y = 0.13; foot.castShadow = true;
    var footGlow = new THREE.Mesh(new THREE.BoxGeometry(3.0, 0.012, 0.01), glowMat(0x6fe692, 1.4)); footGlow.position.set(0, 0.2, 0.302);
    var pulsePlate = new THREE.Mesh(new THREE.PlaneGeometry(2.55, 0.829), new THREE.MeshBasicMaterial({ map: pulseTex, transparent: true, toneMapped: false, color: new THREE.Color(1.2, 1.2, 1.2), depthWrite: false }));
    pulsePlate.position.set(0, 0.86, 0.102); pulsePlate.renderOrder = 3;
    totem.add(stele, foot, footGlow, pulsePlate); scene.add(totem);
    ao(SERVER.x + 5.4, SERVER.z + 1.6, 3.8, 1.3, 0.7, 0.0, -0.32);
    glow(SERVER.x + 5.25, 0.004, SERVER.z + 2.05, 3.4, 1.1, 0x6fe692, 0.16, -0.32);

    /* dalles perforées de l'allée froide, devant les baies */
    var tileTex = tex(canvasOf(256, 256, function (g) {
      g.fillStyle = '#2a313b'; g.fillRect(0, 0, 256, 256);
      g.fillStyle = '#12161c'; for (var y = 20; y < 240; y += 12) for (var x = 20; x < 240; x += 12) { g.beginPath(); g.arc(x, y, 3.4, 0, 7); g.fill(); }
      g.strokeStyle = '#3b4350'; g.lineWidth = 4; g.strokeRect(2, 2, 252, 252);
    }), true, 1);
    add(new THREE.PlaneGeometry(2.6, 1.3).rotateX(-Math.PI / 2), std(0xffffff, 0.5, 0.5, { map: tileTex }), mat4(SERVER.x, 0.503, SERVER.z + 0.62), { noShadow: true });
    tileTex.repeat.set(4, 2);

    /* Faces avant des équipements : un atlas dessiné ici (1U, 2U, commutateur, obturateur, onduleur). */
    var U = 0.0655, RW = 1.05;
    var RA = { };
    var rackAtlas = canvasOf(1024, 1024, function (g) {
      var y = 0;
      function region(name, u, draw) { var h = Math.round(64 * u); g.save(); g.translate(0, y); draw(h); g.restore(); RA[name] = { v0: y, h: h, u: u }; y += h + 8; }
      function ears(h) { g.fillStyle = '#16191e'; g.fillRect(0, 0, 26, h); g.fillRect(998, 0, 26, h); g.fillStyle = '#4b525c'; [0.3, 0.7].forEach(function (k) { g.beginPath(); g.arc(13, h * k, 4, 0, 7); g.arc(1011, h * k, 4, 0, 7); g.fill(); }); }
      function bg(h, a, b) { var gr = g.createLinearGradient(0, 0, 0, h); gr.addColorStop(0, a); gr.addColorStop(1, b); g.fillStyle = gr; g.fillRect(0, 0, 1024, h); }
      region('1u', 1, function (h) {
        bg(h, '#30353e', '#24282f'); ears(h);
        g.fillStyle = '#14171b'; for (var x = 40; x < 290; x += 9) for (var yy = 12; yy < h - 8; yy += 10) g.fillRect(x, yy, 5, 6);
        for (var b = 0; b < 8; b++) { g.fillStyle = '#1a1e24'; g.fillRect(320 + b * 54, 8, 48, h - 16); g.fillStyle = '#4b535e'; g.fillRect(324 + b * 54, h - 18, 40, 5); g.fillStyle = '#0c0e11'; g.fillRect(352 + b * 54, 14, 8, 6); }
        g.fillStyle = '#d2d8df'; g.fillRect(780, 16, 120, 30); g.fillStyle = '#7c8591'; g.fillRect(790, 24, 70, 4); g.fillRect(790, 34, 50, 4);
        g.strokeStyle = '#8c949f'; g.lineWidth = 3; g.beginPath(); g.arc(950, h / 2, 9, 0, 7); g.stroke();
      });
      region('2u', 2, function (h) {
        bg(h, '#2e333b', '#22262c'); ears(h);
        g.fillStyle = '#8c949f'; g.fillRect(30, 20, 8, h - 40); g.fillRect(986, 20, 8, h - 40);
        for (var r = 0; r < 3; r++) for (var c = 0; c < 4; c++) {
          var x = 56 + c * 232, yy = 8 + r * 40; g.fillStyle = '#1b1f25'; g.fillRect(x, yy, 222, 34);
          g.fillStyle = '#3d444e'; g.fillRect(x + 8, yy + 24, 160, 5); g.fillStyle = '#0c0e11'; g.fillRect(x + 196, yy + 10, 12, 8);
        }
      });
      region('sw', 1, function (h) {
        bg(h, '#2a2f36', '#1e2228'); ears(h);
        for (var p = 0; p < 24; p++) for (var r = 0; r < 2; r++) {
          var x = 60 + p * 28 + Math.floor(p / 6) * 12, yy = 9 + r * 25;
          g.fillStyle = '#07080a'; g.fillRect(x, yy, 24, 20); g.fillStyle = '#2b3038'; g.fillRect(x + 8, yy + (r ? 16 : 0), 8, 4);
        }
        for (var s = 0; s < 4; s++) { g.fillStyle = '#7f8792'; g.fillRect(820 + s * 40, 12, 34, 40); g.fillStyle = '#0d0f12'; g.fillRect(825 + s * 40, 22, 24, 20); }
        g.fillStyle = '#c9d0d8'; g.fillRect(36, 10, 16, 44);
      });
      region('blank', 1, function (h) {
        bg(h, '#2a2f37', '#22262d'); ears(h);
        g.fillStyle = '#14171b'; for (var x = 40; x < 990; x += 12) for (var yy = 10; yy < h - 6; yy += 11) { g.beginPath(); g.arc(x + (yy % 22 ? 6 : 0), yy, 3, 0, 7); g.fill(); }
      });
      region('ups', 3, function (h) {
        bg(h, '#2c3139', '#202429'); ears(h);
        g.fillStyle = '#123a43'; g.fillRect(110, 40, 260, 100); g.fillStyle = '#5fd0d6'; g.fillRect(126, 58, 120, 10); g.fillRect(126, 80, 200, 8); g.fillRect(126, 100, 160, 8);
        g.fillStyle = '#14171b'; for (var yy = 30; yy < h - 20; yy += 12) g.fillRect(470, yy, 500, 5);
        for (var b = 0; b < 3; b++) { g.strokeStyle = '#8c949f'; g.lineWidth = 3; g.beginPath(); g.arc(140 + b * 50, 166, 11, 0, 7); g.stroke(); }
      });
    });
    var rackTex = tex(rackAtlas, true); rackTex.wrapS = rackTex.wrapT = THREE.ClampToEdgeWrapping;
    var rackFaceMat = std(0xffffff, 0.5, 0.45, { map: rackTex, emissiveMap: rackTex, emissiveIntensity: 0.2 });
    rackFaceMat.emissive.set(0xffffff);
    var rackGrille = tex(canvasOf(256, 256, function (g) {
      g.fillStyle = '#1c2026'; g.fillRect(0, 0, 256, 256);
      [[64, 64], [192, 64], [64, 192], [192, 192]].forEach(function (c) {
        g.strokeStyle = '#0d0f12'; g.lineWidth = 3; for (var r = 10; r < 52; r += 7) { g.beginPath(); g.arc(c[0], c[1], r, 0, 7); g.stroke(); }
        g.fillStyle = '#3a414b'; g.beginPath(); g.arc(c[0], c[1], 9, 0, 7); g.fill();
      });
    }), true);
    rackGrille.wrapS = rackGrille.wrapT = THREE.ClampToEdgeWrapping;
    var rackLeds = [];
    var LED_SPOTS = {
      '1u': (function () { var a = [[0.928, 0.5, 'p']]; for (var b = 0; b < 8; b++) a.push([(356 + b * 54) / 1024, 0.27, 'a']); return a; })(),
      '2u': (function () { var a = []; for (var r = 0; r < 3; r++) for (var c = 0; c < 4; c++) a.push([(258 + c * 232) / 1024, (22 + r * 40) / 128, 'a']); return a; })(),
      sw: (function () { var a = []; for (var p = 0; p < 24; p++) for (var r = 0; r < 2; r++) if (hash(p * 7 + r) > 0.25) a.push([(72 + p * 28 + Math.floor(p / 6) * 12) / 1024, r ? 0.95 : 0.06, 'n']); return a; })(),
      ups: [[0.45, 0.25, 'p'], [0.49, 0.25, 'p'], [0.53, 0.25, 'w']],
      blank: []
    };
    var switchPorts = [];
    function unitFace(kind, cx, yTop, zf) {
      var R = RA[kind], h = R.u * U;
      var g = new THREE.PlaneGeometry(RW, h - 0.002);
      var uv = g.attributes.uv, v0 = 1 - (R.v0 + R.h) / 1024, v1 = 1 - R.v0 / 1024;
      for (var k = 0; k < uv.count; k++) uv.setY(k, uv.getY(k) ? v1 : v0);
      add(g, rackFaceMat, mat4(cx, yTop - h / 2, zf), { noShadow: true });
      LED_SPOTS[kind].forEach(function (s) { rackLeds.push({ p: [cx - RW / 2 + s[0] * RW, yTop - s[1] * h, zf + 0.004], k: s[2] }); });
      if (kind === 'sw') switchPorts.push({ cx: cx, y: yTop - h / 2, z: zf });
    }
    var rackGlass = new THREE.MeshPhysicalMaterial({ color: 0x8ea3bb, roughness: 0.06, metalness: 0.2, transparent: true, opacity: 0.2, depthWrite: false, envMapIntensity: 2.2 });
    function rack(cx, list) {
      var zc = SERVER.z - 0.6, zf = zc + 0.53, y0 = 0.5;
      add(new RoundedBox(1.14, 2.9, 1.02, 1, 0.01), std(0x0b0d10, 0.8), mat4(cx, y0 + 1.5, zc - 0.02));
      [-0.6, 0.6].forEach(function (dx) { add(new RoundedBox(0.04, 3.0, 1.1, 2, 0.01), M.graphite, mat4(cx + dx, y0 + 1.5, zc)); });
      add(new RoundedBox(1.24, 0.05, 1.12, 2, 0.015), M.graphite, mat4(cx, y0 + 3.0, zc));
      add(new THREE.PlaneGeometry(1.0, 0.95).rotateX(-Math.PI / 2), std(0xffffff, 0.6, 0.4, { map: rackGrille }), mat4(cx, y0 + 3.027, zc), { noShadow: true });
      add(new RoundedBox(1.2, 0.08, 1.1, 1, 0.01), M.graphite, mat4(cx, y0 + 0.04, zc));
      [-0.555, 0.555].forEach(function (dx) { add(new RoundedBox(0.05, 2.92, 0.05, 1, 0.008), M.aluDark, mat4(cx + dx, y0 + 1.5, zf + 0.01)); });
      /* porte vitrée : verre fumé, cadre en aluminium, poignée, filet d'état en haut */
      var zg = zf + 0.075;
      add(new THREE.PlaneGeometry(1.08, 2.82), rackGlass, mat4(cx, y0 + 1.5, zg), { noShadow: true });
      add(new RoundedBox(1.14, 0.035, 0.03, 1, 0.008), M.aluDark, mat4(cx, y0 + 2.925, zg));
      add(new RoundedBox(1.14, 0.035, 0.03, 1, 0.008), M.aluDark, mat4(cx, y0 + 0.075, zg));
      add(new RoundedBox(0.035, 2.88, 0.03, 1, 0.008), M.aluDark, mat4(cx - 0.555, y0 + 1.5, zg));
      add(new RoundedBox(0.035, 2.88, 0.03, 1, 0.008), M.aluDark, mat4(cx + 0.555, y0 + 1.5, zg));
      add(new RoundedBox(0.022, 0.42, 0.035, 2, 0.008), M.alu, mat4(cx + 0.49, y0 + 1.55, zg + 0.035));
      add(new THREE.BoxGeometry(0.9, 0.01, 0.006), glowMat(0x59a3ff, 2.0), mat4(cx, y0 + 2.89, zg + 0.018), { noShadow: true });
      var y = y0 + 0.12;
      for (var i = list.length - 1; i >= 0; i--) {
        var kind = list[i], u = RA[kind].u;
        y += u * U;
        unitFace(kind, cx, y, zf);
      }
    }
    var RACK_A = ['1u', '1u', 'sw', 'blank', 'sw', 'blank', '2u', '2u', 'blank', 'blank', '1u', '1u', '1u', '1u', '1u', '1u', 'blank', '2u', '2u', '2u', '2u', 'blank', 'ups'];
    var RACK_B = ['1u', 'sw', 'sw', 'blank', '2u', '2u', 'blank', '1u', '1u', '1u', '1u', '1u', '1u', '1u', '1u', 'blank', '2u', '2u', '2u', 'ups'];
    rack(SERVER.x - 0.75, RACK_A);
    rack(SERVER.x + 0.75, RACK_B);
    /* cordons de brassage sur les commutateurs */
    switchPorts.forEach(function (s, si) {
      for (var c = 0; c < 10; c++) {
        var px = s.cx - RW / 2 + (72 + c * 2.3 * 28) / 1024 * RW, py = s.y + (c % 2 ? -0.012 : 0.012);
        var side = c < 5 ? -1 : 1, ex = s.cx + side * 0.5;
        cable([new THREE.Vector3(px, py, s.z + 0.006), new THREE.Vector3(px, py - 0.01, s.z + 0.05), new THREE.Vector3(lerp(px, ex, 0.6), py - 0.05 - (c % 3) * 0.012, s.z + 0.07), new THREE.Vector3(ex, py - 0.04, s.z + 0.03)], 0.0035, [M.cableA, M.cableB, M.cableC][(c + si) % 3], 16);
      }
    });

    /* Écouteurs : cadre aux angles arrondis (rappel du symbole), voile lumineux animé. */
    function rrShape(w, h, r) {
      var s = new THREE.Shape();
      s.moveTo(-w / 2 + r, -h / 2); s.lineTo(w / 2 - r, -h / 2); s.quadraticCurveTo(w / 2, -h / 2, w / 2, -h / 2 + r);
      s.lineTo(w / 2, h / 2 - r); s.quadraticCurveTo(w / 2, h / 2, w / 2 - r, h / 2);
      s.lineTo(-w / 2 + r, h / 2); s.quadraticCurveTo(-w / 2, h / 2, -w / 2, h / 2 - r);
      s.lineTo(-w / 2, -h / 2 + r); s.quadraticCurveTo(-w / 2, -h / 2, -w / 2 + r, -h / 2);
      return s;
    }
    /* Écouteur : module réseau bas posé sur le socle, en métal anodisé sombre, avec une fente
       d'entrée lumineuse (liseré et voile animé) où arrivent les connexions, et un filet sur le dessus.
       Le repère de l'écouteur est le centre de la fente ; le corps est derrière. */
    var HW = 1.9, HH = 1.15;                  // zone de l'onde du refus, devant la fente
    var SW = 1.12, SH = 0.2;                  // fente
    var doorMat = new THREE.MeshPhysicalMaterial({ color: 0x232a33, roughness: 0.3, metalness: 0.85, clearcoat: 0.6, clearcoatRoughness: 0.2, envMapIntensity: 1.4 });
    var modGeo = new RoundedBox(1.6, 0.66, 0.5, 4, 0.06);
    var slotShape = rrShape(SW + 0.06, SH + 0.06, 0.12);
    slotShape.holes.push(rrShape(SW, SH, 0.09));
    var slotRimGeo = new THREE.ShapeGeometry(slotShape, 16);
    var slotBackGeo = new THREE.ShapeGeometry(rrShape(SW, SH, 0.09), 16);
    var slotBackMat = new THREE.MeshBasicMaterial({ color: 0x05080d });
    var veilMat = function (color) {
      return new THREE.ShaderMaterial({
        transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false,
        uniforms: { uColor: { value: new THREE.Color(color) }, uI: { value: 0.6 }, uTime: { value: 0 }, uIntake: { value: 0 } },
        vertexShader: 'varying vec2 vUv; void main(){ vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.0); }',
        fragmentShader: [
          'uniform vec3 uColor; uniform float uI; uniform float uTime; uniform float uIntake; varying vec2 vUv;',
          'void main(){',
          '  float cy = 1.0 - abs(vUv.y - 0.5) * 2.0;',
          '  float sw = (fract(vUv.x * 0.5 - uTime * 0.18) - 0.5) * 10.0; float sweep = exp(-sw * sw);',
          '  float core = pow(cy, 2.0);',
          '  float a = core * (0.35 + 0.35 * uIntake) + sweep * core * 0.5;',
          '  vec3 c = mix(uColor, vec3(0.85, 0.93, 1.0), core * 0.5 * (0.4 + uIntake * 0.6));',
          '  gl_FragColor = vec4(c * a * uI * 1.6, 1.0);',
          '}'
        ].join('\n')
      });
    };
    var doors = {};
    function door(name, pos, ry) {
      var g = new THREE.Group(); g.position.set(pos.x, pos.y, pos.z); g.rotation.y = ry;
      var body = new THREE.Mesh(modGeo, doorMat); body.position.set(0, -0.05, -0.25); body.castShadow = true;
      var rimMat = glowMat(0x5aa0ff, 2.2);
      var back = new THREE.Mesh(slotBackGeo, slotBackMat); back.position.z = 0.002;
      var rim = new THREE.Mesh(slotRimGeo, rimMat); rim.position.z = 0.004;
      var vm = veilMat(0x2f7dff);
      var veil = new THREE.Mesh(new THREE.PlaneGeometry(SW, SH), vm); veil.position.z = 0.006;
      var top = new THREE.Mesh(new THREE.BoxGeometry(1.44, 0.008, 0.008), rimMat); top.position.set(0, 0.285, 0.004);
      g.add(body, back, rim, veil, top); scene.add(g);
      doors[name] = { group: g, veil: vm, rim: rimMat };
    }
    door('agents', AGENTS_DOOR, 0);
    door('console', CONSOLE_DOOR, -Math.PI / 2);
    /* Onde du refus sur l'écouteur de la console */
    var rippleMat = new THREE.ShaderMaterial({
      transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false, side: THREE.DoubleSide,
      uniforms: { uAge: { value: 1 }, uOn: { value: 0 }, uHit: { value: new THREE.Vector2(0.5, 0.5) } },
      vertexShader: 'varying vec2 vUv; void main(){ vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.0); }',
      fragmentShader: [
        'uniform float uAge; uniform float uOn; uniform vec2 uHit; varying vec2 vUv;',
        'void main(){',
        '  vec2 q = (vUv - uHit) * vec2(1.2, 1.8); float d = length(q);',
        '  float r = uAge * 1.3; float ring = smoothstep(0.07, 0.0, abs(d - r)) * (1.0 - uAge);',
        '  float hexg = abs(sin(vUv.x * 40.0) * sin(vUv.y * 60.0 + vUv.x * 20.0));',
        '  float flash = exp(-d * 5.0) * (1.0 - smoothstep(0.0, 0.35, uAge)) * 1.6;',
        '  float a = (ring * (0.6 + 0.6 * hexg) + flash) * uOn;',
        '  gl_FragColor = vec4(vec3(1.0, 0.27, 0.2) * a * 2.2, 1.0);',
        '}'
      ].join('\n')
    });
    var ripple = new THREE.Mesh(new THREE.PlaneGeometry(HW, HH), rippleMat);
    ripple.position.set(CONSOLE_DOOR.x - 0.03, CONSOLE_DOOR.y + 0.15, CONSOLE_DOOR.z);
    ripple.rotation.y = -Math.PI / 2;
    scene.add(ripple);

    /* Relais : deux anneaux, un cœur, une colonne de lumière vers les baies. */
    var relay = new THREE.Group(); relay.position.set(RELAY.x, RELAY.y, RELAY.z);
    var ringMat = glowMat(0x5aa0ff, 1.7);
    var ringA = new THREE.Mesh(new THREE.TorusGeometry(0.78, 0.022, 12, 128), ringMat);
    var ringB = new THREE.Mesh(new THREE.TorusGeometry(0.6, 0.018, 12, 128), ringMat);
    var core = new THREE.Mesh(new THREE.SphereGeometry(0.16, 24, 16), glowMat(0xbcd8ff, 2.6));
    var shell = new THREE.Mesh(new THREE.TorusGeometry(1.0, 0.05, 16, 96), M.alu);
    shell.rotation.x = Math.PI / 2;
    var shell2 = new THREE.Mesh(new THREE.TorusGeometry(1.0, 0.012, 8, 96), stripMat);
    shell2.rotation.x = Math.PI / 2; shell2.position.y = -0.06;
    relay.add(ringA, ringB, core, shell, shell2);
    scene.add(relay);
    add(new THREE.CylinderGeometry(0.04, 0.04, 1.5, 12), M.alu, mat4(RELAY.x - 0.75, 4.25, RELAY.z - 0.6));
    add(new THREE.CylinderGeometry(0.04, 0.04, 1.5, 12), M.alu, mat4(RELAY.x + 0.75, 4.25, RELAY.z - 0.6));
    var beamMat = new THREE.ShaderMaterial({
      transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false, side: THREE.DoubleSide,
      uniforms: { uTime: { value: 0 }, uOn: { value: 0.3 } },
      vertexShader: 'varying vec2 vUv; varying vec3 vN; varying vec3 vV; void main(){ vUv = uv; vec4 w = modelMatrix * vec4(position,1.0); vN = normalize(mat3(modelMatrix) * normal); vV = normalize(cameraPosition - w.xyz); gl_Position = projectionMatrix * viewMatrix * w; }',
      fragmentShader: [
        'uniform float uTime; uniform float uOn; varying vec2 vUv; varying vec3 vN; varying vec3 vV;',
        'void main(){',
        '  float rim = 1.0 - abs(dot(vN, vV)); float core = pow(1.0 - rim, 3.0);',
        '  float flow = 0.6 + 0.4 * sin(vUv.y * 22.0 - uTime * 5.0);',
        '  float fade = smoothstep(0.0, 0.15, vUv.y) * smoothstep(1.0, 0.75, vUv.y);',
        '  gl_FragColor = vec4(vec3(0.35, 0.6, 1.0) * core * flow * fade * uOn * 1.4, 1.0);',
        '}'
      ].join('\n')
    });
    var beam = new THREE.Mesh(new THREE.CylinderGeometry(0.22, 0.32, 1.4, 24, 1, true), beamMat);
    beam.position.set(RELAY.x, 4.25, RELAY.z);
    scene.add(beam);

    /* Poste du technicien (lieu connu) et source hors liste */
    add(new RoundedBox(3.6, 0.3, 2.8, 3, 0.08), carpets[1], mat4(TECH.x, 0.21, TECH.z));
    add(new RoundedBox(3.7, 0.1, 2.9, 2, 0.03), M.islandSide, mat4(TECH.x, 0.05, TECH.z));
    add(new THREE.BoxGeometry(3.6, 0.012, 0.012), baseStripMat, mat4(TECH.x, 0.105, TECH.z + 1.46), { noShadow: true });
    ao(TECH.x, TECH.z, 4.6, 3.8, 0.7, 0.0);
    var techPoste = { kind: 'laptop', scr: 'console' };
    desk(TECH.x, TECH.z, techPoste, 99);
    var techTop = posteTops.pop(); ledPositions.pop();
    add(new RoundedBox(2.6, 0.2, 2.0, 3, 0.06), M.plinth, mat4(STRANGER.x, 0.1, STRANGER.z));
    add(new THREE.BoxGeometry(2.5, 0.012, 0.012), glowMat(0xff4a3a, 1.2), mat4(STRANGER.x, 0.06, STRANGER.z + 1.01), { noShadow: true });
    ao(STRANGER.x, STRANGER.z, 3.4, 2.8, 0.7, 0.0);
    var sGroup = new THREE.Group(); sGroup.position.set(STRANGER.x, 0.2, STRANGER.z); sGroup.rotation.y = 0.5;
    var sb = new THREE.Mesh(G.lapBase, M.graphite); sb.position.y = 0.01;
    var sl = new THREE.Group(); sl.position.set(0, 0.02, -0.19); sl.rotation.x = -0.3;
    var slm = new THREE.Mesh(G.lapLid, M.graphite); slm.position.set(0, 0.205, -0.006);
    var sls = screenPlane(0.56, 0.35, 'stranger'); sls.position.set(0, 0.212, 0.001);
    sl.add(slm, sls); sGroup.add(sb, sl); scene.add(sGroup);
    sGroup.updateMatrixWorld(true);
    var strangerTop = new THREE.Vector3(0, 0.45, -0.2).applyMatrix4(sGroup.matrixWorld);

    flush();

    /* Touches en instances */
    if (keyMats.length) {
      var keysMesh = new THREE.InstancedMesh(G.key, M.keycap, keyMats.length);
      keyMats.forEach(function (m, i) { keysMesh.setMatrixAt(i, m); });
      keysMesh.castShadow = false; keysMesh.receiveShadow = true;
      scene.add(keysMesh);
    }
    /* Verre des écrans, ombres de contact, halos */
    var glassMesh = new THREE.Mesh(A.mergeGeometries(glassGeos, false), glassMat);
    glassMesh.renderOrder = 3; scene.add(glassMesh);
    var aoMesh = new THREE.Mesh(A.mergeGeometries(aoGeos, false), new THREE.MeshBasicMaterial({ map: tBlob, vertexColors: true, transparent: true, depthWrite: false, polygonOffset: true, polygonOffsetFactor: -1, polygonOffsetUnits: -1 }));
    aoMesh.material.alphaMap = tBlob; aoMesh.material.map = null; aoMesh.material.color.set(0x000000);
    aoMesh.renderOrder = 1; scene.add(aoMesh);
    var glowMesh = new THREE.Mesh(A.mergeGeometries(glowGeos, false), new THREE.MeshBasicMaterial({ map: tBlob, vertexColors: true, transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, polygonOffset: true, polygonOffsetFactor: -2, polygonOffsetUnits: -2 }));
    glowMesh.renderOrder = 1; scene.add(glowMesh);
    /* la couleur des taches est portée par l'attribut ; l'alpha de l'attribut module la carte */
    aoMesh.material.onBeforeCompile = function (s) { s.fragmentShader = s.fragmentShader.replace('#include <alphamap_fragment>', 'diffuseColor.a *= texture2D( alphaMap, vAlphaMapUv ).g;'); };
    glowMesh.material.onBeforeCompile = function (s) { s.fragmentShader = s.fragmentShader.replace('#include <map_fragment>', 'vec4 bt = texture2D( map, vMapUv ); diffuseColor.rgb *= bt.a * vColor.a; diffuseColor.a = 1.0;'); };

    /* LED d'état des postes */
    var leds = new THREE.InstancedMesh(G.led, ledMat, ledPositions.length);
    var ledBase = new THREE.Color(0x4f95ff).multiplyScalar(2.2);
    ledPositions.forEach(function (p, i) {
      leds.setMatrixAt(i, mat4(p[0], p[1], p[2], 0, 0, 0, 1.4, 1.4, 1.4));
      leds.setColorAt(i, ledBase);
    });
    scene.add(leds);
    /* LED des équipements, clignotantes */
    var rackLedMesh = new THREE.InstancedMesh(new THREE.BoxGeometry(0.009, 0.006, 0.004), ledMat, rackLeds.length);
    rackLeds.forEach(function (l, i) { rackLedMesh.setMatrixAt(i, mat4(l.p[0], l.p[1], l.p[2])); rackLedMesh.setColorAt(i, ledBase); });
    scene.add(rackLedMesh);
    var cG = new THREE.Color(0x3fe08a).multiplyScalar(2.2), cA = new THREE.Color(0xffb02e).multiplyScalar(2.2), cB = new THREE.Color(0x59a3ff).multiplyScalar(2.4), cOff = new THREE.Color(0x0a0c0f), cW = new THREE.Color(0xffffff).multiplyScalar(1.8);
    function updateRackLeds(time) {
      for (var i = 0; i < rackLeds.length; i++) {
        var l = rackLeds[i], c;
        if (l.k === 'p') c = cG;
        else if (l.k === 'w') c = cW;
        else if (l.k === 'n') { var f = Math.floor(time * (6 + hash(i) * 10) + hash(i * 3) * 9); c = hash(i * 13 + f) > 0.35 ? (hash(i * 5) > 0.85 ? cA : cG) : cOff; }
        else { var f2 = Math.floor(time * (3 + hash(i) * 5) + hash(i * 7) * 9); c = hash(i * 17 + f2) > 0.55 ? cB : (hash(i * 2) > 0.9 ? cA : cOff); }
        rackLedMesh.setColorAt(i, c);
      }
      rackLedMesh.instanceColor.needsUpdate = true;
    }

    /* ---------- Flux sortants des postes vers l'écouteur des agents ---------- */
    var flowVS = 'attribute float aSeed; varying vec2 vUv; varying float vSeed; void main(){ vUv = uv; vSeed = aSeed; gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.0); }';
    var flowFS = [
      'uniform float uTime; uniform vec3 uColor; uniform float uOn; uniform float uBase; uniform float uSpeed; uniform float uRev;',
      'varying vec2 vUv; varying float vSeed;',
      'void main(){',
      '  float x = mix(vUv.x, 1.0 - vUv.x, uRev);',
      '  float d = fract(x * 1.6 - uTime * uSpeed + vSeed);',
      '  float head = pow(d, 18.0) * 1.0 + pow(d, 5.0) * 0.25;',
      '  float ends = smoothstep(0.0, 0.04, vUv.x) * smoothstep(1.0, 0.94, vUv.x);',
      '  float rim = 0.75 + 0.25 * sin(vUv.y * 6.2831);',
      '  float a = (uBase + head * 1.6) * ends * uOn * rim;',
      '  gl_FragColor = vec4(uColor * a, 1.0);',
      '}'
    ].join('\n');
    function flowMaterial(color, base, speed) {
      return new THREE.ShaderMaterial({
        vertexShader: flowVS, fragmentShader: flowFS, transparent: true, depthWrite: false,
        blending: THREE.AdditiveBlending, toneMapped: false,
        uniforms: { uTime: { value: 0 }, uColor: { value: new THREE.Color(color) }, uOn: { value: 1 }, uBase: { value: base }, uSpeed: { value: speed }, uRev: { value: 0 } }
      });
    }
    function tube(points, radius, seed, segs) {
      var curve = new THREE.CatmullRomCurve3(points, false, 'centripetal');
      var g = new THREE.TubeGeometry(curve, segs || 90, radius, 6, false);
      var n = g.attributes.position.count;
      var s = new Float32Array(n); s.fill(seed);
      g.setAttribute('aSeed', new THREE.BufferAttribute(s, 1));
      return g;
    }
    function lut(points, n) { return new THREE.CatmullRomCurve3(points, false, 'centripetal').getSpacedPoints(n || 200); }
    var doorIn = new THREE.Vector3(AGENTS_DOOR.x, AGENTS_DOOR.y, AGENTS_DOOR.z);
    var flowGeos = [];
    var flowLuts = [];
    posteTops.forEach(function (p, i) {
      var sp = (i % 8 - 3.5) / 3.5, sy = (i % 3 - 1);
      var end = doorIn.clone().add(new THREE.Vector3(sp * 0.04, sy * 0.03, -0.04));
      var mid = p.clone().lerp(doorIn, 0.45); mid.y = 3.1 + (i % 4) * 0.22;
      var pts = [p.clone(), p.clone().add(new THREE.Vector3(0, 0.8, -0.3)), mid,
        doorIn.clone().add(new THREE.Vector3(sp * 0.55, 0.35 + sy * 0.12, 2.6)),
        doorIn.clone().add(new THREE.Vector3(sp * 0.12, sy * 0.05, 0.9)), end];
      flowLuts.push(lut(pts, 240));
      flowGeos.push(tube(pts, 0.016, (i * 0.137) % 1));
    });
    /* derrière l'écouteur, le faisceau rejoint les deux baies */
    [-0.75, 0.75].forEach(function (rx, k) {
      var pts = [doorIn.clone(), doorIn.clone().add(new THREE.Vector3(rx * 0.3, 0.1, -0.9)), new THREE.Vector3(rx, 1.45, SERVER.z + 0.25), new THREE.Vector3(rx, 1.4, SERVER.z - 0.05)];
      flowLuts.push(lut(pts, 120));
      flowGeos.push(tube(pts, 0.026, 0.4 + k * 0.3, 40));
    });
    var flowMat = flowMaterial(new THREE.Color(0x3d8bff).multiplyScalar(1.5), 0.13, 0.32);
    var flows = new THREE.Mesh(A.mergeGeometries(flowGeos, false), flowMat);
    flows.frustumCulled = false;
    scene.add(flows);

    /* Session du technicien, à travers la console, le relais, l'écouteur des agents. */
    var heroIdx = POSTES.findIndex(function (p) { return p.hero; });
    var heroTop = posteTops[heroIdx];
    var sessPts = [
      techTop.clone(), techTop.clone().add(new THREE.Vector3(0.6, 1.0, 0.2)),
      new THREE.Vector3(CONSOLE_DOOR.x - 1.2, CONSOLE_DOOR.y + 0.2, CONSOLE_DOOR.z),
      new THREE.Vector3(CONSOLE_DOOR.x + 0.3, CONSOLE_DOOR.y, CONSOLE_DOOR.z),
      new THREE.Vector3(-1.4, RELAY.y - 0.3, RELAY.z + 0.2),
      new THREE.Vector3(RELAY.x, RELAY.y, RELAY.z),
      new THREE.Vector3(0.9, RELAY.y - 0.8, RELAY.z + 1.3),
      new THREE.Vector3(AGENTS_DOOR.x + 0.3, AGENTS_DOOR.y + 0.1, AGENTS_DOOR.z - 0.3),
      new THREE.Vector3(AGENTS_DOOR.x, AGENTS_DOOR.y, AGENTS_DOOR.z + 0.6),
      heroTop.clone().lerp(doorIn, 0.5).add(new THREE.Vector3(0, 4.4, 0)),
      heroTop.clone().add(new THREE.Vector3(0, 0.9, -0.35)), heroTop.clone()
    ];
    var sessLut = lut(sessPts, 400);
    var sessMat = flowMaterial(new THREE.Color(0xcfe2ff).multiplyScalar(2.0), 0.3, 0.55);
    var sess = new THREE.Mesh(tube(sessPts, 0.034, 0.3, 240), sessMat);
    sess.frustumCulled = false;
    scene.add(sess);
    var sessBack = new THREE.Mesh(sess.geometry, flowMaterial(new THREE.Color(0x6fb0ff).multiplyScalar(1.8), 0.0, 0.4));
    sessBack.material.uniforms.uRev.value = 1; sessBack.frustumCulled = false;
    scene.add(sessBack);

    /* Tentative depuis une IP hors liste, refusée à l'écouteur de la console. */
    var rejectPts = [strangerTop.clone(), strangerTop.clone().add(new THREE.Vector3(1.5, 1.4, 1.5)), new THREE.Vector3(CONSOLE_DOOR.x - 2.5, CONSOLE_DOOR.y + 0.6, CONSOLE_DOOR.z - 1.4), new THREE.Vector3(CONSOLE_DOOR.x - 0.12, CONSOLE_DOOR.y, CONSOLE_DOOR.z - 0.2)];
    var rejectCurve = new THREE.CatmullRomCurve3(rejectPts, false, 'centripetal');
    var rejLut = rejectCurve.getSpacedPoints(200);
    var rejMat = flowMaterial(new THREE.Color(0xff5a46).multiplyScalar(1.5), 0.1, 0.5);
    var rejTube = new THREE.Mesh(tube(rejectPts, 0.016, 0.0, 60), rejMat);
    rejTube.frustumCulled = false;
    scene.add(rejTube);
    var impact = new THREE.Vector3(CONSOLE_DOOR.x - 0.12, CONSOLE_DOOR.y, CONSOLE_DOOR.z - 0.2);

    /* Tentatives d'une organisation vers sa voisine, arrêtées par la cloison (test C3). */
    var tries = [];
    for (var ti = 0; ti < 5; ti++) {
      var bm = new THREE.Mesh(new THREE.RingGeometry(0.12, 0.15, 48), new THREE.MeshBasicMaterial({ color: new THREE.Color(0xff4a3a).multiplyScalar(2.4), toneMapped: false, transparent: true, side: THREE.DoubleSide, depthWrite: false, blending: THREE.AdditiveBlending }));
      bm.rotation.y = Math.PI / 2;
      var tz = 2.6 + ti * 1.15, ty = 0.9 + (ti % 3) * 0.45;
      bm.position.set(-5.06, ty, tz);
      scene.add(bm);
      tries.push({ bm: bm, from: new THREE.Vector3(-7.6, ty, tz), to: new THREE.Vector3(-5.12, ty, tz), off: ti * 0.37 });
    }

    /* ---------- Particules : paquets avec traînée, étincelles, poussière, orbite du relais ---------- */
    var pScale = { value: 800 };
    var ptsMat = new THREE.ShaderMaterial({
      transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false,
      uniforms: { uScale: pScale },
      vertexShader: 'attribute float aSize; attribute vec4 aColor; uniform float uScale; varying vec4 vC; void main(){ vC = aColor; vec4 mv = modelViewMatrix * vec4(position, 1.0); gl_PointSize = clamp(aSize * uScale / -mv.z, 0.0, 64.0); gl_Position = projectionMatrix * mv; }',
      fragmentShader: 'varying vec4 vC; void main(){ vec2 p = gl_PointCoord - 0.5; float d = length(p) * 2.0; float a = exp(-d * d * 3.5) * (1.0 - smoothstep(0.8, 1.0, d)); gl_FragColor = vec4(vC.rgb * vC.a * a, 1.0); }'
    });
    var TRAIL = 9, FLOW_PK = 2, SESS_PK = 4, SPARKS = 30, TRY_SP = 8;
    var nPts = flowLuts.length * FLOW_PK * TRAIL + SESS_PK * TRAIL * 2 + TRAIL + SPARKS + tries.length * (TRAIL + TRY_SP) + 40;
    var pGeo = new THREE.BufferGeometry();
    var pPos = new Float32Array(nPts * 3), pCol = new Float32Array(nPts * 4), pSize = new Float32Array(nPts);
    pGeo.setAttribute('position', new THREE.BufferAttribute(pPos, 3).setUsage(THREE.DynamicDrawUsage));
    pGeo.setAttribute('aColor', new THREE.BufferAttribute(pCol, 4).setUsage(THREE.DynamicDrawUsage));
    pGeo.setAttribute('aSize', new THREE.BufferAttribute(pSize, 1).setUsage(THREE.DynamicDrawUsage));
    var points = new THREE.Points(pGeo, ptsMat); points.frustumCulled = false; points.renderOrder = 4;
    scene.add(points);
    var pi = 0;
    function put(x, y, z, r, g, b, a, s) {
      var k = pi * 3; pPos[k] = x; pPos[k + 1] = y; pPos[k + 2] = z;
      k = pi * 4; pCol[k] = r; pCol[k + 1] = g; pCol[k + 2] = b; pCol[k + 3] = a; pSize[pi] = s; pi++;
    }
    function trail(L, t, len, r, g, b, a, s, step) {
      var n = L.length - 1;
      for (var j = 0; j < TRAIL; j++) {
        var tj = t - j * (step || 0.011);
        if (tj < 0 || tj > 1 || a <= 0.002) { put(0, -50, 0, 0, 0, 0, 0, 0); continue; }
        var P = L[Math.round(tj * n)], k = 1 - j / TRAIL;
        put(P.x, P.y, P.z, r, g, b, a * k * k, s * (0.45 + 0.55 * k));
      }
    }
    var dust = null;
    if (TIER.dust) {
      var dPos = new Float32Array(TIER.dust * 3), dSeed = new Float32Array(TIER.dust), dr = rng(77);
      for (var di = 0; di < TIER.dust; di++) {
        dPos[di * 3] = (dr() - 0.5) * 34; dPos[di * 3 + 1] = 0.4 + dr() * 7; dPos[di * 3 + 2] = -15 + dr() * 28; dSeed[di] = dr();
      }
      var dGeo = new THREE.BufferGeometry();
      dGeo.setAttribute('position', new THREE.BufferAttribute(dPos, 3));
      dGeo.setAttribute('aSeed', new THREE.BufferAttribute(dSeed, 1));
      dust = new THREE.Points(dGeo, new THREE.ShaderMaterial({
        transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false,
        uniforms: { uScale: pScale, uTime: { value: 0 }, uOn: { value: 0 } },
        vertexShader: [
          'attribute float aSeed; uniform float uScale; uniform float uTime; uniform float uOn; varying float vA;',
          'void main(){',
          '  vec3 p = position + vec3(sin(uTime * 0.11 + aSeed * 6.2), sin(uTime * 0.07 + aSeed * 3.1) * 0.6, cos(uTime * 0.09 + aSeed * 4.7)) * 0.45;',
          '  vec4 mv = modelViewMatrix * vec4(p, 1.0);',
          '  float tw = 0.5 + 0.5 * sin(uTime * 0.8 + aSeed * 20.0);',
          '  vA = uOn * (0.3 + 0.7 * tw) * smoothstep(46.0, 10.0, -mv.z) * smoothstep(0.3, 1.5, -mv.z);',
          '  gl_PointSize = clamp((0.03 + aSeed * 0.03) * uScale / -mv.z, 1.0, 48.0);',
          '  gl_Position = projectionMatrix * mv;',
          '}'
        ].join('\n'),
        fragmentShader: 'varying float vA; void main(){ vec2 p = gl_PointCoord - 0.5; float d = length(p) * 2.0; float a = exp(-d * d * 3.0) * (1.0 - smoothstep(0.8, 1.0, d)); gl_FragColor = vec4(vec3(0.55, 0.72, 1.0) * vA * a * 0.55, 1.0); }'
      }));
      dust.frustumCulled = false; dust.renderOrder = 4;
      scene.add(dust);
    }

    /* Anneau de mise en évidence d'un poste (journal d'audit) */
    var hiRing = new THREE.Mesh(new THREE.RingGeometry(0.62, 0.68, 64), new THREE.MeshBasicMaterial({ color: new THREE.Color(0x8fc0ff).multiplyScalar(2.2), toneMapped: false, transparent: true, depthWrite: false }));
    hiRing.rotation.x = -Math.PI / 2;
    scene.add(hiRing);
    var hi = { idx: -1, t0: -10 };

    /* ---------- L'ouverture : un mur bleu percé et épais, le symbole en relief ---------- */
    var K = 6 / 377, CX = 228.5, CY = 228.5;
    function svgShape(d) {
      var tok = d.match(/[MLCZ]|-?\d*\.?\d+/g), s = new THREE.Shape(), i = 0, cmd = 'M';
      function X(v) { return (+v - CX) * K; }
      function Y(v) { return -(+v - CY) * K; }
      while (i < tok.length) {
        if (/[MLCZ]/.test(tok[i])) { cmd = tok[i]; i++; if (cmd === 'Z') continue; }
        if (cmd === 'M') { s.moveTo(X(tok[i]), Y(tok[i + 1])); i += 2; cmd = 'L'; }
        else if (cmd === 'L') { s.lineTo(X(tok[i]), Y(tok[i + 1])); i += 2; }
        else if (cmd === 'C') { s.bezierCurveTo(X(tok[i]), Y(tok[i + 1]), X(tok[i + 2]), Y(tok[i + 3]), X(tok[i + 4]), Y(tok[i + 5])); i += 6; }
        else i++;
      }
      return s;
    }
    var hero = new THREE.Group(); hero.position.set(0, HERO_Y, HERO_Z);
    var holeMin = [(98.912 - CX) * K, -(358.125 - CY) * K], holeMax = [(358.125 - CX) * K, -(98.912 - CY) * K], holeR = 35.347 * K;
    var wallShape = new THREE.Shape();
    wallShape.moveTo(-160, -120); wallShape.lineTo(160, -120); wallShape.lineTo(160, 120); wallShape.lineTo(-160, 120); wallShape.lineTo(-160, -120);
    var hole = new THREE.Path();
    (function () {
      var x0 = holeMin[0], y0 = holeMin[1], x1 = holeMax[0], y1 = holeMax[1], r = holeR;
      hole.moveTo(x0 + r, y0); hole.lineTo(x1 - r, y0); hole.quadraticCurveTo(x1, y0, x1, y0 + r);
      hole.lineTo(x1, y1 - r); hole.quadraticCurveTo(x1, y1, x1 - r, y1); hole.lineTo(x0 + r, y1);
      hole.quadraticCurveTo(x0, y1, x0, y1 - r); hole.lineTo(x0, y0 + r); hole.quadraticCurveTo(x0, y0, x0 + r, y0);
    })();
    wallShape.holes.push(hole);
    var wallMat = new THREE.MeshBasicMaterial({ color: BLUE, toneMapped: false, fog: false });
    var wallSide = new THREE.MeshStandardMaterial({ color: 0x1a66c8, roughness: 0.55, metalness: 0, fog: false, envMap: envTex, envMapIntensity: 1.2 });
    var wallGeo = new THREE.ExtrudeGeometry(wallShape, { depth: 0.05, bevelEnabled: false, curveSegments: 28 });
    wallGeo.translate(0, 0, -0.05);
    var heroWall = new THREE.Mesh(wallGeo, [wallMat, wallSide]);
    hero.add(heroWall);
    var extr = { depth: 0.34, bevelEnabled: true, bevelThickness: 0.06, bevelSize: 0.045, bevelOffset: -0.045, bevelSegments: 8, curveSegments: 48 };
    var symMat = new THREE.MeshPhysicalMaterial({ color: 0xffffff, roughness: 0.26, metalness: 0, clearcoat: 1, clearcoatRoughness: 0.08, emissive: 0xffffff, emissiveIntensity: 0.5, fog: false, envMap: envTex, envMapIntensity: 1.15 });
    var frameMesh = new THREE.Mesh(new THREE.ExtrudeGeometry(svgShape(FRAME_D), extr), symMat);
    frameMesh.position.z = 0.01;
    var pointerMesh = new THREE.Mesh(new THREE.ExtrudeGeometry(svgShape(POINTER_D), extr), symMat);
    var symG = new THREE.Group(); symG.add(frameMesh, pointerMesh); hero.add(symG);
    /* Ombres portées douces, dessinées en canvas, découpées par l'ouverture. */
    function shadowTex(d) {
      var t = new THREE.CanvasTexture(canvasOf(512, 512, function (g) {
        g.filter = 'blur(10px)';
        g.fillStyle = 'rgba(4, 30, 80, 0.55)';
        g.translate(9, 15);
        g.fill(new Path2D(d));
      }));
      t.colorSpace = THREE.SRGBColorSpace; return t;
    }
    var shadowMatFor = function (t) {
      return new THREE.ShaderMaterial({
        transparent: true, depthWrite: false, toneMapped: false, fog: false,
        uniforms: { map: { value: t }, hMin: { value: new THREE.Vector2(holeMin[0], holeMin[1]) }, hMax: { value: new THREE.Vector2(holeMax[0], holeMax[1]) }, hR: { value: holeR }, uA: { value: 1 } },
        vertexShader: 'varying vec2 vUv; varying vec2 vW; void main(){ vUv = uv; vec4 w = modelMatrix * vec4(position,1.0); vW = w.xy; gl_Position = projectionMatrix * viewMatrix * w; }',
        fragmentShader: [
          'uniform sampler2D map; uniform vec2 hMin; uniform vec2 hMax; uniform float hR; uniform float uA; varying vec2 vUv; varying vec2 vW;',
          'void main(){',
          '  vec2 c = (hMin + hMax) * 0.5; vec2 b = (hMax - hMin) * 0.5 - vec2(hR);',
          '  vec2 q = abs(vW - vec2(0.0, ' + HERO_Y.toFixed(3) + ') - c) - b; float sd = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - hR;',
          '  if (sd < 0.0) discard;',
          '  vec4 t = texture2D(map, vUv); gl_FragColor = vec4(0.016, 0.118, 0.314, t.a * uA);',
          '}'
        ].join('\n')
      });
    };
    var shSize = 512 * K;
    var frameShadow = new THREE.Mesh(new THREE.PlaneGeometry(shSize, shSize), shadowMatFor(shadowTex(FRAME_D)));
    frameShadow.position.set((256 - CX) * K, -(256 - CY) * K, 0.004);
    var pointerShadow = new THREE.Mesh(new THREE.PlaneGeometry(shSize, shSize), shadowMatFor(shadowTex(POINTER_D)));
    pointerShadow.position.copy(frameShadow.position); pointerShadow.position.z = 0.006;
    hero.add(frameShadow, pointerShadow);

    /* Profondeur de l'ouverture : halo de la lumière qui sort du cadre, pistes lumineuses gravées dans
       le mur où des impulsions convergent vers le cadre (les postes qui se connectent), poussières en
       suspension devant le mur. Tout s'efface vers la colonne de texte. */
    var FO = 2.87, FR = 1.43;                 // contour extérieur du cadre (demi-côté, rayon)
    var heroFxU = { uTime: { value: 0 }, uOn: { value: 1 }, uPort: { value: 0 } };
    /* masque côté texte : à gauche du cadre en paysage, au-dessus en portrait */
    var HERO_MASK = 'float textMask(vec2 p){ return mix(smoothstep(-4.3, -2.95, p.x), smoothstep(4.4, 3.0, p.y), uPort); }';
    var spill = new THREE.Mesh(new THREE.PlaneGeometry(40, 26), new THREE.ShaderMaterial({
      transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false, fog: false,
      uniforms: heroFxU,
      vertexShader: 'varying vec2 vP; void main(){ vP = position.xy; gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.0); }',
      fragmentShader: [
        'uniform float uTime; uniform float uOn; uniform float uPort; varying vec2 vP;', HERO_MASK,
        'void main(){',
        '  vec2 q = abs(vP) - vec2(' + (FO - FR).toFixed(3) + '); float sd = length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - ' + FR.toFixed(3) + ';',
        '  if (sd < 0.0) discard;',
        '  float g = exp(-sd * 0.8) * 0.13 + exp(-sd * 3.5) * 0.08;',
        '  g *= 0.9 + 0.1 * sin(uTime * 0.8);',
        '  g *= mix(1.0, textMask(vP), 0.85);',
        '  float dn = fract(sin(dot(gl_FragCoord.xy, vec2(12.9898, 78.233))) * 43758.5453) - 0.5;',
        '  gl_FragColor = vec4(vec3(0.42, 0.72, 1.0) * g * uOn + dn * 0.006, 1.0);',
        '}'
      ].join('\n')
    }));
    spill.position.z = 0.002;
    hero.add(spill);

    var trPos = [], trU = [], trSeed = [], trSide = [];
    (function () {
      var r = rng(77), W = 0.022;
      /* côtés : point de départ sur le cadre, normale, sens du coude (perpendiculaire) */
      var buses = [
        { n: [0, 1], t: [-1, 0], a: [-1.2, 1.2], k: 5, bend: -1 },
        { n: [1, 0], t: [0, 1], a: [-0.1, 1.3], k: 4, bend: 1 },
        { n: [0, -1], t: [1, 0], a: [-1.3, 0.1], k: 4, bend: -1 },
        { n: [0, 1], t: [1, 0], a: [0.4, 1.3], k: 3, bend: 1 },
        { n: [0, -1], t: [1, 0], a: [-1.3, -0.4], k: 3, bend: 1 }
      ];
      function seg(a, b, u0, seed) {
        var dx = b[0] - a[0], dy = b[1] - a[1], L = Math.hypot(dx, dy), nx = -dy / L * W / 2, ny = dx / L * W / 2;
        var P = [[a[0] + nx, a[1] + ny], [a[0] - nx, a[1] - ny], [b[0] + nx, b[1] + ny], [b[0] - nx, b[1] - ny]];
        var U = [u0, u0, u0 + L, u0 + L];
        [0, 1, 2, 2, 1, 3].forEach(function (i) { trPos.push(P[i][0], P[i][1], 0.003); trU.push(U[i]); trSeed.push(seed); });
        return u0 + L;
      }
      buses.forEach(function (B, bi) {
        var base = lerp(B.a[0], B.a[1], r() * 0.3), L1 = 0.35 + r() * 0.9, L2 = 0.8 + r() * 1.6;
        for (var j = 0; j < B.k; j++) {
          var off = base + j * 0.17;
          if (off > B.a[1]) break;
          var p0 = [B.n[0] * FO + B.t[0] * off, B.n[1] * FO + B.t[1] * off];
          var l1 = L1 + j * 0.17 * (B.bend < 0 ? 1 : -1) * 0.414 + 0.2;
          var p1 = [p0[0] + B.n[0] * l1, p0[1] + B.n[1] * l1];
          var dg = [(B.n[0] + B.t[0] * B.bend) * 0.7071, (B.n[1] + B.t[1] * B.bend) * 0.7071];
          var p2 = [p1[0] + dg[0] * L2, p1[1] + dg[1] * L2];
          var p3 = [p2[0] + B.n[0] * 14, p2[1] + B.n[1] * 14];
          var sd = r();
          var u = seg(p0, p1, 0, sd); u = seg(p1, p2, u, sd); seg(p2, p3, u, sd);
        }
      });
    })();
    var trGeo = new THREE.BufferGeometry();
    trGeo.setAttribute('position', new THREE.Float32BufferAttribute(trPos, 3));
    trGeo.setAttribute('aU', new THREE.Float32BufferAttribute(trU, 1));
    trGeo.setAttribute('aSeed', new THREE.Float32BufferAttribute(trSeed, 1));
    var traces = new THREE.Mesh(trGeo, new THREE.ShaderMaterial({
      transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false, fog: false,
      uniforms: heroFxU,
      vertexShader: 'attribute float aU; attribute float aSeed; varying float vU; varying float vS; varying vec2 vP; void main(){ vU = aU; vS = aSeed; vP = position.xy; gl_Position = projectionMatrix * modelViewMatrix * vec4(position,1.0); }',
      fragmentShader: [
        'uniform float uTime; uniform float uOn; uniform float uPort; varying float vU; varying float vS; varying vec2 vP;', HERO_MASK,
        'void main(){',
        '  float d = fract(vU * 0.09 + uTime * (0.16 + vS * 0.1) + vS * 7.0);',
        '  float head = pow(d, 30.0) * 2.2 + pow(d, 6.0) * 0.35;',
        '  float near = smoothstep(0.0, 0.25, vU);',
        '  float a = (0.07 + head) * near * exp(-vU * 0.06) * textMask(vP);',
        '  gl_FragColor = vec4(mix(vec3(0.55, 0.8, 1.0), vec3(1.0), clamp(head * 0.5, 0.0, 1.0)) * a * uOn, 1.0);',
        '}'
      ].join('\n')
    }));
    traces.frustumCulled = false;
    hero.add(traces);

    var MOTES = TIER.dust ? 90 : 36;
    var moteGeo = new THREE.BufferGeometry();
    (function () {
      var r = rng(91), P = [], S = [];
      for (var i = 0; i < MOTES; i++) { P.push(-5 + r() * 14, -5.5 + r() * 11, 0.6 + r() * 8.5); S.push(r()); }
      moteGeo.setAttribute('position', new THREE.Float32BufferAttribute(P, 3));
      moteGeo.setAttribute('aSeed', new THREE.Float32BufferAttribute(S, 1));
    })();
    var motes = new THREE.Points(moteGeo, new THREE.ShaderMaterial({
      transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: false, fog: false,
      uniforms: Object.assign({ uPx: { value: 1 } }, heroFxU),
      vertexShader: [
        'attribute float aSeed; uniform float uTime; uniform float uPx; uniform float uPort; varying float vA;', HERO_MASK,
        'void main(){',
        '  vec3 p = position;',
        '  p.y += mod(uTime * (0.05 + aSeed * 0.08) + aSeed * 11.0, 11.0) - 5.5 - (position.y + 5.5) * 0.0;',
        '  p.x += sin(uTime * 0.3 + aSeed * 20.0) * 0.25;',
        '  vec4 mv = modelViewMatrix * vec4(p, 1.0);',
        '  gl_Position = projectionMatrix * mv;',
        '  float sz = (0.04 + aSeed * 0.1) * uPx / -mv.z;',
        '  gl_PointSize = clamp(sz, 1.0, 64.0);',
        '  vA = (0.25 + 0.5 * fract(aSeed * 7.3)) * textMask(p.xy) * smoothstep(5.5, 3.5, abs(p.y));',
        '}'
      ].join('\n'),
      fragmentShader: [
        'uniform float uOn; varying float vA;',
        'void main(){ vec2 c = gl_PointCoord - 0.5; float d = length(c); float a = smoothstep(0.5, 0.0, d) * 0.55;',
        '  gl_FragColor = vec4(vec3(0.75, 0.88, 1.0) * a * vA * uOn, 1.0); }'
      ].join('\n')
    }));
    motes.frustumCulled = false;
    hero.add(motes);
    scene.add(hero);

    /* ---------- Reflets du sol (niveau haut) : rendu miroir à quart de définition, flou par mipmaps ---------- */
    var reflRT = null, mirrorCam = null, reflOverlay = null, texMatrix = new THREE.Matrix4();
    if (TIER.refl) {
      reflRT = new THREE.WebGLRenderTarget(4, 4, { type: THREE.HalfFloatType, generateMipmaps: true, minFilter: THREE.LinearMipmapLinearFilter, magFilter: THREE.LinearFilter });
      mirrorCam = new THREE.PerspectiveCamera();
      reflOverlay = new THREE.Mesh(new THREE.PlaneGeometry(120, 120), new THREE.ShaderMaterial({
        transparent: true, depthWrite: false, blending: THREE.AdditiveBlending, toneMapped: true,
        uniforms: { tRefl: { value: reflRT.texture }, uTexMatrix: { value: texMatrix }, tRough: { value: tGroundR }, uK: { value: 1 } },
        vertexShader: 'uniform mat4 uTexMatrix; varying vec4 vR; varying vec3 vW; void main(){ vec4 w = modelMatrix * vec4(position, 1.0); vW = w.xyz; vR = uTexMatrix * w; gl_Position = projectionMatrix * viewMatrix * w; }',
        fragmentShader: [
          'uniform sampler2D tRefl; uniform sampler2D tRough; uniform float uK; varying vec4 vR; varying vec3 vW;',
          'void main(){',
          '  vec2 uv = vR.xy / vR.w;',
          '  float r = texture2D(tRough, vW.xz * 0.033).r;',
          '  vec3 c = min(texture2D(tRefl, uv, 0.8 + r * 1.6).rgb, vec3(1.4));',
          '  vec3 v = normalize(cameraPosition - vW); float fr = 0.06 + 0.5 * pow(1.0 - max(v.y, 0.0), 4.0);',
          '  float fade = smoothstep(34.0, 12.0, length(vW.xz - vec2(0.0, -2.0)));',
          '  gl_FragColor = vec4(c * fr * fade * uK * (0.75 + 0.5 * (1.0 - r)), 1.0);',
          '}'
        ].join('\n')
      }));
      reflOverlay.rotation.x = -Math.PI / 2; reflOverlay.position.set(0, 0.002, -2);
      reflOverlay.renderOrder = 0;
      scene.add(reflOverlay);
    }
    var reflBias = new THREE.Matrix4().set(0.5, 0, 0, 0.5, 0, 0.5, 0, 0.5, 0, 0, 0.5, 0.5, 0, 0, 0, 1);
    var rv = new THREE.Vector3(), ru = new THREE.Vector3();
    /* Caméra miroir : position, visée et verticale réfléchies par le plan y = 0 (pas d'échelle
       négative, donc pas d'inversion des faces). */
    function renderReflection() {
      camera.updateMatrixWorld();
      mirrorCam.position.set(camera.position.x, -camera.position.y, camera.position.z);
      camera.getWorldDirection(rv); rv.y = -rv.y; rv.add(mirrorCam.position);
      ru.set(0, 1, 0).applyQuaternion(camera.quaternion); ru.y = -ru.y;
      mirrorCam.up.copy(ru);
      mirrorCam.lookAt(rv);
      mirrorCam.updateMatrixWorld();
      mirrorCam.projectionMatrix.copy(camera.projectionMatrix);
      mirrorCam.projectionMatrixInverse.copy(camera.projectionMatrixInverse);
      texMatrix.copy(reflBias).multiply(mirrorCam.projectionMatrix).multiply(mirrorCam.matrixWorldInverse);
      reflOverlay.visible = false; ground.visible = false;
      var hv = hero.visible; hero.visible = false;
      var dv = dust ? dust.visible : false; if (dust) dust.visible = false;
      var pv = points.visible; points.visible = false;
      var hidden = [glowMesh, aoMesh, glassMesh, beam];
      var hv2 = hidden.map(function (o) { var v = o.visible; o.visible = false; return v; });
      var fogPrev = scene.fog; scene.fog = null;
      renderer.setRenderTarget(reflRT);
      renderer.clear();
      renderer.render(scene, mirrorCam);
      renderer.setRenderTarget(null);
      scene.fog = fogPrev;
      hidden.forEach(function (o, i) { o.visible = hv2[i]; });
      reflOverlay.visible = true; ground.visible = true; hero.visible = hv; points.visible = pv;
      if (dust) dust.visible = dv;
    }

    /* ---------- Post-traitement ---------- */
    var size = new THREE.Vector2();
    var rt = new THREE.WebGLRenderTarget(4, 4, { type: THREE.HalfFloatType, samples: TIER.msaa });
    var composer = new A.EffectComposer(renderer, rt);
    composer.addPass(new A.RenderPass(scene, camera));
    var bloom = new A.UnrealBloomPass(new THREE.Vector2(512, 512), 0.55, 0.45, 1.15);
    var bloomSetSize = bloom.setSize.bind(bloom);
    bloom.setSize = function (w, h) { bloomSetSize(Math.max(2, Math.round(w / TIER.bloomDiv)), Math.max(2, Math.round(h / TIER.bloomDiv))); };
    composer.addPass(bloom);
    composer.addPass(new A.OutputPass());
    /* Passe finale : profondeur de champ en bascule, traversée (flou radial et aberration), étalonnage,
       vignettage, grain ; anticrénelage FXAA simplifié au niveau bas. */
    var finalPass = new A.ShaderPass({
      uniforms: {
        tDiffuse: { value: null }, uRes: { value: new THREE.Vector2(1, 1) }, uTime: { value: 0 },
        uDof: { value: 0 }, uFocus: { value: new THREE.Vector2(0.5, 0.5) }, uBand: { value: 0.2 }, uMaxR: { value: 9 },
        uWarp: { value: 0 }, uGrade: { value: 1 }, uGrain: { value: 0.022 }, uVig: { value: 0.5 }
      },
      defines: { FXAA: TIER.fxaa ? 1 : 0 },
      vertexShader: 'varying vec2 vUv; void main(){ vUv = uv; gl_Position = projectionMatrix * modelViewMatrix * vec4(position, 1.0); }',
      fragmentShader: [
        'uniform sampler2D tDiffuse; uniform vec2 uRes; uniform float uTime; uniform float uDof; uniform vec2 uFocus; uniform float uBand; uniform float uMaxR;',
        'uniform float uWarp; uniform float uGrade; uniform float uGrain; uniform float uVig; varying vec2 vUv;',
        'float hash12(vec2 p){ vec3 p3 = fract(vec3(p.xyx) * 0.1031); p3 += dot(p3, p3.yzx + 33.33); return fract((p3.x + p3.y) * p3.z); }',
        'vec3 fxaa(vec2 uv){',
        '  vec2 px = 1.0 / uRes; vec3 c = texture2D(tDiffuse, uv).rgb;',
        '  vec3 n = texture2D(tDiffuse, uv + vec2(0.0, px.y)).rgb, s = texture2D(tDiffuse, uv - vec2(0.0, px.y)).rgb;',
        '  vec3 e = texture2D(tDiffuse, uv + vec2(px.x, 0.0)).rgb, w = texture2D(tDiffuse, uv - vec2(px.x, 0.0)).rgb;',
        '  vec3 L = vec3(0.299, 0.587, 0.114); float lc = dot(c, L), ln = dot(n, L), ls = dot(s, L), le = dot(e, L), lw = dot(w, L);',
        '  float range = max(max(max(ln, ls), max(le, lw)), lc) - min(min(min(ln, ls), min(le, lw)), lc);',
        '  if (range < 0.06) return c;',
        '  vec2 dir = normalize(vec2(-(ln - ls), (le - lw)) + 1e-5) * px * 0.8;',
        '  return mix(c, 0.5 * (texture2D(tDiffuse, uv + dir).rgb + texture2D(tDiffuse, uv - dir).rgb), 0.7);',
        '}',
        'void main(){',
        '  vec2 uv = vUv; vec3 col;',
        '  if (uWarp > 0.003) {',
        '    vec2 dir = uv - 0.5; vec3 acc = vec3(0.0);',
        '    for (int i = 0; i < 8; i++) {',
        '      float k = 1.0 - uWarp * 0.1 * float(i) / 7.0;',
        '      acc.r += texture2D(tDiffuse, 0.5 + dir * k * (1.0 + uWarp * 0.014)).r;',
        '      acc.g += texture2D(tDiffuse, 0.5 + dir * k).g;',
        '      acc.b += texture2D(tDiffuse, 0.5 + dir * k * (1.0 - uWarp * 0.014)).b;',
        '    }',
        '    col = acc / 8.0;',
        '  } else {',
        '#if FXAA == 1',
        '    col = fxaa(uv);',
        '#else',
        '    col = texture2D(tDiffuse, uv).rgb;',
        '#endif',
        '    vec2 fd = (uv - uFocus) * vec2(0.45 * uRes.x / uRes.y, 1.0);',
        '    float coc = uDof * smoothstep(uBand, uBand + 0.42, length(fd));',
        '    if (coc > 0.03) {',
        '      vec3 acc = col; float wsum = 1.0;',
        '      for (int i = 0; i < 12; i++) {',
        '        float a = float(i) * 2.39996 + 0.4; float r = sqrt((float(i) + 0.5) / 12.0);',
        '        vec2 o = vec2(cos(a), sin(a)) * r * coc * uMaxR / uRes;',
        '        vec3 s = texture2D(tDiffuse, uv + o).rgb; float sw = 1.0 + dot(s, vec3(0.33)) * 2.5;',
        '        acc += s * sw; wsum += sw;',
        '      }',
        '      col = acc / wsum;',
        '    }',
        '  }',
        '  /* étalonnage : légère courbe en S, ombres vers le bleu de la marque, saturation */',
        '  vec3 g = mix(col, col * col * (3.0 - 2.0 * col), 0.16);',
        '  float l = dot(g, vec3(0.2126, 0.7152, 0.0722));',
        '  g += vec3(0.02, 0.09, 0.26) * (1.0 - smoothstep(0.0, 0.42, l)) * 0.16;',
        '  g = mix(vec3(l), g, 1.07);',
        '  col = mix(col, g, uGrade);',
        '  vec2 vq = (uv - 0.5) * vec2(uRes.x / uRes.y * 0.75, 1.0);',
        '  col *= mix(1.0, smoothstep(1.05, 0.3, length(vq)), uVig * uGrade);',
        '  col += (hash12(uv * uRes + fract(uTime) * 97.0) - 0.5) * uGrain;',
        '  gl_FragColor = vec4(col, 1.0);',
        '}'
      ].join('\n')
    });
    composer.addPass(finalPass);
    var FU = finalPass.uniforms;

    /* ---------- Taille, pixel ratio plafonné et adaptatif ---------- */
    var forcedDpr = /[?&]dpr=([\d.]+)/.exec(qs);
    var dpr = forcedDpr ? +forcedDpr[1] : Math.min(window.devicePixelRatio || 1, TIER.dpr);
    var adaptive = !forcedDpr && !forcedQ && !still;
    var W = 1, H = 1, portrait = false;
    function resize() {
      W = canvas.clientWidth || window.innerWidth; H = canvas.clientHeight || window.innerHeight;
      if (still) { W = still.w; H = still.h; }
      portrait = W / H < 0.85;
      renderer.setPixelRatio(dpr);
      renderer.setSize(W, H, false);
      composer.setPixelRatio(dpr);
      composer.setSize(W, H);
      camera.aspect = W / H;
      camera.updateProjectionMatrix();
      renderer.getSize(size);
      FU.uRes.value.set(W * dpr, H * dpr);
      FU.uMaxR.value = 9 * dpr * Math.min(1.4, H / 900);
      if (reflRT) reflRT.setSize(Math.max(2, Math.round(W * dpr / 3)), Math.max(2, Math.round(H * dpr / 3)));
    }

    /* ---------- Caméra : interpolation de Hermite (Catmull-Rom) entre images clés ---------- */
    var heroTarget = heroScreen.position.clone();
    function keyVec(k, out) {
      var src = KEYS[k];
      var t = src.t === 'hero' ? heroTarget.toArray() : src.t;
      var d = src.d, s = src.s;
      if (portrait && src.m) { d = src.m.d; s = src.m.s; }
      if (still) s = [0, 0];
      else if (!portrait) {
        var a = W / H;
        if (a < 1.5) d *= Math.pow(1.6 / a, 0.75);
      }
      out[0] = t[0]; out[1] = t[1]; out[2] = t[2]; out[3] = Math.log(d); out[4] = src.yaw; out[5] = src.pitch;
      out[6] = s[0]; out[7] = s[1]; out[8] = src.f || 35; out[9] = src.b || 0; out[10] = src.w || 0.2;
      return out;
    }
    var P0 = [], P1 = [], P2 = [], P3 = [], CV = [];
    var cur = { t: new THREE.Vector3(), d: 10, yaw: 0, pitch: 0, sx: 0, sy: 0, fov: 35, dof: 0, band: 0.2 };
    function cameraAt(ci) {
      var n = KEYS.length;
      var i = clamp(Math.floor(ci), 0, n - 1), f = clamp(ci - i, 0, 1);
      if (i === n - 1) f = 0;
      var j = Math.min(i + 1, n - 1), h = Math.max(i - 1, 0), k = Math.min(i + 2, n - 1);
      keyVec(h, P0); keyVec(i, P1); keyVec(j, P2); keyVec(k, P3);
      var t1 = KEYS[i].hold ? 0 : 0.5, t2 = KEYS[j].hold ? 0 : 0.5;
      var f2 = f * f, f3 = f2 * f, h00 = 2 * f3 - 3 * f2 + 1, h10 = f3 - 2 * f2 + f, h01 = -2 * f3 + 3 * f2, h11 = f3 - f2;
      for (var c = 0; c < 11; c++) {
        var m1 = (P2[c] - P0[c]) * t1, m2 = (P3[c] - P1[c]) * t2;
        CV[c] = h00 * P1[c] + h10 * m1 + h01 * P2[c] + h11 * m2;
      }
      cur.t.set(CV[0], CV[1], CV[2]); cur.d = Math.exp(CV[3]); cur.yaw = CV[4]; cur.pitch = CV[5];
      cur.sx = CV[6]; cur.sy = CV[7]; cur.fov = CV[8]; cur.dof = clamp(CV[9], 0, 1); cur.band = CV[10];
      return cur;
    }
    var par = { x: 0, y: 0, tx: 0, ty: 0 };
    function placeCamera(c, time) {
      var wide = sstep(12, 26, c.d);
      var yaw = THREE.MathUtils.degToRad(c.yaw + par.x * (1.4 + 2.2 * wide)), pitch = THREE.MathUtils.degToRad(c.pitch - par.y * (0.9 + 1.2 * wide));
      var sway = still ? 0 : Math.sin(time * 0.21) * 0.25;
      yaw += THREE.MathUtils.degToRad(sway * (c.d > 5 ? 1 : 0.3));
      var cp = Math.cos(pitch);
      camera.position.set(c.t.x + c.d * Math.sin(yaw) * cp, c.t.y + c.d * Math.sin(pitch), c.t.z + c.d * Math.cos(yaw) * cp);
      camera.lookAt(c.t);
      var fov = c.fov + (still ? 0 : Math.sin(time * 0.17) * 0.35 * wide);
      if (Math.abs(camera.fov - fov) > 1e-3) { camera.fov = fov; camera.updateProjectionMatrix(); }
      if (Math.abs(c.sx) > 1e-4 || Math.abs(c.sy) > 1e-4) camera.setViewOffset(W, H, -c.sx * W, -c.sy * H, W, H);
      else camera.clearViewOffset();
      pScale.value = H * dpr / (2 * Math.tan(THREE.MathUtils.degToRad(camera.fov) / 2));
    }

    /* ---------- Repères de défilement ---------- */
    var marks = [];
    function measure() {
      var anchors = Array.prototype.slice.call(document.querySelectorAll('[data-cam]'));
      var vh = window.innerHeight, sy = window.scrollY;
      marks = anchors.map(function (el) {
        var at = el.hasAttribute('data-at') ? parseFloat(el.getAttribute('data-at')) : 0.5;
        return { y: el.getBoundingClientRect().top + sy - vh * at, k: parseFloat(el.getAttribute('data-cam')) };
      });
    }
    function scrollIndex() {
      var y = window.scrollY;
      if (!marks.length) return 0;
      if (y <= marks[0].y) return marks[0].k;
      for (var i = 0; i < marks.length - 1; i++) {
        if (y < marks[i + 1].y) {
          var f = (y - marks[i].y) / Math.max(1, marks[i + 1].y - marks[i].y);
          return lerp(marks[i].k, marks[i + 1].k, f);
        }
      }
      return marks[marks.length - 1].k;
    }

    /* ---------- Étiquettes HTML projetées ---------- */
    var labelDefs = [];
    var labelRoot = opts.labels;
    function label(text, pos, range, cls) {
      if (!labelRoot) return;
      var el = document.createElement('span');
      el.className = 'lbl' + (cls ? ' ' + cls : '');
      el.textContent = text;
      el.setAttribute('aria-hidden', 'true');
      labelRoot.appendChild(el);
      labelDefs.push({ el: el, pos: pos, range: range, shown: false });
    }
    ORGS.forEach(function (o) { label(o.name, new THREE.Vector3(o.x, 0.5, o.z + 3.7), [[2.6, 6.6], [8.6, 12.6]], 'lbl--org'); });
    label('agents.<domaine>', new THREE.Vector3(AGENTS_DOOR.x, AGENTS_DOOR.y + 0.75, AGENTS_DOOR.z - 0.25), [[3.6, 6.6]], 'lbl--net');
    label('console.<domaine>', new THREE.Vector3(CONSOLE_DOOR.x + 0.25, CONSOLE_DOOR.y + 0.75, CONSOLE_DOOR.z), [[4.5, 6.6]], 'lbl--net');
    label('relais', new THREE.Vector3(RELAY.x, RELAY.y + 1.1, RELAY.z), [[4.5, 6.8]], 'lbl--net');
    label('technicien', new THREE.Vector3(TECH.x, 1.9, TECH.z), [[4.5, 6.8]], 'lbl--tech');
    label('IP hors liste', new THREE.Vector3(STRANGER.x, 1.4, STRANGER.z), [[4.5, 5.8]], 'lbl--err');
    label('cloison', new THREE.Vector3(-5, 2.95, 7.6), [[8.6, 10.6]], 'lbl--net');
    var v3 = new THREE.Vector3();
    function updateLabels(ci) {
      for (var i = 0; i < labelDefs.length; i++) {
        var L = labelDefs[i], on = false;
        for (var r = 0; r < L.range.length; r++) if (ci >= L.range[r][0] && ci <= L.range[r][1]) on = true;
        if (on) {
          v3.copy(L.pos).project(camera);
          var lx = (v3.x + 1) / 2, ly = (1 - v3.y) / 2;
          if (v3.z > 1 || lx < 0.03 || lx > 0.97 || ly < 0.1 || ly > 0.97) on = false;
          /* pas d'étiquette sous la colonne de texte */
          else if (!portrait && cur.sx > 0.08 && lx < 0.5) on = false;
          else if (portrait && cur.sy < -0.08 && ly > 0.52) on = false;
          else L.el.style.transform = 'translate(' + (lx * W).toFixed(1) + 'px,' + (ly * H).toFixed(1) + 'px)';
        }
        if (on !== L.shown) { L.el.classList.toggle('is-on', on); L.shown = on; }
      }
    }

    /* ---------- Écran de fonctions : ouverture en cercle depuis le pointeur, zones animées ---------- */
    var fnNow = null, fnPending = null, fnPaintLast = 0;
    var reveal = { t0: -1 };
    function paintFn(cv, key, tm) {
      var g = cv.getContext('2d');
      g.setTransform(1.28, 0, 0, 1.28, 0, 0);
      window.Ecrans.drawFunction(g, key, 1600, 1000, tm);
      g.setTransform(1, 0, 0, 1, 0, 0);
    }
    /* Pendant un défilement rapide, seul le dernier onglet demandé est peint (au plus un toutes les
       120 ms), pour ne pas peindre ni envoyer au GPU les onglets traversés. */
    function setFunction(key, instant) {
      if (instant) { fnPending = null; showFunction(key, true); return; }
      fnPending = key === fnNow ? null : key;
    }
    function showFunction(key, instant) {
      if (key === fnNow) return;
      heroCur = 1 - heroCur;
      heroCanvas = heroCanvases[heroCur]; heroCtx = heroCanvas.getContext('2d');
      heroU.uPrev.value = heroTex;
      heroTex = heroTexs[heroCur];
      paintFn(heroCanvas, key, liveT());
      heroTex.needsUpdate = true;
      heroMat.map = heroTex;
      fnNow = key;
      if (instant) { heroU.uR.value = 3; reveal.t0 = -1; }
      else { heroU.uR.value = 0; reveal.t0 = performance.now(); }
    }
    function stepReveal(now) {
      if (fnPending && now - fnPaintLast > 120) { fnPaintLast = now; var k = fnPending; fnPending = null; showFunction(k, false); }
      if (reveal.t0 < 0) return;
      var f = clamp((now - reveal.t0) / 620, 0, 1), e = 1 - Math.pow(1 - f, 3);
      heroU.uR.value = f >= 1 ? 3 : 2.05 * e;
      if (f >= 1) reveal.t0 = -1;
    }
    var t0 = performance.now();
    function liveT() { return still ? null : (performance.now() - t0) / 1000; }
    var liveLast = 0, liveCache = {};
    var liveTexs = {};
    function stepLive(now, ci) {
      if (!Q.live || still || reveal.t0 >= 0 || fnPending || !fnNow || ci < 7.3 || ci > 8.8 || now - liveLast < 160) return;
      var rects = window.Ecrans.LIVE && window.Ecrans.LIVE[fnNow];
      if (!rects || !heroTex.__ready) return;
      liveLast = now;
      var tm = liveT();
      heroCtx.save();
      heroCtx.beginPath();
      rects.forEach(function (r) { heroCtx.rect(r[0] * 1.28, r[1] * 1.28, r[2] * 1.28, r[3] * 1.28); });
      heroCtx.clip();
      paintFn(heroCanvas, fnNow, tm);
      heroCtx.restore();
      rects.forEach(function (r, i) {
        var x = Math.floor(r[0] * 1.28), y = Math.floor(r[1] * 1.28), w = Math.min(2048 - x, Math.ceil(r[2] * 1.28)), h = Math.min(1280 - y, Math.ceil(r[3] * 1.28));
        var id = w + 'x' + h;
        var lc = liveCache[id];
        if (!lc) { lc = liveCache[id] = document.createElement('canvas'); lc.width = w; lc.height = h; liveTexs[id] = new THREE.Texture(lc); liveTexs[id].colorSpace = THREE.SRGBColorSpace; }
        lc.getContext('2d').clearRect(0, 0, w, h);
        lc.getContext('2d').drawImage(heroCanvas, x, y, w, h, 0, 0, w, h);
        renderer.copyTextureToTexture(liveTexs[id], heroTex, null, new THREE.Vector2(x, 1280 - y - h));
      });
    }
    paintFn(heroCanvas, 'bureau', null); fnNow = 'bureau'; heroTex.needsUpdate = true;
    heroTexs.forEach(function (t) { t.onUpdate = function () { t.__ready = true; }; });

    /* ---------- États animés ---------- */
    var rollback = POSTES.findIndex(function (p) { return p.n === 'PORTABLE-07'; });
    var cBlue = new THREE.Color(0x4f95ff).multiplyScalar(2.2), cWhite = new THREE.Color(0xffffff).multiplyScalar(2.4),
      cAmber = new THREE.Color(0xffb02e).multiplyScalar(2.2), cGreen = new THREE.Color(0x35d07f).multiplyScalar(2.0), cRed = new THREE.Color(0xff4a3a).multiplyScalar(2.4);
    var tmpC = new THREE.Color();
    function updateLeds(time, on) {
      for (var i = 0; i < POSTES.length; i++) {
        var c = cBlue;
        if (on > 0.01) {
          var ph = ((time * 0.16 - i * 0.045) % 1 + 1) % 1;
          if (ph < 0.18) c = tmpC.copy(cBlue).lerp(cWhite, 0.5 + 0.5 * Math.sin(time * 14));
          else if (ph < 0.4) c = cAmber;
          else if (i === rollback && ph < 0.55) c = cRed;
          else if (i === rollback) c = cBlue;
          else if (ph < 0.92) c = cGreen;
          if (c !== cBlue) c = tmpC.copy(cBlue).lerp(c, on);
        }
        leds.setColorAt(i, c);
      }
      leds.instanceColor.needsUpdate = true;
    }

    /* ---------- Boucle ---------- */
    var ci = 0, ciTarget = 0, running = false, last = 0;
    var perf = { frames: 0, sum: 0, worst: 0, samples: [], dpr: dpr, tier: TIER.name, q: Q };
    window.__lucarnePerf = perf;

    function frame(now) {
      if (!running) return;
      requestAnimationFrame(frame);
      tick(now);
    }
    /* Baisse de qualité en direct, du moins visible au plus visible : reflets, définition, flou de
       profondeur, poussière, écran animé, anticrénelage, halo, puis définition encore. */
    function degrade() {
      perf.steps = (perf.steps || 0) + 1;
      if (Q.refl) { Q.refl = false; if (reflOverlay) reflOverlay.visible = false; return; }
      if (dpr > TIER.minDpr) { dpr = Math.max(TIER.minDpr, dpr - 0.25); perf.dpr = dpr; resize(); return; }
      if (Q.dof) { Q.dof = false; return; }
      if (dust && dust.visible) { dust.visible = false; return; }
      if (Q.live) { Q.live = false; return; }
      if (rt.samples > 0) { composer.renderTarget1.samples = composer.renderTarget2.samples = 0; composer.renderTarget1.dispose(); composer.renderTarget2.dispose(); return; }
      if (bloom.enabled) { bloom.enabled = false; return; }
      if (dpr > 0.6) { dpr = Math.max(0.6, dpr - 0.15); perf.dpr = dpr; resize(); }
    }
    var lastCheck = 0;
    function tick(now) {
      var dt = Math.min(0.1, (now - (last || now)) / 1000);
      if (last) {
        var ms = now - last;
        perf.frames++; perf.sum += ms; perf.worst = Math.max(perf.worst, ms);
        if (ms < 250) { perf.samples.push(ms); if (perf.samples.length > 240) perf.samples.shift(); }
        /* toutes les 45 images, sur les 45 dernières (les pauses d'onglet sont ignorées) */
        if (adaptive && perf.frames > 30 && perf.frames - lastCheck >= 45 && perf.samples.length >= 45) {
          lastCheck = perf.frames;
          var recent = perf.samples.slice(-45).sort(function (a, b) { return a - b; });
          var avg = recent.reduce(function (a, b) { return a + b; }, 0) / 45, p75 = recent[33];
          if (avg > 18.5 || p75 > 21) { degrade(); perf.samples.length = 0; }
        }
      }
      last = now;
      ciTarget = scrollIndex();
      ci += (ciTarget - ci) * (1 - Math.exp(-dt * 6));
      if (Math.abs(ciTarget - ci) < 1e-4) ci = ciTarget;
      par.x += (par.tx - par.x) * (1 - Math.exp(-dt * 3));
      par.y += (par.ty - par.y) * (1 - Math.exp(-dt * 3));
      render((now - t0) / 1000, now);
    }

    function render(time, now) {
      /* ouverture : le pointeur entre dans le cadre, clic, puis la caméra traverse */
      var pIn = smoother(clamp(ci / 0.78, 0, 1));
      var off = (1 - pIn) * 7.5;
      /* après le clic, le pointeur s'écarte vers le bas et la droite pour laisser passer la caméra */
      var aside = smoother(clamp((ci - 1.05) / 0.6, 0, 1)) * 3.2;
      pointerMesh.position.set(off * 0.72 + aside, -off * 0.72 - aside * 0.85, 0.01 + (1 - pIn) * 1.6);
      pointerMesh.rotation.z = (1 - pIn) * -0.35;
      var click = band(ci, 0.82, 0.98, 0.08);
      pointerMesh.position.z -= click * 0.12;
      symMat.emissive.setRGB(1 - click * 0.84, 1 - click * 0.52, 1); symMat.emissiveIntensity = 0.5 + click * 0.15;
      symMat.envMapRotation.y = -0.7 + ci * 0.55 + Math.sin(time * 0.25) * 0.06;
      pointerShadow.position.x = (256 - CX) * K + pointerMesh.position.x;
      pointerShadow.position.y = -(256 - CY) * K + pointerMesh.position.y;
      pointerShadow.material.uniforms.uA.value = 1 - clamp(pointerMesh.position.z / 1.6, 0, 1) * 0.7;
      var c = cameraAt(ci);
      placeCamera(c, time);
      sky.position.copy(camera.position);
      hero.visible = ci < 2 || (ci < 3 && camera.position.z > HERO_Z - 1.0);
      if (hero.visible) {
        var tiltK = 1 - sstep(0.4, 1.2, ci);
        symG.rotation.set(par.y * 0.07 * tiltK, par.x * 0.1 * tiltK, 0);
        symG.position.z = 0.04 * tiltK + Math.sin(time * 0.7) * 0.02 * tiltK;
        heroFxU.uTime.value = time; heroFxU.uOn.value = 1 - sstep(1.2, 1.9, ci); heroFxU.uPort.value = camera.aspect < 1 ? 1 : 0;
        motes.material.uniforms.uPx.value = renderer.domElement.height / (2 * Math.tan(camera.fov * Math.PI / 360));
      }

      /* flux, session, refus, tentatives */
      var flowOn = 1 - 0.55 * band(ci, 8.6, 10.6, 0.5);
      flowMat.uniforms.uTime.value = time;
      flowMat.uniforms.uOn.value = flowOn;
      var sessOn = band(ci, 5.4, 8.6, 0.5);
      sessMat.uniforms.uTime.value = time; sessMat.uniforms.uOn.value = sessOn;
      sessBack.material.uniforms.uTime.value = time; sessBack.material.uniforms.uOn.value = sessOn;
      sess.visible = sessBack.visible = sessOn > 0.003;
      doors.console.veil.uniforms.uI.value = 0.35 + sessOn * 0.8;
      doors.agents.veil.uniforms.uI.value = 0.85 + 0.1 * Math.sin(time * 1.6);
      doors.agents.veil.uniforms.uIntake.value = flowOn;
      doors.console.veil.uniforms.uTime.value = doors.agents.veil.uniforms.uTime.value = time;
      /* deux anneaux sur des axes fixes, rotation lente et régulière */
      ringA.rotation.set(0.42, time * 0.45, 0, 'YXZ');
      ringB.rotation.set(Math.PI / 2 - 0.42, -time * 0.32, 0, 'YXZ');
      relayLight.intensity = 5 + sessOn * 6;
      beamMat.uniforms.uTime.value = time; beamMat.uniforms.uOn.value = 0.35 + sessOn * 0.9;

      pi = 0;
      /* paquets des agents : une tête lumineuse et sa traînée, deux par flux */
      var fk = flowOn * (ci > 2.2 ? 1 : 0);
      for (var f = 0; f < flowLuts.length; f++) {
        for (var q = 0; q < FLOW_PK; q++) {
          var tq = ((time * 0.16 + hash(f * 3.1 + q * 7.7) + q / FLOW_PK) % 1);
          trail(flowLuts[f], tq, TRAIL, 0.35, 0.62, 1.6, fk * 0.9 * sstep(0, 0.06, tq) * (1 - sstep(0.94, 1, tq)), 0.075, 0.012);
        }
      }
      /* session : paquets clairs dans les deux sens */
      for (var s = 0; s < SESS_PK; s++) {
        var ts = (time * 0.11 + s / SESS_PK) % 1;
        trail(sessLut, ts, TRAIL, 1.3, 1.6, 2.2, sessOn, 0.12, 0.008);
        var tb = 1 - ((time * 0.085 + s / SESS_PK + 0.13) % 1);
        trail(sessLut, tb, TRAIL, 0.4, 0.75, 2.0, sessOn * 0.8, 0.09, -0.008);
      }
      /* refus : le paquet rouge, l'onde sur l'écouteur, les étincelles */
      var rejOn = band(ci, 4.4, 6.2, 0.4);
      rejMat.uniforms.uTime.value = time; rejMat.uniforms.uOn.value = rejOn;
      rejTube.visible = rejOn > 0.003;
      var rp = (time % 2.6) / 2.6;
      var mv = clamp(rp / 0.62, 0, 1);
      trail(rejLut, mv * mv * (3 - 2 * mv) * 0.2 + mv * 0.8, TRAIL, 2.6, 0.5, 0.35, rejOn * (rp < 0.62 ? 1 : 0), 0.16, 0.012);
      var age = clamp((rp - 0.62) / 0.38, 0, 1);
      rippleMat.uniforms.uAge.value = age; rippleMat.uniforms.uOn.value = rejOn * (rp >= 0.62 ? 1 : 0);
      ripple.visible = rejOn > 0.003;
      var sparkT = (rp - 0.62) * 2.6;
      for (var sp = 0; sp < SPARKS; sp++) {
        if (rp < 0.62 || rejOn < 0.003) { put(0, -50, 0, 0, 0, 0, 0, 0); continue; }
        var th = hash(sp * 1.7) * Math.PI * 2, ph2 = (hash(sp * 2.3) - 0.5) * 2.2, sv = 0.8 + hash(sp * 4.1) * 1.6;
        var vx = -Math.abs(Math.cos(ph2)) * sv * 0.9, vy = Math.sin(th) * sv * 0.7 + 0.4, vz = Math.cos(th) * sv * 0.7;
        put(impact.x + vx * sparkT, impact.y + vy * sparkT - 2.2 * sparkT * sparkT, impact.z + vz * sparkT, 2.6, 0.7 + hash(sp) * 0.6, 0.3, rejOn * (1 - age) * (1 - age), 0.045);
      }
      var hit = rejOn > 0.003 && rp >= 0.62 && rp < 0.8;
      doors.console.veil.uniforms.uColor.value.setHex(hit ? 0xff4a3a : 0x2f7dff);
      doors.console.rim.color.setHex(hit ? 0xff4a3a : 0x5aa0ff).multiplyScalar(2.2);
      doors.console.veil.uniforms.uIntake.value = sessOn * 0.6;
      /* tentatives vers l'organisation voisine, arrêtées par la cloison */
      var tryOn = band(ci, 8.6, 10.6, 0.4);
      for (var t = 0; t < tries.length; t++) {
        var T = tries[t];
        var tp = ((time * 0.45 + T.off) % 1), m2 = clamp(tp / 0.6, 0, 1);
        T.bm.visible = tryOn > 0.003;
        for (var j = 0; j < TRAIL; j++) {
          var mj = clamp(m2 - j * 0.03, 0, 1), kk = 1 - j / TRAIL;
          put(lerp(T.from.x, T.to.x, mj * mj), T.from.y, T.from.z, 2.4, 0.45, 0.32, tryOn * (tp < 0.6 ? 1 : 0) * kk * kk * (mj > 0 ? 1 : 0), 0.09 * (0.5 + 0.5 * kk));
        }
        var bq = clamp((tp - 0.6) / 0.4, 0, 1);
        T.bm.scale.setScalar(1 + bq * 3);
        T.bm.material.opacity = tryOn * (tp >= 0.6 ? 1 - bq : 0);
        for (var e = 0; e < TRY_SP; e++) {
          var a2 = hash(t * 11 + e) * Math.PI * 2, sv2 = 0.5 + hash(t * 5 + e * 3) * 0.8, st = bq * 0.5;
          put(T.to.x - Math.abs(Math.cos(a2)) * sv2 * st - 0.02, T.to.y + Math.sin(a2) * sv2 * st - 1.6 * st * st, T.to.z + Math.cos(a2 * 1.3) * sv2 * st, 2.4, 0.6, 0.3, tryOn * (tp >= 0.6 ? (1 - bq) : 0), 0.035);
        }
      }
      /* orbite du relais */
      for (var o = 0; o < 40; o++) {
        var ang = time * (0.5 + hash(o) * 0.6) + o * 0.157, rr = 1.15 + hash(o * 9) * 0.5, yy = (hash(o * 4) - 0.5) * 0.7;
        put(RELAY.x + Math.cos(ang) * rr, RELAY.y + yy + Math.sin(time * 0.7 + o) * 0.08, RELAY.z + Math.sin(ang) * rr, 0.5, 0.8, 1.8, (ci > 2.4 ? 0.55 : 0) * (0.4 + 0.6 * sessOn), 0.045);
      }
      while (pi < nPts) put(0, -50, 0, 0, 0, 0, 0, 0);
      pGeo.attributes.position.needsUpdate = true; pGeo.attributes.aColor.needsUpdate = true; pGeo.attributes.aSize.needsUpdate = true;
      if (dust) { dust.material.uniforms.uTime.value = time; dust.material.uniforms.uOn.value = sstep(2.3, 3.2, ci); }

      updateLeds(time, band(ci, 11.5, 13.2, 0.5));
      if (ci > 2.5 && ci < 8.2) updateRackLeds(time);

      if (hi.idx >= 0) {
        var ha = (performance.now() - hi.t0) / 1000;
        var p = POSTES[hi.idx];
        hiRing.visible = ha < 2.2;
        hiRing.position.set(p.x, ISLAND_TOP + 0.02, p.z + 0.25);
        hiRing.scale.setScalar(1 + ha * 0.6);
        hiRing.material.opacity = Math.max(0, 1 - ha / 2.2);
      } else hiRing.visible = false;

      /* post-traitement piloté par la caméra */
      FU.uTime.value = time;
      FU.uDof.value = Q.dof ? c.dof : 0;
      FU.uFocus.value.set(0.5 + c.sx, 0.5 - c.sy);
      FU.uBand.value = c.band;
      FU.uWarp.value = still ? 0 : Math.max(band(ci, 1.45, 2.45, 0.35), band(ci, 7.3, 7.6, 0.2) * 0.5);
      FU.uGrade.value = sstep(1.3, 2.4, ci);
      /* pas de halo sur les reflets du symbole pendant l'ouverture */
      bloom.strength = 0.55 * (0.1 + 0.9 * sstep(1.2, 2.2, ci));

      if (now) { stepReveal(now); stepLive(now, ci); }
      updateLabels(ci);
      if (opts.onFrame) opts.onFrame(ci);
      if (reflRT && Q.refl && ci > 2.3 && ci < 13.8) renderReflection();
      else if (reflOverlay) reflOverlay.visible = false;
      composer.render();
    }

    /* ---------- Entrées ---------- */
    function onPointer(e) {
      if (portrait) return;
      par.tx = (e.clientX / window.innerWidth - 0.5) * 2;
      par.ty = (e.clientY / window.innerHeight - 0.5) * 2;
    }
    window.addEventListener('pointermove', onPointer, { passive: true });
    var lastW = 0;
    window.addEventListener('resize', function () {
      // sur mobile, la barre d'adresse change la hauteur : on ne recalcule que si la largeur change
      if (window.innerWidth === lastW && window.matchMedia('(pointer: coarse)').matches) { measure(); return; }
      lastW = window.innerWidth; resize(); measure();
    });
    if ('ResizeObserver' in window) new ResizeObserver(function () { measure(); }).observe(document.body);

    resize(); measure();
    renderer.shadowMap.needsUpdate = true;

    /* Précompilation : tous les shaders sont compilés au chargement, avec chaque effet visible, pour
       qu'aucun n'arrête l'animation la première fois qu'il apparaît au défilement. */
    (function precompile() {
      var shown = [];
      scene.traverse(function (o) { if (!o.visible) { shown.push(o); o.visible = true; } });
      cameraAt(4); placeCamera(cur, 0);
      renderer.compile(scene, camera);
      if (reflRT) { var f = scene.fog; scene.fog = null; renderer.compile(scene, camera); scene.fog = f; }
      /* un rendu complet hors écran alloue aussi les cibles (reflets, halo) et envoie les textures */
      if (reflRT) renderReflection();
      composer.render();
      shown.forEach(function (o) { o.visible = false; });
    })();

    var api = {
      setFunction: setFunction,
      pulsePoste: function (name) {
        var i = POSTES.findIndex(function (p) { return p.n === name; });
        if (i >= 0) { hi.idx = i; hi.t0 = performance.now(); }
      },
      setActive: function (on) {
        if (on && !running) { running = true; last = 0; requestAnimationFrame(frame); }
        if (!on) running = false;
      },
      renderStill: function (index, fn, pulse) {
        if (fn) setFunction(fn, true);
        if (pulse) api.pulsePoste(pulse);
        ci = index;
        render(3.2, 0);
        renderer.shadowMap.needsUpdate = true;
        render(3.2, 0);
      },
      remeasure: measure,
      tick: tick,
      bloom: bloom, composer: composer, scene: scene, camera: camera,
      perf: perf, quality: Q, tier: TIER,
      renderer: renderer
    };
    if (!still) { lastW = window.innerWidth; api.setActive(true); }
    return api;
  }

  window.LucarneScene = { start: start, KEYS: KEYS, TIERS: TIERS };
})();
