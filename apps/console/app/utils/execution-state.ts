// État en direct d'une exécution, machine par machine, construit à partir des événements du flux SSE
// (`snapshot`, `output`, `finished`) ou des résultats enregistrés (`GET /executions/{id}/results`).

import type { Schemas } from '@rmm/api-client'

import type { ExecutionEvent } from '~/utils/sse'

export type ResultStatus = Schemas['ResultStatusDto']
export type Shell = Schemas['ShellDto']
export type ExecContext = Schemas['ExecContextDto']

export const SHELLS: readonly Shell[] = ['powershell', 'cmd', 'sh', 'bash']
export const CONTEXTS: readonly ExecContext[] = ['system', 'logged_on_user']
export type OutputStream = Schemas['OutputStreamDto']

export interface OutputChunk {
  stream: OutputStream
  data: string
}

export interface MachineRun {
  machineId: string
  /** Nom d'hôte rendu avec le résultat (conservé si la machine a été retirée du parc). */
  hostname: string | null
  /** La machine a été retirée du parc : la ligne reste son historique (ADR 0012). */
  machineDeleted: boolean
  status: ResultStatus
  /** Sortie dans l'ordre d'arrivée (stdout et stderr entrelacés). */
  output: OutputChunk[]
  exitCode: number | null
  durationMs: number | null
  failureReason: string | null
  outputTruncated: boolean
  /** Dernier numéro de morceau reçu : un morceau déjà vu (reconnexion) est ignoré. */
  lastSeq: number
}

/** État par machine, dans l'ordre des résultats. */
export type RunState = Record<string, MachineRun>

export const RESULT_STATUSES: readonly ResultStatus[] = ['queued', 'pending', 'running', 'completed', 'timed_out', 'cancelled', 'failed', 'offline']

/** La machine n'a pas encore terminé. */
export function isActive(status: ResultStatus): boolean {
  return status === 'pending' || status === 'running'
}

function fromResult(result: Schemas['ExecutionResultDto']): MachineRun {
  const output: OutputChunk[] = []
  if (result.stdout) output.push({ stream: 'stdout', data: result.stdout })
  if (result.stderr) output.push({ stream: 'stderr', data: result.stderr })
  return {
    machineId: result.machine_id,
    hostname: result.hostname ?? null,
    machineDeleted: result.machine_deleted,
    status: result.status,
    output,
    exitCode: result.exit_code ?? null,
    durationMs: result.duration_ms ?? null,
    failureReason: result.failure_reason ?? null,
    outputTruncated: result.output_truncated,
    lastSeq: -1,
  }
}

/** État complet à partir des résultats enregistrés (remplace tout l'état existant). */
export function fromResults(results: Schemas['ExecutionResultDto'][]): RunState {
  const state: RunState = {}
  for (const result of results) state[result.machine_id] = fromResult(result)
  return state
}

/** Applique un événement du flux ; rend un nouvel état (l'ancien n'est pas modifié). */
export function applyEvent(state: RunState, event: ExecutionEvent): RunState {
  switch (event.type) {
    case 'snapshot':
      return fromResults(event.results)
    case 'output': {
      const current = state[event.machine_id]
      if (!current) return state
      if (event.seq <= current.lastSeq) return state
      const output = [...current.output]
      const last = output[output.length - 1]
      if (last && last.stream === event.stream) output[output.length - 1] = { stream: last.stream, data: last.data + event.data }
      else output.push({ stream: event.stream, data: event.data })
      const status: ResultStatus = current.status === 'pending' ? 'running' : current.status
      return { ...state, [event.machine_id]: { ...current, output, status, lastSeq: event.seq } }
    }
    case 'finished': {
      const current = state[event.machine_id]
      if (!current) return state
      return {
        ...state,
        [event.machine_id]: {
          ...current,
          status: event.status,
          exitCode: event.exit_code ?? null,
          durationMs: event.duration_ms,
          failureReason: event.failure_reason ?? null,
          outputTruncated: event.output_truncated,
        },
      }
    }
    default:
      // `lagged` et `end` sont des signaux pour le lecteur du flux, pas des changements d'état.
      return state
  }
}

export interface RunSummary {
  total: number
  active: number
  done: number
  succeeded: number
  failed: number
  offline: number
}

/** Compteurs de l'en-tête du suivi. Une machine réussit si elle termine avec le code 0. */
export function summarize(state: RunState): RunSummary {
  const runs = Object.values(state)
  const offline = runs.filter((r) => r.status === 'offline').length
  const active = runs.filter((r) => isActive(r.status)).length
  const succeeded = runs.filter((r) => r.status === 'completed' && r.exitCode === 0).length
  return {
    total: runs.length,
    active,
    done: runs.length - active,
    succeeded,
    failed: runs.length - active - succeeded - offline,
    offline,
  }
}

/** Sortie complète d'une machine, en texte brut (copie). */
export function outputText(run: MachineRun): string {
  return run.output.map((c) => c.data).join('')
}
