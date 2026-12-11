"""Assemble template.html du brandbook PALMI v0.2 à partir du squelette du skill.

Usage : python3 -I assembler_palmi.py <template-squelette.html>
Lit pages.html et assembler_gabarit.py (styles « console » du brandbook RMM, recolorés), écrit template.html.
"""
import base64, json, pathlib, re, sys
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
skel = pathlib.Path(sys.argv[1]).read_text(encoding='utf-8')
pages = (HERE / 'pages.html').read_text(encoding='utf-8')
rmm = (HERE / 'assembler_gabarit.py').read_text(encoding='utf-8')
EXTRA = re.search(r'EXTRA = r"""(.*?)"""', rmm, re.S).group(1)
V03 = re.search(r'V03 = r"""(.*?)"""', rmm, re.S).group(1)
TPL_RMM = re.search(r'(/\* ---------- Gabarits ---------- \*/.*?)"""', rmm, re.S).group(1)

# Graphite (console actuelle) -> PALMI v0.2 (palmi.css)
CMAP = {
    '#f5f7f9': '#f8f7fd', '#eff1f4': '#f0eff8', '#e1e3e6': '#e2e0f0', '#e1e4ea': '#e2e0f0', '#d3d6db': '#ccc9dd',
    '#171b20': '#2b0e34', '#3a3f46': '#43375a', '#575b62': '#574e68', '#686c72': '#685f78', '#7d8086': '#685f78',
    '#156cdd': '#3b4fe0', '#005ccc': '#2f3fc0', '#0f5bbd': '#2f3fc0', '#e2f0ff': '#e4e6fc', '#13161c': '#2b0e34',
    '#f0f2f4': '#ecebff', '#9a9fa6': '#bdb3cc', '#252930': '#45265a', '#1d7d3e': '#1e7547', '#dcf7e1': '#e2f0e6',
    '#975800': '#8f5300', '#ffecc9': '#faedd5', '#c2272d': '#b0331d', '#ffe7e4': '#fbe5df', '#0c0e12': '#1a0820',
    '#14161a': '#241030', '#1c1f24': '#2e1a3b', '#272a2f': '#3d2a4b', '#33373d': '#4f3c5e', '#eceff2': '#f1eff8',
    '#a4a8ae': '#c3bcd2', '#83868c': '#a59db6', '#777a80': '#a59db6', '#609efa': '#8c97ff', '#1a2e4c': '#2a2560',
    '#61cb7c': '#6bd39a', '#14361d': '#173a2c', '#f3b94c': '#f2bc5a', '#432f07': '#3a2e14', '#fd736d': '#ff8f7a',
    '#512320': '#43211c', '#2c3038': '#4a2a5e', '#1b1e24': '#22092b', '#0f1216': '#1a0820', '#e6e8eb': '#ecebff',
}


def recolor(s):
    return re.sub(r'#[0-9a-fA-F]{6}\b', lambda m: CMAP.get(m.group(0).lower(), m.group(0)), s)


# --- En-tête ---------------------------------------------------------------------------------
head = skel[:skel.index('</style>\n</head>')]
script = skel[skel.index('<script>\n(function(){'):]
head = head.replace('<title>Brandbook [Produit]</title>', '<title>Brandbook PALMI</title>')
head = head.replace('[Produit]', 'PALMI')
head = head.replace('<meta name="theme-color" content="#047857">', '<meta name="theme-color" content="#2b0e34">')
head = re.sub(r'@font-face\{font-family:"Afacad".*?\}\n', '%%FONT_FACES%%\n', head, count=1)
root = re.search(r':root\{.*?\n\}', head, re.S).group(0)
head = head.replace(root, """:root{
  --ink:#2b0e34; --ink-2:#43375a; --muted:#574e68; --line:#e2e0f0; --line-2:#ccc9dd; --soft:#f8f7fd; --paper:#FFFFFF;
  --emerald:#3b4fe0; --emerald-700:#3b4fe0; --emerald-50:#e4e6fc; --mint:#8c97ff; --green:#3b4fe0; --slate:#2b0e34; --night:#2b0e34;
  --p-menthe:#e2f0e6; --p-ciel:#e4e6fc; --p-miel:#faedd5; --p-peche:#fbe5df; --terracotta:#b0331d; --peche:#b0331d;
  --ok:#1e7547; --ko:#b0331d;
  --font:"Geist",ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif;
  --mono:"Geist Mono",ui-monospace,SFMono-Regular,Menlo,monospace;
  --nav:15.5rem; --top:3.5rem;
}""")
for a, b in [('#047857', '#3b4fe0'), ('#065f46', '#2f3fc0'), ('#ecfdf5', '#e4e6fc'), ('#d1fae5', '#e4e6fc'),
             ('#064e3b', '#2b0e34'), ('#6FE692', '#8c97ff'), ('#239C77', '#3b4fe0'), ('#1E2939', '#2b0e34')]:
    head = head.replace(a, b)
