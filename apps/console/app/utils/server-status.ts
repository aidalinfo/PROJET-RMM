// Écran « Serveur » (lot 11) : état de chaque élément à partir de la photographie de l'instance. Pas de
// supervision (N1) : ces états ne déclenchent rien, ils colorent seulement la ligne affichée.

export type ServiceTone = 'ok' | 'warning' | 'danger' | 'neutral'

const DAY_MS = 24 * 60 * 60 * 1000

/** Un certificat qui expire dans moins de 30 jours est à surveiller (ACME renouvelle à 30 jours). */
export const CERT_WARNING_DAYS = 30
/** Sauvegarde quotidienne : au-delà de 26 heures, la dernière a manqué ; au-delà de 7 jours, alerte. */
export const BACKUP_WARNING_HOURS = 26
export const BACKUP_DANGER_DAYS = 7
/** Au-delà de l'an 3000 : certificat auto-généré de rmm-server (rcgen, valable jusqu'en 4096). */
const NEVER_EXPIRES_YEAR = 3000

export interface CertificateState {
  tone: ServiceTone
  /** Jours restants (négatifs : expiré) ; `null` si l'échéance est inconnue ou sans objet. */
  days: number | null
  kind: 'unknown' | 'expired' | 'expiring' | 'valid' | 'never'
}

export function certificateState(notAfter: string | null | undefined, now: Date = new Date()): CertificateState {
  if (!notAfter) return { tone: 'neutral', days: null, kind: 'unknown' }
  const end = new Date(notAfter)
  if (Number.isNaN(end.getTime())) return { tone: 'neutral', days: null, kind: 'unknown' }
  if (end.getUTCFullYear() >= NEVER_EXPIRES_YEAR) return { tone: 'ok', days: null, kind: 'never' }
  const days = Math.floor((end.getTime() - now.getTime()) / DAY_MS)
  if (end.getTime() <= now.getTime()) return { tone: 'danger', days, kind: 'expired' }
  if (days < CERT_WARNING_DAYS) return { tone: 'warning', days, kind: 'expiring' }
  return { tone: 'ok', days, kind: 'valid' }
}

export interface BackupState {
  tone: ServiceTone
  kind: 'none' | 'recent' | 'late' | 'stale'
}

export function backupState(completedAt: string | null | undefined, now: Date = new Date()): BackupState {
  if (!completedAt) return { tone: 'danger', kind: 'none' }
  const age = now.getTime() - new Date(completedAt).getTime()
  if (Number.isNaN(age)) return { tone: 'danger', kind: 'none' }
  if (age <= BACKUP_WARNING_HOURS * 60 * 60 * 1000) return { tone: 'ok', kind: 'recent' }
  if (age <= BACKUP_DANGER_DAYS * DAY_MS) return { tone: 'warning', kind: 'late' }
  return { tone: 'danger', kind: 'stale' }
}

/** Durée en jours, heures, minutes (les deux plus grandes unités non nulles). */
export function durationParts(seconds: number): { unit: 'd' | 'h' | 'm'; value: number }[] {
  const total = Math.max(0, Math.floor(seconds))
  const parts = [
    { unit: 'd' as const, value: Math.floor(total / 86400) },
    { unit: 'h' as const, value: Math.floor((total % 86400) / 3600) },
    { unit: 'm' as const, value: Math.floor((total % 3600) / 60) },
  ]
  const first = parts.findIndex((p) => p.value > 0)
  if (first === -1) return [{ unit: 'm', value: 0 }]
  return parts.slice(first, first + 2).filter((p, i) => i === 0 || p.value > 0)
}

/** Part d'un total, bornée à [0, 1] (barres de répartition). */
export function share(part: number, total: number): number {
  if (total <= 0) return 0
  return Math.min(1, Math.max(0, part / total))
}

/** Classes de couleur d'une pastille d'état (jetons de la maquette). */
export function toneClass(tone: ServiceTone): string {
  switch (tone) {
    case 'ok':
      return 'bg-(--ok-soft) text-(--ok)'
    case 'warning':
      return 'bg-(--warn-soft) text-(--warn)'
    case 'danger':
      return 'bg-(--err-soft) text-(--err)'
    default:
      return 'bg-(--surface-2) text-(--text-2)'
  }
}
