// Instance Better Auth du serveur Nitro, créée au premier usage (configuration lue dans l'environnement).

import type pg from 'pg'

import { createLogAuditSink, type AuditSink } from '../lib/audit'
import { createClosedOrganizationReader, type ClosedOrganizationReader } from '../lib/conservation'
import { createAuth, type Auth } from '../lib/auth'
import { createBillingRuntime } from '../lib/billing'
import { ignoredBillingVariables, loadConfig, type ConsoleConfig } from '../lib/config'
import { createDataPool, createPool } from '../lib/db'
import { BREVO_CONTACTS_URL, brevoContactBody } from '../lib/lead'
import { createMailer, type Mailer } from '../lib/mailer'
import { createAiAccessReader, createAiSessionReader, createRmmAuditSink, createRmmOrgIpAllowlist, type AiAccessReader, type AiSessionReader } from '../lib/rmm-schema'
import { verifyAltchaPayload } from '../lib/altcha'
import { createPublicMailGate, type PublicMailGate } from '../lib/signup/mail-limit'
import { createSignupService, type SignupRuntime, type SignupService } from '../lib/signup/service'
import { usedChallenges } from './altcha-runtime'
import { leadConfig } from './lead-runtime'

let config: ConsoleConfig | undefined
let pool: pg.Pool | undefined
let dataPool: pg.Pool | undefined
let auth: Auth | undefined
let audit: AuditSink | undefined
let aiAccess: AiAccessReader | undefined

/** Configuration du serveur, lue une fois dans l'environnement. */
export function serverConfig(): ConsoleConfig {
  if (!config) {
    config = loadConfig()
    const ignored = ignoredBillingVariables()
    if (ignored.length) console.warn(`[facturation] ${ignored.join(', ')} ignorée(s) : instance auto-hébergée. Poser RMM_HOSTING_MODE=hosted pour activer la facturation`)
  }
  return config
}

export function serverPool(): pg.Pool {
  if (!pool) pool = createPool(serverConfig().databaseUrl, 10)
  return pool
}

/**
 * Tables du parc (schéma `rmm`), sous le rôle `rmm_console_data` qui n'a aucun droit sur `auth` (issue
 * #22, ADR 0031). Le pool de `serverPool()` ne doit jamais servir pour le schéma `rmm`.
 */
export function serverDataPool(): pg.Pool {
  if (!dataPool) dataPool = createDataPool(serverConfig().dataDatabaseUrl, 5)
  return dataPool
}

/** rmm.audit_log (schéma des services Rust) dès que la table existe ; journal structuré sinon. */
export function serverAudit(): AuditSink {
  audit ??= createRmmAuditSink(serverDataPool(), createLogAuditSink())
  return audit
}

/** Réglage « Accès des agents IA » par organisation (rmm.org_ai_access), lu par le serveur OAuth du MCP. */
export function serverAiAccess(): AiAccessReader {
  aiAccess ??= createAiAccessReader(serverPool(), 'rmm', serverDataPool())
  return aiAccess
}

let aiSessions: AiSessionReader | undefined

/**
 * Sessions de dépannage visuel d'un agent IA (rmm.ai_action_request, ADR 0022) : lues par la garde de Better
 * Auth et par celle des routes Nitro (`server/middleware/01.ai-session-guard.ts`, issue #298).
 */
export function serverAiSessions(): AiSessionReader {
  aiSessions ??= createAiSessionReader(serverDataPool())
  return aiSessions
}

let mailer: Mailer | undefined

/** Envoi des courriels de la console (SMTP, ou journal en développement). */
export function serverMailer(): Mailer {
  if (!mailer) {
    const config = serverConfig()
    mailer = createMailer({ from: config.mailFrom, smtp: config.smtp, production: config.production })
  }
  return mailer
}

let signup: SignupRuntime | null | undefined

/** Inscription libre (ADR 0035), ou `null` : fermée, valeur par défaut. */
function serverSignup(): SignupRuntime | null {
  if (signup !== undefined) return signup
  const config = serverConfig().signup
  if (!config) return (signup = null)
  // Nouvelles par e-mail : la liste Brevo des formulaires du site, si elle est configurée.
  const lead = leadConfig()
  const listId = lead?.lists.newsletter
  signup = {
    config,
    verifyAltcha: (payload) => verifyAltchaPayload(payload, config.altchaKey, usedChallenges, Date.now(), 'signup'),
    ...(lead && listId !== undefined
      ? {
          subscribeNewsletter: async ({ email, organizationName }) => {
            const res = await fetch(BREVO_CONTACTS_URL, {
              method: 'POST',
              headers: { 'api-key': lead.apiKey, 'content-type': 'application/json', accept: 'application/json' },
              body: JSON.stringify(brevoContactBody({ form: 'newsletter', email, company: organizationName, source: 'inscription' }, listId)),
              signal: AbortSignal.timeout(8000),
            })
            if (!res.ok) throw new Error(`Brevo : ${res.status}`)
          },
        }
      : {}),
  }
  return signup
}

/** Plafond commun des courriels demandés sans session vers une même adresse. */
function serverPublicMail(): PublicMailGate {
  return createPublicMailGate(serverPool(), serverConfig().secret)
}

let signupService: SignupService | undefined

/** Service de l'inscription libre, ou `null` : fermée. */
export function serverSignupService(): SignupService | null {
  const runtime = serverSignup()
  if (!runtime) return null
  signupService ??= createSignupService({
    pool: serverPool(),
    dataPool: serverDataPool(),
    audit: serverAudit(),
    mailer: serverMailer(),
    publicMail: serverPublicMail(),
    baseUrl: serverConfig().baseUrl,
    hashPassword: async (password) => (await serverAuth().$context).password.hash(password),
    runtime,
  })
  return signupService
}

export function serverAuth(): Auth {
  if (!auth) {
    const config = serverConfig()
    auth = createAuth({
      config,
      // Facturation SaaS (lot 12) : en mode hébergé seulement (`RMM_HOSTING_MODE`).
      billing: createBillingRuntime(config.billing),
      // Inscription libre ouverte (ADR 0035) : plafond commun des courriels demandés sans session.
      publicMail: serverSignup() ? serverPublicMail() : null,
      pool: serverPool(),
      dataPool: serverDataPool(),
      mailer: serverMailer(),
      audit: serverAudit(),
      aiAccess: serverAiAccess(),
      aiSessions: serverAiSessions(),
      // Listes d'IP appliquées au consentement MCP à toutes les organisations du jeton (issue #150).
      orgAllowlist: serverOrgIpAllowlist(),
    })
  }
  return auth
}

let orgAllowlist: ReturnType<typeof createRmmOrgIpAllowlist> | undefined

/** Listes d'IP par organisation (rmm.ip_allowlist_entries), sans effet tant que la table n'existe pas. */
export function serverOrgIpAllowlist() {
  orgAllowlist ??= createRmmOrgIpAllowlist(serverDataPool())
  return orgAllowlist
}

let closedOrganizations: ClosedOrganizationReader | undefined

/** Organisations résiliées (rmm.organization_contracts, issue #234) : aucune tant que la table n'existe pas. */
export function serverClosedOrganizations(): ClosedOrganizationReader {
  closedOrganizations ??= createClosedOrganizationReader(serverDataPool())
  return closedOrganizations
}
