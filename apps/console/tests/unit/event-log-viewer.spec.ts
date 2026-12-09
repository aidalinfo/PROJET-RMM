// @vitest-environment happy-dom
// Journaux d'événements Windows (lot 3 ; lot 0 critère 4) : pagination par curseur faite par l'agent,
// raccourci « erreurs des dernières 24 h », Security réservé à sa capacité, lecture refusée, export.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import EventLogViewer from '../../app/components/EventLogViewer.vue'
import { errorBody, fakeApi, type Handler, json, me, route } from './support/fake-api'
import { missingKeys, mountWith, settle } from './support/mount'

const M = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const LOGS = `/machines/${M}/event-logs`
const record = (record_id: number, level: string, message: string) => ({
  record_id,
  log: 'System',
  provider: 'Service Control Manager',
  event_id: 7036,
  level,
  time_created: '2026-11-27T08:15:00Z',
  computer: 'PC-COMPTA-01',
  message,
  raw_xml: `<Event><System><EventRecordID>${record_id}</EventRecordID></System></Event>`,
})

function pages(): Handler {
  return route('GET', LOGS, (_r, url) => {
    const cursor = url.searchParams.get('cursor')
    if (!cursor) return json({ records: [record(1000, 'information', 'Le service X est entré dans l’état : en cours d’exécution.')], next_cursor: 900, page_size: 50 })
    if (cursor === '900') return json({ records: [record(900, 'error', 'Le service Y s’est arrêté.')], next_cursor: null, page_size: 50 })
    return json({ records: [], next_cursor: null, page_size: 50 })
  })
}

const reads = (fake: ReturnType<typeof fakeApi>) => fake.calls('GET', LOGS).map((r) => new URL(r.url).searchParams)

beforeEach(() => {
  vi.useRealTimers()
})
afterEach(() => {
  expect(missingKeys).toEqual([])
  document.body.innerHTML = ''
  vi.restoreAllMocks()
})

