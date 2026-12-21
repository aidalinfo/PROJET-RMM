// État en direct d'une exécution, paramètres d'URL des écrans d'exécution et filtres des journaux.
import { readFileSync } from 'node:fs'

import { describe, expect, it } from 'vitest'

import { applyEvent, finishedOutcome, fromResults, machineState, resultOutcome, type ResultStatus, runPhase, summarize, summaryParts, waitingReasons } from '../../app/utils/execution-state'
import { executionLink, parseIdList } from '../../app/utils/execution-route'
import { emptyFilters, eventLogErrorKey, exportFileName, exportQuery, lastDayErrors, readQuery, toLocalInput, validateFilters } from '../../app/utils/event-log-query'
import { apiBaseUrl } from '../../app/utils/rmm-client'

const A = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const B = 'bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb'
const result = (machine_id: string, status: 'pending' | 'running' | 'offline' | 'completed', stdout = '') => ({ machine_id, status, stdout, stderr: '', output_truncated: false })

describe('état en direct', () => {
  it('un snapshot remplace tout ; la sortie s’ajoute dans l’ordre et passe la machine « en cours »', () => {
    let s = fromResults([result(A, 'completed', 'ancien')])
    s = applyEvent(s, { type: 'snapshot', results: [result(A, 'pending'), result(B, 'offline')] })
    expect(s[A]?.output).toEqual([])
    s = applyEvent(s, { type: 'output', machine_id: A, seq: 0, stream: 'stdout', data: 'un ' })
    s = applyEvent(s, { type: 'output', machine_id: A, seq: 1, stream: 'stdout', data: 'deux\n' })
    s = applyEvent(s, { type: 'output', machine_id: A, seq: 2, stream: 'stderr', data: 'attention\n' })
    expect(s[A]?.status).toBe('running')
    expect(s[A]?.output).toEqual([
      { stream: 'stdout', data: 'un deux\n' },
      { stream: 'stderr', data: 'attention\n' },
    ])
  })

  it('un morceau déjà reçu (même seq) est ignoré', () => {
    let s = fromResults([result(A, 'running')])
    const chunk = { type: 'output' as const, machine_id: A, seq: 3, stream: 'stdout' as const, data: 'x' }
    s = applyEvent(applyEvent(s, chunk), chunk)
    expect(s[A]?.output).toEqual([{ stream: 'stdout', data: 'x' }])
  })

  it('finished donne statut, code de retour et durée ; le résumé compte les hors ligne à part', () => {
    let s = fromResults([result(A, 'running'), result(B, 'offline')])
    s = applyEvent(s, { type: 'finished', machine_id: A, status: 'completed', exit_code: 0, duration_ms: 1530, output_truncated: true })
    expect(s[A]).toMatchObject({ status: 'completed', exitCode: 0, durationMs: 1530, outputTruncated: true })
    expect(summarize(s)).toEqual({ total: 2, active: 0, queued: 0, done: 2, succeeded: 1, failed: 0, offline: 1, cancelled: 0 })
    expect(applyEvent(s, { type: 'end' })).toBe(s)
  })
})

// Table de cas commune avec le serveur (`ResultStatus::outcome`, bilan de `GET /executions`), #125.
const OUTCOMES = JSON.parse(readFileSync(new URL('../../../../packages/shared/fixtures/result-outcomes.json', import.meta.url), 'utf8')) as {
  cases: { label: string; status: ResultStatus; exit_code: number | null; outcome: string; state: string }[]
}

