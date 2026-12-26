// Canal de bureau distant (lot 4) : miroir TypeScript de `crates/protocol/src/desktop.rs`, sans Vue ni
// DOM, testable seul.
//
// - Trame de données du relais (octet 0) : en-tête vidéo de 24 octets, petit-boutiste, puis le corps
//   (H.264 en flux Annex B, ou tuiles JPEG du repli sans encodeur vidéo).
// - Trame de contrôle (octet 1) : `DesktopControl` en JSON, `type` en snake_case.
//
// | Octets | Champ                                                                 |
// |--------|-----------------------------------------------------------------------|
// | 0      | version (1)                                                           |
// | 1      | codec : 1 = H.264, 2 = tuiles JPEG                                    |
// | 2      | drapeaux : bit 0 = image clé                                          |
// | 3      | écran (255 : tous les écrans assemblés)                               |
// | 4..8   | largeur, hauteur (u16)                                                |
// | 8..16  | horodatage de la capture, µs, horloge de l'agent (u64)                |
// | 16..20 | numéro de la dernière entrée appliquée avant la capture (u32)        |
// | 20..24 | réservé                                                               |

import { FRAME_CONTROL, FRAME_DATA } from '~/utils/relay-frames'

export const VIDEO_FRAME_VERSION = 1
export const VIDEO_HEADER_LEN = 24
export const ALL_SCREENS = 255

export type VideoCodec = 'h264' | 'jpeg_tiles'

export interface VideoFrameHeader {
  codec: VideoCodec
  keyframe: boolean
  screen: number
  width: number
  height: number
  /** Microsecondes, horloge monotone de l'agent (sert d'horodatage au décodeur). */
  timestampUs: number
  /** Dernière entrée appliquée sur le poste avant cette capture (mesure de latence). */
  inputSeq: number
}

export class VideoFrameError extends Error {
  constructor(readonly problem: 'truncated' | 'version' | 'codec' | 'empty' | 'tile') {
    super(`trame vidéo invalide : ${problem}`)
    this.name = 'VideoFrameError'
  }
}

/** Lit l'en-tête d'une charge utile de trame de données (sans l'octet de type du relais). */
export function decodeVideoHeader(payload: Uint8Array): VideoFrameHeader {
  if (payload.length < VIDEO_HEADER_LEN) throw new VideoFrameError('truncated')
  const view = new DataView(payload.buffer, payload.byteOffset, VIDEO_HEADER_LEN)
  if (view.getUint8(0) !== VIDEO_FRAME_VERSION) throw new VideoFrameError('version')
  const code = view.getUint8(1)
  const codec: VideoCodec | null = code === 1 ? 'h264' : code === 2 ? 'jpeg_tiles' : null
  if (!codec) throw new VideoFrameError('codec')
  const width = view.getUint16(4, true)
  const height = view.getUint16(6, true)
  if (width === 0 || height === 0) throw new VideoFrameError('empty')
  return {
    codec,
    keyframe: (view.getUint8(2) & 1) === 1,
    screen: view.getUint8(3),
    width,
    height,
    // Au-delà de 2^53 µs (285 ans) la précision se perdrait : sans objet pour une horloge monotone.
    timestampUs: Number(view.getBigUint64(8, true)),
    inputSeq: view.getUint32(16, true),
  }
}

/** Encode un en-tête (tests, outils de mesure). */
export function encodeVideoHeader(h: VideoFrameHeader): Uint8Array {
  const out = new Uint8Array(VIDEO_HEADER_LEN)
  const view = new DataView(out.buffer)
  view.setUint8(0, VIDEO_FRAME_VERSION)
  view.setUint8(1, h.codec === 'h264' ? 1 : 2)
  view.setUint8(2, h.keyframe ? 1 : 0)
  view.setUint8(3, h.screen)
  view.setUint16(4, h.width, true)
  view.setUint16(6, h.height, true)
  view.setBigUint64(8, BigInt(h.timestampUs), true)
  view.setUint32(16, h.inputSeq, true)
  return out
}

export interface JpegTile {
  x: number
  y: number
  width: number
  height: number
  jpeg: Uint8Array
}