head = head + recolor(EXTRA) + recolor(V03).replace('le 8 décembre 2026', 'pour PALMI')

PALMI_CSS = r"""
/* ===================== PALMI v0.2 ===================== */
:root{--side-bg:#2b0e34;--side-text:#ecebff;--side-text-2:#bdb3cc;--side-active:#45265a;--side-mark:#8c97ff;--term-bg:#1a0820}
:root[data-theme=dark]{--side-bg:#13061a;--side-active:#2c1d45;--side-text-2:#a59db6;--term-bg:#0e0413}
.chap.active>a{box-shadow:inset 3px 0 0 var(--side-mark)}
.switch>button .sq{background:#8c97ff}
.lg{display:block;height:auto;overflow:visible;--lw:#2b0e34;--lc:#3b4fe0}
:root[data-theme=dark] .lg:not(.fix){--lw:#ecebff;--lc:#8c97ff}
:root[data-theme=dark] :is(.hero,.frame,.tile,.sw,.dlc .pv,.on-lav):not(.dark):not(.dk) .lg:not(.fix){--lw:#2b0e34;--lc:#3b4fe0}
.on-aub .lg,.dark .lg:not(.fix),.dk .lg:not(.fix){--lw:#ecebff;--lc:#8c97ff}
.on-lav{background:#ecebff!important;border-color:#ecebff!important}
.on-aub{background:#2b0e34!important;border-color:#2b0e34!important;color:#ecebff}
.hero.dark,.frame.dark{background:#2b0e34;border-color:#2b0e34}
.kd-d{display:none!important}:root[data-theme=dark] .kd-l{display:none!important}:root[data-theme=dark] .kd-d{display:block!important}
:root[data-theme=dark] .splash .tag em{color:#8c97ff}
.splash svg.lg{width:min(30rem,78vw);height:auto}
.top .brand svg.lg{width:4.4rem;height:auto}
.sbrand svg.lg{width:4.6rem;height:auto;--lw:#ecebff;--lc:#8c97ff}
.sbrand small{margin-left:auto}
.rx .side a.on{box-shadow:inset 3px 0 0 #8c97ff}
:root[data-theme=dark] .rx:not(.lt),.rx.dk{--side-bg:#13061a;--side-active:#2c1d45;--side-text-2:#a59db6}
.rx{--term-bg:#1a0820}:root[data-theme=dark] .rx:not(.lt),.rx.dk{--term-bg:#0e0413}
.tile svg.lg{height:auto}
/* Boutons primaires sur viseur clair : texte aubergine (6,57:1), jamais blanc */
:root[data-theme=dark] .rx:not(.lt) :is(.btn.p,.btn.d),.rx.dk :is(.btn.p,.btn.d){color:#2b0e34}
.rx .pill .ic{width:14px;height:14px;vertical-align:0}
.rx{--info:#3b4fe0;--info-soft:#e4e6fc}
:root[data-theme=dark] .rx:not(.lt),.rx.dk{--info:#a9b1ff;--info-soft:#262a5c}
.rx .btn{height:36px}.rx .in{height:36px}
.rx .btn:focus-visible,.rx .in.f{outline:none;box-shadow:0 0 0 2px var(--surface),0 0 0 4px var(--accent)}
.shot{display:block;width:100%;height:auto;border-radius:12px;border:1px solid var(--border);background:#fff}
.figp{background:#fff;border:1px solid var(--border);border-radius:12px;padding:12px;overflow:hidden}
.figp img{display:block;width:100%;height:auto}
.capt{font-size:13px;color:var(--text-2);margin:8px 0 0}
.viewer{border:1px solid var(--border);border-radius:12px;overflow:hidden;background:var(--surface)}
.vbar{display:flex;flex-wrap:wrap;gap:8px;align-items:center;justify-content:space-between;padding:8px;border-bottom:1px solid var(--border)}
.vtabs{display:flex;flex-wrap:wrap;gap:2px}
.vtabs button,.vmode button{font:inherit;font-size:14px;font-weight:500;border:0;background:transparent;color:var(--text-2);border-radius:8px;min-height:36px;padding:0 12px;cursor:pointer}
.vtabs button[aria-selected=true],.vmode button[aria-pressed=true]{background:var(--accent-soft);color:var(--accent-strong)}
:root[data-theme=dark] .vtabs button[aria-selected=true],:root[data-theme=dark] .vmode button[aria-pressed=true]{color:#ecebff}
.vmode{display:flex;gap:2px;border:1px solid var(--border);border-radius:10px;padding:2px}
.viewer img{display:block;width:100%;height:auto}
.vcap{padding:10px 14px;font-size:13px;color:var(--text-2);border-top:1px solid var(--border)}
.anim-stage{position:relative;border-radius:12px;background:#ecebff;display:grid;place-items:center;padding:3rem 2rem 4.5rem;min-height:18rem}
.anim-logo{width:min(20rem,80%);overflow:visible}
.anim-logo .pw{fill:#2b0e34}.anim-logo .pc{fill:#3b4fe0}
.anim-logo.go .coin-haut-gauche{animation:pcin1 400ms cubic-bezier(.2,0,0,1) both}
.anim-logo.go .coin-bas-droit{animation:pcin2 400ms cubic-bezier(.2,0,0,1) both}
.anim-logo.go .pw{animation:pfocus 600ms cubic-bezier(.2,0,0,1) 400ms both}
@keyframes pcin1{from{transform:translate(-34px,-34px);opacity:0}to{transform:none;opacity:1}}
@keyframes pcin2{from{transform:translate(34px,34px);opacity:0}to{transform:none;opacity:1}}
@keyframes pfocus{from{filter:blur(6px);opacity:.25}to{filter:none;opacity:1}}
@media (prefers-reduced-motion:reduce){.anim-logo.go :is(.coin-haut-gauche,.coin-bas-droit,.pw){animation:pfade 1ms both}}
@keyframes pfade{from{opacity:0}to{opacity:1}}
.anim-stage .replay{position:absolute;right:12px;bottom:12px}
.dur{display:grid;gap:10px}
.dur .row{display:grid;grid-template-columns:9rem 1fr;align-items:center;gap:12px;font-size:14px}
.track{height:34px;background:var(--surface-2);border-radius:8px;position:relative;overflow:hidden}
.track i{position:absolute;left:4px;top:4px;width:26px;height:26px;border-radius:6px;background:var(--accent);transition-property:left;transition-timing-function:cubic-bezier(.2,0,0,1)}
.dur.play .track i{left:calc(100% - 30px)}
@media (prefers-reduced-motion:reduce){.track i{transition-duration:0ms!important}}
.acr{display:grid;grid-template-columns:repeat(5,minmax(0,1fr));gap:8px;margin-top:16px}
.acr div{border-top:2px solid var(--accent);padding-top:8px}
.acr b{font-size:26px;font-weight:600;color:var(--accent);display:block;line-height:1.1}
.acr span{font-size:13px;color:var(--text-2);overflow-wrap:anywhere}
.tokgrid{display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:8px}
.tokgrid div{display:flex;align-items:center;gap:10px;font-size:13px}
.tokgrid i{width:32px;height:32px;border-radius:8px;flex:none;box-shadow:inset 0 0 0 1px rgba(127,127,127,.35)}
.tokgrid code{display:block;font-size:11.5px;background:none;padding:0;opacity:.8}
.fake-word{font:400 3rem/1 Georgia,'Times New Roman',serif;color:#2b0e34;position:relative;padding:14px 20px}
.fake-word::before,.fake-word::after{content:"";position:absolute;width:24px;height:24px;border:6px solid #3b4fe0}
.fake-word::before{left:0;top:0;border-right:0;border-bottom:0}.fake-word::after{right:0;bottom:0;border-left:0;border-top:0}
.four{position:relative;padding:10px;width:min(11rem,80%)}
.four::before,.four::after{content:"";position:absolute;width:20px;height:20px;border:5px solid #3b4fe0}
.four::before{right:0;top:0;border-left:0;border-bottom:0}.four::after{left:0;bottom:0;border-right:0;border-top:0}
.sizes{display:flex;align-items:flex-end;gap:2rem;flex-wrap:wrap}
.sizes figure{margin:0;display:grid;gap:8px;justify-items:start}
.sizes figcaption{font-size:12px;color:#574e68}
.favrow{display:flex;align-items:flex-end;gap:2rem;flex-wrap:wrap}
.favrow figure{margin:0;display:grid;gap:8px;justify-items:center}
.favrow img{image-rendering:pixelated;display:block}
.favrow figcaption{font-size:12px;color:#574e68}
.gal{display:grid;grid-template-columns:repeat(6,minmax(0,1fr));gap:14px}
.gal figure{margin:0;grid-column:span 2}.gal figure.w3{grid-column:span 3}.gal figure.w4{grid-column:span 4}
.gal img{display:block;width:100%;height:auto;border-radius:10px;border:1px solid var(--border);background:#fff}
.gal figcaption{font-size:13px;color:var(--text-2);margin-top:6px}
.sitefoot{background:#2b0e34;color:#bdb3cc;border-radius:12px;padding:16px 20px;display:flex;align-items:center;gap:20px;font-size:13px;flex-wrap:wrap}
.sitefoot .lg{width:4.4rem}
.sitefoot .r{margin-left:auto;font-family:var(--mono)}
@media (max-width:60rem){.gal figure,.gal figure.w3,.gal figure.w4{grid-column:span 3}}
@media (max-width:40rem){.gal figure,.gal figure.w3,.gal figure.w4{grid-column:span 6}.acr b{font-size:20px}.dur .row{grid-template-columns:1fr}.tokgrid{grid-template-columns:1fr}.sitefoot .r{margin-left:0}}
"""
head = head + PALMI_CSS

