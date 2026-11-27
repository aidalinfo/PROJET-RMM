// Écran « Facturation » (lot 12, écart E21) : absent sans configuration Stripe ni droit `billing:manage`,
// offre, état, sièges et échéance affichés, changement d'offre = modification de l'abonnement existant
// (confirmé, jamais un second abonnement), organisation interne jamais facturée.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import SettingsShell from '~/components/SettingsShell.vue'
import BillingPage from '~/pages/settings/billing.vue'

import { mount, ORG, resetApp, settle, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    state: ref('unavailable'),
    overview: ref<unknown>(null),
    reload: async () => {},
    fetch: null as unknown as (path: string, options: Record<string, unknown>) => Promise<{ data?: unknown; error?: unknown }>,
    calls: [] as { path: string; options: Record<string, unknown> }[],
  }
})

mockNuxtImport('useBilling', () => () => ({ state: h.state, overview: h.overview, reload: h.reload }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: { value: 'org00000000000000000000000000001' }, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({
  authClient: {
    getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }),
    $fetch: (path: string, options: Record<string, unknown>) => {
      h.calls.push({ path, options })
      return h.fetch(path, options)
    },
  },
}))

const PLANS = [
  { name: 'standard', label: 'Standard', perSeat: true, annual: false, trialDays: 14 },
  { name: 'premium', label: 'Premium', perSeat: true, annual: false, trialDays: null },
]

function liveOverview() {
  return {
    organizationId: ORG,
    internal: false,
    memberCount: 4,
    plans: PLANS,
    subscription: { plan: 'standard', label: 'Standard', status: 'active', seats: 4, perSeat: true, periodStart: '2026-11-01T00:00:00Z', periodEnd: '2026-12-01T00:00:00Z', trialEnd: null, cancelAtPeriodEnd: false, cancelAt: null, billingInterval: 'month' },
  }
}

beforeEach(async () => {
  h.calls.length = 0
  h.fetch = async () => ({ data: { url: `${window.location.origin}/settings/billing` } })
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('menu des Paramètres', () => {
  it('sans facturation (Stripe non configuré, ou sans billing:manage) : aucune entrée « Facturation »', async () => {
    h.state.value = 'unavailable'
    const w = await mount(SettingsShell, { route: '/settings/profile' })
    expect(w.find('a[href="/settings/billing"]').exists()).toBe(false)
    expect(w.text()).not.toContain('Facturation')
  })

  it('facturation proposée par le serveur : entrée « Facturation »', async () => {
    h.state.value = 'available'
    const w = await mount(SettingsShell, { route: '/settings/profile' })
    expect(w.get('a[href="/settings/billing"]').text()).toContain('Facturation')
  })
})

describe('écran Facturation', () => {
  it('abonnement en cours : offre, état, sièges suivant les membres, échéance', async () => {
    h.state.value = 'available'
    h.overview.value = liveOverview()
    const w = await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => w.find('[data-test="billing-status"]').exists())
    expect(w.get('[data-test="billing-subscription"]').text()).toContain('Standard')
    expect(w.get('[data-test="billing-status"]').text()).toContain('Actif')
    expect(w.get('[data-test="billing-seats"]').text()).toContain('Sièges : 4')
    expect(w.get('[data-test="billing-milestone"]').text()).toContain('Prochaine échéance')
    expect(w.get('[data-test="billing-plan-standard"]').text()).toContain('Offre actuelle')
    expect(w.find('[data-test="billing-choose-standard"]').exists()).toBe(false)
  })

  it('changer d’offre : confirmation, puis modification de l’abonnement de l’organisation', async () => {
    h.state.value = 'available'
    h.overview.value = liveOverview()
    const w = await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => w.find('[data-test="billing-choose-premium"]').exists())
    await w.get('[data-test="billing-choose-premium"]').trigger('click')
    await settle()
    expect(h.calls).toHaveLength(0)
    await waitFor(() => !!document.body.querySelector('[role="dialog"]'))
    const confirm = [...document.body.querySelectorAll('[role="dialog"] button')].find((b) => b.textContent?.includes('Changer d’offre') || b.textContent?.includes("Changer d'offre")) as HTMLButtonElement | undefined
    expect(confirm).toBeDefined()
    confirm?.click()
    await waitFor(() => h.calls.length > 0)
    expect(h.calls[0]?.path).toBe('/subscription/upgrade')
    expect(h.calls[0]?.options).toMatchObject({ method: 'POST', body: { plan: 'premium', customerType: 'organization', referenceId: ORG, disableRedirect: true } })
  })

  it('sans abonnement : « Souscrire » ouvre directement le paiement', async () => {
    h.state.value = 'available'
    h.overview.value = { ...liveOverview(), subscription: null }
    const w = await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => w.find('[data-test="billing-none"]').exists())
    await w.get('[data-test="billing-choose-standard"]').trigger('click')
    await waitFor(() => h.calls.length > 0)
    expect(h.calls[0]?.options).toMatchObject({ body: { plan: 'standard', customerType: 'organization', referenceId: ORG } })
  })

  it('erreur du serveur traduite', async () => {
    h.state.value = 'available'
    h.overview.value = { ...liveOverview(), subscription: null }
    h.fetch = async () => ({ error: { status: 403, code: 'INTERNAL_ORGANIZATION_NOT_BILLABLE' } })
    const w = await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => w.find('[data-test="billing-choose-standard"]').exists())
    await w.get('[data-test="billing-choose-standard"]').trigger('click')
    await waitFor(() => w.text().includes("L'organisation interne n'est jamais facturée."))
  })

  it('organisation interne : jamais facturée, aucune offre proposée', async () => {
    h.state.value = 'available'
    h.overview.value = { organizationId: ORG, internal: true, memberCount: 3, plans: [], subscription: null }
    const w = await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => w.find('[data-test="billing-internal"]').exists())
    expect(w.find('[data-test="billing-plans"]').exists()).toBe(false)
    expect(w.find('button[data-test^="billing-choose"]').exists()).toBe(false)
  })
})
