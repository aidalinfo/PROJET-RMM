// Durcissement de l'authentification de la console :
// - limitation des requêtes de Better Auth active quel que soit NODE_ENV (clé `rateLimit` explicite,
//   stockage en mémoire : une seule instance) ;
// - rôle global multiple (« user,admin », format du plugin admin) reconnu pour créer une organisation.
import { randomBytes } from 'node:crypto'

import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { buildAuthOptions, createAuth, RATE_LIMIT, type Auth } from '../../server/lib/auth'
import { createMemoryMailer } from '../../server/lib/mailer'
import { createPool } from '../../server/lib/db'
import { migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client, uniqueTestIp } from './helpers'

const RUN = randomBytes(4).toString('hex')
const STARTED_AT = new Date()
const PASSWORD = `Durci-${randomBytes(9).toString('base64url')}!2`
const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }

let pool: pg.Pool
let auth: Auth
const users: Record<string, string> = {}
const createdOrgs: string[] = []
const email = (key: string) => `${key}-${RUN}@durcissement.example`

async function ensureUser(key: string, role: string): Promise<string> {
  const ctx = await auth.$context
  const created = await ctx.internalAdapter.createUser({ email: email(key), name: key, emailVerified: true, role }, { method: 'admin' })
  await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
  return created.id
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  auth = createAuth({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })
  users.multi = await ensureUser('multi-roles', 'user,admin')
  users.plain = await ensureUser('simple', 'user')
  users.lookalike = await ensureUser('sosie', 'user,superadmin')
})

afterAll(async () => {
  if (pool) {
    const userIds = Object.values(users)
    await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [createdOrgs, userIds])
    await pool.query(`delete from "organization" where "id" = any($1)`, [createdOrgs])
    await pool.query(`delete from "session" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "account" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
    await pool.query(`delete from "jwks" where "createdAt" >= $1`, [STARTED_AT])
    await pool.end()
  }
})

describe('limitation des requêtes (Better Auth)', () => {
  it('explicite et active hors production, stockage en mémoire', () => {
    expect(process.env.NODE_ENV).not.toBe('production')
    const options = buildAuthOptions({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })
    expect(options.rateLimit).toEqual({ enabled: true, storage: 'memory', window: 10, max: 100 })
    expect(RATE_LIMIT.enabled).toBe(true)
  })

  it('connexion : la 4e tentative en 10 s depuis une même adresse reçoit 429, une autre adresse non', async () => {
    const ip = uniqueTestIp()
    const attacker = new Client(auth, ip)
    const statuses: number[] = []
    let last: Awaited<ReturnType<Client['post']>> | null = null
    for (let i = 0; i < 4; i++) {
      last = await attacker.post('/sign-in/email', { email: email('multi-roles'), password: `faux-${i}-mot-de-passe` })
      statuses.push(last.status)
    }
    expect(statuses).toEqual([401, 401, 401, 429])
    expect(Number(last?.headers.get('x-retry-after'))).toBeGreaterThan(0)
    // Même le bon mot de passe est refusé tant que la fenêtre court.
    expect((await attacker.post('/sign-in/email', { email: email('multi-roles'), password: PASSWORD })).status).toBe(429)

    // Le compteur est par adresse : une autre adresse se connecte.
    const other = new Client(auth)
    expect(other.ip).not.toBe(ip)
    expect((await other.post('/sign-in/email', { email: email('multi-roles'), password: PASSWORD })).status).toBe(200)
  })

  it('demande de réinitialisation : 3 par minute et par adresse', async () => {
    const client = new Client(auth)
    const statuses: number[] = []
    for (let i = 0; i < 4; i++) statuses.push((await client.post('/request-password-reset', { email: email('simple'), redirectTo: '/reset-password' })).status)
    expect(statuses).toEqual([200, 200, 200, 429])
  })
})

describe("rôle global multiple (plugin admin, « user,admin »)", () => {
  it("« user,admin » crée une organisation ; « user » et « user,superadmin » sont refusés", async () => {
    const multi = new Client(auth)
    await multi.signIn(email('multi-roles'), PASSWORD)
    const created = await multi.post('/organization/create', { name: `Multi ${RUN}`, slug: `multi-${RUN}` })
    expect(created.status, JSON.stringify(created.json)).toBe(200)
    createdOrgs.push(created.json.id)

    for (const key of ['simple', 'sosie']) {
      const client = new Client(auth)
      await client.signIn(email(key), PASSWORD)
      const refused = await client.post('/organization/create', { name: `Refusée ${key} ${RUN}`, slug: `refusee-${key}-${RUN}` })
      expect([key, refused.status]).toEqual([key, 403])
    }
    const leaked = await pool.query(`select 1 from "organization" where "slug" like $1`, [`refusee-%-${RUN}`])
    expect(leaked.rowCount).toBe(0)
  })
})
