/** Slug d'une organisation : nom simplifié, suffixé par un identifiant (unique, et stable entre deux reprises). */
export function organizationSlug(name: string, uniqueId: string): string {
  const base = name
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 40)
    .replace(/-+$/g, '')
  return `${base || 'structure'}-${uniqueId.slice(-8)}`
}