/** Corps d'une trame `jpeg_tiles` : u16 nombre, puis (x, y, l, h : u16 ; longueur : u32 ; JPEG). */
export function decodeTiles(body: Uint8Array, width: number, height: number): JpegTile[] {
  const view = new DataView(body.buffer, body.byteOffset, body.byteLength)
  let at = 0
  const need = (n: number) => {
    if (at + n > body.byteLength) throw new VideoFrameError('truncated')
  }
  need(2)
  const count = view.getUint16(at, true)
  at += 2
  const tiles: JpegTile[] = []
  for (let i = 0; i < count; i++) {
    need(12)
    const x = view.getUint16(at, true)
    const y = view.getUint16(at + 2, true)
    const w = view.getUint16(at + 4, true)
    const h = view.getUint16(at + 6, true)
    const len = view.getUint32(at + 8, true)
    at += 12
    if (w === 0 || h === 0 || x + w > width || y + h > height) throw new VideoFrameError('tile')
    need(len)
    tiles.push({ x, y, width: w, height: h, jpeg: body.subarray(at, at + len) })
    at += len
  }
  if (at !== body.byteLength) throw new VideoFrameError('truncated')
  return tiles
}

/**
 * Chaîne de codec WebCodecs (`avc1.PPCCLL`) lue dans le SPS d'une image clé H.264 Annex B : profil,
 * contraintes et niveau réellement produits par l'encodeur de l'agent. `null` sans SPS.
 */
export function codecStringFromAnnexB(data: Uint8Array): string | null {
  for (let i = 0; i + 3 < data.length; i++) {
    // Code de début 00 00 01 (le 00 00 00 01 le contient).
    if (data[i] !== 0 || data[i + 1] !== 0 || data[i + 2] !== 1) continue
    const nal = i + 3
    if ((data[nal]! & 0x1f) === 7 && nal + 3 < data.length) {
      const hex = (b: number) => b.toString(16).padStart(2, '0').toUpperCase()
      return `avc1.${hex(data[nal + 1]!)}${hex(data[nal + 2]!)}${hex(data[nal + 3]!)}`
    }
    i = nal - 1
  }
  return null
}

// ---------------------------------------------------------------- contrôle

export type MouseButton = 'left' | 'middle' | 'right' | 'back' | 'forward'
export type DesktopKind = 'default' | 'secure' | 'other'
/**
 * Consentement redemandé en cours de session (S9, `ConsentState` côté Rust) : un utilisateur a ouvert
 * sa session alors que la prise en main avait commencé sans personne (écran de connexion).
 * `asking` : image et entrées suspendues pendant la question ; `granted` : accepté, la session
 * reprend ; `notified` : mode « prévenir », l'utilisateur a été informé. Un refus ou un silence ferme
 * la session (`consent_denied`, `consent_timeout`).
 */
export type ConsentState = 'asking' | 'granted' | 'notified'

export interface ScreenInfo {
  index: number
  name: string
  x: number
  y: number
  width: number
  height: number
  primary: boolean
}

/** Messages du navigateur vers l'agent. */
export type ViewerControl =
  | { type: 'select_screen'; screen: number | null }
  /** `num_lock` : Verr. num du technicien, sur l'appui d'un chiffre du pavé (facultatif). */
  | { type: 'key'; code: string; down: boolean; input_seq: number; num_lock?: boolean }
  | { type: 'pointer_move'; x: number; y: number; input_seq: number }
  | { type: 'pointer_button'; button: MouseButton; down: boolean; x: number; y: number; input_seq: number }
  | { type: 'wheel'; dx: number; dy: number; input_seq: number }
  | { type: 'release_all' }
  | { type: 'secure_attention' }
  | { type: 'quality'; max_kbps: number; max_fps: number }
  | { type: 'request_keyframe' }
  | { type: 'ping'; seq: number }
  | { type: 'clipboard'; text: string }
  // Téléphone Android (ADR 0020) : actions système sans touche, texte du champ actif, message à
  // l'utilisateur.
  | { type: 'mobile_action'; action: MobileAction; input_seq: number }
  | { type: 'type_text'; text: string; input_seq: number }
  | { type: 'operator_message'; text: string }
  /** Demande à l'utilisateur du téléphone d'activer le service d'accessibilité (contrôle indisponible). */
  | { type: 'request_accessibility' }

