// Bilan d'une exécution dans la liste (colonne « Résultat », #125 arbitrages 1 et 2), d'après les compteurs
// du serveur (`ExecutionResultCountsDto`) :
// - toujours « x/y réussis » ; puis, seulement s'ils ne sont pas nuls, « n en cours », « n échec(s) » (rouge),
//   « n en attente : hors ligne » (part au retour de la machine) et « n non exécuté(s) : hors ligne »
//   (couleur d'avertissement, jamais rouge) ;
// - pastille « En cours » tant qu'une machine n'a pas fini (y compris en attente de son retour).
// `queued` (machines en file, sous-ensemble d'`active`) peut manquer : API plus ancienne ou fictive.

export interface ResultCountsInput {
  total: number
  succeeded: number
  failed: number
  active: number
  offline: number
  queued?: number
}

export type ResultSegmentKind = 'succeeded' | 'running' | 'failed' | 'waitingOffline' | 'notRunOffline'
export type ResultTone = 'neutral' | 'err' | 'warn'

export interface ResultSegment {
  kind: ResultSegmentKind
  /** Machines comptées par ce segment (pour `succeeded`, les réussies sur `total`). */
  count: number
  tone: ResultTone
}

export interface ResultSummary {
  /** Au moins une machine n'a pas fini : pastille « En cours ». */
  running: boolean
  segments: ResultSegment[]
}

const TONES: Record<ResultSegmentKind, ResultTone> = {
  succeeded: 'neutral',
  running: 'neutral',
  failed: 'err',
  waitingOffline: 'warn',
  notRunOffline: 'warn',
}

export function resultSummary(c: ResultCountsInput): ResultSummary {
  const queued = Math.min(c.queued ?? 0, c.active)
  const counts: [ResultSegmentKind, number][] = [
    ['running', c.active - queued],
    ['failed', c.failed],
    ['waitingOffline', queued],
    ['notRunOffline', c.offline],
  ]
  return {
    running: c.active > 0,
    segments: [
      { kind: 'succeeded', count: c.succeeded, tone: 'neutral' },
      ...counts.filter(([, n]) => n > 0).map(([kind, count]) => ({ kind, count, tone: TONES[kind] })),
    ],
  }
}
