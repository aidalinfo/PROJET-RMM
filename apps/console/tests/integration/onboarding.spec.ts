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
// - #297 : demandes de signature plafonnées par compte et pour l'instance, quel que soit le nombre de lignes.
// - #304 : ouverture et aperçu partagent la fenêtre de recherches au registre ; relectures et actions limitées.
import { createHash, randomBytes } from 'node:crypto'
import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

import { createApp, createRouter, toWebHandler } from 'h3'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { ONBOARDING_ABANDONED_DAYS, runConsoleRetention } from '../../server/lib/conservation'
import { createPool } from '../../server/lib/db'
import { createMemoryMailer } from '../../server/lib/mailer'
import type { CompanyRecord, CompanyRegistry } from '../../server/lib/onboarding/company-registry'
import { parseCidrList } from '../../server/lib/ip-filter'
import { loadConfig } from '../../server/lib/config'
import { loadOnboardingConfig } from '../../server/lib/onboarding/config'
import { createFakeESignProvider, ESignError, OPENAPI_CALLBACK_SECRET_HEADER } from '../../server/lib/onboarding/esign'
import { createESignProviderFor } from '../../server/lib/onboarding/wiring'
import {
  createOnboardingCancelHandler,
  createOnboardingContractHandler,
  createOnboardingDocumentHandler,
  createOnboardingGetHandler,
  createOnboardingListHandler,
  createOnboardingLookupHandler,
  createOnboardingStartHandler,
  createOnboardingUsageHandler,
  createOpenapiCallbackHandler,
  LOOKUP_LIMIT,
  type OnboardingRateLimits,
} from '../../server/lib/onboarding/handlers'
import { createOnboardingService, MAX_SIGNATURE_CANCELLATIONS, type OnboardingService, type SignatureRequestLimits } from '../../server/lib/onboarding/service'
import { createRateLimiter } from '../../server/lib/rate-limit'
import { migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client, type WebHandler } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Onb-${randomBytes(9).toString('base64url')}!7`
const SIREN = '552032534'

let pool: pg.Pool
let auth: Auth
let nitro: WebHandler
let disabledNitro: WebHandler
let offNitro: WebHandler
let callbackNitro: WebHandler
let service: OnboardingService
let serviceOff: OnboardingService
/** Appels réseau vers Openapi : doit rester à zéro tant que la signature est inactive. */
const openapiCalls: string[] = []
const CALLBACK_SECRET = 'cb'.repeat(20)
const OPENAPI_IP = '203.0.113.7'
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
  // Signature inactive : le prestataire vient de la configuration, comme en production (drapeau éteint).
  const spy = async (url: string) => {
    openapiCalls.push(url)
    throw new Error('appel réseau Openapi interdit : signature inactive')
  }
  const inactive = loadConfig({ DATABASE_URL: 'postgres://x', BETTER_AUTH_URL: BASE_URL, BETTER_AUTH_SECRET: 'x'.repeat(32), RMM_ESIGN_OPENAPI_URL: 'https://test.esignature.openapi.com', RMM_ESIGN_OPENAPI_TOKEN: 'jeton' }).onboarding
  serviceOff = createOnboardingService({ pool, audit, registry, esign: createESignProviderFor(inactive, { fetch: spy }), createOrganization: (body) => auth.api.createOrganization({ body }), serviceUrl: BASE_URL })

  const mount = (svc: () => OnboardingService | null, reason?: () => string | null): WebHandler => {
    const deps = { auth: () => auth, service: svc, unavailableReason: reason }
    const router = createRouter()
    router.get('/api/console/onboarding', createOnboardingListHandler(deps))
    router.post('/api/console/onboarding', createOnboardingStartHandler(deps))
    router.get('/api/console/onboarding/:id', createOnboardingGetHandler(deps))
    router.post('/api/console/onboarding/:id/usage', createOnboardingUsageHandler(deps))
    router.post('/api/console/onboarding/:id/contract', createOnboardingContractHandler(deps))
    router.post('/api/console/onboarding/:id/cancel', createOnboardingCancelHandler(deps))
    router.get('/api/console/onboarding/:id/documents/:kind', createOnboardingDocumentHandler(deps))
    const app = createApp()
    app.use(router)
    const web = toWebHandler(app)
    return (request) => web(request)
  }
  nitro = mount(() => service)
  disabledNitro = mount(() => null, () => 'disabled')
  offNitro = mount(() => serviceOff)
  {
    const router = createRouter()
    router.post('/api/public/esign/openapi', createOpenapiCallbackHandler({ service: () => service, callbackSecret: () => CALLBACK_SECRET, allowedCidrs: () => parseCidrList(`${OPENAPI_IP}, 198.51.100.0/24`) }))
    const app = createApp()
    app.use(router)
    const web = toWebHandler(app)
    callbackNitro = (request) => web(request)
  }

  users.owner = await ensureUser('owner')
  users.racer = await ensureUser('racer')
  users.refuser = await ensureUser('refuser')
  users.unverified = await ensureUser('unverified', false)
  for (const key of ['off', 'canceller', 'late', 'limited', 'unsupported', 'flaky', 'cb', 'cycler', 'decliner', 'inst1', 'inst2', 'inst3', 'searcher', 'poller', 'reg1', 'reg2', 'refused', 'uncertain-network', 'uncertain-timeout', 'uncertain-body']) users[key] = await ensureUser(key)
})

afterAll(async () => {
  if (pool) {
    const userIds = Object.values(users)
    const orgIds = (await pool.query<{ id: string }>(`select "organizationId" as id from "member" where "userId" = any($1)`, [userIds])).rows.map((r) => r.id)
    await pool.query(`delete from "structureContractArchive" where "organizationId" = any($1)`, [orgIds])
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
    expect(off.json).toEqual({ enabled: false, onboardings: [], reason: 'disabled' })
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

describe('onboarding : signature désactivée par défaut (décision du 19/12/2026)', () => {
  const base = { DATABASE_URL: 'postgres://x', BETTER_AUTH_URL: BASE_URL, BETTER_AUTH_SECRET: 'x'.repeat(32) }
  const keys = { RMM_ESIGN_OPENAPI_URL: 'https://test.esignature.openapi.com', RMM_ESIGN_OPENAPI_TOKEN: 'jeton' }

  it('drapeau absent (même avec des clés) ou actif sans clés : aucun prestataire, donc aucun client Openapi', async () => {
    expect(createESignProviderFor(loadConfig(base).onboarding)).toBeNull()
    expect(createESignProviderFor(loadConfig({ ...base, ...keys }).onboarding)).toBeNull()
    expect(createESignProviderFor(loadConfig({ ...base, RMM_ESIGN_OPENAPI_ENABLED: 'true' }).onboarding)).toBeNull()
    // Contre-épreuve : avec le drapeau ET les clés, le même espion voit bien passer l'appel.
    const seen: string[] = []
    const live = createESignProviderFor(loadOnboardingConfig({ RMM_ESIGN_OPENAPI_ENABLED: 'true', ...keys }, { baseUrl: BASE_URL, production: false }), {
      fetch: async (url) => {
        seen.push(url)
        throw new Error('réseau coupé')
      },
    })
    expect(live?.name).toBe('openapi')
    await live?.getStatus('req-1').catch(() => undefined)
    expect(seen.length).toBeGreaterThan(0)
  })

  it('parcours sans erreur : la liste dit pourquoi, le reste répond 404, aucune requête vers Openapi', async () => {
    const client = await signedIn('off')
    // Service absent (cas de la production, drapeau éteint) : écran « pas encore disponible », routes 404.
    const list = await client.send(disabledNitro, 'GET', '/api/console/onboarding')
    expect([list.status, list.json.enabled, list.json.onboardings]).toEqual([200, false, []])
    for (const path of ['/api/console/onboarding', '/api/console/onboarding/onb_aaaaaaaaaaaaaaaaaaaaaaaa/contract', '/api/console/onboarding/onb_aaaaaaaaaaaaaaaaaaaaaaaa/cancel']) {
      const res = await client.send(disabledNitro, 'POST', path, { number: SIREN })
      expect([res.status, res.json?.data?.code], path).toEqual([404, 'ONBOARDING_DISABLED'])
    }
    // Service construit SANS prestataire : SIREN et usage passent, le contrat répond 503 clair, état inchangé.
    const started = await client.send(offNitro, 'POST', '/api/console/onboarding', { number: SIREN, locale: 'fr' })
    expect(started.status).toBe(201)
    const id = started.json.id as string
    expect((await client.send(offNitro, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'msp' })).status).toBe(200)
    const sent = await client.send(offNitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([sent.status, sent.json?.data?.code]).toEqual([503, 'ESIGN_DISABLED'])
    const cancelled = await client.send(offNitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})
    expect([cancelled.status, cancelled.json?.data?.code]).toEqual([503, 'ESIGN_DISABLED'])
    const after = await client.send(offNitro, 'GET', `/api/console/onboarding/${id}`)
    expect([after.status, after.json.status, after.json.signer]).toEqual([200, 'draft', null])
    expect(await serviceOff.onProviderCallback('req-1')).toBe(false)
    expect(openapiCalls).toEqual([])
    expect(audit.entries.some((e) => e.target.id === id && e.action === 'onboarding.contract.send')).toBe(false)
  })
})

describe('onboarding : annuler la demande et la renvoyer au bon signataire', () => {
  const wrong = { firstName: 'Paul', lastName: 'Faux', email: 'paul.faux@onboarding.example', title: null }

  it('annulée chez le prestataire, état local cohérent, audit ; renvoi au bon signataire = nouvelle demande, ancienne ignorée', async () => {
    const client = await signedIn('canceller')
    const id = await readyToSend(client)
    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer: wrong, locale: 'fr' })).status).toBe(200)
    const oldRequest = lastRequestId()
    const cancelled = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})
    expect([cancelled.status, cancelled.json.status, cancelled.json.signer, cancelled.json.contractSha256, cancelled.json.cancellations]).toEqual([200, 'draft', null, null, 1])
    expect(esign.requests.get(oldRequest)?.state).toBe('declined')
    // Plus de contrat à l'adresse du mauvais signataire.
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}/documents/contract`)).status).toBe(404)
    const entry = audit.entries.find((e) => e.target.id === id && e.action === 'onboarding.contract.cancel' && e.result === 'success')
    expect(entry?.details).toMatchObject({ requestId: oldRequest, signerEmail: wrong.email, cancellations: '1' })
    // Un callback tardif de l'ancienne demande n'avance rien.
    expect(await service.onProviderCallback(oldRequest)).toBe(false)

    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })).status).toBe(200)
    const newRequest = lastRequestId()
    expect(newRequest).not.toBe(oldRequest)
    expect(esign.requests.get(newRequest)?.input.signer.email).toBe(signer.email)
    esign.settle(newRequest, 'signed')
    const done = await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)
    expect([done.json.status, done.json.signer.email]).toEqual(['completed', signer.email])
    expect(await organizationsOf(users.canceller as string)).toHaveLength(1)
    // Déjà activée : plus annulable.
    const late = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})
    expect([late.status, late.json?.data?.code]).toEqual([409, 'INVALID_STATE'])
  })

  it('signée entre-temps : l’annulation est refusée et la signature est prise en compte, pas de double demande', async () => {
    const client = await signedIn('late')
    const id = await readyToSend(client)
    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })).status).toBe(200)
    const requests = esign.requests.size
    esign.settle(lastRequestId(), 'signed')
    const res = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})
    expect([res.status, res.json?.data?.code]).toEqual([409, 'INVALID_STATE'])
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('completed')
    expect(esign.requests.size).toBe(requests)
    expect(await organizationsOf(users.late as string)).toHaveLength(1)
  })

  it('prestataire en panne ou sans annulation : la demande reste en cours, aucune nouvelle demande', async () => {
    const client = await signedIn('flaky')
    const id = await readyToSend(client)
    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer: wrong, locale: 'fr' })).status).toBe(200)
    const requests = esign.requests.size
    esign.failNextCancel(new ESignError('PROVIDER_UNAVAILABLE', 'panne simulée'))
    const down = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})
    expect([down.status, down.json?.data?.code]).toEqual([502, 'ESIGN_UNAVAILABLE'])
    esign.failNextCancel(new ESignError('CANCEL_UNSUPPORTED', 'DELETE : HTTP 405'))
    const unsupported = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})
    expect([unsupported.status, unsupported.json?.data?.code]).toEqual([501, 'CANCEL_UNSUPPORTED'])
    const state = await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)
    expect([state.json.status, state.json.signer.email, state.json.cancellations]).toEqual(['signing', wrong.email, 0])
    // Renvoi impossible tant que l'annulation n'est pas confirmée : pas de double facturation.
    const resend = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([resend.status, resend.json?.data?.code]).toEqual([409, 'INVALID_STATE'])
    expect(esign.requests.size).toBe(requests)
    expect(audit.entries.filter((e) => e.target.id === id && e.action === 'onboarding.contract.cancel' && e.result === 'failure')).toHaveLength(2)
    // Une annulation interrompue (arrêt du serveur) revient à « en cours » après le délai.
    await pool.query(`update "structureOnboarding" set "status" = 'cancelling', "updatedAt" = now() - interval '10 minutes' where "id" = $1`, [id])
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('signing')
  })

  it(`au plus ${MAX_SIGNATURE_CANCELLATIONS} annulations : chaque renvoi est facturé`, async () => {
    const client = await signedIn('limited')
    const id = await readyToSend(client)
    for (let i = 1; i <= MAX_SIGNATURE_CANCELLATIONS; i++) {
      expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer: wrong, locale: 'fr' })).status).toBe(200)
      expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})).json.cancellations).toBe(i)
    }
    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer: wrong, locale: 'fr' })).status).toBe(200)
    const refused = await client.send(nitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})
    expect([refused.status, refused.json?.data?.code]).toEqual([409, 'CANCEL_LIMIT'])
    expect((await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('signing')
    // Brouillon ou autre utilisateur : refusé sans toucher au prestataire.
    const other = await signedIn('unsupported')
    expect((await other.send(nitro, 'POST', `/api/console/onboarding/${id}/cancel`, {})).status).toBe(404)
  })
})

