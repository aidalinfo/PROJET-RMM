// CLI d'amorçage et d'administration de l'instance (lot 7, CDC §6.2, §11.4, E8).
//
// Pourquoi une CLI maison : la CLI de Better Auth (`npx auth@<version> …`) sait créer un administrateur
// mais n'a AUCUNE commande d'organisation (CDC §15 point 19). Celle-ci s'appuie sur les API serveur des
// plugins `admin` et `organization` de la console, et sur les tables du schéma `rmm` de rmm-server.
//
// Lancement : dans l'image, `rmm-console.mjs admin <commande>` ; en développement,
// `pnpm --filter @rmm/console cli <commande>`. Mode d'emploi : docs/exploitation/installation.md.

import { parseArgs } from 'node:util'

import type pg from 'pg'

import { isOrgRole } from '../../../shared/access'
import { createLogAuditSink, createMemoryAuditSink } from '../audit'
import { createAuth, type Auth } from '../auth'
import { createBillingRuntime } from '../billing'
import { ConfigError, loadConfig } from '../config'
import { cancelContractEnd, ContractError, endContract, listContracts, loadRetentionConfig, RetentionConfigError, runConsoleRetention } from '../conservation'
import { createDataPool, createPool, dataDatabaseUrl } from '../db'
import { createMemoryMailer } from '../mailer'
import { createRmmAuditSink } from '../rmm-schema'
import { CONSENT_MODES, ConfigFileError, loadBootstrapSpec, parseEmail, parseSlug, type ConsentMode, type UserSpec } from './bootstrap-config'
import {
  addIpEntry,
  clearIpEntries,
  CliError,
  createEnrollmentToken,
  describeError,
  ensureEnrollmentToken,
  ensureGroup,
  ensureMember,
  ensureOrganization,
  ensureUser,
  findActiveToken,
  findUser,
  listEnrollmentTokens,
  listIpEntries,
  removeIpEntry,
  requireGroup,
  requireOrganization,
  requireRmmSchema,
  revokeEnrollmentToken,
  type CliContext,
  type Outcome,
} from './operations'
import { findSecretArgument, SecretError, type SecretSource } from './secrets'

export interface CliIo {
  env: Record<string, string | undefined>
  stdout(line: string): void
  stderr(line: string): void
  /** Toute l'entrée standard, ou `null` si c'est un terminal. */
  readStdin(): Promise<string | null>
}

/** Codes de sortie : 0 succès, 1 échec de l'opération, 2 usage incorrect. */
export const EXIT_OK = 0
export const EXIT_FAILURE = 1
export const EXIT_USAGE = 2

class UsageError extends Error {
  override name = 'UsageError'
}

export const USAGE = `Usage : rmm-console admin <commande> [options]      (développement : pnpm --filter @rmm/console cli <commande>)

Amorçage (idempotent : relancé, il ne crée que ce qui manque)
  bootstrap --config <fichier.yml|.json> [--reason <cause>]

Comptes et organisations (API serveur de Better Auth)
  admin create --email <adresse> --name <nom> <source du mot de passe>
  org create --slug <id-court> --name <nom> --owner <adresse> [--internal]
  org list
  org add-member --org <slug> --email <adresse> --role owner|admin|technician|viewer
                 [--name <nom> <source du mot de passe>]      (si le compte n'existe pas encore)

Fin de contrat et conservation (issue #234, docs/exploitation/conservation.md)
  org end-contract --org <slug> --reason <cause>   résilie : organisation fermée à ses membres tout de suite,
                                                   supprimée après RMM_CONTRACT_PURGE_DAYS jours (30)
  org cancel-end-contract --org <slug> --reason <cause>   annule tant que rien n'est supprimé
  org contracts                                    organisations résiliées et leur échéance
  retention run [--dry-run]                        un passage des purges de la console (sessions expirées,
                                                   comptes des organisations résiliées) ; --dry-run : compte

Groupes et jetons d'enrôlement
  group create --org <slug> --name <nom> [--consent prompt|notify|none]
  enrollment create --org <slug> --group <nom> --label <libellé> [--valid-days 1-30 (7)]
                    [--max-uses 1-10000 (1)] [--output <nouveau fichier>]
  enrollment list --org <slug>
  enrollment revoke --org <slug> --id <identifiant> [--reason <cause>]

Liste d'IP d'une organisation (reprise en cas de verrouillage, E8 : ne passe ni par la console ni par la liste)
  ip-allowlist list --org <slug>
  ip-allowlist add --org <slug> --cidr <plage> --label <libellé> [--expires-days <n>] --reason <cause>
  ip-allowlist remove --org <slug> --cidr <plage> --reason <cause>
  ip-allowlist clear --org <slug> --reason <cause>

Source d'un mot de passe — JAMAIS en argument (S11 : la ligne de commande est lisible par tous) :
  --password-stdin               lu sur l'entrée standard (tube : printf '%s' "$MDP" | …)
  --password-file <fichier>      fichier en 0600 (refusé s'il est accessible au groupe ou aux autres)
  --generate-password <fichier>  généré, écrit dans ce NOUVEAU fichier en 0600, jamais affiché

Toute écriture est auditée (acteur « system:cli », cause --reason). Variables : DATABASE_URL (comptes),
RMM_DATA_DATABASE_URL (tables du parc, DATABASE_URL à défaut) ; BETTER_AUTH_URL et BETTER_AUTH_SECRET pour les comptes et organisations.`

