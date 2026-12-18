// CDC S14 et lot 1 critère 6 : une requête venant d'une IP non listée est rejetée, même avec un
// `X-Forwarded-For` forgé qui pointe une IP listée. Vérifié sur les fonctions pures ET sur une vraie
// requête HTTP traversant le gestionnaire h3 monté en middleware Nitro.
import { once } from 'node:events'
import { createServer, request, type Server } from 'node:http'
import type { AddressInfo } from 'node:net'

import { createApp, defineEventHandler, toNodeListener } from 'h3'
import { afterEach, describe, expect, it } from 'vitest'

import type { Pool } from 'pg'

import {
  CidrError,
  decide,
  decideOrganization,
  loadIpFilterConfig,
  MalformedForwardedForError,
  normalizeRequestPath,
  organizationCheckApplies,
  parseCidr,
  parseCidrList,
  parseHop,
  parseIp,
  pathForLog,
  resolveClientIp,
  type OrgIpAllowlist,
} from '../../server/lib/ip-filter'
import { createMemoryAuditSink } from '../../server/lib/audit'
import { createRmmAuditSink, createRmmOrgIpAllowlist } from '../../server/lib/rmm-schema'
import { CLIENT_IP_HEADER, createIpFilterHandler, isExemptPath } from '../../server/lib/ip-filter-handler'
import { MCP_IP_EXEMPT_PATHS, MCP_IP_EXEMPT_PREFIXES } from '../../server/lib/mcp-oauth'
import { BRAND_MARK_PATH } from '../../server/lib/email/brand-mark'
import { DOWNLOAD_PAGE_IP_EXEMPT_PATHS, DOWNLOAD_PAGE_IP_EXEMPT_PATTERNS, DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES } from '../../server/lib/download-page-exemptions'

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

  it("un saut illisible venant d'un proxy de confiance est une erreur (jamais l'IP du proxy)", () => {
    // Cas repris de `un_en_tete_illisible_venant_d_un_proxy_est_une_erreur` (crates/server-core/src/ip.rs).
    for (const bad of ['nimporte', '203.0.113.7,,', '[2001:db8::1', '1.2.3.4:http', 'pas-une-ip', '127.1', '0x7f.0.0.1', 'fe80::1%eth0', '[::1]x', '1.2.3.4:123456']) {
      expect(() => resolveClientIp('127.0.0.1', bad, cidrs('127.0.0.1/32')), bad).toThrow(MalformedForwardedForError)
    }
  })

  it('un saut illisible hors de la partie lue (à gauche du client) est ignoré, comme côté Rust', () => {
    expect(resolveClientIp('127.0.0.1', 'nimporte, 198.51.100.7', cidrs('127.0.0.1/32'))?.toString()).toBe('198.51.100.7')
  })

  it('sans proxy de confiance, un en-tête illisible est ignoré', () => {
    expect(resolveClientIp('203.0.113.9', 'nimporte', cidrs('127.0.0.1/32'))?.toString()).toBe('203.0.113.9')
  })

  it('en-tête vide ou blanc : adresse du proxy', () => {
    expect(resolveClientIp('127.0.0.1', '', cidrs('127.0.0.1/32'))?.toString()).toBe('127.0.0.1')
    expect(resolveClientIp('127.0.0.1', ' ', cidrs('127.0.0.1/32'))?.toString()).toBe('127.0.0.1')
  })

  it('IPv6 et adresses avec port sont lues (`ipv6_et_adresses_avec_port_sont_lues`)', () => {
    const trusted = cidrs('2001:db8::/64')
    expect(resolveClientIp('2001:db8::1', '2001:db8:ffff::7', trusted)?.toString()).toBe('2001:db8:ffff::7')
    expect(resolveClientIp('2001:db8::1', '[2001:db8:ffff::8]:4711', trusted)?.toString()).toBe('2001:db8:ffff::8')
    expect(resolveClientIp('2001:db8::1', '203.0.113.9:443', trusted)?.toString()).toBe('203.0.113.9')
    expect(parseHop('[2001:db8::9]').toString()).toBe('2001:db8::9')
  })

  it('IPv4 vue en IPv6 mappée ramenée en IPv4, dans la chaîne aussi', () => {
    expect(resolveClientIp('::ffff:10.0.0.10', '::ffff:203.0.113.7', cidrs('10.0.0.10'))?.toString()).toBe('203.0.113.7')
  })

  it('si tous les sauts sont de confiance, on prend le plus à gauche', () => {
    expect(resolveClientIp('10.0.0.10', '10.0.0.5, 10.0.0.11', cidrs('10.0.0.0/24'))?.toString()).toBe('10.0.0.5')
  })
})

