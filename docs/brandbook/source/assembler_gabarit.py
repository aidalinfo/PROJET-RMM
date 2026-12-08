"""Assemble template.html du brandbook RMM à partir du squelette du skill.

Usage : python3 -I assembler_gabarit.py <template-squelette.html>
Lit pages.html (même dossier), écrit template.html (même dossier).
"""
import pathlib, re, sys

HERE = pathlib.Path(__file__).resolve().parent
skel = pathlib.Path(sys.argv[1]).read_text(encoding='utf-8')
pages = (HERE / 'pages.html').read_text(encoding='utf-8')

head = skel[:skel.index('</style>\n</head>')]
script = skel[skel.index('<script>\n(function(){'):]

# --- En-tête : titre, police, couleurs de marque -----------------------------------------------
head = head.replace('<title>Brandbook [Produit]</title>', '<title>Brandbook RMM</title>')
head = head.replace('[Produit]', 'la console RMM')
head = head.replace('<meta name="theme-color" content="#047857">', '<meta name="theme-color" content="#156cdd">')
head = re.sub(r'@font-face\{font-family:"Afacad".*?\}\n', '%%FONT_FACES%%\n', head, count=1)
root = re.search(r':root\{.*?\n\}', head, re.S).group(0)
head = head.replace(root, """:root{
  --ink:#171b20; --ink-2:#3a3f46; --muted:#575b62; --line:#e1e3e6; --line-2:#d3d6db; --soft:#f5f7f9; --paper:#FFFFFF;
  --emerald:#156cdd; --emerald-700:#156cdd; --emerald-50:#e2f0ff; --mint:#156cdd; --green:#156cdd; --slate:#13161c; --night:#13161c;
  --p-menthe:#dcf7e1; --p-ciel:#e2f0ff; --p-miel:#ffecc9; --p-peche:#ffe7e4; --terracotta:#c2272d; --peche:#c2272d;
  --ok:#1d7d3e; --ko:#c2272d;
  --font:"Geist",ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif;
  --mono:"Geist Mono",ui-monospace,SFMono-Regular,Menlo,monospace;
  --nav:15.5rem; --top:3.5rem;
}""")
for a, b in [('#047857', '#156cdd'), ('#065f46', '#0f5bbd'), ('#ecfdf5', '#e2f0ff'), ('#d1fae5', '#e2f0ff'),
             ('#064e3b', '#14532d'), ('#6FE692', '#156cdd'), ('#239C77', '#156cdd'), ('#1E2939', '#13161c')]:
    head = head.replace(a, b)