describe('onboarding : archive du contrat signé (5 ans après la fin du contrat)', () => {
  it('copie du PDF signé et de la preuve prise à l’activation, avec empreintes ; aucune route ne la sert', async () => {
    const client = await signedIn('owner')
    const id = await readyToSend(client)
    expect((await client.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })).status).toBe(200)
    esign.settle(lastRequestId(), 'signed')
    const done = await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)
    expect(done.json.status).toBe('completed')
    const archive = (await pool.query<Record<string, string | Date | null>>(`select * from "structureContractArchive" where "onboardingId" = $1`, [id])).rows
    expect(archive).toHaveLength(1)
    expect(archive[0]).toMatchObject({ organizationId: done.json.organizationId, siren: SIREN, signedSha256: done.json.signedSha256, auditSha256: done.json.auditSha256, retainUntil: null })
    expect(createHash('sha256').update(Buffer.from(String(archive[0]?.signedPdf), 'base64')).digest('hex')).toBe(done.json.signedSha256)
    // Relue (callback ou interrogation) : toujours une seule archive.
    await client.send(nitro, 'GET', `/api/console/onboarding/${id}`)
    expect((await pool.query(`select 1 from "structureContractArchive" where "onboardingId" = $1`, [id])).rowCount).toBe(1)

    // Accès restreint : ni route Nitro ni fabrique de handlers ne lit l'archive.
    const root = fileURLToPath(new URL('../../server', import.meta.url))
    const files = [join(root, 'lib/onboarding/handlers.ts'), ...(readdirSync(join(root, 'api'), { recursive: true, withFileTypes: true }).filter((e) => e.isFile()).map((e) => join(e.parentPath, e.name)))]
    expect(files.filter((f) => readFileSync(f, 'utf8').includes('structureContractArchive'))).toEqual([])
  })
})

