// Jambe spectateur d'un terminal interactif (lot 2 ; CDC §7.6, annexe C.6 mode B ;
// crates/server-relay/README.md « Usage côté navigateur »), sans Vue ni xterm : testable avec un faux
// WebSocket.
//
// - Le jeton Better Auth passe en **sous-protocole** `rmm.bearer.<jwt>` (un navigateur ne peut pas poser
//   d'en-tête `Authorization` sur un WebSocket) : jamais dans l'URL, jamais dans un journal.
// - À l'ouverture : le `RelayHello` en texte (jeton de jambe à usage unique), puis un `resize` qui fait
//   redessiner l'invite.
// - `terminate()` envoie la trame de fin : la session s'arrête pour tous (processus tué). `leave()` ferme
//   seulement ce WebSocket : les autres spectateurs restent.
import type { Schemas } from '@rmm/api-client'

import { clampDimension, decodeFrame, encodeClose, encodeData, encodeResize, type RelayFrame } from '~/utils/relay-frames'
import { startRenewal, type LegRenewal } from '~/utils/viewer-renewal'

export type ViewerAccess = Schemas['ViewerAccessDto']

/** Préfixe du sous-protocole qui porte le jeton Better Auth. */
export const BEARER_SUBPROTOCOL_PREFIX = 'rmm.bearer.'

/** Codes de fermeture WebSocket du relais (crates/server-relay/src/leg.rs). */
export const CLOSE_POLICY = 1008
export const CLOSE_TOO_BIG = 1009

/**
 * URL du WebSocket de la jambe spectateur : `path` (rendu par l'API, absolu sous l'origine de l'API)
 * sous la base de l'API (`…/api/v1`, éventuellement sur une autre origine que la console), en `ws(s)`.
 */
export function viewerSocketUrl(apiBase: string, path: string): string {
  const base = new URL(apiBase)
  const prefix = base.pathname.replace(/\/+$/, '').replace(/\/api\/v1$/, '')
  const url = new URL(`${prefix}${path.startsWith('/') ? path : `/${path}`}`, base.origin)
  url.protocol = url.protocol === 'http:' ? 'ws:' : 'wss:'
  url.search = ''
  url.hash = ''
  return url.toString()
}

/** Sous-protocoles offerts : celui du relais, puis le jeton Better Auth. */
export function viewerSubprotocols(viewer: ViewerAccess, jwt: string): string[] {
  return [viewer.subprotocol, `${BEARER_SUBPROTOCOL_PREFIX}${jwt}`]
}

/** Premier message, en texte : `RelayHello` de rôle `viewer`. */
export function viewerHello(viewer: ViewerAccess): string {
  return JSON.stringify({
    relay_protocol_version: viewer.relay_protocol_version,
    session_id: viewer.session_id,
    role: 'viewer',
    token: viewer.token,
  })
}

/** Pourquoi la jambe s'est terminée (clés `terminal.end.<raison>`). */
export const END_REASONS = [
  'exited',
  'terminated',
  'closedByViewer',
  'noInteractiveSession',
  'consoleChanged',
  'waylandSession',
  'displayUnavailable',
  'consentDenied',
  'consentTimeout',
  'unsupported',
  'refused',
  'agentError',
  'agentLost',
  'agentAbsent',
  'idle',
  'authExpired',
  'authRevoked',
  'maxDuration',
  'inactive',
  'slowViewer',
  'rejected',
  'tooLarge',
  'protocol',
  'disconnected',
  'connectFailed',
  'serverClosed',
] as const

export type EndReason = (typeof END_REASONS)[number]

export interface TerminalEnd {
  reason: EndReason
  /** Cause d'un `displayUnavailable`, si le relais l'a transmise. */
  cause?: DisplayCause | null
  /** Code de sortie du processus, s'il a été annoncé (`exited`). */
  exitCode: number | null
  /** La session continue peut-être côté relais : se reconnecter a un sens. */
  canRejoin: boolean
}

