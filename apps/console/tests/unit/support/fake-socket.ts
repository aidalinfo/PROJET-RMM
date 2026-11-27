// Faux WebSocket pour la jambe spectateur du relais : enregistre l'URL, les sous-protocoles et ce qui
// est envoyé ; le test pilote l'ouverture, les trames reçues et la fermeture.
import type { WebSocketLike } from '../../../app/utils/terminal-session'

export class FakeSocket implements WebSocketLike {
  static instances: FakeSocket[] = []
  binaryType = 'blob'
  readyState = 0
  sent: (string | Uint8Array)[] = []
  closedWith: number | null = null
  onopen: WebSocketLike['onopen'] = null
  onmessage: WebSocketLike['onmessage'] = null
  onclose: WebSocketLike['onclose'] = null
  onerror: WebSocketLike['onerror'] = null

  constructor(
    readonly url: string,
    readonly protocols: string[],
  ) {
    FakeSocket.instances.push(this)
  }

  static create = (url: string, protocols: string[]): FakeSocket => new FakeSocket(url, protocols)

  static reset() {
    FakeSocket.instances = []
  }

  static last(): FakeSocket {
    const socket = FakeSocket.instances[FakeSocket.instances.length - 1]
    if (!socket) throw new Error('aucun WebSocket ouvert')
    return socket
  }

  send(data: string | Uint8Array) {
    if (this.readyState !== 1) throw new Error('envoi sur un WebSocket non ouvert')
    this.sent.push(typeof data === 'string' ? data : new Uint8Array(data))
  }

  close(code = 1000) {
    if (this.readyState === 3) return
    this.closedWith = code
    this.readyState = 3
  }

  // Pilotage par le test.
  open() {
    this.readyState = 1
    this.onopen?.({})
  }

  receive(bytes: number[] | Uint8Array) {
    const data = Uint8Array.from(bytes)
    this.onmessage?.({ data: data.buffer })
  }

  receiveText(text: string) {
    this.onmessage?.({ data: text })
  }

  /** Fermeture venue du serveur ou du réseau. */
  drop(code: number, reason = '') {
    this.readyState = 3
    this.onclose?.({ code, reason })
  }

  /** Trames binaires envoyées : [type, charge utile décodée en texte]. */
  frames(): [number, string][] {
    return this.sent.filter((s): s is Uint8Array => typeof s !== 'string').map((b) => [b[0] as number, new TextDecoder().decode(b.subarray(1))])
  }

  texts(): string[] {
    return this.sent.filter((s): s is string => typeof s === 'string')
  }
}

export const bytes = (tag: number, text: string): number[] => [tag, ...new TextEncoder().encode(text)]
