// Images de partage de la landing (Open Graph, Twitter ; issue #167) : 1200 × 630, une par langue,
// rendues par Chrome sans interface à partir des seules ressources de la landing (logo PALMI et motif de
// l'ouverture tirés de apps/landing/index.html, police Geist de vendor/fonts, écran Parc en thème sombre).
//
//   node tools/landing-partage/rendre.mjs [chemin de Chrome]
//
// Écrit apps/landing/partage/palmi-fr.png et palmi-en.png. Chrome par défaut : variable CHROME, sinon
// l'emplacement habituel sous macOS. Les images produites sont engagées ; ce script n'est pas lancé par la CI.
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const LANDING = fileURLToPath(new URL('../../apps/landing/', import.meta.url))
const CHROME = process.argv[2] || process.env.CHROME || '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'

const page = readFileSync(join(LANDING, 'index.html'), 'utf8')
const logo = page.match(/<symbol id="k-logo_inverse"[\s\S]*?<\/symbol>/)?.[0]
const motif = page.match(/\.hero::before\{[^}]*background-image:(url\("data:[^"]+"\))/)?.[1]
if (!logo || !motif) throw new Error('logo ou motif introuvable dans index.html')

export const TEXTES = {
  fr: {
    pill: 'Logiciel libre · AGPL-3.0',
    titre: 'Vos infrastructures,<br><em>en main.</em>',
    lede: 'Prise en main à distance, scripts, déploiements et journal d’audit, organisation par organisation.'
  },
  en: {
    pill: 'Open-source software · AGPL-3.0',
    titre: 'Your infrastructure,<br><em>in hand.</em>',
    lede: 'Remote control, scripts, deployments and an audit log, one organization at a time.'
  }
}

const font = (file) => pathToFileURL(join(LANDING, 'vendor/fonts/geist/fonts/geist-sans', file)).href

function gabarit ({ pill, titre, lede }) {
  return `<!doctype html><html><head><meta charset="utf-8"><style>
@font-face{font-family:"Geist";font-weight:400;src:url("${font('Geist-Regular.woff2')}") format("woff2")}
@font-face{font-family:"Geist";font-weight:500;src:url("${font('Geist-Medium.woff2')}") format("woff2")}
*{box-sizing:border-box}
html,body{margin:0;width:1200px;height:630px;overflow:hidden}
body{position:relative;background:#2b0e34;color:#ecebff;font-family:"Geist",sans-serif;-webkit-font-smoothing:antialiased}
body::before{content:"";position:absolute;inset:0;background-image:${motif};opacity:.9}
.glow{position:absolute;right:-120px;bottom:-160px;width:820px;height:620px;background:radial-gradient(closest-side,rgba(59,79,224,.5),transparent)}
.screen{position:absolute;left:770px;top:170px;width:760px;border-radius:14px;overflow:hidden;box-shadow:0 0 0 1px rgba(236,235,255,.14),0 50px 90px -30px rgba(0,0,0,.75)}
.screen img{display:block;width:100%}
.col{position:absolute;left:72px;top:72px;width:680px}
.logo{display:block;width:150px;height:auto}
.pill{display:inline-flex;align-items:center;gap:10px;height:36px;margin-top:52px;padding:0 16px;border-radius:999px;border:1px solid rgba(140,151,255,.45);color:#8c97ff;font-size:18px;font-weight:500}
.pill i{width:8px;height:8px;border-radius:50%;background:#6bd39a}
.cadre{position:relative;margin-top:44px;width:max-content}
.cadre::before,.cadre::after{content:"";position:absolute;width:36px;height:36px;border:5px solid #8c97ff}
.cadre::before{left:-22px;top:-18px;border-right:0;border-bottom:0}
.cadre::after{right:-26px;bottom:-14px;border-left:0;border-top:0}
h1{margin:0;font-size:68px;line-height:1.02;letter-spacing:-.045em;font-weight:500}
h1 em{font-style:normal;color:#8c97ff}
p{margin:40px 0 0;font-size:24px;line-height:1.45;color:#c3bcd2;width:600px}
</style></head><body>
<div class="glow"></div>
<div class="screen"><img src="${pathToFileURL(join(LANDING, 'ecrans/02-parc-sombre.webp')).href}" alt=""></div>
<div class="col">
<svg class="logo" viewBox="0 0 284.75 144.25"><defs>${logo}</defs><use href="#k-logo_inverse"/></svg>
<span class="pill"><i></i>${pill}</span>
<div class="cadre"><h1>${titre}</h1></div>
<p>${lede}</p>
</div>
</body></html>`
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const work = mkdtempSync(join(tmpdir(), 'palmi-partage-'))
  try {
    for (const [lang, textes] of Object.entries(TEXTES)) {
      const html = join(work, `${lang}.html`)
      writeFileSync(html, gabarit(textes))
      const out = join(LANDING, 'partage', `palmi-${lang}.png`)
      execFileSync(CHROME, [
        '--headless', '--disable-gpu', '--hide-scrollbars', '--force-device-scale-factor=1',
        '--allow-file-access-from-files', '--virtual-time-budget=3000', '--window-size=1200,630',
        `--screenshot=${out}`, pathToFileURL(html).href
      ], { stdio: 'inherit' })
      console.log(`${out} : ${statSync(out).size} octets`)
    }
  } finally {
    rmSync(work, { recursive: true, force: true })
  }
}
