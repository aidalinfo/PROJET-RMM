// Inscription libre (ADR 0035, lot L3) sur PostgreSQL réel : fermée par défaut ; aucun compte avant l'ouverture du
// lien ; mot de passe, organisation et accords donnés par la personne elle-même ; réponses uniformes ; plafonds ;
// échec simulé entre la ligne de facturation et l'organisation (§ 5) ; entretien ; conservation.
import { createHash, createHmac, randomBytes, randomUUID } from 'node:crypto'

import { createApp, createRouter, toWebHandler } from 'h3'
import pg from 'pg'
import { afterAll, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { ALTCHA_TTL_MS, createUsedChallenges, verifyAltchaPayload } from '../../server/lib/altcha'
import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, sendPasswordResetLink, type Auth } from '../../server/lib/auth'
import { endContract, runConsoleRetention, type RetentionConfig } from '../../server/lib/conservation'
import { findPendingInvitation } from '../../server/lib/console-queries'
import { AUTH_SCHEMA, createPool } from '../../server/lib/db'
import { createMemoryMailer, type Mailer } from '../../server/lib/mailer'
import type { SignupConfig } from '../../server/lib/signup/config'
import {
  createSignupChallengeHandler,
  createSignupCompleteHandler,
  createSignupInfoHandler,
  createSignupOrganizationHandler,
  createSignupOrganizationInfoHandler,
  createSignupRequestHandler,
} from '../../server/lib/signup/handlers'
import { createPublicMailGate, PUBLIC_MAIL_LIMITS, publicMailKey } from '../../server/lib/signup/mail-limit'
import { LEGAL_ACCEPTANCE_TABLE } from '../../server/lib/signup/schema'
import { createSignupService, occupiedTrials, reservedOrganizationId, runSignupMaintenance, type NewsletterContact, type SignupRuntime, type SignupServiceDeps } from '../../server/lib/signup/service'
import { migrate } from '../../server/scripts/migrate'
import { legalDocumentLinks } from '../../shared/legal-links'
import { BASE_URL, Client, type WebHandler } from './helpers'
import { applyRmmMigrations } from './rmm-migrations'

const RUN = randomBytes(4).toString('hex')
const DOMAIN = `inscription-${RUN}.example`
const PASSWORD = `Libre-${randomBytes(9).toString('base64url')}!3`
const KEY = randomBytes(32).toString('hex')
const SECRET = randomBytes(32).toString('base64url')
const VERSIONS = { cgu: 'cgu-1', cgv: 'cgv-2', privacy: 'privacy-3', dpa: 'dpa-4' }
const RETENTION: RetentionConfig = { historyDays: 365, contractPurgeDays: 30, dryRun: false }
const PUBLIC = '/api/public/signup'
const MINE = '/api/console/signup'

let pool: pg.Pool
let dataPool: pg.Pool
let auth: Auth
let web: WebHandler
let savedJwks: unknown[] = []
const mailer = createMemoryMailer()
const audit = createMemoryAuditSink()
const subscribed: NewsletterContact[] = []
const config: SignupConfig = { altchaKey: KEY, legalVersions: VERSIONS, legalUrls: legalDocumentLinks('https://pages.example.test')!, maxPerIpPerDay: 1000, maxPerDay: 1000, maxTrialOrgs: 1000, blockedDomains: ['jetable.example'] }
const used = createUsedChallenges()
const runtime: SignupRuntime = {
  config,
  verifyAltcha: (payload) => verifyAltchaPayload(payload, KEY, used, Date.now(), 'signup'),
  subscribeNewsletter: async (contact) => void subscribed.push(contact),
}

/** Solution d'un défi signé par l'instance, au nombre connu d'avance. */
function solution(ttlMs = ALTCHA_TTL_MS): string {
  const salt = `${randomBytes(12).toString('hex')}?expires=${Math.floor((Date.now() + ttlMs) / 1000)}&use=signup&`
  const challenge = createHash('sha256').update(`${salt}7`).digest('hex')
  const signature = createHmac('sha256', KEY).update(challenge).digest('hex')
  return Buffer.from(JSON.stringify({ algorithm: 'SHA-256', challenge, number: 7, salt, signature })).toString('base64')
}

