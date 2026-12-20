// Fil d'Ariane de l'en-tête (#202) : maillons posés par la page (`useBreadcrumbs`), traduits, précédés du nom
// de l'organisation active sur les rubriques d'une organisation (« Cabinet Morel › Appareils › PC-COMPTA-02 »),
// pour savoir chez quel client on est. Pas sur le serveur (rubrique de l'instance), les réglages ni l'aide.
import type { HeaderCrumb } from '~/components/HeaderCrumbs.vue'
import type { Crumb } from '~/composables/useBreadcrumbs'

/** Rubriques propres à l'organisation active (et leurs sous-pages). */
export const ORG_SCOPED_PATHS = [
  '/devices',
  '/audit',
  '/terminal-recordings',
  '/executions',
  '/scripts',
  '/scheduled-tasks',
  '/ai-actions',
  '/event-logs',
  '/packages',
  '/deployments',
  '/maintenance-windows',
  '/agent-updates',
  '/users',
] as const

export function isOrgScoped(path: string): boolean {
  return ORG_SCOPED_PATHS.some((base) => path === base || path.startsWith(`${base}/`))
}

export function headerCrumbs(crumbs: readonly Crumb[], path: string, orgName: string | null | undefined, t: (key: string) => string): HeaderCrumb[] {
  const items: HeaderCrumb[] = crumbs.map((c) => (typeof c === 'string' ? { label: t(c) } : { label: c.text ?? (c.key ? t(c.key) : ''), to: c.to }))
  return orgName && items.length && isOrgScoped(path) ? [{ label: orgName }, ...items] : items
}
