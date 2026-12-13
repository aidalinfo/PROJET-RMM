// Marque PALMI dans la console, lot 2 de la refonte (spec #166, § 3 ; #123, #127) : logos et favicon copiés
// du kit sans retouche, icônes d'onglet produites par scripts/brand-icons.mjs en carré plein, nom affiché,
// titre d'onglet « {titre} · PALMI » posé une seule fois, « hub » qui n'est plus le logo, contrastes du logo.
import { readdirSync, readFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'
import { inflateSync } from 'node:zlib'

import { describe, expect, it } from 'vitest'

import { pageTitle } from '~/utils/page-title'

import { PRODUCT_NAME } from '../../shared/brand'
import { loadConfig } from '../../server/lib/config'
import en from '../../i18n/locales/en.json'
import fr from '../../i18n/locales/fr.json'

const root = fileURLToPath(new URL('../..', import.meta.url))
const kit = fileURLToPath(new URL('../../../../brand/palmi-v0.2/', import.meta.url))
const read = (path: string) => readFileSync(join(root, path), 'utf8')
const bytes = (path: string) => readFileSync(join(root, path))

/** Aubergine du kit : fond de la tuile et de la barre latérale claire. */
const AUBERGINE = [0x2b, 0x0e, 0x34]

describe('logos et favicon du kit, copiés tels quels', () => {
  it.each([
    ['public/brand/PALMI_logo_couleur.svg', 'logos/svg/PALMI_logo_couleur.svg'],
    ['public/brand/PALMI_logo_inverse.svg', 'logos/svg/PALMI_logo_inverse.svg'],
    ['public/brand/PALMI_symbole_aubergine.svg', 'logos/svg/PALMI_symbole_aubergine.svg'],
    ['public/favicon.svg', 'favicons/favicon.svg'],
  ])('%s = kit %s, octet pour octet', (copy, source) => {
    expect(bytes(copy).equals(readFileSync(join(kit, source)))).toBe(true)
  })

  it('tête de page : favicon SVG, ICO 16/32/48, icône Apple de 180 px, sans manifeste', () => {
    const config = read('nuxt.config.ts')
    expect(config).toContain("{ rel: 'icon', type: 'image/svg+xml', href: '/favicon.svg' }")
    expect(config).toContain("{ rel: 'icon', href: '/favicon.ico', sizes: '16x16 32x32 48x48' }")
    expect(config).toContain("{ rel: 'apple-touch-icon', href: '/apple-touch-icon.png', sizes: '180x180' }")
    expect(config).not.toMatch(/rel: 'manifest'/)
    expect(readdirSync(join(root, 'public')).filter((f) => /manifest/.test(f))).toEqual([])
  })
})

describe('icônes d’onglet produites depuis PALMI_tuile_aubergine.svg', () => {
  it('favicon.ico : trois images BMP 32 bits de 16, 32 et 48 px, en carré plein', () => {
    const ico = bytes('public/favicon.ico')
    expect([ico.readUInt16LE(0), ico.readUInt16LE(2), ico.readUInt16LE(4)]).toEqual([0, 1, 3])
    const sizes: number[] = []
    for (let i = 0; i < 3; i++) {
      const entry = 6 + 16 * i
      const size = ico.readUInt8(entry)
      sizes.push(size)
      expect(ico.readUInt8(entry + 1)).toBe(size)
      expect(ico.readUInt16LE(entry + 6)).toBe(32)
      const offset = ico.readUInt32LE(entry + 12)
      // BITMAPINFOHEADER, hauteur doublée (image puis masque), 32 bits.
      expect(ico.readUInt32LE(offset)).toBe(40)
      expect([ico.readInt32LE(offset + 4), ico.readInt32LE(offset + 8), ico.readUInt16LE(offset + 14)]).toEqual([size, size * 2, 32])
      // Les quatre coins sont aubergine et opaques : pas de coins arrondis transparents (BGRA).
      const pixel = (x: number, y: number) => {
        const p = offset + 40 + ((size - 1 - y) * size + x) * 4
        return [ico[p + 2], ico[p + 1], ico[p], ico[p + 3]]
      }
      for (const [x, y] of [[0, 0], [size - 1, 0], [0, size - 1], [size - 1, size - 1]] as const) {
        expect(pixel(x, y), `${size} px (${x}, ${y})`).toEqual([...AUBERGINE, 255])
      }
    }
    expect(sizes).toEqual([16, 32, 48])
  })

  it('apple-touch-icon.png : 180 × 180, RGB opaque, coins aubergine, « p » lavande', () => {
    const png = bytes('public/apple-touch-icon.png')
    expect(png.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))).toBe(true)
    expect(png.toString('ascii', 12, 16)).toBe('IHDR')
    const [width, height, depth, colorType] = [png.readUInt32BE(16), png.readUInt32BE(20), png[24], png[25]]
    expect([width, height, depth, colorType]).toEqual([180, 180, 8, 2])
    const rgb = decodeRgbPng(png, width)
    const pixel = (x: number, y: number) => [...rgb.subarray((y * width + x) * 3, (y * width + x) * 3 + 3)]
    for (const [x, y] of [[0, 0], [179, 0], [0, 179], [179, 179]] as const) expect(pixel(x, y), `(${x}, ${y})`).toEqual(AUBERGINE)
    // Le « p » lavande (#ECEBFF) et les coins viseur clair (#8C97FF) sont bien dessinés.
    let lavande = 0
    let viseur = 0
    for (let i = 0; i < rgb.length; i += 3) {
      if (rgb[i]! > 0xe0 && rgb[i + 2]! > 0xf0) lavande++
      if (Math.abs(rgb[i]! - 0x8c) < 6 && Math.abs(rgb[i + 1]! - 0x97) < 6 && rgb[i + 2]! > 0xf0) viseur++
    }
    expect(lavande).toBeGreaterThan(500)
    expect(viseur).toBeGreaterThan(300)
  })

  it('le script part de la tuile du kit et la remplit en carré', () => {
    const script = read('scripts/brand-icons.mjs')
    expect(script).toContain("brand/palmi-v0.2/logos/svg/PALMI_tuile_aubergine.svg")
    expect(script).toMatch(/<rect id="tuile" x="0" y="0" width="100" height="100"/)
  })
})