function authWith(over: { mailer?: Mailer; open?: boolean } = {}): Auth {
  const base = { baseUrl: BASE_URL, secret: SECRET, jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
  return createAuth({ config: base, pool, dataPool, mailer: over.mailer ?? mailer, audit, publicMail: over.open === false ? null : createPublicMailGate(pool, SECRET) })
}

/** Routes de l'inscription, avec les mêmes fabriques que `server/api/**`. */
function mount(over: Partial<SignupServiceDeps> = {}, open = true): WebHandler {
  const service = createSignupService({
    pool,
    dataPool,
    audit,
    mailer,
    publicMail: createPublicMailGate(pool, SECRET),
    baseUrl: BASE_URL,
    hashPassword: async (password) => (await auth.$context).password.hash(password),
    runtime,
    ...over,
  })
  const deps = { service: () => (open ? service : null), baseUrl: () => BASE_URL, auth: () => auth }
  const router = createRouter()
  router.get(PUBLIC, createSignupInfoHandler(deps))
  router.get(`${PUBLIC}/challenge`, createSignupChallengeHandler(deps))
  router.post(PUBLIC, createSignupRequestHandler(deps))
  router.post(`${PUBLIC}/complete`, createSignupCompleteHandler(deps))
  router.get(MINE, createSignupOrganizationInfoHandler(deps))
  router.post(MINE, createSignupOrganizationHandler(deps))
  return toWebHandler(createApp().use(router)) as WebHandler
}

const email = (key: string) => `${key}@${DOMAIN}`
const mailsTo = (key: string) => mailer.sent.filter((m) => m.to === email(key))
const codeOf = (res: { status: number; json: any }) => [res.status, res.json?.data?.code]
const userOf = async (key: string) => (await pool.query<{ id: string; name: string; emailVerified: boolean; signupAt: Date | null; role: string }>(`select "id", "name", "emailVerified", "signupAt", "role" from "user" where "email" = $1`, [email(key)])).rows[0]
const orgsOf = async (key: string) =>
  (await pool.query<{ id: string; name: string; slug: string; metadata: string; role: string }>(
    `select o."id", o."name", o."slug", o."metadata", m."role" from "organization" o join "member" m on m."organizationId" = o."id" join "user" u on u."id" = m."userId" where u."email" = $1`,
    [email(key)],
  )).rows
const billingOf = async (id: string) => (await dataPool.query<{ status: string; updated_by: string }>(`select status, updated_by from rmm.organization_billing where organization_id = $1`, [id])).rows[0]
const proofsOf = async (id: string) => (await pool.query(`select "acceptedBy", "document", "version", "acceptedAt", "ip", "retainUntil" from "legalAcceptance" where "acceptedFor" = $1`, [id])).rows

/** Étape 1 : demande d'un lien. */
async function ask(key: string, over: Record<string, unknown> = {}, handler = web, client = new Client(auth)) {
  return { client, res: await client.send(handler, 'POST', PUBLIC, { email: email(key), altcha: solution(), ...over }) }
}
const tokensOf = (key: string) => mailsTo(key).flatMap((m) => /\/inscription#jeton=([\w-]+)/.exec(m.text)?.[1] ?? [])
/** Jeton du dernier lien reçu (l'envoi n'est pas attendu par la réponse). */
async function tokenFor(key: string): Promise<string> {
  await vi.waitFor(() => expect(tokensOf(key).length).toBeGreaterThan(0))
  return tokensOf(key).at(-1)!
}
const complete = (client: Client, token: string, over: Record<string, unknown> = {}, handler = web) => client.send(handler, 'POST', `${PUBLIC}/complete`, { token, name: 'Camille Martin', password: PASSWORD, ...over })
/** Étapes 1 et 2, puis connexion : compte sans organisation. */
async function register(key: string): Promise<Client> {
  const { client, res } = await ask(key)
  expect(res.status, JSON.stringify(res.json)).toBe(200)
  expect((await complete(client, await tokenFor(key))).status).toBe(200)
  await client.signIn(email(key), PASSWORD)
  return client
}
const organization = (key: string, over: Record<string, unknown> = {}) => ({ organizationName: `Atelier ${key}`, country: 'FR', consents: { terms: true, privacy: true, newsletter: false }, ...over })
/** Les trois étapes. */
async function join(key: string, over: Record<string, unknown> = {}): Promise<Client> {
  const client = await register(key)
  const res = await client.send(web, 'POST', MINE, organization(key, over))
  expect(res.status, JSON.stringify(res.json)).toBe(200)
  return client
}
/** Les courriels déjà partis vers cette adresse ont `minutes` de plus. */
const ageMails = (key: string, minutes: number) => pool.query(`update "signupLedger" set "createdAt" = "createdAt" - make_interval(mins => $2) where "kind" = 'mail' and "key" = $1`, [publicMailKey(SECRET, email(key)), minutes])

/** Pool dont les requêtes qui contiennent `sql` échouent tant que `state.failing` est vrai. */
function faulty(target: pg.Pool, sql: string, state: { failing: boolean }): pg.Pool {
  const guard = <T extends object>(object: T): T =>
    new Proxy(object, {
      get(o, key) {
        const value = Reflect.get(o, key, o) as unknown
        if (typeof value !== 'function') return value
        if (key === 'query') {
          return (...args: unknown[]) => {
            const text = typeof args[0] === 'string' ? args[0] : ''
            if (state.failing && text.includes(sql)) return Promise.reject(new Error('panne simulée'))
            return (value as (...a: unknown[]) => unknown).apply(o, args)
          }
        }
        if (key === 'connect' && o === (target as unknown)) {
          return async (...args: unknown[]) => (args.length ? (value as (...a: unknown[]) => unknown).apply(o, args) : guard((await (value as () => Promise<object>).call(o)) as object))
        }
        return (value as (...a: unknown[]) => unknown).bind(o)
      },
    })
  return guard(target)
}

/** Pool qui note chaque requête, y compris celles de ses connexions. */
function recording(target: pg.Pool, log: string[]): pg.Pool {
  const wrap = <T extends object>(object: T): T =>
    new Proxy(object, {
      get(o, key) {
        const value = Reflect.get(o, key, o) as unknown
        if (typeof value !== 'function') return value
        if (key === 'query') {
          return (...args: unknown[]) => {
            log.push(String(args[0]))
            return (value as (...a: unknown[]) => unknown).apply(o, args)
          }
        }
        if (key === 'connect' && o === (target as unknown)) return async () => wrap((await (value as () => Promise<object>).call(o)) as object)
        return (value as (...a: unknown[]) => unknown).bind(o)
      },
    })
  return wrap(target)
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 6)
  dataPool = new pg.Pool({ connectionString: url, max: 3 })
  await applyRmmMigrations(dataPool)
  // Clé laissée par une autre suite, chiffrée avec un autre secret : elle ferait échouer `/get-session`.
  savedJwks = (await pool.query('select * from "jwks"')).rows
  await pool.query('delete from "jwks"')
  auth = authWith()
  web = mount()
})

beforeEach(() => {
  Object.assign(config, { maxPerIpPerDay: 1000, maxPerDay: 1000, maxTrialOrgs: 1000 })
})

afterAll(async () => {
  if (!pool) return
  const users = (await pool.query<{ id: string }>(`select "id" from "user" where "email" like $1`, [`%@${DOMAIN}`])).rows.map((r) => r.id)
  const orgs = users.map(reservedOrganizationId)
  await pool.query(`delete from "signupLedger"`)
  await pool.query(`delete from "signupPending"`)
  await pool.query(`delete from "legalAcceptance" where "version" = any($1)`, [Object.values(VERSIONS)])
  await pool.query(`delete from "invitation" where "organizationId" = any($1)`, [orgs])
  await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [orgs, users])
  await pool.query(`delete from "organization" where "id" = any($1)`, [orgs])
  await pool.query(`delete from "session" where "userId" = any($1)`, [users])
  await pool.query(`delete from "account" where "userId" = any($1)`, [users])
  await pool.query(`delete from "user" where "id" = any($1)`, [users])
  await dataPool.query(`delete from rmm.device_usage_daily where organization_id in (select organization_id from rmm.organization_billing where updated_by = 'system:signup')`)
  await dataPool.query(`delete from rmm.machines where organization_id = any($1)`, [orgs])
  await dataPool.query(`delete from rmm.machine_groups where organization_id = any($1) or organization_id in (select organization_id from rmm.organization_billing where updated_by = 'system:signup')`, [orgs])
  await dataPool.query(`delete from rmm.organization_contracts where organization_id = any($1)`, [orgs])
  await dataPool.query(`delete from rmm.organization_billing where updated_by = 'system:signup'`)
  await pool.query('delete from "jwks"')
  await pool.query(`insert into "jwks" select * from json_populate_recordset(null::"jwks", $1::json)`, [JSON.stringify(savedJwks)])
  await pool.end()
  await dataPool.end()
})

