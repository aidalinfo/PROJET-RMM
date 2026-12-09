// Bureau distant (lot 4) : en-tête vidéo et contrôles identiques au protocole Rust
// (crates/protocol/src/desktop.rs : mêmes octets, mêmes formes JSON), tuiles JPEG, chaîne de codec lue
// dans le SPS, traduction des entrées du navigateur, mesure de latence.
import { describe, expect, it } from 'vitest'

import {
  codecStringFromAnnexB,
  decodeTiles,
  decodeVideoHeader,
  encodeDesktopControl,
  encodeVideoHeader,
  LatencyTracker,
  mapPointer,
  mouseButton,
  nextSeq,
  parseAgentControl,
  randomSeq,
  validKeyCode,
  VideoFrameError,
  wheelDelta,
} from '../../app/utils/desktop-frames'

const enc = (value: unknown) => new TextEncoder().encode(JSON.stringify(value))

describe('en-tête vidéo', () => {
  it('a la disposition du protocole Rust, octet pour octet', () => {
    // Même vecteur que le test Rust `l_en_tete_video_fait_l_aller_retour_avec_sa_disposition_fixe`.
    const bytes = Uint8Array.from([1, 1, 1, 1, 0x80, 0x07, 0x38, 0x04, 8, 7, 6, 5, 4, 3, 2, 1, 42, 0, 0, 0, 0, 0, 0, 0])
    const header = decodeVideoHeader(bytes)
    expect(header).toEqual({ codec: 'h264', keyframe: true, screen: 1, width: 1920, height: 1080, timestampUs: 0x0102030405060708, inputSeq: 42 })
    const small = { codec: 'jpeg_tiles' as const, keyframe: false, screen: 255, width: 800, height: 600, timestampUs: 123456, inputSeq: 7 }
    expect(decodeVideoHeader(encodeVideoHeader(small))).toEqual(small)
  })

  it('refuse une trame tronquée, une autre version, un codec inconnu, une image vide', () => {
    const good = encodeVideoHeader({ codec: 'h264', keyframe: false, screen: 0, width: 10, height: 10, timestampUs: 1, inputSeq: 0 })
    const bad = (patch: (b: Uint8Array) => void) => {
      const b = good.slice()
      patch(b)
      return () => decodeVideoHeader(b)
    }
    expect(() => decodeVideoHeader(good.subarray(0, 23))).toThrow(VideoFrameError)
    expect(bad((b) => (b[0] = 2))).toThrow('version')
    expect(bad((b) => (b[1] = 9))).toThrow('codec')
    expect(bad((b) => ((b[4] = 0), (b[5] = 0)))).toThrow('empty')
  })
})

describe('tuiles JPEG', () => {
  const tile = (x: number, y: number, w: number, h: number, jpeg: number[]) => {
    const out = new Uint8Array(12 + jpeg.length)
    const v = new DataView(out.buffer)
    v.setUint16(0, x, true)
    v.setUint16(2, y, true)
    v.setUint16(4, w, true)
    v.setUint16(6, h, true)
    v.setUint32(8, jpeg.length, true)
    out.set(jpeg, 12)
    return [...out]
  }
  const body = Uint8Array.from([2, 0, ...tile(0, 0, 64, 64, [0xff, 0xd8]), ...tile(64, 0, 16, 8, [1, 2, 3])])

  it('se lisent et restent dans l’image', () => {
    const tiles = decodeTiles(body, 80, 64)
    expect(tiles.map((t) => [t.x, t.y, t.width, t.height, [...t.jpeg]])).toEqual([
      [0, 0, 64, 64, [0xff, 0xd8]],
      [64, 0, 16, 8, [1, 2, 3]],
    ])
    expect(() => decodeTiles(body, 70, 64)).toThrow('tile')
    expect(() => decodeTiles(body.subarray(0, body.length - 1), 80, 64)).toThrow('truncated')
    expect(() => decodeTiles(Uint8Array.from([...body, 0]), 80, 64)).toThrow('truncated')
  })
})

