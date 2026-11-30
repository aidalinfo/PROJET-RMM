// Serveur d'autorisation du MCP (spec 2026-11-30-mcp-design §4.1) : gardes pures de l'inscription
// dynamique, des routes de gestion des clients, de la découverte, configuration et description d'audit.
// Le parcours complet sur Better Auth réel est dans tests/integration/mcp-oauth.spec.ts.
import { isAPIError } from 'better-auth/api'
import { describe, expect, it } from 'vitest'

import { describeAuthAction } from '../../server/lib/audit'
import { ConfigError, DEFAULT_MCP_REDIRECT_ORIGINS, loadConfig, mcpResourceUrl, parseMcpRedirectOrigins } from '../../server/lib/config'
import {
  assertMcpRegistration,
  isAllowedRedirect,
  isOpenOAuthPath,
  issuerPathSegment,
  MCP_ACTIONS_SCOPE,
  MCP_OAUTH_SCOPES,
  normalizeMcpRegistration,
  protectedResourceDocument,
  requestedScopes,
  sameRedirect,
} from '../../server/lib/mcp-oauth'

const ORIGINS = ['https://claude.ai', 'https://claude.com']

function errorOf(fn: () => void): { status: unknown; body: unknown } | null {
  try {
    fn()
    return null
  } catch (error) {
    if (!isAPIError(error)) throw error
    return { status: error.status, body: error.body }
  }
}

describe('portées (MCP v2, spec 2026-11-30-mcp-v2-actions §4.4)', () => {
  it('`rmm:actions` est une portée du fournisseur, à côté des portées OpenID', () => {
    expect(MCP_ACTIONS_SCOPE).toBe('rmm:actions')
    expect([...MCP_OAUTH_SCOPES]).toEqual(['openid', 'profile', 'email', 'offline_access', 'rmm:actions'])
  })
  it('portées d’une demande : séparées par des espaces, sans doublon ni vide', () => {
    expect(requestedScopes('openid  profile rmm:actions openid')).toEqual(['openid', 'profile', 'rmm:actions'])
    expect(requestedScopes('')).toEqual([])
    expect(requestedScopes(null)).toEqual([])
    expect(requestedScopes(undefined)).toEqual([])
  })
})

describe('isOpenOAuthPath', () => {
  it('points du protocole ouverts, gestion des clients fermée', () => {
    for (const p of ['/oauth2/authorize', '/oauth2/token', '/oauth2/register', '/oauth2/consent', '/oauth2/revoke', '/oauth2/userinfo', '/oauth2/continue']) {
      expect(isOpenOAuthPath(p), p).toBe(true)
    }
    for (const p of ['/oauth2/end-session', '/oauth2/end-session/confirm', '/oauth2/create-client', '/oauth2/update-client', '/oauth2/client/rotate-secret', '/oauth2/delete-client', '/oauth2/get-clients', '/oauth2/get-consents', '/oauth2/update-consent', '/oauth2/delete-consent', '/admin/oauth2/create-client', '/admin/oauth2/resources']) {
      expect(isOpenOAuthPath(p), p).toBe(false)
    }
  })
  it('les autres chemins de Better Auth ne sont pas concernés', () => {
    expect(isOpenOAuthPath('/sign-in/email')).toBe(true)
    expect(isOpenOAuthPath('/token')).toBe(true)
    expect(isOpenOAuthPath('/jwks')).toBe(true)
  })
})