describe('fermée (défaut)', () => {
  it('toutes les routes répondent 404, sans courriel', async () => {
    const shut = mount({}, false)
    const client = await register('fermeture')
    const calls: ['GET' | 'POST', string][] = [['GET', PUBLIC], ['GET', `${PUBLIC}/challenge`], ['POST', PUBLIC], ['POST', `${PUBLIC}/complete`], ['GET', MINE], ['POST', MINE]]
    for (const [method, path] of calls) {
      const res = await client.send(shut, method, path, method === 'POST' ? { email: email('ferme'), altcha: solution(), ...organization('ferme') } : undefined)
      expect(res.status, `${method} ${path}`).toBe(404)
    }
    expect(mailsTo('ferme')).toEqual([])
    expect(await orgsOf('fermeture')).toEqual([])
  })
  it('ouverte : documents et défi, sans plafond ni version', async () => {
    const client = new Client(auth)
    expect((await client.send(web, 'GET', PUBLIC)).json).toEqual({ documents: config.legalUrls, newsletter: true })
    const challenge = await client.send(web, 'GET', `${PUBLIC}/challenge`)
    expect([challenge.status, challenge.json.algorithm]).toEqual([200, 'SHA-256'])
  })
  it('ouverte ou non, l’inscription de Better Auth exige toujours une invitation', async () => {
    for (const instance of [auth, authWith({ open: false })]) {
      const res = await new Client(instance).post('/sign-up/email', { name: 'Camille', email: email('direct'), password: PASSWORD, altcha: solution(), consents: { terms: true, privacy: true } })
      expect([res.status, res.json.code]).toEqual([403, 'SIGN_UP_REQUIRES_INVITATION'])
    }
    expect(await userOf('direct')).toBeUndefined()
  })
})

describe('demande d’un lien', () => {
  it('sans solution ALTCHA, périmée ou déjà utilisée : refus ; adresse refusée : le défi reste utilisable', async () => {
    const once = solution()
    expect(codeOf((await ask('x', { email: 'a@jetable.example', altcha: once })).res)).toEqual([400, 'SIGN_UP_EMAIL_REFUSED'])
    expect((await ask('x', { email: 'sans-arobase', altcha: once })).res.json.data).toEqual({ code: 'SIGN_UP_INVALID', field: 'email' })
    expect((await ask('altcha-ok', { altcha: once })).res.status).toBe(200)
    for (const altcha of [undefined, 'x', solution(-1000), once]) expect(codeOf((await ask('altcha-ko', { altcha })).res)).toEqual([400, 'SIGN_UP_CAPTCHA_FAILED'])
    expect(mailsTo('altcha-ko')).toEqual([])
  })
  it('autre origine, ou sans origine : refus', async () => {
    for (const origin of ['https://ailleurs.example', null]) {
      const res = await web(new Request(`${BASE_URL}${PUBLIC}`, { method: 'POST', headers: { 'content-type': 'application/json', ...(origin ? { origin } : {}) }, body: JSON.stringify({ email: email('origine'), altcha: solution() }) }))
      expect(res.status).toBe(403)
    }
  })
  it('ne crée aucun compte ; tout autre champ du corps reste sans effet', async () => {
    const { client, res } = await ask('attente', { name: 'Autre Nom', password: PASSWORD, organizationName: 'Autre', emailVerified: true, consents: { terms: true, privacy: true } })
    expect([res.status, res.json]).toEqual([200, { status: true }])
    const token = await tokenFor('attente')
    expect(await userOf('attente')).toBeUndefined()
    const stored = (await pool.query(`select * from "signupPending" where "email" = $1`, [email('attente')])).rows
    expect(stored).toHaveLength(1)
    expect(Object.keys(stored[0]).sort()).toEqual(['createdAt', 'email', 'expiresAt', 'id', 'tokenHash'])
    expect(JSON.stringify(stored)).not.toContain(token)
    expect(mailsTo('attente')[0]!.text).not.toContain('Autre')
    expect((await client.post('/sign-in/email', { email: email('attente'), password: PASSWORD })).status).toBe(401)
  })
})

describe('compte créé depuis le lien reçu', () => {
  it('le mot de passe et le nom sont ceux choisis depuis le lien, l’adresse est vérifiée', async () => {
    const chosen = `${PASSWORD}-choisi`
    const { client } = await ask('choix', { password: PASSWORD, name: 'Autre Nom' })
    const token = await tokenFor('choix')
    // Ouvrir le lien (une lecture) ne change rien : le jeton n'est même pas envoyé au serveur.
    expect(new URL(`${BASE_URL}/inscription#jeton=${token}`).search).toBe('')
    const done = await complete(client, token, { name: 'Dominique Petit', password: chosen })
    expect([done.status, done.json]).toEqual([200, { email: email('choix') }])
    expect(done.headers.getSetCookie()).toEqual([])
    expect(await userOf('choix')).toMatchObject({ name: 'Dominique Petit', emailVerified: true, role: 'user' })
    expect((await client.post('/sign-in/email', { email: email('choix'), password: PASSWORD })).status).toBe(401)
    await client.signIn(email('choix'), chosen)
    const session = (await client.get('/get-session')).json
    expect(session.session.activeOrganizationId ?? null).toBeNull()
    expect(JSON.stringify(session)).not.toMatch(/signup/i)
    expect(audit.entries.filter((e) => e.action === 'auth.sign-up' && e.target.id === session.user.id)).toHaveLength(1)
  })
  it('mot de passe : mêmes bornes que la réinitialisation', async () => {
    const { client } = await ask('bornes')
    const token = await tokenFor('bornes')
    for (const [length, accepted] of [[11, false], [129, false], [12, true], [128, true]] as const) {
      const password = 'a'.repeat(length)
      // Jeton inconnu : un mot de passe dans les bornes n'est refusé que pour le jeton.
      const reset = await client.post('/reset-password', { token: 'inconnu', newPassword: password })
      const created = await complete(client, randomBytes(32).toString('base64url'), { password })
      expect([reset.json.code === 'INVALID_TOKEN', created.json.data.code === 'SIGN_UP_LINK_INVALID'], String(length)).toEqual([accepted, accepted])
    }
    expect((await complete(client, token, { password: 'a'.repeat(12) })).status).toBe(200)
  })
  it('nom ou mot de passe refusé : le lien reste utilisable, puis ne sert qu’une fois', async () => {
    const { client } = await ask('usage')
    const token = await tokenFor('usage')
    expect((await complete(client, token, { password: 'court' })).json.data).toEqual({ code: 'SIGN_UP_INVALID', field: 'password' })
    expect((await complete(client, token, { name: '<b>' })).json.data).toEqual({ code: 'SIGN_UP_INVALID', field: 'name' })
    const both = await Promise.all([complete(client, token), complete(client, token)])
    expect(both.map((r) => r.status).sort()).toEqual([200, 400])
    expect(codeOf(await complete(client, token, { password: `${PASSWORD}-bis` }))).toEqual([400, 'SIGN_UP_LINK_INVALID'])
    await client.signIn(email('usage'), PASSWORD)
  })
  it('lien inconnu, mal formé ou expiré : refus, aucun compte', async () => {
    const { client } = await ask('expire')
    const token = await tokenFor('expire')
    await pool.query(`update "signupPending" set "expiresAt" = now() - interval '1 second' where "email" = $1`, [email('expire')])
    for (const value of [token, randomBytes(32).toString('base64url'), 'x', undefined]) expect(codeOf(await complete(client, value as string))).toEqual([400, 'SIGN_UP_LINK_INVALID'])
    expect(await userOf('expire')).toBeUndefined()
  })
})

