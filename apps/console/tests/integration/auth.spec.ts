// Better Auth réel sur PostgreSQL : connexion, double authentification, organisations, invitations,
// droits (S10), cloisonnement (S7/C3 pour les membres), jeton de la couture (ADR 0002) et audit (S8).
import { createPublicKey, randomBytes, verify } from 'node:crypto'

import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { API_TOKEN_TTL_SECONDS, authTimeOf, createAuth, sessionAuthTime, STEP_UP_MAX_FAILURES, type Auth } from '../../server/lib/auth'
import { findPendingInvitation, listOrganizationMembers, NotAMemberError } from '../../server/lib/console-queries'
import { createMemoryMailer } from '../../server/lib/mailer'
import { createPool } from '../../server/lib/db'
import { migrate } from '../../server/scripts/migrate'
import { seed } from '../../server/scripts/seed'
import { BASE_URL, Client, totp, uniqueTestIp } from './helpers'

const PASSWORD = `Dev-${randomBytes(9).toString('base64url')}!9`
const ISSUER = 'https://console.rmm.test'
const AUDIENCE = 'rmm-server'

let pool: pg.Pool
let auth: Auth
const mailer = createMemoryMailer()
const audit = createMemoryAuditSink()
const orgs: Record<string, string> = {}

async function memberId(organizationId: string, email: string): Promise<string> {
  const res = await pool.query<{ id: string }>(`select m."id" from "member" m join "user" u on u."id" = m."userId" where m."organizationId" = $1 and u."email" = $2`, [organizationId, email])
  const id = res.rows[0]?.id
  if (!id) throw new Error(`membre ${email} introuvable`)
  return id
}

async function userId(email: string): Promise<string> {
  const res = await pool.query<{ id: string }>(`select "id" from "user" where "email" = $1`, [email])
  return res.rows[0]?.id ?? ''
}

function decodeJwt(token: string): { header: any; payload: any } {
  const [h, p] = token.split('.')
  return { header: JSON.parse(Buffer.from(h ?? '', 'base64url').toString()), payload: JSON.parse(Buffer.from(p ?? '', 'base64url').toString()) }
}

function lastAudit(action: string) {
  return [...audit.entries].reverse().find((e) => e.action === action)
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  auth = createAuth({
    config: { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: ISSUER, jwtAudience: AUDIENCE, production: false },
    pool,
    mailer,
    audit,
  })
  await seed(auth, pool, PASSWORD)
  await seed(auth, pool, PASSWORD) // idempotent
  const res = await pool.query<{ id: string; slug: string }>(`select "id", "slug" from "organization"`)
  for (const r of res.rows) orgs[r.slug] = r.id
})

afterAll(async () => {
  await pool?.end()
})

describe('schéma et amorçage', () => {
  it('migration idempotente : rien à créer au second passage', async () => {
    const again = await migrate(process.env.DATABASE_URL as string)
    expect(again.created).toEqual([])
  })

  it("l'amorçage relancé ne duplique rien", async () => {
    const users = await pool.query(`select count(*)::int as n from "user" where "email" like '%.test'`)
    const members = await pool.query(`select count(*)::int as n from "member"`)
    expect(users.rows[0].n).toBe(4)
    expect(members.rows[0].n).toBe(6)
    expect(Object.keys(orgs).sort()).toEqual(['cabinet-morel', 'interne'])
  })
})

describe('connexion', () => {
  it('la session porte une organisation active dès la connexion (C1) ; audit de la connexion', async () => {
    const admin = new Client(auth, '127.0.0.1')
    await admin.signIn('admin@rmm.test', PASSWORD)
    const s = await admin.get('/get-session')
    expect(s.json.session.activeOrganizationId).toBeTruthy()
    expect(lastAudit('auth.sign-in')).toMatchObject({ result: 'success', actor: { email: 'admin@rmm.test' }, ip: '127.0.0.1' })
  })

  it('mauvais mot de passe : refus et entrée d\'audit en échec', async () => {
    const c = new Client(auth, '203.0.113.9')
    const res = await c.post('/sign-in/email', { email: 'admin@rmm.test', password: 'mauvais-mot-de-passe' })
    expect(res.status).toBe(401)
    expect(lastAudit('auth.sign-in')).toMatchObject({ result: 'denied', details: { email: 'admin@rmm.test' }, ip: '203.0.113.9' })
  })

  it("pas d'inscription libre", async () => {
    const res = await new Client(auth).post('/sign-up/email', { email: 'intrus@exemple.test', password: PASSWORD, name: 'Intrus' })
    expect(res.status).toBe(403)
    expect(res.json.code).toBe('SIGN_UP_REQUIRES_INVITATION')
  })
})

