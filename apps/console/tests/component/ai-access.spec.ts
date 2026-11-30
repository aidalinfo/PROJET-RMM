// Réglage « Accès des agents IA » de la page Politiques (serveur MCP, ADR 0018) : état lu pour tout
// membre, bascule par owner/admin (`manage_ai_access`), lecture seule expliquée pour les autres, liste
// d'IP de l'organisation dite inapplicable aux agents IA, lien vers l'écran Agents IA.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import AiAccessCard from '~/components/AiAccessCard.vue'
import PoliciesPage from '~/pages/settings/policies.vue'

import { createFakeClient, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: { value: { client_ip: '203.0.113.7' } }, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: { value: 'org00000000000000000000000000001' }, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

function api(initial: boolean) {
  let enabled = initial
  return createFakeClient({
    'GET /ai-access': () => ok({ enabled }),
    'PUT /ai-access': (opts) => {
      enabled = (opts.body as { enabled: boolean }).enabled
      return ok({ enabled })
    },
    'GET /ip-allowlist': () => ok({ items: [], next_offset: null, restricted: false, client_ip: '203.0.113.7' }),
  })
}

beforeEach(async () => {
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Accès des agents IA', () => {
  it('affiche l’état, la règle de la liste d’IP et le lien vers l’écran Agents IA', async () => {
    h.capabilities.value = ['manage_ai_access']
    h.client = api(false).client
    const w = await mount(AiAccessCard)
    await waitFor(() => w.find('[data-test="ai-access-switch"]').exists())
    expect(w.text()).toContain('Désactivé : aucun agent IA ne lit cette organisation')
    expect(w.get('[data-test="ai-access-ip"]').text()).toContain('La liste d\'IP de l\'organisation ne s\'applique pas aux agents IA')
    expect(w.get('[data-test="ai-access-link"]').attributes('href')).toBe('/settings/ai-agents')
    expect(w.find('[data-test="ai-access-readonly"]').exists()).toBe(false)
  })

  it('owner/admin : la bascule envoie PUT /ai-access et affiche le nouvel état', async () => {
    h.capabilities.value = ['manage_ai_access']
    const fake = api(false)
    h.client = fake.client
    const w = await mount(AiAccessCard)
    await waitFor(() => w.find('[data-test="ai-access-switch"]').exists())
    await w.get('[data-test="ai-access-switch"]').trigger('click')
    await waitFor(() => fake.callsTo('PUT', '/ai-access').length === 1)
    expect(fake.callsTo('PUT', '/ai-access')[0]?.options.body).toEqual({ enabled: true })
    await waitFor(() => w.text().includes('Activé : les agents IA autorisés'))
  })

  it('technicien : lecture seule, interrupteur désactivé, rien envoyé', async () => {
    h.capabilities.value = ['view_machines']
    const fake = api(true)
    h.client = fake.client
    const w = await mount(AiAccessCard)
    await waitFor(() => w.find('[data-test="ai-access-switch"]').exists())
    expect(w.text()).toContain('Activé : les agents IA autorisés')
    expect(w.get('[data-test="ai-access-readonly"]').text()).toContain('propriétaire ou un administrateur')
    expect(w.get('[data-test="ai-access-switch"]').attributes('disabled')).toBeDefined()
    await w.get('[data-test="ai-access-switch"]').trigger('click')
    expect(fake.callsTo('PUT', '/ai-access')).toHaveLength(0)
  })

  it('page Politiques : le réglage est visible même sans droit sur la liste d’IP', async () => {
    h.capabilities.value = ['view_machines']
    h.client = api(false).client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    await waitFor(() => w.find('[data-test="ai-access-switch"]').exists())
    expect(w.find('[data-test="forbidden"]').exists()).toBe(true)
  })
})