const OPTIONS = {
  help: { type: 'boolean', short: 'h' },
  config: { type: 'string' },
  reason: { type: 'string' },
  email: { type: 'string' },
  name: { type: 'string' },
  slug: { type: 'string' },
  owner: { type: 'string' },
  internal: { type: 'boolean' },
  org: { type: 'string' },
  role: { type: 'string' },
  consent: { type: 'string' },
  group: { type: 'string' },
  label: { type: 'string' },
  'valid-days': { type: 'string' },
  'max-uses': { type: 'string' },
  output: { type: 'string' },
  id: { type: 'string' },
  cidr: { type: 'string' },
  'expires-days': { type: 'string' },
  'password-stdin': { type: 'boolean' },
  'password-file': { type: 'string' },
  'generate-password': { type: 'string' },
  'dry-run': { type: 'boolean' },
} as const

type Values = ReturnType<typeof parseArgs<{ options: typeof OPTIONS; allowPositionals: true; strict: true }>>['values']

function need(values: Values, key: keyof Values, command: string): string {
  const value = values[key]
  if (typeof value !== 'string' || !value.trim()) throw new UsageError(`${command} : --${String(key)} est obligatoire`)
  return value.trim()
}

function intOption(values: Values, key: 'valid-days' | 'max-uses' | 'expires-days', fallback: number | null): number | null {
  const raw = values[key]
  if (raw === undefined) return fallback
  if (!/^\d+$/.test(raw)) throw new UsageError(`--${key} : entier attendu`)
  return Number(raw)
}

function passwordSource(values: Values): SecretSource | null {
  const sources: SecretSource[] = []
  if (values['password-stdin']) sources.push({ from: 'stdin' })
  if (values['password-file']) sources.push({ from: 'file', path: values['password-file'] })
  if (values['generate-password']) sources.push({ from: 'generate', path: values['generate-password'] })
  if (sources.length > 1) throw new UsageError('une seule source de mot de passe à la fois (--password-stdin, --password-file ou --generate-password)')
  return sources[0] ?? null
}

function userSpec(values: Values, command: string, requireName: boolean): UserSpec {
  const email = parseEmail(need(values, 'email', command), '--email')
  const name = values.name?.trim()
  if (requireName && !name) throw new UsageError(`${command} : --name est obligatoire`)
  return { email, name: name ?? email, password: passwordSource(values) }
}

function requireReason(values: Values, command: string): string {
  const reason = values.reason?.trim()
  if (!reason) throw new UsageError(`${command} : --reason est obligatoire (cause inscrite au journal d'audit)`)
  return reason
}

function date(value: Date | null): string {
  return value ? value.toISOString() : '—'
}

interface Counters {
  created: number
  existing: number
  warnings: number
}

