// Journal d'un déploiement et motifs d'échec des machines, traduits par code.
//
// Le contrat (`DeploymentEventDto`) donne un code (`kind`) et un texte (`message`) rédigé en français par
// le serveur ; les motifs (`DeploymentTargetDto.failure_reason`) sont aussi du texte libre. La console
// traduit le code, puis reconnaît les gabarits connus du texte pour le rendre dans la langue de
// l'utilisateur, avec ses valeurs (nombre de machines, tentative, code de retour, motif). Un texte non
// reconnu (gabarit modifié côté serveur, motif rédigé par l'agent) est affiché tel quel : jamais de clé
// de traduction ni de code brut à l'écran.
//
// Gabarits relevés dans le serveur :
// - crates/server-core/src/repo/deployments.rs : `log_event` (created, dispatched, succeeded, failed,
//   failed_retry, send_failed, expired, retried, cancelled, stop_requested, stop_unsupported, stop_too_late, completed), `incompatibility`, motifs
//   d'échéance et d'absence de résultat ; « refus de l'agent ({code:?}) : … » ; machine retirée du parc
//   (`cancel_targets_of_deleted_machine`) ;
// - crates/server-core/src/repo/maintenance.rs : window_deleted ;
// - crates/server-tasks/src/scheduler.rs : `Plan::Unservable`, fichier non servable ;
// - crates/server-core/src/hub.rs : `DispatchError` (envoi impossible).
// Le jour où l'API portera des codes structurés, ce module n'aura plus qu'à lire ces codes.
import { DEPLOYMENT_EVENT_KINDS } from '~/utils/packages'

export type Translate = (key: string, params?: Record<string, unknown>) => string

export interface DeploymentEventLike {
  kind: string
  message: string
}

export interface DescribedEvent {
  /** Libellé du code, ou « Événement « x » » pour un code que cette console ne connaît pas. */
  label: string
  /** Texte traduit, ou le texte du serveur s'il n'est pas reconnu. */
  text: string
}

/**
 * Motif écrit par le serveur sur ce qu'il clôt en retirant une machine du parc (cibles de déploiement et
 * de campagne, résultats d'exécution) : `MACHINE_DELETED_REASON`, crates/server-core/src/repo/deployments.rs.
 */
export const MACHINE_DELETED_REASON = 'machine retirée du parc'

/** Codes d'erreur de l'agent (`AgentErrorCode`, écrits en `{:?}` par le serveur). */
export const AGENT_ERROR_CODES = ['Unsupported', 'InvalidRequest', 'NotFound', 'AccessDenied', 'Busy', 'Internal'] as const