describe('organisation et accords', () => {
  it('compte sans organisation : ni la connexion ni l’entretien n’en créent, ni accord', async () => {
    const client = await register('patience')
    const id = reservedOrganizationId((await userOf('patience'))!.id)
    await pool.query(`update "user" set "signupAt" = now() - interval '30 days' where "email" = $1`, [email('patience')])
    await runSignupMaintenance({ pool, dataPool, audit })
    await client.signIn(email('patience'), PASSWORD)
    expect(await orgsOf('patience')).toEqual([])
    expect(await billingOf(id)).toBeUndefined()
    expect(await proofsOf(id)).toEqual([])
    expect((await client.send(web, 'GET', MINE)).json).toEqual({ documents: config.legalUrls, newsletter: true })
  })
  it('chaque accord est exigé de la personne connectée ; sans session : 401', async () => {
    const client = await register('accord')
    for (const consents of [undefined, { terms: true }, { privacy: true }, { terms: 1, privacy: 1 }]) {
      expect(codeOf(await client.send(web, 'POST', MINE, organization('accord', { consents })))).toEqual([400, 'SIGN_UP_CONSENT_REQUIRED'])
    }
    expect((await client.send(web, 'POST', MINE, organization('accord', { country: 'XX' }))).json.data).toEqual({ code: 'SIGN_UP_INVALID', field: 'country' })
    expect((await new Client(auth).send(web, 'POST', MINE, organization('accord'))).status).toBe(401)
    expect(await orgsOf('accord')).toEqual([])
  })
  it('confirmée : organisation, propriétaire, essai, groupe, preuve datée, audit, nouvelles', async () => {
    const before = Date.now()
    const client = await join('ouverte', { organizationName: 'Atelier Été', consents: { terms: true, privacy: true, newsletter: true } })
    const orgs = await orgsOf('ouverte')
    expect(orgs).toHaveLength(1)
    const org = orgs[0]!
    expect(org).toMatchObject({ name: 'Atelier Été', role: 'owner' })
    expect(org.slug).toMatch(/^atelier-ete-[0-9a-f]{8}$/)
    expect(JSON.parse(org.metadata)).toEqual({ rmm: { kind: 'client', origin: 'self_service', country: 'FR' } })
    expect(await billingOf(org.id)).toEqual({ status: 'trial', updated_by: 'system:signup' })
    const groups = await dataPool.query(`select name, consent_mode from rmm.machine_groups where organization_id = $1`, [org.id])
    expect(groups.rows).toEqual([{ name: 'Général', consent_mode: 'prompt' }])
    const user = (await userOf('ouverte'))!
    const proofs = await proofsOf(org.id)
    expect(Object.fromEntries(proofs.map((r) => [r.document, r.version]))).toEqual(VERSIONS)
    for (const row of proofs) {
      expect(row).toMatchObject({ acceptedBy: user.id, ip: client.ip, retainUntil: null })
      expect(row.acceptedAt.getTime()).toBeGreaterThanOrEqual(before)
    }
    expect(audit.entries.filter((e) => e.action === 'organization.self_service_created' && e.target.id === org.id)).toHaveLength(1)
    expect(subscribed).toEqual([{ email: email('ouverte'), organizationName: 'Atelier Été' }])
    expect((await client.post('/organization/set-active', { organizationId: org.id })).status).toBe(200)
  })
  it('une seule par compte : envois simultanés, second envoi, création par l’API', async () => {
    const client = await register('unique')
    const answers = await Promise.all([1, 2, 3].map((n) => client.send(web, 'POST', MINE, organization('unique', { organizationName: `Essai ${n}` }))))
    expect(new Set(answers.map((r) => `${r.status} ${r.json.organizationId}`)).size).toBe(1)
    expect(await orgsOf('unique')).toHaveLength(1)
    expect((await client.send(web, 'GET', MINE)).status).toBe(404)
    expect((await client.post('/organization/create', { name: 'Seconde', slug: `seconde-${RUN}` })).status).toBe(403)
    // Supprimée, elle n'en ouvre pas une autre.
    const id = (await orgsOf('unique'))[0]!.id
    await pool.query(`delete from "member" where "organizationId" = $1`, [id])
    await pool.query(`delete from "organization" where "id" = $1`, [id])
    expect(codeOf(await client.send(web, 'POST', MINE, organization('unique')))).toEqual([403, 'SIGN_UP_NOT_ELIGIBLE'])
  })
  it('réservée aux comptes de l’inscription, jamais pendant une usurpation', async () => {
    const client = await register('origine-compte')
    const { id } = (await userOf('origine-compte'))!
    await pool.query(`update "session" set "impersonatedBy" = 'admin' where "userId" = $1`, [id])
    expect(codeOf(await client.send(web, 'POST', MINE, organization('origine-compte')))).toEqual([403, 'IMPERSONATION_FORBIDDEN'])
    await pool.query(`update "session" set "impersonatedBy" = null where "userId" = $1`, [id])
    await pool.query(`update "user" set "signupAt" = null where "id" = $1`, [id])
    expect((await client.send(web, 'GET', MINE)).status).toBe(404)
    expect(codeOf(await client.send(web, 'POST', MINE, organization('origine-compte')))).toEqual([403, 'SIGN_UP_NOT_ELIGIBLE'])
    expect(await orgsOf('origine-compte')).toEqual([])
  })
  it('mot de passe réinitialisé avant la première connexion : rien n’est engagé, et la demande se fait une fois connecté', async () => {
    const { client } = await ask('reinit')
    await complete(client, await tokenFor('reinit'))
    await client.post('/request-password-reset', { email: email('reinit'), redirectTo: '/reset-password' })
    const reset = () => mailsTo('reinit').flatMap((m) => /\/reset-password\/([A-Za-z0-9]+)/.exec(m.text)?.[1] ?? [])
    await vi.waitFor(() => expect(reset()).toHaveLength(1))
    const chosen = `${PASSWORD}-nouveau`
    expect((await client.post('/reset-password', { token: reset()[0], newPassword: chosen })).status).toBe(200)
    expect((await client.post('/sign-in/email', { email: email('reinit'), password: PASSWORD })).status).toBe(401)
    await client.signIn(email('reinit'), chosen)
    expect(await orgsOf('reinit')).toEqual([])
    expect((await client.send(web, 'GET', MINE)).status).toBe(200)
    expect((await client.send(web, 'POST', MINE, organization('reinit'))).status).toBe(200)
    expect(await orgsOf('reinit')).toHaveLength(1)
  })
  it('organisation étrangère : son propriétaire ne voit que la sienne', async () => {
    const a = await join('voisin-a')
    await join('voisin-b')
    const [mine, other] = [(await orgsOf('voisin-a'))[0]!, (await orgsOf('voisin-b'))[0]!]
    expect((await a.get('/organization/list')).json.map((o: { id: string }) => o.id)).toEqual([mine.id])
    expect((await a.get(`/organization/get-full-organization?organizationId=${other.id}`)).status).toBeGreaterThanOrEqual(400)
  })
})

