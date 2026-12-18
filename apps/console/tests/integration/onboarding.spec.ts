// Onboarding d'une structure (issue #253), sur PostgreSQL réel avec Better Auth réel : registre et
// signature simulés (adaptateur factice), routes montées depuis les mêmes fabriques que server/api.
//
// - Parcours complet : SIREN vérifié → usage → contrat envoyé (une seule demande, même sur double clic) →
//   signé → organisation créée APRÈS la signature, propriétaire = l'utilisateur, usage dans metadata.rmm ;
//   PDF signé et piste d'audit archivés avec leur empreinte ; audit de chaque étape.
// - Callback et interrogation simultanés : une seule organisation.
// - Refus du signataire, panne du prestataire à l'envoi (retour au brouillon), compte non vérifié,
//   onboarding désactivé.
// - Conservation : un onboarding abandonné depuis plus de 90 jours est supprimé ; un onboarding en cours non.
import { createHash, randomBytes } from 'node:crypto'

import { createApp, createRouter, toWebHandler } from 'h3'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { ONBOARDING_ABANDONED_DAYS, runConsoleRetention } from '../../server/lib/conservation'
import { createPool } from '../../server/lib/db'
import { createMemoryMailer } from '../../server/lib/mailer'
import type { CompanyRecord, CompanyRegistry } from '../../server/lib/onboarding/company-registry'
import { createFakeESignProvider, ESignError } from '../../server/lib/onboarding/esign'
import {
  createOnboardingContractHandler,
  createOnboardingDocumentHandler,
  createOnboardingGetHandler,
  createOnboardingListHandler,
  createOnboardingStartHandler,
  createOnboardingUsageHandler,
} from '../../server/lib/onboarding/handlers'
import { createOnboardingService, type OnboardingService } from '../../server/lib/onboarding/service'
import { migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client, type WebHandler } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Onb-${randomBytes(9).toString('base64url')}!7`
const SIREN = '552032534'

let pool: pg.Pool
let auth: Auth
let nitro: WebHandler
let disabledNitro: WebHandler
let service: OnboardingService
const audit = createMemoryAuditSink()
const esign = createFakeESignProvider()
const users: Record<string, string> = {}
const email = (key: string) => `${key}-${RUN}@onboarding.example`
let registryCalls = 0

const registry: CompanyRegistry = {
  async lookup(input) {
    registryCalls += 1
    const siren = input.replace(/\s/g, '')
    return { siren, siret: '55203253400646', name: `Structure ${RUN}`, legalCategory: '5599', activityCode: '70.10Z', address: '17 BOULEVARD HAUSSMANN', postalCode: '75009', city: 'PARIS', partialDiffusion: false } satisfies CompanyRecord
  },
}

async function ensureUser(key: string, verified = true): Promise<string> {
  const ctx = await auth.$context
  const created = await ctx.internalAdapter.createUser({ email: email(key), name: key, emailVerified: verified, role: 'user' }, { method: 'admin' })
  await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
  return created.id
}

async function signedIn(key: string): Promise<Client> {
  const client = new Client(auth)
  await client.signIn(email(key), PASSWORD)
  return client
}

const signer = { firstName: 'Anne', lastName: 'Durand', email: 'anne.durand@onboarding.example', title: 'Présidente' }

async function readyToSend(client: Client, usage: 'internal' | 'msp' = 'internal'): Promise<string> {
  const started = await client.send(nitro, 'POST', '/api/console/onboarding', { number: SIREN, locale: 'fr' })
  expect(started.status, JSON.stringify(started.json)).toBe(201)
  expect((await client.send(nitro, 'POST', `/api/console/onboarding/${started.json.id}/usage`, { usage })).status).toBe(200)
  return started.json.id as string
}

function lastRequestId(): string {
  return [...esign.requests.keys()].at(-1) as string
}

async function organizationsOf(userId: string) {
  return (
    await pool.query<{ id: string; slug: string; metadata: string; role: string }>(
      `select o."id", o."slug", o."metadata", m."role" from "organization" o join "member" m on m."organizationId" = o."id" where m."userId" = $1 order by o."createdAt"`,
      [userId],
    )
  ).rows
}

let savedJwks: unknown[] = []

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  // Clés JWKS des autres suites, chiffrées avec LEUR secret : mises de côté le temps de cette suite (la
  // création d'une organisation signe un jeton), puis remises (même règle que c3-console.spec.ts).
  savedJwks = (await pool.query(`select * from "jwks"`)).rows
  await pool.query(`delete from "jwks"`)
  const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
  auth = createAuth({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })
  service = createOnboardingService({ pool, audit, registry, esign, createOrganization: (body) => auth.api.createOrganization({ body }), serviceUrl: BASE_URL })

  const mount = (svc: () => OnboardingService | null): WebHandler => {
    const deps = { auth: () => auth, service: svc }
    const router = createRouter()
    router.get('/api/console/onboarding', createOnboardingListHandler(deps))
    router.post('/api/console/onboarding', createOnboardingStartHandler(deps))
    router.get('/api/console/onboarding/:id', createOnboardingGetHandler(deps))
    router.post('/api/console/onboarding/:id/usage', createOnboardingUsageHandler(deps))
    router.post('/api/console/onboarding/:id/contract', createOnboardingContractHandler(deps))
    router.get('/api/console/onboarding/:id/documents/:kind', createOnboardingDocumentHandler(deps))
    const app = createApp()
    app.use(router)
    const web = toWebHandler(app)
    return (request) => web(request)
  }
  nitro = mount(() => service)
  disabledNitro = mount(() => null)

  users.owner = await ensureUser('owner')
  users.racer = await ensureUser('racer')
  users.refuser = await ensureUser('refuser')
  users.unverified = await ensureUser('unverified', false)
})

afterAll(async () => {
  if (pool) {
    const userIds = Object.values(users)
    const orgIds = (await pool.query<{ id: string }>(`select "organizationId" as id from "member" where "userId" = any($1)`, [userIds])).rows.map((r) => r.id)
    await pool.query(`delete from "structureOnboarding" where "userId" = any($1)`, [userIds])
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

describe('onboarding : parcours complet', () => {
  let client: Client
  let id: string

  beforeAll(async () => {
    client = await signedIn('owner')
  })

  it('ouverture : fiche relue au registre par le serveur, brouillon ; contrat refusé tant que l’usage manque', async () => {
    const before = registryCalls
    const started = await client.send(nitro, 'POST', '/api/console/onboarding', { number: SIREN, locale: 'fr' })
    expect(started.status).toBe(201)
    expect(registryCalls).toBe(before + 1)
    expect(started.json).toMatchObject({ status: 'draft', usage: null, company: { siren: SIREN, name: `Structure ${RUN}` }, organizationId: null })
    id = started.json.id
    const early = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([early.status, early.json?.data?.code]).toEqual([409, 'INVALID_STATE'])
    expect(esign.requests.size).toBe(0)
    const bad = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'internal-free' })
    expect([bad.status, bad.json?.data?.code]).toEqual([400, 'INVALID_INPUT'])
    expect(await organizationsOf(users.owner as string)).toEqual([])
  })

  it('usage MSP, puis contrat envoyé une seule fois malgré deux clics simultanés', async () => {
    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'msp' })).json.usage).toBe('msp')
    const [first, second] = await Promise.all([
      client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' }),
      client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' }),
    ])
    expect([first.status, second.status].sort()).toEqual([200, 409])
    expect(esign.requests.size).toBe(1)
    const ok = first.status === 200 ? first : second
    expect(ok.json).toMatchObject({ status: 'signing', signer: { firstName: 'Anne', lastName: 'Durand', email: signer.email, title: 'Présidente' }, organizationId: null })
    expect(ok.json.signingUrl).toMatch(/^https:\/\//)
    expect(ok.json.templateVersion).toMatch(/brouillon/)
    // Le PDF envoyé au prestataire est celui que la console garde, empreinte comprise.
    const sent = esign.requests.get(lastRequestId())
    expect(sent?.input.signer).toEqual({ firstName: 'Anne', lastName: 'Durand', email: signer.email, locale: 'fr' })
    const doc = await client.send(nitro, 'GET', `/api/console/onboarding/${id}/documents/contract`)
    expect(doc.status).toBe(200)
    expect(doc.headers.get('content-type')).toBe('application/pdf')
    const sha = createHash('sha256').update(sent?.input.document.pdf as Uint8Array).digest('hex')
    expect([doc.headers.get('x-content-sha256'), ok.json.contractSha256]).toEqual([sha, sha])
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}/documents/signed`)).status).toBe(404)
    // Pas encore signé : toujours aucune organisation.
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('signing')
    expect(await organizationsOf(users.owner as string)).toEqual([])
  })

  it('signé : organisation créée, propriétaire, usage dans metadata.rmm (jamais kind internal), documents archivés', async () => {
    esign.settle(lastRequestId(), 'signed')
    const done = await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)
    expect(done.json).toMatchObject({ status: 'completed' })
    expect(done.json.signedSha256).toMatch(/^[0-9a-f]{64}$/)
    expect(done.json.auditSha256).toMatch(/^[0-9a-f]{64}$/)
    const orgs = await organizationsOf(users.owner as string)
    expect(orgs).toHaveLength(1)
    expect(orgs[0]?.id).toBe(done.json.organizationId)
    expect(orgs[0]?.role).toBe('owner')
    const metadata = JSON.parse(String(orgs[0]?.metadata))
    expect(metadata.rmm).toEqual({ kind: 'client', usage: 'msp', onboarding: id, siren: SIREN })
    // Relu : rien ne change, aucune seconde organisation.
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('completed')
    expect(await organizationsOf(users.owner as string)).toHaveLength(1)
    for (const kind of ['signed', 'audit']) {
      const pdf = await client.send(nitro, 'GET', `/api/console/onboarding/${id}/documents/${kind}`)
      expect(pdf.status, kind).toBe(200)
    }
    // Usage plus modifiable une fois signé.
    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'internal' })).status).toBe(409)
  })

  it('audit de chaque étape ; activation au journal de l’organisation créée', () => {
    const mine = audit.entries.filter((e) => e.target.id === id)
    expect(mine.map((e) => `${e.action}:${e.result}`)).toEqual([
      'onboarding.start:success',
      'onboarding.usage:success',
      'onboarding.contract.send:success',
      'onboarding.contract.signed:success',
      'onboarding.organization.activated:success',
    ])
    expect(mine.slice(0, 4).every((e) => e.organizationId === null && e.actor.userId === users.owner)).toBe(true)
    expect(mine[4]?.organizationId).toMatch(/.+/)
    expect(JSON.stringify(mine)).not.toContain('base64')
  })

  it('la liste ne rend que les onboardings de l’utilisateur, sans les PDF', async () => {
    const list = await client.send(nitro, 'GET', '/api/console/onboarding')
    expect(list.json.enabled).toBe(true)
    expect((list.json.onboardings as { id: string }[]).map((o) => o.id)).toEqual([id])
    expect(JSON.stringify(list.json)).not.toMatch(/contractPdf|signedPdf|JVBER/)
  })
})

