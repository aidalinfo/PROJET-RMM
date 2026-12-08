// Amorçage de DÉVELOPPEMENT (aperçu Sève, poste de dev) : un administrateur de l'instance, une
// organisation interne et une organisation cliente, avec quelques membres. Idempotent.
//
// Jamais en production : refuse de tourner si NODE_ENV=production. Le mot de passe commun des comptes
// de dev vient de RMM_SEED_PASSWORD (jamais en argument de ligne de commande, S11). Les identifiants
// sont documentés dans apps/console/README.md.

import type pg from 'pg'

import { createLogAuditSink } from '../lib/audit'
import { createAuth, type Auth } from '../lib/auth'
import { loadConfig } from '../lib/config'
import { createDataPool, createPool } from '../lib/db'
import { createMailer } from '../lib/mailer'
import type { OrgRole } from '../../shared/access'

export interface SeedUser {
  email: string
  name: string
  globalRole: 'admin' | 'user'
}

export const SEED_USERS: SeedUser[] = [
  { email: 'admin@rmm.test', name: 'Julien Garnier', globalRole: 'admin' },
  { email: 'tech@rmm.test', name: 'Thomas Fontaine', globalRole: 'user' },
  { email: 'lecture@rmm.test', name: 'Léa Chevalier', globalRole: 'user' },
  { email: 'admin@cabinet-morel.test', name: 'Antoine Mercier', globalRole: 'user' },
]

export const SEED_ORGANIZATIONS: { slug: string; name: string; members: [string, OrgRole][] }[] = [
  {
    slug: 'interne',
    name: 'Aidalinfo (interne)',
    members: [['admin@rmm.test', 'owner'], ['tech@rmm.test', 'technician'], ['lecture@rmm.test', 'viewer']],
  },
  {
    slug: 'cabinet-morel',
    name: 'Cabinet Morel',
    members: [['admin@rmm.test', 'owner'], ['tech@rmm.test', 'technician'], ['admin@cabinet-morel.test', 'admin']],
  },
]

async function ensureUser(auth: Auth, user: SeedUser, password: string): Promise<string> {
  const ctx = await auth.$context
  const existing = await ctx.internalAdapter.findUserByEmail(user.email)
  if (existing) return existing.user.id
  const created = await ctx.internalAdapter.createUser(
    { email: user.email, name: user.name, emailVerified: true, role: user.globalRole },
    { method: 'admin' },
  )
  await ctx.internalAdapter.linkAccount({
    userId: created.id,
    providerId: 'credential',
    accountId: created.id,
    password: await ctx.password.hash(password),
  })
  return created.id
}

export async function seed(auth: Auth, pool: pg.Pool, password: string): Promise<void> {
  const ids = new Map<string, string>()
  for (const user of SEED_USERS) ids.set(user.email, await ensureUser(auth, user, password))

  for (const org of SEED_ORGANIZATIONS) {
    const found = await pool.query<{ id: string }>(`select "id" from "organization" where "slug" = $1`, [org.slug])
    let organizationId = found.rows[0]?.id
    const [ownerEmail] = org.members[0] ?? []
    if (!organizationId) {
      const created = await auth.api.createOrganization({ body: { name: org.name, slug: org.slug, userId: ids.get(ownerEmail ?? '') } })
      if (!created) throw new Error(`organisation ${org.slug} non créée`)
      organizationId = created.id
    }
    for (const [email, role] of org.members) {
      const userId = ids.get(email)
      if (!userId) continue
      const member = await pool.query(`select 1 from "member" where "organizationId" = $1 and "userId" = $2`, [organizationId, userId])
      if ((member.rowCount ?? 0) > 0) continue
      await auth.api.addMember({ body: { userId, role, organizationId } })
    }
  }
}

const isMain = import.meta.url === `file://${process.argv[1]}`
if (isMain) {
  if (process.env.NODE_ENV === 'production') {
    console.error('db:seed : amorçage de développement refusé en production')
    process.exit(1)
  }
  const password = process.env.RMM_SEED_PASSWORD
  if (!password || password.length < 12) {
    console.error('db:seed : RMM_SEED_PASSWORD manquant (12 caractères au moins)')
    process.exit(1)
  }
  const config = loadConfig()
  const pool = createPool(config.databaseUrl, 2)
  // Tables du parc sous leur propre rôle (issue #22) : les gardes de Better Auth peuvent les lire.
  const dataPool = createDataPool(config.dataDatabaseUrl, 2)
  const auth = createAuth({ config, pool, dataPool, mailer: createMailer({ from: config.mailFrom, smtp: null, production: false }), audit: createLogAuditSink() })
  seed(auth, pool, password)
    .then(() => console.info(`db:seed : ${SEED_USERS.length} comptes et ${SEED_ORGANIZATIONS.length} organisations prêts`))
    .catch((error: unknown) => {
      console.error('db:seed : échec', error)
      process.exitCode = 1
    })
    .finally(() => Promise.all([pool.end(), dataPool.end()]))
}
