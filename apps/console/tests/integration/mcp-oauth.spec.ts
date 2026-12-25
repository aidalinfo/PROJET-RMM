// Serveur d'autorisation OAuth 2.1 du serveur MCP (spec 2026-11-30-mcp-design §4.1), Better Auth réel
// sur PostgreSQL : le parcours que suit un client MCP (Claude Code) — découverte, inscription
// dynamique, autorisation (renvoi vers /login sans session), connexion, écran de consentement IMPOSÉ,
// décision, échange du code avec PKCE, rafraîchissement, révocation — et le CONTRAT du jeton d'accès
// avec rmm-server : JWT EdDSA signé par le plugin `jwt` (vérifiable par /api/auth/jwks), `iss` =
// émetteur de la console, `aud` = `<baseUrl>/mcp`, 300 s, `orgs` = organisations de la personne dont
// l'accès des agents IA est activé (`rmm.org_ai_access`).
import { createHash, createPublicKey, randomBytes, verify } from 'node:crypto'

import { createApp, createRouter, toWebHandler } from 'h3'
import { makeSignature } from 'better-auth/crypto'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink, IMPERSONATION_REFUSAL_ACTION } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { checkSchemaName, createPool } from '../../server/lib/db'
import { createImpersonationGuardHandler } from '../../server/lib/impersonation-guard'
import { createMemoryMailer } from '../../server/lib/mailer'
import {
  createIssuerMetadataHandler,
  createMcpClientRevokeHandler,
  createMcpClientsListHandler,
  createMcpConsentHandler,
  createProtectedResourceHandler,
} from '../../server/lib/mcp-handlers'
import type { OrgIpAllowlist } from '../../server/lib/ip-filter'
import { createAiAccessReader, createRmmOrgIpAllowlist, type AiAccessReader } from '../../server/lib/rmm-schema'
import { ensureMcpClientScopes } from '../../server/lib/mcp-oauth'
import { migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client, totp, uniqueTestIp, type WebHandler } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Mcp-${randomBytes(9).toString('base64url')}!7`
const SECRET = randomBytes(32).toString('base64url')
/** Schéma propre à la suite pour `org_ai_access` (DDL du contrat avec rmm-server) : rien de partagé. */
const AI_SCHEMA = checkSchemaName(`mcp_test_${RUN}`)
const RESOURCE = `${BASE_URL}/mcp`
const REDIRECT = 'http://127.0.0.1:53682/callback'
const email = (key: string) => `${key}-${RUN}@mcp.example`

let pool: pg.Pool
let auth: Auth
let aiAccess: AiAccessReader
/** Listes d'IP par organisation (table du schéma de la suite) ; `allowlistBroken` simule une base en erreur. */
let allowlistBroken = false
let orgAllowlist: OrgIpAllowlist
/** Requête web : `/api/auth/*` vers Better Auth, le reste vers les routes Nitro montées comme en production. */
let server: WebHandler
let savedJwks: unknown[] = []
const audit = createMemoryAuditSink()
const users: Record<string, string> = {}
const orgs: Record<string, string> = {}
const clients: string[] = []

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  // Le fournisseur signe avec la clé `jwks` la plus récente : une clé laissée par une autre suite,
  // chiffrée avec un autre secret, ferait échouer la signature (même précaution que c3-console.spec.ts).
  savedJwks = (await pool.query(`select * from "jwks"`)).rows
  await pool.query(`delete from "jwks"`)
  await pool.query(`create schema ${AI_SCHEMA}`)
  await pool.query(
    `create table ${AI_SCHEMA}.org_ai_access (org_id text primary key, enabled boolean not null default false, updated_at timestamptz, updated_by text)`,
  )
  aiAccess = createAiAccessReader(pool, AI_SCHEMA)
  // Même DDL utile que `rmm.ip_allowlist_entries` (migration 0004) : organisation, plage, échéance.
  await pool.query(`create table ${AI_SCHEMA}.ip_allowlist_entries (organization_id text not null, cidr cidr not null, expires_at timestamptz)`)
  const allowlist = createRmmOrgIpAllowlist(pool, AI_SCHEMA)
  orgAllowlist = {
    enabled: true,
    allowedCidrs: (organizationId) => (allowlistBroken ? Promise.reject(new Error('base des listes en panne (test)')) : allowlist.allowedCidrs(organizationId)),
  }
  auth = createAuth({
    config: { baseUrl: BASE_URL, secret: SECRET, jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false, mcpRedirectOrigins: ['https://claude.ai'], mcpEnabled: true },
    pool,
    mailer: createMemoryMailer(),
    audit,
    aiAccess,
    orgAllowlist,
  })

  const router = createRouter()
  router.get('/.well-known/oauth-protected-resource', createProtectedResourceHandler({ auth: () => auth, enabled: () => true, resource: () => RESOURCE }))
  router.get('/.well-known/oauth-protected-resource/**:path', createProtectedResourceHandler({ auth: () => auth, enabled: () => true, resource: () => RESOURCE, insertedPath: true }))
  router.get('/.well-known/oauth-authorization-server', createIssuerMetadataHandler({ auth: () => auth, enabled: () => true, document: 'oauth-authorization-server' }))
  router.get('/.well-known/oauth-authorization-server/**:path', createIssuerMetadataHandler({ auth: () => auth, enabled: () => true, document: 'oauth-authorization-server', insertedPath: true }))
  router.get('/.well-known/openid-configuration', createIssuerMetadataHandler({ auth: () => auth, enabled: () => true, document: 'openid-configuration' }))
  router.get('/api/console/mcp-consent', createMcpConsentHandler({ auth: () => auth, aiAccess: () => aiAccess, orgAllowlist: () => orgAllowlist }))
  router.get('/api/console/mcp-clients', createMcpClientsListHandler({ auth: () => auth, pool: () => pool }))
  router.delete('/api/console/mcp-clients/:clientId', createMcpClientRevokeHandler({ auth: () => auth, pool: () => pool, audit: () => audit }))
  const app = createApp()
  app.use(createImpersonationGuardHandler({ auth: () => auth, pool: () => pool, audit: () => audit }))
  app.use(router)
  const web = toWebHandler(app)
  server = (request) => (new URL(request.url).pathname.startsWith('/api/auth/') ? auth.handler(request) : web(request))

  const ctx = await auth.$context
  for (const key of ['alice', 'bob', 'carol', 'dave', 'erin', 'frank', 'gina', 'hugo', 'ines', 'jules', 'kim', 'lena', 'admin']) {
    const created = await ctx.internalAdapter.createUser({ email: email(key), name: `${key} ${RUN}`, emailVerified: true, role: key === 'admin' ? 'admin' : 'user' }, { method: 'admin' })
    await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
    users[key] = created.id
  }
  const create = async (slug: string, owner: string) => {
    const org = await auth.api.createOrganization({ body: { name: `MCP ${slug} ${RUN}`, slug: `mcp-${slug}-${RUN}`, userId: users[owner], metadata: { rmm: { kind: 'client' } } } })
    if (!org) throw new Error(`organisation ${slug} non créée`)
    return org.id
  }
  // Alice : propriétaire de A (accès IA activé), de B (désactivé), technicienne de C (aucune ligne).
  orgs.a = await create('a', 'alice')
  orgs.b = await create('b', 'alice')
  orgs.c = await create('c', 'bob')
  await auth.api.addMember({ body: { userId: users.alice as string, role: 'technician', organizationId: orgs.c as string } })
  await pool.query(`insert into ${AI_SCHEMA}.org_ai_access (org_id, enabled, updated_at) values ($1, true, now()), ($2, false, now())`, [orgs.a, orgs.b])
})