describe('état d’une machine dans le bilan (#125)', () => {
  it.each(OUTCOMES.cases)('$label : $outcome, affiché $state', ({ status, exit_code, outcome, state }) => {
    expect(resultOutcome(status, exit_code)).toBe(outcome)
    expect(machineState(status, exit_code)).toBe(state)
  })

  it('réussi, échec, en file, planifié, hors ligne : la machine en file ou planifiée compte en cours, jamais en échec', () => {
    const run = (machine_id: string, status: ResultStatus, exit_code?: number) => ({ machine_id, status, exit_code, stdout: '', stderr: '', output_truncated: false, machine_deleted: false })
    const C = 'cccccccc-cccc-4ccc-8ccc-cccccccccccc'
    const D = 'dddddddd-dddd-4ddd-8ddd-dddddddddddd'
    const E = 'eeeeeeee-eeee-4eee-8eee-eeeeeeeeeeee'
    const s = fromResults([run(A, 'completed', 0), run(B, 'completed', 1), run(C, 'queued'), run(D, 'pending'), run(E, 'offline')])
    expect(summarize(s)).toEqual({ total: 5, active: 2, queued: 1, done: 3, succeeded: 1, failed: 1, offline: 1, cancelled: 0 })
  })

  it('résumé du détail : Réussites · Échecs · En cours · En attente · Non exécutés · Annulés, sans les zéros', () => {
    const base = { total: 0, active: 0, queued: 0, done: 0, succeeded: 0, failed: 0, offline: 0, cancelled: 0 }
    expect(summaryParts({ ...base, total: 9, active: 3, queued: 2, succeeded: 2, failed: 1, offline: 1, cancelled: 2 })).toEqual([
      { kind: 'succeeded', count: 2 },
      { kind: 'failed', count: 1 },
      { kind: 'running', count: 1 },
      { kind: 'waiting', count: 2 },
      { kind: 'notRun', count: 1 },
      { kind: 'cancelled', count: 2 },
    ])
    expect(summaryParts({ ...base, total: 2, failed: 2 })).toEqual([{ kind: 'failed', count: 2 }])
  })

  it('en-tête : en cours, en attente de rattrapage (seules restent des machines en attente), annulée, terminée', () => {
    const base = { total: 3, active: 0, queued: 0, done: 3, succeeded: 0, failed: 0, offline: 0, cancelled: 0 }
    expect(runPhase({ ...base, active: 2, queued: 1, succeeded: 1 })).toBe('running')
    expect(runPhase({ ...base, active: 2, queued: 2, succeeded: 1 })).toBe('waiting')
    expect(runPhase({ ...base, cancelled: 3 })).toBe('cancelled')
    expect(runPhase({ ...base, cancelled: 2, failed: 1 })).toBe('finished')
    expect(runPhase({ ...base, succeeded: 3 })).toBe('finished')
  })
})

describe('paramètres d’URL', () => {
  it('lit ?machines= (virgules ou paramètre répété), écarte les identifiants invalides et les doublons', () => {
    expect(parseIdList(`${A},${B.toUpperCase()}, nimporte, ${A}`)).toEqual([A, B])
    expect(parseIdList([A, B])).toEqual([A, B])
    expect(parseIdList(undefined)).toEqual([])
  })

  it('construit le lien de lancement', () => {
    expect(executionLink([A, B])).toBe(`/executions/new?machines=${A}%2C${B}`)
    expect(executionLink([], A)).toBe(`/executions/new?script=${A}`)
  })

  it('base de l’API : même origine ou base configurée', () => {
    expect(apiBaseUrl('', 'https://console.exemple.fr')).toBe('https://console.exemple.fr/api/v1')
    expect(apiBaseUrl('https://api.exemple.fr/', 'https://console.exemple.fr')).toBe('https://api.exemple.fr/api/v1')
  })
})

