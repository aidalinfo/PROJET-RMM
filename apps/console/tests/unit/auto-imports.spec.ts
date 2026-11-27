// Auto-imports de la console : Nuxt importe tout seul ce qu'exportent les fichiers de `app/utils` et
// `app/composables` (et `shared/utils`, `shared/types`). Deux fichiers qui exportent le même nom
// entrent en collision : Nuxt n'en garde qu'un (simple avertissement au build) et tout appel
// auto-importé reçoit peut-être l'autre fonction, avec une autre signature. Ce test refuse les doublons.
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

import ts from 'typescript'
import { describe, expect, it } from 'vitest'

const root = fileURLToPath(new URL('../..', import.meta.url))

// Répertoires analysés par Nuxt 4 pour les auto-imports (fichiers de premier niveau et `index` des
// sous-dossiers), côté application.
const AUTO_IMPORT_DIRS = ['app/utils', 'app/composables', 'shared/utils', 'shared/types']

function scannedFiles(dir: string): string[] {
  const abs = join(root, dir)
  if (!existsSync(abs)) return []
  const files: string[] = []
  for (const name of readdirSync(abs)) {
    const path = join(abs, name)
    if (statSync(path).isDirectory()) {
      for (const index of ['index.ts', 'index.js', 'index.mjs']) {
        if (existsSync(join(path, index))) files.push(join(path, index))
      }
    } else if (/\.(?:ts|js|mjs|mts)$/.test(name) && !name.endsWith('.d.ts')) {
      files.push(path)
    }
  }
  return files
}

function hasExportModifier(node: ts.Node): boolean {
  return ts.canHaveModifiers(node) && (ts.getModifiers(node) ?? []).some((m) => m.kind === ts.SyntaxKind.ExportKeyword)
}

/** Noms exportés par un module (valeurs et types), hors `export default`. */
function exportedNames(source: string, fileName = 'module.ts'): string[] {
  const file = ts.createSourceFile(fileName, source, ts.ScriptTarget.Latest, false, ts.ScriptKind.TS)
  const names: string[] = []
  for (const statement of file.statements) {
    if (ts.isExportDeclaration(statement)) {
      if (statement.exportClause && ts.isNamedExports(statement.exportClause)) {
        for (const element of statement.exportClause.elements) names.push(element.name.text)
      }
      continue
    }
    if (!hasExportModifier(statement)) continue
    const isDefault = (ts.getModifiers(statement as ts.HasModifiers) ?? []).some((m) => m.kind === ts.SyntaxKind.DefaultKeyword)
    if (isDefault) continue
    if (ts.isVariableStatement(statement)) {
      for (const declaration of statement.declarationList.declarations) {
        if (ts.isIdentifier(declaration.name)) names.push(declaration.name.text)
      }
    } else if (
      (ts.isFunctionDeclaration(statement) ||
        ts.isClassDeclaration(statement) ||
        ts.isInterfaceDeclaration(statement) ||
        ts.isTypeAliasDeclaration(statement) ||
        ts.isEnumDeclaration(statement)) &&
      statement.name
    ) {
      names.push(statement.name.text)
    }
  }
  // Surcharges d'une même fonction : un seul nom.
  return [...new Set(names)]
}

describe('exportedNames', () => {
  it('lit les fonctions, constantes, types et réexportations nommées', () => {
    const names = exportedNames(
      [
        'export function a() {}',
        'export async function b() {}',
        'export const c = 1, d = 2',
        'export type E = string',
        'export interface F {}',
        'export class G {}',
        'export { h, i as j } from "./x"',
        'export default function k() {}',
        'function l() {}',
      ].join('\n'),
    )
    expect(names.sort()).toEqual(['a', 'b', 'c', 'd', 'E', 'F', 'G', 'h', 'j'].sort())
  })
})

describe('auto-imports de la console', () => {
  it('aucun nom n’est exporté par deux fichiers auto-importés', () => {
    const owners = new Map<string, string[]>()
    let fileCount = 0
    for (const dir of AUTO_IMPORT_DIRS) {
      for (const path of scannedFiles(dir)) {
        fileCount++
        for (const name of exportedNames(readFileSync(path, 'utf8'), path)) {
          const list = owners.get(name) ?? []
          list.push(relative(root, path))
          owners.set(name, list)
        }
      }
    }
    // Garde contre un test qui passerait à vide (répertoires déplacés, mauvais chemin racine).
    expect(fileCount).toBeGreaterThan(10)
    expect(owners.has('apiErrorKey')).toBe(true)

    const duplicates = [...owners].filter(([, files]) => files.length > 1).map(([name, files]) => `${name} : ${files.join(', ')}`)
    expect(duplicates).toEqual([])
  })
})