describe('URL de retour à l’inscription dynamique', () => {
  it('boucle locale en http, ou origine déclarée en https', () => {
    expect(isAllowedRedirect('http://127.0.0.1:53682/callback', ORIGINS)).toBe(true)
    expect(isAllowedRedirect('http://localhost:8080/cb', ORIGINS)).toBe(true)
    expect(isAllowedRedirect('http://[::1]:9/cb', ORIGINS)).toBe(true)
    expect(isAllowedRedirect('https://claude.ai/api/mcp/auth_callback', ORIGINS)).toBe(true)
  })
  it('refuse le reste', () => {
    expect(isAllowedRedirect('https://evil.example/cb', ORIGINS)).toBe(false)
    expect(isAllowedRedirect('http://claude.ai/cb', ORIGINS)).toBe(false)
    expect(isAllowedRedirect('https://claude.ai.evil.example/cb', ORIGINS)).toBe(false)
    expect(isAllowedRedirect('https://user:pw@claude.ai/cb', ORIGINS)).toBe(false)
    expect(isAllowedRedirect('http://127.0.0.1:1/cb,https://evil.example/cb', ORIGINS)).toBe(false)
    expect(isAllowedRedirect('pas une url', ORIGINS)).toBe(false)
    expect(isAllowedRedirect('https://claude.com/cb', [])).toBe(false)
  })
  it('assertMcpRegistration : 400 invalid_redirect_uri ou invalid_client_metadata', () => {
    const base = { client_name: 'x', token_endpoint_auth_method: 'none' }
    expect(errorOf(() => assertMcpRegistration({ ...base, redirect_uris: ['http://127.0.0.1:3/cb'] }, ORIGINS))).toBeNull()
    expect(errorOf(() => assertMcpRegistration({ ...base, redirect_uris: ['https://claude.ai/api/mcp/auth_callback'] }, ORIGINS))).toBeNull()
    for (const body of [{ ...base, redirect_uris: ['https://evil.example/cb'] }, { ...base, redirect_uris: [] }, { ...base }, { ...base, redirect_uris: ['http://127.0.0.1/cb'], post_logout_redirect_uris: ['https://evil.example/'] }]) {
      expect(errorOf(() => assertMcpRegistration(body, ORIGINS))).toMatchObject({ status: 'BAD_REQUEST', body: { error: 'invalid_redirect_uri' } })
    }
    for (const field of ['jwks_uri', 'backchannel_logout_uri']) {
      expect(errorOf(() => assertMcpRegistration({ ...base, redirect_uris: ['http://127.0.0.1/cb'], [field]: 'https://evil.example/x' }, ORIGINS))).toMatchObject({ status: 'BAD_REQUEST', body: { error: 'invalid_client_metadata' } })
    }
  })
  it('normalizeMcpRegistration : client de bureau en boucle locale ⇒ natif, rien d’autre', () => {
    expect(normalizeMcpRegistration({ redirect_uris: ['http://127.0.0.1:3/cb'] })).toEqual({ redirect_uris: ['http://127.0.0.1:3/cb'], application_type: 'native' })
    expect(normalizeMcpRegistration({ redirect_uris: ['http://127.0.0.1:3/cb'], application_type: 'web' })).toBeNull()
    expect(normalizeMcpRegistration({ redirect_uris: ['https://claude.ai/cb'] })).toBeNull()
    expect(normalizeMcpRegistration({ redirect_uris: ['http://127.0.0.1:3/cb', 'https://claude.ai/cb'] })).toBeNull()
    expect(normalizeMcpRegistration(null)).toBeNull()
  })
  it('sameRedirect : identique, ou boucle locale au port près', () => {
    expect(sameRedirect('https://claude.ai/cb', 'https://claude.ai/cb')).toBe(true)
    expect(sameRedirect('http://127.0.0.1:1/cb', 'http://127.0.0.1:53682/cb')).toBe(true)
    expect(sameRedirect('http://127.0.0.1:1/cb', 'http://127.0.0.1:1/autre')).toBe(false)
    expect(sameRedirect('http://127.0.0.1:1/cb', 'http://localhost:1/cb')).toBe(false)
    expect(sameRedirect('https://claude.ai/cb', 'https://claude.ai/cb2')).toBe(false)
  })
})

describe('découverte', () => {
  it('document RFC 9728 de la ressource', () => {
    expect(protectedResourceDocument('https://c.example/mcp', 'https://c.example')).toEqual({
      resource: 'https://c.example/mcp',
      authorization_servers: ['https://c.example'],
      scopes_supported: ['openid', 'profile', 'email', 'offline_access', 'rmm:actions'],
      bearer_methods_supported: ['header'],
    })
  })
  it('segment de l’émetteur inséré par les clients', () => {
    expect(issuerPathSegment('https://c.example')).toBe('')
    expect(issuerPathSegment('https://c.example/')).toBe('')
    expect(issuerPathSegment('https://c.example/api/auth')).toBe('api/auth')
    expect(issuerPathSegment('pas une url')).toBe('')
  })
})