describe('jeton de la couture (ADR 0002)', () => {
  it('/token : JWT EdDSA vérifiable avec /jwks, charge utile email/role/org_id/org_role', async () => {
    const admin = new Client(auth)
    const signedInAt = Math.floor(Date.now() / 1000)
    await admin.signIn('admin@rmm.test', PASSWORD)
    await admin.post('/organization/set-active', { organizationId: orgs['cabinet-morel'] })
    const token = (await admin.get('/token')).json.token as string
    const { header, payload } = decodeJwt(token)
    expect(header.alg).toBe('EdDSA')
    expect(payload).toMatchObject({ email: 'admin@rmm.test', role: 'admin', org_id: orgs['cabinet-morel'], org_role: 'owner', iss: ISSUER, aud: AUDIENCE, sub: await userId('admin@rmm.test') })
    // 5 minutes (API_TOKEN_TTL_SECONDS) : fenêtre de révocation des droits côté API, ADR 0002.
    expect(payload.exp - payload.iat).toBe(300)
    expect(API_TOKEN_TTL_SECONDS).toBe(300)
    // `auth_time` (MCP v2) : création de la session (cette connexion), en secondes.
    expect(Number.isInteger(payload.auth_time)).toBe(true)
    expect(payload.auth_time).toBeGreaterThanOrEqual(signedInAt)
    expect(payload.auth_time).toBeLessThanOrEqual(payload.iat)
    // Un nouveau jeton de la même session ne rajeunit pas la connexion.
    const again = decodeJwt((await admin.get('/token')).json.token as string).payload
    expect(again.auth_time).toBe(payload.auth_time)

    const jwks = (await admin.get('/jwks')).json as { keys: { kid: string }[] }
    const jwk = jwks.keys.find((k) => k.kid === header.kid)
    expect(jwk).toBeTruthy()
    const [h, p, sig] = token.split('.')
    const ok = verify(null, Buffer.from(`${h}.${p}`), createPublicKey({ key: jwk as never, format: 'jwk' }), Buffer.from(sig ?? '', 'base64url'))
    expect(ok).toBe(true)
  })
})

describe('âge de la connexion (auth_time, MCP v2)', () => {
  it('secondes UNIX de la création de la session ; Date ou chaîne ISO ; illisible → null', () => {
    expect(authTimeOf(new Date('2026-11-30T10:00:00.900Z'))).toBe(Date.UTC(2026, 10, 30, 10) / 1000)
    expect(authTimeOf('2026-11-30T10:00:00.000Z')).toBe(Date.UTC(2026, 10, 30, 10) / 1000)
    expect(authTimeOf(Date.UTC(2026, 10, 30, 10))).toBe(Date.UTC(2026, 10, 30, 10) / 1000)
    expect(authTimeOf(undefined)).toBeNull()
    expect(authTimeOf('pas une date')).toBeNull()
  })

  it('la plus récente de la création de la session et de sa confirmation par TOTP (stepUpAt)', () => {
    const created = new Date('2026-11-30T10:00:00Z')
    const confirmed = new Date('2026-11-30T11:00:00Z')
    expect(sessionAuthTime({ createdAt: created })).toBe(created.getTime() / 1000)
    expect(sessionAuthTime({ createdAt: created, stepUpAt: null })).toBe(created.getTime() / 1000)
    expect(sessionAuthTime({ createdAt: created, stepUpAt: confirmed })).toBe(confirmed.getTime() / 1000)
    expect(sessionAuthTime({ createdAt: confirmed, stepUpAt: created.toISOString() })).toBe(confirmed.getTime() / 1000)
    expect(sessionAuthTime({})).toBeNull()
  })
})

