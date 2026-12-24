// Bureau distant (lot 4) côté navigateur, avec un faux WebSocket et un faux `VideoDecoder` :
// ouverture de la jambe spectateur (jeton en sous-protocole, `RelayHello`), entrées numérotées, contrôles
// de l'agent, fin ; décodage H.264 qui attend l'image clé, configure le décodeur avec le codec du SPS,
// redemande une image clé sur erreur ou retard ; repli JPEG par tuiles.
import { beforeEach, describe, expect, it } from 'vitest'

import { type AgentControl, encodeVideoFrame, type VideoFrameHeader } from '../../app/utils/desktop-frames'
import {
  type CanvasLike,
  type DecoderInit,
  type DecoderLike,
  type DesktopEnd,
  DesktopRenderer,
  DesktopViewer,
  type FrameLike,
  MAX_DECODE_QUEUE,
} from '../../app/utils/desktop-session'
import { bytes, FakeSocket } from './support/fake-socket'

const SESSION = '5b1e7c1a-3f0e-4c8e-9a51-6f1d2b7c9e01'
const access = {
  session_id: SESSION,
  token: 'jeton-de-jambe',
  expires_in_secs: 60,
  path: `/api/v1/desktop-sessions/${SESSION}/viewer`,
  subprotocol: 'rmm.relay.v1',
  relay_protocol_version: 1,
}

const SPS_IDR = [0, 0, 0, 1, 0x67, 0x42, 0xe0, 0x28, 0xab, 0, 0, 0, 1, 0x68, 0xce, 0, 0, 0, 1, 0x65, 0x88]
const header = (extra: Partial<VideoFrameHeader> = {}): VideoFrameHeader => ({ codec: 'h264', keyframe: false, screen: 0, width: 1920, height: 1080, timestampUs: 1, inputSeq: 0, ...extra })

function connect(viewOnly = false) {
  const videos: [VideoFrameHeader, number[]][] = []
  const controls: AgentControl[] = []
  const ends: DesktopEnd[] = []
  let opened = 0
  const viewer = new DesktopViewer({
    apiBase: 'https://console.exemple.fr/api/v1',
    viewer: access,
    jwt: 'jwt-better-auth',
    createSocket: FakeSocket.create,
    initialSeq: 0,
    viewOnly,
    handlers: {
      onOpen: () => opened++,
      onVideo: (h, body) => videos.push([h, [...body]]),
      onControl: (c) => controls.push(c),
      onEnd: (e) => ends.push(e),
    },
  })
  return { viewer, socket: FakeSocket.last(), videos, controls, ends, opened: () => opened }
}

const sentControls = (socket: FakeSocket) => socket.frames().filter(([tag]) => tag === 1).map(([, json]) => JSON.parse(json) as Record<string, unknown>)

beforeEach(() => FakeSocket.reset())

