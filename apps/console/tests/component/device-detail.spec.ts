// Détail d'un appareil : en-tête, onglets des autres lots désactivés, onglets masqués sans leur capacité,
// inventaire (onglet Général), logiciels avec recherche, terminal, journaux, scripts, appareil introuvable.
import { mockNuxtImport } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { ref } from 'vue'

import { useBreadcrumbs, useRouter } from '#imports'
import { DEVICE_CONTEXT } from '~/composables/useDeviceContext'
import DevicePage from '~/pages/devices/[id].vue'
import DesktopTab from '~/pages/devices/[id]/desktop.vue'
import GeneralTab from '~/pages/devices/[id]/index.vue'
import EventsTab from '~/pages/devices/[id]/events.vue'
import FilesTab from '~/pages/devices/[id]/files.vue'
import ScriptsTab from '~/pages/devices/[id]/scripts.vue'
import SoftwareTab from '~/pages/devices/[id]/software.vue'
import TerminalTab from '~/pages/devices/[id]/terminal.vue'

import { createFakeClient, fail, GROUPS, machine, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001') }
})

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))
// xterm.js n'a pas de rendu dans happy-dom : doublure minimale (le terminal lui-même est couvert par
// tests/unit/terminal-view.spec.ts).
vi.mock('@xterm/xterm', () => ({
  Terminal: class {
    options: Record<string, unknown> = {}
    cols = 80
    rows = 24
    loadAddon() {}
    open() {}
    onData() {}
    onResize() {}
    focus() {}
    write() {}
    reset() {}
    dispose() {}
  },
}))
vi.mock('@xterm/addon-fit', () => ({ FitAddon: class { fit() {} proposeDimensions() { return { cols: 120, rows: 30 } } } }))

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
    // Sans leur capacité, Bureau, Terminal, Fichiers, Scripts et Événements sont masqués (pas
    // seulement désactivés).
    for (const tab of ['desktop', 'terminal', 'files', 'scripts', 'events']) {
      expect(w.find(`[data-test="tab-${tab}"]`).exists()).toBe(false)
    }
    // « Prendre la main » suit l'onglet Bureau : sans la capacité, désactivé avec la raison.
    const remote = w.get('[data-test="remote-control"]')
    expect(remote.element.tagName).toBe('SPAN')
    expect(remote.attributes('aria-disabled')).toBe('true')
    expect(remote.attributes('title')).toBe('Votre rôle ne permet pas de prendre la main sur cet appareil.')
    expect(remote.text()).toBe('Prendre la main')
    // Motif lisible sans survol, sous le bouton (#125).
    expect(w.get('[data-test="remote-reason"]').text()).toBe('Indisponible : rôle sans prise en main')
    // Raison complète au survol et pour les lecteurs d'écran ; atteignable au clavier.
    expect(remote.attributes('aria-label')).toBe('Prendre la main · Votre rôle ne permet pas de prendre la main sur cet appareil.')
    expect(remote.attributes('tabindex')).toBe('0')
  })

  it('onglets dans l’ordre d’usage, onglet courant marqué, fil d’Ariane jusqu’à l’appareil, sans « Retour » (#202)', async () => {
    h.capabilities.value = ['view_machines', 'remote_control', 'open_terminal', 'run_commands', 'read_event_logs', 'transfer_files']
    h.client = api().client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    const bar = w.get('[data-test="scroll-tabs"]')
    const order = bar.findAll('nav > [data-test^="tab-"]').map((t) => t.attributes('data-test'))
    expect(order).toEqual(['tab-general', 'tab-desktop', 'tab-terminal', 'tab-files', 'tab-scripts', 'tab-software', 'tab-updates', 'tab-events'])
    expect(w.get('[data-test="tab-events"]').text()).toBe('Journaux')
    // Barre défilante avec chevrons (ScrollTabs), onglet courant repéré pour être amené dans la vue.
    expect(w.find('[data-test="scroll-tabs"]').exists()).toBe(true)
    expect(w.get('[data-test="tab-general"]').attributes('aria-current')).toBe('page')
    expect(w.get('[data-test="tab-software"]').attributes('aria-current')).toBeUndefined()
    // Plus de lien « Retour » : le fil d'Ariane ramène à la liste.
    expect(w.text()).not.toContain('Retour')
    expect(useBreadcrumbs().value).toEqual([{ key: 'nav.devices', to: '/devices' }, { text: M.hostname }])
  })

  it('onglets Terminal, Scripts et Événements actifs avec leur capacité ; Événements réservé à Windows', async () => {
    h.capabilities.value = ['view_machines', 'open_terminal', 'run_commands', 'read_event_logs', 'transfer_files']
    h.client = api().client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    expect(w.get('[data-test="tab-files"]').attributes('href')).toBe(`/devices/${M.id}/files`)
    for (const tab of ['terminal', 'files', 'scripts', 'events']) {
      expect(w.get(`[data-test="tab-${tab}"]`).element.tagName).toBe('A')
    }
    expect(w.find('[data-test="tab-desktop"]').exists()).toBe(false)
    expect(w.get('[data-test="tab-terminal"]').attributes('href')).toBe(`/devices/${M.id}/terminal`)
    expect(w.get('[data-test="tab-events"]').attributes('href')).toBe(`/devices/${M.id}/events`)

    const linux = { ...M, os_family: 'linux' }
    const fake = api()
    fake.routes['GET /machines/{id}'] = () => ok(linux)
    h.client = fake.client
    const w2 = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w2.find('[data-test="hostname"]').exists())
    expect(w2.find('[data-test="tab-terminal"]').exists()).toBe(true)
    expect(w2.find('[data-test="tab-events"]').exists()).toBe(false)
  })

  it('onglet Bureau actif avec la capacité « prise en main », sur Windows et Linux', async () => {
    h.capabilities.value = ['view_machines', 'remote_control']
    h.client = api().client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    expect(w.get('[data-test="tab-desktop"]').element.tagName).toBe('A')
    expect(w.get('[data-test="tab-desktop"]').attributes('href')).toBe(`/devices/${M.id}/desktop`)
    expect(w.get('[data-test="tab-desktop"]').text()).toBe('Bureau')
    // « Prendre la main » de l'en-tête : lien vers l'onglet Bureau.
    const remote = w.get('[data-test="remote-control"]')
    expect(remote.element.tagName).toBe('A')
    expect(remote.attributes('href')).toBe(`/devices/${M.id}/desktop`)
    expect(remote.attributes('aria-disabled')).toBeUndefined()
    expect(remote.text()).toBe('Prendre la main')
    expect(w.find('[data-test="remote-reason"]').exists()).toBe(false)

    // Linux (session X11, ou Wayland GNOME / KDE Plasma ; un autre bureau Wayland est refusé par l'agent) : onglet et raccourci.
    const linux = api()
    linux.routes['GET /machines/{id}'] = () => ok({ ...M, os_family: 'linux' })
    h.client = linux.client
    const wl = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => wl.find('[data-test="hostname"]').exists())
    expect(wl.get('[data-test="tab-desktop"]').attributes('href')).toBe(`/devices/${M.id}/desktop`)
    expect(wl.get('[data-test="remote-control"]').element.tagName).toBe('A')

    // macOS (lot 10, phase 2, ADR 0019) : onglet et raccourci.
    const mac = api()
    mac.routes['GET /machines/{id}'] = () => ok({ ...M, os_family: 'macos' })
    h.client = mac.client
    const wm = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => wm.find('[data-test="hostname"]').exists())
    expect(wm.get('[data-test="tab-desktop"]').attributes('href')).toBe(`/devices/${M.id}/desktop`)
    expect(wm.get('[data-test="remote-control"]').element.tagName).toBe('A')

    // Système inconnu : pas d'onglet, raccourci désactivé avec la raison.
    const fake = api()
    fake.routes['GET /machines/{id}'] = () => ok({ ...M, os_family: null })
    h.client = fake.client
    const w2 = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w2.find('[data-test="hostname"]').exists())
    expect(w2.find('[data-test="tab-desktop"]').exists()).toBe(false)
    const remote2 = w2.get('[data-test="remote-control"]')
    expect(remote2.element.tagName).toBe('SPAN')
    expect(remote2.attributes('aria-disabled')).toBe('true')
    expect(remote2.attributes('title')).toBe('Le bureau distant est disponible pour les appareils Windows, Linux (session X11, ou Wayland sous GNOME ou KDE Plasma), macOS et Android.')
  })

  it('téléphone Android : onglet Bureau et raccourci ; ni terminal, ni fichiers, ni scripts, ni événements', async () => {
    h.capabilities.value = ['view_machines', 'remote_control', 'open_terminal', 'run_commands', 'read_event_logs', 'transfer_files']
    const fake = api()
    fake.routes['GET /machines/{id}'] = () => ok({ ...M, os_family: 'android' })
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    expect(w.get('[data-test="tab-desktop"]').attributes('href')).toBe(`/devices/${M.id}/desktop`)
    expect(w.get('[data-test="remote-control"]').element.tagName).toBe('A')
    for (const tab of ['terminal', 'files', 'scripts', 'events', 'updates']) {
      expect(w.find(`[data-test="tab-${tab}"]`).exists()).toBe(false)
    }
  })

  it('agent qui n’annonce pas le bureau distant : « Prendre la main » désactivé, l’onglet l’explique sans ouvrir', async () => {
    h.capabilities.value = ['view_machines', 'remote_control']
    const reason = 'L’agent de cet appareil n’annonce pas le bureau distant : mettez-le à jour vers une version qui le prend en charge.'
    const old = { ...M, os_family: 'linux', agent_version: '0.2.0', capabilities: ['inventory', 'command', 'terminal'] }
    const fake = api()
    fake.routes['GET /machines/{id}'] = () => ok(old)
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    const remote = w.get('[data-test="remote-control"]')
    expect(remote.element.tagName).toBe('SPAN')
    expect(remote.attributes('title')).toBe(reason)
    // Cas de la recette du 8/12 (#125, capture 11) : le motif se lit sous le bouton, et ce n'est pas Linux.
    expect(w.get('[data-test="remote-reason"]').text()).toBe('Indisponible : agent Linux à mettre à jour')

    const tab = await mount(DesktopTab, { route: `/devices/${M.id}/desktop`, global: { provide: { [DEVICE_CONTEXT as symbol]: { machine: ref(old), reload: async () => {} } } } })
    await waitFor(() => tab.find('[data-test="desktop-agent-lacks"]').exists())
    expect(tab.get('[data-test="desktop-agent-lacks"]').text()).toBe(reason)
    expect(tab.find('[data-test="open-desktop"]').exists()).toBe(false)

    // Bureau annoncé, ou fonctions inconnues (`null`) : proposé.
    for (const capabilities of [['inventory', 'desktop'], null]) {
      fake.routes['GET /machines/{id}'] = () => ok({ ...old, capabilities })
      const w2 = await mount(DevicePage, { route: `/devices/${M.id}` })
      await waitFor(() => w2.find('[data-test="hostname"]').exists())
      expect(w2.get('[data-test="remote-control"]').element.tagName).toBe('A')
    }
  })

  it('lot 13 : demande d’aide de l’utilisateur, « Prendre la main » et « Clore »', async () => {
    h.capabilities.value = ['view_machines', 'remote_control']
    const asking = {
      ...M,
      help_request: { id: 'h1', requested_at: new Date(Date.now() - 12 * 60_000).toISOString(), origin: 'session_end', message: 'Toujours pas de son' },
    }
    let open = true
    let reloadedAfterClose = false
    const fake = api()
    fake.routes['GET /machines/{id}'] = () => {
      if (!open) reloadedAfterClose = true
      return ok(open ? asking : { ...M, help_request: null })
    }
    fake.routes['POST /machines/{id}/help-request/close'] = () => {
      open = false
      return ok(undefined, 204)
    }
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="help-banner"]').exists())
    expect(w.get('[data-test="help-age"]').text()).toBe('Demande d’aide il y a 12 minutes')
    expect(w.get('[data-test="help-banner"]').text()).toContain('À la fin d’une prise en main : son problème n’est pas réglé.')
    expect(w.get('[data-test="help-message"]').text()).toContain('Toujours pas de son')
    expect(w.get('[data-test="help-take"]').attributes('href')).toBe(`/devices/${M.id}/desktop`)
    await w.get('[data-test="help-close"]').trigger('click')
    await waitFor(() => fake.callsTo('POST', '/machines/{id}/help-request/close').length === 1)
    expect(fake.callsTo('POST', '/machines/{id}/help-request/close')[0]?.options.params?.path).toEqual({ id: M.id })
    // La fiche est relue après la clôture (le bandeau suit la fiche relue).
    await waitFor(() => reloadedAfterClose)
    expect(w.findComponent({ name: 'HelpRequestBanner' }).emitted('closed')).toHaveLength(1)
  })

  it('lot 13 : le bandeau disparaît quand la fiche n’a plus de demande ouverte', async () => {
    h.capabilities.value = ['view_machines', 'remote_control']
    const fake = api()
    fake.routes['GET /machines/{id}'] = () => ok({ ...M, help_request: null })
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    expect(w.find('[data-test="help-banner"]').exists()).toBe(false)
  })

  it('lot 13 : sans la capacité « prise en main », la demande se lit mais ne se clôt pas', async () => {
    const fake = api()
    fake.routes['GET /machines/{id}'] = () => ok({ ...M, help_request: { id: 'h1', requested_at: new Date().toISOString(), origin: 'home', message: null } })
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="help-banner"]').exists())
    expect(w.find('[data-test="help-close"]').exists()).toBe(false)
    expect(w.find('[data-test="help-take"]').exists()).toBe(false)
    expect(w.find('[data-test="help-message"]').exists()).toBe(false)
  })

  it('« Prendre la main » désactivé quand l’appareil est hors ligne, avec la raison', async () => {
    h.capabilities.value = ['view_machines', 'remote_control']
    const fake = api()
    fake.routes['GET /machines/{id}'] = () => ok({ ...M, status: 'offline' })
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    // L'onglet Bureau reste accessible (il le dit lui-même) ; le raccourci de l'en-tête, non.
    expect(w.get('[data-test="tab-desktop"]').element.tagName).toBe('A')
    const remote = w.get('[data-test="remote-control"]')
    expect(remote.element.tagName).toBe('SPAN')
    expect(remote.attributes('aria-disabled')).toBe('true')
    expect(remote.attributes('title')).toBe('L’appareil est hors ligne : la session ne peut pas s’ouvrir.')
    expect(w.find('a[href$="/desktop"][data-test="remote-control"]').exists()).toBe(false)
  })

  it('onglet Terminal sans la capacité : refus affiché, aucune session ouverte', async () => {
    const fake = api()
    h.client = fake.client
    const w = await mount(TerminalTab, { route: `/devices/${M.id}/terminal`, ...context() })
    await waitFor(() => w.find('[data-test="terminal-forbidden"]').exists())
    expect(fake.calls.filter((c) => c.method === 'POST')).toEqual([])
  })

  it('onglet Terminal avec la capacité : choix du contexte, puis ouverture de la session', async () => {
    h.capabilities.value = ['view_machines', 'open_terminal']
    const fake = api()
    fake.routes['POST /machines/{id}/terminal-sessions'] = () => fail(409, 'machine_offline')
    h.client = fake.client
    const w = await mount(TerminalTab, { route: `/devices/${M.id}/terminal`, ...context() })
    await waitFor(() => w.find('[data-test="open-terminal"]').exists())
    expect(w.get('[data-test="open-terminal"]').attributes('disabled')).toBeDefined()
    await w.get('[data-context="system"]').trigger('click')
    await w.get('[data-test="open-terminal"]').trigger('click')
    await waitFor(() => w.find('[role="alert"]').exists())
    expect(w.get('[role="alert"]').text()).toBe('L’appareil est hors ligne : le terminal ne peut pas s’ouvrir.')
    expect(fake.callsTo('POST', '/machines/{id}/terminal-sessions')[0]?.options.body).toMatchObject({ shell: 'powershell', context: 'system' })
  })

  it('onglet Événements hors Windows : message, pas de lecture', async () => {
    h.capabilities.value = ['view_machines', 'read_event_logs']
    const fake = api()
    h.client = fake.client
    const linux = { ...M, os_family: 'linux' }
    const w = await mount(EventsTab, { route: `/devices/${M.id}/events`, global: { provide: { [DEVICE_CONTEXT as symbol]: { machine: ref(linux), reload: async () => {} } } } })
    await waitFor(() => w.find('[data-test="events-windows-only"]').exists())
    expect(fake.callsTo('GET', '/machines/{id}/event-logs')).toEqual([])
  })

  it('onglet Fichiers sans la capacité : refus affiché, aucune demande à l’agent', async () => {
    const fake = api()
    h.client = fake.client
    const w = await mount(FilesTab, { route: `/devices/${M.id}/files`, ...context() })
    await waitFor(() => w.find('[data-test="files-forbidden"]').exists())
    expect(fake.callsTo('GET', '/machines/{id}/files')).toEqual([])
  })

  it('onglet Fichiers : racines, navigation, lien suivi, création de dossier, erreur traduite', async () => {
    h.capabilities.value = ['view_machines', 'transfer_files']
    const fake = api()
    const listings: Record<string, unknown> = {
      '': { result: 'listing', path: null, parent: null, truncated: false, skipped: 0, entries: [{ name: 'C:', path: 'C:\\', kind: 'directory', size: null, modified: null }, { name: 'D:', path: 'D:\\', kind: 'directory', size: null, modified: null }] },
      'C:\\': {
        result: 'listing',
        path: 'C:\\',
        parent: null,
        truncated: false,
        skipped: 0,
        entries: [
          { name: 'Temp', path: 'C:\\Temp', kind: 'directory', size: null, modified: '2026-11-24T09:12:00Z' },
          { name: 'pagefile.sys', path: 'C:\\pagefile.sys', kind: 'file', size: 4 * 1024 ** 3, modified: '2026-11-21T16:40:00Z' },
        ],
      },
      'C:\\Temp': { result: 'listing', path: 'C:\\Temp', parent: 'C:\\', truncated: false, skipped: 0, entries: [] },
    }
    fake.routes['GET /machines/{id}/files'] = (opts) => {
      const path = ((opts.params as { query?: { path?: string } }).query?.path ?? '') as string
      if (path === 'C:\\Lien') return ok({ result: 'failed', code: 'redirected', message: 'lien', canonical: 'C:\\Temp' })
      return ok(listings[path])
    }
    fake.routes['POST /machines/{id}/files/directories'] = () => ok({ result: 'failed', code: 'already_exists', message: 'existe', canonical: null })
    h.client = fake.client
    const w = await mount(FilesTab, { route: `/devices/${M.id}/files`, ...context() })
    await waitFor(() => w.findAll('[data-test="files-row"]').length === 2)
    expect(w.get('[data-test="files-footer"]').text()).toBe('2 éléments')
    expect(w.get('[data-test="files-upload"]').attributes('disabled')).toBeDefined()

    // Entrer dans C:\, puis dans Temp (dossier vide).
    await w.findAll('[data-test="files-row"]')[0]?.trigger('click')
    await waitFor(() => w.text().includes('pagefile.sys'))
    expect(w.text()).toContain('4.0 Go')
    await w.findAll('[data-test="files-row"]')[0]?.trigger('click')
    await waitFor(() => w.find('[data-test="files-empty"]').exists())
    expect(w.get('[data-test="files-crumbs"]').text()).toContain('Temp')

    // Un chemin qui passe par un lien est suivi vers sa forme canonique.
    const browser = w.findComponent({ name: 'FileBrowser' })
    await (browser.vm as unknown as { load: (p: string) => Promise<void> }).load('C:\\Lien')
    await waitFor(() => fake.callsTo('GET', '/machines/{id}/files').some((c) => c.options.params?.query?.path === 'C:\\Temp'))

    // Création d'un dossier refusée par l'agent : message traduit.
    const exposed = browser.vm as unknown as { newFolderName: string; createFolder: () => Promise<void> }
    exposed.newFolderName = 'Nouveau'
    await exposed.createFolder()
    await waitFor(() => w.find('[data-test="files-action-error"]').exists())
    expect(w.get('[data-test="files-action-error"]').text()).toBe('Un élément porte déjà ce nom (cochez « Remplacer »).')
    expect(fake.callsTo('POST', '/machines/{id}/files/directories')[0]?.options.body).toEqual({ path: 'C:\\Temp\\Nouveau' })
  })

  it('onglet Scripts sans la capacité : refus affiché', async () => {
    h.client = api().client
    const w = await mount(ScriptsTab, { route: `/devices/${M.id}/scripts`, ...context() })
    await waitFor(() => w.find('[data-test="scripts-forbidden"]').exists())
  })

  it('suppression : le dialogue dit que l’historique est conservé, puis l’appel part et retour au parc', async () => {
    const fake = api()
    fake.routes['DELETE /machines/{id}'] = () => ok(undefined, 204)
    h.client = fake.client
    const w = await mount(DevicePage, { route: `/devices/${M.id}` })
    await waitFor(() => w.find('[data-test="hostname"]').exists())
    // Le menu d'actions (UDropdownMenu) n'a pas de rendu utile dans happy-dom : son entrée est appelée
    // telle que le menu la recevrait.
    const menus = [...w.findAllComponents({ name: 'DropdownMenu' }), ...w.findAllComponents({ name: 'UDropdownMenu' })]
    const items = menus.flatMap((m) => (m.props('items') as { label: string; onSelect: () => void }[] | undefined) ?? [])
    const remove = items.find((i) => i.label === 'Supprimer l’appareil')
    if (!remove) throw new Error('entrée « Supprimer l’appareil » introuvable')
    remove.onSelect()
    await waitFor(() => !!document.body.querySelector('[data-test="delete-confirm"]'))
    const dialog = document.body.querySelector('[data-test="delete-confirm"]')?.closest<HTMLElement>('[role="dialog"]')
    if (!dialog) throw new Error('boîte de dialogue de suppression introuvable')
    expect(dialog.textContent).toContain('Son historique est conservé')
    expect(dialog.textContent).toContain('reviendra comme un nouvel appareil')
    const input = dialog.querySelector<HTMLInputElement>('[data-test="delete-confirm"]')
    if (!input) throw new Error('champ de confirmation introuvable')
    input.value = M.hostname
    input.dispatchEvent(new Event('input'))
    await waitFor(() => [...dialog.querySelectorAll<HTMLButtonElement>('button')].some((b) => b.textContent?.trim() === 'Supprimer l’appareil' && !b.disabled))
    const confirm = [...dialog.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === 'Supprimer l’appareil')
    // Retour au parc : `navigateTo('/devices')` charge d'abord la page du parc (import différé de la
    // route, avec ses composants). Attendre la fin de la navigation garde ce chargement dans le test :
    // laissé en vol, il pouvait se terminer après le démontage de l'environnement du fichier
    // (EnvironmentTeardownError, « Cannot load … after the environment was torn down »).
    const router = useRouter()
    const navigated = new Promise<string>((resolve) => {
      const stop = router.afterEach((to, _from, failure) => {
        if (failure) return
        stop()
        resolve(to.path)
      })
    })
    confirm?.click()
    await waitFor(() => fake.callsTo('DELETE', '/machines/{id}').length === 1)
    expect(fake.callsTo('DELETE', '/machines/{id}')[0]?.options.params?.path).toEqual({ id: M.id })
    expect(await navigated).toBe('/devices')
  })

  it('appareil introuvable (ou d’une autre organisation)', async () => {
    h.client = api().client
    const w = await mount(DevicePage, { route: '/devices/0b6f2a52-6a0e-4c43-9a83-1f1a4d0cffff' })
    await waitFor(() => w.find('[data-test="not-found"]').exists())
    // Sans lien « Retour » (#202) : « Appareils » reste un maillon cliquable du fil d'Ariane.
    expect(useBreadcrumbs().value).toEqual([{ key: 'nav.devices', to: '/devices' }, { key: 'devices.detail.title' }])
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

  it('onglet Général d’un téléphone Android : modèle, version, correctif, batterie, réseau ; valeurs absentes signalées', async () => {
    const phone = { ...M, os_family: 'android' }
    const fake = api()
    fake.routes['GET /machines/{id}/inventory'] = () => ok({
      ...INVENTORY,
      domain: null,
      os: { family: 'android', name: 'Android', version: '15', build: 'AP4A.250105.002', arch: 'aarch64' },
      hardware: null,
      disks: [{ mount_point: '/data', total_bytes: 128 * 1024 ** 3, free_bytes: 64 * 1024 ** 3, file_system: null }],
      logged_on_users: [],
      software_count: 0,
      mobile: { battery_percent: 12, charging: true, security_patch: '2026-11-01', network: 'wifi', device_name: 'Pixel d’Alice' },
    })
    h.client = fake.client
    const w = await mount(GeneralTab, { route: `/devices/${M.id}`, global: { provide: { [DEVICE_CONTEXT as symbol]: { machine: ref(phone), reload: async () => {} } } } })
    await waitFor(() => w.find('[data-test="mobile"]').exists())
    expect(w.get('[data-test="mobile-android"]').text()).toContain('Android 15')
    expect(w.get('[data-test="mobile-patch"]').text()).toContain('2026-11-01')
    expect(w.get('[data-test="mobile-battery"]').text()).toMatch(/12\s%/)
    expect(w.get('[data-test="mobile-battery"]').text()).toContain('En charge')
    expect(w.get('[data-test="mobile-network"]').text()).toContain('Wi-Fi')
    // Sans matériel remonté : modèle « non communiqué », mais le nom donné par l'utilisateur.
    expect(w.get('[data-test="mobile-model"]').text()).toContain('Non communiqué')
    expect(w.get('[data-test="mobile-model"]').text()).toContain('Pixel d’Alice')
    // Stockage : jauge du disque.
    expect(w.get('[data-test="disks"]').text()).toContain('/data')

    // Poste Windows : pas de tuiles mobiles.
    h.client = api().client
    const w2 = await mount(GeneralTab, { route: `/devices/${M.id}`, ...context() })
    await waitFor(() => w2.find('[data-test="disks"]').exists())
    expect(w2.find('[data-test="mobile"]').exists()).toBe(false)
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

  it('onglet Logiciels : aucun logiciel et aucun inventaire reçu ne disent pas la même chose (#338)', async () => {
    const show = async (inventory_at: string | null) => {
      const fake = api()
      fake.routes['GET /machines/{id}/software'] = () => ok({ items: [], next_offset: null })
      h.client = fake.client
      const w = await mount(SoftwareTab, { route: `/devices/${M.id}/software`, global: { provide: { [DEVICE_CONTEXT as symbol]: { machine: ref({ ...M, inventory_at }), reload: async () => {} } } } })
      await waitFor(() => w.find('[data-test="empty"]').exists())
      return w.get('[data-test="empty"]').text()
    }
    expect(await show('2026-11-27T09:00:00Z')).toBe('Aucun logiciel remonté par l’inventaire.')
    expect(await show(null)).toBe('Aucun inventaire reçu de cet appareil : ses logiciels ne sont pas connus.')
  })
})
