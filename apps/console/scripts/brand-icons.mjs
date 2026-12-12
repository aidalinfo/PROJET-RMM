#!/usr/bin/env node
// Icônes d'onglet et d'écran d'accueil de la console (spec #166, § 3, décision de relecture design n° 5) :
// `public/favicon.ico` (16, 32 et 48 px) et `public/apple-touch-icon.png` (180 px), tirés de la tuile du kit
// PALMI (`brand/palmi-v0.2/logos/svg/PALMI_tuile_aubergine.svg`) en CARRÉ PLEIN : le tracé arrondi `#tuile`
// est remplacé par un carré aubergine de 100 × 100 avant le rendu (iOS arrondit lui-même les coins). Le
// `favicon.svg` est celui du kit, copié tel quel : ce script ne le touche pas.
//
// Rendu par le Chromium des runners Sève (playwright-core installé HORS du dépôt, comme
// tools/landing-captures/run.sh) : le SVG est dessiné dans un canevas à la taille voulue, puis les pixels
// sont encodés ici, sans dépendance (PNG en RGB opaque, ICO à images BMP 32 bits). Les fichiers produits
// sont versionnés ; la construction de l'image ne relance jamais ce script (`--network=none`).
//
//   PW="$HOME/pw" && npm install --silent --no-save --no-package-lock --prefix "$PW" playwright-core@1.64.0 >&2 \
//     && PLAYWRIGHT_CORE="$PW/node_modules/playwright-core" node apps/console/scripts/brand-icons.mjs [--base64]
//
// Sans option, écrit les deux fichiers dans `apps/console/public/`. Avec `--base64`, les imprime aussi sur la
// sortie standard (`<nom> <base64>`), pour les rapatrier d'un job `seve run` jetable.
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { deflateSync } from 'node:zlib'

const here = fileURLToPath(new URL('.', import.meta.url))
const TILE = join(here, '../../../brand/palmi-v0.2/logos/svg/PALMI_tuile_aubergine.svg')
const PUBLIC = join(here, '../public')
/** Aubergine du kit (`aubergine.700`), fond de la tuile. */
const AUBERGINE = '#2b0e34'

/** Tuile du kit en carré plein, à la taille `size` (le viewBox 100 × 100 est conservé). */
export function squareTile(svg, size) {
  const tile = /<path id="tuile"[^>]*\/>/g
  const found = svg.match(tile) ?? []
  if (found.length !== 1) throw new Error(`tuile du kit : ${found.length} tracé(s) #tuile au lieu d'un`)
  const square = svg.replace(tile, `<rect id="tuile" x="0" y="0" width="100" height="100" fill="${AUBERGINE}"/>`)
  const root = /<svg([^>]*?) width="100" height="100"/
  if (!root.test(square)) throw new Error('tuile du kit : dimensions 100 × 100 attendues sur <svg>')
  return square.replace(root, `<svg$1 width="${size}" height="${size}"`)
}

const CRC_TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1
  return c >>> 0
})

function crc32(buf) {
  let c = 0xffffffff
  for (const byte of buf) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8)
  return (c ^ 0xffffffff) >>> 0
}

function chunk(type, data) {
  const out = Buffer.alloc(12 + data.length)
  out.writeUInt32BE(data.length, 0)
  out.write(type, 4, 'ascii')
  data.copy(out, 8)
  out.writeUInt32BE(crc32(out.subarray(4, 8 + data.length)), 8 + data.length)
  return out
}

/** PNG RGB 8 bits (type de couleur 2, sans transparence) à partir de pixels RGBA. */
export function encodePng(size, rgba) {
  const raw = Buffer.alloc(size * (1 + size * 3))
  for (let y = 0; y < size; y++) {
    const row = y * (1 + size * 3)
    raw[row] = 0 // filtre « aucun »
    for (let x = 0; x < size; x++) {
      const i = (y * size + x) * 4
      raw.set([rgba[i], rgba[i + 1], rgba[i + 2]], row + 1 + x * 3)
    }
  }
  const ihdr = Buffer.alloc(13)
  ihdr.writeUInt32BE(size, 0)
  ihdr.writeUInt32BE(size, 4)
  ihdr.set([8, 2, 0, 0, 0], 8)
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ])
}

/** Image BMP 32 bits d'une entrée ICO (BITMAPINFOHEADER, lignes de bas en haut, masque ET nul). */
function bmpEntry(size, rgba) {
  const maskRow = Math.ceil(size / 32) * 4
  const header = Buffer.alloc(40)
  header.writeUInt32LE(40, 0)
  header.writeInt32LE(size, 4)
  header.writeInt32LE(size * 2, 8) // hauteur doublée : image puis masque
  header.writeUInt16LE(1, 12)
  header.writeUInt16LE(32, 14)
  header.writeUInt32LE(size * size * 4 + maskRow * size, 20)
  const pixels = Buffer.alloc(size * size * 4)
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const i = (y * size + x) * 4
      const o = ((size - 1 - y) * size + x) * 4
      pixels.set([rgba[i + 2], rgba[i + 1], rgba[i], 255], o)
    }
  }
  return Buffer.concat([header, pixels, Buffer.alloc(maskRow * size)])
}

/** Fichier ICO : une entrée BMP 32 bits par taille, dans l'ordre donné. */
export function encodeIco(images) {
  const dir = Buffer.alloc(6 + 16 * images.length)
  dir.writeUInt16LE(0, 0)
  dir.writeUInt16LE(1, 2)
  dir.writeUInt16LE(images.length, 4)
  const bodies = images.map(({ size, rgba }) => bmpEntry(size, rgba))
  let offset = dir.length
  images.forEach(({ size }, i) => {
    const e = 6 + 16 * i
    dir.writeUInt8(size, e)
    dir.writeUInt8(size, e + 1)
    dir.writeUInt16LE(1, e + 4)
    dir.writeUInt16LE(32, e + 6)
    dir.writeUInt32LE(bodies[i].length, e + 8)
    dir.writeUInt32LE(offset, e + 12)
    offset += bodies[i].length
  })
  return Buffer.concat([dir, ...bodies])
}

async function main() {
  const core = process.env.PLAYWRIGHT_CORE
  if (!core) throw new Error('PLAYWRIGHT_CORE manquante (chemin de playwright-core, installé hors du dépôt)')
  const { chromium } = await import(pathToFileURL(join(core, 'index.mjs')).href)
  const svg = readFileSync(TILE, 'utf8')
  const browser = await chromium.launch()
  try {
    const page = await browser.newPage()
    const render = async (size) => {
      const url = `data:image/svg+xml;base64,${Buffer.from(squareTile(svg, size)).toString('base64')}`
      const data = await page.evaluate(async ({ url, size }) => {
        const img = new Image(size, size)
        img.src = url
        await img.decode()
        const canvas = document.createElement('canvas')
        canvas.width = size
        canvas.height = size
        const ctx = canvas.getContext('2d')
        ctx.drawImage(img, 0, 0, size, size)
        return Array.from(ctx.getImageData(0, 0, size, size).data)
      }, { url, size })
      return { size, rgba: Uint8Array.from(data) }
    }
    const ico = encodeIco([await render(16), await render(32), await render(48)])
    const apple = await render(180)
    const png = encodePng(apple.size, apple.rgba)
    const files = { 'favicon.ico': ico, 'apple-touch-icon.png': png }
    for (const [name, buf] of Object.entries(files)) {
      writeFileSync(join(PUBLIC, name), buf)
      if (process.argv.includes('--base64')) console.log(`${name} ${buf.toString('base64')}`)
    }
  } finally {
    await browser.close()
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) await main()
