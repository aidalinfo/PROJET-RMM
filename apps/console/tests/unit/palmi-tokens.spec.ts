// Une seule source pour les couleurs de la console (spec #166, lot 1) : chaque rôle de
// app/assets/css/main.css porte, en clair et en sombre, la valeur du kit PALMI
// (brand/palmi-v0.2/design-tokens/palmi.tokens.json, v0.2.1). Un bleu, un texte ou un statut qui diverge du kit
// fait échouer ce test. Les couleurs en dur hors de la feuille de jetons sont refusées.
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

const root = fileURLToPath(new URL('../..', import.meta.url))
const css = readFileSync(join(root, 'app/assets/css/main.css'), 'utf8')
const kit = JSON.parse(readFileSync(join(root, '../../brand/palmi-v0.2/design-tokens/palmi.tokens.json'), 'utf8'))

/** Déclarations `--nom: valeur;` du premier bloc qui commence par `selector {`. */
function block(selector: string): Record<string, string> {
  const start = css.indexOf(`\n${selector} {`)
  expect(start, selector).toBeGreaterThanOrEqual(0)
  const body = css.slice(start, css.indexOf('\n}', start))
  return Object.fromEntries([...body.matchAll(/^\s*(--[\w-]+):\s*([^;]+);/gm)].map((m) => [m[1], m[2]!.trim()]))
}

const light = block(':root')
const themes = { clair: light, sombre: { ...light, ...block('.dark') } }

/** Valeur `$value` d'un jeton du kit, par son chemin (`theme.clair.fond`). */
function token(path: string): string {
  const node = path.split('.').reduce<Record<string, unknown> | undefined>((o, k) => o?.[k] as Record<string, unknown> | undefined, kit)
  expect(node, path).toBeDefined()
  return String(node!.$value)
}

/** Rôle de la console → jeton du thème du kit. */
const ROLES: Record<string, string> = {
  '--bg': 'fond',
  '--surface': 'surface',
  '--surface-2': 'surface-2',
  '--border': 'bordure',
  '--border-strong': 'bordure-forte',
  '--control-off': 'controle-eteint',
  '--text': 'texte',
  '--text-2': 'texte-2',
  '--text-3': 'texte-3',
  '--accent': 'primaire',
  '--accent-strong': 'primaire-fort',
  '--accent-ink': 'sur-primaire',
  '--accent-soft': 'primaire-doux',
  '--focus': 'focus',
  '--side-bg': 'lateral-fond',
  '--side-text': 'lateral-texte',
  '--side-active-text': 'lateral-texte',
  '--side-text-2': 'lateral-texte-2',
  '--side-active': 'lateral-actif',
  '--side-mark': 'lateral-repere',
  '--side-border': 'lateral-fond',
  '--term-bg': 'terminal-fond',
  '--ok': 'statut-succes',
  '--ok-soft': 'statut-succes-doux',
  '--warn': 'statut-attention',
  '--warn-soft': 'statut-attention-doux',
  '--err': 'statut-erreur',
  '--err-soft': 'statut-erreur-doux',
  '--err-ink': 'sur-primaire',
  '--info': 'statut-info',
  '--info-soft': 'statut-info-doux',
  '--neutral': 'statut-neutre',
  '--neutral-soft': 'statut-neutre-doux',
  '--shadow-sm': 'ombre.1',
  '--shadow': 'ombre.2',
  '--shadow-lg': 'ombre.3',
}

/** Barres sombres : alias du thème sombre du kit, identiques dans les deux thèmes de la console. */
const TERM: Record<string, string> = {
  '--term-surface': 'surface',
  '--term-surface-2': 'surface-2',
  '--term-border': 'bordure',
  '--term-text': 'texte',
  '--term-text-2': 'texte-2',
  '--term-text-3': 'texte-3',
  '--term-accent': 'primaire',
  '--term-accent-ink': 'sur-primaire',
  '--term-ok': 'statut-succes',
  '--term-warn': 'statut-attention',
  '--term-err': 'statut-erreur',
}

