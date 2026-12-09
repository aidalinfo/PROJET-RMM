// Bilan d'une exécution dans la liste (colonne « Résultat », #125 arbitrages 1 et 2), d'après les compteurs
// du serveur (`ExecutionResultCountsDto`) :
// - toujours « x/y réussis » ; puis, seulement s'ils ne sont pas nuls, « n échec(s) » (rouge), « n en cours »,
//   « n en attente : hors ligne » (part au retour de la machine) et « n non exécuté(s) : hors ligne »
//   (couleur d'avertissement, jamais rouge) ;
// - « n annulé(s) » en gris : une machine annulée n'est pas un échec ; tout annulé, le bilan dit « Annulée » ;
// - pastille « En cours » tant qu'une machine envoyée ou en cours n'a pas fini ; pas quand seules restent des
//   machines en attente de leur retour (arbitrage de la designeuse : « en attente de rattrapage »).
// `queued` et `cancelled` peuvent manquer : API plus ancienne ou fictive.

export interface ResultCountsInput {
  total: number
  succeeded: number
  failed: number
  active: number
  offline: number
  queued?: number
  cancelled?: number
}

export type ResultSegmentKind = 'succeeded' | 'running' | 'failed' | 'waitingOffline' | 'notRunOffline' | 'cancelled'
export type ResultTone = 'neutral' | 'err' | 'warn'

export interface ResultSegment {
  kind: ResultSegmentKind
  /** Machines comptées par ce segment (pour `succeeded`, les réussies sur `total`). */
  count: number
  tone: ResultTone
}

export interface ResultSummary {
  /** Au moins une machine envoyée ou en cours n'a pas fini : pastille « En cours ». */
  running: boolean
  /** Toutes les machines sont annulées : le bilan dit « Annulée ». */
  allCancelled: boolean
  segments: ResultSegment[]
}

const TONES: Record<ResultSegmentKind, ResultTone> = {
  succeeded: 'neutral',
  running: 'neutral',
  failed: 'err',
  waitingOffline: 'warn',
  notRunOffline: 'warn',
  cancelled: 'neutral',
}

export function resultSummary(c: ResultCountsInput): ResultSummary {
  const queued = Math.min(c.queued ?? 0, c.active)
  // Même ordre partout, liste et détail (#125, arbitrage de la designeuse) : réussis, échecs, en cours,
  // en attente, non exécutés, annulés.
  const counts: [ResultSegmentKind, number][] = [
    ['failed', c.failed],
    ['running', c.active - queued],
    ['waitingOffline', queued],
    ['notRunOffline', c.offline],
    ['cancelled', c.cancelled ?? 0],
  ]
  return {
    running: c.active - queued > 0,
    allCancelled: c.total > 0 && (c.cancelled ?? 0) === c.total,
    segments: [
      { kind: 'succeeded', count: c.succeeded, tone: 'neutral' },
      ...counts.filter(([, n]) => n > 0).map(([kind, count]) => ({ kind, count, tone: TONES[kind] })),
    ],
  }
}
