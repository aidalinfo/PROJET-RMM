// @vitest-environment happy-dom
// Visionneuse de bureau distant (lot 4) avec un faux WebSocket, un faux `VideoDecoder` et l'API simulée :
// ouverture (ou session rejointe), attente du consentement, encodeur affiché, image décodée, écrans,
// entrées clavier et souris, Ctrl+Alt+Suppr, bureau sécurisé, consentement redemandé en cours de
// session, presse-papiers, fins et erreurs.
import { flushPromises } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'

import DesktopView from '../../app/components/DesktopView.vue'
import { encodeVideoFrame, type VideoFrameHeader } from '../../app/utils/desktop-frames'
import type { DecoderInit, DecoderLike } from '../../app/utils/desktop-session'
import { errorBody, fakeApi, type FakeApi, json, route } from './support/fake-api'
import { bytes, FakeSocket } from './support/fake-socket'
import { missingKeys, mountWith, settle } from './support/mount'

const MACHINE_ID = 'aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa'
const SESSION = '5b1e7c1a-3f0e-4c8e-9a51-6f1d2b7c9e01'
const SPS_IDR = [0, 0, 0, 1, 0x67, 0x42, 0xe0, 0x28, 0xab, 0, 0, 0, 1, 0x65, 0x88]

const machine = {
  id: MACHINE_ID,
  agent_id: 'ab'.repeat(32),
  group_id: 'g1',
  hostname: 'PC-COMPTA-01',
  agent_version: '0.1.0',
  status: 'online',
  enrolled_at: '2026-11-01T10:00:00Z',
  os_family: 'windows',
  disabled_at: null,
}

const viewerAccess = {
  session_id: SESSION,
  token: 'jeton-de-jambe',
  expires_in_secs: 60,
  path: `/api/v1/desktop-sessions/${SESSION}/viewer`,
  subprotocol: 'rmm.relay.v1',
  relay_protocol_version: 1,
}

class FakeDecoder implements DecoderLike {
  static last: FakeDecoder | null = null
  state = 'unconfigured'
  decodeQueueSize = 0
  codec: string | null = null
  constructor(readonly init: DecoderInit) {
    FakeDecoder.last = this
  }
  configure(config: { codec: string }) {
    this.codec = config.codec
    this.state = 'configured'
  }
  decode() {}
  close() {
    this.state = 'closed'
  }
}

function openRoute(consent = 'prompt', joined = false, viewOnly = false) {
  return route('POST', `/machines/${MACHINE_ID}/desktop-sessions`, (_request, url) => json({ session_id: SESSION, machine_id: MACHINE_ID, consent_mode: consent, joined, view_only: viewOnly || url.searchParams.get('view_only') === 'true', viewer: viewerAccess }, 201))
}

const phone = { ...machine, hostname: 'PIXEL-ALICE', os_family: 'android' }

function mountView(api: FakeApi, locale: 'fr' | 'en' = 'fr', target: Record<string, unknown> = machine) {
  return mountWith(DesktopView, api, {
    machine: target,
    apiBase: 'https://console.exemple.fr/api/v1',
    getToken: async () => 'jwt-better-auth',
    createSocket: FakeSocket.create,
    createDecoder: (init: DecoderInit) => new FakeDecoder(init),
    createChunk: (init: unknown) => init,
  }, locale)
}

const header = (extra: Partial<VideoFrameHeader> = {}): VideoFrameHeader => ({ codec: 'h264', keyframe: true, screen: 0, width: 1920, height: 1080, timestampUs: 10, inputSeq: 0, ...extra })
const control = (value: unknown) => bytes(1, JSON.stringify(value))
const sentControls = (socket: FakeSocket) => socket.frames().filter(([tag]) => tag === 1).map(([, text]) => JSON.parse(text) as Record<string, unknown>)

beforeEach(() => {
  FakeSocket.reset()
  FakeDecoder.last = null
  missingKeys.length = 0
})
afterEach(() => {
  document.body.innerHTML = ''
  expect(missingKeys).toEqual([])
})

