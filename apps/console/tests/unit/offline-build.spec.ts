// La construction de la console (`nuxt build`, image rmm-console) ne dépend d'aucun service tiers :
// polices et icônes viennent du dépôt ou des paquets installés. Ce test refuse toute configuration qui
// réintroduirait un fournisseur distant (Google Fonts, Bunny, Fontshare, API Iconify…). La preuve à
// l'exécution est l'étape `RUN --network=none` de build/console/Dockerfile.
import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { beforeAll, describe, expect, it } from 'vitest'

const root = fileURLToPath(new URL('../..', import.meta.url))

type FontFamily = { name: string; provider?: string; weights?: Array<number | string> }
type Config = {
  modules?: string[]
  fonts?: { provider?: string; providers?: Record<string, unknown>; families?: FontFamily[] }
  icon?: {
    provider?: string
    fallbackToApi?: boolean
    serverBundle?: { collections?: string[]; remote?: unknown } | string
    clientBundle?: { scan?: unknown }
  }
}

let config: Config

beforeAll(async () => {
  // nuxt.config.ts appelle la fonction globale `defineNuxtConfig` fournie par Nuxt au chargement.
  ;(globalThis as { defineNuxtConfig?: (c: Config) => Config }).defineNuxtConfig = (c) => c
  config = (await import('../../nuxt.config')).default as unknown as Config
})

// Graisses du brandbook PALMI (Typographie : trois graisses, 400 pour lire, 500 pour les libellés, 600 pour
// les titres) ; Geist Mono en 400 et 500.
const EXPECTED: Record<string, number[]> = { 'Geist': [400, 500, 600], 'Geist Mono': [400, 500] }

describe('polices sans service tiers', () => {
  it('seul le fournisseur local est actif', () => {
    expect(config.fonts?.provider).toBe('local')
    for (const family of config.fonts?.families ?? []) {
      expect(family.provider, family.name).toBe('local')
    }
  })

  it('Geist et Geist Mono gardent les graisses de la maquette', () => {
    const families = Object.fromEntries((config.fonts?.families ?? []).map((f) => [f.name, (f.weights ?? []).map(Number)]))
    expect(families).toEqual(EXPECTED)
  })

  it('build/console/check-fonts.mjs attend les mêmes graisses que nuxt.config.ts', () => {
    // Le script tourne dans l'image rmm-console (build/console/Dockerfile) : un décalage n'y serait vu
    // qu'à la construction de l'image. On lit sa constante `EXPECTED` sans exécuter le script.
    const script = readFileSync(`${root}../../build/console/check-fonts.mjs`, 'utf8')
    const literal = script.match(/^const EXPECTED = (\{.*\})$/m)?.[1]
    expect(literal, 'constante EXPECTED de check-fonts.mjs').toBeDefined()
    expect(JSON.parse((literal ?? '').replaceAll("'", '"'))).toEqual(EXPECTED)
  })

  it('chaque graisse a son fichier woff2 dans public/fonts', () => {
    for (const [name, weights] of Object.entries(EXPECTED)) {
      for (const weight of weights) {
        // Convention du fournisseur local de @nuxt/fonts : `<famille sans espace>-<graisse>.woff2`.
        const path = `${root}public/fonts/${name.replace(/\s+/g, '')}-${weight}.woff2`
        expect(existsSync(path), path).toBe(true)
        expect(readFileSync(path).subarray(0, 4).toString('latin1'), path).toBe('wOF2')
      }
    }
    expect(existsSync(`${root}public/fonts/OFL-Geist.txt`)).toBe(true)
  })

  it('aucun nom de fournisseur distant dans la configuration', () => {
    const source = readFileSync(`${root}nuxt.config.ts`, 'utf8')
    expect(source).not.toMatch(/provider:\s*['"](?:google|googleicons|bunny|fontshare|fontsource|adobe|npm)['"]/)
    expect(source).not.toMatch(/fonts\.googleapis|fonts\.gstatic|api\.iconify\.design|jsdelivr|unpkg/)
  })
})

describe('icônes sans service tiers', () => {
  it('collections servies par la console, sans repli sur l’API Iconify', () => {
    expect(config.icon?.provider).toBe('server')
    expect(config.icon?.fallbackToApi).toBe(false)
    const bundle = config.icon?.serverBundle
    expect(typeof bundle).toBe('object')
    const { collections = [], remote } = bundle as { collections?: string[]; remote?: unknown }
    expect(remote ?? false).toBe(false)
    expect(collections.length).toBeGreaterThan(0)
    // Chaque collection doit être installée (paquet @iconify-json/<nom> en dépendance) : une collection
    // absente serait cherchée ailleurs.
    const pkg = JSON.parse(readFileSync(`${root}package.json`, 'utf8')) as { dependencies?: Record<string, string> }
    for (const name of collections) {
      expect(pkg.dependencies?.[`@iconify-json/${name}`], name).toBeDefined()
    }
  })
})