afterAll(async () => {
  if (!pool) return
  const userIds = Object.values(users)
  const orgIds = Object.values(orgs)
  await pool.query(`delete from "oauthAccessToken" where "clientId" = any($1) or "userId" = any($2)`, [clients, userIds])
  await pool.query(`delete from "oauthRefreshToken" where "clientId" = any($1) or "userId" = any($2)`, [clients, userIds])
  await pool.query(`delete from "oauthConsent" where "clientId" = any($1) or "userId" = any($2)`, [clients, userIds])
  await pool.query(`delete from "oauthClientResource" where "clientId" = any($1)`, [clients])
  await pool.query(`delete from "oauthClient" where "clientId" = any($1)`, [clients])
  await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [orgIds, userIds])
  await pool.query(`delete from "organization" where "id" = any($1)`, [orgIds])
  await pool.query(`delete from "session" where "userId" = any($1)`, [userIds])
  await pool.query(`delete from "account" where "userId" = any($1)`, [userIds])
  await pool.query(`delete from "twoFactor" where "userId" = any($1)`, [userIds])
  await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
  await pool.query(`drop schema if exists ${AI_SCHEMA} cascade`)
  await pool.query(`delete from "jwks"`)
  await pool.query(`insert into "jwks" select * from json_populate_recordset(null::"jwks", $1::json)`, [JSON.stringify(savedJwks)])
  await pool.end()
})

type Resp = { status: number; json: any; headers: Headers }

async function readJson(res: Response): Promise<Resp> {
  const text = await res.text()
  let json: unknown = null
  try {
    json = text ? JSON.parse(text) : null
  } catch {
    json = text
  }
  return { status: res.status, json, headers: res.headers }
}

/** Requête anonyme (serveur d'un client MCP) : sans cookie, avec sa propre adresse. */
async function anonymous(method: 'GET' | 'POST', path: string, body?: Record<string, unknown> | URLSearchParams): Promise<Resp> {
  const headers = new Headers({ 'x-rmm-client-ip': uniqueTestIp() })
  let payload: string | undefined
  if (body instanceof URLSearchParams) {
    headers.set('content-type', 'application/x-www-form-urlencoded')
    payload = body.toString()
  } else if (body) {
    headers.set('content-type', 'application/json')
    payload = JSON.stringify(body)
  }
  return readJson(await server(new Request(`${BASE_URL}${path}`, { method, headers, body: payload })))
}

const pkce = () => {
  const verifier = randomBytes(32).toString('base64url')
  return { verifier, challenge: createHash('sha256').update(verifier).digest('base64url') }
}

async function registerClient(name = `Claude Code (test ${RUN})`): Promise<string> {
  const res = await anonymous('POST', '/api/auth/oauth2/register', {
    client_name: name,
    redirect_uris: [REDIRECT],
    token_endpoint_auth_method: 'none',
    grant_types: ['authorization_code', 'refresh_token'],
    response_types: ['code'],
  })
  expect(res.status, JSON.stringify(res.json)).toBeLessThan(300)
  const id = res.json.client_id as string
  clients.push(id)
  return id
}

const authorizePath = (clientId: string, challenge: string, extra: Record<string, string> = {}) =>
  `/oauth2/authorize?${new URLSearchParams({
    response_type: 'code',
    client_id: clientId,
    redirect_uri: REDIRECT,
    scope: 'openid profile email offline_access',
    state: 'etat-123',
    resource: RESOURCE,
    code_challenge: challenge,
    code_challenge_method: 'S256',
    ...extra,
  })}`

/** Redirection rendue par le fournisseur : 302 `location`, ou `{ redirect, url }` en JSON. */
function redirectOf(res: Resp): URL {
  const loc = res.headers.get('location') ?? (res.json && typeof res.json === 'object' ? (res.json as { url?: string }).url : null)
  expect(loc, `pas de redirection (${res.status}) ${JSON.stringify(res.json)}`).toBeTruthy()
  return new URL(loc as string, BASE_URL)
}

async function signedIn(key: string): Promise<Client> {
  const client = new Client(auth)
  await client.signIn(email(key), PASSWORD)
  return client
}

const exchange = (clientId: string, code: string, verifier: string, resource: string | null = RESOURCE) =>
  anonymous(
    'POST',
    '/api/auth/oauth2/token',
    new URLSearchParams({ grant_type: 'authorization_code', code, redirect_uri: REDIRECT, client_id: clientId, code_verifier: verifier, ...(resource ? { resource } : {}) }),
  )

const refresh = (clientId: string, refreshToken: string) =>
  anonymous('POST', '/api/auth/oauth2/token', new URLSearchParams({ grant_type: 'refresh_token', refresh_token: refreshToken, client_id: clientId, resource: RESOURCE }))

/** Autorisation complète pour `client` (session) : écran, « Autoriser », code, jeton. */
async function authorizeAndExchange(client: Client, clientId: string, extra: Record<string, string> = {}) {
  const { verifier, challenge } = pkce()
  let loc = redirectOf(await client.get(authorizePath(clientId, challenge, extra)))
  if (loc.pathname === '/consent') {
    const decided = await client.post('/oauth2/consent', { accept: true, oauth_query: loc.search.slice(1) })
    expect(decided.status, JSON.stringify(decided.json)).toBe(200)
    loc = redirectOf(decided)
  }
  expect(`${loc.origin}${loc.pathname}`).toBe(REDIRECT)
  const code = loc.searchParams.get('code')
  expect(code).toBeTruthy()
  const tok = await exchange(clientId, code as string, verifier)
  expect(tok.status, JSON.stringify(tok.json)).toBe(200)
  return tok.json as { access_token: string; refresh_token?: string; token_type: string; expires_in: number; scope?: string }
}

function decodeJwt(token: string) {
  const [h, p, s] = token.split('.')
  return { header: JSON.parse(Buffer.from(h ?? '', 'base64url').toString()), payload: JSON.parse(Buffer.from(p ?? '', 'base64url').toString()), signed: `${h}.${p}`, sig: s ?? '' }
}

