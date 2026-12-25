// Non-régression des correctifs de sécurité de la console (audits Mythos, campagnes 291126 et 041226) :
// - #56 : MCP coupé, le serveur d'autorisation OAuth répond 404 (inscription anonyme comprise) ;
// - #90 : une organisation ne se supprime qu'une fois son parc vidé ;
// - #21 : retrait ou changement de rôle d'un membre désigné par deux champs : refusé ;
// - #24 : chaque chemin modifiant de Better Auth est audité ou déclaré sans audit ; une action
//   d'administration de l'instance qui ne peut être auditée répond par une erreur ;
// - #105 (campagne 071226) : pendant une session de dépannage visuel d'un agent IA pour la personne, sa
//   console ne modifie rien (refus par défaut, échec fermé) ; #49 : chaque route modifiante hors liste
//   permise est refusée et chaque refus audité, la connexion et la déconnexion restent possibles.
// - #298 (campagne 211226) : même règle sur les routes Nitro de la console (onboarding, revue des
//   déclarations), par le middleware `01.ai-session-guard.ts`.
// Better Auth réel sur PostgreSQL ; le parc (schéma `rmm` des services Rust) est simulé dans un schéma
// propre à la suite, avec les seules colonnes que lit la console.
import { randomBytes } from 'node:crypto'

import { createApp, createRouter, toWebHandler } from 'h3'
import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createAiSessionGuardHandler } from '../../server/lib/ai-session-guard'
import { AI_SESSION_REFUSAL_ACTION, createMemoryAuditSink, describeAuthAction, UNAUDITED_MUTATING_PATHS, type AuditEntry, type AuditSink } from '../../server/lib/audit'
import { createAuth, isAiSessionGuarded, type Auth } from '../../server/lib/auth'
import { checkSchemaName, createPool } from '../../server/lib/db'
import { createMemoryMailer } from '../../server/lib/mailer'
import { createIssuerMetadataHandler, createProtectedResourceHandler } from '../../server/lib/mcp-handlers'
import { isOpenOAuthPath } from '../../server/lib/mcp-oauth'
import type { CompanyRecord } from '../../server/lib/onboarding/company-registry'
import { createFakeESignProvider } from '../../server/lib/onboarding/esign'
import { createOnboardingContractHandler, createOnboardingReviewHandler, createOnboardingStartHandler, createOnboardingUsageHandler } from '../../server/lib/onboarding/handlers'
import { createOnboardingService } from '../../server/lib/onboarding/service'
import { createAiSessionReader, createOrgRemnantsReader } from '../../server/lib/rmm-schema'
import { migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client } from './helpers'

const RUN = randomBytes(4).toString('hex')
const PASSWORD = `Secu-${randomBytes(9).toString('base64url')}!3`
const FLEET = checkSchemaName(`secu_test_${RUN}`)
const config = { baseUrl: BASE_URL, secret: randomBytes(32).toString('base64url'), jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false }
const email = (key: string) => `${key}-${RUN}@securite.example`

let pool: pg.Pool
let auth: Auth
const memory = createMemoryAuditSink()
/** Puits d'audit qui échoue à la demande (base d'audit indisponible). */
let auditBroken = false
const audit: AuditSink & { entries: AuditEntry[] } = {
  entries: memory.entries,
  async record(entry) {
    if (auditBroken) throw new Error('base d’audit indisponible')
    await memory.record(entry)
  },
}
const users: Record<string, string> = {}
const orgs: Record<string, string> = {}
/** Clés JWKS des autres suites (chiffrées avec LEUR secret), mises de côté puis remises. */
let savedJwks: unknown[] = []

