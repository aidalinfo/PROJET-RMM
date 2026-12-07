// Enregistrement d'une session terminal (ADR 0024) : lecture du flux `GET /terminal-recordings/{id}/events`
// et préparation de la relecture. Logique pure, sans Vue ni xterm (testée par tests/unit/terminal-recording.spec.ts).
//
// Format (lignes JSON, une par ligne) : un en-tête `{format:"rmm-terminal-recording",version:1,time_unit:"ms",
// data_encoding:"base64",width,height,opened_at,…}`, puis des événements `[t_ms, code, …]` :
// `o` sortie (base64), `i` saisie (base64 + utilisateur), `r` redimensionnement (`COLSxROWS`), `x` fin du
// processus (code ou null), `m` repère de troncature (`output_limit`, `input_limit`, `dropped`).

export interface RecordingHeader {
  format: string
  version: number
  width: number
  height: number
  /** Ouverture, secondes Unix. */
  opened_at: number
  closed_at: number | null
  shell?: string
  context?: string
  opened_by?: string
  truncated: boolean
}

export type RecordingEvent =
  | { t: number; kind: 'o'; data: Uint8Array }
  | { t: number; kind: 'i'; data: Uint8Array; user: string }
  | { t: number; kind: 'r'; cols: number; rows: number }
  | { t: number; kind: 'x'; exitCode: number | null }
  | { t: number; kind: 'm'; marker: string }

export interface ParsedRecording {
  header: RecordingHeader | null
  events: RecordingEvent[]
  /** Lignes illisibles ignorées (le reste est rejoué). */
  invalid: number
}

/** Décode du base64 standard en octets (les octets du terminal ne sont pas forcément de l'UTF-8). */
export function base64ToBytes(value: string): Uint8Array {
  const binary = atob(value)
  const out = new Uint8Array(binary.length)
  for (let i = 0; i < binary.length; i++) out[i] = binary.charCodeAt(i)
  return out
}

function isNumber(v: unknown): v is number {
  return typeof v === 'number' && Number.isFinite(v)
}

function toEvent(raw: unknown): RecordingEvent | null {
  if (!Array.isArray(raw) || raw.length < 3 || !isNumber(raw[0]) || typeof raw[1] !== 'string') return null
  const t = raw[0]
  const payload = raw[2]
  try {
    switch (raw[1]) {
      case 'o':
        return typeof payload === 'string' ? { t, kind: 'o', data: base64ToBytes(payload) } : null
      case 'i':
        return typeof payload === 'string' ? { t, kind: 'i', data: base64ToBytes(payload), user: typeof raw[3] === 'string' ? raw[3] : '' } : null
      case 'r': {
        const m = typeof payload === 'string' ? /^(\d+)x(\d+)$/.exec(payload) : null
        return m ? { t, kind: 'r', cols: Number(m[1]), rows: Number(m[2]) } : null
      }
      case 'x':
        return { t, kind: 'x', exitCode: isNumber(payload) ? payload : null }
      case 'm':
        return typeof payload === 'string' ? { t, kind: 'm', marker: payload } : null
      default:
        return null
    }
  } catch {
    // base64 invalide : l'événement est ignoré, compté comme illisible.
    return null
  }
}

/** Lit le flux NDJSON : en-tête (première ligne objet), puis événements dans l'ordre du temps. */
export function parseRecording(text: string): ParsedRecording {
  let header: RecordingHeader | null = null
  const events: RecordingEvent[] = []
  let invalid = 0
  for (const line of text.split('\n')) {
    if (!line.trim()) continue
    let raw: unknown
    try {
      raw = JSON.parse(line)
    } catch {
      invalid++
      continue
    }
    if (raw && typeof raw === 'object' && !Array.isArray(raw)) {
      if (!header) {
        const h = raw as Record<string, unknown>
        header = {
          format: String(h.format ?? ''),
          version: isNumber(h.version) ? h.version : 0,
          width: isNumber(h.width) && h.width > 0 ? h.width : 80,
          height: isNumber(h.height) && h.height > 0 ? h.height : 24,
          opened_at: isNumber(h.opened_at) ? h.opened_at : 0,
          closed_at: isNumber(h.closed_at) ? h.closed_at : null,
          shell: typeof h.shell === 'string' ? h.shell : undefined,
          context: typeof h.context === 'string' ? h.context : undefined,
          opened_by: typeof h.opened_by === 'string' ? h.opened_by : undefined,
          truncated: h.truncated === true,
        }
      } else invalid++
      continue
    }
    const event = toEvent(raw)
    if (event) events.push(event)
    else invalid++
  }
  // Tri stable par temps : les lots sont déjà dans l'ordre, le tri ne fait que garantir la relecture.
  events.sort((a, b) => a.t - b.t)
  return { header, events, invalid }
}