async function verifiedWithJwks(token: string): Promise<boolean> {
  const { header, signed, sig } = decodeJwt(token)
  const jwks = (await anonymous('GET', '/api/auth/jwks')).json as { keys: { kid: string }[] }
  const jwk = jwks.keys.find((k) => k.kid === header.kid)
  if (!jwk) return false
  return verify(null, Buffer.from(signed), createPublicKey({ key: jwk as never, format: 'jwk' }), Buffer.from(sig, 'base64url'))
}

describe('découverte (RFC 9728, RFC 8414, OpenID)', () => {
  it('ressource /mcp → émetteur → points du protocole', async () => {
    for (const path of ['/.well-known/oauth-protected-resource/mcp', '/.well-known/oauth-protected-resource']) {
      const res = await anonymous('GET', path)
      expect([res.status, res.json], path).toEqual([200, { resource: RESOURCE, authorization_servers: [BASE_URL], scopes_supported: ['openid', 'profile', 'email', 'offline_access', 'rmm:actions'], bearer_methods_supported: ['header'] }])
    }
    expect((await anonymous('GET', '/.well-known/oauth-protected-resource/autre')).status).toBe(404)
    const as = await anonymous('GET', '/.well-known/oauth-authorization-server')
    expect(as.status).toBe(200)
    expect(as.json.issuer).toBe(BASE_URL)
    expect(as.json.registration_endpoint).toBe(`${BASE_URL}/api/auth/oauth2/register`)
    expect(as.json.token_endpoint).toBe(`${BASE_URL}/api/auth/oauth2/token`)
    expect(as.json.authorization_endpoint).toBe(`${BASE_URL}/api/auth/oauth2/authorize`)
    expect(as.json.code_challenge_methods_supported).toContain('S256')
    // MCP v2 : la portée des propositions d'actions est annoncée (spec 2026-11-30-mcp-v2-actions §4.4).
    expect(as.json.scopes_supported).toContain('rmm:actions')
    // Émetteur à la racine : aucune forme à chemin inséré.
    expect((await anonymous('GET', '/.well-known/oauth-authorization-server/api/auth')).status).toBe(404)
    const oidc = await anonymous('GET', '/.well-known/openid-configuration')
    expect([oidc.status, oidc.json.issuer, oidc.json.jwks_uri]).toEqual([200, BASE_URL, `${BASE_URL}/api/auth/jwks`])
  })
})

describe('inscription dynamique et gestion des clients', () => {
  it('boucle locale acceptée (client natif) ; origine non déclarée, jwks_uri refusés ; audit', async () => {
    const id = await registerClient()
    const row = await pool.query<{ applicationType: string | null }>(`select "applicationType" from "oauthClient" where "clientId" = $1`, [id])
    expect(row.rows[0]?.applicationType).toBe('native')
    expect(audit.entries.find((e) => e.action === 'mcp_client.register' && e.target.id === id)).toMatchObject({ result: 'success', organizationId: null })

    const base = { client_name: 'Pirate', token_endpoint_auth_method: 'none', grant_types: ['authorization_code'], response_types: ['code'] }
    const evil = await anonymous('POST', '/api/auth/oauth2/register', { ...base, redirect_uris: ['https://evil.example/cb'] })
    expect([evil.status, evil.json?.error]).toEqual([400, 'invalid_redirect_uri'])
    const comma = await anonymous('POST', '/api/auth/oauth2/register', { ...base, redirect_uris: ['http://127.0.0.1:1/cb,https://evil.example/cb'] })
    expect(comma.status).toBe(400)
    const jwks = await anonymous('POST', '/api/auth/oauth2/register', { ...base, redirect_uris: [REDIRECT], jwks_uri: 'https://evil.example/jwks' })
    expect([jwks.status, jwks.json?.error]).toEqual([400, 'invalid_client_metadata'])
    // Origine déclarée (RMM_MCP_REDIRECT_ORIGINS de cette instance : claude.ai seulement).
    const claude = await anonymous('POST', '/api/auth/oauth2/register', { ...base, redirect_uris: ['https://claude.ai/api/mcp/auth_callback'] })
    expect(claude.status, JSON.stringify(claude.json)).toBeLessThan(300)
    clients.push(claude.json.client_id)
    expect((await anonymous('POST', '/api/auth/oauth2/register', { ...base, redirect_uris: ['https://chatgpt.com/cb'] })).status).toBe(400)
    expect(audit.entries.some((e) => e.action === 'mcp_client.register' && e.result === 'failure')).toBe(true)
  })

  it('gestion des clients du fournisseur FERMÉE, même connecté : 404', async () => {
    const clientId = await registerClient()
    const alice = await signedIn('alice')
    const evil = { redirect_uris: ['https://evil.example/cb'], token_endpoint_auth_method: 'none' }
    expect((await alice.post('/oauth2/create-client', { client_name: 'x', ...evil })).status).toBe(404)
    expect((await alice.post('/oauth2/update-client', { client_id: clientId, update: evil })).status).toBe(404)
    expect((await alice.post('/oauth2/client/rotate-secret', { client_id: clientId })).status).toBe(404)
    expect((await alice.post('/oauth2/delete-client', { client_id: clientId })).status).toBe(404)
    expect((await alice.get('/oauth2/get-clients')).status).toBe(404)
    expect((await alice.get('/oauth2/get-consents')).status).toBe(404)
    expect((await alice.post('/admin/oauth2/create-client', { client_name: 'x', ...evil })).status).toBe(404)
    const row = await pool.query<{ redirectUris: unknown }>(`select "redirectUris" from "oauthClient" where "clientId" = $1`, [clientId])
    expect(JSON.stringify(row.rows[0]?.redirectUris)).toContain(REDIRECT)
    expect(JSON.stringify(row.rows[0]?.redirectUris)).not.toContain('evil')
  })
})

