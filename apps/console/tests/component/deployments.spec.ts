// Déploiements et correctifs Windows (lot 5) : création depuis une sélection de la liste des appareils,
// suivi par machine (critère 1 : état, code de retour, date, journal), relance (critère 2 : le texte dit
// que seules les machines en échec ou hors ligne repartent, et l'appel part), annulation, correctifs en
// attente (rafraîchissement long, installation déclenchée, critère 4), masquage par capacité ; lot 9 :
// seules les machines du bon système sont proposées, « non applicable » affiché.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'

import { useRouter } from '#imports'
import { DEVICE_CONTEXT } from '~/composables/useDeviceContext'
import CampaignPage from '~/pages/agent-updates/[id].vue'
import DeploymentPage from '~/pages/deployments/[id].vue'
import NewDeploymentPage from '~/pages/deployments/new.vue'
import DevicePage from '~/pages/devices/[id].vue'
import UpdatesTab from '~/pages/devices/[id]/updates.vue'
import DevicesPage from '~/pages/devices/index.vue'
import { RMM_CLIENT_KEY } from '~/utils/rmm-client'

import { createFakeClient, fail, GROUPS, machine, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), stopCapabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), canStop: (c: string) => h.capabilities.value.includes(c) || h.stopCapabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const M1 = machine(2)
const M2 = machine(3)
const M3 = machine(4)
const M4 = machine(6)
const PKG = '5a5a5a5a-0000-4000-8000-000000000001'
const VERSION = '5a5a5a5a-0000-4000-8000-0000000000a2'
const DEP = '6b6b6b6b-0000-4000-8000-000000000001'
const SHA = 'cd'.repeat(32)

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((r) => (resolve = r))
  return { promise, resolve }
}
function dialogOf(selector: string): HTMLElement {
  const dialog = document.body.querySelector(selector)?.closest<HTMLElement>('[role="dialog"]')
  if (!dialog) throw new Error(`boîte de dialogue introuvable autour de ${selector}`)
  return dialog
}
function openDialog(): HTMLElement {
  const dialogs = [...document.body.querySelectorAll<HTMLElement>('[role="dialog"]')]
  const last = dialogs[dialogs.length - 1]
  if (!last) throw new Error('aucune boîte de dialogue ouverte')
  return last
}
function buttonIn(root: ParentNode, text: string): HTMLButtonElement {
  const b = [...root.querySelectorAll<HTMLButtonElement>('button')].find((x) => x.textContent?.trim() === text)
  if (!b) throw new Error(`bouton « ${text} » introuvable`)
  return b
}

const counts = (extra: Record<string, number> = {}) => ({ total: 4, pending: 0, running: 0, succeeded: 1, succeeded_reboot_required: 1, failed: 1, offline: 1, cancelled: 0, ...extra })
function deployment(extra: Record<string, unknown> = {}) {
  return {
    id: DEP,
    name: '7-Zip 24.08',
    kind: 'package',
    status: 'completed',
    counts: counts(),
    created_at: '2026-11-27T08:00:00Z',
    created_by: 'u1',
    start_at: '2026-11-27T08:00:00Z',
    expires_at: '2026-12-04T08:00:00Z',
    finished_at: '2026-11-27T09:00:00Z',
    cancelled_at: null,
    max_attempts: 2,
    max_concurrency: 10,
    timeout_secs: 3600,
    maintenance_window_id: null,
    package_version_id: VERSION,
    package: { kind: 'msi', name: '7-Zip', version: '24.08', sha256: SHA },
    target_group_id: null,
    update_ids: [],
    ...extra,
  }
}
const target = (m: ReturnType<typeof machine>, status: string, extra: Record<string, unknown> = {}) => ({
  machine_id: m.id,
  hostname: m.hostname,
  status,
  attempts: 1,
  exit_code: null,
  dispatched_at: '2026-11-27T08:01:00Z',
  started_at: '2026-11-27T08:01:05Z',
  finished_at: null,
  stage: null,
  stop: null,
  failure_reason: null,
  log_tail: '',
  update_results: null,
  ...extra,
})
const TARGETS = [
  target(M1, 'succeeded', { exit_code: 0, finished_at: '2026-11-27T08:03:00Z' }),
  target(M2, 'succeeded_reboot_required', { exit_code: 3010, finished_at: '2026-11-27T08:04:00Z' }),
  target(M3, 'failed', { exit_code: 1603, finished_at: '2026-11-27T08:05:00Z', failure_reason: 'code de retour non reconnu comme un succès', log_tail: 'MSI (s) Erreur 1603 : échec fatal' }),
  target(M4, 'offline', { dispatched_at: null, started_at: null }),
]

// Entrées telles que le serveur les écrit (crates/server-core/src/repo/deployments.rs), plus un code
// que cette console ne connaît pas encore.
const EVENTS = [
  { id: 1, kind: 'created', machine_id: null, message: '4 machine(s) visée(s)', occurred_at: '2026-11-27T08:00:00Z' },
  { id: 2, kind: 'failed', machine_id: M3.id, message: 'échec (code 1603) : aucun résultat de l\'agent dans le délai', occurred_at: '2026-11-27T08:05:00Z' },
  { id: 3, kind: 'paused', machine_id: null, message: 'suspendu par un administrateur', occurred_at: '2026-11-27T08:06:00Z' },
]