describe('droits des rôles (S10)', () => {
  it('un technicien ne change pas un rôle, n\'invite pas, ne retire pas ; chaque refus est audité', async () => {
    const tech = new Client(auth)
    await tech.signIn('tech@rmm.test', PASSWORD)
    await tech.post('/organization/set-active', { organizationId: orgs.interne })
    const viewerMember = await memberId(orgs.interne as string, 'lecture@rmm.test')

    const role = await tech.post('/organization/update-member-role', { memberId: viewerMember, role: 'admin', organizationId: orgs.interne })
    expect(role.status).toBe(403)
    expect(lastAudit('member.role.update')).toMatchObject({ result: 'denied', actor: { email: 'tech@rmm.test' }, target: { type: 'member', id: viewerMember } })

    const invite = await tech.post('/organization/invite-member', { email: 'x@exemple.test', role: 'viewer', organizationId: orgs.interne })
    expect(invite.status).toBe(403)
    expect(lastAudit('member.invite')).toMatchObject({ result: 'denied', actor: { email: 'tech@rmm.test' } })

    const remove = await tech.post('/organization/remove-member', { memberIdOrEmail: viewerMember, organizationId: orgs.interne })
    // Better Auth répond 401 (« non autorisé à retirer ce membre ») sur ce chemin, 403 sur les autres.
    expect([401, 403]).toContain(remove.status)
    expect(lastAudit('member.remove')).toMatchObject({ result: 'denied', actor: { email: 'tech@rmm.test' } })
    const still = await pool.query(`select 1 from "member" where "id" = $1`, [viewerMember])
    expect(still.rowCount).toBe(1)
  })

  it('un administrateur ne nomme pas de propriétaire', async () => {
    const morelAdmin = new Client(auth)
    await morelAdmin.signIn('admin@cabinet-morel.test', PASSWORD)
    const res = await morelAdmin.post('/organization/invite-member', { email: 'patron@cabinet-morel.test', role: 'owner', organizationId: orgs['cabinet-morel'] })
    expect(res.status).toBe(403)
    expect(res.json.code).toBe('ONLY_OWNER_MANAGES_OWNERS')
    const ownerMember = await memberId(orgs['cabinet-morel'] as string, 'admin@rmm.test')
    const demote = await morelAdmin.post('/organization/update-member-role', { memberId: ownerMember, role: 'viewer', organizationId: orgs['cabinet-morel'] })
    expect(demote.status).toBe(403)
    // Refus du crochet `before` : audité lui aussi (Better Auth saute alors le crochet `after`).
    expect(lastAudit('member.role.update')).toMatchObject({ result: 'denied', actor: { email: 'admin@cabinet-morel.test' }, details: { error: 'ONLY_OWNER_MANAGES_OWNERS' } })
  })

  it("un administrateur ne retire pas le propriétaire désigné par son ADRESSE ; référence introuvable refusée", async () => {
    const morelAdmin = new Client(auth)
    await morelAdmin.signIn('admin@cabinet-morel.test', PASSWORD)
    const morel = orgs['cabinet-morel'] as string
    for (const ref of ['admin@rmm.test', 'ADMIN@rmm.test']) {
      const res = await morelAdmin.post('/organization/remove-member', { memberIdOrEmail: ref, organizationId: morel })
      expect([ref, res.status, res.json.code]).toEqual([ref, 403, 'ONLY_OWNER_MANAGES_OWNERS'])
    }
    expect(lastAudit('member.remove')).toMatchObject({ result: 'denied', actor: { email: 'admin@cabinet-morel.test' }, organizationId: morel, details: { error: 'ONLY_OWNER_MANAGES_OWNERS' } })
    expect((await pool.query(`select 1 from "member" where "id" = $1`, [await memberId(morel, 'admin@rmm.test')])).rowCount).toBe(1)

    const unknown = await morelAdmin.post('/organization/remove-member', { memberIdOrEmail: 'inconnu@exemple.test', organizationId: morel })
    expect([unknown.status, unknown.json.code]).toEqual([400, 'MEMBER_NOT_FOUND'])
    // Un membre d'une AUTRE organisation, désigné par identifiant : introuvable dans celle-ci.
    const elsewhere = await morelAdmin.post('/organization/remove-member', { memberIdOrEmail: await memberId(orgs.interne as string, 'lecture@rmm.test'), organizationId: morel })
    expect([elsewhere.status, elsewhere.json.code]).toEqual([400, 'MEMBER_NOT_FOUND'])
  })

  it("le propriétaire change un rôle puis retire un membre : entrées d'audit horodatées (S8)", async () => {
    const owner = new Client(auth)
    await owner.signIn('admin@rmm.test', PASSWORD)
    const viewerMember = await memberId(orgs.interne as string, 'lecture@rmm.test')
    const role = await owner.post('/organization/update-member-role', { memberId: viewerMember, role: 'technician', organizationId: orgs.interne })
    expect(role.status).toBe(200)
    const entry = lastAudit('member.role.update')
    expect(entry).toMatchObject({ result: 'success', actor: { email: 'admin@rmm.test' }, organizationId: orgs.interne, target: { type: 'member', id: viewerMember }, details: { role: 'technician' } })
    expect(Number.isNaN(Date.parse(entry?.occurredAt ?? ''))).toBe(false)

    const removed = await owner.post('/organization/remove-member', { memberIdOrEmail: viewerMember, organizationId: orgs.interne })
    expect(removed.status).toBe(200)
    expect(lastAudit('member.remove')).toMatchObject({ result: 'success', actor: { email: 'admin@rmm.test' }, target: { id: viewerMember } })
    // Remise en place pour les autres tests.
    await auth.api.addMember({ body: { userId: await userId('lecture@rmm.test'), role: 'viewer', organizationId: orgs.interne as string } })
  })

  it("création d'organisation : réservée aux administrateurs de l'instance, auditée", async () => {
    const morelAdmin = new Client(auth)
    await morelAdmin.signIn('admin@cabinet-morel.test', PASSWORD)
    expect((await morelAdmin.post('/organization/create', { name: 'Refusée', slug: 'refusee' })).status).toBe(403)

    const admin = new Client(auth)
    await admin.signIn('admin@rmm.test', PASSWORD)
    const created = await admin.post('/organization/create', { name: 'Boulangerie Lefèvre', slug: 'boulangerie-lefevre' })
    expect(created.status).toBe(200)
    expect(lastAudit('organization.create')).toMatchObject({ result: 'success', organizationId: created.json.id, actor: { email: 'admin@rmm.test' } })
  })
})