describe('configuration du MCP', () => {
  const base = { DATABASE_URL: 'postgres://x', BETTER_AUTH_URL: 'https://console.example.test/', BETTER_AUTH_SECRET: 'x'.repeat(32) }
  it('ressource <baseUrl>/mcp et origines par défaut', () => {
    const c = loadConfig(base)
    expect(c.mcpResource).toBe('https://console.example.test/mcp')
    expect(c.mcpRedirectOrigins).toEqual(['https://claude.ai', 'https://claude.com', 'https://chatgpt.com'])
    expect(mcpResourceUrl('https://x.example//')).toBe('https://x.example/mcp')
  })
  it('RMM_MCP_REDIRECT_ORIGINS : origines HTTPS exactes, vide = boucle locale seule', () => {
    expect(parseMcpRedirectOrigins(undefined)).toEqual([...DEFAULT_MCP_REDIRECT_ORIGINS])
    expect(parseMcpRedirectOrigins('')).toEqual([])
    expect(parseMcpRedirectOrigins(' https://a.example , https://b.example,https://a.example ')).toEqual(['https://a.example', 'https://b.example'])
    for (const bad of ['http://a.example', 'https://a.example/', 'https://a.example/cb', 'a.example']) {
      expect(() => parseMcpRedirectOrigins(bad), bad).toThrow(ConfigError)
    }
    expect(() => loadConfig({ ...base, RMM_MCP_REDIRECT_ORIGINS: 'https://evil.example/x' })).toThrow(ConfigError)
  })
})

describe('audit du serveur d’autorisation', () => {
  it('inscription d’un client', () => {
    expect(describeAuthAction('/oauth2/register', { client_name: 'Claude Code' }, { client_id: 'abc' })).toEqual({
      action: 'mcp_client.register',
      targetType: 'oauth_client',
      targetId: 'abc',
      organizationId: null,
      details: { clientName: 'Claude Code' },
    })
  })
  it('consentement accordé ou refusé ; le client n’est jamais lu dans une demande NON vérifiée', () => {
    const q = 'response_type=code&client_id=cli-1&sig=xyz'
    // auth.ts le renseigne après vérification de la signature (tests/integration/mcp-oauth.spec.ts).
    expect(describeAuthAction('/oauth2/consent', { accept: true, oauth_query: q }, { redirect: true, url: 'x' })).toMatchObject({ action: 'mcp_client.consent', targetId: null, details: { accepted: 'true' } })
    expect(describeAuthAction('/oauth2/consent', { accept: false, oauth_query: q }, undefined)).toMatchObject({ action: 'mcp_client.consent', targetId: null, details: { accepted: 'false' } })
  })
})

describe('écrans de connexion et de consentement', () => {
  it('jamais affichés dans un cadre (nuxt.config.ts, routeRules)', async () => {
    const { readFileSync } = await import('node:fs')
    const config = readFileSync(new URL('../../nuxt.config.ts', import.meta.url), 'utf8')
    expect(config).toContain(`const NO_FRAMING = { 'X-Frame-Options': 'DENY', 'Content-Security-Policy': "frame-ancestors 'none'" }`)
    for (const route of ["'/consent': { headers: NO_FRAMING }", "'/login': { headers: NO_FRAMING }", "'/login/**': { headers: NO_FRAMING }"]) {
      expect(config).toContain(route)
    }
  })
})

describe('exemptions MCP de la liste d’IP de la console', () => {
  it('seulement quand le MCP est servi (RMM_MCP_RESOURCE), comme Caddy', async () => {
    const { mcpIpExemptions, MCP_IP_EXEMPT_PATHS, MCP_IP_EXEMPT_PREFIXES } = await import('../../server/lib/mcp-oauth')
    expect(mcpIpExemptions({})).toEqual({ paths: new Set(), prefixes: [] })
    expect(mcpIpExemptions({ RMM_MCP_RESOURCE: '  ' })).toEqual({ paths: new Set(), prefixes: [] })
    expect(mcpIpExemptions({ RMM_MCP_RESOURCE: 'https://console.example/mcp' })).toEqual({ paths: MCP_IP_EXEMPT_PATHS, prefixes: MCP_IP_EXEMPT_PREFIXES })
  })
})
