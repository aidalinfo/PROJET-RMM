"""Assemble un brandbook en UN fichier HTML autonome (hors ligne).

Usage : python3 -I build_brandbook.py brandbook.config.json

Le fichier de configuration (JSON) donne, en chemins relatifs à lui-même :
  template        gabarit HTML avec les jetons %%…%% (voir plus bas)
  output          page produite (un dossier assets/ est écrit à côté)
  font            {"file": "police.ttf", "download": "nom-telecharge.ttf"}   (une police TTF)
  fonts           [{"family": "Geist", "file": "Geist-400.woff2", "weight": "400",
                    "style": "normal", "download": "Geist-400.woff2"}, ...]
                  (facultatif : plusieurs fichiers TTF, OTF, WOFF ou WOFF2 ; gabarit : %%FONT_FACES%%)
  logos           {"clair": "...svg", "sombre": "...svg", "symbole": "...svg"}
  icon_json       liste de chemins ou de motifs glob vers le icons.json d'un jeu Iconify
                  (@iconify-json/lucide, @iconify-json/material-symbols…) ; le premier trouvé est pris.
                  « lucide_icons » reste accepté pour les anciennes configurations.
  icon_variants   suffixes essayés dans l'ordre pour chaque nom, ex. ["-outline-rounded", "-rounded", ""]
                  (facultatif ; par défaut [""])
  icons           {"hero": [...], "meta": [[nom, libellé], ...], "library": [...],
                   "alias": {"arrow-right": "arrow-forward"}}
                  « alias » relie un nom employé par le gabarit (noms Lucide du squelette) au nom
                  du jeu d'icônes du produit.
  assets          [{"name": "tokens.css", "file": "tokens.css", "type": "text/css"}, ...]
                  fichiers proposés au téléchargement depuis la page (texte ou binaire)

Jetons remplacés dans le gabarit :
  %%FONT_B64%% (ou %%AFACAD_B64%%)  police en base64 (clé « font »)
  %%FONT_FACES%%                    règles @font-face de toutes les polices de « fonts »
  %%SYMBOL_B64%%                    symbole en base64 (favicon)
  %%SYMBOLS%%                       <symbol> des logos (logo-clair, logo-sombre, symbole) et des icônes i-<nom>
  %%HERO_ICONS%% %%META_ICONS%% %%LIB_ICONS%%  grilles d'icônes
  %%ASSETS_JSON%%                   fichiers téléchargeables, pour les boutons data-download

Lecture seule sur toutes les sources ; n'écrit que output et son dossier assets/.
"""
import base64, glob, json, mimetypes, pathlib, re, sys

if len(sys.argv) != 2:
    sys.exit(__doc__)
CFG_PATH = pathlib.Path(sys.argv[1]).resolve()
BASE = CFG_PATH.parent
cfg = json.loads(CFG_PATH.read_text(encoding='utf-8'))


def p(rel):
    return (BASE / rel).resolve()


def first_existing(patterns):
    for pat in patterns:
        hits = sorted(glob.glob(str(BASE / pat)))
        if hits:
            return pathlib.Path(hits[-1])
    sys.exit(f'Introuvable : {patterns}. Installez les dépendances ou corrigez le chemin.')


TPL = p(cfg['template'])
OUT = p(cfg['output'])
FONT = p(cfg['font']['file']) if cfg.get('font') else None
FONTS = cfg.get('fonts', [])
logos = {k: p(v).read_text(encoding='utf-8') for k, v in cfg['logos'].items()}
ICON_JSON = first_existing(cfg.get('icon_json') or cfg['lucide_icons'])
VARIANTS = cfg.get('icon_variants') or ['']


def to_symbol(svg, sid):
    vb = re.search(r'viewBox="([^"]+)"', svg).group(1)
    inner = re.sub(r'^.*?<svg[^>]*>', '', svg, flags=re.S)
    inner = re.sub(r'</svg>\s*$', '', inner.strip())
    # <title> deviendrait le nom accessible des liens qui affichent le logo ; les id non référencés
    # seraient en double dans la page (un même fichier source sert à plusieurs symboles).
    inner = re.sub(r'<title>.*?</title>', '', inner, flags=re.S)
    used = set(re.findall(r'(?:url\(#|href="#)([^)"]+)', inner))
    inner = re.sub(r'\s(?:id|data-name)="([^"]+)"', lambda m: m.group(0) if m.group(1) in used else '', inner)
    return f'<symbol id="{sid}" viewBox="{vb}">{inner}</symbol>'


_lu = json.loads(ICON_JSON.read_text())
icons = dict(_lu['icons'])
_aliases = _lu.get('aliases', {})
for _ in range(4):  # alias d'alias
    for _a, _v in _aliases.items():
        if _v.get('parent') in icons and _a not in icons:
            icons[_a] = icons[_v['parent']]
DEF_W, DEF_H = _lu.get('width', 24), _lu.get('height', 24)