describe('cloisonnement entre organisations (S7, C3 pour les membres)', () => {
  it("un membre de l'organisation B ne voit ni n'active l'organisation A, même par identifiant direct", async () => {
    const morelAdmin = new Client(auth)
    await morelAdmin.signIn('admin@cabinet-morel.test', PASSWORD)
    const interne = orgs.interne as string

    expect((await morelAdmin.post('/organization/set-active', { organizationId: interne })).status).toBeGreaterThanOrEqual(400)
    const full = await morelAdmin.get(`/organization/get-full-organization?organizationId=${interne}`)
    expect(full.status === 200 ? full.json : null).toBeNull()
    const members = await morelAdmin.get(`/organization/list-members?organizationId=${interne}`)
    expect(members.status).toBeGreaterThanOrEqual(400)
    const invitations = await morelAdmin.get(`/organization/list-invitations?organizationId=${interne}`)
    expect(invitations.status).toBeGreaterThanOrEqual(400)
    const kick = await morelAdmin.post('/organization/remove-member', { memberIdOrEmail: await memberId(interne, 'tech@rmm.test'), organizationId: interne })
    expect(kick.status).toBeGreaterThanOrEqual(400)
    const list = (await morelAdmin.get('/organization/list')).json as { id: string }[]
    expect(list.map((o) => o.id)).toEqual([orgs['cabinet-morel']])

    await expect(listOrganizationMembers(pool, await userId('admin@cabinet-morel.test'), interne)).rejects.toBeInstanceOf(NotAMemberError)
    const own = await listOrganizationMembers(pool, await userId('admin@cabinet-morel.test'), orgs['cabinet-morel'] as string)
    expect(own.map((m) => m.email).sort()).toEqual(['admin@cabinet-morel.test', 'admin@rmm.test', 'tech@rmm.test'])
    expect(own.every((m) => m.disabled === false)).toBe(true)

    // État du compte (#125, arbitrage 4) : « Désactivé » pour un compte banni, bannissement non échu. Dans
    // une transaction annulée, pour ne pas couper le compte des autres fichiers de test qui tournent en
    // parallèle.
    const tx = await pool.connect()
    try {
      await tx.query('begin')
      const tech = await userId('tech@rmm.test')
      const admin = await userId('admin@rmm.test')
      await tx.query(`update "user" set "banned" = true, "banExpires" = null where "id" = $1`, [tech])
      await tx.query(`update "user" set "banned" = true, "banExpires" = now() - interval '1 day' where "id" = $1`, [admin])
      const rows = await listOrganizationMembers(tx as unknown as typeof pool, await userId('admin@cabinet-morel.test'), orgs['cabinet-morel'] as string)
      const disabled = Object.fromEntries(rows.map((m) => [m.email, m.disabled]))
      expect(disabled).toEqual({ 'admin@cabinet-morel.test': false, 'admin@rmm.test': false, 'tech@rmm.test': true })

      // « Désactivé » n'est visible que des administrateurs : un technicien ne reçoit que les comptes actifs.
      await tx.query(`update "user" set "banned" = false where "id" = $1`, [tech])
      await tx.query(`update "user" set "banned" = true, "banExpires" = null where "id" = $1`, [admin])
      const asTech = await listOrganizationMembers(tx as unknown as typeof pool, tech, orgs['cabinet-morel'] as string)
      expect(asTech.map((m) => m.email).sort()).toEqual(['admin@cabinet-morel.test', 'tech@rmm.test'])
      expect(asTech.every((m) => m.disabled === false)).toBe(true)
      const asAdmin = await listOrganizationMembers(tx as unknown as typeof pool, await userId('admin@cabinet-morel.test'), orgs['cabinet-morel'] as string)
      expect(asAdmin.find((m) => m.email === 'admin@rmm.test')?.disabled).toBe(true)
    } finally {
      await tx.query('rollback')
      tx.release()
    }
  })

  it("membre de A et de B (B restreinte par IP) : administrer B en gardant A active est refusé", async () => {
    // La liste d'IP appliquée par le middleware est celle de l'organisation ACTIVE : toute requête qui
    // désigne une autre organisation (identifiant, slug, referenceId) est refusée, restreinte ou non.
    const admin = new Client(auth)
    await admin.signIn('admin@rmm.test', PASSWORD)
    const a = orgs.interne as string
    const b = orgs['cabinet-morel'] as string
    expect((await admin.post('/organization/set-active', { organizationId: a })).status).toBe(200)

    const attempts = [
      await admin.get(`/organization/list-members?organizationId=${b}`),
      await admin.get(`/organization/list-members?organizationSlug=cabinet-morel`),
      await admin.get(`/organization/get-full-organization?organizationId=${b}`),
      await admin.get(`/organization/list-invitations?organizationId=${b}`),
      await admin.post('/organization/invite-member', { email: 'detour@cabinet-morel.test', role: 'viewer', organizationId: b }),
      await admin.post('/organization/update-member-role', { memberId: await memberId(b, 'tech@rmm.test'), role: 'viewer', organizationId: b }),
      await admin.post('/organization/remove-member', { memberIdOrEmail: 'tech@rmm.test', organizationId: b }),
      await admin.post('/organization/update', { organizationId: b, data: { name: 'Détournée' } }),
      await admin.post('/organization/delete', { organizationId: b }),
    ]
    for (const res of attempts) expect([res.status, res.json?.code]).toEqual([403, 'ORGANIZATION_NOT_ACTIVE'])
    expect(lastAudit('member.invite')).toMatchObject({ result: 'denied', organizationId: b, details: { error: 'ORGANIZATION_NOT_ACTIVE' } })
    const still = await pool.query(`select "name" from "organization" where "id" = $1`, [b])
    expect(still.rows[0]?.name).toBe('Cabinet Morel')

    // Contrôles positifs : l'organisation active, puis B une fois activée (sa liste s'appliquera alors).
    expect((await admin.get(`/organization/list-members?organizationId=${a}`)).status).toBe(200)
    expect((await admin.post('/organization/set-active', { organizationId: b })).status).toBe(200)
    expect((await admin.get(`/organization/list-members?organizationId=${b}`)).status).toBe(200)
  })

  it("C5 : un échec visant une organisation dont l'acteur n'est pas membre va au journal de l'instance", async () => {
    const morelAdmin = new Client(auth)
    await morelAdmin.signIn('admin@cabinet-morel.test', PASSWORD)
    const res = await morelAdmin.post('/organization/invite-member', { email: 'intrus@exemple.test', role: 'viewer', organizationId: orgs.interne })
    expect(res.status).toBe(403)
    expect(lastAudit('member.invite')).toMatchObject({
      result: 'denied',
      actor: { email: 'admin@cabinet-morel.test' },
      organizationId: null,
      details: { requestedOrganizationId: orgs.interne, error: 'ORGANIZATION_NOT_ACTIVE' },
    })
  })

  it("l'état 2FA des membres n'est montré qu'aux rôles qui gèrent les membres", async () => {
    const interne = orgs.interne as string
    const asViewer = await listOrganizationMembers(pool, await userId('lecture@rmm.test'), interne)
    expect(asViewer.length).toBeGreaterThan(1)
    expect(asViewer.every((m) => m.twoFactorEnabled === null)).toBe(true)
    const asTechnician = await listOrganizationMembers(pool, await userId('tech@rmm.test'), interne)
    expect(asTechnician.every((m) => m.twoFactorEnabled === null)).toBe(true)
    const asOwner = await listOrganizationMembers(pool, await userId('admin@rmm.test'), interne)
    expect(asOwner.every((m) => typeof m.twoFactorEnabled === 'boolean')).toBe(true)
  })
})

