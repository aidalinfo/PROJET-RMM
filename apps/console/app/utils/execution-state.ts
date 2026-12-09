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

/** L'agent a l'ordre et n'a pas encore terminé : une sortie peut encore arriver. */
export function isActive(status: ResultStatus): boolean {
  return status === 'pending' || status === 'running'
}

/** État d'une machine pour le bilan d'une exécution (#125). */
export type ResultOutcome = 'succeeded' | 'failed' | 'active' | 'offline'

/**
 * Seule règle de la console pour le bilan d'une exécution (liste et détail), alignée sur
 * `ResultStatus::outcome` du serveur, qui compte le bilan de `GET /executions` ; la table
 * `packages/shared/fixtures/result-outcomes.json` vérifie les deux.
 *
 * Une machine réussit si elle termine avec le code 0. En file (passage planifié pas encore envoyé),
 * envoyée ou en cours, elle compte « en cours », jamais en échec. Hors ligne au lancement est un état
 * à part. Le reste (code non nul, délai dépassé, annulée, échec) échoue.
 */
export function resultOutcome(status: ResultStatus, exitCode: number | null | undefined): ResultOutcome {
  switch (status) {
    case 'completed':
      return exitCode === 0 ? 'succeeded' : 'failed'
    case 'queued':
    case 'pending':
    case 'running':
      return 'active'
    case 'offline':
      return 'offline'
    default:
      return 'failed'
  }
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

/**
 * État affiché d'une machine (#125, arbitrage de la designeuse), dérivé de [`resultOutcome`] :
 * - `waiting_offline` : en file, partira au retour de la machine (« En attente : hors ligne ») ;
 *   compte « en cours » dans le bilan, jamais en échec ;
 * - `not_run_offline` : hors ligne au lancement, ou rattrapage expiré (« Non exécuté : hors ligne ») ;
 *   jamais un échec ;
 * - `running` : envoyée ou en cours ; `succeeded` ; `failed` (seul état en rouge d'erreur).
 */
export type MachineState = 'succeeded' | 'failed' | 'running' | 'waiting_offline' | 'not_run_offline'

export function machineState(status: ResultStatus, exitCode: number | null | undefined): MachineState {
  if (status === 'queued') return 'waiting_offline'
  const outcome = resultOutcome(status, exitCode)
  if (outcome === 'active') return 'running'
  if (outcome === 'offline') return 'not_run_offline'
  return outcome
}

/** Compteurs de l'en-tête du suivi, par la règle du bilan ([`resultOutcome`]). */
export function summarize(state: RunState): RunSummary {
  const summary: RunSummary = { total: 0, active: 0, done: 0, succeeded: 0, failed: 0, offline: 0 }
  for (const run of Object.values(state)) {
    summary.total += 1
    summary[resultOutcome(run.status, run.exitCode)] += 1
  }
  summary.done = summary.total - summary.active
  return summary
}

/** Sortie complète d'une machine, en texte brut (copie). */
export function outputText(run: MachineRun): string {
  return run.output.map((c) => c.data).join('')
}
