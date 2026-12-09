// Écran « Appareils » : états (chargement, vide, erreur), filtres côté serveur, sélection dans l'URL,
// actions masquées selon les capacités de /me, et le critère 5 du lot 1 (100 machines < 2 s).
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h as hyper } from 'vue'

import { useRouter } from '#imports'
import { watchHelpRequests } from '~/composables/useHelpRequests'
import DevicesPage from '~/pages/devices/index.vue'

import { createFakeClient, fail, GROUP_A, GROUPS, machine, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return {
    client: null as unknown,
    capabilities: ref<string[]>([]),
    meStatus: ref('success'),
    org: ref<string | null>('org00000000000000000000000000001'),
  }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({
  me: null,
  status: h.meStatus,
  can: (c: string) => h.capabilities.value.includes(c),
  reload: async () => {},
  ready: async () => {},
}))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))

vi.mock('~/utils/auth-client', () => ({
  authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) },
}))

function fleet(n: number) {
  return Array.from({ length: n }, (_, i) => machine(i + 1))
}

/** API simulée : filtre réellement le parc selon `q` et `status`, comme le serveur. */
function serve(all: ReturnType<typeof fleet>) {
  return createFakeClient({
    'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
    'GET /machines': (opts) => {
      const q = ((opts.params as { query: Record<string, unknown> }).query ?? {}) as Record<string, string | number | undefined>
      let rows = all
      if (q.q) rows = rows.filter((m) => m.hostname.toLowerCase().includes(String(q.q).toLowerCase()))
      if (q.status) rows = rows.filter((m) => m.status === q.status)
      if (q.help_requested) rows = rows.filter((m) => 'help_request' in m && m.help_request)
      const offset = Number(q.offset ?? 0)
      const limit = Number(q.limit ?? 50)
      const items = rows.slice(offset, offset + limit)
      return ok({ items, total: rows.length, next_offset: offset + limit < rows.length ? offset + limit : null })
    },
  })
}

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'manage_machines', 'manage_enrollment']
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Appareils', () => {
  it('affiche la page courante, les compteurs et la pagination', async () => {
    const api = serve(fleet(30))
    h.client = api.client
    const w = await mount(DevicesPage, { route: '/devices' })
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 25)
    expect(w.text()).toContain('PC-0001')
    expect(w.text()).toContain('Siège — Lyon')
    expect(w.get('[data-test="page-label"]').text()).toBe('1–25 sur 30 appareils')
    expect(w.get('[data-test="status-online"]').text()).toContain('15')
    expect(w.get('[data-test="status-offline"]').text()).toContain('15')
  })

  it('à toutes les largeurs, la recherche et l’état restent visibles ; le reste est dans « Filtres », panneau ancré (#125)', async () => {
    const api = serve(fleet(3))
    h.client = api.client
    const w = await mount(DevicesPage, { route: '/devices' })
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 3)
    const panel = w.get('[data-test="filters-panel"]')
    // Un seul modèle : fermé à toutes les largeurs ; ancré sous le bouton au bureau, feuille du bas au téléphone.
    expect(panel.classes()).toEqual(expect.arrayContaining(['hidden', 'sm:absolute', 'sm:top-full', 'max-sm:fixed', 'max-sm:bottom-0']))
    expect(panel.attributes('role')).toBe('dialog')
    for (const test of ['filter-help', 'filter-os', 'filter-group', 'filter-version', 'filter-disabled']) {
      expect(panel.find(`[data-test="${test}"]`).exists(), test).toBe(true)
    }
    for (const test of ['search', 'status-online', 'view-grid']) expect(panel.find(`[data-test="${test}"]`).exists(), test).toBe(false)
    const toggle = w.get('[data-test="filters-toggle"]')
    expect(toggle.classes().join(' ')).not.toMatch(/sm:hidden/)
    expect(toggle.attributes('aria-controls')).toBe(panel.attributes('id'))
    expect(toggle.text()).toBe('Filtres')
    await toggle.trigger('click')
    expect(toggle.attributes('aria-expanded')).toBe('true')
    expect(panel.classes()).not.toContain('hidden')
    // Échap referme le panneau.
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    await waitFor(() => panel.classes().includes('hidden'))
    // Point 15 : le filtre de version s'intitule « Version » ; son nom accessible reste explicite.
    expect(w.get('[data-test="filter-version"]').attributes('placeholder')).toBe('Version')
    expect(w.get('[data-test="filter-version"]').attributes('aria-label')).toBe('Version de l’agent')
    // Un filtre posé est compté sur le bouton.
    await w.get('[data-test="filter-disabled"]').setValue(true)
    await waitFor(() => w.get('[data-test="filters-toggle"]').text() === 'Filtres (1)')
  })

  it('à toutes les largeurs : chaque filtre posé en étiquette retirable, et bandeau des demandes d’aide en attente (#125)', async () => {
    const all = fleet(3)
    all[1] = machine(2, { help_request: { id: 'h1', requested_at: new Date(Date.now() - 5 * 60_000).toISOString(), origin: 'home', message: null } })
    h.client = serve(all).client
    const w = await mount(DevicesPage, { route: '/devices?os=windows&disabled=1' })
    await waitFor(() => w.findAll('[data-chip]').length === 2)
    const chips = w.get('[data-test="filter-chips"]')
    expect(chips.classes()).not.toContain('sm:hidden')
    expect(chips.element.closest('.sm\\:hidden')).toBeNull()
    expect(w.findAll('[data-chip]').map((c) => c.text())).toEqual(['Windows', 'Inclure les désactivés'])
    // Bandeau visible tant que le filtre n'est pas posé ; un clic l'applique.
    await waitFor(() => w.find('[data-test="help-banner"]').exists())
    const banner = w.get('[data-test="help-banner"]')
    // Au bureau aussi (#125, arbitrage de la designeuse : mêmes fonctions à toutes les largeurs).
    expect(banner.classes()).not.toContain('sm:hidden')
    expect(banner.text()).toContain('1 demande d’aide')
    await banner.trigger('click')
    await waitFor(() => useRouter().currentRoute.value.query.help === '1')
    await waitFor(() => !w.find('[data-test="help-banner"]').exists())
    // Retirer une étiquette retire son filtre.
    await w.get('[data-chip="os"]').trigger('click')
    await waitFor(() => useRouter().currentRoute.value.query.os === undefined)
  })

  it('« ⋯ » de l’en-tête : le menu commun, entrées en données', async () => {
    h.client = serve(fleet(2)).client
    const w = await mount(DevicesPage, { route: '/devices' })
    await waitFor(() => w.find('[data-test="more-actions"]').exists())
    const menu = w.findComponent({ name: 'RmmMoreMenu' })
    const labels = (menu.props('items') as { label: string }[]).map((i) => i.label)
    expect(labels).toEqual(['Rechercher un logiciel', 'Jetons d’enrôlement', 'Exporter'])
  })

  it('état vide filtré, et erreur avec « Réessayer »', async () => {
    const api = serve([])
    h.client = api.client
    const w = await mount(DevicesPage, { route: '/devices?q=inconnu' })
    await waitFor(() => w.find('[data-test="empty"]').exists())
    expect(w.get('[data-test="empty"]').text()).toBe('Aucun appareil ne correspond à ces filtres.')

    api.routes['GET /machines'] = () => fail(500, 'internal')
    const w2 = await mount(DevicesPage, { route: '/devices?status=offline' })
    await waitFor(() => w2.find('[data-test="load-error"]').exists())
    expect(w2.get('[data-test="load-error"]').text()).toContain('Erreur interne du serveur.')
  })

  it('le filtre d’état est appliqué par le serveur', async () => {
    const api = serve(fleet(10))
    h.client = api.client
    const w = await mount(DevicesPage, { route: '/devices' })
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 10)
    await w.get('[data-test="status-online"]').trigger('click')
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 5)
    // Page, compteurs en ligne et hors ligne, compteur des demandes d'aide : la page est la 4e avant la fin.
    const last = api.callsTo('GET', '/machines').at(-4)
    expect(last?.options.params?.query).toMatchObject({ status: 'online', limit: 25, offset: 0 })
  })

  it('lot 13 : pastille « Demande d’aide », compteur et filtre appliqué par le serveur', async () => {
    const all = fleet(6)
    all[2] = machine(3, { help_request: { id: 'h1', requested_at: new Date(Date.now() - 5 * 60_000).toISOString(), origin: 'home', message: null } })
    const api = serve(all)
    h.client = api.client
    const w = await mount(DevicesPage, { route: '/devices' })
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 6)
    const badges = w.findAll('[data-test="help-badge"]')
    expect(badges).toHaveLength(1)
    expect(badges[0]?.text()).toBe('Demande d’aide')
    expect(badges[0]?.attributes('title')).toBe('L’utilisateur a demandé de l’aide il y a 5 minutes')
    expect(w.get('[data-test="help-count"]').text()).toBe('1')
    await w.get('[data-test="filter-help"]').trigger('click')
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 1)
    expect(w.get('[data-test="filter-help"]').attributes('aria-pressed')).toBe('true')
    expect(api.callsTo('GET', '/machines').at(-4)?.options.params?.query).toMatchObject({ help_requested: true, limit: 25, offset: 0 })
  })

  it('lot 1 critère 5 : 100 machines s’affichent puis se filtrent en moins de 2 s', async () => {
    const api = serve(fleet(100))
    h.client = api.client
    const start = performance.now()
    const w = await mount(DevicesPage, { route: '/devices' })
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 25)
    const search = w.get('[data-test="search"]')
    await search.setValue('PC-009')
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 10)
    expect(performance.now() - start).toBeLessThan(2000)
    expect(w.get('[data-test="page-label"]').text()).toBe('1–10 sur 10 appareils')
  })

  it('la sélection multiple vit dans l’URL (?selected=)', async () => {
    const api = serve(fleet(3))
    h.client = api.client
    const w = await mount(DevicesPage, { route: '/devices' })
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 3)
    await w.get('[data-test="select-page"]').trigger('click')
    await waitFor(() => w.find('[data-test="selection-bar"]').exists())
    const router = useRouter()
    expect(String(router.currentRoute.value.query.selected).split(',')).toHaveLength(3)
    expect(w.get('[data-test="selection-bar"]').text()).toContain('3 appareils sélectionnés')
    await w.get('[data-test="clear-selection"]').trigger('click')
    await waitFor(() => !w.find('[data-test="selection-bar"]').exists())
  })

  it('masque les actions que le rôle ne permet pas', async () => {
    h.capabilities.value = ['view_machines']
    const api = serve(fleet(2))
    h.client = api.client
    const w = await mount(DevicesPage, { route: `/devices?group=${GROUP_A}&selected=${machine(1).id}` })
    await waitFor(() => w.findAll('[data-test="device-row"]').length === 2)
    expect(w.find('[data-test="add-device"]').exists()).toBe(false)
    expect(w.find('[data-test="bulk-move"]').exists()).toBe(false)
    expect(w.find('[data-test="edit-group"]').exists()).toBe(false)
    expect(w.find('[data-test="bulk-run"]').exists()).toBe(false)

    h.capabilities.value = ['view_machines', 'manage_machines', 'manage_enrollment', 'run_commands']
    await waitFor(() => w.find('[data-test="add-device"]').exists())
    expect(w.find('[data-test="bulk-move"]').exists()).toBe(true)
    // La sélection passe à l'écran d'exécution (autre tâche) par `?machines=`.
    expect(w.get('[data-test="bulk-run"]').attributes('href')).toBe(`/executions/new?machines=${machine(1).id}`)
  })
})

describe('compteur du menu « Appareils » (lot 13)', () => {
  const Counter = defineComponent({
    setup() {
      const { count } = watchHelpRequests()
      return () => hyper('span', { 'data-test': 'count' }, String(count.value))
    },
  })

  it('appareils dont l’utilisateur demande de l’aide, lus avec `help_requested`', async () => {
    const all = fleet(4).map((m, i) => (i < 2 ? { ...m, help_request: { id: `h${i}`, requested_at: '2026-12-01T09:00:00Z', origin: 'home', message: null } } : m))
    const api = serve(all)
    h.client = api.client
    const w = await mount(Counter)
    await waitFor(() => w.get('[data-test="count"]').text() === '2')
    expect(api.callsTo('GET', '/machines')[0]?.options.params?.query).toEqual({ help_requested: true, limit: 1 })
  })

  it('sans la capacité view_machines : rien demandé', async () => {
    h.capabilities.value = []
    const api = serve(fleet(2))
    h.client = api.client
    const w = await mount(Counter)
    await new Promise((r) => setTimeout(r, 20))
    expect(w.get('[data-test="count"]').text()).toBe('0')
    expect(api.callsTo('GET', '/machines')).toHaveLength(0)
  })
})