async function ensureUser(key: string, role: string): Promise<string> {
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

async function memberIdOf(organizationId: string, key: string): Promise<string> {
  const res = await pool.query<{ id: string }>(`select "id" from "member" where "organizationId" = $1 and "userId" = $2`, [organizationId, users[key]])
  return res.rows[0]?.id ?? ''
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  // Le plugin `jwt` signe avec la clé la plus récente : une clé d'une autre suite, chiffrée avec un autre
  // secret, ferait échouer `/token` et `/get-session` (même précaution que c3-console.spec.ts).
  savedJwks = (await pool.query(`select * from "jwks"`)).rows
  await pool.query(`delete from "jwks"`)
  // Parc simulé : colonnes lues par `createOrgRemnantsReader` (définitions réelles : migrations 0001,
  // 0002, 0005, 0007, 0011, 0019, 0021 de crates/server-core).
  await pool.query(`
    create schema ${FLEET};
    create table ${FLEET}.machines (organization_id text not null, deleted_at timestamptz);
    create table ${FLEET}.deployments (organization_id text not null, status text not null);
    create table ${FLEET}.agent_update_campaigns (organization_id text not null, status text not null);
    create table ${FLEET}.enrollment_tokens (organization_id text not null, expires_at timestamptz not null, max_uses int not null, use_count int not null default 0, revoked_at timestamptz);
    create table ${FLEET}.agent_download_links (organization_id text not null, expires_at timestamptz not null);
    create table ${FLEET}.agent_download_pages (organization_id text not null, enabled boolean not null);
    create table ${FLEET}.ai_action_request (requested_by text not null, kind text not null, status text not null,
      duration_minutes integer, session_closed_at timestamptz, decided_at timestamptz);`)
  // MCP coupé (config sans `mcpEnabled`) : défaut d'une installation qui n'a pas posé RMM_MCP_RESOURCE.
  auth = createAuth({ config, pool, mailer: createMemoryMailer(), audit, orgRemnants: createOrgRemnantsReader(pool, FLEET), aiSessions: createAiSessionReader(pool, FLEET) })
  users.admin = await ensureUser('admin', 'admin')
  users.owner = await ensureUser('owner', 'user')
  users.manager = await ensureUser('manager', 'user')
  users.viewer = await ensureUser('viewer', 'user')
  users.target = await ensureUser('target', 'user')
  const created = await auth.api.createOrganization({ body: { name: `Sécurité ${RUN}`, slug: `secu-${RUN}`, userId: users.owner, metadata: { rmm: { kind: 'client' } } } })
  if (!created) throw new Error('organisation non créée')
  orgs.a = created.id
  await auth.api.addMember({ body: { userId: users.manager as string, role: 'admin', organizationId: orgs.a } })
  await auth.api.addMember({ body: { userId: users.viewer as string, role: 'viewer', organizationId: orgs.a } })
})

afterAll(async () => {
  if (!pool) return
  const userIds = Object.values(users)
  const orgIds = Object.values(orgs)
  await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [orgIds, userIds])
  await pool.query(`delete from "invitation" where "organizationId" = any($1)`, [orgIds])
  await pool.query(`delete from "organization" where "id" = any($1)`, [orgIds])
  await pool.query(`delete from "session" where "userId" = any($1)`, [userIds])
  await pool.query(`delete from "account" where "userId" = any($1)`, [userIds])
  await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
  await pool.query(`drop schema if exists ${FLEET} cascade`)
  await pool.query(`delete from "jwks"`)
  await pool.query(`insert into "jwks" select * from json_populate_recordset(null::"jwks", $1::json)`, [JSON.stringify(savedJwks)])
  await pool.end()
})

describe('#56 : MCP coupé, serveur d’autorisation OAuth absent', () => {
  it('inscription anonyme, autorisation, jeton et découverte répondent 404 ; aucun client créé', async () => {
    const before = await pool.query<{ n: number }>(`select count(*)::int as n from "oauthClient"`)
    const anonymous = new Client(auth)
    const register = await anonymous.post('/oauth2/register', {
      client_name: `Inscription ${RUN}`,
      redirect_uris: ['http://127.0.0.1:53682/callback'],
      token_endpoint_auth_method: 'none',
      grant_types: ['authorization_code', 'refresh_token'],
      response_types: ['code'],
    })
    expect(register.status).toBe(404)
    const owner = await signedIn('owner')
    const authorize = await owner.get(`/oauth2/authorize?${new URLSearchParams({ response_type: 'code', client_id: 'x', redirect_uri: 'http://127.0.0.1:53682/callback', code_challenge: 'x', code_challenge_method: 'S256' })}`)
    expect(authorize.status).toBe(404)
    const token = await auth.handler(
      new Request(`${BASE_URL}/api/auth/oauth2/token`, {
        method: 'POST',
        headers: { 'content-type': 'application/x-www-form-urlencoded', 'x-rmm-client-ip': anonymous.ip },
        body: new URLSearchParams({ grant_type: 'refresh_token', refresh_token: 'x', client_id: 'x' }).toString(),
      }),
    )
    expect(token.status).toBe(404)
    for (const path of ['/.well-known/openid-configuration', '/.well-known/oauth-authorization-server']) {
      expect((await anonymous.get(path)).status, path).toBe(404)
    }
    const after = await pool.query<{ n: number }>(`select count(*)::int as n from "oauthClient"`)
    expect(after.rows[0]?.n).toBe(before.rows[0]?.n)
    // Rien n'est écrit au journal : un anonyme ne le remplit pas sur une installation sans MCP.
    expect(audit.entries.some((e) => e.action === 'mcp_client.register' && e.details.clientName === `Inscription ${RUN}`)).toBe(false)
    // Le jeton de la couture (ADR 0002) et ses clés publiques ne dépendent pas du MCP.
    expect((await owner.get('/token')).status).toBe(200)
    expect((await anonymous.get('/jwks')).status).toBe(200)
  })

  it('documents de découverte servis par Nitro à la racine : 404', async () => {
    const router = createRouter()
    router.get('/.well-known/oauth-protected-resource', createProtectedResourceHandler({ auth: () => auth, enabled: () => false, resource: () => `${BASE_URL}/mcp` }))
    router.get('/.well-known/oauth-authorization-server', createIssuerMetadataHandler({ auth: () => auth, enabled: () => false, document: 'oauth-authorization-server' }))
    router.get('/.well-known/openid-configuration', createIssuerMetadataHandler({ auth: () => auth, enabled: () => false, document: 'openid-configuration' }))
    const app = createApp()
    app.use(router)
    const web = toWebHandler(app)
    for (const path of ['/.well-known/oauth-protected-resource', '/.well-known/oauth-authorization-server', '/.well-known/openid-configuration']) {
      expect((await web(new Request(`${BASE_URL}${path}`))).status, path).toBe(404)
    }
  })
})

