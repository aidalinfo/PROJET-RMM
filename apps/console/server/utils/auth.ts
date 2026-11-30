// Instance Better Auth du serveur Nitro, créée au premier usage (configuration lue dans l'environnement).

import type pg from 'pg'

import { createLogAuditSink, type AuditSink } from '../lib/audit'
import { createAuth, type Auth } from '../lib/auth'
import { createBillingRuntime } from '../lib/billing'
import { loadConfig, type ConsoleConfig } from '../lib/config'
import { createPool } from '../lib/db'
import { createMailer } from '../lib/mailer'
import { createAiAccessReader, createRmmAuditSink, createRmmOrgIpAllowlist, type AiAccessReader } from '../lib/rmm-schema'

let config: ConsoleConfig | undefined
let pool: pg.Pool | undefined
let auth: Auth | undefined
let audit: AuditSink | undefined
let aiAccess: AiAccessReader | undefined

/** Configuration du serveur, lue une fois dans l'environnement. */
export function serverConfig(): ConsoleConfig {
  config ??= loadConfig()
  return config
}

export function serverPool(): pg.Pool {
  if (!pool) pool = createPool(serverConfig().databaseUrl, 10)
  return pool
}

/** rmm.audit_log (schéma des services Rust) dès que la table existe ; journal structuré sinon. */
export function serverAudit(): AuditSink {
  audit ??= createRmmAuditSink(serverPool(), createLogAuditSink())
  return audit
}

/** Réglage « Accès des agents IA » par organisation (rmm.org_ai_access), lu par le serveur OAuth du MCP. */
export function serverAiAccess(): AiAccessReader {
  aiAccess ??= createAiAccessReader(serverPool())
  return aiAccess
}

export function serverAuth(): Auth {
  if (!auth) {
    const config = serverConfig()
    auth = createAuth({
      config,
      // Facturation SaaS (lot 12) : seulement si la configuration Stripe est présente.
      billing: createBillingRuntime(config.billing),
      pool: serverPool(),
      mailer: createMailer({ from: config.mailFrom, smtp: config.smtp, production: config.production }),
      audit: serverAudit(),
      aiAccess: serverAiAccess(),
    })
  }
  return auth
}

let orgAllowlist: ReturnType<typeof createRmmOrgIpAllowlist> | undefined

/** Listes d'IP par organisation (rmm.ip_allowlist_entries), sans effet tant que la table n'existe pas. */
export function serverOrgIpAllowlist() {
  orgAllowlist ??= createRmmOrgIpAllowlist(serverPool())
  return orgAllowlist
}