# --- Symboles PALMI à couleurs variables (fonds, interdits, tailles) ---------------------------
NS = '{http://www.w3.org/2000/svg}'


def body(name, mode='sym'):
    t = ET.parse(HERE / f'{name}.svg').getroot()
    out = []

    def walk(el, role):
        tag = el.tag.replace(NS, '')
        i = el.get('id') or ''
        if i.startswith('coin'):
            role = 'c'
        elif i == 'tuile':
            role = 't'
        elif i == 'signature':
            role = 's'
        elif i in ('palmi-vectorise', 'p-vectorise'):
            role = 'w'
        if tag in ('path', 'polygon', 'rect'):
            a = ' '.join(f'{k}="{v}"' for k, v in el.attrib.items() if k not in ('fill', 'id', 'data-name'))
            r = role or 'w'
            if mode == 'sym':
                var = {'w': 'var(--lw,#2B0E34)', 'c': 'var(--lc,#3B4FE0)', 't': 'var(--lt,#2B0E34)',
                       's': 'var(--ls,var(--lw,#2B0E34))'}[r]
                out.append(f'<{tag} {a} style="fill:{var}"/>')
            else:
                cls = {'w': 'pw', 'c': 'pc', 't': 'pt', 's': 'ps'}[r] + (' ' + i if i.startswith('coin') else '')
                out.append(f'<{tag} {a} class="{cls}"/>')
        for ch in el:
            if ch.tag.replace(NS, '') != 'title':
                walk(ch, role)

    walk(t, None)
    return t.get('viewBox'), ''.join(out)