describe('#90 : supprimer une organisation exige un parc vide', () => {
  it('machine, jeton d’enrôlement, déploiement… : 409 ORGANIZATION_NOT_EMPTY, rien supprimé ; parc vidé : supprimée', async () => {
    const doomed = await auth.api.createOrganization({ body: { name: `À supprimer ${RUN}`, slug: `secu-del-${RUN}`, userId: users.owner, metadata: { rmm: { kind: 'client' } } } })
    if (!doomed) throw new Error('organisation non créée')
    orgs.doomed = doomed.id
    const id = doomed.id
    await pool.query(`insert into ${FLEET}.machines (organization_id) values ($1)`, [id])
    await pool.query(`insert into ${FLEET}.enrollment_tokens (organization_id, expires_at, max_uses) values ($1, now() + interval '1 day', 5)`, [id])
    await pool.query(`insert into ${FLEET}.deployments (organization_id, status) values ($1, 'scheduled'), ($1, 'completed')`, [id])
    await pool.query(`insert into ${FLEET}.agent_update_campaigns (organization_id, status) values ($1, 'running')`, [id])
    await pool.query(`insert into ${FLEET}.agent_download_links (organization_id, expires_at) values ($1, now() + interval '1 hour')`, [id])
    await pool.query(`insert into ${FLEET}.agent_download_pages (organization_id, enabled) values ($1, true)`, [id])

    const owner = await signedIn('owner')
    expect((await owner.post('/organization/set-active', { organizationId: id })).status).toBe(200)
    const refused = await owner.post('/organization/delete', { organizationId: id })
    expect([refused.status, refused.json?.code]).toEqual([409, 'ORGANIZATION_NOT_EMPTY'])
    expect(refused.json?.remaining).toEqual(['machines', 'deployments', 'agent_update_campaigns', 'enrollment_tokens', 'agent_download_links', 'agent_download_pages'])
    expect((await pool.query(`select 1 from "organization" where "id" = $1`, [id])).rowCount).toBe(1)
    // Refusé AVANT l'endpoint : l'organisation active de la session est intacte.
    expect((await owner.get('/get-session')).json?.session?.activeOrganizationId).toBe(id)
    expect([...audit.entries].reverse().find((e) => e.action === 'organization.delete')).toMatchObject({ result: 'failure', organizationId: id, details: { error: 'ORGANIZATION_NOT_EMPTY' } })

    // Ce qui ne retient plus : machine retirée, jeton révoqué ou épuisé, lien échu, page désactivée,
    // déploiement et campagne terminés.
    await pool.query(`update ${FLEET}.machines set deleted_at = now() where organization_id = $1`, [id])
    await pool.query(`update ${FLEET}.enrollment_tokens set use_count = max_uses where organization_id = $1`, [id])
    await pool.query(`update ${FLEET}.deployments set status = 'cancelled' where organization_id = $1 and status = 'scheduled'`, [id])
    await pool.query(`update ${FLEET}.agent_update_campaigns set status = 'stopped' where organization_id = $1`, [id])
    await pool.query(`update ${FLEET}.agent_download_links set expires_at = now() - interval '1 minute' where organization_id = $1`, [id])
    await pool.query(`update ${FLEET}.agent_download_pages set enabled = false where organization_id = $1`, [id])
    const deleted = await owner.post('/organization/delete', { organizationId: id })
    expect(deleted.status, JSON.stringify(deleted.json)).toBe(200)
    expect((await pool.query(`select 1 from "organization" where "id" = $1`, [id])).rowCount).toBe(0)
  })

  it('le parc d’une autre organisation ne retient pas la suppression (filtre par organisation, C1)', async () => {
    const reader = createOrgRemnantsReader(pool, FLEET)
    await pool.query(`insert into ${FLEET}.machines (organization_id) values ('org-voisine-${RUN}')`)
    expect(await reader.remnants(`org-voisine-${RUN}`)).toEqual(['machines'])
    expect(await reader.remnants(orgs.a as string)).toEqual([])
  })

  it('schéma rmm absent (services Rust pas encore migrés) : rien ne retient', async () => {
    expect(await createOrgRemnantsReader(pool, checkSchemaName(`secu_absent_${RUN}`)).remnants(orgs.a as string)).toEqual([])
  })
})

