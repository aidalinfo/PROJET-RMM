// @vitest-environment happy-dom
// Terminal interactif dans la console (lot 2 critère 2) : contexte explicite et affiché, ouverture de la
// session puis de la jambe spectateur (faux WebSocket), frappes, sortie, redimensionnement, fin du
// processus, erreurs (hors ligne 409, refus de l'agent, 403, coupure), invitation d'un second
// technicien. xterm.js est remplacé par une doublure (pas de rendu dans happy-dom).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import TerminalView from '../../app/components/TerminalView.vue'
import { errorBody, fakeApi, type FakeApi, json, route } from './support/fake-api'
import { bytes, FakeSocket } from './support/fake-socket'
import { missingKeys, mountWith, settle } from './support/mount'

const xterm = vi.hoisted(() => {
  class FakeTerminal {
    static last: FakeTerminal | null = null
    options: Record<string, unknown>
    cols = 80
    rows = 24
    written: string[] = []
    disposed = false
    private dataListener: ((data: string) => void) | null = null
    private resizeListener: ((size: { cols: number; rows: number }) => void) | null = null
    constructor(options: Record<string, unknown>) {
      this.options = { ...options }
      FakeTerminal.last = this
    }
    loadAddon() {}
    open() {}
    focus() {}
    onData(cb: (data: string) => void) {
      this.dataListener = cb
    }
    onResize(cb: (size: { cols: number; rows: number }) => void) {
      this.resizeListener = cb
    }
    write(data: Uint8Array | string) {
      this.written.push(typeof data === 'string' ? data : new TextDecoder().decode(data))
    }
    reset() {
      this.written = []
    }
    clear() {
      this.written = []
    }
    selectAll() {}
    getSelection() {
      return this.written.join('')
    }
    clearSelection() {}
    dispose() {
      this.disposed = true
    }
    // Pilotage par le test.
    type(data: string) {
      this.dataListener?.(data)
    }
    resize(cols: number, rows: number) {
      this.cols = cols
      this.rows = rows
      this.resizeListener?.({ cols, rows })
    }
  }
  class FakeFit {
    fit() {}
    proposeDimensions() {
      return { cols: 120, rows: 30 }
    }
  }
  return { FakeTerminal, FakeFit }
})

vi.mock('@xterm/xterm', () => ({ Terminal: xterm.FakeTerminal }))
vi.mock('@xterm/addon-fit', () => ({ FitAddon: xterm.FakeFit }))

const MACHINE_ID = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const SESSION = '5b1e7c1a-3f0e-4c8e-9a51-6f1d2b7c9e01'
const JWT = 'jwt-better-auth'
const LEG_TOKEN = 'jeton-de-jambe'

function machine(extra: Record<string, unknown> = {}) {
  return {
    id: MACHINE_ID,
    agent_id: 'ab'.repeat(32),
    group_id: 'g1',
    hostname: 'PC-COMPTA-01',
    agent_version: '0.1.0',
    status: 'online',
    enrolled_at: '2026-11-01T10:00:00Z',
    last_seen_at: '2026-11-27T09:00:00Z',
    os_family: 'windows',
    disabled_at: null,
    ...extra,
  }
}

const viewerAccess = (token = LEG_TOKEN) => ({
  session_id: SESSION,
  token,
  expires_in_secs: 60,
  path: `/api/v1/terminal-sessions/${SESSION}/viewer`,
  subprotocol: 'rmm.relay.v1',
  relay_protocol_version: 1,
})

let bodies: unknown[] = []

function openRoute(respond?: () => Response) {
  return route('POST', `/machines/${MACHINE_ID}/terminal-sessions`, async (request) => {
    const body = (await request.json()) as { shell: string; context: string }
    bodies.push(body)
    return respond ? respond() : json({ session_id: SESSION, machine_id: MACHINE_ID, shell: body.shell, context: body.context, viewer: viewerAccess() }, 201)
  })
}

function mountView(api: FakeApi, props: Record<string, unknown> = {}, locale: 'fr' | 'en' = 'fr') {
  return mountWith(TerminalView, api, {
    machine: machine(),
    apiBase: 'https://console.exemple.fr/api/v1',
    getToken: async () => JWT,
    createSocket: FakeSocket.create,
    ...props,
  }, locale)
}

