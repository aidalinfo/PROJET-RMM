// Trames binaires du relais (crates/server-relay/README.md) : mêmes octets que `RelayFrame` en Rust
// (crates/protocol/src/relay.rs).
import { describe, expect, it } from 'vitest'

import { clampDimension, decodeFrame, encodeClose, encodeData, encodeResize, RelayFrameError } from '../../app/utils/relay-frames'

const text = (b: Uint8Array) => new TextDecoder().decode(b)

describe('écriture des trames', () => {
  it('données : octet 0 puis les frappes en UTF-8', () => {
    const frame = encodeData('é\r')
    expect([...frame]).toEqual([0, 0xc3, 0xa9, 0x0d])
    expect([...encodeData(Uint8Array.of(3))]).toEqual([0, 3])
  })

  it('redimensionnement : octet 1 puis le JSON de `TerminalControl::Resize`', () => {
    const frame = encodeResize(120, 40)
    expect(frame[0]).toBe(1)
    expect(JSON.parse(text(frame.subarray(1)))).toEqual({ type: 'resize', cols: 120, rows: 40 })
  })

  it('redimensionnement borné de 1 à 1000, en entier', () => {
    expect(JSON.parse(text(encodeResize(0, 4000).subarray(1)))).toEqual({ type: 'resize', cols: 1, rows: 1000 })
    expect(clampDimension(80.7)).toBe(80)
    expect(clampDimension(Number.NaN)).toBe(1)
  })

  it('fin : octet 2 puis le motif', () => {
    const frame = encodeClose('au revoir')
    expect(frame[0]).toBe(2)
    expect(text(frame.subarray(1))).toBe('au revoir')
  })
})

describe('lecture des trames', () => {
  it('données', () => {
    const frame = decodeFrame(Uint8Array.of(0, 0x50, 0x53, 0x3e).buffer)
    expect(frame.kind).toBe('data')
    expect(frame.kind === 'data' && text(frame.bytes)).toBe('PS>')
  })

  it('fin du processus (`exited`), avec ou sans code', () => {
    expect(decodeFrame(new TextEncoder().encode('\u0001{"type":"exited","exit_code":3}'))).toEqual({ kind: 'control', control: { type: 'exited', exit_code: 3 } })
    expect(decodeFrame(new TextEncoder().encode('\u0001{"type":"exited","exit_code":null}'))).toEqual({ kind: 'control', control: { type: 'exited', exit_code: null } })
  })

  it('contrôle illisible ou inconnu : ignoré, pas une erreur', () => {
    expect(decodeFrame(new TextEncoder().encode('\u0001pas du json'))).toEqual({ kind: 'control', control: null })
    expect(decodeFrame(new TextEncoder().encode('\u0001{"type":"autre"}'))).toEqual({ kind: 'control', control: null })
  })

  it('fin avec motif', () => {
    expect(decodeFrame(encodeClose('refusée par l’agent : no_interactive_session'))).toEqual({ kind: 'close', reason: 'refusée par l’agent : no_interactive_session' })
  })

  it('aller-retour sur une vue décalée dans un tampon plus grand', () => {
    const big = new Uint8Array([9, 9, 0, 65, 66, 9])
    const frame = decodeFrame(big.subarray(2, 5))
    expect(frame.kind === 'data' && text(frame.bytes)).toBe('AB')
  })

  it('refuse une trame vide, un type inconnu, un motif non UTF-8', () => {
    expect(() => decodeFrame(new Uint8Array())).toThrow(RelayFrameError)
    expect(() => decodeFrame(Uint8Array.of(9, 1))).toThrow(/unknownType/)
    expect(() => decodeFrame(Uint8Array.of(2, 0xff))).toThrow(/invalidUtf8/)
  })
})