function detailApi(dep = deployment()) {
  return createFakeClient({
    'GET /deployments/{id}': () => ok(dep),
    'GET /deployments/{id}/targets': () => ok({ items: TARGETS, next_offset: null }),
    'GET /deployments/{id}/events': () => ok({ items: EVENTS, next_offset: null }),
    'POST /deployments/{id}/retry': () => ok({ retried: 2, deployment: deployment({ status: 'running', counts: counts({ failed: 0, offline: 0, pending: 2 }) }) }),
    'POST /deployments/{id}/cancel': () => ok(deployment({ status: 'cancelled' })),
  })
}

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'manage_packages', 'install_patches']
  h.stopCapabilities.value = []
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Nouveau déploiement', () => {
  function newApi() {
    const machines = [M1, M2]
    return createFakeClient({
      'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
      'GET /machines': () => ok({ items: machines, total: machines.length, next_offset: null }),
      'GET /machines/{id}': (opts) => {
        const m = machines.find((x) => x.id === (opts.params as { path: { id: string } }).path.id)
        return m ? ok(m) : fail(404, 'not_found')
      },
      'GET /packages': () => ok({ items: [{ id: PKG, name: '7-Zip', description: '', created_at: '2026-11-20T10:00:00Z', created_by: 'u1', retired_at: null }], next_offset: null }),
      'GET /packages/{id}': () => ok({ package: { id: PKG, name: '7-Zip' }, versions: [{ id: VERSION, package_id: PKG, kind: 'msi', version: '24.08', ready: true, sha256: SHA, created_at: '2026-11-20T10:00:00Z', retired_at: null, install_args: [], success_exit_codes: [0], timeout_secs: 3600 }] }),
      'GET /package-versions/{id}': () => ok({ id: VERSION, package_id: PKG, kind: 'msi', version: '24.08', ready: true }),
      'GET /maintenance-windows': () => ok({ items: [{ id: 'w1', name: 'Nuits', days: ['monday'], start_time: '22:00', duration_minutes: 120, timezone: 'Europe/Paris', created_at: '2026-11-01T10:00:00Z', created_by: 'u1' }], next_offset: null }),
      'POST /deployments': (opts) => ok(deployment({ name: (opts.body as { name: string }).name }), 201),
      'POST /windows-update-deployments': () => ok(deployment({ kind: 'windows_updates', package: null }), 201),
    })
  }
  const provide = (client: unknown) => ({ global: { provide: { [RMM_CLIENT_KEY as symbol]: client } } })

  it('sélection venue de la liste des appareils : machines reprises, paquet, simultanéité, tentatives envoyés', async () => {
    const fake = newApi()
    h.client = fake.client
    const w = await mount(NewDeploymentPage, { route: `/deployments/new?machines=${M1.id},${M2.id}`, ...provide(fake.client) })
    await waitFor(() => w.findAll('[data-test="selected-machines"] [data-machine]').length === 2)
    expect(w.get('[data-test="selected-machines"]').text()).toContain(M1.hostname)
    expect(w.get('[data-test="selected-machines"]').text()).toContain(M2.hostname)
    await waitFor(() => w.findAll('[data-test="package"] option').length === 2)
    await w.get('[data-test="package"]').setValue(PKG)
    await waitFor(() => (w.get('[data-test="version"]').element as HTMLSelectElement).value === VERSION)
    await waitFor(() => (w.get('[data-test="name"]').element as HTMLInputElement).value === '7-Zip 24.08')
    await w.get('[data-test="window"]').setValue('w1')
    expect(w.text()).toContain('Europe/Paris')
    await w.get('[data-test="concurrency"]').setValue('5')
    await w.get('[data-test="attempts"]').setValue('2')
    await w.get('form').trigger('submit')
    await waitFor(() => fake.callsTo('POST', '/deployments').length === 1)
    expect(fake.callsTo('POST', '/deployments')[0]?.options.body).toEqual({
      name: '7-Zip 24.08',
      machine_ids: [M1.id, M2.id],
      group_id: null,
      maintenance_window_id: 'w1',
      max_concurrency: 5,
      max_attempts: 2,
      start_at: null,
      package_version_id: VERSION,
    })
    const router = useRouter()
    await waitFor(() => router.currentRoute.value.path === `/deployments/${DEP}`)
  })

  it('version présélectionnée (?version=) et correctifs (?kind=updates) vers leur point d’entrée', async () => {
    const fake = newApi()
    h.client = fake.client
    const w = await mount(NewDeploymentPage, { route: `/deployments/new?version=${VERSION}`, ...provide(fake.client) })
    await waitFor(() => (w.get('[data-test="version"]').element as HTMLSelectElement).value === VERSION)
    expect((w.get('[data-test="package"]').element as HTMLSelectElement).value).toBe(PKG)

    const w2 = await mount(NewDeploymentPage, { route: `/deployments/new?machines=${M1.id}&kind=updates`, ...provide(fake.client) })
    await waitFor(() => w2.find('[data-test="updates-note"]').exists())
    expect(w2.get('[data-test="updates-note"]').text()).toContain('Un appareil dont les correctifs n’ont jamais été relevés finira en échec')
    await waitFor(() => w2.findAll('[data-test="selected-machines"] [data-machine]').length === 1)
    await w2.get('form').trigger('submit')
    await waitFor(() => fake.callsTo('POST', '/windows-update-deployments').length === 1)
    expect(fake.callsTo('POST', '/windows-update-deployments')[0]?.options.body).toMatchObject({ name: 'Correctifs Windows', machine_ids: [M1.id], update_ids: [] })
    expect(fake.callsTo('POST', '/deployments')).toHaveLength(0)
  })

  it('cible manquante : rien n’est envoyé ; sans capacité : écran refusé', async () => {
    const fake = newApi()
    h.client = fake.client
    const w = await mount(NewDeploymentPage, { route: `/deployments/new?version=${VERSION}`, ...provide(fake.client) })
    await waitFor(() => (w.get('[data-test="version"]').element as HTMLSelectElement).value === VERSION)
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('Choisissez au moins un appareil, ou un groupe.'))
    expect(fake.callsTo('POST', '/deployments')).toHaveLength(0)

    h.capabilities.value = ['view_machines']
    const w2 = await mount(NewDeploymentPage, { route: '/deployments/new', ...provide(fake.client) })
    expect(w2.find('[data-test="forbidden"]').exists()).toBe(true)
  })
})

