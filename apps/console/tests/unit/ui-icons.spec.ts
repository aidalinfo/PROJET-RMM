// Icônes de la console : seule la collection `material-symbols` est installée et servie (nuxt.config.ts,
// `icon.serverBundle`, sans repli sur l'API Iconify). Une icône d'une autre collection, ou absente de
// celle-ci, ne s'affiche pas. Ce test vérifie :
//   1. que chaque icône par défaut de la version INSTALLÉE de Nuxt UI (`defaultIcons`, lu dans son code)
//      est surchargée dans app/app.config.ts ;
//   2. que chaque icône citée par app.config.ts ou par le code (`i-…` littéral, `<RmmIcon name="…">`)
//      appartient à material-symbols et existe dans le JSON de @iconify-json/material-symbols.
import { readdirSync, readFileSync, realpathSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

import { USER_DOC_META } from '@rmm/user-docs'
import { beforeAll, describe, expect, it } from 'vitest'

const root = fileURLToPath(new URL('../..', import.meta.url))
const PREFIX = 'material-symbols'

function* walk(dir: string): Generator<string> {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name)
    if (statSync(path).isDirectory()) yield* walk(path)
    else yield path
  }
}

/** Clés de `defaultIcons` dans le code de @nuxt/ui installé (fichier partagé au nom haché). */
function nuxtUiDefaultIconKeys(): string[] {
  const dist = realpathSync(join(root, 'node_modules', '@nuxt', 'ui', 'dist'))
  for (const path of walk(dist)) {
    if (!path.endsWith('.mjs')) continue
    const source = readFileSync(path, 'utf8')
    const block = source.match(/const defaultIcons = \{([\s\S]*?)\n\};/)?.[1]
    if (block) return [...block.matchAll(/^\s*([A-Za-z0-9]+):\s*["']/gm)].map((m) => m[1]!)
  }
  throw new Error(`defaultIcons introuvable dans ${dist} : la structure de @nuxt/ui a changé, adapter ce test`)
}

function collectionNames(): Set<string> {
  const path = join(root, 'node_modules', '@iconify-json', PREFIX, 'icons.json')
  const data = JSON.parse(readFileSync(path, 'utf8')) as { icons: Record<string, unknown>; aliases?: Record<string, unknown> }
  return new Set([...Object.keys(data.icons), ...Object.keys(data.aliases ?? {})])
}

type AppConfig = { ui?: { icons?: Record<string, string> } }

let appIcons: Record<string, string>
let names: Set<string>

beforeAll(async () => {
  // app.config.ts appelle la fonction globale `defineAppConfig` fournie par Nuxt.
  ;(globalThis as { defineAppConfig?: (c: AppConfig) => AppConfig }).defineAppConfig = (c) => c
  const config = (await import('../../app/app.config')).default as unknown as AppConfig
  appIcons = config.ui?.icons ?? {}
  names = collectionNames()
})

/** Nom dans la collection d'une icône `i-material-symbols-…`, ou `null` pour une autre collection. */
function inCollection(icon: string): string | null {
  return icon.startsWith(`i-${PREFIX}-`) ? icon.slice(`i-${PREFIX}-`.length) : null
}

describe('icônes par défaut de Nuxt UI', () => {
  it('chaque clé de defaultIcons est surchargée dans app.config.ts', () => {
    const keys = nuxtUiDefaultIconKeys()
    expect(keys.length).toBeGreaterThan(30)
    const missing = keys.filter((key) => !appIcons[key])
    expect(missing).toEqual([])
  })

  it('chaque icône de app.config.ts existe dans material-symbols', () => {
    expect(names.size).toBeGreaterThan(1000)
    const wrong = Object.entries(appIcons)
      .filter(([, icon]) => {
        const name = inCollection(icon)
        return !name || !names.has(name)
      })
      .map(([key, icon]) => `${key} : ${icon}`)
    expect(wrong).toEqual([])
  })
})

describe('icônes citées par le code de la console', () => {
  const files = [...walk(join(root, 'app'))].filter((p) => /\.(?:vue|ts)$/.test(p))

  it('les noms `i-…` littéraux viennent de material-symbols et existent', () => {
    const wrong: string[] = []
    let seen = 0
    for (const path of files) {
      const source = readFileSync(path, 'utf8')
      for (const match of source.matchAll(/(?<![\w-])i-([a-z0-9]+(?:-[a-z0-9]+)+)(?![\w-])/g)) {
        const icon = match[0]
        const name = inCollection(icon)
        // Préfixe dynamique (RmmIcon construit `i-material-symbols-${name}…`) : vérifié ci-dessous.
        if (name === '' || icon === `i-${PREFIX}`) continue
        seen++
        if (!name || !names.has(name)) wrong.push(`${relative(root, path)} : ${icon}`)
      }
    }
    expect(seen).toBeGreaterThan(10)
    expect(wrong).toEqual([])
  })

  it('les noms littéraux de <RmmIcon> existent (variante outline-rounded, ou rounded si filled)', () => {
    const wrong: string[] = []
    let seen = 0
    for (const path of files.filter((p) => p.endsWith('.vue'))) {
      const source = readFileSync(path, 'utf8')
      for (const tag of source.matchAll(/<RmmIcon\b[^>]*>/g)) {
        const name = tag[0].match(/(?<![:\w-])name="([^"]+)"/)?.[1]
        if (!name) continue
        seen++
        const filled = /(?<![:\w-])filled(?![\w-])/.test(tag[0])
        const icon = `${name}${filled ? '-rounded' : '-outline-rounded'}`
        if (!names.has(icon)) wrong.push(`${relative(root, path)} : ${icon}`)
      }
    }
    expect(seen).toBeGreaterThan(20)
    expect(wrong).toEqual([])
  })
})

describe('icônes de l’aide passées par variable', () => {
  // Rubriques du catalogue de @rmm/user-docs et noms choisis par expression dans les pages de l'aide :
  // le balayage des littéraux ci-dessus ne les voit pas.
  const dynamic = ['help', 'subdirectory-arrow-right', 'verified']

  it('chaque icône existe en variante outline-rounded', () => {
    const icons = [...Object.values(USER_DOC_META).map((m) => m.icon), ...dynamic]
    expect(icons.filter((name) => !names.has(`${name}-outline-rounded`))).toEqual([])
  })
})