describe('DesktopView', () => {
  it('ouvre la session, attend le consentement, puis affiche l’image, l’encodeur et les mesures', async () => {
    const api = fakeApi([openRoute('prompt')])
    const w = mountView(api)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    expect(api.calls('POST', `/machines/${MACHINE_ID}/desktop-sessions`)).toHaveLength(1)
    const socket = FakeSocket.last()
    expect(socket.protocols).toEqual(['rmm.relay.v1', 'rmm.bearer.jwt-better-auth'])
    expect(w.get('[data-test="desktop-status"]').text()).toContain('accord de l’utilisateur')

    socket.open()
    await settle()
    expect(JSON.parse(socket.texts()[0] as string).role).toBe('viewer')
    // La qualité choisie part à l'ouverture.
    expect(sentControls(socket)[0]).toEqual({ type: 'quality', max_kbps: 4000, max_fps: 30 })
    expect(w.get('[data-test="desktop-status"]').text()).toContain('première image')

    socket.receive(control({ type: 'encoder', codec: 'h264', hardware: true, name: 'Intel Quick Sync' }))
    socket.receive(control({ type: 'stats', fps: 30, kbps: 2400, frames_encoded: 90, cpu_permille: 42 }))
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    await settle()
    const decoder = FakeDecoder.last as FakeDecoder
    expect(decoder.codec).toBe('avc1.42E028')
    decoder.init.output({ timestamp: 10, close: () => {} })
    await settle()
    expect(w.get('[data-test="desktop-status"]').text()).toBe('Connecté')
    expect(w.get('[data-test="desktop-encoder"]').text()).toBe('H.264 matériel (Intel Quick Sync)')
    expect(w.get('[data-test="desktop-encoder"]').attributes('data-hardware')).toBe('true')
    expect(w.get('[data-test="desktop-stats"]').text()).toContain('4.2')
  })

  it('choix de l’écran, entrées clavier et souris, Ctrl+Alt+Suppr, bureau sécurisé, presse-papiers', async () => {
    const api = fakeApi([openRoute('none', true)])
    const w = mountView(api)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    await settle()
    expect(w.find('[data-test="desktop-joined"]').exists()).toBe(true)

    socket.receive(control({
      type: 'screens',
      screens: [
        { index: 0, name: 'DISPLAY1', x: 0, y: 0, width: 1920, height: 1080, primary: true },
        { index: 1, name: 'DISPLAY2', x: 1920, y: 0, width: 1280, height: 1024, primary: false },
      ],
      selected: 0,
    }))
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    await settle()
    const select = w.get('[data-test="screen-select"]')
    expect(select.findAll('option').map((o) => o.text())).toEqual(['Écran 1 (1920×1080) · principal', 'Écran 2 (1280×1024)', 'Tous les écrans'])
    await select.setValue('all')

    const canvas = w.get('[data-test="desktop-canvas"]')
    ;(canvas.element as HTMLCanvasElement).getBoundingClientRect = () => ({ left: 0, top: 0, width: 960, height: 540, right: 960, bottom: 540, x: 0, y: 0, toJSON: () => ({}) })
    await canvas.trigger('keydown', { code: 'KeyA' })
    await canvas.trigger('keyup', { code: 'KeyA' })
    await canvas.trigger('keydown', { code: 'Unidentified;' })
    await canvas.trigger('pointerdown', { button: 2, clientX: 480, clientY: 270 })
    await canvas.trigger('wheel', { deltaX: 0, deltaY: 100, deltaMode: 0 })
    await canvas.trigger('blur')
    await w.get('[data-test="ctrl-alt-del"]').trigger('click')

    const sent = sentControls(socket).filter((c) => c.type !== 'quality' && c.type !== 'ping')
    // Numérotation à partir d'un départ aléatoire propre à ce spectateur (voir `randomSeq`), sur 32 bits.
    const first = sent[1]?.input_seq as number
    const seq = (n: number) => (first + n) >>> 0
    expect(sent).toEqual([
      { type: 'select_screen', screen: null },
      { type: 'key', code: 'KeyA', down: true, input_seq: seq(0) },
      { type: 'key', code: 'KeyA', down: false, input_seq: seq(1) },
      { type: 'pointer_button', button: 'right', down: true, x: 960, y: 540, input_seq: seq(2) },
      { type: 'wheel', dx: 0, dy: -120, input_seq: seq(3) },
      { type: 'release_all' },
      { type: 'secure_attention' },
    ])

    socket.receive(control({ type: 'desktop_changed', desktop: 'secure' }))
    socket.receive(control({ type: 'clipboard', text: 'copié sur le poste' }))
    await settle()
    expect(w.get('[data-test="secure-desktop"]').text()).toContain('UAC')
    expect(w.get('[data-test="remote-clipboard"]').text()).toContain('18 caractères')
    socket.receive(control({ type: 'desktop_changed', desktop: 'default' }))
    await settle()
    expect(w.find('[data-test="secure-desktop"]').exists()).toBe(false)
  })

  it('barre d’outils compacte : toutes les actions présentes, libellées, sur une ligne à partir de 1280 px', async () => {
    const api = fakeApi([openRoute('none', true)])
    const w = mountView(api)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(control({ type: 'encoder', codec: 'h264', hardware: false, name: 'OpenH264' }))
    socket.receive(control({ type: 'stats', fps: 30, kbps: 2400, frames_encoded: 90, cpu_permille: 42 }))
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    await settle()

    const toolbar = w.get('[data-test="desktop-toolbar"]')
    // Une seule ligne à ≥ 1280 px (xl) ; le titre se tronque au lieu de pousser les actions à la ligne.
    expect(toolbar.classes()).toContain('xl:flex-nowrap')
    expect(w.get('[data-test="desktop-title"]').classes()).toEqual(expect.arrayContaining(['min-w-0', 'truncate']))
    // La télémétrie a quitté la barre d'actions pour sa propre bande.
    const telemetry = w.get('[data-test="desktop-telemetry"]')
    expect(telemetry.find('[data-test="desktop-encoder"]').exists()).toBe(true)
    expect(telemetry.find('[data-test="desktop-stats"]').exists()).toBe(true)
    expect(toolbar.find('[data-test="desktop-encoder"]').exists()).toBe(false)

    // Aucune action perdue : chacune garde son libellé traduit (texte visible ou nom accessible).
    const label = (sel: string) => {
      const el = toolbar.get(`[data-test="${sel}"]`)
      return el.attributes('aria-label') ?? el.text()
    }
    expect(label('send-clipboard')).toBe('Envoyer le presse-papiers')
    expect(label('ctrl-alt-del')).toBe('Ctrl+Alt+Suppr')
    expect(label('fullscreen')).toBe('Plein écran')
    expect(label('leave')).toBe('Quitter')
    expect(label('terminate')).toBe('Terminer la session')
    expect(toolbar.get('[data-test="send-clipboard"]').attributes('title')).toBe('Envoyer le presse-papiers')
    expect(toolbar.find('[data-test="quality-select"]').exists()).toBe(true)

    await toolbar.get('[data-test="leave"]').trigger('click')
    await settle()
    expect(w.find('[data-test="desktop-toolbar"] [data-test="leave"]').exists()).toBe(false)
  })

  it('téléphone : actions secondaires dans « ⋯ », clavier en icône, « Terminer » visible, rien de rogné (#166 § 6)', async () => {
    const api = fakeApi([openRoute('none', true)])
    const w = mountView(api)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    await settle()

    const toolbar = w.get('[data-test="desktop-toolbar"]')
    // Le groupe d'actions passe à la ligne au téléphone au lieu d'être coupé par la carte.
    expect(w.get('[data-test="desktop-actions"]').classes()).toEqual(expect.arrayContaining(['max-sm:flex-wrap', 'max-sm:flex-auto']))
    for (const action of ['send-clipboard', 'ctrl-alt-del', 'fullscreen', 'leave']) {
      expect(toolbar.get(`[data-test="${action}"]`).classes()).toContain('max-sm:hidden')
    }
    for (const action of ['keyboard-toggle', 'terminate', 'quality-select']) {
      expect(toolbar.get(`[data-test="${action}"]`).classes()).not.toContain('max-sm:hidden')
    }
    expect(toolbar.get('[data-test="desktop-more"]').classes()).toEqual(expect.arrayContaining(['sm:hidden!', 'size-11']))
    // « Terminer la session » garde son libellé ; son icône s'efface au téléphone pour tenir sur la ligne.
    expect(toolbar.get('[data-test="terminate"]').text()).toBe('Terminer la session')
    expect(toolbar.get('[data-test="terminate"]').classes()).toContain('sm:ml-1')
    // Clavier : icône seule au téléphone, libellé gardé pour les lecteurs d'écran, 44 px de large.
    const keyboard = toolbar.get('[data-test="keyboard-toggle"]')
    expect(keyboard.classes()).toEqual(expect.arrayContaining(['h-11', 'max-sm:min-w-11']))
    expect(keyboard.get('.max-sm\\:sr-only').text()).toBe('Clavier')
    expect(toolbar.findAll('[data-menu-item]').map((b) => b.attributes('data-menu-item'))).toEqual(['Envoyer le presse-papiers', 'Ctrl+Alt+Suppr', 'Plein écran', 'Quitter'])

    // Les entrées agissent comme les boutons du bureau.
    await toolbar.get('[data-test="desktop-more-ctrl-alt-del"]').trigger('click')
    expect(sentControls(socket).at(-1)).toEqual({ type: 'secure_attention' })
    await toolbar.get('[data-test="desktop-more-leave"]').trigger('click')
    await settle()
    expect(w.find('[data-test="desktop-toolbar"] [data-test="leave"]').exists()).toBe(false)
  })

  it('téléphone, Linux : l’entrée du presse-papiers est désactivée et dit pourquoi', async () => {
    const api = fakeApi([openRoute('none', true)])
    const w = mountView(api, 'fr', { ...machine, os_family: 'linux' })
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    FakeSocket.last().open()
    await settle()
    const entry = w.get('[data-test="desktop-more-clipboard"]')
    expect(entry.attributes('disabled')).toBeDefined()
    expect(entry.text()).toBe(w.get('[data-test="send-clipboard"]').attributes('title'))
  })

  it('consentement redemandé en cours de session : bandeau, entrées retenues, puis « accepté » bref', async () => {
    const api = fakeApi([openRoute('prompt')])
    const w = mountView(api)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    await settle()
    const canvas = w.get('[data-test="desktop-canvas"]')
    ;(canvas.element as HTMLCanvasElement).getBoundingClientRect = () => ({ left: 0, top: 0, width: 960, height: 540, right: 960, bottom: 540, x: 0, y: 0, toJSON: () => ({}) })

    socket.receive(control({ type: 'consent', state: 'asking' }))
    await settle()
    expect(w.get('[data-test="consent-asking"]').text()).toContain('est consulté')
    expect(w.get('[data-test="consent-asking"]').text()).toContain('suspendus')
    expect(w.get('[data-test="desktop-status"]').text()).toContain('accord de l’utilisateur')
    expect(w.get('[data-test="ctrl-alt-del"]').attributes('disabled')).toBeDefined()
    expect(w.get('[data-test="send-clipboard"]').attributes('disabled')).toBeDefined()

    const before = sentControls(socket).filter((c) => c.type !== 'ping').length
    await canvas.trigger('keydown', { code: 'KeyA' })
    await canvas.trigger('keyup', { code: 'KeyA' })
    await canvas.trigger('pointerdown', { button: 0, clientX: 100, clientY: 100 })
    await canvas.trigger('pointermove', { clientX: 200, clientY: 200 })
    await canvas.trigger('wheel', { deltaX: 0, deltaY: 100, deltaMode: 0 })
    // Le bouton désactivé ne déclenche rien ; l'appel direct non plus (défense en profondeur).
    await w.get('[data-test="ctrl-alt-del"]').trigger('click')
    await settle()
    const during = sentControls(socket).filter((c) => c.type !== 'ping')
    expect(during.length).toBe(before)
    expect(during.some((c) => ['key', 'pointer_move', 'pointer_button', 'wheel', 'secure_attention', 'clipboard'].includes(c.type as string))).toBe(false)

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      socket.receive(control({ type: 'consent', state: 'granted' }))
      await nextTick()
      expect(w.find('[data-test="consent-asking"]').exists()).toBe(false)
      expect(w.get('[data-test="consent-granted"]').text()).toContain('a accepté')
      expect(w.get('[data-test="ctrl-alt-del"]').attributes('disabled')).toBeUndefined()
      await canvas.trigger('keydown', { code: 'KeyB' })
      expect(sentControls(socket).filter((c) => c.type === 'key')).toEqual([{ type: 'key', code: 'KeyB', down: true, input_seq: expect.any(Number) }])
      vi.advanceTimersByTime(4999)
      await nextTick()
      expect(w.find('[data-test="consent-granted"]').exists()).toBe(true)
      vi.advanceTimersByTime(1)
      await nextTick()
      expect(w.find('[data-test="consent-granted"]').exists()).toBe(false)
    } finally {
      vi.useRealTimers()
    }
  })

  it('consentement en mode « prévenir » : bandeau affiché, entrées non retenues ; en anglais', async () => {
    const api = fakeApi([openRoute('notify')])
    const w = mountView(api, 'en')
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    socket.receive(control({ type: 'consent', state: 'notified' }))
    await settle()
    expect(w.get('[data-test="consent-notified"]').text()).toContain('has been notified')
    await w.get('[data-test="desktop-canvas"]').trigger('keydown', { code: 'KeyA' })
    expect(sentControls(socket).filter((c) => c.type === 'key')).toHaveLength(1)

    // Consultation puis silence : la session se ferme, le bandeau disparaît, la fin s'explique.
    socket.receive(control({ type: 'consent', state: 'asking' }))
    await settle()
    expect(w.get('[data-test="consent-asking"]').text()).toContain('being asked')
    socket.receive(bytes(2, 'fermée par l\'agent : consent_timeout'))
    await settle()
    expect(w.find('[data-test="consent-asking"]').exists()).toBe(false)
    expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('consentTimeout')
    expect(w.get('[data-test="desktop-end"]').text()).toContain('did not answer')
  })

  it('refus de consentement : la fin est expliquée et la session peut être rouverte', async () => {
    const api = fakeApi([openRoute('prompt')])
    const w = mountView(api)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(bytes(2, 'refusée par l\'agent : consent_denied'))
    await settle()
    expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('consentDenied')
    expect(w.get('[data-test="desktop-end"]').text()).toContain('a refusé la prise en main')
    expect(w.find('[data-test="desktop-reopen"]').exists()).toBe(true)
  })

  it('téléphone Android : toucher, actions système, saisie de texte et message ; ni clavier ni Ctrl+Alt+Suppr', async () => {
    const api = fakeApi([openRoute('prompt')])
    const w = mountView(api, 'fr', phone)
    expect(w.get('[data-test="setup-consent"]').text()).toContain('accepte toujours')
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    expect(new URL(api.calls('POST', `/machines/${MACHINE_ID}/desktop-sessions`)[0]!.url).searchParams.has('view_only')).toBe(false)
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(encodeVideoFrame(header({ width: 1080, height: 2400 }), Uint8Array.from(SPS_IDR)))
    await settle()
    expect(w.find('[data-test="ctrl-alt-del"]').exists()).toBe(false)
    expect(w.find('[data-test="send-clipboard"]').exists()).toBe(false)
    expect(w.get('[data-test="mobile-back"]').attributes('aria-label')).toBe('Retour')

    const canvas = w.get('[data-test="desktop-canvas"]')
    ;(canvas.element as HTMLCanvasElement).getBoundingClientRect = () => ({ left: 0, top: 0, width: 540, height: 1200, right: 540, bottom: 1200, x: 0, y: 0, toJSON: () => ({}) })
    await canvas.trigger('keydown', { code: 'KeyA' })
    await canvas.trigger('pointerdown', { button: 2, clientX: 10, clientY: 10 })
    await canvas.trigger('pointerdown', { button: 0, clientX: 270, clientY: 600 })
    await canvas.trigger('pointerup', { button: 0, clientX: 270, clientY: 600 })
    for (const action of ['back', 'home', 'recents', 'notifications']) await w.get(`[data-test="mobile-${action}"]`).trigger('click')
    await w.get('[data-test="type-text"]').setValue('Bonjour')
    await w.get('[data-test="type-text-form"]').trigger('submit')
    await w.get('[data-test="operator-message"]').setValue('Je prends la main')
    await w.get('[data-test="message-form"]').trigger('submit')
    await settle()

    const sent = sentControls(socket).filter((c) => c.type !== 'quality' && c.type !== 'ping')
    const first = sent[0]?.input_seq as number
    const seq = (n: number) => (first + n) >>> 0
    expect(sent).toEqual([
      { type: 'pointer_button', button: 'left', down: true, x: 540, y: 1200, input_seq: seq(0) },
      { type: 'pointer_button', button: 'left', down: false, x: 540, y: 1200, input_seq: seq(1) },
      { type: 'mobile_action', action: 'back', input_seq: seq(2) },
      { type: 'mobile_action', action: 'home', input_seq: seq(3) },
      { type: 'mobile_action', action: 'recents', input_seq: seq(4) },
      { type: 'mobile_action', action: 'notifications', input_seq: seq(5) },
      { type: 'type_text', text: 'Bonjour', input_seq: seq(6) },
      { type: 'operator_message', text: 'Je prends la main' },
    ])
    expect((w.get('[data-test="type-text"]').element as HTMLInputElement).value).toBe('')
    // Texte trop long en octets : bouton inactif.
    await w.get('[data-test="type-text"]').setValue('é'.repeat(2049))
    expect(w.get('[data-test="send-text"]').attributes('disabled')).toBeDefined()
  })

  it('téléphone Android : pause demandée par l’utilisateur, puis refus et silence expliqués', async () => {
    const api = fakeApi([openRoute('prompt')])
    const w = mountView(api, 'fr', phone)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(control({ type: 'control_paused', paused: true }))
    await settle()
    expect(w.get('[data-test="control-paused"]').text()).toContain('mis le contrôle en pause')
    expect(w.get('[data-test="mobile-home"]').attributes('disabled')).toBeDefined()
    await w.get('[data-test="mobile-home"]').trigger('click')
    expect(sentControls(socket).some((c) => c.type === 'mobile_action')).toBe(false)
    socket.receive(control({ type: 'control_paused', paused: false }))
    await settle()
    expect(w.find('[data-test="control-paused"]').exists()).toBe(false)

    socket.receive(bytes(2, 'refusée par l\'agent : consent_denied'))
    await settle()
    expect(w.get('[data-test="desktop-end"]').text()).toContain('a refusé le partage de son écran')

    await w.get('[data-test="desktop-reopen"]').trigger('click')
    await settle()
    const again = FakeSocket.last()
    again.open()
    again.receive(bytes(2, 'refusée par l\'agent : consent_timeout'))
    await settle()
    expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('consentTimeout')
    expect(w.get('[data-test="desktop-end"]').text()).toContain('devant l’appareil')
  })

  it.each([
    ['fr', 'Contrôle indisponible : l’accessibilité n’est pas activée sur le téléphone.', 'Demander l’activation'],
    ['en', 'Control unavailable: accessibility is not turned on on the phone.', 'Ask to turn it on'],
  ] as const)('téléphone Android sans accessibilité (%s) : bandeau, commandes inactives, demande d’activation', async (locale, unavailable, request) => {
    const api = fakeApi([openRoute('prompt')])
    const w = mountView(api, locale, phone)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    await settle()
    expect(w.find('[data-test="control-unavailable"]').exists()).toBe(false)
    socket.receive(control({ type: 'control_available', available: false }))
    await settle()
    const banner = w.get('[data-test="control-unavailable"]')
    expect(banner.text()).toContain(unavailable)
    expect(banner.get('[data-test="request-accessibility"]').text()).toBe(request)
    expect(w.get('[data-test="mobile-home"]').attributes('disabled')).toBeDefined()
    expect(w.get('[data-test="type-text"]').attributes('disabled')).toBeDefined()
    await w.get('[data-test="mobile-home"]').trigger('click')
    await w.get('[data-test="request-accessibility"]').trigger('click')
    await settle()
    const sent = sentControls(socket).filter((c) => c.type !== 'quality' && c.type !== 'ping')
    expect(sent).toEqual([{ type: 'request_accessibility' }])
    expect(w.get('[data-test="desktop-notice"]').exists()).toBe(true)

    socket.receive(control({ type: 'control_available', available: true }))
    await settle()
    expect(w.find('[data-test="control-unavailable"]').exists()).toBe(false)
    expect(w.find('[data-test="desktop-notice"]').exists()).toBe(false)
    expect(w.get('[data-test="mobile-home"]').attributes('disabled')).toBeUndefined()
  })

  it('rejoindre d’office (session d’un agent IA) : pas de carte d’ouverture, session rejointe au montage', async () => {
    const api = fakeApi([openRoute('none', true)])
    const w = mountWith(DesktopView, api, {
      machine: phone,
      apiBase: 'https://console.exemple.fr/api/v1',
      getToken: async () => 'jwt-better-auth',
      createSocket: FakeSocket.create,
      createDecoder: (init: DecoderInit) => new FakeDecoder(init),
      createChunk: (init: unknown) => init,
      autoJoin: true,
    }, 'fr')
    expect(w.find('[data-test="desktop-setup"]').exists()).toBe(false)
    await settle()
    const calls = api.calls('POST', `/machines/${MACHINE_ID}/desktop-sessions`)
    expect(calls).toHaveLength(1)
    // Contrôle partagé par défaut : la personne peut reprendre la main.
    expect(new URL(calls[0]!.url).searchParams.get('view_only')).toBeNull()
    FakeSocket.last().open()
    await settle()
    expect(w.find('[data-test="desktop-setup"]').exists()).toBe(false)
    expect(w.get('[data-test="desktop-joined"]').exists()).toBe(true)
    expect(w.find('[data-test="desktop-view-only"]').exists()).toBe(false)
  })

  it('rejoindre d’office : un échec d’ouverture rend la carte avec l’erreur, pour réessayer', async () => {
    const api = fakeApi([route('POST', `/machines/${MACHINE_ID}/desktop-sessions`, () => errorBody(409, 'machine_offline'))])
    const w = mountWith(DesktopView, api, {
      machine,
      apiBase: 'https://console.exemple.fr/api/v1',
      getToken: async () => 'jwt-better-auth',
      createSocket: FakeSocket.create,
      autoJoin: true,
    }, 'fr')
    await settle()
    expect(w.find('[data-test="desktop-setup"]').exists()).toBe(true)
    expect(w.find('[data-test="open-desktop"]').exists()).toBe(true)
  })

  it('voir seulement : demandé à l’ouverture, badge affiché, aucune entrée ne part', async () => {
    const api = fakeApi([openRoute('prompt')])
    const w = mountView(api, 'en', phone)
    await w.get('[data-test="view-only"]').setValue(true)
    expect(w.get('[data-test="open-desktop"]').text()).toContain('View screen')
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const call = api.calls('POST', `/machines/${MACHINE_ID}/desktop-sessions`)[0]!
    expect(new URL(call.url).searchParams.get('view_only')).toBe('true')
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    await settle()
    expect(w.get('[data-test="desktop-view-only"]').text()).toContain('View only')
    const canvas = w.get('[data-test="desktop-canvas"]')
    ;(canvas.element as HTMLCanvasElement).getBoundingClientRect = () => ({ left: 0, top: 0, width: 960, height: 540, right: 960, bottom: 540, x: 0, y: 0, toJSON: () => ({}) })
    await canvas.trigger('pointerdown', { button: 0, clientX: 10, clientY: 10 })
    await w.get('[data-test="mobile-back"]').trigger('click')
    await w.get('[data-test="operator-message"]').setValue('Just watching')
    await w.get('[data-test="message-form"]').trigger('submit')
    const sent = sentControls(socket).filter((c) => c.type !== 'quality' && c.type !== 'ping')
    expect(sent).toEqual([{ type: 'operator_message', text: 'Just watching' }])
  })

  it('poste Linux (X11) : Ctrl+Alt+Suppr et presse-papiers inactifs, avec la raison en infobulle', async () => {
    const linux = { ...machine, os_family: 'linux', os_name: 'Ubuntu', agent_version: '0.3.0' }
    const api = fakeApi([openRoute('none')])
    const w = mountView(api, 'fr', linux)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    await settle()

    const cad = w.get('[data-test="ctrl-alt-del"]')
    const clip = w.get('[data-test="send-clipboard"]')
    expect(cad.attributes('aria-disabled')).toBe('true')
    expect(clip.attributes('aria-disabled')).toBe('true')
    expect(cad.attributes('title')).toBe('Ctrl+Alt+Suppr est sans effet sur un appareil Linux : la combinaison n’est pas transmise.')
    expect(clip.attributes('title')).toBe('Presse-papiers non disponible sur un appareil Linux : il n’est pas encore relayé pour les sessions Linux.')
    // Nom accessible inchangé : le bouton reste reconnaissable, l'infobulle explique.
    expect(cad.text()).toBe('Ctrl+Alt+Suppr')
    expect(clip.attributes('aria-label')).toBe('Envoyer le presse-papiers')

    const readText = vi.fn(async () => 'texte')
    Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { readText } })
    await cad.trigger('click')
    await clip.trigger('click')
    await settle()
    expect(sentControls(socket).some((c) => c.type === 'secure_attention' || c.type === 'clipboard')).toBe(false)
    expect(readText).not.toHaveBeenCalled()
    expect(w.find('[data-test="desktop-notice"]').exists()).toBe(false)
  })

  it('poste Windows : Ctrl+Alt+Suppr et presse-papiers actifs, infobulle = libellé', async () => {
    const api = fakeApi([openRoute('none')])
    const w = mountView(api, 'en')
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    FakeSocket.last().open()
    await settle()
    expect(w.get('[data-test="ctrl-alt-del"]').attributes('aria-disabled')).toBeUndefined()
    expect(w.get('[data-test="ctrl-alt-del"]').attributes('title')).toBe('Ctrl+Alt+Del')
    expect(w.get('[data-test="send-clipboard"]').attributes('aria-disabled')).toBeUndefined()
    expect(w.get('[data-test="send-clipboard"]').attributes('title')).toBe('Send clipboard')
  })

  it('poste Windows sans sas.dll (Server Core) : la réponse de l’agent désactive Ctrl+Alt+Suppr et le dit', async () => {
    const api = fakeApi([openRoute('none')])
    const w = mountView(api, 'fr')
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
    await settle()
    const unavailable = 'Ctrl+Alt+Suppr indisponible sur cet appareil : Windows sans sas.dll (Windows Server Core). La combinaison n’a pas été transmise.'

    await w.get('[data-test="ctrl-alt-del"]').trigger('click')
    await settle()
    expect(sentControls(socket).filter((c) => c.type === 'secure_attention')).toHaveLength(1)
    socket.receive(control({ type: 'secure_attention_unavailable' }))
    await settle()
    expect(w.get('[data-test="desktop-notice"]').text()).toBe(unavailable)
    const cad = w.get('[data-test="ctrl-alt-del"]')
    expect(cad.attributes('aria-disabled')).toBe('true')
    expect(cad.attributes('title')).toBe(unavailable)
    // Plus de nouvelle demande : le poste n'a pas de quoi l'envoyer.
    await cad.trigger('click')
    await settle()
    expect(sentControls(socket).filter((c) => c.type === 'secure_attention')).toHaveLength(1)
  })

  it('poste macOS : Ctrl+Alt+Suppr inactif avec la raison, presse-papiers actif', async () => {
    const mac = { ...machine, os_family: 'macos', os_name: 'macOS', agent_version: '0.2.0' }
    const w = mountView(fakeApi([openRoute('none')]), 'fr', mac)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    await settle()
    const cad = w.get('[data-test="ctrl-alt-del"]')
    expect(cad.attributes('aria-disabled')).toBe('true')
    expect(cad.attributes('title')).toBe('Ctrl+Alt+Suppr est sans effet sur un Mac : la combinaison n’est pas transmise.')
    expect(w.get('[data-test="send-clipboard"]').attributes('aria-disabled')).toBeUndefined()
    await cad.trigger('click')
    await settle()
    expect(sentControls(socket).some((c) => c.type === 'secure_attention')).toBe(false)
  })

  it('poste macOS : autorisation TCC manquante ou assistant impossible à lancer, expliqués avec quoi faire sur le poste', async () => {
    const mac = { ...machine, os_family: 'macos' }
    const frames: [string, 'fr' | 'en', string][] = [
      ['refusée par l\'agent : display_unavailable (screen_recording_denied)', 'fr', 'Enregistrement de l’écran'],
      ['refusée par l\'agent : display_unavailable (accessibility_denied)', 'en', 'Accessibility'],
      // Assistant impossible à lancer sous le compte de l'utilisateur (droits du binaire, recette M2).
      ['refusée par l\'agent : display_unavailable (helper_launch_failed)', 'fr', 'n’a pas pu lancer l’assistant de capture'],
      ['refusée par l\'agent : display_unavailable (helper_launch_failed)', 'en', 'could not start the capture helper'],
    ]
    for (const [frame, locale, cause] of frames) {
      FakeSocket.reset()
      const w = mountView(fakeApi([openRoute('none')]), locale, mac)
      await w.get('[data-test="open-desktop"]').trigger('click')
      await settle()
      FakeSocket.last().open()
      FakeSocket.last().receive(bytes(2, frame))
      await settle()
      const end = w.get('[data-test="desktop-end"]')
      expect(end.get('[data-reason]').attributes('data-reason')).toBe('displayUnavailable')
      expect(end.text()).toContain(cause)
      expect(end.text()).toContain('rmm-agent')
      w.unmount()
    }
  })

  it('agent macOS trop ancien pour le bureau distant : refus « non pris en charge » expliqué', async () => {
    const mac = { ...machine, os_family: 'macos', agent_version: '0.1.0' }
    const w = mountView(fakeApi([openRoute('none')]), 'en', mac)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    FakeSocket.last().open()
    FakeSocket.last().receive(bytes(2, 'refusée par l\'agent : unsupported'))
    await settle()
    expect(w.get('[data-test="desktop-end"]').text()).toContain('This device’s macOS agent (version 0.1.0) does not support remote desktop')
  })

  it('agent Linux trop ancien pour le bureau distant : refus « non pris en charge » expliqué, en français et en anglais', async () => {
    const linux = { ...machine, os_family: 'linux', agent_version: '0.2.0' }
    for (const [locale, expected] of [['fr', 'L’agent Linux de cet appareil (version 0.2.0) ne prend pas en charge le bureau distant'], ['en', 'This device’s Linux agent (version 0.2.0) does not support remote desktop']] as const) {
      FakeSocket.reset()
      const w = mountView(fakeApi([openRoute('none')]), locale, linux)
      await w.get('[data-test="open-desktop"]').trigger('click')
      await settle()
      const socket = FakeSocket.last()
      socket.open()
      socket.receive(bytes(2, 'refusée par l\'agent : unsupported'))
      await settle()
      expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('unsupported')
      expect(w.get('[data-test="desktop-end"]').text()).toContain(expected)
      w.unmount()
    }

    // Même refus sur un poste Windows : message général.
    FakeSocket.reset()
    const win = mountView(fakeApi([openRoute('none')]))
    await win.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    FakeSocket.last().open()
    FakeSocket.last().receive(bytes(2, 'erreur de l\'agent : bureau distant : non pris en charge par cet agent'))
    await settle()
    expect(win.get('[data-test="desktop-end"]').text()).toContain('L’agent de cet appareil ne prend pas en charge le bureau distant.')
  })

  it('affichage X11 ou Wayland inaccessible : message utile, cause précisée si transmise, repli sinon', async () => {
    const linux = { ...machine, os_family: 'linux' }
    const frames: [string, string, string | null][] = [
      ['refusée par l\'agent : display_unavailable (authorization_refused)', 'fr', 'XAUTHORITY'],
      ['refusée par l\'agent : display_unavailable (session_locked)', 'fr', 'session GNOME est verrouillée'],
      ['refusée par l\'agent : display_unavailable (compositor_refused)', 'en', 'refused access to the screen'],
      ['refusée par l\'agent : display_unavailable (pipewire_unavailable)', 'fr', 'PipeWire'],
      ['refusée par l\'agent : display_unavailable (cause_de_demain)', 'en', 'Cause not detailed'],
      ['refusée par l\'agent : display_unavailable', 'fr', null],
    ]
    for (const [frame, locale, cause] of frames) {
      FakeSocket.reset()
      const w = mountView(fakeApi([openRoute('none')]), locale as 'fr' | 'en', linux)
      await w.get('[data-test="open-desktop"]').trigger('click')
      await settle()
      FakeSocket.last().open()
      FakeSocket.last().receive(bytes(2, frame))
      await settle()
      const end = w.get('[data-test="desktop-end"]')
      expect(end.get('[data-reason]').attributes('data-reason')).toBe('displayUnavailable')
      expect(end.text()).toContain(locale === 'fr' ? 'Session graphique inaccessible' : 'Graphical session unreachable')
      if (cause) expect(end.text()).toContain(cause)
      else expect(end.text()).not.toContain('Cause')
      w.unmount()
    }
  })

  it('erreurs d’ouverture : hors ligne, IP non autorisée', async () => {
    const offline = mountView(fakeApi([route('POST', `/machines/${MACHINE_ID}/desktop-sessions`, () => errorBody(409, 'machine_offline'))]))
    await offline.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    expect(offline.text()).toContain('L’appareil est hors ligne')
    expect(FakeSocket.instances).toEqual([])

    const disabled = mountView(fakeApi([route('POST', `/machines/${MACHINE_ID}/desktop-sessions`, () => errorBody(409, 'machine_disabled'))]))
    await disabled.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    expect(disabled.text()).toContain('L’appareil est désactivé : la session ne peut pas s’ouvrir.')
    expect(disabled.text()).not.toContain('hors ligne')
    expect(FakeSocket.instances).toEqual([])

    const ip = mountView(fakeApi([route('POST', `/machines/${MACHINE_ID}/desktop-sessions`, () => errorBody(403, 'ip_not_allowed'))]), 'en')
    await ip.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    expect(ip.text()).toContain('Your IP address is not allowed')
  })
})

