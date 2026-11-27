// CDC S14 et lot 1 critère 6 : une requête venant d'une IP non listée est rejetée, même avec un
// `X-Forwarded-For` forgé qui pointe une IP listée. Vérifié sur les fonctions pures ET sur une vraie
// requête HTTP traversant le gestionnaire h3 monté en middleware Nitro.
import { once } from 'node:events'
import { createServer, request, type Server } from 'node:http'
import type { AddressInfo } from 'node:net'

import { createApp, defineEventHandler, toNodeListener } from 'h3'
import { afterEach, describe, expect, it } from 'vitest'

import { CidrError, decide, loadIpFilterConfig, parseCidr, parseCidrList, parseIp, resolveClientIp, type OrgIpAllowlist } from '../../server/lib/ip-filter'
import { CLIENT_IP_HEADER, createIpFilterHandler } from '../../server/lib/ip-filter-handler'

const cidrs = (...v: string[]) => v.map(parseCidr)

describe('resolveClientIp', () => {
  it("ignore X-Forwarded-For quand la connexion ne vient pas d'un proxy de confiance", () => {
    const ip = resolveClientIp('203.0.113.9', '10.1.2.3', cidrs('127.0.0.1/32'))
    expect(ip?.toString()).toBe('203.0.113.9')
  })

  it("ignore X-Forwarded-For quand aucun proxy n'est déclaré", () => {
    expect(resolveClientIp('203.0.113.9', '10.1.2.3', [])?.toString()).toBe('203.0.113.9')
  })

  it("lit le client à travers un proxy de confiance", () => {
    expect(resolveClientIp('127.0.0.1', '198.51.100.7', cidrs('127.0.0.1/32'))?.toString()).toBe('198.51.100.7')
  })

  it("prend la première adresse non fiable en partant de la droite (entrée forgée à gauche ignorée)", () => {
    // Le client 198.51.100.7 a forgé « 10.1.2.3 » ; le proxy a ajouté l'adresse réelle à droite.
    const ip = resolveClientIp('127.0.0.1', '10.1.2.3, 198.51.100.7', cidrs('127.0.0.1/32'))
    expect(ip?.toString()).toBe('198.51.100.7')
  })

  it('traverse plusieurs proxys de confiance', () => {
    const ip = resolveClientIp('127.0.0.1', '198.51.100.7, 172.16.0.5', cidrs('127.0.0.1/32', '172.16.0.0/12'))
    expect(ip?.toString()).toBe('198.51.100.7')
  })

  it('normalise une adresse IPv4 projetée en IPv6 (socket double pile)', () => {
    expect(resolveClientIp('::ffff:203.0.113.9', undefined, [])?.toString()).toBe('203.0.113.9')
  })

  it("s'arrête au dernier saut sûr sur une valeur illisible", () => {
    expect(resolveClientIp('127.0.0.1', 'pas-une-ip', cidrs('127.0.0.1/32'))?.toString()).toBe('127.0.0.1')
  })
})

describe('listes CIDR', () => {
  it('lit IPv4, IPv6 et adresses seules', () => {
    expect(parseCidrList('10.0.0.0/8, 2001:db8::/32 192.0.2.1')).toHaveLength(3)
    expect(parseCidr('192.0.2.1')[1]).toBe(32)
    expect(parseCidr('2001:db8::1')[1]).toBe(128)
  })

  it('refuse une plage invalide (configuration en échec fermé)', () => {
    expect(() => parseCidr('10.0.0.0/33')).toThrow(CidrError)
    expect(() => parseCidr('pas-une-plage')).toThrow(CidrError)
    expect(() => loadIpFilterConfig({ RMM_CONSOLE_ALLOWED_CIDRS: '10.0.0.0/8,oops' })).toThrow(CidrError)
  })

  it('liste vide = non restreint ; adresse inconnue refusée si une liste existe', () => {
    expect(decide(parseIp('203.0.113.9'), []).allowed).toBe(true)
    expect(decide(null, cidrs('10.0.0.0/8')).allowed).toBe(false)
  })

  it('S14 : IP non listée + X-Forwarded-For forgé pointant une IP listée → rejet', () => {
    const client = resolveClientIp('203.0.113.9', '10.1.2.3', [])
    const decision = decide(client, cidrs('10.0.0.0/8'))
    expect(decision).toEqual({ allowed: false, clientIp: '203.0.113.9', reason: 'not-listed' })
  })
})