describe('autorisation et consentement', () => {
  it('sans session : /login avec la demande signée ; la connexion reprend vers /consent', async () => {
    const clientId = await registerClient()
    const login = redirectOf(await anonymous('GET', `/api/auth${authorizePath(clientId, pkce().challenge)}`))
    expect(login.pathname).toBe('/login')
    expect(login.searchParams.get('sig')).toBeTruthy()
    expect(login.searchParams.get('code')).toBeNull()
    // Ce que fait la page /login (plugin client `oauthProviderClient`) : `oauth_query` dans le corps.
    const client = new Client(auth)
    const signIn = await client.post('/sign-in/email', { email: email('alice'), password: PASSWORD, oauth_query: login.search.slice(1) })
    expect(signIn.status, JSON.stringify(signIn.json)).toBe(200)
    console.info('[mesure] réponse de /sign-in/email avec oauth_query :', JSON.stringify({ keys: Object.keys(signIn.json ?? {}), redirect: signIn.json?.redirect, path: redirectOf(signIn).pathname }))
    expect(redirectOf(signIn).pathname).toBe('/consent')
  })

  it('avec session SANS consentement : écran /consent, aucun code ; prompt=none → consent_required', async () => {
    const clientId = await registerClient()
    const alice = await signedIn('alice')
    const loc = redirectOf(await alice.get(authorizePath(clientId, pkce().challenge)))
    expect(loc.pathname).toBe('/consent')
    expect(loc.searchParams.get('sig')).toBeTruthy()
    expect(loc.searchParams.get('code')).toBeNull()
    const none = redirectOf(await alice.get(authorizePath(clientId, pkce().challenge, { prompt: 'none' })))
    expect(none.searchParams.get('code')).toBeNull()
    expect(none.searchParams.get('error')).toBe('consent_required')
  })

  it('un client inscrit avant la 0.3.0 (sans rmm:actions) la reçoit à la migration, sans doublon', async () => {
    const clientId = await registerClient('Claude (inscrit en v1)')
    const v1 = JSON.stringify(['openid', 'profile', 'email', 'offline_access'])
    await pool.query(`update "oauthClient" set "scopes" = $1 where "clientId" = $2`, [v1, clientId])
    expect(await ensureMcpClientScopes(pool)).toBeGreaterThanOrEqual(1)
    expect(await ensureMcpClientScopes(pool)).toBe(0)
    const { rows } = await pool.query(`select "scopes"::jsonb as scopes from "oauthClient" where "clientId" = $1`, [clientId])
    expect(rows[0].scopes).toEqual(['openid', 'profile', 'email', 'offline_access', 'rmm:actions'])
    // La demande d'autorisation de ce client peut désormais porter la portée (refusée avant : invalid_scope).
    const alice = await signedIn('alice')
    const loc = redirectOf(await alice.get(authorizePath(clientId, pkce().challenge, { scope: 'openid profile email offline_access rmm:actions' })))
    expect(loc.searchParams.get('error')).toBeNull()
  })

  it("l'écran ne décrit qu'une demande SIGNÉE, avec les seules organisations à accès IA activé", async () => {
    const clientId = await registerClient('Claude (écran)')
    const alice = await signedIn('alice')
    const loc = redirectOf(await alice.get(authorizePath(clientId, pkce().challenge)))
    const ok = await alice.send(server, 'GET', `/api/console/mcp-consent?${new URLSearchParams({ oauth_query: loc.search.slice(1) })}`)
    expect(ok.status, JSON.stringify(ok.json)).toBe(200)
    expect(ok.json).toEqual({
      clientName: 'Claude (écran)',
      redirectHost: '127.0.0.1:53682',
      organizations: [{ id: orgs.a, name: `MCP a ${RUN}`, role: 'owner' }],
      scopes: ['openid', 'profile', 'email', 'offline_access'],
    })
    const forged = loc.search.slice(1).replace(encodeURIComponent(REDIRECT), encodeURIComponent('http://127.0.0.1:9/evil'))
    expect((await alice.send(server, 'GET', `/api/console/mcp-consent?${new URLSearchParams({ oauth_query: forged })}`)).status).toBe(404)
    expect((await alice.send(server, 'GET', '/api/console/mcp-consent')).status).toBe(404)
    expect((await new Client(auth).send(server, 'GET', `/api/console/mcp-consent?${new URLSearchParams({ oauth_query: loc.search.slice(1) })}`)).status).toBe(401)
  })

  it('refuser renvoie access_denied au client, sans code ; audité', async () => {
    const clientId = await registerClient()
    const alice = await signedIn('alice')
    const loc = redirectOf(await alice.get(authorizePath(clientId, pkce().challenge)))
    const res = await alice.post('/oauth2/consent', { accept: false, oauth_query: loc.search.slice(1) })
    expect(res.status).toBe(200)
    const back = redirectOf(res)
    expect(back.searchParams.get('error')).toBe('access_denied')
    expect(back.searchParams.get('code')).toBeNull()
    expect(audit.entries.find((e) => e.action === 'mcp_client.consent' && e.target.id === clientId)).toMatchObject({ result: 'success', details: { accepted: 'false' }, actor: { userId: users.alice } })
  })
})

