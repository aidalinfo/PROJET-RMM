// C3 côté console (CDC §7.5, ADR 0004) : un utilisateur de l'organisation A vise, par identifiant direct,
// les membres, les invitations et l'abonnement de l'organisation B, par les endpoints de Better Auth
// (`/api/auth/*`) et par les routes Nitro de la console (`server/api/console/**`). Chaque tentative
// doit donner un refus ou une absence, et aucune réponse ne doit citer une donnée de B.
//
// Comme le C3 des services Rust (crates/server-api/tests/c3_http.rs), deux méta-tests ferment la liste :
// - chaque endpoint exposé par l'instance Better Auth de la console est éprouvé ici, ou déclaré sans
//   ressource d'organisation (avec la raison) ;
// - chaque fichier de route de `server/api/**` est éprouvé ici, ou déclaré sans ressource d'organisation.
// Un endpoint (nouveau plugin, montée de version) ou une route ajoutés sans y être classés font échouer
// la suite.
//
// Serveur d'autorisation du MCP (`@better-auth/oauth-provider`) : consentements et jetons appartiennent à
// une PERSONNE ; A ne liste ni ne révoque la connexion de B, et l'écran de consentement ne décrit que
// les organisations de la session. Les routes de gestion des clients du fournisseur sont fermées (404).
import { randomBytes } from 'node:crypto'
import { readdirSync } from 'node:fs'
import { relative } from 'node:path'
import { fileURLToPath } from 'node:url'

import { createApp, createRouter, toWebHandler } from 'h3'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import type { BillingPlan } from '../../server/lib/config'
import { createInvitationHandler, createMembersHandler } from '../../server/lib/console-handlers'
import { createInstanceInfoHandler } from '../../server/lib/instance-info'
import { createMemberActionHandler, MEMBER_ACTIONS } from '../../server/lib/member-admin'
import { createMcpClientRevokeHandler, createMcpClientsListHandler, createMcpConsentHandler } from '../../server/lib/mcp-handlers'
import type { CompanyRecord } from '../../server/lib/onboarding/company-registry'
import { createFakeESignProvider, OPENAPI_CALLBACK_SECRET_HEADER } from '../../server/lib/onboarding/esign'
import {
  createOnboardingContractHandler,
  createOnboardingDocumentHandler,
  createOnboardingGetHandler,
  createOnboardingListHandler,
  createOnboardingLookupHandler,
  createOnboardingReviewHandler,
  createOnboardingReviewListHandler,
  createOnboardingStartHandler,
  createOnboardingUsageHandler,
  createOnboardingCancelHandler,
  createOpenapiCallbackHandler,
} from '../../server/lib/onboarding/handlers'
import { createSignupOrganizationHandler, createSignupOrganizationInfoHandler } from '../../server/lib/signup/handlers'
import { createSignupService } from '../../server/lib/signup/service'
import { createOnboardingService, type OnboardingService } from '../../server/lib/onboarding/service'
import { isOpenOAuthPath } from '../../server/lib/mcp-oauth'
import { invitationKey } from '../../server/lib/invitation-key'
import { createAiAccessReader, createOrgRemnantsReader, createRmmOrgIpAllowlist } from '../../server/lib/rmm-schema'
import { createMemoryMailer } from '../../server/lib/mailer'
import { checkSchemaName, createPool } from '../../server/lib/db'
import { migrate } from '../../server/scripts/migrate'
import { createFakeStripe } from './fake-stripe'
import { BASE_URL, Client, type WebHandler } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `C3-${randomBytes(9).toString('base64url')}!4`
const RETURN = '/settings/billing'
const PLANS: BillingPlan[] = [{ name: 'standard', label: 'Standard', priceId: 'test_price_standard' }]
const API_DIR = fileURLToPath(new URL('../../server/api', import.meta.url))
const SECRET = randomBytes(32).toString('base64url')

let pool: pg.Pool
let auth: Auth
let nitro: WebHandler
/** Clés JWKS des autres suites (chiffrées avec LEUR secret), mises de côté puis remises. */
let savedJwks: unknown[] = []
const fake = createFakeStripe()
const users: Record<string, string> = {}
const orgs: Record<string, string> = {}
const b = { slug: `c3-b-${RUN}`, name: `Organisation B ${RUN}`, memberId: '', invitationId: '', canceledInvitationId: '', subscriptionId: `sub-c3-${RUN}`, mcpClientId: '', onboardingId: '', esignRequestId: '' }
/** Onboarding d'une structure (issue #253) : registre et signature factices ; la structure de B porte le nom de B. */
const esign = createFakeESignProvider()
const CALLBACK_SECRET = randomBytes(24).toString('hex')
const SIREN_A = '552100554'
const SIREN_B = '732829320'
let onboarding: OnboardingService
const email = (key: string) => `${key}-${RUN}@c3.example`

/** Endpoints Better Auth éprouvés (chemin) et fichiers de route `server/api/**` éprouvés. */
const probedEndpoints = new Set<string>()
const probedRoutes = new Set<string>()

/** Chaînes propres à B qui ne doivent apparaître dans aucune réponse faite à A. */
function markersOfB(): string[] {
  return [b.name, b.slug, email('owner-b'), email('tech-b'), email('invitee-b'), `cus_c3_${RUN}`, `sub_stripe_c3_${RUN}`]
}

type Resp = { status: number; json: any; headers: Headers }

function assertNoDataOfB(what: string, res: Resp) {
  const text = JSON.stringify(res.json ?? '')
  for (const marker of markersOfB()) {
    expect(text.includes(marker), `${what} : la réponse cite « ${marker} » de l'organisation B : ${text}`).toBe(false)
  }
}

/** Appel à `/api/auth<path>` (route `auth/[...all].ts`), retenu pour le méta-test. */
async function probe(client: Client, method: 'GET' | 'POST', path: string, body?: unknown): Promise<Resp> {
  probedEndpoints.add(path.split('?')[0] as string)
  probedRoutes.add('auth/[...all].ts')
  const res = method === 'GET' ? await client.get(path) : await client.post(path, body ?? {})
  assertNoDataOfB(`${method} ${path}`, res)
  return res
}

/** Appel à une route Nitro de la console, retenu pour le méta-test. */
async function probeRoute(client: Client, routeFile: string, url: string, method: 'GET' | 'DELETE' | 'POST' = 'GET', body?: unknown): Promise<Resp> {
  probedRoutes.add(routeFile)
  const res = await client.send(nitro, method, url, body)
  assertNoDataOfB(`${method} ${url}`, res)
  return res
}

function expectRefused(what: string, res: Resp, code?: string) {
  expect(res.status, `${what} : refus attendu, reçu ${res.status} ${JSON.stringify(res.json)}`).toBeGreaterThanOrEqual(400)
  expect(res.status, `${what} : refus attendu, pas une erreur serveur`).toBeLessThan(500)
  if (code) expect(res.json?.code, what).toBe(code)
}

