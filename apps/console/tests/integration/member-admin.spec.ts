// Issue #315 : actions d'administration sur les membres, de bout en bout (Better Auth réel sur PostgreSQL,
// route Nitro `POST /api/console/members/:memberId/actions`, garde des routes de la console) :
// - droits : propriétaire et administrateur seulement, jamais sur soi-même, propriétaire par un propriétaire ;
// - compte désactivé : connexion refusée, sessions et accès OAuth coupés, réactivation ;
// - appartenance désactivée d'un compte partagé : ses autres organisations restent ouvertes ;
// - exigences : rien d'autre possible (jeton, routes de la console, Better Auth) tant que le mot de passe
//   n'est pas changé ou la 2FA pas activée, puis tout se rouvre ;
// - réinitialisation de la 2FA, lien de réinitialisation (URL de base), déconnexion des sessions ;
// - preuve d'identité de moins de 15 minutes pour les actions sensibles et le retrait ;
// - même preuve pour changer un rôle et inviter un administrateur ou un propriétaire ;
// - audit de chaque action, refus compris, au nom de l'acteur réel ; courriel à la personne visée.
import { randomBytes } from 'node:crypto'

import { createApp, createRouter, toWebHandler } from 'h3'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createAccountGuardHandler } from '../../server/lib/account-guard'
import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { createMembersHandler } from '../../server/lib/console-handlers'
import { createMemoryMailer } from '../../server/lib/mailer'
import { createMemberActionHandler, RESET_LINK_LIMIT } from '../../server/lib/member-admin'
import { createPool } from '../../server/lib/db'
import { migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client, totp, type WebHandler } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Adm-${randomBytes(9).toString('base64url')}!7`
const NEW_PASSWORD = `Nouv-${randomBytes(9).toString('base64url')}!3`
const SECRET = randomBytes(32).toString('base64url')

let pool: pg.Pool
let auth: Auth
let nitro: WebHandler
let savedJwks: unknown[] = []
const mailer = createMemoryMailer()
const audit = createMemoryAuditSink()
const users: Record<string, string> = {}
const orgs: Record<string, string> = {}
const email = (key: string) => `${key}-${RUN}@membres.example`

async function ensureUser(key: string, role = 'user'): Promise<string> {
  const ctx = await auth.$context
  const created = await ctx.internalAdapter.createUser({ email: email(key), name: `${key} ${RUN}`, emailVerified: true, role }, { method: 'admin' })
  await ctx.internalAdapter.linkAccount({ userId: created.id, providerId: 'credential', accountId: created.id, password: await ctx.password.hash(PASSWORD) })
  users[key] = created.id
  return created.id
}

async function signedIn(key: string, password = PASSWORD): Promise<Client> {
  const client = new Client(auth)
  await client.signIn(email(key), password)
  return client
}

async function memberIdOf(organizationId: string, key: string): Promise<string> {
  const res = await pool.query<{ id: string }>(`select "id" from "member" where "organizationId" = $1 and "userId" = $2`, [organizationId, users[key]])
  const id = res.rows[0]?.id
  if (!id) throw new Error(`membre ${key} introuvable`)
  return id
}

async function act(client: Client, memberId: string, action: string) {
  return client.send(nitro, 'POST', `/api/console/members/${memberId}/actions`, { action })
}

async function sessionsOf(key: string): Promise<number> {
  return (await pool.query(`select 1 from "session" where "userId" = $1`, [users[key]])).rowCount ?? 0
}

async function userRow(key: string) {
  return (await pool.query<{ twoFactorEnabled: boolean | null; twoFactorRequired: boolean | null; passwordChangeRequired: boolean | null }>(
    `select "twoFactorEnabled", "twoFactorRequired", "passwordChangeRequired" from "user" where "id" = $1`,
    [users[key]],
  )).rows[0]
}

function lastAudit(action: string) {
  return [...audit.entries].reverse().find((e) => e.action === action)
}

/** Toutes les sessions de l'acteur vieillies d'une heure : la preuve d'identité n'est plus fraîche. */
async function ageSessions(key: string): Promise<void> {
  await pool.query(`update "session" set "createdAt" = now() - interval '1 hour', "stepUpAt" = null where "userId" = $1`, [users[key]])
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  // `/get-session` signe un JWT : une clé d'une autre suite, chiffrée avec un autre secret, le ferait échouer.
  savedJwks = (await pool.query(`select * from "jwks"`)).rows
  await pool.query(`delete from "jwks"`)
  const config = { baseUrl: BASE_URL, secret: SECRET, jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
  auth = createAuth({ config, pool, mailer, audit })

  const router = createRouter()
  router.get('/api/console/members', createMembersHandler({ auth: () => auth, pool: () => pool }))
  router.post('/api/console/members/:memberId/actions', createMemberActionHandler({ auth: () => auth, pool: () => pool, audit: () => audit, mailer: () => mailer, baseUrl: () => BASE_URL }))
  const app = createApp()
  // Même ordre que Nitro : la garde (server/middleware/02.account-guard.ts) avant les routes.
  app.use(createAccountGuardHandler({ auth: () => auth, pool: () => pool }))
  app.use(router)
  const web = toWebHandler(app)
  nitro = (request) => web(request)

  for (const key of ['owner', 'coowner', 'admin', 'tech', 'target', 'shared', 'device', 'renew', 'sudo', 'owner2', 'instance']) await ensureUser(key, key === 'instance' ? 'admin' : 'user')
  const create = async (slug: string, owner: string) => {
    const org = await auth.api.createOrganization({ body: { name: `Organisation ${slug} ${RUN}`, slug: `${slug}-${RUN}`, userId: users[owner], metadata: { rmm: { kind: 'client' } } } })
    if (!org) throw new Error(`organisation ${slug} non créée`)
    return org.id
  }
  // L'organisation 2 d'abord : le compte partagé y entre en premier, sa session y est active par défaut.
  orgs.two = await create('membres-2', 'owner2')
  orgs.one = await create('membres-1', 'owner')
  const add = (key: string, role: string, organizationId: string) => auth.api.addMember({ body: { userId: users[key] as string, role: role as 'admin', organizationId } })
  await add('shared', 'technician', orgs.two)
  await add('coowner', 'owner', orgs.one)
  await add('admin', 'admin', orgs.one)
  await add('tech', 'technician', orgs.one)
  await add('target', 'technician', orgs.one)
  await add('shared', 'technician', orgs.one)
  await add('instance', 'viewer', orgs.one)
  await add('device', 'technician', orgs.one)
  await add('renew', 'technician', orgs.one)
  await add('sudo', 'admin', orgs.one)
})

afterAll(async () => {
  if (pool) {
    const orgIds = Object.values(orgs)
    const userIds = Object.values(users)
    await pool.query(`delete from "twoFactor" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "invitation" where "organizationId" = any($1)`, [orgIds])
    await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [orgIds, userIds])
    await pool.query(`delete from "organization" where "id" = any($1)`, [orgIds])
    await pool.query(`delete from "verification" where "value" = any($1)`, [userIds])
    await pool.query(`delete from "session" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "account" where "userId" = any($1)`, [userIds])
    await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
    await pool.query(`delete from "jwks"`)
    await pool.query(`insert into "jwks" select * from json_populate_recordset(null::"jwks", $1::json)`, [JSON.stringify(savedJwks)])
    await pool.end()
  }
})

describe('droits', () => {
  it('un technicien ne fait rien ; refus audité', async () => {
    const tech = await signedIn('tech')
    const res = await act(tech, await memberIdOf(orgs.one as string, 'target'), 'disable')
    expect(res.status).toBe(403)
    expect(res.json?.data?.code).toBe('FORBIDDEN')
    expect(lastAudit('member.disable')).toMatchObject({ result: 'denied', actor: { userId: users.tech }, organizationId: orgs.one, details: { error: 'FORBIDDEN' } })
  })

  it("pas sur soi-même, pas sur un propriétaire pour un administrateur, rien hors de l'organisation active", async () => {
    const admin = await signedIn('admin')
    expect((await act(admin, await memberIdOf(orgs.one as string, 'admin'), 'disable')).json?.data?.code).toBe('CANNOT_ACT_ON_SELF')
    expect((await act(admin, await memberIdOf(orgs.one as string, 'owner'), 'require-two-factor')).json?.data?.code).toBe('ONLY_OWNER_MANAGES_OWNERS')
    // Membre de l'organisation 2 visé depuis la 1 (C3) : introuvable, et rien n'a changé.
    const foreign = await act(admin, await memberIdOf(orgs.two as string, 'owner2'), 'require-password-change')
    expect(foreign.status).toBe(404)
    expect(foreign.json?.data?.code).toBe('MEMBER_NOT_FOUND')
    expect((await userRow('owner2'))?.passwordChangeRequired).not.toBe(true)
    expect((await act(admin, 'inconnu', 'disable')).status).toBe(404)
    expect((await act(admin, await memberIdOf(orgs.one as string, 'tech'), 'ban')).status).toBe(400)
    expect((await new Client(auth).send(nitro, 'POST', `/api/console/members/${await memberIdOf(orgs.one as string, 'tech')}/actions`, { action: 'disable' })).status).toBe(401)
  })
})

describe('désactiver et réactiver', () => {
  it("compte d'une seule organisation : connexion refusée, sessions et accès coupés, personne prévenue, audit", async () => {
    await signedIn('target')
    expect(await sessionsOf('target')).toBeGreaterThan(0)
    const owner = await signedIn('owner')
    const memberId = await memberIdOf(orgs.one as string, 'target')
    const before = mailer.sent.length
    const res = await act(owner, memberId, 'disable')
    expect(res.status, JSON.stringify(res.json)).toBe(200)
    expect(res.json).toEqual({ ok: true, notified: true })
    expect(await sessionsOf('target')).toBe(0)
    const refused = await new Client(auth).post('/sign-in/email', { email: email('target'), password: PASSWORD })
    expect(refused.status).toBe(403)
    expect(refused.json?.code).toBe('ACCOUNT_DISABLED')
    const mail = mailer.sent.slice(before).find((m) => m.to === email('target'))
    expect(mail?.text).toContain(`${BASE_URL}/login`)
    expect(lastAudit('member.disable')).toMatchObject({ result: 'success', actor: { userId: users.owner }, organizationId: orgs.one, target: { type: 'member', id: memberId }, details: { userId: users.target, notified: 'true' } })
    // La liste le montre désactivé à qui gère les membres, ne le montre pas à un technicien.
    const listed = (await owner.send(nitro, 'GET', '/api/console/members')).json as { memberId: string; disabled: boolean }[]
    expect(listed.find((m) => m.memberId === memberId)?.disabled).toBe(true)
    const tech = await signedIn('tech')
    expect(((await tech.send(nitro, 'GET', '/api/console/members')).json as { memberId: string }[]).some((m) => m.memberId === memberId)).toBe(false)
    expect((await act(owner, memberId, 'disable')).json?.data?.code).toBe('MEMBER_ALREADY_DISABLED')

    expect((await act(owner, memberId, 'enable')).status).toBe(200)
    expect(lastAudit('member.enable')).toMatchObject({ result: 'success', target: { id: memberId } })
    const back = await signedIn('target')
    expect((await back.get('/get-session')).json.session.activeOrganizationId).toBe(orgs.one)
  })

  it("compte partagé : seule l'appartenance tombe, l'autre organisation reste ouverte", async () => {
    const sharedOnOne = await signedIn('shared')
    expect((await sharedOnOne.post('/organization/set-active', { organizationId: orgs.one })).status).toBe(200)
    const owner = await signedIn('owner')
    expect((await act(owner, await memberIdOf(orgs.one as string, 'shared'), 'disable')).status).toBe(200)
    // La session ouverte sur l'organisation 1 est fermée.
    expect((await sharedOnOne.get('/get-session')).json).toBeNull()
    // Reconnexion : session sur l'organisation 2, l'organisation 1 ne se rend plus active.
    const again = await signedIn('shared')
    expect((await again.get('/get-session')).json.session.activeOrganizationId).toBe(orgs.two)
    const switched = await again.post('/organization/set-active', { organizationId: orgs.one })
    expect(switched.status).toBe(403)
    expect(switched.json?.code).toBe('MEMBERSHIP_DISABLED')
    // Le jeton de la couture porte l'organisation 2 et son rôle.
    const token = await again.get('/token')
    expect(token.status).toBe(200)
    const payload = JSON.parse(Buffer.from(String(token.json.token).split('.')[1] ?? '', 'base64url').toString())
    expect(payload).toMatchObject({ org_id: orgs.two, org_role: 'technician' })
    // Ce qui toucherait l'accès à l'organisation 2 est refusé.
    for (const action of ['reset-two-factor', 'revoke-sessions']) {
      expect((await act(owner, await memberIdOf(orgs.one as string, 'shared'), action)).json?.data?.code, action).toBe('ACCOUNT_MANAGED_ELSEWHERE')
    }
    expect((await act(owner, await memberIdOf(orgs.one as string, 'instance'), 'revoke-sessions')).json?.data?.code).toBe('ACCOUNT_MANAGED_ELSEWHERE')
    // Défense en profondeur : une session restée active sur l'organisation désactivée n'y fait plus rien.
    await pool.query(`update "session" set "activeOrganizationId" = $1 where "userId" = $2`, [orgs.one, users.shared])
    const stale = await again.get(`/organization/list-members?organizationId=${orgs.one}`)
    expect(stale.status).toBe(403)
    expect(stale.json?.code).toBe('MEMBERSHIP_DISABLED')
    expect((await act(owner, await memberIdOf(orgs.one as string, 'shared'), 'enable')).status).toBe(200)
  })
})

describe("ni verrouiller l'instance, ni laisser l'organisation sans propriétaire actif", () => {
  it("l'administrateur de l'instance désactivé dans sa seule organisation garde l'accès à l'instance", async () => {
    const owner = await signedIn('owner')
    const memberId = await memberIdOf(orgs.one as string, 'instance')
    expect((await act(owner, memberId, 'disable')).status).toBe(200)
    const instance = await signedIn('instance')
    const session = (await instance.get('/get-session')).json
    expect(session.session.activeOrganizationId ?? null).toBeNull()
    expect((await instance.post('/organization/set-active', { organizationId: orgs.one })).json?.code).toBe('MEMBERSHIP_DISABLED')
    expect((await act(owner, memberId, 'enable')).status).toBe(200)
  })

  it("un propriétaire désactivé ne compte pas : le dernier propriétaire actif ne part pas et ne se rétrograde pas", async () => {
    const owner = await signedIn('owner')
    const coowner = await memberIdOf(orgs.one as string, 'coowner')
    expect((await act(owner, coowner, 'disable')).status).toBe(200)
    const leave = await owner.post('/organization/leave', { organizationId: orgs.one })
    expect(leave.json?.code).toBe('LAST_OWNER')
    const demote = await owner.post('/organization/update-member-role', { memberId: await memberIdOf(orgs.one as string, 'owner'), role: 'admin', organizationId: orgs.one })
    expect(demote.json?.code).toBe('LAST_OWNER')
    expect((await pool.query(`select 1 from "member" where "organizationId" = $1 and "userId" = $2 and "role" = 'owner'`, [orgs.one, users.owner])).rowCount).toBe(1)
    expect((await act(owner, coowner, 'enable')).status).toBe(200)
  })
})

describe('exigences sur le compte', () => {
  it("nouveau mot de passe exigé : rien d'autre tant qu'il n'est pas changé, puis tout se rouvre", async () => {
    const owner = await signedIn('owner')
    expect((await act(owner, await memberIdOf(orgs.one as string, 'target'), 'require-password-change')).status).toBe(200)
    expect(lastAudit('member.password.require_change')?.result).toBe('success')
    const target = await signedIn('target')
    const session = await target.get('/get-session')
    expect(session.json.user.passwordChangeRequired).toBe(true)
    expect((await target.get('/token')).json?.code).toBe('ACCOUNT_SETUP_REQUIRED')
    expect((await target.post('/organization/set-active', { organizationId: orgs.one })).json?.code).toBe('ACCOUNT_SETUP_REQUIRED')
    const console = await target.send(nitro, 'GET', '/api/console/members')
    expect(console.status).toBe(403)
    expect(console.json?.data?.code).toBe('ACCOUNT_SETUP_REQUIRED')
    // Le jeton signé par `/get-session` ne porte aucune organisation.
    const jwt = session.headers.get('set-auth-jwt')
    if (jwt) expect(JSON.parse(Buffer.from(jwt.split('.')[1] ?? '', 'base64url').toString())).toMatchObject({ org_id: null, org_role: null })

    expect((await target.post('/change-password', { currentPassword: PASSWORD, newPassword: NEW_PASSWORD, revokeOtherSessions: true })).status).toBe(200)
    expect((await userRow('target'))?.passwordChangeRequired).toBe(false)
    expect((await target.get('/token')).status).toBe(200)
    expect((await target.send(nitro, 'GET', '/api/console/members')).status).toBe(200)
  })

  it("2FA exigée : bloqué jusqu'à l'enrôlement, qui reste ouvert ; ensuite plus de désactivation", async () => {
    const owner = await signedIn('owner')
    expect((await act(owner, await memberIdOf(orgs.one as string, 'target'), 'require-two-factor')).status).toBe(200)
    const target = await signedIn('target', NEW_PASSWORD)
    expect((await target.get('/token')).json?.code).toBe('ACCOUNT_SETUP_REQUIRED')
    const enabled = await target.post('/two-factor/enable', { password: NEW_PASSWORD })
    expect(enabled.status, JSON.stringify(enabled.json)).toBe(200)
    const secret = new URL(enabled.json.totpURI).searchParams.get('secret') as string
    expect((await target.post('/two-factor/verify-totp', { code: totp(secret) })).status).toBe(200)
    expect((await userRow('target'))?.twoFactorEnabled).toBe(true)
    expect((await target.get('/token')).status).toBe(200)
    const disable = await target.post('/two-factor/disable', { password: NEW_PASSWORD })
    expect(disable.status).toBe(403)
    expect(disable.json?.code).toBe('TWO_FACTOR_REQUIRED')
  })

  it('réinitialiser la 2FA : facteur effacé, sessions fermées, nouvel enrôlement exigé', async () => {
    const owner = await signedIn('owner')
    const before = mailer.sent.length
    expect((await act(owner, await memberIdOf(orgs.one as string, 'target'), 'reset-two-factor')).status).toBe(200)
    expect(await sessionsOf('target')).toBe(0)
    expect((await pool.query(`select 1 from "twoFactor" where "userId" = $1`, [users.target])).rowCount).toBe(0)
    expect(await userRow('target')).toMatchObject({ twoFactorEnabled: false, twoFactorRequired: true })
    expect(mailer.sent.slice(before).some((m) => m.to === email('target'))).toBe(true)
    expect(lastAudit('member.two_factor.reset')?.result).toBe('success')
    expect((await act(owner, await memberIdOf(orgs.one as string, 'target'), 'reset-two-factor')).json?.data?.code).toBe('TWO_FACTOR_NOT_ENABLED')
    // Connexion par mot de passe seul, puis enrôlement exigé.
    const target = await signedIn('target', NEW_PASSWORD)
    expect((await target.get('/token')).json?.code).toBe('ACCOUNT_SETUP_REQUIRED')
  })
})

/** Active la 2FA du compte et rend son secret. */
async function enrol(client: Client): Promise<string> {
  const enabled = await client.post('/two-factor/enable', { password: PASSWORD })
  expect(enabled.status, JSON.stringify(enabled.json)).toBe(200)
  const secret = new URL(enabled.json.totpURI).searchParams.get('secret') as string
  expect((await client.post('/two-factor/verify-totp', { code: totp(secret) })).status).toBe(200)
  return secret
}

const trustedDevices = async (key: string) => (await pool.query(`select 1 from "verification" where "identifier" like 'trust-device-%' and "value" = $1`, [users[key]])).rowCount

describe('appareils de confiance', () => {
  it('réinitialiser la 2FA les oublie : après un nouvel enrôlement, le code est redemandé sur l’ancien appareil', async () => {
    const secret = await enrol(await signedIn('device'))
    const device = new Client(auth)
    expect((await device.signIn(email('device'), PASSWORD)).json.twoFactorRedirect).toBe(true)
    expect((await device.post('/two-factor/verify-totp', { code: totp(secret), trustDevice: true })).status).toBe(200)
    // Témoin : l'appareil de confiance entre bien avec le seul mot de passe.
    expect((await device.signIn(email('device'), PASSWORD)).json.twoFactorRedirect).not.toBe(true)
    expect(await trustedDevices('device')).toBeGreaterThan(0)

    const owner = await signedIn('owner')
    expect((await act(owner, await memberIdOf(orgs.one as string, 'device'), 'reset-two-factor')).status).toBe(200)
    expect(await trustedDevices('device')).toBe(0)
    await enrol(await signedIn('device'))
    expect((await device.signIn(email('device'), PASSWORD)).json.twoFactorRedirect).toBe(true)
  })

  it('déconnecter les sessions et désactiver les oublient aussi', async () => {
    const owner = await signedIn('owner')
    const memberId = await memberIdOf(orgs.one as string, 'device')
    const ctx = await auth.$context
    for (const action of ['revoke-sessions', 'disable']) {
      await ctx.internalAdapter.createVerificationValue({ identifier: `trust-device-${randomBytes(16).toString('hex')}`, value: users.device as string, expiresAt: new Date(Date.now() + 600_000) })
      expect(await trustedDevices('device'), action).toBe(1)
      expect((await act(owner, memberId, action)).status, action).toBe(200)
      expect(await trustedDevices('device'), action).toBe(0)
    }
    expect((await act(owner, memberId, 'enable')).status).toBe(200)
  })
})

describe('nouveau mot de passe exigé : l’actuel est refusé', () => {
  it('par /change-password et par /reset-password, sans lever l’exigence ni consommer le lien', async () => {
    const owner = await signedIn('owner')
    const memberId = await memberIdOf(orgs.one as string, 'renew')
    expect((await act(owner, memberId, 'require-password-change')).status).toBe(200)
    const renew = await signedIn('renew')
    const same = await renew.post('/change-password', { currentPassword: PASSWORD, newPassword: PASSWORD })
    expect([same.status, same.json?.code]).toEqual([400, 'PASSWORD_UNCHANGED'])
    expect((await userRow('renew'))?.passwordChangeRequired).toBe(true)

    const token = randomBytes(24).toString('base64url')
    const ctx = await auth.$context
    await ctx.internalAdapter.createVerificationValue({ identifier: `reset-password:${token}`, value: users.renew as string, expiresAt: new Date(Date.now() + 600_000) })
    const anonymous = new Client(auth)
    const reset = await anonymous.post('/reset-password', { token, newPassword: PASSWORD })
    expect([reset.status, reset.json?.code]).toEqual([400, 'PASSWORD_UNCHANGED'])
    expect((await userRow('renew'))?.passwordChangeRequired).toBe(true)
    expect((await anonymous.post('/reset-password', { token, newPassword: NEW_PASSWORD })).status).toBe(200)
    expect((await userRow('renew'))?.passwordChangeRequired).toBe(false)
  })
})

describe('mot de passe et sessions', () => {
  it("lien de réinitialisation non parti : l'échec est dit à l'administrateur et à l'audit", async () => {
    const admin = await signedIn('admin')
    const send = mailer.send
    mailer.send = async () => {
      throw new Error('serveur SMTP injoignable (test)')
    }
    try {
      const res = await act(admin, await memberIdOf(orgs.one as string, 'tech'), 'send-password-reset')
      expect([res.status, res.json?.data?.code]).toEqual([502, 'RESET_LINK_NOT_SENT'])
      expect(lastAudit('member.password.send_reset')).toMatchObject({ result: 'failure', details: { notified: 'false', error: 'RESET_LINK_NOT_SENT' } })
      // Une autre action a bien lieu ; seule la notification manque.
      const required = await act(admin, await memberIdOf(orgs.one as string, 'renew'), 'require-two-factor')
      expect([required.status, required.json]).toEqual([200, { ok: true, notified: false }])
    } finally {
      mailer.send = send
    }
  })

  it("lien de réinitialisation : envoyé à la personne, construit sur l'URL de base, jamais rendu à l'administrateur", async () => {
    const admin = await signedIn('admin')
    const before = mailer.sent.length
    const res = await act(admin, await memberIdOf(orgs.one as string, 'tech'), 'send-password-reset')
    expect(res.status).toBe(200)
    expect(JSON.stringify(res.json)).not.toContain('reset-password')
    const mail = mailer.sent.slice(before).find((m) => m.to === email('tech'))
    expect(mail?.text).toMatch(new RegExp(`${BASE_URL.replace(/[.:/]/g, '\\$&')}/api/auth/reset-password/`))
    expect(lastAudit('member.password.send_reset')).toMatchObject({ result: 'success', actor: { userId: users.admin } })
  })

  it('liens de réinitialisation : au plus 3 par administrateur et par personne visée, puis 429 avec Retry-After', async () => {
    // Route montée à part : ses compteurs partent de zéro.
    const app = createApp()
    const router = createRouter()
    router.post('/api/console/members/:memberId/actions', createMemberActionHandler({ auth: () => auth, pool: () => pool, audit: () => audit, mailer: () => mailer, baseUrl: () => BASE_URL }))
    app.use(router)
    const handler = toWebHandler(app)
    const send = async (client: Client, key: string, action = 'send-password-reset', organizationId = orgs.one as string) =>
      client.send((request) => handler(request), 'POST', `/api/console/members/${await memberIdOf(organizationId, key)}/actions`, { action })
    const expectLimited = (res: Awaited<ReturnType<typeof send>>) => {
      expect([res.status, res.json?.data?.code]).toEqual([429, 'RESET_LINK_RATE_LIMITED'])
      const wait = Number(res.headers.get('retry-after'))
      expect(wait).toBeGreaterThan(0)
      expect(wait).toBeLessThanOrEqual(RESET_LINK_LIMIT.windowMs / 1000)
    }
    const admin = await signedIn('admin')
    const owner = await signedIn('owner')
    const coowner = await signedIn('coowner')
    const before = mailer.sent.length

    // Une demande refusée par les règles ne compte pas.
    expect((await send(admin, 'owner')).status).toBe(403)
    expect((await send(admin, 'tech')).status).toBe(200)
    expect((await send(admin, 'tech')).status).toBe(200)
    expect((await send(owner, 'tech')).status).toBe(200)
    // Par personne visée, tous administrateurs confondus ; le refus ne consomme pas la place de l'administrateur.
    expectLimited(await send(admin, 'tech'))
    expect(lastAudit('member.password.send_reset')).toMatchObject({ result: 'failure', actor: { userId: users.admin }, organizationId: orgs.one, details: { error: 'RESET_LINK_RATE_LIMITED' } })
    expect((await send(admin, 'shared')).status).toBe(200)
    // Par administrateur, tous membres confondus.
    expectLimited(await send(admin, 'device'))
    expect((await send(coowner, 'device')).status).toBe(200)
    expect(mailer.sent.length - before).toBe(5)
    // Même personne visée depuis une autre organisation : un seul compteur.
    const owner2 = await signedIn('owner2')
    expect((await send(coowner, 'shared')).status).toBe(200)
    expect((await send(owner2, 'shared', 'send-password-reset', orgs.two)).status).toBe(200)
    expectLimited(await send(owner2, 'shared', 'send-password-reset', orgs.two))
    // Les autres actions ne sont pas concernées.
    expect((await send(admin, 'device', 'require-two-factor')).status).toBe(200)
  })

  it('déconnecter toutes les sessions', async () => {
    await signedIn('tech')
    const admin = await signedIn('admin')
    const revoked = await act(admin, await memberIdOf(orgs.one as string, 'tech'), 'revoke-sessions')
    // Aucun courriel prévu : `null`, à ne pas confondre avec un envoi raté (`false`).
    expect([revoked.status, revoked.json]).toEqual([200, { ok: true, notified: null }])
    expect(await sessionsOf('tech')).toBe(0)
    expect(lastAudit('member.sessions.revoke')?.result).toBe('success')
  })
})

describe("preuve d'identité récente", () => {
  it('un code TOTP sur la session ouverte suffit, sans se reconnecter', async () => {
    const sudo = await signedIn('sudo')
    const secret = await enrol(sudo)
    await ageSessions('sudo')
    const memberId = await memberIdOf(orgs.one as string, 'renew')
    expect((await act(sudo, memberId, 'require-password-change')).json?.data?.code).toBe('REAUTH_REQUIRED')
    expect((await sudo.post('/two-factor/verify-totp', { code: totp(secret) })).status).toBe(200)
    expect((await act(sudo, memberId, 'require-password-change')).status).toBe(200)
  })

  it('connexion de plus de 15 minutes : actions sensibles et retrait refusés, les autres permises', async () => {
    const admin = await signedIn('admin')
    await ageSessions('admin')
    const tech = await memberIdOf(orgs.one as string, 'tech')
    for (const action of ['disable', 'require-password-change']) {
      const res = await act(admin, tech, action)
      expect(res.status, action).toBe(403)
      expect(res.json?.data?.code, action).toBe('REAUTH_REQUIRED')
    }
    expect((await act(admin, tech, 'require-two-factor')).status).toBe(200)
    const removed = await admin.post('/organization/remove-member', { memberIdOrEmail: tech, organizationId: orgs.one })
    expect(removed.status).toBe(403)
    expect(removed.json?.code).toBe('REAUTH_REQUIRED')
    expect((await pool.query(`select 1 from "member" where "id" = $1`, [tech])).rowCount).toBe(1)
    // Nouvelle connexion : la preuve est fraîche.
    const fresh = await signedIn('admin')
    expect((await act(fresh, tech, 'disable')).status).toBe(200)
    expect((await act(fresh, tech, 'enable')).status).toBe(200)
  })
})

describe("preuve d'identité récente : rôles et invitations", () => {
  const roleOf = async (memberId: string) => (await pool.query<{ role: string }>(`select "role" from "member" where "id" = $1`, [memberId])).rows[0]?.role
  const invited = async (address: string) => (await pool.query<{ role: string }>(`select "role" from "invitation" where "email" = $1`, [address])).rows.map((r) => r.role)

  it('connexion de plus de 15 minutes : changement de rôle et invitation d’un administrateur ou d’un propriétaire refusés, sans effet', async () => {
    const owner = await signedIn('owner')
    await ageSessions('owner')
    const memberId = await memberIdOf(orgs.one as string, 'tech')
    for (const role of ['viewer', 'admin', 'owner']) {
      const res = await owner.post('/organization/update-member-role', { memberId, role, organizationId: orgs.one })
      expect([res.status, res.json?.code], role).toEqual([403, 'REAUTH_REQUIRED'])
    }
    expect(await roleOf(memberId)).toBe('technician')
    expect(lastAudit('member.role.update')).toMatchObject({ result: 'denied', actor: { userId: users.owner }, organizationId: orgs.one, details: { error: 'REAUTH_REQUIRED' } })

    // Toutes les écritures d'un rôle que Better Auth accepte : texte, liste, liste dont une entrée en porte deux.
    const address = email('invite-privilegie')
    for (const role of ['admin', 'owner', ['admin'], 'viewer, admin', ['viewer,owner'], ['viewer, admin']]) {
      const res = await owner.post('/organization/invite-member', { email: address, role, organizationId: orgs.one })
      expect([res.status, res.json?.code], JSON.stringify(role)).toEqual([403, 'REAUTH_REQUIRED'])
    }
    expect(await invited(address)).toEqual([])
    expect(lastAudit('member.invite')).toMatchObject({ result: 'denied', actor: { userId: users.owner }, details: { error: 'REAUTH_REQUIRED' } })

    // Inviter un technicien ou un lecteur reste possible.
    for (const role of ['technician', 'viewer']) {
      const res = await owner.post('/organization/invite-member', { email: email(`invite-${role}`), role, organizationId: orgs.one })
      expect(res.status, JSON.stringify(res.json)).toBe(200)
    }

    // Nouvelle connexion : la preuve est fraîche.
    const fresh = await signedIn('owner')
    expect((await fresh.post('/organization/invite-member', { email: address, role: 'admin', organizationId: orgs.one })).status).toBe(200)
    expect(await invited(address)).toEqual(['admin'])
    for (const role of ['viewer', 'technician']) {
      expect((await fresh.post('/organization/update-member-role', { memberId, role, organizationId: orgs.one })).status).toBe(200)
      expect(await roleOf(memberId)).toBe(role)
    }
  })

  it('un code TOTP sur la session ouverte suffit', async () => {
    await ensureUser('totp')
    await auth.api.addMember({ body: { userId: users.totp as string, role: 'admin', organizationId: orgs.one as string } })
    const admin = await signedIn('totp')
    const secret = await enrol(admin)
    await ageSessions('totp')
    const memberId = await memberIdOf(orgs.one as string, 'tech')
    const change = () => admin.post('/organization/update-member-role', { memberId, role: 'technician', organizationId: orgs.one })
    const invite = () => admin.post('/organization/invite-member', { email: email('invite-totp'), role: 'admin', organizationId: orgs.one })
    expect((await change()).json?.code).toBe('REAUTH_REQUIRED')
    expect((await invite()).json?.code).toBe('REAUTH_REQUIRED')
    expect((await admin.post('/two-factor/verify-totp', { code: totp(secret) })).status).toBe(200)
    expect((await change()).status).toBe(200)
    expect((await invite()).status).toBe(200)
  })
})

describe('action de la personne connectée', () => {
  // Sous l'identité d'un membre, les sept actions sont refusées avant d'arriver ici : impersonation.spec.ts.
  it('acteur et courriel : la personne elle-même, sans détail d’emprunt', async () => {
    await ensureUser('visee')
    await auth.api.addMember({ body: { userId: users.visee as string, role: 'technician', organizationId: orgs.one as string } })
    const memberId = await memberIdOf(orgs.one as string, 'visee')
    const admin = await signedIn('admin')
    const mails = mailer.sent.length
    expect((await act(admin, memberId, 'disable')).status).toBe(200)
    const own = lastAudit('member.disable')
    expect(own?.actor).toEqual({ userId: users.admin, email: email('admin') })
    expect(own?.details).not.toHaveProperty('impersonatedBy')
    expect(own?.details).not.toHaveProperty('impersonatedUserId')
    expect(mailer.sent.slice(mails).find((m) => m.to === email('visee'))?.text).toContain(`admin ${RUN}, administrateur de Organisation membres-1 ${RUN}`)
  })
})