describe('adresse déjà connue', () => {
  it('inscription : même statut, même corps, même décompte ; le courriel seul diffère, et le compte ne change pas', async () => {
    await register('connue')
    await ageMails('connue', 45)
    const before = await userOf('connue')
    const answers = []
    for (const key of ['inconnue', 'connue']) {
      const { client, res } = await ask(key)
      const counted = (await pool.query(`select 1 from "signupLedger" where "kind" = 'signup' and "key" = $1`, [client.ip])).rowCount
      answers.push({ status: res.status, json: res.json, headers: [...res.headers.keys()].sort(), counted })
    }
    expect(answers[0]).toMatchObject({ status: 200, counted: 1 })
    expect(answers[1]).toEqual(answers[0])
    await vi.waitFor(() => expect(mailsTo('connue')).toHaveLength(2))
    expect(mailsTo('connue')[1]!.text).toContain(`${BASE_URL}/login`)
    expect(tokensOf('connue')).toHaveLength(1)
    expect((await pool.query(`select 1 from "signupPending" where "email" = $1`, [email('connue')])).rowCount).toBe(0)
    expect(await userOf('connue')).toEqual(before)
  })
  it('connexion après une demande : même statut et même corps que l’adresse ait un compte ou non', async () => {
    await register('session-connue')
    await ageMails('session-connue', 45)
    const answers = []
    for (const key of ['session-inconnue', 'session-connue']) {
      await ask(key)
      const res = await new Client(auth).post('/sign-in/email', { email: email(key), password: 'Un-Autre-Mot-De-Passe-9!' })
      answers.push([res.status, res.json])
    }
    expect((answers[0] as unknown[])[0]).toBe(401)
    expect(answers[1]).toEqual(answers[0])
  })
  it('la réponse ne lit aucun compte et exécute les mêmes requêtes, même quand elle attend son tour', async () => {
    await register('attente-connue')
    const traces: { queries: string[]; ms: number }[] = []
    for (const key of ['attente-inconnue', 'attente-connue']) {
      const queries: string[] = []
      // L'envoi, en arrière-plan, attend ici la fin de la mesure.
      let release = () => {}
      const measured = new Promise<void>((resolve) => (release = resolve))
      const target = recording(pool, queries)
      const gated = new Proxy(target, {
        get: (o, name) => {
          const value = Reflect.get(o, name, o) as unknown
          if (name !== 'query') return typeof value === 'function' ? (value as (...a: unknown[]) => unknown).bind(o) : value
          return async (...args: unknown[]) => {
            await measured
            return (value as (...a: unknown[]) => unknown)(...args)
          }
        },
      })
      const holder = await pool.connect()
      await holder.query('begin')
      await holder.query('select pg_advisory_xact_lock($1)', [0x524d5355])
      const started = performance.now()
      const pending = ask(key, {}, mount({ pool: gated }))
      await new Promise((resolve) => setTimeout(resolve, 1800))
      await holder.query('commit')
      holder.release()
      expect((await pending).res.status).toBe(200)
      traces.push({ queries: [...queries], ms: performance.now() - started })
      release()
    }
    expect(traces[1]!.queries).toEqual(traces[0]!.queries)
    expect(traces[0]!.queries.join('\n')).not.toMatch(/"user"|"account"/)
    for (const { ms } of traces) expect(ms).toBeGreaterThanOrEqual(1750)
  })
  it('courriel lent ou en panne : la réponse n’attend pas l’envoi', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    expect((await ask('courriel-lent', {}, mount({ mailer: { send: () => new Promise(() => {}) } }))).res.status).toBe(200)
    expect((await ask('courriel-panne', {}, mount({ mailer: { send: async () => Promise.reject(new Error('SMTP en panne')) } }))).res.status).toBe(200)
    await vi.waitFor(() => expect(log.mock.calls.some((c) => String(c[0]).includes('non envoyé'))).toBe(true))
    log.mockRestore()
  })
})