EXTRA = r"""
/* ===================== RMM ===================== */
.reg li{display:block;position:relative;padding-left:1.9rem}.reg li>.mark{position:absolute;left:0;top:.05rem}
h1.pt,h2.st,h3.ss,.next a span{text-transform:none;font-weight:600;letter-spacing:-.035em}
h1.pt{font-size:clamp(2.4rem,5.4vw,4.6rem);line-height:1}
h2.st{font-size:clamp(1.8rem,3.2vw,2.6rem)}
.splash .tag{text-transform:none;font-weight:600;letter-spacing:-.02em}
.lockup{display:flex;align-items:center;gap:clamp(1rem,3vw,2.2rem)}
.lockup svg{width:clamp(5rem,14vw,10rem);height:auto}
.lockup span{font-size:clamp(3.4rem,11vw,8rem);font-weight:600;letter-spacing:-.04em;line-height:.9}
.lockup small{display:block;font-size:clamp(.7rem,1.2vw,.9rem);font-weight:500;letter-spacing:.02em;color:var(--muted);margin-top:.6rem}
.lockup.sm svg{width:4.2rem}.lockup.sm span{font-size:1.9rem;letter-spacing:-.03em}
.top .brand{gap:.5rem;min-height:2.25rem}.top .right a{display:inline-flex;align-items:center;min-height:2.25rem}.top .brand .bn{font-weight:700;letter-spacing:-.02em;font-size:1.1rem}
.wf .rail{background:#13161c;width:2.4rem}.wf .pb{background:#156cdd}.wf .tb s.on{border-bottom-color:#156cdd}.wf .col i.on{background:#e2f0ff;outline-color:#156cdd}
/* Aperçus de la console (jetons graphite, thème clair ; .dk pour le sombre) */
.rx{--bg:#f5f7f9;--surface:#fff;--surface-2:#eff1f4;--border:#e1e3e6;--text:#171b20;--text-2:#575b62;--text-3:#7d8086;--accent:#156cdd;--accent-soft:#e2f0ff;--side-bg:#13161c;--side-text:#f0f2f4;--side-text-2:#9a9fa6;--side-active:#252930;--ok:#1d7d3e;--ok-soft:#dcf7e1;--warn:#975800;--warn-soft:#ffecc9;--err:#c2272d;--err-soft:#ffe7e4;
  font-family:var(--font);font-size:14px;line-height:1.5;color:var(--text);text-align:left}
.rx.dk{--bg:#0c0e12;--surface:#14161a;--surface-2:#1c1f24;--border:#272a2f;--text:#eceff2;--text-2:#a4a8ae;--text-3:#777a80;--accent:#609efa;--accent-soft:#1a2e4c;--ok:#61cb7c;--ok-soft:#14361d}
.rx p{margin:0}
.rx .ic{width:18px;height:18px;vertical-align:-4px}
.rx .btn{display:inline-flex;align-items:center;gap:8px;height:38px;padding:0 16px;border-radius:8px;font-weight:500;border:1px solid var(--border);background:var(--surface);color:var(--text);font-size:14px;white-space:nowrap}
.rx .btn.p{border-color:transparent;background:var(--accent);color:#fff}
.rx .btn.d{border-color:transparent;background:var(--err);color:#fff}
.rx .btn.g{border-color:transparent;background:transparent;color:var(--text-2)}
.rx .btn.lg{height:44px;font-weight:600}
.rx .lab{font-weight:500;font-size:13px;margin-bottom:6px;display:block}
.rx .in{height:40px;padding:0 12px;border-radius:8px;border:1px solid var(--border);background:var(--surface);display:flex;align-items:center;color:var(--text-2);width:100%;font-size:14px}
.rx .in.f{border-color:var(--accent);box-shadow:0 0 0 3px var(--accent-soft);color:var(--text)}
.rx .pill{display:inline-flex;align-items:center;gap:6px;height:24px;padding:0 10px;border:0;border-radius:999px;font-size:12px;font-weight:500;white-space:nowrap}
.rx .pill i{width:6px;height:6px;border-radius:50%;background:currentColor;display:inline-block}
.rx.card,.rx .card{background:var(--surface);border:1px solid var(--border);border-radius:12px;box-shadow:0 1px 2px rgba(0,0,0,.04),0 4px 16px rgba(0,0,0,.04)}
.rx .h1{font-size:28px;font-weight:600;letter-spacing:-.025em;line-height:1.1}
.rx .h2{font-size:16px;font-weight:600;letter-spacing:-.025em}
.rx .mono{font-family:var(--mono);font-size:12px}
.rx .seg{display:inline-flex;gap:2px;padding:3px;border-radius:11px;background:var(--surface-2)}
.rx .seg>span{padding:4px 12px;border-radius:8px;font-size:13px;font-weight:500;color:var(--text-2);display:flex;gap:6px;align-items:center;white-space:nowrap}
.rx .seg>span.on{background:var(--surface);color:var(--text);box-shadow:0 1px 2px rgba(0,0,0,.08)}
.rx .tabs{display:flex;gap:22px;border-bottom:1px solid var(--border);overflow:hidden}
.rx .tabs span{padding:10px 0;font-weight:500;color:var(--text-2);display:flex;gap:8px;align-items:center;white-space:nowrap}
.rx .tabs span.on{color:var(--text);box-shadow:inset 0 -2px var(--accent);font-weight:600}
.rx table{width:100%;border-collapse:collapse}
.rx th{font-size:12px;font-weight:500;color:var(--text-2);text-align:left;padding:10px 20px;border-bottom:1px solid var(--border)}
.rx td{padding:14px 20px;border-bottom:1px solid var(--border);font-size:13px;vertical-align:middle;white-space:nowrap}
.rx tr:last-child td{border-bottom:0}.rx tr.hv td{background:var(--surface-2)}
.rx.shell{display:flex;min-height:22rem;border:1px solid var(--border);border-radius:12px;overflow:hidden;background:var(--bg)}
.rx .side{width:13rem;flex:none;background:var(--side-bg);color:var(--side-text);padding:16px 12px;display:flex;flex-direction:column;gap:2px;font-size:13px}
.rx .side a{display:flex;align-items:center;gap:10px;padding:7px 10px;border-radius:8px;color:var(--side-text-2);text-decoration:none}
.rx .side a.on{background:var(--side-active);color:#fff;font-weight:600}
.rx .side .n{margin-left:auto;font-family:var(--mono);font-size:11px}
.rx .main{flex:1;min-width:0;display:flex;flex-direction:column}
.rx .hdr{height:48px;border-bottom:1px solid var(--border);display:flex;align-items:center;padding:0 20px;font-size:13px;font-weight:600}
.rx .body{padding:20px;display:flex;flex-direction:column;gap:14px}
.rx .ico{width:38px;height:38px;flex:none;border-radius:8px;background:var(--surface-2);display:grid;place-items:center;position:relative;color:var(--text-2)}
.rx .ico b{position:absolute;right:-2px;bottom:-2px;width:10px;height:10px;border-radius:50%;border:2px solid var(--surface)}
.rx .toast{display:inline-flex;align-items:center;gap:10px;background:var(--text);color:var(--bg);border-radius:10px;padding:10px 14px;font-size:13px}
.rx .note{display:flex;gap:10px;align-items:flex-start;padding:10px 12px;border-radius:8px;font-size:13px}
.rx.term{background:#0f1216;color:#e6e8eb;font-family:var(--mono);font-size:12px;border-radius:8px;padding:14px 16px;line-height:1.6;overflow-x:auto;white-space:nowrap}
@media (max-width:40rem){.rx .side{display:none}.rx .hide-s{display:none!important}.lockup{flex-direction:column;text-align:center}}
"""
head = head + EXTRA

