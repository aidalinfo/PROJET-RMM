// Tâches planifiées (issue #98) : récurrences proposées, délais de rattrapage, contrôle de forme de
// l'expression cron. La validation complète (valeurs, période minimale) est celle du serveur.

/** Délai maximal d'une exécution, en secondes (comme `POST /executions`). */
export const MAX_TIMEOUT_SECS = 86_400

/** Récurrences proposées en un clic (cron à cinq champs, heure du fuseau de la tâche). */
export const CRON_PRESETS = [
  { key: 'hourly', cron: '0 * * * *' },
  { key: 'daily', cron: '0 3 * * *' },
  { key: 'weekdays', cron: '0 8 * * 1-5' },
  { key: 'weekly', cron: '0 6 * * 1' },
  { key: 'monthly', cron: '0 4 1 * *' },
] as const

/** Délais de rattrapage proposés, en minutes (0 : seules les machines en ligne au passage). */
export const CATCHUP_CHOICES: readonly number[] = [0, 60, 4 * 60, 12 * 60, 24 * 60, 3 * 24 * 60, 7 * 24 * 60]

const FIELD = /^[\w*,\-/]+$/

/** Cinq champs non vides faits de chiffres, noms, `*`, `,`, `-` et `/`. */
export function cronLooksValid(expression: string): boolean {
  const fields = expression.trim().split(/\s+/)
  return fields.length === 5 && fields.every((f) => FIELD.test(f))
}

/** Auteur d'une exécution lancée par le planificateur (`ExecutionDto.author`). */
export const SCHEDULER_AUTHOR = 'system:scheduled_task'