/** Causes d'un refus `display_unavailable` (`DisplayFailure`, crates/protocol/src/messages.rs). */
export const DISPLAY_CAUSES = [
  'display_invalid',
  'display_unreachable',
  'authorization_refused',
  'unsupported_format',
  'helper_exited',
  // Le service n'a pas pu lancer l'assistant sous le compte de l'utilisateur (droits du binaire).
  'helper_launch_failed',
  // Agent macOS : autorisation TCC manquante sur le poste (ADR 0019).
  'screen_recording_denied',
  'accessibility_denied',
  // Agent Linux, Wayland GNOME / KDE Plasma (ADR 0025).
  'compositor_refused',
  'pipewire_unavailable',
  'session_locked',
] as const
export type DisplayCause = (typeof DISPLAY_CAUSES)[number] | 'other'

/**
 * Cause d'un refus `display_unavailable`, si la trame de fin la cite (le relais peut ne citer que le
 * motif) : `null` sans cause reconnaissable, `other` pour une cause d'une version future.
 */
export function displayCauseFromCloseFrame(reason: string): DisplayCause | null {
  const r = reason.toLowerCase()
  if (!r.includes('display_unavailable')) return null
  const found = DISPLAY_CAUSES.find((c) => r.includes(c))
  if (found) return found
  // Un identifiant de plus après le motif (`cause_de_demain`) : cause inconnue de cette console.
  return /display_unavailable\W+[a-z][a-z0-9_]*/.test(r) ? 'other' : null
}

/** Motif d'une trame de fin du relais → raison (correspondance sur les fragments stables du motif). */
export function reasonFromCloseFrame(reason: string): EndReason {
  const r = reason.toLowerCase()
  if (r.includes('no_interactive_session')) return 'noInteractiveSession'
  if (r.includes('wayland_session')) return 'waylandSession'
  // Agent Linux : l'assistant n'a pas pu ouvrir l'affichage X11 ou Wayland (`ChannelRefusal::DisplayUnavailable`).
  if (r.includes('display_unavailable')) return 'displayUnavailable'
  if (r.includes('consent_denied')) return 'consentDenied'
  if (r.includes('consent_timeout')) return 'consentTimeout'
  // Refus `unsupported` (agent ancien, ou fonction absente de ce système), ou erreur `Unsupported` de
  // l'agent dont le message se termine par « non pris en charge par cet agent » (PlatformError).
  if (r.includes('unsupported') || r.includes('non pris en charge')) return 'unsupported'
  if (r.includes('refusée par l')) return 'refused'
  if (r.includes('erreur de l')) return 'agentError'
  if (r.includes('reconnectez-vous')) return 'slowViewer'
  if (r.includes('fermée par un spectateur')) return 'closedByViewer'
  if (r.includes("n'a pas rejoint")) return 'agentAbsent'
  if (r.includes("connexion de l'agent")) return 'agentLost'
  if (r.includes('aucun spectateur')) return 'idle'
  // Autorisation du technicien revérifiée pendant la session, durée maximale, inactivité (#99).
  if (r.includes('autorisation du technicien expirée')) return 'authExpired'
  if (r.includes('autorisation du technicien retirée')) return 'authRevoked'
  if (r.includes('durée maximale de session')) return 'maxDuration'
  if (r.includes('session inactive')) return 'inactive'
  // Agent Windows : la console est passée à une autre session (`ConsoleWatch::close`,
  // crates/agent-windows-host/src/platform.rs ; #357). Avant le motif général « fin côté agent ».
  if (r.includes('la console du poste a changé de session')) return 'consoleChanged'
  // Fin du processus annoncée sans `exited` préalable (code de sortie inconnu).
  if (r.includes('fin côté agent') || r.includes('processus terminé')) return 'exited'
  return 'serverClosed'
}

const REJOINABLE: ReadonlySet<EndReason> = new Set<EndReason>(['slowViewer', 'disconnected', 'tooLarge', 'protocol'])