describe('chaîne de codec WebCodecs', () => {
  it('est lue dans le SPS de l’image clé', () => {
    // AUD, puis SPS (profil 66 contraint, niveau 4.0), puis PPS.
    const annexB = Uint8Array.from([0, 0, 0, 1, 0x09, 0xf0, 0, 0, 0, 1, 0x67, 0x42, 0xe0, 0x28, 0xab, 0, 0, 1, 0x68, 0xce])
    expect(codecStringFromAnnexB(annexB)).toBe('avc1.42E028')
    expect(codecStringFromAnnexB(Uint8Array.from([0, 0, 1, 0x67, 0x64, 0x00, 0x33, 1]))).toBe('avc1.640033')
    expect(codecStringFromAnnexB(Uint8Array.from([0, 0, 0, 1, 0x41, 0x9a]))).toBeNull()
  })
})

describe('contrôles', () => {
  it('ont la forme JSON attendue par l’agent', () => {
    const frame = encodeDesktopControl({ type: 'key', code: 'KeyA', down: true, input_seq: 3 })
    expect(frame[0]).toBe(1)
    expect(JSON.parse(new TextDecoder().decode(frame.subarray(1)))).toEqual({ type: 'key', code: 'KeyA', down: true, input_seq: 3 })
    const select = JSON.parse(new TextDecoder().decode(encodeDesktopControl({ type: 'select_screen', screen: null }).subarray(1)))
    expect(select).toEqual({ type: 'select_screen', screen: null })
  })

  it('de l’agent sont lus, les inconnus ou incomplets ignorés', () => {
    expect(parseAgentControl(enc({ type: 'encoder', codec: 'h264', hardware: true, name: 'Intel Quick Sync' }))).toEqual({ type: 'encoder', codec: 'h264', hardware: true, name: 'Intel Quick Sync' })
    expect(parseAgentControl(enc({ type: 'desktop_changed', desktop: 'secure' }))).toEqual({ type: 'desktop_changed', desktop: 'secure' })
    expect(parseAgentControl(enc({ type: 'control_paused', paused: true }))).toEqual({ type: 'control_paused', paused: true })
    expect(parseAgentControl(enc({ type: 'control_paused', paused: 'oui' }))).toBeNull()
    expect(parseAgentControl(enc({ type: 'control_available', available: false }))).toEqual({ type: 'control_available', available: false })
    expect(parseAgentControl(enc({ type: 'control_available' }))).toBeNull()
    expect(parseAgentControl(enc({ type: 'secure_attention_unavailable' }))).toEqual({ type: 'secure_attention_unavailable' })
    expect(parseAgentControl(enc({ type: 'stats', fps: 30, kbps: 2500, frames_encoded: 10, cpu_permille: 85 }))).toEqual({ type: 'stats', fps: 30, kbps: 2500, frames_encoded: 10, cpu_permille: 85 })
    const screens = parseAgentControl(enc({ type: 'screens', screens: [{ index: 0, name: 'DISPLAY1', x: 0, y: 0, width: 1920, height: 1080, primary: true }, { bad: true }], selected: null }))
    expect(screens).toEqual({ type: 'screens', screens: [{ index: 0, name: 'DISPLAY1', x: 0, y: 0, width: 1920, height: 1080, primary: true }], selected: null })
    expect(parseAgentControl(enc({ type: 'resize', cols: 1, rows: 1 }))).toBeNull()
    expect(parseAgentControl(enc({ type: 'encoder', codec: 'vp9', name: 'x' }))).toBeNull()
    expect(parseAgentControl(new TextEncoder().encode('{'))).toBeNull()
  })

  it('consentement redemandé en cours de session : les trois états lus, le reste ignoré', () => {
    for (const state of ['asking', 'granted', 'notified'] as const) {
      expect(parseAgentControl(enc({ type: 'consent', state }))).toEqual({ type: 'consent', state })
    }
    // Champ inconnu à côté d'un état valide : ignoré, comme pour les autres contrôles.
    expect(parseAgentControl(enc({ type: 'consent', state: 'granted', extra: 1 }))).toEqual({ type: 'consent', state: 'granted' })
    expect(parseAgentControl(enc({ type: 'consent', state: 'denied' }))).toBeNull()
    expect(parseAgentControl(enc({ type: 'consent', state: 'ASKING' }))).toBeNull()
    expect(parseAgentControl(enc({ type: 'consent' }))).toBeNull()
    expect(parseAgentControl(enc({ type: 'consent', state: 1 }))).toBeNull()
  })
})