describe('nom affiché « PALMI »', () => {
  it('une seule valeur : app.name (FR, EN), Better Auth, TOTP, MCP, widget de retours', () => {
    expect(PRODUCT_NAME).toBe('PALMI')
    expect(fr.app.name).toBe(PRODUCT_NAME)
    expect(en.app.name).toBe(PRODUCT_NAME)
    expect(read('server/lib/auth.ts')).toMatch(/export const APP_NAME = PRODUCT_NAME\n/)
    expect(read('app/utils/feedback.ts')).toContain('app: { name: PRODUCT_NAME,')
  })

  it('expéditeur par défaut : « PALMI <no-reply@hôte> », hôte tiré de l’URL de base configurée', () => {
    const env = { DATABASE_URL: 'postgres://x', BETTER_AUTH_URL: 'https://console.example.test/', BETTER_AUTH_SECRET: 'x'.repeat(32) }
    expect(loadConfig(env).mailFrom).toBe('PALMI <no-reply@console.example.test>')
    expect(loadConfig({ ...env, SMTP_FROM: 'Parc <parc@example.test>' }).mailFrom).toBe('Parc <parc@example.test>')
  })

  it('texte MCP « sur PALMI », plus de tagline ni de « RMM » affiché comme nom', () => {
    expect(fr.mcp.agents.server.description).toContain('sur PALMI.')
    expect(en.mcp.agents.server.description).toContain('to PALMI.')
    expect('tagline' in fr.app || 'tagline' in en.app).toBe(false)
    expect(JSON.stringify(fr)).not.toMatch(/\ble RMM\b|Console RMM/)
    expect(JSON.stringify(en)).not.toMatch(/\bthe RMM\b|RMM console/)
  })

  it('aucune adresse publique de la marque en dur dans la console', () => {
    for (const file of sources(['app', 'server', 'shared'])) {
      expect(read(file), file).not.toMatch(/palmi-project\.org|pulsemyit\.fr/)
    }
  })
})

describe('titre d’onglet « {titre} · PALMI »', () => {
  it('titre de page suivi du nom, ou le nom seul', () => {
    expect(pageTitle('Appareils', 'PALMI')).toBe('Appareils · PALMI')
    expect(pageTitle(undefined, 'PALMI')).toBe('PALMI')
    expect(pageTitle('', 'PALMI')).toBe('PALMI')
  })

  it('posé une fois à la racine (app.vue), repris par la page d’erreur, retiré de la coque', () => {
    expect(read('app/app.vue')).toContain('useTitleTemplate()')
    // Nuxt rend error.vue à la place de app.vue : elle reprend le même composable.
    expect(read('app/error.vue')).toContain('useTitleTemplate()')
    expect(read('app/layouts/default.vue')).not.toContain('titleTemplate')
    const withTemplate = sources(['app']).filter((file) => read(file).includes('titleTemplate'))
    expect(withTemplate).toEqual(['app/utils/page-title.ts'])
  })
})