# --- Logos : les fichiers SVG du kit, tels quels (couleurs d'origine) ---------------------------
KIT = HERE / 'kit-svg'
KVB, kdefs = {}, []
for f in sorted(KIT.glob('*.svg')):
    t = f.read_text(encoding='utf-8')
    vb = re.search(r'viewBox="([^"]+)"', t).group(1)
    inner = re.search(r'<svg[^>]*>(.*)</svg>', t, re.S).group(1)
    inner = re.sub(r'<title>.*?</title>', '', inner)
    inner = re.sub(r'\s(id|data-name)="[^"]*"', '', inner)
    inner = re.sub(r'>\s+<', '><', inner).strip()
    k = f.stem.replace('PALMI_', '')
    KVB[k] = vb
    kdefs.append(f'<symbol id="k-{k}" viewBox="{vb}">{inner}</symbol>')
pages = pages.replace('{{SYMBOLS_PALMI}}', ''.join(kdefs))
vb, b = body('PALMI_logo_couleur', 'anim')
pages = pages.replace('{{ANIM_LOGO}}', f'<svg class="anim-logo" viewBox="{vb}" role="img" aria-label="PALMI, logo animé">{b}</svg>')


def K(m):
    name, cls, style = (m.group(1).split('|') + ['', ''])[:3]
    return (f'<svg class="lg {cls}" viewBox="{KVB[name]}" style="{style}" role="img" aria-label="PALMI">'
            f'<use href="#k-{name}"/></svg>')


