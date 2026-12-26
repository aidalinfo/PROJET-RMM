// Bureau distant côté navigateur (lot 4 ; crates/server-relay/README.md « Bureau distant »), sans Vue :
// testable avec un faux WebSocket et un faux `VideoDecoder`.
//
// - `DesktopViewer` : jambe spectateur du relais (même ouverture que le terminal : jeton Better Auth en
//   sous-protocole, `RelayHello`), entrées numérotées, contrôles de l'agent, fin. Pendant que
//   l'utilisateur du poste est consulté (consentement redemandé, `consent: asking`), aucune entrée ne
//   part : l'agent les ignore de toute façon, la console ne les envoie pas.
// - `DesktopRenderer` : décodage et affichage. H.264 par **WebCodecs** (`VideoDecoder`, flux Annex B,
//   chaîne de codec lue dans le SPS) ; repli « tuiles JPEG » par `createImageBitmap`. Rien n'est décodé
//   avant la première image clé ; une erreur du décodeur, ou un retard, le réinitialise et redemande une
//   image clé à l'agent au lieu de couper la session.
import { decodeFrame, encodeClose, type RelayFrame } from '~/utils/relay-frames'
import {
  type AgentControl,
  codecStringFromAnnexB,
  type ConsentState,
  decodeTiles,
  decodeVideoHeader,
  encodeDesktopControl,
  type MobileAction,
  type MouseButton,
  nextSeq,
  parseAgentControl,
  randomSeq,
  validOperatorMessage,
  validTypedText,
  type VideoFrameHeader,
  type ViewerControl,
  VIDEO_HEADER_LEN,
} from '~/utils/desktop-frames'
import {
  browserWebSocket,
  CLOSE_POLICY,
  CLOSE_TOO_BIG,
  type DisplayCause,
  displayCauseFromCloseFrame,
  type EndReason,
  reasonFromCloseFrame,
  type TerminalEnd,
  type ViewerAccess,
  viewerHello,
  viewerSocketUrl,
  viewerSubprotocols,
  type WebSocketFactory,
  type WebSocketLike,
} from '~/utils/terminal-session'
import { startRenewal, type LegRenewal } from '~/utils/viewer-renewal'

export type DesktopEnd = TerminalEnd

const OPEN = 1
const TERMINATE_REASON = 'fermée par le technicien'
const REJOINABLE: ReadonlySet<EndReason> = new Set<EndReason>(['slowViewer', 'disconnected', 'tooLarge', 'protocol'])
/**
 * Contrôles qui agissent sur le poste : retenus tant que l'utilisateur est consulté, que le contrôle
 * est en pause sur le téléphone, ou en vue seule (ADR 0020 ; le relais les écarte aussi).
 */
export const INPUT_CONTROLS: ReadonlySet<ViewerControl['type']> = new Set<ViewerControl['type']>(['key', 'pointer_move', 'pointer_button', 'wheel', 'clipboard', 'secure_attention', 'mobile_action', 'type_text'])

export interface DesktopHandlers {
  onOpen?: () => void
  onVideo: (header: VideoFrameHeader, body: Uint8Array) => void
  onControl?: (control: AgentControl) => void
  onEnd: (end: DesktopEnd) => void
}

export interface DesktopConnectOptions {
  apiBase: string
  viewer: ViewerAccess
  jwt: string
  /** Jeton à jour, renvoyé sur la jambe à chaque renouvellement (#99, utils/viewer-renewal.ts). */
  getToken?: () => Promise<string>
  createSocket?: WebSocketFactory
  handlers: DesktopHandlers
  /** Numéro de départ des entrées (la première porte le suivant) ; aléatoire par défaut (`randomSeq`). */
  initialSeq?: number
  /** Session en vue seule (ADR 0020) : aucune entrée ne part. */
  viewOnly?: boolean
}

