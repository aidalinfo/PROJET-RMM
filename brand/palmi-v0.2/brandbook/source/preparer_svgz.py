"""Prépare svgz.json : figures, maquettes et visuels du kit PALMI v0.2, en SVG compressé (gzip + base64).

Usage : python3 -I preparer_svgz.py <dossier du kit PALMI_BrandKit_v0.2>
Demande pdftocairo (poppler). Les PDF du kit ne sont pas dans le dépôt : partir du zip du kit.
"""
import base64, gzip, json, pathlib, re, subprocess, sys, tempfile

KIT = pathlib.Path(sys.argv[1])
HERE = pathlib.Path(__file__).resolve().parent
SOURCES = {
    'brandbook/figures/PALMI_Brandbook-figures_v0.2.pdf': [f'fig-{i}' for i in range(1, 13)],
    'applications/maquettes/PALMI_Maquettes_v0.2.pdf':
        [f'{n}_clair' for n in ('01-connexion', '02-parc', '03-fiche-machine', '04-deploiements', '05-confirmation', '06-etats')]
        + [f'{n}_sombre' for n in ('01-connexion', '02-parc', '03-fiche-machine', '04-deploiements', '05-confirmation', '06-etats')],
    'applications/communication/PALMI_Applications_v0.2.pdf':
        ['app-site-bureau', 'app-site-mobile', 'app-github', 'app-open-graph', 'app-lancement-carre',
         'app-lancement-paysage', 'app-doc-couverture', 'app-fiche-produit', 'app-presentation', 'app-autocollants'],
}
out = {}
with tempfile.TemporaryDirectory() as tmp:
    for pdf, keys in SOURCES.items():
        for i, key in enumerate(keys, 1):
            svg = pathlib.Path(tmp) / f'{key}.svg'
            subprocess.run(['pdftocairo', '-svg', '-f', str(i), '-l', str(i), str(KIT / pdf), str(svg)], check=True)
            s = svg.read_text(encoding='utf-8')
            s = re.sub(r'<\?xml[^>]*>', '', s)
            s = re.sub(r'(\d+\.\d{2})\d+', r'\1', s)
            s = re.sub(r'>\s+<', '><', s).strip()
            out[key] = {'vb': re.search(r'viewBox="([^"]+)"', s).group(1),
                        'z': base64.b64encode(gzip.compress(s.encode(), 9, mtime=0)).decode()}
(HERE / 'svgz.json').write_text(json.dumps(out), encoding='utf-8')
print(len(out), 'visuels →', HERE / 'svgz.json')