describe('jambe spectateur du bureau', () => {
  it('s’ouvre comme le terminal : jeton en sous-protocole, RelayHello, puis entrées numérotées', () => {
    const { viewer, socket, opened } = connect()
    expect(socket.url).toBe(`wss://console.exemple.fr/api/v1/desktop-sessions/${SESSION}/viewer`)
    expect(socket.protocols).toEqual(['rmm.relay.v1', 'rmm.bearer.jwt-better-auth'])
    expect(socket.url).not.toContain('jwt')
    viewer.key('KeyA', true)
    expect(socket.sent).toEqual([])
    socket.open()
    expect(opened()).toBe(1)
    expect(JSON.parse(socket.texts()[0] as string)).toEqual({ relay_protocol_version: 1, session_id: SESSION, role: 'viewer', token: 'jeton-de-jambe' })

    const seqs: number[] = []
    viewer.onInputSent = (seq) => seqs.push(seq)
    viewer.key('KeyA', true)
    viewer.pointerMove(10, 20)
    viewer.pointerButton('right', true, 10, 20)
    viewer.wheel(0, 0)
    viewer.wheel(0, -120)
    viewer.send({ type: 'request_keyframe' })
    expect(sentControls(socket)).toEqual([
      { type: 'key', code: 'KeyA', down: true, input_seq: 1 },
      { type: 'pointer_move', x: 10, y: 20, input_seq: 2 },
      { type: 'pointer_button', button: 'right', down: true, x: 10, y: 20, input_seq: 3 },
      { type: 'wheel', dx: 0, dy: -120, input_seq: 4 },
      { type: 'request_keyframe' },
    ])
    expect(seqs).toEqual([1, 2, 3, 4])
  })

  it('numérote ses entrées à partir d’un départ aléatoire propre à chaque spectateur, sur 32 bits', () => {
    const create = (initialSeq?: number) => {
      const viewer = new DesktopViewer({
        apiBase: 'https://console.exemple.fr/api/v1',
        viewer: access,
        jwt: 'jwt-better-auth',
        createSocket: FakeSocket.create,
        initialSeq,
        handlers: { onVideo: () => {}, onEnd: () => {} },
      })
      const socket = FakeSocket.last()
      socket.open()
      const seqs: number[] = []
      viewer.onInputSent = (seq) => seqs.push(seq)
      return { viewer, seqs }
    }
    // Deux spectateurs de la même session : leurs numéros ne se recouvrent pas (départs tirés au hasard).
    const first = create()
    const second = create()
    for (const { viewer } of [first, second]) {
      viewer.pointerMove(1, 1)
      viewer.pointerMove(2, 2)
    }
    expect(first.seqs).toHaveLength(2)
    expect(first.seqs.every((s) => Number.isInteger(s) && s >= 0 && s <= 0xffffffff)).toBe(true)
    expect(first.seqs.some((s) => second.seqs.includes(s))).toBe(false)
    // Passage de 2³² − 1 à 0.
    const wrapping = create(0xfffffffe)
    wrapping.viewer.key('KeyA', true)
    wrapping.viewer.key('KeyA', false)
    expect(wrapping.seqs).toEqual([0xffffffff, 0])
  })

  it('rend les images avec leur en-tête et les contrôles de l’agent', () => {
    const { socket, videos, controls } = connect()
    socket.open()
    socket.receive(encodeVideoFrame(header({ keyframe: true, inputSeq: 5 }), Uint8Array.from([1, 2, 3])))
    socket.receive(bytes(1, JSON.stringify({ type: 'encoder', codec: 'jpeg_tiles', hardware: false, name: 'repli JPEG' })))
    socket.receive(bytes(1, JSON.stringify({ type: 'inconnu' })))
    expect(videos).toEqual([[header({ keyframe: true, inputSeq: 5 }), [1, 2, 3]]])
    expect(controls).toEqual([{ type: 'encoder', codec: 'jpeg_tiles', hardware: false, name: 'repli JPEG' }])
  })

  it('téléphone Android : actions système, texte et message numérotés et bornés en octets', () => {
    const { viewer, socket } = connect()
    socket.open()
    viewer.mobileAction('back')
    viewer.mobileAction('notifications')
    expect(viewer.typeText('Bonjour é')).toBe(true)
    // Bornes en octets UTF-8 : 2048 « é » font 4096 octets (accepté), un de plus est refusé.
    expect(viewer.typeText('é'.repeat(2048))).toBe(true)
    expect(viewer.typeText('é'.repeat(2049))).toBe(false)
    expect(viewer.typeText('')).toBe(false)
    expect(viewer.operatorMessage('Je prends la main')).toBe(true)
    expect(viewer.operatorMessage('   ')).toBe(false)
    expect(viewer.operatorMessage('a'.repeat(501))).toBe(false)
    const sent = sentControls(socket)
    expect(sent.slice(0, 3)).toEqual([
      { type: 'mobile_action', action: 'back', input_seq: 1 },
      { type: 'mobile_action', action: 'notifications', input_seq: 2 },
      { type: 'type_text', text: 'Bonjour é', input_seq: 3 },
    ])
    expect(sent.at(-1)).toEqual({ type: 'operator_message', text: 'Je prends la main' })
    expect(sent).toHaveLength(5)
  })

  it('pause demandée sur le téléphone, puis vue seule : aucune entrée, le message passe toujours', () => {
    const { viewer, socket, controls } = connect()
    socket.open()
    socket.receive(bytes(1, JSON.stringify({ type: 'control_paused', paused: true })))
    expect(controls).toEqual([{ type: 'control_paused', paused: true }])
    expect(viewer.paused).toBe(true)
    expect(viewer.inputSuspended).toBe(true)
    viewer.pointerButton('left', true, 1, 2)
    viewer.mobileAction('home')
    expect(viewer.typeText('a')).toBe(false)
    expect(sentControls(socket)).toEqual([])
    expect(viewer.operatorMessage('Dites-moi quand reprendre')).toBe(true)
    socket.receive(bytes(1, JSON.stringify({ type: 'control_paused', paused: false })))
    expect(viewer.inputSuspended).toBe(false)
    viewer.mobileAction('home')
    expect(sentControls(socket).at(-1)).toEqual({ type: 'mobile_action', action: 'home', input_seq: 1 })

    const watch = connect(true)
    watch.socket.open()
    expect(watch.viewer.inputSuspended).toBe(true)
    watch.viewer.key('KeyA', true)
    watch.viewer.pointerMove(1, 2)
    watch.viewer.send({ type: 'secure_attention' })
    watch.viewer.send({ type: 'clipboard', text: 'x' })
    expect(watch.viewer.typeText('a')).toBe(false)
    expect(watch.viewer.operatorMessage('Je regarde seulement')).toBe(true)
    watch.viewer.send({ type: 'ping', seq: 3 })
    expect(sentControls(watch.socket)).toEqual([{ type: 'operator_message', text: 'Je regarde seulement' }, { type: 'ping', seq: 3 }])
  })

  it('accessibilité désactivée sur le téléphone : aucune entrée, la demande d’activation part', () => {
    const { viewer, socket, controls } = connect()
    socket.open()
    expect(viewer.controlUnavailable).toBe(false)
    socket.receive(bytes(1, JSON.stringify({ type: 'control_available', available: false })))
    expect(controls).toEqual([{ type: 'control_available', available: false }])
    expect(viewer.controlUnavailable).toBe(true)
    expect(viewer.inputSuspended).toBe(true)
    viewer.pointerButton('left', true, 1, 2)
    viewer.mobileAction('back')
    expect(viewer.typeText('a')).toBe(false)
    expect(viewer.requestAccessibility()).toBe(true)
    expect(sentControls(socket)).toEqual([{ type: 'request_accessibility' }])
    // L'utilisateur active le service : les commandes reviennent.
    socket.receive(bytes(1, JSON.stringify({ type: 'control_available', available: true })))
    expect(viewer.inputSuspended).toBe(false)
    viewer.mobileAction('back')
    expect(sentControls(socket).at(-1)).toMatchObject({ type: 'mobile_action', action: 'back' })

    // Vue seule : la demande est sans objet.
    const watch = connect(true)
    watch.socket.open()
    expect(watch.viewer.requestAccessibility()).toBe(false)
    expect(sentControls(watch.socket)).toEqual([])
  })

  it('consentement redemandé : l’état est exposé et aucune entrée ne part pendant la consultation', () => {
    const { viewer, socket, controls } = connect()
    socket.open()
    expect(viewer.consent).toBeNull()
    expect(viewer.inputSuspended).toBe(false)
    const seqs: number[] = []
    viewer.onInputSent = (seq) => seqs.push(seq)

    socket.receive(bytes(1, JSON.stringify({ type: 'consent', state: 'asking' })))
    expect(controls).toEqual([{ type: 'consent', state: 'asking' }])
    expect(viewer.consent).toBe('asking')
    expect(viewer.inputSuspended).toBe(true)
    const before = socket.sent.length
    viewer.key('KeyA', true)
    viewer.pointerMove(10, 20)
    viewer.pointerButton('left', true, 10, 20)
    viewer.wheel(0, 120)
    viewer.send({ type: 'clipboard', text: 'secret' })
    viewer.send({ type: 'secure_attention' })
    expect(socket.sent.length).toBe(before)
    // Aucun numéro d'entrée consommé : la mesure de latence ne compte pas d'entrée fantôme.
    expect(seqs).toEqual([])
    // Les contrôles qui n'agissent pas sur le poste passent toujours.
    viewer.send({ type: 'release_all' })
    viewer.send({ type: 'request_keyframe' })
    viewer.send({ type: 'ping', seq: 7 })
    expect(sentControls(socket).slice(-3)).toEqual([{ type: 'release_all' }, { type: 'request_keyframe' }, { type: 'ping', seq: 7 }])

    socket.receive(bytes(1, JSON.stringify({ type: 'consent', state: 'granted' })))
    expect(viewer.consent).toBe('granted')
    expect(viewer.inputSuspended).toBe(false)
    viewer.key('KeyB', true)
    expect(sentControls(socket).at(-1)).toEqual({ type: 'key', code: 'KeyB', down: true, input_seq: 1 })

    // Mode « prévenir » : l'utilisateur est informé, les entrées ne sont pas suspendues.
    socket.receive(bytes(1, JSON.stringify({ type: 'consent', state: 'notified' })))
    expect(viewer.consent).toBe('notified')
    expect(viewer.inputSuspended).toBe(false)
    viewer.pointerMove(1, 2)
    expect(sentControls(socket).at(-1)).toEqual({ type: 'pointer_move', x: 1, y: 2, input_seq: 2 })

    // État inconnu : ignoré, l'état précédent reste.
    socket.receive(bytes(1, JSON.stringify({ type: 'consent', state: 'denied' })))
    expect(viewer.consent).toBe('notified')
  })

  it('consentement refusé ou sans réponse pendant la session : fin expliquée, non rejoignable', () => {
    const denied = connect()
    denied.socket.open()
    denied.socket.receive(bytes(1, JSON.stringify({ type: 'consent', state: 'asking' })))
    denied.socket.receive(bytes(2, 'refusée par l\'agent : consent_denied'))
    expect(denied.ends).toEqual([{ reason: 'consentDenied', exitCode: null, canRejoin: false }])

    const silent = connect()
    silent.socket.open()
    silent.socket.receive(bytes(1, JSON.stringify({ type: 'consent', state: 'asking' })))
    silent.socket.receive(bytes(2, 'fermée par l\'agent : consent_timeout'))
    expect(silent.ends).toEqual([{ reason: 'consentTimeout', exitCode: null, canRejoin: false }])
  })

  it('bascule de session Windows : reconnue par la trame de l’agent, ou par son refus s’il arrive avant elle (#357)', () => {
    const changed = connect()
    changed.socket.open()
    changed.socket.receive(bytes(2, 'fin côté agent : la console du poste a changé de session'))
    expect(changed.ends).toEqual([{ reason: 'consoleChanged', exitCode: null, canRejoin: false }])

    // Le refus du canal de contrôle double la trame de fin : après une image, c'est une bascule.
    const overtaken = connect()
    overtaken.socket.open()
    overtaken.socket.receive(encodeVideoFrame(header(), Uint8Array.from([1])))
    overtaken.socket.receive(bytes(2, 'refusée par l\'agent : no_interactive_session'))
    expect(overtaken.ends.map((e) => e.reason)).toEqual(['consoleChanged'])

    // Sans image reçue, la session n'a jamais commencé : pas de session à l'ouverture.
    const none = connect()
    none.socket.open()
    none.socket.receive(bytes(2, 'refusée par l\'agent : no_interactive_session'))
    expect(none.ends.map((e) => e.reason)).toEqual(['noInteractiveSession'])
  })

  it('finit sur la trame de fin du relais (consentement refusé) ou sur une image illisible', () => {
    const first = connect()
    first.socket.open()
    first.socket.receive(bytes(2, 'refusée par l\'agent : consent_denied'))
    expect(first.ends).toEqual([{ reason: 'consentDenied', exitCode: null, canRejoin: false }])

    // Affichage X11 inaccessible (agent Linux) : cause transmise si la trame la cite, sinon absente.
    const display = connect()
    display.socket.open()
    display.socket.receive(bytes(2, 'refusée par l\'agent : display_unavailable (authorization_refused)'))
    expect(display.ends).toEqual([{ reason: 'displayUnavailable', exitCode: null, canRejoin: false, cause: 'authorization_refused' }])
    const bare = connect()
    bare.socket.open()
    bare.socket.receive(bytes(2, 'refusée par l\'agent : display_unavailable'))
    expect(bare.ends).toEqual([{ reason: 'displayUnavailable', exitCode: null, canRejoin: false }])

    const second = connect()
    second.socket.open()
    second.socket.receive([0, 9, 9])
    expect(second.ends.map((e) => e.reason)).toEqual(['protocol'])
    expect(second.socket.closedWith).toBe(1002)

    const third = connect()
    third.socket.drop(1006)
    expect(third.ends.map((e) => e.reason)).toEqual(['connectFailed'])
  })

  it('« Terminer » envoie la trame de fin pour tous ; « Quitter » ferme seulement la jambe', () => {
    const a = connect()
    a.socket.open()
    a.viewer.terminate()
    expect(a.socket.frames().at(-1)?.[0]).toBe(2)
    expect(a.ends.map((e) => e.reason)).toEqual(['terminated'])
    const b = connect()
    b.socket.open()
    b.viewer.leave()
    expect(b.socket.frames()).toEqual([])
    expect(b.socket.closedWith).toBe(1000)
    expect(b.ends).toEqual([])
  })
})

