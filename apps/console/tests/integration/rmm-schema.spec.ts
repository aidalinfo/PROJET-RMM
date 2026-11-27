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

describe('schéma rmm créé APRÈS le démarrage de la console (ordre réel en compose)', () => {
  const schema = `rmm_tardif_${Date.now().toString(36)}`

  afterAll(async () => {
    await pool.query(`drop schema if exists ${schema} cascade`)
  })

  it("l'absence n'est pas figée : dès que les tables existent, audit et liste d'IP les utilisent", async () => {
    // Instances créées une fois, comme au démarrage du serveur Nitro (server/utils/auth.ts).
    const fallback = createMemoryAuditSink()
    const sink = createRmmAuditSink(pool, fallback, schema)
    const list = createRmmOrgIpAllowlist(pool, schema)

    // 1. Schéma pas encore migré : repli.
    await sink.record(entry('org-tardive'))
    expect(fallback.entries).toHaveLength(1)
    expect(await list.allowedCidrs('org-tardive')).toBeNull()
    expect(await list.detect()).toBe(false)

    // 2. rmm-server migre (mêmes définitions que la migration 0004, dans un schéma propre au test).
    await pool.query(`
      create schema ${schema};
      create table ${schema}.ip_allowlist_entries (
        id uuid primary key, organization_id text not null, cidr cidr not null, label text not null,
        expires_at timestamptz, created_by text not null, created_at timestamptz not null default now());
      create table ${schema}.audit_log (
        id bigint generated always as identity primary key, organization_id text not null check (organization_id <> ''),
        occurred_at timestamptz not null default clock_timestamp(),
        actor_kind text not null, actor_id text not null, action text not null, target_kind text, target_id text,
        outcome text not null, source_ip inet, details jsonb not null default '{}'::jsonb);
      insert into ${schema}.ip_allowlist_entries (id, organization_id, cidr, label, created_by)
        values (gen_random_uuid(), 'org-tardive', '203.0.113.0/24', 'bureau', 'u1');`)

    // 3. Les MÊMES instances voient maintenant les tables : l'audit va en base, la liste s'applique.
    await sink.record(entry('org-tardive'))
    expect(fallback.entries).toHaveLength(1)
    const rows = await pool.query(`select action, organization_id from ${schema}.audit_log`)
    expect(rows.rows).toEqual([{ action: 'member.role.update', organization_id: 'org-tardive' }])
    expect(await list.allowedCidrs('org-tardive')).toEqual(['203.0.113.0/24'])

    // Une entrée de compte (sans organisation) reste au repli : organization_id est obligatoire (C5).
    await sink.record(entry(null))
    expect(fallback.entries).toHaveLength(2)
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

  it("liste d'IP de l'organisation : entrées valides seulement ; sans entrée, non restreinte ; toutes expirées, fermée", async () => {
    await pool.query(
      `insert into rmm.ip_allowlist_entries (id, organization_id, cidr, label, expires_at, created_by) values
        (gen_random_uuid(), 'org-ip', '192.0.2.0/24', 'bureau', null, 'u1'),
        (gen_random_uuid(), 'org-ip', '198.51.100.7/32', 'expirée', now() - interval '1 day', 'u1'),
        (gen_random_uuid(), 'org-ip-expiree', '198.51.100.8/32', 'expirée', now() - interval '1 minute', 'u1')`,
    )
    const list = createRmmOrgIpAllowlist(pool)
    expect(await list.allowedCidrs('org-ip')).toEqual(['192.0.2.0/24'])
    expect(await list.allowedCidrs('org-sans-liste')).toBeNull()
    // Règle de evaluate_allowlist : une liste dont toutes les entrées ont expiré FERME la console.
    expect(await list.allowedCidrs('org-ip-expiree')).toEqual([])
  })
})