/** Action système d'un téléphone (`MobileAction` côté Rust). */
export type MobileAction = 'back' | 'home' | 'recents' | 'notifications'
export const MOBILE_ACTIONS: readonly MobileAction[] = ['back', 'home', 'recents', 'notifications']

/** Messages de l'agent vers le navigateur (les autres sont ignorés). */
export type AgentControl =
  | { type: 'screens'; screens: ScreenInfo[]; selected: number | null }
  | { type: 'encoder'; codec: VideoCodec; hardware: boolean; name: string }
  | { type: 'desktop_changed'; desktop: DesktopKind }
  | { type: 'stats'; fps: number; kbps: number; frames_encoded: number; cpu_permille: number }
  | { type: 'pong'; seq: number }
  | { type: 'clipboard'; text: string }
  | { type: 'consent'; state: ConsentState }
  /** L'utilisateur du téléphone a mis le contrôle en pause (ou l'a repris) depuis la bulle de l'agent. */
  | { type: 'control_paused'; paused: boolean }
  /**
   * Le poste peut-il appliquer les entrées ? `false` : téléphone Android sans service d'accessibilité
   * (la vue marche, les gestes non). Sans ce message, le contrôle est réputé disponible.
   */
  | { type: 'control_available'; available: boolean }
  /** Ctrl+Alt+Suppr demandé mais impossible sur ce poste (Windows Server Core, sans `sas.dll`). */
  | { type: 'secure_attention_unavailable' }

/** Taille maximale du presse-papiers relayé (octets UTF-8), comme côté Rust. */
export const MAX_CLIPBOARD_BYTES = 128 * 1024
/** Texte saisi d'un coup dans le champ actif d'un téléphone (octets UTF-8, `MAX_TYPED_TEXT_BYTES`). */
export const MAX_TYPED_TEXT_BYTES = 4096
/** Message du technicien affiché à l'utilisateur (octets UTF-8, `MAX_OPERATOR_MESSAGE_BYTES`). */
export const MAX_OPERATOR_MESSAGE_BYTES = 500

/** Longueur en octets UTF-8 (les bornes du relais se comptent ainsi, pas en caractères). */
export function utf8Length(text: string): number {
  return new TextEncoder().encode(text).length
}

/** Texte à saisir sur le téléphone : non vide et dans la borne (sinon le relais coupe la jambe). */
export function validTypedText(text: string): boolean {
  const n = utf8Length(text)
  return n >= 1 && n <= MAX_TYPED_TEXT_BYTES
}

/** Message à l'utilisateur : pas seulement des blancs, et dans la borne. */
export function validOperatorMessage(text: string): boolean {
  return text.trim() !== '' && utf8Length(text) <= MAX_OPERATOR_MESSAGE_BYTES
}

const encoder = new TextEncoder()

export function encodeDesktopControl(control: ViewerControl): Uint8Array {
  const json = encoder.encode(JSON.stringify(control))
  const out = new Uint8Array(json.length + 1)
  out[0] = FRAME_CONTROL
  out.set(json, 1)
  return out
}

const isNum = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)