// ---------------------------------------------------------------- décodage

class FakeDecoder implements DecoderLike {
  static instances: FakeDecoder[] = []
  state = 'unconfigured'
  decodeQueueSize = 0
  configs: { codec: string; optimizeForLatency?: boolean }[] = []
  chunks: { type: string; timestamp: number; data: Uint8Array }[] = []
  constructor(readonly init: DecoderInit) {
    FakeDecoder.instances.push(this)
  }
  configure(config: { codec: string; optimizeForLatency?: boolean }) {
    this.configs.push(config)
    this.state = 'configured'
  }
  decode(chunk: unknown) {
    this.chunks.push(chunk as { type: string; timestamp: number; data: Uint8Array })
  }
  close() {
    this.state = 'closed'
  }
  /** Le décodeur rend l'image de l'horodatage donné. */
  emit(timestamp: number) {
    this.init.output({ timestamp, close: () => closedFrames.push(timestamp) })
  }
}

let closedFrames: number[] = []
const draws: unknown[][] = []
const canvas: CanvasLike = {
  width: 0,
  height: 0,
  getContext: () => ({ drawImage: (...args: unknown[]) => draws.push(args) }),
}

function renderer(extra: Partial<ConstructorParameters<typeof DesktopRenderer>[0]> = {}) {
  const requested: number[] = []
  const shown: VideoFrameHeader[] = []
  const r = new DesktopRenderer({
    canvas,
    createDecoder: (init) => new FakeDecoder(init),
    createChunk: (init) => init,
    requestKeyframe: () => requested.push(1),
    onShown: (h) => shown.push(h),
    ...extra,
  })
  return { r, requested, shown }
}

