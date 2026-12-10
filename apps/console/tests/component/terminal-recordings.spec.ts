// Enregistrement des sessions terminal (ADR 0024) dans la console : réglage de l'organisation (lu par
// tout membre, changé par owner/admin), liste « Événements › Sessions terminal » (filtres, refus sans
// view_audit), relecture (sortie rejouée dans xterm, redimensionnements, repères de troncature, vue
// « Saisies » par membre) et lien « Revoir la session » depuis le journal d'audit.
import { mockNuxtImport, registerEndpoint } from '@nuxt/test-utils/runtime'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import TerminalRecordingCard from '~/components/TerminalRecordingCard.vue'
import AuditPage from '~/pages/audit.vue'
import RecordingPage from '~/pages/terminal-recordings/[id].vue'
import RecordingsPage from '~/pages/terminal-recordings/index.vue'

import { createFakeClient, fail, mount, ok, resetApp, waitFor } from './helpers'

const h = await vi.hoisted(async () => {
  const { ref } = await import('vue')
  return { client: null as unknown, capabilities: ref<string[]>([]), meStatus: ref('success'), org: ref<string | null>('org00000000000000000000000000001') }
})

// Doublure de xterm.js (pas de rendu dans happy-dom) : garde ce qui est écrit et les redimensionnements.
const xterm = vi.hoisted(() => {
  class FakeTerminal {
    static last: FakeTerminal | null = null
    options: Record<string, unknown>
    written: string[] = []
    sizes: string[] = []
    constructor(options: Record<string, unknown>) {
      this.options = options
      this.sizes.push(`${options.cols}x${options.rows}`)
      FakeTerminal.last = this
    }
    open() {}
    write(data: Uint8Array | string) {
      this.written.push(typeof data === 'string' ? data : new TextDecoder().decode(data))
    }
    resize(cols: number, rows: number) {
      this.sizes.push(`${cols}x${rows}`)
    }
    reset() {
      this.written = []
    }
    dispose() {}
  }
  return { FakeTerminal }
})
vi.mock('@xterm/xterm', () => ({ Terminal: xterm.FakeTerminal }))

mockNuxtImport('useRmmClient', () => () => h.client)
mockNuxtImport('useRmmMe', () => () => ({ me: null, status: h.meStatus, can: (c: string) => h.capabilities.value.includes(c), reload: async () => {}, ready: async () => {} }))
mockNuxtImport('useConsole', () => () => ({ activeOrganizationId: h.org, allowed: () => true }))
vi.mock('~/utils/auth-client', () => ({ authClient: { getSession: async () => ({ data: { user: { id: 'u1' }, session: {} } }) } }))

const CLAIRE = 'user0000000000000000000000000001'
const BRUNO = 'user0000000000000000000000000002'
registerEndpoint('/api/console/members', () => [
  { userId: CLAIRE, name: 'Claire Morel', email: 'claire@exemple.fr' },
  { userId: BRUNO, name: 'Bruno Petit', email: 'bruno@exemple.fr' },
])

const REC = '5b1e7c1a-3f0e-4c8e-9a51-6f1d2b7c9e01'
const MACHINE = '0b6f2a52-6a0e-4c43-9a83-1f1a4d0c0002'
const RECORDING = {
  id: REC,
  machine_id: MACHINE,
  machine_name: 'PC-COMPTA-01',
  opened_by: CLAIRE,
  opened_at: '2026-11-30T10:00:00Z',
  closed_at: '2026-11-30T10:05:30Z',
  shell: 'powershell',
  context: 'system',
  cols: 120,
  rows: 30,
  bytes_out: 2048,
  bytes_in: 64,
  truncated: true,
}

const b64 = (text: string) => btoa(text)
const EVENTS =
  [
    { format: 'rmm-terminal-recording', version: 1, time_unit: 'ms', data_encoding: 'base64', width: 120, height: 30, opened_at: 1764496800, closed_at: 1764497130, truncated: true },
    [0, 'o', b64('PS C:\\> ')],
    [50, 'i', b64('whoami\r'), CLAIRE],
    [60, 'o', b64('corp\\claire\r\n')],
    [70, 'r', '132x50'],
    [80, 'i', b64('exit\r'), BRUNO],
    [90, 'm', 'output_limit'],
    [100, 'x', 0],
  ]
    .map((l) => JSON.stringify(l))
    .join('\n') + '\n'

