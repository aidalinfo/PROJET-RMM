// Contexte de l'utilisateur vu par l'API Rust (`GET /me`) : rôle, capacités et IP du client. La console
// s'en sert pour masquer les actions refusées (le serveur revérifie chaque appel, CDC §4.3 mécanisme 4)
// et pour les garde-fous de la liste d'IP (R11). Une seule requête par organisation active.
import type { Schemas } from '@rmm/api-client'

type Capability = Schemas['CapabilityDto']
export type RmmMe = Schemas['MeDto']

let inflight: { org: string; promise: Promise<void> } | null = null

export function useRmmMe() {
  const { activeOrganizationId } = useConsole()
  const api = useRmmClient()
  const me = useState<RmmMe | null>('rmm-me', () => null)
  const status = useState<'idle' | 'pending' | 'success' | 'error'>('rmm-me-status', () => 'idle')
  const loadedFor = useState<string | null>('rmm-me-org', () => null)

  async function load(force = false): Promise<void> {
    const org = activeOrganizationId.value
    if (!org) {
      me.value = null
      status.value = 'idle'
      loadedFor.value = null
      return
    }
    if (!force && loadedFor.value === org && status.value === 'success') return
    if (!force && inflight?.org === org) return inflight.promise
    const promise = (async () => {
      status.value = 'pending'
      try {
        const { data, error } = await api.GET('/me')
        if (activeOrganizationId.value !== org) return
        me.value = error || !data ? null : data
        status.value = error || !data ? 'error' : 'success'
        loadedFor.value = org
      } catch {
        if (activeOrganizationId.value !== org) return
        // API injoignable (réseau, proxy) : aucune capacité, l'écran affiche son état d'erreur.
        me.value = null
        status.value = 'error'
        loadedFor.value = org
      } finally {
        if (inflight?.org === org) inflight = null
      }
    })()
    inflight = { org, promise }
    return promise
  }

  // Chargé dès que l'organisation active est connue (au chargement direct d'une page, la session arrive
  // après le premier rendu) et rechargé quand elle change. `inflight` évite la double requête quand
  // plusieurs composants appellent ce composable en même temps.
  watch(
    activeOrganizationId,
    (org) => {
      if (loadedFor.value !== org || status.value === 'idle') void load()
    },
    { immediate: true },
  )

  const can = (capability: Capability): boolean => me.value?.capabilities.includes(capability) ?? false
  // Capacité du rôle seul, fonctionnalité coupée ou non : réservée à ce qui arrête ou suit ce qui tourne
  // déjà (ADR 0026, #311). Le serveur l'accepte sur ces seules routes. Les capacités accordées en font
  // partie : une réponse sans `role_capabilities` (serveur plus ancien) garde le comportement d'avant.
  const canStop = (capability: Capability): boolean =>
    can(capability) || (me.value?.role_capabilities?.includes(capability) ?? false)

  return { me, status, can, canStop, reload: () => load(true), ready: () => load() }
}