/** Exécute la CLI ; rend le code de sortie. Ne lève jamais : toute erreur est écrite sur stderr. */
export async function runCli(argv: readonly string[], io: CliIo): Promise<number> {
  // S11 : un secret en argument est refusé AVANT toute analyse ou connexion.
  const secretArg = findSecretArgument(argv)
  if (secretArg) {
    io.stderr(
      `refusé : « ${secretArg} » ferait passer un secret par la ligne de commande, lisible par tous les comptes de la machine (/proc/<pid>/cmdline). ` +
        'Utiliser --password-stdin, --password-file <fichier 0600> ou --generate-password <nouveau fichier>.',
    )
    return EXIT_USAGE
  }

  let values: Values
  let positionals: string[]
  try {
    ;({ values, positionals } = parseArgs({ args: [...argv], options: OPTIONS, allowPositionals: true, strict: true }))
  } catch (error) {
    io.stderr(`${(error as Error).message}\n\n${USAGE}`)
    return EXIT_USAGE
  }
  const [command, action, ...extra] = positionals
  if (values.help) {
    io.stdout(USAGE)
    return EXIT_OK
  }
  if (!command) {
    io.stderr(USAGE)
    return EXIT_USAGE
  }

  const counters: Counters = { created: 0, existing: 0, warnings: 0 }
  let pool: pg.Pool | null = null
  let dataPool: pg.Pool | null = null
  let auth: Auth | null = null
  try {
    const databaseUrl = io.env.DATABASE_URL?.trim()
    if (!databaseUrl) throw new UsageError("variable d'environnement DATABASE_URL manquante")
    if (extra.length) throw new UsageError(`argument inattendu : ${extra.join(' ')}`)
    const activePool = createPool(databaseUrl, 2)
    pool = activePool
    // Schéma rmm sous un autre rôle, sans droit sur auth (issue #22, ADR 0031).
    const activeDataPool = createDataPool(dataDatabaseUrl(io.env, databaseUrl), 2)
    dataPool = activeDataPool

    const ctx: CliContext = {
      pool: activePool,
      dataPool: activeDataPool,
      auth() {
        if (!auth) {
          const config = loadConfig(io.env)
          // Les crochets d'audit de Better Auth ne voient pas d'acteur sans session : la CLI écrit ses
          // propres entrées (acteur system:cli). Aucun courriel n'est envoyé par la CLI.
          // Facturation configurée : les sièges suivent aussi les membres ajoutés par la CLI.
          auth = createAuth({ config, pool: activePool, dataPool: activeDataPool, mailer: createMemoryMailer(), audit: createMemoryAuditSink(), billing: createBillingRuntime(config.billing) })
        }
        return auth
      },
      reason: values.reason?.trim() || `commande CLI ${command}${action ? ` ${action}` : ''}`,
      secrets: { readStdin: () => io.readStdin() },
      report(outcome, message) {
        if (outcome === 'created') counters.created += 1
        if (outcome === 'existing') counters.existing += 1
        if (outcome === 'warning') counters.warnings += 1
        const tag = { created: 'créé      ', existing: 'existait  ', info: '          ', warning: 'attention ' }[outcome]
        io.stdout(`${tag}${message}`)
      },
    }

    await dispatch(ctx, command, action, values, io)
    if (command === 'bootstrap') {
      io.stdout(`\nAmorçage terminé : ${counters.created} élément(s) créé(s), ${counters.existing} déjà présent(s)${counters.warnings ? `, ${counters.warnings} avertissement(s)` : ''}.`)
    }
    return EXIT_OK
  } catch (error) {
    if (error instanceof UsageError) {
      io.stderr(`${error.message}\n\n${USAGE}`)
      return EXIT_USAGE
    }
    if (error instanceof CliError || error instanceof SecretError || error instanceof ConfigFileError || error instanceof ConfigError) {
      io.stderr(`échec : ${error.message}`)
    } else {
      io.stderr(`échec : ${describeError(error)}`)
    }
    if (counters.created) io.stderr(`(${counters.created} élément(s) créé(s) avant l'échec : relancer la même commande reprend là où elle s'est arrêtée)`)
    return EXIT_FAILURE
  } finally {
    await pool?.end()
    await dataPool?.end()
  }
}

