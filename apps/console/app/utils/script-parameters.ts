// Paramètres d'un script (#97, ADR 0029) : variables d'environnement que le script lit (`$NOM`,
// `$env:NOM`, `%NOM%`). Les règles de nom reprennent celles du protocole (le serveur les revérifie) ;
// une valeur secrète n'est jamais conservée ni affichée après l'envoi.

import type { Schemas } from '@rmm/api-client'

export type ParameterSpec = Schemas['ScriptParameterDto']
export type ExecutionParameter = Schemas['ExecutionParameterDto']

export const MAX_PARAMETERS = 32
export const MAX_NAME_LENGTH = 64
export const MAX_VALUE_BYTES = 4096

const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/
const RESERVED = new Set([
  'PATH', 'PATHEXT', 'IFS', 'ENV', 'BASH_ENV', 'BASHOPTS', 'SHELLOPTS', 'PS4', 'CDPATH', 'GLOBIGNORE',
  'HOME', 'SHELL', 'USER', 'LOGNAME', 'TMPDIR', 'TEMP', 'TMP', 'PSMODULEPATH', 'COMSPEC', 'SYSTEMROOT',
  'SYSTEMDRIVE', 'WINDIR', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA', 'PROGRAMDATA',
])
const RESERVED_PREFIXES = ['LD_', 'DYLD_', 'BASH_FUNC_']

export type NameProblem = 'invalid' | 'reserved' | 'duplicate'

/** Problème du nom `name` parmi `others` (les autres noms de la liste), ou `null`. */
export function nameProblem(name: string, others: readonly string[]): NameProblem | null {
  if (name.length > MAX_NAME_LENGTH || !NAME.test(name)) return 'invalid'
  const upper = name.toUpperCase()
  if (RESERVED.has(upper) || RESERVED_PREFIXES.some((p) => upper.startsWith(p))) return 'reserved'
  if (others.some((other) => other.toUpperCase() === upper)) return 'duplicate'
  return null
}

/** Vrai si la valeur peut être passée en variable d'environnement. */
export function valueValid(value: string): boolean {
  return !value.includes('\0') && new TextEncoder().encode(value).length <= MAX_VALUE_BYTES
}

/** Valeurs de départ du formulaire de lancement : défaut des paramètres déclarés, vide sinon. */
export function initialValues(specs: readonly ParameterSpec[]): Record<string, string> {
  return Object.fromEntries(specs.map((spec) => [spec.name, spec.secret ? '' : (spec.default ?? '')]))
}

/**
 * Paramètres à envoyer pour un script de la bibliothèque : une valeur saisie l'emporte ; un champ
 * vide laisse le serveur prendre le défaut (le paramètre est omis). `null` si un paramètre
 * obligatoire (sans défaut) est vide ou si une valeur est invalide.
 */
export function libraryParameters(specs: readonly ParameterSpec[], values: Record<string, string>): ExecutionParameter[] | null {
  const out: ExecutionParameter[] = []
  for (const spec of specs) {
    const value = values[spec.name] ?? ''
    if (!valueValid(value)) return null
    if (value === '') {
      if (spec.default === undefined || spec.default === null) return null
      continue
    }
    out.push({ name: spec.name, value, secret: spec.secret ?? false })
  }
  return out
}

/** Ligne de paramètre saisie pour un script en clair. */
export interface InlineParameter {
  name: string
  value: string
  secret: boolean
}

/** Paramètres d'un script en clair, ou `null` si un nom ou une valeur est invalide. */
export function inlineParameters(rows: readonly InlineParameter[]): ExecutionParameter[] | null {
  if (rows.length > MAX_PARAMETERS) return null
  const names = rows.map((r) => r.name.trim())
  for (const [i, row] of rows.entries()) {
    if (nameProblem(names[i]!, names.filter((_, j) => j !== i)) || !valueValid(row.value)) return null
  }
  return rows.map((row, i) => ({ name: names[i]!, value: row.value, secret: row.secret }))
}

/** Paramètres déclarés d'un script, ou `null` si la liste est invalide. */
export function declaredParameters(rows: readonly ParameterSpec[]): ParameterSpec[] | null {
  if (rows.length > MAX_PARAMETERS) return null
  const names = rows.map((r) => r.name.trim())
  const out: ParameterSpec[] = []
  for (const [i, row] of rows.entries()) {
    if (nameProblem(names[i]!, names.filter((_, j) => j !== i))) return null
    const spec: ParameterSpec = { name: names[i]!, description: (row.description ?? '').trim(), secret: row.secret ?? false }
    // Un secret n'a jamais de valeur par défaut (elle serait conservée en clair).
    if (!row.secret && row.default !== undefined && row.default !== null && row.default !== '') {
      if (!valueValid(row.default)) return null
      spec.default = row.default
    }
    out.push(spec)
  }
  return out
}

/** Vrai si deux listes de paramètres déclarés sont identiques. */
export function sameParameters(a: readonly ParameterSpec[], b: readonly ParameterSpec[]): boolean {
  const norm = (list: readonly ParameterSpec[]) => list.map((p) => [p.name, p.description ?? '', p.default ?? null, p.secret ?? false])
  return JSON.stringify(norm(a)) === JSON.stringify(norm(b))
}
