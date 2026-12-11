// Contrastes WCAG AA des jetons de thème PALMI (app/assets/css/main.css), dans les deux thèmes : 4,5:1 pour
// le texte, 3:1 pour l'anneau de focus, les contrôles et les repères (issues #118, #119, #120, #126, #157,
// spec #166). Les paires interdites du brandbook sont vérifiées en échec.
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

const root = fileURLToPath(new URL('../..', import.meta.url))
const css = readFileSync(join(root, 'app/assets/css/main.css'), 'utf8')

/** Déclarations `--nom: valeur;` du premier bloc qui commence par `selector {`. */
function block(selector: string): Record<string, string> {
  const start = css.indexOf(`\n${selector} {`)
  expect(start, selector).toBeGreaterThanOrEqual(0)
  const body = css.slice(start, css.indexOf('\n}', start))
  return Object.fromEntries([...body.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map((m) => [m[1], m[2]!.trim()]))
}

const light = block(':root')
const themes: Record<string, Record<string, string>> = { clair: light, sombre: { ...light, ...block('.dark') } }

/** Luminance relative d'une valeur `#rrggbb`, `#fff` ou `oklch(L C h)`, en résolvant `var(--x)`. */
function luminance(theme: Record<string, string>, value: string): number {
  const ref = /^var\((--[\w-]+)\)$/.exec(value)
  if (ref) return luminance(theme, theme[ref[1]!]!)
  let rgb: number[]
  const ok = /^oklch\(([\d.]+) ([\d.]+) ([\d.]+)\)$/.exec(value)
  if (ok) {
    const [L, C, h] = ok.slice(1).map(Number) as [number, number, number]
    const a = C * Math.cos((h * Math.PI) / 180)
    const b = C * Math.sin((h * Math.PI) / 180)
    const l = (L + 0.3963377774 * a + 0.2158037573 * b) ** 3
    const m = (L - 0.1055613458 * a - 0.0638541728 * b) ** 3
    const s = (L - 0.0894841775 * a - 1.291485548 * b) ** 3
    rgb = [
      4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
      -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
      -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
    ].map((c) => Math.min(1, Math.max(0, c)))
  } else {
    const hex = /^#([\da-f]{3}|[\da-f]{6})$/i.exec(value)
    expect(hex, `couleur non reconnue : ${value}`).not.toBeNull()
    const digits = hex![1]!.length === 3 ? [...hex![1]!].map((d) => d + d) : hex![1]!.match(/../g)!
    rgb = digits.map((d) => parseInt(d, 16) / 255).map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
  }
  return 0.2126 * rgb[0]! + 0.7152 * rgb[1]! + 0.0722 * rgb[2]!
}

function contrast(theme: Record<string, string>, fg: string, bg: string): number {
  const [a, b] = [luminance(theme, theme[fg]!), luminance(theme, theme[bg]!)]
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
}

const TEXT: [string, string[]][] = [
  ['--text', ['--bg', '--surface', '--surface-2']],
  ['--text-2', ['--bg', '--surface', '--surface-2']],
  ['--text-3', ['--bg', '--surface', '--surface-2']],
  ['--accent-strong', ['--bg', '--surface', '--surface-2', '--accent-soft']],
  ['--accent-ink', ['--accent', '--accent-strong']],
  ['--err-ink', ['--err']],
  // `--bg` : message d'erreur sous un champ de la connexion (`rmm-field-error`, #125).
  ['--err', ['--bg', '--surface', '--err-soft']],
  ['--ok', ['--surface', '--ok-soft']],
  ['--warn', ['--surface', '--warn-soft']],
  ['--info', ['--surface', '--info-soft']],
  ['--neutral', ['--surface', '--neutral-soft']],
  // Barre latérale aubergine.
  ['--side-text', ['--side-bg', '--side-active']],
  ['--side-active-text', ['--side-active']],
  ['--side-text-2', ['--side-bg']],
  // Compteur de la barre latérale : texte aubergine sur le repère viseur clair.
  ['--side-bg', ['--side-mark']],
  // Barres sombres (terminal, bureau à distance, sortie d'exécution, blocs de code).
  ['--term-text', ['--term-bg', '--term-surface', '--term-surface-2']],
  ['--term-text-2', ['--term-bg', '--term-surface']],
  ['--term-text-3', ['--term-bg', '--term-surface']],
  ['--term-ok', ['--term-bg', '--term-surface']],
  ['--term-warn', ['--term-bg', '--term-surface']],
  ['--term-err', ['--term-bg', '--term-surface']],
  ['--term-accent', ['--term-bg', '--term-surface']],
  ['--term-accent-ink', ['--term-accent']],
]

/** Éléments graphiques à 3:1 au moins (WCAG 1.4.11). */
const GRAPHIC: [string, string[]][] = [
  ['--focus', ['--bg', '--surface', '--surface-2']],
  // Repère de la page active et anneau de focus dans la barre latérale (`.rmm-side`).
  ['--side-mark', ['--side-bg', '--side-active']],
  // Interrupteur (#157) : la piste éteinte se détache de la carte et du fond, le curseur (`--ui-bg`, soit
  // `--bg`) se détache de la piste, éteinte comme allumée.
  ['--control-off', ['--surface', '--bg', '--surface-2']],
  ['--bg', ['--control-off', '--accent']],
]

const ANSI = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white'].flatMap((c) => [`--ansi-${c}`, `--ansi-bright-${c}`])

describe('jetons de thème', () => {
  for (const [name, theme] of Object.entries(themes)) {
    for (const [fg, bgs] of TEXT) {
      for (const bg of bgs) {
        it(`${name} : texte ${fg} sur ${bg} à 4,5:1 au moins`, () => {
          expect(contrast(theme, fg, bg)).toBeGreaterThanOrEqual(4.5)
        })
      }
    }
    for (const [fg, bgs] of GRAPHIC) {
      for (const bg of bgs) {
        it(`${name} : élément graphique ${fg} sur ${bg} à 3:1 au moins`, () => {
          expect(contrast(theme, fg, bg)).toBeGreaterThanOrEqual(3)
        })
      }
    }
    it(`${name} : les 16 couleurs ANSI du terminal à 4,5:1 au moins sur --term-bg`, () => {
      for (const color of ANSI) {
        expect(theme[color], color).toBeDefined()
        expect(contrast(theme, color, '--term-bg'), color).toBeGreaterThanOrEqual(4.5)
      }
    })
  }

  // Paires interdites du brandbook (Couleurs, Réglementation) : elles échouent, d'où le repère `--side-mark`
  // et l'anneau `.rmm-side` sur l'aubergine.
  it('clair : viseur sur aubergine reste sous 3:1 (paire interdite)', () => {
    expect(contrast(themes.clair!, '--accent', '--side-bg')).toBeLessThan(3)
  })
  it('clair : viseur clair sur le fond clair reste sous 3:1 (paire interdite)', () => {
    expect(contrast({ ...themes.clair!, '--x': '#ECEBFF' }, '--side-mark', '--x')).toBeLessThan(3)
  })
  it('la barre latérale passe l’anneau de focus en viseur clair', () => {
    expect(css).toMatch(/\.rmm-side \{\s*--focus: var\(--side-mark\);/)
  })

  // Avatars d'initiales colorés de la page Utilisateurs (#125) : chaque teinte, dans les deux thèmes, garde
  // ses initiales lisibles, et le fond sombre reste sombre (version sombre, comme la barre latérale).
  for (const [name, theme] of Object.entries(themes)) {
    it(`${name} : initiales des avatars colorés à 4,5:1 au moins, quelle que soit la teinte`, () => {
      for (let hue = 0; hue < 360; hue += 5) {
        const bg = luminance(theme, `oklch(${theme['--avatar-bg-lc']} ${hue})`)
        const ink = luminance(theme, `oklch(${theme['--avatar-ink-lc']} ${hue})`)
        expect((Math.max(bg, ink) + 0.05) / (Math.min(bg, ink) + 0.05), `teinte ${hue}`).toBeGreaterThanOrEqual(4.5)
      }
    })
  }

  it('les avatars colorés prennent une version sombre sous .dark', () => {
    expect(block('.dark')['--avatar-bg-lc']).toBeDefined()
    expect(luminance(themes.sombre!, `oklch(${themes.sombre!['--avatar-bg-lc']} 120)`)).toBeLessThan(0.1)
    expect(css).toMatch(/\.rmm-avatar \{\s*background: oklch\(var\(--avatar-bg-lc\) var\(--avatar-hue, 258\)\);\s*color: oklch\(var\(--avatar-ink-lc\) var\(--avatar-hue, 258\)\);/)
  })

  it('le bouton danger prend son texte dans --err-ink', () => {
    expect(css).toMatch(/\.rmm-btn--danger \{[^}]*color: var\(--err-ink\);/)
  })

  it('les boutons, liens et éléments focalisables ont un focus clavier visible', () => {
    expect(css).toMatch(/:where\(a, button,[^{]*\):focus-visible \{\s*outline: 2px solid var\(--focus\);/)
  })
})

function files(dir: string, ext: RegExp): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    return statSync(path).isDirectory() ? files(path, ext) : ext.test(name) ? [path] : []
  })
}

describe('usage des jetons dans la console', () => {
  it('tout texte bleu passe par --accent-strong et aucun texte blanc n’est posé en dur', () => {
    const offenders = files(join(root, 'app'), /\.(vue|ts)$/).filter((f) =>
      /text-\(--accent\)|text-white/.test(readFileSync(f, 'utf8')),
    )
    expect(offenders).toEqual([])
  })

  it('la barre latérale ne pose pas le viseur sur l’aubergine (paire interdite)', () => {
    for (const file of ['app/components/SidebarNav.vue', 'app/components/SidebarDrawer.vue']) {
      expect(readFileSync(join(root, file), 'utf8'), file).not.toMatch(/(bg|text|border)-\(--accent\)/)
    }
  })
})