async function ensureUser(key: string, role = 'user'): Promise<string> {
  const ctx = await auth.$context
  const created = await ctx.internalAdapter.createUser({ email: email(key), name: `${key} ${RUN}`, emailVerified: true, role }, { method: 'admin' })
  await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
  return created.id
}

async function signedIn(key: string): Promise<Client> {
  const client = new Client(auth)
  await client.signIn(email(key), PASSWORD)
  return client
}

/** État de B relu en base : rien ne doit avoir changé après les tentatives de A. */
async function stateOfB() {
  const org = await pool.query(`select "name", "slug" from "organization" where "id" = $1`, [orgs.b])
  const members = await pool.query(`select "id", "role" from "member" where "organizationId" = $1 order by "id"`, [orgs.b])
  const invitations = await pool.query(`select "id", "status", "role" from "invitation" where "organizationId" = $1 order by "id"`, [orgs.b])
  const subscriptions = await pool.query(`select "id", "plan", "status", "cancelAtPeriodEnd" from "subscription" where "referenceId" = $1`, [orgs.b])
  const onboardings = await pool.query(`select "id", "status", "usage", "signerEmail", "esignRequestId", "updatedAt" from "structureOnboarding" where "userId" = $1 order by "id"`, [users['owner-b']])
  const mcpConsents = await pool.query(`select "id", "clientId" from "oauthConsent" where "userId" = $1 order by "id"`, [users['owner-b']])
  const mcpClients = await pool.query(`select "clientId", "name", "redirectUris" from "oauthClient" where "clientId" = $1`, [b.mcpClientId])
  return { org: org.rows, members: members.rows, invitations: invitations.rows, subscriptions: subscriptions.rows, mcpConsents: mcpConsents.rows, mcpClients: mcpClients.rows, onboardings: onboardings.rows }
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  // `/get-session` signe un JWT (en-tête `set-auth-jwt`) : une clé laissée par une autre suite, chiffrée
  // avec un autre secret, ferait échouer la signature.
  savedJwks = (await pool.query(`select * from "jwks"`)).rows
  await pool.query(`delete from "jwks"`)
  const config = { baseUrl: BASE_URL, secret: SECRET, jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false, mcpEnabled: true }
  auth = createAuth({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink(), billing: { stripeClient: fake.client, webhookSecret: randomBytes(24).toString('hex'), plans: PLANS } })

  // Routes Nitro de la console, montées comme dans `server/api/console/**` (mêmes fabriques).
  const router = createRouter()
  router.get('/api/console/members', createMembersHandler({ auth: () => auth, pool: () => pool }))
  router.post('/api/console/members/:memberId/actions', createMemberActionHandler({ auth: () => auth, pool: () => pool, audit: () => createMemoryAuditSink(), mailer: () => createMemoryMailer(), baseUrl: () => BASE_URL }))
  router.get('/api/console/invitations/:id', createInvitationHandler({ pool: () => pool, secret: () => SECRET }))
  router.get('/api/console/mcp-clients', createMcpClientsListHandler({ auth: () => auth, pool: () => pool }))
  router.delete('/api/console/mcp-clients/:clientId', createMcpClientRevokeHandler({ auth: () => auth, pool: () => pool, audit: () => createMemoryAuditSink() }))
  router.get('/api/console/mcp-consent', createMcpConsentHandler({ auth: () => auth, aiAccess: () => createAiAccessReader(pool), orgAllowlist: () => createRmmOrgIpAllowlist(pool) }))
  router.get(
    '/api/console/instance',
    createInstanceInfoHandler({
      auth: () => auth,
      pool: () => pool,
      info: () => ({ version: 'test', production: false, smtpConfigured: false, billingConfigured: true, mcpEnabled: false }),
      tls: async () => ({ host: 'localhost', validTo: null, validFrom: null, issuer: null, trusted: null, error: 'not_https' as const }),
    }),
  )
  // Onboarding d'une structure (issue #253) : mêmes fabriques que server/api/console/onboarding/**.
  const company = (siren: string, name: string): CompanyRecord => ({ siren, siret: null, name, legalCategory: '5710', activityCode: '62.02A', address: '1 rue de B', postalCode: '75001', city: 'Paris', partialDiffusion: false })
  onboarding = createOnboardingService({
    pool,
    audit: createMemoryAuditSink(),
    registry: { lookup: async (n) => (n.replace(/\s/g, '') === SIREN_B ? company(SIREN_B, b.name) : company(SIREN_A, `Structure A ${RUN}`)) },
    esign,
    createOrganization: (body) => auth.api.createOrganization({ body }),
    serviceUrl: BASE_URL,
  })
  const onb = { auth: () => auth, service: () => onboarding }
  router.get('/api/console/onboarding', createOnboardingListHandler(onb))
  router.post('/api/console/onboarding', createOnboardingStartHandler(onb))
  router.post('/api/console/onboarding/lookup', createOnboardingLookupHandler(onb))
  router.get('/api/console/onboarding/:id', createOnboardingGetHandler(onb))
  router.post('/api/console/onboarding/:id/usage', createOnboardingUsageHandler(onb))
  router.post('/api/console/onboarding/:id/contract', createOnboardingContractHandler(onb))
  router.post('/api/console/onboarding/:id/cancel', createOnboardingCancelHandler(onb))
  router.get('/api/console/onboarding/:id/documents/:kind', createOnboardingDocumentHandler(onb))
  router.get('/api/console/onboarding-reviews', createOnboardingReviewListHandler(onb))
  router.post('/api/console/onboarding-reviews/:id', createOnboardingReviewHandler(onb))
  router.post('/api/public/esign/openapi', createOpenapiCallbackHandler({ service: () => onboarding, callbackSecret: () => CALLBACK_SECRET }))
  // Inscription libre (ADR 0035), ouverte ici : mêmes fabriques que server/api/console/signup/**.
  const signupRuntime = { config: { altchaKey: 'k'.repeat(32), legalVersions: { cgu: '1', cgv: '1', privacy: '1', dpa: '1' }, legalUrls: { cgu: 'u', cgv: 'u', privacy: 'u', dpa: 'u' }, maxPerIpPerDay: 10, maxPerDay: 10, maxTrialOrgs: 10, blockedDomains: [] }, verifyAltcha: () => false }
  const signupService = createSignupService({ pool, dataPool: pool, audit: createMemoryAuditSink(), mailer: createMemoryMailer(), publicMail: async () => false, baseUrl: BASE_URL, hashPassword: async () => 'x', runtime: signupRuntime })
  const own = { auth: () => auth, service: () => signupService, baseUrl: () => BASE_URL }
  router.get('/api/console/signup', createSignupOrganizationInfoHandler(own))
  router.post('/api/console/signup', createSignupOrganizationHandler(own))
  const app = createApp()
  app.use(router)
  const web = toWebHandler(app)
  nitro = (request) => web(request)

  for (const key of ['owner-a', 'owner-b', 'tech-b']) users[key] = await ensureUser(key)
  const create = async (slug: string, name: string, owner: string) => {
    const org = await auth.api.createOrganization({ body: { name, slug, userId: users[owner], metadata: { rmm: { kind: 'client' } } } })
    if (!org) throw new Error(`organisation ${slug} non créée`)
    return org.id
  }
  orgs.a = await create(`c3-a-${RUN}`, `Organisation A ${RUN}`, 'owner-a')
  orgs.b = await create(b.slug, b.name, 'owner-b')
  await auth.api.addMember({ body: { userId: users['tech-b'] as string, role: 'technician', organizationId: orgs.b as string } })
  const memberB = await pool.query<{ id: string }>(`select "id" from "member" where "organizationId" = $1 and "userId" = $2`, [orgs.b, users['tech-b']])
  b.memberId = memberB.rows[0]?.id ?? ''

  // Invitations de B : une en attente, une annulée (le propriétaire de B agit dans SA session).
  const ownerB = await signedIn('owner-b')
  const invited = await ownerB.post('/organization/invite-member', { email: email('invitee-b'), role: 'viewer', organizationId: orgs.b })
  const canceled = await ownerB.post('/organization/invite-member', { email: email('canceled-b'), role: 'viewer', organizationId: orgs.b })
  if (invited.status !== 200 || canceled.status !== 200) throw new Error(`invitations de B : ${invited.status} ${canceled.status}`)
  b.invitationId = invited.json.id
  b.canceledInvitationId = canceled.json.id
  expect((await ownerB.post('/organization/cancel-invitation', { invitationId: b.canceledInvitationId })).status).toBe(200)

  // Client MCP autorisé par le propriétaire de B (consentement posé par l'adaptateur ; le parcours complet
  // est couvert par mcp-oauth.spec.ts). Son nom cite B : aucune réponse faite à A ne doit le contenir.
  const registered = await auth.handler(
    new Request(`${BASE_URL}/api/auth/oauth2/register`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-rmm-client-ip': '198.19.0.1' },
      body: JSON.stringify({ client_name: `Client MCP de ${b.name}`, redirect_uris: ['http://127.0.0.1:53682/callback'], token_endpoint_auth_method: 'none' }),
    }),
  )
  if (registered.status >= 300) throw new Error(`client MCP de B : ${registered.status} ${await registered.text()}`)
  b.mcpClientId = ((await registered.json()) as { client_id: string }).client_id
  const now = new Date()
  await (await auth.$context).adapter.create({ model: 'oauthConsent', data: { clientId: b.mcpClientId, userId: users['owner-b'], scopes: ['openid', 'offline_access'], createdAt: now, updatedAt: now } })

  // Onboarding de B en cours de signature (contrat généré, demande factice créée).
  const startedB = await ownerB.send(nitro, 'POST', '/api/console/onboarding', { number: SIREN_B, locale: 'fr' })
  if (startedB.status !== 201) throw new Error(`onboarding de B : ${startedB.status} ${JSON.stringify(startedB.json)}`)
  b.onboardingId = startedB.json.id
  expect((await ownerB.send(nitro, 'POST', `/api/console/onboarding/${b.onboardingId}/usage`, { usage: 'msp' })).status).toBe(200)
  const sentB = await ownerB.send(nitro, 'POST', `/api/console/onboarding/${b.onboardingId}/contract`, { signer: { firstName: 'Bea', lastName: 'Bé', email: email('owner-b') }, locale: 'fr' })
  if (sentB.status !== 200 || sentB.json.status !== 'signing') throw new Error(`contrat de B : ${sentB.status} ${JSON.stringify(sentB.json)}`)
  b.esignRequestId = [...esign.requests.keys()].at(-1) as string

  // Abonnement actif de B, posé en base (le parcours Stripe complet est couvert par billing.spec.ts).
  await pool.query(
    `insert into "subscription" ("id", "plan", "referenceId", "stripeCustomerId", "stripeSubscriptionId", "status", "seats", "cancelAtPeriodEnd")
     values ($1, 'standard', $2, $3, $4, 'active', 2, false)`,
    [b.subscriptionId, orgs.b, `cus_c3_${RUN}`, `sub_stripe_c3_${RUN}`],
  )
})