describe('entrées du navigateur', () => {
  it('position rapportée à l’image affichée en « contain », bornée', () => {
    // Image 1920×1080 dans un cadre 960×960 : échelle 1/2, bandes de 210 px en haut et en bas.
    const rect = { left: 100, top: 50, width: 960, height: 960 }
    expect(mapPointer(100, 50 + 210, rect, 1920, 1080)).toEqual({ x: 0, y: 0 })
    expect(mapPointer(100 + 480, 50 + 210 + 270, rect, 1920, 1080)).toEqual({ x: 960, y: 540 })
    expect(mapPointer(5000, 5000, rect, 1920, 1080)).toEqual({ x: 1919, y: 1079 })
    expect(mapPointer(0, 0, rect, 1920, 1080)).toEqual({ x: 0, y: 0 })
  })

  it('boutons, molette et codes de touche', () => {
    expect([0, 1, 2, 3, 4, 9].map(mouseButton)).toEqual(['left', 'middle', 'right', 'back', 'forward', null])
    // Molette vers le bas d'un cran (100 px) : -120 pour Windows ; en lignes, 3 lignes = un cran.
    expect(wheelDelta(0, 100, 0)).toEqual({ dx: 0, dy: -120 })
    expect(wheelDelta(0, -3, 1)).toEqual({ dx: 0, dy: 120 })
    expect(wheelDelta(50, 0, 0)).toEqual({ dx: 60, dy: 0 })
    expect(wheelDelta(0, 1e9, 0).dy).toBe(-32767)
    expect(['KeyA', 'ArrowLeft', 'F12', 'Numpad0'].every(validKeyCode)).toBe(true)
    expect(['', 'Key A', 'a'.repeat(33), 'Unidentified;'].some(validKeyCode)).toBe(false)
  })
})

describe('mesure de latence', () => {
  it('va de l’envoi d’une entrée à l’affichage de l’image qui la contient', () => {
    const tracker = new LatencyTracker()
    tracker.sent(1, 1000)
    tracker.sent(2, 1010)
    tracker.sent(3, 1020)
    // Image capturée avant toute entrée : rien à mesurer.
    expect(tracker.shown(0, 1050)).toBeNull()
    // L'image contient l'entrée 2 (et donc la 1) : la plus récente compte.
    expect(tracker.shown(2, 1100)).toBe(90)
    expect(tracker.shown(2, 1200)).toBeNull()
    expect(tracker.shown(3, 1140)).toBe(120)
    expect(tracker.median).toBe(120)
  })

  it('n’accepte que l’écho d’un numéro envoyé par cette console (autre spectateur, passage à 0)', () => {
    const tracker = new LatencyTracker()
    tracker.sent(0xfffffffe, 1000)
    tracker.sent(0xffffffff, 1010)
    tracker.sent(0, 1020)
    // Image qui porte l'entrée d'un autre spectateur (numéro voisin, plus grand ou plus petit) : ignorée,
    // rien n'est oublié.
    expect(tracker.shown(12345, 1030)).toBeNull()
    expect(tracker.shown(1, 1030)).toBeNull()
    expect(tracker.last).toBeNull()
    // Après 2³² − 1 vient 0 : l'image qui confirme 0 confirme aussi les deux précédentes.
    expect(tracker.shown(0, 1100)).toBe(80)
    expect(tracker.shown(0xffffffff, 1200)).toBeNull()
  })

  it('tire des départs aléatoires sur 32 bits et compte modulo 2³²', () => {
    const starts = new Set(Array.from({ length: 8 }, () => randomSeq()))
    expect(starts.size).toBeGreaterThan(1)
    for (const s of starts) expect(Number.isInteger(s) && s >= 0 && s <= 0xffffffff).toBe(true)
    expect(nextSeq(0xffffffff)).toBe(0)
    expect(nextSeq(41)).toBe(42)
  })
})