/** Ce dont la connexion a besoin d'un WebSocket (le vrai, ou un faux dans les tests). */
export interface WebSocketLike {
  binaryType: string
  readonly readyState: number
  send(data: string | Uint8Array): void
  close(code?: number, reason?: string): void
  onopen: ((event: unknown) => void) | null
  onmessage: ((event: { data: unknown }) => void) | null
  onclose: ((event: { code: number; reason: string }) => void) | null
  onerror: ((event: unknown) => void) | null
}

export type WebSocketFactory = (url: string, protocols: string[]) => WebSocketLike

export const browserWebSocket: WebSocketFactory = (url, protocols) => new WebSocket(url, protocols) as unknown as WebSocketLike

export interface ViewerHandlers {
  onOpen?: () => void
  onData: (bytes: Uint8Array) => void
  onExited?: (exitCode: number | null) => void
  onEnd: (end: TerminalEnd) => void
}

export interface ConnectOptions {
  apiBase: string
  viewer: ViewerAccess
  jwt: string
  /** Taille du terminal, renvoyée à l'ouverture pour faire redessiner l'invite. */
  size: { cols: number; rows: number }
  /** Jeton à jour, renvoyé sur la jambe à chaque renouvellement (#99, utils/viewer-renewal.ts). */
  getToken?: () => Promise<string>
  createSocket?: WebSocketFactory
  handlers: ViewerHandlers
}

const OPEN = 1
const TERMINATE_REASON = 'fermée par le technicien'

export class TerminalViewer {
  private readonly socket: WebSocketLike
  private state: 'connecting' | 'open' | 'ended' = 'connecting'
  private exitCode: number | null = null
  private exited = false
  private size: { cols: number; rows: number }
  private lastSent: string | null = null
  private renewal: LegRenewal | null = null