afterAll(async () => {
  // Base partagée avec les autres suites (elles comptent utilisateurs, membres et organisations) : tout
  // ce que cette suite a créé est retiré.
  if (pool) {
    const orgIds = Object.values(orgs)
    const userIds = Object.values(users)
    await pool.query(`delete from "oauthConsent" where "clientId" = $1 or "userId" = any($2)`, [b.mcpClientId, userIds])
    await pool.query(`delete from "oauthClientResource" where "clientId" = $1`, [b.mcpClientId])
    await pool.query(`delete from "oauthClient" where "clientId" = $1`, [b.mcpClientId])
    await pool.query(`delete from "subscription" where "referenceId" = any($1)`, [orgIds])
    await pool.query(`delete from "invitation" where "organizationId" = any($1)`, [orgIds])
    await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [orgIds, userIds])
    await pool.query(`delete from "organization" where "id" = any($1)`, [orgIds])
    await pool.query(`delete from "session" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "account" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
    await pool.query(`delete from "jwks"`)
    await pool.query(`insert into "jwks" select * from json_populate_recordset(null::"jwks", $1::json)`, [JSON.stringify(savedJwks)])
    await pool.end()
  }
})

describe("C3 console : l'organisation A n'atteint aucune ressource de B", () => {
  let before: Awaited<ReturnType<typeof stateOfB>>
  let alice: Client

  beforeAll(async () => {
    before = await stateOfB()
    expect(before.members).toHaveLength(2)
    expect(before.invitations.map((i: { status: string }) => i.status).sort()).toEqual(['canceled', 'pending'])
    expect(before.subscriptions).toHaveLength(1)
    expect(before.mcpConsents).toHaveLength(1)
    expect(before.mcpClients).toHaveLength(1)
    alice = await signedIn('owner-a')
    // Session de A : organisation active A (première organisation de l'utilisateur).
    expect((await alice.get('/get-session')).json.session.activeOrganizationId).toBe(orgs.a)
  })

  it("organisation B : ni lue, ni modifiée, ni activée, par identifiant ou par slug", async () => {
    const B = orgs.b as string
    expectRefused('get-full-organization (id)', await probe(alice, 'GET', `/organization/get-full-organization?organizationId=${B}`), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('get-full-organization (slug)', await probe(alice, 'GET', `/organization/get-full-organization?organizationSlug=${b.slug}`), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('get-organization', await probe(alice, 'GET', `/organization/get-organization?organizationId=${B}`), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('update', await probe(alice, 'POST', '/organization/update', { organizationId: B, data: { name: 'Détournée' } }), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('delete', await probe(alice, 'POST', '/organization/delete', { organizationId: B }), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('leave', await probe(alice, 'POST', '/organization/leave', { organizationId: B }), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('has-permission', await probe(alice, 'POST', '/organization/has-permission', { organizationId: B, permissions: { member: ['delete'] } }), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('get-active-member-role', await probe(alice, 'GET', `/organization/get-active-member-role?organizationId=${B}`), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('set-active', await probe(alice, 'POST', '/organization/set-active', { organizationId: B }))
    expectRefused('set-active (slug)', await probe(alice, 'POST', '/organization/set-active', { organizationSlug: b.slug }))
    // Better Auth, sur un `set-active` refusé (non-membre), RETIRE l'organisation active de la session
    // (échec fermé) : la session ne pointe pas sur B, elle ne pointe plus sur rien. On réactive A.
    expect((await alice.get('/get-session')).json.session.activeOrganizationId ?? null).toBeNull()
    expect((await alice.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)

    // Lectures sans identifiant : seulement ce qui concerne A.
    const list = await probe(alice, 'GET', '/organization/list')
    expect(list.status).toBe(200)
    expect((list.json as { id: string }[]).map((o) => o.id)).toEqual([orgs.a])
    const member = await probe(alice, 'GET', '/organization/get-active-member')
    expect([member.status, member.json?.organizationId]).toEqual([200, orgs.a])
    const role = await probe(alice, 'GET', '/organization/get-active-member-role')
    expect(role.status).toBe(200)
  })

  it('membres de B : ni listés, ni modifiés, ni retirés, désignés par identifiant ou par adresse', async () => {
    const B = orgs.b as string
    expectRefused('list-members', await probe(alice, 'GET', `/organization/list-members?organizationId=${B}`), 'ORGANIZATION_NOT_ACTIVE')
    // Sans `organizationId` : la cible est cherchée dans l'organisation active, où elle n'est pas.
    expectRefused('update-member-role (id seul)', await probe(alice, 'POST', '/organization/update-member-role', { memberId: b.memberId, role: 'viewer' }), 'MEMBER_NOT_FOUND')
    expectRefused('update-member-role (organisation B)', await probe(alice, 'POST', '/organization/update-member-role', { memberId: b.memberId, role: 'viewer', organizationId: B }), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('remove-member (id seul)', await probe(alice, 'POST', '/organization/remove-member', { memberIdOrEmail: b.memberId }), 'MEMBER_NOT_FOUND')
    expectRefused('remove-member (adresse)', await probe(alice, 'POST', '/organization/remove-member', { memberIdOrEmail: email('tech-b') }), 'MEMBER_NOT_FOUND')
    expectRefused('invite-member (organisation B)', await probe(alice, 'POST', '/organization/invite-member', { email: email('detour'), role: 'admin', organizationId: B }), 'ORGANIZATION_NOT_ACTIVE')

    // Liste de A : ses seuls membres.
    const own = await probe(alice, 'GET', '/organization/list-members')
    expect(own.status).toBe(200)
    expect((own.json.members as { userId: string }[]).map((m) => m.userId)).toEqual([users['owner-a']])
  })

  it('invitations de B : ni listées, ni lues, ni acceptées, ni refusées, ni annulées', async () => {
    const B = orgs.b as string
    expectRefused('list-invitations', await probe(alice, 'GET', `/organization/list-invitations?organizationId=${B}`), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('get-invitation', await probe(alice, 'GET', `/organization/get-invitation?id=${b.invitationId}`))
    expectRefused('accept-invitation', await probe(alice, 'POST', '/organization/accept-invitation', { invitationId: b.invitationId }))
    expectRefused('reject-invitation', await probe(alice, 'POST', '/organization/reject-invitation', { invitationId: b.invitationId }))
    expectRefused('cancel-invitation', await probe(alice, 'POST', '/organization/cancel-invitation', { invitationId: b.invitationId }), 'ORGANIZATION_NOT_ACTIVE')
    // Invitations adressées à l'utilisateur : aucune de B.
    const mine = await probe(alice, 'GET', '/organization/list-user-invitations')
    expect(mine.status).toBe(200)
    expect(mine.json).toEqual([])
    const own = await probe(alice, 'GET', '/organization/list-invitations')
    expect([own.status, own.json]).toEqual([200, []])
  })

  it("onboarding de la structure de B : ni lu, ni modifié, ni envoyé, ni téléchargé, ni activé par callback", async () => {
    const id = b.onboardingId
    const base = '/api/console/onboarding'
    expectRefused('onboarding (lecture)', await probeRoute(alice, 'console/onboarding/[id].get.ts', `${base}/${id}`))
    expectRefused('onboarding (usage)', await probeRoute(alice, 'console/onboarding/[id]/usage.post.ts', `${base}/${id}/usage`, 'POST', { usage: 'internal' }))
    expectRefused('onboarding (contrat)', await probeRoute(alice, 'console/onboarding/[id]/contract.post.ts', `${base}/${id}/contract`, 'POST', { signer: { firstName: 'Ali', lastName: 'Ce', email: email('owner-a') } }))
    // Annulation de la demande de signature de B par A : refusée, la demande de B reste en cours.
    const requestsBefore = esign.requests.get(b.esignRequestId)?.state
    expectRefused('onboarding (annulation)', await probeRoute(alice, 'console/onboarding/[id]/cancel.post.ts', `${base}/${id}/cancel`, 'POST', {}))
    expect(esign.requests.get(b.esignRequestId)?.state).toBe(requestsBefore)
    for (const kind of ['contract', 'signed', 'audit']) {
      expectRefused(`onboarding (document ${kind})`, await probeRoute(alice, 'console/onboarding/[id]/documents/[kind].get.ts', `${base}/${id}/documents/${kind}`))
    }
    // Liste : seulement les onboardings de A (aucun encore), puis le sien après ouverture.
    const list = await probeRoute(alice, 'console/onboarding/index.get.ts', base)
    expect([list.status, list.json.enabled, list.json.onboardings]).toEqual([200, true, []])
    const own = await probeRoute(alice, 'console/onboarding/index.post.ts', base, 'POST', { number: SIREN_A, locale: 'fr' })
    expect(own.status).toBe(201)
    const lookup = await probeRoute(alice, 'console/onboarding/lookup.post.ts', `${base}/lookup`, 'POST', { number: SIREN_A })
    expect([lookup.status, lookup.json.siren]).toEqual([200, SIREN_A])
    const after = await probeRoute(alice, 'console/onboarding/index.get.ts', base)
    expect((after.json.onboardings as { id: string }[]).map((o) => o.id)).toEqual([own.json.id])
    // Callback public : sans le secret, la demande de B n'est ni lue ni avancée.
    esign.settle(b.esignRequestId, 'signed')
    try {
      probedRoutes.add('public/esign/openapi.post.ts')
      const anonymous = new Client(auth)
      for (const headers of [{}, { [OPENAPI_CALLBACK_SECRET_HEADER]: 'faux-secret' }]) {
        const res = await nitro(new Request(`${BASE_URL}/api/public/esign/openapi`, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: JSON.stringify({ data: { id: b.esignRequestId, state: 'DONE' } }) }))
        expect(res.status, JSON.stringify(headers)).toBe(401)
      }
      expectRefused('onboarding (lecture après callback refusé)', await anonymous.send(nitro, 'GET', `${base}/${id}`))
    } finally {
      esign.settle(b.esignRequestId, 'pending')
    }
    await pool.query(`delete from "structureOnboarding" where "id" = $1`, [own.json.id])
  })

  it("déclaration hors de France d'un compte de B : ni listée, ni approuvée, ni refusée par A (issue #263)", async () => {
    const techB = await signedIn('tech-b')
    const declared = await techB.send(nitro, 'POST', '/api/console/onboarding', { country: 'US', declared: { name: b.name, number: 'DE-7654321', address: '1 Market St', city: 'Wilmington, DE' }, locale: 'en' })
    expect(declared.status, JSON.stringify(declared.json)).toBe(201)
    expect(declared.json.verification).toBe('pending_review')
    const before = await pool.query(`select "verification", "reviewedBy", "updatedAt" from "structureOnboarding" where "id" = $1`, [declared.json.id])
    try {
      const base = '/api/console/onboarding-reviews'
      expectRefused('revue (liste)', await probeRoute(alice, 'console/onboarding-reviews/index.get.ts', base))
      for (const decision of ['approve', 'reject']) {
        expectRefused(`revue (${decision})`, await probeRoute(alice, 'console/onboarding-reviews/[id].post.ts', `${base}/${declared.json.id}`, 'POST', { decision, note: 'essai' }))
      }
      // Sans session : 401.
      expect((await new Client(auth).send(nitro, 'GET', base)).status).toBe(401)
      const after = await pool.query(`select "verification", "reviewedBy", "updatedAt" from "structureOnboarding" where "id" = $1`, [declared.json.id])
      expect(after.rows).toEqual(before.rows)
    } finally {
      await pool.query(`delete from "structureOnboarding" where "id" = $1`, [declared.json.id])
    }
  })

  it('abonnement de B : ni lu, ni modifié, ni ouvert dans le portail', async () => {
    const ref = { customerType: 'organization', referenceId: orgs.b }
    const portals = fake.callsTo('billingPortal.sessions.create').length
    const updates = fake.callsTo('subscriptions.update').length
    expectRefused('subscription/list', await probe(alice, 'GET', `/subscription/list?customerType=organization&referenceId=${orgs.b}`), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('billing/overview', await probe(alice, 'GET', `/billing/overview?organizationId=${orgs.b}`), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('subscription/upgrade', await probe(alice, 'POST', '/subscription/upgrade', { ...ref, plan: 'standard', successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true }), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('subscription/cancel', await probe(alice, 'POST', '/subscription/cancel', { ...ref, returnUrl: RETURN, disableRedirect: true }), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('subscription/restore', await probe(alice, 'POST', '/subscription/restore', ref), 'ORGANIZATION_NOT_ACTIVE')
    expectRefused('subscription/billing-portal', await probe(alice, 'POST', '/subscription/billing-portal', { ...ref, returnUrl: RETURN, disableRedirect: true }), 'ORGANIZATION_NOT_ACTIVE')
    // B dans l'URL, `referenceId` vide dans le corps (le plugin lit `body || query`) : refusé (issue #100).
    for (const path of ['/subscription/upgrade', '/subscription/cancel', '/subscription/restore', '/subscription/billing-portal']) {
      const res = await probe(alice, 'POST', `${path}?referenceId=${orgs.b}`, { customerType: 'organization', referenceId: '', plan: 'standard', successUrl: RETURN, cancelUrl: RETURN, returnUrl: RETURN, disableRedirect: true })
      expectRefused(`${path} (referenceId vide, B dans l'URL)`, res, 'BILLING_REFERENCE_AMBIGUOUS')
      expectRefused(`${path} (B dans l'URL seule)`, await probe(alice, 'POST', `${path}?customerType=organization&referenceId=${orgs.b}`, { returnUrl: RETURN, disableRedirect: true }), 'ORGANIZATION_NOT_ACTIVE')
    }
    // L'abonnement de B désigné depuis l'organisation A : introuvable pour A.
    const hijack = await probe(alice, 'POST', '/subscription/upgrade', { customerType: 'organization', referenceId: orgs.a, subscriptionId: `sub_stripe_c3_${RUN}`, plan: 'standard', successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true })
    expectRefused('subscription/upgrade (abonnement de B depuis A)', hijack)
    // Retour de Stripe Checkout visant l'abonnement de B : une redirection, sans effet sur B.
    const success = await probe(alice, 'GET', `/subscription/success?callbackURL=${encodeURIComponent(RETURN)}&subscriptionId=${b.subscriptionId}`)
    expect(success.status, JSON.stringify(success.json)).not.toBe(200)
    expect(success.status, JSON.stringify(success.json)).toBeLessThan(500)
    // Liste de A : aucun abonnement (celui de B n'y figure pas).
    const own = await probe(alice, 'GET', `/subscription/list?customerType=organization&referenceId=${orgs.a}`)
    expect([own.status, own.json]).toEqual([200, []])
    expect(fake.callsTo('billingPortal.sessions.create')).toHaveLength(portals)
    expect(fake.callsTo('subscriptions.update')).toHaveLength(updates)
  })

  it('routes Nitro : membres de la seule organisation active, invitation de B introuvable une fois close', async () => {
    // L'organisation vient de la session : un paramètre `organizationId` est ignoré.
    for (const url of ['/api/console/members', `/api/console/members?organizationId=${orgs.b}`, `/api/console/members?organizationSlug=${b.slug}`]) {
      const res = await probeRoute(alice, 'console/members.get.ts', url)
      expect(res.status, url).toBe(200)
      expect((res.json as { userId: string }[]).map((m) => m.userId), url).toEqual([users['owner-a']])
    }
    // Sans session : refus.
    const anonymous = new Client(auth)
    expect((await probeRoute(anonymous, 'console/members.get.ts', '/api/console/members')).status).toBe(401)

    // Actions d'administration (issue #315) : A, propriétaire de son organisation, vise un membre de B par
    // son identifiant ; la cible se résout dans l'organisation ACTIVE, donc introuvable, quelle que soit
    // l'action. L'état de B est revérifié en fin de suite (`stateOfB`), ses drapeaux de compte ici.
    const actionsRoute = 'console/members/[memberId]/actions.post.ts'
    for (const action of MEMBER_ACTIONS) {
      for (const memberId of [b.memberId, users['tech-b'] as string]) {
        expectRefused(`${action} ${memberId}`, await probeRoute(alice, actionsRoute, `/api/console/members/${memberId}/actions`, 'POST', { action, organizationId: orgs.b }))
      }
    }
    expect((await probeRoute(anonymous, actionsRoute, `/api/console/members/${b.memberId}/actions`, 'POST', { action: 'disable' })).status).toBe(401)
    const flagsOfB = await pool.query(
      `select u."twoFactorRequired", u."passwordChangeRequired", m."disabledAt" from "member" m join "user" u on u."id" = m."userId" where m."organizationId" = $1`,
      [orgs.b],
    )
    expect(flagsOfB.rows.every((r: { twoFactorRequired: unknown; passwordChangeRequired: unknown; disabledAt: unknown }) => r.twoFactorRequired !== true && r.passwordChangeRequired !== true && r.disabledAt === null)).toBe(true)

    // Inscription libre (ADR 0035) : la route ne crée que l'organisation de la personne, jamais en désigner une.
    const intrusion = { organizationId: orgs.b, id: orgs.b, organizationName: 'Intrusion', country: 'FR', consents: { terms: true, privacy: true } }
    expect((await probeRoute(alice, 'console/signup/index.get.ts', `/api/console/signup?organizationId=${orgs.b}`)).status).toBe(404)
    expect((await probeRoute(alice, 'console/signup/index.post.ts', '/api/console/signup', 'POST', intrusion)).status).toBe(403)
    expect((await probeRoute(anonymous, 'console/signup/index.get.ts', '/api/console/signup')).status).toBe(401)
    expect((await probeRoute(anonymous, 'console/signup/index.post.ts', '/api/console/signup', 'POST', intrusion)).status).toBe(401)

    // Lien à capacité (destinataire non connecté) : une invitation de B annulée, inconnue ou mal formée
    // est introuvable, sans distinguer ces cas. Une invitation EN ATTENTE n'est lisible qu'avec la clé du
    // lien du courriel (`k`, invitation-key.ts) : l'identifiant seul, connu de celui qui invite, ne
    // suffit pas (issue #8). Voir ROUTES.
    for (const id of [b.canceledInvitationId, `inconnue${RUN}${RUN}`, '..%2F..%2Fx', 'x']) {
      for (const k of ['', invitationKey(SECRET, id)]) {
        const res = await probeRoute(alice, 'console/invitations/[id].get.ts', `/api/console/invitations/${id}?k=${encodeURIComponent(k)}`)
        expect([res.status, res.json?.data?.code], id).toEqual([404, 'INVITATION_NOT_FOUND'])
      }
    }
    for (const k of ['', 'faux', invitationKey(SECRET, b.canceledInvitationId), invitationKey(`${SECRET}x`, b.invitationId)]) {
      const res = await probeRoute(alice, 'console/invitations/[id].get.ts', `/api/console/invitations/${b.invitationId}?k=${encodeURIComponent(k)}`)
      expect([res.status, res.json?.data?.code], k).toEqual([404, 'INVITATION_NOT_FOUND'])
    }
  })

  it("état de l'instance : refusé au propriétaire de A, agrégats sans donnée de B pour l'administrateur", async () => {
    // Propriétaire d'une organisation : 403 (rôle d'organisation, pas rôle global) ; sans session : 401.
    expect((await probeRoute(alice, 'console/instance.get.ts', '/api/console/instance')).status).toBe(403)
    expect((await probeRoute(new Client(auth), 'console/instance.get.ts', '/api/console/instance')).status).toBe(401)
    // Administrateur de l'instance (rôle global `admin`) : comptes agrégés, aucun nom, courriel ni slug.
    await pool.query(`update "user" set "role" = 'admin' where "id" = $1`, [users['owner-a']])
    try {
      const admin = await signedIn('owner-a')
      const res = await probeRoute(admin, 'console/instance.get.ts', '/api/console/instance')
      expect(res.status, JSON.stringify(res.json)).toBe(200)
      expect(res.json.accounts.organizations).toBeGreaterThanOrEqual(2)
      expect(res.json.accounts.users).toBeGreaterThanOrEqual(3)
      expect(res.json.accounts.instanceAdmins).toBeGreaterThanOrEqual(1)
      expect(res.json.tls.error).toBe('not_https')
      const text = JSON.stringify(res.json)
      for (const marker of [email('owner-a'), orgs.a as string, orgs.b as string, users['owner-b'] as string]) {
        expect(text.includes(marker), `« ${marker} » dans l'état de l'instance`).toBe(false)
      }
    } finally {
      await pool.query(`update "user" set "role" = 'user' where "id" = $1`, [users['owner-a']])
    }
  })

  it('MCP : connexion de B ni listée ni révoquée, écran de consentement sans B, gestion des clients fermée', async () => {
    // Connexions : celles de la PERSONNE de la session seulement (aucune pour A).
    for (const url of ['/api/console/mcp-clients', `/api/console/mcp-clients?userId=${users['owner-b']}`, `/api/console/mcp-clients?organizationId=${orgs.b}`]) {
      const res = await probeRoute(alice, 'console/mcp-clients/index.get.ts', url)
      expect([res.status, res.json], url).toEqual([200, []])
    }
    // Révoquer la connexion de B par l'identifiant de son client : rien de A à révoquer, 404.
    for (const id of [b.mcpClientId, '..%2F..%2Fx', 'x'.repeat(200)]) {
      const res = await probeRoute(alice, 'console/mcp-clients/[clientId].delete.ts', `/api/console/mcp-clients/${id}`, 'DELETE')
      expect([res.status, res.json?.data?.code], id).toEqual([404, 'CONNECTION_NOT_FOUND'])
    }
    // Écran de consentement : une demande non signée (ou fabriquée pour le client de B) est introuvable.
    const forged = new URLSearchParams({ client_id: b.mcpClientId, redirect_uri: 'http://127.0.0.1:53682/callback', sig: 'faux', exp: '9999999999' }).toString()
    for (const q of [forged, '', 'client_id=x']) {
      const res = await probeRoute(alice, 'console/mcp-consent.get.ts', `/api/console/mcp-consent?${new URLSearchParams({ oauth_query: q })}`)
      expect([res.status, res.json?.data?.code], q).toEqual([404, 'REQUEST_NOT_FOUND'])
    }
    // Routes de gestion du fournisseur (clients, consentements, ressources) : 404 pour tout appelant.
    const closed = Object.values(auth.api as Record<string, { path?: unknown; options?: { method?: unknown } }>).filter(
      (e) => typeof e?.path === 'string' && !isOpenOAuthPath(e.path),
    )
    expect(closed.length).toBeGreaterThan(10)
    for (const endpoint of closed) {
      const path = (endpoint.path as string).replace(/:identifier/g, encodeURIComponent(`${BASE_URL}/mcp`)).replace(/:client_id/g, b.mcpClientId)
      const declared = endpoint.options?.method
      const method = (Array.isArray(declared) ? declared[0] : declared) === 'GET' ? 'GET' : 'POST'
      const res = await probe(alice, method, method === 'GET' ? `${path}?client_id=${b.mcpClientId}` : path, { client_id: b.mcpClientId, update: { redirect_uris: ['https://evil.example/cb'] } })
      // Le méta-test compare les chemins DÉCLARÉS (`:identifier`), pas le chemin concret appelé.
      if (path !== endpoint.path) probedEndpoints.delete(path)
      probedEndpoints.add(endpoint.path as string)
      // 415 : point qui n'accepte qu'un corps de formulaire (`/oauth2/end-session/confirm`), refusé avant
      // même la garde ; tout autre point fermé répond 404 (garde `isOpenOAuthPath`).
      expect([404, 415], `${method} ${endpoint.path} : ${res.status}`).toContain(res.status)
    }
  })

  it("parc restant (suppression d'organisation, issue #90) : celui de B ne compte ni ne se lit pour A", async () => {
    // Le lecteur sert à refuser la suppression d'une organisation qui a encore un parc : chacune de ses
    // requêtes filtre sur l'organisation visée. Parc de B dans un schéma propre à la suite.
    const fleet = checkSchemaName(`c3_parc_${RUN}`)
    await pool.query(`
      create schema ${fleet};
      create table ${fleet}.machines (organization_id text not null, deleted_at timestamptz);
      create table ${fleet}.deployments (organization_id text not null, status text not null);
      create table ${fleet}.agent_update_campaigns (organization_id text not null, status text not null);
      create table ${fleet}.enrollment_tokens (organization_id text not null, expires_at timestamptz not null, max_uses int not null, use_count int not null default 0, revoked_at timestamptz);
      create table ${fleet}.agent_download_links (organization_id text not null, expires_at timestamptz not null);
      create table ${fleet}.agent_download_pages (organization_id text not null, enabled boolean not null);`)
    try {
      const B = orgs.b as string
      await pool.query(`insert into ${fleet}.machines (organization_id) values ($1)`, [B])
      await pool.query(`insert into ${fleet}.deployments (organization_id, status) values ($1, 'running')`, [B])
      await pool.query(`insert into ${fleet}.agent_update_campaigns (organization_id, status) values ($1, 'running')`, [B])
      await pool.query(`insert into ${fleet}.enrollment_tokens (organization_id, expires_at, max_uses) values ($1, now() + interval '1 day', 3)`, [B])
      await pool.query(`insert into ${fleet}.agent_download_links (organization_id, expires_at) values ($1, now() + interval '1 day')`, [B])
      await pool.query(`insert into ${fleet}.agent_download_pages (organization_id, enabled) values ($1, true)`, [B])
      const reader = createOrgRemnantsReader(pool, fleet)
      expect(await reader.remnants(orgs.a as string)).toEqual([])
      expect(await reader.remnants(B)).toHaveLength(6)
    } finally {
      await pool.query(`drop schema if exists ${fleet} cascade`)
    }
  })

  it("B est intact après toutes les tentatives de A", async () => {
    expect(await stateOfB()).toEqual(before)
  })
})