/** Jambe spectateur d'une session de bureau. */
export class DesktopViewer {
  private readonly socket: WebSocketLike
  private state: 'connecting' | 'open' | 'ended' = 'connecting'
  /** Départ aléatoire propre à ce spectateur : voir `randomSeq`. */
  private seq: number
  /** Dernier état du consentement redemandé en cours de session (`null` : jamais redemandé). */
  private consentState: ConsentState | null = null
  /** Contrôle mis en pause par l'utilisateur du téléphone (`control_paused`). */
  private pausedByUser = false
  /** Contrôle impossible sur le poste (`control_available` à `false` : accessibilité désactivée). */
  private controlMissing = false
  private renewal: LegRenewal | null = null
  /** Une image a été reçue : la session avait commencé sur le poste. */
  private videoReceived = false
  /** Abandonnée avant l'ouverture de la jambe : la session est terminée dès qu'elle s'ouvre. */
  private abandoned = false
  /** Entrées envoyées : numéro → instant (mesure de latence par l'appelant). */
  onInputSent: ((seq: number) => void) | null = null

  constructor(private readonly options: DesktopConnectOptions) {
    this.seq = (options.initialSeq ?? randomSeq()) >>> 0
    const create = options.createSocket ?? browserWebSocket
    this.socket = create(viewerSocketUrl(options.apiBase, options.viewer.path), viewerSubprotocols(options.viewer, options.jwt))
    this.socket.binaryType = 'arraybuffer'
    this.socket.onopen = () => this.opened()
    this.socket.onmessage = (event) => this.received(event.data)
    this.socket.onclose = (event) => this.closed(event.code)
    this.socket.onerror = () => {
      // L'événement `close` suit toujours : la fin y est traitée.
    }
  }

  get isOpen(): boolean {
    return this.state === 'open'
  }

  /** Dernier état du consentement redemandé par l'agent (`null` : jamais redemandé). */
  get consent(): ConsentState | null {
    return this.consentState
  }

  /** L'utilisateur du téléphone a mis le contrôle en pause depuis la bulle de l'agent. */
  get paused(): boolean {
    return this.pausedByUser
  }

  /** Le téléphone ne peut pas appliquer les entrées (service d'accessibilité désactivé). */
  get controlUnavailable(): boolean {
    return this.controlMissing
  }

  /**
   * Aucune entrée ne part : utilisateur du poste consulté, contrôle en pause ou impossible sur le
   * téléphone, ou session en vue seule.
   */
  get inputSuspended(): boolean {
    return this.consentState === 'asking' || this.pausedByUser || this.controlMissing || this.options.viewOnly === true
  }

  /** Une entrée peut partir : session ouverte, utilisateur du poste pas en train d'être consulté. */
  private get acceptsInput(): boolean {
    return this.isOpen && !this.inputSuspended
  }

  /** Envoie un contrôle (ignoré hors connexion, et pour les entrées pendant la consultation). */
  send(control: ViewerControl): void {
    if (this.state !== 'open' || this.socket.readyState !== OPEN) return
    if (this.inputSuspended && INPUT_CONTROLS.has(control.type)) return
    this.socket.send(encodeDesktopControl(control))
  }

  private nextSeq(): number {
    this.seq = nextSeq(this.seq)
    this.onInputSent?.(this.seq)
    return this.seq
  }

  key(code: string, down: boolean, numLock?: boolean): void {
    if (!this.acceptsInput) return
    this.send({ type: 'key', code, down, input_seq: this.nextSeq(), ...(numLock === undefined ? {} : { num_lock: numLock }) })
  }

  pointerMove(x: number, y: number): void {
    if (!this.acceptsInput) return
    this.send({ type: 'pointer_move', x, y, input_seq: this.nextSeq() })
  }

  pointerButton(button: MouseButton, down: boolean, x: number, y: number): void {
    if (!this.acceptsInput) return
    this.send({ type: 'pointer_button', button, down, x, y, input_seq: this.nextSeq() })
  }

  wheel(dx: number, dy: number): void {
    if (!this.acceptsInput || (dx === 0 && dy === 0)) return
    this.send({ type: 'wheel', dx, dy, input_seq: this.nextSeq() })
  }

  /** Action système d'un téléphone (retour, accueil, applications récentes, notifications). */
  mobileAction(action: MobileAction): void {
    if (!this.acceptsInput) return
    this.send({ type: 'mobile_action', action, input_seq: this.nextSeq() })
  }

  /** Texte inséré dans le champ actif du téléphone ; `false` s'il n'est pas parti (borne, état). */
  typeText(text: string): boolean {
    if (!this.acceptsInput || !validTypedText(text)) return false
    this.send({ type: 'type_text', text, input_seq: this.nextSeq() })
    return true
  }

