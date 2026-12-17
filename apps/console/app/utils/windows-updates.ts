// Classification et gravité d'un correctif Windows (#202). L'agent transmet le nom de la catégorie
// `UpdateClassification` tel que Windows Update le donne, dans la langue du système (« Security Updates »
// sur un Windows anglais, « Mises à jour de sécurité » sur un Windows français), et la gravité MSRC
// (`Critical`, `Important`…). On les ramène à une clé stable, traduite par la console ; une valeur inconnue
// reste affichée telle quelle plutôt que perdue.

/** Classifications standard de Windows Update. */
export const UPDATE_CLASSIFICATIONS = [
  'security',
  'critical',
  'definition',
  'updates',
  'rollups',
  'drivers',
  'servicePacks',
  'featurePacks',
  'tools',
  'upgrades',
] as const
export type UpdateClassification = (typeof UPDATE_CLASSIFICATIONS)[number]

/** Gravités MSRC (`IUpdate::MsrcSeverity`) ; « Unspecified » n'en est pas une. */
export const UPDATE_SEVERITIES = ['critical', 'important', 'moderate', 'low'] as const
export type UpdateSeverity = (typeof UPDATE_SEVERITIES)[number]

/** Minuscules, sans accents ni espaces superflus, apostrophes unifiées. */
function normalize(value: string): string {
  return value
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[’']/g, "'")
    .replace(/\s+/g, ' ')
    .trim()
    .toLowerCase()
}

// Noms connus, en anglais et en français (Windows Update les localise), déjà normalisés.
const CLASSIFICATION_NAMES: Record<string, UpdateClassification> = {
  'security updates': 'security',
  'mises a jour de securite': 'security',
  'critical updates': 'critical',
  'mises a jour critiques': 'critical',
  'definition updates': 'definition',
  'mises a jour de definitions': 'definition',
  'mises a jour des definitions': 'definition',
  updates: 'updates',
  'mises a jour': 'updates',
  'update rollups': 'rollups',
  'correctifs cumulatifs': 'rollups',
  drivers: 'drivers',
  pilotes: 'drivers',
  'service packs': 'servicePacks',
  'feature packs': 'featurePacks',
  'packs de fonctionnalites': 'featurePacks',
  tools: 'tools',
  outils: 'tools',
  upgrades: 'upgrades',
  'mises a niveau': 'upgrades',
}

const SEVERITY_NAMES: Record<string, UpdateSeverity> = {
  critical: 'critical',
  critique: 'critical',
  important: 'important',
  importante: 'important',
  moderate: 'moderate',
  modere: 'moderate',
  moderee: 'moderate',
  low: 'low',
  faible: 'low',
}

/**
 * Clé de la classification, ou `null` si Windows a donné un nom que la console ne connaît pas. Un nom inconnu
 * qui parle de sécurité (« security », « sécurité ») reste une mise à jour de sécurité : « Tout cocher :
 * sécurité » ne doit pas disparaître pour une variante de libellé d'une version de Windows.
 */
export function classificationKey(name: string | null | undefined): UpdateClassification | null {
  if (!name) return null
  const normalized = normalize(name)
  return CLASSIFICATION_NAMES[normalized] ?? (/securit/.test(normalized) ? 'security' : null)
}

/** Clé de la gravité, ou `null` (absente, « Unspecified » ou inconnue). */
export function severityKey(value: string | null | undefined): UpdateSeverity | null {
  return value ? (SEVERITY_NAMES[normalize(value)] ?? null) : null
}

/** Correctif de sécurité : celui que « Tout cocher : sécurité » sélectionne. */
export function isSecurityUpdate(classification: string | null | undefined): boolean {
  return classificationKey(classification) === 'security'
}

/** Pastille d'une gravité : critique en erreur, importante en attention, le reste en neutre. */
export const SEVERITY_PILL: Record<UpdateSeverity, string> = {
  critical: 'bg-(--err-soft) text-(--err)',
  important: 'bg-(--warn-soft) text-(--warn)',
  moderate: 'bg-(--neutral-soft) text-(--neutral)',
  low: 'bg-(--neutral-soft) text-(--neutral)',
}