describe('DesktopView — la console Windows change de session (#357, ADR 0006 point 7)', () => {
  const CONSOLE_CHANGED = 'fin côté agent : la console du poste a changé de session'
  const PATH = `/machines/${MACHINE_ID}/desktop-sessions`

  // Seules l'horloge et les minuteries du composant sont simulées ; `flushPromises` passe par
  // `setImmediate`/`MessageChannel`, laissés réels.
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'Date'] })
    setVisibility('visible')
  })
  afterEach(() => {
    vi.useRealTimers()
    Reflect.deleteProperty(document, 'visibilityState')
  })

  function setVisibility(value: DocumentVisibilityState) {
    Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => value })
  }

  /** Aucune reconnexion armée, et aucune ouverture de plus même longtemps après. */
  async function expectNoReconnect(w: ReturnType<typeof mountView>, api: FakeApi) {
    expect(w.find('[data-test="desktop-reconnecting"]').exists()).toBe(false)
    expect(w.find('[data-test="desktop-reopen"]').exists()).toBe(true)
    await vi.advanceTimersByTimeAsync(10_000)
    await flush()
    expect(api.calls('POST', PATH)).toHaveLength(1)
  }

  async function flush() {
    for (let i = 0; i < 6; i++) {
      await flushPromises()
      await vi.advanceTimersByTimeAsync(0)
    }
  }

  async function live(api: FakeApi, locale: 'fr' | 'en' = 'fr', target: Record<string, unknown> = machine, viewOnly = false) {
    const w = mountView(api, locale, target)
    if (viewOnly) await w.get('[data-test="view-only"]').setValue(true)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await flush()
    FakeSocket.last().open()
    await flush()
    return w
  }

  async function end(reason: string) {
    FakeSocket.last().receive(bytes(2, reason))
    await flush()
  }

  it('dit la vraie cause, puis rouvre seule, une fois, par l’ouverture normale (consentement réappliqué)', async () => {
    const api = fakeApi([openRoute('prompt')])
    const w = await live(api)
    const first = FakeSocket.last()
    await end(CONSOLE_CHANGED)
    expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('consoleChanged')
    expect(w.get('[data-test="desktop-end"]').text()).toContain('est passé à une autre session')
    expect(w.get('[data-test="desktop-reconnecting"]').text()).toContain('Reconnexion automatique')
    expect(api.calls('POST', PATH)).toHaveLength(1)

    await vi.advanceTimersByTimeAsync(2000)
    await flush()
    // Nouvelle session demandée au serveur (donc consentement du groupe), pas l'ancienne jambe reprise.
    expect(api.calls('POST', PATH)).toHaveLength(2)
    expect(FakeSocket.last()).not.toBe(first)
    expect(w.get('[data-test="desktop-status"]').text()).toContain('accord de l’utilisateur')

    // Seconde bascule : expliquée, mais plus de reconnexion automatique.
    FakeSocket.last().open()
    await flush()
    await end(CONSOLE_CHANGED)
    expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('consoleChanged')
    expect(w.find('[data-test="desktop-reconnecting"]').exists()).toBe(false)
    await vi.advanceTimersByTimeAsync(10_000)
    await flush()
    expect(api.calls('POST', PATH)).toHaveLength(2)

    // Reprise par le technicien : une nouvelle reconnexion automatique redevient possible.
    await w.get('[data-test="desktop-reopen"]').trigger('click')
    await flush()
    FakeSocket.last().open()
    await end(CONSOLE_CHANGED)
    expect(w.find('[data-test="desktop-reconnecting"]').exists()).toBe(true)
  })

  it('en anglais, et en vue seule : le mode de la session est conservé', async () => {
    const api = fakeApi([openRoute('notify')])
    const w = await live(api, 'en', machine, true)
    await end(CONSOLE_CHANGED)
    expect(w.get('[data-test="desktop-end"]').text()).toContain('switched to another session')
    expect(w.get('[data-test="desktop-reconnecting"]').text()).toContain('Reconnecting automatically')
    await vi.advanceTimersByTimeAsync(2000)
    await flush()
    const calls = api.calls('POST', PATH)
    expect(calls).toHaveLength(2)
    expect(new URL(calls[1]!.url).searchParams.get('view_only')).toBe('true')
  })

  it.each([
    ['« Terminer » cliqué sur le poste', 'fin côté agent : fermée par l\'utilisateur du poste'],
    ['refus en cours de session', 'fin côté agent : consentement refusé par l\'utilisateur du poste'],
    ['silence en cours de session', 'fin côté agent : pas de réponse de l\'utilisateur du poste'],
    ['refus à l’ouverture', 'refusée par l\'agent : consent_denied'],
    ['silence à l’ouverture', 'refusée par l\'agent : consent_timeout'],
    ['aucune session à l’ouverture', 'refusée par l\'agent : no_interactive_session'],
    ['autre technicien', 'fermée par un spectateur'],
  ])('aucune reconnexion automatique : %s', async (_label, reason) => {
    const api = fakeApi([openRoute('prompt')])
    const w = await live(api)
    await end(reason)
    expect(w.find('[data-test="desktop-end"]').exists()).toBe(true)
    expect(w.find('[data-test="desktop-reconnecting"]').exists()).toBe(false)
    await vi.advanceTimersByTimeAsync(10_000)
    await flush()
    expect(api.calls('POST', PATH)).toHaveLength(1)
  })

  it('refus du nouvel utilisateur après la reconnexion : fin expliquée, on n’insiste pas', async () => {
    const api = fakeApi([openRoute('prompt')])
    const w = await live(api)
    await end(CONSOLE_CHANGED)
    await vi.advanceTimersByTimeAsync(2000)
    await flush()
    FakeSocket.last().open()
    await end('refusée par l\'agent : consent_denied')
    await vi.advanceTimersByTimeAsync(10_000)
    await flush()
    expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('consentDenied')
    expect(api.calls('POST', PATH)).toHaveLength(2)
  })

  it('reprise manuelle pendant l’attente : une seule ouverture ; page quittée : aucune', async () => {
    const api = fakeApi([openRoute('none')])
    const w = await live(api)
    await end(CONSOLE_CHANGED)
    await w.get('[data-test="desktop-reopen"]').trigger('click')
    await flush()
    await vi.advanceTimersByTimeAsync(10_000)
    await flush()
    expect(api.calls('POST', PATH)).toHaveLength(2)

    FakeSocket.last().open()
    await end(CONSOLE_CHANGED)
    w.unmount()
    await vi.advanceTimersByTimeAsync(10_000)
    await flush()
    expect(api.calls('POST', PATH)).toHaveLength(2)
  })

  // Issue #372 : la session créée par la réouverture automatique ne reste pas sans spectateur.
  describe('page quittée pendant la réouverture automatique', () => {
    async function reopening(joinedOnReopen = false) {
      let opened = 0
      const api = fakeApi([route('POST', PATH, () => json({ session_id: SESSION, machine_id: MACHINE_ID, consent_mode: 'prompt', joined: opened++ > 0 && joinedOnReopen, view_only: false, viewer: viewerAccess }, 201))])
      const w = await live(api)
      await end(CONSOLE_CHANGED)
      return { api, w }
    }

    const terminated = (socket: FakeSocket) => socket.frames().some(([tag]) => tag === 2)

    async function reopen() {
      await vi.advanceTimersByTimeAsync(2000)
      await flush()
    }

    it('jambe pas encore ouverte : la session est terminée dès son ouverture', async () => {
      const { w } = await reopening()
      await reopen()
      const socket = FakeSocket.last()
      w.unmount()
      expect(socket.closedWith).toBeNull()
      socket.open()
      expect(terminated(socket)).toBe(true)
      expect(socket.closedWith).toBe(1000)
    })

    it('jambe ouverte, consentement attendu : terminée tout de suite', async () => {
      const { w } = await reopening()
      await reopen()
      const socket = FakeSocket.last()
      socket.open()
      await flush()
      w.unmount()
      expect(terminated(socket)).toBe(true)
    })

    it('réponse de l’API arrivée après le départ : une jambe termine la session', async () => {
      const { api, w } = await reopening()
      // La minuterie part et la requête est en cours : la page est quittée avant sa réponse.
      vi.advanceTimersByTime(2000)
      w.unmount()
      await flush()
      expect(api.calls('POST', PATH)).toHaveLength(2)
      expect(FakeSocket.instances).toHaveLength(2)
      const socket = FakeSocket.last()
      socket.open()
      expect(terminated(socket)).toBe(true)
    })

    it('session rejointe (celle d’un collègue) : la jambe seule est fermée', async () => {
      const { w } = await reopening(true)
      await reopen()
      const socket = FakeSocket.last()
      socket.open()
      await flush()
      w.unmount()
      expect(terminated(socket)).toBe(false)
      expect(socket.closedWith).toBe(1000)
    })

    it('image déjà affichée : quitter la page ne termine pas la session', async () => {
      const { w } = await reopening()
      await reopen()
      const socket = FakeSocket.last()
      socket.open()
      socket.receive(encodeVideoFrame(header(), Uint8Array.from(SPS_IDR)))
      ;(FakeDecoder.last as FakeDecoder).init.output({ timestamp: 10, close: () => {} })
      await flush()
      w.unmount()
      expect(terminated(socket)).toBe(false)
    })
  })

  it('minuterie très en retard (veille) : pas de prise en main sans technicien présent', async () => {
    const api = fakeApi([openRoute('none')])
    const w = await live(api)
    await end(CONSOLE_CHANGED)
    vi.setSystemTime(Date.now() + 60_000)
    await vi.advanceTimersByTimeAsync(2000)
    await flush()
    expect(api.calls('POST', PATH)).toHaveLength(1)
    expect(w.find('[data-test="desktop-reconnecting"]').exists()).toBe(false)
    expect(w.find('[data-test="desktop-reopen"]').exists()).toBe(true)
  })

  it('spectateur d’une session ouverte par un collègue : cause affichée, pas de reconnexion', async () => {
    const api = fakeApi([openRoute('prompt', true)])
    const w = await live(api)
    await end(CONSOLE_CHANGED)
    expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('consoleChanged')
    await expectNoReconnect(w, api)
  })

  it('session d’un agent IA rejointe depuis l’onglet Bureau (autoJoin faux) : jamais rouverte au nom de la personne', async () => {
    const api = fakeApi([openRoute('none', true)])
    const w = await live(api)
    expect(w.props('autoJoin')).toBe(false)
    expect(w.find('[data-test="desktop-joined"]').exists()).toBe(true)
    await end(CONSOLE_CHANGED)
    await expectNoReconnect(w, api)
  })

  it('onglet masqué à l’échéance : pas de reconnexion, même une fois revenu au premier plan', async () => {
    const api = fakeApi([openRoute('none')])
    const w = await live(api)
    await end(CONSOLE_CHANGED)
    expect(w.find('[data-test="desktop-reconnecting"]').exists()).toBe(true)
    setVisibility('hidden')
    await vi.advanceTimersByTimeAsync(2000)
    await flush()
    setVisibility('visible')
    await expectNoReconnect(w, api)
  })

  it.each(['linux', 'macos', 'android', null])('poste %s : cause affichée, pas de reconnexion automatique', async (os) => {
    const api = fakeApi([openRoute('none')])
    const w = await live(api, 'fr', { ...machine, os_family: os })
    await end(CONSOLE_CHANGED)
    expect(w.get('[data-test="desktop-end"] [data-reason]').attributes('data-reason')).toBe('consoleChanged')
    await expectNoReconnect(w, api)
  })

  it.each([['fr', 'Annuler'], ['en', 'Cancel']] as const)('attente en ton neutre, annulable (%s)', async (locale, label) => {
    const api = fakeApi([openRoute('none')])
    const w = await live(api, locale)
    await end(CONSOLE_CHANGED)
    expect(w.get('[data-test="desktop-end"]').classes()).not.toContain('bg-(--err-soft)')
    const cancel = w.get('[data-test="desktop-reconnect-cancel"]')
    expect(cancel.text()).toBe(label)
    await cancel.trigger('click')
    expect(w.find('[data-test="desktop-reconnect-cancel"]').exists()).toBe(false)
    await expectNoReconnect(w, api)
  })

  it('reconnexion automatique : prend le focus depuis la page, jamais depuis un champ en cours de saisie', async () => {
    const api = fakeApi([openRoute('none')])
    const w = await live(api)
    const canvas = w.get('[data-test="desktop-canvas"]').element as HTMLElement
    const field = document.createElement('input')
    document.body.append(field)

    await end(CONSOLE_CHANGED)
    field.focus()
    await vi.advanceTimersByTimeAsync(2000)
    await flush()
    FakeSocket.last().open()
    expect(document.activeElement).toBe(field)

    // Reprise manuelle : le bureau prend le focus, comme à toute ouverture demandée.
    await end(CONSOLE_CHANGED)
    await w.get('[data-test="desktop-reopen"]').trigger('click')
    await flush()
    FakeSocket.last().open()
    expect(document.activeElement).toBe(canvas)

    await end(CONSOLE_CHANGED)
    canvas.blur()
    expect(document.activeElement).toBe(document.body)
    await vi.advanceTimersByTimeAsync(2000)
    await flush()
    FakeSocket.last().open()
    expect(document.activeElement).toBe(canvas)
  })

  it('session ouverte d’office (`autoJoin`) : jamais rouverte seule, même si elle n’a pas été rejointe', async () => {
    const api = fakeApi([openRoute('none', false)])
    const w = mountWith(DesktopView, api, {
      machine,
      apiBase: 'https://console.exemple.fr/api/v1',
      getToken: async () => 'jwt-better-auth',
      createSocket: FakeSocket.create,
      createDecoder: (init: DecoderInit) => new FakeDecoder(init),
      createChunk: (init: unknown) => init,
      autoJoin: true,
    }, 'fr')
    await flush()
    FakeSocket.last().open()
    await end(CONSOLE_CHANGED)
    expect(w.find('[data-test="desktop-reconnecting"]').exists()).toBe(false)
    await vi.advanceTimersByTimeAsync(10_000)
    await flush()
    expect(api.calls('POST', PATH)).toHaveLength(1)
  })
})