describe('onboarding : callback Openapi restreint aux adresses publiées', () => {
  const body = () => JSON.stringify({ data: { id: 'inconnue', state: 'DONE' } })
  const call = (headers: Record<string, string>) =>
    callbackNitro(new Request(`${BASE_URL}/api/public/esign/openapi`, { method: 'POST', headers: { 'content-type': 'application/json', ...headers }, body: body() }))

  it('adresse autorisée ET secret : accepté ; autre adresse, adresse absente ou secret faux : refusé', async () => {
    const secret = { [OPENAPI_CALLBACK_SECRET_HEADER]: CALLBACK_SECRET }
    expect((await call({ ...secret, 'x-rmm-client-ip': OPENAPI_IP })).status).toBe(200)
    expect((await call({ ...secret, 'x-rmm-client-ip': '198.51.100.99' })).status).toBe(200)
    // Hors liste, avec le bon secret : refusé (la liste s'ajoute au secret).
    const outside = await call({ ...secret, 'x-rmm-client-ip': '192.0.2.10' })
    expect(outside.status).toBe(403)
    expect(await call({ ...secret })).toHaveProperty('status', 403)
    expect((await call({ ...secret, 'x-rmm-client-ip': 'pas-une-ip' })).status).toBe(403)
    // Bonne adresse, mauvais secret : refusé aussi (la liste ne remplace pas le secret).
    expect((await call({ [OPENAPI_CALLBACK_SECRET_HEADER]: 'faux', 'x-rmm-client-ip': OPENAPI_IP })).status).toBe(401)
    expect((await call({ 'x-rmm-client-ip': OPENAPI_IP })).status).toBe(401)
  })

  it('liste vide (défaut) : signature d’en-tête seule, comme avant', async () => {
    const router = createRouter()
    router.post('/api/public/esign/openapi', createOpenapiCallbackHandler({ service: () => service, callbackSecret: () => CALLBACK_SECRET, allowedCidrs: () => [] }))
    const app = createApp()
    app.use(router)
    const web = toWebHandler(app)
    const res = await web(new Request(`${BASE_URL}/api/public/esign/openapi`, { method: 'POST', headers: { 'content-type': 'application/json', [OPENAPI_CALLBACK_SECRET_HEADER]: CALLBACK_SECRET, 'x-rmm-client-ip': '192.0.2.10' }, body: body() }))
    expect(res.status).toBe(200)
  })
})

