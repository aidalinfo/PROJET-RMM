// Paramètres d'URL des écrans d'exécution : `?machines=<id>,<id>` (sélection venue de la liste des
// appareils) et `?script=<id>`. Les identifiants non conformes (UUID) sont écartés sans erreur.

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

/** Liste d'identifiants d'un paramètre de requête (chaîne à virgules, ou paramètre répété). */
export function parseIdList(value: unknown): string[] {
  const parts = (Array.isArray(value) ? value : [value])
    .filter((v): v is string => typeof v === 'string')
    .flatMap((v) => v.split(','))
    .map((v) => v.trim().toLowerCase())
    .filter((v) => UUID.test(v))
  return [...new Set(parts)]
}

/** Lien vers le lancement d'un script pour une sélection de machines. */
export function executionLink(machineIds: string[], scriptId?: string): string {
  const query = new URLSearchParams()
  if (machineIds.length) query.set('machines', machineIds.join(','))
  if (scriptId) query.set('script', scriptId)
  const qs = query.toString()
  return qs ? `/executions/new?${qs}` : '/executions/new'
}