describe('middleware HTTP (h3)', () => {
  let server: Server | undefined

  afterEach(async () => {
    if (server) {
      server.close()
      await once(server, 'close')
      server = undefined
    }
  })

  async function start(env: Record<string, string>, orgAllowlist?: OrgIpAllowlist, exemptPaths?: ReadonlySet<string>) {
    const app = createApp()
    app.use(
      createIpFilterHandler({
        config: loadIpFilterConfig(env),
        orgAllowlist: orgAllowlist ?? { enabled: false, allowedCidrs: async () => null },
        activeOrganization: async () => 'org-a',
        exemptPaths,
      }),
    )
    app.use(defineEventHandler((event) => ({ ok: true, clientIp: event.node.req.headers[CLIENT_IP_HEADER] })))
    server = createServer(toNodeListener(app))
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    return (server.address() as AddressInfo).port
  }

  function get(port: number, headers: Record<string, string>, path = '/api/console/members'): Promise<{ status: number; body: string }> {
    return new Promise((resolve, reject) => {
      const req = request({ host: '127.0.0.1', port, path, headers }, (res) => {
        let body = ''
        res.on('data', (c: Buffer) => {
          body += c.toString()
        })
        res.on('end', () => resolve({ status: res.statusCode ?? 0, body }))
      })
      req.on('error', reject)
      req.end()
    })
  }

  it('S14 : requête de 127.0.0.1 (non listée) avec X-Forwarded-For forgé vers une IP listée → 403', async () => {
    const port = await start({ RMM_CONSOLE_ALLOWED_CIDRS: '10.0.0.0/8' })
    const res = await get(port, { 'x-forwarded-for': '10.1.2.3' })
    expect(res.status).toBe(403)
  })

  it("l'en-tête x-rmm-client-ip forgé par le client est écrasé", async () => {
    const port = await start({})
    const res = await get(port, { [CLIENT_IP_HEADER]: '10.1.2.3', 'x-forwarded-for': '10.1.2.3' })
    expect(res.status).toBe(200)
    expect(JSON.parse(res.body)).toEqual({ ok: true, clientIp: '127.0.0.1' })
  })

  it('contrôle positif : la même requête passe par un proxy déclaré de confiance', async () => {
    const port = await start({ RMM_CONSOLE_ALLOWED_CIDRS: '10.0.0.0/8', RMM_TRUSTED_PROXIES: '127.0.0.1/32' })
    const res = await get(port, { 'x-forwarded-for': '10.1.2.3' })
    expect(res.status).toBe(200)
    expect(JSON.parse(res.body).clientIp).toBe('10.1.2.3')
  })

  it('webhook Stripe exempté (chemin exact seulement), le reste reste filtré', async () => {
    const port = await start({ RMM_CONSOLE_ALLOWED_CIDRS: '10.0.0.0/8' }, undefined, new Set(['/api/auth/stripe/webhook']))
    expect((await get(port, {}, '/api/auth/stripe/webhook')).status).toBe(200)
    expect((await get(port, {}, '/api/auth/stripe/webhook?x=1')).status).toBe(200)
    expect((await get(port, {}, '/api/auth/stripe/webhook/x')).status).toBe(403)
    expect((await get(port, {}, '/api/auth/stripe')).status).toBe(403)
    expect((await get(port, {})).status).toBe(403)
  })

  it("liste de l'organisation active appliquée en plus de celle de l'instance", async () => {
    const port = await start({}, { enabled: true, allowedCidrs: async (id) => (id === 'org-a' ? ['192.0.2.0/24'] : null) })
    expect((await get(port, {})).status).toBe(403)
  })
})