/**
 * Endpoints Better Auth sans ressource d'une organisation désignable par l'appelant, avec la raison.
 * Tout autre endpoint de l'instance doit être éprouvé ci-dessus.
 */
const ENDPOINTS_WITHOUT_ORG_RESOURCE: Record<string, string> = {
  // Compte de l'utilisateur connecté (session, mot de passe, adresse, comptes liés) : aucune organisation.
  '/sign-in/social': 'compte', '/callback/:id': 'compte', '/get-session': 'compte', '/sign-out': 'compte',
  '/sign-up/email': 'compte (invitation exigée, auth.spec.ts)', '/sign-in/email': 'compte', '/reset-password': 'compte',
  '/verify-password': 'compte', '/verify-email': 'compte', '/send-verification-email': 'compte', '/change-email': 'compte',
  '/change-password': 'compte', '/update-session': 'compte', '/update-user': 'compte', '/delete-user': 'compte',
  '/request-password-reset': 'compte', '/reset-password/:token': 'compte', '/list-sessions': 'compte',
  '/revoke-session': 'compte', '/revoke-sessions': 'compte', '/revoke-other-sessions': 'compte', '/link-social': 'compte',
  '/list-accounts': 'compte', '/delete-user/callback': 'compte', '/unlink-account': 'compte', '/refresh-token': 'compte',
  '/get-access-token': 'compte', '/account-info': 'compte',
  // Double authentification de l'utilisateur connecté.
  '/two-factor/get-totp-uri': 'compte', '/two-factor/verify-totp': 'compte', '/two-factor/send-otp': 'compte',
  '/two-factor/verify-otp': 'compte', '/two-factor/verify-backup-code': 'compte', '/two-factor/generate-backup-codes': 'compte',
  '/two-factor/enable': 'compte', '/two-factor/disable': 'compte',
  // Administration de l'INSTANCE (plugin admin) : réservée au rôle global `admin`, au-dessus des organisations.
  '/admin/set-role': 'instance', '/admin/get-user': 'instance', '/admin/create-user': 'instance', '/admin/update-user': 'instance',
  '/admin/list-users': 'instance', '/admin/list-user-sessions': 'instance', '/admin/unban-user': 'instance', '/admin/ban-user': 'instance',
  '/admin/impersonate-user': 'instance', '/admin/stop-impersonating': 'instance', '/admin/revoke-user-session': 'instance',
  '/admin/revoke-user-sessions': 'instance', '/admin/remove-user': 'instance', '/admin/set-user-password': 'instance',
  '/admin/has-permission': 'instance',
  // Création d'une organisation : un acte d'administration de l'instance (auth-hardening.spec.ts), aucune B visée.
  '/organization/create': 'instance',
  // Ne dit que si un identifiant court est déjà pris (création d'organisation) ; aucune donnée renvoyée.
  '/organization/check-slug': 'aucune donnée',
  // Jeton de la couture : porte l'organisation ACTIVE (auth.spec.ts, ADR 0002) ; JWKS public.
  '/token': 'organisation active seulement', '/jwks': 'clés publiques',
  // Webhook Stripe : signé par Stripe, sans session (billing.spec.ts).
  '/stripe/webhook': 'signature Stripe',
  '/ok': 'sonde', '/error': "page d'erreur",
  // Serveur d'autorisation du MCP : points du PROTOCOLE OAuth, propres à une personne (consentement,
  // jetons) ou publics (découverte, inscription dynamique bornée) ; les organisations d'un jeton sont
  // celles dont la personne est membre ET dont l'accès des agents IA est activé (mcp-oauth.spec.ts).
  // Les routes de gestion (clients, consentements, ressources) sont éprouvées fermées ci-dessus.
  '/.well-known/oauth-authorization-server': 'découverte publique', '/.well-known/openid-configuration': 'découverte publique',
  '/oauth2/authorize': 'compte (consentement)', '/oauth2/consent': 'compte (consentement)', '/oauth2/continue': 'compte (consentement)',
  '/oauth2/token': 'jeton du client', '/oauth2/register': 'inscription dynamique bornée', '/oauth2/revoke': 'jeton du client',
  '/oauth2/introspect': 'jeton du client', '/oauth2/userinfo': 'compte',
  '/oauth2/public-client': 'client public (nom, logo)', '/oauth2/public-client-prelogin': 'client public (nom, logo)',
}