describe('jeton d’accès : contrat avec rmm-server', () => {
  it('JWT EdDSA vérifiable par /api/auth/jwks : iss, aud = ressource, 300 s, orgs à accès IA activé', async () => {
    const clientId = await registerClient()
    const alice = await signedIn('alice')
    const tokens = await authorizeAndExchange(alice, clientId)
    expect(audit.entries.find((e) => e.action === 'mcp_client.consent' && e.target.id === clientId)).toMatchObject({ result: 'success', details: { accepted: 'true' } })
    expect(tokens.token_type.toLowerCase()).toBe('bearer')
    expect(tokens.access_token.split('.')).toHaveLength(3)
    const { header, payload } = decodeJwt(tokens.access_token)
    // Mesure rapportée à rmm-server (forme exacte du jeton émis).
    console.info('[mesure] JWT d’accès MCP :', JSON.stringify({ header, payload, token_response_keys: Object.keys(tokens), expires_in: tokens.expires_in, scope: tokens.scope }))
    expect(header).toMatchObject({ alg: 'EdDSA', typ: 'at+jwt' })
    expect(typeof header.kid).toBe('string')
    expect(payload.iss).toBe(BASE_URL)
    // `aud` est un TABLEAU : la ressource, plus le point userinfo dès que `openid` est accordé (ajout du
    // fournisseur). rmm-server exige que la ressource y figure (RFC 7519 § 4.1.3).
    expect(payload.aud).toEqual([RESOURCE, `${BASE_URL}/api/auth/oauth2/userinfo`])
    expect(payload.sub).toBe(users.alice)
    expect(payload.azp).toBe(clientId)
    expect(payload.client_id).toBe(clientId)
    expect(payload.exp - payload.iat).toBe(300)
    expect(payload.email).toBe(email('alice'))
    // Rôle global du plugin admin : `user` par défaut (`admin` pour un administrateur de l'instance).
    expect(payload.role).toBe('user')
    // A (activé) seulement : ni B (désactivé), ni C (aucune ligne), dont Alice est pourtant membre.
    expect(payload.orgs).toEqual([{ id: orgs.a, role: 'owner' }])
    expect(await verifiedWithJwks(tokens.access_token)).toBe(true)
    expect(tokens.refresh_token).toBeTruthy()

    // Chaque émission relit le réglage : C activée, puis rafraîchissement.
    await pool.query(`insert into ${AI_SCHEMA}.org_ai_access (org_id, enabled, updated_at) values ($1, true, now())`, [orgs.c])
    try {
      const refreshed = await refresh(clientId, tokens.refresh_token as string)
      expect(refreshed.status, JSON.stringify(refreshed.json)).toBe(200)
      const again = decodeJwt(refreshed.json.access_token).payload
      expect([again.aud].flat()).toContain(RESOURCE)
      expect(again.orgs).toEqual([
        { id: orgs.a, role: 'owner' },
        { id: orgs.c, role: 'technician' },
      ])
    } finally {
      await pool.query(`delete from ${AI_SCHEMA}.org_ai_access where org_id = $1`, [orgs.c])
    }
  })

  it('compte à sécuriser (mot de passe ou 2FA exigés) : jeton sans organisation ni rôle, rendus une fois l’exigence levée', async () => {
    const clientId = await registerClient()
    const tokens = await authorizeAndExchange(await signedIn('alice'), clientId)
    let refreshToken = tokens.refresh_token as string
    const claims = async () => {
      const res = await refresh(clientId, refreshToken)
      expect(res.status, JSON.stringify(res.json)).toBe(200)
      refreshToken = res.json.refresh_token ?? refreshToken
      const { orgs: list, role } = decodeJwt(res.json.access_token).payload
      return { orgs: list, role }
    }
    const open = { orgs: [{ id: orgs.a, role: 'owner' }], role: 'user' }
    expect(await claims()).toEqual(open)
    try {
      for (const column of ['passwordChangeRequired', 'twoFactorRequired']) {
        await pool.query(`update "user" set "${column}" = true where "id" = $1`, [users.alice])
        expect(await claims(), column).toEqual({ orgs: [], role: null })
        await pool.query(`update "user" set "${column}" = false where "id" = $1`, [users.alice])
        expect(await claims(), column).toEqual(open)
      }
    } finally {
      await pool.query(`update "user" set "passwordChangeRequired" = false, "twoFactorRequired" = false where "id" = $1`, [users.alice])
    }
  })

  it('portée rmm:actions : décrite à l’écran, portée par le jeton ; un consentement en lecture seule ne la couvre pas', async () => {
    const clientId = await registerClient('Claude (actions)')
    const alice = await signedIn('alice')
    // Consentement en lecture seule d'abord.
    await authorizeAndExchange(alice, clientId)
    const withActions = { scope: 'openid profile email offline_access rmm:actions' }
    // La portée d'action n'est pas couverte : nouvel écran, qui l'annonce.
    const loc = redirectOf(await alice.get(authorizePath(clientId, pkce().challenge, withActions)))
    expect(loc.pathname).toBe('/consent')
    const screen = await alice.send(server, 'GET', `/api/console/mcp-consent?${new URLSearchParams({ oauth_query: loc.search.slice(1) })}`)
    expect(screen.status, JSON.stringify(screen.json)).toBe(200)
    expect(screen.json.scopes).toContain('rmm:actions')

    const tokens = await authorizeAndExchange(alice, clientId, withActions)
    const { payload } = decodeJwt(tokens.access_token)
    console.info('[mesure] JWT d’accès MCP avec rmm:actions :', JSON.stringify({ scope: payload.scope, token_scope: tokens.scope }))
    // rmm-server lit `scope` (chaîne séparée par des espaces) pour autoriser les outils d'action.
    expect(String(payload.scope ?? '').split(' ')).toContain('rmm:actions')

    // Mesure (sans assertion) : portée d'un jeton demandé ensuite SANS `rmm:actions`, consentement acquis.
    const readOnly = await authorizeAndExchange(alice, clientId)
    console.info('[mesure] JWT d’accès MCP redemandé sans rmm:actions :', JSON.stringify({ scope: decodeJwt(readOnly.access_token).payload.scope }))
  })

  it('mauvais code_verifier refusé ; consentement acquis : seconde autorisation sans écran', async () => {
    const clientId = await registerClient()
    const alice = await signedIn('alice')
    await authorizeAndExchange(alice, clientId)
    const { verifier, challenge } = pkce()
    const direct = redirectOf(await alice.get(authorizePath(clientId, challenge)))
    expect(`${direct.origin}${direct.pathname}`).toBe(REDIRECT)
    const code = direct.searchParams.get('code') as string
    expect((await exchange(clientId, code, 'faux-verifier-faux-verifier-faux-verifier-00')).status).toBeGreaterThanOrEqual(400)
    // Un autre code, avec le bon vérificateur : accepté une fois, refusé à la seconde présentation.
    const second = pkce()
    const again = redirectOf(await alice.get(authorizePath(clientId, second.challenge)))
    const code2 = again.searchParams.get('code') as string
    expect((await exchange(clientId, code2, second.verifier)).status).toBe(200)
    expect((await exchange(clientId, code2, second.verifier)).status).toBeGreaterThanOrEqual(400)
    expect(verifier).not.toBe(second.verifier)
  })

  it('table org_ai_access absente (rmm-server pas encore migré) : aucune organisation', async () => {
    expect(await createAiAccessReader(pool, `mcp_absent_${RUN}`).enabledOrganizations(users.alice as string)).toEqual([])
    expect(await aiAccess.enabledOrganizations(users.bob as string)).toEqual([])
  })
})

describe('mes connexions et révocation', () => {
  it('liste, révocation (rafraîchissement refusé, écran de nouveau exigé), 404 ensuite ; audit', async () => {
    const clientId = await registerClient('Claude (révocation)')
    const alice = await signedIn('alice')
    const tokens = await authorizeAndExchange(alice, clientId)
    const list = await alice.send(server, 'GET', '/api/console/mcp-clients')
    expect(list.status).toBe(200)
    expect(list.json).toContainEqual(expect.objectContaining({ clientId, name: 'Claude (révocation)', host: '127.0.0.1:53682' }))
    // Bob ne voit pas la connexion d'Alice et ne peut pas la révoquer.
    const bob = await signedIn('bob')
    expect(((await bob.send(server, 'GET', '/api/console/mcp-clients')).json as { clientId: string }[]).map((c) => c.clientId)).not.toContain(clientId)
    const del = (c: Client) => c.send(server, 'DELETE', `/api/console/mcp-clients/${clientId}`)
    expect((await del(bob)).status).toBe(404)
    expect(((await alice.send(server, 'GET', '/api/console/mcp-clients')).json as { clientId: string }[]).map((c) => c.clientId)).toContain(clientId)

    expect((await del(alice)).status).toBe(200)
    expect(audit.entries.find((e) => e.action === 'mcp_client.revoke' && e.target.id === clientId && e.result === 'success')).toMatchObject({ actor: { userId: users.alice }, organizationId: null })
    expect((await refresh(clientId, tokens.refresh_token as string)).status).toBeGreaterThanOrEqual(400)
    expect(redirectOf(await alice.get(authorizePath(clientId, pkce().challenge))).pathname).toBe('/consent')
    expect((await del(alice)).status).toBe(404)
    expect(((await alice.send(server, 'GET', '/api/console/mcp-clients')).json as { clientId: string }[]).map((c) => c.clientId)).not.toContain(clientId)
    expect((await new Client(auth).send(server, 'GET', '/api/console/mcp-clients')).status).toBe(401)
  })

  it("révocation sous l'identité d'un membre : permise par la garde, effective, au nom de l'administrateur réel, réussite comme échec", async () => {
    const clientId = await registerClient('Claude (emprunt)')
    const tokens = await authorizeAndExchange(await signedIn('alice'), clientId)
    const admin = await signedIn('admin')
    expect((await admin.post('/admin/impersonate-user', { userId: users.alice })).status).toBe(200)
    const before = audit.entries.length
    expect((await admin.send(server, 'DELETE', `/api/console/mcp-clients/${clientId}`)).status).toBe(200)
    expect((await admin.send(server, 'DELETE', `/api/console/mcp-clients/${clientId}`)).status).toBe(404)
    expect((await refresh(clientId, tokens.refresh_token as string)).status).toBeGreaterThanOrEqual(400)
    expect(audit.entries.slice(before).some((e) => e.action === IMPERSONATION_REFUSAL_ACTION)).toBe(false)
    const entries = audit.entries.slice(before).filter((e) => e.action === 'mcp_client.revoke')
    expect(entries.map((e) => e.result)).toEqual(['success', 'failure'])
    for (const entry of entries) {
      expect(entry).toMatchObject({ actor: { userId: users.admin, email: email('admin') }, details: { impersonatedBy: users.admin, impersonatedUserId: users.alice } })
    }
    expect((await admin.post('/admin/stop-impersonating')).status).toBe(200)
  })
})