describe('filtres des journaux', () => {
  it('traduit les filtres en paramètres de lecture paginée', () => {
    const f = { ...emptyFilters('application'), levels: ['error' as const, 'critical' as const], providers: ' Disk , Service Control Manager ', eventIds: '7036, 41' }
    expect(readQuery(f)).toEqual({ log: 'application', levels: 'critical,error', providers: 'Disk,Service Control Manager', event_ids: '7036,41', page_size: 50 })
    expect(readQuery(f, 1234, 20)).toMatchObject({ cursor: 1234, page_size: 20 })
    expect(readQuery({ ...emptyFilters('channel'), channel: 'Microsoft-Windows-PowerShell/Operational' })).toMatchObject({ log: 'channel', channel: 'Microsoft-Windows-PowerShell/Operational' })
    expect(exportQuery(emptyFilters('system'), 'json')).toEqual({ log: 'system', format: 'json' })
  })

  it('raccourci « erreurs des dernières 24 h »', () => {
    const now = new Date('2026-11-27T12:00:00Z')
    const f = lastDayErrors(emptyFilters('system'), now)
    expect(f.levels).toEqual(['critical', 'error'])
    expect(readQuery(f).since).toBe('2026-11-26T12:00:00.000Z')
    expect(f.since).toBe(toLocalInput(new Date('2026-11-26T12:00:00Z')))
  })

  it('signale les saisies invalides avant d’interroger l’agent', () => {
    expect(validateFilters(emptyFilters('channel'))).toBe('channelRequired')
    expect(validateFilters({ ...emptyFilters(), eventIds: '41, abc' })).toBe('eventIdsInvalid')
    expect(validateFilters({ ...emptyFilters(), since: '2026-11-27T10:00', until: '2026-11-26T10:00' })).toBe('rangeInvalid')
    expect(validateFilters(emptyFilters())).toBeNull()
  })

  it('choisit le message d’une lecture refusée d’après le code stable du serveur', () => {
    expect(eventLogErrorKey('forbidden', 403)).toBe('events.errors.forbidden')
    expect(eventLogErrorKey('machine_offline', 409)).toBe('events.errors.offline')
    expect(eventLogErrorKey('machine_disabled', 409)).toBe('events.errors.disabled')
    expect(eventLogErrorKey('agent_timeout', 504)).toBe('events.errors.timeout')
    expect(eventLogErrorKey(undefined, 403)).toBe('events.errors.forbidden')
    expect(eventLogErrorKey(undefined, 500)).toBe('events.errors.generic')
    // #114 : export déjà en cours sur l'appareil (409), pas « hors ligne » ; volume et durée bornés.
    expect(eventLogErrorKey('export_in_progress', 409)).toBe('events.errors.exportInProgress')
    expect(eventLogErrorKey('exports_busy', 409)).toBe('events.errors.exportsBusy')
    expect(eventLogErrorKey('export_too_large', 422)).toBe('events.errors.exportTooLarge')
    expect(eventLogErrorKey('export_timeout', 504)).toBe('events.errors.exportTimeout')
  })

  it('nom du fichier exporté : celui du serveur, sinon construit', () => {
    expect(exportFileName('attachment; filename="pc-01-system.csv"', 'x', 'csv')).toBe('pc-01-system.csv')
    expect(exportFileName(null, 'PC 01-system-2026-11-27', 'json')).toBe('PC_01-system-2026-11-27.json')
  })
})

describe('bilan final et motifs d’attente (recette du 9/12)', () => {
  const base = { total: 0, active: 0, queued: 0, done: 0, succeeded: 0, failed: 0, offline: 0, cancelled: 0 }
  it('le bilan final suit la pire issue : échec, puis non exécuté, puis annulé', () => {
    expect(finishedOutcome({ ...base, total: 3, failed: 1, offline: 1, succeeded: 1 })).toBe('failed')
    expect(finishedOutcome({ ...base, total: 3, offline: 1, succeeded: 2 })).toBe('notRun')
    expect(finishedOutcome({ ...base, total: 2, cancelled: 1, succeeded: 1 })).toBe('partial')
    expect(finishedOutcome({ ...base, total: 2, succeeded: 2 })).toBe('succeeded')
  })

  it('les motifs d’attente viennent du serveur, dans un ordre fixe, sans motif à zéro', () => {
    const r = (machine_id: string, status: ResultStatus, waiting_reason?: string) => ({ machine_id, status, waiting_reason, stdout: '', stderr: '', output_truncated: false, machine_deleted: false })
    const state = fromResults([r('a', 'queued', 'maintenance_window'), r('b', 'queued', 'offline'), r('c', 'queued', 'offline'), r('d', 'queued'), r('e', 'completed')] as never)
    expect(waitingReasons(state)).toEqual([
      { reason: 'offline', count: 2 },
      { reason: 'maintenance_window', count: 1 },
      { reason: 'unknown', count: 1 },
    ])
  })
})