def KD(m):
    a, b, style = (m.group(1).split('|') + ['', ''])[:3]
    return K(re.match(r'(.*)', f'{a}|kd-l|{style}')) + K(re.match(r'(.*)', f'{b}|kd-d|{style}'))


pages = re.sub(r'\[\[KD:([^\]]+)\]\]', KD, pages)
pages = re.sub(r'\[\[K:([^\]]+)\]\]', K, pages)

# --- Figures, maquettes et visuels : SVG tirés des PDF du kit, compressés (gzip) ----------------
Z = json.loads((HERE / 'svgz.json').read_text(encoding='utf-8'))


def ZI(m):
    key, cls, alt = (m.group(1).split('|') + ['', ''])[:3]
    _, _, w, h = Z[key]['vb'].split()
    return f'<img class="{cls}" data-z="{key}" width="{round(float(w))}" height="{round(float(h))}" alt="{alt}">'


pages = re.sub(r'\{\{Z:([^}]+)\}\}', ZI, pages)
ZJSON = json.dumps({k: v['z'] for k, v in Z.items()})

# --- Script : données PALMI --------------------------------------------------------------------
parts = """const PARTS=[
 {id:'socle',name:'Socle de marque',ch:[
  {id:'plateforme',t:'Plateforme de marque',s:[['mission','Mission et positionnement'],['publics','Publics'],['architecture','Architecture de marque']]},
  {id:'concept',t:'Concept : le mot cadré',s:[['motifs','Le mot cadré']]},
  {id:'identite-verbale',t:'Identité verbale',s:[['ton','Ton et personnalité'],['signatures','Signatures'],['microcopie','Microcopie'],['nom','Le nom'],['glossaire','Glossaire']]},
  {id:'logotype',t:'Logo',s:[['construction','Construction'],['compositions','Compositions'],['protection','Protection et tailles'],['fonds','Versions et fonds'],['interdits','Interdits']]},
  {id:'typographie',t:'Typographie',s:[['familles','Familles'],['echelle','Échelle'],['supports','Hors de la console']]},
  {id:'iconographie',t:'Iconographie',s:[['systeme','Système'],['bibliotheque','Bibliothèque']]},
  {id:'couleurs',t:'Couleurs',s:[['palette','Palette de marque'],['interface','Clair et sombre'],['combinaisons','Combinaisons'],['textes','Couleurs des textes'],['etats','États'],['impression','Impression']]},
  {id:'visuels',t:'Langage graphique',s:[['motifs','Motifs'],['regles','Illustrations et captures']]},
  {id:'display',t:'Écran de connexion',s:[['carte','Le panneau'],['fonds','Fonds']]}]},
 {id:'interface',name:'Interface de la console',ch:[
  {id:'principes',t:'Principes',s:[['six','Six principes'],['decisions','Décisions à valider']]},
  {id:'jetons',t:'Jetons',s:[['espacements','Espacements'],['formes','Rayons, bordures, ombres'],['largeurs','Grille et largeurs'],['sombre','Sombre et densité']]},
  {id:'composants',t:'Composants',s:[['boutons','Boutons'],['champs','Champs'],['cartes','Cartes'],['navigation','Navigation interne'],['etats','Statuts'],['dialogue','Confirmation']]},
  {id:'gabarits',t:'Gabarits de page',s:[['anatomie','Anatomie'],['six','Les six gabarits'],['decoupage','Quand découper']]},
  {id:'navigation',t:'Navigation et structure',s:[['barre','Barre latérale'],['entete','En-tête'],['mobile','Petits écrans']]},
  {id:'session',t:'Prise en main et terminal',s:[['bureau','Bureau à distance'],['terminal','Terminal']]},
  {id:'tableaux',t:'Tableaux et listes',s:[['anatomie','Anatomie'],['regles','Règles']]},
  {id:'retours',t:'Retours système',s:[['choisir','Choisir le bon retour'],['bannieres','Exemples'],['etats','Vide, erreur, refus']]},
  {id:'donnees',t:'Données et statuts',s:[['etats','États d’un appareil'],['executions','Déploiements'],['formats','Dates et nombres']]},
  {id:'ecrans',t:'Écrans de référence',s:[['maquettes','Six écrans'],['modes','Clair et sombre']]},
  {id:'mouvement',t:'Mouvement',s:[['durees','Durées et courbe'],['logo','Logo animé']]},
  {id:'accessibilite',t:'Accessibilité',s:[['regles','Règles']]},
  {id:'regles',t:'Règles d’ajout',s:[['checklist','Avant de livrer'],['interdits','Interdits']]}]},
 {id:'applications',name:'Applications & assets',ch:[
  {id:'icone',t:'Icône d’app et favicon',s:[['formats','Formats'],['essais','Petites tailles']]},
  {id:'site',t:'Site et réseaux',s:[['regle','Une construction'],['visuels','Visuels']]},
  {id:'documents',t:'Documents imprimés',s:[['fiche','Fiche et documentation'],['autocollants','Autocollants']]},
  {id:'presentation',t:'Présentation conjointe',s:[['regles','PALMI et Pulse myIT']]},
  {id:'emails',t:'Courriels',s:[['structure','Structure']]},
  {id:'poste',t:'Côté appareil',s:[['regles','Points de contact']]}]}
];"""
script = re.sub(r'const PARTS=\[.*?\n\];', lambda m: parts, script, count=1, flags=re.S)
script = script.replace("document.title='Brandbook [Produit]'", "document.title='Brandbook PALMI'")
script = script.replace("' – Brandbook [Produit]'", "' – Brandbook PALMI'")