async function dispatch(ctx: CliContext, command: string, action: string | undefined, values: Values, io: CliIo): Promise<void> {
  const where = `${command}${action ? ` ${action}` : ''}`
  switch (where) {
    case 'bootstrap': {
      const spec = loadBootstrapSpec(need(values, 'config', where))
      await requireRmmSchema(ctx.dataPool)
      await bootstrap(ctx, spec)
      return
    }

    case 'admin create': {
      await requireRmmSchema(ctx.dataPool)
      await ensureUser(ctx, userSpec(values, where, true), 'admin')
      return
    }

    case 'org create': {
      await requireRmmSchema(ctx.dataPool)
      const slug = parseSlug(need(values, 'slug', where), '--slug')
      const ownerEmail = parseEmail(need(values, 'owner', where), '--owner')
      const owner = await findUser(ctx.pool, ownerEmail)
      if (!owner) throw new CliError(`compte ${ownerEmail} introuvable : le créer d'abord (admin create, ou org add-member avec une source de mot de passe)`)
      await ensureOrganization(ctx, { slug, name: need(values, 'name', where), internal: values.internal === true }, owner.id)
      return
    }

    case 'org list': {
      const res = await ctx.pool.query<{ slug: string; name: string; id: string; metadata: string | null; members: string }>(
        `select o."slug", o."name", o."id", o."metadata", (select count(*) from "member" m where m."organizationId" = o."id") as members
           from "organization" o order by o."createdAt"`,
      )
      for (const r of res.rows) {
        const internal = (r.metadata ?? '').includes('"internal"')
        io.stdout(`${r.slug}\t${r.name}\t${r.id}\t${r.members} membre(s)${internal ? '\tinterne' : ''}`)
      }
      return
    }

    case 'org end-contract':
    case 'org cancel-end-contract': {
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      const reason = need(values, 'reason', where)
      const deps = { authPool: ctx.pool, dataPool: ctx.dataPool, audit: createRmmAuditSink(ctx.dataPool, createLogAuditSink()) }
      const actor = { kind: 'system' as const, system: 'cli' }
      try {
        if (action === 'end-contract') {
          const contract = await endContract(deps, { organizationId: org.id, actor, purgeDays: loadRetentionConfig(io.env).contractPurgeDays, reason })
          io.stdout(`organisation ${org.slug} résiliée : fermée à ses membres, données supprimées à partir du ${contract.purgeDueAt.toISOString()}`)
        } else {
          await cancelContractEnd(deps, { organizationId: org.id, actor, reason })
          io.stdout(`résiliation de ${org.slug} annulée : l'organisation est rouverte`)
        }
      } catch (error) {
        if (error instanceof ContractError || error instanceof RetentionConfigError) throw new CliError(error.message)
        throw error
      }
      return
    }

    case 'org contracts': {
      await requireRmmSchema(ctx.dataPool)
      for (const c of await listContracts(ctx.dataPool)) {
        const state = c.accountsPurgedAt ? 'supprimée' : c.dataPurgedAt ? 'parc supprimé, comptes en attente' : 'fermée, en attente de suppression'
        io.stdout(`${c.organizationId}	résiliée le ${c.endedAt.toISOString()}	échéance ${c.purgeDueAt.toISOString()}	${state}`)
      }
      return
    }

    case 'retention run': {
      await requireRmmSchema(ctx.dataPool)
      let config
      try {
        config = loadRetentionConfig(io.env)
      } catch (error) {
        if (error instanceof RetentionConfigError) throw new CliError(error.message)
        throw error
      }
      if (values['dry-run']) config = { ...config, dryRun: true }
      const report = await runConsoleRetention({ authPool: ctx.pool, dataPool: ctx.dataPool, audit: createRmmAuditSink(ctx.dataPool, createLogAuditSink()), config })
      if (!report) {
        io.stdout('un autre passage est en cours (autre réplique de la console) : rien fait')
        return
      }
      const verb = report.dryRun ? 'à supprimer (mode test, rien n’est supprimé)' : 'supprimé'
      io.stdout(`purge de conservation de la console : ${verb}`)
      io.stdout(`  sessions expirées : ${report.expiredSessions}`)
      io.stdout(`  vérifications expirées : ${report.expiredVerifications}`)
      for (const o of report.organizations) {
        io.stdout(`  organisation ${o.organizationId} : ${o.usersDeleted} compte(s) supprimé(s), ${o.usersKept} gardé(s)${o.alreadyGone ? ' (déjà absente)' : ''}`)
      }
      if (report.errors) throw new CliError(`${report.errors} organisation(s) en échec : voir le journal, reprises au passage suivant`)
      return
    }

    case 'org add-member': {
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      const role = need(values, 'role', where)
      if (!isOrgRole(role)) throw new UsageError('--role : owner, admin, technician ou viewer')
      const spec = userSpec(values, where, false)
      const user = await ensureUser(ctx, spec, 'user')
      await ensureMember(ctx, org, { id: user.id, email: spec.email }, role)
      return
    }

    case 'group create': {
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      const consent = (values.consent ?? 'prompt') as ConsentMode
      if (!CONSENT_MODES.includes(consent)) throw new UsageError('--consent : prompt, notify ou none')
      const name = need(values, 'name', where)
      if ([...name].length > 200 || /\p{Cc}/u.test(name)) throw new UsageError('--name : 1 à 200 caractères imprimables')
      await ensureGroup(ctx, org, name, consent)
      return
    }

    case 'enrollment create': {
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      const group = await requireGroup(ctx.dataPool, org, need(values, 'group', where))
      const label = need(values, 'label', where)
      const spec = { label, validDays: intOption(values, 'valid-days', 7) ?? 7, maxUses: intOption(values, 'max-uses', 1) ?? 1 }
      const existing = await findActiveToken(ctx.dataPool, org, group, label)
      if (existing) {
        ctx.report('existing', `jeton « ${label} » (${org.slug} / ${group.name}) actif jusqu'au ${existing.expires_at.toISOString()}, id ${existing.id} — son secret n'est plus affichable ; le révoquer (enrollment revoke) ou choisir un autre libellé`)
        return
      }
      const output = values.output?.trim() || null
      const { row, token } = await createEnrollmentToken(ctx, org, group, spec, output)
      if (output) {
        ctx.report('created', `jeton « ${label} » (${org.slug} / ${group.name}), id ${row.id}, ${row.max_uses} usage(s) jusqu'au ${row.expires_at.toISOString()} — écrit dans ${output} (0600)`)
      } else {
        // Affiché UNE fois, seul sur la sortie standard (récupérable par un script) ; le reste sur stderr.
        io.stderr(`créé      jeton « ${label} » (${org.slug} / ${group.name}), id ${row.id}, ${row.max_uses} usage(s) jusqu'au ${row.expires_at.toISOString()} — affiché une seule fois :`)
        io.stdout(token)
      }
      return
    }

    case 'enrollment list': {
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      const now = Date.now()
      for (const t of await listEnrollmentTokens(ctx.dataPool, org)) {
        const state = t.revoked_at ? 'révoqué' : t.expires_at.getTime() <= now ? 'expiré' : t.use_count >= t.max_uses ? 'épuisé' : 'actif'
        io.stdout(`${t.id}\t${t.group_name}\t${t.label}\t${state}\t${t.use_count}/${t.max_uses}\texpire ${date(t.expires_at)}\tpar ${t.created_by}`)
      }
      return
    }

    case 'enrollment revoke': {
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      await revokeEnrollmentToken(ctx, org, need(values, 'id', where))
      return
    }

    case 'ip-allowlist list': {
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      const entries = await listIpEntries(ctx.dataPool, org)
      if (!entries.length) io.stdout(`liste de ${org.slug} vide : organisation non restreinte`)
      for (const e of entries) {
        const expired = e.expires_at && e.expires_at.getTime() <= Date.now() ? ' (expirée)' : ''
        io.stdout(`${e.cidr}\t${e.label}\texpire ${date(e.expires_at)}${expired}\tpar ${e.created_by}`)
      }
      return
    }

    case 'ip-allowlist add': {
      const reason = requireReason(values, where)
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      await addIpEntry({ ...ctx, reason }, org, need(values, 'cidr', where), need(values, 'label', where), intOption(values, 'expires-days', null))
      return
    }

    case 'ip-allowlist remove': {
      const reason = requireReason(values, where)
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      await removeIpEntry({ ...ctx, reason }, org, need(values, 'cidr', where))
      return
    }

    case 'ip-allowlist clear': {
      const reason = requireReason(values, where)
      await requireRmmSchema(ctx.dataPool)
      const org = await requireOrganization(ctx.pool, need(values, 'org', where))
      await clearIpEntries({ ...ctx, reason }, org)
      return
    }

    default:
      throw new UsageError(`commande inconnue : ${where}`)
  }
}