describe('invitation et inscription à la même adresse', () => {
  const invite = async (owner: Client, organizationId: string, key: string) => {
    const res = await owner.post('/organization/invite-member', { email: email(key), role: 'viewer', organizationId })
    expect(res.status, JSON.stringify(res.json)).toBe(200)
    const link = mailsTo(key).filter((m) => m.text.includes('/invitation/')).at(-1)!.text
    return { id: res.json.id as string, key: decodeURIComponent(/[?&]k=([^&\s]+)/.exec(link)![1]!) }
  }
  it('une demande en cours ne gêne pas l’invitation ; son lien ne touche ensuite pas au compte', async () => {
    const owner = await join('hote')
    const organizationId = (await orgsOf('hote'))[0]!.id
    await owner.post('/organization/set-active', { organizationId })
    await ask('convive')
    const token = await tokenFor('convive')
    const invitation = await invite(owner, organizationId, 'convive')
    expect(await findPendingInvitation(pool, invitation.id)).toMatchObject({ accountExists: false })
    const guest = new Client(auth)
    const chosen = `${PASSWORD}-invite`
    expect((await guest.post('/sign-up/email', { email: email('convive'), name: 'Convive', password: chosen, invitationId: invitation.id, invitationKey: invitation.key })).status).toBe(200)
    expect(codeOf(await complete(new Client(auth), token))).toEqual([409, 'SIGN_UP_ACCOUNT_EXISTS'])
    expect((await guest.post('/sign-in/email', { email: email('convive'), password: PASSWORD })).status).toBe(401)
    await guest.signIn(email('convive'), chosen)
    expect((await guest.post('/organization/accept-invitation', { invitationId: invitation.id })).status).toBe(200)
    // Compte né d'une invitation : l'inscription libre ne lui ouvre pas d'organisation.
    expect((await guest.send(web, 'GET', MINE)).status).toBe(404)
  })
  it('compte déjà créé par inscription : l’invitation s’accepte après connexion', async () => {
    const owner = await join('hote-bis')
    const organizationId = (await orgsOf('hote-bis'))[0]!.id
    await owner.post('/organization/set-active', { organizationId })
    const guest = await register('convive-bis')
    const invitation = await invite(owner, organizationId, 'convive-bis')
    expect(await findPendingInvitation(pool, invitation.id)).toMatchObject({ accountExists: true })
    expect((await guest.post('/organization/accept-invitation', { invitationId: invitation.id })).status).toBe(200)
  })
})

describe('plafond des courriels d’une même adresse', () => {
  const requestReset = async (key: string, instance = auth) => {
    const res = await new Client(instance).post('/request-password-reset', { email: email(key), redirectTo: '/reset-password' })
    return [res.status, res.json]
  }
  /** Laisse le temps à un envoi en arrière-plan qui serait de trop. */
  const settle = () => new Promise((resolve) => setTimeout(resolve, 250))
  const resets = (key: string) => mailsTo(key).filter((m) => m.text.includes('/reset-password/')).length

  it('réinitialisation : une par minute, cinq par demi-heure ; même réponse au-delà et pour une adresse inconnue', async () => {
    await register('plafond')
    await ageMails('plafond', 45)
    const uniform = await requestReset('jamais-vue')
    for (let sent = 1; sent <= PUBLIC_MAIL_LIMITS.perWindow; sent++) {
      expect(await requestReset('plafond')).toEqual(uniform)
      await vi.waitFor(() => expect(resets('plafond')).toBe(sent))
      expect(await requestReset('plafond')).toEqual(uniform)
      await ageMails('plafond', 2)
    }
    expect(await requestReset('plafond')).toEqual(uniform)
    await settle()
    expect(resets('plafond')).toBe(PUBLIC_MAIL_LIMITS.perWindow)
    // Retenue pour un temps seulement : la fenêtre passée, un lien repart.
    await ageMails('plafond', PUBLIC_MAIL_LIMITS.windowMinutes)
    await requestReset('plafond')
    await vi.waitFor(() => expect(resets('plafond')).toBe(PUBLIC_MAIL_LIMITS.perWindow + 1))
  })
  it('plafond commun : les demandes d’inscription comptent, sans prendre les places de la réinitialisation', async () => {
    const gate = createPublicMailGate(pool, SECRET)
    const admitted: string[] = []
    for (let i = 0; i < 6; i++) {
      for (const kind of ['signup', 'verify', 'reset'] as const) if (await gate(email('commun').toUpperCase(), kind)) admitted.push(kind)
      await ageMails('commun', 2)
    }
    expect(admitted).toHaveLength(PUBLIC_MAIL_LIMITS.perWindow)
    expect(admitted.filter((k) => k !== 'reset')).toHaveLength(PUBLIC_MAIL_LIMITS.otherPerWindow)
    expect(admitted.filter((k) => k === 'reset').length).toBeGreaterThanOrEqual(3)
  })
  it('demandes simultanées : un seul courriel de chaque sorte', async () => {
    const gate = createPublicMailGate(pool, SECRET)
    expect((await Promise.all(Array.from({ length: 5 }, () => gate(email('rafale'), 'reset')))).filter(Boolean)).toHaveLength(1)
  })
  it('inscription : trois liens par jour ; un envoi retenu n’invalide pas un lien déjà reçu', async () => {
    for (let sent = 1; sent <= PUBLIC_MAIL_LIMITS.signupPerDay; sent++) {
      await ask('liens')
      await vi.waitFor(() => expect(tokensOf('liens')).toHaveLength(sent))
      await ageMails('liens', 45)
    }
    const { client, res } = await ask('liens')
    expect([res.status, res.json]).toEqual([200, { status: true }])
    await vi.waitFor(async () => expect((await pool.query(`select 1 from "signupPending" where "email" = $1`, [email('liens')])).rowCount).toBe(PUBLIC_MAIL_LIMITS.signupPerDay))
    expect(tokensOf('liens')).toHaveLength(PUBLIC_MAIL_LIMITS.signupPerDay)
    expect((await complete(client, tokensOf('liens')[0]!)).status).toBe(200)
  })
  it('envoi demandé par un administrateur : jamais retenu ; inscription fermée : aucun plafond', async () => {
    await register('admin')
    for (let i = 0; i < 6; i++) expect(await sendPasswordResetLink(auth, email('admin'), new Headers())).toBe(true)
    expect(resets('admin')).toBe(6)
    const shut = authWith({ open: false })
    for (let i = 0; i < 2; i++) await requestReset('admin', shut)
    expect(resets('admin')).toBe(8)
  })
})