/** Durée de l'enregistrement : temps du dernier événement, en ms. */
export function recordingDuration(events: readonly RecordingEvent[]): number {
  return events.length ? (events[events.length - 1] as RecordingEvent).t : 0
}

/** Format `m:ss` (ou `h:mm:ss`) d'une durée en ms. */
export function formatClock(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000))
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  const ss = String(s).padStart(2, '0')
  return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${ss}` : `${m}:${ss}`
}

const ESCAPES: Record<string, string> = { A: '↑', B: '↓', C: '→', D: '←', H: '⇱', F: '⇲' }

/**
 * Rend visibles les caractères de contrôle d'une saisie : `^C`, `⌫` (effacement), `⇥` (tabulation), flèches
 * pour les séquences d'échappement du curseur, `⎋` pour toute autre séquence, `^X` pour les autres contrôles.
 * Les retours arrière ne sont pas appliqués : la ligne montre ce qui a été frappé, touche par touche.
 */
export function visibleInput(text: string): string {
  let out = ''
  for (let i = 0; i < text.length; i++) {
    const ch = text[i] as string
    const code = ch.charCodeAt(0)
    if (ch === '\x1b') {
      // CSI (`ESC [ … lettre`) ou SS3 (`ESC O lettre`) : une touche spéciale.
      const csi = /^\x1b[[O][0-9;]*([A-Za-z~])/.exec(text.slice(i))
      if (csi) {
        out += ESCAPES[csi[1] as string] ?? '⎋'
        i += csi[0].length - 1
      } else out += '⎋'
    } else if (code === 0x7f || code === 0x08) out += '⌫'
    else if (code === 0x09) out += '⇥'
    else if (code < 0x20) out += `^${String.fromCharCode(code + 64)}`
    else out += ch
  }
  return out
}

/** Ligne tapée par un utilisateur. */
export interface TypedLine {
  user: string
  /** Temps de la première frappe de la ligne, ms depuis l'ouverture. */
  t: number
  /** Texte frappé, contrôles rendus visibles (`visibleInput`). */
  text: string
}

/**
 * Lignes tapées, par utilisateur, dans l'ordre chronologique : les saisies de chaque utilisateur sont
 * décodées (UTF-8, en flux) puis coupées à chaque `\r` ou `\n` (Entrée). Une frappe d'Entrée seule ne
 * produit pas de ligne. Les retours arrière et l'édition de ligne ne sont pas rejoués.
 */
export function typedLines(events: readonly RecordingEvent[]): TypedLine[] {
  const pending = new Map<string, { t: number; text: string; decoder: TextDecoder }>()
  const lines: TypedLine[] = []
  const flush = (user: string) => {
    const p = pending.get(user)
    if (p && p.text) lines.push({ user, t: p.t, text: visibleInput(p.text) })
    if (p) p.text = ''
  }
  for (const e of events) {
    if (e.kind !== 'i') continue
    let p = pending.get(e.user)
    if (!p) {
      p = { t: e.t, text: '', decoder: new TextDecoder() }
      pending.set(e.user, p)
    }
    for (const ch of p.decoder.decode(e.data, { stream: true })) {
      if (ch === '\r' || ch === '\n') {
        flush(e.user)
        continue
      }
      if (!p.text) p.t = e.t
      p.text += ch
    }
  }
  for (const user of pending.keys()) flush(user)
  return lines.sort((a, b) => a.t - b.t)
}