describe('Nouveau déploiement : cohérence du système (lot 9)', () => {
  const DEBIAN = machine(8, { hostname: 'SRV-DEBIAN', os_family: 'linux', os_name: 'Debian GNU/Linux', os_version: '12 (bookworm)' })
  const ROCKY = machine(10, { hostname: 'SRV-ROCKY', os_family: 'linux', os_name: 'Rocky Linux', os_version: '9.6' })
  const DEB = '5a5a5a5a-0000-4000-8000-0000000000d1'
  const all = [M1, DEBIAN, ROCKY]

  function linuxApi(post: () => ReturnType<typeof ok> = () => ok(deployment({ package: { kind: 'deb', name: 'Agent', version: '2.1-1', sha256: SHA } }), 201)) {
    return createFakeClient({
      'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
      'GET /machines': (opts) => {
        const os = (opts.params as { query?: { os?: string } } | undefined)?.query?.os
        const items = all.filter((m) => !os || m.os_family === os)
        return ok({ items, total: items.length, next_offset: null })
      },
      'GET /machines/{id}': (opts) => {
        const m = all.find((x) => x.id === (opts.params as { path: { id: string } }).path.id)
        return m ? ok(m) : fail(404, 'not_found')
      },
      'GET /packages': () => ok({ items: [{ id: PKG, name: 'Agent', description: '', created_at: '2026-11-20T10:00:00Z', created_by: 'u1', retired_at: null }], next_offset: null }),
      'GET /packages/{id}': () => ok({ package: { id: PKG, name: 'Agent' }, versions: [{ id: DEB, package_id: PKG, kind: 'deb', version: '2.1-1', ready: true, sha256: SHA, created_at: '2026-11-20T10:00:00Z', retired_at: null, install_args: [], success_exit_codes: [0], timeout_secs: 3600 }] }),
      'GET /package-versions/{id}': () => ok({ id: DEB, package_id: PKG, kind: 'deb', version: '2.1-1', ready: true }),
      'GET /maintenance-windows': () => ok({ items: [], next_offset: null }),
      'POST /deployments': post,
    })
  }
  const provide = (client: unknown) => ({ global: { provide: { [RMM_CLIENT_KEY as symbol]: client } } })

  it('un .deb : seules les machines Linux sont proposées, la Rocky Linux est grisée, la Debian part', async () => {
    const fake = linuxApi()
    h.client = fake.client
    const w = await mount(NewDeploymentPage, { route: `/deployments/new?version=${DEB}`, ...provide(fake.client) })
    await waitFor(() => (w.get('[data-test="version"]').element as HTMLSelectElement).value === DEB)
    await waitFor(() => fake.callsTo('GET', '/machines').some((c) => c.options.params?.query?.os === 'linux'))
    await waitFor(() => w.find(`[data-machine-row="${ROCKY.id}"]`).exists() && !w.find(`[data-machine-row="${M1.id}"]`).exists())
    expect(w.get('[data-test="requirement"]').text()).toContain('famille Debian')
    const rocky = w.get(`[data-machine-row="${ROCKY.id}"]`)
    expect(rocky.attributes('data-incompatible')).toBe('true')
    expect(rocky.text()).toContain('Incompatible')
    expect((rocky.get('input').element as HTMLInputElement).disabled).toBe(true)
    await w.get(`[data-machine-row="${DEBIAN.id}"] input`).setValue(true)
    await waitFor(() => w.findAll('[data-test="selected-machines"] [data-machine]').length === 1)
    await w.get('form').trigger('submit')
    await waitFor(() => fake.callsTo('POST', '/deployments').length === 1)
    expect(fake.callsTo('POST', '/deployments')[0]?.options.body).toMatchObject({ machine_ids: [DEBIAN.id], package_version_id: DEB })
  })

  it('une sélection venue des appareils avec une machine Windows : envoi bloqué jusqu’à son retrait', async () => {
    const fake = linuxApi()
    h.client = fake.client
    const w = await mount(NewDeploymentPage, { route: `/deployments/new?machines=${M1.id},${DEBIAN.id}&version=${DEB}`, ...provide(fake.client) })
    await waitFor(() => w.find('[data-test="incompatible"]').exists())
    expect(w.get('[data-test="incompatible"]').text()).toContain(M1.hostname)
    expect(w.get('[data-test="incompatible"]').text()).not.toContain(DEBIAN.hostname)
    await w.get('form').trigger('submit')
    await new Promise((r) => setTimeout(r, 50))
    expect(fake.callsTo('POST', '/deployments')).toHaveLength(0)
    await w.get('[data-test="remove-incompatible"]').trigger('click')
    await waitFor(() => !w.find('[data-test="incompatible"]').exists())
    await w.get('form').trigger('submit')
    await waitFor(() => fake.callsTo('POST', '/deployments').length === 1)
    expect(fake.callsTo('POST', '/deployments')[0]?.options.body).toMatchObject({ machine_ids: [DEBIAN.id] })
  })

  it('un groupe : les machines incompatibles seront « non applicables » ; refus du serveur traduit', async () => {
    const fake = linuxApi(() => fail(400, 'incompatible_targets'))
    h.client = fake.client
    const w = await mount(NewDeploymentPage, { route: `/deployments/new?version=${DEB}`, ...provide(fake.client) })
    await waitFor(() => (w.get('[data-test="version"]').element as HTMLSelectElement).value === DEB)
    const group = w.findAll('button').find((b) => b.text() === 'Groupe')
    if (!group) throw new Error('segment « Groupe » introuvable')
    await group.trigger('click')
    await waitFor(() => w.find('[data-test="group-note"]').exists())
    expect(w.get('[data-test="group-note"]').text()).toContain('Non applicable')
    await w.get('[data-test="group"]').setValue(GROUPS[1]?.id)
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('Le serveur a refusé des appareils dont le système ne convient pas'))
  })

  it('plafond des déploiements atteint : la raison et quoi faire sont affichés (#320)', async () => {
    const fake = linuxApi(() => fail(409, 'deployment_limit'))
    h.client = fake.client
    const w = await mount(NewDeploymentPage, { route: `/deployments/new?machines=${DEBIAN.id}&version=${DEB}`, ...provide(fake.client) })
    await waitFor(() => w.findAll('[data-test="selected-machines"] [data-machine]').length === 1)
    await w.get('form').trigger('submit')
    await waitFor(() => w.text().includes('Attendez qu’un déploiement se termine, ou annulez-en un'))
  })
})

