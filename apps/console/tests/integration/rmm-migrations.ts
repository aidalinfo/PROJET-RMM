// Schéma `rmm` des services Rust dans la base du job : les VRAIES migrations de
// crates/server-core/migrations (lues sur disque), chacune seulement si sa table principale manque
// (rmm-schema.spec.ts peut avoir déjà créé `audit_log` et `ip_allowlist_entries`).
import { readFileSync } from 'node:fs'

import type pg from 'pg'

const MIGRATIONS: [file: string, table: string][] = [
  ['0001_parc.up.sql', 'rmm.machine_groups'],
  ['0002_enrolement.up.sql', 'rmm.enrollment_tokens'],
  ['0004_ip_audit.up.sql', 'rmm.ip_allowlist_entries'],
]

export async function applyRmmMigrations(pool: pg.Pool): Promise<void> {
  await pool.query('create schema if not exists rmm')
  for (const [file, table] of MIGRATIONS) {
    const present = await pool.query<{ ok: boolean }>(`select to_regclass($1) is not null as ok`, [table])
    if (present.rows[0]?.ok) continue
    const sql = readFileSync(new URL(`../../../../crates/server-core/migrations/${file}`, import.meta.url), 'utf8')
    await pool.query(sql)
  }
  // Table d'audit créée sans la migration 0004 par rmm-schema.spec.ts : elle doit exister de toute façon.
  const audit = await pool.query<{ ok: boolean }>(`select to_regclass('rmm.audit_log') is not null as ok`)
  if (!audit.rows[0]?.ok) throw new Error('rmm.audit_log absente après les migrations')
}
