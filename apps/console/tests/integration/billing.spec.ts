// Facturation SaaS par organisation (lot 12, CDC §11.3) : plugin `@better-auth/stripe` réel sur
// PostgreSQL, client Stripe SIMULÉ (tests/integration/fake-stripe.ts) — aucun appel réseau, aucune clé.
// Les webhooks sont signés avec un secret généré ici et vérifiés par le vrai code du SDK Stripe.
//
// Couvre : abonnement créé pour une organisation ; un seul abonnement actif ou en essai par
// organisation (second refusé, changement d'offre = modification de l'existant, garde en base) ;
// sièges synchronisés avec les membres ; C3 (un membre d'une autre organisation ne voit ni ne modifie
// rien) ; réservé au propriétaire ; organisation interne jamais facturée ; webhook à signature invalide
// refusé, rejoué sans double effet ; gestionnaire du plugin en échec (API Stripe, base) : 400 et
// événement non marqué, puis traité à la relivraison ; offre inconnue tracée ; audit ; sans
// configuration Stripe, aucune route. Recette Stripe (mode test) : offre au siège facturée au nombre de
// membres (souscription et changement d'offre, jamais au choix du client) ; échecs (Stripe, portail
// client) audités comme des échecs, refus de configuration du portail reconnu.
import { randomBytes } from 'node:crypto'

import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { authorizeBillingReference, claimStripeEvent, markStripeEventProcessed, STRIPE_FAILURE_MESSAGE, SUBSCRIPTION_RECORD_FAILED } from '../../server/lib/billing'
import type { BillingPlan } from '../../server/lib/config'
import { createMemoryMailer } from '../../server/lib/mailer'
import { createPool } from '../../server/lib/db'
import { migrate } from '../../server/scripts/migrate'
import { createFakeStripe, signStripePayload, stripeEvent } from './fake-stripe'
import { BASE_URL, Client } from './helpers'

const RUN = randomBytes(4).toString('hex')
const STARTED_AT = new Date()
const PASSWORD = `Factu-${randomBytes(9).toString('base64url')}!7`
const WEBHOOK_SECRET = randomBytes(24).toString('hex')
const PLANS: BillingPlan[] = [
  { name: 'standard', label: 'Standard', priceId: 'test_price_standard', seatPriceId: 'test_price_seat_standard' },
  { name: 'premium', label: 'Premium', priceId: 'test_price_premium', seatPriceId: 'test_price_seat_premium' },
  { name: 'forfait', label: 'Forfait', priceId: 'test_price_flat' },
  { name: 'forfait-plus', label: 'Forfait plus', priceId: 'test_price_flat_plus' },
  // Offre uniquement au siège : le même prix dans `priceId` et `seatPriceId` (docs/exploitation/facturation.md).
  { name: 'siege', label: 'Au siège', priceId: 'test_price_seat_only', seatPriceId: 'test_price_seat_only' },
]
const RETURN = '/settings/billing'

let pool: pg.Pool
let auth: Auth
let plainAuth: Auth
const fake = createFakeStripe()
const audit = createMemoryAuditSink()
const users: Record<string, string> = {}
const orgs: Record<string, string> = {}

async function ensureUser(target: Auth, email: string, name: string): Promise<string> {
  const ctx = await target.$context
  const created = await ctx.internalAdapter.createUser({ email, name, emailVerified: true, role: 'user' }, { method: 'admin' })
  await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
  return created.id
}

async function signedIn(key: string): Promise<Client> {
  const client = new Client(auth)
  await client.signIn(`${key}-${RUN}@facturation.example`, PASSWORD)
  return client
}

async function rows(organizationId: string) {
  const res = await pool.query<{ id: string; plan: string; status: string; seats: number | null; stripeSubscriptionId: string | null; cancelAtPeriodEnd: boolean | null }>(
    `select "id", "plan", "status", "seats", "stripeSubscriptionId", "cancelAtPeriodEnd" from "subscription" where "referenceId" = $1`,
    [organizationId],
  )
  return res.rows
}

async function activeRows(organizationId: string) {
  return (await rows(organizationId)).filter((r) => r.status === 'active' || r.status === 'trialing')
}

async function postWebhook(target: Auth, event: unknown, secret = WEBHOOK_SECRET, raw?: string) {
  const payload = raw ?? JSON.stringify(event)
  const headers = new Headers({ 'content-type': 'application/json', 'stripe-signature': signStripePayload(payload, secret) })
  const res = await target.handler(new Request(`${BASE_URL}/api/auth/stripe/webhook`, { method: 'POST', headers, body: payload }))
  return { status: res.status, json: (await res.json().catch(() => null)) as unknown }
}

function auditFor(eventId: string) {
  return audit.entries.filter((e) => e.details.stripeEvent === eventId)
}

async function processed(eventId: string): Promise<boolean> {
  const res = await pool.query<{ processed: boolean }>(`select "processedAt" is not null as "processed" from "billingEvent" where "id" = $1`, [eventId])
  return res.rows[0]?.processed ?? false
}

/** Réservation échue : la relivraison suivante de Stripe reprend l'événement. */
async function expireLease(eventId: string): Promise<void> {
  await pool.query(`update "billingEvent" set "receivedAt" = now() - interval '10 minutes' where "id" = $1`, [eventId])
}

async function waitFor(check: () => Promise<boolean>, timeoutMs = 3000): Promise<void> {
  const start = Date.now()
  while (!(await check())) {
    if (Date.now() - start > timeoutMs) throw new Error('condition non atteinte')
    await new Promise((r) => setTimeout(r, 25))
  }
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
  auth = createAuth({ config, pool, mailer: createMemoryMailer(), audit, billing: { stripeClient: fake.client, webhookSecret: WEBHOOK_SECRET, plans: PLANS } })
  plainAuth = createAuth({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })

  for (const key of ['owner-a', 'admin-a', 'owner-b', 'owner-i', 'new-a', 'owner-c', 'tech-c', 'viewer-c']) users[key] = await ensureUser(auth, `${key}-${RUN}@facturation.example`, key)
  const create = async (slug: string, owner: string, metadata: Record<string, unknown>) => {
    const org = await auth.api.createOrganization({ body: { name: slug, slug, userId: users[owner], metadata } })
    if (!org) throw new Error(`organisation ${slug} non créée`)
    return org.id
  }
  orgs.a = await create(`client-a-${RUN}`, 'owner-a', { rmm: { kind: 'client' } })
  orgs.b = await create(`client-b-${RUN}`, 'owner-b', { rmm: { kind: 'client' } })
  orgs.i = await create(`interne-f-${RUN}`, 'owner-i', { rmm: { kind: 'internal', billing: 'free' } })
  await auth.api.addMember({ body: { userId: users['admin-a'] as string, role: 'admin', organizationId: orgs.a as string } })
  orgs.c = await create(`client-c-${RUN}`, 'owner-c', { rmm: { kind: 'client' } })
  await auth.api.addMember({ body: { userId: users['tech-c'] as string, role: 'technician', organizationId: orgs.c as string } })
  await auth.api.addMember({ body: { userId: users['viewer-c'] as string, role: 'viewer', organizationId: orgs.c as string } })
})