describe('Suivi d’un déploiement', () => {
  it('une machine « non applicable » est affichée comme telle, ni en échec ni relançable', async () => {
    const dep = deployment({ status: 'completed', counts: counts({ succeeded: 1, succeeded_reboot_required: 0, failed: 0, offline: 0, not_applicable: 1, total: 2 }) })
    h.client = createFakeClient({
      'GET /deployments/{id}': () => ok(dep),
      'GET /deployments/{id}/targets': () => ok({ items: [target(M1, 'succeeded', { exit_code: 0 }), target(M2, 'not_applicable', { dispatched_at: null, started_at: null, failure_reason: 'paquet Windows : la machine n’est pas sous Windows' })], next_offset: null }),
      'GET /deployments/{id}/events': () => ok({ items: [], next_offset: null }),
    }).client
    const w = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w.findAll('[data-target]').length === 2)
    expect(w.get(`[data-target="${M2.id}"]`).text()).toContain('Non applicable')
    expect(w.get('[data-count="not_applicable"]').text()).toBe('1')
    expect(w.find('[data-test="retry"]').exists()).toBe(false)
  })

  it('par machine : état, code de retour, date, et fin du journal de l’installeur', async () => {
    h.client = detailApi().client
    const w = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w.findAll('[data-target]').length === 4)
    const failed = w.get(`[data-target="${M3.id}"]`)
    expect(failed.text()).toContain(M3.hostname)
    expect(failed.text()).toContain('Échec')
    expect(failed.get('[data-test="exit-code"]').text()).toBe('1603')
    expect(failed.get('[data-test="target-date"]').text()).not.toBe('—')
    expect(w.get(`[data-target="${M2.id}"]`).text()).toContain('Réussi, redémarrage requis')
    expect(w.get(`[data-target="${M4.id}"]`).text()).toContain('Hors ligne')
    await failed.trigger('click')
    await waitFor(() => w.find('[data-test="target-log"]').exists())
    expect(w.get('[data-test="target-log"]').text()).toContain('Erreur 1603')
    expect(w.get('[data-test="journal"]').text()).toContain(M3.hostname)
    expect(w.text()).toContain(SHA)

    // Journal traduit par code ; code inconnu lisible, texte du serveur gardé.
    const entry = (kind: string) => [w.get(`[data-event="${kind}"] [data-test="event-label"]`).text(), w.get(`[data-event="${kind}"] [data-test="event-text"]`).text()]
    expect(entry('created')).toEqual(['Créé', '4 appareils visés'])
    expect(entry('failed')).toEqual(['Échec', 'Installation en échec (code 1603) : aucun résultat de l’agent dans le délai'])
    expect(entry('paused')).toEqual(['Événement « paused »', 'suspendu par un administrateur'])
    expect(w.get('[data-test="journal"]').text()).not.toContain('deployments.')
  })

  it('relance : le texte dit que seules les machines en échec ou hors ligne repartent, puis l’appel part', async () => {
    const fake = detailApi()
    h.client = fake.client
    const w = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w.find('[data-test="retry-explain"]').exists())
    expect(w.get('[data-test="retry-explain"]').text()).toBe('Seuls les 2 appareils en échec ou hors ligne repartent. Les appareils déjà traités (2) ne sont pas réinstallés.')
    await w.get('[data-test="retry"]').trigger('click')
    await waitFor(() => document.body.querySelectorAll('[role="dialog"]').length > 0)
    const dialog = openDialog()
    expect(dialog.textContent).toContain('Seuls les 2 appareils en échec ou hors ligne repartent.')
    buttonIn(dialog, 'Relancer 2 appareils').click()
    await waitFor(() => fake.callsTo('POST', '/deployments/{id}/retry').length === 1)
    expect(fake.callsTo('POST', '/deployments/{id}/retry')[0]?.options.params?.path).toEqual({ id: DEP })
  })

  it('rien à relancer quand toutes les machines ont réussi ; annulation d’un déploiement en cours', async () => {
    h.client = detailApi(deployment({ counts: counts({ failed: 0, offline: 0, succeeded: 3 }) })).client
    const w = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w.findAll('[data-target]').length === 4)
    expect(w.find('[data-test="retry-bar"]').exists()).toBe(false)
    expect(w.find('[data-test="cancel"]').exists()).toBe(false)

    const fake = detailApi(deployment({ status: 'running', counts: counts({ failed: 0, offline: 0, running: 2 }) }))
    h.client = fake.client
    const w2 = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w2.find('[data-test="cancel"]').exists())
    await w2.get('[data-test="cancel"]').trigger('click')
    await waitFor(() => document.body.querySelectorAll('[role="dialog"]').length > 0)
    const dialog = openDialog()
    expect(dialog.textContent).toContain('une installation déjà lancée se termine')
    buttonIn(dialog, 'Annuler le déploiement').click()
    await waitFor(() => fake.callsTo('POST', '/deployments/{id}/cancel').length === 1)
  })

  it('annulé pendant l’installation : chaque appareil en cours dit ce que devient son arrêt, même absent des 200 premiers événements (#339)', async () => {
    const running = (m: typeof M1, stop: string | null) => target(m, 'running', { stage: 'installing', stop })
    h.client = createFakeClient({
      'GET /deployments/{id}': () => ok(deployment({ status: 'cancelled', counts: counts({ failed: 0, offline: 0, running: 4, succeeded: 0, succeeded_reboot_required: 0, total: 4 }) })),
      'GET /deployments/{id}/targets': () => ok({ items: [running(M1, 'stop_requested'), running(M2, 'stop_unsupported'), running(M3, 'stop_too_late'), running(M4, null)], next_offset: null }),
      'GET /deployments/{id}/events': () => ok({ items: EVENTS, next_offset: 200 }),
    }).client
    const w = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w.findAll('[data-target]').length === 4)
    const text = (m: typeof M1) => w.get(`[data-target="${m.id}"]`).text()
    expect(text(M1)).toContain('Arrêt demandé')
    expect(text(M2)).toContain('Arrêt impossible')
    expect(text(M3)).toContain('Trop tard pour arrêter')
    expect(text(M4)).toContain('Installation')
  })

  it('une machine retirée du parc garde sa ligne et son nom, marquée « Supprimé » ; motif et journal traduits', async () => {
    const dep = deployment({ status: 'completed', counts: counts({ succeeded: 1, succeeded_reboot_required: 0, failed: 0, offline: 0, cancelled: 1, total: 2 }) })
    h.client = createFakeClient({
      'GET /deployments/{id}': () => ok(dep),
      'GET /deployments/{id}/targets': () =>
        ok({
          items: [
            target(M1, 'succeeded', { exit_code: 0, machine_deleted: false }),
            target(M2, 'cancelled', { machine_deleted: true, failure_reason: 'machine retirée du parc', finished_at: '2026-11-27T08:10:00Z' }),
          ],
          next_offset: null,
        }),
      'GET /deployments/{id}/events': () => ok({ items: [{ id: 9, kind: 'cancelled', machine_id: M2.id, message: 'machine retirée du parc', occurred_at: '2026-11-27T08:10:00Z' }], next_offset: null }),
    }).client
    const w = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w.findAll('[data-target]').length === 2)
    const gone = w.get(`[data-target="${M2.id}"]`)
    expect(gone.text()).toContain(M2.hostname)
    expect(gone.get('[data-test="machine-deleted"]').text()).toBe('Supprimé')
    expect(w.get(`[data-target="${M1.id}"]`).find('[data-test="machine-deleted"]').exists()).toBe(false)
    await gone.trigger('click')
    await waitFor(() => w.find('[data-test="target-log"]').exists())
    expect(w.get('[data-test="target-log"]').text()).toContain('appareil retiré du parc')
    expect(w.get('[data-event="cancelled"] [data-test="event-text"]').text()).toBe('Appareil retiré du parc : son installation est annulée')
    expect(w.get('[data-test="journal"]').text()).toContain(M2.hostname)
  })

  it('fonctionnalité « Paquets » coupée : « Annuler » reste (rôle seul), la relance non (#311)', async () => {
    h.capabilities.value = ['view_machines', 'install_patches']
    h.stopCapabilities.value = ['view_machines', 'manage_packages', 'install_patches']
    const fake = detailApi(deployment({ status: 'running' }))
    h.client = fake.client
    const w = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w.findAll('[data-target]').length === 4)
    expect(w.find('[data-test="retry"]').exists()).toBe(false)
    await w.get('[data-test="cancel"]').trigger('click')
    await waitFor(() => document.body.querySelectorAll('[role="dialog"]').length > 0)
    buttonIn(openDialog(), 'Annuler le déploiement').click()
    await waitFor(() => fake.callsTo('POST', '/deployments/{id}/cancel').length === 1)
  })

  it('sans la capacité du type de déploiement : ni relance ni annulation', async () => {
    h.capabilities.value = ['view_machines', 'install_patches']
    h.client = detailApi(deployment({ status: 'running' })).client
    const w = await mount(DeploymentPage, { route: `/deployments/${DEP}` })
    await waitFor(() => w.findAll('[data-target]').length === 4)
    expect(w.find('[data-test="retry"]').exists()).toBe(false)
    expect(w.find('[data-test="cancel"]').exists()).toBe(false)
  })
})