V03 = r"""
/* ===================== v0.3 : le brandbook habillé comme la console ===================== */
:root{--bg:#f5f7f9;--surface:#fff;--surface-2:#eff1f4;--border:#e1e3e6;--border-2:#d3d6db;--text:#171b20;--text-2:#575b62;--text-3:#686c72;
  --accent:#156cdd;--accent-strong:#005ccc;--accent-soft:#e2f0ff;--side-bg:#13161c;--side-text:#f0f2f4;--side-text-2:#9a9fa6;--side-active:#252930;
  --ok-c:#1d7d3e;--ok-soft:#dcf7e1;--warn-c:#975800;--warn-soft:#ffecc9;--err-c:#c2272d;--err-soft:#ffe7e4;
  --ink:var(--text);--ink-2:var(--text);--muted:var(--text-2);--line:var(--border);--line-2:var(--border-2);--soft:var(--surface-2);--paper:var(--surface);
  --nav:248px;--top:64px;color-scheme:light}
:root[data-theme=dark]{--bg:#0c0e12;--surface:#14161a;--surface-2:#1c1f24;--border:#272a2f;--border-2:#33373d;--text:#eceff2;--text-2:#a4a8ae;--text-3:#86898f;
  --accent:#609efa;--accent-strong:#609efa;--accent-soft:#1a2e4c;--ok-c:#61cb7c;--ok-soft:#14361d;--warn-c:#f3b94c;--warn-soft:#432f07;--err-c:#fd736d;--err-soft:#512320;color-scheme:dark}
html{scroll-padding-top:5rem}
body{background:var(--bg);color:var(--text);font-size:16px;line-height:1.6}
:focus-visible{outline:2px solid var(--accent);outline-offset:2px}
.skip,.toast{background:var(--side-bg);color:#fff}
/* En-tête : 64 px, comme la console */
.top{height:var(--top);background:var(--surface);backdrop-filter:none;border-bottom:1px solid var(--border);padding:0 40px;gap:12px}
.top.scrolled{border-bottom-color:var(--border)}
.top .back{width:auto;font-weight:500;font-size:14px;color:var(--text-2);min-height:2.25rem}
.top .back:hover{color:var(--text)}
.top .right{font-weight:500;font-size:14px;gap:4px}
.top .right a{padding:0 12px;border-radius:8px;color:var(--text-2)}
.top .right a:hover{background:var(--surface-2);color:var(--text);text-decoration:none}
.theme-btn{display:inline-flex;align-items:center;gap:8px;min-height:2.25rem;padding:0 12px;border:1px solid var(--border);border-radius:8px;background:var(--surface);color:var(--text);font-size:14px;font-weight:500;cursor:pointer;white-space:nowrap}
.theme-btn:hover{background:var(--surface-2)}
.theme-btn .ic-light,:root[data-theme=dark] .theme-btn .ic-dark{display:none}
:root[data-theme=dark] .theme-btn .ic-light{display:inline}
.menu-btn{background:var(--surface);border:1px solid var(--border);border-radius:8px;color:var(--text);padding:0 12px;font-weight:500;font-size:14px;min-height:2.25rem}
/* Barre latérale graphite, comme la console */
nav.side{background:var(--side-bg);color:var(--side-text)}
.sbrand{display:flex;align-items:center;gap:10px;min-height:40px;padding:0 10px;margin-bottom:14px;color:var(--side-text);text-decoration:none;font-weight:600;font-size:16px;letter-spacing:-.02em}
.sbrand svg{width:28px;height:28px;flex:none}
.sbrand small{margin-left:auto;font-size:12px;font-weight:500;color:var(--side-text-2);letter-spacing:0}
.switch{margin-bottom:12px}
.switch>button{background:var(--side-active);border:1px solid #2c3038;color:var(--side-text);border-radius:8px;font-size:14px;font-weight:600;padding:0 10px;min-height:40px}
.switch>button .sq{background:#609efa;border-radius:2px}
.switch ul{background:#1b1e24;border:1px solid #2c3038;border-radius:8px;margin-top:4px;padding:4px}
.switch li a{color:var(--side-text);font-size:14px;min-height:36px;display:flex;align-items:center;border-radius:6px;padding:0 10px}
.switch li a:hover,.switch li a[aria-current="true"]{background:var(--side-active)}
.chap{border-bottom:0}
.chap>a{text-transform:none;font-weight:500;font-size:14px;letter-spacing:0;color:var(--side-text-2);padding:0 10px;border-radius:8px;min-height:36px;gap:10px}
.chap>a:hover{color:var(--side-text);background:rgba(255,255,255,.04)}
.chap.active>a{background:var(--side-active);color:#fff;font-weight:600}
.chap .num,.chap.active .num{background:transparent;font-family:var(--mono);font-size:11px;color:var(--side-text-2);width:1.1rem}
.chap.active .num{color:var(--side-text)}
.chap .pm{color:var(--side-text-2)}
.chap .subs{padding:4px 0 8px 38px}
.chap .subs a{color:var(--side-text-2);font-size:13px;padding:5px 0}
.chap .subs a:hover,.chap .subs a.on{color:#fff}
.chap .tagp{background:#432f07;color:#f3b94c;border-radius:999px;padding:1px 7px;font-size:11px;font-weight:600;letter-spacing:0}
@media (min-width:60.0625rem){
  nav.side{position:fixed;top:0;left:0;bottom:0;align-self:normal;width:var(--nav);max-height:none;padding:12px 12px 32px;z-index:31;overflow:auto}
  .top,.layout{margin-left:var(--nav)}
  .top .brand{display:none}
  .layout{display:block;padding:32px 40px 64px}
  main{max-width:1080px}
}
@media (max-width:60rem){
  nav.side{background:var(--side-bg);padding:12px}
  .top{padding:0 16px}
  .layout{padding:24px 16px 48px}
  .sbrand{display:none}
  .theme-btn{margin-left:auto}
  .theme-btn span{position:absolute;width:1px;height:1px;overflow:hidden;clip:rect(0 0 0 0);white-space:nowrap}
}
/* Texte : échelle de lecture (16 px, sections à 20 px), titre de page à 28 px */
.kicker{margin:0 0 6px;font-size:12px;font-weight:600;letter-spacing:.06em;text-transform:uppercase;color:var(--text-2)}
h1.pt{font-size:28px;line-height:1.15;letter-spacing:-.025em;font-weight:600;margin:0 0 12px}
.intro{font-size:16px;line-height:1.6;max-width:46rem;margin:0 0 16px}
section.s{margin-top:48px}
h2.st{font-size:20px;line-height:1.3;letter-spacing:-.02em;margin:0 0 8px}
h3.ss{font-size:16px;letter-spacing:-.01em;margin:32px 0 8px}
h4{font-size:14px;font-weight:600;margin:20px 0 6px}
p.d{font-size:16px;color:var(--text-2);max-width:46rem;margin:0 0 16px}
.list{font-size:16px;max-width:46rem}
.reg{border-top:1px solid var(--border);margin-top:24px;padding-top:12px}
.reg h4{text-transform:none;font-size:14px;letter-spacing:0}
.reg li{font-size:15px}
.next{margin-top:64px;border-top:1px solid var(--border)}
.next a small{font-size:12px;font-weight:600;color:var(--text-2)}
.next a span{font-size:16px;font-weight:600;letter-spacing:-.01em}
.dl{font-size:14px;font-weight:600;color:var(--accent);border-bottom-color:currentColor}
.copy{background:var(--surface);border-color:var(--border);color:var(--text)}
.flow .qn{background:var(--accent);border-radius:6px}
/* Étiquettes : pastilles de la console */
.src,.prop{display:inline-flex;align-items:center;height:20px;padding:0 8px;border-radius:999px;font-size:12px;font-weight:500;letter-spacing:0;text-transform:none;vertical-align:.1em;margin-left:6px;white-space:nowrap}
.src{background:var(--ok-soft);color:var(--ok-c)}
.prop{background:var(--warn-soft);color:var(--warn-c)}
.src.dec{background:var(--accent-soft);color:var(--accent-strong)}
/* Tableaux : carte encadrée, comme la console */
table.t{border-collapse:separate;border-spacing:0;background:var(--surface);border:1px solid var(--border);border-radius:12px;font-size:14px;margin-top:12px}
table.t th{font-size:12px;font-weight:500;letter-spacing:0;text-transform:none;color:var(--text-2);padding:10px 16px;border-bottom:1px solid var(--border)}
table.t td{padding:12px 16px;border-bottom:1px solid var(--border)}
table.t tr:last-child td{border-bottom:0}
table.t td:first-child{font-weight:600}
@media (max-width:40rem){
  table.t{display:block}
  table.t tr{padding:12px 16px;border-bottom:1px solid var(--border)}
  table.t tr:last-child{border-bottom:0}
  table.t td{border:0;padding:2px 0}
  table.t td[data-label]:not(:first-child)::before{font-size:12px;font-weight:500;letter-spacing:0;text-transform:none;color:var(--text-2)}
}
/* Cartes et cadres : rayon de la console */
.dlc{background:var(--surface);border:1px solid var(--border);border-radius:12px}
.dlc .pv{border-radius:8px}
.hero,.frame,.wf,.sw,.combo,.icgrid,.prop-bar{border-radius:12px}
.hero,.frame,.wf,.sw,.combo{overflow:hidden}
.icgrid{overflow:hidden;background:var(--surface)}
.pill{border:1px solid var(--border);background:var(--surface);color:var(--text);border-radius:8px;min-height:38px;padding:0 16px;font-weight:500;font-size:14px}
.pill:hover{background:var(--surface-2);color:var(--text)}
.pill.primary{background:#156cdd;border-color:transparent;color:#fff}
.pill.primary:hover{background:#0f5bbd;color:#fff}
/* Planches d'exemple : elles restent claires dans les deux thèmes (exception validée le 8 décembre 2026) */
:root[data-theme=dark] :is(.hero,.frame,.wf,.mail,.phone,.sw,.combo,.stack-pal,.prop-bar,.sig,.notif,.tile,.dlc .pv){
  --ink:#171b20;--ink-2:#3a3f46;--muted:#575b62;--line:#e1e3e6;--line-2:#d3d6db;--soft:#f5f7f9;--paper:#fff;
  --bg:#f5f7f9;--surface:#fff;--surface-2:#eff1f4;--border:#e1e3e6;--text:#171b20;--text-2:#575b62;--text-3:#686c72}
:root[data-theme=dark] :is(.hero,.frame,.wf,.mail,.phone,.sw,.combo,.stack-pal,.prop-bar,.sig,.notif,.tile,.dlc .pv):not(.dark):not(.dk){color:#171b20}
/* Aperçus de la console : ils suivent le thème, sauf la paire clair / sombre (.lt) */
:root[data-theme=dark] .rx:not(.lt){--bg:#0c0e12;--surface:#14161a;--surface-2:#1c1f24;--border:#272a2f;--text:#eceff2;--text-2:#a4a8ae;--text-3:#777a80;--accent:#609efa;--accent-soft:#1a2e4c;--ok:#61cb7c;--ok-soft:#14361d;--warn:#f3b94c;--warn-soft:#432f07;--err:#fd736d;--err-soft:#512320}
.rx.dk{--warn:#f3b94c;--warn-soft:#432f07;--err:#fd736d;--err-soft:#512320}
.rx{--accent-ink:#fff}.rx.dk,:root[data-theme=dark] .rx:not(.lt){--accent-ink:#080d16}
.rx .btn.p{color:var(--accent-ink)}
/* Au doigt : 44 px (règle du brandbook v1.3 de Pulse Chat, reprise ici) */
@media (max-width:60rem),(pointer:coarse){
  .menu-btn,.theme-btn,.top .back,.top .right a{min-height:2.75rem}
  .theme-btn{min-width:2.75rem;justify-content:center}
  .chap>a,.switch li a,.switch>button{min-height:2.75rem}
  .chap .subs a{padding:.6rem 0}
}
/* Un cadre qui montre un aperçu de la console n'est pas une planche : il suit le thème */
:root[data-theme=dark] .frame:has(.rx){--ink:#eceff2;--muted:#a4a8ae;--line:#272a2f;--line-2:#33373d;--soft:#1c1f24;--paper:#14161a;
  --bg:#0c0e12;--surface:#14161a;--surface-2:#1c1f24;--border:#272a2f;--text:#eceff2;--text-2:#a4a8ae;--text-3:#86898f;background:var(--surface);border-color:var(--border);color:var(--text)}
:root[data-theme=dark] .frame.soft:has(.rx){background:var(--bg)}
"""
head = head + V03