async function openSession(w: ReturnType<typeof mountView>, context = 'system') {
  await w.get(`[data-context="${context}"]`).trigger('click')
  await w.get('[data-test="open-terminal"]').trigger('click')
  await settle()
}

beforeEach(() => {
  FakeSocket.reset()
  xterm.FakeTerminal.last = null
  bodies = []
  missingKeys.length = 0
})
afterEach(() => {
  document.body.innerHTML = ''
  expect(missingKeys).toEqual([])
})

describe('TerminalView', () => {
  it('le contexte est obligatoire : pas de valeur par défaut', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    expect(w.get('[data-test="open-terminal"]').attributes('disabled')).toBeDefined()
    expect(w.find('[data-test="context-required"]').exists()).toBe(true)
    expect(w.findAll('[data-shell]').map((b) => b.attributes('data-shell'))).toEqual(['powershell', 'cmd'])
    await w.get('[data-context="logged_on_user"]').trigger('click')
    expect(w.get('[data-test="open-terminal"]').attributes('disabled')).toBeUndefined()
  })

  it('shells proposés hors Windows : bash et sh', async () => {
    const w = mountView(fakeApi([]), { machine: machine({ os_family: 'linux' }) })
    await settle()
    expect(w.findAll('[data-shell]').map((b) => b.attributes('data-shell'))).toEqual(['bash', 'sh'])
  })

  it('ouvre la session, la jambe spectateur, relaie frappes et sortie, affiche le contexte', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await w.get('[data-shell="cmd"]').trigger('click')
    await openSession(w, 'system')
    expect(bodies).toEqual([{ shell: 'cmd', context: 'system', cols: 120, rows: 30 }])

    const socket = FakeSocket.last()
    expect(socket.url).toBe(`wss://console.exemple.fr/api/v1/terminal-sessions/${SESSION}/viewer`)
    expect(socket.url).not.toContain(JWT)
    expect(socket.protocols).toEqual(['rmm.relay.v1', `rmm.bearer.${JWT}`])

    socket.open()
    await settle(2)
    expect(JSON.parse(socket.texts()[0] as string)).toMatchObject({ role: 'viewer', token: LEG_TOKEN, session_id: SESSION })
    expect(socket.frames()).toEqual([[1, '{"type":"resize","cols":120,"rows":30}']])
    expect(w.get('[data-test="terminal-title"]').text()).toBe('cmd · PC-COMPTA-01')
    expect(w.get('[data-test="terminal-context"]').text()).toBe('Contexte : SYSTEM')
    expect(w.get('[data-test="terminal-status"]').text()).toBe('Connecté')

    const term = xterm.FakeTerminal.last
    expect(term).not.toBeNull()
    socket.receive(bytes(0, 'C:\\Windows\\system32>'))
    expect(term?.written).toEqual(['C:\\Windows\\system32>'])
    term?.type('whoami\r')
    expect(socket.frames().at(-1)).toEqual([0, 'whoami\r'])
  })

  it('redimensionnement du terminal → `resize` vers le relais', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await openSession(w)
    const socket = FakeSocket.last()
    socket.open()
    xterm.FakeTerminal.last?.resize(140, 50)
    expect(socket.frames().at(-1)).toEqual([1, '{"type":"resize","cols":140,"rows":50}'])
  })

  it('fin du processus : code de sortie affiché, saisie coupée', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await openSession(w)
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(bytes(1, '{"type":"exited","exit_code":2}'))
    await settle(2)
    expect(w.get('[data-test="terminal-exited"]').text()).toBe('Le processus s’est terminé (code 2).')
    socket.receive(bytes(2, 'fin côté agent : processus terminé'))
    await settle(2)
    expect(w.get('[data-test="terminal-end"]').text()).toContain('Le processus s’est terminé (code 2).')
    expect(w.get('[data-test="terminal-status"]').text()).toBe('Session terminée')
    expect(xterm.FakeTerminal.last?.options.disableStdin).toBe(true)
    expect(w.find('[data-test="terminal-terminate"]').exists()).toBe(false)
  })

  it('machine hors ligne : 409 `machine_offline`, aucun WebSocket', async () => {
    const w = mountView(fakeApi([openRoute(() => errorBody(409, 'machine_offline'))]))
    await settle()
    await openSession(w)
    expect(w.get('[role="alert"]').text()).toBe('L’appareil est hors ligne : le terminal ne peut pas s’ouvrir.')
    expect(FakeSocket.instances).toHaveLength(0)
    expect(w.find('[data-test="terminal-setup"]').exists()).toBe(true)
  })

  it('403 : rôle sans la capacité', async () => {
    const w = mountView(fakeApi([openRoute(() => errorBody(403, 'forbidden'))]), {}, 'en')
    await settle()
    await openSession(w)
    expect(w.get('[role="alert"]').text()).toBe('Your role does not allow opening a terminal.')
  })

  it('refus de l’agent `no_interactive_session` : message clair', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await openSession(w, 'logged_on_user')
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(bytes(2, 'refusée par l\'agent : no_interactive_session'))
    await settle(2)
    expect(w.get('[data-test="terminal-end"] [data-reason]').attributes('data-reason')).toBe('noInteractiveSession')
    expect(w.get('[data-test="terminal-end"]').text()).toContain('Aucun utilisateur n’a de session ouverte')
    expect(w.get('[data-test="terminal-context"]').text()).toBe('Contexte : Utilisateur connecté')
  })

  it('coupure : se reconnecter demande un nouveau jeton de spectateur', async () => {
    const api = fakeApi([openRoute(), route('POST', `/terminal-sessions/${SESSION}/viewers`, () => json(viewerAccess('second-jeton'), 201))])
    const w = mountView(api)
    await settle()
    await openSession(w)
    FakeSocket.last().open()
    FakeSocket.last().drop(1006)
    await settle(2)
    expect(w.get('[data-test="terminal-end"]').text()).toContain('La connexion au terminal a été coupée.')
    await w.get('[data-test="terminal-rejoin"]').trigger('click')
    await settle()
    expect(api.calls('POST', `/terminal-sessions/${SESSION}/viewers`)).toHaveLength(1)
    const socket = FakeSocket.last()
    expect(FakeSocket.instances).toHaveLength(2)
    socket.open()
    expect(JSON.parse(socket.texts()[0] as string)).toMatchObject({ token: 'second-jeton' })
    // La session reconnue garde son contexte affiché.
    expect(w.get('[data-test="terminal-context"]').text()).toBe('Contexte : SYSTEM')
  })

  it('« Terminer la session » envoie la trame de fin après confirmation', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await openSession(w)
    const socket = FakeSocket.last()
    socket.open()
    await settle(2)
    await w.get('[data-test="terminal-terminate"]').trigger('click')
    await w.get('[data-test="modal-primary"]').trigger('click')
    await settle(2)
    expect(socket.frames().at(-1)?.[0]).toBe(2)
    expect(w.get('[data-test="terminal-end"] [data-reason]').attributes('data-reason')).toBe('terminated')
  })

  it('inviter un second technicien : lien avec l’identifiant de session, sans jeton', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await openSession(w)
    FakeSocket.last().open()
    await settle(2)
    await w.get('[data-test="terminal-invite"]').trigger('click')
    const link = (w.get('[data-test="invite-link"]').element as HTMLInputElement).value
    expect(link).toMatch(new RegExp(`/devices/${MACHINE_ID}/terminal\\?session=${SESSION}$`))
    expect(link).not.toContain(LEG_TOKEN)
    expect(link).not.toContain(JWT)
  })

  it('téléphone : barre sur deux lignes, effacer, copier et inviter dans « ⋯ », « Terminer » visible (#166 § 6)', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await openSession(w)
    FakeSocket.last().open()
    await settle(2)
    const toolbar = w.get('[data-test="terminal-toolbar"]')
    // Au bureau, les actions en texte ; au téléphone, masquées au profit du menu « ⋯ ».
    for (const action of ['terminal-clear', 'terminal-copy', 'terminal-invite']) {
      expect(toolbar.get(`[data-test="${action}"]`).classes()).toEqual(expect.arrayContaining(['max-sm:hidden', 'h-11', 'min-[960px]:h-9']))
    }
    const trigger = toolbar.get('[data-test="terminal-more"]')
    expect(trigger.classes()).toEqual(expect.arrayContaining(['sm:hidden!', 'size-11']))
    const terminate = toolbar.get('[data-test="terminal-terminate"]')
    expect(terminate.classes()).not.toContain('max-sm:hidden')
    expect(terminate.classes()).toContain('h-11')
    const items = toolbar.findAll('[data-menu-item]').map((b) => b.attributes('data-menu-item'))
    expect(items).toEqual(['Effacer', 'Copier', 'Inviter un technicien'])
    // L'entrée du menu fait la même chose que le bouton du bureau.
    await toolbar.get('[data-test="terminal-more-invite"]').trigger('click')
    expect((w.get('[data-test="invite-link"]').element as HTMLInputElement).value).toContain(`session=${SESSION}`)
  })

  it('technicien invité : demande son propre jeton de spectateur et rejoint la session', async () => {
    const api = fakeApi([route('POST', `/terminal-sessions/${SESSION}/viewers`, () => json(viewerAccess('jeton-invite'), 201))])
    const w = mountView(api, { joinSessionId: SESSION })
    await settle()
    expect(w.find('[data-test="terminal-setup"]').exists()).toBe(false)
    const socket = FakeSocket.last()
    socket.open()
    await settle(2)
    expect(JSON.parse(socket.texts()[0] as string)).toMatchObject({ token: 'jeton-invite' })
    expect(w.get('[data-test="terminal-title"]').text()).toBe('Session partagée · PC-COMPTA-01')
    expect(w.get('[data-test="terminal-context"]').text()).toBe('Session d’un autre technicien')
  })

  it('technicien invité, session terminée : message, retour au formulaire', async () => {
    const api = fakeApi([route('POST', `/terminal-sessions/${SESSION}/viewers`, () => errorBody(404, 'not_found'))])
    const w = mountView(api, { joinSessionId: SESSION })
    await settle()
    expect(w.get('[role="alert"]').text()).toBe('Cette session de terminal est terminée ou n’existe pas.')
    expect(FakeSocket.instances).toHaveLength(0)
  })

  it('session enregistrée (ADR 0024) : bandeau « Session enregistrée » à l’ouverture', async () => {
    const recordedRoute = route('POST', `/machines/${MACHINE_ID}/terminal-sessions`, async (request) => {
      const body = (await request.json()) as { shell: string; context: string }
      return json({ session_id: SESSION, machine_id: MACHINE_ID, shell: body.shell, context: body.context, viewer: { ...viewerAccess(), recorded: true }, recorded: true }, 201)
    })
    const w = mountView(fakeApi([recordedRoute]))
    await settle()
    expect(w.find('[data-test="terminal-recorded"]').exists()).toBe(false)
    await openSession(w)
    expect(w.get('[data-test="terminal-recorded"]').text()).toContain('Session enregistrée')
    expect(w.get('[data-test="terminal-recorded"]').text()).toContain('mots de passe compris')
  })

  it('session non enregistrée : pas de bandeau', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await openSession(w)
    expect(w.find('[data-test="terminal-recorded"]').exists()).toBe(false)
  })

  it('technicien invité : bandeau d’après le jeton de spectateur, en anglais aussi', async () => {
    const api = fakeApi([route('POST', `/terminal-sessions/${SESSION}/viewers`, () => json({ ...viewerAccess('jeton-invite'), recorded: true }, 201))])
    const w = mountView(api, { joinSessionId: SESSION }, 'en')
    await settle()
    expect(w.get('[data-test="terminal-recorded"]').text()).toContain('Recorded session')
  })

  it('quitter la page ferme la jambe sans terminer la session', async () => {
    const w = mountView(fakeApi([openRoute()]))
    await settle()
    await openSession(w)
    const socket = FakeSocket.last()
    socket.open()
    w.unmount()
    expect(socket.closedWith).toBe(1000)
    expect(socket.frames().filter(([t]) => t === 2)).toEqual([])
    expect(xterm.FakeTerminal.last?.disposed).toBe(true)
  })
})
