// Deux rôles PostgreSQL pour la console (issue #22, contre-revue `071226`, ADR 0031) : le pool du schéma
// `auth` (rôle `rmm`) ne lit ni n'écrit jamais une table du schéma `rmm`, dont rmm-server est
// propriétaire ; le pool des tables du parc (rôle `rmm_console_data`) ne touche jamais `auth`. Le test
// réel des droits est `deploy/compose/postgres/test-roles.sh` ; ici, le code envoie chaque requête au bon
// pool.
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import type { Pool } from 'pg'
import { describe, expect, it } from 'vitest'

import { createMemoryAuditSink } from '../../server/lib/audit'
import { loadConfig } from '../../server/lib/config'
import { createAiAccessReader, createAiSessionReader, createOrgRemnantsReader, createRmmAuditSink, createRmmOrgIpAllowlist } from '../../server/lib/rmm-schema'

interface Recorded {
  sql: string
  params: unknown[]
}

/** Faux pool : journalise chaque requête et répond par `answer`. */
function fakePool(answer: (sql: string, params: unknown[]) => unknown[]): Pool & { queries: Recorded[] } {
  const queries: Recorded[] = []
  return {
    queries,
    async query(sql: string, params: unknown[] = []) {
      queries.push({ sql, params })
      return { rows: answer(sql, params) }
    },
  } as unknown as Pool & { queries: Recorded[] }
}

/** Pool du schéma `auth` : refuse (échec du test) toute requête qui nomme le schéma `rmm`. */
function authPool(rows: unknown[]) {
  return fakePool((sql) => {
    if (/\brmm\./.test(sql)) throw new Error(`requête du schéma rmm sur le pool de auth : ${sql}`)
    return rows
  })
}

/** Pool des tables du parc : refuse toute requête sur une table Better Auth. */
function dataPool(answer: (sql: string) => unknown[]) {
  return fakePool((sql) => {
    if (/"(member|organization|user|session|account|twoFactor)"|\bauth\./.test(sql)) throw new Error(`requête du schéma auth sur le pool du parc : ${sql}`)
    return answer(sql)
  })
}

const present = (sql: string) => (sql.includes('to_regclass') ? [{ exists: true, usable: true }] : [])

describe('console : un rôle PostgreSQL par schéma (issue #22)', () => {
  it("accès des agents IA : adhésions lues dans auth, réglage lu dans rmm, sans jointure entre les deux", async () => {
    const auth = authPool([
      { id: 'org-a', name: 'A', role: 'owner' },
      { id: 'org-b', name: 'B', role: 'viewer' },
      { id: 'org-c', name: 'C', role: 'admin' },
    ])
    const data = dataPool((sql) => (sql.includes('to_regclass') ? [{ exists: true, usable: true }] : [{ org_id: 'org-c' }, { org_id: 'org-a' }]))
    const reader = createAiAccessReader(auth, 'rmm', data)
    // Ordre d'adhésion conservé, organisations fermées retirées.
    expect(await reader.enabledOrganizations('u1')).toEqual([
      { id: 'org-a', name: 'A', role: 'owner' },
      { id: 'org-c', name: 'C', role: 'admin' },
    ])
    expect(auth.queries).toHaveLength(1)
    expect(data.queries.at(-1)?.params).toEqual([['org-a', 'org-b', 'org-c']])
  })

  it("accès des agents IA : aucune adhésion, aucune requête sur le parc après la sonde", async () => {
    const data = dataPool(present)
    expect(await createAiAccessReader(authPool([]), 'rmm', data).enabledOrganizations('u1')).toEqual([])
    expect(data.queries.every((q) => q.sql.includes('to_regclass'))).toBe(true)
  })

  it('audit, liste d\'IP, sessions IA et reliquats : seulement le pool du parc', async () => {
    const data = dataPool(present)
    const entry = {
      occurredAt: new Date(0).toISOString(),
      action: 'sign-in',
      result: 'denied' as const,
      actor: { userId: null, email: 'x@example.test' },
      target: { type: 'user', id: null },
      ip: null,
      details: {},
    }
    const sink = createRmmAuditSink(data, createMemoryAuditSink())
    await sink.record({ ...entry, organizationId: null })
    await sink.record({ ...entry, organizationId: 'org-a' })
    await createRmmOrgIpAllowlist(data).allowedCidrs('org-a')
    await createAiSessionReader(data).openFor('u1')
    await createOrgRemnantsReader(data).remnants('org-a')
    const sql = data.queries.map((q) => q.sql).join('\n')
    for (const table of ['rmm.instance_audit_log', 'rmm.audit_log', 'rmm.ip_allowlist_entries', 'rmm.ai_action_request', 'rmm.machines']) {
      expect(sql).toContain(table)
    }
  })

  it('schéma rmm présent mais inaccessible au rôle (mauvaise URL) : erreur, jamais « table absente »', async () => {
    const denied = fakePool((sql) => (sql.includes('to_regclass') ? [{ exists: false, usable: false }] : []))
    // Garde des sessions IA et liste d'IP : l'erreur remonte, l'appelant refuse (échec fermé).
    await expect(createAiSessionReader(denied).openFor('u1')).rejects.toThrow(/RMM_DATA_DATABASE_URL/)
    await expect(createRmmOrgIpAllowlist(denied).allowedCidrs('org-a')).rejects.toThrow(/inaccessible/)
    // Schéma absent (rmm-server pas encore migré) : seule cette situation vaut « table absente ».
    const absent = fakePool((sql) => (sql.includes('to_regclass') ? [{ exists: false, usable: true }] : []))
    expect(await createAiSessionReader(absent).openFor('u1')).toBe(false)
  })

  it('le serveur Nitro branche chaque lecteur du schéma rmm sur serverDataPool()', () => {
    const source = readFileSync(fileURLToPath(new URL('../../server/utils/auth.ts', import.meta.url)), 'utf8')
    const calls = [...source.matchAll(/(createRmm\w+|createAi\w+Reader)\(([^)]*\))?[^)]*\)/g)].map((m) => m[0])
    expect(calls.length).toBeGreaterThanOrEqual(3)
    for (const call of calls) expect(call, call).toContain('serverDataPool()')
    expect(source).toMatch(/dataPool: serverDataPool\(\)/)
  })

  it('RMM_DATA_DATABASE_URL : URL du rôle des tables du parc, DATABASE_URL à défaut', () => {
    const base = { DATABASE_URL: 'postgres://rmm@db/rmm', BETTER_AUTH_URL: 'https://console.example.test', BETTER_AUTH_SECRET: 'x'.repeat(32) }
    expect(loadConfig(base).dataDatabaseUrl).toBe('postgres://rmm@db/rmm')
    expect(loadConfig({ ...base, RMM_DATA_DATABASE_URL: 'postgres://rmm_console_data@db/rmm' }).dataDatabaseUrl).toBe('postgres://rmm_console_data@db/rmm')
  })
})
