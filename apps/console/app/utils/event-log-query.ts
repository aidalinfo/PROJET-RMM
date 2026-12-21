// Filtres de la consultation des journaux d'événements Windows (lot 3) et leur traduction en
// paramètres de `GET /machines/{id}/event-logs` (lecture paginée par l'agent) et de
// `GET /machines/{id}/event-logs/export`.

import type { operations, Schemas } from '@rmm/api-client'

export type EventLogName = Schemas['EventLogNameDto']
export type EventLevel = Schemas['EventLevelDto']
export type EventRecord = Schemas['EventRecordDto']
export type ExportFormat = Schemas['ExportFormatDto']

export const EVENT_LOGS: readonly EventLogName[] = ['application', 'system', 'security', 'setup', 'channel']
export const EVENT_LEVELS: readonly EventLevel[] = ['critical', 'error', 'warning', 'information', 'verbose']

/** Taille de page demandée par défaut (lot 0, critère 4 : les 50 derniers événements). */
export const DEFAULT_PAGE_SIZE = 50

export interface EventLogFilters {
  log: EventLogName
  /** Nom du canal quand `log === 'channel'`. */
  channel: string
  levels: EventLevel[]
  /** Sources séparées par des virgules. */
  providers: string
  /** Identifiants séparés par des virgules. */
  eventIds: string
  /** Bornes au format d'un champ `datetime-local` (heure locale), vides si absentes. */
  since: string
  until: string
}

export function emptyFilters(log: EventLogName = 'system'): EventLogFilters {
  return { log, channel: '', levels: [], providers: '', eventIds: '', since: '', until: '' }
}

const pad = (n: number) => String(n).padStart(2, '0')