/** Fichiers de `server/api/**` : éprouvés ci-dessus, ou sans ressource d'organisation (raison). */
const ROUTES: Record<string, { probed: true } | { withoutOrgResource: string }> = {
  'auth/[...all].ts': { probed: true },
  'console/members.get.ts': { probed: true },
  // Actions d'administration sur un membre (issue #315) : cible résolue dans l'organisation active.
  'console/members/[memberId]/actions.post.ts': { probed: true },
  // Lien à capacité : lisible sans session par le destinataire d'une invitation EN ATTENTE ; les cas
  // close, inconnue et mal formée sont éprouvés ci-dessus.
  'console/invitations/[id].get.ts': { probed: true },
  // Serveur d'autorisation du MCP : connexions et écran de consentement de la PERSONNE de la session.
  'console/mcp-clients/index.get.ts': { probed: true },
  'console/mcp-clients/[clientId].delete.ts': { probed: true },
  'console/mcp-consent.get.ts': { probed: true },
  // État de l'instance (écran « Serveur ») : administrateur de l'instance seulement, agrégats sans nom.
  'console/instance.get.ts': { probed: true },
  // Onboarding d'une structure (issue #253) : onboardings de la PERSONNE de la session ; callback public
  // authentifié par secret d'en-tête (refus éprouvés ci-dessus).
  'console/onboarding/index.get.ts': { probed: true },
  'console/onboarding/index.post.ts': { probed: true },
  'console/onboarding/lookup.post.ts': { probed: true },
  'console/onboarding/[id].get.ts': { probed: true },
  'console/onboarding/[id]/usage.post.ts': { probed: true },
  'console/onboarding/[id]/contract.post.ts': { probed: true },
  'console/onboarding/[id]/cancel.post.ts': { probed: true },
  'console/onboarding/[id]/documents/[kind].get.ts': { probed: true },
  // Revue des déclarations hors de France (issue #263) : administrateur de l'instance seulement.
  'console/onboarding-reviews/index.get.ts': { probed: true },
  'console/onboarding-reviews/[id].post.ts': { probed: true },
  'public/esign/openapi.post.ts': { probed: true },
  // Formulaires du site public (#205) : écrit un contact Brevo, ne lit ni n'écrit aucune donnée d'organisation.
  'public/lead.ts': { withoutOrgResource: 'point public sans session : relaie un contact à Brevo, aucune ressource d’organisation (apps/console/server/lib/lead.ts)' },
  // Inscription libre (ADR 0035), 404 par défaut : signup.spec.ts.
  'public/signup/index.get.ts': { withoutOrgResource: 'point public sans session : adresses des documents à accepter, lues dans la configuration (apps/console/server/lib/signup/handlers.ts)' },
  'public/signup/challenge.get.ts': { withoutOrgResource: 'point public sans session : émet un défi de preuve de travail signé, ne lit aucune donnée (apps/console/server/lib/signup/handlers.ts)' },
  'public/signup/index.post.ts': { withoutOrgResource: 'point public sans session : envoie un lien à une adresse ; même réponse pour toute adresse, aucune organisation lue ni nommée (apps/console/server/lib/signup/service.ts)' },
  'public/signup/complete.post.ts': { withoutOrgResource: 'point public sans session : crée le compte de l’adresse qui a reçu le lien, sans organisation (apps/console/server/lib/signup/service.ts)' },
  // Organisation de la PERSONNE de la session : identifiant dérivé de son compte, aucun paramètre n'en désigne une autre.
  'console/signup/index.get.ts': { probed: true },
  'console/signup/index.post.ts': { probed: true },
  'public/altcha-challenge.ts': { withoutOrgResource: 'point public sans session : émet un défi de preuve de travail signé, ne lit aucune donnée (apps/console/server/lib/altcha.ts)' },
}

