// Clés de signature des jetons (ADR 0040) : rotation à 90 jours, ancienne clé publiée 1 jour de plus,
// révocation d'urgence par suppression, échéance donnée aux clés d'avant la rotation, changement de
// BETTER_AUTH_SECRET. Schéma propre à la suite : les clés des autres suites ne sont pas touchées.
import { randomBytes } from 'node:crypto'

import type pg from 'pg'
import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, JWKS_GRACE_SECONDS, JWKS_ROTATION_SECONDS } from '../../server/lib/auth'
import { createPool } from '../../server/lib/db'
import { createMemoryMailer } from '../../server/lib/mailer'
import { ensureJwksExpiry, migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client } from './helpers'

const URL_DB = process.env.DATABASE_URL as string
const SCHEMA = `jwks_${randomBytes(4).toString('hex')}`
const DAY = 24 * 3600

let pool: pg.Pool
let auth: ReturnType<typeof createAuth>

function authWith(secret: string) {
  const config = { baseUrl: BASE_URL, secret, jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
  return createAuth({ config, pool, mailer: createMemoryMailer(), audit: createMemoryAuditSink() })
}

/** `kid` de la clé qui signe un nouveau jeton. */
async function signingKid(instance = auth): Promise<string> {
  const { token } = await instance.api.signJWT({ body: { payload: { sub: 'u1' } } })
  return JSON.parse(Buffer.from(token.split('.')[0] ?? '', 'base64url').toString()).kid
}

/** `kid` publiés sur /api/auth/jwks, lu par rmm-server. */
async function publishedKids(): Promise<string[]> {
  const res = await new Client(auth).get('/jwks')
  expect(res.status).toBe(200)
  for (const key of res.json.keys) expect(key).not.toHaveProperty('d')
  return res.json.keys.map((k: { kid: string }) => k.kid)
}

/** Fait comme si `seconds` avaient passé pour toutes les clés. */
async function age(seconds: number): Promise<void> {
  await pool.query(
    `update "jwks" set "createdAt" = "createdAt" - make_interval(secs => $1), "expiresAt" = "expiresAt" - make_interval(secs => $1)`,
    [seconds],
  )
}

beforeAll(async () => {
  await migrate(URL_DB, { target: SCHEMA, legacy: [] })
  pool = createPool(URL_DB, 2, SCHEMA)
  auth = authWith(randomBytes(32).toString('base64url'))
})

beforeEach(async () => {
  await pool.query('delete from "jwks"')
})

afterAll(async () => {
  await pool.query(`drop schema if exists ${SCHEMA} cascade`)
  await pool.end()
})

describe('rotation des clés de jetons (ADR 0040)', () => {
  it('90 jours puis 1 jour de recouvrement', async () => {
    expect(JWKS_ROTATION_SECONDS).toBe(90 * DAY)
    expect(JWKS_GRACE_SECONDS).toBe(DAY)
    const first = await signingKid()
    await age(89 * DAY)
    expect(await signingKid()).toBe(first)

    // Échéance : le jeton suivant est signé par une nouvelle clé, l'ancienne reste publiée.
    await age(DAY + 60)
    const second = await signingKid()
    expect(second).not.toBe(first)
    expect((await publishedKids()).sort()).toEqual([first, second].sort())

    // Un jour plus tard, l'ancienne n'est plus publiée.
    await age(DAY)
    expect(await publishedKids()).toEqual([second])
    expect(await signingKid()).toBe(second)
  })

  it("révocation d'urgence : la clé supprimée n'est plus publiée et une autre signe", async () => {
    const leaked = await signingKid()
    await pool.query('delete from "jwks" where "id" = $1', [leaked])
    const next = await signingKid()
    expect(next).not.toBe(leaked)
    expect(await publishedKids()).toEqual([next])
  })

  it('expirer une clé ne la révoque pas : elle reste publiée pendant le recouvrement', async () => {
    const key = await signingKid()
    await pool.query('update "jwks" set "expiresAt" = now() - interval \'1 minute\'')
    expect(await publishedKids()).toContain(key)
  })
})

describe('clés créées avant la rotation automatique', () => {
  it('reçoivent une échéance, sans expirer pendant la mise à jour ; relançable', async () => {
    const old = await signingKid()
    await pool.query(`update "jwks" set "expiresAt" = null, "createdAt" = now() - interval '200 days'`)
    expect(await ensureJwksExpiry(pool)).toBe(1)
    expect(await ensureJwksExpiry(pool)).toBe(0)
    // Encore valable une heure, puis remplacée.
    expect(await signingKid()).toBe(old)
    await age(3600 + 60)
    expect(await signingKid()).not.toBe(old)

    await pool.query('delete from "jwks"')
    await signingKid()
    await pool.query(`update "jwks" set "expiresAt" = null, "createdAt" = now() - interval '30 days'`)
    await ensureJwksExpiry(pool)
    const { rows } = await pool.query(`select extract(epoch from "expiresAt" - now())::int as left from "jwks"`)
    expect(Math.abs(rows[0].left - 60 * DAY)).toBeLessThan(60)
  })
})

describe('changement de BETTER_AUTH_SECRET (docs/exploitation/cles-de-jetons.md)', () => {
  it('la clé chiffrée avec l’ancien secret ne signe plus, jusqu’à la purge de la table', async () => {
    const old = await signingKid()
    const changed = authWith(randomBytes(32).toString('base64url'))
    await expect(signingKid(changed)).rejects.toThrow(/decrypt private key/)
    await pool.query('delete from "jwks"')
    expect(await signingKid(changed)).not.toBe(old)
  })
})