describe('plafonds', () => {
  it('par adresse IP sur 24 heures, puis de nouveau admis', async () => {
    config.maxPerIpPerDay = 1
    const { client } = await ask('ip-1')
    expect(codeOf((await ask('ip-2', {}, web, client)).res)).toEqual([429, 'SIGN_UP_TOO_MANY'])
    await pool.query(`update "signupLedger" set "createdAt" = now() - interval '25 hours' where "key" = $1`, [client.ip])
    expect((await ask('ip-2', {}, web, client)).res.status).toBe(200)
  })
  it('de l’instance : par jour et en organisations en essai, avec une trace au journal de l’instance', async () => {
    const seen = () => audit.entries.filter((e) => e.action === 'instance.signup.capacity_reached').length
    const before = seen()
    const fresh = mount()
    for (const cap of ['maxPerDay', 'maxTrialOrgs'] as const) {
      Object.assign(config, { maxPerDay: 1000, maxTrialOrgs: 1000, [cap]: 1 })
      expect(codeOf((await ask(`plein-${cap}`, {}, fresh)).res), cap).toEqual([503, 'SIGN_UP_FULL'])
      expect(mailsTo(`plein-${cap}`)).toEqual([])
    }
    expect(seen()).toBe(before + 1)
  })
  it('demandes simultanées au bord du plafond : exactement les places restantes', async () => {
    const statuses = async (prefix: string) => (await Promise.all(Array.from({ length: 6 }, (_, i) => ask(`${prefix}-${i}`)))).map(({ res }) => res.status).sort()
    const today = (await pool.query(`select 1 from "signupLedger" where "kind" = 'signup' and "createdAt" > now() - interval '24 hours'`)).rowCount!
    config.maxPerDay = today + 2
    expect(await statuses('bord-jour')).toEqual([200, 200, 503, 503, 503, 503])
    config.maxPerDay = 1000
    config.maxTrialOrgs = (await occupiedTrials({ dataPool }, pool)) + 2
    expect(await statuses('bord-essai')).toEqual([200, 200, 503, 503, 503, 503])
  })
  it('place d’essai : gardée une heure à la demande, recomptée à la création de l’organisation', async () => {
    const count = () => occupiedTrials({ dataPool }, pool)
    const before = await count()
    const client = await register('place')
    expect(await count()).toBe(before + 1)
    config.maxTrialOrgs = before
    // La place gardée est la sienne ; le plafond reste strict à la création.
    expect(codeOf(await client.send(web, 'POST', MINE, organization('place')))).toEqual([503, 'SIGN_UP_FULL'])
    await pool.query(`update "signupLedger" set "createdAt" = now() - interval '61 minutes' where "kind" = 'signup' and "key" = $1`, [client.ip])
    expect(await count()).toBe(before)
    config.maxTrialOrgs = before + 1
    expect((await client.send(web, 'POST', MINE, organization('place'))).status).toBe(200)
    expect(await count()).toBe(before + 1)
  })
})

describe('échec entre les deux écritures (ADR 0035 § 5)', () => {
  it('à chaque étape : ni organisation ni preuve, puis la tentative suivante aboutit avec le même identifiant', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    const client = await register('panne')
    const id = reservedOrganizationId((await userOf('panne'))!.id)
    const state = { failing: true }
    const refused = [503, 'SIGN_UP_UNAVAILABLE']
    expect(codeOf(await client.send(mount({ dataPool: faulty(dataPool, 'insert into rmm.organization_billing', state) }), 'POST', MINE, organization('panne')))).toEqual(refused)
    expect(await billingOf(id)).toBeUndefined()
    for (const step of ['insert into "organization"', 'insert into "member"', 'insert into "legalAcceptance"']) {
      expect(codeOf(await client.send(mount({ pool: faulty(pool, step, state) }), 'POST', MINE, organization('panne'))), step).toEqual(refused)
      expect(await billingOf(id), step).toMatchObject({ status: 'trial' })
      expect(await orgsOf('panne'), step).toEqual([])
      expect(await proofsOf(id), step).toEqual([])
    }
    log.mockRestore()
    const res = await client.send(web, 'POST', MINE, organization('panne'))
    expect([res.status, res.json]).toEqual([200, { organizationId: id }])
    expect((await orgsOf('panne')).map((o) => o.id)).toEqual([id])
  })
})

describe('entretien', () => {
  const run = () => runSignupMaintenance({ pool, dataPool, audit })
  /** L'organisation disparaît comme si son propriétaire l'avait supprimée ; sa ligne a plus d'une heure. */
  const remove = async (key: string) => {
    await join(key)
    const id = (await orgsOf(key))[0]!.id
    await pool.query(`delete from "member" where "organizationId" = $1`, [id])
    await pool.query(`delete from "organization" where "id" = $1`, [id])
    await dataPool.query(`update rmm.organization_billing set created_at = now() - interval '2 hours' where organization_id = $1`, [id])
    return id
  }
  const groupsOf = async (id: string) => (await dataPool.query(`select id from rmm.machine_groups where organization_id = $1`, [id])).rows

  it('rend sa ligne à une organisation en libre-service, jamais à une organisation résiliée ou d’une autre origine', async () => {
    await join('ligne')
    const id = (await orgsOf('ligne'))[0]!.id
    const lose = () => dataPool.query(`delete from rmm.organization_billing where organization_id = $1`, [id])
    await lose()
    expect(await run()).toMatchObject({ restored: 1, errors: 0 })
    expect(await billingOf(id)).toMatchObject({ status: 'trial' })
    expect(await run()).toMatchObject({ restored: 0 })
    await lose()
    await pool.query(`update "organization" set "metadata" = $2 where "id" = $1`, [id, JSON.stringify({ rmm: { kind: 'client' } })])
    expect(await run()).toMatchObject({ restored: 0 })
    await pool.query(`update "organization" set "metadata" = $2 where "id" = $1`, [id, JSON.stringify({ rmm: { kind: 'client', origin: 'self_service' } })])
    await endContract({ authPool: pool, dataPool, audit }, { organizationId: id, actor: { kind: 'system', system: 'cli' }, purgeDays: 30 })
    expect(await run()).toMatchObject({ restored: 0 })
  })
  it('organisation supprimée : ligne, relevés vides et groupe retirés, preuve gardée ; un relevé d’appareils n’est jamais effacé', async () => {
    const [empty, occupied] = [await remove('suppression-vide'), await remove('suppression-parc')]
    const usage = `insert into rmm.device_usage_daily (organization_id, day, devices, by_os) values ($1, current_date, $2, $3)`
    await dataPool.query(usage, [empty, 0, '{}'])
    await dataPool.query(usage, [occupied, 2, '{"linux": 2}'])
    expect(await run()).toMatchObject({ orphans: 1, restored: 0, errors: 0 })
    expect(await billingOf(empty)).toBeUndefined()
    expect(await groupsOf(empty)).toEqual([])
    expect(await billingOf(occupied)).toBeDefined()
    for (const id of [empty, occupied]) expect(await proofsOf(id)).toHaveLength(4)
  })
  it('groupe encore lié à une machine retirée ou à une tâche : gardé, ligne retirée, rien à reprendre au passage suivant', async () => {
    const [machine, task] = [await remove('groupe-machine'), await remove('groupe-tache')]
    // La colonne vient de la migration 0011, et la table des tâches de 0025 : rmm-migrations.ts n'applique ni l'une
    // ni l'autre. Même clé étrangère que celle de 0025.
    await dataPool.query(`alter table rmm.machines add column if not exists deleted_at timestamptz`)
    await dataPool.query(`create table rmm.essai_taches (organization_id text not null, target_group_id uuid, foreign key (organization_id, target_group_id) references rmm.machine_groups (organization_id, id) on delete restrict)`)
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    try {
      await dataPool.query(`insert into rmm.machines (id, organization_id, group_id, agent_id, public_key, hostname, agent_version, deleted_at) values ($1, $2, $3, $4, $4, 'poste-retire', '0.0.0', now())`, [randomUUID(), machine, (await groupsOf(machine))[0].id, randomBytes(32)])
      await dataPool.query(`insert into rmm.essai_taches values ($1, $2)`, [task, (await groupsOf(task))[0].id])
      expect(await run()).toMatchObject({ orphans: 2, errors: 0 })
      for (const id of [machine, task]) {
        expect(await billingOf(id)).toBeUndefined()
        expect(await groupsOf(id)).toHaveLength(1)
      }
      for (let pass = 0; pass < 2; pass++) expect(await run()).toEqual({ restored: 0, orphans: 0, errors: 0 })
      expect(warn).toHaveBeenCalledTimes(2)
    } finally {
      warn.mockRestore()
      await dataPool.query(`drop table rmm.essai_taches`)
    }
  })
})