beforeEach(async () => {
  h.capabilities.value = ['view_machines', 'view_audit', 'manage_terminal_recording']
  xterm.FakeTerminal.last = null
  await resetApp()
})
afterEach(async () => {
  await resetApp()
})

describe('Réglage « Enregistrer le contenu des sessions terminal »', () => {
  function api(initial: boolean) {
    let enabled = initial
    return createFakeClient({
      'GET /terminal-recording': () => ok({ enabled }),
      'PUT /terminal-recording': (opts) => {
        enabled = (opts.body as { enabled: boolean }).enabled
        return ok({ enabled })
      },
    })
  }

  it('owner/admin : activé par défaut, la bascule envoie PUT et affiche le nouvel état', async () => {
    const fake = api(true)
    h.client = fake.client
    const w = await mount(TerminalRecordingCard)
    await waitFor(() => w.find('[data-test="terminal-recording-switch"]').exists())
    expect(w.get('[data-test="terminal-recording-row"]').text()).toContain('Activé : chaque nouvelle session terminal est enregistrée')
    expect(w.get('[data-test="terminal-recording-details"]').text()).toContain('mots de passe compris')
    expect(w.get('[data-test="terminal-recording-help"]').attributes('href')).toBe('/help/terminal-sessions')
    expect(w.find('[data-test="terminal-recording-readonly"]').exists()).toBe(false)
    await w.get('[data-test="terminal-recording-switch"]').trigger('click')
    await waitFor(() => fake.callsTo('PUT', '/terminal-recording').length === 1)
    expect(fake.callsTo('PUT', '/terminal-recording')[0]?.options.body).toEqual({ enabled: false })
    await waitFor(() => w.get('[data-test="terminal-recording-row"]').text().includes('Désactivé'))
  })

  it('technicien : lecture seule expliquée, rien envoyé', async () => {
    h.capabilities.value = ['view_machines', 'open_terminal']
    const fake = api(true)
    h.client = fake.client
    const w = await mount(TerminalRecordingCard)
    await waitFor(() => w.find('[data-test="terminal-recording-switch"]').exists())
    expect(w.get('[data-test="terminal-recording-readonly"]').text()).toContain('propriétaire ou un administrateur')
    expect(w.get('[data-test="terminal-recording-switch"]').attributes('disabled')).toBeDefined()
    await w.get('[data-test="terminal-recording-switch"]').trigger('click')
    expect(fake.callsTo('PUT', '/terminal-recording')).toHaveLength(0)
  })
})

describe('Événements › Sessions terminal', () => {
  it('liste les enregistrements et transmet les filtres', async () => {
    const fake = createFakeClient({ 'GET /terminal-recordings': () => ok({ items: [RECORDING], next_offset: null }) })
    h.client = fake.client
    const w = await mount(RecordingsPage, { route: `/terminal-recordings?machine_id=${MACHINE}&since=2026-11-01` })
    await waitFor(() => w.findAll('[data-test="recording-row"]').length === 1)
    const row = w.get('[data-test="recording-row"]')
    expect(row.text()).toContain('PC-COMPTA-01')
    expect(row.text()).toContain('5:30')
    expect(row.find('[data-test="recording-truncated"]').exists()).toBe(true)
    expect(row.get('[data-test="recording-link"]').attributes('href')).toBe(`/terminal-recordings/${REC}`)
    // Fiche sous 640 px (#125, app/assets/css/list.css) : première cellule en titre, intitulé sur les autres.
    expect(w.find('table.rmm-list > thead.rmm-list__head').exists()).toBe(true)
    expect(row.classes()).toContain('rmm-list__row')
    expect(row.findAll('td').map((c) => c.attributes('data-label') ?? null)).toEqual([null, 'Appareil', 'Ouverte par', 'Interpréteur', 'Durée', 'Contenu'])
    await waitFor(() => row.text().includes('Claire Morel'))
    expect(fake.callsTo('GET', '/terminal-recordings').at(-1)?.options.params?.query).toMatchObject({ machine_id: MACHINE, limit: 50, offset: 0 })
    expect(typeof fake.callsTo('GET', '/terminal-recordings').at(-1)?.options.params?.query?.since).toBe('string')
    await w.get('[data-test="filter-user"]').setValue(BRUNO)
    await waitFor(() => fake.callsTo('GET', '/terminal-recordings').some((c) => c.options.params?.query?.user_id === BRUNO))
    // Onglets de la rubrique Événements.
    expect(w.get('[data-test="audit-tab-journal"]').attributes('href')).toBe('/audit')
  })

  it('à toutes les largeurs : la recherche reste visible, utilisateur et dates dans « Filtres », en étiquettes retirables (#125)', async () => {
    h.client = createFakeClient({ 'GET /terminal-recordings': () => ok({ items: [], next_offset: null }) }).client
    const w = await mount(RecordingsPage, { route: `/terminal-recordings?machine_id=${MACHINE}&since=2026-11-01&user_id=${BRUNO}` })
    await waitFor(() => w.findAll('[data-chip]').length === 2)
    expect(w.get('[data-test="filter-chips"]').classes()).not.toContain('sm:hidden')
    const panel = w.get('[data-test="filters-panel"]')
    expect(panel.find('[data-test="filter-machine"]').exists()).toBe(false)
    for (const test of ['filter-user', 'filter-since', 'filter-until']) expect(panel.find(`[data-test="${test}"]`).exists(), test).toBe(true)
    const toggle = w.get('[data-test="filters-toggle"]')
    expect(toggle.text()).toBe('Filtres (2)')
    expect(panel.classes()).toContain('hidden')
    await toggle.trigger('click')
    expect(panel.classes()).not.toContain('hidden')
    expect(w.findAll('[data-chip]').map((c) => c.attributes('data-chip'))).toEqual(['user', 'since'])
    await w.get('[data-chip="since"]').trigger('click')
    await waitFor(() => w.findAll('[data-chip]').length === 1)
    expect(w.get('[data-chip]').attributes('data-chip')).toBe('user')
  })

  it('sans view_audit : écran refusé, rien demandé', async () => {
    h.capabilities.value = ['view_machines', 'open_terminal']
    const fake = createFakeClient({})
    h.client = fake.client
    const w = await mount(RecordingsPage, { route: '/terminal-recordings' })
    expect(w.find('[data-test="forbidden"]').exists()).toBe(true)
    expect(fake.callsTo('GET', '/terminal-recordings')).toHaveLength(0)
  })
})