/** Motifs fixes rédigés par le serveur → clé sous `deployments.reasons`. */
const FIXED_REASONS: Readonly<Record<string, string>> = {
  'sans motif': 'none',
  "aucun résultat de l'agent dans le délai": 'noResult',
  'fichier du paquet non servable': 'fileUnservable',
  'déploiement sans version de paquet': 'noVersion',
  'version retirée du dépôt ou fichier absent': 'versionRetired',
  'dépôt des binaires non joignable par les agents (RMM_PACKAGES_PUBLIC_URL absente)': 'repositoryUnreachable',
  "machine hors ligne jusqu'à l'échéance du déploiement": 'offlineUntilDeadline',
  'échéance du déploiement dépassée avant le démarrage': 'deadlineBeforeStart',
  'machine hors ligne': 'offline',
  "pas de réponse de l'agent dans le délai": 'agentTimeout',
  "connexion de l'agent fermée avant la réponse": 'agentDisconnected',
  "correctifs Windows : la machine n'est pas sous Windows": 'notWindowsUpdates',
  // `UPDATES_NEVER_SCANNED_REASON` : aucun relevé n'est pas « aucun correctif en attente » (#337).
  "correctifs jamais relevés sur cette machine : rien n'a été installé, rafraîchissez ses correctifs puis relancez": 'updatesNeverScanned',
  "paquet Windows : la machine n'est pas sous Windows": 'notWindowsPackage',
  "paquet Linux : la machine n'est pas sous Linux": 'notLinuxPackage',
  'paquet .deb : distribution de la famille RPM (Rocky Linux, AlmaLinux, Fedora)': 'debOnRpm',
  // Motif écrit avant la prise en charge de Fedora (0.3.3 et avant), encore présent dans les journaux.
  'paquet .deb : distribution de la famille RPM (Rocky Linux, AlmaLinux)': 'debOnRpm',
  'paquet .rpm : distribution de la famille Debian (Debian, Ubuntu)': 'rpmOnDeb',
  [MACHINE_DELETED_REASON]: 'machineDeleted',
  // Annulation et redémarrage de l'agent (#339) : textes de crates/protocol/src/package.rs.
  "installation arrêtée à la demande : l'installeur et les processus qu'il a lancés ont été terminés, mais une partie confiée à un service de Windows (Windows Installer) peut encore se terminer": 'stoppedInstaller',
  "installation arrêtée à la demande : l'installeur a été terminé, mais un service du système peut encore finir ou défaire l'opération": 'stoppedSystemService',
  "installation annulée avant son lancement : rien n'a été exécuté": 'cancelledBeforeLaunch',
  "nouvelle tentative annulée avant son lancement, mais l'installeur d'une tentative précédente tourne encore et peut terminer l'installation": 'cancelledPreviousRunning',
  "aucune installation de ce déploiement en cours sur le poste au moment de l'annulation": 'cancelledNotRunning',
  "installation interrompue par l'arrêt ou le redémarrage de l'agent : issue inconnue": 'interruptedByRestart',
  // Exécution paramétrée refusée à un agent qui ne sait pas recevoir de paramètres (#97).
  "agent trop ancien pour recevoir des paramètres : mettez-le à jour, le script n'a pas été lancé": 'parametersUnsupported',
  // Passages planifiés clos sans envoi (crates/server-core/src/repo/scheduled_tasks.rs), lus sur la ligne
  // d'une machine non exécutée (recette du 9/12).
  "machine hors ligne pendant tout le délai de rattrapage : rien n'a été envoyé": 'catchupExpired',
  "passage suivant de la tâche planifiée arrivé avant l'envoi : rien n'a été envoyé": 'superseded',
  "tâche planifiée supprimée avant l'envoi": 'taskDeleted',
  'machine désactivée au passage de la tâche planifiée': 'disabledAtRun',
}

/** Clés de traduction des motifs fixes (vérifiées dans les deux langues). */
export const REASON_KEYS: readonly string[] = [...new Set(Object.values(FIXED_REASONS))]

/** Clés des textes du journal (vérifiées dans les deux langues). */
export const EVENT_TEXT_KEYS = [
  'created',
  'createdNotApplicable',
  'dispatched',
  'succeeded',
  'succeededReboot',
  'failed',
  'failedRetry',
  'sendFailed',
  'sendFailedClosed',
  'expiredOffline',
  'expiredNotStarted',
  'retried',
  'cancelled',
  'cancelledMachineDeleted',
  'stopRequested',
  'stopUnsupportedAgent',
  'stopUnsupportedUpdates',
  'stopTooLate',
  'completed',
  'windowDeleted',
] as const

// Apostrophes typographiques ramenées à l'apostrophe droite du serveur, espaces de bord retirés.
const normalize = (text: string) => text.replace(/[’‘]/g, "'").trim()

/** Motif d'échec (d'une machine ou d'une entrée du journal), traduit s'il est connu. */
export function translateReason(reason: string, t: Translate): string {
  const text = normalize(reason)
  const fixed = FIXED_REASONS[text]
  if (fixed) return t(`deployments.reasons.${fixed}`)
  const refused = /^refus de l'agent \((\w+)\) : ([\s\S]*)$/.exec(text)
  if (refused) {
    const code = refused[1] as string
    const known = (AGENT_ERROR_CODES as readonly string[]).includes(code)
    return t('deployments.reasons.agentRefused', {
      code: known ? t(`deployments.agentErrors.${code}`) : t('deployments.agentErrors.other'),
      message: refused[2] ?? '',
    })
  }
  return reason
}

/** « (code N) » du serveur → mention traduite (paramètre `{exit}` des textes), ou rien. */
function exit(code: string | undefined, t: Translate): string {
  return code === undefined ? '' : ` ${t('deployments.eventText.exitCode', { code })}`
}