describe('Correctifs Windows d’un appareil', () => {
  const M = machine(2)
  const context = (m: Record<string, unknown> = M) => ({ global: { provide: { [DEVICE_CONTEXT as symbol]: { machine: ref(m), reload: async () => {} } } } })
  const UPDATES = [
    { update_id: 'u-1', revision: 1, title: '2026-11 Mise à jour cumulative pour Windows 11', kb_article_ids: ['5048667'], classification: 'Security Updates', severity: 'Critical', size_bytes: 512 * 1024 ** 2, reboot_required: true, is_downloaded: false },
    { update_id: 'u-2', revision: 3, title: 'Microsoft Defender Antivirus', kb_article_ids: ['2267602'], classification: 'Definition Updates', severity: null, size_bytes: null, reboot_required: false, is_downloaded: true },
  ]

  it('rafraîchissement long : indicateur visible tant que l’agent cherche, puis liste et installation déclenchée', async () => {
    const refresh = deferred<ReturnType<typeof ok>>()
    const fake = createFakeClient({
      'GET /machines/{id}/windows-updates': () => ok({ machine_id: M.id, collected_at: null, updates: [] }),
      'POST /machines/{id}/windows-updates/refresh': () => refresh.promise,
      'POST /windows-update-deployments': () => ok(deployment({ kind: 'windows_updates', package: null }), 201),
    })
    h.client = fake.client
    const w = await mount(UpdatesTab, { route: `/devices/${M.id}/updates`, ...context() })
    await waitFor(() => w.get('[data-test="collected"]').text().includes('Jamais interrogée'))
    await w.get('[data-test="refresh"]').trigger('click')
    await waitFor(() => w.find('[data-test="refreshing"]').exists())
    expect(w.get('[data-test="refreshing"]').text()).toContain('plusieurs minutes')
    expect(w.get('[data-test="refresh"]').attributes('disabled')).toBeDefined()
    expect(w.get('[data-test="elapsed"]').text()).toMatch(/^0:0\d$/)

    refresh.resolve(ok({ machine_id: M.id, collected_at: '2026-11-27T10:00:00Z', updates: UPDATES }))
    await waitFor(() => w.findAll('[data-update]').length === 2)
    expect(w.get('[data-test="pending-updates-status"]').text()).toContain('2 correctifs en attente')
    expect(w.find('[data-test="refreshing"]').exists()).toBe(false)
    expect(w.get('[data-update="u-1"]').text()).toContain('KB5048667')

    expect(w.get('[data-test="install"]').attributes('disabled')).toBeDefined()
    await w.get('[data-update="u-1"] [role="checkbox"]').trigger('click')
    expect(w.get('[data-test="install"]').text()).toContain('Installer (1)')
    await w.get('[data-test="install"]').trigger('click')
    await waitFor(() => !!document.body.querySelector('[data-test="reboot-note"]'))
    buttonIn(dialogOf('[data-test="reboot-note"]'), 'Installer').click()
    await waitFor(() => fake.callsTo('POST', '/windows-update-deployments').length === 1)
    expect(fake.callsTo('POST', '/windows-update-deployments')[0]?.options.body).toMatchObject({ machine_ids: [M.id], update_ids: ['u-1'] })
    const router = useRouter()
    await waitFor(() => router.currentRoute.value.path === `/deployments/${DEP}`)
  })

  it('dernier échec du relevé : date et motif visibles, rien sans échec (#346)', async () => {
    const show = async (extra: Record<string, unknown>) => {
      h.client = createFakeClient({ 'GET /machines/{id}/windows-updates': () => ok({ machine_id: M.id, collected_at: '2026-11-27T10:00:00Z', updates: UPDATES, ...extra }) }).client
      const w = await mount(UpdatesTab, { route: `/devices/${M.id}/updates`, ...context() })
      await waitFor(() => w.findAll('[data-update]').length === 2)
      return w
    }
    for (const [code, reason] of [['0x8024402C', 'code Windows 0x8024402C'], ['timeout', 'pas de réponse'], ['agent', 'pas pu interroger']] as const) {
      const w = await show({ last_failure_at: '2026-11-28T10:00:00Z', last_failure_code: code })
      expect(w.get('[data-test="last-failure"]').text()).toContain(reason)
      expect(w.get('[data-test="collected"]').text()).toContain('Relevé du')
    }
    // Premier essai en échec : interrogée, mais aucun relevé abouti.
    const first = (await show({ collected_at: null, last_failure_at: '2026-11-28T10:00:00Z', last_failure_code: 'timeout' })).get('[data-test="collected"]').text()
    expect(first).toContain('Aucun relevé abouti')
    expect(first).not.toContain('Jamais interrogée')
    expect((await show({ last_failure_at: null, last_failure_code: null })).find('[data-test="last-failure"]').exists()).toBe(false)
  })

  it('classification et gravité traduites en pastilles ; bouton grisé expliqué, « Tout cocher : sécurité » (#202)', async () => {
    const list = [
      ...UPDATES,
      { update_id: 'u-3', revision: 1, title: 'Mise à jour de sécurité Office', kb_article_ids: ['5002623'], classification: 'Mises à jour de sécurité', severity: 'Important', size_bytes: null, reboot_required: false, is_downloaded: false },
      { update_id: 'u-4', revision: 1, title: 'Outil inconnu', kb_article_ids: [], classification: 'Something New', severity: 'Unspecified', size_bytes: null, reboot_required: false, is_downloaded: false },
    ]
    h.client = createFakeClient({ 'GET /machines/{id}/windows-updates': () => ok({ machine_id: M.id, collected_at: '2026-11-27T10:00:00Z', updates: list }) }).client
    const w = await mount(UpdatesTab, { route: `/devices/${M.id}/updates`, ...context() })
    await waitFor(() => w.findAll('[data-update]').length === 4)
    // Plus de valeur Windows brute en anglais.
    expect(w.get('[data-update="u-1"] [data-test="classification"]').text()).toBe('Mises à jour de sécurité')
    expect(w.get('[data-update="u-1"] [data-test="severity"]').text()).toBe('Critique')
    expect(w.get('[data-update="u-1"] [data-test="severity"]').classes()).toContain('bg-(--err-soft)')
    expect(w.get('[data-update="u-2"] [data-test="classification"]').text()).toBe('Définitions')
    expect(w.find('[data-update="u-2"] [data-test="severity"]').exists()).toBe(false)
    expect(w.get('[data-update="u-3"] [data-test="classification"]').text()).toBe('Mises à jour de sécurité')
    expect(w.get('[data-update="u-3"] [data-test="severity"]').text()).toBe('Important')
    expect(w.get('[data-update="u-3"] [data-test="severity"]').classes()).toContain('bg-(--warn-soft)')
    // Valeur inconnue : affichée telle quelle ; « Unspecified » n'est pas une gravité.
    expect(w.get('[data-update="u-4"] [data-test="classification"]').text()).toBe('Something New')
    expect(w.find('[data-update="u-4"] [data-test="severity"]').exists()).toBe(false)
    for (const raw of ['Security Updates', 'Definition Updates', 'Critical']) expect(w.text()).not.toContain(raw)

    // Rien de coché : le bouton grisé dit pourquoi, le raccourci coche les correctifs de sécurité.
    const install = w.get('[data-test="install"]')
    expect(install.attributes('disabled')).toBeDefined()
    expect(install.attributes('title')).toBe('Cochez des correctifs à installer.')
    expect(install.attributes('aria-describedby')).toBe('updates-install-hint')
    expect(w.get('[data-test="install-hint"]').text()).toContain('Cochez des correctifs à installer.')
    const security = w.get('[data-test="select-security"]')
    expect(security.text()).toBe('Tout cocher : sécurité (2)')
    await security.trigger('click')
    await waitFor(() => !w.find('[data-test="install-hint"]').exists())
    expect(w.get('[data-test="install"]').attributes('disabled')).toBeUndefined()
    expect(w.get('[data-test="install"]').text()).toContain('Installer (2)')
    expect(w.get('[data-update="u-1"] [role="checkbox"]').attributes('aria-checked')).toBe('true')
    expect(w.get('[data-update="u-3"] [role="checkbox"]').attributes('aria-checked')).toBe('true')
    expect(w.get('[data-update="u-2"] [role="checkbox"]').attributes('aria-checked')).toBe('false')
  })

  it('machine hors ligne : refus 409 traduit', async () => {
    h.client = createFakeClient({
      'GET /machines/{id}/windows-updates': () => ok({ machine_id: M.id, collected_at: null, updates: [] }),
      'POST /machines/{id}/windows-updates/refresh': () => fail(409, 'machine_offline'),
    }).client
    const w = await mount(UpdatesTab, { route: `/devices/${M.id}/updates`, ...context() })
    await waitFor(() => w.find('[data-test="refresh"]').exists())
    await w.get('[data-test="refresh"]').trigger('click')
    await waitFor(() => w.find('[role="alert"]').exists())
    expect(w.get('[role="alert"]').text()).toContain('hors ligne')
  })

  it('recherche en échec : le code Windows est affiché, pas le texte de l’agent (#337)', async () => {
    h.client = createFakeClient({
      'GET /machines/{id}/windows-updates': () => ok({ machine_id: M.id, collected_at: null, updates: [] }),
      'POST /machines/{id}/windows-updates/refresh': () => fail(502, 'agent_error', 'l’agent a refusé la demande : échec de IUpdateSearcher::Search : code 0x80240438 (essai)'),
    }).client
    const w = await mount(UpdatesTab, { route: `/devices/${M.id}/updates`, ...context() })
    await waitFor(() => w.find('[data-test="refresh"]').exists())
    await w.get('[data-test="refresh"]').trigger('click')
    await waitFor(() => w.find('[role="alert"]').exists())
    expect(w.get('[role="alert"]').text()).toContain('L’agent n’a pas pu interroger Windows Update sur cet appareil (code Windows 0x80240438).')
  })

  it('recherche plus longue que la requête : la console n’affirme pas qu’elle continue (#337)', async () => {
    h.client = createFakeClient({
      'GET /machines/{id}/windows-updates': () => ok({ machine_id: M.id, collected_at: null, updates: [] }),
      'POST /machines/{id}/windows-updates/refresh': () => fail(504, 'agent_timeout'),
    }).client
    const w = await mount(UpdatesTab, { route: `/devices/${M.id}/updates`, ...context() })
    await waitFor(() => w.find('[data-test="refresh"]').exists())
    await w.get('[data-test="refresh"]').trigger('click')
    await waitFor(() => w.find('[role="alert"]').exists())
    expect(w.get('[role="alert"]').text()).toContain('L’appareil n’a pas répondu dans le délai. Si la recherche est en cours, elle peut encore aboutir')
  })

  it('sans install_patches : liste visible, ni rafraîchissement, ni sélection, ni installation', async () => {
    h.capabilities.value = ['view_machines']
    h.client = createFakeClient({ 'GET /machines/{id}/windows-updates': () => ok({ machine_id: M.id, collected_at: '2026-11-27T10:00:00Z', updates: UPDATES }) }).client
    const w = await mount(UpdatesTab, { route: `/devices/${M.id}/updates`, ...context() })
    await waitFor(() => w.findAll('[data-update]').length === 2)
    for (const sel of ['refresh', 'install', 'plan-updates']) expect(w.find(`[data-test="${sel}"]`).exists()).toBe(false)
    expect(w.find('[role="checkbox"]').exists()).toBe(false)
  })

  it('onglet « Correctifs » réservé aux machines Windows', async () => {
    const fake = createFakeClient({ 'GET /groups': () => ok({ items: GROUPS, next_offset: null }), 'GET /machines/{id}': () => ok(M) })
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    expect(w.get('[data-test="tab-updates"]').attributes('href')).toBe(`/devices/${M.id}/updates`)

    fake.routes['GET /machines/{id}'] = () => ok({ ...M, os_family: 'linux' })
    const w2 = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w2.find('[data-test="hostname"]').exists())
    expect(w2.find('[data-test="tab-updates"]').exists()).toBe(false)
  })
})