describe('Relecture d’une session terminal', () => {
  function api() {
    return createFakeClient({
      'GET /terminal-recordings/{id}': () => ok(RECORDING),
      'GET /terminal-recordings/{id}/events': () => ok(EVENTS),
    })
  }

  it('charge le contenu, rejoue la sortie et les redimensionnements, signale la troncature', async () => {
    const fake = api()
    h.client = fake.client
    const w = await mount(RecordingPage, { route: `/terminal-recordings/${REC}` })
    await waitFor(() => w.find('[data-test="replay-title"]').exists() && xterm.FakeTerminal.last !== null)
    expect(w.get('[data-test="replay-title"]').text()).toBe('Session terminal sur PC-COMPTA-01')
    expect(fake.callsTo('GET', '/terminal-recordings/{id}/events')[0]?.options).toMatchObject({ parseAs: 'text', params: { path: { id: REC } } })
    expect(w.get('[data-test="replay-audited"]').text()).toContain('journal d’audit')
    expect(w.get('[data-test="replay-truncated"]').text()).toContain('plafond de taille atteint')
    const term = xterm.FakeTerminal.last!
    expect(term.sizes).toEqual(['120x30'])
    await w.get('[data-test="replay-end"]').trigger('click')
    await waitFor(() => term.written.length === 2)
    expect(term.written).toEqual(['PS C:\\> ', 'corp\\claire\r\n'])
    expect(term.sizes).toEqual(['120x30', '132x50'])
    expect(w.get('[data-test="replay-position"]').text()).toBe('0:00 / 0:00')
    await waitFor(() => w.find('[data-test="replay-exited"]').exists())
    expect(w.get('[data-test="replay-exited"]').text()).toContain('code 0')
    // Revenir au début efface et remet la taille initiale ; la lecture rejoue tout.
    await w.get('[data-test="replay-restart"]').trigger('click')
    expect(term.written).toEqual([])
    await w.get('[data-test="replay-speed-8"]').trigger('click')
    await w.get('[data-test="replay-play"]').trigger('click')
    expect(w.find('[data-test="replay-exited"]').exists()).toBe(false)
    // Fin de la relecture (dernier événement, la sortie du processus, appliqué) : la seconde écriture
    // (60 ms) précède le redimensionnement (70 ms) d'à peine plus d'une milliseconde à 8×, attendre
    // seulement les écritures laissait parfois le redimensionnement à venir.
    await waitFor(() => w.find('[data-test="replay-exited"]').exists())
    expect(term.written).toEqual(['PS C:\\> ', 'corp\\claire\r\n'])
    expect(term.sizes.at(-1)).toBe('132x50')
  })

  it('vue « Saisies » : lignes tapées par membre, horodatées', async () => {
    h.client = api().client
    const w = await mount(RecordingPage, { route: `/terminal-recordings/${REC}` })
    await waitFor(() => w.find('[data-test="replay-tabs"]').exists())
    const inputs = w.get('[data-test="replay-tabs"]').findAll('button').find((b) => b.text().includes('Saisies'))
    await inputs!.trigger('click')
    await waitFor(() => w.findAll('[data-test="input-line"]').length === 2)
    await waitFor(() => w.get('[data-test="input-user"]').text() === 'Claire Morel')
    expect(w.findAll('[data-test="input-text"]').map((c) => c.text())).toEqual(['whoami', 'exit'])
    expect(w.findAll('[data-test="input-user"]').map((c) => c.text())).toEqual(['Claire Morel', 'Bruno Petit'])
    // Fiche sous 640 px (#125, design) : le texte tapé en titre (mono, 2 lignes au plus), l'heure en haut à
    // droite, le membre avec son intitulé.
    expect(w.find('[data-test="replay-inputs"] table.rmm-list > thead.rmm-list__head').exists()).toBe(true)
    const line = w.get('[data-test="input-line"]')
    expect(line.classes()).toContain('rmm-list__row')
    expect(line.findAll('td').map((c) => c.attributes('data-label') ?? null)).toEqual([null, 'Membre', null])
    expect(line.get('[data-test="input-time"]').classes()).toContain('rmm-list__state')
    expect(line.get('[data-test="input-text"]').classes()).toEqual(expect.arrayContaining(['rmm-list__name', 'rmm-list__title', 'rmm-list__clamp', 'font-mono']))
    await w.get('[data-test="inputs-user"]').setValue(BRUNO)
    await waitFor(() => w.findAll('[data-test="input-line"]').length === 1)
    expect(w.get('[data-test="input-text"]').text()).toBe('exit')
  })

  it('enregistrement inconnu (ou d’une autre organisation) : 404 expliqué, contenu jamais demandé', async () => {
    const fake = createFakeClient({ 'GET /terminal-recordings/{id}': () => fail(404, 'not_found') })
    h.client = fake.client
    const w = await mount(RecordingPage, { route: `/terminal-recordings/${REC}` })
    await waitFor(() => w.find('[data-test="not-found"]').exists())
    expect(fake.callsTo('GET', '/terminal-recordings/{id}/events')).toHaveLength(0)
  })

  it('sans view_audit : écran refusé, rien demandé', async () => {
    h.capabilities.value = ['view_machines']
    const fake = api()
    h.client = fake.client
    const w = await mount(RecordingPage, { route: `/terminal-recordings/${REC}` })
    expect(w.find('[data-test="forbidden"]').exists()).toBe(true)
    expect(fake.calls).toHaveLength(0)
  })
})