describe("se faire passer pour un utilisateur (plugin admin)", () => {
  it("l'action faite sous l'identité d'un autre est auditée avec l'administrateur réel (impersonatedBy)", async () => {
    const admin = new Client(auth)
    await admin.signIn('admin@rmm.test', PASSWORD)
    const lectureId = await userId('lecture@rmm.test')
    const started = await admin.post('/admin/impersonate-user', { userId: lectureId })
    expect(started.status).toBe(200)
    expect((await admin.get('/get-session')).json.user.email).toBe('lecture@rmm.test')

    const adminId = await userId('admin@rmm.test')
    const res = await admin.post('/organization/invite-member', { email: 'via-imposture@exemple.test', role: 'viewer' })
    expect([res.status, res.json?.code]).toEqual([403, 'IMPERSONATION_FORBIDDEN'])
    // Issue #6 : l'ACTEUR est l'administrateur réel, le membre usurpé en détail.
    expect(lastAudit('auth.impersonation.denied')).toMatchObject({ result: 'denied', actor: { userId: adminId, email: 'admin@rmm.test' }, details: { requestedAction: 'member.invite', impersonatedBy: adminId, impersonatedUserId: lectureId } })
    expect((await admin.post('/admin/stop-impersonating')).status).toBe(200)
  })

  it("issue #6 : sous usurpation, aucun jeton d'API (/token 403) ; l'en-tête de /get-session ne porte ni organisation ni rôle", async () => {
    const admin = new Client(auth)
    await admin.signIn('admin@rmm.test', PASSWORD)
    expect((await admin.get('/token')).status).toBe(200)
    const lectureId = await userId('lecture@rmm.test')
    expect((await admin.post('/admin/impersonate-user', { userId: lectureId })).status).toBe(200)
    const token = await admin.get('/token')
    expect([token.status, token.json?.code]).toEqual([403, 'IMPERSONATION_FORBIDDEN'])
    const session = await admin.get('/get-session')
    const header = session.headers.get('set-auth-jwt')
    expect(header).toBeTruthy()
    expect(decodeJwt(header as string).payload).toMatchObject({ sub: lectureId, org_id: null, org_role: null, role: null, auth_time: null })
    expect((await admin.post('/admin/stop-impersonating')).status).toBe(200)
    expect((await admin.get('/token')).status).toBe(200)
  })

  it("issues #6 et #95 : début et fin de l'usurpation au journal de chaque organisation du membre, au nom de l'administrateur", async () => {
    const admin = new Client(auth)
    await admin.signIn('admin@rmm.test', PASSWORD)
    const adminId = await userId('admin@rmm.test')
    const techId = await userId('tech@rmm.test')
    const techOrgs = (await pool.query<{ organizationId: string }>(`select "organizationId" from "member" where "userId" = $1`, [techId])).rows.map((r) => r.organizationId)
    expect(techOrgs.length).toBeGreaterThan(0)
    const before = audit.entries.length
    expect((await admin.post('/admin/impersonate-user', { userId: techId })).status).toBe(200)
    expect((await admin.post('/admin/stop-impersonating')).status).toBe(200)
    const added = audit.entries.slice(before)
    for (const action of ['admin.impersonate-user', 'admin.stop-impersonating']) {
      const entries = added.filter((e) => e.action === action)
      // L'entrée de l'action elle-même, plus une entrée au journal de CHAQUE organisation du membre usurpé.
      expect(entries.length, action).toBe(techOrgs.length + 1)
      for (const org of techOrgs) expect(entries.some((e) => e.organizationId === org), `${action} ${org}`).toBe(true)
      for (const e of entries) expect(e, action).toMatchObject({ result: 'success', actor: { userId: adminId }, target: { type: 'user', id: techId } })
    }
  })
})

