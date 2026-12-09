// Liste d'IP (S14, R11, E19) : validation en direct, avertissements avant 0.0.0.0/0 et avant une
// modification qui couperait l'IP courante, rien n'est envoyé sans confirmation explicite.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import PoliciesPage from '~/pages/settings/policies.vue'

import { createFakeClient, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: { value: { client_ip: '203.0.113.7' } }, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const CLIENT_IP = '203.0.113.7'

function entry(id: string, cidr: string, extra: Record<string, unknown> = {}) {
  return { id, cidr, label: `Entrée ${id}`, created_by: 'u1', created_at: '2026-11-01T10:00:00Z', active: true, expires_at: null, ...extra }
}

function api(items: ReturnType<typeof entry>[]) {
  return createFakeClient({
    'GET /ip-allowlist': () => ok({ items, next_offset: null, restricted: items.length > 0, client_ip: CLIENT_IP }),
    'POST /ip-allowlist': (opts) => ok(entry('new', (opts.body as { cidr: string }).cidr), 201),
    'DELETE /ip-allowlist/{id}': () => ok(undefined, 204),
  })
}

beforeEach(async () => {
  h.capabilities.value = ['manage_ip_allowlist']
  await resetApp()
})
afterEach(async () => {
  window.matchMedia = originalMatchMedia
  await resetApp()
})

// Le « ⋯ » d'une entrée est le menu commun (RmmMoreMenu) : au téléphone, un panneau dont les entrées sont
// de simples boutons ; on le simule pour choisir une entrée sans piloter le menu flottant.
const originalMatchMedia = window.matchMedia
function asPhone() {
  window.matchMedia = ((query: string) => ({
    matches: query === '(max-width: 639.98px)',
    media: query,
    onchange: null,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false,
  })) as typeof window.matchMedia
}
async function choose(w: Awaited<ReturnType<typeof mount>>, index: number, item: string) {
  await waitFor(() => w.findAll('[data-test="ip-more"]')[index]?.attributes('data-menu') === 'sheet')
  await w.findAll('[data-test="ip-more"]')[index]!.trigger('click')
  await waitFor(() => !!document.body.querySelector(`[data-test="${item}"]`))
  document.body.querySelector<HTMLButtonElement>(`[data-test="${item}"]`)!.click()
}

async function type(w: Awaited<ReturnType<typeof mount>>, cidr: string, label = 'Bureau') {
  await w.get('[data-test="ip-cidr"]').setValue(cidr)
  await w.get('[data-test="ip-label"]').setValue(label)
}

describe('Liste d’IP de l’organisation', () => {
  it('liste vide : « non restreinte » affichée en clair, avec l’IP vue par le serveur', async () => {
    h.client = api([]).client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    await waitFor(() => w.find('[data-test="restriction-status"]').exists())
    expect(w.get('[data-test="restriction-status"]').text()).toContain('Non restreinte')
    expect(w.get('[data-test="client-ip"]').text()).toContain(CLIENT_IP)
    expect(w.get('[data-test="recovery"]').text()).toContain('E8')
  })

  it('valide le CIDR en direct (bits d’hôte, syntaxe) et bloque l’ajout', async () => {
    h.client = api([]).client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    await waitFor(() => w.find('[data-test="ip-cidr"]').exists())
    await type(w, '10.0.0.1/24')
    expect(w.get('[data-test="ip-cidr-hint"]').text()).toContain('Bits d’hôte non nuls')
    expect(w.get('[data-test="ip-add"]').attributes('disabled')).toBeDefined()
    await type(w, '10.0.0/8')
    expect(w.get('[data-test="ip-cidr-hint"]').text()).toContain('Format attendu')
    await type(w, '203.0.113.7')
    expect(w.get('[data-test="ip-cidr-hint"]').text()).toContain('203.0.113.7/32')
    expect(w.get('[data-test="ip-add"]').attributes('disabled')).toBeUndefined()
  })

  it('première entrée qui exclut l’IP courante : avertissement de verrouillage, rien envoyé sans confirmation', async () => {
    const fake = api([])
    h.client = fake.client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    await waitFor(() => w.find('[data-test="ip-cidr"]').exists())
    await type(w, '198.51.100.0/24')
    await w.get('[data-test="ip-form"]').trigger('submit')
    await waitFor(() => !!document.body.querySelector('[data-test="warning-locksOut"]'))
    expect(document.body.querySelector('[data-test="warning-locksOut"]')?.textContent).toContain(CLIENT_IP)
    expect(fake.callsTo('POST', '/ip-allowlist')).toHaveLength(0)

    const ack = document.body.querySelector<HTMLInputElement>('[data-test="acknowledge"]')!
    ack.click()
    await waitFor(() => ack.checked)
    const confirm = [...document.body.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Confirmer')!
    await waitFor(() => !confirm.disabled)
    confirm.click()
    await waitFor(() => fake.callsTo('POST', '/ip-allowlist').length === 1)
    expect(fake.callsTo('POST', '/ip-allowlist')[0]?.options.body).toMatchObject({ cidr: '198.51.100.0/24', label: 'Bureau', expires_at: null })
  })

  it('0.0.0.0/0 : avertissement explicite en ligne et à la confirmation', async () => {
    const fake = api([entry('a', '203.0.113.0/24')])
    h.client = fake.client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    await waitFor(() => w.find('[data-test="ip-cidr"]').exists())
    await type(w, '0.0.0.0/0')
    expect(w.find('[data-test="catch-all-warning"]').exists()).toBe(true)
    await w.get('[data-test="ip-form"]').trigger('submit')
    await waitFor(() => !!document.body.querySelector('[data-test="warning-catchAll"]'))
    expect(document.body.querySelector('[data-test="warning-locksOut"]')).toBeNull()
    expect(fake.callsTo('POST', '/ip-allowlist')).toHaveLength(0)
  })

  it('une entrée sans risque est ajoutée directement', async () => {
    const fake = api([entry('a', '203.0.113.0/24')])
    h.client = fake.client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    await waitFor(() => w.find('[data-test="ip-cidr"]').exists())
    await type(w, '198.51.100.0/24')
    await w.get('[data-test="ip-form"]').trigger('submit')
    await waitFor(() => fake.callsTo('POST', '/ip-allowlist').length === 1)
    expect(document.body.querySelector('[data-test^="warning-"]')).toBeNull()
  })

  it('supprimer la seule entrée qui couvre l’IP courante : verrouillage annoncé', async () => {
    asPhone()
    const fake = api([entry('a', '203.0.113.0/24'), entry('b', '198.51.100.0/24')])
    h.client = fake.client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    await waitFor(() => w.findAll('[data-test="ip-entry"]').length === 2)
    await choose(w, 0, 'ip-delete')
    await waitFor(() => !!document.body.querySelector('[data-test="warning-locksOut"]'))
    expect(fake.callsTo('DELETE', '/ip-allowlist/{id}')).toHaveLength(0)
  })

  it('supprimer une entrée sans risque : toujours confirmé, la fenêtre nomme l’entrée (#125)', async () => {
    asPhone()
    const fake = api([entry('a', '203.0.113.0/24'), entry('b', '198.51.100.0/24')])
    h.client = fake.client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    await waitFor(() => w.findAll('[data-test="ip-entry"]').length === 2)
    // Pas de corbeille seule : Supprimer est la dernière entrée du « ⋯ », en rouge.
    expect(w.find('[data-test="ip-delete"]').exists()).toBe(false)
    await choose(w, 1, 'ip-delete')
    expect(document.body.querySelector('[data-test="ip-delete"]')?.className).toContain('text-(--err)')
    await waitFor(() => document.body.textContent?.includes('Retirer 198.51.100.0/24 ?') ?? false)
    expect(document.body.querySelector('[data-test^="warning-"]')).toBeNull()
    expect(document.body.querySelector('[data-test="acknowledge"]')).toBeNull()
    expect(fake.callsTo('DELETE', '/ip-allowlist/{id}')).toHaveLength(0)
    const confirm = [...document.body.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Confirmer')!
    await waitFor(() => !confirm.disabled)
    confirm.click()
    await waitFor(() => fake.callsTo('DELETE', '/ip-allowlist/{id}').length === 1)
  })

  it('sans la capacité manage_ip_allowlist : écran refusé', async () => {
    h.capabilities.value = []
    h.client = api([]).client
    const w = await mount(PoliciesPage, { route: '/settings/policies' })
    expect(w.find('[data-test="forbidden"]').exists()).toBe(true)
    expect(w.find('[data-test="ip-form"]').exists()).toBe(false)
  })
})
