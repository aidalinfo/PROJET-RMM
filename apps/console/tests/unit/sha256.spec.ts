// SHA-256 incrémental du transfert de fichiers : vecteurs de la norme (FIPS 180-4) et égalité entre un
// calcul d'un bloc et un calcul par morceaux de tailles quelconques.
import { createHash } from 'node:crypto'

import { describe, expect, it } from 'vitest'

import { Sha256, sha256Hex } from '../../app/utils/sha256'

const text = (s: string) => new TextEncoder().encode(s)

describe('SHA-256', () => {
  it('vecteurs de la norme', () => {
    expect(sha256Hex(text(''))).toBe('e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855')
    expect(sha256Hex(text('abc'))).toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad')
    expect(sha256Hex(text('abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq'))).toBe('248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1')
  })

  it('un million de « a », par morceaux', () => {
    const hasher = new Sha256()
    const chunk = new Uint8Array(1000).fill(0x61)
    for (let i = 0; i < 1000; i++) hasher.update(chunk)
    expect(hasher.hex()).toBe('cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0')
  })

  it('par morceaux irréguliers comme d’un bloc, pour toutes les longueurs de bord', () => {
    for (const length of [55, 56, 63, 64, 65, 119, 120, 128, 1000, 70_001]) {
      const data = Uint8Array.from({ length }, (_, i) => (i * 131) % 251)
      const hasher = new Sha256()
      let offset = 0
      for (const size of [1, 7, 63, 64, 65, 1000]) {
        hasher.update(data.subarray(offset, Math.min(offset + size, length)))
        offset = Math.min(offset + size, length)
      }
      hasher.update(data.subarray(offset))
      const expected = createHash('sha256').update(data).digest('hex')
      expect(hasher.hex(), `longueur ${length}`).toBe(expected)
    }
  })

  it('une empreinte ne se calcule qu’une fois', () => {
    const hasher = new Sha256().update(text('x'))
    hasher.digest()
    expect(() => hasher.digest()).toThrow()
    expect(() => hasher.update(text('y'))).toThrow()
  })
})