describe('chemin journalisé (pathForLog)', () => {
  it('retire la requête et le fragment, masque le segment qui suit reset-password et invitation', () => {
    expect(pathForLog('/api/auth/reset-password/abc123?callbackURL=/x')).toBe('/api/auth/reset-password/REDACTED')
    expect(pathForLog('/api/auth/verify-email?token=abc&callbackURL=/')).toBe('/api/auth/verify-email')
    expect(pathForLog('/invitation/abc#frag')).toBe('/invitation/REDACTED')
    expect(pathForLog('/invitation/abc/accept')).toBe('/invitation/REDACTED/accept')
    expect(pathForLog('/reset-password')).toBe('/reset-password')
    expect(pathForLog('/reset-password/')).toBe('/reset-password/')
    expect(pathForLog('/api/v1/machines')).toBe('/api/v1/machines')
    expect(pathForLog('/api/auth/reset%2Dpassword/abc')).toBe('/api/auth/reset%2Dpassword/REDACTED')
    expect(pathForLog('/api/auth/Invitation/abc')).toBe('/api/auth/Invitation/REDACTED')
    expect(pathForLog('/api/auth/%E0%A4%A/invitation/x')).toBe('/api/auth/%E0%A4%A/invitation/REDACTED')
  })

  it("masque l'identifiant d'invitation de l'API et les liens à capacité de la page Android (issue #20)", () => {
    expect(pathForLog('/api/console/invitations/abc?k=x')).toBe('/api/console/invitations/REDACTED')
    expect(pathForLog('/d/AbCdEfGhIjKlMnOpQrStUvWxYz012-_9')).toBe('/d/REDACTED')
    expect(pathForLog('/api/v1/download-pages/AbCdEf/link')).toBe('/api/v1/download-pages/REDACTED/link')
    expect(pathForLog('/api/v1/agent-downloads/rmm_apk_abc')).toBe('/api/v1/agent-downloads/REDACTED')
    expect(pathForLog('/api/v1/download-page')).toBe('/api/v1/download-page')
  })
})

describe('chemin de la requête (liste de l’organisation)', () => {
  const exempt = new Set(['/api/auth/get-session'])

  it('normalise décodage, `//`, `.` et `..`', () => {
    expect(normalizeRequestPath('//api//console/members?x=1')).toBe('/api/console/members')
    expect(normalizeRequestPath('/%61pi/console/members')).toBe('/api/console/members')
    expect(normalizeRequestPath('/x/../api/./console/members')).toBe('/api/console/members')
    expect(normalizeRequestPath('/x/%2e%2e/api/console')).toBe('/api/console')
    expect(normalizeRequestPath('/x/%252e%252e/api/console')).toBe('/api/console')
    expect(normalizeRequestPath('/%E0%A4%A')).toBeNull()
  })

  it('contournements du préfixe /api/ : la liste s’applique quand même', () => {
    for (const path of ['/api/console/members', '//api/console/members', '/%61pi/console/members', '/x/../api/console/members', '/API/console/members', '/%E0%A4%A/api', '/api/auth/get-session/../../console/members', '/api/auth/get-session/']) {
      expect(organizationCheckApplies(path, exempt), path).toBe(true)
    }
  })

  it('exemption au chemin exact seulement ; les pages et fichiers ne sont pas concernés', () => {
    expect(organizationCheckApplies('/api/auth/get-session', exempt)).toBe(false)
    expect(organizationCheckApplies('/api/auth/get-session?disableCookieCache=true', exempt)).toBe(false)
    expect(organizationCheckApplies('/devices', exempt)).toBe(false)
    expect(organizationCheckApplies('/_nuxt/entry.js', exempt)).toBe(false)
  })
})