/** Texte d'une entrée selon son code ; `null` : gabarit non reconnu. */
function eventText(kind: string, message: string, t: Translate): string | null {
  const m = normalize(message)
  const key = (k: (typeof EVENT_TEXT_KEYS)[number], params?: Record<string, unknown>) => t(`deployments.eventText.${k}`, params)
  let r: RegExpExecArray | null
  switch (kind) {
    case 'created':
      if ((r = /^(\d+) machine\(s\) visée\(s\)$/.exec(m))) return key('created', { n: Number(r[1]) })
      if ((r = /^(\d+) machine\(s\) visée\(s\), dont (\d+) non applicable\(s\) \(système incompatible\)$/.exec(m)))
        return key('createdNotApplicable', { n: Number(r[1]), k: Number(r[2]) })
      return null
    case 'dispatched':
      if ((r = /^ordre envoyé \(tentative (\d+)\)$/.exec(m))) return key('dispatched', { attempt: Number(r[1]) })
      return null
    case 'succeeded':
      if ((r = /^installation réussie(, redémarrage requis)?(?: \(code (-?\d+)\))?$/.exec(m)))
        return key(r[1] ? 'succeededReboot' : 'succeeded', { exit: exit(r[2], t) })
      return null
    case 'failed_retry':
      if ((r = /^échec(?: \(code (-?\d+)\))? : ([\s\S]*) — nouvelle tentative \((\d+)\/(\d+)\)$/.exec(m)))
        return key('failedRetry', { exit: exit(r[1], t), reason: translateReason(r[2] ?? '', t), attempt: Number(r[3]), max: Number(r[4]) })
      return null
    case 'failed':
      if ((r = /^échec(?: \(code (-?\d+)\))? : ([\s\S]*)$/.exec(m))) return key('failed', { exit: exit(r[1], t), reason: translateReason(r[2] ?? '', t) })
      return null
    case 'send_failed':
      if ((r = /^([\s\S]*) ; déploiement annulé : machine close$/.exec(m))) return key('sendFailedClosed', { reason: translateReason(r[1] ?? '', t) })
      return m ? key('sendFailed', { reason: translateReason(m, t) }) : null
    case 'expired':
      if (m === "machine hors ligne jusqu'à l'échéance") return key('expiredOffline')
      if (m === 'échéance dépassée avant le démarrage') return key('expiredNotStarted')
      return null
    case 'retried':
      if ((r = /^(\d+) machine\(s\) relancée\(s\)$/.exec(m))) return key('retried', { n: Number(r[1]) })
      return null
    case 'cancelled':
      if ((r = /^(\d+) machine\(s\) en attente annulée\(s\)$/.exec(m))) return key('cancelled', { n: Number(r[1]) })
      if (m === MACHINE_DELETED_REASON) return key('cancelledMachineDeleted')
      // Installation arrêtée par l'agent : le motif dit ce qui a été arrêté.
      return FIXED_REASONS[m] ? translateReason(m, t) : null
    case 'stop_requested':
      return m === "arrêt de l'installation demandé à l'agent" ? key('stopRequested') : null
    case 'stop_unsupported':
      if (m === 'agent trop ancien pour arrêter une installation en cours : elle se poursuit') return key('stopUnsupportedAgent')
      if (m === "une installation de correctifs Windows en cours ne s'interrompt pas : elle se poursuit") return key('stopUnsupportedUpdates')
      return null
    case 'stop_too_late':
      return m === "trop tard pour arrêter : l'installation se termine, son résultat sera enregistré" ? key('stopTooLate') : null
    case 'completed':
      return m === 'déploiement terminé' ? key('completed') : null
    case 'window_deleted':
      return m === 'fenêtre de maintenance supprimée : le déploiement ne peut plus être relancé' ? key('windowDeleted') : null
    default:
      return null
  }
}

/** Entrée du journal d'un déploiement, prête à afficher dans la langue de l'utilisateur. */
export function describeDeploymentEvent(event: DeploymentEventLike, t: Translate): DescribedEvent {
  const known = (DEPLOYMENT_EVENT_KINDS as readonly string[]).includes(event.kind)
  return {
    label: known ? t(`deployments.events.${event.kind}`) : t('deployments.events.unknown', { kind: event.kind }),
    text: (known ? eventText(event.kind, event.message, t) : null) ?? event.message,
  }
}