describe('décodage H.264 par WebCodecs', () => {
  beforeEach(() => {
    FakeDecoder.instances = []
    closedFrames = []
    draws.length = 0
    canvas.width = 0
    canvas.height = 0
  })

  it('attend l’image clé, configure le décodeur avec le codec du SPS, puis affiche', () => {
    const { r, shown } = renderer()
    r.push(header({ timestampUs: 1 }), Uint8Array.from([0, 0, 0, 1, 0x41]))
    expect(FakeDecoder.instances).toEqual([])
    expect(r.dropped).toBe(1)

    r.push(header({ keyframe: true, timestampUs: 2, inputSeq: 4 }), Uint8Array.from(SPS_IDR))
    r.push(header({ timestampUs: 3, inputSeq: 5 }), Uint8Array.from([0, 0, 0, 1, 0x41]))
    const decoder = FakeDecoder.instances[0] as FakeDecoder
    expect(decoder.configs).toEqual([{ codec: 'avc1.42E028', optimizeForLatency: true }])
    expect(decoder.chunks.map((c) => [c.type, c.timestamp])).toEqual([
      ['key', 2],
      ['delta', 3],
    ])
    expect([canvas.width, canvas.height]).toEqual([1920, 1080])

    decoder.emit(2)
    decoder.emit(3)
    expect(draws.length).toBe(2)
    expect(closedFrames).toEqual([2, 3])
    expect(shown.map((h) => h.inputSeq)).toEqual([4, 5])
  })

  it('une erreur ou un retard du décodeur le réinitialise et redemande une image clé', () => {
    const { r, requested } = renderer()
    r.push(header({ keyframe: true, timestampUs: 1 }), Uint8Array.from(SPS_IDR))
    const first = FakeDecoder.instances[0] as FakeDecoder
    first.init.error(new Error('décodage'))
    expect(requested).toEqual([1])
    expect(first.state).toBe('closed')
    // En attendant l'image clé, les images delta sont sautées.
    r.push(header({ timestampUs: 2 }), Uint8Array.from([0, 0, 0, 1, 0x41]))
    expect(FakeDecoder.instances.length).toBe(1)
    r.push(header({ keyframe: true, timestampUs: 3 }), Uint8Array.from(SPS_IDR))
    const second = FakeDecoder.instances[1] as FakeDecoder
    expect(second.chunks.map((c) => c.type)).toEqual(['key'])

    second.decodeQueueSize = MAX_DECODE_QUEUE + 1
    r.push(header({ timestampUs: 4 }), Uint8Array.from([0, 0, 0, 1, 0x41]))
    expect(requested).toEqual([1, 1])
    expect(second.state).toBe('closed')
  })

  it('sans WebCodecs, signale que le navigateur ne sait pas décoder', () => {
    let unsupported = 0
    const { r } = renderer({ createDecoder: null, onUnsupported: () => unsupported++ })
    r.push(header({ keyframe: true }), Uint8Array.from(SPS_IDR))
    expect(unsupported).toBe(1)
  })
})