describe('conservation', () => {
  const retention = (over: Partial<RetentionConfig> = {}) => runConsoleRetention({ authPool: pool, dataPool, audit, config: { ...RETENTION, ...over } })

  it('demande expirée et registre de plus de 24 heures : supprimés ; le reste est gardé', async () => {
    const [old, recent] = [await ask('registre-vieux'), await ask('registre-recent')]
    await Promise.all([tokenFor('registre-vieux'), tokenFor('registre-recent')])
    await pool.query(`update "signupPending" set "expiresAt" = now() - interval '1 minute' where "email" = $1`, [email('registre-vieux')])
    await pool.query(`update "signupLedger" set "createdAt" = now() - interval '25 hours' where "key" = $1`, [old.client.ip])
    const lines = async () => Promise.all([old, recent].map(async ({ client }) => (await pool.query(`select 1 from "signupLedger" where "key" = $1`, [client.ip])).rowCount))
    const waiting = async () => Promise.all(['registre-vieux', 'registre-recent'].map(async (key) => (await pool.query(`select 1 from "signupPending" where "email" = $1`, [email(key)])).rowCount))
    const dry = (await retention({ dryRun: true }))!
    expect(dry.signupLedger).toBeGreaterThanOrEqual(1)
    expect(dry.expiredSignups).toBeGreaterThanOrEqual(1)
    expect([await lines(), await waiting()]).toEqual([[1, 1], [1, 1]])
    await retention()
    expect([await lines(), await waiting()]).toEqual([[0, 1], [0, 1]])
  })

  it('preuve hors de portée d’une console plus ancienne, qui vide les tables inconnues par nom de colonne', async () => {
    const columns = (await pool.query<{ c: string }>(`select column_name as c from information_schema.columns where table_schema = $1 and table_name = $2`, [AUTH_SCHEMA, LEGAL_ACCEPTANCE_TABLE])).rows.map((r) => r.c)
    expect(columns).toContain('acceptedFor')
    for (const swept of ['organizationId', 'userId', 'inviterId', 'activeOrganizationId']) expect(columns).not.toContain(swept)
  })

  it('preuve des accords : survit à la purge de fin de contrat, gardée cinq ans après la résiliation', async () => {
    await join('contrat')
    const user = (await userOf('contrat'))!
    const org = (await orgsOf('contrat'))[0]!
    const ended = new Date(Date.now() - 40 * 86_400_000)
    await endContract({ authPool: pool, dataPool, audit }, { organizationId: org.id, actor: { kind: 'system', system: 'cli' }, purgeDays: 30, now: ended })
    // Ce que fait rmm-server à l'échéance : données du parc et état de facturation supprimés.
    await dataPool.query(`delete from rmm.machine_groups where organization_id = $1`, [org.id])
    await dataPool.query(`delete from rmm.organization_billing where organization_id = $1`, [org.id])
    await dataPool.query(`update rmm.organization_contracts set data_purged_at = now() where organization_id = $1`, [org.id])
    const report = await retention()
    expect(report!.organizations.find((o) => o.organizationId === org.id)).toMatchObject({ usersDeleted: 1 })
    expect(await userOf('contrat')).toBeUndefined()
    expect((await pool.query(`select 1 from "organization" where "id" = $1`, [org.id])).rowCount).toBe(0)
    const kept = await proofsOf(org.id)
    expect(kept).toHaveLength(4)
    const expected = new Date(ended)
    expected.setUTCFullYear(expected.getUTCFullYear() + 5)
    for (const row of kept) {
      expect(row.acceptedBy).toBe(user.id)
      expect(Math.abs(row.retainUntil.getTime() - expected.getTime())).toBeLessThan(2 * 86_400_000)
    }
  })

  it('preuve des accords : survit au compte et à l’organisation, puis supprimée cinq ans après', async () => {
    await join('preuve')
    const user = (await userOf('preuve'))!
    const org = (await orgsOf('preuve'))[0]!
    await retention()
    expect((await proofsOf(org.id)).map((p) => p.retainUntil)).toEqual([null, null, null, null])

    await pool.query(`delete from "member" where "organizationId" = $1`, [org.id])
    await pool.query(`delete from "organization" where "id" = $1`, [org.id])
    await pool.query(`delete from "session" where "userId" = $1`, [user.id])
    await pool.query(`delete from "account" where "userId" = $1`, [user.id])
    await pool.query(`delete from "user" where "id" = $1`, [user.id])
    await retention()
    const kept = await proofsOf(org.id)
    expect(kept).toHaveLength(4)
    for (const { retainUntil } of kept) expect(retainUntil.getFullYear() - new Date().getFullYear()).toBe(5)

    await pool.query(`update "legalAcceptance" set "retainUntil" = now() - interval '1 day' where "acceptedFor" = $1`, [org.id])
    expect(await retention({ dryRun: true })).toMatchObject({ expiredAcceptances: 4 })
    expect(await proofsOf(org.id)).toHaveLength(4)
    expect(await retention()).toMatchObject({ expiredAcceptances: 4 })
    expect(await proofsOf(org.id)).toHaveLength(0)
  })
})