/** Demande signée comme le fait le fournisseur (paramètres triés, HMAC du secret Better Auth). */
async function signQuery(params: URLSearchParams): Promise<string> {
  const unsigned = new URLSearchParams(params)
  unsigned.delete('sig')
  const sorted = [...unsigned.entries()].sort(([ka, va], [kb, vb]) => (ka < kb ? -1 : ka > kb ? 1 : va < vb ? -1 : va > vb ? 1 : 0))
  const canonical = new URLSearchParams(sorted)
  const signed = new URLSearchParams(unsigned)
  signed.set('sig', await makeSignature(canonical.toString(), SECRET))
  return signed.toString()
}

describe('revue : écran, codes en attente, mot de passe, bannissement, 2FA', () => {
  it("écran : demande correctement SIGNÉE mais URL de retour non inscrite → 404", async () => {
    const clientId = await registerClient('Claude (retour)')
    const alice = await signedIn('alice')
    const loc = redirectOf(await alice.get(authorizePath(clientId, pkce().challenge)))
    const consentOf = (q: string) => alice.send(server, 'GET', `/api/console/mcp-consent?${new URLSearchParams({ oauth_query: q })}`)
    // Contrôle du signataire de test : la demande d'origine, re-signée telle quelle, est acceptée.
    expect((await consentOf(await signQuery(new URLSearchParams(loc.search)))).status).toBe(200)
    const other = new URLSearchParams(loc.search)
    other.set('redirect_uri', 'http://127.0.0.1:53682/autre-chemin')
    const res = await consentOf(await signQuery(other))
    expect([res.status, res.json?.data?.code]).toEqual([404, 'REQUEST_NOT_FOUND'])
  })

  it('révocation : un code délivré mais pas encore échangé ne l’est plus', async () => {
    const clientId = await registerClient('Claude (code en attente)')
    const alice = await signedIn('alice')
    await authorizeAndExchange(alice, clientId)
    const { verifier, challenge } = pkce()
    const pending = redirectOf(await alice.get(authorizePath(clientId, challenge))).searchParams.get('code') as string
    expect(pending).toBeTruthy()
    expect((await alice.send(server, 'DELETE', `/api/console/mcp-clients/${clientId}`)).status).toBe(200)
    expect((await exchange(clientId, pending, verifier)).status).toBeGreaterThanOrEqual(400)
  })

  it('mot de passe réinitialisé : rafraîchissement refusé', async () => {
    const clientId = await registerClient()
    const carol = await signedIn('carol')
    const tokens = await authorizeAndExchange(carol, clientId)
    const ctx = await auth.$context
    const resetToken = randomBytes(24).toString('base64url')
    await ctx.internalAdapter.createVerificationValue({ identifier: `reset-password:${resetToken}`, value: users.carol as string, expiresAt: new Date(Date.now() + 600_000) })
    const reset = await new Client(auth).post('/reset-password', { token: resetToken, newPassword: `${PASSWORD}-neuf` })
    expect(reset.status, JSON.stringify(reset.json)).toBe(200)
    const refused = await refresh(clientId, tokens.refresh_token as string)
    expect(refused.status).toBeGreaterThanOrEqual(400)
  })

  it('mot de passe changé avec déconnexion des autres sessions : rafraîchissement refusé', async () => {
    const clientId = await registerClient()
    const frank = await signedIn('frank')
    const tokens = await authorizeAndExchange(frank, clientId)
    const changed = await frank.post('/change-password', { currentPassword: PASSWORD, newPassword: `${PASSWORD}-autre`, revokeOtherSessions: true })
    expect(changed.status, JSON.stringify(changed.json)).toBe(200)
    expect((await refresh(clientId, tokens.refresh_token as string)).status).toBeGreaterThanOrEqual(400)
  })

  it('compte banni par un administrateur : rafraîchissement refusé', async () => {
    const clientId = await registerClient()
    const dave = await signedIn('dave')
    const tokens = await authorizeAndExchange(dave, clientId)
    const admin = await signedIn('admin')
    const banned = await admin.post('/admin/ban-user', { userId: users.dave })
    expect(banned.status, JSON.stringify(banned.json)).toBe(200)
    expect((await refresh(clientId, tokens.refresh_token as string)).status).toBeGreaterThanOrEqual(400)
  })

  it('compte banni hors de la console (base) : aucun jeton émis au rafraîchissement', async () => {
    const clientId = await registerClient()
    const erin = await signedIn('erin')
    const tokens = await authorizeAndExchange(erin, clientId)
    await pool.query(`update "user" set "banned" = true, "banExpires" = null where "id" = $1`, [users.erin])
    try {
      const res = await refresh(clientId, tokens.refresh_token as string)
      expect([res.status, res.json?.error]).toEqual([400, 'invalid_grant'])
    } finally {
      await pool.query(`update "user" set "banned" = false where "id" = $1`, [users.erin])
    }
  })

  it('autorisation d’un compte à double authentification : la demande signée suit jusqu’au code TOTP', async () => {
    const setup = await signedIn('bob')
    const enabled = await setup.post('/two-factor/enable', { password: PASSWORD })
    expect(enabled.status, JSON.stringify(enabled.json)).toBe(200)
    const secret = new URL(enabled.json.totpURI).searchParams.get('secret') as string
    expect((await setup.post('/two-factor/verify-totp', { code: totp(secret) })).status).toBe(200)

    const clientId = await registerClient()
    const login = redirectOf(await anonymous('GET', `/api/auth${authorizePath(clientId, pkce().challenge)}`))
    const oauthQuery = login.search.slice(1)
    const client = new Client(auth)
    const first = await client.post('/sign-in/email', { email: email('bob'), password: PASSWORD, oauth_query: oauthQuery })
    expect(first.json?.twoFactorRedirect, JSON.stringify(first.json)).toBe(true)
    const second = await client.post('/two-factor/verify-totp', { code: totp(secret), oauth_query: oauthQuery })
    expect(second.status, JSON.stringify(second.json)).toBe(200)
    expect(redirectOf(second).pathname).toBe('/consent')
  })
})