ic = cfg.get('icons', {})
ALIAS = ic.get('alias', {})


def resolve(n):
    base = ALIAS.get(n, n)
    for v in VARIANTS:
        if base + v in icons:
            return icons[base + v]
    return icons.get(base)

HERO = ic.get('hero', [])
META = [tuple(x) for x in ic.get('meta', [])]
LIB = ic.get('library', [])
SHELL = ['arrow-right', 'arrow-left', 'chevron-down', 'download', 'ellipsis', 'user-round', 'users']
html = TPL.read_text(encoding='utf-8')
USED = re.findall(r'#i-([a-z0-9-]+)"', html)
needed = sorted(set(HERO + [m for m, _ in META] + LIB + SHELL + USED))
missing = [n for n in needed if resolve(n) is None]
if missing:
    sys.exit(f'Icônes absentes : {missing}')

syms = [to_symbol(logos['clair'], 'logo-clair'), to_symbol(logos['sombre'], 'logo-sombre'), to_symbol(logos['symbole'], 'symbole')]
for n in needed:
    _i = resolve(n)
    syms.append(f'<symbol id="i-{n}" viewBox="0 0 {_i.get("width", DEF_W)} {_i.get("height", DEF_H)}">{_i["body"]}</symbol>')


def use(n, size=None):
    st = f' style="width:{size};height:{size}"' if size else ''
    return f'<svg class="ic"{st}><use href="#i-{n}"/></svg>'


hero = ''.join(f'<div style="display:grid;place-items:center">{use(n, "3rem")}</div>' for n in HERO)
meta = ''.join(f'<div>{use(n)}<b>{lab}</b><code>{n}</code></div>' for n, lab in META)
lib = ''.join(f'<div>{use(n)}<code>{n}</code></div>' for n in LIB)

font_b64 = base64.b64encode(FONT.read_bytes()).decode() if FONT else ''
files = {
    'logo-clair.svg': {'type': 'image/svg+xml', 'text': logos['clair']},
    'logo-sombre.svg': {'type': 'image/svg+xml', 'text': logos['sombre']},
    'symbole.svg': {'type': 'image/svg+xml', 'text': logos['symbole']},
}
if FONT:
    files[cfg['font'].get('download', FONT.name)] = {'type': 'font/ttf', 'b64': font_b64}
FMT = {'.ttf': ('font/ttf', 'truetype'), '.otf': ('font/otf', 'opentype'),
       '.woff': ('font/woff', 'woff'), '.woff2': ('font/woff2', 'woff2')}
faces = []
for f in FONTS:
    src = p(f['file'])
    mime, fmt = FMT[src.suffix.lower()]
    b64 = base64.b64encode(src.read_bytes()).decode()
    faces.append(f'@font-face{{font-family:"{f["family"]}";src:url(data:{mime};base64,{b64}) format("{fmt}");'
                 f'font-weight:{f.get("weight", "400")};font-style:{f.get("style", "normal")};font-display:swap}}')
    if f.get('download', True):
        files[f['download'] if isinstance(f.get('download'), str) else src.name] = {'type': mime, 'b64': b64}
for a in cfg.get('assets', []):
    src = p(a['file'])
    typ = a.get('type') or mimetypes.guess_type(src.name)[0] or 'application/octet-stream'
    if typ.startswith('text/') or typ in ('application/json', 'image/svg+xml'):
        files[a['name']] = {'type': typ, 'text': src.read_text(encoding='utf-8')}
    else:
        files[a['name']] = {'type': typ, 'b64': base64.b64encode(src.read_bytes()).decode()}
assets_json = json.dumps({'files': files}, ensure_ascii=False).replace('</', '<\\/')

repl = {
    '%%FONT_B64%%': font_b64, '%%AFACAD_B64%%': font_b64, '%%FONT_FACES%%': '\n'.join(faces),
    '%%SYMBOL_B64%%': base64.b64encode(logos['symbole'].encode()).decode(),
    '%%SYMBOLS%%': '\n'.join(syms),
    '%%HERO_ICONS%%': hero, '%%META_ICONS%%': meta, '%%LIB_ICONS%%': lib,
    '%%ASSETS_JSON%%': assets_json,
}
for k, v in repl.items():
    html = html.replace(k, v)
left = sorted(set(re.findall(r'%%[A-Z_]+%%', html)))
if left:
    sys.exit(f'Jetons non remplacés : {left}')

OUT.parent.mkdir(parents=True, exist_ok=True)
OUT.write_text(html, encoding='utf-8')
assets_dir = OUT.parent / 'assets'
assets_dir.mkdir(exist_ok=True)
for name, f in files.items():
    if 'text' in f:
        (assets_dir / name).write_text(f['text'], encoding='utf-8')
print(OUT, round(OUT.stat().st_size / 1024), 'Ko,', len(needed), 'icônes')
