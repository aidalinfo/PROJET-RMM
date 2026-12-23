// Lot 1, critère 4 : la console est utilisable en français et en anglais, sans chaîne non traduite.
import { readdirSync, readFileSync, statSync } from 'node:fs'
import { join } from 'node:path'

import { describe, expect, it } from 'vitest'

import { KNOWN_ERROR_CODES } from '../../app/utils/auth-errors'
import { ORG_ROLES } from '../../shared/access'

type Tree = { [key: string]: string | Tree }

const root = new URL('../../', import.meta.url).pathname
const load = (code: string): Tree => JSON.parse(readFileSync(join(root, 'i18n/locales', `${code}.json`), 'utf8')) as Tree

function flatten(tree: Tree, prefix = ''): Map<string, string> {
  const out = new Map<string, string>()
  for (const [k, v] of Object.entries(tree)) {
    if (typeof v === 'string') out.set(prefix + k, v)
    else for (const [kk, vv] of flatten(v, `${prefix}${k}.`)) out.set(kk, vv)
  }
  return out
}

function files(dir: string, exts: string[]): string[] {
  return readdirSync(dir).flatMap((name) => {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) return files(p, exts)
    return exts.some((e) => p.endsWith(e)) ? [p] : []
  })
}

const fr = flatten(load('fr'))
const en = flatten(load('en'))

describe('fichiers de langue', () => {
  it('FR et EN ont exactement les mêmes clés', () => {
    const onlyFr = [...fr.keys()].filter((k) => !en.has(k))
    const onlyEn = [...en.keys()].filter((k) => !fr.has(k))
    expect({ onlyFr, onlyEn }).toEqual({ onlyFr: [], onlyEn: [] })
  })

  it('aucune traduction vide', () => {
    const empty = [...fr, ...en].filter(([, v]) => v.trim() === '').map(([k]) => k)
    expect(empty).toEqual([])
  })

  it('les mêmes paramètres {x} dans les deux langues', () => {
    const params = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort()
    const diff = [...fr.keys()].filter((k) => JSON.stringify(params(fr.get(k) ?? '')) !== JSON.stringify(params(en.get(k) ?? '')))
    expect(diff).toEqual([])
  })

  // « | » n'est permis que comme séparateur des formes d'un pluriel (« un appareil | {n} appareils »), une fois.
  it('aucun « @ » ni « | » nu (syntaxe des messages vue-i18n)', () => {
    const bad = [...fr, ...en].filter(([, v]) => /[@|]/.test(v.replace(/\{'@'\}/g, '').replace(/^([^|]+) \| ([^|]+)$/, '$1$2'))).map(([k]) => k)
    expect(bad).toEqual([])
  })
})

describe('clés utilisées par la console', () => {
  const sources = files(join(root, 'app'), ['.vue', '.ts']).map((f) => readFileSync(f, 'utf8'))

  it('toute clé littérale passée à t() ou $t() existe', () => {
    const used = new Set<string>()
    for (const src of sources) {
      for (const m of src.matchAll(/(?<![\w.$])\$?t\(\s*'([a-zA-Z0-9_.]+)'/g)) used.add(m[1] as string)
      for (const m of src.matchAll(/useBreadcrumbs\(\[([^\]]*)\]/g)) for (const k of (m[1] ?? '').matchAll(/'([^']+)'/g)) used.add(k[1] as string)
      for (const m of src.matchAll(/label: '((?:settings|nav)\.[a-zA-Z.]+)'/g)) used.add(m[1] as string)
    }
    expect(used.size).toBeGreaterThan(50)
    expect([...used].filter((k) => !fr.has(k))).toEqual([])
  })

  it('clés construites : rôles, descriptions, navigation, erreurs', () => {
    const dynamic = [
      ...ORG_ROLES.map((r) => `roles.${r}`),
      ...ORG_ROLES.map((r) => `roleDescriptions.${r}`),
      ...['devices', 'events', 'users', 'server', 'settings', 'executions', 'aiActions'].map((k) => `nav.${k}`),
      ...['profile', 'security', 'organization', 'policies', 'roles', 'billing'].map((k) => `settings.nav.${k}`),
      ...[0, 1, 2, 3, 4].map((n) => `settings.security.password.levels.${n}`),
      ...KNOWN_ERROR_CODES.map((c) => `errors.${c}`),
      'errors.generic',
      'errors.NETWORK',
      'errors.FORBIDDEN',
      'errors.TOO_MANY_REQUESTS',
    ]
    expect(dynamic.filter((k) => !fr.has(k))).toEqual([])
  })
})