describe('EventLogViewer', () => {
  it('ouvre le journal System, 50 événements au plus, et pagine par curseur', async () => {
    const fake = fakeApi([me(['read_event_logs']), pages()])
    const w = mountWith(EventLogViewer, fake, { machineId: M })
    await settle()
    let q = reads(fake)
    expect(q[0]?.get('log')).toBe('system')
    expect(q[0]?.get('page_size')).toBe('50')
    expect(q[0]?.has('cursor')).toBe(false)
    expect(w.find('[data-record="1000"]').exists()).toBe(true)
    expect(w.find('[data-test=previous]').attributes('disabled')).toBeDefined()

    await w.find('[data-test=next]').trigger('click')
    await settle()
    q = reads(fake)
    expect(q[1]?.get('cursor')).toBe('900')
    expect(w.find('[data-record="900"]').exists()).toBe(true)
    expect(w.find('[data-test=next]').attributes('disabled')).toBeDefined()
    expect(w.find('[data-test=page-info]').text()).toContain('Page 2')

    await w.find('[data-test=previous]').trigger('click')
    await settle()
    q = reads(fake)
    expect(q[2]?.has('cursor')).toBe(false)
    expect(w.find('[data-record="1000"]').exists()).toBe(true)
  })

  it('filtre par niveau et applique le raccourci « erreurs des dernières 24 h »', async () => {
    const fake = fakeApi([me(['read_event_logs']), pages()])
    const w = mountWith(EventLogViewer, fake, { machineId: M })
    await settle()
    await w.find('[data-level-filter=warning]').trigger('click')
    await settle()
    expect(reads(fake).at(-1)?.get('levels')).toBe('warning')

    const before = Date.now()
    await w.find('[data-test=last-day]').trigger('click')
    await settle()
    const q = reads(fake).at(-1)!
    expect(q.get('levels')).toBe('critical,error')
    const since = Date.parse(q.get('since') ?? '')
    // Le champ est à la minute : la borne est à 24 h, à une minute près.
    expect(before - since).toBeGreaterThanOrEqual(24 * 3600 * 1000)
    expect(before - since).toBeLessThan(24 * 3600 * 1000 + 61_000)
    expect(q.has('cursor')).toBe(false)
  })

  it('ne propose le journal Security qu’avec la capacité dédiée', async () => {
    const without = mountWith(EventLogViewer, fakeApi([me(['read_event_logs']), pages()]), { machineId: M })
    await settle()
    expect(without.find('[data-log=security]').exists()).toBe(false)
    expect(without.find('[data-log=application]').exists()).toBe(true)
    // Noms des journaux traduits (recette du 9/12, écart I) : « Système », pas « System ».
    expect(without.get('[data-log=system]').text()).toBe('Système')
    without.unmount()

    const fake = fakeApi([me(['read_event_logs', 'read_security_log']), pages()])
    const w = mountWith(EventLogViewer, fake, { machineId: M })
    await settle()
    await w.get('[data-test=log-select]').setValue('security')
    await settle()
    expect(reads(fake).at(-1)?.get('log')).toBe('security')
  })

  it('une lecture refusée ou impossible affiche un message clair', async () => {
    let status = 403
    const fake = fakeApi([me(['read_event_logs', 'read_security_log']), route('GET', LOGS, () => errorBody(status, status === 403 ? 'forbidden' : 'machine_offline'))])
    const w = mountWith(EventLogViewer, fake, { machineId: M, initialLog: 'security' })
    await settle()
    expect(w.find('[data-test=load-error]').text()).toContain('Lecture refusée')
    status = 409
    await w.find('[data-test=load-error] button').trigger('click')
    await settle()
    expect(w.find('[data-test=load-error]').text()).toContain('hors ligne')
  })

  it('lecture en échec : même modèle que les états d’erreur, sous la liste, « Réessayer » dessous (#125)', async () => {
    const fake = fakeApi([me(['read_event_logs']), route('GET', LOGS, () => errorBody(409, 'machine_offline'))])
    const w = mountWith(EventLogViewer, fake, { machineId: M, initialLog: 'system' })
    await settle()
    const banner = w.get('[data-test=load-error]')
    expect(banner.attributes('role')).toBe('alert')
    expect(banner.find('[data-test=error-icon]').exists()).toBe(true)
    expect(banner.get('[data-test=error-title]').text()).toBe('Impossible de lire le journal.')
    expect(banner.get('[data-test=error-detail]').text()).toContain('hors ligne')
    expect(banner.element.lastElementChild?.getAttribute('data-test')).toBe('error-retry')
    expect(banner.get('[data-test=error-retry]').text()).toBe('Réessayer')
    const list = w.find('.rmm-list').element
    expect(list.compareDocumentPosition(banner.element) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('journal désactivé sur le poste (log_unavailable) : le message de l’agent est affiché, sinon une phrase générale', async () => {
    let body: Record<string, unknown> = { code: 'log_unavailable', message: 'Le journal Microsoft-Windows-TaskScheduler/Operational est désactivé.' }
    const fake = fakeApi([me(['read_event_logs']), route('GET', LOGS, () => json(body, 422))])
    const w = mountWith(EventLogViewer, fake, { machineId: M, initialLog: 'system' })
    await settle()
    expect(w.get('[data-test=load-error]').text()).toContain('Ce journal est désactivé ou indisponible sur l’appareil : Le journal Microsoft-Windows-TaskScheduler/Operational est désactivé.')

    // Code cité par une erreur de l'agent (« log_unavailable : … ») : même message, code retiré.
    body = { code: 'agent_error', message: 'log_unavailable : canal absent' }
    await w.get('[data-test=load-error] button').trigger('click')
    await settle()
    expect(w.get('[data-test=load-error]').text()).toContain('Ce journal est désactivé ou indisponible sur l’appareil : canal absent')
    expect(w.get('[data-test=load-error]').text()).not.toContain('log_unavailable')

    // Sans message : phrase générale, jamais de clé.
    body = { code: 'log_unavailable' }
    await w.get('[data-test=load-error] button').trigger('click')
    await settle()
    expect(w.get('[data-test=load-error]').text()).toContain('Ce journal est désactivé ou indisponible sur l’appareil.')

    // Une autre erreur de l'agent garde son message général.
    body = { code: 'agent_error', message: 'accès refusé' }
    await w.get('[data-test=load-error] button').trigger('click')
    await settle()
    expect(w.get('[data-test=load-error]').text()).not.toContain('désactivé')
  })

  it('exporte en CSV avec les filtres appliqués', async () => {
    const createObjectURL = vi.fn(() => 'blob:export')
    URL.createObjectURL = createObjectURL
    URL.revokeObjectURL = vi.fn()
    const clicked: string[] = []
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(function (this: HTMLAnchorElement) {
      clicked.push(this.download)
    })
    const fake = fakeApi([
      me(['read_event_logs']),
      route('GET', `${LOGS}/export`, () => new Response('record_id,level\n1000,information\n', { headers: { 'Content-Type': 'text/csv', 'Content-Disposition': 'attachment; filename="pc-compta-01-system.csv"' } })),
      pages(),
    ])
    const w = mountWith(EventLogViewer, fake, { machineId: M })
    await settle()
    await w.find('[data-level-filter=error]').trigger('click')
    await settle()
    await w.find('[data-export=csv]').trigger('click')
    await settle()
    const [request] = fake.calls('GET', `${LOGS}/export`)
    const q = new URL(request!.url).searchParams
    expect(q.get('format')).toBe('csv')
    expect(q.get('log')).toBe('system')
    expect(q.get('levels')).toBe('error')
    expect(createObjectURL).toHaveBeenCalledOnce()
    expect(clicked).toEqual(['pc-compta-01-system.csv'])
  })

  // #104 : un événement que l'agent n'a pas su analyser arrive réduit, date illisible (l'époque Unix,
  // sans signification). La console le signale et n'affiche jamais 1970.
  const reduced = (record_id: number, time_unknown: boolean) => ({
    ...record(record_id, 'information', ''),
    provider: 'Test',
    event_id: 0,
    time_created: time_unknown ? '1970-01-01T00:00:00Z' : '2026-11-27T08:15:00Z',
    message: undefined,
    raw_xml: `<Event><System><EventRecordID>${record_id}</EventRecordID>`,
    reduced: true,
    time_unknown,
  })
  const mixed = () =>
    route('GET', LOGS, () => json({ records: [reduced(1002, true), reduced(1001, false), record(1000, 'error', 'Le service Y s’est arrêté.')], next_cursor: null, page_size: 50 }))

  it('signale un événement réduit et affiche « date illisible » au lieu de 1970', async () => {
    const w = mountWith(EventLogViewer, fakeApi([me(['read_event_logs']), mixed()]), { machineId: M })
    await settle()
    const unknown = w.get('[data-record="1002"]')
    expect(unknown.get('[data-test=unknown-time]').text()).toBe('date illisible')
    expect(unknown.get('[data-test=event-reduced]').text()).toBe('Illisible')
    expect(unknown.get('[data-test=event-reduced]').attributes('title')).toContain('n’a pas pu analyser')
    // Niveau et ID non lus : ni pastille « Information » ni ID 0 inventés.
    expect(unknown.find('[data-level]').exists()).toBe(false)
    expect(unknown.text()).toContain('—')
    expect(unknown.text()).not.toContain('1970')

    // Réduit, date relevée : la date est affichée, le marqueur reste.
    const dated = w.get('[data-record="1001"]')
    expect(dated.find('[data-test=unknown-time]').exists()).toBe(false)
    expect(dated.text()).toContain('2026')
    expect(dated.find('[data-test=event-reduced]').exists()).toBe(true)

    // Complet : niveau et date, aucun marqueur.
    const complete = w.get('[data-record="1000"]')
    expect(complete.find('[data-test=event-reduced]').exists()).toBe(false)
    expect(complete.find('[data-test=unknown-time]').exists()).toBe(false)
    expect(complete.get('[data-level]').attributes('data-level')).toBe('error')
    expect(complete.text()).toContain('7036')

    await unknown.trigger('click')
    const detail = w.get('[data-test=event-detail]')
    expect(detail.get('h2').text()).toBe('Événement illisible · n° 1002')
    expect(detail.get('[data-test=detail-unknown-time]').text()).toBe('date illisible')
    expect(detail.get('[data-test=event-reduced-note]').text()).toContain('Le XML brut est complet')
    expect(detail.get('[data-test=event-xml]').text()).toContain('<EventRecordID>1002</EventRecordID>')
    expect(detail.text()).not.toContain('1970')
  })

  it('en anglais : « unreadable date » et marqueur « Unreadable »', async () => {
    const w = mountWith(EventLogViewer, fakeApi([me(['read_event_logs']), mixed()]), { machineId: M }, 'en')
    await settle()
    const unknown = w.get('[data-record="1002"]')
    expect(unknown.get('[data-test=unknown-time]').text()).toBe('unreadable date')
    expect(unknown.get('[data-test=event-reduced]').text()).toBe('Unreadable')
    await unknown.trigger('click')
    expect(w.get('[data-test=event-detail] h2').text()).toBe('Unreadable event · record 1002')
  })

  it('un événement sans marqueur (serveur ou agent antérieur) reste affiché comme complet', async () => {
    const w = mountWith(EventLogViewer, fakeApi([me(['read_event_logs']), pages()]), { machineId: M })
    await settle()
    const row = w.get('[data-record="1000"]')
    expect(row.find('[data-test=event-reduced]').exists()).toBe(false)
    expect(row.find('[data-test=unknown-time]').exists()).toBe(false)
    expect(row.get('[data-level]').attributes('data-level')).toBe('information')
  })

  it('ouvre le détail d’un événement : message et XML brut', async () => {
    const w = mountWith(EventLogViewer, fakeApi([me(['read_event_logs']), pages()]), { machineId: M })
    await settle()
    await w.find('[data-record="1000"]').trigger('click')
    expect(w.find('[data-test=event-message]').text()).toContain('Le service X')
    expect(w.find('[data-test=event-xml]').text()).toContain('<EventRecordID>1000</EventRecordID>')
  })
})