describe('DesktopView — menu « Clavier »', () => {
  async function live(target: Record<string, unknown> = machine, locale: 'fr' | 'en' = 'fr', consent = 'none') {
    const w = mountView(fakeApi([openRoute(consent)]), locale, target)
    await w.get('[data-test="open-desktop"]').trigger('click')
    await settle()
    const socket = FakeSocket.last()
    socket.open()
    await settle()
    return { w, socket }
  }
  const keys = (socket: FakeSocket) => sentControls(socket).filter((c) => c.type === 'key' || c.type === 'release_all').map((c) => (c.type === 'key' ? `${String(c.code)}${c.down ? '↓' : '↑'}` : 'release_all'))

  it('envoie un raccourci du système du poste, lettre résolue selon la disposition, puis referme le menu', async () => {
    const { w, socket } = await live()
    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    expect(w.get('[data-test="keyboard-toggle"]').attributes('aria-expanded')).toBe('true')
    const panel = w.get('[data-test="keyboard-panel"]')
    expect(panel.get('[data-test="shortcut-run"]').text()).toContain('Win + R')
    expect(panel.get('[data-test="shortcut-taskManager"]').text()).toContain('Ctrl + Maj + Échap')
    await panel.get('[data-test="keyboard-layout"]').setValue('azerty')
    await panel.get('[data-test="shortcut-undo"]').trigger('click')
    await settle()
    // AZERTY : le Z est à la place du W d'un clavier QWERTY.
    expect(keys(socket)).toEqual(['ControlLeft↓', 'KeyW↓', 'KeyW↑', 'ControlLeft↑'])
    expect(w.find('[data-test="keyboard-panel"]').exists()).toBe(false)

    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    await w.get('[data-test="shortcut-start"]').trigger('click')
    await settle()
    expect(keys(socket).slice(4)).toEqual(['MetaLeft↓', 'MetaLeft↑'])
  })

  it('compose une combinaison personnalisée', async () => {
    const { w, socket } = await live()
    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    expect(w.get('[data-test="custom-send"]').attributes('disabled')).toBeDefined()
    await w.get('[data-test="custom-mod-shift"]').trigger('click')
    await w.get('[data-test="custom-mod-ctrl"]').trigger('click')
    await w.get('[data-test="custom-key"]').setValue('code:F10')
    expect(w.get('[data-test="custom-preview"]').text()).toBe('Envoie Ctrl + Maj + F10')
    await w.get('[data-test="keyboard-custom"]').trigger('submit')
    await settle()
    expect(keys(socket)).toEqual(['ControlLeft↓', 'ShiftLeft↓', 'F10↓', 'F10↑', 'ShiftLeft↑', 'ControlLeft↑'])
  })

  it('joint le Verr. num aux chiffres du pavé, sauf après un Verr. num envoyé depuis le menu', async () => {
    const { w, socket } = await live()
    const canvas = w.get('[data-test="desktop-canvas"]')
    const stroke = async (type: 'keydown' | 'keyup', code: string, key: string, numLock: boolean) => {
      const event = new KeyboardEvent(type, { code, key, bubbles: true, cancelable: true })
      // happy-dom ignore `modifierNumLock`.
      Object.defineProperty(event, 'getModifierState', { value: (name: string) => name === 'NumLock' && numLock })
      canvas.element.dispatchEvent(event)
      await nextTick()
    }
    const states = () => sentControls(socket).filter((c) => c.type === 'key').map((c) => [c.code, c.down, c.num_lock])

    await stroke('keydown', 'Numpad7', '7', true)
    await stroke('keyup', 'Numpad7', '7', true)
    await stroke('keydown', 'Numpad1', 'End', false)
    expect(states()).toEqual([['Numpad7', true, true], ['Numpad7', false, undefined], ['Numpad1', true, false]])

    // Verr. num choisi dans le menu : le poste le garde.
    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    await w.get('[data-test="custom-key"]').setValue('code:NumLock')
    await w.get('[data-test="keyboard-custom"]').trigger('submit')
    await settle()
    await stroke('keydown', 'Numpad7', '7', true)
    expect(states().at(-1)).toEqual(['Numpad7', true, undefined])

    // Verr. num frappé au clavier : le poste suit de nouveau le technicien.
    await stroke('keydown', 'NumLock', 'NumLock', false)
    await stroke('keydown', 'Numpad7', 'Home', false)
    expect(states().slice(-2)).toEqual([['NumLock', true, undefined], ['Numpad7', true, false]])
  })

  it('maintient un modificateur sur le poste : renfoncé après la perte du focus, ignoré au clavier, relâché au second clic', async () => {
    const { w, socket } = await live()
    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    await w.get('[data-test="keyboard-held-alt"]').trigger('click')
    expect(w.get('[data-test="keyboard-held-alt"]').attributes('aria-pressed')).toBe('true')
    expect(w.find('[data-test="keyboard-held-dot"]').exists()).toBe(true)
    const canvas = w.get('[data-test="desktop-canvas"]')
    await canvas.trigger('blur')
    await canvas.trigger('keydown', { code: 'AltLeft' })
    await canvas.trigger('keyup', { code: 'AltLeft' })
    await canvas.trigger('keydown', { code: 'Tab' })
    await canvas.trigger('keyup', { code: 'Tab' })
    // Un raccourci qui contient le modificateur maintenu ne le relâche pas.
    await w.get('[data-test="shortcut-closeWindow"]').trigger('click')
    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    await w.get('[data-test="keyboard-held-alt"]').trigger('click')
    await settle()
    expect(keys(socket)).toEqual(['AltLeft↓', 'release_all', 'AltLeft↓', 'Tab↓', 'Tab↑', 'F4↓', 'F4↑', 'AltLeft↑'])
  })

  it('consentement redemandé : les modificateurs maintenus sont relâchés et le menu fermé', async () => {
    const { w, socket } = await live()
    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    await w.get('[data-test="keyboard-held-ctrl"]').trigger('click')
    socket.receive(control({ type: 'consent', state: 'asking' }))
    await settle()
    expect(keys(socket)).toEqual(['ControlLeft↓', 'release_all'])
    expect(w.find('[data-test="keyboard-panel"]').exists()).toBe(false)
    expect(w.get('[data-test="keyboard-toggle"]').attributes('disabled')).toBeDefined()
  })

  it('raccourcis propres au Mac (Cmd) et à Linux (Super), en anglais', async () => {
    const mac = await live({ ...machine, os_family: 'macos' }, 'en')
    await mac.w.get('[data-test="keyboard-toggle"]').trigger('click')
    expect(mac.w.get('[data-test="shortcut-spotlight"]').text()).toContain('Cmd + Space')
    expect(mac.w.get('[data-test="shortcut-forceQuit"]').text()).toContain('Option + Cmd + Esc')
    expect(mac.w.find('[data-test="shortcut-start"]').exists()).toBe(false)
    await mac.w.get('[data-test="keyboard-layout"]').setValue('qwerty')
    await mac.w.get('[data-test="shortcut-copy"]').trigger('click')
    await settle()
    expect(keys(mac.socket)).toEqual(['MetaLeft↓', 'KeyC↓', 'KeyC↑', 'MetaLeft↑'])
    mac.w.unmount()

    const linux = await live({ ...machine, os_family: 'linux' }, 'en')
    await linux.w.get('[data-test="keyboard-toggle"]').trigger('click')
    expect(linux.w.get('[data-test="shortcut-terminal"]').text()).toContain('Ctrl + Alt + T')
    expect(linux.w.get('[data-test="shortcut-overview"]').text()).toContain('Super')
  })

  it('Échap ou un clic à côté referme le menu ; absent sur un téléphone', async () => {
    const { w } = await live()
    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    await w.get('[data-test="keyboard-panel"]').trigger('keydown', { key: 'Escape' })
    expect(w.find('[data-test="keyboard-panel"]').exists()).toBe(false)
    await w.get('[data-test="keyboard-toggle"]').trigger('click')
    document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }))
    await settle()
    expect(w.find('[data-test="keyboard-panel"]').exists()).toBe(false)
    w.unmount()

    const android = await live(phone)
    expect(android.w.find('[data-test="keyboard-toggle"]').exists()).toBe(false)
  })
})
