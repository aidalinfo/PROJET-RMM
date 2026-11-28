// Instance Better Auth du serveur Nitro, créée au premier usage (configuration lue dans l'environnement).

import type pg from 'pg'

import { createLogAuditSink } from '../lib/audit'
import { createAuth, type Auth } from '../lib/auth'
import { createBillingRuntime } from '../lib/billing'
import { loadConfig } from '../lib/config'
import { createPool } from '../lib/db'
import { createMailer } from '../lib/mailer'
import { createRmmAuditSink, createRmmOrgIpAllowlist } from '../lib/rmm-schema'

let pool: pg.Pool | undefined
let auth: Auth | undefined

export function serverPool(): pg.Pool {
  if (!pool) pool = createPool(loadConfig().databaseUrl, 10)
  return pool
}

export function serverAuth(): Auth {
  if (!auth) {
    const config = loadConfig()
    auth = createAuth({
      config,
      // Facturation SaaS (lot 12) : seulement si la configuration Stripe est présente.
      billing: createBillingRuntime(config.billing),
      pool: serverPool(),
      mailer: createMailer({ from: config.mailFrom, smtp: config.smtp, production: config.production }),
      // rmm.audit_log (schéma des services Rust) dès que la table existe ; journal structuré sinon.
      audit: createRmmAuditSink(serverPool(), createLogAuditSink()),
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