  /** Message affiché à l'utilisateur du poste (permis en vue seule et pendant une pause). */
  operatorMessage(text: string): boolean {
    if (!this.isOpen || !validOperatorMessage(text)) return false
    this.send({ type: 'operator_message', text })
    return true
  }

  /**
   * Demande à l'utilisateur du téléphone d'activer l'accessibilité : l'agent affiche l'écran qui y
   * mène. Sans objet en vue seule ; `false` si la demande n'est pas partie.
   */
  requestAccessibility(): boolean {
    if (!this.isOpen || this.options.viewOnly === true) return false
    this.send({ type: 'request_accessibility' })
    return true
  }

  /** Termine la session pour tous les techniciens (la capture s'arrête sur le poste). */
  terminate(): void {
    if (this.state === 'ended') return
    if (this.state === 'open' && this.socket.readyState === OPEN) this.socket.send(encodeClose(TERMINATE_REASON))
    this.finish('terminated')
    this.socket.close(1000)
  }

  /**
   * Comme `terminate`, même si la jambe n'est pas encore ouverte : la trame de fin ne part qu'après le
   * `RelayHello`, l'arrêt attend donc l'ouverture au lieu de fermer la socket.
   */
  abandon(): void {
    if (this.state === 'connecting') this.abandoned = true
    else this.terminate()
  }

  /** Quitte la session sans l'arrêter. */
  leave(): void {
    if (this.state === 'ended') return
    this.state = 'ended'
    this.renewal?.stop()
    this.socket.close(1000)
  }

  private opened(): void {
    if (this.state !== 'connecting') return
    this.socket.send(viewerHello(this.options.viewer))
    this.state = 'open'
    if (this.abandoned) return this.terminate()
    if (this.options.getToken) {
      this.renewal = startRenewal({ socket: this.socket, getToken: this.options.getToken, initialToken: this.options.jwt })
    }
    this.options.handlers.onOpen?.()
  }

  private received(data: unknown): void {
    if (this.state === 'ended') return
    if (!(data instanceof ArrayBuffer) && !ArrayBuffer.isView(data)) return
    const raw = data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
    let frame: RelayFrame
    try {
      frame = decodeFrame(raw)
    } catch {
      return this.protocolError()
    }
    switch (frame.kind) {
      case 'data': {
        let header: VideoFrameHeader
        try {
          header = decodeVideoHeader(frame.bytes)
        } catch {
          return this.protocolError()
        }
        this.videoReceived = true
        this.options.handlers.onVideo(header, frame.bytes.subarray(VIDEO_HEADER_LEN))
        break
      }
      case 'control': {
        // `decodeFrame` lit les contrôles du terminal : le JSON brut est relu ici.
        const control = parseAgentControl(raw.subarray(1))
        if (!control) break
        if (control.type === 'consent') this.consentState = control.state
        if (control.type === 'control_paused') this.pausedByUser = control.paused
        if (control.type === 'control_available') this.controlMissing = !control.available
        this.options.handlers.onControl?.(control)
        break
      }
      case 'close':
        this.finish(this.closeReason(frame.reason), displayCauseFromCloseFrame(frame.reason))
        this.socket.close(1000)
        break
    }
  }

  /**
   * Raison d'une trame de fin. Le refus `no_interactive_session` (canal de contrôle de l'agent) peut
   * doubler sa trame de fin : après une image, il dit que la console a changé de session.
   */
  private closeReason(text: string): EndReason {
    const reason = reasonFromCloseFrame(text)
    return reason === 'noInteractiveSession' && this.videoReceived ? 'consoleChanged' : reason
  }

  private protocolError(): void {
    this.finish('protocol')
    this.socket.close(1002)
  }

  private closed(code: number): void {
    if (this.state === 'ended') return
    if (this.state === 'connecting') return this.finish('connectFailed')
    if (code === CLOSE_POLICY) return this.finish('rejected')
    if (code === CLOSE_TOO_BIG) return this.finish('tooLarge')
    this.finish('disconnected')
  }

  private finish(reason: EndReason, cause: DisplayCause | null = null): void {
    if (this.state === 'ended') return
    this.state = 'ended'
    this.renewal?.stop()
    this.options.handlers.onEnd({ reason, exitCode: null, canRejoin: REJOINABLE.has(reason), ...(cause ? { cause } : {}) })
  }
}