describe('invitation', () => {
  it("invitation → courriel → création du compte → acceptation, chaque étape auditée", async () => {
    const morelAdmin = new Client(auth)
    await morelAdmin.signIn('admin@cabinet-morel.test', PASSWORD)
    const invite = await morelAdmin.post('/organization/invite-member', { email: 'nouveau@cabinet-morel.test', role: 'technician', organizationId: orgs['cabinet-morel'] })
    expect(invite.status).toBe(200)
    expect(lastAudit('member.invite')).toMatchObject({ result: 'success', organizationId: orgs['cabinet-morel'], details: { email: 'nouveau@cabinet-morel.test', role: 'technician' } })

    const mail = mailer.sent.find((m) => m.to === 'nouveau@cabinet-morel.test')
    const link = mail?.text.match(/https?:\/\/\S+\/invitation\/([^?\s]+)\?k=([A-Za-z0-9_-]+)/)
    expect(link?.[1]).toBe(invite.json.id)
    const key = link?.[2] as string
    // La clé n'est rendue à celui qui invite ni par la réponse, ni par la liste des invitations.
    expect(JSON.stringify(invite.json)).not.toContain(key)
    expect(JSON.stringify((await morelAdmin.get(`/organization/list-invitations?organizationId=${orgs['cabinet-morel']}`)).json)).not.toContain(key)
    const info = await findPendingInvitation(pool, invite.json.id)
    expect(info).toMatchObject({ email: 'nouveau@cabinet-morel.test', organizationName: 'Cabinet Morel', role: 'technician', accountExists: false })

    // Connaître l'adresse d'un invité ne suffit pas : l'identifiant de SON invitation est exigé.
    const intruder = new Client(auth)
    const noId = await intruder.post('/sign-up/email', { email: 'nouveau@cabinet-morel.test', password: PASSWORD, name: 'Intrus' })
    expect([noId.status, noId.json.code]).toEqual([403, 'SIGN_UP_REQUIRES_INVITATION'])
    expect(lastAudit('auth.sign-up')).toMatchObject({ result: 'denied', details: { email: 'nouveau@cabinet-morel.test', error: 'SIGN_UP_REQUIRES_INVITATION' } })
    const other = await morelAdmin.post('/organization/invite-member', { email: 'autre@cabinet-morel.test', role: 'viewer', organizationId: orgs['cabinet-morel'] })
    expect(other.status).toBe(200)
    const wrongId = await intruder.post('/sign-up/email', { email: 'nouveau@cabinet-morel.test', password: PASSWORD, name: 'Intrus', invitationId: other.json.id })
    expect([wrongId.status, wrongId.json.code]).toEqual([403, 'SIGN_UP_REQUIRES_INVITATION'])
    expect((await pool.query(`select 1 from "user" where "email" = 'nouveau@cabinet-morel.test'`)).rowCount).toBe(0)

    // Issue #8 : celui qui invite connaît l'identifiant, pas la clé du courriel : il ne crée pas le compte.
    const inviterAttempt = await new Client(auth).post('/sign-up/email', { email: 'nouveau@cabinet-morel.test', password: PASSWORD, name: 'Faux', invitationId: invite.json.id })
    expect([inviterAttempt.status, inviterAttempt.json.code]).toEqual([403, 'SIGN_UP_REQUIRES_INVITATION'])
    const forgedKey = await new Client(auth).post('/sign-up/email', { email: 'nouveau@cabinet-morel.test', password: PASSWORD, name: 'Faux', invitationId: invite.json.id, invitationKey: `${key.slice(0, -2)}AA` })
    expect([forgedKey.status, forgedKey.json.code]).toEqual([403, 'SIGN_UP_REQUIRES_INVITATION'])
    expect((await pool.query(`select 1 from "user" where "email" = 'nouveau@cabinet-morel.test'`)).rowCount).toBe(0)

    const newcomer = new Client(auth)
    const signUp = await newcomer.post('/sign-up/email', { email: 'nouveau@cabinet-morel.test', password: PASSWORD, name: 'Nouveau Venu', invitationId: invite.json.id, invitationKey: key })
    expect(signUp.status).toBe(200)
    const verified = await pool.query(`select "emailVerified" from "user" where "email" = 'nouveau@cabinet-morel.test'`)
    expect(verified.rows[0]?.emailVerified).toBe(true)
    await newcomer.signIn('nouveau@cabinet-morel.test', PASSWORD)
    const accepted = await newcomer.post('/organization/accept-invitation', { invitationId: invite.json.id })
    expect(accepted.status).toBe(200)
    expect(lastAudit('invitation.accept')).toMatchObject({ result: 'success', actor: { email: 'nouveau@cabinet-morel.test' } })
    expect(await findPendingInvitation(pool, invite.json.id)).toBeNull()
    const role = await pool.query(`select m."role" from "member" m join "user" u on u."id" = m."userId" where u."email" = 'nouveau@cabinet-morel.test'`)
    expect(role.rows[0].role).toBe('technician')
  })
})