describe('#21 : membre désigné par deux champs', () => {
  it('retrait {memberId: lecteur, memberIdOrEmail: propriétaire} : 400, le propriétaire reste', async () => {
    const manager = await signedIn('manager')
    expect((await manager.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
    const ownerMember = await memberIdOf(orgs.a as string, 'owner')
    const viewerMember = await memberIdOf(orgs.a as string, 'viewer')
    const res = await manager.post('/organization/remove-member', { memberId: viewerMember, memberIdOrEmail: ownerMember, organizationId: orgs.a })
    expect([res.status, res.json?.code]).toEqual([400, 'AMBIGUOUS_MEMBER_REFERENCE'])
    expect((await pool.query(`select 1 from "member" where "id" = $1`, [ownerMember])).rowCount).toBe(1)
    expect((await pool.query(`select 1 from "member" where "id" = $1`, [viewerMember])).rowCount).toBe(1)
    // Seul `memberIdOrEmail` est lu pour un retrait : le propriétaire visé ainsi est protégé.
    const direct = await manager.post('/organization/remove-member', { memberIdOrEmail: ownerMember, organizationId: orgs.a })
    expect([direct.status, direct.json?.code]).toEqual([403, 'ONLY_OWNER_MANAGES_OWNERS'])
  })

  it('changement de rôle avec memberIdOrEmail en plus : 400', async () => {
    const manager = await signedIn('manager')
    expect((await manager.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
    const res = await manager.post('/organization/update-member-role', { memberId: await memberIdOf(orgs.a as string, 'viewer'), memberIdOrEmail: await memberIdOf(orgs.a as string, 'owner'), role: 'viewer', organizationId: orgs.a })
    expect([res.status, res.json?.code]).toEqual([400, 'AMBIGUOUS_MEMBER_REFERENCE'])
  })
})

describe('#24 : actions sensibles auditées', () => {
  it('chaque chemin modifiant (POST) de Better Auth est audité, ou déclaré sans audit avec sa raison', () => {
    const missing: string[] = []
    for (const endpoint of Object.values(auth.api as Record<string, { path?: unknown; options?: { method?: unknown } }>)) {
      const path = endpoint?.path
      if (typeof path !== 'string') continue
      const declared = endpoint.options?.method
      const methods = (Array.isArray(declared) ? declared : [declared]).map(String)
      if (!methods.includes('POST') && !methods.includes('*')) continue
      // Gestion des clients OAuth : fermée (404, c3-console.spec.ts), rien à auditer.
      if (!isOpenOAuthPath(path)) continue
      if (describeAuthAction(path, undefined, undefined) || UNAUDITED_MUTATING_PATHS[path]) continue
      missing.push(path)
    }
    expect(missing).toEqual([])
  })

  it('révocation de sessions et sortie d’usurpation : auditées', async () => {
    const admin = await signedIn('admin')
    expect((await admin.post('/admin/revoke-user-sessions', { userId: users.target })).status).toBe(200)
    expect([...audit.entries].reverse().find((e) => e.action === 'admin.revoke-user-sessions')).toMatchObject({ result: 'success', actor: { userId: users.admin }, target: { id: users.target } })
    const viewer = await signedIn('viewer')
    expect((await viewer.post('/revoke-other-sessions')).status).toBe(200)
    expect([...audit.entries].reverse().find((e) => e.action === 'user.revoke-other-sessions')).toMatchObject({ result: 'success', actor: { userId: users.viewer } })
  })

  it('action d’administration de l’instance dont l’audit échoue : erreur AUDIT_WRITE_FAILED ; ailleurs, au mieux', async () => {
    const admin = await signedIn('admin')
    const viewer = new Client(auth)
    auditBroken = true
    try {
      const res = await admin.post('/admin/set-role', { userId: users.target, role: 'user' })
      expect([res.status, res.json?.code]).toEqual([500, 'AUDIT_WRITE_FAILED'])
      // Connexion (action de compte) : l'échec d'écriture est journalisé, la connexion aboutit.
      expect((await viewer.post('/sign-in/email', { email: email('viewer'), password: PASSWORD })).status).toBe(200)
    } finally {
      auditBroken = false
    }
  })
})

describe('#105 : session de dépannage visuel d’un agent IA, la console de la personne ne modifie rien', () => {
  /** Demande `desktop_session` de la personne, dans l'état voulu ; rendue pour être retirée. */
  async function aiSession(key: string, status: string, opts: { closed?: boolean; decidedMinutesAgo?: number } = {}) {
    await pool.query(
      `insert into ${FLEET}.ai_action_request (requested_by, kind, status, duration_minutes, session_closed_at, decided_at)
       values ($1, 'desktop_session', $2, 10, $3, now() - make_interval(mins => $4))`,
      [users[key], status, opts.closed ? new Date() : null, opts.decidedMinutesAgo ?? 1],
    )
  }
  async function clearAiSessions() {
    await pool.query(`delete from ${FLEET}.ai_action_request`)
  }
  async function invitationsTo(address: string): Promise<number> {
    const res = await pool.query<{ n: number }>(`select count(*)::int as n from "invitation" where lower("email") = lower($1)`, [address])
    return res.rows[0]?.n ?? 0
  }

  it('invitation d’un administrateur, changement de rôle et retrait refusés tant que la session est ouverte ; rien n’est créé', async () => {
    await clearAiSessions()
    const owner = await signedIn('owner')
    expect((await owner.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
    await aiSession('owner', 'approved')
    const intruder = `intrus-${RUN}@exemple.test`
    const before = audit.entries.length
    const invite = await owner.post('/organization/invite-member', { email: intruder, role: 'admin', organizationId: orgs.a })
    expect([invite.status, invite.json?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    expect(await invitationsTo(intruder)).toBe(0)
    const promote = await owner.post('/organization/update-member-role', { memberId: await memberIdOf(orgs.a as string, 'viewer'), role: 'admin', organizationId: orgs.a })
    expect([promote.status, promote.json?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    const remove = await owner.post('/organization/remove-member', { memberIdOrEmail: email('viewer'), organizationId: orgs.a })
    expect([remove.status, remove.json?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    const roles = await pool.query<{ role: string }>(`select "role" from "member" where "organizationId" = $1 and "userId" = $2`, [orgs.a, users.viewer])
    expect(roles.rows[0]?.role).toBe('viewer')
    // Chaque refus est audité.
    expect(audit.entries.slice(before).filter((e) => e.result !== 'success').length).toBeGreaterThanOrEqual(3)
    // Lectures et chemins toujours permis : la personne voit sa console et peut changer d'organisation.
    expect((await owner.get('/get-session')).status).toBe(200)
    expect((await owner.get('/token')).status).toBe(200)
    expect((await owner.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
    await clearAiSessions()
  })

  it('administration de l’instance refusée pour un administrateur dont un agent IA tient un poste', async () => {
    await clearAiSessions()
    const admin = await signedIn('admin')
    await aiSession('admin', 'approved')
    const created = await admin.post('/admin/create-user', { email: `cree-${RUN}@exemple.test`, password: PASSWORD, name: 'créé', role: 'user' })
    expect([created.status, created.json?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    const password = await admin.post('/admin/set-user-password', { userId: users.target, newPassword: PASSWORD })
    expect([password.status, password.json?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    const exists = await pool.query(`select 1 from "user" where "email" = $1`, [`cree-${RUN}@exemple.test`])
    expect(exists.rowCount).toBe(0)
    await clearAiSessions()
  })

  it('une demande en cours de validation compte déjà ; une session close, échue ou d’une autre personne ne bloque pas', async () => {
    const owner = await signedIn('owner')
    expect((await owner.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
    const invite = (address: string) => owner.post('/organization/invite-member', { email: address, role: 'viewer', organizationId: orgs.a })

    await clearAiSessions()
    await aiSession('owner', 'approving')
    expect((await invite(`attente-${RUN}@exemple.test`)).json?.code).toBe('AI_SESSION_OPEN')

    await clearAiSessions()
    await aiSession('owner', 'approved', { closed: true })
    await aiSession('owner', 'approved', { decidedMinutesAgo: 12 }) // 10 minutes + 1 de marge : échue
    await aiSession('owner', 'refused')
    await aiSession('manager', 'approved')
    const allowed = await invite(`libre-${RUN}@exemple.test`)
    expect(allowed.status, JSON.stringify(allowed.json)).toBe(200)
    expect(await invitationsTo(`libre-${RUN}@exemple.test`)).toBe(1)
    await clearAiSessions()
  })

  it('état des sessions illisible : refus (échec fermé), déconnexion toujours permise', async () => {
    const broken = createAuth({
      config,
      pool,
      mailer: createMemoryMailer(),
      audit,
      orgRemnants: createOrgRemnantsReader(pool, FLEET),
      aiSessions: {
        async openFor() {
          throw new Error('base indisponible')
        },
      },
    })
    const client = new Client(broken)
    await client.signIn(email('owner'), PASSWORD)
    expect((await client.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
    const invite = await client.post('/organization/invite-member', { email: `ferme-${RUN}@exemple.test`, role: 'viewer', organizationId: orgs.a })
    expect([invite.status, invite.json?.code]).toEqual([503, 'AI_SESSION_STATE_UNAVAILABLE'])
    expect(await invitationsTo(`ferme-${RUN}@exemple.test`)).toBe(0)
    expect((await client.post('/sign-out')).status).toBe(200)
  })

  it('garde par défaut : toute écriture et tout le serveur d’autorisation OAuth, sauf la liste permise', () => {
    expect(isAiSessionGuarded('POST', '/organization/invite-member')).toBe(true)
    expect(isAiSessionGuarded('POST', '/une-route-ajoutee-plus-tard')).toBe(true)
    expect(isAiSessionGuarded('DELETE', '/organization/delete')).toBe(true)
    expect(isAiSessionGuarded('GET', '/oauth2/authorize')).toBe(true)
    expect(isAiSessionGuarded('POST', '/oauth2/consent')).toBe(true)
    expect(isAiSessionGuarded('GET', '/get-session')).toBe(false)
    expect(isAiSessionGuarded('POST', '/sign-out')).toBe(false)
    expect(isAiSessionGuarded('POST', '/revoke-other-sessions')).toBe(false)
    // Appel interne (`auth.api.*`) : pas de requête HTTP, pas de navigateur.
    expect(isAiSessionGuarded(undefined, '/organization/invite-member')).toBe(false)
    // #49 : se connecter reste permis ; reconfirmer une session ouverte par un code TOTP, non.
    expect(isAiSessionGuarded('POST', '/sign-in/email')).toBe(false)
    expect(isAiSessionGuarded('POST', '/two-factor/verify-totp')).toBe(true)
  })

  it('#49 : chaque route modifiante de Better Auth hors liste permise est refusée et auditée pendant la session', async () => {
    // MCP servi : le serveur d'autorisation OAuth existe, ses routes passent donc par la garde.
    const served = createAuth({
      config: { ...config, mcpEnabled: true },
      pool,
      mailer: createMemoryMailer(),
      audit,
      orgRemnants: createOrgRemnantsReader(pool, FLEET),
      aiSessions: createAiSessionReader(pool, FLEET),
    })
    const owner = new Client(served)
    await owner.signIn(email('owner'), PASSWORD)
    expect((await owner.post('/organization/set-active', { organizationId: orgs.a })).status).toBe(200)
    await clearAiSessions()
    await aiSession('owner', 'approved')
    const before = audit.entries.length

    type Endpoint = { path?: unknown; options?: { method?: unknown; metadata?: Record<string, unknown> } }
    const refused: { method: string; path: string }[] = []
    const wrong: string[] = []
    for (const endpoint of Object.values(served.api as Record<string, Endpoint>)) {
      const path = endpoint?.path
      if (typeof path !== 'string') continue
      // Point réservé au serveur (`auth.api.*`), non servi en HTTP.
      const metadata = endpoint.options?.metadata ?? {}
      if (metadata.SERVER_ONLY === true || metadata.scope === 'server') continue
      const declared = endpoint.options?.method
      const methods = (Array.isArray(declared) ? declared : [declared]).map((m) => String(m).toUpperCase())
      const write = methods.find((m) => !['GET', 'HEAD', 'OPTIONS'].includes(m))
      const method = write === '*' ? 'POST' : (write ?? (path.startsWith('/oauth2/') ? 'GET' : null))
      if (!method || !isAiSessionGuarded(method, path)) continue
      const url = `/api/auth${path.replace(/:[^/]+/g, 'x')}`
      // Point qui n'accepte que des formulaires (protocole OAuth) : corps vide encodé comme tel.
      const types = metadata.allowedMediaTypes
      const formOnly = Array.isArray(types) && !types.includes('application/json')
      const handler = (request: Request) => {
        if (!formOnly || method === 'GET') return served.handler(request)
        const headers = new Headers(request.headers)
        headers.set('content-type', 'application/x-www-form-urlencoded')
        return served.handler(new Request(request.url, { method: request.method, headers, body: '' }))
      }
      const res = await owner.send(handler, method as 'GET' | 'POST' | 'DELETE' | 'PUT' | 'PATCH', url, method === 'GET' ? undefined : {})
      if (res.status !== 409 || res.json?.code !== 'AI_SESSION_OPEN') wrong.push(`${method} ${path} : ${res.status} ${JSON.stringify(res.json)}`)
      refused.push({ method, path })
    }
    expect(wrong).toEqual([])
    expect(refused.length, 'routes éprouvées').toBeGreaterThanOrEqual(30)
    for (const route of ['/organization/invite-member', '/organization/update-member-role', '/organization/remove-member', '/organization/update', '/admin/set-role', '/admin/impersonate-user', '/two-factor/disable', '/two-factor/get-totp-uri', '/update-user', '/oauth2/consent', '/oauth2/authorize']) {
      expect(refused.map((r) => r.path), route).toContain(route)
    }

    // Une entrée d'audit par refus, chemin décrit ou non (profil, URI du TOTP, autorisation OAuth…).
    const entries = audit.entries.slice(before).filter((e) => e.action === AI_SESSION_REFUSAL_ACTION)
    const unaudited = refused.filter(({ method, path }) => entries.filter((e) => e.details.path === path && e.details.method === method).length !== 1)
    expect(unaudited).toEqual([])
    expect(entries.length).toBe(refused.length)
    for (const entry of entries) {
      expect(entry).toMatchObject({ result: 'denied', actor: { userId: users.owner }, details: { error: 'AI_SESSION_OPEN' } })
    }
    // L'action demandée est reprise quand elle est connue.
    expect(entries.find((e) => e.details.path === '/organization/invite-member')?.details.requestedAction).toBe('member.invite')
    expect(entries.find((e) => e.details.path === '/update-user')?.details.requestedAction).toBeNull()
    await clearAiSessions()
  })

  it('#49 : se connecter, se reconnecter et se déconnecter restent possibles pendant la session', async () => {
    await clearAiSessions()
    await aiSession('owner', 'approved')
    const before = audit.entries.length
    const client = new Client(auth)
    const credentials = { email: email('owner'), password: PASSWORD }
    // Sans cookie, puis avec le cookie de session encore valide.
    expect((await client.post('/sign-in/email', credentials)).status).toBe(200)
    const again = await client.post('/sign-in/email', credentials)
    expect(again.status, JSON.stringify(again.json)).toBe(200)
    expect((await client.get('/get-session')).json?.user?.id).toBe(users.owner)
    // La console reste gelée : pas d'invitation, pas de reconfirmation de la session par un code TOTP.
    const invite = await client.post('/organization/invite-member', { email: `apres-connexion-${RUN}@exemple.test`, role: 'viewer', organizationId: orgs.a })
    expect([invite.status, invite.json?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    const stepUp = await client.post('/two-factor/verify-totp', { code: '000000' })
    expect([stepUp.status, stepUp.json?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    expect((await client.post('/sign-out')).status).toBe(200)
    expect((await client.get('/get-session')).json).toBeNull()
    const denied = audit.entries.slice(before).filter((e) => e.action === AI_SESSION_REFUSAL_ACTION).map((e) => e.details.path)
    expect(denied).toEqual(['/organization/invite-member', '/two-factor/verify-totp'])
    await clearAiSessions()
  })
})

describe('#298 : routes Nitro de l’onboarding et de la revue des déclarations pendant une session d’agent IA', () => {
  const esign = createFakeESignProvider()
  const signer = { firstName: 'Anne', lastName: 'Durand', email: 'anne.durand@securite.example', title: null }
  let nitro: (request: Request) => Promise<Response>

  async function aiSession(key: string) {
    await pool.query(
      `insert into ${FLEET}.ai_action_request (requested_by, kind, status, duration_minutes, session_closed_at, decided_at) values ($1, 'desktop_session', 'approved', 10, null, now())`,
      [users[key]],
    )
  }
  async function clearAiSessions() {
    await pool.query(`delete from ${FLEET}.ai_action_request`)
  }
  async function onboardingsOf(key: string) {
    return (await pool.query<{ id: string; status: string; verification: string | null }>(`select "id", "status", "verification" from "structureOnboarding" where "userId" = $1`, [users[key]])).rows
  }

  beforeAll(() => {
    const service = createOnboardingService({
      pool,
      audit,
      registry: {
        async lookup(siren) {
          return { siren, siret: null, name: `Structure ${RUN}`, legalCategory: '5599', activityCode: '70.10Z', address: '1 RUE', postalCode: '75001', city: 'PARIS', partialDiffusion: false } satisfies CompanyRecord
        },
      },
      esign,
      createOrganization: (body) => auth.api.createOrganization({ body }),
      serviceUrl: BASE_URL,
    })
    const deps = { auth: () => auth, service: () => service }
    const router = createRouter()
    router.post('/api/console/onboarding', createOnboardingStartHandler(deps))
    router.post('/api/console/onboarding/:id/usage', createOnboardingUsageHandler(deps))
    router.post('/api/console/onboarding/:id/contract', createOnboardingContractHandler(deps))
    router.post('/api/console/onboarding-reviews/:id', createOnboardingReviewHandler(deps))
    const app = createApp()
    // Même ordre qu'en production : middleware de server/middleware, puis les routes.
    app.use(createAiSessionGuardHandler({ auth: () => auth, pool: () => pool, aiSessions: () => createAiSessionReader(pool, FLEET), audit: () => audit }))
    app.use(router)
    const web = toWebHandler(app)
    nitro = (request) => web(request)
  })

  afterAll(async () => {
    await clearAiSessions()
    await pool.query(`delete from "structureOnboarding" where "userId" = any($1)`, [Object.values(users)])
  })

  it('ouverture, usage et envoi du contrat refusés (409 AI_SESSION_OPEN) ; rien n’est écrit ni envoyé au prestataire ; refus audités', async () => {
    await clearAiSessions()
    const owner = await signedIn('owner')
    const started = await owner.send(nitro, 'POST', '/api/console/onboarding', { number: '552032534', locale: 'fr' })
    expect(started.status, JSON.stringify(started.json)).toBe(201)
    const id = started.json.id as string
    expect((await owner.send(nitro, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'internal' })).status).toBe(200)

    await aiSession('owner')
    const before = audit.entries.length
    const contract = await owner.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect([contract.status, contract.json?.data?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    expect(esign.requests.size).toBe(0)
    const usage = await owner.send(nitro, 'POST', `/api/console/onboarding/${id}/usage`, { usage: 'msp' })
    expect([usage.status, usage.json?.data?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    const again = await owner.send(nitro, 'POST', '/api/console/onboarding', { number: '552032534', locale: 'fr' })
    expect([again.status, again.json?.data?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    expect(await onboardingsOf('owner')).toEqual([{ id, status: 'draft', verification: null }])
    const refusals = audit.entries.slice(before).filter((e) => e.action === AI_SESSION_REFUSAL_ACTION)
    expect(refusals.map((e) => [e.result, e.actor.userId, e.details.method, e.details.path])).toEqual([
      ['denied', users.owner, 'POST', `/api/console/onboarding/${id}/contract`.toLowerCase()],
      ['denied', users.owner, 'POST', `/api/console/onboarding/${id}/usage`.toLowerCase()],
      ['denied', users.owner, 'POST', '/api/console/onboarding'],
    ])

    // Session close : l'envoi passe (la garde n'est pas un refus permanent).
    await clearAiSessions()
    const sent = await owner.send(nitro, 'POST', `/api/console/onboarding/${id}/contract`, { signer, locale: 'fr' })
    expect(sent.status, JSON.stringify(sent.json)).toBe(200)
    expect(esign.requests.size).toBe(1)
  })

  it('approbation d’une déclaration hors de France refusée à l’administrateur de l’instance pendant sa session', async () => {
    await clearAiSessions()
    const declarant = await signedIn('target')
    const started = await declarant.send(nitro, 'POST', '/api/console/onboarding', { number: '552032534', locale: 'fr' })
    expect(started.status, JSON.stringify(started.json)).toBe(201)
    const id = started.json.id as string
    // Déclaration en attente de revue (ADR 0037), posée directement : seul l'état compte ici.
    await pool.query(`update "structureOnboarding" set "country" = 'DE', "verification" = 'pending_review' where "id" = $1`, [id])

    const admin = await signedIn('admin')
    await aiSession('admin')
    const refused = await admin.send(nitro, 'POST', `/api/console/onboarding-reviews/${id}`, { decision: 'approve' })
    expect([refused.status, refused.json?.data?.code]).toEqual([409, 'AI_SESSION_OPEN'])
    expect((await onboardingsOf('target')).map((r) => r.verification)).toEqual(['pending_review'])

    await clearAiSessions()
    const approved = await admin.send(nitro, 'POST', `/api/console/onboarding-reviews/${id}`, { decision: 'approve' })
    expect(approved.status, JSON.stringify(approved.json)).toBe(200)
    expect((await onboardingsOf('target')).map((r) => r.verification)).toEqual(['verified'])
  })
})
