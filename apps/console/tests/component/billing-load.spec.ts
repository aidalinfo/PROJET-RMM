// Écran « Facturation » ouvert par un chargement complet de la page (lien direct, retour de Stripe
// Checkout `?checkout=success` ou du portail client) : la session, et donc l'organisation active, arrive
// APRÈS le montage. Recette Stripe : l'écran concluait « indisponible » et renvoyait vers « Général ».
// Ici `useBilling` est le vrai ; seule l'organisation active (`useConsole`) et le serveur sont simulés.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { useRouter } from '#imports'
import BillingPage from '~/pages/settings/billing.vue'

import { mount, ORG, resetApp, settle, waitFor } from './helpers'

type Reply = { data?: unknown; error?: { status: number; code?: string } }

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    org: ref<string | null>(null),
    navigations: [] as unknown[][],
    calls: [] as string[],
    reply: (async () => ({})) as () => Promise<Reply>,
  }
})

mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
mockNuxtImport('navigateTo', () => (...args: unknown[]) => {
  h.navigations.push(args)
  return Promise.resolve()
})
vi.mock('~/utils/auth-client', () => ({
  authClient: {
    getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }),
    $fetch: (path: string) => {
      h.calls.push(path)
      return h.reply()
    },
  },
}))

function overview(plan: { name: string; label: string }) {
  return {
    organizationId: ORG,
    internal: false,
    memberCount: 3,
    plans: [
      { name: 'standard', label: 'Standard', perSeat: false, annual: false, trialDays: null },
      { name: 'siege', label: 'Au siège', perSeat: true, annual: false, trialDays: null },
    ],
    subscription: { plan: plan.name, label: plan.label, status: 'active', seats: 3, perSeat: plan.name === 'siege', periodStart: null, periodEnd: '2026-12-01T00:00:00Z', trialEnd: null, cancelAtPeriodEnd: false, cancelAt: null, billingInterval: 'month' },
  }
}

beforeEach(async () => {
  h.org.value = null
  h.navigations.length = 0
  h.calls.length = 0
  h.reply = async () => ({ data: overview({ name: 'standard', label: 'Standard' }) })
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('écran Facturation : chargement complet de la page', () => {
  it('organisation active connue après le montage (retour de Checkout) : pas de renvoi vers « Général », aperçu chargé', async () => {
    const w = await mount(BillingPage, { route: '/settings/billing?checkout=success' })
    await settle()
    // Rien n'est conclu tant que l'organisation active n'est pas connue.
    expect(h.navigations).toEqual([])
    expect(h.calls).toEqual([])
    expect(w.text()).toContain('Chargement')

    h.org.value = ORG
    await waitFor(() => w.find('[data-test="billing-subscription"]').exists())
    expect(w.get('[data-test="billing-subscription"]').text()).toContain('Standard')
    expect(h.calls[0]).toBe('/billing/overview')
    expect(h.navigations).toEqual([])
    // La confirmation du paiement est affichée une fois : le paramètre est retiré de l'adresse.
    await waitFor(() => useRouter().currentRoute.value.query.checkout === undefined)
  })

  it('refus du serveur (403, sans `billing:manage`) : renvoi vers « Général »', async () => {
    h.reply = async () => ({ error: { status: 403, code: 'BILLING_FORBIDDEN' } })
    h.org.value = ORG
    await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => h.navigations.length > 0)
    expect(h.navigations[0]).toEqual(['/settings/organization', { replace: true }])
  })

  it('erreur du serveur (500) : message et « Réessayer », sans renvoi', async () => {
    h.reply = async () => ({ error: { status: 500 } })
    h.org.value = ORG
    const w = await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => w.find('[data-test="billing-error"]').exists())
    expect(h.navigations).toEqual([])
  })

  it('retour sur l’écran après un changement fait chez Stripe : l’aperçu gardé en mémoire est rechargé', async () => {
    h.org.value = ORG
    const first = await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => first.find('[data-test="billing-subscription"]').exists())
    expect(first.get('[data-test="billing-subscription"]').text()).toContain('Standard')

    // L'offre a changé chez Stripe (portail client) ; l'aperçu en mémoire (useState) date d'avant. Nouvelle
    // ouverture de l'écran (navigation dans la console) avec cet aperçu en mémoire.
    h.reply = async () => ({ data: overview({ name: 'siege', label: 'Au siège' }) })
    const calls = h.calls.length
    const again = await mount(BillingPage, { route: '/settings/billing' })
    await waitFor(() => again.find('[data-test="billing-subscription"]').exists() && again.get('[data-test="billing-subscription"]').text().includes('Au siège'))
    expect(h.calls.length).toBeGreaterThan(calls)
    expect(h.navigations).toEqual([])
  })
})