/** Lit un contrôle de l'agent ; `null` s'il est illisible ou inconnu (ignoré). */
export function parseAgentControl(payload: Uint8Array): AgentControl | null {
  let value: unknown
  try {
    value = JSON.parse(new TextDecoder().decode(payload))
  } catch {
    return null
  }
  if (typeof value !== 'object' || value === null) return null
  const v = value as Record<string, unknown>
  switch (v.type) {
    case 'screens':
      if (!Array.isArray(v.screens)) return null
      return {
        type: 'screens',
        screens: v.screens.filter((s): s is ScreenInfo => typeof s === 'object' && s !== null && isNum((s as ScreenInfo).index) && isNum((s as ScreenInfo).width) && isNum((s as ScreenInfo).height)),
        selected: isNum(v.selected) ? v.selected : null,
      }
    case 'encoder':
      if ((v.codec !== 'h264' && v.codec !== 'jpeg_tiles') || typeof v.name !== 'string') return null
      return { type: 'encoder', codec: v.codec, hardware: v.hardware === true, name: v.name }
    case 'desktop_changed':
      return v.desktop === 'secure' || v.desktop === 'default' || v.desktop === 'other' ? { type: 'desktop_changed', desktop: v.desktop } : null
    case 'stats':
      return isNum(v.fps) && isNum(v.kbps) && isNum(v.frames_encoded) && isNum(v.cpu_permille) ? { type: 'stats', fps: v.fps, kbps: v.kbps, frames_encoded: v.frames_encoded, cpu_permille: v.cpu_permille } : null
    case 'pong':
      return isNum(v.seq) ? { type: 'pong', seq: v.seq } : null
    case 'clipboard':
      return typeof v.text === 'string' ? { type: 'clipboard', text: v.text } : null
    case 'consent':
      return v.state === 'asking' || v.state === 'granted' || v.state === 'notified' ? { type: 'consent', state: v.state } : null
    case 'control_paused':
      return typeof v.paused === 'boolean' ? { type: 'control_paused', paused: v.paused } : null
    case 'control_available':
      return typeof v.available === 'boolean' ? { type: 'control_available', available: v.available } : null
    case 'secure_attention_unavailable':
      return { type: 'secure_attention_unavailable' }
    default:
      return null
  }
}

/** Trame vidéo complète du relais (tests). */
export function encodeVideoFrame(header: VideoFrameHeader, body: Uint8Array): Uint8Array {
  const out = new Uint8Array(1 + VIDEO_HEADER_LEN + body.length)
  out[0] = FRAME_DATA
  out.set(encodeVideoHeader(header), 1)
  out.set(body, 1 + VIDEO_HEADER_LEN)
  return out
}

// ---------------------------------------------------------------- entrées du navigateur

/** Bouton de `PointerEvent.button` → bouton du protocole. */
export function mouseButton(button: number): MouseButton | null {
  switch (button) {
    case 0:
      return 'left'
    case 1:
      return 'middle'
    case 2:
      return 'right'
    case 3:
      return 'back'
    case 4:
      return 'forward'
    default:
      return null
  }
}

/**
 * Position du pointeur dans l'image du poste : l'image est affichée en `object-fit: contain` dans le
 * rectangle `rect` (bandes noires éventuelles) ; le résultat est borné à l'image.
 */
export function mapPointer(
  clientX: number,
  clientY: number,
  rect: { left: number; top: number; width: number; height: number },
  frameWidth: number,
  frameHeight: number,
): { x: number; y: number } {
  if (rect.width <= 0 || rect.height <= 0 || frameWidth <= 0 || frameHeight <= 0) return { x: 0, y: 0 }
  const scale = Math.min(rect.width / frameWidth, rect.height / frameHeight)
  const offsetX = (rect.width - frameWidth * scale) / 2
  const offsetY = (rect.height - frameHeight * scale) / 2
  const clamp = (v: number, max: number) => Math.min(max - 1, Math.max(0, Math.floor(v)))
  return {
    x: clamp((clientX - rect.left - offsetX) / scale, frameWidth),
    y: clamp((clientY - rect.top - offsetY) / scale, frameHeight),
  }
}

const WHEEL_NOTCH = 120
const I16 = 32767

/**
 * Molette du navigateur → unités Windows (120 par cran ; vertical positif = vers le haut, horizontal
 * positif = vers la droite). `deltaMode` : 0 pixels (≈ 100 px par cran), 1 lignes (3 par cran),
 * 2 pages.
 */
export function wheelDelta(deltaX: number, deltaY: number, deltaMode: number): { dx: number; dy: number } {
  const perUnit = deltaMode === 1 ? WHEEL_NOTCH / 3 : deltaMode === 2 ? WHEEL_NOTCH * 3 : WHEEL_NOTCH / 100
  // `|| 0` : pas de « -0 » dans le JSON envoyé.
  const clamp = (v: number) => Math.max(-I16, Math.min(I16, Math.round(v))) || 0
  return { dx: clamp(deltaX * perUnit), dy: clamp(-deltaY * perUnit) }
}

