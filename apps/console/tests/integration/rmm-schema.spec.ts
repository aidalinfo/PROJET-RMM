// Branchement sur le schéma `rmm` des services Rust : repli tant que les tables manquent, écriture et
// lecture dès qu'elles existent. Les tables sont créées ici avec la définition de la migration
// `crates/server-core/migrations/0004_ip_audit.up.sql` (tâche server-core) quand la base ne les a pas.
import pg from 'pg'
import { afterAll, beforeAll, describe, expect, it } from 'vitest'

import { createMemoryAuditSink, type AuditEntry } from '../../server/lib/audit'
import { createRmmAuditSink, createRmmOrgIpAllowlist } from '../../server/lib/rmm-schema'

let pool: pg.Pool

const entry = (organizationId: string | null): AuditEntry => ({
  occurredAt: new Date().toISOString(),
  action: 'member.role.update',
  result: 'success',
  actor: { userId: 'u1', email: 'a@b.test' },
  organizationId,
  target: { type: 'member', id: 'm1' },
  ip: '192.0.2.10',
  details: { role: 'viewer' },
})

async function rmmTablesExist(): Promise<boolean> {
  const r = await pool.query(`select to_regclass('rmm.audit_log') is not null and to_regclass('rmm.ip_allowlist_entries') is not null as ok`)
  return r.rows[0].ok === true
}

beforeAll(() => {
  pool = new pg.Pool({ connectionString: process.env.DATABASE_URL, max: 2 })
})

afterAll(async () => {
  await pool.end()
})

describe('schéma rmm absent', () => {
  it("l'audit retombe sur le puits de repli, aucune liste d'IP par organisation", async () => {
    // Schéma inexistant (la base de la tâche peut déjà porter `rmm`, migré par les services Rust).
    const fallback = createMemoryAuditSink()
    await createRmmAuditSink(pool, fallback, 'rmm_absent').record(entry('org-a'))
    expect(fallback.entries).toHaveLength(1)
    expect(await createRmmOrgIpAllowlist(pool, 'rmm_absent').allowedCidrs('org-a')).toBeNull()
  })
})

describe('schéma rmm présent', () => {
  beforeAll(async () => {
    if (await rmmTablesExist()) return
    await pool.query(`
      create schema if not exists rmm;
      create table if not exists rmm.ip_allowlist_entries (
        id uuid primary key, organization_id text not null check (organization_id <> ''), cidr cidr not null,
        label text not null, expires_at timestamptz, created_by text not null,
        created_at timestamptz not null default now(), unique (organization_id, id), unique (organization_id, cidr));
      create table if not exists rmm.audit_log (
        id bigint generated always as identity primary key, organization_id text not null check (organization_id <> ''),
        occurred_at timestamptz not null default clock_timestamp(),
        actor_kind text not null check (actor_kind in ('user', 'system', 'agent')), actor_id text not null,
        action text not null, target_kind text, target_id text,
        outcome text not null check (outcome in ('success', 'failure', 'denied')), source_ip inet,
        details jsonb not null default '{}'::jsonb);`)
  })

  it("une action d'organisation est écrite dans rmm.audit_log ; une action de compte va au repli", async () => {
    const fallback = createMemoryAuditSink()
    const sink = createRmmAuditSink(pool, fallback)
    await sink.record(entry('org-audit'))
    await sink.record({ ...entry('org-audit'), result: 'failure', details: { error: 'FORBIDDEN' } })
    await sink.record(entry(null))
    const rows = await pool.query(`select actor_id, action, target_kind, target_id, outcome, host(source_ip) as ip, details from rmm.audit_log where organization_id = 'org-audit' order by id`)
    expect(rows.rows).toEqual([
      { actor_id: 'u1', action: 'member.role.update', target_kind: 'member', target_id: 'm1', outcome: 'success', ip: '192.0.2.10', details: { role: 'viewer', actorEmail: 'a@b.test' } },
      { actor_id: 'u1', action: 'member.role.update', target_kind: 'member', target_id: 'm1', outcome: 'denied', ip: '192.0.2.10', details: { error: 'FORBIDDEN', actorEmail: 'a@b.test' } },
    ])
    expect(fallback.entries).toHaveLength(1)
  })

  it("liste d'IP de l'organisation : entrées valides seulement ; sans entrée, non restreinte", async () => {
    await pool.query(
      `insert into rmm.ip_allowlist_entries (id, organization_id, cidr, label, expires_at, created_by) values
        (gen_random_uuid(), 'org-ip', '192.0.2.0/24', 'bureau', null, 'u1'),
        (gen_random_uuid(), 'org-ip', '198.51.100.7/32', 'expirée', now() - interval '1 day', 'u1')`,
    )
    const list = createRmmOrgIpAllowlist(pool)
    expect(await list.allowedCidrs('org-ip')).toEqual(['192.0.2.0/24'])
    expect(await list.allowedCidrs('org-sans-liste')).toBeNull()
  })
})