# --- Script : données RMM ----------------------------------------------------------------------
parts = """const PARTS=[
 {id:'socle',name:'Socle de marque',ch:[
  {id:'plateforme',t:'Plateforme de marque',s:[['mission','Mission et promesse'],['architecture','Architecture de marque']]},
  {id:'concept',t:'Concept créatif',s:[['motifs','Trois motifs'],['recit','Le récit']],p:1},
  {id:'identite-verbale',t:'Identité verbale',s:[['ton','Ton de voix'],['microcopie','Microcopie'],['glossaire','Glossaire'],['incoherences','Incohérences']]},
  {id:'logotype',t:'Symbole et logotype',s:[['wordmark','Logotype'],['symbole','Symbole'],['interdits','Interdits']]},
  {id:'typographie',t:'Typographie',s:[['familles','Familles'],['echelle','Échelle'],['supports','Hors de la console']]},
  {id:'iconographie',t:'Iconographie',s:[['systeme','Système'],['bibliotheque','Bibliothèque']]},
  {id:'couleurs',t:'Couleurs',s:[['palette','Palette'],['combinaisons','Combinaisons'],['textes','Couleurs des textes'],['etats','États']]},
  {id:'visuels',t:'Direction visuelle',s:[['regles','Captures et compositions']],p:1},
  {id:'display',t:'Écran de connexion',s:[['carte','Le panneau'],['fonds','Fonds']]}]},
 {id:'interface',name:'Interface de la console',ch:[
  {id:'principes',t:'Principes',s:[['six','Six principes'],['decisions','Décisions validées']]},
  {id:'jetons',t:'Jetons',s:[['espacements','Mesures'],['formes','Rayons et ombres'],['largeurs','Largeurs'],['sombre','Mode sombre']]},
  {id:'composants',t:'Composants',s:[['boutons','Boutons'],['champs','Champs'],['cartes','Cartes'],['navigation','Navigation interne'],['etats','Pastilles']]},
  {id:'gabarits',t:'Gabarits de page',s:[['anatomie','Anatomie'],['six','Les six gabarits'],['decoupage','Quand découper']]},
  {id:'navigation',t:'Navigation et structure',s:[['barre','Barre latérale'],['entete','En-tête'],['mobile','Petits écrans'],['recherche','Recherche']]},
  {id:'session',t:'Prise en main et terminal',s:[['bureau','Bureau à distance'],['terminal','Terminal']]},
  {id:'tableaux',t:'Tableaux et listes',s:[['anatomie','Anatomie'],['regles','Règles']]},
  {id:'retours',t:'Retours système',s:[['choisir','Choisir le bon retour'],['bannieres','Exemples'],['etats','Chargement et vide']]},
  {id:'donnees',t:'Données et statuts',s:[['etats','États d’un appareil'],['executions','Exécutions'],['formats','Dates et nombres']]},
  {id:'ecrans',t:'Écrans types',s:[['appareils','Appareils'],['fiche','Fiche d’appareil'],['connexion','Connexion']]},
  {id:'mouvement',t:'Mouvement',s:[['durees','Durées et courbes']],p:1},
  {id:'accessibilite',t:'Accessibilité',s:[['regles','Règles']]},
  {id:'regles',t:'Règles d’ajout',s:[['checklist','Avant de livrer'],['interdits','Interdits']]}]},
 {id:'applications',name:'Applications & assets',ch:[
  {id:'icone',t:'Icône d’app et favicon',s:[['formats','Formats']]},
  {id:'emails',t:'Courriels',s:[['structure','Structure']]},
  {id:'poste',t:'Côté appareil',s:[['regles','Points de contact']]},
  {id:'documents',t:'Aide et documentation',s:[['regles','L’essentiel']]}]}
];"""
script = re.sub(r'const PARTS=\[.*?\n\];', lambda m: parts, script, count=1, flags=re.S)
script = script.replace("document.title='Brandbook [Produit]'", "document.title='Brandbook RMM'")
script = script.replace("' – Brandbook [Produit]'", "' – Brandbook RMM'")