describe('inscription sur invitation expirée ou close', () => {
  it("une invitation expirée ou annulée ne permet pas de créer le compte", async () => {
    const morelAdmin = new Client(auth)
    await morelAdmin.signIn('admin@cabinet-morel.test', PASSWORD)
    const morel = orgs['cabinet-morel'] as string
    const expired = await morelAdmin.post('/organization/invite-member', { email: 'expire@cabinet-morel.test', role: 'viewer', organizationId: morel })
    expect(expired.status).toBe(200)
    await pool.query(`update "invitation" set "expiresAt" = now() - interval '1 minute' where "id" = $1`, [expired.json.id])
    const late = await new Client(auth).post('/sign-up/email', { email: 'expire@cabinet-morel.test', password: PASSWORD, name: 'En retard', invitationId: expired.json.id })
    expect([late.status, late.json.code]).toEqual([403, 'SIGN_UP_REQUIRES_INVITATION'])

    const canceled = await morelAdmin.post('/organization/invite-member', { email: 'annule@cabinet-morel.test', role: 'viewer', organizationId: morel })
    expect((await morelAdmin.post('/organization/cancel-invitation', { invitationId: canceled.json.id })).status).toBe(200)
    const closed = await new Client(auth).post('/sign-up/email', { email: 'annule@cabinet-morel.test', password: PASSWORD, name: 'Annulé', invitationId: canceled.json.id })
    expect([closed.status, closed.json.code]).toEqual([403, 'SIGN_UP_REQUIRES_INVITATION'])
    const created = await pool.query(`select 1 from "user" where "email" in ('expire@cabinet-morel.test', 'annule@cabinet-morel.test')`)
    expect(created.rowCount).toBe(0)
  })
})