/** Code de touche transmissible (`KeyboardEvent.code`, alphanumérique, 32 caractères au plus). */
export function validKeyCode(code: string): boolean {
  return /^[A-Za-z0-9]{1,32}$/.test(code)
}

/** Préréglages de qualité proposés au technicien. */
export const QUALITY_PRESETS = {
  low: { max_kbps: 1500, max_fps: 15 },
  balanced: { max_kbps: 4000, max_fps: 30 },
  high: { max_kbps: 10000, max_fps: 30 },
} as const
export type QualityPreset = keyof typeof QUALITY_PRESETS

/**
 * Point de départ aléatoire (32 bits) d'une numérotation : entrées (`input_seq`) et `ping`.
 *
 * Plusieurs spectateurs partagent le même flux de l'agent. Le relais rattache les numéros à leur
 * jambe (`crates/server-relay/src/numbering.rs`) : il les renumérote pour l'agent, réécrit pour
 * chaque spectateur la « dernière entrée appliquée » de l'en-tête vidéo avec le numéro de **ce**
 * spectateur, et ne lui rend que le `pong` de ses propres `ping`. Une console ne reçoit donc que ses
 * propres numéros. Le départ aléatoire reste une défense en profondeur : avec lui, un écho étranger
 * (relais plus ancien) ne serait pris pour le sien qu'avec une chance sur 2³² par numéro en attente.
 */
export function randomSeq(): number {
  const value = new Uint32Array(1)
  globalThis.crypto.getRandomValues(value)
  return value[0] ?? 0
}

/** Numéro suivant, sur 32 bits non signés (après 2³² − 1 vient 0). */
export function nextSeq(seq: number): number {
  return (seq + 1) >>> 0
}

/**
 * Latence perçue de bout en bout, mesurée avec la seule horloge du navigateur : instant d'envoi de
 * chaque entrée numérotée, puis instant d'affichage de la première image dont l'en-tête dit que cette
 * entrée avait été appliquée avant la capture (réseau aller et retour, injection, capture, encodage,
 * relais, décodage, affichage). Aucune synchronisation d'horloge entre le poste et le navigateur.
 *
 * L'en-tête porte la dernière entrée appliquée **de cette console** (le relais le réécrit pour chaque
 * spectateur, voir `randomSeq`). Seul un écho **égal** à un numéro envoyé compte : pas de comparaison
 * d'ordre, fausse au passage de 2³² − 1 à 0.
 */
export class LatencyTracker {
  private readonly pending = new Map<number, number>()
  private samples: number[] = []
  last: number | null = null

  constructor(private readonly window = 20) {}

  sent(seq: number, now: number): void {
    this.pending.set(seq, now)
    // Entrées jamais confirmées (image identique, rien à envoyer) : on borne la mémoire.
    if (this.pending.size > 512) {
      const oldest = this.pending.keys().next().value
      if (oldest !== undefined) this.pending.delete(oldest)
    }
  }

  /**
   * Image affichée : rend la latence de l'entrée qu'elle confirme, si c'est une entrée de cette console
   * encore en attente. Les entrées envoyées avant elle (confirmées avec elle) sont oubliées.
   */
  shown(inputSeq: number, now: number): number | null {
    const at = this.pending.get(inputSeq)
    if (at === undefined) return null
    // Ordre d'insertion d'une `Map` : tout ce qui précède a été envoyé avant cette entrée.
    for (const seq of this.pending.keys()) {
      this.pending.delete(seq)
      if (seq === inputSeq) break
    }
    this.last = now - at
    this.samples.push(this.last)
    if (this.samples.length > this.window) this.samples.shift()
    return this.last
  }

  /** Médiane des dernières mesures. */
  get median(): number | null {
    if (this.samples.length === 0) return null
    const sorted = [...this.samples].sort((a, b) => a - b)
    return sorted[Math.floor(sorted.length / 2)] ?? null
  }
}
