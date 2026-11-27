// Better Auth réel sur PostgreSQL : connexion, double authentification, organisations, invitations,
// droits (S10), cloisonnement (S7/C3 pour les membres), jeton de la couture (ADR 0002) et audit (S8).
import { createPublicKey, randomBytes, verify } from 'node:crypto'

import pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { findPendingInvitation, listOrganizationMembers, NotAMemberError } from '../../server/lib/console-queries'
import { createMemoryMailer } from '../../server/lib/mailer'
import { migrate } from '../../server/scripts/migrate'
import { seed } from '../../server/scripts/seed'
import { BASE_URL, Client, totp } from './helpers'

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
  pool = new pg.Pool({ connectionString: url, max: 4 })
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
    const admin = new Client(auth)
    await admin.signIn('admin@rmm.test', PASSWORD)
    const s = await admin.get('/get-session')
    expect(s.json.session.activeOrganizationId).toBeTruthy()
    expect(lastAudit('auth.sign-in')).toMatchObject({ result: 'success', actor: { email: 'admin@rmm.test' }, ip: '127.0.0.1' })
  })

  it('mauvais mot de passe : refus et entrée d\'audit en échec', async () => {
    const c = new Client(auth, '203.0.113.9')
    const res = await c.post('/sign-in/email', { email: 'admin@rmm.test', password: 'mauvais-mot-de-passe' })
    expect(res.status).toBe(401)
    expect(lastAudit('auth.sign-in')).toMatchObject({ result: 'failure', details: { email: 'admin@rmm.test' }, ip: '203.0.113.9' })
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
    await admin.signIn('admin@rmm.test', PASSWORD)
    await admin.post('/organization/set-active', { organizationId: orgs['cabinet-morel'] })
    const token = (await admin.get('/token')).json.token as string
    const { header, payload } = decodeJwt(token)
    expect(header.alg).toBe('EdDSA')
    expect(payload).toMatchObject({ email: 'admin@rmm.test', role: 'admin', org_id: orgs['cabinet-morel'], org_role: 'owner', iss: ISSUER, aud: AUDIENCE, sub: await userId('admin@rmm.test') })
    expect(payload.exp - payload.iat).toBe(900)

    const jwks = (await admin.get('/jwks')).json as { keys: { kid: string }[] }
    const jwk = jwks.keys.find((k) => k.kid === header.kid)
    expect(jwk).toBeTruthy()
    const [h, p, sig] = token.split('.')
    const ok = verify(null, Buffer.from(`${h}.${p}`), createPublicKey({ key: jwk as never, format: 'jwk' }), Buffer.from(sig ?? '', 'base64url'))
    expect(ok).toBe(true)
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
    expect(lastAudit('member.role.update')).toMatchObject({ result: 'failure', actor: { email: 'tech@rmm.test' }, target: { type: 'member', id: viewerMember } })

    const invite = await tech.post('/organization/invite-member', { email: 'x@exemple.test', role: 'viewer', organizationId: orgs.interne })
    expect(invite.status).toBe(403)
    expect(lastAudit('member.invite')).toMatchObject({ result: 'failure', actor: { email: 'tech@rmm.test' } })

    const remove = await tech.post('/organization/remove-member', { memberIdOrEmail: viewerMember, organizationId: orgs.interne })
    // Better Auth répond 401 (« non autorisé à retirer ce membre ») sur ce chemin, 403 sur les autres.
    expect([401, 403]).toContain(remove.status)
    expect(lastAudit('member.remove')).toMatchObject({ result: 'failure', actor: { email: 'tech@rmm.test' } })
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
    const link = mail?.text.match(/https?:\/\/\S+\/invitation\/(\S+)/)
    expect(link?.[1]).toBe(invite.json.id)
    const info = await findPendingInvitation(pool, invite.json.id)
    expect(info).toMatchObject({ email: 'nouveau@cabinet-morel.test', organizationName: 'Cabinet Morel', role: 'technician', accountExists: false })

    const newcomer = new Client(auth)
    const signUp = await newcomer.post('/sign-up/email', { email: 'nouveau@cabinet-morel.test', password: PASSWORD, name: 'Nouveau Venu' })
    expect(signUp.status).toBe(200)
    await newcomer.signIn('nouveau@cabinet-morel.test', PASSWORD)
    const accepted = await newcomer.post('/organization/accept-invitation', { invitationId: invite.json.id })
    expect(accepted.status).toBe(200)
    expect(lastAudit('invitation.accept')).toMatchObject({ result: 'success', actor: { email: 'nouveau@cabinet-morel.test' } })
    expect(await findPendingInvitation(pool, invite.json.id)).toBeNull()
    const role = await pool.query(`select m."role" from "member" m join "user" u on u."id" = m."userId" where u."email" = 'nouveau@cabinet-morel.test'`)
    expect(role.rows[0].role).toBe('technician')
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
  })
})
