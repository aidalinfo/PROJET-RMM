// CLI d'amorçage (lot 7) contre un vrai PostgreSQL : Better Auth réel (API serveur des plugins `admin`
// et `organization`) et schéma `rmm` des vraies migrations de server-core.
//
// Critères : installation complète en une commande (1), idempotence vérifiée par comptes de lignes (2),
// aucun mot de passe en argument ni dans un fichier lisible par d'autres (3, S11), reprise d'une
// organisation verrouillée par sa liste d'IP, auditée (E8), jeton d'enrôlement réellement utilisable.
import { createHash, randomBytes } from 'node:crypto'
import { chmodSync, mkdtempSync, readFileSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

import type pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { createAuth, type Auth } from '../../server/lib/auth'
import { runCli } from '../../server/lib/cli/main'
import { createMemoryMailer } from '../../server/lib/mailer'
import { createRmmOrgIpAllowlist } from '../../server/lib/rmm-schema'
import { createPool } from '../../server/lib/db'
import { migrate } from '../../server/scripts/migrate'
import { BASE_URL, Client } from './helpers'
import { applyRmmMigrations } from './rmm-migrations'

const SECRET = randomBytes(32).toString('base64url')
const RUN = randomBytes(4).toString('hex')
const ADMIN_EMAIL = `admin-${RUN}@amorcage.test`
const TECH_EMAIL = `tech-${RUN}@amorcage.test`
const ADMIN_PASSWORD = `Amorcage-${randomBytes(9).toString('base64url')}`
const INTERNAL_SLUG = `interne-${RUN}`
const CLIENT_SLUG = `client-${RUN}`

let pool: pg.Pool
let auth: Auth
let dir: string

interface Run {
  code: number
  out: string[]
  err: string[]
}

async function cli(argv: string[], stdin: string | null = null): Promise<Run> {
  const out: string[] = []
  const err: string[] = []
  let stdinReads = 0
  const code = await runCli(argv, {
    env: { DATABASE_URL: process.env.DATABASE_URL, BETTER_AUTH_URL: BASE_URL, BETTER_AUTH_SECRET: SECRET },
    stdout: (line) => out.push(line),
    stderr: (line) => err.push(line),
    readStdin: async () => {
      stdinReads += 1
      if (stdinReads > 1) throw new Error("entrée standard lue deux fois")
      return stdin
    },
  })
  return { code, out, err }
}

const TABLES = ['"user"', '"account"', '"organization"', '"member"', 'rmm.machine_groups', 'rmm.enrollment_tokens', 'rmm.audit_log'] as const

async function counts(): Promise<Record<string, number>> {
  const result: Record<string, number> = {}
  for (const table of TABLES) {
    const res = await pool.query<{ n: string }>(`select count(*) as n from ${table}`)
    result[table] = Number(res.rows[0]?.n)
  }
  return result
}

async function orgId(slug: string): Promise<string> {
  const res = await pool.query<{ id: string }>(`select "id" from "organization" where "slug" = $1`, [slug])
  const id = res.rows[0]?.id
  if (!id) throw new Error(`organisation ${slug} introuvable`)
  return id
}

async function userExists(email: string): Promise<boolean> {
  const res = await pool.query(`select 1 from "user" where "email" = $1`, [email])
  return (res.rowCount ?? 0) > 0
}

function mode(path: string): number {
  return statSync(path).mode & 0o777
}

function bootstrapYaml(): string {
  return `# Amorçage de test
admin:
  email: ${ADMIN_EMAIL}
  name: Alice Exploitante
  password:
    from: stdin
organizations:
  - slug: ${CLIENT_SLUG}
    name: Client ${RUN}
    groups:
      - name: Postes
      - name: Serveurs
        consentMode: none
    enrollmentTokens:
      - group: Postes
        label: Déploiement initial
        validDays: 14
        maxUses: 25
        output: ${join(dir, 'jeton-client-postes')}
  - slug: ${INTERNAL_SLUG}
    name: Interne ${RUN}
    internal: true
    members:
      - email: ${TECH_EMAIL}
        name: Thomas Technicien
        role: technician
        password:
          from: generate
          path: ${join(dir, 'mdp-tech')}
    groups:
      - name: Atelier
        consentMode: notify
    enrollmentTokens:
      - group: Atelier
        label: Atelier
        output: ${join(dir, 'jeton-interne')}
`
}

beforeAll(async () => {
  const url = process.env.DATABASE_URL as string
  await migrate(url)
  pool = createPool(url, 4)
  await applyRmmMigrations(pool)
  auth = createAuth({
    config: { baseUrl: BASE_URL, secret: SECRET, jwtIssuer: BASE_URL, jwtAudience: 'rmm-server', production: false },
    pool,
    mailer: createMemoryMailer(),
    audit: createMemoryAuditSink(),
  })
  dir = mkdtempSync(join(tmpdir(), 'rmm-cli-'))
  writeFileSync(join(dir, 'amorcage.yml'), bootstrapYaml())
})

// La base est partagée avec les autres fichiers d'intégration, dont certains comptent les lignes de
// toute la base (auth.spec.ts) : on retire ce que ce fichier a créé, quel que soit l'ordre d'exécution.
afterAll(async () => {
  const orgs = await pool.query<{ id: string }>(`select "id" from "organization" where "slug" like $1`, [`%-${RUN}`])
  const orgIds = orgs.rows.map((r) => r.id)
  const users = await pool.query<{ id: string }>(`select "id" from "user" where "email" like '%@amorcage.test'`)
  const userIds = users.rows.map((r) => r.id)
  await pool.query(`delete from rmm.enrollment_tokens where organization_id = any($1)`, [orgIds])
  await pool.query(`delete from rmm.ip_allowlist_entries where organization_id = any($1)`, [orgIds])
  await pool.query(`delete from rmm.machine_groups where organization_id = any($1)`, [orgIds])
  await pool.query(`delete from "member" where "organizationId" = any($1) or "userId" = any($2)`, [orgIds, userIds])
  await pool.query(`delete from "organization" where "id" = any($1)`, [orgIds])
  await pool.query(`delete from "session" where "userId" = any($1)`, [userIds])
  await pool.query(`delete from "account" where "userId" = any($1)`, [userIds])
  await pool.query(`delete from "user" where "id" = any($1)`, [userIds])
  await pool.end()
})

describe('bootstrap', () => {
  it('produit une installation complète en une commande (critère 1)', async () => {
    const before = await counts()
    const run = await cli(['bootstrap', '--config', join(dir, 'amorcage.yml')], `${ADMIN_PASSWORD}\n`)
    expect(run.err, run.err.join('\n')).toEqual([])
    expect(run.code).toBe(0)
    expect(run.out.at(-1)).toMatch(/Amorçage terminé : 10 élément\(s\) créé\(s\), 0 déjà présent\(s\)/)
    // Aucun secret dans le compte rendu.
    const report = run.out.join('\n')
    expect(report).not.toContain(ADMIN_PASSWORD)
    expect(report).not.toContain('rmm_enr_')

    const after = await counts()
    expect(after['"user"']! - before['"user"']!).toBe(2)
    expect(after['"account"']! - before['"account"']!).toBe(2)
    expect(after['"organization"']! - before['"organization"']!).toBe(2)
    expect(after['"member"']! - before['"member"']!).toBe(3)
    expect(after['rmm.machine_groups']! - before['rmm.machine_groups']!).toBe(3)
    expect(after['rmm.enrollment_tokens']! - before['rmm.enrollment_tokens']!).toBe(2)

    // L'administrateur de l'instance se connecte (adresse vérifiée, rôle global admin).
    const admin = new Client(auth)
    const signIn = await admin.signIn(ADMIN_EMAIL, ADMIN_PASSWORD)
    expect(signIn.json.user.role).toBe('admin')
    // Le technicien aussi, avec le mot de passe généré dans un fichier 0600.
    const techFile = join(dir, 'mdp-tech')
    expect(mode(techFile)).toBe(0o600)
    await new Client(auth).signIn(TECH_EMAIL, readFileSync(techFile, 'utf8').trim())

    // Organisations : interne (gratuite) et cliente, l'administrateur propriétaire des deux.
    const orgs = await pool.query<{ slug: string; metadata: string; role: string }>(
      `select o."slug", o."metadata", m."role" from "organization" o join "member" m on m."organizationId" = o."id"
        join "user" u on u."id" = m."userId" where u."email" = $1 order by o."slug"`,
      [ADMIN_EMAIL],
    )
    expect(orgs.rows.map((r) => [r.slug, r.role, JSON.parse(r.metadata).rmm])).toEqual([
      [CLIENT_SLUG, 'owner', { kind: 'client' }],
      [INTERNAL_SLUG, 'owner', { kind: 'internal', billing: 'free' }],
    ])

    // Écritures du schéma rmm auditées au nom de la CLI système, avec la cause.
    const audit = await pool.query<{ action: string; actor_kind: string; actor_id: string; reason: string }>(
      `select action, actor_kind, actor_id, details->>'reason' as reason from rmm.audit_log where organization_id = $1 order by id`,
      [await orgId(CLIENT_SLUG)],
    )
    expect(audit.rows.map((r) => r.action)).toEqual(['organization.create', 'group.create', 'group.create', 'enrollment_token.create'])
    for (const row of audit.rows) expect(row).toMatchObject({ actor_kind: 'system', actor_id: 'system:cli', reason: 'amorçage (bootstrap)' })
    // Création de compte (hors organisation) : journal de l'instance (ADR 0011), sans secret, et dans
    // le journal d'aucune organisation.
    const accountAudit = await pool.query<{ action: string; email: string; actor_kind: string; actor_id: string; reason: string; details: string }>(
      `select action, details->>'email' as email, actor_kind, actor_id, details->>'reason' as reason, details::text as details
         from rmm.instance_audit_log where details->>'email' = any($1) order by id`,
      [[ADMIN_EMAIL, TECH_EMAIL]],
    )
    expect(accountAudit.rows.map((r) => [r.action, r.email])).toEqual([
      ['admin.create-user', ADMIN_EMAIL],
      ['admin.create-user', TECH_EMAIL],
    ])
    for (const row of accountAudit.rows) {
      expect(row).toMatchObject({ actor_kind: 'system', actor_id: 'system:cli', reason: 'amorçage (bootstrap)' })
      expect(row.details).not.toContain(ADMIN_PASSWORD)
    }
    const inOrgs = await pool.query<{ n: number }>(`select count(*)::int as n from rmm.audit_log where details->>'email' = any($1) and action = 'admin.create-user'`, [[ADMIN_EMAIL, TECH_EMAIL]])
    expect(inOrgs.rows[0]!.n).toBe(0)
    expect(run.err.join('\n')).not.toContain(ADMIN_PASSWORD)
  })

  it('jeton du bootstrap : fichier 0600, empreinte en base, groupe et bornes respectés', async () => {
    const file = join(dir, 'jeton-client-postes')
    expect(mode(file)).toBe(0o600)
    const token = readFileSync(file, 'utf8').trim()
    expect(token).toMatch(/^rmm_enr_[A-Za-z0-9_-]{43}$/)
    const row = await pool.query<{ group: string; max_uses: number; days: number; revoked: boolean }>(
      `select g.name as "group", t.max_uses, round(extract(epoch from t.expires_at - t.created_at) / 86400)::int as days, t.revoked_at is not null as revoked
         from rmm.enrollment_tokens t join rmm.machine_groups g on g.id = t.group_id
        where t.token_hash = $1 and t.organization_id = $2`,
      [createHash('sha256').update(token).digest(), await orgId(CLIENT_SLUG)],
    )
    expect(row.rows).toEqual([{ group: 'Postes', max_uses: 25, days: 14, revoked: false }])
  })

  it('relancé à l\'identique, il ne crée aucune ligne (critère 2)', async () => {
    const before = await counts()
    const run = await cli(['bootstrap', '--config', join(dir, 'amorcage.yml')], `${ADMIN_PASSWORD}\n`)
    expect(run.code, run.err.join('\n')).toBe(0)
    expect(await counts()).toEqual(before)
    expect(run.out.at(-1)).toMatch(/0 élément\(s\) créé\(s\), 10 déjà présent\(s\)/)
    expect(run.out.filter((l) => l.startsWith('créé'))).toEqual([])
    // Les fichiers de secrets existants ne sont pas touchés.
    expect(readFileSync(join(dir, 'jeton-client-postes'), 'utf8')).toMatch(/^rmm_enr_/)
  })

  it('refuse un mot de passe écrit en clair dans le fichier d\'amorçage', async () => {
    const file = join(dir, 'clair.json')
    writeFileSync(file, JSON.stringify({ admin: { email: `clair-${RUN}@amorcage.test`, name: 'X', password: 'Mot-de-passe-en-clair' }, organizations: [] }))
    const run = await cli(['bootstrap', '--config', file])
    expect(run.code).toBe(1)
    expect(run.err.join('\n')).toContain('ne s\'écrit jamais dans ce fichier')
    expect(await userExists(`clair-${RUN}@amorcage.test`)).toBe(false)
  })
})

describe('secrets (critère 3, S11)', () => {
  it('refuse un mot de passe passé en argument, sous toutes ses formes, avant toute connexion', async () => {
    for (const argv of [
      ['admin', 'create', '--email', `arg-${RUN}@amorcage.test`, '--name', 'Arg', '--password', 'Secret-en-argument-1'],
      ['admin', 'create', '--email', `arg-${RUN}@amorcage.test`, '--name', 'Arg', '--password=Secret-en-argument-1'],
      ['org', 'add-member', '--org', CLIENT_SLUG, '--email', `arg-${RUN}@amorcage.test`, '--role', 'viewer', '--secret', 'x'],
    ]) {
      const run = await cli(argv)
      expect(run.code).toBe(2)
      expect(run.err.join('\n')).toMatch(/refusé : « --(password|secret) »/)
      expect(run.err.join('\n')).not.toContain('Secret-en-argument-1')
    }
    expect(await userExists(`arg-${RUN}@amorcage.test`)).toBe(false)
  })

  it('refuse un fichier de mot de passe lisible par d\'autres comptes', async () => {
    const file = join(dir, 'mdp-lisible')
    writeFileSync(file, 'Mot-de-passe-lisible-1\n')
    chmodSync(file, 0o644)
    const email = `lisible-${RUN}@amorcage.test`
    const run = await cli(['admin', 'create', '--email', email, '--name', 'Lisible', '--password-file', file])
    expect(run.code).toBe(1)
    expect(run.err.join('\n')).toContain('accessible à d\'autres comptes (mode 0644)')
    expect(await userExists(email)).toBe(false)

    // Le même fichier en 0600 est accepté.
    chmodSync(file, 0o600)
    const ok = await cli(['admin', 'create', '--email', email, '--name', 'Lisible', '--password-file', file])
    expect(ok.code, ok.err.join('\n')).toBe(0)
    await new Client(auth).signIn(email, 'Mot-de-passe-lisible-1')
  })

  it("n'écrase jamais un fichier de secret existant", async () => {
    const file = join(dir, 'existant')
    writeFileSync(file, 'déjà là\n', { mode: 0o600 })
    const email = `ecrase-${RUN}@amorcage.test`
    const run = await cli(['admin', 'create', '--email', email, '--name', 'Écrase', '--generate-password', file])
    expect(run.code).toBe(1)
    expect(run.err.join('\n')).toContain('existe déjà')
    expect(readFileSync(file, 'utf8')).toBe('déjà là\n')
    expect(await userExists(email)).toBe(false)
  })
})

describe('commandes unitaires', () => {
  it('enrollment create affiche le jeton une seule fois ; son empreinte est en base ; revoke l\'audite', async () => {
    const run = await cli(['enrollment', 'create', '--org', CLIENT_SLUG, '--group', 'Serveurs', '--label', 'Salle serveur', '--max-uses', '3'])
    expect(run.code, run.err.join('\n')).toBe(0)
    expect(run.out).toHaveLength(1)
    const token = run.out[0] as string
    expect(token).toMatch(/^rmm_enr_[A-Za-z0-9_-]{43}$/)
    expect(run.err.join('\n')).not.toContain(token)
    const row = await pool.query<{ id: string; created_by: string }>(`select id, created_by from rmm.enrollment_tokens where token_hash = $1 and revoked_at is null and expires_at > now()`, [
      createHash('sha256').update(token).digest(),
    ])
    expect(row.rows).toHaveLength(1)
    expect(row.rows[0]?.created_by).toBe('system:cli')

    // Même libellé encore actif : rien n'est créé, aucun secret n'est réaffiché.
    const again = await cli(['enrollment', 'create', '--org', CLIENT_SLUG, '--group', 'Serveurs', '--label', 'Salle serveur'])
    expect(again.code).toBe(0)
    expect(again.out.join('\n')).not.toContain('rmm_enr_')

    const id = row.rows[0]?.id as string
    const revoke = await cli(['enrollment', 'revoke', '--org', CLIENT_SLUG, '--id', id, '--reason', 'poste perdu'])
    expect(revoke.code, revoke.err.join('\n')).toBe(0)
    const audit = await pool.query(`select actor_id, details->>'reason' as reason from rmm.audit_log where action = 'enrollment_token.revoke' and target_id = $1`, [id])
    expect(audit.rows).toEqual([{ actor_id: 'system:cli', reason: 'poste perdu' }])
  })

  it('org create et org add-member passent par Better Auth et sont idempotents', async () => {
    const slug = `autre-${RUN}`
    const create = await cli(['org', 'create', '--slug', slug, '--name', 'Autre client', '--owner', ADMIN_EMAIL])
    expect(create.code, create.err.join('\n')).toBe(0)
    const add = await cli(['org', 'add-member', '--org', slug, '--email', TECH_EMAIL, '--role', 'viewer'])
    expect(add.code, add.err.join('\n')).toBe(0)
    const before = await counts()
    expect((await cli(['org', 'create', '--slug', slug, '--name', 'Autre client', '--owner', ADMIN_EMAIL])).code).toBe(0)
    expect((await cli(['org', 'add-member', '--org', slug, '--email', TECH_EMAIL, '--role', 'viewer'])).code).toBe(0)
    expect(await counts()).toEqual(before)
    // Une seconde organisation interne est refusée.
    const internal = await cli(['org', 'create', '--slug', `interne-bis-${RUN}`, '--name', 'Bis', '--owner', ADMIN_EMAIL, '--internal'])
    expect(internal.code).toBe(1)
    expect(internal.err.join('\n')).toContain('une seule par instance')
  })
})

describe("reprise d'une organisation verrouillée par sa liste d'IP (E8)", () => {
  it('ip-allowlist clear rouvre l\'organisation et laisse une entrée d\'audit nominative', async () => {
    const id = await orgId(CLIENT_SLUG)
    const list = createRmmOrgIpAllowlist(pool)

    // Verrouillage : une seule plage, qui n'est celle de personne.
    const lock = await cli(['ip-allowlist', 'add', '--org', CLIENT_SLUG, '--cidr', '198.51.100.0/24', '--label', 'ancien VPN', '--reason', 'mise en place'])
    expect(lock.code, lock.err.join('\n')).toBe(0)
    expect(await list.allowedCidrs(id)).toEqual(['198.51.100.0/24'])

    // Sans cause, la reprise est refusée (la cause va au journal d'audit).
    const noReason = await cli(['ip-allowlist', 'clear', '--org', CLIENT_SLUG])
    expect(noReason.code).toBe(2)
    expect(await list.allowedCidrs(id)).toEqual(['198.51.100.0/24'])

    const clear = await cli(['ip-allowlist', 'clear', '--org', CLIENT_SLUG, '--reason', 'incident 42 : VPN changé, console inaccessible'])
    expect(clear.code, clear.err.join('\n')).toBe(0)
    expect(await list.allowedCidrs(id)).toBeNull()

    const audit = await pool.query(
      `select actor_kind, actor_id, target_kind, outcome, details from rmm.audit_log where organization_id = $1 and action = 'ip_allowlist.clear'`,
      [id],
    )
    expect(audit.rows).toEqual([
      {
        actor_kind: 'system',
        actor_id: 'system:cli',
        target_kind: 'organization',
        outcome: 'success',
        details: { removed: ['198.51.100.0/24'], reason: 'incident 42 : VPN changé, console inaccessible' },
      },
    ])

    // Liste déjà vide : rien n'est écrit, pas même l'audit.
    const auditCount = (await counts())['rmm.audit_log']
    expect((await cli(['ip-allowlist', 'clear', '--org', CLIENT_SLUG, '--reason', 'deuxième fois'])).code).toBe(0)
    expect((await counts())['rmm.audit_log']).toBe(auditCount)
  })

  it('add et remove sont audités ; une plage /0 est signalée', async () => {
    const add = await cli(['ip-allowlist', 'add', '--org', CLIENT_SLUG, '--cidr', '0.0.0.0/0', '--label', 'temporaire', '--expires-days', '1', '--reason', 'dépannage'])
    expect(add.code, add.err.join('\n')).toBe(0)
    expect(add.out.join('\n')).toContain('R11')
    const remove = await cli(['ip-allowlist', 'remove', '--org', CLIENT_SLUG, '--cidr', '0.0.0.0/0', '--reason', 'fin du dépannage'])
    expect(remove.code, remove.err.join('\n')).toBe(0)
    const audit = await pool.query<{ action: string; catch_all: string | null }>(
      `select action, details->>'catch_all' as catch_all from rmm.audit_log where organization_id = $1 and action in ('ip_allowlist.add', 'ip_allowlist.delete') and details->>'cidr' = '0.0.0.0/0' order by id`,
      [await orgId(CLIENT_SLUG)],
    )
    expect(audit.rows).toEqual([
      { action: 'ip_allowlist.add', catch_all: 'true' },
      { action: 'ip_allowlist.delete', catch_all: null },
    ])
    // Bits d'hôte non nuls : refus lisible.
    const bad = await cli(['ip-allowlist', 'add', '--org', CLIENT_SLUG, '--cidr', '192.0.2.1/24', '--label', 'x', '--reason', 'essai'])
    expect(bad.code).toBe(1)
    expect(bad.err.join('\n')).toContain('plage CIDR invalide')
  })
})
