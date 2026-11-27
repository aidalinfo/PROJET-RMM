// Organisation active connue après le premier rendu (chargement direct ou F5 d'une page : la session
// Better Auth arrive après le montage) : `/me` et `/groups` partent dès qu'elle est connue, une seule
// fois même avec plusieurs composants, et repartent quand elle change. Les vrais `useRmmMe` et
// `useMachineGroups` sont exercés (seuls la session et le client de l'API sont simulés).
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h as hyper, nextTick } from 'vue'

import DevicePage from '~/pages/devices/[id].vue'
import DevicesPage from '~/pages/devices/index.vue'

import { createFakeClient, GROUPS, machine, mount, ok, ORG, resetApp, settle, waitFor } from './helpers'

const OTHER_ORG = 'org00000000000000000000000000002'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, org: ref<string | null>(null) }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const M = machine(2, { disabled_at: null })
/** Noms des groupes dans l'ordre affiché (triés par nom). */
const ALL_GROUP_NAMES = GROUPS.map((g) => g.name).sort((a, b) => a.localeCompare(b)).join('|')
const ALL = ['view_machines', 'manage_machines', 'manage_enrollment', 'remote_control', 'open_terminal', 'run_commands', 'read_event_logs']

/** API simulée : `/me` et `/groups` répondent selon l'organisation active au moment de l'appel. */
function api(capabilitiesFor: (org: string | null) => string[] = () => ALL) {
  return createFakeClient({
    'GET /me': () => ok({ user_id: 'u1', email: 'tech@exemple.fr', organization_id: h.org.value, role: 'owner', capabilities: capabilitiesFor(h.org.value), client_ip: '127.0.0.1' }),
    'GET /groups': () => ok({ items: h.org.value === ORG ? GROUPS : [GROUPS[1]], next_offset: null }),
    'GET /machines': () => ok({ items: [M], total: 1, next_offset: null }),
    'GET /machines/{id}': () => ok(M),
  })
}

/** Plusieurs consommateurs simultanés, comme la barre latérale, la page et ses onglets. */
const Consumers = defineComponent({
  setup() {
    const a = useRmmMe()
    const b = useRmmMe()
    const groups = useMachineGroups()
    useMachineGroups()
    return () => hyper('div', [
      hyper('span', { 'data-test': 'can' }, String(a.can('remote_control') && b.can('remote_control'))),
      hyper('span', { 'data-test': 'groups' }, groups.groups.value.map((g) => g.name).join('|')),
    ])
  },
})

beforeEach(async () => {
  h.org.value = null
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Organisation active connue après le montage', () => {
  it('rien n’est demandé sans organisation ; dès qu’elle est connue, /me et /groups partent une seule fois', async () => {
    const fake = api()
    h.client = fake.client
    const w = await mount(Consumers)
    await settle()
    expect(fake.callsTo('GET', '/me')).toHaveLength(0)
    expect(fake.callsTo('GET', '/groups')).toHaveLength(0)
    expect(w.get('[data-test="can"]').text()).toBe('false')

    h.org.value = ORG
    await waitFor(() => w.get('[data-test="can"]').text() === 'true')
    await waitFor(() => w.get('[data-test="groups"]').text() !== '')
    await settle()
    expect(fake.callsTo('GET', '/me')).toHaveLength(1)
    expect(fake.callsTo('GET', '/groups')).toHaveLength(1)
    expect(w.get('[data-test="groups"]').text()).toBe(ALL_GROUP_NAMES)

    // Un composant monté ensuite (navigation interne) réutilise ce qui est chargé.
    await mount(Consumers)
    await settle()
    expect(fake.callsTo('GET', '/me')).toHaveLength(1)
    expect(fake.callsTo('GET', '/groups')).toHaveLength(1)
  })

  it('organisation déjà connue au montage : chargement immédiat, une seule requête (sans régression)', async () => {
    h.org.value = ORG
    const fake = api()
    h.client = fake.client
    const w = await mount(Consumers)
    await waitFor(() => w.get('[data-test="can"]').text() === 'true')
    await settle()
    expect(fake.callsTo('GET', '/me')).toHaveLength(1)
    expect(fake.callsTo('GET', '/groups')).toHaveLength(1)
  })

  it('changement d’organisation : droits et groupes rechargés pour la nouvelle', async () => {
    h.org.value = ORG
    const fake = api((org) => (org === ORG ? ALL : ['view_machines']))
    h.client = fake.client
    const w = await mount(Consumers)
    await waitFor(() => w.get('[data-test="can"]').text() === 'true')
    await waitFor(() => w.get('[data-test="groups"]').text() === ALL_GROUP_NAMES)

    h.org.value = OTHER_ORG
    await nextTick()
    await waitFor(() => w.get('[data-test="can"]').text() === 'false')
    await waitFor(() => w.get('[data-test="groups"]').text() === GROUPS[1]!.name)
    await settle()
    expect(fake.callsTo('GET', '/me')).toHaveLength(2)
    expect(fake.callsTo('GET', '/groups')).toHaveLength(2)
  })

  it('détail d’un appareil chargé directement : onglets et « Prendre la main » apparaissent quand l’organisation est connue', async () => {
    const fake = api()
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    expect(w.find('[data-test="tab-desktop"]').exists()).toBe(false)

    h.org.value = ORG
    await waitFor(() => w.find('[data-test="tab-desktop"]').exists())
    for (const tab of ['desktop', 'terminal', 'scripts', 'events']) {
      expect(w.get(`[data-test="tab-${tab}"]`).element.tagName).toBe('A')
    }
    const remote = w.get('[data-test="remote-control"]')
    expect(remote.element.tagName).toBe('A')
    expect(remote.attributes('aria-disabled')).toBeUndefined()
    await settle()
    expect(fake.callsTo('GET', '/me')).toHaveLength(1)
  })

  it('liste des appareils chargée directement : les groupes apparaissent quand l’organisation est connue', async () => {
    const fake = api()
    h.client = fake.client
    const w = await mount(DevicesPage, { route: '/devices' })
    await settle()
    expect(fake.callsTo('GET', '/groups')).toHaveLength(0)

    h.org.value = ORG
    await waitFor(() => w.text().includes('Siège — Lyon'))
    expect(w.text()).toContain(`répartis dans ${GROUPS.length} groupes`)
    await settle()
    expect(fake.callsTo('GET', '/groups')).toHaveLength(1)
  })
})
