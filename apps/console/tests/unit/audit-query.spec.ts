// Filtres du journal d'audit portés par l'URL et traduits en paramètres de GET /audit.
import { describe, expect, it } from 'vitest'

import { auditRecordingId, parseAuditQuery, toAuditApiQuery, toAuditRouteQuery } from '../../app/utils/audit-query'

describe('journal d’audit : filtres', () => {
  it('famille → préfixe d’action, dates locales → RFC 3339, fin exclue au lendemain', () => {
    const f = parseAuditQuery({ family: 'machine', outcome: 'denied', actor: 'u1', target_kind: 'machine', target_id: 'm1', since: '2026-11-01', until: '2026-11-02', offset: '50' })
    const q = toAuditApiQuery(f)
    expect(q).toMatchObject({ action: 'machine.', outcome: 'denied', actor_id: 'u1', target_kind: 'machine', target_id: 'm1', limit: 50, offset: 50 })
    expect(new Date(q.since as string).getTime()).toBe(new Date(2026, 10, 1).getTime())
    expect(new Date(q.until as string).getTime()).toBe(new Date(2026, 10, 3).getTime())
  })

  it('famille « Bureau » (#48) : préfixe `desktop.` de l’API', () => {
    expect(toAuditApiQuery(parseAuditQuery({ family: 'desktop' }))).toEqual({ action: 'desktop.', limit: 50, offset: 0 })
  })

  it('origine « Agents IA » : via=mcp, combinable avec une famille ; toute autre valeur ignorée', () => {
    const f = parseAuditQuery({ via: 'mcp', family: 'command' })
    expect(f.via).toBe('mcp')
    expect(toAuditApiQuery(f)).toEqual({ via: 'mcp', action: 'command.', limit: 50, offset: 0 })
    expect(toAuditRouteQuery(f)).toEqual({ via: 'mcp', family: 'command' })
    expect(parseAuditQuery({ via: 'console' }).via).toBe('')
    expect(toAuditApiQuery(parseAuditQuery({ via: 'console' }))).toEqual({ limit: 50, offset: 0 })
  })

  it('valeurs invalides ignorées, aller-retour de l’URL', () => {
    expect(parseAuditQuery({ family: 'tout', outcome: 'ok', since: 'hier' })).toMatchObject({ family: '', outcome: '', since: '' })
    const query = { family: 'ip_allowlist', outcome: 'success', since: '2026-11-01' }
    expect(toAuditRouteQuery(parseAuditQuery(query))).toEqual(query)
    expect(toAuditApiQuery(parseAuditQuery({}))).toEqual({ limit: 50, offset: 0 })
  })
})

describe('journal d’audit : enregistrement de terminal cité', () => {
  it('terminal.close et terminal.recording.* : recording_id ; terminal.open : session_id si enregistrée', () => {
    expect(auditRecordingId('terminal.close', { session_id: 's1', recording_id: 's1' })).toBe('s1')
    expect(auditRecordingId('terminal.close', { session_id: 's1' })).toBeNull()
    expect(auditRecordingId('terminal.open', { session_id: 's1', recorded: true })).toBe('s1')
    expect(auditRecordingId('terminal.open', { session_id: 's1', recorded: false })).toBeNull()
    expect(auditRecordingId('terminal.open', { session_id: 's1' })).toBeNull()
    expect(auditRecordingId('terminal.recording.read', { recording_id: 'r1' })).toBe('r1')
    expect(auditRecordingId('desktop.close', { recording_id: 'r1' })).toBeNull()
    expect(auditRecordingId('terminal.close', null)).toBeNull()
  })
})
