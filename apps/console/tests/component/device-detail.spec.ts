// Détail d'un appareil : en-tête, onglets des autres lots désactivés, inventaire (onglet Général),
// logiciels avec recherche, appareil introuvable.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'

import { DEVICE_CONTEXT } from '~/composables/useDeviceContext'
import DevicePage from '~/pages/devices/[id].vue'
import GeneralTab from '~/pages/devices/[id]/index.vue'
import SoftwareTab from '~/pages/devices/[id]/software.vue'

import { createFakeClient, fail, GROUPS, machine, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const M = machine(2, { disabled_at: null })

const INVENTORY = {
  machine_id: M.id,
  received_at: '2026-11-27T09:00:00Z',
  collected_at: '2026-11-27T08:59:00Z',
  hostname: M.hostname,
  domain: 'CORP',
  os: { family: 'windows', name: 'Windows 11 Pro', version: '23H2', build: '22631.4460', arch: 'x86_64' },
  hardware: { cpu_model: 'Intel Core i5-1245U', cpu_cores: 10, cpu_threads: 12, memory_bytes: 16 * 1024 ** 3, manufacturer: 'Dell Inc.', model: 'Latitude 5430', serial_number: 'ABC1234' },
  disks: [{ mount_point: 'C:', total_bytes: 512 * 1024 ** 3, free_bytes: 51.2 * 1024 ** 3, file_system: 'NTFS' }],
  network: [{ name: 'Ethernet', addresses: ['10.0.0.12/24', 'fe80::1/64'], mac_address: '00:11:22:33:44:55' }],
  logged_on_users: ['CORP\\claire.morel'],
  software_count: 3,
  boot_time: null,
}

const SOFTWARE = [
  { name: 'Mozilla Firefox (x64 fr)', publisher: 'Mozilla', version: '128.0.3', install_date: '20261012' },
  { name: '7-Zip 24.08 (x64)', publisher: 'Igor Pavlov', version: '24.08', install_date: null },
  { name: 'Microsoft Edge', publisher: 'Microsoft Corporation', version: '131.0.2903.70', install_date: null },
]

function api() {
  return createFakeClient({
    'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
    'GET /machines/{id}': (opts) => ((opts.params as { path: { id: string } }).path.id === M.id ? ok(M) : fail(404, 'not_found')),
    'GET /machines/{id}/inventory': () => ok(INVENTORY),
    'GET /machines/{id}/software': () => ok({ items: SOFTWARE, next_offset: null }),
  })
}

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'manage_machines']
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

function context() {
  return { global: { provide: { [DEVICE_CONTEXT as symbol]: { machine: ref(M), reload: async () => {} } } } }
}

describe('Détail d’un appareil', () => {
  it('en-tête, onglets livrés actifs, onglets des autres lots désactivés', async () => {
    h.client = api().client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    expect(w.get('[data-test="hostname"]').text()).toBe(M.hostname)
    expect(w.text()).toContain('Siège — Lyon')
    expect(w.get('[data-test="tab-general"]').element.tagName).toBe('A')
    expect(w.get('[data-test="tab-software"]').element.tagName).toBe('A')
    for (const tab of ['desktop', 'terminal', 'files', 'events']) {
      expect(w.get(`[data-test="tab-${tab}"]`).attributes('aria-disabled')).toBe('true')
    }
    expect(w.get('[data-test="tab-desktop"]').text()).toBe('Bureau')
  })

  it('appareil introuvable (ou d’une autre organisation)', async () => {
    h.client = api().client
    const w = await mount(DevicePage, { route: '/devices/0b6f2a52-6a0e-4c43-9a83-1f1a4d0cffff' })
    await waitFor(() => w.find('[data-test="not-found"]').exists())
  })

  it('onglet Général : système, disques, réseau, utilisateurs connectés, agent', async () => {
    h.client = api().client
    const w = await mount(GeneralTab, { route: `/devices/${M.id}`, ...context() })
    await waitFor(() => w.find('[data-test="disks"]').exists())
    const text = w.text()
    expect(text).toContain('Windows 11 Pro 23H2')
    expect(text).toContain('Intel Core i5-1245U')
    expect(text).toContain('10 cœurs · 12 threads')
    expect(text).toContain('Dell Inc. Latitude 5430')
    expect(text).toContain('Disque C:')
    expect(text).toMatch(/90\s%/)
    expect(w.get('[data-test="network"]').text()).toContain('10.0.0.12/24')
    expect(w.get('[data-test="logged-on"]').text()).toContain('CORP\\claire.morel')
    expect(text).toContain(M.agent_id)
  })

  it('onglet Général : inventaire pas encore reçu', async () => {
    const fake = api()
    fake.routes['GET /machines/{id}/inventory'] = () => fail(404, 'not_found')
    h.client = fake.client
    const w = await mount(GeneralTab, { route: `/devices/${M.id}`, ...context() })
    await waitFor(() => w.find('[data-test="inventory-missing"]').exists())
  })

  it('onglet Logiciels : recherche locale', async () => {
    h.client = api().client
    const w = await mount(SoftwareTab, { route: `/devices/${M.id}/software`, ...context() })
    await waitFor(() => w.findAll('[data-test="software-row"]').length === 3)
    await w.get('[data-test="software-search"]').setValue('mozilla')
    expect(w.findAll('[data-test="software-row"]')).toHaveLength(1)
    expect(w.get('[data-test="software-count"]').text()).toBe('1 sur 3 logiciels')
    await w.get('[data-test="software-search"]').setValue('introuvable')
    expect(w.get('[data-test="empty"]').text()).toBe('Aucun logiciel ne correspond à cette recherche.')
  })
})