function routeFiles(dir: string): string[] {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((e) => e.isFile() && /\.(?:ts|js|mjs)$/.test(e.name))
    .map((e) => relative(API_DIR, `${e.parentPath}/${e.name}`).split('\\').join('/'))
    .sort()
}

describe('méta-tests C3 console', () => {
  it("chaque endpoint de Better Auth est éprouvé, ou déclaré sans ressource d'organisation", () => {
    const exposed = Object.values(auth.api as Record<string, { path?: unknown }>)
      .map((endpoint) => endpoint?.path)
      .filter((path): path is string => typeof path === 'string')
    expect(exposed.length).toBeGreaterThan(50)
    const unclassified = exposed.filter((p) => !probedEndpoints.has(p) && !(p in ENDPOINTS_WITHOUT_ORG_RESOURCE))
    const both = exposed.filter((p) => probedEndpoints.has(p) && p in ENDPOINTS_WITHOUT_ORG_RESOURCE)
    const stale = Object.keys(ENDPOINTS_WITHOUT_ORG_RESOURCE).filter((p) => !exposed.includes(p))
    const unknown = [...probedEndpoints].filter((p) => !exposed.includes(p))
    expect({ unclassified, both, stale, unknown }).toEqual({ unclassified: [], both: [], stale: [], unknown: [] })
  })

  it("chaque route de server/api/** est éprouvée, ou déclarée sans ressource d'organisation", () => {
    const files = routeFiles(API_DIR)
    expect(files.length).toBeGreaterThan(0)
    const undeclared = files.filter((f) => !(f in ROUTES))
    const missingFiles = Object.keys(ROUTES).filter((f) => !files.includes(f))
    const notProbed = Object.entries(ROUTES)
      .filter(([f, decl]) => 'probed' in decl && !probedRoutes.has(f))
      .map(([f]) => f)
    expect({ undeclared, missingFiles, notProbed }).toEqual({ undeclared: [], missingFiles: [], notProbed: [] })
  })
})