/** Date → valeur d'un champ `datetime-local` (heure locale, à la minute). */
export function toLocalInput(date: Date): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`
}

/** Valeur d'un champ `datetime-local` → RFC 3339 (UTC) ; `undefined` si vide ou invalide. */
export function localInputToRfc3339(value: string): string | undefined {
  if (!value.trim()) return undefined
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? undefined : date.toISOString()
}

/** Raccourci « erreurs des dernières 24 heures » (lot 3, critère 2). */
export function lastDayErrors(base: EventLogFilters, now: Date = new Date()): EventLogFilters {
  return { ...base, levels: ['critical', 'error'], providers: '', eventIds: '', since: toLocalInput(new Date(now.getTime() - 24 * 3600 * 1000)), until: '' }
}

const splitList = (value: string) =>
  value
    .split(',')
    .map((s) => s.trim())
    .filter(Boolean)

export type FilterProblem = 'channelRequired' | 'eventIdsInvalid' | 'rangeInvalid'

/** Problème de saisie à signaler avant d'interroger l'agent, ou `null`. */
export function validateFilters(filters: EventLogFilters): FilterProblem | null {
  if (filters.log === 'channel' && !filters.channel.trim()) return 'channelRequired'
  if (splitList(filters.eventIds).some((id) => !/^\d{1,10}$/.test(id))) return 'eventIdsInvalid'
  const since = localInputToRfc3339(filters.since)
  const until = localInputToRfc3339(filters.until)
  if ((filters.since.trim() && !since) || (filters.until.trim() && !until)) return 'rangeInvalid'
  if (since && until && since > until) return 'rangeInvalid'
  return null
}

type ReadQuery = NonNullable<operations['read_event_log']['parameters']['query']>
type ExportQuery = NonNullable<operations['export_event_log']['parameters']['query']>
type CommonQuery = Omit<ReadQuery, 'page_size' | 'cursor'>

function commonQuery(filters: EventLogFilters): CommonQuery {
  const query: CommonQuery = { log: filters.log }
  if (filters.log === 'channel') query.channel = filters.channel.trim()
  if (filters.levels.length) query.levels = EVENT_LEVELS.filter((l) => filters.levels.includes(l)).join(',')
  const providers = splitList(filters.providers)
  if (providers.length) query.providers = providers.join(',')
  const ids = splitList(filters.eventIds)
  if (ids.length) query.event_ids = ids.join(',')
  const since = localInputToRfc3339(filters.since)
  if (since) query.since = since
  const until = localInputToRfc3339(filters.until)
  if (until) query.until = until
  return query
}

/** Paramètres d'une page ; sans curseur, la page la plus récente. */
export function readQuery(filters: EventLogFilters, cursor?: number | null, pageSize: number = DEFAULT_PAGE_SIZE): ReadQuery {
  const query: ReadQuery = { ...commonQuery(filters), page_size: pageSize }
  if (cursor !== undefined && cursor !== null) query.cursor = cursor
  return query
}

export function exportQuery(filters: EventLogFilters, format: ExportFormat): ExportQuery {
  return { ...commonQuery(filters), format }
}

/** Nom de fichier tiré de `Content-Disposition`, sinon construit. */
export function exportFileName(disposition: string | null, fallbackBase: string, format: ExportFormat): string {
  const match = disposition?.match(/filename\*?=(?:UTF-8'')?"?([^";]+)"?/i)
  if (match?.[1]) {
    try {
      return decodeURIComponent(match[1])
    } catch {
      return match[1]
    }
  }
  return `${fallbackBase.replace(/[^\w.-]+/g, '_')}.${format}`
}

/** Propose un fichier au navigateur. */
export function saveBlob(blob: Blob, fileName: string): void {
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = fileName
  document.body.appendChild(link)
  link.click()
  link.remove()
  setTimeout(() => URL.revokeObjectURL(url), 0)
}

/** Clé de traduction d'une erreur de lecture, d'après le `code` stable du serveur. */
export function eventLogErrorKey(code: string | undefined, status: number | undefined): string {
  switch (code) {
    case 'forbidden':
      return 'events.errors.forbidden'
    case 'machine_offline':
      return 'events.errors.offline'
    case 'machine_disabled':
      return 'events.errors.disabled'
    case 'agent_timeout':
      return 'events.errors.timeout'
    case 'agent_disconnected':
      return 'events.errors.disconnected'
    case 'agent_error':
    case 'agent_unexpected_reply':
      return 'events.errors.agent'
    case 'not_found':
      return 'events.errors.notFound'
    case 'invalid':
      return 'events.errors.invalid'
    case 'export_in_progress':
      return 'events.errors.exportInProgress'
    case 'exports_busy':
      return 'events.errors.exportsBusy'
    case 'export_too_large':
      return 'events.errors.exportTooLarge'
    case 'export_timeout':
      return 'events.errors.exportTimeout'
    default:
      if (status === 403) return 'events.errors.forbidden'
      if (status === 409) return 'events.errors.offline'
      return 'events.errors.generic'
  }
}

/** Texte d'un journal en clair (mêmes paramètres que `t` de vue-i18n). */
type Translate = (key: string, params?: Record<string, unknown>) => string

const MAX_AGENT_MESSAGE = 500

/**
 * Texte d'une erreur de lecture ou d'export. Journal désactivé ou indisponible sur le poste (code
 * `log_unavailable`, rendu par le serveur directement ou cité dans une `agent_error`) : le message de
 * l'agent est affiché, borné ; sans message, une phrase générale. Tout autre code : `eventLogErrorKey`.
 */
export function eventLogErrorText(error: unknown, status: number | undefined, t: Translate): string {
  const body = (error ?? {}) as { code?: unknown; message?: unknown }
  const code = typeof body.code === 'string' ? body.code : undefined
  const raw = typeof body.message === 'string' ? body.message : ''
  const cited = code === 'agent_error' && /\blog_unavailable\b/i.test(raw)
  if (code === 'log_unavailable' || cited) {
    // Code cité en tête du message (« log_unavailable : … ») : retiré, il est déjà dit par la phrase.
    const message = raw.replace(/^\s*log_unavailable\s*[:—-]?\s*/i, '').trim().slice(0, MAX_AGENT_MESSAGE)
    return message ? t('events.errors.logUnavailableMessage', { message }) : t('events.errors.logUnavailable')
  }
  return t(eventLogErrorKey(code, status))
}

export const EVENT_LOG_ERROR_KEYS = [
  'events.errors.forbidden',
  'events.errors.offline',
  'events.errors.disabled',
  'events.errors.timeout',
  'events.errors.disconnected',
  'events.errors.agent',
  'events.errors.notFound',
  'events.errors.invalid',
  'events.errors.exportInProgress',
  'events.errors.exportTooLarge',
  'events.errors.exportTimeout',
  'events.errors.generic',
  'events.errors.logUnavailable',
  'events.errors.logUnavailableMessage',
] as const