describe('logo PALMI à la place du carré « hub » (#127)', () => {
  it('AppLogo : images du kit avec le nom (« PALMI ») pour texte alternatif, sans icône ni tagline', () => {
    const logo = read('app/components/AppLogo.vue')
    expect(logo).not.toMatch(/RmmIcon|hub|tagline/)
    expect(logo).toContain('src="/brand/PALMI_logo_inverse.svg"')
    expect(logo).toContain('src="/brand/PALMI_logo_couleur.svg"')
    expect(logo.match(/:alt="\$t\('app\.name'\)"/g)).toHaveLength(3)
  })

  it('barre latérale : logo inversé, plus de ligne « Administration du parc »', () => {
    const layout = read('app/layouts/default.vue')
    expect(layout).toContain('<AppLogo inverted />')
    expect(layout).not.toContain('app.tagline')
  })

  it('« hub » ne sert plus qu’aux agents IA et au MCP', () => {
    const HUB = /RmmIcon name="hub"|icon(?:="|: ')hub['"]|: 'hub',/
    const users = sources(['app']).filter((file) => HUB.test(read(file))).sort()
    expect(users).toEqual([
      'app/components/AiAccessCard.vue',
      'app/components/ExecutionAiOrigin.vue',
      'app/components/SettingsShell.vue',
      'app/pages/ai-actions/[id].vue',
      'app/pages/audit.vue',
      'app/pages/server/index.vue',
      'app/pages/settings/ai-agents.vue',
    ])
  })
})

describe('contrastes du logo (WCAG 1.4.11, 3:1 au moins)', () => {
  const css = read('app/assets/css/main.css')
  const block = (selector: string) => {
    const start = css.indexOf(`\n${selector} {`)
    const body = css.slice(start, css.indexOf('\n}', start))
    return Object.fromEntries([...body.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map((m) => [m[1]!, m[2]!.trim()]))
  }
  const light = block(':root')
  const dark = { ...light, ...block('.dark') }
  const fills = (file: string) => [...new Set([...read(file).matchAll(/fill="(#[\da-f]{6})"/gi)].map((m) => m[1]!.toLowerCase()))]

  it('logo inversé sur l’aubergine de la barre latérale, en clair et en sombre', () => {
    const inverse = fills('public/brand/PALMI_logo_inverse.svg')
    expect(inverse.sort()).toEqual(['#8c97ff', '#ecebff'])
    // Paire interdite du brandbook : le viseur #3B4FE0 sur l'aubergine.
    expect(inverse).not.toContain('#3b4fe0')
    for (const bg of [light['--side-bg']!, dark['--side-bg']!]) {
      for (const fg of inverse) expect(contrast(fg, bg), `${fg} sur ${bg}`).toBeGreaterThanOrEqual(4.5)
    }
  })

  it('logo couleur sur le fond clair, logo inversé sur le fond sombre', () => {
    for (const fg of fills('public/brand/PALMI_logo_couleur.svg')) {
      expect(contrast(fg, light['--bg']!), `${fg} sur ${light['--bg']}`).toBeGreaterThanOrEqual(4.5)
      expect(contrast(fg, light['--surface']!), `${fg} sur ${light['--surface']}`).toBeGreaterThanOrEqual(4.5)
    }
    for (const fg of fills('public/brand/PALMI_logo_inverse.svg')) {
      expect(contrast(fg, dark['--bg']!), `${fg} sur ${dark['--bg']}`).toBeGreaterThanOrEqual(4.5)
    }
  })
})

/** Fichiers .vue et .ts sous les dossiers donnés, chemins relatifs à la console. */
function sources(dirs: string[]): string[] {
  const out: string[] = []
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name)
      if (entry.isDirectory()) walk(path)
      else if (/\.(vue|ts)$/.test(entry.name)) out.push(relative(root, path))
    }
  }
  for (const dir of dirs) walk(join(root, dir))
  return out
}

function luminance(hex: string): number {
  const [r, g, b] = hex.slice(1).match(/../g)!.map((d) => parseInt(d, 16) / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)) as [number, number, number]
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

function contrast(a: string, b: string): number {
  const [la, lb] = [luminance(a), luminance(b)]
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05)
}

/** Pixels d'un PNG RGB 8 bits non entrelacé (les cinq filtres de ligne). */
function decodeRgbPng(png: Buffer, width: number): Uint8Array {
  const idat: Buffer[] = []
  for (let p = 8; p < png.length;) {
    const length = png.readUInt32BE(p)
    if (png.toString('ascii', p + 4, p + 8) === 'IDAT') idat.push(png.subarray(p + 8, p + 8 + length))
    p += 12 + length
  }
  const raw = inflateSync(Buffer.concat(idat))
  const stride = width * 3
  const rows = raw.length / (stride + 1)
  const out = new Uint8Array(rows * stride)
  for (let y = 0; y < rows; y++) {
    const filter = raw[y * (stride + 1)]
    for (let x = 0; x < stride; x++) {
      const value = raw[y * (stride + 1) + 1 + x]!
      const a = x >= 3 ? out[y * stride + x - 3]! : 0
      const b = y > 0 ? out[(y - 1) * stride + x]! : 0
      const c = x >= 3 && y > 0 ? out[(y - 1) * stride + x - 3]! : 0
      const pa = Math.abs(b - c)
      const pb = Math.abs(a - c)
      const pc = Math.abs(a + b - 2 * c)
      const predictor = [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter!]!
      out[y * stride + x] = (value + predictor) & 0xff
    }
  }
  return out
}
