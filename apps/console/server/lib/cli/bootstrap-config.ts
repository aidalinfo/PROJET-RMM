// Fichier déclaratif de `admin bootstrap` (lot 7) : YAML ou JSON. Il décrit l'installation voulue ;
// la CLI crée ce qui manque et laisse en place ce qui existe (idempotence, critère 2).
//
// Le fichier ne contient AUCUN secret : un mot de passe est désigné par sa source (entrée standard,
// fichier 0600, ou généré dans un nouveau fichier 0600) ; un jeton d'enrôlement est écrit dans un
// nouveau fichier 0600. Exemple commenté : deploy/compose/amorcage.example.yml.

import { readFileSync } from 'node:fs'
import { extname } from 'node:path'

import { parse as parseYaml } from 'yaml'

import { isOrgRole, type OrgRole } from '../../../shared/access'
import type { SecretSource } from './secrets'

export class ConfigFileError extends Error {
  override name = 'ConfigFileError'
}

export type ConsentMode = 'prompt' | 'notify' | 'none'
export const CONSENT_MODES: readonly ConsentMode[] = ['prompt', 'notify', 'none']

/** Bornes des jetons d'enrôlement : celles de `crates/server-core/src/repo/enrollment.rs`. */
export const MAX_TOKEN_VALID_DAYS = 30
export const MAX_TOKEN_USES = 10_000

export interface UserSpec {
  email: string
  name: string
  /** Source du mot de passe, lue SEULEMENT si le compte doit être créé. */
  password: SecretSource | null
}

export interface MemberSpec extends UserSpec {
  role: OrgRole
}

export interface GroupSpec {
  name: string
  consentMode: ConsentMode
}

export interface TokenSpec {
  group: string
  label: string
  validDays: number
  maxUses: number
  /** Nouveau fichier 0600 qui recevra le jeton en clair. */
  output: string
}

export interface OrganizationSpec {
  slug: string
  name: string
  internal: boolean
  members: MemberSpec[]
  groups: GroupSpec[]
  enrollmentTokens: TokenSpec[]
}

export interface BootstrapSpec {
  admin: UserSpec
  organizations: OrganizationSpec[]
}

const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/
const EMAIL = /^[^\s@]+@[^\s@]+\.[^\s@]+$/

type Obj = Record<string, unknown>

