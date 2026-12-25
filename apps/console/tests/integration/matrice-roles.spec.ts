// Matrice des rôles côté console (S10, issue #72) : chaque action d'administration d'organisation est
// appelée DIRECTEMENT, en HTTP, par chacun des quatre rôles. Un bouton absent ne prouve rien : c'est la
// réponse du serveur, l'état relu en base et l'entrée d'audit du refus qui sont vérifiés.
//
// Pendant de `crates/server-api/tests/roles.rs`, qui éprouve de même chaque route de rmm-server. Les
// attentes sont écrites en clair, jamais déduites de `shared/access.ts` : une erreur dans ce fichier
// doit faire échouer la suite. Le cloisonnement entre organisations est éprouvé par c3-console.spec.ts.
import { randomBytes } from 'node:crypto'

import { createApp, createRouter, toWebHandler } from 'h3'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import type { BillingPlan } from '../../server/lib/config'
import { createPool } from '../../server/lib/db'
import { createMemoryMailer } from '../../server/lib/mailer'
import { createMemberActionHandler, MEMBER_ACTIONS } from '../../server/lib/member-admin'
import { migrate } from '../../server/scripts/migrate'
import { ORG_ROLES, type OrgRole } from '../../shared/access'
import { createFakeStripe } from './fake-stripe'
import { BASE_URL, Client, type WebHandler } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Mat-${randomBytes(9).toString('base64url')}!7`
const PLANS: BillingPlan[] = [{ name: 'standard', label: 'Standard', priceId: 'test_price_standard' }]
const MANAGERS: readonly OrgRole[] = ['owner', 'admin']

let pool: pg.Pool
let auth: Auth
let nitro: WebHandler
let org = ''
let savedJwks: unknown[] = []
let counter = 0
const audit = createMemoryAuditSink()
const users: string[] = []
const actors: Record<string, { id: string; client: Client }> = {}
const email = (key: string) => `${key}-${RUN}@matrice.example`

type Resp = Awaited<ReturnType<Client['get']>>

async function createUser(key: string, role = 'user'): Promise<string> {
  const ctx = await auth.$context
  const created = await ctx.internalAdapter.createUser({ email: email(key), name: `${key} ${RUN}`, emailVerified: true, role }, { method: 'admin' })
  await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
  users.push(created.id)
  return created.id
}

async function signIn(key: string, id: string): Promise<void> {
  const client = new Client(auth)
  await client.signIn(email(key), PASSWORD)
  actors[key] = { id, client }
}

function actor(key: string): { id: string; client: Client } {
  const found = actors[key]
  if (!found) throw new Error(`acteur ${key} absent`)
  return found
}

/** Membre neuf à viser : une action acceptée ne change pas la cible du cas suivant. */
async function newMember(role: OrgRole = 'viewer'): Promise<{ userId: string; memberId: string }> {
  counter += 1
  const userId = await createUser(`cible-${counter}`)
  await auth.api.addMember({ body: { userId, role, organizationId: org } })
  const row = await pool.query<{ id: string }>(`select "id" from "member" where "organizationId" = $1 and "userId" = $2`, [org, userId])
  return { userId, memberId: row.rows[0]?.id as string }
}

async function newInvitation(): Promise<string> {
  counter += 1
  const res = await actor('owner').client.post('/organization/invite-member', { email: email(`invite-${counter}`), role: 'viewer', organizationId: org })
  if (res.status !== 200) throw new Error(`invitation : ${res.status} ${JSON.stringify(res.json)}`)
  return res.json.id
}

async function roleOf(memberId: string): Promise<string | null> {
  return (await pool.query<{ role: string }>(`select "role" from "member" where "id" = $1`, [memberId])).rows[0]?.role ?? null
}

async function invitationStatus(id: string): Promise<string | undefined> {
  return (await pool.query<{ status: string }>(`select "status" from "invitation" where "id" = $1`, [id])).rows[0]?.status
}

async function organizationName(): Promise<string | undefined> {
  return (await pool.query<{ name: string }>(`select "name" from "organization" where "id" = $1`, [org])).rows[0]?.name
}

/** Refus d'autorisation (jamais une requête mal formée, un 404 ou une erreur serveur), et sa trace. */
function expectDenied(what: string, res: Resp, action: string, actorId: string, status = 403) {
  expect(res.status, `${what} : ${JSON.stringify(res.json)}`).toBe(status)
  const entry = [...audit.entries].reverse().find((e) => e.action === action && e.actor.userId === actorId)
  expect(entry, `${what} : refus audité`).toMatchObject({ result: 'denied' })
}

function expectGranted(what: string, res: Resp) {
  expect(res.status, `${what} : ${JSON.stringify(res.json)}`).toBe(200)
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  // Une clé laissée par une autre suite, chiffrée avec un autre secret, ferait échouer la signature.
  savedJwks = (await pool.query(`select * from "jwks"`)).rows
  await pool.query(`delete from "jwks"`)
  const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
  const mailer = createMemoryMailer()
  auth = createAuth({ config, pool, mailer, audit, billing: { stripeClient: createFakeStripe().client, webhookSecret: randomBytes(24).toString('hex'), plans: PLANS } })

  const router = createRouter()
  router.post('/api/console/members/:memberId/actions', createMemberActionHandler({ auth: () => auth, pool: () => pool, audit: () => audit, mailer: () => mailer, baseUrl: () => BASE_URL }))
  const app = createApp()
  app.use(router)
  const web = toWebHandler(app)
  nitro = (request) => web(request)

  const ownerId = await createUser('owner')
  const created = await auth.api.createOrganization({ body: { name: `Matrice ${RUN}`, slug: `matrice-${RUN}`, userId: ownerId, metadata: { rmm: { kind: 'client' } } } })
  if (!created) throw new Error('organisation non créée')
  org = created.id
  await signIn('owner', ownerId)
  for (const role of ORG_ROLES) {
    if (role === 'owner') continue
    const id = await createUser(role)
    await auth.api.addMember({ body: { userId: id, role, organizationId: org } })
    await signIn(role, id)
  }
  // Administrateur de l'instance, membre d'aucune organisation.
  await signIn('instance', await createUser('instance', 'admin'))
})

afterAll(async () => {
  // Base partagée avec les autres suites : tout ce que celle-ci a créé est retiré.
  if (pool) {
    await pool.query(`delete from "subscription" where "referenceId" = $1`, [org])
    await pool.query(`delete from "invitation" where "organizationId" = $1`, [org])
    await pool.query(`delete from "member" where "organizationId" = $1 or "userId" = any($2)`, [org, users])
    await pool.query(`delete from "organization" where "id" = $1`, [org])
    await pool.query(`delete from "session" where "userId" = any($1)`, [users])
    await pool.query(`delete from "account" where "userId" = any($1)`, [users])
    await pool.query(`delete from "user" where "id" = any($1)`, [users])
    await pool.query(`delete from "jwks"`)
    await pool.query(`insert into "jwks" select * from json_populate_recordset(null::"jwks", $1::json)`, [JSON.stringify(savedJwks)])
    await pool.end()
  }
})

describe.each(ORG_ROLES)('organisation et membres : %s', (role) => {
  const manager = MANAGERS.includes(role)

  it('renommer l’organisation', async () => {
    const { client, id } = actor(role)
    const before = await organizationName()
    const name = `Renommée par ${role} ${RUN}`
    const res = await client.post('/organization/update', { organizationId: org, data: { name } })
    if (manager) expectGranted('update', res)
    else expectDenied('update', res, 'organization.update', id)
    expect(await organizationName()).toBe(manager ? name : before)
  })

  it('inviter un membre', async () => {
    const { client, id } = actor(role)
    const address = email(`nouveau-${role}`)
    const res = await client.post('/organization/invite-member', { email: address, role: 'viewer', organizationId: org })
    if (manager) expectGranted('invite-member', res)
    else expectDenied('invite-member', res, 'member.invite', id)
    const rows = await pool.query(`select 1 from "invitation" where "organizationId" = $1 and "email" = $2`, [org, address])
    expect(rows.rowCount).toBe(manager ? 1 : 0)
  })

  it('annuler une invitation', async () => {
    const { client, id } = actor(role)
    const invitationId = await newInvitation()
    const res = await client.post('/organization/cancel-invitation', { invitationId })
    if (manager) expectGranted('cancel-invitation', res)
    else expectDenied('cancel-invitation', res, 'invitation.cancel', id)
    expect(await invitationStatus(invitationId)).toBe(manager ? 'canceled' : 'pending')
  })

  it('changer un rôle', async () => {
    const { client, id } = actor(role)
    const { memberId } = await newMember()
    const res = await client.post('/organization/update-member-role', { memberId, role: 'technician', organizationId: org })
    if (manager) expectGranted('update-member-role', res)
    else expectDenied('update-member-role', res, 'member.role.update', id)
    expect(await roleOf(memberId)).toBe(manager ? 'technician' : 'viewer')
  })

  it('retirer un membre', async () => {
    const { client, id } = actor(role)
    const { memberId } = await newMember()
    const res = await client.post('/organization/remove-member', { memberIdOrEmail: memberId, organizationId: org })
    if (manager) expectGranted('remove-member', res)
    else expectDenied('remove-member', res, 'member.remove', id, 401)
    expect(await roleOf(memberId)).toBe(manager ? null : 'viewer')
  })

  it('nommer, rétrograder, retirer un propriétaire : au seul propriétaire', async () => {
    const { client, id } = actor(role)
    const owner = role === 'owner'
    const promoted = await newMember()
    const demoted = await newMember('owner')
    const removed = await newMember('owner')
    const attempts = [
      { what: 'nommer', action: 'member.role.update', res: await client.post('/organization/update-member-role', { memberId: promoted.memberId, role: 'owner', organizationId: org }) },
      { what: 'rétrograder', action: 'member.role.update', res: await client.post('/organization/update-member-role', { memberId: demoted.memberId, role: 'viewer', organizationId: org }) },
      { what: 'retirer', action: 'member.remove', res: await client.post('/organization/remove-member', { memberIdOrEmail: removed.memberId, organizationId: org }) },
      { what: 'inviter', action: 'member.invite', res: await client.post('/organization/invite-member', { email: email(`proprietaire-${role}`), role: 'owner', organizationId: org }) },
    ]
    for (const { what, action, res } of attempts) {
      if (owner) expectGranted(what, res)
      else {
        expectDenied(what, res, action, id)
        expect(res.json?.code, what).toBe('ONLY_OWNER_MANAGES_OWNERS')
      }
    }
    expect(await roleOf(promoted.memberId)).toBe(owner ? 'owner' : 'viewer')
    expect(await roleOf(demoted.memberId)).toBe(owner ? 'viewer' : 'owner')
    expect(await roleOf(removed.memberId)).toBe(owner ? null : 'owner')
  })

  it('actions d’administration sur le compte d’un membre', async () => {
    const { client, id } = actor(role)
    const { memberId, userId } = await newMember()
    const act = (action: string) => client.send(nitro, 'POST', `/api/console/members/${memberId}/actions`, { action })
    if (manager) {
      // Une action suffit à montrer que le droit est accordé ; chaque effet est éprouvé par member-admin.spec.ts.
      expectGranted('require-two-factor', await act('require-two-factor'))
    } else {
      for (const action of MEMBER_ACTIONS) {
        const res = await act(action)
        expect([res.status, res.json?.data?.code], action).toEqual([403, 'FORBIDDEN'])
      }
      const denied = audit.entries.filter((e) => e.actor.userId === id && e.target.id === memberId && e.result === 'denied')
      expect(denied).toHaveLength(MEMBER_ACTIONS.length)
    }
    const state = await pool.query(
      `select u."twoFactorRequired" is true as "twoFactor", u."passwordChangeRequired" is true as "password", m."disabledAt" is not null as "disabled"
         from "user" u join "member" m on m."userId" = u."id" where u."id" = $1`,
      [userId],
    )
    expect(state.rows[0]).toEqual({ twoFactor: manager, password: false, disabled: false })
  })

  it('facturation : au seul propriétaire', async () => {
    const { client } = actor(role)
    const list = await client.get(`/subscription/list?customerType=organization&referenceId=${org}`)
    const overview = await client.get(`/billing/overview?organizationId=${org}`)
    expect([list.status, overview.status]).toEqual(role === 'owner' ? [200, 200] : [401, 403])
  })

  it('administration de l’instance : refusée à tout rôle d’organisation, propriétaire compris', async () => {
    const { client, id } = actor(role)
    const { userId, memberId } = await newMember()
    const calls: [string, Record<string, unknown>][] = [
      ['set-role', { userId, role: 'admin' }],
      ['create-user', { email: email(`cree-${role}`), name: 'Compte refusé', password: PASSWORD, role: 'admin' }],
      ['update-user', { userId, data: { name: 'Renommé' } }],
      ['ban-user', { userId }],
      ['unban-user', { userId }],
      ['remove-user', { userId }],
      ['set-user-password', { userId, newPassword: `${PASSWORD}-autre` }],
      ['impersonate-user', { userId }],
      ['revoke-user-sessions', { userId }],
      ['revoke-user-session', { sessionToken: 'jeton-inconnu' }],
    ]
    for (const [name, body] of calls) expectDenied(name, await client.post(`/admin/${name}`, body), `admin.${name}`, id)
    // Lectures : refusées aussi (non auditées).
    expect((await client.get(`/admin/get-user?id=${userId}`)).status, 'get-user').toBe(403)
    expect((await client.get('/admin/list-users?limit=1')).status, 'list-users').toBe(403)
    expect((await client.post('/admin/list-user-sessions', { userId })).status, 'list-user-sessions').toBe(403)

    const target = await pool.query(`select "name", "role", "banned" is true as "banned" from "user" where "id" = $1`, [userId])
    expect(target.rows[0]).toEqual({ name: `cible-${counter} ${RUN}`, role: 'user', banned: false })
    expect(await roleOf(memberId)).toBe('viewer')
    expect((await pool.query(`select 1 from "user" where "email" = $1`, [email(`cree-${role}`)])).rowCount).toBe(0)

    const created = await client.post('/organization/create', { name: `Refusée ${role}`, slug: `refusee-${role}-${RUN}` })
    expectDenied('create', created, 'organization.create', id)
  })
})

describe('administrateur de l’instance', () => {
  it('sans appartenance, il n’administre aucune organisation', async () => {
    const { client } = actor('instance')
    const { memberId } = await newMember()
    const name = await organizationName()
    const attempts = [
      await client.post('/organization/update', { organizationId: org, data: { name: 'Détournée' } }),
      await client.post('/organization/invite-member', { email: email('instance-invite'), role: 'viewer', organizationId: org }),
      await client.post('/organization/update-member-role', { memberId, role: 'admin', organizationId: org }),
      await client.post('/organization/remove-member', { memberIdOrEmail: memberId, organizationId: org }),
      await client.post('/organization/delete', { organizationId: org }),
    ]
    for (const res of attempts) expect([res.status, res.json?.code]).toEqual([403, 'ORGANIZATION_NOT_ACTIVE'])
    expect(await roleOf(memberId)).toBe('viewer')
    expect(await organizationName()).toBe(name)
  })
})

// En dernier : le propriétaire supprime réellement l'organisation de la suite.
describe('supprimer l’organisation', () => {
  it('refusé à l’administrateur, au technicien et au lecteur, permis au propriétaire', async () => {
    for (const role of ['viewer', 'technician', 'admin']) {
      const { client, id } = actor(role)
      expectDenied(`delete (${role})`, await client.post('/organization/delete', { organizationId: org }), 'organization.delete', id)
      expect(await organizationName(), role).toBeDefined()
    }
    expectGranted('delete (owner)', await actor('owner').client.post('/organization/delete', { organizationId: org }))
    expect(await organizationName()).toBeUndefined()
  })
})