data = r"""const PAL={
 palMain:[{name:'Aubergine',hex:'#2B0E34',tok:'--palmi-aubergine · CMJN 46 55 12 85',use:'Texte, mot du logo, fonds sombres, barre latérale. 40 %.'},{name:'Viseur',hex:'#3B4FE0',tok:'--palmi-viseur · CMJN 79 63 0 0',use:'Coins du logo, actions, liens. 16 %.'},{name:'Viseur fort',hex:'#2F3FC0',tok:'--palmi-viseur-fort · CMJN 89 74 0 0',use:'Survol, appui.'},{name:'Viseur clair',hex:'#8C97FF',tok:'--palmi-viseur-clair · CMJN 47 36 0 0',use:'Coins et primaire sur fond sombre seulement. 2 %.'},{name:'Lavande',hex:'#ECEBFF',tok:'--palmi-lavande · CMJN 11 9 0 0',use:'Fonds clairs de marque. 34 %.'},{name:'Brume',hex:'#D6D3EA',tok:'--palmi-brume · CMJN 18 17 1 0',use:'Filets, aplats. 8 %.'}],
 palNeutral:[{name:'Neutre 0',hex:'#FFFFFF',tok:'--palmi-neutre-0',use:'Surface.'},{name:'Neutre 50',hex:'#F8F7FD',tok:'--palmi-neutre-50',use:'Fond de page clair.'},{name:'Neutre 100',hex:'#F0EFF8',tok:'--palmi-neutre-100',use:'Surface 2, survol.'},{name:'Neutre 200',hex:'#E2E0F0',tok:'--palmi-neutre-200',use:'Bordure.'},{name:'Neutre 300',hex:'#CCC9DD',tok:'--palmi-neutre-300',use:'Bordure forte.'},{name:'Neutre 500',hex:'#685F78',tok:'--palmi-neutre-500',use:'Texte 3.'},{name:'Neutre 600',hex:'#574E68',tok:'--palmi-neutre-600',use:'Texte 2.'},{name:'Neutre 950',hex:'#1A0820',tok:'--palmi-neutre-950',use:'Fond sombre, terminal.'}],
 palStates:[{name:'Succès',hex:'#1E7547',tok:'fond #E2F0E6 · sombre #6BD39A'},{name:'Attention',hex:'#8F5300',tok:'fond #FAEDD5 · sombre #F2BC5A'},{name:'Erreur',hex:'#B0331D',tok:'fond #FBE5DF · sombre #FF8F7A'},{name:'Info',hex:'#3B4FE0',tok:'fond #E4E6FC · sombre #A9B1FF'},{name:'Neutre',hex:'#625A70',tok:'fond #EEEDF3 · sombre #B3ACC2'}]
};
Object.entries(PAL).forEach(([id,list])=>{const el=document.getElementById(id);if(el)el.innerHTML=list.map(sw).join('')});
const COMBOS=[['#2B0E34','#ECEBFF','Aubergine sur lavande'],['#2B0E34','#FFFFFF','Aubergine sur blanc'],['#3B4FE0','#ECEBFF','Viseur sur lavande'],['#FFFFFF','#3B4FE0','Blanc sur viseur'],['#ECEBFF','#2B0E34','Lavande sur aubergine'],['#8C97FF','#2B0E34','Viseur clair sur aubergine'],['#2B0E34','#8C97FF','Aubergine sur viseur clair'],['#2B0E34','#D6D3EA','Aubergine sur brume'],['#685F78','#F8F7FD','Texte 3 sur fond'],['#3B4FE0','#D6D3EA','Coins viseur sur brume (graphique)'],['#3B4FE0','#2B0E34','Viseur sur aubergine · interdit'],['#8C97FF','#ECEBFF','Viseur clair sur lavande · interdit']];
(document.querySelector('#combos')||{}).innerHTML=COMBOS.map(([f,b,l])=>{const r=ratio(f,b),a=aa(r);return `<div class="combo"><div class="c" style="background:${b};color:${f}"><b>Aa</b><span style="font-size:.85rem">${l}</span></div><div class="m"><span class="mono">${fr(r)}:1</span><span class="badge-aa ${a[1]}">${a[0]}</span></div></div>`}).join('');
const ROLES=[['--palmi-texte','#2B0E34','#F1EFF8','Titres, valeurs'],['--palmi-texte-2','#574E68','#C3BCD2','Sous-titres, clés, aide'],['--palmi-texte-3','#685F78','#A59DB6','Indications, légendes'],['--palmi-primaire','#3B4FE0','#8C97FF','Liens, élément actif'],['--palmi-statut-succes','#1E7547','#6BD39A','En ligne, réussi'],['--palmi-statut-attention','#8F5300','#F2BC5A','Attention'],['--palmi-statut-erreur','#B0331D','#FF8F7A','Échec, danger']];
(document.querySelector('#textRoles tbody')||{}).innerHTML=ROLES.map(([k,h,d,u])=>{const r=ratio(h,'#F8F7FD'),q=ratio(d,'#1A0820'),a=aa(Math.min(r,q));return `<tr><td><code>${k}</code></td><td><span style="display:inline-block;width:.8rem;height:.8rem;background:${h};vertical-align:-.1em;margin-right:.35rem"></span>${h}</td><td><span style="display:inline-block;width:.8rem;height:.8rem;background:${d};vertical-align:-.1em;margin-right:.35rem;outline:1px solid #ccc"></span>${d}</td><td><span class="badge-aa ${a[1]}">${fr(r)} · ${fr(q)}</span></td><td style="font-weight:400">${u}</td></tr>`}).join('');

""" + recolor(TPL_RMM).replace('Tous vos postes et serveurs, à distance.', 'Vos infrastructures, en main.').replace('LYO-PC-001', 'PC-COMPTA-03').replace('Siège › ', 'Atelier Nord › ')
script = re.sub(r'const PAL=\{.*?/\* ---------- Mouvement', lambda m: data + '\n/* ---------- Mouvement', script, count=1, flags=re.S)
script = script.replace("ASSETS.files['tokens.css'].text", "ASSETS.files['palmi.css'].text")
script = script.replace(".replace('PROPOSITION','')", ".replace(/proposition/i,'')")

