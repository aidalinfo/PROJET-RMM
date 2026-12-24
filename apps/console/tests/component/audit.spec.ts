// Journal d'audit : rendu des entrées (action traduite, acteur, cible, résultat), filtres envoyés à
// l'API, masquage sans la capacité view_audit. MCP v2 : filtre « Agents IA » (`via=mcp`) et script
// intégral dans le détail d'un événement.
import { mockNuxtImport, registerEndpoint } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import AuditPage from '~/pages/audit.vue'

import { createFakeClient, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

registerEndpoint('/api/console/members', () => [{ userId: 'user0000000000000000000000000001', name: 'Claire Morel', email: 'claire@exemple.fr' }])

const ENTRIES = [
  { id: 2, occurred_at: '2026-11-27T10:15:00Z', actor_kind: 'user', actor_id: 'user0000000000000000000000000001', action: 'machine.disable', outcome: 'success', details: {}, source_ip: '203.0.113.7', target_kind: 'machine', target_id: '0b6f2a52-6a0e-4c43-9a83-1f1a4d0c0002' },
  { id: 1, occurred_at: '2026-11-27T09:00:00Z', actor_kind: 'user', actor_id: 'user0000000000000000000000000002', action: 'ip_allowlist.add', outcome: 'denied', details: { cidr: '0.0.0.0/0' }, source_ip: null, target_kind: 'ip_entry', target_id: null },
]

beforeEach(async () => {
  h.capabilities.value = ['view_audit']
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Journal d’audit', () => {
  it('affiche action, acteur, cible et résultat', async () => {
    h.client = createFakeClient({
      'GET /audit': () => ok({ items: ENTRIES, next_offset: null }),
      'GET /machines/{id}': () => ok({ id: '0b6f2a52-6a0e-4c43-9a83-1f1a4d0c0002', hostname: 'PC-ACCUEIL-01' }),
    }).client
    const w = await mount(AuditPage, { route: '/audit' })
    await waitFor(() => w.findAll('[data-test="audit-row"]').length === 2)
    const [first, second] = w.findAll('[data-test="audit-row"]')
    expect(first!.text()).toContain('Appareil désactivé')
    expect(first!.text()).toContain('Réussi')
    // Recette du 8/12 (#125, point 8) : le nom du poste en lien, l'identifiant brut dans « Détails ».
    await waitFor(() => first!.find('[data-test="audit-target"] a').exists())
    expect(first!.get('[data-test="audit-target"] a').attributes('href')).toBe('/devices/0b6f2a52-6a0e-4c43-9a83-1f1a4d0c0002')
    expect(first!.get('[data-test="audit-target"] a').text()).toBe('PC-ACCUEIL-01')
    expect(first!.get('[data-test="audit-meta"]').text()).not.toContain('0b6f2a52')
    expect(first!.get('[data-test="audit-target-id"]').text()).toContain('0b6f2a52-6a0e-4c43-9a83-1f1a4d0c0002')
    expect(first!.get('[data-test="audit-target-id"]').element.closest('details')).not.toBeNull()
    // Le « · » termine l'élément précédent : aucun élément de la ligne ne commence par « · ».
    const parts = first!.get('[data-test="audit-meta"]').findAll(':scope > span').map((p) => p.text())
    expect(parts.length).toBe(3)
    expect(parts.some((p) => p.startsWith('·'))).toBe(false)
    expect(parts[0]).toMatch(/·$/)
    await waitFor(() => first!.text().includes('Claire Morel'))
    expect(second!.text()).toContain('Entrée ajoutée à la liste d’IP')
    expect(second!.text()).toContain('Refusé')
    expect(second!.text()).toContain('user0000000000000000000000000002')
  })

  it('à toutes les largeurs, seul le résultat reste visible ; le reste est dans « Filtres » (#125)', async () => {
    h.client = createFakeClient({ 'GET /audit': () => ok({ items: [], next_offset: null }) }).client
    const w = await mount(AuditPage, { route: '/audit' })
    await waitFor(() => w.find('[data-test="empty"]').exists())
    const panel = w.get('[data-test="filters-panel"]')
    expect(panel.classes()).toEqual(expect.arrayContaining(['hidden', 'sm:absolute', 'max-sm:fixed']))
    for (const test of ['family-all', 'family-terminal', 'family-desktop', 'via-mcp', 'filter-target-kind', 'filter-target-id', 'filter-actor', 'filter-since', 'filter-until']) {
      expect(panel.find(`[data-test="${test}"]`).exists(), test).toBe(true)
    }
    expect(panel.find('[data-test="filter-outcome"]').exists()).toBe(false)
    expect(w.get('[data-test="filter-outcome"]').attributes('aria-label')).toBe('Résultat')
    const toggle = w.get('[data-test="filters-toggle"]')
    expect(toggle.classes().join(' ')).not.toMatch(/sm:hidden/)
    expect(toggle.text()).toBe('Filtres')
    await toggle.trigger('click')
    expect(toggle.attributes('aria-expanded')).toBe('true')
    expect(panel.classes()).not.toContain('hidden')
    await w.get('[data-test="family-ip_allowlist"]').trigger('click')
    await waitFor(() => w.get('[data-test="filters-toggle"]').text() === 'Filtres (1)')
  })

  it('chaque filtre posé devient une étiquette retirable d’un clic (#125, arbitrage 6)', async () => {
    h.client = createFakeClient({ 'GET /audit': () => ok({ items: [], next_offset: null }) }).client
    const w = await mount(AuditPage, { route: '/audit?family=ip_allowlist&via=mcp&actor=u1' })
    await waitFor(() => w.findAll('[data-chip]').length === 3)
    // Étiquettes à toutes les largeurs, sous la barre de filtres.
    expect(w.get('[data-test="filter-chips"]').classes()).not.toContain('sm:hidden')
    expect(w.findAll('[data-chip]').map((c) => c.attributes('data-chip'))).toEqual(['family', 'via', 'actor'])
    expect(w.get('[data-chip="actor"]').text()).toBe('Identifiant de l’acteur : u1')
    await w.get('[data-chip="via"]').trigger('click')
    await waitFor(() => w.findAll('[data-chip]').length === 2)
    expect(w.get('[data-test="filters-toggle"]').text()).toBe('Filtres (2)')
  })

  it('les filtres sont transmis à l’API', async () => {
    const fake = createFakeClient({ 'GET /audit': () => ok({ items: [], next_offset: null }) })
    h.client = fake.client
    const w = await mount(AuditPage, { route: '/audit?target_kind=machine&target_id=m1' })
    await waitFor(() => w.find('[data-test="empty"]').exists())
    await w.get('[data-test="family-ip_allowlist"]').trigger('click')
    await waitFor(() => fake.callsTo('GET', '/audit').some((c) => c.options.params?.query?.action === 'ip_allowlist.'))
    await w.get('[data-test="filter-outcome"]').setValue('failure')
    await waitFor(() => fake.callsTo('GET', '/audit').some((c) => c.options.params?.query?.outcome === 'failure'))
    expect(fake.callsTo('GET', '/audit').at(-1)?.options.params?.query).toMatchObject({ action: 'ip_allowlist.', outcome: 'failure', target_kind: 'machine', target_id: 'm1', limit: 50, offset: 0 })
  })

  it('filtre « Agents IA » : via=mcp envoyé, combiné à la catégorie, retiré au second clic', async () => {
    const fake = createFakeClient({ 'GET /audit': () => ok({ items: [], next_offset: null }) })
    h.client = fake.client
    const w = await mount(AuditPage, { route: '/audit?family=command' })
    await waitFor(() => w.find('[data-test="empty"]').exists())
    expect(w.get('[data-test="via-mcp"]').text()).toBe('Agents IA')
    expect(w.get('[data-test="via-mcp"]').attributes('aria-pressed')).toBe('false')
    await w.get('[data-test="via-mcp"]').trigger('click')
    await waitFor(() => fake.callsTo('GET', '/audit').some((c) => c.options.params?.query?.via === 'mcp'))
    expect(fake.callsTo('GET', '/audit').at(-1)?.options.params?.query).toMatchObject({ via: 'mcp', action: 'command.' })
    await waitFor(() => w.get('[data-test="via-mcp"]').attributes('aria-pressed') === 'true')
    await w.get('[data-test="via-mcp"]').trigger('click')
    await waitFor(() => fake.callsTo('GET', '/audit').at(-1)?.options.params?.query?.via === undefined)
  })

  // ui-3e73f639 : le panneau est une colonne flex qui défile (`max-h`). Un enfant direct à hauteur fixe y rétrécit
  // jusqu'à son texte dès que le contenu dépasse (à 390 px, moins de 44 px à toucher).
  it('panneau « Filtres » : « Agents IA » garde sa hauteur quand le contenu dépasse', async () => {
    h.client = createFakeClient({ 'GET /audit': () => ok({ items: [], next_offset: null }) }).client
    const w = await mount(AuditPage, { route: '/audit' })
    await waitFor(() => w.find('[data-test="empty"]').exists())
    const panel = w.get('[data-test="filters-panel"]')
    expect(panel.classes()).toEqual(expect.arrayContaining(['flex-col', 'overflow-y-auto', 'max-sm:max-h-[85vh]']))
    const fixed = [...panel.element.children].filter((el) => /(^|\s)h-/.test(el.className))
    expect(fixed.map((el) => el.getAttribute('data-test'))).toEqual(['via-mcp'])
    for (const el of fixed) expect(el.classList.contains('shrink-0')).toBe(true)
  })

  it('détail : le script intégral en chasse fixe, séparé des autres détails', async () => {
    const script = 'Restart-Service Spooler -Force\nGet-Service Spooler'
    const entry = {
      id: 3,
      occurred_at: '2026-11-30T10:00:00Z',
      actor_kind: 'user',
      actor_id: 'user0000000000000000000000000001',
      action: 'ai_action.proposed',
      outcome: 'success',
      details: { via: 'mcp', client_id: 'cli-1', request_id: 'r1', script, script_sha256: 'ab'.repeat(32) },
      source_ip: null,
      target_kind: 'ai_action_request',
      target_id: 'r1',
    }
    h.client = createFakeClient({ 'GET /audit': () => ok({ items: [entry], next_offset: null }) }).client
    const w = await mount(AuditPage, { route: '/audit?via=mcp' })
    await waitFor(() => w.findAll('[data-test="audit-row"]').length === 1)
    const row = w.get('[data-test="audit-row"]')
    expect(row.text()).toContain('Action proposée par un agent IA')
    const pre = row.get('[data-test="audit-script"]')
    expect(pre.element.tagName).toBe('PRE')
    expect(pre.element.textContent).toBe(script)
    expect(pre.classes()).toContain('font-mono')
    const others = row.get('[data-test="audit-details"]').text()
    expect(others).toContain('"client_id": "cli-1"')
    expect(others).not.toContain('Restart-Service')
  })

  it('sans la capacité view_audit : écran refusé', async () => {
    h.capabilities.value = ['view_machines']
    h.client = createFakeClient({}).client
    const w = await mount(AuditPage, { route: '/audit' })
    expect(w.find('[data-test="forbidden"]').exists()).toBe(true)
    expect(w.findAll('[data-test="audit-row"]')).toHaveLength(0)
  })
})
