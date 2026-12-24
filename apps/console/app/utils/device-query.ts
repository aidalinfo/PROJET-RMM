// État de l'écran « Appareils » porté par l'URL : filtres, page, vue et sélection. L'URL est la source
// de vérité, ce qui rend une vue filtrée partageable et permet à un autre écran (exécution de scripts,
// lot 2) de recevoir la sélection : `/devices?selected=<id>,<id>` ou `selectionQuery(ids)`.
import type { LocationQuery, LocationQueryRaw } from 'vue-router'

export const DEVICE_PAGE_SIZE = 25
/** Paramètre d'URL de la sélection multiple (identifiants de machines séparés par des virgules). */
export const DEVICE_SELECTION_PARAM = 'selected'
export const MAX_SELECTION = 500

export const OS_FAMILIES = ['windows', 'linux', 'macos', 'android'] as const
export type OsFamily = (typeof OS_FAMILIES)[number]
export type StatusFilter = 'all' | 'online' | 'offline'

export interface DeviceFilters {
  q: string
  status: StatusFilter
  os: OsFamily | ''
  group: string
  version: string
  disabled: boolean
  /** Seulement les appareils dont l'utilisateur demande de l'aide (lot 13). */
  help: boolean
  page: number
  view: 'list' | 'grid'
  selected: string[]
}

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

function one(value: LocationQuery[string] | undefined): string {
  const v = Array.isArray(value) ? value[0] : value
  return typeof v === 'string' ? v : ''
}

export function parseSelection(value: LocationQuery[string] | undefined): string[] {
  const ids = one(value)
    .split(',')
    .map((s) => s.trim().toLowerCase())
    .filter((s) => UUID_RE.test(s))
  return [...new Set(ids)].slice(0, MAX_SELECTION)
}

export function selectionQuery(ids: string[]): LocationQueryRaw {
  return ids.length ? { [DEVICE_SELECTION_PARAM]: ids.join(',') } : {}
}

export function parseDeviceQuery(query: LocationQuery): DeviceFilters {
  const status = one(query.status)
  const os = one(query.os)
  const group = one(query.group)
  const page = Number.parseInt(one(query.page), 10)
  return {
    q: one(query.q).slice(0, 200),
    status: status === 'online' || status === 'offline' ? status : 'all',
    os: (OS_FAMILIES as readonly string[]).includes(os) ? (os as OsFamily) : '',
    group: UUID_RE.test(group) ? group.toLowerCase() : '',
    version: one(query.version).slice(0, 100),
    disabled: one(query.disabled) === '1',
    help: one(query.help) === '1',
    page: Number.isFinite(page) && page > 0 ? page : 1,
    view: one(query.view) === 'grid' ? 'grid' : 'list',
    selected: parseSelection(query[DEVICE_SELECTION_PARAM]),
  }
}

/** Requête d'URL minimale (les valeurs par défaut sont omises). */
export function toDeviceQuery(f: DeviceFilters): LocationQueryRaw {
  const q: LocationQueryRaw = {}
  if (f.q) q.q = f.q
  if (f.status !== 'all') q.status = f.status
  if (f.os) q.os = f.os
  if (f.group) q.group = f.group
  if (f.version) q.version = f.version
  if (f.disabled) q.disabled = '1'
  if (f.help) q.help = '1'
  if (f.page > 1) q.page = String(f.page)
  if (f.view === 'grid') q.view = 'grid'
  return { ...q, ...selectionQuery(f.selected) }
}

export interface MachineListQuery {
  q?: string
  status?: 'online' | 'offline'
  os?: OsFamily
  group_id?: string
  agent_version?: string
  include_disabled?: boolean
  help_requested?: boolean
  limit: number
  offset: number
}

/** Paramètres de `GET /machines` (filtrage côté serveur). `status` remplace celui des filtres. */
export function toMachineQuery(f: DeviceFilters, overrides: Partial<MachineListQuery> = {}): MachineListQuery {
  const q: MachineListQuery = { limit: DEVICE_PAGE_SIZE, offset: (f.page - 1) * DEVICE_PAGE_SIZE }
  if (f.q.trim()) q.q = f.q.trim()
  if (f.status !== 'all') q.status = f.status
  if (f.os) q.os = f.os
  if (f.group) q.group_id = f.group
  if (f.version.trim()) q.agent_version = f.version.trim()
  if (f.disabled) q.include_disabled = true
  if (f.help) q.help_requested = true
  return { ...q, ...overrides }
}

/**
 * Cellule CSV sûre : entre guillemets si elle contient un séparateur (virgule, point-virgule,
 * tabulation), un guillemet ou un saut de ligne, et neutralisation des formules (`=`, `+`, `-`, `@`),
 * espaces de tête compris, au début de la valeur comme après un point-virgule, une tabulation ou un
 * saut de ligne. Même règle que `csv_field` de rmm-server.
 */
export function csvCell(value: string | number | null | undefined): string {
  const raw = value === null || value === undefined ? '' : String(value)
  let text = raw.replace(/([;\t\n\r][\s"]*)([=+\-@])?/g, (_, gap: string, sign?: string) => (sign ? `${gap}'${sign}` : gap))
  if (/^(?:[\t\r]|\s*[=+\-@])/.test(raw)) text = `'${text}`
  return /[",;\t\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text
}

export function toCsv(rows: (string | number | null | undefined)[][]): string {
  return rows.map((r) => r.map(csvCell).join(',')).join('\r\n')
}