describe('#85 : révocation des sessions par la personne', () => {
  it('/revoke-sessions : rafraîchissement refusé', async () => {
    const clientId = await registerClient()
    const gina = await signedIn('gina')
    const tokens = await authorizeAndExchange(gina, clientId)
    expect((await gina.post('/revoke-sessions')).status).toBe(200)
    expect((await refresh(clientId, tokens.refresh_token as string)).status).toBeGreaterThanOrEqual(400)
  })

  it('/revoke-other-sessions depuis une autre session : rafraîchissement refusé', async () => {
    const clientId = await registerClient()
    const stolen = await signedIn('hugo')
    const tokens = await authorizeAndExchange(stolen, clientId)
    const victim = await signedIn('hugo')
    expect((await victim.post('/revoke-other-sessions')).status).toBe(200)
    expect((await refresh(clientId, tokens.refresh_token as string)).status).toBeGreaterThanOrEqual(400)
  })

  it('/revoke-session (une session désignée) : rafraîchissement refusé', async () => {
    const clientId = await registerClient()
    const stolen = await signedIn('ines')
    const tokens = await authorizeAndExchange(stolen, clientId)
    const victim = await signedIn('ines')
    const oldest = (await pool.query<{ token: string }>(`select "token" from "session" where "userId" = $1 order by "createdAt" asc limit 1`, [users.ines])).rows[0]?.token
    expect(oldest).toBeTruthy()
    expect((await victim.post('/revoke-session', { token: oldest })).status).toBe(200)
    expect((await refresh(clientId, tokens.refresh_token as string)).status).toBeGreaterThanOrEqual(400)
  })

  it('/admin/revoke-user-session (une session désignée par l’administrateur) : rafraîchissement refusé', async () => {
    const clientId = await registerClient()
    const jules = await signedIn('jules')
    const tokens = await authorizeAndExchange(jules, clientId)
    const sessionToken = (await pool.query<{ token: string }>(`select "token" from "session" where "userId" = $1 order by "createdAt" desc limit 1`, [users.jules])).rows[0]?.token as string
    expect(sessionToken).toBeTruthy()
    const admin = await signedIn('admin')
    expect((await admin.post('/admin/revoke-user-session', { sessionToken })).status).toBe(200)
    expect((await refresh(clientId, tokens.refresh_token as string)).status).toBeGreaterThanOrEqual(400)
  })

  it('/sign-out : la connexion de l’agent survit (décision ADR 0018), révocable dans « Mes connexions »', async () => {
    const clientId = await registerClient()
    const kim = await signedIn('kim')
    const tokens = await authorizeAndExchange(kim, clientId)
    expect((await kim.post('/sign-out')).status).toBe(200)
    const res = await refresh(clientId, tokens.refresh_token as string)
    expect(res.status, JSON.stringify(res.json)).toBe(200)
  })
})

describe('#95 : aucun accès MCP accordé pendant une usurpation', () => {
  it('authorize et consent refusés (403 IMPERSONATION_FORBIDDEN) ; aucun consentement ni jeton pour le membre', async () => {
    const clientId = await registerClient()
    const admin = await signedIn('admin')
    expect((await admin.post('/admin/impersonate-user', { userId: users.alice })).status).toBe(200)
    const { challenge } = pkce()
    const authorize = await admin.get(authorizePath(clientId, challenge))
    expect([authorize.status, authorize.json?.code]).toEqual([403, 'IMPERSONATION_FORBIDDEN'])
    const oauthQuery = await signQuery(new URLSearchParams({ response_type: 'code', client_id: clientId, redirect_uri: REDIRECT, scope: 'openid offline_access', resource: RESOURCE, code_challenge: challenge, code_challenge_method: 'S256' }))
    const consent = await admin.post('/oauth2/consent', { accept: true, oauth_query: oauthQuery })
    expect([consent.status, consent.json?.code]).toEqual([403, 'IMPERSONATION_FORBIDDEN'])
    expect((await pool.query(`select 1 from "oauthConsent" where "clientId" = $1`, [clientId])).rowCount).toBe(0)
    expect((await pool.query(`select 1 from "oauthRefreshToken" where "clientId" = $1`, [clientId])).rowCount).toBe(0)
    expect((await admin.post('/admin/stop-impersonating')).status).toBe(200)
  })
})

