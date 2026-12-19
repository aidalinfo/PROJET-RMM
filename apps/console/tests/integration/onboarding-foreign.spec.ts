// Onboarding d'une structure hors de France (issue #263, ADR 0037), sur PostgreSQL réel avec Better Auth réel :
// fournisseurs (VIES, Companies House) et signature simulés, routes montées depuis les mêmes fabriques que
// server/api.
//
// - France inchangée : sans pays, même fiche et même parcours que #253.
// - UE vérifiée par VIES : contrat refusé tant que le contrat hors France est fermé, puis envoyé et signé
//   quand il est ouvert ; organisation créée avec le pays et l'identifiant.
// - Repli sur la déclaration (fournisseur éteint, numéro inconnu, raison sociale non publiée, pays sans
//   fournisseur) : à vérifier, contrat refusé ; revue par l'administrateur (approuvée, refusée avec motif),
//   interdite à un non-administrateur et à l'auteur de la déclaration ; audit de chaque décision.
// - Entreprise dissoute : refusée, sans déclaration possible.
import { randomBytes } from 'node:crypto'

import { createApp, createRouter, toWebHandler } from 'h3'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { createPool } from '../../server/lib/db'
import { createMemoryMailer } from '../../server/lib/mailer'
import { CompanyLookupError, type CompanyRecord, type CompanyRegistry } from '../../server/lib/onboarding/company-registry'
import { createFakeESignProvider } from '../../server/lib/onboarding/esign'
import type { ForeignRegistry } from '../../server/lib/onboarding/foreign-registry'
import {
  createOnboardingContractHandler,
  createOnboardingGetHandler,
  createOnboardingListHandler,
  createOnboardingReviewHandler,
  createOnboardingReviewListHandler,
  createOnboardingStartHandler,
  createOnboardingUsageHandler,
} from '../../server/lib/onboarding/handlers'
import { createOnboardingService, type OnboardingService } from '../../server/lib/onboarding/service'
import { migrate } from '../../server/scripts/migrate'
import { normalizeForeignId } from '../../shared/foreign-company'
import { BASE_URL, Client, type WebHandler } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Onf-${randomBytes(9).toString('base64url')}!7`
const SIREN = '552032534'

let pool: pg.Pool
let auth: Auth
/** Contrat hors France fermé (défaut). */
let closed: WebHandler
/** Contrat hors France ouvert. */
let open: WebHandler
const audit = createMemoryAuditSink()
const esign = createFakeESignProvider()
const users: Record<string, string> = {}
const email = (key: string) => `${key}-${RUN}@onboarding-foreign.example`
let savedJwks: unknown[] = []

const registry: CompanyRegistry = {
  async lookup(input) {
    return { siren: input.replace(/\s/g, ''), siret: null, name: `Structure FR ${RUN}`, legalCategory: '5710', activityCode: '62.02A', address: '1 RUE DE PARIS', postalCode: '75001', city: 'PARIS', partialDiffusion: false }
  },
}

/** Fournisseurs simulés : VIES allumé (UE), Companies House allumé (GB). Le numéro décide de la réponse. */
const foreignCalls: string[] = []
const foreign: ForeignRegistry = {
  providerFor: (country) => (country === 'GB' ? 'companies_house' : ['DE', 'IT', 'BE'].includes(country) ? 'vies' : null),
  async lookup(country, number) {
    foreignCalls.push(`${country}:${number}`)
    const id = normalizeForeignId(country, number)
    if (!id) throw new CompanyLookupError('INVALID_NUMBER', 'invalide')
    if (id.startsWith('404')) throw new CompanyLookupError('NOT_FOUND', 'inconnu')
    if (id.startsWith('503')) throw new CompanyLookupError('UNAVAILABLE', 'panne')
    if (id.startsWith('400')) throw new CompanyLookupError('INVALID_NUMBER', 'refusé par VIES')
    if (country === 'GB' && id === 'SC000001') throw new CompanyLookupError('INACTIVE', 'dissolved')
    const record: CompanyRecord = {
      siren: '',
      siret: null,
      name: id.startsWith('777') ? '' : `${country} GmbH ${RUN}`,
      legalCategory: null,
      activityCode: null,
      address: 'Hauptstrasse 1, 10115 Berlin',
      postalCode: null,
      city: null,
      partialDiffusion: false,
      country,
      idKind: country === 'GB' ? 'gb_company' : 'vat',
      companyId: id,
      source: country === 'GB' ? 'companies_house' : 'vies',
    }
    return record
  },
}

async function ensureUser(key: string, role = 'user'): Promise<string> {
  const ctx = await auth.$context
  const created = await ctx.internalAdapter.createUser({ email: email(key), name: key, emailVerified: true, role }, { method: 'admin' })
  await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
  return created.id
}

async function signedIn(key: string): Promise<Client> {
  const client = new Client(auth)
  await client.signIn(email(key), PASSWORD)
  return client
}

const signer = { firstName: 'Hans', lastName: 'Müller', email: 'hans.muller@onboarding-foreign.example', title: 'Geschäftsführer' }
const declaredUs = { name: `Acme Inc ${RUN}`, number: 'DE-7654321', address: '1 Market St', postalCode: '19801', city: 'Wilmington, Delaware' }

const code = (res: { json: any }) => res.json?.data?.code as string | undefined

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  savedJwks = (await pool.query(`select * from "jwks"`)).rows
  await pool.query(`delete from "jwks"`)
  const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
  auth = createAuth({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })
  const make = (foreignContractEnabled: boolean): OnboardingService =>
    createOnboardingService({ pool, audit, registry, foreignRegistry: foreign, foreignContractEnabled, esign, createOrganization: (body) => auth.api.createOrganization({ body }), serviceUrl: BASE_URL })
  const mount = (service: OnboardingService, contract: boolean): WebHandler => {
    const deps = { auth: () => auth, service: () => service, foreign: () => ({ vies: true, companiesHouse: true, contract }) }
    const router = createRouter()
    router.get('/api/console/onboarding', createOnboardingListHandler(deps))
    router.post('/api/console/onboarding', createOnboardingStartHandler(deps))
    router.get('/api/console/onboarding/:id', createOnboardingGetHandler(deps))
    router.post('/api/console/onboarding/:id/usage', createOnboardingUsageHandler(deps))
    router.post('/api/console/onboarding/:id/contract', createOnboardingContractHandler(deps))
    router.get('/api/console/onboarding-reviews', createOnboardingReviewListHandler(deps))
    router.post('/api/console/onboarding-reviews/:id', createOnboardingReviewHandler(deps))
    const app = createApp()
    app.use(router)
    const web = toWebHandler(app)
    return (request) => web(request)
  }
  closed = mount(make(false), false)
  open = mount(make(true), true)
  for (const key of ['fr', 'de', 'noname', 'us', 'rejected', 'uk', 'user']) users[key] = await ensureUser(key)
  users.admin = await ensureUser('admin', 'admin')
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

describe('onboarding hors de France', () => {
  it('France inchangée : sans pays, fiche du registre français, vérifiée, sans appel aux fournisseurs étrangers', async () => {
    const client = await signedIn('fr')
    const before = foreignCalls.length
    const started = await client.send(closed, 'POST', '/api/console/onboarding', { number: SIREN, locale: 'fr' })
    expect(started.status, JSON.stringify(started.json)).toBe(201)
    expect(started.json).toMatchObject({ status: 'draft', country: 'FR', verification: 'verified', reviewNote: null, company: { siren: SIREN } })
    expect(started.json.company.country).toBeUndefined()
    expect(foreignCalls.length).toBe(before)
    const row = await pool.query(`select "country", "verification", "companyId" from "structureOnboarding" where "id" = $1`, [started.json.id])
    expect(row.rows[0]).toEqual({ country: null, verification: null, companyId: null })
    // L'écran apprend quels fournisseurs sont actifs, jamais une clé.
    const list = await client.send(closed, 'GET', '/api/console/onboarding')
    expect(list.json.foreign).toEqual({ vies: true, companiesHouse: true, contract: false })
  })

  it('département d’outre-mer : parcours de la France (SIREN)', async () => {
    const client = await signedIn('fr')
    const started = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'RE', number: SIREN, locale: 'fr' })
    expect(started.status, JSON.stringify(started.json)).toBe(201)
    expect(started.json).toMatchObject({ country: 'FR', verification: 'verified', company: { siren: SIREN } })
  })

  it('pays inconnu : 400', async () => {
    const client = await signedIn('user')
    for (const country of ['ZZ', 'XX', 'fr-FR', 'EU']) {
      const res = await client.send(closed, 'POST', '/api/console/onboarding', { country, number: '123', locale: 'fr' })
      expect([res.status, code(res)], country).toEqual([400, 'COMPANY_COUNTRY_INVALID'])
    }
  })

  it('UE vérifiée par VIES : contrat fermé hors France, puis envoyé, signé, organisation avec pays et identifiant', async () => {
    const client = await signedIn('de')
    const started = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'DE', number: 'DE 123 456 789', locale: 'en' })
    expect(started.status, JSON.stringify(started.json)).toBe(201)
    expect(started.json).toMatchObject({ country: 'DE', verification: 'verified', company: { name: `DE GmbH ${RUN}`, country: 'DE', idKind: 'vat', companyId: '123456789', source: 'vies' } })
    const id = started.json.id as string
    expect((await client.send(closed, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'internal' })).status).toBe(200)
    const requestsBefore = esign.requests.size
    const refused = await client.send(closed, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'en' })
    expect([refused.status, code(refused)]).toEqual([409, 'FOREIGN_CONTRACT_DISABLED'])
    expect(esign.requests.size).toBe(requestsBefore)

    const sent = await client.send(open, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'en' })
    expect([sent.status, sent.json.status]).toEqual([200, 'signing'])
    const requestId = [...esign.requests.keys()].at(-1) as string
    esign.settle(requestId, 'signed')
    const done = await client.send(open, 'GET', `/api/console/onboarding/${id}`)
    expect(done.json.status).toBe('completed')
    const org = await pool.query<{ metadata: string }>(`select "metadata" from "organization" where "id" = $1`, [done.json.organizationId])
    expect(JSON.parse(org.rows[0]?.metadata ?? '{}')).toMatchObject({ rmm: { kind: 'client', usage: 'internal', onboarding: id, siren: '', country: 'DE', companyId: '123456789' } })
    const archive = await pool.query(`select "country", "companyId", "siren" from "structureContractArchive" where "onboardingId" = $1`, [id])
    expect(archive.rows[0]).toEqual({ country: 'DE', companyId: '123456789', siren: '' })
  })

  it('VIES sans raison sociale : la structure la déclare, à vérifier (no_name) ; numéro inconnu : not_found', async () => {
    const client = await signedIn('noname')
    const auto = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'IT', number: 'IT77712345678', locale: 'fr' })
    expect([auto.status, code(auto)]).toEqual([422, 'COMPANY_NEEDS_DECLARATION'])
    const declared = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'IT', declared: { name: 'Rossi Srl', number: 'IT77712345678', address: 'Via Roma 1', postalCode: '00100', city: 'Roma' }, locale: 'fr' })
    expect(declared.status, JSON.stringify(declared.json)).toBe(201)
    expect(declared.json).toMatchObject({ verification: 'pending_review', company: { name: 'Rossi Srl', source: 'declared', autoCheck: 'no_name', companyId: '77712345678' } })
    const unknown = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'BE', declared: { name: 'Dupont SA', number: 'BE4041234567', address: 'Rue Haute 1', city: 'Bruxelles' }, locale: 'fr' })
    expect(unknown.json).toMatchObject({ verification: 'pending_review', company: { autoCheck: 'not_found' } })
    const down = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'BE', declared: { name: 'Dupont SA', number: 'BE5031234567', address: 'Rue Haute 1', city: 'Bruxelles' }, locale: 'fr' })
    expect(down.json).toMatchObject({ verification: 'pending_review', company: { autoCheck: 'unavailable' } })
    // Numéro refusé par le fournisseur : la déclaration reste possible.
    const refusedByProvider = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'BE', declared: { name: 'Dupont SA', number: 'BE4001234567', address: 'Rue Haute 1', city: 'Bruxelles' }, locale: 'fr' })
    expect(refusedByProvider.json).toMatchObject({ verification: 'pending_review', company: { autoCheck: 'not_found' } })
    // Entreprise sans numéro de TVA : déclarée avec son immatriculation, sans appel au fournisseur.
    const calls = foreignCalls.length
    const noVat = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'DE', declared: { name: 'Klein GmbH', number: 'HRB 12345/B', address: 'Hauptstr. 2', city: 'Berlin' }, locale: 'fr' })
    expect(noVat.json).toMatchObject({ verification: 'pending_review', company: { idKind: 'registration', companyId: 'HRB 12345/B', autoCheck: 'other_id' } })
    expect(foreignCalls.length).toBe(calls)
    // Déclaration incomplète ou piégée : refusée.
    const bad = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'BE', declared: { name: '<script>', number: 'BE4041234567', address: '', city: 'Bruxelles' }, locale: 'fr' })
    expect([bad.status, code(bad)]).toEqual([400, 'INVALID_INPUT'])
  })

  it('Royaume-Uni : entreprise dissoute refusée, même déclarée', async () => {
    const client = await signedIn('uk')
    for (const body of [{ country: 'GB', number: 'SC000001' }, { country: 'GB', declared: { name: 'Old Ltd', number: 'SC000001', address: '1 High St', city: 'Edinburgh' } }]) {
      const res = await client.send(closed, 'POST', '/api/console/onboarding', { ...body, locale: 'en' })
      expect([res.status, code(res)]).toEqual([422, 'COMPANY_INACTIVE'])
    }
    const ok = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'GB', number: '6', locale: 'en' })
    expect(ok.json).toMatchObject({ verification: 'verified', company: { companyId: '00000006', source: 'companies_house' } })
    // Numéro britannique d'une forme non prévue : déclarable, non vérifié automatiquement.
    const odd = await client.send(closed, 'POST', '/api/console/onboarding', { country: 'GB', declared: { name: 'Odd LP', number: 'LP001234X', address: '1 High St', city: 'London' }, locale: 'en' })
    expect(odd.json).toMatchObject({ verification: 'pending_review', company: { idKind: 'registration', autoCheck: 'other_id' } })
  })

  it('États-Unis déclarés : à vérifier, contrat refusé ; revue interdite au non-administrateur et à l’auteur ; approuvée par l’administrateur', async () => {
    const client = await signedIn('us')
    const started = await client.send(open, 'POST', '/api/console/onboarding', { country: 'US', declared: declaredUs, locale: 'en' })
    expect(started.status, JSON.stringify(started.json)).toBe(201)
    expect(started.json).toMatchObject({ country: 'US', verification: 'pending_review', company: { name: declaredUs.name, idKind: 'registration', companyId: 'DE-7654321', source: 'declared', autoCheck: 'none' } })
    const id = started.json.id as string
    expect((await client.send(open, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'msp' })).status).toBe(200)
    const pending = await client.send(open, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'en' })
    expect([pending.status, code(pending)]).toEqual([409, 'VERIFICATION_PENDING'])

    // Non-administrateur : 403 sur la liste et la décision ; rien ne change.
    expect((await client.send(open, 'GET', '/api/console/onboarding-reviews')).status).toBe(403)
    expect((await client.send(open, 'POST', `/api/console/onboarding-reviews/${id}`, { decision: 'approve' })).status).toBe(403)

    const admin = await signedIn('admin')
    const list = await admin.send(open, 'GET', '/api/console/onboarding-reviews')
    expect(list.status).toBe(200)
    const item = (list.json.reviews as { id: string; userEmail: string; company: CompanyRecord; country: string }[]).find((r) => r.id === id)
    expect(item).toMatchObject({ country: 'US', userEmail: email('us'), company: { name: declaredUs.name } })
    // Ni contrat ni signataire dans la revue.
    expect(JSON.stringify(list.json)).not.toContain('signer')

    // L'administrateur ne revoit pas sa propre déclaration.
    const own = await admin.send(open, 'POST', '/api/console/onboarding', { country: 'US', declared: { ...declaredUs, name: `Admin Corp ${RUN}` }, locale: 'en' })
    const self = await admin.send(open, 'POST', `/api/console/onboarding-reviews/${own.json.id}`, { decision: 'approve' })
    expect([self.status, code(self)]).toEqual([403, 'SELF_REVIEW'])

    const approved = await admin.send(open, 'POST', `/api/console/onboarding-reviews/${id}`, { decision: 'approve' })
    expect(approved.status, JSON.stringify(approved.json)).toBe(200)
    const again = await admin.send(open, 'POST', `/api/console/onboarding-reviews/${id}`, { decision: 'reject', note: 'trop tard' })
    expect(again.status).toBe(404)
    const view = await client.send(open, 'GET', `/api/console/onboarding/${id}`)
    expect(view.json).toMatchObject({ verification: 'verified', reviewNote: null })
    expect(view.json.reviewedAt).toBeTruthy()
    const entry = audit.entries.find((e) => e.action === 'onboarding.review' && e.target.id === id)
    expect(entry).toMatchObject({ result: 'success', actor: { userId: users.admin }, details: { decision: 'approve', country: 'US', declaredBy: users.us } })
    const sent = await client.send(open, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'en' })
    expect([sent.status, sent.json.status]).toEqual([200, 'signing'])
  })

  it('refus motivé : motif obligatoire, montré à la structure, contrat refusé', async () => {
    const client = await signedIn('rejected')
    const started = await client.send(open, 'POST', '/api/console/onboarding', { country: 'CH', declared: { ...declaredUs, number: 'CHE-123.456.789', name: `Swiss AG ${RUN}` }, locale: 'fr' })
    expect(started.json).toMatchObject({ verification: 'pending_review', company: { autoCheck: 'none' } })
    const id = started.json.id as string
    const admin = await signedIn('admin')
    const noNote = await admin.send(open, 'POST', `/api/console/onboarding-reviews/${id}`, { decision: 'reject' })
    expect([noNote.status, code(noNote)]).toEqual([400, 'INVALID_INPUT'])
    const rejected = await admin.send(open, 'POST', `/api/console/onboarding-reviews/${id}`, { decision: 'reject', note: 'Extrait du registre illisible' })
    expect(rejected.status).toBe(200)
    expect((await client.send(open, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'internal' })).status).toBe(200)
    const view = await client.send(open, 'GET', `/api/console/onboarding/${id}`)
    expect(view.json).toMatchObject({ verification: 'rejected', reviewNote: 'Extrait du registre illisible' })
    const refused = await client.send(open, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([refused.status, code(refused)]).toEqual([409, 'VERIFICATION_REJECTED'])
  })
})
