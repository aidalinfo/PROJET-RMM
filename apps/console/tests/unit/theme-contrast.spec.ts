// Contrastes WCAG AA des jetons de thème (app/assets/css/main.css), dans les deux thèmes : 4,5:1 pour le
// texte, 3:1 pour l'anneau de focus (issues #118, #119, #120, #126). Bleu de la marque unique dans
// l'onglet (#123 ; les courriels sont traités avec #138).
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
  ['--accent-ink', ['--accent']],
  ['--err-ink', ['--err']],
  // `--bg` : message d'erreur sous un champ de la connexion (`rmm-field-error`, #125).
  ['--err', ['--bg', '--surface', '--err-soft']],
  ['--ok', ['--surface', '--ok-soft']],
  ['--warn', ['--surface', '--warn-soft']],
]

describe('jetons de thème', () => {
  for (const [name, theme] of Object.entries(themes)) {
    for (const [fg, bgs] of TEXT) {
      for (const bg of bgs) {
        it(`${name} : texte ${fg} sur ${bg} à 4,5:1 au moins`, () => {
          expect(contrast(theme, fg, bg)).toBeGreaterThanOrEqual(4.5)
        })
      }
    }
    for (const bg of ['--bg', '--surface', '--surface-2', '--side-bg']) {
      it(`${name} : anneau de focus --accent sur ${bg} à 3:1 au moins`, () => {
        expect(contrast(theme, '--accent', bg)).toBeGreaterThanOrEqual(3)
      })
    }
  }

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
    expect(css).toMatch(/:where\(a, button,[^{]*\):focus-visible \{\s*outline: 2px solid var\(--accent\);/)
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

  it('le favicon porte le bleu de la marque #156CDD, et lui seul', () => {
    const favicon = readFileSync(join(root, 'public/favicon.svg'), 'utf8')
    expect(favicon).toContain('#156cdd')
    expect(favicon).not.toMatch(/#2f5bd8/i)
  })
})