  constructor(private readonly options: ConnectOptions) {
    const create = options.createSocket ?? browserWebSocket
    this.size = { cols: clampDimension(options.size.cols), rows: clampDimension(options.size.rows) }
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

  get isEnded(): boolean {
    return this.state === 'ended'
  }

  /** Frappes du technicien. */
  sendInput(text: string | Uint8Array): void {
    if (this.state !== 'open' || this.socket.readyState !== OPEN) return
    if (typeof text === 'string' && text.length === 0) return
    this.socket.send(encodeData(text))
  }

  /** Nouvelle taille ; n'envoie rien si elle n'a pas changé. */
  resize(cols: number, rows: number): void {
    this.size = { cols: clampDimension(cols), rows: clampDimension(rows) }
    if (this.state === 'open') this.sendSize()
  }

  /** Termine la session pour tous les spectateurs : le processus est tué. */
  terminate(): void {
    if (this.state === 'ended') return
    if (this.state === 'open' && this.socket.readyState === OPEN) this.socket.send(encodeClose(TERMINATE_REASON))
    this.finish('terminated')
    this.socket.close(1000)
  }

  /** Quitte la session sans l'arrêter (les autres spectateurs restent). */
  leave(): void {
    if (this.state === 'ended') return
    this.state = 'ended'
    this.renewal?.stop()
    this.socket.close(1000)
  }

  private sendSize(force = false): void {
    const key = `${this.size.cols}x${this.size.rows}`
    if (!force && key === this.lastSent) return
    if (this.socket.readyState !== OPEN) return
    this.socket.send(encodeResize(this.size.cols, this.size.rows))
    this.lastSent = key
  }

  private opened(): void {
    if (this.state !== 'connecting') return
    this.socket.send(viewerHello(this.options.viewer))
    this.state = 'open'
    if (this.options.getToken) {
      this.renewal = startRenewal({ socket: this.socket, getToken: this.options.getToken, initialToken: this.options.jwt })
    }
    this.sendSize(true)
    this.options.handlers.onOpen?.()
  }

  private received(data: unknown): void {
    if (this.state === 'ended') return
    // Le relais n'envoie que des trames binaires ; un texte est ignoré.
    if (!(data instanceof ArrayBuffer) && !ArrayBuffer.isView(data)) return
    let frame: RelayFrame
    try {
      frame = decodeFrame(data as ArrayBuffer | ArrayBufferView)
    } catch {
      this.finish('protocol')
      this.socket.close(1002)
      return
    }
    switch (frame.kind) {
      case 'data':
        this.options.handlers.onData(frame.bytes)
        break
      case 'control':
        if (frame.control?.type === 'exited') {
          this.exited = true
          this.exitCode = frame.control.exit_code
          this.options.handlers.onExited?.(this.exitCode)
        }
        break
      case 'close':
        this.finish(this.exited ? 'exited' : reasonFromCloseFrame(frame.reason))
        this.socket.close(1000)
        break
    }
  }

  private closed(code: number): void {
    if (this.state === 'ended') return
    if (this.exited) return this.finish('exited')
    if (this.state === 'connecting') return this.finish('connectFailed')
    if (code === CLOSE_POLICY) return this.finish('rejected')
    if (code === CLOSE_TOO_BIG) return this.finish('tooLarge')
    this.finish('disconnected')
  }

  private finish(reason: EndReason): void {
    if (this.state === 'ended') return
    this.state = 'ended'
    this.renewal?.stop()
    this.options.handlers.onEnd({ reason, exitCode: this.exitCode, canRejoin: REJOINABLE.has(reason) })
  }
}

/** Ouvre la jambe spectateur. */
export function connectViewer(options: ConnectOptions): TerminalViewer {
  return new TerminalViewer(options)
}

/** Erreur d'ouverture d'une session ou d'ajout d'un spectateur → clé `terminal.errors.<clé>`. */
export const OPEN_ERROR_KEYS = ['offline', 'disabled', 'forbidden', 'ipNotAllowed', 'notFound', 'sessionGone', 'busy', 'invalid', 'aiSessionOpen', 'generic'] as const
export type OpenErrorKey = (typeof OPEN_ERROR_KEYS)[number]

export function openErrorKey(status: number | undefined, code: string | undefined, joining = false): OpenErrorKey {
  // Machine désactivée (409 `machine_disabled`) : à distinguer de « hors ligne », même statut HTTP.
  if (code === 'machine_disabled') return 'disabled'
  // Session de dépannage d'un agent IA ouverte pour la personne (409, issue #49).
  if (code === 'ai_session_open') return 'aiSessionOpen'
  if (code === 'machine_offline' || status === 409) return 'offline'
  if (code === 'ip_not_allowed') return 'ipNotAllowed'
  if (status === 403 || code === 'forbidden') return 'forbidden'
  if (status === 404 || code === 'not_found') return joining ? 'sessionGone' : 'notFound'
  if (status === 503 || code === 'relay_busy') return 'busy'
  if (status === 400 || code === 'invalid') return 'invalid'
  return 'generic'
}

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

/** Identifiant de session lu dans le lien d'invitation (`?session=`) : un UUID, sinon rien. */
export function sessionIdFromQuery(value: unknown): string | null {
  const text = Array.isArray(value) ? value[0] : value
  return typeof text === 'string' && UUID.test(text) ? text.toLowerCase() : null
}

/**
 * Lien d'invitation d'un second technicien : la page du terminal de la machine avec **l'identifiant de
 * la session seulement** (ce n'est pas un porteur). Le technicien invité demande lui-même son jeton de
 * spectateur (`POST /terminal-sessions/{id}/viewers`) avec sa propre identité, sa propre organisation et
 * sa propre capacité « ouvrir un terminal ».
 */
export function inviteLink(origin: string, machineId: string, sessionId: string): string {
  const url = new URL(`/devices/${encodeURIComponent(machineId)}/terminal`, origin)
  url.searchParams.set('session', sessionId)
  return url.toString()
}