data = r"""const PAL={
 palMain:[{name:'Bleu',hex:'#156CDD',tok:'--accent',use:'Action principale, lien, sélection, symbole.'},{name:'Bleu doux',hex:'#E2F0FF',tok:'--accent-soft',use:'Anneau de focus, avatar, pastille de rôle.'},{name:'Graphite',hex:'#13161C',tok:'--side-bg',use:'Barre latérale, panneau de connexion.'},{name:'Blanc',hex:'#FFFFFF',tok:'--surface · --accent-ink',use:'Cartes, champs, texte sur bleu.'}],
 palNeutral:[{name:'Texte',hex:'#171B20',tok:'--text',use:'Titres, valeurs.'},{name:'Texte 2',hex:'#575B62',tok:'--text-2',use:'Sous-titres, clés, en-têtes de tableau.'},{name:'Texte 3',hex:'#7D8086',tok:'--text-3',use:'Indications. Sous AA : à foncer.'},{name:'Bord',hex:'#E1E3E6',tok:'--border',use:'Bords, séparateurs.'},{name:'Surface 2',hex:'#EFF1F4',tok:'--surface-2',use:'Survol, segments, jauges.'},{name:'Fond',hex:'#F5F7F9',tok:'--bg',use:'Fond de page.'},{name:'Terminal',hex:'#0F1216',tok:'--term-bg',use:'Terminal, bureau à distance.'},{name:'Latéral actif',hex:'#252930',tok:'--side-active',use:'Entrée active de la barre.'}],
 palStates:[{name:'Succès · en ligne',hex:'#1D7D3E',tok:'--ok · fond #DCF7E1'},{name:'Attention',hex:'#975800',tok:'--warn · fond #FFECC9'},{name:'Erreur · danger',hex:'#C2272D',tok:'--err · fond #FFE7E4'}]
};
Object.entries(PAL).forEach(([id,list])=>{const el=document.getElementById(id);if(el)el.innerHTML=list.map(sw).join('')});
const COMBOS=[['#FFFFFF','#156CDD','Blanc sur bleu'],['#171B20','#F5F7F9','Texte sur fond'],['#575B62','#F5F7F9','Texte 2 sur fond'],['#7D8086','#F5F7F9','Texte 3 sur fond'],['#7D8086','#EFF1F4','Texte 3 sur surface 2'],['#686C72','#EFF1F4','Texte 3 proposé'],['#156CDD','#FFFFFF','Bleu sur blanc'],['#156CDD','#E2F0FF','Bleu sur bleu doux'],['#005CCC','#E2F0FF','Bleu fort proposé'],['#9A9FA6','#13161C','Latéral 2 sur graphite'],['#1D7D3E','#DCF7E1','Succès sur fond'],['#C2272D','#FFE7E4','Erreur sur fond']];
(document.querySelector('#combos')||{}).innerHTML=COMBOS.map(([f,b,l])=>{const r=ratio(f,b),a=aa(r);return `<div class="combo"><div class="c" style="background:${b};color:${f}"><b>Aa</b><span style="font-size:.85rem">${l}</span></div><div class="m"><span class="mono">${fr(r)}:1</span><span class="badge-aa ${a[1]}">${a[0]}</span></div></div>`}).join('');
const ROLES=[['--text','#171B20','#ECEFF2','Titres, valeurs'],['--text-2','#575B62','#A4A8AE','Sous-titres, clés, aide'],['--text-3','#7D8086','#86898F','Indications, placeholders'],['--accent','#156CDD','#609EFA','Liens, élément actif'],['--ok','#1D7D3E','#61CB7C','En ligne, réussi'],['--warn','#975800','#F3B94C','Attention'],['--err','#C2272D','#FD736D','Erreur']];
(document.querySelector('#textRoles tbody')||{}).innerHTML=ROLES.map(([k,h,d,u])=>{const r=ratio(h,'#F5F7F9'),q=ratio(d,'#0C0E12'),a=aa(Math.min(r,q));return `<tr><td><code>${k}</code></td><td><span style="display:inline-block;width:.8rem;height:.8rem;background:${h};vertical-align:-.1em;margin-right:.35rem"></span>${h}</td><td><span style="display:inline-block;width:.8rem;height:.8rem;background:${d};vertical-align:-.1em;margin-right:.35rem;outline:1px solid #ccc"></span>${d}</td><td><span class="badge-aa ${a[1]}">${fr(r)} · ${fr(q)}</span></td><td style="font-weight:400">${u}</td></tr>`}).join('');

/* ---------- Gabarits ---------- */
const TPL=[
 ['Liste','1 360 px',false,`<div class="h"><div><i></i><u></u></div><span class="pb">+ Ajouter</span></div><div class="fl"></div><div class="r"></div><div class="r"></div><div class="r"></div><div class="r"></div><div class="r"></div>`,'Appareils, Scripts, Paquets, Utilisateurs. Segments à compteur, recherche, pagination à 25.'],
 ['Fiche','1 360 px',false,`<div style="color:#575b62">Appareils › Siège › LYO-PC-001</div><div class="h"><div><i></i><u></u></div><span class="pb">Prendre la main</span></div><div class="tb"><s class="on">Général</s><s>Bureau</s><s>Terminal</s></div><div style="display:grid;grid-template-columns:2fr 1fr;gap:.3rem"><div class="bx"><b>Système</b><i></i><i></i></div><div class="bx"><b>Agent</b><i></i></div></div>`,'Fiche d’appareil, d’exécution, de déploiement. Onglets pour les vues, cartes en grille 2 + 1.'],
 ['Formulaire','760 px · proposition',false,`<div style="color:#575b62">← Déploiements</div><div class="h"><div><i></i><u></u></div></div><div class="bx"><b>1 · Paquet</b><i></i><i></i></div><div class="bx"><b>2 · Cibles</b><i></i></div><div style="display:flex;justify-content:flex-end;gap:.2rem;border-top:1px solid #e1e3e6;padding-top:.3rem"><span class="sb">Annuler</span><span class="pb">Lancer</span></div>`,'Nouveau déploiement, nouvelle campagne, tâche planifiée. Actions en bas.'],
 ['Réglages','sous-navigation + 760 px',true,`<div class="h"><div><i></i><u></u></div></div><div class="bx"><b>Profil</b><i></i></div><div class="bx"><b>Préférences</b><i></i><i></i></div><div class="bx" style="border-color:#c2272d"><b style="color:#c2272d">Supprimer l’organisation</b><i></i></div>`,'SettingsShell : Mon compte, Organisation. Zone de danger en dernier.'],
 ['Authentification','2 colonnes ≥ 420 px',false,'auth','Connexion, deux étapes, mot de passe, invitation. Formulaire de 380 px.'],
 ['Aide','200 + contenu + 180 px',true,`<div class="h"><div><i></i><u></u></div></div><div class="bx"><b>Ajouter un appareil</b><i></i><i></i><i></i></div><div class="bx"><i></i><i></i></div>`,'Sommaire à gauche, plan à droite sur grand écran.']
];
(document.querySelector('#tplGrid')||{}).innerHTML=TPL.map(([n,w,side,body,rule])=>{
 const vis=body==='auth'?`<div class="wf" style="padding:0"><div style="flex:1;padding:1rem;display:flex;flex-direction:column;justify-content:center;gap:.35rem"><div class="h"><div><i></i><u></u></div></div><div class="fl"></div><div class="fl"></div><span class="pb" style="text-align:center">Continuer</span></div><div style="flex:1;background:#13161c;color:#f0f2f4;padding:1rem;display:flex;align-items:flex-end;font-weight:700;font-size:.62rem">Tous vos postes et serveurs, à distance.</div></div>`
 :`<div class="wf"><div class="rail"></div>${side?'<div class="col"><i></i><i class="on"></i><i></i><i></i></div>':''}<div class="cv"><div class="ct" data-w="${w}" style="max-width:${n==='Formulaire'?'62%':'96%'}">${body}</div></div></div>`;
 return `<div>${vis}<h4>${n} <span class="chip">${w}</span></h4><p class="d">${rule}</p></div>`}).join('');
"""
script = re.sub(r'const PAL=\{.*?/\* ---------- Mouvement', lambda m: data + '\n/* ---------- Mouvement', script, count=1, flags=re.S)
script = script.replace("ASSETS.files['tokens.css'].text", "ASSETS.files['rmm-tokens.css'].text")
script = script.replace(".replace('PROPOSITION','')", ".replace(/proposition/i,'')")

