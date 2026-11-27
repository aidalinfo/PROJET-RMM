// SHA-256 incrémental (FIPS 180-4) pour le transfert de fichiers (lot 6) : l'API WebCrypto du
// navigateur ne sait hacher qu'un tampon entier, or un fichier de 500 Mo se lit et s'envoie par
// morceaux. Écrit d'après la norme, sans dépendance ; vérifié contre ses vecteurs de test.

const K = new Uint32Array([
  0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
  0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
  0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
  0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
  0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
])

const rotr = (x: number, n: number) => (x >>> n) | (x << (32 - n))

export class Sha256 {
  private readonly h = new Uint32Array([0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19])
  private readonly block = new Uint8Array(64)
  private readonly w = new Uint32Array(64)
  private filled = 0
  /** Longueur totale, en octets (un `number` suffit jusqu'à 2^53 octets). */
  private length = 0
  private finished = false

  /** Ajoute des octets ; rend l'objet pour enchaîner. */
  update(data: Uint8Array): this {
    if (this.finished) throw new Error('empreinte déjà calculée')
    this.length += data.length
    let offset = 0
    while (offset < data.length) {
      const take = Math.min(64 - this.filled, data.length - offset)
      this.block.set(data.subarray(offset, offset + take), this.filled)
      this.filled += take
      offset += take
      if (this.filled === 64) {
        this.compress(this.block)
        this.filled = 0
      }
    }
    return this
  }

  /** Empreinte finale (32 octets). L'objet ne peut plus servir. */
  digest(): Uint8Array {
    if (this.finished) throw new Error('empreinte déjà calculée')
    const bits = this.length * 8
    const tail = new Uint8Array(this.filled < 56 ? 64 : 128)
    tail.set(this.block.subarray(0, this.filled))
    tail[this.filled] = 0x80
    const view = new DataView(tail.buffer)
    view.setUint32(tail.length - 8, Math.floor(bits / 2 ** 32))
    view.setUint32(tail.length - 4, bits >>> 0)
    this.compress(tail.subarray(0, 64))
    if (tail.length === 128) this.compress(tail.subarray(64))
    this.finished = true
    const out = new Uint8Array(32)
    const outView = new DataView(out.buffer)
    this.h.forEach((word, i) => outView.setUint32(i * 4, word))
    return out
  }

  /** Empreinte finale en hexadécimal minuscule (64 caractères). */
  hex(): string {
    return toHex(this.digest())
  }

  private compress(chunk: Uint8Array) {
    const w = this.w
    const view = new DataView(chunk.buffer, chunk.byteOffset, 64)
    for (let i = 0; i < 16; i++) w[i] = view.getUint32(i * 4)
    for (let i = 16; i < 64; i++) {
      const a = w[i - 15] as number
      const b = w[i - 2] as number
      const s0 = rotr(a, 7) ^ rotr(a, 18) ^ (a >>> 3)
      const s1 = rotr(b, 17) ^ rotr(b, 19) ^ (b >>> 10)
      w[i] = ((w[i - 16] as number) + s0 + (w[i - 7] as number) + s1) >>> 0
    }
    let [a, b, c, d, e, f, g, h] = this.h as unknown as number[]
    for (let i = 0; i < 64; i++) {
      const s1 = rotr(e as number, 6) ^ rotr(e as number, 11) ^ rotr(e as number, 25)
      const ch = ((e as number) & (f as number)) ^ (~(e as number) & (g as number))
      const t1 = ((h as number) + s1 + ch + (K[i] as number) + (w[i] as number)) >>> 0
      const s0 = rotr(a as number, 2) ^ rotr(a as number, 13) ^ rotr(a as number, 22)
      const maj = ((a as number) & (b as number)) ^ ((a as number) & (c as number)) ^ ((b as number) & (c as number))
      const t2 = (s0 + maj) >>> 0
      h = g
      g = f
      f = e
      e = ((d as number) + t1) >>> 0
      d = c
      c = b
      b = a
      a = (t1 + t2) >>> 0
    }
    const hs = this.h
    hs[0] = ((hs[0] as number) + (a as number)) >>> 0
    hs[1] = ((hs[1] as number) + (b as number)) >>> 0
    hs[2] = ((hs[2] as number) + (c as number)) >>> 0
    hs[3] = ((hs[3] as number) + (d as number)) >>> 0
    hs[4] = ((hs[4] as number) + (e as number)) >>> 0
    hs[5] = ((hs[5] as number) + (f as number)) >>> 0
    hs[6] = ((hs[6] as number) + (g as number)) >>> 0
    hs[7] = ((hs[7] as number) + (h as number)) >>> 0
  }
}

export function toHex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('')
}

/** Empreinte d'un tampon entier, en hexadécimal. */
export function sha256Hex(data: Uint8Array): string {
  return new Sha256().update(data).hex()
}