const ANSI: Record<string, string> = Object.fromEntries(
  ['black:noir', 'red:rouge', 'green:vert', 'yellow:jaune', 'blue:bleu', 'magenta:magenta', 'cyan:cyan', 'white:blanc'].flatMap(
    (pair) => {
      const [en, fr] = pair.split(':') as [string, string]
      return [
        [`--ansi-${en}`, fr],
        [`--ansi-bright-${en}`, `${fr}-vif`],
      ]
    },
  ),
)

const norm = (v: string) => v.replace(/\s+/g, ' ').replace(/^#([\da-f]{6})$/i, (_, h: string) => `#${h.toUpperCase()}`)

describe('jetons PALMI : une seule source', () => {
  for (const [name, theme] of Object.entries(themes)) {
    for (const [role, key] of Object.entries(ROLES)) {
      it(`${name} : ${role} vaut theme.${name}.${key} du kit`, () => {
        expect(theme[role], role).toBeDefined()
        expect(norm(theme[role]!)).toBe(norm(token(`theme.${name}.${key}`)))
      })
    }
    for (const [role, key] of Object.entries(TERM)) {
      it(`${name} : ${role} vaut theme.sombre.${key} du kit`, () => {
        expect(norm(theme[role]!)).toBe(norm(token(`theme.sombre.${key}`)))
      })
    }
    for (const [role, key] of Object.entries(ANSI)) {
      it(`${name} : ${role} vaut terminal.ansi.${key} du kit`, () => {
        expect(norm(theme[role]!)).toBe(norm(token(`terminal.ansi.${key}`)))
      })
    }
  }

  it('mouvement : trois durées et une courbe du kit, à 0 si « réduire les animations »', () => {
    expect(light['--duration-fast']).toBe(token('mouvement.rapide'))
    expect(light['--duration-base']).toBe(token('mouvement.base'))
    expect(light['--duration-slow']).toBe(token('mouvement.lent'))
    const numbers = (v: string) => (v.match(/[\d.]+/g) ?? []).map(Number)
    expect(numbers(light['--ease']!)).toEqual(numbers(token('mouvement.courbe')))
    expect(css).toMatch(/@media \(prefers-reduced-motion: reduce\) \{\s*:root \{\s*--duration-fast: 0ms;\s*--duration-base: 0ms;\s*--duration-slow: 0ms;/)
  })

  it('la barre latérale fait 240 px (brandbook, Navigation)', () => {
    expect(light['--sidebar']).toBe('240px')
    expect(readFileSync(join(root, 'app/components/SidebarDrawer.vue'), 'utf8')).toContain('w-(--sidebar)')
  })
})

function files(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name)
    return statSync(path).isDirectory() ? files(path) : /\.(vue|ts)$/.test(name) ? [path] : []
  })
}

// Couleurs écrites en dur hors de main.css : seules exceptions, le panneau animé de la connexion, remplacé au
// lot 3 de la spec #166 (panneau de marque sans animation), et le fond transparent du terminal xterm.
const ALLOWED = ['app/components/AuthHero.client.vue', 'app/utils/auth-hero.ts']

describe('aucune couleur en dur dans la console', () => {
  it('ni oklch(), ni rgb(), ni code hexadécimal de couleur dans app/', () => {
    const offenders: string[] = []
    for (const file of files(join(root, 'app'))) {
      const rel = file.slice(root.length)
      if (ALLOWED.includes(rel)) continue
      // Commentaires retirés : les numéros d'issue (`#125`) ne sont pas des couleurs.
      const code = readFileSync(file, 'utf8')
        .replace(/<!--[\s\S]*?-->/g, '')
        .replace(/\/\*[\s\S]*?\*\//g, '')
        .replace(/(^|[^:'"`])\/\/.*$/gm, '$1')
        .replace(/'#00000000'/g, '')
      for (const m of code.matchAll(/oklch\(|rgba?\(|#(?:[\da-f]{8}|[\da-f]{6}|[\da-f]{3})\b(?![\w-])/gi)) {
        offenders.push(`${rel} : ${m[0]}`)
      }
    }
    expect(offenders).toEqual([])
  })
})
