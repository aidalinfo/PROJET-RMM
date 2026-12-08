// Client HTTP minimal autour de `auth.handler` (aucun port ouvert), avec un pot à cookies.
//
// La limitation des requêtes de Better Auth est active comme en production (auth.ts, `RATE_LIMIT` :
// 3 connexions par 10 s et par adresse) : chaque client a sa propre adresse (plage de test
// 198.18.0.0/15, RFC 2544), sauf si le test en impose une.
import { createHmac } from 'node:crypto'

import type { Auth } from '../../server/lib/auth'

export const BASE_URL = 'http://localhost:3000'

let nextAddress = 0

/** Adresse distincte à chaque appel (198.18.0.1, 198.18.0.2…). */
export function uniqueTestIp(): string {
  nextAddress += 1
  return `198.18.${(nextAddress >> 8) & 255}.${nextAddress & 255}`
}

/** Gestionnaire HTTP : `auth.handler`, ou une route Nitro montée dans une application h3 (`toWebHandler`). */
export type WebHandler = (request: Request) => Promise<Response>

export class Client {
  private jar = new Map<string, string>()

  constructor(
    private auth: Auth,
    public ip = uniqueTestIp(),
  ) {}

  call(method: 'GET' | 'POST', path: string, body?: unknown): Promise<{ status: number; json: any; headers: Headers }> {
    return this.send(this.auth.handler, method, `/api/auth${path}`, body)
  }

  /** Requête vers `handler` avec les cookies et l'adresse de ce client ; `url` commence par `/api/`. */
  async send(handler: WebHandler, method: 'GET' | 'POST' | 'DELETE' | 'PUT' | 'PATCH', url: string, body?: unknown): Promise<{ status: number; json: any; headers: Headers }> {
    const headers = new Headers({ origin: BASE_URL, 'x-rmm-client-ip': this.ip })
    if (this.jar.size) headers.set('cookie', [...this.jar].map(([k, v]) => `${k}=${v}`).join('; '))
    if (body !== undefined) headers.set('content-type', 'application/json')
    const res = await handler(new Request(`${BASE_URL}${url}`, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) }))
    for (const line of res.headers.getSetCookie()) {
      const [pair] = line.split(';')
      const idx = (pair ?? '').indexOf('=')
      const name = (pair ?? '').slice(0, idx).trim()
      const value = (pair ?? '').slice(idx + 1).trim()
      if (/max-age=0/i.test(line) || value === '') this.jar.delete(name)
      else this.jar.set(name, value)
    }
    const text = await res.text()
    let json: unknown = null
    try {
      json = text ? JSON.parse(text) : null
    } catch {
      json = text
    }
    return { status: res.status, json, headers: res.headers }
  }

  get = (path: string) => this.call('GET', path)
  post = (path: string, body: unknown = {}) => this.call('POST', path, body)

  async signIn(email: string, password: string) {
    const res = await this.post('/sign-in/email', { email, password })
    if (res.status !== 200) throw new Error(`connexion de ${email} : ${res.status} ${JSON.stringify(res.json)}`)
    return res
  }
}

/** Code TOTP (RFC 6238, SHA-1, 6 chiffres, 30 s) pour un secret base32. */
export function totp(secretBase32: string, now = Date.now()): string {
  const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567'
  let bits = ''
  for (const c of secretBase32.replace(/=+$/, '').toUpperCase()) bits += alphabet.indexOf(c).toString(2).padStart(5, '0')
  const bytes = Buffer.from((bits.match(/.{8}/g) ?? []).map((b) => Number.parseInt(b, 2)))
  const counter = Buffer.alloc(8)
  counter.writeBigUInt64BE(BigInt(Math.floor(now / 1000 / 30)))
  const hmac = createHmac('sha1', bytes).update(counter).digest()
  const offset = (hmac[hmac.length - 1] ?? 0) & 0xf
  const code = (hmac.readUInt32BE(offset) & 0x7fffffff) % 1_000_000
  return code.toString().padStart(6, '0')
}
