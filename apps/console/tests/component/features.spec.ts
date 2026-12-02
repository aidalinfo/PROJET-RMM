// Interrupteurs des fonctionnalités de l'organisation (ADR 0026) dans Paramètres › Politiques : lus par tout
// membre, changés par owner/admin (`manage_features`) avec l'ensemble des interrupteurs, capacités relues
// après un changement, retour arrière et message d'erreur si le serveur refuse.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import FeaturesCard from '~/components/FeaturesCard.vue'

import { createFakeClient, fail, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001'), reloads: 0 }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({
  me: null,
  status: h.meStatus,
  can: (c: string) => h.capabilities.value.includes(c),
  reload: async () => {
    h.reloads++
  },
  ready: async () => {},
}))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const ALL_ON = { remote_control: true, terminal: true, scripts: true, files: true, packages: true, event_logs: true }

function api(initial = ALL_ON) {
  let features = { ...initial }
  return createFakeClient({
    'GET /features': () => ok(features),
    'PUT /features': (opts) => {
      features = { ...(opts.body as typeof ALL_ON) }
      return ok(features)
    },
  })
}

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'manage_features']
  h.reloads = 0
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Fonctionnalités de l’organisation', () => {
  it('owner/admin : tout activé par défaut, couper le terminal envoie tous les interrupteurs et relit les capacités', async () => {
    const fake = api()
    h.client = fake.client
    const w = await mount(FeaturesCard)
    await waitFor(() => w.find('[data-test="feature-switch-terminal"]').exists())
    for (const key of Object.keys(ALL_ON)) expect(w.find(`[data-test="feature-row-${key}"]`).exists()).toBe(true)
    expect(w.get('[data-test="feature-row-remote_control"]').text()).toContain('Prise en main à distance')
    expect(w.get('[data-test="feature-row-terminal"]').text()).toContain('Activé')
    expect(w.find('[data-test="features-readonly"]').exists()).toBe(false)

    await w.get('[data-test="feature-switch-terminal"]').trigger('click')
    await waitFor(() => fake.callsTo('PUT', '/features').length === 1)
    expect(fake.callsTo('PUT', '/features')[0]?.options.body).toEqual({ ...ALL_ON, terminal: false })
    await waitFor(() => w.get('[data-test="feature-row-terminal"]').text().includes('Désactivée'))
    expect(h.reloads).toBe(1)
  })

  it('technicien : lecture seule expliquée, rien envoyé', async () => {
    h.capabilities.value = ['view_machines', 'open_terminal']
    const fake = api({ ...ALL_ON, files: false })
    h.client = fake.client
    const w = await mount(FeaturesCard)
    await waitFor(() => w.find('[data-test="feature-switch-files"]').exists())
    expect(w.get('[data-test="feature-row-files"]').text()).toContain('Désactivée')
    expect(w.get('[data-test="features-readonly"]').text()).toContain('propriétaire ou un administrateur')
    expect(w.get('[data-test="feature-switch-terminal"]').attributes('disabled')).toBeDefined()
    await w.get('[data-test="feature-switch-terminal"]').trigger('click')
    expect(fake.callsTo('PUT', '/features')).toHaveLength(0)
  })

  it('refus du serveur : l’interrupteur revient à son état', async () => {
    const fake = createFakeClient({
      'GET /features': () => ok(ALL_ON),
      'PUT /features': () => fail(403, 'forbidden'),
    })
    h.client = fake.client
    const w = await mount(FeaturesCard)
    await waitFor(() => w.find('[data-test="feature-switch-scripts"]').exists())
    await w.get('[data-test="feature-switch-scripts"]').trigger('click')
    await waitFor(() => fake.callsTo('PUT', '/features').length === 1)
    await waitFor(() => w.get('[data-test="feature-row-scripts"]').text().includes('Activés'))
    expect(h.reloads).toBe(0)
  })

  it('lecture impossible : message et nouvel essai', async () => {
    h.client = createFakeClient({ 'GET /features': () => fail(500, 'internal') }).client
    const w = await mount(FeaturesCard)
    await waitFor(() => w.find('[data-test="features-error"]').exists())
    expect(w.get('[data-test="features-error"]').text()).toContain('Impossible de lire')
  })
})