/** Amorçage déclaratif : administrateur, organisations (interne puis clientes), membres, groupes, jetons. */
async function bootstrap(ctx: CliContext, spec: ReturnType<typeof loadBootstrapSpec>): Promise<void> {
  const ctxB: CliContext = { ...ctx, reason: ctx.reason.startsWith('commande CLI') ? 'amorçage (bootstrap)' : ctx.reason }
  const admin = await ensureUser(ctxB, spec.admin, 'admin')
  // L'organisation interne d'abord : c'est elle qui porte l'équipe de l'exploitant.
  const ordered = [...spec.organizations].sort((a, b) => Number(b.internal) - Number(a.internal))
  for (const orgSpec of ordered) {
    const { org } = await ensureOrganization(ctxB, orgSpec, admin.id)
    for (const member of orgSpec.members) {
      const user = member.email === spec.admin.email ? { id: admin.id, outcome: 'existing' as Outcome } : await ensureUser(ctxB, member, 'user')
      await ensureMember(ctxB, org, { id: user.id, email: member.email }, member.role)
    }
    const groups = new Map<string, Awaited<ReturnType<typeof ensureGroup>>['group']>()
    for (const g of orgSpec.groups) groups.set(g.name, (await ensureGroup(ctxB, org, g.name, g.consentMode)).group)
    for (const t of orgSpec.enrollmentTokens) {
      const group = groups.get(t.group)
      if (!group) throw new CliError(`groupe « ${t.group} » absent de ${org.slug}`)
      await ensureEnrollmentToken(ctxB, org, group, t)
    }
  }
}