function isObj(value: unknown): value is Obj {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function only(obj: Obj, where: string, keys: readonly string[]): void {
  for (const key of Object.keys(obj)) {
    if (!keys.includes(key)) throw new ConfigFileError(`${where} : clé inconnue « ${key} » (attendu : ${keys.join(', ')})`)
  }
}

function text(obj: Obj, key: string, where: string, max = 200): string {
  const value = obj[key]
  if (typeof value !== 'string' || !value.trim()) throw new ConfigFileError(`${where}.${key} : texte attendu`)
  const trimmed = value.trim()
  if ([...trimmed].length > max || /\p{Cc}/u.test(trimmed)) throw new ConfigFileError(`${where}.${key} : 1 à ${max} caractères imprimables attendus`)
  return trimmed
}

function int(obj: Obj, key: string, where: string, min: number, max: number, fallback: number): number {
  const value = obj[key]
  if (value === undefined) return fallback
  if (typeof value !== 'number' || !Number.isInteger(value) || value < min || value > max) {
    throw new ConfigFileError(`${where}.${key} : entier de ${min} à ${max} attendu`)
  }
  return value
}

export function parseEmail(value: string, where: string): string {
  const email = value.trim().toLowerCase()
  if (!EMAIL.test(email) || email.length > 254) throw new ConfigFileError(`${where} : adresse électronique invalide`)
  return email
}

export function parseSlug(value: string, where: string): string {
  if (!SLUG.test(value) || value.length > 63) throw new ConfigFileError(`${where} : identifiant court invalide « ${value} » (minuscules, chiffres et tirets, 63 caractères au plus)`)
  return value
}

function parseSecretSource(value: unknown, where: string): SecretSource | null {
  if (value === undefined || value === null) return null
  if (typeof value === 'string') {
    throw new ConfigFileError(`${where} : un mot de passe ne s'écrit jamais dans ce fichier ; donner sa source (from: stdin | file | generate)`)
  }
  if (!isObj(value)) throw new ConfigFileError(`${where} : objet attendu (from: stdin | file | generate)`)
  only(value, where, ['from', 'path'])
  switch (value.from) {
    case 'stdin':
      if (value.path !== undefined) throw new ConfigFileError(`${where} : « path » sans objet pour from: stdin`)
      return { from: 'stdin' }
    case 'file':
    case 'generate':
      return { from: value.from, path: text(value, 'path', where, 4096) }
    default:
      throw new ConfigFileError(`${where}.from : stdin, file ou generate attendu`)
  }
}

function parseUser(value: unknown, where: string): UserSpec {
  if (!isObj(value)) throw new ConfigFileError(`${where} : objet attendu`)
  return {
    email: parseEmail(text(value, 'email', where, 254), `${where}.email`),
    name: text(value, 'name', where),
    password: parseSecretSource(value.password, `${where}.password`),
  }
}

function list(obj: Obj, key: string, where: string): unknown[] {
  const value = obj[key]
  if (value === undefined || value === null) return []
  if (!Array.isArray(value)) throw new ConfigFileError(`${where}.${key} : liste attendue`)
  return value
}

function parseOrganization(value: unknown, where: string): OrganizationSpec {
  if (!isObj(value)) throw new ConfigFileError(`${where} : objet attendu`)
  only(value, where, ['slug', 'name', 'internal', 'members', 'groups', 'enrollmentTokens'])
  if (value.internal !== undefined && typeof value.internal !== 'boolean') throw new ConfigFileError(`${where}.internal : true ou false attendu`)

  const members = list(value, 'members', where).map((raw, i) => {
    const at = `${where}.members[${i}]`
    if (!isObj(raw)) throw new ConfigFileError(`${at} : objet attendu`)
    only(raw, at, ['email', 'name', 'role', 'password'])
    const role = raw.role
    if (!isOrgRole(role)) throw new ConfigFileError(`${at}.role : owner, admin, technician ou viewer attendu`)
    return { ...parseUser(raw, at), role }
  })

  const groups = list(value, 'groups', where).map((raw, i) => {
    const at = `${where}.groups[${i}]`
    if (!isObj(raw)) throw new ConfigFileError(`${at} : objet attendu`)
    only(raw, at, ['name', 'consentMode'])
    const consentMode = raw.consentMode ?? 'prompt'
    if (!CONSENT_MODES.includes(consentMode as ConsentMode)) throw new ConfigFileError(`${at}.consentMode : prompt, notify ou none attendu`)
    return { name: text(raw, 'name', at), consentMode: consentMode as ConsentMode }
  })

  const enrollmentTokens = list(value, 'enrollmentTokens', where).map((raw, i) => {
    const at = `${where}.enrollmentTokens[${i}]`
    if (!isObj(raw)) throw new ConfigFileError(`${at} : objet attendu`)
    only(raw, at, ['group', 'label', 'validDays', 'maxUses', 'output'])
    const group = text(raw, 'group', at)
    if (!groups.some((g) => g.name === group)) throw new ConfigFileError(`${at}.group : groupe « ${group} » non déclaré dans cette organisation`)
    return {
      group,
      label: text(raw, 'label', at),
      validDays: int(raw, 'validDays', at, 1, MAX_TOKEN_VALID_DAYS, 7),
      maxUses: int(raw, 'maxUses', at, 1, MAX_TOKEN_USES, 50),
      output: text(raw, 'output', at, 4096),
    }
  })

  const seen = new Set<string>()
  for (const m of members) {
    if (seen.has(m.email)) throw new ConfigFileError(`${where}.members : ${m.email} figure deux fois`)
    seen.add(m.email)
  }
  const groupNames = new Set<string>()
  for (const g of groups) {
    if (groupNames.has(g.name)) throw new ConfigFileError(`${where}.groups : « ${g.name} » figure deux fois`)
    groupNames.add(g.name)
  }
  const labels = new Set<string>()
  for (const t of enrollmentTokens) {
    const key = `${t.group}\u0000${t.label}`
    if (labels.has(key)) throw new ConfigFileError(`${where}.enrollmentTokens : libellé « ${t.label} » deux fois dans le groupe « ${t.group} »`)
    labels.add(key)
  }

  return {
    slug: parseSlug(text(value, 'slug', where, 63), `${where}.slug`),
    name: text(value, 'name', where),
    internal: value.internal === true,
    members,
    groups,
    enrollmentTokens,
  }
}

/** Valide le contenu (déjà lu) d'un fichier d'amorçage. */
export function parseBootstrapSpec(raw: unknown): BootstrapSpec {
  if (!isObj(raw)) throw new ConfigFileError('fichier d\'amorçage : objet attendu à la racine (clés admin, organizations)')
  only(raw, 'racine', ['admin', 'organizations'])
  if (!isObj(raw.admin)) throw new ConfigFileError('admin : objet attendu (email, name, password)')
  only(raw.admin, 'admin', ['email', 'name', 'password'])
  const admin = parseUser(raw.admin, 'admin')
  const organizations = list(raw, 'organizations', 'racine').map((o, i) => parseOrganization(o, `organizations[${i}]`))

  const slugs = new Set<string>()
  for (const org of organizations) {
    if (slugs.has(org.slug)) throw new ConfigFileError(`organizations : « ${org.slug} » figure deux fois`)
    slugs.add(org.slug)
  }
  if (organizations.filter((o) => o.internal).length > 1) throw new ConfigFileError('organizations : une seule organisation interne (internal: true)')

  // Une seule source peut lire l'entrée standard ; un même fichier ne peut servir deux fois en sortie.
  const sources = [admin.password, ...organizations.flatMap((o) => o.members.map((m) => m.password))]
  if (sources.filter((s) => s?.from === 'stdin').length > 1) throw new ConfigFileError("une seule source de mot de passe peut être l'entrée standard")
  const outputs = [
    ...sources.flatMap((s) => (s?.from === 'generate' ? [s.path] : [])),
    ...organizations.flatMap((o) => o.enrollmentTokens.map((t) => t.output)),
  ]
  const dup = outputs.find((p, i) => outputs.indexOf(p) !== i)
  if (dup) throw new ConfigFileError(`le fichier de sortie ${dup} est désigné deux fois`)

  return { admin, organizations }
}

/** Lit et valide un fichier d'amorçage, YAML (`.yml`, `.yaml`) ou JSON (`.json`). */
export function loadBootstrapSpec(path: string): BootstrapSpec {
  let content: string
  try {
    content = readFileSync(path, 'utf8')
  } catch (error) {
    throw new ConfigFileError(`fichier d'amorçage ${path} illisible (${(error as NodeJS.ErrnoException).code ?? 'erreur'})`)
  }
  let raw: unknown
  try {
    raw = extname(path).toLowerCase() === '.json' ? JSON.parse(content) : parseYaml(content)
  } catch (error) {
    throw new ConfigFileError(`fichier d'amorçage ${path} mal formé : ${(error as Error).message}`)
  }
  return parseBootstrapSpec(raw)
}