/** Routes montées sur un service et des limites propres au test (mêmes fabriques que server/api). */
function mountWith(svc: OnboardingService, limits?: OnboardingRateLimits): WebHandler {
  const deps = { auth: () => auth, service: () => svc, limits }
  const router = createRouter()
  router.post('/api/console/onboarding', createOnboardingStartHandler(deps))
  router.post('/api/console/onboarding/lookup', createOnboardingLookupHandler(deps))
  router.get('/api/console/onboarding/:id', createOnboardingGetHandler(deps))
  router.post('/api/console/onboarding/:id/usage', createOnboardingUsageHandler(deps))
  router.post('/api/console/onboarding/:id/contract', createOnboardingContractHandler(deps))
  router.post('/api/console/onboarding/:id/cancel', createOnboardingCancelHandler(deps))
  const app = createApp()
  app.use(router)
  const web = toWebHandler(app)
  return (request) => web(request)
}

function serviceWith(signatureLimits: SignatureRequestLimits): OnboardingService {
  return createOnboardingService({ pool, audit, registry, esign, createOrganization: (body) => auth.api.createOrganization({ body }), serviceUrl: BASE_URL, signatureLimits })
}

describe('#297 : demandes de signature plafonnées par compte et pour l’instance', () => {
  const wrong = { firstName: 'Paul', lastName: 'Faux', email: 'paul.faux@onboarding.example', title: null }
  const DAY = 24 * 60 * 60 * 1000

  async function open(client: Client, handler: WebHandler): Promise<string> {
    const started = await client.send(handler, 'POST', '/api/console/onboarding', { number: SIREN, locale: 'fr' })
    expect(started.status, JSON.stringify(started.json)).toBe(201)
    expect((await client.send(handler, 'POST', `/api/console/onboarding/${started.json.id}/usage`, { usage: 'internal' })).status).toBe(200)
    return started.json.id as string
  }

  it('envoyer, annuler, rouvrir un onboarding : la borne survit au remplacement du brouillon ; 4e envoi refusé, 3 demandes seulement', async () => {
    const handler = mountWith(serviceWith({ account: createRateLimiter(3, DAY), instance: createRateLimiter(50, DAY) }))
    const client = await signedIn('cycler')
    const before = esign.requests.size
    let id = ''
    for (let i = 0; i < 3; i++) {
      id = await open(client, handler)
      expect((await client.send(handler, 'POST', `/api/console/onboarding/${id}/contract`, { signer: wrong, locale: 'fr' })).status).toBe(200)
      expect((await client.send(handler, 'POST', `/api/console/onboarding/${id}/cancel`, {})).json.status).toBe('draft')
    }
    // Nouvelle ligne, compteur d'annulations à zéro : la borne par compte refuse quand même.
    id = await open(client, handler)
    const refused = await client.send(handler, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([refused.status, refused.json?.data?.code]).toEqual([429, 'SIGNATURE_LIMIT'])
    expect(Number(refused.headers.get('retry-after'))).toBeGreaterThan(0)
    expect(esign.requests.size - before).toBe(3)
    // Réservation rendue : le brouillon reste utilisable, rien n'est en cours.
    expect((await client.send(handler, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('draft')
    expect(audit.entries.some((e) => e.target.id === id && e.action === 'onboarding.contract.send' && e.result === 'denied' && e.details.error === 'SIGNATURE_LIMIT')).toBe(true)
  })

  it('même épreuve avec un refus du signataire à la place de l’annulation', async () => {
    const handler = mountWith(serviceWith({ account: createRateLimiter(3, DAY), instance: createRateLimiter(50, DAY) }))
    const client = await signedIn('decliner')
    const before = esign.requests.size
    for (let i = 0; i < 3; i++) {
      const id = await open(client, handler)
      expect((await client.send(handler, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })).status).toBe(200)
      esign.settle(lastRequestId(), 'declined')
      expect((await client.send(handler, 'GET', `/api/console/onboarding/${id}`)).json.status).toBe('declined')
    }
    const id = await open(client, handler)
    const refused = await client.send(handler, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([refused.status, refused.json?.data?.code]).toEqual([429, 'SIGNATURE_LIMIT'])
    expect(esign.requests.size - before).toBe(3)
  })

  it('plafond de l’instance atteint par des comptes distincts : refusé, aucune demande de plus', async () => {
    const handler = mountWith(serviceWith({ account: createRateLimiter(6, DAY), instance: createRateLimiter(2, DAY) }))
    const before = esign.requests.size
    for (const key of ['inst1', 'inst2']) {
      const client = await signedIn(key)
      const id = await open(client, handler)
      expect((await client.send(handler, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })).status).toBe(200)
    }
    const third = await signedIn('inst3')
    const id = await open(third, handler)
    const refused = await third.send(handler, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([refused.status, refused.json?.data?.code]).toEqual([429, 'SIGNATURE_LIMIT'])
    expect(esign.requests.size - before).toBe(2)
  })
})

describe('#320 : la place du quota n’est rendue que si le prestataire a clairement refusé la demande', () => {
  const DAY = 24 * 60 * 60 * 1000

  async function sendTwiceAfter(key: string, error: ESignError) {
    const handler = mountWith(serviceWith({ account: createRateLimiter(1, DAY), instance: createRateLimiter(1, DAY) }))
    const client = await signedIn(key)
    const started = await client.send(handler, 'POST', '/api/console/onboarding', { number: SIREN, locale: 'fr' })
    expect(started.status, JSON.stringify(started.json)).toBe(201)
    const path = `/api/console/onboarding/${started.json.id}`
    expect((await client.send(handler, 'POST', `${path}/usage`, { usage: 'internal' })).status).toBe(200)
    esign.failNextCreate(error)
    expect((await client.send(handler, 'POST', `${path}/contract`, { signer, locale: 'fr' })).status).toBe(502)
    return client.send(handler, 'POST', `${path}/contract`, { signer, locale: 'fr' })
  }

  it('refus clair : la place est rendue, au compte comme à l’instance', async () => {
    const retry = await sendTwiceAfter('refused', new ESignError('PROVIDER_REJECTED', 'POST /EU-SES : HTTP 400', null, 400))
    expect(retry.status, JSON.stringify(retry.json)).toBe(200)
  })

  it.each([
    ['uncertain-network', new ESignError('PROVIDER_UNAVAILABLE', 'délai dépassé')],
    ['uncertain-timeout', new ESignError('PROVIDER_REJECTED', 'POST /EU-SES : HTTP 408', null, 408)],
    ['uncertain-body', new ESignError('INVALID_RESPONSE', 'demande peut-être créée')],
  ])('réponse incertaine (%s) : la place reste prise', async (key, error) => {
    const retry = await sendTwiceAfter(key, error)
    expect([retry.status, retry.json?.data?.code]).toEqual([429, 'SIGNATURE_LIMIT'])
  })
})

describe('#304 : une seule fenêtre de recherches au registre, relectures et actions limitées', () => {
  const WINDOW = 10 * 60 * 1000
  const limits = (over: Partial<OnboardingRateLimits> = {}): OnboardingRateLimits => ({
    registry: createRateLimiter(LOOKUP_LIMIT, WINDOW),
    registryInstance: createRateLimiter(600, WINDOW),
    actions: createRateLimiter(300, WINDOW),
    now: Date.now,
    ...over,
  })
  /** SIREN distincts (le registre simulé ne contrôle pas la clé de Luhn) : le cache par numéro ne sert à rien. */
  const siren = (i: number) => String(100_000_000 + i)

  it(`${LOOKUP_LIMIT + 1} ouvertures avec des SIREN distincts : la dernière répond 429 COMPANY_RATE_LIMITED, ${LOOKUP_LIMIT} appels au registre`, async () => {
    const handler = mountWith(service, limits())
    const client = await signedIn('searcher')
    const before = registryCalls
    for (let i = 0; i < LOOKUP_LIMIT; i++) expect((await client.send(handler, 'POST', '/api/console/onboarding', { number: siren(i), locale: 'fr' })).status).toBe(201)
    const refused = await client.send(handler, 'POST', '/api/console/onboarding', { number: siren(LOOKUP_LIMIT), locale: 'fr' })
    expect([refused.status, refused.json?.data?.code]).toEqual([429, 'COMPANY_RATE_LIMITED'])
    expect(Number(refused.headers.get('retry-after'))).toBeGreaterThan(0)
    // L'aperçu partage la fenêtre de l'ouverture.
    const lookup = await client.send(handler, 'POST', '/api/console/onboarding/lookup', { number: siren(99) })
    expect([lookup.status, lookup.json?.data?.code]).toEqual([429, 'COMPANY_RATE_LIMITED'])
    expect(registryCalls - before).toBe(LOOKUP_LIMIT)
  })

  it('plafond de l’instance sur les recherches au registre, atteint par des comptes distincts', async () => {
    const handler = mountWith(service, limits({ registryInstance: createRateLimiter(2, WINDOW) }))
    const before = registryCalls
    const first = await signedIn('reg1')
    expect((await first.send(handler, 'POST', '/api/console/onboarding/lookup', { number: siren(200) })).status).toBe(200)
    expect((await first.send(handler, 'POST', '/api/console/onboarding/lookup', { number: siren(201) })).status).toBe(200)
    const second = await signedIn('reg2')
    const refused = await second.send(handler, 'POST', '/api/console/onboarding', { number: siren(202), locale: 'fr' })
    expect([refused.status, refused.json?.data?.code]).toEqual([429, 'COMPANY_RATE_LIMITED'])
    expect(registryCalls - before).toBe(2)
  })

  it('relectures et actions par utilisateur : au-delà, 429 RATE_LIMITED sans appel au service', async () => {
    const handler = mountWith(service, limits({ actions: createRateLimiter(3, WINDOW) }))
    const client = await signedIn('poller')
    const started = await client.send(handler, 'POST', '/api/console/onboarding', { number: SIREN, locale: 'fr' })
    const id = started.json.id as string
    expect((await client.send(handler, 'GET', `/api/console/onboarding/${id}`)).status).toBe(200)
    expect((await client.send(handler, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'internal' })).status).toBe(200)
    expect((await client.send(handler, 'GET', `/api/console/onboarding/${id}`)).status).toBe(200)
    const refused = await client.send(handler, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'msp' })
    expect([refused.status, refused.json?.data?.code]).toEqual([429, 'RATE_LIMITED'])
    expect((await client.send(handler, 'GET', `/api/console/onboarding/${id}`)).status).toBe(429)
    const row = (await pool.query<{ usage: string }>(`select "usage" from "structureOnboarding" where "id" = $1`, [id])).rows[0]
    expect(row?.usage).toBe('internal')
  })
})