describe('repli JPEG par tuiles', () => {
  beforeEach(() => {
    draws.length = 0
    canvas.width = 0
    canvas.height = 0
  })

  it('dessine chaque tuile à sa place, dans l’ordre des images', async () => {
    const bitmaps: number[][] = []
    const closed: number[] = []
    let id = 0
    const { r, shown } = renderer({
      createBitmap: async (jpeg) => {
        bitmaps.push([...jpeg])
        const mine = ++id
        return { close: () => closed.push(mine) } satisfies FrameLike
      },
    })
    const tile = (x: number, y: number, jpeg: number[]) => {
      const out = new Uint8Array(12 + jpeg.length)
      const v = new DataView(out.buffer)
      v.setUint16(0, x, true)
      v.setUint16(2, y, true)
      v.setUint16(4, 64, true)
      v.setUint16(6, 64, true)
      v.setUint32(8, jpeg.length, true)
      out.set(jpeg, 12)
      return [...out]
    }
    const jpegHeader = (keyframe: boolean, inputSeq: number) => header({ codec: 'jpeg_tiles', keyframe, width: 128, height: 64, inputSeq })
    r.push(jpegHeader(true, 1), Uint8Array.from([2, 0, ...tile(0, 0, [1]), ...tile(64, 0, [2])]))
    r.push(jpegHeader(false, 2), Uint8Array.from([1, 0, ...tile(64, 0, [3])]))
    await new Promise((resolve) => setTimeout(resolve, 0))
    expect(bitmaps).toEqual([[1], [2], [3]])
    expect(draws.map((d) => d.slice(1))).toEqual([
      [0, 0, 64, 64],
      [64, 0, 64, 64],
      [64, 0, 64, 64],
    ])
    expect(closed).toEqual([1, 2, 3])
    expect([canvas.width, canvas.height]).toEqual([128, 64])
    expect(shown.map((h) => h.inputSeq)).toEqual([1, 2])
  })
})