describe('liste de l’organisation (règle de evaluate_allowlist)', () => {
  it('aucune entrée : non restreinte ; toutes expirées : fermée ; sinon la liste', () => {
    expect(decideOrganization(parseIp('203.0.113.9'), null).allowed).toBe(true)
    expect(decideOrganization(parseIp('203.0.113.9'), [])).toEqual({ allowed: false, clientIp: '203.0.113.9', reason: 'all-expired' })
    expect(decideOrganization(parseIp('203.0.113.9'), ['203.0.113.0/24']).allowed).toBe(true)
    expect(decideOrganization(parseIp('198.51.100.1'), ['203.0.113.0/24']).allowed).toBe(false)
  })

  function fakePool(handler: (sql: string) => unknown): Pool {
    return { query: async (sql: string) => handler(sql) } as unknown as Pool
  }

  it('table absente (to_regclass nul) : null ; entrées toutes expirées : [] (pas « non restreinte »)', async () => {
    const absent = createRmmOrgIpAllowlist(fakePool(() => ({ rows: [{ exists: false }] })), 'rmm')
    expect(await absent.allowedCidrs('org-a')).toBeNull()

    const expired = createRmmOrgIpAllowlist(
      fakePool((sql) => (sql.includes('to_regclass') ? { rows: [{ exists: true }] } : { rows: [{ cidr: '198.51.100.7/32', active: false }] })),
      'rmm',
    )
    expect(await expired.allowedCidrs('org-a')).toEqual([])
  })

  it('erreur SQL de la sonde : remontée (jamais « table absente » donc ouverte)', async () => {
    const broken = createRmmOrgIpAllowlist(
      fakePool(() => {
        throw new Error('connexion refusée')
      }),
      'rmm',
    )
    await expect(broken.allowedCidrs('org-a')).rejects.toThrow('connexion refusée')

    // L'audit, lui, garde l'entrée dans son puits de repli plutôt que de la perdre.
    const fallback = createMemoryAuditSink()
    const sink = createRmmAuditSink(
      fakePool(() => {
        throw new Error('connexion refusée')
      }),
      fallback,
    )
    await sink.record({ occurredAt: new Date().toISOString(), action: 'member.invite', result: 'success', actor: { userId: 'u1', email: null }, organizationId: 'org-a', target: { type: 'invitation', id: 'i1' }, ip: null, details: {} })
    expect(fallback.entries).toHaveLength(1)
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

  const rejected: { clientIp: string | null; path: string; reason: string }[] = []

  async function start(env: Record<string, string>, orgAllowlist?: OrgIpAllowlist, exemptPaths?: ReadonlySet<string>, exemptPrefixes?: readonly string[], exemptPatterns?: readonly RegExp[], closedOrganization?: (id: string) => Promise<boolean>) {
    rejected.length = 0
    const app = createApp()
    app.use(
      createIpFilterHandler({
        config: loadIpFilterConfig(env),
        orgAllowlist: orgAllowlist ?? { enabled: false, allowedCidrs: async () => null },
        activeOrganization: async () => 'org-a',
        exemptPaths,
        exemptPrefixes,
        exemptPatterns,
        closedOrganization,
        onReject: (info) => rejected.push(info),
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

  it('#234 : organisation active résiliée → 403 ORGANIZATION_CLOSED ; état illisible → 503 ; autre organisation ouverte', async () => {
    const open = { enabled: true, allowedCidrs: async () => null }
    let port = await start({}, open, undefined, undefined, undefined, async (id) => id === 'org-a')
    const closed = await get(port, {})
    expect(closed.status).toBe(403)
    expect(closed.body).toContain('ORGANIZATION_CLOSED')
    expect(rejected.at(-1)?.reason).toBe('organization:closed')
    server?.close()
    await once(server as Server, 'close')
    port = await start({}, open, undefined, undefined, undefined, async () => {
      throw new Error('base injoignable')
    })
    expect((await get(port, {})).status).toBe(503)
    server?.close()
    await once(server as Server, 'close')
    port = await start({}, open, undefined, undefined, undefined, async (id) => id === 'org-b')
    expect((await get(port, {})).status).toBe(200)
  })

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

  it('MCP (spec §4.4) : points OAuth appelés par les serveurs des clients hors listes, le navigateur filtré', async () => {
    // Liste de l'instance ET liste de l'organisation active, toutes deux fermées à 127.0.0.1.
    const port = await start({ RMM_CONSOLE_ALLOWED_CIDRS: '10.0.0.0/8' }, { enabled: true, allowedCidrs: async () => ['192.0.2.0/24'] }, new Set(['/api/auth/stripe/webhook', ...MCP_IP_EXEMPT_PATHS]), MCP_IP_EXEMPT_PREFIXES)
    const open = [
      '/.well-known/oauth-protected-resource',
      '/.well-known/oauth-protected-resource/mcp',
      '/.well-known/oauth-authorization-server',
      '/.well-known/oauth-authorization-server/api/auth',
      '/.well-known/openid-configuration',
      '/.well-known/openid-configuration/api/auth',
      '/api/auth/oauth2/register',
      '/api/auth/oauth2/token',
      '/api/auth/oauth2/revoke',
      '/api/auth/jwks',
    ]
    for (const path of open) expect((await get(port, {}, path)).status, path).toBe(200)
    const filtered = [
      '/login',
      '/consent?client_id=x&sig=y',
      '/api/auth/oauth2/authorize?client_id=x',
      '/api/auth/oauth2/consent',
      '/api/auth/oauth2/continue',
      '/api/auth/oauth2/userinfo',
      '/api/console/members',
      '/api/console/mcp-clients',
      '/api/auth/token',
      '/api/auth/jwks/x',
      '/.well-known/oauth-protected-resource/../../api/console/members',
      '/.well-known/oauth-protected-resource/%2e%2e/%2e%2e/login',
      '/.well-known/oauth-protected-resourcex',
      '/.well-known/other',
    ]
    for (const path of filtered) expect((await get(port, {}, path)).status, path).toBe(403)
  })

  it('page de téléchargement Android (ADR 0027) : page, appels publics, lien et fichiers hors listes ; le reste filtré', async () => {
    // Liste de l'instance ET liste de l'organisation active, toutes deux fermées à 127.0.0.1.
    const port = await start(
      { RMM_CONSOLE_ALLOWED_CIDRS: '10.0.0.0/8' },
      { enabled: true, allowedCidrs: async () => ['192.0.2.0/24'] },
      new Set(['/api/auth/stripe/webhook', ...DOWNLOAD_PAGE_IP_EXEMPT_PATHS]),
      DOWNLOAD_PAGE_IP_EXEMPT_PREFIXES,
      DOWNLOAD_PAGE_IP_EXEMPT_PATTERNS,
    )
    const slug = 'AbCdEfGhIjKlMnOpQrStUvWxYz012-_9'
    const token = `rmm_apk_${'a'.repeat(40)}-_Z`
    const open = [
      `/d/${slug}`,
      `/d/${slug}?lang=en`,
      `/api/v1/download-pages/${slug}`,
      `/api/v1/download-pages/${slug}/link`,
      `/api/v1/agent-downloads/${token}`,
      '/_nuxt/entry.Bx1.js',
      '/_nuxt/builds/latest.json?1764633600000',
      '/_nuxt/builds/meta/6fa1fe32-4ce9-4933-8c08-87131a009075.json',
      '/fonts/Geist-400.woff2',
      '/favicon.svg',
      '/favicon.ico',
      '/apple-touch-icon.png',
      '/brand/PALMI_logo_couleur.svg',
      '/api/_nuxt_icon/material-symbols.json?icons=download',
    ]
    for (const path of open) expect((await get(port, {}, path)).status, path).toBe(200)
    const filtered = [
      '/login',
      '/',
      '/api/auth/get-session',
      '/api/v1/machines',
      '/api/v1/download-page',
      '/api/v1/download-page/regenerate',
      '/api/v1/download-pages',
      `/api/v1/download-pages/${slug}/x`,
      `/api/v1/download-pages/${slug}/link/x`,
      `/api/v1/download-pages/${slug.slice(1)}`,
      `/api/v1/download-pages/${slug}A`,
      `/api/v1/agent-downloads/${token.slice(1)}`,
      `/api/v1/agent-downloads/rmm_pkg_${'a'.repeat(43)}`,
      `/d/${slug}/x`,
      `/d/${slug.slice(1)}`,
      `/D/${slug}`,
      '/d/',
      // Contournements : décodage, `//`, `..` (chemin normalisé avant le test). `/%64/<identifiant>`
      // n'en est pas un : h3 décode les caractères non réservés avant le filtre, et la requête désigne
      // la même page exemptée (vérifié plus bas) ; `isExemptPath` seul le refuse (test suivant).
      `//d/${slug}`,
      `/d/${slug}/../../api/console/members`,
      `/d/${slug}/%2e%2e/%2e%2e/login`,
      `/api/v1/download-pages/${slug}/../../machines`,
      '/_nuxt/../api/console/members',
      '/_nuxt/%2e%2e/login',
      '/fonts/..%2flogin',
      '/_nuxtx/a.js',
      '/favicon.svg/x',
      '/favicon.ico/x',
      '/brandx/a.svg',
      '/brand/../login',
      '/brand/%2e%2e/login',
    ]
    for (const path of filtered) expect((await get(port, {}, path)).status, path).toBe(403)
    expect((await get(port, {}, `/%64/${slug}`)).status).toBe(200)
    expect((await get(port, {}, '/%64/../login')).status).toBe(403)
  })

  it('signe des courriels (#138) : le PNG exact hors listes, ses voisins filtrés', async () => {
    // Proxy d'images d'un webmail : ni dans la liste de l'instance, ni dans celle d'une organisation.
    const port = await start(
      { RMM_CONSOLE_ALLOWED_CIDRS: '10.0.0.0/8' },
      { enabled: true, allowedCidrs: async () => ['192.0.2.0/24'] },
      new Set(['/api/auth/stripe/webhook', BRAND_MARK_PATH]),
    )
    expect((await get(port, {}, BRAND_MARK_PATH)).status).toBe(200)
    expect((await get(port, {}, `${BRAND_MARK_PATH}?v=1`)).status).toBe(200)
    for (const path of ['/email', '/email/', '/email/autre.png', `${BRAND_MARK_PATH}x`, `${BRAND_MARK_PATH}/x`, '/email/../login', '/email/%2e%2e/api/v1/machines', `/${BRAND_MARK_PATH}`, '/EMAIL/rmm-hub.png']) {
      expect((await get(port, {}, path)).status, path).toBe(403)
    }
  })

  it('isExemptPath : motifs ancrés sur un chemin déjà normal', () => {
    const patterns = [/^\/d\/[a-z]{3}$/]
    expect(isExemptPath('/d/abc?x=1', undefined, undefined, patterns)).toBe(true)
    expect(isExemptPath('/d/abcd', undefined, undefined, patterns)).toBe(false)
    expect(isExemptPath('//d/abc', undefined, undefined, patterns)).toBe(false)
    expect(isExemptPath('/%64/abc', undefined, undefined, patterns)).toBe(false)
    expect(isExemptPath('/d/x/../abc', undefined, undefined, patterns)).toBe(false)
  })

  it('isExemptPath : chemin exact, ou préfixe sur un chemin déjà normal', () => {
    const exact = new Set(['/a/b'])
    expect(isExemptPath('/a/b?x=1', exact, undefined)).toBe(true)
    expect(isExemptPath('/a/b/c', exact, undefined)).toBe(false)
    expect(isExemptPath('/p', undefined, ['/p'])).toBe(true)
    expect(isExemptPath('/p/q?r=1', undefined, ['/p'])).toBe(true)
    expect(isExemptPath('/pq', undefined, ['/p'])).toBe(false)
    expect(isExemptPath('/p/../q', undefined, ['/p'])).toBe(false)
    expect(isExemptPath('/p//q', undefined, ['/p'])).toBe(false)
    expect(isExemptPath('/p/%2e%2e/q', undefined, ['/p'])).toBe(false)
  })

  it("liste de l'organisation active appliquée en plus de celle de l'instance", async () => {
    const port = await start({}, { enabled: true, allowedCidrs: async (id) => (id === 'org-a' ? ['192.0.2.0/24'] : null) })
    expect((await get(port, {})).status).toBe(403)
  })

  it("liste de l'organisation dont toutes les entrées ont expiré : 403 (fermée, comme côté Rust)", async () => {
    const port = await start({}, { enabled: true, allowedCidrs: async () => [] })
    expect((await get(port, {})).status).toBe(403)
  })

  it("liste de l'organisation illisible (base en erreur) : 503, jamais ouverte", async () => {
    const port = await start(
      {},
      {
        enabled: true,
        allowedCidrs: async () => {
          throw new Error('base injoignable')
        },
      },
    )
    expect((await get(port, {})).status).toBe(503)
  })

  it('journal des refus : ni chaîne de requête, ni jeton de réinitialisation, ni identifiant d’invitation', async () => {
    const port = await start({ RMM_CONSOLE_ALLOWED_CIDRS: '10.0.0.0/8' })
    const secret = 'jeton-temoin-5f3a9c'
    for (const path of [
      `/api/auth/reset-password/${secret}?callbackURL=%2Freset-password`,
      `/reset-password?token=${secret}`,
      `/api/auth/verify-email?token=${secret}&callbackURL=%2F`,
      `/invitation/${secret}`,
      `/api/auth/RESET-PASSWORD/${secret}`,
      `/api/auth/reset%2Dpassword/${secret}`,
    ]) {
      expect((await get(port, {}, path)).status).toBe(403)
    }
    expect(rejected.map((r) => r.path)).toEqual([
      '/api/auth/reset-password/REDACTED',
      '/reset-password',
      '/api/auth/verify-email',
      '/invitation/REDACTED',
      '/api/auth/RESET-PASSWORD/REDACTED',
      // h3 rend le chemin décodé (`%2D` → `-`) : masqué de toute façon (encodé : test de pathForLog).
      '/api/auth/reset-password/REDACTED',
    ])
    expect(JSON.stringify(rejected)).not.toContain(secret)
  })

  it('X-Forwarded-For illisible venant du proxy de confiance : 400', async () => {
    const port = await start({ RMM_TRUSTED_PROXIES: '127.0.0.1/32' })
    expect((await get(port, { 'x-forwarded-for': 'nimporte' })).status).toBe(400)
    expect((await get(port, { 'x-forwarded-for': '203.0.113.7,,' })).status).toBe(400)
    const ok = await get(port, { 'x-forwarded-for': '203.0.113.9:443' })
    expect(ok.status).toBe(200)
    expect(JSON.parse(ok.body).clientIp).toBe('203.0.113.9')
  })
})