export function connectDesktop(options: DesktopConnectOptions): DesktopViewer {
  return new DesktopViewer(options)
}

// ---------------------------------------------------------------- décodage et affichage

/** Image décodée (VideoFrame de WebCodecs, ou ImageBitmap). */
export interface FrameLike {
  close(): void
}

export interface DecoderLike {
  readonly state: string
  readonly decodeQueueSize: number
  configure(config: { codec: string; optimizeForLatency?: boolean }): void
  decode(chunk: unknown): void
  close(): void
}

export interface DecoderInit {
  output: (frame: FrameLike & { timestamp?: number | null }) => void
  error: (error: unknown) => void
}

export type DecoderFactory = (init: DecoderInit) => DecoderLike
export type ChunkFactory = (init: { type: 'key' | 'delta'; timestamp: number; data: Uint8Array }) => unknown
export type BitmapFactory = (jpeg: Uint8Array) => Promise<FrameLike>

export interface CanvasLike {
  width: number
  height: number
  getContext(kind: '2d'): { drawImage(image: unknown, x: number, y: number, w?: number, h?: number): void } | null
}

/** Fabriques du navigateur ; `null` sans WebCodecs (repli JPEG seulement). */
export function browserDecoder(): DecoderFactory | null {
  const Ctor = (globalThis as unknown as { VideoDecoder?: new (init: DecoderInit) => DecoderLike }).VideoDecoder
  return Ctor ? (init) => new Ctor(init) : null
}

export function browserChunk(): ChunkFactory {
  const Ctor = (globalThis as unknown as { EncodedVideoChunk?: new (init: unknown) => unknown }).EncodedVideoChunk
  return (init) => (Ctor ? new Ctor(init) : init)
}

export const browserBitmap: BitmapFactory = (jpeg) => createImageBitmap(new Blob([jpeg as BlobPart], { type: 'image/jpeg' }))

/** Codec par défaut si une image clé n'a pas de SPS lisible (profil de base contraint, niveau 4). */
export const FALLBACK_CODEC = 'avc1.42E028'

/**
 * Systèmes dont l'agent fait du bureau distant : Windows (lot 4), Linux en session X11 ou Wayland
 * GNOME / KDE Plasma (lot 9, ADR 0010 et 0025 ; une session Wayland d'un autre bureau est refusée par
 * l'agent, motif `wayland_session`) et macOS (lot 10,
 * phase 2, ADR 0019 ; autorisations TCC à accorder sur le poste) et Android (lot 13, ADR 0020 :
 * écran tactile, consentement de l'utilisateur à chaque session).
 */
export const DESKTOP_OS_FAMILIES: readonly string[] = ['windows', 'linux', 'macos', 'android']

/**
 * L'agent a annoncé ses fonctions (`MachineDto.capabilities`) et le bureau distant n'en fait pas partie
 * (agent antérieur au bureau distant de son système). Fonctions inconnues (`null`, agent pas reconnecté
 * depuis que le serveur les retient) : rien n'est retiré, l'agent refusera lui-même avec un motif
 * `unsupported` que la visionneuse explique.
 */
export function agentLacksDesktop(machine: { capabilities?: readonly string[] | null } | null | undefined): boolean {
  const announced = machine?.capabilities
  return Array.isArray(announced) && !announced.includes('desktop')
}
/** Au-delà, le décodeur a pris du retard : on le vide et on repart d'une image clé. */
export const MAX_DECODE_QUEUE = 12

export interface RendererOptions {
  canvas: CanvasLike
  createDecoder: DecoderFactory | null
  createChunk?: ChunkFactory
  createBitmap?: BitmapFactory
  /** Demande une image clé à l'agent (décodeur réinitialisé, retard). */
  requestKeyframe: () => void
  /** Image affichée (mesure de latence, cadence). */
  onShown?: (header: VideoFrameHeader) => void
  /** H.264 reçu alors que le navigateur n'a pas WebCodecs. */
  onUnsupported?: () => void
}

