// Schéma `rmm` des services Rust dans la base du job : les VRAIES migrations de
// crates/server-core/migrations (lues sur disque), chacune seulement si sa table principale manque
// (rmm-schema.spec.ts peut avoir déjà créé `audit_log` et `ip_allowlist_entries`). 0009 : journal de
// l'instance (ADR 0011). 0029 : fins de contrat (issue #234). 0031 et 0032 : état
// de facturation et relevé des appareils (ADR 0035).
import { readFileSync } from 'node:fs'

import type pg from 'pg'

const MIGRATIONS: [file: string, table: string][] = [
  ['0001_parc.up.sql', 'rmm.machine_groups'],
  ['0002_enrolement.up.sql', 'rmm.enrollment_tokens'],
  ['0004_ip_audit.up.sql', 'rmm.ip_allowlist_entries'],
  ['0009_audit_instance.up.sql', 'rmm.instance_audit_log'],
  ['0029_fin_de_contrat.up.sql', 'rmm.organization_contracts'],
  ['0031_facturation_hebergee.up.sql', 'rmm.organization_billing'],
  ['0032_releve_appareils.up.sql', 'rmm.device_usage_daily'],
]

function migration(file: string): string {
  return readFileSync(new URL(`../../../../crates/server-core/migrations/${file}`, import.meta.url), 'utf8')
}

/**
 * Fonction d'ajout seul des journaux (définie par la migration 0004, réutilisée par 0009). Absente si
 * `audit_log` a été créée sans la migration (rmm-schema.spec.ts) : on la crée avec le texte même de 0004.
 */
async function ensureAppendOnlyFunction(pool: pg.Pool): Promise<void> {
  const present = await pool.query<{ ok: boolean }>(`select to_regprocedure('rmm.audit_log_append_only()') is not null as ok`)
  if (present.rows[0]?.ok) return
  const fn = migration('0004_ip_audit.up.sql').match(/CREATE FUNCTION rmm\.audit_log_append_only\(\)[\s\S]*?\$\$;/)?.[0]
  if (!fn) throw new Error('fonction rmm.audit_log_append_only introuvable dans la migration 0004')
  await pool.query(fn)
}

export async function applyRmmMigrations(pool: pg.Pool): Promise<void> {
  await pool.query('create schema if not exists rmm')
  for (const [file, table] of MIGRATIONS) {
    const present = await pool.query<{ ok: boolean }>(`select to_regclass($1) is not null as ok`, [table])
    if (present.rows[0]?.ok) continue
    if (file.startsWith('0009')) await ensureAppendOnlyFunction(pool)
    await pool.query(migration(file))
  }
  // Table d'audit créée sans la migration 0004 par rmm-schema.spec.ts : elle doit exister de toute façon.
  const audit = await pool.query<{ ok: boolean }>(`select to_regclass('rmm.audit_log') is not null as ok`)
  if (!audit.rows[0]?.ok) throw new Error('rmm.audit_log absente après les migrations')
}
