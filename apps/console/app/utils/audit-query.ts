// Filtres du journal d'audit (`GET /audit`) portés par l'URL. Les familles d'action correspondent aux
// préfixes des noms d'action stables du serveur (`machine.disable` → famille `machine`, filtre
// `action=machine.`). L'origine (`via=mcp`, « Agents IA », MCP v2) est un filtre à part, combinable avec
// une famille : elle retient les entrées dont `details.via = "mcp"`.
import type { LocationQuery, LocationQueryRaw } from 'vue-router'

export const AUDIT_PAGE_SIZE = 50
export const AUDIT_FAMILIES = ['machine', 'agent', 'group', 'enrollment_token', 'ip_allowlist', 'command', 'script', 'terminal', 'desktop', 'eventlog', 'authz', 'operator_ip'] as const
export const AUDIT_OUTCOMES = ['success', 'failure', 'denied'] as const
export const AUDIT_TARGET_KINDS = ['machine', 'group', 'enrollment_token', 'ip_entry', 'script', 'command_job', 'relay_session', 'terminal_recording'] as const
/** Origines filtrables (`GET /audit?via=`) : `mcp` = actions faites par un agent IA. */
export const AUDIT_VIAS = ['mcp'] as const

export type AuditFamily = (typeof AUDIT_FAMILIES)[number]
export type AuditOutcome = (typeof AUDIT_OUTCOMES)[number]
export type AuditVia = (typeof AUDIT_VIAS)[number]

export interface AuditFilters {
  family: AuditFamily | ''
  outcome: AuditOutcome | ''
  via: AuditVia | ''
  actor: string
  targetKind: string
  targetId: string
  /** Jours `AAAA-MM-JJ` (fuseau du navigateur), bornes incluses. */
  since: string
  until: string
  offset: number
  limit: number
}

const DAY_RE = /^\d{4}-\d{2}-\d{2}$/

function one(value: LocationQuery[string] | undefined): string {
  const v = Array.isArray(value) ? value[0] : value
  return typeof v === 'string' ? v : ''
}

export function auditFamily(action: string): string {
  return action.split('.')[0] ?? action
}

export function parseAuditQuery(query: LocationQuery): AuditFilters {
  const family = one(query.family)
  const outcome = one(query.outcome)
  const via = one(query.via)
  const offset = Number.parseInt(one(query.offset), 10)
  const since = one(query.since)
  const until = one(query.until)
  return {
    family: (AUDIT_FAMILIES as readonly string[]).includes(family) ? (family as AuditFamily) : '',
    outcome: (AUDIT_OUTCOMES as readonly string[]).includes(outcome) ? (outcome as AuditOutcome) : '',
    via: (AUDIT_VIAS as readonly string[]).includes(via) ? (via as AuditVia) : '',
    actor: one(query.actor).slice(0, 100),
    targetKind: one(query.target_kind).slice(0, 50),
    targetId: one(query.target_id).slice(0, 100),
    since: DAY_RE.test(since) ? since : '',
    until: DAY_RE.test(until) ? until : '',
    offset: Number.isFinite(offset) && offset > 0 ? offset : 0,
    limit: AUDIT_PAGE_SIZE,
  }
}

export function toAuditRouteQuery(f: AuditFilters): LocationQueryRaw {
  const q: LocationQueryRaw = {}
  if (f.family) q.family = f.family
  if (f.outcome) q.outcome = f.outcome
  if (f.via) q.via = f.via
  if (f.actor) q.actor = f.actor
  if (f.targetKind) q.target_kind = f.targetKind
  if (f.targetId) q.target_id = f.targetId
  if (f.since) q.since = f.since
  if (f.until) q.until = f.until
  if (f.offset > 0) q.offset = String(f.offset)
  return q
}

/** Début du jour local `AAAA-MM-JJ`, en RFC 3339 (UTC). */
export function startOfLocalDay(day: string): string {
  const [y, m, d] = day.split('-').map(Number)
  return new Date(y ?? 1970, (m ?? 1) - 1, d ?? 1).toISOString()
}

export interface AuditApiQuery {
  action?: string
  actor_id?: string
  target_kind?: string
  target_id?: string
  outcome?: AuditOutcome
  via?: AuditVia
  since?: string
  until?: string
  limit: number
  offset: number
}

/** Paramètres de `GET /audit` : `until` est exclu par l'API, on passe le lendemain du jour choisi. */
export function toAuditApiQuery(f: AuditFilters): AuditApiQuery {
  const q: AuditApiQuery = { limit: f.limit, offset: f.offset }
  if (f.family) q.action = `${f.family}.`
  if (f.outcome) q.outcome = f.outcome
  if (f.via) q.via = f.via
  if (f.actor) q.actor_id = f.actor
  if (f.targetKind) q.target_kind = f.targetKind
  if (f.targetId) q.target_id = f.targetId
  if (f.since) q.since = startOfLocalDay(f.since)
  if (f.until) {
    const [y, m, d] = f.until.split('-').map(Number)
    q.until = new Date(y ?? 1970, (m ?? 1) - 1, (d ?? 1) + 1).toISOString()
  }
  return q
}

/**
 * Enregistrement de terminal (ADR 0024) cité par un événement d'audit, ou `null` : `terminal.close` porte
 * `recording_id` quand la session a été enregistrée ; `terminal.open` porte `session_id` (identifiant de
 * l'enregistrement) sauf si `recorded` vaut `false` ; `terminal.recording.*` portent `recording_id`.
 */
export function auditRecordingId(action: string, details: unknown): string | null {
  if (!details || typeof details !== 'object') return null
  const d = details as Record<string, unknown>
  const id = (v: unknown) => (typeof v === 'string' && v ? v : null)
  if (action === 'terminal.close' || action.startsWith('terminal.recording.')) return id(d.recording_id)
  if (action === 'terminal.open') return d.recorded === true ? id(d.session_id) : null
  return null
}