export class DesktopRenderer {
  private decoder: DecoderLike | null = null
  private codec: string | null = null
  private awaitingKeyframe = true
  private readonly pendingHeaders = new Map<number, VideoFrameHeader>()
  private jpegChain: Promise<void> = Promise.resolve()
  private closed = false
  /** Images sautées en attendant une image clé (tests, diagnostic). */
  dropped = 0

  constructor(private readonly options: RendererOptions) {}

  /** Image reçue du relais. */
  push(header: VideoFrameHeader, body: Uint8Array): void {
    if (this.closed) return
    if (this.awaitingKeyframe && !header.keyframe) {
      this.dropped++
      return
    }
    this.resize(header)
    if (header.codec === 'h264') this.pushH264(header, body)
    else this.pushJpeg(header, body)
  }

  close(): void {
    this.closed = true
    this.closeDecoder()
  }

  private resize(header: VideoFrameHeader): void {
    const canvas = this.options.canvas
    if (header.keyframe && (canvas.width !== header.width || canvas.height !== header.height)) {
      canvas.width = header.width
      canvas.height = header.height
    }
  }

  private pushH264(header: VideoFrameHeader, body: Uint8Array): void {
    const create = this.options.createDecoder
    if (!create) {
      this.awaitingKeyframe = true
      this.options.onUnsupported?.()
      return
    }
    if (header.keyframe) {
      const codec = codecStringFromAnnexB(body) ?? FALLBACK_CODEC
      if (!this.decoder || this.decoder.state === 'closed' || codec !== this.codec) {
        this.closeDecoder()
        this.decoder = create({
          output: (frame) => this.shown(frame),
          error: () => this.restart(),
        })
        this.decoder.configure({ codec, optimizeForLatency: true })
        this.codec = codec
      }
      this.awaitingKeyframe = false
    }
    const decoder = this.decoder
    if (!decoder) return
    if (decoder.decodeQueueSize > MAX_DECODE_QUEUE) return this.restart()
    this.pendingHeaders.set(header.timestampUs, header)
    if (this.pendingHeaders.size > 64) {
      const oldest = this.pendingHeaders.keys().next().value
      if (oldest !== undefined) this.pendingHeaders.delete(oldest)
    }
    const chunk = (this.options.createChunk ?? browserChunk())({ type: header.keyframe ? 'key' : 'delta', timestamp: header.timestampUs, data: body })
    try {
      decoder.decode(chunk)
    } catch {
      this.restart()
    }
  }

  private shown(frame: FrameLike & { timestamp?: number | null }): void {
    try {
      if (!this.closed) {
        const canvas = this.options.canvas
        canvas.getContext('2d')?.drawImage(frame, 0, 0, canvas.width, canvas.height)
        const header = frame.timestamp != null ? this.pendingHeaders.get(frame.timestamp) : undefined
        if (header) {
          this.pendingHeaders.delete(header.timestampUs)
          this.options.onShown?.(header)
        }
      }
    } finally {
      frame.close()
    }
  }

  private pushJpeg(header: VideoFrameHeader, body: Uint8Array): void {
    this.awaitingKeyframe = false
    let tiles
    try {
      tiles = decodeTiles(body, header.width, header.height)
    } catch {
      return this.restart()
    }
    const create = this.options.createBitmap ?? browserBitmap
    // Les tuiles d'une image sont dessinées dans l'ordre des images reçues.
    this.jpegChain = this.jpegChain.then(async () => {
      const ctx = this.options.canvas.getContext('2d')
      for (const tile of tiles) {
        if (this.closed) return
        const bitmap = await create(tile.jpeg)
        try {
          ctx?.drawImage(bitmap, tile.x, tile.y, tile.width, tile.height)
        } finally {
          bitmap.close()
        }
      }
      if (!this.closed) this.options.onShown?.(header)
    }).catch(() => this.restart())
  }

  /** Décodeur en erreur ou en retard : vidé, et une image clé est redemandée. */
  private restart(): void {
    if (this.closed) return
    this.closeDecoder()
    this.awaitingKeyframe = true
    this.options.requestKeyframe()
  }

  private closeDecoder(): void {
    const decoder = this.decoder
    this.decoder = null
    this.codec = null
    this.pendingHeaders.clear()
    if (decoder && decoder.state !== 'closed') {
      try {
        decoder.close()
      } catch {
        // Déjà fermé par le navigateur après une erreur : rien à libérer.
      }
    }
  }
}