describe('Liste des appareils : actions groupées du lot 5', () => {
  function devicesApi() {
    return createFakeClient({
      'GET /groups': () => ok({ items: GROUPS, next_offset: null }),
      'GET /machines': () => ok({ items: [M1, M2], total: 2, next_offset: null }),
    })
  }

  it('« Déployer un paquet » et « Installer les correctifs » emportent la sélection', async () => {
    h.client = devicesApi().client
    const w = await mount(DevicesPage, { route: `/devices?selected=${M1.id},${M2.id}` })
    await waitFor(() => w.find('[data-test="selection-bar"]').exists())
    const deploy = new URL(w.get('[data-test="bulk-deploy"]').attributes('href') ?? '', 'https://console.test')
    expect(deploy.pathname).toBe('/deployments/new')
    expect(deploy.searchParams.get('machines')).toBe(`${M1.id},${M2.id}`)
    expect(deploy.searchParams.get('kind')).toBeNull()
    const updates = new URL(w.get('[data-test="bulk-updates"]').attributes('href') ?? '', 'https://console.test')
    expect(updates.pathname).toBe('/deployments/new')
    expect(updates.searchParams.get('machines')).toBe(`${M1.id},${M2.id}`)
    expect(updates.searchParams.get('kind')).toBe('updates')
  })

  it('masquées sans manage_packages ni install_patches', async () => {
    h.capabilities.value = ['view_machines']
    h.client = devicesApi().client
    const w = await mount(DevicesPage, { route: `/devices?selected=${M1.id}` })
    await waitFor(() => w.find('[data-test="selection-bar"]').exists())
    expect(w.find('[data-test="bulk-deploy"]').exists()).toBe(false)
    expect(w.find('[data-test="bulk-updates"]').exists()).toBe(false)
  })
})

