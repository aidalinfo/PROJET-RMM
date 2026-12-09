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
/** Motif d'attente d'un passage planifié pas encore envoyé, rendu par le serveur (recette du 9/12). */
export type WaitingReason = Schemas['WaitingReasonDto']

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
  /** Pourquoi un passage `queued` attend (serveur) ; `null` sinon, ou serveur plus ancien. */
  waitingReason: WaitingReason | null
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
export type ResultOutcome = 'succeeded' | 'failed' | 'active' | 'offline' | 'cancelled'

/**
 * Seule règle de la console pour le bilan d'une exécution (liste et détail), alignée sur
 * `ResultStatus::outcome` du serveur, qui compte le bilan de `GET /executions` ; la table
 * `packages/shared/fixtures/result-outcomes.json` vérifie les deux.
 *
 * Une machine réussit si elle termine avec le code 0. En file (passage planifié pas encore envoyé),
 * envoyée ou en cours, elle compte « en cours », jamais en échec. Hors ligne au lancement est un état
 * à part, comme l'annulation (ni réussie ni en échec, arbitrage de la designeuse). Le reste (code non
 * nul, délai dépassé, échec) échoue.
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
    case 'cancelled':
      return 'cancelled'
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
    waitingReason: result.status === 'queued' ? (result.waiting_reason ?? null) : null,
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
          waitingReason: null,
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
  /** Pas encore finies : en file, envoyées ou en cours. */
  active: number
  /** Parmi `active`, celles en file : partiront au retour de la machine. */
  queued: number
  done: number
  succeeded: number
  failed: number
  offline: number
  cancelled: number
}

/**
 * État affiché d'une machine (#125, arbitrage de la designeuse), dérivé de [`resultOutcome`] :
 * - `waiting_offline` : en file, partira au retour de la machine (« En attente : hors ligne ») ;
 *   compte « en cours » dans le bilan, jamais en échec ;
 * - `not_run_offline` : hors ligne au lancement, ou rattrapage expiré (« Non exécuté : hors ligne ») ;
 *   jamais un échec ;
 * - `cancelled` : annulée, en gris, ni réussie ni en échec ;
 * - `running` : envoyée ou en cours ; `succeeded` ; `failed` (seul état en rouge d'erreur, délai
 *   dépassé compris).
 */
export type MachineState = 'succeeded' | 'failed' | 'running' | 'waiting_offline' | 'not_run_offline' | 'cancelled'

export function machineState(status: ResultStatus, exitCode: number | null | undefined): MachineState {
  if (status === 'queued') return 'waiting_offline'
  const outcome = resultOutcome(status, exitCode)
  if (outcome === 'active') return 'running'
  if (outcome === 'offline') return 'not_run_offline'
  return outcome
}

/** Compteurs de l'en-tête du suivi, par la règle du bilan ([`resultOutcome`]). */
export function summarize(state: RunState): RunSummary {
  const summary: RunSummary = { total: 0, active: 0, queued: 0, done: 0, succeeded: 0, failed: 0, offline: 0, cancelled: 0 }
  for (const run of Object.values(state)) {
    summary.total += 1
    if (run.status === 'queued') summary.queued += 1
    summary[resultOutcome(run.status, run.exitCode)] += 1
  }
  summary.done = summary.total - summary.active
  return summary
}

export type SummaryPartKind = 'succeeded' | 'failed' | 'running' | 'waiting' | 'notRun' | 'cancelled'

/**
 * Résumé de l'en-tête du détail (#125, arbitrage de la designeuse) : « Réussites · Échecs · En cours ·
 * En attente · Non exécutés · Annulés », dans cet ordre, sans les comptes à zéro. Mêmes catégories que
 * le bilan de la liste (`resultSummary`).
 */
export function summaryParts(s: RunSummary): { kind: SummaryPartKind; count: number }[] {
  const parts: [SummaryPartKind, number][] = [
    ['succeeded', s.succeeded],
    ['failed', s.failed],
    ['running', s.active - s.queued],
    ['waiting', s.queued],
    ['notRun', s.offline],
    ['cancelled', s.cancelled],
  ]
  return parts.filter(([, n]) => n > 0).map(([kind, count]) => ({ kind, count }))
}

/**
 * État de l'en-tête du détail : `waiting` quand seules restent des machines en attente de leur retour
 * (« En attente de rattrapage », horloge fixe, avertissement : plus de pastille « En cours ») ;
 * `cancelled` quand toutes les machines sont annulées.
 */
export type RunPhase = 'running' | 'waiting' | 'cancelled' | 'finished'

export function runPhase(s: RunSummary): RunPhase {
  if (s.active > s.queued) return 'running'
  if (s.queued > 0) return 'waiting'
  if (s.total > 0 && s.cancelled === s.total) return 'cancelled'
  return 'finished'
}

/**
 * Bilan d'une exécution terminée (recette du 9/12, écart E) : l'icône et le texte de l'en-tête suivent
 * le bilan, jamais de coche verte s'il y a un échec ou une machine non exécutée.
 * - `failed` : au moins un échec (rouge) ;
 * - `notRun` : pas d'échec, au moins une machine non exécutée (avertissement) ;
 * - `partial` : ni échec ni non exécutée, mais des annulées à côté de réussites (gris) ;
 * - `succeeded` : toutes réussies (vert).
 */
export type FinishedOutcome = 'failed' | 'notRun' | 'partial' | 'succeeded'

export function finishedOutcome(s: RunSummary): FinishedOutcome {
  if (s.failed > 0) return 'failed'
  if (s.offline > 0) return 'notRun'
  if (s.succeeded < s.total) return 'partial'
  return 'succeeded'
}

/** Ordre des motifs d'attente dans l'en-tête ; `unknown` : serveur qui ne rend pas le motif. */
export const WAITING_REASONS = ['offline', 'maintenance_window', 'disabled', 'dispatching', 'unknown'] as const
export type WaitingReasonKey = (typeof WAITING_REASONS)[number]

/** Machines en attente de leur passage, par motif réel (serveur), sans les motifs à zéro. */
export function waitingReasons(state: RunState): { reason: WaitingReasonKey; count: number }[] {
  const counts = new Map<WaitingReasonKey, number>()
  for (const run of Object.values(state)) {
    if (run.status !== 'queued') continue
    const key: WaitingReasonKey = run.waitingReason ?? 'unknown'
    counts.set(key, (counts.get(key) ?? 0) + 1)
  }
  return WAITING_REASONS.filter((r) => counts.has(r)).map((reason) => ({ reason, count: counts.get(reason) ?? 0 }))
}

/** Sortie complète d'une machine, en texte brut (copie). */
export function outputText(run: MachineRun): string {
  return run.output.map((c) => c.data).join('')
}
