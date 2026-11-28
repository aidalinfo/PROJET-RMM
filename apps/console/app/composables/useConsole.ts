// État partagé de la coque : session, organisations, organisation active et rôle dans celle-ci.

import { can, isInstanceAdmin as hasInstanceAdminRole, type Action, type Resource } from '#shared/access'

import { authClient } from '~/utils/auth-client'

export interface OrganizationSummary {
  id: string
  name: string
  slug: string
}

export function useConsole() {
  const session = authClient.useSession()
  const organizations = authClient.useListOrganizations()
  const activeOrganization = authClient.useActiveOrganization()
  const role = useState<string | null>('rmm-active-role', () => null)

  const user = computed(() => session.value.data?.user ?? null)
  const isInstanceAdmin = computed(() => hasInstanceAdminRole(user.value as { role?: string | null } | null))
  const activeOrganizationId = computed(() => (session.value.data?.session as { activeOrganizationId?: string | null } | undefined)?.activeOrganizationId ?? null)

  async function refreshRole() {
    if (!activeOrganizationId.value) {
      role.value = null
      return
    }
    const { data } = await authClient.organization.getActiveMemberRole()
    role.value = data?.role ?? null
  }

  function allowed<R extends Resource>(resource: R, action: Action<R>): boolean {
    return can(role.value, resource, action)
  }

  async function switchOrganization(organizationId: string) {
    await authClient.organization.setActive({ organizationId })
    resetRmmApiToken()
    await refreshRole()
  }

  async function signOut() {
    await authClient.signOut()
    resetRmmApiToken()
    role.value = null
    await navigateTo('/login')
  }

  return { session, user, isInstanceAdmin, organizations, activeOrganization, activeOrganizationId, role, refreshRole, allowed, switchOrganization, signOut }
}

/** Initiales d'un nom (avatars de la maquette). */
export function initials(name: string | null | undefined): string {
  return (name ?? '?')
    .split(/\s+/)
    .filter(Boolean)
    .slice(0, 2)
    .map((w) => w[0]?.toUpperCase() ?? '')
    .join('')
}

/** Couleur d'avatar stable dérivée du texte (teinte oklch, comme la maquette). */
export function avatarStyle(seed: string): Record<string, string> {
  let h = 0
  for (const ch of seed) h = (h * 31 + ch.charCodeAt(0)) % 360
  return { background: `oklch(0.9 0.05 ${h})`, color: `oklch(0.38 0.1 ${h})` }
}