describe('onboarding : concurrence, refus, pannes', () => {
  it('callback et interrogation simultanés : une seule organisation', async () => {
    const client = await signedIn('racer')
    const id = await readyToSend(client)
    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'en' })).status).toBe(200)
    const requestId = lastRequestId()
    esign.settle(requestId, 'signed')
    await Promise.all([client.send(nitro, 'GET', `/api/console/onboarding/${id}`), service.onProviderCallback(requestId), service.onProviderCallback(requestId)])
    // Une prise d'activation concurrente peut avoir rendu la main avant la fin : une relecture termine.
    const final = await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)
    expect(final.json.status).toBe('completed')
    expect(await organizationsOf(users.racer as string)).toHaveLength(1)
    expect(JSON.parse(String((await organizationsOf(users.racer as string))[0]?.metadata)).rmm.usage).toBe('internal')
    expect(await service.onProviderCallback('inconnue')).toBe(false)
  })

  it('panne du prestataire à l’envoi : retour au brouillon, audit de l’échec ; refus du signataire : aucune organisation', async () => {
    const client = await signedIn('refuser')
    const id = await readyToSend(client)
    esign.failNextCreate(new ESignError('PROVIDER_UNAVAILABLE', 'panne simulée'))
    const failed = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([failed.status, failed.json?.data?.code]).toEqual([502, 'ESIGN_UNAVAILABLE'])
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('draft')
    expect(audit.entries.some((e) => e.target.id === id && e.action === 'onboarding.contract.send' && e.result === 'failure' && e.details.uncertain === 'true')).toBe(true)

    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })).status).toBe(200)
    // Un second onboarding est refusé tant que celui-ci est en signature.
    const again = await client.send(nitro, 'POST', '/api/console/onboarding', { number: SIREN })
    expect([again.status, again.json?.data?.code]).toEqual([409, 'IN_PROGRESS'])
    esign.settle(lastRequestId(), 'declined')
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('declined')
    expect(await organizationsOf(users.refuser as string)).toEqual([])
    expect(audit.entries.some((e) => e.target.id === id && e.action === 'onboarding.contract.declined')).toBe(true)
    // Terminé par un refus : un nouvel onboarding peut s'ouvrir.
    expect((await client.send(nitro, 'POST', '/api/console/onboarding', { number: SIREN })).status).toBe(201)
  })

  it('compte non vérifié, session absente, onboarding désactivé', async () => {
    const unverified = new Client(auth)
    const signIn = await unverified.post('/sign-in/email', { email: email('unverified'), password: PASSWORD })
    if (signIn.status === 200) {
      const res = await unverified.send(nitro, 'POST', '/api/console/onboarding', { number: SIREN })
      expect([res.status, res.json?.data?.code]).toEqual([403, 'EMAIL_NOT_VERIFIED'])
    } else {
      // Connexion refusée en amont (`requireEmailVerification`) : rien ne peut être ouvert.
      expect(signIn.status).toBeGreaterThanOrEqual(400)
    }
    expect((await new Client(auth).send(nitro, 'GET', '/api/console/onboarding')).status).toBe(401)
    const client = await signedIn('owner')
    const off = await client.send(disabledNitro, 'GET', '/api/console/onboarding')
    expect(off.json).toEqual({ enabled: false, onboardings: [] })
    const start = await client.send(disabledNitro, 'POST', '/api/console/onboarding', { number: SIREN })
    expect([start.status, start.json?.data?.code]).toEqual([404, 'ONBOARDING_DISABLED'])
  })

  it('identifiant mal formé ou d’un autre utilisateur : 404', async () => {
    const client = await signedIn('racer')
    expect((await client.send(nitro, 'GET', '/api/console/onboarding/pas-un-id')).status).toBe(404)
    const other = (await pool.query<{ id: string }>(`select "id" from "structureOnboarding" where "userId" = $1 limit 1`, [users.owner])).rows[0]?.id
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${other}`)).status).toBe(404)
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${other}/documents/contract`)).status).toBe(404)
  })
})

