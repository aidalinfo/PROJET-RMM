// Trames binaires du relais des sessions interactives (crates/server-relay/README.md ; type Rust
// `RelayFrame` de crates/protocol/src/relay.rs) : un octet de type, puis la charge utile.
//
// | Octet | Trame                                      | Sens                                   |
// |-------|--------------------------------------------|----------------------------------------|
// | 0     | données : octets du terminal (UTF-8, VT)   | frappes → agent ; sortie → navigateur  |
// | 1     | contrôle, JSON (`TerminalControl`)         | `resize` (navigateur), `exited` (agent) |
// | 2     | fin, motif en UTF-8                        | les deux sens                          |

export const FRAME_DATA = 0
export const FRAME_CONTROL = 1
export const FRAME_CLOSE = 2

/** Taille d'un terminal acceptée par le relais, en colonnes comme en lignes. */
export const MIN_TERMINAL_DIMENSION = 1
export const MAX_TERMINAL_DIMENSION = 1000

/** Messages de contrôle d'un terminal (`TerminalControl`, sérialisé avec `type` en snake_case). */
export type TerminalControl =
  | { type: 'resize'; cols: number; rows: number }
  | { type: 'exited'; exit_code: number | null }

export type RelayFrame =
  | { kind: 'data'; bytes: Uint8Array }
  /** `control` vaut `null` pour un contrôle illisible ou inconnu (ignoré, comme le fait le relais). */
  | { kind: 'control'; control: TerminalControl | null }
  | { kind: 'close'; reason: string }

export class RelayFrameError extends Error {
  constructor(readonly problem: 'empty' | 'unknownType' | 'invalidUtf8') {
    super(`trame du relais invalide : ${problem}`)
    this.name = 'RelayFrameError'
  }
}

const encoder = new TextEncoder()

function frame(tag: number, payload: Uint8Array): Uint8Array {
  const out = new Uint8Array(payload.length + 1)
  out[0] = tag
  out.set(payload, 1)
  return out
}

/** Trame de données : frappes du technicien (texte encodé en UTF-8, ou octets bruts). */
export function encodeData(input: string | Uint8Array): Uint8Array {
  return frame(FRAME_DATA, typeof input === 'string' ? encoder.encode(input) : input)
}

export function encodeControl(control: TerminalControl): Uint8Array {
  return frame(FRAME_CONTROL, encoder.encode(JSON.stringify(control)))
}

/** Taille ramenée dans les bornes du relais (1 à 1000), en entier. */
export function clampDimension(value: number): number {
  if (!Number.isFinite(value)) return MIN_TERMINAL_DIMENSION
  return Math.min(MAX_TERMINAL_DIMENSION, Math.max(MIN_TERMINAL_DIMENSION, Math.floor(value)))
}

export function encodeResize(cols: number, rows: number): Uint8Array {
  return encodeControl({ type: 'resize', cols: clampDimension(cols), rows: clampDimension(rows) })
}

/** Trame de fin envoyée par un spectateur : **termine la session pour tous** (processus tué). */
export function encodeClose(reason: string): Uint8Array {
  return frame(FRAME_CLOSE, encoder.encode(reason))
}

function parseControl(payload: Uint8Array): TerminalControl | null {
  let value: unknown
  try {
    value = JSON.parse(new TextDecoder().decode(payload))
  } catch {
    return null
  }
  if (typeof value !== 'object' || value === null) return null
  const v = value as Record<string, unknown>
  if (v.type === 'exited') {
    const code = v.exit_code
    return { type: 'exited', exit_code: typeof code === 'number' && Number.isInteger(code) ? code : null }
  }
  if (v.type === 'resize' && typeof v.cols === 'number' && typeof v.rows === 'number') {
    return { type: 'resize', cols: v.cols, rows: v.rows }
  }
  return null
}

/** Lit une trame reçue ; une trame vide, d'un type inconnu ou un motif non UTF-8 est refusé. */
export function decodeFrame(data: ArrayBuffer | ArrayBufferView): RelayFrame {
  const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array(data.buffer, data.byteOffset, data.byteLength)
  if (bytes.length === 0) throw new RelayFrameError('empty')
  const payload = bytes.subarray(1)
  switch (bytes[0]) {
    case FRAME_DATA:
      return { kind: 'data', bytes: payload }
    case FRAME_CONTROL:
      return { kind: 'control', control: parseControl(payload) }
    case FRAME_CLOSE:
      try {
        return { kind: 'close', reason: new TextDecoder('utf-8', { fatal: true }).decode(payload) }
      } catch {
        throw new RelayFrameError('invalidUtf8')
      }
    default:
      throw new RelayFrameError('unknownType')
  }
}