THEME_HEAD = "<script>try{var t=localStorage.getItem('rmm-bb-theme')||(matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light');document.documentElement.dataset.theme=t}catch(e){}</script>"
THEME_JS = "<script>\n(function(){var b=document.getElementById('themeBtn');if(!b)return;var r=document.documentElement,m=document.querySelector('meta[name=theme-color]');\nfunction set(t,save){r.dataset.theme=t;b.setAttribute('aria-pressed',t==='dark');b.querySelector('span').textContent=t==='dark'?'Thème clair':'Thème sombre';if(m)m.content=t==='dark'?'#0c0e12':'#156cdd';if(save)try{localStorage.setItem('rmm-bb-theme',t)}catch(e){}}\nset(r.dataset.theme==='dark'?'dark':'light');b.addEventListener('click',function(){set(r.dataset.theme==='dark'?'light':'dark',true)})})();\n</script>"
out = head + '\n</style>\n' + THEME_HEAD + '\n</head>\n' + pages + '\n<script type="application/json" id="assets">%%ASSETS_JSON%%</script>\n' + script.replace('</body>', THEME_JS + '\n</body>', 1)
left = [x for x in ('[Produit]', 'Afacad', '#047857') if x in out]
if left:
    sys.exit(f'Restes du squelette : {left}')
(HERE / 'template.html').write_text(out, encoding='utf-8')
print(HERE / 'template.html', len(out), 'caractères')