describe('onboarding : conservation', () => {
  it(`abandonné depuis plus de ${ONBOARDING_ABANDONED_DAYS} jours : supprimé ; en signature ou activé : gardé`, async () => {
    const rows = (await pool.query<{ id: string; status: string }>(`select "id", "status" from "structureOnboarding" where "userId" = any($1)`, [Object.values(users)])).rows
    const draft = rows.find((r) => r.status === 'draft')
    const completed = rows.find((r) => r.status === 'completed')
    expect(draft && completed).toBeTruthy()
    const old = new Date(Date.now() - (ONBOARDING_ABANDONED_DAYS + 1) * 86_400_000)
    await pool.query(`update "structureOnboarding" set "updatedAt" = $2 where "id" = any($1)`, [[draft?.id, completed?.id], old])
    const report = await runConsoleRetention({ authPool: pool, dataPool: pool, audit: createMemoryAuditSink(), config: { historyDays: 365, contractPurgeDays: 30, dryRun: false } })
    expect(report?.abandonedOnboardings).toBeGreaterThanOrEqual(1)
    const left = (await pool.query<{ id: string }>(`select "id" from "structureOnboarding" where "id" = any($1)`, [[draft?.id, completed?.id]])).rows.map((r) => r.id)
    expect(left).toEqual([completed?.id])
  })
})