THEME_HEAD = "<script>try{var t=localStorage.getItem('palmi-bb-theme')||(matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light');document.documentElement.dataset.theme=t}catch(e){}</script>"
EXTRA_JS = """<script>
(function(){var b=document.getElementById('themeBtn');if(!b)return;var r=document.documentElement,m=document.querySelector('meta[name=theme-color]');
function set(t,save){r.dataset.theme=t;b.setAttribute('aria-pressed',t==='dark');b.querySelector('span').textContent=t==='dark'?'Thème clair':'Thème sombre';if(m)m.content=t==='dark'?'#13061a':'#2b0e34';if(save)try{localStorage.setItem('palmi-bb-theme',t)}catch(e){}}
set(r.dataset.theme==='dark'?'dark':'light');b.addEventListener('click',function(){set(r.dataset.theme==='dark'?'light':'dark',true)})})();
var ZC={};function unz(k){if(ZC[k])return ZC[k];var Z=window.__Z||(window.__Z=JSON.parse(document.getElementById('svgz').textContent));var b=Uint8Array.from(atob(Z[k]),function(c){return c.charCodeAt(0)});
ZC[k]=new Response(new Blob([b]).stream().pipeThrough(new DecompressionStream('gzip'))).blob().then(function(x){return URL.createObjectURL(new Blob([x],{type:'image/svg+xml'}))});return ZC[k]}
(function(){document.querySelectorAll('img[data-z]').forEach(function(i){unz(i.dataset.z).then(function(u){i.src=u})})})();
(function(){
var CAP={'01-connexion':'Connexion','02-parc':'Parc de l’organisation','03-fiche-machine':'Fiche d’un appareil','04-deploiements':'Déploiements','05-confirmation':'Confirmation d’une action sensible','06-etats':'États : vide, chargement, erreur, refus'};
var cs='01-connexion',cm='clair',img=document.getElementById('scrImg'),cap=document.getElementById('scrCap');
function show(){if(!img)return;unz(cs+'_'+cm).then(function(u){img.src=u});img.alt='Maquette de la console PALMI : '+CAP[cs]+', mode '+cm+'.';cap.textContent=CAP[cs]+' · mode '+cm+' · données fictives, console.palmi.example';
document.querySelectorAll('[data-scr]').forEach(function(x){x.setAttribute('aria-selected',x.dataset.scr===cs)});
document.querySelectorAll('[data-scm]').forEach(function(x){x.setAttribute('aria-pressed',x.dataset.scm===cm)});}
document.querySelectorAll('[data-scr]').forEach(function(x){x.addEventListener('click',function(){cs=x.dataset.scr;show()})});
document.querySelectorAll('[data-scm]').forEach(function(x){x.addEventListener('click',function(){cm=x.dataset.scm;show()})});
show();
var al=document.querySelector('.anim-logo');function play(){if(!al)return;al.classList.remove('go');void al.getBoundingClientRect();al.classList.add('go')}
var rb=document.getElementById('replay');if(rb)rb.addEventListener('click',play);
window.addEventListener('hashchange',function(){if(location.hash.indexOf('mouvement')>-1)setTimeout(play,60)});if(location.hash.indexOf('mouvement')>-1)setTimeout(play,300);
var du=document.getElementById('dur');if(du){var db=document.getElementById('durBtn');db.addEventListener('click',function(){var o=du.classList.toggle('play');db.setAttribute('aria-pressed',o)})}
})();
</script>"""
out = head + '\n</style>\n' + THEME_HEAD + '\n</head>\n' + pages + '\n<script type="application/json" id="assets">%%ASSETS_JSON%%</script>\n<script type="application/json" id="svgz">' + ZJSON + '</script>\n' + script.replace('</body>', EXTRA_JS + '\n</body>', 1)
left = [x for x in ('[Produit]', 'Afacad', '#047857', 'Brandbook RMM', 'console RMM', 'rmm-', '#156cdd', '#13161c', '{{', '[[L:') if x in out]
if left:
    sys.exit(f'Restes : {left}')
(HERE / 'template.html').write_text(out, encoding='utf-8')
print(HERE / 'template.html', len(out) // 1024, 'Ko')