describe('Suivi d’une campagne de mise à jour de l’agent', () => {
  it('une machine retirée du parc garde sa ligne, marquée « Supprimé », sans lien vers son détail', async () => {
    const CAMPAIGN = '7c7c7c7c-0000-4000-8000-000000000001'
    const campaignTarget = (m: ReturnType<typeof machine>, status: string, extra: Record<string, unknown> = {}) => ({
      machine_id: m.id,
      hostname: m.hostname,
      machine_deleted: false,
      os_family: 'windows',
      arch: 'x86_64',
      from_version: '0.1.0',
      current_version: '0.1.0',
      release_id: null,
      status,
      reason: null,
      dispatched_at: null,
      updated_at: null,
      finished_at: null,
      ...extra,
    })
    h.capabilities.value = ['view_machines', 'manage_machines']
    h.client = createFakeClient({
      'GET /agent-update-campaigns/{id}': () =>
        ok({
          campaign: {
            id: CAMPAIGN,
            name: 'Agent 0.2.0',
            version: '0.2.0',
            status: 'completed',
            stop_reason: null,
            batch_size: 10,
            failure_threshold_percent: 20,
            rollback_after_secs: 300,
            target_group_id: null,
            created_by: 'u1',
            created_at: '2026-11-27T08:00:00Z',
            finished_at: '2026-11-27T09:00:00Z',
            deadline_at: '2026-11-28T08:00:00Z',
            counts: { total: 2, pending: 0, in_flight: 0, succeeded: 1, rejected: 0, rolled_back: 0, unsupported: 0, failed: 0, skipped: 0, cancelled: 1 },
          },
          targets: [
            campaignTarget(M1, 'succeeded', { current_version: '0.2.0' }),
            campaignTarget(M2, 'cancelled', { machine_deleted: true, reason: 'machine retirée du parc', finished_at: '2026-11-27T08:30:00Z' }),
            // Téléphone Android : APK téléchargé, installation à confirmer par l'utilisateur.
            campaignTarget(M3, 'awaiting_user', { os_family: 'android' }),
          ],
        }),
    }).client
    const w = await mount(CampaignPage, { route: `/agent-updates/${CAMPAIGN}` })
    await waitFor(() => w.findAll('[data-target]').length === 3)
    const phone = w.get(`[data-target="${M3.id}"]`)
    expect(phone.get('[data-test="target-awaiting-user"]').text()).toContain('confirmer l’installation sur le téléphone')
    expect(phone.get('[data-status="awaiting_user"]').attributes('title')).toContain('confirmer l’installation')
    expect(w.get(`[data-target="${M1.id}"]`).find('[data-test="target-awaiting-user"]').exists()).toBe(false)
    const gone = w.get(`[data-target="${M2.id}"]`)
    expect(gone.text()).toContain(M2.hostname)
    expect(gone.get('[data-test="machine-deleted"]').text()).toBe('Supprimé')
    expect(gone.find(`a[href="/devices/${M2.id}"]`).exists()).toBe(false)
    expect(gone.get('[data-test="target-reason"]').text()).toBe('appareil retiré du parc')
    const kept = w.get(`[data-target="${M1.id}"]`)
    expect(kept.find(`a[href="/devices/${M1.id}"]`).exists()).toBe(true)
    expect(kept.find('[data-test="machine-deleted"]').exists()).toBe(false)
  })
})
