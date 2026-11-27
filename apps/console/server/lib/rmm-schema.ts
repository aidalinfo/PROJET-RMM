// Branchement sur le schéma `rmm` des services Rust (tâche `server-core`) : journal d'audit
// (`rmm.audit_log`) et listes d'IP par organisation (`rmm.ip_allowlist_entries`).
//
// Les tables appartiennent aux migrations Rust. Tant qu'elles n'existent pas dans la base, la console
// garde ses repli (journal structuré pour l'audit, aucune restriction par organisation) ; dès qu'elles
// existent, elle les utilise. Détection au premier usage, puis mise en cache.

import type { Pool } from 'pg'

// `schema` n'est paramétrable que pour les tests (schéma absent) ; la console utilise toujours `rmm`.

import type { AuditEntry, AuditSink } from './audit'
import type { OrgIpAllowlist } from './ip-filter'

async function tableExists(pool: Pool, qualified: string): Promise<boolean> {
  const res = await pool.query<{ exists: boolean }>(`select to_regclass($1) is not null as "exists"`, [qualified])
  return res.rows[0]?.exists === true
}

/**
 * Audit dans `rmm.audit_log` quand la table existe. Une entrée sans organisation (connexion,
 * mot de passe : actions de compte, hors de toute organisation) n'y a pas sa place (`organization_id`
 * obligatoire, cloisonnement C5) : elle va au puits de repli.
 */
export function createRmmAuditSink(pool: Pool, fallback: AuditSink, schema = 'rmm'): AuditSink {
  let available: Promise<boolean> | null = null
  return {
    async record(entry: AuditEntry) {
      available ??= tableExists(pool, `${schema}.audit_log`).catch(() => false)
      if (!entry.organizationId || !(await available)) {
        await fallback.record(entry)
        return
      }
      await pool.query(
        `insert into rmm.audit_log (organization_id, occurred_at, actor_kind, actor_id, action, target_kind, target_id, outcome, source_ip, details)
         values ($1, $2, 'user', $3, $4, $5, $6, $7, $8::inet, $9::jsonb)`,
        [
          entry.organizationId,
          entry.occurredAt,
          entry.actor.userId ?? entry.actor.email ?? 'unknown',
          entry.action,
          entry.target.type,
          entry.target.id,
          entry.result === 'success' ? 'success' : entry.details.error === 'FORBIDDEN' || entry.details.error === 'UNAUTHORIZED' ? 'denied' : 'failure',
          entry.ip || null,
          JSON.stringify({ ...entry.details, actorEmail: entry.actor.email }),
        ],
      )
    },
  }
}

/** Listes d'IP par organisation lues dans `rmm.ip_allowlist_entries` (entrées expirées ignorées). */
export function createRmmOrgIpAllowlist(pool: Pool, schema = 'rmm'): OrgIpAllowlist & { detect(): Promise<boolean> } {
  let available: Promise<boolean> | null = null
  const detect = () => (available ??= tableExists(pool, `${schema}.ip_allowlist_entries`).catch(() => false))
  return {
    enabled: true,
    detect,
    async allowedCidrs(organizationId) {
      if (!(await detect())) return null
      const res = await pool.query<{ cidr: string }>(
        `select cidr::text as cidr from rmm.ip_allowlist_entries
          where organization_id = $1 and (expires_at is null or expires_at > now())`,
        [organizationId],
      )
      // Aucune entrée : organisation non restreinte.
      return res.rows.length ? res.rows.map((r) => r.cidr) : null
    },
  }
}