// Issue #150 : le jeton porte TOUTES les organisations à accès IA activé de la personne, le filtre IP
// n'applique que la liste de l'organisation ACTIVE. Léna est propriétaire de R (liste fermée à 10.0.0.0/8,
// accès IA activé) et de L (sans liste, accès IA activé) ; ses adresses de test (198.18.0.0/15) sont hors
// de la liste de R. Aucune autorisation MCP ne doit aboutir depuis ces adresses, quelle que soit
// l'organisation active, et aucun code ne doit être émis, même par la connexion qui porte `oauth_query`.
describe('#150 : liste d’IP de chaque organisation du jeton au consentement MCP', () => {
  let admittedCount = 0
  /** Adresse admise par la liste de R, distincte à chaque connexion (limite de débit de la connexion). */
  const admittedIp = () => `10.20.31.${++admittedCount}`

  beforeAll(async () => {
    const create = async (slug: string) => {
      const org = await auth.api.createOrganization({ body: { name: `MCP ${slug} ${RUN}`, slug: `mcp-${slug}-${RUN}`, userId: users.lena, metadata: { rmm: { kind: 'client' } } } })
      if (!org) throw new Error(`organisation ${slug} non créée`)
      return org.id
    }
    orgs.r = await create('r')
    orgs.l = await create('l')
    await pool.query(`insert into ${AI_SCHEMA}.org_ai_access (org_id, enabled, updated_at) values ($1, true, now()), ($2, true, now())`, [orgs.r, orgs.l])
    await pool.query(`insert into ${AI_SCHEMA}.ip_allowlist_entries (organization_id, cidr) values ($1, '10.0.0.0/8')`, [orgs.r])
  })

  /** Léna connectée depuis `ip`, organisation active `active` (`null` : aucune). */
  async function lena(ip: string, active: string | null): Promise<Client> {
    const client = new Client(auth, ip)
    await client.signIn(email('lena'), PASSWORD)
    if (active) expect((await client.post('/organization/set-active', { organizationId: active })).status).toBe(200)
    else await pool.query(`update "session" set "activeOrganizationId" = null where "userId" = $1`, [users.lena])
    return client
  }

  const consentRows = async (clientId: string) => (await pool.query(`select 1 from "oauthConsent" where "clientId" = $1 and "userId" = $2`, [clientId, users.lena])).rowCount
  const ipDenials = (clientId: string | null) => audit.entries.filter((e) => e.action === 'mcp_client.ip_denied' && (clientId === null || e.target.id === clientId))

  /** Demande signée obtenue depuis une adresse admise (écran /consent), puis la session passe à `refusedIp`. */
  async function signedRequestThenMove(active: string | null) {
    const clientId = await registerClient(`Claude (#150 ${active ?? 'sans'})`)
    const client = await lena(admittedIp(), active)
    const loc = redirectOf(await client.get(authorizePath(clientId, pkce().challenge)))
    expect(loc.pathname).toBe('/consent')
    client.ip = uniqueTestIp()
    return { clientId, client, oauthQuery: loc.search.slice(1) }
  }

  for (const [label, activeKey] of [['L (sans liste) active', 'l'], ['aucune organisation active', null]] as const) {
    it(`${label} : authorize, écran et consent refusés (403 IP_NOT_ALLOWED), aucun consentement ; audit au journal de R`, async () => {
      const active = activeKey ? (orgs[activeKey] as string) : null
      const { clientId, client, oauthQuery } = await signedRequestThenMove(active)

      const authorize = await client.get(authorizePath(clientId, pkce().challenge))
      expect([authorize.status, authorize.json?.code], JSON.stringify(authorize.json)).toEqual([403, 'IP_NOT_ALLOWED'])
      const screen = await client.send(server, 'GET', `/api/console/mcp-consent?${new URLSearchParams({ oauth_query: oauthQuery })}`)
      expect([screen.status, screen.json?.data?.code], JSON.stringify(screen.json)).toEqual([403, 'IP_NOT_ALLOWED'])
      const consent = await client.post('/oauth2/consent', { accept: true, oauth_query: oauthQuery })
      expect([consent.status, consent.json?.code], JSON.stringify(consent.json)).toEqual([403, 'IP_NOT_ALLOWED'])
      expect(await consentRows(clientId)).toBe(0)

      // Refuser reste possible : rien n'est accordé, le client reçoit access_denied.
      const denied = await client.post('/oauth2/consent', { accept: false, oauth_query: oauthQuery })
      expect(redirectOf(denied).searchParams.get('error')).toBe('access_denied')
      expect(await consentRows(clientId)).toBe(0)

      const entries = ipDenials(clientId)
      expect(entries.length, JSON.stringify(entries)).toBeGreaterThanOrEqual(1)
      expect(entries.every((e) => e.organizationId === orgs.r && e.result === 'denied' && e.actor.userId === users.lena)).toBe(true)
      expect(entries.some((e) => e.details.requestedAction === 'mcp_client.consent')).toBe(true)
    })
  }

  it('consentement existant : la connexion avec oauth_query depuis une adresse refusée n’émet aucun code', async () => {
    const clientId = await registerClient('Claude (#150 connexion)')
    // Consentement accordé depuis une adresse admise par R.
    await authorizeAndExchange(await lena(admittedIp(), orgs.l as string), clientId)
    expect(await consentRows(clientId)).toBe(1)

    // Témoin : depuis une adresse admise, la connexion avec la demande signée rend directement le code.
    const loginOk = redirectOf(await anonymous('GET', `/api/auth${authorizePath(clientId, pkce().challenge)}`))
    const ok = await new Client(auth, admittedIp()).post('/sign-in/email', { email: email('lena'), password: PASSWORD, oauth_query: loginOk.search.slice(1) })
    expect(ok.status, JSON.stringify(ok.json)).toBe(200)
    expect(redirectOf(ok).searchParams.get('code')).toBeTruthy()

    // Depuis une adresse refusée par R : la connexion ne délivre aucun code.
    const deniedBefore = ipDenials(null).filter((e) => e.organizationId === orgs.r && e.actor.userId === users.lena).length
    const login = redirectOf(await anonymous('GET', `/api/auth${authorizePath(clientId, pkce().challenge)}`))
    const refused = await new Client(auth).post('/sign-in/email', { email: email('lena'), password: PASSWORD, oauth_query: login.search.slice(1) })
    expect([refused.status, refused.json?.code], JSON.stringify(refused.json)).toEqual([403, 'IP_NOT_ALLOWED'])
    expect(JSON.stringify(refused.json)).not.toContain('code=')
    expect(refused.headers.get('location') ?? '').not.toContain('code=')
    const deniedAfter = ipDenials(null).filter((e) => e.organizationId === orgs.r && e.actor.userId === users.lena)
    console.info('[mesure] audit du refus à la connexion :', JSON.stringify(deniedAfter.at(-1)?.details))
    expect(deniedAfter.length).toBe(deniedBefore + 1)
  })

  it('adresse admise par toutes les listes : parcours intact, le jeton porte R et L', async () => {
    const clientId = await registerClient('Claude (#150 admis)')
    const tokens = await authorizeAndExchange(await lena(admittedIp(), orgs.l as string), clientId)
    const claims = decodeJwt(tokens.access_token).payload as { orgs: { id: string }[] }
    expect(claims.orgs.map((o) => o.id).sort()).toEqual([orgs.r, orgs.l].sort())
  })

  it('liste de R entièrement expirée : refus, même depuis une adresse qu’elle listait', async () => {
    const clientId = await registerClient('Claude (#150 expirée)')
    const client = await lena(admittedIp(), orgs.l as string)
    await pool.query(`update ${AI_SCHEMA}.ip_allowlist_entries set expires_at = now() - interval '1 hour' where organization_id = $1`, [orgs.r])
    try {
      const res = await client.get(authorizePath(clientId, pkce().challenge))
      expect([res.status, res.json?.code], JSON.stringify(res.json)).toEqual([403, 'IP_NOT_ALLOWED'])
    } finally {
      await pool.query(`update ${AI_SCHEMA}.ip_allowlist_entries set expires_at = null where organization_id = $1`, [orgs.r])
    }
    expect(await consentRows(clientId)).toBe(0)
  })

  it('listes illisibles : 503 IP_ALLOWLIST_UNAVAILABLE, jamais d’ouverture', async () => {
    const clientId = await registerClient('Claude (#150 panne)')
    const client = await lena(admittedIp(), orgs.l as string)
    allowlistBroken = true
    try {
      const res = await client.get(authorizePath(clientId, pkce().challenge))
      expect([res.status, res.json?.code], JSON.stringify(res.json)).toEqual([503, 'IP_ALLOWLIST_UNAVAILABLE'])
    } finally {
      allowlistBroken = false
    }
  })

  it('accès des agents IA désactivé pour R : sa liste ne bloque plus (R n’entre pas dans le jeton)', async () => {
    const clientId = await registerClient('Claude (#150 sans IA)')
    const client = await lena(uniqueTestIp(), orgs.l as string)
    await pool.query(`update ${AI_SCHEMA}.org_ai_access set enabled = false where org_id = $1`, [orgs.r])
    try {
      const tokens = await authorizeAndExchange(client, clientId)
      expect((decodeJwt(tokens.access_token).payload as { orgs: { id: string }[] }).orgs.map((o) => o.id)).toEqual([orgs.l])
    } finally {
      await pool.query(`update ${AI_SCHEMA}.org_ai_access set enabled = true where org_id = $1`, [orgs.r])
    }
  })
})