describe('Journal d’audit : lien vers l’enregistrement', () => {
  it('« Revoir la session » sur terminal.close enregistré, pas sur une session non enregistrée', async () => {
    const entry = (id: number, action: string, details: Record<string, unknown>) => ({
      id,
      occurred_at: '2026-11-30T10:05:30Z',
      actor_kind: 'user',
      actor_id: CLAIRE,
      action,
      outcome: 'success',
      details,
      source_ip: null,
      target_kind: 'machine',
      target_id: MACHINE,
    })
    h.client = createFakeClient({
      'GET /audit': () =>
        ok({
          items: [entry(2, 'terminal.close', { session_id: REC, recording_id: REC }), entry(1, 'terminal.open', { session_id: 'autre', recorded: false })],
          next_offset: null,
        }),
    }).client
    const w = await mount(AuditPage, { route: '/audit' })
    await waitFor(() => w.findAll('[data-test="audit-row"]').length === 2)
    const [close, open] = w.findAll('[data-test="audit-row"]')
    expect(close!.text()).toContain('Terminal fermé')
    expect(close!.get('[data-test="audit-replay"]').attributes('href')).toBe(`/terminal-recordings/${REC}`)
    expect(open!.find('[data-test="audit-replay"]').exists()).toBe(false)
    expect(w.get('[data-test="audit-tab-terminalSessions"]').attributes('href')).toBe('/terminal-recordings')
  })
})
