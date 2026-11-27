// Facturation de l'organisation active (lot 12). L'écran et son entrée de menu n'existent que si le
// serveur répond : route absente (Stripe non configuré, 404) ou refusée (sans `billing:manage`, 403)
// = aucune facturation visible. Le serveur décide seul.
import { authClient } from '~/utils/auth-client'

export interface BillingPlanView {
  name: string
  label: string
  perSeat: boolean
  annual: boolean
  trialDays: number | null
}

export interface BillingSubscriptionView {
  plan: string
  label: string
  status: string
  seats: number | null
  perSeat: boolean
  periodStart: string | null
  periodEnd: string | null
  trialEnd: string | null
  cancelAtPeriodEnd: boolean | null
  cancelAt: string | null
  billingInterval: string | null
}

export interface BillingOverview {
  organizationId: string
  internal: boolean
  memberCount: number
  plans: BillingPlanView[]
  subscription: BillingSubscriptionView | null
}

export type BillingState = 'idle' | 'pending' | 'available' | 'unavailable' | 'error'

export function useBilling() {
  const { activeOrganizationId } = useConsole()
  const overview = useState<BillingOverview | null>('rmm-billing', () => null)
  const state = useState<BillingState>('rmm-billing-state', () => 'idle')
  const loadedFor = useState<string | null>('rmm-billing-org', () => null)

  async function load(force = false): Promise<void> {
    const org = activeOrganizationId.value
    if (!org) {
      overview.value = null
      state.value = 'unavailable'
      loadedFor.value = null
      return
    }
    if (!force && loadedFor.value === org && state.value !== 'idle') return
    loadedFor.value = org
    state.value = 'pending'
    try {
      const { data, error } = await authClient.$fetch<BillingOverview>('/billing/overview', { method: 'GET', query: { organizationId: org } })
      if (activeOrganizationId.value !== org) return
      if (error || !data) {
        overview.value = null
        state.value = error?.status === 404 || error?.status === 403 || error?.status === 401 ? 'unavailable' : 'error'
        return
      }
      overview.value = data
      state.value = 'available'
    } catch {
      overview.value = null
      state.value = 'error'
    }
  }

  watch(activeOrganizationId, () => void load(), { immediate: true })

  return { overview, state, reload: () => load(true) }
}