afterAll(async () => {
  // Base partagée avec les autres suites (comptes de lignes, clé JWKS chiffrée avec LEUR secret, une seule
  // organisation interne par instance) : ce test retire tout ce qu'il a créé.
  if (pool) {
    const orgIds = Object.values(orgs)
    const userIds = Object.values(users)
    await pool.query(`delete from "subscription" where "referenceId" = any($1)`, [orgIds])
    await pool.query(`delete from "invitation" where "organizationId" = any($1)`, [orgIds])
    await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [orgIds, userIds])
    await pool.query(`delete from "organization" where "id" = any($1)`, [orgIds])
    await pool.query(`delete from "session" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "account" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
    await pool.query(`delete from "jwks" where "createdAt" >= $1`, [STARTED_AT])
    await pool.end()
  }
})

describe('abonnement par organisation', () => {
  it('le schéma garantit un seul abonnement actif ou en essai par organisation', async () => {
    const res = await pool.query(`select indexdef from pg_indexes where indexname = 'subscription_one_active_per_reference'`)
    expect(res.rows[0]?.indexdef).toMatch(/UNIQUE INDEX .* \("referenceId"\) WHERE/)
  })

  it("refuse tout abonnement qui ne vise pas une organisation (pas d'abonnement « utilisateur »)", async () => {
    const owner = await signedIn('owner-a')
    const upgrade = await owner.post('/subscription/upgrade', { plan: 'standard', successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true })
    expect(upgrade.status).toBe(400)
    expect(upgrade.json.code).toBe('BILLING_REQUIRES_ORGANIZATION')
    expect((await owner.get('/subscription/list')).json.code).toBe('BILLING_REQUIRES_ORGANIZATION')
    expect(fake.callsTo('customers.create')).toHaveLength(0)
  })

  it('le propriétaire souscrit pour SON organisation : client Stripe de l’organisation, sièges = membres', async () => {
    const owner = await signedIn('owner-a')
    const res = await owner.post('/subscription/upgrade', { plan: 'standard', customerType: 'organization', referenceId: orgs.a, successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true })
    expect(res.status).toBe(200)
    expect(res.json.url).toMatch(/^https:\/\/checkout\.stripe\.invalid\//)

    const [customer] = fake.callsTo('customers.create')
    expect((customer?.args[0] as { metadata: Record<string, string> }).metadata).toMatchObject({ organizationId: orgs.a, customerType: 'organization' })
    const [checkout] = fake.callsTo('checkout.sessions.create')
    const params = checkout?.args[0] as { client_reference_id: string; line_items: { price: string; quantity: number }[]; metadata: Record<string, string> }
    expect(params.client_reference_id).toBe(orgs.a)
    expect(params.line_items).toEqual([
      { price: 'test_price_standard', quantity: 1 },
      { price: 'test_price_seat_standard', quantity: 2 },
    ])

    // Paiement accepté : Stripe crée l'abonnement et envoie ses événements.
    const customerId = [...fake.customers.values()][0]?.id as string
    expect(customerId).toBeTruthy()
    const sub = fake.createSubscription(customerId, [
      { price: 'test_price_standard', quantity: 1 },
      { price: 'test_price_seat_standard', quantity: 2 },
    ], params.metadata)
    const completed = stripeEvent('checkout.session.completed', { id: res.json.id, object: 'checkout.session', mode: 'subscription', subscription: sub.id, client_reference_id: orgs.a, metadata: params.metadata })
    expect((await postWebhook(auth, completed)).status).toBe(200)
    expect((await postWebhook(auth, stripeEvent('customer.subscription.created', sub))).status).toBe(200)

    const subs = await rows(orgs.a as string)
    expect(subs).toHaveLength(1)
    expect(subs[0]).toMatchObject({ plan: 'standard', status: 'active', seats: 2, stripeSubscriptionId: sub.id })
    expect(auditFor(completed.id).map((e) => [e.action, e.organizationId, e.actor.kind])).toEqual([['billing.subscription.complete', orgs.a, 'system']])
    expect(audit.entries.some((e) => e.action === 'billing.subscription.upgrade' && e.result === 'success' && e.organizationId === orgs.a)).toBe(true)

    const list = await owner.get(`/subscription/list?customerType=organization&referenceId=${orgs.a}`)
    expect(list.status).toBe(200)
    expect(list.json).toHaveLength(1)
  })

  it('un second abonnement est refusé ; le changement d’offre MODIFIE l’abonnement existant', async () => {
    const owner = await signedIn('owner-a')
    const before = fake.callsTo('checkout.sessions.create').length
    const [existing] = await rows(orgs.a as string)

    const again = await owner.post('/subscription/upgrade', { plan: 'standard', customerType: 'organization', referenceId: orgs.a, successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true })
    expect(again.status).toBe(400)
    expect(again.json.code).toBe('ALREADY_SUBSCRIBED_PLAN')

    const change = await owner.post('/subscription/upgrade', { plan: 'premium', customerType: 'organization', referenceId: orgs.a, successUrl: RETURN, cancelUrl: RETURN, returnUrl: RETURN, disableRedirect: true })
    expect(change.status).toBe(200)
    expect(fake.callsTo('checkout.sessions.create')).toHaveLength(before)
    const update = fake.callsTo('subscriptions.update').at(-1)
    expect(update?.args[0]).toBe(existing?.stripeSubscriptionId)
    const stripeSub = fake.subscriptions.get(existing?.stripeSubscriptionId as string)
    expect(stripeSub?.items.data.map((i: { price: { id: string }; quantity: number }) => [i.price.id, i.quantity])).toEqual([
      ['test_price_premium', 1],
      ['test_price_seat_premium', 2],
    ])

    const updated = stripeEvent('customer.subscription.updated', stripeSub as Record<string, unknown>)
    expect((await postWebhook(auth, updated)).status).toBe(200)
    const subs = await rows(orgs.a as string)
    expect(subs).toHaveLength(1)
    expect(subs[0]).toMatchObject({ id: existing?.id, plan: 'premium', status: 'active', stripeSubscriptionId: existing?.stripeSubscriptionId })
  })

  it('un second abonnement actif créé hors console (tableau de bord Stripe) ne s’ajoute pas en base', async () => {
    const customer = [...fake.customers.values()][0]?.id as string
    const rogue = fake.createSubscription(customer, [{ price: 'test_price_standard', quantity: 1 }])
    const created = stripeEvent('customer.subscription.created', rogue)
    expect((await postWebhook(auth, created)).status).toBe(200)
    expect(await activeRows(orgs.a as string)).toHaveLength(1)
    // Refus voulu (§11.3), pas une panne : audité dans le journal de l'organisation, marqué traité.
    expect(auditFor(created.id).map((e) => [e.action, e.result, e.organizationId])).toEqual([['billing.webhook.refused', 'failure', orgs.a]])
    expect(await processed(created.id)).toBe(true)
    fake.subscriptions.delete(rogue.id)
  })

  it('les sièges suivent le nombre de membres', async () => {
    const [sub] = await rows(orgs.a as string)
    await auth.api.addMember({ body: { userId: users['new-a'] as string, role: 'viewer', organizationId: orgs.a as string } })
    await waitFor(async () => (await rows(orgs.a as string))[0]?.seats === 3)
    const seatItem = fake.subscriptions.get(sub?.stripeSubscriptionId as string)?.items.data.find((i: { price: { id: string } }) => i.price.id === 'test_price_seat_premium')
    expect(seatItem?.quantity).toBe(3)
  })
})

describe('droits et cloisonnement (C3)', () => {
  it("le propriétaire d'une AUTRE organisation ne voit ni ne modifie l'abonnement", async () => {
    const other = await signedIn('owner-b')
    const updates = fake.callsTo('subscriptions.update').length
    const portals = fake.callsTo('billingPortal.sessions.create').length
    const ref = { customerType: 'organization', referenceId: orgs.a }

    // Une organisation autre que l'active est refusée avant même le plugin (auth.ts, ORGANIZATION_NOT_ACTIVE).
    expect((await other.get(`/subscription/list?customerType=organization&referenceId=${orgs.a}`)).status).toBe(403)
    expect((await other.get(`/billing/overview?organizationId=${orgs.a}`)).status).toBe(403)
    expect((await other.post('/subscription/upgrade', { ...ref, plan: 'standard', successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true })).status).toBe(403)
    expect((await other.post('/subscription/cancel', { ...ref, returnUrl: RETURN, disableRedirect: true })).status).toBe(403)
    expect((await other.post('/subscription/restore', ref)).status).toBe(403)
    expect((await other.post('/subscription/billing-portal', { ...ref, returnUrl: RETURN, disableRedirect: true })).status).toBe(403)

    // Désigner l'abonnement de A depuis sa propre organisation ne le rend pas accessible.
    const [subA] = await rows(orgs.a as string)
    const hijack = await other.post('/subscription/upgrade', { customerType: 'organization', referenceId: orgs.b, subscriptionId: subA?.stripeSubscriptionId, plan: 'standard', successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true })
    expect(hijack.status).toBe(400)
    expect(hijack.json.code).toBe('SUBSCRIPTION_NOT_FOUND')

    expect(fake.callsTo('subscriptions.update')).toHaveLength(updates)
    expect(fake.callsTo('billingPortal.sessions.create')).toHaveLength(portals)
    expect((await rows(orgs.a as string))[0]).toMatchObject({ plan: 'premium', status: 'active', cancelAtPeriodEnd: false })
    // C5 : l'échec d'un non-membre ne va pas au journal de A, mais à celui de l'instance (A en détail).
    const refused = audit.entries.filter((e) => e.action === 'billing.subscription.upgrade' && e.result !== 'success' && e.actor.userId === users['owner-b'])
    expect(refused.some((e) => e.organizationId === null && e.details.requestedOrganizationId === orgs.a)).toBe(true)
    expect(refused.some((e) => e.organizationId === orgs.a)).toBe(false)
  })

  it('un administrateur (sans manage_billing) de la même organisation est refusé', async () => {
    const admin = await signedIn('admin-a')
    expect((await admin.get(`/subscription/list?customerType=organization&referenceId=${orgs.a}`)).status).toBe(401)
    expect((await admin.get(`/billing/overview?organizationId=${orgs.a}`)).status).toBe(403)
    expect((await admin.post('/subscription/billing-portal', { customerType: 'organization', referenceId: orgs.a, returnUrl: RETURN, disableRedirect: true })).status).toBe(401)
  })

  it('le propriétaire voit sa facturation et ouvre le portail client de SON organisation', async () => {
    const owner = await signedIn('owner-a')
    const overview = await owner.get(`/billing/overview?organizationId=${orgs.a}`)
    expect(overview.status).toBe(200)
    expect(overview.json).toMatchObject({ organizationId: orgs.a, internal: false, memberCount: 3, subscription: { plan: 'premium', label: 'Premium', status: 'active', seats: 3, perSeat: true } })
    expect(overview.json.plans.map((p: { name: string }) => p.name)).toEqual(['standard', 'premium', 'forfait', 'forfait-plus', 'siege'])

    const portal = await owner.post('/subscription/billing-portal', { customerType: 'organization', referenceId: orgs.a, returnUrl: RETURN, disableRedirect: true })
    expect(portal.status).toBe(200)
    const customerId = [...fake.customers.values()][0]?.id
    expect((fake.callsTo('billingPortal.sessions.create').at(-1)?.args[0] as { customer: string }).customer).toBe(customerId)
  })
})

describe('organisation interne', () => {
  it("n'est jamais facturée", async () => {
    const owner = await signedIn('owner-i')
    const customersBefore = fake.callsTo('customers.create').length
    const res = await owner.post('/subscription/upgrade', { plan: 'standard', customerType: 'organization', referenceId: orgs.i, successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true })
    expect(res.status).toBe(403)
    expect(res.json.code).toBe('INTERNAL_ORGANIZATION_NOT_BILLABLE')
    expect(fake.callsTo('customers.create')).toHaveLength(customersBefore)
    expect(await rows(orgs.i as string)).toHaveLength(0)
    expect(await authorizeBillingReference(pool, users['owner-i'] as string, orgs.i as string, 'upgrade-subscription')).toBe(false)

    const overview = await owner.get(`/billing/overview?organizationId=${orgs.i}`)
    expect(overview.json).toMatchObject({ internal: true, plans: [], subscription: null })

    // Un non-membre n'apprend pas que l'organisation est interne : refus ordinaire (organisation non active).
    const other = await signedIn('owner-b')
    const refused = await other.post('/subscription/upgrade', { plan: 'standard', customerType: 'organization', referenceId: orgs.i, successUrl: RETURN, cancelUrl: RETURN, disableRedirect: true })
    expect([refused.status, refused.json.code]).toEqual([403, 'ORGANIZATION_NOT_ACTIVE'])
  })

  it('le marqueur `metadata.rmm` ne change jamais par l’API, dans un sens comme dans l’autre (issue #25)', async () => {
    const markerOf = async (id: string) => (await pool.query<{ metadata: string }>(`select "metadata" from "organization" where "id" = $1`, [id])).rows[0]?.metadata
    // Un administrateur d'une organisation cliente (`organization:update`) ne la déclare pas interne.
    const admin = await signedIn('admin-a')
    const before = await markerOf(orgs.a as string)
    for (const rmm of [{ billing: 'free' }, { kind: 'internal' }, { kind: 'client', billing: 'free' }]) {
      const res = await admin.post('/organization/update', { organizationId: orgs.a, data: { metadata: { rmm } } })
      expect([res.status, res.json.code], JSON.stringify(rmm)).toEqual([403, 'ORGANIZATION_MARKER_READ_ONLY'])
    }
    // Le propriétaire non plus, ni sans le marqueur (métadonnées remplacées en entier).
    const ownerA = await signedIn('owner-a')
    expect((await ownerA.post('/organization/update', { data: { metadata: { note: 'x' } } })).json.code).toBe('ORGANIZATION_MARKER_READ_ONLY')
    expect(await markerOf(orgs.a as string)).toBe(before)
    expect((await (await signedIn('owner-a')).get(`/billing/overview?organizationId=${orgs.a}`)).json.internal).toBe(false)
    // L'organisation interne ne perd pas son marqueur.
    const ownerI = await signedIn('owner-i')
    const dropped = await ownerI.post('/organization/update', { data: { metadata: { rmm: { kind: 'client' } } } })
    expect([dropped.status, dropped.json.code]).toEqual([403, 'ORGANIZATION_MARKER_READ_ONLY'])
    expect((await ownerI.post('/organization/update', { data: { metadata: {} } })).status).toBe(403)
    // Les autres clés restent libres tant que le marqueur est recopié tel quel (ordre des clés indifférent).
    const kept = await ownerI.post('/organization/update', { data: { metadata: { rmm: { billing: 'free', kind: 'internal' }, note: 'ok' } } })
    expect(kept.status, JSON.stringify(kept.json)).toBe(200)
    expect((await ownerI.get(`/billing/overview?organizationId=${orgs.i}`)).json.internal).toBe(true)
    // Le refus est audité au nom de l'acteur.
    expect(audit.entries.some((e) => e.action === 'organization.update' && e.result === 'denied' && e.actor.userId === users['admin-a'] && e.details.error === 'ORGANIZATION_MARKER_READ_ONLY')).toBe(true)
  })
})

describe('webhook Stripe', () => {
  it('signature invalide ou absente : refusé, sans effet, audité', async () => {
    const [sub] = await rows(orgs.a as string)
    const stripeSub = structuredClone(fake.subscriptions.get(sub?.stripeSubscriptionId as string)) as Record<string, unknown>
    stripeSub.status = 'canceled'
    const forged = stripeEvent('customer.subscription.deleted', stripeSub)
    const wrong = await postWebhook(auth, forged, randomBytes(24).toString('hex'))
    expect(wrong.status).toBe(400)

    const payload = JSON.stringify(forged)
    const unsigned = await auth.handler(new Request(`${BASE_URL}/api/auth/stripe/webhook`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: payload }))
    expect(unsigned.status).toBe(400)

    const tampered = await auth.handler(
      new Request(`${BASE_URL}/api/auth/stripe/webhook`, {
        method: 'POST',
        headers: { 'content-type': 'application/json', 'stripe-signature': signStripePayload(JSON.stringify({ ...forged, id: 'evt_autre' }), WEBHOOK_SECRET) },
        body: payload,
      }),
    )
    expect(tampered.status).toBe(400)

    expect((await rows(orgs.a as string))[0]).toMatchObject({ status: 'active' })
    expect(audit.entries.filter((e) => e.action === 'billing.webhook.rejected' && e.result === 'failure').length).toBeGreaterThanOrEqual(3)
  })

  it('rejoué : aucun double effet (état non régressé, audit unique)', async () => {
    const [sub] = await rows(orgs.a as string)
    const stripeSub = fake.subscriptions.get(sub?.stripeSubscriptionId as string) as Record<string, unknown>
    const active = stripeEvent('customer.subscription.updated', stripeSub)
    expect((await postWebhook(auth, active)).status).toBe(200)

    // Résiliation programmée en fin de période (portail client).
    stripeSub.cancel_at_period_end = true
    const cancel = stripeEvent('customer.subscription.updated', stripeSub)
    expect((await postWebhook(auth, cancel)).status).toBe(200)
    expect((await rows(orgs.a as string))[0]?.cancelAtPeriodEnd).toBe(true)
    const audited = { active: auditFor(active.id).length, cancel: auditFor(cancel.id).length }
    expect(audited.cancel).toBeGreaterThan(0)

    // Stripe (ou un tiers qui l'a intercepté) relivre l'événement plus ancien, puis le plus récent.
    const replayOld = await postWebhook(auth, active)
    const replayNew = await postWebhook(auth, cancel)
    expect([replayOld.status, replayNew.status]).toEqual([200, 200])
    expect((await rows(orgs.a as string))[0]?.cancelAtPeriodEnd).toBe(true)
    expect({ active: auditFor(active.id).length, cancel: auditFor(cancel.id).length }).toEqual(audited)
    const stored = await pool.query(`select count(*)::int as n from "billingEvent" where "id" = any($1)`, [[active.id, cancel.id]])
    expect(stored.rows[0].n).toBe(2)
  })
})

describe('webhook Stripe : traité seulement après succès', () => {
  it('réservation, livraison concurrente refusée, reprise après échéance, puis neutralisation une fois traité', async () => {
    const event = { id: `evt_reserve_${RUN}`, type: 'customer.subscription.updated' }
    expect(await claimStripeEvent(pool, event)).toBe('claimed')
    // Traitement en cours (ou interrompu) : une autre livraison est refusée, Stripe la relivrera.
    expect(await claimStripeEvent(pool, event)).toBe('in-flight')
    // Le traitement n'a jamais abouti (processus tombé) : la réservation échue, la relivraison le reprend.
    await pool.query(`update "billingEvent" set "receivedAt" = now() - interval '10 minutes' where "id" = $1`, [event.id])
    expect(await claimStripeEvent(pool, event)).toBe('claimed')
    await markStripeEventProcessed(pool, event.id)
    expect(await claimStripeEvent(pool, event)).toBe('processed')
    await pool.query(`update "billingEvent" set "receivedAt" = now() - interval '10 minutes' where "id" = $1`, [event.id])
    expect(await claimStripeEvent(pool, event)).toBe('processed')
  })

  it("relivraison après un échec : l'événement est traité et audité, pas neutralisé", async () => {
    const [sub] = await rows(orgs.a as string)
    const stripeSub = fake.subscriptions.get(sub?.stripeSubscriptionId as string) as Record<string, unknown>
    const event = stripeEvent('customer.subscription.updated', stripeSub)
    // Première livraison interrompue après la réservation (ce que laisse un traitement qui a échoué).
    expect(await claimStripeEvent(pool, event)).toBe('claimed')
    const during = await postWebhook(auth, event)
    expect(during.status).toBe(400)
    expect(auditFor(event.id)).toHaveLength(0)

    await pool.query(`update "billingEvent" set "receivedAt" = now() - interval '10 minutes' where "id" = $1`, [event.id])
    const redelivered = await postWebhook(auth, event)
    expect(redelivered.status).toBe(200)
    expect(auditFor(event.id).length).toBeGreaterThan(0)
    const state = await pool.query(`select "processedAt" is not null as "processed" from "billingEvent" where "id" = $1`, [event.id])
    expect(state.rows[0]?.processed).toBe(true)

    // Une fois traité, une nouvelle relivraison est neutralisée (aucun audit de plus).
    const audited = auditFor(event.id).length
    expect((await postWebhook(auth, event)).status).toBe(200)
    expect(auditFor(event.id)).toHaveLength(audited)
  })
})

describe('webhook Stripe : un gestionnaire du plugin qui échoue', () => {
  // Les gestionnaires de @better-auth/stripe avalent leurs erreurs (journal `error`, réponse 200) :
  // l'événement ne doit alors ni être marqué traité, ni recevoir 2xx (Stripe ne relivrerait pas).
  it("API Stripe en panne pendant checkout.session.completed : 400, NON marqué, traité à la relivraison", async () => {
    const [sub] = await rows(orgs.a as string)
    const event = stripeEvent('checkout.session.completed', {
      id: `cs_panne_${RUN}`,
      object: 'checkout.session',
      mode: 'subscription',
      subscription: sub?.stripeSubscriptionId,
      client_reference_id: orgs.a,
      metadata: { referenceId: orgs.a, subscriptionId: sub?.id },
    })
    fake.failNext('subscriptions.retrieve')
    const failed = await postWebhook(auth, event)
    expect(failed.status).toBe(400)
    expect(await processed(event.id)).toBe(false)
    expect(auditFor(event.id)).toHaveLength(0)

    await expireLease(event.id)
    const redelivered = await postWebhook(auth, event)
    expect(redelivered.status).toBe(200)
    expect(await processed(event.id)).toBe(true)
    expect(auditFor(event.id).map((e) => e.action)).toEqual(['billing.subscription.complete'])
  })

  it("écriture en base refusée pendant customer.subscription.updated : 400, NON marqué, état rattrapé à la relivraison", async () => {
    const [sub] = await rows(orgs.a as string)
    const stripeSub = structuredClone(fake.subscriptions.get(sub?.stripeSubscriptionId as string)) as Record<string, unknown>
    stripeSub.status = 'past_due'
    const event = stripeEvent('customer.subscription.updated', stripeSub)
    // Vraie panne de la base, limitée aux abonnements de l'organisation A.
    const fn = `rmm_test_panne_${RUN}`
    await pool.query(`create function "${fn}"() returns trigger language plpgsql as $$ begin raise exception 'panne simulée'; end $$`)
    await pool.query(`create trigger "${fn}" before update on "subscription" for each row when (new."referenceId" = '${orgs.a}') execute function "${fn}"()`)
    const failed = await (async () => {
      try {
        return await postWebhook(auth, event)
      } finally {
        await pool.query(`drop trigger if exists "${fn}" on "subscription"`)
        await pool.query(`drop function if exists "${fn}"()`)
      }
    })()
    expect(failed.status).toBe(400)
    expect(await processed(event.id)).toBe(false)
    expect((await rows(orgs.a as string))[0]?.status).toBe('active')

    await expireLease(event.id)
    expect((await postWebhook(auth, event)).status).toBe(200)
    expect(await processed(event.id)).toBe(true)
    expect((await rows(orgs.a as string))[0]?.status).toBe('past_due')

    // Retour à l'état de Stripe pour la suite.
    const restore = stripeEvent('customer.subscription.updated', fake.subscriptions.get(sub?.stripeSubscriptionId as string) as Record<string, unknown>)
    expect((await postWebhook(auth, restore)).status).toBe(200)
    expect((await rows(orgs.a as string))[0]?.status).toBe('active')
  })

  it('offre inconnue (aucun effet, aucun callback) : tracée dans l’audit et marquée, sans relivraison sans fin', async () => {
    const customer = [...fake.customers.values()][0]?.id as string
    const unknown = fake.createSubscription(customer, [{ price: 'test_price_inconnu', quantity: 1 }])
    fake.subscriptions.delete(unknown.id)
    const event = stripeEvent('customer.subscription.created', unknown)
    expect((await postWebhook(auth, event)).status).toBe(200)
    expect(await processed(event.id)).toBe(true)
    const [entry] = auditFor(event.id)
    expect([entry?.action, entry?.organizationId, entry?.target]).toEqual(['billing.webhook.ignored', null, { type: 'stripe-event', id: event.id }])
    expect(entry?.details.reason).toMatch(/test_price_inconnu/)
    expect((await rows(orgs.a as string)).some((r) => r.stripeSubscriptionId === unknown.id)).toBe(false)
  })
})

describe('recette Stripe : sièges au nombre de membres (organisation de 3 membres)', () => {
  const ref = () => ({ customerType: 'organization', referenceId: orgs.c, successUrl: RETURN, cancelUrl: RETURN, returnUrl: RETURN, disableRedirect: true })
  const items = (subscriptionId: string) =>
    (fake.subscriptions.get(subscriptionId)?.items.data as { price: { id: string }; quantity: number }[]).map((i) => [i.price.id, i.quantity]).sort()
  const upgradeSuccesses = () => audit.entries.filter((e) => e.action === 'billing.subscription.upgrade' && e.organizationId === orgs.c && e.result === 'success').length

  it('souscription (Checkout) : quantité du prix au siège = membres ; `seats` envoyé par le client ignoré', async () => {
    const owner = await signedIn('owner-c')
    const seat = await owner.post('/subscription/upgrade', { ...ref(), plan: 'siege', seats: 1 })
    expect(seat.status).toBe(200)
    const seatCheckout = fake.callsTo('checkout.sessions.create').at(-1)?.args[0] as { line_items: unknown[]; client_reference_id: string }
    expect(seatCheckout.client_reference_id).toBe(orgs.c)
    expect(seatCheckout.line_items).toEqual([{ price: 'test_price_seat_only', quantity: 3 }])

    // Offre forfaitaire : une seule unité, quoi que demande le client.
    const flat = await owner.post('/subscription/upgrade', { ...ref(), plan: 'forfait', seats: 7 })
    expect(flat.status).toBe(200)
    const flatCheckout = fake.callsTo('checkout.sessions.create').at(-1)?.args[0] as { line_items: unknown[]; metadata: Record<string, string> }
    expect(flatCheckout.line_items).toEqual([{ price: 'test_price_flat', quantity: 1 }])

    // Paiement du forfait accepté.
    const customer = [...fake.customers.values()].find((c) => c.metadata?.organizationId === orgs.c)?.id as string
    expect(customer).toBeTruthy()
    const sub = fake.createSubscription(customer, [{ price: 'test_price_flat', quantity: 1 }], flatCheckout.metadata)
    const completed = stripeEvent('checkout.session.completed', { id: flat.json.id, object: 'checkout.session', mode: 'subscription', subscription: sub.id, client_reference_id: orgs.c, metadata: flatCheckout.metadata })
    expect((await postWebhook(auth, completed)).status).toBe(200)
    expect((await postWebhook(auth, stripeEvent('customer.subscription.created', sub))).status).toBe(200)
    expect(await activeRows(orgs.c as string)).toMatchObject([{ plan: 'forfait', seats: 1, stripeSubscriptionId: sub.id }])
  })

  it('changement forfait → au siège : abonnement modifié avec quantité = membres, sans passer par le portail', async () => {
    const owner = await signedIn('owner-c')
    const [current] = await activeRows(orgs.c as string)
    const portals = fake.callsTo('billingPortal.sessions.create').length
    const successes = upgradeSuccesses()

    const res = await owner.post('/subscription/upgrade', { ...ref(), plan: 'siege', seats: 1 })
    expect(res.status).toBe(200)
    expect(res.json).toEqual({ url: new URL(RETURN, BASE_URL).href, redirect: false })
    expect(fake.callsTo('billingPortal.sessions.create')).toHaveLength(portals)
    const update = fake.callsTo('subscriptions.update').at(-1)
    expect(update?.args[0]).toBe(current?.stripeSubscriptionId)
    expect(update?.args[1]).toMatchObject({ items: [{ price: 'test_price_seat_only', quantity: 3 }], proration_behavior: 'create_prorations' })
    expect(items(current?.stripeSubscriptionId as string)).toEqual([['test_price_seat_only', 3]])
    expect(await activeRows(orgs.c as string)).toMatchObject([{ id: current?.id, plan: 'siege', seats: 3 }])
    expect(upgradeSuccesses()).toBe(successes + 1)

    // Stripe confirme le changement : les sièges enregistrés restent ceux de l'organisation.
    const updated = stripeEvent('customer.subscription.updated', fake.subscriptions.get(current?.stripeSubscriptionId as string) as Record<string, unknown>)
    expect((await postWebhook(auth, updated)).status).toBe(200)
    expect(await activeRows(orgs.c as string)).toMatchObject([{ id: current?.id, plan: 'siege', seats: 3 }])
  })

  it('au siège → base + siège → forfait : lignes remplacées, ligne de sièges retirée en quittant le siège', async () => {
    const owner = await signedIn('owner-c')
    const [current] = await activeRows(orgs.c as string)
    const id = current?.stripeSubscriptionId as string

    expect((await owner.post('/subscription/upgrade', { ...ref(), plan: 'premium' })).status).toBe(200)
    expect(items(id)).toEqual([
      ['test_price_premium', 1],
      ['test_price_seat_premium', 3],
    ])
    expect(await activeRows(orgs.c as string)).toMatchObject([{ plan: 'premium', seats: 3 }])

    expect((await owner.post('/subscription/upgrade', { ...ref(), plan: 'forfait', seats: 9 })).status).toBe(200)
    expect(items(id)).toEqual([['test_price_flat', 1]])
    expect(await activeRows(orgs.c as string)).toMatchObject([{ plan: 'forfait', seats: 1 }])
    expect((await postWebhook(auth, stripeEvent('customer.subscription.updated', fake.subscriptions.get(id) as Record<string, unknown>))).status).toBe(200)
  })
})

describe('recette Stripe : un échec est audité comme un échec (S8)', () => {
  const ref = () => ({ customerType: 'organization', referenceId: orgs.c })
  const entriesFor = (action: string) => audit.entries.filter((e) => e.action === action && e.organizationId === orgs.c)

  it('changement d’offre refusé par Stripe (portail client mal configuré) : 400, audit « failure », message reconnu et journalisé', async () => {
    const owner = await signedIn('owner-c')
    const successes = entriesFor('billing.subscription.upgrade').filter((e) => e.result === 'success').length
    const message = 'This subscription cannot be updated because the subscription update feature in the portal configuration is disabled.'
    fake.rejectNext('billingPortal.sessions.create', message)
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    try {
      const res = await owner.post('/subscription/upgrade', { ...ref(), plan: 'forfait-plus', successUrl: RETURN, cancelUrl: RETURN, returnUrl: RETURN, disableRedirect: true })
      expect(res.status).toBe(400)
      expect(res.json.code).toBe('STRIPE_PORTAL_CONFIGURATION')
      const line = logged.mock.calls.map((c) => String(c[0])).find((l) => l.includes('"requestFailed":true'))
      expect(line).toContain('portal configuration is disabled')
      expect(line).toContain('/subscription/upgrade')
    } finally {
      logged.mockRestore()
    }
    expect(entriesFor('billing.subscription.upgrade').at(-1)).toMatchObject({ result: 'failure', details: { plan: 'forfait-plus', error: 'STRIPE_PORTAL_CONFIGURATION' } })
    expect(entriesFor('billing.subscription.upgrade').filter((e) => e.result === 'success')).toHaveLength(successes)
    expect((await activeRows(orgs.c as string))[0]?.plan).toBe('forfait')
  })

  it('changement vers une offre au siège refusé par Stripe : 400, audit « failure », abonnement inchangé', async () => {
    const owner = await signedIn('owner-c')
    fake.failNext('subscriptions.update')
    const res = await owner.post('/subscription/upgrade', { ...ref(), plan: 'siege', successUrl: RETURN, cancelUrl: RETURN, returnUrl: RETURN, disableRedirect: true })
    expect(res.status).toBe(400)
    expect(entriesFor('billing.subscription.upgrade').at(-1)).toMatchObject({ result: 'failure', details: { plan: 'siege', error: 'BAD_REQUEST' } })
    expect(await activeRows(orgs.c as string)).toMatchObject([{ plan: 'forfait', seats: 1 }])
  })

  it('résiliation, reprise et portail en échec : audités « failure »', async () => {
    const owner = await signedIn('owner-c')
    fake.failNext('billingPortal.sessions.create')
    expect((await owner.post('/subscription/cancel', { ...ref(), returnUrl: RETURN, disableRedirect: true })).status).toBe(400)
    expect(entriesFor('billing.subscription.cancel').at(-1)).toMatchObject({ result: 'failure', details: { error: 'BAD_REQUEST' } })

    fake.failNext('billingPortal.sessions.create')
    expect((await owner.post('/subscription/billing-portal', { ...ref(), returnUrl: RETURN, disableRedirect: true })).status).toBeGreaterThanOrEqual(400)
    expect(entriesFor('billing.portal.open').at(-1)).toMatchObject({ result: 'failure', details: { error: 'UNABLE_TO_CREATE_BILLING_PORTAL' } })

    // Reprise d'une résiliation programmée, refusée par Stripe.
    const [current] = await activeRows(orgs.c as string)
    const stripeSub = fake.subscriptions.get(current?.stripeSubscriptionId as string) as Record<string, unknown>
    stripeSub.cancel_at_period_end = true
    await pool.query(`update "subscription" set "cancelAtPeriodEnd" = true where "id" = $1`, [current?.id])
    try {
      fake.failNext('subscriptions.update')
      expect((await owner.post('/subscription/restore', ref())).status).toBe(400)
      expect(entriesFor('billing.subscription.restore').at(-1)).toMatchObject({ result: 'failure', details: { error: 'BAD_REQUEST' } })
    } finally {
      stripeSub.cancel_at_period_end = false
      await pool.query(`update "subscription" set "cancelAtPeriodEnd" = false where "id" = $1`, [current?.id])
    }
    expect(entriesFor('billing.subscription.cancel').some((e) => e.result === 'success')).toBe(false)
    expect(entriesFor('billing.subscription.restore').some((e) => e.result === 'success')).toBe(false)
  })
})

describe('organisation désignée : la console lit `referenceId` comme le plugin (issue #100)', () => {
  const RETURNS = { successUrl: RETURN, cancelUrl: RETURN, returnUrl: RETURN, disableRedirect: true }

  it('vide dans le corps, réel dans l’URL : refusé, sans appel à Stripe, audité', async () => {
    const owner = await signedIn('owner-c')
    const calls = () => fake.calls.length
    const before = calls()
    for (const path of ['/subscription/upgrade', '/subscription/cancel', '/subscription/restore', '/subscription/billing-portal']) {
      // Même organisation que l'active : les règles de sièges étaient évitées.
      const own = await owner.post(`${path}?referenceId=${orgs.c}`, { customerType: 'organization', referenceId: '', plan: 'siege', seats: 1, ...RETURNS })
      expect([own.status, own.json.code], path).toEqual([400, 'BILLING_REFERENCE_AMBIGUOUS'])
      // Une autre organisation dans l'URL : la garde de l'organisation active était évitée.
      const other = await owner.post(`${path}?referenceId=${orgs.a}`, { customerType: 'organization', referenceId: '', plan: 'siege', ...RETURNS })
      expect([other.status, other.json.code], path).toEqual([400, 'BILLING_REFERENCE_AMBIGUOUS'])
      // Corps et URL en désaccord, ou `customerType` vide dans le corps : refusés.
      const split = await owner.post(`${path}?referenceId=${orgs.a}`, { customerType: 'organization', referenceId: orgs.c, plan: 'siege', ...RETURNS })
      expect([split.status, split.json.code], path).toEqual([400, 'BILLING_REFERENCE_AMBIGUOUS'])
      const type = await owner.post(`${path}?customerType=organization&referenceId=${orgs.c}`, { customerType: '', plan: 'siege', ...RETURNS })
      expect([type.status, type.json.code], path).toEqual([400, 'BILLING_REFERENCE_AMBIGUOUS'])
    }
    expect(calls()).toBe(before)
    expect(audit.entries.filter((e) => e.action === 'billing.subscription.cancel' && e.details.error === 'BILLING_REFERENCE_AMBIGUOUS').length).toBeGreaterThan(0)
    expect(await activeRows(orgs.c as string)).toMatchObject([{ plan: 'forfait', seats: 1 }])
  })

  it('seulement dans l’URL et égal à l’organisation active : les règles de la console s’appliquent', async () => {
    const owner = await signedIn('owner-c')
    // Organisation désignée par l'URL seule : l'organisation active passe, une autre est refusée.
    const other = await owner.post(`/subscription/restore?customerType=organization&referenceId=${orgs.a}`, {})
    expect([other.status, other.json.code]).toEqual([403, 'ORGANIZATION_NOT_ACTIVE'])
    // Souscription par l'URL : les sièges restent imposés par la console (quantité = membres).
    const sub = await owner.post(`/subscription/upgrade?customerType=organization&referenceId=${orgs.c}`, { plan: 'forfait', seats: 9, ...RETURNS })
    expect(sub.status).toBeLessThan(500)
    expect(sub.json?.code ?? null).not.toBe('BILLING_REFERENCE_AMBIGUOUS')
    expect(fake.callsTo('checkout.sessions.create').filter((c) => (c.args[0] as { line_items: { quantity: number }[] }).line_items.some((l) => l.quantity === 9))).toHaveLength(0)
  })
})

describe('échecs après Stripe : jamais sans trace, jamais le message de Stripe au navigateur (issues #26, #27)', () => {
  const ref = () => ({ customerType: 'organization', referenceId: orgs.c, successUrl: RETURN, cancelUrl: RETURN, returnUrl: RETURN, disableRedirect: true })

  it('message de Stripe (clé refusée…) journalisé, jamais rendu au client', async () => {
    const owner = await signedIn('owner-c')
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    try {
      // Chemin du plugin (résiliation par le portail client, message de Stripe relayé par le plugin) et
      // chemin propre à la console (changement vers le siège).
      fake.rejectNext('billingPortal.sessions.create', 'Invalid API Key provided: sk_live_****cle1')
      const portal = await owner.post('/subscription/cancel', ref())
      expect(portal.status).toBe(400)
      expect(portal.json.message).toBe(STRIPE_FAILURE_MESSAGE)
      fake.rejectNext('subscriptions.retrieve', "The provided key 'rk_live_****cle2' does not have the required permissions")
      const upgrade = await owner.post('/subscription/upgrade', { ...ref(), plan: 'siege' })
      expect(upgrade.status).toBe(400)
      for (const res of [portal, upgrade]) {
        expect(JSON.stringify(res.json)).not.toMatch(/live_|API Key|provided key/)
      }
      expect(upgrade.json.message).toBe(STRIPE_FAILURE_MESSAGE)
      const lines = logged.mock.calls.map((c) => String(c[0])).join('\n')
      expect(lines).toContain('cle1')
      expect(lines).toContain('cle2')
    } finally {
      logged.mockRestore()
    }
  })

  it('offre changée chez Stripe, écriture en base refusée : échec audité au nom du propriétaire, code dédié', async () => {
    const owner = await signedIn('owner-c')
    const [current] = await activeRows(orgs.c as string)
    const updates = fake.callsTo('subscriptions.update').length
    const query = pool.query.bind(pool) as (...args: unknown[]) => Promise<unknown>
    const spy = vi.spyOn(pool, 'query').mockImplementation(((text: unknown, ...rest: unknown[]) => {
      if (typeof text === 'string' && text.startsWith('update "subscription" set "plan"')) return Promise.reject(new Error('panne simulée de la base'))
      return query(text, ...rest)
    }) as typeof pool.query)
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    let res: { status: number; json: any }
    try {
      res = await owner.post('/subscription/upgrade', { ...ref(), plan: 'siege' })
    } finally {
      spy.mockRestore()
      logged.mockRestore()
    }
    expect([res.status, res.json.code]).toEqual([500, SUBSCRIPTION_RECORD_FAILED])
    // Stripe a bien été modifié, la base non : l'échec le dit, au nom du propriétaire, dans le journal de C.
    expect(fake.callsTo('subscriptions.update')).toHaveLength(updates + 1)
    expect(await activeRows(orgs.c as string)).toMatchObject([{ id: current?.id, plan: 'forfait' }])
    const entry = audit.entries.filter((e) => e.action === 'billing.subscription.upgrade' && e.organizationId === orgs.c).at(-1)
    expect(entry).toMatchObject({ result: 'failure', actor: { userId: users['owner-c'] }, details: { plan: 'siege', error: SUBSCRIPTION_RECORD_FAILED } })
  })
})

describe('sans configuration Stripe', () => {
  it('aucune route de facturation, le reste fonctionne', async () => {
    const client = new Client(plainAuth)
    await client.signIn(`owner-a-${RUN}@facturation.example`, PASSWORD)
    for (const [method, path] of [
      ['GET', `/billing/overview?organizationId=${orgs.a}`],
      ['GET', `/subscription/list?customerType=organization&referenceId=${orgs.a}`],
      ['POST', '/subscription/upgrade'],
      ['POST', '/subscription/cancel'],
      ['POST', '/subscription/billing-portal'],
    ] as const) {
      const res = method === 'GET' ? await client.get(path) : await client.post(path, { plan: 'standard', customerType: 'organization', referenceId: orgs.a, returnUrl: RETURN })
      expect([path, res.status]).toEqual([path, 404])
    }
    const webhook = await postWebhook(plainAuth, stripeEvent('customer.subscription.updated', {}))
    expect(webhook.status).toBe(404)

    const organizations = await client.get('/organization/list')
    expect(organizations.status).toBe(200)
    expect(organizations.json.map((o: { id: string }) => o.id)).toContain(orgs.a)
    const full = await client.get(`/organization/get-full-organization?organizationId=${orgs.a}`)
    expect([full.status, full.json?.id]).toEqual([200, orgs.a])
  })
})
