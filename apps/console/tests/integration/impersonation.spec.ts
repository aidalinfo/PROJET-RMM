// Session ouverte sous l'identité d'un membre (plugin admin ; #72, #68), sur Better Auth et PostgreSQL réels :
// - chaque route d'écriture de Better Auth (facturation et serveur OAuth du MCP compris) et des routes de la
//   console est refusée (403 `IMPERSONATION_FORBIDDEN`), rien ne change en base, le refus est audité au nom
//   de l'administrateur réel, membre représenté en détail ;
// - une seule modification est permise, révoquer un client MCP du membre (effet et audit : mcp-oauth.spec.ts) ;
// - les gestes de session restent permis : lire, changer d'organisation active, revenir à son compte ;
// - sans identité empruntée, les mêmes requêtes du même propriétaire aboutissent.
import { randomBytes } from 'node:crypto'
import { readdirSync } from 'node:fs'
import { join, relative } from 'node:path'
import { fileURLToPath } from 'node:url'

import { createApp, createRouter, defineEventHandler, toWebHandler } from 'h3'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { isConsoleRouteGuarded } from '../../server/lib/ai-session-guard'
import { createMemoryAuditSink, IMPERSONATION_REFUSAL_ACTION } from '../../server/lib/audit'
import { createAuth, isImpersonationGuarded, PERMITTED_WHILE_IMPERSONATING, type Auth } from '../../server/lib/auth'
import { createMembersHandler } from '../../server/lib/console-handlers'
import { createPool } from '../../server/lib/db'
import { createImpersonationGuardHandler, IMPERSONATION_PERMITTED_CONSOLE_ROUTES } from '../../server/lib/impersonation-guard'
import { createMemoryMailer } from '../../server/lib/mailer'
import { createMemberActionHandler, MEMBER_ACTIONS } from '../../server/lib/member-admin'
import { migrate } from '../../server/scripts/migrate'
import { createFakeStripe } from './fake-stripe'
import { BASE_URL, Client, type WebHandler } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Emp-${randomBytes(9).toString('base64url')}!7`
const NEW_PASSWORD = `Neuf-${randomBytes(9).toString('base64url')}!3`
const API_DIR = fileURLToPath(new URL('../../server/api/console', import.meta.url))
const email = (key: string) => `${key}-${RUN}@emprunt.example`

let pool: pg.Pool
let auth: Auth
let nitro: WebHandler
let savedJwks: unknown[] = []
const audit = createMemoryAuditSink()
const mailer = createMemoryMailer()
const users: Record<string, string> = {}
const orgs: Record<string, string> = {}
const reached: string[] = []
let pendingInvitation = ''

async function signedIn(key: string): Promise<Client> {
  const client = new Client(auth)
  await client.signIn(email(key), PASSWORD)
  return client
}

/** L'administrateur de l'instance, sous l'identité du propriétaire. */
async function impersonating(): Promise<Client> {
  const client = await signedIn('instance')
  expect((await client.post('/admin/impersonate-user', { userId: users.owner })).status).toBe(200)
  expect((await client.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
  return client
}

async function memberIdOf(key: string): Promise<string> {
  const id = (await pool.query<{ id: string }>(`select "id" from "member" where "organizationId" = $1 and "userId" = $2`, [orgs.a, users[key]])).rows[0]?.id
  if (!id) throw new Error(`membre ${key} introuvable`)
  return id
}

/** Tout ce qu'une de ces écritures pourrait changer. */
async function state() {
  const orgIds = Object.values(orgs)
  const userIds = Object.values(users)
  const read = async (sql: string, args: unknown[]) => (await pool.query(sql, args)).rows
  return {
    organizations: await read(`select * from "organization" where "id" = any($1) order by "id"`, [orgIds]),
    members: await read(`select * from "member" where "organizationId" = any($1) order by "id"`, [orgIds]),
    invitations: await read(`select * from "invitation" where "organizationId" = any($1) order by "id"`, [orgIds]),
    users: await read(`select * from "user" where "id" = any($1) or "email" like $2 order by "id"`, [userIds, `%-${RUN}@emprunt.example`]),
    accounts: await read(`select "id", "password" from "account" where "userId" = any($1) order by "id"`, [userIds]),
    factors: await read(`select * from "twoFactor" where "userId" = any($1) order by "id"`, [userIds]),
    sessions: await read(`select "id", "userId", "activeOrganizationId", "stepUpAt", "impersonatedBy" from "session" where "userId" = any($1) order by "id"`, [userIds]),
  }
}

const attribution = () => ({
  result: 'denied',
  actor: { userId: users.instance, email: email('instance') },
  details: { error: 'IMPERSONATION_FORBIDDEN', impersonatedBy: users.instance, impersonatedUserId: users.owner },
})

/** Écritures de Better Auth avec un corps valable : elles aboutissent pour le propriétaire lui-même. */
async function writes(): Promise<{ path: string; body: Record<string, unknown> }[]> {
  const organizationId = orgs.a
  return [
    { path: '/organization/update', body: { organizationId, data: { name: `Renommée ${RUN}` } } },
    { path: '/organization/invite-member', body: { organizationId, email: email('nouveau'), role: 'viewer' } },
    { path: '/organization/cancel-invitation', body: { invitationId: pendingInvitation } },
    { path: '/organization/update-member-role', body: { organizationId, memberId: await memberIdOf('tech'), role: 'viewer' } },
    { path: '/organization/remove-member', body: { organizationId, memberIdOrEmail: await memberIdOf('viewer') } },
    { path: '/update-user', body: { name: `Propriétaire ${RUN}` } },
    { path: '/change-password', body: { currentPassword: PASSWORD, newPassword: NEW_PASSWORD } },
  ]
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  savedJwks = (await pool.query(`select * from "jwks"`)).rows
  await pool.query(`delete from "jwks"`)
  const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false, mcpEnabled: true }
  auth = createAuth({
    config,
    pool,
    mailer,
    audit,
    aiSessions: { openFor: async () => false },
    billing: { stripeClient: createFakeStripe().client, webhookSecret: `whsec_${RUN}`, plans: [] },
  })

  const deps = { auth: () => auth, pool: () => pool, audit: () => audit }
  const router = createRouter()
  router.get('/api/console/members', createMembersHandler(deps))
  router.post('/api/console/members/:memberId/actions', createMemberActionHandler({ ...deps, mailer: () => mailer, baseUrl: () => BASE_URL }))
  // Toute autre route : atteinte, elle le dit. Le refus vient donc bien de la garde.
  router.use('/api/console/**', defineEventHandler((event) => (reached.push(`${event.method} ${event.path}`), { ok: true })))
  const app = createApp()
  app.use(createImpersonationGuardHandler(deps))
  app.use(router)
  const web = toWebHandler(app)
  nitro = (request) => web(request)

  const ctx = await auth.$context
  for (const key of ['instance', 'owner', 'tech', 'viewer']) {
    const created = await ctx.internalAdapter.createUser({ email: email(key), name: `${key} ${RUN}`, emailVerified: true, role: key === 'instance' ? 'admin' : 'user' }, { method: 'admin' })
    await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
    users[key] = created.id
  }
  for (const slug of ['a', 'b']) {
    const org = await auth.api.createOrganization({ body: { name: `Emprunt ${slug} ${RUN}`, slug: `emprunt-${slug}-${RUN}`, userId: users.owner, metadata: { rmm: { kind: 'client' } } } })
    if (!org) throw new Error(`organisation ${slug} non créée`)
    orgs[slug] = org.id
  }
  for (const [key, role] of [['tech', 'technician'], ['viewer', 'viewer']] as const) await auth.api.addMember({ body: { userId: users[key] as string, role, organizationId: orgs.a as string } })
  const owner = await signedIn('owner')
  expect((await owner.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
  const pending = await owner.post('/organization/invite-member', { organizationId: orgs.a, email: email('attente'), role: 'viewer' })
  expect(pending.status, JSON.stringify(pending.json)).toBe(200)
  pendingInvitation = pending.json.id
})

afterAll(async () => {
  if (!pool) return
  const userIds = Object.values(users)
  const orgIds = Object.values(orgs)
  await pool.query(`delete from "invitation" where "organizationId" = any($1)`, [orgIds])
  await pool.query(`delete from "member" where "organizationId" = any($1)`, [orgIds])
  await pool.query(`delete from "organization" where "id" = any($1)`, [orgIds])
  for (const table of ['session', 'account', 'twoFactor']) await pool.query(`delete from "${table}" where "userId" = any($1)`, [userIds])
  await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
  await pool.query(`delete from "jwks"`)
  await pool.query(`insert into "jwks" select * from json_populate_recordset(null::"jwks", $1::json)`, [JSON.stringify(savedJwks)])
  await pool.end()
})

describe("sous l'identité d'un membre", () => {
  it('chaque route d’écriture de Better Auth est refusée et auditée ; rien ne change en base', async () => {
    const client = await impersonating()
    const before = await state()
    const entriesBefore = audit.entries.length
    type Endpoint = { path?: unknown; options?: { method?: unknown; metadata?: Record<string, unknown> } }
    const bodies = new Map((await writes()).map((w) => [w.path, w.body]))
    const refused: string[] = []
    const wrong: string[] = []
    for (const endpoint of Object.values(auth.api as Record<string, Endpoint>)) {
      const path = endpoint?.path
      const metadata = endpoint?.options?.metadata ?? {}
      if (typeof path !== 'string' || metadata.SERVER_ONLY === true || metadata.scope === 'server') continue
      const declared = endpoint.options?.method
      const methods = (Array.isArray(declared) ? declared : [declared]).map((m) => String(m).toUpperCase())
      const write = methods.find((m) => !['GET', 'HEAD', 'OPTIONS'].includes(m))
      const method = write === '*' ? 'POST' : write
      if (!method || !isImpersonationGuarded(method, path)) continue
      const types = metadata.allowedMediaTypes
      const formOnly = Array.isArray(types) && !types.includes('application/json')
      const handler: WebHandler = (request) => {
        if (!formOnly) return auth.handler(request)
        const headers = new Headers(request.headers)
        headers.set('content-type', 'application/x-www-form-urlencoded')
        return auth.handler(new Request(request.url, { method: request.method, headers, body: '' }))
      }
      const res = await client.send(handler, method as 'POST', `/api/auth${path.replace(/:[^/]+/g, 'x')}`, bodies.get(path) ?? {})
      if (res.status !== 403 || res.json?.code !== 'IMPERSONATION_FORBIDDEN') wrong.push(`${method} ${path} : ${res.status} ${JSON.stringify(res.json)}`)
      refused.push(path)
    }
    expect(wrong).toEqual([])
    console.info(`[routes refusées] ${JSON.stringify([...refused].sort())}`)
    expect(refused).toEqual(expect.arrayContaining([
      '/organization/create', '/organization/update', '/organization/delete', '/organization/leave',
      '/organization/invite-member', '/organization/cancel-invitation', '/organization/accept-invitation', '/organization/reject-invitation',
      '/organization/update-member-role', '/organization/remove-member',
      '/update-user', '/change-password', '/revoke-session', '/revoke-sessions', '/revoke-other-sessions',
      '/two-factor/enable', '/two-factor/disable', '/two-factor/verify-totp', '/two-factor/get-totp-uri', '/two-factor/generate-backup-codes',
      '/subscription/upgrade', '/subscription/cancel', '/subscription/restore', '/subscription/billing-portal',
      '/admin/set-role', '/admin/create-user', '/admin/impersonate-user', '/oauth2/consent',
    ]))
    expect(await state()).toEqual(before)

    const entries = audit.entries.slice(entriesBefore)
    expect(entries.map((e) => e.details.path).sort()).toEqual([...refused].sort())
    for (const entry of entries) expect(entry).toMatchObject({ action: IMPERSONATION_REFUSAL_ACTION, ...attribution() })
    expect(entries.find((e) => e.details.path === '/organization/update-member-role')).toMatchObject({ organizationId: orgs.a, target: { type: 'member', id: await memberIdOf('tech') }, details: { requestedAction: 'member.role.update' } })
  })

  it('chaque route d’écriture de la console est refusée et auditée, les sept actions sur un membre comprises', async () => {
    const client = await impersonating()
    const before = await state()
    const mails = mailer.sent.length
    const entriesBefore = audit.entries.length
    const memberId = await memberIdOf('tech')
    const permitted: string[] = []
    const calls: { method: 'POST' | 'DELETE' | 'PUT' | 'PATCH'; url: string; body: unknown }[] = MEMBER_ACTIONS.map((action) => ({ method: 'POST', url: `/api/console/members/${memberId}/actions`, body: { action } }))
    for (const entry of readdirSync(API_DIR, { recursive: true, withFileTypes: true })) {
      if (!entry.isFile()) continue
      const file = relative(API_DIR, join(entry.parentPath, entry.name)).split('\\').join('/')
      const match = /^(.*?)\.(post|put|patch|delete)\.ts$/.exec(file)
      if (!match) continue
      const url = `/api/console/${(match[1] as string).replace(/\/index$/, '').replace(/\[[^\]]+\]/g, 'x')}`
      const method = (match[2] as string).toUpperCase() as 'POST' | 'DELETE'
      if (isConsoleRouteGuarded(method, url, IMPERSONATION_PERMITTED_CONSOLE_ROUTES)) calls.push({ method, url, body: {} })
      else permitted.push(`${method} ${url}`)
    }
    // Seule exception décidée (#72) : en ajouter une doit faire échouer cet essai.
    expect(permitted).toEqual(['DELETE /api/console/mcp-clients/x'])
    expect(calls.length).toBeGreaterThanOrEqual(MEMBER_ACTIONS.length + 6)
    for (const { method, url, body } of calls) {
      const res = await client.send(nitro, method, url, body)
      expect([res.status, res.json?.data?.code], `${method} ${url}`).toEqual([403, 'IMPERSONATION_FORBIDDEN'])
    }
    expect(reached).toEqual([])
    expect(mailer.sent.length).toBe(mails)
    expect(await state()).toEqual(before)
    const entries = audit.entries.slice(entriesBefore)
    expect(entries).toHaveLength(calls.length)
    for (const entry of entries) expect(entry).toMatchObject({ action: IMPERSONATION_REFUSAL_ACTION, organizationId: orgs.a, ...attribution() })
  })

  it('côté Better Auth, seuls des gestes de session et des lectures servies en POST échappent au refus', () => {
    expect([...PERMITTED_WHILE_IMPERSONATING].sort()).toEqual([
      '/admin/has-permission', '/admin/stop-impersonating', '/get-session', '/organization/check-slug',
      '/organization/has-permission', '/organization/set-active', '/sign-in/email', '/sign-out',
    ])
  })

  it('gestes courants permis : lire, changer d’organisation, révoquer un client MCP, revenir à son compte', async () => {
    const client = await impersonating()
    expect((await client.get('/get-session')).json.user.id).toBe(users.owner)
    expect((await client.get(`/organization/list-members?organizationId=${orgs.a}`)).status).toBe(200)
    expect((await client.get('/organization/list')).status).toBe(200)
    expect((await client.post('/organization/has-permission', { organizationId: orgs.a, permissions: { member: ['update'] } })).status).toBe(200)
    expect((await client.send(nitro, 'GET', '/api/console/members')).status).toBe(200)
    expect((await client.post('/organization/set-active', { organizationId: orgs.b })).status).toBe(200)
    expect((await client.get('/get-session')).json.session.activeOrganizationId).toBe(orgs.b)
    reached.length = 0
    expect((await client.send(nitro, 'DELETE', '/api/console/mcp-clients/client-1')).status).toBe(200)
    expect(reached).toHaveLength(1)
    reached.length = 0
    expect((await client.post('/admin/stop-impersonating')).status).toBe(200)
    expect((await client.get('/get-session')).json.user.id).toBe(users.instance)
    // Se déconnecter directement est permis aussi.
    expect((await (await impersonating()).post('/sign-out')).status).toBe(200)
    // Revenu à son compte, l'administrateur retrouve ses propres droits.
    expect((await client.post('/update-user', { name: `instance ${RUN}` })).status).toBe(200)
    expect([...PERMITTED_WHILE_IMPERSONATING].filter((p) => !Object.values(auth.api as Record<string, { path?: unknown }>).some((e) => e?.path === p))).toEqual([])
  })
})

describe('sans identité empruntée', () => {
  it('les mêmes écritures du propriétaire aboutissent, sans refus d’emprunt au journal', async () => {
    const owner = await signedIn('owner')
    expect((await owner.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
    const entriesBefore = audit.entries.length
    const act = await owner.send(nitro, 'POST', `/api/console/members/${await memberIdOf('tech')}/actions`, { action: 'require-two-factor' })
    expect(act.status, JSON.stringify(act.json)).toBe(200)
    for (const { path, body } of await writes()) {
      const res = await owner.post(path, body)
      expect(res.status, `${path} ${JSON.stringify(res.json)}`).toBe(200)
    }
    const after = await state()
    expect(after.organizations.find((o) => o.id === orgs.a)?.name).toBe(`Renommée ${RUN}`)
    expect(after.members.find((m) => m.userId === users.tech)?.role).toBe('viewer')
    expect(after.members.some((m) => m.userId === users.viewer)).toBe(false)
    expect(after.invitations.find((i) => i.id === pendingInvitation)?.status).toBe('canceled')
    expect(after.invitations.some((i) => i.email === email('nouveau'))).toBe(true)
    expect(audit.entries.slice(entriesBefore).some((e) => e.action === IMPERSONATION_REFUSAL_ACTION)).toBe(false)
  })
})