describe('mot de passe oublié et double authentification', () => {
  it('lien de réinitialisation par courriel, nouveau mot de passe accepté', async () => {
    const anon = new Client(auth)
    expect((await anon.post('/request-password-reset', { email: 'lecture@rmm.test', redirectTo: '/reset-password' })).status).toBe(200)
    const mail = mailer.sent.filter((m) => m.to === 'lecture@rmm.test').at(-1)
    const token = mail?.text.match(/reset-password\/([^?\s]+)/)?.[1]
    expect(token).toBeTruthy()
    const newPassword = `${PASSWORD}-neuf`
    expect((await anon.post('/reset-password', { newPassword, token })).status).toBe(200)
    await new Client(auth).signIn('lecture@rmm.test', newPassword)
    expect(lastAudit('user.password.reset')?.result).toBe('success')
  })

  it('activation TOTP puis connexion en deux étapes', async () => {
    const user = new Client(auth)
    await user.signIn('tech@rmm.test', PASSWORD)
    const enabled = await user.post('/two-factor/enable', { password: PASSWORD })
    expect(enabled.status).toBe(200)
    const secret = new URL(enabled.json.totpURI).searchParams.get('secret') as string
    expect((await user.post('/two-factor/verify-totp', { code: totp(secret) })).status).toBe(200)

    const next = new Client(auth)
    const first = await next.post('/sign-in/email', { email: 'tech@rmm.test', password: PASSWORD })
    expect(first.json.twoFactorRedirect).toBe(true)
    expect((await next.get('/get-session')).json).toBeNull()
    expect((await next.post('/two-factor/verify-totp', { code: '000000' })).status).toBe(401)
    const second = await next.post('/two-factor/verify-totp', { code: totp(secret) })
    expect(second.status).toBe(200)
    expect((await next.get('/get-session')).json.user.email).toBe('tech@rmm.test')
    expect(lastAudit('auth.two-factor')).toMatchObject({ result: 'success' })

    // « Mode sudo » : sur une session ouverte depuis 20 minutes, un code TOTP rajeunit `auth_time` sans
    // reconnexion ; un code faux ne change rien.
    const sessionToken = (await next.get('/get-session')).json.session.token as string
    await pool.query(`update "session" set "createdAt" = now() - interval '20 minutes' where "token" = $1`, [sessionToken])
    const stale = decodeJwt((await next.get('/token')).json.token as string).payload.auth_time as number
    expect(stale).toBeLessThanOrEqual(Math.floor(Date.now() / 1000) - 19 * 60)
    next.ip = uniqueTestIp() // limitation de Better Auth : 3 requêtes /two-factor/* par 10 s et par adresse
    expect((await next.post('/two-factor/verify-totp', { code: '000000' })).status).toBe(401)
    expect(decodeJwt((await next.get('/token')).json.token as string).payload.auth_time).toBe(stale)
    const before = Math.floor(Date.now() / 1000)
    expect((await next.post('/two-factor/verify-totp', { code: totp(secret) })).status).toBe(200)
    expect((await next.get('/get-session')).json.session.token).toBe(sessionToken) // même session
    expect(decodeJwt((await next.get('/token')).json.token as string).payload.auth_time).toBeGreaterThanOrEqual(before)
    expect(lastAudit('auth.two-factor')).toMatchObject({ result: 'success' })

    // Codes faux en série sur une session ouverte : fermée au STEP_UP_MAX_FAILURES-ième.
    const third = new Client(auth)
    await third.post('/sign-in/email', { email: 'tech@rmm.test', password: PASSWORD })
    expect((await third.post('/two-factor/verify-totp', { code: totp(secret) })).status).toBe(200)
    for (let i = 1; i <= STEP_UP_MAX_FAILURES; i++) {
      third.ip = uniqueTestIp()
      expect((await third.post('/two-factor/verify-totp', { code: '000000' })).status).toBe(401)
      if (i < STEP_UP_MAX_FAILURES) expect((await third.get('/get-session')).json?.user.email).toBe('tech@rmm.test')
    }
    expect((await third.get('/get-session')).json).toBeNull()
    expect((await next.get('/get-session')).json.user.email).toBe('tech@rmm.test') // les autres sessions restent
  })
})
